//! Pure byte guards for one settings file. An approved installed-game binding,
//! verified durable backup, locking and replacement are separate responsibilities.
//! A decision never opens a file or authorizes a write by itself.

pub(super) const MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Intent {
    Apply,
    #[allow(dead_code)] // Not connected to the read-only preview.
    Restore,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Decision<'a> {
    RefuseInvalid,
    RefuseConflict,
    AlreadyAtDestination,
    ReplaceWith(&'a [u8]),
}

/// Before and proposed must be the exact, bounded snapshots of the same
/// approved file, not just parsed settings or hashes. The caller must pass
/// bytes freshly read from a verified file and enforce atomic compare/replace.
pub(super) fn decide<'a>(
    before: &'a [u8], proposed: &'a [u8], current: &[u8], intent: Intent,
) -> Decision<'a> {
    if [before, proposed, current].into_iter().any(|b| b.is_empty() || b.len() > MAX_BYTES) {
        return Decision::RefuseInvalid;
    }
    let (source, destination) = match intent {
        Intent::Apply => (before, proposed),
        Intent::Restore => (proposed, before),
    };
    if current == destination {
        Decision::AlreadyAtDestination
    } else if current == source {
        Decision::ReplaceWith(destination)
    } else {
        Decision::RefuseConflict
    }
}

#[cfg(test)]
mod tests {
    use super::{decide, Decision::*, Intent::*, MAX_BYTES};

    #[test]
    fn exact_replay_and_undo_are_idempotent() {
        let before = b"\xef\xbb\xbf; comment\r\nquality=3\r\n";
        let proposed = b"\xef\xbb\xbf; comment\r\nquality=1\r\n";
        assert_eq!(decide(before, proposed, before, Apply), ReplaceWith(proposed));
        assert_eq!(decide(before, proposed, proposed, Apply), AlreadyAtDestination);
        assert_eq!(decide(before, proposed, proposed, Restore), ReplaceWith(before));
        assert_eq!(decide(before, proposed, before, Restore), AlreadyAtDestination);
    }

    #[test]
    fn refuses_edits_to_comments_and_line_endings_in_both_directions() {
        let before = b"; comment\r\nquality=3\r\n";
        let proposed = b"; comment\r\nquality=1\r\n";
        for intent in [Apply, Restore] {
            for other in [b"; edited!\r\nquality=1\r\n".as_slice(), b"; comment\nquality=1\n",
                          b"; comment\r\nquality=2\r\n", b"; foreign\r\nquality=3\r\n"] {
                assert_eq!(decide(before, proposed, other, intent), RefuseConflict);
            }
            assert_eq!(decide(before, before, proposed, intent), RefuseConflict);
            assert_eq!(decide(before, before, before, intent), AlreadyAtDestination);
        }
    }

    #[test]
    fn rejects_missing_or_out_of_budget_snapshots() {
        let maximum = vec![b'x'; MAX_BYTES];
        let larger = vec![b'x'; MAX_BYTES + 1];
        for intent in [Apply, Restore] {
            for invalid in [b"".as_slice(), larger.as_slice()] {
                assert_eq!(decide(invalid, b"y", b"y", intent), RefuseInvalid);
                assert_eq!(decide(b"x", invalid, b"x", intent), RefuseInvalid);
                assert_eq!(decide(b"x", b"y", invalid, intent), RefuseInvalid);
            }
            assert_eq!(decide(&maximum, &maximum, &maximum, intent), AlreadyAtDestination);
        }
    }
}
