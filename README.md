# Simple Video Editor

A portable Windows editor for trimming and combining local recordings. Edits leave the original files untouched.

![Solo ARC Raiders gameplay in Simple Video Editor, with timeline thumbnails and an audio waveform](docs/images/editor.png)

Version 1.2.0 adds local **Suggested highlight** trimming, a one-button background launch workflow for Shadowplay and Stream Deck, and a refined studio workspace with slim custom controls and peak-preserving waveforms. Project files remain compatible with 1.1.0 (schema 2 and schema 3).

Projects saved by 1.1 and 1.2 cannot be opened in 1.0.x. Keep original project files and the previous app version if you need to go back. See the [1.2.0 release notes](release-notes/1.2.0.md) for changes and limitations.

## Run

Extract the complete portable ZIP and open **Simple Video Editor.exe**. Keep **bin** and **docs** beside it. The Rust app needs no installer, account, .NET runtime, or separately installed FFmpeg. Saved Quick Clip shortcuts update automatically when you open a newer release.

[Windows releases](https://github.com/Gimbuhh/simple-video-editor/releases) require access to this private repository. To build from source, use the commands below.

## Editing

1. Import recordings, select one for preview, and use **Add to timeline**, **Add all**, or drag a recording onto the timeline.
2. Drag linked sections to move them. Drag edges to trim, split at the playhead, or remove sections. Select a video section of at least 15 seconds and click **Suggest highlight** (or right-click it) to propose one or more highlight ranges on the timeline, then switch between them, preview, adjust handles, accept, keep all as separate clips, or dismiss. Right-click a section to **Export this clip…** or **Separate audio** (**Link audio** rejoins items with matching trim and position), or right-click a clip in the library for **Show in Explorer**. Gaps and repeated sections are preserved.
3. Expand **Export settings** in the right sidebar to choose size, frame rate, SDR/HDR10 color and codec. Per-section audio stream, gain, mute, fades, fit/fill/crop and rotation are saved with the project.
4. Export the timeline to MP4 using NVIDIA encoding when supported (with CPU fallback), or use **Export clips…** (when 2+ clips are on the timeline) to export each clip separately with its own filename.

PQ and HLG inputs are supported. HDR-to-SDR conversion uses scene-aware tone and color mapping on compatible Vulkan graphics, with standard CPU conversion otherwise. Preview, thumbnails and exports share that choice. Native HDR presentation is requested only when Windows reports active HDR on the preview display; software preview uses SDR. Physical HDR presentation is not certified by metadata or screenshots.

| Shortcut | Action |
| --- | --- |
| Space / Left / Right | Play or pause / previous or next decoded frame |
| Ctrl+B or S | Split at the playhead |
| Q / W | Trim before / after, retaining the current frame |
| I / O | Set selected section in / out |
| Delete | Delete the selected video/audio item |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Alt+Left / Alt+Right | Swap neighboring sections |
| Ctrl+I / Ctrl+F | Import / search recordings |
| Ctrl+N / Ctrl+O | New / open project |
| Ctrl+S / Ctrl+Shift+S | Save / save as |
| Shift+F10 | Selected section context menu |

See the [user guide](docs/user-guide.md) for Suggested highlight details, persistence, recovery, source interpretation and export details. Transitions remain follow-up work; hard cuts remain the default.

## One-button Stream Deck & Shadowplay setup

Press one button while gaming to save an NVIDIA Shadowplay Instant Replay and have Simple Video Editor catch the clip quietly in the background (minimized on your taskbar, without alt-tabbing your game) with the suggested highlight staged and the preview parked at its opening frame. Pressing the button again during your session opens each new clip in a separate tab inside the same window.

1. Open **Simple Video Editor.exe**, click **…** (top right), and choose **Stream Deck setup…**.
2. Confirm the auto-detected capture folder (it finds your Shadowplay recording folder automatically, or falls back to Windows Videos) and keep **Stage for review** (default—press `Space` to preview the highlight, adjust handles if needed, or click **Accept**) or switch to **Auto-trim highlight** (`Ctrl+Z` restores the full clip).
3. Click **Save shortcut…** and choose where to save `Quick Clip - Simple Video Editor.lnk` (saved shortcuts update automatically when you launch future versions), or click **Copy command**.
4. In the Elgato Stream Deck app, drag a **Multi Action** onto an empty key, open it, and add two actions:
   - **System → Hotkey**: your NVIDIA Shadowplay **Save Instant Replay** shortcut (usually `Alt+F10`).
   - **System → Open**: click **Browse** and select the `Quick Clip - Simple Video Editor.lnk` shortcut you saved (or paste the copied command).
5. *(Optional)* Set the Multi Action key icon to [stream-deck-icon.png](docs/images/stream-deck-icon.png).

## Development

Run from the repository root in PowerShell:

```powershell
./Development/scripts/setup.ps1
./Development/scripts/check-repository.ps1
./Development/scripts/test.ps1 -Ui -Gpu -Extended
./Development/scripts/build.ps1 -Zip -OutputName App-Updated
./Development/scripts/verify-package.ps1 -OutputName App-Updated -Desktop -Extended
./Development/scripts/test-packaging.ps1
```

Omit `-Gpu` without compatible NVIDIA hardware. Setup restores checksum-pinned workspace-local Rust/LLVM and native media tools. Generated media tests need no private recordings. [Development details](docs/development.md) cover the isolated 1.0.4 oracle and verification limits.

| Folder | Purpose |
| --- | --- |
| `Development/rust/crates/` | Rust application, editor core, media, persistence and Windows boundaries |
| `Development/assets/` | Authored icon and Windows manifest |
| `Development/tests/RustParityOracle/` | Test-only reader of the exact old implementation restored from Git |
| `Development/scripts/` | Setup, checks, build, test and cleanup |
| `App*/`, `Releases/`, `Development/artifacts/` | Ignored generated bundles, packages and verification evidence |

The application version in `Development/rust/crates/desktop-ui/Cargo.toml` owns executable metadata and package names. [Release policy](docs/releasing.md) requires user testing, passing checks, and approval before merge, tagging or publication.

[Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [License](LICENSE) · [Dependency notices](THIRD-PARTY-NOTICES.md) · [Rewrite evidence](docs/rust-rewrite-status.md)
