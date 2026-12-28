# 28: Retry permission failures as administrator

**What to build:** I can finish items that needed administrator rights without losing my results.

**Blocked by:** 24 (Clean duplicates with the keeper check); 27 (Rescan as administrator)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 101. Where older docs differ, the spec applies.

- [ ] Items that failed, or were partly removed, for lack of permission offer a retry as administrator, only under the same user account and only when I choose it.
- [ ] One new confirmation comes first; for permanent deletion it says it cannot be undone.
- [ ] A short-lived elevated helper re-checks and retries only those items, applying the same rules as the first attempt, including the keeper check.
- [ ] Results stay on screen and their outcomes update.
- [ ] Tests cover which items are offered a retry, and that a retried item failing a check is skipped.
