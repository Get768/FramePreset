//! Exact name checks for an explicitly selected staged SuperTuxKart copy.
//! The caller supplies normalized volume-relative names from already-held
//! handles and independently proves fixed local NTFS and the ordinary chain.
//! This is an extra read-only check, not an installed-game resolver or lease.
#![allow(dead_code)]

use super::target::{Identity, Slot};

pub(super) const MAX_PATH_UNITS: usize = 4096;
const STK_CONFIG_DIR: &[u8] = b"config-0.10";
const SEP: u16 = b'\\' as u16;
const STK_CONFIG_XML: &[u8] = b"config.xml";

pub(super) fn ordinary_component(part: &[u16]) -> bool {
    if part.is_empty() || part.len() > 255 || part.last() == Some(&(b'.' as u16))
        || part.starts_with(&[b' ' as u16]) || part.ends_with(&[b' ' as u16])
    {
        return false;
    }
    char::decode_utf16(part.iter().copied()).all(|value| {
        value.is_ok_and(|c| !c.is_control() && !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    })
}

pub(super) fn normal_path(path: &[u16]) -> bool {
    if path.len() > MAX_PATH_UNITS || path.first() != Some(&SEP) {
        return false;
    }
    path[1..].split(|&u| u == SEP).all(ordinary_component)
}

fn tail_under<'a>(parent: &[u16], child: &'a [u16]) -> Option<&'a [u16]> {
    child.strip_prefix(parent)?.strip_prefix(&[SEP])
}

fn exact_ascii(tail: Option<&[u16]>, ascii: &[u8]) -> bool {
    tail.is_some_and(|tail| tail.iter().copied().eq(ascii.iter().copied().map(u16::from)))
}

pub(super) fn matches_staged_parent(
    approved: Slot, observed: Slot, profile_name: &[u16], parent_name: &[u16],
) -> bool {
    approved == observed
        && approved.profile.volume != 0 && approved.profile.volume == approved.parent.volume
        && approved.profile.file != [0; 16] && approved.parent.file != [0; 16]
        && approved.profile != approved.parent
        && normal_path(profile_name) && normal_path(parent_name)
        && exact_ascii(tail_under(profile_name, parent_name), STK_CONFIG_DIR)
}

pub(super) fn matches_staged_config(
    approved: Slot, observed: Slot, leaf: Identity,
    profile_name: &[u16], parent_name: &[u16], leaf_name: &[u16],
) -> bool {
    matches_staged_parent(approved, observed, profile_name, parent_name)
        && leaf.volume == approved.profile.volume && leaf.file != [0; 16]
        && leaf != approved.profile && leaf != approved.parent && normal_path(leaf_name)
        && exact_ascii(tail_under(parent_name, leaf_name), STK_CONFIG_XML)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(n: u8) -> Identity { Identity { volume: 12, file: [n; 16] } }
    fn utf(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
    fn approved() -> Slot { Slot { profile: id(1), parent: id(2) } }

    #[test]
    fn exact_config_of_selected_profile_admits_unicode_but_not_another_name() {
        let p = r"\Users\Настройки 東京";
        let d = r"\Users\Настройки 東京\config-0.10";
        let slot = approved();
        let admit = |profile: &str, parent: &str, leaf: &str| {
            matches_staged_config(slot, slot, id(3), &utf(profile), &utf(parent), &utf(leaf))
        };
        assert!(admit(p, d, &format!(r"{d}\config.xml")));
        for suffix in [r"other\config.xml", "config.xml.bak", "CONFIG.XML", "config.xml:settings",
                       "config.xml.", "config.xml ", r".\config.xml", r"..\config.xml",
                       r"\config.xml", "/config.xml"] {
            assert!(!admit(p, d, &format!(r"{d}\{suffix}")), "{suffix}");
        }
        let name_twin = r"\Users\Настройки 東京 2\config-0.10";
        assert!(!admit(p, name_twin, &format!(r"{name_twin}\config.xml")));
        assert!(!admit(p, p, &format!(r"{p}\config.xml")));
        for child in ["config-0.11", "CONFIG-0.10", r"nested\config-0.10"] {
            let other = format!(r"{p}\{child}");
            assert!(!admit(p, &other, &format!(r"{other}\config.xml")));
        }
    }

    #[test]
    fn correct_names_do_not_replace_identity_checks() {
        let p = utf(r"\Users\Copy");
        let d = utf(r"\Users\Copy\config-0.10");
        let f = utf(r"\Users\Copy\config-0.10\config.xml");
        let slot = approved();
        let other = Slot { parent: id(4), ..slot };
        assert!(!matches_staged_config(slot, other, id(3), &p, &d, &f));
        assert!(!matches_staged_config(slot, slot, Identity { volume: 13, ..id(3) }, &p, &d, &f));
        assert!(!matches_staged_config(slot, slot, slot.parent, &p, &d, &f));
    }

    #[test]
    fn bounds_and_nonnormal_names_are_not_coerced() {
        let at_limit = format!(r"\{}", "a".repeat(255));
        assert!(normal_path(&utf(&at_limit)));
        assert!(!normal_path(&utf(&(at_limit + "a"))));
        let long = (0..20).map(|_| format!(r"\{}", "a".repeat(220))).collect::<String>();
        assert!(!normal_path(&utf(&long)));
        assert!(!normal_path(&[SEP, 0xd800]));
        assert!(!normal_path(&[SEP, b'a' as u16, 0]));
        for bad in [r"config.xml", r"\", r"\\server\config.xml", r"C:\config.xml", r"\dir\.\x",
                    r"\dir\..\x", r"\ dir\x"] {
            assert!(!normal_path(&utf(bad)), "{bad}");
        }
    }
}
