//! Frostpunk 2 graphics preset preview. No write/apply/restore capability.
use crate::steam_discovery::GameCandidate;
use std::fmt;
use std::path::{Path, PathBuf};

const MAX_BYTES: usize = 512 * 1024;
const MAX_LINES: usize = 12_000;
const SECTION: &str = "scalabilitygroups";
const CONFIG: &[&str] = &["11bitstudios", "Frostpunk2", "Steam", "Saved", "Config", "Windows", "GameUserSettings.ini"];
const KEYS: [&str; 5] = [
    "sg.ShadowQuality", "sg.EffectsQuality", "sg.PostProcessQuality",
    "sg.ViewDistanceQuality", "sg.TextureQuality",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preset { MaxFps, Balanced, Potato, Visual }
impl Preset {
    fn values(self) -> [i32; 5] {
        match self {
            Self::MaxFps => [0, 0, 0, 1, 1],
            Self::Balanced => [1, 1, 1, 2, 2],
            Self::Potato => [0, 0, 0, 0, 0],
            Self::Visual => [3, 3, 3, 3, 3],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Setting { Shadow, Effects, PostProcess, ViewDistance, Texture }
impl Setting {
    const ALL: [Self; 5] = [Self::Shadow, Self::Effects, Self::PostProcess, Self::ViewDistance, Self::Texture];
    pub fn key(self) -> &'static str { KEYS[self as usize] }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PreviewError {
    UnsupportedHost, UnsupportedProfile, InstallUnverified, ProtectedInstall,
    InstallInspectionIncomplete, LocalAppDataUnavailable, ConfigUnavailable,
    ExceedsBudget, InvalidEncoding, BinaryOrUnsupportedLineBreak,
    InvalidHeader { line: usize }, MissingSection, DuplicateSection { line: usize },
    NoSupportedSetting, DuplicateSetting { line: usize, setting: Setting },
    InvalidSetting { line: usize, setting: Setting },
}
impl fmt::Display for PreviewError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedHost => write!(out, "A live preview requires Windows."),
            Self::UnsupportedProfile => write!(out, "No preset preview is supported for this game."),
            Self::InstallUnverified => write!(out, "The selected Steam installation could not be verified."),
            Self::ProtectedInstall => write!(out, "A known protection marker was found. Monitoring only."),
            Self::InstallInspectionIncomplete => write!(out, "The selected installation could not be fully inspected. Monitoring only."),
            Self::LocalAppDataUnavailable => write!(out, "Windows Local AppData could not be located."),
            Self::ConfigUnavailable => write!(out, "The settings file is missing, unsafe to open, or changed during the read."),
            Self::ExceedsBudget => write!(out, "The settings file exceeds the preview limit."),
            Self::InvalidEncoding => write!(out, "The settings file has an unsupported or malformed encoding."),
            Self::BinaryOrUnsupportedLineBreak => write!(out, "The settings file contains binary data or an unsupported line break."),
            Self::InvalidHeader { line } => write!(out, "Ambiguous section header at line {line}."),
            Self::MissingSection => write!(out, "One [ScalabilityGroups] section is required."),
            Self::DuplicateSection { line } => write!(out, "Another [ScalabilityGroups] section appears at line {line}."),
            Self::NoSupportedSetting => write!(out, "No supported setting was found. Save your settings in the game first."),
            Self::DuplicateSetting { line, setting } => write!(out, "Duplicate {} at line {line}.", setting.key()),
            Self::InvalidSetting { line, setting } => write!(out, "Unsupported syntax or value for {} at line {line}.", setting.key()),
        }
    }
}
impl std::error::Error for PreviewError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub line: usize,
    pub setting: Setting,
    /// ASCII scalar as stored, so a change from +003 is not misrepresented.
    pub before: String,
    pub after: i32,
}
pub struct Preview {
    path: PathBuf,
    preset: Preset,
    edits: Vec<Change>,
    // Exact proposed bytes stay private, never automatically emitted to UI/logs.
    before_bytes: Vec<u8>,
    after_bytes: Vec<u8>,
}
impl Preview {
    pub fn path(&self) -> &Path { &self.path }
    pub fn preset(&self) -> Preset { self.preset }
    pub fn changes(&self) -> &[Change] { &self.edits }
    pub fn changed(&self) -> bool { self.before_bytes != self.after_bytes }

    /// Complete projection of changed scalars; no comments, paths or unrelated
    /// settings. Deliberately not an apply-able file patch.
    pub fn value_diff(&self) -> String {
        use std::fmt::Write as _;
        if !self.changed() { return String::new(); }
        let mut out = String::from("--- GameUserSettings.ini (before)\n+++ GameUserSettings.ini (preview)\n");
        for item in &self.edits {
            let _ = write!(out, "@@ line {} @@\n-{}={}\n+{}={}\n",
                item.line, item.setting.key(), item.before, item.setting.key(), item.after);
        }
        out
    }
}

/// Call only in response to an explicit preview gesture on a selected Steam row.
/// There is no path argument or environment override. No game/config is written.
pub fn preview(game: &GameCandidate, preset: Preset) -> Result<Preview, PreviewError> {
    #[cfg(windows)] { preview_with(game, preset, local_app_data) }
    #[cfg(not(windows))] { let _ = (game, preset); Err(PreviewError::UnsupportedHost) }
}

#[cfg(any(windows, test))]
fn check_install(game: &GameCandidate) -> Result<(), PreviewError> {
    use crate::steam_discovery::{check_frostpunk2_preview, ProfileConcern, ProfileStatus};
    check_frostpunk2_preview(game).map_err(|status| match status {
        ProfileStatus::Unsupported => PreviewError::UnsupportedProfile,
        ProfileStatus::MonitorOnly(ProfileConcern::KnownAntiCheatMarker) => PreviewError::ProtectedInstall,
        ProfileStatus::MonitorOnly(ProfileConcern::InstallInspectionIncomplete) => PreviewError::InstallInspectionIncomplete,
        _ => PreviewError::InstallUnverified,
    })
}

#[cfg(any(windows, test))]
fn preview_with(game: &GameCandidate, preset: Preset,
                directory: impl FnOnce() -> Result<PathBuf, PreviewError>) -> Result<Preview, PreviewError> {
    use crate::steam_discovery::{read_preview_file, PreviewReadError};
    check_install(game)?;
    let path = CONFIG.iter().fold(directory()?, |path, part| path.join(part));
    let raw = read_preview_file(&path, MAX_BYTES).map_err(|e| match e {
        PreviewReadError::Limit => PreviewError::ExceedsBudget,
        PreviewReadError::Unavailable => PreviewError::ConfigUnavailable,
    })?;
    check_install(game)?;
    plan_bytes(raw, path, preset)
}

#[cfg(windows)]
fn local_app_data() -> Result<PathBuf, PreviewError> {
    use std::{ffi::c_void, os::windows::ffi::OsStringExt, ptr};
    #[repr(C)]
    struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
    const LOCAL_APP_DATA: Guid = Guid {
        a: 0xf1b32785, b: 0x6fba, c: 0x4fcf, d: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
    };
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(folder: *const Guid, flags: u32, user: isize, out: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, flags: u32) -> i32;
        fn CoUninitialize();
        fn CoTaskMemFree(value: *mut c_void);
    }
    struct Com;
    impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() }; } }
    struct TaskMem(*mut u16);
    impl Drop for TaskMem { fn drop(&mut self) { unsafe { CoTaskMemFree(self.0.cast()) }; } }

    let unavailable = PreviewError::LocalAppDataUnavailable;
    // Use this short-lived STA on a dedicated thread if the UI uses an MTA.
    if unsafe { CoInitializeEx(ptr::null_mut(), 0x2 | 0x4) } < 0 { return Err(unavailable); }
    let _com = Com; // Each success (including S_FALSE) must be balanced.
    let mut allocation = TaskMem(ptr::null_mut());
    // Current user, no creation; let our own local-path policy check existence,
    // instead of allowing the shell to probe a potentially redirected folder.
    let result = unsafe { SHGetKnownFolderPath(&LOCAL_APP_DATA, 0x4000, 0, &mut allocation.0) };
    if result < 0 || allocation.0.is_null() { return Err(unavailable); }
    let mut units = Vec::new();
    for index in 0..4096 {
        let unit = unsafe { *allocation.0.add(index) };
        if unit == 0 {
            return if units.is_empty() { Err(unavailable) }
                else { Ok(PathBuf::from(std::ffi::OsString::from_wide(&units))) };
        }
        units.push(unit);
    }
    Err(unavailable)
}

#[derive(Clone, Copy)]
enum Encoding { Utf8, Utf16Le, Utf16Be, Utf32Le, Utf32Be }

impl Encoding {
    fn decode(raw: &[u8]) -> Result<(Self, &[u8], String), PreviewError> {
        let (enc, size) = if raw.starts_with(&[0xFF, 0xFE, 0, 0]) { (Self::Utf32Le, 4) }
            else if raw.starts_with(&[0, 0, 0xFE, 0xFF]) { (Self::Utf32Be, 4) }
            else if raw.starts_with(&[0xEF, 0xBB, 0xBF]) { (Self::Utf8, 3) }
            else if raw.starts_with(&[0xFF, 0xFE]) { (Self::Utf16Le, 2) }
            else if raw.starts_with(&[0xFE, 0xFF]) { (Self::Utf16Be, 2) }
            else { (Self::Utf8, 0) };
        let (bom, body) = raw.split_at(size);
        let invalid = PreviewError::InvalidEncoding;
        let text = match enc {
            Self::Utf8 => std::str::from_utf8(body).map_err(|_| invalid)?.to_owned(),
            Self::Utf16Le | Self::Utf16Be => {
                if body.len() % 2 != 0 { return Err(invalid); }
                let units = body.chunks_exact(2).map(|p| {
                    let bytes = [p[0], p[1]];
                    if matches!(enc, Self::Utf16Le) { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) }
                });
                char::decode_utf16(units).collect::<Result<_, _>>().map_err(|_| invalid)?
            }
            Self::Utf32Le | Self::Utf32Be => {
                if body.len() % 4 != 0 { return Err(invalid); }
                body.chunks_exact(4).map(|p| {
                    let bytes = [p[0], p[1], p[2], p[3]];
                    let unit = if matches!(enc, Self::Utf32Le) { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) };
                    char::from_u32(unit).ok_or(PreviewError::InvalidEncoding)
                }).collect::<Result<_, _>>()?
            }
        };
        Ok((enc, bom, text))
    }
    fn encode(self, bom: &[u8], text: &str) -> Vec<u8> {
        let mut raw = Vec::from(bom);
        match self {
            Self::Utf8 => raw.extend_from_slice(text.as_bytes()),
            Self::Utf16Le | Self::Utf16Be => for unit in text.encode_utf16() {
                let bytes = if matches!(self, Self::Utf16Le) { unit.to_le_bytes() } else { unit.to_be_bytes() };
                raw.extend_from_slice(&bytes);
            },
            Self::Utf32Le | Self::Utf32Be => for unit in text.chars().map(|ch| ch as u32) {
                let bytes = if matches!(self, Self::Utf32Le) { unit.to_le_bytes() } else { unit.to_be_bytes() };
                raw.extend_from_slice(&bytes);
            },
        }
        raw
    }
}

#[derive(Clone, Copy)]
struct Slot { line: usize, start: usize, end: usize, current: i32 }

fn plan_bytes(before_bytes: Vec<u8>, path: PathBuf, preset: Preset) -> Result<Preview, PreviewError> {
    if before_bytes.len() > MAX_BYTES { return Err(PreviewError::ExceedsBudget); }
    let (encoding, bom, text) = Encoding::decode(&before_bytes)?;
    if text.chars().any(|ch| matches!(ch, '\0' | '\u{b}' | '\u{c}' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}')) {
        return Err(PreviewError::BinaryOrUnsupportedLineBreak);
    }
    let slots = parse(&text)?;
    let mut order = Vec::with_capacity(KEYS.len());
    for (setting, requested) in Setting::ALL.into_iter().zip(preset.values()) {
        if let Some(slot) = slots[setting as usize].filter(|slot| slot.current != requested) {
            order.push((slot, setting, requested));
        }
    }
    order.sort_by_key(|(slot, _, _)| slot.start);
    let mut edits = Vec::with_capacity(order.len());
    let after_bytes = if order.is_empty() { before_bytes.clone() } else {
        let mut after = String::with_capacity(text.len());
        let mut last_end = 0;
        for (slot, setting, new_value) in order {
            after.push_str(&text[last_end..slot.start]);
            let old = &text[slot.start..slot.end];
            after.push_str(&new_value.to_string());
            edits.push(Change { line: slot.line, setting, before: old.to_owned(), after: new_value });
            last_end = slot.end;
        }
        after.push_str(&text[last_end..]);
        encoding.encode(bom, &after)
    };
    if after_bytes.len() > MAX_BYTES { return Err(PreviewError::ExceedsBudget); }
    Ok(Preview { path, preset, edits, before_bytes, after_bytes })
}

fn parse(text: &str) -> Result<[Option<Slot>; 5], PreviewError> {
    let mut slots = [None; 5];
    let (mut offset, mut line) = (0usize, 0usize);
    let (mut saw_section, mut active) = (false, false);
    // Absolute UTF-8 byte indexes. Only ASCII CR/LF boundaries are used,
    // so moving offset never enters a multi-byte code point.
    while offset < text.len() {
        line += 1;
        if line > MAX_LINES { return Err(PreviewError::ExceedsBudget); }
        let end = offset + text.as_bytes()[offset..].iter().position(|ch| matches!(ch, b'\r' | b'\n')).unwrap_or(text.len() - offset);
        let content = text[offset..end].trim_start();
        if let Some(rest) = content.strip_prefix('[') {
            let Some((name, suffix)) = rest.split_once(']') else { return Err(PreviewError::InvalidHeader { line }); };
            if name.is_empty() || name.contains('[') || !(suffix.trim_start().is_empty() || suffix.trim_start().starts_with([';', '#'])) {
                return Err(PreviewError::InvalidHeader { line });
            }
            active = fold_matches(name, SECTION);
            if !active && fold_matches(name.trim(), SECTION) { return Err(PreviewError::InvalidHeader { line }); }
            if active {
                if saw_section { return Err(PreviewError::DuplicateSection { line }); }
                saw_section = true;
            }
        } else if active && !content.is_empty() && !content.starts_with([';', '#']) && !content.starts_with("//") {
            if let Some((key, raw)) = content.split_once('=') {
                if let Some(setting) = lookup(key.trim()) {
                    let invalid = || PreviewError::InvalidSetting { line, setting };
                    if slots[setting as usize].is_some() { return Err(PreviewError::DuplicateSetting { line, setting }); }
                    let value = raw.trim_start();
                    let first_digit = usize::from(value.starts_with(['+', '-']));
                    let digits = value.as_bytes()[first_digit..].iter().take_while(|ch| ch.is_ascii_digit()).count();
                    let size = first_digit + digits;
                    if digits == 0 || size > 9 { return Err(invalid()); }
                    let suffix = value[size..].trim_start_matches([' ', '\t']);
                    if !(suffix.is_empty() || suffix.starts_with([';', '#']) || suffix.starts_with("//")) {
                        return Err(invalid());
                    }
                    // trim_start/split_once both return views ending at line end.
                    let start = end - value.len();
                    slots[setting as usize] = Some(Slot {
                        line, start, end: start + size, current: value[..size].parse().map_err(|_| invalid())?,
                    });
                } else if let Some(setting) = suspicious_key(key) { return Err(PreviewError::InvalidSetting { line, setting }); }
            } else if let Some(setting) = suspicious_key(content) { return Err(PreviewError::InvalidSetting { line, setting }); }
        }
        offset = if text.as_bytes().get(end..end.saturating_add(2)) == Some(b"\r\n") { end + 2 } else { (end + 1).min(text.len()) };
    }
    if !saw_section { return Err(PreviewError::MissingSection); }
    if slots.iter().all(Option::is_none) { return Err(PreviewError::NoSupportedSetting); }
    Ok(slots)
}

// Only these six non-ASCII scalars casefold to substrings of our ASCII grammar.
fn fold_matches(text: &str, name: &str) -> bool {
    let mut target = name.as_bytes().iter().map(u8::to_ascii_lowercase);
    for ch in text.chars() {
        let matches = match ch {
            ascii if ascii.is_ascii() => target.next() == Some((ascii as u8).to_ascii_lowercase()),
            'ſ' => target.next() == Some(b's'),
            'ß' | 'ẞ' => target.next() == Some(b's') && target.next() == Some(b's'),
            'ﬀ' => target.next() == Some(b'f') && target.next() == Some(b'f'),
            'ﬅ' | 'ﬆ' => target.next() == Some(b's') && target.next() == Some(b't'),
            _ => false,
        };
        if !matches { return false; }
    }
    target.next().is_none()
}
fn lookup(key: &str) -> Option<Setting> {
    if key.len() > 96 { return None; }
    Setting::ALL.into_iter().find(|setting| fold_matches(key, setting.key()))
}
fn suspicious_key(input: &str) -> Option<Setting> {
    let input = input.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '+' | '-' | '.' | '!' | '"'));
    let token = input.split(|c: char| c.is_whitespace() || matches!(c, ':' | '"' | ';' | '#' | '/')).next()?;
    lookup(token)
}

#[cfg(test)]
#[path = "preset_planner_tests.rs"]
mod tests;

// Private synthetic write experiments do not exist in production compilation.
#[cfg(all(test, any(target_os = "linux", windows)))]
#[path = "fixture_transaction.rs"]
mod fixture_transaction;
