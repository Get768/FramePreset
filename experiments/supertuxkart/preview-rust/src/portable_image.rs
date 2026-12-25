//! Read-only identity of one explicitly selected, staged executable.
//! This is not launch authorization or proof of the neighboring game data.
use std::ffi::c_void;
use std::fs::OpenOptions;
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, Prefix};
use std::ptr::{null, null_mut};

const SIZE: usize = 14_807_148;
const DIGEST: [u8; 32] = [
    0xcb, 0xbc, 0x2e, 0x03, 0xa7, 0x9c, 0x66, 0x9c, 0x02, 0x87, 0x8a, 0x73, 0x45, 0xe4, 0x60, 0x94,
    0x65, 0x7a, 0x7a, 0x8c, 0x4f, 0x4f, 0xd9, 0x74, 0x96, 0xf9, 0x09, 0xa0, 0xbc, 0xd5, 0xa6, 0x50,
];
const MEMBER: [&str; 5] = [
    "SuperTuxKart-1.5-win", "stk-code", "build-x86_64", "bin", "supertuxkart.exe",
];
const READ_SHARED: u32 = 1;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Path,
    Open,
    SpecialFile,
    Size,
    Image,
    Digest,
    HashUnavailable,
}

fn ordinary_drive_path(path: &Path) -> bool {
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && parts.next() == Some(Component::RootDir)
        && parts.all(|part| {
            let Component::Normal(name) = part else { return false; };
            name.to_str().is_some_and(|name| {
                !name.contains([':', '*', '?', '<', '>', '|', '"'])
                    && !name.ends_with(['.', ' '])
                    && !name.chars().any(|c| c.is_control())
            })
        })
}

fn correct_member(path: &Path) -> bool {
    ordinary_drive_path(path) && path.iter().rev().take(MEMBER.len())
        .zip(MEMBER.iter().rev()).filter(|(a, b)| a.to_str() == Some(**b)).count() == MEMBER.len()
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(out: *mut *mut c_void, name: *const u16, implementation: *const u16, flags: u32) -> i32;
    fn BCryptHash(algorithm: *mut c_void, secret: *const u8, secret_size: u32, input: *const u8, input_size: u32, digest: *mut u8, digest_size: u32) -> i32;
    fn BCryptCloseAlgorithmProvider(algorithm: *mut c_void, flags: u32) -> i32;
}

fn sha256(bytes: &[u8]) -> Result<[u8; 32], Refusal> {
    let size = u32::try_from(bytes.len()).map_err(|_| Refusal::Size)?;
    let name = [83, 72, 65, 50, 53, 54, 0]; // BCRYPT_SHA256_ALGORITHM
    let mut algorithm = null_mut();
    let mut digest = [0; 32];
    // CNG retains no pointers after these synchronous calls.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut algorithm, name.as_ptr(), null(), 0) < 0 {
            return Err(Refusal::HashUnavailable);
        }
        let status = BCryptHash(algorithm, null(), 0, bytes.as_ptr(), size, digest.as_mut_ptr(), 32);
        let closed = BCryptCloseAlgorithmProvider(algorithm, 0);
        if status < 0 || closed < 0 {
            return Err(Refusal::HashUnavailable);
        }
    }
    Ok(digest)
}

fn amd64_pe32_plus(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"MZ") {
        return false;
    }
    let Some(offset) = bytes.get(60..64) else { return false; };
    let offset = u32::from_le_bytes(offset.try_into().unwrap()) as usize;
    offset >= 64 && offset.checked_add(26)
        .and_then(|end| bytes.get(offset..end))
        .is_some_and(|header| header.starts_with(b"PE\0\0\x64\x86") && header[24..26] == [0x0b, 0x02])
}

fn open_read_only(path: &Path) -> Result<std::fs::File, Refusal> {
    let file = OpenOptions::new().read(true).share_mode(READ_SHARED)
        .custom_flags(OPEN_REPARSE_POINT).open(path).map_err(|_| Refusal::Open)?;
    let metadata = file.metadata().map_err(|_| Refusal::Open)?;
    if !metadata.is_file() || metadata.file_attributes() & REPARSE_POINT != 0 {
        return Err(Refusal::SpecialFile);
    }
    Ok(file)
}

fn check(path: &Path, size: usize, digest: [u8; 32]) -> Result<(), Refusal> {
    if !correct_member(path) {
        return Err(Refusal::Path);
    }
    // A single read handle denies new writers/deletes and refuses an already
    // open writer. Never follow a final-component symlink or reparse point.
    let mut file = open_read_only(path)?;
    let metadata = file.metadata().map_err(|_| Refusal::Open)?;
    if metadata.len() != size as u64 {
        return Err(Refusal::Size);
    }
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes).map_err(|_| Refusal::Size)?;
    if file.read(&mut [0]).map_err(|_| Refusal::Open)? != 0 {
        return Err(Refusal::Size);
    }
    if !amd64_pe32_plus(&bytes) {
        return Err(Refusal::Image);
    }
    if sha256(&bytes)? != digest {
        return Err(Refusal::Digest);
    }
    Ok(())
}

/// Verify the observed bytes of the upstream 1.5 AMD64 image. The exact
/// suffix is a filter, not evidence about ancestors, identity after the
/// handle closes, other files, a running process, or renderer capability.
/// Does not modify files, inspect an archive, or start a process.
pub fn verify_staged_x64_executable(path: &Path) -> Result<(), Refusal> {
    check(path, SIZE, DIGEST)
}

#[derive(Debug, Eq, PartialEq)]
pub struct ScaleSummary {
    pub previous: String,
    pub balanced: String,
    pub performance: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairRefusal {
    Image(Refusal),
    ProfileFile(Refusal),
    ProfileSyntax(super::Refusal),
}

fn selected_config(path: &Path) -> Result<Vec<u8>, Refusal> {
    if !ordinary_drive_path(path) || path.file_name().and_then(|leaf| leaf.to_str()) != Some("config.xml") {
        return Err(Refusal::Path);
    }
    let file = open_read_only(path)?;
    let len = file.metadata().map_err(|_| Refusal::Open)?.len();
    if len == 0 || len > super::MAX_BYTES as u64 {
        return Err(Refusal::Size);
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(super::MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|_| Refusal::Open)?;
    if bytes.len() as u64 != len {
        return Err(Refusal::Size);
    }
    Ok(bytes)
}

fn describe_selections(
    image: &Path, config: &Path, verify: impl FnOnce(&Path) -> Result<(), Refusal>,
) -> Result<ScaleSummary, PairRefusal> {
    use super::{preview, Preset};
    verify(image).map_err(PairRefusal::Image)?;
    let bytes = selected_config(config).map_err(PairRefusal::ProfileFile)?;
    let balanced = preview(&bytes, Preset::Balanced).map_err(PairRefusal::ProfileSyntax)?;
    let performance = preview(&bytes, Preset::Performance).map_err(PairRefusal::ProfileSyntax)?;
    // Reuse the planner's validated decimal reader; do not duplicate its
    // thresholds or return the raw XML or either filesystem path.
    let next = |plan: super::Preview<'_>, preset| {
        preview(plan.proposed.as_ref(), preset)
            .map(|same| same.previous.to_owned()).map_err(PairRefusal::ProfileSyntax)
    };
    Ok(ScaleSummary {
        previous: balanced.previous.to_owned(),
        balanced: next(balanced, Preset::Balanced)?,
        performance: next(performance, Preset::Performance)?,
    })
}

/// Accepts two explicit selections and returns only the displayed scales.
/// A valid image does not prove that the profile belongs to that executable
/// or that a renderer used it. This result never authorizes edits or launch.
pub fn preview_staged_executable_and_profile_copy(
    image: &Path, config: &Path,
) -> Result<ScaleSummary, PairRefusal> {
    describe_selections(image, config, verify_staged_x64_executable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const FIXTURE_DIGEST: [u8; 32] = [
        0xa3, 0xa5, 0x09, 0x1d, 0xfc, 0x1b, 0xe8, 0xdc, 0xa5, 0x9a, 0x37, 0x19, 0x4a, 0x59, 0xe4, 0x08, 0x41, 0xd4, 0x30, 0x8b, 0x87, 0xa1, 0x93, 0x82, 0x6c, 0xfc, 0xda, 0x35, 0xb6, 0x8f, 0xd4, 0xde
    ];
    fn fixture() -> [u8; 128] {
        let mut bytes = [0; 128];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        bytes[88..90].copy_from_slice(&[0x0b, 0x02]);
        bytes
    }
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
    }

    #[test]
    fn native_staged_image_read_only() {
        let mut root = std::env::temp_dir();
        root.push(format!("framepreset-stk-{}-Гонки東京", std::process::id()));
        fs::create_dir(&root).unwrap();
        let scratch = Scratch(root);
        let path = MEMBER.iter().fold(scratch.0.clone(), |p, name| p.join(name));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = fixture();
        fs::write(&path, original).unwrap();
        let before = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(verify_staged_x64_executable(&path), Err(Refusal::Size));
        assert_eq!(check(&path, 128, FIXTURE_DIGEST), Ok(()));
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let writer = OpenOptions::new().write(true).open(&path).unwrap();
        assert_eq!(check(&path, 128, FIXTURE_DIGEST), Err(Refusal::Open));
        drop(writer);
        assert_eq!(check(&path, 128, FIXTURE_DIGEST), Ok(()));
        let mut changed = original;
        changed[127] = 1;
        fs::write(&path, changed).unwrap();
        assert_eq!(check(&path, 128, FIXTURE_DIGEST), Err(Refusal::Digest));
        changed[68..70].copy_from_slice(&[0xaa, 0x64]);
        fs::write(&path, changed).unwrap();
        assert_eq!(check(&path, 128, FIXTURE_DIGEST), Err(Refusal::Image));
        assert_eq!(check(&path.with_file_name("supertuxkart.exe:stream"), 128, FIXTURE_DIGEST), Err(Refusal::Path));
        assert_eq!(check(&PathBuf::from("build-x86_64/bin/supertuxkart.exe"), 128, FIXTURE_DIGEST), Err(Refusal::Path));
        let wrong_arch = path.to_str().unwrap().replace("build-x86_64", "build-x86");
        assert_eq!(check(Path::new(&wrong_arch), 128, FIXTURE_DIGEST), Err(Refusal::Path));
    }
    #[test]
    fn native_explicit_pair_preview_only() {
        let root = std::env::temp_dir().join(format!("framepreset-stk-pair-{}-Гонки東京", std::process::id()));
        fs::create_dir(&root).unwrap();
        let scratch = Scratch(root);
        let image = MEMBER.iter().fold(scratch.0.clone(), |p, name| p.join(name));
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        fs::write(&image, fixture()).unwrap();
        let config = scratch.0.join("Profile copy").join("config.xml");
        fs::create_dir(config.parent().unwrap()).unwrap();
        let contents = "\u{feff}<stkconfig version=\"8\">\r\n<Video enable_dynamic_lights=\"true\" scale_rtts_factor=\"1.000\"/>\r\n</stkconfig>";
        fs::write(&config, contents).unwrap();
        let stamp = fs::metadata(&config).unwrap().modified().unwrap();
        let prove = |im: &Path| check(im, 128, FIXTURE_DIGEST);
        assert_eq!(preview_staged_executable_and_profile_copy(&image, &config),
                   Err(PairRefusal::Image(Refusal::Size)));
        assert_eq!(describe_selections(&image, &config, prove).unwrap(),
                   ScaleSummary { previous: "1.000".into(), balanced: "0.85".into(), performance: "0.70".into() });
        assert_eq!(fs::read(&config).unwrap(), contents.as_bytes());
        assert_eq!(fs::metadata(&config).unwrap().modified().unwrap(), stamp);
        assert_eq!(fs::read_dir(config.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(fs::read(&image).unwrap(), fixture());
        let writer = OpenOptions::new().write(true).open(&config).unwrap();
        assert_eq!(describe_selections(&image, &config, prove), Err(PairRefusal::ProfileFile(Refusal::Open)));
        drop(writer);
        assert_eq!(describe_selections(&image, &config.with_file_name("stk_config.xml"), prove),
                   Err(PairRefusal::ProfileFile(Refusal::Path)));
        fs::write(&config, contents.replace("1.000", "0.69")).unwrap();
        let unchanged = describe_selections(&image, &config, prove).unwrap();
        assert_eq!(unchanged, ScaleSummary { previous: "0.69".into(), balanced: "0.69".into(), performance: "0.69".into() });
        fs::write(&config, contents.replace("true", "false")).unwrap();
        assert_eq!(describe_selections(&image, &config, prove), Err(PairRefusal::ProfileSyntax(super::super::Refusal::Profile)));
        fs::write(&config, vec![b' '; super::super::MAX_BYTES + 1]).unwrap();
        assert_eq!(describe_selections(&image, &config, prove), Err(PairRefusal::ProfileFile(Refusal::Size)));
        fs::write(&image, b"wrong executable").unwrap();
        fs::remove_file(&config).unwrap();
        assert_eq!(describe_selections(&image, &config, prove), Err(PairRefusal::Image(Refusal::Size)));
    }

}
