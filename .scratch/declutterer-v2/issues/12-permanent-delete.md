# 12: Permanently delete ticked build output

**What to build:** I permanently delete the build output I ticked, after two confirmations. Every item is checked again first, and I am told what happened to each.

**Blocked by:** 09 (Protected and locked locations); 10 (Synced and cloud-only files); 11 (Docker and WSL disks)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 64, 86, 89, 91, 92, 94-96, 98, 99, 102-104. Where older docs differ, the spec applies.

- [x] Cleanup is available only once the scan has completed or been cancelled.
- [x] I choose Permanently delete myself: it is never preselected, and cleanup never runs automatically.
- [x] The first confirmation shows item count, estimated size and whether results are partial; names selected synced items and warns that deleting them reaches the cloud and other devices; warns that items cannot be restored from the Recycle Bin; and has a button that names the action.
- [x] A second confirmation states that it cannot be undone. No secure-erasure claim is made.
- [x] Before removal, each item's path, type and evidence (project file, database, cloud and sync status, protection) are re-checked and folder sizes refreshed. Anything that now fails a check it had appeared to pass is skipped, as is a folder that cannot be fully read.
- [x] Links inside a removed folder are removed as links, never followed, and reported.
- [x] A failure does not stop the batch. Each item ends as removed, partly removed (listing what is still there), skipped or failed.
- [x] Results stay on screen with their outcomes, free space refreshes, and a rescan is offered but not started.
- [x] Tests delete only inside temporary folders they create, and the harness fails any deletion attempted elsewhere.
- [x] Tests show nothing is removed without a chosen mode and both confirmations, and cover a link whose target survives, a skip at revalidation and a partly removed folder.

## Comments

Permanent deletion is in, through the core session: `request_cleanup`, two `confirm` calls, then `clean_up`. `removal.rs` is the only code that deletes.

- `Environment::permits_removal` is asked before every removal and refuses by default. Only the Windows `SystemEnvironment` opts in.
- While a folder's contents are removed, its handle is held without write or delete sharing, so it cannot be renamed or swapped for a junction.
- A nested folder unticked inside a ticked one is kept, and the first confirmation lists it. The fuller summary is still ticket 20.
- After a cleanup the ticks are locked until a rescan.
- A cancelled scan still leaves every folder unselectable (the rule from ticket 10), so in practice only a completed scan can be cleaned.
- Not built here: Move to Recycle Bin (13) and Stop (16). Closing the window during a cleanup ends it with no report.

Verification: `cargo test` on Linux, clippy for `x86_64-pc-windows-msvc`, and the core test binaries compiled and linked for `x86_64-pc-windows-gnu`. The window was checked by hand with the Linux build, which refuses every removal. The Windows removal code and the Windows-only tests have not been run.
