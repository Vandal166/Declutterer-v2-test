# 07: Tick candidates and see recovery

**What to build:** I tick candidates and see an honest estimate of what I would get back, next to the drive's real free space. Nothing is removed yet.

**Blocked by:** 03 (Scan status); 06 (Build output candidates)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 23, 33-35, 84. Where older docs differ, the spec applies.

- [x] I can tick and untick candidates, including while the scan runs.
- [x] Ticking a parent includes its contents; ticking a child alone includes only the child. While a parent is ticked, its nested candidates show as included and cannot be unticked (ticket 20 adds that).
- [x] The selected estimate counts overlapping bytes once and hard-link aliases once.
- [x] A hard-linked file counts as recoverable only when all its names are selected.
- [x] An overview shows completeness, skipped count, candidate counts by class, selected recovery and actual volume free space, with free space kept separate from estimates.
- [x] Tests cover parent and child overlap, and a hard link with a name outside the selection.

## Comments

- Candidates are now listed while the scan runs. A mid-scan list is provisional: the Windows walker reports entries as directory reads finish, so a folder can appear, gain its project file, or turn out to be inside a build folder that has one. In the last case it leaves the list and its tick is dropped with it.
- Rows keep the order they were found in while the scan runs, so they do not move under the pointer, and sort largest first when it finishes.
- Free space is read when the scan starts and again when it finishes.
- Verified with Rust 1.101.0: `cargo test` on Linux, a type check for `x86_64-pc-windows-msvc`, and the core tests built for `x86_64-pc-windows-gnu` under Wine, where only the three `mklink /J` junction tests fail, as they did before this change. The window was checked by hand with the Linux build. Not yet run on Windows itself.
