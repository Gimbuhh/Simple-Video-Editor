# Changelog

## v1.3.1 - 2026-12-20

A patch update: videos opened with "Open with" go straight onto the timeline, and open as a new tab when the editor is already running. Tabs also close with a middle-click.

### "Open with"

- **Straight to the timeline** - Opening a video with **Open with** puts it on the timeline at 0:00, ready to trim and export, instead of only adding it to **Clips**. Dropping videos onto the editor's executable works the same way.
- **New tab in the running editor** - When the editor is already open, an opened video arrives there as a new tab and the window comes to the front, instead of a second editor window opening.
  - Selecting several videos and opening them together gives each its own tab in one window.
  - Projects (`.sveproject`) still open in their own window.

### Tabs

- **Middle-click to close** - Middle-clicking a tab closes it, as in a browser. A tab with unsaved changes still asks first.

## v1.3.0 - 2026-12-20

A feature and polish update introducing video fades and crossfades, a Windows installer, "Open with" support, update notices, and lower memory and CPU use.

### Overview

- **Video fades and crossfades** - Sections fade in from black, fade out to black, or crossfade from the previous section, and preview shows the result.
- **Installer** - A Windows installer is offered beside the portable ZIP, for just you or for everyone on the PC.
- **"Open with"** - The editor appears under **Open with** for common video types, from the installer or with one click in a portable copy.
- **Update notice** - A quiet notice says when a newer version is out.
- **Lighter on resources** - The editor uses about 50 MiB less memory on PCs with two graphics chips, and less CPU during playback, especially on high-refresh displays.

### Video Fades and Crossfades

- **Fades card** - **Fades** at the top of the Video tab fades a section in from black, out to black, or crossfades it from the previous section.
  - A crossfade is centered on the cut, so the timeline length and every position stay the same, and linked audio crossfades with the picture.
  - Fades preview directly. Each crossfade renders once in the background at preview size and plays in preview; until it is ready, preview shows a plain cut.
  - Exports apply fades and crossfades with the same processing.
- **Project compatibility** - Projects that use fades or crossfades save in a newer format that v1.2.0 and earlier refuse to open, so they never open without the effects. Projects without them still open in v1.2.0.

### Installing and "Open with"

- **Installer** - `SimpleVideoEditor-1.3.0-win-x64-setup.exe` installs for just you without administrator rights, or for everyone on the PC.
  - Optional components add Start menu and desktop shortcuts, list the editor under **Open with** for MP4, MKV, MOV, WebM, AVI and M4V files, and open `.sveproject` projects on double-click. Default apps stay unchanged.
  - Running a newer installer updates in place and keeps your choices. Setup never closes a running editor.
  - Uninstalling from **Settings > Apps > Installed apps** keeps your projects and recordings, and keeps settings and recovery data unless you choose otherwise.
  - The installer is not code-signed yet, so Windows SmartScreen may warn: choose **More info**, then **Run anyway**.
- **Portable "Open with"** - **… > Add to "Open with"** lists a portable copy under **Open with** for the same video types, for your account only. It follows the copy when you move its folder, and **Remove from "Open with"** undoes it.

### Updates and GitHub

- **Update available** - When a newer version is published, **Update available** appears next to **Save**. **Open download page** opens its release page, and **Skip this version** hides the notice until an even newer version is out.
  - The editor asks GitHub at most once a day at startup. The request carries only the editor's version, and nothing is downloaded or installed automatically.
  - **… > Check for updates** turns the check off.
- **GitHub** - **… > GitHub** opens the project's GitHub page in your browser.

### Performance and Fixes

- **Memory use** - The editor no longer keeps a graphics device open on every GPU in the PC (and on Windows' software renderer) while drawing with only one. On a PC with integrated and dedicated graphics, it uses about 50 MiB less memory.
- **CPU use during playback** - The editor redraws about 60 times a second while playing instead of at the monitor's refresh rate. Playing a 4K60 recording on a 360 Hz display uses about 14% of one CPU core instead of 55% with hardware preview, and about 100% instead of 137% with Software preview.
- **White flash on close** - The editor no longer flashes white while it closes.
- **Menu alignment** - Labels in the **…** menu and the update notice now start at the same edge, with or without a switch beside them.

## v1.2.0 - 2026-12-06

A feature and visual update introducing local Suggested highlight trimming, separate clip export, a one-button Stream Deck and Shadowplay workflow with multi-tab clips, and the obsidian Studio Craft workspace.

### Overview

- **Suggested highlight** — Local audio, video, on-screen text, and offline audio-classification analysis proposes one or more distinct highlight ranges directly on the timeline with draggable handles, quick switching, and one-click undoable trimming.
- **Separate clip export** — Individual timeline clips export on their own, or multiple clips batch-export as separately named MP4 files in one go.
- **Stream Deck & Shadowplay workflow** — One-button background capture catches newly saved replays without alt-tabbing out of gameplay, opens each clip in its own tab, and keeps saved shortcuts updated across future releases.
- **Studio Craft workspace** — A redesigned obsidian interface pairs slim custom controls, a floating transport dock, and perceptual-dB waveforms with DirectComposition hardware rendering.

### Suggested Highlight

- **Multi-moment timeline detection** — Clicking **Suggest highlight** (or right-clicking a selected video section of at least 15 seconds) combines local audio analysis, full-clip RGB24 video activity, native Windows OCR for on-screen gameplay popups, and a bundled offline YAMNet audio classifier—with no uploads—to propose up to four distinct non-overlapping highlights.
  - Warm amber overlays mark detected ranges on the clip alongside a subtle activity sparkline ribbon along the video strip, with rounded draggable start and end handles on the active range; clicking any secondary range switches focus to it, and highlight controls (`‹ 1/N ›`, **Preview**, **Accept**, **Keep all (N)**, **Skip**, and dismiss) sit cleanly in the timeline toolbar without overlapping the playhead.
  - Individual suggestions dismiss on their own via **Skip**, the `#N ×` badge button, middle-click, or the clip/highlight right-click menu; dismissing suggestions or dragging handles supports `Ctrl+Z` / `Ctrl+Y` undo and redo without marking the project unsaved.
  - Dragging either handle shows the manually adjusted region in cobalt blue and switches the action to **Apply**, keeping the original suggestion visible in amber for reference.
  - Dual-track Shadowplay recordings treat a separate microphone track as vocal reaction without letting mic spikes mask game audio or fabricate quiet-game highlights, while steady-crosshair combat detection and overlay filtering catch tactical FPS kills and ignore spectator, placement, buy-phase, combat-report, and death-screen overlays.
  - Boundaries automatically include clean pre-action buildup before opening shots so clips do not start mid-action or linger on post-match screens.
  - Accepting or applying commits one undoable trim (`Ctrl+Z`) anchored in place so standalone clips start without a leading black gap, while **Keep all (N)** splits multiple detected moments into separate timeline clips in one undoable edit while preserving other sections, gaps, and independent audio items.
  - Quiet, static, low-confidence, or short clips abstain cleanly instead of proposing a noisy cut, and results cache under the generated preview cache.

### Separate Clip Export

- **Single-clip export** — Right-clicking any timeline video clip and choosing **Export this clip…** saves just that clip starting at `0:00` (retaining its trims, framing, and overlapping independent audio) without modifying the timeline.
- **Batch export** — When two or more clips are on the timeline, **Export clips…** opens a dialog with per-clip checkboxes, editable filenames, and a folder picker to export each clip as its own MP4 sequentially with combined progress and cancellation.

### Stream Deck & Multi-Tab Workflow

- **Guided Stream Deck setup** — **… → Stream Deck setup…** auto-detects your NVIDIA Shadowplay or Windows Videos capture folder, walks through creating a **Multi Action**, and saves a ready-to-use `.lnk` shortcut anywhere you choose (or copies the launch command), alongside an optional key icon (`docs/images/stream-deck-icon.png`).
  - Saved `.lnk` shortcuts update automatically to point at newer versions whenever you launch an update.
- **Quiet background launch** — Launching `Simple Video Editor.exe` with `--background` and `--watch-new-clip` waits for a finalized capture file in your capture folder or game subfolders, starts minimized and inactive on the taskbar, and defers preview, audio output, and thumbnail extraction until you switch to the window.
  - `--add-to-timeline` with `--suggest-highlight` stages the suggested highlight overlay with the playhead parked at its opening frame (**Stage for review**, the default in **Stream Deck setup…**).
  - `--apply-suggestion` (**Auto-trim highlight**) trims the clip automatically while keeping `Ctrl+Z` available to restore the full recording.
  - `--watch-timeout <seconds>` exits silently when no new recording arrives within the timeout (45 seconds by default, configurable up to 300 seconds).
- **Multi-tab quick clips** — Triggering quick-clip while Simple Video Editor is already running hands each new clip to the existing window in a separate tab instead of opening duplicate windows.
  - **File → New tab** opens a blank tab manually, and the tab bar appears automatically once two or more tabs are open.

### Workspace & Visuals

- **Studio Craft design** — Default widgets give way to an obsidian palette, slim custom sliders, a floating transport bar, a shaded timeline ruler with clean time formatting, a sharper playhead cap, and updated cobalt-and-white app and Stream Deck icons.
- **Library Explorer shortcut** — Right-clicking a clip in the Clips sidebar now offers **Show in Explorer** to select the source file in Windows File Explorer.
- **Cleaner preview stage** — **Software preview** now lives at the top of the **…** menu, keeping the preview area unobstructed above SDR clips.
- **Inline project rename** — Clicking the project title in the top bar renames the project inline.
- **Perceptual-dB waveforms** — Timeline waveforms render on a perceptual decibel scale that reflects per-clip volume and mute state.
- **Cursor-anchored timeline zoom & scroll** — `Ctrl+Scroll` zooms the timeline around the timestamp under the pointer, and scrolling the wheel over the timeline pans horizontally.
- **Auto-dismissing status notices** — Routine confirmations (such as saved projects, exports, and cache cleanup) fade out automatically after a few seconds while errors, warnings, and active progress stay visible.
- **Remembered window placement** — The editor opens centered on first launch and remembers your last window position, size, monitor, and maximized state across restarts.
- **Clearer timeline delete menus** — Right-clicking a normal timeline clip now labels the delete action **Delete**, keeping **Delete video** and **Delete audio** for separated tracks.
- **Fresh library thumbnails and waveforms** — Removing a clip from the project or undoing and redoing library changes clears its cached thumbnail and waveform so newly imported clips never show stale previews from a removed recording.

### Performance & Compatibility

- **DirectComposition hardware UI** — Direct3D 12 rendering uses Windows DirectComposition so the hardware-accelerated interface stays responsive and reduces conflicts with third-party game HUD overlays.
- **In-place trim & smooth resize preview** — Same-source trim drags and accepted highlight trims update playback bounds in place without reloading the media stream, resizing the window keeps the current preview frame visible without flashing **Preparing preview…**, and seeking to the timeline endpoint settles reliably on the final frame.
- **Lower UI and dialog overhead** — Library, inspector, and bounded waveform updates do less work per frame on longer recordings, and folder picking and shortcut creation use native Windows dialogs directly instead of launching background PowerShell processes.
- **Highlight cache cleanup** — **Clear generated cache** now removes cached highlight analyses alongside thumbnails and waveforms while leaving recordings, projects, and recovery files untouched.
- **v1.1.0 project compatibility** — Project files remain compatible with v1.1.0 (schema 2 and schema 3).

### Known Limitations

- **Highlight detection scope** — Suggested highlight targets longer uncut gameplay replays with a distinct action or vocal peak; already-trimmed clips, continuously loud footage, or quiet screen recordings may abstain or need manual handle adjustment.
- **Capture trigger** — Background `--watch-new-clip` monitors newly saved recordings in the chosen folder; triggering Shadowplay Instant Replay itself still uses your NVIDIA hotkey or Stream Deck Multi Action.

## v1.1.0 - 2026-11-03

A Rust rewrite with native HDR preview and export, independent audio editing, per-section framing controls, timeline filmstrips, and a smaller portable download.

### Breaking Changes

- **New project format** — Projects saved in v1.1 use a format that v1.0.x cannot open. Keep your original project files and the v1.0.4 app available if you need to roll back.

### Highlights

- **Native HDR & calibrated SDR** — HDR recordings support native HDR preview, HDR10 export, and SDR conversion that preserves contrast, color, and shadow detail.
- **Independent audio editing** — Audio separates from video for independent trimming, placement, volume, mute, fades, and track selection, and links back when geometry matches.
- **Timeline filmstrips & live drops** — Timeline clips display sampled video frames, and dragging a recording from the library previews its placement before dropping.
- **Standalone Rust portable build** — Removing the bundled .NET runtime reduces the measured portable download by about 25% compared with v1.0.4.

### Editing & Media

- **Independent audio items** — Separated audio moves and trims independently without affecting video, supports per-item volume, mute, fades, and stream selection, and continues playing against a black background when extending past video.
  - Matching separated audio and video items link back together without losing audio settings.
- **Per-section framing & rotation** — Individual timeline sections support fit, fill, crop, and rotation without modifying original recordings.
- **HEVC export** — HEVC (H.265) joins H.264 and AV1 export options.
- **Scene-safe HDR-to-SDR conversion** — Tiny bright cursors and highlights no longer dim the rest of the scene during SDR conversion.
- **Auto-fitting timeline** — Adding or duplicating sections fits the whole timeline automatically, and clip bodies keep the normal mouse pointer.

### Preview & Workspace

- **Responsive hardware preview** — Hardware decoding keeps supported recordings smooth in preview, updates frames continuously while scrubbing, and lands on the exact frame when released.
  - Timeline clicks preserve active playback, and clip-edge clicks, frame stepping, and quick trims follow actual frame boundaries including variable-frame-rate captures.
- **Automatic audio output recovery** — Preview reconnects automatically to your Windows audio output if the device becomes temporarily unavailable.
- **Graphite workspace refresh** — A cleaner graphite interface brings clearer text, larger recording thumbnails, blue trim handles, a scissors icon, top-right **Export**, sidebar export settings, and quick trims inside clip menus.

## v1.0.4 - 2026-10-09

### Packaging

- **Versioned portable archives** — Portable ZIP filenames include the app version, and verified local builds keep only the current package and checksum in `Releases`.

### Fixes

- **Smooth scrubber & ruler drags** — The white playhead tracks the pointer continuously when dragging the recording scrubber or timeline ruler—including backward drags and crossing clips or gaps—without jumping to older decoded frames.
  - Releasing the pointer settles on the final frame and restores your previous play/pause state.

## v1.0.3 - 2026-10-09

### Security

- **Local-only recording authorization** — Project recording references are validated before filesystem access so projects cannot silently read network paths or remote link targets.
  - Local symbolic links and junctions resolve to validated local targets; recordings in unsupported cloud or remote locations must be copied to a local folder.

### Library & Workspace

- **Add all to timeline** — When the library contains multiple recordings, **Add all to timeline** appears beside **Add to timeline** and appends every recording in library order (including search-hidden items) as one undoable action while preserving existing edits and gaps.
- **Compact layout & resizable sidebar** — Timeline buttons share a single row, compact recording rows show more clips in small windows, and the wider Recordings sidebar scales with the window using a draggable, keyboard-accessible (`Left`/`Right` arrow) divider.
- **Aspect-accurate preview** — Preview stays centered at the video's display aspect ratio across window resizes—including portrait, rotated, and non-square-pixel recordings—without stretching, cropping, or oversized padding.
- **Versioned build shortcuts** — Local build shortcuts include the app version and work for alternate output folders.

### Fixes

- **Bounded timeline timestamps & ruler zoom** — Extreme project timestamps are rejected, ruler drawing uses scale-aware tick spacing with a fixed work limit, and long-timeline zoom no longer hits invalid clamp ranges.

## v1.0.2 - 2026-10-09

### Packaging & Timeline

- **Cleaner portable layout** — The extracted download opens from **Simple Video Editor.exe** at the top level with its runtime bundled inside, video tools in `bin`, and guides and licenses in `docs`.
- **Focused timeline clip drags** — Moving an existing timeline clip moves the clip block directly without a floating thumbnail, while library drags retain their thumbnail preview.

### Fixes

- **Stable playhead during drags and trims** — Moving a clip or dragging its edges keeps the playhead aligned with the viewed frame, clamping to the nearest retained frame if an edge trim removes it, and ordinary clicks seek on release.

### Known Limitations

- **Supported media & tracks** — This release supports Windows x64, SDR video, one linked video/audio track, and the first audio stream; HDR, independent audio editing, effects, titles, and transitions are unsupported.

## v1.0.1 - 2026-10-09

### Fixes

- **Steady playhead while moving clips** — Freely dragging a clip keeps the white playhead steady at the clip's start instead of jumping between positions.
- **Export cleanup retries** — Temporary export files retry cleanup briefly when Windows keeps a file locked, including after canceling an export.

### Known Limitations

- **Supported media & tracks** — This release supports Windows x64, SDR video, one linked video/audio track, and the first audio stream; HDR, independent audio editing, effects, titles, and transitions are unsupported.

## v1.0.0 - 2026-10-09

Initial portable Windows release for trimming, combining, and exporting local gameplay recordings without altering source files.

### Highlights

- **Non-destructive recording library** — A searchable recording library imports, previews, and drags local gameplay clips onto the timeline while leaving original files untouched.
- **Linked timeline editing** — Linked video and audio tracks support free placement, edge snapping, trimming, splitting, quick trims, duplication, and undo/redo with real audio waveforms.
- **Hardware & CPU MP4 export** — AV1 and H.264 MP4 exports support CPU or NVIDIA encoding with quality presets, progress reporting, and cancellation.

### Editing & Playback

- **Sequence playback & scrubbing** — Playback follows cuts and gaps cleanly and preserves play/pause state while scrubbing.
- **Projects & recovery** — Saved projects retain library imports and timeline edits, with interrupted-session recovery, missing-recording relinking, and preview-cache cleanup.
- **Zero-install portable ZIP** — The Windows x64 download bundles its runtime, video tools, and application icon with no installer or separate FFmpeg setup required.

### Known Limitations

- **Supported media & tracks** — This release supports Windows x64, SDR video, one linked video/audio track, and the first audio stream; HDR, independent audio editing, effects, titles, and transitions are unsupported.
- **Preview pauses & Shadowplay verification** — Preview can briefly pause when switching between recordings (absent from exports), and NVIDIA Shadowplay capture targeting still requires testing alongside a running game.
