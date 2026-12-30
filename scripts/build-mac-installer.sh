#!/bin/bash
# Makes the Mac installer: src-tauri/target/installer/MangoIPTV.dmg. For Macs with an Apple chip.
# First run scripts/build-mac-parts.sh once. It also needs Node 20 and Rust on the PATH.
#
# It isn't signed with a paid Apple account, so people have to click "Open Anyway" the first time. It does get a signature
# without a name ("-"): without that, a Mac calls the app damaged and there is no such button.
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
parts=$project/src-tauri/lib/mac
WORK=${WORK:-/private/tmp/mangoiptv-parts}
name="Mango IPTV Player"
cd "$project"
[ -f "$parts/Frameworks/libmpv.2.dylib" ] || { echo "First run scripts/build-mac-parts.sh"; exit 1; }
[ -s "$project/src-tauri/tmdb-key.txt" ] || echo "There is no src-tauri/tmdb-key.txt, so no artwork from TMDB. See the README."

# Rust and C put the place of their files in the program, which has the name of the account in it.
export CARGO_ENCODED_RUSTFLAGS
CARGO_ENCODED_RUSTFLAGS=$(printf -- '--remap-path-prefix=%s\x1f' "$HOME/.cargo=cargo" "$HOME=home" "$project=mangoiptv")
CARGO_ENCODED_RUSTFLAGS=${CARGO_ENCODED_RUSTFLAGS%$'\x1f'}
export CFLAGS="-ffile-prefix-map=$HOME=home" CXXFLAGS="-ffile-prefix-map=$HOME=home"
export MACOSX_DEPLOYMENT_TARGET=14.0 NG_CLI_ANALYTICS=false
# Its own folder, as other flags would make the development build start all over again.
export CARGO_TARGET_DIR=$project/src-tauri/target/installer
npm run tauri build -- --bundles app --no-sign

app=$CARGO_TARGET_DIR/release/bundle/macos/$name.app
echo "== putting the video parts in"
rm -rf "$app/Contents/Frameworks" && mkdir "$app/Contents/Frameworks"
cp "$parts"/Frameworks/* "$app/Contents/Frameworks"
cp "$parts"/programs/* "$app/Contents/MacOS"
rm -rf "$app/Contents/Resources/licences" && cp -R "$parts/licences" "$app/Contents/Resources/licences"
cp src-tauri/installer/THIRD-PARTY-MAC.txt src-tauri/installer/GPL-3.txt "$app/Contents/Resources/licences"
xattr -cr "$app"

# From the inside out. yt-dlp keeps the signature of its makers.
for file in "$app"/Contents/Frameworks/*.dylib "$app"/Contents/MacOS/{mpv,ffmpeg}; do codesign --force --sign - "$file"; done
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
scripts/check-mac-parts.sh "$app"

echo "== making the installer"
disk=$CARGO_TARGET_DIR/disk
rm -rf "$disk" "$CARGO_TARGET_DIR"/{MangoIPTV,open}.dmg && mkdir -p "$disk/.background"
cp -R "$app" "$disk"
ln -s /Applications "$disk/Applications"
cp src-tauri/installer/mac-background.tiff "$disk/.background/background.tiff"
hdiutil create -quiet -volname "$name" -srcfolder "$disk" -fs HFS+ -format UDRW "$CARGO_TARGET_DIR/open.dmg"
place=$(mktemp -d)
hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$place" "$CARGO_TARGET_DIR/open.dmg"
trap 'hdiutil detach -quiet "$place" 2> /dev/null || true' EXIT
"$WORK/venv/bin/python" -I scripts/mac-installer-window.py "$place" "$name.app"
hdiutil detach -quiet "$place"
trap - EXIT
hdiutil convert -quiet "$CARGO_TARGET_DIR/open.dmg" -format UDZO -imagekey zlib-level=9 -o "$CARGO_TARGET_DIR/MangoIPTV.dmg"
rm -rf "$disk" "$CARGO_TARGET_DIR/open.dmg"
hdiutil verify -quiet "$CARGO_TARGET_DIR/MangoIPTV.dmg"
ls -lh "$CARGO_TARGET_DIR/MangoIPTV.dmg" | awk '{print $5}'
shasum -a 256 "$CARGO_TARGET_DIR/MangoIPTV.dmg" | cut -d' ' -f1
