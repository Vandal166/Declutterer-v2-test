# Recycle Bin proof in Windows Sandbox

The real-bin tests are ignored by ordinary Cargo test runs and require the
provisioned Windows Sandbox guest. They create fixtures in the guest temporary
directory. The host runner builds the test executable without running it and
starts a disposable Sandbox with networking and clipboard redirection disabled.
Only the staged executable and script are mapped read-only. A new, empty
output directory is mapped for the proof report.

On Windows with Windows Sandbox enabled, run from the repository root in
PowerShell

```powershell
./scripts/recycle-bin-vm/Start-RecycleBinSandbox.ps1
```

The runner links the C runtime statically so the executable can start in a
fresh guest. It prints the host output directory under `target/recycle-bin-vm`
and waits for the Sandbox window to close.
Wait for `results.txt` to contain the three test results and the final summary,
then close Windows Sandbox to discard the guest. If no report appears, inspect
`startup.txt` in the output directory. You can also double-click
`C:\RecycleBinVmInput\start-proof.cmd` inside the guest to retry. The runner first sets the
guest system drive's Recycle Bin limit to 1 MB and tests a 16 MB fixture. It
then restores the original settings for the restore test and finally disables
recycling for that drive for the disabled-mode test. Settings are restored in
the guest when the script finishes.

The limit is a Windows setting and its effect can vary with the Windows
version. If Windows does not enforce it in the guest, the oversized test fails
and the report does not establish the oversized-item guarantee. Keep the
ticket open until all three checks pass. Never run the test executable or the
guest script on the host. No command to empty the Recycle Bin is used.
