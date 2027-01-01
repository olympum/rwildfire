// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless root-element (`<flame>` / `<jwf-flame>`) camera, tone-mapping,
//! `<palette>` rotation, and solid rendering/lighting XML splicing helpers.

use crate::xform_edit::{apply_splices, raw_attr_parts};
use crate::{
    analyze, element_children, plain_name, sanitize_indexed_xform_attrs, DocumentError,
    FlameDocument, Layout,
};
use roxmltree::{Document, Node};
use std::ops::Range;

const MAX_SOLID_LIGHTS: usize = 16;

/// Solid rendering shadow mode (`sld_render_shadow_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidShadowType {
    Off,
    Fast,
    Smooth,
}

impl SolidShadowType {
    /// Canonical JWildfire 9.20 XML attribute token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Fast => "FAST",
            Self::Smooth => "SMOOTH",
        }
    }
}

/// Camera settings parsed from the root `<flame>` / `<jwf-flame>` element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraSettings {
    /// Camera center `(x, y)` from `center` (defaults to `[0.0, 0.0]`).
    pub center: [f64; 2],
    /// Pixels per unit from `scale` (defaults to `100.0`).
    pub scale: f64,
    /// Optional `cam_zoom` multiplier (defaults to `1.0`).
    pub cam_zoom: f64,
    /// Optional document canvas dimensions from `size="W H"`.
    pub size: Option<[usize; 2]>,
    /// Roll rotation in degrees from `rotate` (defaults to `0.0`).
    pub rotate: f64,
    /// Pitch angle in **radians** (XML storage unit) from `cam_pitch` (defaults to `0.0`).
    pub cam_pitch: f64,
    /// Yaw angle in **radians** (XML storage unit) from `cam_yaw` (defaults to `0.0`).
    pub cam_yaw: f64,
    /// Perspective strength from `cam_perspective` (or fallback `cam_persp`, defaults to `0.0`).
    pub cam_perspective: f64,
}

/// Tone-mapping & background settings parsed from the root element.
#[derive(Clone, Debug, PartialEq)]
pub struct ToneSettings {
    pub brightness: f64,
    pub gamma: f64,
    pub gamma_threshold: f64,
    pub vibrancy: f64,
    pub saturation: f64,
    /// Normalized `[r, g, b]` background color in `0.0..=1.0` from `background`.
    pub background: [f64; 3],
    /// Optional `background_type` attribute (e.g. `"SINGLE_COLOR"`, `"GRADIENT_2X2_C"`).
    pub background_type: Option<String>,
}

/// Per-light settings for a solid flame (`sld_render_light_*`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidLightSettings {
    pub index: usize,
    pub altitude: f64,
    pub azimuth: f64,
    pub intensity: f64,
    pub cast_shadows: bool,
}

/// Solid rendering & lighting settings for a solid flame (`sld_render_enabled="1"`).
#[derive(Clone, Debug, PartialEq)]
pub struct SolidLightingSettings {
    pub shadow_type: SolidShadowType,
    pub ao_enabled: bool,
    pub ao_intensity: f64,
    pub shadow_smooth_radius: f64,
    /// Explicit `sld_render_ligtht_count` if present in XML; `None` means JWildfire's 2 default lights.
    pub explicit_light_count: Option<usize>,
    pub lights: Vec<SolidLightSettings>,
}

fn format_f64(value: f64) -> String {
    let normalized = if value == 0.0 { 0.0 } else { value };
    normalized.to_string()
}

fn parse_finite_attr(node: Node<'_, '_>, key: &str) -> Option<f64> {
    node.attribute(key)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn parse_size_attr(node: Node<'_, '_>) -> Option<[usize; 2]> {
    let raw = node.attribute("size")?;
    let mut iter = raw.split_ascii_whitespace();
    let w = iter.next()?.parse::<usize>().ok()?;
    let h = iter.next()?.parse::<usize>().ok()?;
    if iter.next().is_some() || w == 0 || h == 0 {
        return None;
    }
    Some([w, h])
}

fn parse_vec_attr<const N: usize>(node: Node<'_, '_>, key: &str) -> Option<[f64; N]> {
    parse_vec_from_str::<N>(node.attribute(key)?)
}

fn parse_vec_from_str<const N: usize>(s: &str) -> Option<[f64; N]> {
    let mut out = [0.0; N];
    let mut count = 0;
    for tok in s.split_ascii_whitespace() {
        if count == N {
            return None;
        }
        let v: f64 = tok.parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        out[count] = v;
        count += 1;
    }
    (count == N).then_some(out)
}

fn vec_token_ranges<const N: usize>(value: &str) -> Option<[Range<usize>; N]> {
    let bytes = value.as_bytes();
    let mut ranges = [const { 0..0 }; N];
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
            if count == N {
                return None;
            }
            ranges[count] = start..cursor;
            count += 1;
        }
    }
    (count == N).then_some(ranges)
}

fn canonical_index(raw: &str) -> Option<usize> {
    let idx = raw.parse::<usize>().ok()?;
    (raw == idx.to_string()).then_some(idx)
}

fn find_root_insert_point(source: &str, root: Node<'_, '_>) -> Result<usize, DocumentError> {
    let range = root.range();
    if range.start >= range.end
        || range.end > source.len()
        || !source.is_char_boundary(range.start)
        || !source.is_char_boundary(range.end)
    {
        return Err(DocumentError::InvalidRootSpan);
    }
    let bytes = source.as_bytes();
    if bytes[range.start] != b'<' {
        return Err(DocumentError::InvalidRootSpan);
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
    Err(DocumentError::InvalidRootSpan)
}

enum RootAttrValue {
    Exact(String),
    Number(f64),
    Vec2([f64; 2]),
    Vec3([f64; 3]),
}

impl RootAttrValue {
    fn formatted(&self) -> String {
        match self {
            Self::Exact(s) => s.clone(),
            Self::Number(v) => format_f64(*v),
            Self::Vec2([x, y]) => format!("{} {}", format_f64(*x), format_f64(*y)),
            Self::Vec3([r, g, b]) => {
                format!("{} {} {}", format_f64(*r), format_f64(*g), format_f64(*b))
            }
        }
    }
}

fn canonical_double_quoted(source: &str, attr: &roxmltree::Attribute<'_, '_>) -> bool {
    let raw = &source[attr.range()];
    raw == format!("{}=\"{}\"", attr.name(), attr.value())
}

/// Decodes a single raw XML attribute token (handling ASCII decimal/hex char refs)
/// without rewriting surrounding whitespace or untouched sibling tokens.
fn decode_single_numeric_token(raw_tok: &str) -> Option<f64> {
    if !raw_tok.contains('&') {
        return raw_tok.parse::<f64>().ok().filter(|v| v.is_finite());
    }
    let mut decoded = String::with_capacity(raw_tok.len());
    let mut rest = raw_tok;
    while let Some(amp) = rest.find('&') {
        decoded.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let semi = after.find(';')?;
        let ent = &after[..semi];
        let num = ent.strip_prefix('#')?;
        let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        let ch = char::from_u32(code)?;
        // Reject entity-encoded whitespace so raw token boundaries remain 1:1 with decoded tokens.
        if ch.is_ascii_whitespace() {
            return None;
        }
        decoded.push(ch);
        rest = &after[semi + 1..];
    }
    decoded.push_str(rest);
    decoded.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Losslessly splices only the changed numeric components of a vector root attribute
/// (`center`, `background`), preserving original quotes, separators (`\t`, `\r\n`, spaces),
/// and untouched components (including entity-encoded tokens like `&#x31;.00`).
/// Fails closed with `InvalidRootSpan` if the raw tokens cannot be mapped 1:1.
fn splice_vec_attr<const N: usize>(
    source: &str,
    attr: &roxmltree::Attribute<'_, '_>,
    new_vals: [f64; N],
) -> Result<Vec<(Range<usize>, String)>, DocumentError> {
    let Some((_, val_range, raw_val, _)) = raw_attr_parts(source, attr) else {
        return Err(DocumentError::InvalidRootSpan);
    };
    let Some(decoded_vals) = parse_vec_from_str::<N>(attr.value()) else {
        return Err(DocumentError::InvalidRootSpan);
    };
    if decoded_vals == new_vals {
        return Ok(Vec::new());
    }
    let Some(tok_ranges) = vec_token_ranges::<N>(raw_val) else {
        return Err(DocumentError::InvalidRootSpan);
    };
    let mut raw_decoded = [0.0; N];
    for (slot, r) in raw_decoded.iter_mut().zip(tok_ranges.iter()) {
        let Some(v) = decode_single_numeric_token(&raw_val[r.clone()]) else {
            return Err(DocumentError::InvalidRootSpan);
        };
        *slot = v;
    }
    if raw_decoded != decoded_vals {
        return Err(DocumentError::InvalidRootSpan);
    }
    let mut edits = Vec::new();
    for i in 0..N {
        if raw_decoded[i] != new_vals[i] {
            let start = val_range.start + tok_ranges[i].start;
            let end = val_range.start + tok_ranges[i].end;
            edits.push((start..end, format_f64(new_vals[i])));
        }
    }
    Ok(edits)
}

pub(crate) fn locate_palette_node<'a, 'input>(
    doc: &'a Document<'input>,
    layout: Layout,
    layer: Option<usize>,
) -> Result<Node<'a, 'input>, DocumentError> {
    let root = doc
        .root()
        .first_element_child()
        .ok_or(DocumentError::InvalidRootSpan)?;
    let container = match (layout, layer) {
        (Layout::Ordinary, None) => root,
        (Layout::Ordinary, Some(_)) => {
            return Err(DocumentError::InvalidPalette {
                reason: "ordinary flame does not take a layer index".to_owned(),
            });
        }
        (Layout::Layered, Some(target)) => element_children(root)
            .filter(|n| plain_name(*n) == Some("layer"))
            .nth(target)
            .ok_or_else(|| DocumentError::InvalidPalette {
                reason: format!("unknown layer index {target}"),
            })?,
        (Layout::Layered, None) => {
            return Err(DocumentError::InvalidPalette {
                reason: "layered flame requires an explicit layer index".to_owned(),
            });
        }
    };
    element_children(container)
        .find(|n| plain_name(*n) == Some("palette"))
        .ok_or_else(|| DocumentError::InvalidPalette {
            reason: "missing <palette> element".to_owned(),
        })
}

/// Decodes a 256-entry RGB `<palette>` using XML-decoded text (matching `rwildfire-cpu`),
/// supporting CRLF line endings, XML entities, and CDATA for display.
fn decode_palette_rgb(palette: Node<'_, '_>) -> Result<[[u8; 3]; 256], DocumentError> {
    if palette.attribute("count") != Some("256") || palette.attribute("format") != Some("RGB") {
        return Err(DocumentError::InvalidPalette {
            reason: "expected a 256-entry RGB palette".to_owned(),
        });
    }
    let mut hex = Vec::with_capacity(256 * 6);
    for child in palette.children() {
        if child.is_comment() {
            continue;
        }
        if !child.is_text() {
            return Err(DocumentError::InvalidPalette {
                reason: "palette must contain only hexadecimal text and comments".to_owned(),
            });
        }
        for &b in child.text().unwrap_or_default().as_bytes() {
            if b.is_ascii_whitespace() {
                continue;
            }
            if !b.is_ascii_hexdigit() {
                return Err(DocumentError::InvalidPalette {
                    reason: "palette must contain only hexadecimal digits".to_owned(),
                });
            }
            hex.push(b);
        }
    }
    if hex.len() != 256 * 6 {
        return Err(DocumentError::InvalidPalette {
            reason: format!(
                "palette must have 1536 hexadecimal digits, found {}",
                hex.len()
            ),
        });
    }
    let mut rgb = [[0u8; 3]; 256];
    for (entry_idx, entry) in rgb.iter_mut().enumerate() {
        let base = entry_idx * 6;
        for ch in 0..3 {
            let pair = [hex[base + ch * 2], hex[base + ch * 2 + 1]];
            let s = std::str::from_utf8(&pair).map_err(|_| DocumentError::InvalidPalette {
                reason: "invalid hex pair".to_owned(),
            })?;
            entry[ch] = u8::from_str_radix(s, 16).map_err(|_| DocumentError::InvalidPalette {
                reason: "invalid hex pair".to_owned(),
            })?;
        }
    }
    Ok(rgb)
}

/// Normalizes XML 1.0 end-of-line sequences (`\r\n` and standalone `\r` -> `\n`)
/// to compare raw `<palette>` slices against `roxmltree`'s normalized `child.text()`.
fn normalize_xml_newlines(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push('\n');
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else {
            let ch = raw[i..].chars().next().expect("valid utf-8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Extracts exact byte offsets for all 1536 hex digits of `<palette>` for lossless
/// in-place rotation. Supports CRLF/CR/LF line endings and XML comments; fails closed
/// on XML entities or CDATA inside `<palette>` so bytes are never corrupted.
pub(crate) fn extract_palette_hex_offsets(
    source: &str,
    palette: Node<'_, '_>,
) -> Result<Vec<usize>, DocumentError> {
    if palette.attribute("count") != Some("256") || palette.attribute("format") != Some("RGB") {
        return Err(DocumentError::InvalidPalette {
            reason: "expected a 256-entry RGB palette".to_owned(),
        });
    }
    let mut offsets = Vec::with_capacity(256 * 6);
    for child in palette.children() {
        if child.is_comment() {
            continue;
        }
        if !child.is_text() {
            return Err(DocumentError::InvalidPalette {
                reason: "palette must contain only hexadecimal text and comments".to_owned(),
            });
        }
        let range = child.range();
        if range.end > source.len()
            || !source.is_char_boundary(range.start)
            || !source.is_char_boundary(range.end)
        {
            return Err(DocumentError::InvalidPalette {
                reason: "invalid palette text byte span".to_owned(),
            });
        }
        let raw = &source[range.clone()];
        // Allow XML CRLF/CR newline normalization while rejecting entities (&) and CDATA.
        if raw.contains('&')
            || raw.contains("<![CDATA[")
            || child.text() != Some(normalize_xml_newlines(raw).as_str())
        {
            return Err(DocumentError::InvalidPalette {
                reason: "palette text with entities or CDATA cannot be safely rotated".to_owned(),
            });
        }
        for (rel, &b) in raw.as_bytes().iter().enumerate() {
            if b.is_ascii_whitespace() {
                continue;
            }
            if !b.is_ascii_hexdigit() {
                return Err(DocumentError::InvalidPalette {
                    reason: "palette must contain only hexadecimal digits".to_owned(),
                });
            }
            offsets.push(range.start + rel);
        }
    }
    if offsets.len() != 256 * 6 {
        return Err(DocumentError::InvalidPalette {
            reason: format!(
                "palette must have 1536 hexadecimal digits, found {}",
                offsets.len()
            ),
        });
    }
    Ok(offsets)
}

impl FlameDocument {
    /// Parses the root camera attributes with JWildfire 9.20 defaults.
    #[must_use]
    pub fn camera(&self) -> CameraSettings {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let Ok(doc) = Document::parse(&parsed) else {
            return CameraSettings {
                center: [0.0, 0.0],
                scale: 100.0,
                cam_zoom: 1.0,
                size: None,
                rotate: 0.0,
                cam_pitch: 0.0,
                cam_yaw: 0.0,
                cam_perspective: 0.0,
            };
        };
        let root = doc.root_element();
        let cam_perspective = parse_finite_attr(root, "cam_perspective")
            .or_else(|| parse_finite_attr(root, "cam_persp"))
            .unwrap_or(0.0);
        CameraSettings {
            center: parse_vec_attr::<2>(root, "center").unwrap_or([0.0, 0.0]),
            scale: parse_finite_attr(root, "scale")
                .filter(|&v| v > 0.0)
                .unwrap_or(100.0),
            cam_zoom: parse_finite_attr(root, "cam_zoom")
                .filter(|&v| v > 0.0)
                .unwrap_or(1.0),
            size: parse_size_attr(root),
            rotate: parse_finite_attr(root, "rotate").unwrap_or(0.0),
            cam_pitch: parse_finite_attr(root, "cam_pitch").unwrap_or(0.0),
            cam_yaw: parse_finite_attr(root, "cam_yaw").unwrap_or(0.0),
            cam_perspective,
        }
    }

    /// Parses the root tone-mapping and background attributes with JWildfire 9.20 defaults.
    #[must_use]
    pub fn tone(&self) -> ToneSettings {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let Ok(doc) = Document::parse(&parsed) else {
            return ToneSettings {
                brightness: 4.0,
                gamma: 4.0,
                gamma_threshold: 0.04,
                vibrancy: 1.0,
                saturation: 1.0,
                background: [0.0, 0.0, 0.0],
                background_type: None,
            };
        };
        let root = doc.root_element();
        ToneSettings {
            brightness: parse_finite_attr(root, "brightness").unwrap_or(4.0),
            gamma: parse_finite_attr(root, "gamma").unwrap_or(4.0),
            gamma_threshold: parse_finite_attr(root, "gamma_threshold").unwrap_or(0.04),
            vibrancy: parse_finite_attr(root, "vibrancy").unwrap_or(1.0),
            saturation: parse_finite_attr(root, "saturation").unwrap_or(1.0),
            background: parse_vec_attr::<3>(root, "background").unwrap_or([0.0, 0.0, 0.0]),
            background_type: root.attribute("background_type").map(str::to_owned),
        }
    }

    /// Parses solid rendering & lighting settings for a solid flame (`sld_render_enabled="1"`).
    /// Returns `None` for non-solid flames or malformed solid lighting headers.
    #[must_use]
    pub fn solid_lighting(&self) -> Option<SolidLightingSettings> {
        if !self.solid {
            return None;
        }
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed).ok()?;
        let root = doc.root_element();
        let shadow_type = match root.attribute("sld_render_shadow_type") {
            None | Some("OFF") => SolidShadowType::Off,
            Some("FAST") => SolidShadowType::Fast,
            Some("SMOOTH") => SolidShadowType::Smooth,
            Some(_) => return None,
        };
        let ao_enabled = match root.attribute("sld_render_ao_enabled") {
            None | Some("1") => true,
            Some("0") => false,
            Some(_) => return None,
        };
        let ao_intensity = parse_finite_attr(root, "sld_render_ao_intensity").unwrap_or(0.6);
        let shadow_smooth_radius =
            parse_finite_attr(root, "sld_render_shadow_smooth_radius").unwrap_or(1.0);
        let explicit_light_count = match root.attribute("sld_render_ligtht_count") {
            None => None,
            Some(raw) => {
                let count = canonical_index(raw)?;
                if count > MAX_SOLID_LIGHTS {
                    return None;
                }
                Some(count)
            }
        };
        for attr in root.attributes() {
            if attr.namespace().is_some() {
                continue;
            }
            if let Some(rest) = attr.name().strip_prefix("sld_render_light_") {
                let digits_start = rest
                    .rfind(|c: char| !c.is_ascii_digit())
                    .map_or(0, |pos| pos + 1);
                let index = canonical_index(&rest[digits_start..])?;
                let limit = explicit_light_count?;
                if index >= limit {
                    return None;
                }
            }
        }
        let lights = match explicit_light_count {
            None => vec![
                SolidLightSettings {
                    index: 0,
                    altitude: 55.0,
                    azimuth: -22.0,
                    intensity: 0.8,
                    cast_shadows: true,
                },
                SolidLightSettings {
                    index: 1,
                    altitude: 64.0,
                    azimuth: 55.0,
                    intensity: 0.6,
                    cast_shadows: false,
                },
            ],
            Some(count) => {
                let mut lights = Vec::with_capacity(count);
                for i in 0..count {
                    let cast_shadows =
                        match root.attribute(format!("sld_render_light_shadows{i}").as_str()) {
                            None | Some("1") => true,
                            Some("0") => false,
                            Some(_) => return None,
                        };
                    lights.push(SolidLightSettings {
                        index: i,
                        altitude: parse_finite_attr(root, &format!("sld_render_light_altitude{i}"))
                            .unwrap_or(0.0),
                        azimuth: parse_finite_attr(root, &format!("sld_render_light_azimuth{i}"))
                            .unwrap_or(0.0),
                        intensity: parse_finite_attr(
                            root,
                            &format!("sld_render_light_intensity{i}"),
                        )
                        .unwrap_or(0.5),
                        cast_shadows,
                    });
                }
                lights
            }
        };
        Some(SolidLightingSettings {
            shadow_type,
            ao_enabled,
            ao_intensity,
            shadow_smooth_radius,
            explicit_light_count,
            lights,
        })
    }

    /// Reads the 256 RGB colors from `<palette count="256" format="RGB">` for display
    /// (supports CRLF, entities, and CDATA identically to `rwildfire-cpu`).
    /// Pass `None` for ordinary flames or `Some(layer_index)` for layered flames.
    #[must_use]
    pub fn palette_rgb(&self, layer: Option<usize>) -> Option<[[u8; 3]; 256]> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed).ok()?;
        let palette = locate_palette_node(&doc, self.layout, layer).ok()?;
        decode_palette_rgb(palette).ok()
    }

    /// Checks whether the `<palette>` for `layer` can be losslessly rotated in-place.
    pub fn palette_rotatable(&self, layer: Option<usize>) -> Result<(), DocumentError> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let palette = locate_palette_node(&doc, self.layout, layer)?;
        let _ = extract_palette_hex_offsets(&self.source, palette)?;
        Ok(())
    }

    /// Losslessly rotates the 256-entry RGB `<palette>` by `steps` entries
    /// (positive shifts entries forward: `new[i] = old[(i - steps) mod 256]`).
    /// Preserves all whitespace, CRLF/LF line breaks, comments, hex digit casing,
    /// and every byte outside the palette's hex digits.
    pub fn rotate_palette(
        &mut self,
        layer: Option<usize>,
        steps: i32,
    ) -> Result<bool, DocumentError> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let palette = locate_palette_node(&doc, self.layout, layer)?;
        let offsets = extract_palette_hex_offsets(&self.source, palette)?;
        let shift = steps.rem_euclid(256) as usize;
        if shift == 0 {
            return Ok(false);
        }
        let orig_bytes = self.source.as_bytes();
        let mut entries = [[0u8; 6]; 256];
        for (i, slot) in entries.iter_mut().enumerate() {
            for d in 0..6 {
                slot[d] = orig_bytes[offsets[i * 6 + d]];
            }
        }
        let mut out = self.source.as_bytes().to_vec();
        let mut changed = false;
        for i in 0..256 {
            let src = entries[(i + 256 - shift) % 256];
            for d in 0..6 {
                let pos = offsets[i * 6 + d];
                if out[pos] != src[d] {
                    out[pos] = src[d];
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        let candidate = String::from_utf8(out).map_err(|_| DocumentError::InvalidPalette {
            reason: "palette rotation produced invalid UTF-8".to_owned(),
        })?;
        self.commit_root_candidate(candidate)
    }

    fn splice_root_attrs(
        &mut self,
        edits: &[(String, RootAttrValue)],
    ) -> Result<bool, DocumentError> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = doc
            .root()
            .first_element_child()
            .ok_or(DocumentError::InvalidRootSpan)?;
        let insert_at = find_root_insert_point(&self.source, root)?;

        let mut splices: Vec<(Range<usize>, String)> = Vec::new();
        let mut append_buf = String::new();

        for (key, value) in edits {
            // Only `sld_render_*` attributes require canonical double-quoted `key="value"` form
            // in `pixel_xml.rs`; non-solid root attributes preserve existing quote styles and tokens.
            let require_canonical = key.starts_with("sld_render_");
            if let Some(attr) = root.attribute_node(key.as_str()) {
                let canonical_ok =
                    !require_canonical || canonical_double_quoted(&self.source, &attr);
                match value {
                    RootAttrValue::Exact(target) => {
                        if attr.value() == target.as_str() && canonical_ok {
                            continue;
                        }
                        if require_canonical && !canonical_ok {
                            splices.push((attr.range(), format!("{key}=\"{target}\"")));
                        } else {
                            let Some((_, val_range, _, _)) = raw_attr_parts(&self.source, &attr)
                            else {
                                return Err(DocumentError::InvalidRootSpan);
                            };
                            splices.push((val_range, target.clone()));
                        }
                    }
                    RootAttrValue::Number(v) => {
                        let current = attr
                            .value()
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|n| n.is_finite());
                        if current == Some(*v) && canonical_ok {
                            continue;
                        }
                        let formatted = format_f64(*v);
                        if require_canonical && !canonical_ok {
                            splices.push((attr.range(), format!("{key}=\"{formatted}\"")));
                        } else {
                            let Some((_, val_range, _, _)) = raw_attr_parts(&self.source, &attr)
                            else {
                                return Err(DocumentError::InvalidRootSpan);
                            };
                            splices.push((val_range, formatted));
                        }
                    }
                    RootAttrValue::Vec2(vals) => {
                        splices.extend(splice_vec_attr(&self.source, &attr, *vals)?);
                    }
                    RootAttrValue::Vec3(vals) => {
                        splices.extend(splice_vec_attr(&self.source, &attr, *vals)?);
                    }
                }
            } else {
                append_buf.push(' ');
                append_buf.push_str(key);
                append_buf.push_str("=\"");
                append_buf.push_str(&value.formatted());
                append_buf.push('"');
            }
        }

        if splices.is_empty() && append_buf.is_empty() {
            return Ok(false);
        }
        if !append_buf.is_empty() {
            splices.push((insert_at..insert_at, append_buf));
        }
        let candidate = apply_splices(&self.source, splices)?;
        if candidate == self.source {
            return Ok(false);
        }
        self.commit_root_candidate(candidate)
    }

    fn root_has_unqualified_attr(&self, key: &str) -> bool {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        Document::parse(&parsed)
            .ok()
            .and_then(|d| {
                d.root()
                    .first_element_child()
                    .map(|r| r.attribute_node(key).is_some())
            })
            .unwrap_or(false)
    }

    fn effective_perspective_key(&self) -> &'static str {
        if self.root_has_unqualified_attr("cam_perspective") {
            "cam_perspective"
        } else {
            // Use `cam_persp` when it already exists or when neither alias exists
            // (matches JWildfire Flam3Writer and avoids injecting a duplicate alias).
            "cam_persp"
        }
    }

    fn validate_composed_scale(&self, scale: f64) -> Result<(), DocumentError> {
        if !scale.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "scale".to_owned(),
            });
        }
        if scale <= 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "scale",
                reason: "must be > 0".to_owned(),
            });
        }
        let cam_zoom = self.camera().cam_zoom;
        let composed = scale * cam_zoom;
        if !composed.is_finite() || composed <= 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "scale",
                reason: "scale * cam_zoom must be finite and > 0".to_owned(),
            });
        }
        Ok(())
    }

    pub(crate) fn commit_root_candidate(
        &mut self,
        candidate: String,
    ) -> Result<bool, DocumentError> {
        let analysis = analyze(&candidate)?;
        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(true)
    }

    /// Sets camera center (`center="x y"`).
    pub fn set_center(&mut self, center: [f64; 2]) -> Result<bool, DocumentError> {
        if !center.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "center".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("center") && center == [0.0, 0.0] {
            return Ok(false);
        }
        self.splice_root_attrs(&[("center".to_owned(), RootAttrValue::Vec2(center))])
    }

    /// Pans the camera center by `(dx, dy)`.
    pub fn pan_camera(&mut self, dx: f64, dy: f64) -> Result<bool, DocumentError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "center".to_owned(),
            });
        }
        let cur = self.camera().center;
        let next = [cur[0] + dx, cur[1] + dy];
        if !next.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "center".to_owned(),
            });
        }
        self.set_center(next)
    }

    /// Sets camera scale (`scale > 0` and `scale * cam_zoom` finite and `> 0`).
    pub fn set_scale(&mut self, scale: f64) -> Result<bool, DocumentError> {
        self.validate_composed_scale(scale)?;
        self.splice_root_attrs(&[("scale".to_owned(), RootAttrValue::Number(scale))])
    }

    /// Multiplies the current camera scale by `factor > 0`.
    pub fn zoom_camera(&mut self, factor: f64) -> Result<bool, DocumentError> {
        if !factor.is_finite() || factor <= 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "scale",
                reason: "zoom factor must be finite and > 0".to_owned(),
            });
        }
        let next = self.camera().scale * factor;
        self.validate_composed_scale(next)?;
        self.set_scale(next)
    }

    /// Sets camera roll rotation in degrees (`rotate`).
    pub fn set_rotate(&mut self, degrees: f64) -> Result<bool, DocumentError> {
        if !degrees.is_finite() || !(degrees * std::f64::consts::PI).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "rotate".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("rotate") && degrees == 0.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("rotate".to_owned(), RootAttrValue::Number(degrees))])
    }

    /// Sets camera pitch in radians (`cam_pitch`).
    pub fn set_cam_pitch(&mut self, radians: f64) -> Result<bool, DocumentError> {
        if !radians.is_finite() || !(radians * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_pitch".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("cam_pitch") && radians == 0.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("cam_pitch".to_owned(), RootAttrValue::Number(radians))])
    }

    /// Sets camera yaw in radians (`cam_yaw`).
    pub fn set_cam_yaw(&mut self, radians: f64) -> Result<bool, DocumentError> {
        if !radians.is_finite() || !(radians * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_yaw".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("cam_yaw") && radians == 0.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("cam_yaw".to_owned(), RootAttrValue::Number(radians))])
    }

    /// Sets camera yaw and pitch atomically in radians (single undo entry for orbit drags).
    pub fn set_camera_orbit(
        &mut self,
        yaw_radians: f64,
        pitch_radians: f64,
    ) -> Result<bool, DocumentError> {
        if !yaw_radians.is_finite() || !(yaw_radians * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_yaw".to_owned(),
            });
        }
        if !pitch_radians.is_finite() || !(pitch_radians * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_pitch".to_owned(),
            });
        }
        let mut edits = Vec::new();
        if self.root_has_unqualified_attr("cam_yaw") || yaw_radians != 0.0 {
            edits.push(("cam_yaw".to_owned(), RootAttrValue::Number(yaw_radians)));
        }
        if self.root_has_unqualified_attr("cam_pitch") || pitch_radians != 0.0 {
            edits.push(("cam_pitch".to_owned(), RootAttrValue::Number(pitch_radians)));
        }
        if edits.is_empty() {
            return Ok(false);
        }
        self.splice_root_attrs(&edits)
    }

    /// Sets camera perspective (edits `cam_perspective` if present, otherwise `cam_persp`,
    /// avoiding duplicate aliases).
    pub fn set_cam_perspective(&mut self, perspective: f64) -> Result<bool, DocumentError> {
        if !perspective.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_perspective".to_owned(),
            });
        }
        let key = self.effective_perspective_key();
        if !self.root_has_unqualified_attr(key) && perspective == 0.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[(key.to_owned(), RootAttrValue::Number(perspective))])
    }

    /// Atomically applies camera fields in one undo step (e.g. Reset Camera).
    pub fn set_camera(&mut self, cam: CameraSettings) -> Result<bool, DocumentError> {
        if !cam.center.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "center".to_owned(),
            });
        }
        self.validate_composed_scale(cam.scale)?;
        if !cam.rotate.is_finite() || !(cam.rotate * std::f64::consts::PI).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "rotate".to_owned(),
            });
        }
        if !cam.cam_pitch.is_finite() || !(cam.cam_pitch * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_pitch".to_owned(),
            });
        }
        if !cam.cam_yaw.is_finite() || !(cam.cam_yaw * 180.0).is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_yaw".to_owned(),
            });
        }
        if !cam.cam_perspective.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "cam_perspective".to_owned(),
            });
        }
        let current = self.camera();
        let mut edits = Vec::new();
        if self.root_has_unqualified_attr("center") || cam.center != current.center {
            edits.push(("center".to_owned(), RootAttrValue::Vec2(cam.center)));
        }
        if self.root_has_unqualified_attr("scale") || cam.scale != current.scale {
            edits.push(("scale".to_owned(), RootAttrValue::Number(cam.scale)));
        }
        if self.root_has_unqualified_attr("rotate") || cam.rotate != current.rotate {
            edits.push(("rotate".to_owned(), RootAttrValue::Number(cam.rotate)));
        }
        if self.root_has_unqualified_attr("cam_pitch") || cam.cam_pitch != current.cam_pitch {
            edits.push(("cam_pitch".to_owned(), RootAttrValue::Number(cam.cam_pitch)));
        }
        if self.root_has_unqualified_attr("cam_yaw") || cam.cam_yaw != current.cam_yaw {
            edits.push(("cam_yaw".to_owned(), RootAttrValue::Number(cam.cam_yaw)));
        }
        let persp_key = self.effective_perspective_key();
        if self.root_has_unqualified_attr(persp_key)
            || cam.cam_perspective != current.cam_perspective
        {
            edits.push((
                persp_key.to_owned(),
                RootAttrValue::Number(cam.cam_perspective),
            ));
        }
        if edits.is_empty() {
            return Ok(false);
        }
        self.splice_root_attrs(&edits)
    }

    /// Sets tone-mapping brightness (`brightness >= 0`).
    pub fn set_brightness(&mut self, brightness: f64) -> Result<bool, DocumentError> {
        if !brightness.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "brightness".to_owned(),
            });
        }
        if brightness < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "brightness",
                reason: "must be >= 0".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("brightness") && brightness == 4.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("brightness".to_owned(), RootAttrValue::Number(brightness))])
    }

    /// Sets tone-mapping gamma (`gamma >= 0` for ordinary flames, `gamma > 0` for solid flames).
    pub fn set_gamma(&mut self, gamma: f64) -> Result<bool, DocumentError> {
        if !gamma.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "gamma".to_owned(),
            });
        }
        if self.solid && gamma <= 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "gamma",
                reason: "solid flames require gamma > 0".to_owned(),
            });
        }
        if gamma < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "gamma",
                reason: "must be >= 0".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("gamma") && gamma == 4.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("gamma".to_owned(), RootAttrValue::Number(gamma))])
    }

    /// Sets tone-mapping gamma threshold (`gamma_threshold >= 0`).
    pub fn set_gamma_threshold(&mut self, threshold: f64) -> Result<bool, DocumentError> {
        if !threshold.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "gamma_threshold".to_owned(),
            });
        }
        if threshold < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "gamma_threshold",
                reason: "must be >= 0".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("gamma_threshold") && threshold == 0.04 {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "gamma_threshold".to_owned(),
            RootAttrValue::Number(threshold),
        )])
    }

    /// Sets tone-mapping vibrancy (`vibrancy >= 0`).
    pub fn set_vibrancy(&mut self, vibrancy: f64) -> Result<bool, DocumentError> {
        if !vibrancy.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "vibrancy".to_owned(),
            });
        }
        if vibrancy < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "vibrancy",
                reason: "must be >= 0".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("vibrancy") && vibrancy == 1.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("vibrancy".to_owned(), RootAttrValue::Number(vibrancy))])
    }

    /// Sets color saturation (`saturation >= 0`).
    pub fn set_saturation(&mut self, saturation: f64) -> Result<bool, DocumentError> {
        if !saturation.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "saturation".to_owned(),
            });
        }
        if saturation < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "saturation",
                reason: "must be >= 0".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("saturation") && saturation == 1.0 {
            return Ok(false);
        }
        self.splice_root_attrs(&[("saturation".to_owned(), RootAttrValue::Number(saturation))])
    }

    /// Sets single-color background RGB (`background="r g b"` with channels in `0..=1`).
    pub fn set_background(&mut self, rgb: [f64; 3]) -> Result<bool, DocumentError> {
        if !rgb.iter().all(|v| v.is_finite()) {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "background".to_owned(),
            });
        }
        if !rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err(DocumentError::InvalidRootValue {
                attribute: "background",
                reason: "channels must be within 0..=1".to_owned(),
            });
        }
        if !self.root_has_unqualified_attr("background") && rgb == [0.0, 0.0, 0.0] {
            return Ok(false);
        }
        self.splice_root_attrs(&[("background".to_owned(), RootAttrValue::Vec3(rgb))])
    }

    /// Explicitly switches `background_type` to `"SINGLE_COLOR"` so single-color
    /// `background` RGB edits take effect on flames that previously used a gradient.
    pub fn set_single_color_background_mode(&mut self) -> Result<bool, DocumentError> {
        if self.tone().background_type.as_deref() == Some("SINGLE_COLOR") {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "background_type".to_owned(),
            RootAttrValue::Exact("SINGLE_COLOR".to_owned()),
        )])
    }

    fn require_solid(&self) -> Result<SolidLightingSettings, DocumentError> {
        if !self.solid {
            return Err(DocumentError::NotSolidDocument);
        }
        self.solid_lighting()
            .ok_or_else(|| DocumentError::InvalidRootValue {
                attribute: "sld_render_enabled",
                reason: "malformed solid lighting attributes".to_owned(),
            })
    }

    fn check_active_shadowmap_size(&self) -> Result<(), DocumentError> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = doc.root_element();
        if let Some(raw) = root.attribute("sld_render_shadowmap_size") {
            let size = raw
                .parse::<i32>()
                .map_err(|_| DocumentError::InvalidRootValue {
                    attribute: "sld_render_shadowmap_size",
                    reason: "must be a positive integer".to_owned(),
                })?;
            if size <= 0 {
                return Err(DocumentError::InvalidRootValue {
                    attribute: "sld_render_shadowmap_size",
                    reason: "must be > 0 when shadows are active".to_owned(),
                });
            }
        }
        Ok(())
    }

    /// Sets solid shadow type (`OFF`, `FAST`, or `SMOOTH`) on a solid flame.
    pub fn set_solid_shadow_type(
        &mut self,
        shadow_type: SolidShadowType,
    ) -> Result<bool, DocumentError> {
        let lighting = self.require_solid()?;
        if shadow_type == SolidShadowType::Smooth && lighting.shadow_smooth_radius < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "sld_render_shadow_smooth_radius",
                reason: "must be >= 0 before enabling SMOOTH shadows".to_owned(),
            });
        }
        if shadow_type != SolidShadowType::Off && lighting.lights.iter().any(|l| l.cast_shadows) {
            self.check_active_shadowmap_size()?;
        }
        if lighting.shadow_type == shadow_type {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "sld_render_shadow_type".to_owned(),
            RootAttrValue::Exact(shadow_type.as_str().to_owned()),
        )])
    }

    /// Enables or disables solid ambient occlusion (`sld_render_ao_enabled`).
    pub fn set_solid_ao_enabled(&mut self, enabled: bool) -> Result<bool, DocumentError> {
        let lighting = self.require_solid()?;
        if lighting.ao_enabled == enabled {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "sld_render_ao_enabled".to_owned(),
            RootAttrValue::Exact(if enabled { "1" } else { "0" }.to_owned()),
        )])
    }

    /// Sets solid ambient occlusion intensity (`sld_render_ao_intensity >= 0`).
    pub fn set_solid_ao_intensity(&mut self, intensity: f64) -> Result<bool, DocumentError> {
        let lighting = self.require_solid()?;
        if !intensity.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "sld_render_ao_intensity".to_owned(),
            });
        }
        if intensity < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "sld_render_ao_intensity",
                reason: "must be >= 0".to_owned(),
            });
        }
        if lighting.ao_intensity == intensity {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "sld_render_ao_intensity".to_owned(),
            RootAttrValue::Number(intensity),
        )])
    }

    /// Sets solid smooth-shadow radius (`sld_render_shadow_smooth_radius >= 0`).
    pub fn set_solid_shadow_smooth_radius(&mut self, radius: f64) -> Result<bool, DocumentError> {
        let lighting = self.require_solid()?;
        if !radius.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "sld_render_shadow_smooth_radius".to_owned(),
            });
        }
        if radius < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "sld_render_shadow_smooth_radius",
                reason: "must be >= 0".to_owned(),
            });
        }
        if lighting.shadow_smooth_radius == radius {
            return Ok(false);
        }
        self.splice_root_attrs(&[(
            "sld_render_shadow_smooth_radius".to_owned(),
            RootAttrValue::Number(radius),
        )])
    }

    fn set_solid_light_field(
        &mut self,
        index: usize,
        field: &str,
        value: RootAttrValue,
    ) -> Result<bool, DocumentError> {
        let lighting = self.require_solid()?;
        let count = lighting.lights.len();
        if index >= count {
            return Err(DocumentError::InvalidLightIndex { index, count });
        }
        if field == "shadows" {
            if let RootAttrValue::Exact(ref flag) = value {
                if flag == "1" && lighting.shadow_type != SolidShadowType::Off {
                    self.check_active_shadowmap_size()?;
                }
            }
        }
        let target_key = format!("sld_render_light_{field}{index}");
        if lighting.explicit_light_count.is_some() {
            if !self.root_has_unqualified_attr(&target_key) {
                let light = lighting.lights[index];
                let matches_default = match (field, &value) {
                    ("altitude", RootAttrValue::Number(v)) => *v == light.altitude,
                    ("azimuth", RootAttrValue::Number(v)) => *v == light.azimuth,
                    ("intensity", RootAttrValue::Number(v)) => *v == light.intensity,
                    ("shadows", RootAttrValue::Exact(s)) => (*s == "1") == light.cast_shadows,
                    _ => false,
                };
                if matches_default {
                    return Ok(false);
                }
            }
            return self.splice_root_attrs(&[(target_key, value)]);
        }
        // When `sld_render_ligtht_count` is omitted, JWildfire uses 2 default lights and
        // rwildfire-cpu rejects orphan `sld_render_light_*` attributes without an explicit count.
        // Materialize both default lights atomically with the edited field overriding its default.
        let mut edits: Vec<(String, RootAttrValue)> = vec![
            (
                "sld_render_ligtht_count".to_owned(),
                RootAttrValue::Exact("2".to_owned()),
            ),
            (
                "sld_render_light_altitude0".to_owned(),
                RootAttrValue::Number(55.0),
            ),
            (
                "sld_render_light_azimuth0".to_owned(),
                RootAttrValue::Number(-22.0),
            ),
            (
                "sld_render_light_intensity0".to_owned(),
                RootAttrValue::Number(0.8),
            ),
            (
                "sld_render_light_red0".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_green0".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_blue0".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_shadows0".to_owned(),
                RootAttrValue::Exact("1".to_owned()),
            ),
            (
                "sld_render_light_shadow_intensity0".to_owned(),
                RootAttrValue::Number(0.8),
            ),
            (
                "sld_render_light_altitude1".to_owned(),
                RootAttrValue::Number(64.0),
            ),
            (
                "sld_render_light_azimuth1".to_owned(),
                RootAttrValue::Number(55.0),
            ),
            (
                "sld_render_light_intensity1".to_owned(),
                RootAttrValue::Number(0.6),
            ),
            (
                "sld_render_light_red1".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_green1".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_blue1".to_owned(),
                RootAttrValue::Number(1.0),
            ),
            (
                "sld_render_light_shadows1".to_owned(),
                RootAttrValue::Exact("0".to_owned()),
            ),
            (
                "sld_render_light_shadow_intensity1".to_owned(),
                RootAttrValue::Number(0.7),
            ),
        ];
        if let Some((_, slot)) = edits.iter_mut().find(|(k, _)| k == &target_key) {
            let unchanged = match (&*slot, &value) {
                (RootAttrValue::Number(a), RootAttrValue::Number(b)) => a == b,
                (RootAttrValue::Exact(a), RootAttrValue::Exact(b)) => a == b,
                _ => false,
            };
            if unchanged {
                return Ok(false);
            }
            *slot = value;
        }
        self.splice_root_attrs(&edits)
    }

    /// Sets light altitude in degrees (`sld_render_light_altitude{index}`).
    pub fn set_solid_light_altitude(
        &mut self,
        index: usize,
        degrees: f64,
    ) -> Result<bool, DocumentError> {
        if !degrees.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: format!("sld_render_light_altitude{index}"),
            });
        }
        self.set_solid_light_field(index, "altitude", RootAttrValue::Number(degrees))
    }

    /// Sets light azimuth in degrees (`sld_render_light_azimuth{index}`).
    pub fn set_solid_light_azimuth(
        &mut self,
        index: usize,
        degrees: f64,
    ) -> Result<bool, DocumentError> {
        if !degrees.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: format!("sld_render_light_azimuth{index}"),
            });
        }
        self.set_solid_light_field(index, "azimuth", RootAttrValue::Number(degrees))
    }

    /// Sets light intensity (`sld_render_light_intensity{index} >= 0`).
    pub fn set_solid_light_intensity(
        &mut self,
        index: usize,
        intensity: f64,
    ) -> Result<bool, DocumentError> {
        if !intensity.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: format!("sld_render_light_intensity{index}"),
            });
        }
        if intensity < 0.0 {
            return Err(DocumentError::InvalidRootValue {
                attribute: "sld_render_light_intensity",
                reason: "must be >= 0".to_owned(),
            });
        }
        self.set_solid_light_field(index, "intensity", RootAttrValue::Number(intensity))
    }

    /// Sets whether light `index` casts shadows (`sld_render_light_shadows{index}`).
    pub fn set_solid_light_cast_shadows(
        &mut self,
        index: usize,
        cast: bool,
    ) -> Result<bool, DocumentError> {
        self.set_solid_light_field(
            index,
            "shadows",
            RootAttrValue::Exact(if cast { "1" } else { "0" }.to_owned()),
        )
    }
}
