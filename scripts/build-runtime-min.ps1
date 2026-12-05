# Builds the runtime against a freshly compiled standard library so linked
# programs carry less code. This needs a nightly toolchain with the `rust-src`
# component:
#
#   rustup toolchain install nightly
#   rustup component add rust-src --toolchain nightly
#
# With -Install the archive is placed next to the compiler in target/release.
# Re-run this script after changing runtime/ to refresh the small archive.
param(
    [string]$Target,
    [switch]$Install,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'runtime-layout.ps1')
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $smallBuild = Join-Path $root 'target/build/runtime-min'
    $native = Get-AxtraHostTarget
    if (-not $Target) { $Target = $native }
    if ($Target -notmatch '^[a-zA-Z0-9_]+(-[a-zA-Z0-9_]+)+$') { throw "Invalid Rust target $Target" }
    $cargoFlags = @('--locked')
    if ($Offline) { $cargoFlags += '--offline' }
    $previous = $env:CARGO_ENCODED_RUSTFLAGS
    # `immediate-abort` skips the panic formatting machinery entirely, which is
    # a large part of the standard library that ends up in every program.
    $runtimeFlags = @('-Zunstable-options', '-Cpanic=immediate-abort')
    $rustcOptions = rustc +nightly -C help
    if ($LASTEXITCODE -eq 0 -and ($rustcOptions -match 'symbol-mangling-version.*\bhashed\b')) {
        # Shorten the Rust names stored both in the objects and in the archive index.
        # The Axtra C ABI exports keep their explicit names.
        $runtimeFlags += '-Csymbol-mangling-version=hashed'
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $runtimeFlags -join [char]31
    try {
        cargo +nightly build -p axrt --profile runtime-release --target $Target --target-dir $smallBuild '-Zbuild-std=std,panic_abort' @cargoFlags
        if ($LASTEXITCODE -ne 0) {
            throw "Small runtime build failed for $Target. It requires nightly and rust-src."
        }
    } finally {
        if ($null -eq $previous) {
            Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
        } else {
            $env:CARGO_ENCODED_RUSTFLAGS = $previous
        }
    }

    $filename = Get-AxtraRuntimeFileName $Target $Target
    $archive = Join-Path $smallBuild "$Target/runtime-release/$filename"
    if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
        throw "the built archive is missing: $archive"
    }
    $built = Get-Item -LiteralPath $archive
    $size = $built.Length
    Write-Output "built $archive ($([math]::Round($size / 1MB, 2)) MB)"

    if ($Install) {
        $name = Get-AxtraRuntimeFileName $Target $native
        $destination = Join-Path $root 'target/release'
        New-Item -ItemType Directory -Force -Path $destination | Out-Null
        Copy-Item -LiteralPath $archive -Destination (Join-Path $destination $name) -Force
        Write-Output "installed to target/release/$name"
    }
} finally {
    Pop-Location
}
