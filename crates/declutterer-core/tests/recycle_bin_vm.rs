//! Real Windows Recycle Bin checks. The Sandbox runner supplies the guest guard.
//! Ordinary test runs must never touch the machine's Recycle Bin.
#![cfg(windows)]

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use declutterer_core::{
    CleanupEvent, CleanupMode, CleanupOutcome, Environment, RecycleBinStatus, Review, ScanEvent,
    Session, SystemEnvironment, TickState, VolumeKind,
};
use tempfile::TempDir;

fn require_sandbox() {
    assert_eq!(
        env::var("USERNAME").as_deref(),
        Ok("WDAGUtilityAccount"),
        "Real-bin tests require Windows Sandbox"
    );
    let output = Command::new(
        Path::new(&env::var_os("SystemRoot").expect("SystemRoot")).join("System32/reg.exe"),
    )
    .args([
        "query",
        r"HKLM\HARDWARE\DESCRIPTION\System\BIOS",
        "/v",
        "SystemProductName",
    ])
    .output()
    .expect("Read guest system information");
    assert!(
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).contains("Virtual Machine"),
        "Real-bin tests require a virtual machine"
    );
    let token = env::var("DECLUTTERER_SANDBOX_TOKEN").expect("Start tests with the Sandbox runner");
    assert!(!token.is_empty());
    let marker = env::temp_dir().join("declutterer-sandbox-token.txt");
    assert_eq!(
        fs::read_to_string(marker).unwrap(),
        token,
        "Guest token mismatch"
    );
}

fn fixture() -> TempDir {
    require_sandbox();
    let fixture = TempDir::new().unwrap();
    assert!(matches!(
        SystemEnvironment.recycle_bin_status(fixture.path()),
        RecycleBinStatus::Available
    ));
    fixture
}

/// Use the real bin adapter while restricting session removal to this fixture.
struct GuestEnvironment {
    root: PathBuf,
}

impl Environment for GuestEnvironment {
    fn volume_kind(&self, path: &Path) -> VolumeKind {
        SystemEnvironment.volume_kind(path)
    }

    fn recycle_bin_status(&self, path: &Path) -> RecycleBinStatus {
        SystemEnvironment.recycle_bin_status(path)
    }

    fn permits_removal(&self, path: &Path) -> bool {
        fs::canonicalize(path).is_ok_and(|path| path.starts_with(&self.root) && path != self.root)
    }

    fn move_to_recycle_bin(&self, path: &Path) -> io::Result<()> {
        if !self.permits_removal(path) {
            return Err(io::Error::other("Path is outside the guest fixture"));
        }
        SystemEnvironment.move_to_recycle_bin(path)
    }
}

fn session_for(root: &Path) -> Session<GuestEnvironment> {
    Session::new(GuestEnvironment {
        root: fs::canonicalize(root).unwrap(),
    })
}

/// Exercise the same confirmation and cleanup path used by the app.
fn cleanup_target(project: &Path) -> CleanupOutcome {
    let project = fs::canonicalize(project).unwrap();
    let target = project.join("target");
    let session = session_for(&project);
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
    assert_eq!(review.tick_state(&target), TickState::Ticked);
    let first = session
        .request_cleanup(&plan, &result, &review, CleanupMode::MoveToRecycleBin)
        .expect("Recycle mode should be available");
    session
        .clean_up(first.confirm_recycle().unwrap())
        .iter()
        .find_map(|event| match event {
            CleanupEvent::Finished(report) => Some(report.items[0].outcome.clone()),
            _ => None,
        })
        .unwrap()
}

#[test]
#[ignore = "Requires Windows Sandbox with a 1 MB Recycle Bin limit"]
fn oversized_item_is_reported_failed_and_preserved() {
    let fixture = fixture();
    fs::write(fixture.path().join("Cargo.toml"), b"").unwrap();
    let target = fs::canonicalize(fixture.path()).unwrap().join("target");
    fs::create_dir(&target).unwrap();
    let file = target.join("large.bin");
    let bytes = vec![0x5a; 16 * 1024 * 1024];
    fs::write(&file, &bytes).unwrap();
    let outcome = cleanup_target(fixture.path());
    let CleanupOutcome::Failed(ref leftovers) = outcome else {
        panic!("Expected an oversized-item failure, got {outcome:?}");
    };
    assert!(
        leftovers
            .iter()
            .any(|item| item.reason.to_lowercase().contains("too large")),
        "Failure did not identify the size limit: {outcome:?}"
    );
    assert!(fs::read(file).unwrap() == bytes, "Fixture contents changed");
}

#[test]
#[ignore = "Requires Windows Sandbox and the real Recycle Bin"]
fn normal_item_can_be_restored_from_the_bin() {
    let fixture = fixture();
    let file = fixture.path().join("restore-me.txt");
    fs::write(&file, b"restore fixture").unwrap();
    SystemEnvironment.move_to_recycle_bin(&file).unwrap();
    assert!(!file.exists());
    let parent = fs::canonicalize(fixture.path()).unwrap();
    let mut matches: Vec<_> = trash::os_limited::list()
        .unwrap()
        .into_iter()
        .filter(|item| {
            item.name == "restore-me.txt"
                && fs::canonicalize(&item.original_parent).is_ok_and(|path| path == parent)
        })
        .collect();
    assert_eq!(matches.len(), 1, "Only restore the exact fixture");
    trash::os_limited::restore_all(matches.drain(..)).unwrap();
    assert_eq!(fs::read(file).unwrap(), b"restore fixture");
}

#[test]
#[ignore = "Requires Windows Sandbox with recycling disabled for the guest drive"]
fn disabled_bin_disables_mode_and_preserves_the_item() {
    require_sandbox();
    let fixture = TempDir::new().unwrap();
    fs::write(fixture.path().join("Cargo.toml"), b"").unwrap();
    let target = fs::canonicalize(fixture.path()).unwrap().join("target");
    fs::create_dir(&target).unwrap();
    let file = target.join("keep.txt");
    fs::write(&file, b"keep fixture").unwrap();
    let session = session_for(fixture.path());
    let plan = session.prepare_path(fixture.path()).unwrap();
    assert!(matches!(
        session.recycle_bin_status(&plan),
        RecycleBinStatus::Unavailable(reason) if reason == "The Recycle Bin is disabled on this drive"
    ));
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
    assert_eq!(review.tick_state(&target), TickState::Ticked);
    assert!(
        session
            .request_cleanup(&plan, &result, &review, CleanupMode::MoveToRecycleBin)
            .is_none()
    );
    assert!(SystemEnvironment.move_to_recycle_bin(&target).is_err());
    assert_eq!(fs::read(file).unwrap(), b"keep fixture");
}
