#!/bin/sh
# Installs the package on a bare Debian or Ubuntu, starts it and removes it again. Run it as root
# in a container, in the repository: packaging/linux/try.sh NAME-FOR-THE-PICTURES
set -eu
cd "$(dirname "$0")/../.."
pictures=target/pictures
creature=$PWD/crates/flesh-viewport/samples/arm.flesh
mkdir -p "$pictures"

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
# Its own dependencies come with it, so this tells whether they are complete. The rest is what a
# desktop has: a screen, and a graphics driver that works without a card.
apt-get install -y -qq --no-install-recommends ./target/downloads/Flesh-Carver-Linux.deb > /dev/null
! ldd /opt/flesh-carver/flesh-carver | grep 'not found'
flesh-carver check "$creature"
[ -f /opt/flesh-carver/LIBRARIES.txt ]
apt-get install -y -qq --no-install-recommends mesa-vulkan-drivers xvfb xdotool imagemagick \
    xdg-utils shared-mime-info desktop-file-utils > /dev/null
desktop-file-validate /usr/share/applications/flesh-carver.desktop
cp "$creature" /tmp/arm.flesh
[ "$(xdg-mime query filetype /tmp/arm.flesh)" = application/x-flesh-carver ]
[ "$(xdg-mime query default application/x-flesh-carver)" = flesh-carver.desktop ]

export DISPLAY=:7 GALLIVM_PERF=nopt HOME=/tmp/home
mkdir -p "$HOME"
Xvfb :7 -screen 0 1400x900x24 > /dev/null 2>&1 &
sleep 2
xdg-open /tmp/arm.flesh &
sleep 40
window=$(xdotool search --onlyvisible --class flesh-carver | head -1)
echo "Window: $(xdotool getwindowname "$window")"
xdotool getwindowname "$window" | grep -q arm
import -window root "$pictures/linux-$(echo "$1" | tr : -).png"
sleep 10
pkill -x flesh-carver

apt-get remove -y -qq flesh-carver > /dev/null
[ ! -e /opt/flesh-carver ]
[ ! -e /usr/bin/flesh-carver ]
echo "It installed, started, opened the creature, stayed open and left nothing behind."
