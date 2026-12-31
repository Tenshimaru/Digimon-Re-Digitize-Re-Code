#Requires -Version 7.4
<#
.SYNOPSIS
    Verifies and stages the existing localized HD texture pack for a release.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$TexturePackPath,
    [string]$Destination = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port/data/mods/00040000000AFC00/textures')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$source = (Resolve-Path -LiteralPath $TexturePackPath).ProviderPath.TrimEnd('\', '/')
$destinationRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination).TrimEnd('\', '/')
$records = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($line in Get-Content -LiteralPath (Join-Path $repoRoot 'packaging/release-textures.sha256')) {
    if ($line -notmatch '^([0-9a-f]{64})  (.+)$') { throw 'Invalid release texture checksum record.' }
    $hash, $relative = $Matches[1], $Matches[2]
    if ([IO.Path]::IsPathRooted($relative) -or $relative.Split([char[]]@('/', '\')) -contains '..' -or -not $records.TryAdd($relative, $hash)) {
        throw "Invalid or duplicate release texture path: $relative"
    }
}
if ($records.Count -eq 0) { throw 'The release texture manifest is empty.' }
$sourceFiles = @(Get-ChildItem -LiteralPath $source -File -Recurse -Force)
if ($sourceFiles.Count -ne $records.Count) { throw "The texture pack must contain exactly $($records.Count) verified files." }
foreach ($file in $sourceFiles) {
    $relative = [IO.Path]::GetRelativePath($source, $file.FullName).Replace('\', '/')
    if (-not $records.ContainsKey($relative) -or (Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant() -cne $records[$relative]) {
        throw "Release texture does not match the stable pack: $relative"
    }
}
if (Test-Path -LiteralPath $destinationRoot) {
    foreach ($file in Get-ChildItem -LiteralPath $destinationRoot -File -Recurse -Force) {
        $relative = [IO.Path]::GetRelativePath($destinationRoot, $file.FullName).Replace('\', '/')
        if (-not $records.ContainsKey($relative)) { throw "Unexpected file in the staged texture pack: $relative" }
    }
}
foreach ($relative in $records.Keys) {
    $inputFile = Join-Path $source $relative
    $outputFile = Join-Path $destinationRoot $relative
    New-Item -ItemType Directory -Path (Split-Path -Parent $outputFile) -Force | Out-Null
    if (-not (Test-Path -LiteralPath $outputFile -PathType Leaf)) { Copy-Item -LiteralPath $inputFile -Destination $outputFile }
    if ((Get-FileHash -LiteralPath $outputFile).Hash.ToLowerInvariant() -cne $records[$relative]) {
        throw "Staged release texture checksum mismatch: $relative"
    }
}
Write-Host "Staged $($records.Count) verified localized HD texture files."
