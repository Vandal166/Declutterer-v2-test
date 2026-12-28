# 16: Stop a cleanup

**What to build:** I can halt a cleanup quickly and know exactly what is left.

**Blocked by:** 13 (Move to Recycle Bin)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 100. Where older docs differ, the spec applies.

- [ ] Stop takes effect after the current file or Recycle Bin move, and starts nothing further.
- [ ] A folder interrupted this way is reported as partly removed, listing what is still there.
- [ ] Items not started are reported as not attempted.
- [ ] Tests stop in the middle of a folder and between items.
