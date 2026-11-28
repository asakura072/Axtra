# Builds the runtime against a freshly compiled standard library so linked
# programs carry less code. This needs a nightly toolchain with the `rust-src`
# component:
#
#   rustup toolchain install nightly
#   rustup component add rust-src --toolchain nightly
#
# With -Install the archive is placed next to the compiler in target/release.
# Re-run this script after changing runtime/ to refresh the trimmed archive.
param(
    [string]$Target,
    [switch]$Install
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'runtime-layout.ps1')
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $trimmedBuild = Join-Path $root 'target/build/runtime-min'
    $native = Get-AxtraHostTarget
    if (-not $Target) { $Target = $native }
    if ($Target -notmatch '^[a-zA-Z0-9_]+(-[a-zA-Z0-9_]+)+$') { throw "Invalid Rust target $Target" }
    $previous = $env:RUSTFLAGS
    # `immediate-abort` skips the panic formatting machinery entirely, which is
    # a large part of the standard library that ends up in every program.
    $env:RUSTFLAGS = '-Zunstable-options -Cpanic=immediate-abort'
    $buildStarted = [datetime]::UtcNow
    try {
        cargo +nightly build -p axrt --profile runtime-release --target $Target --target-dir $trimmedBuild '-Zbuild-std=std,panic_abort'
        if ($LASTEXITCODE -ne 0) {
            throw 'the runtime build against a rebuilt std failed'
        }
    } finally {
        if ($null -eq $previous) {
            Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
        } else {
            $env:RUSTFLAGS = $previous
        }
    }

    $filename = Get-AxtraRuntimeFileName $Target $Target
    $archive = Join-Path $trimmedBuild "$Target/runtime-release/$filename"
    if (-not (Test-Path -LiteralPath $archive -PathType Leaf)) {
        throw "the built archive is missing: $archive"
    }
    $built = Get-Item -LiteralPath $archive
    # A successful Cargo cache hit also validates the archive against current inputs.
    if ($built.LastWriteTimeUtc -lt $buildStarted) { $built.LastWriteTimeUtc = $buildStarted }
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
