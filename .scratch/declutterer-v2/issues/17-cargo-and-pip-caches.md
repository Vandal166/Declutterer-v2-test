# 17: Cargo and pip caches

**What to build:** I see my Cargo and pip caches and can clean them, without a broad folder ever being mistaken for a cache.

**Blocked by:** 12 (Permanently delete ticked build output)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 44, 46-48. Where older docs differ, the spec applies.

- [ ] Cargo's `registry/cache` and `registry/src` under `CARGO_HOME`, and the pip cache, appear in a Caches section with evidence and size, largest first.
- [ ] Paths come from environment variables, config files or the documented default. The tools are never run.
- [ ] A cache is preselected only when its exact path is confirmed and it has been fully read, and never when the sync or protection rules forbid it.
- [ ] A folder left at the default location after the tool was configured elsewhere is listed unticked.
- [ ] A configured path that is a drive root, or is or contains the user folder, Desktop, Documents, Downloads, `AppData\Local` or `AppData\Roaming`, is ignored.
- [ ] No build or cache candidates are listed inside a cache, and a scan root that is a cache is offered unticked.
- [ ] Caches are cleaned through the existing cleanup flow, including its re-checks.
- [ ] Tests supply environment variables and config files through fixtures.
