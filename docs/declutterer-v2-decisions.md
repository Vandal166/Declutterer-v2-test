# Declutterer v2: decisions

Draft 9, 27 December 2026. This is the overview. `design.md` holds the detailed behaviour and `CONTEXT.md` the glossary.

## Goal

Win back space from six years of clutter on a ~500 GB NVMe disk.

## Settled

### Product

- A new Rust project. The old Declutterer is a reference for lessons and safety rules, not something to port.
- v1 is a guided cleanup session: you start a scan, see why each item surfaced, and decide.
- Windows first, shipped as a portable ZIP. macOS and Linux later.
- One folder or drive per scan, on a local fixed or removable volume. No network shares.
- Nothing is kept between runs (scan data, roots, rules, preferences, history), and nothing leaves the device.

### Scanning

- An in-app navigator picks the root: drive overview, browsing, or a typed path. A summary shows before the scan starts.
- Runs with your permissions. Hidden files are included. Nested links are skipped and listed.
- Results appear progressively, with live counts, cancel, and a clear partial status with reasons.
- If paths were inaccessible, you can restart as administrator, which starts a fresh scan.

### Candidates

| Class | What surfaces | Preselected |
|---|---|---|
| Exact duplicates | Same size, then same full BLAKE3 hash, within the scan root | Never |
| Build output | `target`, `bin`/`obj`, `node_modules`, `.venv` | With project context, except under AppData or a profile dot-folder. A name-only match is not |
| Caches | npm, pip and NuGet cache roots, Cargo `registry/cache` and `registry/src` | Exact root confirmed by tool configuration or documented default; no project marker needed |
| Old downloads | Each direct child of Downloads with an effective date over 60 days old; folders use the newest contained file's effective date | Never |

- Docker and WSL virtual disks appear as information only: their size and the commands that shrink them. They are never deleted or selectable.
- Installer and archive detection waits until after v1. Old installers and archives in Downloads still appear as old downloads.
- Protected Windows and installed-app folders count toward sizes but surface nothing, unless you pick that exact folder as the root (safeguard 7 is the exception). Per-user app installs and extension roots, including Cursor, VS Code, and VS Code Insiders, are protected. Protected copies in a duplicate group are shown but cannot be selected.
- Recognize OneDrive and provider roots exposed through Windows sync metadata. Locally present candidates in recognized roots are never pre-ticked, and cleanup warns that deleting them propagates to the cloud and other devices. Cloud-only placeholders are never candidates or read. Providers without detectable Windows sync metadata are not automatically recognized in v1 and may follow ordinary candidate rules.
- Hard links are aliases, not duplicates.
- Each candidate shows its class, evidence and recoverable size. No junk scores.

### Review

- A sunburst for folder sizes (no treemap) beside a candidate list with a section per class, largest first, with search and filters.
- Nested candidates sit under their parent, and you can keep a child while cleaning the parent. Overlapping bytes count once.
- Duplicate groups have no nominated keeper. You tick copies one by one (no select-by-folder action), and may tick every eligible copy, with a warning. If only some eligible copies are selected, cleanup checks unticked members until it verifies one still matches the scan digest.
- Estimates use allocated size. Actual free space is shown separately.

### Cleanup

- Recycle Bin or permanent delete, neither preselected. The dialog shows count, size and partial status.
- The Recycle Bin asks once. Permanent delete asks twice, the last time stating that it cannot be undone.
- A failed Recycle Bin move never becomes a permanent delete.
- Enabled once the scan is complete or cancelled. Every item is re-checked first, and selected duplicates are re-hashed. For a partial duplicate-group selection, cleanup checks unticked members until one still matches the scan digest; if none can be verified, it skips the selected members of that group. Selecting every eligible member is an explicit all-copy choice and needs no unticked keeper.
- The confirmation identifies selected synced items and warns that deleting them removes them from the cloud and other devices.
- You can stop a batch. Failures do not halt it, every item gets an outcome, and permission failures can be retried as administrator.
- Links inside a cleaned folder are removed as links. Their targets are untouched.
- Results stay on screen with outcomes, free space refreshes, and a rescan is offered.

### Safeguards

1. Per-user app installs under `%LOCALAPPDATA%\Programs`, editor extension roots `%USERPROFILE%\.vscode`, `%USERPROFILE%\.vscode-insiders`, and `%USERPROFILE%\.cursor`, and global npm (`%APPDATA%\npm`) are protected like other installed apps.
2. Files inside `.git`, `.hg` or `.svn` are never offered as duplicates.
3. Cloud-only files are never offered as candidates or read/hashed.
4. Build output is pre-ticked only beside its matching project file: `bin`/`obj` with a .NET project, `target` with `Cargo.toml`, `node_modules` with `package.json`, `.venv` with `pyproject.toml` or `requirements.txt`. Build output under `%USERPROFILE%\AppData` or a dot-prefixed directory directly under `%USERPROFILE%` stays unticked even with matching project context. A build folder holding a database stays unticked.
5. A hard-linked file counts as recoverable only when all its names are selected. This matters for pnpm.
6. On a drive with no Recycle Bin, the app says so before you choose how to delete.
7. `C:\Windows\Installer` and `C:\ProgramData\Package Cache` stay locked, whatever folder you scan.
8. A partially selected duplicate group requires at least one currently present, unticked member still matching the scan digest; check further unticked members as needed and skip the selected members if none can be verified. Selecting every eligible member is an explicit all-copy choice and needs no unticked keeper.
9. OneDrive and other sync roots exposed through Windows metadata are recognized. Locally present candidates in those roots are never pre-ticked; cleanup warns that deleting them propagates to the cloud and other devices. Cloud-only placeholders are never candidates or read. Sync providers without detectable Windows metadata are not automatically recognized and may follow ordinary candidate rules.

## Open

No v1 product decisions are currently open. App naming remains a separate branding choice.

## Tech stack (Proposed, apart from Rust and egui)

| Concern | Choice |
|---|---|
| Language and UI | Rust with `egui` / `eframe`. Sunburst drawn with the egui painter |
| Core | Scanning, classification and cleanup in UI-independent modules. Workers send progress events |
| Walker | `dua-core` 7.1.0, pinned, behind our own interface. Reads folders in bulk with allocated size, file ID, link and cloud attributes, and never follows junctions |
| Hashing | `blake3` on worker threads, only for size groups with a selectable file |
| Tables | `egui_extras` `TableBuilder` |
| Recycle Bin | `trash` 5.4.2, pinned, behind our own function. Versions before 5.4.1 could delete permanently, and 5.4.2 is the last release |
| Windows APIs | `windows` |
| Errors and logging | `anyhow`, `thiserror`, `tracing`, with no log files |
| App state | `eframe` `persistence` feature off |

`dua-core` is young and publishes identical code as both 7.1.0 and 0.2.0, hence the pin and the interface.

## Milestones (Proposed)

1. **Spike:** walk C: with `dua-core` and time it against WizTree. Check allocated sizes of compressed and sparse files, hard links, junctions and cloud files.
2. Navigator and scan, with progress and cancel.
3. Build output, caches, old downloads and the cleanup flow, plus Docker and WSL sizes. First space back.
4. Exact duplicates.
5. Sunburst, nested selection, search and filters.
6. Portable ZIP release.

Each safety rule gets a test as it lands, starting with an item too big for the Recycle Bin.

Later: installer and archive detection, several roots per scan, macOS and Linux, and a persistent index (perhaps from the NTFS file table) if walking proves too slow.

## The old app

- If you still delete with it: its Recycle Bin option can delete permanently without asking. Change `UIOption.OnlyErrorDialogs` to `UIOption.AllDialogs` in `DeleteService.MoveToRecycleBinWindowsAsync`. Found by reading the code, not tested.
- Why it is slow: each scan walks the disk at least twice (first on the UI thread), and each feature walks it again.
- Its size walk follows junctions, so it can count the same data twice.

## Sources

- [dua-core](https://crates.io/crates/dua-core)
- [trash](https://crates.io/crates/trash)
- [Windows delete flags](https://learn.microsoft.com/windows/win32/api/shellapi/ns-shellapi-shfileopstructw)

`design.md` lists the sources for its own points.
