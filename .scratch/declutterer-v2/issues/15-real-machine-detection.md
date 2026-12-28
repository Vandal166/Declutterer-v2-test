# 15: Real-machine detection check

**What to build:** A read-only check that the app recognizes the real things its tests can only fake. This ticket was added in the breakdown: the spec notes that its test seams do not exercise real sync detection.

**Blocked by:** 13 (Move to Recycle Bin)

**Status:** ready-for-human

**Spec:** `.scratch/declutterer-v2/spec.md`. Where older docs differ, the spec applies.

- [ ] Nothing is cleaned during this check.
- [ ] A real OneDrive folder is recognized as a sync root, and nothing in it is preselected.
- [ ] A folder containing cloud-only files cannot be ticked, and the scan downloads nothing.
- [ ] Installed Docker and WSL disks are shown with their sizes.
- [ ] On a drive with no Recycle Bin (a USB stick, for example), the cleanup choice shows Move to Recycle Bin disabled. Do not confirm anything.
- [ ] Scanning C: surfaces no candidates under Windows, Program Files, ProgramData or the protected per-user folders.
- [ ] Results are recorded under `## Comments`. Anything missed is fixed before cleanup is used on real files.
