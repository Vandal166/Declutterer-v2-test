# 27: Rescan as administrator

**What to build:** When folders were inaccessible, I can choose to scan again as administrator.

**Blocked by:** 03 (Scan status)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 18, 19. Where older docs differ, the spec applies.

- [ ] The offer appears when inaccessible paths made a result partial, and only when elevating keeps the same user account.
- [ ] Accepting relaunches the app as administrator and starts a fresh scan of the same root. No results or selections carry over.
- [ ] The app never elevates by itself.
- [ ] Tests cover when the offer appears, including when the account would change.
