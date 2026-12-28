#!/bin/sh
# Makes FleshCarver.app on a Mac and shows it in Finder. Run it again after an update.
set -eu
cd "$(dirname "$0")"

if [ "$(uname)" != Darwin ]; then
    echo "A Mac app can only be made on a Mac." >&2
    exit 1
fi

export CARGO_TARGET_DIR="$PWD/target"
cargo build --release -p flesh-viewport
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)

app=target/FleshCarver.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/flesh-viewport "$app/Contents/MacOS/FleshCarver"
cp crates/flesh-viewport/icon/mac.icns "$app/Contents/Resources/FleshCarver.icns"
cp -R pieces "$app/Contents/Resources/pieces"
cat > "$app/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>FleshCarver</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.cstrainge.flesh-carver</string>
    <key>CFBundleExecutable</key>
    <string>FleshCarver</string>
    <key>CFBundleIconFile</key>
    <string>FleshCarver</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.graphics-design</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
END
# Not signed by anyone. This only seals it, so that macOS sees that it is whole.
codesign --force --sign - "$app"

echo "Made $app. Drag it into Applications to keep it."
open -R "$app"
