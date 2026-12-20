# v1.3.1 release checklist - 2026-12-20

v1.3.1 is a patch release. Videos opened with "Open with", dropped onto the executable, or passed on the command line go onto the timeline at 0:00. When an editor is already running, each opened video arrives there as a new active tab and the window comes to the front. Middle-clicking a tab closes it. PR #16 was squash-merged as `0a2a217`, tagged `v1.3.1` and published on 2026-12-20 after the checks below. Merging and publishing follow the [release procedure](releasing.md).

## Software verification

The release executable (SHA-256 `E7C87610A8D73FD7A940B2DA289CC1363B63F4C0FC471017294F773E6A75BD0F`) comes from the published portable ZIP. The changes since v1.3.0 are limited to startup, the hand-off to a running editor, and the tab bar. Gates marked "not rerun" keep their [v1.3.0 results](https://github.com/Gimbuhh/Simple-Video-Editor/blob/v1.3.0/docs/release-readiness.md) for code that did not change. Generated recordings and full reports remain in ignored artifacts.

| Gate | Scope and result |
| --- | --- |
| Core and persistence | Formatting, strict Clippy, workspace tests, contracts and the release inspector pass on the merged source. Unit tests cover handing a video to a running editor and withdrawing the request when no editor takes it. |
| Native media and NVIDIA exports | Not rerun; media, export and playback code is unchanged since v1.3.0. CPU media checks pass in CI. |
| Startup and "Open with" | On a candidate build, the launch test passes for a project, several recordings (placed on the timeline at 0 and 3 seconds), relative filenames, and a video opened while an editor runs (it arrives as the active second tab with its clip on the timeline, and the editor comes to the front). Three launches started at once with no editor running leave one editor with three tabs. |
| Desktop interaction | Not rerun. The desktop UI matrix has no case for middle-clicking tabs; the user tested it on the installed build. |
| Failure recovery | Not rerun; preview fallback and audio endpoint handling are unchanged since v1.3.0. |
| Portable package | The downloaded release ZIP passes layout, checksum, embedded version, native pins, no-.NET startup, relocation, persistence, export and playback checks. The nine packaging safeguards pass. Native pins are unchanged since v1.2.0. |
| Installer | The release workflow passes all 91 installer checks elevated, including the all-users install. The local per-user check did not run, because the user's own installation was registered on the test account. The installer is not code-signed. |
| Windows CI | The final PR revision `99fc09a`, the merged `main` commit and the `v1.3.1` tag workflow pass. Local passing checks do not substitute for that revision's CI result. |

## Physical acceptance

The user installed the v1.3.1 installer on an NVIDIA RTX PC with Windows HDR enabled, tested "Open with", the hand-off to a running editor and middle-click on tabs, and reported that everything works. Manual Windows HDR toggles, genuine mixed-DPI transitions and a complete screen-reader workflow remain unverified. App scaling, framebuffer comparisons and accessibility-tree checks establish narrower contracts. These are outstanding acceptance checks, not confirmed defects or certified configurations.

On one HDR OLED monitor driven by NVIDIA with multiplane overlays, the automated desktop checks made the monitor go black briefly, and other apps did the same. Turning overlays off in Windows (`OverlayTestMode` = 5) stopped it. This is treated as an external display issue that the checks trigger often because they rebuild and resize the preview surface many times in a row.

NVIDIA can separately recognize the editor as a game. A [per-editor driver exclusion](nvidia-capture.md) resolves that classification on the tested machine without changing game/capture settings. It is optional machine configuration using an undocumented vendor flag, not a portable app-wide guarantee.

## Merge, release and rollback

- PR #16 was squash-merged after the user tested the installer and approved the merge, and its checks passed.
- The `v1.3.1` tag points at the merged `main` commit. The workflow prepared a draft; its assets, checksums and description were verified before publication was authorized.
- Preserve published releases, the pinned native-dependency mirror (`MediaMirrorTag`) and original projects. The project format is unchanged since v1.3.0. Projects that use fades or crossfades cannot be opened by v1.2.0 and earlier; projects saved by v1.1 and later cannot be opened by v1.0.x.
- v1.3.0 users see the update notice for v1.3.1. v1.2.0 users learn about it only from GitHub.
- Video sections support fade to and from black and crossfades. Other transition styles, music-file import and additional audio mixing lanes remain later work.
