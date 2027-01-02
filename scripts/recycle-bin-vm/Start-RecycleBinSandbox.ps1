# Build the test on the host. Only Windows Sandbox executes it.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$stage = Join-Path $repo ('target/recycle-bin-vm/' + [guid]::NewGuid().ToString('N'))
$inputFolder = Join-Path $stage 'input'
$outputFolder = Join-Path $stage 'output'
New-Item -ItemType Directory -Path $inputFolder, $outputFolder -Force | Out-Null

Push-Location $repo
$previousRustFlags = $env:RUSTFLAGS
$previousEncodedRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Windows Sandbox may not have the Visual C++ runtime installed.
    if ($null -ne $previousEncodedRustFlags) {
        $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedRustFlags + [char]31 + '-C' + [char]31 + 'target-feature=+crt-static'
    } else {
        $env:RUSTFLAGS = ("$previousRustFlags -C target-feature=+crt-static").Trim()
    }
    $build = & cargo test --locked -p declutterer-core --test recycle_bin_vm --no-run --message-format=json
    if ($LASTEXITCODE -ne 0) { throw 'Building the VM test executable failed.' }
    $executables = @($build | ForEach-Object {
        $message = $_ | ConvertFrom-Json
        if ($message.reason -eq 'compiler-artifact' -and
            $message.target.name -eq 'recycle_bin_vm' -and $message.executable) {
            $message.executable
        }
    })
    if ($executables.Count -ne 1) { throw 'Could not identify the VM test executable.' }
    Copy-Item -LiteralPath $executables[0] -Destination (Join-Path $inputFolder 'recycle-bin-vm.exe')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'run-in-sandbox.ps1') -Destination $inputFolder
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'start-proof.cmd') -Destination $inputFolder
} finally {
    $env:RUSTFLAGS = $previousRustFlags
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedRustFlags
    Pop-Location
}

$escapedInput = [System.Security.SecurityElement]::Escape($inputFolder)
$escapedOutput = [System.Security.SecurityElement]::Escape($outputFolder)
$config = Join-Path $stage 'recycle-bin.wsb'
@"
<Configuration>
  <Networking>Disable</Networking>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$escapedInput</HostFolder>
      <SandboxFolder>C:\RecycleBinVmInput</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
    <MappedFolder>
      <HostFolder>$escapedOutput</HostFolder>
      <SandboxFolder>C:\RecycleBinVmOutput</SandboxFolder>
      <ReadOnly>false</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>cmd.exe /c C:\RecycleBinVmInput\start-proof.cmd</Command>
  </LogonCommand>
</Configuration>
"@ | Set-Content -LiteralPath $config -Encoding UTF8

Write-Host "Sandbox results will be written to $outputFolder"
Start-Process -FilePath (Join-Path $env:SystemRoot 'System32/WindowsSandbox.exe') `
    -ArgumentList ('"' + $config + '"') -WindowStyle Normal -Wait
