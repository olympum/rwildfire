// SPDX-License-Identifier: GPL-3.0-or-later
use super::{strip_index, Element};

fn has_non_element_angle_brackets(elem: Element<'_, '_>) -> bool {
    elem.document().root().descendants().any(|node| {
        if node.is_comment() || node.is_text() {
            node.text()
                .is_some_and(|t| t.contains('<') || t.contains('>'))
        } else if node.is_pi() {
            node.pi()
                .and_then(|pi| pi.value)
                .is_some_and(|v| v.contains('<') || v.contains('>'))
        } else {
            false
        }
    })
}

pub(super) fn canonical_opening_tag(elem: Element<'_, '_>) -> bool {
    if elem.namespaces().next().is_some() || has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    let range = elem.range();
    let raw = &text[range.clone()];
    let tag = elem.tag_name().name();
    let Some(after_tag) = raw.strip_prefix('<').and_then(|s| s.strip_prefix(tag)) else {
        return false;
    };
    if !after_tag.starts_with(' ') {
        return false;
    }
    let is_xform = matches!(tag, "xform" | "finalxform");
    if is_xform {
        if !raw.ends_with("/>") || text.contains("</xform>") || text.contains("</finalxform>") {
            return false;
        }
        // AbstractFlameReader scans sibling transforms with literal "<xform " / "<finalxform "
        // starting at `pe + 3` (`p = pe + 2`, `indexOf(..., p + 1)`), so adjacent `/>` + `<`
        // siblings without at least one separating byte are skipped by Java.
        if let Some(parent) = elem.parent_element() {
            let mut prev_xform_end: Option<usize> = None;
            let mut prev_final_end: Option<usize> = None;
            for sib in parent.children().filter(|c| c.is_element()) {
                let stag = sib.tag_name().name();
                if matches!(stag, "xform" | "finalxform") {
                    let srange = sib.range();
                    let sraw = &text[srange.clone()];
                    if !sraw
                        .strip_prefix('<')
                        .and_then(|s| s.strip_prefix(stag))
                        .is_some_and(|s| s.starts_with(' '))
                        || !sraw.ends_with("/>")
                    {
                        return false;
                    }
                    let prev_end = if stag == "xform" {
                        &mut prev_xform_end
                    } else {
                        &mut prev_final_end
                    };
                    if prev_end.is_some_and(|end| srange.start <= end) {
                        return false;
                    }
                    *prev_end = Some(srange.end);
                }
            }
        }
    }
    let mut cursor = range.start + 1 + tag.len();
    for a in elem.attributes() {
        let arange = a.range();
        if arange.start < cursor || arange.end > range.end {
            return false;
        }
        if !text[cursor..arange.start]
            .bytes()
            .all(|b| b.is_ascii_whitespace())
        {
            return false;
        }
        let ar = &text[arange.clone()];
        let k = a.name();
        if !ar.starts_with(k)
            || ar.len() < k.len() + 3
            || ar.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !ar.ends_with('"')
        {
            return false;
        }
        let inner = &ar[k.len() + 2..ar.len() - 1];
        if inner.contains('>') {
            return false;
        }
        if k != "name" && !k.starts_with("meta_info_") && inner != a.value() {
            return false;
        }
        if matches!(
            k,
            "chaos"
                | "coefs"
                | "post"
                | "yzCoefs"
                | "zxCoefs"
                | "yzPost"
                | "zxPost"
                | "size"
                | "center"
                | "background"
                | "bg_color_ul"
                | "bg_color_ur"
                | "bg_color_ll"
                | "bg_color_lr"
                | "bg_color_cc"
        ) && (inner.is_empty()
            || inner.starts_with(' ')
            || inner.ends_with(' ')
            || inner.contains("  ")
            || !inner.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
        {
            return false;
        }
        cursor = arange.end;
    }
    let tail = &text[cursor..range.end];
    let after_ws = tail.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if is_xform {
        after_ws == "/>"
    } else {
        after_ws.starts_with('>') || after_ws.starts_with("/>")
    }
}

pub(super) fn canonical_attr_tokens(elem: Element<'_, '_>, keys: &[&str]) -> bool {
    if has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    for a in elem.attributes() {
        let (canon, _) = strip_index(a.name());
        if !keys.contains(&canon.as_ref()) {
            continue;
        }
        let raw = &text[a.range()];
        let k = a.name();
        let v = a.value();
        if raw.len() != k.len() + v.len() + 3
            || !raw.starts_with(k)
            || raw.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !raw.ends_with('"')
            || &raw[k.len() + 2..raw.len() - 1] != v
        {
            return false;
        }
    }
    true
}

pub(super) fn canonical_solid_xml(n: Element<'_, '_>) -> bool {
    let text = n.document().input_text();
    if text.contains("<!--") || text.contains("<?") || text.contains("<![CDATA[") {
        return false;
    }
    let flame = n.document().root_element();
    let flame_end = match flame.tag_name().name() {
        "flame" => "</flame>",
        "jwf-flame" => "</jwf-flame>",
        _ => return false,
    };
    if !text[flame.range()].ends_with(flame_end) {
        return false;
    }
    let root = n.document().root_element();
    root.descendants().filter(|d| d.is_element()).all(|elem| {
        if elem.namespaces().next().is_some() {
            return false;
        }
        let range = elem.range();
        if range.start > 0 && text.as_bytes()[range.start - 1] == b'>' {
            return false;
        }
        let raw = &text[range.clone()];
        let tag = elem.tag_name().name();
        let Some(after_tag) = raw.strip_prefix('<').and_then(|s| s.strip_prefix(tag)) else {
            return false;
        };
        let needs_space = matches!(
            tag,
            "flame" | "jwf-flame" | "layer" | "xform" | "finalxform" | "palette"
        );
        let starts_ok = if needs_space {
            after_tag.starts_with(' ')
        } else {
            after_tag.starts_with(' ') || after_tag.starts_with('>') || after_tag.starts_with("/>")
        };
        if !starts_ok {
            return false;
        }
        if matches!(tag, "xform" | "finalxform") && !raw.ends_with("/>") {
            return false;
        }
        if tag == "layer" && !raw.ends_with("</layer>") {
            return false;
        }
        if tag == "palette" {
            let Some(body) = raw.strip_suffix("</palette>") else {
                return false;
            };
            let Some(gt) = body.find('>') else {
                return false;
            };
            if !body[gt + 1..]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b.is_ascii_whitespace())
            {
                return false;
            }
        }
        // Walk exact attribute ranges so gaps must be pure ASCII whitespace (catching
        // hidden xmlns:xml declarations without false-positiving on values like name="xmlns ...").
        let mut cursor = range.start + 1 + tag.len();
        for a in elem.attributes() {
            let arange = a.range();
            if arange.start < cursor || arange.end > range.end {
                return false;
            }
            if !text[cursor..arange.start]
                .bytes()
                .all(|b| b.is_ascii_whitespace())
            {
                return false;
            }
            let ar = &text[arange.clone()];
            let k = a.name();
            let v = a.value();
            if ar.len() < k.len() + 3
                || !ar.starts_with(k)
                || ar.as_bytes()[k.len()..k.len() + 2] != *b"=\""
                || !ar.ends_with('"')
            {
                return false;
            }
            let inner = &ar[k.len() + 2..ar.len() - 1];
            if inner.contains("/>")
                || inner.contains('>')
                || (k != "name" && !k.starts_with("meta_info_") && inner != v)
            {
                return false;
            }
            if matches!(
                k,
                "chaos"
                    | "coefs"
                    | "post"
                    | "yzCoefs"
                    | "zxCoefs"
                    | "yzPost"
                    | "zxPost"
                    | "size"
                    | "center"
                    | "background"
                    | "bg_color_ul"
                    | "bg_color_ur"
                    | "bg_color_ll"
                    | "bg_color_lr"
                    | "bg_color_cc"
            ) && (v.is_empty()
                || v.starts_with(' ')
                || v.ends_with(' ')
                || v.contains("  ")
                || !v.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
            {
                return false;
            }
            cursor = arange.end;
        }
        let tail = &text[cursor..range.end];
        let trimmed = tail.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        if matches!(tag, "xform" | "finalxform") {
            trimmed == "/>"
        } else {
            trimmed.starts_with("/>") || trimmed.starts_with('>')
        }
    })
}

pub(super) fn canonical_elem_attrs(elem: Element<'_, '_>) -> bool {
    if has_non_element_angle_brackets(elem) {
        return false;
    }
    let text = elem.document().input_text();
    elem.attributes().all(|a| {
        let raw = &text[a.range()];
        let k = a.name();
        if !raw.starts_with(k)
            || raw.len() < k.len() + 3
            || raw.as_bytes()[k.len()..k.len() + 2] != *b"=\""
            || !raw.ends_with('"')
        {
            return false;
        }
        let inner = &raw[k.len() + 2..raw.len() - 1];
        k == "name" || inner == a.value()
    })
}

pub(super) fn is_supported_solid_root(n: Element<'_, '_>, allow_solid_focus: bool) -> bool {
    allow_solid_focus
        && matches!(
            n.attribute("sld_render_shadow_type"),
            None | Some("OFF" | "FAST" | "SMOOTH")
        )
}
