//! The cleanup controls: choosing a mode, the two confirmations, progress and
//! outcomes. What gets checked and removed is decided in `declutterer-core`.

use std::path::Path;

use declutterer_core::{
    CleanupEvent, CleanupHandle, CleanupMode, CleanupOutcome, CleanupReport, CleanupSummary,
    FinalConfirmation, FirstConfirmation, ItemOutcome, Leftover, RecycleBinStatus, Session,
    SystemEnvironment, display_path,
};
use eframe::egui;

use crate::format_size;

/// Where the cleanup of a finished scan stands.
#[derive(Default)]
pub enum Cleanup {
    /// Nothing is chosen until the user chooses it.
    #[default]
    NotStarted,
    First(FirstConfirmation),
    Final(FinalConfirmation),
    Running {
        handle: CleanupHandle,
        total: usize,
        outcomes: Vec<ItemOutcome>,
    },
    Done(Vec<ItemOutcome>),
}

/// What the user asked for with the controls under the overview.
pub enum CleanupRequest {
    Choose(CleanupMode),
    Rescan,
}

impl Cleanup {
    /// A confirmation is open or folders are being removed.
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::First(_) | Self::Final(_) | Self::Running { .. })
    }

    /// Folders are being removed or have been, so the ticks no longer
    /// describe what could be recovered.
    pub fn has_started(&self) -> bool {
        matches!(self, Self::Running { .. } | Self::Done(_))
    }

    pub fn outcome_of(&self, path: &Path) -> Option<&ItemOutcome> {
        match self {
            Self::Running { outcomes, .. } | Self::Done(outcomes) => {
                outcomes.iter().find(|item| item.path == path)
            }
            _ => None,
        }
    }

    /// Takes what the cleanup has sent since the last frame, without waiting.
    /// Returns the report once it has finished.
    pub fn receive(&mut self) -> Option<CleanupReport> {
        let Self::Running {
            handle, outcomes, ..
        } = self
        else {
            return None;
        };
        let mut report = None;
        for event in handle.try_iter() {
            match event {
                CleanupEvent::Item(outcome) => outcomes.push(outcome),
                CleanupEvent::Finished(finished) => report = Some(finished),
            }
        }
        let report = report?;
        *self = Self::Done(report.items.clone());
        Some(report)
    }

    /// The mode button before a cleanup, progress during it and the totals and
    /// rescan offer after it. `ticked` is how many folders would be removed.
    pub fn show_controls(
        &self,
        ui: &mut egui::Ui,
        ticked: usize,
        bin: &RecycleBinStatus,
    ) -> Option<CleanupRequest> {
        match self {
            Self::NotStarted | Self::First(_) | Self::Final(_) => {
                let mut request = None;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            ticked > 0 && matches!(bin, RecycleBinStatus::Available),
                            egui::Button::new("Move to Recycle Bin…"),
                        )
                        .clicked()
                    {
                        request = Some(CleanupRequest::Choose(CleanupMode::MoveToRecycleBin));
                    }
                    if ui
                        .add_enabled(ticked > 0, egui::Button::new("Permanently delete…"))
                        .clicked()
                    {
                        request = Some(CleanupRequest::Choose(CleanupMode::PermanentDelete));
                    }
                });
                if let RecycleBinStatus::Unavailable(reason) = bin {
                    ui.small(format!("Move to Recycle Bin unavailable. {reason}"));
                }
                request
            }
            Self::Running {
                total, outcomes, ..
            } => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Cleaning: {} of {} done",
                        outcomes.len(),
                        folders(*total)
                    ));
                });
                None
            }
            Self::Done(outcomes) => {
                ui.strong(totals(outcomes));
                ui.button("Rescan this folder")
                    .clicked()
                    .then_some(CleanupRequest::Rescan)
            }
        }
    }

    /// Shows whichever confirmation is open. Only its own button moves on.
    pub fn show_confirmation(
        self,
        ctx: &egui::Context,
        session: &Session<SystemEnvironment>,
    ) -> Self {
        match self {
            Self::First(first) => match first_dialog(ctx, first.summary()) {
                Some(true) => {
                    ctx.request_repaint();
                    if first.summary().mode == CleanupMode::MoveToRecycleBin {
                        let total = first.summary().items.len();
                        match first.confirm_recycle() {
                            Some(approved) => Self::Running {
                                total,
                                handle: session.clean_up(approved),
                                outcomes: Vec::new(),
                            },
                            None => Self::NotStarted,
                        }
                    } else {
                        Self::Final(first.confirm())
                    }
                }
                Some(false) => Self::NotStarted,
                None => Self::First(first),
            },
            Self::Final(last) => match final_dialog(ctx, last.summary()) {
                Some(true) => {
                    ctx.request_repaint();
                    Self::Running {
                        total: last.summary().items.len(),
                        handle: session.clean_up(last.confirm()),
                        outcomes: Vec::new(),
                    }
                }
                Some(false) => Self::NotStarted,
                None => Self::Final(last),
            },
            other => other,
        }
    }
}

/// `Some(true)` to go on, `Some(false)` to back out.
fn first_dialog(ctx: &egui::Context, summary: &CleanupSummary) -> Option<bool> {
    let count = folders(summary.items.len());
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::new("first-confirmation")).show(ctx, |ui| {
        ui.set_width(520.0);
        let recycle = summary.mode == CleanupMode::MoveToRecycleBin;
        if recycle {
            ui.heading(format!("Move {count} to Recycle Bin?"));
        } else {
            ui.heading(format!("Permanently delete {count}?"));
        }
        show_estimate(ui, summary);
        scrolling_list(ui, "items", 180.0, |ui| {
            for item in &summary.items {
                ui.label(display_path(&item.candidate.path));
                for kept in &item.preserved {
                    ui.small(format!("Keeps: {}", display_path(kept)));
                }
            }
        });
        if !summary.synced_items.is_empty() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "These are synced. Deleting them also deletes them from the cloud \
                 and your other devices:",
            );
            scrolling_list(ui, "synced", 80.0, |ui| {
                for path in &summary.synced_items {
                    ui.label(display_path(path));
                }
            });
        }
        if recycle {
            ui.strong("Items can be recovered from the Recycle Bin. Space comes back only after the bin is emptied.");
        } else {
            ui.strong("Deleted items cannot be restored from the Recycle Bin.");
        }
        ui.small("Each is checked again first, and skipped if it has changed.");
        ui.horizontal(|ui| {
            let action = if recycle { format!("Move {count} to Recycle Bin") } else { format!("Permanently delete {count}") };
            if ui.button(action).clicked() {
                answer = Some(true);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
        });
    });
    answer.or_else(|| modal.should_close().then_some(false))
}

fn final_dialog(ctx: &egui::Context, summary: &CleanupSummary) -> Option<bool> {
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::new("final-confirmation")).show(ctx, |ui| {
        ui.set_width(520.0);
        ui.heading("This cannot be undone");
        ui.label(format!(
            "{} will be permanently deleted.",
            folders(summary.items.len())
        ));
        show_estimate(ui, summary);
        // The action sits on the far side from the first dialog's, so that a
        // double-click there cannot give both confirmations.
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete permanently").clicked() {
                    answer = Some(true);
                }
            });
        });
    });
    answer.or_else(|| modal.should_close().then_some(false))
}

/// The size and completeness that both confirmations state.
fn show_estimate(ui: &mut egui::Ui, summary: &CleanupSummary) {
    let approximate = if summary.estimate.approximate_size {
        " (approximate)"
    } else {
        ""
    };
    let label = if summary.mode == CleanupMode::MoveToRecycleBin {
        "Estimated space reclaimable after emptying the Recycle Bin"
    } else {
        "Estimated size"
    };
    ui.label(format!(
        "{label}: {}{approximate}",
        format_size(summary.estimate.estimated_recoverable_bytes)
    ));
    if summary.partial_results {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Scan results are partial: some paths were not read.",
        );
    }
}

/// What happened to one item, for its row.
pub fn show_outcome(ui: &mut egui::Ui, item: &ItemOutcome) {
    let warning = ui.visuals().warn_fg_color;
    match &item.outcome {
        CleanupOutcome::Removed => {
            ui.strong("Outcome: removed");
        }
        CleanupOutcome::PartlyRemoved(remaining) => {
            ui.colored_label(warning, "Outcome: partly removed");
            show_leftovers(ui, remaining);
        }
        CleanupOutcome::Skipped(skip) => {
            ui.colored_label(warning, format!("Outcome: skipped. {skip}."));
        }
        CleanupOutcome::Failed(remaining) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Outcome: failed. Nothing was removed.",
            );
            show_leftovers(ui, remaining);
        }
    }
    if !matches!(item.outcome, CleanupOutcome::Skipped(_)) {
        for kept in &item.preserved {
            ui.small(format!("Kept, as you chose: {}", display_path(kept)));
        }
    }
    if !item.removed_links.is_empty() {
        let title = format!(
            "Links removed, what they point to untouched ({})",
            item.removed_links.len()
        );
        ui.collapsing(title, |ui| {
            scrolling_list(ui, "links", 120.0, |ui| {
                for path in &item.removed_links {
                    ui.label(display_path(path));
                }
            });
        });
    }
    if let Some(size) = item.checked_size {
        ui.small(format!(
            "Size when checked again: {}",
            format_size(size.estimated_recoverable_bytes)
        ));
    }
}

fn show_leftovers(ui: &mut egui::Ui, remaining: &[Leftover]) {
    egui::CollapsingHeader::new(format!("Still there ({})", remaining.len()))
        .default_open(true)
        .show(ui, |ui| {
            scrolling_list(ui, "leftovers", 120.0, |ui| {
                for left in remaining {
                    ui.label(format!("{}: {}", display_path(&left.path), left.reason));
                }
            });
        });
}

fn scrolling_list(
    ui: &mut egui::Ui,
    id: &str,
    max_height: f32,
    contents: impl FnOnce(&mut egui::Ui),
) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(max_height)
        .show(ui, contents);
}

fn folders(count: usize) -> String {
    match count {
        1 => "1 folder".into(),
        _ => format!("{count} folders"),
    }
}

fn totals(outcomes: &[ItemOutcome]) -> String {
    let count = |wanted: fn(&CleanupOutcome) -> bool| {
        outcomes.iter().filter(|o| wanted(&o.outcome)).count()
    };
    format!(
        "Cleanup finished. Removed: {} · Partly removed: {} · Skipped: {} · Failed: {}",
        count(|o| matches!(o, CleanupOutcome::Removed)),
        count(|o| matches!(o, CleanupOutcome::PartlyRemoved(_))),
        count(|o| matches!(o, CleanupOutcome::Skipped(_))),
        count(|o| matches!(o, CleanupOutcome::Failed(_))),
    )
}
