# v1.3.0 release checklist - 2026-12-20

v1.3.0 adds video fades and crossfades, a Windows installer beside the portable ZIP, "Open with" for installed and portable copies, an update notice, a GitHub link in More options, and lower memory and playback CPU use. PR #14 was squash-merged as `9c2be8f`, tagged `v1.3.0` and published on 2026-12-20 after the checks below. Merging and publishing follow the [release procedure](releasing.md).

## Software verification

The release executable (SHA-256 `660A1D2F304B4C088A9107159818795ECD9A0340DEB9F06942B715805E3F0516`) comes from the published portable ZIP. Gates marked "release executable" ran against that file; the others ran on the merged source or on a candidate build whose later changes touch only menu code. Generated recordings and full reports remain in ignored artifacts.

| Gate | Scope and result |
| --- | --- |
| Core and persistence | Formatting, strict Clippy, workspace tests, contracts and the release inspector pass on the merged source. Video fade and crossfade tests cover touching-section rules, kept frames and positions, and rendered pixels. |
| Native media and NVIDIA exports | All 44 GPU media checks and all 9 playback checks pass on the v1.3.0 candidate. |
| Desktop interaction | Native and software preview at 100-200% app scale pass on the release executable: 44, 44, 44 and 51 native checks and 45, 45, 45 and 52 software checks for the SDR, PQ, HLG and audio fixtures. They include the crossfade preview render, adding and removing "Open with" in a private registry tree, the update notice and its skip action, and More options row alignment. |
| Failure recovery | Native-to-software fallback (46 to 53 checks per case) and a missing audio endpoint (44 to 53 checks per case) pass in all 16 cases on the release executable. |
| Startup and portable package | 100 isolated startups pass on the release executable. The downloaded release ZIP passes layout, checksum, embedded version, native pins, no-.NET startup, relocation, persistence, export and playback checks. The nine packaging safeguards pass. Native pins are unchanged since v1.2.0. |
| Installer | Silent per-user install, update and uninstall pass locally (49 checks). The release workflow repeats them elevated, including the all-users install. The installer is not code-signed. |
| Windows CI | The final PR revision `d2287d7` and the `v1.3.0` tag workflow pass. Local passing checks do not substitute for that revision's CI result. |

The [changelog](../CHANGELOG.md) records the v1.2.0 to v1.3.0 memory and playback CPU measurements and their hardware. The [GPUI evaluation](gpui-evaluation.md) explains why the editor stays on egui.

## Physical acceptance

The user installed and tested the v1.3.0 installer on an NVIDIA RTX PC with Windows HDR enabled. Manual Windows HDR toggles, genuine mixed-DPI transitions and a complete screen-reader workflow remain unverified. App scaling, framebuffer comparisons and accessibility-tree checks establish narrower contracts. These are outstanding acceptance checks, not confirmed defects or certified configurations.

On one HDR OLED monitor driven by NVIDIA with multiplane overlays, the automated desktop checks made the monitor go black briefly, and other apps did the same. Turning overlays off in Windows (`OverlayTestMode` = 5) stopped it. This is treated as an external display issue that the checks trigger often because they rebuild and resize the preview surface many times in a row.

NVIDIA can separately recognize the editor as a game. A [per-editor driver exclusion](nvidia-capture.md) resolves that classification on the tested machine without changing game/capture settings. It is optional machine configuration using an undocumented vendor flag, not a portable app-wide guarantee.

## Merge, release and rollback

- PR #14 was squash-merged after the user tested the installer and approved the merge, and its checks passed.
- The `v1.3.0` tag points at the merged `main` commit. The workflow prepared a draft; its assets, checksums and description were verified before publication was authorized.
- Preserve published releases, the pinned native-dependency mirror (`MediaMirrorTag`) and original projects. Projects that use fades or crossfades cannot be opened by v1.2.0 and earlier; projects saved by v1.1 and later cannot be opened by v1.0.x.
- The update notice starts with v1.3.0, so v1.2.0 users learn about this release only from GitHub.
- Video sections support fade to and from black and crossfades. Other transition styles, music-file import and additional audio mixing lanes remain later work.
