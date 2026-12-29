//! Byte-preserving, in-memory preview of one SuperTuxKart 1.5 graphics option.
//! The caller must independently verify game identity and renderer capability.
use roxmltree::{Document, Node, ParsingOptions};
use std::borrow::Cow;
use std::ops::Range;

const MAX_BYTES: usize = 256 * 1024;
const MAX_NODES: u32 = 4096;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset {
    Balanced,
    Performance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Size,
    Xml,
    Structure,
    Profile,
    Scale,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Preview<'a> {
    pub previous: &'a str,
    pub proposed: Cow<'a, [u8]>,
}

fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn raw_attribute<'a>(input: &'a str, node: Node<'_, 'a>, key: &str) -> Option<(&'a str, Range<usize>)> {
    let a = node.attribute_node(key)?;
    if input.get(a.range_qname())? != key {
        return None;
    }
    let r = a.range_value();
    let raw = input.get(r.clone())?;
    // Do not turn decoded entity references into candidate write locations.
    (a.value() == raw).then_some((raw, r))
}

// Parse the narrow expected syntax in units of 10^-8. No float rounding.
fn scale_units(s: &str) -> Option<u32> {
    const ONE: u32 = 100_000_000;
    if s == "1" {
        return Some(ONE);
    }
    let (whole, digits) = s.split_once('.')?;
    if !(1..=8).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let frac = digits.parse::<u32>().ok()? * 10u32.pow(8 - digits.len() as u32);
    match (whole, frac) {
        ("1", 0) => Some(ONE),
        ("0", n) if n > 0 => Some(n),
        _ => None,
    }
}

pub fn preview(input: &[u8], preset: Preset) -> Result<Preview<'_>, Refusal> {
    if input.is_empty() || input.len() > MAX_BYTES {
        return Err(Refusal::Size);
    }
    let xml = std::str::from_utf8(input).map_err(|_| Refusal::Xml)?;
    let source = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let offset = xml.len() - source.len();
    let start = source.trim_start_matches(xml_space);
    if start.starts_with("<?xml")
        && (start.len() != source.len()
            || ![
                "<?xml version=\"1.0\"?>",
                "<?xml version='1.0'?>",
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
                "<?xml version='1.0' encoding='UTF-8'?>",
            ].iter().any(|declaration| start.starts_with(declaration)))
    {
        return Err(Refusal::Xml);
    }
    // Reject even an empty internal DTD. Treat the literal marker as out of
    // profile anywhere, including comments. This is not a general XML editor.
    if source.contains("<!DOCTYPE") {
        return Err(Refusal::Xml);
    }
    let doc = Document::parse_with_options(source, ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        entity_resolver: None,
    }).map_err(|_| Refusal::Xml)?;
    for node in doc.descendants() {
        if node.is_pi() {
            return Err(Refusal::Xml);
        }
        if node.is_element() && (node.ancestors().skip(1).take(MAX_DEPTH + 1).count() > MAX_DEPTH
            || node.tag_name().namespace().is_some()
            || node.attributes().any(|a| a.namespace().is_some()))
        {
            return Err(Refusal::Structure);
        }
    }
    let mut roots = doc.root().children().filter(Node::is_element);
    let root = roots.next().ok_or(Refusal::Profile)?;
    if roots.next().is_some() || !root.has_tag_name("stkconfig")
        || raw_attribute(source, root, "version").map(|a| a.0) != Some("8")
    {
        return Err(Refusal::Profile);
    }
    let mut videos = root.children().filter(|n| n.has_tag_name("Video"));
    let video = videos.next().ok_or(Refusal::Profile)?;
    if videos.next().is_some()
        || raw_attribute(source, video, "enable_dynamic_lights").map(|a| a.0) != Some("true")
    {
        return Err(Refusal::Profile);
    }
    let (previous, r) = raw_attribute(source, video, "scale_rtts_factor").ok_or(Refusal::Scale)?;
    let current = scale_units(previous).ok_or(Refusal::Scale)?;
    let (target, replacement): (u32, &[u8]) = match preset {
        Preset::Balanced => (85_000_000, b"0.85"),
        Preset::Performance => (70_000_000, b"0.70"),
    };
    if target >= current {
        return Ok(Preview { previous, proposed: Cow::Borrowed(input) });
    }
    let output_len = input.len() - r.len() + replacement.len();
    if output_len > MAX_BYTES {
        return Err(Refusal::Size);
    }
    let mut output = Vec::with_capacity(output_len);
    output.extend_from_slice(&input[..offset + r.start]);
    output.extend_from_slice(replacement);
    output.extend_from_slice(&input[offset + r.end..]);
    Ok(Preview { previous, proposed: Cow::Owned(output) })
}

#[cfg(test)]
mod tests {
    use super::*;
    const OPEN: &str = "<stkconfig version='8'>";
    const VIDEO: &str = "<Video note='雪 &amp; text' enable_dynamic_lights='true' scale_rtts_factor = \"1.000\"/>";
    const CLOSE: &str = "</stkconfig>";

    #[test]
    fn exact_bytes_with_bom_unicode_comment_nested_group_quotes_crlf() {
        let config = format!("\u{feff}<?xml version=\"1.0\"?>\r\n<!--雪 {VIDEO}-->\r\n{OPEN}<Nested>{VIDEO}</Nested>\r\n{VIDEO}\r\n{CLOSE}\r\n");
        for (preset, target) in [(Preset::Balanced, "0.85"), (Preset::Performance, "0.70")] {
            let at = config.rfind("1.000").unwrap();
            let expected = format!("{}{target}{}", &config[..at], &config[at+5..]);
            let checked = preview(config.as_bytes(), preset).unwrap();
            assert_eq!(checked.previous, "1.000");
            assert_eq!(&*checked.proposed, expected.as_bytes());
        }
    }

    #[test]
    fn no_increase_keeps_borrowed_original() {
        for scale in ["0.60", "0.70000000", "0.00000001"] {
            let config = format!("{OPEN}{}{CLOSE}", VIDEO.replace("1.000", scale));
            let out = preview(config.as_bytes(), Preset::Performance).unwrap();
            assert!(matches!(out.proposed, Cow::Borrowed(_)));
            assert_eq!(out.proposed.as_ptr(), config.as_ptr());
        }
        let config = format!("{OPEN}{}{CLOSE}", VIDEO.replace("1.000", "0.70000001"));
        assert_ne!(&*preview(config.as_bytes(), Preset::Performance).unwrap().proposed, config.as_bytes());
    }

    #[test]
    fn refuses_wrong_profile_or_untrusted_xml() {
        for invalid in [
            format!("{OPEN}{VIDEO}{VIDEO}{CLOSE}"),
            format!("<stkconfig version='9'>{VIDEO}{CLOSE}"),
            format!("<stkconfig version='&#56;'>{VIDEO}{CLOSE}"),
            format!("{OPEN}{}{CLOSE}", VIDEO.replace("'true'", "'false'")),
            format!("{OPEN}{}{CLOSE}", VIDEO.replace("'true'", "'tr&#117;e'")),
            format!("<stkconfig xmlns='urn:unknown' version='8'>{VIDEO}{CLOSE}"),
            format!("{OPEN}<Nested>{VIDEO}</Nested>{CLOSE}"),
            format!("{OPEN}{VIDEO}<Video></Wrong>{CLOSE}"),
            format!("<?xml version='1.1'?>{OPEN}{VIDEO}{CLOSE}"),
            format!("<?xml version='1.0' encoding='UTF-16'?>{OPEN}{VIDEO}{CLOSE}"),
            format!("{OPEN}<?render instruction?>{VIDEO}{CLOSE}"),
            format!("<!DOCTYPE stkconfig []>{OPEN}{VIDEO}{CLOSE}"),
            format!("{OPEN}{VIDEO}{CLOSE}<extra/>"),
            format!("{OPEN}{}{CLOSE}", VIDEO.replace("note=", "scale_rtts_factor=")),
        ] {
            assert!(preview(invalid.as_bytes(), Preset::Balanced).is_err(), "{invalid:?}");
        }
        for scale in ["0", "0.0", "1.01", "0.8e0", "NaN", "&#49;", "0.911111111"] {
            let cfg = format!("{OPEN}{}{CLOSE}", VIDEO.replace("1.000", scale));
            assert_eq!(preview(cfg.as_bytes(), Preset::Balanced), Err(Refusal::Scale), "{scale}");
        }
        assert_eq!(preview(&[0xFF], Preset::Balanced), Err(Refusal::Xml));
    }

    #[test]
    fn refuses_excessive_depth_node_count_and_bytes() {
        let deep = format!("{OPEN}{VIDEO}{}{}{CLOSE}", "<n>".repeat(32), "</n>".repeat(32));
        assert_eq!(preview(deep.as_bytes(), Preset::Balanced), Err(Refusal::Structure));
        let wide = format!("{OPEN}{VIDEO}{}{CLOSE}", "<n/>".repeat(4096));
        assert_eq!(preview(wide.as_bytes(), Preset::Balanced), Err(Refusal::Xml));
        assert_eq!(preview(&vec![b' '; MAX_BYTES + 1], Preset::Balanced), Err(Refusal::Size));
        let short_scale = VIDEO.replace("1.000", "1");
        let body = format!("{OPEN}{short_scale}{CLOSE}");
        let at_limit = format!("{body}{}", " ".repeat(MAX_BYTES - body.len()));
        assert_eq!(preview(at_limit.as_bytes(), Preset::Balanced), Err(Refusal::Size));
    }
}

#[cfg(windows)]
pub mod portable_image;

/// Returns why the saved pair cannot be used even as a candidate for recovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairRefusal {
    UnsupportedOriginal(Refusal),
    NoChange,
    ProposalMismatch,
}

/// Recompute the *exact* sole permitted replacement for an independently
/// approved preset. A parseable journal and matching current bytes cannot
/// establish this semantic constraint. This check grants no write authority:
/// the caller still owns file and game identity, exact current-byte comparison,
/// a durable journal, and renderer validation.
pub fn verify_recovery_pair(
    before: &[u8], proposed: &[u8], approved: Preset,
) -> Result<(), PairRefusal> {
    let candidate = preview(before, approved).map_err(PairRefusal::UnsupportedOriginal)?;
    if candidate.proposed.as_ref() == before {
        return Err(PairRefusal::NoChange);
    }
    if candidate.proposed.as_ref() != proposed {
        return Err(PairRefusal::ProposalMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod recovery_pair_tests {
    use super::*;
    const BEFORE: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='1.000'/>\r\n</stkconfig>";
    const PERFORMANCE: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<!-- keep -->\r\n<Video width='1280' enable_dynamic_lights='true' scale_rtts_factor='0.70'/>\r\n</stkconfig>";

    #[test]
    fn exact_pair_is_bound_to_the_approved_preset() {
        let balanced = preview(BEFORE, Preset::Balanced).unwrap();
        assert_eq!(verify_recovery_pair(BEFORE, PERFORMANCE, Preset::Performance), Ok(()));
        assert_eq!(verify_recovery_pair(BEFORE, &balanced.proposed, Preset::Balanced), Ok(()));
        assert_eq!(verify_recovery_pair(BEFORE, PERFORMANCE, Preset::Balanced), Err(PairRefusal::ProposalMismatch));
        assert_eq!(verify_recovery_pair(BEFORE, &balanced.proposed, Preset::Performance), Err(PairRefusal::ProposalMismatch));
    }

    #[test]
    fn equivalent_scale_and_unrelated_mutations_are_not_authorized() {
        let original = std::str::from_utf8(PERFORMANCE).unwrap();
        for other in [original.replace("0.70", "0.7"), original.replace("1280", "800"),
                      original.replace("keep", "edit"), original.replace("\r\n", "\n")] {
            assert_eq!(verify_recovery_pair(BEFORE, other.as_bytes(), Preset::Performance),
                       Err(PairRefusal::ProposalMismatch));
        }
    }

    #[test]
    fn unsupported_original_and_no_op_cannot_create_recovery_authority() {
        let invalid = std::str::from_utf8(BEFORE).unwrap().replace("'true'", "'false'");
        assert!(matches!(verify_recovery_pair(invalid.as_bytes(), PERFORMANCE, Preset::Performance),
                         Err(PairRefusal::UnsupportedOriginal(_))));
        assert_eq!(verify_recovery_pair(PERFORMANCE, PERFORMANCE, Preset::Performance),
                   Err(PairRefusal::NoChange));
        assert_eq!(verify_recovery_pair(PERFORMANCE, BEFORE, Preset::Balanced),
                   Err(PairRefusal::NoChange));
    }
}
