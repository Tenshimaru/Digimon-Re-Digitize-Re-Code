#Requires -Version 5.1

<#
.SYNOPSIS
    Builds the self-contained single-binary Digimon Re-Digitize Re-Code.exe with AOT C code statically linked.
.DESCRIPTION
    Invokes port/bin/3dsrecomp.exe port against the decrypted .3ds ROM image, staging all
    intermediate C shards, object files, static archives, and Cargo build artifacts under
    an isolated temp directory (TempRoot), merging static and runtime function
    entry hints, applying handwritten C overrides from decomp/overrides/, archiving recomp.lib
    via LLVM Clang + llvm-ar across all logical CPU threads, compiling app with
    --release --features static-recomp, installing Digimon Re-Digitize Re-Code.exe into port/bin/Digimon Re-Digitize Re-Code.exe,
    and cleaning up the scratch directory on exit.
.PARAMETER RomPath
    Path to the decrypted .3ds, .cci, .cxi, or .cia ROM image.
.PARAMETER RecompExe
    Path to the compiled 3dsrecomp.exe binary.
.PARAMETER HintsPath
    Optional path to static symbol/entry hints (default: decomp/symbols/00040000000afc00.hints).
.PARAMETER OverridesPath
    Optional path to handwritten C override file or directory (default: decomp/overrides).
.PARAMETER OutputExe
    Destination path for the standalone Digimon Re-Digitize Re-Code.exe binary (default: port/bin/Digimon Re-Digitize Re-Code.exe).
.PARAMETER TempRoot
    Scratch directory root for intermediate C shards, objects, archives, and Cargo target.
.PARAMETER Compiler
    C compiler executable or command string assigned to CC (defaults to LLVM clang.exe for MSVC COFF compatibility).
.PARAMETER Archiver
    Static library archiver assigned to AR (defaults to LLVM llvm-ar.exe).
.PARAMETER Offline
    Pass --offline to Cargo when building Digimon Re-Digitize Re-Code.exe.
.PARAMETER Locked
    Require the checked-in Cargo lockfiles without resolving dependency updates.
.PARAMETER KeepWorkDir
    Retain the scratch build directory after completion for inspection.
.EXAMPLE
    .\scripts\build_standalone.ps1
.EXAMPLE
    .\scripts\build_standalone.ps1 -Offline
#>

[CmdletBinding()]
param(
    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$RomPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'Digimon World Re-Digitize Decode (Japan).3ds'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$RecompExe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\bin\3dsrecomp.exe'),

    [Parameter()]
    [string]$HintsPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'decomp\symbols\00040000000afc00.hints'),

    [Parameter()]
    [string]$OverridesPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'decomp\overrides'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$OutputExe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\bin\Digimon Re-Digitize Re-Code.exe'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$TempRoot = $(if (Test-Path -LiteralPath 'F:\') { 'F:\Temp' } else { [System.IO.Path]::GetTempPath().TrimEnd('\', '/') }),

    [Parameter()]
    [string]$Compiler = $env:CC,

    [Parameter()]
    [string]$Archiver = $env:AR,

    [Parameter()]
    [switch]$Offline,

    [Parameter()]
    [switch]$Locked,

    [Parameter()]
    [switch]$KeepWorkDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$appManifest = Join-Path $repoRoot 'app\Cargo.toml'

if (-not (Test-Path -LiteralPath $RomPath -PathType Leaf)) {
    throw "ROM file not found: $RomPath"
}
if (-not (Test-Path -LiteralPath $RecompExe -PathType Leaf)) {
    $recompManifest = Join-Path $repoRoot 'vendor\3dsrecomp\Cargo.toml'
    if (-not (Test-Path -LiteralPath $recompManifest -PathType Leaf)) {
        throw "3dsrecomp binary not found ($RecompExe) and source manifest missing ($recompManifest)."
    }
    Write-Host "Building 3dsrecomp from source ($recompManifest)..."
    $recompTargetDir = Join-Path $TempRoot 'decode3ds-recomp-target'
    $savedTarget = $env:CARGO_TARGET_DIR
    $savedJobs = $env:CARGO_BUILD_JOBS
    try {
        $env:CARGO_TARGET_DIR = $recompTargetDir
        $env:CARGO_BUILD_JOBS = [string][Environment]::ProcessorCount
        $cargoArgs = @('build', '--release', '--manifest-path', $recompManifest)
        if ($Locked) { $cargoArgs += '--locked' }
        if ($Offline) { $cargoArgs += '--offline' }
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "Failed to build 3dsrecomp (exit $LASTEXITCODE)."
        }
        $builtRecomp = Join-Path $recompTargetDir 'release\3dsrecomp.exe'
        if (-not (Test-Path -LiteralPath $builtRecomp -PathType Leaf)) {
            throw "Built 3dsrecomp binary not found at: $builtRecomp"
        }
        $recompParent = Split-Path -Parent $RecompExe
        if (-not [string]::IsNullOrWhiteSpace($recompParent)) {
            New-Item -ItemType Directory -Path $recompParent -Force | Out-Null
        }
        Copy-Item -LiteralPath $builtRecomp -Destination $RecompExe -Force
    }
    finally {
        if ($null -eq $savedTarget) { Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue } else { $env:CARGO_TARGET_DIR = $savedTarget }
        if ($null -eq $savedJobs) { Remove-Item Env:CARGO_BUILD_JOBS -ErrorAction SilentlyContinue } else { $env:CARGO_BUILD_JOBS = $savedJobs }
        if (-not $KeepWorkDir -and (Test-Path -LiteralPath $recompTargetDir)) {
            Remove-Item -LiteralPath $recompTargetDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
if (-not (Test-Path -LiteralPath $appManifest -PathType Leaf)) {
    throw "App Cargo manifest not found: $appManifest"
}

$resolvedRom = (Resolve-Path -LiteralPath $RomPath).ProviderPath
$resolvedRecomp = (Resolve-Path -LiteralPath $RecompExe).ProviderPath
$resolvedManifest = (Resolve-Path -LiteralPath $appManifest).ProviderPath

if ([string]::IsNullOrWhiteSpace($Compiler)) {
    $llvmClang = 'C:\Program Files\LLVM\bin\clang.exe'
    if (Test-Path -LiteralPath $llvmClang -PathType Leaf) {
        $Compiler = $llvmClang
    }
    elseif ($cmd = Get-Command -Name 'clang' -ErrorAction SilentlyContinue) {
        $Compiler = $cmd.Source
    }
    elseif (Get-Command -Name 'zig' -ErrorAction SilentlyContinue) {
        $Compiler = 'zig cc'
    }
    elseif ($cmd = Get-Command -Name 'gcc' -ErrorAction SilentlyContinue) {
        $Compiler = $cmd.Source
    }
    else {
        throw 'No C compiler found. Install LLVM Clang, Zig, or MinGW-w64 GCC, or pass -Compiler.'
    }
}

if ([string]::IsNullOrWhiteSpace($Archiver)) {
    $llvmAr = 'C:\Program Files\LLVM\bin\llvm-ar.exe'
    if (Test-Path -LiteralPath $llvmAr -PathType Leaf) {
        $Archiver = $llvmAr
    }
    elseif ($cmd = Get-Command -Name 'llvm-ar' -ErrorAction SilentlyContinue) {
        $Archiver = $cmd.Source
    }
    elseif ($cmd = Get-Command -Name 'ar' -ErrorAction SilentlyContinue) {
        $Archiver = $cmd.Source
    }
}

$workDir = Join-Path $TempRoot 'decode3ds-static'
$portStageDir = Join-Path $workDir 'port-project'
$staticLibDir = Join-Path $workDir 'static_lib'
$cargoTargetDir = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR } else { Join-Path $workDir 'cargo-target' }
$stageTempDir = Join-Path $workDir 'tmp'
$stageAppData = Join-Path $workDir 'appdata'
$stageRecompAppData = Join-Path $stageAppData '3dsrecomp'

if (Test-Path -LiteralPath $workDir) {
    Remove-Item -LiteralPath $workDir -Recurse -Force
}
New-Item -ItemType Directory -Path $portStageDir, $staticLibDir, $cargoTargetDir, $stageTempDir, $stageRecompAppData -Force | Out-Null

$outputParent = Split-Path -Parent $OutputExe
if (-not [string]::IsNullOrWhiteSpace($outputParent)) {
    New-Item -ItemType Directory -Path $outputParent -Force | Out-Null
}

# Merge static decomp hints and runtime-discovered hints without touching host %APPDATA%.
$hintSources = New-Object System.Collections.Generic.List[string]
foreach ($candidate in @(
    $HintsPath,
    (Join-Path $repoRoot 'port\00040000000afc00.hints'),
    (Join-Path $repoRoot 'port\data\00040000000afc00.hints')
)) {
    if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
        $resolvedHint = (Resolve-Path -LiteralPath $candidate).ProviderPath
        if (-not $hintSources.Contains($resolvedHint)) {
            $hintSources.Add($resolvedHint)
        }
    }
}

if ($hintSources.Count -gt 0) {
    $mergedHints = New-Object 'System.Collections.Generic.SortedSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
    foreach ($src in $hintSources) {
        foreach ($line in [System.IO.File]::ReadAllLines($src)) {
            $trimmed = $line.Trim()
            if ($trimmed.Length -gt 0 -and -not $trimmed.StartsWith('#') -and -not $trimmed.StartsWith('=')) {
                [void]$mergedHints.Add($trimmed)
            }
        }
    }
    if ($mergedHints.Count -gt 0) {
        $stagedHintsFile = Join-Path $stageRecompAppData '00040000000AFC00.hints'
        [System.IO.File]::WriteAllLines($stagedHintsFile, $mergedHints)
        Write-Host ("Staged {0} hint address(es) from: {1}" -f $mergedHints.Count, ($hintSources -join ', '))
    }
}

$recompArgs = New-Object System.Collections.Generic.List[string]
$recompArgs.Add('port')
$recompArgs.Add($resolvedRom)
$recompArgs.Add($portStageDir)

$overridesStageDir = Join-Path $workDir 'overrides_stage'
New-Item -ItemType Directory -Path $overridesStageDir -Force | Out-Null

$existingOverrideVas = [System.Collections.Generic.HashSet[uint32]]::new()
if (-not [string]::IsNullOrWhiteSpace($OverridesPath) -and (Test-Path -LiteralPath $OverridesPath)) {
    $resolvedOverrides = (Resolve-Path -LiteralPath $OverridesPath).ProviderPath
    $sourceOverrideFiles = if (Test-Path -LiteralPath $resolvedOverrides -PathType Leaf) {
        @(Get-Item -LiteralPath $resolvedOverrides)
    }
    else {
        @(Get-ChildItem -LiteralPath $resolvedOverrides -Filter '*.c' -File -ErrorAction SilentlyContinue)
    }
    foreach ($cFile in $sourceOverrideFiles) {
        Copy-Item -LiteralPath $cFile.FullName -Destination (Join-Path $overridesStageDir $cFile.Name) -Force
        $rawC = [System.IO.File]::ReadAllText($cFile.FullName)
        foreach ($m in [regex]::Matches($rawC, 'RECOMP_OVERRIDE\(\s*0x([0-9A-Fa-f]+)\s*\)')) {
            [void]$existingOverrideVas.Add([Convert]::ToUInt32($m.Groups[1].Value, 16))
        }
    }
    if ($sourceOverrideFiles.Count -gt 0) {
        Write-Host "Applying C overrides from: $resolvedOverrides"
    }
}

# Seed internal Mobiclip computed-LR / jump-table labels and verified Thumb prologues so 3dsrecomp
# emits first-class AOT entry points even for mid-container assembly labels.
$internalEntrySeeds = @(
    '0x00100AAD', '0x00100AF5', '0x00113F00', '0x00113F5C', '0x00113F80', '0x00113FFC', '0x00114018', '0x00114024',
    '0x001141B4', '0x00114210', '0x00114234', '0x0011428C', '0x001142A8', '0x001143FC', '0x00114458', '0x0011447C',
    '0x001144C4', '0x001144E0', '0x00114624', '0x00114680', '0x001146A4', '0x001146EC', '0x00114708', '0x00114808',
    '0x00114824', '0x0011492C', '0x00114948', '0x00114A50', '0x00114A6C', '0x00114B5C', '0x00114B78', '0x00114C90',
    '0x00114CAC', '0x00114DB4', '0x00114DD0', '0x00114ED0', '0x00114EEC', '0x00114FF4', '0x00115010', '0x00115118',
    '0x00115134', '0x00115224', '0x00115240', '0x00115330', '0x0011534C', '0x00115434', '0x00115450', '0x00115528',
    '0x0011568C', '0x00115754', '0x00115774', '0x00115798', '0x001157B8', '0x001157F8', '0x00115814', '0x00115834',
    '0x00115850', '0x001159E8', '0x00115A0C', '0x00115B6C', '0x00115B94', '0x00115BC0', '0x00115BE8', '0x00115C40',
    '0x00115D78', '0x00115D98', '0x00115DBC', '0x00115DDC', '0x00115DEC', '0x00116848', '0x001177FC', '0x00117820',
    '0x0011A500', '0x0011A55C', '0x0011A580', '0x0011A5FC', '0x0011A618', '0x0011A624', '0x0011A7B4', '0x0011A810',
    '0x0011A834', '0x0011A88C', '0x0011A8A8', '0x0011A9FC', '0x0011AA58', '0x0011AA7C', '0x0011AAC4', '0x0011AAE0',
    '0x0011AC24', '0x0011AC80', '0x0011ACA4', '0x0011ACEC', '0x0011AD08', '0x0011AE08', '0x0011AE24', '0x0011AF2C',
    '0x0011AF48', '0x0011B050', '0x0011B06C', '0x0011B15C', '0x0011B178', '0x0011B290', '0x0011B2AC', '0x0011B3B4',
    '0x0011B3D0', '0x0011B4D0', '0x0011B4EC', '0x0011B5F4', '0x0011B610', '0x0011B718', '0x0011B734', '0x0011B824',
    '0x0011B840', '0x0011B930', '0x0011B94C', '0x0011BA34', '0x0011BA50', '0x0011BB28', '0x0011BC8C', '0x0011BD54',
    '0x0011BD74', '0x0011BD98', '0x0011BDB8', '0x0011BDF8', '0x0011BE14', '0x0011BE34', '0x0011BE50', '0x0011BFE8',
    '0x0011C00C', '0x0011C16C', '0x0011C194', '0x0011C1C0', '0x0011C1E8', '0x0011C240', '0x0011C378', '0x0011C398',
    '0x0011C3BC', '0x0011C3DC', '0x0011C3EC', '0x0011CE48', '0x0011DDFC', '0x0011DE20', '0x00120B00', '0x00120B5C',
    '0x00120B80', '0x00120BFC', '0x00120C18', '0x00120C24', '0x00120DB4', '0x00120E10', '0x00120E34', '0x00120E8C',
    '0x00120EA8', '0x00120FFC', '0x00121058', '0x0012107C', '0x001210C4', '0x001210E0', '0x00121224', '0x00121280',
    '0x001212A4', '0x001212EC', '0x00121308', '0x00121408', '0x00121424', '0x0012152C', '0x00121548', '0x00121650',
    '0x0012166C', '0x0012175C', '0x00121778', '0x00121890', '0x001218AC', '0x001219B4', '0x001219D0', '0x00121AD0',
    '0x00121AEC', '0x00121BF4', '0x00121C10', '0x00121D18', '0x00121D34', '0x00121E24', '0x00121E40', '0x00121F30',
    '0x00121F4C', '0x00122034', '0x00122050', '0x00122128', '0x0012228C', '0x00122354', '0x00122374', '0x00122398',
    '0x001223B8', '0x001223F8', '0x00122414', '0x00122434', '0x00122450', '0x001225E8', '0x0012260C', '0x0012276C',
    '0x00122794', '0x001227C0', '0x001227E8', '0x00122840', '0x00122978', '0x00122998', '0x001229BC', '0x001229DC',
    '0x001229EC', '0x00123448', '0x001243FC', '0x00124420', '0x00330895'
)
$seedLines = New-Object System.Collections.Generic.List[string]
$seedLines.Add('/* Auto-staged AOT entry-label seeds for Mobiclip assembly dispatch and Thumb prologues. */')
$seedLines.Add('#include "overrides.h"')
$seedCount = 0
foreach ($hex in $internalEntrySeeds) {
    $va = [Convert]::ToUInt32($hex.Substring(2), 16)
    if (-not $existingOverrideVas.Contains($va)) {
        $seedLines.Add("RECOMP_OVERRIDE($hex) { TAIL_CALL(RECOMP_ORIGINAL($hex)); }")
        $seedCount++
    }
}
if ($seedCount -gt 0) {
    $seedFile = Join-Path $overridesStageDir '_aot_entry_seeds.c'
    [System.IO.File]::WriteAllLines($seedFile, $seedLines)
}
if (@(Get-ChildItem -LiteralPath $overridesStageDir -Filter '*.c' -File -ErrorAction SilentlyContinue).Count -gt 0) {
    $recompArgs.Add('--overrides')
    $recompArgs.Add($overridesStageDir)
}

$logicalThreads = [Environment]::ProcessorCount
$savedEnv = @{
    CC                    = $env:CC
    AR                    = $env:AR
    TEMP                  = $env:TEMP
    TMP                   = $env:TMP
    APPDATA               = $env:APPDATA
    RAYON_NUM_THREADS     = $env:RAYON_NUM_THREADS
    CARGO_BUILD_JOBS      = $env:CARGO_BUILD_JOBS
    CARGO_TARGET_DIR      = $env:CARGO_TARGET_DIR
    DECODE_STATIC_LIB_DIR = $env:DECODE_STATIC_LIB_DIR
}

try {
    $env:CC = $Compiler
    if (-not [string]::IsNullOrWhiteSpace($Archiver)) {
        $env:AR = $Archiver
    }
    $env:TEMP = $stageTempDir
    $env:TMP = $stageTempDir
    $env:APPDATA = $stageAppData
    $env:RAYON_NUM_THREADS = [string]$logicalThreads
    $env:CARGO_BUILD_JOBS = [string]$logicalThreads
    $env:CARGO_TARGET_DIR = $cargoTargetDir
    $env:DECODE_STATIC_LIB_DIR = $staticLibDir

    Write-Host "Generating and archiving static recomp library using CC='$Compiler' across $logicalThreads logical threads..."
    & $resolvedRecomp @recompArgs
    if ($LASTEXITCODE -ne 0) {
        throw "3dsrecomp port failed with exit code $LASTEXITCODE."
    }

    $builtArchive = Join-Path $portStageDir 'code\librecomp.a'
    if (-not (Test-Path -LiteralPath $builtArchive -PathType Leaf)) {
        throw "Expected static archive was not produced at: $builtArchive"
    }

    $stagedRecompLib = Join-Path $staticLibDir 'recomp.lib'
    Copy-Item -LiteralPath $builtArchive -Destination $stagedRecompLib -Force
    $libMiB = [Math]::Round(((Get-Item -LiteralPath $stagedRecompLib).Length / 1MB), 2)
    Write-Host "Staged static archive $stagedRecompLib ($libMiB MiB)."

    $cargoArgs = New-Object System.Collections.Generic.List[string]
    $cargoArgs.Add('build')
    $cargoArgs.Add('--manifest-path')
    $cargoArgs.Add($resolvedManifest)
    $cargoArgs.Add('--release')
    if ($Locked) { $cargoArgs.Add('--locked') }
    if ($Offline) {
        $cargoArgs.Add('--offline')
    }
    $cargoArgs.Add('--features')
    $cargoArgs.Add('static-recomp')
    $cargoArgs.Add('-j')
    $cargoArgs.Add([string]$logicalThreads)

    Write-Host "Linking standalone single-binary Digimon Re-Digitize Re-Code.exe across $logicalThreads logical threads..."
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --features static-recomp failed with exit code $LASTEXITCODE."
    }

    $builtExe = Join-Path $cargoTargetDir 'release\Digimon-Re-Digitize-Re-Code.exe'
    if (-not (Test-Path -LiteralPath $builtExe -PathType Leaf)) {
        throw "Expected standalone binary was not produced at: $builtExe"
    }

    Copy-Item -LiteralPath $builtExe -Destination $OutputExe -Force
    $resolvedOutExe = (Resolve-Path -LiteralPath $OutputExe).ProviderPath
    $exeBytes = (Get-Item -LiteralPath $resolvedOutExe).Length
    $exeMiB = [Math]::Round($exeBytes / 1MB, 2)
    Write-Host "Installed standalone $resolvedOutExe ($exeBytes bytes / $exeMiB MiB)."
}
finally {
    foreach ($kv in $savedEnv.GetEnumerator()) {
        if ($null -eq $kv.Value) {
            Remove-Item -Path "Env:\$($kv.Key)" -ErrorAction SilentlyContinue
        }
        else {
            Set-Item -Path "Env:\$($kv.Key)" -Value $kv.Value
        }
    }
    if (-not $KeepWorkDir -and (Test-Path -LiteralPath $workDir)) {
        Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
