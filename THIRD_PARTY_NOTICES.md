# Third-party notices

fileconv includes the following third-party software. Every Rust crate and npm
package built into fileconv.exe, with its licence text, is listed in
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

## Audio/video pack (optional download)

The audio/video pack is a separate download, not part of fileconv itself. It
is a single `ffmpeg.exe`, run as a separate program, built by
[`ffmpeg-pack/build.sh`](ffmpeg-pack/build.sh) without `--enable-gpl` or
`--enable-nonfree`, so it is licensed under the
[GNU LGPL version 3](https://www.gnu.org/licenses/lgpl-3.0.html). It contains:

| Software | Version | Licence |
|---|---|---|
| [FFmpeg](https://ffmpeg.org) | n9.1 (commit 74e4393595cf) | LGPL 3 |
| [LAME](https://lame.sourceforge.io) | 3.100 | LGPL 2 or later |
| [libvpx](https://chromium.googlesource.com/webm/libvpx) | 1.17.0 | BSD 3-clause |
| [Opus](https://opus-codec.org) | 1.6.1 | BSD 3-clause |
| [libvorbis](https://xiph.org/vorbis/) and libogg | 1.3.7 and 1.3.6 | BSD 3-clause |
| [dav1d](https://code.videolan.org/videolan/dav1d) | 1.5.5 | BSD 2-clause |

The exact source code of FFmpeg and LAME used for the pack, the build
configuration, the licence text and checksums are attached to the
[ffmpeg-pack-1 release](https://github.com/Abin-mathew00/fileconv/releases/tag/ffmpeg-pack-1).
MP4, MKV and M4A use the H.264 and AAC encoders that come with Windows (Media
Foundation); the pack contains no H.264 or AAC encoder of its own.

## libwebp

Used to write lossy WebP images. Included through the `libwebp-sys` crate.

```
Copyright (c) 2010, Google Inc. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright
    notice, this list of conditions and the following disclaimer.

  * Redistributions in binary form must reproduce the above copyright
    notice, this list of conditions and the following disclaimer in
    the documentation and/or other materials provided with the
    distribution.

  * Neither the name of Google nor the names of its contributors may
    be used to endorse or promote products derived from this software
    without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

```
