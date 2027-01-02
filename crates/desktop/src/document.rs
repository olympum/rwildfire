// SPDX-License-Identifier: GPL-3.0-or-later
use rwildfire_flame_document::{
    AffineVertex, CameraSettings, DocumentError, FlameDocument, TransformId, MAX_DOCUMENT_BYTES,
};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_XML_BYTES: u64 = MAX_DOCUMENT_BYTES as u64;

pub(crate) struct OpenDocument {
    pub(crate) document: FlameDocument,
    pub(crate) path: PathBuf,
    saved_xml: Option<String>,
}

impl OpenDocument {
    pub(crate) fn open(path: PathBuf) -> Result<Self, String> {
        let read = || -> io::Result<String> {
            if !path.metadata()?.is_file() {
                return Err(io::Error::other("not a regular file"));
            }
            let mut source = String::new();
            File::open(&path)?
                .take(MAX_XML_BYTES + 1)
                .read_to_string(&mut source)?;
            if source.len() as u64 > MAX_XML_BYTES {
                return Err(io::Error::other("flame XML exceeds 16 MiB"));
            }
            Ok(source)
        };
        let saved_xml = read().map_err(|error| format!("{}: {error}", path.display()))?;
        let document = FlameDocument::open(&saved_xml)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self {
            document,
            path,
            saved_xml: Some(saved_xml),
        })
    }

    /// Creates an in-memory document from a built-in template or seeded random generator.
    /// Marked unsaved (`dirty() == true`) until `save_copy` writes it to disk.
    pub(crate) fn from_generated(
        document: FlameDocument,
        suggested_name: impl Into<PathBuf>,
    ) -> Self {
        Self {
            document,
            path: suggested_name.into(),
            saved_xml: None,
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        self.saved_xml.as_deref() != Some(self.document.xml())
    }

    pub(crate) fn save_copy(&mut self, destination: &Path) -> io::Result<()> {
        let bytes = self.document.save().as_bytes();
        if bytes.len() as u64 > MAX_XML_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "flame XML exceeds 16 MiB",
            ));
        }
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        staged
            .persist_noclobber(destination)
            .map_err(|err| err.error)?;
        self.saved_xml = Some(self.document.xml().to_owned());
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DragKind {
    /// Translates the whole affine triangle `(O, X, Y)` together.
    Translate,
    /// Moves a single triangle vertex while keeping the other two fixed.
    Vertex(AffineVertex),
    /// Rotates the X and Y basis vectors around the origin `O`.
    Rotate {
        origin_screen: [f32; 2],
        start_angle: f64,
    },
    /// Uniformly scales the X and Y basis vectors around the origin `O`.
    Scale {
        origin_screen: [f32; 2],
        start_dist: f64,
    },
}

/// Pointer motion stages an affine gesture against the original gesture state.
/// The authoritative document is only edited once, when the gesture ends, so
/// one Undo reverses the entire drag.
pub(crate) struct Drag {
    pub(crate) id: TransformId,
    pub(crate) post: bool,
    pub(crate) kind: DragKind,
    pub(crate) target: [f64; 2],
    initial_coefs: [f64; 6],
    target_coefs: [f64; 6],
    start: [f32; 2],
    units_per_point: f64,
}

impl Drag {
    /// Starts a whole-triangle translation drag (edits only `coefs[4..6]`).
    pub(crate) fn new(
        id: TransformId,
        initial: [f64; 2],
        start: [f32; 2],
        units_per_point: f64,
    ) -> Self {
        let coefs = [1.0, 0.0, 0.0, 1.0, initial[0], initial[1]];
        Self {
            id,
            post: false,
            kind: DragKind::Translate,
            target: initial,
            initial_coefs: coefs,
            target_coefs: coefs,
            start,
            units_per_point,
        }
    }

    /// Starts a whole-triangle post-affine translation drag preserving all 6 `post` coefficients.
    pub(crate) fn new_post_translate(
        id: TransformId,
        initial_coefs: [f64; 6],
        start: [f32; 2],
        units_per_point: f64,
    ) -> Self {
        Self {
            id,
            post: true,
            kind: DragKind::Translate,
            target: [initial_coefs[4], initial_coefs[5]],
            initial_coefs,
            target_coefs: initial_coefs,
            start,
            units_per_point,
        }
    }

    /// Marks this drag as targeting the transform's post-affine (`post`) attribute.
    pub(crate) fn for_post(mut self) -> Self {
        self.post = true;
        self
    }

    /// Starts a single-vertex drag (`Origin`, `XAxis`, or `YAxis`).
    pub(crate) fn new_vertex(
        id: TransformId,
        initial_coefs: [f64; 6],
        vertex: AffineVertex,
        start: [f32; 2],
        units_per_point: f64,
    ) -> Self {
        Self {
            id,
            post: false,
            kind: DragKind::Vertex(vertex),
            target: [initial_coefs[4], initial_coefs[5]],
            initial_coefs,
            target_coefs: initial_coefs,
            start,
            units_per_point,
        }
    }

    /// Starts a rotation drag around the transform's origin `O`.
    pub(crate) fn new_rotate(
        id: TransformId,
        initial_coefs: [f64; 6],
        origin_screen: [f32; 2],
        start: [f32; 2],
        units_per_point: f64,
    ) -> Self {
        let dx = f64::from(start[0] - origin_screen[0]);
        let dy = f64::from(origin_screen[1] - start[1]);
        let start_angle = dy.atan2(dx);
        Self {
            id,
            post: false,
            kind: DragKind::Rotate {
                origin_screen,
                start_angle,
            },
            target: [initial_coefs[4], initial_coefs[5]],
            initial_coefs,
            target_coefs: initial_coefs,
            start,
            units_per_point,
        }
    }

    /// Starts a uniform scale drag around the transform's origin `O`.
    /// Returns `None` if `start` is too close (`< 1.0` screen points) to the pivot.
    pub(crate) fn new_scale(
        id: TransformId,
        initial_coefs: [f64; 6],
        origin_screen: [f32; 2],
        start: [f32; 2],
        units_per_point: f64,
    ) -> Option<Self> {
        let dx = f64::from(start[0] - origin_screen[0]);
        let dy = f64::from(origin_screen[1] - start[1]);
        let start_dist = dx.hypot(dy);
        if !start_dist.is_finite() || start_dist < 1.0 {
            return None;
        }
        Some(Self {
            id,
            post: false,
            kind: DragKind::Scale {
                origin_screen,
                start_dist,
            },
            target: [initial_coefs[4], initial_coefs[5]],
            initial_coefs,
            target_coefs: initial_coefs,
            start,
            units_per_point,
        })
    }

    /// Effective 2×3 affine coefficients for live canvas overlay rendering.
    pub(crate) fn effective_coefs(&self, base_coefs: [f64; 6]) -> [f64; 6] {
        match self.kind {
            DragKind::Translate => [
                base_coefs[0],
                base_coefs[1],
                base_coefs[2],
                base_coefs[3],
                self.target[0],
                self.target[1],
            ],
            DragKind::Vertex(_) | DragKind::Rotate { .. } | DragKind::Scale { .. } => {
                self.target_coefs
            }
        }
    }

    pub(crate) fn move_to(&mut self, point: [f32; 2]) -> bool {
        if !point[0].is_finite() || !point[1].is_finite() {
            return false;
        }
        let [a0, b0, c0, d0, e0, f0] = self.initial_coefs;
        let dx = f64::from(point[0] - self.start[0]) * self.units_per_point;
        let dy = -f64::from(point[1] - self.start[1]) * self.units_per_point;
        let next = match self.kind {
            DragKind::Translate => [a0, b0, c0, d0, e0 + dx, f0 + dy],
            DragKind::Vertex(AffineVertex::Origin) => {
                [a0 - dx, b0 - dy, c0 - dx, d0 - dy, e0 + dx, f0 + dy]
            }
            DragKind::Vertex(AffineVertex::XAxis) => [a0 + dx, b0 + dy, c0, d0, e0, f0],
            DragKind::Vertex(AffineVertex::YAxis) => [a0, b0, c0 + dx, d0 + dy, e0, f0],
            DragKind::Rotate {
                origin_screen,
                start_angle,
            } => {
                let rx = f64::from(point[0] - origin_screen[0]);
                let ry = f64::from(origin_screen[1] - point[1]);
                if rx.hypot(ry) < 1e-6 {
                    return false;
                }
                let delta = ry.atan2(rx) - start_angle;
                let (s, c) = delta.sin_cos();
                [
                    a0 * c - b0 * s,
                    a0 * s + b0 * c,
                    c0 * c - d0 * s,
                    c0 * s + d0 * c,
                    e0,
                    f0,
                ]
            }
            DragKind::Scale {
                origin_screen,
                start_dist,
            } => {
                if point == self.start {
                    self.initial_coefs
                } else {
                    let rx = f64::from(point[0] - origin_screen[0]);
                    let ry = f64::from(origin_screen[1] - point[1]);
                    let factor = (rx.hypot(ry) / start_dist).clamp(0.05, 20.0);
                    [a0 * factor, b0 * factor, c0 * factor, d0 * factor, e0, f0]
                }
            }
        };
        if !next.iter().all(|v| v.is_finite()) || self.target_coefs == next {
            return false;
        }
        self.target_coefs = next;
        self.target = [next[4], next[5]];
        true
    }

    pub(crate) fn preview(&self, document: &FlameDocument) -> Result<FlameDocument, DocumentError> {
        let mut draft = document.clone_without_history();
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
        if self.post {
            if self.target_coefs == self.initial_coefs {
                return Ok(false);
            }
            document.set_post_coefs(self.id, self.target_coefs)
        } else {
            match self.kind {
                DragKind::Translate => {
                    document.set_translation(self.id, self.target[0], self.target[1])
                }
                DragKind::Vertex(_) | DragKind::Rotate { .. } | DragKind::Scale { .. } => {
                    document.set_coefs(self.id, self.target_coefs)
                }
            }
        }
    }
}

/// Staged numeric attribute drag from the right-hand transform/variation inspector.
/// Mirrors `Drag`: live preview drafts never mutate the authoritative document, and
/// releasing the control commits once as a single undo step.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AttrDrag {
    pub(crate) id: TransformId,
    pub(crate) attr: String,
    pub(crate) value: f64,
}

impl AttrDrag {
    pub(crate) fn preview(&self, document: &FlameDocument) -> Result<FlameDocument, DocumentError> {
        let mut draft = document.clone_without_history();
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
        document.set_xform_numeric_attr(self.id, &self.attr, self.value)
    }
}

/// Identifies a single numeric root-level setting edited from the Scene inspector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootScalarTarget {
    CenterX,
    CenterY,
    Scale,
    Rotate,
    CamPitchDeg,
    CamYawDeg,
    CamPerspective,
    Brightness,
    Gamma,
    GammaThreshold,
    Vibrancy,
    Saturation,
    BackgroundR,
    BackgroundG,
    BackgroundB,
    SolidAoIntensity,
    SolidSmoothRadius,
    SolidLightAltitude(usize),
    SolidLightAzimuth(usize),
    SolidLightIntensity(usize),
    LayerWeight(usize),
    LayerDensity(usize),
    PostCoef(TransformId, usize),
    YzCoef(TransformId, usize),
    ZxCoef(TransformId, usize),
    ChaosWeight(TransformId, usize),
}

pub(crate) fn apply_root_scalar(
    document: &mut FlameDocument,
    target: RootScalarTarget,
    value: f64,
) -> Result<bool, DocumentError> {
    match target {
        RootScalarTarget::CenterX => {
            let cur = document.camera().center;
            document.set_center([value, cur[1]])
        }
        RootScalarTarget::CenterY => {
            let cur = document.camera().center;
            document.set_center([cur[0], value])
        }
        RootScalarTarget::Scale => document.set_scale(value),
        RootScalarTarget::Rotate => document.set_rotate(value),
        RootScalarTarget::CamPitchDeg => document.set_cam_pitch(value.to_radians()),
        RootScalarTarget::CamYawDeg => document.set_cam_yaw(value.to_radians()),
        RootScalarTarget::CamPerspective => document.set_cam_perspective(value),
        RootScalarTarget::Brightness => document.set_brightness(value),
        RootScalarTarget::Gamma => document.set_gamma(value),
        RootScalarTarget::GammaThreshold => document.set_gamma_threshold(value),
        RootScalarTarget::Vibrancy => document.set_vibrancy(value),
        RootScalarTarget::Saturation => document.set_saturation(value),
        RootScalarTarget::BackgroundR => {
            let mut bg = document.tone().background;
            bg[0] = value;
            document.set_background(bg)
        }
        RootScalarTarget::BackgroundG => {
            let mut bg = document.tone().background;
            bg[1] = value;
            document.set_background(bg)
        }
        RootScalarTarget::BackgroundB => {
            let mut bg = document.tone().background;
            bg[2] = value;
            document.set_background(bg)
        }
        RootScalarTarget::SolidAoIntensity => document.set_solid_ao_intensity(value),
        RootScalarTarget::SolidSmoothRadius => document.set_solid_shadow_smooth_radius(value),
        RootScalarTarget::SolidLightAltitude(i) => document.set_solid_light_altitude(i, value),
        RootScalarTarget::SolidLightAzimuth(i) => document.set_solid_light_azimuth(i, value),
        RootScalarTarget::SolidLightIntensity(i) => document.set_solid_light_intensity(i, value),
        RootScalarTarget::LayerWeight(l) => document.set_layer_weight(l, value),
        RootScalarTarget::LayerDensity(l) => document.set_layer_density(l, value),
        RootScalarTarget::PostCoef(id, idx) => {
            let mut coefs = document
                .transform(id)
                .ok_or(DocumentError::UnknownTransform(id))?
                .post_coefs()
                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            if idx < 6 {
                coefs[idx] = value;
            }
            document.set_post_coefs(id, coefs)
        }
        RootScalarTarget::YzCoef(id, idx) => {
            let mut coefs = document
                .transform(id)
                .ok_or(DocumentError::UnknownTransform(id))?
                .yz_coefs()
                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            if idx < 6 {
                coefs[idx] = value;
            }
            document.set_yz_coefs(id, coefs)
        }
        RootScalarTarget::ZxCoef(id, idx) => {
            let mut coefs = document
                .transform(id)
                .ok_or(DocumentError::UnknownTransform(id))?
                .zx_coefs()
                .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
            if idx < 6 {
                coefs[idx] = value;
            }
            document.set_zx_coefs(id, coefs)
        }
        RootScalarTarget::ChaosWeight(id, to_idx) => document.set_chaos_weight(id, to_idx, value),
    }
}

/// Computes the exact screen-point-to-camera-unit scale and inverse 2D roll angle
/// for viewport panning, matching `rwildfire-cpu`'s `pixels_per_unit` (`scale * cam_zoom * size_ratio`)
/// and ordinary 2D roll projection.
pub(crate) fn viewport_pan_mapping(
    cam: CameraSettings,
    is_solid: bool,
    preview_native: Option<[f32; 2]>,
    displayed_size: [f32; 2],
    fallback_extent: f32,
) -> (f64, f64) {
    let fallback = 2.0 / f64::from(fallback_extent.max(1.0));
    let units_per_point = match (preview_native, cam.size) {
        (Some([tw, th]), Some([doc_w, doc_h]))
            if tw.is_finite()
                && th.is_finite()
                && tw > 0.0
                && th > 0.0
                && displayed_size[0].is_finite()
                && displayed_size[0] > 0.0 =>
        {
            let size_ratio = (f64::from(tw) / doc_w as f64 + f64::from(th) / doc_h as f64) * 0.5;
            let eff_ppu = cam.scale * cam.cam_zoom * size_ratio;
            let px_per_pt = f64::from(tw) / f64::from(displayed_size[0]);
            let upp = px_per_pt / eff_ppu;
            if upp.is_finite() && upp > 0.0 {
                upp
            } else {
                fallback
            }
        }
        (Some([tw, _]), None)
            if tw.is_finite()
                && tw > 0.0
                && displayed_size[0].is_finite()
                && displayed_size[0] > 0.0 =>
        {
            let eff_ppu = cam.scale * cam.cam_zoom;
            let upp = (f64::from(tw) / f64::from(displayed_size[0])) / eff_ppu;
            if upp.is_finite() && upp > 0.0 {
                upp
            } else {
                fallback
            }
        }
        _ => fallback,
    };
    let roll_rad =
        if !is_solid && cam.cam_pitch == 0.0 && cam.cam_yaw == 0.0 && cam.cam_perspective == 0.0 {
            -std::f64::consts::PI * cam.rotate / 180.0
        } else {
            0.0
        };
    (units_per_point, roll_rad)
}

/// Unclamped log2 zoom delta for a mouse-wheel scroll delta (`scroll_y / 400.0`):
/// `wheel_zoom_log2(d) + wheel_zoom_log2(-d) == 0.0` across any smooth-scroll split.
pub(crate) fn wheel_zoom_log2(scroll_y: f32) -> f64 {
    if !scroll_y.is_finite() {
        return 0.0;
    }
    f64::from(scroll_y) / 400.0
}

fn scale_by_pow2(start_scale: f64, log2_delta: f64) -> Option<f64> {
    if !start_scale.is_finite() || start_scale <= 0.0 || !log2_delta.is_finite() {
        return None;
    }
    let next = (start_scale.log2() + log2_delta).exp2();
    (next.is_finite() && next > 0.0).then_some(next)
}

/// Staged root-level edit gesture (viewport pan/orbit/wheel-zoom or Scene inspector slider drag).
/// Live preview renders drafts without mutating the authoritative document; releasing
/// commits once for single-step Undo/Redo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RootDrag {
    Pan {
        start_center: [f64; 2],
        current_center: [f64; 2],
        start_screen: [f32; 2],
        units_per_point: f64,
        roll_rad: f64,
    },
    Orbit {
        start_yaw: f64,
        start_pitch: f64,
        current_yaw: f64,
        current_pitch: f64,
        start_screen: [f32; 2],
    },
    Zoom {
        start_scale: f64,
        total_log2: f64,
        current_scale: f64,
    },
    Scalar {
        target: RootScalarTarget,
        value: f64,
    },
}

const ORBIT_RADIANS_PER_POINT: f64 = 0.008;

impl RootDrag {
    pub(crate) fn new_pan(
        start_center: [f64; 2],
        start_screen: [f32; 2],
        units_per_point: f64,
        roll_rad: f64,
    ) -> Self {
        Self::Pan {
            start_center,
            current_center: start_center,
            start_screen,
            units_per_point,
            roll_rad,
        }
    }

    pub(crate) fn new_orbit(start_yaw: f64, start_pitch: f64, start_screen: [f32; 2]) -> Self {
        Self::Orbit {
            start_yaw,
            start_pitch,
            current_yaw: start_yaw,
            current_pitch: start_pitch,
            start_screen,
        }
    }

    pub(crate) fn new_zoom(start_scale: f64) -> Self {
        Self::Zoom {
            start_scale,
            total_log2: 0.0,
            current_scale: start_scale,
        }
    }

    pub(crate) fn new_scalar(target: RootScalarTarget, value: f64) -> Self {
        Self::Scalar { target, value }
    }

    pub(crate) fn apply_wheel_delta(&mut self, scroll_y: f32) -> bool {
        let Self::Zoom {
            start_scale,
            total_log2,
            current_scale,
        } = self
        else {
            return false;
        };
        let step = wheel_zoom_log2(scroll_y);
        if step == 0.0 {
            return false;
        }
        let next_log2 = *total_log2 + step;
        // Tolerance (~2e-3 scroll points) absorbs f32 smooth-scroll decay drift on opposing
        // bursts without zeroing `total_log2`, so subsequent small increments still accumulate.
        let next = if next_log2.abs() <= 5.0e-6 {
            *start_scale
        } else {
            let Some(scaled) = scale_by_pow2(*start_scale, next_log2) else {
                return false;
            };
            scaled
        };
        *total_log2 = next_log2;
        if next == *current_scale {
            return false;
        }
        *current_scale = next;
        true
    }

    pub(crate) fn move_pointer(&mut self, point: [f32; 2]) -> bool {
        if !point[0].is_finite() || !point[1].is_finite() {
            return false;
        }
        match self {
            Self::Pan {
                start_center,
                current_center,
                start_screen,
                units_per_point,
                roll_rad,
            } => {
                // Dragging pointer right/down shifts the fractal right/down by moving
                // the camera window center by the inverse-rolled negative screen delta.
                let dx_s = f64::from(point[0] - start_screen[0]) * *units_per_point;
                let dy_s = f64::from(point[1] - start_screen[1]) * *units_per_point;
                let (s, c) = roll_rad.sin_cos();
                let dcx = -(dx_s * c - dy_s * s);
                let dcy = -(dx_s * s + dy_s * c);
                let next = [start_center[0] + dcx, start_center[1] + dcy];
                if !next.iter().all(|v| v.is_finite()) || *current_center == next {
                    return false;
                }
                *current_center = next;
                true
            }
            Self::Orbit {
                start_yaw,
                start_pitch,
                current_yaw,
                current_pitch,
                start_screen,
            } => {
                let dyaw = f64::from(point[0] - start_screen[0]) * ORBIT_RADIANS_PER_POINT;
                let dpitch = f64::from(point[1] - start_screen[1]) * ORBIT_RADIANS_PER_POINT;
                let next_yaw = *start_yaw + dyaw;
                let next_pitch = *start_pitch + dpitch;
                if !next_yaw.is_finite()
                    || !next_pitch.is_finite()
                    || (*current_yaw == next_yaw && *current_pitch == next_pitch)
                {
                    return false;
                }
                *current_yaw = next_yaw;
                *current_pitch = next_pitch;
                true
            }
            Self::Zoom { .. } | Self::Scalar { .. } => false,
        }
    }

    pub(crate) fn preview(&self, document: &FlameDocument) -> Result<FlameDocument, DocumentError> {
        let mut draft = document.clone_without_history();
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
        match *self {
            Self::Pan { current_center, .. } => document.set_center(current_center),
            Self::Orbit {
                current_yaw,
                current_pitch,
                ..
            } => document.set_camera_orbit(current_yaw, current_pitch),
            Self::Zoom {
                start_scale,
                current_scale,
                ..
            } => {
                if current_scale == start_scale {
                    Ok(false)
                } else {
                    document.set_scale(current_scale)
                }
            }
            Self::Scalar { target, value } => apply_root_scalar(document, target, value),
        }
    }
}
