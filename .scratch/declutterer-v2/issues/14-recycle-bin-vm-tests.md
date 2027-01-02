# 14: Recycle Bin tests in a disposable VM

**What to build:** Proof of what Windows itself does with the real Recycle Bin function, before the mode is trusted with real files.

**Blocked by:** 13 (Move to Recycle Bin)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 88, 97. Where older docs differ, the spec applies.

- [x] The tests run only in a disposable virtual machine, never on your own machine.
- [x] First: an item too big for the Recycle Bin is not permanently deleted, and is reported as failed.
- [x] A normal item moved to the bin can be restored from it.
- [x] With the Recycle Bin turned off for a drive, the mode is disabled and nothing is deleted.
- [x] Results are recorded under `## Comments`.

## Comments

Windows Sandbox proof completed on 2027-01-02. All three real-bin tests
passed in the disposable guest, in this order

- Oversized item with a 1 MB bin limit and a 16 MB fixture was reported as
  failed for its size. The fixture contents remained intact.
- A normal item was moved to the bin and restored with its contents intact.
- With recycling disabled for the guest drive, the mode was unavailable
  with the drive-disabled reason, and the fixture remained intact.

The runner is in `scripts/recycle-bin-vm`. It creates fixtures in the guest and
writes its report under `target/recycle-bin-vm`. The first launch exposed
Windows PowerShell 5 encoding and missing C runtime problems. The runner now
uses ASCII scripts and a statically linked test executable. The successful
guest run used the same tests and settings with the corrected launcher.

Workspace Clippy and tests passed. The ordinary test run passed 99 tests and
ignored the three real-bin tests as intended. No real-bin test ran on the host.
