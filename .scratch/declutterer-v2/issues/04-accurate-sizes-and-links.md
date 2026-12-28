# 04: Accurate sizes and links

**What to build:** Sizes match what is really on disk, and links never distort them or pull the scan outside the folder I chose.

**Blocked by:** 01 (Walker check on a real disk); 02 (Scan a typed folder)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 21, 22, 31, 32. Where older docs differ, the spec applies.

- [ ] The walker chosen in ticket 01 sits behind our own interface.
- [ ] Sizes are based on allocated size. Logical size appears in details when it differs.
- [ ] Where allocated size cannot be read, logical size is used and labelled approximate.
- [ ] Names of one underlying file (hard-link aliases) count once.
- [ ] Nested symlinks, junctions and mounted-folder reparse points are listed as skipped entries and not followed.
- [ ] I can explicitly choose a link's target as a scan root.
- [ ] Tests cover a junction, a hard-linked pair and a file whose allocated and logical sizes differ.
