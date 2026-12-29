#!/bin/sh
# Installs the disk image the way a person would and starts what is on it. Takes pictures into
# target/pictures. This opens windows and uses the graphics card, so it is for GitHub's Macs.
set -eu
cd "$(dirname "$0")/../.."
pictures=$PWD/target/pictures
creature=$PWD/crates/flesh-viewport/samples/arm.flesh
mkdir -p "$pictures"

hdiutil attach -noautoopen target/downloads/Flesh-Carver-Mac.dmg
disk="/Volumes/Flesh Carver"
[ -L "$disk/Applications" ]
open "$disk"
sleep 5
screencapture -x "$pictures/disk.png" || true
cp -R "$disk/Flesh Carver.app" /Applications/
osascript -e 'tell application "Finder" to close every window' || true
hdiutil detach "$disk" || hdiutil detach -force "$disk"

app="/Applications/Flesh Carver.app"
program="$app/Contents/MacOS/flesh-carver"
codesign --verify --strict --deep "$app"
lipo "$program" -verify_arch arm64 x86_64
[ -f "$app/Contents/Resources/LIBRARIES.txt" ]
# Nothing that only a Mac with developer tools has.
! otool -L "$program" | grep -v ':$' | grep -v '^	/usr/lib/\|^	/System/'
"$program" check "$creature"

# The way Finder does it, so this also tells whether macOS knows whose file it is.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
open "$creature"
cat > target/windows.swift <<'SWIFT'
import CoreGraphics
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
for window in all where window[kCGWindowOwnerName as String] as? String == "Flesh Carver" {
    print(window[kCGWindowBounds as String] ?? "", window[kCGWindowName as String] ?? "")
}
SWIFT
sleep 30
pgrep -fl "$program"
windows=$(swift target/windows.swift)
echo "Windows: $windows"
[ -n "$windows" ]
screencapture -x "$pictures/started.png" || true
sleep 15
pgrep -f "$program" > /dev/null
pkill -f "$program"
echo "It started, opened the creature and stayed open."
