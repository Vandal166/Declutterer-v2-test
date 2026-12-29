# Disk Cleanup Tool Design

This document records settled product decisions and the questions still being explored. The app name is not decided; “disk cleanup tool” is a working description.

## Settled decisions

| Area | Decision |
| --- | --- |
| Product direction | Start a new Rust project. Use the existing Declutterer as a reference for lessons and safety rules; do not make a feature-for-feature port the default plan. |
| First-release job | Focus on a guided cleanup session. The user starts a scan, reviews why items were surfaced, and decides what to clean. |
| Platform | Target Windows first, then plan for macOS and Linux desktop support. |
| Windows distribution | Package the first release as a portable ZIP containing the app. |
| Scan scope | Each v1 scan targets one user-selected folder or drive on a local fixed or removable volume. Do not scan mapped or network shares in v1. Exact-duplicate matching is limited to files found under that root. Multi-root scans may be considered later. |
| Scan-root selection | Use a custom in-app folder navigator to choose the scan root, inspired by SquirrelDisk, rather than relying on the operating system's folder picker. Open on an overview of local drives with capacity and free space, then allow browsing into a drive to select a folder. Include a field for typing or pasting a local path. Give each drive separate actions to scan the entire drive or browse for a folder. |
| Pre-scan scope summary | Before scanning, show the selected path, that hidden entries are included, nested links are skipped, and the scan starts with current permissions. Start only after the user activates the scan action. |
| Hidden entries | Include hidden files and folders by default when they are inside a user-selected scan root. |
| Protected OS and app locations | Include their disk usage in the scan, but do not surface cleanup candidates under recognized Windows/system or installed-application roots unless that exact folder is selected directly as a scan root. Installed-application roots include per-user installs under `%LOCALAPPDATA%\Programs`, editor extension roots `%USERPROFILE%\.vscode`, `%USERPROFILE%\.vscode-insiders`, and `%USERPROFILE%\.cursor`, and global npm (`%APPDATA%\npm`). `C:\Windows\Installer` and `C:\ProgramData\Package Cache` stay locked whatever scan root is chosen. |
| Protected duplicate members | Keep a matching file from a protected location visible in its duplicate group as context, but make it non-selectable and explain why unless that protected folder was directly selected as a scan root. Other eligible members remain selectable. Members in the locked installer folders are never selectable. |
| Exact duplicates | Identical normal file contents count as a duplicate even when filenames or locations differ. On NTFS, alternate data streams are ignored in v1. Files inside `.git`, `.hg`, or `.svn` are never offered as duplicates. |
| Duplicate verification | Group by file size, then stream a full BLAKE3 hash of the normal file contents for same-size candidates. Equal hashes count as duplicates. Files that change during hashing or cannot be read remain unconfirmed with an explanation. Never read or offer cloud-only files as candidates, including during revalidation. |
| Synced files | Recognize OneDrive and other provider roots exposed through Windows sync metadata. Locally resident candidates in recognized roots are never preselected; cleanup confirmation warns that deleting them propagates the deletion to the cloud and other devices. Providers without detectable Windows sync metadata are not automatically recognized in v1. Files identified as cloud-only placeholders are never offered as candidates or read/hashed. |
| Hard-link treatment | Recognize paths to the same underlying file as aliases, not separate stored duplicate copies. Do not count aliases as duplicate space recovery. |
| Link traversal | Do not follow nested symbolic links, junctions, or mounted-folder reparse points by default. Show them as skipped entries; the user can select a target location explicitly. |
| Cleanup of skipped links | When a selected parent contains a skipped symlink or junction, remove the link entry itself as part of cleaning the parent, but never follow or remove its destination. Show this behavior in cleanup outcomes. |
| V1 candidate classes | Exact duplicates, known disposable caches, build output, and old downloads. Installer and archive detection wait until after v1; installer-leftover detection may not be reliable enough to automate. |
| Old downloads | Surface each item directly inside the user's Downloads folder when its effective date is more than 60 days old. The effective date is the later of creation and modification dates; a folder uses the newest effective date among its contained files. They are never preselected. |
| Docker and WSL disks | Show the size of Docker and WSL virtual disks with the commands that shrink them. This is information only: the app never deletes or selects these disk files. |
| Smart Select | Preselect only candidates supported by strong, explainable evidence. The user still approves cleanup. Exact-duplicate groups remain entirely unselected so the user chooses what to remove. |
| Preselection evidence | Use class-specific evidence: an exact cache root confirmed by its owning tool's configured path or documented default needs no adjacent project file; build output needs matching project context; exact duplicates remain entirely unchecked. Exact-name `target`, `bin`, or `obj` matches can be surfaced without project context, but remain unchecked. Ambiguous candidates stay unchecked. Build-output context must match the folder: `bin`/`obj` beside a .NET project file, `target` beside `Cargo.toml`, `node_modules` beside `package.json`, and `.venv` beside `pyproject.toml` or `requirements.txt`. Build-output candidates under `%USERPROFILE%\AppData` or a dot-prefixed directory directly under `%USERPROFILE%` remain unchecked even when project context matches. A build folder holding a database stays unchecked. |
| Cache and build-output coverage | Include exact configured/default npm, pip, and NuGet cache roots, Cargo's `registry/cache` and `registry/src` under `CARGO_HOME`, and recognized `target`, `bin`/`obj`, `node_modules`, and `.venv` directories. A cache root can be preselected when its exact path is confirmed by its owning tool's configuration or documented default; no adjacent project context is required. Do not classify broad parent folders as disposable. |
| Cleanup modes | Offer both Move to Recycle Bin and Permanently delete, with neither mode selected by default. Move to Recycle Bin requires one explicit confirmation. Permanent deletion requires two, the last stating that it cannot be undone. Neither mode runs automatically. On a drive with no Recycle Bin, say so before the user chooses a mode. A failed Recycle Bin move never falls back to permanent deletion. |
| Permanent deletion semantics | Permanently delete bypasses the Recycle Bin using ordinary deletion. It does not attempt secure wiping and the app makes no secure-erasure claim. |
| Cleanup confirmations | Both dialogs show selected item count, estimated size, and whether scan results are partial. When selected items are in recognized synced locations, the confirmation identifies them and warns that deleting them propagates to the cloud and other devices. The Recycle Bin dialog explains recoverability and delayed space recovery; the permanent-delete dialog clearly warns that items cannot be restored from the Recycle Bin and uses an explicit permanent-delete action label. A second, final confirmation then states that this cannot be undone. |
| Scan presentation | Show results progressively with a concise current phase and live visited, processed, and skipped counts. Show a percentage only when the total is known reliably. Make incomplete and complete status explicit, and let the user cancel a scan. |
| Scan errors | Continue scanning accessible paths when other paths are inaccessible, locked, or changing. Mark the result partial and show skipped-path counts and reasons. |
| Permission escalation | Start scans with the current user's permissions. If a scan is partial because paths are inaccessible, offer an explicit restart as administrator; the restart begins a fresh scan. |
| Cleanup timing | Allow review and selection during a scan, but enable cleanup only after the scan completes or is cancelled. Cancelled results stay clearly marked partial. |
| Cleanup revalidation | Before moving selected items, re-check each path and item type; re-hash selected duplicate files against the scan digest; refresh folder-size estimates. For a partially selected duplicate group, also verify at least one currently present, unticked group member still matches the scan digest, checking further unticked members as needed. If no such copy can be verified, skip the selected members of that group and explain why. Selecting every eligible member is an explicit all-copy choice and does not require an unticked keeper. |
| Cleanup batch failures | Continue with the remaining approved items if a move fails. Report each success or failure, and never fall back to permanent deletion. |
| Administrator cleanup retry | For items that failed because of permissions, offer a separate user-triggered retry as administrator. Revalidate only those items before retrying; never elevate automatically. |
| Cleanup cancellation | Provide a Stop action during a cleanup batch. Finish the current filesystem operation, start no further items, and report completed, failed, and not-attempted items. |
| Post-cleanup results | Keep the current results after a cleanup batch, mark each item with its outcome, and offer a fresh rescan. Do not start a rescan automatically. |
| Scan persistence | Start each session with a fresh scan. A persistent local metadata index may be considered later if performance evidence warrants it. |
| Result explanation | Show the candidate class, the concrete evidence that surfaced it, and estimated recoverable space. Avoid opaque or probability-style junk scores. |
| Space estimates | Base recoverable-space estimates on allocated disk space. Show logical file size in details when it differs. If allocated size is unavailable, use logical size as a clearly labeled approximate fallback. Avoid double counting overlapping candidates or hard-link aliases. Count a hard-linked file as recoverable only when all its names are selected. |
| Volume free-space context | Show the selected volume's actual free space separately from candidate recovery estimates. |
| Free-space refresh | Refresh the volume free-space reading after a cleanup batch, while keeping the original scan results visible with their per-item outcomes. |
| Results overview | Summarize scan completeness and skipped count, candidate counts by class, current selected recovery estimate, and actual volume free space. Keep unselected duplicate potential separate from selected recovery. |
| V1 persistence | Persist no product state between runs, including scan data, selected roots, rules, UI preferences, or cleanup history. Revisit persistence in a later version if it solves a demonstrated problem. |
| Scan-data privacy | Keep scan and cleanup data on the device. Do not send scanned paths, file metadata, hashes, or cleanup results off-device. |
| Performance direction | Make useful results appear progressively and keep the interface responsive. Measure full-scan time against representative file counts before setting numeric targets. |
| Initial build-output coverage | Include recognized `target`, `bin`/`obj`, `node_modules`, and `.venv` directories. The user decides which surfaced directories to remove. |
| Initial cache scope | Include the specific Cargo, npm, pip, and NuGet cache locations above. Exclude generic Temp directories and browser or Windows system caches from v1. |
| Scan-screen layout | Use a navigable sunburst for folder-size context alongside a separate grouped cleanup-candidate list. The sunburst does not create arbitrary cleanup targets in v1; cleanup selection comes from classified candidates. |
| Visualization constraint | Do not use a treemap. The sunburst provides folder navigation and context; explicit candidate rows handle review and cleanup selection. |
| Duplicate-group presentation | Show each group as a compact expandable row with copy count and file size. Expanded members show path, size, and last-modified time. No member is preselected and the app does not nominate a keeper. Copies are selected individually; there is no action that selects them by folder across groups. |
| Duplicate-group space indicator | Before selection, show and sort by potential recovery if all selectable copies are removed. Label it as potential. After selection changes, show the estimate for the current selection. |
| Selecting every duplicate | Allow the user to select every eligible member. When all selectable members are selected, warn that cleanup removes all selected copies and that protected or out-of-scope copies may remain; repeat the warning in the cleanup confirmation. Do not force a keeper or silently change the selection. |
| Duplicate cleanup keeper | When fewer than all selectable members of a duplicate group are selected, cleanup requires at least one currently present, unticked group member that still matches the scan digest. Check further unticked members when needed; skip the selected members of that group if none can be verified. Selecting every eligible member is an explicit all-copy choice and has no unticked-keeper requirement. |
| Candidate-list organization | Use separate sections for exact duplicates, build outputs, caches, and old downloads. Sort by estimated space recovery within each section, largest first. |
| Candidate-list search and filters | Let the user search file and folder names or paths, and filter by candidate class and selection status. |
| Overlapping candidate folders | Show nested candidate folders beneath their containing candidate. Selecting a parent selects its contents, but the user can deselect a nested candidate to preserve that subtree; selecting a child alone includes only that child. Deduplicate overlapping bytes in all estimates and cleanup summaries. |
| Cross-class selection overlap | A file covered by a selected cache or build-output folder is selected through that folder in any duplicate group where it appears. Show that source and prevent a conflicting duplicate-member toggle; use the nested-candidate controls to preserve a subtree. |
| Partial-parent cleanup | If a selected parent contains a deselected nested candidate, clean the selected contents around the preserved child using the chosen cleanup mode. Preserve the child subtree and leave the parent folder if needed. Show estimates and outcomes for the actual selected paths. |
| Partial-parent confirmation | Show a concise summary with the selected parent, preserved child, affected-item count, and space estimate. Let the user expand the confirmation to inspect exact affected and preserved paths. |
| UI framework and boundary | Use `egui`/`eframe`. Keep scanning and classification in UI-independent Rust modules; send progressive scan events to the UI from background workers. |

## Open decisions

There are no unresolved v1 product decisions currently recorded here.

The app name remains a separate branding choice.

## Technical direction

Use Rust with `egui`/`eframe` for the native desktop UI. It is the closest match to the user's Rust preference, and egui's painter API can draw the chosen sunburst without bringing in a web frontend. `eframe` officially supports native Windows, macOS, Linux, and Android builds plus WebAssembly; Windows first does not foreclose later desktop platforms. A grouped candidate list can sit beside the sunburst, using egui's table widgets if they fit the final interaction. Keep scanning and classification in UI-independent Rust modules, with background workers sending progressive results to the UI. This leaves the core reusable if another frontend is chosen later.

SquirrelDisk is a useful interaction reference. It is a Rust and React app on Tauri, so its sunburst is not code this project can reuse. `eframe` supports native Windows, macOS, Linux, and Android plus WebAssembly. GPUI is still a possible alternative, but its maintainers currently label it pre-1.0 and note releases may include breaking API changes. Sources: [SquirrelDisk](https://github.com/adileo/squirreldisk), [egui/eframe platform support](https://github.com/emilk/egui/blob/main/crates/eframe/README.md), [egui painter API](https://docs.rs/egui/latest/egui/struct.Painter.html), [egui table widgets](https://docs.rs/egui_extras/latest/egui_extras/struct.TableBuilder.html), and [GPUI platform and release status](https://github.com/zed-industries/gpui/blob/main/README.md).

## Exact duplicate verification

Group files by size first, then stream the normal file contents of files in non-unique size groups through BLAKE3. Matching digests count as confirmed duplicates. This avoids filename-based guesses and only reads full contents when size matches make duplication possible. If a file changes during hashing or cannot be read, do not claim it as a confirmed duplicate; surface the reason in scan status. BLAKE3's official Rust crate supports streaming reads and uses a 256-bit default digest. Source: [BLAKE3 Rust crate](https://docs.rs/blake3/latest/blake3/).

For NTFS files, v1 duplicate matching reads only the normal unnamed stream and ignores alternate data streams. This keeps the definition focused on the contents users normally open. NTFS can associate additional named streams with a file. Sources: [Microsoft files and clusters](https://learn.microsoft.com/en-us/windows/win32/fileio/files-and-clusters), [Microsoft PowerShell Unblock-File](https://learn.microsoft.com/powershell/module/microsoft.powershell.utility/unblock-file).

Windows hard links can expose one underlying file through multiple names. Show these as aliases of the same stored file rather than as separate content duplicates, so the app does not overstate recoverable space. Microsoft describes hard links as multiple paths referencing one file on the same volume. Source: [Microsoft hard-link documentation](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions).

Allow all eligible members of an exact-duplicate group to be selected. When all selectable members are selected, warn that cleanup removes all selected copies; protected members or copies outside the selected scan roots may remain. Keep the selection unchanged and repeat the warning in the cleanup confirmation.

Before cleanup of a partially selected duplicate group, re-hash currently present, unticked group members until at least one is verified against the scan digest. If none can be verified, skip the selected members of that group and explain why. Selecting every eligible member is an explicit all-copy choice and does not require an unticked keeper.

## Synced locations and cloud-only files

Recognize OneDrive and provider roots exposed through Windows sync metadata. Locally resident candidates in recognized roots can be surfaced under the ordinary candidate rules but are never preselected. The cleanup confirmation identifies selected synced items and warns that deleting them from the sync folder also removes them from the cloud and other devices. Providers without detectable Windows sync metadata are not automatically recognized in v1 and may follow ordinary candidate rules. Files identified as cloud-only placeholders are never offered as candidates, and their contents are never read or hashed, including during cleanup revalidation.

Windows' Cloud Files API can query sync-root information for a path and placeholder information for a file. This supports detecting registered sync roots and cloud placeholders; providers that do not expose this metadata are outside the automatic detection rule. Sources: [CfGetSyncRootInfoByPath](https://learn.microsoft.com/en-us/windows/win32/api/cfapi/nf-cfapi-cfgetsyncrootinfobypath) and [CfGetPlaceholderInfo](https://learn.microsoft.com/en-us/windows/win32/api/cfapi/nf-cfapi-cfgetplaceholderinfo).

## Link traversal

Do not follow nested symbolic links, junctions, or mounted-folder reparse points when recursively scanning a selected root. Show them as skipped entries and let the user select a target location explicitly if they want it scanned. Windows links can redirect traversal to another folder, volume, or remote path, and reparse points also serve other filesystem behaviors. Sources: [Microsoft junction documentation](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions), [symbolic-link documentation](https://learn.microsoft.com/en-us/windows/win32/fileio/creating-symbolic-links), and [reparse-point documentation](https://learn.microsoft.com/en-us/windows/desktop/FileIO/reparse-points).

When cleanup removes a selected parent that contains a skipped symlink or junction, remove the link entry itself without following it or touching its destination. Report this in the cleanup outcomes.

Start each scan with the current user's permissions. If inaccessible paths make the result partial, offer a user-initiated restart as administrator. The elevated restart performs a fresh scan rather than silently carrying forward the earlier result.

Include hidden files and folders inside the selected scan roots. The selected scope controls where the scan traverses; hidden status alone does not exclude an entry. When the scan root itself is a build-output folder, inspect only the immediate parent directory entries to identify an adjacent matching project file. Do not traverse or count files outside the selected root.

Recognized Windows/system and installed-application roots still contribute to disk-usage context when covered by a selected parent root. Suppress cleanup candidates beneath them unless the user selects that exact protected folder directly as a scan root. `C:\Windows\Installer` and `C:\ProgramData\Package Cache` stay locked even then.

If an exact-duplicate group includes a member under a protected location that was not directly selected as a scan root, keep the member visible as context, mark it non-selectable, and explain the protection. Other eligible members remain selectable.

When candidate folders overlap, present nested candidates under their containing candidate. Selecting a parent includes its contents; selecting a child alone includes only the child's contents. Count the union of selected bytes once in candidate estimates, selection summaries, and cleanup confirmation details.

## Initial cache catalog

V1 includes exact, recognized developer-tool cache roots (Cargo registry cache, npm cache, pip cache, and NuGet cache folders) in addition to the agreed project build outputs. Preselection requires the exact cache path confirmed by the owning tool's configuration or documented default; an adjacent project marker is unnecessary. Generic `Temp`, browser caches, broad Windows system caches, and whole user-profile/tool directories are out of scope. Add further cache rules individually when the owning tool documents what the cache contains and how it can be rebuilt or purged.

Surface exact-name `target`, `bin`, and `obj` directories as build-output candidates even without nearby project markers. Keep matches based on these names alone unchecked by default, since the names can also be used for ordinary folders.

These paths need narrow matching: npm uses a configurable cache path and documents its cache as self-healing; pip exposes `pip cache dir` and `pip cache purge`, but documents the cache layout as an implementation detail; Cargo's home also contains installed executables and configuration, while its `registry/cache` and `registry/src` directories hold downloaded crate data. NuGet lists its cache folders with `dotnet nuget locals all --list`; after clearing `global-packages`, projects must restore their packages again. A rule must avoid classifying the whole parent directory as disposable. Sources: [NuGet cache folders](https://learn.microsoft.com/en-us/nuget/consume-packages/managing-the-global-packages-and-cache-folders), [npm cache docs](https://docs.npmjs.com/cli/commands/npm-cache/), [pip caching docs](https://pip.pypa.io/en/stable/topics/caching/), and [Cargo home docs](https://doc.rust-lang.org/cargo/guide/cargo-home.html).

## Docker and WSL disks

Deleting files inside these virtual disks does not shrink the `.vhdx` file on Windows. Show each disk's allocated size with the steps that do:

- WSL distribution: clean inside it, then `wsl --manage <distro> --compact` (WSL 3.0.1 or newer; this stops the distribution).
- Docker Desktop: `docker system prune` without `--volumes` (volumes can hold databases), quit Docker Desktop, `wsl --shutdown`, then compact `%LOCALAPPDATA%\Docker\wsl\disk\docker_data.vhdx` with `diskpart`.

Microsoft warns that changing WSL's files with Windows tools can corrupt a distribution, so the app never deletes or selects these disks. Sources: [WSL disk space](https://learn.microsoft.com/en-us/windows/wsl/disk-space), [WSL compact command](https://github.com/MicrosoftDocs/WSL/pull/2689), [Docker disk compaction](https://woshub.com/shrink-wsl2-and-docker-desktop-vhdx-files-in-windows/).

## Recycle Bin space reporting

Moving files to the Windows Recycle Bin keeps them recoverable, but they continue to use disk space until the bin is emptied. The UI must label that estimate as space reclaimable after emptying the Recycle Bin. Permanent deletion is an explicit alternative with two confirmations of its own, never a fallback. Microsoft documents that the Recycle Bin must be emptied to completely remove deleted files and free space. Source: [Free up drive space in Windows](https://support.microsoft.com/en-us/windows/experience/storage-filemanagement/free-up-drive-space-in-windows).

Both cleanup confirmations show the selected item count and estimated size. They also call out partial scan results when applicable. The permanent-delete dialog uses clear irreversible wording and a button that names the action. A second dialog then states that it cannot be undone.

Base recoverable-space estimates on allocated disk space, which is closer to the amount deletion can reclaim. Show logical file size in details when it differs. Windows' `GetCompressedFileSizeW` API reports actual storage used for a file and accounts for compressed or sparse files. Sources: [GetCompressedFileSizeW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getcompressedfilesizew), [obtaining the size of a sparse file](https://learn.microsoft.com/en-us/windows/win32/fileio/obtaining-the-size-of-a-sparse-file).

If the allocated size cannot be read but logical size is available, use logical size as an approximate fallback and label the estimate clearly.

Keep scan and cleanup data on the device. Do not send scanned paths, file metadata, hashes, or cleanup results off-device.

## Reference project notes

The linked Declutterer repository documents an evidence-based Smart Select and optional folder observation. Its Smart Select documentation says duplicate matching currently covers byte-identical `name (1)` / `Copy of` siblings, with no cross-folder content hashing. Its existing safety model is useful reference material, while the new product's scope remains open beyond the decisions above.

SquirrelDisk's current interface uses a navigable sunburst and a side list for folder exploration. The new app will use the sunburst for folder-size context and a separate grouped candidate list for duplicate groups and cleanup candidates.
