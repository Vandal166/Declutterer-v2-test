# 14: Recycle Bin tests in a disposable VM

**What to build:** Proof of what Windows itself does with the real Recycle Bin function, before the mode is trusted with real files.

**Blocked by:** 13 (Move to Recycle Bin)

**Status:** ready-for-human

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 88, 97. Where older docs differ, the spec applies.

- [ ] The tests run only in a disposable virtual machine, never on your own machine.
- [ ] First: an item too big for the Recycle Bin is not permanently deleted, and is reported as failed.
- [ ] A normal item moved to the bin can be restored from it.
- [ ] With the Recycle Bin turned off for a drive, the mode is disabled and nothing is deleted.
- [ ] Results are recorded under `## Comments`.
