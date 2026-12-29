$ErrorActionPreference = "Stop"
if (Test-Path "$PSScriptRoot\.tools\cargo\bin\cargo.exe") {
    $env:CARGO_HOME = "$PSScriptRoot\.tools\cargo"
    $env:RUSTUP_HOME = "$PSScriptRoot\.tools\rustup"
    $env:Path = "$env:CARGO_HOME\bin;$env:Path"
    $bin = "$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin"
    if (Test-Path "$bin\self-contained\dlltool.exe") {
        $env:RUSTFLAGS = '-C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes -C debuginfo=0'
        $env:TIANMARK_LLD = "$bin\rust-lld.exe"
        $shim = "$PSScriptRoot\.tools\dlltool.exe"
        if (!(Test-Path $shim) -or (Get-Item "$PSScriptRoot\build\dlltool.rs").LastWriteTime -gt (Get-Item $shim).LastWriteTime) {
            rustc -C linker=rust-lld -C linker-flavor=ld.lld -C link-self-contained=yes "$PSScriptRoot\build\dlltool.rs" -o $shim
            if ($LASTEXITCODE) { throw "Could not build import library helper" }
        }
        $env:Path = "$PSScriptRoot\.tools;$env:Path"
    }
}
$env:CARGO_HTTP_MULTIPLEXING = "false"
# Keep local workspace and registry paths out of release binaries.
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location $PSScriptRoot
try {
    if ($args -contains '--release') {
        $flags = if ($originalFlags) { $originalFlags -split [char]31 } else { $env:RUSTFLAGS -split ' ' }
        $flags = @($flags | Where-Object { $_ })
        $flags += "--remap-path-prefix=$PSScriptRoot=."
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
        $flags += "--remap-path-prefix=$cargoHome=cargo"
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    }
    cargo @args
    if ($LASTEXITCODE) { throw "cargo failed ($LASTEXITCODE)" }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    Pop-Location
}
