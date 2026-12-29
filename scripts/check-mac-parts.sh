#!/bin/bash
# Whether these programs only need what comes with them or with macOS, run on macOS 14, and don't have the name of the account
# in them. Give it a folder.
set -uo pipefail
bad=0
# What macOS 14 has, of what these use. Look up any other in Apple's documentation before adding it here.
known=" libSystem.B libz.1 libbz2.1.0 libiconv.2 libxml2.2 libobjc.A libc++.1 libswiftCore libswiftCoreFoundation libswiftDispatch \
libswiftObjectiveC libswiftUniformTypeIdentifiers libswiftos AppKit AudioToolbox AVFAudio AVFoundation ApplicationServices Carbon Cocoa \
CloudKit ColorSync CoreAudio CoreData CoreFoundation CoreGraphics CoreImage CoreMedia CoreServices CoreText CoreVideo Foundation IOKit IOSurface MediaPlayer Metal Network OpenGL \
QuartzCore QuickLookThumbnailing Security Speech SystemConfiguration UniformTypeIdentifiers VideoToolbox WebKit "
say() { echo "WRONG: $1"; bad=1; }
count=0
while IFS= read -r -d '' file; do
  file -b "$file" | grep -q Mach-O || continue
  name=${file#"$1"/}
  count=$((count + 1))
  while read -r other; do
    case $other in
      /usr/lib/* | /System/Library/*)
        other=$(basename "$other" .dylib)
        [[ $known == *" $other "* ]] || say "$name needs $other: does macOS 14 have that?"
        ;;
      @loader_path/*) [ -f "$(dirname "$file")/${other#@loader_path/}" ] || say "$name misses $other" ;;
      @executable_path/../Frameworks/*) find "$1" -path "*Frameworks/$(basename "$other")" | grep -q . || say "$name misses $other" ;;
      *) say "$name needs $other" ;;
    esac
    # Optional ones, which may be missing, aren't in this list.
  done < <(otool -arch arm64 -l "$file" | awk '$1 == "cmd" {needed = $2 == "LC_LOAD_DYLIB" || $2 == "LC_REEXPORT_DYLIB"} needed && $1 == "name" {print $2}')
  least=$(vtool -arch arm64 -show-build "$file" 2> /dev/null | awk '/minos|version/{print $2; exit}')
  [ "$(printf '%s\n14.0\n' "$least" | sort -V | tail -1)" = 14.0 ] || say "$name needs macOS $least"
  grep -qaiF "$(basename "$HOME")" "$file" && say "$name has the name of the account in it"
  codesign --verify --strict "$file" 2> /dev/null || say "$name has no valid signature"
done < <(find "$1" -type f -print0)
[ $count -gt 0 ] || say "there are no programs in $1"
[ $bad = 0 ] && echo "$count programs and libraries are fine"
exit $bad
