//! Strict volume-name and fixed-local-NTFS admission for already-held handles.
//! No path traversal, game identity, or write authorization is established here.
#![allow(dead_code)]

use super::slot_name;
use std::io;

const ROOT_UNITS: usize = 49;
pub(super) const VOLUME_PATH_UNITS: usize = ROOT_UNITS - 1 + slot_name::MAX_PATH_UNITS;
const DRIVE_FIXED: u32 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct VolumeRoot([u16; ROOT_UNITS]);

impl VolumeRoot {
    // Includes the required trailing backslash, with no suffix.
    pub(super) fn nul_terminated(self) -> [u16; ROOT_UNITS + 1] {
        let mut root = [0; ROOT_UNITS + 1];
        root[..ROOT_UNITS].copy_from_slice(&self.0);
        root
    }
}

fn canonical_root(name: &[u16]) -> Option<VolumeRoot> {
    let prefix = r"\\?\Volume{";
    if name.len()<ROOT_UNITS || !name[..prefix.len()].iter().copied().eq(prefix.bytes().map(u16::from))
        || name[47] != u16::from(b'}') || name[48] != u16::from(b'\\')
    {
        return None;
    }
    let mut root = [0; ROOT_UNITS];
    root.copy_from_slice(&name[..ROOT_UNITS]);
    for (i, ch) in root[11..47].iter_mut().enumerate() {
        let c = u8::try_from(*ch).ok()?;
        if [8, 13, 18, 23].contains(&i) {
            if c != b'-' { return None; }
        } else if c.is_ascii_hexdigit() {
            *ch = u16::from(c.to_ascii_lowercase());
        } else {
            return None;
        }
    }
    Some(VolumeRoot(root))
}

pub(super) fn root_from_handle_name(buf: &[u16], reported: usize) -> Option<VolumeRoot> {
    if !(ROOT_UNITS + 1..=VOLUME_PATH_UNITS).contains(&reported)
        || buf.get(reported) != Some(&0)
    {
        return None;
    }
    let name = &buf[..reported];
    if !slot_name::normal_path(&name[48..]) { return None; }
    canonical_root(name)
}

// A volume root directory has exactly the GUID root name. Keep this
// separate from leaf/ordinary-directory parsing, which still refuses roots.
pub(super) fn root_from_root_name(buf: &[u16], reported: usize) -> Option<VolumeRoot> {
    if reported != ROOT_UNITS || buf.get(reported)!=Some(&0) { return None; }
    canonical_root(&buf[..reported])
}

pub(super) fn admitted(root: VolumeRoot, drive_type: u32, fs: &[u16]) -> Option<VolumeRoot> {
    // Exact documented filesystem name followed by a terminator. Refuse missing
    // metadata, a network/removable drive or any other filesystem.
    let ntfs = [b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0];
    (drive_type == DRIVE_FIXED && fs.starts_with(&ntfs)).then_some(root)
}

fn refuse() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Settings volume is not a verified fixed local NTFS volume")
}

fn single_volume(volumes: [VolumeRoot; 3]) -> io::Result<VolumeRoot> {
    let first = volumes[0];
    volumes.iter().all(|v| *v == first).then_some(first).ok_or_else(refuse)
}

// Discard any result if one of the held volumes changes after the read.
// This does not open the handles or prove that their ancestors are ordinary.
pub(super) fn read_on_same_volume<H, T>(
    file: &mut H, mut inspect: impl FnMut(&H) -> io::Result<[VolumeRoot; 3]>,
    read: impl FnOnce(&mut H) -> io::Result<T>,
) -> io::Result<T> {
    let first = single_volume(inspect(file)?)?;
    let value = read(file)?;
    if single_volume(inspect(file)?)? != first {
        return Err(refuse());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(s: &str) -> Option<VolumeRoot> {
        let mut v: Vec<_> = s.encode_utf16().collect();
        v.push(0);
        root_from_handle_name(&v, v.len() - 1)
    }
    const PATH: &str = r"\\?\Volume{01234567-89AB-CDEF-0123-456789ABCDEF}\Settings 東京\config.xml";

    #[test]
    fn only_a_bounded_canonical_guid_volume_name_is_accepted() {
        let good = root(PATH).unwrap();
        assert_eq!(good, root(&PATH.replace("ABCDEF", "abcdef")).unwrap());
        assert_eq!(String::from_utf16(&good.nul_terminated()[..ROOT_UNITS]).unwrap(),
                   r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\");
        for bad in [r"\\?\C:\Settings\config.xml", r"\\?\UNC\server\share\config.xml",
                    r"\Device\HarddiskVolume1\config.xml",
                    r"\\?\Volume{01234567-89AB-CDEF-0123-456789ABCDEG}\file",
                    r"\\?\Volume{01234567_89AB-CDEF-0123-456789ABCDEF}\file",
                    r"\\?\Volume{01234567-89AB-CDEF-0123-456789ABCDEF}\",
                    r"\\?\Volume{01234567-89AB-CDEF-0123-456789ABCDEF}\..\file",
                    r"\\?\Volume{01234567-89AB-CDEF-0123-456789ABCDEF}\file:stream"] {
            assert!(root(bad).is_none(), "{bad}");
        }
        let mut buf: Vec<_> = PATH.encode_utf16().collect();
        assert!(root_from_handle_name(&buf, buf.len()).is_none());
        buf.push(0);
        assert!(root_from_handle_name(&buf, VOLUME_PATH_UNITS + 1).is_none());
        assert!(root_from_handle_name(&buf, buf.len() - 2).is_none());
        assert!(root(&format!("{}{}", PATH, "\\a".repeat(2200))).is_none());
    }

    #[test]
    fn root_only_admission_does_not_weaken_leaf_admission() {
        let expected=root(PATH).unwrap();
        let name=expected.nul_terminated();
        assert_eq!(root_from_root_name(&name,ROOT_UNITS),Some(expected));
        assert!(root_from_handle_name(&name,ROOT_UNITS).is_none());
        let child:Vec<_>=PATH.encode_utf16().chain([0]).collect();
        assert!(root_from_root_name(&child,child.len()-1).is_none());
        let mut bad=name;bad[48]=b'/' as u16;
        assert!(root_from_root_name(&bad,ROOT_UNITS).is_none());
        bad=name;bad[ROOT_UNITS]=1;
        assert!(root_from_root_name(&bad,ROOT_UNITS).is_none());
    }

    #[test]
    fn nonfixed_and_non_ntfs_filesystems_fail_closed() {
        let volume = root(PATH).unwrap();
        let fs = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        assert_eq!(admitted(volume, 3, &fs("NTFS")), Some(volume));
        for other in ["FAT32", "exFAT", "ReFS", "NTFSx", "", "ntfs"] {
            assert!(admitted(volume, 3, &fs(other)).is_none());
        }
        assert!(admitted(volume, 3, &fs("NTFS")[..4]).is_none());
        for drive in [0, 1, 2, 4, 5, 6, 7] {
            assert!(admitted(volume, drive, &fs("NTFS")).is_none());
        }
    }

    #[test]
    fn volume_mismatch_is_refused_before_read_and_after_read() {
        let a = root(PATH).unwrap();
        let b = root(&PATH.replace("01234567", "11234567")).unwrap();
        let same = [a; 3];
        let mixed = [a, b, a];
        let mut read = false;
        assert!(read_on_same_volume(&mut read, |_| Ok(mixed), |_| -> io::Result<()> { panic!("unexpected read") }).is_err());
        assert!(!read);
        let once = |v: &mut bool| { *v = true; Ok(b"original".to_vec()) };
        for after in [mixed, [b; 3]] {
            read = false;
            assert!(read_on_same_volume(&mut read, |v| Ok(if *v { after } else { same }), once).is_err());
            assert!(read);
        }
        read = false;
        assert_eq!(read_on_same_volume(&mut read, |_| Ok(same), once).unwrap(), b"original");
    }
}
