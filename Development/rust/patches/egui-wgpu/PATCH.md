# Patched egui-wgpu 0.33.3

Unmodified crates.io `egui-wgpu` 0.33.3 (upstream commit `44cdd653e2317d300fb8a6c9c36b03f23991e803`, `crates/egui-wgpu` in https://github.com/emilk/egui), dual-licensed MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), with one change in `src/lib.rs` (`RenderState::create`):

- Upstream enumerates every adapter and keeps them in `RenderState::available_adapters` for the life of the window. On Direct3D 12 each adapter holds a live device, so a PC with an integrated and a discrete GPU keeps three devices (both GPUs and the WARP software rasterizer) while rendering with one.
- The patch enumerates only when a custom `native_adapter_selector` needs the list. Otherwise `available_adapters` is empty and `request_adapter` releases the adapters it does not pick.

The editor does not read `available_adapters`. Measured on an RTX 5070 Ti with an AMD integrated GPU, the idle working set fell from about 160 to 107 MiB and private memory by about 63 MiB.

`Development/rust/Cargo.toml` applies it with `[patch.crates-io]`. When upgrading egui, check whether upstream still keeps every adapter (0.38.1 does). If it does, copy the new release's crate source here, apply the same change and update this note; otherwise remove the patch.
