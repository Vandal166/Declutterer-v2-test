//! The desktop window. It shows what the core reports; scanning, and the rules
//! about what may be scanned, live in `declutterer-core`.

// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{path::PathBuf, time::Duration};

use declutterer_core::{
    Refusal, ScanEvent, ScanHandle, ScanPlan, ScanProgress, ScanResult, ScanStatus, Session,
    SystemEnvironment, Totals,
};
use eframe::egui;

/// How often the window redraws while a scan runs.
const REFRESH: Duration = Duration::from_millis(100);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([600.0, 300.0]),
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
    typed: String,
    stage: Stage,
}

enum Stage {
    /// Waiting for a folder to check.
    Choosing,
    Refused(Refusal),
    /// The summary is on screen and nothing has been scanned.
    Summary(ScanPlan),
    Scanning {
        folder: PathBuf,
        scan: ScanHandle,
        progress: ScanProgress,
        cancel_requested: bool,
    },
    Finished {
        folder: PathBuf,
        result: ScanResult,
    },
}

impl App {
    fn new() -> Self {
        Self {
            session: Session::new(SystemEnvironment),
            typed: String::new(),
            stage: Stage::Choosing,
        }
    }

    /// Takes whatever the scan has sent since the last frame, without waiting.
    fn receive_scan_events(&mut self, ctx: &egui::Context) {
        let Stage::Scanning {
            folder,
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
            let folder = std::mem::take(folder);
            self.stage = Stage::Finished { folder, result };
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
        match &mut self.stage {
            Stage::Choosing => {}
            Stage::Refused(refusal) => {
                ui.colored_label(ui.visuals().error_fg_color, refusal.to_string());
            }
            Stage::Summary(plan) => {
                ui.strong("Before you scan");
                ui.label(format!("Folder: {}", plan.folder().display()));
                ui.label("Hidden files and folders are included.");
                ui.label("Links inside it are skipped: symlinks, junctions and mounted folders.");
                ui.label("The scan uses your current permissions.");
                if ui.button("Start scan").clicked() {
                    self.stage = Stage::Scanning {
                        folder: plan.folder().to_path_buf(),
                        scan: self.session.start(plan),
                        progress: ScanProgress::default(),
                        cancel_requested: false,
                    };
                    ui.ctx().request_repaint();
                }
            }
            Stage::Scanning {
                folder,
                scan,
                progress,
                cancel_requested,
            } => {
                ui.strong(format!("Scanning {}", folder.display()));
                show_progress(ui, progress);
                if *cancel_requested {
                    ui.label("Stopping scan…");
                } else if ui.button("Cancel scan").clicked() {
                    scan.cancel();
                    *cancel_requested = true;
                }
            }
            Stage::Finished { folder, result } => {
                ui.strong(format!("Finished scanning {}", folder.display()));
                show_totals(ui, &result.progress.totals);
                show_scan_status(ui, result);
            }
        }
    }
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
