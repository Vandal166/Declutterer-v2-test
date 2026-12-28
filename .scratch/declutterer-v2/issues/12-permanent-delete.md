# 12: Permanently delete ticked build output

**What to build:** I permanently delete the build output I ticked, after two confirmations. Every item is checked again first, and I am told what happened to each.

**Blocked by:** 09 (Protected and locked locations); 10 (Synced and cloud-only files); 11 (Docker and WSL disks)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 64, 86, 89, 91, 92, 94-96, 98, 99, 102-104. Where older docs differ, the spec applies.

- [ ] Cleanup is available only once the scan has completed or been cancelled.
- [ ] I choose Permanently delete myself: it is never preselected, and cleanup never runs automatically.
- [ ] The first confirmation shows item count, estimated size and whether results are partial; names selected synced items and warns that deleting them reaches the cloud and other devices; warns that items cannot be restored from the Recycle Bin; and has a button that names the action.
- [ ] A second confirmation states that it cannot be undone. No secure-erasure claim is made.
- [ ] Before removal, each item's path, type and evidence (project file, database, cloud and sync status, protection) are re-checked and folder sizes refreshed. Anything that now fails a check it had appeared to pass is skipped, as is a folder that cannot be fully read.
- [ ] Links inside a removed folder are removed as links, never followed, and reported.
- [ ] A failure does not stop the batch. Each item ends as removed, partly removed (listing what is still there), skipped or failed.
- [ ] Results stay on screen with their outcomes, free space refreshes, and a rescan is offered but not started.
- [ ] Tests delete only inside temporary folders they create, and the harness fails any deletion attempted elsewhere.
- [ ] Tests show nothing is removed without a chosen mode and both confirmations, and cover a link whose target survives, a skip at revalidation and a partly removed folder.
