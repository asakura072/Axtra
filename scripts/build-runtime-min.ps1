# Builds the runtime against a freshly compiled standard library so linked
# programs carry less code. This needs a nightly toolchain with the `rust-src`
# component:
#
#   rustup toolchain install nightly
#   rustup component add rust-src --toolchain nightly
#
# With -Install the archive is placed where the compiler looks first
# (target/release/runtime/<target>/axrt.lib). Re-run this script after changing
# anything under runtime/ so the installed archive is not stale.
param(
    [string]$Target = 'x86_64-pc-windows-msvc',
    [switch]$Install
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $previous = $env:RUSTFLAGS
    # `immediate-abort` skips the panic formatting machinery entirely, which is
    # a large part of the standard library that ends up in every program.
    $env:RUSTFLAGS = '-Zunstable-options -Cpanic=immediate-abort'
    try {
        cargo +nightly build -p axrt --profile runtime-release --target $Target '-Zbuild-std=std,panic_abort'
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

    $archive = Join-Path $root "target/$Target/runtime-release/axrt.lib"
    if (-not (Test-Path $archive)) {
        throw "the built archive is missing: $archive"
    }
    $size = (Get-Item $archive).Length
    Write-Output "built $archive ($([math]::Round($size / 1MB, 2)) MB)"

    if ($Install) {
        $destination = Join-Path $root "target/release/runtime/$Target"
        New-Item -ItemType Directory -Force -Path $destination | Out-Null
        Copy-Item $archive (Join-Path $destination 'axrt.lib') -Force
        Write-Output "installed to target/release/runtime/$Target/axrt.lib"
        Write-Output 'the compiler picks this archive up before target/release/axrt.lib'
    }
} finally {
    Pop-Location
}
