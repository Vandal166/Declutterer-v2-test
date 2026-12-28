# 18: npm and NuGet caches

**What to build:** The same for npm and NuGet, without forcing every project to restore by default.

**Blocked by:** 17 (Cargo and pip caches)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 44, 45. Where older docs differ, the spec applies.

- [ ] The npm cache and NuGet's `http-cache` and `plugins-cache` are listed, and preselected on the same terms as in ticket 17.
- [ ] NuGet's `global-packages` is listed but never preselected.
- [ ] NuGet's `temp` folder is not listed.
- [ ] Paths come from environment variables and config files; `npm` and `dotnet` are never run.
- [ ] The leftover-default and broad-path rules from ticket 17 apply.
- [ ] Tests cover a configured path, a default path and the unticked `global-packages`.
