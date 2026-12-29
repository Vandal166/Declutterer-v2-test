use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

/// Shortest gap between two progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// What has been counted so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: u64,
    /// Folders inside the scanned folder, not counting itself.
    pub folders: u64,
    /// Logical size of the files.
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanEvent {
    /// Running totals while the scan goes on.
    Progress(Totals),
    /// The final totals. Always the last event.
    Finished(Totals),
}

pub(crate) fn start(root: PathBuf) -> Receiver<ScanEvent> {
    let (events, receiver) = mpsc::channel();
    thread::spawn(move || walk(root, &events));
    receiver
}

fn walk(root: PathBuf, events: &Sender<ScanEvent>) {
    let mut totals = Totals::default();
    let mut last_progress: Option<Instant> = None;
    let mut pending = vec![root];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.map_while(Result::ok) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Symlinks, junctions and mounted folders: neither followed nor counted.
            // Other reparse points, such as cloud folders, are ordinary entries here.
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                totals.folders += 1;
                pending.push(entry.path());
            } else {
                totals.files += 1;
                totals.bytes += entry.metadata().map_or(0, |metadata| metadata.len());
            }
            if last_progress.is_none_or(|sent| sent.elapsed() >= PROGRESS_INTERVAL) {
                // A dropped receiver means nobody is listening any more.
                if events.send(ScanEvent::Progress(totals)).is_err() {
                    return;
                }
                last_progress = Some(Instant::now());
            }
        }
    }
    let _ = events.send(ScanEvent::Finished(totals));
}
