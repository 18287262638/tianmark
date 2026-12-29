# PowerShell 7 / Windows. Run from any directory.
[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $buildArgs = @('--release', '--locked')
    if ($Offline) { $buildArgs += '--offline' }
    & .\dev.ps1 fmt --all '--' --check
    & .\dev.ps1 clippy @buildArgs --all-targets --all-features '--' -D warnings
    & .\dev.ps1 test @buildArgs
    & .\build\package.ps1
    Get-FileHash -LiteralPath .\dist\TianMark.exe -Algorithm SHA256 | Format-List
} finally {
    Pop-Location
}
