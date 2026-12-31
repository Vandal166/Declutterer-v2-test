use std::{
    fs,
    path::{Path, PathBuf},
};

use declutterer_core::{
    BuildOutputSelectionBlock, Environment, Review, ScanEvent, Session, TickState, VolumeKind,
};
use tempfile::TempDir;

#[derive(Clone)]
struct CloudEnvironment {
    sync_roots: Vec<PathBuf>,
    cloud_only: Vec<PathBuf>,
}

impl Environment for CloudEnvironment {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }

    fn user_profile(&self) -> Option<PathBuf> {
        Some(PathBuf::from("profile"))
    }

    fn sync_roots(&self) -> Option<Vec<PathBuf>> {
        Some(self.sync_roots.clone())
    }

    fn is_cloud_only(&self, path: &Path, _: Option<u32>) -> bool {
        self.cloud_only.contains(&path.to_path_buf())
    }
}

fn write_file(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"fixture").unwrap();
}

fn review(root: &Path, environment: CloudEnvironment) -> Review {
    let session = Session::new(environment);
    let plan = session.prepare_path(root).unwrap();
    let mut review = Review::default();
    for event in session.start(&plan).iter() {
        match event {
            ScanEvent::BuildOutputs(found) => review.update(found),
            ScanEvent::Finished(result) => review.update(result.build_outputs),
            ScanEvent::Progress(_) => {}
        }
    }
    review
}

#[test]
fn synced_build_output_is_never_preselected_but_can_be_selected() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let sync_root = root.join("OneDrive");
    let target = sync_root.join("target");
    write_file(&sync_root.join("Cargo.toml"));
    write_file(&target.join("output"));
    let mut review = review(
        &root,
        CloudEnvironment {
            sync_roots: vec![sync_root],
            cloud_only: vec![],
        },
    );
    let candidate = review
        .candidates()
        .iter()
        .find(|row| row.path == target)
        .unwrap();
    assert!(candidate.is_synced);
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    review.set_ticked(&target, true);
    assert_eq!(review.tick_state(&target), TickState::Ticked);
    assert_eq!(review.selected_synced_items(), vec![target]);
}

#[test]
fn a_cloud_only_file_blocks_every_containing_candidate() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let target = root.join("target");
    let nested = target.join("bin");
    let cloud = nested.join("remote");
    write_file(&target.join("app.csproj"));
    write_file(&cloud);
    write_file(&root.join("obj/local"));
    let mut review = review(
        &root,
        CloudEnvironment {
            sync_roots: vec![],
            cloud_only: vec![cloud],
        },
    );
    for path in [&target, &nested] {
        let candidate = review
            .candidates()
            .iter()
            .find(|row| &row.path == path)
            .unwrap();
        assert_eq!(
            candidate.selection_block,
            Some(BuildOutputSelectionBlock::CloudOnlyContents)
        );
        review.set_ticked(path, true);
        assert_eq!(review.tick_state(path), TickState::Unticked);
    }
    review.set_ticked(&root.join("obj"), true);
    assert_eq!(review.tick_state(&root.join("obj")), TickState::Ticked);
}

#[test]
fn a_candidate_containing_a_sync_root_is_not_preselected() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let target = root.join("target");
    let sync_root = target.join("synced");
    write_file(&root.join("Cargo.toml"));
    write_file(&sync_root.join("local"));
    let mut review = review(
        &root,
        CloudEnvironment {
            sync_roots: vec![sync_root],
            cloud_only: vec![],
        },
    );
    let candidate = review
        .candidates()
        .iter()
        .find(|row| row.path == target)
        .unwrap();
    assert!(candidate.is_synced);
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    review.set_ticked(&target, true);
    assert_eq!(review.selected_synced_items(), vec![target]);
}

#[test]
fn cloud_only_directories_are_not_enumerated_or_offered_as_roots() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let cloud = root.join("target");
    write_file(&cloud.join("bin/remote"));
    write_file(&root.join("obj/local"));
    let environment = CloudEnvironment {
        sync_roots: vec![],
        cloud_only: vec![cloud.clone()],
    };
    let session = Session::new(environment.clone());
    assert_eq!(
        session.prepare_path(&cloud).unwrap_err(),
        declutterer_core::Refusal::CloudOnly
    );
    let plan = session.prepare_path(&root).unwrap();
    let events: Vec<_> = session.start(&plan).iter().collect();
    let Some(ScanEvent::Finished(result)) = events.last() else {
        panic!("missing final result");
    };
    assert_eq!(result.progress.totals.files, 1);
    assert!(
        result
            .build_outputs
            .iter()
            .all(|candidate| !candidate.path.starts_with(&cloud))
    );
    assert!(
        result
            .skipped_paths
            .iter()
            .any(|skipped| skipped.path == cloud
                && skipped.reason == declutterer_core::SkipReason::CloudOnly)
    );
}

struct UnknownSync;

impl Environment for UnknownSync {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }

    fn user_profile(&self) -> Option<PathBuf> {
        Some(PathBuf::from("profile"))
    }

    fn sync_roots(&self) -> Option<Vec<PathBuf>> {
        None
    }
}

#[test]
fn unavailable_sync_metadata_prevents_selection_and_preselection() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let target = root.join("target");
    write_file(&root.join("Cargo.toml"));
    write_file(&target.join("output"));
    let session = Session::new(UnknownSync);
    let plan = session.prepare_path(&root).unwrap();
    let mut review = Review::default();
    for event in session.start(&plan).iter() {
        match event {
            ScanEvent::BuildOutputs(found) => review.update(found),
            ScanEvent::Finished(result) => review.update(result.build_outputs),
            ScanEvent::Progress(_) => {}
        }
    }
    let candidate = review
        .candidates()
        .iter()
        .find(|row| row.path == target)
        .unwrap();
    assert_eq!(
        candidate.selection_block,
        Some(BuildOutputSelectionBlock::SyncStatusUnavailable)
    );
    review.set_ticked(&target, true);
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    assert_eq!(review.selected_recovery().logical_bytes, 0);
}

#[test]
fn a_typed_path_inside_a_cloud_only_directory_is_refused() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let cloud = root.join("remote");
    let child = cloud.join("nested");
    fs::create_dir_all(&child).unwrap();
    let session = Session::new(CloudEnvironment {
        sync_roots: vec![],
        cloud_only: vec![cloud],
    });
    assert_eq!(
        session.prepare_path(&child).unwrap_err(),
        declutterer_core::Refusal::CloudOnly
    );
}

#[test]
fn a_newly_discovered_cloud_placeholder_clears_an_existing_tick() {
    let fixture = TempDir::new().unwrap();
    let root = fs::canonicalize(fixture.path()).unwrap();
    let target = root.join("target");
    let remote = target.join("remote");
    write_file(&root.join("Cargo.toml"));
    write_file(&remote);

    let local = Session::new(CloudEnvironment {
        sync_roots: vec![],
        cloud_only: vec![],
    });
    let plan = local.prepare_path(&root).unwrap();
    let mut review = Review::default();
    for event in local.start(&plan).iter() {
        if let ScanEvent::Finished(result) = event {
            review.update(result.build_outputs);
        }
    }
    review.set_ticked(&target, true);
    assert_eq!(review.tick_state(&target), TickState::Ticked);

    let cloud = Session::new(CloudEnvironment {
        sync_roots: vec![],
        cloud_only: vec![remote],
    });
    let plan = cloud.prepare_path(&root).unwrap();
    for event in cloud.start(&plan).iter() {
        if let ScanEvent::Finished(result) = event {
            review.update(result.build_outputs);
        }
    }
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    assert_eq!(review.selected_recovery().logical_bytes, 0);
}
