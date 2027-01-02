// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt("left_inspector_scroll")
            .show(ui, |ui| {
                self.inspector_body(ui);
            });
    }

    pub(super) fn inspector_body(&mut self, ui: &mut Ui) {
        let pack_thumb_keys = self.sync_pack_thumbnails();
        ui.add_space(8.0);
        ui.heading("Document");
        let Some(file) = &self.file else {
            ui.label("No flame open");
            return;
        };
        ui.add_space(6.0);
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        ui.label(egui::RichText::new(name).strong())
            .on_hover_text(file.path.display().to_string());
        let mode = Mode::for_document(&file.document);
        ui.colored_label(
            if mode == Mode::Ordinary { ACCENT } else { WARN },
            mode.label(),
        );
        if !mode.supported() {
            ui.small("Preview unavailable in this build");
        } else {
            ui.small(if mode == Mode::Ordinary {
                ORDINARY_PREVIEW_LABEL
            } else {
                SOLID_PREVIEW_LABEL
            });
            if self.cpu_no_denoising {
                ui.small("Per-job choice: known OPTIX metadata accepted");
            }
        }
        if file.dirty() {
            ui.colored_label(WARN, "Unsaved edits");
        }
        if file.document.layout() == Layout::Layered {
            ui.small(format!("{} layers", file.document.layer_count()));
        }
        let not_dragging = !self.is_dragging();
        let is_pack = file.document.is_pack();
        let pack_flames = file.document.pack_flames().to_vec();
        let active_flame_idx = file.document.active_flame_index();
        let mut pack_action: Option<PackAction> = None;
        if is_pack {
            ui.add_space(10.0);
            ui.separator();
            ui.heading(format!("Flame Pack ({})", pack_flames.len()));
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        not_dragging && pack_flames.len() < MAX_PACK_FLAMES,
                        egui::Button::new("Dup"),
                    )
                    .on_hover_text("Duplicate active flame in pack")
                    .clicked()
                {
                    pack_action = Some(PackAction::Duplicate);
                }
                if ui
                    .add_enabled(
                        not_dragging && active_flame_idx > 0,
                        egui::Button::new("Up"),
                    )
                    .on_hover_text("Move active flame earlier in pack")
                    .clicked()
                {
                    pack_action = Some(PackAction::Move(active_flame_idx, active_flame_idx - 1));
                }
                if ui
                    .add_enabled(
                        not_dragging && active_flame_idx + 1 < pack_flames.len(),
                        egui::Button::new("Down"),
                    )
                    .on_hover_text("Move active flame later in pack")
                    .clicked()
                {
                    pack_action = Some(PackAction::Move(active_flame_idx, active_flame_idx + 1));
                }
                if ui
                    .add_enabled(
                        not_dragging && pack_flames.len() > 1,
                        egui::Button::new("Del"),
                    )
                    .on_hover_text("Delete active flame (cannot delete last remaining flame)")
                    .clicked()
                {
                    pack_action = Some(PackAction::Delete(active_flame_idx));
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("pack_flame_list_scroll")
                .max_height(180.0)
                .show(ui, |ui| {
                    for (slot_idx, info) in pack_flames.iter().enumerate() {
                        let selected = info.index == active_flame_idx;
                        let title = info.name.as_deref().unwrap_or("Untitled");
                        let tag = match (info.solid, info.layout) {
                            (true, _) => " · Solid",
                            (false, Layout::Layered) => " · Layered",
                            (false, Layout::Ordinary) => "",
                        };
                        let label = format!("#{} · {title}{tag}", info.index + 1);
                        let thumb_key = pack_thumb_keys.get(slot_idx).copied();
                        ui.horizontal(|ui| {
                            let thumb_size = vec2(44.0, 33.0);
                            let (rect, thumb_resp) =
                                ui.allocate_exact_size(thumb_size, egui::Sense::click());
                            let border_color = if selected {
                                ACCENT
                            } else {
                                Color32::from_rgb(60, 72, 88)
                            };
                            ui.painter()
                                .rect_filled(rect, 3.0, Color32::from_rgb(16, 20, 27));
                            if let Some(key) = thumb_key {
                                if let Some(tex) = self.thumbnail_textures.get(&key) {
                                    ui.painter().image(
                                        tex.id(),
                                        rect.shrink(1.0),
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                } else if let Some(ThumbnailEntry::Failed(err)) =
                                    self.thumbnail_cache.peek(key)
                                {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "!",
                                        egui::FontId::monospace(12.0),
                                        WARN,
                                    );
                                    thumb_resp
                                        .clone()
                                        .on_hover_text(format!("Thumbnail unavailable: {err}"));
                                } else {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "…",
                                        egui::FontId::monospace(11.0),
                                        PALE,
                                    );
                                }
                            }
                            ui.painter().rect_stroke(
                                rect,
                                3.0,
                                Stroke::new(if selected { 1.5 } else { 1.0 }, border_color),
                                egui::StrokeKind::Inside,
                            );
                            let row_clicked = (thumb_resp.clicked() && not_dragging)
                                || ui
                                    .add_enabled(
                                        not_dragging,
                                        egui::Button::selectable(selected, label),
                                    )
                                    .clicked();
                            if row_clicked && !selected {
                                pack_action = Some(PackAction::Select(info.index));
                            }
                        });
                    }
                });
        } else {
            ui.add_space(4.0);
            if ui
                .add_enabled(not_dragging, egui::Button::new("+ Duplicate Flame"))
                .on_hover_text("Promote standalone flame into a multi-flame <flames> pack")
                .clicked()
            {
                pack_action = Some(PackAction::Duplicate);
            }
        }
        if let Some(action) = pack_action {
            // Defer execution until after `right_inspector` finishes the frame so any
            // focused numeric widget commits its text edit to the old flame first.
            self.pending_pack_action = Some(action);
        }
        let canvas_dragging = self.drag.is_some()
            || matches!(
                self.root_drag,
                Some((RootDragSource::Viewport(_) | RootDragSource::Wheel, _))
            );
        let active_drag_id = self.attr_drag.as_ref().map(|(wid, _)| *wid);
        let active_root_widget_id = self.root_drag.as_ref().and_then(|(src, _)| match src {
            RootDragSource::Widget(wid) => Some(*wid),
            RootDragSource::Viewport(_) | RootDragSource::Wheel => None,
        });
        let escape_pressed = self.escape_this_frame || ui.input(|i| i.key_pressed(Key::Escape));
        let doc_gen = self.doc_generation;
        let doc_rev = file.document.revision();
        let mut layer_action: Option<u8> = None;
        let mut layer_clicked: Option<usize> = None;
        enum LeftRootAction {
            Stage(egui::Id, RootScalarTarget, f64),
            Commit(egui::Id),
            Direct(RootScalarTarget, f64),
        }
        let mut left_root_actions: Vec<LeftRootAction> = Vec::new();
        if file.document.layout() == Layout::Layered {
            ui.add_space(10.0);
            ui.separator();
            ui.heading("Layers");
            let layers = file.document.layers().to_vec();
            let lc = layers.len();
            if lc > 0 {
                self.selected_layer = self.selected_layer.min(lc - 1);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        not_dragging && lc < rwildfire_flame_document::MAX_LAYERS,
                        egui::Button::new("+ Layer"),
                    )
                    .clicked()
                {
                    layer_action = Some(1);
                }
                if ui
                    .add_enabled(
                        not_dragging && lc > 0 && lc < rwildfire_flame_document::MAX_LAYERS,
                        egui::Button::new("Dup"),
                    )
                    .clicked()
                {
                    layer_action = Some(2);
                }
                if ui
                    .add_enabled(not_dragging && lc > 1, egui::Button::new("Del"))
                    .clicked()
                {
                    layer_action = Some(3);
                }
            });
            egui::ScrollArea::vertical()
                .id_salt("layer_list_scroll")
                .max_height(110.0)
                .show(ui, |ui| {
                    for info in &layers {
                        let selected = self.selected_layer == info.index;
                        let label = format!(
                            "Layer {} · w={:.2} d={:.2} ({})",
                            info.index, info.weight, info.density, info.xform_count
                        );
                        if ui
                            .add_enabled(not_dragging, egui::Button::selectable(selected, label))
                            .clicked()
                        {
                            layer_clicked = Some(info.index);
                        }
                    }
                });
            if let Some(sel_info) = layers.get(self.selected_layer) {
                egui::Grid::new(("layer_props_grid", doc_gen, sel_info.index))
                    .num_columns(2)
                    .spacing([6.0, 3.0])
                    .show(ui, |ui| {
                        for (lbl, key, target, cur) in [
                            (
                                "Weight",
                                "layer_weight",
                                RootScalarTarget::LayerWeight(sel_info.index),
                                sel_info.weight,
                            ),
                            (
                                "Density",
                                "layer_density",
                                RootScalarTarget::LayerDensity(sel_info.index),
                                sel_info.density,
                            ),
                        ] {
                            ui.small(lbl);
                            let wid = ui.make_persistent_id((
                                "left_root_prop",
                                doc_gen,
                                doc_rev,
                                sel_info.index,
                                key,
                            ));
                            let mut val =
                                self.root_drag
                                    .as_ref()
                                    .and_then(|(src, d)| match (src, d) {
                                        (
                                            RootDragSource::Widget(w),
                                            RootDrag::Scalar { value, .. },
                                        ) if *w == wid => Some(*value),
                                        _ => None,
                                    })
                                    .unwrap_or(cur);
                            let resp = ui
                                .push_id(("left_root_widget", doc_gen, sel_info.index, key), |ui| {
                                    ui.add_enabled(
                                        !canvas_dragging && active_drag_id.is_none(),
                                        egui::DragValue::new(&mut val)
                                            .range(0.0..=1.0)
                                            .clamp_existing_to_range(false)
                                            .speed(0.01)
                                            .update_while_editing(false)
                                            .max_decimals(3),
                                    )
                                })
                                .inner;
                            if active_root_widget_id == Some(wid) {
                                self.saw_active_root_widget_frame = true;
                            }
                            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                                if !escape_pressed && active_root_widget_id == Some(wid) {
                                    left_root_actions.push(LeftRootAction::Stage(wid, target, val));
                                    left_root_actions.push(LeftRootAction::Commit(wid));
                                }
                            } else if resp.dragged_by(egui::PointerButton::Primary) {
                                if !escape_pressed {
                                    left_root_actions.push(LeftRootAction::Stage(wid, target, val));
                                }
                            } else if resp.changed() && !escape_pressed && val != cur {
                                left_root_actions.push(LeftRootAction::Direct(target, val));
                            }
                            ui.end_row();
                        }
                    });
            }
        }
        if let Some(clicked_l) = layer_clicked {
            self.selected_layer = clicked_l;
            if let Some(file) = &self.file {
                self.selected = file
                    .document
                    .transforms()
                    .iter()
                    .find(|t| t.id().layer() == Some(clicked_l) && t.is_editable())
                    .or_else(|| {
                        file.document
                            .transforms()
                            .iter()
                            .find(|t| t.id().layer() == Some(clicked_l))
                    })
                    .or_else(|| file.document.final_transform(Some(clicked_l)))
                    .map(|t| t.id());
            }
            self.fit_axis_extent_for_selected();
        }
        match layer_action {
            Some(1) => self.add_layer_action(),
            Some(2) => self.duplicate_layer_action(self.selected_layer),
            Some(3) => self.delete_layer_action(self.selected_layer),
            _ => {}
        }
        for act in left_root_actions {
            match act {
                LeftRootAction::Stage(wid, target, val) => {
                    self.saw_active_root_widget_frame = true;
                    self.stage_root_scalar_drag(wid, target, val);
                }
                LeftRootAction::Commit(wid) => {
                    self.saw_active_root_widget_frame = true;
                    self.commit_root_drag(RootDragSource::Widget(wid));
                }
                LeftRootAction::Direct(target, val) => self.commit_root_scalar(target, val),
            }
        }

        let Some(file) = &self.file else { return };
        ui.add_space(10.0);
        ui.separator();
        ui.heading("Transforms");
        ui.small("Select a transform to edit its affine triangle, properties, and variations.");
        ui.add_space(4.0);
        let can_add = not_dragging
            && (file.document.layout() == Layout::Ordinary || file.document.layer_count() > 0);
        let selected_is_ordinary = self.selected.is_some_and(|id| !id.is_final());
        let can_delete = self.selected.is_some_and(|sel| {
            !sel.is_final()
                && file
                    .document
                    .transforms()
                    .iter()
                    .filter(|t| t.id().layer() == sel.layer())
                    .count()
                    > 1
        });
        let mut xform_action: Option<u8> = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_add, egui::Button::new("+ Add"))
                .on_hover_text("Append a new linear3D transform")
                .clicked()
            {
                xform_action = Some(1);
            }
            if ui
                .add_enabled(
                    not_dragging && selected_is_ordinary,
                    egui::Button::new("Dup"),
                )
                .on_hover_text("Duplicate selected ordinary transform verbatim")
                .clicked()
            {
                xform_action = Some(2);
            }
            if ui
                .add_enabled(not_dragging && can_delete, egui::Button::new("Del"))
                .on_hover_text(
                    "Delete selected transform (cannot delete the last remaining transform)",
                )
                .clicked()
            {
                xform_action = Some(3);
            }
        });
        ui.add_space(4.0);
        let transforms = file.document.transforms();
        if transforms.is_empty() {
            ui.label("No ordinary transforms");
        }
        let mut selection_changed = false;
        egui::ScrollArea::vertical()
            .id_salt("transform_list")
            .max_height(190.0)
            .show(ui, |ui| {
                for transform in transforms {
                    let id = transform.id();
                    let selected = self.selected == Some(id);
                    let w_txt = transform
                        .weight()
                        .map_or_else(String::new, |w| format!(" · w={w:.2}"));
                    let label = if transform.is_editable() {
                        format!("{id}{w_txt}")
                    } else {
                        format!("{id} · read only")
                    };
                    if ui
                        .add_enabled(
                            transform.is_editable() && not_dragging,
                            egui::Button::selectable(selected, label),
                        )
                        .clicked()
                    {
                        self.selected = Some(id);
                        if let Some(l) = id.layer() {
                            self.selected_layer = l;
                        }
                        self.show_guides = true;
                        selection_changed = true;
                    }
                }
            });

        // Final transform entries for the active container/layer (exposing all present <finalxform>s).
        let container_layer = match file.document.layout() {
            Layout::Ordinary => None,
            Layout::Layered => {
                let lc = file.document.layer_count();
                (lc > 0).then(|| self.selected_layer.min(lc - 1))
            }
        };
        let finals_in_container: Vec<(TransformId, bool)> = file
            .document
            .final_transforms()
            .iter()
            .filter(|t| t.id().layer() == container_layer)
            .map(|t| (t.id(), t.is_editable()))
            .collect();
        let mut add_final_clicked = false;
        let mut remove_final_id: Option<TransformId> = None;
        ui.add_space(4.0);
        if finals_in_container.is_empty() {
            if ui
                .add_enabled(can_add, egui::Button::new("+ Add Final"))
                .on_hover_text("Add a <finalxform> to the active flame/layer")
                .clicked()
            {
                add_final_clicked = true;
            }
        } else {
            for (fid, editable) in finals_in_container {
                ui.horizontal(|ui| {
                    let selected = self.selected == Some(fid);
                    let lbl = if editable {
                        fid.to_string()
                    } else {
                        format!("{fid} · no coefs")
                    };
                    if ui
                        .add_enabled(not_dragging, egui::Button::selectable(selected, lbl))
                        .clicked()
                    {
                        self.selected = Some(fid);
                        selection_changed = true;
                    }
                    if ui
                        .add_enabled(not_dragging, egui::Button::new("Del"))
                        .on_hover_text(format!("Remove {fid}"))
                        .clicked()
                    {
                        remove_final_id = Some(fid);
                    }
                });
            }
        }

        if selection_changed {
            self.fit_axis_extent_for_selected();
        }
        match xform_action {
            Some(1) => self.add_transform_action(),
            Some(2) => self.duplicate_selected_transform(),
            Some(3) => self.delete_selected_transform(),
            _ => {}
        }
        if add_final_clicked {
            self.add_final_transform_action();
        }
        if let Some(fid) = remove_final_id {
            self.remove_final_transform_by_id_action(fid);
        }
        ui.add_space(8.0);
        if ui
            .checkbox(&mut self.show_guides, "Show affine triangle canvas")
            .changed()
            && !self.show_guides
        {
            self.abort_drag();
        }
        if self.show_guides {
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut self.edit_post_on_canvas, "Edit post-affine on canvas")
                    .changed()
                {
                    self.abort_drag();
                    self.fit_axis_extent_for_selected();
                }
                if ui
                    .small_button("Fit")
                    .on_hover_text("Fit canvas guide bounds to selected transform")
                    .clicked()
                {
                    self.axis_extent = 1.5;
                    self.fit_axis_extent_for_selected();
                }
            });
        }
        let Some(file) = &self.file else { return };
        let diagnostics = file.document.diagnostics();
        if !diagnostics.is_empty() {
            ui.add_space(8.0);
            ui.collapsing(
                format!("Preservation notes ({})", diagnostics.len()),
                |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(140.0)
                        .show(ui, |ui| {
                            for entry in diagnostics {
                                match entry {
                                    Diagnostic::UnsupportedElement { path, name } => {
                                        ui.label(format!("Preserved {name} under {path}"))
                                    }
                                    Diagnostic::MissingCoefs { transform } => {
                                        ui.label(format!("{transform}: no coefs"))
                                    }
                                    Diagnostic::MalformedCoefs { transform, reason } => {
                                        ui.label(format!("{transform}: {reason}"))
                                    }
                                };
                            }
                        });
                },
            );
        }
    }
}
