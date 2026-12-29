use super::*;
use framepreset_stk_preview_experiment::{preview, verify_recovery_pair, Preset};
use std::cell::Cell;

const BEFORE: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='1.000'/>\r\n</stkconfig>";
const EXPECTED: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='0.70'/>\r\n</stkconfig>";

fn propose_reviewed(snap: &[u8], reviewed: &[u8], preset: Preset) -> Option<Vec<u8>> {
    if snap != reviewed { return None; }
    let proposed = preview(snap, preset).ok()?.proposed.into_owned();
    verify_recovery_pair(snap, &proposed, preset).ok()?;
    Some(proposed)
}

fn fixture(root: &str) -> NamedObservation {
    let identity = |n| Identity { volume: 1, file: [n; 16] };
    let parent = format!(r"{root}\config-0.10");
    NamedObservation {
        slot: Slot { profile: identity(1), parent: identity(2) },
        leaf: Leaf { id: identity(3), size: BEFORE.len() as u64, last_write: 1, links: 1, attrs: 0 },
        profile: root.encode_utf16().collect(),
        parent: parent.encode_utf16().collect(),
        name: format!(r"{parent}\config.xml").encode_utf16().collect(),
    }
}

#[test]
fn approved_staged_bytes_alone_reach_xml_preview() {
    struct Input<'a> {
        before: NamedObservation, after: NamedObservation, bytes: &'a [u8], reads: usize,
    }
    let approved = fixture(r"\Temp\Настройки 東京");
    let calls = Cell::new(0);
    let propose = |input: &mut Input<'_>, reviewed_bytes: &[u8], preset| -> Option<Vec<u8>> {
        let (_, snap) = read_exact_staged(approved.slot, input,
            |i| Ok(if i.reads == 0 { i.before.clone() } else { i.after.clone() }),
            |i| {
                i.reads += 1;
                Ok((i.before.leaf, i.bytes.to_vec()))
            }).ok()?;
        let proposed = propose_reviewed(&snap, reviewed_bytes, preset)?;
        calls.set(calls.get() + 1);
        Some(proposed)
    };

    let original = || Input { before: approved.clone(), after: approved.clone(), bytes: BEFORE, reads: 0 };
    let mut good = original();
    let result = propose(&mut good, BEFORE, Preset::Performance).unwrap();
    assert_eq!(result, EXPECTED);
    assert_eq!(good.bytes, BEFORE);
    assert!(verify_recovery_pair(BEFORE, &result, Preset::Balanced).is_err());

    let mut reparented = original();
    reparented.after = fixture(r"\Temp\Other");
    assert!(propose(&mut reparented, BEFORE, Preset::Performance).is_none());
    assert_eq!(reparented.reads, 1);

    let mut fallback = original();
    fallback.before.name = r"\Temp\Настройки 東京\config.xml".encode_utf16().collect();
    assert!(propose(&mut fallback, BEFORE, Preset::Performance).is_none());
    assert_eq!(fallback.reads, 0);

    let mut changed_bytes = BEFORE.to_vec();
    let offset = BEFORE.windows(4).position(|w| w == b"1280").unwrap();
    changed_bytes[offset..offset+4].copy_from_slice(b"1920");
    assert!(preview(&changed_bytes, Preset::Performance).is_ok());
    let mut changed = original();
    changed.bytes = &changed_bytes;
    assert!(propose(&mut changed, BEFORE, Preset::Performance).is_none());
    assert_eq!(changed.reads, 1);
    assert_eq!(calls.get(), 1);
}

#[cfg(windows)]
#[test]
fn native_staged_xml_preview_uses_held_handles_without_writing() {
    use std::{fs, io::{Seek, SeekFrom}, os::windows::fs::OpenOptionsExt, path::{Path, PathBuf},
              time::{SystemTime, UNIX_EPOCH}};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("FramePreset STK Настройки 東京 {} {nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = Scratch(root);
    let versioned = root.0.join("config-0.10");
    fs::create_dir(&versioned).unwrap();
    let config = versioned.join("config.xml");
    let fallback = root.0.join("config.xml");
    fs::write(&config, BEFORE).unwrap();
    fs::write(&fallback, BEFORE).unwrap();
    // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT.
    // These are directory-open flags, not requested privileges.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    let open = |p: &Path| fs::OpenOptions::new().read(true)
        .custom_flags(0x0220_0000).open(p).unwrap();
    let profile = open(&root.0);
    let parent = open(&versioned);
    let approved = windows::observe_slot(&profile, &parent).unwrap();
    let mut input = open(&config);

    let (_, bytes) = windows::read_staged_config(approved, &profile, &parent, &mut input).unwrap();
    assert_eq!(bytes, BEFORE);
    let planned = propose_reviewed(&bytes, BEFORE, Preset::Performance).unwrap();
    assert_eq!(planned.as_slice(), EXPECTED);
    assert_eq!(verify_recovery_pair(&bytes, &planned, Preset::Performance), Ok(()));
    assert_ne!(verify_recovery_pair(&bytes, &planned, Preset::Balanced), Ok(()));
    assert_eq!(fs::read(&config).unwrap(), BEFORE);

    let mut wrong = open(&fallback);
    wrong.seek(SeekFrom::Start(3)).unwrap();
    assert!(windows::read_staged_config(approved, &profile, &parent, &mut wrong).is_err());
    assert_eq!(wrong.stream_position().unwrap(), 3);
    assert_eq!(fs::read(&fallback).unwrap(), BEFORE);

    drop(input);
    let mut foreign = BEFORE.to_vec();
    let offset = BEFORE.windows(4).position(|w| w == b"1280").unwrap();
    foreign[offset..offset+4].copy_from_slice(b"1920");
    fs::write(&config, &foreign).unwrap(); // fixture simulates an intervening user edit
    let mut reopened = open(&config);
    let (_, changed) = windows::read_staged_config(approved, &profile, &parent, &mut reopened).unwrap();
    assert!(preview(&changed, Preset::Performance).is_ok());
    assert!(propose_reviewed(&changed, &bytes, Preset::Performance).is_none(),
            "previous exact preview cannot authorize the new bytes");
    assert_eq!(fs::read(&config).unwrap(), foreign);
    assert_eq!(fs::read(&fallback).unwrap(), BEFORE);
    println!("FRAMEPRESET_NATIVE_STAGED_XML_PASS unicode=yes staged=read preview=exact wrong_preset=refused root_fallback=refused foreign_preserved=yes install=no");
}
