param(
    [string[]]$Target = @(),
    [switch]$Offline,
    [switch]$LargeRuntime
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
    $smallBuild = Join-Path $targetDirectory 'build/runtime-min'
    $cargoFlags = @('--locked')
    if ($Offline) { $cargoFlags += '--offline' }
    $native = Get-AxtraHostTarget
    $archives = [ordered]@{}

    foreach ($triple in @($native) + $Target | Select-Object -Unique) {
        if ($triple -notmatch '^[a-zA-Z0-9_]+(-[a-zA-Z0-9_]+)+$') { throw "Invalid Rust target $triple" }
        $archive = Get-AxtraRuntimeFileName $triple $triple
        $name = Get-AxtraRuntimeFileName $triple $native
        if ($LargeRuntime) {
            $runtimeTarget = if ($triple -ne $native) { @('--target', $triple) } else { @() }
            cargo build -p axrt --profile runtime-release --target-dir $runtimeBuild @runtimeTarget @cargoFlags
            if ($LASTEXITCODE -ne 0) { throw "Large runtime build failed for $triple." }
            $profile = if ($triple -eq $native) { 'runtime-release' } else { "$triple/runtime-release" }
            $built = Join-Path $runtimeBuild "$profile/$archive"
        } else {
            & (Join-Path $PSScriptRoot 'build-runtime-min.ps1') -Target $triple -Offline:$Offline | Write-Host
            $built = Join-Path $smallBuild "$triple/runtime-release/$archive"
        }
        $archives[$name] = (Get-Item -LiteralPath $built).FullName
    }

    cargo build -p axc -p axship -p axtra --bins --release --target-dir $targetDirectory @cargoFlags
    if ($LASTEXITCODE -ne 0) { throw 'Native build failed.' }

    New-Item -ItemType Directory -Force -Path $package | Out-Null
    $suffix = if ($native -like '*windows*') { '.exe' } else { '' }
    foreach ($tool in 'axc', 'axship', 'axtra') {
        Copy-Item -LiteralPath (Join-Path $release "$tool$suffix") -Destination $package
    }
    Copy-Item -LiteralPath 'README.md', 'README.en.md' -Destination $package
    $docs = Join-Path $package 'docs'
    New-Item -ItemType Directory -Force -Path $docs | Out-Null
    Copy-Item -LiteralPath 'docs/math-api.md' -Destination $docs
    $notices = Join-Path $package 'licenses'
    New-Item -ItemType Directory -Force -Path $notices | Out-Null
    Copy-Item -LiteralPath 'runtime/vendor/yamaquasi/LICENSE' -Destination (Join-Path $notices 'Yamaquasi-BSD-3-Clause.txt')
    if ($native -like '*windows*' -or $Target -like '*windows*') {
        Copy-Item -LiteralPath 'runtime/vendor/NATIVE-WINDOWS-GUI-LICENSE.txt' -Destination $notices
    }
    foreach ($notice in 'LICENSE-MIT', 'LICENSE-APACHE', 'THIRD-PARTY-NOTICES.md') {
        Copy-Item -LiteralPath "runtime/vendor/symplex-notices/$notice" -Destination (Join-Path $notices "Symplex-$notice")
    }

    foreach ($name in $archives.Keys) {
        Copy-Item -LiteralPath $archives[$name] -Destination (Join-Path $package $name) -Force
        Copy-Item -LiteralPath $archives[$name] -Destination (Join-Path $release $name) -Force
    }
    Write-Output $package
} finally {
    Pop-Location
}
