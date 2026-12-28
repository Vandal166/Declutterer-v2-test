# 21: Find exact duplicates

**What to build:** The scan finds files with identical contents and lists them as groups. Nothing can be ticked yet.

**Blocked by:** 09 (Protected and locked locations); 10 (Synced and cloud-only files)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 67-72. Where older docs differ, the spec applies.

- [ ] Files under the scan root are grouped by size, then confirmed with a full BLAKE3 hash of their normal contents; alternate data streams are ignored.
- [ ] Empty files are never grouped, files in `.git`, `.hg` and `.svn` are never offered, and cloud-only placeholders are never read.
- [ ] A file that changes while being hashed, or cannot be read, stays unconfirmed with a reason.
- [ ] Names of one underlying file count as one copy, not as duplicates.
- [ ] Groups appear in an Exact duplicates section with copy count and file size. A group made up only of protected copies is not listed.
- [ ] Hashing does not block the window (proposed: worker threads, only for size groups with a selectable file).
- [ ] Tests cover each exclusion, a hard-linked pair and a file that cannot be confirmed.
