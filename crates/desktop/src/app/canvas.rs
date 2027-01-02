// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("PREVIEW").strong().color(PALE));
            if self.file.is_some() {
                if self.show_guides {
                    ui.small(
                        "Drag triangle: affine · Empty drag/scroll: pan/zoom · Alt/Mid: orbit",
                    );
                } else {
                    ui.small("Drag: pan · Scroll: zoom · Alt/Mid drag: orbit");
                }
                if let PreviewStatus::Ready = self.status {
                    if let Some(texture) = &self.texture {
                        let [w, h] = texture.resolution();
                        ui.colored_label(ACCENT, format!("{w} × {h} ready"));
                    }
                }
                let can_export = self.current_frame().is_some();
                if ui
                    .add_enabled(can_export, egui::Button::new("Export preview PNG…"))
                    .on_hover_text(
                        "Writes this preview at preview size; not a full production render",
                    )
                    .clicked()
                {
                    self.export_dialog();
                }
                let can_hires = !self.is_dragging()
                    && !self.exporting_hires
                    && self
                        .file
                        .as_ref()
                        .is_some_and(|file| Mode::for_document(&file.document).supported());
                if ui
                    .add_enabled(can_hires, egui::Button::new("Export hi-res PNG…"))
                    .on_hover_text(
                        "Renders a custom-size PNG in the background using the CPU renderer",
                    )
                    .clicked()
                {
                    self.export_hires_dialog();
                }
                if self.exporting_hires && ui.button("Cancel export").clicked() {
                    self.cancel_hires_export();
                }
            }
        });
        ui.add_space(5.0);
        let (response, painter) = ui.allocate_painter(
            ui.available_size().max(vec2(1.0, 1.0)),
            egui::Sense::click_and_drag(),
        );
        let panel = response.rect;
        let inner = panel.shrink(8.0);
        let center = inner.center();
        let scale = f64::from(inner.width().min(inner.height()).max(1.0)) / 2.0 / self.axis_extent;
        let map = |p: [f64; 2]| center + vec2((p[0] * scale) as f32, (-p[1] * scale) as f32);
        let edit_post = self.edit_post_on_canvas;
        let screen_triangles: Vec<(TransformId, [f64; 6], [[f32; 2]; 3])> = self
            .file
            .as_ref()
            .map(|file| {
                if edit_post {
                    let Some(sel_id) = self.selected else {
                        return Vec::new();
                    };
                    let Some(tf) = file.document.transform(sel_id) else {
                        return Vec::new();
                    };
                    let base = tf.post_coefs().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                    let coefs = self
                        .drag
                        .as_ref()
                        .filter(|drag| drag.id == sel_id && drag.post)
                        .map_or(base, |drag| drag.effective_coefs(base));
                    let [a, b, c, d, e, f] = coefs;
                    let o = map([e, f]);
                    let x = map([e + a, f + b]);
                    let y = map([e + c, f + d]);
                    let verts = [[o.x, o.y], [x.x, x.y], [y.x, y.y]];
                    if verts.iter().flatten().all(|v| v.is_finite()) {
                        vec![(sel_id, coefs, verts)]
                    } else {
                        Vec::new()
                    }
                } else {
                    file.document
                        .transforms()
                        .iter()
                        .chain(file.document.final_transforms().iter())
                        .filter_map(|transform| {
                            let base = transform.coefs()?;
                            let coefs = self
                                .drag
                                .as_ref()
                                .filter(|drag| drag.id == transform.id() && !drag.post)
                                .map_or(base, |drag| drag.effective_coefs(base));
                            let [a, b, c, d, e, f] = coefs;
                            let o = map([e, f]);
                            let x = map([e + a, f + b]);
                            let y = map([e + c, f + d]);
                            let verts = [[o.x, o.y], [x.x, x.y], [y.x, y.y]];
                            verts.iter().flatten().all(|v| v.is_finite()).then_some((
                                transform.id(),
                                coefs,
                                verts,
                            ))
                        })
                        .collect()
                }
            })
            .unwrap_or_default();

        // Viewport mouse-wheel zoom (`scale`) coalesced into a single undo gesture.
        // Read smooth-scroll delta BEFORE flushing the idle deadline so a frame stall > 220 ms
        // merges the remaining tail into the active gesture instead of splitting into two commits.
        let (scroll_y, has_raw_wheel) = ui.input(|input| {
            (
                input.smooth_scroll_delta.y,
                input
                    .raw
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. })),
            )
        });
        if self.suppress_wheel_tail
            && (has_raw_wheel
                || (ui.ctx().current_pass_index() == 0
                    && scroll_y == 0.0
                    && !ui.input(|i| i.is_scrolling())))
        {
            self.suppress_wheel_tail = false;
        }
        let wheel_active = matches!(self.root_drag, Some((RootDragSource::Wheel, _)));
        let wheel_eligible = !self.suppress_wheel_tail
            && response.hovered()
            && self.dialog.is_none()
            && self.drag.is_none()
            && self.attr_drag.is_none()
            && !matches!(
                self.root_drag,
                Some((RootDragSource::Viewport(_) | RootDragSource::Widget(_), _))
            )
            && self.file.is_some();
        let mut applied_wheel_this_frame = false;
        if wheel_eligible
            && scroll_y.is_finite()
            && (scroll_y.abs() > 0.5 || (wheel_active && scroll_y != 0.0))
        {
            if let Some((RootDragSource::Wheel, drag)) = &mut self.root_drag {
                if drag.apply_wheel_delta(scroll_y) {
                    self.wheel_commit_due = Some(self.now_time() + WHEEL_COMMIT_DELAY_SECS);
                    self.queue_throttled_draft();
                    applied_wheel_this_frame = true;
                }
            } else {
                let start_scale = self
                    .file
                    .as_ref()
                    .map_or(100.0, |f| f.document.camera().scale);
                let mut drag = RootDrag::new_zoom(start_scale);
                if drag.apply_wheel_delta(scroll_y) {
                    self.root_drag = Some((RootDragSource::Wheel, drag));
                    self.wheel_commit_due = Some(self.now_time() + WHEEL_COMMIT_DELAY_SECS);
                    self.queue_throttled_draft();
                    applied_wheel_this_frame = true;
                }
            }
        }

        // Flush coalesced wheel-zoom gesture once its idle window expires and no live delta applied.
        if !applied_wheel_this_frame {
            if let Some(due) = self.wheel_commit_due {
                let remaining = due - self.now_time();
                if !remaining.is_finite() || remaining <= 0.0 {
                    self.flush_wheel_zoom();
                } else {
                    ui.ctx()
                        .request_repaint_after(Duration::from_secs_f64(remaining));
                }
            }
        }

        let (pan_units_per_point, pan_roll_rad) = self
            .file
            .as_ref()
            .map(|file| {
                let cam = file.document.camera();
                let (native, displayed) = if let Some(texture) = &self.texture {
                    let native = texture.resolution_vec2();
                    let avail = inner.size();
                    let disp = native * (avail.x / native.x).min(avail.y / native.y);
                    (Some([native.x, native.y]), [disp.x, disp.y])
                } else {
                    (None, [inner.width(), inner.height()])
                };
                viewport_pan_mapping(
                    cam,
                    file.document.is_solid(),
                    native,
                    displayed,
                    inner.width().min(inner.height()),
                )
            })
            .unwrap_or((0.005, 0.0));

        if self.dialog.is_none() && self.attr_drag.is_none() && self.file.is_some() {
            let press = ui.input(|input| input.pointer.press_origin());
            let mods = ui.input(|input| input.modifiers);
            let pointer_gone = ui.input(|input| {
                input
                    .raw
                    .events
                    .iter()
                    .any(|e| matches!(e, egui::Event::PointerGone))
            });
            let click = response
                .clicked_by(egui::PointerButton::Primary)
                .then(|| response.interact_pointer_pos())
                .flatten();
            let start_primary = response
                .drag_started_by(egui::PointerButton::Primary)
                .then_some(press)
                .flatten();
            let start_middle = response
                .drag_started_by(egui::PointerButton::Middle)
                .then_some(press)
                .flatten();

            if start_primary.is_some() || start_middle.is_some() || click.is_some() {
                self.flush_wheel_zoom();
            }

            if let Some(pointer) = start_middle {
                if !self.is_dragging() {
                    if let Some(file) = &self.file {
                        let cam = file.document.camera();
                        self.root_drag = Some((
                            RootDragSource::Viewport(egui::PointerButton::Middle),
                            RootDrag::new_orbit(cam.cam_yaw, cam.cam_pitch, [pointer.x, pointer.y]),
                        ));
                    }
                }
            } else if let Some(pointer) = start_primary.or(click) {
                let mut hit_triangle = false;
                if self.show_guides && !self.is_dragging() {
                    let hit_input: Vec<(TransformId, [[f32; 2]; 3])> = screen_triangles
                        .iter()
                        .map(|&(id, _, verts)| (id, verts))
                        .collect();
                    if let Some(hit) = hit_test_triangles(
                        [pointer.x, pointer.y],
                        self.selected,
                        &hit_input,
                        HANDLE_HIT_RADIUS,
                    ) {
                        hit_triangle = true;
                        match hit {
                            CanvasHit::Select { id } | CanvasHit::Translate { id } => {
                                self.selected = Some(id);
                                if let Some(l) = id.layer() {
                                    self.selected_layer = l;
                                }
                                if start_primary.is_some() {
                                    if let Some(&(_, coefs, _)) =
                                        screen_triangles.iter().find(|&&(tid, _, _)| tid == id)
                                    {
                                        self.drag = Some(if edit_post {
                                            Drag::new_post_translate(
                                                id,
                                                coefs,
                                                [pointer.x, pointer.y],
                                                scale.recip(),
                                            )
                                        } else {
                                            Drag::new(
                                                id,
                                                [coefs[4], coefs[5]],
                                                [pointer.x, pointer.y],
                                                scale.recip(),
                                            )
                                        });
                                    }
                                }
                            }
                            CanvasHit::Vertex { id, vertex } => {
                                self.selected = Some(id);
                                if let Some(l) = id.layer() {
                                    self.selected_layer = l;
                                }
                                if start_primary.is_some() {
                                    if let Some(&(_, coefs, verts)) =
                                        screen_triangles.iter().find(|&&(tid, _, _)| tid == id)
                                    {
                                        let mut drag =
                                            if mods.shift && vertex != AffineVertex::Origin {
                                                Drag::new_rotate(
                                                    id,
                                                    coefs,
                                                    verts[0],
                                                    [pointer.x, pointer.y],
                                                    scale.recip(),
                                                )
                                            } else if mods.alt && vertex != AffineVertex::Origin {
                                                Drag::new_scale(
                                                    id,
                                                    coefs,
                                                    verts[0],
                                                    [pointer.x, pointer.y],
                                                    scale.recip(),
                                                )
                                                .unwrap_or_else(|| {
                                                    Drag::new_vertex(
                                                        id,
                                                        coefs,
                                                        vertex,
                                                        [pointer.x, pointer.y],
                                                        scale.recip(),
                                                    )
                                                })
                                            } else {
                                                Drag::new_vertex(
                                                    id,
                                                    coefs,
                                                    vertex,
                                                    [pointer.x, pointer.y],
                                                    scale.recip(),
                                                )
                                            };
                                        if edit_post {
                                            drag = drag.for_post();
                                        }
                                        self.drag = Some(drag);
                                    }
                                }
                            }
                        }
                    }
                }
                // Dragging empty canvas (or anywhere when triangle guides are hidden) pans/orbits camera.
                if !hit_triangle && start_primary.is_some() && !self.is_dragging() {
                    if let Some(file) = &self.file {
                        let cam = file.document.camera();
                        let root_drag = if mods.alt {
                            RootDrag::new_orbit(cam.cam_yaw, cam.cam_pitch, [pointer.x, pointer.y])
                        } else {
                            RootDrag::new_pan(
                                cam.center,
                                [pointer.x, pointer.y],
                                pan_units_per_point,
                                pan_roll_rad,
                            )
                        };
                        self.root_drag = Some((
                            RootDragSource::Viewport(egui::PointerButton::Primary),
                            root_drag,
                        ));
                    }
                }
            }
            let can_preview = self
                .file
                .as_ref()
                .is_some_and(|file| Mode::for_document(&file.document).supported());
            if let Some(drag) = &mut self.drag {
                let (primary_released, primary_down, release_pos, latest_pos) = ui.input(|input| {
                    let release_pos = input.raw.events.iter().rev().find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            ..
                        } => Some(*pos),
                        _ => None,
                    });
                    (
                        input.pointer.button_released(egui::PointerButton::Primary)
                            || release_pos.is_some(),
                        input.pointer.button_down(egui::PointerButton::Primary),
                        release_pos,
                        input.pointer.interact_pos(),
                    )
                });
                let stopped = !pointer_gone
                    && (response.drag_stopped_by(egui::PointerButton::Primary) || primary_released);
                let lost_capture = pointer_gone || (!stopped && !primary_down);
                let point = if stopped {
                    release_pos.or(latest_pos)
                } else {
                    response.interact_pointer_pos().or(latest_pos)
                };
                if let Some(point) = point {
                    if drag.move_to([point.x, point.y]) && !stopped && !lost_capture && can_preview
                    {
                        self.invalidate_ready();
                        if self.draft_due.is_none() {
                            self.draft_due = Some(self.now_time() + DRAFT_DELAY_SECS);
                        }
                        if !self.status.active() {
                            self.status = PreviewStatus::Queued;
                        }
                    }
                }
                if stopped {
                    self.finish_drag();
                } else if lost_capture {
                    self.abort_drag();
                }
            } else if let Some((RootDragSource::Viewport(btn), root_drag)) = &mut self.root_drag {
                let btn = *btn;
                let (btn_released, btn_down, release_pos, latest_pos) = ui.input(|input| {
                    let release_pos = input.raw.events.iter().rev().find_map(|event| match event {
                        egui::Event::PointerButton {
                            pos,
                            button,
                            pressed: false,
                            ..
                        } if *button == btn => Some(*pos),
                        _ => None,
                    });
                    (
                        input.pointer.button_released(btn) || release_pos.is_some(),
                        input.pointer.button_down(btn),
                        release_pos,
                        input.pointer.interact_pos(),
                    )
                });
                let stopped = !pointer_gone && (response.drag_stopped_by(btn) || btn_released);
                let lost_capture = pointer_gone || (!stopped && !btn_down);
                let point = if stopped {
                    release_pos.or(latest_pos)
                } else {
                    response.interact_pointer_pos().or(latest_pos)
                };
                if let Some(point) = point {
                    if root_drag.move_pointer([point.x, point.y])
                        && !stopped
                        && !lost_capture
                        && can_preview
                    {
                        self.invalidate_ready();
                        if self.draft_due.is_none() {
                            self.draft_due = Some(self.now_time() + DRAFT_DELAY_SECS);
                        }
                        if !self.status.active() {
                            self.status = PreviewStatus::Queued;
                        }
                    }
                }
                if stopped {
                    self.commit_root_drag(RootDragSource::Viewport(btn));
                } else if lost_capture {
                    self.abort_drag();
                }
            }
        }
        if let Some(due) = self.draft_due {
            let remaining = due - self.now_time();
            if !remaining.is_finite() || remaining <= 0.0 {
                self.draft_due = None;
                self.submit_preview(PreviewStage::Draft);
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(remaining));
            }
        }
        if let Some(result) = self.export_worker.take() {
            self.apply_hires_outcome(result);
            ui.ctx().request_repaint();
        }
        if let Some(result) = self.worker.take() {
            match result {
                Ok(frame) => {
                    let stage = frame.stage;
                    let image = egui::ColorImage::from_rgb(frame.size, &frame.rgb);
                    self.texture = Some(ui.ctx().load_texture(
                        "flame preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                    if stage == PreviewStage::Draft {
                        self.displayed_draft_xml = self.pending_draft_xml.take();
                        self.ready = None;
                        if should_refine_after_frame(stage, self.is_dragging()) {
                            // Stage 1 draft finished on idle document: refine to crisp Final preview.
                            self.submit_preview(PreviewStage::Final);
                        } else {
                            self.status = PreviewStatus::DraftLive;
                        }
                    } else {
                        self.displayed_draft_xml = None;
                        self.ready = Some(ReadyPreview::new(self.revision, frame));
                        self.status = PreviewStatus::Ready;
                    }
                }
                Err(error) => {
                    self.pending_draft_xml = None;
                    self.ready = None;
                    self.status = PreviewStatus::Failed(error);
                }
            }
            ui.ctx().request_repaint();
        }
        painter.rect_filled(panel, 7.0, Color32::from_rgb(16, 20, 27));
        if let Some(texture) = &self.texture {
            let native = texture.resolution_vec2();
            let available = inner.size();
            let size = native * (available.x / native.x).min(available.y / native.y);
            let tint = if matches!(
                self.status,
                PreviewStatus::Ready | PreviewStatus::Refining | PreviewStatus::DraftLive
            ) {
                Color32::WHITE
            } else {
                Color32::from_gray(125)
            };
            painter.image(
                texture.id(),
                Rect::from_center_size(center, size),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                tint,
            );
        } else if self.file.is_none() {
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "Open or drop a .flame file, or click New… (Ctrl+N)",
                egui::FontId::proportional(25.0),
                PALE,
            );
        }
        if self.show_guides && !screen_triangles.is_empty() {
            let guides = painter.with_clip_rect(inner);
            let axis = Stroke::new(1.0, Color32::from_rgba_unmultiplied(161, 206, 232, 64));
            guides.hline(inner.x_range(), center.y, axis);
            guides.vline(center.x, inner.y_range(), axis);
            for active in [false, true] {
                for &(_id, _, [o_xy, x_xy, y_xy]) in screen_triangles
                    .iter()
                    .filter(|&&(id, _, _)| (self.selected == Some(id)) == active)
                {
                    let o = Pos2::new(o_xy[0], o_xy[1]);
                    let x = Pos2::new(x_xy[0], x_xy[1]);
                    let y = Pos2::new(y_xy[0], y_xy[1]);
                    let centroid = Pos2::new((o.x + x.x + y.x) / 3.0, (o.y + x.y + y.y) / 3.0);
                    if active {
                        let fill = if edit_post {
                            Color32::from_rgba_unmultiplied(245, 194, 96, 36)
                        } else {
                            Color32::from_rgba_unmultiplied(112, 225, 222, 28)
                        };
                        let origin_col = if edit_post { WARN } else { ACCENT };
                        guides.add(egui::Shape::convex_polygon(
                            vec![o, x, y],
                            fill,
                            Stroke::NONE,
                        ));
                        guides.line_segment([x, y], Stroke::new(1.25, PALE));
                        guides.line_segment([o, x], Stroke::new(2.0, X_AXIS_COLOR));
                        guides.line_segment([o, y], Stroke::new(2.0, Y_AXIS_COLOR));
                        // Centroid translate diamond
                        guides.circle_filled(centroid, 4.5, Color32::from_rgb(18, 30, 40));
                        guides.circle_stroke(centroid, 4.5, Stroke::new(1.5, origin_col));
                        // Vertex handles O, X, Y (prefixed with P in post-affine mode)
                        let labels = if edit_post {
                            ["PO", "PX", "PY"]
                        } else {
                            ["O", "X", "Y"]
                        };
                        for (pt, color, label) in [
                            (o, origin_col, labels[0]),
                            (x, X_AXIS_COLOR, labels[1]),
                            (y, Y_AXIS_COLOR, labels[2]),
                        ] {
                            guides.circle_filled(pt, 7.5, Color32::from_rgb(18, 30, 40));
                            guides.circle_stroke(pt, 7.5, Stroke::new(1.75, color));
                            guides.text(
                                pt + vec2(9.0, -9.0),
                                egui::Align2::LEFT_BOTTOM,
                                label,
                                egui::FontId::monospace(10.5),
                                color,
                            );
                        }
                    } else {
                        let muted = Color32::from_rgba_unmultiplied(216, 225, 237, 105);
                        guides.add(egui::Shape::closed_line(
                            vec![o, x, y],
                            Stroke::new(1.0, muted),
                        ));
                        guides.circle_filled(o, 4.5, Color32::from_rgb(18, 30, 40));
                        guides.circle_stroke(o, 4.5, Stroke::new(1.0, muted));
                    }
                }
            }
        }
    }
}
