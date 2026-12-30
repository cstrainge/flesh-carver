#!/bin/sh
# Builds the program, makes a signed Mac app of it in target/ and shows that in Finder.
# Run it again after an update. docs/manual/mac-app.md tells how to sign it for other people's Macs:
#
#   SIGN_AS         the certificate's name, "Developer ID Application: ...". Without it, the
#                   app is only sealed: fine on your own Mac, not trusted on others.
#   NOTARY_PROFILE  what `notarytool store-credentials` saved your Apple account as. With it,
#                   Apple checks the app, and target/ also gets a .zip to hand out.
#   UNIVERSAL       set to 1, the app runs on Intel Macs as well. That builds it twice.
set -eu
cd "$(dirname "$0")"

# All there is to change for another program.
crate=flesh-carver
# What people read, in Finder, the Dock and the menu bar.
name="Flesh Carver"
identifier=io.github.cstrainge.flesh-carver
icon=crates/flesh-carver/icon/mac.icns
category=public.app-category.graphics-design
copyright="Copyright © 2026 The FleshCarver contributors. MIT or Apache 2.0."
# What goes into Contents/Resources.
resources="extensions models crates/flesh-creature/pieces LICENSE-MIT LICENSE-APACHE crates/flesh-kernel/THIRD-PARTY.md crates/flesh-carver/fonts/OFL.txt"
# Tools in TypeScript run on V8, which compiles them on the spot. macOS stops that without this.
entitlements=crates/flesh-carver/mac.entitlements
# The files it opens. Leave the ending empty if there are none.
file_ending=flesh
file_kind="Flesh Carver Creature"
file_icon=packaging/mac/creature.icns
# What Finder shows of them. It has a picture for those without one.
preview=packaging/mac/preview

fail() {
    echo "$1" >&2
    exit 1
}

sign_as=${SIGN_AS:--}
notary_profile=${NOTARY_PROFILE:-}
[ "$(uname)" = Darwin ] || fail "A Mac app can only be made on a Mac."
if [ -n "$notary_profile" ] && [ "$sign_as" = - ]; then
    fail "Apple only checks signed apps, so NOTARY_PROFILE needs SIGN_AS too."
fi

export CARGO_TARGET_DIR="$PWD/target"
if [ "${UNIVERSAL:-}" = 1 ]; then
    # Otherwise each half asks for another macOS.
    export MACOSX_DEPLOYMENT_TARGET=11.0
    cargo build --locked --release -p "$crate" --target aarch64-apple-darwin --target x86_64-apple-darwin
    mkdir -p target/universal
    program=target/universal/$crate
    lipo -create -output "$program" \
        "target/aarch64-apple-darwin/release/$crate" "target/x86_64-apple-darwin/release/$crate"
else
    cargo build --release -p "$crate"
    program=target/release/$crate
fi
version=$(cargo pkgid -p "$crate")
version=${version##*[#@]}
# Goes up by itself, so that macOS can tell two builds of a version apart.
build=$(git rev-list --count HEAD 2>/dev/null) || build=$version
# What the linker made it for, so that the two always agree.
oldest_macos=$(otool -l "$program" | awk '$1 == "minos" { print $2; exit }')
[ -n "$oldest_macos" ] || fail "Can't tell which macOS $program needs."

app=target/$name.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$program" "$app/Contents/MacOS/$crate"
cp "$icon" "$app/Contents/Resources/$crate.icns"
for resource in $resources; do
    cp -R "$resource" "$app/Contents/Resources/"
done
# Only there after packaging/licenses.sh, which an app to hand out needs.
[ ! -f target/staged/LIBRARIES.txt ] || cp target/staged/LIBRARIES.txt "$app/Contents/Resources/"
printf 'APPL????' > "$app/Contents/PkgInfo"

files=
if [ -n "$file_ending" ]; then
    cp "$file_icon" "$app/Contents/Resources/"
    file_icon_name=$(basename "$file_icon" .icns)
    files="
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>$file_kind</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>CFBundleTypeIconFile</key>
            <string>$file_icon_name</string>
            <key>LSHandlerRank</key>
            <string>Owner</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>$identifier.$file_ending</string>
            </array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key>
            <string>$identifier.$file_ending</string>
            <key>UTTypeDescription</key>
            <string>$file_kind</string>
            <key>UTTypeIconFile</key>
            <string>$file_icon_name</string>
            <key>UTTypeConformsTo</key>
            <array>
                <string>public.data</string>
                <string>public.content</string>
            </array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key>
                <array>
                    <string>$file_ending</string>
                </array>
            </dict>
        </dict>
    </array>"
fi

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleSupportedPlatforms</key>
    <array>
        <string>MacOSX</string>
    </array>
    <key>CFBundleName</key>
    <string>$name</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundleIdentifier</key>
    <string>$identifier</string>
    <key>CFBundleExecutable</key>
    <string>$crate</string>
    <key>CFBundleIconFile</key>
    <string>$crate</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$build</string>
    <key>NSHumanReadableCopyright</key>
    <string>$copyright</string>
    <key>LSApplicationCategoryType</key>
    <string>$category</string>
    <key>LSMinimumSystemVersion</key>
    <string>$oldest_macos</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>$files
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"

# Makes an extension that macOS asks for what is in a file: NAME POINT CLASS PICTURE...
make_extension() {
    extension=$app/Contents/PlugIns/$1.appex
    point=$2
    class=$3
    mkdir -p "$extension/Contents/MacOS" "$extension/Contents/Resources"
    chips=
    for chip in $(lipo -archs "$program"); do
        chips="$chips -arch $chip"
    done
    # shellcheck disable=SC2086
    xcrun clang $chips -mmacosx-version-min="$oldest_macos" -Os -Wall -Werror -fobjc-arc \
        -fapplication-extension -e _NSExtensionMain -framework Cocoa -framework Quartz \
        -framework QuickLookThumbnailing -o "$extension/Contents/MacOS/$1" "$preview/preview.m"
    cat > "$extension/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundlePackageType</key>
    <string>XPC!</string>
    <key>CFBundleSupportedPlatforms</key>
    <array>
        <string>MacOSX</string>
    </array>
    <key>CFBundleName</key>
    <string>$1</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundleIdentifier</key>
    <string>$identifier.$1</string>
    <key>CFBundleExecutable</key>
    <string>$1</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$build</string>
    <key>LSMinimumSystemVersion</key>
    <string>$oldest_macos</string>
    <key>NSExtension</key>
    <dict>
        <key>NSExtensionPointIdentifier</key>
        <string>$point</string>
        <key>NSExtensionPrincipalClass</key>
        <string>$class</string>
        <key>NSExtensionAttributes</key>
        <dict>
            <key>QLSupportedContentTypes</key>
            <array>
                <string>$identifier.$file_ending</string>
            </array>
            <key>QLSupportsSearchableItems</key>
            <false/>
            <key>QLThumbnailMinimumDimension</key>
            <integer>0</integer>
        </dict>
    </dict>
</dict>
</plist>
PLIST
    plutil -lint -s "$extension/Contents/Info.plist"
    shift 3
    for picture in "$@"; do
        cp "$preview/$picture" "$extension/Contents/Resources/"
    done
}

if [ -n "$file_ending" ] && [ -n "$preview" ]; then
    make_extension preview com.apple.quicklook.preview FleshPreview paper.png steak.png
    make_extension thumbnail com.apple.quicklook.thumbnail FleshThumbnail paper.png
fi

# Files from the internet carry marks that codesign refuses.
xattr -cr "$app"
# Apple only checks apps with the hardened runtime and a time from its own clock.
sign() {
    if [ "$sign_as" = - ]; then
        codesign --force --options runtime --sign - "$@"
    else
        codesign --force --options runtime --timestamp --sign "$sign_as" "$@"
    fi
}
# From the inside out. The extensions say what they have to read, or they see no pictures.
for extension in "$app/Contents/PlugIns/"*.appex; do
    [ ! -d "$extension" ] || sign --entitlements "$preview/preview.entitlements" "$extension"
done
sign --entitlements "$entitlements" "$app"
codesign --verify --strict --deep "$app"

if [ -n "$notary_profile" ]; then
    zip=target/$crate-$version.zip
    answer=target/notary.txt
    rm -f "$zip"
    ditto -c -k --keepParent "$app" "$zip"
    echo "Sending it to Apple. That mostly takes a few minutes."
    xcrun notarytool submit "$zip" --keychain-profile "$notary_profile" --wait > "$answer" 2>&1 || true
    if ! grep -q 'status: Accepted' "$answer"; then
        rm -f "$zip"
        cat "$answer" >&2
        id=$(awk '$1 == "id:" { print $2; exit }' "$answer")
        [ -z "$id" ] || xcrun notarytool log "$id" --keychain-profile "$notary_profile" >&2 || true
        fail "Apple did not accept it."
    fi
    # The app then carries Apple's answer with it, and opens without internet as well. A .zip
    # cannot, so it is made again.
    xcrun stapler staple "$app"
    rm -f "$zip"
    ditto -c -k --keepParent "$app" "$zip"
    spctl --assess --type execute "$app"
    echo "Made $zip, to hand out."
fi

echo "Made $app, version $version ($build). Drag it into Applications to keep it."
if [ "$sign_as" = - ]; then
    echo "Nobody signed it, so other Macs will not trust it. docs/manual/mac-app.md tells how to change that."
fi
# Only for a person: in a build process nobody wants a window to pop up.
if [ -t 1 ]; then
    open -R "$app"
fi
