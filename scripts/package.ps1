param(
    [string[]]$Target = @(),
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $cargoFlags = @('--locked', '--target-dir', 'target')
    if ($Offline) { $cargoFlags += '--offline' }
    $hostLine = rustc -vV | Where-Object { $_ -like 'host: *' }
    if (-not $hostLine) { throw 'Could not determine the installed Rust host.' }
    $native = $hostLine.Substring(6)
    cargo build -p axc --release @cargoFlags
    if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }

    $package = Join-Path $root 'target/dist'
    New-Item -ItemType Directory -Force -Path $package | Out-Null
    $compiler = if ($native -like '*windows*') { 'axc.exe' } else { 'axc' }
    Copy-Item -LiteralPath (Join-Path 'target/release' $compiler) -Destination $package
    Copy-Item -LiteralPath 'README.md', 'README.en.md' -Destination $package

    foreach ($triple in @($native) + $Target | Select-Object -Unique) {
        if ($triple -notmatch '^[a-zA-Z0-9_]+(-[a-zA-Z0-9_]+)+$') { throw "Invalid Rust target $triple" }
        $runtimeTarget = if ($triple -ne $native) { @('--target', $triple) } else { @() }
        cargo build -p axrt --profile runtime-release @runtimeTarget @cargoFlags
        if ($LASTEXITCODE -ne 0) { throw "Runtime build failed for $triple." }
        $profile = if ($triple -eq $native) { 'target/runtime-release' } else { "target/$triple/runtime-release" }
        $archive = if ($triple -like '*-msvc') { 'axrt.lib' } else { 'libaxrt.a' }
        $destination = Join-Path $package "runtime/$triple"
        New-Item -ItemType Directory -Force -Path $destination | Out-Null
        Copy-Item -LiteralPath (Join-Path $profile $archive) -Destination $destination
    }
    Write-Output $package
} finally {
    Pop-Location
}

