# GPUI evaluation

The roadmap asked whether moving the editor from egui to GPUI would lower RAM and CPU use. This compares two equivalent minimal shells, built before any port. **Decision (2026-12-20): stay on egui.** The throwaway prototype workspace was not kept; this record and the measurement script (`Development/scripts/measure-builds.ps1`) are what remain.

## Method

- **Shells:** `proto-egui` (eframe/egui 0.33.3, wgpu DX12 through DirectComposition, exactly the editor's setup) and `proto-gpui` (GPUI 0.3.0, Direct3D 11). Both share one manifest and `proto-core`, which runs the editor's `native-mpv` preview.
- **Same UI:** header buttons, preview, transport with a live time label, and a timeline with a ruler, about 450 waveform bars and a playhead. Both redraw once per new player position (60 Hz) during playback.
- **Measurement:** `Development/scripts/measure-builds.ps1`, three alternating samples per case, a 30-second 3840x2160 60 fps H.264 recording, the default 1360x900 window.
- **Machine:** RTX 5070 Ti (driver 621.47) and a 2560x1440 360 Hz display.
- **Representativeness check:** the egui shell matches the full editor closely in a paused native preview (working set 475 vs 482 MiB, dedicated GPU memory 567 vs 560 MiB).
- **Caveat:** private commit varied between runs by up to 300 MiB for both toolkits, so working set and GPU memory are the reliable memory measures here.

## Results

CPU is the percentage of one logical core. Memory is MiB.

| Case | egui CPU | GPUI CPU | egui working set | GPUI working set | egui GPU dedicated | GPUI GPU dedicated |
|---|---|---|---|---|---|---|
| Empty window | 0.17 | 2.49 | 152 | 57 | 97 | 33 |
| Native preview, paused | 0.04 | 1.80 | 475 | 375 | 567 | 507 |
| Software preview, paused | 0.09 | 2.06 | 620 | 534 | 111 | 45 |
| Native preview, playing | 8.2 | 13.6 | 355 | 264 | 569 | 510 |
| Software preview, playing | 108.7 | 100.9 | 676 | 589 | 118 | 53 |

The full editor (v1.3.0 candidate) in the same cases, for scale: empty 158 MiB, native preview 493 MiB, Software preview 623 MiB working set; 14.9% CPU during native playback and 91.6% during Software playback.

Other differences:

- **Window appears:** about 35 ms after launch with egui, about 180 ms with GPUI.
- **Executable:** 27 MB (egui shell) vs 38 MB (GPUI shell).
- **Frame cost during playback:** both run at 60 fps. Building a frame takes about 0.08 ms in egui's `update()` (tessellation and rendering not included) and about 0.26 ms in GPUI's render, layout and paint. The GPUI main thread uses about twice the CPU of egui's.
- **Segment heap:** the Windows segment heap, which GPUI's default manifest enables, made no meaningful difference to the egui shell. GPUI's memory advantage comes from its renderer and runtime, not the heap.

## Why GPUI costs CPU at idle

GPUI's Windows platform layer calls `RedrawWindow(RDW_INVALIDATE)` on every window on every vsync, so the UI thread handles a `WM_PAINT` 360 times a second on this display even when nothing changes. The cost grows with the refresh rate and is not configurable.

The prototype also found a trap. GPUI windows lack `WS_CLIPCHILDREN`, so each of those invalidations also reached mpv's native preview window, and mpv re-rendered the paused frame at 360 Hz (28.5% CPU while paused). Setting `WS_CLIPCHILDREN` on the GPUI window, which winit does for egui, removes that, and the table above includes the fix.

## Conclusion and decision

GPUI would save about 90 to 100 MiB of working set and about 60 MiB of GPU memory in every case, roughly a fifth of the editor's footprint with a preview open. It would not lower CPU use. It uses more during native playback and about 2% of a core at idle on a 360 Hz display, where egui uses almost none, and its window opens about 150 ms later.

Against that saving, a port would mean:

- rewriting about 16,900 lines of egui UI code;
- following the latest stable Rust, since GPUI has no MSRV, and absorbing breaking changes while GPUI is pre-1.0;
- carrying fixes such as `WS_CLIPCHILDREN` for the native preview.

The decision is to stay on egui. Reasons to revisit: GPUI stops redrawing idle windows on every vsync, or memory becomes the editor's main constraint. A follow-up found about half of egui's extra idle memory: egui-wgpu kept a Direct3D 12 device alive for every adapter. Patching that (v1.3.0) cut the editor's idle working set from about 160 to 107 MiB. Most of the remaining difference is the Direct3D 12 device and driver itself; wgpu has no Direct3D 11 backend to compare.
