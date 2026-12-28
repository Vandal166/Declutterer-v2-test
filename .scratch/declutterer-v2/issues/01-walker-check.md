# 01: Walker check on a real disk

**What to build:** A small read-only program walks a drive with the proposed walker (dua-core 7.1.0), so I can decide whether to adopt it before the app depends on it. An agent can write and test the program; a person runs it on C: and compares it with WizTree.

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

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
uses `dua-core = 0.2.0` with the `unstable` feature because the byte-for-byte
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
cargo run --release -- 'C:\'
~~~

Compare that whole-drive run with WizTree on the same C: drive, under the same permissions. Do not redirect the output to a file on C:.

### C: measurement and adoption decision — pending human run

| Measurement | Walker check | WizTree |
| --- | --- | --- |
| Date / machine | Pending | Pending |
| Scope | C:\ (whole drive) | C:\ (whole drive) |
| Elapsed time | Pending | Pending |
| File count | Pending | Pending |
| Folder count | Pending | Pending |
| Allocated size | Pending | N/A / record WizTree figure if available |
| Logical size | Pending | N/A / record WizTree figure if available |

**Compressed file sample:** Pending — record path and logical/allocated sizes, or note that none were found.

**Sparse file sample:** Pending — record path and logical/allocated sizes, or note that none were found.

**Hard-link evidence:** Pending — record the reported group/alias counts and sample paths.

**Junction / reparse-point evidence:** Pending — record skipped/pruned counts and confirm a junction target was not traversed.

**Cloud evidence:** Pending — record cloud/recall-marked counts. The program must not download or open file contents.

**Read-only confirmation:** Pending — human run not yet performed.

**Adoption decision:** Pending C: and WizTree comparison. No recommendation to adopt or reject dua-core is made before those measurements are reviewed.
