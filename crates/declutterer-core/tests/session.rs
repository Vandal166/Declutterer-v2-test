//! Behaviour seen through the session interface, on fixture trees in temporary
//! folders that each test creates. Nothing outside them is read or changed.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use declutterer_core::{
    BuildOutputClass, BuildOutputEvidence, DriveSpace, Environment, ProtectedLocations,
    RecoveryEstimate, Refusal, Review, ScanControl, ScanEvent, ScanStatus, Session,
    SystemEnvironment, TickState, Totals, VolumeKind,
};
use tempfile::TempDir;

/// A machine where folders named `mapped-drive`, `usb-drive` and `cd-drive`
/// stand for those kinds of volume, and everything else is on a fixed drive.
struct FakeEnvironment;

impl Environment for FakeEnvironment {
    fn volume_kind(&self, path: &Path) -> VolumeKind {
        let inside = |name| path.iter().any(|part| part == name);
        if inside("mapped-drive") {
            VolumeKind::Network
        } else if inside("usb-drive") {
            VolumeKind::Removable
        } else if inside("cd-drive") {
            VolumeKind::Other
        } else {
            VolumeKind::Fixed
        }
    }

    fn user_profile(&self) -> Option<PathBuf> {
        Some(PathBuf::from("test-profile"))
    }
}

struct DrivesEnvironment {
    roots: Vec<PathBuf>,
}

#[derive(Clone, Default)]
struct ProtectedEnvironment {
    locations: ProtectedLocations,
    profile: Option<PathBuf>,
}

impl Environment for ProtectedEnvironment {
    fn volume_kind(&self, path: &Path) -> VolumeKind {
        FakeEnvironment.volume_kind(path)
    }

    fn protected_locations(&self) -> ProtectedLocations {
        self.locations.clone()
    }

    fn user_profile(&self) -> Option<PathBuf> {
        self.profile
            .clone()
            .or_else(|| FakeEnvironment.user_profile())
    }
}

impl Environment for DrivesEnvironment {
    fn volume_kind(&self, path: &Path) -> VolumeKind {
        match path.file_name().and_then(|name| name.to_str()) {
            Some("removable-drive") => VolumeKind::Removable,
            Some("mapped-drive") => VolumeKind::Network,
            Some("optical-drive") => VolumeKind::Other,
            _ => VolumeKind::Fixed,
        }
    }

    fn drive_roots(&self) -> Vec<PathBuf> {
        self.roots.clone()
    }

    fn drive_space(&self, root: &Path) -> Option<DriveSpace> {
        match root.file_name().and_then(|name| name.to_str()) {
            Some("fixed-drive") => Some(DriveSpace {
                capacity_bytes: 10_000,
                free_bytes: 4_000,
            }),
            Some("removable-drive") => Some(DriveSpace {
                capacity_bytes: 2_000,
                free_bytes: 900,
            }),
            _ => None,
        }
    }
}

fn write_file(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![0; size]).unwrap();
}

/// Sets the Windows hidden attribute. Elsewhere the leading dot in the name hides it.
fn hide(path: &Path) {
    if cfg!(windows) {
        let status = Command::new("attrib").arg("+H").arg(path).status().unwrap();
        assert!(status.success());
    }
}

/// Links a folder: a junction on Windows (no special rights needed), else a symlink.
fn link_folder(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        // `mklink` reads a `/` inside a path as the start of a switch.
        let backslashed = |path: &Path| path.components().collect::<std::path::PathBuf>();
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(backslashed(link))
            .arg(backslashed(target))
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// Prepares and starts a scan of `folder`, and waits for every event.
fn scan(folder: &Path) -> Vec<ScanEvent> {
    scan_with_environment(folder, FakeEnvironment)
}

fn scan_with_environment(folder: &Path, environment: impl Environment) -> Vec<ScanEvent> {
    let session = Session::new(environment);
    let plan = session.prepare(folder.to_str().unwrap()).unwrap();
    session.start(&plan).iter().collect()
}

fn final_totals(events: &[ScanEvent]) -> Totals {
    match events.last() {
        Some(ScanEvent::Finished(result)) => result.progress.totals,
        other => panic!("the last event should be Finished, not {other:?}"),
    }
}

fn final_result(events: &[ScanEvent]) -> &declutterer_core::ScanResult {
    match events.last() {
        Some(ScanEvent::Finished(result)) => result,
        other => panic!("the last event should be Finished, not {other:?}"),
    }
}

#[test]
fn a_scan_counts_files_folders_and_total_size() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("a.bin"), 5);
    write_file(&fixture.path().join("sub/b.bin"), 7);
    write_file(&fixture.path().join("sub/deeper/c.bin"), 11);
    fs::create_dir(fixture.path().join("empty")).unwrap();

    let totals = final_totals(&scan(fixture.path()));

    assert_eq!(totals.files, 3);
    assert_eq!(totals.unique_files, 3);
    assert_eq!(totals.folders, 3);
    assert_eq!(totals.logical_bytes, 23);
    assert!(!totals.approximate_size);
}

#[test]
fn totals_are_reported_while_the_scan_is_still_running() {
    let fixture = TempDir::new().unwrap();
    for name in ["a.bin", "b.bin", "c.bin"] {
        write_file(&fixture.path().join(name), 10);
    }

    let events = scan(fixture.path());

    assert!(
        matches!(events.first(), Some(ScanEvent::Progress(first)) if first.totals.files < 3),
        "a partial count should arrive first: {events:?}"
    );
    let counts: Vec<u64> = events
        .iter()
        .filter_map(|event| match event {
            ScanEvent::Progress(progress) => Some(progress.totals.files),
            ScanEvent::Finished(result) => Some(result.progress.totals.files),
            ScanEvent::BuildOutputs(_) => None,
        })
        .collect();
    assert!(counts.is_sorted(), "counts should only grow: {counts:?}");
    assert_eq!(counts.last(), Some(&3));
}

#[test]
fn a_cancelled_scan_returns_its_partial_result() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("a.bin"), 4);
    let session = Session::new(FakeEnvironment);
    let plan = session.prepare(fixture.path().to_str().unwrap()).unwrap();
    let control = ScanControl::new();
    control.cancel();

    let events: Vec<ScanEvent> = session.start_with_control(&plan, control).iter().collect();

    match events.last() {
        Some(ScanEvent::Finished(result)) => {
            assert_eq!(result.status, ScanStatus::Partial { cancelled: true });
            assert!(result.progress.visited >= result.progress.processed);
        }
        other => panic!("the cancelled scan should finish with a partial result: {other:?}"),
    }
}

#[test]
fn hidden_files_and_folders_are_counted() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join(".hidden.bin"), 3);
    write_file(&fixture.path().join(".hidden-folder/inside.bin"), 4);
    hide(&fixture.path().join(".hidden.bin"));
    hide(&fixture.path().join(".hidden-folder"));

    let totals = final_totals(&scan(fixture.path()));

    assert_eq!(totals.files, 2);
    assert_eq!(totals.unique_files, 2);
    assert_eq!(totals.folders, 1);
    assert_eq!(totals.logical_bytes, 7);
}

#[test]
fn links_inside_the_folder_are_not_followed() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("root");
    let outside = fixture.path().join("outside");
    write_file(&root.join("kept.bin"), 2);
    write_file(&outside.join("big.bin"), 1000);
    link_folder(&outside, &root.join("folder-link"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("big.bin"), root.join("file-link")).unwrap();

    let events = scan(&root);
    let result = final_result(&events);
    assert_eq!(result.progress.totals.files, 1);
    assert_eq!(result.progress.totals.folders, 0);
    assert_eq!(result.progress.totals.logical_bytes, 2);
    let expected_link = fs::canonicalize(&root).unwrap().join("folder-link");
    assert!(result.skipped_paths.iter().any(|skipped| {
        skipped.path == expected_link && skipped.reason == declutterer_core::SkipReason::Link
    }));
    assert_eq!(result.status, ScanStatus::Complete);
}

#[test]
fn selecting_a_link_as_the_scan_root_scans_its_target() {
    let fixture = TempDir::new().unwrap();
    let target = fixture.path().join("target");
    write_file(&target.join("inside.bin"), 19);
    let selected_link = fixture.path().join("selected-link");
    link_folder(&target, &selected_link);

    let events = scan(&selected_link);
    let result = final_result(&events);

    assert_eq!(result.progress.totals.files, 1);
    assert_eq!(result.progress.totals.logical_bytes, 19);
    assert_eq!(result.status, ScanStatus::Complete);
}

#[test]
fn hard_link_names_count_as_one_stored_file() {
    let one_name = TempDir::new().unwrap();
    let first = one_name.path().join("first.bin");
    write_file(&first, 8_193);
    let single_totals = final_totals(&scan(one_name.path()));

    let two_names = TempDir::new().unwrap();
    let first = two_names.path().join("first.bin");
    let alias = two_names.path().join("alias.bin");
    write_file(&first, 8_193);
    fs::hard_link(&first, &alias).unwrap();
    let alias_totals = final_totals(&scan(two_names.path()));

    assert_eq!(alias_totals.files, 2);
    assert_eq!(alias_totals.unique_files, 1);
    assert_eq!(alias_totals.hard_link_aliases, 1);
    assert_eq!(alias_totals.bytes, single_totals.bytes);
    assert_eq!(alias_totals.logical_bytes, single_totals.logical_bytes);
}

#[cfg(windows)]
#[test]
fn sparse_file_reports_allocated_size_and_logical_size() {
    use std::{fs::OpenOptions, os::windows::io::AsRawHandle};
    use windows::{
        Win32::Foundation::HANDLE,
        Win32::System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_SPARSE},
    };

    let fixture = TempDir::new().unwrap();
    let path = fixture.path().join("sparse.bin");
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap();
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle() as *mut std::ffi::c_void),
            FSCTL_SET_SPARSE,
            None,
            0,
            None,
            0,
            None,
            None,
        )
        .unwrap();
    }
    file.set_len(16 * 1024 * 1024).unwrap();

    let totals = final_totals(&scan(fixture.path()));

    assert_eq!(totals.logical_bytes, 16 * 1024 * 1024);
    assert!(totals.bytes < totals.logical_bytes);
    assert!(totals.logical_size_differs);
    assert!(!totals.approximate_size);
}

#[test]
fn network_and_device_paths_are_refused() {
    let session = Session::new(FakeEnvironment);
    for typed in [
        r"\\server\share",
        r"\\server\share\folder",
        "//server/share",
        r"\\?\UNC\server\share",
        r"\\.\PhysicalDrive0",
    ] {
        assert_eq!(
            session.prepare(typed).unwrap_err(),
            Refusal::Network,
            "{typed}"
        );
    }
}

#[test]
fn a_mapped_drive_is_refused_without_being_opened() {
    let fixture = TempDir::new().unwrap();
    // Deliberately not created: any other refusal would mean it had been opened.
    let mapped = fixture.path().join("mapped-drive");
    let session = Session::new(FakeEnvironment);

    let refusal = session.prepare(mapped.to_str().unwrap()).unwrap_err();

    assert_eq!(refusal, Refusal::Network);
}

#[test]
fn a_link_that_leads_to_a_mapped_drive_is_refused() {
    let fixture = TempDir::new().unwrap();
    let target = fixture.path().join("mapped-drive/folder");
    fs::create_dir_all(&target).unwrap();
    let shortcut = fixture.path().join("shortcut");
    link_folder(&target, &shortcut);
    let session = Session::new(FakeEnvironment);

    let refusal = session.prepare(shortcut.to_str().unwrap()).unwrap_err();

    assert_eq!(refusal, Refusal::Network);
}

#[test]
fn only_fixed_and_removable_drives_can_be_scanned() {
    let fixture = TempDir::new().unwrap();
    let usb = fixture.path().join("usb-drive");
    let disc = fixture.path().join("cd-drive");
    fs::create_dir(&usb).unwrap();
    fs::create_dir(&disc).unwrap();
    let session = Session::new(FakeEnvironment);

    assert!(session.prepare(usb.to_str().unwrap()).is_ok());
    let refusal = session.prepare(disc.to_str().unwrap()).unwrap_err();
    assert_eq!(refusal, Refusal::NotFixedOrRemovable);
}

#[test]
fn only_an_existing_folder_given_as_a_full_path_is_accepted() {
    let fixture = TempDir::new().unwrap();
    let file = fixture.path().join("file.txt");
    write_file(&file, 1);
    let missing = fixture.path().join("missing");
    let session = Session::new(FakeEnvironment);
    let refusal = |typed: &str| session.prepare(typed).unwrap_err();

    assert_eq!(refusal("   "), Refusal::Empty);
    // Would otherwise be looked up beside wherever the app happens to run.
    assert_eq!(refusal("src"), Refusal::NotAFullPath);
    assert_eq!(refusal(missing.to_str().unwrap()), Refusal::NotFound);
    assert_eq!(refusal(file.to_str().unwrap()), Refusal::NotAFolder);
}

#[test]
fn a_path_pasted_in_quotes_is_accepted() {
    let fixture = TempDir::new().unwrap();
    let pasted = format!("  \"{}\" ", fixture.path().display());
    let session = Session::new(FakeEnvironment);

    let plan = session.prepare(&pasted).unwrap();

    let shown = plan.folder();
    assert!(!shown.to_string_lossy().starts_with(r"\\?\"), "{shown:?}");
    assert_eq!(
        fs::canonicalize(shown).unwrap(),
        fs::canonicalize(fixture.path()).unwrap()
    );
}

#[test]
fn nothing_is_scanned_until_the_scan_is_started() {
    let fixture = TempDir::new().unwrap();
    let session = Session::new(FakeEnvironment);
    let plan = session.prepare(fixture.path().to_str().unwrap()).unwrap();

    write_file(&fixture.path().join("added-after-preparing.bin"), 4);
    let events: Vec<ScanEvent> = session.start(&plan).iter().collect();

    assert_eq!(final_totals(&events).files, 1);
}

#[test]
fn the_real_machine_accepts_a_local_folder() {
    let fixture = TempDir::new().unwrap();
    let session = Session::new(SystemEnvironment);

    assert!(session.prepare(fixture.path().to_str().unwrap()).is_ok());
    // On Windows this is the `\\?\C:\...` form, which is local, not a network path.
    let resolved = fs::canonicalize(fixture.path()).unwrap();
    assert!(session.prepare(resolved.to_str().unwrap()).is_ok());
}

#[test]
fn browsing_a_fixture_folder_lists_only_its_child_folders() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("alpha")).unwrap();
    fs::create_dir(fixture.path().join("beta")).unwrap();
    write_file(&fixture.path().join("file.txt"), 1);
    let session = Session::new(FakeEnvironment);

    let listing = session.browse_path(fixture.path()).unwrap();

    let names: Vec<_> = listing
        .folders
        .iter()
        .map(|folder| folder.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["alpha", "beta"]);
}

#[test]
fn browsing_a_network_path_is_refused() {
    let session = Session::new(FakeEnvironment);

    let refusal = session.browse(r"\\server\share").unwrap_err();

    assert_eq!(refusal, Refusal::Network);
}

#[test]
fn drive_overview_lists_fixed_and_removable_capacity_and_free_space_only() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    let fixed = root.join("fixed-drive");
    let removable = root.join("removable-drive");
    let mapped = root.join("mapped-drive");
    let optical = root.join("optical-drive");
    let session = Session::new(DrivesEnvironment {
        roots: vec![optical, mapped, removable.clone(), fixed.clone()],
    });

    let drives = session.drives();

    assert_eq!(drives.len(), 2);
    assert_eq!(drives[0].root, fixed);
    assert_eq!(drives[0].kind, VolumeKind::Fixed);
    assert_eq!(
        drives[0].space,
        Some(DriveSpace {
            capacity_bytes: 10_000,
            free_bytes: 4_000,
        })
    );
    assert_eq!(drives[1].root, removable);
    assert_eq!(drives[1].kind, VolumeKind::Removable);
    assert_eq!(
        drives[1].space,
        Some(DriveSpace {
            capacity_bytes: 2_000,
            free_bytes: 900,
        })
    );
}
#[test]
fn build_outputs_cover_each_name_and_report_matching_project_evidence() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    let cases = [
        ("target", BuildOutputClass::Target, "Cargo.toml", 8_192),
        ("bin", BuildOutputClass::Bin, "App.csproj", 12_288),
        ("obj", BuildOutputClass::Obj, "App.csproj", 16_384),
        (
            "node_modules",
            BuildOutputClass::NodeModules,
            "package.json",
            20_480,
        ),
        (
            ".venv",
            BuildOutputClass::VirtualEnv,
            "requirements.txt",
            24_576,
        ),
    ];

    for (name, _, _, size) in cases {
        write_file(&root.join(name).join("contents.bin"), size);
    }
    for marker in [
        "Cargo.toml",
        "App.csproj",
        "package.json",
        "requirements.txt",
    ] {
        write_file(&root.join(marker), 1);
    }

    let events = scan(root);
    let result = final_result(&events);
    assert_eq!(result.build_outputs.len(), cases.len());
    assert!(
        result
            .build_outputs
            .windows(2)
            .all(|pair| pair[0].estimated_recoverable_bytes >= pair[1].estimated_recoverable_bytes)
    );

    for (name, class, marker, _) in cases {
        let candidate = result
            .build_outputs
            .iter()
            .find(|candidate| candidate.path.file_name().unwrap() == name)
            .unwrap_or_else(|| panic!("missing build output {name}"));
        assert_eq!(candidate.class, class);
        assert_eq!(
            candidate.evidence,
            BuildOutputEvidence::ProjectFile(fs::canonicalize(root.join(marker)).unwrap())
        );
        assert!(candidate.estimated_recoverable_bytes > 0);
    }
}

#[test]
fn build_outputs_without_project_files_are_reported_as_name_only() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    let names = ["target", "bin", "obj", "node_modules", ".venv"];
    for (index, name) in names.iter().enumerate() {
        write_file(&root.join(name).join("contents.bin"), 4_096 * (index + 1));
    }

    let events = scan(root);
    let result = final_result(&events);

    assert_eq!(result.build_outputs.len(), names.len());
    for name in names {
        let candidate = result
            .build_outputs
            .iter()
            .find(|candidate| candidate.path.file_name().unwrap() == name)
            .unwrap_or_else(|| panic!("missing build output {name}"));
        assert_eq!(candidate.evidence, BuildOutputEvidence::NameOnly);
    }
}

#[test]
fn project_aware_build_outputs_stop_nested_search_but_name_only_matches_do_not() {
    let project_root = TempDir::new().unwrap();
    write_file(&project_root.path().join("Cargo.toml"), 1);
    write_file(&project_root.path().join("target/deep/package.json"), 1);
    write_file(
        &project_root
            .path()
            .join("target/deep/node_modules/content.bin"),
        12_000,
    );
    write_file(&project_root.path().join("target/deep/App.csproj"), 1);
    write_file(
        &project_root.path().join("target/deep/bin/content.bin"),
        8_000,
    );

    let project_events = scan(project_root.path());
    let project_candidates = &final_result(&project_events).build_outputs;
    assert_eq!(project_candidates.len(), 1);
    assert_eq!(project_candidates[0].class, BuildOutputClass::Target);
    assert!(matches!(
        project_candidates[0].evidence,
        BuildOutputEvidence::ProjectFile(_)
    ));

    let name_only_root = TempDir::new().unwrap();
    write_file(
        &name_only_root.path().join("target/project/package.json"),
        1,
    );
    write_file(
        &name_only_root
            .path()
            .join("target/project/node_modules/content.bin"),
        16_000,
    );

    let name_only_events = scan(name_only_root.path());
    let nested_candidates = &final_result(&name_only_events).build_outputs;
    let outer = nested_candidates
        .iter()
        .find(|candidate| candidate.class == BuildOutputClass::Target)
        .unwrap();
    let inner = nested_candidates
        .iter()
        .find(|candidate| candidate.class == BuildOutputClass::NodeModules)
        .unwrap();
    assert_eq!(outer.evidence, BuildOutputEvidence::NameOnly);
    assert_eq!(inner.parent.as_deref(), Some(outer.path.as_path()));
    assert_eq!(
        inner.evidence,
        BuildOutputEvidence::ProjectFile(
            fs::canonicalize(name_only_root.path().join("target/project/package.json")).unwrap()
        )
    );
}

#[test]
fn a_scan_root_named_as_build_output_is_reported() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("target");
    write_file(&fixture.path().join("Cargo.toml"), 1);
    write_file(&root.join("contents.bin"), 12_000);

    let events = scan(&root);
    let candidates = &final_result(&events).build_outputs;

    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].path, fs::canonicalize(&root).unwrap());
    assert_eq!(candidates[0].class, BuildOutputClass::Target);
    assert_eq!(
        candidates[0].evidence,
        BuildOutputEvidence::ProjectFile(
            fs::canonicalize(fixture.path().join("Cargo.toml")).unwrap()
        )
    );
}

#[test]
fn protected_build_outputs_are_suppressed_except_for_an_exact_root_opt_in() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    let installed_root = root.join("installed-apps");
    let installed_project = installed_root.join("Editor");
    write_file(&installed_project.join("package.json"), 1);
    write_file(&installed_project.join("node_modules/content.bin"), 8_192);

    let program_data_root = root.join("ProgramData");
    let program_data_project = program_data_root.join("SharedApp");
    write_file(&program_data_project.join("Cargo.toml"), 1);
    write_file(&program_data_project.join("target/content.bin"), 10_240);

    let locked_root = program_data_root.join("Package Cache");
    let locked_project = locked_root.join("Setup");
    write_file(&locked_project.join("package.json"), 1);
    write_file(&locked_project.join("node_modules/content.bin"), 12_288);

    let environment = ProtectedEnvironment {
        locations: ProtectedLocations {
            roots: vec![
                fs::canonicalize(&installed_root).unwrap(),
                fs::canonicalize(&program_data_root).unwrap(),
            ],
            locked_roots: vec![fs::canonicalize(&locked_root).unwrap()],
        },
        ..Default::default()
    };

    let broad_events = scan_with_environment(root, environment.clone());
    let broad_scan = final_result(&broad_events);
    assert!(
        broad_scan.build_outputs.is_empty(),
        "protected and locked build outputs should not surface in a broad scan"
    );

    let opted_in_events = scan_with_environment(&installed_root, environment.clone());
    let opted_in_scan = final_result(&opted_in_events);
    assert_eq!(opted_in_scan.build_outputs.len(), 1);
    assert_eq!(
        opted_in_scan.build_outputs[0].class,
        BuildOutputClass::NodeModules
    );

    let program_data_events = scan_with_environment(&program_data_root, environment.clone());
    let program_data_scan = final_result(&program_data_events);
    assert_eq!(program_data_scan.build_outputs.len(), 1);
    assert_eq!(
        program_data_scan.build_outputs[0].class,
        BuildOutputClass::Target
    );

    let locked_events = scan_with_environment(&locked_root, environment);
    let locked_scan = final_result(&locked_events);
    assert!(
        locked_scan.build_outputs.is_empty(),
        "locked roots stay suppressed when selected directly"
    );
}

#[test]
fn build_output_recovery_estimate_excludes_a_hard_link_with_an_outside_alias() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("project");
    write_file(&root.join("package.json"), 1);
    let candidate_file = root.join("node_modules/shared.bin");
    write_file(&candidate_file, 16_384);
    fs::hard_link(&candidate_file, fixture.path().join("kept-outside.bin")).unwrap();

    let events = scan(&root);
    let candidate = final_result(&events)
        .build_outputs
        .iter()
        .find(|candidate| candidate.class == BuildOutputClass::NodeModules)
        .unwrap();

    assert_eq!(candidate.estimated_recoverable_bytes, 0);
}

#[test]
fn build_output_recovery_estimate_counts_in_candidate_hard_link_names_once() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("project");
    write_file(&root.join("package.json"), 1);
    let candidate_file = root.join("node_modules/shared.bin");
    write_file(&candidate_file, 16_384);
    fs::hard_link(&candidate_file, root.join("node_modules/alias.bin")).unwrap();

    let events = scan(&root);
    let candidate = final_result(&events)
        .build_outputs
        .iter()
        .find(|candidate| candidate.class == BuildOutputClass::NodeModules)
        .unwrap();

    assert_eq!(candidate.logical_bytes, 16_384);
    assert!(candidate.estimated_recoverable_bytes > 0);
}

/// Scans `folder` and hands the finished candidate list to a new review.
fn review_of(folder: &Path) -> Review {
    let events = scan(folder);
    let mut review = Review::default();
    review.update(final_result(&events).build_outputs.clone());
    review
}

/// The path under which a scan lists a fixture folder.
fn listed(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap()
}

/// The recovery estimate shown on the row for `folder`.
fn row_bytes(review: &Review, folder: &Path) -> u64 {
    review
        .candidates()
        .iter()
        .find(|candidate| candidate.path == folder)
        .unwrap_or_else(|| panic!("{folder:?} should be listed"))
        .estimated_recoverable_bytes
}

#[test]
fn ticking_a_candidate_selects_its_estimate_and_unticking_clears_it() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("node_modules/a.bin"), 8_192);
    write_file(&fixture.path().join("target/b.bin"), 12_288);
    let node_modules = listed(&fixture.path().join("node_modules"));
    let mut review = review_of(fixture.path());
    assert_eq!(review.tick_state(&node_modules), TickState::Unticked);
    assert_eq!(review.selected_recovery(), RecoveryEstimate::default());

    review.set_ticked(&node_modules, true);

    assert_eq!(review.tick_state(&node_modules), TickState::Ticked);
    let selected = review.selected_recovery();
    assert_eq!(selected.logical_bytes, 8_192);
    assert_eq!(
        selected.estimated_recoverable_bytes,
        row_bytes(&review, &node_modules)
    );

    review.set_ticked(&node_modules, false);

    assert_eq!(review.selected_recovery(), RecoveryEstimate::default());

    // Only a listed candidate can be ticked.
    let scanned_folder = listed(fixture.path());
    review.set_ticked(&scanned_folder, true);
    assert_eq!(review.tick_state(&scanned_folder), TickState::Unticked);
}

#[test]
fn only_build_output_with_matching_project_files_starts_ticked() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    write_file(&root.join("rust/Cargo.toml"), 1);
    write_file(&root.join("rust/target/output"), 10);
    write_file(&root.join("ordinary/target/file"), 10);
    let review = review_of(root);

    assert_eq!(
        review.tick_state(&listed(&root.join("rust/target"))),
        TickState::Ticked
    );
    assert_eq!(
        review.tick_state(&listed(&root.join("ordinary/target"))),
        TickState::Unticked
    );
}

#[test]
fn every_matching_project_file_preselects_its_build_output() {
    for (folder, marker) in [
        ("target", "Cargo.toml"),
        ("bin", "app.csproj"),
        ("obj", "app.csproj"),
        ("bin", "app.fsproj"),
        ("obj", "app.fsproj"),
        ("bin", "app.vbproj"),
        ("obj", "app.vbproj"),
        ("node_modules", "package.json"),
        (".venv", "pyproject.toml"),
        (".venv", "requirements.txt"),
    ] {
        let fixture = TempDir::new().unwrap();
        write_file(&fixture.path().join(marker), 1);
        write_file(&fixture.path().join(folder).join("output"), 10);
        let review = review_of(fixture.path());
        assert_eq!(
            review.tick_state(&listed(&fixture.path().join(folder))),
            TickState::Ticked,
            "{folder} beside {marker}"
        );
    }
}

#[test]
fn databases_anywhere_in_a_build_folder_prevent_preselection() {
    for extension in ["db", "sqlite", "sqlite3", "mdf", "DB"] {
        let fixture = TempDir::new().unwrap();
        write_file(&fixture.path().join("Cargo.toml"), 1);
        write_file(
            &fixture
                .path()
                .join(format!("target/deep/data/file.{extension}")),
            10,
        );
        let review = review_of(fixture.path());
        assert_eq!(
            review.tick_state(&listed(&fixture.path().join("target"))),
            TickState::Unticked,
            "{extension}"
        );
    }
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("Cargo.toml"), 1);
    write_file(&fixture.path().join("target/deep/.db"), 10);
    assert_eq!(
        review_of(fixture.path()).tick_state(&listed(&fixture.path().join("target"))),
        TickState::Unticked
    );
}

#[test]
fn profile_appdata_and_direct_dot_folders_stay_unticked() {
    let fixture = TempDir::new().unwrap();
    let profile = fixture.path().join("profile");
    for location in [
        "AppData/Local/project",
        ".tools/project",
        "projects/.nested",
        "AppData-other/project",
    ] {
        write_file(&profile.join(location).join("Cargo.toml"), 1);
        write_file(&profile.join(location).join("target/output"), 10);
    }
    let environment = ProtectedEnvironment {
        profile: Some(fs::canonicalize(&profile).unwrap()),
        ..Default::default()
    };
    let events = scan_with_environment(fixture.path(), environment);
    let mut review = Review::default();
    review.update(final_result(&events).build_outputs.clone());
    for location in ["AppData/Local/project", ".tools/project"] {
        assert_eq!(
            review.tick_state(&listed(&profile.join(location).join("target"))),
            TickState::Unticked,
            "{location}"
        );
    }
    for location in ["projects/.nested", "AppData-other/project"] {
        assert_eq!(
            review.tick_state(&listed(&profile.join(location).join("target"))),
            TickState::Ticked,
            "{location}"
        );
    }
}

#[test]
fn a_build_folder_containing_the_profile_stays_unticked() {
    let fixture = TempDir::new().unwrap();
    let target = fixture.path().join("target");
    let profile = target.join("profile");
    write_file(&fixture.path().join("Cargo.toml"), 1);
    write_file(&profile.join("personal"), 10);
    let environment = ProtectedEnvironment {
        profile: Some(fs::canonicalize(&profile).unwrap()),
        ..Default::default()
    };
    let events = scan_with_environment(fixture.path(), environment);
    let mut review = Review::default();
    review.update(final_result(&events).build_outputs.clone());
    assert_eq!(review.tick_state(&listed(&target)), TickState::Unticked);
}

#[test]
fn an_opted_in_protected_location_stays_unticked() {
    let fixture = TempDir::new().unwrap();
    let protected = fixture.path().join("installed");
    write_file(&protected.join("Cargo.toml"), 1);
    write_file(&protected.join("target/output"), 10);
    let environment = ProtectedEnvironment {
        locations: ProtectedLocations {
            roots: vec![fs::canonicalize(&protected).unwrap()],
            ..Default::default()
        },
        ..Default::default()
    };
    let events = scan_with_environment(&protected, environment);
    let mut review = Review::default();
    review.update(final_result(&events).build_outputs.clone());
    assert_eq!(
        review.tick_state(&listed(&protected.join("target"))),
        TickState::Unticked
    );
}

#[test]
fn a_build_folder_cannot_include_a_protected_location() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    let target = root.join("target");
    let protected = target.join("installed");
    write_file(&root.join("Cargo.toml"), 1);
    write_file(&target.join("output"), 10);
    write_file(&protected.join("private"), 20);
    let environment = ProtectedEnvironment {
        locations: ProtectedLocations {
            roots: vec![fs::canonicalize(&protected).unwrap()],
            ..Default::default()
        },
        ..Default::default()
    };

    let events = scan_with_environment(root, environment);
    let result = final_result(&events);
    assert_eq!(result.progress.totals.logical_bytes, 31);
    assert!(result.build_outputs.is_empty());
}

#[test]
fn protected_roots_match_windows_path_spelling_and_only_the_exact_root_unlocks() {
    let fixture = TempDir::new().unwrap();
    let protected = fixture.path().join("éditeur");
    let project = protected.join("Editor");
    write_file(&project.join("Cargo.toml"), 1);
    write_file(&project.join("target/output"), 10);
    let canonical = fs::canonicalize(&protected).unwrap();
    let alternate = declutterer_core::display_path(&canonical).to_uppercase();
    let environment = ProtectedEnvironment {
        locations: ProtectedLocations {
            roots: vec![alternate.into()],
            ..Default::default()
        },
        ..Default::default()
    };

    for scan_root in [fixture.path(), project.as_path()] {
        let events = scan_with_environment(scan_root, environment.clone());
        let result = final_result(&events);
        assert_eq!(result.progress.totals.logical_bytes, 11);
        assert!(result.build_outputs.is_empty(), "{scan_root:?}");
    }

    let events = scan_with_environment(&protected, environment);
    let candidates = &final_result(&events).build_outputs;
    assert_eq!(candidates.len(), 1);
    let mut review = Review::default();
    review.update(candidates.clone());
    assert_eq!(
        review.tick_state(&listed(&project.join("target"))),
        TickState::Unticked
    );
}

#[test]
fn locked_folders_stay_unselectable_when_scanned_or_contained_in_an_opted_in_root() {
    let fixture = TempDir::new().unwrap();
    let protected = fixture.path().join("target");
    let locked = protected.join("Package Cache");
    let inside_locked = locked.join("Setup");
    let allowed = protected.join("Editor");
    write_file(&fixture.path().join("Cargo.toml"), 1);
    write_file(&inside_locked.join("Cargo.toml"), 1);
    write_file(&inside_locked.join("target/locked"), 20);
    write_file(&allowed.join("Cargo.toml"), 1);
    write_file(&allowed.join("target/output"), 10);
    let environment = ProtectedEnvironment {
        locations: ProtectedLocations {
            roots: vec![fs::canonicalize(&protected).unwrap()],
            locked_roots: vec![fs::canonicalize(&locked).unwrap()],
        },
        ..Default::default()
    };

    for scan_root in [locked.as_path(), inside_locked.as_path()] {
        let events = scan_with_environment(scan_root, environment.clone());
        let result = final_result(&events);
        assert_eq!(result.progress.totals.logical_bytes, 21);
        assert!(result.build_outputs.is_empty());
    }

    let events = scan_with_environment(&protected, environment);
    let result = final_result(&events);
    assert_eq!(result.progress.totals.logical_bytes, 32);
    assert_eq!(result.build_outputs.len(), 1);
    assert_eq!(
        result.build_outputs[0].path,
        listed(&allowed.join("target"))
    );
    let mut review = Review::default();
    review.update(result.build_outputs.clone());
    assert_eq!(
        review.tick_state(&listed(&allowed.join("target"))),
        TickState::Unticked
    );
}

#[test]
fn an_unknown_profile_prevents_preselection() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("Cargo.toml"), 1);
    write_file(&fixture.path().join("target/output"), 10);
    let events = scan_with_environment(fixture.path(), DrivesEnvironment { roots: Vec::new() });
    let mut review = Review::default();
    review.update(final_result(&events).build_outputs.clone());
    assert_eq!(
        review.tick_state(&listed(&fixture.path().join("target"))),
        TickState::Unticked
    );
}

#[test]
fn a_build_output_scan_root_starts_unticked_even_with_a_project_file() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("Cargo.toml"), 1);
    let target = fixture.path().join("target");
    write_file(&target.join("output"), 10);
    let review = review_of(&target);
    assert_eq!(review.tick_state(&listed(&target)), TickState::Unticked);
}

#[test]
fn a_ticked_parent_includes_its_nested_candidates_and_counts_their_bytes_once() {
    // A name-only `target` is still searched, so the folder inside it is listed too.
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("target/own.bin"), 4_096);
    write_file(&fixture.path().join("target/app/package.json"), 1);
    write_file(
        &fixture.path().join("target/app/node_modules/dep.bin"),
        16_384,
    );
    let outer = listed(&fixture.path().join("target"));
    let inner = listed(&fixture.path().join("target/app/node_modules"));
    let mut review = review_of(fixture.path());

    // The project-aware child starts ticked. Begin this selection exercise
    // with it preserved so the parent and child can be tested independently.
    review.set_ticked(&inner, false);

    review.set_ticked(&outer, true);
    assert_eq!(review.tick_state(&inner), TickState::IncludedByParent);
    assert_eq!(review.selected_recovery().logical_bytes, 4_096 + 1 + 16_384);
    assert_eq!(
        review.selected_recovery().estimated_recoverable_bytes,
        row_bytes(&review, &outer)
    );

    // Ticking an already included folder does not change the selection.
    review.set_ticked(&inner, true);
    review.set_ticked(&outer, false);
    assert_eq!(review.tick_state(&inner), TickState::Unticked);

    // A child alone includes only the child.
    review.set_ticked(&inner, true);
    assert_eq!(review.tick_state(&outer), TickState::Unticked);
    assert_eq!(review.selected_recovery().logical_bytes, 16_384);

    // A nested folder can be preserved while the rest of the parent stays selected.
    review.set_ticked(&outer, true);
    review.set_ticked(&inner, false);
    assert_eq!(review.tick_state(&inner), TickState::Unticked);
    assert_eq!(review.selected_recovery().logical_bytes, 4_096 + 1);

    review.set_ticked(&inner, true);
    assert_eq!(review.tick_state(&inner), TickState::IncludedByParent);
    assert_eq!(review.selected_recovery().logical_bytes, 4_096 + 1 + 16_384);

    // An independently ticked child remains selected when its parent is unticked.
    review.set_ticked(&outer, false);
    review.set_ticked(&inner, true);
    review.set_ticked(&outer, true);

    // Unticking the parent restores what was ticked before.
    review.set_ticked(&outer, false);
    assert_eq!(review.tick_state(&inner), TickState::Ticked);
    assert_eq!(review.selected_recovery().logical_bytes, 16_384);
}

#[test]
fn nested_exclusions_and_reselections_respect_hard_link_names() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    write_file(&root.join("target/own.bin"), 4_096);
    write_file(&root.join("target/bin/kept.bin"), 8_192);
    write_file(&root.join("target/bin/obj/deep.bin"), 16_384);
    fs::hard_link(
        root.join("target/own.bin"),
        root.join("target/bin/alias.bin"),
    )
    .unwrap();
    let outer = listed(&root.join("target"));
    let middle = listed(&root.join("target/bin"));
    let inner = listed(&root.join("target/bin/obj"));
    let mut review = review_of(root);
    review.set_ticked(&outer, true);
    review.set_ticked(&middle, false);
    assert_eq!(review.tick_state(&inner), TickState::Unticked);
    assert_eq!(review.selected_recovery().logical_bytes, 0);
    review.set_ticked(&inner, true);
    assert_eq!(review.selected_recovery().logical_bytes, 16_384);
    review.set_ticked(&middle, true);
    assert_eq!(
        review.selected_recovery().logical_bytes,
        4_096 + 8_192 + 16_384
    );
}

#[test]
fn a_hard_linked_file_is_selected_only_when_all_its_names_are() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("project");
    // Two names in one folder.
    write_file(&root.join("node_modules/own.bin"), 4_096);
    fs::hard_link(
        root.join("node_modules/own.bin"),
        root.join("node_modules/alias.bin"),
    )
    .unwrap();
    // Names in two different candidates.
    write_file(&root.join("node_modules/shared.bin"), 16_384);
    fs::create_dir(root.join("bin")).unwrap();
    fs::hard_link(
        root.join("node_modules/shared.bin"),
        root.join("bin/shared.bin"),
    )
    .unwrap();
    // A name that no candidate holds, and a name outside the scanned folder.
    write_file(&root.join("bin/kept.bin"), 8_192);
    fs::hard_link(root.join("bin/kept.bin"), root.join("kept.bin")).unwrap();
    write_file(&root.join("bin/far.bin"), 12_288);
    fs::hard_link(root.join("bin/far.bin"), fixture.path().join("far.bin")).unwrap();
    let node_modules = listed(&root.join("node_modules"));
    let bin = listed(&root.join("bin"));
    let mut review = review_of(&root);

    review.set_ticked(&node_modules, true);
    assert_eq!(review.selected_recovery().logical_bytes, 4_096);

    review.set_ticked(&node_modules, false);
    review.set_ticked(&bin, true);
    assert_eq!(review.selected_recovery(), RecoveryEstimate::default());

    // With both names ticked the shared file counts, once.
    review.set_ticked(&node_modules, true);
    let selected = review.selected_recovery();
    assert_eq!(selected.logical_bytes, 4_096 + 16_384);
    assert!(
        selected.estimated_recoverable_bytes
            > row_bytes(&review, &node_modules) + row_bytes(&review, &bin)
    );
}

#[test]
fn a_candidate_ticked_while_the_scan_runs_stays_ticked_in_the_result() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("node_modules/a.bin"), 8_192);
    let node_modules = listed(&fixture.path().join("node_modules"));
    let session = Session::new(FakeEnvironment);
    let plan = session.prepare(&fixture.path().to_string_lossy()).unwrap();
    let mut review = Review::default();
    let mut finished = false;

    for event in session.start(&plan).iter() {
        match event {
            ScanEvent::BuildOutputs(found) => {
                review.update(found);
                review.set_ticked(&node_modules, true);
            }
            ScanEvent::Finished(result) => {
                assert_eq!(
                    review.tick_state(&node_modules),
                    TickState::Pending,
                    "the folder should be listed with a pending tick before the scan finishes"
                );
                review.update(result.build_outputs);
                finished = true;
            }
            ScanEvent::Progress(_) => {}
        }
    }

    assert!(finished);
    assert_eq!(review.tick_state(&node_modules), TickState::Ticked);
    assert_eq!(review.selected_recovery().logical_bytes, 8_192);
}

#[test]
fn candidates_are_counted_by_class_including_nested_ones() {
    let fixture = TempDir::new().unwrap();
    write_file(&fixture.path().join("target/target/a.bin"), 1);
    write_file(&fixture.path().join("bin/b.bin"), 1);
    write_file(&fixture.path().join("node_modules/c.bin"), 1);

    let review = review_of(fixture.path());

    assert_eq!(
        review.candidates().counts_by_class(),
        BTreeMap::from([
            (BuildOutputClass::Target, 2),
            (BuildOutputClass::Bin, 1),
            (BuildOutputClass::NodeModules, 1),
        ])
    );
}

#[test]
fn free_space_is_read_for_the_drive_holding_the_scanned_folder() {
    let fixture = TempDir::new().unwrap();
    let folder = fixture.path().join("fixed-drive");
    fs::create_dir(&folder).unwrap();
    let session = Session::new(DrivesEnvironment { roots: Vec::new() });
    let plan = session.prepare(&folder.to_string_lossy()).unwrap();

    assert_eq!(
        session.volume_space(&plan),
        Some(DriveSpace {
            capacity_bytes: 10_000,
            free_bytes: 4_000,
        })
    );
}

#[cfg(windows)]
#[test]
fn the_real_machine_reports_free_space_for_a_folder() {
    let fixture = TempDir::new().unwrap();
    let session = Session::new(SystemEnvironment);
    let plan = session.prepare(&fixture.path().to_string_lossy()).unwrap();

    let space = session
        .volume_space(&plan)
        .expect("a local folder is on a drive");

    assert!(space.capacity_bytes > 0);
    assert!(space.free_bytes <= space.capacity_bytes);
}
