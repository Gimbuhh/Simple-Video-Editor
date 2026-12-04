use super::*;
use crate::verification::{AudioPhase, VerifyPhase};
impl EditorApp {
    pub(super) fn verify_audio_items(
        &mut self,
        test: &mut crate::verification::Verification,
        ctx: &egui::Context,
    ) -> media_engine::Result<bool> {
        let VerifyPhase::Audio(phase) = test.phase else {
            return Ok(false);
        };
        let original = test
            .audio_original
            .as_ref()
            .ok_or("Missing audio test baseline")?;
        if self.editor.timeline().clips() != original.clips {
            return Err("Independent audio edited the video lane".into());
        }
        match phase {
            AudioPhase::SeparatePress => {
                test.pointer(
                    self.controls["inspector-separate-audio"].center(),
                    Some(true),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::SeparateRelease);
            }
            AudioPhase::SeparateRelease => {
                test.pointer(
                    self.controls["inspector-separate-audio"].center(),
                    Some(false),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::VerifySeparatedAndLowerVolumePress);
            }
            AudioPhase::VerifySeparatedAndLowerVolumePress => {
                let item = self
                    .editor
                    .metadata()
                    .audio_items
                    .first()
                    .ok_or("Separate audio did not create an item")?;
                let video = &original.clips[0];
                if item.clip.source_in.to_bits() != video.source_in.to_bits()
                    || item.clip.source_out.to_bits() != video.source_out.to_bits()
                    || item.clip.timeline_start.to_bits() != video.timeline_start.to_bits()
                    || self.selected_audio != Some(item.clip.id)
                {
                    return Err(
                        "Separation changed exact source trim/position or did not select audio"
                            .into(),
                    );
                }
                let Some(volume) = self.controls.get("audio-volume").copied() else {
                    return Ok(true);
                };
                test.pointer(
                    Pos2::new(volume.left() + 15.0, volume.center().y),
                    Some(true),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::LowerVolumeRelease);
            }
            AudioPhase::LowerVolumeRelease => {
                let r = self.controls["audio-volume"];
                test.pointer(Pos2::new(r.left() + 15.0, r.center().y), Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::StartIndependentPlayback);
            }
            AudioPhase::StartIndependentPlayback => {
                let item = &self.editor.metadata().audio_items[0];
                if item.settings.gain_db >= -1.0 {
                    return Err("Audio item volume slider did not lower gain".into());
                }
                test.audio_gain = item.settings.gain_db;
                let start = item.clip.timeline_start;
                self.seek(start + 0.2);
                self.playing = true;
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyIndependentPlayback);
            }
            AudioPhase::VerifyIndependentPlayback => {
                let status = self
                    .audio_playback
                    .as_ref()
                    .ok_or("Missing independent audio actor")?
                    .status();
                if let Some(error) = status.error {
                    return Err(error.into());
                }
                if status.ready && !status.paused && status.output.is_some() {
                    let item = &self.editor.metadata().audio_items[0];
                    let source = self
                        .editor
                        .metadata()
                        .sources
                        .iter()
                        .find(|s| s.id == item.clip.source)
                        .unwrap();
                    if status.item != Some(item.clip.id)
                        || status.stream
                            != item
                                .settings
                                .stream
                                .or_else(|| source.audio.first().map(|a| a.index))
                        || status.gain_db != test.audio_gain
                        || (status.position
                            - (item.clip.source_in + self.playhead - item.clip.timeline_start))
                            .abs()
                            > 0.2
                    {
                        return Err(
                            "Independent preview lost the track, gain or video clock".into()
                        );
                    }
                    test.checks.push("Separated audio reaches Windows output on the selected stream at item volume and follows the video clock".into());
                    self.playing = false;
                    let position = item.clip.timeline_start + 0.4;
                    self.seek(position);
                    test.phase = VerifyPhase::Audio(AudioPhase::VerifyPausedAndSaveRoundtrip);
                }
            }
            AudioPhase::VerifyPausedAndSaveRoundtrip => {
                let item = &self.editor.metadata().audio_items[0];
                let status = self.audio_playback.as_ref().unwrap().status();
                if status.ready
                    && status.paused
                    && (status.position - item.clip.source_in - 0.4).abs() < 0.05
                {
                    let saved = SavedProject::capture(&self.editor);
                    let path = test.directory.join("separated-audio.sveproject");
                    save_document(&path, &saved)?;
                    let loaded = self
                        .tools
                        .as_ref()
                        .unwrap()
                        .load_project(&path, &uncancelled())?;
                    if loaded.clips != saved.clips
                        || loaded.metadata.audio_items != saved.metadata.audio_items
                        || loaded.version != 3
                    {
                        return Err("Separated audio failed save/reopen".into());
                    }
                    test.keyboard_position = item.clip.timeline_start;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                    test.phase = VerifyPhase::Audio(AudioPhase::CaptureAudioItemsScreenshot);
                }
            }
            AudioPhase::CaptureAudioItemsScreenshot => {
                for event in ctx.input(|i| i.events.clone()) {
                    if let egui::Event::Screenshot { image, .. } = event {
                        test.screenshot(&image)?;
                        std::fs::copy(
                            test.directory.join("desktop.bmp"),
                            test.directory.join("audio-items.bmp"),
                        )?;
                        let p = self.controls["first-audio-item"].center();
                        test.anchor = Some(p);
                        test.pointer(p, Some(true));
                        test.phase = VerifyPhase::Audio(AudioPhase::DragMoveStart);
                    }
                }
            }
            AudioPhase::DragMoveStart => {
                test.pointer(test.anchor.unwrap() + Vec2::new(self.zoom * 0.5, 0.0), None);
                test.phase = VerifyPhase::Audio(AudioPhase::DragMoveHold);
            }
            AudioPhase::DragMoveHold => {
                test.pointer(test.anchor.unwrap() + Vec2::new(self.zoom * 0.5, 0.0), None);
                test.phase = VerifyPhase::Audio(AudioPhase::DragMoveRelease);
            }
            AudioPhase::DragMoveRelease => {
                if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
                    return Err(
                        "Moving an independent audio item did not retain the normal arrow".into(),
                    );
                }
                test.pointer(
                    test.anchor.unwrap() + Vec2::new(self.zoom * 0.5, 0.0),
                    Some(false),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyMovedAndUndo);
            }
            AudioPhase::VerifyMovedAndUndo => {
                if (self.editor.metadata().audio_items[0].clip.timeline_start
                    - test.keyboard_position
                    - 0.5)
                    .abs()
                    > 0.04
                {
                    return Err("Audio item did not move independently".into());
                }
                test.key(egui::Key::Z, true);
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyMoveUndoAndTrimPress);
            }
            AudioPhase::VerifyMoveUndoAndTrimPress => {
                let item = &self.editor.metadata().audio_items[0];
                if (item.clip.timeline_start - test.keyboard_position).abs() > 0.000001 {
                    return Err("Independent move undo failed".into());
                }
                let rect = self.controls["first-audio-item"];
                if self
                    .timeline_drop
                    .is_none_or(|(canvas, _, _)| !canvas.contains_rect(rect))
                {
                    return Err("Audio lane is clipped".into());
                }
                let edge = Pos2::new(rect.right() - 2.0, rect.center().y);
                test.anchor = Some(edge);
                test.pointer(edge, Some(true));
                test.phase = VerifyPhase::Audio(AudioPhase::TrimDragStart);
            }
            AudioPhase::TrimDragStart => {
                test.pointer(test.anchor.unwrap() - Vec2::new(self.zoom * 0.2, 0.0), None);
                test.phase = VerifyPhase::Audio(AudioPhase::TrimDragHold);
            }
            AudioPhase::TrimDragHold => {
                test.pointer(test.anchor.unwrap() - Vec2::new(self.zoom * 0.2, 0.0), None);
                test.phase = VerifyPhase::Audio(AudioPhase::TrimDragRelease);
            }
            AudioPhase::TrimDragRelease => {
                if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::ResizeHorizontal {
                    return Err("Audio trim lost the resize cursor".into());
                }
                test.pointer(
                    test.anchor.unwrap() - Vec2::new(self.zoom * 0.2, 0.0),
                    Some(false),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyTrimAndUndo);
            }
            AudioPhase::VerifyTrimAndUndo => {
                let item = &self.editor.metadata().audio_items[0];
                if (original.clips[0].source_out - item.clip.source_out - 0.2).abs() > 0.04 {
                    return Err("Audio edge did not trim independently".into());
                }
                test.key(egui::Key::Z, true);
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyTrimUndoAndSetupOffset);
            }
            AudioPhase::VerifyTrimUndoAndSetupOffset => {
                let item = &self.editor.metadata().audio_items[0];
                if item.clip.source_out.to_bits() != original.clips[0].source_out.to_bits() {
                    return Err("Audio trim undo lost the exact boundary".into());
                }
                let clip = item.clip.clone();
                let source = self
                    .editor
                    .metadata()
                    .sources
                    .iter()
                    .find(|s| s.id == clip.source)
                    .unwrap()
                    .clone();
                // Test a trimmed item away from zero: source offsets must not
                // be confused with the horizontal timeline position.
                self.apply_audio(Command::Trim {
                    clip: clip.id,
                    start: clip.source_in + 0.2,
                    end: clip.source_out - 0.2,
                    source_duration: source.duration,
                    rate: source.rate,
                });
                test.audio_click_project = Some(SavedProject::capture(&self.editor));
                test.phase = VerifyPhase::Audio(AudioPhase::FirstClickPress);
            }
            AudioPhase::FirstClickPress => {
                let rect = self.controls["first-audio-item"];
                let clip = &self.editor.metadata().audio_items[0].clip;
                test.keyboard_position = clip.timeline_start + clip.duration() * 0.25;
                let point = Pos2::new(rect.left() + rect.width() * 0.25, rect.center().y);
                test.anchor = Some(point);
                test.pointer(point, Some(true));
                test.phase = VerifyPhase::Audio(AudioPhase::FirstClickRelease);
            }
            AudioPhase::FirstClickRelease => {
                test.pointer(test.anchor.unwrap(), Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyFirstClickAndSecondPress);
            }
            AudioPhase::VerifyFirstClickAndSecondPress => {
                if (self.playhead - test.keyboard_position).abs() > 0.001
                    || self.playing
                    || SavedProject::capture(&self.editor)
                        != *test.audio_click_project.as_ref().unwrap()
                {
                    return Err(
                        "First audio click did not seek to the pointer without editing".into(),
                    );
                }
                let rect = self.controls["first-audio-item"];
                let clip = &self.editor.metadata().audio_items[0].clip;
                test.keyboard_position = clip.timeline_start + clip.duration() * 0.75;
                let point = Pos2::new(rect.left() + rect.width() * 0.75, rect.center().y);
                test.anchor = Some(point);
                test.pointer(point, Some(true));
                test.phase = VerifyPhase::Audio(AudioPhase::SecondClickRelease);
            }
            AudioPhase::SecondClickRelease => {
                test.pointer(test.anchor.unwrap(), Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::VerifySecondClickAndSplit);
            }
            AudioPhase::VerifySecondClickAndSplit => {
                if (self.playhead - test.keyboard_position).abs() > 0.001
                    || self.playing
                    || SavedProject::capture(&self.editor)
                        != *test.audio_click_project.as_ref().unwrap()
                {
                    return Err(
                        "Second audio click did not seek to the pointer without editing".into(),
                    );
                }
                test.checks.push("Audio item clicks seek to both pressed positions on a trimmed, offset item without editing the project".into());
                test.audio_click_project = None;
                self.history(false);
                let start = self.editor.metadata().audio_items[0].clip.timeline_start;
                self.seek(start + 0.6);
                test.key(egui::Key::B, true);
                test.phase = VerifyPhase::Audio(AudioPhase::VerifySplitAndRaiseVolumePress);
            }
            AudioPhase::VerifySplitAndRaiseVolumePress => {
                if self.editor.metadata().audio_items.len() != 2 {
                    return Err("Split did not target selected audio only".into());
                }
                let volume = self.controls["audio-volume"];
                test.pointer(
                    Pos2::new(volume.right() - 10.0, volume.center().y),
                    Some(true),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::RaiseVolumeRelease);
            }
            AudioPhase::RaiseVolumeRelease => {
                let volume = self.controls["audio-volume"];
                test.pointer(
                    Pos2::new(volume.right() - 10.0, volume.center().y),
                    Some(false),
                );
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyRaisedVolumeAndSelectFirstPress);
            }
            AudioPhase::VerifyRaisedVolumeAndSelectFirstPress => {
                let items = &self.editor.metadata().audio_items;
                if items[0].settings.gain_db != test.audio_gain || items[1].settings.gain_db <= 0.0
                {
                    return Err(
                        "Volume increase changed the other audio item or did not raise gain".into(),
                    );
                }
                test.pointer(self.controls["first-audio-item"].center(), Some(true));
                test.phase = VerifyPhase::Audio(AudioPhase::SelectFirstRelease);
            }
            AudioPhase::SelectFirstRelease => {
                test.pointer(self.controls["first-audio-item"].center(), Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::DeleteFirstPress);
            }
            AudioPhase::DeleteFirstPress => {
                test.key(egui::Key::Delete, false);
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyDeleteAndSetupLink);
            }
            AudioPhase::VerifyDeleteAndSetupLink => {
                if self.editor.metadata().audio_items.len() != 1 {
                    return Err("Delete did not target selected audio only".into());
                }
                test.checks.push("Audio separation preserves exact trims; independent volume, drag, edge trim, split, delete, undo and schema-3 save/reopen leave video unchanged".into());
                self.editor = original.clone().editor()?;
                self.selected_audio = None;
                self.selected = Some(original.clips[0].id);
                self.separate_selected_audio();
                self.editor.metadata_mut().audio_items[0].settings.gain_db = test.audio_gain;
                test.phase = VerifyPhase::Audio(AudioPhase::LinkAudioPress);
            }
            AudioPhase::LinkAudioPress => {
                let Some(button) = self.controls.get("link-audio") else {
                    return Ok(true);
                };
                test.pointer(button.center(), Some(true));
                test.phase = VerifyPhase::Audio(AudioPhase::LinkAudioRelease);
            }
            AudioPhase::LinkAudioRelease => {
                test.pointer(self.controls["link-audio"].center(), Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyLinkAndSetupAudioTail);
            }
            AudioPhase::VerifyLinkAndSetupAudioTail => {
                let video = original.clips[0].id;
                let settings = &self.editor.metadata().adjustments[&video];
                if !self.editor.metadata().audio_items.is_empty()
                    || settings.audio_separated
                    || settings.gain_db != test.audio_gain
                    || self.selected_audio.is_some()
                    || self.selected != Some(video)
                {
                    return Err(
                        "Sidebar Link audio lost gain, selection or left duplicate sound".into(),
                    );
                }
                self.history(false);
                if self.editor.metadata().audio_items.len() != 1
                    || self.editor.metadata().audio_items[0].settings.gain_db != test.audio_gain
                    || self.selected_audio.is_none()
                {
                    return Err(
                        "Link audio undo did not restore independent audio and selection".into(),
                    );
                }
                self.history(true);
                if !self.editor.metadata().audio_items.is_empty()
                    || self.selected_audio.is_some()
                    || self.selected != Some(video)
                {
                    return Err("Link audio redo did not restore video selection".into());
                }
                test.checks.push("Sidebar Link audio rejoins synchronized items, retains volume, removes duplicate sound and undoes/redoes both audio and selection".into());
                self.separate_selected_audio();
                let end = self.editor.timeline().duration();
                let id = self.selected_audio.unwrap();
                let rate = self
                    .editor
                    .metadata()
                    .sources
                    .iter()
                    .find(|s| s.id == original.clips[0].source)
                    .unwrap()
                    .rate;
                self.apply_audio(Command::Move {
                    clip: id,
                    position: end + 0.5,
                    rate,
                    snap: 0.0,
                });
                test.keyboard_position = end + 0.75;
                self.begin_scrub(2);
                self.seek(test.keyboard_position);
                self.end_scrub(Some(false));
                test.phase = VerifyPhase::Audio(AudioPhase::VerifyAudioTail);
            }
            AudioPhase::VerifyAudioTail => {
                if self.settling.is_some() {
                    return Ok(true);
                }
                if (self.playhead - test.keyboard_position).abs() > 0.000001
                    || preview_at(self.timeline(), self.editor.metadata(), self.playhead).is_some()
                    || self.video.is_visible()
                {
                    return Err(
                        "Audio-tail scrub jumped to video or retained its native image".into(),
                    );
                }
                let audio = self.audio_playback.as_ref().unwrap().status();
                let item = &self.editor.metadata().audio_items[0];
                let position = item.clip.source_in + self.playhead - item.clip.timeline_start;
                if !audio.ready
                    || !audio.paused
                    || audio.item != self.selected_audio
                    || (audio.position - position).abs() > 0.05
                {
                    return Ok(true);
                }
                for event in ctx.input(|i| i.events.clone()) {
                    if let egui::Event::Screenshot { image, .. } = event {
                        let rect = self.controls["preview"].shrink(4.0);
                        let scale = ctx.pixels_per_point();
                        let min = rect.min * scale;
                        let max = rect.max * scale;
                        for y in min.y.ceil() as usize..max.y.floor() as usize {
                            for x in min.x.ceil() as usize..max.x.floor() as usize {
                                if image[(x, y)] != Color32::BLACK {
                                    return Err(
                                        "Audio-only tail did not render a black preview".into()
                                    );
                                }
                            }
                        }
                        test.screenshot(&image)?;
                        std::fs::copy(
                            test.directory.join("desktop.bmp"),
                            test.directory.join("audio-tail.bmp"),
                        )?;
                        test.checks.push("Audio-only tail renders black, hides native video and settles scrubbing without jumping back".into());
                        // Opening an audio-only project has no video actor. A
                        // scrub release must not wait for a nonexistent decoder.
                        edit_project(&mut self.editor, Command::Replace { clips: Vec::new() })?;
                        self.clear_preview();
                        self.begin_scrub(2);
                        self.seek(test.keyboard_position);
                        self.end_scrub(Some(true));
                        if self.settling.is_some()
                            || !self.playing
                            || (self.playhead - test.keyboard_position).abs() > 0.000001
                        {
                            return Err("Audio-only project waits for a missing video decoder after scrubbing".into());
                        }
                        test.checks.push("Fresh audio-only project resumes scrubbing without creating or awaiting a video decoder".into());
                        self.playing = false;
                        self.editor = test.audio_original.take().unwrap().editor()?;
                        self.selected_audio = None;
                        self.inspector_tab = 0;
                        self.settings = false;
                        self.audio_preview = None;
                        self.audio_drag = None;
                        drop(self.audio_playback.take());
                        self.sync_selection();
                        self.update_dirty();
                        self.request_key.clear();
                        test.phase = VerifyPhase::LayoutScaleApply;
                        return Ok(true);
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
        }
        Ok(true)
    }
}
