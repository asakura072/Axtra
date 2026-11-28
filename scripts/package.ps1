param(
    [string[]]$Target = @(),
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'runtime-layout.ps1')
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $targetDirectory = Join-Path $root 'target'
    $release = Join-Path $targetDirectory 'release'
    $package = Join-Path $targetDirectory 'dist'
    $runtimeBuild = Join-Path $targetDirectory 'build/runtime'
    $trimmedBuild = Join-Path $targetDirectory 'build/runtime-min'
    $cargoFlags = @('--locked')
    if ($Offline) { $cargoFlags += '--offline' }
    $native = Get-AxtraHostTarget
    $runtimeInputs = @(Get-Item -LiteralPath 'Cargo.toml', 'Cargo.lock', 'runtime/Cargo.toml', 'src/abi.rs', 'src/system_apis.rs') +
        @(Get-ChildItem -LiteralPath 'runtime/src' -File -Recurse)
    $runtimeChanged = ($runtimeInputs | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1).LastWriteTimeUtc
    cargo build -p axc -p axtra --bins --release --target-dir $targetDirectory @cargoFlags
    if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }

    New-Item -ItemType Directory -Force -Path $package | Out-Null
    $suffix = if ($native -like '*windows*') { '.exe' } else { '' }
    foreach ($tool in 'axc', 'axtra') {
        Copy-Item -LiteralPath (Join-Path $release "$tool$suffix") -Destination $package
    }
    Copy-Item -LiteralPath 'README.md', 'README.en.md' -Destination $package

    foreach ($triple in @($native) + $Target | Select-Object -Unique) {
        if ($triple -notmatch '^[a-zA-Z0-9_]+(-[a-zA-Z0-9_]+)+$') { throw "Invalid Rust target $triple" }
        $archive = Get-AxtraRuntimeFileName $triple $triple
        $name = Get-AxtraRuntimeFileName $triple $native
        $trimmed = Get-Item -LiteralPath (Join-Path $trimmedBuild "$triple/runtime-release/$archive") -ErrorAction SilentlyContinue
        if ($trimmed -and $trimmed.LastWriteTimeUtc -ge $runtimeChanged) {
            $built = $trimmed.FullName
        } else {
            $runtimeTarget = if ($triple -ne $native) { @('--target', $triple) } else { @() }
            cargo build -p axrt --profile runtime-release --target-dir $runtimeBuild @runtimeTarget @cargoFlags
            if ($LASTEXITCODE -ne 0) { throw "Runtime build failed for $triple." }
            $profile = if ($triple -eq $native) { 'runtime-release' } else { "$triple/runtime-release" }
            $built = Join-Path $runtimeBuild "$profile/$archive"
        }
        Copy-Item -LiteralPath $built -Destination (Join-Path $package $name) -Force
        Copy-Item -LiteralPath $built -Destination (Join-Path $release $name) -Force
    }
    Write-Output $package
} finally {
    Pop-Location
}

