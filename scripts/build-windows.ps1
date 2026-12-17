[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][ValidateSet("x64", "ARM64")][string]$Arch,
    [string]$OutputDirectory = "dist"
)
$ErrorActionPreference = "Stop"
$binaryFile = Get-Item -LiteralPath $Binary
if ($binaryFile.Name -ne "stwdiu.exe") { throw "Expected stwdiu.exe" }

# Verify the PE machine field before naming the download.
$reader = [IO.BinaryReader]::new($binaryFile.OpenRead())
try {
    $reader.BaseStream.Position = 0x3c
    $reader.BaseStream.Position = $reader.ReadInt32()
    if ($reader.ReadUInt32() -ne 0x4550) { throw "Invalid PE signature" }
    $machine = $reader.ReadUInt16()
    if ($machine -ne @{x64 = 0x8664; ARM64 = 0xaa64}[$Arch]) {
        throw "The executable is not a native $Arch binary"
    }
} finally {
    $reader.Dispose()
}

$version = $binaryFile.VersionInfo.ProductVersion
if (!$version -or ($env:GITHUB_REF_TYPE -eq "tag" -and "v$version" -ne $env:GITHUB_REF_NAME)) {
    throw "Stwdiu version '$version' does not match the release"
}

New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$zip = Join-Path $OutputDirectory "Stwdiu-Windows-$Arch.zip"
Compress-Archive -LiteralPath $binaryFile.FullName -DestinationPath $zip -Force
$testDir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))
try {
    Expand-Archive -LiteralPath $zip -DestinationPath $testDir.FullName
    $exe = Join-Path $testDir.FullName "stwdiu.exe"
    $reported = (& $exe --version | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $reported -ne "stwdiu $version") {
        throw "Packaged executable reported '$reported', expected 'stwdiu $version'"
    }
} finally {
    Remove-Item -LiteralPath $testDir.FullName -Recurse -Force
}
