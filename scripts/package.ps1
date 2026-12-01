param([switch]$SkipBuild, [switch]$Installer)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location $projectRoot
try {
    if (git status --porcelain) { throw 'Commit source changes before packaging so binary and source match.' }
    $commit = (git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve source commit.' }
    if (-not $SkipBuild) {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    }
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $version = ($metadata.packages | Where-Object name -eq 'shelly').version
    $name = "shelly-$version-windows-x64-portable"
    $outputRoot = Join-Path $projectRoot 'target\packages'
    New-Item -ItemType Directory -Path $outputRoot -Force | Out-Null
    # A fresh staging directory prevents old config/files entering a later release.
    $stage = Join-Path $outputRoot ([Guid]::NewGuid().ToString())
    $packageRoot = Join-Path $stage $name
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'data') -Force | Out-Null
    Copy-Item -LiteralPath 'target\release\shelly.exe' -Destination $packageRoot
    Copy-Item -LiteralPath 'LICENSE','NOTICE' -Destination $packageRoot
    Copy-Item -LiteralPath 'licenses' -Destination $packageRoot -Recurse
    $thirdParty = Join-Path $packageRoot 'licenses'
    Copy-Item 'vendor\winc\LICENSE' (Join-Path $thirdParty 'Winc-GPL-3.0.txt')
    Copy-Item 'vendor\winc\NOTICE' (Join-Path $thirdParty 'Winc-NOTICE.txt')
    Copy-Item 'vendor\cpui\LICENSE' (Join-Path $thirdParty 'CPUI-Apache-2.0.txt')
    Copy-Item 'vendor\cpui\NOTICE' (Join-Path $thirdParty 'CPUI-NOTICE.txt')
    Get-ChildItem 'vendor\cpui\assets\fonts' -Filter '*LICENSE*' -File | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $thirdParty }
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'docs') | Out-Null
    Copy-Item 'docs\06-interactive-acceptance.md','docs\07-remote-save-policy.md','docs\08-mcp-and-desktop.md' (Join-Path $packageRoot 'docs')
    $sourceZip = Join-Path $packageRoot 'shelly-source.zip'
    git archive --format=zip --output=$sourceZip HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Source archive failed.' }
    [IO.File]::WriteAllText((Join-Path $packageRoot 'build-info.json'), ([ordered]@{
        version = $version; commit = $commit; target = 'x86_64-pc-windows-msvc'; rustc = (rustc --version)
    } | ConvertTo-Json))
    [IO.File]::WriteAllText((Join-Path $packageRoot 'README.txt'), @"
Shelly $version, Windows x64
Source commit: $commit

Portable: extract the complete ZIP and run shelly.exe. Keep data beside it.
Setup: configuration is stored in %APPDATA%\Shelly; uninstall keeps user data.
Preferences > General: login startup, close to tray, and Quit Shelly.

MCP: shelly.exe --mcp (stdio plus supervisor window).
See docs/08-mcp-and-desktop.md for client configuration and job semantics.

Passwords are encrypted. Default DPAPI wrapping is bound to this Windows user.
Set a master password before moving encrypted credentials to another PC.
Source and licenses are included in both distributions. GPL-3.0-only.
Build on Windows with Rust MSVC: cargo build --release --locked.
"@)
    $hashes = Get-ChildItem -LiteralPath $packageRoot -File -Recurse | Sort-Object FullName | ForEach-Object {
        $relative = $_.FullName.Substring($packageRoot.Length + 1).Replace('\','/')
        "{0}  {1}" -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $relative
    }
    [IO.File]::WriteAllText((Join-Path $packageRoot 'SHA256SUMS.txt'), (($hashes -join "`n") + "`n"))
    $zip = Join-Path $outputRoot "$name.zip"
    Compress-Archive -LiteralPath $packageRoot -DestinationPath $zip -Force
    Write-Output $zip
    if ($Installer) {
        $iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
        if (-not (Test-Path -LiteralPath $iscc)) { throw 'Inno Setup 6 is required to build the setup package.' }
        & $iscc "/DAppVersion=$version" "/DPackageRoot=$packageRoot" "/DOutputRoot=$outputRoot" (Join-Path $PSScriptRoot 'installer.iss')
        if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
        Write-Output (Join-Path $outputRoot "shelly-$version-windows-x64-setup.exe")
    }
}
finally { Pop-Location }
