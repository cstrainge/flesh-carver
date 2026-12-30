#!/bin/sh
# Builds target/downloads/Flesh-Carver-Linux.deb. Run it on the oldest system it is meant for,
# because it needs that one's C library or a newer one. First: packaging/licenses.sh.
set -eu
cd "$(dirname "$0")/../.."

cargo build --locked --release -p flesh-carver
version=$(cargo pkgid -p flesh-carver)
version=${version##*[#@]}

root=$PWD/target/staged/linux
rm -rf "$root"
# The program and what belongs to it.
own=$root/opt/flesh-carver
share=$root/usr/share
mkdir -p "$own" "$root/usr/bin" "$root/DEBIAN" "$share/applications" "$share/mime/packages" \
    "$share/icons/hicolor/256x256/apps" "$share/doc/flesh-carver" target/downloads
install -m 755 -s target/release/flesh-carver "$own/"
install -m 644 LICENSE-MIT LICENSE-APACHE target/staged/LIBRARIES.txt \
    crates/flesh-kernel/THIRD-PARTY.md "$own/"
install -m 644 crates/flesh-carver/fonts/OFL.txt "$own/FONT-LICENSE.txt"
cp -R extensions models "$own/"
chmod -R u=rwX,go=rX "$own/extensions" "$own/models"
ln -s /opt/flesh-carver/flesh-carver "$root/usr/bin/flesh-carver"
install -m 644 packaging/linux/flesh-carver.desktop "$share/applications/"
install -m 644 packaging/linux/flesh-carver.xml "$share/mime/packages/"
install -m 644 crates/flesh-carver/icon/window.png "$share/icons/hicolor/256x256/apps/flesh-carver.png"
for size in 16 24 32 48 256; do
    install -D -m 644 packaging/linux/creature-$size.png \
        "$share/icons/hicolor/${size}x$size/mimetypes/application-x-flesh-carver.png"
done
cat > "$share/doc/flesh-carver/copyright" <<TEXT
Flesh Carver, https://github.com/cstrainge/flesh-carver
Copyright 2026 The FleshCarver contributors. MIT or Apache 2.0, as you like.
Both licenses, and those of all libraries in it, are in /opt/flesh-carver.
TEXT

# Which packages have the libraries that it is linked to, and from which version on.
work=$(mktemp -d)
mkdir "$work/debian"
touch "$work/debian/control"
libraries=$(cd "$work" && dpkg-shlibdeps -O "$own/flesh-carver" | sed 's/^shlibs:Depends=//')
rm -r "$work"
# It looks for these only once it runs: the graphics card, windows on Wayland, and what asks for
# a file.
cat > "$root/DEBIAN/control" <<TEXT
Package: flesh-carver
Version: $version
Architecture: amd64
Maintainer: The FleshCarver contributors <cstrainge@users.noreply.github.com>
Installed-Size: $(du -sk "$root" | cut -f1)
Depends: $libraries, libvulkan1, libwayland-client0
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, zenity
Section: graphics
Priority: optional
Homepage: https://github.com/cstrainge/flesh-carver
Description: Expressive creature design suite
 Sculpt creatures that have bones, muscles and skin, pose them, and take
 them to Blender or a game engine with their rig.
TEXT
dpkg-deb --build --root-owner-group -Zxz "$root" target/downloads/Flesh-Carver-Linux.deb
echo "Made target/downloads/Flesh-Carver-Linux.deb, version $version."
