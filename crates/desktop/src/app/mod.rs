// SPDX-License-Identifier: GPL-3.0-or-later
use crate::catalog;
use crate::document::{
    apply_root_scalar, viewport_pan_mapping, AttrDrag, Drag, OpenDocument, RootDrag,
    RootScalarTarget,
};
use crate::export::{self, ExportWorker, HiresRequest, ReadyPreview};
use crate::preview::{self, Mode, PreviewStage, Snapshot, Worker};
use eframe::egui::{self, pos2, vec2, Color32, Context, Key, Modifiers, Pos2, Rect, Stroke, Ui};
use rwildfire_cpu::default_render_threads;
use rwildfire_flame_document::{
    generate_random_flame, AffineVertex, CameraSettings, Diagnostic, FlameTemplate, Layout,
    SolidShadowType, TransformId,
};
use std::path::PathBuf;
use std::time::Duration;

const ACCENT: Color32 = Color32::from_rgb(112, 225, 222);
const X_AXIS_COLOR: Color32 = Color32::from_rgb(245, 118, 108);
const Y_AXIS_COLOR: Color32 = Color32::from_rgb(122, 228, 152);
const PALE: Color32 = Color32::from_rgb(216, 225, 237);
const WARN: Color32 = Color32::from_rgb(255, 195, 115);
const HANDLE_HIT_RADIUS: f32 = 13.0;
const DRAFT_DELAY_SECS: f64 = 0.035;
const WHEEL_COMMIT_DELAY_SECS: f64 = 0.220;
const KEY_NUDGE_STEP: f64 = 0.05;
const KEY_NUDGE_LARGE: f64 = 0.2;
const KEY_ROTATE_RAD: f64 = 5.0 * std::f64::consts::PI / 180.0;
#[cfg(target_os = "linux")]
const PLATFORM: &str = "Linux X11";
#[cfg(target_os = "windows")]
const PLATFORM: &str = "Windows";
#[cfg(target_os = "linux")]
const ORDINARY_PREVIEW_LABEL: &str = "Linux preview · density radius 0 · denoising off";
#[cfg(target_os = "windows")]
const ORDINARY_PREVIEW_LABEL: &str = "Windows preview · density radius 0 · denoising off";
#[cfg(target_os = "linux")]
const SOLID_PREVIEW_LABEL: &str = "160 × 120 · fixed corpus renderer";
#[cfg(target_os = "windows")]
const SOLID_PREVIEW_LABEL: &str = "160 × 120 · Windows preview · denoising off";

pub(crate) fn run(document: Option<OpenDocument>) -> eframe::Result {
    eframe::run_native(
        "RWildfire Desktop",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1240.0, 760.0])
                .with_min_inner_size([860.0, 520.0]),
            ..Default::default()
        },
        Box::new(move |creation| {
            let ctx = creation.egui_ctx.clone();
            ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(Editor::new(ctx, document)?))
        }),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CanvasHit {
    Vertex {
        id: TransformId,
        vertex: AffineVertex,
    },
    Translate {
        id: TransformId,
    },
    Select {
        id: TransformId,
    },
}

pub(crate) fn point_in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let cross = |u: [f32; 2], v: [f32; 2], w: [f32; 2]| {
        (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0])
    };
    let area2 = cross(a, b, c);
    if !area2.is_finite() || area2.abs() <= 1.0e-4 {
        return false;
    }
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

/// Hit-tests the affine triangle overlay against a pointer in screen coordinates.
/// Priority:
/// 1. Nearest explicit handle of the selected transform (`Centroid`, `X`, `Y`, or `O`) within `hit_radius`.
/// 2. Non-degenerate interior of the selected transform's triangle -> `Translate`.
/// 3. Any unselected transform's O/centroid handle or non-degenerate triangle interior -> `Select`.
pub(crate) fn hit_test_triangles(
    pointer: [f32; 2],
    selected: Option<TransformId>,
    triangles: &[(TransformId, [[f32; 2]; 3])],
    hit_radius: f32,
) -> Option<CanvasHit> {
    let dist = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    if let Some(sel_id) = selected {
        if let Some(&(_, [o, x, y])) = triangles.iter().find(|&&(id, _)| id == sel_id) {
            let centroid = [
                o[0] / 3.0 + x[0] / 3.0 + y[0] / 3.0,
                o[1] / 3.0 + x[1] / 3.0 + y[1] / 3.0,
            ];
            let handles = [
                (CanvasHit::Translate { id: sel_id }, centroid),
                (
                    CanvasHit::Vertex {
                        id: sel_id,
                        vertex: AffineVertex::XAxis,
                    },
                    x,
                ),
                (
                    CanvasHit::Vertex {
                        id: sel_id,
                        vertex: AffineVertex::YAxis,
                    },
                    y,
                ),
                (
                    CanvasHit::Vertex {
                        id: sel_id,
                        vertex: AffineVertex::Origin,
                    },
                    o,
                ),
            ];
            if let Some((hit, _)) = handles
                .into_iter()
                .map(|(hit, pos)| (hit, dist(pointer, pos)))
                .filter(|&(_, d)| d.is_finite() && d <= hit_radius)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                return Some(hit);
            }
            if point_in_triangle(pointer, o, x, y) {
                return Some(CanvasHit::Translate { id: sel_id });
            }
        }
    }
    // Check unselected transforms: O/centroid handle proximity first, then non-degenerate triangle interior.
    let nearest_handle = triangles
        .iter()
        .filter(|&&(id, _)| Some(id) != selected)
        .filter_map(|&(id, [o, x, y])| {
            let centroid = [
                o[0] / 3.0 + x[0] / 3.0 + y[0] / 3.0,
                o[1] / 3.0 + x[1] / 3.0 + y[1] / 3.0,
            ];
            let d = dist(pointer, o).min(dist(pointer, centroid));
            (d.is_finite() && d <= hit_radius).then_some((id, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((id, _)) = nearest_handle {
        return Some(CanvasHit::Select { id });
    }
    triangles
        .iter()
        .filter(|&&(id, _)| Some(id) != selected)
        .find(|&&(_, [o, x, y])| point_in_triangle(pointer, o, x, y))
        .map(|&(id, _)| CanvasHit::Select { id })
}

pub(crate) fn initial_preview_stage(
    dragging: bool,
    single_thread_parity: bool,
    matching_draft_displayed: bool,
) -> PreviewStage {
    if dragging {
        PreviewStage::Draft
    } else if single_thread_parity || matching_draft_displayed {
        PreviewStage::Final
    } else {
        PreviewStage::Draft
    }
}

pub(crate) fn should_refine_after_frame(stage: PreviewStage, dragging: bool) -> bool {
    stage == PreviewStage::Draft && !dragging
}

pub(crate) fn quick_rotate_radians(ccw_positive: bool) -> f64 {
    if ccw_positive {
        15.0_f64.to_radians()
    } else {
        -15.0_f64.to_radians()
    }
}

#[derive(Default)]
enum PreviewStatus {
    #[default]
    Idle,
    Queued,
    Working,
    DraftLive,
    Refining,
    Ready,
    Cancelled,
    Unsupported(&'static str),
    Failed(String),
}

impl PreviewStatus {
    fn active(&self) -> bool {
        matches!(self, Self::Queued | Self::Working | Self::Refining)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingCreate {
    Template(FlameTemplate),
    Random { seed: u64, solid: bool },
}

impl PendingCreate {
    fn label(self) -> String {
        match self {
            Self::Template(t) => format!("template \"{}\"", t.name()),
            Self::Random { seed, solid: true } => format!("Random Solid (seed {seed})"),
            Self::Random { seed, solid: false } => format!("Random Ordinary (seed {seed})"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MutateKind {
    Affines,
    Variations,
    Palette,
    All,
}

enum Dialog {
    Open(String),
    NewFlame {
        seed_input: String,
    },
    ConfirmCreate(PendingCreate),
    SaveCopy {
        path: String,
        then_create: Option<PendingCreate>,
    },
    ExportPreview(String),
    ExportHires {
        path: String,
        width: String,
        height: String,
        quality: String,
    },
    DropOpen(PathBuf),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootDragSource {
    Viewport(egui::PointerButton),
    Wheel,
    Widget(egui::Id),
}

struct Editor {
    file: Option<OpenDocument>,
    doc_generation: u64,
    initial_camera: Option<CameraSettings>,
    worker: Worker,
    export_worker: ExportWorker,
    exporting_hires: bool,
    texture: Option<egui::TextureHandle>,
    palette_texture: Option<([[u8; 3]; 256], egui::TextureHandle)>,
    ready: Option<ReadyPreview>,
    revision: u64,
    status: PreviewStatus,
    selected: Option<TransformId>,
    selected_layer: usize,
    undo_selection: Vec<(Option<TransformId>, usize)>,
    redo_selection: Vec<(Option<TransformId>, usize)>,
    drag: Option<Drag>,
    attr_drag: Option<(egui::Id, AttrDrag)>,
    root_drag: Option<(RootDragSource, RootDrag)>,
    saw_active_root_widget_frame: bool,
    frame_time: Option<f64>,
    wheel_commit_due: Option<f64>,
    suppress_wheel_tail: bool,
    escape_this_frame: bool,
    variation_search: String,
    draft_due: Option<f64>,
    pending_draft_xml: Option<String>,
    displayed_draft_xml: Option<String>,
    show_guides: bool,
    edit_post_on_canvas: bool,
    axis_extent: f64,
    dialog: Option<Dialog>,
    dialog_focus: bool,
    close_allowed: bool,
    cpu_no_denoising: bool,
    single_thread_parity: bool,
    random_seed: u64,
    mutate_counter: u64,
    mutate_strength: f64,
    notice: Option<(String, bool)>,
}

impl Editor {
    fn new(ctx: Context, file: Option<OpenDocument>) -> std::io::Result<Self> {
        let preview_ctx = ctx.clone();
        let worker = Worker::spawn(preview::render, move || preview_ctx.request_repaint())?;
        let export_worker = ExportWorker::spawn(move || ctx.request_repaint())?;
        let mut editor = Self {
            file: None,
            doc_generation: 0,
            initial_camera: None,
            worker,
            export_worker,
            exporting_hires: false,
            texture: None,
            palette_texture: None,
            ready: None,
            revision: 0,
            status: PreviewStatus::Idle,
            selected: None,
            selected_layer: 0,
            undo_selection: Vec::new(),
            redo_selection: Vec::new(),
            drag: None,
            attr_drag: None,
            root_drag: None,
            saw_active_root_widget_frame: false,
            frame_time: None,
            wheel_commit_due: None,
            suppress_wheel_tail: false,
            escape_this_frame: false,
            variation_search: String::new(),
            draft_due: None,
            pending_draft_xml: None,
            displayed_draft_xml: None,
            show_guides: true,
            edit_post_on_canvas: false,
            axis_extent: 1.5,
            dialog: None,
            dialog_focus: false,
            close_allowed: false,
            cpu_no_denoising: false,
            single_thread_parity: false,
            random_seed: 1001,
            mutate_counter: 1,
            mutate_strength: 0.35,
            notice: None,
        };
        if let Some(file) = file {
            editor.install(file);
        }
        Ok(editor)
    }

    fn render_threads(&self) -> usize {
        if self.single_thread_parity {
            1
        } else {
            default_render_threads()
        }
    }

    fn install(&mut self, file: OpenDocument) {
        self.worker.cancel();
        self.cpu_no_denoising = false;
        self.selected = file
            .document
            .transforms()
            .iter()
            .find(|t| t.is_editable())
            .map(|t| t.id());
        self.selected_layer = self.selected.and_then(TransformId::layer).unwrap_or(0);
        self.undo_selection.clear();
        self.redo_selection.clear();
        self.axis_extent = file
            .document
            .transforms()
            .iter()
            .filter_map(|transform| transform.triangle())
            .flatten()
            .flatten()
            .map(f64::abs)
            .fold(1.5, f64::max)
            .min(16.0);
        self.doc_generation = self.doc_generation.wrapping_add(1);
        self.initial_camera = Some(file.document.camera());
        self.file = Some(file);
        self.texture = None;
        self.palette_texture = None;
        self.ready = None;
        self.drag = None;
        self.attr_drag = None;
        self.root_drag = None;
        self.wheel_commit_due = None;
        self.suppress_wheel_tail = true;
        self.edit_post_on_canvas = false;
        self.variation_search.clear();
        self.pending_draft_xml = None;
        self.displayed_draft_xml = None;
        self.notice = None;
        self.request_preview();
    }

    fn now_time(&self) -> f64 {
        self.frame_time.unwrap_or(0.0)
    }

    fn dirty(&self) -> bool {
        self.file.as_ref().is_some_and(OpenDocument::dirty)
    }

    /// Invalidates any ready export frame. Every new request, cancellation,
    /// drag movement, open, or undo advances the revision so an older frame
    /// can no longer be exported as if it matched the current document.
    fn invalidate_ready(&mut self) {
        self.ready = None;
        self.revision = self.revision.wrapping_add(1);
    }

    fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.attr_drag.is_some() || self.root_drag.is_some()
    }

    fn current_frame(&self) -> Option<&preview::Frame> {
        if self.is_dragging() || !matches!(self.status, PreviewStatus::Ready) {
            return None;
        }
        self.ready
            .as_ref()
            .and_then(|ready| ready.frame_if_current(self.revision))
    }

    fn submit_preview(&mut self, stage: PreviewStage) {
        let Some(file) = &self.file else { return };
        let mode = Mode::for_document(&file.document);
        if !mode.supported() {
            self.status = PreviewStatus::Unsupported(mode.unavailable_reason());
            return;
        }
        let threads = self.render_threads();
        let (snapshot, submitted_xml) = if let Some(drag) = &self.drag {
            match drag.preview(&file.document) {
                Ok(draft) => {
                    let xml = draft.xml().to_owned();
                    (
                        Snapshot::new(&draft, &file.path)
                            .with_cpu_no_denoising(self.cpu_no_denoising)
                            .with_threads(threads)
                            .with_stage(PreviewStage::Draft),
                        xml,
                    )
                }
                Err(error) => {
                    self.status = PreviewStatus::Failed(error.to_string());
                    return;
                }
            }
        } else if let Some((_, attr_drag)) = &self.attr_drag {
            match attr_drag.preview(&file.document) {
                Ok(draft) => {
                    let xml = draft.xml().to_owned();
                    (
                        Snapshot::new(&draft, &file.path)
                            .with_cpu_no_denoising(self.cpu_no_denoising)
                            .with_threads(threads)
                            .with_stage(PreviewStage::Draft),
                        xml,
                    )
                }
                Err(error) => {
                    self.status = PreviewStatus::Failed(error.to_string());
                    return;
                }
            }
        } else if let Some((_, root_drag)) = &self.root_drag {
            match root_drag.preview(&file.document) {
                Ok(draft) => {
                    let xml = draft.xml().to_owned();
                    (
                        Snapshot::new(&draft, &file.path)
                            .with_cpu_no_denoising(self.cpu_no_denoising)
                            .with_threads(threads)
                            .with_stage(PreviewStage::Draft),
                        xml,
                    )
                }
                Err(error) => {
                    self.status = PreviewStatus::Failed(error.to_string());
                    return;
                }
            }
        } else {
            (
                Snapshot::new(&file.document, &file.path)
                    .with_cpu_no_denoising(self.cpu_no_denoising)
                    .with_threads(threads)
                    .with_stage(stage),
                file.document.xml().to_owned(),
            )
        };
        let submitted_stage = snapshot.stage();
        self.pending_draft_xml = (submitted_stage == PreviewStage::Draft).then_some(submitted_xml);
        self.worker.submit(snapshot);
        self.status = if submitted_stage == PreviewStage::Final && self.texture.is_some() {
            PreviewStatus::Refining
        } else {
            PreviewStatus::Working
        };
    }

    fn request_preview(&mut self) {
        self.draft_due = None;
        self.invalidate_ready();
        let dragging = self.is_dragging();
        let matching_draft = !dragging
            && self
                .file
                .as_ref()
                .is_some_and(|f| self.displayed_draft_xml.as_deref() == Some(f.document.xml()));
        let initial_stage =
            initial_preview_stage(dragging, self.single_thread_parity, matching_draft);
        self.submit_preview(initial_stage);
    }

    fn request_final_preview(&mut self) {
        self.draft_due = None;
        self.displayed_draft_xml = None;
        self.invalidate_ready();
        self.submit_preview(PreviewStage::Final);
    }

    fn cancel_preview(&mut self) {
        self.draft_due = None;
        self.pending_draft_xml = None;
        self.invalidate_ready();
        self.worker.cancel();
        self.status = PreviewStatus::Cancelled;
    }

    fn finish_drag(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match drag.apply(&mut file.document) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Affine edit not applied: {error}"), true));
            }
        }
        self.request_preview();
    }

    fn abort_drag(&mut self) {
        self.wheel_commit_due = None;
        if matches!(self.root_drag, Some((RootDragSource::Wheel, _))) {
            self.suppress_wheel_tail = true;
        }
        let had = self.drag.take().is_some()
            | self.attr_drag.take().is_some()
            | self.root_drag.take().is_some();
        if had {
            self.request_preview();
        }
    }

    fn flush_wheel_zoom(&mut self) {
        if matches!(self.root_drag, Some((RootDragSource::Wheel, _))) {
            self.wheel_commit_due = None;
            self.commit_root_drag(RootDragSource::Wheel);
        }
    }

    fn apply_root_edit(
        &mut self,
        label: &str,
        op: impl Fn(
            &mut rwildfire_flame_document::FlameDocument,
        ) -> Result<bool, rwildfire_flame_document::DocumentError>,
    ) {
        if self.is_dragging() {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut candidate = match rwildfire_flame_document::FlameDocument::open(file.document.xml())
        {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("{label} not applied: {error}"), true));
                return;
            }
        };
        match op(&mut candidate) {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.notice = Some((format!("{label} not applied: {error}"), true));
                return;
            }
        }
        if let Err(reason) = self.check_candidate_renderable(&candidate) {
            self.notice = Some((format!("{label} rejected by CPU renderer: {reason}"), true));
            return;
        }
        let prev_sel = (self.selected, self.selected_layer);
        let Some(file) = &mut self.file else { return };
        match op(&mut file.document) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("{label} not applied: {error}"), true));
            }
        }
    }

    fn stage_root_scalar_drag(
        &mut self,
        widget_id: egui::Id,
        target: RootScalarTarget,
        value: f64,
    ) {
        if !value.is_finite() {
            return;
        }
        let next = (
            RootDragSource::Widget(widget_id),
            RootDrag::new_scalar(target, value),
        );
        if self.root_drag.as_ref() != Some(&next) {
            self.root_drag = Some(next);
            self.queue_throttled_draft();
        }
    }

    fn commit_root_drag(&mut self, expected_source: RootDragSource) {
        let Some((source, root_drag)) = self.root_drag.take() else {
            return;
        };
        if source != expected_source {
            self.request_preview();
            return;
        }
        let Some(file) = &self.file else { return };
        let preview_doc = match root_drag.preview(&file.document) {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("Scene edit not applied: {error}"), true));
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
        match root_drag.apply(&mut file.document) {
            Ok(true) => {
                self.record_undo_selection(prev_sel);
                self.notice = None;
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Scene edit not applied: {error}"), true));
            }
        }
        self.request_preview();
    }

    fn commit_root_scalar(&mut self, target: RootScalarTarget, value: f64) {
        if self.drag.is_some() || self.attr_drag.is_some() {
            return;
        }
        self.root_drag = None;
        self.apply_root_edit("Scene edit", |doc| apply_root_scalar(doc, target, value));
    }

    fn fit_axis_extent_for_selected(&mut self) {
        let Some(file) = &self.file else { return };
        let Some(id) = self.selected else { return };
        let Some(tf) = file.document.transform(id) else {
            return;
        };
        let verts = if self.edit_post_on_canvas {
            let [a, b, c, d, e, f] = tf.post_coefs().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            [[e, f], [e + a, f + b], [e + c, f + d]]
        } else if let Some(tri) = tf.triangle() {
            tri
        } else {
            return;
        };
        let max_coord = verts
            .iter()
            .flatten()
            .filter(|v| v.is_finite())
            .map(|v| v.abs())
            .fold(0.0_f64, f64::max);
        let needed = (max_coord * 1.15).clamp(1.5, 64.0);
        if needed > self.axis_extent {
            self.axis_extent = needed;
        }
    }

    fn record_undo_selection(&mut self, prev: (Option<TransformId>, usize)) {
        self.undo_selection.push(prev);
        self.redo_selection.clear();
    }

    fn ensure_valid_selection(&mut self) {
        let Some(file) = &self.file else {
            self.selected = None;
            return;
        };
        if file.document.layout() == Layout::Layered && file.document.layer_count() > 0 {
            self.selected_layer = self.selected_layer.min(file.document.layer_count() - 1);
        } else {
            self.selected_layer = 0;
        }
        if self
            .selected
            .is_some_and(|id| file.document.transform(id).is_some())
        {
            if let Some(l) = self.selected.and_then(TransformId::layer) {
                self.selected_layer = l;
            }
            return;
        }
        let target_layer =
            (file.document.layout() == Layout::Layered).then_some(self.selected_layer);
        self.selected = file
            .document
            .transforms()
            .iter()
            .find(|t| t.id().layer() == target_layer && t.is_editable())
            .or_else(|| {
                file.document
                    .transforms()
                    .iter()
                    .find(|t| t.id().layer() == target_layer)
            })
            .or_else(|| file.document.transforms().iter().find(|t| t.is_editable()))
            .or_else(|| file.document.transforms().first())
            .map(|t| t.id());
        if let Some(l) = self.selected.and_then(TransformId::layer) {
            self.selected_layer = l;
        }
    }

    fn undo(&mut self) {
        if !self.is_dragging() && self.file.as_mut().is_some_and(|file| file.document.undo()) {
            let cur = (self.selected, self.selected_layer);
            if let Some((prev_sel, prev_layer)) = self.undo_selection.pop() {
                self.redo_selection.push(cur);
                self.selected = prev_sel;
                self.selected_layer = prev_layer;
            }
            self.ensure_valid_selection();
            self.fit_axis_extent_for_selected();
            self.notice = None;
            self.request_preview();
        }
    }

    fn redo(&mut self) {
        if !self.is_dragging() && self.file.as_mut().is_some_and(|file| file.document.redo()) {
            let cur = (self.selected, self.selected_layer);
            if let Some((next_sel, next_layer)) = self.redo_selection.pop() {
                self.undo_selection.push(cur);
                self.selected = next_sel;
                self.selected_layer = next_layer;
            }
            self.ensure_valid_selection();
            self.fit_axis_extent_for_selected();
            self.notice = None;
            self.request_preview();
        }
    }

    fn draw(&mut self, ui: &mut Ui) {
        self.input(ui.ctx());
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.footer(ui));
        egui::Panel::left("document")
            .exact_size(225.0)
            .show(ui, |ui| self.inspector(ui));
        egui::Panel::right("transform_inspector")
            .exact_size(295.0)
            .show(ui, |ui| self.right_inspector(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
        self.dialogs(ui.ctx());
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

mod actions;
mod canvas;
mod dialogs;
mod inspector;
mod right_inspector;
mod toolbar;

#[cfg(test)]
#[path = "../headless_ui_tests.rs"]
mod headless_ui_tests;

#[cfg(test)]
mod v2_pr1_editor_tests {
    use super::*;

    #[test]
    fn editor_create_confirm_save_resume_wheel_flush_and_mutation_guards() {
        let ctx = Context::default();
        let mut editor = Editor::new(ctx, None).unwrap();
        assert!(editor.file.is_none());

        // 1. Creating a template when no document is open installs immediately and marks dirty.
        editor.request_create(PendingCreate::Template(FlameTemplate::SierpinskiClassic));
        assert!(editor.dialog.is_none());
        assert!(editor.dirty());
        assert!(editor
            .file
            .as_ref()
            .unwrap()
            .document
            .xml()
            .contains("Sierpinski Classic"));

        // 2. Requesting another creation while dirty opens ConfirmCreate instead of discarding.
        let next_spec = PendingCreate::Random {
            seed: 777,
            solid: false,
        };
        editor.request_create(next_spec);
        assert!(matches!(editor.dialog, Some(Dialog::ConfirmCreate(s)) if s == next_spec));

        // 3. Save-copy flow from ConfirmCreate carries `then_create`, clears dirty, and resumes.
        let tmp = tempfile::tempdir().unwrap();
        let saved_path = tmp.path().join("saved-sierpinski.flame");
        editor.save_dialog_then(Some(next_spec));
        assert!(matches!(
            &editor.dialog,
            Some(Dialog::SaveCopy {
                then_create: Some(s),
                ..
            }) if *s == next_spec
        ));
        assert!(editor.save_copy(saved_path));
        assert!(!editor.dirty());
        editor.install_generated(next_spec);
        assert!(editor
            .file
            .as_ref()
            .unwrap()
            .document
            .xml()
            .contains("Random Flame 777"));
        assert!(editor.dirty());

        // 4. Opening New Flame during the wheel-zoom coalescing window flushes the zoom
        //    instead of discarding it.
        let orig_scale = editor.file.as_ref().unwrap().document.camera().scale;
        let mut wheel_drag = RootDrag::new_zoom(orig_scale);
        assert!(wheel_drag.apply_wheel_delta(120.0));
        editor.root_drag = Some((RootDragSource::Wheel, wheel_drag));
        editor.new_flame_dialog();
        assert!(matches!(editor.dialog, Some(Dialog::NewFlame { .. })));
        let new_scale = editor.file.as_ref().unwrap().document.camera().scale;
        assert!(
            new_scale > orig_scale,
            "pending wheel zoom must be flushed before opening New Flame dialog"
        );

        // 5. Mutation on a document with no mutable variations sets a notice without erroring.
        let no_mut_xml = "<flame size=\"100 100\" scale=\"30\" quality=\"10\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\"><xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" custom_id=\"42\" /></flame>";
        let no_mut_doc = rwildfire_flame_document::FlameDocument::open(no_mut_xml).unwrap();
        editor.install(OpenDocument::from_generated(no_mut_doc, "nomut.flame"));
        let rev0 = editor.file.as_ref().unwrap().document.revision();
        editor.mutate_strength = 0.05;
        editor.mutate_action(MutateKind::Variations);
        // Even if insertion doesn't fire at low strength, either rev incremented cleanly or notice set.
        if editor.file.as_ref().unwrap().document.revision() == rev0 {
            assert!(editor.notice.is_some());
        }
    }

    #[test]
    fn v2_pr2_editor_layer_selection_undo_cpu_delete_guard_and_preservation_no_clamp() {
        let ctx = Context::default();
        let pal = "FF8040".repeat(256);

        // 1. Opening a layered preservation document with `<layer weight="1.5">` and running
        //    an egui frame must NOT silently clamp weight or mark the clean file dirty.
        let tmp = tempfile::tempdir().unwrap();
        let pres_path = tmp.path().join("preserve-layer.flame");
        let pres_xml = format!(
            "<jwf-flame size=\"120 120\" scale=\"40\"><layer weight=\"1.5\" density=\"1.2\" visible=\"1\"><xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal}</palette></layer></jwf-flame>"
        );
        std::fs::write(&pres_path, &pres_xml).unwrap();
        let open_pres = OpenDocument::open(pres_path).unwrap();
        let mut editor = Editor::new(ctx.clone(), Some(open_pres)).unwrap();
        assert!(!editor.dirty());
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::Panel::left("test_left")
                .exact_size(225.0)
                .show(ui, |ui| editor.inspector(ui));
            egui::Panel::right("test_right")
                .exact_size(295.0)
                .show(ui, |ui| editor.right_inspector(ui));
        });
        out.textures_delta.clear();
        assert!(
            !editor.dirty(),
            "rendering Layer Manager on out-of-range weight=1.5 must NOT silently clamp/rewrite XML"
        );
        assert_eq!(editor.file.as_ref().unwrap().document.xml(), pres_xml);

        // 2. Duplicate Layer B (index 1 of 3) then Undo restores selection to Layer B (not Layer C).
        let three_layers = format!(
            "<jwf-flame name=\"3l\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"10\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <layer weight=\"1\" density=\"1\" visible=\"1\"><xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 -0.2 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal}</palette></layer>\n\
  <layer weight=\"0.8\" density=\"1\" visible=\"1\"><xform weight=\"1\" color=\"0.5\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal}</palette></layer>\n\
  <layer weight=\"0.6\" density=\"1\" visible=\"1\"><xform weight=\"1\" color=\"0.9\" coefs=\"0.5 0 0 0.5 0.2 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal}</palette></layer>\n\
</jwf-flame>\n"
        );
        let ldoc = rwildfire_flame_document::FlameDocument::open(&three_layers).unwrap();
        editor.install(OpenDocument::from_generated(ldoc, "three.flame"));
        editor.selected_layer = 1;
        editor.selected = Some(TransformId::layered(1, 0));
        editor.duplicate_layer_action(1);
        assert_eq!(editor.file.as_ref().unwrap().document.layer_count(), 4);
        assert_eq!(editor.selected_layer, 2);
        assert_eq!(editor.selected, Some(TransformId::layered(2, 0)));
        editor.undo();
        assert_eq!(editor.file.as_ref().unwrap().document.layer_count(), 3);
        assert_eq!(
            editor.selected_layer, 1,
            "undoing duplicate of layer 1 must restore selection to layer 1, not shift onto layer 2"
        );
        assert_eq!(editor.selected, Some(TransformId::layered(1, 0)));

        // 3. Drag::for_post returning to its starting point leaves absent `post` attribute absent.
        let mut plain_doc = FlameTemplate::SierpinskiClassic.build();
        let x0 = TransformId::ordinary(0);
        let mut pdrag = Drag::new_vertex(
            x0,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            rwildfire_flame_document::AffineVertex::XAxis,
            [100.0, 100.0],
            0.01,
        )
        .for_post();
        assert!(pdrag.move_to([120.0, 100.0]));
        assert!(pdrag.move_to([100.0, 100.0]));
        assert!(!pdrag.apply(&mut plain_doc).unwrap());
        assert!(plain_doc.transform(x0).unwrap().post_coefs().is_none());

        // 4. CPU-guarded deletion rejects removing a finalxform whose antialias_radius override
        //    makes the flame valid (`antialias_radius="-1"` on root, `antialias_radius="0.5"` on final).
        let aa_xml = format!(
            "<flame name=\"aa\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"10\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" antialias_radius=\"-1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" />\n\
  <finalxform color=\"0\" symmetry=\"1\" coefs=\"1 0 0 1 0 0\" antialias_radius=\"0.5\" linear3D=\"1\" />\n\
  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n\
</flame>\n"
        );
        let aadoc = rwildfire_flame_document::FlameDocument::open(&aa_xml).unwrap();
        editor.install(OpenDocument::from_generated(aadoc, "aa.flame"));
        editor.remove_final_transform_by_id_action(TransformId::ordinary_final());
        assert_eq!(
            editor
                .file
                .as_ref()
                .unwrap()
                .document
                .final_transforms()
                .len(),
            1,
            "CPU guard must reject deleting finalxform that breaks renderable flame"
        );
        assert!(matches!(editor.notice, Some((_, true))));
    }
}
