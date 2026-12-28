# 29: Portable ZIP release

**What to build:** A ZIP I can unzip and run. Checking both Windows versions may need a person.

**Blocked by:** 01 to 28 (all other tickets)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 1, 105, 106. Where older docs differ, the spec applies.

- [ ] The app runs from the unzipped folder with no installer, on Windows 11 and Windows 10 22H2, x64.
- [ ] Nothing is saved between runs, there are no log files and nothing leaves the device.
- [ ] Each item under "Behaviour to cover" in the spec has a passing test or a recorded manual check.
