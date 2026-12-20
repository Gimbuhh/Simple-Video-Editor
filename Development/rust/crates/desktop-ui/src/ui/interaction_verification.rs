use super::*;
use crate::verification::{AudioPhase, VerifyPhase, VfrPhase};
impl EditorApp {
    fn verify_video_overlays(&self, ctx: &egui::Context) -> media_engine::Result<()> {
        let status = self
            .playback
            .as_ref()
            .ok_or("Missing preview under menu")?
            .status();
        if status.software {
            return Ok(());
        }
        let rect = self.controls["preview"];
        let scale = ctx.pixels_per_point();
        let overlays = floating_rects(ctx);
        for overlay in &overlays {
            let overlap = rect.intersect(*overlay).shrink(2.0);
            if overlap.is_positive() {
                let p = (overlap.center() - rect.min) * scale;
                if self.video.visible_at(p.x as i32, p.y as i32)? {
                    return Err("Native video covers an overlapping popup".into());
                }
            }
        }
        let point = [
            rect.center(),
            rect.left_top() + Vec2::splat(4.0),
            rect.right_bottom() - Vec2::splat(4.0),
        ]
        .into_iter()
        .find(|p| !overlays.iter().any(|r| r.contains(*p)))
        .ok_or("Menu unexpectedly covers the whole preview")?;
        let p = (point - rect.min) * scale;
        if !self.video.visible_at(p.x as i32, p.y as i32)? {
            return Err("Opening a menu hides native video outside its bounds".into());
        }
        Ok(())
    }

    pub(super) fn verify(&mut self, ctx: &egui::Context) {
        let Some(mut test) = self.verification.take() else {
            return;
        };
        let result = (|| -> media_engine::Result<()> {
            if test.recorded_phase != Some(test.phase) {
                std::fs::write(test.directory.join("phase.txt"), test.phase.to_string())?;
                test.recorded_phase = Some(test.phase);
            }
            if test.launch_files {
                if test.started.elapsed() > Duration::from_secs(60) {
                    return Err(format!("Filename startup timed out: {}", self.message).into());
                }
                let expect_tabs: usize = std::env::var("SVE_VERIFY_EXPECT_TABS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1);
                if self.tools.is_none()
                    || self.busy
                    || !self.startup_paths.is_empty()
                    || self.startup_suggest_highlight
                    || self.highlight.pending.is_some()
                    || self.incoming_tab_jobs > 0
                    || !self.pending_incoming.is_empty()
                    || self.tab_order.len() < expect_tabs
                    || test.phase == VerifyPhase::Done
                {
                    return Ok(());
                }
                if crate::startup::is_project(&test.source) {
                    let expected = self
                        .tools
                        .as_ref()
                        .unwrap()
                        .load_project(&test.source, &uncancelled())?;
                    if SavedProject::capture(&self.editor) != expected {
                        return Err("Filename startup changed the project, trims or gaps".into());
                    }
                    test.checks.push("Normal project filename startup preserves recordings, trims, gaps and settings".into());
                } else {
                    let paths = &test.launch_paths;
                    // The startup files fill the first tab; later tabs come from handoffs.
                    let first = self
                        .tab_order
                        .first()
                        .copied()
                        .unwrap_or(self.active_tab_id);
                    let first_sources = if first == self.active_tab_id {
                        &self.editor.metadata().sources
                    } else {
                        &self
                            .inactive_tabs
                            .get(&first)
                            .ok_or("The first tab is missing")?
                            .editor
                            .metadata()
                            .sources
                    };
                    if paths.len() != first_sources.len()
                        || paths.iter().zip(first_sources).any(|(path, source)| {
                            !platform_windows::same_file(path, std::path::Path::new(&source.path))
                                .unwrap_or(false)
                        })
                    {
                        return Err(format!(
                            "Normal media filename startup failed: {}",
                            self.message
                        )
                        .into());
                    }
                    test.checks.push(
                        "Normal media filename startup imports every recording in order".into(),
                    );
                    if expect_tabs > 1 {
                        let opened = &self.editor.metadata().sources;
                        if self.tab_order.last() != Some(&self.active_tab_id)
                            || opened.len() != 1
                            || paths.iter().any(|path| {
                                platform_windows::same_file(
                                    path,
                                    std::path::Path::new(&opened[0].path),
                                )
                                .unwrap_or(false)
                            })
                            || self.editor.timeline().clips().len() != 1
                        {
                            return Err(
                                "A video opened in the running editor did not become the active tab with its clip on the timeline"
                                    .into(),
                            );
                        }
                        test.checks.push(
                            "A video opened while the editor runs arrives as the active new tab with its clip on the timeline"
                                .into(),
                        );
                    }
                    if test.launch_add_to_timeline {
                        let clip = self
                            .editor
                            .timeline()
                            .clips()
                            .first()
                            .cloned()
                            .ok_or("Startup did not place the opened clip on the timeline")?;
                        if clip.timeline_start.abs() > 1e-6 {
                            return Err(format!(
                                "Startup clip was not anchored at 0:00 (timeline_start={})",
                                clip.timeline_start
                            )
                            .into());
                        }
                        test.checks
                            .push("Startup places the opened clip on the timeline at 0:00".into());
                        if test.launch_apply_suggestion {
                            let source = self
                                .editor
                                .metadata()
                                .sources
                                .iter()
                                .find(|s| s.id == clip.source)
                                .cloned()
                                .ok_or("Missing source for trimmed startup clip")?;
                            if clip.source_in > 0.01 || clip.source_out < source.duration - 0.01 {
                                if !self.editor.can_undo() {
                                    return Err(
                                        "Auto-applied highlight suggestion is not undoable".into(),
                                    );
                                }
                                self.history(false);
                                let restored = self
                                    .editor
                                    .timeline()
                                    .clips()
                                    .first()
                                    .cloned()
                                    .ok_or("Undo removed the startup clip")?;
                                if restored.source_in > 0.01
                                    || (restored.source_out - source.duration).abs() > 0.05
                                {
                                    return Err(
                                        "Ctrl+Z after auto-applied highlight did not restore the full recording"
                                            .into(),
                                    );
                                }
                                self.history(true);
                                test.checks.push(
                                    "Auto-applied highlight trim is anchored at 0:00 and fully undoable with Ctrl+Z"
                                        .into(),
                                );
                            }
                        }
                        let state = serde_json::json!({
                            "tabCount": self.tab_order.len(),
                            "tabs": self.tab_summaries(),
                            "clips": self.editor.timeline().clips().iter().map(|c| serde_json::json!({
                                "timelineStart": c.timeline_start,
                                "sourceIn": c.source_in,
                                "sourceOut": c.source_out,
                            })).collect::<Vec<_>>(),
                            "activeHighlight": self.highlight.active.as_ref().map(|h| serde_json::json!({
                                "start": h.start(),
                                "end": h.end(),
                                "count": h.items.len(),
                            })),
                            "canUndo": self.editor.can_undo(),
                            "background": self.background_launch,
                            "minimized": platform_windows::is_minimized(self.owner),
                            "foreground": platform_windows::is_foreground(self.owner),
                            "message": self.message,
                        });
                        std::fs::write(
                            test.directory.join("launch-state.json"),
                            serde_json::to_vec_pretty(&state)?,
                        )?;
                    }
                }
                test.report();
                test.phase = VerifyPhase::Done;
                self.close_approved = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return Ok(());
            }
            if test.graphics_only {
                if test.started.elapsed() > Duration::from_millis(500)
                    && test.phase != VerifyPhase::Done
                {
                    test.checks
                        .push("Desktop graphics startup and rendered frames".into());
                    test.report();
                    self.close_approved = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    test.phase = VerifyPhase::Done;
                }
                return Ok(());
            }
            if test.started.elapsed()
                > Duration::from_secs(if test.capture_hold {
                    300
                } else if test.scale_layouts {
                    240
                } else {
                    // Include ten paused/playing clip-click cases, each with
                    // a fresh exact seek and decode in both preview backends.
                    150
                })
            {
                return Err(format!(
                    "Desktop verification timed out at phase {}: {}",
                    test.phase, self.message
                )
                .into());
            }
            if let Some(error) = self.playback.as_ref().and_then(|p| p.status().error) {
                return Err(error.into());
            }
            if self.verify_clip_clicks(&mut test)? || self.verify_audio_items(&mut test, ctx)? {
                return Ok(());
            }
            if test.capture_hold && test.phase == VerifyPhase::CaptureHold {
                if test.track_display
                    && test.inspector_ready_at.elapsed() >= Duration::from_millis(250)
                {
                    let status = self
                        .playback
                        .as_ref()
                        .ok_or("Missing held preview")?
                        .status();
                    let rect = self.controls["preview"];
                    let ppp = ctx.pixels_per_point();
                    let display = status.display.as_ref();
                    std::fs::write(
                        test.directory.join("display-state.json"),
                        serde_json::to_vec_pretty(&serde_json::json!({
                            "ready": status.ready && status.generation == self.generation,
                            "display": display.map(|d| &d.name),
                            "hdrActive": display.is_some_and(|d| d.hdr_active),
                            "stateKnown": display.is_some_and(|d| d.state_known),
                            "gamma": status.gamma,
                            "software": status.software,
                            "pixelsPerPoint": ppp,
                            "bounds": self.video.bounds()?,
                            "expectedBounds": [(rect.left()*ppp).round() as i32, (rect.top()*ppp).round() as i32,
                                (rect.width()*ppp).round() as i32, (rect.height()*ppp).round() as i32],
                        }))?,
                    )?;
                    test.inspector_ready_at = Instant::now();
                }
                if test.directory.join("capture-stop").exists() {
                    test.checks
                        .push("Preview held until capture stop request".into());
                    test.report();
                    self.close_approved = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    test.phase = VerifyPhase::Done;
                }
                return Ok(());
            }
            if matches!(test.phase, VerifyPhase::Benchmark(_)) {
                return self.verify_preview_benchmark(&mut test, ctx);
            }
            if matches!(test.phase, VerifyPhase::Vfr(_)) {
                self.verify_vfr(&mut test, ctx)?;
            } else {
                match test.phase {
                    VerifyPhase::EmptyWorkspaceCheck if self.tools.is_some() => {
                        if [
                            "recording-search",
                            "add-selected",
                            "software-preview",
                            "clear-cache",
                            "scrubber",
                            "frame-forward",
                        ]
                        .iter()
                        .any(|key| self.controls.contains_key(key))
                        {
                            return Err(
                                "Empty workspace exposes controls before there is media".into()
                            );
                        }
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::EmptyWorkspaceScreenshot;
                    }
                    VerifyPhase::EmptyWorkspaceScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("empty-workspace.bmp"),
                                )?;
                                test.pointer(self.controls["file-menu"].center(), Some(true));
                                test.phase = VerifyPhase::FileMenuRelease;
                            }
                        }
                    }
                    VerifyPhase::FileMenuRelease => {
                        test.pointer(self.controls["file-menu"].center(), Some(false));
                        test.phase = VerifyPhase::FileMenuVerify;
                    }
                    VerifyPhase::FileMenuVerify => {
                        if ["file-new", "file-open", "file-save-as"]
                            .iter()
                            .any(|key| !self.controls.contains_key(key))
                        {
                            return Err("File menu lost its project actions".into());
                        }
                        test.key(egui::Key::Escape, false);
                        test.checks.push("Empty workspace reveals only relevant controls; File menu preserves project actions".into());
                        test.phase = VerifyPhase::ImportRecordings;
                    }
                    VerifyPhase::ImportRecordings => {
                        let mut paths = vec![test.source.clone()];
                        paths.extend(test.secondary.clone());
                        self.import(paths);
                        test.phase = VerifyPhase::AddImportedAndSeek;
                    }
                    VerifyPhase::AddImportedAndSeek if !self.busy => {
                        if test.capture_hold && test.capture_hdr {
                            let output = &mut self.editor.metadata_mut().output;
                            output.profile = ColorProfile::Hdr10;
                            output.codec = Codec::Hevc;
                        }
                        let id = self
                            .editor
                            .metadata()
                            .sources
                            .first()
                            .ok_or("Fixture failed to import")?
                            .id;
                        self.zoom = 500.0;
                        self.add(vec![id]);
                        self.selected = self.editor.timeline().clips().first().map(|c| c.id);
                        self.seek(0.5);
                        test.checks
                            .push("Recording import and linked append".into());
                        test.phase = VerifyPhase::InitialPlaybackReady;
                    }
                    VerifyPhase::InitialPlaybackReady
                        if self.playback.as_ref().is_some_and(|p| {
                            let status = p.status();
                            status.ready
                                && status.generation == self.generation
                                && (!status.software || status.frame.is_some())
                        }) =>
                    {
                        self.verify_fitted_timeline()?;
                        test.checks.push(
                            "Adding a recording fits the full timeline from a close zoom".into(),
                        );
                        let status = self.playback.as_ref().unwrap().status();
                        if test.fail_native {
                            if !status.software {
                                return Err(
                                    "Injected native failure did not fall back to software".into(),
                                );
                            }
                            test.checks.push("Dequeued preview request survives native failure and reaches software fallback".into());
                        }
                        if test.capture_hold && test.capture_hdr && !status.software {
                            let Some(display) = &status.display else {
                                return Ok(());
                            };
                            if !display.hdr_active {
                                return Err(
                                    "Capture test requires active HDR on the preview display"
                                        .into(),
                                );
                            }
                            if status.gamma.as_deref() != Some("pq") {
                                return Ok(());
                            }
                        }
                        test.checks
                            .push("Source load and shared preview filter".into());
                        if test.capture_hold {
                            std::fs::write(
                                test.directory.join("capture-ready.json"),
                                serde_json::to_vec_pretty(&serde_json::json!({
                                    "software": status.software,
                                    "hdrOutputRequested": test.capture_hdr,
                                    "generation": status.generation,
                                    "position": status.position,
                                    "outputGamma": status.gamma,
                                    "displayHdrActive": status.display.as_ref().map(|d| d.hdr_active),
                                    "displayStateKnown": status.display.as_ref().map(|d| d.state_known),
                                }))?,
                            )?;
                            test.phase = VerifyPhase::SoftwarePreviewEnableRelease;
                            return Ok(());
                        }
                        test.key(egui::Key::S, false);
                        test.phase = VerifyPhase::SplitVerify;
                    }
                    VerifyPhase::SplitVerify => {
                        if self.editor.timeline().clips().len() != 2 {
                            return Err(
                                "Split keyboard input did not create two linked sections".into()
                            );
                        }
                        test.checks
                            .push("Split through actual egui keyboard input".into());
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::UndoVerify;
                    }
                    VerifyPhase::UndoVerify => {
                        if self.editor.timeline().clips().len() != 1 {
                            return Err("Undo keyboard input failed".into());
                        }
                        test.key(egui::Key::Y, true);
                        test.phase = VerifyPhase::RedoVerifyAndRoundtrip;
                    }
                    VerifyPhase::RedoVerifyAndRoundtrip => {
                        if self.editor.timeline().clips().len() != 2 {
                            return Err("Redo keyboard input failed".into());
                        }
                        test.checks
                            .push("Undo and redo through actual keyboard input".into());
                        if test.startup_only {
                            test.report();
                            self.close_approved = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            test.phase = VerifyPhase::Done;
                            return Ok(());
                        }
                        let document = SavedProject::capture(&self.editor);
                        let path = test.directory.join("roundtrip.sveproject");
                        save_document(&path, &document)?;
                        let loaded = self
                            .tools
                            .as_ref()
                            .unwrap()
                            .load_project(&path, &uncancelled())?;
                        if document != loaded {
                            return Err("Saved project changed on reload".into());
                        }
                        test.checks
                            .push("Atomic save, media re-probe and exact project roundtrip".into());
                        // The split made two touching sections: crossfade them.
                        let clips = self.editor.timeline().clips().to_vec();
                        let mut metadata = self.editor.metadata().clone();
                        metadata
                            .adjustments
                            .entry(clips[1].id)
                            .or_default()
                            .crossfade_in =
                            (clips[0].duration().min(clips[1].duration()) * 0.5).min(1.0);
                        self.metadata(metadata);
                        let stored = self
                            .editor
                            .metadata()
                            .adjustments
                            .get(&clips[1].id)
                            .is_some_and(|a| a.crossfade_in > 0.0);
                        if !stored {
                            return Err(format!(
                                "The crossfade setting was not applied: {}",
                                self.message
                            )
                            .into());
                        }
                        test.crossfade_started = Some(Instant::now());
                        test.phase = VerifyPhase::CrossfadeRender;
                    }
                    VerifyPhase::CrossfadeRender => {
                        if let Some(error) = &self.transitions.last_error {
                            return Err(format!("Crossfade preview failed: {error}").into());
                        }
                        let windows = self.transitions.windows();
                        let waited = test
                            .crossfade_started
                            .map_or(Duration::ZERO, |t| t.elapsed());
                        let Some(&(start, duration, ready)) = windows.first() else {
                            if waited > Duration::from_secs(5) {
                                return Err(
                                    "A crossfade between touching sections has no window".into()
                                );
                            }
                            ctx.request_repaint();
                            return Ok(());
                        };
                        if ready {
                            test.checks.push(
                                "Crossfade preview renders in the background with the export graph"
                                    .into(),
                            );
                            self.seek(start + duration / 2.0);
                            test.phase = VerifyPhase::CrossfadePlay;
                        } else if waited > Duration::from_secs(30) {
                            return Err("Crossfade preview did not render within 30 s".into());
                        } else {
                            ctx.request_repaint();
                        }
                    }
                    VerifyPhase::CrossfadePlay
                        if self.playback.as_ref().is_some_and(|p| {
                            let status = p.status();
                            status.ready
                                && status.generation == self.generation
                                && (!status.software || status.frame.is_some())
                        }) =>
                    {
                        let status = self.playback.as_ref().unwrap().status();
                        if !status
                            .content_key
                            .as_deref()
                            .is_some_and(|key| key.starts_with("crossfade|"))
                        {
                            return Err("Preview inside a crossfade did not play its render".into());
                        }
                        if self.message == super::transport::TRANSITION_NOTICE {
                            return Err(
                                "The crossfade notice stayed after its preview was ready".into()
                            );
                        }
                        let (start, duration, _) = self.transitions.windows()[0];
                        if !(start..start + duration).contains(&self.playhead) {
                            return Err(
                                "Crossfade preview moved the playhead out of its span".into()
                            );
                        }
                        test.checks.push(
                            "Preview plays the rendered crossfade over its span of the timeline"
                                .into(),
                        );
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::CrossfadeUndoVerify;
                    }
                    VerifyPhase::CrossfadeUndoVerify => {
                        if self
                            .editor
                            .metadata()
                            .adjustments
                            .values()
                            .any(|a| a.crossfade_in > 0.0)
                        {
                            return Err("Undo did not remove the crossfade".into());
                        }
                        if !self.transitions.windows().is_empty() {
                            // The preview follows the project on its next frame.
                            ctx.request_repaint();
                            return Ok(());
                        }
                        test.checks
                            .push("Undo removes the crossfade and its preview".into());
                        self.settings = true;
                        test.phase = VerifyPhase::RapidSeek(0);
                    }
                    VerifyPhase::RapidSeek(step) => {
                        let target = [0.2, 1.7, 0.8, 2.1, 1.25][step];
                        self.seek(target);
                        test.phase = if step + 1 < 5 {
                            VerifyPhase::RapidSeek(step + 1)
                        } else {
                            VerifyPhase::RapidSeekVerify
                        };
                    }
                    VerifyPhase::RapidSeekVerify
                        if self.playback.as_ref().is_some_and(|p| {
                            let status = p.status();
                            status.ready
                                && status.generation == self.generation
                                && (status.position - 1.25).abs() < 0.06
                                && (!status.software || status.frame.is_some())
                        }) =>
                    {
                        let status = self.playback.as_ref().unwrap().status();
                        if status.software {
                            let frame = status.frame.unwrap();
                            if !frame.pixels.iter().any(|b| *b > 32) {
                                return Err("Software preview produced no visible frame".into());
                            }
                            if test.source.file_name().is_some_and(|s| s == "multiple.mkv") {
                                let center = frame.height / 2 * frame.stride + frame.width / 2 * 4;
                                if frame.pixels[center + 2] < 180 || frame.pixels[center] > 80 {
                                    return Err("Preview selected a different video stream than probing and export".into());
                                }
                                test.checks.push("Preview selects the probed video stream even when another video is the default".into());
                            }
                            if matches!(status.gamma.as_deref(), Some("pq" | "hlg")) {
                                return Err(
                                    "Software fallback retained an HDR transfer function".into()
                                );
                            }
                            test.checks.push(
                                "HDR-capable import rendered into a nonblack SDR software frame"
                                    .into(),
                            );
                        }
                        test.checks
                            .push("Latest rapid seek wins and settles within one frame".into());
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::PlaybackClockVerify;
                    }
                    VerifyPhase::PlaybackClockVerify if self.playhead > 1.4 => {
                        let source = &self.editor.metadata().sources[0];
                        if let Some(audio) = source.audio.first() {
                            let status = self.playback.as_ref().unwrap().status();
                            if test.audio_recovery {
                                if status.audio_recovery_attempts == 0
                                    || status.audio_output.is_none()
                                {
                                    return Ok(());
                                }
                                test.checks.push("An unavailable player audio endpoint recovers automatically without editing the project or resetting the video clock".into());
                            }
                            if status.audio_output.as_deref().is_none_or(|ao| ao == "null")
                                || status.audio_stream != Some(audio.index)
                            {
                                return Err(format!("Preview audio did not reach the system output on the probed track: output={:?}, stream={:?}, expected={}", status.audio_output, status.audio_stream, audio.index).into());
                            }
                            test.checks.push("Playing preview opens a real system audio output on the probed track, rather than silently disabling sound".into());
                        }
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::PlaybackPausedAndDragPress;
                    }
                    VerifyPhase::PlaybackPausedAndDragPress if !self.playing => {
                        test.checks.push(
                            "Playback uses the media clock and pauses through keyboard input"
                                .into(),
                        );
                        test.expected = Some(self.editor.timeline().clips().to_vec());
                        let anchor = self
                            .controls
                            .get("first-clip")
                            .ok_or("Missing timeline interaction rectangle")?
                            .center();
                        test.anchor = Some(anchor);
                        test.pointer(anchor, Some(true));
                        test.phase = VerifyPhase::ClipDragMove;
                    }
                    VerifyPhase::ClipDragMove => {
                        test.pointer(test.anchor.unwrap() + Vec2::new(3.4 * self.zoom, 0.0), None);
                        test.phase = VerifyPhase::ClipDragRelease;
                    }
                    VerifyPhase::ClipDragRelease => {
                        test.pointer(
                            test.anchor.unwrap() + Vec2::new(3.4 * self.zoom, 0.0),
                            Some(false),
                        );
                        test.phase = VerifyPhase::ClipDragVerify;
                    }
                    VerifyPhase::ClipDragVerify => {
                        let clip = self
                            .editor
                            .timeline()
                            .clips()
                            .iter()
                            .find(|c| c.id == ClipId(1))
                            .unwrap();
                        if clip.timeline_start < 3.0 {
                            return Err(
                                "Pointer drag did not move the linked section into free space"
                                    .into(),
                            );
                        }
                        if (self.playhead - clip.timeline_start).abs() > 0.000001 {
                            return Err("Dragging a newly selected section did not preview its first retained frame".into());
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::ClipDragUndoVerify;
                    }
                    VerifyPhase::ClipDragUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Pointer move did not undo in one step".into());
                        }
                        test.checks
                            .push("Linked pointer drag commits one undoable move".into());
                        test.pointer(test.anchor.unwrap(), Some(true));
                        test.phase = VerifyPhase::ClipDragCancelMove;
                    }
                    VerifyPhase::ClipDragCancelMove => {
                        test.pointer(test.anchor.unwrap() + Vec2::new(3.4 * self.zoom, 0.0), None);
                        test.phase = VerifyPhase::ClipDragCancelEscape;
                    }
                    VerifyPhase::ClipDragCancelEscape => {
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::ClipDragCancelRelease;
                    }
                    VerifyPhase::ClipDragCancelRelease => {
                        test.pointer(
                            test.anchor.unwrap() + Vec2::new(3.4 * self.zoom, 0.0),
                            Some(false),
                        );
                        test.phase = VerifyPhase::ClipDragCancelVerify;
                    }
                    VerifyPhase::ClipDragCancelVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                            || self.preview_timeline.is_some()
                        {
                            return Err("Escape failed to cancel the pointer gesture".into());
                        }
                        test.checks
                            .push("Escape restores the complete pre-drag timeline".into());
                        if self.editor.metadata().sources.len() > 1 {
                            self.add(vec![self.editor.metadata().sources[1].id]);
                            test.scrub_target = 3.6031;
                        }
                        self.seek(0.0);
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::RulerHoldPress;
                    }
                    VerifyPhase::RulerHoldPress
                        if self.playing
                            && self.playback.as_ref().is_some_and(|p| {
                                let status = p.status();
                                status.ready
                                    && status.generation == self.generation
                                    && !status.paused
                            }) =>
                    {
                        let ruler = *self
                            .controls
                            .get("ruler")
                            .ok_or("Missing ruler input surface")?;
                        test.anchor = Some(Pos2::new(ruler.left(), ruler.center().y));
                        test.pointer(
                            test.anchor.unwrap() + Vec2::new(self.zoom * 0.3031, 0.0),
                            Some(true),
                        );
                        test.phase = VerifyPhase::RulerHoldDrag;
                    }
                    VerifyPhase::RulerHoldDrag => {
                        test.pointer(
                            test.anchor.unwrap()
                                + Vec2::new(self.zoom * test.scrub_target as f32, 0.0),
                            None,
                        );
                        test.phase = VerifyPhase::RulerHoldTick(0);
                    }
                    VerifyPhase::RulerHoldTick(tick) => {
                        if self.scrub.is_none()
                            || self.playing
                            || (self.playhead - test.scrub_target).abs() > 0.00001
                        {
                            return Err(format!(
                                "Held ruler lost pointer ownership: {} versus {} (pointer {:?}, down {}, owner {:?}, ruler {:?}, zoom {})",
                                self.playhead, test.scrub_target,
                                ctx.input(|i| i.pointer.latest_pos()),
                                ctx.input(|i| i.pointer.primary_down()),
                                self.scrub.as_ref().map(|s| s.owner),
                                self.controls.get("ruler"), self.zoom
                            )
                            .into());
                        }
                        let status = self.playback.as_ref().unwrap().status();
                        if status.ready && status.generation == self.generation && status.paused {
                            test.phase = if tick < 2 {
                                VerifyPhase::RulerHoldTick(tick + 1)
                            } else {
                                VerifyPhase::RulerHoldRelease
                            };
                        }
                    }
                    VerifyPhase::RulerHoldRelease => {
                        test.checks.push(
                            "Held ruler remains continuous across recording loads and native ticks"
                                .into(),
                        );
                        test.pointer(
                            test.anchor.unwrap()
                                + Vec2::new(self.zoom * test.scrub_target as f32, 0.0),
                            Some(false),
                        );
                        test.phase = VerifyPhase::RulerHoldResumeVerify;
                    }
                    VerifyPhase::RulerHoldResumeVerify
                        if self.settling.is_none()
                            && self.playing
                            && self.playback.as_ref().is_some_and(|p| !p.status().paused) =>
                    {
                        test.checks.push(
                            "Final seek settles before restoring the prior playing state".into(),
                        );
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::RulerOutsidePress;
                    }
                    VerifyPhase::RulerOutsidePress if !self.playing => {
                        // Capture the ruler inside its fitted viewport before
                        // dragging beyond the end, where a new press cannot hit it.
                        // Status messages can move the ruler, so read it again.
                        let ruler = *self
                            .controls
                            .get("ruler")
                            .ok_or("Missing ruler input surface")?;
                        test.anchor = Some(Pos2::new(ruler.left(), ruler.center().y));
                        test.pointer(
                            test.anchor.unwrap()
                                + Vec2::new(
                                    (self.preview_duration() as f32 - 0.1) * self.zoom,
                                    0.0,
                                ),
                            Some(true),
                        );
                        test.phase = VerifyPhase::RulerOutsideDrag;
                    }
                    VerifyPhase::RulerOutsideDrag => {
                        test.pointer(
                            test.anchor.unwrap()
                                + Vec2::new(
                                    (self.preview_duration() as f32 + 1.0) * self.zoom,
                                    0.0,
                                ),
                            None,
                        );
                        test.phase = VerifyPhase::RulerOutsideVerify;
                    }
                    VerifyPhase::RulerOutsideVerify => {
                        if (self.playhead - self.preview_duration()).abs() > 1e-6 {
                            return Err(format!(
                                "Held outside ruler did not clamp to the sequence end ({:.6} of {:.6})",
                                self.playhead,
                                self.preview_duration()
                            )
                            .into());
                        }
                        test.pointer(
                            test.anchor.unwrap()
                                + Vec2::new(
                                    (self.preview_duration() as f32 + 1.0) * self.zoom,
                                    0.0,
                                ),
                            Some(false),
                        );
                        test.phase = VerifyPhase::RulerOutsideSettle;
                    }
                    VerifyPhase::RulerOutsideSettle
                        if self.settling.is_none()
                            && self.playback.as_ref().is_some_and(|p| {
                                p.status().ready && p.status().generation == self.generation
                            }) =>
                    {
                        let last = self.editor.timeline().clips().last().unwrap();
                        let source = self
                            .editor
                            .metadata()
                            .sources
                            .iter()
                            .find(|s| s.id == last.source)
                            .unwrap();
                        let expected = last.source_out - source.rate.frame_seconds();
                        let position = self.playback.as_ref().unwrap().status().position;
                        if (position - expected).abs() > source.rate.frame_seconds().max(0.05)
                            || self.playing
                        {
                            return Err(
                                "Endpoint scrub did not retain the final frame paused".into()
                            );
                        }
                        test.checks.push(
                            "Endpoint scrub displays the last retained frame and stays paused"
                                .into(),
                        );
                        let rect = self.controls["preview"];
                        let viewport = self.controls["preview-viewport"];
                        let output = self.preview_output();
                        if (rect.aspect_ratio() - output.width as f32 / output.height as f32).abs()
                            > 0.001
                            || !viewport.expand(0.1).contains_rect(rect)
                        {
                            return Err("Preview aspect or viewport containment failed".into());
                        }
                        test.checks
                            .push("Preview remains fitted with its output aspect ratio".into());
                        self.seek(0.25);
                        test.expected = Some(self.editor.timeline().clips().to_vec());
                        test.focus_steps = 0;
                        test.phase = VerifyPhase::ClipHoverProbe;
                    }
                    VerifyPhase::ClipHoverProbe => {
                        let rect = self.controls["first-clip"];
                        let position = match test.focus_steps {
                            0 => Pos2::new(rect.left() + 2.0, rect.top() + 24.0),
                            1 => Pos2::new(rect.right() - 2.0, rect.top() + 24.0),
                            2 => Pos2::new(rect.left() + 2.0, rect.bottom() - 18.0),
                            3 => Pos2::new(rect.right() - 2.0, rect.bottom() - 18.0),
                            _ => Pos2::new(rect.center().x, rect.top() + 24.0),
                        };
                        test.pointer(position, None);
                        test.phase = VerifyPhase::ClipHoverVerify;
                    }
                    VerifyPhase::ClipHoverVerify => {
                        let expected = if test.focus_steps < 4 {
                            egui::CursorIcon::ResizeHorizontal
                        } else {
                            egui::CursorIcon::Default
                        };
                        if ctx.output(|o| o.cursor_icon) != expected {
                            return Err(format!(
                                "Wrong clip hover cursor at target {}: {:?}, expected {:?}",
                                test.focus_steps,
                                ctx.output(|o| o.cursor_icon),
                                expected
                            )
                            .into());
                        }
                        test.focus_steps += 1;
                        if test.focus_steps < 5 {
                            test.phase = VerifyPhase::ClipHoverProbe;
                        } else {
                            test.checks.push("Video/audio trim edges use horizontal resize and clip bodies use the normal arrow".into());
                            test.phase = VerifyPhase::TrimDragStart;
                        }
                    }
                    VerifyPhase::TrimDragStart => {
                        let rect = self.controls["first-clip"];
                        test.anchor = Some(Pos2::new(rect.left() + 2.0, rect.center().y));
                        test.pointer(test.anchor.unwrap(), Some(true));
                        test.phase = VerifyPhase::TrimDragMove;
                    }
                    VerifyPhase::TrimDragMove => {
                        test.pointer(test.anchor.unwrap() + Vec2::new(self.zoom * 0.1, 0.0), None);
                        test.phase = VerifyPhase::TrimDragCursorAndRelease;
                    }
                    VerifyPhase::TrimDragCursorAndRelease => {
                        if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::ResizeHorizontal {
                            return Err(
                                "Trim cursor did not stay horizontal after leaving the edge".into(),
                            );
                        }
                        let clips = self.timeline().clips();
                        let original = test.expected.as_ref().unwrap();
                        if self.drag.as_ref().is_none_or(|d| d.mode != 1)
                            || clips[0].timeline_start <= original[0].timeline_start
                            || (clips[0].timeline_end() - original[0].timeline_end()).abs() > 1e-6
                            || clips[1].timeline_start != original[1].timeline_start
                            || (self.playhead - 0.25).abs() > 1e-6
                        {
                            return Err("Left trim preview did not anchor the right edge, followers and retained frame".into());
                        }
                        test.pointer(
                            test.anchor.unwrap() + Vec2::new(self.zoom * 0.1, 0.0),
                            Some(false),
                        );
                        test.phase = VerifyPhase::TrimDragVerify;
                    }
                    VerifyPhase::TrimDragVerify => {
                        let clips = self.editor.timeline().clips();
                        let original = test.expected.as_ref().unwrap();
                        let delta = clips[0].source_in - original[0].source_in;
                        if self.preview_timeline.is_some()
                            || clips[0].timeline_start != original[0].timeline_start
                            || (clips[1].timeline_start - original[1].timeline_start + delta).abs()
                                > 1e-6
                            || (self.playhead - 0.25 + delta).abs() > 1e-6
                        {
                            return Err(
                            "Trim commit did not ripple once and retain the preview source frame"
                                .into(),
                        );
                        }
                        test.checks.push("Trim pointer preview anchors the right edge and commit ripples with the retained frame".into());
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::TrimDragUndoVerify;
                    }
                    VerifyPhase::TrimDragUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Trim was not one undoable edit".into());
                        }
                        self.seek(0.25);
                        test.pointer(test.anchor.unwrap(), Some(true));
                        test.phase = VerifyPhase::TrimCancelMove;
                    }
                    VerifyPhase::TrimCancelMove => {
                        test.pointer(test.anchor.unwrap() + Vec2::new(self.zoom * 0.3, 0.0), None);
                        test.phase = VerifyPhase::TrimCancelClampAndEscape;
                    }
                    VerifyPhase::TrimCancelClampAndEscape => {
                        if self.playhead < 0.3 {
                            return Err("Trimming past the preview frame failed to clamp it".into());
                        }
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::TrimCancelRelease;
                    }
                    VerifyPhase::TrimCancelRelease => {
                        test.pointer(
                            test.anchor.unwrap() + Vec2::new(self.zoom * 0.3, 0.0),
                            Some(false),
                        );
                        test.phase = VerifyPhase::TrimCancelVerify;
                    }
                    VerifyPhase::TrimCancelVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                            || self.preview_timeline.is_some()
                            || (self.playhead - 0.25).abs() > 1e-6
                        {
                            return Err(
                                "Escape failed to restore trim bounds and original preview frame"
                                    .into(),
                            );
                        }
                        test.checks.push(
                            "Trim is one undo step; Escape restores both bounds and preview frame"
                                .into(),
                        );
                        self.editor.metadata_mut().output.rate =
                            editor_core::FrameRate::new(120, 1)?;
                        self.seek(0.2);
                        test.phase = VerifyPhase::FrameStepForwardPress;
                    }
                    VerifyPhase::FrameStepForwardPress
                        if self.playback.as_ref().is_some_and(|p| {
                            p.status().ready && p.status().generation == self.generation
                        }) =>
                    {
                        test.key(egui::Key::ArrowRight, false);
                        test.phase = VerifyPhase::FrameStepForwardVerify;
                    }
                    VerifyPhase::FrameStepForwardVerify if self.stepping.is_none() => {
                        let frame = self.editor.metadata().sources[0].rate.frame_seconds();
                        if (self.playhead - 0.2 - frame).abs() > 0.002 || self.playing {
                            return Err(format!("Forward frame key used the output rate instead of source timestamps: {}",self.playhead).into());
                        }
                        test.key(egui::Key::ArrowLeft, false);
                        test.phase = VerifyPhase::FrameStepBackwardVerify;
                    }
                    VerifyPhase::FrameStepBackwardVerify if self.stepping.is_none() => {
                        if (self.playhead - 0.2).abs() > 0.002 || self.playing {
                            return Err("Backward frame key did not return to the previous decoded frame paused".into());
                        }
                        test.checks.push("Frame keys use decoded source timestamps independently of the export frame rate".into());
                        test.expected = Some(self.editor.timeline().clips().to_vec());
                        test.pointer(self.controls["recording-search"].center(), Some(true));
                        test.phase = VerifyPhase::SearchFocusRelease;
                    }
                    VerifyPhase::SearchFocusRelease => {
                        test.pointer(self.controls["recording-search"].center(), Some(false));
                        test.phase = VerifyPhase::SearchTypeUnmatched;
                    }
                    VerifyPhase::SearchTypeUnmatched => {
                        test.input
                            .push(egui::Event::Text("qw no matching recordings".into()));
                        test.key(egui::Key::Q, false);
                        test.key(egui::Key::W, false);
                        test.phase = VerifyPhase::SearchUnmatchedVerify;
                    }
                    VerifyPhase::SearchUnmatchedVerify => {
                        if self.search != "qw no matching recordings"
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err("Search text input triggered timeline shortcuts".into());
                        }
                        test.pointer(self.controls["add-selected"].center(), Some(true));
                        test.phase = VerifyPhase::AddSelectedHiddenRelease;
                    }
                    VerifyPhase::AddSelectedHiddenRelease => {
                        test.pointer(self.controls["add-selected"].center(), Some(false));
                        test.phase = VerifyPhase::AddSelectedHiddenVerify;
                    }
                    VerifyPhase::AddSelectedHiddenVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Search-hidden selection was added to the timeline".into());
                        }
                        self.zoom = 500.0;
                        test.pointer(self.timeline_drop.unwrap().0.center(), None);
                        test.phase = VerifyPhase::ScrollTimelineWheel;
                    }
                    VerifyPhase::ScrollTimelineWheel => {
                        test.input.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: Vec2::new(-400.0, 0.0),
                            modifiers: egui::Modifiers::default(),
                        });
                        test.phase = VerifyPhase::ScrollTimelineCommit;
                    }
                    VerifyPhase::ScrollTimelineCommit => {
                        // ScrollArea commits wheel offset after painting; inspect
                        // the next rendered viewport rather than the old frame.
                        test.phase = VerifyPhase::ScrollTimelineVerify;
                    }
                    VerifyPhase::ScrollTimelineVerify => {
                        let (canvas, origin, _) = self.timeline_drop.unwrap();
                        if origin >= canvas.left() + 64.0 {
                            return Err("Auto-fit test did not pan the zoomed timeline".into());
                        }
                        test.pointer(self.controls["add-all"].center(), Some(true));
                        test.phase = VerifyPhase::AddAllRelease;
                    }
                    VerifyPhase::AddAllRelease => {
                        test.pointer(self.controls["add-all"].center(), Some(false));
                        test.phase = VerifyPhase::AddAllFitVerify;
                    }
                    VerifyPhase::AddAllFitVerify if !self.fit_timeline => {
                        self.verify_fitted_timeline()?;
                        test.checks
                            .push("Add all fits the expanded timeline".into());
                        let original = test.expected.as_ref().unwrap();
                        let added = &self.editor.timeline().clips()[original.len()..];
                        let expected: Vec<_> = self
                            .editor
                            .metadata()
                            .sources
                            .iter()
                            .map(|s| s.id)
                            .collect();
                        if added.iter().map(|c| c.source).collect::<Vec<_>>() != expected {
                            return Err(
                                "Add all omitted or reordered search-hidden recordings".into()
                            );
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::AddAllUndoVerify;
                    }
                    VerifyPhase::AddAllUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Filtered Add all was not one undo step".into());
                        }
                        self.zoom = 500.0;
                        test.pointer(self.controls["timeline-fit"].center(), Some(true));
                        test.phase = VerifyPhase::TimelineFitRelease;
                    }
                    VerifyPhase::TimelineFitRelease => {
                        test.pointer(self.controls["timeline-fit"].center(), Some(false));
                        test.phase = VerifyPhase::TimelineFitVerify;
                    }
                    VerifyPhase::TimelineFitVerify => {
                        self.verify_fitted_timeline()?;
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Fit changed timeline contents".into());
                        }
                        test.checks.push(
                            "Manual Fit uses the timeline viewport without creating an edit".into(),
                        );
                        test.pointer(self.controls["recording-search"].center(), Some(true));
                        test.phase = VerifyPhase::SearchEscapeFocusRelease;
                    }
                    VerifyPhase::SearchEscapeFocusRelease => {
                        test.pointer(self.controls["recording-search"].center(), Some(false));
                        test.phase = VerifyPhase::SearchEscapePress;
                    }
                    VerifyPhase::SearchEscapePress => {
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::SearchEscapeVerify;
                    }
                    VerifyPhase::SearchEscapeVerify => {
                        if !self.search.is_empty()
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err(
                                "Escape did not clear search without editing the timeline".into()
                            );
                        }
                        test.checks.push("Search owns text shortcuts; hidden selections stay disabled; Add all includes the full library as one undo step".into());
                        self.seek(0.2);
                        test.key(egui::Key::W, false);
                        test.phase = VerifyPhase::QuickTrimVerify;
                    }
                    VerifyPhase::QuickTrimVerify if self.stepping.is_none() => {
                        let frame = self.editor.metadata().sources[0].rate.frame_seconds();
                        let clip = &self.editor.timeline().clips()[0];
                        if (clip.source_out - 0.2 - frame).abs() > 0.002
                            || (self.playhead - 0.2).abs() > 0.002
                        {
                            return Err(format!("Trim after a pending seek used out={} preview={} instead of out={} preview=0.2",clip.source_out,self.playhead,0.2+frame).into());
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::QuickTrimUndoVerify;
                    }
                    VerifyPhase::QuickTrimUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Quick trim was not one undoable edit".into());
                        }
                        self.seek(0.2);
                        test.key(egui::Key::B, true);
                        test.phase = VerifyPhase::CtrlBSplitVerify;
                    }
                    VerifyPhase::CtrlBSplitVerify => {
                        if self.editor.timeline().clips().len()
                            != test.expected.as_ref().unwrap().len() + 1
                        {
                            return Err("Legacy Ctrl+B split shortcut failed".into());
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::CtrlBSplitUndoVerify;
                    }
                    VerifyPhase::CtrlBSplitUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Ctrl+B split was not one undo step".into());
                        }
                        test.key(egui::Key::F, true);
                        test.phase = VerifyPhase::CtrlFSearchType;
                    }
                    VerifyPhase::CtrlFSearchType => {
                        test.input.push(egui::Event::Text("focused".into()));
                        test.phase = VerifyPhase::CtrlFSearchVerify;
                    }
                    VerifyPhase::CtrlFSearchVerify => {
                        if self.search != "focused" {
                            return Err("Ctrl+F did not focus recording search".into());
                        }
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::CtrlFSearchEscapeVerify;
                    }
                    VerifyPhase::CtrlFSearchEscapeVerify => {
                        if !self.search.is_empty() {
                            return Err("Escape failed after Ctrl+F".into());
                        }
                        test.checks.push("Legacy Ctrl+B/Ctrl+F shortcuts and frame-inclusive quick trim remain undoable".into());
                        self.settings = false;
                        test.audio_click_project = Some(SavedProject::capture(&self.editor));
                        test.pointer(self.controls["export-settings"].center(), Some(true));
                        test.phase = VerifyPhase::ExportSettingsRelease;
                    }
                    VerifyPhase::ExportSettingsRelease => {
                        test.pointer(self.controls["export-settings"].center(), Some(false));
                        test.inspector_ready_at = Instant::now();
                        test.phase = VerifyPhase::ExportSettingsVerify;
                    }
                    VerifyPhase::ExportSettingsVerify
                        if test.inspector_ready_at.elapsed() >= Duration::from_millis(250) =>
                    {
                        if !self.settings
                            || SavedProject::capture(&self.editor)
                                != *test.audio_click_project.as_ref().unwrap()
                        {
                            return Err(
                                "Sidebar export settings did not open without editing the project"
                                    .into(),
                            );
                        }
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::ExportSettingsScreenshot;
                    }
                    VerifyPhase::ExportSettingsScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("export-sidebar.bmp"),
                                )?;
                                test.checks.push("Export settings open from the persistent sidebar without editing the project".into());
                                self.settings = false;
                                test.audio_click_project = None;
                                test.was_software = self.software_preview;
                                test.pointer(self.controls["more-options"].center(), Some(true));
                                test.phase = VerifyPhase::MoreOptionsRelease;
                            }
                        }
                    }
                    VerifyPhase::MoreOptionsRelease => {
                        test.pointer(self.controls["more-options"].center(), Some(false));
                        test.inspector_ready_at = Instant::now();
                        test.phase = VerifyPhase::MoreOptionsOverlayVerify;
                    }
                    VerifyPhase::MoreOptionsOverlayVerify
                        if test.inspector_ready_at.elapsed() >= Duration::from_millis(250)
                            && self.playback.as_ref().is_some_and(|p| {
                                let s = p.status();
                                s.ready && s.generation == self.generation
                            }) =>
                    {
                        if ["software-preview", "clear-cache"]
                            .iter()
                            .any(|key| !self.controls.contains_key(key))
                        {
                            return Err("More options lost maintenance controls".into());
                        }
                        // Every row shares one left edge; labels use one inset inside it.
                        let rows = ["software-preview", "clear-cache", "check-updates", "github"];
                        let Some(edges) = rows
                            .iter()
                            .map(|key| self.controls.get(key).map(|r| r.left()))
                            .collect::<Option<Vec<_>>>()
                        else {
                            return Err("More options is missing the updates or GitHub row".into());
                        };
                        if edges.iter().any(|x| (x - edges[0]).abs() > 0.5) {
                            return Err(
                                format!("More options rows are misaligned: {edges:?}").into()
                            );
                        }
                        self.verify_video_overlays(ctx)?;
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::MoreOptionsScreenshot;
                    }
                    VerifyPhase::MoreOptionsScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("more-options.bmp"),
                                )?;
                                if self.playback.as_ref().unwrap().status().software {
                                    let rect = self.controls["preview"];
                                    let scale = ctx.pixels_per_point();
                                    let colored = (1..8)
                                        .flat_map(|x| (1..5).map(move |y| (x, y)))
                                        .filter(|&(x, y)| {
                                            let p = rect.min
                                                + rect.size()
                                                    * Vec2::new(x as f32 / 8.0, y as f32 / 5.0);
                                            let pixel = image
                                                [((p.x * scale) as usize, (p.y * scale) as usize)];
                                            pixel.r().max(pixel.g()).max(pixel.b()) > 40
                                        })
                                        .count();
                                    if colored < 5 {
                                        return Err(
                                            "Opening More options blacked out the software preview"
                                                .into(),
                                        );
                                    }
                                }
                                test.checks.push("More options retains software preview, cache maintenance, updates and GitHub on one aligned edge without blanking preview".into());
                                test.phase = VerifyPhase::SoftwarePreviewEnablePress;
                            }
                        }
                    }
                    VerifyPhase::SoftwarePreviewEnableRelease => {
                        test.pointer(self.controls["software-preview"].center(), Some(false));
                        test.phase = VerifyPhase::SoftwarePreviewEnableVerify;
                    }
                    VerifyPhase::SoftwarePreviewEnableVerify
                        if self.playback.as_ref().is_some_and(|p| {
                            p.status().ready && p.status().generation == self.generation
                        }) =>
                    {
                        if self.software_preview == test.was_software
                            || self.software_preview
                                && !self.playback.as_ref().unwrap().status().software
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err(
                                "Preview mode change lost its setting or edited the timeline"
                                    .into(),
                            );
                        }
                        if self.controls.contains_key("software-preview")
                            || self.controls.contains_key("clear-cache")
                        {
                            return Err(
                                "More options menu stayed open after toggling software preview"
                                    .into(),
                            );
                        }
                        test.pointer(self.controls["more-options"].center(), Some(true));
                        test.phase = VerifyPhase::MoreOptionsReopenRelease;
                    }
                    VerifyPhase::SoftwarePreviewEnablePress => {
                        test.pointer(self.controls["software-preview"].center(), Some(true));
                        test.phase = VerifyPhase::SoftwarePreviewEnableRelease;
                    }
                    VerifyPhase::MoreOptionsReopenRelease => {
                        test.pointer(self.controls["more-options"].center(), Some(false));
                        test.phase = VerifyPhase::SoftwarePreviewDisablePress;
                    }
                    VerifyPhase::SoftwarePreviewDisablePress
                        if self.controls.contains_key("software-preview") =>
                    {
                        test.pointer(self.controls["software-preview"].center(), Some(true));
                        test.phase = VerifyPhase::SoftwarePreviewDisableRelease;
                    }
                    VerifyPhase::SoftwarePreviewDisableRelease => {
                        test.pointer(self.controls["software-preview"].center(), Some(false));
                        test.phase = VerifyPhase::SoftwarePreviewDisableVerify;
                    }
                    VerifyPhase::SoftwarePreviewDisableVerify
                        if self.playback.as_ref().is_some_and(|p| {
                            p.status().ready && p.status().generation == self.generation
                        }) =>
                    {
                        if self.software_preview != test.was_software
                            || self.software_preview
                                && !self.playback.as_ref().unwrap().status().software
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err(
                                "Preview mode restoration changed the project or failed to reload"
                                    .into(),
                            );
                        }
                        test.checks.push("Preview modes switch and restore through real input without changing the project".into());
                        test.phase = VerifyPhase::OpenWithMenuPress;
                    }
                    VerifyPhase::OpenWithMenuPress => {
                        test.pointer(self.controls["more-options"].center(), Some(true));
                        test.phase = VerifyPhase::OpenWithMenuRelease;
                    }
                    VerifyPhase::OpenWithMenuRelease => {
                        test.pointer(self.controls["more-options"].center(), Some(false));
                        test.phase = VerifyPhase::OpenWithItemPress;
                    }
                    VerifyPhase::OpenWithItemPress if self.controls.contains_key("open-with") => {
                        test.pointer(self.controls["open-with"].center(), Some(true));
                        test.phase = VerifyPhase::OpenWithItemRelease;
                    }
                    VerifyPhase::OpenWithItemRelease => {
                        test.pointer(self.controls["open-with"].center(), Some(false));
                        test.phase = VerifyPhase::OpenWithVerify;
                    }
                    // The menu closes on the frame after the click.
                    VerifyPhase::OpenWithVerify if !self.controls.contains_key("open-with") => {
                        use platform_windows::OpenWithState;
                        let state = self.open_with.state(&std::env::current_exe()?);
                        if !test.open_with_added {
                            if state != OpenWithState::ThisCopy {
                                return Err(format!(
                                    "Add to \"Open with\" did not register this copy: {state:?} {}",
                                    self.message
                                )
                                .into());
                            }
                            test.open_with_added = true;
                            test.phase = VerifyPhase::OpenWithMenuPress;
                        } else {
                            if state != OpenWithState::Off {
                                return Err(format!(
                                    "Remove from \"Open with\" left a registration: {state:?} {}",
                                    self.message
                                )
                                .into());
                            }
                            // Delete the private registry tree now rather than at exit.
                            drop(std::mem::replace(
                                &mut self.open_with,
                                platform_windows::OpenWithRegistry::sandbox(&format!(
                                    "verify-{}-unused",
                                    std::process::id()
                                )),
                            ));
                            test.checks.push("More options adds this copy to Open with and removes it again, in a private registry tree".into());
                            test.phase = VerifyPhase::UpdateNoticeShow;
                        }
                    }
                    // Offline: inject a newer release instead of asking GitHub.
                    VerifyPhase::UpdateNoticeShow => {
                        self.updates.enabled = true;
                        self.updates.skipped = None;
                        self.updates.latest = Some(crate::updates::Release {
                            version: "99.0.0".into(),
                            url: "https://github.com/Gimbuhh/Simple-Video-Editor/releases/tag/v99.0.0".into(),
                        });
                        test.phase = VerifyPhase::UpdateNoticePress;
                    }
                    VerifyPhase::UpdateNoticePress
                        if self.controls.contains_key("update-notice") =>
                    {
                        test.pointer(self.controls["update-notice"].center(), Some(true));
                        test.phase = VerifyPhase::UpdateNoticeRelease;
                    }
                    VerifyPhase::UpdateNoticeRelease => {
                        test.pointer(self.controls["update-notice"].center(), Some(false));
                        test.phase = VerifyPhase::UpdateSkipPress;
                    }
                    // A menu's first frame is a hidden sizing pass; press once it stays put.
                    VerifyPhase::UpdateSkipPress if self.controls.contains_key("update-skip") => {
                        let rect = self.controls["update-skip"];
                        if test.update_skip_rect == Some(rect) {
                            test.pointer(rect.center(), Some(true));
                            test.phase = VerifyPhase::UpdateSkipRelease;
                        } else {
                            test.update_skip_rect = Some(rect);
                        }
                    }
                    VerifyPhase::UpdateSkipRelease => {
                        test.pointer(self.controls["update-skip"].center(), Some(false));
                        test.phase = VerifyPhase::UpdateSkipVerify;
                    }
                    VerifyPhase::UpdateSkipVerify
                        if !self.controls.contains_key("update-notice") =>
                    {
                        let saved = self
                            .update_path
                            .as_deref()
                            .map(crate::updates::UpdateState::load)
                            .ok_or("Update state has no test file")?;
                        if self.updates.skipped.as_deref() != Some("99.0.0")
                            || saved != self.updates
                        {
                            return Err(format!(
                                "Skip this version was not applied and saved: {:?} vs {saved:?}",
                                self.updates
                            )
                            .into());
                        }
                        test.checks.push("An available update shows a header notice that skips the version through real input and saves it".into());
                        test.phase = VerifyPhase::TimelineTabFocus;
                    }
                    VerifyPhase::TimelineTabFocus => {
                        if self.timeline_focus.is_some() {
                            test.key(egui::Key::Enter, false);
                            test.phase = VerifyPhase::TimelineEnterSelect;
                        } else {
                            test.focus_steps += 1;
                            if test.focus_steps > 80 {
                                return Err(format!(
                                    "Tab navigation could not reach a timeline section (window focused: {}, widget: {:?}, busy: {})",
                                    ctx.input(|i| i.focused), ctx.memory(|m| m.focused()), self.busy
                                ).into());
                            }
                            test.key(egui::Key::Tab, false);
                        }
                    }
                    VerifyPhase::TimelineEnterSelect => {
                        let (_, focused) = self
                            .timeline_focus
                            .ok_or("Timeline focus was lost on Enter")?;
                        if self.library_preview || self.selected != Some(focused) {
                            return Err(
                                "Enter did not select the keyboard-focused timeline section".into(),
                            );
                        }
                        let clip = self
                            .selected_clip()
                            .ok_or("Keyboard selection has no section")?;
                        self.seek(clip.timeline_start + clip.duration() * 0.5);
                        test.key(egui::Key::F10, false);
                        for event in &mut test.input {
                            if let egui::Event::Key { modifiers, .. } = event {
                                modifiers.shift = true;
                            }
                        }
                        test.inspector_ready_at = Instant::now();
                        test.phase = VerifyPhase::SectionMenuOverlayWait;
                    }
                    VerifyPhase::SectionMenuOverlayWait
                        if test.inspector_ready_at.elapsed() >= Duration::from_millis(250)
                            && self.playback.as_ref().is_some_and(|p| {
                                let s = p.status();
                                s.ready && s.generation == self.generation
                            }) =>
                    {
                        if !egui::Popup::is_any_open(ctx) {
                            return Err("Shift+F10 did not open the focused section menu".into());
                        }
                        let anchor = self.controls["preview"].center();
                        if let Some((_, position)) = &mut self.keyboard_menu {
                            *position = anchor;
                        }
                        test.inspector_ready_at = Instant::now();
                        test.phase = VerifyPhase::SectionMenuOverlayVerify;
                    }
                    VerifyPhase::SectionMenuOverlayVerify
                        if test.inspector_ready_at.elapsed() >= Duration::from_millis(250) =>
                    {
                        let (menu, _) =
                            self.keyboard_menu.ok_or("Missing overlapping clip menu")?;
                        let preview = self.controls["preview"];
                        if ctx
                            .memory(|m| m.area_rect(menu))
                            .is_none_or(|r| !r.intersect(preview).is_positive())
                        {
                            return Err(
                                "Clip menu did not overlap video for the clipping regression"
                                    .into(),
                            );
                        }
                        if !self.playback.as_ref().unwrap().status().software {
                            let overlap = ctx
                                .memory(|m| m.area_rect(menu))
                                .unwrap()
                                .intersect(preview)
                                .shrink(2.0);
                            let point = (overlap.center() - preview.min) * ctx.pixels_per_point();
                            if self.video.visible_at(point.x as i32, point.y as i32)? {
                                return Err(
                                    "Native video paints through the actual clip popup".into()
                                );
                            }
                        }
                        test.anchor = ctx
                            .memory(|m| m.area_rect(menu))
                            .map(|r| r.intersect(preview).center());
                        self.verify_video_overlays(ctx)?;
                        test.checks.push("An overlapping clip menu clips only its own native-video pixels while surrounding preview stays visible".into());
                        test.key(egui::Key::S, false);
                        test.phase = VerifyPhase::SectionMenuOpenVerify;
                    }
                    VerifyPhase::SectionMenuOpenVerify => {
                        if !egui::Popup::is_any_open(ctx)
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err(
                                "Section menu lost its anchor or leaked a timeline shortcut".into(),
                            );
                        }
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::SectionMenuCloseVerify;
                    }
                    VerifyPhase::SectionMenuCloseVerify => {
                        if egui::Popup::is_any_open(ctx) {
                            return Err("Escape did not close the section menu".into());
                        }
                        test.phase = VerifyPhase::KeyboardStepReady;
                    }
                    VerifyPhase::KeyboardStepReady
                        if self.playback.as_ref().is_some_and(|p| {
                            let status = p.status();
                            status.ready && status.generation == self.generation
                        }) =>
                    {
                        if !self.playback.as_ref().unwrap().status().software {
                            let point = (test.anchor.unwrap() - self.controls["preview"].min)
                                * ctx.pixels_per_point();
                            if !self.video.visible_at(point.x as i32, point.y as i32)? {
                                return Err("Closing a popup left a native video hole".into());
                            }
                        }
                        test.keyboard_position = self.playhead;
                        test.key(egui::Key::ArrowRight, false);
                        test.phase = VerifyPhase::KeyboardStepForwardVerify;
                    }
                    VerifyPhase::KeyboardStepForwardVerify
                        if self.stepping.is_none()
                            && self.playback.as_ref().is_some_and(|p| {
                                let status = p.status();
                                status.ready && status.generation == self.generation
                            }) =>
                    {
                        if self.timeline_focus.is_none() || self.playhead <= test.keyboard_position
                        {
                            return Err(
                                "Right frame key lost timeline focus or failed to advance".into()
                            );
                        }
                        test.key(egui::Key::ArrowLeft, false);
                        test.phase = VerifyPhase::KeyboardStepBackwardVerify;
                    }
                    VerifyPhase::KeyboardStepBackwardVerify
                        if self.stepping.is_none()
                            && self.playback.as_ref().is_some_and(|p| {
                                let status = p.status();
                                status.ready && status.generation == self.generation
                            }) =>
                    {
                        let clip = self
                            .selected_clip()
                            .ok_or("Frame step lost its selected section")?;
                        let frame = self
                            .editor
                            .metadata()
                            .sources
                            .iter()
                            .find(|s| s.id == clip.source)
                            .ok_or("Frame step lost its recording")?
                            .rate
                            .frame_seconds();
                        if self.timeline_focus.is_none()
                            || (self.playhead - test.keyboard_position).abs() > frame + 0.000001
                        {
                            return Err(
                                "Left frame key lost timeline focus or failed to return".into()
                            );
                        }
                        test.key(egui::Key::S, false);
                        test.phase = VerifyPhase::KeyboardSplitVerify;
                    }
                    VerifyPhase::KeyboardSplitVerify => {
                        if self.editor.timeline().clips().len()
                            != test.expected.as_ref().unwrap().len() + 1
                        {
                            return Err(
                                "Split shortcut was blocked by timeline keyboard focus".into()
                            );
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::KeyboardUndoVerify;
                    }
                    VerifyPhase::KeyboardUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Undo shortcut failed with timeline keyboard focus".into());
                        }
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::KeyboardPlayVerify;
                    }
                    VerifyPhase::KeyboardPlayVerify => {
                        if !self.playing {
                            return Err("Space did not play the keyboard-focused timeline".into());
                        }
                        test.key(egui::Key::Space, false);
                        test.phase = VerifyPhase::KeyboardPauseVerify;
                    }
                    VerifyPhase::KeyboardPauseVerify => {
                        if self.playing {
                            return Err("Space did not pause the keyboard-focused timeline".into());
                        }
                        test.key(egui::Key::Delete, false);
                        test.phase = VerifyPhase::KeyboardDeleteVerify;
                    }
                    VerifyPhase::KeyboardDeleteVerify => {
                        if self.editor.timeline().clips().len() + 1
                            != test.expected.as_ref().unwrap().len()
                        {
                            return Err(
                                "Delete shortcut failed with timeline keyboard focus".into()
                            );
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::KeyboardDeleteUndoVerify;
                    }
                    VerifyPhase::KeyboardDeleteUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap() {
                            return Err("Keyboard deletion was not restored by one undo".into());
                        }
                        test.key(egui::Key::F, true);
                        test.phase = VerifyPhase::SearchWithFocusType;
                    }
                    VerifyPhase::SearchWithFocusType => {
                        test.key(egui::Key::S, false);
                        test.input.push(egui::Event::Text("s".into()));
                        test.phase = VerifyPhase::SearchWithFocusVerify;
                    }
                    VerifyPhase::SearchWithFocusVerify => {
                        if self.search != "s"
                            || self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                        {
                            return Err("Search typing triggered a timeline edit".into());
                        }
                        test.key(egui::Key::Escape, false);
                        test.phase = VerifyPhase::SearchWithFocusEscapeVerify;
                    }
                    VerifyPhase::SearchWithFocusEscapeVerify => {
                        if !self.search.is_empty() {
                            return Err(
                                "Escape did not release search after keyboard editing".into()
                            );
                        }
                        test.checks.push("Tab/Enter timeline selection, Shift+F10 menu, frame keys, split/undo/delete and Space transport preserve text-entry focus".into());
                        test.phase = VerifyPhase::DropTargetPrepare;
                    }
                    VerifyPhase::DropTargetPrepare => {
                        self.apply(Command::Replace { clips: Vec::new() });
                        let source_rate = self.editor.metadata().sources[0].rate;
                        test.keyboard_position =
                            (5.0195 * source_rate.fps()).round_ties_even() / source_rate.fps();
                        let mut metadata = self.editor.metadata().clone();
                        metadata.output.rate = editor_core::FrameRate::new(
                            if source_rate.fps() == 30.0 { 24 } else { 30 },
                            1,
                        )
                        .unwrap();
                        self.metadata(metadata);
                        let (rect, origin, zoom) =
                            self.timeline_drop.ok_or("Timeline drop area is missing")?;
                        let point = Pos2::new(origin + 5.0195 * zoom, rect.center().y);
                        if !rect.contains(point) {
                            return Err("Drop fixture escaped the visible timeline".into());
                        }
                        test.pointer(point, Some(true));
                        test.phase = VerifyPhase::LibraryDropDispatch;
                    }
                    VerifyPhase::LibraryDropDispatch => {
                        egui::DragAndDrop::set_payload(ctx, self.editor.metadata().sources[0].id);
                        let (rect, origin, zoom) = self.timeline_drop.unwrap();
                        test.pointer(
                            Pos2::new(origin + 5.0195 * zoom, rect.center().y),
                            Some(false),
                        );
                        test.phase = VerifyPhase::LibraryDropVerify;
                    }
                    VerifyPhase::LibraryDropVerify if !self.fit_timeline => {
                        self.verify_fitted_timeline()?;
                        let clips = self.editor.timeline().clips();
                        if clips.len() != 1
                            || (clips[0].timeline_start - test.keyboard_position).abs() > 0.001
                        {
                            return Err(
                                "Library drop did not use the source frame rate at the pointer"
                                    .into(),
                            );
                        }
                        test.key(egui::Key::Z, true);
                        test.phase = VerifyPhase::LibraryDropUndoVerify;
                    }
                    VerifyPhase::LibraryDropUndoVerify => {
                        if !self.editor.timeline().clips().is_empty() {
                            return Err("Library drop was not one undoable edit".into());
                        }
                        let (rect, origin, zoom) = self.timeline_drop.unwrap();
                        test.pointer(Pos2::new(origin + 5.0195 * zoom, rect.center().y), None);
                        test.dropped_files.push(egui::DroppedFile {
                            path: Some(test.source.clone()),
                            ..Default::default()
                        });
                        test.phase = VerifyPhase::ExternalDropDispatch;
                    }
                    VerifyPhase::ExternalDropDispatch if !self.busy => {
                        // External drops are dispatched after verification in update.
                        test.phase = VerifyPhase::ExternalDropVerify;
                    }
                    VerifyPhase::ExternalDropVerify if !self.busy && !self.fit_timeline => {
                        self.verify_fitted_timeline()?;
                        let clips = self.editor.timeline().clips();
                        if clips.len() != 1
                            || (clips[0].timeline_start - test.keyboard_position).abs() > 0.001
                        {
                            return Err(
                                "External recording drop did not use the source frame rate at the pointer"
                                    .into(),
                            );
                        }
                        test.checks.push("Library and external recording drops preserve source-frame placement despite a different output rate, and undo".into());
                        test.phase = VerifyPhase::InspectorResetState;
                    }
                    VerifyPhase::InspectorResetState => {
                        self.settings = false;
                        test.precision = Some(SavedProject::capture(&self.editor));
                        test.phase = VerifyPhase::InspectorCollapsedVerify;
                    }
                    VerifyPhase::InspectorCollapsedVerify => {
                        if ["audio-mute", "framing-mode", "recording-interpretation"]
                            .iter()
                            .any(|key| self.controls.contains_key(key))
                        {
                            return Err(
                                "Advanced inspector controls are not collapsed by default".into()
                            );
                        }
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::InspectorCollapsedScreenshot;
                    }
                    VerifyPhase::InspectorCollapsedScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("inspector-collapsed.bmp"),
                                )?;
                                test.focus_steps = 0;
                                test.phase = VerifyPhase::InspectorGroupExpandPress;
                            }
                        }
                    }
                    VerifyPhase::InspectorGroupExpandPress => {
                        let key = ["inspector-framing", "inspector-audio"][test.focus_steps];
                        test.pointer(self.controls[key].center(), Some(true));
                        test.phase = VerifyPhase::InspectorGroupExpandRelease;
                    }
                    VerifyPhase::InspectorGroupExpandRelease => {
                        let key = ["inspector-framing", "inspector-audio"][test.focus_steps];
                        test.pointer(self.controls[key].center(), Some(false));
                        test.inspector_ready_at = Instant::now() + Duration::from_millis(260);
                        test.phase = VerifyPhase::InspectorGroupExpandWait;
                    }
                    VerifyPhase::InspectorGroupExpandWait
                        if Instant::now() >= test.inspector_ready_at =>
                    {
                        let ready = if test.focus_steps == 0 {
                            self.controls.contains_key("framing-mode")
                                && self.controls.contains_key("recording-interpretation")
                        } else {
                            self.controls.contains_key("audio-mute")
                                && self.controls.contains_key("audio-volume")
                        };
                        if ready {
                            if SavedProject::capture(&self.editor)
                                != *test.precision.as_ref().unwrap()
                            {
                                return Err("Switching inspector tabs changed the project".into());
                            }
                            test.focus_steps += 1;
                            test.phase = if test.focus_steps < 2 {
                                VerifyPhase::InspectorGroupExpandPress
                            } else {
                                VerifyPhase::InspectorExpandedBoundsVerify
                            };
                        }
                    }
                    VerifyPhase::InspectorExpandedBoundsVerify => {
                        if self.controls["audio-volume"].right() > ctx.content_rect().right() {
                            return Err("Expanded inspector controls overflow the window".into());
                        }
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::InspectorExpandedScreenshot;
                    }
                    VerifyPhase::InspectorExpandedScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("inspector-expanded.bmp"),
                                )?;
                                test.pointer(self.controls["audio-mute"].center(), Some(true));
                                test.phase = VerifyPhase::AudioMuteRelease;
                            }
                        }
                    }
                    VerifyPhase::AudioMuteRelease => {
                        test.pointer(self.controls["audio-mute"].center(), Some(false));
                        test.phase = VerifyPhase::AudioMuteVerify;
                    }
                    VerifyPhase::AudioMuteVerify => {
                        let clip = self
                            .selected_clip()
                            .ok_or("Inspector lost its selected section")?;
                        let mut expected = test.precision.as_ref().unwrap().clone();
                        let adjustment = expected.metadata.adjustments.entry(clip.id).or_default();
                        adjustment.muted = !adjustment.muted;
                        if SavedProject::capture(&self.editor) != expected {
                            return Err("Expanded audio controls did not apply only the requested mute edit".into());
                        }
                        // Undo through the real toolbar, without changing text/focus shortcut ownership.
                        test.pointer(self.controls["undo"].center(), Some(true));
                        test.phase = VerifyPhase::AudioMuteUndoRelease;
                    }
                    VerifyPhase::AudioMuteUndoRelease => {
                        test.pointer(self.controls["undo"].center(), Some(false));
                        test.phase = VerifyPhase::InspectorTrimTabPress;
                    }
                    VerifyPhase::InspectorTrimTabPress => {
                        test.pointer(self.controls["inspector-trim"].center(), Some(true));
                        test.phase = VerifyPhase::InspectorTrimTabRelease;
                    }
                    VerifyPhase::InspectorTrimTabRelease => {
                        test.pointer(self.controls["inspector-trim"].center(), Some(false));
                        test.inspector_ready_at = Instant::now() + Duration::from_millis(260);
                        test.phase = VerifyPhase::InspectorTrimTabWait;
                    }
                    VerifyPhase::InspectorTrimTabWait
                        if Instant::now() >= test.inspector_ready_at =>
                    {
                        if self.controls.contains_key("trim-reset")
                            && !self.controls.contains_key("audio-mute")
                        {
                            if SavedProject::capture(&self.editor)
                                != *test.precision.as_ref().unwrap()
                            {
                                return Err(
                                    "Returning to the Trim inspector tab changed the project"
                                        .into(),
                                );
                            }
                            test.phase = VerifyPhase::InterpretationChange;
                        }
                    }
                    VerifyPhase::InterpretationChange => {
                        test.checks.push("Inspector starts with trim only; all advanced groups expand/collapse without editing, and audio mute undoes exactly".into());
                        let mut metadata = self.editor.metadata().clone();
                        metadata
                            .interpretations
                            .insert(metadata.sources[0].id, SourceInterpretation::Srgb);
                        self.metadata(metadata);
                        test.phase = VerifyPhase::InterpretationHistory(0);
                    }
                    VerifyPhase::InterpretationHistory(step)
                        if self
                            .thumbnails
                            .contains_key(&self.editor.metadata().sources[0].id) =>
                    {
                        self.history(step == 1);
                        if self
                            .thumbnails
                            .contains_key(&self.editor.metadata().sources[0].id)
                        {
                            return Err(
                                "Recording-color undo/redo retained a stale library thumbnail"
                                    .into(),
                            );
                        }
                        test.phase = if step < 2 {
                            VerifyPhase::InterpretationHistory(step + 1)
                        } else {
                            VerifyPhase::InterpretationHistoryVerify
                        };
                    }
                    VerifyPhase::InterpretationHistoryVerify
                        if self
                            .thumbnails
                            .contains_key(&self.editor.metadata().sources[0].id) =>
                    {
                        if SavedProject::capture(&self.editor) != *test.precision.as_ref().unwrap()
                        {
                            return Err(
                                "Recording-color undo/redo changed the saved editing state".into(),
                            );
                        }
                        test.checks.push("Recording-color undo and redo regenerate library previews and restore the exact project".into());
                        test.phase = VerifyPhase::ThumbnailCacheReady;
                    }
                    VerifyPhase::ThumbnailCacheReady
                        if self
                            .thumbnails
                            .contains_key(&self.editor.metadata().sources[0].id)
                            && self.timeline_thumbnails.as_ref().is_some_and(|cache| {
                                cache.sample_count(self.editor.metadata().sources[0].id) >= 2
                            }) =>
                    {
                        test.checks.push("Visible timeline filmstrip contains multiple decoded source-time samples".into());
                        test.precision = Some(SavedProject::capture(&self.editor));
                        test.expected = Some(self.editor.timeline().clips().to_vec());
                        test.pointer(self.controls["first-recording"].center(), Some(true));
                        test.phase = VerifyPhase::LibraryDragMove;
                    }
                    VerifyPhase::LibraryDragMove => {
                        test.pointer(
                            self.controls["first-recording"].center() + Vec2::new(20.0, 20.0),
                            None,
                        );
                        test.phase = VerifyPhase::LibraryDragPreviewVerify;
                    }
                    VerifyPhase::LibraryDragPreviewVerify => {
                        if !self.controls.contains_key("drag-thumbnail")
                            || self.controls.contains_key("drop-preview")
                        {
                            return Err(
                                "Library drag lost its floating thumbnail outside the timeline"
                                    .into(),
                            );
                        }
                        let (rect, origin, zoom) =
                            self.timeline_drop.ok_or("Missing timeline drop area")?;
                        let point = Pos2::new(origin + 0.3 * zoom, rect.center().y);
                        test.anchor = Some(point);
                        test.pointer(point, None);
                        test.phase = VerifyPhase::LibraryDropGhostVerify;
                    }
                    VerifyPhase::LibraryDropGhostVerify => {
                        if !self.controls.contains_key("drop-preview")
                            || self.controls.contains_key("drag-thumbnail")
                            || egui::DragAndDrop::payload::<SourceId>(ctx).is_none()
                        {
                            return Err(
                                "Library drag did not switch to an in-timeline thumbnail preview"
                                    .into(),
                            );
                        }
                        if SavedProject::capture(&self.editor) != *test.precision.as_ref().unwrap()
                        {
                            return Err(
                                "Hovering a drop preview changed the project before release".into(),
                            );
                        }
                        let (_, origin, zoom) = self.timeline_drop.unwrap();
                        let preview = self.controls["drop-preview"];
                        test.keyboard_position = f64::from((preview.left() - origin) / zoom);
                        let target = test.anchor.unwrap() + Vec2::new(0.4 * zoom, 0.0);
                        test.anchor = Some(target);
                        test.pointer(target, None);
                        test.phase = VerifyPhase::LibraryDropGhostSnapVerify;
                    }
                    VerifyPhase::LibraryDropGhostSnapVerify => {
                        let (_, origin, zoom) = self.timeline_drop.unwrap();
                        let preview = self
                            .controls
                            .get("drop-preview")
                            .ok_or("Drop ghost disappeared while moving")?;
                        let position = f64::from((preview.left() - origin) / zoom);
                        if (position - test.keyboard_position).abs() < 0.05
                            || SavedProject::capture(&self.editor)
                                != *test.precision.as_ref().unwrap()
                        {
                            return Err("Drop preview did not follow the pointer without editing the project".into());
                        }
                        test.keyboard_position = position;
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::LibraryDropGhostScreenshot;
                    }
                    VerifyPhase::LibraryDropGhostScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join("drag-thumbnail.bmp"),
                                )?;
                                test.pointer(test.anchor.unwrap(), Some(false));
                                test.phase = VerifyPhase::LibraryDropCommitVerify;
                            }
                        }
                    }
                    VerifyPhase::LibraryDropCommitVerify if !self.fit_timeline => {
                        self.verify_fitted_timeline()?;
                        test.checks.push("Dropping a clip fits its committed placement without changing the drop time".into());
                        let previous = test.expected.as_ref().unwrap();
                        let clips = self.editor.timeline().clips();
                        if clips.len() != previous.len() + 1
                            || previous.iter().any(|clip| !clips.contains(clip))
                        {
                            return Err(
                                "Thumbnail drag changed existing sections or failed to insert"
                                    .into(),
                            );
                        }
                        let added = clips
                            .iter()
                            .find(|c| !previous.iter().any(|old| old.id == c.id))
                            .unwrap();
                        if (added.timeline_start - test.keyboard_position).abs() > 0.001
                            || self.controls.contains_key("drop-preview")
                        {
                            return Err("The released clip did not match its preview position or left a stale ghost".into());
                        }
                        test.pointer(self.controls["undo"].center(), Some(true));
                        test.phase = VerifyPhase::LibraryDropCommitUndoRelease;
                    }
                    VerifyPhase::LibraryDropCommitUndoRelease => {
                        test.pointer(self.controls["undo"].center(), Some(false));
                        test.phase = VerifyPhase::LibraryDropCommitUndoVerify;
                    }
                    VerifyPhase::LibraryDropCommitUndoVerify => {
                        if self.editor.timeline().clips() != test.expected.as_ref().unwrap()
                            || self.controls.contains_key("drag-thumbnail")
                            || self.controls.contains_key("drop-preview")
                        {
                            return Err(
                                "Thumbnail drag did not undo cleanly or left a floating preview"
                                    .into(),
                            );
                        }
                        test.checks.push("Library drag previews the linked clip in the timeline without editing; drop matches the ghost and undoes without moving existing sections".into());
                        let clip = self.editor.timeline().clips().first().cloned().unwrap();
                        if self
                            .editor
                            .metadata()
                            .sources
                            .iter()
                            .find(|s| s.id == clip.source)
                            .is_some_and(|s| !s.audio.is_empty())
                        {
                            test.audio_original = Some(SavedProject::capture(&self.editor));
                            self.selected_audio = None;
                            self.selected = Some(clip.id);
                            self.library_preview = false;
                            self.seek(clip.timeline_start + 0.2);
                            test.phase = VerifyPhase::Audio(AudioPhase::SeparatePress);
                        } else {
                            test.phase = VerifyPhase::LayoutScaleApply;
                        }
                    }
                    VerifyPhase::LayoutScaleApply => {
                        ctx.set_zoom_factor(test.layout_scale());
                        // Zoom applies on the next pass. Resize only after its
                        // new point-to-pixel conversion is active.
                        test.phase = VerifyPhase::LayoutSizeApply;
                    }
                    VerifyPhase::LayoutSizeApply => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(test.layout_size()));
                        test.phase = VerifyPhase::LayoutSizeWait;
                    }
                    VerifyPhase::LayoutSizeWait => {
                        if (ctx.content_rect().size() - test.layout_size()).length() < 3.0 {
                            test.phase = VerifyPhase::LayoutPlaybackWait;
                        }
                    }
                    VerifyPhase::LayoutPlaybackWait
                        if self.playback.as_ref().is_some_and(|player| {
                            let status = player.status();
                            status.ready && status.generation == self.generation
                        }) =>
                    {
                        // Let a completed frame reach the UI before capturing
                        // the new layout, rather than recording its loading state.
                        test.inspector_ready_at = Instant::now();
                        test.phase = VerifyPhase::LayoutBoundsVerify;
                    }
                    VerifyPhase::LayoutBoundsVerify
                        if test.inspector_ready_at.elapsed() >= Duration::from_millis(50)
                            && self.playback.as_ref().is_some_and(|player| {
                                let status = player.status();
                                status.ready && status.generation == self.generation
                            }) =>
                    {
                        let rect = self.controls["preview"];
                        let viewport = self.controls["preview-viewport"];
                        let screen = ctx.content_rect();
                        let output = self.preview_output();
                        let ppp = ctx.pixels_per_point();
                        let export = self.controls["export"];
                        if export.right() > screen.right()
                            || screen.right() - export.right() > 24.0
                            || export.top() > 24.0
                            || export.width() < 99.0
                            || export.height() < 33.0
                        {
                            return Err(format!(
                                "Export is not readable at the top right: {export:?} in {screen:?}"
                            )
                            .into());
                        }
                        if test.layout == 0 && test.scale == 0 {
                            test.checks.push("Graphite header keeps the readable Export action at the top right across layouts".into());
                        }
                        let expected_bounds = (
                            (rect.left() * ppp).round() as i32,
                            (rect.top() * ppp).round() as i32,
                            (rect.width() * ppp).round() as i32,
                            (rect.height() * ppp).round() as i32,
                        );
                        if self.video.bounds()? != expected_bounds {
                            return Err(
                                "Native child bounds did not match the scaled preview".into()
                            );
                        }
                        if rect.width() < 1.0
                            || rect.height() < 1.0
                            || !viewport.expand(0.1).contains_rect(rect)
                            || !screen.expand(1.0).contains_rect(viewport)
                            || (rect.aspect_ratio() - output.width as f32 / output.height as f32)
                                .abs()
                                > 0.001
                            || self.controls["scrubber"].bottom() > self.controls["ruler"].top()
                            || self.controls["position-label"]
                                .intersects(self.controls["frame-forward"])
                            || self.controls["frame-forward"].right() > viewport.right() + 0.1
                            || self.controls["trim-reset"].right() > screen.right()
                        {
                            return Err(format!(
                                "Preview or transport escaped its layout at resize {}, scale {} (screen {:?}, viewport {:?}, preview {:?}, ruler {:?}, scrubber {:?}, label {:?}, next {:?})",
                                test.layout, test.layout_scale(), screen, viewport, rect,
                                self.controls["ruler"], self.controls["scrubber"],
                                self.controls["position-label"], self.controls["frame-forward"]
                            )
                            .into());
                        }
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::Screenshot(Default::default()),
                        );
                        test.phase = VerifyPhase::LayoutScreenshot;
                    }
                    VerifyPhase::LayoutScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                std::fs::copy(
                                    test.directory.join("desktop.bmp"),
                                    test.directory.join(if test.scale_layouts {
                                        format!("scale-{}-layout-{}.bmp", test.scale, test.layout)
                                    } else {
                                        format!("layout-{}.bmp", test.layout)
                                    }),
                                )?;
                                test.layout += 1;
                                if test.layout == 4 && test.scale_layouts && test.scale < 4 {
                                    test.scale += 1;
                                    test.layout = 0;
                                }
                                if test.layout < 4 {
                                    test.phase = VerifyPhase::LayoutScaleApply;
                                } else {
                                    test.checks.push(if test.scale_layouts {
                                        "Preview, actual native bounds and transport fit four sizes at 100/125/150/175/200% UI scale".into()
                                    } else {
                                        "Preview, actual native bounds and transport fit four window sizes with the correct aspect".into()
                                    });
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                                        Default::default(),
                                    ));
                                    test.phase = VerifyPhase::FinalScreenshot;
                                }
                            }
                        }
                    }
                    VerifyPhase::FinalScreenshot => {
                        for event in ctx.input(|i| i.events.clone()) {
                            if let egui::Event::Screenshot { image, .. } = event {
                                test.screenshot(&image)?;
                                test.checks.push("Actual desktop layout captured".into());
                                // This isolated project is disposable; avoid a discard prompt.
                                self.saved = SavedProject::capture(&self.editor);
                                self.update_dirty();
                                self.new_project();
                                if self.playback.is_some()
                                    || self.timeline_thumbnails.is_some()
                                    || self.preview_texture.is_some()
                                    || !self.thumbnails.is_empty()
                                    || !self.waveforms.is_empty()
                                {
                                    return Err("New project retained preview resources from the previous project".into());
                                }
                                test.checks.push("New project releases playback, filmstrip textures and library preview caches".into());
                                test.report();
                                self.close_approved = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                test.phase = VerifyPhase::Done;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        })();
        if let Err(e) = result {
            test.failure = Some(e.to_string());
            test.report();
            self.close_approved = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.verification = Some(test);
    }
    fn verify_vfr(
        &mut self,
        test: &mut crate::verification::Verification,
        ctx: &egui::Context,
    ) -> media_engine::Result<()> {
        let ready = self
            .playback
            .as_ref()
            .is_some_and(|p| p.status().ready && p.status().generation == self.generation);
        let VerifyPhase::Vfr(phase) = test.phase else {
            return Ok(());
        };
        match phase {
            VfrPhase::Import if self.tools.is_some() => {
                self.import(vec![test.source.clone()]);
                test.phase = VerifyPhase::Vfr(VfrPhase::AddAndSeek);
            }
            VfrPhase::AddAndSeek if !self.busy => {
                self.add(vec![self.editor.metadata().sources[0].id]);
                self.seek(0.14);
                test.phase = VerifyPhase::Vfr(VfrPhase::StepRightPress);
            }
            VfrPhase::StepRightPress if ready => {
                test.key(egui::Key::ArrowRight, false);
                test.phase = VerifyPhase::Vfr(VfrPhase::StepRightVerify);
            }
            VfrPhase::StepRightVerify if ready && self.stepping.is_none() => {
                if (self.playhead - 0.18).abs() > 0.002 {
                    return Err("VFR frame key did not reach the next PTS".into());
                }
                test.checks
                    .push("VFR frame key follows decoded timestamps".into());
                self.seek(0.2);
                test.phase = VerifyPhase::Vfr(VfrPhase::BetweenFrameVerify);
            }
            VfrPhase::BetweenFrameVerify if ready => {
                if (self.playback.as_ref().unwrap().status().position - 0.38).abs() > 0.002 {
                    return Err(
                        "Between-frame seek was acknowledged before the actual frame presentation"
                            .into(),
                    );
                }
                test.key(egui::Key::W, false);
                test.phase = VerifyPhase::Vfr(VfrPhase::QuickTrimOutVerify);
            }
            VfrPhase::QuickTrimOutVerify if ready && self.stepping.is_none() => {
                if (self.editor.timeline().clips()[0].source_out - 0.42).abs() > 0.002
                    || (self.playhead - 0.38).abs() > 0.002
                {
                    return Err(
                        "VFR trim after did not retain the complete current frame interval".into(),
                    );
                }
                test.checks.push(
                    "VFR trim after excludes the actual next PTS and restores the retained frame"
                        .into(),
                );
                test.phase = VerifyPhase::Vfr(VfrPhase::RightEdgeClickPress);
            }
            VfrPhase::RightEdgeClickPress => {
                let rect = self.controls["first-clip"];
                test.anchor = Some(Pos2::new(rect.right() - 2.0, rect.top() + 24.0));
                test.pointer(test.anchor.unwrap(), Some(true));
                test.phase = VerifyPhase::Vfr(VfrPhase::RightEdgeClickRelease);
            }
            VfrPhase::RightEdgeClickRelease => {
                test.pointer(test.anchor.unwrap(), Some(false));
                test.phase = VerifyPhase::Vfr(VfrPhase::RightEdgeClickVerify);
            }
            VfrPhase::RightEdgeClickVerify if ready && self.settling.is_none() => {
                if (self.playhead - 0.38).abs() > 0.002 {
                    return Err(format!(
                        "VFR right-edge click missed the last retained PTS: {}",
                        self.playhead
                    )
                    .into());
                }
                let rect = self.controls["first-clip"];
                test.anchor = Some(Pos2::new(rect.left() + 2.0, rect.top() + 24.0));
                test.pointer(test.anchor.unwrap(), Some(true));
                test.phase = VerifyPhase::Vfr(VfrPhase::LeftEdgeClickRelease);
            }
            VfrPhase::LeftEdgeClickRelease => {
                test.pointer(test.anchor.unwrap(), Some(false));
                test.phase = VerifyPhase::Vfr(VfrPhase::LeftEdgeClickVerify);
            }
            VfrPhase::LeftEdgeClickVerify if ready && self.settling.is_none() => {
                if self.playhead.abs() > 0.002
                    || self.playing
                    || (self.editor.timeline().clips()[0].source_out - 0.42).abs() > 0.002
                {
                    return Err("VFR edge clicks changed pause intent or clip geometry".into());
                }
                test.checks.push(
                    "Clip edges select actual first/last retained VFR frames without trimming"
                        .into(),
                );
                test.key(egui::Key::Z, true);
                test.phase = VerifyPhase::Vfr(VfrPhase::QuickTrimUndoVerify);
            }
            VfrPhase::QuickTrimUndoVerify => {
                if self.editor.timeline().clips()[0].source_out < 0.8 {
                    return Err("VFR quick trim undo failed".into());
                }
                test.phase = VerifyPhase::Vfr(VfrPhase::ColdEofClickPress);
            }
            VfrPhase::ColdEofClickPress => {
                let rect = self.controls["first-clip"];
                test.anchor = Some(Pos2::new(rect.right() - 2.0, rect.top() + 24.0));
                test.pointer(test.anchor.unwrap(), Some(true));
                test.phase = VerifyPhase::Vfr(VfrPhase::ColdEofClickRelease);
            }
            VfrPhase::ColdEofClickRelease => {
                test.pointer(test.anchor.unwrap(), Some(false));
                // The release must also work when it creates a fresh decoder
                // at the source EOF, rather than reusing a loaded middle frame.
                drop(self.playback.take());
                self.request_key.clear();
                test.phase = VerifyPhase::Vfr(VfrPhase::ColdEofClickVerify);
            }
            VfrPhase::ColdEofClickVerify if ready && self.settling.is_none() => {
                if (self.playhead - 0.82).abs() > 0.002 {
                    return Err(format!(
                        "Cold EOF edge click missed the last VFR frame: {}",
                        self.playhead
                    )
                    .into());
                }
                test.checks.push(
                    "A cold decoder resolves the source EOF to the final retained VFR timestamp"
                        .into(),
                );
                self.seek(0.2);
                test.phase = VerifyPhase::Vfr(VfrPhase::QuickTrimInPress);
            }
            VfrPhase::QuickTrimInPress => {
                test.key(egui::Key::Q, false);
                test.phase = VerifyPhase::Vfr(VfrPhase::QuickTrimInVerify);
            }
            // The actor can publish ready between playback() and this check;
            // the UI must consume that result and commit the trim first.
            VfrPhase::QuickTrimInVerify if ready && self.stepping.is_none() => {
                if (self.editor.timeline().clips()[0].source_in - 0.38).abs() > 0.002 {
                    return Err(format!("VFR trim before ignored the actual preview timestamp: in={}, playhead={}, pending_step={:?}, generation={}, ready_generation={}", self.editor.timeline().clips()[0].source_in,self.playhead,self.stepping.as_ref().map(|s|s.generation),self.generation,self.playback.as_ref().unwrap().status().generation).into());
                }
                test.checks
                    .push("VFR trim before and undo preserve decoded frame boundaries".into());
                self.recovery.save(&SavedProject::capture(&self.editor))?;
                use std::os::windows::fs::OpenOptionsExt;
                test.recovery_lock = Some(
                    std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(0)
                        .open(&self.recovery.path)?,
                );
                let clip = self.editor.timeline().clips()[0].id;
                let rate = self.editor.metadata().sources[0].rate;
                self.apply(Command::Duplicate { clip, rate });
                self.recovery_saved = None;
                self.busy = true;
                self.exporting = true;
                self.recovery_tick = Instant::now() - Duration::from_secs(3);
                test.phase = VerifyPhase::Vfr(VfrPhase::RecoveryFailureCheck);
            }
            VfrPhase::RecoveryFailureCheck
                if self.recovery_saved.is_none()
                    && self.message.starts_with("Recovery save failed") =>
            {
                drop(test.recovery_lock.take());
                self.recovery_tick = Instant::now() - Duration::from_secs(3);
                test.phase = VerifyPhase::Vfr(VfrPhase::RecoveryRetryVerify);
            }
            VfrPhase::RecoveryRetryVerify => {
                let written = read_document(&self.recovery.path)
                    .ok()
                    .and_then(|v| serde_json::from_value::<SavedProject>(v).ok());
                if written.as_ref() == Some(&SavedProject::capture(&self.editor)) {
                    test.checks.push("Recovery retries a locked-file failure while export is busy and preserves the latest edit".into());
                    self.busy = false;
                    self.exporting = false;
                    self.path = Some(test.directory.join("verified-save.sveproject"));
                    self.save(false);
                    test.phase = VerifyPhase::Vfr(VfrPhase::SaveCleanVerify);
                }
            }
            VfrPhase::SaveCleanVerify if !self.busy => {
                if self.dirty() || self.recovery.path.exists() || self.recovery_saved.is_some() {
                    return Err("Successful project save left a stale recovery session".into());
                }
                let document: SavedProject =
                    serde_json::from_value(read_document(self.path.as_ref().unwrap())?)?;
                if document != SavedProject::capture(&self.editor) {
                    return Err("Asynchronous save changed the current project".into());
                }
                test.checks.push("Successful asynchronous save clears only its own obsolete recovery and marks the exact snapshot saved".into());
                self.selected = self.editor.timeline().clips().first().map(|c| c.id);
                self.trim(Some(0.38123456789), Some(0.82987654321));
                test.precision = Some(SavedProject::capture(&self.editor));
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimInFocusPress);
            }
            VfrPhase::TrimInFocusPress => {
                test.pointer(self.controls["trim-in"].center(), Some(true));
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimInFocusRelease);
            }
            VfrPhase::TrimInFocusRelease => {
                test.pointer(self.controls["trim-in"].center(), Some(false));
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimInEnterPress);
            }
            VfrPhase::TrimInEnterPress => {
                test.key(egui::Key::Enter, false);
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimInUnchangedVerify);
            }
            VfrPhase::TrimInUnchangedVerify => {
                if SavedProject::capture(&self.editor) != *test.precision.as_ref().unwrap() {
                    return Err(
                        "Unchanged in-point field rounded the original trim timestamp".into(),
                    );
                }
                test.pointer(self.controls["trim-out"].center(), Some(true));
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimOutFocusRelease);
            }
            VfrPhase::TrimOutFocusRelease => {
                test.pointer(self.controls["trim-out"].center(), Some(false));
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimOutEnterPress);
            }
            VfrPhase::TrimOutEnterPress => {
                test.key(egui::Key::Enter, false);
                test.phase = VerifyPhase::Vfr(VfrPhase::TrimOutUnchangedVerify);
            }
            VfrPhase::TrimOutUnchangedVerify => {
                if SavedProject::capture(&self.editor) != *test.precision.as_ref().unwrap() {
                    return Err(
                        "Unchanged out-point field rounded the original trim timestamp".into(),
                    );
                }
                test.checks.push("Focusing and accepting unchanged in/out fields preserves full timestamp precision".into());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                test.phase = VerifyPhase::FinalScreenshot;
            }
            _ => {}
        }
        Ok(())
    }
}

impl EditorApp {
    fn verify_fitted_timeline(&self) -> media_engine::Result<()> {
        let (canvas, origin, zoom) = self.timeline_drop.ok_or("Missing timeline viewport")?;
        let duration = self.editor.metadata().duration(self.editor.timeline());
        if (origin - canvas.left() - 65.0).abs() > 1.0
            || origin + duration as f32 * zoom > canvas.right() - 30.0
        {
            return Err(format!("New clips are outside the fitted timeline viewport: canvas={canvas:?}, origin={origin}, zoom={zoom}, duration={duration}, pending={}, clips={}", self.fit_timeline, self.editor.timeline().clips().len()).into());
        }
        Ok(())
    }
}
