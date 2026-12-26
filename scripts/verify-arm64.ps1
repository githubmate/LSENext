# Checks that every distributed .exe and .dll was built for the expected
# architecture, by reading its PE header. The file name says ARM64 because that
# is the target that matters most; -Architecture x64 checks the x64 package.
#
# Exit code 0: all files match. 1: a mismatch, an unreadable file, or no files.
param(
    [Parameter(Mandatory = $true)]
    [string[]]$Path,
    [ValidateSet("arm64", "x64")]
    [string]$Architecture = "arm64",
    [switch]$TopLevelOnly
)

$ErrorActionPreference = "Stop"
$machineNames = @{ 0x014C = "x86"; 0x01C4 = "ARM32"; 0x8664 = "x64 or ARM64EC"; 0xAA64 = "ARM64" }
$expected = if ($Architecture -eq "arm64") { 0xAA64 } else { 0x8664 }

function Get-PeMachine {
    param([string]$File)
    $stream = [System.IO.File]::Open($File, "Open", "Read", "ReadWrite, Delete")
    $reader = New-Object System.IO.BinaryReader $stream
    try {
        if ($stream.Length -lt 0x40 -or $reader.ReadUInt16() -ne 0x5A4D) { throw "no DOS header" }
        $stream.Position = 0x3C
        $offset = $reader.ReadUInt32()
        if ($offset + 6 -gt $stream.Length) { throw "truncated PE header" }
        $stream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x00004550) { throw "no PE signature" }
        return [int]$reader.ReadUInt16()
    } finally {
        $reader.Dispose()
    }
}

$files = foreach ($item in $Path) {
    Get-ChildItem -LiteralPath $item -File -Recurse:(-not $TopLevelOnly) |
        Where-Object { $_.Extension -in ".exe", ".dll" }
}
if (-not $files) {
    Write-Host "FAIL no .exe or .dll files found in: $($Path -join ', ')"
    exit 1
}

$failed = 0
foreach ($file in $files) {
    try {
        $machine = Get-PeMachine $file.FullName
        $name = $machineNames[$machine]
        if (-not $name) { $name = "unknown" }
        $detail = "0x{0:X4} {1}" -f $machine, $name
        $ok = $machine -eq $expected
    } catch {
        $detail = "unreadable: $($_.Exception.Message)"
        $ok = $false
    }
    if (-not $ok) { $failed++ }
    Write-Host ("{0} {1}  {2}" -f $(if ($ok) { "ok  " } else { "FAIL" }), $detail, $file.FullName)
}

Write-Host "$(@($files).Count) file(s) checked for $Architecture, $failed failed"
exit $(if ($failed) { 1 } else { 0 })
