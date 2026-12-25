//! Qualification for an explicitly typed private journal. No game paths.
use super::*;
use framepreset_stk_preview_experiment as stk;

const XML: &str = "\u{feff}<?xml version=\"1.0\"?>\r\n<!--雪-->\r\n<stkconfig version='8'>\r\n  <Video enable_dynamic_lights='true' scale_rtts_factor=\"1.000\"/>\r\n</stkconfig>\r\n";

fn fixture(xml: &str) -> Fixture {
    // Even this kind uses the fixture's fixed private leaf, never a game path.
    Fixture::new_for(Kind::Stk, xml.as_bytes()).unwrap()
}

fn proposed_ticket(f: &Fixture, profile: stk::Preset) -> Result<Ticket> {
    f.preview_profile(Profile::Stk(profile))
}

fn no_hook(_: Point) -> Result<()> { Ok(()) }

#[test]
fn stk_exact_closed_file_roundtrip_for_both_levels() {
    for (profile, expected) in [(stk::Preset::Balanced, "0.85"), (stk::Preset::Performance, "0.70")] {
        let f = fixture(XML);
        let before = f.view(Entry::Settings, MAX_BYTES).unwrap();
        let ticket = proposed_ticket(&f, profile).unwrap();
        assert_eq!(fs::read_dir(&f.path).unwrap().count(), 2);
        assert!(matches_snapshot(&before, &f.view(Entry::Settings, MAX_BYTES).unwrap()));
        f.apply(ticket, no_hook).unwrap();
        let applied = f.view(Entry::Settings, MAX_BYTES).unwrap();
        assert_eq!(applied.bytes, XML.replace("1.000", expected).as_bytes());
        assert_ne!(before.id, applied.id);
        assert_eq!(f.undo(no_hook), Ok(Recovery::Restored));
        assert_eq!(f.view(Entry::Settings, MAX_BYTES).unwrap().bytes, XML.as_bytes());
        assert_eq!(f.undo(no_hook), Ok(Recovery::Restored));
        assert_eq!(fs::read_dir(&f.path).unwrap().count(), 3);
    }
}

#[test]
fn stk_noop_and_unsupported_xml_never_make_an_intent() {
    for (xml, expected) in [
        (XML.replace("1.000", "0.70"), Err::NoChange),
        (XML.replace("'true'", "'false'"), Err::StalePreview),
        (XML.replace("version='8'", "version='9'"), Err::StalePreview),
    ] {
        let f = fixture(&xml);
        let original = f.view(Entry::Settings, MAX_BYTES).unwrap();
        assert_eq!(proposed_ticket(&f, stk::Preset::Balanced).unwrap_err(), expected);
        assert!(matches_snapshot(&original, &f.view(Entry::Settings, MAX_BYTES).unwrap()));
        assert!(!f.item(Entry::Journal).exists());
        assert_eq!(fs::read_dir(&f.path).unwrap().count(), 2);
    }
}

#[test]
fn stk_equal_bytes_at_new_identity_after_preview_are_refused() {
    let f = fixture(XML);
    let ticket = proposed_ticket(&f, stk::Preset::Balanced).unwrap();
    let foreign = f.path.join("mock-game-new-file");
    let new_id = write_new(&foreign, XML.as_bytes()).unwrap();
    assert_ne!(new_id, ticket.before.id);
    fs::rename(&foreign, f.item(Entry::Settings)).unwrap();
    assert_eq!(f.apply(ticket, no_hook), Err(Err::StalePreview));
    let now = f.view(Entry::Settings, MAX_BYTES).unwrap();
    assert_eq!(now.id, new_id);
    assert_eq!(now.bytes, XML.as_bytes());
    assert!(!f.item(Entry::Journal).exists());
}

#[test]
fn stk_game_shaped_rewrite_after_apply_preserves_bytes_and_intent() {
    for alters_bytes in [false, true] {
        let f = fixture(XML);
        f.apply(proposed_ticket(&f, stk::Preset::Performance).unwrap(), no_hook).unwrap();
        let applied = f.view(Entry::Settings, MAX_BYTES).unwrap();
        let journal = f.view(Entry::Journal, JOURNAL_MAX).unwrap();
        let competitor = f.path.join("mock-game-new-file");
        let mut bytes = applied.bytes;
        if alters_bytes { bytes.extend_from_slice(b"<!-- game owned -->\r\n"); }
        let replaced_id = write_new(&competitor, &bytes).unwrap();
        assert_ne!(applied.id, replaced_id);
        fs::rename(&competitor, f.item(Entry::Settings)).unwrap();
        assert_eq!(f.recovery(), Err(Err::Conflict));
        assert_eq!(f.undo(no_hook), Err(Err::Conflict));
        let current = f.view(Entry::Settings, MAX_BYTES).unwrap();
        assert_eq!(current.id, replaced_id);
        assert_eq!(current.bytes, bytes);
        assert!(matches_snapshot(&journal, &f.view(Entry::Journal, JOURNAL_MAX).unwrap()));
        assert_eq!(fs::read_dir(&f.path).unwrap().count(), 3);
    }
}

#[test]
fn stk_recovers_only_the_applied_identity_when_history_write_fails() {
    let f = fixture(XML);
    let ticket = proposed_ticket(&f, stk::Preset::Balanced).unwrap();
    assert_eq!(f.apply(ticket, |p| if p==Point::FinalHistory { Err(Err::Io) } else { Ok(()) }), Err(Err::HistoryPending));
    assert_eq!(f.recovery(), Ok(Recovery::Applied));
    assert_eq!(f.undo(no_hook), Ok(Recovery::Restored));
    assert_eq!(f.view(Entry::Settings, MAX_BYTES).unwrap().bytes, XML.as_bytes());
}


#[test]
fn stk_mismatched_format_wrong_profile_or_after_image_cannot_restore() {
    let f = fixture(XML);
    let mut invalid = proposed_ticket(&f, stk::Preset::Balanced).unwrap();
    invalid.after.push(b'x');
    assert_eq!(f.apply(invalid, no_hook), Err(Err::StalePreview));
    assert!(!f.item(Entry::Journal).exists());

    f.apply(proposed_ticket(&f, stk::Preset::Balanced).unwrap(), no_hook).unwrap();
    let applied = f.view(Entry::Settings, MAX_BYTES).unwrap();
    let leaf = f.item(Entry::Journal);
    let valid = fs::read(&leaf).unwrap();
    assert!(valid.starts_with(Kind::Stk.magic()));
    assert_eq!(Record::decode(&valid, f.seq, f.stamp.0, Kind::Ini).unwrap_err(), Err::CorruptJournal);
    let rec = Record::decode(&valid, f.seq, f.stamp.0, Kind::Stk).unwrap();
    let mut wrong_profile = rec;
    wrong_profile.profile = Profile::Stk(stk::Preset::Performance);
    fs::write(&leaf, wrong_profile.encode()).unwrap();
    assert_eq!(f.undo(no_hook), Err(Err::CorruptJournal));
    assert!(matches_snapshot(&applied, &f.view(Entry::Settings, MAX_BYTES).unwrap()));
    fs::write(&leaf, valid).unwrap();
    assert_eq!(f.undo(no_hook), Ok(Recovery::Restored));
}

#[cfg(windows)]
#[test]
fn stk_actual_held_handle_refuses_without_retry_and_preserves_owned_snapshots() {
    use std::os::windows::fs::OpenOptionsExt;
    let guard = |f: &Fixture| OpenOptions::new().read(true).share_mode(1)
        .open(f.item(Entry::Settings)).unwrap();
    let a = fixture(XML);
    let initial = a.view(Entry::Settings, MAX_BYTES).unwrap();
    let ticket = proposed_ticket(&a, stk::Preset::Balanced).unwrap();
    let lock = guard(&a);
    let refused = a.apply(ticket, no_hook);
    assert!(matches!(refused, Err(Err::RenameRefused(5 | 32 | 33))), "{refused:?}");
    assert!(matches_snapshot(&initial, &a.view(Entry::Settings, MAX_BYTES).unwrap()));
    assert_eq!(a.recovery(), Ok(Recovery::NotApplied));
    assert!(!a.item(Entry::SettingsStage).exists());
    drop(lock);
    assert!(matches_snapshot(&initial, &a.view(Entry::Settings, MAX_BYTES).unwrap()));

    let b = fixture(XML);
    b.apply(proposed_ticket(&b, stk::Preset::Performance).unwrap(), no_hook).unwrap();
    let edited = b.view(Entry::Settings, MAX_BYTES).unwrap();
    let lock = guard(&b);
    let refused = b.undo(no_hook);
    assert!(matches!(refused, Err(Err::RenameRefused(5 | 32 | 33))), "{refused:?}");
    assert!(matches_snapshot(&edited, &b.view(Entry::Settings, MAX_BYTES).unwrap()));
    assert_eq!(b.recovery(), Ok(Recovery::Applied));
    assert!(!b.item(Entry::SettingsStage).exists());
    drop(lock);
    assert!(matches_snapshot(&edited, &b.view(Entry::Settings, MAX_BYTES).unwrap()));
    assert_eq!(b.undo(no_hook), Ok(Recovery::Restored));
    assert_eq!(b.view(Entry::Settings, MAX_BYTES).unwrap().bytes, XML.as_bytes());
}
