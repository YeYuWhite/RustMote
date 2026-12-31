$ErrorActionPreference='Stop'
Set-Location -LiteralPath $PSScriptRoot
$oldFlags=$env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS=("--remap-path-prefix=$env:USERPROFILE=/home/build", "--remap-path-prefix=$PSScriptRoot=/src/rust-mote") -join [char]31
    cargo build --locked --release --target-dir target/portable -j 6
    if ($LASTEXITCODE) {throw 'Build failed'}
    $out='dist/RustMote'
    New-Item -ItemType Directory -Force $out | Out-Null
    Copy-Item target/portable/release/rust-mote.exe "$out/RustMote.exe" -Force
    Copy-Item LICENSE,README.md,SAYHAND_PRIORITY_PREVIEW.md $out -Force
    $binary=[Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path "$out/RustMote.exe").Path))
    if ($binary.Contains($env:USERPROFILE)) {throw 'Build path in binary'}
    Compress-Archive -LiteralPath "$out/RustMote.exe","$out/LICENSE","$out/README.md","$out/SAYHAND_PRIORITY_PREVIEW.md" -DestinationPath 'dist/RustMote-windows-x64.zip' -Force
    Get-FileHash 'dist/RustMote-windows-x64.zip'
} finally { $env:CARGO_ENCODED_RUSTFLAGS=$oldFlags }
