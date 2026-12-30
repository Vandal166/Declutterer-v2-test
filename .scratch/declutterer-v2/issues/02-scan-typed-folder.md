# 02: Scan a typed folder

**What to build:** I type or paste a local folder path, check a short summary, start the scan and watch the file count and total size grow. This is the first path through every layer: the UI-independent core behind its session interface, the window, and tests through the same interface.

**Blocked by:** None (can start immediately)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 5, 7-10, 13, 19, 20, 105, 106. Where older docs differ, the spec applies.

- [x] A new Rust project with an `egui`/`eframe` window and scanning in UI-independent modules; background workers send progressive scan events to the UI.
- [x] Before scanning, a summary shows the path, that hidden entries are included, that nested links are skipped and that my current permissions are used. The scan starts only when I activate it.
- [x] Mapped and network paths are refused with a reason.
- [x] Counts and total size update during the scan, and the window stays responsive.
- [x] Hidden files and folders are counted. Nested symlinks, junctions and mounted folders are not followed.
- [x] The app runs with my own permissions and never elevates by itself.
- [x] Nothing is saved between runs (`eframe` persistence off, no log files) and nothing is sent off the device.
- [x] Tests drive the core through the session interface, on fixture trees in temporary folders they create.

## Comments

Implemented in commit `bdb1084` as a Cargo workspace: `crates/declutterer-core`
(session interface and scanning), `crates/declutterer` (the window) and
`spikes/walker-check` (ticket 01, moved unchanged). Tests are in
`crates/declutterer-core/tests/session.rs`. CI on Windows passed for that
commit, including the junction tests and the real drive-type check.

Choices to revisit if wrong:

- The walk is a single background thread over `std::fs::read_dir`. Ticket 04
  puts the walker from ticket 01 behind the core and switches to allocated size;
  sizes here are logical.
- Only fixed and removable drives are accepted, so RAM disks and optical discs
  are refused.
- A typed link or junction is resolved, and the summary shows where it leads.
  Resolving opens the target, so a local symlink that points at a network share
  contacts that server before it is refused.
- Unreadable folders inside the root were passed over without notice; ticket 03
  has since added skipped counts and partial status. An unreadable root is
  refused.
- Cloud (non-link) reparse folders are walked like ordinary folders. No file
  contents are read; cloud-only handling is ticket 10.

Not covered by automated tests, so worth a hand check on Windows: the window; a
real mapped drive is refused; a mounted folder is not followed; counts for a
folder match Explorer's Properties.
