//! Pure byte guards for one settings file. An approved installed-game binding,
//! verified durable backup, locking and replacement are separate responsibilities.
//! A decision never opens a file or authorizes a write by itself.

#[path = "preset_transaction/journal.rs"]
mod journal;
#[path = "preset_transaction/target.rs"]
mod target;
#[path = "preset_transaction/leaf.rs"]
mod leaf;
#[path = "preset_transaction/slot_name.rs"]
mod slot_name;
#[path = "preset_transaction/volume.rs"]
mod volume;
#[cfg(test)]
#[path = "preset_transaction/rename_plan.rs"]
mod rename_plan;
#[cfg(test)]
#[path = "preset_transaction/rename_record.rs"]
mod rename_record;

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

/// Logical state of an approved, single-file transaction. The caller must
/// durably persist and verify every phase change before using that phase.
/// This module does not store a journal or bind it to a filesystem identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(dead_code)] // Not connected to the read-only preview.
pub(super) enum Phase {
    PendingApply,
    Applied,
    PendingRestore,
    Restored,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Recovery<'a> {
    RefuseInvalid,
    RefuseConflict,
    Stable,
    Persist(Phase),
    ReplaceWith(&'a [u8]),
}

/// Recover from the last durable phase and a fresh observation. A replacement
/// is not acknowledgement: read the resulting bytes back and call again
/// with the same phase before persisting completion. Completed operations
/// never issue a write, even when the file exactly matches the other snapshot.
#[allow(dead_code)] // No production writer.
pub(super) fn recover<'a>(
    phase: Phase, before: &'a [u8], proposed: &'a [u8], current: &[u8],
) -> Recovery<'a> {
    let (intent, done, pending) = match phase {
        Phase::PendingApply => (Intent::Apply, Phase::Applied, true),
        Phase::Applied => (Intent::Apply, Phase::Applied, false),
        Phase::PendingRestore => (Intent::Restore, Phase::Restored, true),
        Phase::Restored => (Intent::Restore, Phase::Restored, false),
    };
    match decide(before, proposed, current, intent) {
        Decision::RefuseInvalid => Recovery::RefuseInvalid,
        Decision::RefuseConflict => Recovery::RefuseConflict,
        Decision::AlreadyAtDestination if pending => Recovery::Persist(done),
        Decision::AlreadyAtDestination => Recovery::Stable,
        Decision::ReplaceWith(bytes) if pending => Recovery::ReplaceWith(bytes),
        Decision::ReplaceWith(_) => Recovery::RefuseConflict,
    }
}

/// An explicit undo command is separate from restart recovery. Persist the
/// returned pending state before any write. If the original is already
/// present, close the transaction with no replacement.
#[allow(dead_code)] // No production writer.
pub(super) fn begin_restore(
    phase: Phase, before: &[u8], proposed: &[u8], current: &[u8],
) -> Recovery<'static> {
    match decide(before, proposed, current, Intent::Restore) {
        Decision::RefuseInvalid => Recovery::RefuseInvalid,
        _ if phase != Phase::Applied => Recovery::RefuseConflict,
        Decision::RefuseConflict => Recovery::RefuseConflict,
        Decision::AlreadyAtDestination => Recovery::Persist(Phase::Restored),
        Decision::ReplaceWith(_) => Recovery::Persist(Phase::PendingRestore),
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::{begin_restore, recover, Phase::*, Recovery::*};
    const OLD: &[u8] = b"; Original\r\nquality=3\r\n";
    const NEW: &[u8] = b"; Original\r\nquality=1\r\n";

    #[test]
    fn restart_each_side_of_each_replacement() {
        assert_eq!(recover(PendingApply, OLD, NEW, OLD), ReplaceWith(NEW));
        assert_eq!(recover(PendingApply, OLD, NEW, NEW), Persist(Applied));
        assert_eq!(recover(Applied, OLD, NEW, NEW), Stable);
        assert_eq!(begin_restore(Applied, OLD, NEW, NEW), Persist(PendingRestore));
        assert_eq!(recover(PendingRestore, OLD, NEW, NEW), ReplaceWith(OLD));
        assert_eq!(recover(PendingRestore, OLD, NEW, OLD), Persist(Restored));
        assert_eq!(recover(Restored, OLD, NEW, OLD), Stable);
    }

    #[test]
    fn clean_restart_never_reasserts_a_finished_operation() {
        assert_eq!(recover(Applied, OLD, NEW, OLD), RefuseConflict);
        assert_eq!(recover(Restored, OLD, NEW, NEW), RefuseConflict);
        assert_eq!(begin_restore(Applied, OLD, NEW, OLD), Persist(Restored));
        for phase in [PendingApply, PendingRestore, Restored] {
            for observed in [OLD, NEW] {
                assert_eq!(begin_restore(phase, OLD, NEW, observed), RefuseConflict);
            }
        }
    }

    #[test]
    fn all_phases_preserve_foreign_or_missing_content() {
        for phase in [PendingApply, Applied, PendingRestore, Restored] {
            let foreign = b"; edited externally\r\nquality=1\r\n";
            assert_eq!(recover(phase, OLD, NEW, foreign), RefuseConflict);
            assert_eq!(begin_restore(phase, OLD, NEW, foreign), RefuseConflict);
            assert_eq!(recover(phase, OLD, NEW, b""), RefuseInvalid);
            assert_eq!(begin_restore(phase, OLD, b"", OLD), RefuseInvalid);
        }
    }

    #[test]
    fn no_op_can_complete_without_requesting_a_write() {
        assert_eq!(recover(PendingApply, OLD, OLD, OLD), Persist(Applied));
        assert_eq!(begin_restore(Applied, OLD, OLD, OLD), Persist(Restored));
    }
}

/// A decoded record whose pair also passed the selected adapter's validation.
/// This is not authorization to write: the caller still owns file identity,
/// approval, durable storage and a checked compare-and-replace.
#[allow(dead_code)] // Not connected to the read-only preview.
pub(super) struct AdmittedJournal<'a>(journal::Record<'a>);

#[derive(Debug, Eq, PartialEq)]
pub(super) enum AdmissionError<E> {
    InvalidRecord,
    WrongBinding,
    DamagedRecord,
    NoChange,
    Pair(E),
}

#[allow(dead_code)] // No production caller.
impl<'a> AdmittedJournal<'a> {
    /// The binding and the adapter's preset must come from the approved
    /// operation, not from claims in the journal. Validate again on reopen;
    /// never obtain recovery directives from just a matching CRC or slot ID.
    pub(super) fn admit<E>(
        bytes: &'a [u8],
        binding: [u8; 32],
        check_pair: impl FnOnce(&[u8], &[u8]) -> Result<(), E>,
    ) -> Result<Self, AdmissionError<E>> {
        let record = journal::decode(bytes, binding).map_err(|error| match error {
            journal::Error::Invalid => AdmissionError::InvalidRecord,
            journal::Error::WrongBinding => AdmissionError::WrongBinding,
            journal::Error::Damaged => AdmissionError::DamagedRecord,
        })?;
        if record.before == record.proposed {
            return Err(AdmissionError::NoChange);
        }
        check_pair(record.before, record.proposed).map_err(AdmissionError::Pair)?;
        Ok(Self(record))
    }

    pub(super) fn restart(&self, current: &[u8]) -> Recovery<'a> {
        recover(self.0.phase, self.0.before, self.0.proposed, current)
    }

    pub(super) fn request_undo(&self, current: &[u8]) -> Recovery<'static> {
        begin_restore(self.0.phase, self.0.before, self.0.proposed, current)
    }
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    const KEY: [u8; 32] = [41; 32];
    const OLD: &[u8] = b"; unchanged\r\nquality=3\r\n";
    const NEW: &[u8] = b"; unchanged\r\nquality=1\r\n";
    const FOREIGN: &[u8] = b"; edited\r\nquality=1\r\n";

    fn record(phase: Phase, proposed: &[u8]) -> Vec<u8> {
        journal::encode(journal::Record { binding: KEY, phase, before: OLD, proposed }).unwrap()
    }

    fn exact_pair(before: &[u8], proposed: &[u8]) -> Result<(), ()> {
        if before == OLD && proposed == NEW { Ok(()) } else { Err(()) }
    }

    #[test]
    fn exact_pair_admission_precedes_replay_and_undo() {
        for (phase, old_result, new_result) in [
            (Phase::PendingApply, Recovery::ReplaceWith(NEW), Recovery::Persist(Phase::Applied)),
            (Phase::Applied, Recovery::RefuseConflict, Recovery::Stable),
            (Phase::PendingRestore, Recovery::Persist(Phase::Restored), Recovery::ReplaceWith(OLD)),
            (Phase::Restored, Recovery::Stable, Recovery::RefuseConflict),
        ] {
            let bytes = record(phase, NEW);
            let session = AdmittedJournal::admit(&bytes, KEY, exact_pair).unwrap();
            assert_eq!(session.restart(OLD), old_result);
            assert_eq!(session.restart(NEW), new_result);
            assert_eq!(session.restart(FOREIGN), Recovery::RefuseConflict);
            assert_eq!(session.request_undo(NEW), if phase == Phase::Applied {
                Recovery::Persist(Phase::PendingRestore)
            } else {
                Recovery::RefuseConflict
            });
        }
    }

    #[test]
    fn valid_record_with_an_unapproved_pair_is_rejected() {
        let bytes = record(Phase::PendingApply, FOREIGN);
        assert!(matches!(AdmittedJournal::admit(&bytes, KEY, exact_pair),
                         Err(AdmissionError::Pair(()))));
    }

    #[test]
    fn invalid_binding_damage_and_no_change_do_not_reach_adapter() {
        let bytes = record(Phase::PendingRestore, NEW);
        let unexpected = |_: &[u8], _: &[u8]| -> Result<(), ()> { panic!("adapter invoked") };
        assert!(matches!(AdmittedJournal::admit(&bytes, [42; 32], unexpected),
                         Err(AdmissionError::WrongBinding)));
        let mut damaged = bytes;
        damaged[50] ^= 1;
        assert!(matches!(AdmittedJournal::admit(&damaged, KEY, unexpected),
                         Err(AdmissionError::DamagedRecord)));
        assert!(matches!(AdmittedJournal::admit(&damaged[..32], KEY, unexpected),
                         Err(AdmissionError::InvalidRecord)));
        assert!(matches!(AdmittedJournal::admit(&record(Phase::PendingApply, OLD), KEY, unexpected),
                         Err(AdmissionError::NoChange)));
    }
}
