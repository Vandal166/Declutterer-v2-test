# Spec: guided disk cleanup tool (Declutterer v2), v1

Status: ready-for-agent

> Q1 to Q25 are settled (logged under Comments) and no questions are open. The source docs do not reflect those answers yet; where they differ, this spec applies. **Proposed** marks items the repo lists as proposed, not settled.

Built from `CONTEXT.md`, `docs/design.md`, `docs/declutterer-v2-decisions.md` (draft 9) and `AGENTS.md` at commit `a7aec0e`, plus the answers below. "Disk cleanup tool" is a working description; the app name is undecided.

## Problem Statement

Six years of clutter have built up on my ~500 GB NVMe disk and I want the space back. I need to see what is taking the space, what could go and why, and remove it without losing anything I still need. Mistakes are costly: some folders look disposable but belong to installed apps, synced cloud storage, version control or a database, and permanent deletion cannot be undone.

The old Declutterer does not serve this well. It is slow, its size walk follows junctions, and (found by reading the code, not tested) its Recycle Bin option can delete permanently without asking.

## Solution

A new Rust desktop app for Windows, shipped as a portable ZIP and built around a **guided cleanup session**. I choose one local folder or drive, check a short summary and start the scan. Results appear as it runs: a **sunburst view** of folder sizes for context, and a grouped list of **cleanup candidates**, each with its evidence and estimated recoverable space. Only strongly evidenced caches and build output are preselected. I choose Recycle Bin or permanent deletion, confirm, and get a **cleanup outcome** for every item. Nothing is kept between runs and nothing leaves my device.

## User Stories

### Choosing what to scan

1. As a user, I want to run the app from an unzipped folder, so that I can use it without installing it.
2. As a user, I want to start on an overview of local drives with capacity and free space, so that I can see which drive needs attention.
3. As a user, I want separate actions on each drive to scan all of it or browse for a folder, so that choosing the scope is direct.
4. As a user, I want to browse folders inside the app and pick one, so that I can limit the scan to what I care about.
5. As a user, I want to type or paste a local path, so that I can jump to a known folder.
6. As a user, I want to scan removable as well as fixed volumes, so that I can clean external drives.
7. As a user, I want mapped and network shares excluded, so that a scan stays on local volumes.
8. As a user, I want a pre-scan summary (selected path, hidden entries included, nested links skipped, current permissions), so that I know what will be looked at.
9. As a user, I want the scan to start only when I activate it, so that picking a folder does nothing by itself.

### Scanning

10. As a user, I want results to appear progressively, so that I can review before a long scan ends.
11. As a user, I want to see the current phase and live visited, processed and skipped counts, so that I know it is working.
12. As a user, I want a percentage only when the total is reliably known, so that I am not misled.
13. As a user, I want the interface to stay responsive during a scan, so that I can keep reviewing.
14. As a user, I want to cancel a scan, so that I can stop a slow or wrongly scoped one.
15. As a user, I want results clearly marked complete or partial, so that I know how far to trust them.
16. As a user, I want the scan to continue past inaccessible, locked or changing paths, so that one bad folder does not end it.
17. As a user, I want skipped-path counts and reasons, so that I know what is missing.
18. As a user, I want an offer to restart as administrator, under my own account, when paths were inaccessible, so that I get a fuller, fresh scan of the same root.
19. As a user, I want the app to run with my own permissions and never elevate by itself, so that elevation is my choice.
20. As a user, I want hidden files and folders included, so that hidden clutter is not missed.
21. As a user, I want nested symlinks, junctions and mounted folders listed as skipped and not followed, so that the scan stays in scope.
22. As a user, I want to select a link's target explicitly, so that I can still scan it when I mean to.

### Understanding the results

23. As a user, I want an overview of completeness, skipped count, candidates per class, selected recovery and actual free space, so that I know where to start.
24. As a user, I want a navigable sunburst view of folder sizes, so that I can see where space goes.
25. As a user, I want candidates listed separately in sections (exact duplicates, build output, caches, old downloads), so that I can review like with like.
26. As a user, I want each section sorted by estimated recovery, largest first, so that the biggest wins come first.
27. As a user, I want to search by name or path, so that I can find a specific item.
28. As a user, I want to filter by class and selection status, so that I can check what I have ticked.
29. As a user, I want each candidate to show its class, concrete evidence and recoverable size, so that I can judge it.
30. As a user, I want no opaque junk scores, so that every suggestion can be explained.
31. As a user, I want estimates based on allocated size, with logical size in details when it differs, so that they reflect what I would get back.
32. As a user, I want a clearly labelled fallback to logical size when allocated size is unavailable, so that I know a figure is approximate.
33. As a user, I want overlapping candidates and hard-link aliases counted once, so that totals are not inflated.
34. As a user, I want a hard-linked file counted as recoverable only when all its names are selected, so that I do not expect space that will not return (this matters for pnpm).
35. As a user, I want actual volume free space shown separately from estimates, so that I do not mistake potential for fact.

### Candidate classes

36. As a developer, I want `target`, `bin`/`obj`, `node_modules` and `.venv` folders surfaced, with or without a project file, so that I can reclaim space from projects.
37. As a developer, I want no separate build or cache candidates listed inside a cache, or inside a build folder that has its project file, so that I do not delete part of a dependency.
38. As a developer, I want matches by name alone still searched inside, so that an ordinary folder called `target` or `bin` does not hide real build folders.
39. As a developer, I want the scan root itself offered, unticked, when it is a build folder or cache, so that I can clean the folder I chose to inspect.
40. As a developer, I want build output preselected only beside its matching project file, so that look-alike folders are not ticked.
41. As a developer, I want a match by name alone, with no project file, left unticked, so that I can decide.
42. As a developer, I want build output under AppData or a profile dot-folder left unticked, so that tools I rely on keep working.
43. As a developer, I want a build folder with a database file (`.db`, `.sqlite`, `.sqlite3`, `.mdf`) anywhere inside left unticked, so that I do not lose data.
44. As a developer, I want npm, pip, NuGet and Cargo registry caches surfaced, so that I can clear data that can be fetched again.
45. As a developer, I want NuGet's `global-packages` listed but unticked, so that my projects are not made to restore again by default.
46. As a developer, I want a cache preselected only when its exact path is confirmed by environment variables, config files or the documented default, so that a broad folder is never treated as disposable.
47. As a developer, I want a leftover default cache folder shown unticked, so that I decide about folders a tool no longer uses.
48. As a user, I want cache paths found without running the tools, so that looking for caches never reaches the network.
49. As a user, I want items directly inside my Downloads folder, wherever Windows says it is, listed once more than 60 days old, so that I can clear forgotten files.
50. As a user, I want a downloaded folder's age taken from its newest file, or from its own dates if it has none, so that a folder still in use is not called old.
51. As a user, I want old downloads never preselected, so that nothing personal is ticked for me.
52. As a user, I want old installers and archives in Downloads listed as old downloads, so that they are covered without installer detection.
53. As a user, I want to see the Docker and WSL disks on the drive I am scanning, with the commands that shrink them, so that I can reclaim that space myself.
54. As a user, I want those disks never selected or removed, and a folder containing one non-selectable with the reason, so that the app cannot damage them.
55. As a user, I want preselection only on strong, explainable evidence, and still my approval, so that nothing is removed on the app's judgment alone.
56. As a user, I want a folder preselected only once it has been read in full, so that unseen files cannot make its evidence wrong.
57. As a user, I want late preselection never to change what I have ticked or unticked, so that something I chose to keep stays kept.

### Protected and synced locations

58. As a user, I want Windows, Program Files, ProgramData and installed-app folders counted in sizes but surfacing no candidates in a broader scan, so that I do not break my system.
59. As a user, I want to opt in only by choosing a protected root itself as the scan root, not a folder inside it, so that unlocking is deliberate.
60. As a user, I want nothing preselected inside a protected location even after opting in, so that no default breaks an installed app.
61. As a user, I want `C:\Windows\Installer` and `C:\ProgramData\Package Cache` locked whatever I scan, so that I cannot damage installed software.
62. As a user, I want per-user app installs, editor extension folders and global npm protected like other installed apps, so that they keep working.
63. As a user, I want candidates in recognized sync roots never preselected, so that I do not remove cloud copies by accident.
64. As a user, I want the confirmation to name selected synced items and warn that deletion reaches the cloud and other devices, so that I understand the effect.
65. As a user, I want cloud-only placeholders never offered or read, so that scanning downloads nothing and they are not put up for deletion.
66. As a user, I want a folder containing cloud-only placeholders to be non-selectable, with the reason, so that cleaning it cannot delete them from the cloud.

### Exact duplicates

67. As a user, I want identical files found even when names or locations differ, so that I find real duplicates.
68. As a user, I want duplicates confirmed by a full content hash, so that names or sizes alone never count.
69. As a user, I want empty files left out of duplicate groups, so that removing them cannot break a project.
70. As a user, I want files that changed or could not be read shown as unconfirmed with a reason, so that nothing unverified is called a duplicate.
71. As a user, I want each stored file shown as one row listing its hard-link names, so that I am not promised space that is not there.
72. As a user, I want files in `.git`, `.hg` and `.svn` never offered as duplicates, so that repositories stay intact.
73. As a user, I want each duplicate group as a compact expandable row with copy count and file size, so that I can get through many groups.
74. As a user, I want each copy's path, size and last-modified time, so that I can choose between them.
75. As a user, I want groups sorted by potential recovery, labelled as potential, then showing my selection's estimate once I tick, so that the two are not confused.
76. As a user, I want the app to tick no copy directly and nominate no keeper, so that the choice is mine.
77. As a user, I want to tick copies one by one, with no folder-wide action across groups, so that I do not remove many copies by mistake.
78. As a user, I want to be able to tick every selectable copy, with a warning repeated at confirmation, so that I can remove every copy I am able to.
79. As a user, I want protected copies shown but not selectable, with an explanation, so that I know they exist.
80. As a user, I want a copy that is meant to remain, protected ones included, verified before any other is removed, so that I do not lose my last copy by accident.
81. As a user, I want a selected folder skipped whole, with the reason, when it covers a selected copy and no copy meant to remain can be verified, so that it cannot take the last copy with it.

### Selecting

82. As a user, I want a nested candidate shown once, under its parent and tagged with its class, so that I can see what a selection covers.
83. As a user, I want selecting a parent to include its contents while letting me deselect a nested candidate, so that I can preserve part of it.
84. As a user, I want selecting a child to include only that child, so that I can clean narrowly.
85. As a user, I want a copy covered by a selected cache, build folder or old download shown as selected through it in its duplicate group, with no conflicting toggle, so that the views agree.
86. As a user, I want to review and select during a scan but clean only after it completes or is cancelled, so that cleanup does not race the scan.

### Confirming and cleaning

87. As a user, I want Recycle Bin and permanent delete offered with neither preselected, even if only one is available, so that the method is deliberate.
88. As a user, I want Move to Recycle Bin disabled, with the reason, where there is no Recycle Bin or it is turned off, so that I never think something is recoverable when it is not.
89. As a user, I want confirmations to show item count, estimated size and partial status, so that I know what I am approving.
90. As a user, I want the Recycle Bin confirmation to say items are recoverable and space returns only after the bin is emptied, so that my expectations are right.
91. As a user, I want two confirmations for permanent deletion, with an explicit button label and a final "cannot be undone", so that it is hard to do by accident.
92. As a user, I want no claim of secure erasure, so that I get no false assurance.
93. As a user, I want a summary of any partly cleaned parent, expandable to affected and preserved paths, so that I can check what survives.
94. As a user, I want cleanup to run only when I approve it, so that neither mode is ever automatic.
95. As a user, I want items and their evidence re-checked, and selected duplicates re-hashed, before removal, so that stale or incomplete results do not drive deletion.
96. As a user, I want a folder that still cannot be fully read skipped, with the reason, so that nothing is removed on evidence that could not be checked.
97. As a user, I want a failed Recycle Bin move never to become a permanent delete, so that "recoverable" can be trusted.
98. As a user, I want links in a cleaned folder removed as links, leaving targets untouched and saying so, so that cleanup stays inside the folder.
99. As a user, I want the batch to continue past failures and report each result, including what is left of a partly removed folder, so that one locked file does not stop the rest.
100. As a user, I want Stop to take effect after the current file or Recycle Bin move, with interrupted folders marked partly removed, so that I can halt quickly and know what is left.
101. As a user, I want to retry permission failures, including what a partly removed folder left behind, as administrator after one new confirmation and a re-check, so that I can finish without losing my results.

### After cleanup, and privacy

102. As a user, I want results kept and marked with outcomes, so that I can see what happened.
103. As a user, I want free space refreshed after a batch, so that I see the real effect.
104. As a user, I want a rescan offered but not started, so that I stay in control.
105. As a user, I want nothing saved between runs, so that each session starts fresh and no record of my files is kept.
106. As a user, I want nothing sent off my device, so that my paths and file data stay private.

## Implementation Decisions

### Agreed: shape

- A new Rust project. The old Declutterer supplies lessons and safety rules; it is not being ported.
- Native UI with `egui`/`eframe`.
- Scanning, classification, selection, estimates, keeper checks, confirmation requirements and cleanup live in UI-independent Rust modules. Background workers send progressive scan events to the UI.
- Windows first, as a portable ZIP, supporting Windows 11 and Windows 10 22H2 on x64.

### Agreed: scanning and verification

- One root per scan. Nested symlinks, junctions and mounted-folder reparse points are not followed.
- Recognized sync roots and cloud-only placeholders come from Windows sync metadata. Placeholder contents are never read, including at revalidation.
- Duplicates: group by size, then stream a full BLAKE3 hash of the normal file contents. NTFS alternate data streams are ignored. Empty files are not grouped.
- Files that change during hashing or cannot be read stay unconfirmed, with a reason.
- Paths to the same underlying file are hard-link aliases, not duplicates.

### Agreed: space estimates

- Recoverable space is estimated from allocated size. Logical size appears in details when it differs, and is a labelled fallback when allocated size cannot be read.
- Overlapping candidates and hard-link aliases count once. A hard-linked file is recoverable only when all its names are selected.
- For the Recycle Bin, the estimate is labelled as reclaimable after emptying the bin.
- Unselected duplicate potential is kept apart from selected recovery, and both from actual volume free space.

### Agreed: surfacing and preselection

| Candidate | Surfaced when | Preselected when |
| --- | --- | --- |
| Exact duplicate | Identical, non-empty contents under the scan root | Never ticked directly; a selected folder can cover copies |
| `target` | Exact name | Beside `Cargo.toml` |
| `bin`, `obj` | Exact name | Beside a `.csproj`, `.fsproj` or `.vbproj` file |
| `node_modules` | Exact name | Beside `package.json` |
| `.venv` | Exact name | Beside `pyproject.toml` or `requirements.txt` |
| Cache root | npm and pip roots; NuGet `http-cache` and `plugins-cache`; Cargo `registry/cache` and `registry/src` under `CARGO_HOME` | Exact path confirmed by configuration or documented default; no project file needed |
| NuGet `global-packages` | Path confirmed the same way | Never |
| Old download | Direct child of the Downloads folder Windows reports, over 60 days by the later of creation and modification. A folder takes its newest file's date, or its own dates if it has no files | Never |

Overriding rules:

- Build output under `%USERPROFILE%\AppData`, or a dot-prefixed directory directly under `%USERPROFILE%`, is never preselected. Nor is a build folder with a `.db`, `.sqlite`, `.sqlite3` or `.mdf` file anywhere inside it.
- Nothing in a recognized sync root is preselected. Ambiguous candidates stay unticked.
- A folder is preselected only once it has been fully read. Preselection never changes anything the user has ticked or unticked, or anything inside it.
- No further build-output or cache candidates are looked for inside a cache, or inside a build folder that has its matching project file. Matches by name alone are still searched. Files inside any of these still take part in duplicate matching.
- The scan root itself is offered, unticked, when it is a build folder or cache.
- A folder candidate containing a cloud-only placeholder or a tool-managed disk cannot be selected, and the app says why.
- Protected locations are the Windows folder, both Program Files folders, ProgramData, `%LOCALAPPDATA%\Programs`, `%USERPROFILE%\.vscode`, `%USERPROFILE%\.vscode-insiders`, `%USERPROFILE%\.cursor` and `%APPDATA%\npm`. They surface nothing unless the protected root itself is the scan root; choosing a folder inside one does not unlock it. Nothing inside them is preselected.
- `C:\Windows\Installer` and `C:\ProgramData\Package Cache` are always locked.
- A protected copy in a duplicate group is shown as context but cannot be selected, unless its protected root was opted in. Copies in the locked folders are never selectable.

### Agreed: cache paths

- Paths come from environment variables and config files. The tools are never run.
- A folder left at the default location after a tool was configured elsewhere is shown unticked.
- A configured path is ignored if it is a drive root, or is or contains the user folder, Desktop, Documents, Downloads, `AppData\Local` or `AppData\Roaming`.
- A broad parent folder is never treated as a cache.
- Further cache rules are added one at a time, when the owning tool documents what the cache holds and how it can be rebuilt or purged.

### Agreed: tool-managed disks

Show every such disk on the drive being scanned, even outside the scan root, with its allocated size and these steps. This is information only: the disks are never selected or removed, and a folder candidate containing one cannot be selected.

- WSL distribution: clean inside it, then `wsl --manage <distro> --compact` (WSL 3.0.1 or newer; this stops the distribution).
- Docker Desktop: `docker system prune` without `--volumes`, quit Docker Desktop, `wsl --shutdown`, then compact `%LOCALAPPDATA%\Docker\wsl\disk\docker_data.vhdx` with `diskpart`.

### Agreed: selection and the keeper rule

- Selecting a parent includes its contents; a nested candidate can be deselected; selecting a child includes only the child. Overlapping bytes count once.
- A nested candidate is shown once, under its parent, tagged with its own class. Filters and counts include it; its own class section does not list it.
- Each stored file is one row in its duplicate group, listing its hard-link names. Ticking the row selects all its names.
- A name covered by any selected candidate (cache, build output or old download; folder or single file) is selected. The group shows that source and has no conflicting toggle. The nested-candidate controls preserve a subtree. Preselected folders count, so a group can open with copies already selected.
- A copy counts as selected only when all its names are, whether ticked or covered.
- **A copy is meant to remain** (at least one is not selected, protected copies included): before removing any selected copy, verify that a remaining copy still matches the scan digest, through a name that is not being removed, checking others as needed. If none does, skip the group's selected copies, including the whole of any selected folder that covers one, and say why.
- **Every copy is selected:** this is an all-copy choice, with no keeper check.
- **Every selectable copy is selected:** warn that all selected copies will be removed, and that protected or out-of-scope copies may remain. Repeat the warning at confirmation.

### Agreed: cleanup sequence

1. Available once the scan has completed or been cancelled.
2. The user picks a mode; neither is preselected, even if only one is available. Where there is no Recycle Bin, or it is turned off, Move to Recycle Bin is disabled with the reason.
3. Confirmation shows count, estimated size and partial status, plus any synced-item and all-copy warnings. A partly selected parent is summarized (parent, preserved child, affected count, estimate), expandable to exact paths. Recycle Bin takes one confirmation, which explains recoverability and delayed space recovery. Permanent deletion takes two: the first warns that items cannot be restored from the Recycle Bin and has an explicit action label; the second states that it cannot be undone.
4. Revalidate path and item type, re-hash selected duplicates and re-check each item's evidence (age, project file, database, cloud and sync status, protection). Skip anything that now fails a check it had appeared to pass, such as a newly found database or newer file, and any folder that still cannot be fully read. Apply the keeper rule and refresh folder sizes.
5. Remove items in the chosen mode. A partly selected parent is cleaned around the preserved child, keeping the parent folder if needed. Links inside a cleaned folder are removed as links, never followed, and reported.
6. Record an outcome per item: removed, partly removed (some approved content is still there, and is listed), skipped, failed or not attempted. Failures do not halt the batch. Stop takes effect after the current file or Recycle Bin move and starts nothing further.
7. Refresh free space, keep the results with outcomes and offer a rescan.

Permanent deletion is ordinary deletion that bypasses the Recycle Bin. A failed Recycle Bin move never falls back to it.

### Agreed: running as administrator

- Never automatic, and offered only when it keeps the same user account.
- For a fuller scan, relaunch the app as administrator and scan the same root afresh. No results or selections carry over.
- For permission failures, including the leftovers of a partly removed folder when permissions were the cause, the app asks for one new confirmation (which, for permanent deletion, says it cannot be undone). A short-lived elevated helper then revalidates and retries only those items, so results stay on screen.

### Proposed (not settled)

- Walker: `dua-core` 7.1.0, pinned behind our own interface, reading folders in bulk with allocated size, file ID, link and cloud attributes, and never following junctions.
- Hashing on worker threads, only for size groups that contain a selectable file.
- Recycle Bin: `trash` 5.4.2, pinned behind our own function. Versions before 5.4.1 could delete permanently.
- Sunburst drawn with the egui painter; tables with `egui_extras` `TableBuilder`; Windows APIs through `windows`.
- `anyhow`, `thiserror` and `tracing`, with no log files. `eframe` `persistence` feature off.

On 27 December 2026 the crates.io index listed no higher version of either pinned crate.

## Testing Decisions

**Agreed:** tests may delete only inside temporary folders they create. Never run cleanup against real files.

**Proposed:** each safety rule gets a test as it lands, starting with an item too big for the Recycle Bin.

**What makes a good test:** it checks what a user could observe (which candidates surface, what is preselected, estimates, what remains on disk, reported outcomes), not internal functions or call order.

**Prior art:** none. The repo has no code or tests yet.

### Agreed seams

1. **Core session interface (main seam).** The same interface the UI uses: supply a scan root and an environment, receive scan events and candidates, select, choose a mode, confirm, clean and read outcomes. The environment supplies known folders, environment variables, protected locations, the clock, sync and cloud status, and the Recycle Bin, so tests run on fixture trees in temporary folders. Selection, keeper checks, estimates and confirmation requirements live in the core so that this seam covers them.
2. **Recycle Bin function (narrow second seam).** A fake can prove the app does not fall back, but not what Windows itself does. A few tests call the real function, in a disposable virtual machine only. An ordinary test run must leave them out, so they never touch the Recycle Bin on a real machine.

There are no automated UI tests; the `egui` layer is checked by hand. Neither seam exercises real sync-root or placeholder detection.

### Behaviour to cover

- An item too big for the Recycle Bin is not permanently deleted, and a failed move never falls back.
- Neither mode is preselected, even when only one is available; permanent deletion needs both confirmations.
- Move to Recycle Bin is disabled where there is no usable Recycle Bin.
- Protected locations surface nothing unless the protected root itself is scanned, and nothing in them is preselected; locked folders are never selectable.
- Files in `.git`, `.hg` and `.svn` are never offered as duplicates, and empty files are never grouped.
- Cloud-only placeholders are never read or offered, including at revalidation, and a folder containing one cannot be selected or removed.
- Synced candidates are never preselected and are named at confirmation.
- Build output preselection follows project context and every exception, including each database extension.
- Name-only matches, `global-packages` and leftover default cache folders are never preselected, and broad configured cache paths are ignored.
- Nothing inside a cache, or a build folder with its project file, is listed as a separate build or cache candidate; name-only matches are searched.
- The scan root is offered, unticked, when it is a build folder or cache.
- A hard-linked file is recoverable only when all its names are selected.
- A copy meant to remain, protected ones included, is verified before others are removed; when none verifies, the selected copies and any covering folder are skipped.
- A copy whose every name is ticked or covered by a selected candidate, including an old-download folder or file, is never counted as the kept copy.
- A folder not fully read is never preselected, and one still unreadable at revalidation is skipped.
- Preselection never changes what the user has ticked or unticked.
- Revalidation skips an item that now fails a check it had appeared to pass.
- Links are removed as links, with targets untouched.
- A preserved nested candidate survives cleanup of its parent.
- Stop starts no further items, reports the rest as not attempted and reports an interrupted folder as partly removed.
- Elevation is never offered under a different account.
- The administrator retry covers items that failed, or were partly removed, for lack of permission.
- Tool-managed disks are never selected or removed, and a folder containing one cannot be selected.
- No product state survives a restart.

Set no numeric performance targets until full-scan time has been measured against representative file counts.

## Out of Scope

- Mapped and network shares.
- More than one root per scan (maybe later).
- Installer, archive and installer-leftover detection (after v1).
- macOS and Linux (planned later).
- Anything saved between runs, including a persistent metadata index (maybe later).
- Sending scan or cleanup data off the device.
- Secure erasure.
- A treemap, or choosing arbitrary cleanup targets from the sunburst.
- Generic Temp folders, browser caches, broad Windows system caches, and whole profile or tool directories.
- Deleting or selecting Docker and WSL disks.
- Following nested links.
- Automatic cleanup, elevation or rescan.
- Selecting duplicates by folder across groups, or nominating a keeper.
- Comparing NTFS alternate data streams.
- Recognizing sync providers that expose no Windows metadata.
- Opaque or probability-style junk scores.
- A feature-for-feature port of the old Declutterer, including its folder observation.
- ARM64, and Windows versions older than Windows 10 22H2.
- NuGet's `temp` folder.
- Grouping empty files as duplicates.
- Elevating under a different user account.
- The app's name (a separate branding choice).

Emptying the Recycle Bin from the app is not mentioned in the docs, so it is not included.

## Further Notes

**Proposed milestones**

1. Spike: walk C: with `dua-core`, time it against WizTree, and check allocated sizes of compressed and sparse files, hard links, junctions and cloud files. Read-only.
2. Navigator and scan, with progress and cancel.
3. Build output, caches, old downloads and the cleanup flow, plus Docker and WSL sizes.
4. Exact duplicates.
5. Sunburst, nested selection, search and filters.
6. Portable ZIP release.

**A consequence of a settled rule.** Exact-name `bin` matching will list Cargo's `src/bin` source folders as build output. They stay unticked, and their evidence should say it is a name match only.

**A consequence of Q1.** The all-copy warning can appear without the user ticking anything. A file whose only copies are in two preselected `node_modules` folders has every copy selected.

**A consequence of Q10 and Q23.** Nested candidates arise only inside old-download folders and matches by name alone. Keeping a child while cleaning its parent matters only there.

**Docs to update.** `design.md`, `CONTEXT.md` and the decisions overview need the answers below. The glossary's "Protected location", "Duplicate group", "Exact duplicate", "Build output" and "Cleanup outcome" entries are affected.

**Glossary gaps.** "Keeper", "candidate class" and "locked folder" are used in the docs but not defined in `CONTEXT.md`.

**Missing link.** `design.md` refers to a linked Declutterer repository, but records no link.

## Comments

### Decisions on Q1 to Q25

| # | Decision |
| --- | --- |
| Q1 | Copies inside a selected folder, including a preselected one, show as selected in their duplicate groups. "Duplicate groups start unselected" means no copy is ticked directly. |
| Q2 | Selecting any candidate that covers a copy also selects that copy, including an old download (folder or single file). If no kept copy can be verified, a selected folder covering a selected copy is skipped whole, with the reason. |
| Q3 | A folder candidate containing a cloud-only placeholder cannot be selected, and says why. |
| Q4 | The Windows folder, both Program Files folders and ProgramData are protected, along with the named per-user paths. Only choosing a protected root itself unlocks it. Nothing inside a protected location is preselected. |
| Q5 | A build folder holds a database if a `.db`, `.sqlite`, `.sqlite3` or `.mdf` file is anywhere inside it. |
| Q6 | A folder is preselected only once fully read. Revalidation re-checks its evidence and skips what no longer passes. |
| Q7 | The two test seams under Testing Decisions are agreed. Real Recycle Bin tests run in a disposable virtual machine. |
| Q8 | `node_modules` and `.venv` without a matching project file are surfaced unticked. |
| Q9 | A .NET project file is a `.csproj`, `.fsproj` or `.vbproj`. |
| Q10 | No further build-output or cache candidates are looked for inside a build folder or cache. (Changes a settled rule.) |
| Q11 | A nested candidate is shown once, under its parent, tagged with its class. |
| Q12 | NuGet `http-cache`, `plugins-cache` and `global-packages` are offered, the last unticked; `temp` is skipped. (Changes a settled rule.) |
| Q13 | Cache paths come from environment variables and config files, without running tools. Leftover default folders are unticked and broad paths ignored. |
| Q14 | Move to Recycle Bin is disabled where there is no Recycle Bin or it is turned off. |
| Q15 | "Partly removed" is a new outcome. Stop halts after the current file or Recycle Bin move. (Changes a settled rule.) |
| Q16 | A fuller scan relaunches the app; a cleanup retry uses an elevated helper with one new confirmation. Same user account only. |
| Q17a | A copy meant to remain, protected ones included, is verified before others are removed. (Changes a settled rule.) |
| Q17b | One row per stored file, selected only when all its names are. |
| Q17c | Empty files are not grouped. (Changes a settled rule.) |
| Q18 | Downloads is the folder Windows reports. A folder with no files uses its own dates. |
| Q19 | Docker and WSL disks on the scanned drive are shown, even outside the scan root. |
| Q20 | Windows 11 and Windows 10 22H2, x64. |
| Q21 | A folder still not fully readable at revalidation is skipped. |
| Q22 | Preselection never changes anything the user has ticked or unticked, or anything inside it. |
| Q23 | Matches by name alone are searched inside; the Q10 limit covers caches and build folders with their project file. The scan root is offered, unticked, when it is a build folder or cache. |
| Q24 | A folder candidate containing a tool-managed disk cannot be selected, and says why. |
| Q25 | Leftovers of a folder partly removed for lack of permission can be retried as administrator. |
