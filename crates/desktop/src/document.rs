// SPDX-License-Identifier: GPL-3.0-or-later
use rwildfire_flame_document::{AffineVertex, DocumentError, FlameDocument, TransformId};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

pub(crate) struct OpenDocument {
    pub(crate) document: FlameDocument,
    pub(crate) path: PathBuf,
    saved_xml: String,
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
            saved_xml,
        })
    }

    pub(crate) fn dirty(&self) -> bool {
        self.document.xml() != self.saved_xml
    }

    pub(crate) fn save_copy(&mut self, destination: &Path) -> io::Result<()> {
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(self.document.save().as_bytes())?;
        staged.as_file().sync_all()?;
        staged
            .persist_noclobber(destination)
            .map_err(|err| err.error)?;
        self.saved_xml = self.document.xml().to_owned();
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
            kind: DragKind::Translate,
            target: initial,
            initial_coefs: coefs,
            target_coefs: coefs,
            start,
            units_per_point,
        }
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
        let mut draft = FlameDocument::open(document.xml())?;
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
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
        let mut draft = FlameDocument::open(document.xml())?;
        self.apply(&mut draft)?;
        Ok(draft)
    }

    pub(crate) fn apply(&self, document: &mut FlameDocument) -> Result<bool, DocumentError> {
        document.set_xform_numeric_attr(self.id, &self.attr, self.value)
    }
}
