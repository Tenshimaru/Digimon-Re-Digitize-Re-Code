#Requires -Version 7.0
<#
.SYNOPSIS
    Packages a standalone Windows release and its SHA-256 checksum.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$ExecutablePath,

    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$OutputDirectory,

    [string]$Version = '',

    [ValidateNotNullOrEmpty()]
    [string]$TempRoot = $(if (Test-Path -LiteralPath 'F:\') { 'F:\Temp' } else { [IO.Path]::GetTempPath() })
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$exeName = 'Digimon Re-Digitize Re-Code.exe'
$manifestPath = Join-Path $repoRoot 'packaging/recomplauncher.json'
$noticesPath = Join-Path $repoRoot 'THIRD_PARTY_NOTICES.md'
$cargoPath = Join-Path $repoRoot 'app/Cargo.toml'
foreach ($inputPath in @($ExecutablePath, $manifestPath, $noticesPath, $cargoPath)) {
    if (-not (Test-Path -LiteralPath $inputPath -PathType Leaf)) {
        throw "Required release input not found: $inputPath"
    }
}
$resolvedExe = (Resolve-Path -LiteralPath $ExecutablePath).ProviderPath

$packageSection = [regex]::Match([IO.File]::ReadAllText($cargoPath), '(?ms)^\[package\]\s*\r?\n(.*?)(?=^\[|\z)')
$packageVersion = [regex]::Match($packageSection.Groups[1].Value, '(?m)^version\s*=\s*"([^"]+)"\s*$').Groups[1].Value
$semverPattern = '\A(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?\z'
if ($packageVersion -cnotmatch $semverPattern) {
    throw "app/Cargo.toml does not contain a valid package version: $packageVersion"
}
if ([string]::IsNullOrWhiteSpace($Version)) { $Version = $packageVersion }
if ($Version -cnotmatch $semverPattern -or $Version -cne $packageVersion) {
    throw "Release version must equal the app package version ($packageVersion): $Version"
}

$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
if ($manifest.format -ne 1 -or @($manifest.start.program) -cnotcontains $exeName) {
    throw "Release manifest must support the flat executable path: $exeName"
}

$reader = [IO.BinaryReader]::new([IO.File]::OpenRead($resolvedExe))
try {
    if ($reader.BaseStream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) {
        throw 'Release executable is not a Windows PE file.'
    }
    $reader.BaseStream.Position = 0x3C
    $peOffset = $reader.ReadUInt32()
    if ([long]$peOffset + 26 -gt $reader.BaseStream.Length) { throw 'Invalid PE header offset.' }
    $reader.BaseStream.Position = $peOffset
    if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) {
        throw 'Release executable must target Windows AMD64.'
    }
    $reader.BaseStream.Position = [long]$peOffset + 24
    if ($reader.ReadUInt16() -ne 0x020B) { throw 'Release executable must use PE32+.' }
}
finally { $reader.Dispose() }

$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
[void][IO.Directory]::CreateDirectory($OutputDirectory)
$resolvedOutput = (Resolve-Path -LiteralPath $OutputDirectory).ProviderPath
$zipName = "Digimon-Re-Digitize-Re-Code-v$Version-win-x64.zip"
$zipPath = Join-Path $resolvedOutput $zipName
$checksumPath = "$zipPath.sha256"
foreach ($destination in @($zipPath, $checksumPath)) {
    if (Test-Path -LiteralPath $destination) { throw "Release output already exists: $destination" }
}

$TempRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TempRoot)
[void][IO.Directory]::CreateDirectory($TempRoot)
$resolvedTemp = [IO.Path]::TrimEndingDirectorySeparator((Resolve-Path -LiteralPath $TempRoot).ProviderPath)
$stageName = 'recode-package-' + [guid]::NewGuid().ToString('N')
$stageDir = Join-Path $resolvedTemp $stageName
[void](New-Item -ItemType Directory -Path $stageDir)
try {
    $versionOut = Join-Path $stageDir 'version.stdout.txt'
    $versionErr = Join-Path $stageDir 'version.stderr.txt'
    # --version exits before runtime setup, so validation never opens the game.
    $process = Start-Process -FilePath $resolvedExe -ArgumentList '--version' -WindowStyle Hidden -PassThru -RedirectStandardOutput $versionOut -RedirectStandardError $versionErr
    try {
        if (-not $process.WaitForExit(15000)) {
            $process.Kill($true)
            $process.WaitForExit()
            throw 'Release executable did not exit within 15 seconds for --version.'
        }
        $process.WaitForExit()
        $versionText = [IO.File]::ReadAllText($versionOut).Trim()
        $expectedVersion = "Digimon Re:Digitize Re:Code v$Version (Standalone Native PC Port)"
        if ($process.ExitCode -ne 0 -or $versionText -cne $expectedVersion) {
            throw "Release executable version does not match app/Cargo.toml ($Version). Output: $versionText"
        }
    }
    finally { $process.Dispose() }

    $payloadDir = Join-Path $stageDir 'payload'
    [void](New-Item -ItemType Directory -Path $payloadDir)
    Copy-Item -LiteralPath $resolvedExe -Destination (Join-Path $payloadDir $exeName)
    Copy-Item -LiteralPath $manifestPath -Destination (Join-Path $payloadDir 'recomplauncher.json')
    Copy-Item -LiteralPath $noticesPath -Destination (Join-Path $payloadDir 'THIRD_PARTY_NOTICES.md')
    $stagedZip = Join-Path $stageDir $zipName
    [IO.Compression.ZipFile]::CreateFromDirectory($payloadDir, $stagedZip, [IO.Compression.CompressionLevel]::Optimal, $false)
    $archive = [IO.Compression.ZipFile]::OpenRead($stagedZip)
    try {
        $allowedNames = @($exeName, 'recomplauncher.json', 'THIRD_PARTY_NOTICES.md')
        if ($archive.Entries.Count -ne $allowedNames.Count -or @($archive.Entries | Where-Object { $_.FullName -cnotin $allowedNames }).Count -ne 0) {
            throw 'Release ZIP does not match the three-file allowlist.'
        }
    }
    finally { $archive.Dispose() }

    $checksum = (Get-FileHash -LiteralPath $stagedZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $stagedChecksum = "$stagedZip.sha256"
    [IO.File]::WriteAllText($stagedChecksum, "$checksum  $zipName`n", [Text.Encoding]::ASCII)
    [IO.File]::Move($stagedZip, $zipPath)
    try { [IO.File]::Move($stagedChecksum, $checksumPath) }
    catch {
        Remove-Item -LiteralPath $zipPath -Force
        throw
    }
    [pscustomobject]@{ ZipPath = $zipPath; ChecksumPath = $checksumPath; Version = $Version }
}
finally {
    # Only remove the unique staging directory owned by this invocation.
    $stageItem = Get-Item -LiteralPath $stageDir
    $resolvedStage = $stageItem.FullName
    if ([IO.Path]::TrimEndingDirectorySeparator((Split-Path -Parent $resolvedStage)) -ine $resolvedTemp -or $stageItem.Name -cne $stageName -or ($stageItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Refusing to clean an unexpected staging path: $resolvedStage"
    }
    Remove-Item -LiteralPath $resolvedStage -Recurse -Force
}
