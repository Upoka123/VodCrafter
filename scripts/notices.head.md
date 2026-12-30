# Third-party notices

VodCrafter contains or uses the work of others. Each part stays under its own licence, and the [VodCrafter licence](LICENSE) does not restrict the rights those licences give you.

## Effects

Many effects and transitions in [crates/core/effects](crates/core/effects) are ports of effects from these projects, translated to WGSL and adapted. Each file names its origin in its first lines.

- [EffectCraft](https://github.com/storytold/effectcraft), MIT OR Apache-2.0
- [FilmCraft](https://github.com/storytold/filmcraft), MIT OR Apache-2.0

VodCrafter uses them under the MIT licence:

```text
Copyright (c) ArtCraft Team and contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Downloaded on the user's computer

These are not part of the installer. VodCrafter fetches them from their publishers when they are needed, or uses the copy already installed.

- [FFmpeg](https://ffmpeg.org), LGPL or GPL depending on the build, started as a separate program
- [uv](https://github.com/astral-sh/uv), MIT OR Apache-2.0
- [yt-dlp](https://github.com/yt-dlp/yt-dlp), Unlicense
- [faster-whisper](https://github.com/SYSTRAN/faster-whisper), MIT, with [Whisper](https://github.com/openai/whisper) models, MIT
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), Apache-2.0, and its speaker models
- [YuNet](https://huggingface.co/opencv/face_detection_yunet) face detection, MIT
- [U²-Net](https://github.com/xuebinqin/U-2-Net) person cut-out, Apache-2.0, in the form published by [rembg](https://github.com/danielgatis/rembg), MIT
- The other Python packages listed in [python/uv.lock](python/uv.lock), each under its own licence
