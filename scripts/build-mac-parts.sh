#!/bin/bash
# Builds what the Mac app needs to play and record video, and puts it in src-tauri/lib/mac: mpv, ffmpeg and yt-dlp.
# For Macs with an Apple chip. The versions and where they come from are in installer/THIRD-PARTY-MAC.txt.
#
# Homebrew's versions can't be used for this: they need the newest macOS, and ffmpeg's licence there (GPL 3) doesn't go
# together with this app's (GPL 2). Everything here is LGPL or freer, except yt-dlp, which is a separate program.
#
# It needs Apple's Command Line Tools and Python 3.10 or newer. Nothing is installed: all of it stays in $WORK.
set -euo pipefail

project=$(cd "$(dirname "$0")/.." && pwd)
# Not in the home folder, as the name of the account would then end up in the programs.
WORK=${WORK:-/private/tmp/mangoiptv-parts}
PYTHON=${PYTHON:-python3}
export MACOSX_DEPLOYMENT_TARGET=14.0
prefix=/opt/mangoiptv
root=$WORK/root
out=$project/src-tauri/lib/mac
jobs=$(sysctl -n hw.ncpu)

mkdir -p "$WORK"/{get,src,build,bin,pc}
cd "$WORK"

get() { # file, fingerprint, address
  [ -f "get/$1" ] || curl -sfL --retry 3 -o "get/$1" "$3"
  echo "$2  get/$1" | shasum -a 256 -c - > /dev/null || { echo "Not the right file: $1"; exit 1; }
  case $1 in *.tar.*) [ -d "src/${1%.tar.*}" ] || tar xf "get/$1" -C src ;; esac
}
get ffmpeg-8.1.4.tar.xz 8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac \
  https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz
get mpv-0.42.0.tar.gz bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd \
  https://github.com/mpv-player/mpv/archive/refs/tags/v0.42.0.tar.gz
get libplacebo-7.387.0.tar.gz f9e62d3774a9c4cfd198ec3abaa88294aaade2e31c04d5ab02bcf4abc98b1df5 \
  https://github.com/haasn/libplacebo/archive/refs/tags/v7.387.0.tar.gz
get libass-0.17.5.tar.xz 2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc \
  https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz
get harfbuzz-15.2.0.tar.xz e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb \
  https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz
get freetype-2.15.0.tar.xz 93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5 \
  https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz
get fribidi-1.0.18.tar.xz 1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f \
  https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz
get dav1d-1.6.0.tar.xz bf6e056c1260cd0de03bacc41a49c738809750c7c3544ec2629070dc512562b7 \
  https://downloads.videolan.org/pub/videolan/dav1d/1.6.0/dav1d-1.6.0.tar.xz
get lua-5.2.4.tar.gz b9e2e4aad6789b3b63a056d442f7b39f0ecfca3ae0f1fc0ae4e9614401b69f4b \
  https://www.lua.org/ftp/lua-5.2.4.tar.gz
get lame-3.100.tar.gz ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e \
  https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz
get yt-dlp_macos 1f5896e8d8f6a29c97ce1b9831923284cbe852d086a52b9d7286065e5bbed619 \
  https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp_macos

if [ ! -x venv/bin/meson ]; then
  "$PYTHON" -I -m venv venv
  venv/bin/pip install -q --disable-pip-version-check meson==1.13.1 ninja==1.13.2 pkgconf==3.0.7.post0 jinja2==3.1.6 \
    markupsafe==3.0.4 ds-store==1.3.4 mac-alias==2.2.4
fi

# Every part goes through these. "partial-availability" refuses what older versions of macOS don't have yet, as the app would
# otherwise not open there.
for language in cc c++; do
  tool=clang; [ $language = c++ ] && tool=clang++
  printf '#!/bin/bash\nexec %s -arch arm64 -mmacosx-version-min=%s -Werror=partial-availability -ffile-prefix-map="%s"=parts "$@"\n' \
    "/usr/bin/$tool" $MACOSX_DEPLOYMENT_TARGET "$WORK" > bin/mango-$language
  chmod +x bin/mango-$language
done
# Nothing from Homebrew may get in.
export PATH=$WORK/bin:$WORK/venv/bin:/usr/bin:/bin:/usr/sbin:/sbin
export CC=mango-cc CXX=mango-c++ OBJC=mango-cc
# These are put inside mpv, so what they need themselves has to be there too.
printf '#!/bin/bash\nexec "%s" --static "$@"\n' "$WORK/venv/bin/pkgconf" > bin/mango-pkgconf
chmod +x bin/mango-pkgconf
export PKG_CONFIG=mango-pkgconf PKG_CONFIG_PATH=
export PKG_CONFIG_LIBDIR=$root$prefix/lib/pkgconfig:$WORK/pc PKG_CONFIG_SYSROOT_DIR=$root

# Apple's own, which comes without such a file.
printf 'Name: libxml-2.0\nDescription: XML\nVersion: 2.9.13\nLibs: -lxml2\nCflags:\n' > pc/libxml-2.0.pc

build() { # folder, then options
  local name=$1; shift
  [ -f "build/$name.done" ] && return
  echo "== $name"
  rm -rf "build/$name"
  meson setup "build/$name" "src/$name" --prefix=$prefix --libdir=lib --buildtype=release --default-library=static \
    --wrap-mode=nodownload -Db_ndebug=true "$@" > "build/$name.log" 2>&1 || { tail -30 "build/$name.log"; exit 1; }
  ninja -C "build/$name" >> "build/$name.log" 2>&1 || { grep -B2 -A12 "error:\|FAILED" "build/$name.log" | tail -60; exit 1; }
  DESTDIR=$root ninja -C "build/$name" install >> "build/$name.log" 2>&1
  touch "build/$name.done"
}

# "hvf" is only in newer versions of macOS.
build freetype-2.15.0 -Dharfbuzz=disabled -Dpng=disabled -Dbrotli=disabled -Dbzip2=disabled -Dhvf=disabled
build fribidi-1.0.18 -Ddocs=false -Dtests=false -Dbin=false
build harfbuzz-15.2.0 -Dauto_features=disabled
build libass-0.17.5 -Dfontconfig=disabled -Dcoretext=enabled -Dlibunibreak=disabled
build dav1d-1.6.0 -Denable_tools=false -Denable_tests=false

# Two parts of libplacebo come from other projects, and can be missed. Vulkan is a way of drawing that isn't used here.
sed -i '' "/sources += 'vulkan\/stubs.c'/s/sources += .*/sources += []/" src/libplacebo-7.387.0/src/vulkan/meson.build
# And reading numbers can be done by macOS itself.
mkdir -p src/libplacebo-7.387.0/src/include/fast_float
cat > src/libplacebo-7.387.0/src/include/fast_float/fast_float.h <<'END'
#pragma once
#include <cctype>
#include <string>
#include <system_error>
#include <type_traits>
#include <xlocale.h>

namespace fast_float {
struct from_chars_result {
    const char *ptr;
    std::errc ec;
};

template <typename T>
from_chars_result from_chars(const char *first, const char *last, T &value)
{
    std::string text(first, last);
    size_t digits = !text.empty() && text[0] == '-';
    // strtod takes more than from_chars should: spaces, a plus and hexadecimal numbers.
    bool strange = digits >= text.size() || std::isspace((unsigned char) text[digits]) || text[digits] == '+' ||
                   (text[digits] == '0' && digits + 1 < text.size() && (text[digits + 1] | 32) == 'x');
    if (strange)
        return {first, std::errc::invalid_argument};
    char *end = nullptr;
    T result;
    if constexpr (std::is_same_v<T, float>)
        result = strtof_l(text.c_str(), &end, LC_C_LOCALE);
    else
        result = strtod_l(text.c_str(), &end, LC_C_LOCALE);
    if (end == text.c_str())
        return {first, std::errc::invalid_argument};
    value = result;
    return {first + (end - text.c_str()), std::errc()};
}
}
END
build libplacebo-7.387.0 -Dauto_features=disabled -Ddemos=false

if [ ! -f build/lua.done ]; then
  echo "== lua"
  make -C src/lua-5.2.4/src CC=mango-cc SYSCFLAGS="-DLUA_USE_MACOSX" liblua.a > build/lua.log 2>&1
  mkdir -p $root$prefix/{include,lib/pkgconfig}
  cp src/lua-5.2.4/src/{lua,luaconf,lualib,lauxlib}.h $root$prefix/include
  cp src/lua-5.2.4/src/liblua.a $root$prefix/lib
  printf 'Name: lua5.2\nDescription: Lua\nVersion: 5.2.4\nLibs: -L%s/lib -llua\nCflags: -I%s/include\n' $prefix $prefix \
    > $root$prefix/lib/pkgconfig/lua5.2.pc
  touch build/lua.done
fi

# Makes MP3, which speakers get. In a folder of its own, as ffmpeg would otherwise also find its own earlier parts there.
if [ ! -f build/lame.done ]; then
  echo "== lame"
  rm -rf build/lame && mkdir build/lame
  (
    cd build/lame
    ../../src/lame-3.100/configure --prefix="$WORK/lame" --disable-shared --disable-frontend --disable-decoder --disable-dependency-tracking
    make -j"$jobs" install
  ) > build/lame.log 2>&1 || { tail -30 build/lame.log; exit 1; }
  # mpv is told to look for everything that ffmpeg uses.
  cp lame/lib/libmp3lame.a $root$prefix/lib
  touch build/lame.done
fi

if [ ! -f build/ffmpeg.done ]; then
  echo "== ffmpeg"
  rm -rf build/ffmpeg && mkdir build/ffmpeg
  (
    cd build/ffmpeg
    ../../src/ffmpeg-8.1.4/configure --prefix=$prefix --cc=mango-cc --cxx=mango-c++ --objcc=mango-cc --pkg-config=mango-pkgconf \
      --install-name-dir=@rpath --enable-shared --disable-static --disable-autodetect --disable-debug --disable-doc \
      --disable-devices --disable-avdevice --disable-ffplay --disable-ffprobe --enable-pthreads --enable-neon \
      --enable-videotoolbox --enable-audiotoolbox --enable-securetransport --enable-zlib --enable-bzlib --enable-iconv \
      --enable-libxml2 --enable-libdav1d --enable-libmp3lame --extra-libs=-liconv --extra-cflags="-I$WORK/lame/include" \
      --extra-ldflags="-Wl,-headerpad_max_install_names -L$WORK/lame/lib"
    make -j"$jobs"
    make DESTDIR=$root install-libs install-headers install-progs
  ) > build/ffmpeg.log 2>&1 || { tail -30 build/ffmpeg.log; exit 1; }
  touch build/ffmpeg.done
fi

# mpv only knows this kind of layer when it's made with Vulkan, but asks about it anyway.
sed -i '' '/if let metalLayer = layer as? MetalLayer {/,/}/d' src/mpv-0.42.0/video/out/mac/view.swift
# "sysconfdir" is where it looks for settings, so that has to be a place where only an administrator can put any.
build mpv-0.42.0 --default-library=shared --sysconfdir=/etc -Dgpl=false -Dlibmpv=true -Dcplayer=true -Dlua=lua5.2 \
  -Dauto_features=disabled -Dcocoa=enabled -Dcoreaudio=enabled -Davfoundation=enabled -Dgl=enabled -Dgl-cocoa=enabled \
  -Dplain-gl=enabled -Dvideotoolbox-gl=enabled -Dmacos-cocoa-cb=enabled -Dmacos-media-player=enabled -Dswift-build=enabled \
  -Dmacos-10-15-4-features=enabled -Dmacos-11-features=enabled -Dmacos-11-3-features=enabled -Dmacos-12-features=enabled \
  -Diconv=enabled -Dzlib=enabled -Dswift-flags="-target arm64-apple-macos$MACOSX_DEPLOYMENT_TARGET -Xcc -DNDEBUG"

echo "== putting it together"
trap 'echo "That went wrong. See the logs in $WORK/build"' ERR
rm -rf "$out" && mkdir -p "$out"/{Frameworks,programs}
lib=$root$prefix/lib
for name in libmpv.2 libavcodec libavfilter libavformat libavutil libswresample libswscale; do
  # The name that others ask for, such as libavutil.60.dylib.
  file=$(basename "$(otool -D "$lib/$name.dylib" | tail -1)")
  cp -L "$lib/$file" "$out/Frameworks/$file"
done
cp $root$prefix/bin/{mpv,ffmpeg} "$out/programs"
cp get/yt-dlp_macos "$out/programs/yt-dlp"
chmod 755 "$out"/programs/* "$out"/Frameworks/*
for file in "$out"/Frameworks/*.dylib "$out"/programs/{mpv,ffmpeg}; do
  place=@loader_path; [[ $file = */programs/* ]] && place=@executable_path/../Frameworks
  strip -x "$file" 2> /dev/null
  if [[ $file = *.dylib ]]; then install_name_tool -id "@rpath/$(basename "$file")" "$file" 2>> build/names.log; fi
  otool -L "$file" | tail -n +2 | awk '{print $1}' | grep -v '^/usr/lib\|^/System' | sort -u | while read -r other; do
    if [ -f "$out/Frameworks/$(basename "$other")" ]; then
      install_name_tool -change "$other" "$place/$(basename "$other")" "$file" 2>> build/names.log
    fi
  done
  otool -l "$file" | awk '/LC_RPATH/{f=1} f&&/ path /{print $2; f=0}' | sort -u | while read -r path; do
    install_name_tool -delete_rpath "$path" "$file" 2>> build/names.log
  done
  codesign --force --sign - "$file" 2> /dev/null
done
mkdir "$out/licences"
licence() { cp "src/$1" "$out/licences/$2.txt"; }
licence mpv-0.42.0/LICENSE.LGPL mpv
licence mpv-0.42.0/Copyright mpv-copyright
licence ffmpeg-8.1.4/COPYING.LGPLv2.1 ffmpeg
licence ffmpeg-8.1.4/LICENSE.md ffmpeg-parts
licence libplacebo-7.387.0/LICENSE libplacebo
licence libass-0.17.5/COPYING libass
licence harfbuzz-15.2.0/COPYING harfbuzz
licence freetype-2.15.0/docs/FTL.TXT freetype
licence fribidi-1.0.18/COPYING fribidi
licence dav1d-1.6.0/COPYING dav1d
licence lame-3.100/COPYING lame
sed -n '/^\* Copyright/,/^\*\*\*/p' src/lua-5.2.4/src/lua.h > "$out/licences/lua.txt"
"$project/scripts/check-mac-parts.sh" "$out"
