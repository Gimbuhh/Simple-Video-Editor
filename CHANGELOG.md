# Changelog

## 1.2.0 — 2026-12-03

### Added

- **Suggested highlight** analyzes a selected timeline video section locally using the bundled media tools and proposes trim boundaries directly on the timeline.
  - A warm amber overlay highlights the suggested range with draggable start and end handles, compact **Preview**, **Accept**, and **Dismiss** controls, and `Escape` dismissal.
  - Accepting applies one undoable trim anchored in place so standalone clips start cleanly without a leading black gap, while preserving other timeline sections, gaps, and independent audio items.
  - Low-confidence, static, quiet, or short recordings (under 15 seconds) abstain cleanly instead of proposing a noisy cut. Analysis runs entirely on your PC with no uploads and caches results under the generated preview cache.
- **Background launch and Stream Deck workflow** opens newly saved capture clips without interrupting active gameplay.
  - Open **… → Stream Deck setup…** inside the editor to auto-detect your Shadowplay or Windows Videos capture folder and save a ready-to-pick `.lnk` shortcut wherever you prefer (or copy the launch command) with zero manual path editing.
  - Launching `Simple Video Editor.exe` with `--background` starts minimized and inactive on the taskbar, deferring video preview, audio output, and thumbnail extraction until you switch to the window.
  - Passing `--watch-new-clip` (automatically using your Shadowplay or Windows Videos folder, or an optional custom folder, with optional `--watch-timeout <seconds>`) waits quietly for a newly saved capture recording in that folder or its game subfolders, exiting silently if no new clip arrives.
  - Passing `--add-to-timeline`, `--suggest-highlight`, or `--apply-suggestion` places the clip on the timeline and either stages the suggested highlight overlay with the playhead parked at the highlight start (default in **Stream Deck setup…**) or applies the undoable trim automatically (`Ctrl+Z` restores the full recording).
  - Pressing the quick-clip button multiple times while Simple Video Editor is already running hands each new clip to the existing window and opens it in a separate tab instead of spawning duplicate windows. **File → New tab** also opens a blank tab, and the tab bar appears automatically once two or more tabs are open.

### Changed

- A refined studio workspace replaces default control styling with an obsidian Studio Craft palette, slim custom sliders, a cleaner preview stage (with **Software preview** tucked into the **…** menu), a floating transport bar, a clearer playhead cap, click-to-rename project titles, and peak-preserving waveform rendering.
- **Clear generated cache** now removes cached highlight analyses alongside thumbnails and waveforms while leaving recordings, projects, and recovery files untouched.
- Library and inspector updates avoid redundant per-frame copies and bound waveform peak extraction for smoother interaction on longer recordings.
- Project files remain compatible with 1.1.0 (schema 2 and schema 3).

### Known limitations

- Suggested highlight is designed for longer uncut gameplay replays with a distinct action or reaction peak; already-trimmed clips, continuously loud footage, or quiet screen recordings may abstain or need manual handle adjustment.
- Background `--watch-new-clip` monitors new or newly modified video files in the chosen folder; triggering Shadowplay Instant Replay itself still uses your NVIDIA hotkey or Stream Deck Multi Action.

## 1.1.0 — 2026-11-03

### Breaking Changes

- Newly saved projects use a format that 1.0.x cannot open. Keep original project files for rollback.

### Added

- Timeline filmstrips show sampled video frames, and dragged recordings preview their placement before dropping.
- HDR recordings support native HDR preview, HDR10 export and SDR conversion that preserves contrast, color and shadow detail. Tiny bright cursors no longer dim the rest of the scene during conversion.
- Audio can be separated from video and edited independently, with volume, mute, fades and track selection for each item. Matching items can be linked again without losing audio settings. Audio can continue past the video against a black background.
- Individual sections support fit, fill, crop and rotation without changing the original recordings.
- HEVC output joins H.264 and AV1.

### Changed

- Adding or duplicating sections automatically fits the whole timeline; clip bodies keep the normal mouse pointer.
- Preview uses hardware decoding where supported and updates continuously while scrubbing. Releasing the scrubber selects the exact frame, and timeline clicks preserve playback. Clip-edge clicks, frame stepping and quick trims follow actual frame boundaries, including variable-frame-rate footage.
- A simpler graphite workspace includes clearer text, larger thumbnails, blue trim handles and a new scissors icon. Export stays at the top right, export settings are in the sidebar, and quick trims are available in clip menus.
- Preview automatically retries the Windows audio output if it becomes unavailable.
- The Rust implementation removes the bundled .NET runtime. The measured portable download is about 25% smaller than 1.0.4; memory use varies by workflow.

## 1.0.4 — 2026-10-09

### Changed

- Portable ZIP names include the app version. Local packaging verifies the new bundle before removing older generated ZIPs and checksums.

### Fixed

- Recording and timeline scrubbers follow the pointer smoothly without jumping to older decoded frames. Release seeks the final frame and restores the previous play/pause state.

## 1.0.3 — 2026-10-09

### Changed

- Timeline actions sit side by side, and compact recording rows leave more clips visible in small windows.
- The wider Recordings panel scales with the window and has a draggable divider for longer filenames.
- Preview frames fit the video's display aspect ratio, including portrait and rotated clips, without oversized black padding caused by window shape.
- Local build shortcuts include the app version and work for alternate app output folders.

### Fixed

- Project recording references are authorized before filesystem access. Network paths and unsupported linked locations are rejected; local symbolic links and junctions resolve to validated local targets.
- Extreme project timestamps are rejected, and timeline ruler rendering and zoom remain bounded at very small display scales.

### Added

- The Recordings section shows **Add all to timeline** alongside **Add to timeline** when the library contains multiple recordings. It appends all recordings in library order, including search-hidden recordings, as one undoable action.

## 1.0.2 — 2026-10-09

### Changed

- Portable downloads show one clearly named executable and short instructions, with video tools in `bin` and guides and licenses in `docs`.
- Moving an existing timeline clip shows the moving block without a floating thumbnail. Recordings dragged from the library retain their thumbnail preview.

### Fixed

- Moving or dragging the edges of a timeline clip preserves its preview frame and keeps the playhead aligned. Edge trims that remove the current frame clamp to the nearest retained frame. Ordinary clicks seek on release.

## 1.0.1 — 2026-10-09

### Fixed

- The white playhead stays steady while freely dragging a clip instead of jumping between two positions.
- Export cleanup retries briefly when Windows keeps a temporary file locked.

## 1.0.0 — 2026-10-09

### Added

- The recording library imports and previews gameplay clips, with name search and drag-and-drop onto the timeline.
- Linked video and audio tracks support free placement, automatic edge snapping, trimming, splitting, quick trims, duplication, and undo/redo. The audio track displays real waveforms.
- Playback follows cuts and gaps and preserves play/pause while scrubbing.
- AV1 and H.264 MP4 exports offer quality and resolution choices, CPU or NVIDIA encoding, progress, and cancellation without changing source recordings.
- Projects preserve the library and timeline edits, with interrupted-session recovery, missing-recording relinking, and preview-cache cleanup.
- The portable Windows app includes its runtime, video tools, and application icon.

### Known limitations

- Windows x64 and SDR video are supported. Editing uses one video track with linked audio and the first audio stream; HDR, separate audio editing, effects, transitions, and titles are unsupported.
- Software preview can briefly pause when switching recordings. NVIDIA Shadowplay capture targeting needs verification while a game is running.
