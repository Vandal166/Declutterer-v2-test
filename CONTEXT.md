# Project Context

## Glossary

### Guided cleanup session
A user-initiated pass through selected parts of a disk: inspect files and folders, review cleanup candidates, and approve recoverable cleanup actions.

### Cleanup candidate
A file or folder surfaced for the user's review because available evidence suggests it may be removable. Being a candidate does not itself authorize a cleanup action.

### Cleanup outcome
The reported result of an approved cleanup attempt for one candidate, including whether it was removed, skipped, failed, or not attempted because the user stopped the batch.

### Permanent deletion
Removal that bypasses the Recycle Bin. It does not mean the underlying storage has been securely erased.

### Nested candidate selection
Selecting a parent candidate includes its contents, but a nested candidate can be deselected to preserve that child subtree. Selecting the child alone includes only that child. Space estimates count overlapping bytes once.

### Allocated size
The amount of disk storage currently used by a file. Use it for recoverable-space estimates; show logical file size separately when different. If allocated size is unavailable, logical size is a clearly labeled approximate fallback.

### Protected location
A recognized Windows/system or installed-application folder whose contents can contribute to disk-usage context but do not produce cleanup candidates during a broad parent scan. The user can opt in by selecting that exact folder as a scan root. `C:\Windows\Installer` and `C:\ProgramData\Package Cache` stay locked even then.

### Exact duplicate
Files with identical normal file contents, even when their names or locations differ. In v1, matching is limited to files under the single root selected for a scan and ignores NTFS alternate data streams. Files inside version-control folders and cloud-only files are not compared.

### Duplicate group
A set of exact duplicates found under one selected scan root, shown together so the user can decide which copy or copies to clean up. The app does not nominate a keeper or preselect any member. Before selection, its space figure is potential recovery if all selectable copies are removed; afterward it reflects the current selection. Selecting every eligible copy is allowed, with a warning that protected or out-of-scope copies may remain. A protected member stays visible as context but is non-selectable unless its folder was directly selected as a scan root (never for the locked installer folders).

### Hard-link alias
A second filesystem path to the same underlying file on a volume. It is an alternate name for one stored file, not a separate duplicate copy that necessarily saves space when removed.

### Strong, explainable evidence
Specific facts that support why a candidate was surfaced or preselected, such as verified byte-identical content, an exact cache root confirmed by its owning tool, or a recognized build-output path with matching project context. Avoid opaque junk scores.

### Cache root
A specific folder used by a developer tool to store reusable data. A cache can be preselected only when its exact path is confirmed by that tool's configuration or documented default; it does not need a neighboring project file. Do not treat a broad parent folder as a cache.

### Build output
Recognized generated project directories such as `target`, `bin`/`obj`, `node_modules`, and `.venv`. An exact `target`, `bin`, or `obj` name is enough to surface a candidate, but a name-only match stays unchecked. Surfacing one for review does not imply it is safe to remove in every context; the user decides.

### Observation
In the existing Declutterer, repeated metadata checks of watched folders over time. This is distinct from a guided cleanup session, which assesses a location during a user-initiated pass.

### Sunburst view
A navigable circular view of folder sizes that provides disk-usage context for a scan. It does not create arbitrary cleanup candidates; cleanup selection comes from the classified candidate list.

### Old download
An item directly inside the user's Downloads folder whose effective date is more than 60 days old. The effective date is the later of its creation and modification dates. Each direct child is one row; a folder's effective date is the newest effective date among its contained files. Old downloads are never preselected.

### Recognized sync root
A folder that Windows sync metadata identifies as managed by a sync provider. V1 recognizes OneDrive and other provider roots exposed through that metadata. A provider without detectable Windows sync metadata is not automatically recognized.

### Cloud-only placeholder
A file identified by Windows metadata as cloud-resident rather than locally resident. It is not offered as a candidate and its contents are not read or hashed.

### Tool-managed disk
A Docker or WSL virtual disk. Its size is shown with the commands that shrink it, but it is not a cleanup candidate and cannot be selected.
