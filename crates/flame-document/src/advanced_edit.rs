// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless XML editors for `<finalxform>`, post-affine (`post`), 3D affine planes
//! (`yzCoefs`/`zxCoefs`), direct `chaos` matrix cells, and layered `<jwf-flame>` layers.

use crate::generate::{format_palette_hex, generate_palette_rgb};
use crate::xform_edit::{
    apply_splices, attribute_delete_span, element_delete_span, find_closing_tag_start,
    find_opening_tag_insert_point, line_indent_at, newline_of, raw_attr_parts,
};
use crate::{
    analyze, locate_transform, parse_coefs, sanitize_indexed_xform_attrs, AffineVertex,
    DocumentError, FlameDocument, Layout, TransformId,
};
use roxmltree::{Document, Node};
use std::ops::Range;

/// Maximum number of `<layer>` elements admitted by `rwildfire-cpu`.
pub const MAX_LAYERS: usize = 16;

/// Metadata for a single `<layer>` element in a layered `<jwf-flame>` document.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerInfo {
    /// Zero-based layer index in document order.
    pub index: usize,
    /// Layer compositing weight (`weight` attribute, default `1.0`).
    pub weight: f64,
    /// Layer sampling density (`density` attribute, default `1.0`).
    pub density: f64,
    /// Whether the layer is visible (`visible != "0"`).
    pub visible: bool,
    /// Number of ordinary `<xform>` children in this layer.
    pub xform_count: usize,
    /// Whether this layer contains at least one `<finalxform>` element.
    pub has_final_xform: bool,
}

fn format_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else {
        v.to_string()
    }
}

fn format_coefs(coefs: [f64; 6]) -> String {
    format!(
        "{} {} {} {} {} {}",
        format_num(coefs[0]),
        format_num(coefs[1]),
        format_num(coefs[2]),
        format_num(coefs[3]),
        format_num(coefs[4]),
        format_num(coefs[5]),
    )
}

/// Detects the newline convention (`\r\n` vs `\n`) nearest to `offset` in `source`,
/// falling back to the document-level convention if no local newline precedes `offset`.
fn local_newline_at(source: &str, offset: usize) -> &'static str {
    let clamped = offset.min(source.len());
    if let Some(pos) = source[..clamped].rfind('\n') {
        if pos > 0 && source.as_bytes()[pos - 1] == b'\r' {
            return "\r\n";
        }
        return "\n";
    }
    if let Some(rel) = source[clamped..].find('\n') {
        let pos = clamped + rel;
        if pos > 0 && source.as_bytes()[pos - 1] == b'\r' {
            return "\r\n";
        }
        return "\n";
    }
    newline_of(source)
}

/// Decodes one XML character/entity unit at `raw[cursor..]` into `(decoded_char, next_cursor)`.
fn decode_xml_unit(raw: &str, cursor: usize) -> Option<(char, usize)> {
    let rest = raw.get(cursor..)?;
    let ch = rest.chars().next()?;
    if ch == '&' {
        if let Some(semi) = rest.find(';') {
            let entity = &rest[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(c) = decoded {
                return Some((c, cursor + semi + 1));
            }
        }
    }
    Some((ch, cursor + ch.len_utf8()))
}

/// Splits an XML raw attribute value into `(raw_byte_span, decoded_token)` pairs
/// using XML entity decoding and Unicode `char::is_whitespace()` boundaries (matching
/// `roxmltree` + `str::split_whitespace()`), so individual tokens can be spliced in-place
/// without disturbing untouched entity spellings or whitespace separators.
pub(crate) fn decoded_token_spans(raw: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    let mut cur_start: Option<usize> = None;
    let mut cur_end = 0usize;
    let mut cur_tok = String::new();
    while let Some((ch, next)) = decode_xml_unit(raw, cursor) {
        if ch.is_whitespace() {
            if let Some(start) = cur_start.take() {
                out.push((start..cur_end, std::mem::take(&mut cur_tok)));
            }
        } else {
            if cur_start.is_none() {
                cur_start = Some(cursor);
            }
            cur_end = next;
            cur_tok.push(ch);
        }
        cursor = next;
    }
    if let Some(start) = cur_start {
        out.push((start..cur_end, cur_tok));
    }
    out
}

fn locate_container<'a, 'input>(
    root: Node<'a, 'input>,
    layout: Layout,
    layer: Option<usize>,
    layer_count: usize,
) -> Result<Node<'a, 'input>, DocumentError> {
    match (layout, layer) {
        (Layout::Ordinary, None) => Ok(root),
        (Layout::Ordinary, Some(_)) => Err(DocumentError::NotLayeredDocument),
        (Layout::Layered, Some(l)) if l < layer_count => root
            .children()
            .filter(|c| {
                c.is_element()
                    && c.tag_name().namespace().is_none()
                    && c.tag_name().name() == "layer"
            })
            .nth(l)
            .ok_or(DocumentError::InvalidLayerIndex {
                index: l,
                count: layer_count,
            }),
        (Layout::Layered, Some(l)) => Err(DocumentError::InvalidLayerIndex {
            index: l,
            count: layer_count,
        }),
        (Layout::Layered, None) => Err(DocumentError::InvalidLayerIndex {
            index: 0,
            count: layer_count,
        }),
    }
}

fn splice_6_tuple_attr(
    doc: &mut FlameDocument,
    id: TransformId,
    attr_name: &'static str,
    next: [f64; 6],
) -> Result<bool, DocumentError> {
    if !next.iter().all(|v| v.is_finite()) {
        return Err(DocumentError::NonFiniteCoefs);
    }
    if doc.transform(id).is_none() {
        return Err(DocumentError::UnknownTransform(id));
    }
    let parsed = sanitize_indexed_xform_attrs(&doc.source);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc
        .root()
        .first_element_child()
        .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
    let node = locate_transform(root, doc.layout, id)?;

    let existing = node
        .attributes()
        .find(|attr| raw_attr_parts(&doc.source, attr).is_some_and(|(n, _, _, _)| n == attr_name));

    let mut candidate = doc.source.clone();
    if let Some(attr) = existing {
        let (_, val_range, raw_val, _) =
            raw_attr_parts(&doc.source, &attr).ok_or(DocumentError::InvalidAttributeSpan {
                transform: id,
                attribute: attr_name,
            })?;
        // Parse decoded value and map back to exact raw token spans so untouched
        // tokens (including entity-encoded numbers and multi-space separators) survive intact.
        if let Ok(cur) = parse_coefs(attr.value()) {
            if cur == next {
                return Ok(false);
            }
            let spans = decoded_token_spans(raw_val);
            if spans.len() == 6 {
                for idx in (0..6).rev() {
                    if cur[idx] != next[idx] {
                        let start = val_range.start + spans[idx].0.start;
                        let end = val_range.start + spans[idx].0.end;
                        candidate.replace_range(start..end, &format_num(next[idx]));
                    }
                }
            } else {
                candidate.replace_range(val_range, &format_coefs(next));
            }
        } else {
            // Explicit repair of a malformed 6-tuple attribute.
            candidate.replace_range(val_range, &format_coefs(next));
        }
    } else {
        let insert_at = find_opening_tag_insert_point(&doc.source, node, id)?;
        candidate.insert_str(
            insert_at,
            &format!(" {attr_name}=\"{}\"", format_coefs(next)),
        );
    }

    let analysis = analyze(&candidate)?;
    let updated = analysis
        .find_transform(id)
        .ok_or(DocumentError::UnknownTransform(id))?;
    let verified = match attr_name {
        "coefs" => updated.coefs(),
        "post" => updated.post_coefs(),
        "yzCoefs" => updated.yz_coefs(),
        "zxCoefs" => updated.zx_coefs(),
        _ => None,
    };
    if analysis.layout != doc.layout
        || analysis.transforms.len() != doc.transforms.len()
        || analysis.final_transforms.len() != doc.final_transforms.len()
        || verified != Some(next)
    {
        return Err(DocumentError::EditNotApplied);
    }

    let previous = std::mem::replace(&mut doc.source, candidate);
    doc.undo.push(previous);
    doc.redo.clear();
    doc.install(analysis);
    doc.revision += 1;
    Ok(true)
}

fn clear_xform_attr(
    doc: &mut FlameDocument,
    id: TransformId,
    attr_name: &'static str,
) -> Result<bool, DocumentError> {
    if doc.transform(id).is_none() {
        return Err(DocumentError::UnknownTransform(id));
    }
    let parsed = sanitize_indexed_xform_attrs(&doc.source);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc
        .root()
        .first_element_child()
        .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
    let node = locate_transform(root, doc.layout, id)?;
    let Some(attr) = node
        .attributes()
        .find(|attr| raw_attr_parts(&doc.source, attr).is_some_and(|(n, _, _, _)| n == attr_name))
    else {
        return Ok(false);
    };
    let span = attribute_delete_span(&doc.source, node.range().start, &attr, id)?;
    let candidate = apply_splices(&doc.source, vec![(span, String::new())])?;
    let analysis = analyze(&candidate)?;
    let updated = analysis
        .find_transform(id)
        .ok_or(DocumentError::UnknownTransform(id))?;
    if analysis.layout != doc.layout
        || analysis.transforms.len() != doc.transforms.len()
        || analysis.final_transforms.len() != doc.final_transforms.len()
        || updated.attributes().iter().any(|a| a.name == attr_name)
    {
        return Err(DocumentError::EditNotApplied);
    }

    let previous = std::mem::replace(&mut doc.source, candidate);
    doc.undo.push(previous);
    doc.redo.clear();
    doc.install(analysis);
    doc.revision += 1;
    Ok(true)
}

fn parse_chaos_row_from_xml(
    xml: &str,
    layout: Layout,
    from: TransformId,
    expected_len: usize,
) -> Result<Vec<f64>, DocumentError> {
    let parsed = sanitize_indexed_xform_attrs(xml);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc
        .root()
        .first_element_child()
        .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
    let node = locate_transform(root, layout, from)?;
    let Some(attr) = node
        .attributes()
        .find(|a| raw_attr_parts(xml, a).is_some_and(|(name, _, _, _)| name == "chaos"))
    else {
        return Ok(vec![1.0; expected_len]);
    };
    let tokens: Vec<&str> = attr.value().split_whitespace().collect();
    if tokens.len() != expected_len {
        return Err(DocumentError::MalformedChaos {
            reason: format!(
                "expected {expected_len} chaos entries, found {}",
                tokens.len()
            ),
        });
    }
    let mut row = Vec::with_capacity(expected_len);
    for tok in tokens {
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
        row.push(v);
    }
    Ok(row)
}

fn set_layer_unit_scalar(
    doc: &mut FlameDocument,
    layer: usize,
    attr_name: &'static str,
    value: f64,
) -> Result<bool, DocumentError> {
    if doc.layout != Layout::Layered {
        return Err(DocumentError::NotLayeredDocument);
    }
    if !value.is_finite() {
        return Err(DocumentError::NonFiniteNumber {
            attribute: attr_name.to_owned(),
        });
    }
    if !(0.0..=1.0).contains(&value) {
        return Err(DocumentError::InvalidRootValue {
            attribute: attr_name,
            reason: format!("layer {attr_name} must be within 0..=1"),
        });
    }
    if layer >= doc.layer_count {
        return Err(DocumentError::InvalidLayerIndex {
            index: layer,
            count: doc.layer_count,
        });
    }

    let parsed = sanitize_indexed_xform_attrs(&doc.source);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc
        .root()
        .first_element_child()
        .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
    let layer_node = locate_container(root, doc.layout, Some(layer), doc.layer_count)?;
    let dummy_id = TransformId::layered(layer, 0);

    let existing = layer_node
        .attributes()
        .find(|attr| raw_attr_parts(&doc.source, attr).is_some_and(|(n, _, _, _)| n == attr_name));

    let mut candidate = doc.source.clone();
    if let Some(attr) = existing {
        let (_, val_range, _, _) =
            raw_attr_parts(&doc.source, &attr).ok_or(DocumentError::InvalidRootSpan)?;
        if let Ok(cur) = attr.value().trim().parse::<f64>() {
            if cur.is_finite() && cur == value {
                return Ok(false);
            }
        }
        candidate.replace_range(val_range, &format_num(value));
    } else {
        let insert_at = find_opening_tag_insert_point(&doc.source, layer_node, dummy_id)
            .map_err(|_| DocumentError::InvalidRootSpan)?;
        candidate.insert_str(
            insert_at,
            &format!(" {attr_name}=\"{}\"", format_num(value)),
        );
    }

    let analysis = analyze(&candidate)?;
    let verified = analysis.layers.get(layer).map(|info| match attr_name {
        "weight" => info.weight,
        "density" => info.density,
        _ => f64::NAN,
    });
    if analysis.layout != Layout::Layered
        || analysis.layer_count != doc.layer_count
        || verified != Some(value)
    {
        return Err(DocumentError::EditNotApplied);
    }

    let previous = std::mem::replace(&mut doc.source, candidate);
    doc.undo.push(previous);
    doc.redo.clear();
    doc.install(analysis);
    doc.revision += 1;
    Ok(true)
}

impl FlameDocument {
    pub(crate) fn insert_or_replace_final_coefs(
        &mut self,
        id: TransformId,
        coefs: [f64; 6],
    ) -> Result<bool, DocumentError> {
        splice_6_tuple_attr(self, id, "coefs", coefs)
    }

    // -------------------------------------------------------------------------
    // <finalxform> lifecycle
    // -------------------------------------------------------------------------

    /// Inserts a default `<finalxform>` (`color="0" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1"`)
    /// into the addressed container (`None` for ordinary flames, `Some(layer)` for layered flames).
    /// Fails closed if a `<finalxform>` already exists in that container.
    pub fn add_final_transform(
        &mut self,
        layer: Option<usize>,
    ) -> Result<TransformId, DocumentError> {
        let target_id = match (self.layout, layer) {
            (Layout::Ordinary, None) => TransformId::ordinary_final(),
            (Layout::Ordinary, Some(_)) => return Err(DocumentError::NotLayeredDocument),
            (Layout::Layered, Some(l)) if l < self.layer_count => TransformId::layered_final(l),
            (Layout::Layered, Some(l)) => {
                return Err(DocumentError::InvalidLayerIndex {
                    index: l,
                    count: self.layer_count,
                });
            }
            (Layout::Layered, None) => {
                return Err(DocumentError::InvalidLayerIndex {
                    index: 0,
                    count: self.layer_count,
                });
            }
        };
        if self.final_transform(layer).is_some() {
            return Err(DocumentError::FinalTransformAlreadyExists);
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let container = locate_container(root, self.layout, layer, self.layer_count)?;
        if container.children().any(|c| {
            c.is_element()
                && c.tag_name().namespace().is_none()
                && c.tag_name().name() == "finalxform"
        }) {
            return Err(DocumentError::FinalTransformAlreadyExists);
        }

        let existing_xforms: Vec<Node<'_, '_>> = container
            .children()
            .filter(|c| {
                c.is_element()
                    && c.tag_name().namespace().is_none()
                    && c.tag_name().name() == "xform"
            })
            .collect();
        let template = r#"<finalxform color="0" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1" />"#;

        let splice = if let Some(last) = existing_xforms.last() {
            let r = last.range();
            if r.end > self.source.len() || !self.source.is_char_boundary(r.end) {
                return Err(DocumentError::InvalidElementSpan(target_id));
            }
            let nl = local_newline_at(&self.source, r.end);
            let indent = line_indent_at(&self.source, r.start);
            (r.end..r.end, format!("{nl}{indent}{template}"))
        } else {
            let cr = container.range();
            if cr.start >= cr.end
                || cr.end > self.source.len()
                || !self.source.is_char_boundary(cr.start)
                || !self.source.is_char_boundary(cr.end)
            {
                return Err(DocumentError::InvalidElementSpan(target_id));
            }
            let nl = local_newline_at(&self.source, cr.end);
            let slice = &self.source[cr.clone()];
            if slice.ends_with("/>") {
                let tag_name = container.tag_name().name();
                let open_end = cr.end - 2;
                let close_indent = line_indent_at(&self.source, cr.start);
                let indent = format!("{close_indent}  ");
                (
                    open_end..cr.end,
                    format!(">{nl}{indent}{template}{nl}{close_indent}</{tag_name}>"),
                )
            } else {
                let close_start =
                    find_closing_tag_start(&self.source, cr.clone(), container.tag_name().name())
                        .ok_or(DocumentError::InvalidElementSpan(target_id))?;
                let line_start = self.source[..close_start].rfind('\n').map_or(0, |p| p + 1);
                let close_leading = &self.source[line_start..close_start];
                let close_on_own_line =
                    close_leading.bytes().all(|b| b == b' ' || b == b'\t') && line_start > cr.start;
                let indent = format!("{}  ", line_indent_at(&self.source, cr.start));
                if close_on_own_line {
                    (line_start..line_start, format!("{indent}{template}{nl}"))
                } else {
                    (
                        close_start..close_start,
                        format!("{nl}{indent}{template}{nl}"),
                    )
                }
            }
        };

        let candidate = apply_splices(&self.source, vec![splice])?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len() + 1
            || analysis.find_transform(target_id).is_none()
        {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(target_id)
    }

    /// Removes a specific `<finalxform>` element addressed by `id`.
    /// Returns `Err(UnknownTransform)` if `id` is not a `<finalxform>` or does not exist.
    pub fn remove_final_transform_by_id(&mut self, id: TransformId) -> Result<(), DocumentError> {
        if !id.is_final() || self.transform(id).is_none() {
            return Err(DocumentError::UnknownTransform(id));
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_transform(root, self.layout, id)?;
        let r = node.range();
        if r.start >= r.end
            || r.end > self.source.len()
            || !self.source.is_char_boundary(r.start)
            || !self.source.is_char_boundary(r.end)
        {
            return Err(DocumentError::InvalidElementSpan(id));
        }
        let span = element_delete_span(&self.source, r);
        let candidate = apply_splices(&self.source, vec![(span, String::new())])?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() + 1 != self.final_transforms.len()
        {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(())
    }

    /// Removes the first `<finalxform>` element from the addressed container.
    /// Returns `Ok(false)` when no `<finalxform>` exists in that container.
    pub fn remove_final_transform(&mut self, layer: Option<usize>) -> Result<bool, DocumentError> {
        let target_id = match (self.layout, layer) {
            (Layout::Ordinary, None) => TransformId::ordinary_final(),
            (Layout::Ordinary, Some(_)) => return Err(DocumentError::NotLayeredDocument),
            (Layout::Layered, Some(l)) if l < self.layer_count => TransformId::layered_final(l),
            (Layout::Layered, Some(l)) => {
                return Err(DocumentError::InvalidLayerIndex {
                    index: l,
                    count: self.layer_count,
                });
            }
            (Layout::Layered, None) => {
                return Err(DocumentError::InvalidLayerIndex {
                    index: 0,
                    count: self.layer_count,
                });
            }
        };
        if self.transform(target_id).is_none() {
            return Ok(false);
        }
        self.remove_final_transform_by_id(target_id)?;
        Ok(true)
    }

    // -------------------------------------------------------------------------
    // Post-affine (`post`) & 3D affine planes (`yzCoefs`, `zxCoefs`)
    // -------------------------------------------------------------------------

    /// Sets or inserts the 2×3 post-affine `post="a b c d e f"` attribute on `<xform>` or `<finalxform>`.
    pub fn set_post_coefs(
        &mut self,
        id: TransformId,
        coefs: [f64; 6],
    ) -> Result<bool, DocumentError> {
        splice_6_tuple_attr(self, id, "post", coefs)
    }

    /// Removes the `post` attribute from `<xform>` or `<finalxform>`, restoring implicit identity.
    pub fn clear_post_coefs(&mut self, id: TransformId) -> Result<bool, DocumentError> {
        clear_xform_attr(self, id, "post")
    }

    /// Translates the post-affine origin by `(dx, dy)` (starting from identity if `post` is unset).
    pub fn translate_post(
        &mut self,
        id: TransformId,
        dx: f64,
        dy: f64,
    ) -> Result<bool, DocumentError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(DocumentError::NonFiniteTranslation);
        }
        let base = self
            .transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?
            .post_coefs()
            .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        if dx == 0.0 && dy == 0.0 {
            return Ok(false);
        }
        let next = [
            base[0],
            base[1],
            base[2],
            base[3],
            base[4] + dx,
            base[5] + dy,
        ];
        if !next[4].is_finite() || !next[5].is_finite() {
            return Err(DocumentError::NonFiniteTranslation);
        }
        self.set_post_coefs(id, next)
    }

    /// Rotates the post-affine X and Y basis vectors by `radians` around its origin.
    pub fn rotate_post(&mut self, id: TransformId, radians: f64) -> Result<bool, DocumentError> {
        if !radians.is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        let [a, b, c, d, e, f] = self
            .transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?
            .post_coefs()
            .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let (sin, cos) = radians.sin_cos();
        let next = [
            a * cos - b * sin,
            a * sin + b * cos,
            c * cos - d * sin,
            c * sin + d * cos,
            e,
            f,
        ];
        self.set_post_coefs(id, next)
    }

    /// Scales the post-affine X and Y basis vectors by `(sx, sy)`.
    pub fn scale_post(&mut self, id: TransformId, sx: f64, sy: f64) -> Result<bool, DocumentError> {
        if !sx.is_finite() || !sy.is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        let [a, b, c, d, e, f] = self
            .transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?
            .post_coefs()
            .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        self.set_post_coefs(id, [a * sx, b * sx, c * sy, d * sy, e, f])
    }

    /// Moves a single vertex of the post-affine triangle while keeping the other two fixed.
    /// Uses delta arithmetic for `Origin` so large origins (e.g. `1e17`) never suffer
    /// catastrophic cancellation on a no-op or small edit.
    pub fn set_post_vertex(
        &mut self,
        id: TransformId,
        vertex: AffineVertex,
        position: [f64; 2],
    ) -> Result<bool, DocumentError> {
        if !position[0].is_finite() || !position[1].is_finite() {
            return Err(DocumentError::NonFiniteCoefs);
        }
        let tf = self
            .transform(id)
            .ok_or(DocumentError::UnknownTransform(id))?;
        let base = tf.post_coefs().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let [a, b, c, d, e, f] = base;
        let next = match vertex {
            AffineVertex::Origin => {
                if position == [e, f] {
                    return Ok(false);
                }
                let dx = position[0] - e;
                let dy = position[1] - f;
                [a - dx, b - dy, c - dx, d - dy, position[0], position[1]]
            }
            AffineVertex::XAxis => {
                if position == [e + a, f + b] {
                    return Ok(false);
                }
                [position[0] - e, position[1] - f, c, d, e, f]
            }
            AffineVertex::YAxis => {
                if position == [e + c, f + d] {
                    return Ok(false);
                }
                [a, b, position[0] - e, position[1] - f, e, f]
            }
        };
        if next == base {
            return Ok(false);
        }
        self.set_post_coefs(id, next)
    }

    /// Sets or inserts the 3D YZ-plane `yzCoefs="a b c d e f"` attribute on `<xform>` or `<finalxform>`.
    pub fn set_yz_coefs(
        &mut self,
        id: TransformId,
        coefs: [f64; 6],
    ) -> Result<bool, DocumentError> {
        splice_6_tuple_attr(self, id, "yzCoefs", coefs)
    }

    /// Removes the `yzCoefs` attribute from `<xform>` or `<finalxform>`.
    pub fn clear_yz_coefs(&mut self, id: TransformId) -> Result<bool, DocumentError> {
        clear_xform_attr(self, id, "yzCoefs")
    }

    /// Sets or inserts the 3D ZX-plane `zxCoefs="a b c d e f"` attribute on `<xform>` or `<finalxform>`.
    pub fn set_zx_coefs(
        &mut self,
        id: TransformId,
        coefs: [f64; 6],
    ) -> Result<bool, DocumentError> {
        splice_6_tuple_attr(self, id, "zxCoefs", coefs)
    }

    /// Removes the `zxCoefs` attribute from `<xform>` or `<finalxform>`.
    pub fn clear_zx_coefs(&mut self, id: TransformId) -> Result<bool, DocumentError> {
        clear_xform_attr(self, id, "zxCoefs")
    }

    // -------------------------------------------------------------------------
    // Direct `chaos` matrix editing
    // -------------------------------------------------------------------------

    /// Returns the outgoing `chaos` weight row for ordinary `<xform>` `from`,
    /// defaulting to all `1.0`s (length = number of ordinary `<xform>`s in `from`'s container)
    /// when `chaos` is omitted. Fails closed on `<finalxform>` or malformed `chaos` rows.
    pub fn chaos_row(&self, from: TransformId) -> Result<Vec<f64>, DocumentError> {
        if from.is_final() || self.transform(from).is_none() {
            return Err(DocumentError::UnknownTransform(from));
        }
        let n = self
            .transforms
            .iter()
            .filter(|t| t.id().layer() == from.layer())
            .count();
        parse_chaos_row_from_xml(&self.source, self.layout, from, n)
    }

    /// Sets a single cell `(from, to_index)` in the `chaos` transition matrix (`weight >= 0.0`, finite),
    /// preserving all untouched tokens (including entity spellings) and whitespace separators.
    /// Verifies the candidate row completely BEFORE modifying the document or undo/redo history.
    pub fn set_chaos_weight(
        &mut self,
        from: TransformId,
        to_index: usize,
        weight: f64,
    ) -> Result<bool, DocumentError> {
        if !weight.is_finite() {
            return Err(DocumentError::NonFiniteNumber {
                attribute: "chaos".to_owned(),
            });
        }
        if weight < 0.0 {
            return Err(DocumentError::InvalidTransformValue {
                attribute: "chaos",
                reason: "chaos weight must be non-negative".to_owned(),
            });
        }
        let row = self.chaos_row(from)?;
        if to_index >= row.len() {
            return Err(DocumentError::MalformedChaos {
                reason: format!(
                    "target xform index {to_index} out of range (0..{})",
                    row.len()
                ),
            });
        }
        if row[to_index] == weight {
            return Ok(false);
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_transform(root, self.layout, from)?;

        let mut expected_row = row.clone();
        expected_row[to_index] = weight;

        let mut candidate = self.source.clone();
        if let Some(attr) = node.attributes().find(|a| {
            raw_attr_parts(&self.source, a).is_some_and(|(name, _, _, _)| name == "chaos")
        }) {
            let (_, val_range, raw_val, _) =
                raw_attr_parts(&self.source, &attr).ok_or(DocumentError::InvalidAttributeSpan {
                    transform: from,
                    attribute: "chaos",
                })?;
            let spans = decoded_token_spans(raw_val);
            if spans.len() == row.len() {
                let tok = &spans[to_index].0;
                let start = val_range.start + tok.start;
                let end = val_range.start + tok.end;
                candidate.replace_range(start..end, &format_num(weight));
            } else {
                let joined = expected_row
                    .iter()
                    .map(|&v| format_num(v))
                    .collect::<Vec<_>>()
                    .join(" ");
                candidate.replace_range(val_range, &joined);
            }
        } else {
            let joined = expected_row
                .iter()
                .map(|&v| format_num(v))
                .collect::<Vec<_>>()
                .join(" ");
            let insert_at = find_opening_tag_insert_point(&self.source, node, from)?;
            candidate.insert_str(insert_at, &format!(" chaos=\"{joined}\""));
        }

        // Verify the entire candidate document and chaos row BEFORE touching self or undo/redo.
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
        {
            return Err(DocumentError::EditNotApplied);
        }
        let verified_row =
            parse_chaos_row_from_xml(&candidate, analysis.layout, from, expected_row.len())
                .map_err(|_| DocumentError::EditNotApplied)?;
        if verified_row != expected_row {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(true)
    }

    /// Removes the `chaos` attribute from ordinary `<xform>` `from` in a single undo step,
    /// restoring JWildfire's default all-`1.0` transition weights.
    /// Returns `Ok(false)` if `from` has no `chaos` attribute.
    pub fn clear_chaos_row(&mut self, from: TransformId) -> Result<bool, DocumentError> {
        if from.is_final() || self.transform(from).is_none() {
            return Err(DocumentError::UnknownTransform(from));
        }
        clear_xform_attr(self, from, "chaos")
    }

    // -------------------------------------------------------------------------
    // Layered `<jwf-flame>` Layer Manager
    // -------------------------------------------------------------------------

    /// Sets `<layer weight="...">` (`0.0..=1.0`) on a layered `<jwf-flame>` document.
    pub fn set_layer_weight(&mut self, layer: usize, weight: f64) -> Result<bool, DocumentError> {
        set_layer_unit_scalar(self, layer, "weight", weight)
    }

    /// Sets `<layer density="...">` (`0.0..=1.0`) on a layered `<jwf-flame>` document.
    pub fn set_layer_density(&mut self, layer: usize, density: f64) -> Result<bool, DocumentError> {
        set_layer_unit_scalar(self, layer, "density", density)
    }

    /// Appends a new visible `<layer>` (with one default `<xform>` and a 256-entry RGB `<palette>`)
    /// to a layered `<jwf-flame>` document, capped at [`MAX_LAYERS`] (`16`).
    pub fn add_layer(&mut self) -> Result<usize, DocumentError> {
        if self.layout != Layout::Layered {
            return Err(DocumentError::NotLayeredDocument);
        }
        if self.layer_count >= MAX_LAYERS {
            return Err(DocumentError::TooManyLayers { max: MAX_LAYERS });
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let existing_layers: Vec<Node<'_, '_>> = root
            .children()
            .filter(|c| {
                c.is_element()
                    && c.tag_name().namespace().is_none()
                    && c.tag_name().name() == "layer"
            })
            .collect();
        let new_index = existing_layers.len();

        let build_layer = |indent: &str, nl: &str| {
            let pal_hex = format_palette_hex(&generate_palette_rgb(
                0x1A7E_0001u64.wrapping_add(new_index as u64),
            ))
            .replace('\n', nl);
            let inner = format!("{indent}  ");
            format!(
                "{indent}<layer weight=\"1\" density=\"1\" visible=\"1\">{nl}\
{inner}<xform weight=\"1\" color=\"0.5\" symmetry=\"0.2\" coefs=\"0.6 0 0 0.6 0 0\" linear3D=\"1\" />{nl}\
{inner}<palette count=\"256\" format=\"RGB\">{nl}\
{pal_hex}{nl}\
{inner}</palette>{nl}\
{indent}</layer>"
            )
        };

        let splice = if let Some(last) = existing_layers.last() {
            let r = last.range();
            if r.end > self.source.len() || !self.source.is_char_boundary(r.end) {
                return Err(DocumentError::InvalidRootSpan);
            }
            let nl = local_newline_at(&self.source, r.end);
            let indent = line_indent_at(&self.source, r.start);
            (r.end..r.end, format!("{nl}{}", build_layer(indent, nl)))
        } else {
            let rr = root.range();
            if rr.start >= rr.end
                || rr.end > self.source.len()
                || !self.source.is_char_boundary(rr.start)
                || !self.source.is_char_boundary(rr.end)
            {
                return Err(DocumentError::InvalidRootSpan);
            }
            let nl = local_newline_at(&self.source, rr.end);
            let slice = &self.source[rr.clone()];
            if slice.ends_with("/>") {
                let open_end = rr.end - 2;
                let close_indent = line_indent_at(&self.source, rr.start);
                let indent = format!("{close_indent}  ");
                (
                    open_end..rr.end,
                    format!(
                        ">{nl}{}{nl}{close_indent}</jwf-flame>",
                        build_layer(&indent, nl)
                    ),
                )
            } else {
                let close_start = find_closing_tag_start(&self.source, rr.clone(), "jwf-flame")
                    .ok_or(DocumentError::InvalidRootSpan)?;
                let line_start = self.source[..close_start].rfind('\n').map_or(0, |p| p + 1);
                let close_leading = &self.source[line_start..close_start];
                let close_on_own_line =
                    close_leading.bytes().all(|b| b == b' ' || b == b'\t') && line_start > rr.start;
                let indent = format!("{}  ", line_indent_at(&self.source, rr.start));
                if close_on_own_line {
                    (
                        line_start..line_start,
                        format!("{}{nl}", build_layer(&indent, nl)),
                    )
                } else {
                    (
                        close_start..close_start,
                        format!("{nl}{}{nl}", build_layer(&indent, nl)),
                    )
                }
            }
        };

        let candidate = apply_splices(&self.source, vec![splice])?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != Layout::Layered || analysis.layer_count != self.layer_count + 1 {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(new_index)
    }

    /// Duplicates `<layer>` at `layer` immediately after itself, preserving exact raw XML bytes.
    pub fn duplicate_layer(&mut self, layer: usize) -> Result<usize, DocumentError> {
        if self.layout != Layout::Layered {
            return Err(DocumentError::NotLayeredDocument);
        }
        if layer >= self.layer_count {
            return Err(DocumentError::InvalidLayerIndex {
                index: layer,
                count: self.layer_count,
            });
        }
        if self.layer_count >= MAX_LAYERS {
            return Err(DocumentError::TooManyLayers { max: MAX_LAYERS });
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_container(root, self.layout, Some(layer), self.layer_count)?;
        let r = node.range();
        if r.start >= r.end
            || r.end > self.source.len()
            || !self.source.is_char_boundary(r.start)
            || !self.source.is_char_boundary(r.end)
        {
            return Err(DocumentError::InvalidRootSpan);
        }
        let indent = line_indent_at(&self.source, r.start);
        let nl = local_newline_at(&self.source, r.end);
        let dup_xml = &self.source[r.clone()];
        let candidate = apply_splices(
            &self.source,
            vec![(r.end..r.end, format!("{nl}{indent}{dup_xml}"))],
        )?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != Layout::Layered || analysis.layer_count != self.layer_count + 1 {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(layer + 1)
    }

    /// Deletes `<layer>` at `layer`, refusing to delete the last remaining layer.
    pub fn delete_layer(&mut self, layer: usize) -> Result<(), DocumentError> {
        if self.layout != Layout::Layered {
            return Err(DocumentError::NotLayeredDocument);
        }
        if layer >= self.layer_count {
            return Err(DocumentError::InvalidLayerIndex {
                index: layer,
                count: self.layer_count,
            });
        }
        if self.layer_count <= 1 {
            return Err(DocumentError::CannotDeleteLastLayer);
        }

        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let xml_doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let root = xml_doc
            .root()
            .first_element_child()
            .ok_or_else(|| DocumentError::UnsupportedRoot("missing root element".to_owned()))?;
        let node = locate_container(root, self.layout, Some(layer), self.layer_count)?;
        let r = node.range();
        if r.start >= r.end
            || r.end > self.source.len()
            || !self.source.is_char_boundary(r.start)
            || !self.source.is_char_boundary(r.end)
        {
            return Err(DocumentError::InvalidRootSpan);
        }
        let span = element_delete_span(&self.source, r);
        let candidate = apply_splices(&self.source, vec![(span, String::new())])?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != Layout::Layered || analysis.layer_count + 1 != self.layer_count {
            return Err(DocumentError::EditNotApplied);
        }

        let previous = std::mem::replace(&mut self.source, candidate);
        self.undo.push(previous);
        self.redo.clear();
        self.install(analysis);
        self.revision += 1;
        Ok(())
    }
}
