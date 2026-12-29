use super::*;
use crate::steam_discovery::{discover_steam, LauncherPath, ProfileStatus, SteamOrigin, SupportedProfile};
use std::{fs, sync::atomic::{AtomicU64, Ordering}, time::{SystemTime, UNIX_EPOCH}};

fn bytes(data: &str) -> Vec<u8> {
    assert_eq!(data.len() % 2, 0);
    data.as_bytes().chunks_exact(2).map(|p| {
        (p[0] as char).to_digit(16).unwrap() as u8 * 16 + (p[1] as char).to_digit(16).unwrap() as u8
    }).collect()
}
fn preset(label: &str) -> Preset {
    match label {
        "max_fps" => Preset::MaxFps, "balanced" => Preset::Balanced,
        "potato" => Preset::Potato, "visual" => Preset::Visual,
        _ => panic!("unknown fixture preset: {label}"),
    }
}
fn pure(data: &[u8]) -> Result<Preview, PreviewError> {
    plan_bytes(data.to_vec(), PathBuf::from("GameUserSettings.ini"), Preset::Balanced)
}
fn error(data: &[u8]) -> PreviewError { pure(data).err().expect("expected rejection") }

#[test]
fn exact_python_093_byte_and_rejection_oracle() {
    let (mut positive, mut negative) = (0, 0);
    for case in include_str!("../fixtures/python-093.txt").lines().filter(|v| !v.starts_with('#')) {
        let cols: Vec<_> = case.split_ascii_whitespace().collect();
        let [result, tag, mode, input, output] = cols.as_slice() else { panic!("bad test fixture"); };
        let before = bytes(input);
        let plan = plan_bytes(before.clone(), PathBuf::from("GameUserSettings.ini"), preset(mode));
        if *result == "ok" {
            let plan = plan.unwrap_or_else(|e| panic!("{tag}/{mode}: {e}"));
            let after = bytes(output);
            assert_eq!(plan.changed(), before != after, "{tag}/{mode}");
            assert!(plan.before_bytes == before && plan.after_bytes == after, "{tag}/{mode}");
            positive += 1;
        } else {
            let fault = plan.err().unwrap_or_else(|| panic!("accepted {tag}"));
            let valid = match *tag {
                "duplicate-key" => matches!(fault, PreviewError::DuplicateSetting { .. }),
                "duplicate-section" => matches!(fault, PreviewError::DuplicateSection { .. }),
                "bad-number" | "number-too-long" => matches!(fault, PreviewError::InvalidSetting { .. }),
                "bad-header" => matches!(fault, PreviewError::InvalidHeader { .. }),
                "missing-section" => fault == PreviewError::MissingSection,
                "missing-settings" => fault == PreviewError::NoSupportedSetting,
                "binary" => fault == PreviewError::BinaryOrUnsupportedLineBreak,
                _ => false,
            };
            assert!(valid, "{tag}: {fault}");
            negative += 1;
        }
    }
    assert_eq!((positive, negative), (72, 8));
}

#[test]
fn safe_diff_displays_every_changed_scalar_without_private_comments() {
    let body = b"; DO-NOT-SHOW\r\n[ScalabilityGroups]\n  SG.SHADOWQUALITY = +003 ; SECRET\rsg.TextureQuality=0 // HIDDEN\nsg.ViewDistanceQuality=2\nOther=PRIVATE";
    let p = pure(body).unwrap();
    assert_eq!(p.preset(), Preset::Balanced);
    assert_eq!(p.changes(), &[
        Change { line: 3, setting: Setting::Shadow, before: "+003".to_owned(), after: 1 },
        Change { line: 4, setting: Setting::Texture, before: "0".to_owned(), after: 2 },
    ]);
    assert_eq!(p.value_diff(), "--- GameUserSettings.ini (before)\n+++ GameUserSettings.ini (preview)\n@@ line 3 @@\n-sg.ShadowQuality=+003\n+sg.ShadowQuality=1\n@@ line 4 @@\n-sg.TextureQuality=0\n+sg.TextureQuality=2\n");
    assert_eq!(p.after_bytes, b"; DO-NOT-SHOW\r\n[ScalabilityGroups]\n  SG.SHADOWQUALITY = 1 ; SECRET\rsg.TextureQuality=2 // HIDDEN\nsg.ViewDistanceQuality=2\nOther=PRIVATE");
}

#[test]
fn no_op_preserves_numeric_spelling_and_has_empty_diff() {
    let body = b"[ScalabilityGroups]\rsg.ShadowQuality=+0001\r\nsg.ViewDistanceQuality=02";
    let p = pure(body).unwrap();
    assert_eq!(p.after_bytes, body);
    assert!(!p.changed());
    assert!(p.changes().is_empty() && p.value_diff().is_empty());
}

#[test]
fn bounds_512_kib_and_12_000_physical_lines() {
    let prefix = b"[ScalabilityGroups]\nsg.ShadowQuality=3\n;";
    let mut large = prefix.to_vec();
    large.resize(MAX_BYTES, b'x');
    assert_eq!(pure(&large).unwrap().after_bytes.len(), MAX_BYTES);
    large.push(b'x');
    assert_eq!(error(&large), PreviewError::ExceedsBudget);
    let mut lines = prefix.to_vec();
    lines.extend(std::iter::repeat(b'\n').take(MAX_LINES - 2));
    assert!(pure(&lines).is_ok());
    lines.push(b'\n');
    assert_eq!(error(&lines), PreviewError::ExceedsBudget);
}

#[test]
fn strict_unicode_invalid_encodings_and_nonphysical_separators_refused() {
    for input in [
        &b"\xFE\xFF\x00"[..], &b"\xFF\xFE\x00\xD8"[..], &b"\xEF\xBB\xBF\xFF"[..],
        &b"\0\0\xFE\xFF\0\x11\0\0"[..], &b"\xFF\xFE\0\0\x01"[..],
    ] { assert_eq!(error(input), PreviewError::InvalidEncoding); }
    for separator in ['\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}', '\u{2029}', '\0'] {
        let input = format!("; marker{separator}[ScalabilityGroups]\nsg.ShadowQuality=0");
        assert_eq!(error(input.as_bytes()), PreviewError::BinaryOrUnsupportedLineBreak);
    }
}

#[test]
fn rejects_embedded_signature_and_non_text_control_characters() {
    for ch in ['\u{feff}', '\u{1}', '\u{1b}', '\u{7f}', '\u{80}', '\u{9f}'] {
        let input = format!("[ScalabilityGroups]\nsg.ShadowQuality=3\n{ch}sg.ShadowQuality=0");
        assert_eq!(error(input.as_bytes()), PreviewError::BinaryOrUnsupportedLineBreak, "{ch:?}");
        let mut le = vec![0xFF, 0xFE];
        le.extend(input.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(error(&le), PreviewError::BinaryOrUnsupportedLineBreak, "{ch:?}");
    }
    let input = "\u{feff}; Настройки 🎮\r\n[ScalabilityGroups]\r\n\tsg.ShadowQuality = 3";
    let p = pure(input.as_bytes()).unwrap();
    assert_eq!(p.after_bytes, input.replace(" = 3", " = 1").as_bytes());
}

#[test]
fn stricter_than_python_for_ambiguous_supported_key_shapes() {
    for line in [
        "!sg.ShadowQuality=ClearArray", "+sg.ShadowQuality=3", "-sg.ShadowQuality=3",
        ".sg.ShadowQuality=3", "sg.ShadowQuality", "sg.ShadowQuality: 3",
        "\"sg.ShadowQuality\"=3", "sg.ShadowQuality=٣", "sg.ShadowQuality=0 garbage",
        "sg.ShadowQuality=+", "sg.ShadowQuality=−3",
    ] {
        let input = format!("[ScalabilityGroups]\nsg.TextureQuality=3\r\n{line}");
        assert_eq!(error(input.as_bytes()), PreviewError::InvalidSetting { line: 3, setting: Setting::Shadow }, "{line}");
    }
    assert_eq!(error(b"[ ScalabilityGroups ]\nsg.ShadowQuality=2"), PreviewError::InvalidHeader { line: 1 });
    assert_eq!(error(b"[[ScalabilityGroups]\nsg.ShadowQuality=2"), PreviewError::InvalidHeader { line: 1 });
}

#[test]
fn supports_python_casefold_aliases_without_editing_key_spelling() {
    let input = "[ſcalabilityGroups]\nſg.EﬀectsQuality=0\nsg.PoﬆProceßQuality=0";
    let p = pure(input.as_bytes()).unwrap();
    assert_eq!(p.after_bytes, "[ſcalabilityGroups]\nſg.EﬀectsQuality=1\nsg.PoﬆProceßQuality=1".as_bytes());
    assert_eq!(error(format!("{input}\nsg.PostProcessQuality=0").as_bytes()),
        PreviewError::DuplicateSetting { line: 4, setting: Setting::PostProcess });
}

#[test]
fn only_selected_keys_in_exact_one_section_are_planned() {
    let input = b"[Unreal]\nsg.ShadowQuality=n/a\n[ScalabilityGroups]\nsg.Custom=value\nsg.ViewDistanceQuality=0\n[Other]\nsg.ViewDistanceQuality=-9";
    let p = pure(input).unwrap();
    assert_eq!(p.changes()[0].setting, Setting::ViewDistance);
    assert_eq!(p.changes().len(), 1);
    assert_eq!(p.after_bytes, b"[Unreal]\nsg.ShadowQuality=n/a\n[ScalabilityGroups]\nsg.Custom=value\nsg.ViewDistanceQuality=2\n[Other]\nsg.ViewDistanceQuality=-9");
}

struct Fixture { root: PathBuf, library: PathBuf, game: PathBuf, app_data: PathBuf, config: PathBuf, manifest: PathBuf }
const MANIFEST: &str = "\"AppState\"\r\n{\r\n \"appid\"\t\"1601580\"\r\n \"installdir\"\t\"Frostpunk Example\"\r\n \"name\" \"Frostpunk 2 synthetic QA\"\r\n \"StateFlags\" \"4\"\r\n}\r\n";
const INI: &[u8] = b"[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\n";
const EXE: &str = "Frostpunk2/Binaries/Win64/Frostpunk2-Win64-Shipping.exe";

impl Fixture {
    fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("framepreset-planner-{}-{nonce}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let library = root.join("Библиотека ñ");
        let game = library.join("steamapps").join("common").join("Frostpunk Example");
        let manifest = library.join("steamapps").join("appmanifest_1601580.acf");
        let app_data = root.join("Local Settings 假");
        let config = CONFIG.iter().fold(app_data.clone(), |current, part| current.join(part));
        // Structural PE fixture only. No runnable payload.
        let mut pe = [0u8; 128];
        pe[..2].copy_from_slice(b"MZ"); pe[60] = 64;
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[86..88].copy_from_slice(&2u16.to_le_bytes());
        pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes());
        fs::create_dir_all(game.join("Frostpunk2/Content")).unwrap();
        Self::file(&game.join(EXE), pe);
        Self::file(&manifest, MANIFEST);
        Self::file(&config, INI);
        Self { root, library, game, app_data, config, manifest }
    }
    fn file(path: &Path, data: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, data).unwrap();
    }
    fn game(&self) -> GameCandidate {
        let report = discover_steam(&[LauncherPath::SteamLibrary(self.library.clone())]);
        assert_eq!(report.games.len(), 1, "{report:?}"); report.games[0].clone()
    }
    fn preview(&self, game: &GameCandidate) -> Result<Preview, PreviewError> {
        preview_with(game, Preset::Balanced, || Ok(self.app_data.clone()))
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }

#[test]
fn actual_scanner_row_to_preview_does_not_change_config_or_create_history() {
    let f = Fixture::new();
    let other = f.app_data.join("nottheprofile.ini");
    Fixture::file(&other, "do not read");
    let modified = f.config.metadata().unwrap().modified().unwrap();
    let p = f.preview(&f.game()).unwrap();
    assert_eq!(p.path(), f.config);
    assert_eq!(p.after_bytes, b"[ScalabilityGroups]\r\nsg.ShadowQuality=1\r\n");
    assert_eq!(fs::read(&f.config).unwrap(), INI);
    assert_eq!(fs::read_to_string(other).unwrap(), "do not read");
    assert_eq!(f.config.metadata().unwrap().modified().unwrap(), modified);
    assert_eq!(fs::read_dir(f.config.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 2);
}

#[test]
fn stale_safe_row_stops_on_new_protection_markers() {
    let f = Fixture::new();
    let selected = f.game();
    Fixture::file(&f.game.join("Frostpunk2/Binaries/Win64/BEService.exe"), "synthetic");
    fs::remove_file(&f.config).unwrap();
    assert_eq!(preview_with(&selected, Preset::Balanced, || panic!("must not resolve config")).err(),
        Some(PreviewError::ProtectedInstall));
    assert_eq!(f.preview(&f.game()).err(), Some(PreviewError::ProtectedInstall));
}

#[test]
fn stale_or_forged_tuple_rejected_before_settings_read() {
    let f = Fixture::new();
    let selected = f.game();
    let evil = f.root.join("different-root");
    let mut game = selected.clone();
    game.local_path = evil.clone();
    assert_eq!(f.preview(&game).err(), Some(PreviewError::InstallUnverified));
    game = selected.clone();
    game.origin = SteamOrigin { library: f.library.clone(), manifest: evil.clone() };
    assert_eq!(f.preview(&game).err(), Some(PreviewError::InstallUnverified));
    game = selected.clone();
    game.profile = ProfileStatus::Verified { profile: SupportedProfile::Frostpunk2, executable: evil };
    assert_eq!(f.preview(&game).err(), Some(PreviewError::InstallUnverified));
    game = selected.clone(); game.app_id = 367520;
    assert_eq!(f.preview(&game).err(), Some(PreviewError::UnsupportedProfile));
    for corrupt in [
        MANIFEST.replace("\"4\"", "\"2\""),
        MANIFEST.replace("Frostpunk Example", "Not the install"),
        MANIFEST.replace("\"StateFlags\"", "\"appID\" \"1601580\"\r\n \"StateFlags\""),
    ] {
        Fixture::file(&f.manifest, corrupt);
        assert_eq!(f.preview(&selected).err(), Some(PreviewError::InstallUnverified));
    }
    Fixture::file(&f.manifest, MANIFEST.replace("\"StateFlags\"", "\"nested\"\r\n{\r\n \"appid\" \"1601580\"\r\n}\r\n \"StateFlags\""));
    assert!(matches!(f.game().profile, ProfileStatus::Verified { .. }));
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::InstallUnverified));
}

#[test]
fn profile_is_revalidated_after_resolving_the_config_root() {
    let f = Fixture::new();
    let selected = f.game();
    assert_eq!(preview_with(&selected, Preset::Balanced, || {
        Fixture::file(&f.game.join("Frostpunk2/Plugins/BattlEye"), "synthetic");
        Ok(f.app_data.clone())
    }).err(), Some(PreviewError::ProtectedInstall));
    assert_eq!(fs::read(&f.config).unwrap(), INI);
}

#[test]
fn missing_marker_readonly_file_and_oversize_handled() {
    let f = Fixture::new();
    let selected = f.game();
    let original = fs::metadata(&f.config).unwrap().permissions();
    let mut attrs = original.clone();
    attrs.set_readonly(true);
    fs::set_permissions(&f.config, attrs).unwrap();
    let result = f.preview(&selected);
    fs::set_permissions(&f.config, original).unwrap();
    assert!(result.is_ok());
    Fixture::file(&f.config, vec![b'x'; MAX_BYTES + 1]);
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::ExceedsBudget));
    fs::remove_file(&f.config).unwrap();
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::ConfigUnavailable));
    fs::remove_dir(f.game.join("Frostpunk2/Content")).unwrap();
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::InstallUnverified));
}

#[test]
fn multiply_linked_settings_refused_even_inside_correct_directory() {
    let f = Fixture::new();
    let selected = f.game();
    fs::hard_link(&f.config, f.root.join("alias.ini")).unwrap();
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::ConfigUnavailable));
}

#[cfg(unix)]
#[test]
fn symlinked_config_or_path_ancestor_is_not_resolved() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let selected = f.game();
    let copy = f.root.join("copied.ini");
    fs::rename(&f.config, &copy).unwrap(); symlink(&copy, &f.config).unwrap();
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::ConfigUnavailable));
    fs::remove_file(&f.config).unwrap(); fs::rename(&copy, &f.config).unwrap();
    let moved = f.root.join("moved");
    fs::rename(&f.app_data, &moved).unwrap(); symlink(&moved, &f.app_data).unwrap();
    assert_eq!(f.preview(&selected).err(), Some(PreviewError::ConfigUnavailable));
}

#[cfg(not(windows))]
#[test]
fn public_entry_point_never_uses_host_env_or_fixture_redirect() {
    let f = Fixture::new();
    assert_eq!(preview(&f.game(), Preset::Balanced).err(), Some(PreviewError::UnsupportedHost));
}

#[cfg(windows)]
#[test]
fn known_folder_location_only_no_file_access_or_writes() {
    // OS entry point only, never opens any file in the discovered folder.
    assert!(local_app_data().unwrap().is_absolute());
}
