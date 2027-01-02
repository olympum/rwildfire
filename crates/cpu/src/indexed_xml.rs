// SPDX-License-Identifier: GPL-3.0-or-later

pub(crate) const IDX_MARKER: &str = "__rwf_idx_";

/// Rewrite JWildfire `#N#` indexed variation attributes inside `<xform>` and
/// `<finalxform>` tags into XML 1.0-valid sentinel tokens before `roxmltree`
/// parses the document.
///
/// Deliberate compatibility restrictions (stricter than Java's raw string strip):
/// - Index tokens must be 1..=4 ASCII digits (`#0#`..`#9999#`).
/// - Collision checks for `IDX_MARKER` are scoped to XML attribute names (not
///   comments, CDATA, or attribute values such as flame `name`).
/// - Any `<xform>` or `<finalxform>` carrying an indexed `#N#` attribute must
///   start with `<xform ` / `<finalxform ` (literal ASCII space, matching
///   JWildfire's scanner) and use canonical double-quoted `key="value"` syntax
///   across its attributes.
pub fn normalize_indexed_attrs(xml: &str) -> Result<std::borrow::Cow<'_, str>, String> {
    if !xml.contains('#') && !xml.contains(IDX_MARKER) && !xml.contains(" Fac.=") {
        return Ok(std::borrow::Cow::Borrowed(xml));
    }
    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + 64);
    let mut i = 0;
    let mut modified = false;
    while i < len {
        if bytes[i] != b'<' {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            out.push_str(&xml[start..i]);
            continue;
        }
        // Copy comments, CDATA, PIs, DOCTYPE, and closing tags verbatim.
        if xml[i..].starts_with("<!--") {
            let end = xml[i + 4..].find("-->").map_or(len, |p| i + 4 + p + 3);
            out.push_str(&xml[i..end]);
            i = end;
            continue;
        }
        if xml[i..].starts_with("<![CDATA[") {
            let end = xml[i + 9..].find("]]>").map_or(len, |p| i + 9 + p + 3);
            out.push_str(&xml[i..end]);
            i = end;
            continue;
        }
        if xml[i..].starts_with("<?") {
            let end = xml[i + 2..].find("?>").map_or(len, |p| i + 2 + p + 2);
            out.push_str(&xml[i..end]);
            i = end;
            continue;
        }
        if i + 1 < len && (bytes[i + 1] == b'/' || bytes[i + 1] == b'!') {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b'>' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            out.push_str(&xml[start..i]);
            continue;
        }
        // Opening tag: inspect tag name.
        let tag_start = i;
        i += 1;
        let name_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
            i += 1;
        }
        let tag_name = &xml[name_start..i];
        let is_xform = tag_name == "xform" || tag_name == "finalxform" || tag_name == "bgxform";
        let tag_non_space_delim =
            i < len && bytes[i] != b' ' && bytes[i] != b'>' && bytes[i] != b'/';
        let mut tag_had_indexed = false;
        let mut tag_had_non_canonical = false;
        out.push_str(&xml[tag_start..i]);
        while i < len {
            let ws_start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push_str(&xml[ws_start..i]);
            if i >= len {
                break;
            }
            if bytes[i] == b'>' {
                out.push('>');
                i += 1;
                break;
            }
            if bytes[i] == b'/' {
                out.push('/');
                i += 1;
                if i < len && bytes[i] == b'>' {
                    out.push('>');
                    i += 1;
                    break;
                }
                continue;
            }
            // Attribute name
            let attr_start = i;
            while i < len
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'='
                && bytes[i] != b'>'
                && bytes[i] != b'/'
            {
                i += 1;
            }
            let mut attr_name = &xml[attr_start..i];
            // Normalize ONLY the 4 verified JWildfire 9.20 GLSL*Func spaced color-factor
            // parameters ("Red Fac.", "Green Fac.", "Blue Fac.") into XML 1.0-valid names.
            let mut spaced_fac = false;
            if is_xform && xml[i..].starts_with(" Fac.=\"") {
                let prefix_ok = ["_Red", "_Green", "_Blue"]
                    .iter()
                    .find_map(|suf| attr_name.strip_suffix(suf))
                    .is_some_and(|base| {
                        let var = if let Some(hash) = base.find('#') {
                            let rest = &base[hash + 1..];
                            if let Some(end) = rest.find('#') {
                                let digits = &rest[..end];
                                if end + 1 == rest.len()
                                    && !digits.is_empty()
                                    && digits.len() <= 4
                                    && digits.bytes().all(|b| b.is_ascii_digit())
                                {
                                    &base[..hash]
                                } else {
                                    ""
                                }
                            } else {
                                ""
                            }
                        } else {
                            base
                        };
                        matches!(
                            var,
                            "glsl_kaleidocomplex"
                                | "glsl_kaliset2"
                                | "glsl_squares"
                                | "glsl_acrilic"
                        )
                    });
                if prefix_ok {
                    i += " Fac.".len();
                    attr_name = &xml[attr_start..i];
                    spaced_fac = true;
                }
            }
            if attr_name.contains(IDX_MARKER) {
                return Err("unsupported reserved attribute token".into());
            }
            let rewritten_indexed = if is_xform && (attr_name.contains('#') || spaced_fac) {
                let normalized_name: std::borrow::Cow<'_, str> = if spaced_fac {
                    std::borrow::Cow::Owned(attr_name.replace(" Fac.", "_Fac."))
                } else {
                    std::borrow::Cow::Borrowed(attr_name)
                };
                if normalized_name.contains('#') {
                    let first_hash = normalized_name.find('#').unwrap();
                    let base = &normalized_name[..first_hash];
                    let rest_after = &normalized_name[first_hash + 1..];
                    let Some(second_rel) = rest_after.find('#') else {
                        return Err(format!("invalid indexed attribute name: {attr_name}"));
                    };
                    let digits = &rest_after[..second_rel];
                    let tail = &rest_after[second_rel + 1..];
                    let valid_ident = |s: &str| {
                        !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    };
                    let valid_digits = !digits.is_empty()
                        && digits.len() <= 4
                        && digits.bytes().all(|b| b.is_ascii_digit());
                    let valid_tail = tail.is_empty()
                        || (spaced_fac
                            && matches!(tail, "_Red_Fac." | "_Green_Fac." | "_Blue_Fac."))
                        || (tail.starts_with('_') && valid_ident(&tail[1..]));
                    if !valid_ident(base) || !valid_digits || !valid_tail {
                        return Err(format!("invalid indexed attribute name: {attr_name}"));
                    }
                    out.push_str(base);
                    out.push_str(IDX_MARKER);
                    out.push_str(digits);
                    out.push_str("__");
                    out.push_str(tail);
                } else {
                    out.push_str(&normalized_name);
                }
                modified = true;
                tag_had_indexed = true;
                true
            } else {
                out.push_str(attr_name);
                false
            };
            // Optional whitespace and `=` + quoted value.
            let eq_ws_start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < len && bytes[i] == b'=' {
                if i != eq_ws_start {
                    if rewritten_indexed {
                        return Err(format!(
                            "indexed attribute requires canonical double-quoted syntax: {attr_name}"
                        ));
                    }
                    tag_had_non_canonical = true;
                }
                out.push_str(&xml[eq_ws_start..i + 1]);
                i += 1;
                let val_ws_start = i;
                while i < len && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i != val_ws_start {
                    if rewritten_indexed {
                        return Err(format!(
                            "indexed attribute requires canonical double-quoted syntax: {attr_name}"
                        ));
                    }
                    tag_had_non_canonical = true;
                }
                out.push_str(&xml[val_ws_start..i]);
                if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let quote = bytes[i];
                    if quote != b'"' {
                        if rewritten_indexed {
                            return Err(format!(
                                "indexed attribute requires canonical double-quoted syntax: {attr_name}"
                            ));
                        }
                        tag_had_non_canonical = true;
                    }
                    let q_start = i;
                    i += 1;
                    while i < len && bytes[i] != quote {
                        i += 1;
                    }
                    if i < len {
                        i += 1;
                    }
                    let quoted = &xml[q_start..i];
                    if quoted.contains('&') {
                        if rewritten_indexed {
                            return Err(format!(
                                "indexed attribute requires canonical double-quoted syntax: {attr_name}"
                            ));
                        }
                        if attr_name != "name" {
                            tag_had_non_canonical = true;
                        }
                    }
                    out.push_str(quoted);
                }
            } else {
                out.push_str(&xml[eq_ws_start..i]);
            }
        }
        if tag_had_indexed && (tag_non_space_delim || tag_had_non_canonical) {
            return Err("indexed attribute requires canonical double-quoted syntax".into());
        }
    }
    if modified {
        Ok(std::borrow::Cow::Owned(out))
    } else {
        Ok(std::borrow::Cow::Borrowed(xml))
    }
}
