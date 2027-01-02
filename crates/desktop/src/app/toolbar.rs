// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn input(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if now.is_finite() && self.frame_time.is_none_or(|prev| now >= prev) {
            self.frame_time = Some(now);
        }
        self.escape_this_frame = false;
        self.saw_active_root_widget_frame = false;
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.dirty() && !self.close_allowed {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.abort_drag();
                self.notice = None;
                self.dialog = Some(Dialog::Close);
                return;
            }
            self.begin_shutdown();
        }
        if self.dialog.is_some() {
            return;
        }
        let drop = ctx.input(|i| {
            i.raw
                .dropped_files
                .first()
                .map(|file| file.path().to_path_buf())
        });
        if let Some(path) = drop {
            // Surrender any focused text/DragValue widget before switching documents so
            // uncommitted typed edits can never leak across documents.
            ctx.memory_mut(|mem| {
                if let Some(id) = mem.focused() {
                    mem.surrender_focus(id);
                }
            });
            if self.dirty() {
                self.abort_drag();
                self.notice = None;
                self.dialog = Some(Dialog::DropOpen(path));
                return;
            }
            self.open_path(path);
            return;
        }
        let wants_kb = ctx.egui_wants_keyboard_input();
        let raw_escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let (exact_cmd_only, exact_cmd_shift) = ctx.input(|i| {
            let m = i.modifiers;
            (
                m.command && !m.shift && !m.alt,
                m.command && m.shift && !m.alt,
            )
        });
        let [new_doc, open, save, redo_shift, redo_y, undo, escape] = ctx.input_mut(|input| {
            [
                exact_cmd_only && input.consume_key(Modifiers::COMMAND, Key::N),
                exact_cmd_only && input.consume_key(Modifiers::COMMAND, Key::O),
                exact_cmd_only && input.consume_key(Modifiers::COMMAND, Key::S),
                !wants_kb
                    && exact_cmd_shift
                    && input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
                !wants_kb && exact_cmd_only && input.consume_key(Modifiers::COMMAND, Key::Y),
                !wants_kb && exact_cmd_only && input.consume_key(Modifiers::COMMAND, Key::Z),
                input.consume_key(Modifiers::NONE, Key::Escape),
            ]
        });
        self.escape_this_frame = escape || raw_escape;
        if new_doc {
            self.new_flame_dialog();
            return;
        }
        if open {
            self.open_dialog();
            return;
        }
        if save {
            self.save_dialog();
            return;
        }
        if redo_shift || redo_y {
            self.flush_wheel_zoom();
            self.redo();
        } else if undo {
            self.flush_wheel_zoom();
            self.undo();
        }
        let focused = ctx.input(|input| input.focused);
        if !focused || (self.escape_this_frame && self.is_dragging()) {
            self.abort_drag();
        } else if self.escape_this_frame && self.status.active() && !ctx.egui_wants_keyboard_input()
        {
            self.cancel_preview();
        }
        // Keyboard affine nudges: require window focus, no active dialog/drag, no text input focus,
        // and exact supported modifier sets (rejecting Ctrl/Command+Arrow or stray modifier combos).
        if focused
            && self.dialog.is_none()
            && !self.is_dragging()
            && self.selected.is_some()
            && !ctx.egui_wants_keyboard_input()
        {
            let mods = ctx.input(|input| input.modifiers);
            let exact_none = mods.is_none();
            let exact_shift = mods == Modifiers::SHIFT;
            let exact_alt = mods == Modifiers::ALT;
            if exact_alt {
                let [left, right] = ctx.input_mut(|input| {
                    [
                        input.consume_key(Modifiers::ALT, Key::ArrowLeft),
                        input.consume_key(Modifiers::ALT, Key::ArrowRight),
                    ]
                });
                if left {
                    self.apply_selected_affine(|doc, id| doc.rotate_affine(id, KEY_ROTATE_RAD));
                } else if right {
                    self.apply_selected_affine(|doc, id| doc.rotate_affine(id, -KEY_ROTATE_RAD));
                }
            } else if exact_none || exact_shift {
                let step = if exact_shift {
                    KEY_NUDGE_LARGE
                } else {
                    KEY_NUDGE_STEP
                };
                let [left, right, up, down, shrink, grow] = ctx.input_mut(|input| {
                    [
                        input.consume_key(mods, Key::ArrowLeft),
                        input.consume_key(mods, Key::ArrowRight),
                        input.consume_key(mods, Key::ArrowUp),
                        input.consume_key(mods, Key::ArrowDown),
                        exact_none && input.consume_key(Modifiers::NONE, Key::OpenBracket),
                        exact_none && input.consume_key(Modifiers::NONE, Key::CloseBracket),
                    ]
                });
                if left {
                    self.apply_selected_affine(|doc, id| doc.translate(id, -step, 0.0));
                } else if right {
                    self.apply_selected_affine(|doc, id| doc.translate(id, step, 0.0));
                } else if up {
                    self.apply_selected_affine(|doc, id| doc.translate(id, 0.0, step));
                } else if down {
                    self.apply_selected_affine(|doc, id| doc.translate(id, 0.0, -step));
                } else if shrink {
                    self.apply_selected_affine(|doc, id| doc.scale_affine(id, 0.95, 0.95));
                } else if grow {
                    self.apply_selected_affine(|doc, id| doc.scale_affine(id, 1.05, 1.05));
                }
            }
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("RWildfire")
                    .size(21.0)
                    .strong()
                    .color(PALE),
            );
            ui.label(
                egui::RichText::new("DESKTOP  /  PROTOTYPE")
                    .small()
                    .color(ACCENT),
            );
            ui.separator();
            if ui.button("New…").on_hover_text("Ctrl+N · Templates & Random").clicked() {
                self.new_flame_dialog();
            }
            if ui.button("Open…").on_hover_text("Ctrl+O").clicked() {
                self.open_dialog();
            }
            if ui
                .add_enabled(self.file.is_some(), egui::Button::new("Save copy…"))
                .on_hover_text("Ctrl+S")
                .clicked()
            {
                self.save_dialog();
            }
            let can_mutate = self.file.is_some() && !self.is_dragging();
            let layered_palette_label = self.file.as_ref().and_then(|f| {
                (f.document.layout() == Layout::Layered && f.document.layer_count() > 0).then(|| {
                    let idx = self.selected_layer.min(f.document.layer_count() - 1);
                    idx + 1
                })
            });
            let mut mutate_req: Option<MutateKind> = None;
            ui.add_enabled_ui(can_mutate, |ui| {
                ui.menu_button("Mutate ▾", |ui| {
                    ui.horizontal(|ui| {
                        ui.small("Strength:");
                        ui.add(
                            egui::DragValue::new(&mut self.mutate_strength)
                                .range(0.05..=1.0)
                                .speed(0.01)
                                .max_decimals(2),
                        );
                    });
                    ui.separator();
                    if ui.button("Mutate Affines").clicked() {
                        mutate_req = Some(MutateKind::Affines);
                        ui.close();
                    }
                    if ui.button("Mutate Variations").clicked() {
                        mutate_req = Some(MutateKind::Variations);
                        ui.close();
                    }
                    let pal_btn = if let Some(n) = layered_palette_label {
                        format!("Mutate Palette (Layer {n})")
                    } else {
                        "Mutate Palette".to_owned()
                    };
                    if ui.button(pal_btn).clicked() {
                        mutate_req = Some(MutateKind::Palette);
                        ui.close();
                    }
                    let all_btn = if let Some(n) = layered_palette_label {
                        format!("Mutate All (all transforms + Layer {n} palette)")
                    } else {
                        "Mutate All".to_owned()
                    };
                    if ui.button(all_btn).clicked() {
                        mutate_req = Some(MutateKind::All);
                        ui.close();
                    }
                });
            });
            if let Some(kind) = mutate_req {
                self.mutate_action(kind);
            }
        let can_undo = !self.is_dragging()
            && self
                .file
                .as_ref()
                .is_some_and(|file| file.document.can_undo());
        if ui
            .add_enabled(can_undo, egui::Button::new("Undo"))
            .on_hover_text("Ctrl+Z")
            .clicked()
        {
            self.undo();
        }
        let can_redo = !self.is_dragging()
            && self
                .file
                .as_ref()
                .is_some_and(|file| file.document.can_redo());
            if ui
                .add_enabled(can_redo, egui::Button::new("Redo"))
                .on_hover_text("Ctrl+Y / Ctrl+Shift+Z")
                .clicked()
            {
                self.redo();
            }
            if ui
                .add_enabled(self.status.active(), egui::Button::new("Cancel preview"))
                .clicked()
            {
                self.cancel_preview();
            }
            if ui
                .add_enabled(
                    self.file.is_some() && !self.is_dragging(),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.request_final_preview();
            }
            let no_denoising = ui
                .add_enabled(
                    cfg!(target_os = "windows") && self.file.is_some() && !self.is_dragging(),
                    egui::Checkbox::new(&mut self.cpu_no_denoising, "CPU no-denoising · OPTIX"),
                )
                .on_hover_text(
                    "Render this job on the CPU without denoising. Known OPTIX metadata is accepted and ignored; the document bytes are unchanged. Unknown active denoiser settings still fail closed.",
                );
            if no_denoising.changed() {
                self.request_preview();
            }
            let parity_toggle = ui
                .add_enabled(
                    self.file.is_some() && !self.is_dragging(),
                    egui::Checkbox::new(&mut self.single_thread_parity, "1T parity"),
                )
                .on_hover_text(
                    "Pin CPU previews and hi-res exports to 1 thread for exact JWildfire 9.20 single-thread bit parity. Unchecked uses deterministic multi-threading.",
                );
            if parity_toggle.changed() {
                self.request_preview();
            }
        });
    }

    pub(super) fn footer(&self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            match &self.status {
                PreviewStatus::Idle => {
                    ui.small(format!("{PLATFORM} · Open a file to begin"));
                }
                PreviewStatus::Queued | PreviewStatus::Working => {
                    ui.spinner();
                    ui.label("Rendering preview…");
                }
                PreviewStatus::DraftLive => {
                    ui.colored_label(ACCENT, "Interactive draft · release to refine");
                }
                PreviewStatus::Refining => {
                    ui.spinner();
                    ui.colored_label(ACCENT, "Draft ready · refining preview…");
                }
                PreviewStatus::Ready => {
                    ui.colored_label(ACCENT, "Preview ready");
                    ui.small("preview-size PNG export · not a production render");
                }
                PreviewStatus::Cancelled => {
                    ui.label("Preview cancelled");
                }
                PreviewStatus::Unsupported(reason) => {
                    ui.colored_label(WARN, "Preview unavailable in this build");
                    ui.small(*reason);
                }
                PreviewStatus::Failed(error) => {
                    ui.colored_label(WARN, format!("Preview unavailable: {error}"));
                }
            }
            if self.texture.is_some() && !matches!(self.status, PreviewStatus::Ready) {
                ui.small("Showing last completed preview");
            }
            let active_queue_count = self
                .render_queue
                .jobs()
                .iter()
                .filter(|j| j.status.is_active())
                .count();
            if active_queue_count > 0 {
                ui.separator();
                ui.spinner();
                ui.colored_label(ACCENT, format!("Queue: {active_queue_count} active"));
            }
            if let Some((message, is_error)) = &self.notice {
                ui.separator();
                ui.colored_label(if *is_error { WARN } else { PALE }, message);
            }
        });
    }
}
