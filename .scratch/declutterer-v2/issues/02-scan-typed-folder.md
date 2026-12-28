# 02: Scan a typed folder

**What to build:** I type or paste a local folder path, check a short summary, start the scan and watch the file count and total size grow. This is the first path through every layer: the UI-independent core behind its session interface, the window, and tests through the same interface.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 5, 7-10, 13, 19, 20, 105, 106. Where older docs differ, the spec applies.

- [ ] A new Rust project with an `egui`/`eframe` window and scanning in UI-independent modules; background workers send progressive scan events to the UI.
- [ ] Before scanning, a summary shows the path, that hidden entries are included, that nested links are skipped and that my current permissions are used. The scan starts only when I activate it.
- [ ] Mapped and network paths are refused with a reason.
- [ ] Counts and total size update during the scan, and the window stays responsive.
- [ ] Hidden files and folders are counted. Nested symlinks, junctions and mounted folders are not followed.
- [ ] The app runs with my own permissions and never elevates by itself.
- [ ] Nothing is saved between runs (`eframe` persistence off, no log files) and nothing is sent off the device.
- [ ] Tests drive the core through the session interface, on fixture trees in temporary folders they create.
