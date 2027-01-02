# Declutterer v2

A disk cleanup tool for Windows, in early development. It opens on the local
fixed and removable drives with their capacity and free space. You can scan a
whole drive, browse to a folder inside the app, or type or paste a local path.
Each route shows a pre-scan summary before the scan starts. The app shows file
and folder counts and total (logical) size while it scans. You can tick the
build output folders it finds, during the scan or after it, to see an estimate
of what removing them would free, shown apart from the drive's actual free
space.

Once the scan has finished you can permanently delete the ticked folders. This
bypasses the Recycle Bin. The app asks you to confirm twice, checks each folder
again just before removing it and reports what happened to each one. It changes
nothing else, saves nothing between runs and sends nothing off the device. Only
the Windows build can delete; elsewhere every removal is refused.

## Run and test

Install Rust 1.101.0 or newer and the Windows MSVC build tools, then from the
repository root:

```powershell
cargo run --release -p declutterer
cargo test
```

Tests build their fixtures in temporary folders and touch nothing else. The
deletion tests run on a test machine that refuses any removal outside its own
temporary folder, and they fail if one is attempted.

- `crates/declutterer-core`: the UI-independent core. The window and the tests
  use the same session interface.
- `crates/declutterer`: the `egui` window.
- `spikes/walker-check`: the walker benchmark below.

# Walker check

This is a small, Windows-only, read-only benchmark for evaluating the dua-core
7.1.0 walker source. The byte-for-byte identical `dua-core` 0.2.0 registry
release declares the `unstable` feature needed to expose its Windows attribute
API.

## Run it on C:

Install Rust 1.101.0 or newer and the Windows MSVC build tools. Open PowerShell
**as Administrator**, change to the repository root, and run:

```powershell
cargo run --release -p walker-check -- C:\
```

Run WizTree as Administrator too, selecting the whole C: drive. On NTFS, its
high-speed scan reads the Master File Table (MFT) directly; administrator
rights are also required for hard-link detection. The walker instead performs
directory traversal. This is a practical comparison of two tools' end-to-end
scan times, not a comparison of the same scanning algorithm. See the
[WizTree FAQ](https://diskanalyzer.com/faq).

Run each tool three times, sequentially rather than concurrently, with no large
disk activity in between. Record all three times and compare the medians. Use
the same scope and elevation level every time. Note whether WizTree reports an
MFT scan; if it falls back to Windows API scanning, record that too.

## Compare the results

Use WizTree's **Allocated** total as the primary storage comparison against the
walker's **allocated size (unique file objects)**. Use WizTree's **Size** only
as a secondary logical-size reference: the walker deduplicates hard links for
both size totals, whereas WizTree specifically documents hard-link
deduplication for allocated totals. Therefore, logical totals may differ even
when both tools see the same paths.

Do not compare WizTree's drive-level **Space Used** directly with the walker's
file totals. WizTree notes that some NTFS metadata, such as directory indexes
and file security information, is not included in its file totals.

WizTree 4.19 also documents that per-file **Allocated** includes additional
named data streams. NTFS maintains allocation size separately for each stream.
The walker does not currently enumerate named streams individually, so confirm
that both tools include the same ADS data before treating allocated totals as
an exact comparison.

Compare file/folder counts as approximate coverage indicators, not exact
acceptance values. The walker prunes symbolic links, junctions, other reparse
point directories, and cloud/recall-marked directories. Its counts also depend
on successful metadata and directory enumeration; record every error count.
The latest three-run elevated C: trial had a walker median of 5.282 s versus
WizTree's 5.44 s median. The walker still reported 17 directory-enumeration
access-denied errors in each run, so its counts and totals remain a partial
view. Do not weaken ACLs or security controls to force a zero-error scan.

The program reports elapsed seconds, folder and file-path counts, unique
file-object count, logical and allocated file bytes, directory metadata bytes,
combined totals, hard-link aliases, skipped reparse points, and
cloud/recall-marked metadata. A zero OFFLINE/RECALL count is not proof that no
cloud placeholders exist: the current spike reports generic reparse-point
attributes but does not yet classify provider/cloud reparse tags.

To build a standalone executable:

```powershell
cargo build --release -p walker-check
.\target\release\walker-check.exe C:\
```

## Read-only boundary

The program only enumerates paths and asks dua-core for filesystem metadata.
It does not open file contents, create or change files, change attributes or
permissions, write logs, save a report, move files, or delete files. Output goes
to the console only. Do not redirect output to a file on the drive being scanned.

The walker uses Windows file IDs to count hard-linked names as one stored file
when summing sizes. Symbolic links and junctions reported as links are not
followed. Other reparse-point directories are also pruned conservatively.
Entries carrying OFFLINE, RECALL_ON_OPEN, or RECALL_ON_DATA_ACCESS are
reported as cloud/recall-marked; their contents are never opened, and
cloud-marked directories are not traversed. Underlying provider reparse tags
are not yet inspected, so cloud-specific detection remains a known limitation.

Compressed and sparse samples are reported only when matching files already
exist on the scanned drive. A missing sample is reported as "(none found on
this drive)"; the benchmark does not create fixtures on the scanned drive.

## Record the comparison

Record the WizTree version, scan date, Windows elevation level, whether MFT
scanning was used, and all three elapsed times in
.scratch/declutterer-v2/issues/01-walker-check.md. Record the walker error
counts beside its totals. Do not include private file paths, account names,
volume/file IDs, or security identifiers in public notes.

The walker check is an experiment, not a production dependency decision. Decide
whether to adopt dua-core only after reviewing the C: measurements and the
compressed-file, sparse-file, hard-link, junction, and cloud-metadata evidence.
