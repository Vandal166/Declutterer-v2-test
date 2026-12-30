//! The desktop window. It shows what the core reports; scanning, and the rules
//! about what may be scanned, live in `declutterer-core`.

// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, time::Duration};

use declutterer_core::{
    BuildOutputCandidate, BuildOutputEvidence, DriveInfo, ElevationAvailability, FolderListing,
    Refusal, ScanEvent, ScanHandle, ScanPlan, ScanProgress, ScanResult, ScanStatus, Session,
    SystemEnvironment, Totals, administrator_elevation_availability, administrator_rescan_root,
    request_administrator_rescan,
};
use eframe::egui;

/// How often the window redraws while a scan runs.
const REFRESH: Duration = Duration::from_millis(100);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Disk cleanup tool",
        options,
        Box::new(|_| Ok(Box::new(App::new()))),
    )
}

struct App {
    session: Session<SystemEnvironment>,
    drives: Vec<DriveInfo>,
    typed: String,
    stage: Stage,
    elevation: ElevationAvailability,
}

enum Stage {
    /// Waiting for a folder to check.
    Choosing,
    /// Browsing one checked local folder inside the app.
    Browsing(FolderListing),
    Refused(Refusal),
    StartupError(String),
    /// The summary is on screen and nothing has been scanned.
    Summary(ScanPlan),
    Scanning {
        plan: ScanPlan,
        scan: ScanHandle,
        progress: ScanProgress,
        cancel_requested: bool,
    },
    Finished {
        plan: ScanPlan,
        result: ScanResult,
        rescan_error: Option<String>,
    },
}

impl Stage {
    fn scanning(session: &Session<SystemEnvironment>, plan: ScanPlan) -> Self {
        Self::Scanning {
            scan: session.start(&plan),
            plan,
            progress: ScanProgress::default(),
            cancel_requested: false,
        }
    }
}

enum NavigationAction {
    Overview,
    RefreshDrives,
    Browse(PathBuf),
    Select(PathBuf),
}

impl App {
    fn new() -> Self {
        let session = Session::new(SystemEnvironment);
        let drives = session.drives();
        let mut typed = String::new();
        let stage = match administrator_rescan_root() {
            Ok(Some(root)) => match session.prepare_path(&root) {
                Ok(plan) => {
                    typed = plan.folder().to_string_lossy().into_owned();
                    Stage::scanning(&session, plan)
                }
                Err(refusal) => Stage::Refused(refusal),
            },
            Ok(None) => Stage::Choosing,
            Err(error) => Stage::StartupError(error.to_string()),
        };
        Self {
            session,
            drives,
            typed,
            stage,
            elevation: administrator_elevation_availability(),
        }
    }

    /// Takes whatever the scan has sent since the last frame, without waiting.
    fn receive_scan_events(&mut self, ctx: &egui::Context) {
        let Stage::Scanning {
            plan,
            scan,
            progress,
            ..
        } = &mut self.stage
        else {
            return;
        };
        let mut finished = None;
        for event in scan.try_iter() {
            match event {
                ScanEvent::Progress(latest) => *progress = latest,
                ScanEvent::Finished(result) => finished = Some(result),
            }
        }
        if let Some(result) = finished {
            self.stage = Stage::Finished {
                plan: plan.clone(),
                result,
                rescan_error: None,
            };
        } else {
            ctx.request_repaint_after(REFRESH);
        }
    }

    /// The typed or pasted path. Locked while a scan runs.
    fn folder_field(&mut self, ui: &mut egui::Ui) {
        let idle = !matches!(self.stage, Stage::Scanning { .. });
        ui.add_enabled_ui(idle, |ui| {
            ui.label("Folder to scan (type or paste a path):");
            ui.horizontal(|ui| {
                let width = ui.available_width() - 60.0;
                let field =
                    ui.add(egui::TextEdit::singleline(&mut self.typed).desired_width(width));
                // An edited path no longer matches what is shown below.
                if field.changed() {
                    self.stage = Stage::Choosing;
                }
                let entered =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui.button("Check").clicked() || entered {
                    self.stage = match self.session.prepare(&self.typed) {
                        Ok(plan) => Stage::Summary(plan),
                        Err(refusal) => Stage::Refused(refusal),
                    };
                }
            });
        });
    }

    fn show_stage(&mut self, ui: &mut egui::Ui) {
        let mut navigation = None;
        match &mut self.stage {
            Stage::Choosing => navigation = show_drive_overview(ui, &self.drives),
            Stage::Browsing(listing) => navigation = show_folder_browser(ui, listing),
            Stage::Refused(refusal) => {
                ui.colored_label(ui.visuals().error_fg_color, refusal.to_string());
            }
            Stage::StartupError(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
            }
            Stage::Summary(plan) => {
                ui.strong("Before you scan");
                ui.label(format!("Folder: {}", plan.folder().display()));
                ui.label("Hidden files and folders are included.");
                ui.label("Links inside it are skipped: symlinks, junctions and mounted folders.");
                ui.label("The scan uses your current permissions.");
                if ui.button("Start scan").clicked() {
                    self.stage = Stage::scanning(&self.session, plan.clone());
                    ui.ctx().request_repaint();
                }
            }
            Stage::Scanning {
                plan,
                scan,
                progress,
                cancel_requested,
            } => {
                ui.strong(format!("Scanning {}", plan.folder().display()));
                show_progress(ui, progress);
                if *cancel_requested {
                    ui.label("Stopping scan…");
                } else if ui.button("Cancel scan").clicked() {
                    scan.cancel();
                    *cancel_requested = true;
                }
            }
            Stage::Finished {
                plan,
                result,
                rescan_error,
            } => {
                ui.strong(format!("Finished scanning {}", plan.folder().display()));
                show_totals(ui, &result.progress.totals);
                show_scan_status(ui, result);
                if result.offers_administrator_rescan(self.elevation) {
                    ui.label("Some paths were inaccessible. An administrator scan may read more.");
                    if ui.button("Rescan as administrator").clicked() {
                        match request_administrator_rescan(plan) {
                            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(error) => *rescan_error = Some(error.to_string()),
                        }
                    }
                }
                if let Some(error) = rescan_error {
                    ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                }
                show_build_outputs(ui, &result.build_outputs);
            }
        }

        if let Some(action) = navigation {
            self.navigate(action);
        }
    }

    fn navigate(&mut self, action: NavigationAction) {
        match action {
            NavigationAction::Overview => self.stage = Stage::Choosing,
            NavigationAction::RefreshDrives => {
                self.drives = self.session.drives();
                self.stage = Stage::Choosing;
            }
            NavigationAction::Browse(path) => {
                if let Some(typed) = path.to_str() {
                    self.typed = typed.to_owned();
                }
                self.stage = match self.session.browse_path(&path) {
                    Ok(listing) => Stage::Browsing(listing),
                    Err(refusal) => Stage::Refused(refusal),
                };
            }
            NavigationAction::Select(path) => {
                if let Some(typed) = path.to_str() {
                    self.typed = typed.to_owned();
                }
                self.stage = match self.session.prepare_path(&path) {
                    Ok(plan) => Stage::Summary(plan),
                    Err(refusal) => Stage::Refused(refusal),
                };
            }
        }
    }
}

fn show_drive_overview(ui: &mut egui::Ui, drives: &[DriveInfo]) -> Option<NavigationAction> {
    ui.strong("Choose a drive or folder to scan");
    ui.label("Only local fixed and removable drives are listed.");
    if ui.button("Refresh drives").clicked() {
        return Some(NavigationAction::RefreshDrives);
    }

    let mut action = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        if drives.is_empty() {
            ui.label("No local fixed or removable drives were found.");
        }
        for drive in drives {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.strong(drive.root.display().to_string());
                    ui.label(match drive.kind {
                        declutterer_core::VolumeKind::Fixed => "Fixed drive",
                        declutterer_core::VolumeKind::Removable => "Removable drive",
                        declutterer_core::VolumeKind::Network
                        | declutterer_core::VolumeKind::Other => "Unavailable drive",
                    });
                });
                match drive.space {
                    Some(space) => ui.label(format!(
                        "Capacity: {} · Free: {}",
                        format_size(space.capacity_bytes),
                        format_size(space.free_bytes)
                    )),
                    None => ui.label("Capacity and free space are unavailable."),
                };
                ui.horizontal(|ui| {
                    if ui.button("Scan entire drive").clicked() {
                        action = Some(NavigationAction::Select(drive.root.clone()));
                    }
                    if ui.button("Browse for a folder").clicked() {
                        action = Some(NavigationAction::Browse(drive.root.clone()));
                    }
                });
            });
        }
    });
    action
}

fn show_folder_browser(ui: &mut egui::Ui, listing: &FolderListing) -> Option<NavigationAction> {
    ui.strong("Choose a folder to scan");
    ui.label(listing.folder.display().to_string());

    let mut action = None;
    ui.horizontal(|ui| {
        if ui.button("Drives").clicked() {
            action = Some(NavigationAction::Overview);
        }
        if let Some(parent) = listing.path().parent()
            && parent != listing.path()
            && ui.button("Up one folder").clicked()
        {
            action = Some(NavigationAction::Browse(parent.to_path_buf()));
        }
        if ui.button("Select this folder").clicked() {
            action = Some(NavigationAction::Select(listing.path().to_path_buf()));
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().show(ui, |ui| {
        if listing.folders.is_empty() {
            ui.label("There are no child folders here.");
        }
        for folder in &listing.folders {
            let name = folder
                .file_name()
                .unwrap_or(folder.as_os_str())
                .to_string_lossy();
            if ui.button(format!("Open {name}  ›")).clicked() {
                action = Some(NavigationAction::Browse(folder.clone()));
            }
        }
    });
    action
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive_scan_events(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            self.folder_field(ui);
            ui.separator();
            self.show_stage(ui);
        });
    }
}

fn show_totals(ui: &mut egui::Ui, totals: &Totals) {
    ui.label(format!("Files: {}", totals.files));
    if totals.hard_link_aliases > 0 {
        ui.label(format!(
            "Stored files: {} ({} hard-link aliases counted once)",
            totals.unique_files, totals.hard_link_aliases
        ));
    }
    ui.label(format!("Folders: {}", totals.folders));
    let size_label = if totals.approximate_size {
        "Approximate allocated size"
    } else {
        "Allocated size"
    };
    ui.label(format!("{size_label}: {}", format_size(totals.bytes)));
    if totals.logical_size_differs || totals.approximate_size {
        ui.label(format!(
            "Logical size: {}",
            format_size(totals.logical_bytes)
        ));
    }
    if totals.approximate_size {
        ui.small("Logical size was used where allocated size could not be read.");
    }
}

fn show_build_outputs(ui: &mut egui::Ui, candidates: &[BuildOutputCandidate]) {
    ui.separator();
    ui.collapsing("Build outputs", |ui| {
        if candidates.is_empty() {
            ui.label("No build output folders found.");
        } else {
            show_build_output_rows(ui, candidates, None, 0);
        }
    });
}

fn show_build_output_rows(
    ui: &mut egui::Ui,
    candidates: &[BuildOutputCandidate],
    parent: Option<&std::path::Path>,
    depth: usize,
) {
    for candidate in candidates
        .iter()
        .filter(|candidate| candidate.parent.as_deref() == parent)
    {
        with_build_output_indentation(ui, depth, |ui| {
            ui.strong(format!(
                "{} — {}",
                candidate.class.label(),
                candidate.path.display()
            ));
        });
        with_build_output_indentation(ui, depth, |ui| {
            let label = if candidate.approximate_size {
                "Estimated recoverable size (approximate)"
            } else {
                "Estimated recoverable size"
            };
            ui.label(format!(
                "{label}: {}",
                format_size(candidate.estimated_recoverable_bytes)
            ));
        });
        if candidate.logical_size_differs || candidate.approximate_size {
            with_build_output_indentation(ui, depth, |ui| {
                ui.small(format!(
                    "Logical size: {}",
                    format_size(candidate.logical_bytes)
                ));
            });
        }
        with_build_output_indentation(ui, depth, |ui| match &candidate.evidence {
            BuildOutputEvidence::ProjectFile(path) => {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                ui.label(format!(
                    "Evidence: matching project file beside it ({name})"
                ));
            }
            BuildOutputEvidence::NameOnly => {
                ui.label("Evidence: matched by name only");
            }
        });
        show_build_output_rows(ui, candidates, Some(&candidate.path), depth + 1);
    }
}

fn with_build_output_indentation(
    ui: &mut egui::Ui,
    depth: usize,
    show: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 16.0);
        show(ui);
    });
}

fn show_progress(ui: &mut egui::Ui, progress: &ScanProgress) {
    ui.label(format!("Phase: {}", progress.phase.description()));
    ui.horizontal(|ui| {
        ui.label(format!("Visited: {}", progress.visited));
        ui.label(format!("Processed: {}", progress.processed));
        ui.label(format!("Skipped: {}", progress.skipped));
    });
    show_totals(ui, &progress.totals);
}

fn show_scan_status(ui: &mut egui::Ui, result: &ScanResult) {
    match result.status {
        ScanStatus::Complete => {
            ui.label("Status: Complete");
        }
        ScanStatus::Partial { cancelled: true } => {
            ui.label(format!(
                "Status: Partial; scan cancelled. {} path(s) skipped in total.",
                result.progress.skipped
            ));
        }
        ScanStatus::Partial { cancelled: false } => {
            ui.label(format!(
                "Status: Partial; some paths could not be read. {} path(s) skipped in total.",
                result.progress.skipped
            ));
        }
    }

    if !result.skipped_paths.is_empty() {
        ui.collapsing(
            format!("Skipped paths ({})", result.skipped_paths.len()),
            |ui| {
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| {
                        for skipped in &result.skipped_paths {
                            ui.label(format!("{} — {}", skipped.path.display(), skipped.reason));
                        }
                    });
            },
        );
    }
}

/// Binary units, as Windows uses: 1 KiB is 1,024 bytes.
fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.2} {}", UNITS[unit])
}
