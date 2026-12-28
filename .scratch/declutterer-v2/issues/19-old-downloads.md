# 19: Old downloads

**What to build:** I see what has been sitting in Downloads for more than 60 days and decide what goes.

**Blocked by:** 12 (Permanently delete ticked build output)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 49-52. Where older docs differ, the spec applies.

- [ ] Each direct child of the Downloads folder Windows reports (even if moved) is listed when more than 60 days old.
- [ ] Its date is the later of creation and modification. A folder takes its newest file's date, or its own dates if it has no files.
- [ ] Old downloads are never preselected. Installers and archives appear like any other item.
- [ ] Age is re-checked before removal; an item that is no longer old is skipped.
- [ ] Nested candidates appear under their old-download folder, and ticking the folder covers them. A nested build folder keeps its own preselection while the download around it stays unticked.
- [ ] A folder containing a cloud-only placeholder or a tool-managed disk cannot be ticked.
- [ ] Tests supply the clock and the Downloads folder.
