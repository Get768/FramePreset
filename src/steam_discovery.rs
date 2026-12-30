//! Offline, bounded, read-only Steam discovery for FramePreset.
//! The caller decides when to scan. No process access, executable launch,
//! drive enumeration, config edits, network access, or registry writes.
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

const MAX_INPUTS: usize = 16;
const MAX_LIBRARIES: usize = 32;
const MAX_SCAN_ENTRIES: usize = 2048;
const MAX_MANIFESTS: usize = 768;
const MAX_CANDIDATES: usize = 700;
const MAX_ISSUES: usize = 128;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_LIBRARY_BYTES: usize = 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_KV_ITEMS: usize = 40_000;
const MAX_KV_DEPTH: usize = 20;
const MAX_VALUE_BYTES: usize = 8192;
const MAX_PROFILE_ENTRIES: usize = 256;
const INSTALLED: u32 = 4;
const KNOWN_RUNTIME_TOOL: u32 = 228980;

/// Catalog expansion is allowed only for explicitly provided client paths.
/// A user-picked Steam library scans that library only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LauncherPath {
    SteamClient(PathBuf),
    SteamLibrary(PathBuf),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SteamOrigin {
    pub library: PathBuf,
    pub manifest: PathBuf,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupportedProfile {
    Frostpunk2,
    HollowKnight,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProfileConcern {
    ExecutableOrMarkerUnverified,
    KnownAntiCheatMarker,
    InstallInspectionIncomplete,
}

/// This is a narrow on-disk identification, not publisher authentication,
/// permission to modify a file/process, or proof of absent anti-cheat.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProfileStatus {
    Unsupported,
    MonitorOnly(ProfileConcern),
    Verified { profile: SupportedProfile, executable: PathBuf },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GameCandidate {
    pub title: String,
    pub app_id: u32,
    pub local_path: PathBuf,
    pub origin: SteamOrigin,
    pub profile: ProfileStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IssueKind {
    InvalidRoot,
    LibraryCatalogUnreadable,
    InvalidLibraryPath,
    LibraryUnreadable,
    ManifestUnreadable,
    InvalidManifest,
    InstallDirectoryUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveryIssue {
    pub path: PathBuf,
    pub kind: IssueKind,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiscoveryReport {
    pub games: Vec<GameCandidate>,
    pub issues: Vec<DiscoveryIssue>,
    pub truncated: bool,
}

impl DiscoveryReport {
    fn issue(&mut self, path: &Path, kind: IssueKind) {
        if self.issues.len() < MAX_ISSUES {
            self.issues.push(DiscoveryIssue { path: path.into(), kind });
        } else {
            self.truncated = true;
        }
    }
}

#[derive(Default)]
struct Budget {
    bytes: usize,
    manifests: usize,
}

impl Budget {
    fn read(&mut self, path: &Path, cap: usize) -> io::Result<Vec<u8>> {
        let cap = cap.min(MAX_BYTES.saturating_sub(self.bytes));
        let file = open_checked_file(path)?;
        if file.metadata()?.len() > cap as u64 || !single_link(&file)? {
            return Err(invalid("Steam metadata exceeds its size budget or is multiply linked"));
        }
        let mut bytes = Vec::new();
        file.take(cap as u64 + 1).read_to_end(&mut bytes)?;
        self.bytes = self.bytes.saturating_add(bytes.len());
        if bytes.len() > cap {
            return Err(invalid("Steam metadata grew beyond its size budget"));
        }
        Ok(bytes)
    }
}

/// Bounded scan of explicit Steam client and library roots. Existing local
/// directories are required; selected drive roots and network paths are not read.
/// Report.truncated signals caps; issues are separate from "no games installed".
pub fn discover_steam(inputs: &[LauncherPath]) -> DiscoveryReport {
    let mut report = DiscoveryReport { truncated: inputs.len() > MAX_INPUTS, ..Default::default() };
    let mut budget = Budget::default();
    let mut seen_libraries = HashSet::new();
    let mut libraries = Vec::new();
    for input in inputs.iter().take(MAX_INPUTS) {
        let (root, read_catalog) = match input {
            LauncherPath::SteamClient(root) => (root, true),
            LauncherPath::SteamLibrary(root) => (root, false),
        };
        if !is_selected_root(root) || checked(root, Node::Directory).is_err() {
            report.issue(root, IssueKind::InvalidRoot);
            continue;
        }
        if !add_library(root, &mut libraries, &mut seen_libraries, &mut report) {
            break;
        }
        if !read_catalog {
            continue;
        }
        let catalog = root.join("steamapps").join("libraryfolders.vdf");
        let text = match budget.read(&catalog, MAX_LIBRARY_BYTES) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                report.issue(&catalog, IssueKind::LibraryCatalogUnreadable);
                continue;
            }
        };
        let Some((extra, partial)) = parse_catalog(&text) else {
            report.issue(&catalog, IssueKind::LibraryCatalogUnreadable);
            continue;
        };
        report.truncated |= partial;
        for path in extra {
            if !is_selected_root(&path) || checked(&path, Node::Directory).is_err() {
                report.issue(&path, IssueKind::InvalidLibraryPath);
                continue;
            }
            if !add_library(&path, &mut libraries, &mut seen_libraries, &mut report) {
                break;
            }
        }
    }

    let mut seen_installs = HashSet::new();
    'libraries: for library in libraries {
        let apps = library.join("steamapps");
        let (mut entries, complete) = match directory_prefix(&apps, MAX_SCAN_ENTRIES) {
            Ok(v) => v,
            Err(_) => {
                report.issue(&apps, IssueKind::LibraryUnreadable);
                continue;
            }
        };
        if !complete {
            report.truncated = true;
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, manifest) in entries {
            let Some(app_id) = name.to_str().and_then(manifest_appid) else { continue };
            if app_id == KNOWN_RUNTIME_TOOL {
                continue;
            }
            if budget.manifests >= MAX_MANIFESTS || budget.bytes >= MAX_BYTES
                || report.games.len() >= MAX_CANDIDATES
            {
                report.truncated = true;
                break 'libraries;
            }
            budget.manifests += 1;
            let bytes = match budget.read(&manifest, MAX_MANIFEST_BYTES) {
                Ok(v) => v,
                Err(_) => {
                    report.issue(&manifest, IssueKind::ManifestUnreadable);
                    continue;
                }
            };
            let Some(info) = parse_app(&bytes, app_id) else {
                report.issue(&manifest, IssueKind::InvalidManifest);
                continue;
            };
            if !info.installed {
                continue;
            }
            let root = apps.join("common").join(info.dir);
            if checked(&root, Node::Directory).is_err() {
                report.issue(&root, IssueKind::InstallDirectoryUnavailable);
                continue;
            }
            if !seen_installs.insert((app_id, path_key(&root))) {
                continue;
            }
            let profile = verify_profile(app_id, &root);
            report.games.push(GameCandidate {
                title: info.title, app_id, local_path: root, origin: SteamOrigin { library: library.clone(), manifest }, profile,
            });
        }
    }
    // Normalize each title once, not twice per comparison. Keep the
    // existing case-insensitive title, AppID, then displayed-path ordering.
    report.games.sort_by_cached_key(|game|
        (game.title.to_lowercase(), game.app_id, game.local_path.clone()));
    report
}

fn add_library(path: &Path, libraries: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, report: &mut DiscoveryReport) -> bool {
    if !seen.insert(path_key(path)) {
        return true;
    }
    if libraries.len() == MAX_LIBRARIES {
        report.truncated = true;
        return false;
    }
    libraries.push(path.into());
    true
}

fn path_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    { PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase()) }
    #[cfg(not(windows))]
    { path.into() }
}

fn manifest_appid(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let raw = lower.strip_prefix("appmanifest_")?.strip_suffix(".acf")?;
    canonical_id(raw)
}

fn canonical_id(raw: &str) -> Option<u32> {
    if raw.is_empty() || raw.len() > 10 || raw.starts_with('0') || !raw.bytes().all(|v| v.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn leaf(name: &str) -> bool {
    if name.is_empty() || name.len() > 800 || name.chars().count() > 200 || name.ends_with([' ', '.'])
        || name.chars().any(|c| c.is_control() || matches!(c, '/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'))
    { return false; }
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$") {
        return false;
    }
    !stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|tail| matches!(tail, "1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"))
}

fn is_selected_root(path: &Path) -> bool {
    lexical_local(path) && path.parent().is_some() && path.file_name().is_some()
}

fn lexical_local(path: &Path) -> bool {
    if !path.is_absolute() || path.as_os_str().len() > 4096
        || path.to_str().map_or(true, |v| v.starts_with("//"))
    {
        return false;
    }
    let mut count = 0;
    for component in path.components() {
        count += 1;
        if count > 100 {
            return false;
        }
        match component {
            Component::Normal(name) if name.to_str().is_some_and(leaf) => {}
            Component::RootDir => {}
            #[cfg(windows)]
            Component::Prefix(prefix) if matches!(prefix.kind(), std::path::Prefix::Disk(_)) => {}
            _ => return false,
        }
    }
    true
}

#[derive(Clone, Copy)]
enum Node { File, Directory }

fn invalid(message: &'static str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message) }

fn is_link(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() { return true; }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Reject junctions, mounted/reparse directories and cloud placeholders.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    { false }
}

fn checked(path: &Path, kind: Node) -> io::Result<Metadata> {
    if !lexical_local(path) || !native_local_drive(path) {
        return Err(invalid("not a supported local path"));
    }
    let chain: Vec<&Path> = path.ancestors().collect();
    for p in chain.iter().rev() {
        // Windows Path::ancestors includes a non-absolute prefix such as C:.
        if !p.is_absolute() { continue; }
        let meta = fs::symlink_metadata(p)?;
        if is_link(&meta) || (*p != path && !meta.is_dir()) {
            return Err(invalid("linked or non-directory path component"));
        }
        if *p == path {
            if !match kind { Node::File => meta.is_file(), Node::Directory => meta.is_dir() } {
                return Err(invalid("unexpected local object type"));
            }
            return Ok(meta);
        }
    }
    Err(invalid("missing absolute path"))
}

fn open_checked_file(path: &Path) -> io::Result<File> {
    let before = checked(path, Node::File)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000 | 0x800); // O_NOFOLLOW | O_NONBLOCK for a final-hop race.
    }
    let file = options.open(path)?;
    let after = file.metadata()?;
    if !after.is_file() || is_link(&after) || !unchanged_metadata(&before, &after) {
        return Err(invalid("file changed while opening"));
    }
    // Recheck the recorded location after open. This is not a general
    // anti-TOCTOU guarantee for concurrently hostile trees.
    let present = checked(path, Node::File)?;
    if !unchanged_metadata(&present, &after) {
        return Err(invalid("file path no longer matches"));
    }
    Ok(file)
}

fn unchanged_metadata(before: &Metadata, after: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.dev(), before.ino()) != (after.dev(), after.ino()) { return false; }
    }
    before.len() == after.len() && before.modified().ok() == after.modified().ok()
}

fn directory_prefix(path: &Path, max: usize) -> io::Result<(Vec<(std::ffi::OsString, PathBuf)>, bool)> {
    checked(path, Node::Directory)?;
    let mut rows = Vec::new();
    for entry in fs::read_dir(path)? {
        if rows.len() == max { return Ok((rows, false)); }
        let e = entry?;
        rows.push((e.file_name(), e.path()));
    }
    Ok((rows, true))
}

#[cfg(not(windows))]
fn native_local_drive(_path: &Path) -> bool { true }

#[cfg(windows)]
fn native_local_drive(path: &Path) -> bool {
    use std::path::Prefix;
    #[link(name = "kernel32")]
    extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    let root = [u16::from(letter), 58, 92, 0];
    // DRIVE_REMOVABLE, DRIVE_FIXED or DRIVE_RAMDISK. Mapped network drives fail closed.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

/// Classify one explicitly selected standalone x64 Windows Unity build by
/// local structural evidence only. Never grants a writable profile, launches
/// the executable, scans siblings, or attests signature/anti-cheat status.
pub fn standalone_unity_monitor_hint(exe: &Path) -> bool {
    let Some(name) = exe.file_name().and_then(OsStr::to_str) else { return false };
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    let Some(root) = exe.parent().filter(|p| is_selected_root(p)) else { return false };
    if !ext.eq_ignore_ascii_case("exe") || !leaf(stem) { return false; }
    let player = root.join("UnityPlayer.dll");
    let boot = root.join(format!("{stem}_Data")).join("boot.config");
    read_windows_image_header(exe, true, false).is_ok()
        && read_windows_image_header(&player, true, true).is_ok()
        && checked(&boot, Node::File).is_ok_and(|m| (1..=64 * 1024).contains(&m.len()))
}

fn godot_prefix(file:&mut File)->bool {
    let mut prefix=[0u8;12];
    if file.read_exact(&mut prefix).is_err() || &prefix[..4]!=b"GDPC" {return false;}
    let format=u32::from_le_bytes(prefix[4..8].try_into().unwrap());
    let major=u32::from_le_bytes(prefix[8..12].try_into().unwrap());
    matches!((format,major),(1,3)|(2..=3,4))
}

fn godot_embedded_footer(file:&mut File,header_end:u64)->io::Result<bool>{
    // Check only the documented Godot EOF footer and its pointed-to prefix.
    // PE-section-only or post-signed layouts without this footer remain unknown.
    let len=file.metadata()?.len();
    let Some(footer)=len.checked_sub(12) else{return Ok(false);};
    if footer<header_end{return Ok(false);}
    file.seek(SeekFrom::Start(footer))?;
    let mut tail=[0u8;12];
    file.read_exact(&mut tail)?;
    if &tail[8..]!=b"GDPC"{return Ok(false);}
    let pack_bytes=u64::from_le_bytes(tail[..8].try_into().unwrap());
    let Some(start)=footer.checked_sub(pack_bytes) else{return Ok(false);};
    if pack_bytes<88||start<header_end{return Ok(false);}
    file.seek(SeekFrom::Start(start))?;
    Ok(godot_prefix(file))
}

/// Read-only hint for a selected Windows executable with a separate same-name
/// Godot pack or the recognized EOF-embedded layout. Only header identifiers
/// are read; this never opens the pack index, launches a process or grants edits.
/// Format reference: https://github.com/godotengine/godot/blob/4.3-stable/core/io/file_access_pack.cpp
pub fn standalone_godot_monitor_hint(exe:&Path)->bool{
    let Some(name)=exe.file_name().and_then(OsStr::to_str) else{return false;};
    let Some((stem,ext))=name.rsplit_once('.') else{return false;};
    let Some(root)=exe.parent().filter(|p|is_selected_root(p)) else{return false;};
    if !ext.eq_ignore_ascii_case("exe")||!leaf(stem){return false;}
    let Ok(mut image)=open_checked_file(exe) else{return false;};
    if !single_link(&image).unwrap_or(false){return false;}
    let Ok(header_end)=read_image_header(&mut image,true,false) else{return false;};
    if let Ok(mut separate)=open_checked_file(&root.join(format!("{stem}.pck"))){
        if single_link(&separate).unwrap_or(false)&&separate.metadata().is_ok_and(|m|m.len()>=88)
            &&godot_prefix(&mut separate){return true;}
    }
    godot_embedded_footer(&mut image,header_end).unwrap_or(false)
}

/// A deliberately narrow hint for a selected Windows packaged Unreal root
/// executable. The same-named project directory must contain regular, nonempty
/// Pak metadata. We never open Pak content, inspect asset indexes, launch the
/// program, or infer publisher identity, engine version, protection or consent.
/// Layout reference: https://dev.epicgames.com/documentation/en-us/unreal-engine/packaging-your-project
pub fn standalone_unreal_monitor_hint(exe: &Path) -> bool {
    const MAX_PAK_ENTRIES: usize = 256;
    let Some(name) = exe.file_name().and_then(OsStr::to_str) else { return false; };
    let Some((stem, ext)) = name.rsplit_once('.') else { return false; };
    let Some(root) = exe.parent().filter(|p| is_selected_root(p)) else { return false; };
    if !ext.eq_ignore_ascii_case("exe") || !leaf(stem) ||
        read_windows_image_header(exe, true, false).is_err() { return false; }
    let paks = root.join(stem).join("Content").join("Paks");
    let Ok((entries, complete)) = directory_prefix(&paks, MAX_PAK_ENTRIES) else { return false; };
    complete && entries.into_iter().any(|(name, path)| {
        name.to_str().is_some_and(|s| leaf(s) && Path::new(s).extension()
            .and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case("pak")))
            && checked(&path, Node::File).is_ok_and(|m| m.len() > 0)
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StandaloneHint {
    Unknown, Unity, Godot, Unreal, UnityGodotConflict, MultipleMarkers,
}
fn combine_standalone_hints(unity: bool, godot: bool, unreal: bool) -> StandaloneHint {
    use StandaloneHint::*;
    match (unity, godot, unreal) {
        (false, false, false) => Unknown,
        (true, false, false) => Unity,
        (false, true, false) => Godot,
        (false, false, true) => Unreal,
        (true, true, false) => UnityGodotConflict,
        _ => MultipleMarkers,
    }
}
/// All results are informational. No result admits a settings profile.
pub fn standalone_monitor_hint(exe: &Path) -> StandaloneHint {
    combine_standalone_hints(standalone_unity_monitor_hint(exe),
        standalone_godot_monitor_hint(exe), standalone_unreal_monitor_hint(exe))
}

#[cfg(test)]
mod standalone_unity_tests {
    use super::*;
    fn header(dll: bool, machine: u16) -> Vec<u8> {
        let mut pe = vec![0u8; 90];
        pe[..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&machine.to_le_bytes());
        pe[86..88].copy_from_slice(&(if dll { 0x2002u16 } else { 2u16 }).to_le_bytes());
        pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes());
        pe
    }

    #[test]
    fn exact_unreal_root_package_hint_is_bounded_and_never_opens_paks() {
        let root = std::env::temp_dir().join(format!(
            "FramePreset Unreal 東京 {}", std::process::id()));
        fs::create_dir(&root).expect("unique test directory");
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let exe = root.join("Game 名.exe");
        let paks = root.join("Game 名/Content/Paks");
        fs::create_dir_all(&paks).unwrap();
        let data = paks.join("Game 名-Windows.pak");
        let original = header(false, 0x8664);
        fs::write(&exe, &original).unwrap();
        assert_eq!(standalone_monitor_hint(&exe), StandaloneHint::Unknown);
        fs::create_dir(&data).unwrap();
        assert!(!standalone_unreal_monitor_hint(&exe));
        fs::remove_dir(&data).unwrap();
        fs::write(&data, b"").unwrap();
        assert!(!standalone_unreal_monitor_hint(&exe));
        fs::write(&data, b"opaque fixture bytes").unwrap();
        let stamp = fs::metadata(&data).unwrap().modified().unwrap();
        assert_eq!(standalone_monitor_hint(&exe), StandaloneHint::Unreal);
        assert_eq!(fs::read(&data).unwrap(), b"opaque fixture bytes");
        assert_eq!(fs::metadata(&data).unwrap().modified().unwrap(), stamp);
        assert_eq!(fs::read(&exe).unwrap(), original);
        #[cfg(unix)] {
            let outside = root.join("unrelated.pak");
            fs::rename(&data, &outside).unwrap();
            std::os::unix::fs::symlink(&outside, &data).unwrap();
            assert!(!standalone_unreal_monitor_hint(&exe));
            fs::remove_file(&data).unwrap();
            fs::rename(&outside, &data).unwrap();
            assert!(standalone_unreal_monitor_hint(&exe));
        }
        let wrong = root.join("Other.exe");
        fs::copy(&exe, &wrong).unwrap();
        assert!(!standalone_unreal_monitor_hint(&wrong));

        let dll = root.join("UnityPlayer.dll");
        let boot = root.join("Game 名_Data/boot.config");
        fs::create_dir(boot.parent().unwrap()).unwrap();
        fs::write(&dll, header(true, 0x8664)).unwrap();
        fs::write(&boot, b"opaque").unwrap();
        assert_eq!(standalone_monitor_hint(&exe), StandaloneHint::MultipleMarkers);
        fs::remove_file(dll).unwrap();

        // The entire directory must fit its small listing budget. A positive
        // entry in an incomplete listing never preempts that limit.
        for n in 0..256 { fs::write(paks.join(format!("extra-{n}.txt")), b"x").unwrap(); }
        assert!(!standalone_unreal_monitor_hint(&exe));
        fs::remove_file(paks.join("extra-0.txt")).unwrap();
        assert!(standalone_unreal_monitor_hint(&exe));
        fs::hard_link(&exe, root.join("alias.exe")).unwrap();
        assert!(!standalone_unreal_monitor_hint(&exe));
    }

    #[test]
    fn standalone_multiple_engine_hints_never_choose_a_single_engine() {
        use StandaloneHint::*;
        assert_eq!(combine_standalone_hints(true, true, false), UnityGodotConflict);
        for values in [(true, false, true), (false, true, true), (true, true, true)] {
            assert_eq!(combine_standalone_hints(values.0, values.1, values.2), MultipleMarkers);
        }
    }

    #[test]
    fn exact_selected_godot_companion_header_is_read_only() {
        let root = std::env::temp_dir().join(format!(
            "FramePreset Godot 遊戲 {}", std::process::id()));
        fs::create_dir(&root).expect("unique test directory");
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let exe = root.join("独立 Game.exe");
        let pck = root.join("独立 Game.pck");
        fs::write(&exe, header(false, 0x8664)).unwrap();
        assert!(!standalone_godot_monitor_hint(&exe));
        let mut bytes=[0u8;100];
        bytes[..4].copy_from_slice(b"GDPC");
        for (format,major,expected) in [(1u32,3u32,true),(2,4,true),(3,4,true),(1,4,false),(3,3,false),(99,4,false)] {
            bytes[4..8].copy_from_slice(&format.to_le_bytes());
            bytes[8..12].copy_from_slice(&major.to_le_bytes());
            fs::write(&pck,bytes).unwrap();
            let modified=fs::metadata(&pck).unwrap().modified().unwrap();
            assert_eq!(standalone_godot_monitor_hint(&exe),expected);
            assert_eq!(fs::read(&pck).unwrap(),bytes);
            assert_eq!(fs::metadata(&pck).unwrap().modified().unwrap(),modified);
        }
        bytes[4..8].copy_from_slice(&1u32.to_le_bytes());
        bytes[8..12].copy_from_slice(&3u32.to_le_bytes());
        fs::write(&pck,&bytes[..12]).unwrap();
        assert!(!standalone_godot_monitor_hint(&exe));
        fs::write(&pck,bytes).unwrap();
        let other=root.join("other.exe");
        fs::write(&other,header(false,0x8664)).unwrap();
        assert!(!standalone_godot_monitor_hint(&other));
        fs::write(&exe,header(true,0x8664)).unwrap();
        assert!(!standalone_godot_monitor_hint(&exe));
    }

    #[test]
    fn godot_embedded_footer_is_bounded_and_read_only() {
        let root=std::env::temp_dir().join(format!("FramePreset embedded 東京 {}",std::process::id()));
        fs::create_dir(&root).expect("unique test directory");
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let exe=root.join("Embedded 遊戲.exe");
        let fixture=|size:u64,format:u32,major:u32,magic:[u8;4],machine:u16,dll:bool|{
            let mut out=header(dll,machine);
            let start=out.len();
            out.resize(start+100,0);
            out[start..start+4].copy_from_slice(b"GDPC");
            out[start+4..start+8].copy_from_slice(&format.to_le_bytes());
            out[start+8..start+12].copy_from_slice(&major.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&magic);
            out
        };
        let good=fixture(100,2,4,*b"GDPC",0x8664,false);
        for (contents,accept) in [
            (good.clone(),true),(fixture(100,1,3,*b"GDPC",0x8664,false),true),
            (fixture(100,3,4,*b"GDPC",0x8664,false),true),
            (fixture(u64::MAX,2,4,*b"GDPC",0x8664,false),false),
            (fixture(101,2,4,*b"GDPC",0x8664,false),false),
            (fixture(99,2,4,*b"GDPC",0x8664,false),false),
            (fixture(12,2,4,*b"GDPC",0x8664,false),false),
            (fixture(100,1,4,*b"GDPC",0x8664,false),false),
            (fixture(100,2,4,*b"FAKE",0x8664,false),false),
            (fixture(100,2,4,*b"GDPC",0xaa64,false),false),
            (fixture(100,2,4,*b"GDPC",0x8664,true),false),
            (good[..good.len()-1].to_vec(),false),
        ] {
            fs::write(&exe,&contents).unwrap();
            let stamp=fs::metadata(&exe).unwrap().modified().unwrap();
            assert_eq!(standalone_godot_monitor_hint(&exe),accept);
            assert_eq!(fs::read(&exe).unwrap(),contents);
            assert_eq!(fs::metadata(&exe).unwrap().modified().unwrap(),stamp);
        }
        let linked=root.join("Hard link.exe");
        fs::write(&exe,&good).unwrap();
        fs::hard_link(&exe,&linked).unwrap();
        assert!(!standalone_godot_monitor_hint(&linked));
        assert!(!standalone_godot_monitor_hint(&exe));
    }

    #[test]
    fn exact_selected_unity_triplet_is_read_only() {
        let root = std::env::temp_dir().join(format!(
            "FramePreset Unity 遊戲 {}", std::process::id()));
        fs::create_dir(&root).expect("unique test directory");
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let exe = root.join("Game 名.exe");
        let dll = root.join("UnityPlayer.dll");
        let boot = root.join("Game 名_Data/boot.config");
        fs::create_dir(boot.parent().unwrap()).unwrap();
        fs::write(&exe, header(false, 0x8664)).unwrap();
        fs::write(&dll, header(true, 0x8664)).unwrap();
        assert!(!standalone_unity_monitor_hint(&exe));
        fs::write(&boot, b"gc-max-time-slice=3\n").unwrap();
        let fingerprint = |path: &Path| (fs::read(path).unwrap(), fs::metadata(path).unwrap().modified().unwrap());
        let before = [&exe, &dll, &boot].map(|p| fingerprint(p));
        assert!(standalone_unity_monitor_hint(&exe));
        assert_eq!(before, [&exe, &dll, &boot].map(|p| fingerprint(p)));
        let wrong = root.join("Different.exe");
        fs::copy(&exe, &wrong).unwrap();
        assert!(!standalone_unity_monitor_hint(&wrong)); // No matching data directory.
        fs::write(&dll, header(false, 0x8664)).unwrap();
        assert!(!standalone_unity_monitor_hint(&exe)); // EXE disguised as DLL.
        fs::write(&dll, header(true, 0xaa64)).unwrap();
        assert!(!standalone_unity_monitor_hint(&exe)); // Wrong machine.
        fs::write(&dll, header(true, 0x8664)).unwrap();
        fs::write(&boot, vec![0u8; 65537]).unwrap();
        assert!(!standalone_unity_monitor_hint(&exe));
        #[cfg(unix)] {
            let other = root.join("other");
            fs::rename(&boot, &other).unwrap();
            std::os::unix::fs::symlink(other, &boot).unwrap();
            assert!(!standalone_unity_monitor_hint(&exe));
        }
    }
}

fn read_profile_executable(path: &Path, x64_required: bool) -> io::Result<()> {
    read_windows_image_header(path, x64_required, false)
}

fn read_windows_image_header(path: &Path, x64_required: bool, expect_dll: bool) -> io::Result<()> {
    let mut file = open_checked_file(path)?;
    if !single_link(&file)? {
        return Err(invalid("multiply linked executable"));
    }
    read_image_header(&mut file,x64_required,expect_dll).map(|_|())
}

fn read_image_header(file: &mut File,x64_required:bool,expect_dll:bool)->io::Result<u64>{
    // A small DOS/COFF sanity check, not a loader, hash allowlist or signature verifier.
    // Read at most 90 header bytes at the already-verified fixed game path.
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)?;
    let pe = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    if &dos[..2] != b"MZ" || !(64..=1024*1024).contains(&pe) || pe+26 > file.metadata()?.len() {
        return Err(invalid("missing bounded PE header"));
    }
    file.seek(SeekFrom::Start(pe))?;
    let mut coff = [0u8; 26];
    file.read_exact(&mut coff)?;
    let machine = u16::from_le_bytes([coff[4], coff[5]]);
    let flags = u16::from_le_bytes([coff[22], coff[23]]);
    let magic = u16::from_le_bytes([coff[24], coff[25]]);
    if &coff[..4] != b"PE\0\0" || flags & 0x0002 == 0 || (flags & 0x2000 != 0) != expect_dll
        || !((machine == 0x8664 && magic == 0x20b) || (!x64_required && machine == 0x014c && magic == 0x10b))
    {
        return Err(invalid("not a supported Windows executable header"));
    }
    Ok(pe+26)
}

#[cfg(unix)]
fn single_link(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink() == 1)
}

#[cfg(windows)]
fn windows_file_identity(file: &File) -> io::Result<Option<(u32, u32, u32)>> {
    use crate::windows_abi::{FileInfo, GetFileInformationByHandle};
    use std::os::windows::io::AsRawHandle;
    let mut info = std::mem::MaybeUninit::<FileInfo>::uninit();
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) };
    if ok == 0 { return Err(io::Error::last_os_error()); }
    let info = unsafe { info.assume_init() };
    Ok((info.attrs & 0x400 == 0 && info.links == 1).then_some((info.volume, info.index_hi, info.index_lo)))
}

#[cfg(windows)]
fn single_link(file: &File) -> io::Result<bool> {
    Ok(windows_file_identity(file)?.is_some())
}

#[cfg(not(any(windows, unix)))]
fn single_link(_file: &File) -> io::Result<bool> { Ok(false) }

fn verify_profile(id: u32, root: &Path) -> ProfileStatus {
    let (profile, executable, marker, marker_kind, plugin) = match id {
        1601580 => (
            SupportedProfile::Frostpunk2,
            root.join("Frostpunk2").join("Binaries").join("Win64").join("Frostpunk2-Win64-Shipping.exe"),
            root.join("Frostpunk2").join("Content"),
            Node::Directory,
            root.join("Frostpunk2").join("Plugins"),
        ),
        367520 => (
            SupportedProfile::HollowKnight,
            root.join("hollow_knight.exe"),
            root.join("UnityPlayer.dll"),
            Node::File,
            root.join("hollow_knight_Data").join("Plugins"),
        ),
        _ => return ProfileStatus::Unsupported,
    };
    if read_profile_executable(&executable, profile == SupportedProfile::Frostpunk2).is_err() || checked(&marker, marker_kind).is_err() {
        return ProfileStatus::MonitorOnly(ProfileConcern::ExecutableOrMarkerUnverified);
    }
    let mut probes = vec![root];
    if let Some(parent) = executable.parent().filter(|v| *v != root) { probes.push(parent); }
    probes.push(plugin.as_path());
    for path in probes {
        match directory_prefix(path, MAX_PROFILE_ENTRIES) {
            Ok((entries, complete)) => {
                if entries.iter().any(|(name, _)| protected_marker(name)) {
                    return ProfileStatus::MonitorOnly(ProfileConcern::KnownAntiCheatMarker);
                }
                if !complete {
                    return ProfileStatus::MonitorOnly(ProfileConcern::InstallInspectionIncomplete);
                }
            }
            Err(e) if path == plugin.as_path() && e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return ProfileStatus::MonitorOnly(ProfileConcern::InstallInspectionIncomplete),
        }
    }
    ProfileStatus::Verified { profile, executable }
}

fn protected_marker(name: &OsStr) -> bool {
    let Some(name) = name.to_str().map(str::to_ascii_lowercase) else { return false };
    ["easyanticheat", "easy_anti_cheat", "battleye", "vanguard", "vgk.", "vgc.", "eaanticheat", "eaaanticheat", "equ8"]
        .iter().any(|stem| name.starts_with(stem))
        || matches!(name.as_str(), "start_protected_game.exe" | "beservice.exe" | "bedaisy.sys" | "vgtray.exe")
        || name.ends_with("_be.exe")
}

#[derive(Debug)]
enum Value { Text(String), Object(BTreeMap<String, Value>) }

impl Value {
    fn object(&self) -> Option<&BTreeMap<String, Value>> {
        match self { Self::Object(v) => Some(v), _ => None }
    }

    fn text(&self) -> Option<&str> {
        match self { Self::Text(v) => Some(v), _ => None }
    }
}

enum Token { Word(String), Open, Close }

struct Lexer<'a> {
    src: &'a [u8],
    at: usize,
    items: usize,
}

impl<'a> Lexer<'a> {
    fn token(&mut self) -> Result<Option<Token>, ()> {
        loop {
            let Some(ch) = self.src.get(self.at) else { return Ok(None) };
            if ch.is_ascii_whitespace() {
                self.at += 1;
            } else if self.src[self.at..].starts_with(b"//") {
                self.at += 2;
                while self.src.get(self.at).is_some_and(|b| !matches!(b, b'\r' | b'\n')) {
                    self.at += 1;
                }
            } else {
                break;
            }
        }
        self.items += 1;
        if self.items > MAX_KV_ITEMS { return Err(()); }
        let ch = self.src[self.at];
        self.at += 1;
        let token = match ch {
            b'{' => Token::Open,
            b'}' => Token::Close,
            b'"' => {
                let mut out = Vec::new();
                loop {
                    let byte = *self.src.get(self.at).ok_or(())?;
                    self.at += 1;
                    if byte == b'"' { break; }
                    if byte.is_ascii_control() || out.len() >= MAX_VALUE_BYTES { return Err(()); }
                    if byte == b'\\' {
                        if let Some(b'\\' | b'"') = self.src.get(self.at) {
                            out.push(self.src[self.at]);
                            self.at += 1;
                            continue;
                        }
                    }
                    out.push(byte);
                }
                Token::Word(String::from_utf8(out).map_err(|_| ())?)
            }
            // No includes, base merges, or conditional blocks. Never interpret a directive.
            b'#' | b'[' | b']' => return Err(()),
            _ => {
                let start = self.at - 1;
                while self.src.get(self.at).is_some_and(|b| !b.is_ascii_whitespace()
                    && !matches!(b, b'{'|b'}'|b'"'))
                {
                    if self.at - start >= MAX_VALUE_BYTES { return Err(()); }
                    self.at += 1;
                }
                let s = std::str::from_utf8(&self.src[start..self.at]).map_err(|_| ())?;
                if s.contains(|c: char| c.is_control() || matches!(c, '[' | ']')) { return Err(()); }
                Token::Word(s.to_owned())
            }
        };
        Ok(Some(token))
    }

    fn fields(&mut self, depth: usize) -> Result<BTreeMap<String, Value>, ()> {
        if depth > MAX_KV_DEPTH { return Err(()); }
        let mut result = BTreeMap::new();
        loop {
            let key = match self.token()? {
                None if depth == 0 => return Ok(result),
                Some(Token::Close) if depth != 0 => return Ok(result),
                Some(Token::Word(w)) if !w.is_empty() => w.to_ascii_lowercase(),
                _ => return Err(()),
            };
            let value = match self.token()? {
                Some(Token::Word(w)) => Value::Text(w),
                Some(Token::Open) => Value::Object(self.fields(depth+1)?),
                _ => return Err(()),
            };
            if result.insert(key, value).is_some() { return Err(()); }
        }
    }
}

fn decode(bytes: &[u8]) -> Option<String> {
    let text = if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        if b.len() % 2 != 0 { return None; }
        let wide: Vec<u16> = b.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        String::from_utf16(&wide).ok()?
    } else if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        if b.len() % 2 != 0 { return None; }
        let wide: Vec<u16> = b.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect();
        String::from_utf16(&wide).ok()?
    } else {
        std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).ok()?.to_owned()
    };
    (!text.contains('\0')).then_some(text)
}

fn parse(bytes: &[u8]) -> Option<BTreeMap<String, Value>> {
    let text = decode(bytes)?;
    Lexer { src: text.as_bytes(), at: 0, items: 0 }.fields(0).ok()
}

fn parse_catalog(bytes: &[u8]) -> Option<(Vec<PathBuf>, bool)> {
    let kv = parse(bytes)?;
    let fields = kv.get("libraryfolders")?.object()?;
    let mut paths = Vec::new();
    let mut truncated = false;
    for (_, value) in fields.iter().filter(|(k,_)| !k.is_empty() && k.len() <= 10 && k.bytes().all(|c| c.is_ascii_digit())) {
        let path = value.text().or_else(|| value.object()?.get("path")?.text());
        if let Some(path) = path.filter(|v| !v.is_empty()) {
            if paths.len() == MAX_LIBRARIES {
                truncated = true;
                break;
            }
            paths.push(PathBuf::from(path));
        }
    }
    Some((paths, truncated))
}

struct AppInfo {
    title: String,
    dir: String,
    installed: bool,
}

fn parse_app(bytes: &[u8], expected: u32) -> Option<AppInfo> {
    let kv = parse(bytes)?;
    let kv = kv.get("appstate")?.object()?;
    let get = |name| kv.get(name)?.text();
    let app_id = canonical_id(get("appid")?)?;
    let title: String = get("name")?.split_whitespace().collect::<Vec<_>>().join(" ").chars()
        .filter(|&c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(180).collect();
    let dir = get("installdir")?;
    let flags = get("stateflags")?;
    if app_id != expected || title.is_empty() || !leaf(dir) || flags.len() > 10
        || !flags.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let flags: u32 = flags.parse().ok()?;
    Some(AppInfo { title, dir: dir.into(), installed: flags & INSTALLED != 0 })
}

/// Optional Windows Steam client hints: one known HKCU key in each WOW64
/// view, plus the standard Program Files client location. Does not scan until
/// the caller gives the returned values to discover_steam.
#[cfg(windows)]
pub fn windows_steam_client_hints() -> Vec<LauncherPath> {
    use std::ffi::c_void;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(hkey: isize, sub_key: *const u16, value: *const u16, flags: u32,
                        kind: *mut u32, data: *mut c_void, byte_len: *mut u32) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    const RRF_SUBKEY_WOW6464KEY: u32 = 0x0001_0000;
    const RRF_SUBKEY_WOW6432KEY: u32 = 0x0002_0000;
    const RRF_ZEROONFAILURE: u32 = 0x2000_0000;
    let key: Vec<u16> = "Software\\Valve\\Steam".encode_utf16().chain([0]).collect();
    let name: Vec<u16> = "SteamPath".encode_utf16().chain([0]).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |p: PathBuf| {
        if is_selected_root(&p) && seen.insert(path_key(&p)) {
            out.push(LauncherPath::SteamClient(p));
        }
    };
    for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
        let mut value = [0u16; 2048];
        let mut byte_len = (2 * value.len()) as u32;
        let flags = RRF_RT_REG_SZ | RRF_ZEROONFAILURE | view;
        // REG_SZ only, fixed local key; there is no expansion, glob, or registry write.
        let rc = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), flags,
                         std::ptr::null_mut(), value.as_mut_ptr().cast(), &mut byte_len)
        };
        if rc == 0 {
            if let Some(path) = decode_registry_path(&value, byte_len) { add(path); }
        }
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles(x86)").or_else(|| std::env::var_os("ProgramFiles")) {
        add(PathBuf::from(program_files).join("Steam"));
    }
    out
}

#[cfg(not(windows))]
pub fn windows_steam_client_hints() -> Vec<LauncherPath> { Vec::new() }

#[cfg(any(windows, test))]
fn decode_registry_path(value: &[u16], byte_len: u32) -> Option<PathBuf> {
    if byte_len < 4 || byte_len % 2 != 0 { return None; }
    let units = value.get(..byte_len as usize / 2)?;
    let raw = units.strip_suffix(&[0])?;
    if raw.contains(&0) { return None; }
    let text = String::from_utf16(raw).ok()?;
    Some(PathBuf::from(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let id = SERIAL.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("framepreset-steam-{}-{time}-{id}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn path(&self, suffix: impl AsRef<Path>) -> PathBuf { self.0.join(suffix) }
        fn dir(&self, suffix: &str) -> PathBuf {
            let path = self.path(suffix);
            fs::create_dir_all(&path).unwrap();
            path
        }
        fn write(&self, suffix: impl AsRef<Path>, content: impl AsRef<[u8]>) -> PathBuf {
            let path = self.path(suffix);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }
        fn install(&self, library: &str, id: u32, title: &str, dir: &str, state_flags: u32) -> PathBuf {
            self.write(format!("{library}/steamapps/appmanifest_{id}.acf"),
                format!("\"AppState\"\r\n{{\r\n \"appid\" \"{id}\"\r\n \"name\" \"{title}\"\r\n \"installdir\" \"{dir}\"\r\n \"StateFlags\" \"{state_flags}\"\r\n}}\r\n"));
            self.dir(&format!("{library}/steamapps/common/{dir}"))
        }
        fn hollow(&self, library: &str) -> PathBuf {
            let game = self.install(library, 367520, "Hollow Knight", "Hollow Knight", 4);
            self.write(game.join("hollow_knight.exe"), synthetic_pe(true));
            self.write(game.join("UnityPlayer.dll"), b"synthetic engine marker");
            game
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    // Structural header fixture only. It contains no runnable machine code.
    fn synthetic_pe(x64: bool) -> [u8; 128] {
        let mut bytes = [0u8; 128];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60]=64;
        bytes[64..68].copy_from_slice(&[80, 69, 0, 0]);
        let (machine, magic) = if x64 { (0x8664u16, 0x020bu16) } else { (0x014cu16, 0x010bu16) };
        bytes[68..70].copy_from_slice(&machine.to_le_bytes());
        bytes[86..88].copy_from_slice(&2u16.to_le_bytes());
        bytes[88..90].copy_from_slice(&magic.to_le_bytes());
        bytes
    }

    fn escaped(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"")
    }

    #[test]
    fn client_reads_both_catalog_shapes_and_deduplicates_library_inputs() {
        let f = Fixture::new();
        let base = f.install("Steam client", 501, "Base", "Base", 4);
        let hk = f.hollow("Библиотека ñ");
        let fr = f.install("Second library", 1601580, "Frostpunk 2", "Frostpunk2", 4);
        f.write(fr.join("Frostpunk2/Binaries/Win64/Frostpunk2-Win64-Shipping.exe"), synthetic_pe(true));
        fs::create_dir_all(fr.join("Frostpunk2/Content")).unwrap();
        let one = escaped(&f.path("Библиотека ñ"));
        let two = escaped(&f.path("Second library"));
        f.write("Steam client/steamapps/libraryfolders.vdf",
            format!("\u{feff}\"libraryfolders\"\r\n{{\r\n\"0\" \"{one}\"\r\n\"1\" {{ \"path\" \"{two}\" \"apps\" {{\"1601580\" \"100\"}} }}\r\n}}\r\n"));
        let result = discover_steam(&[
            LauncherPath::SteamClient(f.path("Steam client")),
            LauncherPath::SteamLibrary(f.path("Second library")),
        ]);
        assert_eq!(result.games.len(), 3);
        assert!(result.issues.is_empty() && !result.truncated);
        assert_eq!(result.games[0].local_path, base);
        assert_eq!(result.games[0].profile, ProfileStatus::Unsupported);
        assert_eq!(result.games[1].profile, ProfileStatus::Verified {
            profile: SupportedProfile::Frostpunk2,
            executable: fr.join("Frostpunk2/Binaries/Win64/Frostpunk2-Win64-Shipping.exe")
        });
        assert_eq!(result.games[2].profile, ProfileStatus::Verified {
            profile: SupportedProfile::HollowKnight,
            executable: hk.join("hollow_knight.exe")
        });
    }

    #[test]
    fn title_app_id_and_path_order_are_independent_of_scan_order() {
        let f = Fixture::new();
        let lower_path = f.install("A library", 200, "Äther", "First", 4);
        let higher_path = f.install("Z library", 200, "äTHER", "Second", 4);
        let lower_id = f.install("Z library", 100, "ÄTHER", "Earlier ID", 4);
        let first = f.install("Z library", 900, "Zoo", "Ascii First", 4);
        let a = LauncherPath::SteamLibrary(f.path("A library"));
        let z = LauncherPath::SteamLibrary(f.path("Z library"));
        for order in [[&a, &z], [&z, &a]] {
            let inputs = order.map(|root| (*root).clone());
            let found = discover_steam(&inputs);
            assert!(found.issues.is_empty() && !found.truncated);
            let visible: Vec<_> = found.games.iter().map(|g| &g.local_path).collect();
            assert_eq!(visible, [&first, &lower_id, &lower_path, &higher_path]);
        }
    }

    #[test]
    fn explicit_library_never_follows_its_client_catalog() {
        let f = Fixture::new();
        f.install("picked", 111, "Picked", "Picked", 4);
        f.hollow("not picked library");
        f.write("picked/steamapps/libraryfolders.vdf", format!(
            "\"libraryfolders\" {{\"1\" \"{}\"}}", escaped(&f.path("not picked library"))));
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("picked"))]);
        assert_eq!(result.games.iter().map(|g| g.app_id).collect::<Vec<_>>(), vec![111]);
    }

    #[test]
    fn vdf_escaped_quotes_unescaped_windows_slashes_comments_and_unicode() {
        let input = br#"
            "libraryfolders" {
                // Older Steam stored the path directly.
                "0" "D:\SteamLibrary"
                "1" { "path" "E:\\More Games" }
                "note" "a \"quoted\" phrase"
            }
        "#;
        let parsed = parse(input).unwrap();
        let layout = parsed.get("libraryfolders").unwrap().object().unwrap();
        assert_eq!(layout.get("0").unwrap().text(), Some(r"D:\SteamLibrary"));
        assert_eq!(layout.get("1").unwrap().object().unwrap().get("path").unwrap().text(), Some(r"E:\More Games"));
        assert_eq!(layout.get("note").unwrap().text(), Some("a \"quoted\" phrase"));
        let txt = "\"AppState\" {\"appid\" \"333\" \"name\" \"Élan 日本語\" \"installdir\" \"Élan 日本語\" \"StateFlags\" \"4\"}";
        let mut le = vec![0xFF, 0xFE];
        let mut be = vec![0xFE, 0xFF];
        for u in txt.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes()); be.extend_from_slice(&u.to_be_bytes());
        }
        for format in [&le, &be] {
            let restored = parse_app(format, 333).unwrap();
            assert_eq!(restored.title, "Élan 日本語");
            assert_eq!(restored.dir, "Élan 日本語");
        }
        le.push(0);
        assert!(parse_app(&le, 333).is_none());
    }

    #[test]
    fn malformed_ambiguous_and_external_directives_fail_closed() {
        let inputs: &[&[u8]] = &[
            b"#include \"other.vdf\"",
            b"\"AppState\" { #base \"other.vdf\" }",
            b"\"AppState\" { \"appid\" \"1\" \"AppID\" \"2\" }",
            b"\"AppState\" { \"appid\" \"1\"",
            b"\"AppState\" { \"appid\" }",
            b"\"AppState\" { \"key\" \"unterminated }",
            b"\"AppState\" { \"key\" \"x\" [$WIN32] }",
            b"\"AppState\" { \"key\" \"\x00hidden\" }",
            b"\"AppState\" { \"key\" \"\xff\" }",
            &[0xFF, 0xFE, 0x00, 0xD8],
        ];
        for input in inputs { assert!(parse(input).is_none(), "{input:?}"); }
        let nested = format!("{}{}", "\"next\"{".repeat(MAX_KV_DEPTH + 1), "}".repeat(MAX_KV_DEPTH + 1));
        assert!(parse(nested.as_bytes()).is_none());
        let long = format!("\"word\" \"{}\"", "x".repeat(MAX_VALUE_BYTES + 1));
        assert!(parse(long.as_bytes()).is_none());
    }

    #[test]
    fn windows_leaf_policy_forbids_dos_devices_streams_and_traversal() {
        for invalid in ["", ".", "..", "aux.dat", "NUL  .txt", "com1", "COM¹.bin", "LPT³.txt",
            "CONIN$", "conout$.txt", "C:sneak", "thing/", "a\\b", "trail.", "trail ", "x|y",
            "line\nbreak", "NUL\u{0}hidden", "two\tparts"]
        {
            assert!(!leaf(invalid), "{invalid:?}");
        }
        for valid in ["普通", "настройки", "Élan", "Hollow Knight", "COM10", "Cobalt", "name.with.dots"] {
            assert!(leaf(valid), "{valid:?}");
        }
    }

    #[test]
    fn manifest_id_state_and_install_leaf_are_checked() {
        let f = Fixture::new();
        f.install("s", 450, "Bad ID", "Fake", 4);
        let path = f.path("s/steamapps/appmanifest_450.acf");
        let text = fs::read_to_string(&path).unwrap().replace("\"450\"", "\"440\"");
        fs::write(&path, text).unwrap();
        f.install("s", 460, "Not installed", "Partial", 2);
        f.install("s", 470, "Installed and updating", "Real", 260);
        f.write("s/steamapps/appmanifest_999.acf", br#""AppState" {
            "appid" "999" "name" "Untrusted" "installdir" ".." "StateFlags" "4"
        }"#);
        f.write("s/steamapps/appmanifest_1001.acf", br#""AppState" {
            "appid" "1001" "name" "Untrusted" "installdir" "C:trap" "StateFlags" "4"
        }"#);
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert_eq!(result.games.iter().map(|g| g.app_id).collect::<Vec<_>>(), vec![470]);
        assert_eq!(result.issues.iter().filter(|v| v.kind == IssueKind::InvalidManifest).count(), 3);
    }

    #[test]
    fn exact_executable_only_and_protected_sibling_stays_monitor_only() {
        let f = Fixture::new();
        let hk = f.hollow("s");
        let fr = f.install("s", 1601580, "Frostpunk 2", "Frostpunk2", 4);
        f.write(fr.join("Frostpunk2/Binaries/Win64/Unrelated-Win64-Shipping.exe"), b"not expected");
        fs::create_dir_all(fr.join("Frostpunk2/Content")).unwrap();
        fs::create_dir_all(hk.join("hollow_knight_Data/Plugins/EasyAntiCheat_EOS")).unwrap();
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert_eq!(result.games[0].profile, ProfileStatus::MonitorOnly(ProfileConcern::ExecutableOrMarkerUnverified));
        assert_eq!(result.games[1].profile, ProfileStatus::MonitorOnly(ProfileConcern::KnownAntiCheatMarker));
    }

    #[test]
    fn wrong_exe_headers_and_architecture_never_qualify() {
        let f = Fixture::new();
        let hk = f.hollow("s");
        let fr = f.install("s", 1601580, "Frostpunk 2", "Frostpunk2", 4);
        f.write(hk.join("hollow_knight.exe"), b"not a PE");
        f.write(fr.join("Frostpunk2/Binaries/Win64/Frostpunk2-Win64-Shipping.exe"), synthetic_pe(false));
        fs::create_dir_all(fr.join("Frostpunk2/Content")).unwrap();
        let result=discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert_eq!(result.games.len(),2);
        for g in result.games {
            assert_eq!(g.profile, ProfileStatus::MonitorOnly(ProfileConcern::ExecutableOrMarkerUnverified));
        }
    }

    #[test]
    fn extra_anticheat_scan_entries_make_profile_incomplete_not_green() {
        let f = Fixture::new();
        let hk = f.hollow("s");
        for i in 0..MAX_PROFILE_ENTRIES {
            f.write(hk.join(format!("extra-{i}")), b"");
        }
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert_eq!(result.games[0].profile, ProfileStatus::MonitorOnly(ProfileConcern::InstallInspectionIncomplete));
    }

    #[test]
    fn linked_game_executable_is_not_a_verified_profile() {
        let f = Fixture::new();
        let hk = f.hollow("s");
        let exe = hk.join("hollow_knight.exe");
        if fs::hard_link(exe, hk.join("duplicate.exe")).is_err() { return; }
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert_eq!(result.games[0].profile, ProfileStatus::MonitorOnly(ProfileConcern::ExecutableOrMarkerUnverified));
    }

    #[cfg(unix)]
    #[test]
    fn link_and_drive_root_inputs_do_not_escape() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        let actual = f.hollow("s");
        f.dir("bad/steamapps/common");
        f.write("bad/steamapps/appmanifest_367520.acf", b"\"AppState\" { \"appid\" \"367520\" \"name\" \"Link\" \"installdir\" \"linked\" \"StateFlags\" \"4\" }");
        symlink(actual, f.path("bad/steamapps/common/linked")).unwrap();
        symlink(f.path("s"), f.path("linked client")).unwrap();
        let result = discover_steam(&[
            LauncherPath::SteamLibrary(f.path("bad")),
            LauncherPath::SteamClient(f.path("linked client")),
            LauncherPath::SteamClient(PathBuf::from("/")),
            LauncherPath::SteamClient(PathBuf::from("//network/share")),
        ]);
        assert!(result.games.is_empty());
        assert_eq!(result.issues.iter().filter(|v| v.kind == IssueKind::InvalidRoot).count(), 3);
        assert!(result.issues.iter().any(|v| v.kind == IssueKind::InstallDirectoryUnavailable));
    }

    #[test]
    fn oversized_library_reports_truncation_without_changing_manifests() {
        let f = Fixture::new();
        // A single real directory, reused by distinct fabricated app IDs. No
        // installed game, process launch, launcher catalog or real account.
        for index in 0..=MAX_CANDIDATES {
            let id = 10000 + index as u32;
            f.install("Synthetic Steam", id, &format!("Fixture {id}"), "Fixture", 4);
        }
        let manifest_dir = f.path("Synthetic Steam/steamapps");
        let before: Vec<_> = (0..=MAX_CANDIDATES).map(|index| {
            let path = manifest_dir.join(format!("appmanifest_{}.acf", 10000 + index));
            let bytes = fs::read(&path).unwrap();
            let stamp = fs::metadata(&path).unwrap().modified().unwrap();
            (path, bytes, stamp)
        }).collect();
        let found = discover_steam(&[LauncherPath::SteamLibrary(f.path("Synthetic Steam"))]);
        assert!(found.truncated && found.issues.is_empty());
        assert_eq!(found.games.len(), MAX_CANDIDATES);
        assert!(found.games.iter().enumerate().all(|(index, game)|
            game.app_id == 10000 + index as u32 && game.profile == ProfileStatus::Unsupported));
        assert!(before.into_iter().all(|(path, bytes, stamp)|
            fs::read(&path).unwrap() == bytes && fs::metadata(&path).unwrap().modified().unwrap() == stamp));
    }

    #[test]
    fn caps_catalog_paths_and_oversize_metadata() {
        let f = Fixture::new();
        let mut input = String::from("\"libraryfolders\" {");
        for i in 0..MAX_LIBRARIES+7 { input.push_str(&format!("\"{i}\" \"/tmp/example {i}\"\n")); }
        input.push('}');
        let (paths, truncated) = parse_catalog(input.as_bytes()).unwrap();
        assert_eq!(paths.len(), MAX_LIBRARIES);
        assert!(truncated);
        f.write("s/steamapps/appmanifest_404.acf", vec![b' '; MAX_MANIFEST_BYTES + 1]);
        let result = discover_steam(&[LauncherPath::SteamLibrary(f.path("s"))]);
        assert!(result.games.is_empty());
        assert_eq!(result.issues[0].kind, IssueKind::ManifestUnreadable);
    }

    #[test]
    fn registry_decoder_checks_exact_byte_length_and_unicode() {
        let text = "C:\\Библиотека\\Steam";
        let buf: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let len = (2 * buf.len()) as u32;
        assert_eq!(decode_registry_path(&buf, len), Some(PathBuf::from(text)));
        assert_eq!(decode_registry_path(&buf, len - 1), None); // Odd size.
        assert_eq!(decode_registry_path(&buf, len - 2), None); // No NUL.
        assert_eq!(decode_registry_path(&buf, len + 2), None); // Outside buffer.
        assert_eq!(decode_registry_path(&[65, 0, 66, 0], 8), None); // Embedded NUL.
        assert_eq!(decode_registry_path(&[0xD800, 0], 4), None); // Lone surrogate.
    }

    #[cfg(windows)]
    #[test]
    fn native_windows_lexical_prefix_refusals() {
        for v in [r"C:drive-relative", r"\\server\share\Steam", r"\\?\C:\Steam", r"\\.\C:\Steam", r"C:\Steam\..\Elsewhere", r"C:\Steam\nul.txt"] {
            assert!(!lexical_local(Path::new(v)), "{v}");
        }
        assert!(lexical_local(Path::new(r"C:\Игры\Steam")));
        assert!(!is_selected_root(Path::new(r"C:\")));
        // Not enumerating or reading the host registry in this unit test.
    }

    #[cfg(not(windows))]
    #[test]
    fn windows_default_discovery_does_not_run_on_posix() {
        assert!(windows_steam_client_hints().is_empty());
    }
}

// Fresh verification of one selected row, never another library scan.
#[cfg(any(windows, test))]
pub(crate) fn check_frostpunk2_preview(game: &GameCandidate) -> Result<(), ProfileStatus> {
    const ID: u32 = 1601580;
    let unverified = || ProfileStatus::MonitorOnly(ProfileConcern::ExecutableOrMarkerUnverified);
    if game.app_id != ID { return Err(ProfileStatus::Unsupported); }
    if !matches!(&game.profile, ProfileStatus::Verified { profile: SupportedProfile::Frostpunk2, .. }) {
        return Err(match game.profile {
            ProfileStatus::MonitorOnly(_) => game.profile.clone(),
            _ => unverified(),
        });
    }
    let apps = game.origin.library.join("steamapps");
    if !is_selected_root(&game.origin.library)
        || game.origin.manifest.parent() != Some(apps.as_path())
        || game.origin.manifest.file_name().and_then(OsStr::to_str).and_then(manifest_appid) != Some(ID)
        || game.local_path.parent() != Some(apps.join("common").as_path())
    { return Err(unverified()); }
    let bytes = read_preview_file(&game.origin.manifest, MAX_MANIFEST_BYTES).map_err(|_| unverified())?;
    let info = parse_app(&bytes, ID).filter(|v| v.installed).ok_or_else(unverified)?;
    if game.local_path != apps.join("common").join(&info.dir) || !exact_manifest_lines(&bytes, &info.dir) {
        return Err(unverified());
    }
    let status = verify_profile(ID, &game.local_path);
    if status == game.profile { Ok(()) } else {
        Err(match status {
            ProfileStatus::MonitorOnly(_) => status,
            _ => unverified(),
        })
    }
}

// 0.9.3 additionally requires unique whole physical lines for these fields,
// even if a shadowing copy appears in a nested object.
#[cfg(any(windows, test))]
fn exact_manifest_lines(bytes: &[u8], dir: &str) -> bool {
    let Some(text) = decode(bytes) else { return false; };
    let mut found = [false; 2];
    let whitespace = [' ', '\t'];
    for line in text.split(['\r', '\n']) {
        let line = line.trim_matches(whitespace);
        let Some((field, tail)) = line.strip_prefix('"').and_then(|v| v.split_once('"')) else { continue; };
        let idx = match field.chars().map(|c| match c { 'ı' | 'İ' => 'i', 'ſ' => 's', _ => c.to_ascii_lowercase() }).collect::<String>().as_str() {
            "appid" => 0,
            "installdir" => 1,
            _ => continue,
        };
        let body = tail.trim_start_matches(whitespace);
        if body.len() == tail.len() { continue; }
        let Some(value) = body.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else { continue; };
        if value.is_empty() || value.contains('"') { continue; }
        if value != ["1601580", dir][idx] || found[idx] { return false; }
        found[idx] = true;
    }
    found == [true, true]
}

#[cfg(any(windows, test))]
#[derive(Debug)]
pub(crate) enum PreviewReadError { Unavailable, Limit }
#[cfg(any(windows, test))]
impl From<io::Error> for PreviewReadError {
    fn from(_: io::Error) -> Self { Self::Unavailable }
}

#[cfg(all(unix, test))]
fn preview_identity(file: &File) -> io::Result<Option<(u64, u64)>> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok((meta.nlink() == 1).then_some((meta.dev(), meta.ino())))
}

// Bounded read-only. Reopening detects ordinary replacement, not hostile ABA.
#[cfg(any(windows, test))]
pub(crate) fn read_preview_file(path: &Path, cap: usize) -> Result<Vec<u8>, PreviewReadError> {
    use PreviewReadError::{Limit, Unavailable};
    #[cfg(windows)]
    use windows_file_identity as preview_identity;
    #[cfg(not(any(windows, unix)))]
    fn preview_identity(_file: &File) -> io::Result<Option<()>> { Ok(None) }
    if cap > 512 * 1024 { return Err(Limit); }
    let file = open_checked_file(path)?;
    let identity = preview_identity(&file)?.ok_or(Unavailable)?;
    let before = file.metadata()?;
    let stamp = before.modified()?;
    if before.len() > cap as u64 { return Err(Limit); }
    let mut raw = Vec::with_capacity(before.len() as usize);
    (&file).take(cap as u64 + 1).read_to_end(&mut raw)?;
    if raw.len() > cap { return Err(Limit); }
    if raw.len() as u64 != before.len() { return Err(Unavailable); }
    let after = file.metadata()?;
    let present = open_checked_file(path)?;
    let present_meta = present.metadata()?;
    if after.len() != before.len() || present_meta.len() != before.len()
        || after.modified()? != stamp || present_meta.modified()? != stamp
        || preview_identity(&file)? != Some(identity) || preview_identity(&present)? != Some(identity)
    { return Err(Unavailable); }
    Ok(raw)
}

#[path = "standalone_catalog.rs"]
pub mod standalone_catalog;
