[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$InnoSetupPath
)

$ErrorActionPreference = 'Stop'

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'Windows installers must be built on Windows.'
}

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $cargoArgs = @('xtask', 'dist', '--formats', 'inno')
    if ($SkipBuild) {
        $cargoArgs += '--skip-build'
    }
    if ($InnoSetupPath) {
        $cargoArgs += @('--inno-setup-path', $InnoSetupPath)
    }

    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}
