// SPDX-License-Identifier: GPL-3.0-or-later
//! Lossless single-undo `<palette>` editing, gradient generation, curated presets,
//! and bounded `.map` / `.ugr` palette import & export for `FlameDocument`.

use crate::root_edit::{extract_palette_hex_offsets, locate_palette_node};
use crate::{analyze, sanitize_indexed_xform_attrs, DocumentError, FlameDocument};
use roxmltree::Document;

/// Maximum byte size accepted when parsing external `.map` or `.ugr` palette files.
pub const MAX_PALETTE_FILE_BYTES: usize = 256 * 1024;

/// Maximum number of stops accepted by [`gradient_from_stops`] / [`FlameDocument::apply_palette_gradient`].
pub const MAX_GRADIENT_STOPS: usize = 32;

/// Maximum number of smoothing passes accepted by [`smooth_rgb`] / [`FlameDocument::smooth_palette`].
pub const MAX_SMOOTH_PASSES: usize = 16;

const MAX_UGR_STOPS: usize = 400;
const UGR_RING_LEN: usize = 400;

/// One color stop in a palette gradient (`position` in `0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    /// Normalized stop position along the 256-entry palette (`0.0..=1.0`).
    pub position: f64,
    /// Stop RGB color.
    pub rgb: [u8; 3],
}

impl GradientStop {
    /// Construct a gradient stop at normalized `position` (`0.0..=1.0`) with RGB color.
    #[must_use]
    pub const fn new(position: f64, rgb: [u8; 3]) -> Self {
        Self { position, rgb }
    }
}

/// Curated built-in palette presets for the desktop Palette Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalettePreset {
    Fire,
    Ocean,
    Sunset,
    NeonCyber,
    Forest,
    Plasma,
    GoldIce,
    Monochrome,
}

impl PalettePreset {
    /// All curated presets in display order.
    pub const ALL: &'static [Self] = &[
        Self::Fire,
        Self::Ocean,
        Self::Sunset,
        Self::NeonCyber,
        Self::Forest,
        Self::Plasma,
        Self::GoldIce,
        Self::Monochrome,
    ];

    /// Human-readable display name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fire => "Fire",
            Self::Ocean => "Ocean",
            Self::Sunset => "Sunset",
            Self::NeonCyber => "Neon Cyber",
            Self::Forest => "Forest",
            Self::Plasma => "Plasma",
            Self::GoldIce => "Gold & Ice",
            Self::Monochrome => "Monochrome",
        }
    }

    /// Defining gradient stops for this preset.
    #[must_use]
    pub const fn stops(self) -> &'static [GradientStop] {
        const FIRE: &[GradientStop] = &[
            GradientStop::new(0.0, [14, 4, 2]),
            GradientStop::new(0.28, [140, 22, 6]),
            GradientStop::new(0.60, [235, 112, 16]),
            GradientStop::new(0.86, [255, 220, 96]),
            GradientStop::new(1.0, [255, 252, 232]),
        ];
        const OCEAN: &[GradientStop] = &[
            GradientStop::new(0.0, [4, 16, 42]),
            GradientStop::new(0.32, [12, 74, 134]),
            GradientStop::new(0.66, [28, 168, 196]),
            GradientStop::new(0.90, [146, 236, 232]),
            GradientStop::new(1.0, [232, 252, 255]),
        ];
        const SUNSET: &[GradientStop] = &[
            GradientStop::new(0.0, [26, 12, 54]),
            GradientStop::new(0.30, [124, 34, 98]),
            GradientStop::new(0.62, [224, 86, 72]),
            GradientStop::new(0.86, [252, 178, 86]),
            GradientStop::new(1.0, [255, 240, 190]),
        ];
        const NEON_CYBER: &[GradientStop] = &[
            GradientStop::new(0.0, [12, 8, 34]),
            GradientStop::new(0.30, [176, 20, 186]),
            GradientStop::new(0.55, [255, 48, 152]),
            GradientStop::new(0.80, [36, 226, 240]),
            GradientStop::new(1.0, [230, 255, 255]),
        ];
        const FOREST: &[GradientStop] = &[
            GradientStop::new(0.0, [8, 22, 14]),
            GradientStop::new(0.35, [24, 84, 44]),
            GradientStop::new(0.68, [92, 164, 62]),
            GradientStop::new(0.90, [202, 224, 118]),
            GradientStop::new(1.0, [244, 252, 214]),
        ];
        const PLASMA: &[GradientStop] = &[
            GradientStop::new(0.0, [13, 8, 135]),
            GradientStop::new(0.25, [126, 3, 168]),
            GradientStop::new(0.50, [204, 71, 120]),
            GradientStop::new(0.75, [248, 149, 64]),
            GradientStop::new(1.0, [240, 249, 33]),
        ];
        const GOLD_ICE: &[GradientStop] = &[
            GradientStop::new(0.0, [16, 36, 74]),
            GradientStop::new(0.35, [68, 154, 214]),
            GradientStop::new(0.55, [235, 244, 252]),
            GradientStop::new(0.78, [236, 178, 62]),
            GradientStop::new(1.0, [142, 74, 18]),
        ];
        const MONOCHROME: &[GradientStop] = &[
            GradientStop::new(0.0, [10, 12, 16]),
            GradientStop::new(0.50, [128, 132, 140]),
            GradientStop::new(1.0, [248, 250, 255]),
        ];
        match self {
            Self::Fire => FIRE,
            Self::Ocean => OCEAN,
            Self::Sunset => SUNSET,
            Self::NeonCyber => NEON_CYBER,
            Self::Forest => FOREST,
            Self::Plasma => PLASMA,
            Self::GoldIce => GOLD_ICE,
            Self::Monochrome => MONOCHROME,
        }
    }

    /// Generates the 256-entry RGB palette for this preset.
    #[must_use]
    pub fn rgb(self) -> [[u8; 3]; 256] {
        gradient_from_stops_bounded(self.stops(), MAX_GRADIENT_STOPS)
            .expect("built-in palette preset stops are valid")
    }
}

/// Samples `count` evenly spaced [`GradientStop`]s (`2..=MAX_GRADIENT_STOPS`)
/// from an existing 256-entry RGB palette.
#[must_use]
pub fn sample_stops_from_rgb(rgb: &[[u8; 3]; 256], count: usize) -> Vec<GradientStop> {
    let n = count.clamp(2, MAX_GRADIENT_STOPS);
    (0..n)
        .map(|i| {
            let pos = i as f64 / (n - 1) as f64;
            let idx = (pos * 255.0).round().clamp(0.0, 255.0) as usize;
            GradientStop::new(pos, rgb[idx])
        })
        .collect()
}

/// Computes the midpoint of the largest gap between sorted stop positions in `0.0..=1.0`,
/// avoiding coincident stops when inserting a new stop in the editor UI.
#[must_use]
pub fn next_gap_stop_position(stops: &[GradientStop]) -> f64 {
    let mut positions: Vec<f64> = stops
        .iter()
        .map(|s| s.position)
        .filter(|p| p.is_finite() && (0.0..=1.0).contains(p))
        .collect();
    positions.sort_by(f64::total_cmp);
    if positions.is_empty() {
        return 0.5;
    }
    let mut best_gap = -1.0_f64;
    let mut best_mid = 0.5_f64;
    if positions[0] > 0.0 {
        best_gap = positions[0];
        best_mid = positions[0] * 0.5;
    }
    for pair in positions.windows(2) {
        let gap = pair[1] - pair[0];
        if gap > best_gap {
            best_gap = gap;
            best_mid = (pair[0] + pair[1]) * 0.5;
        }
    }
    let tail = 1.0 - positions[positions.len() - 1];
    if tail > best_gap {
        best_mid = (positions[positions.len() - 1] + 1.0) * 0.5;
    }
    best_mid.clamp(0.0, 1.0)
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], u: f64) -> [u8; 3] {
    let u = u.clamp(0.0, 1.0);
    [
        (f64::from(a[0]) + (f64::from(b[0]) - f64::from(a[0])) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
        (f64::from(a[1]) + (f64::from(b[1]) - f64::from(a[1])) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
        (f64::from(a[2]) + (f64::from(b[2]) - f64::from(a[2])) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
    ]
}

fn gradient_from_stops_bounded(
    stops: &[GradientStop],
    max_stops: usize,
) -> Result<[[u8; 3]; 256], DocumentError> {
    if stops.len() < 2 {
        return Err(DocumentError::InvalidPalette {
            reason: "gradient requires at least 2 color stops".to_owned(),
        });
    }
    if stops.len() > max_stops {
        return Err(DocumentError::InvalidPalette {
            reason: format!("gradient cannot exceed {max_stops} stops"),
        });
    }
    for stop in stops {
        if !stop.position.is_finite() || !(0.0..=1.0).contains(&stop.position) {
            return Err(DocumentError::InvalidPalette {
                reason: "gradient stop position must be finite and within 0..=1".to_owned(),
            });
        }
    }
    // Stable sort preserves author order among coincident stops.
    let mut sorted = stops.to_vec();
    sorted.sort_by(|a, b| a.position.total_cmp(&b.position));

    // Consistent right-continuous step rule for coincident stops:
    // - For `t < sorted[0].position`, clamp to `sorted[0].rgb`.
    // - For any `t >= sorted[0].position`, locate the *last* stop with `stop.position <= t`.
    //   If `stop.position == t` or it is the final stop, return that rightmost stop's color
    //   (consistent at `t = 0.0`, exact interior samples, and `t = 1.0`).
    //   Otherwise linearly interpolate between that rightmost stop and the next stop.
    let mut out = [[0u8; 3]; 256];
    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f64 / 255.0;
        let Some(last_le) = sorted.iter().rposition(|s| s.position <= t) else {
            *slot = sorted[0].rgb;
            continue;
        };
        if last_le + 1 >= sorted.len() || sorted[last_le].position == t {
            *slot = sorted[last_le].rgb;
        } else {
            let a = sorted[last_le];
            let b = sorted[last_le + 1];
            let u = (t - a.position) / (b.position - a.position);
            *slot = lerp_rgb(a.rgb, b.rgb, u);
        }
    }
    Ok(out)
}

/// Generates a 256-entry RGB palette by linearly interpolating between `stops`
/// (`2..=MAX_GRADIENT_STOPS`, finite positions in `0.0..=1.0`).
///
/// For coincident stops at the same position `p`, samples at `t == p` take the last
/// (rightmost) stop in input order while approaching `p` from the left interpolates
/// toward the first stop at `p`.
pub fn gradient_from_stops(stops: &[GradientStop]) -> Result<[[u8; 3]; 256], DocumentError> {
    gradient_from_stops_bounded(stops, MAX_GRADIENT_STOPS)
}

/// Reverses a 256-entry RGB palette (`out[i] = rgb[255 - i]`).
#[must_use]
pub fn reverse_rgb(rgb: &[[u8; 3]; 256]) -> [[u8; 3]; 256] {
    std::array::from_fn(|i| rgb[255 - i])
}

/// Inverts every channel of a 256-entry RGB palette (`255 - c`).
#[must_use]
pub fn invert_rgb(rgb: &[[u8; 3]; 256]) -> [[u8; 3]; 256] {
    std::array::from_fn(|i| [255 - rgb[i][0], 255 - rgb[i][1], 255 - rgb[i][2]])
}

/// Applies `passes` (`1..=MAX_SMOOTH_PASSES`) of periodic `[1, 2, 1] / 4` smoothing
/// around the 256-entry palette ring.
pub fn smooth_rgb(rgb: &[[u8; 3]; 256], passes: usize) -> Result<[[u8; 3]; 256], DocumentError> {
    if passes == 0 || passes > MAX_SMOOTH_PASSES {
        return Err(DocumentError::InvalidPalette {
            reason: format!("smooth passes must be within 1..={MAX_SMOOTH_PASSES}"),
        });
    }
    let mut cur = *rgb;
    for _ in 0..passes {
        let prev = cur;
        for i in 0..256 {
            let p = prev[(i + 255) % 256];
            let c = prev[i];
            let n = prev[(i + 1) % 256];
            for ch in 0..3 {
                let sum = u16::from(p[ch]) + 2 * u16::from(c[ch]) + u16::from(n[ch]) + 2;
                cur[i][ch] = (sum / 4) as u8;
            }
        }
    }
    Ok(cur)
}

fn rgb_to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let r = f64::from(rgb[0]) / 255.0;
    let g = f64::from(rgb[1]) / 255.0;
    let b = f64::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = 0.5 * (max + min);
    let delta = max - min;
    if delta <= 0.0 {
        return (0.0, 0.0, l);
    }
    let s = delta / (1.0 - (2.0 * l - 1.0).abs()).max(1.0e-12);
    let h_raw = if (max - r).abs() <= 0.0 {
        ((g - b) / delta).rem_euclid(6.0)
    } else if (max - g).abs() <= 0.0 {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (h_raw * 60.0, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb_f64(h_deg: f64, s: f64, l: f64) -> [f64; 3] {
    let h = h_deg.rem_euclid(360.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = if hp < 1.0 {
        (c, x, 0.0)
    } else if hp < 2.0 {
        (x, c, 0.0)
    } else if hp < 3.0 {
        (0.0, c, x)
    } else if hp < 4.0 {
        (0.0, x, c)
    } else if hp < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    let m = l - 0.5 * c;
    [
        (r1 + m).clamp(0.0, 1.0),
        (g1 + m).clamp(0.0, 1.0),
        (b1 + m).clamp(0.0, 1.0),
    ]
}

/// Adjusts a 256-entry RGB palette's Hue (`hue_deg`, finite degrees),
/// Saturation (`saturation_delta` in `-1.0..=1.0`), Brightness/Lightness
/// (`brightness_delta` in `-1.0..=1.0`), and Contrast (`contrast` in `-1.0..=1.0`).
/// Zero adjustments (`hue_deg % 360 == 0`, `0`, `0`, `0`) return the exact input unchanged.
pub fn adjust_hsbc_rgb(
    rgb: &[[u8; 3]; 256],
    hue_deg: f64,
    saturation_delta: f64,
    brightness_delta: f64,
    contrast: f64,
) -> Result<[[u8; 3]; 256], DocumentError> {
    if !hue_deg.is_finite()
        || !saturation_delta.is_finite()
        || !brightness_delta.is_finite()
        || !contrast.is_finite()
    {
        return Err(DocumentError::InvalidPalette {
            reason: "HSBC parameters must be finite".to_owned(),
        });
    }
    if !(-1.0..=1.0).contains(&saturation_delta)
        || !(-1.0..=1.0).contains(&brightness_delta)
        || !(-1.0..=1.0).contains(&contrast)
    {
        return Err(DocumentError::InvalidPalette {
            reason: "saturation, brightness, and contrast must be within -1..=1".to_owned(),
        });
    }
    let hue_shift = hue_deg.rem_euclid(360.0);
    if (hue_shift == 0.0 || hue_shift == 360.0)
        && saturation_delta == 0.0
        && brightness_delta == 0.0
        && contrast == 0.0
    {
        return Ok(*rgb);
    }
    let contrast_factor = 1.0 + contrast;
    let mut out = [[0u8; 3]; 256];
    for (dst, &src) in out.iter_mut().zip(rgb.iter()) {
        let (h, s, l) = rgb_to_hsl(src);
        let h2 = (h + hue_shift).rem_euclid(360.0);
        let s2 = (s + saturation_delta).clamp(0.0, 1.0);
        let l2 = (l + brightness_delta).clamp(0.0, 1.0);
        let [r, g, b] = hsl_to_rgb_f64(h2, s2, l2);
        let apply_c = |v: f64| {
            let adjusted = (v - 0.5) * contrast_factor + 0.5;
            (adjusted.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8
        };
        *dst = [apply_c(r), apply_c(g), apply_c(b)];
    }
    Ok(out)
}

/// Parses a standard 256-entry Fractint / Apophysis / JWildfire `.map` palette file
/// (256 lines of `R G B` integers in `0..=255`; optional leading UTF-8 BOM, blank lines,
/// and `#`/`;` comments ignored).
pub fn parse_map_palette(text: &str) -> Result<[[u8; 3]; 256], DocumentError> {
    if text.len() > MAX_PALETTE_FILE_BYTES {
        return Err(DocumentError::InvalidPalette {
            reason: format!("palette file exceeds {MAX_PALETTE_FILE_BYTES} bytes"),
        });
    }
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut rgb = [[0u8; 3]; 256];
    let mut count = 0usize;
    for (line_no, raw_line) in text.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if count >= 256 {
            return Err(DocumentError::InvalidPalette {
                reason: "MAP palette has more than 256 color entries".to_owned(),
            });
        }
        // Strip optional inline `#` or `;` comment after the RGB triple.
        let body = trimmed.split(['#', ';']).next().unwrap_or(trimmed).trim();
        let mut tokens = body.split_ascii_whitespace();
        let parse_ch = |tok: Option<&str>| -> Result<u8, DocumentError> {
            let s = tok.ok_or_else(|| DocumentError::InvalidPalette {
                reason: format!("MAP line {} missing RGB channel", line_no + 1),
            })?;
            s.parse::<u8>().map_err(|_| DocumentError::InvalidPalette {
                reason: format!("MAP line {} has invalid channel {s:?}", line_no + 1),
            })
        };
        let r = parse_ch(tokens.next())?;
        let g = parse_ch(tokens.next())?;
        let b = parse_ch(tokens.next())?;
        if tokens.next().is_some() {
            return Err(DocumentError::InvalidPalette {
                reason: format!("MAP line {} has unexpected trailing tokens", line_no + 1),
            });
        }
        rgb[count] = [r, g, b];
        count += 1;
    }
    if count != 256 {
        return Err(DocumentError::InvalidPalette {
            reason: format!("MAP palette must have exactly 256 entries, found {count}"),
        });
    }
    Ok(rgb)
}

/// Formats a 256-entry RGB palette in standard `.map` format (`R G B` per line).
#[must_use]
pub fn format_map_palette(rgb: &[[u8; 3]; 256]) -> String {
    let mut out = String::with_capacity(256 * 12);
    for [r, g, b] in rgb {
        use std::fmt::Write;
        let _ = writeln!(out, "{r:3} {g:3} {b:3}");
    }
    out
}

/// Shared injective mapping between 256-entry flame palette indices (`0..=255`) and
/// UltraFractal's 400-slot gradient ring (`0..=399`). Export places entry `i` at
/// `ugr_slot_for_palette_index(i)` and import samples the 400-slot ring at the exact
/// same slot, guaranteeing bit-exact round-trips even on high-contrast palettes.
const fn ugr_slot_for_palette_index(i: usize) -> usize {
    (i * (UGR_RING_LEN - 1) + 127) / 255
}

#[derive(Debug, PartialEq, Eq)]
enum UgrToken<'a> {
    LBrace,
    RBrace,
    Word(&'a str),
}

/// Tokenizes a `.ugr` file respecting `;`/`#` line comments, double-quoted strings
/// (which may contain spaces or braces), and `{`/`}` delimiters.
fn tokenize_ugr(text: &str) -> Result<Vec<UgrToken<'_>>, DocumentError> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b';' || b == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'{' {
            out.push(UgrToken::LBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            out.push(UgrToken::RBrace);
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_whitespace() || matches!(c, b'{' | b'}' | b';' | b'#') {
                break;
            }
            if c == b'"' {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(DocumentError::InvalidPalette {
                        reason: "UGR file has an unterminated quoted string".to_owned(),
                    });
                }
                i += 1;
            } else {
                i += 1;
            }
        }
        out.push(UgrToken::Word(&text[start..i]));
    }
    Ok(out)
}

fn build_ugr_ring(stops: &[(usize, [u8; 3])], rotation: i32) -> [[u8; 3]; UGR_RING_LEN] {
    let mut sorted = stops.to_vec();
    sorted.sort_by_key(|&(idx, _)| idx);

    let mut ring = [[0u8; 3]; UGR_RING_LEN];
    let n = sorted.len();
    for seg in 0..n {
        let (idx_a, col_a) = sorted[seg];
        let (idx_b, col_b) = sorted[(seg + 1) % n];
        let span = if idx_b > idx_a {
            idx_b - idx_a
        } else {
            UGR_RING_LEN - idx_a + idx_b
        };
        if span == 0 {
            ring[idx_a] = col_a;
            continue;
        }
        for step in 0..span {
            let slot = (idx_a + step) % UGR_RING_LEN;
            ring[slot] = if step == 0 {
                col_a
            } else {
                lerp_rgb(col_a, col_b, step as f64 / span as f64)
            };
        }
    }
    let rot = rotation.rem_euclid(UGR_RING_LEN as i32) as usize;
    if rot == 0 {
        ring
    } else {
        std::array::from_fn(|i| ring[(i + UGR_RING_LEN - rot) % UGR_RING_LEN])
    }
}

/// Parses the first balanced `{ ... }` block containing a `gradient:` section of an
/// UltraFractal / Apophysis / JWildfire `.ugr` palette file into `(optional_title, [[u8; 3]; 256])`.
///
/// Enforces [`MAX_PALETTE_FILE_BYTES`], optional UTF-8 BOM, balanced braces, stops at
/// subsequent sections (e.g. `opacity:`), honors cyclic wrapping and `rotation=<n>`,
/// rejects unsupported `smooth=yes` cubic interpolation, duplicate `index=` entries,
/// and out-of-range indices/colors.
pub fn parse_ugr_palette(text: &str) -> Result<(Option<String>, [[u8; 3]; 256]), DocumentError> {
    if text.len() > MAX_PALETTE_FILE_BYTES {
        return Err(DocumentError::InvalidPalette {
            reason: format!("palette file exceeds {MAX_PALETTE_FILE_BYTES} bytes"),
        });
    }
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let tokens = tokenize_ugr(text)?;

    // Locate the first balanced `{ ... }` block that contains a `gradient:` section.
    let mut pos = 0usize;
    let mut found_slice: Option<&[UgrToken<'_>]> = None;
    let mut depth = 0usize;
    let mut block_start: Option<usize> = None;
    while pos < tokens.len() {
        match tokens[pos] {
            UgrToken::LBrace => {
                if depth == 0 {
                    block_start = Some(pos + 1);
                }
                depth += 1;
            }
            UgrToken::RBrace => {
                if depth == 0 {
                    return Err(DocumentError::InvalidPalette {
                        reason: "UGR file has an unmatched '}'".to_owned(),
                    });
                }
                depth -= 1;
                if depth == 0 {
                    let start = block_start.take().unwrap_or(pos);
                    let slice = &tokens[start..pos];
                    if found_slice.is_none()
                        && slice.iter().any(|t| {
                            matches!(t, UgrToken::Word(w) if w.eq_ignore_ascii_case("gradient:"))
                        })
                    {
                        found_slice = Some(slice);
                    }
                }
            }
            UgrToken::Word(_) => {}
        }
        pos += 1;
    }
    if depth != 0 {
        return Err(DocumentError::InvalidPalette {
            reason: "UGR gradient block is missing closing '}'".to_owned(),
        });
    }
    let Some(block) = found_slice else {
        return Err(DocumentError::InvalidPalette {
            reason: "UGR file does not contain a balanced '{ ... gradient: ... }' block".to_owned(),
        });
    };

    let grad_idx = block
        .iter()
        .position(|t| matches!(t, UgrToken::Word(w) if w.eq_ignore_ascii_case("gradient:")))
        .expect("found_slice contains gradient:");

    let mut title = None;
    let mut rotation: i32 = 0;
    let mut stops: Vec<(usize, [u8; 3])> = Vec::new();
    let mut seen_indices = [false; UGR_RING_LEN];
    let mut pending_index: Option<usize> = None;

    for tok in &block[grad_idx + 1..] {
        let UgrToken::Word(word) = *tok else {
            return Err(DocumentError::InvalidPalette {
                reason: "unexpected nested brace inside UGR gradient section".to_owned(),
            });
        };
        // Stop collecting gradient RGB tokens at the start of any subsequent section (e.g. `opacity:`).
        if word.ends_with(':') {
            break;
        }
        if let Some((raw_key, raw_val)) = word.split_once('=') {
            let key = raw_key.to_ascii_lowercase();
            match key.as_str() {
                "title" => {
                    let unquoted = raw_val
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(raw_val)
                        .trim();
                    if !unquoted.is_empty() {
                        title = Some(unquoted.to_owned());
                    }
                }
                "smooth" => {
                    if raw_val.eq_ignore_ascii_case("yes") {
                        return Err(DocumentError::InvalidPalette {
                            reason:
                                "UGR smooth=yes cubic interpolation is not supported; use smooth=no"
                                    .to_owned(),
                        });
                    } else if !raw_val.eq_ignore_ascii_case("no") {
                        return Err(DocumentError::InvalidPalette {
                            reason: format!("invalid UGR smooth setting {raw_val:?}"),
                        });
                    }
                }
                "rotation" => {
                    rotation =
                        raw_val
                            .parse::<i32>()
                            .map_err(|_| DocumentError::InvalidPalette {
                                reason: format!("invalid UGR rotation {raw_val:?}"),
                            })?;
                }
                "index" => {
                    if pending_index.is_some() {
                        return Err(DocumentError::InvalidPalette {
                            reason: "UGR gradient has consecutive index= without color=".to_owned(),
                        });
                    }
                    let idx =
                        raw_val
                            .parse::<usize>()
                            .map_err(|_| DocumentError::InvalidPalette {
                                reason: format!("invalid UGR index {raw_val:?}"),
                            })?;
                    if idx >= UGR_RING_LEN {
                        return Err(DocumentError::InvalidPalette {
                            reason: format!("UGR index {idx} out of range 0..=399"),
                        });
                    }
                    if seen_indices[idx] {
                        return Err(DocumentError::InvalidPalette {
                            reason: format!("UGR gradient has duplicate index={idx}"),
                        });
                    }
                    seen_indices[idx] = true;
                    pending_index = Some(idx);
                }
                "color" => {
                    let idx =
                        pending_index
                            .take()
                            .ok_or_else(|| DocumentError::InvalidPalette {
                                reason: "UGR color= appeared without a preceding index=".to_owned(),
                            })?;
                    let color =
                        raw_val
                            .parse::<u32>()
                            .map_err(|_| DocumentError::InvalidPalette {
                                reason: format!("invalid UGR color {raw_val:?}"),
                            })?;
                    if color > 0x00FF_FFFF {
                        return Err(DocumentError::InvalidPalette {
                            reason: format!("UGR color {color} out of range 0..=16777215"),
                        });
                    }
                    if stops.len() >= MAX_UGR_STOPS {
                        return Err(DocumentError::InvalidPalette {
                            reason: format!("UGR gradient exceeds {MAX_UGR_STOPS} stops"),
                        });
                    }
                    let r = (color & 0xFF) as u8;
                    let g = ((color >> 8) & 0xFF) as u8;
                    let b = ((color >> 16) & 0xFF) as u8;
                    stops.push((idx, [r, g, b]));
                }
                _ => {}
            }
        }
    }
    if pending_index.is_some() {
        return Err(DocumentError::InvalidPalette {
            reason: "UGR gradient ended with dangling index= without color=".to_owned(),
        });
    }
    if stops.len() < 2 {
        return Err(DocumentError::InvalidPalette {
            reason: "UGR gradient requires at least 2 color stops".to_owned(),
        });
    }
    let ring = build_ugr_ring(&stops, rotation);
    let rgb = std::array::from_fn(|i| ring[ugr_slot_for_palette_index(i)]);
    Ok((title, rgb))
}

/// Formats a 256-entry RGB palette in standard UltraFractal / JWildfire `.ugr` format
/// (`smooth=no`, 256 injective slots across `0..=399` that round-trip bit-exactly via
/// [`parse_ugr_palette`]).
#[must_use]
pub fn format_ugr_palette(title: &str, rgb: &[[u8; 3]; 256]) -> String {
    let clean_title: String = title
        .chars()
        .filter(|c| !matches!(c, '"' | '{' | '}' | '\r' | '\n' | '\0'))
        .take(64)
        .collect();
    let display_title = if clean_title.trim().is_empty() {
        "RWildfire Palette"
    } else {
        clean_title.trim()
    };
    let header_id: String = display_title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let header_id = if header_id.is_empty() {
        "RWildfire_Palette".to_owned()
    } else {
        header_id
    };

    let mut out = String::with_capacity(256 * 28 + 128);
    use std::fmt::Write;
    let _ = writeln!(out, "{header_id} {{");
    let _ = writeln!(out, "gradient:");
    let _ = writeln!(out, "  title=\"{display_title}\" smooth=no");
    for (i, [r, g, b]) in rgb.iter().enumerate() {
        let index = ugr_slot_for_palette_index(i);
        let color = u32::from(*r) | (u32::from(*g) << 8) | (u32::from(*b) << 16);
        let _ = writeln!(out, "  index={index} color={color}");
    }
    out.push_str("}\n");
    out
}

fn hex_nibble_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_nibble_ascii(n: u8, lowercase: bool) -> u8 {
    match n & 0x0F {
        0..=9 => b'0' + (n & 0x0F),
        v if lowercase => b'a' + (v - 10),
        v => b'A' + (v - 10),
    }
}

impl FlameDocument {
    /// Losslessly replaces the 256 RGB colors of `<palette count="256" format="RGB">`
    /// in-place, preserving all whitespace, line breaks, comments, untouched hex nibbles
    /// (including their exact casing), local letter-case convention for newly written
    /// hex digits, and every byte outside the palette hex digits.
    pub fn set_palette_rgb(
        &mut self,
        layer: Option<usize>,
        rgb: &[[u8; 3]; 256],
    ) -> Result<bool, DocumentError> {
        let parsed = sanitize_indexed_xform_attrs(&self.source);
        let doc = Document::parse(&parsed)
            .map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
        let palette = locate_palette_node(&doc, self.layout, layer)?;
        let offsets = extract_palette_hex_offsets(&self.source, palette)?;

        let mut out = self.source.as_bytes().to_vec();
        // Determine global fallback case convention from existing palette letters.
        let mut lower_count = 0usize;
        let mut upper_count = 0usize;
        for &pos in &offsets {
            match out[pos] {
                b'a'..=b'f' => lower_count += 1,
                b'A'..=b'F' => upper_count += 1,
                _ => {}
            }
        }
        let palette_lowercase = lower_count > upper_count;

        let mut changed = false;
        for (i, &[r, g, b]) in rgb.iter().enumerate() {
            let base = i * 6;
            let nibbles = [r >> 4, r & 0x0F, g >> 4, g & 0x0F, b >> 4, b & 0x0F];
            // Detect local case convention for this 6-digit entry, falling back to palette case.
            let mut entry_lower = 0usize;
            let mut entry_upper = 0usize;
            for d in 0..6 {
                match out[offsets[base + d]] {
                    b'a'..=b'f' => entry_lower += 1,
                    b'A'..=b'F' => entry_upper += 1,
                    _ => {}
                }
            }
            let use_lower = if entry_lower != entry_upper {
                entry_lower > entry_upper
            } else {
                palette_lowercase
            };

            for (d, &target_nib) in nibbles.iter().enumerate() {
                let pos = offsets[base + d];
                if hex_nibble_value(out[pos]) != Some(target_nib) {
                    out[pos] = hex_nibble_ascii(target_nib, use_lower);
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(false);
        }
        let candidate = String::from_utf8(out).map_err(|_| DocumentError::InvalidPalette {
            reason: "palette update produced invalid UTF-8".to_owned(),
        })?;
        let analysis = analyze(&candidate)?;
        if analysis.layout != self.layout
            || analysis.transforms.len() != self.transforms.len()
            || analysis.final_transforms.len() != self.final_transforms.len()
        {
            return Err(DocumentError::EditNotApplied);
        }
        self.commit_active_edit(candidate, analysis)
    }

    /// Reverses the 256-entry `<palette>` in a single lossless undo step.
    pub fn reverse_palette(&mut self, layer: Option<usize>) -> Result<bool, DocumentError> {
        let cur = self
            .palette_rgb(layer)
            .ok_or_else(|| DocumentError::InvalidPalette {
                reason: "missing or unreadable 256-entry RGB palette".to_owned(),
            })?;
        let next = reverse_rgb(&cur);
        self.set_palette_rgb(layer, &next)
    }

    /// Inverts all RGB channels of the 256-entry `<palette>` in a single lossless undo step.
    pub fn invert_palette(&mut self, layer: Option<usize>) -> Result<bool, DocumentError> {
        let cur = self
            .palette_rgb(layer)
            .ok_or_else(|| DocumentError::InvalidPalette {
                reason: "missing or unreadable 256-entry RGB palette".to_owned(),
            })?;
        let next = invert_rgb(&cur);
        self.set_palette_rgb(layer, &next)
    }

    /// Applies `passes` (`1..=MAX_SMOOTH_PASSES`) of circular smoothing to `<palette>`
    /// in a single lossless undo step.
    pub fn smooth_palette(
        &mut self,
        layer: Option<usize>,
        passes: usize,
    ) -> Result<bool, DocumentError> {
        let cur = self
            .palette_rgb(layer)
            .ok_or_else(|| DocumentError::InvalidPalette {
                reason: "missing or unreadable 256-entry RGB palette".to_owned(),
            })?;
        let next = smooth_rgb(&cur, passes)?;
        self.set_palette_rgb(layer, &next)
    }

    /// Adjusts Hue/Saturation/Brightness/Contrast of `<palette>` in a single lossless undo step.
    pub fn adjust_palette_hsbc(
        &mut self,
        layer: Option<usize>,
        hue_deg: f64,
        saturation_delta: f64,
        brightness_delta: f64,
        contrast: f64,
    ) -> Result<bool, DocumentError> {
        let cur = self
            .palette_rgb(layer)
            .ok_or_else(|| DocumentError::InvalidPalette {
                reason: "missing or unreadable 256-entry RGB palette".to_owned(),
            })?;
        let next = adjust_hsbc_rgb(&cur, hue_deg, saturation_delta, brightness_delta, contrast)?;
        self.set_palette_rgb(layer, &next)
    }

    /// Generates a gradient from `stops` and writes it losslessly to `<palette>` in one undo step.
    pub fn apply_palette_gradient(
        &mut self,
        layer: Option<usize>,
        stops: &[GradientStop],
    ) -> Result<bool, DocumentError> {
        let next = gradient_from_stops(stops)?;
        self.set_palette_rgb(layer, &next)
    }

    /// Applies a curated [`PalettePreset`] losslessly to `<palette>` in one undo step.
    pub fn apply_palette_preset(
        &mut self,
        layer: Option<usize>,
        preset: PalettePreset,
    ) -> Result<bool, DocumentError> {
        let next = preset.rgb();
        self.set_palette_rgb(layer, &next)
    }
}
