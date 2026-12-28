# 01: Walker check on a real disk

**What to build:** A small read-only program walks a drive with the proposed walker (`dua-core` 7.1.0), so I can decide whether to adopt it before the app depends on it. An agent can write and test the program; a person runs it on C: and compares it with WizTree.

**Blocked by:** None (can start immediately)

**Status:** ready-for-human

**Spec:** `.scratch/declutterer-v2/spec.md`. Where older docs differ, the spec applies.

- [ ] The program only reads: it never writes, moves or deletes anything on the drive it walks.
- [ ] It reports total time, file and folder counts, and total allocated and logical size.
- [ ] A run over C: is recorded next to WizTree's time on the same drive.
- [ ] Allocated size is checked for a compressed file and a sparse file.
- [ ] Hard-linked names are identified as one file, junctions are not followed, and cloud files are identified without being downloaded.
- [ ] The findings and the decision on adopting the walker are recorded under `## Comments`.
