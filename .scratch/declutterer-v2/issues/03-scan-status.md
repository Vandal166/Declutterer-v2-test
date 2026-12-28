# 03: Scan status

**What to build:** While a scan runs I can see what it is doing and stop it, and afterwards I know how complete the results are.

**Blocked by:** 02 (Scan a typed folder)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 11, 12, 14-17. Where older docs differ, the spec applies.

- [ ] The current phase and live visited, processed and skipped counts are shown.
- [ ] A percentage is shown only when the total is reliably known.
- [ ] Cancel stops the scan. Its results stay on screen, marked partial.
- [ ] Inaccessible, locked or changing paths do not stop the scan. The result is marked partial, with skipped-path counts and reasons.
- [ ] A scan that could read everything is marked complete. Links skipped by design do not make it partial.
- [ ] Tests cover cancelling and a folder that cannot be read.
