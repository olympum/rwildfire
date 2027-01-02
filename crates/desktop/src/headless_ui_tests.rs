// SPDX-License-Identifier: GPL-3.0-or-later
//! Zero-dependency event-driven headless `egui` UI test harness.
//!
//! Drives the real `Editor::draw` UI tree through `egui::Context::run_ui` with
//! synthesized `egui::RawInput` events (pointer, wheel, keyboard, text, file drops).
//! Requires no X11, Wayland, or `xdotool`, so every test executes identically on
//! Linux and Windows x64 CI.

use super::*;
use eframe::egui::{
    DroppedFile, DroppedFileHandle, Event, MouseWheelSource, MouseWheelUnit, PointerButton,
    RawInput, Shape,
};
use std::path::Path;
use std::sync::Arc;

#[derive(Debug)]
struct TestDroppedFile(PathBuf);

impl DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn dropped_file(path: PathBuf) -> DroppedFileHandle {
    Arc::new(TestDroppedFile(path))
}

const VIEWPORT_W: f32 = 1240.0;
const VIEWPORT_H: f32 = 760.0;
const CANVAS_BG: Color32 = Color32::from_rgb(16, 20, 27);
const ORDINARY_XML: &str = include_str!("../../../fixtures/translation-only.flame");

struct HeadlessUi {
    ctx: Context,
    editor: Editor,
    time: f64,
    last_shapes: Vec<egui::epaint::ClippedShape>,
}

impl HeadlessUi {
    fn new(file: Option<OpenDocument>) -> Self {
        let ctx = Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let editor = Editor::new(ctx.clone(), file).expect("create headless Editor");
        let mut harness = Self {
            ctx,
            editor,
            time: 0.0,
            last_shapes: Vec::new(),
        };
        // Run two warm-up frames so egui finishes initial layout sizing cleanly.
        harness.step(Vec::new(), Modifiers::NONE, Vec::new(), true);
        harness.step(Vec::new(), Modifiers::NONE, Vec::new(), true);
        harness
    }

    fn step_dt(
        &mut self,
        dt: f64,
        mut events: Vec<Event>,
        modifiers: Modifiers,
        dropped_files: Vec<DroppedFileHandle>,
        focused: bool,
    ) {
        self.time += dt;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(VIEWPORT_W, VIEWPORT_H),
            )),
            time: Some(self.time),
            predicted_dt: 1.0 / 60.0,
            events,
            dropped_files,
            focused,
            ..Default::default()
        };
        let out = self.ctx.run_ui(raw, |ui| self.editor.draw(ui));
        self.last_shapes = out.shapes.clone();
        out.drop_without_applying_deltas();
    }

    fn step(
        &mut self,
        events: Vec<Event>,
        modifiers: Modifiers,
        dropped_files: Vec<DroppedFileHandle>,
        focused: bool,
    ) {
        self.step_dt(1.0 / 60.0, events, modifiers, dropped_files, focused);
    }

    fn idle(&mut self) {
        self.step(Vec::new(), Modifiers::NONE, Vec::new(), true);
    }

    fn settle(&mut self) {
        // Two idle frames let auto-sized egui::Modal/Window layouts finish re-centering.
        self.idle();
        self.idle();
    }

    fn drain_smooth_scroll(&mut self) {
        // At 60 Hz, egui's WheelState drains `unprocessed_wheel_delta` exponentially
        // across ~15-20 frames until `smooth_scroll_delta` reaches exact zero.
        for _ in 0..40 {
            self.idle();
            if self.ctx.input(|i| i.smooth_scroll_delta.y == 0.0) {
                break;
            }
        }
        assert_eq!(
            self.ctx.input(|i| i.smooth_scroll_delta.y),
            0.0,
            "smooth scroll delta should finish draining"
        );
    }

    fn advance_time(&mut self, secs: f64) {
        self.step_dt(secs, Vec::new(), Modifiers::NONE, Vec::new(), true);
    }

    /// Locates the live canvas `Rect` directly from the painted scene background
    /// rect in `FullOutput.shapes` (zero test-only production fields).
    fn canvas_rect(&self) -> Rect {
        fn find_bg(shape: &Shape) -> Option<Rect> {
            match shape {
                Shape::Rect(r) if r.fill == CANVAS_BG && r.rect.width() > 200.0 => Some(r.rect),
                Shape::Vec(v) => v.iter().find_map(find_bg),
                _ => None,
            }
        }
        self.last_shapes
            .iter()
            .find_map(|cs| find_bg(&cs.shape))
            .expect("canvas background rect should be painted")
    }

    /// Maps a world coordinate to screen position using the exact live canvas layout.
    fn world_to_screen(&self, world: [f64; 2]) -> Pos2 {
        let inner = self.canvas_rect().shrink(8.0);
        let center = inner.center();
        let scale =
            f64::from(inner.width().min(inner.height()).max(1.0)) / 2.0 / self.editor.axis_extent;
        center + vec2((world[0] * scale) as f32, (-world[1] * scale) as f32)
    }

    /// Returns screen coordinates `[O, X, Y, centroid]` for a transform's affine (or post-affine) triangle.
    fn triangle_handles(&self, id: TransformId, post: bool) -> [Pos2; 4] {
        let doc = &self.editor.file.as_ref().expect("open doc").document;
        let tf = doc.transform(id).expect("transform exists");
        let [a, b, c, d, e, f] = if post {
            tf.post_coefs().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
        } else {
            tf.coefs().expect("coefs")
        };
        let o = self.world_to_screen([e, f]);
        let x = self.world_to_screen([e + a, f + b]);
        let y = self.world_to_screen([e + c, f + d]);
        let centroid = pos2((o.x + x.x + y.x) / 3.0, (o.y + x.y + y.y) / 3.0);
        [o, x, y, centroid]
    }

    /// Collects all visible (unclipped) painted text boxes `(text, screen_rect)` from the last frame.
    fn painted_texts(&self) -> Vec<(String, Rect)> {
        fn visit(shape: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Text(t) => {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    if clip.contains(rect.center()) {
                        out.push((t.galley.text().to_owned(), rect));
                    }
                }
                Shape::Vec(v) => {
                    for s in v {
                        visit(s, clip, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in &self.last_shapes {
            visit(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    fn find_text_prefix_in(&self, prefix: &str, region: Option<Rect>) -> Option<Rect> {
        self.painted_texts()
            .into_iter()
            .find(|(text, rect)| {
                text.starts_with(prefix) && region.is_none_or(|r| r.contains(rect.center()))
            })
            .map(|(_, rect)| rect)
    }

    fn find_text_rect_in(&self, exact: &str, region: Option<Rect>) -> Option<Rect> {
        self.painted_texts()
            .into_iter()
            .find(|(text, rect)| text == exact && region.is_none_or(|r| r.contains(rect.center())))
            .map(|(_, rect)| rect)
    }

    fn find_text_center(&self, exact: &str) -> Pos2 {
        self.find_text_rect_in(exact, None)
            .unwrap_or_else(|| {
                let sample: Vec<String> = self
                    .painted_texts()
                    .into_iter()
                    .map(|(t, _)| t)
                    .take(40)
                    .collect();
                panic!("painted text {exact:?} not found; sample: {sample:?}");
            })
            .center()
    }

    fn click_at(&mut self, pos: Pos2, button: PointerButton, modifiers: Modifiers) {
        self.step(vec![Event::PointerMoved(pos)], modifiers, Vec::new(), true);
        self.step(
            vec![Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
        self.step(
            vec![Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
        self.settle();
    }

    fn click_text(&mut self, exact: &str) {
        let pos = self.find_text_center(exact);
        self.click_at(pos, PointerButton::Primary, Modifiers::NONE);
    }

    fn click_text_in(&mut self, exact: &str, region: Rect) {
        let pos = self
            .find_text_rect_in(exact, Some(region))
            .unwrap_or_else(|| panic!("painted text {exact:?} not found in {region:?}"))
            .center();
        self.click_at(pos, PointerButton::Primary, Modifiers::NONE);
    }

    fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton, modifiers: Modifiers) {
        let mid = pos2((from.x + to.x) * 0.5, (from.y + to.y) * 0.5);
        self.step(vec![Event::PointerMoved(from)], modifiers, Vec::new(), true);
        self.step(
            vec![Event::PointerButton {
                pos: from,
                button,
                pressed: true,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
        self.step(vec![Event::PointerMoved(mid)], modifiers, Vec::new(), true);
        self.step(vec![Event::PointerMoved(to)], modifiers, Vec::new(), true);
        self.step(
            vec![Event::PointerButton {
                pos: to,
                button,
                pressed: false,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
        self.idle();
    }

    fn press_key(&mut self, key: Key, modifiers: Modifiers) {
        self.step(
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
        self.step(
            vec![Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            }],
            modifiers,
            Vec::new(),
            true,
        );
    }

    fn send_text(&mut self, text: &str) {
        self.step(
            vec![Event::Text(text.to_owned())],
            Modifiers::NONE,
            Vec::new(),
            true,
        );
    }

    fn doc(&self) -> &rwildfire_flame_document::FlameDocument {
        &self.editor.file.as_ref().expect("open doc").document
    }

    fn open_temp_flame(dir: &Path, name: &str, xml: &str) -> (PathBuf, OpenDocument) {
        let path = dir.join(name);
        std::fs::write(&path, xml).expect("write temp flame");
        let open = OpenDocument::open(path.clone()).expect("open temp flame");
        (path, open)
    }
}

#[test]
fn headless_canvas_pointer_drag_handles_pan_and_orbit_single_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, open) = HeadlessUi::open_temp_flame(tmp.path(), "ord.flame", ORDINARY_XML);
    let mut ui = HeadlessUi::new(Some(open));

    // Verify affine guide labels are actually painted on screen (positive control).
    assert!(ui.find_text_rect_in("O", Some(ui.canvas_rect())).is_some());
    assert!(ui.find_text_rect_in("X", Some(ui.canvas_rect())).is_some());
    assert!(ui.find_text_rect_in("Y", Some(ui.canvas_rect())).is_some());

    let x0 = TransformId::ordinary(0);
    assert_eq!(ui.editor.selected, Some(x0));
    let orig_xml = ui.doc().xml().to_owned();
    let orig_coefs = ui.doc().transform(x0).unwrap().coefs().unwrap();
    let orig_cam = ui.doc().camera();

    // 1. Centroid drag translates selected transform in 1 undo step, honors the 35 ms
    //    virtual-clock draft throttle mid-drag, and queues a fresh preview on release.
    ui.editor.cancel_preview();
    assert!(matches!(ui.editor.status, PreviewStatus::Cancelled));
    let [_o, x_handle, _y, centroid] = ui.triangle_handles(x0, false);
    let mid = centroid + vec2(21.0, -14.0);
    let target = centroid + vec2(42.0, -28.0);
    ui.step(
        vec![Event::PointerMoved(centroid)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerButton {
            pos: centroid,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerMoved(mid)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(
        ui.editor.draft_due.is_some(),
        "mid-drag move must arm the 35 ms draft throttle rather than firing immediately"
    );
    // Advance past DRAFT_DELAY_SECS while still holding pointer -> throttled draft fires mid-drag.
    ui.step_dt(
        DRAFT_DELAY_SECS + 0.01,
        vec![Event::PointerMoved(target)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(
        ui.editor.draft_due.is_none(),
        "35 ms draft throttle must fire once virtual time passes DRAFT_DELAY_SECS"
    );
    ui.step(
        vec![Event::PointerButton {
            pos: target,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.idle();
    assert_eq!(
        ui.doc().revision(),
        1,
        "centroid drag must commit in 1 step"
    );
    let moved_coefs = ui.doc().transform(x0).unwrap().coefs().unwrap();
    assert!(moved_coefs[4] > orig_coefs[4] + 0.05);
    assert!(moved_coefs[5] > orig_coefs[5] + 0.03);
    // Linear basis stays unchanged on pure translation.
    assert_eq!(&moved_coefs[..4], &orig_coefs[..4]);
    assert!(
        matches!(
            ui.editor.status,
            PreviewStatus::Queued
                | PreviewStatus::Working
                | PreviewStatus::DraftLive
                | PreviewStatus::Refining
                | PreviewStatus::Ready
        ),
        "committed drag must trigger a fresh preview update"
    );
    // Single Ctrl+Z restores byte-identical original XML.
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);
    assert!(!ui.doc().can_undo());

    // 2. X-vertex handle drag alters X basis (a, b) while preserving origin (e, f) in 1 undo step.
    let orig_rev = ui.doc().revision();
    ui.drag(
        x_handle,
        x_handle + vec2(32.0, 18.0),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    assert_eq!(ui.doc().revision(), orig_rev + 1);
    let x_moved = ui.doc().transform(x0).unwrap().coefs().unwrap();
    assert!(x_moved[0] > orig_coefs[0] + 0.03);
    assert!(x_moved[1] < orig_coefs[1] - 0.01);
    assert!((x_moved[4] - orig_coefs[4]).abs() < 1e-12);
    assert!((x_moved[5] - orig_coefs[5]).abs() < 1e-12);
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 3. Empty-canvas drag (far top-left corner of canvas, outside all triangles) pans camera center.
    let empty_pos = ui.canvas_rect().left_top() + vec2(26.0, 26.0);
    let rev_before_pan = ui.doc().revision();
    ui.drag(
        empty_pos,
        empty_pos + vec2(48.0, -30.0),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    assert_eq!(
        ui.doc().revision(),
        rev_before_pan + 1,
        "empty-canvas pan must commit in 1 undo step"
    );
    let panned_cam = ui.doc().camera();
    assert_ne!(panned_cam.center, orig_cam.center);
    assert_eq!(
        ui.doc().transform(x0).unwrap().coefs().unwrap(),
        orig_coefs,
        "empty-canvas pan must not move transform coefs"
    );
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 4. Alt+Primary drag on empty canvas orbits camera yaw & pitch in 1 undo step.
    let rev_before_orbit = ui.doc().revision();
    ui.drag(
        empty_pos,
        empty_pos + vec2(60.0, -40.0),
        PointerButton::Primary,
        Modifiers::ALT,
    );
    assert_eq!(ui.doc().revision(), rev_before_orbit + 1);
    let alt_orbit_cam = ui.doc().camera();
    assert!(
        (alt_orbit_cam.cam_yaw - orig_cam.cam_yaw).abs() > 0.1
            && (alt_orbit_cam.cam_pitch - orig_cam.cam_pitch).abs() > 0.1,
        "Alt+drag must change yaw and pitch, got {alt_orbit_cam:?}"
    );
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 5. Middle-button drag anywhere on canvas orbits camera yaw & pitch in 1 undo step.
    let rev_before_mid = ui.doc().revision();
    ui.drag(
        centroid,
        centroid + vec2(-50.0, 35.0),
        PointerButton::Middle,
        Modifiers::NONE,
    );
    assert_eq!(ui.doc().revision(), rev_before_mid + 1);
    let mid_orbit_cam = ui.doc().camera();
    assert!(
        (mid_orbit_cam.cam_yaw - orig_cam.cam_yaw).abs() > 0.1
            && (mid_orbit_cam.cam_pitch - orig_cam.cam_pitch).abs() > 0.1,
        "Middle+drag must change yaw and pitch, got {mid_orbit_cam:?}"
    );
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 6. Clicking an unselected transform's centroid selects it without mutating the document.
    let x1 = TransformId::ordinary(1);
    let [_, _, _, x1_centroid] = ui.triangle_handles(x1, false);
    let rev_before_sel = ui.doc().revision();
    ui.click_at(x1_centroid, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(ui.editor.selected, Some(x1));
    assert_eq!(ui.doc().revision(), rev_before_sel);
}

#[test]
fn headless_mouse_wheel_coalescing_and_opposing_delta_cancellation() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, open) = HeadlessUi::open_temp_flame(tmp.path(), "wheel.flame", ORDINARY_XML);
    let mut ui = HeadlessUi::new(Some(open));

    let orig_xml = ui.doc().xml().to_owned();
    let orig_scale = ui.doc().camera().scale;
    let hover = ui.canvas_rect().center();

    // Hover canvas and deliver two positive wheel ticks within the coalescing window.
    ui.step(
        vec![Event::PointerMoved(hover)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    for _ in 0..2 {
        ui.step(
            vec![
                Event::PointerMoved(hover),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, 120.0),
                    phase: egui::TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
            Vec::new(),
            true,
        );
    }
    // Drain egui's 60 Hz smooth-scroll frames inside the coalescing window.
    ui.drain_smooth_scroll();
    assert!(
        matches!(ui.editor.root_drag, Some((RootDragSource::Wheel, _))),
        "wheel zoom must stay staged inside the coalescing window"
    );
    assert_eq!(
        ui.doc().revision(),
        0,
        "document must not commit before wheel idle delay expires"
    );

    // Let WHEEL_COMMIT_DELAY_SECS (0.22s) elapse on egui's virtual clock -> single undo commit for BOTH ticks.
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert!(ui.editor.root_drag.is_none());
    assert_eq!(
        ui.doc().revision(),
        1,
        "two wheel ticks must coalesce into exactly 1 undo step"
    );
    let expected_two_ticks = orig_scale * 2.0_f64.powf(240.0 / 400.0);
    assert!(
        (ui.doc().camera().scale - expected_two_ticks).abs() <= 1e-4,
        "two +120 ticks must yield exact 2^(240/400) scale ({expected_two_ticks}), got {}",
        ui.doc().camera().scale
    );

    // Single Ctrl+Z restores exact original XML.
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);
    assert!(!ui.editor.dirty());

    // Opposing deltas (+120/-120 and large +1600/-1600 burst) cancel cleanly with 0 commits.
    for burst in [120.0_f32, 1600.0_f32] {
        let rev_before = ui.doc().revision();
        for dy in [burst, -burst] {
            ui.step(
                vec![
                    Event::PointerMoved(hover),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, dy),
                        phase: egui::TouchPhase::Move,
                        source: MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    },
                ],
                Modifiers::NONE,
                Vec::new(),
                true,
            );
        }
        ui.drain_smooth_scroll();
        ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
        assert!(ui.editor.root_drag.is_none());
        assert_eq!(
            ui.doc().revision(),
            rev_before,
            "opposing wheel deltas (+/-{burst}) must cancel cleanly with zero commits"
        );
        assert_eq!(ui.doc().xml(), orig_xml);
        assert!(!ui.editor.dirty());
    }

    // Windows native `MouseWheelUnit::Line` opposing ticks (+3 then -3 lines) also cancel cleanly.
    let rev_before_line = ui.doc().revision();
    for lines in [3.0_f32, -3.0_f32] {
        ui.step(
            vec![
                Event::PointerMoved(hover),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0.0, lines),
                    phase: egui::TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
            Vec::new(),
            true,
        );
    }
    ui.drain_smooth_scroll();
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert_eq!(ui.doc().revision(), rev_before_line);
    assert_eq!(ui.doc().xml(), orig_xml);

    // Escape mid-live-smooth-scroll-tail must suppress the remaining tail (zero commits).
    let rev_before_esc = ui.doc().revision();
    ui.step(
        vec![
            Event::PointerMoved(hover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(matches!(
        ui.editor.root_drag,
        Some((RootDragSource::Wheel, _))
    ));
    ui.press_key(Key::Escape, Modifiers::NONE);
    assert!(ui.editor.root_drag.is_none());
    ui.drain_smooth_scroll();
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert!(
        ui.editor.root_drag.is_none(),
        "Escape during live wheel tail must not restart zoom gesture"
    );
    assert_eq!(ui.doc().revision(), rev_before_esc);
    assert_eq!(ui.doc().xml(), orig_xml);

    // Frame stall (>220ms) mid-smooth-scroll-tail merges remaining tail into ONE undo commit.
    let rev_before_stall = ui.doc().revision();
    ui.step(
        vec![
            Event::PointerMoved(hover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    // Simulate a >220ms frame stall on egui's virtual clock while smooth_scroll_delta still has live tail.
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert_eq!(
        ui.doc().revision(),
        rev_before_stall,
        "stalled frame with live smooth-scroll tail must NOT flush early"
    );
    assert!(matches!(
        ui.editor.root_drag,
        Some((RootDragSource::Wheel, _))
    ));
    ui.drain_smooth_scroll();
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert!(ui.editor.root_drag.is_none());
    assert_eq!(
        ui.doc().revision(),
        rev_before_stall + 1,
        "a stalled frame mid-smooth-scroll must coalesce into 1 commit, not split into 2"
    );
    let expected_one_tick = orig_scale * 2.0_f64.powf(120.0 / 400.0);
    assert!(
        (ui.doc().camera().scale - expected_one_tick).abs() <= 1e-4,
        "stalled frame must preserve full +120 tick scale ({expected_one_tick}), got {}",
        ui.doc().camera().scale
    );
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), orig_xml);

    // Near-f64::MAX scale overflow on first wheel tick must NOT leave editor stuck dragging.
    let max_xml = ORDINARY_XML.replacen(r#"scale="50""#, r#"scale="1.797e308""#, 1);
    let (_, open_max) = HeadlessUi::open_temp_flame(tmp.path(), "max_scale.flame", &max_xml);
    let mut mui = HeadlessUi::new(Some(open_max));
    let mhover = mui.canvas_rect().center();
    mui.step(
        vec![
            Event::PointerMoved(mhover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 1200.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    mui.drain_smooth_scroll();
    assert!(
        mui.editor.root_drag.is_none(),
        "overflowing wheel zoom must not leave editor stuck in dragging state"
    );
    assert!(!mui.editor.is_dragging());
}

#[test]
fn headless_escape_mid_drag_and_mid_typing_rollback() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, open) = HeadlessUi::open_temp_flame(tmp.path(), "esc.flame", ORDINARY_XML);
    let mut ui = HeadlessUi::new(Some(open));

    let x0 = TransformId::ordinary(0);
    let orig_xml = ui.doc().xml().to_owned();
    let [_, _, _, centroid] = ui.triangle_handles(x0, false);

    // 1. Escape mid-affine-drag aborts with zero committed edits.
    ui.step(
        vec![Event::PointerMoved(centroid)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerButton {
            pos: centroid,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerMoved(centroid + vec2(50.0, -35.0))],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(
        ui.editor.drag.is_some(),
        "affine drag must be active before Escape"
    );
    ui.press_key(Key::Escape, Modifiers::NONE);
    assert!(
        ui.editor.drag.is_none(),
        "Escape must abort active affine drag"
    );
    ui.step(
        vec![Event::PointerButton {
            pos: centroid + vec2(50.0, -35.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert_eq!(ui.doc().revision(), 0);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 2. Escape mid-empty-canvas-pan aborts with zero committed edits.
    let empty_pos = ui.canvas_rect().left_top() + vec2(26.0, 26.0);
    ui.step(
        vec![Event::PointerMoved(empty_pos)],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerButton {
            pos: empty_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerMoved(empty_pos + vec2(45.0, 35.0))],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(
        ui.editor.root_drag.is_some(),
        "root pan drag must be active before Escape"
    );
    ui.press_key(Key::Escape, Modifiers::NONE);
    assert!(
        ui.editor.root_drag.is_none(),
        "Escape must abort active root drag"
    );
    ui.step(
        vec![Event::PointerButton {
            pos: empty_pos + vec2(45.0, 35.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert_eq!(ui.doc().revision(), 0);
    assert_eq!(ui.doc().xml(), orig_xml);

    // 3. Escape mid-typing inside Weight DragValue rolls back with zero committed edits
    //    and cleanly exits text-edit focus.
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));
    let weight_lbl = ui
        .find_text_rect_in("Weight", Some(right_panel))
        .expect("Weight label in right inspector");
    // The DragValue sits immediately to the right of the "Weight" label in the 2-col grid.
    let weight_val_pos = pos2(weight_lbl.right() + 45.0, weight_lbl.center().y);
    ui.click_at(weight_val_pos, PointerButton::Primary, Modifiers::NONE);
    assert!(
        ui.ctx.egui_wants_keyboard_input(),
        "clicking Weight DragValue must enter keyboard text-edit mode"
    );
    ui.send_text("9.87");
    assert!(
        ui.painted_texts()
            .iter()
            .any(|(t, r)| t.contains("9.87") && right_panel.contains(r.center())),
        "typed text \"9.87\" must be active in Weight DragValue before Escape"
    );
    ui.press_key(Key::Escape, Modifiers::NONE);
    assert!(
        !ui.ctx.egui_wants_keyboard_input(),
        "Escape mid-typing must surrender keyboard focus from DragValue"
    );
    // Click empty canvas afterwards to ensure no delayed blur-commit leaks.
    ui.click_at(empty_pos, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(
        ui.doc().revision(),
        0,
        "Escape mid-typing must commit zero edits"
    );
    assert_eq!(ui.doc().xml(), orig_xml);
    assert!(!ui.editor.dirty());
}

#[test]
fn headless_cross_document_file_drop_focus_isolation() {
    let tmp = tempfile::tempdir().unwrap();
    let doc_a_xml = ORDINARY_XML;
    let doc_b_xml = ORDINARY_XML.replacen(r#"weight="1""#, r#"weight="2.5""#, 1);
    let (path_a, open_a) = HeadlessUi::open_temp_flame(tmp.path(), "doc_a.flame", doc_a_xml);
    let (path_b, _) = HeadlessUi::open_temp_flame(tmp.path(), "doc_b.flame", &doc_b_xml);

    let mut ui = HeadlessUi::new(Some(open_a));
    let x0 = TransformId::ordinary(0);
    assert_eq!(ui.doc().transform(x0).unwrap().weight(), Some(1.0));

    // Focus the Weight DragValue on doc_a and type a value WITHOUT pressing Enter.
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));
    let weight_lbl = ui
        .find_text_rect_in("Weight", Some(right_panel))
        .expect("Weight label");
    let weight_val_pos = pos2(weight_lbl.right() + 45.0, weight_lbl.center().y);
    ui.click_at(weight_val_pos, PointerButton::Primary, Modifiers::NONE);
    assert!(ui.ctx.egui_wants_keyboard_input());
    ui.send_text("99.5");
    assert!(ui.ctx.egui_wants_keyboard_input());
    assert!(
        ui.painted_texts()
            .iter()
            .any(|(t, r)| t.contains("99.5") && right_panel.contains(r.center())),
        "typed text \"99.5\" must be active in Weight DragValue before file drop"
    );

    // Drop doc_b while Weight still holds uncommitted typed text.
    ui.step(
        Vec::new(),
        Modifiers::NONE,
        vec![dropped_file(path_b.clone())],
        true,
    );
    assert!(
        !ui.ctx.egui_wants_keyboard_input(),
        "file drop must surrender keyboard focus immediately"
    );
    ui.idle();
    ui.press_key(Key::Enter, Modifiers::NONE);
    ui.idle();

    // Focus must have been surrendered and doc_b must load completely intact & clean.
    assert!(!ui.ctx.egui_wants_keyboard_input());
    assert_eq!(ui.editor.file.as_ref().unwrap().path, path_b);
    assert_eq!(
        ui.doc().transform(x0).unwrap().weight(),
        Some(2.5),
        "uncommitted typed value from doc_a must NEVER leak into dropped doc_b"
    );
    assert_eq!(ui.doc().xml(), doc_b_xml);
    assert_eq!(ui.doc().revision(), 0);
    assert!(!ui.editor.dirty());
    assert_eq!(std::fs::read_to_string(&path_a).unwrap(), doc_a_xml);

    // Dropping doc_a during a live smooth-scroll tail on clean doc_b must NOT zoom doc_a.
    let hover = ui.canvas_rect().center();
    ui.step(
        vec![
            Event::PointerMoved(hover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        Vec::new(),
        Modifiers::NONE,
        vec![dropped_file(path_a.clone())],
        true,
    );
    ui.drain_smooth_scroll();
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.04);
    assert_eq!(ui.editor.file.as_ref().unwrap().path, path_a);
    assert_eq!(
        ui.doc().xml(),
        doc_a_xml,
        "live smooth-scroll tail from previous doc must not bleed into dropped doc_a"
    );
    assert!(!ui.editor.dirty());

    // Re-open doc_b, dirty it via a real UI edit, and drop doc_a -> dirty confirmation dialog must appear.
    ui.step(
        Vec::new(),
        Modifiers::NONE,
        vec![dropped_file(path_b.clone())],
        true,
    );
    ui.settle();
    let [_, _, _, centroid] = ui.triangle_handles(x0, false);
    ui.drag(
        centroid,
        centroid + vec2(30.0, 0.0),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    assert!(ui.editor.dirty());
    ui.step(
        Vec::new(),
        Modifiers::NONE,
        vec![dropped_file(path_a.clone())],
        true,
    );
    ui.settle();
    assert!(
        matches!(&ui.editor.dialog, Some(Dialog::DropOpen(p)) if p == &path_a),
        "dropping a file onto a dirty document must open confirmation dialog instead of discarding"
    );
    assert_eq!(ui.editor.file.as_ref().unwrap().path, path_b);
    // Confirming "Discard edits and open" opens doc_a cleanly.
    ui.click_text("Discard edits and open");
    assert!(ui.editor.dialog.is_none());
    assert_eq!(ui.editor.file.as_ref().unwrap().path, path_a);
    assert!(!ui.editor.dirty());
}

#[test]
fn headless_new_random_mutate_finalxform_post_canvas_chaos_layers_and_dirty_guard() {
    let mut ui = HeadlessUi::new(None);
    assert!(ui.editor.file.is_none());

    // 1. Toolbar "New…" -> pick "Sierpinski Classic" template.
    ui.click_text("New…");
    assert!(matches!(ui.editor.dialog, Some(Dialog::NewFlame { .. })));
    ui.click_text("Sierpinski Classic");
    assert!(ui.editor.dialog.is_none());
    assert!(ui.editor.dirty());
    assert!(ui.doc().xml().contains("Sierpinski Classic"));

    // 2. Dirty-document guard: "New…" -> "Random Ordinary" opens ConfirmCreate instead of discarding.
    ui.click_text("New…");
    assert!(matches!(ui.editor.dialog, Some(Dialog::NewFlame { .. })));
    ui.click_text("Random Ordinary");
    assert!(
        matches!(
            ui.editor.dialog,
            Some(Dialog::ConfirmCreate(PendingCreate::Random {
                solid: false,
                ..
            }))
        ),
        "replacing dirty flame must gate behind ConfirmCreate"
    );
    assert!(ui.doc().xml().contains("Sierpinski Classic"));
    ui.click_text("Discard edits and create");
    assert!(ui.editor.dialog.is_none());
    assert!(ui.doc().xml().contains("Random Flame "));

    // 3. Toolbar "Mutate ▾" -> "Mutate Affines" produces a single undoable step.
    let pre_mut_xml = ui.doc().xml().to_owned();
    let pre_mut_rev = ui.doc().revision();
    ui.click_text("Mutate ▾");
    ui.click_text("Mutate Affines");
    assert_eq!(ui.doc().revision(), pre_mut_rev + 1);
    assert_ne!(ui.doc().xml(), pre_mut_xml);
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(ui.doc().xml(), pre_mut_xml);

    // 4. "+ Add Final" in left inspector adds <finalxform> and selects it;
    //    toggling "Edit post-affine on canvas" lets us drag the post triangle in 1 undo step.
    let left_panel = Rect::from_min_max(Pos2::ZERO, pos2(225.0, VIEWPORT_H));
    ui.click_text_in("+ Add Final", left_panel);
    let fid = TransformId::ordinary_final();
    assert_eq!(ui.editor.selected, Some(fid));
    assert_eq!(ui.doc().final_transforms().len(), 1);
    assert!(ui.doc().transform(fid).unwrap().post_coefs().is_none());

    ui.click_text_in("Edit post-affine on canvas", left_panel);
    assert!(ui.editor.edit_post_on_canvas);
    assert!(
        ui.find_text_rect_in("PO", Some(ui.canvas_rect())).is_some(),
        "post-affine canvas mode must paint PO handle"
    );
    let [_, px_handle, _, _] = ui.triangle_handles(fid, true);
    let pre_post_rev = ui.doc().revision();
    ui.drag(
        px_handle,
        px_handle + vec2(36.0, -24.0),
        PointerButton::Primary,
        Modifiers::NONE,
    );
    assert_eq!(ui.doc().revision(), pre_post_rev + 1);
    let post = ui
        .doc()
        .transform(fid)
        .unwrap()
        .post_coefs()
        .expect("dragging post triangle must write post attribute");
    assert!((post[0] - 1.0).abs() > 0.05 || post[1].abs() > 0.05);
    ui.press_key(Key::Z, Modifiers::COMMAND);
    assert!(ui.doc().transform(fid).unwrap().post_coefs().is_none());

    // Turn off post-canvas mode and select xform[0] via its real left-panel button for Chaos Weights.
    ui.click_text_in("Edit post-affine on canvas", left_panel);
    let x0 = TransformId::ordinary(0);
    let x0_btn = ui
        .find_text_prefix_in("xform[0]", Some(left_panel))
        .expect("xform[0] button in left panel")
        .center();
    ui.click_at(x0_btn, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(ui.editor.selected, Some(x0));
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));
    // Scroll down in right inspector if Chaos Weights is below the fold, then open it.
    for _ in 0..8 {
        if ui
            .find_text_rect_in("Chaos Weights", Some(right_panel))
            .is_some()
        {
            break;
        }
        let rp_center = right_panel.center();
        ui.step(
            vec![
                Event::PointerMoved(rp_center),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, -180.0),
                    phase: egui::TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
            Vec::new(),
            true,
        );
    }
    ui.click_text_in("Chaos Weights", right_panel);
    // Scroll a bit more so the first chaos row "-> xform[0]" is visible, then type a new weight.
    for _ in 0..4 {
        if ui
            .find_text_rect_in("-> xform[0]", Some(right_panel))
            .is_some()
        {
            break;
        }
        let rp_center = right_panel.center();
        ui.step(
            vec![
                Event::PointerMoved(rp_center),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0.0, -120.0),
                    phase: egui::TouchPhase::Move,
                    source: MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
            Vec::new(),
            true,
        );
    }
    let chaos_lbl = ui
        .find_text_rect_in("-> xform[0]", Some(right_panel))
        .expect("chaos row 0 label visible");
    let chaos_val_pos = pos2(chaos_lbl.right() + 45.0, chaos_lbl.center().y);
    let rev_before_chaos = ui.doc().revision();
    ui.click_at(chaos_val_pos, PointerButton::Primary, Modifiers::NONE);
    ui.send_text("0.25");
    ui.press_key(Key::Enter, Modifiers::NONE);
    ui.idle();
    assert_eq!(ui.doc().revision(), rev_before_chaos + 1);
    assert_eq!(ui.doc().chaos_row(x0).unwrap()[0], 0.25);
    ui.click_text_in("Reset / Clear chaos", right_panel);
    assert!(!ui.doc().xml().contains("chaos="));

    // 5. Layered <jwf-flame> Layer Manager buttons ("+ Layer", "Dup", "Del") & last-layer guard.
    let pal = "FF8040".repeat(256);
    let layered_xml = format!(
        "<jwf-flame name=\"layers\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"10\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n  <layer weight=\"1\" density=\"1\" visible=\"1\"><xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal}</palette></layer>\n</jwf-flame>\n"
    );
    let tmp = tempfile::tempdir().unwrap();
    let (_, open_layered) = HeadlessUi::open_temp_flame(tmp.path(), "layered.flame", &layered_xml);
    let mut lui = HeadlessUi::new(Some(open_layered));
    assert_eq!(lui.doc().layer_count(), 1);
    let layer_btn_region = Rect::from_min_max(Pos2::ZERO, pos2(225.0, 260.0));
    // With 1 layer, clicking disabled "Del" does nothing (last-layer guard).
    lui.click_text_in("Del", layer_btn_region);
    assert_eq!(lui.doc().layer_count(), 1);
    // "+ Layer" adds layer 1 and selects it.
    lui.click_text_in("+ Layer", layer_btn_region);
    assert_eq!(lui.doc().layer_count(), 2);
    assert_eq!(lui.editor.selected_layer, 1);
    // "Dup" duplicates layer 1 -> 3 layers.
    lui.click_text_in("Dup", layer_btn_region);
    assert_eq!(lui.doc().layer_count(), 3);
    // "Del" deletes selected layer -> 2 layers.
    lui.click_text_in("Del", layer_btn_region);
    assert_eq!(lui.doc().layer_count(), 2);
    // Ctrl+Z undoes back to 3, 2, 1 layers with exact original XML.
    lui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(lui.doc().layer_count(), 3);
    lui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(lui.doc().layer_count(), 2);
    lui.press_key(Key::Z, Modifiers::COMMAND);
    assert_eq!(lui.doc().layer_count(), 1);
    assert_eq!(lui.doc().xml(), layered_xml);
}

#[test]
fn headless_palette_studio_presets_transforms_hsbc_stops_and_undo_redo() {
    use rwildfire_flame_document::{gradient_from_stops, GradientStop, PalettePreset};

    let tmp = tempfile::tempdir().unwrap();
    let (_, open) = HeadlessUi::open_temp_flame(tmp.path(), "pal_studio.flame", ORDINARY_XML);
    let mut ui = HeadlessUi::new(Some(open));

    let orig_xml = ui.doc().xml().to_owned();
    let orig_rgb = ui.doc().palette_rgb(None).expect("palette rgb");
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));

    // Collapse Transform & Variations and Camera so Palette Studio sits cleanly at the top of the right panel.
    ui.click_text_in("Transform & Variations", right_panel);
    ui.click_text_in("Camera", right_panel);
    ui.idle();

    let scroll_right_until = |ui: &mut HeadlessUi, needle: &str| {
        for _ in 0..18 {
            if ui.find_text_rect_in(needle, Some(right_panel)).is_some() {
                return;
            }
            let rp_pos = pos2(VIEWPORT_W - 24.0, VIEWPORT_H - 40.0);
            ui.step(
                vec![
                    Event::PointerMoved(rp_pos),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -160.0),
                        phase: egui::TouchPhase::Move,
                        source: MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    },
                ],
                Modifiers::NONE,
                Vec::new(),
                true,
            );
        }
        panic!("could not scroll right panel to find {needle:?}");
    };

    // 1. Reverse -> Invert -> Smooth -> Plasma preset, each as 1 undoable step.
    scroll_right_until(&mut ui, "Reverse");
    let rev0 = ui.doc().revision();
    ui.click_text_in("Reverse", right_panel);
    assert_eq!(ui.doc().revision(), rev0 + 1);
    let after_rev = ui.doc().palette_rgb(None).unwrap();
    for i in 0..256 {
        assert_eq!(
            after_rev[i],
            orig_rgb[255 - i],
            "Reverse must reverse palette entry {i}"
        );
    }

    ui.click_text_in("Invert", right_panel);
    assert_eq!(ui.doc().revision(), rev0 + 2);
    let after_inv = ui.doc().palette_rgb(None).unwrap();
    for i in 0..256 {
        assert_eq!(
            after_inv[i],
            [
                255 - after_rev[i][0],
                255 - after_rev[i][1],
                255 - after_rev[i][2],
            ],
            "Invert must complement RGB at entry {i}"
        );
    }

    ui.click_text_in("Smooth", right_panel);
    assert_eq!(ui.doc().revision(), rev0 + 3);
    let after_smooth = ui.doc().palette_rgb(None).unwrap();
    assert_ne!(
        after_smooth, after_inv,
        "Smooth must modify non-constant palette"
    );

    scroll_right_until(&mut ui, "Plasma");
    ui.click_text_in("Plasma", right_panel);
    assert_eq!(ui.doc().revision(), rev0 + 4);
    let after_plasma = ui.doc().palette_rgb(None).unwrap();
    assert_eq!(after_plasma, PalettePreset::Plasma.rgb());

    // 2. HSBC Adjust: open header, type Hue=90, click Apply HSBC -> modifies palette in 1 undo step.
    scroll_right_until(&mut ui, "HSBC Adjust");
    ui.click_text_in("HSBC Adjust", right_panel);
    scroll_right_until(&mut ui, "Apply HSBC");
    let hue_lbl = ui
        .find_text_rect_in("Hue (°)", Some(right_panel))
        .expect("Hue label visible");
    let hue_pos = pos2(hue_lbl.right() + 45.0, hue_lbl.center().y);
    ui.click_at(hue_pos, PointerButton::Primary, Modifiers::NONE);
    ui.send_text("90");
    ui.press_key(Key::Enter, Modifiers::NONE);
    ui.idle();
    let rev_before_hsbc = ui.doc().revision();
    ui.click_text_in("Apply HSBC", right_panel);
    assert_eq!(ui.doc().revision(), rev_before_hsbc + 1);
    let after_hsbc = ui.doc().palette_rgb(None).unwrap();
    assert_ne!(
        after_hsbc, after_plasma,
        "Hue +90 HSBC must alter Plasma palette"
    );

    // Collapse HSBC Adjust so Gradient Stops fits completely inside the panel without scrolling.
    ui.click_text_in("HSBC Adjust", right_panel);
    ui.settle();

    // 3. Gradient Stops: open header, add a 5th stop via "+ Stop", click "Apply gradient".
    scroll_right_until(&mut ui, "Gradient Stops");
    ui.click_text_in("Gradient Stops", right_panel);
    ui.settle();
    scroll_right_until(&mut ui, "Apply gradient");
    let draft_key = (0usize, None);
    let stops_before = ui
        .editor
        .palette_drafts
        .get(&draft_key)
        .unwrap()
        .stops
        .len();
    assert_eq!(stops_before, 4);
    ui.click_text_in("+ Stop", right_panel);
    let stops_after = ui
        .editor
        .palette_drafts
        .get(&draft_key)
        .unwrap()
        .stops
        .clone();
    assert_eq!(
        stops_after.len(),
        5,
        "+ Stop must append a 5th gradient stop"
    );
    // Mutate stop 0 to pure red and stop 1 to pure blue so Apply gradient produces an unmistakable ramp.
    ui.editor.palette_drafts.get_mut(&draft_key).unwrap().stops = vec![
        GradientStop::new(0.0, [255, 0, 0]),
        GradientStop::new(1.0, [0, 0, 255]),
    ];
    ui.settle();
    scroll_right_until(&mut ui, "Apply gradient");
    let expected_grad = gradient_from_stops(&[
        GradientStop::new(0.0, [255, 0, 0]),
        GradientStop::new(1.0, [0, 0, 255]),
    ])
    .unwrap();
    let rev_before_grad = ui.doc().revision();
    ui.click_text_in("Apply gradient", right_panel);
    assert_eq!(ui.doc().revision(), rev_before_grad + 1);
    assert_eq!(ui.doc().palette_rgb(None).unwrap(), expected_grad);

    // 4. Undo all 6 palette edits cleanly back to exact orig_xml, then redo 1 step.
    for _ in 0..6 {
        ui.press_key(Key::Z, Modifiers::COMMAND);
    }
    assert_eq!(ui.doc().xml(), orig_xml);
    assert!(!ui.editor.dirty());
    ui.press_key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(ui.doc().palette_rgb(None).unwrap(), after_rev);
}

#[test]
fn headless_multi_flame_pack_switch_dup_reorder_delete_and_focus_isolation() {
    let pal_a = "FF2020".repeat(256);
    let pal_b = "20FF20".repeat(256);
    let pal_c = "2020FF".repeat(256);
    let flame0 = format!(
        "<flame name=\"Alpha\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"5\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\"><xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_a}</palette></flame>"
    );
    let flame1 = format!(
        "<flame name=\"Beta\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"5\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\"><xform weight=\"2\" color=\"0.5\" coefs=\"0.6 0 0 0.6 0.1 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_b}</palette></flame>"
    );
    let flame2 = format!(
        "<flame name=\"Gamma\" size=\"120 120\" center=\"0 0\" scale=\"40\" quality=\"5\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\"><xform weight=\"3\" color=\"0.9\" coefs=\"0.7 0 0 0.7 -0.1 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_c}</palette></flame>"
    );
    let pack_xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- pack header -->\n<flames>\n  {flame0}\n  <!-- mid comment -->\n  {flame1}\n  {flame2}\n</flames>\n"
    );

    let tmp = tempfile::tempdir().unwrap();
    let (_, open_pack) = HeadlessUi::open_temp_flame(tmp.path(), "pack.flame", &pack_xml);
    let mut ui = HeadlessUi::new(Some(open_pack));
    let left_panel = Rect::from_min_max(Pos2::ZERO, pos2(225.0, VIEWPORT_H));
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));

    assert!(ui.doc().is_pack());
    assert_eq!(ui.doc().pack_flames().len(), 3);
    assert_eq!(ui.doc().active_flame_index(), 0);

    // 1. Focus isolation: type into Alpha's Weight DragValue without pressing Enter,
    //    then click "#2 · Beta" in Flame Pack Browser -> the typed edit must commit to Alpha
    //    (NOT leak into Beta), and Beta must keep weight=2 verbatim!
    let w_lbl = ui
        .find_text_rect_in("Weight", Some(right_panel))
        .expect("Weight label in right panel");
    let w_pos = pos2(w_lbl.right() + 45.0, w_lbl.center().y);
    ui.click_at(w_pos, PointerButton::Primary, Modifiers::NONE);
    ui.send_text("4.25");
    ui.idle();
    ui.click_text_in("#2 · Beta", left_panel);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 1);
    assert_eq!(
        ui.doc()
            .transform(TransformId::ordinary(0))
            .unwrap()
            .weight(),
        Some(2.0),
        "Alpha's in-progress weight edit must NEVER leak onto Beta"
    );
    assert!(ui.doc().xml().contains(&flame1), "Beta bytes intact");
    assert!(ui.doc().xml().contains(&flame2), "Gamma bytes intact");
    assert!(ui.doc().xml().contains("<!-- mid comment -->"));
    // Switch back to Alpha and verify the typed weight edit actually committed to Alpha (was not discarded!).
    ui.click_text_in("#1 · Alpha", left_panel);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 0);
    assert_eq!(
        ui.doc()
            .transform(TransformId::ordinary(0))
            .unwrap()
            .weight(),
        Some(4.25),
        "Alpha's typed weight edit must commit to Alpha rather than being silently discarded"
    );
    // Undo Alpha's committed weight edit so we start clean on original pack_xml, then return to Beta.
    ui.press_key(Key::Z, Modifiers::COMMAND);
    ui.idle();
    assert_eq!(
        ui.doc()
            .transform(TransformId::ordinary(0))
            .unwrap()
            .weight(),
        Some(1.0)
    );
    ui.click_text_in("#2 · Beta", left_panel);
    assert_eq!(ui.doc().xml(), pack_xml);

    // 2. Switching flames via Pack Browser does NOT dirty document or bump revision.
    let rev0 = ui.doc().revision();
    ui.click_text_in("#3 · Gamma", left_panel);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 2);
    assert_eq!(ui.doc().revision(), rev0);
    assert!(!ui.editor.dirty());

    // 3. Reorder via "Up" (Gamma 2 -> 1), then "Down" (1 -> 2), preserving sibling bytes.
    let pack_btn_rect = Rect::from_min_max(pos2(0.0, 120.0), pos2(225.0, 260.0));
    ui.click_text_in("Up", pack_btn_rect);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 1);
    assert_eq!(ui.doc().pack_flames()[1].name.as_deref(), Some("Gamma"));
    assert!(ui.doc().xml().contains(&flame0));
    assert!(ui.doc().xml().contains(&flame1));
    assert!(ui.doc().xml().contains(&flame2));

    // 4. Duplicate via "Dup" (3 -> 4 flames) and Delete via "Del" (4 -> 3 -> 2 -> 1, then refused).
    ui.click_text_in("Dup", pack_btn_rect);
    ui.idle();
    assert_eq!(ui.doc().pack_flames().len(), 4);
    ui.click_text_in("Del", pack_btn_rect);
    ui.idle();
    assert_eq!(ui.doc().pack_flames().len(), 3);
    ui.click_text_in("Del", pack_btn_rect);
    ui.idle();
    ui.click_text_in("Del", pack_btn_rect);
    ui.idle();
    assert_eq!(ui.doc().pack_flames().len(), 1);
    let rev_at_one = ui.doc().revision();
    // Disabled "Del" on the last remaining flame must be a no-op.
    ui.click_text_in("Del", pack_btn_rect);
    ui.idle();
    assert_eq!(ui.doc().pack_flames().len(), 1);
    assert_eq!(ui.doc().revision(), rev_at_one);

    // 5. Undo all 5 pack mutations restores exact original pack_xml and 3 entries.
    for _ in 0..5 {
        ui.press_key(Key::Z, Modifiers::COMMAND);
    }
    assert_eq!(ui.doc().pack_flames().len(), 3);
    assert_eq!(ui.doc().xml(), pack_xml);

    // 6. Standalone flame "+ Duplicate Flame" promotes to a 2-flame pack and undoes cleanly.
    let (_, open_solo) = HeadlessUi::open_temp_flame(tmp.path(), "solo.flame", ORDINARY_XML);
    let mut sui = HeadlessUi::new(Some(open_solo));
    assert!(!sui.doc().is_pack());
    sui.click_text_in("+ Duplicate Flame", left_panel);
    sui.idle();
    assert!(sui.doc().is_pack());
    assert_eq!(sui.doc().pack_flames().len(), 2);
    assert_eq!(sui.doc().active_flame_index(), 1);
    sui.press_key(Key::Z, Modifiers::COMMAND);
    assert!(!sui.doc().is_pack());
    assert_eq!(sui.doc().xml(), ORDINARY_XML);
}

#[test]
fn headless_virtual_clock_wheel_stall_and_preview_draft_debounce() {
    let tmp = tempfile::tempdir().unwrap();
    let (_, open) = HeadlessUi::open_temp_flame(tmp.path(), "clock.flame", ORDINARY_XML);
    let mut ui = HeadlessUi::new(Some(open));
    let hover = ui.canvas_rect().center();
    let orig_scale = ui.doc().camera().scale;

    // 1. Single wheel tick followed by a huge virtual-clock stall (dt = 0.6s > WHEEL_COMMIT_DELAY_SECS)
    //    must commit deterministically using egui input.time with zero wall-clock sleeping.
    ui.step(
        vec![
            Event::PointerMoved(hover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.drain_smooth_scroll();
    assert!(matches!(
        ui.editor.root_drag,
        Some((RootDragSource::Wheel, _))
    ));
    assert_eq!(ui.doc().revision(), 0);

    // Advance virtual clock below threshold: MUST NOT commit yet.
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS * 0.4);
    assert!(
        matches!(ui.editor.root_drag, Some((RootDragSource::Wheel, _))),
        "wheel drag must stay staged before WHEEL_COMMIT_DELAY_SECS elapses on virtual clock"
    );
    assert_eq!(ui.doc().revision(), 0);

    // Stall frame (dt = 0.6s) pushes virtual clock past wheel_commit_due -> commits as rev 1.
    ui.advance_time(0.6);
    assert!(ui.editor.root_drag.is_none());
    assert_eq!(ui.doc().revision(), 1);
    let scale_after_1 = ui.doc().camera().scale;
    assert!(scale_after_1 > orig_scale * 1.15);

    // 2. A fresh wheel tick arriving AFTER the stall must open a brand-new undo step (rev 2),
    //    not overwrite rev 1.
    ui.step(
        vec![
            Event::PointerMoved(hover),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: egui::TouchPhase::Move,
                source: MouseWheelSource::Unknown,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.drain_smooth_scroll();
    ui.advance_time(WHEEL_COMMIT_DELAY_SECS + 0.05);
    assert_eq!(ui.doc().revision(), 2);
    assert!(ui.doc().camera().scale > scale_after_1 * 1.15);

    // 3. Virtual-clock draft_due debounce: dragging a triangle handle schedules a draft render
    //    deadline on egui's virtual clock and clears it once virtual time passes the deadline.
    let x0 = TransformId::ordinary(0);
    let [_, xh, _, _] = ui.triangle_handles(x0, false);
    ui.step(
        vec![
            Event::PointerMoved(xh),
            Event::PointerButton {
                pos: xh,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    ui.step(
        vec![Event::PointerMoved(xh + vec2(18.0, 0.0))],
        Modifiers::NONE,
        Vec::new(),
        true,
    );
    assert!(ui.editor.drag.is_some());
    assert!(
        ui.editor.draft_due.is_some(),
        "mid-drag edit must arm virtual-clock draft_due timer"
    );
    let due = ui.editor.draft_due.unwrap();
    assert!(
        due >= ui.time && due <= ui.time + 0.2,
        "draft_due ({due}) must be anchored to egui virtual time ({})",
        ui.time
    );
    ui.advance_time(0.2);
    assert!(
        ui.editor.draft_due.is_none(),
        "advancing virtual clock past draft_due must fire and clear the draft timer"
    );
    // Cleanly cancel the drag with Escape.
    ui.press_key(Key::Escape, Modifiers::NONE);
    assert!(ui.editor.drag.is_none());
}

#[test]
fn headless_pack_thumbnail_gallery_cache_invalidation_and_switch() {
    let tmp = tempfile::tempdir().unwrap();
    let ord = FlameTemplate::SierpinskiClassic.build();
    let sld = FlameTemplate::SolidSculpt.build();
    let pack_xml = format!("<flames>\n{}\n{}\n</flames>\n", ord.xml(), sld.xml());
    let (_, open_pack) = HeadlessUi::open_temp_flame(tmp.path(), "gallery.flame", &pack_xml);
    let mut ui = HeadlessUi::new(Some(open_pack));
    let left_panel = Rect::from_min_max(pos2(0.0, 0.0), pos2(225.0, VIEWPORT_H));

    // Inspect painted left-panel image meshes (excluding the egui font atlas Managed(0)),
    // sorted top-to-bottom so row 0 corresponds to pack entry #1 and row 1 to pack entry #2.
    let painted_gallery_textures = |ui: &HeadlessUi| -> Vec<(egui::TextureId, Rect)> {
        fn visit(shape: &Shape, region: Rect, out: &mut Vec<(egui::TextureId, Rect)>) {
            match shape {
                Shape::Mesh(mesh) => {
                    if mesh.texture_id != egui::TextureId::Managed(0) {
                        let rect = mesh.calc_bounds();
                        if region.contains(rect.center()) {
                            out.push((mesh.texture_id, rect));
                        }
                    }
                }
                Shape::Vec(v) => {
                    for s in v {
                        visit(s, region, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in &ui.last_shapes {
            visit(&cs.shape, left_panel, &mut out);
        }
        out.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
        out
    };

    let check_no_thumbnail_failure = |ui: &HeadlessUi| {
        if let Some((_, _, _, _, ref keys)) = ui.editor.pack_thumb_keys_cache {
            for (i, &k) in keys.iter().enumerate() {
                if let Some(ThumbnailEntry::Failed(err)) = ui.editor.thumbnail_cache.peek(k) {
                    panic!("pack entry #{i} thumbnail failed immediately: {err}");
                }
            }
        }
    };

    // 1. Drive synchronization purely through Editor::draw frames until BOTH gallery rows paint
    //    distinct uploaded thumbnail textures inside the left panel (no direct sync calls).
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let mut initial_painted = painted_gallery_textures(&ui);
    while initial_painted.len() < 2 && std::time::Instant::now() < deadline {
        check_no_thumbnail_failure(&ui);
        ui.idle();
        initial_painted = painted_gallery_textures(&ui);
        if initial_painted.len() < 2 {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    check_no_thumbnail_failure(&ui);
    assert_eq!(
        initial_painted.len(),
        2,
        "both pack gallery rows must paint real thumbnail textures in the left panel"
    );
    let tex0_orig = initial_painted[0].0;
    let tex1_orig = initial_painted[1].0;
    assert_ne!(
        tex0_orig, tex1_orig,
        "ordinary and solid pack rows must paint distinct texture handles"
    );

    // 2. Clicking entry #2 switches active flame without dirtying and preserves BOTH painted
    //    row textures in place.
    let entry2 = ui
        .find_text_prefix_in("#2 · ", Some(left_panel))
        .expect("#2 entry in Flame Pack gallery");
    ui.click_at(entry2.center(), PointerButton::Primary, Modifiers::NONE);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 1);
    assert!(ui.doc().is_solid());
    assert!(!ui.editor.dirty());
    let after_switch = painted_gallery_textures(&ui);
    assert_eq!(after_switch.len(), 2);
    assert_eq!(after_switch[0].0, tex0_orig);
    assert_eq!(after_switch[1].0, tex1_orig);

    // 3. Switch back to entry #1 and edit via real ArrowRight keyboard nudge ->
    //    row 0 invalidates and repaints a NEW texture handle while sibling row 1 keeps its
    //    exact original TextureId untouched.
    let entry1 = ui
        .find_text_prefix_in("#1 · ", Some(left_panel))
        .expect("#1 entry in Flame Pack gallery");
    ui.click_at(entry1.center(), PointerButton::Primary, Modifiers::NONE);
    ui.idle();
    assert_eq!(ui.doc().active_flame_index(), 0);
    ui.press_key(Key::ArrowRight, Modifiers::NONE);
    ui.idle();
    assert!(ui.editor.dirty());

    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let mut edited_painted = painted_gallery_textures(&ui);
    while (edited_painted.len() < 2 || edited_painted[0].0 == tex0_orig)
        && std::time::Instant::now() < deadline
    {
        check_no_thumbnail_failure(&ui);
        ui.idle();
        edited_painted = painted_gallery_textures(&ui);
        if edited_painted.len() < 2 || edited_painted[0].0 == tex0_orig {
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    check_no_thumbnail_failure(&ui);
    assert_eq!(edited_painted.len(), 2);
    assert_ne!(
        edited_painted[0].0, tex0_orig,
        "editing flame #1 must invalidate and paint a fresh thumbnail texture for row 0"
    );
    assert_eq!(
        edited_painted[1].0, tex1_orig,
        "editing flame #1 must preserve sibling row 1's exact painted TextureId"
    );

    // 4. Undo via Ctrl+Z immediately restores row 0's exact original TextureId from cache
    //    within a single frame (zero re-render wait needed).
    ui.press_key(Key::Z, Modifiers::COMMAND);
    ui.idle();
    assert!(!ui.editor.dirty());
    let undone_painted = painted_gallery_textures(&ui);
    assert_eq!(undone_painted.len(), 2);
    assert_eq!(
        undone_painted[0].0, tex0_orig,
        "undoing flame #1 must immediately repaint its cached original TextureId"
    );
    assert_eq!(undone_painted[1].0, tex1_orig);
}

#[test]
fn headless_render_queue_presets_enqueue_noclobber_cancel_and_nonblocking_edit() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};

    let tmp = tempfile::tempdir().unwrap();
    let ord = FlameTemplate::SierpinskiClassic.build();
    let sld = FlameTemplate::SolidSculpt.build();
    let pack_xml = format!("<flames>\n{}\n{}\n</flames>\n", ord.xml(), sld.xml());
    let (_, open_pack) = HeadlessUi::open_temp_flame(tmp.path(), "qpack.flame", &pack_xml);
    let mut ui = HeadlessUi::new(Some(open_pack));
    let right_panel =
        Rect::from_min_max(pos2(VIEWPORT_W - 295.0, 0.0), pos2(VIEWPORT_W, VIEWPORT_H));

    // Collapse upper sections so Render Queue sits cleanly in the right panel.
    for hdr in [
        "Transform & Variations",
        "Camera",
        "Tone & Background",
        "Palette",
    ] {
        if let Some(r) = ui.find_text_rect_in(hdr, Some(right_panel)) {
            ui.click_at(r.center(), PointerButton::Primary, Modifiers::NONE);
        }
    }
    ui.idle();

    let scroll_right_until = |ui: &mut HeadlessUi, target: &str| -> Rect {
        let scroll_pt = pos2(VIEWPORT_W - 24.0, VIEWPORT_H - 40.0);
        for _ in 0..30 {
            if let Some(r) = ui
                .find_text_rect_in(target, Some(right_panel))
                .or_else(|| ui.find_text_prefix_in(target, Some(right_panel)))
            {
                return r;
            }
            ui.step(
                vec![
                    Event::PointerMoved(scroll_pt),
                    Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0.0, -160.0),
                        phase: egui::TouchPhase::Move,
                        source: MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    },
                ],
                Modifiers::NONE,
                Vec::new(),
                true,
            );
            ui.drain_smooth_scroll();
        }
        panic!("could not scroll right inspector to {target:?}");
    };

    // Helper: decode full RGB PNG payload and assert non-empty expected dimensions.
    let decode_and_verify_rgb_png = |path: &Path, exp_w: u32, exp_h: u32| {
        let data = std::fs::read(path).expect("read exported PNG");
        let mut reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .expect("decode PNG header");
        let info = reader.info();
        assert_eq!(info.width, exp_w);
        assert_eq!(info.height, exp_h);
        assert_eq!(info.color_type, png::ColorType::Rgb);
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let out = reader
            .next_frame(&mut buf)
            .expect("decode full PNG image data");
        assert_eq!(out.width, exp_w);
        assert_eq!(out.height, exp_h);
        assert_eq!(out.buffer_size(), (exp_w * exp_h * 3) as usize);
    };

    // 1. Expand the collapsible "Render Queue" section via synthesized pointer click.
    let rq_hdr = scroll_right_until(&mut ui, "Render Queue");
    ui.click_at(rq_hdr.center(), PointerButton::Primary, Modifiers::NONE);
    let _ = scroll_right_until(&mut ui, "+ Enqueue Active");

    // 2. Drive Export Preset buttons via real UI clicks and assert exact preset values.
    for (label, expected_preset, exp_w, exp_h, exp_q, exp_rgba) in [
        ("4K", ExportPreset::Uhd4K, "3840", "2160", "20", false),
        (
            "Square 2048",
            ExportPreset::Square2048,
            "2048",
            "2048",
            "35",
            false,
        ),
        (
            "RGBA Transparent",
            ExportPreset::RgbaTransparent,
            "1920",
            "1080",
            "20",
            true,
        ),
        ("1080p", ExportPreset::Hd1080p, "1920", "1080", "20", false),
    ] {
        let btn = ui
            .find_text_rect_in(label, Some(right_panel))
            .unwrap_or_else(|| panic!("preset button {label:?} should be visible"));
        ui.click_at(btn.center(), PointerButton::Primary, Modifiers::NONE);
        assert_eq!(ui.editor.queue_preset, expected_preset);
        assert_eq!(ui.editor.queue_width, exp_w);
        assert_eq!(ui.editor.queue_height, exp_h);
        assert_eq!(ui.editor.queue_quality, exp_q);
        assert_eq!(ui.editor.queue_rgba, exp_rgba);
    }

    // 3. Enter custom W=48, H=36, Q=2 through the real TextEdit widgets (verifying preset
    //    switches to `Custom` automatically).
    for (lbl, text) in [("W", "48"), ("H", "36"), ("Q", "2")] {
        let r = ui
            .find_text_rect_in(lbl, Some(right_panel))
            .unwrap_or_else(|| panic!("queue field label {lbl:?} visible"));
        let edit_pos = pos2(r.right() + 20.0, r.center().y);
        ui.click_at(edit_pos, PointerButton::Primary, Modifiers::NONE);
        ui.press_key(Key::A, Modifiers::COMMAND);
        ui.send_text(text);
        ui.press_key(Key::Enter, Modifiers::NONE);
    }
    assert_eq!(ui.editor.queue_preset, ExportPreset::Custom);
    assert_eq!(ui.editor.queue_width, "48");
    assert_eq!(ui.editor.queue_height, "36");
    assert_eq!(ui.editor.queue_quality, "2");

    // Pre-create a colliding sentinel file matching the first expected basename so no-clobber
    // allocation must pick exact `_2.png` without touching the sentinel.
    let sentinel = tmp.path().join("qpack_01_Sierpinski_Classic.png");
    std::fs::write(&sentinel, b"DO-NOT-CLOBBER").unwrap();

    // 4. Click "+ Enqueue Active" via synthesized click, wait for real PNG export, verify
    //    exact `_2.png` basename, sentinel intact, and full decoded RGB frame.
    let enq_active = scroll_right_until(&mut ui, "+ Enqueue Active");
    ui.click_at(enq_active.center(), PointerButton::Primary, Modifiers::NONE);
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while ui.editor.render_queue.has_active_jobs() && std::time::Instant::now() < deadline {
        ui.idle();
        std::thread::sleep(Duration::from_millis(15));
    }
    let jobs_after_1 = ui.editor.render_queue.jobs();
    assert_eq!(jobs_after_1.len(), 1);
    assert!(
        matches!(
            jobs_after_1[0].status,
            QueueJobStatus::Completed { size: [48, 36], .. }
        ),
        "expected completed active render job, got {:?}",
        jobs_after_1[0].status
    );
    assert_eq!(
        jobs_after_1[0].destination.file_name().unwrap(),
        "qpack_01_Sierpinski_Classic_2.png"
    );
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"DO-NOT-CLOBBER");
    decode_and_verify_rgb_png(&jobs_after_1[0].destination, 48, 36);

    // 5. Click "+ Enqueue Pack (2)" via synthesized click, decode BOTH exported pack PNGs
    //    (ordinary + solid), then click "Clear finished" to empty all 3 completed entries.
    let enq_pack = scroll_right_until(&mut ui, "+ Enqueue Pack (2)");
    ui.click_at(enq_pack.center(), PointerButton::Primary, Modifiers::NONE);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while ui.editor.render_queue.has_active_jobs() && std::time::Instant::now() < deadline {
        ui.idle();
        std::thread::sleep(Duration::from_millis(15));
    }
    let jobs_after_pack = ui.editor.render_queue.jobs();
    assert_eq!(jobs_after_pack.len(), 3);
    let mut seen_paths = HashSet::new();
    for j in &jobs_after_pack {
        assert!(
            matches!(j.status, QueueJobStatus::Completed { size: [48, 36], .. }),
            "expected completed pack job, got {:?}",
            j.status
        );
        decode_and_verify_rgb_png(&j.destination, 48, 36);
        assert!(seen_paths.insert(j.destination.clone()));
    }
    let clear_btn = scroll_right_until(&mut ui, "Clear finished");
    ui.click_at(clear_btn.center(), PointerButton::Primary, Modifiers::NONE);
    assert!(
        ui.editor.render_queue.jobs().is_empty(),
        "Clear finished UI button must empty completed render queue jobs"
    );

    // 6. Deterministic gated runner (reusing `RenderQueueWorker::spawn_with_runner`):
    //    hold a running job in `Running` so BOTH (a) non-blocking editing during an active
    //    render and (b) real UI Cancel + Remove with zero publication are 100% deterministic
    //    and scheduler-independent on Linux and Windows x64.
    let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
    let retired = Arc::new(AtomicUsize::new(0));
    let saw_cancel = Arc::new(AtomicBool::new(false));
    let g_runner = Arc::clone(&gate);
    let r_runner = Arc::clone(&retired);
    let c_runner = Arc::clone(&saw_cancel);
    ui.editor.render_queue = crate::render_queue::RenderQueueWorker::spawn_with_runner(
        move |spec, cancelled| {
            let (lock, cv) = &*g_runner;
            {
                let mut st = lock.lock().unwrap();
                st.0 = true; // entered Running
                cv.notify_all();
                let _ = cv
                    .wait_timeout_while(st, Duration::from_secs(10), |s| !s.1)
                    .unwrap();
            }
            c_runner.store(cancelled.load(Ordering::Relaxed), Ordering::SeqCst);
            // Stage a real valid PNG even after cancellation to prove the queue NEVER
            // publishes a staged file for a cancelled attempt.
            let staged =
                spec.pinned_dir
                    .stage_hires_png(&spec.file_name, [2, 2], &[200; 12], false)?;
            r_runner.fetch_add(1, Ordering::SeqCst);
            Ok((staged, [2, 2]))
        },
        || {},
    )
    .unwrap();

    let enq_gated = scroll_right_until(&mut ui, "+ Enqueue Active");
    ui.click_at(enq_gated.center(), PointerButton::Primary, Modifiers::NONE);
    // Wait (bounded) for the worker thread to enter Running.
    {
        let (lock, cv) = &*gate;
        let st = lock.lock().unwrap();
        let (st, _) = cv
            .wait_timeout_while(st, Duration::from_secs(5), |s| !s.0)
            .unwrap();
        assert!(st.0, "gated render job must enter Running state");
    }
    ui.idle();
    let gated_jobs = ui.editor.render_queue.jobs();
    assert_eq!(gated_jobs.len(), 1);
    assert_eq!(gated_jobs[0].status, QueueJobStatus::Running);
    let gated_dest = gated_jobs[0].destination.clone();

    // (a) Non-blocking editing: while the worker is deterministically held in `Running`,
    //     translating a transform via ArrowRight MUST commit immediately.
    let rev_while_running = ui.doc().revision();
    ui.press_key(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        ui.doc().revision(),
        rev_while_running + 1,
        "editing must commit immediately while a render queue job is held in Running"
    );
    assert_eq!(
        ui.editor.render_queue.jobs()[0].status,
        QueueJobStatus::Running
    );

    // (b) Click real "Cancel" UI button while the row is stably in `Running`, then release
    //     the runner and wait for it to retire before asserting Cancelled + no publication.
    let cancel_btn = scroll_right_until(&mut ui, "Cancel");
    ui.click_at(cancel_btn.center(), PointerButton::Primary, Modifiers::NONE);
    {
        let (lock, cv) = &*gate;
        let mut st = lock.lock().unwrap();
        st.1 = true;
        cv.notify_all();
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while retired.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        retired.load(Ordering::SeqCst),
        1,
        "runner must retire cleanly"
    );
    assert!(
        saw_cancel.load(Ordering::SeqCst),
        "Cancel button must signal cancellation flag"
    );
    // Give the worker one brief moment to complete post-runner state check and drop staged file.
    ui.idle();
    let jobs_cancelled = ui.editor.render_queue.jobs();
    assert_eq!(jobs_cancelled.len(), 1);
    assert_eq!(jobs_cancelled[0].status, QueueJobStatus::Cancelled);
    assert!(
        !gated_dest.exists(),
        "cancelled render queue job must never publish its staged PNG"
    );

    let remove_btn = scroll_right_until(&mut ui, "Remove");
    ui.click_at(remove_btn.center(), PointerButton::Primary, Modifiers::NONE);
    assert!(
        ui.editor.render_queue.jobs().is_empty(),
        "Remove UI button must delete the cancelled job from the queue"
    );
}
