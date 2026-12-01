param([string]$PackageDirectory = (Join-Path $PSScriptRoot '..\target\packages'), [switch]$SkipInstall)
$ErrorActionPreference = 'Stop'
$metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
$version = ($metadata.packages | Where-Object name -eq 'shelly').version
$root = [IO.Path]::GetFullPath($PackageDirectory)
$qa = Join-Path $root ('qa-' + [Guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $qa | Out-Null
$zip = Join-Path $root "shelly-$version-windows-x64-portable.zip"
Expand-Archive -LiteralPath $zip -DestinationPath $qa
$portable = Join-Path $qa "shelly-$version-windows-x64-portable"
if (-not (Test-Path (Join-Path $portable 'data'))) { throw 'Portable data directory missing.' }
if ((Get-ChildItem (Join-Path $portable 'data') -Force).Count -ne 0) { throw 'Portable package contains user data.' }
foreach ($line in Get-Content (Join-Path $portable 'SHA256SUMS.txt')) {
    $hash, $relative = $line -split '  ', 2
    $actual = (Get-FileHash -LiteralPath (Join-Path $portable $relative) -Algorithm SHA256).Hash
    if ($actual.ToLowerInvariant() -ne $hash) { throw "Hash mismatch: $relative" }
}
$source = [IO.Compression.ZipFile]::OpenRead((Join-Path $portable 'shelly-source.zip'))
try {
    foreach ($file in @('Cargo.lock', 'crates/shelly-mcp/src/lib.rs', 'vendor/cpui/LICENSE', 'vendor/winc/LICENSE')) {
        if (-not $source.GetEntry($file)) { throw "Source archive missing $file" }
    }
} finally { $source.Dispose() }

function Test-Mcp([string]$Exe, [string]$DataDirectory) {
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.Arguments = '--mcp --headless --data-dir "' + $DataDirectory + '"'
    $process = [Diagnostics.Process]::Start($info)
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    $process.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"package-smoke","version":"1"}}}')
    $process.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    $process.StandardInput.WriteLine('{"jsonrpc":"2.0","id":2,"method":"tools/list"}')
    $process.StandardInput.WriteLine('{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_connections","arguments":{}}}')
    $process.StandardInput.Close()
    if (-not $process.WaitForExit(20000)) {
        $process.Kill()
        throw 'Our MCP smoke-test child did not exit after EOF.'
    }
    if ($process.ExitCode -ne 0) { throw $stderr.Result }
    $responses = @($stdout.Result -split '\r?\n' | Where-Object { $_ } | ForEach-Object { $_ | ConvertFrom-Json })
    if ($responses.Count -ne 3 -or $responses[1].result.tools.Count -ne 5) { throw 'Invalid MCP stdio handshake/tool list.' }
    if ($responses[2].result.structuredContent.connections.Count -ne 0) { throw 'Smoke-test profile was not empty.' }
    $process.Dispose()
}
Test-Mcp (Join-Path $portable 'shelly.exe') (Join-Path $qa 'portable-profile')
if ($SkipInstall) { Write-Output "Portable hashes/source and MCP stdio passed: $qa"; return }

# Skip an actual local installation if this machine already has Shelly installed.
# CI runs in a fresh hosted VM; custom installation directory and shortcuts stay isolated.
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1322DAA9-5504-4921-9C0E-0465823F048C}_is1'
if (Test-Path $uninstallKey) { throw 'An existing Shelly installation is present. Use a clean VM for installer QA.' }
$installed = Join-Path $qa 'installed'
$setup = Join-Path $root "shelly-$version-windows-x64-setup.exe"
$installArgs = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/NOICONS',"/DIR=`"$installed`"","/LOG=`"$(Join-Path $qa 'setup.log')`"")
$p = Start-Process -FilePath $setup -ArgumentList $installArgs -WindowStyle Hidden -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "Installer failed: $($p.ExitCode)" }
try {
    if (Test-Path (Join-Path $installed 'data')) { throw 'Setup must use AppData, not portable data.' }
    if ((Get-FileHash (Join-Path $installed 'shelly.exe')).Hash -ne (Get-FileHash (Join-Path $portable 'shelly.exe')).Hash) { throw 'Installed binary differs from portable.' }
    Test-Mcp (Join-Path $installed 'shelly.exe') (Join-Path $qa 'installed-profile')
} finally {
    $p = Start-Process -FilePath (Join-Path $installed 'unins000.exe') -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART' -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw 'Uninstall failed.' }
}
if (Test-Path (Join-Path $installed 'shelly.exe')) { throw 'Uninstall left the installed binary.' }
if (-not (Test-Path (Join-Path $qa 'installed-profile'))) { throw 'Uninstall removed user configuration.' }
Write-Output "Portable hashes/source, MCP stdio, install, and uninstall passed: $qa"
