use std::{fs, path::PathBuf};

use declutterer_core::{
    ElevationAvailability, ScanEvent, ScanProgress, ScanResult, ScanStatus, Session, SkipReason,
    SkippedPath, SystemEnvironment,
};
use tempfile::TempDir;

fn result(status: ScanStatus, reasons: Vec<SkipReason>) -> ScanResult {
    ScanResult {
        progress: ScanProgress::default(),
        status,
        skipped_paths: reasons
            .into_iter()
            .map(|reason| SkippedPath {
                path: PathBuf::from("fixture"),
                reason,
            })
            .collect(),
        build_outputs: Default::default(),
        tool_managed_disks: Vec::new(),
    }
}

#[test]
fn offers_a_rescan_only_for_inaccessible_paths_with_the_same_account() {
    let partial = result(
        ScanStatus::Partial { cancelled: false },
        vec![SkipReason::Inaccessible("access denied".into())],
    );

    assert!(partial.offers_administrator_rescan(ElevationAvailability::SameAccount));
    for availability in [
        ElevationAvailability::DifferentAccount,
        ElevationAvailability::Unavailable,
        ElevationAvailability::AlreadyElevated,
    ] {
        assert!(!partial.offers_administrator_rescan(availability));
    }
}

#[test]
fn other_skips_and_cancellation_do_not_offer_an_administrator_rescan() {
    let cases = [
        result(ScanStatus::Complete, vec![SkipReason::Link]),
        result(
            ScanStatus::Partial { cancelled: false },
            vec![SkipReason::Link, SkipReason::Changed("gone".into())],
        ),
        result(
            ScanStatus::Partial { cancelled: true },
            vec![SkipReason::Cancelled],
        ),
    ];

    for scan in cases {
        assert!(!scan.offers_administrator_rescan(ElevationAvailability::SameAccount));
    }
}

#[test]
fn starting_again_at_the_same_root_builds_a_fresh_result() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir(root.join("target")).unwrap();
    fs::write(root.join("target/old.bin"), b"old").unwrap();
    let session = Session::new(SystemEnvironment);
    let plan = session.prepare_path(root).unwrap();
    let finish = || {
        session
            .start(&plan)
            .iter()
            .find_map(|event| match event {
                ScanEvent::Finished(result) => Some(result),
                ScanEvent::Progress(_) | ScanEvent::BuildOutputs(_) => None,
            })
            .unwrap()
    };

    let first = finish();
    fs::write(root.join("new.bin"), b"new file").unwrap();
    let second = finish();

    assert_eq!(first.progress.totals.files, 1);
    assert_eq!(second.progress.totals.files, 2);
    assert_eq!(second.progress.totals.logical_bytes, 11);
}
