# 05: Drive overview and folder browser

**What to build:** The app opens on my local drives, and I pick what to scan without leaving it.

**Blocked by:** 02 (Scan a typed folder)

**Status:** complete

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 2-4, 6. Where older docs differ, the spec applies.

- [x] The start screen lists local fixed and removable drives with capacity and free space. Mapped and network drives are not offered.
- [x] Each drive has separate actions to scan the entire drive or browse for a folder.
- [x] Folders are browsed inside the app, not with the operating system's picker, and the typed-path field stays available.
- [x] Every route leads to the pre-scan summary before anything is scanned.
- [x] Tests cover browsing to a fixture folder and refusing a network path.
