//! Process-interruption acceptance on disposable files only. This is not a
//! production writer, a Windows filesystem test, or a power-loss test.
use super::{decode, encode, Record};
use super::super::{begin_restore, recover, Phase, Recovery};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{SystemTime, UNIX_EPOCH};

const KEY: [u8; 32] = [41; 32];
const OLD: &[u8] = b"; Original\r\nquality=3\r\n";
const NEW: &[u8] = b"; Original\r\nquality=1\r\n";
const FOREIGN: &[u8] = b"; Other editor\r\nquality=2\r\n";
const JOURNAL: &str = "fixture-test.fpj";
const SETTINGS: &str = "fixture-test.ini";
const CRASH: i32 = 73;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("framepreset-crash-{}-{stamp}", process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn atomic_fixture_write(root: &Path, name: &str, data: &[u8], stop_before_rename: bool) {
    let tmp = root.join(format!("{name}.{}.partial", process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp).unwrap();
    file.write_all(data).unwrap();
    file.sync_all().unwrap();
    drop(file);
    if stop_before_rename {
        process::exit(CRASH);
    }
    fs::rename(tmp, root.join(name)).unwrap();
    File::open(root).unwrap().sync_all().unwrap();
}

fn write_record(root: &Path, phase: Phase) {
    let bytes = encode(Record { binding: KEY, phase, before: OLD, proposed: NEW }).unwrap();
    atomic_fixture_write(root, JOURNAL, &bytes, false);
}

fn check(root: &Path, phase: Phase, contents: &[u8]) {
    let bytes = fs::read(root.join(JOURNAL)).unwrap();
    let actual = decode(&bytes, KEY).unwrap();
    assert_eq!((actual.phase, actual.before, actual.proposed), (phase, OLD, NEW));
    assert_eq!(fs::read(root.join(SETTINGS)).unwrap(), contents);
}

#[test]
fn crash_worker() {
    let Some(action) = std::env::var_os("FP_FIXTURE_WORKER_ACTION") else { return };
    let root = PathBuf::from(std::env::var_os("FP_FIXTURE_WORKER_ROOT").unwrap());
    assert!(root.file_name().unwrap().to_string_lossy().starts_with("framepreset-crash-"));
    let raw = fs::read(root.join(JOURNAL)).unwrap();
    let record = decode(&raw, KEY).unwrap();
    let current = fs::read(root.join(SETTINGS)).unwrap();
    let decision = recover(record.phase, record.before, record.proposed, &current);
    match (action.to_str().unwrap(), decision) {
        ("before" | "after", Recovery::ReplaceWith(bytes)) => {
            atomic_fixture_write(&root, SETTINGS, bytes, action == "before");
            process::exit(CRASH);
        }
        ("finish", Recovery::Persist(phase)) => write_record(&root, phase),
        ("foreign", Recovery::RefuseConflict) => (),
        _ => panic!("unexpected fixture state"),
    }
}

fn worker(root: &Path, action: &str, result: i32) {
    let test = concat!(module_path!(), "::crash_worker");
    let test = test.split_once("::").unwrap().1;
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("FP_FIXTURE_WORKER_ACTION", action)
        .env("FP_FIXTURE_WORKER_ROOT", root)
        .output().unwrap();
    assert_eq!(child.status.code(), Some(result), "worker {action}: {:?} {:?}", child.stdout, child.stderr);
    if result == 0 {
        assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"), "worker did not run");
    }
}

#[test]
fn interrupted_apply_and_restore_reopen_from_durable_phase() {
    let scratch = Scratch::new();
    let root = &scratch.0;
    atomic_fixture_write(root, SETTINGS, OLD, false);
    write_record(root, Phase::PendingApply);
    worker(root, "before", CRASH);
    check(root, Phase::PendingApply, OLD);
    worker(root, "after", CRASH);
    check(root, Phase::PendingApply, NEW);
    worker(root, "finish", 0);
    check(root, Phase::Applied, NEW);

    assert_eq!(begin_restore(Phase::Applied, OLD, NEW, NEW), Recovery::Persist(Phase::PendingRestore));
    write_record(root, Phase::PendingRestore);
    worker(root, "before", CRASH);
    check(root, Phase::PendingRestore, NEW);
    worker(root, "after", CRASH);
    check(root, Phase::PendingRestore, OLD);
    worker(root, "finish", 0);
    check(root, Phase::Restored, OLD);
    assert_eq!(fs::read_dir(root).unwrap().count(), 4, "only journal, settings and two harmless partial files");
}

#[test]
fn interrupted_restore_leaves_foreign_edit_and_journal_intact() {
    let scratch = Scratch::new();
    let root = &scratch.0;
    atomic_fixture_write(root, SETTINGS, NEW, false);
    write_record(root, Phase::PendingRestore);
    worker(root, "before", CRASH);
    atomic_fixture_write(root, SETTINGS, FOREIGN, false);
    let intent = fs::read(root.join(JOURNAL)).unwrap();
    worker(root, "foreign", 0);
    check(root, Phase::PendingRestore, FOREIGN);
    assert_eq!(intent, fs::read(root.join(JOURNAL)).unwrap());
}
