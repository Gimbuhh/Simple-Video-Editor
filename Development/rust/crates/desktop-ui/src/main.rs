#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod audio_playback;
mod playback;
mod startup;
mod ui;
mod updates;
mod verification;
use eframe::egui;
fn main() -> eframe::Result {
    verification::install_desktop_diagnostics();
    let capture_hold = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--verify-desktop")
        && std::env::args_os().any(|a| a == "--capture-hold");
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--verify-media")
    {
        if let Err(error) = verification::media() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let verify_desktop = std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--verify-desktop");
    let launch_verify = std::env::var_os("SVE_VERIFY_LAUNCH_DIRECTORY").is_some();
    let custom_inbox = std::env::var_os("SVE_QUICK_CLIP_INBOX_DIR").is_some();
    let mut launch = startup::parse_options(std::env::args_os().skip(1));
    let quick_clip_launch = launch.background || launch.watch_new_clip.is_some();
    if let Some(target) = launch.watch_new_clip.clone() {
        let dir = match target {
            startup::WatchTarget::Auto => platform_windows::default_capture_directory(),
            startup::WatchTarget::Directory(path) => Some(path),
        };
        let found = dir.and_then(|folder| {
            startup::wait_for_new_clip(
                &folder,
                std::time::Duration::from_secs(launch.watch_timeout_secs),
            )
        });
        if let Some(clip) = found {
            launch.paths.push(clip);
        } else if launch.paths.is_empty() {
            return Ok(());
        }
    }
    let inbox_enabled = !verify_desktop && (!launch_verify || custom_inbox);
    // Videos opened by filename ("Open with", dropping onto the exe, the command
    // line) go straight onto the timeline; projects open as projects.
    let opened_videos = !quick_clip_launch
        && !verify_desktop
        && !launch.paths.is_empty()
        && !launch.paths.iter().any(|path| startup::is_project(path));
    if opened_videos {
        launch.add_to_timeline = true;
    }
    if inbox_enabled
        && quick_clip_launch
        && !launch.paths.is_empty()
        && let Some(root) = startup::quick_clip_inbox_root()
    {
        let mut all_handed_off = true;
        for path in &launch.paths {
            if startup::try_handoff(
                &root,
                &startup::IncomingClipRequest {
                    path: path.clone(),
                    add_to_timeline: launch.add_to_timeline,
                    suggest_highlight: launch.suggest_highlight,
                    apply_suggestion: launch.apply_suggestion,
                    activate: false,
                },
            )
            .is_none()
            {
                all_handed_off = false;
                break;
            }
        }
        if all_handed_off {
            return Ok(());
        }
    }
    let mut quick_clip_host = None;
    if inbox_enabled
        && opened_videos
        && let Some(root) = startup::quick_clip_inbox_root()
    {
        // Open each video as a new tab in a running editor. Several files opened
        // together start several processes at once: the first claims the inbox
        // and the others hand their files to it.
        platform_windows::allow_foreground_handoff();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut remaining = std::mem::take(&mut launch.paths);
        while !remaining.is_empty() {
            let request = startup::IncomingClipRequest {
                path: remaining[0].clone(),
                add_to_timeline: true,
                suggest_highlight: false,
                apply_suggestion: false,
                activate: true,
            };
            if let Some(file) = startup::try_handoff(&root, &request) {
                if !startup::wait_for_handoff(&file, std::time::Duration::from_secs(10)) {
                    break;
                }
                remaining.remove(0);
            } else if let Some(host) = startup::QuickClipHost::try_claim(&root) {
                quick_clip_host = Some(host);
                break;
            } else if std::time::Instant::now() >= deadline {
                break;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        if remaining.is_empty() {
            // Keep the foreground right alive until the editor has used it.
            std::thread::sleep(std::time::Duration::from_millis(750));
            return Ok(());
        }
        launch.paths = remaining;
    }
    if quick_clip_host.is_none() && inbox_enabled {
        quick_clip_host = startup::quick_clip_inbox_root()
            .and_then(|root| startup::QuickClipHost::try_claim(&root));
    }
    let icon = image::load_from_memory_with_format(
        include_bytes!("../../../../assets/app-icon.png"),
        image::ImageFormat::Png,
    )
    .expect("The embedded application icon must be a valid PNG")
    .resize_exact(256, 256, image::imageops::FilterType::Lanczos3)
    .into_rgba8();
    let persist_window = !verify_desktop && !launch_verify && !capture_hold;
    let saved_window = if persist_window {
        startup::window_state_path().and_then(|p| startup::load_window_placement(&p))
    } else {
        None
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_icon(egui::IconData {
            rgba: icon.into_raw(),
            width: 256,
            height: 256,
        })
        .with_inner_size([1360.0, 900.0])
        .with_min_inner_size([1000.0, 740.0]);
    if persist_window {
        if let Some(pos) = platform_windows::initial_viewport_position(saved_window, 1360.0, 900.0)
        {
            viewport = viewport.with_position(pos);
        }
        if !launch.background && saved_window.is_some_and(|w| w.maximized) {
            viewport = viewport.with_maximized(true);
        }
    }
    if capture_hold || launch.background {
        viewport = viewport.with_active(false);
    }
    let mut graphics = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    let device_descriptor = graphics.device_descriptor.clone();
    graphics.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut descriptor = device_descriptor(adapter);
        descriptor.memory_hints = wgpu::MemoryHints::MemoryUsage;
        descriptor
    });
    graphics.instance_descriptor.backends = wgpu::Backends::DX12;
    // Present via DirectComposition (IDXGIFactory2::CreateSwapChainForComposition)
    // like Chromium, Electron, and WinUI apps instead of a classic HWND game
    // swapchain so hardware-accelerated UI on the discrete GPU does not trigger
    // NVIDIA Shadowplay / Overlay or game-HUD hooks.
    graphics
        .instance_descriptor
        .backend_options
        .dx12
        .presentation_system = wgpu::wgt::Dx12SwapchainKind::DxgiFromVisual;
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(graphics),
            ..Default::default()
        },
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Simple Video Editor",
        options,
        Box::new(move |cc| {
            verification::record_desktop_renderer(cc)?;
            Ok(Box::new(ui::EditorApp::new(
                cc,
                launch,
                quick_clip_host,
                saved_window,
                persist_window,
            )?))
        }),
    )
}
