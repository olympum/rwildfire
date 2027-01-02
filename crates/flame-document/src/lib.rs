// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable flame documents with byte-preserving XML edits.
//!
//! This crate is the document foundation for a desktop editor. It deliberately
//! does not depend on the CPU renderer or a UI toolkit: it opens flame XML,
//! describes the editable transforms, and applies planar translation changes by
//! splicing validated byte spans from the original source.
//!
//! # Supported layouts
//!
//! - An **ordinary** flame is a `<flame>` root with direct `<xform>` children.
//!   A solid flame is an ordinary flame whose sld_render_enabled attribute is
//!   "1"; the layout and attribute bytes are otherwise the same.
//! - A **layered** flame is a `<jwf-flame>` root whose direct `<layer>` children
//!   each contain `<xform>` children.
//!
//! Only ordinary `<xform>` elements are exposed as editable transforms.
//! `<finalxform>`, `<bgxform>`, `<palette>`, unknown elements, comments, processing
//! instructions, and every attribute other than a transform's coefs are opaque
//! to this foundation and are retained verbatim.
//!
//! # Byte preservation and undo
//!
//! The original XML string is the document. A translation edit locates the
//! target coefs attribute with roxmltree, validates that the reported value span
//! is inside the source, lands on character boundaries, and sits between its
//! attribute quotes, then replaces only the bytes of the planar translation
//! tokens whose values change. The other four affine tokens and all whitespace
//! are untouched. Undo and redo are exact source snapshots, so an undone
//! document is byte-for-byte the previous document.
//!
//! Unsupported XML is never dropped by a save: saving returns the source string
//! itself. Elements the structural model does not understand are reported by
//! [`FlameDocument::diagnostics`] with their parent path, and transforms whose
//! coefs cannot be read are reported and refused as edit targets. Unknown
//! attributes are preserved but are not individually reported; they do not
//! affect transform addressing.

use std::fmt;
use std::ops::Range;

use roxmltree::{Document, Node};

mod advanced_edit;
mod generate;
mod pack;
mod palette_edit;
mod root_edit;
mod xform_edit;

pub use advanced_edit::{LayerInfo, MAX_LAYERS};
pub use generate::{generate_palette_rgb, generate_random_flame, FlameTemplate};
pub use pack::{PackFlameInfo, MAX_PACK_FLAMES};
pub use palette_edit::{
    adjust_hsbc_rgb, format_map_palette, format_ugr_palette, gradient_from_stops, invert_rgb,
    next_gap_stop_position, parse_map_palette, parse_ugr_palette, reverse_rgb,
    sample_stops_from_rgb, smooth_rgb, GradientStop, PalettePreset, MAX_GRADIENT_STOPS,
    MAX_PALETTE_FILE_BYTES, MAX_SMOOTH_PASSES,
};
pub use root_edit::{
    CameraSettings, SolidLightSettings, SolidLightingSettings, SolidShadowType, ToneSettings,
};

/// Maximum XML document byte size admitted on open and produced by edits (16 MiB).
pub const MAX_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;

/// Maximum total XML bytes retained across undo/redo history snapshots (64 MiB).
const MAX_HISTORY_BYTES: usize = 64 * 1024 * 1024;

/// The XML layout of an opened flame document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A `<flame>` root with direct `<xform>` children. Solid flames use this
    /// layout and are identified separately by [`FlameDocument::is_solid`].
    Ordinary,
    /// A `<jwf-flame>` root with `<layer>` children.
    Layered,
}

/// A stable address for an editable transform (`<xform>` or `<finalxform>`).
///
/// Ordinary flames use [`TransformId::ordinary`] / [`TransformId::ordinary_final`].
/// Layered flames use [`TransformId::layered`] / [`TransformId::layered_final`].
/// For ordinary `<xform>` addresses, the index counts only `<xform>` elements in
/// document order among the direct children of the addressed container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TransformId {
    layer: Option<usize>,
    is_final: bool,
    index: usize,
}

impl TransformId {
    /// Address an `<xform>` directly under an ordinary `<flame>` root.
    #[must_use]
    pub const fn ordinary(index: usize) -> Self {
        Self {
            layer: None,
            is_final: false,
            index,
        }
    }

    /// Address an `<xform>` inside a `<layer>` of a layered `<jwf-flame>`.
    #[must_use]
    pub const fn layered(layer: usize, index: usize) -> Self {
        Self {
            layer: Some(layer),
            is_final: false,
            index,
        }
    }

    /// Address the first `<finalxform>` directly under an ordinary `<flame>` root.
    #[must_use]
    pub const fn ordinary_final() -> Self {
        Self::ordinary_final_at(0)
    }

    /// Address the `index`-th `<finalxform>` directly under an ordinary `<flame>` root.
    #[must_use]
    pub const fn ordinary_final_at(index: usize) -> Self {
        Self {
            layer: None,
            is_final: true,
            index,
        }
    }

    /// Address the first `<finalxform>` inside a `<layer>` of a layered `<jwf-flame>`.
    #[must_use]
    pub const fn layered_final(layer: usize) -> Self {
        Self::layered_final_at(layer, 0)
    }

    /// Address the `index`-th `<finalxform>` inside a `<layer>` of a layered `<jwf-flame>`.
    #[must_use]
    pub const fn layered_final_at(layer: usize, index: usize) -> Self {
        Self {
            layer: Some(layer),
            is_final: true,
            index,
        }
    }

    /// The layer index for a layered transform, or None for an ordinary one.
    #[must_use]
    pub const fn layer(self) -> Option<usize> {
        self.layer
    }

    /// Whether this address refers to a `<finalxform>` element.
    #[must_use]
    pub const fn is_final(self) -> bool {
        self.is_final
    }

    /// The index among `<xform>` siblings in the addressed container (0 for `<finalxform>`).
    #[must_use]
    pub const fn index(self) -> usize {
        self.index
    }
}

impl fmt::Display for TransformId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.layer, self.is_final, self.index) {
            (Some(layer), false, idx) => write!(f, "layer[{layer}]/xform[{idx}]"),
            (None, false, idx) => write!(f, "xform[{idx}]"),
            (Some(layer), true, 0) => write!(f, "layer[{layer}]/finalxform"),
            (Some(layer), true, idx) => write!(f, "layer[{layer}]/finalxform[{idx}]"),
            (None, true, 0) => write!(f, "finalxform"),
            (None, true, idx) => write!(f, "finalxform[{idx}]"),
        }
    }
}

/// One of the three defining vertices of a 2D affine transform triangle.
///
/// For `coefs="a b c d e f"`, the triangle vertices in world space are:
/// - `Origin` (`O`) = `(e, f)`
/// - `XAxis` (`X`) = `(e + a, f + b)`
/// - `YAxis` (`Y`) = `(e + c, f + d)`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AffineVertex {
    /// The origin vertex `O = (e, f)`.
    Origin,
    /// The X-axis tip `X = (e + a, f + b)`.
    XAxis,
    /// The Y-axis tip `Y = (e + c, f + d)`.
    YAxis,
}

/// A single raw attribute parsed from an `<xform>` element (preserving exact
/// raw XML names including JWildfire `#N#` indexed variation syntax).
#[derive(Clone, Debug, PartialEq)]
pub struct TransformAttr {
    /// Raw attribute name as it appears in the XML source.
    pub name: String,
    /// Raw attribute value as it appears in the XML source.
    pub value: String,
    /// Parsed finite `f64` value, if the raw attribute parses as a finite number.
    pub numeric: Option<f64>,
}

/// An active variation and its owned parameters on an `<xform>` element.
#[derive(Clone, Debug, PartialEq)]
pub struct VariationEntry {
    /// Raw variation attribute name (e.g. `"waves2"` or `"nBlur#1#"`).
    pub name: String,
    /// Variation weight/amount.
    pub amount: f64,
    /// Parameters belonging to this variation (`(full_attr_name, raw_value, numeric)`).
    pub params: Vec<(String, String, Option<f64>)>,
}

/// Description of one editable transform (`<xform>` or `<finalxform>`).
#[derive(Clone, Debug, PartialEq)]
pub struct Transform {
    id: TransformId,
    coefs: Option<[f64; 6]>,
    post_coefs: Option<[f64; 6]>,
    yz_coefs: Option<[f64; 6]>,
    zx_coefs: Option<[f64; 6]>,
    weight: Option<f64>,
    color: Option<f64>,
    symmetry: Option<f64>,
    opacity: Option<f64>,
    attributes: Vec<TransformAttr>,
}

impl Transform {
    /// The address of this transform.
    #[must_use]
    pub const fn id(&self) -> TransformId {
        self.id
    }

    /// The six affine coefficients, or None when the XML value is missing or
    /// not six finite numbers. Unreadable transforms are preserved but are not
    /// editable.
    #[must_use]
    pub const fn coefs(&self) -> Option<[f64; 6]> {
        self.coefs
    }

    /// The six post-affine coefficients (`post` attribute), if present and valid.
    #[must_use]
    pub const fn post_coefs(&self) -> Option<[f64; 6]> {
        self.post_coefs
    }

    /// The post-affine triangle vertices `[O, X, Y]` in world space, if `post` is present and finite.
    #[must_use]
    pub fn post_triangle(&self) -> Option<[[f64; 2]; 3]> {
        let [a, b, c, d, e, f] = self.post_coefs?;
        let verts = [[e, f], [e + a, f + b], [e + c, f + d]];
        verts
            .iter()
            .flatten()
            .all(|v| v.is_finite())
            .then_some(verts)
    }

    /// The six YZ-plane 3D affine coefficients (`yzCoefs` attribute), if present and valid.
    #[must_use]
    pub const fn yz_coefs(&self) -> Option<[f64; 6]> {
        self.yz_coefs
    }

    /// The six ZX-plane 3D affine coefficients (`zxCoefs` attribute), if present and valid.
    #[must_use]
    pub const fn zx_coefs(&self) -> Option<[f64; 6]> {
        self.zx_coefs
    }

    /// The transform's probability weight (`weight` attribute), if present and finite.
    #[must_use]
    pub const fn weight(&self) -> Option<f64> {
        self.weight
    }

    /// The transform's palette color index (`color` attribute), if present and finite.
    #[must_use]
    pub const fn color(&self) -> Option<f64> {
        self.color
    }

    /// The transform's color speed (`symmetry` attribute), if present and finite.
    #[must_use]
    pub const fn symmetry(&self) -> Option<f64> {
        self.symmetry
    }

    /// The transform's draw opacity (`opacity` attribute), if present and finite.
    #[must_use]
    pub const fn opacity(&self) -> Option<f64> {
        self.opacity
    }

    /// All raw attributes on this `<xform>` element in document order.
    #[must_use]
    pub fn attributes(&self) -> &[TransformAttr] {
        &self.attributes
    }

    /// Groups non-reserved numeric attributes into active variations and their
    /// owned parameters using the shared ownership resolver (recognizing exact
    /// underscore variation names, `#N#` indexed instances, and `nb_*` aliases).
    #[must_use]
    pub fn variations(&self) -> Vec<VariationEntry> {
        xform_edit::resolve_variations(&self.attributes)
    }

    /// The planar translation component (x, y) of the affine coefficients.
    #[must_use]
    pub fn translation(&self) -> Option<[f64; 2]> {
        self.coefs.map(|coefs| [coefs[4], coefs[5]])
    }

    /// The affine triangle vertices `[O, X, Y]` in world space, where
    /// `O = (e, f)`, `X = (e + a, f + b)`, and `Y = (e + c, f + d)`.
    /// Returns `None` if `coefs` is missing or any vertex overflows to non-finite.
    #[must_use]
    pub fn triangle(&self) -> Option<[[f64; 2]; 3]> {
        let [a, b, c, d, e, f] = self.coefs?;
        let verts = [[e, f], [e + a, f + b], [e + c, f + d]];
        verts
            .iter()
            .flatten()
            .all(|v| v.is_finite())
            .then_some(verts)
    }

    /// The centroid of the affine triangle `(O + X + Y) / 3` using an overflow-safe mean.
    #[must_use]
    pub fn triangle_centroid(&self) -> Option<[f64; 2]> {
        let [o, x, y] = self.triangle()?;
        let mean3 = |u: f64, v: f64, w: f64| {
            let s = u + v + w;
            if s.is_finite() {
                s / 3.0
            } else {
                // Exact exponent shift (* 0.25) avoids both overflow and rounding drift at f64::MAX.
                (u * 0.25 + v * 0.25 + w * 0.25) / 0.75
            }
        };
        let c = [mean3(o[0], x[0], y[0]), mean3(o[1], x[1], y[1])];
        c.iter().all(|v| v.is_finite()).then_some(c)
    }

    /// Whether this transform's affine coefficients can be edited.
    #[must_use]
    pub const fn is_editable(&self) -> bool {
        self.coefs.is_some()
    }
}

/// Content retained verbatim but not interpreted by the document model.
///
/// Unknown attributes are also retained verbatim, but are not listed here
/// because they never affect transform addressing. A save always returns the
/// original source string, so no unsupported XML is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Diagnostic {
    /// An element the structural model does not understand. The path names its
    /// parent and the name is the local or namespace-qualified element name.
    UnsupportedElement { path: String, name: String },
    /// An editable `<xform>` has no coefs attribute.
    MissingCoefs { transform: TransformId },
    /// An editable `<xform>` has a coefs value that is not six finite numbers.
    /// The value is retained unchanged.
    MalformedCoefs {
        transform: TransformId,
        reason: String,
    },
}

/// Errors returned while opening or editing a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentError {
    /// The input is not well-formed XML.
    MalformedXml(String),
    /// The root element is not an ordinary or layered flame.
    UnsupportedRoot(String),
    /// The transform address does not identify an editable `<xform>`.
    UnknownTransform(TransformId),
    /// The transform's coefs attribute is missing.
    MissingCoefs(TransformId),
    /// The transform's coefs attribute cannot be read as six finite numbers.
    MalformedCoefs {
        transform: TransformId,
        reason: String,
    },
    /// A requested translation is not finite.
    NonFiniteTranslation,
    /// One or more requested affine coefficients or transform parameters are not finite.
    NonFiniteCoefs,
    /// A requested numeric attribute value is not finite.
    NonFiniteNumber { attribute: String },
    /// An attribute or variation name is syntactically invalid or protected.
    InvalidAttributeName(String),
    /// A transform scalar property is outside its valid domain.
    InvalidTransformValue {
        attribute: &'static str,
        reason: String,
    },
    /// A root flame attribute is outside its valid domain.
    InvalidRootValue {
        attribute: &'static str,
        reason: String,
    },
    /// A `<palette>` element is missing, unsupported, or malformed.
    InvalidPalette { reason: String },
    /// A solid lighting edit was attempted on a non-solid flame.
    NotSolidDocument,
    /// A solid light index is out of range for the flame's configured lights.
    InvalidLightIndex { index: usize, count: usize },
    /// The root element's byte span could not be validated against the XML source.
    InvalidRootSpan,
    /// Refused deleting the last remaining `<xform>` in a container.
    CannotDeleteLastTransform,
    /// A `<finalxform>` already exists in the addressed container.
    FinalTransformAlreadyExists,
    /// Refused deleting the last remaining `<layer>` in a `<jwf-flame>`.
    CannotDeleteLastLayer,
    /// A layer operation was attempted on a non-layered `<flame>` document.
    NotLayeredDocument,
    /// A layer index is out of range for the document's `<layer>` list.
    InvalidLayerIndex { index: usize, count: usize },
    /// Adding or duplicating a layer would exceed the supported layer cap.
    TooManyLayers { max: usize },
    /// A `<flames>` pack contains no `<flame>` or `<jwf-flame>` children.
    EmptyPack,
    /// A `<flames>` pack exceeds the supported maximum number of flame entries.
    TooManyPackFlames { max: usize },
    /// A flame index is out of range for the document's pack entries.
    InvalidFlameIndex { index: usize, count: usize },
    /// Refused deleting the last remaining flame in a `<flames>` pack.
    CannotDeleteLastFlame,
    /// Document XML exceeds the maximum admitted byte size ([`MAX_DOCUMENT_BYTES`]).
    DocumentTooLarge { max: usize },
    /// A `chaos` matrix row could not be safely updated to match the new transform count.
    MalformedChaos { reason: String },
    /// An element's byte span could not be validated against the XML source.
    InvalidElementSpan(TransformId),
    /// roxmltree's attribute value span did not validate against the source.
    InvalidAttributeSpan {
        transform: TransformId,
        attribute: &'static str,
    },
    /// A candidate edit changed more than the requested translation.
    EditNotApplied,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedXml(message) => write!(f, "malformed XML: {message}"),
            Self::UnsupportedRoot(root) => {
                write!(
                    f,
                    "expected a flame, jwf-flame, or flames root, found {root}"
                )
            }
            Self::UnknownTransform(id) => write!(f, "unknown editable transform {id}"),
            Self::MissingCoefs(id) => write!(f, "transform {id} has no coefs attribute"),
            Self::MalformedCoefs { transform, reason } => {
                write!(f, "transform {transform} has unreadable coefs: {reason}")
            }
            Self::NonFiniteTranslation => write!(f, "translation must be finite"),
            Self::NonFiniteCoefs => write!(f, "affine coefficients must be finite"),
            Self::NonFiniteNumber { attribute } => {
                write!(f, "attribute {attribute:?} must be finite")
            }
            Self::InvalidAttributeName(name) => {
                write!(f, "invalid or protected attribute name {name:?}")
            }
            Self::InvalidTransformValue { attribute, reason } => {
                write!(f, "invalid {attribute}: {reason}")
            }
            Self::InvalidRootValue { attribute, reason } => {
                write!(f, "invalid {attribute}: {reason}")
            }
            Self::InvalidPalette { reason } => write!(f, "invalid palette: {reason}"),
            Self::NotSolidDocument => {
                write!(f, "solid lighting edits require sld_render_enabled=\"1\"")
            }
            Self::InvalidLightIndex { index, count } => {
                write!(f, "solid light index {index} out of range (0..{count})")
            }
            Self::InvalidRootSpan => {
                write!(f, "could not validate XML root element span")
            }
            Self::CannotDeleteLastTransform => {
                write!(f, "cannot delete the last remaining transform")
            }
            Self::FinalTransformAlreadyExists => {
                write!(f, "container already has a finalxform")
            }
            Self::CannotDeleteLastLayer => {
                write!(f, "cannot delete the last remaining layer")
            }
            Self::NotLayeredDocument => {
                write!(f, "layer operations require a layered jwf-flame document")
            }
            Self::InvalidLayerIndex { index, count } => {
                write!(f, "layer index {index} out of range (0..{count})")
            }
            Self::TooManyLayers { max } => {
                write!(f, "cannot exceed maximum of {max} layers")
            }
            Self::EmptyPack => {
                write!(f, "flames pack contains no flame or jwf-flame entries")
            }
            Self::TooManyPackFlames { max } => {
                write!(f, "flames pack cannot exceed maximum of {max} flames")
            }
            Self::InvalidFlameIndex { index, count } => {
                write!(f, "flame index {index} out of range (0..{count})")
            }
            Self::CannotDeleteLastFlame => {
                write!(f, "cannot delete the last remaining flame in a pack")
            }
            Self::DocumentTooLarge { max } => {
                write!(f, "flame XML exceeds maximum size of {max} bytes")
            }
            Self::MalformedChaos { reason } => {
                write!(f, "cannot update chaos matrix: {reason}")
            }
            Self::InvalidElementSpan(id) => {
                write!(f, "could not validate XML element span for transform {id}")
            }
            Self::InvalidAttributeSpan {
                transform,
                attribute,
            } => write!(
                f,
                "roxmltree reported an invalid {attribute} span for transform {transform}"
            ),
            Self::EditNotApplied => write!(f, "the edit did not produce the requested document"),
        }
    }
}

impl std::error::Error for DocumentError {}

#[derive(Clone, Debug)]
pub(crate) struct HistoryStep {
    pub(crate) before_xml: String,
    pub(crate) before_active: usize,
    pub(crate) after_xml: String,
    pub(crate) after_active: usize,
    pub(crate) pack_structural: bool,
}

impl HistoryStep {
    fn byte_len(&self) -> usize {
        self.before_xml.len().saturating_add(self.after_xml.len())
    }
}

/// An opened, editable flame document.
///
/// Supports standalone `<flame>` / `<jwf-flame>` documents and multi-flame
/// `<flames>` packs. Editing methods never re-serialize the tree; they splice
/// only validated byte spans and preserve every untouched byte (including
/// sibling flames in a pack).
#[derive(Clone, Debug)]
pub struct FlameDocument {
    source: String,
    pack: Option<pack::PackState>,
    standalone_info: PackFlameInfo,
    layout: Layout,
    solid: bool,
    layer_count: usize,
    layers: Vec<LayerInfo>,
    transforms: Vec<Transform>,
    final_transforms: Vec<Transform>,
    diagnostics: Vec<Diagnostic>,
    undo: Vec<HistoryStep>,
    redo: Vec<HistoryStep>,
    history_bytes: usize,
    last_history_pack_structural: bool,
    revision: u64,
}

impl FlameDocument {
    /// Open a well-formed flame document (standalone `<flame>` / `<jwf-flame>`
    /// or multi-flame `<flames>` pack).
    ///
    /// Unsupported structural elements do not prevent opening: they are listed
    /// in [`Self::diagnostics`] and retained in [`Self::xml`].
    ///
    /// # Errors
    ///
    /// Returns [`DocumentError::MalformedXml`] for invalid XML,
    /// [`DocumentError::UnsupportedRoot`] when the root is not a plain
    /// `flame`, `jwf-flame`, or `flames` element, [`DocumentError::EmptyPack`]
    /// for an empty `<flames>` pack, and [`DocumentError::TooManyPackFlames`]
    /// when a pack exceeds [`MAX_PACK_FLAMES`].
    pub fn open(xml: &str) -> Result<Self, DocumentError> {
        let parsed = pack::parse_full_document(xml, 0)?;
        Ok(Self {
            source: parsed.active_source,
            pack: parsed.pack,
            standalone_info: parsed.standalone_info,
            layout: parsed.analysis.layout,
            solid: parsed.analysis.solid,
            layer_count: parsed.analysis.layer_count,
            layers: parsed.analysis.layers,
            transforms: parsed.analysis.transforms,
            final_transforms: parsed.analysis.final_transforms,
            diagnostics: parsed.analysis.diagnostics,
            undo: Vec::new(),
            redo: Vec::new(),
            history_bytes: 0,
            last_history_pack_structural: false,
            revision: 0,
        })
    }

    /// Clones the document state (including pack selection) without cloning undo/redo
    /// history. Useful for staging drag previews or candidate CPU validations.
    #[must_use]
    pub fn clone_without_history(&self) -> Self {
        Self {
            source: self.source.clone(),
            pack: self.pack.clone(),
            standalone_info: self.standalone_info.clone(),
            layout: self.layout,
            solid: self.solid,
            layer_count: self.layer_count,
            layers: self.layers.clone(),
            transforms: self.transforms.clone(),
            final_transforms: self.final_transforms.clone(),
            diagnostics: self.diagnostics.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            history_bytes: 0,
            last_history_pack_structural: false,
            revision: self.revision,
        }
    }

    /// Whether the most recent `undo()` or `redo()` call crossed a pack-structural edit
    /// (duplication, deletion, reordering, or promotion) that may replace the active flame
    /// even when `active_flame_index()` happens to remain numerically equal.
    #[must_use]
    pub const fn last_history_was_pack_structural(&self) -> bool {
        self.last_history_pack_structural
    }

    /// Number of currently retained undo steps (bounded by memory cap).
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// The document layout.
    #[must_use]
    pub const fn layout(&self) -> Layout {
        self.layout
    }

    /// Whether the document carries the solid-renderer marker
    /// sld_render_enabled="1".
    #[must_use]
    pub const fn is_solid(&self) -> bool {
        self.solid
    }

    /// The number of layers. An ordinary flame has one implicit layer.
    #[must_use]
    pub const fn layer_count(&self) -> usize {
        self.layer_count
    }

    /// Metadata for every `<layer>` element in a layered `<jwf-flame>` document
    /// (empty for ordinary `<flame>` documents).
    #[must_use]
    pub fn layers(&self) -> &[LayerInfo] {
        &self.layers
    }

    /// All editable ordinary `<xform>` transforms in document order.
    #[must_use]
    pub fn transforms(&self) -> &[Transform] {
        &self.transforms
    }

    /// All `<finalxform>` transforms in document order (at most one per container).
    #[must_use]
    pub fn final_transforms(&self) -> &[Transform] {
        &self.final_transforms
    }

    /// Look up the `<finalxform>` for an ordinary flame (`None`) or a layer (`Some(layer)`).
    #[must_use]
    pub fn final_transform(&self, layer: Option<usize>) -> Option<&Transform> {
        let target = match layer {
            Some(l) => TransformId::layered_final(l),
            None => TransformId::ordinary_final(),
        };
        self.final_transforms.iter().find(|t| t.id == target)
    }

    /// Look up an editable transform (`<xform>` or `<finalxform>`) by address.
    #[must_use]
    pub fn transform(&self, id: TransformId) -> Option<&Transform> {
        if id.is_final {
            self.final_transforms
                .iter()
                .find(|transform| transform.id == id)
        } else {
            self.transforms.iter().find(|transform| transform.id == id)
        }
    }

    /// Unsupported structural content and unreadable transform values, in
    /// document order.
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The exact XML source, including edits (the full `<flames>` document for packs).
    #[must_use]
    pub fn xml(&self) -> &str {
        match &self.pack {
            Some(pack) => &pack.full_xml,
            None => &self.source,
        }
    }

    /// Save the document as exact XML bytes.
    ///
    /// Because the source string is the document, this cannot drop or rewrite
    /// unsupported XML.
    #[must_use]
    pub fn save(&self) -> &str {
        self.xml()
    }

    /// Consume the document and return its exact XML.
    #[must_use]
    pub fn into_xml(self) -> String {
        match self.pack {
            Some(pack) => pack.full_xml,
            None => self.source,
        }
    }

    /// Monotonically increasing revision. Successful edits, undo, and redo each
    /// increment it; rejected or no-op operations do not.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether an undo snapshot is available.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether a redo snapshot is available.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Set the planar translation (x, y) of an editable transform.
    ///
    /// Returns Ok(true) when the source bytes changed, or Ok(false) when the
    /// requested translation is already present.
    ///
    /// # Errors
    ///
    /// Returns an error, without changing the document, for an unknown
    /// transform, an unreadable or missing coefs value, a non-finite input,
    /// or a span that no longer validates.
    pub fn set_translation(
        &mut self,
        id: TransformId,
        x: f64,
        y: f64,
    ) -> Result<bool, DocumentError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(DocumentError::NonFiniteTranslation);
        }
        self.edit_translation(id, |_| (x, y))
    }

    /// Translate an editable transform by (dx, dy) in the document plane.
    ///
    /// Returns Ok(true) when the source bytes changed, or Ok(false) for a zero
    /// or already-present delta.
    ///
    /// # Errors
    ///
    /// Returns an error, without changing the document, for an unknown
    /// transform, an unreadable or missing coefs value, a non-finite input or
    /// sum, or a span that no longer validates.
    pub fn translate(&mut self, id: TransformId, dx: f64, dy: f64) -> Result<bool, DocumentError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(DocumentError::NonFiniteTranslation);
        }
        self.edit_translation(id, |coefs| (coefs[4] + dx, coefs[5] + dy))
    }

    /// Set all six affine coefficients `[a, b, c, d, e, f]` of an editable
    /// transform, splicing only the numeric tokens whose values change.
    ///
    /// Returns `Ok(true)` when the source bytes changed, or `Ok(false)` when
    /// all six coefficients already equal `coefs`.
    ///
    /// # Errors
    ///
    /// Returns an error without changing the document if any coefficient is
    /// non-finite, the transform is unknown or unreadable, or the span fails
    /// validation.
    pub fn set_coefs(&mut self, id: TransformId, coefs: [f64; 6]) -> Result<bool, DocumentError> {
        if !coefs.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteCoefs);
        }
        if id.is_final && self.transform(id).is_some_and(|t| t.coefs.is_none()) {
            return self.insert_or_replace_final_coefs(id, coefs);
        }
        self.edit_coefs(id, |_| coefs, DocumentError::NonFiniteCoefs)
    }

    /// Rotate an editable transform's affine basis vectors `(a, b)` and `(c, d)`
    /// counter-clockwise by `radians` around its origin `(e, f)`.
    ///
    /// # Errors
    ///
    /// Returns `DocumentError::NonFiniteCoefs` if `radians` or any rotated
    /// coefficient is non-finite.
    pub fn rotate_affine(&mut self, id: TransformId, radians: f64) -> Result<bool, DocumentError> {
        if !radians.is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        let (sin_r, cos_r) = radians.sin_cos();
        self.edit_coefs(
            id,
            |[a, b, c, d, e, f]| {
                [
                    a * cos_r - b * sin_r,
                    a * sin_r + b * cos_r,
                    c * cos_r - d * sin_r,
                    c * sin_r + d * cos_r,
                    e,
                    f,
                ]
            },
            DocumentError::NonFiniteCoefs,
        )
    }

    /// Scale an editable transform's X basis `(a, b)` by `sx` and Y basis
    /// `(c, d)` by `sy`, leaving its origin `(e, f)` unchanged.
    ///
    /// # Errors
    ///
    /// Returns `DocumentError::NonFiniteCoefs` if `sx`, `sy`, or any scaled
    /// coefficient is non-finite.
    pub fn scale_affine(
        &mut self,
        id: TransformId,
        sx: f64,
        sy: f64,
    ) -> Result<bool, DocumentError> {
        if !sx.is_finite() || !sy.is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        self.edit_coefs(
            id,
            |[a, b, c, d, e, f]| [a * sx, b * sx, c * sy, d * sy, e, f],
            DocumentError::NonFiniteCoefs,
        )
    }

    /// Shear an editable transform's affine basis vectors by `(shx, shy)`,
    /// mapping each basis vector `(u, v)` to `(u + shx * v, shy * u + v)` while
    /// leaving its origin `(e, f)` unchanged.
    ///
    /// # Errors
    ///
    /// Returns `DocumentError::NonFiniteCoefs` if `shx`, `shy`, or any sheared
    /// coefficient is non-finite.
    pub fn shear_affine(
        &mut self,
        id: TransformId,
        shx: f64,
        shy: f64,
    ) -> Result<bool, DocumentError> {
        if !shx.is_finite() || !shy.is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        self.edit_coefs(
            id,
            |[a, b, c, d, e, f]| [a + shx * b, shy * a + b, c + shx * d, shy * c + d, e, f],
            DocumentError::NonFiniteCoefs,
        )
    }

    /// Move a single vertex (`Origin`, `XAxis`, or `YAxis`) of an editable
    /// transform's affine triangle to `world_xy`, keeping the other two
    /// vertices fixed in world space.
    ///
    /// # Errors
    ///
    /// Returns `DocumentError::NonFiniteCoefs` if `world_xy` or any resulting
    /// coefficient is non-finite.
    pub fn move_affine_vertex(
        &mut self,
        id: TransformId,
        vertex: AffineVertex,
        world_xy: [f64; 2],
    ) -> Result<bool, DocumentError> {
        if !world_xy.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteCoefs);
        }
        let [wx, wy] = world_xy;
        self.edit_coefs(
            id,
            |[a, b, c, d, e, f]| match vertex {
                AffineVertex::Origin => {
                    if wx == e && wy == f {
                        [a, b, c, d, e, f]
                    } else {
                        let dx = wx - e;
                        let dy = wy - f;
                        [a - dx, b - dy, c - dx, d - dy, wx, wy]
                    }
                }
                AffineVertex::XAxis => {
                    if wx == e + a && wy == f + b {
                        [a, b, c, d, e, f]
                    } else {
                        [wx - e, wy - f, c, d, e, f]
                    }
                }
                AffineVertex::YAxis => {
                    if wx == e + c && wy == f + d {
                        [a, b, c, d, e, f]
                    } else {
                        [a, b, wx - e, wy - f, e, f]
                    }
                }
            },
            DocumentError::NonFiniteCoefs,
        )
    }

    /// Set the probability weight (`weight >= 0.0`) of an editable ordinary transform.
    /// Fails closed on `<finalxform>` (which does not carry a `weight` attribute).
    pub fn set_weight(&mut self, id: TransformId, weight: f64) -> Result<bool, DocumentError> {
        if id.is_final {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "weight",
                reason: "finalxform does not have a weight attribute".to_owned(),
            });
        }
        if !weight.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "weight".to_owned(),
            });
        }
        if weight < 0.0 {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "weight",
                reason: "must be >= 0".to_owned(),
            });
        }
        self.set_scalar_xform_attr(id, "weight", weight)
    }

    /// Set the palette color index (`0.0 <= color <= 1.0`) of an editable transform.
    pub fn set_color(&mut self, id: TransformId, color: f64) -> Result<bool, DocumentError> {
        if !color.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "color".to_owned(),
            });
        }
        if !(0.0..=1.0).contains(&color) {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "color",
                reason: "must be within 0..=1".to_owned(),
            });
        }
        self.set_scalar_xform_attr(id, "color", color)
    }

    /// Set the color speed (`-1.0 <= symmetry <= 1.0`) of an editable transform.
    pub fn set_symmetry(&mut self, id: TransformId, symmetry: f64) -> Result<bool, DocumentError> {
        if !symmetry.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "symmetry".to_owned(),
            });
        }
        if !(-1.0..=1.0).contains(&symmetry) {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "symmetry",
                reason: "must be within -1..=1".to_owned(),
            });
        }
        self.set_scalar_xform_attr(id, "symmetry", symmetry)
    }

    /// Set the draw opacity (`0.0 <= opacity <= 1.0`) of an editable transform.
    pub fn set_opacity(&mut self, id: TransformId, opacity: f64) -> Result<bool, DocumentError> {
        if !opacity.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "opacity".to_owned(),
            });
        }
        if !(0.0..=1.0).contains(&opacity) {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "opacity",
                reason: "must be within 0..=1".to_owned(),
            });
        }
        self.set_scalar_xform_attr(id, "opacity", opacity)
    }

    /// Undo the most recent edit, restoring both the exact XML bytes and the
    /// active flame index recorded before that edit (independent of any pack
    /// browsing done afterwards).
    ///
    /// Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        match pack::parse_full_document(&step.before_xml, step.before_active) {
            Ok(parsed) => {
                self.last_history_pack_structural = step.pack_structural;
                self.redo.push(step);
                self.install_parsed(parsed);
                self.revision += 1;
                true
            }
            Err(_) => {
                self.undo.push(step);
                false
            }
        }
    }

    /// Redo the most recently undone edit, restoring both the exact XML bytes and
    /// the active flame index recorded after that edit (independent of any pack
    /// browsing done while undone).
    ///
    /// Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        match pack::parse_full_document(&step.after_xml, step.after_active) {
            Ok(parsed) => {
                self.last_history_pack_structural = step.pack_structural;
                self.undo.push(step);
                self.install_parsed(parsed);
                self.revision += 1;
                true
            }
            Err(_) => {
                self.redo.push(step);
                false
            }
        }
    }

    fn edit_translation(
        &mut self,
        id: TransformId,
        change: impl FnOnce([f64; 6]) -> (f64, f64),
    ) -> Result<bool, DocumentError> {
        self.edit_coefs(
            id,
            |coefs| {
                let (x, y) = change(coefs);
                [coefs[0], coefs[1], coefs[2], coefs[3], x, y]
            },
            DocumentError::NonFiniteTranslation,
        )
    }

    fn edit_coefs(
        &mut self,
        id: TransformId,
        change: impl FnOnce([f64; 6]) -> [f64; 6],
        non_finite_error: DocumentError,
    ) -> Result<bool, DocumentError> {
        if self.transform(id).is_none() {
            return Err(DocumentError::UnknownTransform(id));
        }

        let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
        let document = Document::parse(&parsed_xml)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = document
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_transform(root, self.layout, id)?;
        let (value_range, raw_value, decoded_value) = coefs_span_decoded(&self.source, node, id)?;
        let coefs = parse_coefs(decoded_value).map_err(|reason| DocumentError::MalformedCoefs {
            transform: id,
            reason,
        })?;
        let next = change(coefs);
        if !next.iter().all(|v| v.is_finite()) {
            return Err(non_finite_error);
        }

        if coefs == next {
            return Ok(false);
        }

        let tokens = advanced_edit::decoded_token_spans(raw_value);
        if tokens.len() != 6 {
            return Err(DocumentError::MalformedCoefs {
                transform: id,
                reason: format!("expected six numbers, found {}", tokens.len()),
            });
        }

        // Replace only the tokens whose numeric value changes, from highest index
        // down to lowest so lower token byte spans remain valid and every
        // unchanged token (including entity spellings) and whitespace separator
        // stays byte-for-byte untouched.
        let mut candidate = self.source.clone();
        for idx in (0..6).rev() {
            if coefs[idx] != next[idx] {
                let start = value_range.start + tokens[idx].0.start;
                let end = value_range.start + tokens[idx].0.end;
                candidate.replace_range(start..end, &next[idx].to_string());
            }
        }

        // Validate the spliced document and the requested result before making
        // the edit visible or pushing an undo snapshot.
        let analysis = analyze(&candidate)?;
        let updated = analysis
            .find_transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?;
        let updated_coefs = updated.coefs.ok_or_else(|| DocumentError::MalformedCoefs {
            transform: id,
            reason: "edited coefs became unreadable".to_owned(),
        })?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
            || updated_coefs != next
        {
            return Err(DocumentError::EditNotApplied);
        }

        self.commit_active_edit(candidate, analysis)
    }

    pub(crate) fn push_history_step(&mut self, step: HistoryStep) {
        for evicted in self.redo.drain(..) {
            self.history_bytes = self.history_bytes.saturating_sub(evicted.byte_len());
        }
        self.history_bytes = self.history_bytes.saturating_add(step.byte_len());
        self.undo.push(step);
        while self.undo.len() > 1 && self.history_bytes > MAX_HISTORY_BYTES {
            let oldest = self.undo.remove(0);
            self.history_bytes = self.history_bytes.saturating_sub(oldest.byte_len());
        }
        self.last_history_pack_structural = false;
    }

    pub(crate) fn commit_active_edit(
        &mut self,
        candidate: String,
        analysis: Analysis,
    ) -> Result<bool, DocumentError> {
        if let Some(pack) = &self.pack {
            let stripped = pack::strip_synthetic_xmlns(
                &candidate,
                pack.synthetic_xmlns_offset,
                &pack.inherited_xmlns,
            )?;
            let range = pack.active_range.clone();
            let new_len = pack
                .full_xml
                .len()
                .saturating_sub(range.len())
                .saturating_add(stripped.len());
            if new_len > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::DocumentTooLarge {
                    max: MAX_DOCUMENT_BYTES,
                });
            }
            let mut new_full = String::with_capacity(new_len);
            new_full.push_str(&pack.full_xml[..range.start]);
            new_full.push_str(&stripped);
            new_full.push_str(&pack.full_xml[range.end..]);
            let parsed = pack::parse_full_document(&new_full, pack.active_index)?;
            if parsed.pack.as_ref().map(|p| p.flames.len()) != Some(pack.flames.len()) {
                return Err(DocumentError::EditNotApplied);
            }
            let step = HistoryStep {
                before_xml: pack.full_xml.clone(),
                before_active: pack.active_index,
                after_xml: new_full,
                after_active: pack.active_index,
                pack_structural: false,
            };
            self.push_history_step(step);
            self.install_parsed(parsed);
            self.revision += 1;
            Ok(true)
        } else {
            if candidate.len() > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::DocumentTooLarge {
                    max: MAX_DOCUMENT_BYTES,
                });
            }
            let after_xml = candidate.clone();
            let before_xml = std::mem::replace(&mut self.source, candidate);
            let step = HistoryStep {
                before_xml,
                before_active: 0,
                after_xml,
                after_active: 0,
                pack_structural: false,
            };
            self.push_history_step(step);
            self.standalone_info.layout = analysis.layout;
            self.standalone_info.solid = analysis.solid;
            self.install(analysis);
            self.revision += 1;
            Ok(true)
        }
    }

    pub(crate) fn install_parsed(&mut self, parsed: pack::ParsedDocument) {
        self.source = parsed.active_source;
        self.pack = parsed.pack;
        self.standalone_info = parsed.standalone_info;
        self.install(parsed.analysis);
    }

    fn install(&mut self, analysis: Analysis) {
        self.layout = analysis.layout;
        self.solid = analysis.solid;
        self.layer_count = analysis.layer_count;
        self.layers = analysis.layers;
        self.transforms = analysis.transforms;
        self.final_transforms = analysis.final_transforms;
        self.diagnostics = analysis.diagnostics;
    }
}

struct Analysis {
    layout: Layout,
    solid: bool,
    layer_count: usize,
    layers: Vec<LayerInfo>,
    transforms: Vec<Transform>,
    final_transforms: Vec<Transform>,
    diagnostics: Vec<Diagnostic>,
}

impl Analysis {
    fn find_transform(&self, id: TransformId) -> Option<&Transform> {
        if id.is_final {
            self.final_transforms.iter().find(|t| t.id == id)
        } else {
            self.transforms.iter().find(|t| t.id == id)
        }
    }
}

/// Replace `#` with `-` in validated JWildfire `#N#` indexed variation attribute
/// names inside `<xform>` and `<finalxform>` opening tags so `roxmltree` can
/// parse them while preserving exact 1-to-1 byte offsets into the original XML.
fn sanitize_indexed_xform_attrs(xml: &str) -> std::borrow::Cow<'_, str> {
    if !xml.contains('#') {
        return std::borrow::Cow::Borrowed(xml);
    }
    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut out = bytes.to_vec();
    let mut modified = false;
    let mut i = 0;
    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            i = xml[i + 4..].find("-->").map_or(len, |p| i + 4 + p + 3);
            continue;
        }
        if xml[i..].starts_with("<![CDATA[") {
            i = xml[i + 9..].find("]]>").map_or(len, |p| i + 9 + p + 3);
            continue;
        }
        if xml[i..].starts_with("<?") {
            i = xml[i + 2..].find("?>").map_or(len, |p| i + 2 + p + 2);
            continue;
        }
        if i + 1 < len && (bytes[i + 1] == b'/' || bytes[i + 1] == b'!') {
            while i < len && bytes[i] != b'>' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            continue;
        }
        i += 1;
        let name_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        let is_xform = matches!(&xml[name_start..i], "xform" | "finalxform");
        while i < len {
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= len {
                break;
            }
            if bytes[i] == b'>' {
                i += 1;
                break;
            }
            if bytes[i] == b'/' {
                i += 1;
                if i < len && bytes[i] == b'>' {
                    i += 1;
                    break;
                }
                continue;
            }
            let attr_start = i;
            while i < len
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'='
                && bytes[i] != b'>'
                && bytes[i] != b'/'
            {
                i += 1;
            }
            if is_xform {
                let attr_name = &xml[attr_start..i];
                if let Some(first_hash) = attr_name.find('#') {
                    let base = &attr_name[..first_hash];
                    let after = &attr_name[first_hash + 1..];
                    if let Some(second_rel) = after.find('#') {
                        let digits = &after[..second_rel];
                        let tail = &after[second_rel + 1..];
                        let valid_ident = |s: &str| {
                            !s.is_empty()
                                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        };
                        let valid_digits = !digits.is_empty()
                            && digits.len() <= 4
                            && digits.bytes().all(|b| b.is_ascii_digit());
                        let valid_tail =
                            tail.is_empty() || (tail.starts_with('_') && valid_ident(&tail[1..]));
                        if valid_ident(base) && valid_digits && valid_tail {
                            // Avoid colliding with an already-existing literal `base-digits-tail`
                            // attribute on the same opening tag by choosing `.` (valid XML 1.0 NameChar).
                            let dash_name = format!("{base}-{digits}-{tail}");
                            let tag_tail = &xml[name_start..];
                            let tag_end_rel = tag_tail.find('>').unwrap_or(tag_tail.len());
                            let tag_slice = &tag_tail[..tag_end_rel];
                            let sep = if tag_slice.contains(&dash_name) {
                                b'.'
                            } else {
                                b'-'
                            };
                            out[attr_start + first_hash] = sep;
                            out[attr_start + first_hash + 1 + second_rel] = sep;
                            modified = true;
                        }
                    }
                }
            }
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && bytes[i] == b'=' {
                i += 1;
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    while i < len && bytes[i] != quote {
                        i += 1;
                    }
                    if i < len {
                        i += 1;
                    }
                }
            }
        }
    }
    if modified {
        std::borrow::Cow::Owned(
            String::from_utf8(out).expect("ASCII byte replacement preserves UTF-8"),
        )
    } else {
        std::borrow::Cow::Borrowed(xml)
    }
}

fn analyze(xml: &str) -> Result<Analysis, DocumentError> {
    let parsed_xml = sanitize_indexed_xform_attrs(xml);
    let document = Document::parse(&parsed_xml)
        .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = document
        .root()
        .first_element_child()
        .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
    if root.tag_name().namespace().is_some() {
        return Err(DocumentError::UnsupportedRoot(display_tag(root)));
    }

    let (layout, layer_count, layers, transforms, final_transforms, diagnostics) = match root
        .tag_name()
        .name()
    {
        "flame" => {
            let mut transforms = Vec::new();
            let mut final_transforms = Vec::new();
            let mut diagnostics = Vec::new();
            let mut index = 0;
            let mut final_index = 0;
            for child in element_children(root) {
                match plain_name(child) {
                    Some("xform") => {
                        let id = TransformId::ordinary(index);
                        transforms.push(read_transform(xml, child, id, &mut diagnostics));
                        report_element_children(
                            &format!("flame/xform[{index}]"),
                            child,
                            &mut diagnostics,
                        );
                        index += 1;
                    }
                    Some("finalxform") => {
                        let id = TransformId::ordinary_final_at(final_index);
                        final_transforms.push(read_transform(xml, child, id, &mut diagnostics));
                        let path = if final_index == 0 {
                            "flame/finalxform".to_owned()
                        } else {
                            format!("flame/finalxform[{final_index}]")
                        };
                        report_element_children(&path, child, &mut diagnostics);
                        final_index += 1;
                    }
                    Some("bgxform") => {
                        report_element_children("flame/bgxform", child, &mut diagnostics);
                    }
                    Some("palette") => {}
                    _ => diagnostics.push(Diagnostic::UnsupportedElement {
                        path: "flame".to_owned(),
                        name: display_tag(child),
                    }),
                }
            }
            (
                Layout::Ordinary,
                1,
                Vec::new(),
                transforms,
                final_transforms,
                diagnostics,
            )
        }
        "jwf-flame" => {
            let mut transforms = Vec::new();
            let mut final_transforms = Vec::new();
            let mut layer_infos = Vec::new();
            let mut diagnostics = Vec::new();
            let mut layers = 0;
            for child in element_children(root) {
                if plain_name(child) != Some("layer") {
                    diagnostics.push(Diagnostic::UnsupportedElement {
                        path: "jwf-flame".to_owned(),
                        name: display_tag(child),
                    });
                    continue;
                }
                let layer_index = layers;
                layers += 1;
                let layer_path = format!("jwf-flame/layer[{layer_index}]");
                let mut index = 0;
                let mut final_index = 0;
                for item in element_children(child) {
                    match plain_name(item) {
                        Some("xform") => {
                            let id = TransformId::layered(layer_index, index);
                            transforms.push(read_transform(xml, item, id, &mut diagnostics));
                            report_element_children(
                                &format!("{layer_path}/xform[{index}]"),
                                item,
                                &mut diagnostics,
                            );
                            index += 1;
                        }
                        Some("finalxform") => {
                            let id = TransformId::layered_final_at(layer_index, final_index);
                            final_transforms.push(read_transform(xml, item, id, &mut diagnostics));
                            let path = if final_index == 0 {
                                format!("{layer_path}/finalxform")
                            } else {
                                format!("{layer_path}/finalxform[{final_index}]")
                            };
                            report_element_children(&path, item, &mut diagnostics);
                            final_index += 1;
                        }
                        Some("bgxform") => {
                            report_element_children(
                                &format!("{layer_path}/bgxform"),
                                item,
                                &mut diagnostics,
                            );
                        }
                        Some("palette") => {}
                        _ => diagnostics.push(Diagnostic::UnsupportedElement {
                            path: layer_path.clone(),
                            name: display_tag(item),
                        }),
                    }
                }
                let layer_weight = child
                    .attribute("weight")
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0);
                let layer_density = child
                    .attribute("density")
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0);
                let layer_visible = child.attribute("visible") != Some("0");
                layer_infos.push(LayerInfo {
                    index: layer_index,
                    weight: layer_weight,
                    density: layer_density,
                    visible: layer_visible,
                    xform_count: index,
                    has_final_xform: final_index > 0,
                });
            }
            (
                Layout::Layered,
                layers,
                layer_infos,
                transforms,
                final_transforms,
                diagnostics,
            )
        }
        _ => return Err(DocumentError::UnsupportedRoot(display_tag(root))),
    };

    Ok(Analysis {
        layout,
        solid: root.attribute("sld_render_enabled") == Some("1"),
        layer_count,
        layers,
        transforms,
        final_transforms,
        diagnostics,
    })
}

fn read_transform(
    source: &str,
    node: Node<'_, '_>,
    id: TransformId,
    diagnostics: &mut Vec<Diagnostic>,
) -> Transform {
    let coefs = match coefs_span_decoded(source, node, id) {
        Ok((_, _, decoded)) => match parse_coefs(decoded) {
            Ok(coefs) => Some(coefs),
            Err(reason) => {
                diagnostics.push(Diagnostic::MalformedCoefs {
                    transform: id,
                    reason,
                });
                None
            }
        },
        Err(DocumentError::MissingCoefs(_)) => {
            diagnostics.push(Diagnostic::MissingCoefs { transform: id });
            None
        }
        Err(error) => {
            diagnostics.push(Diagnostic::MalformedCoefs {
                transform: id,
                reason: error.to_string(),
            });
            None
        }
    };
    let post_coefs = node.attribute("post").and_then(|val| parse_coefs(val).ok());
    let yz_coefs = node
        .attribute("yzCoefs")
        .and_then(|val| parse_coefs(val).ok());
    let zx_coefs = node
        .attribute("zxCoefs")
        .and_then(|val| parse_coefs(val).ok());
    let mut attributes = Vec::new();
    let mut weight = None;
    let mut color = None;
    let mut symmetry = None;
    let mut opacity = None;
    for attr in node.attributes() {
        let Some((name, _, raw_value, _)) = xform_edit::raw_attr_parts(source, &attr) else {
            continue;
        };
        // Parse roxmltree's entity-decoded semantic value (so e.g. `weight="&#49;"` reads as 1.0).
        let numeric = attr
            .value()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
        match name {
            "weight" => weight = numeric,
            "color" => color = numeric,
            "symmetry" => symmetry = numeric,
            "opacity" => opacity = numeric,
            _ => {}
        }
        attributes.push(TransformAttr {
            name: name.to_owned(),
            value: raw_value.to_owned(),
            numeric,
        });
    }
    Transform {
        id,
        coefs,
        post_coefs,
        yz_coefs,
        zx_coefs,
        weight,
        color,
        symmetry,
        opacity,
        attributes,
    }
}

/// Return the validated byte span, raw source slice, and XML-decoded value
/// of a transform's `coefs` attribute.
fn coefs_span_decoded<'a>(
    source: &'a str,
    node: Node<'a, 'a>,
    id: TransformId,
) -> Result<(Range<usize>, &'a str, &'a str), DocumentError> {
    let attribute = node
        .attribute_node("coefs")
        .ok_or(DocumentError::MissingCoefs(id))?;
    let range = attribute.range_value();
    let opening_quote = range
        .start
        .checked_sub(1)
        .and_then(|index| source.as_bytes().get(index));
    let closing_quote = source.as_bytes().get(range.end);
    let invalid = range.start > range.end
        || range.end > source.len()
        || !source.is_char_boundary(range.start)
        || !source.is_char_boundary(range.end)
        || !matches!(opening_quote, Some(b'"' | b'\''))
        || closing_quote != opening_quote;
    if invalid {
        return Err(DocumentError::InvalidAttributeSpan {
            transform: id,
            attribute: "coefs",
        });
    }
    Ok((range.clone(), &source[range], attribute.value()))
}

fn coefs_span<'a>(
    source: &'a str,
    node: Node<'a, 'a>,
    id: TransformId,
) -> Result<(Range<usize>, &'a str), DocumentError> {
    let (range, raw, _) = coefs_span_decoded(source, node, id)?;
    Ok((range, raw))
}

fn locate_transform<'a, 'input>(
    root: Node<'a, 'input>,
    layout: Layout,
    id: TransformId,
) -> Result<Node<'a, 'input>, DocumentError> {
    let tag = if id.is_final { "finalxform" } else { "xform" };
    let node = match (layout, id.layer) {
        (Layout::Ordinary, None) => element_children(root)
            .filter(|child| plain_name(*child) == Some(tag))
            .nth(id.index),
        (Layout::Layered, Some(layer)) => element_children(root)
            .filter(|child| plain_name(*child) == Some("layer"))
            .nth(layer)
            .and_then(|layer| {
                element_children(layer)
                    .filter(|child| plain_name(*child) == Some(tag))
                    .nth(id.index)
            }),
        _ => None,
    };
    node.ok_or(DocumentError::UnknownTransform(id))
}

fn element_children<'a, 'input>(
    node: Node<'a, 'input>,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children().filter(|child| child.is_element())
}

fn plain_name<'a, 'input>(node: Node<'a, 'input>) -> Option<&'a str> {
    node.tag_name()
        .namespace()
        .is_none()
        .then(|| node.tag_name().name())
}

fn display_tag(node: Node<'_, '_>) -> String {
    match node.tag_name().namespace() {
        Some(namespace) => format!("{{{namespace}}}{}", node.tag_name().name()),
        None => node.tag_name().name().to_owned(),
    }
}

fn report_element_children(path: &str, node: Node<'_, '_>, diagnostics: &mut Vec<Diagnostic>) {
    for child in element_children(node) {
        diagnostics.push(Diagnostic::UnsupportedElement {
            path: path.to_owned(),
            name: display_tag(child),
        });
    }
}

fn parse_coefs(value: &str) -> Result<[f64; 6], String> {
    let mut coefs = [0.0; 6];
    let mut count = 0;
    for token in value.split_whitespace() {
        if count == coefs.len() {
            return Err("expected exactly six numbers".to_owned());
        }
        let number = token
            .parse::<f64>()
            .map_err(|_| format!("invalid number {token:?}"))?;
        if !number.is_finite() {
            return Err(format!("non-finite number {token:?}"));
        }
        coefs[count] = number;
        count += 1;
    }
    if count != coefs.len() {
        return Err(format!("expected six numbers, found {count}"));
    }
    Ok(coefs)
}

/// Return byte ranges of the six whitespace-separated tokens in a coefs value.
/// The value is known to contain six valid numbers by this point.
fn coef_token_ranges(value: &str) -> Result<[Range<usize>; 6], String> {
    let bytes = value.as_bytes();
    let mut ranges: [Range<usize>; 6] = std::array::from_fn(|_| 0..0);
    let mut count = 0;
    let mut cursor = 0;
    while cursor < bytes.len() {
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        let start = cursor;
        while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if start < cursor {
            if count == ranges.len() {
                return Err("expected exactly six numbers".to_owned());
            }
            ranges[count] = start..cursor;
            count += 1;
        }
    }
    if count != ranges.len() {
        return Err(format!("expected six numbers, found {count}"));
    }
    Ok(ranges)
}

#[cfg(test)]
mod tests {
    use super::{coef_token_ranges, parse_coefs};

    #[test]
    fn coef_tokens_keep_original_whitespace_offsets() {
        let value = "1  0\t0 1 -0.5   2";
        let coefs = parse_coefs(value).expect("six numbers");
        assert_eq!(coefs, [1.0, 0.0, 0.0, 1.0, -0.5, 2.0]);
        let ranges = coef_token_ranges(value).expect("six tokens");
        let tokens = ranges
            .iter()
            .map(|range| &value[range.clone()])
            .collect::<Vec<_>>();
        assert_eq!(tokens, ["1", "0", "0", "1", "-0.5", "2"]);
        assert_eq!(&value[ranges[4].end..ranges[5].start], "   ");
    }

    #[test]
    fn coef_parsing_requires_six_finite_numbers() {
        assert!(parse_coefs("1 2 3").is_err());
        assert!(parse_coefs("1 2 3 4 5 6 7").is_err());
        assert!(parse_coefs("1 2 3 4 5 NaN").is_err());
        assert!(parse_coefs("1 2 3 4 5 inf").is_err());
    }

    #[test]
    fn indexed_xform_attributes_open_edit_and_undo_byte_preserving() {
        let xml = r#"<flame name="idx" size="100 100"><xform weight="1" color="0" coefs="1 0 0 1 0.5 -0.25" nBlur="0.5" nBlur#1#="0.3" nBlur#1#_numEdges="5" /></flame>"#;
        let mut doc = super::FlameDocument::open(xml).expect("open indexed flame");
        assert_eq!(doc.transforms().len(), 1);
        let id = doc.transforms()[0].id;
        assert!(doc.translate(id, 0.25, 0.5).expect("translate indexed"));
        assert!(doc
            .source
            .contains(r#"nBlur#1#="0.3" nBlur#1#_numEdges="5""#));
        assert!(doc.source.contains(r#"coefs="1 0 0 1 0.75 0.25""#));
        assert!(doc.undo());
        assert_eq!(doc.source, xml);
    }

    #[test]
    fn sanitize_indexed_xform_attrs_handles_eof_and_malformed_boundaries() {
        use super::{sanitize_indexed_xform_attrs, FlameDocument};
        use std::borrow::Cow;

        // Truncated/EOF inputs must terminate cleanly without panicking or allocating.
        for truncated in [
            "<!-- unclosed a#1#",
            "<![CDATA[ unclosed a#1#",
            "<?pi unclosed a#1#",
            "<!DOCTYPE unclosed a#1#",
            "<xform a#1#=\"1\"><",
            "<xform",
            "<xform ",
            "<xform a",
            "<xform a ",
            "<xform a=",
            "<xform a=\"unclosed",
            "<xform a='unclosed",
            "<xform /",
        ] {
            let out = sanitize_indexed_xform_attrs(truncated);
            assert!(
                truncated.contains("a#1#") || matches!(out, Cow::Borrowed(_)),
                "unexpected rewrite for {truncated:?}: {out:?}"
            );
            assert_eq!(out.len(), truncated.len(), "{truncated:?}");
        }

        // Invalid indexed attribute names inside <xform> must not be rewritten and must fail open.
        for bad_attr in [
            "#1#=\"1\"",
            "a##=\"1\"",
            "a#12345#=\"1\"",
            "a#1x#=\"1\"",
            "a#1#z=\"1\"",
            "a#1#_=\"1\"",
            "a#1=\"1\"",
            "a-b#1#=\"1\"",
        ] {
            let xml = format!("<flame><xform coefs=\"1 0 0 1 0 0\" {bad_attr}/></flame>");
            let sanitized = sanitize_indexed_xform_attrs(&xml);
            assert!(
                matches!(sanitized, Cow::Borrowed(_)),
                "invalid attr rewritten: {bad_attr} -> {sanitized:?}"
            );
            assert!(
                FlameDocument::open(&xml).is_err(),
                "invalid attr should be rejected by XML parser: {bad_attr}"
            );
        }

        // Declaration and closing tags skip to `>` rather than entering quote parsing.
        let after_decl = "  <!x a='><xform a#1#=\"1\"/>";
        assert_eq!(
            sanitize_indexed_xform_attrs(after_decl).as_ref(),
            "  <!x a='><xform a-1-=\"1\"/>"
        );
        let after_close = "  </x a='><xform a#1#=\"1\"/>";
        assert_eq!(
            sanitize_indexed_xform_attrs(after_close).as_ref(),
            "  </x a='><xform a-1-=\"1\"/>"
        );
        // Embedded `<xform ...>` inside a declaration tag is not rewritten.
        let decl_inner = "  <! <xform a#1#=\"1\" >";
        assert!(matches!(
            sanitize_indexed_xform_attrs(decl_inner),
            Cow::Borrowed(_)
        ));
        // Comments, CDATA, and PIs with zero-length bodies do not re-enter or loop.
        assert_eq!(
            sanitize_indexed_xform_attrs("  <!----><xform a#1#=\"1\"/>").as_ref(),
            "  <!----><xform a-1-=\"1\"/>"
        );
        assert_eq!(
            sanitize_indexed_xform_attrs("  <![CDATA[]]><xform a#1#=\"1\"/>").as_ref(),
            "  <![CDATA[]]><xform a-1-=\"1\"/>"
        );
        assert_eq!(
            sanitize_indexed_xform_attrs("  <??><xform a#1#=\"1\"/>").as_ref(),
            "  <??><xform a-1-=\"1\"/>"
        );

        // Lone `/` inside an opening tag does not terminate the tag before subsequent attrs,
        // and whitespace around `=` plus single/double quotes preserve inner `#` values.
        let lone_slash = "<xform / a#1# = 'v k#2#=1' b#3#=\"w m#4#=2\" flag />";
        assert_eq!(
            sanitize_indexed_xform_attrs(lone_slash).as_ref(),
            "<xform / a-1- = 'v k#2#=1' b-3-=\"w m#4#=2\" flag />"
        );

        // Valid mixed document with non-tag whitespace, PI, comment, CDATA, non-xform
        // tag, closing tag, <xform>, and <finalxform> preserves offsets through open/edit/undo.
        let mixed = concat!(
            "<?target padding=payload?>\n",
            "<!-- comment padding with a#1#='1' -->\n",
            "<flame name=\"f#9#\">\n",
            "  <xform coefs=\"1 0 0 1 1 2\" name=\"v a#8#='1'\" my_var#1#=\"0.5\" my_var#1234#_p_2=\"3\" />\n",
            "  <finalxform coefs=\"1 0 0 1 0 0\" nBlur#2#_edge=\"4\"></finalxform>\n",
            "  <![CDATA[cdata padding a#7#='1']]>\n",
            "</flame>\n",
        );
        let expected = concat!(
            "<?target padding=payload?>\n",
            "<!-- comment padding with a#1#='1' -->\n",
            "<flame name=\"f#9#\">\n",
            "  <xform coefs=\"1 0 0 1 1 2\" name=\"v a#8#='1'\" my_var-1-=\"0.5\" my_var-1234-_p_2=\"3\" />\n",
            "  <finalxform coefs=\"1 0 0 1 0 0\" nBlur-2-_edge=\"4\"></finalxform>\n",
            "  <![CDATA[cdata padding a#7#='1']]>\n",
            "</flame>\n",
        );
        let sanitized = sanitize_indexed_xform_attrs(mixed);
        assert!(matches!(sanitized, Cow::Owned(_)));
        assert_eq!(sanitized.as_ref(), expected);

        let mut doc = FlameDocument::open(mixed).expect("open mixed indexed flame");
        let id = doc.transforms()[0].id;
        assert!(doc.translate(id, 3.0, -1.0).expect("translate mixed"));
        assert!(doc.xml().contains("coefs=\"1 0 0 1 4 1\""));
        assert!(doc
            .xml()
            .contains("my_var#1#=\"0.5\" my_var#1234#_p_2=\"3\""));
        assert!(doc.undo());
        assert_eq!(doc.xml(), mixed);
    }

    mod sanitize_proptest {
        use super::super::sanitize_indexed_xform_attrs;
        use proptest::prelude::*;
        use std::borrow::Cow;

        fn config() -> ProptestConfig {
            ProptestConfig {
                cases: 64,
                failure_persistence: None,
                ..ProptestConfig::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn sanitizer_rewrites_only_valid_xform_indexed_attr_names(
                tag in prop_oneof![Just("xform"), Just("finalxform")],
                other in prop_oneof![Just("flame"), Just("bgxform"), Just("layer"), Just("custom")],
                base in "[a-zA-Z_][a-zA-Z0-9_]{0,6}",
                idx in 0u16..=9999u16,
                tail in prop_oneof![Just(String::new()), "[a-zA-Z0-9_]{1,6}".prop_map(|s| format!("_{s}"))],
                pad in "[a-z ]{4,12}",
                quote in prop_oneof![Just('"'), Just('\'')],
                eq_ws in prop_oneof![Just(""), Just(" "), Just("\t")],
                val in -99i32..=99i32,
            ) {
                // Documents with no `#` or with `#` only outside xform attr names stay Borrowed.
                let plain = format!("<{other}>\n  <{tag} {base}={quote}{val}{quote}/>\n</{other}>");
                prop_assert!(matches!(sanitize_indexed_xform_attrs(&plain), Cow::Borrowed(_)));

                let outside = format!(
                    "<?pi {pad} {base}#{idx}#?>\n\
                     <!-- {pad} {base}#{idx}# -->\n\
                     <!DECL {pad}>\n\
                     <{other} {base}#{idx}#={quote}{val}{quote}>\n  \
                     <{tag} note={quote}{base}#{idx}#={val}{quote}/>\n  \
                     <![CDATA[{pad} {base}#{idx}#]]>\n\
                     </{other}>"
                );
                let outside_out = sanitize_indexed_xform_attrs(&outside);
                prop_assert!(matches!(outside_out, Cow::Borrowed(_)));
                prop_assert_eq!(outside_out.as_ref(), outside.as_str());

                // Only the valid `#N#` attribute name on <xform>/<finalxform> changes byte-for-byte.
                let prefix = format!(
                    "<?pi {pad}?>\n<!-- {pad} {base}#{idx}# -->\n<{other} name={quote}{base}#{idx}#{quote}>\n  <{tag} note={quote}k {base}#{idx}#=1{quote} "
                );
                let suffix = format!("{eq_ws}={eq_ws}{quote}{val}{quote} >\n  <![CDATA[{pad} {base}#{idx}#]]>\n  </{tag}>\n</{other}>");
                let input = format!("{prefix}{base}#{idx}#{tail}{suffix}");
                let expected = format!("{prefix}{base}-{idx}-{tail}{suffix}");
                let out = sanitize_indexed_xform_attrs(&input);
                prop_assert!(matches!(out, Cow::Owned(_)));
                prop_assert_eq!(out.as_ref(), expected.as_str());
                prop_assert_eq!(out.len(), input.len());
            }
        }
    }

    mod core_doc_proptest {
        use super::super::{AffineVertex, Diagnostic, FlameDocument, TransformId};
        use proptest::prelude::*;

        fn config() -> ProptestConfig {
            ProptestConfig {
                cases: 64,
                failure_persistence: None,
                ..ProptestConfig::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn post_triangle_and_centroid_match_affine_definition(
                a in -20i32..=20i32,
                b in -20i32..=20i32,
                c in -20i32..=20i32,
                d in -20i32..=20i32,
                e in -20i32..=20i32,
                f in -20i32..=20i32,
            ) {
                let [a, b, c, d, e, f] = [a, b, c, d, e, f].map(|n| f64::from(n) / 4.0);
                let xml = format!(
                    "<flame><xform coefs=\"{a} {b} {c} {d} {e} {f}\" post=\"{a} {b} {c} {d} {e} {f}\"/></flame>"
                );
                let doc = FlameDocument::open(&xml).unwrap();
                let xf = &doc.transforms()[0];
                let expected = [[e, f], [e + a, f + b], [e + c, f + d]];
                prop_assert_eq!(xf.post_triangle(), Some(expected));
                let cx = (expected[0][0] + expected[1][0] + expected[2][0]) / 3.0;
                let cy = (expected[0][1] + expected[1][1] + expected[2][1]) / 3.0;
                let got_c = xf.triangle_centroid().unwrap();
                prop_assert!((got_c[0] - cx).abs() <= 1e-12);
                prop_assert!((got_c[1] - cy).abs() <= 1e-12);

                let no_post = FlameDocument::open("<flame><xform coefs=\"1 0 0 1 0 0\"/></flame>").unwrap();
                prop_assert_eq!(no_post.transforms()[0].post_triangle(), None);
            }

            #[test]
            fn move_affine_vertex_handles_noop_partial_match_and_preserves_other_vertices(
                a in -8i32..=8i32,
                b in -8i32..=8i32,
                c in -8i32..=8i32,
                d in -8i32..=8i32,
                e in -8i32..=8i32,
                f in -8i32..=8i32,
                dx in -8i32..=8i32,
                dy in -8i32..=8i32,
                vidx in 0usize..3usize,
            ) {
                let [a, b, c, d, e, f] = [a, b, c, d, e, f].map(|n| f64::from(n) / 2.0);
                let dx = f64::from(dx) / 2.0;
                let dy = f64::from(dy) / 2.0;
                let xml = format!("<flame><xform coefs=\"{a} {b} {c} {d} {e} {f}\"/></flame>");
                let id = TransformId::ordinary(0);
                let verts = [[e, f], [e + a, f + b], [e + c, f + d]];
                let vertex = [AffineVertex::Origin, AffineVertex::XAxis, AffineVertex::YAxis][vidx];
                let orig = verts[vidx];

                // Exact vertex position is a strict no-op.
                let mut noop_doc = FlameDocument::open(&xml).unwrap();
                prop_assert!(!noop_doc.move_affine_vertex(id, vertex, orig).unwrap());
                prop_assert_eq!(noop_doc.xml(), xml.as_str());

                // Moving only X or only Y must mutate the document and keep the other two vertices fixed.
                let targets = [
                    [orig[0] + dx, orig[1]],
                    [orig[0], orig[1] + dy],
                    [orig[0] + dx, orig[1] + dy],
                ];
                for target in targets {
                    let mut doc = FlameDocument::open(&xml).unwrap();
                    let changed = doc.move_affine_vertex(id, vertex, target).unwrap();
                    prop_assert_eq!(changed, target != orig);
                    let next = doc.transforms()[0].triangle().unwrap();
                    prop_assert_eq!(next[vidx], target);
                    for i in 0..3 {
                        if i != vidx {
                            prop_assert_eq!(next[i], verts[i]);
                        }
                    }
                }
            }
        }

        #[test]
        fn final_transform_set_coefs_affine_guards_weight_and_layered_analysis() {
            // Ordinary final_transform lookup and set_coefs on finalxform missing coefs vs ordinary xform missing coefs.
            let ord_xml = "<flame><xform linear3D=\"1\"/><finalxform linear3D=\"1\"/></flame>";
            let mut ord = FlameDocument::open(ord_xml).unwrap();
            assert!(ord.final_transform(None).is_some());
            assert!(ord.final_transform(Some(0)).is_none());
            assert!(ord
                .set_coefs(TransformId::ordinary(0), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
                .is_err());
            assert!(ord
                .set_coefs(
                    TransformId::ordinary_final(),
                    [1.0, 0.0, 0.0, 1.0, 2.0, 3.0]
                )
                .unwrap());
            assert_eq!(
                ord.final_transform(None).and_then(|t| t.coefs()),
                Some([1.0, 0.0, 0.0, 1.0, 2.0, 3.0])
            );

            // Finite/non-finite pairwise guards on scale_affine and shear_affine (checked before
            // transform lookup, so missing TransformId with a single NaN must still return NonFiniteCoefs),
            // and weight == 0 boundary.
            let mut edit =
                FlameDocument::open("<flame><xform weight=\"1\" coefs=\"1 0 0 1 0 0\"/></flame>")
                    .unwrap();
            let id = TransformId::ordinary(0);
            let missing = TransformId::ordinary(99);
            assert!(matches!(
                edit.scale_affine(missing, f64::NAN, 1.0),
                Err(super::super::DocumentError::NonFiniteCoefs)
            ));
            assert!(matches!(
                edit.scale_affine(missing, 1.0, f64::NAN),
                Err(super::super::DocumentError::NonFiniteCoefs)
            ));
            assert!(matches!(
                edit.shear_affine(missing, f64::NAN, 1.0),
                Err(super::super::DocumentError::NonFiniteCoefs)
            ));
            assert!(matches!(
                edit.shear_affine(missing, 1.0, f64::NAN),
                Err(super::super::DocumentError::NonFiniteCoefs)
            ));
            assert!(edit.set_weight(id, -0.01).is_err());
            assert!(edit.set_weight(id, 0.0).unwrap());
            assert_eq!(edit.transforms()[0].weight(), Some(0.0));

            // Deterministic witnesses for move_affine_vertex no-op guards (`+` vs `-` / `*` mutations):
            // with coefs="1 1 2 1 3 5", O=(3,5), X=(4,6), Y=(5,6), so e-a=2, e*a=3, f-b=4, f*b=5,
            // e-c=1, e*c=6, f-d=4, f*d=5 are all distinct from X and Y.
            let move_xml = "<flame><xform coefs=\"1 1 2 1 3 5\"/></flame>";
            for (vertex, target) in [
                (AffineVertex::XAxis, [2.0, 6.0]),
                (AffineVertex::XAxis, [3.0, 6.0]),
                (AffineVertex::XAxis, [4.0, 4.0]),
                (AffineVertex::XAxis, [4.0, 5.0]),
                (AffineVertex::YAxis, [1.0, 6.0]),
                (AffineVertex::YAxis, [6.0, 6.0]),
                (AffineVertex::YAxis, [5.0, 4.0]),
                (AffineVertex::YAxis, [5.0, 5.0]),
            ] {
                let mut mdoc = FlameDocument::open(move_xml).unwrap();
                assert!(
                    mdoc.move_affine_vertex(id, vertex, target).unwrap(),
                    "moving {vertex:?} to {target:?} must not be treated as a no-op"
                );
                let tri = mdoc.transforms()[0].triangle().unwrap();
                let idx = match vertex {
                    AffineVertex::Origin => 0,
                    AffineVertex::XAxis => 1,
                    AffineVertex::YAxis => 2,
                };
                assert_eq!(tri[idx], target);
            }

            // Layered final_transform lookup, visible="0" vs visible, has_final_xform, and finalxform[N] diagnostic path.
            let layered_xml = "<jwf-flame>\
<layer visible=\"0\"><xform coefs=\"1 0 0 1 0 0\"/></layer>\
<layer visible=\"1\"><xform coefs=\"1 0 0 1 0 0\"/><finalxform coefs=\"1 0 0 1 0 0\"><bogus/></finalxform><finalxform coefs=\"1 0 0 1 1 0\"><bogus/></finalxform></layer>\
</jwf-flame>";
            let layered = FlameDocument::open(layered_xml).unwrap();
            assert!(!layered.layers()[0].visible);
            assert!(!layered.layers()[0].has_final_xform);
            assert!(layered.final_transform(Some(0)).is_none());
            assert!(layered.layers()[1].visible);
            assert!(layered.layers()[1].has_final_xform);
            assert_eq!(
                layered.final_transform(Some(1)).and_then(|t| t.coefs()),
                Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
            );
            let paths: Vec<&str> = layered
                .diagnostics()
                .iter()
                .filter_map(|d| match d {
                    Diagnostic::UnsupportedElement { path, .. } => Some(path.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                paths,
                vec![
                    "jwf-flame/layer[1]/finalxform",
                    "jwf-flame/layer[1]/finalxform[1]"
                ]
            );
        }

        #[test]
        fn pack_flame_xml_tracks_edits_and_inherits_namespaces() {
            let solo = crate::FlameTemplate::SierpinskiClassic.build();
            assert_eq!(
                solo.pack_flame_xml(0).as_deref(),
                Some(solo.active_flame_xml())
            );
            assert!(solo.pack_flame_xml(1).is_none());

            let pal = "FF8040".repeat(256);
            let pack_xml = format!(
                "<flames xmlns:ext=\"https://example.invalid/ext\">\n\
  <flame name=\"One\" size=\"64 64\" scale=\"20\" ext:tag=\"a\"><xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\"/><palette count=\"256\" format=\"RGB\">{pal}</palette></flame>\n\
  <flame name=\"Two\" size=\"64 64\" scale=\"20\" ext:tag=\"b\"><xform weight=\"1\" color=\"0.9\" coefs=\"0.5 0 0 0.5 0.1 0\" linear3D=\"1\"/><palette count=\"256\" format=\"RGB\">{pal}</palette></flame>\n\
</flames>\n"
            );
            let mut doc = FlameDocument::open(&pack_xml).unwrap();
            let xml0 = doc.pack_flame_xml(0).unwrap();
            let xml1 = doc.pack_flame_xml(1).unwrap();
            assert!(xml0.contains("xmlns:ext=\"https://example.invalid/ext\""));
            assert!(xml1.contains("xmlns:ext=\"https://example.invalid/ext\""));
            assert!(xml0.contains("name=\"One\""));
            assert!(xml1.contains("name=\"Two\""));
            assert!(doc.pack_flame_xml(2).is_none());

            // Editing flame #0 shifts flame #1's byte range inside `full_xml`;
            // `pack_flame_xml(1)` must remain exact and parseable without switching active flame.
            let x0 = doc.transforms()[0].id();
            assert!(doc.translate(x0, 0.1234567, -0.7654321).unwrap());
            let xml1_after = doc.pack_flame_xml(1).unwrap();
            assert_eq!(xml1_after, xml1);
            assert!(FlameDocument::open(&xml1_after).is_ok());
            assert_ne!(doc.pack_flame_xml(0).unwrap(), xml0);

            // Quoted attribute text containing ` xmlns:ext='fake'` must NOT suppress
            // inheriting the real outer `xmlns:ext` on either active or inactive entries.
            let quoted_ns_pack = format!(
                "<flames xmlns:ext=\"https://example.invalid/real\">\n\
  <flame name=\"QuotedA\" note=\" xmlns:ext='fake'\" ext:tag=\"a\" size=\"64 64\" scale=\"20\"><xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\"/><palette count=\"256\" format=\"RGB\">{pal}</palette></flame>\n\
  <flame name=\"QuotedB\" note=\" xmlns:ext='fake'\" ext:tag=\"b\" size=\"64 64\" scale=\"20\"><xform weight=\"1\" color=\"0.9\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\"/><palette count=\"256\" format=\"RGB\">{pal}</palette></flame>\n\
</flames>\n"
            );
            let qdoc = FlameDocument::open(&quoted_ns_pack).unwrap();
            let qa = qdoc.pack_flame_xml(0).unwrap();
            let qb = qdoc.pack_flame_xml(1).unwrap();
            assert!(qa.contains("xmlns:ext=\"https://example.invalid/real\""));
            assert!(qb.contains("xmlns:ext=\"https://example.invalid/real\""));
            assert!(FlameDocument::open(&qa).is_ok());
            assert!(FlameDocument::open(&qb).is_ok());
            assert!(qdoc.pack_flame_raw_xml(1).unwrap().contains("QuotedB"));
            assert_eq!(qdoc.pack_namespaces().len(), 1);
        }
    }
}
