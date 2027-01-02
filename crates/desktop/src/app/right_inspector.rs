// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn right_inspector(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.heading("Inspector");
        let Some(file) = &self.file else {
            ui.label("Open a flame to inspect transforms and scene settings.");
            let jobs = self.render_queue.jobs();
            if !jobs.is_empty() {
                ui.add_space(10.0);
                ui.separator();
                let queue_events = self.render_queue_section(ui, false, 0, false);
                self.apply_render_queue_ui_events(queue_events);
            }
            return;
        };
        let is_solid = file.document.is_solid();
        let is_pack = file.document.is_pack();
        let pack_count = file.document.pack_flames().len();
        let layout = file.document.layout();
        let active_flame_idx = file.document.active_flame_index();
        let doc_gen = self.doc_generation;
        let doc_rev = file.document.revision();
        let selected_id = self.selected;
        let selected_tf = selected_id.and_then(|id| {
            file.document.transform(id).map(|tf| {
                let chaos = (!id.is_final()).then(|| file.document.chaos_row(id));
                let has_raw_post = tf.attributes().iter().any(|a| a.name == "post");
                let has_raw_yz = tf.attributes().iter().any(|a| a.name == "yzCoefs");
                let has_raw_zx = tf.attributes().iter().any(|a| a.name == "zxCoefs");
                let has_raw_chaos = tf.attributes().iter().any(|a| a.name == "chaos");
                (
                    id,
                    tf.coefs(),
                    tf.post_coefs(),
                    tf.yz_coefs(),
                    tf.zx_coefs(),
                    (has_raw_post, has_raw_yz, has_raw_zx, has_raw_chaos),
                    tf.weight().unwrap_or(0.5),
                    tf.color().unwrap_or(0.0),
                    tf.symmetry().unwrap_or(0.0),
                    tf.opacity().unwrap_or(1.0),
                    tf.variations(),
                    chaos,
                )
            })
        });
        let cam = file.document.camera();
        let tone = file.document.tone();
        let palette_layer = match layout {
            Layout::Ordinary => None,
            Layout::Layered => {
                let lc = file.document.layer_count();
                (lc > 0).then(|| self.selected_layer.min(lc - 1))
            }
        };
        let palette_rgb = file.document.palette_rgb(palette_layer);
        let palette_rotatable = file
            .document
            .palette_rotatable(palette_layer)
            .map_err(|e| e.to_string());
        let solid_lighting = file.document.solid_lighting();

        // Maintain a crisp 256×1 NEAREST texture for the live palette gradient strip so
        // adjacent palette indices never blend or darken under anti-aliased tessellation.
        let palette_tex_id = palette_rgb.map(|rgb| {
            let needs_upload = self
                .palette_texture
                .as_ref()
                .is_none_or(|(cached, _)| *cached != rgb);
            if needs_upload {
                let mut pixels = Vec::with_capacity(256 * 3);
                for [r, g, b] in rgb {
                    pixels.extend_from_slice(&[r, g, b]);
                }
                let img = egui::ColorImage::from_rgb([256, 1], &pixels);
                let handle =
                    ui.ctx()
                        .load_texture("palette_strip", img, egui::TextureOptions::NEAREST);
                self.palette_texture = Some((rgb, handle));
            }
            self.palette_texture
                .as_ref()
                .expect("palette texture uploaded")
                .1
                .id()
        });

        enum InspectorAction {
            StageDrag(egui::Id, TransformId, String, f64),
            CommitDrag(egui::Id),
            CommitDirect(TransformId, String, f64),
            RemoveVar(TransformId, String),
            AddVar(TransformId, catalog::VariationSpec),
            AffineQuick(u8),
            SetPostCoefs(TransformId, [f64; 6]),
            ClearPostCoefs(TransformId),
            PostQuick(TransformId, u8),
            SetYzCoefs(TransformId, [f64; 6]),
            ClearYzCoefs(TransformId),
            SetZxCoefs(TransformId, [f64; 6]),
            ClearZxCoefs(TransformId),
            ResetChaosRow(TransformId),
            StageRootDrag(egui::Id, RootScalarTarget, f64),
            CommitRootDrag(egui::Id),
            CommitRootDirect(RootScalarTarget, f64),
            ResetCamera,
            SwitchSingleColorBg,
            RotatePalette(Option<usize>, i32),
            ReversePalette(Option<usize>),
            InvertPalette(Option<usize>),
            SmoothPalette(Option<usize>),
            ApplyPalettePreset(Option<usize>, PalettePreset),
            ApplyPaletteHsbc(Option<usize>, [f64; 4]),
            ApplyPaletteStops(Option<usize>, Vec<GradientStop>),
            SamplePaletteStops(Vec<GradientStop>),
            ImportPalette(Option<usize>),
            ExportPalette(Option<usize>),
            SolidShadowType(SolidShadowType),
            SolidAoEnabled(bool),
            SolidLightCast(usize, bool),
        }
        let mut actions: Vec<InspectorAction> = Vec::new();
        let canvas_dragging = self.drag.is_some()
            || matches!(
                self.root_drag,
                Some((RootDragSource::Viewport(_) | RootDragSource::Wheel, _))
            );
        let escape_pressed = self.escape_this_frame || ui.input(|i| i.key_pressed(Key::Escape));
        let primary_down = ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
        let mut saw_active_attr_widget = false;
        let mut saw_active_root_widget = false;

        let staged_val = |widget_id: egui::Id,
                          id: TransformId,
                          fallback: f64,
                          drag: &Option<(egui::Id, AttrDrag)>|
         -> f64 {
            drag.as_ref()
                .filter(|(wid, d)| *wid == widget_id && d.id == id)
                .map_or(fallback, |(_, d)| d.value)
        };
        let staged_root_val = |widget_id: egui::Id,
                               fallback: f64,
                               drag: &Option<(RootDragSource, RootDrag)>|
         -> f64 {
            drag.as_ref()
                .and_then(|(src, d)| match (src, d) {
                    (RootDragSource::Widget(wid), RootDrag::Scalar { value, .. })
                        if *wid == widget_id =>
                    {
                        Some(*value)
                    }
                    _ => None,
                })
                .unwrap_or(fallback)
        };

        let active_drag_id = self.attr_drag.as_ref().map(|(wid, _)| *wid);
        let active_root_widget_id = self.root_drag.as_ref().and_then(|(src, _)| match src {
            RootDragSource::Widget(wid) => Some(*wid),
            RootDragSource::Viewport(_) | RootDragSource::Wheel => None,
        });

        let is_any_dragging = self.is_dragging();
        let mut queue_events = RenderQueueUiEvents::default();

        egui::ScrollArea::vertical()
            .id_salt("right_inspector_scroll")
            .show(ui, |ui| {
                // === SECTION A: Selected Transform & Variations ===
                egui::CollapsingHeader::new(
                    egui::RichText::new("Transform & Variations")
                        .strong()
                        .color(PALE),
                )
                .default_open(true)
                .show(ui, |ui| {
                    if let Some((
                        id,
                        base_coefs,
                        post_coefs,
                        yz_coefs,
                        zx_coefs,
                        (has_raw_post, has_raw_yz, has_raw_zx, has_raw_chaos),
                        cur_weight,
                        cur_color,
                        cur_symmetry,
                        cur_opacity,
                        variations,
                        chaos_row,
                    )) = &selected_tf
                    {
                        let id = *id;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(id.to_string()).strong().color(ACCENT));
                            if id.is_final() {
                                ui.colored_label(PALE, "Final");
                            }
                            if is_solid {
                                ui.colored_label(WARN, "Solid 3D");
                            }
                        });
                        if id.is_final() {
                            ui.small(
                                "Note: finalxform defaults to color_type=\"NONE\" and ignores ordinary draw opacity in CPU preview.",
                            );
                        }
                        egui::Grid::new("xform_props_grid")
                            .num_columns(2)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                let props: Vec<(
                                    &str,
                                    &str,
                                    f64,
                                    std::ops::RangeInclusive<f64>,
                                    f64,
                                )> = if id.is_final() {
                                    vec![
                                        ("Color", "color", *cur_color, 0.0_f64..=1.0, 0.005),
                                        (
                                            "Color speed",
                                            "symmetry",
                                            *cur_symmetry,
                                            -1.0_f64..=1.0,
                                            0.01,
                                        ),
                                        ("Opacity", "opacity", *cur_opacity, 0.0_f64..=1.0, 0.01),
                                    ]
                                } else {
                                    vec![
                                        ("Weight", "weight", *cur_weight, 0.0_f64..=f64::MAX, 0.02),
                                        ("Color", "color", *cur_color, 0.0_f64..=1.0, 0.005),
                                        (
                                            "Color speed",
                                            "symmetry",
                                            *cur_symmetry,
                                            -1.0_f64..=1.0,
                                            0.01,
                                        ),
                                        ("Opacity", "opacity", *cur_opacity, 0.0_f64..=1.0, 0.01),
                                    ]
                                };
                                for (label, attr, cur, range, speed) in props {
                                    ui.label(label);
                                    let wid = ui.make_persistent_id((
                                        "xform_prop",
                                        doc_gen,
                                        doc_rev,
                                        id,
                                        attr,
                                    ));
                                    let mut val = staged_val(wid, id, cur, &self.attr_drag);
                                    let resp = ui
                                        .push_id(("prop_widget", doc_gen, id, attr), |ui| {
                                            ui.add_enabled(
                                                !canvas_dragging && active_root_widget_id.is_none(),
                                                egui::DragValue::new(&mut val)
                                                    .range(range)
                                                    .clamp_existing_to_range(false)
                                                    .update_while_editing(false)
                                                    .speed(speed)
                                                    .max_decimals_opt(None),
                                            )
                                        })
                                        .inner;
                                    if active_drag_id == Some(wid) {
                                        saw_active_attr_widget = true;
                                    }
                                    if resp.drag_stopped_by(egui::PointerButton::Primary) {
                                        if !escape_pressed && active_drag_id == Some(wid) {
                                            actions.push(InspectorAction::StageDrag(
                                                wid,
                                                id,
                                                attr.to_owned(),
                                                val,
                                            ));
                                            actions.push(InspectorAction::CommitDrag(wid));
                                        }
                                    } else if resp.dragged_by(egui::PointerButton::Primary) {
                                        if !escape_pressed {
                                            actions.push(InspectorAction::StageDrag(
                                                wid,
                                                id,
                                                attr.to_owned(),
                                                val,
                                            ));
                                        }
                                    } else if resp.changed() && !escape_pressed && val != cur {
                                        actions.push(InspectorAction::CommitDirect(
                                            id,
                                            attr.to_owned(),
                                            val,
                                        ));
                                    }
                                    ui.end_row();
                                }
                            });

                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Affine").strong().color(PALE));
                        if let Some(base) = *base_coefs {
                            let [a, b, c, d, e, f] = self
                                .drag
                                .as_ref()
                                .filter(|drag| drag.id == id && !drag.post)
                                .map_or(base, |drag| drag.effective_coefs(base));
                            ui.monospace(format!("O ({e:.3}, {f:.3})"));
                            ui.monospace(format!("X ({a:.3}, {b:.3})   Y ({c:.3}, {d:.3})"));
                            let enabled = !is_any_dragging;
                            ui.horizontal_wrapped(|ui| {
                                for (btn, code) in [
                                    ("-15°", 1u8),
                                    ("+15°", 2),
                                    ("0.9×", 3),
                                    ("1.1×", 4),
                                    ("Flip H", 5),
                                    ("Flip V", 6),
                                    ("Reset", 7),
                                ] {
                                    if ui.add_enabled(enabled, egui::Button::new(btn)).clicked() {
                                        actions.push(InspectorAction::AffineQuick(code));
                                    }
                                }
                            });
                        } else if id.is_final() {
                            ui.colored_label(WARN, "Missing or malformed coefs");
                            if ui
                                .add_enabled(
                                    !is_any_dragging,
                                    egui::Button::new("Set identity coefs"),
                                )
                                .clicked()
                            {
                                actions.push(InspectorAction::AffineQuick(7));
                            }
                        } else {
                            ui.small("Affine coefs read-only");
                        }

                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!("Variations ({})", variations.len()))
                                .strong()
                                .color(PALE),
                        );
                        if variations.is_empty() {
                            ui.small("No active variations");
                        }
                        for entry in variations {
                            let wid = ui.make_persistent_id((
                                "xform_var",
                                doc_gen,
                                doc_rev,
                                id,
                                &entry.name,
                            ));
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(&entry.name).strong());
                                let mut amt = staged_val(wid, id, entry.amount, &self.attr_drag);
                                let resp = ui
                                    .push_id(("var_widget", doc_gen, id, &entry.name), |ui| {
                                        ui.add_enabled(
                                            !canvas_dragging && active_root_widget_id.is_none(),
                                            egui::DragValue::new(&mut amt)
                                                .clamp_existing_to_range(false)
                                                .update_while_editing(false)
                                                .speed(0.01)
                                                .max_decimals_opt(None),
                                        )
                                    })
                                    .inner;
                                if active_drag_id == Some(wid) {
                                    saw_active_attr_widget = true;
                                }
                                if resp.drag_stopped_by(egui::PointerButton::Primary) {
                                    if !escape_pressed && active_drag_id == Some(wid) {
                                        actions.push(InspectorAction::StageDrag(
                                            wid,
                                            id,
                                            entry.name.clone(),
                                            amt,
                                        ));
                                        actions.push(InspectorAction::CommitDrag(wid));
                                    }
                                } else if resp.dragged_by(egui::PointerButton::Primary) {
                                    if !escape_pressed {
                                        actions.push(InspectorAction::StageDrag(
                                            wid,
                                            id,
                                            entry.name.clone(),
                                            amt,
                                        ));
                                    }
                                } else if resp.changed() && !escape_pressed && amt != entry.amount {
                                    actions.push(InspectorAction::CommitDirect(
                                        id,
                                        entry.name.clone(),
                                        amt,
                                    ));
                                }
                                if ui
                                    .add_enabled(!is_any_dragging, egui::Button::new("×"))
                                    .on_hover_text(format!(
                                        "Remove {} and its parameters",
                                        entry.name
                                    ))
                                    .clicked()
                                {
                                    actions
                                        .push(InspectorAction::RemoveVar(id, entry.name.clone()));
                                }
                            });
                            if !entry.params.is_empty() {
                                let prefix = format!("{}_", entry.name);
                                ui.indent(format!("params_{}", entry.name), |ui| {
                                    for (full_name, raw, numeric) in &entry.params {
                                        let short =
                                            full_name.strip_prefix(&prefix).unwrap_or(full_name);
                                        ui.horizontal(|ui| {
                                            ui.small(short);
                                            if full_name.ends_with("_fx_priority") {
                                                let cur_p = numeric.map_or(0, |v| v.round() as i32);
                                                for (plabel, pval) in
                                                    [("-1", -1), ("0", 0), ("1", 1)]
                                                {
                                                    if ui
                                                        .add_enabled(
                                                            !is_any_dragging,
                                                            egui::Button::selectable(
                                                                cur_p == pval,
                                                                plabel,
                                                            ),
                                                        )
                                                        .clicked()
                                                        && cur_p != pval
                                                    {
                                                        actions.push(
                                                            InspectorAction::CommitDirect(
                                                                id,
                                                                full_name.clone(),
                                                                f64::from(pval),
                                                            ),
                                                        );
                                                    }
                                                }
                                            } else if let Some(num) = *numeric {
                                                let pwid = ui.make_persistent_id((
                                                    "xform_param",
                                                    doc_gen,
                                                    doc_rev,
                                                    id,
                                                    full_name,
                                                ));
                                                let mut pval =
                                                    staged_val(pwid, id, num, &self.attr_drag);
                                                let presp = ui
                                                    .push_id(
                                                        ("param_widget", doc_gen, id, full_name),
                                                        |ui| {
                                                            ui.add_enabled(
                                                                !canvas_dragging
                                                                    && active_root_widget_id
                                                                        .is_none(),
                                                                egui::DragValue::new(&mut pval)
                                                                    .clamp_existing_to_range(false)
                                                                    .update_while_editing(false)
                                                                    .speed(0.02)
                                                                    .max_decimals_opt(None),
                                                            )
                                                        },
                                                    )
                                                    .inner;
                                                if active_drag_id == Some(pwid) {
                                                    saw_active_attr_widget = true;
                                                }
                                                if presp
                                                    .drag_stopped_by(egui::PointerButton::Primary)
                                                {
                                                    if !escape_pressed
                                                        && active_drag_id == Some(pwid)
                                                    {
                                                        actions.push(InspectorAction::StageDrag(
                                                            pwid,
                                                            id,
                                                            full_name.clone(),
                                                            pval,
                                                        ));
                                                        actions.push(InspectorAction::CommitDrag(
                                                            pwid,
                                                        ));
                                                    }
                                                } else if presp
                                                    .dragged_by(egui::PointerButton::Primary)
                                                {
                                                    if !escape_pressed {
                                                        actions.push(InspectorAction::StageDrag(
                                                            pwid,
                                                            id,
                                                            full_name.clone(),
                                                            pval,
                                                        ));
                                                    }
                                                } else if presp.changed()
                                                    && !escape_pressed
                                                    && pval != num
                                                {
                                                    actions.push(InspectorAction::CommitDirect(
                                                        id,
                                                        full_name.clone(),
                                                        pval,
                                                    ));
                                                }
                                            } else {
                                                ui.small(raw);
                                            }
                                        });
                                    }
                                });
                            }
                        }

                        ui.add_space(6.0);
                        let available_total = catalog::filter_variations("", is_solid).len();
                        ui.label(egui::RichText::new("Add variation").strong().color(PALE));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.variation_search)
                                .desired_width(f32::INFINITY)
                                .hint_text(format!("Search {available_total} variations…")),
                        );
                        let matches = catalog::filter_variations(&self.variation_search, is_solid);
                        egui::ScrollArea::vertical()
                            .id_salt("variation_picker")
                            .max_height(130.0)
                            .show(ui, |ui| {
                                for spec in matches {
                                    let active = variations.iter().any(|v| v.name == spec.name);
                                    ui.horizontal(|ui| {
                                        let btn_label = if active {
                                            format!("{} (active)", spec.name)
                                        } else {
                                            format!("+ {}", spec.name)
                                        };
                                        if ui
                                            .add_enabled(
                                                !active && !is_any_dragging,
                                                egui::Button::new(btn_label),
                                            )
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::AddVar(id, spec));
                                        }
                                    });
                                }
                            });

                        // === Post-Affine & 3D Planes ===
                        ui.add_space(6.0);
                        egui::CollapsingHeader::new(
                            egui::RichText::new("Post-Affine & 3D Planes")
                                .strong()
                                .color(PALE),
                        )
                        .id_salt(("post_3d_planes", doc_gen, id))
                        .default_open(
                            post_coefs.is_some()
                                || yz_coefs.is_some()
                                || zx_coefs.is_some()
                                || *has_raw_post
                                || *has_raw_yz
                                || *has_raw_zx,
                        )
                        .show(ui, |ui| {
                            let id_matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                            // Helper for one staged 6-tuple DragValue cell (single undo on release, Escape rollback).
                            let plane_cell = |ui: &mut Ui,
                                              actions: &mut Vec<InspectorAction>,
                                              saw_active_root_widget: &mut bool,
                                              key: &str,
                                              lbl: &str,
                                              target: RootScalarTarget,
                                              cur: f64| {
                                ui.horizontal(|ui| {
                                    ui.small(lbl);
                                    let wid = ui.make_persistent_id((
                                        "plane_cell",
                                        doc_gen,
                                        doc_rev,
                                        id,
                                        key,
                                    ));
                                    let mut val = staged_root_val(wid, cur, &self.root_drag);
                                    let resp = ui
                                        .push_id(("plane_widget", doc_gen, id, key), |ui| {
                                            ui.add_enabled(
                                                !canvas_dragging && active_drag_id.is_none(),
                                                egui::DragValue::new(&mut val)
                                                    .clamp_existing_to_range(false)
                                                    .speed(0.01)
                                                    .update_while_editing(false)
                                                    .max_decimals(4),
                                            )
                                        })
                                        .inner;
                                    if active_root_widget_id == Some(wid) {
                                        *saw_active_root_widget = true;
                                    }
                                    if resp.drag_stopped_by(egui::PointerButton::Primary) {
                                        if !escape_pressed && active_root_widget_id == Some(wid) {
                                            actions.push(InspectorAction::StageRootDrag(
                                                wid, target, val,
                                            ));
                                            actions.push(InspectorAction::CommitRootDrag(wid));
                                        }
                                    } else if resp.dragged_by(egui::PointerButton::Primary) {
                                        if !escape_pressed {
                                            actions.push(InspectorAction::StageRootDrag(
                                                wid, target, val,
                                            ));
                                        }
                                    } else if resp.changed() && !escape_pressed && val != cur {
                                        actions.push(InspectorAction::CommitRootDirect(target, val));
                                    }
                                });
                            };

                            // Post-affine (`post`)
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Post-Affine").strong());
                                if post_coefs.is_some() {
                                    ui.colored_label(WARN, "Active");
                                } else if *has_raw_post {
                                    ui.colored_label(WARN, "Malformed");
                                } else {
                                    ui.small("Identity");
                                }
                            });
                            if let Some(base_post) = post_coefs.or_else(|| {
                                self.drag
                                    .as_ref()
                                    .filter(|d| d.id == id && d.post)
                                    .map(|_| id_matrix)
                            }) {
                                let [pa, pb, pc, pd, pe, pf] = self
                                    .drag
                                    .as_ref()
                                    .filter(|d| d.id == id && d.post)
                                    .map_or(base_post, |d| d.effective_coefs(base_post));
                                if self.drag.as_ref().is_some_and(|d| d.id == id && d.post) {
                                    ui.monospace(format!("PO ({pe:.3}, {pf:.3})"));
                                    ui.monospace(format!(
                                        "PX ({pa:.3}, {pb:.3})  PY ({pc:.3}, {pd:.3})"
                                    ));
                                }
                            }
                            ui.horizontal_wrapped(|ui| {
                                if post_coefs.is_none() && !*has_raw_post {
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Enable"))
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::SetPostCoefs(id, id_matrix));
                                    }
                                } else if post_coefs.is_none() {
                                    if ui
                                        .add_enabled(
                                            !is_any_dragging,
                                            egui::Button::new("Repair (identity)"),
                                        )
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::SetPostCoefs(id, id_matrix));
                                    }
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Clear"))
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::ClearPostCoefs(id));
                                    }
                                } else {
                                    for (btn, code) in [
                                        ("-15°", 1u8),
                                        ("+15°", 2),
                                        ("0.9×", 3),
                                        ("1.1×", 4),
                                        ("Reset", 5),
                                    ] {
                                        if ui
                                            .add_enabled(!is_any_dragging, egui::Button::new(btn))
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::PostQuick(id, code));
                                        }
                                    }
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Clear"))
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::ClearPostCoefs(id));
                                    }
                                }
                            });
                            if let Some(cur_post) = *post_coefs {
                                egui::Grid::new(("post_coefs_grid", doc_gen, doc_rev, id))
                                    .num_columns(3)
                                    .spacing([4.0, 3.0])
                                    .show(ui, |ui| {
                                        for (idx, lbl) in [
                                            (0usize, "a"),
                                            (1, "b"),
                                            (4, "e"),
                                            (2, "c"),
                                            (3, "d"),
                                            (5, "f"),
                                        ] {
                                            plane_cell(
                                                ui,
                                                &mut actions,
                                                &mut saw_active_root_widget,
                                                &format!("post_{idx}"),
                                                lbl,
                                                RootScalarTarget::PostCoef(id, idx),
                                                cur_post[idx],
                                            );
                                            if idx == 4 || idx == 5 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                            }

                            // 3D YZ and ZX planes (`yzCoefs`, `zxCoefs`)
                            for (plane_label, plane_kind, cur_opt, has_raw) in [
                                ("YZ Plane (yzCoefs)", 0u8, *yz_coefs, *has_raw_yz),
                                ("ZX Plane (zxCoefs)", 1u8, *zx_coefs, *has_raw_zx),
                            ] {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(plane_label).strong());
                                    if cur_opt.is_some() {
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new("Clear"),
                                            )
                                            .clicked()
                                        {
                                            if plane_kind == 0 {
                                                actions.push(InspectorAction::ClearYzCoefs(id));
                                            } else {
                                                actions.push(InspectorAction::ClearZxCoefs(id));
                                            }
                                        }
                                    } else if has_raw {
                                        ui.colored_label(WARN, "Malformed");
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new("Repair"),
                                            )
                                            .clicked()
                                        {
                                            if plane_kind == 0 {
                                                actions.push(InspectorAction::SetYzCoefs(
                                                    id, id_matrix,
                                                ));
                                            } else {
                                                actions.push(InspectorAction::SetZxCoefs(
                                                    id, id_matrix,
                                                ));
                                            }
                                        }
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new("Clear"),
                                            )
                                            .clicked()
                                        {
                                            if plane_kind == 0 {
                                                actions.push(InspectorAction::ClearYzCoefs(id));
                                            } else {
                                                actions.push(InspectorAction::ClearZxCoefs(id));
                                            }
                                        }
                                    } else if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Enable"))
                                        .clicked()
                                    {
                                        if plane_kind == 0 {
                                            actions
                                                .push(InspectorAction::SetYzCoefs(id, id_matrix));
                                        } else {
                                            actions
                                                .push(InspectorAction::SetZxCoefs(id, id_matrix));
                                        }
                                    }
                                });
                                if let Some(cur_plane) = cur_opt {
                                    egui::Grid::new((
                                        "plane_coefs_grid",
                                        plane_kind,
                                        doc_gen,
                                        doc_rev,
                                        id,
                                    ))
                                    .num_columns(3)
                                    .spacing([4.0, 3.0])
                                    .show(ui, |ui| {
                                        for (idx, lbl) in [
                                            (0usize, "a"),
                                            (1, "b"),
                                            (4, "e"),
                                            (2, "c"),
                                            (3, "d"),
                                            (5, "f"),
                                        ] {
                                            let target = if plane_kind == 0 {
                                                RootScalarTarget::YzCoef(id, idx)
                                            } else {
                                                RootScalarTarget::ZxCoef(id, idx)
                                            };
                                            plane_cell(
                                                ui,
                                                &mut actions,
                                                &mut saw_active_root_widget,
                                                &format!("plane_{plane_kind}_{idx}"),
                                                lbl,
                                                target,
                                                cur_plane[idx],
                                            );
                                            if idx == 4 || idx == 5 {
                                                ui.end_row();
                                            }
                                        }
                                    });
                                }
                            }
                        });

                        // === Chaos Weights (ordinary xforms only) ===
                        if let Some(chaos_res) = chaos_row {
                            ui.add_space(6.0);
                            egui::CollapsingHeader::new(
                                egui::RichText::new("Chaos Weights").strong().color(PALE),
                            )
                            .id_salt(("chaos_weights", doc_gen, id))
                            .default_open(false)
                            .show(ui, |ui| {
                                if ui
                                    .add_enabled(
                                        !is_any_dragging && *has_raw_chaos,
                                        egui::Button::new("Reset / Clear chaos"),
                                    )
                                    .on_hover_text(
                                        "Remove chaos attribute to restore default all-1.0 weights",
                                    )
                                    .clicked()
                                {
                                    actions.push(InspectorAction::ResetChaosRow(id));
                                }
                                match chaos_res {
                                    Ok(row) => {
                                        egui::Grid::new(("chaos_grid", doc_gen, doc_rev, id))
                                            .num_columns(2)
                                            .spacing([8.0, 3.0])
                                            .show(ui, |ui| {
                                                for (to_idx, &w) in row.iter().enumerate() {
                                                    ui.small(format!("-> xform[{to_idx}]"));
                                                    let wid = ui.make_persistent_id((
                                                        "chaos_cell",
                                                        doc_gen,
                                                        doc_rev,
                                                        id,
                                                        to_idx,
                                                    ));
                                                    let target =
                                                        RootScalarTarget::ChaosWeight(id, to_idx);
                                                    let mut val =
                                                        staged_root_val(wid, w, &self.root_drag);
                                                    let resp = ui
                                                        .push_id(
                                                            ("chaos_widget", doc_gen, id, to_idx),
                                                            |ui| {
                                                                ui.add_enabled(
                                                                    !canvas_dragging
                                                                        && active_drag_id.is_none(),
                                                                    egui::DragValue::new(&mut val)
                                                                        .range(0.0..=f64::MAX)
                                                                        .clamp_existing_to_range(
                                                                            false,
                                                                        )
                                                                        .speed(0.05)
                                                                        .update_while_editing(false)
                                                                        .max_decimals(3),
                                                                )
                                                            },
                                                        )
                                                        .inner;
                                                    if active_root_widget_id == Some(wid) {
                                                        saw_active_root_widget = true;
                                                    }
                                                    if resp
                                                        .drag_stopped_by(egui::PointerButton::Primary)
                                                    {
                                                        if !escape_pressed
                                                            && active_root_widget_id == Some(wid)
                                                        {
                                                            actions.push(
                                                                InspectorAction::StageRootDrag(
                                                                    wid, target, val,
                                                                ),
                                                            );
                                                            actions.push(
                                                                InspectorAction::CommitRootDrag(
                                                                    wid,
                                                                ),
                                                            );
                                                        }
                                                    } else if resp
                                                        .dragged_by(egui::PointerButton::Primary)
                                                    {
                                                        if !escape_pressed {
                                                            actions.push(
                                                                InspectorAction::StageRootDrag(
                                                                    wid, target, val,
                                                                ),
                                                            );
                                                        }
                                                    } else if resp.changed()
                                                        && !escape_pressed
                                                        && val != w
                                                    {
                                                        actions.push(
                                                            InspectorAction::CommitRootDirect(
                                                                target, val,
                                                            ),
                                                        );
                                                    }
                                                    ui.end_row();
                                                }
                                            });
                                    }
                                    Err(err) => {
                                        ui.colored_label(WARN, format!("Chaos read-only: {err}"));
                                    }
                                }
                            });
                        }
                    } else {
                        ui.small("Select a transform to edit its properties and variations.");
                    }
                });

                // Helper to render a single root-level DragValue row inside a Grid.
                let root_drag_row = |ui: &mut Ui,
                                     actions: &mut Vec<InspectorAction>,
                                     saw_active_root_widget: &mut bool,
                                     label: &str,
                                     key: &str,
                                     target: RootScalarTarget,
                                     cur: f64,
                                     range: std::ops::RangeInclusive<f64>,
                                     speed: f64,
                                     enabled: bool| {
                    ui.label(label);
                    let wid = ui.make_persistent_id(("root_prop", doc_gen, doc_rev, key));
                    let mut val = staged_root_val(wid, cur, &self.root_drag);
                    let resp = ui
                        .push_id(("root_widget", doc_gen, key), |ui| {
                            ui.add_enabled(
                                enabled && !canvas_dragging && active_drag_id.is_none(),
                                egui::DragValue::new(&mut val)
                                    .range(range)
                                    .clamp_existing_to_range(false)
                                    .update_while_editing(false)
                                    .speed(speed)
                                    .max_decimals_opt(None),
                            )
                        })
                        .inner;
                    if active_root_widget_id == Some(wid) {
                        *saw_active_root_widget = true;
                    }
                    if resp.drag_stopped_by(egui::PointerButton::Primary) {
                        if !escape_pressed && active_root_widget_id == Some(wid) {
                            actions.push(InspectorAction::StageRootDrag(wid, target, val));
                            actions.push(InspectorAction::CommitRootDrag(wid));
                        }
                    } else if resp.dragged_by(egui::PointerButton::Primary) {
                        if !escape_pressed {
                            actions.push(InspectorAction::StageRootDrag(wid, target, val));
                        }
                    } else if resp.changed() && !escape_pressed && val != cur {
                        actions.push(InspectorAction::CommitRootDirect(target, val));
                    }
                    ui.end_row();
                };

                // === SECTION B: Camera ===
                ui.add_space(6.0);
                ui.separator();
                egui::CollapsingHeader::new(egui::RichText::new("Camera").strong().color(PALE))
                    .default_open(true)
                    .show(ui, |ui| {
                        let (eff_center, eff_scale, eff_yaw, eff_pitch) = match self.root_drag {
                            Some((_, RootDrag::Pan { current_center, .. })) => {
                                (current_center, cam.scale, cam.cam_yaw, cam.cam_pitch)
                            }
                            Some((
                                _,
                                RootDrag::Orbit {
                                    current_yaw,
                                    current_pitch,
                                    ..
                                },
                            )) => (cam.center, cam.scale, current_yaw, current_pitch),
                            Some((_, RootDrag::Zoom { current_scale, .. })) => {
                                (cam.center, current_scale, cam.cam_yaw, cam.cam_pitch)
                            }
                            _ => (cam.center, cam.scale, cam.cam_yaw, cam.cam_pitch),
                        };
                        egui::Grid::new("camera_grid")
                            .num_columns(2)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Center X",
                                    "center_x",
                                    RootScalarTarget::CenterX,
                                    eff_center[0],
                                    f64::MIN..=f64::MAX,
                                    0.01,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Center Y",
                                    "center_y",
                                    RootScalarTarget::CenterY,
                                    eff_center[1],
                                    f64::MIN..=f64::MAX,
                                    0.01,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Scale",
                                    "scale",
                                    RootScalarTarget::Scale,
                                    eff_scale,
                                    1.0e-12..=f64::MAX,
                                    0.5,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Rotate (°)",
                                    "rotate",
                                    RootScalarTarget::Rotate,
                                    cam.rotate,
                                    f64::MIN..=f64::MAX,
                                    0.5,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Pitch (°)",
                                    "cam_pitch",
                                    RootScalarTarget::CamPitchDeg,
                                    eff_pitch.to_degrees(),
                                    f64::MIN..=f64::MAX,
                                    0.5,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Yaw (°)",
                                    "cam_yaw",
                                    RootScalarTarget::CamYawDeg,
                                    eff_yaw.to_degrees(),
                                    f64::MIN..=f64::MAX,
                                    0.5,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Perspective",
                                    "cam_perspective",
                                    RootScalarTarget::CamPerspective,
                                    cam.cam_perspective,
                                    f64::MIN..=f64::MAX,
                                    0.005,
                                    true,
                                );
                            });
                        if ui
                            .add_enabled(
                                !is_any_dragging && self.initial_camera.is_some(),
                                egui::Button::new("Reset camera"),
                            )
                            .on_hover_text("Restore the camera settings opened from this file")
                            .clicked()
                        {
                            actions.push(InspectorAction::ResetCamera);
                        }
                    });

                // === SECTION C: Tone & Background ===
                ui.add_space(6.0);
                ui.separator();
                egui::CollapsingHeader::new(
                    egui::RichText::new("Tone & Color").strong().color(PALE),
                )
                .default_open(false)
                .show(ui, |ui| {
                    let single_color_bg = tone
                        .background_type
                        .as_deref()
                        .is_none_or(|t| t == "SINGLE_COLOR");
                    if is_solid {
                        ui.small("Solid mode uses Gamma, Saturation, and Background.");
                    }
                    egui::Grid::new("tone_grid")
                        .num_columns(2)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            if !is_solid {
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Brightness",
                                    "brightness",
                                    RootScalarTarget::Brightness,
                                    tone.brightness,
                                    0.0..=f64::MAX,
                                    0.05,
                                    true,
                                );
                            }
                            root_drag_row(
                                ui,
                                &mut actions,
                                &mut saw_active_root_widget,
                                "Gamma",
                                "gamma",
                                RootScalarTarget::Gamma,
                                tone.gamma,
                                if is_solid {
                                    1.0e-12..=f64::MAX
                                } else {
                                    0.0..=f64::MAX
                                },
                                0.05,
                                true,
                            );
                            if !is_solid {
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Threshold",
                                    "gamma_threshold",
                                    RootScalarTarget::GammaThreshold,
                                    tone.gamma_threshold,
                                    0.0..=f64::MAX,
                                    0.005,
                                    true,
                                );
                                root_drag_row(
                                    ui,
                                    &mut actions,
                                    &mut saw_active_root_widget,
                                    "Vibrancy",
                                    "vibrancy",
                                    RootScalarTarget::Vibrancy,
                                    tone.vibrancy,
                                    0.0..=1.0,
                                    0.01,
                                    true,
                                );
                            }
                            root_drag_row(
                                ui,
                                &mut actions,
                                &mut saw_active_root_widget,
                                "Saturation",
                                "saturation",
                                RootScalarTarget::Saturation,
                                tone.saturation,
                                0.0..=f64::MAX,
                                0.01,
                                true,
                            );
                            root_drag_row(
                                ui,
                                &mut actions,
                                &mut saw_active_root_widget,
                                "Background R",
                                "bg_r",
                                RootScalarTarget::BackgroundR,
                                tone.background[0],
                                0.0..=1.0,
                                0.005,
                                single_color_bg,
                            );
                            root_drag_row(
                                ui,
                                &mut actions,
                                &mut saw_active_root_widget,
                                "Background G",
                                "bg_g",
                                RootScalarTarget::BackgroundG,
                                tone.background[1],
                                0.0..=1.0,
                                0.005,
                                single_color_bg,
                            );
                            root_drag_row(
                                ui,
                                &mut actions,
                                &mut saw_active_root_widget,
                                "Background B",
                                "bg_b",
                                RootScalarTarget::BackgroundB,
                                tone.background[2],
                                0.0..=1.0,
                                0.005,
                                single_color_bg,
                            );
                        });
                    let swatch = Color32::from_rgb(
                        (tone.background[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                        (tone.background[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                        (tone.background[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                    );
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(36.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, swatch);
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            Stroke::new(1.0, PALE),
                            egui::StrokeKind::Inside,
                        );
                        if !single_color_bg {
                            if let Some(bg_type) = &tone.background_type {
                                ui.small(format!("Gradient ({bg_type})"));
                            }
                            if ui
                                .add_enabled(
                                    !is_any_dragging,
                                    egui::Button::new("Switch to single color"),
                                )
                                .clicked()
                            {
                                actions.push(InspectorAction::SwitchSingleColorBg);
                            }
                        }
                    });
                });

                // === SECTION D: Palette Studio ===
                ui.add_space(6.0);
                ui.separator();
                egui::CollapsingHeader::new(
                    egui::RichText::new("Palette Studio").strong().color(PALE),
                )
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(layer) = palette_layer {
                        ui.small(format!("Layer {layer} palette"));
                    }
                    if let (Some(rgb), Some(tex_id)) = (palette_rgb, palette_tex_id) {
                        let width = ui.available_width().max(128.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(width, 22.0), egui::Sense::hover());
                        let painter = ui.painter();
                        painter.image(
                            tex_id,
                            rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        painter.rect_stroke(
                            rect,
                            2.0,
                            Stroke::new(1.0, Color32::from_gray(90)),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(pos) = resp.hover_pos() {
                            let idx = (((pos.x - rect.left()) / rect.width().max(1.0)) * 256.0)
                                .floor()
                                .clamp(0.0, 255.0)
                                as usize;
                            let [r, g, b] = rgb[idx];
                            resp.on_hover_text(format!("Index {idx} · #{r:02X}{g:02X}{b:02X}"));
                        }
                        ui.add_space(4.0);
                        match &palette_rotatable {
                            Ok(()) => {
                                ui.horizontal(|ui| {
                                    ui.small("Shift:");
                                    for (lbl, delta) in [
                                        ("<< -16", -16),
                                        ("< -1", -1),
                                        ("+1 >", 1),
                                        ("+16 >>", 16),
                                    ] {
                                        if ui
                                            .add_enabled(!is_any_dragging, egui::Button::new(lbl))
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::RotatePalette(
                                                palette_layer,
                                                delta,
                                            ));
                                        }
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Reverse"))
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::ReversePalette(palette_layer));
                                    }
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Invert"))
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::InvertPalette(palette_layer));
                                    }
                                    if ui
                                        .add_enabled(!is_any_dragging, egui::Button::new("Smooth"))
                                        .on_hover_text("Circular 3-tap blur (1 pass)")
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::SmoothPalette(palette_layer));
                                    }
                                });

                                ui.add_space(4.0);
                                ui.small("Presets:");
                                ui.horizontal_wrapped(|ui| {
                                    for &preset in PalettePreset::ALL {
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new(preset.name()),
                                            )
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::ApplyPalettePreset(
                                                palette_layer,
                                                preset,
                                            ));
                                        }
                                    }
                                });

                                ui.add_space(4.0);
                                let draft_key = (active_flame_idx, palette_layer);
                                egui::CollapsingHeader::new(
                                    egui::RichText::new("HSBC Adjust").small().color(PALE),
                                )
                                .id_salt(("palette_hsbc", doc_gen, draft_key))
                                .default_open(false)
                                .show(ui, |ui| {
                                    let draft = self
                                        .palette_drafts
                                        .entry((active_flame_idx, palette_layer))
                                        .or_insert_with(|| PaletteDraft {
                                            hsbc: [0.0; 4],
                                            stops: sample_stops_from_rgb(&rgb, 4),
                                        });
                                    egui::Grid::new(("palette_hsbc_grid", doc_gen, draft_key))
                                        .num_columns(2)
                                        .spacing([8.0, 3.0])
                                        .show(ui, |ui| {
                                            ui.small("Hue (°)");
                                            ui.add(
                                                egui::DragValue::new(&mut draft.hsbc[0])
                                                    .range(-180.0..=180.0)
                                                    .speed(1.0)
                                                    .max_decimals(1),
                                            );
                                            ui.end_row();
                                            ui.small("Saturation");
                                            ui.add(
                                                egui::DragValue::new(&mut draft.hsbc[1])
                                                    .range(-1.0..=1.0)
                                                    .speed(0.01)
                                                    .max_decimals(2),
                                            );
                                            ui.end_row();
                                            ui.small("Brightness");
                                            ui.add(
                                                egui::DragValue::new(&mut draft.hsbc[2])
                                                    .range(-1.0..=1.0)
                                                    .speed(0.01)
                                                    .max_decimals(2),
                                            );
                                            ui.end_row();
                                            ui.small("Contrast");
                                            ui.add(
                                                egui::DragValue::new(&mut draft.hsbc[3])
                                                    .range(-1.0..=1.0)
                                                    .speed(0.01)
                                                    .max_decimals(2),
                                            );
                                            ui.end_row();
                                        });
                                    let cur_hsbc = draft.hsbc;
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new("Apply HSBC"),
                                            )
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::ApplyPaletteHsbc(
                                                palette_layer,
                                                cur_hsbc,
                                            ));
                                        }
                                        if ui.button("Reset").clicked() {
                                            draft.hsbc = [0.0; 4];
                                        }
                                    });
                                });

                                ui.add_space(4.0);
                                egui::CollapsingHeader::new(
                                    egui::RichText::new("Gradient Stops").small().color(PALE),
                                )
                                .id_salt(("palette_stops", doc_gen, draft_key))
                                .default_open(false)
                                .show(ui, |ui| {
                                    let stops_snapshot = self
                                        .palette_drafts
                                        .entry((active_flame_idx, palette_layer))
                                        .or_insert_with(|| PaletteDraft {
                                            hsbc: [0.0; 4],
                                            stops: sample_stops_from_rgb(&rgb, 4),
                                        })
                                        .stops
                                        .clone();
                                    if let Ok(preview_rgb) = gradient_from_stops(&stops_snapshot) {
                                        let needs_upload = self
                                            .stop_preview_texture
                                            .as_ref()
                                            .is_none_or(|(cached, _)| *cached != preview_rgb);
                                        if needs_upload {
                                            let mut pixels = Vec::with_capacity(256 * 3);
                                            for [r, g, b] in preview_rgb {
                                                pixels.extend_from_slice(&[r, g, b]);
                                            }
                                            let img = egui::ColorImage::from_rgb([256, 1], &pixels);
                                            let handle = ui.ctx().load_texture(
                                                "stop_gradient_strip",
                                                img,
                                                egui::TextureOptions::NEAREST,
                                            );
                                            self.stop_preview_texture = Some((preview_rgb, handle));
                                        }
                                        if let Some((_, handle)) = &self.stop_preview_texture {
                                            let w = ui.available_width().max(120.0);
                                            let (srect, _) = ui.allocate_exact_size(
                                                vec2(w, 16.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().image(
                                                handle.id(),
                                                srect,
                                                Rect::from_min_max(
                                                    pos2(0.0, 0.0),
                                                    pos2(1.0, 1.0),
                                                ),
                                                Color32::WHITE,
                                            );
                                            ui.painter().rect_stroke(
                                                srect,
                                                2.0,
                                                Stroke::new(1.0, Color32::from_gray(90)),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                    }
                                    let draft = self
                                        .palette_drafts
                                        .entry((active_flame_idx, palette_layer))
                                        .or_insert_with(|| PaletteDraft {
                                            hsbc: [0.0; 4],
                                            stops: sample_stops_from_rgb(&rgb, 4),
                                        });
                                    let mut remove_idx: Option<usize> = None;
                                    let stop_count = draft.stops.len();
                                    for (idx, stop) in draft.stops.iter_mut().enumerate() {
                                        ui.push_id(("grad_stop", doc_gen, draft_key, idx), |ui| {
                                            ui.horizontal(|ui| {
                                                ui.color_edit_button_srgb(&mut stop.rgb);
                                                ui.add(
                                                    egui::DragValue::new(&mut stop.position)
                                                        .range(0.0..=1.0)
                                                        .speed(0.01)
                                                        .max_decimals(2),
                                                );
                                                if ui
                                                    .add_enabled(
                                                        stop_count > 2,
                                                        egui::Button::new("×"),
                                                    )
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            });
                                        });
                                    }
                                    if let Some(rm) = remove_idx {
                                        if draft.stops.len() > 2 {
                                            draft.stops.remove(rm);
                                        }
                                    }
                                    let mut sampled_clicked = false;
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .add_enabled(
                                                draft.stops.len() < 8,
                                                egui::Button::new("+ Stop"),
                                            )
                                            .clicked()
                                        {
                                            let next_pos = next_gap_stop_position(&draft.stops);
                                            let idx =
                                                (next_pos * 255.0).round().clamp(0.0, 255.0) as usize;
                                            let col = gradient_from_stops(&draft.stops)
                                                .map_or([200, 200, 200], |g| g[idx]);
                                            draft.stops.push(GradientStop::new(next_pos, col));
                                        }
                                        if ui
                                            .button("Sample")
                                            .on_hover_text(
                                                "Sample 4 stops from the active flame palette",
                                            )
                                            .clicked()
                                        {
                                            sampled_clicked = true;
                                        }
                                        if ui
                                            .add_enabled(
                                                !is_any_dragging,
                                                egui::Button::new("Apply gradient"),
                                            )
                                            .clicked()
                                        {
                                            actions.push(InspectorAction::ApplyPaletteStops(
                                                palette_layer,
                                                draft.stops.clone(),
                                            ));
                                        }
                                    });
                                    if sampled_clicked {
                                        actions.push(InspectorAction::SamplePaletteStops(
                                            sample_stops_from_rgb(&rgb, 4),
                                        ));
                                    }
                                });

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            !is_any_dragging,
                                            egui::Button::new("Import .map/.ugr…"),
                                        )
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::ImportPalette(palette_layer));
                                    }
                                    if ui
                                        .add_enabled(
                                            !is_any_dragging,
                                            egui::Button::new("Export .map/.ugr…"),
                                        )
                                        .clicked()
                                    {
                                        actions.push(InspectorAction::ExportPalette(palette_layer));
                                    }
                                });
                            }
                            Err(reason) => {
                                ui.small(format!(
                                    "Display only (in-place palette editing unavailable: {reason})"
                                ));
                                if ui
                                    .add_enabled(
                                        !is_any_dragging,
                                        egui::Button::new("Export .map/.ugr…"),
                                    )
                                    .clicked()
                                {
                                    actions.push(InspectorAction::ExportPalette(palette_layer));
                                }
                            }
                        }
                    } else {
                        ui.small("No 256-entry RGB <palette> found.");
                    }
                });

                // === SECTION E: Solid Lighting (shown automatically for solid flames) ===
                if is_solid {
                    ui.add_space(6.0);
                    ui.separator();
                    egui::CollapsingHeader::new(
                        egui::RichText::new("Solid Lighting").strong().color(WARN),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        if let Some(sld) = &solid_lighting {
                            ui.horizontal(|ui| {
                                ui.label("Shadows:");
                                for (lbl, st) in [
                                    ("OFF", SolidShadowType::Off),
                                    ("FAST", SolidShadowType::Fast),
                                    ("SMOOTH", SolidShadowType::Smooth),
                                ] {
                                    if ui
                                        .add_enabled(
                                            !is_any_dragging,
                                            egui::Button::selectable(sld.shadow_type == st, lbl),
                                        )
                                        .clicked()
                                        && sld.shadow_type != st
                                    {
                                        actions.push(InspectorAction::SolidShadowType(st));
                                    }
                                }
                            });
                            let mut ao_en = sld.ao_enabled;
                            if ui
                                .add_enabled(
                                    !is_any_dragging,
                                    egui::Checkbox::new(&mut ao_en, "Ambient occlusion"),
                                )
                                .changed()
                            {
                                actions.push(InspectorAction::SolidAoEnabled(ao_en));
                            }
                            egui::Grid::new("solid_global_grid")
                                .num_columns(2)
                                .spacing([8.0, 4.0])
                                .show(ui, |ui| {
                                    root_drag_row(
                                        ui,
                                        &mut actions,
                                        &mut saw_active_root_widget,
                                        "AO intensity",
                                        "sld_ao_intensity",
                                        RootScalarTarget::SolidAoIntensity,
                                        sld.ao_intensity,
                                        0.0..=f64::MAX,
                                        0.01,
                                        sld.ao_enabled,
                                    );
                                    if sld.shadow_type == SolidShadowType::Smooth
                                        || sld.shadow_smooth_radius < 0.0
                                    {
                                        root_drag_row(
                                            ui,
                                            &mut actions,
                                            &mut saw_active_root_widget,
                                            "Smooth radius",
                                            "sld_smooth_radius",
                                            RootScalarTarget::SolidSmoothRadius,
                                            sld.shadow_smooth_radius,
                                            0.0..=f64::MAX,
                                            0.05,
                                            true,
                                        );
                                    }
                                });
                            if sld.explicit_light_count.is_none() {
                                ui.small("Using 2 default lights (editing materializes count=2)");
                            }
                            for light in &sld.lights {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("Light {}", light.index))
                                            .strong()
                                            .color(PALE),
                                    );
                                    let mut cast = light.cast_shadows;
                                    if ui
                                        .add_enabled(
                                            !is_any_dragging,
                                            egui::Checkbox::new(&mut cast, "Cast shadows"),
                                        )
                                        .changed()
                                    {
                                        actions.push(InspectorAction::SolidLightCast(
                                            light.index,
                                            cast,
                                        ));
                                    }
                                });
                                egui::Grid::new(("solid_light_grid", light.index))
                                    .num_columns(2)
                                    .spacing([8.0, 4.0])
                                    .show(ui, |ui| {
                                        root_drag_row(
                                            ui,
                                            &mut actions,
                                            &mut saw_active_root_widget,
                                            "Altitude (°)",
                                            &format!("sld_l_alt_{}", light.index),
                                            RootScalarTarget::SolidLightAltitude(light.index),
                                            light.altitude,
                                            f64::MIN..=f64::MAX,
                                            0.5,
                                            true,
                                        );
                                        root_drag_row(
                                            ui,
                                            &mut actions,
                                            &mut saw_active_root_widget,
                                            "Azimuth (°)",
                                            &format!("sld_l_az_{}", light.index),
                                            RootScalarTarget::SolidLightAzimuth(light.index),
                                            light.azimuth,
                                            f64::MIN..=f64::MAX,
                                            0.5,
                                            true,
                                        );
                                        root_drag_row(
                                            ui,
                                            &mut actions,
                                            &mut saw_active_root_widget,
                                            "Intensity",
                                            &format!("sld_l_int_{}", light.index),
                                            RootScalarTarget::SolidLightIntensity(light.index),
                                            light.intensity,
                                            0.0..=f64::MAX,
                                            0.02,
                                            true,
                                        );
                                    });
                            }
                        } else {
                            ui.small("Solid lighting attributes are non-canonical or malformed.");
                        }
                    });
                }

                // === SECTION F: Render Queue & Export Presets ===
                ui.add_space(6.0);
                ui.separator();
                queue_events = self.render_queue_section(ui, is_pack, pack_count, is_any_dragging);
            });

        let mut committed_or_staged_attr = false;
        let mut committed_or_staged_root = false;
        for action in actions {
            match action {
                InspectorAction::StageDrag(wid, id, attr, val) => {
                    committed_or_staged_attr = true;
                    self.stage_attr_drag(wid, id, &attr, val);
                }
                InspectorAction::CommitDrag(wid) => {
                    committed_or_staged_attr = true;
                    self.commit_attr_drag(wid);
                }
                InspectorAction::CommitDirect(id, attr, val) => {
                    self.commit_numeric_attr(id, &attr, val)
                }
                InspectorAction::RemoveVar(id, name) => self.remove_variation_action(id, &name),
                InspectorAction::AddVar(id, spec) => self.add_variation_spec(id, spec),
                InspectorAction::AffineQuick(1) => self.apply_selected_affine(|doc, tid| {
                    doc.rotate_affine(tid, quick_rotate_radians(false))
                }),
                InspectorAction::AffineQuick(2) => self.apply_selected_affine(|doc, tid| {
                    doc.rotate_affine(tid, quick_rotate_radians(true))
                }),
                InspectorAction::AffineQuick(3) => {
                    self.apply_selected_affine(|doc, tid| doc.scale_affine(tid, 0.9, 0.9))
                }
                InspectorAction::AffineQuick(4) => {
                    self.apply_selected_affine(|doc, tid| doc.scale_affine(tid, 1.1, 1.1))
                }
                InspectorAction::AffineQuick(5) => {
                    self.apply_selected_affine(|doc, tid| doc.scale_affine(tid, -1.0, 1.0))
                }
                InspectorAction::AffineQuick(6) => {
                    self.apply_selected_affine(|doc, tid| doc.scale_affine(tid, 1.0, -1.0))
                }
                InspectorAction::AffineQuick(7) => self.apply_selected_affine(|doc, tid| {
                    doc.set_coefs(tid, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
                }),
                InspectorAction::AffineQuick(_) => {}
                InspectorAction::SetPostCoefs(tid, coefs) => {
                    self.apply_root_edit("Post-affine edit", |doc| doc.set_post_coefs(tid, coefs));
                }
                InspectorAction::ClearPostCoefs(tid) => {
                    self.apply_root_edit("Clear post-affine", |doc| doc.clear_post_coefs(tid));
                }
                InspectorAction::PostQuick(tid, code) => {
                    self.apply_root_edit("Post-affine edit", |doc| match code {
                        1 => doc.rotate_post(tid, quick_rotate_radians(false)),
                        2 => doc.rotate_post(tid, quick_rotate_radians(true)),
                        3 => doc.scale_post(tid, 0.9, 0.9),
                        4 => doc.scale_post(tid, 1.1, 1.1),
                        5 => doc.set_post_coefs(tid, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
                        _ => Ok(false),
                    });
                }
                InspectorAction::SetYzCoefs(tid, coefs) => {
                    self.apply_root_edit("YZ plane edit", |doc| doc.set_yz_coefs(tid, coefs));
                }
                InspectorAction::ClearYzCoefs(tid) => {
                    self.apply_root_edit("Clear YZ plane", |doc| doc.clear_yz_coefs(tid));
                }
                InspectorAction::SetZxCoefs(tid, coefs) => {
                    self.apply_root_edit("ZX plane edit", |doc| doc.set_zx_coefs(tid, coefs));
                }
                InspectorAction::ClearZxCoefs(tid) => {
                    self.apply_root_edit("Clear ZX plane", |doc| doc.clear_zx_coefs(tid));
                }
                InspectorAction::ResetChaosRow(tid) => {
                    self.apply_root_edit("Reset chaos row", |doc| doc.clear_chaos_row(tid));
                }
                InspectorAction::StageRootDrag(wid, target, val) => {
                    committed_or_staged_root = true;
                    self.stage_root_scalar_drag(wid, target, val);
                }
                InspectorAction::CommitRootDrag(wid) => {
                    committed_or_staged_root = true;
                    self.commit_root_drag(RootDragSource::Widget(wid));
                }
                InspectorAction::CommitRootDirect(target, val) => {
                    self.commit_root_scalar(target, val)
                }
                InspectorAction::ResetCamera => {
                    if let Some(init) = self.initial_camera {
                        self.apply_root_edit("Camera reset", |doc| doc.set_camera(init));
                    }
                }
                InspectorAction::SwitchSingleColorBg => {
                    self.apply_root_edit("Background mode", |doc| {
                        doc.set_single_color_background_mode()
                    });
                }
                InspectorAction::RotatePalette(layer, delta) => {
                    self.apply_root_edit("Palette shift", |doc| doc.rotate_palette(layer, delta));
                }
                InspectorAction::ReversePalette(layer) => {
                    let rev0 = self.file.as_ref().map(|f| f.document.revision());
                    self.apply_root_edit("Reverse palette", |doc| doc.reverse_palette(layer));
                    if self.file.as_ref().map(|f| f.document.revision()) != rev0 {
                        self.palette_drafts.remove(&(active_flame_idx, layer));
                    }
                }
                InspectorAction::InvertPalette(layer) => {
                    let rev0 = self.file.as_ref().map(|f| f.document.revision());
                    self.apply_root_edit("Invert palette", |doc| doc.invert_palette(layer));
                    if self.file.as_ref().map(|f| f.document.revision()) != rev0 {
                        self.palette_drafts.remove(&(active_flame_idx, layer));
                    }
                }
                InspectorAction::SmoothPalette(layer) => {
                    let rev0 = self.file.as_ref().map(|f| f.document.revision());
                    self.apply_root_edit("Smooth palette", |doc| doc.smooth_palette(layer, 1));
                    if self.file.as_ref().map(|f| f.document.revision()) != rev0 {
                        self.palette_drafts.remove(&(active_flame_idx, layer));
                    }
                }
                InspectorAction::ApplyPalettePreset(layer, preset) => {
                    let rev0 = self.file.as_ref().map(|f| f.document.revision());
                    self.apply_root_edit(preset.name(), |doc| {
                        doc.apply_palette_preset(layer, preset)
                    });
                    if self.file.as_ref().map(|f| f.document.revision()) != rev0 {
                        self.palette_drafts.insert(
                            (active_flame_idx, layer),
                            PaletteDraft {
                                hsbc: [0.0; 4],
                                stops: preset.stops().to_vec(),
                            },
                        );
                    }
                }
                InspectorAction::ApplyPaletteHsbc(layer, [hue, sat, bright, contrast]) => {
                    let rev0 = self.file.as_ref().map(|f| f.document.revision());
                    self.apply_root_edit("Palette HSBC", |doc| {
                        doc.adjust_palette_hsbc(layer, hue, sat, bright, contrast)
                    });
                    if self.file.as_ref().map(|f| f.document.revision()) != rev0 {
                        self.palette_drafts.remove(&(active_flame_idx, layer));
                    }
                }
                InspectorAction::ApplyPaletteStops(layer, stops) => {
                    self.apply_root_edit("Apply gradient", |doc| {
                        doc.apply_palette_gradient(layer, &stops)
                    });
                }
                InspectorAction::SamplePaletteStops(stops) => {
                    self.palette_drafts.insert(
                        (active_flame_idx, palette_layer),
                        PaletteDraft {
                            hsbc: [0.0; 4],
                            stops,
                        },
                    );
                }
                InspectorAction::ImportPalette(layer) => {
                    self.import_palette_dialog(layer);
                }
                InspectorAction::ExportPalette(layer) => {
                    self.export_palette_dialog(layer);
                }
                InspectorAction::SolidShadowType(st) => {
                    self.apply_root_edit("Shadow mode", |doc| doc.set_solid_shadow_type(st));
                }
                InspectorAction::SolidAoEnabled(enabled) => {
                    self.apply_root_edit("Ambient occlusion", |doc| {
                        doc.set_solid_ao_enabled(enabled)
                    });
                }
                InspectorAction::SolidLightCast(idx, cast) => {
                    self.apply_root_edit("Light shadows", |doc| {
                        doc.set_solid_light_cast_shadows(idx, cast)
                    });
                }
            }
        }
        if self.attr_drag.is_some()
            && !committed_or_staged_attr
            && (!saw_active_attr_widget || !primary_down || escape_pressed)
        {
            self.abort_drag();
        }
        if matches!(self.root_drag, Some((RootDragSource::Widget(_), _)))
            && !committed_or_staged_root
            && (!(saw_active_root_widget || self.saw_active_root_widget_frame)
                || !primary_down
                || escape_pressed)
        {
            self.abort_drag();
        }
        // Apply Render Queue UI events AFTER buffered inspector actions have committed so any
        // same-frame focus-loss numeric edit is reflected in the enqueued snapshot.
        self.apply_render_queue_ui_events(queue_events);
    }

    fn apply_render_queue_ui_events(&mut self, ev: RenderQueueUiEvents) {
        if let Some(preset) = ev.selected_preset {
            self.apply_queue_preset(preset);
        }
        if ev.enqueue_active && !self.is_dragging() {
            if let Err(err) = self.enqueue_active_to_render_queue() {
                self.notice = Some((err, true));
            }
        }
        if ev.enqueue_all && !self.is_dragging() {
            if let Err(err) = self.enqueue_all_pack_to_render_queue() {
                self.notice = Some((err, true));
            }
        }
        if let Some(id) = ev.cancel_id {
            self.render_queue.cancel_job(id);
        }
        if let Some(id) = ev.retry_id {
            if let Err(err) = self.render_queue.retry_job(id) {
                self.notice = Some((err, true));
            }
        }
        if let Some(id) = ev.remove_id {
            self.render_queue.remove_job(id);
        }
        if ev.clear_finished {
            self.render_queue.clear_finished();
        }
    }

    pub(super) fn render_queue_section(
        &mut self,
        ui: &mut Ui,
        is_pack: bool,
        pack_count: usize,
        is_any_dragging: bool,
    ) -> RenderQueueUiEvents {
        let jobs = self.render_queue.jobs();
        let active_count = jobs.iter().filter(|j| j.status.is_active()).count();
        let finished_count = jobs.iter().filter(|j| j.status.is_finished()).count();
        let header_title = if active_count > 0 {
            format!("Render Queue ({active_count} active)")
        } else if !jobs.is_empty() {
            format!("Render Queue ({})", jobs.len())
        } else {
            "Render Queue".to_owned()
        };
        let mut ev = RenderQueueUiEvents::default();

        egui::CollapsingHeader::new(egui::RichText::new(header_title).strong().color(PALE))
            .id_salt("render_queue_section")
            .default_open(false)
            .show(ui, |ui| {
                if self.file.is_some() {
                    ui.small("Export preset");
                    ui.horizontal_wrapped(|ui| {
                        for preset in ExportPreset::ALL {
                            if ui
                                .selectable_label(self.queue_preset == preset, preset.label())
                                .clicked()
                            {
                                ev.selected_preset = Some(preset);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Out dir");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut self.queue_out_dir)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("output directory"),
                            )
                            .changed()
                        {
                            self.queue_out_dir_default = None;
                        }
                    });
                    let mut custom_edited = false;
                    ui.horizontal(|ui| {
                        ui.label("W");
                        custom_edited |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.queue_width)
                                    .desired_width(52.0),
                            )
                            .changed();
                        ui.label("H");
                        custom_edited |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.queue_height)
                                    .desired_width(52.0),
                            )
                            .changed();
                        ui.label("Q");
                        custom_edited |= ui
                            .add(
                                egui::TextEdit::singleline(&mut self.queue_quality)
                                    .desired_width(42.0),
                            )
                            .changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Threads");
                        ui.add(
                            egui::DragValue::new(&mut self.queue_threads)
                                .range(1..=MAX_RENDER_THREADS)
                                .speed(0.1),
                        );
                        if ui
                            .checkbox(&mut self.queue_rgba, "RGBA")
                            .on_hover_text(
                                "Transparent background PNG (ordinary flames only; solid flames require RGB)",
                            )
                            .changed()
                        {
                            custom_edited = true;
                        }
                    });
                    if custom_edited {
                        self.queue_preset = ExportPreset::Custom;
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !is_any_dragging,
                                egui::Button::new("+ Enqueue Active"),
                            )
                            .clicked()
                        {
                            ev.enqueue_active = true;
                        }
                        if is_pack
                            && ui
                                .add_enabled(
                                    !is_any_dragging,
                                    egui::Button::new(format!("+ Enqueue Pack ({pack_count})")),
                                )
                                .clicked()
                        {
                            ev.enqueue_all = true;
                        }
                    });
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.small(format!(
                        "{} total · {} active · {} finished",
                        jobs.len(),
                        active_count,
                        finished_count
                    ));
                    if finished_count > 0 && ui.small_button("Clear finished").clicked() {
                        ev.clear_finished = true;
                    }
                });
                if jobs.is_empty() {
                    ui.small("No queued renders.");
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("render_queue_jobs_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for job in &jobs {
                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("#{} {}", job.id, job.label))
                                                .strong()
                                                .color(PALE),
                                        );
                                        let mode_tag = if job.rgba { "RGBA" } else { "RGB" };
                                        ui.small(format!(
                                            "{}×{} q={} {}T {}",
                                            job.width, job.height, job.quality, job.threads, mode_tag
                                        ));
                                    });
                                    let file_name = job
                                        .destination
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy();
                                    ui.small(file_name.as_ref())
                                        .on_hover_text(job.destination.display().to_string());
                                    ui.horizontal(|ui| {
                                        match &job.status {
                                            QueueJobStatus::Queued => {
                                                ui.colored_label(PALE, "Queued");
                                                if ui.small_button("Cancel").clicked() {
                                                    ev.cancel_id = Some(job.id);
                                                }
                                            }
                                            QueueJobStatus::Running => {
                                                ui.spinner();
                                                ui.colored_label(ACCENT, "Rendering…");
                                                if ui.small_button("Cancel").clicked() {
                                                    ev.cancel_id = Some(job.id);
                                                }
                                            }
                                            QueueJobStatus::Committing => {
                                                ui.spinner();
                                                ui.colored_label(ACCENT, "Saving…");
                                            }
                                            QueueJobStatus::Completed { size, elapsed_ms } => {
                                                ui.colored_label(
                                                    ACCENT,
                                                    format!(
                                                        "Done {}×{} ({:.2}s)",
                                                        size[0],
                                                        size[1],
                                                        *elapsed_ms as f64 / 1000.0
                                                    ),
                                                );
                                                if ui.small_button("Remove").clicked() {
                                                    ev.remove_id = Some(job.id);
                                                }
                                            }
                                            QueueJobStatus::Cancelled => {
                                                ui.colored_label(WARN, "Cancelled");
                                                if ui.small_button("Retry").clicked() {
                                                    ev.retry_id = Some(job.id);
                                                }
                                                if ui.small_button("Remove").clicked() {
                                                    ev.remove_id = Some(job.id);
                                                }
                                            }
                                            QueueJobStatus::Failed(err) => {
                                                ui.colored_label(WARN, "Failed")
                                                    .on_hover_text(err.as_str());
                                                if ui.small_button("Retry").clicked() {
                                                    ev.retry_id = Some(job.id);
                                                }
                                                if ui.small_button("Remove").clicked() {
                                                    ev.remove_id = Some(job.id);
                                                }
                                            }
                                        }
                                    });
                                });
                            }
                        });
                }
            });
        ev
    }
}

#[derive(Default)]
pub(super) struct RenderQueueUiEvents {
    selected_preset: Option<ExportPreset>,
    enqueue_active: bool,
    enqueue_all: bool,
    cancel_id: Option<u64>,
    retry_id: Option<u64>,
    remove_id: Option<u64>,
    clear_finished: bool,
}
