# 11: Docker and WSL disks

**What to build:** I see how much the Docker and WSL disks on this drive take up and how to shrink them, and the app never touches them.

**Blocked by:** 07 (Tick candidates and see recovery)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 53, 54. Where older docs differ, the spec applies.

- [ ] Every Docker and WSL virtual disk on the drive being scanned is shown with its allocated size, even outside the scan root.
- [ ] WSL steps: clean inside the distribution, then `wsl --manage <distro> --compact` (WSL 3.0.1 or newer; this stops the distribution).
- [ ] Docker steps: `docker system prune` without `--volumes`, quit Docker Desktop, `wsl --shutdown`, then compact `%LOCALAPPDATA%\Docker\wsl\disk\docker_data.vhdx` with `diskpart`.
- [ ] The disks are information only: they cannot be selected or removed.
- [ ] A folder candidate containing one cannot be selected, and says why.
- [ ] Tests cover a candidate folder that contains a disk.
