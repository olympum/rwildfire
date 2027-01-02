// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless XML attribute, `chaos` matrix, and `<xform>` element splicing helpers
//! for `FlameDocument`.

use crate::{
    analyze, locate_transform, sanitize_indexed_xform_attrs, DocumentError, FlameDocument, Layout,
    TransformAttr, TransformId, VariationEntry,
};
use roxmltree::{Document, Node};
use std::ops::Range;

/// Reserved `<xform>` attributes that are structural/scalar properties rather than variations.
pub(crate) const RESERVED_XFORM_ATTRS: &[&str] = &[
    "weight",
    "color",
    "symmetry",
    "opacity",
    "coefs",
    "yzCoefs",
    "zxCoefs",
    "post",
    "yzPost",
    "zxPost",
    "chaos",
    "name",
    "plotmode",
    "color_type",
    "material",
    "material_speed",
    "mirror_pre_post_translations",
    "mod_gamma",
    "mod_gamma_speed",
    "mod_contrast",
    "mod_contrast_speed",
    "mod_saturation",
    "mod_saturation_speed",
    "mod_hue",
    "mod_hue_speed",
    "antialias_amount",
    "antialias_radius",
    "xyRotate",
    "yzRotate",
    "zxRotate",
    "xyPostRotate",
    "yzPostRotate",
    "zxPostRotate",
    "var_color",
    "fx_priority",
];

/// Supported variation base names that contain an underscore and could otherwise
/// be mistaken for a parameter of a shorter variation (e.g. `waves2_3D` vs `waves2`).
const KNOWN_UNDERSCORE_VARIATIONS: &[&str] = &[
    "attractor_flow",
    "bi_linear",
    "blur_circle",
    "blur_zoom",
    "brownian_js",
    "bubble_wf",
    "cannabiscurve_wf",
    "checkerboard_wf",
    "cloverleaf_wf",
    "colorscale_wf",
    "coth2_bs",
    "crop_polygon",
    "crop_triangle",
    "crop_vesica",
    "cubicLattice_3D",
    "curl_sp",
    "cut_2ewangtile",
    "cut_alientext",
    "cut_hexdots",
    "cut_tileillusion",
    "cut_wood",
    "dc_bubble",
    "dc_carpet",
    "dc_carpet3D",
    "dc_crackle_wf",
    "dc_cracklep_wf",
    "dc_cube",
    "dc_cylinder",
    "dc_cylinder2",
    "dc_dmodulus",
    "dc_gnarly",
    "dc_kaleidotile",
    "dc_linear",
    "dc_perlin",
    "devil_warp",
    "dinis_surface_wf",
    "epispiral_wf",
    "exp2_bs",
    "exp_multi",
    "flower_db",
    "fract_salamander_wf",
    "gaussian_blur",
    "grid3d_wf",
    "heart_wf",
    "hex_modulus",
    "inflateZ_1",
    "inflateZ_6",
    "jac_cn",
    "jac_sn",
    "lace_js",
    "layered_spiral",
    "log_apo",
    "log_db",
    "log_tile2",
    "loonie_3D",
    "mobius3D_with_inverse",
    "mobius_dragon_3D",
    "obj_mesh_primitive_wf",
    "obj_mesh_wf",
    "parplot2d_wf",
    "phoenix_julia",
    "pixel_flow",
    "plane_wf",
    "pointgrid3d_wf",
    "pointgrid_wf",
    "polarplot3d_wf",
    "popcorn2_3D",
    "post_affine3D",
    "post_asurf_crop",
    "post_axis_symmetry_wf",
    "post_bulbtorus_crop",
    "post_bwraps2",
    "post_circlecrop",
    "post_colorscale_wf",
    "post_crop_polygon",
    "post_curl",
    "post_curl3D",
    "post_dcztransl",
    "post_heat",
    "post_julia3Dq",
    "post_log_tile2",
    "post_mandelbox3d_crop",
    "post_mirror_wf",
    "post_point_crop",
    "post_point_symmetry_wf",
    "post_rblur",
    "post_rotate_x",
    "post_rotate_y",
    "post_smartcrop",
    "post_spherical",
    "post_spin_z",
    "post_trig",
    "post_zscale_wf",
    "post_ztranslate_wf",
    "pow_block",
    "pre_blur",
    "pre_blur3D",
    "pre_boarders2",
    "pre_bwraps2",
    "pre_circlecrop",
    "pre_curl",
    "pre_disc3d",
    "pre_recip",
    "pre_rotate_x",
    "pre_rotate_y",
    "pre_sinusoidal3d",
    "pre_spherical",
    "pre_spin_z",
    "pre_stabilize",
    "pre_subflame_wf",
    "pre_wave3D_wf",
    "pre_zscale",
    "pre_ztranslate",
    "prepost_affine",
    "prepost_circlize",
    "prepost_mobius",
    "primitives_wf",
    "q_ode",
    "radial_blur",
    "rose_wf",
    "scry_3D",
    "sec2_bs",
    "sphere_nja",
    "spherical3D_wf",
    "sqrt_acosech",
    "sqrt_acosh",
    "sqrt_acoth",
    "sqrt_asech",
    "sqrt_asinh",
    "sqrt_atanh",
    "subflame_wf",
    "super_shape",
    "tile_reverse",
    "truchet_ae",
    "truchet_fill",
    "truchet_hex_crop",
    "truchet_hex_fill",
    "wallpaper_js",
    "waveblur_wf",
    "waves2_3D",
    "waves2_radial",
    "waves2_wf",
    "waves3_wf",
    "waves4_wf",
    "wedge_julia",
    "wedge_sph",
    "whitney_umbrella",
    "yin_yang",
    "yplot3d_wf",
];

/// Returns `true` if `name` is a non-variation `<xform>` attribute.
pub(crate) fn is_reserved_xform_attr(name: &str) -> bool {
    RESERVED_XFORM_ATTRS.contains(&name) || name.starts_with("wfield_")
}

/// Strips a JWildfire `#N#` index suffix from a variation name (`nBlur#1#` -> `nBlur`).
/// Returns `None` if `#N#` is followed by a parameter tail (`nBlur#1#_numEdges`).
pub(crate) fn variation_base_name(name: &str) -> Option<&str> {
    if let Some(first_hash) = name.find('#') {
        let after = &name[first_hash + 1..];
        let second_rel = after.find('#')?;
        let tail = &after[second_rel + 1..];
        if tail.is_empty() {
            Some(&name[..first_hash])
        } else {
            None
        }
    } else {
        Some(name)
    }
}

fn is_known_underscore_variation(name: &str) -> bool {
    variation_base_name(name).is_some_and(|base| KNOWN_UNDERSCORE_VARIATIONS.contains(&base))
}

fn shared_alias_owner(
    attr_name: &str,
    has_cpow: bool,
    has_pixel_flow: bool,
    has_linear_t3d: bool,
    has_linear_t: bool,
    has_q_ode: bool,
) -> Option<&'static str> {
    if attr_name.starts_with("nb_") {
        Some("nBlur")
    } else if matches!(attr_name, "atanMode" | "atanStretch") {
        Some("atan")
    } else if has_pixel_flow
        && matches!(attr_name, "angle" | "len" | "width" | "seed" | "enable_dc")
    {
        Some("pixel_flow")
    } else if matches!(
        attr_name,
        "phoenix_power" | "phoenix_dist" | "x_distort" | "y_distort"
    ) {
        Some("phoenix_julia")
    } else if matches!(attr_name, "octa_x" | "octa_y" | "octa_z" | "octa_mode") {
        Some("octagon")
    } else if matches!(attr_name, "cpow_d" | "cpow_divisor" | "cpow_spread")
        || (attr_name == "cpow_r" && !has_cpow)
    {
        Some("cpow3")
    } else if attr_name == "lT_powZ" {
        Some("linearT3D")
    } else if matches!(attr_name, "lT_powX" | "lT_powY") {
        if has_linear_t3d {
            Some("linearT3D")
        } else if has_linear_t {
            Some("linearT")
        } else {
            Some("linearT3D")
        }
    } else if has_q_ode
        && matches!(
            attr_name,
            "q_ode01"
                | "q_ode02"
                | "q_ode03"
                | "q_ode04"
                | "q_ode05"
                | "q_ode06"
                | "q_ode07"
                | "q_ode08"
                | "q_ode09"
                | "q_ode10"
                | "q_ode11"
                | "q_ode12"
        )
    {
        Some("q_ode")
    } else if matches!(
        attr_name,
        "dc_cyl_offset" | "dc_cyl_angle" | "dc_cyl_scale" | "cyl_x" | "cyl_y" | "cyl_blur"
    ) {
        Some("dc_cylinder")
    } else if attr_name.starts_with("post_scrop_") {
        Some("post_smartcrop")
    } else {
        None
    }
}

/// Shared variation-grouping and parameter-ownership resolver used by both
/// `Transform::variations()` and `FlameDocument::remove_xform_variation()`.
pub(crate) fn resolve_variations(attributes: &[TransformAttr]) -> Vec<VariationEntry> {
    let has_cpow = attributes
        .iter()
        .any(|a| variation_base_name(&a.name) == Some("cpow") && a.numeric.is_some());
    let has_pixel_flow = attributes
        .iter()
        .any(|a| variation_base_name(&a.name) == Some("pixel_flow") && a.numeric.is_some());
    let has_linear_t3d = attributes
        .iter()
        .any(|a| variation_base_name(&a.name) == Some("linearT3D") && a.numeric.is_some());
    let has_linear_t = attributes
        .iter()
        .any(|a| variation_base_name(&a.name) == Some("linearT") && a.numeric.is_some());
    let has_q_ode = attributes
        .iter()
        .any(|a| variation_base_name(&a.name) == Some("q_ode") && a.numeric.is_some());
    let mut numeric_candidates: Vec<(&str, f64)> = Vec::new();
    for attr in attributes {
        if is_reserved_xform_attr(&attr.name)
            || attr.name.ends_with("_fx_priority")
            || shared_alias_owner(
                &attr.name,
                has_cpow,
                has_pixel_flow,
                has_linear_t3d,
                has_linear_t,
                has_q_ode,
            )
            .is_some()
        {
            continue;
        }
        if let Some(val) = attr.numeric {
            numeric_candidates.push((attr.name.as_str(), val));
        }
    }

    let is_param_of = |name: &str, vars: &[(&str, f64)]| -> Option<usize> {
        if is_known_underscore_variation(name) {
            return None;
        }
        vars.iter()
            .enumerate()
            .filter(|&(_, &(v, _))| {
                name.len() > v.len() + 1 && name.starts_with(v) && name.as_bytes()[v.len()] == b'_'
            })
            .max_by_key(|&(_, &(v, _))| v.len())
            .map(|(i, _)| i)
    };

    let mut var_list: Vec<(&str, f64)> = Vec::new();
    for &(name, val) in &numeric_candidates {
        if is_known_underscore_variation(name) || is_param_of(name, &numeric_candidates).is_none() {
            var_list.push((name, val));
        }
    }

    let mut entries: Vec<VariationEntry> = var_list
        .iter()
        .map(|&(name, amount)| VariationEntry {
            name: name.to_owned(),
            amount,
            params: Vec::new(),
        })
        .collect();

    for attr in attributes {
        if is_reserved_xform_attr(&attr.name) {
            continue;
        }
        if var_list.iter().any(|&(v, _)| v == attr.name) {
            continue;
        }
        if let Some(owner_base) = shared_alias_owner(
            &attr.name,
            has_cpow,
            has_pixel_flow,
            has_linear_t3d,
            has_linear_t,
            has_q_ode,
        ) {
            if let Some(idx) = var_list
                .iter()
                .position(|&(name, _)| variation_base_name(name) == Some(owner_base))
            {
                entries[idx]
                    .params
                    .push((attr.name.clone(), attr.value.clone(), attr.numeric));
            }
            continue;
        }
        if let Some(owner_idx) = is_param_of(&attr.name, &var_list) {
            entries[owner_idx]
                .params
                .push((attr.name.clone(), attr.value.clone(), attr.numeric));
        }
    }
    entries
}

/// Validates an `<xform>` attribute name (either a plain ASCII XML identifier
/// `[A-Za-z_][A-Za-z0-9_]*` or a valid JWildfire `#N#` indexed variation/parameter
/// name `base#digits#` / `base#digits#_tail`).
pub(crate) fn validate_xform_attr_name(name: &str) -> Result<(), DocumentError> {
    let valid_ident = |s: &str| {
        let bytes = s.as_bytes();
        !bytes.is_empty()
            && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
            && bytes
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b'_')
    };
    let valid_tail_ident =
        |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if let Some(first_hash) = name.find('#') {
        let base = &name[..first_hash];
        let after = &name[first_hash + 1..];
        if let Some(second_rel) = after.find('#') {
            let digits = &after[..second_rel];
            let tail = &after[second_rel + 1..];
            let valid_digits = !digits.is_empty()
                && digits.len() <= 4
                && digits.bytes().all(|b| b.is_ascii_digit());
            let valid_tail =
                tail.is_empty() || (tail.starts_with('_') && valid_tail_ident(&tail[1..]));
            if valid_ident(base) && valid_digits && valid_tail {
                return Ok(());
            }
        }
        return Err(DocumentError::InvalidAttributeName(name.to_owned()));
    }
    if valid_ident(name) {
        Ok(())
    } else {
        Err(DocumentError::InvalidAttributeName(name.to_owned()))
    }
}

/// Parses raw attribute name and quoted value span directly from `attr.range()`
/// in the original XML source. Does not rely on `roxmltree`'s 255-byte value offset.
pub(crate) fn raw_attr_parts<'a>(
    source: &'a str,
    attr: &roxmltree::Attribute<'_, '_>,
) -> Option<(&'a str, Range<usize>, &'a str, usize)> {
    let full = attr.range();
    if full.start >= full.end
        || full.end > source.len()
        || !source.is_char_boundary(full.start)
        || !source.is_char_boundary(full.end)
    {
        return None;
    }
    let slice = &source[full.clone()];
    let eq_rel = slice.find('=')?;
    let name = slice[..eq_rel].trim();
    if name.is_empty() {
        return None;
    }
    let bytes = source.as_bytes();
    let mut i = full.start + eq_rel + 1;
    while i < full.end && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= full.end || !matches!(bytes[i], b'"' | b'\'') {
        return None;
    }
    let quote = bytes[i];
    let val_start = i + 1;
    let mut val_end = val_start;
    while val_end < full.end && bytes[val_end] != quote {
        val_end += 1;
    }
    if val_end >= full.end || bytes[val_end] != quote {
        return None;
    }
    if !source.is_char_boundary(val_start) || !source.is_char_boundary(val_end) {
        return None;
    }
    let attr_end = val_end + 1;
    Some((
        name,
        val_start..val_end,
        &source[val_start..val_end],
        attr_end,
    ))
}

/// Finds the insertion byte index right before `/>` or `>` of an `<xform>` opening tag.
pub(crate) fn find_opening_tag_insert_point(
    source: &str,
    node: Node<'_, '_>,
    id: TransformId,
) -> Result<usize, DocumentError> {
    let range = node.range();
    if range.start >= range.end
        || range.end > source.len()
        || !source.is_char_boundary(range.start)
        || !source.is_char_boundary(range.end)
    {
        return Err(DocumentError::InvalidElementSpan(id));
    }
    let bytes = source.as_bytes();
    if bytes[range.start] != b'<' {
        return Err(DocumentError::InvalidElementSpan(id));
    }
    let mut i = range.start + 1;
    let mut quote: Option<u8> = None;
    while i < range.end {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'>' {
            let self_closing = i > range.start + 1 && bytes[i - 1] == b'/';
            let insert_at = if self_closing { i - 1 } else { i };
            let mut trimmed = insert_at;
            while trimmed > range.start && bytes[trimmed - 1].is_ascii_whitespace() {
                trimmed -= 1;
            }
            return Ok(trimmed);
        }
        i += 1;
    }
    Err(DocumentError::InvalidElementSpan(id))
}

/// Finds the byte range to delete for an attribute on `node`, including its
/// preceding ASCII whitespace inside the opening tag.
pub(crate) fn attribute_delete_span(
    source: &str,
    node_start: usize,
    attr: &roxmltree::Attribute<'_, '_>,
    id: TransformId,
) -> Result<Range<usize>, DocumentError> {
    let full = attr.range();
    let (_, _, _, attr_end) =
        raw_attr_parts(source, attr).ok_or(DocumentError::InvalidElementSpan(id))?;
    if full.start <= node_start
        || attr_end > source.len()
        || !source.is_char_boundary(full.start)
        || !source.is_char_boundary(attr_end)
    {
        return Err(DocumentError::InvalidElementSpan(id));
    }
    let bytes = source.as_bytes();
    let mut start = full.start;
    while start > node_start && bytes[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    Ok(start..attr_end)
}

/// Returns the line indentation (spaces/tabs immediately preceding `offset` on the same line).
pub(crate) fn line_indent_at(source: &str, offset: usize) -> &str {
    let prefix = &source[..offset];
    let line_start = prefix.rfind('\n').map_or(0, |p| p + 1);
    let indent = &source[line_start..offset];
    if indent.bytes().all(|b| b == b' ' || b == b'\t') {
        indent
    } else {
        "  "
    }
}

/// Returns the deletion byte span for an element, removing its own
/// line indentation and trailing line break when it sits alone on a line.
pub(crate) fn element_delete_span(source: &str, range: Range<usize>) -> Range<usize> {
    let bytes = source.as_bytes();
    let mut start = range.start;
    let mut end = range.end;
    let line_start = source[..start].rfind('\n').map_or(0, |p| p + 1);
    let leading_only_ws = source[line_start..start]
        .bytes()
        .all(|b| b == b' ' || b == b'\t');
    let mut trailing = end;
    while trailing < bytes.len() && (bytes[trailing] == b' ' || bytes[trailing] == b'\t') {
        trailing += 1;
    }
    let has_crlf =
        trailing + 1 < bytes.len() && bytes[trailing] == b'\r' && bytes[trailing + 1] == b'\n';
    let has_lf = trailing < bytes.len() && bytes[trailing] == b'\n';
    if leading_only_ws && (has_crlf || has_lf) {
        start = line_start;
        end = if has_crlf { trailing + 2 } else { trailing + 1 };
    }
    start..end
}

/// Finds the start of the closing tag `</tag...>` at the end of a non-self-closing
/// element span, allowing optional XML whitespace before `>`.
pub(crate) fn find_closing_tag_start(
    source: &str,
    range: Range<usize>,
    tag_name: &str,
) -> Option<usize> {
    let slice = &source[range.clone()];
    let bytes = slice.as_bytes();
    if bytes.last() != Some(&b'>') {
        return None;
    }
    let mut i = bytes.len() - 1;
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let name_end = i;
    if name_end < tag_name.len() + 2 {
        return None;
    }
    let name_start = name_end - tag_name.len();
    if &slice[name_start..name_end] != tag_name {
        return None;
    }
    if &slice[name_start - 2..name_start] != "</" {
        return None;
    }
    Some(range.start + name_start - 2)
}

/// Detects the newline convention (`\r\n` vs `\n`) used in `source`.
pub(crate) fn newline_of(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

enum ChaosOp {
    Append,
    Duplicate(usize),
    Delete(usize),
}

/// Updates a single `chaos` attribute value string for a container xform count change.
fn rewrite_chaos_value(
    raw: &str,
    expected_cols: usize,
    op: &ChaosOp,
) -> Result<String, DocumentError> {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    if tokens.len() != expected_cols {
        return Err(DocumentError::MalformedChaos {
            reason: format!(
                "expected {expected_cols} chaos entries, found {}",
                tokens.len()
            ),
        });
    }
    for tok in &tokens {
        let v = tok
            .parse::<f64>()
            .map_err(|_| DocumentError::MalformedChaos {
                reason: format!("invalid chaos number {tok:?}"),
            })?;
        if !v.is_finite() || v < 0.0 {
            return Err(DocumentError::MalformedChaos {
                reason: format!("invalid chaos multiplier {tok:?}"),
            });
        }
    }
    let mut out: Vec<&str> = tokens;
    match *op {
        ChaosOp::Append => out.push("1"),
        ChaosOp::Duplicate(idx) => {
            if idx >= out.len() {
                return Err(DocumentError::MalformedChaos {
                    reason: format!("chaos index {idx} out of bounds"),
                });
            }
            let copied = out[idx];
            out.insert(idx + 1, copied);
        }
        ChaosOp::Delete(idx) => {
            if idx >= out.len() {
                return Err(DocumentError::MalformedChaos {
                    reason: format!("chaos index {idx} out of bounds"),
                });
            }
            out.remove(idx);
        }
    }
    Ok(out.join(" "))
}

/// Collects `(byte_range, replacement)` splices for all `chaos` attributes on
/// direct `<xform>` and `<finalxform>` children of `container` (excluding `skip_node_start`).
fn collect_chaos_splices(
    source: &str,
    container: Node<'_, '_>,
    expected_cols: usize,
    op: &ChaosOp,
    skip_node_start: Option<usize>,
) -> Result<Vec<(Range<usize>, String)>, DocumentError> {
    let mut splices = Vec::new();
    for child in container.children().filter(|c| c.is_element()) {
        if child.tag_name().namespace().is_some() {
            continue;
        }
        let name = child.tag_name().name();
        if !matches!(name, "xform" | "finalxform") {
            continue;
        }
        if skip_node_start == Some(child.range().start) {
            continue;
        }
        if let Some(attr) = child
            .attributes()
            .find(|a| raw_attr_parts(source, a).is_some_and(|(n, _, _, _)| n == "chaos"))
        {
            let (_, val_range, _, _) =
                raw_attr_parts(source, &attr).ok_or(DocumentError::MalformedChaos {
                    reason: "invalid chaos attribute span".to_owned(),
                })?;
            let rewritten = rewrite_chaos_value(attr.value(), expected_cols, op)?;
            splices.push((val_range, rewritten));
        }
    }
    Ok(splices)
}

/// Applies non-overlapping `(range, replacement)` splices from highest start offset down.
pub(crate) fn apply_splices(
    source: &str,
    mut splices: Vec<(Range<usize>, String)>,
) -> Result<String, DocumentError> {
    splices.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for pair in splices.windows(2) {
        if pair[1].0.end > pair[0].0.start {
            return Err(DocumentError::EditNotApplied);
        }
    }
    let mut out = source.to_owned();
    for (range, replacement) in splices {
        out.replace_range(range, &replacement);
    }
    Ok(out)
}

impl FlameDocument {
    pub(crate) fn set_scalar_xform_attr(
        &mut self,
        id: TransformId,
        attr_name: &'static str,
        value: f64,
    ) -> Result<bool, DocumentError> {
        if !value.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: attr_name.to_owned(),
            });
        }
        self.set_xform_numeric_attr_inner(id, attr_name, value, true)
    }

    /// Sets or inserts a numeric attribute (variation amount or numeric parameter,
    /// including `#N#`-indexed names) on an `<xform>` without disturbing any other
    /// attribute or byte in the XML.
    ///
    /// Typed scalar properties (`weight`, `color`, `symmetry`, `opacity`) route
    /// through their validated setters; other reserved/structural attributes are
    /// rejected fail-closed.
    pub fn set_xform_numeric_attr(
        &mut self,
        id: TransformId,
        attr_name: &str,
        value: f64,
    ) -> Result<bool, DocumentError> {
        if !value.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: attr_name.to_owned(),
            });
        }
        validate_xform_attr_name(attr_name)?;
        match attr_name {
            "weight" => return self.set_weight(id, value),
            "color" => return self.set_color(id, value),
            "symmetry" => return self.set_symmetry(id, value),
            "opacity" => return self.set_opacity(id, value),
            _ => {}
        }
        if is_reserved_xform_attr(attr_name) {
            return Err(DocumentError::InvalidAttributeName(attr_name.to_owned()));
        }
        self.set_xform_numeric_attr_inner(id, attr_name, value, false)
    }

    /// Atomically inserts or updates a variation and its required default parameters
    /// in a single undo step.
    pub fn add_xform_variation(
        &mut self,
        id: TransformId,
        variation_name: &str,
        amount: f64,
        extra_params: &[(&str, f64)],
    ) -> Result<bool, DocumentError> {
        if !amount.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: variation_name.to_owned(),
            });
        }
        validate_xform_attr_name(variation_name)?;
        if is_reserved_xform_attr(variation_name) {
            return Err(DocumentError::InvalidAttributeName(
                variation_name.to_owned(),
            ));
        }
        for &(pname, pval) in extra_params {
            if !pval.is_finite() {
                return Err(DocumentError::NonFiniteNumber {
                    attribute: pname.to_owned(),
                });
            }
            validate_xform_attr_name(pname)?;
            if is_reserved_xform_attr(pname) {
                return Err(DocumentError::InvalidAttributeName(pname.to_owned()));
            }
        }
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
        let insert_at = find_opening_tag_insert_point(&self.source, node, id)?;

        let mut pairs: Vec<(&str, f64)> = Vec::with_capacity(1 + extra_params.len());
        pairs.push((variation_name, amount));
        pairs.extend_from_slice(extra_params);

        let mut splices: Vec<(Range<usize>, String)> = Vec::new();
        let mut appended = String::new();
        for &(attr_name, val) in &pairs {
            let existing = node.attributes().find(|attr| {
                raw_attr_parts(&self.source, attr).is_some_and(|(n, _, _, _)| n == attr_name)
            });
            if let Some(attr) = existing {
                let (_, val_range, _, _) = raw_attr_parts(&self.source, &attr).ok_or(
                    DocumentError::InvalidAttributeSpan {
                        transform: id,
                        attribute: "attribute",
                    },
                )?;
                let same = attr
                    .value()
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .is_some_and(|p| p.is_finite() && p == val);
                if !same {
                    splices.push((val_range, val.to_string()));
                }
            } else {
                appended.push_str(&format!(" {attr_name}=\"{val}\""));
            }
        }
        if !appended.is_empty() {
            splices.push((insert_at..insert_at, appended));
        }
        if splices.is_empty() {
            return Ok(false);
        }

        let candidate = apply_splices(&self.source, splices)?;
        let analysis = analyze(&candidate)?;
        let updated = analysis
            .find_transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?;
        for &(attr_name, val) in &pairs {
            let got = updated
                .attributes()
                .iter()
                .find(|a| a.name == attr_name)
                .and_then(|a| a.numeric);
            if got != Some(val) {
                return Err(DocumentError::EditNotApplied);
            }
        }
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(true)
    }

    fn set_xform_numeric_attr_inner(
        &mut self,
        id: TransformId,
        attr_name: &str,
        value: f64,
        allow_scalar_reserved: bool,
    ) -> Result<bool, DocumentError> {
        if !allow_scalar_reserved && is_reserved_xform_attr(attr_name) {
            return Err(DocumentError::InvalidAttributeName(attr_name.to_owned()));
        }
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

        let existing = node.attributes().find(|attr| {
            raw_attr_parts(&self.source, attr).is_some_and(|(n, _, _, _)| n == attr_name)
        });

        let mut candidate = self.source.clone();
        if let Some(attr) = existing {
            let (_, val_range, _, _) =
                raw_attr_parts(&self.source, &attr).ok_or(DocumentError::InvalidAttributeSpan {
                    transform: id,
                    attribute: "attribute",
                })?;
            // Use roxmltree's entity-decoded semantic value for no-op detection.
            if let Ok(parsed) = attr.value().trim().parse::<f64>() {
                if parsed.is_finite() && parsed == value {
                    return Ok(false);
                }
            }
            candidate.replace_range(val_range, &value.to_string());
        } else {
            let insert_at = find_opening_tag_insert_point(&self.source, node, id)?;
            let insertion = format!(" {attr_name}=\"{value}\"");
            candidate.insert_str(insert_at, &insertion);
        }

        let analysis = analyze(&candidate)?;
        let updated = analysis
            .find_transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?;
        let verified = updated
            .attributes()
            .iter()
            .find(|a| a.name == attr_name)
            .and_then(|a| a.numeric);
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
            || verified != Some(value)
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(true)
    }

    /// Removes a variation attribute (and its owned parameters resolved by the
    /// same ownership model as `Transform::variations()`, preserving sibling
    /// variations such as `waves2_3D` and shared `nb_*` aliases when another
    /// `nBlur` instance remains) from an `<xform>`.
    pub fn remove_xform_variation(
        &mut self,
        id: TransformId,
        variation_name: &str,
    ) -> Result<bool, DocumentError> {
        validate_xform_attr_name(variation_name)?;
        if is_reserved_xform_attr(variation_name) {
            return Err(DocumentError::InvalidAttributeName(
                variation_name.to_owned(),
            ));
        }
        let Some(existing_tf) = self.transform(id) else {
            return Err(DocumentError::UnknownTransform(id));
        };
        let resolved = existing_tf.variations();
        let Some(target_entry) = resolved.iter().find(|v| v.name == variation_name) else {
            return Ok(false);
        };
        let has_cpow = resolved
            .iter()
            .any(|v| variation_base_name(&v.name) == Some("cpow"));
        let has_pixel_flow = resolved
            .iter()
            .any(|v| variation_base_name(&v.name) == Some("pixel_flow"));
        let has_linear_t3d = resolved
            .iter()
            .any(|v| variation_base_name(&v.name) == Some("linearT3D"));
        let has_linear_t = resolved
            .iter()
            .any(|v| variation_base_name(&v.name) == Some("linearT"));
        let has_q_ode = resolved
            .iter()
            .any(|v| variation_base_name(&v.name) == Some("q_ode"));
        let target_base = variation_base_name(variation_name);
        let sibling_same_base_exists = target_base.is_some_and(|base| {
            resolved
                .iter()
                .any(|v| v.name != variation_name && variation_base_name(&v.name) == Some(base))
        });
        let mut owned_names: Vec<&str> = vec![variation_name];
        for (pname, _, _) in &target_entry.params {
            if sibling_same_base_exists
                && shared_alias_owner(
                    pname,
                    has_cpow,
                    has_pixel_flow,
                    has_linear_t3d,
                    has_linear_t,
                    has_q_ode,
                )
                .is_some_and(|owner| Some(owner) == target_base)
            {
                continue;
            }
            owned_names.push(pname.as_str());
        }

        let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
        let document = Document::parse(&parsed_xml)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = document
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_transform(root, self.layout, id)?;
        let node_start = node.range().start;

        let mut spans = Vec::new();
        for attr in node.attributes() {
            let Some((name, _, _, _)) = raw_attr_parts(&self.source, &attr) else {
                continue;
            };
            if owned_names.contains(&name) {
                spans.push(attribute_delete_span(&self.source, node_start, &attr, id)?);
            }
        }
        if spans.is_empty() {
            return Ok(false);
        }
        let splices: Vec<(Range<usize>, String)> =
            spans.into_iter().map(|s| (s, String::new())).collect();
        let candidate = apply_splices(&self.source, splices)?;

        let analysis = analyze(&candidate)?;
        let updated = analysis
            .find_transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
            || updated
                .attributes()
                .iter()
                .any(|a| a.name == variation_name)
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(true)
    }

    /// Appends a new default `<xform>` (`weight="0.5"`, identity `coefs`, `linear3D="1"`)
    /// to the addressed container (`None` for ordinary flames, `Some(layer)` for layered flames),
    /// atomically extending any `chaos` rows in that container to keep matrix width valid.
    pub fn add_transform(&mut self, layer: Option<usize>) -> Result<TransformId, DocumentError> {
        match (self.layout, layer) {
            (Layout::Ordinary, None) => {}
            (Layout::Layered, Some(l)) if l < self.layer_count => {}
            _ => {
                return Err(DocumentError::UnknownTransform(match layer {
                    Some(l) => TransformId::layered(l, 0),
                    None => TransformId::ordinary(0),
                }));
            }
        }

        let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
        let document = Document::parse(&parsed_xml)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = document
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let container = match (self.layout, layer) {
            (Layout::Ordinary, None) => root,
            (Layout::Layered, Some(l)) => root
                .children()
                .filter(|c| {
                    c.is_element()
                        && c.tag_name().namespace().is_none()
                        && c.tag_name().name() == "layer"
                })
                .nth(l)
                .ok_or(DocumentError::UnknownTransform(TransformId::layered(l, 0)))?,
            _ => unreachable!(),
        };

        let existing_xforms: Vec<Node<'_, '_>> = container
            .children()
            .filter(|c| {
                c.is_element()
                    && c.tag_name().namespace().is_none()
                    && c.tag_name().name() == "xform"
            })
            .collect();
        let old_count = existing_xforms.len();
        let new_id = match layer {
            Some(l) => TransformId::layered(l, old_count),
            None => TransformId::ordinary(old_count),
        };
        let mut splices =
            collect_chaos_splices(&self.source, container, old_count, &ChaosOp::Append, None)?;
        let nl = newline_of(&self.source);
        let template =
            r#"<xform weight="0.5" color="0" symmetry="0" coefs="1 0 0 1 0 0" linear3D="1" />"#;

        if let Some(last) = existing_xforms.last() {
            let r = last.range();
            if r.end > self.source.len() || !self.source.is_char_boundary(r.end) {
                return Err(DocumentError::InvalidElementSpan(new_id));
            }
            let indent = line_indent_at(&self.source, r.start);
            splices.push((r.end..r.end, format!("{nl}{indent}{template}")));
        } else {
            let cr = container.range();
            if cr.start >= cr.end
                || cr.end > self.source.len()
                || !self.source.is_char_boundary(cr.start)
                || !self.source.is_char_boundary(cr.end)
            {
                return Err(DocumentError::InvalidElementSpan(new_id));
            }
            let slice = &self.source[cr.clone()];
            if slice.ends_with("/>") {
                let tag_name = container.tag_name().name();
                let open_end = cr.end - 2;
                let close_indent = line_indent_at(&self.source, cr.start);
                let indent = format!("{close_indent}  ");
                let replacement = format!(">{nl}{indent}{template}{nl}{close_indent}</{tag_name}>");
                splices.push((open_end..cr.end, replacement));
            } else {
                let close_start =
                    find_closing_tag_start(&self.source, cr.clone(), container.tag_name().name())
                        .ok_or(DocumentError::InvalidElementSpan(new_id))?;
                let line_start = self.source[..close_start].rfind('\n').map_or(0, |p| p + 1);
                let close_leading = &self.source[line_start..close_start];
                let close_on_own_line =
                    close_leading.bytes().all(|b| b == b' ' || b == b'\t') && line_start > cr.start;
                let indent = format!("{}  ", line_indent_at(&self.source, cr.start));
                if close_on_own_line {
                    splices.push((line_start..line_start, format!("{indent}{template}{nl}")));
                } else {
                    splices.push((
                        close_start..close_start,
                        format!("{nl}{indent}{template}{nl}"),
                    ));
                }
            }
        }

        let candidate = apply_splices(&self.source, splices)?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len() + 1
            || !analysis.transforms.iter().any(|t| t.id == new_id)
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(new_id)
    }

    /// Duplicates an existing ordinary `<xform>` immediately after the source element and
    /// atomically updates all `chaos` rows in its container (including the duplicate's row).
    pub fn duplicate_transform(&mut self, id: TransformId) -> Result<TransformId, DocumentError> {
        if id.is_final() || self.transform(id).is_none() {
            return Err(DocumentError::UnknownTransform(id));
        }

        let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
        let document = Document::parse(&parsed_xml)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = document
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let container = match (self.layout, id.layer()) {
            (Layout::Ordinary, None) => root,
            (Layout::Layered, Some(l)) => root
                .children()
                .filter(|c| {
                    c.is_element()
                        && c.tag_name().namespace().is_none()
                        && c.tag_name().name() == "layer"
                })
                .nth(l)
                .ok_or(DocumentError::UnknownTransform(id))?,
            _ => return Err(DocumentError::UnknownTransform(id)),
        };
        let old_count = container
            .children()
            .filter(|c| {
                c.is_element()
                    && c.tag_name().namespace().is_none()
                    && c.tag_name().name() == "xform"
            })
            .count();
        let node = locate_transform(root, self.layout, id)?;
        let r = node.range();
        if r.start >= r.end
            || r.end > self.source.len()
            || !self.source.is_char_boundary(r.start)
            || !self.source.is_char_boundary(r.end)
        {
            return Err(DocumentError::InvalidElementSpan(id));
        }

        let op = ChaosOp::Duplicate(id.index());
        let mut splices = collect_chaos_splices(&self.source, container, old_count, &op, None)?;

        // Build the duplicated element string (rewriting its own `chaos` row if present).
        let mut dup_elem = self.source[r.clone()].to_owned();
        if let Some(attr) = node
            .attributes()
            .find(|a| raw_attr_parts(&self.source, a).is_some_and(|(n, _, _, _)| n == "chaos"))
        {
            let (_, val_range, _, _) =
                raw_attr_parts(&self.source, &attr).ok_or(DocumentError::MalformedChaos {
                    reason: "invalid chaos attribute span".to_owned(),
                })?;
            let rewritten = rewrite_chaos_value(attr.value(), old_count, &op)?;
            let rel_start = val_range.start - r.start;
            let rel_end = val_range.end - r.start;
            dup_elem.replace_range(rel_start..rel_end, &rewritten);
        }

        let indent = line_indent_at(&self.source, r.start);
        let nl = newline_of(&self.source);
        splices.push((r.end..r.end, format!("{nl}{indent}{dup_elem}")));

        let candidate = apply_splices(&self.source, splices)?;
        let new_id = match id.layer() {
            Some(l) => TransformId::layered(l, id.index() + 1),
            None => TransformId::ordinary(id.index() + 1),
        };
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len() + 1
            || !analysis.transforms.iter().any(|t| t.id == new_id)
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(new_id)
    }

    /// Deletes an existing ordinary `<xform>`, refusing to delete the last remaining `<xform>`
    /// in its container (`DocumentError::CannotDeleteLastTransform`), and atomically
    /// updates all remaining `chaos` rows in that container.
    pub fn delete_transform(&mut self, id: TransformId) -> Result<(), DocumentError> {
        if id.is_final() || self.transform(id).is_none() {
            return Err(DocumentError::UnknownTransform(id));
        }
        let siblings = self
            .transforms
            .iter()
            .filter(|t| t.id().layer() == id.layer())
            .count();
        if siblings <= 1 {
            return Err(DocumentError::CannotDeleteLastTransform);
        }

        let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
        let document = Document::parse(&parsed_xml)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = document
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let container = match (self.layout, id.layer()) {
            (Layout::Ordinary, None) => root,
            (Layout::Layered, Some(l)) => root
                .children()
                .filter(|c| {
                    c.is_element()
                        && c.tag_name().namespace().is_none()
                        && c.tag_name().name() == "layer"
                })
                .nth(l)
                .ok_or(DocumentError::UnknownTransform(id))?,
            _ => return Err(DocumentError::UnknownTransform(id)),
        };
        let node = locate_transform(root, self.layout, id)?;
        let r = node.range();
        if r.start >= r.end
            || r.end > self.source.len()
            || !self.source.is_char_boundary(r.start)
            || !self.source.is_char_boundary(r.end)
        {
            return Err(DocumentError::InvalidElementSpan(id));
        }

        let op = ChaosOp::Delete(id.index());
        let mut splices =
            collect_chaos_splices(&self.source, container, siblings, &op, Some(r.start))?;
        let span = element_delete_span(&self.source, r);
        splices.push((span, String::new()));

        let candidate = apply_splices(&self.source, splices)?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout || analysis.transforms.len() + 1 != self.transforms.len()
        {
            return Err(DocumentError::EditNotApplied);
        }

        let _ = self.commit_active_edit(candidate, analysis)?;
        Ok(())
    }
}

#[cfg(test)]
mod alias_tests {
    use super::*;

    #[test]
    fn shared_unprefixed_aliases_bind_to_owner_and_clean_up_on_last_removal() {
        let xml = r#"<flame size="160 120" scale="50">
  <xform weight="1" color="0.2" coefs="1 0 0 1 0 0" linear3D="0.5" phoenix_julia="0.4" phoenix_power="3" phoenix_julia#1#="0.2" octagon="0.3" octa_x="0.1" cpow3="0.3" cpow_r="1.1" cpow_d="0.9" />
</flame>"#;
        let mut doc = FlameDocument::open(xml).expect("open");
        let id = TransformId::ordinary(0);
        let vars = doc.transform(id).unwrap().variations();
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "linear3D",
                "phoenix_julia",
                "phoenix_julia#1#",
                "octagon",
                "cpow3"
            ]
        );
        // Removing first phoenix_julia keeps shared phoenix_power because phoenix_julia#1# remains.
        assert!(doc.remove_xform_variation(id, "phoenix_julia").unwrap());
        assert!(doc.xml().contains("phoenix_power=\"3\""));
        // Removing last phoenix_julia#1# deletes phoenix_power as well.
        assert!(doc.remove_xform_variation(id, "phoenix_julia#1#").unwrap());
        assert!(!doc.xml().contains("phoenix_power"));
        // Removing octagon deletes octa_x; removing cpow3 deletes cpow_r and cpow_d.
        assert!(doc.remove_xform_variation(id, "octagon").unwrap());
        assert!(!doc.xml().contains("octa_x"));
        assert!(doc.remove_xform_variation(id, "cpow3").unwrap());
        assert!(!doc.xml().contains("cpow_r"));
        assert!(!doc.xml().contains("cpow_d"));
    }

    #[test]
    fn atan_and_pixel_flow_shared_aliases_survive_until_last_instance_removed() {
        let xml = r#"<flame size="160 120" scale="50">
  <xform weight="1" color="0.2" coefs="1 0 0 1 0 0" linear3D="0.5" atan="0.3" atanMode="2" atanStretch="1.5" atan#1#="0.2" pixel_flow="0.4" angle="45" len="0.2" width="100" seed="7" enable_dc="1" pixel_flow#1#="0.1" />
</flame>"#;
        let mut doc = FlameDocument::open(xml).expect("open");
        let id = TransformId::ordinary(0);
        let names: Vec<String> = doc
            .transform(id)
            .unwrap()
            .variations()
            .into_iter()
            .map(|v| v.name)
            .collect();
        assert_eq!(
            names,
            vec!["linear3D", "atan", "atan#1#", "pixel_flow", "pixel_flow#1#"]
        );
        // Removing first atan preserves atanMode/atanStretch while atan#1# remains.
        assert!(doc.remove_xform_variation(id, "atan").unwrap());
        assert!(doc.xml().contains("atanMode=\"2\""));
        assert!(doc.xml().contains("atanStretch=\"1.5\""));
        // Removing last atan#1# cleans up both shared aliases.
        assert!(doc.remove_xform_variation(id, "atan#1#").unwrap());
        assert!(!doc.xml().contains("atanMode"));
        assert!(!doc.xml().contains("atanStretch"));
        // Removing first pixel_flow preserves bare aliases while pixel_flow#1# remains.
        assert!(doc.remove_xform_variation(id, "pixel_flow").unwrap());
        for alias in [
            "angle=\"45\"",
            "len=\"0.2\"",
            "width=\"100\"",
            "seed=\"7\"",
            "enable_dc=\"1\"",
        ] {
            assert!(doc.xml().contains(alias), "expected {alias} preserved");
        }
        // Removing last pixel_flow#1# cleans up all five bare aliases.
        assert!(doc.remove_xform_variation(id, "pixel_flow#1#").unwrap());
        for alias in ["angle=", "len=", "width=", "seed=", "enable_dc="] {
            assert!(!doc.xml().contains(alias), "expected {alias} removed");
        }
    }
}
