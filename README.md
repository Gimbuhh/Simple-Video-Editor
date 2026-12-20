# Simple Video Editor

A fast Windows video editor for trimming, combining, and exporting local gameplay clips and recordings, without ever modifying your original files.

![ARC Raiders gameplay open in Simple Video Editor v1.2.0 showing a suggested highlight selected on the timeline with filmstrip thumbnails, activity curve, audio waveform, and Trim inspector](docs/images/editor.png)

Install it or run it portable. No account and no cloud uploads: everything, including automatic highlight detection and hardware-accelerated export, runs 100% locally on your PC.

## Getting started

1. Download either the installer (`SimpleVideoEditor-<version>-win-x64-setup.exe`) or the portable ZIP (`SimpleVideoEditor-<version>-win-x64-portable.zip`) from the [latest release](https://github.com/Gimbuhh/Simple-Video-Editor/releases/latest). No .NET runtime or separate FFmpeg install is needed.
2. **Installer**: install for just you (no administrator rights) or for everyone on the PC. Setup can add Start menu and desktop shortcuts, list the editor under **Open with** for videos, and open `.sveproject` files on double-click. The installer is not code-signed yet, so Windows SmartScreen may warn: choose **More info**, then **Run anyway**. Uninstall from **Settings > Apps > Installed apps**.
3. **Portable**: extract the complete ZIP, keep the **bin** and **docs** folders beside **Simple Video Editor.exe**, and launch it.
4. Saved Quick Clip shortcuts update automatically when you open a newer release.
5. When a newer version is out, **Update available** appears next to **Save** and opens its release page. The editor checks GitHub at most once a day at startup and never downloads anything itself; turn it off under **… > Check for updates**.

## Editing basics

1. **Import clips**: Click **+ Import** (or drag video files into the window), click a clip in **Clips** to preview it, then click **+ Add to timeline** or drag it straight onto the timeline.
2. **Trim & arrange**: Drag clip edges to trim, drag clips to reorder (gaps are preserved), or use **Split** (`Ctrl+B` / `S`) and **Delete** to cut sections cleanly.
3. **Find highlights automatically**: Select a clip of at least 15 seconds and click **Suggest highlight** (or right-click it). Switch between suggested plays, dismiss unwanted ones individually (with `Ctrl+Z` / `Ctrl+Y` undo), adjust the start/end handles, click **Accept** to trim to the selected moment, or **Keep all** to turn every remaining suggestion into its own timeline clip.
4. **Fine-tune audio & video**: Use the right-hand inspector tabs (**Trim**, **Audio**, **Video**, **Export**) to pick audio tracks, adjust volume/mute/fades, separate or relink audio, crop/fit/rotate video, fade sections in or out or crossfade them from the previous section, and choose output resolution, frame rate, HDR/SDR color, and codec.
5. **Export**: Click **Export** (top right) to save the timeline as an MP4 using NVIDIA hardware encoding when available (with automatic CPU fallback), right-click any clip for **Export this clip…**, or use **Export clips…** when you have 2+ clips on the timeline.

> **HDR support**: PQ and HLG recordings are supported out of the box. HDR-to-SDR tone mapping runs on compatible Vulkan GPUs with automatic CPU fallback, and native HDR preview is used automatically when Windows HDR is active on your display. See the [user guide](docs/user-guide.md) for detailed behavior, auto-recovery, and color interpretation options.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Space` | Play / pause |
| `Left` / `Right` | Previous / next frame |
| `Ctrl+B` or `S` | Split at playhead |
| `Q` / `W` | Trim before / after playhead (keeping current frame) |
| `I` / `O` | Set selected clip In / Out |
| `Delete` | Delete selected video or audio item |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Alt+Left` / `Alt+Right` | Swap neighboring clips |
| `Ctrl+I` / `Ctrl+F` | Import / search clips |
| `Ctrl+N` / `Ctrl+O` | New / open project |
| `Ctrl+S` / `Ctrl+Shift+S` | Save / save as |
| `Shift+F10` | Open context menu for selected clip |
| `Ctrl+Scroll` | Zoom timeline at cursor |
| `Scroll wheel` | Pan timeline horizontally |

## One-button Stream Deck & Shadowplay setup

Save an NVIDIA Shadowplay Instant Replay and have Simple Video Editor quietly catch the new recording in the background (minimized on your taskbar, without alt-tabbing out of your game) with the suggested highlight ready for review. Pressing the button again during your session opens each new clip in a separate tab inside the same window.

1. Open **Simple Video Editor.exe**, click **…** (top right), and choose **Stream Deck setup…**.
2. Confirm your capture folder (Shadowplay is detected automatically, with Windows Videos as fallback) and choose **Stage for review** (default—press `Space` to preview, adjust handles if needed, and click **Accept**) or **Auto-trim highlight** (`Ctrl+Z` restores the full clip).
3. Click **Save shortcut…** to save `Quick Clip - Simple Video Editor.lnk` (it auto-updates when you launch newer versions), or click **Copy command**.
4. In the Elgato Stream Deck app, drag a **Multi Action** onto an empty key and add two actions:
   - **System → Hotkey**: your NVIDIA Shadowplay **Save Instant Replay** shortcut (usually `Alt+F10`).
   - **System → Open**: click **Browse** and select the `Quick Clip - Simple Video Editor.lnk` shortcut you saved (or paste the copied command).
5. *(Optional)* Set the key icon to [stream-deck-icon.png](docs/images/stream-deck-icon.png).

## Building from source

Run from the repository root in PowerShell:

```powershell
./Development/scripts/setup.ps1
./Development/scripts/check-repository.ps1
./Development/scripts/test.ps1 -Ui -Gpu -Extended
./Development/scripts/build.ps1 -Zip -OutputName App-Updated
./Development/scripts/verify-package.ps1 -OutputName App-Updated -Desktop -Extended
./Development/scripts/test-packaging.ps1
```

Omit `-Gpu` if you do not have compatible NVIDIA hardware. `setup.ps1` restores checksum-pinned, workspace-local Rust/LLVM and native media tools; generated media tests require no private recordings. See [docs/development.md](docs/development.md) for architecture and verification details.

| Folder | Purpose |
| --- | --- |
| `Development/rust/crates/` | Rust application, editor core, media engine, project store, and Windows integration |
| `Development/assets/` | Authored app icons and Windows manifest |
| `Development/tests/RustParityOracle/` | Test-only parity oracle restored from the legacy v1.0.4 commit |
| `Development/scripts/` | Setup, repository checks, build, test, and cleanup scripts |
| `App*/`, `Releases/`, `Development/artifacts/` | Ignored generated bundles, release ZIPs, and verification outputs |

The version in `Development/rust/crates/desktop-ui/Cargo.toml` is authoritative for executable metadata and release packages; see [docs/releasing.md](docs/releasing.md) for the release checklist.

---

[User guide](docs/user-guide.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [License](LICENSE) · [Dependency notices](THIRD-PARTY-NOTICES.md) · [Rewrite evidence](docs/rust-rewrite-status.md)
