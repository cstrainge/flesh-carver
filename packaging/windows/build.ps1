# Builds target/downloads/Flesh-Carver-Windows.msi. Needs Rust, .NET and, beside this, the list of
# libraries: packaging/licenses.sh.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot/../.."

# The last version without the "maintenance fee" agreement, which somebody would have to accept.
$wix = '5.0.2'
$staged = 'target/staged/windows'
$target = 'x86_64-pc-windows-msvc'

# With Microsoft's C library inside, or the program would not start where that is missing.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo rustc --locked --release -p flesh-carver --target $target -- `
    -C link-arg=/SUBSYSTEM:WINDOWS -C link-arg=/ENTRY:mainCRTStartup

if (Test-Path $staged) { Remove-Item -Recurse $staged }
New-Item -ItemType Directory -Force $staged, target/downloads | Out-Null
Copy-Item "target/$target/release/flesh-carver.exe" $staged
rustc -C opt-level=s -C strip=symbols -C target-feature=+crt-static --edition 2024 `
    -o "$staged/flesh-carver.com" packaging/windows/console.rs
cargo build --locked --release --manifest-path packaging/windows/explorer/Cargo.toml `
    --target $target --target-dir target/explorer
Copy-Item "target/explorer/$target/release/explorer.dll" "$staged/flesh-carver-explorer.dll"
Copy-Item LICENSE-MIT, LICENSE-APACHE, target/staged/LIBRARIES.txt, crates/flesh-kernel/THIRD-PARTY.md $staged
Copy-Item packaging/windows/creature.ico $staged
Copy-Item -Recurse extensions, models $staged
Copy-Item crates/flesh-carver/fonts/OFL.txt "$staged/FONT-LICENSE.txt"

$version = (cargo pkgid -p flesh-carver) -replace '.*[#@]', ''
dotnet tool update --global wix --version $wix
wix extension add --global "WixToolset.UI.wixext/$wix"
wix build -arch x64 -ext WixToolset.UI.wixext -d "Version=$version" -d "Staged=$(Resolve-Path $staged)" `
    -o target/downloads/Flesh-Carver-Windows.msi packaging/windows/flesh-carver.wxs packaging/windows/pages.wxs
wix msi validate target/downloads/Flesh-Carver-Windows.msi
Write-Output "Made target/downloads/Flesh-Carver-Windows.msi, version $version."
