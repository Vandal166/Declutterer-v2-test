# Declutterer v2 — walker check

This is a small, Windows-only, read-only benchmark for evaluating the dua-core
7.1.0 walker source. The byte-for-byte identical \`dua-core\` 0.2.0 registry
release declares the \`unstable\` feature needed to expose its Windows attribute
API.

## Run it on C:

Install Rust 1.88 or newer and the Windows MSVC build tools. From the repository
root, open PowerShell and run:

~~~powershell
cargo run --release -- C:\\
~~~

Use the same whole-drive scope in WizTree. Run both tools with the same Windows
account and elevation level. For NTFS, run WizTree as Administrator: its fast
scan reads the Master File Table (MFT) directly, and elevated mode is also
required for its hard-link detection. The walker uses directory traversal, so
the elapsed-time comparison is an end-to-end comparison of two different scan
methods, not a like-for-like measurement of the same algorithm. See the
[WizTree FAQ](https://diskanalyzer.com/faq) and
[WizTree overview](https://diskanalyzer.com/about).

Record each elapsed time from the same machine and session. In WizTree, compare
its **Allocated** value with the walker's allocated file-object size, and its
**Size** value with the walker's logical file-object size. Do not compare the
WizTree drive-level **Space Used** figure directly with the walker's file
totals: file totals do not include all NTFS filesystem metadata. Hard-link
allocated totals in WizTree are deduplicated when it is run as Administrator.

The program reports elapsed seconds, folder and file-path counts, unique
file-object count, logical and allocated file bytes, directory metadata bytes,
combined totals, hard-link aliases, skipped reparse points, and
cloud/recall-marked metadata.

To build a standalone executable:

~~~powershell
cargo build --release
.\target\release\walker-check.exe C:\\
~~~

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
cloud-marked directories are not traversed.

Compressed and sparse samples are reported only when matching files already
exist on the scanned drive. A missing sample is reported as "(none found on
this drive)"; the benchmark does not create fixtures on the scanned drive.

## Comparing the result

Compare like with like: the same drive, whole-drive scope, permission level,
and a reasonably quiet machine. Record the WizTree elapsed time next to the
walker elapsed time in
.scratch/declutterer-v2/issues/01-walker-check.md.

Allocated size is the primary storage figure; logical size is reported
separately. A hard-link group contributes one file object's sizes, not one
contribution per path. Counts and byte totals are based on entries for which
the walker supplied metadata; any metadata or enumeration errors are shown.

The walker check is an experiment, not a production dependency decision. Decide
whether to adopt dua-core only after reviewing the C: measurements and the
compressed-file, sparse-file, hard-link, junction, and cloud-metadata evidence.
