// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

impl Editor {
    pub(super) fn add_transform_action(&mut self) {
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        let layer = match file.document.layout() {
            Layout::Ordinary => None,
            Layout::Layered => {
                if file.document.layer_count() == 0 {
                    return;
                }
                Some(self.selected_layer.min(file.document.layer_count() - 1))
            }
        };
        match file.document.add_transform(layer) {
            Ok(new_id) => {
                self.selected = Some(new_id);
                if let Some(l) = new_id.layer() {
                    self.selected_layer = l;
                }
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not add transform: {error}"), true));
            }
        }
    }

    pub(super) fn duplicate_selected_transform(&mut self) {
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(id) = self.selected else { return };
        let Some(file) = &mut self.file else { return };
        match file.document.duplicate_transform(id) {
            Ok(new_id) => {
                self.selected = Some(new_id);
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not duplicate transform: {error}"), true));
            }
        }
    }

    pub(super) fn delete_selected_transform(&mut self) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let Some(id) = self.selected else { return };
        if id.is_final() {
            self.remove_final_transform_by_id_action(id);
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.delete_transform(id) {
            self.notice = Some((format!("Could not delete transform: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Delete transform rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.delete_transform(id) {
            Ok(()) => {
                let next_idx = id.index().saturating_sub(1);
                let fallback = match id.layer() {
                    Some(l) => TransformId::layered(l, next_idx),
                    None => TransformId::ordinary(next_idx),
                };
                self.selected = if file.document.transform(fallback).is_some() {
                    Some(fallback)
                } else {
                    file.document
                        .transforms()
                        .iter()
                        .find(|t| t.id().layer() == id.layer())
                        .or_else(|| file.document.transforms().first())
                        .map(|t| t.id())
                };
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not delete transform: {error}"), true));
            }
        }
    }

    pub(super) fn active_container_layer(&self) -> Option<usize> {
        let file = self.file.as_ref()?;
        match file.document.layout() {
            Layout::Ordinary => None,
            Layout::Layered => {
                let lc = file.document.layer_count();
                (lc > 0).then(|| self.selected_layer.min(lc - 1))
            }
        }
    }

    pub(super) fn add_final_transform_action(&mut self) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        if file.document.layout() == Layout::Layered && file.document.layer_count() == 0 {
            return;
        }
        let layer = self.active_container_layer();
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.add_final_transform(layer) {
            self.notice = Some((format!("Could not add finalxform: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Add finalxform rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.add_final_transform(layer) {
            Ok(id) => {
                self.selected = Some(id);
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not add finalxform: {error}"), true));
            }
        }
    }

    pub(super) fn remove_final_transform_by_id_action(&mut self, id: TransformId) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.remove_final_transform_by_id(id) {
            self.notice = Some((format!("Could not remove finalxform: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Remove finalxform rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.remove_final_transform_by_id(id) {
            Ok(()) => {
                if let Some(l) = id.layer() {
                    self.selected_layer = l;
                }
                if self.selected == Some(id) {
                    self.selected = None;
                }
                self.ensure_valid_selection();
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not remove finalxform: {error}"), true));
            }
        }
    }

    pub(super) fn add_layer_action(&mut self) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.add_layer() {
            self.notice = Some((format!("Could not add layer: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Add layer rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.add_layer() {
            Ok(new_layer) => {
                self.selected_layer = new_layer;
                self.selected = file
                    .document
                    .transforms()
                    .iter()
                    .find(|t| t.id().layer() == Some(new_layer))
                    .map(|t| t.id());
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not add layer: {error}"), true));
            }
        }
    }

    pub(super) fn duplicate_layer_action(&mut self, layer: usize) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.duplicate_layer(layer) {
            self.notice = Some((format!("Could not duplicate layer: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Duplicate layer rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.duplicate_layer(layer) {
            Ok(new_layer) => {
                self.selected_layer = new_layer;
                self.selected = file
                    .document
                    .transforms()
                    .iter()
                    .find(|t| t.id().layer() == Some(new_layer))
                    .map(|t| t.id());
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not duplicate layer: {error}"), true));
            }
        }
    }

    pub(super) fn delete_layer_action(&mut self, layer: usize) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        if let Err(error) = candidate.delete_layer(layer) {
            self.notice = Some((format!("Could not delete layer: {error}"), true));
            return;
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((
                format!("Delete layer rejected by CPU renderer: {reason}"),
                true,
            ));
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.delete_layer(layer) {
            Ok(()) => {
                let lc = file.document.layer_count();
                self.selected_layer = layer.min(lc.saturating_sub(1));
                self.selected = file
                    .document
                    .transforms()
                    .iter()
                    .find(|t| t.id().layer() == Some(self.selected_layer))
                    .or_else(|| file.document.transforms().first())
                    .map(|t| t.id());
                self.record_undo_selection(prev_sel);
                self.fit_axis_extent_for_selected();
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not delete layer: {error}"), true));
            }
        }
    }

    pub(super) fn queue_throttled_draft(&mut self) {
        let can_preview = self
            .file
            .as_ref()
            .is_some_and(|file| Mode::for_document(&file.document).supported());
        if !can_preview {
            return;
        }
        self.invalidate_ready();
        if self.draft_due.is_none() {
            self.draft_due = Some(self.now_time() + DRAFT_DELAY_SECS);
        }
        if !self.status.active() {
            self.status = PreviewStatus::Queued;
        }
    }

    /// Checks whether an edit would turn an already-renderable flame into a CPU
    /// renderer rejection. If the current document already failed validation
    /// (e.g. an unsupported flame opened for lossless XML editing), edits remain allowed.
    pub(super) fn check_candidate_renderable(
        &self,
        candidate: &rwildfire_flame_document::FlameDocument,
    ) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if !Mode::for_document(&file.document).supported() {
            return Ok(());
        }
        let threads = self.render_threads();
        let current_snap = Snapshot::new(&file.document, &file.path)
            .with_cpu_no_denoising(self.cpu_no_denoising)
            .with_threads(threads);
        if preview::validate_snapshot(&current_snap).is_err() {
            return Ok(());
        }
        let cand_snap = Snapshot::new(candidate, &file.path)
            .with_cpu_no_denoising(self.cpu_no_denoising)
            .with_threads(threads);
        preview::validate_snapshot(&cand_snap)
    }

    pub(super) fn stage_attr_drag(
        &mut self,
        widget_id: egui::Id,
        id: TransformId,
        attr: &str,
        value: f64,
    ) {
        if !value.is_finite() {
            return;
        }
        let next = (
            widget_id,
            AttrDrag {
                id,
                attr: attr.to_owned(),
                value,
            },
        );
        if self.attr_drag.as_ref() != Some(&next) {
            self.attr_drag = Some(next);
            self.queue_throttled_draft();
        }
    }

    pub(super) fn commit_attr_drag(&mut self, expected_widget: egui::Id) {
        let Some((widget_id, attr_drag)) = self.attr_drag.take() else {
            return;
        };
        if widget_id != expected_widget {
            self.request_preview();
            return;
        }
        let Some(file) = &self.file else { return };
        let preview_doc = match attr_drag.preview(&file.document) {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
                self.request_preview();
                return;
            }
        };
        if let Err(reason) = self.check_candidate_renderable(&preview_doc) {
            self.notice = Some((format!("Edit rejected by CPU renderer: {reason}"), true));
            self.request_preview();
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match attr_drag.apply(&mut file.document) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
            }
        }
        self.request_preview();
    }

    pub(super) fn commit_numeric_attr(&mut self, id: TransformId, attr: &str, value: f64) {
        if self.drag.is_some() {
            return;
        }
        self.attr_drag = None;
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        match candidate.set_xform_numeric_attr(id, attr, value) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
                return;
            }
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((format!("Edit rejected by CPU renderer: {reason}"), true));
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.set_xform_numeric_attr(id, attr, value) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
            }
        }
    }

    pub(super) fn add_variation_spec(&mut self, id: TransformId, spec: catalog::VariationSpec) {
        if self.is_dragging() {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        match candidate.add_xform_variation(id, spec.name, spec.default_amount, spec.extra_params) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.notice = Some((format!("Could not add variation: {error}"), true));
                return;
            }
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((format!("Could not add {}: {reason}", spec.name), true));
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.add_xform_variation(
            id,
            spec.name,
            spec.default_amount,
            spec.extra_params,
        ) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not add variation: {error}"), true));
            }
        }
    }

    pub(super) fn remove_variation_action(&mut self, id: TransformId, name: &str) {
        if self.is_dragging() {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut candidate = file.document.clone_without_history();
        match candidate.remove_xform_variation(id, name) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.notice = Some((format!("Could not remove variation: {error}"), true));
                return;
            }
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((format!("Cannot remove {name}: {reason}"), true));
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.remove_xform_variation(id, name) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not remove variation: {error}"), true));
            }
        }
    }

    pub(super) fn apply_selected_affine(
        &mut self,
        op: impl FnOnce(
            &mut rwildfire_flame_document::FlameDocument,
            TransformId,
        ) -> Result<bool, rwildfire_flame_document::DocumentError>,
    ) {
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(id) = self.selected else { return };
        let Some(file) = &mut self.file else { return };
        match op(&mut file.document, id) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Affine edit not applied: {error}"), true));
            }
        }
    }

    pub(super) fn open_path(&mut self, path: PathBuf) -> bool {
        match OpenDocument::open(path) {
            Ok(file) => {
                self.install(file);
                true
            }
            Err(error) => {
                self.notice = Some((format!("Could not open: {error}"), true));
                false
            }
        }
    }

    pub(super) fn save_copy(&mut self, path: PathBuf) -> bool {
        let Some(file) = &mut self.file else {
            return false;
        };
        match file.save_copy(&path) {
            Ok(()) => {
                self.notice = Some((format!("Saved copy: {}", path.display()), false));
                true
            }
            Err(error) => {
                self.notice = Some((format!("Could not save {}: {error}", path.display()), true));
                false
            }
        }
    }

    pub(super) fn open_dialog(&mut self) {
        self.flush_wheel_zoom();
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::Open(String::new()));
        self.dialog_focus = true;
    }

    pub(super) fn new_flame_dialog(&mut self) {
        self.flush_wheel_zoom();
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::NewFlame {
            seed_input: self.random_seed.to_string(),
        });
        self.dialog_focus = true;
    }

    pub(super) fn install_generated(&mut self, spec: PendingCreate) {
        let (doc, filename, label) = match spec {
            PendingCreate::Template(t) => (
                t.build(),
                t.suggested_filename().to_owned(),
                format!("Created template: {}", t.name()),
            ),
            PendingCreate::Random { seed, solid } => {
                self.random_seed = seed.wrapping_add(1);
                let kind = if solid { "solid" } else { "ordinary" };
                (
                    generate_random_flame(seed, solid),
                    format!("random-{kind}-{seed}.flame"),
                    format!("Generated random {kind} flame (seed {seed})"),
                )
            }
        };
        let open_doc = OpenDocument::from_generated(doc, filename);
        self.install(open_doc);
        self.notice = Some((label, false));
    }

    pub(super) fn request_create(&mut self, spec: PendingCreate) {
        self.flush_wheel_zoom();
        if self.dirty() {
            self.abort_drag();
            self.notice = None;
            self.dialog = Some(Dialog::ConfirmCreate(spec));
        } else {
            self.install_generated(spec);
        }
    }

    pub(super) fn mutate_action(&mut self, kind: MutateKind) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let seed = self.mutate_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.random_seed;
        self.mutate_counter = self.mutate_counter.wrapping_add(1);
        let strength = self.mutate_strength.clamp(0.05, 1.0);
        let palette_layer = self.file.as_ref().and_then(|f| match f.document.layout() {
            Layout::Ordinary => None,
            Layout::Layered => {
                let lc = f.document.layer_count();
                (lc > 0).then(|| self.selected_layer.min(lc - 1))
            }
        });
        let label = match kind {
            MutateKind::Affines => "Affine mutation",
            MutateKind::Variations => "Variation mutation",
            MutateKind::Palette => "Palette mutation",
            MutateKind::All => "Full mutation",
        };
        let rev_before = self.file.as_ref().map(|f| f.document.revision());
        self.apply_root_edit(label, |doc| match kind {
            MutateKind::Affines => doc.mutate_affines(seed, strength),
            MutateKind::Variations => doc.mutate_variations(seed, strength),
            MutateKind::Palette => doc.mutate_palette(palette_layer, seed, strength),
            MutateKind::All => doc.mutate_all(palette_layer, seed, strength),
        });
        let rev_after = self.file.as_ref().map(|f| f.document.revision());
        if rev_before.is_some() && rev_before == rev_after && self.notice.is_none() {
            self.notice = Some((format!("{label}: no eligible targets changed"), false));
        }
    }

    pub(super) fn save_dialog(&mut self) {
        self.save_dialog_then(None);
    }

    pub(super) fn save_dialog_then(&mut self, then_create: Option<PendingCreate>) {
        self.flush_wheel_zoom();
        self.abort_drag();
        if let Some(file) = &self.file {
            let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
            let path = file.path.with_file_name(format!("{stem}-copy.flame"));
            self.notice = None;
            self.dialog = Some(Dialog::SaveCopy {
                path: path.to_string_lossy().into_owned(),
                then_create,
            });
            self.dialog_focus = true;
        }
    }

    pub(super) fn export_dialog(&mut self) {
        self.abort_drag();
        if self.current_frame().is_none() {
            self.notice = Some(("No current ready preview to export.".into(), true));
            return;
        }
        if let Some(file) = &self.file {
            let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
            let path = file.path.with_file_name(format!("{stem}-preview.png"));
            self.notice = None;
            self.dialog = Some(Dialog::ExportPreview(path.to_string_lossy().into_owned()));
            self.dialog_focus = true;
        }
    }

    pub(super) fn export_hires_dialog(&mut self) {
        self.abort_drag();
        let Some(file) = &self.file else {
            return;
        };
        let mode = Mode::for_document(&file.document);
        if !mode.supported() {
            self.notice = Some((mode.unavailable_reason().into(), true));
            return;
        }
        let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
        let path = file.path.with_file_name(format!("{stem}-render.png"));
        self.notice = None;
        self.dialog = Some(Dialog::ExportHires {
            path: path.to_string_lossy().into_owned(),
            width: "800".into(),
            height: "600".into(),
            quality: "40".into(),
        });
        self.dialog_focus = true;
    }

    pub(super) fn start_hires_export(
        &mut self,
        path: PathBuf,
        width_str: &str,
        height_str: &str,
        quality_str: &str,
    ) -> bool {
        let Some(file) = &self.file else {
            return false;
        };
        let Ok(width) = width_str.trim().parse::<usize>() else {
            self.notice = Some(("Enter a valid positive integer width.".into(), true));
            return false;
        };
        let Ok(height) = height_str.trim().parse::<usize>() else {
            self.notice = Some(("Enter a valid positive integer height.".into(), true));
            return false;
        };
        let Ok(quality) = quality_str.trim().parse::<usize>() else {
            self.notice = Some(("Enter a valid positive integer quality.".into(), true));
            return false;
        };
        if width == 0
            || height == 0
            || width > export::MAX_HIRES_EDGE
            || height > export::MAX_HIRES_EDGE
            || quality == 0
        {
            self.notice = Some((
                format!(
                    "Width and height must be 1..={} and quality >= 1.",
                    export::MAX_HIRES_EDGE
                ),
                true,
            ));
            return false;
        }
        let snapshot = Snapshot::new(&file.document, &file.path)
            .with_cpu_no_denoising(self.cpu_no_denoising)
            .with_threads(self.render_threads());
        self.export_worker.submit(HiresRequest {
            destination: path.clone(),
            snapshot,
            width,
            height,
            quality,
        });
        self.exporting_hires = true;
        self.notice = Some((
            format!(
                "Exporting {} x {} px (q={quality}, {} threads) to {}…",
                width,
                height,
                self.render_threads(),
                path.display()
            ),
            false,
        ));
        true
    }

    pub(super) fn apply_hires_outcome(&mut self, result: Result<export::HiresOutcome, String>) {
        self.exporting_hires = false;
        match result {
            Ok(out) => {
                self.notice = Some((
                    format!(
                        "Exported hi-res PNG: {} ({} x {} px, q={}, {} thread(s))",
                        out.destination.display(),
                        out.size[0],
                        out.size[1],
                        out.quality,
                        out.threads
                    ),
                    false,
                ));
            }
            Err(error) => {
                self.notice = Some((error, true));
            }
        }
    }

    pub(super) fn cancel_hires_export(&mut self) {
        if let Some(already_done) = self.export_worker.cancel() {
            self.apply_hires_outcome(already_done);
        } else {
            self.exporting_hires = false;
            self.notice = Some(("Hi-res PNG export cancelled.".into(), false));
        }
    }

    pub(super) fn export_preview(&mut self, path: PathBuf) -> bool {
        let Some(frame) = self.current_frame() else {
            self.notice = Some((
                "The ready preview changed; export the current preview again.".into(),
                true,
            ));
            return false;
        };
        let size = frame.size;
        match export::write_preview_png(&path, frame) {
            Ok(()) => {
                self.notice = Some((
                    format!(
                        "Exported preview PNG: {} ({} x {} px, preview size; not a full production render)",
                        path.display(),
                        size[0],
                        size[1]
                    ),
                    false,
                ));
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.notice = Some((
                    format!("Not overwritten: {} already exists", path.display()),
                    true,
                ));
                false
            }
            Err(error) => {
                self.notice = Some((
                    format!("Could not export {}: {error}", path.display()),
                    true,
                ));
                false
            }
        }
    }

    pub(super) fn select_pack_flame_action(&mut self, index: usize) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let Some(file) = &mut self.file else { return };
        match file.document.select_flame(index) {
            Ok(true) => {
                self.sync_active_flame_view_state(true, false);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not select flame: {error}"), true));
            }
        }
    }

    pub(super) fn duplicate_pack_flame_action(&mut self) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.duplicate_active_flame() {
            Ok(new_idx) => {
                self.sync_active_flame_view_state(true, true);
                self.record_undo_selection(prev_sel);
                self.notice = Some((format!("Duplicated flame as entry #{}", new_idx + 1), false));
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not duplicate flame: {error}"), true));
            }
        }
    }

    pub(super) fn delete_pack_flame_action(&mut self, index: usize) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.delete_flame(index) {
            Ok(()) => {
                self.sync_active_flame_view_state(true, true);
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not delete flame: {error}"), true));
            }
        }
    }

    pub(super) fn move_pack_flame_action(&mut self, from: usize, to: usize) {
        self.flush_wheel_zoom();
        if self.is_dragging() {
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match file.document.move_flame(from, to) {
            Ok(true) => {
                self.sync_active_flame_view_state(false, true);
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not reorder flame: {error}"), true));
            }
        }
    }

    pub(super) fn import_palette_dialog(&mut self, layer: Option<usize>) {
        self.flush_wheel_zoom();
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::ImportPalette {
            path: String::new(),
            layer,
        });
        self.dialog_focus = true;
    }

    pub(super) fn export_palette_dialog(&mut self, layer: Option<usize>) {
        self.flush_wheel_zoom();
        self.abort_drag();
        let Some(file) = &self.file else { return };
        if file.document.palette_rgb(layer).is_none() {
            self.notice = Some(("No 256-entry RGB palette to export.".into(), true));
            return;
        }
        let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
        let path = file.path.with_file_name(format!("{stem}-palette.map"));
        self.notice = None;
        self.dialog = Some(Dialog::ExportPalette {
            path: path.to_string_lossy().into_owned(),
            format: PaletteExportFormat::Map,
            layer,
        });
        self.dialog_focus = true;
    }

    pub(super) fn import_palette_from_path(&mut self, path: PathBuf, layer: Option<usize>) -> bool {
        use std::io::Read;
        // Single-open regular-file read (avoiding symlink/FIFO TOCTOU races).
        let read_bounded = || -> std::io::Result<String> {
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true);
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            {
                use std::os::unix::fs::OpenOptionsExt;
                // O_NONBLOCK prevents blocking on a FIFO; O_NOFOLLOW rejects symlinks atomically.
                const O_NONBLOCK: i32 = 0x0800;
                const O_NOFOLLOW: i32 = 0x0002_0000;
                opts.custom_flags(O_NONBLOCK | O_NOFOLLOW);
            }
            #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
            {
                let sym = std::fs::symlink_metadata(&path)?;
                if !sym.file_type().is_file() {
                    return Err(std::io::Error::other("not a regular file"));
                }
            }
            let file = opts.open(&path)?;
            if !file.metadata()?.is_file() {
                return Err(std::io::Error::other("not a regular file"));
            }
            let mut text = String::new();
            file.take((MAX_PALETTE_FILE_BYTES + 1) as u64)
                .read_to_string(&mut text)?;
            if text.len() > MAX_PALETTE_FILE_BYTES {
                return Err(std::io::Error::other(format!(
                    "palette file exceeds {MAX_PALETTE_FILE_BYTES} bytes"
                )));
            }
            Ok(text)
        };
        let text = match read_bounded() {
            Ok(t) => t,
            Err(error) => {
                self.notice = Some((
                    format!("Could not read palette {}: {error}", path.display()),
                    true,
                ));
                return false;
            }
        };
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase());
        let parsed = match ext.as_deref() {
            Some("ugr") => parse_ugr_palette(&text),
            Some("map") => parse_map_palette(&text).map(|rgb| (None, rgb)),
            _ => parse_map_palette(&text)
                .map(|rgb| (None, rgb))
                .or_else(|_| parse_ugr_palette(&text)),
        };
        let (title, rgb) = match parsed {
            Ok(res) => res,
            Err(error) => {
                self.notice = Some((
                    format!("Could not parse palette {}: {error}", path.display()),
                    true,
                ));
                return false;
            }
        };
        let active_flame_idx = self
            .file
            .as_ref()
            .map_or(0, |f| f.document.active_flame_index());
        let rev_before = self.file.as_ref().map(|f| f.document.revision());
        self.apply_root_edit("Import palette", |doc| doc.set_palette_rgb(layer, &rgb));
        if matches!(self.notice, Some((_, true))) {
            return false;
        }
        let rev_after = self.file.as_ref().map(|f| f.document.revision());
        let desc = title
            .as_deref()
            .map(|t| format!(" ({t})"))
            .unwrap_or_default();
        if rev_before != rev_after {
            self.palette_drafts.remove(&(active_flame_idx, layer));
            self.notice = Some((
                format!("Imported palette{desc} from {}", path.display()),
                false,
            ));
        } else {
            self.notice = Some((format!("Palette already matches {}", path.display()), false));
        }
        true
    }

    pub(super) fn export_palette_to_path(
        &mut self,
        path: PathBuf,
        format: PaletteExportFormat,
        layer: Option<usize>,
    ) -> bool {
        use std::io::Write;
        let Some(file) = &self.file else {
            return false;
        };
        if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            let mismatched = match format {
                PaletteExportFormat::Map => ext_lower == "ugr",
                PaletteExportFormat::Ugr => ext_lower == "map",
            };
            if mismatched {
                self.notice = Some((
                    format!(
                        "Destination extension .{ext} does not match selected .{} export format.",
                        format.extension()
                    ),
                    true,
                ));
                return false;
            }
        }
        let Some(rgb) = file.document.palette_rgb(layer) else {
            self.notice = Some(("No 256-entry RGB palette to export.".into(), true));
            return false;
        };
        let title = file
            .document
            .pack_flames()
            .get(file.document.active_flame_index())
            .and_then(|info| info.name.as_deref())
            .unwrap_or("RWildfire Palette");
        let contents = match format {
            PaletteExportFormat::Map => format_map_palette(&rgb),
            PaletteExportFormat::Ugr => format_ugr_palette(title, &rgb),
        };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let write_result = (|| -> std::io::Result<()> {
            let mut staged = tempfile::NamedTempFile::new_in(parent)?;
            staged.write_all(contents.as_bytes())?;
            staged.as_file().sync_all()?;
            staged.persist_noclobber(&path).map_err(|err| err.error)?;
            Ok(())
        })();
        match write_result {
            Ok(()) => {
                self.notice = Some((format!("Exported palette: {}", path.display()), false));
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.notice = Some((
                    format!("Not overwritten: {} already exists", path.display()),
                    true,
                ));
                false
            }
            Err(error) => {
                self.notice = Some((
                    format!("Could not export palette {}: {error}", path.display()),
                    true,
                ));
                false
            }
        }
    }
}
