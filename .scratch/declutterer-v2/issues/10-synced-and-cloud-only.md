# 10: Synced and cloud-only files

**What to build:** Cleanup cannot reach into my cloud storage by surprise, and scanning never downloads anything.

**Blocked by:** 08 (Preselect build output)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 63, 65, 66. Where older docs differ, the spec applies.

- [ ] Sync roots (OneDrive and other providers) are recognized from Windows sync metadata.
- [ ] Nothing in a recognized sync root is preselected.
- [ ] Cloud-only placeholders are never offered as candidates, and their contents are never read.
- [ ] A folder candidate containing a cloud-only placeholder cannot be selected, and says why.
- [ ] Tests supply sync and cloud status through the session environment. Real detection is checked by hand in ticket 15.
