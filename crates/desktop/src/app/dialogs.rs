// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let dirty = self.dirty();
        let exporting = matches!(dialog, Dialog::ExportPreview(_));
        let preview_size = self.current_frame().map(|frame| frame.size);
        let response = egui::Modal::new(egui::Id::unique("file_action")).show(ctx, |ui| {
            ui.set_width(455.0);
            let mut close = false;
            let saving = matches!(dialog, Dialog::SaveCopy { .. });
            let then_create = match &dialog {
                Dialog::SaveCopy { then_create, .. } => *then_create,
                _ => None,
            };
            match &mut dialog {
                Dialog::Open(path)
                | Dialog::SaveCopy { path, .. }
                | Dialog::ExportPreview(path) => {
                    let heading = if exporting {
                        "Export preview PNG"
                    } else if saving {
                        "Save flame copy"
                    } else {
                        "Open flame"
                    };
                    ui.heading(heading);
                    if exporting {
                        ui.label(
                            "Writes the current ready CPU preview at preview size. \
This is not a full-resolution production render.",
                        );
                        if let Some([width, height]) = preview_size {
                            ui.monospace(format!("{width} x {height} px"));
                        } else {
                            ui.colored_label(
                                WARN,
                                "The ready preview changed; export the current preview again.",
                            );
                        }
                        ui.label("Choose a new path. Existing files are never overwritten.");
                    } else if saving {
                        ui.label("Choose a new path. Existing files are never overwritten.");
                    } else if dirty {
                        ui.colored_label(WARN, "Opening another file will discard unsaved edits.");
                    } else {
                        ui.label("Enter the path to a local flame file.");
                    }
                    ui.add_space(8.0);
                    let text = ui.add(
                        egui::TextEdit::singleline(path)
                            .desired_width(f32::INFINITY)
                            .hint_text("path/to/file.flame"),
                    );
                    if self.dialog_focus {
                        text.request_focus();
                        self.dialog_focus = false;
                    }
                    let accept = !path.is_empty() && (!exporting || preview_size.is_some());
                    let enter =
                        text.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        let action = if exporting {
                            "Export PNG"
                        } else if saving {
                            "Save copy"
                        } else if dirty {
                            "Discard edits and open"
                        } else {
                            "Open"
                        };
                        if ui.add_enabled(accept, egui::Button::new(action)).clicked()
                            || (accept && enter)
                        {
                            let path = PathBuf::from(path.as_str());
                            close = if exporting {
                                self.export_preview(path)
                            } else if saving {
                                let saved = self.save_copy(path);
                                if saved {
                                    if let Some(spec) = then_create {
                                        self.install_generated(spec);
                                    }
                                }
                                saved
                            } else {
                                self.open_path(path)
                            };
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::ExportHires {
                    path,
                    width,
                    height,
                    quality,
                } => {
                    ui.heading("Export hi-res PNG");
                    ui.label(format!(
                        "Renders in the background on {} CPU thread(s) and writes a new PNG without overwriting existing files.",
                        self.render_threads()
                    ));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Width");
                        ui.add(egui::TextEdit::singleline(width).desired_width(72.0));
                        ui.label("Height");
                        ui.add(egui::TextEdit::singleline(height).desired_width(72.0));
                        ui.label("Quality");
                        ui.add(egui::TextEdit::singleline(quality).desired_width(72.0));
                    });
                    ui.add_space(6.0);
                    let text = ui.add(
                        egui::TextEdit::singleline(path)
                            .desired_width(f32::INFINITY)
                            .hint_text("path/to/render.png"),
                    );
                    if self.dialog_focus {
                        text.request_focus();
                        self.dialog_focus = false;
                    }
                    let accept = !path.trim().is_empty();
                    let enter =
                        text.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(accept, egui::Button::new("Render & export PNG"))
                            .clicked()
                            || (accept && enter)
                        {
                            close = self.start_hires_export(
                                PathBuf::from(path.as_str()),
                                width.as_str(),
                                height.as_str(),
                                quality.as_str(),
                            );
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::NewFlame { seed_input } => {
                    ui.heading("New flame");
                    if dirty {
                        ui.colored_label(
                            WARN,
                            "Current document has unsaved edits; choosing a flame will ask to confirm.",
                        );
                    }
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Built-in templates").strong().color(PALE));
                    for &template in FlameTemplate::ALL {
                        let solid_tag = if template.is_solid() { " · Solid 3D" } else { "" };
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("{}{solid_tag}", template.name()))
                                .on_hover_text(template.description())
                                .clicked()
                            {
                                ctx.memory_mut(|mem| {
                                    if let Some(id) = mem.focused() {
                                        mem.surrender_focus(id);
                                    }
                                });
                                self.request_create(PendingCreate::Template(template));
                                close = true;
                            }
                            ui.small(template.description());
                        });
                    }
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(egui::RichText::new("Seeded random flame").strong().color(PALE));
                    ui.horizontal(|ui| {
                        ui.label("Seed:");
                        let seed_edit = ui.add(
                            egui::TextEdit::singleline(seed_input)
                                .desired_width(120.0)
                                .hint_text("1001"),
                        );
                        if self.dialog_focus {
                            seed_edit.request_focus();
                            self.dialog_focus = false;
                        }
                        let parsed_seed = seed_input.trim().parse::<u64>().ok();
                        if ui
                            .add_enabled(
                                parsed_seed.is_some(),
                                egui::Button::new("Random Ordinary"),
                            )
                            .clicked()
                        {
                            if let Some(seed) = parsed_seed {
                                ctx.memory_mut(|mem| {
                                    if let Some(id) = mem.focused() {
                                        mem.surrender_focus(id);
                                    }
                                });
                                self.request_create(PendingCreate::Random { seed, solid: false });
                                close = true;
                            }
                        }
                        if ui
                            .add_enabled(
                                parsed_seed.is_some(),
                                egui::Button::new("Random Solid 3D"),
                            )
                            .clicked()
                        {
                            if let Some(seed) = parsed_seed {
                                ctx.memory_mut(|mem| {
                                    if let Some(id) = mem.focused() {
                                        mem.surrender_focus(id);
                                    }
                                });
                                self.request_create(PendingCreate::Random { seed, solid: true });
                                close = true;
                            }
                        }
                    });
                    ui.add_space(8.0);
                    close |= ui.button("Cancel").clicked();
                }
                Dialog::ConfirmCreate(spec) => {
                    let spec = *spec;
                    ui.heading("Discard unsaved edits?");
                    ui.colored_label(
                        WARN,
                        format!("Creating {} will discard unsaved edits.", spec.label()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Discard edits and create").clicked() {
                            self.install_generated(spec);
                            close = true;
                        }
                        if ui.button("Save copy…").clicked() {
                            self.save_dialog_then(Some(spec));
                            close = true;
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::ImportPalette { path, layer } => {
                    let layer = *layer;
                    ui.heading("Import palette (.map / .ugr)");
                    ui.label("Enter the path to a Fractint .map or UltraFractal .ugr palette file.");
                    ui.add_space(6.0);
                    let text = ui.add(
                        egui::TextEdit::singleline(path)
                            .desired_width(f32::INFINITY)
                            .hint_text("path/to/palette.map or gradient.ugr"),
                    );
                    if self.dialog_focus {
                        text.request_focus();
                        self.dialog_focus = false;
                    }
                    let accept = !path.trim().is_empty();
                    let enter =
                        text.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(accept, egui::Button::new("Import palette"))
                            .clicked()
                            || (accept && enter)
                        {
                            close = self.import_palette_from_path(
                                PathBuf::from(path.trim()),
                                layer,
                            );
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::ExportPalette {
                    path,
                    format,
                    layer,
                } => {
                    let layer = *layer;
                    ui.heading("Export palette");
                    ui.label("Choose a new destination path. Existing files are never overwritten.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Format:");
                        for (lbl, fmt) in [
                            (".map (256 RGB)", PaletteExportFormat::Map),
                            (".ugr (UltraFractal)", PaletteExportFormat::Ugr),
                        ] {
                            if ui.selectable_label(*format == fmt, lbl).clicked() && *format != fmt
                            {
                                *format = fmt;
                                let p = PathBuf::from(path.as_str());
                                let updated = p.with_extension(fmt.extension());
                                *path = updated.to_string_lossy().into_owned();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    let text = ui.add(
                        egui::TextEdit::singleline(path)
                            .desired_width(f32::INFINITY)
                            .hint_text("path/to/palette.map"),
                    );
                    if self.dialog_focus {
                        text.request_focus();
                        self.dialog_focus = false;
                    }
                    let accept = !path.trim().is_empty();
                    let enter =
                        text.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                    let chosen_fmt = *format;
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(accept, egui::Button::new("Export palette"))
                            .clicked()
                            || (accept && enter)
                        {
                            close = self.export_palette_to_path(
                                PathBuf::from(path.trim()),
                                chosen_fmt,
                                layer,
                            );
                        }
                        close |= ui.button("Cancel").clicked();
                    });
                }
                Dialog::DropOpen(path) => {
                    ui.heading("Open dropped file?");
                    ui.colored_label(WARN, "Opening this file will discard unsaved edits.");
                    ui.label(path.display().to_string());
                    close = ui.button("Discard edits and open").clicked()
                        && self.open_path(path.clone());
                    close |= ui.button("Cancel").clicked();
                }
                Dialog::Close => {
                    ui.heading("Close without saving a copy?");
                    ui.label("Unsaved transform edits will be lost.");
                    ui.horizontal(|ui| {
                        if ui.button("Discard and close").clicked() {
                            self.close_allowed = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            close = true;
                        }
                        if ui.button("Save copy…").clicked() {
                            self.save_dialog();
                            close = true;
                        }
                        close |= ui.button("Keep editing").clicked();
                    });
                }
            }
            if let Some((message, true)) = &self.notice {
                ui.colored_label(WARN, message);
            }
            close
        });
        if !response.inner && !response.should_close() {
            self.dialog = Some(dialog);
        }
    }
}
