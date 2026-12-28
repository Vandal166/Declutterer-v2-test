# 23: Folder selections inside duplicate groups

**What to build:** A duplicate group always shows which of its copies are already going with a ticked folder or download.

**Blocked by:** 19 (Old downloads); 22 (Review and tick duplicate copies)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 85. Where older docs differ, the spec applies.

- [ ] A name covered by any selected candidate (build output, cache or old download; folder or single file) shows as selected in its group, names that source and cannot be toggled there.
- [ ] Preselected folders count, so a group can open with copies already selected.
- [ ] A copy counts as selected only when all its names are, whether ticked or covered.
- [ ] Names inside a nested folder that is being kept are not covered.
- [ ] Estimates count covered bytes once.
- [ ] Tests cover a build folder, a single-file old download, a preselected folder and a copy with only one of two names covered.
