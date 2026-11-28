function Get-AxtraHostTarget {
    $hostLine = rustc -vV | Where-Object { $_ -like 'host: *' }
    if (-not $hostLine) { throw 'Could not determine the installed Rust host.' }
    return $hostLine.Substring(6)
}

function Get-AxtraRuntimeFileName([string]$Target, [string]$HostTarget) {
    $usesLib = $Target.EndsWith('-msvc')
    $stem, $extension = if ($usesLib) { 'axrt', 'lib' } else { 'libaxrt', 'a' }
    $arch = ($HostTarget -split '-', 2)[0]
    $peer = if ($HostTarget.EndsWith('-msvc')) { "$arch-unknown-linux-musl" } else { "$arch-pc-windows-msvc" }
    if ($Target -eq $HostTarget -or $Target -eq $peer) {
        return "$stem.$extension"
    }
    return "$stem-$Target.$extension"
}
