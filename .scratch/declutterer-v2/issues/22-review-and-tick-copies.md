# 22: Review and tick duplicate copies

**What to build:** I open a group, compare the copies and tick the ones I don't want, with nothing chosen for me.

**Blocked by:** 21 (Find exact duplicates)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 73-79. Where older docs differ, the spec applies.

- [ ] Each group is a compact row that expands to one row per stored file, showing its names and paths, size and last-modified time.
- [ ] Until I tick, groups show and sort by potential recovery if all selectable copies were removed, labelled as potential. After ticking, they show my selection's estimate.
- [ ] No copy is ticked by the app and no keeper is nominated.
- [ ] Copies are ticked one by one, with no select-by-folder action. Ticking a row selects all its names.
- [ ] Protected copies are shown with the reason they cannot be ticked. Opting into a protected root makes its copies tickable, except in the locked folders.
- [ ] Ticking every selectable copy warns that all selected copies will be removed and that protected or out-of-scope copies may remain.
- [ ] The overview keeps unticked duplicate potential apart from selected recovery.
- [ ] Cleanup leaves ticked copies alone until ticket 24.
