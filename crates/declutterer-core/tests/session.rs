//! Behaviour seen through the session interface, on fixture trees in temporary
//! folders that each test creates. Nothing outside them is read or changed.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use declutterer_core::{
    BuildOutputClass, BuildOutputEvidence, DriveSpace, Environment, ProtectedLocations, Refusal,
    ScanControl, ScanEvent, ScanStatus, Session, SystemEnvironment, Totals, VolumeKind,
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
}

struct DrivesEnvironment {
    roots: Vec<PathBuf>,
}

#[derive(Clone, Default)]
struct ProtectedEnvironment {
    locations: ProtectedLocations,
}

impl Environment for ProtectedEnvironment {
    fn volume_kind(&self, path: &Path) -> VolumeKind {
        FakeEnvironment.volume_kind(path)
    }

    fn protected_locations(&self) -> ProtectedLocations {
        self.locations.clone()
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
        .map(|event| match event {
            ScanEvent::Progress(progress) => progress.totals.files,
            ScanEvent::Finished(result) => result.progress.totals.files,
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
