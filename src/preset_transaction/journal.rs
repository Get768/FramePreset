//! Bounded representation for one logical transaction record. No file I/O.
//! CRC-32 detects accidental damage; it does not authenticate a journal.
//! Storage admission, verified slot identity and durable commits are separate.
#![allow(dead_code)] // Not connected to the read-only preview.

use super::{Phase, MAX_BYTES};

const MAGIC: &[u8; 4] = b"FPJ1";
const HEADER: usize = 4 + 1 + 3 + 32 + 4 + 4;
const TRAILER: usize = 4;
const LIMIT: usize = HEADER + 2 * MAX_BYTES + TRAILER;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Record<'a> {
    /// Opaque identifier of the approved adapter and target slot, supplied by
    /// the future verified owner, not inferred from the bytes or a raw path.
    pub binding: [u8; 32],
    pub phase: Phase,
    pub before: &'a [u8],
    pub proposed: &'a [u8],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error {
    Invalid,
    WrongBinding,
    Damaged,
}

pub(super) fn checksum(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

pub(super) fn encode(record: Record<'_>) -> Result<Vec<u8>, Error> {
    let before = record.before.len();
    let proposed = record.proposed.len();
    if record.binding == [0; 32] || !size_ok(before) || !size_ok(proposed) {
        return Err(Error::Invalid);
    }
    let phase = match record.phase {
        Phase::PendingApply => 1,
        Phase::Applied => 2,
        Phase::PendingRestore => 3,
        Phase::Restored => 4,
    };
    let mut bytes = Vec::with_capacity(HEADER + before + proposed + TRAILER);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&[phase, 0, 0, 0]);
    bytes.extend_from_slice(&record.binding);
    bytes.extend_from_slice(&(before as u32).to_le_bytes());
    bytes.extend_from_slice(&(proposed as u32).to_le_bytes());
    bytes.extend_from_slice(record.before);
    bytes.extend_from_slice(record.proposed);
    bytes.extend_from_slice(&checksum(&bytes).to_le_bytes());
    Ok(bytes)
}

fn size_ok(len: usize) -> bool {
    (1..=MAX_BYTES).contains(&len)
}

/// The caller must bound the file read to LIMIT+1 before calling. The borrowed
/// snapshots remain within the validated record; no allocation during decode.
pub(super) fn decode(bytes: &[u8], expected_binding: [u8; 32]) -> Result<Record<'_>, Error> {
    if !(HEADER + TRAILER + 2..=LIMIT).contains(&bytes.len())
        || expected_binding == [0; 32]
        || &bytes[..4] != MAGIC
        || bytes[5..8] != [0; 3]
    {
        return Err(Error::Invalid);
    }
    let phase = match bytes[4] {
        1 => Phase::PendingApply,
        2 => Phase::Applied,
        3 => Phase::PendingRestore,
        4 => Phase::Restored,
        _ => return Err(Error::Invalid),
    };
    let before = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
    let proposed = u32::from_le_bytes(bytes[44..48].try_into().unwrap()) as usize;
    if !size_ok(before) || !size_ok(proposed) || HEADER + before + proposed + TRAILER != bytes.len() {
        return Err(Error::Invalid);
    }
    let end = bytes.len() - TRAILER;
    let stored = u32::from_le_bytes(bytes[end..].try_into().unwrap());
    if checksum(&bytes[..end]) != stored {
        return Err(Error::Damaged);
    }
    if bytes[8..40] != expected_binding {
        return Err(Error::WrongBinding);
    }
    Ok(Record {
        binding: expected_binding,
        phase,
        before: &bytes[HEADER..HEADER + before],
        proposed: &bytes[HEADER + before..end],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{recover, Recovery};

    const KEY: [u8; 32] = [41; 32];
    fn example(phase: Phase) -> Record<'static> {
        Record { binding: KEY, phase, before: b"\xef\xbb\xbf; old\r\nq=3\r\n", proposed: b"\xef\xbb\xbf; old\r\nq=1\r\n" }
    }

    #[test]
    fn canonical_bytes_roundtrip_and_bind_exact_slot() {
        assert_eq!(checksum(b"123456789"), 0xcbf4_3926);
        for phase in [Phase::PendingApply, Phase::Applied, Phase::PendingRestore, Phase::Restored] {
            let record = example(phase);
            let bytes = encode(record).unwrap();
            assert_eq!(decode(&bytes, KEY), Ok(record));
            assert_eq!(encode(decode(&bytes, KEY).unwrap()).unwrap(), bytes);
            assert_eq!(decode(&bytes, [40; 32]), Err(Error::WrongBinding));
        }
    }

    #[test]
    fn all_single_bit_errors_and_truncations_are_rejected() {
        let bytes = encode(example(Phase::Applied)).unwrap();
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end], KEY).is_err());
        }
        let mut damaged = bytes.clone();
        damaged.push(0);
        assert!(decode(&damaged, KEY).is_err());
        let mut damaged = bytes.clone();
        for index in 0..bytes.len() {
            for bit in 0..8 {
                damaged[index] ^= 1 << bit;
                assert!(decode(&damaged, KEY).is_err());
                damaged[index] ^= 1 << bit;
            }
        }
        assert_eq!(damaged, bytes);
    }

    #[test]
    fn lengths_are_bounded_on_both_paths() {
        let max = vec![b'x'; MAX_BYTES];
        let larger = vec![b'x'; MAX_BYTES + 1];
        let record = Record { before: &max, proposed: &max, ..example(Phase::Applied) };
        let maximum = encode(record).unwrap();
        assert_eq!(maximum.len(), LIMIT);
        assert_eq!(decode(&maximum, KEY), Ok(record));
        assert_eq!(encode(Record { proposed: &larger, ..record }), Err(Error::Invalid));
        assert_eq!(encode(Record { before: b"", ..record }), Err(Error::Invalid));
        assert_eq!(encode(Record { binding: [0; 32], ..record }), Err(Error::Invalid));
        assert_eq!(decode(&vec![0; LIMIT+1], KEY), Err(Error::Invalid));
        let mut invalid_length = encode(example(Phase::Applied)).unwrap();
        invalid_length[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        let end = invalid_length.len() - TRAILER;
        let corrected = checksum(&invalid_length[..end]);
        invalid_length[end..].copy_from_slice(&corrected.to_le_bytes());
        assert_eq!(decode(&invalid_length, KEY), Err(Error::Invalid));
    }

    #[test]
    fn reopened_pending_record_never_overwrites_a_foreign_edit() {
        let original = example(Phase::PendingRestore);
        let bytes = encode(original).unwrap();
        let reopened = decode(&bytes, KEY).unwrap();
        let recover_from = |current| recover(reopened.phase, reopened.before, reopened.proposed, current);
        assert_eq!(recover_from(original.proposed), Recovery::ReplaceWith(original.before));
        assert_eq!(recover_from(original.before), Recovery::Persist(Phase::Restored));
        assert_eq!(recover_from(b"; foreign\r\nq=1\r\n"), Recovery::RefuseConflict);
    }
}

#[cfg(all(test, unix))]
#[path = "journal_crash_fixture.rs"]
mod crash_fixture;
