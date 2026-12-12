#!/usr/bin/env bash
# Checks the build can make every output format fileconv offers, from
# generated raw audio and video. Media Foundation (MP4/M4A) is reported but
# not fatal, because some Windows Server images lack it.
set -uo pipefail
ff="$1"; t="$(mktemp -d)"; fail=0
head -c 352800 /dev/urandom > "$t/a.pcm"                 # 2 s of 44.1 kHz stereo
head -c $((64*48*3*20)) /dev/urandom > "$t/v.rgb"       # 20 frames of 64x48
A=(-f s16le -ar 44100 -ac 2 -i "$t/a.pcm")
V=(-f rawvideo -pix_fmt rgb24 -s 64x48 -r 10 -i "$t/v.rgb")
run() { local name="$1" soft="$2"; shift 2
  if "$ff" -hide_banner -loglevel error -y "$@" 2> "$t/err"; then echo "ok    $name"
  elif [ "$soft" = soft ]; then echo "SKIP  $name: $(tail -1 "$t/err")"
  else echo "FAIL  $name: $(tail -3 "$t/err")"; fail=1; fi; }
run mp3  hard "${A[@]}" -c:a libmp3lame "$t/o.mp3"
run wav  hard "${A[@]}" "$t/o.wav"
run flac hard "${A[@]}" "$t/o.flac"
run ogg  hard "${A[@]}" -c:a libvorbis "$t/o.ogg"
run opus hard "${A[@]}" -c:a libopus "$t/o2.ogg"
run m4a  soft "${A[@]}" -c:a aac_mf "$t/o.m4a"
run webm hard "${V[@]}" "${A[@]}" -c:v libvpx-vp9 -c:a libopus "$t/o.webm"
run mkv  hard "${V[@]}" "${A[@]}" -c:v libvpx-vp9 -c:a flac "$t/o.mkv"
run avi  hard "${V[@]}" "${A[@]}" -c:v mpeg4 -c:a libmp3lame "$t/o.avi"
run gif  hard "${V[@]}" -vf "split[a][b];[a]palettegen[p];[b][p]paletteuse" "$t/o.gif"
run mp4  soft "${V[@]}" "${A[@]}" -c:v h264_mf -pix_fmt nv12 -c:a aac_mf "$t/o.mp4"
for f in o.mp3 o.ogg o.webm o.avi o.mkv; do
  run "decode $f" hard -i "$t/$f" -f null -
done
ls -l "$t"; exit $fail
