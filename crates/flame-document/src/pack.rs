// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless multi-flame `<flames>` pack analysis, selection, duplication,
//! deletion, and reordering for `FlameDocument`.

use crate::xform_edit::{apply_splices, line_indent_at, newline_of};
use crate::{
    analyze, display_tag, element_children, plain_name, sanitize_indexed_xform_attrs, Analysis,
    Diagnostic, DocumentError, FlameDocument, HistoryStep, Layout, MAX_DOCUMENT_BYTES,
};
use roxmltree::{Document, Node};
use std::ops::Range;

/// Maximum number of `<flame>` / `<jwf-flame>` entries admitted inside a `<flames>` pack.
pub const MAX_PACK_FLAMES: usize = 64;

/// Summary metadata for one flame entry in a standalone document or `<flames>` pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackFlameInfo {
    /// Zero-based index among `<flame>` / `<jwf-flame>` entries in document order.
    pub index: usize,
    /// Optional `name` attribute on the `<flame>` / `<jwf-flame>` root element.
    pub name: Option<String>,
    /// Layout of this entry (`Ordinary` for `<flame>`, `Layered` for `<jwf-flame>`).
    pub layout: Layout,
    /// Whether this entry carries `sld_render_enabled="1"`.
    pub solid: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct PackState {
    pub(crate) full_xml: String,
    pub(crate) active_index: usize,
    pub(crate) active_range: Range<usize>,
    pub(crate) flame_ranges: Vec<Range<usize>>,
    pub(crate) pack_namespaces: Vec<(String, String)>,
    /// Byte offset inside the active element where `inherited_xmlns` was synthetically
    /// inserted into `FlameDocument::source` (right after `<flame` or `<jwf-flame`).
    pub(crate) synthetic_xmlns_offset: usize,
    /// Synthetic ` xmlns:prefix="uri"` string inherited from `<flames>` so `source`
    /// parses standalone without mutating saved bytes in `full_xml`.
    pub(crate) inherited_xmlns: String,
    pub(crate) flames: Vec<PackFlameInfo>,
}

pub(crate) struct ParsedDocument {
    pub(crate) active_source: String,
    pub(crate) pack: Option<PackState>,
    pub(crate) standalone_info: PackFlameInfo,
    pub(crate) analysis: Analysis,
}

fn validate_element_range(xml: &str, range: &Range<usize>) -> Result<(), DocumentError> {
    if range.start >= range.end
        || range.end > xml.len()
        || !xml.is_char_boundary(range.start)
        || !xml.is_char_boundary(range.end)
    {
        return Err(DocumentError::InvalidRootSpan);
    }
    let bytes = xml.as_bytes();
    if bytes[range.start] != b'<' || bytes[range.end - 1] != b'>' {
        return Err(DocumentError::InvalidRootSpan);
    }
    Ok(())
}

fn flame_info_from_node(index: usize, node: Node<'_, '_>) -> Option<PackFlameInfo> {
    let layout = match plain_name(node)? {
        "flame" => Layout::Ordinary,
        "jwf-flame" => Layout::Layered,
        _ => return None,
    };
    let name = node
        .attribute("name")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let solid = node.attribute("sld_render_enabled") == Some("1");
    Some(PackFlameInfo {
        index,
        name,
        layout,
        solid,
    })
}

fn escape_xml_attr(uri: &str) -> String {
    let mut out = String::with_capacity(uri.len());
    for ch in uri.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
    out
}

/// Checks whether the opening tag of `element_xml` already declares `xmlns:<prefix>=`
/// as an actual attribute name (ignoring anything inside quoted attribute values).
fn opening_tag_declares_xmlns(element_xml: &str, prefix: &str) -> bool {
    let bytes = element_xml.as_bytes();
    let Some(mut i) = opening_tag_name_end(element_xml) else {
        return false;
    };
    let target = format!("xmlns:{prefix}");
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let attr_name = &element_xml[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let has_eq = i < bytes.len() && bytes[i] == b'=';
        if has_eq {
            if attr_name == target {
                return true;
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
        }
    }
    false
}

/// Builds the synthetic ` xmlns:prefix="uri"` attribute string inherited from `<flames>`
/// that is not already declared on `child_xml`'s own opening tag.
fn build_inherited_xmlns_from_pairs(namespaces: &[(String, String)], child_xml: &str) -> String {
    let mut out = String::new();
    for (prefix, uri) in namespaces {
        if prefix == "xml" || opening_tag_declares_xmlns(child_xml, prefix) {
            continue;
        }
        out.push_str(" xmlns:");
        out.push_str(prefix);
        out.push_str("=\"");
        out.push_str(&escape_xml_attr(uri));
        out.push('"');
    }
    out
}

fn inject_inherited_xmlns(
    raw: &str,
    namespaces: &[(String, String)],
) -> Result<(String, usize, String), DocumentError> {
    let inherited = build_inherited_xmlns_from_pairs(namespaces, raw);
    if inherited.is_empty() {
        return Ok((raw.to_owned(), 0, inherited));
    }
    let offset = opening_tag_name_end(raw).ok_or(DocumentError::InvalidRootSpan)?;
    let mut injected = String::with_capacity(raw.len() + inherited.len());
    injected.push_str(&raw[..offset]);
    injected.push_str(&inherited);
    injected.push_str(&raw[offset..]);
    Ok((injected, offset, inherited))
}

/// Returns the byte offset immediately after the opening tag name (`<flame` -> 6, `<jwf-flame` -> 10).
fn opening_tag_name_end(element_xml: &str) -> Option<usize> {
    if !element_xml.starts_with('<') {
        return None;
    }
    let bytes = element_xml.as_bytes();
    let mut i = 1usize;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/'
    {
        i += 1;
    }
    (i > 1).then_some(i)
}

/// Strips the synthetic inherited `xmlns:*` slice inserted into `FlameDocument::source`
/// so saved pack XML bytes never gain injected namespace declarations.
pub(crate) fn strip_synthetic_xmlns(
    candidate: &str,
    offset: usize,
    inherited_xmlns: &str,
) -> Result<String, DocumentError> {
    if inherited_xmlns.is_empty() {
        return Ok(candidate.to_owned());
    }
    let end = offset
        .checked_add(inherited_xmlns.len())
        .ok_or(DocumentError::EditNotApplied)?;
    if end > candidate.len()
        || !candidate.is_char_boundary(offset)
        || !candidate.is_char_boundary(end)
        || &candidate[offset..end] != inherited_xmlns
    {
        return Err(DocumentError::EditNotApplied);
    }
    let mut stripped = String::with_capacity(candidate.len() - inherited_xmlns.len());
    stripped.push_str(&candidate[..offset]);
    stripped.push_str(&candidate[end..]);
    Ok(stripped)
}

/// Analyzes either a standalone `<flame>`/`<jwf-flame>` or a `<flames>` pack,
/// selecting entry `active_index` as the editable active flame.
pub(crate) fn parse_full_document(
    xml: &str,
    active_index: usize,
) -> Result<ParsedDocument, DocumentError> {
    if xml.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::DocumentTooLarge {
            max: MAX_DOCUMENT_BYTES,
        });
    }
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
    match root.tag_name().name() {
        "flame" | "jwf-flame" => {
            if active_index != 0 {
                return Err(DocumentError::InvalidFlameIndex {
                    index: active_index,
                    count: 1,
                });
            }
            let analysis = analyze(xml)?;
            let standalone_info =
                flame_info_from_node(0, root).ok_or(DocumentError::InvalidRootSpan)?;
            Ok(ParsedDocument {
                active_source: xml.to_owned(),
                pack: None,
                standalone_info,
                analysis,
            })
        }
        "flames" => {
            let mut flames = Vec::new();
            let mut ranges = Vec::new();
            // Record pack-level unsupported elements with their source offset so we can
            // interleave them with the active flame's diagnostics in exact document order.
            let mut pack_diags: Vec<(usize, Diagnostic)> = Vec::new();
            for child in element_children(root) {
                if let Some(info) = flame_info_from_node(flames.len(), child) {
                    if flames.len() >= MAX_PACK_FLAMES {
                        return Err(DocumentError::TooManyPackFlames {
                            max: MAX_PACK_FLAMES,
                        });
                    }
                    let range = child.range();
                    validate_element_range(xml, &range)?;
                    flames.push(info);
                    ranges.push(range);
                } else {
                    pack_diags.push((
                        child.range().start,
                        Diagnostic::UnsupportedElement {
                            path: "flames".to_owned(),
                            name: display_tag(child),
                        },
                    ));
                }
            }
            if flames.is_empty() {
                return Err(DocumentError::EmptyPack);
            }
            if active_index >= flames.len() {
                return Err(DocumentError::InvalidFlameIndex {
                    index: active_index,
                    count: flames.len(),
                });
            }
            let pack_namespaces: Vec<(String, String)> = root
                .namespaces()
                .filter_map(|ns| {
                    let prefix = ns.name()?;
                    (prefix != "xml").then(|| (prefix.to_owned(), ns.uri().to_owned()))
                })
                .collect();
            let active_range = ranges[active_index].clone();
            let raw_active = &xml[active_range.clone()];
            let (active_source, synthetic_xmlns_offset, inherited_xmlns) =
                inject_inherited_xmlns(raw_active, &pack_namespaces)?;
            let mut analysis = analyze(&active_source)?;
            if !pack_diags.is_empty() {
                let mut combined =
                    Vec::with_capacity(pack_diags.len() + analysis.diagnostics.len());
                let mut inserted_active = false;
                for (pos, diag) in pack_diags {
                    if !inserted_active && pos > active_range.start {
                        combined.append(&mut analysis.diagnostics);
                        inserted_active = true;
                    }
                    combined.push(diag);
                }
                if !inserted_active {
                    combined.append(&mut analysis.diagnostics);
                }
                analysis.diagnostics = combined;
            }
            let standalone_info = flames[active_index].clone();
            let pack = PackState {
                full_xml: xml.to_owned(),
                active_index,
                active_range,
                flame_ranges: ranges,
                pack_namespaces,
                synthetic_xmlns_offset,
                inherited_xmlns,
                flames,
            };
            Ok(ParsedDocument {
                active_source,
                pack: Some(pack),
                standalone_info,
                analysis,
            })
        }
        _ => Err(DocumentError::UnsupportedRoot(display_tag(root))),
    }
}

fn collect_pack_flame_ranges(xml: &str) -> Result<Vec<Range<usize>>, DocumentError> {
    let parsed_xml = sanitize_indexed_xform_attrs(xml);
    let document = Document::parse(&parsed_xml)
        .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = document
        .root()
        .first_element_child()
        .ok_or(DocumentError::InvalidRootSpan)?;
    if plain_name(root) != Some("flames") {
        return Err(DocumentError::InvalidRootSpan);
    }
    let mut ranges = Vec::new();
    for child in element_children(root) {
        if matches!(plain_name(child), Some("flame" | "jwf-flame")) {
            let range = child.range();
            validate_element_range(xml, &range)?;
            ranges.push(range);
        }
    }
    Ok(ranges)
}

/// Computes the exact deletion span for a `<flame>` / `<jwf-flame>` child inside `<flames>`.
///
/// Only removes leading indentation and a trailing newline when the element is the sole
/// non-whitespace content on its line (nothing non-whitespace before `range.start` on the
/// same line, and only horizontal whitespace + newline after `range.end`); otherwise deletes
/// ONLY `range` so inline comments, adjacent elements, and surrounding lines stay intact.
fn pack_flame_delete_span(source: &str, range: Range<usize>) -> Range<usize> {
    let bytes = source.as_bytes();
    let mut line_start = range.start;
    while line_start > 0 && matches!(bytes[line_start - 1], b' ' | b'\t') {
        line_start -= 1;
    }
    let starts_clean_line =
        line_start == 0 || bytes[line_start - 1] == b'\n' || bytes[line_start - 1] == b'\r';

    let mut line_end = range.end;
    while line_end < bytes.len() && matches!(bytes[line_end], b' ' | b'\t') {
        line_end += 1;
    }
    let ends_with_crlf =
        line_end + 1 < bytes.len() && bytes[line_end] == b'\r' && bytes[line_end + 1] == b'\n';
    let ends_with_lf = line_end < bytes.len() && bytes[line_end] == b'\n';
    let ends_with_cr = !ends_with_crlf && line_end < bytes.len() && bytes[line_end] == b'\r';
    let ends_clean_line = ends_with_crlf || ends_with_lf || ends_with_cr || line_end == bytes.len();

    if starts_clean_line && ends_clean_line {
        let end = if ends_with_crlf {
            line_end + 2
        } else if ends_with_lf || ends_with_cr {
            line_end + 1
        } else {
            line_end
        };
        line_start..end
    } else {
        range
    }
}

impl FlameDocument {
    /// Whether this document is a multi-flame `<flames>` pack.
    #[must_use]
    pub const fn is_pack(&self) -> bool {
        self.pack.is_some()
    }

    /// Summary metadata for every flame entry in this document (1 entry for standalone
    /// `<flame>` / `<jwf-flame>`, `1..=MAX_PACK_FLAMES` entries for `<flames>` packs).
    #[must_use]
    pub fn pack_flames(&self) -> &[PackFlameInfo] {
        match &self.pack {
            Some(pack) => &pack.flames,
            None => std::slice::from_ref(&self.standalone_info),
        }
    }

    /// Zero-based index of the currently active flame entry (`0` for standalone documents).
    #[must_use]
    pub const fn active_flame_index(&self) -> usize {
        match &self.pack {
            Some(pack) => pack.active_index,
            None => 0,
        }
    }

    /// Self-contained XML of the active flame (`<flame>...</flame>` or `<jwf-flame>...</jwf-flame>`),
    /// carrying any inherited `<flames xmlns:...>` declarations so it can be passed directly to
    /// `rwildfire-cpu` without mutating the saved bytes in [`Self::xml`].
    #[must_use]
    pub fn active_flame_xml(&self) -> &str {
        &self.source
    }

    /// Zero-allocation slice of the raw `<flame>` / `<jwf-flame>` element at `index` inside
    /// the document (before inherited `<flames xmlns:...>` injection), or `None` if out of bounds.
    /// Pair with [`Self::pack_namespaces`] when hashing entries without materializing full XML.
    #[must_use]
    pub fn pack_flame_raw_xml(&self, index: usize) -> Option<&str> {
        let Some(pack) = &self.pack else {
            return (index == 0).then_some(self.source.as_str());
        };
        let range = pack.flame_ranges.get(index)?.clone();
        pack.full_xml.get(range)
    }

    /// Prefixed `xmlns` declarations defined on the outer `<flames>` wrapper (empty for
    /// standalone documents).
    #[must_use]
    pub fn pack_namespaces(&self) -> &[(String, String)] {
        match &self.pack {
            Some(pack) => &pack.pack_namespaces,
            None => &[],
        }
    }

    /// Returns self-contained XML for the flame entry at `index` (carrying any inherited
    /// `<flames xmlns:...>` declarations), or `None` if `index` is out of bounds.
    /// Useful for rendering background pack thumbnails or enqueuing all pack flames
    /// without switching the active editable entry.
    #[must_use]
    pub fn pack_flame_xml(&self, index: usize) -> Option<String> {
        let Some(pack) = &self.pack else {
            return (index == 0).then(|| self.source.clone());
        };
        if index == pack.active_index {
            return Some(self.source.clone());
        }
        let range = pack.flame_ranges.get(index)?.clone();
        let raw = pack.full_xml.get(range)?;
        inject_inherited_xmlns(raw, &pack.pack_namespaces)
            .ok()
            .map(|(injected, _, _)| injected)
    }

    /// Switches the active editable flame in a `<flames>` pack without modifying XML,
    /// marking the document dirty, or pushing an undo entry.
    pub fn select_flame(&mut self, index: usize) -> Result<bool, DocumentError> {
        let count = self.pack_flames().len();
        if index >= count {
            return Err(DocumentError::InvalidFlameIndex { index, count });
        }
        if index == self.active_flame_index() {
            return Ok(false);
        }
        let full_xml = self.xml().to_owned();
        let parsed = parse_full_document(&full_xml, index)?;
        self.install_parsed(parsed);
        Ok(true)
    }

    /// Duplicates the active flame in a single undoable step.
    ///
    /// - On a standalone `<flame>` / `<jwf-flame>`, promotes the document into a 2-flame
    ///   `<flames>` pack (preserving any leading XML prolog/comments outside `<flames>` and
    ///   leaving the original flame bytes verbatim) and selects index `1`.
    /// - On an existing `<flames>` pack, inserts a verbatim copy immediately after the
    ///   active flame (preserving all sibling flames byte-for-byte) and selects the new entry.
    ///
    /// Fails closed with [`DocumentError::DocumentTooLarge`] if the resulting XML would
    /// exceed [`MAX_DOCUMENT_BYTES`].
    pub fn duplicate_active_flame(&mut self) -> Result<usize, DocumentError> {
        let count = self.pack_flames().len();
        if count >= MAX_PACK_FLAMES {
            return Err(DocumentError::TooManyPackFlames {
                max: MAX_PACK_FLAMES,
            });
        }
        let (candidate, new_active) = if let Some(pack) = &self.pack {
            let range = pack.active_range.clone();
            let nl = newline_of(&pack.full_xml);
            let indent = line_indent_at(&pack.full_xml, range.start);
            let raw_flame = &pack.full_xml[range.clone()];
            let inserted_len = nl.len() + indent.len() + raw_flame.len();
            if pack.full_xml.len().saturating_add(inserted_len) > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::DocumentTooLarge {
                    max: MAX_DOCUMENT_BYTES,
                });
            }
            let inserted = format!("{nl}{indent}{raw_flame}");
            let candidate = apply_splices(&pack.full_xml, vec![(range.end..range.end, inserted)])?;
            (candidate, pack.active_index + 1)
        } else {
            let parsed_xml = sanitize_indexed_xform_attrs(&self.source);
            let doc = Document::parse(&parsed_xml)
                .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
            let root = doc
                .root()
                .first_element_child()
                .ok_or(DocumentError::InvalidRootSpan)?;
            let range = root.range();
            validate_element_range(&self.source, &range)?;
            let nl = newline_of(&self.source);
            let prefix = &self.source[..range.start];
            let raw_root = &self.source[range.clone()];
            let suffix = &self.source[range.end..];
            let estimated_len = prefix
                .len()
                .saturating_add(raw_root.len())
                .saturating_add(raw_root.len())
                .saturating_add(suffix.len())
                .saturating_add("<flames></flames>".len() + nl.len() * 3);
            if estimated_len > MAX_DOCUMENT_BYTES {
                return Err(DocumentError::DocumentTooLarge {
                    max: MAX_DOCUMENT_BYTES,
                });
            }
            let candidate =
                format!("{prefix}<flames>{nl}{raw_root}{nl}{raw_root}{nl}</flames>{suffix}");
            (candidate, 1)
        };
        let parsed = parse_full_document(&candidate, new_active)?;
        let expected_count = count + 1;
        if parsed.pack.as_ref().map(|p| p.flames.len()) != Some(expected_count) {
            return Err(DocumentError::EditNotApplied);
        }
        self.commit_pack_parsed(parsed);
        Ok(new_active)
    }

    /// Deletes flame `index` from a `<flames>` pack in a single undoable step,
    /// leaving all surviving sibling flames byte-for-byte untouched.
    /// Refuses deleting the last remaining flame.
    pub fn delete_flame(&mut self, index: usize) -> Result<(), DocumentError> {
        let count = self.pack_flames().len();
        if index >= count {
            return Err(DocumentError::InvalidFlameIndex { index, count });
        }
        if count <= 1 {
            return Err(DocumentError::CannotDeleteLastFlame);
        }
        let pack = self
            .pack
            .as_ref()
            .ok_or(DocumentError::CannotDeleteLastFlame)?;
        let ranges = collect_pack_flame_ranges(&pack.full_xml)?;
        let target_range = ranges
            .get(index)
            .cloned()
            .ok_or(DocumentError::InvalidFlameIndex { index, count })?;
        let del_span = pack_flame_delete_span(&pack.full_xml, target_range);
        let candidate = apply_splices(&pack.full_xml, vec![(del_span, String::new())])?;
        let new_count = count - 1;
        let next_active = if index < pack.active_index {
            pack.active_index - 1
        } else {
            pack.active_index.min(new_count - 1)
        };
        let parsed = parse_full_document(&candidate, next_active)?;
        if parsed.pack.as_ref().map(|p| p.flames.len()) != Some(new_count) {
            return Err(DocumentError::EditNotApplied);
        }
        self.commit_pack_parsed(parsed);
        Ok(())
    }

    /// Moves flame `from` to position `to` inside a `<flames>` pack in a single undoable
    /// step, preserving every flame's inner XML bytes and outer separator formatting verbatim.
    ///
    /// Even when moving across byte-identical entries (such as a freshly duplicated entry),
    /// updates and records the active selection change when the active occurrence moves.
    pub fn move_flame(&mut self, from: usize, to: usize) -> Result<bool, DocumentError> {
        let count = self.pack_flames().len();
        if from >= count {
            return Err(DocumentError::InvalidFlameIndex { index: from, count });
        }
        if to >= count {
            return Err(DocumentError::InvalidFlameIndex { index: to, count });
        }
        if from == to {
            return Ok(false);
        }
        let pack = self.pack.as_ref().ok_or(DocumentError::InvalidRootSpan)?;
        let ranges = collect_pack_flame_ranges(&pack.full_xml)?;
        if ranges.len() != count {
            return Err(DocumentError::InvalidRootSpan);
        }
        let next_active = if pack.active_index == from {
            to
        } else if from < pack.active_index && pack.active_index <= to {
            pack.active_index - 1
        } else if to <= pack.active_index && pack.active_index < from {
            pack.active_index + 1
        } else {
            pack.active_index
        };

        let mut order: Vec<usize> = (0..count).collect();
        let moved = order.remove(from);
        order.insert(to, moved);

        let mut splices = Vec::new();
        for (slot_idx, &src_idx) in order.iter().enumerate() {
            if slot_idx != src_idx {
                splices.push((
                    ranges[slot_idx].clone(),
                    pack.full_xml[ranges[src_idx].clone()].to_owned(),
                ));
            }
        }
        let candidate = if splices.is_empty() {
            pack.full_xml.clone()
        } else {
            apply_splices(&pack.full_xml, splices)?
        };
        if candidate == pack.full_xml && next_active == pack.active_index {
            return Ok(false);
        }
        let parsed = parse_full_document(&candidate, next_active)?;
        if parsed.pack.as_ref().map(|p| p.flames.len()) != Some(count) {
            return Err(DocumentError::EditNotApplied);
        }
        self.commit_pack_parsed(parsed);
        Ok(true)
    }

    pub(crate) fn commit_pack_parsed(&mut self, parsed: ParsedDocument) {
        let after_xml = parsed
            .pack
            .as_ref()
            .map_or_else(|| parsed.active_source.clone(), |p| p.full_xml.clone());
        let after_active = parsed.pack.as_ref().map_or(0, |p| p.active_index);
        let step = HistoryStep {
            before_xml: self.xml().to_owned(),
            before_active: self.active_flame_index(),
            after_xml,
            after_active,
            pack_structural: true,
        };
        self.push_history_step(step);
        self.install_parsed(parsed);
        self.revision += 1;
    }
}
