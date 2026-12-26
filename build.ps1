# Builds TuneStrip_Setup.exe. Needs Rust (https://rustup.rs) and Python with Pillow (pip install pillow).
#   .\build.ps1        release build
#   .\build.ps1 test   unit tests
$manifest = "$PSScriptRoot\Cargo.toml"
if ($args[0] -eq 'test') { cargo test --release --color never --manifest-path $manifest; exit $LASTEXITCODE }

# keep local folder names out of the exe
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$PSScriptRoot=tunestrip") -join [char]0x1f
cargo build --release --color never --manifest-path $manifest
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$PSScriptRoot\target" }
Copy-Item "$target\release\TuneStrip.exe" "$PSScriptRoot\TuneStrip_Setup.exe" -Force
python "$PSScriptRoot\tools\res.py" "$PSScriptRoot\TuneStrip_Setup.exe" "$PSScriptRoot\assets\icon.ico"
exit $LASTEXITCODE
