# Third-party components

## mpv / libmpv

The portable folder includes `libmpv-2.dll` from the official mpv project's Windows LGPL build, version `v0.41.0-dev-g06ee185d3`, workflow run `37938244617`.

- Release: https://github.com/mpv-player/mpv/releases/tag/git-release
- Source: https://github.com/mpv-player/mpv/tree/06ee185d3
- Build workflow: https://github.com/mpv-player/mpv/actions/runs/37938244617
- License: bundled as `licenses/mpv-LGPL.txt` (LGPL 2.1).
- The library includes its own third-party dependencies; consult the upstream source/build workflow for their notices and corresponding sources.

The DLL is dynamically loaded. Changing a native build requires updating its recorded checksum and retaining the corresponding license/source notices when rebuilding the app.

## FFmpeg and FFprobe

The bundle uses BtbN's `n8.1.3-14-g330caae0c1-win64-gpl-shared-8.1` build from `autobuild-2026-10-08-13-05`. FFmpeg and FFprobe run as separate processes and share the bundled FFmpeg DLLs. The GPL license is bundled as `licenses/ffmpeg-GPL.txt`.

- Pinned binary distribution: https://github.com/BtbN/FFmpeg-Builds/releases/tag/autobuild-2026-10-08-13-05
- Build scripts, configuration, and dependency sources: https://github.com/BtbN/FFmpeg-Builds
- FFmpeg source revision: https://github.com/FFmpeg/FFmpeg/tree/330caae0c1
- License information: https://ffmpeg.org/legal.html

The archive hash, installed executable/DLL hashes, and origins are recorded in `licenses/dependencies.json` beside this document. Keep the complete `bin` folder together; the shared executables require its DLLs.

## ONNX Runtime and YAMNet (local highlight audio analysis)

The portable folder includes `onnxruntime.dll` (Microsoft ONNX Runtime `1.32.0`, MIT License) and `yamnet.onnx` (Google YAMNet AudioSet classifier, Apache License 2.0) for offline audio event classification during Suggested highlight analysis.

- ONNX Runtime package: https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.32.0
- ONNX Runtime notices: bundled as `licenses/onnxruntime-ThirdPartyNotices.txt`.
- YAMNet upstream source: https://github.com/tensorflow/models/tree/master/research/audioset/yamnet
- YAMNet ONNX export: https://huggingface.co/mydubber-org/yamnet-onnx
- YAMNet license: bundled as `licenses/yamnet-Apache-2.0.txt` (Apache License 2.0).

Both files are checksum-verified against `licenses/dependencies.json` before execution.

## Rust desktop application

The Rust application uses egui/eframe 0.33.3 with wgpu 27.0.1 (Direct3D 12), AccessKit and
locked Cargo dependencies. Its `egui-wgpu` 0.33.3 (MIT OR Apache-2.0) carries a one-change
patch kept with its license files in `Development/rust/patches/egui-wgpu`. Its package includes the resolved dependency versions
and SPDX expressions in `licenses/rust-dependencies.md`, the matching crate
license/notice files under `licenses/rust/`, and Rust toolchain library copyright
notices. Embedded fonts have their own licenses: Hack's font notice, Noto Emoji's
SIL Open Font License, Ubuntu's Font License, and the emoji icon font's MIT notice
are included under the `epaint_default_fonts` package's `fonts` folder.

The Rust application does not contain .NET/WPF. LLVM-MinGW is a checksum-pinned
build-time dependency and is not included in the portable app.

## GitHub mark (Primer Octicons)

The More options menu shows the GitHub mark beside its link to the project's GitHub page. The image is rendered from `mark-github-16.svg` in Primer Octicons, commit `29e4a4b83fd2`, and kept as `Development/assets/github-mark.png`. The GitHub name and logo are trademarks of GitHub, Inc., used here only to link to this project's repository.

- Source: https://github.com/primer/octicons/blob/29e4a4b83fd2/icons/mark-github-16.svg
- License (MIT):

```text
MIT License

Copyright (c) 2026 GitHub Inc.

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

## Isolated legacy test oracle

Optional differential tests restore the exact v1.0.4 implementation from Git and compile it with the pinned .NET 10 SDK. This test-only implementation and its runtime are excluded from the Rust portable package. Previously published v1.0.x bundles retain their own .NET/WPF notices.

- Source and licenses: https://github.com/dotnet/runtime and https://github.com/dotnet/wpf

Application source licensing does not replace third-party license terms.
