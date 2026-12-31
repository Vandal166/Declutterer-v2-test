# 10: Synced and cloud-only files

**What to build:** Cleanup cannot reach into my cloud storage by surprise, and scanning never downloads anything.

**Blocked by:** 08 (Preselect build output)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 63, 65, 66. Where older docs differ, the spec applies.

- [x] Sync roots (OneDrive and other providers) are recognized from Windows sync metadata.
- [x] Nothing in a recognized sync root is preselected.
- [x] Cloud-only placeholders are never offered as candidates, and their contents are never read.
- [x] A folder candidate containing a cloud-only placeholder cannot be selected, and says why.
- [x] Tests supply sync and cloud status through the session environment. Real detection is checked by hand in ticket 15.

## Comments

Windows sync roots and cloud-only placeholders are detected through the session environment. Cloud-only entries are skipped and containing folders are blocked. Sync roots are never preselected. Cancelled or unread folders remain blocked until a complete scan can verify them. Windows workspace checks and all 70 tests passed. Real provider detection remains for ticket 15.
