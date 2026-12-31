#Requires -Version 7.4

<#
.SYNOPSIS
    Builds, packages, and boots a standalone Windows x64 release from a clean checkout.
.PARAMETER RomPath
    An authorized decrypted game image kept outside the checkout.
.PARAMETER WorkDirectory
    A new scratch directory. The caller owns its cleanup after uploading the ZIP.
.PARAMETER TexturePackPath
    The existing localized HD texture directory matching the release checksum manifest.
.PARAMETER Tag
    Optional release tag. Must equal v followed by the app package version.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$RomPath,
    [Parameter(Mandatory)][string]$WorkDirectory,
    [string]$TexturePackPath = $env:RECODE_RELEASE_TEXTURES,
    [string]$Tag
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$repoRoot = Split-Path -Parent $PSScriptRoot
$rom = (Resolve-Path -LiteralPath $RomPath).ProviderPath
$repoPrefix = [IO.Path]::GetFullPath($repoRoot).TrimEnd('\') + '\'
if ($rom.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Keep the release ROM outside the clean checkout.'
}
if (-not $TexturePackPath -or -not (Test-Path -LiteralPath $TexturePackPath -PathType Container)) {
    throw 'Set RECODE_RELEASE_TEXTURES or pass -TexturePackPath for the stable localized HD texture directory.'
}
$textures = (Resolve-Path -LiteralPath $TexturePackPath).ProviderPath
if ($textures.StartsWith($repoPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Keep the release texture source outside the clean checkout.'
}
if (-not [Environment]::Is64BitProcess -or -not $IsWindows) {
    throw 'Standalone releases require Windows x64 PowerShell.'
}
if (Test-Path -LiteralPath $WorkDirectory) {
    throw 'WorkDirectory must be new to prevent reusing local build inputs.'
}
$version = (Select-String -LiteralPath (Join-Path $repoRoot 'app/Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value
if ($Tag -and $Tag -cne "v$version") {
    throw "Release tag must equal v$version, the app package version."
}

foreach ($tool in 'cargo', 'rustc', 'python') {
    Get-Command $tool -ErrorAction Stop | Out-Null
}
$rustVersion = & rustc --version
if ($LASTEXITCODE -ne 0 -or $rustVersion -notmatch '^rustc (\d+\.\d+\.\d+)' -or [version]$Matches[1] -lt [version]'1.95.0') {
    throw 'Rust 1.95 or newer is required.'
}
Write-Host $rustVersion
$rustDetails = & rustc -vV
if ($LASTEXITCODE -ne 0 -or $rustDetails -notcontains 'host: x86_64-pc-windows-msvc') {
    throw 'Use the x86_64-pc-windows-msvc Rust host toolchain.'
}
foreach ($name in 'clang', 'llvm-ar', 'llvm-rc') {
    $tool = Join-Path 'C:/Program Files/LLVM/bin' "$name.exe"
    if (-not (Test-Path -LiteralPath $tool -PathType Leaf)) {
        $tool = (Get-Command $name -ErrorAction Stop).Source
    }
    Set-Variable -Name ($name.Replace('-', '_')) -Value $tool
}

New-Item -ItemType Directory -Path $WorkDirectory | Out-Null
$work = (Resolve-Path -LiteralPath $WorkDirectory).ProviderPath
& (Join-Path $PSScriptRoot 'stage_release_textures.ps1') -TexturePackPath $textures
$venv = Join-Path $work 'python'
& python -m venv $venv
if ($LASTEXITCODE -ne 0) { throw 'Failed to create the release Python environment.' }
$python = Join-Path $venv 'Scripts/python.exe'
& $python -m pip install --disable-pip-version-check -r (Join-Path $repoRoot 'packaging/release-requirements.txt')
if ($LASTEXITCODE -ne 0) { throw 'Failed to install the font generator dependencies.' }

# Generate the native font before app/build.rs embeds the release payload.
$font = Join-Path $repoRoot 'port/data/fonts/ReCodeUI.ttf'
& $python (Join-Path $repoRoot 'tools/build_ui_font_ttf.py') --rom $rom --out $font
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $font -PathType Leaf)) {
    throw 'The native UI font was not generated.'
}
foreach ($relative in @('strings/strings_en_shared.json', 'strings/strings_pt_shared.json', 'strings/strings_es_shared.json', 'textures/dynamic_text_sprites.json')) {
    $path = Join-Path $repoRoot "port/data/$relative"
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing embedded data: $relative" }
    Get-Content -LiteralPath $path -Raw | ConvertFrom-Json | Out-Null
}
$env:DECODE_EMBED_DATA = '1'
$env:CARGO_BUILD_JOBS = [string][Environment]::ProcessorCount
$env:RAYON_NUM_THREADS = $env:CARGO_BUILD_JOBS
$env:CARGO_TARGET_DIR = Join-Path $work 'cargo-target'
$exe = Join-Path $work 'bin/Digimon Re-Digitize Re-Code.exe'
& (Join-Path $PSScriptRoot 'build_standalone.ps1') -RomPath $rom -RecompExe (Join-Path $work 'tools/3dsrecomp.exe') -OutputExe $exe -TempRoot (Join-Path $work 'scratch') -Compiler $clang -Archiver $llvm_ar -Locked
$package = & (Join-Path $PSScriptRoot 'package_standalone.ps1') -ExecutablePath $exe -OutputDirectory (Join-Path (Split-Path -Parent $work) 'dist') -Version $version -TempRoot $work

# Boot the extracted ZIP with no sidecar library and a disposable user-data folder.
$smoke = Join-Path $work 'smoke'
Expand-Archive -LiteralPath $package.ZipPath -DestinationPath $smoke
$env:DECODE_STRICT_NO_INTERP = '1'
$env:RECOMP_LAUNCHER = '1'
$env:RECOMP_DATA_DIR = Join-Path $work 'smoke-data'
$stdout = Join-Path $work 'smoke.stdout.log'
$stderr = Join-Path $work 'smoke.stderr.log'
$psi = [Diagnostics.ProcessStartInfo]::new((Join-Path $smoke 'Digimon Re-Digitize Re-Code.exe'))
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$psi.WorkingDirectory = $smoke
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
foreach ($arg in @($rom, '--data', $env:RECOMP_DATA_DIR, '--no-tui', '--lang', 'en', '--strict-recomp', '--headless', '700', '--mute', '--widescreen', '16:9')) {
    $psi.ArgumentList.Add($arg)
}
$process = [Diagnostics.Process]::Start($psi)
$outTask = $process.StandardOutput.ReadToEndAsync()
$errTask = $process.StandardError.ReadToEndAsync()
try {
    if (-not $process.WaitForExit(180000)) {
        $process.Kill($true)
        $process.WaitForExit()
        throw 'The packaged release did not finish its headless boot within 180 seconds.'
    }
    $outTask.GetAwaiter().GetResult() | Set-Content -LiteralPath $stdout
    $errTask.GetAwaiter().GetResult() | Set-Content -LiteralPath $stderr
    if ($process.ExitCode -ne 0) {
        Get-Content -LiteralPath $stderr -Tail 40 | Write-Host
        throw "The packaged release failed its headless boot (exit $($process.ExitCode))."
    }
    $report = Get-Content -LiteralPath $stdout -Raw
    Write-Host $report
    if ($report -notmatch 'Completed after 700 frames\b' -or $report -notmatch 'interpreted 0\.00%' -or $report -match 'fatal errors:') {
        throw 'The headless report did not confirm 700 frames with zero interpreted instructions.'
    }
    foreach ($relative in @('fonts/ReCodeUI.ttf', 'strings/strings_en_shared.json', 'strings/strings_pt_shared.json', 'strings/strings_es_shared.json')) {
        if (-not (Test-Path -LiteralPath (Join-Path $env:RECOMP_DATA_DIR $relative) -PathType Leaf)) {
            throw "The packaged release did not restore embedded data: $relative"
        }
    }
    foreach ($line in Get-Content -LiteralPath (Join-Path $repoRoot 'packaging/release-textures.sha256')) {
        $parts = $line -split '  ', 2
        $path = Join-Path $env:RECOMP_DATA_DIR "mods/00040000000AFC00/textures/$($parts[1])"
        if (-not (Test-Path -LiteralPath $path -PathType Leaf) -or (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant() -cne $parts[0]) {
            throw "The packaged release did not restore a verified HD texture: $($parts[1])"
        }
    }
}
finally { $process.Dispose() }
Write-Host "Validated release ZIP: $($package.ZipPath)"
