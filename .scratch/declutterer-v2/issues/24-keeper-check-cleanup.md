# 24: Clean duplicates with the keeper check

**What to build:** I clean up the copies I ticked, and cannot lose the last one by accident.

**Blocked by:** 13 (Move to Recycle Bin); 23 (Folder selections inside duplicate groups)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 78, 80, 81. Where older docs differ, the spec applies.

- [ ] Ticked copies are now included in cleanup, in both modes, and each is re-hashed before removal.
- [ ] If any copy is meant to remain (at least one is not selected, protected ones included), a remaining copy is verified against the scan digest, through a name that is not being removed, before any selected copy goes. Other remaining copies are tried if needed.
- [ ] If none verifies, the group's selected copies are skipped, including the whole of any selected folder that covers one, with the reason.
- [ ] If every copy is selected, no check is needed.
- [ ] A copy that is ticked or covered is never counted as the one kept.
- [ ] The all-copies warning is repeated at confirmation.
- [ ] Tests cover a verified keeper, a changed keeper, a keeper that became cloud-only, a protected-only keeper, a hard-linked keeper, a covering folder skipped and an all-copy selection.
