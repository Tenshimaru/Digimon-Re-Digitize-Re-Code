#Requires -Version 5.1

<#
.SYNOPSIS
    Validates and registers a decrypted Digimon World Re:Digitize Decode 3DS ROM for Digimon Re-Digitize Re-Code.exe.
.DESCRIPTION
    Invokes port\bin\Digimon Re-Digitize Re-Code.exe --install to verify TitleID 00040000000AFC00 and NoCrypto=true,
    write port\data\installed_rom.txt, sync port\00040000000afc00.dll into port\data\ when present,
    optionally set the active translation language, and optionally install an ExeFS .ips/.bps patch
    or 3DS LayeredFS mod folder.
.PARAMETER RomPath
    Path to the decrypted .3ds, .cci, .cxi, or .cia ROM image.
.PARAMETER Lang
    Optional active language (ja, en, pt, or path to a custom UTF-8 JSON/TSV strings file).
.PARAMETER Patch
    Optional .ips, .bps, code.bin, exheader.bin, or RomFS/LayeredFS directory to install into port\data\mods\00040000000AFC00\.
.PARAMETER DataDir
    Runtime data directory (default: port\data).
.PARAMETER DecodeExe
    Path to Digimon Re-Digitize Re-Code.exe (default: port\bin\Digimon Re-Digitize Re-Code.exe).
.EXAMPLE
    .\scripts\install_decode.ps1 -RomPath ".\Digimon World Re-Digitize Decode (Japan).3ds"
.EXAMPLE
    .\scripts\install_decode.ps1 -RomPath ".\Decode.3ds" -Lang en
#>

[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateNotNullOrEmpty()]
    [string]$RomPath = (Join-Path (Split-Path -Parent $PSScriptRoot) 'Digimon World Re-Digitize Decode (Japan).3ds'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$Lang,

    [Parameter()]
    [string[]]$Patch,

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$DataDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\data'),

    [Parameter()]
    [ValidateNotNullOrEmpty()]
    [string]$DecodeExe = (Join-Path (Split-Path -Parent $PSScriptRoot) 'port\bin\Digimon Re-Digitize Re-Code.exe')
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $DecodeExe -PathType Leaf)) {
    throw "Digimon Re:Digitize Re:Code binary not found at: $DecodeExe"
}
if (-not (Test-Path -LiteralPath $RomPath -PathType Leaf)) {
    throw "ROM file not found at: $RomPath"
}

$resolvedExe = (Resolve-Path -LiteralPath $DecodeExe).ProviderPath
$resolvedRom = (Resolve-Path -LiteralPath $RomPath).ProviderPath
New-Item -ItemType Directory -Path $DataDir -Force | Out-Null
$resolvedDataDir = (Resolve-Path -LiteralPath $DataDir).ProviderPath

$installArgs = New-Object System.Collections.Generic.List[string]
$installArgs.Add('--install')
$installArgs.Add($resolvedRom)
$installArgs.Add('--data')
$installArgs.Add($resolvedDataDir)

if ($PSBoundParameters.ContainsKey('Lang')) {
    $installArgs.Add('--lang')
    $installArgs.Add($Lang)
}

if ($PSBoundParameters.ContainsKey('Patch') -and $null -ne $Patch) {
    foreach ($item in $Patch) {
        if (-not [string]::IsNullOrWhiteSpace($item)) {
            $resolvedPatch = (Resolve-Path -LiteralPath $item).ProviderPath
            $installArgs.Add('--patch')
            $installArgs.Add($resolvedPatch)
        }
    }
}

$savedTemp = $env:TEMP
$savedTmp = $env:TMP
try {
    if (Test-Path -LiteralPath 'F:\') {
        New-Item -ItemType Directory -Path 'F:\Temp' -Force | Out-Null
        $env:TEMP = 'F:\Temp'
        $env:TMP = 'F:\Temp'
    }

    & $resolvedExe @installArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}
finally {
    if ($null -eq $savedTemp) { Remove-Item -Path Env:\TEMP -ErrorAction SilentlyContinue } else { $env:TEMP = $savedTemp }
    if ($null -eq $savedTmp) { Remove-Item -Path Env:\TMP -ErrorAction SilentlyContinue } else { $env:TMP = $savedTmp }
}
