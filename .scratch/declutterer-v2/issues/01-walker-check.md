# 01: Walker check on a real disk

**What to build:** A small read-only program walks a drive with the proposed dua-core 7.1.0 source (using the published `dua-core = 0.2.0` package, whose source is byte-for-byte identical and exposes the required `unstable` feature), so I can decide whether to adopt it before the app depends on it. An agent can write and test the program; a person runs it on C: and compares it with WizTree.

**Blocked by:** None (can start immediately)

**Status:** benchmark-complete; cloud-validation-and-adoption-review-open

**Spec:** .scratch/declutterer-v2/spec.md. Where older docs differ, the spec applies.

- [x] The program only reads: it never writes, moves or deletes anything on the drive it walks.
- [x] It reports total time, file and folder counts, and total allocated and logical size.
- [x] An elevated C: run and WizTree result are recorded below; completeness caveats remain.
- [x] Compressed and sparse file attributes and allocation samples were found.
- [x] Hard-linked names are identified as one file and junctions are not followed.
- [ ] Cloud placeholders are positively identified from provider reparse tags without downloading content; the current OFFLINE/RECALL flag check is insufficient.
- [x] The benchmark results and a provisional candidate decision are recorded below.
- [ ] The final production-adoption decision is pending cloud-tag coverage, allocation-accounting review, and partial-scan policy.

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

Build and run from an elevated PowerShell window on Windows (Rust 1.101.0+):

```powershell
cargo run --release -- C:\
```

Run WizTree as Administrator on the same whole C: drive. On NTFS, its
high-speed mode reads the MFT directly, and administrator rights are needed
for hard-link detection. The walker uses directory traversal, so compare
end-to-end tool timings rather than treating this as the same algorithm
measured twice. Run each tool multiple times sequentially for a stable timing
comparison. Compare WizTree **Allocated** with walker allocated size for unique
file objects. Treat WizTree **Size** as secondary: the walker deduplicates hard
links in both totals, while WizTree explicitly documents deduplication of hard
links for allocated totals. Do not compare WizTree's drive-level **Space Used**
directly with the walker file totals because some NTFS metadata is not
included in WizTree's file totals. See the [WizTree FAQ](https://diskanalyzer.com/faq).

### Elevated C: three-run benchmark and WizTree comparison

The repository owner supplied three elevated walker runs and three elevated
WizTree 4.19 x64 timing runs against the whole C: drive. All six runs were
elevated. The raw console output is deliberately not reproduced here: local
paths, account details, volume/file identifiers, and security identifiers are
excluded from this public issue.

**Elapsed time**

| Run        |        Walker |     WizTree |
| ---------- | ------------: | ----------: |
| 1          |       5.564 s |      5.42 s |
| 2          |       5.282 s |      5.44 s |
| 3          |       5.238 s |      5.63 s |
| **Median** |   **5.282 s** |  **5.44 s** |
| Range      | 5.238–5.564 s | 5.42–5.63 s |

The walker median is 0.158 s (about 2.9%) faster than WizTree's median in
these runs. This is near parity, not a statistically rigorous benchmark; the
tools use different scan methods and the sample size is small. WizTree's
specific MFT-versus-Windows-API scan mode was not separately confirmed in the
supplied timing output.

**Counts and size totals**

| Measurement                        |                       Walker (latest run) |                                        WizTree 4.19 |
| ---------------------------------- | ----------------------------------------: | --------------------------------------------------: |
| Elevation                          |                             Administrator |                                       Administrator |
| Scan method                        | Parallel directory traversal (12 workers) | MFT mode expected on NTFS; not separately confirmed |
| File paths / files                 |                                 1,266,163 |                                           1,267,323 |
| Folders                            |                                   251,435 |                                             256,533 |
| Total items                        |                                 1,517,598 |                                           1,523,856 |
| Logical size                       |        471,902,432,612 bytes (439.49 GiB) |                                  458.0 displayed GB |
| Allocated size                     |        472,448,717,808 bytes (440.00 GiB) |                                  445.6 displayed GB |
| Metadata errors / missing metadata |                                     0 / 0 |                                        Not reported |
| Directory enumeration errors       |                        17 (access denied) |                                        Not reported |

The later two walker runs were extremely consistent: 1,266,163 file paths and
251,435 folders in each; allocated size differed by less than 100 KiB between
those two runs. The first repeated run had minor live-filesystem count
variation (62 fewer file paths and 24 fewer folders), while the unique-file
and size totals remained effectively stable.

The WizTree 4.19 values are interpreted using the historical Windows-style
1024 divisor (displayed GB treated as GiB); verify the unit preference if
these figures are ever reproduced using a newer WizTree version. On that
basis, the latest walker allocated total is about 1.26% below WizTree and the
logical total about 4.04% below. These are comparison deltas, not proof that
either tool is wrong: enumeration scope, hard-link semantics, reparse
handling, protected directories, and allocation metadata may differ.

WizTree also reported 451.7 displayed GB of drive-level "Space Used". This is
not directly comparable with the walker's file allocation total because
some NTFS metadata is not represented as ordinary file totals.

One specific source of allocation-total mismatch deserves checking: WizTree
4.19's release notes say its per-file Allocated Size includes additional named
data streams attached to a file. NTFS gives each stream its own allocation
size. The current walker reports one allocation figure per enumerated file
entry and does not enumerate the file's named streams separately, so the two
figures may not have identical ADS coverage. This is a plausible contributor
to the 5.6 GiB gap, not a proven explanation.

### Metadata and filesystem observations

- The elevated walker run found 84 compressed files and 25 sparse files. Samples included files whose reported allocated size was lower than their logical size; the sparse and compressed attribute paths are therefore exercised on this drive. No sample paths are copied here.
- The walker identified 77,770 hard-link groups and 127,032 additional file-name aliases. The arithmetic is consistent: 1,266,100 file paths minus 1,139,068 unique file objects equals 127,032 aliases.
- It skipped 4,838 symbolic-link/junction entries and reported 82 other reparse-point entries.
- It found zero entries with the specific OFFLINE, RECALL_ON_OPEN, or RECALL_ON_DATA_ACCESS flags. This does **not** prove that no cloud placeholders exist. The supplied output includes reparse-point entries in cloud-sync areas, but only generic reparse-point information was collected; the underlying reparse tags were not recorded. Cloud-placeholder identification remains unverified.
- There were 17 directory-enumeration access-denied errors even when elevated. The scan is consequently still partial. Do not weaken ACLs or security controls just to make the benchmark report zero errors.
- The output label "Other reparse-point entries (directories not descended)" is too specific: the samples show that the counter can include non-directory reparse-point entries as well. The count is for reparse-point entries; directory entries are pruned from descent.

### Follow-up checks

1. Confirm whether WizTree reports MFT scanning; the three-run timing sample is now recorded above.
2. Compare the allocated size of the same compressed and sparse sample files in WizTree's file view.
3. Check NTFS alternate data streams (ADS): enumerate stream allocation sizes for a small representative set or export an ADS-aware aggregate. Determine whether the walker and WizTree include the same streams; this may explain part of the allocated-size difference.
4. Inspect the Windows reparse tags of the cloud-sync-area entries without opening file contents or triggering hydration. Add explicit cloud-tag classification before marking the cloud-file requirement complete.
5. Decide whether the remaining 17 protected-directory enumeration errors are acceptable for the intended application and ensure the UI/report will expose partial-scan status.

**Provisional adoption decision:** The implementation and performance benchmark portions of ticket 01 are complete. The three-run median is effectively at parity with WizTree, and hard-link, compressed-file, sparse-file, and junction behavior have useful real-drive evidence. Keep `dua-core = 0.2.0` as the leading walker candidate and proceed with integration work if desired. Do not mark the full production-walker acceptance complete yet: cloud reparse-tag detection is still unmet, the allocated-size/ADS discrepancy needs review, and the app must explicitly represent partial scans caused by protected-directory errors.
