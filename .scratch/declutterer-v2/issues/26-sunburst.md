# 26: Sunburst view of folder sizes

**What to build:** I see where the space goes and can move around it.

**Blocked by:** 04 (Accurate sizes and links)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 24. Where older docs differ, the spec applies.

- [ ] A navigable sunburst shows folder sizes for the scan, updating as results arrive.
- [ ] It only gives context: nothing can be selected or cleaned from it. There is no treemap.
- [ ] It is drawn with the `egui` painter (proposed).
- [ ] The folder sizes behind it are tested through the core; the drawing is checked by hand.
