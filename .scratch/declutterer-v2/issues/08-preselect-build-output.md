# 08: Preselect build output

**What to build:** Build output with strong evidence starts ticked, and anything doubtful is left for me to decide.

**Blocked by:** 07 (Tick candidates and see recovery)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 40-43, 55-57. Where older docs differ, the spec applies.

- [x] Build output is preselected only with its matching project file (listed in ticket 06).
- [x] Never preselected: name-only matches; anything under `%USERPROFILE%\AppData` or a dot-prefixed directory directly under `%USERPROFILE%`; a build folder with a `.db`, `.sqlite`, `.sqlite3` or `.mdf` file anywhere inside; other ambiguous candidates.
- [x] A folder is preselected only once it has been fully read. One that a cancelled or partial scan did not finish is not.
- [x] Preselection never changes anything I have ticked or unticked, or anything inside it.
- [x] A scan root offered as a candidate is unticked.
- [x] Tests cover every project file type, every exception including each database extension, a cancelled scan, and late preselection after a manual untick.

## Comments

Build output starts ticked after the scan finishes reading it and confirms a matching project file. Database files, profile AppData and dot folders, protected locations, scan roots, and unknown profile locations prevent preselection. Read failures leave affected folders unticked. Cancelled scans conservatively leave all automatic selections pending, since the walker does not report individual subtree completion. Manual choices and their subtrees are preserved across updates.
