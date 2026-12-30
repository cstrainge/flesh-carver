#!/bin/sh
# Installs the disk image the way a person would and starts what is on it. Takes pictures into
# target/pictures. This opens windows and uses the graphics card, so it is for GitHub's Macs.
set -eu
cd "$(dirname "$0")/../.."
pictures=$PWD/target/pictures
# Ends itself in time and says where it was. When GitHub has to end the job, there is no log.
if [ -z "${watched:-}" ]; then
    watched=yes perl -e 'alarm 720; exec @ARGV' sh -x "$0" && exit
    echo "The last line that starts with a + is where it failed or was stuck."
    ps -Ao pid,%cpu,etime,command -r | head -8
    sample flesh-carver 2 2> /dev/null | head -90 || true
    pkill -9 -f "Flesh Carver.app/Contents/MacOS" || true
    exit 1
fi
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
[ -f "$app/Contents/Resources/models/mantis.flesh" ]
[ -f "$app/Contents/Resources/models/parts/claw.flesh" ]
# Nothing that only a Mac with developer tools has.
! otool -L "$program" | grep -v ':$' | grep -v '^	/usr/lib/\|^	/System/'
"$program" check "$creature"
"$program" plugins

# The way Finder does it, so this also tells whether macOS knows whose file it is.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
mkdir -p "$HOME/Chloë's creatures"
mine="$HOME/Chloë's creatures/my arm é.flesh"
cp "$creature" "$mine"

# All of this before the app draws. The graphics card of GitHub's Intel Macs is a virtual one that
# takes minutes to get our shaders ready and then gives up on the first picture. Everything else
# that wants to draw waits for it. So there, this only shows that a window opens.
cat > target/icon.swift <<'SWIFT'
import AppKit
let icon = NSWorkspace.shared.icon(forFile: CommandLine.arguments[1])
icon.size = NSSize(width: 256, height: 256)
let picture = NSBitmapImageRep(data: icon.tiffRepresentation!)!
try picture.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[2]))
SWIFT
swift target/icon.swift "$mine" "$pictures/file-icon.png"
packaging/mac/try-previews.sh
cat > target/windows.swift <<'SWIFT'
import CoreGraphics
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
for window in all where window[kCGWindowOwnerName as String] as? String == "Flesh Carver" {
    print(window[kCGWindowBounds as String] ?? "", window[kCGWindowName as String] ?? "")
}
SWIFT
swiftc -o target/windows target/windows.swift

open "$mine"
sleep 30
pgrep -fl "$program"
windows=$(target/windows)
echo "Windows: $windows"
[ -n "$windows" ]
perl -e 'alarm 60; exec @ARGV' screencapture -x "$pictures/started.png" || true
sleep 15
pgrep -f "$program" > /dev/null
pkill -f "$program"
echo "It started, opened the creature and stayed open."
