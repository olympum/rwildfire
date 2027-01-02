// SPDX-License-Identifier: GPL-3.0-or-later
use crate::catalog;
use crate::document::{
    apply_root_scalar, viewport_pan_mapping, AttrDrag, Drag, OpenDocument, RootDrag,
    RootScalarTarget,
};
use crate::export::{self, ExportWorker, HiresRequest, PinnedOutputDir, ReadyPreview};
use crate::preview::{self, Mode, PreviewStage, Snapshot, Worker};
use crate::render_queue::{ExportPreset, QueueJobStatus, RenderQueueWorker};
use crate::thumbnails::{ThumbnailCache, ThumbnailEntry, ThumbnailKey, ThumbnailWorker};
use eframe::egui::{self, pos2, vec2, Color32, Context, Key, Modifiers, Pos2, Rect, Stroke, Ui};
use rwildfire_cpu::{default_render_threads, MAX_RENDER_THREADS};
use rwildfire_flame_document::{
    format_map_palette, format_ugr_palette, generate_random_flame, gradient_from_stops,
    next_gap_stop_position, parse_map_palette, parse_ugr_palette, sample_stops_from_rgb,
    AffineVertex, CameraSettings, Diagnostic, FlameTemplate, GradientStop, Layout, PalettePreset,
    SolidShadowType, TransformId, MAX_PACK_FLAMES, MAX_PALETTE_FILE_BYTES,
};
use std::collections::{HashMap, HashSet};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaletteExportFormat {
    Map,
    Ugr,
}

impl PaletteExportFormat {
    const fn extension(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Ugr => "ugr",
        }
    }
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
    ImportPalette {
        path: String,
        layer: Option<usize>,
    },
    ExportPalette {
        path: String,
        format: PaletteExportFormat,
        layer: Option<usize>,
    },
    DropOpen(PathBuf),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PackAction {
    Select(usize),
    Duplicate,
    Delete(usize),
    Move(usize, usize),
}

#[derive(Clone, Debug)]
pub(super) struct PaletteDraft {
    pub(super) hsbc: [f64; 4],
    pub(super) stops: Vec<GradientStop>,
}

#[derive(Clone, Copy, Debug)]
struct SelectionStep {
    before: (Option<TransformId>, usize),
    after: (Option<TransformId>, usize),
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
    thumbnail_worker: ThumbnailWorker,
    thumbnail_cache: ThumbnailCache,
    thumbnail_textures: HashMap<ThumbnailKey, egui::TextureHandle>,
    pack_thumb_keys_cache: Option<(u64, u64, bool, bool, Vec<ThumbnailKey>)>,
    render_queue: RenderQueueWorker,
    queue_preset: ExportPreset,
    queue_out_dir: String,
    queue_out_dir_default: Option<PathBuf>,
    queue_width: String,
    queue_height: String,
    queue_quality: String,
    queue_threads: usize,
    queue_rgba: bool,
    closing: bool,
    exporting_hires: bool,
    texture: Option<egui::TextureHandle>,
    palette_texture: Option<([[u8; 3]; 256], egui::TextureHandle)>,
    stop_preview_texture: Option<([[u8; 3]; 256], egui::TextureHandle)>,
    palette_drafts: HashMap<(usize, Option<usize>), PaletteDraft>,
    ready: Option<ReadyPreview>,
    revision: u64,
    status: PreviewStatus,
    selected: Option<TransformId>,
    selected_layer: usize,
    undo_selection: Vec<SelectionStep>,
    redo_selection: Vec<SelectionStep>,
    pending_pack_action: Option<PackAction>,
    surrender_focus_next_frame: bool,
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
        let export_ctx = ctx.clone();
        let export_worker = ExportWorker::spawn(move || export_ctx.request_repaint())?;
        let thumb_ctx = ctx.clone();
        let thumbnail_worker = ThumbnailWorker::spawn(move || thumb_ctx.request_repaint())?;
        let queue_ctx = ctx.clone();
        let render_queue = RenderQueueWorker::spawn(move || queue_ctx.request_repaint())?;
        let (def_w, def_h, def_q, def_rgba) = ExportPreset::Hd1080p.defaults().unwrap();
        let mut editor = Self {
            file: None,
            doc_generation: 0,
            initial_camera: None,
            worker,
            export_worker,
            thumbnail_worker,
            thumbnail_cache: ThumbnailCache::default(),
            thumbnail_textures: HashMap::new(),
            pack_thumb_keys_cache: None,
            render_queue,
            queue_preset: ExportPreset::Hd1080p,
            queue_out_dir: ".".into(),
            queue_out_dir_default: Some(PathBuf::from(".")),
            queue_width: def_w.to_string(),
            queue_height: def_h.to_string(),
            queue_quality: def_q.to_string(),
            queue_threads: default_render_threads(),
            queue_rgba: def_rgba,
            closing: false,
            exporting_hires: false,
            texture: None,
            palette_texture: None,
            stop_preview_texture: None,
            palette_drafts: HashMap::new(),
            ready: None,
            revision: 0,
            status: PreviewStatus::Idle,
            selected: None,
            selected_layer: 0,
            undo_selection: Vec::new(),
            redo_selection: Vec::new(),
            pending_pack_action: None,
            surrender_focus_next_frame: false,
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
        self.thumbnail_worker.cancel_all();
        self.thumbnail_cache.clear_in_flight();
        self.pack_thumb_keys_cache = None;
        self.cpu_no_denoising = false;
        if let Some(parent) = file.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            self.queue_out_dir_default = Some(parent.to_path_buf());
            self.queue_out_dir = parent.to_string_lossy().into_owned();
        }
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
        self.stop_preview_texture = None;
        self.palette_drafts.clear();
        self.pending_pack_action = None;
        self.surrender_focus_next_frame = true;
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
        if self.closing {
            return;
        }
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
                    let xml = draft.active_flame_xml().to_owned();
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
                    let xml = draft.active_flame_xml().to_owned();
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
                    let xml = draft.active_flame_xml().to_owned();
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
                file.document.active_flame_xml().to_owned(),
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
            && self.file.as_ref().is_some_and(|f| {
                self.displayed_draft_xml.as_deref() == Some(f.document.active_flame_xml())
            });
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
        let mut candidate = file.document.clone_without_history();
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

    #[cfg(test)]
    pub(super) fn palette_draft_mut(
        &mut self,
        flame_idx: usize,
        layer: Option<usize>,
        rgb: &[[u8; 3]; 256],
    ) -> &mut PaletteDraft {
        self.palette_drafts
            .entry((flame_idx, layer))
            .or_insert_with(|| PaletteDraft {
                hsbc: [0.0; 4],
                stops: sample_stops_from_rgb(rgb, 4),
            })
    }

    fn record_undo_selection(&mut self, prev: (Option<TransformId>, usize)) {
        let after = (self.selected, self.selected_layer);
        self.undo_selection.push(SelectionStep {
            before: prev,
            after,
        });
        if let Some(file) = &self.file {
            let max_len = file.document.undo_len();
            if self.undo_selection.len() > max_len {
                let excess = self.undo_selection.len() - max_len;
                self.undo_selection.drain(..excess);
            }
        }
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

    pub(super) fn sync_active_flame_view_state(
        &mut self,
        reset_selection: bool,
        clear_palette_drafts: bool,
    ) {
        let Some(file) = &self.file else {
            self.selected = None;
            return;
        };
        if reset_selection {
            self.selected = file
                .document
                .transforms()
                .iter()
                .find(|t| t.is_editable())
                .or_else(|| file.document.transforms().first())
                .map(|t| t.id());
            self.selected_layer = self.selected.and_then(TransformId::layer).unwrap_or(0);
        }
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
        self.initial_camera = Some(file.document.camera());
        self.doc_generation = self.doc_generation.wrapping_add(1);
        self.palette_texture = None;
        self.stop_preview_texture = None;
        if clear_palette_drafts {
            self.palette_drafts.clear();
        }
        self.displayed_draft_xml = None;
        self.edit_post_on_canvas = false;
        self.surrender_focus_next_frame = true;
        self.ensure_valid_selection();
        self.fit_axis_extent_for_selected();
    }

    fn active_palette_key(&self) -> Option<(usize, Option<usize>)> {
        let file = self.file.as_ref()?;
        let layer = match file.document.layout() {
            Layout::Ordinary => None,
            Layout::Layered => {
                let lc = file.document.layer_count();
                (lc > 0).then(|| self.selected_layer.min(lc - 1))
            }
        };
        Some((file.document.active_flame_index(), layer))
    }

    fn undo(&mut self) {
        if self.is_dragging() {
            return;
        }
        let before = self
            .file
            .as_ref()
            .map(|f| (f.document.active_flame_index(), f.document.is_pack()));
        let before_pal = self.active_palette_key().and_then(|(fi, l)| {
            self.file
                .as_ref()
                .and_then(|f| f.document.palette_rgb(l).map(|rgb| (fi, l, rgb)))
        });
        if self.file.as_mut().is_some_and(|file| file.document.undo()) {
            let structural = self
                .file
                .as_ref()
                .is_some_and(|f| f.document.last_history_was_pack_structural());
            if let Some(step) = self.undo_selection.pop() {
                self.selected = step.before.0;
                self.selected_layer = step.before.1;
                self.redo_selection.push(step);
            }
            let after = self
                .file
                .as_ref()
                .map(|f| (f.document.active_flame_index(), f.document.is_pack()));
            if structural || before != after {
                self.sync_active_flame_view_state(false, structural);
            } else {
                self.ensure_valid_selection();
                self.fit_axis_extent_for_selected();
                if let Some((fi, l, prev_rgb)) = before_pal {
                    let after_rgb = self.file.as_ref().and_then(|f| f.document.palette_rgb(l));
                    if after_rgb != Some(prev_rgb) {
                        self.palette_drafts.remove(&(fi, l));
                    }
                }
            }
            self.notice = None;
            self.request_preview();
        }
    }

    fn redo(&mut self) {
        if self.is_dragging() {
            return;
        }
        let before = self
            .file
            .as_ref()
            .map(|f| (f.document.active_flame_index(), f.document.is_pack()));
        let before_pal = self.active_palette_key().and_then(|(fi, l)| {
            self.file
                .as_ref()
                .and_then(|f| f.document.palette_rgb(l).map(|rgb| (fi, l, rgb)))
        });
        if self.file.as_mut().is_some_and(|file| file.document.redo()) {
            let structural = self
                .file
                .as_ref()
                .is_some_and(|f| f.document.last_history_was_pack_structural());
            if let Some(step) = self.redo_selection.pop() {
                self.selected = step.after.0;
                self.selected_layer = step.after.1;
                self.undo_selection.push(step);
            }
            let after = self
                .file
                .as_ref()
                .map(|f| (f.document.active_flame_index(), f.document.is_pack()));
            if structural || before != after {
                self.sync_active_flame_view_state(false, structural);
            } else {
                self.ensure_valid_selection();
                self.fit_axis_extent_for_selected();
                if let Some((fi, l, prev_rgb)) = before_pal {
                    let after_rgb = self.file.as_ref().and_then(|f| f.document.palette_rgb(l));
                    if after_rgb != Some(prev_rgb) {
                        self.palette_drafts.remove(&(fi, l));
                    }
                }
            }
            self.notice = None;
            self.request_preview();
        }
    }

    pub(super) fn poll_thumbnails(&mut self, ctx: &Context) {
        let completed = self.thumbnail_worker.drain_completed();
        let had_any = !completed.is_empty();
        for (key, outcome) in completed {
            match outcome {
                Ok(frame) => {
                    let image = egui::ColorImage::from_rgb(frame.size, &frame.rgb);
                    let evicted = self.thumbnail_cache.insert(key, ThumbnailEntry::Ready);
                    if let Some(old_key) = evicted {
                        self.thumbnail_textures.remove(&old_key);
                    }
                    let handle = ctx.load_texture(
                        format!("pack_thumb_{key:?}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.thumbnail_textures.insert(key, handle);
                }
                Err(err) => {
                    let evicted = self
                        .thumbnail_cache
                        .insert(key, ThumbnailEntry::Failed(err));
                    if let Some(old_key) = evicted {
                        self.thumbnail_textures.remove(&old_key);
                    }
                }
            }
        }
        if had_any {
            ctx.request_repaint();
        }
    }

    /// Synchronizes background pack thumbnail jobs with the current document's pack flames,
    /// cancelling stale jobs on edit/reorder/mode switch and enqueueing cache misses.
    /// Reuses cached keys in O(1) while `(doc_generation, revision, cpu_no_denoising)` is
    /// unchanged and hashes raw slices + namespaces with zero per-frame XML copies.
    pub(super) fn sync_pack_thumbnails(&mut self) -> Vec<ThumbnailKey> {
        if self.closing {
            return Vec::new();
        }
        let Some(file) = &self.file else {
            self.pack_thumb_keys_cache = None;
            self.thumbnail_worker.cancel_all();
            self.thumbnail_cache.clear_in_flight();
            return Vec::new();
        };
        if !file.document.is_pack() {
            self.pack_thumb_keys_cache = None;
            self.thumbnail_worker.cancel_all();
            self.thumbnail_cache.clear_in_flight();
            return Vec::new();
        }
        let doc_gen = self.doc_generation;
        let doc_rev = file.document.revision();
        let cpu_no_denoising = self.cpu_no_denoising;

        if let Some((cg, cr, cnd, has_backdrop, ref cached_keys)) = self.pack_thumb_keys_cache {
            if cg == doc_gen && cr == doc_rev && cnd == cpu_no_denoising && !has_backdrop {
                return cached_keys.clone();
            }
        }

        let pack_flames = file.document.pack_flames().to_vec();
        let namespaces = file.document.pack_namespaces();
        let doc_dir = file
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let path = file.path.clone();
        let mut keys = Vec::with_capacity(pack_flames.len());
        let mut has_any_backdrop = false;
        let mut missing_indices: Vec<(ThumbnailKey, usize, bool)> = Vec::new();
        for info in &pack_flames {
            let raw = file
                .document
                .pack_flame_raw_xml(info.index)
                .unwrap_or_default();
            let stamp = preview::backdrop_cache_stamp(&path, raw);
            if stamp.is_some() {
                has_any_backdrop = true;
            }
            let key =
                ThumbnailKey::from_flame_parts(raw, namespaces, doc_dir, cpu_no_denoising, stamp);
            keys.push(key);
            if self.thumbnail_cache.get(key).is_none() && !self.thumbnail_cache.is_in_flight(key) {
                missing_indices.push((key, info.index, info.solid));
            }
        }
        let keep_keys: HashSet<ThumbnailKey> = keys.iter().copied().collect();
        self.thumbnail_worker.cancel_stale(&keep_keys);
        self.thumbnail_cache.retain_in_flight(&keep_keys);
        for (key, index, solid) in missing_indices {
            let mode = if solid {
                Mode::ExperimentalSolid
            } else {
                Mode::Ordinary
            };
            if !mode.supported() {
                let evicted = self.thumbnail_cache.insert(
                    key,
                    ThumbnailEntry::Failed(mode.unavailable_reason().into()),
                );
                if let Some(old_key) = evicted {
                    self.thumbnail_textures.remove(&old_key);
                }
                continue;
            }
            let Some(xml) = file.document.pack_flame_xml(index) else {
                continue;
            };
            let snapshot =
                Snapshot::from_flame_xml(xml, &path, solid).with_cpu_no_denoising(cpu_no_denoising);
            if self.thumbnail_worker.enqueue(key, snapshot) {
                self.thumbnail_cache.mark_in_flight(key);
            }
        }
        self.pack_thumb_keys_cache = Some((
            doc_gen,
            doc_rev,
            cpu_no_denoising,
            has_any_backdrop,
            keys.clone(),
        ));
        keys
    }

    pub(super) fn apply_queue_preset(&mut self, preset: ExportPreset) {
        self.queue_preset = preset;
        if let Some((w, h, q, rgba)) = preset.defaults() {
            self.queue_width = w.to_string();
            self.queue_height = h.to_string();
            self.queue_quality = q.to_string();
            self.queue_rgba = rgba;
        }
    }

    pub(super) fn parse_queue_settings(
        &self,
    ) -> Result<(PinnedOutputDir, usize, usize, usize, usize, bool), String> {
        let out_dir = if let Some(ref native_default) = self.queue_out_dir_default {
            native_default.clone()
        } else {
            let dir_str = self.queue_out_dir.trim();
            if dir_str.is_empty() {
                return Err("Output directory cannot be empty.".into());
            }
            PathBuf::from(dir_str)
        };
        let pinned_dir = PinnedOutputDir::open(&out_dir)?;
        let width: usize = self
            .queue_width
            .trim()
            .parse()
            .map_err(|_| "Queue width must be a positive integer.".to_owned())?;
        let height: usize = self
            .queue_height
            .trim()
            .parse()
            .map_err(|_| "Queue height must be a positive integer.".to_owned())?;
        let quality: usize = self
            .queue_quality
            .trim()
            .parse()
            .map_err(|_| "Queue quality must be a positive integer.".to_owned())?;
        if width == 0
            || height == 0
            || width > export::MAX_HIRES_EDGE
            || height > export::MAX_HIRES_EDGE
            || quality == 0
        {
            return Err(format!(
                "Queue width/height must be 1..={} and quality >= 1.",
                export::MAX_HIRES_EDGE
            ));
        }
        let threads = self.queue_threads.clamp(1, MAX_RENDER_THREADS);
        Ok((pinned_dir, width, height, quality, threads, self.queue_rgba))
    }

    pub(super) fn enqueue_active_to_render_queue(&mut self) -> Result<u64, String> {
        if self.closing {
            return Err("Editor is closing.".into());
        }
        let Some(file) = &self.file else {
            return Err("Open a flame before enqueueing a render.".into());
        };
        let (pinned_dir, width, height, quality, threads, rgba) = self.parse_queue_settings()?;
        let snapshot = Snapshot::new(&file.document, &file.path)
            .with_cpu_no_denoising(self.cpu_no_denoising)
            .with_threads(threads);
        // Fast, zero-backdrop-IO validation of dimensions, quality, oversample, 200M cap & RGBA.
        preview::validate_queue_request_fast(&snapshot, width, height, quality, rgba)?;
        let stem = file
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("flame");
        let active_idx = file.document.active_flame_index();
        let pack_index = file.document.is_pack().then_some(active_idx);
        let flame_name = file
            .document
            .pack_flames()
            .get(active_idx)
            .and_then(|info| info.name.as_deref());
        let label = match (pack_index, flame_name) {
            (Some(idx), Some(name)) => format!("#{} · {name}", idx + 1),
            (Some(idx), None) => format!("#{} · {stem}", idx + 1),
            (None, Some(name)) => name.to_owned(),
            (None, None) => stem.to_owned(),
        };
        let (id, destination) = self.render_queue.enqueue_unique(
            label, pinned_dir, stem, pack_index, flame_name, snapshot, width, height, quality, rgba,
        )?;
        self.notice = Some((
            format!("Queued render #{id} → {}", destination.display()),
            false,
        ));
        Ok(id)
    }

    pub(super) fn enqueue_all_pack_to_render_queue(&mut self) -> Result<usize, String> {
        if self.closing {
            return Err("Editor is closing.".into());
        }
        let Some(file) = &self.file else {
            return Err("Open a flame pack before enqueueing all flames.".into());
        };
        let (pinned_dir, width, height, quality, threads, rgba) = self.parse_queue_settings()?;
        let stem = file
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("pack")
            .to_owned();
        let pack_flames = file.document.pack_flames().to_vec();
        let mut enqueued = 0usize;
        let mut skipped = 0usize;
        let mut capacity_dropped = 0usize;
        let mut last_err: Option<String> = None;
        for (pos, info) in pack_flames.iter().enumerate() {
            let mode = if info.solid {
                Mode::ExperimentalSolid
            } else {
                Mode::Ordinary
            };
            if !mode.supported() {
                skipped += 1;
                last_err = Some(mode.unavailable_reason().into());
                continue;
            }
            if rgba && info.solid {
                skipped += 1;
                last_err = Some("RGBA transparent export is ordinary-only".into());
                continue;
            }
            let Some(xml) = file.document.pack_flame_xml(info.index) else {
                skipped += 1;
                continue;
            };
            // Keep per-entry parsing/backdrop validation off the UI thread: the background
            // worker validates & renders each entry sequentially and reports any per-entry error.
            let snapshot = Snapshot::from_flame_xml(xml, &file.path, info.solid)
                .with_cpu_no_denoising(self.cpu_no_denoising)
                .with_threads(threads);
            let label = match info.name.as_deref() {
                Some(name) => format!("#{} · {name}", info.index + 1),
                None => format!("#{} · {stem}", info.index + 1),
            };
            match self.render_queue.enqueue_unique(
                label,
                pinned_dir.clone(),
                &stem,
                Some(info.index),
                info.name.as_deref(),
                snapshot,
                width,
                height,
                quality,
                rgba,
            ) {
                Ok(_) => enqueued += 1,
                Err(err) => {
                    capacity_dropped = pack_flames.len() - pos;
                    last_err = Some(err);
                    break;
                }
            }
        }
        if enqueued == 0 {
            let reason = last_err.unwrap_or_else(|| "no flames could be queued".into());
            return Err(reason);
        }
        let not_queued = skipped + capacity_dropped;
        if not_queued > 0 {
            let note = last_err.map(|e| format!(" ({e})")).unwrap_or_default();
            self.notice = Some((
                format!("Queued {enqueued} pack flame(s); {not_queued} not queued{note}."),
                capacity_dropped > 0,
            ));
        } else {
            self.notice = Some((format!("Queued all {enqueued} pack flame(s)."), false));
        }
        Ok(enqueued)
    }

    pub(super) fn begin_shutdown(&mut self) {
        self.closing = true;
        self.worker.cancel();
        self.export_worker.cancel();
        self.thumbnail_worker.cancel_all();
        self.render_queue.cancel_all();
    }

    fn draw(&mut self, ui: &mut Ui) {
        if self.surrender_focus_next_frame {
            self.surrender_focus_next_frame = false;
            ui.ctx().memory_mut(|mem| {
                if let Some(id) = mem.focused() {
                    mem.surrender_focus(id);
                }
            });
        }
        self.input(ui.ctx());
        self.poll_thumbnails(ui.ctx());
        if self.render_queue.has_active_jobs() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.footer(ui));
        egui::Panel::left("document")
            .exact_size(225.0)
            .show(ui, |ui| self.inspector(ui));
        egui::Panel::right("transform_inspector")
            .exact_size(295.0)
            .show(ui, |ui| self.right_inspector(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
        // Execute queued pack-browser actions AFTER both inspectors have finished
        // committing any same-frame focus-loss edits for the previous active flame.
        if let Some(action) = self.pending_pack_action.take() {
            ui.ctx().memory_mut(|mem| {
                if let Some(id) = mem.focused() {
                    mem.surrender_focus(id);
                }
            });
            match action {
                PackAction::Select(idx) => self.select_pack_flame_action(idx),
                PackAction::Duplicate => self.duplicate_pack_flame_action(),
                PackAction::Delete(idx) => self.delete_pack_flame_action(idx),
                PackAction::Move(from, to) => self.move_pack_flame_action(from, to),
            }
        }
        self.dialogs(ui.ctx());
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        // Signal EVERY background worker to cancel before Rust drops and joins fields in order.
        self.begin_shutdown();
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

    #[test]
    fn v3_pr2_editor_palette_studio_and_flame_pack_flows() {
        let ctx = Context::default();
        let tmp = tempfile::tempdir().unwrap();

        // 1. Build a 2-flame pack (ordinary + solid) and open from disk.
        let ord = FlameTemplate::SierpinskiClassic.build();
        let sld = FlameTemplate::SolidSculpt.build();
        let ord_xml = ord.xml().to_owned();
        let sld_xml = sld.xml().to_owned();
        let pack_xml = format!("<flames>\n{ord_xml}\n{sld_xml}\n</flames>\n");
        let pack_path = tmp.path().join("pack.flame");
        std::fs::write(&pack_path, &pack_xml).unwrap();

        let open_pack = OpenDocument::open(pack_path).unwrap();
        let mut editor = Editor::new(ctx.clone(), Some(open_pack)).unwrap();
        assert!(!editor.dirty());
        assert!(editor.file.as_ref().unwrap().document.is_pack());
        assert_eq!(
            editor.file.as_ref().unwrap().document.pack_flames().len(),
            2
        );

        // Validate Snapshot renders active flame XML cleanly for both flame 0 and flame 1.
        let snap0 = Snapshot::new(
            &editor.file.as_ref().unwrap().document,
            &editor.file.as_ref().unwrap().path,
        );
        assert!(preview::validate_snapshot(&snap0).is_ok());

        // Switching active flame does NOT dirty the file and switches mode to Solid.
        editor.select_pack_flame_action(1);
        assert!(!editor.dirty());
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            1
        );
        assert!(editor.file.as_ref().unwrap().document.is_solid());
        let snap1 = Snapshot::new(
            &editor.file.as_ref().unwrap().document,
            &editor.file.as_ref().unwrap().path,
        );
        assert!(preview::validate_snapshot(&snap1).is_ok());

        // Editing flame #1's palette via Palette Studio preserves flame #0 verbatim.
        editor.apply_root_edit("Ocean", |doc| {
            doc.apply_palette_preset(None, PalettePreset::Ocean)
        });
        assert!(editor.dirty());
        assert!(editor
            .file
            .as_ref()
            .unwrap()
            .document
            .xml()
            .contains(&ord_xml));
        assert_eq!(
            editor.file.as_ref().unwrap().document.palette_rgb(None),
            Some(PalettePreset::Ocean.rgb())
        );

        // Export .map and .ugr with no-clobber safety, then import back into flame #0.
        let map_path = tmp.path().join("ocean.map");
        let ugr_path = tmp.path().join("ocean.ugr");
        assert!(editor.export_palette_to_path(map_path.clone(), PaletteExportFormat::Map, None));
        assert!(
            !editor.export_palette_to_path(map_path.clone(), PaletteExportFormat::Map, None),
            "palette export must never overwrite an existing file"
        );
        assert!(editor.export_palette_to_path(ugr_path.clone(), PaletteExportFormat::Ugr, None));

        editor.select_pack_flame_action(0);
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            0
        );
        assert!(editor.import_palette_from_path(map_path, None));
        assert_eq!(
            editor.file.as_ref().unwrap().document.palette_rgb(None),
            Some(PalettePreset::Ocean.rgb())
        );
        assert!(editor.import_palette_from_path(ugr_path, None));
        // Invalid palette file fails closed without modifying XML.
        let bad_pal = tmp.path().join("bad.map");
        std::fs::write(&bad_pal, "not a palette\n").unwrap();
        let before_bad = editor.file.as_ref().unwrap().document.xml().to_owned();
        assert!(!editor.import_palette_from_path(bad_pal, None));
        assert_eq!(editor.file.as_ref().unwrap().document.xml(), before_bad);

        // Duplicate, reorder across distinct flames, delete, and undo back to clean original pack bytes.
        editor.duplicate_pack_flame_action();
        assert_eq!(
            editor.file.as_ref().unwrap().document.pack_flames().len(),
            3
        );
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            1
        );
        editor.move_pack_flame_action(1, 2);
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            2
        );
        editor.delete_pack_flame_action(2);
        assert_eq!(
            editor.file.as_ref().unwrap().document.pack_flames().len(),
            2
        );
        while editor.file.as_ref().unwrap().document.can_undo() {
            editor.undo();
        }
        assert_eq!(editor.file.as_ref().unwrap().document.xml(), pack_xml);
        assert!(!editor.dirty());

        // Render one full egui frame showing both Flame Pack Browser and Palette Studio.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            editor.draw(ui);
        });
        out.textures_delta.clear();

        // 2. Hi-res PNG render on nonzero pack entry (#1 Solid) matches standalone render byte-for-byte.
        editor.select_pack_flame_action(1);
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        let pack_snap = Snapshot::new(
            &editor.file.as_ref().unwrap().document,
            &editor.file.as_ref().unwrap().path,
        )
        .with_threads(1);
        let solo_snap = Snapshot::new(&sld, &tmp.path().join("solo-solid.flame")).with_threads(1);
        let pack_frame = preview::render_hires(&pack_snap, 64, 48, 4, &cancelled).unwrap();
        let solo_frame = preview::render_hires(&solo_snap, 64, 48, 4, &cancelled).unwrap();
        assert_eq!(pack_frame.size, solo_frame.size);
        assert_eq!(pack_frame.rgb, solo_frame.rgb);

        // 3. Delete active index 0 of [A, B] -> B becomes index 0 -> Undo restores A at index 0
        //    AND refreshes initial_camera + bumps doc_generation + clears stale drafts.
        editor.select_pack_flame_action(0);
        let cam_a = editor.initial_camera.unwrap();
        let gen_before_del = editor.doc_generation;
        editor.delete_pack_flame_action(0);
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            0
        );
        let cam_b = editor.initial_camera.unwrap();
        assert_ne!(cam_a, cam_b);
        editor.undo();
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            0
        );
        assert_eq!(
            editor.initial_camera.unwrap(),
            cam_a,
            "undoing delete of index 0 must refresh initial_camera back to A"
        );
        assert!(editor.doc_generation > gen_before_del + 1);

        // 4. Per-flame Palette Studio drafts stay isolated; rejected preset never overwrites draft stops.
        let rgb0 = editor
            .file
            .as_ref()
            .unwrap()
            .document
            .palette_rgb(None)
            .unwrap();
        editor.palette_draft_mut(0, None, &rgb0).hsbc[0] = 45.0;
        editor.select_pack_flame_action(1);
        let rgb1 = editor
            .file
            .as_ref()
            .unwrap()
            .document
            .palette_rgb(None)
            .unwrap();
        assert_eq!(
            editor.palette_draft_mut(1, None, &rgb1).hsbc[0],
            0.0,
            "flame 0 HSBC draft must not leak onto flame 1"
        );

        // 5. Export refuses mismatched extension and existing/dangling symlinks without touching target.
        let bad_ext = tmp.path().join("wrong.map");
        assert!(!editor.export_palette_to_path(bad_ext, PaletteExportFormat::Ugr, None));
        #[cfg(unix)]
        {
            let target = tmp.path().join("keep-target.map");
            std::fs::write(&target, b"keep-bytes").unwrap();
            let existing_link = tmp.path().join("existing-link.map");
            std::os::unix::fs::symlink(&target, &existing_link).unwrap();
            assert!(!editor.export_palette_to_path(existing_link, PaletteExportFormat::Map, None));
            assert_eq!(std::fs::read(&target).unwrap(), b"keep-bytes");

            let dangling_link = tmp.path().join("dangling-link.map");
            std::os::unix::fs::symlink(tmp.path().join("nonexistent-target.map"), &dangling_link)
                .unwrap();
            assert!(!editor.export_palette_to_path(dangling_link, PaletteExportFormat::Map, None));
            assert!(!tmp.path().join("nonexistent-target.map").exists());
        }

        // 6. Queued pending_pack_action executes cleanly at end of draw() frame.
        editor.pending_pack_action = Some(PackAction::Select(0));
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            editor.draw(ui);
        });
        out2.textures_delta.clear();
        assert!(editor.pending_pack_action.is_none());
        assert_eq!(
            editor.file.as_ref().unwrap().document.active_flame_index(),
            0
        );
    }

    #[test]
    fn v4_pr3_thumbnail_gallery_and_render_queue_flows() {
        let ctx = Context::default();
        let tmp = tempfile::tempdir().unwrap();
        let ord = FlameTemplate::SierpinskiClassic.build();
        let sld = FlameTemplate::SolidSculpt.build();
        let pack_xml = format!("<flames>\n{}\n{}\n</flames>\n", ord.xml(), sld.xml());
        let pack_path = tmp.path().join("studio-pack.flame");
        std::fs::write(&pack_path, &pack_xml).unwrap();

        let open_pack = OpenDocument::open(pack_path).unwrap();
        let mut editor = Editor::new(ctx.clone(), Some(open_pack)).unwrap();
        assert_eq!(editor.queue_out_dir, tmp.path().to_string_lossy());

        // 1. Pack thumbnails enqueue asynchronously and upload into GPU textures without blocking.
        let keys_initial = editor.sync_pack_thumbnails();
        assert_eq!(keys_initial.len(), 2);
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while editor.thumbnail_textures.len() < 2 && std::time::Instant::now() < deadline {
            editor.poll_thumbnails(&ctx);
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            editor.thumbnail_textures.contains_key(&keys_initial[0]),
            "ordinary pack entry thumbnail should render and upload"
        );
        assert!(
            editor.thumbnail_textures.contains_key(&keys_initial[1]),
            "solid pack entry thumbnail should render and upload"
        );

        // 2. Editing flame #0 invalidates ONLY flame #0's thumbnail key while keeping #1 cached;
        //    undoing restores flame #0's cached key immediately with zero re-render.
        let x0 = editor.file.as_ref().unwrap().document.transforms()[0].id();
        assert!(editor
            .file
            .as_mut()
            .unwrap()
            .document
            .translate(x0, 0.15, -0.05)
            .unwrap());
        let keys_edited = editor.sync_pack_thumbnails();
        assert_ne!(keys_edited[0], keys_initial[0]);
        assert_eq!(keys_edited[1], keys_initial[1]);
        assert!(editor.thumbnail_textures.contains_key(&keys_edited[1]));
        editor.undo();
        let keys_undone = editor.sync_pack_thumbnails();
        assert_eq!(keys_undone[0], keys_initial[0]);
        assert!(editor.thumbnail_textures.contains_key(&keys_undone[0]));

        // 3. Export presets update width/height/quality/rgba and custom overrides work cleanly.
        editor.apply_queue_preset(ExportPreset::Uhd4K);
        assert_eq!(editor.queue_width, "3840");
        assert_eq!(editor.queue_height, "2160");
        assert!(!editor.queue_rgba);
        editor.apply_queue_preset(ExportPreset::RgbaTransparent);
        assert!(editor.queue_rgba);

        // Shrink dimensions for fast test execution.
        editor.queue_width = "48".into();
        editor.queue_height = "36".into();
        editor.queue_quality = "2".into();
        editor.queue_threads = 2;

        // Enqueueing active solid flame with RGBA checked must fail closed cleanly.
        editor.select_pack_flame_action(1);
        assert!(editor.enqueue_active_to_render_queue().is_err());

        // Enqueueing all pack flames with RGBA checked queues the ordinary entry and skips solid.
        assert_eq!(editor.enqueue_all_pack_to_render_queue().unwrap(), 1);
        // Switching to RGB and enqueueing all pack flames queues both entries with distinct paths.
        editor.queue_rgba = false;
        assert_eq!(editor.enqueue_all_pack_to_render_queue().unwrap(), 2);

        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while editor.render_queue.has_active_jobs() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
        }
        let jobs = editor.render_queue.jobs();
        assert_eq!(jobs.len(), 3);
        let mut unique_paths = HashSet::new();
        for job in &jobs {
            assert!(
                matches!(job.status, QueueJobStatus::Completed { size: [48, 36], .. }),
                "expected completed job, got {:?}",
                job.status
            );
            assert!(job.destination.is_file());
            assert!(unique_paths.insert(job.destination.clone()));
        }

        // Draw a full egui frame to exercise the Visual Pack Thumbnail Gallery & Render Queue UI.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            editor.draw(ui);
        });
        out.textures_delta.clear();

        assert_eq!(editor.render_queue.clear_finished(), 3);
        assert!(editor.render_queue.jobs().is_empty());
    }
}
