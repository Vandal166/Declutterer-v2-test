# 06: Build output candidates

**What to build:** After a scan I see the build output under the chosen folder, with the evidence for each. Nothing can be ticked or removed yet.

**Blocked by:** 04 (Accurate sizes and links)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 25, 26, 29, 30, 36-39, 82. Where older docs differ, the spec applies.

- [ ] Folders named exactly `target`, `bin`, `obj`, `node_modules` or `.venv` are listed in a Build outputs section, with or without a project file.
- [ ] Each row shows its class, recoverable size and evidence: the matching project file beside it (`Cargo.toml` for `target`; `.csproj`, `.fsproj` or `.vbproj` for `bin`/`obj`; `package.json` for `node_modules`; `pyproject.toml` or `requirements.txt` for `.venv`), or that it matched by name only. No scores.
- [ ] The section is sorted by estimated recovery, largest first.
- [ ] No further candidates are looked for inside a build folder that has its matching project file. Matches by name alone are still searched.
- [ ] A nested candidate is shown once, under its parent, tagged with its class.
- [ ] A scan root that is itself a build folder is listed.
- [ ] Tests cover each folder name, both kinds of evidence and both sides of the search limit.
