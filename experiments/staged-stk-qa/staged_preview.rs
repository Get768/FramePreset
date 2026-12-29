use super::*;
use framepreset_stk_preview_experiment::{preview, verify_recovery_pair, Preset};
use std::cell::Cell;

const BEFORE: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='1.000'/>\r\n</stkconfig>";
const EXPECTED: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='0.70'/>\r\n</stkconfig>";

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
        if snap != reviewed_bytes { return None; }
        calls.set(calls.get() + 1);
        let proposed = preview(&snap, preset).ok()?.proposed.into_owned();
        verify_recovery_pair(&snap, &proposed, preset).ok()?;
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
