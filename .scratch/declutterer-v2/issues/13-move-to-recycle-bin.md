# 13: Move to Recycle Bin

**What to build:** I can send ticked items to the Recycle Bin instead, and trust that this never turns into a permanent delete.

**Blocked by:** 12 (Permanently delete ticked build output)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 87, 88, 90, 97. Where older docs differ, the spec applies.

- [x] Move to Recycle Bin is offered beside Permanently delete, with neither preselected.
- [x] It takes one confirmation showing count, size, partial status and synced warnings, which says items can be recovered and that space comes back only after the bin is emptied.
- [x] Its estimate is labelled as reclaimable after emptying the bin.
- [x] Where a drive has no Recycle Bin, or it is turned off, the mode is disabled with the reason. Permanent delete stays available with both confirmations, still not preselected.
- [x] A move that fails is reported and never becomes a permanent delete.
- [x] The same re-checks, outcomes and link handling as permanent delete apply.
- [x] The Recycle Bin call sits behind our own function (pinned to `trash` 5.4.2).
- [x] Ordinary tests use a fake Recycle Bin. Tests of the real function are written here but left out of an ordinary test run; ticket 14 runs them.

## Comments

Implemented on `13-move-to-recycle-bin`, based on `12-permanent-delete`.
The Windows adapter checks volume settings and uses the pinned recycle-only
operation. The session revalidates availability before cleanup and never
falls back to permanent deletion.

Verification passed with `cargo test --locked` and
`cargo clippy --workspace --all-targets --locked -- -D warnings`.
The two real-bin tests remain ignored and were not run on this machine.
