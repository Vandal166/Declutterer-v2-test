#[cfg(windows)]
mod app {
    use dua_core::{walk, Entry, FileAttributes, Options, Order};
    use std::{
        collections::{HashMap, HashSet},
        env,
        path::{Path, PathBuf},
        thread,
        time::Instant,
    };

    const MAX_SAMPLES: usize = 12;

    #[derive(Clone, Default)]
    struct FileSample {
        path: String,
        logical: u64,
        allocated: u64,
    }

    #[derive(Default)]
    struct Report {
        files: u64,
        folders: u64,
        unique_files: u64,
        files_without_id: u64,
        logical_bytes: u128,
        allocated_bytes: u128,
        directory_logical_bytes: u128,
        directory_allocated_bytes: u128,
        seen_directory_ids: HashSet<(u64, u64)>,
        seen_ids: HashMap<(u64, u64), PathBuf>,
        reported_link_groups: HashSet<(u64, u64)>,
        link_groups: u64,
        link_aliases: u64,
        skipped_links: u64,
        other_reparse_points: u64,
        cloud_entries: u64,
        cloud_file_paths: u64,
        metadata_errors: u64,
        metadata_missing: u64,
        enumeration_errors: u64,
        compressed_files: u64,
        sparse_files: u64,
        compressed_samples: Vec<FileSample>,
        sparse_samples: Vec<FileSample>,
        link_samples: Vec<String>,
        reparse_samples: Vec<String>,
        cloud_samples: Vec<String>,
        hard_link_samples: Vec<String>,
        metadata_error_samples: Vec<String>,
        enumeration_error_samples: Vec<String>,
    }

    impl Report {
        fn record_entry(&mut self, entry: &Entry) {
            let path = entry.path();

            // dua-core classifies Windows symbolic links and junctions as symlinks.
            if entry.file_type.is_symlink() {
                self.skipped_links += 1;
                push_sample(&mut self.link_samples, path.display().to_string());
                return;
            }

            if entry.file_type.is_dir() {
                // Includes the scan root and directories deliberately pruned from descent.
                self.folders += 1;
            }
            if entry.file_type.is_file() {
                // Count paths even when their metadata lookup subsequently fails.
                self.files += 1;
            }

            let metadata = match entry.metadata.as_ref() {
                Some(Ok(metadata)) => metadata,
                Some(Err(error)) => {
                    self.metadata_errors += 1;
                    push_sample(
                        &mut self.metadata_error_samples,
                        format!("{}: {error}", path.display()),
                    );
                    return;
                }
                None => {
                    self.metadata_missing += 1;
                    push_sample(
                        &mut self.metadata_error_samples,
                        format!("{}: walker returned no metadata", path.display()),
                    );
                    return;
                }
            };

            let attributes = metadata.file_attributes();

            if entry.file_type.is_dir() {
                let first_directory_name = metadata
                    .hard_link_id()
                    .is_none_or(|id| self.seen_directory_ids.insert(id));
                if first_directory_name {
                    self.directory_logical_bytes += u128::from(metadata.len());
                    self.directory_allocated_bytes += u128::from(metadata.allocated_size());
                }
            }

            if is_cloud_marked(attributes) {
                self.cloud_entries += 1;
                push_sample(&mut self.cloud_samples, path.display().to_string());
            }

            // Other reparse-point entries are reported; directories are pruned conservatively.
            if attributes.contains(FileAttributes::REPARSE_POINT) {
                self.other_reparse_points += 1;
                push_sample(&mut self.reparse_samples, path.display().to_string());
            }

            if !entry.file_type.is_file() {
                return;
            }

            if is_cloud_marked(attributes) {
                self.cloud_file_paths += 1;
            }

            // The same volume/file ID identifies names for one stored file. Count its
            // sizes once; keep a sample showing both names when an alias is found.
            if !self.is_first_name_for_file(metadata.hard_link_id(), &path) {
                return;
            }

            self.unique_files += 1;
            self.logical_bytes += u128::from(metadata.len());
            self.allocated_bytes += u128::from(metadata.allocated_size());

            let sample = FileSample {
                path: path.display().to_string(),
                logical: metadata.len(),
                allocated: metadata.allocated_size(),
            };
            if attributes.contains(FileAttributes::COMPRESSED) {
                self.compressed_files += 1;
                push_file_sample(&mut self.compressed_samples, &sample);
            }
            if attributes.contains(FileAttributes::SPARSE_FILE) {
                self.sparse_files += 1;
                push_file_sample(&mut self.sparse_samples, &sample);
            }
        }

        fn is_first_name_for_file(&mut self, id: Option<(u64, u64)>, path: &Path) -> bool {
            let Some(id) = id else {
                // Never merge entries when the filesystem did not provide a file ID.
                self.files_without_id += 1;
                return true;
            };

            if let Some(first_path) = self.seen_ids.get(&id) {
                self.link_aliases += 1;
                if self.reported_link_groups.insert(id) {
                    self.link_groups += 1;
                }
                if self.hard_link_samples.len() < MAX_SAMPLES {
                    self.hard_link_samples.push(format!(
                        "volume={} file-id={}: first='{}'; alias='{}'",
                        id.0,
                        id.1,
                        first_path.display(),
                        path.display()
                    ));
                }
                false
            } else {
                self.seen_ids.insert(id, path.to_path_buf());
                true
            }
        }

        fn record_walker_error(&mut self, error: &dua_core::Error) {
            self.enumeration_errors += 1;
            push_sample(
                &mut self.enumeration_error_samples,
                error.to_string(),
            );
        }

        fn print(&self, root: &Path, elapsed_seconds: f64, workers: usize) {
            println!();
            println!("=== dua-core 0.2.0 (7.1.0 source) walker check ===");
            println!("Root: {}", root.display());
            println!("Mode: read-only metadata traversal; no file contents opened");
            println!("Workers: {workers}");
            println!("Elapsed: {elapsed_seconds:.3} seconds");
            println!();
            println!("Folders visited (includes root): {}", self.folders);
            println!("File paths visited: {}", self.files);
            println!("Unique stored file objects counted: {}", self.unique_files);
            println!("Files without a usable file ID: {}", self.files_without_id);
            println!(
                "Logical size (unique file objects): {} bytes ({})",
                self.logical_bytes,
                format_bytes(self.logical_bytes)
            );
            println!(
                "Allocated size (unique file objects): {} bytes ({})",
                self.allocated_bytes,
                format_bytes(self.allocated_bytes)
            );
            println!(
                "Directory metadata size: logical={} | allocated={}",
                format_bytes(self.directory_logical_bytes),
                format_bytes(self.directory_allocated_bytes)
            );
            let total_logical = self.logical_bytes + self.directory_logical_bytes;
            let total_allocated = self.allocated_bytes + self.directory_allocated_bytes;
            println!(
                "Total including directory metadata: logical={} | allocated={}",
                format_bytes(total_logical),
                format_bytes(total_allocated)
            );
            println!(
                "Hard-link groups: {}; additional names: {}",
                self.link_groups, self.link_aliases
            );
            println!();
            println!("Symbolic links/junctions skipped: {}", self.skipped_links);
            println!(
                "Other reparse-point entries (directories not descended): {}",
                self.other_reparse_points
            );
            println!("Cloud/recall-marked entries (metadata only): {}", self.cloud_entries);
            println!("Cloud/recall-marked file paths: {}", self.cloud_file_paths);
            println!("Metadata errors: {}", self.metadata_errors);
            println!("Entries without metadata: {}", self.metadata_missing);
            println!("Directory enumeration errors: {}", self.enumeration_errors);
            println!();
            println!("Compressed files: {}", self.compressed_files);
            print_file_samples("Compressed file allocation samples", &self.compressed_samples);
            println!("Sparse files: {}", self.sparse_files);
            print_file_samples("Sparse file allocation samples", &self.sparse_samples);
            print_path_samples("Hard-link name pairs (same volume/file ID)", &self.hard_link_samples);
            print_path_samples("Symbolic links/junctions skipped", &self.link_samples);
            print_path_samples("Other reparse points pruned", &self.reparse_samples);
            print_path_samples("Cloud/recall-marked paths (never opened)", &self.cloud_samples);
            print_path_samples("Metadata errors", &self.metadata_error_samples);
            print_path_samples("Directory enumeration errors", &self.enumeration_error_samples);
            println!();
            println!("No report file was created. Copy this output if you want to keep it.");
        }
    }

    pub fn run() -> Result<(), String> {
        let mut args = env::args_os().skip(1);
        let Some(root_arg) = args.next() else {
            return Err(usage());
        };

        if root_arg == std::ffi::OsStr::new("--help")
            || root_arg == std::ffi::OsStr::new("-h")
        {
            println!("{}", usage());
            return Ok(());
        }
        if args.next().is_some() {
            return Err(usage());
        }

        let root = PathBuf::from(root_arg);
        let workers = thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);

        println!("Starting read-only walk of {}", root.display());
        println!("No file contents will be opened; results go to the console only.");

        let started = Instant::now();
        let mut report = Report::default();
        let walker = walk(
            &root,
            workers,
            Order::Completion,
            Options::default(),
            should_descend,
        );

        for item in walker {
            match item {
                Ok(entry) => report.record_entry(&entry),
                Err(error) => report.record_walker_error(&error),
            }
        }

        report.print(&root, started.elapsed().as_secs_f64(), workers);
        Ok(())
    }

    fn should_descend(entry: &Entry) -> bool {
        should_descend_with_metadata(
            entry.file_type.is_symlink(),
            entry
                .metadata
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .map(|metadata| metadata.file_attributes()),
        )
    }

    fn should_descend_with_metadata(
        is_link_or_junction: bool,
        attributes: Option<FileAttributes>,
    ) -> bool {
        if is_link_or_junction {
            return false;
        }
        // Fail closed when directory metadata is unavailable.
        let Some(attributes) = attributes else {
            return false;
        };

        !attributes.contains(FileAttributes::REPARSE_POINT)
            && !is_cloud_marked(attributes)
    }

    fn is_cloud_marked(attributes: FileAttributes) -> bool {
        attributes.contains(FileAttributes::OFFLINE)
            || attributes.contains(FileAttributes::RECALL_ON_OPEN)
            || attributes.contains(FileAttributes::RECALL_ON_DATA_ACCESS)
    }

    fn push_sample(samples: &mut Vec<String>, value: String) {
        if samples.len() < MAX_SAMPLES {
            samples.push(value);
        }
    }

    fn push_file_sample(samples: &mut Vec<FileSample>, sample: &FileSample) {
        if samples.len() < MAX_SAMPLES {
            samples.push(sample.clone());
        }
    }

    fn print_path_samples(title: &str, samples: &[String]) {
        println!();
        println!("{title}:");
        if samples.is_empty() {
            println!("  (none)");
            return;
        }
        for sample in samples {
            println!("  {sample}");
        }
        if samples.len() == MAX_SAMPLES {
            println!("  (showing the first {MAX_SAMPLES})");
        }
    }

    fn print_file_samples(title: &str, samples: &[FileSample]) {
        println!("{title}:");
        if samples.is_empty() {
            println!("  (none found on this drive)");
            return;
        }
        for sample in samples {
            println!(
                "  {} | logical={} | allocated={}",
                sample.path,
                format_bytes(u128::from(sample.logical)),
                format_bytes(u128::from(sample.allocated))
            );
        }
        if samples.len() == MAX_SAMPLES {
            println!("  (showing the first {MAX_SAMPLES})");
        }
    }

    fn format_bytes(bytes: u128) -> String {
        const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
        let mut value = bytes as f64;
        let mut unit = 0;
        while value >= 1024.0 && unit < UNITS.len() - 1 {
            value /= 1024.0;
            unit += 1;
        }
        format!("{value:.2} {}", UNITS[unit])
    }

    fn usage() -> String {
        "Usage: walker-check <drive-or-folder>\nExample: walker-check.exe C:\\\n\n\
         The program reads directory metadata only and prints the result to the console. \
         It does not create, change, move, or delete files."
            .to_string()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn cloud_recall_attributes_are_recognized_from_metadata() {
            assert!(is_cloud_marked(FileAttributes::OFFLINE));
            assert!(is_cloud_marked(FileAttributes::RECALL_ON_OPEN));
            assert!(is_cloud_marked(FileAttributes::RECALL_ON_DATA_ACCESS));
            assert!(!is_cloud_marked(FileAttributes::PINNED));
            assert!(!is_cloud_marked(FileAttributes::empty()));
        }

        #[test]
        fn only_normal_directories_are_descended_into() {
            assert!(should_descend_with_metadata(
                false,
                Some(FileAttributes::DIRECTORY)
            ));
            assert!(!should_descend_with_metadata(
                true,
                Some(FileAttributes::DIRECTORY)
            ));
            assert!(!should_descend_with_metadata(
                false,
                Some(FileAttributes::DIRECTORY | FileAttributes::REPARSE_POINT)
            ));
            assert!(!should_descend_with_metadata(
                false,
                Some(FileAttributes::DIRECTORY | FileAttributes::OFFLINE)
            ));
            assert!(!should_descend_with_metadata(false, None));
        }

        #[test]
        fn hard_link_names_share_one_file_identity() {
            let mut report = Report::default();
            let first = Path::new(r"C:\temp\first.bin");
            let second = Path::new(r"C:\temp\second.bin");

            assert!(report.is_first_name_for_file(Some((12, 34)), first));
            assert!(!report.is_first_name_for_file(Some((12, 34)), second));
            assert_eq!(report.link_groups, 1);
            assert_eq!(report.link_aliases, 1);
            assert_eq!(report.hard_link_samples.len(), 1);
            assert!(report.hard_link_samples[0].contains("first.bin"));
            assert!(report.hard_link_samples[0].contains("second.bin"));
        }

        #[test]
        fn missing_file_ids_do_not_cause_names_to_be_merged() {
            let mut report = Report::default();
            assert!(report.is_first_name_for_file(None, Path::new("one.bin")));
            assert!(report.is_first_name_for_file(None, Path::new("two.bin")));
            assert_eq!(report.files_without_id, 2);
            assert_eq!(report.link_aliases, 0);
        }
    }
}

#[cfg(windows)]
fn main() {
    if let Err(error) = app::run() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("walker-check is Windows-only because it inspects Windows filesystem attributes.");
    std::process::exit(1);
}
