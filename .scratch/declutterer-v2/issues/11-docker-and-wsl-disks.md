# 11: Docker and WSL disks

**What to build:** I see how much the Docker and WSL disks on this drive take up and how to shrink them, and the app never touches them.

**Blocked by:** 07 (Tick candidates and see recovery)

**Status:** resolved

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 53, 54. Where older docs differ, the spec applies.

- [x] Every Docker and WSL virtual disk on the drive being scanned is shown with its allocated size, even outside the scan root.
- [x] WSL steps: clean inside the distribution, then `wsl --manage <distro> --compact` (WSL 3.0.1 or newer; this stops the distribution).
- [x] Docker steps: `docker system prune` without `--volumes`, quit Docker Desktop, `wsl --shutdown`, then compact `%LOCALAPPDATA%\Docker\wsl\disk\docker_data.vhdx` with `diskpart`.
- [x] The disks are information only: they cannot be selected or removed.
- [x] A folder candidate containing one cannot be selected, and says why.
- [x] Tests cover a candidate folder that contains a disk.

## Comments

Docker and WSL disks are shown as information only, with allocated size and manual shrink steps. Containing folders are blocked. Discovery uses current-user WSL registrations and known or configured Docker locations, and skips unsafe paths. Windows workspace checks and all 65 tests passed. Real installations and the UI have not been manually verified.
