# 13: Move to Recycle Bin

**What to build:** I can send ticked items to the Recycle Bin instead, and trust that this never turns into a permanent delete.

**Blocked by:** 12 (Permanently delete ticked build output)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 87, 88, 90, 97. Where older docs differ, the spec applies.

- [ ] Move to Recycle Bin is offered beside Permanently delete, with neither preselected.
- [ ] It takes one confirmation showing count, size, partial status and synced warnings, which says items can be recovered and that space comes back only after the bin is emptied.
- [ ] Its estimate is labelled as reclaimable after emptying the bin.
- [ ] Where a drive has no Recycle Bin, or it is turned off, the mode is disabled with the reason. Permanent delete stays available with both confirmations, still not preselected.
- [ ] A move that fails is reported and never becomes a permanent delete.
- [ ] The same re-checks, outcomes and link handling as permanent delete apply.
- [ ] The Recycle Bin call sits behind our own function (proposed: `trash` 5.4.2; versions before 5.4.1 could delete permanently).
- [ ] Ordinary tests use a fake Recycle Bin. Tests of the real function are written here but left out of an ordinary test run; ticket 14 runs them.
