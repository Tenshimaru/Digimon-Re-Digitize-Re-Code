#Requires -Version 5.1
<#
.SYNOPSIS
    Builds the clean, redistributable Digimon Revival + Digimon Re:Digitize Re:Code release package and ZIP.
.DESCRIPTION
    Assembles a zero-ROM, zero-clutter distribution folder and .zip archive containing:
      - Digimon Revival.exe (multi-game Rust launcher, settings UI, 1-click Mod Manager, SHA-256 auto-updater)
      - games_catalog.json & launcher assets
      - games/digimon-redigitize-recode/Digimon Re-Digitize Re-Code.exe (standalone AOT native runtime)
      - games/digimon-redigitize-recode/data/ (clean recode_config.json template, EN/PT localized strings,
        FMV subtitles, Colosseum QR pack, localized EN/PT 4x graphic textures, and optional rearise_models mod)
      - README.md & THIRD_PARTY_NOTICES.md
    Also generates release_manifest.json with exact SHA-256 digests and byte sizes for https://api.digimonrevival.com,
    and strictly verifies that zero copyrighted ROM images (.3ds/.cci/.cxi/.cia), extracted binaries, or user saves
    exist anywhere inside the package.
#>

[CmdletBinding()]
param(
    [Parameter()]
    [string]$LauncherRoot = '',

    [Parameter()]
    [string]$RuntimeExe = '',

    [Parameter()]
    [string]$ReleaseRoot = '',

    [Parameter()]
    [string]$Version = '1.0.0',

    [Parameter()]
    [switch]$IncludeReariseMod = $true
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($LauncherRoot)) {
    if (-not [string]::IsNullOrWhiteSpace($env:REVIVAL_LAUNCHER_ROOT)) {
        $LauncherRoot = $env:REVIVAL_LAUNCHER_ROOT
    }
    else {
        $driveRoot = Split-Path -Parent (Split-Path -Parent $repoRoot)
        $LauncherRoot = Join-Path $driveRoot 'Digimon Models\Digimon Revival\Launcher'
    }
}
if ([string]::IsNullOrWhiteSpace($RuntimeExe)) {
    $staged = Join-Path ([System.IO.Path]::GetTempPath()) 'recode-stage-bin\Digimon Re-Digitize Re-Code.exe'
    if (Test-Path -LiteralPath $staged -PathType Leaf) {
        $RuntimeExe = $staged
    }
    else {
        $RuntimeExe = Join-Path $repoRoot 'port\bin\Digimon Re-Digitize Re-Code.exe'
    }
}
if ([string]::IsNullOrWhiteSpace($ReleaseRoot)) {
    $ReleaseRoot = Join-Path $repoRoot 'release'
}

$launcherExe = Join-Path $LauncherRoot 'bin\Digimon Revival.exe'
if (-not (Test-Path -LiteralPath $launcherExe -PathType Leaf)) {
    throw "Launcher executable not found at: $launcherExe"
}
if (-not (Test-Path -LiteralPath $RuntimeExe -PathType Leaf)) {
    throw "Runtime executable not found at: $RuntimeExe"
}

$pkgName = "Digimon-Revival-ReCode-v$Version-win-x64"
$stageDir = Join-Path $ReleaseRoot $pkgName
$zipPath = Join-Path $ReleaseRoot "$pkgName.zip"
$gameUpdateZipPath = Join-Path $ReleaseRoot "Digimon-Re-Digitize-Re-Code-v$Version-update.zip"
$manifestPath = Join-Path $ReleaseRoot 'manifest.json'

if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}
if (Test-Path -LiteralPath $gameUpdateZipPath) {
    Remove-Item -LiteralPath $gameUpdateZipPath -Force
}

$gameSubdir = Join-Path $stageDir 'games\digimon-redigitize-recode'
$gameDataDir = Join-Path $gameSubdir 'data'
New-Item -ItemType Directory -Path $stageDir, $gameSubdir, $gameDataDir -Force | Out-Null

$recompLauncherManifest = Join-Path $repoRoot 'packaging\recomplauncher.json'
Copy-Item -LiteralPath $recompLauncherManifest -Destination (Join-Path $stageDir 'recomplauncher.json')

Write-Host "[1/6] Staging Digimon Revival launcher..."
Copy-Item -LiteralPath $launcherExe -Destination (Join-Path $stageDir 'Digimon Revival.exe') -Force
$catalogSrc = Join-Path $LauncherRoot 'games_catalog.json'
if (Test-Path -LiteralPath $catalogSrc -PathType Leaf) {
    Copy-Item -LiteralPath $catalogSrc -Destination (Join-Path $stageDir 'games_catalog.json') -Force
}
$modelsSrc = Join-Path $LauncherRoot 'ui\assets\models'
if (Test-Path -LiteralPath $modelsSrc -PathType Container) {
    & robocopy $modelsSrc (Join-Path $stageDir 'models') '*.glb' /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -gt 7) { throw "robocopy launcher 3D models failed ($LASTEXITCODE)" }
}

Write-Host "[2/6] Staging standalone Digimon Re-Digitize Re-Code.exe runtime..."
Copy-Item -LiteralPath $RuntimeExe -Destination (Join-Path $gameSubdir 'Digimon Re-Digitize Re-Code.exe') -Force

Write-Host "[3/6] Staging clean localization, subtitles, QR pack, and 4x localized UI textures..."
$srcData = Join-Path $repoRoot 'port\data'

# Strings (EN, PT-BR, and ES localized bundles)
$dstStrings = Join-Path $gameDataDir 'strings'
New-Item -ItemType Directory -Path $dstStrings -Force | Out-Null
foreach ($sFile in @('strings_en_shared.json', 'strings_pt_shared.json', 'strings_es_shared.json')) {
    $sp = Join-Path $srcData "strings\$sFile"
    if (Test-Path -LiteralPath $sp -PathType Leaf) {
        Copy-Item -LiteralPath $sp -Destination (Join-Path $dstStrings $sFile) -Force
    }
}

# Subtitles
$srcSubs = Join-Path $srcData 'subtitles'
if (Test-Path -LiteralPath $srcSubs -PathType Container) {
    & robocopy $srcSubs (Join-Path $gameDataDir 'subtitles') /E /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -gt 7) { throw "robocopy subtitles failed ($LASTEXITCODE)" }
}

# Dynamic UI-font sprite definitions (generated ReCodeUI.ttf is bundled when built locally)
$srcDynSprites = Join-Path $srcData 'textures\dynamic_text_sprites.json'
if (Test-Path -LiteralPath $srcDynSprites -PathType Leaf) {
    $dstTexMeta = Join-Path $gameDataDir 'textures'
    New-Item -ItemType Directory -Path $dstTexMeta -Force | Out-Null
    Copy-Item -LiteralPath $srcDynSprites -Destination (Join-Path $dstTexMeta 'dynamic_text_sprites.json') -Force
}
$srcFont = Join-Path $srcData 'fonts\ReCodeUI.ttf'
if (Test-Path -LiteralPath $srcFont -PathType Leaf) {
    $dstFonts = Join-Path $gameDataDir 'fonts'
    New-Item -ItemType Directory -Path $dstFonts -Force | Out-Null
    Copy-Item -LiteralPath $srcFont -Destination (Join-Path $dstFonts 'ReCodeUI.ttf') -Force
}

# QR Code Pack
$srcQr = Join-Path $srcData 'qr'
if (Test-Path -LiteralPath $srcQr -PathType Container) {
    & robocopy $srcQr (Join-Path $gameDataDir 'qr') /E /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -gt 7) { throw "robocopy qr failed ($LASTEXITCODE)" }
}

# Localized 4x Texture Pack (mods/00040000000AFC00/textures, plus empty romfs/exefs dirs)
$dstModRoot = Join-Path $gameDataDir 'mods\00040000000AFC00'
New-Item -ItemType Directory -Path (Join-Path $dstModRoot 'romfs'), (Join-Path $dstModRoot 'exefs') -Force | Out-Null
$srcTex = Join-Path $srcData 'mods\00040000000AFC00\textures'
if (Test-Path -LiteralPath $srcTex -PathType Container) {
    & robocopy $srcTex (Join-Path $dstModRoot 'textures') /E /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -gt 7) { throw "robocopy textures failed ($LASTEXITCODE)" }
}

# Optional ReArise 3D Models Mod Pack
if ($IncludeReariseMod) {
    $srcRearise = Join-Path $srcData 'mods_available\rearise_models'
    if (Test-Path -LiteralPath $srcRearise -PathType Container) {
        Write-Host "      Including optional ReArise 3D Models mod pack..."
        & robocopy $srcRearise (Join-Path $gameDataDir 'mods_available\rearise_models') /E /NFL /NDL /NJH /NJS /NP | Out-Null
        if ($LASTEXITCODE -gt 7) { throw "robocopy rearise_models failed ($LASTEXITCODE)" }
    }
}

# Clean default recode_config.json (zero host paths, ready for first launch via Digimon Revival.exe)
$cleanConfig = [ordered]@{
    version            = 1
    rom_path           = ""
    language           = "en"
    renderer           = "vulkan"
    resolution_scale   = 3
    fps_60             = $true
    widescreen         = "16:9"
    layout             = "single"
    single_screen_hud  = "auto"
    button_prompts     = "auto"
    cutscene_subtitles = $true
    fullscreen         = $false
    volume             = 1.0
    mute               = $false
    mods               = [ordered]@{
        hd_textures_4x    = $true
        rearise_3d_models = $false
    }
    colosseum          = [ordered]@{
        online_enabled  = $true
        server_url      = "https://api.digimonrevival.com"
        mirror_urls     = @("https://mirror.odmo.dev")
        room_host       = "wss://colosseum.digimonrevival.com/ws/uds"
        streetpass_sync = $true
        tamer_name      = "Taiga"
        qr_image_path   = ""
    }
}
$cleanConfigJson = ($cleanConfig | ConvertTo-Json -Depth 5) + "`n"
[System.IO.File]::WriteAllText((Join-Path $gameDataDir 'recode_config.json'), $cleanConfigJson, [System.Text.UTF8Encoding]::new($false))
[System.IO.File]::WriteAllText((Join-Path $gameDataDir 'lang.txt'), "en`n", [System.Text.UTF8Encoding]::new($false))

# Legal notices & README
foreach ($doc in @('README.md', 'THIRD_PARTY_NOTICES.md')) {
    $dp = Join-Path $repoRoot $doc
    if (Test-Path -LiteralPath $dp -PathType Leaf) {
        Copy-Item -LiteralPath $dp -Destination (Join-Path $stageDir $doc) -Force
    }
}

Write-Host "[4/6] Auditing clean-room hygiene (zero ROM images, zero extracted binaries, zero user saves)..."
$forbiddenExts = @('.3ds', '.cci', '.cxi', '.cia', '.sav', '.pdb', '.lib', '.a', '.o', '.obj')
$forbiddenNames = @('installed_rom.txt', 'code.bin', 'exheader.bin', 'ARCV0.BIN', 'ARCVINFO.BIN', 'd00.bin', 'd01.bin', 'd02.bin')
$leaks = @()
Get-ChildItem -LiteralPath $stageDir -Recurse -File | ForEach-Object {
    if ($forbiddenExts -contains $_.Extension.ToLowerInvariant() -or $forbiddenNames -contains $_.Name) {
        $leaks += $_.FullName
    }
}
if ($leaks.Count -gt 0) {
    throw ("Clean-room audit failed! Forbidden files found in stage:`n" + ($leaks -join "`n"))
}

Write-Host "[5/6] Compressing OTA and full release archives..."
Add-Type -AssemblyName System.IO.Compression.FileSystem

# Build lightweight runtime + data update archive first so its SHA-256 can be recorded in installed_manifest.json inside the full ZIP
$otaStage = Join-Path 'F:\Temp' "recode-ota-stage-$PID"
if (Test-Path -LiteralPath $otaStage) { Remove-Item -LiteralPath $otaStage -Recurse -Force }
New-Item -ItemType Directory -Path (Join-Path $otaStage 'data\strings'), (Join-Path $otaStage 'data\qr'), (Join-Path $otaStage 'data\subtitles'), (Join-Path $otaStage 'data\mods\00040000000AFC00\textures') -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $gameSubdir 'Digimon Re-Digitize Re-Code.exe') -Destination (Join-Path $otaStage 'Digimon Re-Digitize Re-Code.exe') -Force
Copy-Item -LiteralPath $recompLauncherManifest -Destination (Join-Path $otaStage 'recomplauncher.json')
& robocopy $dstStrings (Join-Path $otaStage 'data\strings') /E /NFL /NDL /NJH /NJS /NP | Out-Null
& robocopy (Join-Path $gameDataDir 'qr') (Join-Path $otaStage 'data\qr') /E /NFL /NDL /NJH /NJS /NP | Out-Null
if (Test-Path -LiteralPath (Join-Path $gameDataDir 'subtitles')) {
    & robocopy (Join-Path $gameDataDir 'subtitles') (Join-Path $otaStage 'data\subtitles') /E /NFL /NDL /NJH /NJS /NP | Out-Null
}
if (Test-Path -LiteralPath (Join-Path $gameDataDir 'textures\dynamic_text_sprites.json')) {
    New-Item -ItemType Directory -Path (Join-Path $otaStage 'data\textures') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $gameDataDir 'textures\dynamic_text_sprites.json') -Destination (Join-Path $otaStage 'data\textures\dynamic_text_sprites.json') -Force
}
if (Test-Path -LiteralPath (Join-Path $gameDataDir 'fonts\ReCodeUI.ttf')) {
    New-Item -ItemType Directory -Path (Join-Path $otaStage 'data\fonts') -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $gameDataDir 'fonts\ReCodeUI.ttf') -Destination (Join-Path $otaStage 'data\fonts\ReCodeUI.ttf') -Force
}
if (Test-Path -LiteralPath (Join-Path $dstModRoot 'textures')) {
    & robocopy (Join-Path $dstModRoot 'textures') (Join-Path $otaStage 'data\mods\00040000000AFC00\textures') /E /NFL /NDL /NJH /NJS /NP | Out-Null
}
[System.IO.Compression.ZipFile]::CreateFromDirectory($otaStage, $gameUpdateZipPath, [System.IO.Compression.CompressionLevel]::Optimal, $false)
Remove-Item -LiteralPath $otaStage -Recurse -Force

$otaHash = (Get-FileHash -LiteralPath $gameUpdateZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$otaSize = (Get-Item -LiteralPath $gameUpdateZipPath).Length

$installedManifest = [ordered]@{
    schema_version = 1
    installed      = [ordered]@{
        'digimon-redigitize-recode' = [ordered]@{
            version = $Version
            sha256  = $otaHash
        }
    }
}
[System.IO.File]::WriteAllText((Join-Path $gameDataDir 'installed_manifest.json'), (($installedManifest | ConvertTo-Json -Depth 4) + "`n"), [System.Text.UTF8Encoding]::new($false))

[System.IO.Compression.ZipFile]::CreateFromDirectory($stageDir, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $true)

Write-Host "[6/6] Computing SHA-256 digests and writing manifest.json..."
$fullHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$fullSize = (Get-Item -LiteralPath $zipPath).Length
$launcherHash = (Get-FileHash -LiteralPath $launcherExe -Algorithm SHA256).Hash.ToLowerInvariant()
$runtimeHash = (Get-FileHash -LiteralPath (Join-Path $gameSubdir 'Digimon Re-Digitize Re-Code.exe') -Algorithm SHA256).Hash.ToLowerInvariant()

$manifest = [ordered]@{
    schema_version   = 1
    channel          = 'stable'
    launcher_version = '0.4.0'
    generated_at     = [DateTime]::UtcNow.ToString('o')
    packages         = @(
        [ordered]@{
            id         = 'digimon-redigitize-recode'
            component  = 'runtime_and_localization'
            version    = $Version
            url        = "https://api.digimonrevival.com/releases/Digimon-Re-Digitize-Re-Code-v$Version-update.zip"
            mirror_urls = @("https://mirror.odmo.dev/releases/Digimon-Re-Digitize-Re-Code-v$Version-update.zip")
            sha256     = $otaHash
            size_bytes = $otaSize
            notes_pt   = 'Edição nativa para PC, Widescreen 16:9/21:9, fonte ReCodeUI.ttf, sprites dinâmicos, texturas HD EN/PT-BR, Coliseu Online, troca na nuvem e leitor QR.'
            notes_en   = 'Native PC edition, 16:9/21:9 widescreen, ReCodeUI.ttf font, dynamic UI sprites, HD EN/PT-BR textures, Online Colosseum, cloud card sync, and QR scanner.'
        }
    )
    launcher         = [ordered]@{
        version      = '0.4.0'
        sha256       = $launcherHash
        download_url = "https://api.digimonrevival.com/releases/$pkgName.zip"
    }
    games            = @(
        [ordered]@{
            id                 = 'digimon-redigitize-recode'
            title              = 'Digimon Re:Digitize Re:Code'
            version            = $Version
            executable         = 'Digimon Re-Digitize Re-Code.exe'
            exe_sha256         = $runtimeHash
            package_url        = "https://api.digimonrevival.com/releases/Digimon-Re-Digitize-Re-Code-v$Version-update.zip"
            package_sha256     = $otaHash
            package_size       = $otaSize
            full_bundle_url    = "https://api.digimonrevival.com/releases/$pkgName.zip"
            full_bundle_sha256 = $fullHash
            full_bundle_size   = $fullSize
        }
    )
}
$manifestJson = ($manifest | ConvertTo-Json -Depth 6) + "`n"
[System.IO.File]::WriteAllText($manifestPath, $manifestJson, [System.Text.UTF8Encoding]::new($false))

$sigPath = Join-Path $ReleaseRoot 'manifest.sig'
$privKeyPath = if (-not [string]::IsNullOrWhiteSpace($env:REVIVAL_MANIFEST_PRIVKEY)) {
    $env:REVIVAL_MANIFEST_PRIVKEY
} else {
    Join-Path (Split-Path -Parent $LauncherRoot) 'keys\manifest_ed25519_private.pem'
}
$signScript = Join-Path $repoRoot 'tools\sign_manifest.py'
if ((Test-Path -LiteralPath $privKeyPath -PathType Leaf) -and (Test-Path -LiteralPath $signScript -PathType Leaf)) {
    python -B $signScript sign --manifest $manifestPath --key $privKeyPath --out $sigPath | Write-Host
}

Write-Host "Release package complete:"
Write-Host "  Stage Dir  : $stageDir"
Write-Host "  Full ZIP   : $zipPath ($([Math]::Round($fullSize / 1MB, 2)) MiB, sha256=$fullHash)"
Write-Host "  OTA ZIP    : $gameUpdateZipPath ($([Math]::Round($otaSize / 1MB, 2)) MiB, sha256=$otaHash)"
Write-Host "  Manifest   : $manifestPath"
