//! Permanent deletion, seen through the session interface.
//!
//! Every test removes only from a temporary folder it creates. The test machine
//! refuses any removal outside that folder, and the test then fails.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

#[cfg(windows)]
use declutterer_core::display_path;
use declutterer_core::{
    CleanupEvent, CleanupMode, CleanupOutcome, CleanupReport, CleanupSkip, DriveSpace, Environment,
    FirstConfirmation, ProtectedLocations, Review, ScanEvent, ScanPlan, ScanResult, ScanStatus,
    Session, TickState, ToolManagedDisk, ToolManagedDiskKind, VolumeKind,
};
use tempfile::TempDir;

/// What a test can change about its machine, also while a cleanup is pending.
#[derive(Default)]
struct State {
    sync_roots: Vec<PathBuf>,
    sync_unavailable: bool,
    cloud_only: Vec<PathBuf>,
    protected: ProtectedLocations,
    disks: Vec<ToolManagedDisk>,
    /// Entries that refuse to be removed, as a file in use would.
    in_use: Vec<PathBuf>,
    /// Once one of these is removed, the others become cloud-only.
    frees_up_space: Vec<PathBuf>,
    /// Removals attempted outside the sandbox.
    outside: Vec<PathBuf>,
}

#[derive(Clone)]
struct Machine {
    sandbox: PathBuf,
    state: Arc<Mutex<State>>,
}

impl Machine {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

impl Environment for Machine {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }

    fn user_profile(&self) -> Option<PathBuf> {
        Some(PathBuf::from("test-profile"))
    }

    fn sync_roots(&self) -> Option<Vec<PathBuf>> {
        let state = self.state();
        (!state.sync_unavailable).then(|| state.sync_roots.clone())
    }

    fn is_cloud_only(&self, path: &Path, _: Option<u32>) -> bool {
        self.state().cloud_only.iter().any(|entry| entry == path)
    }

    fn protected_locations(&self) -> ProtectedLocations {
        self.state().protected.clone()
    }

    fn tool_managed_disks(&self, _: &Path) -> Vec<ToolManagedDisk> {
        self.state().disks.clone()
    }

    /// Free space grows as the sandbox is emptied.
    fn drive_space(&self, _: &Path) -> Option<DriveSpace> {
        Some(DriveSpace {
            capacity_bytes: 1_000_000,
            free_bytes: 1_000_000 - bytes_under(&self.sandbox),
        })
    }

    fn permits_removal(&self, path: &Path) -> bool {
        // Links on the way to the entry are resolved, so a removal that followed
        // a link out of the sandbox is caught. The entry itself may be a link.
        let inside = !path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
            && path
                .parent()
                .and_then(|parent| fs::canonicalize(parent).ok())
                .is_some_and(|parent| parent.starts_with(&self.sandbox));
        let mut state = self.state();
        if !inside {
            state.outside.push(path.to_path_buf());
            return false;
        }
        if state.frees_up_space.iter().any(|entry| entry == path) {
            let others = std::mem::take(&mut state.frees_up_space);
            state.cloud_only = others.into_iter().filter(|other| other != path).collect();
        }
        !state.in_use.iter().any(|entry| entry == path)
    }
}

/// A temporary folder and a machine that can only remove things inside it.
struct Sandbox {
    machine: Machine,
    /// Declared last, so it outlives the check made when the sandbox is dropped.
    _temp: TempDir,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let outside = std::mem::take(&mut self.machine.state().outside);
        if !std::thread::panicking() {
            assert!(
                outside.is_empty(),
                "removal attempted outside the test's folder: {outside:?}"
            );
        }
    }
}

impl Sandbox {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        Self {
            machine: Machine {
                sandbox: fs::canonicalize(temp.path()).unwrap(),
                state: Arc::default(),
            },
            _temp: temp,
        }
    }

    /// A path in the sandbox, spelled as a scan reports it.
    fn path(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.machine.sandbox.clone(), |path, part| path.join(part))
    }

    fn write(&self, relative: &str, size: usize) -> PathBuf {
        let path = self.path(relative);
        write_file(&path, size);
        path
    }

    /// A Rust project whose `target` starts ticked. Returns that `target`.
    fn rust_project(&self, name: &str) -> PathBuf {
        self.write(&format!("{name}/Cargo.toml"), 1);
        self.write(&format!("{name}/src/main.rs"), 2);
        self.write(&format!("{name}/target/debug/app.exe"), 100);
        self.path(&format!("{name}/target"))
    }

    /// Scans a folder and returns what the window holds when the scan ends.
    fn scan(&self, relative: &str) -> Scanned {
        scan_with(self.machine.clone(), &self.path(relative))
    }
}

struct Scanned<E: Environment = Machine> {
    session: Session<E>,
    plan: ScanPlan,
    result: ScanResult,
    review: Review,
}

fn scan_with<E: Environment>(machine: E, folder: &Path) -> Scanned<E> {
    let session = Session::new(machine);
    let plan = session.prepare_path(folder).unwrap();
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
    Scanned {
        session,
        plan,
        result,
        review,
    }
}

impl<E: Environment> Scanned<E> {
    fn confirmation(&self) -> FirstConfirmation {
        self.session
            .request_cleanup(
                &self.plan,
                &self.result,
                &self.review,
                CleanupMode::PermanentDelete,
            )
            .expect("something should be ticked")
    }

    /// Confirms twice and waits for the report.
    fn delete(&self) -> CleanupReport {
        self.run(self.confirmation())
    }

    /// As `delete`, for a confirmation asked for before the machine changed.
    fn run(&self, first: FirstConfirmation) -> CleanupReport {
        self.session
            .clean_up(first.confirm().confirm())
            .iter()
            .find_map(|event| match event {
                CleanupEvent::Finished(report) => Some(report),
                CleanupEvent::Item(_) => None,
            })
            .expect("the cleanup should report")
    }
}

fn write_file(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7; size]).unwrap();
}

/// Links a folder: a junction on Windows (no special rights needed), else a symlink.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        // `mklink` does not take the `\\?\` form a scan reports.
        let plain = |path: &Path| PathBuf::from(display_path(path).into_owned());
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(plain(link))
            .arg(plain(target))
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// Total size of the files under `folder`, not following links.
fn bytes_under(folder: &Path) -> u64 {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => bytes_under(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |data| data.len()),
            _ => 0,
        })
        .sum()
}

fn outcome<'a>(report: &'a CleanupReport, path: &Path) -> &'a CleanupOutcome {
    &report
        .items
        .iter()
        .find(|item| item.path == path)
        .unwrap_or_else(|| panic!("{path:?} should have an outcome"))
        .outcome
}

#[test]
fn nothing_is_removed_until_both_confirmations_are_given() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let built = sandbox.path("app/target/debug/app.exe");

    let scanned = sandbox.scan("app");
    // Ticked in advance, yet scanning and reviewing remove nothing.
    assert_eq!(scanned.review.tick_state(&target), TickState::Ticked);

    let first = scanned.confirmation();
    assert!(built.exists(), "choosing a mode removes nothing");
    let last = first.confirm();
    assert!(built.exists(), "the first confirmation removes nothing");
    drop(last);
    assert!(built.exists(), "backing out removes nothing");

    let report = scanned.delete();

    assert_eq!(outcome(&report, &target), &CleanupOutcome::Removed);
    assert!(!target.exists());
    assert!(sandbox.path("app/Cargo.toml").exists());
    assert!(sandbox.path("app/src/main.rs").exists());
}

#[test]
fn there_is_nothing_to_confirm_when_nothing_is_ticked() {
    let sandbox = Sandbox::new();
    sandbox.write("loose/target/output", 10);

    let scanned = sandbox.scan("loose");

    assert!(
        scanned
            .session
            .request_cleanup(
                &scanned.plan,
                &scanned.result,
                &scanned.review,
                CleanupMode::PermanentDelete,
            )
            .is_none()
    );
}

#[test]
fn the_confirmations_state_what_is_being_approved() {
    let sandbox = Sandbox::new();
    let local = sandbox.rust_project("work/local");
    let synced = sandbox.rust_project("work/drive/synced");
    sandbox.write("work/unticked/target/output", 10);
    sandbox.machine.state().sync_roots = vec![sandbox.path("work/drive")];
    let mut scanned = sandbox.scan("work");
    scanned.review.set_ticked(&synced, true);
    scanned.result.status = ScanStatus::Partial { cancelled: false };

    let first = scanned.confirmation();

    let summary = first.summary();
    assert_eq!(summary.mode, CleanupMode::PermanentDelete);
    let mut items: Vec<_> = summary
        .items
        .iter()
        .map(|item| item.candidate.path.clone())
        .collect();
    items.sort();
    assert_eq!(items, [synced.clone(), local]);
    assert_eq!(summary.estimate.logical_bytes, 200);
    assert!(summary.partial_results);
    assert_eq!(summary.synced_items, [synced]);
    // The second confirmation is about exactly the same thing.
    assert_eq!(first.confirm().summary().items.len(), 2);
}

#[test]
fn ticked_folders_are_removed_each_is_reported_and_free_space_is_read_again() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("work/rust");
    sandbox.write("work/web/package.json", 1);
    sandbox.write("work/web/node_modules/left-pad/index.js", 50);
    let node_modules = sandbox.path("work/web/node_modules");
    let unticked = sandbox.write("work/notes/bin/keep.txt", 5);
    let scanned = sandbox.scan("work");
    let before = scanned.session.volume_space(&scanned.plan).unwrap();

    let report = scanned.delete();

    assert_eq!(report.items.len(), 2);
    assert_eq!(outcome(&report, &target), &CleanupOutcome::Removed);
    assert_eq!(outcome(&report, &node_modules), &CleanupOutcome::Removed);
    assert!(!target.exists());
    assert!(!node_modules.exists());
    assert!(unticked.exists());
    assert!(sandbox.path("work/web/package.json").exists());
    assert_eq!(report.space.unwrap().free_bytes, before.free_bytes + 150);
}

#[test]
fn links_inside_a_removed_folder_are_removed_and_never_followed() {
    let sandbox = Sandbox::new();
    // Outside the sandbox, so following a link here would also trip the guard.
    let elsewhere = TempDir::new().unwrap();
    let precious = elsewhere.path().join("precious.txt");
    write_file(&precious, 10);
    sandbox.write("app/package.json", 1);
    let source = sandbox.write("app/src/main.js", 3);
    sandbox.write("app/node_modules/dep/index.js", 50);
    let node_modules = sandbox.path("app/node_modules");
    let to_elsewhere = sandbox.path("app/node_modules/elsewhere");
    let to_source = sandbox.path("app/node_modules/dep/source");
    link_folder(elsewhere.path(), &to_elsewhere);
    link_folder(&sandbox.path("app/src"), &to_source);
    let mut links = vec![to_elsewhere, to_source];
    #[cfg(unix)]
    {
        let to_file = sandbox.path("app/node_modules/file-link");
        std::os::unix::fs::symlink(&precious, &to_file).unwrap();
        links.push(to_file);
    }
    let scanned = sandbox.scan("app");

    let report = scanned.delete();

    assert_eq!(outcome(&report, &node_modules), &CleanupOutcome::Removed);
    assert!(!node_modules.exists());
    let mut removed_links = report.items[0].removed_links.clone();
    removed_links.sort();
    links.sort();
    assert_eq!(removed_links, links);
    assert!(precious.exists(), "the link target must survive");
    assert!(source.exists(), "the link target must survive");
}

/// Something that happens to the first of two folders after the confirmation
/// was opened and before it is removed.
struct Change {
    name: &'static str,
    make: fn(&Sandbox),
    skip: fn(&Sandbox) -> CleanupSkip,
    /// A file that must still be there afterwards.
    survivor: Option<&'static str>,
}

const BUILT: &str = "work/a/target/debug/app.exe";

#[test]
fn a_folder_that_no_longer_passes_a_check_is_skipped_and_the_batch_continues() {
    let changes = [
        Change {
            name: "its project file was removed",
            make: |s| fs::remove_file(s.path("work/a/Cargo.toml")).unwrap(),
            skip: |_| CleanupSkip::ProjectFileGone,
            survivor: Some(BUILT),
        },
        Change {
            name: "a database appeared",
            make: |s| {
                s.write("work/a/target/data.sqlite", 1);
            },
            skip: |s| CleanupSkip::NewDatabase(s.path("work/a/target/data.sqlite")),
            survivor: Some(BUILT),
        },
        Change {
            name: "a cloud-only placeholder appeared",
            make: |s| s.machine.state().cloud_only = vec![s.path(BUILT)],
            skip: |s| CleanupSkip::CloudOnly(s.path(BUILT)),
            survivor: Some(BUILT),
        },
        Change {
            name: "it became synced",
            make: |s| s.machine.state().sync_roots = vec![s.path("work/a")],
            skip: |_| CleanupSkip::NowSynced,
            survivor: Some(BUILT),
        },
        Change {
            name: "it became protected",
            make: |s| s.machine.state().protected.roots = vec![s.path("work/a")],
            skip: |_| CleanupSkip::Protected,
            survivor: Some(BUILT),
        },
        Change {
            name: "a tool-managed disk appeared",
            make: |s| {
                s.machine.state().disks = vec![ToolManagedDisk {
                    path: s.path(BUILT),
                    kind: ToolManagedDiskKind::Docker,
                    allocated_bytes: None,
                }]
            },
            skip: |s| CleanupSkip::ToolManagedDisk(s.path(BUILT)),
            survivor: Some(BUILT),
        },
        Change {
            name: "it was removed",
            make: |s| fs::remove_dir_all(s.path("work/a/target")).unwrap(),
            skip: |_| CleanupSkip::Missing,
            survivor: None,
        },
        Change {
            name: "it was replaced by a file",
            make: |s| {
                fs::remove_dir_all(s.path("work/a/target")).unwrap();
                s.write("work/a/target", 1);
            },
            skip: |_| CleanupSkip::NotAFolder,
            survivor: Some("work/a/target"),
        },
        Change {
            name: "it was replaced by a link",
            make: |s| {
                fs::rename(s.path("work/a/target"), s.path("work/moved")).unwrap();
                link_folder(&s.path("work/moved"), &s.path("work/a/target"));
            },
            skip: |_| CleanupSkip::NowALink,
            survivor: Some("work/moved/debug/app.exe"),
        },
        Change {
            name: "a folder above it became a link",
            make: |s| {
                fs::rename(s.path("work/a"), s.path("work/moved")).unwrap();
                link_folder(&s.path("work/moved"), &s.path("work/a"));
            },
            skip: |_| CleanupSkip::Moved,
            survivor: Some("work/moved/target/debug/app.exe"),
        },
    ];
    for change in changes {
        let sandbox = Sandbox::new();
        let changed = sandbox.rust_project("work/a");
        let unchanged = sandbox.rust_project("work/b");
        let scanned = sandbox.scan("work");
        let first = scanned.confirmation();

        (change.make)(&sandbox);
        let report = scanned.run(first);

        let name = change.name;
        let skipped = CleanupOutcome::Skipped((change.skip)(&sandbox));
        assert_eq!(outcome(&report, &changed), &skipped, "{name}");
        if let Some(survivor) = change.survivor {
            assert!(sandbox.path(survivor).is_file(), "{name}");
        }
        assert_eq!(
            outcome(&report, &unchanged),
            &CleanupOutcome::Removed,
            "{name}"
        );
        assert!(!unchanged.exists(), "{name}");
    }
}

#[test]
fn nothing_is_removed_while_sync_status_cannot_be_read() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let scanned = sandbox.scan("app");
    let first = scanned.confirmation();

    sandbox.machine.state().sync_unavailable = true;
    let report = scanned.run(first);

    let skipped = CleanupOutcome::Skipped(CleanupSkip::SyncStatusUnavailable);
    assert_eq!(outcome(&report, &target), &skipped);
    assert!(sandbox.path("app/target/debug/app.exe").exists());
}

#[test]
fn a_folder_outside_the_planned_scan_is_never_removed() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("a");
    sandbox.write("b/file", 1);
    let mut scanned = sandbox.scan("a");
    // As if the ticks from one scan arrived with the plan for another folder.
    scanned.plan = scanned.session.prepare_path(&sandbox.path("b")).unwrap();

    let report = scanned.delete();

    let skipped = CleanupOutcome::Skipped(CleanupSkip::NotACandidate);
    assert_eq!(outcome(&report, &target), &skipped);
    assert!(target.exists());
}

#[test]
fn what_was_already_true_when_the_user_ticked_does_not_block_removal() {
    // No project file, a database and a synced location: ticked by hand anyway.
    let sandbox = Sandbox::new();
    sandbox.write("work/drive/bin/app.db", 1);
    let bin = sandbox.path("work/drive/bin");
    sandbox.machine.state().sync_roots = vec![sandbox.path("work/drive")];
    let mut scanned = sandbox.scan("work");
    assert_eq!(scanned.review.tick_state(&bin), TickState::Unticked);
    scanned.review.set_ticked(&bin, true);

    let report = scanned.delete();

    assert_eq!(outcome(&report, &bin), &CleanupOutcome::Removed);
    assert!(!bin.exists());
}

#[test]
fn a_partly_removed_folder_lists_what_is_left_and_the_batch_continues() {
    let sandbox = Sandbox::new();
    let first_target = sandbox.rust_project("work/a");
    let second_target = sandbox.rust_project("work/b");
    let locked = sandbox.write("work/a/target/deps/locked.dll", 500);
    sandbox.machine.state().in_use = vec![locked.clone()];

    let report = sandbox.scan("work").delete();

    match outcome(&report, &first_target) {
        CleanupOutcome::PartlyRemoved(remaining) => {
            let paths: Vec<_> = remaining.iter().map(|left| &left.path).collect();
            assert_eq!(paths, [&locked]);
        }
        other => panic!("expected a partly removed folder, got {other:?}"),
    }
    assert!(locked.exists());
    assert!(!sandbox.path("work/a/target/debug").exists());
    assert_eq!(
        outcome(&report, &second_target),
        &CleanupOutcome::Removed,
        "a failure does not stop the batch"
    );
}

#[test]
fn a_folder_nothing_could_be_removed_from_is_reported_as_failed() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let only = sandbox.path("app/target/debug/app.exe");
    sandbox.machine.state().in_use = vec![only.clone()];

    let report = sandbox.scan("app").delete();

    assert!(matches!(
        outcome(&report, &target),
        CleanupOutcome::Failed(remaining) if remaining.len() == 1 && remaining[0].path == only
    ));
    assert!(only.exists());
}

#[test]
fn a_file_that_becomes_cloud_only_during_removal_is_left() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let pair = vec![
        sandbox.write("app/target/one", 1),
        sandbox.write("app/target/two", 1),
    ];
    sandbox.machine.state().frees_up_space = pair.clone();

    let report = sandbox.scan("app").delete();

    let left: Vec<_> = pair.iter().filter(|path| path.exists()).collect();
    assert_eq!(left.len(), 1, "only the placeholder is left");
    assert!(matches!(
        outcome(&report, &target),
        CleanupOutcome::PartlyRemoved(remaining) if remaining[0].path == *left[0]
    ));
}

/// A `target` with no project file, holding a Node project's `node_modules`.
fn nested(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    sandbox.write("work/target/loose.bin", 100);
    sandbox.write("work/target/app/package.json", 1);
    sandbox.write("work/target/app/node_modules/dep.js", 5);
    (
        sandbox.path("work/target"),
        sandbox.path("work/target/app/node_modules"),
    )
}

#[test]
fn a_folder_the_user_unticked_survives_the_removal_of_its_parent() {
    let sandbox = Sandbox::new();
    let (parent, child) = nested(&sandbox);
    let mut scanned = sandbox.scan("work");
    scanned.review.set_ticked(&parent, true);
    scanned.review.set_ticked(&child, false);
    let first = scanned.confirmation();
    assert_eq!(
        first.summary().items[0].preserved,
        std::slice::from_ref(&child)
    );

    let report = scanned.run(first);

    assert_eq!(report.items.len(), 1);
    assert_eq!(outcome(&report, &parent), &CleanupOutcome::Removed);
    assert_eq!(report.items[0].preserved, std::slice::from_ref(&child));
    assert!(child.join("dep.js").exists());
    assert!(!sandbox.path("work/target/loose.bin").exists());
    assert!(!sandbox.path("work/target/app/package.json").exists());
}

#[test]
fn a_kept_folder_that_has_moved_stops_its_parent_being_removed() {
    let sandbox = Sandbox::new();
    let (parent, child) = nested(&sandbox);
    let mut scanned = sandbox.scan("work");
    scanned.review.set_ticked(&parent, true);
    scanned.review.set_ticked(&child, false);
    let first = scanned.confirmation();

    fs::rename(&child, sandbox.path("work/target/app/renamed")).unwrap();
    let report = scanned.run(first);

    let skipped = CleanupOutcome::Skipped(CleanupSkip::PreservedFolderChanged(child));
    assert_eq!(outcome(&report, &parent), &skipped);
    assert!(sandbox.path("work/target/app/renamed/dep.js").exists());
    assert!(sandbox.path("work/target/loose.bin").exists());
}

#[test]
fn read_only_files_are_removed_and_a_hard_linked_file_keeps_its_other_name() {
    let sandbox = Sandbox::new();
    sandbox.write("app/package.json", 1);
    let read_only = sandbox.write("app/node_modules/dep/index.js", 5);
    let mut permissions = fs::metadata(&read_only).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&read_only, permissions).unwrap();
    // pnpm stores a package once and hard-links it into each project.
    let stored = sandbox.write("store/package.js", 7);
    fs::hard_link(&stored, sandbox.path("app/node_modules/dep/package.js")).unwrap();
    let node_modules = sandbox.path("app/node_modules");

    let report = sandbox.scan("app").delete();

    assert_eq!(outcome(&report, &node_modules), &CleanupOutcome::Removed);
    assert!(!node_modules.exists());
    assert_eq!(fs::read(&stored).unwrap().len(), 7);
}

#[test]
fn the_harness_refuses_any_removal_outside_its_folder() {
    let sandbox = Sandbox::new();
    let elsewhere = TempDir::new().unwrap();
    write_file(&elsewhere.path().join("Cargo.toml"), 1);
    let built = elsewhere.path().join("target/app.exe");
    write_file(&built, 5);

    // The sandbox's machine is pointed at a folder that is not its own.
    let report = scan_with(sandbox.machine.clone(), elsewhere.path()).delete();

    assert!(matches!(report.items[0].outcome, CleanupOutcome::Failed(_)));
    assert!(built.exists());
    // Taken here so that dropping the sandbox does not fail this test.
    let outside = std::mem::take(&mut sandbox.machine.state().outside);
    assert_eq!(outside.len(), 1);
}

/// A machine that says nothing about removal.
struct NotOptedIn;

impl Environment for NotOptedIn {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }
}

#[test]
fn a_machine_that_has_not_opted_in_removes_nothing() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let mut scanned = scan_with(NotOptedIn, &sandbox.path("app"));
    scanned.review.set_ticked(&target, true);

    let report = scanned.delete();

    assert!(matches!(report.items[0].outcome, CleanupOutcome::Failed(_)));
    assert!(sandbox.path("app/target/debug/app.exe").exists());
}

/// Holds an entry open the way a program that shares nothing would.
#[cfg(windows)]
fn hold_open(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .unwrap()
}

#[cfg(windows)]
#[test]
fn a_folder_windows_will_not_list_is_skipped() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let scanned = sandbox.scan("app");
    let first = scanned.confirmation();

    let held = hold_open(&sandbox.path("app/target/debug"));
    let report = scanned.run(first);
    drop(held);

    assert!(matches!(
        outcome(&report, &target),
        CleanupOutcome::Skipped(CleanupSkip::NotFullyRead(_))
    ));
    assert!(sandbox.path("app/target/debug/app.exe").exists());
}

#[cfg(windows)]
#[test]
fn a_file_in_use_leaves_the_folder_partly_removed() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let in_use = sandbox.write("app/target/in-use.dll", 5);
    let scanned = sandbox.scan("app");
    let first = scanned.confirmation();

    let held = hold_open(&in_use);
    let report = scanned.run(first);
    drop(held);

    assert!(matches!(
        outcome(&report, &target),
        CleanupOutcome::PartlyRemoved(remaining) if remaining[0].path == in_use
    ));
    assert!(in_use.exists());
}

#[cfg(windows)]
#[test]
fn read_only_folders_are_removed() {
    let sandbox = Sandbox::new();
    let target = sandbox.rust_project("app");
    let folder = sandbox.path("app/target/debug");
    let mut permissions = fs::metadata(&folder).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&folder, permissions).unwrap();

    let report = sandbox.scan("app").delete();

    assert_eq!(outcome(&report, &target), &CleanupOutcome::Removed);
}
