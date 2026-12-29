#!/bin/sh
# Builds target/downloads/Flesh-Carver-Mac.dmg, for Macs with Apple's chips and with Intel's.
# SIGN_AS and NOTARY_PROFILE as in mac-app.sh. First: packaging/licenses.sh. Needs dmgbuild,
# from `pip install dmgbuild`.
set -eu
cd "$(dirname "$0")/../.."

UNIVERSAL=1 ./mac-app.sh
disk=target/downloads/Flesh-Carver-Mac.dmg
mkdir -p target/downloads
rm -f "$disk"
python3 -m dmgbuild -s packaging/mac/disk.py -D app="target/Flesh Carver.app" "Flesh Carver" "$disk"
if [ -n "${SIGN_AS:-}" ]; then
    codesign --timestamp --sign "$SIGN_AS" "$disk"
fi
if [ -n "${NOTARY_PROFILE:-}" ]; then
    # This fails if Apple does not accept it, because then there is nothing to staple.
    xcrun notarytool submit "$disk" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$disk"
fi
echo "Made $disk."
