# 04: Accurate sizes and links

**What to build:** Sizes match what is really on disk, and links never distort them or pull the scan outside the folder I chose.

**Blocked by:** 01 (Walker check on a real disk); 02 (Scan a typed folder)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 21, 22, 31, 32. Where older docs differ, the spec applies.

- [x] The walker chosen in ticket 01 sits behind our own interface.
- [x] Sizes are based on allocated size. Logical size appears in details when it differs.
- [x] Where allocated size cannot be read, logical size is used and labelled approximate.
- [x] Names of one underlying file (hard-link aliases) count once.
- [x] Nested symlinks, junctions and mounted-folder reparse points are listed as skipped entries and not followed.
- [x] I can explicitly choose a link's target as a scan root.
- [x] Tests cover a junction, a hard-linked pair and a file whose allocated and logical sizes differ.

## Comments

Implemented in the core through a private walker interface. Windows uses the
ticket 01 `dua-core` 0.2.0 candidate for allocated size and file identity, and
prunes reparse points before descending. Totals deduplicate hard-link names,
keep logical size as a detail, and mark logical-size fallback estimates as
approximate. The UI now labels the primary figure as allocated size.

Session tests cover a junction, selecting a link as the scan root, a hard-linked
pair and a sparse file with different allocated and logical sizes. A core test
covers the unavailable-allocation fallback.
