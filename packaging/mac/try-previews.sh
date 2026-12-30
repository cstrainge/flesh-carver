#!/bin/sh
# Shows what Finder and Quick Look make of a .flesh file, with the app in /Applications: once
# without a picture of the creature and once with one. Pictures go to target/pictures. This
# writes to the cache of whoever runs it, so it is for GitHub's Macs.
set -eu
cd "$(dirname "$0")/../.."
pictures=$PWD/target/pictures
app="/Applications/Flesh Carver.app"
folder="$HOME/Creatures"
cache="$HOME/Library/Caches/FleshCarver/Portraits/v1"
mkdir -p "$pictures" "$folder" "$cache"

/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
for extension in "$app/Contents/PlugIns/"*.appex; do
    pluginkit -a "$extension"
done
sleep 3
pluginkit -m -A | grep io.github.cstrainge.flesh-carver
[ "$(pluginkit -m -A | grep -c io.github.cstrainge.flesh-carver)" = 2 ]

sample=crates/flesh-viewport/samples/arm.flesh
# Not the sample itself, because the app may have made a picture of that one by now.
{ cat "$sample"; echo; echo; echo; } > "$folder/without.flesh"
{ cat "$sample"; echo; } > "$folder/with.flesh"
# Old enough that nobody waits for a picture of it.
touch -t 202601010000 "$folder/without.flesh" "$folder/with.flesh"
cat > target/previews.swift <<'SWIFT'
import AppKit
import QuickLookThumbnailing
import UniformTypeIdentifiers
let arguments = CommandLine.arguments
if arguments[1] == "name" {
    let text = try Data(contentsOf: URL(fileURLWithPath: arguments[2]))
    let number = text.reduce(UInt64(0xcbf2_9ce4_8422_2325)) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 }
    let name = String(number, radix: 16)
    print(String(repeating: "0", count: 16 - name.count) + name + ".png")
    exit(0)
}
let file = URL(fileURLWithPath: arguments[2])
let type = try file.resourceValues(forKeys: [.contentTypeKey]).contentType!
print("Type:", type, "is text:", type.conforms(to: .text))
if type.conforms(to: .text) { exit(1) }
let size = CGSize(width: 512, height: 512)
let request = QLThumbnailGenerator.Request(fileAt: file, size: size, scale: 1, representationTypes: .thumbnail)
QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { made, error in
    guard let made else { print("No thumbnail:", error!.localizedDescription); exit(arguments[3] == "none" ? 0 : 1) }
    print("Thumbnail:", made.cgImage.width, "by", made.cgImage.height)
    if arguments[3] == "none" { exit(1) }
    let png = NSBitmapImageRep(cgImage: made.cgImage).representation(using: .png, properties: [:])!
    try! png.write(to: URL(fileURLWithPath: arguments[3]))
    exit(0)
}
RunLoop.main.run(until: Date().addingTimeInterval(40))
print("No answer")
exit(1)
SWIFT
swiftc -o target/previews target/previews.swift
cp packaging/clay-ball.png "$cache/$(target/previews name "$folder/with.flesh")"
target/previews thumbnail "$folder/without.flesh" none
target/previews thumbnail "$folder/with.flesh" "$pictures/thumbnail.png"
# Saved just now, and its picture comes a moment later, as it does in the program.
{ cat "$sample"; echo; echo; } > "$folder/saved.flesh"
(sleep 2; cp packaging/clay-ball.png "$cache/$(target/previews name "$folder/saved.flesh")") &
target/previews thumbnail "$folder/saved.flesh" "$pictures/thumbnail-late.png"

for which in without with; do
    qlmanage -p "$folder/$which.flesh" > /dev/null 2>&1 &
    shown=$!
    sleep 8
    screencapture -x "$pictures/preview-$which.png" || true
    kill "$shown" || true
    sleep 1
done
open "$folder"
sleep 5
screencapture -x "$pictures/finder.png" || true
# In columns, Finder has the same preview at the side as the file dialogs.
defaults write com.apple.finder FXPreferredViewStyle clmv
killall Finder
sleep 3
for which in without with; do
    open -R "$folder/$which.flesh"
    sleep 5
    screencapture -x "$pictures/columns-$which.png" || true
done
echo "It is no text to macOS, and shows the creature where there is a picture."
