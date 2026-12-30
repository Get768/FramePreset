//! Read-only observation of one already-open settings leaf. This does not
//! validate the path chain, profile, volume locality, game, or a write lease.
#![allow(dead_code)] // Not connected to preview or to a production adapter.

use super::{slot_name::{self, MAX_PATH_UNITS}, target::{Identity, Slot}, MAX_BYTES};
use std::io;

const DIRECTORY: u32 = 0x10;
const DEVICE: u32 = 0x40;
const REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Leaf {
    pub id: Identity,
    pub size: u64,
    pub last_write: u64,
    pub links: u32,
    pub attrs: u32,
}

fn valid(info: Leaf) -> bool {
    info.id.volume != 0 && info.id.file != [0; 16]
        && info.links == 1 && (1..=MAX_BYTES as u64).contains(&info.size)
        && info.attrs & (DIRECTORY | DEVICE | REPARSE_POINT) == 0
}

// Directory link counts and lengths are not governed by the leaf rules.
fn ordinary_directory(info: Leaf) -> bool {
    info.id.volume != 0 && info.id.file != [0; 16]
        && info.attrs & DIRECTORY != 0
        && info.attrs & (DEVICE | REPARSE_POINT) == 0
}

fn slot_from_dirs(profile: Leaf, parent: Leaf) -> Option<Slot> {
    if !ordinary_directory(profile) || !ordinary_directory(parent)
        || profile.id.volume != parent.id.volume || profile.id == parent.id {
        return None;
    }
    Some(Slot { profile: profile.id, parent: parent.id })
}

fn consistent(first: Leaf, last: Leaf, bytes: usize) -> bool {
    valid(first) && first == last && first.size == bytes as u64
}

fn bounded_name(buf: &[u16], reported: usize) -> Option<&[u16]> {
    if reported == 0 || reported > MAX_PATH_UNITS || buf.get(reported) != Some(&0) {
        return None;
    }
    let name = &buf[..reported];
    slot_name::normal_path(name).then_some(name)
}

fn slot_refused() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Settings directory identity does not match approval")
}

// This pairs observations; the caller must separately establish that all
// handles name the intended chain and that the volume is fixed local NTFS.
fn read_for_slot(
    approved: Slot, mut observe_slot: impl FnMut() -> io::Result<Slot>,
    read_leaf: impl FnOnce() -> io::Result<(Leaf, Vec<u8>)>,
) -> io::Result<(Leaf, Vec<u8>)> {
    if observe_slot()? != approved {
        return Err(slot_refused());
    }
    let (leaf, bytes) = read_leaf()?;
    if leaf.id.volume != approved.parent.volume
        || !consistent(leaf, leaf, bytes.len())
        || observe_slot()? != approved
    {
        return Err(slot_refused());
    }
    Ok((leaf, bytes))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NamedObservation {
    slot: Slot,
    leaf: Leaf,
    profile: Vec<u16>,
    parent: Vec<u16>,
    name: Vec<u16>,
}

fn read_exact_staged<H>(
    approved: Slot, handle: &mut H,
    mut inspect: impl FnMut(&H) -> io::Result<NamedObservation>,
    read_leaf: impl FnOnce(&mut H) -> io::Result<(Leaf, Vec<u8>)>,
) -> io::Result<(Leaf, Vec<u8>)> {
    let first = inspect(handle)?;
    if !valid(first.leaf) || !slot_name::matches_staged_config(
        approved, first.slot, first.leaf.id, &first.profile, &first.parent, &first.name,
    ) {
        return Err(slot_refused());
    }
    let (leaf, bytes) = read_leaf(handle)?;
    if !consistent(first.leaf, leaf, bytes.len()) || inspect(handle)? != first {
        return Err(slot_refused());
    }
    Ok((leaf, bytes))
}

// Sequence the two fixed child opens only after each independently approved
// identity has been confirmed. No caller-supplied path or name reaches the
// native child open. The final reader rechecks held handles before and after.
fn read_staged_children<H, T>(
    approved: Slot, profile: &H,
    observe_profile: impl FnOnce(&H) -> io::Result<Identity>,
    open_parent: impl FnOnce(&H) -> io::Result<H>,
    observe_parent: impl FnOnce(&H, &H) -> io::Result<Slot>,
    open_leaf: impl FnOnce(&H) -> io::Result<H>,
    read: impl FnOnce(&H, &H, &mut H) -> io::Result<T>,
) -> io::Result<T> {
    if observe_profile(profile)? != approved.profile {
        return Err(slot_refused());
    }
    let parent = open_parent(profile)?;
    if observe_parent(profile, &parent)? != approved {
        return Err(slot_refused());
    }
    let mut leaf = open_leaf(&parent)?;
    read(profile, &parent, &mut leaf)
}

// Only an independently selected exact volume-relative profile path reaches
// this read-only walk. No journal-derived path, discovery by scanning, suffix
// inference, alternate path, or write authority. Keep every directory handle
// alive through the bounded read and recheck all observations afterward.
const MAX_PROFILE_DEPTH: usize = 32;
#[derive(Clone, Debug, Eq, PartialEq)]
struct DirectoryObservation {
    id: Identity,
    root: super::volume::VolumeRoot,
    name: Vec<u16>,
}

fn read_from_approved_ancestry<H, T>(
    approved: Slot, root: super::volume::VolumeRoot, profile_name: &[u16],
    root_handle: &H,
    mut inspect: impl FnMut(&H, bool) -> io::Result<DirectoryObservation>,
    mut open: impl FnMut(&H, &[u16]) -> io::Result<H>,
    read: impl FnOnce(&H) -> io::Result<T>,
) -> io::Result<T> {
    let sep = b'\\' as u16;
    if !slot_name::normal_path(profile_name) || approved.profile.volume==0
        || approved.profile.file==[0;16] || approved.parent.volume!=approved.profile.volume
        || approved.parent.file==[0;16] || approved.profile==approved.parent
    { return Err(slot_refused()); }
    let parts: Vec<_> = profile_name[1..].split(|&u|u==sep).collect();
    if parts.len()>MAX_PROFILE_DEPTH { return Err(slot_refused()); }
    let first=inspect(root_handle,true)?;
    if first.root!=root || first.id.volume!=approved.profile.volume
        || first.id.file==[0;16] || first.name!=[sep]
    { return Err(slot_refused()); }
    let mut held=Vec::with_capacity(parts.len());
    let mut observed=vec![first];
    let mut expected=Vec::with_capacity(profile_name.len());
    for part in parts {
        // Normalized path was parsed once, but open only one bounded component.
        expected.push(sep);expected.extend_from_slice(part);
        let child=open(held.last().unwrap_or(root_handle),part)?;
        let item=inspect(&child,false)?;
        if item.root!=root || item.id.volume!=approved.profile.volume
            || item.id.file==[0;16] || item.name!=expected
            || observed.iter().any(|entry|entry.id==item.id)
        { return Err(slot_refused()); }
        observed.push(item);held.push(child);
    }
    if observed.last().map(|x|x.id)!=Some(approved.profile){return Err(slot_refused());}
    let value=read(held.last().ok_or_else(slot_refused)?)?;
    if inspect(root_handle,true)?!=observed[0]{return Err(slot_refused());}
    for (index,h) in held.iter().enumerate(){
        if inspect(h,false)?!=observed[index+1]{return Err(slot_refused());}
    }
    Ok(value)
}

#[cfg(windows)]
mod windows {
    use super::*;
    use crate::windows_abi::{FileInfo, GetFileInformationByHandle};
    use std::{ffi::c_void, fs::File, io::{Read, Seek}, mem::{size_of, offset_of, MaybeUninit},
              os::windows::io::{AsRawHandle, FromRawHandle}};

    // https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-file_id_info
    #[repr(C)]
    struct FileIdInfo {
        volume: u64,
        file: [u8; 16],
    }
    const _: [(); 24] = [(); size_of::<FileIdInfo>()];
    const _: [(); 8] = [(); offset_of!(FileIdInfo, file)];
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex
    const FILE_ID_INFO_CLASS: i32 = 0x12;
    const FILE_TYPE_DISK: u32 = 1;
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew
    const NORMALIZED_VOLUME_RELATIVE: u32 = 0x4; // FILE_NAME_NORMALIZED | VOLUME_NAME_NONE


    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileType(handle: *mut c_void) -> u32;
        fn GetFinalPathNameByHandleW(handle: *mut c_void, output: *mut u16,
                                     units: u32, flags: u32) -> u32;
        fn GetFileInformationByHandleEx(handle: *mut c_void, class: i32,
                                       output: *mut c_void, size: u32) -> i32;
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetVolumeInformationByHandleW(handle: *mut c_void, volume_name: *mut u16,
            volume_name_units: u32, serial: *mut u32, max_component: *mut u32,
            flags: *mut u32, fs_name: *mut u16, fs_name_units: u32) -> i32;
    }

    // User-mode, existing-only directory-relative open. Type-neutral
    // FILE_OPEN_REPARSE_POINT, not the undocumented combination with
    // FILE_DIRECTORY_FILE. The held result's attributes establish its type.
    // https://learn.microsoft.com/windows/win32/api/winternl/nf-winternl-ntcreatefile
    // https://learn.microsoft.com/windows/win32/api/ntdef/ns-ntdef-_object_attributes
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }
    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root: *mut c_void,
        name: *mut UnicodeString,
        attributes: u32,
        security_descriptor: *mut c_void,
        security_qos: *mut c_void,
    }
    #[repr(C)]
    struct IoStatusBlock {
        status_or_pointer: usize,
        information: usize,
    }
    #[cfg(target_pointer_width = "64")]
    const _: [(); 16] = [(); size_of::<UnicodeString>()];
    #[cfg(target_pointer_width = "64")]
    const _: [(); 48] = [(); size_of::<ObjectAttributes>()];
    #[cfg(target_pointer_width = "64")]
    const _: [(); 16] = [(); size_of::<IoStatusBlock>()];
    #[cfg(target_pointer_width = "64")]
    const _: [(); 8] = [(); offset_of!(ObjectAttributes, root)];
    #[cfg(target_pointer_width = "64")]
    const _: [(); 16] = [(); offset_of!(ObjectAttributes, name)];
    #[cfg(target_pointer_width = "64")]
    const _: [(); 24] = [(); offset_of!(ObjectAttributes, attributes)];

    #[link(name = "ntdll")]
    extern "system" {
        fn NtCreateFile(handle: *mut *mut c_void, desired_access: u32,
            attributes: *mut ObjectAttributes, status: *mut IoStatusBlock,
            allocation: *mut i64, file_attributes: u32, share: u32,
            disposition: u32, options: u32, ea_buffer: *mut c_void, ea_length: u32) -> i32;
        fn RtlNtStatusToDosError(status: i32) -> u32;
    }

    #[derive(Clone, Copy)]
    enum Child { VersionedDir, ConfigXml }

    fn open_child(parent: &File, child: Child) -> io::Result<File> {
        // Exactly one literal component. FILE_OPEN never creates/truncates.
        // No write/delete access, privilege, backup intent, or path fallback.
        let name = match child { Child::VersionedDir => "config-0.10", Child::ConfigXml => "config.xml" };
        let units: Vec<u16> = name.encode_utf16().collect();
        open_named_child(parent,&units)
    }

    fn open_named_child(parent: &File, component: &[u16]) -> io::Result<File> {
        if !slot_name::ordinary_component(component){return Err(refused());}
        let mut units=component.to_vec();
        let bytes = (units.len() * 2) as u16;
        let mut name = UnicodeString { length: bytes, maximum_length: bytes, buffer: units.as_mut_ptr() };
        let mut attrs = ObjectAttributes { length: size_of::<ObjectAttributes>() as u32,
            root: parent.as_raw_handle(), name: &mut name, attributes: 0,
            security_descriptor: std::ptr::null_mut(), security_qos: std::ptr::null_mut() };
        let mut status = IoStatusBlock { status_or_pointer: 0, information: 0 };
        let mut handle = std::ptr::null_mut();
        let result = unsafe { NtCreateFile(&mut handle, 0x0010_0081, &mut attrs,
            &mut status, std::ptr::null_mut(), 0, 1, 1, 0x0020_0020,
            std::ptr::null_mut(), 0) };
        // SYNCHRONIZE | FILE_READ_ATTRIBUTES | FILE_READ_DATA,
        // FILE_SHARE_READ, FILE_OPEN,
        // FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT.
        if result < 0 {
            return Err(io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(result) } as i32));
        }
        if handle.is_null() || handle as usize == usize::MAX {
            return Err(refused());
        }
        let file = unsafe { File::from_raw_handle(handle) };
        if result != 0 { return Err(refused()); }
        Ok(file)
    }

    fn refused() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, "Unverified or changed settings leaf")
    }

    fn observe(file: &File) -> io::Result<Leaf> {
        let handle = file.as_raw_handle();
        let mut info = MaybeUninit::<FileInfo>::zeroed();
        let mut id = MaybeUninit::<FileIdInfo>::zeroed();
        // Both calls refer to this held handle. A disk handle can still
        // refer to remote storage; the caller must verify the volume separately.
        unsafe {
            if GetFileType(handle) != FILE_TYPE_DISK {
                return Err(refused());
            }
            if GetFileInformationByHandle(handle, info.as_mut_ptr()) == 0
                || GetFileInformationByHandleEx(handle, FILE_ID_INFO_CLASS,
                       id.as_mut_ptr().cast(), size_of::<FileIdInfo>() as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
            let info = info.assume_init();
            let id = id.assume_init();
            Ok(Leaf {
                id: Identity { volume: id.volume, file: id.file },
                size: (u64::from(info.size_hi) << 32) | u64::from(info.size_lo),
                last_write: (u64::from(info.written[1]) << 32) | u64::from(info.written[0]),
                links: info.links, attrs: info.attrs,
            })
        }
    }

    /// Observe two already-held directory handles without opening any path.
    /// This does not establish ancestry, final leaf name, fixed local NTFS,
    /// or consent. Compare with a separately approved slot and verify every
    /// path component before using this observation in an adapter.
    pub(in super::super) fn observe_slot(profile: &File, parent: &File)
        -> io::Result<Slot>
    {
        slot_from_dirs(observe(profile)?, observe(parent)?).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Unverified settings directories")
        })
    }

    /// The caller must exclusively own the cursor on this read-only handle and
    /// already have checked that the handle came from the approved path chain.
    /// No path is opened and nothing is written here. Consistency does not
    /// prove exclusive access or authorize a later replacement.
    pub(in super::super) fn read(file: &mut File) -> io::Result<(Leaf, Vec<u8>)> {
        let first = observe(file)?;
        if !valid(first) {
            return Err(refused());
        }
        file.rewind()?;
        let mut bytes = Vec::with_capacity(first.size as usize);
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        let last = observe(file)?;
        if !consistent(first, last, bytes.len()) {
            return Err(refused());
        }
        Ok((first, bytes))
    }

    /// Recheck independently approved directory identities before and after the
    /// bounded leaf read. No paths are opened and no bytes are written. The
    /// caller still must prove ancestry and the exact slot name from held
    /// handles. This is not a write lease or a path resolver.
    pub(in super::super) fn read_with_approved_dirs(
        approved: Slot, profile: &File, parent: &File, file: &mut File,
    ) -> io::Result<(Leaf, Vec<u8>)> {
        read_for_slot(approved, || observe_slot(profile, parent), || read(file))
    }

    fn normalized_name(file: &File) -> io::Result<Vec<u16>> {
        let mut buf = [u16::MAX; MAX_PATH_UNITS + 1];
        // Success excludes the terminator; an insufficient buffer reports
        // the needed size including its terminator. Never retry with an
        // unbounded buffer or fall back to a caller-supplied path.
        let reported = unsafe { GetFinalPathNameByHandleW(
            file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, NORMALIZED_VOLUME_RELATIVE,
        ) };
        if reported == 0 {
            return Err(io::Error::last_os_error());
        }
        bounded_name(&buf, reported as usize).map(|name| name.to_vec()).ok_or_else(refused)
    }

    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getvolumeinformationbyhandlew
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getdrivetypew
    fn observe_volume(file: &File) -> io::Result<super::super::volume::VolumeRoot> {
        observe_volume_name(file,false)
    }

    fn observe_volume_name(file: &File, is_root: bool) -> io::Result<super::super::volume::VolumeRoot> {
        use super::super::volume;
        // A GUID path refers to the volume of this held handle, not a mutable
        // drive-letter alias. Remote paths without a GUID fail closed.
        let mut name = [u16::MAX; volume::VOLUME_PATH_UNITS + 1];
        let mut fs = [u16::MAX; 32];
        let handle = file.as_raw_handle();
        let count = unsafe { GetFinalPathNameByHandleW(handle, name.as_mut_ptr(),
            name.len() as u32, 1) }; // FILE_NAME_NORMALIZED | VOLUME_NAME_GUID
        if count == 0 { return Err(io::Error::last_os_error()); }
        let root = if is_root { volume::root_from_root_name(&name, count as usize) }
                   else { volume::root_from_handle_name(&name, count as usize) }.ok_or_else(refused)?;
        let ok = unsafe { GetVolumeInformationByHandleW(handle, std::ptr::null_mut(),
            0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(),
            fs.as_mut_ptr(), fs.len() as u32) };
        if ok == 0 { return Err(io::Error::last_os_error()); }
        let path = root.nul_terminated();
        let drive = unsafe { GetDriveTypeW(path.as_ptr()) };
        volume::admitted(root, drive, &fs).ok_or_else(refused)
    }

    /// Check the exact staged profile names before and after the read.
    /// Before and after reading, require all held handles on the same fixed
    /// local NTFS GUID volume. Callers must still prove an ordinary chain:
    /// normalized names alone can hide a reparse traversal. No write permission
    /// or installed-game identity follows from a successful read.
    pub(in super::super) fn read_staged_config(
        approved: Slot, profile: &File, parent: &File, file: &mut File,
    ) -> io::Result<(Leaf, Vec<u8>)> {
        super::super::volume::read_on_same_volume(file,
            |file| Ok([observe_volume(profile)?, observe_volume(parent)?, observe_volume(file)?]),
            |file| read_exact_staged(approved, file, |file| Ok(NamedObservation {
                slot: observe_slot(profile, parent)?,
                leaf: observe(file)?,
                profile: normalized_name(profile)?,
                parent: normalized_name(parent)?,
                name: normalized_name(file)?,
            }), |file| read_with_approved_dirs(approved, profile, parent, file)))
    }

    /// Open only config-0.10 and config.xml relative to an independently
    /// approved held profile. Never open a path built from the journal.
    /// This does not establish how the original profile handle was acquired,
    /// the installed-game identity, or exclusive access for any later write.
    pub(in super::super) fn read_relative_staged_config(
        approved: Slot, profile: &File,
    ) -> io::Result<(Leaf, Vec<u8>)> {
        read_staged_children(approved, profile,
            |profile| {
                let info = observe(profile)?;
                if !ordinary_directory(info) { return Err(refused()); }
                observe_volume(profile)?;
                Ok(info.id)
            },
            |profile| open_child(profile, Child::VersionedDir),
            |profile, parent| {
                let slot = observe_slot(profile, parent)?;
                if !slot_name::matches_staged_parent(approved, slot,
                    &normalized_name(profile)?, &normalized_name(parent)?)
                    || observe_volume(profile)? != observe_volume(parent)? {
                    return Err(slot_refused());
                }
                Ok(slot)
            },
            |parent| open_child(parent, Child::ConfigXml),
            |profile, parent, leaf| read_staged_config(approved, profile, parent, leaf))
    }

    /// Reopen an explicitly approved absolute profile from the corresponding
    /// fixed NTFS volume root. Names and slot identity are independent inputs
    /// from selection/consent, not values retrieved from a journal. Hold every
    /// component and confirm ordinary directory attributes, names and volume.
    /// No writes or alternate paths; still no installed-game or write lease.
    pub(in super::super) fn read_approved_profile_ancestry(
        approved: Slot, root: super::super::volume::VolumeRoot, profile_name: &[u16],
    ) -> io::Result<(Leaf,Vec<u8>)> {
        use std::{ffi::OsString, os::windows::{ffi::OsStringExt,fs::OpenOptionsExt}};
        if !slot_name::normal_path(profile_name) {return Err(slot_refused());}
        // Root GUID was supplied independently, not inferred from a path
        // string or drive letter. The trailing slash designates its directory.
        let name=root.nul_terminated();
        let root_path=OsString::from_wide(&name[..name.len()-1]);
        // FILE_FLAG_BACKUP_SEMANTICS only permits directory handles here;
        // it does not request or enable backup privileges.
        let handle=File::options().access_mode(0x0010_0081).share_mode(7)
            .custom_flags(0x0220_0000).open(root_path)?;
        read_from_approved_ancestry(approved,root,profile_name,&handle,
            |directory,is_root|{
                let info=observe(directory)?;
                if !ordinary_directory(info){return Err(refused());}
                let own=observe_volume_name(directory,is_root)?;
                // Exact root GUID name was checked by observe_volume_name.
                let name=if is_root{vec![b'\\' as u16]}else{normalized_name(directory)?};
                Ok(DirectoryObservation{id:info.id,root:own,name})
            },open_named_child,|profile|read_relative_staged_config(approved,profile))
    }

    #[cfg(test)]
    mod rename_fixture { include!("rename_fixture.rs"); }

    #[cfg(test)]
    #[test]
    fn held_directories_distinguish_sibling_slots_and_refuse_files() {
        use std::{fs, time::{SystemTime, UNIX_EPOCH}, path::PathBuf,
                  os::windows::fs::OpenOptionsExt};
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("FramePreset dirs Настройки 東京 {} {tick}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = Scratch(root);
        let one = root.0.join("config-0.10");
        let two = root.0.join("Other");
        fs::create_dir(&one).unwrap();
        fs::create_dir(&two).unwrap();
        let file = one.join("config.xml");
        let near = one.join("config copy.xml");
        let fallback = root.0.join("config.xml");
        fs::write(&near, b"<fixture />").unwrap();
        fs::write(&fallback, b"<fixture />").unwrap();
        fs::write(&file, b"<fixture />").unwrap();
        // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, documented
        // directory opening flags, not a request for backup privileges.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
        let open = |p: &std::path::Path| fs::OpenOptions::new().read(true)
            .custom_flags(0x0220_0000).open(p).unwrap();
        let profile = open(&root.0);
        let parent = open(&one);
        let sibling = open(&two);
        let expected = observe_slot(&profile, &parent).unwrap();
        assert_eq!(expected, observe_slot(&profile, &open(&one)).unwrap());
        assert_ne!(expected, observe_slot(&profile, &sibling).unwrap());
        let mut leaf = open(&file);
        let volume = observe_volume(&profile).unwrap();
        assert_eq!(volume, observe_volume(&parent).unwrap());
        assert_eq!(volume, observe_volume(&leaf).unwrap());
        let (_, data) = read_with_approved_dirs(expected, &profile, &parent, &mut leaf).unwrap();
        assert_eq!(data, b"<fixture />");
        leaf.seek(std::io::SeekFrom::Start(3)).unwrap();
        assert_eq!(
            read_with_approved_dirs(expected, &profile, &sibling, &mut leaf).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(leaf.stream_position().unwrap(), 3);
        assert_eq!(read_staged_config(expected, &profile, &parent, &mut leaf).unwrap().1,
                   b"<fixture />");
        assert_eq!(read_relative_staged_config(expected, &profile).unwrap().1, b"<fixture />");
        let name=normalized_name(&profile).unwrap();
        assert_eq!(read_approved_profile_ancestry(expected,volume,&name).unwrap().1,b"<fixture />");
        assert!(read_approved_profile_ancestry(expected,volume,&normalized_name(&sibling).unwrap()).is_err());

        assert!(read_relative_staged_config(expected, &sibling).is_err());
        assert!(read_relative_staged_config(Slot { parent: observe(&sibling).unwrap().id, ..expected },
                                            &profile).is_err());
        for wrong in [&near, &fallback] {
            let mut handle = open(wrong);
            handle.seek(std::io::SeekFrom::Start(3)).unwrap();
            assert!(read_staged_config(expected, &profile, &parent, &mut handle).is_err());
            assert_eq!(handle.stream_position().unwrap(), 3);
            assert_eq!(fs::read(wrong).unwrap(), b"<fixture />");
        }
        assert!(observe_slot(&profile, &profile).is_err());
        assert!(observe_slot(&profile, &open(&file)).is_err());
        let missing = root.0.join("Missing profile");
        let empty = missing.join("config-0.10");
        fs::create_dir(&missing).unwrap();
        fs::create_dir(&empty).unwrap();
        fs::write(missing.join("config.xml"), b"<fallback />").unwrap();
        let held_missing = open(&missing);
        let held_empty = open(&empty);
        let missing_slot = observe_slot(&held_missing, &held_empty).unwrap();
        assert!(read_relative_staged_config(missing_slot, &held_missing).is_err());
        assert!(!empty.join("config.xml").exists());
        assert_eq!(fs::read(missing.join("config.xml")).unwrap(), b"<fallback />");
        let alias = one.join("alias.xml");
        fs::hard_link(&file, &alias).unwrap();
        assert!(read_relative_staged_config(expected, &profile).is_err());
        assert_eq!(fs::read(&alias).unwrap(), b"<fixture />");
        fs::remove_file(alias).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"<fixture />");
    }

    #[cfg(test)]
    #[test]
    fn owned_leaf_handles_keep_ids_separate_and_refuse_hard_links() {
        use std::{fs, time::{SystemTime, UNIX_EPOCH}, path::PathBuf};
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let area = std::env::temp_dir().join(format!("FramePreset leaf {} {tick}", std::process::id()));
        fs::create_dir(&area).unwrap();
        let area = Scratch(area);
        let one = area.0.join("Настройки 東京.xml");
        let two = area.0.join("Control.xml");
        let alias = area.0.join("Alias.xml");
        let bytes = b"<fixture />\r\n";
        fs::write(&one, bytes).unwrap();
        fs::write(&two, bytes).unwrap();
        let (origin, data) = read(&mut File::open(&one).unwrap()).unwrap();
        let (repeat, _) = read(&mut File::open(&one).unwrap()).unwrap();
        let (copy, _) = read(&mut File::open(&two).unwrap()).unwrap();
        assert_eq!(data, bytes);
        assert_eq!(origin.id, repeat.id);
        assert_eq!(origin.id.volume, copy.id.volume);
        assert_ne!(origin.id, copy.id);
        fs::hard_link(&one, &alias).unwrap();
        assert_eq!(read(&mut File::open(&one).unwrap()).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(read(&mut File::open(&alias).unwrap()).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&one).unwrap(), bytes);
        assert_eq!(fs::read(&two).unwrap(), bytes);
    }
}

#[cfg(test)]
#[test]
fn leaf_refuses_invalid_flags_sizes_and_changed_identity() {
    let a = Leaf { id: Identity { volume: 21, file: [1; 16] }, size: 12,
                   last_write: 123, links: 1, attrs: 0x20 };
    assert!(consistent(a, a, 12));
    assert!(!consistent(a, a, 11));
    assert!(!consistent(a, a, 13));
    for b in [Leaf { attrs: DIRECTORY, ..a }, Leaf { attrs: DEVICE, ..a },
              Leaf { attrs: a.attrs | REPARSE_POINT, ..a }, Leaf { links: 2, ..a },
              Leaf { size: 0, ..a }, Leaf { size: MAX_BYTES as u64 + 1, ..a },
              Leaf { id: Identity { file: [0; 16], ..a.id }, ..a }] {
        assert!(!valid(b));
    }
    assert!(!consistent(a, Leaf { id: Identity { file: [2; 16], ..a.id }, ..a }, 12));
    assert!(!consistent(a, Leaf { last_write: 124, ..a }, 12));
}

#[cfg(test)]
#[test]
fn slot_rejects_reparse_device_alias_and_different_volume() {
    let a = Leaf { id: Identity { volume: 21, file: [1; 16] }, size: 0,
                   last_write: 0, links: 0, attrs: DIRECTORY };
    let b = Leaf { id: Identity { file: [2; 16], ..a.id }, ..a };
    assert!(slot_from_dirs(a, b).is_some());
    for bad in [a, Leaf { attrs: DEVICE | DIRECTORY, ..b },
                Leaf { attrs: REPARSE_POINT | DIRECTORY, ..b },
                Leaf { attrs: 0x20, ..b },
                Leaf { id: Identity { volume: 22, ..b.id }, ..b },
                Leaf { id: Identity { file: [0; 16], ..b.id }, ..b }] {
        assert!(slot_from_dirs(a, bad).is_none());
        assert!(slot_from_dirs(bad, a).is_none());
    }
}

#[cfg(test)]
#[test]
fn slot_guard_refuses_sibling_without_read_and_drops_changed_snapshot() {
    fn id(volume: u64, n: u8) -> Identity { Identity { volume, file: [n; 16] } }
    let slot = Slot { profile: id(1, 1), parent: id(1, 2) };
    let other = Slot { parent: id(1, 3), ..slot };
    let leaf = Leaf { id: id(1, 4), size: 2, last_write: 1, links: 1, attrs: 0x20 };
    let read = || Ok((leaf, b"ok".to_vec()));

    let error = read_for_slot(slot, || Ok(other), || panic!("read before slot check")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let mut identities = [slot, other].into_iter();
    assert!(read_for_slot(slot, || Ok(identities.next().unwrap()), read).is_err());
    assert!(identities.next().is_none());
    assert!(read_for_slot(slot, || Ok(slot), || {
        Ok((Leaf { id: id(2, 4), ..leaf }, b"ok".to_vec()))
    }).is_err());
    assert!(read_for_slot(slot, || Ok(slot), || Ok((leaf, vec![1]))).is_err());
    assert_eq!(read_for_slot(slot, || Ok(slot), read).unwrap(), (leaf, b"ok".to_vec()));
}

#[cfg(test)]
#[test]
fn rejects_truncated_out_of_range_or_noncanonical_name_results() {
    let buf = [b'\\' as u16, b'a' as u16, 0, u16::MAX];
    assert_eq!(bounded_name(&buf, 2), Some(&buf[..2]));
    for length in [0, 1, 3, 4, MAX_PATH_UNITS + 1, usize::MAX] {
        assert!(bounded_name(&buf, length).is_none());
    }
    assert!(bounded_name(&[b'a' as u16, 0], 1).is_none());
    assert!(bounded_name(&[b'\\' as u16, 0xd800, 0], 2).is_none());
}


#[cfg(test)]
#[test]
fn staged_snapshot_requires_stable_names_and_metadata() {
    fn observation(root: &str) -> NamedObservation {
        let id = |v| Identity { volume: 1, file: [v; 16] };
        let parent = format!(r"{root}\config-0.10");
        NamedObservation {
            slot: Slot { profile: id(1), parent: id(2) },
            leaf: Leaf { id: id(3), size: 2, last_write: 5, links: 1, attrs: 0 },
            profile: root.encode_utf16().collect(),
            parent: parent.encode_utf16().collect(),
            name: format!(r"{parent}\config.xml").encode_utf16().collect(),
        }
    }

    let original = observation(r"\Profiles\東京");
    let mut renamed = observation(r"\Profiles\Other");
    assert_eq!(renamed.slot, original.slot);
    let read = |state: &mut (NamedObservation, bool)| {
        assert!(!state.1);
        state.1 = true;
        Ok((state.0.leaf, b"ok".to_vec()))
    };
    let mut state = (original.clone(), false);
    assert_eq!(read_exact_staged(original.slot, &mut state, |s| Ok(s.0.clone()), read)
        .unwrap().1, b"ok");
    for after in [renamed.clone(), {
        let mut changed = original.clone();
        changed.leaf.last_write += 1;
        changed
    }] {
        state = (original.clone(), false);
        assert!(read_exact_staged(original.slot, &mut state,
            |s| Ok(if s.1 { after.clone() } else { s.0.clone() }), read).is_err());
        assert!(state.1);
    }
    renamed.name = r"\Profiles\Other\config.xml".encode_utf16().collect();
    state = (renamed, false);
    assert!(read_exact_staged(original.slot, &mut state, |s| Ok(s.0.clone()), read).is_err());
    assert!(!state.1);
}

#[cfg(test)]
#[test]
fn relative_children_are_opened_only_after_correct_approved_identity() {
    let identity = |n| Identity { volume: 12, file: [n; 16] };
    let slot = Slot { profile: identity(1), parent: identity(2) };
    let before = |h: &u8| Ok(identity(*h));
    let parent = |h: &u8| { assert_eq!(*h, 1); Ok(2) };
    let parent_id = |p: &u8, d: &u8| Ok(Slot { profile: identity(*p), parent: identity(*d) });
    let leaf = |h: &u8| { assert_eq!(*h, 2); Ok(3) };
    let read = |p: &u8, d: &u8, f: &mut u8| { assert_eq!((*p, *d, *f), (1, 2, 3)); Ok(b"exact".to_vec()) };
    assert_eq!(read_staged_children(slot, &1, before, parent, parent_id, leaf, read).unwrap(), b"exact");
    assert!(read_staged_children(slot, &4, before, |_| panic!("opened wrong profile"),
        parent_id, leaf, read).is_err());
    assert!(read_staged_children(slot, &1, before, |_| Ok(4), parent_id,
        |_| panic!("opened leaf in wrong parent"), read).is_err());
    assert!(read_staged_children(slot, &1, before, |_| Err(slot_refused()), parent_id,
        leaf, read).is_err());
}

#[cfg(test)]
#[test]
fn approved_ancestry_walk_is_exact_bounded_and_rechecks_after_read() {
    use std::cell::Cell;
    let utf=|s:&str|s.encode_utf16().collect::<Vec<_>>();
    let volume_name=utf(r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\");
    let mut nul=volume_name.clone();nul.push(0);
    let volume=super::volume::root_from_root_name(&nul,volume_name.len()).unwrap();
    let mut alternate=nul.clone();alternate[11]=u16::from(b'1');
    let other=super::volume::root_from_root_name(&alternate,volume_name.len()).unwrap();
    let id=|n|Identity{volume:12,file:[n;16]};
    let approved=Slot{profile:id(3),parent:id(4)};
    let profile=utf(r"\Temp\Настройки 東京");
    let read=Cell::new(false);
    let opened=Cell::new(0);
    let normal=|h:&u8,is_root:bool|{
        assert_eq!(is_root,*h==1);
        Ok(DirectoryObservation{id:id(*h),root:volume,name:match *h{1=>utf(r"\"),2=>utf(r"\Temp"),3=>profile.clone(),_=>panic!("unexpected handle")}})
    };
    let open=|h:&u8,part:&[u16]|{
        opened.set(opened.get()+1);
        assert_eq!(part,if *h==1 {utf("Temp")}else{utf("Настройки 東京")});
        Ok(*h+1)
    };
    let observe_read=|h:&u8|{assert_eq!(*h,3);read.set(true);Ok(b"exact".to_vec())};
    assert_eq!(read_from_approved_ancestry(approved,volume,&profile,&1,normal,open,observe_read).unwrap(),b"exact");
    assert_eq!(opened.get(),2);assert!(read.get());
    for path in [utf(r"\Temp\..\x"),utf(r"\Temp\x:stream"),utf(r"\Temp\\x"),utf(&format!("\\{}","a\\".repeat(32)+"x"))]{
        assert!(read_from_approved_ancestry(approved,volume,&path,&1,normal,
            |_,_|panic!("malformed path opened"),|_|->io::Result<()> {panic!("malformed path read")}).is_err());
    }
    for case in 0..5{
        read.set(false);opened.set(0);
        let inspect=|h:&u8,is_root:bool|{
            let mut item=normal(h,is_root)?;
            match case{
                0 if *h==1=>item.root=other,
                1 if *h==2=>item.id=id(1),
                2 if *h==2=>item.name=utf(r"\Elsewhere"),
                3 if *h==3=>item.id=id(9),
                4 if *h==2&&read.get()=>item.name=utf(r"\Changed"),
                _=>{}
            }
            Ok(item)
        };
        assert!(read_from_approved_ancestry(approved,volume,&profile,&1,inspect,open,observe_read).is_err());
        assert_eq!(read.get(),case==4);
        if case==0{assert_eq!(opened.get(),0);}
        if case==1||case==2{assert_eq!(opened.get(),1);}
    }
}
