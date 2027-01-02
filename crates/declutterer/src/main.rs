//! The desktop window. It shows what the core reports; scanning, ticking,
//! estimates and the rules about what may be scanned live in `declutterer-core`.

// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleanup_view;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use cleanup_view::{Cleanup, CleanupRequest, show_outcome};
use declutterer_core::{
    BuildOutputCandidate, BuildOutputEvidence, BuildOutputPreselection, DriveInfo, DriveSpace,
    ElevationAvailability, FolderListing, RecycleBinStatus, Refusal, Review, ScanEvent, ScanHandle,
    ScanPlan, ScanProgress, ScanResult, ScanStatus, Session, SkippedPath, SystemEnvironment,
    TickState, ToolManagedDisk, Totals, administrator_elevation_availability,
    administrator_rescan_root, display_path, request_administrator_rescan,
};
use eframe::egui;

/// How often the window redraws while a scan runs.
const REFRESH: Duration = Duration::from_millis(100);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 640.0]),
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

#[expect(clippy::large_enum_variant, reason = "there is only ever one Stage")]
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
        review: Review,
        /// Read when the scan started.
        space: Option<DriveSpace>,
    },
    Finished {
        plan: ScanPlan,
        recycle_bin: RecycleBinStatus,
        recycle_bin_checked: Instant,
        result: ScanResult,
        review: Review,
        /// Read again when the scan finished, and after a cleanup.
        space: Option<DriveSpace>,
        rescan_error: Option<String>,
        cleanup: Cleanup,
    },
}

impl Stage {
    fn scanning(session: &Session<SystemEnvironment>, plan: ScanPlan) -> Self {
        Self::Scanning {
            scan: session.start(&plan),
            space: session.volume_space(&plan),
            plan,
            progress: ScanProgress::default(),
            cancel_requested: false,
            review: Review::default(),
        }
    }
}

enum NavigationAction {
    Overview,
    RefreshDrives,
    Browse(PathBuf),
    Select(PathBuf),
    StartScan,
    Rescan(ScanPlan),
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
            scan,
            progress,
            review,
            ..
        } = &mut self.stage
        else {
            return;
        };
        let mut finished = None;
        for event in scan.try_iter() {
            match event {
                ScanEvent::Progress(latest) => *progress = latest,
                ScanEvent::BuildOutputs(found) => review.update(found),
                ScanEvent::Finished(result) => finished = Some(result),
            }
        }
        let Some(result) = finished else {
            ctx.request_repaint_after(REFRESH);
            return;
        };
        if let Stage::Scanning {
            plan, mut review, ..
        } = std::mem::replace(&mut self.stage, Stage::Choosing)
        {
            review.update(result.build_outputs.clone());
            self.stage = Stage::Finished {
                recycle_bin: self.session.recycle_bin_status(&plan),
                recycle_bin_checked: Instant::now(),
                space: self.session.volume_space(&plan),
                plan,
                result,
                review,
                rescan_error: None,
                cleanup: Cleanup::NotStarted,
            };
        }
    }

    /// Takes whatever a cleanup has sent since the last frame, without waiting.
    fn receive_cleanup_events(&mut self, ctx: &egui::Context) {
        let Stage::Finished { cleanup, space, .. } = &mut self.stage else {
            return;
        };
        if let Some(report) = cleanup.receive() {
            *space = report.space;
        } else if matches!(cleanup, Cleanup::Running { .. }) {
            ctx.request_repaint_after(REFRESH);
        }
    }

    /// The typed or pasted path. Locked while a scan or a cleanup runs.
    fn folder_field(&mut self, ui: &mut egui::Ui) {
        let idle = match &self.stage {
            Stage::Scanning { .. } => false,
            Stage::Finished { cleanup, .. } => !cleanup.is_busy(),
            _ => true,
        };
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
                    navigation = Some(NavigationAction::StartScan);
                    ui.ctx().request_repaint();
                }
            }
            Stage::Scanning {
                plan,
                scan,
                progress,
                cancel_requested,
                review,
                space,
            } => {
                ui.strong(format!("Scanning {}", plan.folder().display()));
                show_progress(ui, progress);
                if *cancel_requested {
                    ui.label("Stopping scan…");
                } else if ui.button("Cancel scan").clicked() {
                    scan.cancel();
                    *cancel_requested = true;
                }
                show_overview(ui, None, progress.skipped, review, true, *space);
                show_scrolling_results(ui, |ui| {
                    show_totals(ui, &progress.totals);
                    show_tool_managed_disks(ui, scan.tool_managed_disks());
                    show_build_outputs(ui, review, true, &Cleanup::NotStarted);
                });
            }
            Stage::Finished {
                plan,
                recycle_bin,
                recycle_bin_checked,
                result,
                review,
                space,
                rescan_error,
                cleanup,
            } => {
                let refresh = Duration::from_secs(5);
                if recycle_bin_checked.elapsed() >= refresh {
                    *recycle_bin = self.session.recycle_bin_status(plan);
                    *recycle_bin_checked = Instant::now();
                }
                ui.ctx().request_repaint_after(refresh);
                ui.strong(format!("Finished scanning {}", plan.folder().display()));
                // It closes the window, which would cut a cleanup short.
                if !cleanup.is_busy() && result.offers_administrator_rescan(self.elevation) {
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
                let status = Some(result.status);
                let skipped = result.progress.skipped;
                let selection = !cleanup.has_started();
                show_overview(ui, status, skipped, review, selection, *space);
                let ticked = review
                    .candidates()
                    .iter()
                    .filter(|candidate| review.tick_state(&candidate.path) == TickState::Ticked)
                    .count();
                match cleanup.show_controls(ui, ticked, recycle_bin) {
                    Some(CleanupRequest::Choose(mode)) => {
                        if let Some(first) =
                            self.session.request_cleanup(plan, result, review, mode)
                        {
                            *cleanup = Cleanup::First(first);
                            ui.ctx().request_repaint();
                        } else {
                            *recycle_bin = self.session.recycle_bin_status(plan);
                            ui.ctx().request_repaint();
                        }
                    }
                    Some(CleanupRequest::Rescan) => {
                        navigation = Some(NavigationAction::Rescan(plan.clone()));
                        ui.ctx().request_repaint();
                    }
                    None => {}
                }
                show_scrolling_results(ui, |ui| {
                    show_totals(ui, &result.progress.totals);
                    show_skipped_paths(ui, &result.skipped_paths);
                    show_tool_managed_disks(ui, &result.tool_managed_disks);
                    show_build_outputs(ui, review, false, cleanup);
                });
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
            NavigationAction::StartScan => {
                if let Stage::Summary(plan) = std::mem::replace(&mut self.stage, Stage::Choosing) {
                    self.stage = Stage::scanning(&self.session, plan);
                }
            }
            NavigationAction::Rescan(plan) => self.stage = Stage::scanning(&self.session, plan),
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
        self.receive_cleanup_events(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            self.folder_field(ui);
            ui.separator();
            self.show_stage(ui);
        });
        if let Stage::Finished { cleanup, .. } = &mut self.stage {
            *cleanup = std::mem::take(cleanup).show_confirmation(ctx, &self.session);
        }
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

/// Where the scan stands, what it found, what is ticked and what is free.
fn show_overview(
    ui: &mut egui::Ui,
    status: Option<ScanStatus>,
    skipped: u64,
    review: &Review,
    show_selection: bool,
    space: Option<DriveSpace>,
) {
    ui.separator();
    let state = match status {
        None => "Scanning, so figures are not final",
        Some(ScanStatus::Complete) => "Complete",
        Some(ScanStatus::Partial { cancelled: true }) => "Partial; scan cancelled",
        Some(ScanStatus::Partial { cancelled: false }) => "Partial; some paths could not be read",
    };
    ui.label(format!("Status: {state} · Skipped paths: {skipped}"));

    let counts = review.candidates().counts_by_class();
    if counts.is_empty() {
        ui.label(if status.is_none() {
            "Build output candidates: none found yet"
        } else {
            "Build output candidates: none found"
        });
    } else {
        let by_class: Vec<_> = counts
            .iter()
            .map(|(class, count)| format!("{}: {count}", class.label()))
            .collect();
        let total: usize = counts.values().sum();
        ui.label(format!(
            "Build output candidates: {total} ({})",
            by_class.join(", ")
        ));
    }

    if show_selection {
        show_selected_estimate(ui, review);
    }

    // Measured on the drive, so it is never combined with the estimate.
    match space {
        Some(space) => ui.label(format!(
            "Actual free space on this drive: {} of {}",
            format_size(space.free_bytes),
            format_size(space.capacity_bytes)
        )),
        None => ui.label("Actual free space on this drive: unavailable"),
    };
}

fn show_selected_estimate(ui: &mut egui::Ui, review: &Review) {
    // One line whatever is ticked: an extra line here would move the rows
    // under the pointer as they are ticked.
    let selected = review.selected_recovery();
    let mut estimate = format!(
        "Selected, estimated recoverable: {}",
        format_size(selected.estimated_recoverable_bytes)
    );
    if selected.approximate_size {
        estimate.push_str(" (approximate)");
    }
    if selected.logical_size_differs || selected.approximate_size {
        estimate.push_str(&format!(
            " · logical size {}",
            format_size(selected.logical_bytes)
        ));
    }
    ui.strong(estimate);
    ui.small("A hard-linked file counts only when all its names are ticked.");
}

/// Scrolls what is below the overview, so the overview stays in view while
/// rows further down are ticked.
fn show_scrolling_results(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) {
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("results")
        .auto_shrink(false)
        .show(ui, contents);
}

fn show_tool_managed_disks(ui: &mut egui::Ui, disks: &[ToolManagedDisk]) {
    if disks.is_empty() {
        return;
    }
    ui.separator();
    egui::CollapsingHeader::new("Docker and WSL disks")
        .default_open(true)
        .show(ui, |ui| {
            ui.small("Information only. These disks cannot be selected or removed.");
            for disk in disks {
                ui.group(|ui| {
                    ui.strong(display_path(&disk.path));
                    match disk.allocated_bytes {
                        Some(bytes) => ui.label(format!("Allocated size: {}", format_size(bytes))),
                        None => ui.label("Allocated size unavailable"),
                    };
                    for (index, step) in disk.shrink_steps().iter().enumerate() {
                        ui.label(format!("{}. {step}", index + 1));
                    }
                });
            }
        });
}

fn show_build_outputs(ui: &mut egui::Ui, review: &mut Review, scanning: bool, cleanup: &Cleanup) {
    ui.separator();
    egui::CollapsingHeader::new("Build outputs")
        .default_open(true)
        .show(ui, |ui| {
            if review.candidates().is_empty() {
                ui.label(if scanning {
                    "No build output folders found yet."
                } else {
                    "No build output folders found."
                });
                return;
            }
            if scanning {
                ui.small("Listed as found. Sorted by size when the scan finishes.");
            }
            if let Some((path, ticked)) = show_build_output_tree(ui, review, cleanup) {
                review.set_ticked(&path, ticked);
            }
        });
}

/// Draws the candidates, nested ones under their parents, and returns the tick
/// the user changed, if any.
fn show_build_output_tree(
    ui: &mut egui::Ui,
    review: &Review,
    cleanup: &Cleanup,
) -> Option<(PathBuf, bool)> {
    let mut rows: HashMap<Option<&Path>, Vec<&BuildOutputCandidate>> = HashMap::new();
    for candidate in review.candidates().iter() {
        rows.entry(candidate.parent.as_deref())
            .or_default()
            .push(candidate);
    }
    let mut toggled = None;
    show_build_output_rows(ui, review, cleanup, &rows, None, 0, &mut toggled);
    toggled
}

fn show_build_output_rows<'a>(
    ui: &mut egui::Ui,
    review: &'a Review,
    cleanup: &Cleanup,
    rows: &HashMap<Option<&'a Path>, Vec<&'a BuildOutputCandidate>>,
    parent: Option<&'a Path>,
    depth: usize,
    toggled: &mut Option<(PathBuf, bool)>,
) {
    for candidate in rows.get(&parent).into_iter().flatten() {
        // Rows can move during a scan. An id from the path keeps a click on the
        // folder it was aimed at.
        ui.push_id(&candidate.path, |ui| {
            show_build_output_row(ui, review, cleanup, candidate, depth, toggled);
        });
        let parent = Some(candidate.path.as_path());
        show_build_output_rows(ui, review, cleanup, rows, parent, depth + 1, toggled);
    }
}

fn show_build_output_row(
    ui: &mut egui::Ui,
    review: &Review,
    cleanup: &Cleanup,
    candidate: &BuildOutputCandidate,
    depth: usize,
    toggled: &mut Option<(PathBuf, bool)>,
) {
    let state = review.tick_state(&candidate.path);
    // Ticks are fixed from the first confirmation on. A rescan starts afresh.
    let locked = !matches!(cleanup, Cleanup::NotStarted);
    with_build_output_indentation(ui, depth, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let mut ticked = state != TickState::Unticked;
        let title = format!(
            "{} — {}",
            candidate.class.label(),
            display_path(&candidate.path)
        );
        let checkbox = egui::Checkbox::new(&mut ticked, egui::RichText::new(title).strong());
        if ui
            .add_enabled(!locked && candidate.selection_block.is_none(), checkbox)
            .changed()
        {
            *toggled = Some((candidate.path.clone(), ticked));
        }
    });
    with_build_output_indentation(ui, depth, |ui| {
        // Lines the details up with the text beside the checkbox.
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        ui.vertical(|ui| {
            if let Some(outcome) = cleanup.outcome_of(&candidate.path) {
                show_outcome(ui, outcome);
            }
            show_build_output_details(ui, candidate, state, locked);
        });
    });
}

fn show_build_output_details(
    ui: &mut egui::Ui,
    candidate: &BuildOutputCandidate,
    state: TickState,
    locked: bool,
) {
    if let Some(block) = candidate.selection_block {
        ui.small(format!("Cannot select: {}", block.reason()));
    }
    if candidate.is_synced {
        ui.small("Synced location. Deleting this folder also removes its contents from the cloud and other devices.");
    }
    if state == TickState::Pending {
        ui.small("Selection pending until the folder has been fully read.");
    }
    if state == TickState::IncludedByParent && !locked {
        ui.small("Included with the folder above. Untick to preserve this folder.");
    }
    let label = if candidate.approximate_size {
        "Estimated recoverable size (approximate)"
    } else {
        "Estimated recoverable size"
    };
    ui.label(format!(
        "{label}: {}",
        format_size(candidate.estimated_recoverable_bytes)
    ));
    if candidate.logical_size_differs || candidate.approximate_size {
        ui.small(format!(
            "Logical size: {}",
            format_size(candidate.logical_bytes)
        ));
    }
    match &candidate.evidence {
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
    }
    let reason = match candidate.preselection {
        BuildOutputPreselection::Eligible => "Matching project file and fully read folder",
        BuildOutputPreselection::ScanRoot => "The scan root is left for you to choose",
        BuildOutputPreselection::NameOnly => "No matching project file",
        BuildOutputPreselection::ProfileLocation => {
            "Contains the user profile or is inside its AppData or dot folders"
        }
        BuildOutputPreselection::UnknownProfile => "The user profile location is unavailable",
        BuildOutputPreselection::ProtectedLocation => "In or around a protected location",
        BuildOutputPreselection::SyncedLocation => "Synced location is left unticked",
        BuildOutputPreselection::ContainsDatabase => "Folder contains a database file",
        BuildOutputPreselection::ContainsToolManagedDisk => {
            "Folder contains a tool-managed disk and cannot be selected"
        }
        BuildOutputPreselection::Incomplete => "Folder has not been fully read",
    };
    ui.small(format!("Preselection: {reason}"));
    if !candidate.databases.is_empty()
        && candidate.preselection != BuildOutputPreselection::ContainsDatabase
    {
        ui.small("Also contains a database file.");
    }
    if let Some(block) = candidate.selection_block {
        ui.label(block.reason());
    }
}

fn with_build_output_indentation(
    ui: &mut egui::Ui,
    depth: usize,
    show: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 24.0);
        show(ui);
    });
}

fn show_progress(ui: &mut egui::Ui, progress: &ScanProgress) {
    ui.label(format!("Phase: {}", progress.phase.description()));
    ui.horizontal(|ui| {
        ui.label(format!("Visited: {}", progress.visited));
        ui.label(format!("Processed: {}", progress.processed));
    });
}

fn show_skipped_paths(ui: &mut egui::Ui, skipped_paths: &[SkippedPath]) {
    if !skipped_paths.is_empty() {
        ui.collapsing(format!("Skipped paths ({})", skipped_paths.len()), |ui| {
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| {
                    for skipped in skipped_paths {
                        ui.label(format!(
                            "{} — {}",
                            display_path(&skipped.path),
                            skipped.reason
                        ));
                    }
                });
        });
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
