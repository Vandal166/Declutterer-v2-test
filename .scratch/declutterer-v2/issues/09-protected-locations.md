# 09: Protected and locked locations

**What to build:** Windows and installed apps show up in sizes but are never suggested for cleanup, unless I deliberately scan a protected folder itself.

**Blocked by:** 08 (Preselect build output)

**Status:** ready-for-agent

**Spec:** `.scratch/declutterer-v2/spec.md`, user stories 58-62. Where older docs differ, the spec applies.

- [ ] Protected locations are the Windows folder, both Program Files folders, ProgramData, `%LOCALAPPDATA%\Programs`, `%USERPROFILE%\.vscode`, `%USERPROFILE%\.vscode-insiders`, `%USERPROFILE%\.cursor` and `%APPDATA%\npm`.
- [ ] Their disk usage still counts, and a broader scan surfaces no candidates under them.
- [ ] Only choosing a protected root itself as the scan root unlocks it. Choosing a folder inside one does not.
- [ ] Nothing inside a protected location is preselected, even when unlocked.
- [ ] Nothing in `C:\Windows\Installer` or `C:\ProgramData\Package Cache` can ever be selected, whatever is scanned.
- [ ] Tests supply the protected locations through the session environment and never touch the real ones.
