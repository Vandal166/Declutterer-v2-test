# 27: Rescan as administrator

**What to build:** When folders were inaccessible, I can choose to scan again as administrator.

**Blocked by:** 03 (Scan status)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 18, 19. Where older docs differ, the spec applies.

- [x] The offer appears when inaccessible paths made a result partial, and only when elevating keeps the same user account.
- [x] Accepting relaunches the app as administrator and starts a fresh scan of the same root. No results or selections carry over.
- [x] The app never elevates by itself.
- [x] Tests cover when the offer appears, including when the account would change.

## Comments

The rescan action checks the linked Windows token and verifies the elevated
process's account before starting a fresh scan. Only the exact root and account
ID are passed to the new process. Cancelling the consent prompt leaves the
current results on screen.

Verified with `cargo check --workspace` and `cargo test --workspace`.
The interactive UAC prompt was not exercised in automated tests.
