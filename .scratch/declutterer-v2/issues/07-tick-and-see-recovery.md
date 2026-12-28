# 07: Tick candidates and see recovery

**What to build:** I tick candidates and see an honest estimate of what I would get back, next to the drive's real free space. Nothing is removed yet.

**Blocked by:** 03 (Scan status); 06 (Build output candidates)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 23, 33-35, 84. Where older docs differ, the spec applies.

- [ ] I can tick and untick candidates, including while the scan runs.
- [ ] Ticking a parent includes its contents; ticking a child alone includes only the child. While a parent is ticked, its nested candidates show as included and cannot be unticked (ticket 20 adds that).
- [ ] The selected estimate counts overlapping bytes once and hard-link aliases once.
- [ ] A hard-linked file counts as recoverable only when all its names are selected.
- [ ] An overview shows completeness, skipped count, candidate counts by class, selected recovery and actual volume free space, with free space kept separate from estimates.
- [ ] Tests cover parent and child overlap, and a hard link with a name outside the selection.
