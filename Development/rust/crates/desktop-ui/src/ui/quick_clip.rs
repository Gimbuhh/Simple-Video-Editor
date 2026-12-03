use super::*;

pub(super) struct QuickClipDialog {
    pub open: bool,
    pub detected_folder: Option<PathBuf>,
    pub custom_folder: Option<PathBuf>,
    pub auto_apply: bool,
    pub status: Option<String>,
}

impl Default for QuickClipDialog {
    fn default() -> Self {
        Self {
            open: false,
            detected_folder: None,
            custom_folder: None,
            auto_apply: true,
            status: None,
        }
    }
}

impl EditorApp {
    pub(super) fn open_quick_clip_setup(&mut self) {
        self.quick_clip.detected_folder = platform_windows::default_capture_directory();
        self.quick_clip.status = None;
        self.quick_clip.open = true;
    }

    pub(super) fn quick_clip_modal(&mut self, ctx: &egui::Context) {
        if !self.quick_clip.open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.quick_clip.open = false;
            return;
        }
        let mut close = false;
        let mut pick_folder = false;
        let mut create_shortcut = false;
        let mut copy_command = false;

        egui::Modal::new(egui::Id::new("quick-clip-setup")).show(ctx, |ui| {
            ui.set_max_width(500.0);
            ui.heading("Quick-clip / Stream Deck setup");
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Save an Instant Replay and have Simple Video Editor catch the new clip quietly in the background without leaving your game.",
                )
                .color(theme::SECONDARY),
            );
            theme::hairline(ui);

            ui.label(egui::RichText::new("Capture folder").strong());
            let folder_label = match (&self.quick_clip.custom_folder, &self.quick_clip.detected_folder) {
                (Some(custom), _) => format!("Custom: {}", custom.display()),
                (None, Some(detected)) => format!("Auto-detected: {}", detected.display()),
                (None, None) => "Auto-detect (Windows Videos / Shadowplay folder)".into(),
            };
            ui.label(egui::RichText::new(folder_label).color(theme::SECONDARY));
            ui.horizontal(|ui| {
                if ui
                    .add(theme::button("Choose folder…"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    pick_folder = true;
                }
                if self.quick_clip.custom_folder.is_some()
                    && ui
                        .add(theme::button("Use auto-detect"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    self.quick_clip.custom_folder = None;
                    self.quick_clip.status = None;
                }
            });

            ui.add_space(6.0);
            ui.label(egui::RichText::new("When a new clip is caught").strong());
            ui.radio_value(
                &mut self.quick_clip.auto_apply,
                true,
                "Auto-trim to suggested highlight (Ctrl+Z restores the full clip)",
            );
            ui.radio_value(
                &mut self.quick_clip.auto_apply,
                false,
                "Stage highlight overlay on the timeline for review",
            );

            theme::hairline(ui);
            ui.label(egui::RichText::new("Stream Deck Multi Action (2 steps)").strong());
            ui.label(
                egui::RichText::new(
                    "1. System → Hotkey: your Shadowplay Save Instant Replay shortcut (usually Alt+F10).",
                )
                .color(theme::SECONDARY),
            );
            ui.label(
                egui::RichText::new(
                    "2. System → Open: browse to the Desktop shortcut created below, or paste the copied command.",
                )
                .color(theme::SECONDARY),
            );
            ui.label(
                egui::RichText::new(
                    "Optional button icon: docs\\images\\stream-deck-icon.png",
                )
                .size(12.0)
                .color(theme::SECONDARY),
            );

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        theme::button(
                            egui::RichText::new("Create Desktop shortcut").color(Color32::WHITE),
                        )
                        .fill(theme::PRIMARY)
                        .stroke(Stroke::new(1.0, theme::PRIMARY_HOVER))
                        .frame(true),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    create_shortcut = true;
                }
                if ui
                    .add(theme::button("Copy command"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    copy_command = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(theme::button("Close"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        close = true;
                    }
                });
            });

            if let Some(status) = &self.quick_clip.status {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(status).color(theme::PRIMARY));
            }
        });

        if pick_folder {
            match platform_windows::choose_folder(self.owner, "Select capture recordings folder") {
                Ok(Some(folder)) => {
                    self.quick_clip.custom_folder = Some(folder);
                    self.quick_clip.status = None;
                }
                Ok(None) => {}
                Err(error) => {
                    self.quick_clip.status = Some(format!("Could not open folder picker: {error}"));
                }
            }
        }
        if create_shortcut {
            match (
                std::env::current_exe(),
                platform_windows::desktop_directory(),
            ) {
                (Ok(exe), Some(desktop)) => {
                    let shortcut_name = "Quick Clip - Simple Video Editor.lnk";
                    let shortcut_path = desktop.join(shortcut_name);
                    let arguments = crate::startup::quick_clip_arguments(
                        self.quick_clip.custom_folder.as_deref(),
                        self.quick_clip.auto_apply,
                    );
                    let working_dir = exe.parent().unwrap_or(desktop.as_path());
                    match platform_windows::create_shortcut(
                        &shortcut_path,
                        &exe,
                        &arguments,
                        working_dir,
                        "Catch the latest capture clip in the background with Simple Video Editor",
                    ) {
                        Ok(()) => {
                            self.quick_clip.status =
                                Some(format!("Created Desktop shortcut: {shortcut_name}"));
                        }
                        Err(error) => {
                            self.quick_clip.status =
                                Some(format!("Could not create shortcut: {error}"));
                        }
                    }
                }
                (Err(error), _) => {
                    self.quick_clip.status =
                        Some(format!("Could not locate the editor executable: {error}"));
                }
                (_, None) => {
                    self.quick_clip.status = Some("Could not locate your Desktop folder.".into());
                }
            }
        }
        if copy_command {
            match std::env::current_exe() {
                Ok(exe) => {
                    let command = crate::startup::quick_clip_command(
                        &exe,
                        self.quick_clip.custom_folder.as_deref(),
                        self.quick_clip.auto_apply,
                    );
                    ctx.copy_text(command);
                    self.quick_clip.status =
                        Some("Copied Stream Deck command to clipboard.".into());
                }
                Err(error) => {
                    self.quick_clip.status =
                        Some(format!("Could not locate the editor executable: {error}"));
                }
            }
        }
        if close {
            self.quick_clip.open = false;
        }
    }
}
