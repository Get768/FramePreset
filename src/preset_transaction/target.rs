//! Evidence checks for a future fixed-slot Windows adapter. No I/O.
//! An adapter must acquire these facts from held handles, independently
//! verify the game, profile, exact leaf name and local NTFS volume, and
//! keep the handles protected through the final compare/replace.
#![allow(dead_code)] // Not connected to the read-only preview.

use super::MAX_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Identity {
    pub volume: u64,
    pub file: [u8; 16],
}

impl Identity {
    fn present(self) -> bool {
        self.volume != 0 && self.file != [0; 16]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot {
    /// Profile and parent identities are stable across an approved replacement
    /// of the leaf. The leaf is selected by the specific adapter, not a path
    /// string supplied by the transaction journal.
    pub profile: Identity,
    pub parent: Identity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Observation {
    pub slot: Slot,
    pub leaf: Identity,
    pub size: u64,
    pub last_write: u64,
    pub links: u32,
    pub local_ntfs: bool,
    pub ordinary_chain: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Refusal {
    UnsupportedTarget,
    WrongSlot,
    ChangedObservation,
    SnapshotLength,
}

#[derive(Debug)]
pub(super) struct AdmittedObservation {
    sealed: Observation,
}

#[allow(dead_code)]
impl AdmittedObservation {
    /// Use the same verified file before/after the bounded read. Matching
    /// metadata is *not* a substitute for holding handles and checking bytes.
    pub(super) fn admit(
        approved: Slot, before: Observation, after: Observation, bytes_read: usize,
    ) -> Result<Self, Refusal> {
        for obs in [before, after] {
            if !obs.local_ntfs || !obs.ordinary_chain || obs.links != 1
                || !obs.slot.profile.present() || !obs.slot.parent.present() || !obs.leaf.present()
                || obs.slot.profile.volume != obs.slot.parent.volume
                || obs.slot.parent.volume != obs.leaf.volume
                || obs.slot.profile == obs.slot.parent || obs.leaf == obs.slot.profile
                || obs.leaf == obs.slot.parent
            {
                return Err(Refusal::UnsupportedTarget);
            }
            if obs.slot != approved {
                return Err(Refusal::WrongSlot);
            }
        }
        if before != after {
            return Err(Refusal::ChangedObservation);
        }
        if !(1..=MAX_BYTES).contains(&bytes_read) || before.size != bytes_read as u64 {
            return Err(Refusal::SnapshotLength);
        }
        Ok(Self { sealed: before })
    }

    /// Final recheck for this *one* observation, not for a later legitimate
    /// replacement. Reopen after replacement and independently admit anew.
    pub(super) fn still_observed(&self, current: Observation) -> bool {
        self.sealed == current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(n: u8) -> Identity { Identity { volume: 12, file: [n; 16] } }
    fn good() -> Observation {
        Observation { slot: Slot { profile: id(1), parent: id(2) }, leaf: id(3),
            size: 20, last_write: 512, links: 1, local_ntfs: true, ordinary_chain: true }
    }
    fn reject(approved: Slot, first: Observation, next: Observation, bytes: usize, why: Refusal) {
        assert_eq!(AdmittedObservation::admit(approved, first, next, bytes).unwrap_err(), why);
    }

    #[test]
    fn rejects_other_profiles_and_parents_even_with_identical_leaf_metadata() {
        let a = good();
        for other in [Slot { profile: id(4), ..a.slot }, Slot { parent: id(5), ..a.slot }] {
            let b = Observation { slot: other, ..a };
            reject(a.slot, b, b, 20, Refusal::WrongSlot);
        }
    }

    #[test]
    fn refuses_unsafe_or_incomplete_storage_facts() {
        let a = good();
        for unsafe_observation in [
            Observation { local_ntfs: false, ..a }, Observation { ordinary_chain: false, ..a },
            Observation { links: 0, ..a }, Observation { links: 2, ..a },
            Observation { leaf: a.slot.parent, ..a },
            Observation { leaf: Identity { volume: 19, ..a.leaf }, ..a },
            Observation { leaf: Identity { file: [0; 16], ..a.leaf }, ..a },
        ] {
            reject(a.slot, unsafe_observation, unsafe_observation, 20, Refusal::UnsupportedTarget);
        }
    }

    #[test]
    fn rejects_short_reads_and_observation_drift_but_allows_a_fresh_post_replace_read() {
        let a = good();
        let admitted = AdmittedObservation::admit(a.slot, a, a, 20).unwrap();
        assert!(admitted.still_observed(a));
        for n in [0, 19, 21, MAX_BYTES + 1] {
            reject(a.slot, a, a, n, Refusal::SnapshotLength);
        }
        let replaced = Observation { leaf: id(4), ..a };
        for changed in [replaced, Observation { last_write: 999, ..a }, Observation { size: 21, ..a }] {
            reject(a.slot, a, changed, 20, Refusal::ChangedObservation);
            assert!(!admitted.still_observed(changed));
        }
        assert!(AdmittedObservation::admit(a.slot, replaced, replaced, 20).is_ok());
    }
}
