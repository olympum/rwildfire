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
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(112, 225, 222);
const X_AXIS_COLOR: Color32 = Color32::from_rgb(245, 118, 108);
const Y_AXIS_COLOR: Color32 = Color32::from_rgb(122, 228, 152);
const PALE: Color32 = Color32::from_rgb(216, 225, 237);
const WARN: Color32 = Color32::from_rgb(255, 195, 115);
const HANDLE_HIT_RADIUS: f32 = 13.0;
const DRAFT_DELAY: Duration = Duration::from_millis(35);
const WHEEL_COMMIT_DELAY: Duration = Duration::from_millis(220);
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
    drag: Option<Drag>,
    attr_drag: Option<(egui::Id, AttrDrag)>,
    root_drag: Option<(RootDragSource, RootDrag)>,
    wheel_commit_due: Option<Instant>,
    escape_this_frame: bool,
    variation_search: String,
    draft_due: Option<Instant>,
    pending_draft_xml: Option<String>,
    displayed_draft_xml: Option<String>,
    show_guides: bool,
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
            drag: None,
            attr_drag: None,
            root_drag: None,
            wheel_commit_due: None,
            escape_this_frame: false,
            variation_search: String::new(),
            draft_due: None,
            pending_draft_xml: None,
            displayed_draft_xml: None,
            show_guides: true,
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
        self.variation_search.clear();
        self.pending_draft_xml = None;
        self.displayed_draft_xml = None;
        self.notice = None;
        self.request_preview();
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
        let Some(file) = &mut self.file else { return };
        if let Err(error) = drag.apply(&mut file.document) {
            self.notice = Some((format!("Affine edit not applied: {error}"), true));
        }
        self.request_preview();
    }

    fn abort_drag(&mut self) {
        self.wheel_commit_due = None;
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
        let Some(file) = &mut self.file else { return };
        match op(&mut file.document) {
            Ok(true) => {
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
        let Some(file) = &mut self.file else { return };
        if let Err(error) = root_drag.apply(&mut file.document) {
            self.notice = Some((format!("Scene edit not applied: {error}"), true));
        } else {
            self.notice = None;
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

    fn ensure_valid_selection(&mut self) {
        let Some(file) = &self.file else {
            self.selected = None;
            return;
        };
        if self
            .selected
            .is_some_and(|id| file.document.transform(id).is_some())
        {
            return;
        }
        self.selected = file
            .document
            .transforms()
            .iter()
            .find(|t| t.is_editable())
            .or_else(|| file.document.transforms().first())
            .map(|t| t.id());
    }

    fn undo(&mut self) {
        if !self.is_dragging() && self.file.as_mut().is_some_and(|file| file.document.undo()) {
            self.ensure_valid_selection();
            self.notice = None;
            self.request_preview();
        }
    }

    fn redo(&mut self) {
        if !self.is_dragging() && self.file.as_mut().is_some_and(|file| file.document.redo()) {
            self.ensure_valid_selection();
            self.notice = None;
            self.request_preview();
        }
    }

    fn add_transform_action(&mut self) {
        if self.is_dragging() {
            return;
        }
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
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not add transform: {error}"), true));
            }
        }
    }

    fn duplicate_selected_transform(&mut self) {
        if self.is_dragging() {
            return;
        }
        let Some(id) = self.selected else { return };
        let Some(file) = &mut self.file else { return };
        match file.document.duplicate_transform(id) {
            Ok(new_id) => {
                self.selected = Some(new_id);
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not duplicate transform: {error}"), true));
            }
        }
    }

    fn delete_selected_transform(&mut self) {
        if self.is_dragging() {
            return;
        }
        let Some(id) = self.selected else { return };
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
                    file.document.transforms().first().map(|t| t.id())
                };
                self.notice = None;
                self.request_preview();
            }
            Err(error) => {
                self.notice = Some((format!("Could not delete transform: {error}"), true));
            }
        }
    }

    fn queue_throttled_draft(&mut self) {
        let can_preview = self
            .file
            .as_ref()
            .is_some_and(|file| Mode::for_document(&file.document).supported());
        if !can_preview {
            return;
        }
        self.invalidate_ready();
        if self.draft_due.is_none() {
            self.draft_due = Some(Instant::now() + DRAFT_DELAY);
        }
        if !self.status.active() {
            self.status = PreviewStatus::Queued;
        }
    }

    /// Checks whether an edit would turn an already-renderable flame into a CPU
    /// renderer rejection. If the current document already failed validation
    /// (e.g. an unsupported flame opened for lossless XML editing), edits remain allowed.
    fn check_candidate_renderable(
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

    fn stage_attr_drag(&mut self, widget_id: egui::Id, id: TransformId, attr: &str, value: f64) {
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

    fn commit_attr_drag(&mut self, expected_widget: egui::Id) {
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
        let Some(file) = &mut self.file else { return };
        if let Err(error) = attr_drag.apply(&mut file.document) {
            self.notice = Some((format!("Attribute edit not applied: {error}"), true));
        } else {
            self.notice = None;
        }
        self.request_preview();
    }

    fn commit_numeric_attr(&mut self, id: TransformId, attr: &str, value: f64) {
        if self.drag.is_some() {
            return;
        }
        self.attr_drag = None;
        let Some(file) = &self.file else { return };
        let mut candidate = match rwildfire_flame_document::FlameDocument::open(file.document.xml())
        {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
                return;
            }
        };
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
        let Some(file) = &mut self.file else { return };
        match file.document.set_xform_numeric_attr(id, attr, value) {
            Ok(true) => {
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Attribute edit not applied: {error}"), true));
            }
        }
    }

    fn add_variation_spec(&mut self, id: TransformId, spec: catalog::VariationSpec) {
        if self.is_dragging() {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut candidate = match rwildfire_flame_document::FlameDocument::open(file.document.xml())
        {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("Could not add variation: {error}"), true));
                return;
            }
        };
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
        let Some(file) = &mut self.file else { return };
        match file.document.add_xform_variation(
            id,
            spec.name,
            spec.default_amount,
            spec.extra_params,
        ) {
            Ok(true) => {
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not add variation: {error}"), true));
            }
        }
    }

    fn remove_variation_action(&mut self, id: TransformId, name: &str) {
        if self.is_dragging() {
            return;
        }
        let Some(file) = &self.file else { return };
        let mut candidate = match rwildfire_flame_document::FlameDocument::open(file.document.xml())
        {
            Ok(doc) => doc,
            Err(error) => {
                self.notice = Some((format!("Could not remove variation: {error}"), true));
                return;
            }
        };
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
        let Some(file) = &mut self.file else { return };
        match file.document.remove_xform_variation(id, name) {
            Ok(true) => {
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Could not remove variation: {error}"), true));
            }
        }
    }

    fn apply_selected_affine(
        &mut self,
        op: impl FnOnce(
            &mut rwildfire_flame_document::FlameDocument,
            TransformId,
        ) -> Result<bool, rwildfire_flame_document::DocumentError>,
    ) {
        if self.is_dragging() {
            return;
        }
        let Some(id) = self.selected else { return };
        let Some(file) = &mut self.file else { return };
        match op(&mut file.document, id) {
            Ok(true) => {
                self.notice = None;
                self.request_preview();
            }
            Ok(false) => {}
            Err(error) => {
                self.notice = Some((format!("Affine edit not applied: {error}"), true));
            }
        }
    }

    fn open_path(&mut self, path: PathBuf) -> bool {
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

    fn save_copy(&mut self, path: PathBuf) -> bool {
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

    fn open_dialog(&mut self) {
        self.flush_wheel_zoom();
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::Open(String::new()));
        self.dialog_focus = true;
    }

    fn new_flame_dialog(&mut self) {
        self.flush_wheel_zoom();
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::NewFlame {
            seed_input: self.random_seed.to_string(),
        });
        self.dialog_focus = true;
    }

    fn install_generated(&mut self, spec: PendingCreate) {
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

    fn request_create(&mut self, spec: PendingCreate) {
        self.flush_wheel_zoom();
        if self.dirty() {
            self.abort_drag();
            self.notice = None;
            self.dialog = Some(Dialog::ConfirmCreate(spec));
        } else {
            self.install_generated(spec);
        }
    }

    fn mutate_action(&mut self, kind: MutateKind) {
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

    fn save_dialog(&mut self) {
        self.save_dialog_then(None);
    }

    fn save_dialog_then(&mut self, then_create: Option<PendingCreate>) {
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

    fn export_dialog(&mut self) {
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

    fn export_hires_dialog(&mut self) {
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

    fn start_hires_export(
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

    fn apply_hires_outcome(&mut self, result: Result<export::HiresOutcome, String>) {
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

    fn cancel_hires_export(&mut self) {
        if let Some(already_done) = self.export_worker.cancel() {
            self.apply_hires_outcome(already_done);
        } else {
            self.exporting_hires = false;
            self.notice = Some(("Hi-res PNG export cancelled.".into(), false));
        }
    }

    fn export_preview(&mut self, path: PathBuf) -> bool {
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

    fn dialogs(&mut self, ctx: &Context) {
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

    fn input(&mut self, ctx: &Context) {
        self.escape_this_frame = false;
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && !self.close_allowed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.abort_drag();
            self.notice = None;
            self.dialog = Some(Dialog::Close);
            return;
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

    fn toolbar(&mut self, ui: &mut Ui) {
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

    fn inspector(&mut self, ui: &mut Ui) {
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
        ui.add_space(14.0);
        ui.separator();
        ui.heading("Transforms");
        ui.small("Select a transform to edit its affine triangle, properties, and variations.");
        ui.add_space(4.0);
        let not_dragging = !self.is_dragging();
        let can_add = not_dragging
            && (file.document.layout() == Layout::Ordinary || file.document.layer_count() > 0);
        if file.document.layout() == Layout::Layered && file.document.layer_count() > 0 {
            let layer_count = file.document.layer_count();
            self.selected_layer = self.selected_layer.min(layer_count - 1);
            ui.horizontal(|ui| {
                ui.small("Target layer:");
                for l in 0..layer_count {
                    if ui
                        .add_enabled(
                            not_dragging,
                            egui::Button::selectable(self.selected_layer == l, format!("{l}")),
                        )
                        .clicked()
                    {
                        self.selected_layer = l;
                    }
                }
            });
        }
        let can_delete = self.selected.is_some_and(|sel| {
            file.document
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
                    not_dragging && self.selected.is_some(),
                    egui::Button::new("Dup"),
                )
                .on_hover_text("Duplicate selected transform verbatim")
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
        egui::ScrollArea::vertical()
            .id_salt("transform_list")
            .max_height(260.0)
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
                    }
                }
            });
        match xform_action {
            Some(1) => self.add_transform_action(),
            Some(2) => self.duplicate_selected_transform(),
            Some(3) => self.delete_selected_transform(),
            _ => {}
        }
        ui.add_space(8.0);
        if ui
            .checkbox(&mut self.show_guides, "Show affine triangle canvas")
            .changed()
            && !self.show_guides
        {
            self.abort_drag();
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

    fn canvas(&mut self, ui: &mut Ui) {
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
        let screen_triangles: Vec<(TransformId, [f64; 6], [[f32; 2]; 3])> = self
            .file
            .as_ref()
            .map(|file| {
                file.document
                    .transforms()
                    .iter()
                    .filter_map(|transform| {
                        let base = transform.coefs()?;
                        let coefs = self
                            .drag
                            .as_ref()
                            .filter(|drag| drag.id == transform.id())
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
            })
            .unwrap_or_default();

        // Flush coalesced wheel-zoom gesture once its idle window expires.
        if let Some(due) = self.wheel_commit_due {
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.flush_wheel_zoom();
            } else {
                ui.ctx().request_repaint_after(wait);
            }
        }

        // Viewport mouse-wheel zoom (`scale`) coalesced into a single undo gesture with reciprocal factor.
        if response.hovered()
            && self.dialog.is_none()
            && self.drag.is_none()
            && self.attr_drag.is_none()
            && !matches!(
                self.root_drag,
                Some((RootDragSource::Viewport(_) | RootDragSource::Widget(_), _))
            )
            && self.file.is_some()
        {
            let scroll_y = ui.input(|input| input.smooth_scroll_delta.y);
            if scroll_y.is_finite() && scroll_y.abs() > 0.5 {
                let start_scale = self
                    .file
                    .as_ref()
                    .map_or(100.0, |f| f.document.camera().scale);
                let (_, drag) = self.root_drag.get_or_insert_with(|| {
                    (RootDragSource::Wheel, RootDrag::new_zoom(start_scale))
                });
                if drag.apply_wheel_delta(scroll_y) {
                    self.wheel_commit_due = Some(Instant::now() + WHEEL_COMMIT_DELAY);
                    self.queue_throttled_draft();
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
                                        self.drag = Some(Drag::new(
                                            id,
                                            [coefs[4], coefs[5]],
                                            [pointer.x, pointer.y],
                                            scale.recip(),
                                        ));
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
                                        let drag = if mods.shift && vertex != AffineVertex::Origin {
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
                            self.draft_due = Some(Instant::now() + DRAFT_DELAY);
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
                            self.draft_due = Some(Instant::now() + DRAFT_DELAY);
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
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.draft_due = None;
                self.submit_preview(PreviewStage::Draft);
            } else {
                ui.ctx().request_repaint_after(wait);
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
                        guides.add(egui::Shape::convex_polygon(
                            vec![o, x, y],
                            Color32::from_rgba_unmultiplied(112, 225, 222, 28),
                            Stroke::NONE,
                        ));
                        guides.line_segment([x, y], Stroke::new(1.25, PALE));
                        guides.line_segment([o, x], Stroke::new(2.0, X_AXIS_COLOR));
                        guides.line_segment([o, y], Stroke::new(2.0, Y_AXIS_COLOR));
                        // Centroid translate diamond
                        guides.circle_filled(centroid, 4.5, Color32::from_rgb(18, 30, 40));
                        guides.circle_stroke(centroid, 4.5, Stroke::new(1.5, ACCENT));
                        // Vertex handles O, X, Y
                        for (pt, color, label) in [
                            (o, ACCENT, "O"),
                            (x, X_AXIS_COLOR, "X"),
                            (y, Y_AXIS_COLOR, "Y"),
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

    fn right_inspector(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.heading("Inspector");
        let Some(file) = &self.file else {
            ui.label("Open a flame to inspect transforms and scene settings.");
            return;
        };
        let is_solid = file.document.is_solid();
        let layout = file.document.layout();
        let doc_gen = self.doc_generation;
        let doc_rev = file.document.revision();
        let selected_id = self.selected;
        let selected_tf = selected_id.and_then(|id| {
            file.document.transform(id).map(|tf| {
                (
                    id,
                    tf.coefs(),
                    tf.weight().unwrap_or(0.5),
                    tf.color().unwrap_or(0.0),
                    tf.symmetry().unwrap_or(0.0),
                    tf.opacity().unwrap_or(1.0),
                    tf.variations(),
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
            StageRootDrag(egui::Id, RootScalarTarget, f64),
            CommitRootDrag(egui::Id),
            CommitRootDirect(RootScalarTarget, f64),
            ResetCamera,
            SwitchSingleColorBg,
            RotatePalette(Option<usize>, i32),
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
                        cur_weight,
                        cur_color,
                        cur_symmetry,
                        cur_opacity,
                        variations,
                    )) = &selected_tf
                    {
                        let id = *id;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(id.to_string()).strong().color(ACCENT));
                            if is_solid {
                                ui.colored_label(WARN, "Solid 3D");
                            }
                        });
                        egui::Grid::new("xform_props_grid")
                            .num_columns(2)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                for (label, attr, cur, range, speed) in [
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
                                ] {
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
                                .filter(|drag| drag.id == id)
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

                // === SECTION D: Palette ===
                ui.add_space(6.0);
                ui.separator();
                egui::CollapsingHeader::new(egui::RichText::new("Palette").strong().color(PALE))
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
                                                .add_enabled(
                                                    !is_any_dragging,
                                                    egui::Button::new(lbl),
                                                )
                                                .clicked()
                                            {
                                                actions.push(InspectorAction::RotatePalette(
                                                    palette_layer,
                                                    delta,
                                                ));
                                            }
                                        }
                                    });
                                }
                                Err(reason) => {
                                    ui.small(format!(
                                        "Display only (rotation unavailable: {reason})"
                                    ));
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
            && (!saw_active_root_widget || !primary_down || escape_pressed)
        {
            self.abort_drag();
        }
    }

    fn footer(&self, ui: &mut Ui) {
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
            if let Some((message, is_error)) = &self.notice {
                ui.separator();
                ui.colored_label(if *is_error { WARN } else { PALE }, message);
            }
        });
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
}
