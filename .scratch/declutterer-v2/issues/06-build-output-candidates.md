# 06: Build output candidates

**What to build:** After a scan I see the build output under the chosen folder, with the evidence for each. Nothing can be ticked or removed yet.

**Blocked by:** 04 (Accurate sizes and links)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 25, 26, 29, 30, 36-39, 82. Where older docs differ, the spec applies.

- [x] Folders named exactly `target`, `bin`, `obj`, `node_modules` or `.venv` are listed in a Build outputs section, with or without a project file.
- [x] Each row shows its class, recoverable size and evidence: the matching project file beside it (`Cargo.toml` for `target`; `.csproj`, `.fsproj` or `.vbproj` for `bin`/`obj`; `package.json` for `node_modules`; `pyproject.toml` or `requirements.txt` for `.venv`), or that it matched by name only. No scores.
- [x] The section is sorted by estimated recovery, largest first.
- [x] No further candidates are looked for inside a build folder that has its matching project file. Matches by name alone are still searched.
- [x] A nested candidate is shown once, under its parent, tagged with its class.
- [x] A scan root that is itself a build folder is listed.
- [x] Tests cover each folder name, both kinds of evidence and both sides of the search limit.
- [x] Build outputs beneath protected roots are suppressed during broad scans; selecting the exact protected root opts in, while locked roots remain suppressed.

## Comments

Implemented build-output discovery in the scan result and a read-only Build outputs section. Exact target, bin, obj, node_modules and .venv folders show their class, estimated recoverable size, and either the adjacent matching project file or name-only evidence. Project-aware build folders stop nested classification; name-only folders continue it, with nested results linked to their nearest candidate parent. Hard-link aliases outside a candidate, including aliases outside the scan root, are excluded from that folder's recovery estimate. Protected app and system roots suppress candidates during broad scans, and estimates are accumulated as files are visited instead of retaining and rescanning every file.

Session fixtures cover all recognized names, both evidence types, the search boundary, nested presentation, root project evidence, protected-root opt-in, locked roots, and a hard-link alias outside the scan root.
