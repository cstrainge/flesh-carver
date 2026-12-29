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
apt-get install -y -qq --no-install-recommends mesa-vulkan-drivers xvfb xdotool imagemagick procps \
    libglib2.0-bin shared-mime-info desktop-file-utils > /dev/null
desktop-file-validate /usr/share/applications/flesh-carver.desktop
cp "$creature" /tmp/arm.flesh
gio info -a standard::content-type /tmp/arm.flesh | grep -q application/x-flesh-carver
gio mime application/x-flesh-carver | grep -q flesh-carver.desktop

export DISPLAY=:7 GALLIVM_PERF=nopt HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run
mkdir -p -m 700 "$HOME" "$XDG_RUNTIME_DIR"
Xvfb :7 -screen 0 1400x900x24 > /dev/null 2>&1 &
sleep 2
gio open /tmp/arm.flesh &
# A window alone says little, so this waits until there is something in it.
picture=$pictures/linux-$(echo "$1" | tr : -).png
colors=0
for try in $(seq 30); do
    sleep 4
    import -window root "$picture"
    colors=$(identify -format %k "$picture")
    [ "$colors" -lt 5000 ] || break
done
window=$(xdotool search --onlyvisible --class flesh-carver | head -1)
echo "Window after $((try * 4)) seconds: $(xdotool getwindowname "$window"), $colors colors"
[ "$colors" -ge 5000 ] || { export RUST_LOG=info RUST_BACKTRACE=1; ps aux; pkill -x flesh-carver; timeout 60 flesh-carver /tmp/arm.flesh --shot /tmp/s.png --size 400x300; echo "shot $?"; timeout 40 flesh-carver /tmp/arm.flesh; echo "window $?"; apt-get install -y -qq vulkan-tools >/dev/null; vulkaninfo --summary; exit 1; }
xdotool getwindowname "$window" | grep -q arm
sleep 15
import -window root "$picture"
pkill -x flesh-carver

apt-get remove -y -qq flesh-carver > /dev/null
[ ! -e /opt/flesh-carver ]
[ ! -e /usr/bin/flesh-carver ]
echo "It installed, started, opened the creature, stayed open and left nothing behind."
