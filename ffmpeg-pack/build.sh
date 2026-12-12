#!/usr/bin/env bash
# Builds the small LGPL FFmpeg used by fileconv's optional audio/video pack.
# Runs in MSYS2 UCRT64 (see .github/workflows/ffmpeg-pack.yml).
# No --enable-gpl and no --enable-nonfree: the result stays LGPL (v3, because
# of --enable-version3), so fileconv itself can stay MIT.
set -euo pipefail

FFMPEG_TAG="${FFMPEG_TAG:-n9.1}"
here="$(cd "$(dirname "$0")" && pwd)"
work="${WORK:-$here/work}"
out="${OUT:-$here/out}"
mkdir -p "$work" "$out"

prefix="$work/prefix"

# LAME (MP3 encoder, LGPL), built here because MSYS2's package also pulls in
# an MP3 decoder library we don't need.
LAME_VERSION=3.100
LAME_SHA256=ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e
if [ ! -f "$prefix/lib/libmp3lame.a" ]; then
  cd "$work"
  curl -fsSL -o lame.tar.gz "https://downloads.sourceforge.net/project/lame/lame/$LAME_VERSION/lame-$LAME_VERSION.tar.gz"
  echo "$LAME_SHA256  lame.tar.gz" | sha256sum -c -
  tar xzf lame.tar.gz
  cd "lame-$LAME_VERSION"
  CFLAGS="-O2 -std=gnu17" ./configure --prefix="$prefix" --host=x86_64-w64-mingw32 \
    --disable-shared --enable-static --disable-frontend --disable-decoder \
    --disable-gtktest --disable-analyzer-hooks
  make -j"$(nproc)"
  make install
fi

if [ ! -d "$work/ffmpeg" ]; then
  git clone --quiet --depth 1 --branch "$FFMPEG_TAG" https://git.ffmpeg.org/ffmpeg.git "$work/ffmpeg"
fi
cd "$work/ffmpeg"

decoders=(
  # audio
  aac aac_fixed aac_latm ac3 eac3 alac flac mp1 mp2 mp3 mp3float opus vorbis
  wmav1 wmav2 wmapro wmalossless dca truehd mlp ape wavpack tta
  amrnb amrwb gsm gsm_ms 'pcm_*' 'adpcm_*'
  # video
  h264 hevc mpeg4 msmpeg4v1 msmpeg4v2 msmpeg4v3 h263 h263p mpeg1video mpeg2video
  vp8 vp9 libdav1d theora mjpeg gif png prores dvvideo wmv1 wmv2 wmv3 vc1
  flv rawvideo cinepak msvideo1 indeo3 indeo5 svq1 svq3 huffyuv ffv1 qtrle
)
encoders=(
  libmp3lame pcm_s16le pcm_s24le flac libvorbis libopus aac_mf
  h264_mf libvpx_vp9 mpeg4 gif
  wrapped_avframe  # only for the smoke test's "-f null" decode checks
)
demuxers=(
  mov matroska avi asf flv mpegps mpegts mp3 aac ac3 eac3 flac ogg wav w64 aiff
  caf ape wv tta amr dts truehd mlp gif h264 hevc m4v mpegvideo
  'pcm_*' au voc rawvideo
)
muxers=( mp3 wav flac ogg ipod mp4 matroska webm avi gif null )
filters=(
  aresample aformat anull null format scale fps split palettegen paletteuse
  transpose hflip vflip setsar crop pad
)

join() { local IFS=,; echo "$*"; }

./configure \
  --prefix="$prefix" \
  --arch=x86_64 --target-os=mingw32 \
  --enable-version3 \
  --disable-debug --disable-doc --disable-network \
  --disable-ffplay --disable-ffprobe \
  --disable-autodetect --enable-mediafoundation --enable-w32threads \
  --disable-everything \
  --enable-libmp3lame --enable-libvorbis --enable-libopus --enable-libvpx --enable-libdav1d \
  --enable-decoder="$(join "${decoders[@]}")" \
  --enable-encoder="$(join "${encoders[@]}")" \
  --enable-demuxer="$(join "${demuxers[@]}")" \
  --enable-muxer="$(join "${muxers[@]}")" \
  --enable-filter="$(join "${filters[@]}")" \
  --enable-parsers --enable-bsfs \
  --enable-protocol=file,pipe \
  --pkg-config-flags=--static \
  --extra-cflags="-I$prefix/include" \
  --extra-ldflags="-static -L$prefix/lib" \
  || { tail -40 ffbuild/config.log; exit 1; }

make -j"$(nproc)"
strip ffmpeg.exe

cp ffmpeg.exe "$out/ffmpeg.exe"
cp COPYING.LGPLv3 "$out/"

# The LGPL asks for the exact source of what we ship: FFmpeg and LAME.
# The other libraries are BSD-licensed; their versions are listed.
mkdir -p "$out/source"
git archive --format=tar.gz --prefix="ffmpeg-$FFMPEG_TAG/" -o "$out/source/ffmpeg-$FFMPEG_TAG.tar.gz" HEAD
cp "$work/lame.tar.gz" "$out/source/lame-$LAME_VERSION.tar.gz"
{
  echo "FFmpeg $FFMPEG_TAG, commit $(git rev-parse HEAD)"
  echo "LAME $LAME_VERSION, sha256 $LAME_SHA256"
  if command -v pacman > /dev/null; then
    pacman -Q mingw-w64-ucrt-x86_64-{libvpx,opus,libvorbis,libogg,dav1d,gcc}
  fi
} > "$out/VERSIONS.txt"
./ffmpeg.exe -hide_banner -buildconf > "$out/BUILDCONF.txt"
ls -l "$out"
