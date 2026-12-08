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
$targetDir = Join-Path $root 'target\release'
$scriptFile = Join-Path $PSScriptRoot 'NBTExplorer.iss'
$distDir = Join-Path $root 'dist'

$cargoManifest = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$workspacePackage = [regex]::Match(
    $cargoManifest,
    '(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\z)'
)
if (-not $workspacePackage.Success) {
    throw 'Could not find [workspace.package] in Cargo.toml.'
}
$versionMatch = [regex]::Match(
    $workspacePackage.Groups[1].Value,
    '(?m)^version\s*=\s*"([^"]+)"'
)
if (-not $versionMatch.Success) {
    throw 'Could not read the workspace package version from Cargo.toml.'
}
$version = $versionMatch.Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+(?:\.\d+)?$') {
    throw "Unsupported version '$version'; expected a numeric version such as 1.0.0."
}

Push-Location $root
try {
    if (-not $SkipBuild) {
        $cargo = Get-Command cargo -ErrorAction Stop
        & $cargo.Source build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE."
        }
    }
} finally {
    Pop-Location
}

foreach ($name in @('nbtexplorer.exe', 'nbtutil.exe')) {
    $path = Join-Path $targetDir $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Missing build output: $path. Run without -SkipBuild first."
    }
}

$compiler = $null
if ($InnoSetupPath) {
    $candidate = $InnoSetupPath
    if (Test-Path -LiteralPath $candidate -PathType Container) {
        $candidate = Join-Path $candidate 'ISCC.exe'
    }
    if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) {
        throw "Inno Setup compiler not found at: $candidate"
    }
    $compiler = (Resolve-Path -LiteralPath $candidate).Path
} else {
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) {
        $compiler = $command.Source
    } else {
        $candidates = @(
            (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
            (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe'),
            (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
            (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe')
        )
        $compiler = $candidates | Where-Object {
            $_ -and (Test-Path -LiteralPath $_ -PathType Leaf)
        } | Select-Object -First 1
    }
}

if (-not $compiler) {
    throw ('Inno Setup 6.5 or newer is required. Install it with:' + [Environment]::NewLine +
          '  winget install --id JRSoftware.InnoSetup -e' + [Environment]::NewLine +
          'Or pass -InnoSetupPath C:\path\to\ISCC.exe.')
}

New-Item -ItemType Directory -Path $distDir -Force | Out-Null
Write-Host "Building NBTExplorer $version Windows installer..."
& $compiler "/DMyAppVersion=$version" $scriptFile
if ($LASTEXITCODE -ne 0) {
    throw "ISCC failed with exit code $LASTEXITCODE."
}

$installer = Join-Path $distDir "NBTExplorer-$version-win64-setup.exe"
if (-not (Test-Path -LiteralPath $installer -PathType Leaf)) {
    throw "The compiler finished but the expected installer was not created: $installer"
}

$hash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant()
$checksum = Join-Path $distDir "NBTExplorer-$version-win64-setup.exe.sha256"
Set-Content -LiteralPath $checksum -Value "$hash  $([IO.Path]::GetFileName($installer))" -Encoding ASCII

Write-Host "Installer: $installer"
Write-Host "SHA256:    $hash"
