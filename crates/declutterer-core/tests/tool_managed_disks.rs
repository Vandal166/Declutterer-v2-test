use std::{
    fs,
    path::{Path, PathBuf},
};

use declutterer_core::{
    Environment, Review, ScanEvent, Session, TickState, ToolManagedDisk, ToolManagedDiskKind,
    VolumeKind,
};
use tempfile::TempDir;

struct DiskEnvironment {
    disks: Vec<ToolManagedDisk>,
}

impl Environment for DiskEnvironment {
    fn volume_kind(&self, _: &Path) -> VolumeKind {
        VolumeKind::Fixed
    }

    fn user_profile(&self) -> Option<PathBuf> {
        Some(PathBuf::from("fixture-profile"))
    }

    fn tool_managed_disks(&self, _: &Path) -> Vec<ToolManagedDisk> {
        self.disks.clone()
    }
}

fn write_file(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"fixture").unwrap();
}

fn scan(root: &Path, disks: Vec<ToolManagedDisk>) -> declutterer_core::ScanResult {
    let session = Session::new(DiskEnvironment { disks });
    let plan = session.prepare_path(root).unwrap();
    session
        .start(&plan)
        .iter()
        .find_map(|event| match event {
            ScanEvent::Finished(result) => Some(result),
            _ => None,
        })
        .unwrap()
}

#[test]
fn managed_disks_outside_the_scan_root_are_shown_with_sizes_and_steps() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path().join("project");
    fs::create_dir(&root).unwrap();
    let disk = fixture.path().join("wsl/ext4.vhdx");
    write_file(&disk);
    let managed = ToolManagedDisk {
        path: fs::canonicalize(disk).unwrap(),
        kind: ToolManagedDiskKind::Wsl {
            distribution: "Ubuntu".into(),
        },
        allocated_bytes: Some(4096),
    };
    let result = scan(&root, vec![managed.clone()]);
    assert_eq!(result.tool_managed_disks, vec![managed.clone()]);
    let steps = managed.shrink_steps().join("\n");
    assert!(steps.contains("wsl --manage Ubuntu --compact"));
    assert!(steps.contains("3.0.1"));
    assert!(steps.contains("stops"));
}

#[test]
fn a_candidate_containing_a_managed_disk_cannot_be_ticked_or_preselected() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    write_file(&root.join("Cargo.toml"));
    write_file(&root.join("target/nested/ext4.vhdx"));
    write_file(&root.join("bin/output"));
    let managed = ToolManagedDisk {
        path: fs::canonicalize(root.join("target/nested/ext4.vhdx")).unwrap(),
        kind: ToolManagedDiskKind::Wsl {
            distribution: "Ubuntu".into(),
        },
        allocated_bytes: Some(4096),
    };
    let result = scan(root, vec![managed]);
    let target = fs::canonicalize(root.join("target")).unwrap();
    let candidate = result
        .build_outputs
        .iter()
        .find(|row| row.path == target)
        .unwrap();
    assert!(
        candidate
            .selection_block
            .as_ref()
            .unwrap()
            .reason()
            .contains("tool-managed")
    );
    let mut review = Review::default();
    review.update(result.build_outputs);
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    review.set_ticked(&target, true);
    assert_eq!(review.tick_state(&target), TickState::Unticked);
    assert!(review.selected_recovery().logical_bytes == 0);
}

#[test]
fn docker_instructions_do_not_prune_volumes() {
    let disk = ToolManagedDisk {
        path: PathBuf::from("docker_data.vhdx"),
        kind: ToolManagedDiskKind::Docker,
        allocated_bytes: None,
    };
    let steps = disk.shrink_steps().join("\n");
    assert!(steps.contains("docker system prune"));
    assert!(steps.contains("Do not add --volumes"));
    assert!(steps.contains("wsl --shutdown"));
    assert!(steps.contains("diskpart"));
    assert!(steps.contains("docker_data.vhdx"));
}

#[test]
fn managed_disks_block_every_containing_candidate_but_leave_siblings_selectable() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    write_file(&root.join("target/bin/nested/ext4.vhdx"));
    write_file(&root.join("target/obj/output"));
    let managed = ToolManagedDisk {
        path: fs::canonicalize(root.join("target/bin/nested/ext4.vhdx")).unwrap(),
        kind: ToolManagedDiskKind::Wsl {
            distribution: "Ubuntu".into(),
        },
        allocated_bytes: Some(4096),
    };
    let result = scan(root, vec![managed]);
    let target = fs::canonicalize(root.join("target")).unwrap();
    let bin = fs::canonicalize(root.join("target/bin")).unwrap();
    let obj = fs::canonicalize(root.join("target/obj")).unwrap();
    let mut review = Review::default();
    review.update(result.build_outputs);
    for path in [&target, &bin] {
        assert!(
            review
                .candidates()
                .iter()
                .find(|row| row.path == *path)
                .unwrap()
                .selection_block
                .is_some()
        );
        review.set_ticked(path, true);
        assert_eq!(review.tick_state(path), TickState::Unticked);
    }
    review.set_ticked(&obj, true);
    assert_eq!(review.tick_state(&obj), TickState::Ticked);
    assert_eq!(review.selected_recovery().logical_bytes, 7);
}
