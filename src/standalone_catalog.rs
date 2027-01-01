//! Opt-in, bounded discovery inside one explicitly selected local folder.
//! Results are monitoring hints, never authorization to modify or launch a game.
use super::{checked, directory_prefix, standalone_monitor_hint, Node, StandaloneHint};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 2048;
const MAX_CANDIDATES: usize = 128;

#[derive(Debug, PartialEq, Eq)]
pub enum ScanError { Unavailable, EntryLimit, CandidateLimit }
#[derive(Debug, PartialEq, Eq)]
pub struct Candidate { pub executable: PathBuf, pub hint: StandaloneHint }

/// Inspect the selected folder and its immediate child directories only.
/// An incomplete listing never returns a misleading partial catalog.
pub fn scan(root: &Path) -> Result<Vec<Candidate>, ScanError> {
    let (top, complete) = directory_prefix(root, MAX_ENTRIES).map_err(|_| ScanError::Unavailable)?;
    if !complete { return Err(ScanError::EntryLimit); }
    let mut remaining = MAX_ENTRIES - top.len();
    let mut files = Vec::new();
    for (_, path) in &top {
        if checked(path, Node::File).is_ok() { files.push(path.clone()); }
        else if checked(path, Node::Directory).is_ok() {
            let (children, complete) = directory_prefix(path, remaining)
                .map_err(|_| ScanError::Unavailable)?;
            if !complete { return Err(ScanError::EntryLimit); }
            remaining -= children.len();
            files.extend(children.into_iter().map(|(_, p)| p));
        }
    }
    let mut candidates = Vec::new();
    for path in files {
        if !path.extension().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("exe")) {
            continue;
        }
        let hint = standalone_monitor_hint(&path);
        if matches!(hint, StandaloneHint::Unity | StandaloneHint::Godot | StandaloneHint::Unreal
            | StandaloneHint::UnityGodotConflict | StandaloneHint::MultipleMarkers) {
            if candidates.len() == MAX_CANDIDATES { return Err(ScanError::CandidateLimit); }
            candidates.push(Candidate { executable: path, hint });
        }
    }
    candidates.sort_by(|a,b| a.executable.cmp(&b.executable));
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p=std::env::temp_dir().join(format!("FramePreset catalog {} {}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&p).unwrap(); Self(p)
        }
        fn unity(&self, dir: &str, name: &str) -> PathBuf {
            let root=self.0.join(dir); fs::create_dir_all(&root).unwrap();
            let header=|dll: bool| {
                let mut pe=vec![0u8;90]; pe[..2].copy_from_slice(b"MZ");
                pe[60..64].copy_from_slice(&64u32.to_le_bytes()); pe[64..68].copy_from_slice(b"PE\0\0");
                pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
                pe[86..88].copy_from_slice(&(if dll {0x2002u16} else {2u16}).to_le_bytes());
                pe[88..90].copy_from_slice(&0x020bu16.to_le_bytes()); pe
            };
            let exe=root.join(format!("{name}.exe"));
            fs::write(&exe,header(false)).unwrap();
            fs::write(root.join("UnityPlayer.dll"),header(true)).unwrap();
            let data=root.join(format!("{name}_Data")); fs::create_dir_all(&data).unwrap();
            fs::write(data.join("boot.config"),b"fixture").unwrap(); exe
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
    #[test]
    fn selected_root_only_and_no_writes() {
        let f=Fixture::new();
        let a=f.unity("A","Game A"); let b=f.unity("B","Game B");
        f.unity("nested/deep","Hidden");
        fs::write(f.0.join("not-a-game.exe"),b"not PE").unwrap();
        let before=fs::read(&a).unwrap();
        let rows=scan(&f.0).unwrap();
        assert_eq!(rows.iter().map(|r| &r.executable).collect::<Vec<_>>(),vec![&a,&b]);
        assert!(rows.iter().all(|r| r.hint==StandaloneHint::Unity));
        assert_eq!(fs::read(a).unwrap(),before);
    }
    #[test]
    fn conflicting_markers_are_visible_but_never_admit_a_profile() {
        let f=Fixture::new();
        let exe=f.unity("A","Game");
        let root=exe.parent().unwrap();
        let mut pack=vec![0u8;88];
        pack[..4].copy_from_slice(b"GDPC");
        pack[4..8].copy_from_slice(&2u32.to_le_bytes());
        pack[8..12].copy_from_slice(&4u32.to_le_bytes());
        fs::write(root.join("Game.pck"), &pack).unwrap();
        let before=fs::read(&exe).unwrap();
        let rows=scan(&f.0).unwrap();
        assert_eq!(rows.len(),1);
        assert_eq!(rows[0].hint,StandaloneHint::UnityGodotConflict);
        let paks=root.join("Game/Content/Paks");
        fs::create_dir_all(&paks).unwrap();
        fs::write(paks.join("Game-Windows.pak"),b"fixture").unwrap();
        let rows=scan(&f.0).unwrap();
        assert_eq!(rows.len(),1);
        assert_eq!(rows[0].hint,StandaloneHint::MultipleMarkers);
        assert_eq!(fs::read(&exe).unwrap(),before);
        assert_eq!(fs::read(root.join("Game.pck")).unwrap(),pack);
    }
    #[test]
    fn candidate_limit_is_inclusive_and_never_returns_a_partial_catalog() {
        let f=Fixture::new();
        for n in 0..MAX_CANDIDATES {
            f.unity("games",&format!("Game{n:03}"));
        }
        let rows=scan(&f.0).unwrap();
        assert_eq!(rows.len(),MAX_CANDIDATES);
        assert!(rows.windows(2).all(|pair|pair[0].executable<pair[1].executable));
        let extra=f.unity("games","Extra");
        let before=fs::read(&extra).unwrap();
        assert_eq!(scan(&f.0),Err(ScanError::CandidateLimit));
        assert_eq!(fs::read(extra).unwrap(),before);
    }
    #[test]
    fn incomplete_listing_refuses_all_results() {
        let f=Fixture::new(); f.unity("A","Game");
        for i in 0..MAX_ENTRIES { fs::write(f.0.join(format!("extra{i}")),b"").unwrap(); }
        assert_eq!(scan(&f.0),Err(ScanError::EntryLimit));
    }
    #[cfg(unix)]
    #[test]
    fn linked_directory_is_not_traversed() {
        let f=Fixture::new(); let outside=Fixture::new(); outside.unity("game","Game");
        std::os::unix::fs::symlink(outside.0.join("game"),f.0.join("linked")).unwrap();
        assert!(scan(&f.0).unwrap().is_empty());
        assert_eq!(scan(&f.0.join("linked")),Err(ScanError::Unavailable));
    }
}
