# 20: Keep a nested folder while cleaning its parent

**What to build:** I can clean a folder while keeping a nested candidate inside it, and see what survives before I confirm.

**Blocked by:** 19 (Old downloads)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 83, 93. Where older docs differ, the spec applies.

- [ ] Under a ticked parent I can untick a nested candidate to preserve that subtree, both in old downloads and in name-only matches.
- [ ] Cleanup removes the parent's other contents in the chosen mode, preserving the kept subtree and leaving the parent folder if needed.
- [ ] Estimates and outcomes describe the paths actually removed, counting overlapping bytes once.
- [ ] Confirmation shows the selected parent, the kept child, the affected-item count and space estimate, expandable to the exact affected and preserved paths.
- [ ] Tests show the kept subtree survives cleanup.
