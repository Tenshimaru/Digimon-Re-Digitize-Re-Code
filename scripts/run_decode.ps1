#Requires -Version 5.1

<#
.SYNOPSIS
    Launches Digimon World Re:Digitize Decode using Digimon Re-Digitize Re-Code.exe.
.DESCRIPTION
    Starts port/bin/Digimon Re-Digitize Re-Code.exe against the installed or specified decrypted .3ds ROM image,
    keeping saves, mods, shader caches, runtime-discovered .hints, and optional dynamic libraries
    self-contained inside port/data/. Supports both standalone statically linked Digimon Re-Digitize Re-Code.exe
    builds (where no external .dll is required) and dynamic 00040000000afc00.dll development builds.
.PARAMETER RomPath
    Optional path to the decrypted .3ds, .cci, .cxi, or .cia ROM image (auto-detected from port/data/installed_rom.txt or workspace root if omitted).
.PARAMETER DecodeExe
    Path to the compiled Digimon Re-Digitize Re-Code.exe runtime binary (default: port\bin\Digimon Re-Digitize Re-Code.exe).
.PARAMETER DataDir
    Self-contained runtime data directory for saves, mods, caches, and hints (default: port\data).
.PARAMETER RecompiledDll
    Optional recompiled DLL synced into DataDir when present or explicitly passed (default: port\00040000000afc00.dll).
.PARAMETER Renderer
    Optional presentation backend override (vulkan, gl, or software).
.PARAMETER Rasterizer
    Optional 3D rasterizer override (hardware or software).
.PARAMETER Scale
    Optional window scale factor relative to the 3DS screens.
.PARAMETER Layout
    Optional screen layout override (single, large_top, side_by_side, stacked, top_only, bottom_only).
.PARAMETER Hud
    Optional single-screen HUD mode override (auto, minimap, pip, deck, hidden).
.PARAMETER Widescreen
    Optional top screen aspect ratio override (off, 16:9, 21:9).
.PARAMETER Lang
    Optional active text language override (ja, en, pt, or JSON/TSV path).
.PARAMETER Vanilla
    Disable all QoL/camera/translation enhancements and widescreen (1:1 original 3DS mode).
.PARAMETER HeadlessFrames
    Run without a window for the specified number of frames and print a runtime report.
.PARAMETER Interpreter
    Force interpreter-only execution even when 00040000000afc00.dll is present.
.PARAMETER Mute
    Disable audio output.
.PARAMETER Fullscreen
    Launch in fullscreen mode.
.PARAMETER New3ds
    Emulate New 3DS hardware mode.
.PARAMETER Profile
    Collect and print a sampling profile.
.PARAMETER ExtraArgs
    Additional raw CLI arguments forwarded directly to the runtime binary.
.EXAMPLE
    .\scripts\run_decode.ps1
.EXAMPLE
    .\scripts\run_decode.ps1 -HeadlessFrames 120 -Mute
#>

[CmdletBinding()]
param(
    [Parameter()]
    [string]$RomPath,

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$DecodeExe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\bin\Digimon Re-Digitize Re-Code.exe'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$DataDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\data'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$RecompiledDll = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\00040000000afc00.dll'),

    [Parameter()]
    [ValidateSet('vulkan', 'gl', 'software')]
    [string]$Renderer,

    [Parameter()]
    [ValidateSet('hardware', 'software')]
    [string]$Rasterizer,

    [Parameter()]
    [ValidateRange(1, 16)]
    [int]$Scale,

    [Parameter()]
    [ValidateSet('single', 'large_top', 'side_by_side', 'stacked', 'top_only', 'bottom_only')]
    [string]$Layout,

    [Parameter()]
    [ValidateSet('auto', 'minimap', 'pip', 'deck', 'hidden')]
    [string]$Hud,

    [Parameter()]
    [ValidateSet('off', '16:9', '21:9')]
    [string]$Widescreen,

    [Parameter()]
    [string]$Lang,

    [Parameter()]
    [switch]$Vanilla,

    [Parameter()]
    [ValidateRange(1, [uint64]::MaxValue)]
    [uint64]$HeadlessFrames,

    [Parameter()]
    [switch]$Interpreter,

    [Parameter()]
    [switch]$Mute,

    [Parameter()]
    [switch]$Fullscreen,

    [Parameter()]
    [switch]$New3ds,

    [Parameter()]
    [switch]$Profile,

    [Parameter(ValueFromRemainingArguments)]
    [string[]]$ExtraArgs
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $DecodeExe -PathType Leaf)) {
    throw "Runtime binary not found: $DecodeExe"
}

$resolvedExe = (Resolve-Path -LiteralPath $DecodeExe).ProviderPath
$exeStem = [System.IO.Path]::GetFileNameWithoutExtension($resolvedExe)
$isStandaloneReCode = ($exeStem -ieq 'Digimon Re-Digitize Re-Code') -or ($exeStem -ieq 'Digimon-Re-Digitize-Re-Code')

New-Item -ItemType Directory -Path $DataDir -Force | Out-Null
$resolvedDataDir = (Resolve-Path -LiteralPath $DataDir).ProviderPath
$activeDataDll = Join-Path $resolvedDataDir '00040000000afc00.dll'

# Sync 00040000000afc00.dll into port/data/ when present on disk so dynamic-library builds keep
# runtime-discovered 00040000000afc00.hints inside port/data/. Standalone static-linked builds
# embed recompiled code directly in Digimon Re-Digitize Re-Code.exe and require no external DLL.
if (Test-Path -LiteralPath $RecompiledDll -PathType Leaf) {
    $srcItem = Get-Item -LiteralPath $RecompiledDll
    $needsSync = (-not (Test-Path -LiteralPath $activeDataDll -PathType Leaf)) -or
        ($srcItem.LastWriteTimeUtc -gt (Get-Item -LiteralPath $activeDataDll).LastWriteTimeUtc) -or
        ($srcItem.Length -ne (Get-Item -LiteralPath $activeDataDll).Length)
    if ($needsSync) {
        Copy-Item -LiteralPath $srcItem.FullName -Destination $activeDataDll -Force
    }
}

$explicitDllPassed = $PSBoundParameters.ContainsKey('RecompiledDll')
if (-not $Interpreter) {
    if ($explicitDllPassed -and -not (Test-Path -LiteralPath $RecompiledDll -PathType Leaf)) {
        throw "Explicitly specified recompiled library not found: $RecompiledDll"
    }
    if (-not $isStandaloneReCode -and -not (Test-Path -LiteralPath $activeDataDll -PathType Leaf)) {
        throw "Recompiled library not found at $activeDataDll (nor at $RecompiledDll). Run .\scripts\build_recomp.ps1 first or pass -Interpreter."
    }
}

$resolvedRom = $null
if (-not [string]::IsNullOrWhiteSpace($RomPath)) {
    if (-not (Test-Path -LiteralPath $RomPath -PathType Leaf)) {
        throw "ROM file not found: $RomPath"
    }
    $resolvedRom = (Resolve-Path -LiteralPath $RomPath).ProviderPath
}
elseif (-not $isStandaloneReCode) {
    $installedRomTxt = Join-Path $resolvedDataDir 'installed_rom.txt'
    $defaultRom = Join-Path (Split-Path -Parent $PSScriptRoot) 'Digimon World Re-Digitize Decode (Japan).3ds'
    if (Test-Path -LiteralPath $installedRomTxt -PathType Leaf) {
        $candidate = (Get-Content -LiteralPath $installedRomTxt -TotalCount 1).Trim()
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            $resolvedRom = (Resolve-Path -LiteralPath $candidate).ProviderPath
        }
    }
    if ($null -eq $resolvedRom) {
        if (-not (Test-Path -LiteralPath $defaultRom -PathType Leaf)) {
            throw "ROM file not found: $defaultRom"
        }
        $resolvedRom = (Resolve-Path -LiteralPath $defaultRom).ProviderPath
    }
}

$launchArgs = New-Object System.Collections.Generic.List[string]
if ($null -ne $resolvedRom) {
    $launchArgs.Add($resolvedRom)
}
$launchArgs.Add('--data')
$launchArgs.Add($resolvedDataDir)

if ($Interpreter) {
    $launchArgs.Add('--interpreter')
}
elseif ($explicitDllPassed) {
    $launchArgs.Add('--recompiled')
    $launchArgs.Add((Resolve-Path -LiteralPath $RecompiledDll).ProviderPath)
}
elseif (-not $isStandaloneReCode -and (Test-Path -LiteralPath $activeDataDll -PathType Leaf)) {
    $launchArgs.Add('--recompiled')
    $launchArgs.Add($activeDataDll)
}

if ($isStandaloneReCode) {
    if ($Vanilla) { $launchArgs.Add('--vanilla') }
    if ($PSBoundParameters.ContainsKey('Lang') -and -not [string]::IsNullOrWhiteSpace($Lang)) {
        $launchArgs.Add('--lang')
        $launchArgs.Add($Lang)
    }
}

if ($PSBoundParameters.ContainsKey('Layout')) {
    $launchArgs.Add('--layout')
    $launchArgs.Add($Layout)
}
if ($PSBoundParameters.ContainsKey('Hud')) {
    $launchArgs.Add('--hud')
    $launchArgs.Add($Hud)
}
if ($PSBoundParameters.ContainsKey('Widescreen')) {
    $launchArgs.Add('--widescreen')
    $launchArgs.Add($Widescreen)
}
if ($PSBoundParameters.ContainsKey('Renderer')) {
    $launchArgs.Add('--renderer')
    $launchArgs.Add($Renderer)
}
if ($PSBoundParameters.ContainsKey('Rasterizer')) {
    $launchArgs.Add('--rasterizer')
    $launchArgs.Add($Rasterizer)
}
if ($PSBoundParameters.ContainsKey('Scale')) {
    $launchArgs.Add('--scale')
    $launchArgs.Add([string]$Scale)
}
if ($PSBoundParameters.ContainsKey('HeadlessFrames')) {
    $launchArgs.Add('--headless')
    $launchArgs.Add([string]$HeadlessFrames)
}
if ($Mute) { $launchArgs.Add('--mute') }
if ($Fullscreen) { $launchArgs.Add('--fullscreen') }
if ($New3ds) { $launchArgs.Add('--new3ds') }
if ($Profile) { $launchArgs.Add('--profile') }

if ($null -ne $ExtraArgs) {
    foreach ($arg in $ExtraArgs) {
        $launchArgs.Add($arg)
    }
}

$savedTemp = $env:TEMP
$savedTmp = $env:TMP
$savedVanilla = $env:DECODE_VANILLA
try {
    if (Test-Path -LiteralPath 'F:\') {
        New-Item -ItemType Directory -Path 'F:\Temp' -Force | Out-Null
        $env:TEMP = 'F:\Temp'
        $env:TMP = 'F:\Temp'
    }
    if (-not $isStandaloneReCode -and $Vanilla) {
        $env:DECODE_VANILLA = '1'
    }

    & $resolvedExe @launchArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}
finally {
    if ($null -eq $savedTemp) { Remove-Item -Path Env:\TEMP -ErrorAction SilentlyContinue } else { $env:TEMP = $savedTemp }
    if ($null -eq $savedTmp) { Remove-Item -Path Env:\TMP -ErrorAction SilentlyContinue } else { $env:TMP = $savedTmp }
    if ($null -eq $savedVanilla) { Remove-Item -Path Env:\DECODE_VANILLA -ErrorAction SilentlyContinue } else { $env:DECODE_VANILLA = $savedVanilla }
}
