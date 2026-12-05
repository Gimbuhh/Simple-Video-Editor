use super::*;
use std::path::Path;

#[derive(Clone, Debug)]
pub(super) struct BatchExportItem {
    pub clip_id: ClipId,
    pub index: usize,
    pub selected: bool,
    pub filename: String,
    pub duration: f64,
    pub range_label: String,
}

#[derive(Default)]
pub(super) struct BatchExportDialog {
    pub open: bool,
    pub output_dir: Option<PathBuf>,
    pub items: Vec<BatchExportItem>,
    pub error: Option<String>,
}

fn sanitize_stem(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    trimmed.to_owned()
}

fn normalize_mp4_name(raw: &str) -> Option<String> {
    let stem = sanitize_stem(raw);
    if stem.is_empty() {
        return None;
    }
    if stem.to_ascii_lowercase().ends_with(".mp4") {
        let base = stem[..stem.len() - 4].trim();
        if base.is_empty() {
            return None;
        }
        Some(format!("{base}.mp4"))
    } else {
        Some(format!("{stem}.mp4"))
    }
}

/// Build an independent single-clip `SavedProject` shifted to `timeline_start = 0.0`,
/// retaining the clip's exact source range, adjustments, output settings, and any
/// overlapping independent audio items clipped to the clip's span.
pub(super) fn build_single_clip_document(
    document: &SavedProject,
    clip_id: ClipId,
) -> Option<SavedProject> {
    let orig = document.clips.iter().find(|c| c.id == clip_id)?.clone();
    let orig_start = orig.timeline_start;
    let orig_end = orig.timeline_end();
    let shifted_clip = Clip {
        timeline_start: 0.0,
        ..orig.clone()
    };

    let mut metadata = document.metadata.clone();
    metadata.adjustments.retain(|id, _| *id == clip_id);
    if let Some(adj) = metadata.adjustments.get_mut(&clip_id) {
        adj.fade_in = adj.fade_in.min(shifted_clip.duration());
        adj.fade_out = adj.fade_out.min(shifted_clip.duration());
    }

    let mut sliced_audio = Vec::new();
    for item in &document.metadata.audio_items {
        let a_start = item.clip.timeline_start;
        let a_end = item.clip.timeline_end();
        let ov_start = a_start.max(orig_start);
        let ov_end = a_end.min(orig_end);
        if ov_end - ov_start <= 1e-4 {
            continue;
        }
        let trim_head = (ov_start - a_start).max(0.0);
        let trim_tail = (a_end - ov_end).max(0.0);
        let new_in = item.clip.source_in + trim_head;
        let new_out = (item.clip.source_out - trim_tail).max(new_in);
        if new_out - new_in <= 1e-4 {
            continue;
        }
        let mut copy = item.clone();
        copy.clip.source_in = new_in;
        copy.clip.source_out = new_out;
        copy.clip.timeline_start = (ov_start - orig_start).max(0.0);
        let dur = copy.clip.duration();
        copy.settings.fade_in = copy.settings.fade_in.min(dur);
        copy.settings.fade_out = copy.settings.fade_out.min(dur);
        sliced_audio.push(copy);
    }
    metadata.audio_items = sliced_audio;

    let candidate = SavedProject {
        version: metadata.schema_version(),
        application_version: env!("CARGO_PKG_VERSION").into(),
        clips: vec![shifted_clip],
        metadata,
    };
    candidate.validate().ok()?;
    Some(candidate)
}

impl EditorApp {
    pub(super) fn export_single_clip(&mut self, clip_id: ClipId) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let full = SavedProject::capture(&self.editor);
        let Some(document) = build_single_clip_document(&full, clip_id) else {
            self.fail("Could not prepare this clip for export");
            return;
        };
        let path = match platform_windows::choose_files(self.owner, true, false) {
            Ok(p) => p.into_iter().next(),
            Err(e) => {
                self.fail(e);
                None
            }
        };
        let Some(path) = path else { return };
        self.playing = false;
        self.busy = true;
        self.exporting = true;
        self.progress = 0.0;
        self.cancel = uncancelled();
        self.message = "Preparing clip export…".into();
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        self.jobs.push(std::thread::spawn(move || {
            let result = tools
                .export_adaptive(&document, &path, &cancel, |p| {
                    let _ = tx.send(Event::Progress(p.fraction, p.message));
                })
                .map(|gpu| (path, gpu))
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Exported(result));
        }));
    }

    pub(super) fn open_batch_export(&mut self) {
        if self.busy {
            return;
        }
        let base_name = sanitize_stem(&self.project_display_name());
        let base_name = if base_name.is_empty() {
            "Clip".to_owned()
        } else {
            base_name
        };
        let clips = self.editor.timeline().clips();
        if clips.is_empty() {
            return;
        }
        self.batch_export.items = clips
            .iter()
            .enumerate()
            .map(|(i, clip)| BatchExportItem {
                clip_id: clip.id,
                index: i + 1,
                selected: true,
                filename: format!("{base_name} - Clip {}", i + 1),
                duration: clip.duration(),
                range_label: format!("{} – {}", time(clip.source_in), time(clip.source_out)),
            })
            .collect();
        if self.batch_export.output_dir.is_none() {
            self.batch_export.output_dir = self
                .path
                .as_ref()
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .or_else(|| {
                    self.editor
                        .metadata()
                        .sources
                        .first()
                        .and_then(|s| Path::new(&s.path).parent().map(Path::to_path_buf))
                })
                .or_else(platform_windows::known_videos_directory);
        }
        self.batch_export.error = None;
        self.batch_export.open = true;
    }

    pub(super) fn batch_export_modal(&mut self, ctx: &egui::Context) {
        if !self.batch_export.open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.batch_export.open = false;
            return;
        }

        let mut close = false;
        let mut pick_folder = false;
        let mut start_export = false;

        let selected_count = self
            .batch_export
            .items
            .iter()
            .filter(|i| i.selected)
            .count();

        let modal = egui::Modal::new(egui::Id::new("batch-export-modal"))
            .frame(theme::modal_card_frame())
            .backdrop_color(Color32::from_black_alpha(175));
        let resp = modal.show(ctx, |ui| {
            ui.set_width(520.0);
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new("Export Clips Separately")
                            .font(FontId::new(
                                15.5,
                                egui::FontFamily::Name("ui-semibold".into()),
                            ))
                            .color(theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Each checked timeline clip exports as its own standalone MP4 using your current Export settings.",
                        )
                        .size(12.0)
                        .color(theme::SECONDARY),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    if theme::icon_button(
                        ui,
                        icons::Icon::Close,
                        "Close (Esc)",
                        theme::ButtonTone::Ghost,
                        26.0,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });

            // Output folder selector
            ui.label(
                egui::RichText::new("OUTPUT FOLDER")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            egui::Frame::new()
                .fill(theme::RAIL)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(egui::CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let folder_text = self
                            .batch_export
                            .output_dir
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| "Choose an output folder…".into());
                        let text_w = (ui.available_width() - 84.0).max(120.0);
                        let (bar_rect, bar_resp) =
                            ui.allocate_exact_size(Vec2::new(text_w, 24.0), Sense::hover());
                        let font = FontId::monospace(11.8);
                        let color = if self.batch_export.output_dir.is_some() {
                            theme::TEXT
                        } else {
                            theme::MUTED
                        };
                        let galley = ui.painter().layout_no_wrap(
                            folder_text.clone(),
                            font.clone(),
                            color,
                        );
                        let cap_y = theme::cap_center_y(ui, font);
                        let ppp = ui.pixels_per_point();
                        let pos = Pos2::new(
                            (bar_rect.left() * ppp).round() / ppp,
                            ((bar_rect.center().y - cap_y) * ppp).round() / ppp,
                        );
                        ui.painter().with_clip_rect(bar_rect).galley(pos, galley, color);
                        bar_resp.on_hover_text(&folder_text);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::studio_button(
                                ui,
                                theme::ButtonTone::Soft,
                                None,
                                None,
                                "Change…",
                                Vec2::new(76.0, 24.0),
                                24.0,
                            )
                            .clicked()
                            {
                                pick_folder = true;
                            }
                        });
                    });
                });

            // Per-clip filename list
            ui.label(
                egui::RichText::new("CLIPS")
                    .size(11.0)
                    .color(theme::MUTED),
            );
            let row_w = ui.available_width();
            egui::ScrollArea::vertical()
                .id_salt("batch-export-clips")
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.set_width(row_w);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for item in &mut self.batch_export.items {
                        egui::Frame::new()
                            .fill(theme::RAIL)
                            .stroke(Stroke::new(1.0, theme::BORDER))
                            .corner_radius(egui::CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width((row_w - 22.0).max(200.0));
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut item.selected, "");
                                    let meta_font = FontId::monospace(11.5);
                                    let meta_text =
                                        format!("#{} · {:.1}s", item.index, item.duration);
                                    let (meta_rect, meta_resp) = ui.allocate_exact_size(
                                        Vec2::new(82.0, 22.0),
                                        Sense::hover(),
                                    );
                                    let meta_galley = ui.painter().layout_no_wrap(
                                        meta_text,
                                        meta_font.clone(),
                                        theme::SECONDARY,
                                    );
                                    let meta_cap = theme::cap_center_y(ui, meta_font);
                                    let ppp = ui.pixels_per_point();
                                    ui.painter().with_clip_rect(meta_rect).galley(
                                        Pos2::new(
                                            (meta_rect.left() * ppp).round() / ppp,
                                            ((meta_rect.center().y - meta_cap) * ppp).round() / ppp,
                                        ),
                                        meta_galley,
                                        theme::SECONDARY,
                                    );
                                    meta_resp.on_hover_text(&item.range_label);

                                    let ext_w = 34.0;
                                    let field_w =
                                        (ui.available_width() - ext_w - ui.spacing().item_spacing.x)
                                            .max(120.0);
                                    ui.add_enabled(
                                        item.selected,
                                        egui::TextEdit::singleline(&mut item.filename)
                                            .desired_width(field_w)
                                            .hint_text("Filename"),
                                    );
                                    let ext_font = FontId::monospace(11.5);
                                    let (ext_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(ext_w, 22.0),
                                        Sense::hover(),
                                    );
                                    let ext_galley = ui.painter().layout_no_wrap(
                                        ".mp4".into(),
                                        ext_font.clone(),
                                        theme::MUTED,
                                    );
                                    let ext_cap = theme::cap_center_y(ui, ext_font);
                                    ui.painter().galley(
                                        Pos2::new(
                                            (ext_rect.left() * ppp).round() / ppp,
                                            ((ext_rect.center().y - ext_cap) * ppp).round() / ppp,
                                        ),
                                        ext_galley,
                                        theme::MUTED,
                                    );
                                });
                            });
                    }
                });

            if let Some(err) = &self.batch_export.error {
                ui.label(
                    egui::RichText::new(err)
                        .size(12.2)
                        .color(theme::SUGGEST_TEXT),
                );
            }

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let can_export =
                    selected_count > 0 && self.batch_export.output_dir.is_some() && !self.busy;
                let label = if selected_count == 1 {
                    "Export 1 clip".to_owned()
                } else {
                    format!("Export {selected_count} clips")
                };
                if ui
                    .add_enabled_ui(can_export, |ui| {
                        theme::studio_button(
                            ui,
                            theme::ButtonTone::Primary,
                            None,
                            Some(icons::Icon::Export),
                            &label,
                            Vec2::new(136.0, 32.0),
                            32.0,
                        )
                    })
                    .inner
                    .clicked()
                {
                    start_export = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::studio_button(
                        ui,
                        theme::ButtonTone::Ghost,
                        None,
                        None,
                        "Cancel",
                        Vec2::new(68.0, 32.0),
                        32.0,
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            });
        });
        theme::paint_top_specular(
            &ctx.layer_painter(resp.response.layer_id),
            resp.response.rect,
            14.0,
        );

        if pick_folder {
            match platform_windows::choose_folder(self.owner, "Select export folder") {
                Ok(Some(dir)) => {
                    self.batch_export.output_dir = Some(dir);
                    self.batch_export.error = None;
                }
                Ok(None) => {}
                Err(err) => {
                    self.batch_export.error = Some(format!("Could not open folder picker: {err}"));
                }
            }
        }

        if start_export {
            self.start_batch_export();
        }
        if close {
            self.batch_export.open = false;
        }
    }

    fn start_batch_export(&mut self) {
        let Some(tools) = self.tools.clone() else {
            return;
        };
        let Some(output_dir) = self.batch_export.output_dir.clone() else {
            self.batch_export.error = Some("Choose an output folder first.".into());
            return;
        };
        if !output_dir.is_dir() {
            self.batch_export.error = Some("The chosen output folder does not exist.".into());
            return;
        }

        let full = SavedProject::capture(&self.editor);
        let mut plan: Vec<(SavedProject, PathBuf, String)> = Vec::new();
        let mut seen_names = std::collections::BTreeSet::new();

        for item in &self.batch_export.items {
            if !item.selected {
                continue;
            }
            let Some(file_name) = normalize_mp4_name(&item.filename) else {
                self.batch_export.error =
                    Some(format!("Clip #{} needs a valid filename.", item.index));
                return;
            };
            let key = file_name.to_ascii_lowercase();
            if !seen_names.insert(key) {
                self.batch_export.error = Some(format!(
                    "Duplicate filename: {file_name}. Give each clip a unique name."
                ));
                return;
            }
            let Some(doc) = build_single_clip_document(&full, item.clip_id) else {
                self.batch_export.error = Some(format!(
                    "Clip #{} is no longer on the timeline.",
                    item.index
                ));
                return;
            };
            let dest = output_dir.join(&file_name);
            plan.push((doc, dest, file_name));
        }

        if plan.is_empty() {
            self.batch_export.error = Some("Select at least one clip to export.".into());
            return;
        }

        self.batch_export.open = false;
        self.batch_export.error = None;
        self.playing = false;
        self.busy = true;
        self.exporting = true;
        self.progress = 0.0;
        self.cancel = uncancelled();
        let total = plan.len();
        self.message = format!("Exporting clip 1 of {total}…");
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        self.jobs.push(std::thread::spawn(move || {
            let mut any_gpu = false;
            let mut result: Result<(usize, PathBuf, bool), String> = Ok((total, output_dir, false));
            for (idx, (doc, path, label)) in plan.into_iter().enumerate() {
                if cancel.load(Ordering::Acquire) {
                    result = Err("Export canceled".into());
                    break;
                }
                let base = idx as f64 / total as f64;
                let span = 1.0 / total as f64;
                let prefix = format!("Clip {}/{total} ({label})", idx + 1);
                match tools.export_adaptive(&doc, &path, &cancel, |p| {
                    let frac = (base + p.fraction.clamp(0.0, 1.0) * span).clamp(0.0, 1.0);
                    let _ = tx.send(Event::Progress(frac, format!("{prefix} · {}", p.message)));
                }) {
                    Ok(gpu) => {
                        any_gpu |= gpu;
                    }
                    Err(err) => {
                        result = Err(format!("{prefix}: {err}"));
                        break;
                    }
                }
            }
            if let Ok((count, dir, _)) = result {
                result = Ok((count, dir, any_gpu));
            }
            let _ = tx.send(Event::BatchExported(result));
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::FrameRate;

    #[test]
    fn single_clip_document_shifts_to_zero_and_slices_overlapping_audio() {
        let source = MediaSource {
            id: SourceId(1),
            path: "C:/clips/sample.mp4".into(),
            duration: 60.0,
            width: 1920,
            height: 1080,
            display_width: 1920.0,
            display_height: 1080.0,
            rotation: 0.0,
            sample_aspect_ratio: 1.0,
            rate: FrameRate::new(30, 1).unwrap(),
            codec: "h264".into(),
            video_stream: 0,
            audio: vec![AudioStream {
                index: 1,
                channels: 2,
                label: "Stereo".into(),
            }],
            transfer: "bt709".into(),
            primaries: "bt709".into(),
            matrix: "bt709".into(),
            range: "tv".into(),
            pixel_format: "yuv420p".into(),
            chroma_location: String::new(),
        };
        let mut metadata = ProjectMetadata {
            sources: vec![source],
            ..Default::default()
        };
        metadata.adjustments.insert(
            ClipId(2),
            ClipSettings {
                gain_db: -3.0,
                ..Default::default()
            },
        );
        metadata.audio_items.push(AudioItem {
            clip: Clip {
                id: ClipId(10),
                source: SourceId(1),
                source_in: 5.0,
                source_out: 25.0,
                timeline_start: 8.0,
            },
            settings: ClipSettings {
                gain_db: -6.0,
                ..Default::default()
            },
        });
        let doc = SavedProject {
            version: metadata.schema_version(),
            application_version: env!("CARGO_PKG_VERSION").into(),
            clips: vec![
                Clip {
                    id: ClipId(1),
                    source: SourceId(1),
                    source_in: 0.0,
                    source_out: 5.0,
                    timeline_start: 0.0,
                },
                Clip {
                    id: ClipId(2),
                    source: SourceId(1),
                    source_in: 20.0,
                    source_out: 30.0,
                    timeline_start: 10.0,
                },
            ],
            metadata,
        };

        let single = build_single_clip_document(&doc, ClipId(2)).expect("valid single clip doc");
        assert_eq!(single.clips.len(), 1);
        assert_eq!(single.clips[0].id, ClipId(2));
        assert!((single.clips[0].timeline_start - 0.0).abs() < 1e-6);
        assert!((single.clips[0].source_in - 20.0).abs() < 1e-6);
        assert!((single.clips[0].source_out - 30.0).abs() < 1e-6);
        assert_eq!(single.metadata.adjustments[&ClipId(2)].gain_db, -3.0);
        assert_eq!(single.metadata.audio_items.len(), 1);
        let audio = &single.metadata.audio_items[0];
        assert!((audio.clip.timeline_start - 0.0).abs() < 1e-6);
        assert!((audio.clip.source_in - 7.0).abs() < 1e-6);
        assert!((audio.clip.source_out - 17.0).abs() < 1e-6);
    }

    #[test]
    fn normalize_mp4_name_sanitizes_and_ensures_extension() {
        assert_eq!(normalize_mp4_name("Clutch 1"), Some("Clutch 1.mp4".into()));
        assert_eq!(
            normalize_mp4_name("Clutch:1?.MP4"),
            Some("Clutch_1_.mp4".into())
        );
        assert_eq!(normalize_mp4_name("   "), None);
        assert_eq!(normalize_mp4_name(".mp4"), None);
    }
}
