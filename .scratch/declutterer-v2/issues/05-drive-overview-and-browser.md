# 05: Drive overview and folder browser

**What to build:** The app opens on my local drives, and I pick what to scan without leaving it.

**Blocked by:** 02 (Scan a typed folder)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 2-4, 6. Where older docs differ, the spec applies.

- [ ] The start screen lists local fixed and removable drives with capacity and free space. Mapped and network drives are not offered.
- [ ] Each drive has separate actions to scan the entire drive or browse for a folder.
- [ ] Folders are browsed inside the app, not with the operating system's picker, and the typed-path field stays available.
- [ ] Every route leads to the pre-scan summary before anything is scanned.
- [ ] Tests cover browsing to a fixture folder and refusing a network path.
