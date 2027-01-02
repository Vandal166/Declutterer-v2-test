# This script changes Recycle Bin settings in the disposable guest only.
$ErrorActionPreference = 'Stop'
$bios = Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
if ($env:USERNAME -ne 'WDAGUtilityAccount' -or
    $bios.SystemManufacturer -ne 'Microsoft Corporation' -or
    $bios.SystemProductName -ne 'Virtual Machine' -or
    -not (Test-Path -LiteralPath 'C:\RecycleBinVmInput\recycle-bin-vm.exe') -or
    -not (Test-Path -LiteralPath 'C:\RecycleBinVmOutput')) {
    throw 'This script may only run in the provisioned Windows Sandbox.'
}

$report = 'C:\RecycleBinVmOutput\results.txt'
"Recycle Bin Windows Sandbox proof - $(Get-Date -Format o)" | Set-Content -LiteralPath $report
trap {
    Add-Content -LiteralPath $report -Value ("Runner failed: " + $_.ToString())
    break
}
$guest = Join-Path $env:TEMP ('declutterer-vm-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $guest | Out-Null
Copy-Item -LiteralPath 'C:\RecycleBinVmInput\recycle-bin-vm.exe' -Destination $guest
$env:DECLUTTERER_SANDBOX_TOKEN = [guid]::NewGuid().ToString('N')
Set-Content -LiteralPath (Join-Path $env:TEMP 'declutterer-sandbox-token.txt') `
    -Value $env:DECLUTTERER_SANDBOX_TOKEN -NoNewline -Encoding ASCII

function Invoke-Proof([string] $Name) {
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = Join-Path $guest 'recycle-bin-vm.exe'
    $start.Arguments = "--ignored --exact $Name --nocapture --test-threads=1"
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($start)
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit(90000)) {
        $process.Kill()
        Add-Content -LiteralPath $report -Value "$Name timed out"
        return $false
    }
    $output = $stdout.Result
    Add-Content -LiteralPath $report -Value @($output, $stderr.Result, "$Name exit code $($process.ExitCode)")
    # A renamed or filtered-out test must not be reported as a successful proof.
    return ($process.ExitCode -eq 0 -and $output -match 'test result: ok\. 1 passed; 0 failed')
}

$mount = & (Join-Path $env:SystemRoot 'System32/mountvol.exe') "$env:SystemDrive\" /L
$guid = [regex]::Match(($mount -join ' '), '\{[0-9A-Fa-f-]{36}\}').Value
if (-not $guid) { throw 'Could not identify the guest system volume.' }
$subkey = "Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\$guid"
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($subkey)
$saved = @{}
foreach ($name in @('NukeOnDelete', 'MaxCapacity')) {
    if ($key.GetValueNames() -contains $name) {
        $saved[$name] = @($key.GetValue($name), $key.GetValueKind($name))
    }
}
function Restore-GuestSettings {
    foreach ($name in @('NukeOnDelete', 'MaxCapacity')) {
        if ($saved.ContainsKey($name)) {
            $key.SetValue($name, $saved[$name][0], $saved[$name][1])
        } else {
            $key.DeleteValue($name, $false)
        }
    }
}

try {
    # First constrain the guest bin to 1 MB, then try a 16 MB fixture.
    $key.SetValue('NukeOnDelete', 0, [Microsoft.Win32.RegistryValueKind]::DWord)
    $key.SetValue('MaxCapacity', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
    $oversized = Invoke-Proof 'oversized_item_is_reported_failed_and_preserved'
    Restore-GuestSettings
    $key.SetValue('NukeOnDelete', 0, [Microsoft.Win32.RegistryValueKind]::DWord)
    $normal = Invoke-Proof 'normal_item_can_be_restored_from_the_bin'
    $key.SetValue('NukeOnDelete', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
    $disabled = Invoke-Proof 'disabled_bin_disables_mode_and_preserves_the_item'
    if ($oversized -and $normal -and $disabled) {
        Add-Content -LiteralPath $report -Value 'All three proofs passed.'
    } else {
        Add-Content -LiteralPath $report -Value 'One or more proofs failed. Inspect the output above.'
    }
} finally {
    Restore-GuestSettings
    $key.Dispose()
}
Write-Host "Results saved to $report. Close Windows Sandbox to discard the guest."
