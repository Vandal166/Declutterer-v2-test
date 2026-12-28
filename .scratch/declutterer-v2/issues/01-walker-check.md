# 01: Walker check on a real disk

**What to build:** A small read-only program walks a drive with the proposed dua-core 7.1.0 source (using the published \`dua-core = 0.2.0\` package, whose source is byte-for-byte identical and exposes the required \`unstable\` feature), so I can decide whether to adopt it before the app depends on it. An agent can write and test the program; a person runs it on C: and compares it with WizTree.

**Blocked by:** None (can start immediately)

**Status:** awaiting-WizTree-comparison

**Spec:** .scratch/declutterer-v2/spec.md. Where older docs differ, the spec applies.

- [ ] The program only reads: it never writes, moves or deletes anything on the drive it walks.
- [ ] It reports total time, file and folder counts, and total allocated and logical size.
- [ ] A run over C: is recorded next to WizTree's time on the same drive.
- [ ] Allocated size is checked for a compressed file and a sparse file.
- [ ] Hard-linked names are identified as one file, junctions are not followed, and cloud files are identified without being downloaded.
- [ ] The findings and the decision on adopting the walker are recorded under Comments.

## Comments

### Implementation prepared

Added a Windows-only walker-check console program at the repository root. It
uses \`dua-core = 0.2.0\` with the \`unstable\` feature because the byte-for-byte
identical 7.1.0 source release does not declare that Cargo feature. This
exposes the Windows file-attribute API used by the spike.

- Uses the walker's native metadata for logical size, allocated size, volume/file IDs, Windows attributes, and entry types. Reports unique file-object sizes separately from directory metadata and includes both in a combined total.
- Counts hard-link aliases as one stored file when totaling sizes, while retaining a sample of the two names and shared file ID.
- Prunes symbolic links, junctions, all other reparse-point directories, and cloud/recall-marked directories before descent. Cloud/recall-marked entries are identified from metadata only; no file contents are opened.
- Prints compressed and sparse file samples when such files already exist on the scanned drive. It does not create test files.
- Prints results to the console only. It has no write, move, delete, report-file, or log-file operation.
- Added unit tests for cloud flags, conservative directory pruning, hard-link identity deduplication, and missing file IDs.

Build and run from PowerShell on Windows (Rust 1.88+):

~~~powershell
cargo run --release -- C:\\
~~~

Compare that whole-drive run with WizTree on the same C: drive, under the same
permissions and elevation level. For NTFS, elevated WizTree normally uses direct
MFT scanning and needs administrator rights to detect/deduplicate hard links;
the walker uses directory traversal. Treat the elapsed-time result as a
comparison of the tools' scan methods, not as the same algorithm measured twice.
Compare WizTree's **Allocated** with walker allocated file-object size and
WizTree's **Size** with walker logical file-object size. Do not compare WizTree's
drive-level **Space Used** directly with file totals because NTFS metadata is
not fully represented in those totals. Do not redirect walker output to a file
on C:.

### First C: run — WizTree comparison pending

The repository owner reports that a manual C: walker run completed. The raw
console output is intentionally not copied into this repository because it
contains local path and filesystem-identifier details. The run reported
directory-enumeration errors, so its totals are partial and should not be
treated as a complete-drive baseline. The owner should retain the original
output locally for reference.

| Measurement | Walker check | WizTree |
| --- | --- | --- |
| Date / machine | Recorded locally | Pending |
| Scope | C:\\ (whole drive) | C:\\ (whole drive) |
| Elapsed time | Recorded locally | Pending |
| File count | Recorded locally | Pending |
| Folder count | Recorded locally | Pending |
| Allocated size | Recorded locally | N/A / record WizTree figure if available |
| Logical size | Recorded locally | N/A / record WizTree figure if available |

**Compressed file sample:** Present in the local run output; paths and details
are not copied here.

**Sparse file sample:** Present in the local run output; paths and details are
not copied here.

**Hard-link evidence:** Present in the local run output; file IDs and sample
paths are not copied here.

**Junction / reparse-point evidence:** Counts and samples are in the local run
output; sample paths are not copied here.

**Cloud evidence:** Retain the local result. A zero count for the checked
OFFLINE/RECALL attributes would not prove the absence of all provider-specific
cloud placeholders.

**Read-only confirmation:** The owner reports completing the metadata-only
run. The tool does not open file contents or create/modify files.

**Adoption decision:** Pending a comparable WizTree run and review of the
partial-scan errors, allocation figures, and filesystem-behavior evidence.
