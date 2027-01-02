//! Recycle Bin cleanup through the session interface. All paths are created in
//! a temporary directory. The fake moves entries within that directory only.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use declutterer_core::{
    CleanupEvent, CleanupMode, CleanupOutcome, Environment, RecycleBinStatus, Review, ScanEvent,
    Session, VolumeKind,
};
use tempfile::TempDir;

#[derive(Clone)]
struct Machine {
    root: PathBuf,
    available: Arc<AtomicBool>,
    fail: bool,
    calls: Arc<Mutex<Vec<PathBuf>>>,
}

impl Environment for Machine {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }

    fn recycle_bin_status(&self, _: &Path) -> RecycleBinStatus {
        if self.available.load(Ordering::SeqCst) {
            RecycleBinStatus::Available
        } else {
            RecycleBinStatus::Unavailable("Disabled on this drive".into())
        }
    }

    fn permits_removal(&self, path: &Path) -> bool {
        path.parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .is_some_and(|parent| parent.starts_with(&self.root))
    }

    fn move_to_recycle_bin(&self, path: &Path) -> io::Result<()> {
        assert!(self.permits_removal(path));
        let mut calls = self.calls.lock().unwrap();
        calls.push(path.to_path_buf());
        if self.fail {
            return Err(io::Error::other("Item is too large for the Recycle Bin"));
        }
        fs::rename(
            path,
            self.root.join("fake-bin").join(calls.len().to_string()),
        )
    }
}

struct Fixture {
    _temp: TempDir,
    machine: Machine,
    session: Session<Machine>,
    target: PathBuf,
    plan: declutterer_core::ScanPlan,
    result: declutterer_core::ScanResult,
    review: Review,
}

fn fixture(fail: bool) -> Fixture {
    let temp = TempDir::new().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    let project = root.join("project");
    let target = project.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::create_dir(root.join("fake-bin")).unwrap();
    fs::write(project.join("Cargo.toml"), b"").unwrap();
    fs::write(target.join("output"), b"test output").unwrap();
    let machine = Machine {
        root,
        available: Arc::new(AtomicBool::new(true)),
        fail,
        calls: Arc::default(),
    };
    let session = Session::new(machine.clone());
    let plan = session.prepare_path(&project).unwrap();
    let result = session
        .start(&plan)
        .iter()
        .find_map(|event| match event {
            ScanEvent::Finished(result) => Some(result),
            _ => None,
        })
        .unwrap();
    let mut review = Review::default();
    review.update(result.build_outputs.clone());
    review.set_ticked(&target, true);
    Fixture {
        _temp: temp,
        machine,
        session,
        target,
        plan,
        result,
        review,
    }
}

impl Fixture {
    fn request(&self, mode: CleanupMode) -> Option<declutterer_core::FirstConfirmation> {
        self.session
            .request_cleanup(&self.plan, &self.result, &self.review, mode)
    }

    fn run(&self, first: declutterer_core::FirstConfirmation) -> declutterer_core::CleanupReport {
        self.session
            .clean_up(first.confirm_recycle().unwrap())
            .iter()
            .find_map(|event| match event {
                CleanupEvent::Finished(report) => Some(report),
                _ => None,
            })
            .unwrap()
    }
}

#[test]
fn recycle_failure_leaves_the_file_and_never_uses_permanent_delete() {
    let fixture = fixture(true);
    let report = fixture.run(fixture.request(CleanupMode::MoveToRecycleBin).unwrap());
    assert!(matches!(report.items[0].outcome, CleanupOutcome::Failed(_)));
    assert_eq!(
        fs::read(fixture.target.join("output")).unwrap(),
        b"test output"
    );
    assert!(!fixture.machine.calls.lock().unwrap().is_empty());
}

#[test]
fn one_confirmation_moves_the_folder_and_its_contents_together() {
    let fixture = fixture(false);
    let first = fixture.request(CleanupMode::MoveToRecycleBin).unwrap();
    assert_eq!(first.summary().mode, CleanupMode::MoveToRecycleBin);
    assert_eq!(first.summary().items.len(), 1);
    assert!(fixture.target.join("output").exists());
    let report = fixture.run(first);
    assert_eq!(report.items[0].outcome, CleanupOutcome::Removed);
    assert!(!fixture.target.exists());
    assert_eq!(
        fs::read(fixture.machine.root.join("fake-bin/1/output")).unwrap(),
        b"test output"
    );
    assert_eq!(
        *fixture.machine.calls.lock().unwrap(),
        std::slice::from_ref(&fixture.target)
    );
}

#[test]
fn unavailable_bin_leaves_permanent_delete_available_with_two_confirmations() {
    let fixture = fixture(false);
    fixture.machine.available.store(false, Ordering::SeqCst);
    assert!(fixture.request(CleanupMode::MoveToRecycleBin).is_none());
    let first = fixture.request(CleanupMode::PermanentDelete).unwrap();
    assert!(first.confirm_recycle().is_none());
    assert!(fixture.target.join("output").exists());
    assert!(fixture.machine.calls.lock().unwrap().is_empty());
}

#[test]
fn a_bin_disabled_after_confirmation_is_skipped() {
    let fixture = fixture(false);
    let first = fixture.request(CleanupMode::MoveToRecycleBin).unwrap();
    fixture.machine.available.store(false, Ordering::SeqCst);
    let report = fixture.run(first);
    assert!(matches!(
        report.items[0].outcome,
        CleanupOutcome::Skipped(_)
    ));
    assert!(fixture.target.join("output").exists());
    assert!(fixture.machine.calls.lock().unwrap().is_empty());
}

#[test]
fn a_new_database_prevents_a_recycle_move() {
    let fixture = fixture(false);
    let first = fixture.request(CleanupMode::MoveToRecycleBin).unwrap();
    fs::write(fixture.target.join("new.sqlite"), b"keep").unwrap();
    let report = fixture.run(first);
    assert!(matches!(
        report.items[0].outcome,
        CleanupOutcome::Skipped(_)
    ));
    assert!(fixture.target.join("new.sqlite").exists());
    assert!(fixture.machine.calls.lock().unwrap().is_empty());
}

#[test]
fn a_preserved_child_stays_while_other_content_is_recycled() {
    let mut fixture = fixture(false);
    // Name-only parents expose nested candidates for individual selection.
    fs::remove_file(fixture.machine.root.join("project").join("Cargo.toml")).unwrap();
    let child = fixture.target.join("app").join("node_modules");
    fs::create_dir_all(&child).unwrap();
    fs::write(fixture.target.join("app").join("package.json"), b"{}").unwrap();
    fs::write(child.join("keep"), b"keep").unwrap();
    let result = fixture
        .session
        .start(&fixture.plan)
        .iter()
        .find_map(|event| match event {
            ScanEvent::Finished(result) => Some(result),
            _ => None,
        })
        .unwrap();
    fixture.review.update(result.build_outputs.clone());
    assert!(
        fixture
            .review
            .candidates()
            .iter()
            .any(|candidate| candidate.path == child),
        "missing child: {:?}",
        fixture.review.candidates()
    );
    fixture.review.set_ticked(&fixture.target, true);
    fixture.review.set_ticked(&child, false);
    fixture.result = result;
    let first = fixture.request(CleanupMode::MoveToRecycleBin).unwrap();
    assert_eq!(first.summary().items[0].preserved, std::slice::from_ref(&child));
    let report = fixture.run(first);
    assert_eq!(report.items[0].outcome, CleanupOutcome::Removed);
    assert_eq!(fs::read(child.join("keep")).unwrap(), b"keep");
    assert!(!fixture.target.join("output").exists());
    assert!(!fixture.target.join("app/package.json").exists());
}

#[test]
fn recycling_a_folder_records_links_without_touching_their_targets() {
    let fixture = fixture(false);
    let outside = fixture.machine.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    let link = fixture.target.join("link");
    #[cfg(windows)]
    {
        use declutterer_core::display_path;
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(display_path(&link).as_ref())
            .arg(display_path(&outside).as_ref())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let report = fixture.run(fixture.request(CleanupMode::MoveToRecycleBin).unwrap());
    assert_eq!(report.items[0].outcome, CleanupOutcome::Removed);
    assert_eq!(report.items[0].removed_links, [link]);
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
}
