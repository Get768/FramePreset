//! Test-only experiment. All mutable paths are fixed names in our newly created
//! private fixture directory. No constructor accepts a user path.
use super::{plan_bytes, Preset, MAX_BYTES};
use framepreset_stk_preview_experiment as stk;
use std::borrow::Cow;
use std::io::{self, Read, Write};
use std::fs::{self, File, Metadata, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const JOURNAL_MAX: usize = 2 * MAX_BYTES + 96;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind { Ini, Stk }
impl Kind {
    fn magic(self) -> &'static [u8; 8] {
        match self { Self::Ini => b"FPFXTX1\0", Self::Stk => b"FPSTKX1\0" }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Profile { Ini(Preset), Stk(stk::Preset) }
impl Profile {
    fn kind(self) -> Kind {
        match self { Self::Ini(_) => Kind::Ini, Self::Stk(_) => Kind::Stk }
    }
    fn code(self) -> u8 {
        match self {
            Self::Ini(preset) => preset as u8,
            Self::Stk(stk::Preset::Balanced) => 0,
            Self::Stk(stk::Preset::Performance) => 1,
        }
    }
    fn decode(kind: Kind, code: u8) -> Option<Self> {
        match (kind, code) {
            (Kind::Ini, 0) => Some(Self::Ini(Preset::MaxFps)),
            (Kind::Ini, 1) => Some(Self::Ini(Preset::Balanced)),
            (Kind::Ini, 2) => Some(Self::Ini(Preset::Potato)),
            (Kind::Ini, 3) => Some(Self::Ini(Preset::Visual)),
            (Kind::Stk, 0) => Some(Self::Stk(stk::Preset::Balanced)),
            (Kind::Stk, 1) => Some(Self::Stk(stk::Preset::Performance)),
            _ => None,
        }
    }
    fn proposal(self, before: &[u8], path: PathBuf) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Ini(preset) => {
                let plan = plan_bytes(before.to_vec(), path, preset).map_err(|_| Err::StalePreview)?;
                Ok(plan.changed().then_some(plan.after_bytes))
            }
            Self::Stk(preset) => {
                let preview = stk::preview(before, preset).map_err(|_| Err::StalePreview)?;
                Ok(match preview.proposed { Cow::Owned(bytes) => Some(bytes), Cow::Borrowed(_) => None })
            }
        }
    }
}
const FIXTURE: &[u8] = b"; synthetic fixture only\r\n[ScalabilityGroups]\r\nsg.ShadowQuality=+003 ; keep\nsg.ViewDistanceQuality=0\rOther=no-change";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Entry { Settings, Lock, Journal, SettingsStage, JournalStage }
impl Entry {
    fn name(self) -> &'static str {
        match self {
            Self::Settings => "GameUserSettings.ini", Self::Lock => "fixture.lock", Self::Journal => "fixture.journal",
            Self::SettingsStage => "settings.stage", Self::JournalStage => "journal.stage",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Point { AfterIntent, BeforeReplace, AfterReplace, FinalHistory }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Err {
    Io, UnsafePath, Busy, Residue, ExistingJournal, NoJournal, CorruptJournal,
    NoChange, StalePreview, Conflict, NotApplied, Uncertain, HistoryPending,
    RenameRefused(i32), Interrupted(Point),
}
impl From<io::Error> for Err { fn from(_: io::Error) -> Self { Self::Io } }
type Result<T> = std::result::Result<T, Err>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Id(u64, u64);
#[derive(Debug)]
struct Snapshot { id: Id, bytes: Vec<u8> }
#[derive(Debug)]
struct Ticket { fixture: u128, before: Snapshot, after: Vec<u8>, profile: Profile }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum Phase { Prepared = 1, Applied = 2, UndoIntent = 3, Undone = 4 }
#[derive(Debug)]
struct Record {
    phase: Phase, seq: u128, profile: Profile, before: Snapshot, after: Snapshot, undo_id: Option<Id>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Recovery { NotApplied, Applied, Restored }

struct Fixture {
    path: PathBuf,
    kind: Kind,
    stamp: Id,
    // Keep an OS handle to our created root. Linux renames are relative to it.
    directory: File,
    lock_id: Id,
    seq: u128,
}

fn validated_directory(path: &Path) -> Result<(File, Id)> {
    if !path.is_absolute() || path.as_os_str().len() > 4096 || !os::local_volume(path) {
        return Err(Err::UnsafePath);
    }
    for part in path.components() {
        match part {
            Component::Normal(s) if s.to_str().is_some_and(|s| !s.is_empty() && !s.contains(':') && !s.chars().any(char::is_control)) => (),
            Component::RootDir => (),
            #[cfg(windows)]
            Component::Prefix(prefix) if matches!(prefix.kind(), std::path::Prefix::Disk(_)) => (),
            _ => return Err(Err::UnsafePath),
        }
    }
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev().filter(|p| p.is_absolute()) {
        let meta = fs::symlink_metadata(ancestor)?;
        if os::redirected(&meta) || !meta.is_dir() { return Err(Err::UnsafePath); }
    }
    let file = os::open_directory(path)?;
    let id = os::id(&file, true)?;
    Ok((file, id))
}

impl Fixture {
    fn new() -> Result<Self> { Self::new_for(Kind::Ini, FIXTURE) }
    fn new_for(kind: Kind, seed: &[u8]) -> Result<Self> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let temp = std::env::temp_dir();
        validated_directory(&temp)?;
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| Err::Io)?.as_nanos();
        let serial = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let seq = time ^ (u128::from(serial) << 64) ^ u128::from(std::process::id());
        let path = temp.join(format!("framepreset-fixture-only-{}-{time}-{serial}", std::process::id()));
        let builder = fs::DirBuilder::new();
        #[cfg(target_os = "linux")]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut b = builder;
            b.mode(0o700);
            b
        };
        // Never reuse an existing path, and never search for an existing game.
        builder.create(&path)?;
        let (directory, stamp) = validated_directory(&path)?;
        let lock_id = write_new(&path.join(Entry::Lock.name()), b"")?;
        write_new(&path.join(Entry::Settings.name()), seed)?;
        os::sync_directory(&directory)?;
        Ok(Self { path, kind, stamp, directory, lock_id, seq })
    }

    fn item(&self, item: Entry) -> PathBuf { self.path.join(item.name()) }
    fn check(&self) -> Result<()> {
        if validated_directory(&self.path)?.1 != self.stamp { return Err(Err::UnsafePath); }
        Ok(())
    }
    fn lock(&self) -> Result<File> {
        self.check()?;
        let path = self.item(Entry::Lock);
        let file = os::lock(&path)?;
        if os::id(&file, false)? != self.lock_id { return Err(Err::UnsafePath); }
        self.check()?;
        Ok(file)
    }
    fn layout(&self) -> Result<()> {
        self.check()?;
        let mut count = 0;
        for row in fs::read_dir(&self.path)? {
            count += 1;
            if count > 3 { return Err(Err::Residue); }
            let name = row?.file_name();
            if ![Entry::Settings, Entry::Lock, Entry::Journal].iter().any(|e| name == e.name()) {
                return Err(Err::Residue);
            }
        }
        Ok(())
    }
    fn view(&self, entry: Entry, cap: usize) -> Result<Snapshot> {
        self.check()?;
        let path = self.item(entry);
        let result = read_node(&path, cap)?;
        self.check()?;
        if result.id.0 != self.stamp.0 { return Err(Err::UnsafePath); }
        Ok(result)
    }
    fn preview(&self, preset: Preset) -> Result<Ticket> { self.preview_profile(Profile::Ini(preset)) }
    fn preview_profile(&self, profile: Profile) -> Result<Ticket> {
        let _lock = self.lock()?;
        self.layout()?;
        if profile.kind() != self.kind { return Err(Err::StalePreview); }
        let before = self.view(Entry::Settings, MAX_BYTES)?;
        let after = profile.proposal(&before.bytes, self.item(Entry::Settings))?.ok_or(Err::NoChange)?;
        Ok(Ticket { fixture: self.seq, before, after, profile })
    }
    fn apply(&self, ticket: Ticket, mut hook: impl FnMut(Point) -> Result<()>) -> Result<()> {
        let _lock = self.lock()?;
        self.layout()?;
        if ticket.fixture != self.seq || ticket.profile.kind() != self.kind
            || !matches_snapshot(&self.view(Entry::Settings, MAX_BYTES)?, &ticket.before)
            || ticket.profile.proposal(&ticket.before.bytes, self.item(Entry::Settings))?.as_deref()
                != Some(ticket.after.as_slice()) {
            return Err(Err::StalePreview);
        }
        let journal_path = self.item(Entry::Journal);
        match fs::symlink_metadata(&journal_path) {
            Ok(_) => return Err(Err::ExistingJournal),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return Err(Err::Io),
        }
        let stage = Stage::new(self, Entry::SettingsStage, &ticket.after)?;
        let mut rec = Record { phase: Phase::Prepared, seq: self.seq, profile: ticket.profile,
            before: ticket.before, after: Snapshot { id: stage.id, bytes: ticket.after }, undo_id: None };
        self.check()?;
        let encoded = rec.encode();
        let initial_id = write_new(&journal_path, &encoded)?;
        os::sync_directory(&self.directory)?;
        let saved = self.view(Entry::Journal, JOURNAL_MAX)?;
        if saved.id != initial_id || saved.bytes != encoded { return Err(Err::CorruptJournal); }
        hook(Point::AfterIntent)?;
        self.swap(&stage, Entry::Settings, &rec.before, &rec.after.bytes, MAX_BYTES, &mut hook)?;
        rec.phase = Phase::Applied;
        hook(Point::FinalHistory).map_err(|_| Err::HistoryPending)?;
        self.record_replace(&saved, &rec).map_err(|_| Err::HistoryPending)?;
        Ok(())
    }

    fn recovery(&self) -> Result<Recovery> { self.resolve(false, |_| Ok(())) }
    fn undo(&self, hook: impl FnMut(Point) -> Result<()>) -> Result<Recovery> { self.resolve(true, hook) }

    fn resolve(&self, undo: bool, mut hook: impl FnMut(Point) -> Result<()>) -> Result<Recovery> {
        let _lock = self.lock()?;
        self.layout()?;
        match fs::symlink_metadata(self.item(Entry::Journal)) {
            Ok(meta) if !meta.is_file() || os::redirected(&meta) => return Err(Err::CorruptJournal),
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Err::NoJournal),
            Err(_) => return Err(Err::CorruptJournal),
        }
        let mut saved = self.view(Entry::Journal, JOURNAL_MAX).map_err(|_| Err::CorruptJournal)?;
        let mut rec = Record::decode(&saved.bytes, self.seq, self.stamp.0, self.kind)?;
        let now = self.view(Entry::Settings, MAX_BYTES)?;
        let before = matches_snapshot(&now, &rec.before);
        let after = matches_snapshot(&now, &rec.after);
        let reverted = rec.undo_id == Some(now.id) && now.bytes == rec.before.bytes;
        match rec.phase {
            Phase::Prepared if before => return Ok(Recovery::NotApplied),
            Phase::Prepared if after => {
                rec.phase = Phase::Applied;
                saved = self.record_replace(&saved, &rec).map_err(|_| Err::HistoryPending)?;
            }
            Phase::Applied if after => (),
            Phase::UndoIntent if reverted => {
                rec.phase = Phase::Undone;
                self.record_replace(&saved, &rec).map_err(|_| Err::HistoryPending)?;
                return Ok(Recovery::Restored);
            }
            Phase::UndoIntent if after => (),
            Phase::Undone if reverted => return Ok(Recovery::Restored),
            _ => return Err(Err::Conflict),
        }
        if !undo { return Ok(Recovery::Applied); }
        let stage = Stage::new(self, Entry::SettingsStage, &rec.before.bytes)?;
        rec.phase = Phase::UndoIntent;
        rec.undo_id = Some(stage.id);
        saved = self.record_replace(&saved, &rec)?;
        hook(Point::AfterIntent)?;
        self.swap(&stage, Entry::Settings, &rec.after, &rec.before.bytes, MAX_BYTES, &mut hook)?;
        rec.phase = Phase::Undone;
        hook(Point::FinalHistory).map_err(|_| Err::HistoryPending)?;
        self.record_replace(&saved, &rec).map_err(|_| Err::HistoryPending)?;
        Ok(Recovery::Restored)
    }

    fn record_replace(&self, expected: &Snapshot, next: &Record) -> Result<Snapshot> {
        let raw = next.encode();
        let stage = Stage::new(self, Entry::JournalStage, &raw)?;
        self.swap(&stage, Entry::Journal, expected, &raw, JOURNAL_MAX, &mut |_| Ok(()))
    }

    fn swap(&self, stage: &Stage<'_>, target: Entry, expected: &Snapshot, bytes: &[u8], cap: usize,
            hook: &mut impl FnMut(Point) -> Result<()>) -> Result<Snapshot> {
        hook(Point::BeforeReplace)?;
        if fs::symlink_metadata(self.item(target))?.permissions().readonly() { return Err(Err::UnsafePath); }
        let stage_now = self.view(stage.item, cap)?;
        let target_now = self.view(target, cap)?;
        if stage_now.id != stage.id || stage_now.bytes != bytes || !matches_snapshot(&target_now, expected) {
            return Err(Err::Conflict);
        }
        // Same-directory rename. A non-cooperating writer can still race the
        // final compare; we make no atomic compare-and-swap assertion.
        self.check()?;
        if let Err(rename) = os::replace(self, stage.item, target) {
            return match self.view(target, cap) {
                Ok(now) if matches_snapshot(&now, expected) => Err(Err::RenameRefused(rename.raw_os_error().unwrap_or(0))),
                _ => Err(Err::Uncertain),
            };
        }
        hook(Point::AfterReplace)?;
        os::sync_directory(&self.directory).map_err(|_| Err::Uncertain)?;
        let now = self.view(target, cap).map_err(|_| Err::Uncertain)?;
        if now.id != stage.id || now.bytes != bytes { return Err(Err::Uncertain); }
        Ok(now)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.check().is_ok() { let _ = fs::remove_dir_all(&self.path); }
    }
}

struct Stage<'f> { fixture: &'f Fixture, item: Entry, id: Id }
impl<'f> Stage<'f> {
    fn new(fixture: &'f Fixture, item: Entry, bytes: &[u8]) -> Result<Self> {
        fixture.check()?;
        if !matches!(item, Entry::SettingsStage | Entry::JournalStage) { return Err(Err::UnsafePath); }
        let path = fixture.item(item);
        let id = write_new(&path, bytes)?;
        let stage = Self { fixture, item, id };
        let observed = fixture.view(item, bytes.len().max(1))?;
        if observed.id != id || observed.bytes != bytes { return Err(Err::Uncertain); }
        Ok(stage)
    }
}
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if self.fixture.check().is_ok() {
            let path = self.fixture.item(self.item);
            if os::open_node(&path).ok().and_then(|f| os::id(&f, false).ok()) == Some(self.id) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<Id> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    os::private_create(&mut options);
    let mut file = options.open(path)?;
    let id = os::id(&file, false)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(id)
}

fn read_node(path: &Path, cap: usize) -> Result<Snapshot> {
    let meta = fs::symlink_metadata(path)?;
    if os::redirected(&meta) || !meta.is_file() || meta.len() > cap as u64 { return Err(Err::UnsafePath); }
    let file = os::open_node(path)?;
    let id = os::id(&file, false)?;
    let before = file.metadata()?;
    let modified = before.modified()?;
    if before.len() > cap as u64 { return Err(Err::UnsafePath); }
    let mut bytes = Vec::new();
    (&file).take(cap as u64 + 1).read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    let present = os::open_node(path)?;
    let current = present.metadata()?;
    if bytes.len() as u64 != before.len() || bytes.len() > cap || after.len() != before.len()
        || current.len() != before.len() || after.modified()? != modified || current.modified()? != modified
        || os::id(&file, false)? != id || os::id(&present, false)? != id
    { return Err(Err::Conflict); }
    Ok(Snapshot { id, bytes })
}
fn matches_snapshot(a: &Snapshot, b: &Snapshot) -> bool { a.id == b.id && a.bytes == b.bytes }

impl Record {
    fn encode(&self) -> Vec<u8> {
        let mut out = self.profile.kind().magic().to_vec();
        out.extend_from_slice(&self.seq.to_le_bytes());
        out.push(self.phase as u8);
        out.push(self.profile.code());
        for id in [self.before.id, self.after.id, self.undo_id.unwrap_or(Id(0, 0))] {
            out.extend_from_slice(&id.0.to_le_bytes());
            out.extend_from_slice(&id.1.to_le_bytes());
        }
        for snapshot in [&self.before, &self.after] {
            out.extend_from_slice(&(snapshot.bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&snapshot.bytes);
        }
        out.extend_from_slice(&crc32(&out).to_le_bytes());
        out
    }
    fn decode(bytes: &[u8], seq: u128, volume: u64, kind: Kind) -> Result<Self> {
        fn take<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
            let (field, rest) = input.split_at_checked(len).ok_or(Err::CorruptJournal)?;
            *input = rest;
            Ok(field)
        }
        fn array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N]> {
            take(input, N)?.try_into().map_err(|_| Err::CorruptJournal)
        }
        if !(86..=JOURNAL_MAX).contains(&bytes.len()) { return Err(Err::CorruptJournal); }
        let (mut fields, trailer) = bytes.split_at(bytes.len() - 4);
        if crc32(fields).to_le_bytes() != trailer || take(&mut fields, 8)? != kind.magic()
            || u128::from_le_bytes(array(&mut fields)?) != seq { return Err(Err::CorruptJournal); }
        let phase = match take(&mut fields, 1)?[0] {
            1 => Phase::Prepared, 2 => Phase::Applied, 3 => Phase::UndoIntent, 4 => Phase::Undone,
            _ => return Err(Err::CorruptJournal),
        };
        let profile = Profile::decode(kind, take(&mut fields, 1)?[0]).ok_or(Err::CorruptJournal)?;
        let mut ids = [Id(0, 0); 3];
        for id in &mut ids {
            *id = Id(u64::from_le_bytes(array(&mut fields)?), u64::from_le_bytes(array(&mut fields)?));
        }
        let undo_id = (ids[2] != Id(0, 0)).then_some(ids[2]);
        let id_valid = |id: Id| id.0 == volume && id.1 != 0;
        // An undo replacement may reuse an old inode once its previous ID has
        // left the directory, but never the still-live applied inode.
        if !id_valid(ids[0]) || !id_valid(ids[1]) || ids[0] == ids[1]
            || undo_id.is_some_and(|id| !id_valid(id) || id == ids[1])
            || undo_id.is_some() != matches!(phase, Phase::UndoIntent | Phase::Undone) {
            return Err(Err::CorruptJournal);
        }
        let mut next_bytes = || {
            let len = u32::from_le_bytes(array(&mut fields)?) as usize;
            if len > MAX_BYTES { return Err(Err::CorruptJournal); }
            Ok(take(&mut fields, len)?.to_vec())
        };
        let before = Snapshot { id: ids[0], bytes: next_bytes()? };
        let after = Snapshot { id: ids[1], bytes: next_bytes()? };
        let plan = profile.proposal(&before.bytes, PathBuf::from("fixture")).map_err(|_| Err::CorruptJournal)?;
        if !fields.is_empty() || plan.as_deref() != Some(after.bytes.as_slice()) { return Err(Err::CorruptJournal); }
        Ok(Self { phase, seq, profile, before, after, undo_id })
    }
}

// Detects accidental torn/corrupt bytes only. Not a signature or adversarial MAC.
fn crc32(input: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in input {
        crc ^= u32::from(*byte);
        for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1)); }
    }
    !crc
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    const NOFOLLOW: i32 = 0x20000;
    const NONBLOCK: i32 = 0x800;
    const DIRECTORY: i32 = 0x10000;

    pub(super) fn local_volume(_path: &Path) -> bool { true }
    pub(super) fn redirected(meta: &Metadata) -> bool { meta.file_type().is_symlink() }
    pub(super) fn private_create(options: &mut OpenOptions) { options.mode(0o600).custom_flags(NOFOLLOW); }
    pub(super) fn open_directory(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(NOFOLLOW | DIRECTORY).open(path)
    }
    pub(super) fn open_node(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(NOFOLLOW | NONBLOCK).open(path)
    }
    pub(super) fn id(file: &File, dir: bool) -> Result<Id> {
        let meta = file.metadata()?;
        if if dir { !meta.is_dir() } else { !meta.is_file() || meta.nlink() != 1 } {
            return Err(Err::UnsafePath);
        }
        Ok(Id(meta.dev(), meta.ino()))
    }
    pub(super) fn lock(path: &Path) -> Result<File> {
        extern "C" { fn flock(fd: i32, op: i32) -> i32; }
        let file = open_node(path)?;
        if unsafe { flock(file.as_raw_fd(), 2 | 4) } != 0 {
            return if io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock { Err(Err::Busy) } else { Err(Err::Io) };
        }
        Ok(file)
    }
    pub(super) fn replace(fixture: &Fixture, from: Entry, to: Entry) -> io::Result<()> {
        extern "C" {
            fn renameat(oldfd: i32, old: *const std::ffi::c_char, newfd: i32, new: *const std::ffi::c_char) -> i32;
        }
        let dir = fixture.directory.as_raw_fd();
        let old = CString::new(from.name()).unwrap();
        let new = CString::new(to.name()).unwrap();
        if unsafe { renameat(dir, old.as_ptr(), dir, new.as_ptr()) } == 0 { Ok(()) }
        else { Err(io::Error::last_os_error()) }
    }
    pub(super) fn sync_directory(dir: &File) -> io::Result<()> { dir.sync_all() }
}

#[cfg(windows)]
mod os {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle};
    const OPEN_REPARSE_POINT: u32 = 0x00200000;
    const BACKUP_SEMANTICS: u32 = 0x02000000;
    const REPARSE: u32 = 0x400;
    const DIRECTORY: u32 = 0x10;
    #[repr(C)]
    struct FileInfo {
        attrs: u32, creation: [u32; 2], access: [u32; 2], write: [u32; 2], volume: u32,
        size_hi: u32, size_lo: u32, links: u32, index_hi: u32, index_lo: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInfo) -> i32;
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    pub(super) fn local_volume(path: &Path) -> bool {
        let Some(Component::Prefix(prefix)) = path.components().next() else { return false; };
        let std::path::Prefix::Disk(drive) = prefix.kind() else { return false; };
        let root = [u16::from(drive), 58, 92, 0];
        unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
    }
    pub(super) fn redirected(meta: &Metadata) -> bool { meta.file_type().is_symlink() || meta.file_attributes() & REPARSE != 0 }
    pub(super) fn private_create(options: &mut OpenOptions) { options.custom_flags(OPEN_REPARSE_POINT); }
    pub(super) fn open_directory(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).access_mode(0).share_mode(7)
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS).open(path)
    }
    pub(super) fn open_node(path: &Path) -> io::Result<File> {
        OpenOptions::new().read(true).share_mode(7).custom_flags(OPEN_REPARSE_POINT).open(path)
    }
    pub(super) fn id(file: &File, dir: bool) -> Result<Id> {
        let mut info = std::mem::MaybeUninit::uninit();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 { return Err(Err::Io); }
        let info = unsafe { info.assume_init() };
        if info.attrs & REPARSE != 0 || (info.attrs & DIRECTORY != 0) != dir || (!dir && info.links != 1) {
            return Err(Err::UnsafePath);
        }
        Ok(Id(u64::from(info.volume), (u64::from(info.index_hi) << 32) | u64::from(info.index_lo)))
    }
    pub(super) fn lock(path: &Path) -> Result<File> {
        OpenOptions::new().read(true).share_mode(0).custom_flags(OPEN_REPARSE_POINT).open(path).map_err(|e| {
            if e.raw_os_error() == Some(32) { Err::Busy } else { Err::Io }
        })
    }
    pub(super) fn replace(fixture: &Fixture, from: Entry, to: Entry) -> io::Result<()> {
        fn wide(path: &Path) -> Vec<u16> {
            // Fixed validated local drive only, and the OS receives a canonical
            // separator spelling. Extended length prefix is added internally.
            "\\\\?\\".encode_utf16()
                .chain(path.as_os_str().encode_wide().map(|u| if u == 47 { 92 } else { u }))
                .chain([0]).collect()
        }
        let from = wide(&fixture.item(from));
        let to = wide(&fixture.item(to));
        // REPLACE_EXISTING | WRITE_THROUGH; never COPY_ALLOWED or a POSIX-style
        // fallback under sharing denial. Both names share one fixed parent.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) } != 0 { Ok(()) }
        else { Err(io::Error::last_os_error()) }
    }
    pub(super) fn sync_directory(_dir: &File) -> io::Result<()> {
        // No flush guarantee for the directory metadata is claimed on Windows.
        // File contents are sync_all'd and same-volume names are read back.
        Ok(())
    }
}

mod tests {
    use super::*;
    fn noop(_: Point) -> Result<()> { Ok(()) }
    fn stop(the_point: Point) -> impl FnMut(Point) -> Result<()> {
        move |point| if point == the_point { Err(Err::Interrupted(point)) } else { Ok(()) }
    }
    fn target(f: &Fixture) -> Vec<u8> { fs::read(f.item(Entry::Settings)).unwrap() }
    fn journal(f: &Fixture) -> Record {
        Record::decode(&fs::read(f.item(Entry::Journal)).unwrap(), f.seq, f.stamp.0, f.kind).unwrap()
    }
    fn ticket(f: &Fixture) -> Ticket { f.preview(Preset::Balanced).unwrap() }

    #[test]
    fn exact_roundtrip_unchanged_unrelated_bytes_and_no_stage_files_left() {
        let f = Fixture::new().unwrap();
        let initial = f.view(Entry::Settings, MAX_BYTES).unwrap();
        let t = ticket(&f);
        let edited = t.after.clone();
        assert_eq!(edited, b"; synthetic fixture only\r\n[ScalabilityGroups]\r\nsg.ShadowQuality=1 ; keep\nsg.ViewDistanceQuality=2\rOther=no-change");
        f.apply(t, noop).unwrap();
        assert_eq!(target(&f), edited);
        let applied = journal(&f);
        assert!(matches_snapshot(&initial, &applied.before));
        assert_eq!(applied.after.id, f.view(Entry::Settings, MAX_BYTES).unwrap().id);
        assert_eq!(applied.phase, Phase::Applied);
        assert_eq!(f.undo(noop), Ok(Recovery::Restored));
        assert_eq!(target(&f), FIXTURE);
        assert_eq!(f.undo(noop), Ok(Recovery::Restored));
        assert_eq!(journal(&f).phase, Phase::Undone);
        assert_eq!(fs::read_dir(&f.path).unwrap().count(), 3);
    }

    #[test]
    fn utf16_bom_and_original_bytes_are_restored_exactly() {
        let f = Fixture::new().unwrap();
        let body = "[ScalabilityGroups]\r\nsg.ShadowQuality=3 ; 雪🧊\nunknown=É\r";
        let initial = [vec![0xff, 0xfe], body.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()].concat();
        fs::write(f.item(Entry::Settings), &initial).unwrap();
        let t = ticket(&f);
        let expected = t.after.clone();
        f.apply(t, noop).unwrap();
        assert_eq!(target(&f), expected);
        assert_eq!(f.undo(noop), Ok(Recovery::Restored));
        assert_eq!(target(&f), initial);
    }

    #[test]
    fn changed_bytes_and_foreign_preview_are_refused_before_journal() {
        let f = Fixture::new().unwrap();
        let unrelated = Fixture::new().unwrap();
        let t = ticket(&f);
        assert_eq!(unrelated.apply(t, noop), Err(Err::StalePreview));
        assert!(!unrelated.item(Entry::Journal).exists());
        let t = ticket(&f);
        fs::write(f.item(Entry::Settings), b"external").unwrap();
        assert_eq!(f.apply(t, noop), Err(Err::StalePreview));
        assert_eq!(target(&f), b"external");
        assert!(!f.item(Entry::Journal).exists());
    }

    #[test]
    fn same_bytes_but_replaced_node_are_stale() {
        let f = Fixture::new().unwrap();
        let t = ticket(&f);
        let staged = Stage::new(&f, Entry::SettingsStage, FIXTURE).unwrap();
        assert_ne!(staged.id, t.before.id);
        os::replace(&f, Entry::SettingsStage, Entry::Settings).unwrap();
        assert_eq!(target(&f), FIXTURE);
        assert_eq!(f.apply(t, noop), Err(Err::StalePreview));
        assert!(!f.item(Entry::Journal).exists());
    }

    #[test]
    fn cooperative_lock_lifetime_refuses_a_second_transaction() {
        let f = Fixture::new().unwrap();
        let guard = f.lock().unwrap();
        assert_eq!(f.preview(Preset::Visual).err(), Some(Err::Busy));
        drop(guard);
        assert!(f.preview(Preset::Visual).is_ok());
    }

    #[test]
    fn pre_rename_interruption_does_not_change_config_or_repeat_apply() {
        let f = Fixture::new().unwrap();
        let t = ticket(&f);
        assert_eq!(f.apply(t, stop(Point::AfterIntent)), Err(Err::Interrupted(Point::AfterIntent)));
        assert_eq!(target(&f), FIXTURE);
        assert_eq!(journal(&f).phase, Phase::Prepared);
        assert_eq!(f.recovery(), Ok(Recovery::NotApplied));
        assert_eq!(f.undo(noop), Ok(Recovery::NotApplied));
        assert_eq!(f.apply(ticket(&f), noop), Err(Err::ExistingJournal));
        assert!(!f.item(Entry::SettingsStage).exists());
    }

    #[test]
    fn post_rename_interruption_reconciles_then_restores_on_explicit_undo() {
        let f = Fixture::new().unwrap();
        let t = ticket(&f);
        let edited = t.after.clone();
        assert_eq!(f.apply(t, stop(Point::AfterReplace)), Err(Err::Interrupted(Point::AfterReplace)));
        assert_eq!(target(&f), edited);
        assert_eq!(journal(&f).phase, Phase::Prepared);
        assert_eq!(f.recovery(), Ok(Recovery::Applied));
        assert_eq!(target(&f), edited); // reconciliation did not undo
        assert_eq!(journal(&f).phase, Phase::Applied);
        assert_eq!(f.undo(noop), Ok(Recovery::Restored));
        assert_eq!(target(&f), FIXTURE);
    }

    #[test]
    fn before_undo_replace_interruption_requires_new_explicit_undo() {
        let f = Fixture::new().unwrap();
        let t = ticket(&f);
        let edited = t.after.clone();
        f.apply(t, noop).unwrap();
        assert_eq!(f.undo(stop(Point::AfterIntent)), Err(Err::Interrupted(Point::AfterIntent)));
        assert_eq!(journal(&f).phase, Phase::UndoIntent);
        assert_eq!(target(&f), edited);
        assert_eq!(f.recovery(), Ok(Recovery::Applied));
        assert_eq!(target(&f), edited);
        assert_eq!(f.undo(noop), Ok(Recovery::Restored));
        assert_eq!(target(&f), FIXTURE);
    }

    #[test]
    fn actual_final_history_refusal_after_restoring_bytes_is_metadata_only_retry() {
        let f = Fixture::new().unwrap();
        f.apply(ticket(&f), noop).unwrap();
        let path = f.item(Entry::Journal);
        let attrs = path.metadata().unwrap().permissions();
        assert_eq!(f.undo(|point| {
            if point == Point::FinalHistory {
                let mut read_only = attrs.clone();
                read_only.set_readonly(true);
                fs::set_permissions(&path, read_only).unwrap();
            }
            Ok(())
        }), Err(Err::HistoryPending));
        let restored = f.view(Entry::Settings, MAX_BYTES).unwrap();
        assert_eq!(restored.bytes, FIXTURE);
        assert_eq!(journal(&f).phase, Phase::UndoIntent);
        fs::set_permissions(&path, attrs).unwrap();
        assert_eq!(f.recovery(), Ok(Recovery::Restored));
        assert_eq!(journal(&f).phase, Phase::Undone);
        assert!(matches_snapshot(&restored, &f.view(Entry::Settings, MAX_BYTES).unwrap()));
    }

    #[test]
    fn outside_edit_during_apply_precheck_is_preserved() {
        let f = Fixture::new().unwrap();
        assert_eq!(f.apply(ticket(&f), |point| {
            if point == Point::BeforeReplace { fs::write(f.item(Entry::Settings), b"concurrent edit").unwrap(); }
            Ok(())
        }), Err(Err::Conflict));
        assert_eq!(target(&f), b"concurrent edit");
        assert_eq!(f.recovery(), Err(Err::Conflict));
    }

    #[test]
    fn outside_edit_during_undo_precheck_and_after_completed_apply_never_overwritten() {
        let f = Fixture::new().unwrap();
        f.apply(ticket(&f), noop).unwrap();
        assert_eq!(f.undo(|point| {
            if point == Point::BeforeReplace { fs::write(f.item(Entry::Settings), b"new personal value").unwrap(); }
            Ok(())
        }), Err(Err::Conflict));
        assert_eq!(target(&f), b"new personal value");
        assert_eq!(f.recovery(), Err(Err::Conflict));
        assert_eq!(f.undo(noop), Err(Err::Conflict));
        assert_eq!(target(&f), b"new personal value");
    }

    #[test]
    fn post_replace_outside_mutation_is_unconfirmed_and_not_automatically_reverted() {
        let f = Fixture::new().unwrap();
        assert_eq!(f.apply(ticket(&f), |point| {
            if point == Point::AfterReplace { fs::write(f.item(Entry::Settings), b"post-rename writer").unwrap(); }
            Ok(())
        }), Err(Err::Uncertain));
        assert_eq!(target(&f), b"post-rename writer");
        assert_eq!(f.undo(noop), Err(Err::Conflict));
    }

    #[test]
    fn bytes_equal_to_before_do_not_mask_an_unverified_undo() {
        let f = Fixture::new().unwrap();
        f.apply(ticket(&f), noop).unwrap();
        assert_eq!(f.undo(stop(Point::AfterIntent)), Err(Err::Interrupted(Point::AfterIntent)));
        // A non-cooperating writer copies old bytes into the still-applied
        // inode. Undo never ran; identity disambiguates this case.
        fs::write(f.item(Entry::Settings), FIXTURE).unwrap();
        assert_eq!(f.recovery(), Err(Err::Conflict));
        assert_eq!(journal(&f).phase, Phase::UndoIntent);
        assert_eq!(target(&f), FIXTURE);
    }

    #[test]
    fn corrupt_torn_duplicate_and_stage_residue_never_trigger_undo() {
        let f = Fixture::new().unwrap();
        let t = ticket(&f);
        let after = t.after.clone();
        f.apply(t, noop).unwrap();
        let file = f.item(Entry::Journal);
        let encoded = fs::read(&file).unwrap();
        for bytes in [encoded[..7].to_vec(), [encoded.clone(), vec![0]].concat(), {
            let mut mutated = encoded.clone();
            mutated[40] ^= 0x80;
            mutated
        }] {
            fs::write(&file, bytes).unwrap();
            assert_eq!(f.undo(noop), Err(Err::CorruptJournal));
            assert_eq!(target(&f), after);
        }
        let mut rec = Record::decode(&encoded, f.seq, f.stamp.0, f.kind).unwrap();
        rec.after.bytes[0] = b'Z'; // even valid CRC alone can't bless the after image
        fs::write(&file, rec.encode()).unwrap();
        assert_eq!(f.undo(noop), Err(Err::CorruptJournal));
        fs::write(&file, &encoded).unwrap();
        let duplicate = f.path.join("duplicate.journal");
        fs::write(&duplicate, &encoded).unwrap();
        assert_eq!(f.undo(noop), Err(Err::Residue));
        assert_eq!(target(&f), after);
        fs::remove_file(duplicate).unwrap();
        fs::write(f.item(Entry::SettingsStage), &after).unwrap();
        assert_eq!(f.recovery(), Err(Err::Residue));
        assert_eq!(target(&f), after);
    }

    #[test]
    fn hardlinked_target_and_journal_are_refused() {
        let a = Fixture::new().unwrap();
        let b = Fixture::new().unwrap();
        let t = ticket(&a);
        let alias = b.path.join("alias");
        fs::hard_link(a.item(Entry::Settings), &alias).unwrap();
        assert_eq!(a.apply(t, noop), Err(Err::UnsafePath));
        assert_eq!(fs::read(&alias).unwrap(), FIXTURE);
        fs::remove_file(&alias).unwrap();
        a.apply(ticket(&a), noop).unwrap();
        fs::hard_link(a.item(Entry::Journal), &alias).unwrap();
        let after = target(&a);
        assert_eq!(a.undo(noop), Err(Err::CorruptJournal));
        assert_eq!(target(&a), after);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn symlinked_target_and_root_redirection_are_refused_without_touching_sentinel() {
        use std::os::unix::fs::symlink;
        let a = Fixture::new().unwrap();
        let b = Fixture::new().unwrap();
        let other = b.item(Entry::Settings);
        let t = ticket(&a);
        fs::remove_file(a.item(Entry::Settings)).unwrap();
        symlink(&other, a.item(Entry::Settings)).unwrap();
        assert_eq!(a.apply(t, noop), Err(Err::UnsafePath));
        assert_eq!(fs::read(&other).unwrap(), FIXTURE);
        fs::remove_file(a.item(Entry::Settings)).unwrap();
        fs::write(a.item(Entry::Settings), FIXTURE).unwrap();
        let original = a.path.with_extension("moved");
        fs::rename(&a.path, &original).unwrap();
        symlink(&b.path, &a.path).unwrap();
        assert_eq!(a.preview(Preset::Balanced).err(), Some(Err::UnsafePath));
        assert_eq!(target(&b), FIXTURE);
        fs::remove_file(&a.path).unwrap();
        fs::rename(original, &a.path).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn actual_windows_locked_node_refuses_apply_and_undo_without_unlock_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        // Real Windows share denial, not a mocked API return. Keep the handle
        // alive through the only attempted same-volume MoveFileExW.
        let guard = |f: &Fixture| OpenOptions::new().read(true).share_mode(1)
            .open(f.item(Entry::Settings)).unwrap();
        let a = Fixture::new().unwrap();
        let t = ticket(&a);
        let apply_blocker = guard(&a);
        let refused = a.apply(t, noop);
        assert!(matches!(refused, Err(Err::RenameRefused(5 | 32 | 33))), "{refused:?}");
        assert_eq!(target(&a), FIXTURE);
        assert_eq!(journal(&a).phase, Phase::Prepared);
        assert_eq!(a.recovery(), Ok(Recovery::NotApplied));
        assert!(!a.item(Entry::SettingsStage).exists());
        drop(apply_blocker);
        assert_eq!(target(&a), FIXTURE);

        let b = Fixture::new().unwrap();
        let t = ticket(&b);
        let expected = t.after.clone();
        b.apply(t, noop).unwrap();
        let undo_blocker = guard(&b);
        let refused = b.undo(noop);
        assert!(matches!(refused, Err(Err::RenameRefused(5 | 32 | 33))), "{refused:?}");
        assert_eq!(target(&b), expected);
        assert_eq!(journal(&b).phase, Phase::UndoIntent);
        assert_eq!(b.recovery(), Ok(Recovery::Applied));
        assert!(!b.item(Entry::SettingsStage).exists());
        drop(undo_blocker);
        assert_eq!(target(&b), expected); // no silent retry
        assert_eq!(b.undo(noop), Ok(Recovery::Restored)); // separate explicit operation
        assert_eq!(target(&b), FIXTURE);
    }
}

// This read-only measurement is part of the private synthetic test harness.
#[cfg(test)]
#[path = "fixture_metadata.rs"]
mod fixture_metadata;

#[cfg(test)]
#[path = "fixture_stk_tests.rs"]
mod fixture_stk_tests;
