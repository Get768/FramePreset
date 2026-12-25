//! Strict positive proof of one unnamed data stream only. No stream content or
//! unrelated file is opened by this measurement. No security descriptor writes.

#[derive(Debug, Eq, PartialEq)]
enum StreamFault { Header, Multiple, NotExactUnnamed, InvalidSize }

fn prove_plain_stream(buf: &[u8], file_length: u64) -> Result<(), StreamFault> {
    // FILE_STREAM_INFO field byte offsets. No alignment assumptions on test
    // input; FFI gives an explicit 8-byte aligned, fully initialized buffer.
    let header = buf.get(..24).ok_or(StreamFault::Header)?;
    let next = u32::from_le_bytes(header[0..4].try_into().unwrap());
    if next != 0 { return Err(StreamFault::Multiple); }
    let count = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    const UNNAMED: &[u8] = b":\0:\0$\0D\0A\0T\0A\0";
    if count != UNNAMED.len() || buf.get(24..24 + count) != Some(UNNAMED) {
        return Err(StreamFault::NotExactUnnamed);
    }
    let length = i64::from_le_bytes(header[8..16].try_into().unwrap());
    let allocated = i64::from_le_bytes(header[16..24].try_into().unwrap());
    // Our owned settings fixture is nonempty. The allocation size need not
    // equal stream bytes (e.g. resident data).
    if length <= 0 || length as u64 != file_length || allocated < 0 {
        return Err(StreamFault::InvalidSize);
    }
    Ok(())
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::preset_planner::fixture_transaction as txn;
    use std::{ffi::c_void, fs::File, io, mem::size_of, os::windows::io::AsRawHandle, ptr};

    const FILE_STREAM_INFO: u32 = 7;
    const FILE_ATTRIBUTE_TAG_INFO: u32 = 9;
    const FILE_ID_INFO: u32 = 18;
    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
    const READ_ONLY_VOLUME: u32 = 0x0008_0000;
    // Archive, normal, not content indexed. Prove exact word equality in the
    // test; no metadata normalization or attempt to change these bits.
    const BASIC_FLAGS: u32 = 0x0000_0020 | 0x0000_0080 | 0x0000_2000;

    #[repr(C)]
    #[derive(Clone, Copy, Eq, PartialEq)]
    struct Identity { serial: u64, id: [u8; 16] }
    #[repr(C)]
    struct Attributes { bits: u32, reparse_tag: u32 }
    #[repr(C, align(8))]
    struct StreamBuffer([u8; 4096]);

    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandleEx(file: *mut c_void, class: u32, out: *mut c_void, length: u32) -> i32;
        fn GetVolumeInformationByHandleW(file: *mut c_void, volume_name: *mut u16, volume_capacity: u32,
            volume_serial: *mut u32, max_component: *mut u32, fs_flags: *mut u32,
            fs_name: *mut u16, fs_capacity: u32) -> i32;
    }

    #[derive(Debug)]
    enum EvidenceError { Scope, Native { query: &'static str, code: Option<i32> }, UnexpectedVolume, NotPlain, Identity, Stream(StreamFault) }
    impl std::fmt::Display for EvidenceError {
        fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Scope => write!(out, "Synthetic fixture scope or regular-file check failed"),
                Self::Native { query, code } => write!(out, "{query} failed (Windows error {code:?})"),
                Self::UnexpectedVolume => write!(out, "Fixed local NTFS with stream enumeration was not established"),
                Self::NotPlain => write!(out, "Unexpected file attribute word or reparse tag"),
                Self::Identity => write!(out, "A stable nonzero handle identifier was not established"),
                Self::Stream(cause) => write!(out, "Exactly one unnamed data stream was not proven: {cause:?}"),
            }
        }
    }

    #[derive(Eq, PartialEq)]
    struct Evidence { identity: Identity, flags: u32, length: u64 }

    fn failure(query: &'static str) -> EvidenceError {
        EvidenceError::Native { query, code: io::Error::last_os_error().raw_os_error() }
    }

    fn read_meta(fixture: &txn::Fixture, leaf: txn::Entry) -> Result<Evidence, EvidenceError> {
        if !matches!(leaf, txn::Entry::Settings | txn::Entry::SettingsStage) { return Err(EvidenceError::Scope); }
        fixture.check().map_err(|_| EvidenceError::Scope)?;
        let file = txn::os::open_node(&fixture.item(leaf)).map_err(|_| failure("open owned synthetic leaf"))?;
        let legacy = txn::os::id(&file, false).map_err(|_| EvidenceError::Scope)?;
        let length = file.metadata().map_err(|_| failure("read fixture length"))?.len();
        ntfs(&file)?;
        let attrs = attributes(&file)?;
        let id = identity(&file)?;
        let mut streams = StreamBuffer([0; 4096]);
        if unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), FILE_STREAM_INFO,
            streams.0.as_mut_ptr().cast(), streams.0.len() as u32) } == 0 {
            return Err(failure("FileStreamInfo")); // no resize/alternate reader
        }
        prove_plain_stream(&streams.0, length).map_err(EvidenceError::Stream)?;
        let verified_len = file.metadata().map_err(|_| failure("recheck fixture length"))?.len();
        let checked_attrs = attributes(&file)?;
        if id != identity(&file)? || legacy != txn::os::id(&file, false).map_err(|_| EvidenceError::Scope)?
            || verified_len != length || checked_attrs.bits != attrs.bits {
            return Err(EvidenceError::Identity);
        }
        fixture.check().map_err(|_| EvidenceError::Scope)?;
        // Drop this read-only observer before returning; the preexisting native
        // fixture governs replacement and supplies its own final checks.
        Ok(Evidence { identity: id, flags: attrs.bits, length })
    }

    fn ntfs(file: &File) -> Result<(), EvidenceError> {
        let mut flags = 0u32;
        let mut fs_name = [0u16; 16];
        let success = unsafe { GetVolumeInformationByHandleW(file.as_raw_handle(), ptr::null_mut(),
            0, ptr::null_mut(), ptr::null_mut(), &mut flags, fs_name.as_mut_ptr(), fs_name.len() as u32) };
        if success == 0 { return Err(failure("GetVolumeInformationByHandleW")); }
        if fs_name[..5] != [78, 84, 70, 83, 0] || flags & FILE_NAMED_STREAMS == 0 || flags & READ_ONLY_VOLUME != 0 {
            return Err(EvidenceError::UnexpectedVolume);
        }
        Ok(())
    }

    fn identity(file: &File) -> Result<Identity, EvidenceError> {
        let mut output = Identity { serial: 0, id: [0;16] };
        let success = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), FILE_ID_INFO,
            ptr::from_mut(&mut output).cast(), size_of::<Identity>() as u32) };
        if success == 0 { return Err(failure("FileIdInfo")); }
        if output.serial == 0 || output.id.iter().all(|&b| b == 0) { return Err(EvidenceError::Identity); }
        Ok(output)
    }

    fn attributes(file: &File) -> Result<Attributes, EvidenceError> {
        let mut output = Attributes { bits: 0, reparse_tag: 0 };
        let success = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), FILE_ATTRIBUTE_TAG_INFO,
            ptr::from_mut(&mut output).cast(), size_of::<Attributes>() as u32) };
        if success == 0 { return Err(failure("FileAttributeTagInfo")); }
        if output.reparse_tag != 0 || output.bits == 0 || output.bits & !BASIC_FLAGS != 0 {
            return Err(EvidenceError::NotPlain);
        }
        Ok(output)
    }

    const _: () = {
        assert!(size_of::<Identity>() == 24);
        assert!(std::mem::offset_of!(Identity, id) == 8);
        assert!(size_of::<Attributes>() == 8);
        assert!(std::mem::align_of::<StreamBuffer>() == 8);
    };

    #[test]
    fn plain_ntfs_stream_and_full_file_id_follow_owned_fixture_replacement() {
        use txn::{Entry, Fixture, Point, FIXTURE};
        let f = Fixture::new().expect("safe ordinary fixed-local temporary fixture");
        let before = read_meta(&f, Entry::Settings).unwrap_or_else(|e| panic!("before: {e}"));
        let old = f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap().bytes;
        assert_eq!(old, FIXTURE);
        assert_eq!(before.length, old.len() as u64);
        let t = f.preview(crate::preset_planner::Preset::Balanced).unwrap();
        let planned = t.after.clone();
        let mut stage = None;
        f.apply(t, |point| {
            if point == Point::BeforeReplace {
                assert!(stage.is_none(), "must observe exactly one staged apply");
                let info = read_meta(&f, Entry::SettingsStage).unwrap_or_else(|e| panic!("apply stage: {e}"));
                assert!(info.identity.serial == before.identity.serial, "apply stage must share the volume");
                assert!(info.identity.id != before.identity.id, "apply stage must be a different file");
                assert_eq!(info.length, planned.len() as u64);
                assert_eq!(info.flags, before.flags);
                stage = Some(info);
            }
            Ok(())
        }).expect("existing fixture replacement");
        let stage = stage.expect("apply stage observed");
        let applied = read_meta(&f, Entry::Settings).unwrap_or_else(|e| panic!("after apply: {e}"));
        assert!(applied.identity == stage.identity, "published file must have full stage identity");
        assert_eq!(applied.flags, before.flags);
        assert_eq!(applied.length, stage.length);
        assert_eq!(f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap().bytes, planned);

        let mut stage = None;
        let result = f.undo(|point| {
            if point == Point::BeforeReplace {
                assert!(stage.is_none(), "must observe exactly one staged undo");
                let info = read_meta(&f, Entry::SettingsStage).unwrap_or_else(|e| panic!("undo stage: {e}"));
                assert!(info.identity.serial == applied.identity.serial, "undo stage must share the volume");
                assert!(info.identity.id != applied.identity.id, "undo stage must differ from applied file");
                assert_eq!(info.length, before.length);
                assert_eq!(info.flags, before.flags);
                stage = Some(info);
            }
            Ok(())
        });
        assert_eq!(result, Ok(txn::Recovery::Restored));
        let stage = stage.expect("undo stage observed");
        let rest = read_meta(&f, Entry::Settings).unwrap_or_else(|e| panic!("after undo: {e}"));
        assert!(rest.identity == stage.identity, "restored file must have full undo-stage identity");
        assert_eq!(rest.flags, before.flags);
        assert_eq!(rest.length, before.length);
        assert_eq!(f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap().bytes, old);
        println!("fixture evidence: NTFS, one unnamed nonempty stream, unchanged plain attribute word, staged full ID and exact bytes verified for apply/undo");
        println!("not verified: owner/DACL/label, timestamps, complete metadata, handle-relative production publication, crash durability");
    }

    const XML_FIXTURE: &[u8] = b"\xef\xbb\xbf<stkconfig version='8'>\r\n<Video enable_dynamic_lights='true' scale_rtts_factor='1.000'/>\r\n</stkconfig>\r\n";

    #[test]
    fn typed_xml_metadata_plain_roundtrip_preserves_supported_stream_shape() {
        use txn::{Entry, Fixture, Kind, Point, Profile};
        use framepreset_stk_preview_experiment::Preset;
        let f = Fixture::new_for(Kind::Stk, XML_FIXTURE).unwrap();
        let initial = read_meta(&f, Entry::Settings).unwrap();
        let t = f.preview_profile(Profile::Stk(Preset::Balanced)).unwrap();
        let planned = t.after.clone();
        let mut staged = None;
        f.apply(t, |point| {
            if point == Point::BeforeReplace {
                let info = read_meta(&f, Entry::SettingsStage).unwrap();
                assert!(info.identity.serial == initial.identity.serial && info.identity.id != initial.identity.id);
                assert!(info.flags == initial.flags && info.length == planned.len() as u64);
                assert!(staged.replace(info).is_none());
            }
            Ok(())
        }).unwrap();
        let applied = read_meta(&f, Entry::Settings).unwrap();
        assert!(applied == staged.take().unwrap());
        assert_eq!(f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap().bytes, planned);
        assert_eq!(f.undo(|point| {
            if point == Point::BeforeReplace {
                let info = read_meta(&f, Entry::SettingsStage).unwrap();
                assert!(info.identity.serial == initial.identity.serial && info.identity.id != applied.identity.id);
                assert!(info.flags == initial.flags && info.length == initial.length);
                assert!(staged.replace(info).is_none());
            }
            Ok(())
        }), Ok(txn::Recovery::Restored));
        assert!(read_meta(&f, Entry::Settings).unwrap() == staged.take().unwrap());
        assert_eq!(f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap().bytes, XML_FIXTURE);
    }

    #[test]
    fn typed_xml_metadata_declines_named_stream_before_any_replacement() {
        use txn::{Entry, Fixture, Kind, Profile};
        use framepreset_stk_preview_experiment::Preset;
        use std::{fs, io::Write};
        for after_apply in [false, true] {
            let f = Fixture::new_for(Kind::Stk, XML_FIXTURE).unwrap();
            let ticket = f.preview_profile(Profile::Stk(Preset::Performance)).unwrap();
            if after_apply { f.apply(ticket, |_| Ok(())).unwrap(); }
            let original = f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap();
            let before = read_meta(&f, Entry::Settings).unwrap();
            let journal = if after_apply { Some(f.view(Entry::Journal, txn::JOURNAL_MAX).unwrap()) } else { None };

            // A fixed named stream on this newly created fixture only. Do not
            // attempt to enumerate/copy/delete any stream of an outside file.
            let mut name = f.item(Entry::Settings).into_os_string();
            name.push(":FramePresetFixtureStream");
            let stream_marker = b"test fixture stream, preserve exactly";
            {
                let mut stream = fs::OpenOptions::new().write(true).create_new(true).open(&name).unwrap();
                stream.write_all(stream_marker).unwrap();
                stream.sync_all().unwrap();
            }
            // This probe is an admission decision only. A refusal must stop
            // before the test calls any replacement. Do not claim atomicity
            // against a writer that adds a stream after the last observation.
            assert!(matches!(read_meta(&f, Entry::Settings),
                Err(EvidenceError::Stream(StreamFault::Multiple | StreamFault::NotExactUnnamed))));
            let current = f.view(Entry::Settings, crate::preset_planner::MAX_BYTES).unwrap();
            assert!(txn::matches_snapshot(&original,&current));
            assert_eq!(before.length, current.bytes.len() as u64);
            assert_eq!(fs::read(&name).unwrap(),stream_marker);
            if let Some(record) = journal {
                assert!(txn::matches_snapshot(&record,&f.view(Entry::Journal,txn::JOURNAL_MAX).unwrap()));
            } else {
                assert!(!f.item(Entry::Journal).exists());
            }
            assert!(!f.item(Entry::SettingsStage).exists());
        }
    }

}

mod tests {
    use super::*;
    fn row(name: &str, len: i64, alloc: i64, next: u32) -> Vec<u8> {
        let data: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [next.to_le_bytes().to_vec(), (data.len() as u32).to_le_bytes().to_vec(),
         len.to_le_bytes().to_vec(), alloc.to_le_bytes().to_vec(), data].concat()
    }
    #[test]
    fn plain_stream_table_accepts_only_literal_default_stream() {
        assert_eq!(prove_plain_stream(&row("::$DATA", 44, 0, 0), 44), Ok(()));
        assert_eq!(prove_plain_stream(&row(":synthetic:$DATA", 44, 0, 0), 44), Err(StreamFault::NotExactUnnamed));
        assert_eq!(prove_plain_stream(&row("", 44, 0, 0), 44), Err(StreamFault::NotExactUnnamed));
        let mut multi = row("::$DATA", 44, 0, 40);
        multi.resize(40, 0);
        multi.extend(row(":synthetic:$DATA", 17, 0, 0));
        assert_eq!(prove_plain_stream(&multi, 44), Err(StreamFault::Multiple));
    }

    #[test]
    fn stream_table_rejects_malformed_sizes_incomplete_name_and_extra_entries() {
        for (len, alloc, expected) in [(0, 0, 0), (-1, 0, 33), (33, -1, 33), (33, 4096, 34)] {
            assert_eq!(prove_plain_stream(&row("::$DATA", len, alloc, 0), expected), Err(StreamFault::InvalidSize));
        }
        let fixed = row("::$DATA", 33, 4096, 0);
        assert_eq!(prove_plain_stream(&fixed[..23], 33), Err(StreamFault::Header));
        assert_eq!(prove_plain_stream(&fixed[..37], 33), Err(StreamFault::NotExactUnnamed));
        let mut huge = fixed.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(prove_plain_stream(&huge, 33), Err(StreamFault::NotExactUnnamed));
        let mut next = fixed;
        next[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(prove_plain_stream(&next, 33), Err(StreamFault::Multiple));
    }
}
