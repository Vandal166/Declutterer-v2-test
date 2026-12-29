# 03: Scan status

**What to build:** While a scan runs I can see what it is doing and stop it, and afterwards I know how complete the results are.

**Blocked by:** 02 (Scan a typed folder)

**Status:** complete

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 11, 12, 14-17. Where older docs differ, the spec applies.

- [x] The current phase and live visited, processed and skipped counts are shown.
- [x] A percentage is shown only when the total is reliably known.
- [x] Cancel stops the scan. Its results stay on screen, marked partial.
- [x] Inaccessible, locked or changing paths do not stop the scan. The result is marked partial, with skipped-path counts and reasons.
- [x] A scan that could read everything is marked complete. Links skipped by design do not make it partial.
- [x] Tests cover cancelling and a folder that cannot be read.

## Comments

Implemented in commits `a33d50a` and `9ef4d40`. The scanner reports phase and
live counts, records skipped paths and reasons while continuing through
readable siblings, and returns partial results after cancellation. The UI
shows complete or partial status; it omits percentage because the scan total
is not reliably known before traversal finishes. Intentional link skips do
not mark the scan partial.

Verified with `cargo test --workspace`.
