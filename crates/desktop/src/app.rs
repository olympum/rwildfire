// SPDX-License-Identifier: GPL-3.0-or-later
use crate::document::{Drag, OpenDocument};
use crate::export::{self, ExportWorker, HiresRequest, ReadyPreview};
use crate::preview::{self, Mode, Snapshot, Worker};
use eframe::egui::{self, pos2, vec2, Color32, Context, Key, Modifiers, Rect, Stroke, Ui};
use rwildfire_cpu::default_render_threads;
use rwildfire_flame_document::{Diagnostic, Layout, TransformId};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(112, 225, 222);
const PALE: Color32 = Color32::from_rgb(216, 225, 237);
const WARN: Color32 = Color32::from_rgb(255, 195, 115);
const HANDLE_HIT_RADIUS: f32 = 14.0;
const DRAFT_DELAY: Duration = Duration::from_millis(100);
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
                .with_inner_size([1080.0, 720.0])
                .with_min_inner_size([680.0, 490.0]),
            ..Default::default()
        },
        Box::new(move |creation| {
            let ctx = creation.egui_ctx.clone();
            ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(Editor::new(ctx, document)?))
        }),
    )
}

#[derive(Default)]
enum PreviewStatus {
    #[default]
    Idle,
    Queued,
    Working,
    Ready,
    Cancelled,
    Unsupported(&'static str),
    Failed(String),
}

impl PreviewStatus {
    fn active(&self) -> bool {
        matches!(self, Self::Queued | Self::Working)
    }
}

enum Dialog {
    Open(String),
    SaveCopy(String),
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

struct Editor {
    file: Option<OpenDocument>,
    worker: Worker,
    export_worker: ExportWorker,
    exporting_hires: bool,
    texture: Option<egui::TextureHandle>,
    ready: Option<ReadyPreview>,
    revision: u64,
    status: PreviewStatus,
    selected: Option<TransformId>,
    drag: Option<Drag>,
    draft_due: Option<Instant>,
    show_guides: bool,
    axis_extent: f64,
    dialog: Option<Dialog>,
    dialog_focus: bool,
    close_allowed: bool,
    cpu_no_denoising: bool,
    single_thread_parity: bool,
    notice: Option<(String, bool)>,
}

impl Editor {
    fn new(ctx: Context, file: Option<OpenDocument>) -> std::io::Result<Self> {
        let preview_ctx = ctx.clone();
        let worker = Worker::spawn(preview::render, move || preview_ctx.request_repaint())?;
        let export_worker = ExportWorker::spawn(move || ctx.request_repaint())?;
        let mut editor = Self {
            file: None,
            worker,
            export_worker,
            exporting_hires: false,
            texture: None,
            ready: None,
            revision: 0,
            status: PreviewStatus::Idle,
            selected: None,
            drag: None,
            draft_due: None,
            show_guides: true,
            axis_extent: 1.5,
            dialog: None,
            dialog_focus: false,
            close_allowed: false,
            cpu_no_denoising: false,
            single_thread_parity: false,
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
        self.axis_extent = file
            .document
            .transforms()
            .iter()
            .filter_map(|transform| transform.translation())
            .flatten()
            .map(f64::abs)
            .fold(1.0, f64::max);
        self.file = Some(file);
        self.texture = None;
        self.ready = None;
        self.drag = None;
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

    fn current_frame(&self) -> Option<&preview::Frame> {
        if self.drag.is_some() || !matches!(self.status, PreviewStatus::Ready) {
            return None;
        }
        self.ready
            .as_ref()
            .and_then(|ready| ready.frame_if_current(self.revision))
    }

    fn request_preview(&mut self) {
        self.draft_due = None;
        self.invalidate_ready();
        let Some(file) = &self.file else { return };
        let mode = Mode::for_document(&file.document);
        if !mode.supported() {
            self.status = PreviewStatus::Unsupported(mode.unavailable_reason());
            return;
        }
        let threads = self.render_threads();
        let snapshot = match &self.drag {
            None => Snapshot::new(&file.document, &file.path)
                .with_cpu_no_denoising(self.cpu_no_denoising)
                .with_threads(threads),
            Some(drag) => match drag.preview(&file.document) {
                Ok(draft) => Snapshot::new(&draft, &file.path)
                    .with_cpu_no_denoising(self.cpu_no_denoising)
                    .with_threads(threads),
                Err(error) => {
                    self.status = PreviewStatus::Failed(error.to_string());
                    return;
                }
            },
        };
        self.worker.submit(snapshot);
        self.status = PreviewStatus::Working;
    }

    fn cancel_preview(&mut self) {
        self.draft_due = None;
        self.invalidate_ready();
        self.worker.cancel();
        self.status = PreviewStatus::Cancelled;
    }

    fn finish_drag(&mut self) {
        let Some(drag) = self.drag.take() else { return };
        let Some(file) = &mut self.file else { return };
        if let Err(error) = drag.apply(&mut file.document) {
            self.notice = Some((format!("Translation not applied: {error}"), true));
        }
        self.request_preview();
    }

    fn abort_drag(&mut self) {
        if self.drag.take().is_some() {
            self.request_preview();
        }
    }

    fn undo(&mut self) {
        if self.drag.is_none() && self.file.as_mut().is_some_and(|file| file.document.undo()) {
            self.notice = None;
            self.request_preview();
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
        self.abort_drag();
        self.notice = None;
        self.dialog = Some(Dialog::Open(String::new()));
        self.dialog_focus = true;
    }

    fn save_dialog(&mut self) {
        self.abort_drag();
        if let Some(file) = &self.file {
            let stem = file.path.file_stem().unwrap_or_default().to_string_lossy();
            let path = file.path.with_file_name(format!("{stem}-copy.flame"));
            self.notice = None;
            self.dialog = Some(Dialog::SaveCopy(path.to_string_lossy().into_owned()));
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
            let saving = matches!(dialog, Dialog::SaveCopy(_));
            match &mut dialog {
                Dialog::Open(path) | Dialog::SaveCopy(path) | Dialog::ExportPreview(path) => {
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
                                self.save_copy(path)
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
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() && !self.close_allowed {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.abort_drag();
            self.notice = None;
            self.dialog = Some(Dialog::Close);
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
            if self.dirty() {
                self.abort_drag();
                self.notice = None;
                self.dialog = Some(Dialog::DropOpen(path));
                return;
            }
            self.open_path(path);
        }
        let [open, save, undo, escape] = ctx.input_mut(|input| {
            [
                input.consume_key(Modifiers::COMMAND, Key::O),
                input.consume_key(Modifiers::COMMAND, Key::S),
                input.consume_key(Modifiers::COMMAND, Key::Z),
                input.consume_key(Modifiers::NONE, Key::Escape),
            ]
        });
        if open {
            self.open_dialog();
        }
        if save {
            self.save_dialog();
        }
        if undo {
            self.undo();
        }
        if !ctx.input(|input| input.focused) || escape && self.drag.is_some() {
            self.abort_drag();
        } else if escape && self.status.active() {
            self.cancel_preview();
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
            let can_undo = self.drag.is_none()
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
            if ui
                .add_enabled(self.status.active(), egui::Button::new("Cancel preview"))
                .clicked()
            {
                self.cancel_preview();
            }
            if ui
                .add_enabled(
                    self.file.is_some() && self.drag.is_none(),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.request_preview();
            }
            let no_denoising = ui
                .add_enabled(
                    cfg!(target_os = "windows") && self.file.is_some() && self.drag.is_none(),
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
                    self.file.is_some() && self.drag.is_none(),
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
        ui.small("Select a transform, then drag its crosshair on the canvas.");
        ui.add_space(5.0);
        let transforms = file.document.transforms();
        if transforms.is_empty() {
            ui.label("No ordinary transforms");
        }
        egui::ScrollArea::vertical()
            .max_height(280.0)
            .show(ui, |ui| {
                for transform in transforms {
                    let id = transform.id();
                    let selected = self.selected == Some(id);
                    let label = if transform.is_editable() {
                        id.to_string()
                    } else {
                        format!("{id} · read only")
                    };
                    if ui
                        .add_enabled(
                            transform.is_editable(),
                            egui::Button::selectable(selected, label),
                        )
                        .clicked()
                    {
                        self.selected = Some(id);
                        self.show_guides = true;
                    }
                    if selected {
                        let xy = self
                            .drag
                            .as_ref()
                            .filter(|drag| drag.id == id)
                            .map(|drag| drag.target)
                            .or_else(|| transform.translation());
                        if let Some([x, y]) = xy {
                            ui.monospace(format!("X {x:.4}   Y {y:.4}"));
                        }
                    }
                }
            });
        ui.add_space(8.0);
        if ui
            .checkbox(&mut self.show_guides, "Show affine guides")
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
                    ui.small("Affine XY guides · not camera projected");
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
                let can_hires = self.drag.is_none()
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
        if self.show_guides && self.dialog.is_none() {
            let press = ui.input(|input| input.pointer.press_origin());
            let click = response
                .clicked_by(egui::PointerButton::Primary)
                .then(|| response.interact_pointer_pos())
                .flatten();
            let start = response
                .drag_started_by(egui::PointerButton::Primary)
                .then_some(press)
                .flatten();
            if let Some(pointer) = start.or(click) {
                let closest = self.file.as_ref().and_then(|file| {
                    file.document
                        .transforms()
                        .iter()
                        .filter_map(|transform| {
                            let xy = transform.translation()?;
                            let distance = pointer.distance(map(xy));
                            (distance <= HANDLE_HIT_RADIUS).then_some((
                                transform.id(),
                                xy,
                                distance,
                            ))
                        })
                        .min_by(|a, b| {
                            a.2.total_cmp(&b.2).then_with(|| {
                                (self.selected == Some(b.0)).cmp(&(self.selected == Some(a.0)))
                            })
                        })
                });
                if let Some((id, xy, _)) = closest {
                    self.selected = Some(id);
                    if start.is_some() {
                        self.drag = Some(Drag::new(id, xy, [pointer.x, pointer.y], scale.recip()));
                    }
                }
            }
            let can_preview = self
                .file
                .as_ref()
                .is_some_and(|file| Mode::for_document(&file.document).supported());
            if let Some(drag) = &mut self.drag {
                let stopped = response.drag_stopped_by(egui::PointerButton::Primary);
                let point = if stopped {
                    // A later move in the same frame must not change the release position.
                    ui.input(|input| {
                        input.raw.events.iter().rev().find_map(|event| match event {
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: false,
                                ..
                            } => Some(*pos),
                            _ => None,
                        })
                    })
                } else {
                    response.interact_pointer_pos()
                };
                if let Some(point) = point {
                    if drag.move_to([point.x, point.y]) && !stopped && can_preview {
                        self.worker.cancel();
                        self.invalidate_ready();
                        self.draft_due = Some(Instant::now() + DRAFT_DELAY);
                        self.status = PreviewStatus::Queued;
                    }
                }
                if stopped {
                    self.finish_drag();
                }
            }
        }
        if let Some(due) = self.draft_due {
            let wait = due.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.request_preview();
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
                    let image = egui::ColorImage::from_rgb(frame.size, &frame.rgb);
                    self.texture = Some(ui.ctx().load_texture(
                        "flame preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                    self.ready = Some(ReadyPreview::new(self.revision, frame));
                    self.status = PreviewStatus::Ready;
                }
                Err(error) => {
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
            let tint = if matches!(self.status, PreviewStatus::Ready) {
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
                "Open or drop a .flame file",
                egui::FontId::proportional(27.0),
                PALE,
            );
        }
        if self.show_guides {
            if let Some(file) = &self.file {
                let guides = painter.with_clip_rect(inner);
                let axis = Stroke::new(1.0, Color32::from_rgba_unmultiplied(161, 206, 232, 64));
                guides.hline(inner.x_range(), center.y, axis);
                guides.vline(center.x, inner.y_range(), axis);
                for active in [false, true] {
                    for transform in file
                        .document
                        .transforms()
                        .iter()
                        .filter(|t| (self.selected == Some(t.id())) == active)
                    {
                        let Some([a, b, c, d, x, y]) = transform.coefs() else {
                            continue;
                        };
                        let [x, y] = self
                            .drag
                            .as_ref()
                            .filter(|drag| drag.id == transform.id())
                            .map_or([x, y], |drag| drag.target);
                        let point = map([x, y]);
                        if !inner.contains(point) {
                            continue;
                        }
                        let color = if active { ACCENT } else { PALE };
                        if active {
                            let p1 = map([x + a * 0.65, y + b * 0.65]);
                            let p2 = map([x + c * 0.65, y + d * 0.65]);
                            let p3 = p1 + (p2 - point);
                            if [p1, p2, p3]
                                .iter()
                                .all(|p| p.x.is_finite() && p.y.is_finite())
                            {
                                guides.add(egui::Shape::closed_line(
                                    vec![point, p1, p3, p2],
                                    Stroke::new(1.5, color),
                                ));
                            }
                        }
                        guides.circle_filled(point, 9.0, Color32::from_rgb(18, 30, 40));
                        guides.circle_stroke(point, 9.0, Stroke::new(1.5, color));
                        guides.line_segment(
                            [point - vec2(5.0, 0.0), point + vec2(5.0, 0.0)],
                            Stroke::new(1.5, color),
                        );
                        guides.line_segment(
                            [point - vec2(0.0, 5.0), point + vec2(0.0, 5.0)],
                            Stroke::new(1.5, color),
                        );
                    }
                }
            }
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
            .exact_size(235.0)
            .show(ui, |ui| self.inspector(ui));
        egui::CentralPanel::default().show(ui, |ui| self.canvas(ui));
        self.dialogs(ui.ctx());
    }
}
