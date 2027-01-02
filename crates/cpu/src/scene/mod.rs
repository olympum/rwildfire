// SPDX-License-Identifier: GPL-3.0-or-later
mod canonical;
mod variation_attrs;
mod variation_parse;

use self::canonical::*;
use roxmltree::{Document, Node};

include!("types.rs");

type Element<'a, 'i> = Node<'a, 'i>;

pub use crate::indexed_xml::normalize_indexed_attrs;
pub(crate) use crate::indexed_xml::IDX_MARKER;

trait AttrLookup<'a>: Copy {
    fn attribute(&self, key: &str) -> Option<&'a str>;
}

impl<'a, 'i> AttrLookup<'a> for Element<'a, 'i> {
    fn attribute(&self, key: &str) -> Option<&'a str> {
        Element::attribute(self, key)
    }
}

#[derive(Clone, Copy)]
struct VarScope<'a, 'i> {
    elem: Element<'a, 'i>,
    inst: Option<(&'a str, &'a str)>,
}

impl VarScope<'_, '_> {
    pub(super) fn has_any_variation(&self, base_name: &str) -> bool {
        self.elem
            .attributes()
            .any(|attr| strip_index(attr.name()).0 == base_name)
    }
}

impl<'a, 'i> AttrLookup<'a> for VarScope<'a, 'i> {
    fn attribute(&self, key: &str) -> Option<&'a str> {
        if key.starts_with("wfield_") {
            return self.elem.attribute(key);
        }
        if let Some((inst_prefix, base)) = self.inst {
            if key == base {
                return self.elem.attribute(inst_prefix);
            }
            if let Some(rest) = key.strip_prefix(base) {
                if rest.starts_with('_') {
                    let mut buf = String::with_capacity(inst_prefix.len() + rest.len());
                    buf.push_str(inst_prefix);
                    buf.push_str(rest);
                    return self.elem.attribute(buf.as_str());
                }
            }
            return None;
        }
        self.elem.attribute(key)
    }
}

fn strip_index(raw: &str) -> (std::borrow::Cow<'_, str>, Option<(&str, &str)>) {
    let Some(start) = raw.find(IDX_MARKER) else {
        return (std::borrow::Cow::Borrowed(raw), None);
    };
    let after = &raw[start + IDX_MARKER.len()..];
    let Some(end_rel) = after.find("__") else {
        return (std::borrow::Cow::Borrowed(raw), None);
    };
    let end = start + IDX_MARKER.len() + end_rel + 2;
    let base = &raw[..start];
    let inst_prefix = &raw[..end];
    let rest = &raw[end..];
    if rest.is_empty() {
        (std::borrow::Cow::Borrowed(base), Some((inst_prefix, base)))
    } else {
        (
            std::borrow::Cow::Owned(format!("{base}{rest}")),
            Some((inst_prefix, base)),
        )
    }
}

fn display_attr_name(raw: &str) -> String {
    let Some(start) = raw.find(IDX_MARKER) else {
        return raw.to_owned();
    };
    let after = &raw[start + IDX_MARKER.len()..];
    let Some(end_rel) = after.find("__") else {
        return raw.to_owned();
    };
    let digits = &after[..end_rel];
    let rest = &after[end_rel + 2..];
    format!("{}#{digits}#{rest}", &raw[..start])
}

fn ftoi(v: f64) -> i32 {
    if v > 0.0 {
        (v + 0.5) as i32
    } else if v < 0.0 {
        (0.0 - (v.abs() + 0.5)) as i32
    } else {
        0
    }
}

fn required<'i>(n: impl AttrLookup<'i>, key: &str) -> Result<String, String> {
    n.attribute(key)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {key}"))
}
fn finite(s: &str, key: &str) -> Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid {key}: {s}"))
}
const CAMERA_CURVES: [&str; 2] = ["camYawCurve_", "camBankCurve_"];
const CURVE_FIELDS: [&str; 12] = [
    "enabled",
    "interpolation",
    "point_count",
    "x0",
    "x1",
    "y0",
    "y1",
    "view_xmin",
    "view_xmax",
    "view_ymin",
    "view_ymax",
    "selected_idx",
];

struct CameraEnvelope {
    xs: [f64; 2],
    ys: [f64; 2],
}

impl CameraEnvelope {
    fn read(n: Element<'_, '_>, prefix: &str) -> Result<Option<Self>, String> {
        let attr = |name| n.attribute(format!("{prefix}{name}").as_str());
        if !n.attributes().any(|a| a.name().starts_with(prefix)) {
            return Ok(None);
        }
        if attr("enabled") != Some("true")
            || attr("point_count") != Some("2")
            || !matches!(attr("interpolation"), Some("SPLINE" | "LINEAR"))
        {
            return Err(format!(
                "unsupported {prefix}: expected an enabled two-key envelope"
            ));
        }
        for field in ["view_xmin", "view_xmax", "selected_idx"] {
            if attr(field).is_some_and(|v| v.parse::<i32>().is_err()) {
                return Err(format!("invalid {prefix}{field}"));
            }
        }
        for field in ["view_ymin", "view_ymax"] {
            number(n, &format!("{prefix}{field}"), 0.0)?;
        }
        if !matches!(attr("locked"), None | Some("true" | "false")) {
            return Err(format!("invalid {prefix}locked"));
        }
        let key = |name| {
            attr(name)
                .and_then(|v| v.parse::<i32>().ok())
                .filter(|v| (-10000..=10000).contains(v))
                .map(f64::from)
                .ok_or_else(|| format!("invalid {prefix}{name}"))
        };
        let value = |name| finite(&required(n, &format!("{prefix}{name}"))?, name);
        let xs = [key("x0")?, key("x1")?];
        let ys = [value("y0")?, value("y1")?];
        if !(1.0..=1024.0).contains(&(xs[1] - xs[0])) || ys.iter().any(|v| v.abs() > 10000.0) {
            return Err(format!("unsupported {prefix} key range"));
        }
        Ok(Some(Self { xs, ys }))
    }

    fn at(&self, time: f64) -> f64 {
        let [mut x, end] = self.xs;
        let [mut y, last] = self.ys;
        if time <= x {
            return y;
        }
        if time >= end {
            return last;
        }
        // Two SPLINE keys use LinearInterpolation; bracket on rounded sample X
        // but evaluate with the original accumulated knot coordinates.
        let samples = ((1.6 * (end - x) + 0.5) as usize).max(3);
        let dx = (end - x) / (samples - 1) as f64;
        let dy = (last - y) / (samples - 1) as f64;
        for _ in 1..samples {
            let next_x = x + dx;
            let next_y = y + dy;
            if next_x.round() > time {
                return y + (time - x) / (next_x - x) * (next_y - y);
            }
            x = next_x;
            y = next_y;
        }
        y
    }
}

fn motion_packets(
    n: Element<'_, '_>,
    angles: [f64; 2],
) -> Result<(Vec<MotionPacket>, [f64; 2]), String> {
    let yaw = CameraEnvelope::read(n, CAMERA_CURVES[0])?;
    let bank = CameraEnvelope::read(n, CAMERA_CURVES[1])?;
    let length = n
        .attribute("motion_blur_length")
        .unwrap_or("0")
        .parse::<u32>()
        .map_err(|_| "invalid motion_blur_length")?;
    let step = number(n, "motion_blur_timestep", 0.05)?;
    let decay = number(n, "motion_blur_decay", 0.03)?;
    if length > 32 || !(0.0..=1.0).contains(&step) || !(0.0..=1.0).contains(&decay) {
        return Err("unsupported motion blur settings".into());
    }
    if length == 0 && (yaw.is_some() || bank.is_some()) {
        return Err("camera curves require active motion blur".into());
    }
    let frame = f64::from(
        n.attribute("frame")
            .unwrap_or("1")
            .parse::<i32>()
            .map_err(|_| "invalid frame")?
            .max(0),
    );
    let evaluate = |t| {
        [
            yaw.as_ref().map_or(angles[0], |c| c.at(t)),
            bank.as_ref().map_or(angles[1], |c| c.at(t)),
        ]
    };
    let mut time = frame + f64::from(length) * step / 2.0;
    let packets = (1..=length)
        .map(|p| {
            time -= step;
            MotionPacket {
                yaw_bank: evaluate(time),
                weight_scale: (1.0 - f64::from(p * p) * decay * 0.07 / f64::from(length)).max(0.01),
            }
        })
        .collect();
    Ok((packets, evaluate(frame)))
}

fn number<'i>(n: impl AttrLookup<'i>, key: &str, default: f64) -> Result<f64, String> {
    n.attribute(key).map_or(Ok(default), |s| finite(s, key))
}
fn vector<T: std::str::FromStr, const N: usize>(
    n: Element<'_, '_>,
    key: &str,
) -> Result<[T; N], String> {
    required(n, key)?
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| format!("expected {N} values for {key}"))
}
fn allowed(n: Element<'_, '_>, keys: &[&str]) -> Result<(), String> {
    allowed_with(n, keys, |_, _| Ok(false))
}

const XFORM_HEADER_KEYS: &[&str] = &[
    "name",
    "weight",
    "color",
    "symmetry",
    "color_type",
    "material",
    "material_speed",
    "opacity",
    "mod_gamma",
    "mod_gamma_speed",
    "mod_contrast",
    "mod_contrast_speed",
    "mod_saturation",
    "mod_saturation_speed",
    "mod_hue",
    "mod_hue_speed",
    "coefs",
    "yzCoefs",
    "zxCoefs",
    "post",
    "yzPost",
    "zxPost",
    "chaos",
];

fn allowed_xform_attrs<'a, 'i>(
    n: Element<'a, 'i>,
    keys: &[&str],
    extra: impl Fn(&str, &str, VarScope<'a, 'i>) -> Result<bool, String>,
) -> Result<(), String> {
    if n.tag_name().namespace().is_some() {
        return Err("namespaced element is unsupported".into());
    }
    for a in n.attributes() {
        if a.namespace().is_some() {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                display_attr_name(a.name())
            ));
        }
        let (canon, inst) = strip_index(a.name());
        if let Some((inst_prefix, base)) = inst {
            if XFORM_HEADER_KEYS.contains(&base)
                || base.starts_with("wfield_")
                || base == "sattractor3D"
            {
                return Err(format!(
                    "unsupported indexed {} attribute: {}",
                    n.tag_name().name(),
                    display_attr_name(a.name())
                ));
            }
            if n.attribute(inst_prefix).is_none() {
                return Err(format!(
                    "indexed attribute {} requires matching {} variation",
                    display_attr_name(a.name()),
                    display_attr_name(inst_prefix)
                ));
            }
        }
        let scope = VarScope { elem: n, inst };
        if !keys.contains(&canon.as_ref()) && !extra(canon.as_ref(), a.value(), scope)? {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                display_attr_name(a.name())
            ));
        }
    }
    Ok(())
}

fn allowed_with(
    n: Element<'_, '_>,
    keys: &[&str],
    extra: impl Fn(&str, &str) -> Result<bool, String>,
) -> Result<(), String> {
    if n.tag_name().namespace().is_some() {
        return Err("namespaced element is unsupported".into());
    }
    for a in n.attributes() {
        if a.namespace().is_some() || (!keys.contains(&a.name()) && !extra(a.name(), a.value())?) {
            return Err(format!(
                "unsupported {} attribute: {}",
                n.tag_name().name(),
                a.name()
            ));
        }
    }
    Ok(())
}
fn disabled_gradient_field(n: Element<'_, '_>, key: &str, value: &str) -> Result<bool, String> {
    let (prefix, field, require_disabled) = if let Some((curve, field)) = key.split_once("_curve_")
    {
        if !matches!(
            curve,
            "grad_edit_hue" | "grad_edit_saturation" | "grad_edit_luminosity"
        ) {
            return Ok(false);
        }
        (&key[..curve.len() + "_curve_".len()], field, false)
    } else if let Some((curve, field)) = key.split_once("Curve_") {
        if n.tag_name().name() != "layer"
            || !matches!(
                curve,
                "gradientEditorHue" | "gradientEditorSaturation" | "gradientEditorLuminosity"
            )
        {
            return Ok(false);
        }
        (&key[..curve.len() + "Curve_".len()], field, true)
    } else {
        return Ok(false);
    };
    let attr = |suffix: &str| n.attribute(format!("{prefix}{suffix}").as_str());
    let invalid = || format!("invalid {key}");
    if attr("enabled").map_or(require_disabled, |flag| flag != "false") {
        return Err(format!(
            "unsupported enabled gradient editor curve or missing disabled flag: {prefix}"
        ));
    }
    match field {
        "enabled" => {}
        "locked" if matches!(value, "true" | "false") => {}
        "interpolation" if matches!(value, "SPLINE" | "BEZIER" | "LINEAR") => {}
        "view_xmin" | "view_xmax" | "selected_idx" => {
            value.parse::<i32>().map_err(|_| invalid())?;
        }
        "view_ymin" | "view_ymax" => {
            finite(value, key)?;
        }
        "point_count" => {
            value
                .parse::<i32>()
                .ok()
                .filter(|v| (0..=256).contains(v))
                .ok_or_else(invalid)?;
        }
        _ => {
            let Some(axis) = field
                .as_bytes()
                .first()
                .filter(|axis| matches!(axis, b'x' | b'y'))
            else {
                return Ok(false);
            };
            let index_text = &field[1..];
            if index_text.is_empty() || !index_text.bytes().all(|v| v.is_ascii_digit()) {
                return Ok(false);
            }
            let count = attr("point_count")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let index = index_text.parse::<i32>().map_err(|_| invalid())?;
            if index >= count || index.to_string() != index_text {
                return Err(invalid());
            }
            if *axis == b'x' {
                value.parse::<i32>().map_err(|_| invalid())?;
            } else {
                finite(value, key)?;
            }
        }
    }
    Ok(true)
}

fn child_elements<'a, 'i>(n: Element<'a, 'i>) -> Result<Vec<Element<'a, 'i>>, String> {
    let mut elements = Vec::new();
    for child in n.children() {
        if child.is_element() {
            elements.push(child);
        } else if child.is_pi()
            || child.text().is_some_and(|s| !s.trim().is_empty()) && child.is_text()
        {
            return Err(format!("unexpected content inside {}", n.tag_name().name()));
        }
    }
    Ok(elements)
}

impl Scene {
    pub fn background_image_path(&self) -> Option<&str> {
        self.background_image_path.as_deref()
    }

    /// Bind a decoded backdrop supplied by the caller, without performing I/O.
    pub fn bind_background_image(&mut self, image: crate::BackdropImage) {
        self.background_image = Some(image);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct StillContract {
    density_radius_zero: bool,
    gradient_map_fallback: bool,
    denoiser_fallback: bool,
    writer_filter_defaults: bool,
    known_optix_metadata: bool,
}

impl StillContract {
    const STRICT: Self = Self {
        density_radius_zero: false,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: false,
        known_optix_metadata: false,
    };
    const DENSITY_RADIUS_ZERO: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: false,
        known_optix_metadata: false,
    };
    pub(crate) const LINUX_CORPUS: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: true,
        denoiser_fallback: true,
        writer_filter_defaults: true,
        known_optix_metadata: false,
    };
    pub(crate) const EXPLICIT_NO_DENOISING: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: true,
        known_optix_metadata: false,
    };
    pub(crate) const CPU_NO_DENOISING: Self = Self {
        density_radius_zero: true,
        gradient_map_fallback: false,
        denoiser_fallback: false,
        writer_filter_defaults: true,
        known_optix_metadata: true,
    };
}

pub fn parse(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::STRICT)
}

/// Report whether `xml` is a solid-rendered flame root element, normalizing
/// JWildfire `#N#` indexed variation attributes before parsing.
pub fn is_solid_flame_xml(xml: &str) -> bool {
    normalize_indexed_attrs(xml).is_ok_and(|normalized| {
        Document::parse(&normalized)
            .is_ok_and(|doc| doc.root_element().attribute("sld_render_enabled") == Some("1"))
    })
}

/// Resolve an unchanged input under a still request that explicitly fixes
/// density estimation radius to zero, as the pinned corpus oracle does.
/// Invalid density settings and all other unsupported settings still fail.
pub fn parse_with_density_radius_zero(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::DENSITY_RADIUS_ZERO)
}

/// Resolve an unchanged input under the pinned Linux corpus contract.
/// JWildfire 9.20 resolves OPTIX and OIDN to NONE on Linux.
pub fn parse_linux_corpus_still(xml: &str) -> Result<Scene, String> {
    if !cfg!(target_os = "linux") {
        return Err("the pinned corpus still contract requires Linux".into());
    }
    parse_still(xml, StillContract::LINUX_CORPUS)
}

/// Resolve an unchanged input under the ordinary desktop preview's explicit
/// no-denoising contract.
///
/// The preview accepts a document that omits the denoiser fields or
/// explicitly selects `ai_post_denoiser="NONE"` with finite companion
/// settings. Active or legacy `OPTIX`/`OIDN` requests, and companion
/// settings without `NONE`, are rejected; unlike the Linux corpus contract,
/// they are never resolved to `NONE`. The effective density-estimation radius
/// is zero, the Windows gradient-map fallback is not applied, and Java writer
/// filter defaults are accepted. The source XML is never rewritten.
pub fn parse_explicit_no_denoising_still(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::EXPLICIT_NO_DENOISING)
}

/// Resolve an unchanged input for a per-job CPU render whose user explicitly
/// chose no denoising.
///
/// This extends parse_explicit_no_denoising_still with the one active request
/// the explicit choice can safely supersede: OPTIX selected with valid
/// ai_post_denoiser_only_for_cpu (absent, 0, or 1) and finite
/// post_optix_denoiser_blend metadata. That metadata is known and ignored,
/// because the job does not run a denoiser. OIDN, unknown selectors, malformed
/// companion values, companion settings without a selector, and every other
/// active unsupported feature still fail closed. The source XML is never
/// rewritten, so accepting the metadata does not alter document bytes.
pub fn parse_cpu_no_denoising_still(xml: &str) -> Result<Scene, String> {
    parse_still(xml, StillContract::CPU_NO_DENOISING)
}

fn parse_still(xml: &str, contract: StillContract) -> Result<Scene, String> {
    let normalized = normalize_indexed_attrs(xml)?;
    let doc = Document::parse(&normalized).map_err(|err| err.to_string())?;
    parse_still_root(doc.root_element(), contract, false, |_, _| false)
}

const ATTRACTOR_FIXED: &[(&str, &str)] = &[
    ("sattractor3D_presetId", "14"),
    ("sattractor3D_steps", "5"),
    ("sattractor3D_facets", "3"),
    ("sattractor3D_warmup", "1000"),
    ("sattractor3D_param_d", "0.0"),
    ("sattractor3D_param_e", "0.0"),
    ("sattractor3D_param_f", "0.0"),
    ("sattractor3D_param_g", "0.0"),
    ("sattractor3D_param_h", "0.0"),
    ("sattractor3D_scale_x", "1.0"),
    ("sattractor3D_scale_y", "1.0"),
    ("sattractor3D_scale_z", "1.0"),
    ("sattractor3D_offset_x", "0.0"),
    ("sattractor3D_offset_y", "0.0"),
    ("sattractor3D_offset_z", "0.0"),
    ("sattractor3D_subdiv_level", "0"),
    ("sattractor3D_subdiv_smooth_passes", "12"),
    ("sattractor3D_subdiv_smooth_lambda", "0.42"),
    ("sattractor3D_subdiv_smooth_mu", "-0.45"),
    ("sattractor3D_blend_colormap", "1"),
    ("sattractor3D_displ_amount", "0.1"),
    ("sattractor3D_blend_displ_map", "1"),
    ("sattractor3D_receive_only_shadows", "0"),
    (
        "sattractor3D_xformula",
        "28312F706172616D5F62202D20706172616D5F61292A78202B7A202B20782A79",
    ),
    ("sattractor3D_yformula", "2D706172616D5F622A79202D782A78"),
    ("sattractor3D_zformula", "2D78202D706172616D5F632A7A"),
];
const ATTRACTOR_NUMERIC: &[&str] = &[
    "sattractor3D_radius",
    "sattractor3D_stepTime",
    "sattractor3D_start_x",
    "sattractor3D_start_y",
    "sattractor3D_start_z",
    "sattractor3D_param_a",
    "sattractor3D_param_b",
    "sattractor3D_param_c",
];

fn read_attractor(c: Element<'_, '_>) -> Result<crate::strange_attractor::Attractor, String> {
    for &(key, expected) in ATTRACTOR_FIXED {
        let actual = c.attribute(key).ok_or_else(|| format!("missing {key}"))?;
        let matches = if let Ok(expected) = expected.parse::<f64>() {
            finite(actual, key)? == expected
        } else {
            actual.eq_ignore_ascii_case(expected)
        };
        if !matches {
            return Err(format!("unsupported {key}"));
        }
    }
    let read = |key| {
        finite(
            c.attribute(key).ok_or_else(|| format!("missing {key}"))?,
            key,
        )
    };
    let radius = read("sattractor3D_radius")?;
    let dt = read("sattractor3D_stepTime")?;
    if !(0.001..=1.0).contains(&radius) || !(0.001..=0.1).contains(&dt) {
        return Err("unsupported sattractor3D integration settings".into());
    }
    crate::strange_attractor::Attractor::build(
        5000,
        1000,
        radius,
        dt,
        [
            read("sattractor3D_start_x")?,
            read("sattractor3D_start_y")?,
            read("sattractor3D_start_z")?,
        ],
        [
            read("sattractor3D_param_a")?,
            read("sattractor3D_param_b")?,
            read("sattractor3D_param_c")?,
        ],
    )
}

pub(crate) fn parse_still_root(
    n: Element<'_, '_>,
    contract: StillContract,
    allow_solid_focus: bool,
    extra_root_attribute: impl Fn(&str, &str) -> bool,
) -> Result<Scene, String> {
    let layered = match n.tag_name().name() {
        "jwf-flame" => true,
        "flame" => false,
        _ => return Err("expected a single flame or jwf-flame element".into()),
    };
    // Quality is a CLI setting; legacy estimator fields are not implemented.
    allowed_with(
        n,
        &[
            "name",
            "version",
            "size",
            "center",
            "scale",
            "rotate",
            "oversample",
            "filter",
            "filter_kernel",
            "filter_type",
            "filter_sharpness",
            "filter_low_density",
            "quality",
            "background",
            "background_image",
            "background_type",
            "background_ul",
            "background_ur",
            "background_ll",
            "background_lr",
            "background_cc",
            "bg_transparency",
            "fg_opacity",
            "brightness",
            "balancing_red",
            "balancing_green",
            "balancing_blue",
            "white_level",
            "contrast",
            "vibrancy",
            "low_density_brightness",
            "gamma",
            "gamma_threshold",
            "smooth_gradient",
            "saturation",
            "estimator_enabled",
            "estimator_radius",
            "estimator_minimum",
            "estimator_curve",
            "de_radius",
            "de_curve",
            "de_comparison_line",
            "filter_comparison_line",
            "orientation",
            "swarm_size",
            "hue",
            "lightness",
            "temporal_samples",
            "resolution_profile",
            "quality_profile",
            "zbuffer_scale",
            "zbuffer_bias",
            "zbuffer_shift",
            "zbuffer_filename",
            "post_blur_radius",
            "post_blur_fade",
            "post_blur_falloff",
            "mixer_mode",
            "ai_post_denoiser",
            "ai_post_denoiser_only_for_cpu",
            "post_optix_denoiser_blend",
            "frame",
            "frame_count",
            "fps",
            "post_symmetry_type",
            "post_symmetry_order",
            "post_symmetry_centre_x",
            "post_symmetry_centre_y",
            "post_symmetry_distance",
            "post_symmetry_rotation",
            "antialias_amount",
            "antialias_radius",
            "cam_zoom",
            "cam_pitch",
            "cam_roll",
            "preserve_z",
            "cam_yaw",
            "cam_dof",
            "cam_dof_shape",
            "new_dof",
            "cam_xfocus",
            "cam_yfocus",
            "cam_zfocus",
            "cam_zpos",
            // These legacy fields have no reader in JWildfire 9.20.
            "color_oversample",
            "shading_shading",
            "sample_jittering",
            "estimator_kernel",
            "post_noise_filter",
            "post_noise_filter_threshold",
            "de_filter_radius",
            "de_filter_amount",
            "de_filter_curve",
            "de_filter_adjust",
            "gradient_mod_shift",
            "shading_blurRadius",
            "shading_blurFade",
            "shading_blurFallOff",
            "shading_ambient",
            "shading_diffuse",
            "shading_phong",
            "shading_phongSize",
            "shading_lightCount",
            "image_mix_value",
            "is_looped",
            "loop_frames",
            "grad_edit_color_curves",
            "cam_zdimish",
            "cam_zdimcolor",
            "cam_zdimdist",
            "bpm",
            "meta_info_uuid",
            "meta_info_author",
            "meta_info_creation_time",
            "meta_info_comment",
            "meta_info_tags",
            "filter_indicator",
            "cam_dof_area",
            "cam_dof_exponent",
            "cam_dof_scale",
            "cam_dof_rotate",
            "cam_dof_fade",
            "cam_dof_param1",
            "cam_dof_param2",
            "cam_dof_param3",
            "cam_dof_param4",
            "cam_dof_param5",
            "cam_dof_param6",
            "cam_persp",
            "cam_perspective",
            "cam_pos_x",
            "cam_pos_y",
            "cam_pos_z",
        ],
        |key, value| {
            if let Some(rest) = key.strip_prefix("shading_light") {
                if let Some((field, idx)) = rest.rsplit_once('_') {
                    if matches!(field, "PosX" | "PosY" | "PosZ" | "Red" | "Green" | "Blue")
                        && !idx.is_empty()
                        && idx.len() <= 2
                        && idx.bytes().all(|b| b.is_ascii_digit())
                    {
                        if !canonical_opening_tag(n) {
                            return Err(format!(
                                "{key} requires canonical double-quoted attributes"
                            ));
                        }
                        finite(value, key)?;
                        return Ok(true);
                    }
                }
            }
            if !layered
                && !allow_solid_focus
                && (matches!(
                    key,
                    "motion_blur_length" | "motion_blur_timestep" | "motion_blur_decay"
                ) || CAMERA_CURVES.iter().any(|prefix| {
                    key.strip_prefix(prefix)
                        .is_some_and(|field| field == "locked" || CURVE_FIELDS.contains(&field))
                }))
            {
                return Ok(true);
            }
            if is_mixer_curve_attr(key) {
                return Ok(true);
            }
            if extra_root_attribute(key, value) {
                return Ok(true);
            }
            if contract.gradient_map_fallback
                && !layered
                && n.attribute("gradient_map").is_some()
                && matches!(
                    key,
                    "gradient_map"
                        | "gradient_map_hoffset"
                        | "gradient_map_hscale"
                        | "gradient_map_voffset"
                        | "gradient_map_vscale"
                        | "gradient_map_lcolor_add"
                        | "gradient_map_lcolor_scale"
                )
            {
                Ok(true)
            } else {
                disabled_gradient_field(n, key, value)
            }
        },
    )?;
    for key in ["estimator_enabled", "filter_indicator"] {
        if n.attribute(key).is_some_and(|value| value != "0") {
            return Err(format!("unsupported non-default {key}"));
        }
    }
    for key in [
        "de_filter_radius",
        "de_filter_amount",
        "de_filter_curve",
        "de_filter_adjust",
        "gradient_mod_shift",
        "shading_blurRadius",
        "shading_blurFade",
        "shading_blurFallOff",
        "shading_ambient",
        "shading_diffuse",
        "shading_phong",
        "shading_phongSize",
        "shading_lightCount",
        "image_mix_value",
    ] {
        if n.attribute(key).is_some() && !canonical_opening_tag(n) {
            return Err(format!("{key} requires canonical double-quoted attributes"));
        }
        number(n, key, 0.0)?;
    }
    if let Some(raw) = n.attribute("is_looped") {
        if !canonical_opening_tag(n) {
            return Err("is_looped requires canonical double-quoted attributes".into());
        }
        if !matches!(raw, "0" | "1") {
            return Err("is_looped must be 0 or 1".into());
        }
    }
    if n.attribute("loop_frames").is_some() {
        if !canonical_opening_tag(n) {
            return Err("loop_frames requires canonical double-quoted attributes".into());
        }
        number(n, "loop_frames", 0.0)?;
    }
    if n.attribute("grad_edit_color_curves").is_some() && !canonical_opening_tag(n) {
        return Err("grad_edit_color_curves requires canonical double-quoted attributes".into());
    }
    if n.attribute("cam_zdimish").is_some() {
        if !canonical_opening_tag(n) {
            return Err("cam_zdimish requires canonical double-quoted attributes".into());
        }
        if number(n, "cam_zdimish", 0.0)? != 0.0 {
            return Err("unsupported nonzero cam_zdimish".into());
        }
    }
    if let Some(raw) = n.attribute("cam_zdimcolor") {
        if !canonical_opening_tag(n) {
            return Err("cam_zdimcolor requires canonical double-quoted attributes".into());
        }
        let parts: Vec<&str> = raw.split(' ').collect();
        if parts.len() != 3 {
            return Err("invalid cam_zdimcolor".into());
        }
        for part in parts {
            finite(part, "cam_zdimcolor")?;
        }
    }
    if n.attribute("cam_zdimdist").is_some() {
        if !canonical_opening_tag(n) {
            return Err("cam_zdimdist requires canonical double-quoted attributes".into());
        }
        let _ = number(n, "cam_zdimdist", 0.0)?;
    }
    if n.attribute("bpm").is_some() {
        if !canonical_opening_tag(n) {
            return Err("bpm requires canonical double-quoted attributes".into());
        }
        let _ = number(n, "bpm", 0.0)?;
    }
    if number(n, "de_radius", 0.0)? != 0.0 && !contract.density_radius_zero {
        return Err("active density estimation is unsupported".into());
    }
    for key in [
        "de_curve",
        "de_comparison_line",
        "filter_comparison_line",
        "hue",
        "lightness",
    ] {
        number(n, key, 0.0)?;
    }
    match n.attribute("ai_post_denoiser") {
        Some("NONE") => {
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        Some("OPTIX") if contract.known_optix_metadata => {
            if !matches!(
                n.attribute("ai_post_denoiser_only_for_cpu"),
                None | Some("0" | "1")
            ) {
                return Err("invalid ai_post_denoiser_only_for_cpu".into());
            }
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        Some("OPTIX" | "OIDN") | None if contract.denoiser_fallback => {
            if !matches!(
                n.attribute("ai_post_denoiser_only_for_cpu"),
                None | Some("0" | "1")
            ) {
                return Err("invalid ai_post_denoiser_only_for_cpu".into());
            }
            number(n, "post_optix_denoiser_blend", 0.0)?;
        }
        None if n.attribute("ai_post_denoiser_only_for_cpu").is_none()
            && n.attribute("post_optix_denoiser_blend").is_none() => {}
        _ => return Err("unsupported ai_post_denoiser settings".into()),
    }
    let channel_mixer = parse_channel_mixer(n)?;
    let saturation = number(n, "saturation", 1.0)?;
    let solid_supported = is_supported_solid_root(n, allow_solid_focus);
    let max_oversample = if solid_supported { 6 } else { 3 };
    let oversample = n
        .attribute("oversample")
        .unwrap_or("1")
        .parse::<usize>()
        .map_err(|_| format!("oversample must be an integer in 1..={max_oversample}"))?;
    if !(1..=max_oversample).contains(&oversample) {
        return Err(format!("oversample must be in 1..={max_oversample}"));
    }
    if number(n, "temporal_samples", 1.0)? != 1.0 {
        return Err("unsupported non-default temporal_samples".into());
    }
    let background = read_background_color(n, "background")?;
    let gradient = match n.attribute("background_type") {
        None | Some("SINGLE_COLOR") => None,
        Some(kind @ ("GRADIENT_2X2" | "GRADIENT_2X2_C")) => Some(Gradient {
            corners: [
                read_background_color(n, "background_ul")?,
                read_background_color(n, "background_ur")?,
                read_background_color(n, "background_ll")?,
                read_background_color(n, "background_lr")?,
            ],
            center: if kind == "GRADIENT_2X2_C" {
                Some(read_background_color(n, "background_cc")?)
            } else {
                None
            },
        }),
        _ => return Err("unsupported background_type".into()),
    };
    let [width, height] = vector::<usize, 2>(n, "size")?;
    let center = vector::<f64, 2>(n, "center")?;
    let root_supported_solid = is_supported_solid_root(n, allow_solid_focus);
    let root_dof = number(n, "cam_dof", 0.0)?;
    let dof_shape = n.attribute("cam_dof_shape").unwrap_or("BUBBLE");
    let valid_dof_shape = if allow_solid_focus {
        if root_supported_solid {
            matches!(dof_shape, "BUBBLE" | "RECT" | "CLOVERLEAF" | "SINEBLUR")
        } else {
            dof_shape == "BUBBLE"
        }
    } else {
        matches!(
            dof_shape,
            "BUBBLE" | "RECT" | "CLOVERLEAF" | "SINEBLUR" | "NBLUR"
        )
    };
    if !valid_dof_shape {
        return Err("unsupported cam_dof_shape".into());
    }
    if n.attribute("cam_dof_param1").is_some() {
        let allow_p1 = if allow_solid_focus {
            root_supported_solid && matches!(dof_shape, "RECT" | "SINEBLUR")
        } else {
            matches!(dof_shape, "RECT" | "SINEBLUR" | "NBLUR")
        };
        if !allow_p1 {
            return Err("unsupported flame attribute: cam_dof_param1".into());
        }
    }
    for key in [
        "cam_dof_param2",
        "cam_dof_param3",
        "cam_dof_param4",
        "cam_dof_param5",
    ] {
        if n.attribute(key).is_some() && (allow_solid_focus || dof_shape != "NBLUR") {
            return Err(format!("unsupported flame attribute: {key}"));
        }
    }
    if n.attribute("cam_dof_param6").is_some() {
        if root_dof.abs() > 1.0e-8 {
            return Err("unsupported flame attribute: cam_dof_param6".into());
        }
        if !canonical_opening_tag(n) {
            return Err("cam_dof_param6 requires canonical double-quoted attributes".into());
        }
        number(n, "cam_dof_param6", 0.0)?;
    }
    if root_supported_solid
        && (root_dof != 0.0
            || dof_shape != "BUBBLE"
            || n.attribute("cam_dof").is_some()
            || n.attribute("cam_dof_shape").is_some()
            || n.attribute("cam_dof_param1").is_some()
            || n.attribute("new_dof").is_some())
        && !canonical_solid_xml(n)
    {
        return Err("solid DOF settings require canonical double-quoted attributes".into());
    }
    if n.attribute("new_dof")
        .is_some_and(|v| !matches!(v, "0" | "1"))
    {
        return Err("unsupported new_dof value".into());
    }
    let cam_xfocus = number(n, "cam_xfocus", 0.0)?;
    let cam_yfocus = number(n, "cam_yfocus", 0.0)?;
    let cam_zfocus = number(n, "cam_zfocus", 0.0)?;
    let cam_zpos = number(n, "cam_zpos", 0.0)?;
    let cam_dof_area = number(n, "cam_dof_area", 0.5)?;
    let cam_dof_exponent = number(n, "cam_dof_exponent", 2.0)?;
    let cam_dof_scale = number(n, "cam_dof_scale", 1.0)?;
    let cam_dof_rotate = number(n, "cam_dof_rotate", 0.0)?;
    let cam_dof_fade = number(n, "cam_dof_fade", 1.0)?;
    let cam_dof_param1 = number(n, "cam_dof_param1", 0.0)?;
    let cam_dof_param2 = number(n, "cam_dof_param2", 0.0)?;
    let cam_dof_param3 = number(n, "cam_dof_param3", 0.0)?;
    let cam_dof_param4 = number(n, "cam_dof_param4", 0.0)?;
    let cam_dof_param5 = number(n, "cam_dof_param5", 0.0)?;
    let dof = if !allow_solid_focus && root_dof.abs() > 1.0e-8 {
        if !canonical_attr_tokens(
            n,
            &[
                "cam_dof",
                "new_dof",
                "cam_dof_shape",
                "cam_xfocus",
                "cam_yfocus",
                "cam_zfocus",
                "cam_zpos",
                "cam_dof_area",
                "cam_dof_exponent",
                "cam_dof_scale",
                "cam_dof_rotate",
                "cam_dof_fade",
                "cam_dof_param1",
                "cam_dof_param2",
                "cam_dof_param3",
                "cam_dof_param4",
                "cam_dof_param5",
            ],
        ) {
            return Err(
                "ordinary active DOF settings require canonical double-quoted attributes".into(),
            );
        }
        let clamped_fade = cam_dof_fade.clamp(0.0, 1.0);
        let fade_random = if clamped_fade <= 1.0e-8 {
            false
        } else if clamped_fade >= 1.0 - 1.0e-8 {
            true
        } else {
            return Err("unsupported non-deterministic cam_dof_fade".into());
        };
        let is_x86_64_verified = cfg!(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ));
        let focus = if n.attribute("new_dof") == Some("1") {
            if !is_x86_64_verified {
                return Err("active new_dof requires Linux or Windows x86-64".into());
            }
            CameraDofFocus::New {
                center: [cam_xfocus, cam_yfocus, cam_zfocus],
                area: cam_dof_area,
                exponent: cam_dof_exponent,
            }
        } else {
            CameraDofFocus::Legacy { cam_z: cam_zpos }
        };
        let shape = match dof_shape {
            "BUBBLE" => CameraDofShape::Bubble,
            "RECT" => CameraDofShape::Rect {
                width: cam_dof_param1,
            },
            "CLOVERLEAF" => CameraDofShape::Cloverleaf,
            "SINEBLUR" => {
                if cam_dof_param1.max(0.0) != 1.0 && !is_x86_64_verified {
                    return Err(
                        "SINEBLUR DOF with power != 1 requires Linux or Windows x86-64".into(),
                    );
                }
                CameraDofShape::SineBlur {
                    power: cam_dof_param1,
                }
            }
            "NBLUR" => {
                let edges = ftoi(cam_dof_param1).max(3);
                if edges > 16_384 {
                    return Err("nBlur DOF supports at most 16384 edges".into());
                }
                let stripes = ftoi(cam_dof_param2);
                if stripes.unsigned_abs() > 1024 {
                    return Err("nBlur DOF supports at most 1024 stripes".into());
                }
                CameraDofShape::NBlur {
                    edges,
                    stripes,
                    ratio_stripes: cam_dof_param3.clamp(0.0, 2.0),
                    hole: cam_dof_param4.clamp(0.0, 1.0),
                    circle: ftoi(cam_dof_param5).clamp(0, 1) != 0,
                }
            }
            _ => return Err("unsupported cam_dof_shape".into()),
        };
        Some(CameraDof {
            amount_10: 0.1 * root_dof,
            scale: cam_dof_scale,
            rotate: cam_dof_rotate,
            fade_random,
            focus,
            shape,
        })
    } else {
        None
    };
    let order = n
        .attribute("post_symmetry_order")
        .unwrap_or("3")
        .parse::<i32>()
        .map_err(|_| "invalid post_symmetry_order")?;
    let symmetry_center = [
        number(n, "post_symmetry_centre_x", 0.0)?,
        number(n, "post_symmetry_centre_y", 0.0)?,
    ];
    let symmetry_distance = number(n, "post_symmetry_distance", 1.25)?;
    let symmetry_rotation = number(n, "post_symmetry_rotation", 6.0)?;
    let post_symmetry = match n.attribute("post_symmetry_type") {
        None | Some("NONE") => None,
        Some("POINT") if !layered && !allow_solid_focus && (1..=16).contains(&order) => {
            Some(PostSymmetry::Point {
                center: symmetry_center,
                order: order as usize,
            })
        }
        Some(kind @ ("X_AXIS" | "Y_AXIS")) if !layered && !allow_solid_focus => {
            if !canonical_opening_tag(n) {
                return Err(format!(
                    "post_symmetry_type=\"{kind}\" requires canonical double-quoted attributes"
                ));
            }
            Some(PostSymmetry::Axis {
                y_axis: kind == "Y_AXIS",
                center: symmetry_center,
                distance: symmetry_distance,
                rotation: symmetry_rotation,
            })
        }
        _ => return Err("unsupported post_symmetry_type or order".into()),
    };
    for key in ["zbuffer_scale", "zbuffer_bias", "zbuffer_shift"] {
        number(n, key, 0.0)?;
    }
    if !matches!(
        n.attribute("zbuffer_filename"),
        None | Some("PRE_ZBUF" | "POST_DEPTH")
    ) {
        return Err("unsupported zbuffer_filename".into());
    }
    if let Some(radius) = n.attribute("post_blur_radius") {
        if radius
            .parse::<i32>()
            .map_err(|_| "invalid post_blur_radius")?
            > 0
        {
            return Err("active post blur is unsupported".into());
        }
    }
    number(n, "post_blur_fade", 0.95)?;
    number(n, "post_blur_falloff", 2.0)?;
    for key in ["frame", "frame_count", "fps"] {
        if let Some(value) = n.attribute(key) {
            value.parse::<i32>().map_err(|_| format!("invalid {key}"))?;
        }
    }
    let ppu = finite(&required(n, "scale")?, "scale")?;
    let zoom = number(n, "cam_zoom", 1.)?;
    let roll_degrees = number(n, "rotate", 0.)?;
    // Legacy pitch/yaw are radians in XML; Java stores them in degrees.
    let bank_degrees = number(n, "cam_roll", 0.)? * 180.0 / std::f64::consts::PI;
    let pitch_degrees = number(n, "cam_pitch", 0.)? * 180.0 / std::f64::consts::PI;
    let yaw_degrees = number(n, "cam_yaw", 0.)? * 180.0 / std::f64::consts::PI;
    let (shutter, [yaw_degrees, bank_degrees]) = motion_packets(n, [yaw_degrees, bank_degrees])?;
    let perspective = number(n, "cam_perspective", number(n, "cam_persp", 0.)?)?;
    let bg_transparency = match n.attribute("bg_transparency") {
        None | Some("0") => false,
        Some("1") => true,
        _ => return Err("bg_transparency must be 0 or 1".into()),
    };
    let foreground_opacity = number(n, "fg_opacity", 1.0)?;
    let brightness = number(n, "brightness", 4.)?;
    let white_level = number(n, "white_level", 220.0)?;
    let contrast = number(n, "contrast", 1.0)?;
    let vibrancy = number(n, "vibrancy", 1.0)?;
    let low_density_brightness = number(n, "low_density_brightness", 0.24)?;
    let gamma = number(n, "gamma", 4.)?;
    let threshold = number(n, "gamma_threshold", 0.04)?;
    let filter_radius = number(n, "filter", 0.0)?;
    use crate::filter::PrimaryKernel;
    let (primary_kernel, adaptive_filter) =
        match (n.attribute("filter_kernel"), n.attribute("filter_type")) {
            (
                Some(
                    kernel @ ("GAUSSIAN" | "MITCHELL" | "SINEPOW10" | "HERMITE" | "BSPLINE"
                    | "CATROM"),
                ),
                None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING"),
            ) if n.attribute("filter").is_some() => {
                // Thresholds are read but the fixed kernels never run the adaptive selector.
                number(n, "filter_sharpness", 4.0)?;
                number(n, "filter_low_density", 0.025)?;
                (
                    match kernel {
                        "GAUSSIAN" => PrimaryKernel::Gaussian,
                        "MITCHELL" => PrimaryKernel::Mitchell,
                        "SINEPOW10" => PrimaryKernel::SinePow10,
                        "HERMITE" => PrimaryKernel::Hermite,
                        "BSPLINE" => PrimaryKernel::BSpline,
                        "CATROM" => PrimaryKernel::CatRom,
                        _ => unreachable!(),
                    },
                    None,
                )
            }
            (Some("MITCHELL_SINEPOW"), None | Some("ADAPTIVE")) => (
                PrimaryKernel::MitchellSmooth,
                Some(AdaptiveFilter {
                    sharpness: number(n, "filter_sharpness", 4.0)?,
                    low_density: number(n, "filter_low_density", 0.025)?,
                }),
            ),
            (Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING"))
                if n.attribute("filter").is_some()
                    || (contract.writer_filter_defaults
                        && number(n, "filter_sharpness", 4.0)? == 4.0
                        && number(n, "filter_low_density", 0.025)? == 0.025) =>
            {
                number(n, "filter_sharpness", 4.0)?;
                number(n, "filter_low_density", 0.025)?;
                (PrimaryKernel::MitchellSmooth, None)
            }
            (None | Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING"))
                if n.attribute("filter_sharpness").is_none()
                    && n.attribute("filter_low_density").is_none() =>
            {
                (PrimaryKernel::MitchellSmooth, None)
            }
            _ => return Err("unsupported filter kernel, type or thresholds".into()),
        };
    if !primary_kernel.supports_radius(filter_radius)
        || (filter_radius == 0.75 && n.attribute("filter_kernel").is_none())
    {
        return Err("unsupported radius for filter kernel".into());
    }
    if !(1..=16384).contains(&width)
        || !(1..=16384).contains(&height)
        || center.iter().any(|v| !v.is_finite())
        || ppu <= 0.
        || zoom <= 0.
        || brightness < 0.
        || white_level <= 0.
        || contrast <= 0.
        || gamma < 0.
        || threshold < 0.
        || !(ppu * zoom).is_finite()
        || [roll_degrees, bank_degrees, pitch_degrees, yaw_degrees]
            .iter()
            .any(|angle| !(angle * std::f64::consts::PI).is_finite())
    {
        return Err("invalid size, camera or tone settings".into());
    }
    let mut antialias_amount = number(n, "antialias_amount", 0.25)?;
    let mut antialias_radius = number(n, "antialias_radius", 0.5)?;
    let mut budget = SubFlameBudget::default();
    let layers = if layered {
        if allow_solid_focus && !canonical_solid_xml(n) {
            return Err("layered solid flames require canonical double-quoted attributes".into());
        }
        if n.attribute("smooth_gradient").is_some_and(|v| v != "0") {
            return Err("smooth_gradient belongs on individual layers of a jwf-flame".into());
        }
        let nodes = child_elements(n)?;
        if !(1..=16).contains(&nodes.len()) {
            return Err("expected 1..=16 layers".into());
        }
        nodes
            .into_iter()
            .map(|node| {
                if node.tag_name().name() != "layer" {
                    return Err("expected layer inside jwf-flame".into());
                }
                allowed_with(
                    node,
                    &["name", "visible", "weight", "density", "smooth_gradient"],
                    |key, value| {
                        if key.starts_with("gradientEditor") {
                            disabled_gradient_field(node, key, value)
                        } else {
                            Ok(false)
                        }
                    },
                )?;
                if node.attribute("visible").is_some_and(|v| v != "1") {
                    return Err("only visible layers are supported".into());
                }
                let weight = number(node, "weight", 1.0)?;
                let density = number(node, "density", 1.0)?;
                if !(0.0..=1.0).contains(&weight) || !(0.0..=1.0).contains(&density) {
                    return Err("layer weight and density must be in 0..=1".into());
                }
                read_layer_inner(
                    node,
                    weight,
                    density,
                    allow_solid_focus,
                    &mut budget,
                    &mut antialias_amount,
                    &mut antialias_radius,
                )
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        vec![read_layer_inner(
            n,
            1.0,
            1.0,
            allow_solid_focus,
            &mut budget,
            &mut antialias_amount,
            &mut antialias_radius,
        )?]
    };
    if layers
        .iter()
        .any(|layer| !layer.background_transforms.is_empty())
        && (!layered
            || layers.len() != 1
            || saturation != 1.0
            || n.attribute("background_image")
                .is_some_and(|v| !v.is_empty())
            || gradient
                .as_ref()
                .is_some_and(|g| g.corners != [[0; 3]; 4] || g.center.is_some_and(|c| c != [0; 3])))
    {
        return Err("bgxform requires a single-layer jwf-flame with solid or black gradient background and default saturation".into());
    }
    if !shutter.is_empty() {
        for layer in &layers {
            for transform in &layer.transforms {
                if transform.chaos.as_ref().is_some_and(|row| {
                    row.iter()
                        .zip(&layer.transforms)
                        .all(|(m, target)| m * target.weight == 0.0)
                }) {
                    return Err("motion blur with a null chaos row is unsupported".into());
                }
            }
            if layer
                .transforms
                .iter()
                .chain(&layer.final_transforms)
                .flat_map(|t| &t.variations)
                .any(|v| {
                    matches!(
                        v.kind,
                        VariationKind::PreBlur
                            | VariationKind::PreBlur3D
                            | VariationKind::Blur3D
                            | VariationKind::RadialBlur { .. }
                            | VariationKind::SubFlameWf { .. }
                            | VariationKind::PreSubFlameWf { .. }
                            | VariationKind::RingSubFlame(_)
                            | VariationKind::Hexnix3D { .. }
                    ) || matches!(
                        v.kind,
                        VariationKind::Grid3DWf(g) | VariationKind::PostGrid3DWf(g) if g.has_spread()
                    )
                })
            {
                return Err("motion blur with random variation setup is unsupported".into());
            }
        }
    }
    fn count_grid3d_spread(t: &Transform) -> usize {
        let local = t
            .variations
            .iter()
            .filter(|v| {
                matches!(
                    v.kind,
                    VariationKind::Grid3DWf(g) | VariationKind::PostGrid3DWf(g) if g.has_spread()
                )
            })
            .count();
        let nested: usize = t
            .subflames
            .iter()
            .flat_map(|sf| sf.transforms.iter().chain(&sf.final_transforms))
            .map(count_grid3d_spread)
            .sum();
        local + nested
    }
    let total_grid3d_spread: usize = layers
        .iter()
        .flat_map(|l| l.transforms.iter().chain(&l.final_transforms))
        .map(count_grid3d_spread)
        .sum();
    if total_grid3d_spread > 1 {
        return Err("unsupported multiple grid3d_wf variations with nonzero spread".into());
    }
    Ok(Scene {
        width,
        height,
        ppu,
        zoom,
        roll_degrees,
        bank_degrees,
        preserve_z: n.attribute("preserve_z") == Some("1"),
        post_symmetry,
        shutter,
        pitch_degrees,
        yaw_degrees,
        perspective,
        antialias: crate::Antialias {
            amount: antialias_amount,
            radius: antialias_radius,
        },
        camera_position: [
            number(n, "cam_pos_x", 0.0)?,
            number(n, "cam_pos_y", 0.0)?,
            number(n, "cam_pos_z", 0.0)?,
        ],
        dof,
        center,
        brightness,
        balance: [
            number(n, "balancing_red", 1.0)?,
            number(n, "balancing_green", 1.0)?,
            number(n, "balancing_blue", 1.0)?,
        ],
        white_level,
        bg_transparency,
        background,
        background_image_path: n
            .attribute("background_image")
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        background_image: None,
        gradient,
        foreground_opacity,
        contrast,
        vibrancy,
        saturation,
        low_density_brightness,
        gamma,
        threshold,
        filter_radius,
        primary_kernel,
        adaptive_filter,
        oversample,
        solid_supported,
        channel_mixer,
        mandelbrot_total_max_points: budget.mandelbrot_total_max_points,
        layers,
    })
}

const MIXER_CURVE_PREFIXES: [&str; 9] = [
    "mixer_rr_curve_",
    "mixer_rg_curve_",
    "mixer_rb_curve_",
    "mixer_gr_curve_",
    "mixer_gg_curve_",
    "mixer_gb_curve_",
    "mixer_br_curve_",
    "mixer_bg_curve_",
    "mixer_bb_curve_",
];

fn split_mixer_curve_attr(key: &str) -> Option<(&'static str, &str)> {
    MIXER_CURVE_PREFIXES
        .into_iter()
        .find_map(|prefix| key.strip_prefix(prefix).map(|field| (prefix, field)))
}

fn is_mixer_curve_attr(key: &str) -> bool {
    let Some((_, field)) = split_mixer_curve_attr(key) else {
        return false;
    };
    if matches!(
        field,
        "enabled"
            | "locked"
            | "view_xmin"
            | "view_xmax"
            | "view_ymin"
            | "view_ymax"
            | "interpolation"
            | "selected_idx"
            | "point_count"
            | "parent_curve"
    ) {
        return true;
    }
    if let Some(rest) = field.strip_prefix('x').or_else(|| field.strip_prefix('y')) {
        return rest
            .parse::<usize>()
            .ok()
            .is_some_and(|i| i < 256 && rest == i.to_string());
    }
    false
}

fn validate_mixer_curve_attrs(n: Element<'_, '_>) -> Result<bool, String> {
    let mut saw_any = false;
    for attr in n.attributes() {
        let Some((_, field)) = split_mixer_curve_attr(attr.name()) else {
            continue;
        };
        saw_any = true;
        let k = attr.name();
        let v = attr.value();
        match field {
            "parent_curve" => return Err("unsupported channel mixer parent_curve".into()),
            "enabled" | "locked" => {
                if !matches!(v, "true" | "false") {
                    return Err(format!("invalid {k}"));
                }
            }
            "interpolation" => {
                if !matches!(v, "SPLINE" | "BEZIER" | "LINEAR") {
                    return Err(format!("unsupported {k}: {v}"));
                }
            }
            "view_xmin" | "view_xmax" | "selected_idx" => {
                v.parse::<i32>().map_err(|_| format!("invalid {k}"))?;
            }
            "view_ymin" | "view_ymax" => {
                finite(v, k)?;
            }
            "point_count" => {
                let count = v.parse::<usize>().map_err(|_| format!("invalid {k}"))?;
                if count > 256 {
                    return Err(format!("{k} exceeds maximum point count"));
                }
            }
            _ if field.starts_with('x') => {
                v.parse::<i32>().map_err(|_| format!("invalid {k}"))?;
            }
            _ if field.starts_with('y') => {
                finite(v, k)?;
            }
            _ => return Err(format!("unsupported flame attribute: {k}")),
        }
    }
    Ok(saw_any)
}

fn parse_mixer_curve(
    n: Element<'_, '_>,
    prefix: &str,
    default_identity: bool,
    remaining_points: &mut usize,
) -> Result<crate::channel_mixer::MixerCurve, String> {
    use crate::channel_mixer::{CurveInterpolation, MixerCurve};
    let interp_key = format!("{prefix}interpolation");
    let interpolation = match n.attribute(interp_key.as_str()) {
        None | Some("SPLINE") => CurveInterpolation::Spline,
        Some("BEZIER") => CurveInterpolation::Bezier,
        Some("LINEAR") => CurveInterpolation::Linear,
        Some(other) => return Err(format!("unsupported {interp_key}: {other}")),
    };
    let count_key = format!("{prefix}point_count");
    if let Some(raw_count) = n.attribute(count_key.as_str()) {
        let count = raw_count
            .parse::<usize>()
            .map_err(|_| format!("invalid {count_key}"))?;
        if count > 256 {
            return Err(format!("{count_key} exceeds maximum point count"));
        }
        let mut x = vec![0i32; count];
        let mut y = vec![0.0f64; count];
        for i in 0..count {
            let xk = format!("{prefix}x{i}");
            if let Some(xv) = n.attribute(xk.as_str()) {
                x[i] = xv.parse::<i32>().map_err(|_| format!("invalid {xk}"))?;
            }
            let yk = format!("{prefix}y{i}");
            if let Some(yv) = n.attribute(yk.as_str()) {
                y[i] = finite(yv, &yk)?;
            }
        }
        MixerCurve::new_with_budget(x, y, interpolation, remaining_points)
    } else if interpolation == CurveInterpolation::Spline {
        let default_cost = 5 * (10240 + 5);
        *remaining_points = remaining_points
            .checked_sub(default_cost)
            .ok_or_else(|| "channel mixer curve subdivision exceeds limit".to_string())?;
        Ok(if default_identity {
            MixerCurve::default_identity()
        } else {
            MixerCurve::default_zero()
        })
    } else {
        let x = vec![0, 6400, 12800, 19200, 25600];
        let y = if default_identity {
            vec![0.0, 6400.0, 12800.0, 19200.0, 25600.0]
        } else {
            vec![0.0; 5]
        };
        MixerCurve::new_with_budget(x, y, interpolation, remaining_points)
    }
}

fn parse_channel_mixer(n: Element<'_, '_>) -> Result<crate::channel_mixer::ChannelMixer, String> {
    use crate::channel_mixer::{ChannelMixer, MAX_TOTAL_INTERP_POINTS};
    let saw_curve_attrs = validate_mixer_curve_attrs(n)?;
    let mode = n.attribute("mixer_mode");
    if matches!(mode, None | Some("OFF")) {
        if saw_curve_attrs && !canonical_opening_tag(n) {
            return Err(
                "channel mixer attributes require canonical double-quoted attributes".into(),
            );
        }
        return Ok(ChannelMixer::Off);
    }
    if !canonical_opening_tag(n) {
        return Err("channel mixer requires canonical double-quoted attributes".into());
    }
    let mut budget = MAX_TOTAL_INTERP_POINTS;
    match mode {
        Some("BRIGHTNESS") => Ok(ChannelMixer::Brightness(Box::new(parse_mixer_curve(
            n,
            "mixer_rr_curve_",
            true,
            &mut budget,
        )?))),
        Some("RGB") => Ok(ChannelMixer::Rgb(Box::new([
            parse_mixer_curve(n, "mixer_rr_curve_", true, &mut budget)?,
            parse_mixer_curve(n, "mixer_gg_curve_", true, &mut budget)?,
            parse_mixer_curve(n, "mixer_bb_curve_", true, &mut budget)?,
        ]))),
        Some("FULL") => Ok(ChannelMixer::Full(Box::new([
            [
                parse_mixer_curve(n, "mixer_rr_curve_", true, &mut budget)?,
                parse_mixer_curve(n, "mixer_rg_curve_", false, &mut budget)?,
                parse_mixer_curve(n, "mixer_rb_curve_", false, &mut budget)?,
            ],
            [
                parse_mixer_curve(n, "mixer_gr_curve_", false, &mut budget)?,
                parse_mixer_curve(n, "mixer_gg_curve_", true, &mut budget)?,
                parse_mixer_curve(n, "mixer_gb_curve_", false, &mut budget)?,
            ],
            [
                parse_mixer_curve(n, "mixer_br_curve_", false, &mut budget)?,
                parse_mixer_curve(n, "mixer_bg_curve_", false, &mut budget)?,
                parse_mixer_curve(n, "mixer_bb_curve_", true, &mut budget)?,
            ],
        ]))),
        _ => Err("unsupported mixer_mode".into()),
    }
}

fn read_background_color(n: Element<'_, '_>, key: &str) -> Result<[u8; 3], String> {
    if n.attribute(key).is_none() {
        return Ok([0; 3]);
    }
    let channels = vector::<f64, 3>(n, key)?;
    if channels.iter().any(|value| !value.is_finite()) {
        return Err(format!("{key} channels must be finite"));
    }
    Ok(channels.map(|value| (255.0 * value + 0.5) as u8))
}

fn affine_plane(n: Element<'_, '_>, key: &str, required: bool) -> Result<[f64; 6], String> {
    if !required && n.attribute(key).is_none() {
        return Ok([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
    let plane = vector::<f64, 6>(n, key)?;
    if plane.iter().any(|coef| !coef.is_finite()) {
        return Err(format!("{key} coefficients must be finite"));
    }
    Ok(plane)
}

const MAX_SUBFLAME_DEPTH: usize = 3;
const MAX_SUBFLAME_NODES: usize = 64;
const MAX_SUBFLAME_XML_BYTES: usize = 512 * 1024;
const MAX_TOTAL_SUBFLAME_XML_BYTES: usize = 2 * 1024 * 1024;
const MAX_SUBFLAME_STEP_FANOUT: usize = 100_000;
const SUBFLAME_ATTRACTOR_FACE_WEIGHT: usize = 50_000;
pub(super) const MAX_MANDELBROT_INSTANCES: usize = 8;
pub(super) const MAX_MANDELBROT_TOTAL_POINTS: usize = 100_000;
pub(super) const MAX_MANDELBROT_TOTAL_ITER: usize = 10_000;

#[derive(Default)]
struct SubFlameBudget {
    depth: usize,
    nodes: usize,
    total_xml_bytes: usize,
    mandelbrot_instances: usize,
    mandelbrot_total_max_points: usize,
    mandelbrot_total_iter: usize,
    pre_stabilize_entries: usize,
}

fn validate_subflame_root_attrs(root: Element<'_, '_>) -> Result<(), String> {
    let parse_bool_int = |k: &str, v: &str| -> Result<(), String> {
        match v {
            "0" | "1" => Ok(()),
            _ => Err(format!("invalid subflame {k}: {v}")),
        }
    };
    let parse_i32 = |k: &str, v: &str| -> Result<(), String> {
        v.parse::<i32>()
            .map(|_| ())
            .map_err(|_| format!("invalid subflame {k}: {v}"))
    };
    let parse_vec = |k: &str, v: &str, n: usize| -> Result<(), String> {
        let parts: Vec<&str> = v.split_whitespace().collect();
        if parts.len() != n {
            return Err(format!("invalid subflame {k}: {v}"));
        }
        for part in parts {
            finite(part, k)?;
        }
        Ok(())
    };
    for attr in root.attributes() {
        let k = attr.name();
        let v = attr.value();
        if k.starts_with("gradient_map") || k == "background_image" {
            return Err(format!("unsupported subflame root attribute: {k}"));
        }
        if k.starts_with("grad_edit_") {
            continue;
        }
        if k.to_ascii_lowercase().contains("curve") && k != "estimator_curve" {
            return Err(format!("unsupported subflame motion curve attribute: {k}"));
        }
        if let Some(rest) = k.strip_prefix("sld_render_") {
            if rest.starts_with("material_refl_map_filename") {
                if !v.is_empty() {
                    return Err(format!("unsupported subflame {k}"));
                }
            } else if rest.starts_with("material_light_diif_func")
                || rest.starts_with("material_refl_mappping")
                || rest == "shadow_type"
            {
                if v.is_empty() {
                    return Err(format!("invalid subflame {k}"));
                }
            } else if matches!(
                rest,
                "enabled"
                    | "ao_enabled"
                    | "shadows_enabled"
                    | "ssao_enabled"
                    | "shadowmap_size"
                    | "material_count"
                    | "ligtht_count"
                    | "light_count"
                    | "ao_azimuth_samples"
                    | "ao_radius_samples"
            ) || rest.starts_with("light_shadows")
            {
                parse_i32(k, v)?;
            } else {
                finite(v, k)?;
            }
            continue;
        }
        match k {
            "name"
            | "version"
            | "resolution_profile"
            | "quality_profile"
            | "meta_info_uuid"
            | "shading_shading"
            | "filter_kernel"
            | "filter_type"
            | "estimator_kernel"
            | "background_type"
            | "cam_dof_shape"
            | "post_symmetry_type"
            | "post_bokeh_filter_kernel"
            | "ai_post_denoiser"
            | "zbuffer_filename" => {}
            "mixer_mode" => {
                if v != "OFF" {
                    return Err(format!("unsupported subflame mixer_mode: {v}"));
                }
            }
            "preserve_z"
            | "new_linear"
            | "new_dof"
            | "smooth_gradient"
            | "bg_transparency"
            | "sample_jittering"
            | "estimator_enabled"
            | "filter_indicator"
            | "post_noise_filter"
            | "ai_post_denoiser_only_for_cpu" => parse_bool_int(k, v)?,
            "size" | "center" => parse_vec(k, v, 2)?,
            "background" | "background_ul" | "background_ur" | "background_ll"
            | "background_lr" | "background_cc" => parse_vec(k, v, 3)?,
            "oversample"
            | "color_oversample"
            | "batches"
            | "frame"
            | "frame_count"
            | "post_symmetry_order" => parse_i32(k, v)?,
            "estimator_radius"
            | "estimator_minimum"
            | "scale"
            | "rotate"
            | "zoom"
            | "filter"
            | "filter_low_density"
            | "filter_sharpness"
            | "quality"
            | "brightness"
            | "low_density_brightness"
            | "contrast"
            | "gamma"
            | "gamma_threshold"
            | "vibrancy"
            | "saturation"
            | "white_level"
            | "fg_opacity"
            | "balancing_red"
            | "balancing_green"
            | "balancing_blue"
            | "temporal_samples"
            | "time"
            | "fps"
            | "antialias_amount"
            | "antialias_radius"
            | "estimator_curve"
            | "de_filter_radius"
            | "de_filter_amount"
            | "de_filter_curve"
            | "de_filter_adjust"
            | "gradient_mod_shift"
            | "shading_blurRadius"
            | "shading_blurFade"
            | "shading_blurFallOff"
            | "shading_ambient"
            | "shading_diffuse"
            | "shading_phong"
            | "shading_phongSize"
            | "shading_lightCount"
            | "image_mix_value"
            | "cam_zoom"
            | "cam_pitch"
            | "cam_yaw"
            | "cam_roll"
            | "cam_bank"
            | "cam_persp"
            | "cam_zpos"
            | "cam_pos_x"
            | "cam_pos_y"
            | "cam_pos_z"
            | "cam_xfocus"
            | "cam_yfocus"
            | "cam_zfocus"
            | "cam_dof"
            | "cam_dof_area"
            | "cam_dof_exponent"
            | "cam_dof_fade"
            | "cam_dof_rotate"
            | "cam_dof_scale"
            | "cam_dof_param1"
            | "post_blur_radius"
            | "post_blur_fade"
            | "post_blur_falloff"
            | "post_bokeh_activation"
            | "post_bokeh_brightness"
            | "post_bokeh_intensity"
            | "post_bokeh_size"
            | "post_noise_filter_threshold"
            | "post_optix_denoiser_blend"
            | "post_symmetry_distance"
            | "post_symmetry_centre_x"
            | "post_symmetry_centre_y"
            | "post_symmetry_rotation"
            | "zbuffer_scale"
            | "zbuffer_bias"
            | "zbuffer_shift" => {
                finite(v, k)?;
            }
            _ => return Err(format!("unsupported subflame root attribute: {k}")),
        }
    }
    Ok(())
}

fn parse_subflame_xml(raw_hex: &str, budget: &mut SubFlameBudget) -> Result<SubFlamePlan, String> {
    if raw_hex.is_empty() {
        return Err("subflame_wf requires non-empty inline subflame_wf_flame XML".into());
    }
    if !raw_hex.len().is_multiple_of(2) || !raw_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid subflame_wf_flame hex".into());
    }
    let byte_len = raw_hex.len() / 2;
    if byte_len > MAX_SUBFLAME_XML_BYTES {
        return Err("subflame_wf_flame exceeds maximum XML size".into());
    }
    if budget.depth >= MAX_SUBFLAME_DEPTH {
        return Err("subflame_wf exceeds maximum recursion depth".into());
    }
    if budget.nodes >= MAX_SUBFLAME_NODES {
        return Err("subflame_wf exceeds maximum subflame node budget".into());
    }
    if budget.total_xml_bytes.saturating_add(byte_len) > MAX_TOTAL_SUBFLAME_XML_BYTES {
        return Err("subflame_wf exceeds total subflame XML budget".into());
    }
    budget.nodes += 1;
    budget.total_xml_bytes += byte_len;

    let mut bytes = Vec::with_capacity(byte_len);
    for chunk in raw_hex.as_bytes().as_chunks::<2>().0 {
        let hex_val = |b: u8| match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => unreachable!(),
        };
        bytes.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
    }
    let xml =
        String::from_utf8(bytes).map_err(|_| "non-UTF-8 subflame_wf_flame XML".to_string())?;
    let normalized =
        normalize_indexed_attrs(&xml).map_err(|e| format!("invalid subflame_wf_flame XML: {e}"))?;
    let doc =
        Document::parse(&normalized).map_err(|e| format!("invalid subflame_wf_flame XML: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "flame" {
        return Err("subflame_wf_flame must contain a single flame element".into());
    }
    if !canonical_solid_xml(root) {
        return Err("subflame_wf_flame requires canonical double-quoted XML".into());
    }
    validate_subflame_root_attrs(root)?;
    let mut preserve_z = match root.attribute("preserve_z") {
        None | Some("0") => false,
        Some("1") => true,
        Some(_) => return Err("unsupported subflame preserve_z".into()),
    };
    if let Some(nl) = root.attribute("new_linear") {
        preserve_z = match nl {
            "0" => false,
            "1" => true,
            _ => return Err("unsupported subflame new_linear".into()),
        };
    }
    budget.depth += 1;
    let mut sub_aa_amount = 0.25;
    let mut sub_aa_radius = 0.5;
    let parsed = read_layer_inner(
        root,
        1.0,
        1.0,
        true,
        budget,
        &mut sub_aa_amount,
        &mut sub_aa_radius,
    );
    budget.depth -= 1;
    let layer = parsed?;
    Ok(SubFlamePlan {
        preserve_z,
        smooth_gradient: layer.smooth_gradient,
        palette: layer.palette,
        transforms: layer.transforms,
        final_transforms: layer.final_transforms,
    })
}

fn parse_weighting_field(
    c: Element<'_, '_>,
    variations: &[Variation],
) -> Result<Option<crate::weighting_field::WeightingField>, String> {
    use crate::weighting_field::{
        CellularDistance, CellularReturn, FractalKind, FractalParams, NoiseKind, WeightingField,
        WeightingFieldInput,
    };

    let Some(wtype) = c.attribute("wfield_type") else {
        return Ok(None);
    };
    if wtype == "NONE" {
        return Ok(None);
    }
    if wtype == "IMAGE_MAP" {
        return Err("unsupported weighting field type: IMAGE_MAP".into());
    }
    let input = match c.attribute("wfield_input") {
        None | Some("AFFINE") => WeightingFieldInput::Affine,
        Some("POSITION") => WeightingFieldInput::Position,
        Some(other) => return Err(format!("unsupported weighting field input: {other}")),
    };
    let integer = |key, default| -> Result<i32, String> {
        c.attribute(key).map_or(Ok(default), |v| {
            v.parse::<i32>().map_err(|_| format!("invalid {key}"))
        })
    };
    let seed = integer("wfield_noise_seed", 1337)?;
    let frequency = number(c, "wfield_noise_frequency", 1.0)?;
    let frequency_f32 = frequency as f32;
    if !frequency_f32.is_finite() {
        return Err("weighting noise frequency must fit Java float".into());
    }

    let parse_fractal = || -> Result<FractalParams, String> {
        let kind = match c.attribute("wfield_fract_noise_fract_type") {
            None | Some("FBM") => FractalKind::Fbm,
            Some("BILLOW") => FractalKind::Billow,
            Some("RIGID_MULTI") => FractalKind::RigidMulti,
            Some(other) => {
                return Err(format!("unsupported weighting field fractal type: {other}"))
            }
        };
        let octaves = integer("wfield_fract_noise_octaves", 3)?;
        if !(1..=32).contains(&octaves) {
            return Err(format!("unsupported weighting field octaves: {octaves}"));
        }
        let gain = number(c, "wfield_fract_noise_gain", 0.5)? as f32;
        let lacunarity = number(c, "wfield_fract_noise_lacunarity", 2.0)? as f32;
        if !gain.is_finite() || !lacunarity.is_finite() {
            return Err("weighting fractal gain/lacunarity must fit Java float".into());
        }
        Ok(FractalParams::new(kind, octaves, gain, lacunarity))
    };

    let noise = match wtype {
        "VALUE_NOISE" => NoiseKind::Value,
        "VALUE_FRACTAL_NOISE" => NoiseKind::ValueFractal(parse_fractal()?),
        "PERLIN_NOISE" => NoiseKind::Perlin,
        "PERLIN_FRACTAL_NOISE" => NoiseKind::PerlinFractal(parse_fractal()?),
        "SIMPLEX_NOISE" => NoiseKind::Simplex,
        "SIMPLEX_FRACTAL_NOISE" => NoiseKind::SimplexFractal(parse_fractal()?),
        "CUBIC_NOISE" => NoiseKind::Cubic,
        "CUBIC_FRACTAL_NOISE" => NoiseKind::CubicFractal(parse_fractal()?),
        "CELLULAR_NOISE" => {
            let distance = match c.attribute("wfield_cell_noise_dist_function") {
                None | Some("EUCLIDIAN") => CellularDistance::Euclidian,
                Some("MANHATTAN") => CellularDistance::Manhattan,
                Some("NATURAL") => CellularDistance::Natural,
                Some(other) => {
                    return Err(format!(
                        "unsupported weighting field cellular distance function: {other}"
                    ))
                }
            };
            let ret = match c.attribute("wfield_cell_noise_return_type") {
                None | Some("DISTANCE2") => CellularReturn::Distance2,
                Some("CELL_VALUE") => CellularReturn::CellValue,
                Some("DISTANCE") => CellularReturn::Distance,
                Some("DISTANCE_ADD") => CellularReturn::DistanceAdd,
                Some("DISTANCE_SUB") => CellularReturn::DistanceSub,
                Some("DISTANCE_MUL") => CellularReturn::DistanceMul,
                Some("DISTANCE_DIV") => CellularReturn::DistanceDiv,
                Some(other) => {
                    return Err(format!(
                        "unsupported weighting field cellular return type: {other}"
                    ))
                }
            };
            NoiseKind::Cellular { distance, ret }
        }
        "WHITE_NOISE" => NoiseKind::WhiteNoise,
        other => return Err(format!("unsupported weighting field type: {other}")),
    };

    let var_amount_intensity = number(c, "wfield_var_amount_intensity", 0.0)?;
    let color_intensity = number(c, "wfield_color_intensity", 0.0)?;
    let jitter_intensity = number(c, "wfield_jitter_intensity", 0.0)?;
    // Java's Variation.addWeightingFieldParam gates per-variation param modulation on
    // VariationFuncList.isValidVariationForWeightingFields (backed by variation_costs.txt).
    // Admit verified eclipse.shift (deduplicating across slots 1..=3, first match wins) and
    // fail closed on other active non-empty parameter targets rather than guessing cost eligibility.
    let mut eclipse_shift_intensity = 0.0;
    for (ikey, vkey, pkey) in [
        (
            "wfield_var_param1_intensity",
            "wfield_var_param1_var_name",
            "wfield_var_param1_param_name",
        ),
        (
            "wfield_var_param2_intensity",
            "wfield_var_param2_var_name",
            "wfield_var_param2_param_name",
        ),
        (
            "wfield_var_param3_intensity",
            "wfield_var_param3_var_name",
            "wfield_var_param3_param_name",
        ),
    ] {
        let intensity = number(c, ikey, 0.0)?;
        let var_name = c.attribute(vkey).unwrap_or("");
        let param_name = c.attribute(pkey).unwrap_or("");
        if intensity.abs() > 1e-8 && !var_name.is_empty() {
            if var_name == "eclipse"
                && param_name == "shift"
                && variations
                    .iter()
                    .any(|v| matches!(v.kind, VariationKind::Eclipse { .. }))
            {
                if eclipse_shift_intensity == 0.0 {
                    eclipse_shift_intensity = intensity;
                }
            } else {
                return Err(format!(
                    "unsupported active weighting field parameter target: {var_name}.{param_name}"
                ));
            }
        }
    }

    if var_amount_intensity.abs() <= 1e-8
        && color_intensity.abs() <= 1e-8
        && jitter_intensity.abs() <= 1e-8
        && eclipse_shift_intensity.abs() <= 1e-8
    {
        return Ok(None);
    }

    Ok(Some(WeightingField {
        input,
        noise,
        seed,
        frequency: frequency_f32,
        var_amount_intensity,
        color_intensity,
        jitter_intensity,
        eclipse_shift_intensity,
    }))
}

fn read_layer_inner(
    n: Element<'_, '_>,
    weight: f64,
    density: f64,
    allow_solid_focus: bool,
    budget: &mut SubFlameBudget,
    flame_aa_amount: &mut f64,
    flame_aa_radius: &mut f64,
) -> Result<Layer, String> {
    let in_subflame = budget.depth > 0;
    let is_solid_root = is_supported_solid_root(n, allow_solid_focus);
    let shadow_free_solid = in_subflame || !allow_solid_focus || is_solid_root;
    let canonical_solid = std::cell::OnceCell::new();
    let is_canonical_root = || *canonical_solid.get_or_init(|| canonical_solid_xml(n));
    let mut transforms = Vec::new();
    let mut final_transforms = Vec::new();
    let mut finals = Vec::new();
    let mut background_transforms = Vec::new();
    let mut palette = None;
    let mut color_entries = [[0u8; 3]; 256];
    let mut has_color_entry = false;
    let mut prev_color_end: Option<usize> = None;
    let mut xforms = Vec::new();
    for c in child_elements(n)? {
        match c.tag_name().name() {
            "xform" => xforms.push(c),
            "finalxform" => finals.push(c),
            "bgxform" if !in_subflame => background_transforms.push(read_background_transform(c)?),
            "palette" if palette.is_none() => palette = Some(read_palette(c)?),
            "color" => {
                if prev_color_end == Some(c.range().start) {
                    return Err("adjacent color elements without separator are unsupported".into());
                }
                let (idx, rgb) = read_color_entry(c)?;
                prev_color_end = Some(c.range().end);
                color_entries[idx] = rgb;
                has_color_entry = true;
            }
            name => return Err(format!("unsupported or duplicate flame child: {name}")),
        }
    }
    if palette.is_none() && has_color_entry {
        palette = Some(color_entries);
    }
    if !(1..=64).contains(&xforms.len()) {
        return Err("expected 1..=64 xforms".into());
    }
    if finals.len() > 64 {
        return Err("expected at most 64 finalxforms".into());
    }
    for (c, is_final) in xforms
        .iter()
        .map(|&c| (c, false))
        .chain(finals.into_iter().map(|c| (c, true)))
    {
        // Enforce the per-transform variation cap before attribute validation to avoid
        // quadratic work on adversarial multi-instance indexed inputs.
        let mut indexed_var_count = 0usize;
        for a in c.attributes() {
            if let Some((prefix, _)) = strip_index(a.name()).1 {
                if a.name() == prefix {
                    indexed_var_count += 1;
                    if indexed_var_count > 128 {
                        return Err("transform exceeds maximum supported variation count".into());
                    }
                }
            }
        }
        let canonical_tag = std::cell::OnceCell::new();
        let is_canonical_tag = || *canonical_tag.get_or_init(|| canonical_opening_tag(c));
        // Legacy JWildfire Flam3Reader/JWFFlameReader parse all ordinary xforms before
        // final xforms and update flame antialias settings whenever value > 0.
        if let Some(raw) = c.attribute("antialias_amount") {
            if !is_canonical_tag() {
                return Err(
                    "xform antialias_amount requires canonical double-quoted attributes".into(),
                );
            }
            let v = finite(raw, "antialias_amount")?;
            if v > 0.0 {
                *flame_aa_amount = v;
            }
        }
        if let Some(raw) = c.attribute("antialias_radius") {
            if !is_canonical_tag() {
                return Err(
                    "xform antialias_radius requires canonical double-quoted attributes".into(),
                );
            }
            let v = finite(raw, "antialias_radius")?;
            if v > 0.0 {
                *flame_aa_radius = v;
            }
        }
        let canonical_xform = std::cell::OnceCell::new();
        let is_canonical_solid = || {
            if in_subflame {
                true
            } else if is_solid_root {
                is_canonical_root()
            } else {
                *canonical_xform.get_or_init(|| canonical_elem_attrs(c))
            }
        };
        let variation_attrs::XformHeader {
            color_mods,
            chaos,
            weight,
            color,
            symmetry,
            color_type,
            affine,
            affine_yz_zx,
            post,
        } = variation_attrs::validate_xform_variation_attrs(
            c,
            is_final,
            in_subflame,
            allow_solid_focus,
            shadow_free_solid,
            xforms.len(),
            &is_canonical_solid,
            &is_canonical_tag,
        )?;
        let variation_parse::ParsedVariations {
            variations,
            priority_overrides,
            plot_formulas,
            subflames,
            glitchy2,
            pre_stabilize_tables,
        } = variation_parse::parse_xform_variations(
            c,
            is_final,
            shadow_free_solid,
            &is_canonical_solid,
            &is_canonical_tag,
            budget,
        )?;
        if variations
            .iter()
            .any(|v| matches!(v.kind, VariationKind::MobiusDragon { .. }))
            && variations.iter().filter(|v| v.kind.is_ordinary()).count() != 1
        {
            return Err(
                "mobius_dragon_3D must be the sole ordinary variation on its transform".into(),
            );
        }
        if variations
            .iter()
            .filter(|v| matches!(v.kind, VariationKind::PrePostCirclize { .. }))
            .count()
            > 1
        {
            return Err(
                "multiple prepost_circlize variations on one transform are unsupported".into(),
            );
        }
        let canonical_zero_weight = || {
            let canonical_chaos = c.attribute("chaos").is_none_or(|raw| {
                !raw.is_empty()
                    && !raw.starts_with(' ')
                    && !raw.ends_with(' ')
                    && !raw.contains("  ")
                    && raw.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            });
            is_canonical_solid() && canonical_chaos
        };
        let final_only_circlize = is_final
            && variations.iter().any(|v| {
                matches!(v.kind, VariationKind::PrePostCirclize { .. }) && v.amount != 0.0
            });
        let has_any_variation = !variations.is_empty();
        let allow_non_ordinary_xform = has_any_variation
            && is_canonical_solid()
            && is_canonical_tag()
            && canonical_zero_weight();
        if weight < 0.
            || !(0.0..=1.0).contains(&color)
            || !(-1.0..=1.0).contains(&symmetry)
            || (!final_only_circlize
                && !allow_non_ordinary_xform
                && variations
                    .iter()
                    .all(|v| v.amount == 0.0 || !v.kind.is_ordinary()))
        {
            return Err("invalid xform weight, color or variation amounts".into());
        }
        let target = if is_final {
            &mut final_transforms
        } else {
            &mut transforms
        };
        let opacity = number(c, "opacity", 1.0)?;
        let draw_mode = if opacity.abs() <= 1e-8 {
            DrawMode::Hidden
        } else if (opacity - 1.0).abs() > 1e-8 {
            DrawMode::Stochastic(opacity)
        } else {
            DrawMode::Normal
        };
        let weighting_field = parse_weighting_field(c, &variations)?;
        target.push(Transform {
            draw_mode,
            color_type,
            weight,
            chaos,
            color,
            symmetry,
            affine,
            affine_yz_zx,
            post,
            variations,
            weighting_field,
            attractor: c
                .attribute("sattractor3D")
                .map(|_| read_attractor(c))
                .transpose()?,
            plot_formulas,
            color_mods,
            subflames,
            glitchy2,
            priority_overrides,
            pre_stabilize_tables,
        });
    }
    let total = transforms.iter().map(|t| t.weight).sum::<f64>();
    if total <= 0. || !total.is_finite() {
        return Err("invalid total xform weight".into());
    }
    // Include the 42-step warm-up triggered on nonfinite recovery (42 + 1 normal, or 42 + 1000
    // when any transform in the sub-flame is Hidden or Stochastic).
    fn subflame_step_multiplier(sf: &SubFlamePlan) -> usize {
        if sf
            .transforms
            .iter()
            .any(|t| !matches!(t.draw_mode, DrawMode::Normal))
        {
            1_042
        } else {
            43
        }
    }
    fn subflame_reinit_fanout(sf: &SubFlamePlan) -> usize {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0usize, |acc, child| {
                acc.saturating_add(subflame_reinit_fanout(child))
            });
        let warmup =
            42usize.saturating_mul(sf.transforms.iter().map(step_fanout).max().unwrap_or(1));
        child_reinit.saturating_add(warmup)
    }
    fn step_fanout(t: &Transform) -> usize {
        t.subflames.iter().fold(1usize, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0usize, |a, child| {
                    a.saturating_add(subflame_reinit_fanout(child))
                });
            let inner_ord = sf.transforms.iter().map(step_fanout).max().unwrap_or(1);
            let inner_fin = sf
                .final_transforms
                .iter()
                .map(step_fanout)
                .fold(0usize, usize::saturating_add);
            let inner = child_reinit
                .saturating_add(subflame_step_multiplier(sf).saturating_mul(inner_ord))
                .saturating_add(inner_fin);
            acc.saturating_add(inner)
        })
    }
    let worst_ordinary_fanout = transforms.iter().map(step_fanout).max().unwrap_or(1);
    let total_final_fanout = final_transforms
        .iter()
        .map(step_fanout)
        .fold(0usize, usize::saturating_add);
    let max_subflame_fanout = worst_ordinary_fanout.saturating_add(total_final_fanout);
    if max_subflame_fanout > MAX_SUBFLAME_STEP_FANOUT {
        return Err("unsupported scene subflame_wf step fanout budget".into());
    }
    fn subflame_reinit_escape(sf: &SubFlamePlan) -> i64 {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0i64, |acc, child| {
                acc.saturating_add(subflame_reinit_escape(child))
            });
        let warmup = 42i64.saturating_mul(sf.transforms.iter().map(escape_work).max().unwrap_or(0));
        child_reinit.saturating_add(warmup)
    }
    fn escape_work(t: &Transform) -> i64 {
        let local = t
            .variations
            .iter()
            .map(|v| match v.kind {
                VariationKind::EscapeFract(ef) => {
                    let factor = match ef.kind {
                        EscapeFractKind::Julia { power, .. } => i64::from(power),
                        EscapeFractKind::Dragon { .. }
                        | EscapeFractKind::Pearls { .. }
                        | EscapeFractKind::Salamander { .. } => 1,
                    };
                    factor
                        .saturating_mul(i64::from(ef.max_iter))
                        .saturating_mul(i64::from(ef.max_clip_iter.max(1)))
                }
                VariationKind::Mandelbox2D(m) => i64::from(m.iterations.max(0)),
                VariationKind::PostAsurfCrop(a) => i64::from(a.iterations.max(0)),
                VariationKind::PostBulbTorusCrop(b) => i64::from(b.iterations.max(0)),
                VariationKind::ChaosCubes(c) => i64::from(c.depth.max(0)),
                _ => 0,
            })
            .fold(0i64, i64::saturating_add);
        let nested = t.subflames.iter().fold(0i64, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0i64, |a, child| {
                    a.saturating_add(subflame_reinit_escape(child))
                });
            let mult = subflame_step_multiplier(sf) as i64;
            let ord = sf
                .transforms
                .iter()
                .map(escape_work)
                .max()
                .unwrap_or(0)
                .saturating_mul(mult);
            let fin = sf
                .final_transforms
                .iter()
                .map(escape_work)
                .fold(0i64, i64::saturating_add);
            acc.saturating_add(child_reinit.saturating_add(ord).saturating_add(fin))
        });
        local.saturating_add(nested)
    }
    let worst_ordinary_escape = transforms.iter().map(escape_work).max().unwrap_or(0);
    let total_final_escape = final_transforms
        .iter()
        .map(escape_work)
        .fold(0i64, i64::saturating_add);
    if worst_ordinary_escape.saturating_add(total_final_escape) > 100_000 {
        return Err("unsupported scene escape fractal iteration budget".into());
    }
    fn count_brownian_segments(t: &Transform) -> usize {
        let local = t.variations.iter().fold(0usize, |acc, v| match v.kind {
            VariationKind::BrownianJs { level, .. } => {
                acc.saturating_add(1usize << level.clamp(1, 15))
            }
            _ => acc,
        });
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| {
                    a.saturating_add(count_brownian_segments(sub_t))
                })
        });
        local.saturating_add(nested)
    }
    let brownian_segments = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| {
            acc.saturating_add(count_brownian_segments(t))
        });
    if brownian_segments > 65_536 {
        return Err("unsupported scene brownian_js segment budget".into());
    }
    fn count_subdiv_faces(t: &Transform) -> usize {
        let local = t.variations.iter().fold(0usize, |acc, v| match v.kind {
            VariationKind::ObjMeshPrimitiveWf {
                primitive,
                subdiv_level,
                ..
            } if subdiv_level > 0 => {
                let raw = crate::obj_mesh::primitive_raw_face_count(primitive)
                    .ok()
                    .flatten()
                    .unwrap_or(12);
                let factor = 1_usize << (2 * subdiv_level.clamp(0, 6) as u32);
                acc.saturating_add(raw.saturating_mul(factor))
            }
            _ => acc,
        });
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| a.saturating_add(count_subdiv_faces(sub_t)))
        });
        local.saturating_add(nested)
    }
    let subdivided_primitive_faces = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| acc.saturating_add(count_subdiv_faces(t)));
    if subdivided_primitive_faces > crate::obj_mesh::MAX_SCENE_SUBDIV_FACES {
        return Err("unsupported scene obj_mesh_primitive_wf subdivided face budget".into());
    }
    const MAX_VARIATIONS_PER_TRANSFORM: usize = 128;
    const MAX_VARIATIONS_PER_SCENE: usize = 2048;
    const MAX_CRACKLE_PER_SCENE: usize = 16;
    const MAX_POINT_SYMMETRY_PER_SCENE: usize = 32;
    fn check_variation_budgets(
        t: &Transform,
        total_vars: &mut usize,
        crackle_count: &mut usize,
        point_sym_count: &mut usize,
        grid3d_spread_count: &mut usize,
    ) -> Result<(), String> {
        if t.variations.len() > MAX_VARIATIONS_PER_TRANSFORM {
            return Err("transform exceeds maximum supported variation count".into());
        }
        *total_vars = total_vars.saturating_add(t.variations.len());
        if *total_vars > MAX_VARIATIONS_PER_SCENE {
            return Err("scene exceeds maximum supported variation count".into());
        }
        for v in &t.variations {
            match v.kind {
                VariationKind::Crackle { .. } | VariationKind::DcCrackleWf { .. } => {
                    *crackle_count += 1;
                    if *crackle_count > MAX_CRACKLE_PER_SCENE {
                        return Err(
                            "scene exceeds maximum supported crackle variation count".into()
                        );
                    }
                }
                VariationKind::PostPointSymmetry { .. } => {
                    *point_sym_count += 1;
                    if *point_sym_count > MAX_POINT_SYMMETRY_PER_SCENE {
                        return Err(
                            "scene exceeds maximum supported post_point_symmetry_wf variation count"
                                .into(),
                        );
                    }
                }
                VariationKind::Grid3DWf(g) | VariationKind::PostGrid3DWf(g) if g.has_spread() => {
                    *grid3d_spread_count += 1;
                    if *grid3d_spread_count > 1 {
                        return Err(
                            "unsupported multiple grid3d_wf variations with nonzero spread".into(),
                        );
                    }
                }
                _ => {}
            }
        }
        for sf in &t.subflames {
            for sub_t in sf.transforms.iter().chain(sf.final_transforms.iter()) {
                check_variation_budgets(
                    sub_t,
                    total_vars,
                    crackle_count,
                    point_sym_count,
                    grid3d_spread_count,
                )?;
            }
        }
        Ok(())
    }
    let mut total_vars = 0usize;
    let mut crackle_count = 0usize;
    let mut point_sym_count = 0usize;
    let mut grid3d_spread_count = 0usize;
    for t in transforms.iter().chain(final_transforms.iter()) {
        check_variation_budgets(
            t,
            &mut total_vars,
            &mut crackle_count,
            &mut point_sym_count,
            &mut grid3d_spread_count,
        )?;
    }
    fn count_subflame_retained_faces(t: &Transform, inside_subflame: bool) -> usize {
        let local = if inside_subflame {
            t.variations.iter().fold(0usize, |acc, v| match v.kind {
                VariationKind::ObjMeshPrimitiveWf {
                    primitive,
                    subdiv_level,
                    ..
                } => {
                    let raw = crate::obj_mesh::primitive_raw_face_count(primitive)
                        .ok()
                        .flatten()
                        .unwrap_or(12);
                    let factor = 1_usize << (2 * subdiv_level.clamp(0, 6) as u32);
                    acc.saturating_add(raw.saturating_mul(factor))
                }
                VariationKind::ObjMeshWf { .. } => acc.saturating_add(12),
                VariationKind::StrangeAttractor => {
                    acc.saturating_add(SUBFLAME_ATTRACTOR_FACE_WEIGHT)
                }
                _ => acc,
            })
        } else {
            0
        };
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            sf.transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .fold(acc, |a, sub_t| {
                    a.saturating_add(count_subflame_retained_faces(sub_t, true))
                })
        });
        local.saturating_add(nested)
    }
    let subflame_retained_faces = transforms
        .iter()
        .chain(final_transforms.iter())
        .fold(0usize, |acc, t| {
            acc.saturating_add(count_subflame_retained_faces(t, in_subflame))
        });
    if subflame_retained_faces > crate::obj_mesh::MAX_SCENE_SUBDIV_FACES {
        return Err("unsupported scene subflame_wf retained mesh face budget".into());
    }
    fn count_smooth_work(t: &Transform) -> Result<usize, String> {
        let mut total =
            t.variations
                .iter()
                .try_fold(0usize, |acc, v| -> Result<usize, String> {
                    match v.kind {
                        VariationKind::ObjMeshPrimitiveWf {
                            primitive,
                            subdiv_level,
                            subdiv_smooth_passes,
                            ..
                        } => Ok(
                            acc.saturating_add(crate::obj_mesh::primitive_smooth_face_passes(
                                primitive,
                                subdiv_level,
                                subdiv_smooth_passes,
                            )?),
                        ),
                        _ => Ok(acc),
                    }
                })?;
        for sf in &t.subflames {
            for sub_t in sf.transforms.iter().chain(sf.final_transforms.iter()) {
                total = total.saturating_add(count_smooth_work(sub_t)?);
            }
        }
        Ok(total)
    }
    let primitive_smooth_work = transforms
        .iter()
        .chain(final_transforms.iter())
        .try_fold(0usize, |acc, t| {
            Ok::<_, String>(acc.saturating_add(count_smooth_work(t)?))
        })?;
    if primitive_smooth_work > crate::obj_mesh::MAX_SCENE_SMOOTH_FACE_PASSES {
        return Err("unsupported scene obj_mesh_primitive_wf smoothing budget".into());
    }
    fn subflame_reinit_plot_ops(sf: &SubFlamePlan) -> usize {
        let child_reinit = sf
            .transforms
            .iter()
            .chain(sf.final_transforms.iter())
            .flat_map(|sub_t| sub_t.subflames.iter())
            .fold(0usize, |acc, child| {
                acc.saturating_add(subflame_reinit_plot_ops(child))
            });
        let warmup = 42usize.saturating_mul(sf.transforms.iter().map(plot_ops).max().unwrap_or(0));
        child_reinit.saturating_add(warmup)
    }
    fn plot_ops(t: &Transform) -> usize {
        let local = t
            .plot_formulas
            .iter()
            .fold(0usize, |acc, f| acc.saturating_add(f.op_count()));
        let nested = t.subflames.iter().fold(0usize, |acc, sf| {
            let child_reinit = sf
                .transforms
                .iter()
                .chain(sf.final_transforms.iter())
                .flat_map(|sub_t| sub_t.subflames.iter())
                .fold(0usize, |a, child| {
                    a.saturating_add(subflame_reinit_plot_ops(child))
                });
            let mult = subflame_step_multiplier(sf);
            let ord = sf
                .transforms
                .iter()
                .map(plot_ops)
                .max()
                .unwrap_or(0)
                .saturating_mul(mult);
            let fin = sf
                .final_transforms
                .iter()
                .map(plot_ops)
                .fold(0usize, usize::saturating_add);
            acc.saturating_add(child_reinit.saturating_add(ord).saturating_add(fin))
        });
        local.saturating_add(nested)
    }
    let worst_ordinary_plot_ops = transforms.iter().map(plot_ops).max().unwrap_or(0);
    let total_final_plot_ops = final_transforms
        .iter()
        .map(plot_ops)
        .fold(0usize, usize::saturating_add);
    if worst_ordinary_plot_ops.saturating_add(total_final_plot_ops)
        > crate::formula::MAX_SCENE_PLOT_OPS
    {
        return Err("unsupported scene plot formula operation budget".into());
    }
    for (index, transform) in transforms.iter().enumerate() {
        if let Some(row) = &transform.chaos {
            let outgoing = transforms
                .iter()
                .zip(row)
                .map(|(target, multiplier)| target.weight * multiplier)
                .sum::<f64>();
            if !outgoing.is_finite() || (!in_subflame && allow_solid_focus && outgoing == 0.0) {
                return Err(format!(
                    "unsupported chaos row {index}: nonfinite weight or null solid transition"
                ));
            }
        }
    }
    let fallback_gradient_map = if let Some(path) = (!in_subflame)
        .then(|| n.attribute("gradient_map"))
        .flatten()
    {
        // On Linux a Windows absolute path without forward slashes is a single
        // relative filename. Do not silently substitute for a present resource.
        let bytes = path.as_bytes();
        let windows_path = matches!(bytes, [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
            && !path.contains('/');
        if !windows_path
            || !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(
                "unsupported gradient map resource (expected a missing Windows path)".into(),
            );
        }
        if !final_transforms.is_empty()
            || !background_transforms.is_empty()
            || transforms.iter().any(|t| {
                !matches!(
                    t.color_type,
                    ColorType::Diffusion | ColorType::Distance | ColorType::Cyclic
                )
            })
        {
            return Err("unsupported transform layout for fallback gradient map".into());
        }
        Some(FallbackGradientMap {
            offset: [
                number(n, "gradient_map_hoffset", 0.0)?,
                number(n, "gradient_map_voffset", 0.0)?,
            ],
            scale: [
                number(n, "gradient_map_hscale", 1.0)?,
                number(n, "gradient_map_vscale", 1.0)?,
            ],
            local_add: number(n, "gradient_map_lcolor_add", 0.8)?,
            local_scale: number(n, "gradient_map_lcolor_scale", 0.2)?,
        })
    } else {
        None
    };
    Ok(Layer {
        weight,
        density,
        smooth_gradient: match n.attribute("smooth_gradient") {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => return Err("expected smooth_gradient 0 or 1".into()),
        },
        fallback_gradient_map,
        transforms,
        final_transforms,
        background_transforms,
        max_subflame_fanout,
        palette: if in_subflame {
            palette.unwrap_or([[0; 3]; 256])
        } else {
            palette.ok_or("missing palette")?
        },
    })
}
fn read_background_transform(n: Element<'_, '_>) -> Result<BackgroundTransform, String> {
    allowed_with(
        n,
        &[
            "weight",
            "color_type",
            "color",
            "symmetry",
            "material",
            "material_speed",
            "mod_gamma",
            "mod_gamma_speed",
            "mod_contrast",
            "mod_contrast_speed",
            "mod_saturation",
            "mod_saturation_speed",
            "mod_hue",
            "mod_hue_speed",
            "coefs",
            "swirl3D_wf",
            "swirl3D_wf_n",
            "swirl3D_wf_fx_priority",
            "dc_spacefold",
            "dc_spacefold_fx_priority",
            "dc_spacefold_randomize",
            "dc_spacefold_time",
            "dc_spacefold_zoom",
            "dc_spacefold_ColorOnly",
            "dc_spacefold_Gradient",
            "dc_spacefold_scale_z",
            "dc_spacefold_offset_z",
            "dc_spacefold_reset_z",
            "waves22",
            "waves22_fx_priority",
        ],
        |key, value| {
            Ok(WAVES22_PARAMS.contains(&key)
                || (n.attribute("wfield_type") == Some("CELLULAR_NOISE")
                    && match key {
                        "wfield_type"
                        | "wfield_var_amount_intensity"
                        | "wfield_noise_seed"
                        | "wfield_noise_frequency" => true,
                        "wfield_input" => value == "AFFINE",
                        "wfield_cell_noise_return_type" => value == "DISTANCE2",
                        "wfield_cell_noise_dist_function" => value == "EUCLIDIAN",
                        "wfield_color_intensity"
                        | "wfield_jitter_intensity"
                        | "wfield_var_param1_intensity"
                        | "wfield_var_param2_intensity"
                        | "wfield_var_param3_intensity" => finite(value, key)? == 0.0,
                        _ => false,
                    }))
        },
    )
    .map_err(|error| format!("unsupported bgxform: {error}"))?;
    if n.children().any(|child| child.is_element())
        || !matches!(n.attribute("color_type"), Some("DIFFUSION" | "NONE"))
    {
        return Err("unsupported bgxform variation, color mode or priority".into());
    }
    for key in [
        "color",
        "symmetry",
        "material",
        "material_speed",
        "mod_gamma",
        "mod_gamma_speed",
        "mod_contrast",
        "mod_contrast_speed",
        "mod_saturation",
        "mod_saturation_speed",
        "mod_hue",
        "mod_hue_speed",
    ] {
        let value = number(n, key, 0.0)?;
        if !matches!(key, "color" | "symmetry") && value != 0.0 {
            return Err(format!("unsupported bgxform {key}"));
        }
    }
    let weight = finite(&required(n, "weight")?, "weight")?;
    if !(0.0..=4.0).contains(&weight) || weight == 0.0 {
        return Err("unsupported bgxform weight (expected 0 < weight <= 4)".into());
    }
    let pre_waves = if let Some(value) = n.attribute("waves22") {
        if n.attribute("waves22_fx_priority") != Some("-1") {
            return Err("unsupported bgxform waves22 priority (expected -1)".into());
        }
        Some((finite(value, "waves22")?, read_waves22(n)?))
    } else {
        if n.attribute("waves22_fx_priority").is_some()
            || WAVES22_PARAMS.iter().any(|key| n.attribute(*key).is_some())
        {
            return Err("bgxform waves22 parameters require waves22".into());
        }
        None
    };
    let cellular_amount = if n.attribute("wfield_type").is_some() {
        if pre_waves.is_none()
            || n.attribute("wfield_input") != Some("AFFINE")
            || n.attribute("wfield_cell_noise_return_type") != Some("DISTANCE2")
            || n.attribute("wfield_cell_noise_dist_function") != Some("EUCLIDIAN")
        {
            return Err(
                "background cellular amount requires affine Euclidean DISTANCE2 and pre Waves22"
                    .into(),
            );
        }
        let intensity = number(n, "wfield_var_amount_intensity", 0.0)?;
        let frequency = number(n, "wfield_noise_frequency", 1.0)?;
        if !(0.0..=1024.0).contains(&frequency) || intensity.abs() > 4.0 {
            return Err("unsupported background cellular frequency or intensity".into());
        }
        let seed = n
            .attribute("wfield_noise_seed")
            .unwrap_or("1337")
            .parse()
            .map_err(|_| "invalid background cellular seed")?;
        (intensity.abs() > 1e-8).then_some((intensity, seed, frequency))
    } else {
        None
    };
    let pigment = if let Some(amount) = n.attribute("dc_spacefold") {
        let time = finite(&required(n, "dc_spacefold_time")?, "dc_spacefold_time")?;
        let zoom = number(n, "dc_spacefold_zoom", 2.5)?;
        let _seed = number(n, "dc_spacefold_randomize", 1000.0)?;
        if ["swirl3D_wf", "swirl3D_wf_n", "swirl3D_wf_fx_priority"]
            .iter()
            .any(|key| n.attribute(*key).is_some())
            || pre_waves.is_none()
            || finite(amount, "dc_spacefold")? == 0.0
            || number(n, "dc_spacefold_fx_priority", 0.0)? != 0.0
            || !matches!(number(n, "dc_spacefold_ColorOnly", 0.0)?, 0.0 | 1.0)
            || number(n, "dc_spacefold_Gradient", 0.0)? != 1.0
            || number(n, "dc_spacefold_scale_z", 0.0)? != 0.0
            || number(n, "dc_spacefold_offset_z", 0.0)? != 0.0
            || number(n, "dc_spacefold_reset_z", 1.0)? != 1.0
            || time.abs() > 10000.0
            || !(0.0..=16.0).contains(&zoom)
        {
            return Err("unsupported bgxform dc_spacefold parameters".into());
        }
        BackgroundPigment::Spacefold {
            sin: crate::fast_sin::sin(time / 30.0),
            cos: crate::fast_sin::cos(time / 30.0),
            zoom,
        }
    } else {
        if n.attributes()
            .any(|a| a.name().starts_with("dc_spacefold_"))
            || number(n, "swirl3D_wf_fx_priority", 0.0)? != 0.0
            || finite(&required(n, "swirl3D_wf")?, "swirl3D_wf")? == 0.0
        {
            return Err("unsupported bgxform variation or priority".into());
        }
        BackgroundPigment::Swirl(number(n, "swirl3D_wf_n", 0.0)? as i32)
    };
    Ok(BackgroundTransform {
        weight,
        pre_waves,
        cellular_amount,
        affine: affine_plane(n, "coefs", true)?,
        pigment,
    })
}

fn read_palette(n: Element<'_, '_>) -> Result<[[u8; 3]; 256], String> {
    allowed(n, &["count", "format"])?;
    if n.attribute("count") != Some("256") || n.attribute("format") != Some("RGB") {
        return Err("expected a 256-entry RGB palette".into());
    }
    let mut hex = Vec::new();
    for child in n.children() {
        if child.is_text() {
            hex.extend(
                child
                    .text()
                    .unwrap_or_default()
                    .bytes()
                    .filter(|b| !b.is_ascii_whitespace()),
            );
        } else if !child.is_comment() {
            return Err("palette must contain only hexadecimal text".into());
        }
    }
    if hex.len() != 256 * 6 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err("palette must have 768 hexadecimal byte values".into());
    }
    let mut palette = [[0; 3]; 256];
    for (channel, pair) in palette.iter_mut().flatten().zip(hex.as_chunks::<2>().0) {
        *channel = u8::from_str_radix(
            std::str::from_utf8(pair).map_err(|_| "invalid palette")?,
            16,
        )
        .map_err(|_| "invalid palette")?;
    }
    Ok(palette)
}

fn read_color_entry(n: Element<'_, '_>) -> Result<(usize, [u8; 3]), String> {
    allowed(n, &["index", "rgb"])?;
    if !canonical_opening_tag(n) || !n.document().input_text()[n.range()].ends_with("/>") {
        return Err(
            "color element requires canonical self-closing double-quoted attributes".into(),
        );
    }
    if n.children()
        .any(|c| c.is_element() || (c.is_text() && !c.text().unwrap_or("").trim().is_empty()))
    {
        return Err("color element must be empty".into());
    }
    let idx = required(n, "index")?
        .parse::<i32>()
        .map_err(|_| "invalid color index")?;
    if !(0..256).contains(&idx) {
        return Err("color index out of range 0..256".into());
    }
    let rgb_raw = required(n, "rgb")?;
    let parts: Vec<&str> = rgb_raw.split(' ').collect();
    if parts.len() != 3 {
        return Err("expected 3 space-separated values for color rgb".into());
    }
    let mut rgb = [0u8; 3];
    for (dst, raw) in rgb.iter_mut().zip(parts) {
        let v = finite(raw, "rgb")?;
        let iv = ftoi(v);
        if !(0..=255).contains(&iv) {
            return Err("color rgb channel out of range 0..=255".into());
        }
        *dst = iv as u8;
    }
    Ok((idx as usize, rgb))
}
