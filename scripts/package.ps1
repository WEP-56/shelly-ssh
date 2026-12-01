param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location $projectRoot
try {
    if (git status --porcelain) { throw 'Commit the source changes before packaging so the binary and source archive match.' }
    if (-not $SkipBuild) {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    }
    $revision = (git rev-parse --short HEAD).Trim()
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'shelly').version
    $name = "shelly-windows-x64-$version-$revision"
    $outputRoot = Join-Path $projectRoot 'target\packages'
    $packageRoot = Join-Path $outputRoot $name
    New-Item -ItemType Directory -Path $packageRoot -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $packageRoot 'data') -Force | Out-Null
    Copy-Item -LiteralPath 'target\release\shelly.exe' -Destination $packageRoot
    Copy-Item -LiteralPath 'LICENSE','NOTICE' -Destination $packageRoot
    Copy-Item -LiteralPath 'licenses' -Destination $packageRoot -Recurse -Force
    $thirdParty = Join-Path $packageRoot 'licenses'
    Copy-Item -LiteralPath 'vendor\winc\LICENSE' -Destination (Join-Path $thirdParty 'Winc-GPL-3.0.txt')
    Copy-Item -LiteralPath 'vendor\winc\NOTICE' -Destination (Join-Path $thirdParty 'Winc-NOTICE.txt')
    Copy-Item -LiteralPath 'vendor\cpui\LICENSE' -Destination (Join-Path $thirdParty 'CPUI-Apache-2.0.txt')
    Copy-Item -LiteralPath 'vendor\cpui\NOTICE' -Destination (Join-Path $thirdParty 'CPUI-NOTICE.txt')
    Get-ChildItem -LiteralPath 'vendor\cpui\assets\fonts' -Filter '*LICENSE*' -File | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination $thirdParty
    }
    $sourceZip = Join-Path $packageRoot 'shelly-source.zip'
    git archive --format=zip --output=$sourceZip HEAD
    if ($LASTEXITCODE -ne 0) { throw 'Source archive failed.' }
    $hash = (Get-FileHash -LiteralPath (Join-Path $packageRoot 'shelly.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $packageRoot 'SHA256SUMS.txt'), "$hash  shelly.exe`n")
    [IO.File]::WriteAllText((Join-Path $packageRoot 'README.txt'), @"
Shelly $version ($revision), Windows x64

Run shelly.exe. Keep the data directory beside it for portable storage.
Passwords are encrypted. The default DPAPI wrapping is bound to the current
Windows user; use a master password in Preferences before moving encrypted
credentials to another PC.

Source: shelly-source.zip (includes Cargo.lock and vendored CPUI/Winc).
Build on Windows with a Rust MSVC toolchain: cargo build --release --locked.
Cargo downloads the locked dependencies. See docs/05-backend-progress.md
for verified behavior and remaining acceptance work. GPL-3.0-only.
"@)
    $zip = Join-Path $outputRoot "$name.zip"
    Compress-Archive -LiteralPath $packageRoot -DestinationPath $zip -Force
    Write-Output $zip
    Write-Output "SHA256 shelly.exe: $hash"
}
finally { Pop-Location }
