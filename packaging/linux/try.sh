#!/bin/sh
# Installs the package on a bare Debian or Ubuntu, starts it and removes it again. Run it as root
# in a container, in the repository: packaging/linux/try.sh NAME-FOR-THE-PICTURES
set -eu
cd "$(dirname "$0")/../.."
pictures=target/pictures
creature=$PWD/crates/flesh-viewport/samples/arm.flesh
mkdir -p "$pictures"

export DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8
apt-get update -qq
# Its own dependencies come with it, so this tells whether they are complete. The rest is what a
# desktop has: a screen, and a graphics driver that works without a card.
apt-get install -y -qq --no-install-recommends ./target/downloads/Flesh-Carver-Linux.deb > /dev/null
! ldd /opt/flesh-carver/flesh-carver | grep 'not found'
flesh-carver check "$creature"
flesh-carver plugins
[ -f /opt/flesh-carver/LIBRARIES.txt ]
[ -f /opt/flesh-carver/models/mantis.flesh ]
[ -f /opt/flesh-carver/models/parts/claw.flesh ]
. /etc/os-release
newer=
if [ "$VERSION_CODENAME" = bookworm ]; then
    # The driver without a card that Debian 12 came with chokes on our shaders: it was still at it
    # after ten minutes. Real cards have other drivers. This one is Debian's own newer one.
    echo "deb http://deb.debian.org/debian bookworm-backports main" > /etc/apt/sources.list.d/backports.list
    apt-get update -qq
    newer="-t bookworm-backports"
fi
# shellcheck disable=SC2086
apt-get install -y -qq --no-install-recommends $newer mesa-vulkan-drivers > /dev/null
apt-get install -y -qq --no-install-recommends xvfb xdotool imagemagick procps \
    libglib2.0-bin shared-mime-info desktop-file-utils > /dev/null
desktop-file-validate /usr/share/applications/flesh-carver.desktop
mkdir -p "/tmp/Chloë's creatures"
mine="/tmp/Chloë's creatures/my arm é.flesh"
cp "$creature" "$mine"
gio info -a standard::content-type "$mine" | grep -q application/x-flesh-carver
gio mime application/x-flesh-carver | grep -q flesh-carver.desktop
gio info -a standard::icon "$mine" | grep -q application-x-flesh-carver

export DISPLAY=:7 GALLIVM_PERF=nopt HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run
mkdir -p -m 700 "$HOME" "$XDG_RUNTIME_DIR"
Xvfb :7 -screen 0 1400x900x24 > /dev/null 2>&1 &
sleep 2
gio open "$mine" &
# A window alone says little, so this waits until the creature is in it. Before that there is only
# the loading card, and the window does not have the creature's name yet.
picture=$pictures/linux-$(echo "$1" | tr : -).png
colors=0
for try in $(seq 30); do
    sleep 4
    import -window root "$picture"
    colors=$(identify -format %k "$picture")
    window=$(xdotool search --onlyvisible --class flesh-carver | head -1)
    title=$([ -z "$window" ] || xdotool getwindowname "$window")
    case $title in *"my arm é"*) [ "$colors" -lt 5000 ] || break ;; esac
done
echo "Window after $((try * 4)) seconds: $title, $colors colors"
[ "$colors" -ge 5000 ]
echo "$title" | grep -q "my arm é"
sleep 15
import -window root "$picture"
pkill -x flesh-carver

apt-get remove -y -qq flesh-carver > /dev/null
[ ! -e /opt/flesh-carver ]
[ ! -e /usr/bin/flesh-carver ]
! gio info -a standard::content-type "$mine" | grep application/x-flesh-carver
cmp "$creature" "$mine"
echo "It installed, started, opened the creature, stayed open and left nothing behind but the creature."
