# User guide

Simple Video Editor v1.3 edits local recordings non-destructively. It needs no .NET runtime. Install it, or run the portable app with the executable, bin and docs folders kept together.

## Installing

Setup first asks who can use the editor. **Just me** installs to `%LOCALAPPDATA%\Programs\Simple Video Editor` without administrator rights; **Everyone on this PC** installs to Program Files after Windows asks for permission. You can change the folder on a later page. Optional components add Start menu and desktop shortcuts, list the editor under **Open with** for MP4, MKV, MOV, WebM, AVI and M4V files, and open `.sveproject` projects on double-click. Open with never changes a video type's default app; to make the editor the default, pick it under **Open with > Choose another app** and select **Always**. The editor also appears in **Settings > Apps > Default apps**.

The portable app can do the same for your account without setup: **… > Add to "Open with"** lists it under **Open with** for those video types and opens `.sveproject` files with it, again without changing default apps. **Remove from "Open with"** undoes it. If you move or rename the portable folder, the next start from the new place updates the entry. When Open with starts another portable copy, **Use this copy for "Open with"** switches it. An installed editor manages Open with through setup, so the menu item does not appear there.

Opening a video with **Open with** puts it on the timeline at 0:00, ready to trim and export. If the editor is already open, the video opens in a new tab there and the window comes to the front. Selecting several videos and opening them together gives each its own tab in one window. Projects (`.sveproject`) open as saved, in their own window.

Running a newer (or the same) installer updates the installation in place and keeps your component choices. Setup never closes a running editor: save your work and close it, then choose Retry. The installer is not code-signed yet, so Windows SmartScreen may show *Windows protected your PC*; choose **More info**, then **Run anyway**.

Uninstall from **Settings > Apps > Installed apps**. Uninstalling removes the editor, its shortcuts and its Open with and project registrations, and never touches your projects or recordings. Settings, window layout, unsaved project recovery and generated previews stay in `%LOCALAPPDATA%\SimpleVideoEditor` unless you tick them on the first uninstall page; portable copies of the editor share that folder.

### Updates

Once a day at startup, the editor asks GitHub (`api.github.com`) for the latest release. If it is newer than yours, **Update available** appears next to **Save**: **Open download page** opens the release page in your browser, and **Skip this version** hides the notice until an even newer one is out. Nothing is downloaded or installed automatically, and the request carries no project, recording or account information, only the editor's version. It uses Windows' proxy settings; a failed check stays silent and runs again at the next start. Turn checks off (or back on) under **… > Check for updates**. The choice lives in `%LOCALAPPDATA%\SimpleVideoEditor\updates.json`.

For scripted installs, `/S` installs silently for the current user. From an elevated prompt, add `/ALLUSERS` to install for everyone. `/D=<folder>` chooses the folder and must come last. `uninstall.exe /S` removes the editor silently and keeps settings, recovery data and previews.

The empty workspace keeps only the essentials visible. Import starts the workflow; search, playback and timeline controls appear when useful. File contains New project, Open project, New tab, and Save as. With several tabs open, close one with its × button or by middle-clicking it, as in a browser. Save stays in the toolbar, and the blue Export button stays at the top right. Export settings live in the Export tab of the right sidebar. The **…** menu (More options) contains Software preview, Clear generated cache, Add to "Open with" (portable copies only), Check for updates, GitHub (opens the project page in your browser), and Stream Deck setup…. Opening a menu keeps the video visible.

The dark-charcoal studio workspace uses high-contrast text and Windows UI fonts when available, with a built-in font fallback. Recording names wrap to two lines; hover for the full filename and details. A narrow library and compact Trim sidebar leave more room for the video. Blue timeline edges identify the selected section and its trim handles.

## Recordings and linked sections

Import files or drop them into the window. Click a recording to preview it; double-click it, use Add to timeline, or drag it onto the timeline to add a section. Add all includes the entire library in library order, including search-hidden recordings, as one undoable edit. A hidden selection cannot be added by the single-recording button. Escape clears search.

Dropping recordings from the library or File Explorer onto the timeline places linked sections at the drop point, choosing the nearest free space if needed. Dropping elsewhere imports into the library. You can also drop a project or recordings onto the executable, or pass filenames when launching it; a project opens with its saved trims and gaps, while recordings go onto the timeline in order from 0:00.

Recordings keep a floating thumbnail outside the timeline. Over the timeline, a linked clip preview shows thumbnails and the actual drop position before release, including snapping and avoiding overlap. Hovering does not edit the project. Timeline video sections show sampled source frames that follow their trim and zoom; images load in the background.

Video and audio start linked. Moving, splitting, trimming or deleting a linked section moves both. Right-click a section and choose **Separate audio**, or use the same button in the inspector, to create an independent item in the audio lane (AUDIO 2 when other sections still have linked audio). Separation keeps its exact trim, timeline position and audio settings. The video then has no linked sound; moving or deleting either item leaves the other in place. Choose **Link audio** in the sidebar or either item’s right-click menu to rejoin matching audio and video, retaining the audio’s volume, track, mute and fades. Their source, trim and timeline position must match; otherwise align them first. Undo and Redo restore either state. Repeated sections of one recording have separate identities. Right-click a recording in **Clips** to open **Show in Explorer** or remove it and all its sections from the project; the original file remains untouched and Undo restores the edit.

Clip edges show a horizontal resize pointer for trimming; clip bodies keep the normal arrow when hovering or moving. The trim pointer stays active throughout the drag, including over a neighboring section.

Clicking a timeline item seeks without changing whether playback is running or paused. Click anywhere in the resize-cursor area at either edge to select the first or last retained frame; dragging the edge still trims. The right edge belongs to that clip, even when another clip starts immediately afterward. Video boundaries follow decoded frames, including variable-frame-rate recordings.

Right-click a video or audio item for Split, Trim before and Trim after at the playhead. Opening the menu preserves the timeline position; unavailable edits are disabled. The Trim sidebar retains the same quick actions and exact In/Out fields. Unsaved changes appear beside the project name inside the editor; the Windows title stays uncluttered.

Move sections freely; nearby edges snap. Existing gaps separate joined groups. Trimming a left edge follows the pointer while the right edge/following sections stay anchored; releasing closes the temporary gap within a joined group. The preview retains the current source frame or clamps to the nearest retained frame. Escape restores the original gesture state. Delete closes only the connected group, preserving separate gaps.

Out points exclude the next frame. A split needs at least one retained frame on each side. Timestamp fields accept seconds, MM:SS.mmm or HH:MM:SS.mmm with a decimal point. Unchanged fields preserve their original precision. Frame stepping uses decoded timestamps, including VFR media, rather than the output frame rate.

## Suggested highlight

Select a timeline video section of at least 15 seconds and click **Suggest highlight** in the timeline toolbar (or choose **Suggest highlight** from the section's right-click menu). Analysis runs 100% locally in the background—combining audio dynamics, full-clip RGB24 video motion and HUD cues, native Windows OCR for on-screen gameplay popups, and a bundled offline YAMNet audio classifier—without uploading any media or locking playback.

When one or more clear moments are found (up to four distinct highlights), warm amber overlays and a subtle activity sparkline appear directly over the clip on the timeline:

- Use `‹ 1/N ›` in the timeline toolbar (or click another amber range directly) to switch between detected moments.
- Dismiss an individual suggestion without clearing the rest using **Skip** in the toolbar, the `#N ×` badge close button, middle-clicking a highlight range, or right-clicking a highlight/clip. Dismissals and handle adjustments support `Ctrl+Z` / `Ctrl+Y` undo and redo without marking the project unsaved.
- Drag the start or end handle to fine-tune boundaries frame by frame; manually adjusted regions highlight in cobalt blue and switch **Accept** to **Apply** while keeping the original suggestion visible in amber.
- Click **Preview** to play only the active highlight range.
- Click **Accept** (or **Apply**) to commit one undoable trim (`Ctrl+Z` restores the full clip). Standalone clips stay anchored at their start position without leaving a leading black gap; other timeline sections, gaps, and independent audio items stay intact.
- When multiple moments are found, click **Keep all (N)** to split the remaining suggestions into separate timeline clips in one undoable edit so you can review or batch-export each play individually.
- Click **×** (dismiss all) or press `Escape` to clear all overlays without modifying the project.

Detected ranges automatically include pre-action buildup before opening shots, isolate separate microphone tracks on dual-track Shadowplay recordings so voice callouts over quiet footage do not trigger false highlights, and suppress spectator, placement, buy-phase, combat-report, and death-screen overlays. If a recording is static, quiet, already tightly trimmed, or continuously active without a clear peak, the editor abstains cleanly instead of guessing a bad cut.

## One-button Shadowplay and Stream Deck workflow

You can trigger an Instant Replay capture and have Simple Video Editor prepare the new clip quietly in the background without stealing focus from a fullscreen or borderless game.

### Easy setup (no manual paths needed)

1. Open Simple Video Editor, click **…** (More options) at the top right, and choose **Stream Deck setup…**.
2. Simple Video Editor automatically detects your NVIDIA Shadowplay recording folder (falling back to your Windows Videos folder), or you can click **Choose folder…** to pick a different folder.
3. Choose **Stage for review** (default—parks the preview at the highlight start so you can press `Space` to watch, adjust handles, or click **Accept**) or **Auto-trim highlight** (`Ctrl+Z` restores the full clip).
4. Click **Save shortcut…** to choose where to save `Quick Clip - Simple Video Editor.lnk` (or click **Copy command**).
5. In the Elgato Stream Deck app, create a **Multi Action** with two steps:
   - **System → Hotkey**: your NVIDIA Shadowplay **Save Instant Replay** shortcut (usually `Alt+F10`).
   - **System → Open**: click **Browse** and pick the `Quick Clip - Simple Video Editor.lnk` shortcut you saved (or paste the copied command).
6. *(Optional)* Set the Multi Action button icon to [stream-deck-icon.png](images/stream-deck-icon.png) (included in `docs/images/stream-deck-icon.png` inside both the repository and portable ZIP).

If Simple Video Editor is already running (minimized on your taskbar or open on another monitor), pressing the button again hands the new clip to the existing window and opens it in a **new tab** with its suggested trim ready, rather than launching duplicate windows. You can also open a blank tab anytime from **File → New tab**.

### Command-line flags

For custom scripts or shortcuts, `Simple Video Editor.exe` supports these flags directly:

| Flag | Behavior |
| --- | --- |
| `--background` | Starts minimized and inactive on the taskbar, deferring video playback, audio output, waveforms, and filmstrips until you switch to the window. |
| `--watch-new-clip [folder]` | Waits quietly before opening a window until a newly saved `.mp4`, `.mkv`, `.mov`, or `.m4v` recording finishes flushing inside your auto-detected Shadowplay / Windows Videos folder (or an explicit `[folder]`) and its game subfolders. Exits silently if no clip arrives within the timeout. |
| `--watch-timeout <seconds>` | Sets how long `--watch-new-clip` waits (default `45`, clamped to `1..300`). |
| `--add-to-timeline` | Places imported startup recordings directly on the timeline starting at `0:00`. |
| `--suggest-highlight` | Implies `--add-to-timeline`, stages a Suggested highlight overlay on the first timeline section once imported, and parks the playhead at the highlight start so `Space` previews it immediately. |
| `--apply-suggestion` | Implies `--suggest-highlight` and automatically applies the suggested trim when one is found. Pressing `Ctrl+Z` after switching to the editor immediately restores the full recording. |

Files written within the last few seconds before launch are included so launching right after the capture hotkey does not miss the new recording. If NVIDIA shows its overlay over the editor itself, see the [editor-only NVIDIA exclusion](nvidia-capture.md).

## Navigation and shortcuts

Drag the recording scrubber or timeline ruler to seek. The pointer owns the playhead during the drag. Release submits the final seek and restores the previous play/pause intent after it settles. The last valid preview stays visible while a seek completes, and the picture keeps updating during a continuous drag. Releasing submits the exact final position. Native preview can use hardware decoding for supported recordings; Software preview retains CPU decoding. The timeline endpoint shows the final retained frame. Playback continues across sections and black/silent gaps.

| Shortcut | Action |
| --- | --- |
| Ctrl+I / Ctrl+F | Import / search recordings |
| Ctrl+N / Ctrl+O | New / open project |
| Ctrl+S / Ctrl+Shift+S | Save / save as |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | Undo / redo |
| Ctrl+B or S | Split at the playhead |
| Space / Left / Right | Play or pause / previous or next frame |
| Q / W | Trim before / after, retaining the current frame |
| I / O | Set selected section in / out |
| Delete | Delete selected video/audio item |
| Alt+Left / Alt+Right | Swap with the previous / next section |
| Shift+F10 | Selected section context menu |
| Escape while dragging | Cancel the gesture |
| Escape during import | Cancel import |
| Ctrl+Scroll (on timeline) | Zoom timeline anchored at cursor |
| Scroll wheel (on timeline) | Pan timeline horizontally |

Tab moves keyboard focus between controls, including timeline sections; Enter selects the focused section. A white inner outline identifies the focused section. Frame stepping, Split, Delete, Undo and Space playback remain available while a section has focus. Shift+F10 opens its context menu; Escape closes the menu and restores section focus. Text fields own ordinary editing keys while focused. Adding or duplicating sections automatically fits the whole timeline, including independent audio, and returns the view to its start. Use `Ctrl+Scroll`, the timeline Zoom slider, or Fit to change the visible scale; plain scroll wheel pans horizontally when zoomed in, and trimming or splitting retains your chosen zoom.

## Audio, framing and color

The right-hand inspector organizes controls into four tabs: **Trim** (In/Out, quick trims, Separate/Link audio, and Reset), **Audio** (track selection, volume, mute, and fades), **Video** (fades and crossfades, fit/fill/crop, rotation, and recording color interpretation), and **Export** (output size, frame rate, color, codec, quality, and GPU preference). Switching tabs does not edit the project.

Preview uses the Windows default audio output. If the device becomes unavailable during playback, the status bar explains the problem and the editor retries; check the selected Windows output if sound does not return.

Audio selects one source audio stream per section; the default uses the first stream. Gain, mute and fades are saved, undoable, previewed and exported. Output audio is stereo AAC at 48 kHz. Video-only sources receive silence. Select an independent audio item to open its Audio controls, then use **Volume** to make just that item quieter or louder (0 dB keeps its original level). Its waveform reflects volume and mute. Click a point in the audio item to seek there. Drag its body to move it, drag either edge to trim, or use Split/Delete on the selected audio item. Independent items share one lane and cannot overlap one another; they can play alongside audio still linked to other video sections. When audio continues beyond the video, preview and export show black video while the audio continues. Scrubbing this tail keeps the requested position. Music-file import and additional mixing lanes remain later work.

**Fades** at the top of the Video tab fade a section in from black, out to black, or crossfade it from the previous section. A crossfade needs the previous section to end exactly where this one starts; otherwise its field stays disabled, and moving the sections apart later keeps the setting but turns the crossfade off. The crossfade is centered on the cut, so the timeline length and every position stay the same. It uses frames just past each trim when the recording has them and holds the first or last frame where it does not. Linked audio crossfades with the picture, and a crossfade replaces the fade on its side. Splitting a section keeps the fade in and crossfade on the first part and the fade out on the second. Fades preview directly. Each crossfade is rendered once in the background at preview size, with the same processing as export, and the preview plays that render over the crossfade; until it is ready the preview shows a plain cut there. Crossfade renders are SDR, and **Clear generated cache** under More options removes them. Projects that use fades or crossfades save in a newer format that earlier versions refuse to open, so they never open without the effects.

Fit adds letterboxing. Fill covers the output frame. Crop uses normalized source coordinates; rotation is non-destructive. Intrinsic display rotation and non-square pixels are normalized before user framing. Export always reads original recordings.

Sources report transfer, primaries, matrix, range and pixel format. PQ and HLG are detected from transfer metadata; a 10-bit pixel format alone does not imply HDR. Unspecified YUV metadata defaults to SDR Rec.709 and unspecified RGB to sRGB. The selector under Recording color overrides incorrect source signaling and persists in the project.

Choose SDR Rec.709 or HDR10/PQ output. PQ and HLG sources use the same SDR conversion in preview, library thumbnails and exports. Compatible Vulkan graphics enable scene-aware tone and color mapping; other systems retain standard CPU conversion. HDR-to-HDR output keeps its original exposure. HDR10 output uses 10-bit Rec.2020/PQ through AV1 or HEVC. H.264 remains SDR. Native HDR preview is requested only when Windows reports active HDR on the preview display; software rendering always uses SDR. HDR footage keeps an HDR or SDR indicator; hover it for the rendering mode. Enable **Software preview** inside the **…** (More options) menu for CPU decoding and software video presentation if native playback causes problems; scene-aware color conversion can still use the GPU. Changing Windows/display state is detected on the playback worker without changing system settings.

Current-display HDR appearance is user-confirmed and local game/Shadowplay controls pass. The user-confirmed Windows/NVIDIA HDR-to-SDR game-switch recording issue is external to the editor. Native/software round trips between the connected HDR and SDR monitors pass. Manual HDR toggles, mixed-DPI transitions and full screen-reader workflows remain tracked in the release checklist. A negotiated PQ target or ordinary screenshot alone does not prove physical HDR output.

## Export

Choose dimensions, rational frame rate, color, codec, quality and GPU preference under the **Export** tab in the right sidebar before clicking **Export** (top right). Right-click any timeline clip for **Export this clip…** to save just that clip starting at `0:00`, or use **Export clips…** when two or more clips are on the timeline to batch-export each clip to its own MP4 file. Lower quality numbers preserve more detail. NVIDIA support is probed using the actual encoder; unsupported hardware falls back to CPU. Export freezes its project/settings snapshot, encodes sections and black/silent gaps consistently, then joins video with AAC audio.

Existing output is replaced only after duration/color/full-decode verification. Cancel preserves the prior destination. Project saves and exports reject source paths and source file identities, including hard links. Temporary .sve-export-* work folders are removed after completion or cancellation. An interrupted export may leave its own work folder beside the destination; remove it only once that editor is closed.

## Projects, recovery and cache

Opening schema-1 projects preserves library order, repeated recordings, gaps and exact trims without rewriting the original. Save initially asks for a new filename; v1.0.x cannot read the new format. Projects with separated audio use schema 3, which earlier Rust candidates cannot open. Projects without separated audio retain schema 2. Keep the original project for rollback. Locate each missing recording when prompted; loading commits only after all replacements cover the saved cuts. Cancel leaves the current project open.

Projects save stable identities, audio/framing/color choices and output settings. Atomic replacement protects the previous saved file if writing fails. Unsaved recovery sessions live under %LOCALAPPDATA%/SimpleVideoEditor/recovery, each with an independent exclusive lease. Recovery skips live windows and other active prompts. Closing/discarding affects only the current session; the legacy recovery file is recognized.

Clear generated cache under … is optional disk-space maintenance; normal editing does not require it. It clears recognized generated thumbnails, waveforms, and highlight analysis cache files. It preserves unrelated files, recovery and current source identities, and refuses linked cache folders. Native dependencies and decoded caches stay local; no recording is uploaded by the editor.

If NVIDIA shows its game-overlay banner over the editor or selects it for game capture, an optional [editor-only NVIDIA exclusion](nvidia-capture.md) is available. It leaves game recording settings unchanged and is configured separately from the portable app.
