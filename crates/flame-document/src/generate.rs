// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic flame templates, seeded random flame generator, and lossless
//! undoable mutators for `FlameDocument` (zero external crate dependencies).

use crate::root_edit::{extract_palette_hex_offsets, locate_palette_node};
use crate::xform_edit::{find_opening_tag_insert_point, raw_attr_parts, variation_base_name};
use crate::{
    coef_token_ranges, coefs_span, locate_transform, sanitize_indexed_xform_attrs, DocumentError,
    FlameDocument, Layout,
};
use roxmltree::{Document, Node};
use std::f64::consts::TAU;
use std::ops::Range;

/// Deterministic SplitMix64 PRNG for reproducible templates, random flames, and mutations.
#[derive(Clone, Copy, Debug)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform float in `[0.0, 1.0)`.
    fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn range_f64(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }

    fn range_usize(&mut self, lo: usize, hi_inclusive: usize) -> usize {
        if hi_inclusive <= lo {
            return lo;
        }
        let span = (hi_inclusive - lo + 1) as u64;
        lo + (self.next_u64() % span) as usize
    }

    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        let idx = (self.next_u64() % (slice.len() as u64)) as usize;
        &slice[idx]
    }
}

/// Curated cross-platform (Linux & Windows x64) ordinary variation pool for random generation
/// and variation mutation on canonical double-quoted `<xform>` elements.
const ORDINARY_VAR_POOL: &[(&str, &[(&str, f64)])] = &[
    ("linear3D", &[]),
    ("spherical", &[]),
    ("swirl", &[]),
    ("bubble", &[]),
    ("arch", &[]),
    ("julia", &[]),
    ("julian", &[("julian_power", 2.0)]),
    ("spiral", &[]),
    ("disc", &[]),
    ("handkerchief", &[]),
    ("heart", &[]),
    ("horseshoe", &[]),
    ("polar", &[]),
    ("hyperbolic", &[]),
    ("diamond", &[]),
    ("butterfly", &[]),
    ("circlize", &[]),
    ("waves2", &[]),
    ("eyefish", &[]),
    ("rays", &[]),
    ("curl", &[]),
    ("gaussian_blur", &[]),
    ("cross", &[]),
    ("pdj", &[]),
    ("elliptic", &[]),
    ("lazysusan", &[]),
    ("foci", &[]),
    ("loonie", &[]),
    ("scry", &[]),
];

/// Subset of `ORDINARY_VAR_POOL` that does not require canonical double-quoted
/// `<xform>` opening tags in `rwildfire-cpu`, safe for insertion into legacy single-quoted XML.
const CORE_NON_CANONICAL_ORDINARY_POOL: &[(&str, &[(&str, f64)])] = &[
    ("linear3D", &[]),
    ("spherical", &[]),
    ("swirl", &[]),
    ("bubble", &[]),
    ("julia", &[]),
    ("spiral", &[]),
    ("disc", &[]),
    ("handkerchief", &[]),
    ("heart", &[]),
    ("horseshoe", &[]),
    ("hyperbolic", &[]),
    ("diamond", &[]),
    ("waves2", &[]),
    ("curl", &[]),
    ("gaussian_blur", &[]),
    ("cross", &[]),
    ("pdj", &[]),
    ("elliptic", &[]),
    ("lazysusan", &[]),
    ("foci", &[]),
    ("scry", &[]),
];

/// Curated cross-platform (Linux & Windows x64) solid 3D primary variations.
/// Every entry produces nonzero XY+Z surface geometry with explicit nontrivial defaults.
const SOLID_PRIMARY_VAR_POOL: &[(&str, &[(&str, f64)])] = &[
    ("linear3D", &[]),
    ("spherical3D", &[]),
    ("bubble", &[]),
    ("hemisphere", &[]),
    ("julia3D", &[("julia3D_power", 2.0)]),
    (
        "curl3D",
        &[("curl3D_cx", 0.2), ("curl3D_cy", 0.1), ("curl3D_cz", 0.1)],
    ),
    ("blob3D", &[]),
    ("square3D", &[]),
    ("ovoid3d", &[]),
    (
        "waves2_3D",
        &[("waves2_3D_freq", 2.0), ("waves2_3D_scale", 0.25)],
    ),
    ("sphere_nja", &[]),
];

/// Secondary solid 3D variation pool (adds Z-depth sculpting modifiers on top of primary XY geometry).
const SOLID_SECONDARY_VAR_POOL: &[(&str, &[(&str, f64)])] = &[
    ("linear3D", &[]),
    ("spherical3D", &[]),
    ("bubble", &[]),
    ("hemisphere", &[]),
    ("julia3D", &[("julia3D_power", 2.0)]),
    (
        "curl3D",
        &[("curl3D_cx", 0.2), ("curl3D_cy", 0.1), ("curl3D_cz", 0.1)],
    ),
    ("blob3D", &[]),
    ("square3D", &[]),
    ("ovoid3d", &[]),
    (
        "waves2_3D",
        &[("waves2_3D_freq", 2.0), ("waves2_3D_scale", 0.25)],
    ),
    ("sphere_nja", &[]),
    ("extrude", &[]),
    ("zcone", &[]),
    ("ztranslate", &[]),
];

/// Solid variations safe to insert into non-canonical single-quoted `<xform>` opening tags.
const CORE_NON_CANONICAL_SOLID_POOL: &[(&str, &[(&str, f64)])] = &[
    ("linear3D", &[]),
    ("spherical3D", &[]),
    ("bubble", &[]),
    ("hemisphere", &[]),
    ("curl3D", &[]),
    ("blob3D", &[]),
    ("ovoid3d", &[]),
    ("waves2_3D", &[]),
    ("sphere_nja", &[]),
    ("ztranslate", &[]),
];

/// Known numeric variation base names that `mutate_variations` is allowed to jitter.
/// Unknown attributes (e.g. `custom_id`), parameter aliases (e.g. `dc_cyl_offset`),
/// namespaced attributes, and fragile special variations (`dc_perlin`, `sattractor3D`,
/// `subflame_wf`, `obj_mesh_wf`) are strictly excluded.
const MUTABLE_VARIATION_BASE_NAMES: &[&str] = &[
    "acosech",
    "acosh",
    "acoth",
    "affine3D",
    "anamorphcyl",
    "apollony",
    "arch",
    "arcsech2",
    "arcsinh",
    "asteria",
    "atan",
    "attractor_flow",
    "auger",
    "bCollide",
    "bMod",
    "bSwirl",
    "bTransform",
    "barycentroid",
    "bbox3D",
    "bent",
    "bent2",
    "bi_linear",
    "bipolar",
    "blade",
    "blob",
    "blob3D",
    "blocky",
    "blur",
    "blur3D",
    "blur_circle",
    "blur_zoom",
    "boarders2",
    "brownian_js",
    "bsplit",
    "bubble",
    "bubble2",
    "bubbleT3D",
    "bubble_wf",
    "bulge",
    "busybrad",
    "butterfly",
    "butterfly3D",
    "bwrands",
    "bwraps7",
    "cannabiscurve_wf",
    "cell",
    "cell2",
    "chaosCubes",
    "checkerboard_wf",
    "checks",
    "circleLinear",
    "circleRand",
    "circlesplit",
    "circlize",
    "circlize2",
    "circus",
    "cloverleaf_wf",
    "collideoscope",
    "colorscale_wf",
    "combimirror",
    "cone",
    "conic",
    "cos",
    "coshq",
    "cosine",
    "cosq",
    "cot",
    "coth",
    "coth2_bs",
    "cpow",
    "cpow3",
    "crackle",
    "crop",
    "crop3D",
    "crop_polygon",
    "crop_triangle",
    "crop_vesica",
    "cross",
    "cross2",
    "csc",
    "csch",
    "cubic3D",
    "cubicLattice_3D",
    "curl",
    "curl3D",
    "curl_sp",
    "curliecue2",
    "curve",
    "cut_2ewangtile",
    "cut_alientext",
    "cut_hexdots",
    "cut_tileillusion",
    "cut_wood",
    "cylinder",
    "cylinder2",
    "cylinder_apo",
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
    "deltaA",
    "devil_warp",
    "diamond",
    "dinis_surface_wf",
    "disc",
    "disc3",
    "disc3d",
    "eCollide",
    "eJulia",
    "eMod",
    "eMotion",
    "ePush",
    "eSwirl",
    "eclipse",
    "edisc",
    "elliptic",
    "ennepers",
    "epispiral",
    "epispiral_wf",
    "escher",
    "ex",
    "exblur",
    "exp",
    "exp2_bs",
    "exp_multi",
    "exponential",
    "extrude",
    "eyefish",
    "fan",
    "fan2",
    "fdisc",
    "fibonacci2",
    "fisheye",
    "flatten",
    "flipcircle",
    "flipy",
    "flower",
    "flower_db",
    "flux",
    "foci",
    "fract_salamander_wf",
    "gaussian_blur",
    "gdoffs",
    "glitchy1",
    "glitchy2",
    "glynnSim1",
    "glynnSim2",
    "glynnSim2B",
    "glynnSim3",
    "glynnia",
    "glynnia3",
    "grid3d_wf",
    "gridout3D",
    "handkerchief",
    "heart",
    "heart_wf",
    "hemisphere",
    "hex_modulus",
    "hexes",
    "hexnix3D",
    "ho",
    "hole",
    "hole2",
    "horseshoe",
    "hourglass3D",
    "hyperbolic",
    "hypercrop",
    "hypershift2",
    "hypertile",
    "hypertile1",
    "hypertile2",
    "hypertile3D",
    "hypertile3D1",
    "hypertile3D2",
    "hypertile3D2b",
    "hypertile3Db",
    "idisc",
    "inflateZ_1",
    "inflateZ_6",
    "intersection",
    "inversion",
    "invpolar",
    "jac_cn",
    "jac_sn",
    "jubiQ",
    "julia",
    "julia3D",
    "julia3Dq",
    "julia3Dz",
    "julian",
    "julian2",
    "julian3Dx",
    "juliaq",
    "juliascope",
    "juliascope3Db",
    "kaleidoscope",
    "lace_js",
    "layered_spiral",
    "lazyTravis",
    "lazyjess",
    "lazysensen",
    "lazysusan",
    "line",
    "linear",
    "linear3D",
    "linearT",
    "linearT3D",
    "lissajous",
    "log",
    "log_apo",
    "log_db",
    "log_tile2",
    "loonie",
    "loonie2",
    "loonie_3D",
    "lozi",
    "mandelbox2D",
    "mandelbrot",
    "mcarpet",
    "minkQM",
    "minkowskope",
    "mobiq",
    "mobius",
    "mobius3D_with_inverse",
    "mobiusN",
    "modulus",
    "murl",
    "murl2",
    "nBlur",
    "ngon",
    "noise",
    "npolar",
    "obj_mesh_primitive_wf",
    "octagon",
    "onion",
    "onion2",
    "ortho",
    "oscilloscope",
    "oscilloscope2",
    "ovoid",
    "ovoid3d",
    "pRose3D",
    "panorama1",
    "panorama2",
    "parabola",
    "parallel",
    "parplot2d_wf",
    "pdj",
    "perspective",
    "phoenix_julia",
    "pie",
    "pie3D",
    "pixel_flow",
    "plane_wf",
    "plusrecip",
    "poincare3D",
    "pointgrid3d_wf",
    "pointgrid_wf",
    "polar",
    "polar2",
    "polarplot3d_wf",
    "polySurf",
    "popcorn",
    "popcorn2",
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
    "power",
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
    "pre_wave3D_wf",
    "pre_zscale",
    "pre_ztranslate",
    "prepost_affine",
    "prepost_circlize",
    "prepost_mobius",
    "primitives_wf",
    "projective",
    "radial_blur",
    "rational3",
    "rays",
    "rays1",
    "rays2",
    "rays3",
    "rectangles",
    "rhodonea",
    "rings2",
    "ripple",
    "rippled",
    "rose_wf",
    "roundspher3D",
    "scrambly",
    "scry",
    "scry2",
    "scry_3D",
    "sec",
    "sec2_bs",
    "secant2",
    "sech",
    "separation",
    "shredded",
    "shredlin",
    "sin",
    "sineblur",
    "sinh",
    "sinusoidal",
    "sph3D",
    "sphere_nja",
    "spherical",
    "spherical3D",
    "spherical3D_wf",
    "sphericalN",
    "spiral",
    "spiralwing",
    "spirograph",
    "split",
    "splits",
    "splits3D",
    "sqrt_acosech",
    "sqrt_acosh",
    "sqrt_acoth",
    "sqrt_asech",
    "sqrt_asinh",
    "sqrt_atanh",
    "square",
    "square3D",
    "squarize",
    "squirrel",
    "squish",
    "starblur",
    "stripes",
    "stripfit",
    "stwin",
    "superShape3d",
    "super_shape",
    "svf",
    "swirl",
    "synth",
    "tan",
    "tancos",
    "tangent3D",
    "tanh",
    "tanhq",
    "target",
    "taurus",
    "tile_reverse",
    "tqmirror",
    "trade",
    "truchet2",
    "truchet_ae",
    "truchet_fill",
    "truchet_hex_crop",
    "truchet_hex_fill",
    "twintrian",
    "twoface",
    "unpolar",
    "vibration2",
    "vogel",
    "voron",
    "w",
    "waffle",
    "wallpaper_js",
    "waveblur_wf",
    "waves",
    "waves2",
    "waves22",
    "waves23",
    "waves2_3D",
    "waves2_radial",
    "waves2_wf",
    "waves2b",
    "waves3",
    "waves3_wf",
    "waves42",
    "waves4_wf",
    "wdisc",
    "wedge",
    "wedge_julia",
    "wedge_sph",
    "whirligig",
    "whitney_umbrella",
    "whorl",
    "xerf",
    "xheart",
    "xtrb",
    "yin_yang",
    "yplot3d_wf",
    "zcone",
    "zscale",
    "ztranslate",
    "ztwister",
];

fn is_mutable_variation_name(raw_name: &str) -> bool {
    if raw_name.contains(':') {
        return false;
    }
    variation_base_name(raw_name)
        .is_some_and(|base| MUTABLE_VARIATION_BASE_NAMES.binary_search(&base).is_ok())
}

/// Built-in ready-to-render fractal templates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlameTemplate {
    /// Classic 3-transform contractive Sierpinski affine triangle with subtle bubble bloom.
    SierpinskiClassic,
    /// Swirling Julian spiral with rotational symmetry.
    JulianSpiral,
    /// Radiant spherical/swirl floral bloom.
    SphericalBloom,
    /// 3D shadow-casting solid fractal sculpture with dual distant lights and AO.
    SolidSculpt,
}

impl FlameTemplate {
    /// All built-in templates in presentation order.
    pub const ALL: &'static [Self] = &[
        Self::SierpinskiClassic,
        Self::JulianSpiral,
        Self::SphericalBloom,
        Self::SolidSculpt,
    ];

    /// Human-readable template title.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SierpinskiClassic => "Sierpinski Classic",
            Self::JulianSpiral => "Julian Spiral",
            Self::SphericalBloom => "Spherical Bloom",
            Self::SolidSculpt => "Solid 3D Sculpt",
        }
    }

    /// Short description shown in the New Flame picker.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::SierpinskiClassic => {
                "Contractive 3-transform affine triangle with gentle bubble accents"
            }
            Self::JulianSpiral => "Swirling Julian power-2 spiral with contrasting linear orbit",
            Self::SphericalBloom => "Layered spherical, swirl, and spiral luminous petals",
            Self::SolidSculpt => {
                "3D solid-rendered sculpture with FAST shadows, AO, and dual lights"
            }
        }
    }

    /// Suggested filename stem when saving a copy of a newly created template.
    #[must_use]
    pub const fn suggested_filename(self) -> &'static str {
        match self {
            Self::SierpinskiClassic => "sierpinski-classic.flame",
            Self::JulianSpiral => "julian-spiral.flame",
            Self::SphericalBloom => "spherical-bloom.flame",
            Self::SolidSculpt => "solid-3d-sculpt.flame",
        }
    }

    /// Whether this template uses solid 3D shading (`sld_render_enabled="1"`).
    #[must_use]
    pub const fn is_solid(self) -> bool {
        matches!(self, Self::SolidSculpt)
    }

    /// Builds a validated, ready-to-render `FlameDocument` from this template.
    #[must_use]
    pub fn build(self) -> FlameDocument {
        let xml = match self {
            Self::SierpinskiClassic => {
                let pal = format_palette_hex(&generate_palette_rgb(0x51E2_1001));
                format!(
                    "<flame name=\"Sierpinski Classic\" size=\"640 480\" center=\"0 0\" scale=\"150\" rotate=\"0\" quality=\"50\" oversample=\"1\" filter=\"0.0\" brightness=\"4.0\" gamma=\"4.0\" gamma_threshold=\"0.04\" vibrancy=\"1.0\" saturation=\"1.0\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <xform weight=\"1\" color=\"0.1\" symmetry=\"0.2\" coefs=\"0.5 0 0 0.5 -0.5 -0.35\" linear3D=\"0.9\" bubble=\"0.1\" />\n\
  <xform weight=\"1\" color=\"0.5\" symmetry=\"0.2\" coefs=\"0.5 0 0 0.5 0.5 -0.35\" linear3D=\"0.95\" swirl=\"0.05\" />\n\
  <xform weight=\"1\" color=\"0.85\" symmetry=\"0.2\" coefs=\"0.5 0 0 0.5 0 0.5\" linear3D=\"1\" />\n\
  <palette count=\"256\" format=\"RGB\">\n\
{pal}\n\
  </palette>\n\
</flame>\n"
                )
            }
            Self::JulianSpiral => {
                let pal = format_palette_hex(&generate_palette_rgb(0x7011_A402));
                format!(
                    "<flame name=\"Julian Spiral\" size=\"640 480\" center=\"0 0\" scale=\"140\" rotate=\"15\" quality=\"50\" oversample=\"1\" filter=\"0.0\" brightness=\"4.5\" gamma=\"3.8\" gamma_threshold=\"0.04\" vibrancy=\"1.0\" saturation=\"1.1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <xform weight=\"1.5\" color=\"0.15\" symmetry=\"0.4\" coefs=\"0.78 0.28 -0.28 0.78 0.12 -0.08\" linear3D=\"0.75\" swirl=\"0.25\" />\n\
  <xform weight=\"1.0\" color=\"0.75\" symmetry=\"0.2\" coefs=\"0.58 -0.18 0.18 0.58 -0.42 0.22\" julian=\"0.85\" julian_power=\"2\" julian_dist=\"1\" spherical=\"0.15\" />\n\
  <xform weight=\"0.6\" color=\"0.45\" symmetry=\"0.5\" coefs=\"0.45 0.12 -0.12 0.45 0.38 0.32\" bubble=\"0.6\" linear3D=\"0.4\" />\n\
  <palette count=\"256\" format=\"RGB\">\n\
{pal}\n\
  </palette>\n\
</flame>\n"
                )
            }
            Self::SphericalBloom => {
                let pal = format_palette_hex(&generate_palette_rgb(0xB100_3003));
                format!(
                    "<flame name=\"Spherical Bloom\" size=\"640 480\" center=\"0 0\" scale=\"135\" rotate=\"0\" quality=\"50\" oversample=\"1\" filter=\"0.0\" brightness=\"4.2\" gamma=\"4.0\" gamma_threshold=\"0.04\" vibrancy=\"1.0\" saturation=\"1.15\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <xform weight=\"1.2\" color=\"0.08\" symmetry=\"0.3\" coefs=\"0.62 0.22 -0.22 0.62 -0.32 -0.18\" spherical=\"0.7\" linear3D=\"0.3\" />\n\
  <xform weight=\"1.0\" color=\"0.52\" symmetry=\"0.3\" coefs=\"0.58 -0.26 0.26 0.58 0.34 -0.12\" swirl=\"0.55\" spiral=\"0.45\" />\n\
  <xform weight=\"0.8\" color=\"0.88\" symmetry=\"0.4\" coefs=\"0.48 0.1 -0.1 0.48 0.0 0.38\" bubble=\"0.65\" gaussian_blur=\"0.15\" linear3D=\"0.2\" />\n\
  <palette count=\"256\" format=\"RGB\">\n\
{pal}\n\
  </palette>\n\
</flame>\n"
                )
            }
            Self::SolidSculpt => {
                let pal = format_palette_hex(&generate_palette_rgb(0x501D_4004));
                format!(
                    "<flame name=\"Solid 3D Sculpt\" sld_render_enabled=\"1\" sld_render_ao_enabled=\"1\" sld_render_ao_intensity=\"0.6\" sld_render_shadow_type=\"FAST\" sld_render_shadowmap_size=\"256\" sld_render_ligtht_count=\"2\" sld_render_light_altitude0=\"44\" sld_render_light_azimuth0=\"-32\" sld_render_light_intensity0=\"0.9\" sld_render_light_red0=\"1\" sld_render_light_green0=\"1\" sld_render_light_blue0=\"1\" sld_render_light_shadows0=\"1\" sld_render_light_shadow_intensity0=\"0.85\" sld_render_light_altitude1=\"58\" sld_render_light_azimuth1=\"52\" sld_render_light_intensity1=\"0.65\" sld_render_light_red1=\"1\" sld_render_light_green1=\"1\" sld_render_light_blue1=\"1\" sld_render_light_shadows1=\"0\" sld_render_light_shadow_intensity1=\"0.6\" size=\"320 240\" center=\"0 0\" scale=\"95\" cam_pitch=\"0.35\" cam_yaw=\"0.42\" cam_persp=\"0.15\" preserve_z=\"1\" quality=\"30\" oversample=\"1\" filter=\"1.0\" brightness=\"4.0\" gamma=\"4.0\" gamma_threshold=\"0.04\" background=\"0.08 0.11 0.16\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\" fg_opacity=\"1.0\" vibrancy=\"1.0\" saturation=\"1.1\">\n\
  <xform weight=\"1.2\" color=\"0.18\" symmetry=\"0.3\" coefs=\"0.62 0.16 -0.16 0.62 -0.42 -0.2\" yzCoefs=\"0.7 0.15 -0.15 0.7 0.1 0.25\" linear3D=\"0.6\" bubble=\"0.4\" />\n\
  <xform weight=\"1.1\" color=\"0.58\" symmetry=\"0.25\" coefs=\"0.56 -0.18 0.18 0.56 0.42 -0.15\" yzCoefs=\"0.65 -0.18 0.18 0.65 -0.15 0.18\" spherical3D=\"0.55\" hemisphere=\"0.45\" />\n\
  <xform weight=\"0.9\" color=\"0.88\" symmetry=\"0.35\" coefs=\"0.54 0.12 -0.12 0.54 0.02 0.42\" linear3D=\"0.75\" ztranslate=\"0.25\" />\n\
  <palette count=\"256\" format=\"RGB\">\n\
{pal}\n\
  </palette>\n\
</flame>\n"
                )
            }
        };
        FlameDocument::open(&xml).expect("built-in template XML must always be valid")
    }
}

/// Generates a vibrant, smooth 256-entry RGB cosine palette deterministically from `seed`.
#[must_use]
pub fn generate_palette_rgb(seed: u64) -> [[u8; 3]; 256] {
    let mut rng = SplitMix64::new(seed ^ 0xA5A5_5A5A_F0F0_0F0F);
    let base = [
        rng.range_f64(0.38, 0.62),
        rng.range_f64(0.38, 0.62),
        rng.range_f64(0.38, 0.62),
    ];
    let amp = [
        rng.range_f64(0.32, 0.48),
        rng.range_f64(0.32, 0.48),
        rng.range_f64(0.32, 0.48),
    ];
    let freq = [
        rng.range_f64(0.8, 2.2),
        rng.range_f64(0.8, 2.2),
        rng.range_f64(0.8, 2.2),
    ];
    let phase = [
        rng.range_f64(0.0, 1.0),
        rng.range_f64(0.0, 1.0),
        rng.range_f64(0.0, 1.0),
    ];
    let mut palette = [[0u8; 3]; 256];
    for (i, rgb) in palette.iter_mut().enumerate() {
        let t = (i as f64) / 256.0;
        for ch in 0..3 {
            let v =
                (base[ch] + amp[ch] * (TAU * (freq[ch] * t + phase[ch])).cos()).clamp(0.05, 1.0);
            rgb[ch] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
    palette
}

pub(crate) fn format_palette_hex(rgb: &[[u8; 3]; 256]) -> String {
    let mut out = String::with_capacity(256 * 6 + 32 * 2);
    for (i, [r, g, b]) in rgb.iter().enumerate() {
        out.push_str(&format!("{r:02X}{g:02X}{b:02X}"));
        if i % 16 == 15 && i + 1 < 256 {
            out.push('\n');
        }
    }
    out
}

fn round4(v: f64) -> f64 {
    let r = (v * 10_000.0).round() / 10_000.0;
    if r == 0.0 {
        0.0
    } else {
        r
    }
}

fn format_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_owned()
    } else {
        v.to_string()
    }
}

/// Generates a contractive 2×3 affine matrix `[a, b, c, d, e, f]` whose linear part has
/// singular values in `[0.42, 0.72]` so orbits converge cleanly near the viewport center.
fn random_contractive_coefs(rng: &mut SplitMix64) -> [f64; 6] {
    let sx = rng.range_f64(0.42, 0.72) * if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
    let sy = rng.range_f64(0.42, 0.72) * if rng.next_u64() & 1 == 0 { 1.0 } else { -1.0 };
    let angle = rng.range_f64(0.0, TAU);
    let (s, c) = angle.sin_cos();
    let e = rng.range_f64(-0.65, 0.65);
    let f = rng.range_f64(-0.65, 0.65);
    [
        round4(sx * c),
        round4(sx * s),
        round4(-sy * s),
        round4(sy * c),
        round4(e),
        round4(f),
    ]
}

/// Deterministically generates a valid, ready-to-render ordinary or solid `FlameDocument`
/// from `seed`. Identical `(seed, solid)` inputs always produce byte-identical XML.
#[must_use]
pub fn generate_random_flame(seed: u64, solid: bool) -> FlameDocument {
    let mut rng = SplitMix64::new(
        seed ^ if solid {
            0x501D_CAFE_BEEF_0001
        } else {
            0x02D1_CAFE_BEEF_0002
        },
    );
    // Solid flames use 3..=4 transforms with a guaranteed 3D surface anchor on transform 0
    // so every seed builds non-degenerate volumetric geometry instead of sparse 2-transform dust.
    let xform_count = if solid {
        rng.range_usize(3, 4)
    } else {
        rng.range_usize(2, 4)
    };
    let palette = generate_palette_rgb(rng.next_u64());
    let pal_hex = format_palette_hex(&palette);
    let primary_pool = if solid {
        SOLID_PRIMARY_VAR_POOL
    } else {
        ORDINARY_VAR_POOL
    };
    let secondary_pool = if solid {
        SOLID_SECONDARY_VAR_POOL
    } else {
        ORDINARY_VAR_POOL
    };

    let mut xforms_xml = String::new();
    for i in 0..xform_count {
        let weight = round4(rng.range_f64(0.6, 1.8));
        let color = round4((i as f64 + rng.range_f64(0.1, 0.8)) / (xform_count as f64));
        let symmetry = round4(rng.range_f64(-0.2, 0.6));
        let [a, b, c, d, e, f] = random_contractive_coefs(&mut rng);

        // Anchor transform 0 with a strong contractive XY/3D surface variation, and ensure every
        // subsequent solid transform has an XY-producing primary variation.
        type VarPick<'a> = (&'a str, f64, &'a [(&'a str, f64)]);
        let mut vars: Vec<VarPick<'_>> = Vec::new();
        if i == 0 {
            if solid {
                const SOLID_ANCHORS: &[&str] = &["hemisphere", "sphere_nja", "square3D", "bubble"];
                let &anchor = rng.pick(SOLID_ANCHORS);
                vars.push((anchor, round4(rng.range_f64(0.55, 0.85)), &[]));
                vars.push(("linear3D", round4(rng.range_f64(0.3, 0.55)), &[]));
            } else {
                let anchor = "linear3D";
                vars.push((anchor, round4(rng.range_f64(0.55, 0.85)), &[]));
                let &(v2, params2) = rng.pick(secondary_pool);
                if v2 != anchor {
                    vars.push((v2, round4(rng.range_f64(0.2, 0.55)), params2));
                }
            }
        } else {
            let &(v1, params1) = rng.pick(primary_pool);
            let amt1 = round4(rng.range_f64(0.45, 0.95));
            vars.push((v1, amt1, params1));
            if rng.next_f64() < 0.65 {
                let &(v2, params2) = rng.pick(secondary_pool);
                if v2 != v1 {
                    vars.push((v2, round4(rng.range_f64(0.15, 0.45)), params2));
                }
            }
        }

        xforms_xml.push_str(&format!(
            "  <xform weight=\"{weight}\" color=\"{color}\" symmetry=\"{symmetry}\" coefs=\"{a} {b} {c} {d} {e} {f}\""
        ));
        if solid {
            let yz_s = round4(rng.range_f64(0.48, 0.78));
            let yz_ang = rng.range_f64(-0.6, 0.6);
            let (ys, yc) = yz_ang.sin_cos();
            let ye = round4(rng.range_f64(-0.35, 0.35));
            let yf = round4(rng.range_f64(-0.35, 0.35));
            xforms_xml.push_str(&format!(
                " yzCoefs=\"{} {} {} {} {ye} {yf}\"",
                round4(yz_s * yc),
                round4(yz_s * ys),
                round4(-yz_s * ys),
                round4(yz_s * yc),
            ));
        }
        for (vname, vamt, vparams) in vars {
            xforms_xml.push_str(&format!(" {vname}=\"{vamt}\""));
            for &(pname, pval) in vparams {
                xforms_xml.push_str(&format!(" {pname}=\"{pval}\""));
            }
        }
        xforms_xml.push_str(" />\n");
    }

    let xml = if solid {
        let pitch = round4(rng.range_f64(0.15, 0.55));
        let yaw = round4(rng.range_f64(-0.7, 0.7));
        let alt0 = round4(rng.range_f64(30.0, 68.0));
        let az0 = round4(rng.range_f64(-70.0, 70.0));
        let alt1 = round4(rng.range_f64(35.0, 75.0));
        let az1 = round4(rng.range_f64(90.0, 210.0));
        format!(
            "<flame name=\"Random Solid {seed}\" sld_render_enabled=\"1\" sld_render_ao_enabled=\"1\" sld_render_ao_intensity=\"0.6\" sld_render_shadow_type=\"FAST\" sld_render_shadowmap_size=\"256\" sld_render_ligtht_count=\"2\" sld_render_light_altitude0=\"{alt0}\" sld_render_light_azimuth0=\"{az0}\" sld_render_light_intensity0=\"0.9\" sld_render_light_red0=\"1\" sld_render_light_green0=\"1\" sld_render_light_blue0=\"1\" sld_render_light_shadows0=\"1\" sld_render_light_shadow_intensity0=\"0.85\" sld_render_light_altitude1=\"{alt1}\" sld_render_light_azimuth1=\"{az1}\" sld_render_light_intensity1=\"0.6\" sld_render_light_red1=\"1\" sld_render_light_green1=\"1\" sld_render_light_blue1=\"1\" sld_render_light_shadows1=\"0\" sld_render_light_shadow_intensity1=\"0.6\" size=\"320 240\" center=\"0 0\" scale=\"95\" cam_pitch=\"{pitch}\" cam_yaw=\"{yaw}\" cam_persp=\"0.12\" preserve_z=\"1\" quality=\"30\" oversample=\"1\" filter=\"1.0\" brightness=\"4.0\" gamma=\"4.0\" gamma_threshold=\"0.04\" background=\"0.06 0.08 0.12\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\" fg_opacity=\"1.0\" vibrancy=\"1.0\" saturation=\"1.1\">\n\
{xforms_xml}\
  <palette count=\"256\" format=\"RGB\">\n\
{pal_hex}\n\
  </palette>\n\
</flame>\n"
        )
    } else {
        let rotate = round4(rng.range_f64(-45.0, 45.0));
        format!(
            "<flame name=\"Random Flame {seed}\" size=\"640 480\" center=\"0 0\" scale=\"145\" rotate=\"{rotate}\" quality=\"50\" oversample=\"1\" filter=\"0.0\" brightness=\"4.2\" gamma=\"4.0\" gamma_threshold=\"0.04\" vibrancy=\"1.0\" saturation=\"1.05\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
{xforms_xml}\
  <palette count=\"256\" format=\"RGB\">\n\
{pal_hex}\n\
  </palette>\n\
</flame>\n"
        )
    };
    FlameDocument::open(&xml).expect("generated random flame XML must always be valid")
}

fn validate_strength(strength: f64) -> Result<(), DocumentError> {
    if !strength.is_finite() {
        return Err(DocumentError::NonFiniteNumber {
            attribute: "strength".to_owned(),
        });
    }
    if !(0.0..=1.0).contains(&strength) {
        return Err(DocumentError::InvalidRootValue {
            attribute: "strength",
            reason: "mutation strength must be within 0..=1".to_owned(),
        });
    }
    Ok(())
}

fn validate_layer_index(doc: &FlameDocument, layer: Option<usize>) -> Result<(), DocumentError> {
    match (doc.layout(), layer) {
        (Layout::Ordinary, None) => Ok(()),
        (Layout::Ordinary, Some(_)) => Err(DocumentError::InvalidRootValue {
            attribute: "layer",
            reason: "ordinary flames do not accept a layer index".to_owned(),
        }),
        (Layout::Layered, Some(idx)) if idx < doc.layer_count() => Ok(()),
        (Layout::Layered, Some(idx)) => Err(DocumentError::InvalidRootValue {
            attribute: "layer",
            reason: format!("layer index {idx} out of range (0..{})", doc.layer_count()),
        }),
        (Layout::Layered, None) => Err(DocumentError::InvalidRootValue {
            attribute: "layer",
            reason: "layered flames require an explicit layer index".to_owned(),
        }),
    }
}

/// Applies strictly disjoint `(Range<usize>, String)` byte splices to `source` in a single
/// linear pass (`O(source.len())` time and memory).
fn apply_disjoint_splices(
    source: &str,
    mut splices: Vec<(Range<usize>, String)>,
) -> Result<String, DocumentError> {
    if splices.is_empty() {
        return Ok(source.to_owned());
    }
    splices.sort_by_key(|(range, _)| (range.start, range.end));
    let mut prev_end = 0usize;
    let mut extra_len: isize = 0;
    for (range, repl) in &splices {
        if range.start < prev_end
            || range.start > range.end
            || range.end > source.len()
            || !source.is_char_boundary(range.start)
            || !source.is_char_boundary(range.end)
        {
            return Err(DocumentError::EditNotApplied);
        }
        prev_end = range.end;
        extra_len += repl.len() as isize - (range.end - range.start) as isize;
    }
    let cap = (source.len() as isize + extra_len).max(0) as usize;
    let mut out = String::with_capacity(cap);
    let mut cursor = 0usize;
    for (range, repl) in splices {
        out.push_str(&source[cursor..range.start]);
        out.push_str(&repl);
        cursor = range.end;
    }
    out.push_str(&source[cursor..]);
    Ok(out)
}

/// Checks whether an `<xform>` opening tag uses canonical double-quoted attributes
/// (`attr="value"` with whitespace before every attribute and no single-quoted attributes).
fn xform_tag_is_canonical_double_quoted(source: &str, node: Node<'_, '_>) -> bool {
    let range = node.range();
    if range.start >= range.end || range.end > source.len() {
        return false;
    }
    let bytes = source.as_bytes();
    for attr in node.attributes() {
        let full = attr.range();
        if full.start <= range.start
            || full.end > range.end
            || !bytes[full.start - 1].is_ascii_whitespace()
        {
            return false;
        }
        let slice = &source[full.clone()];
        let Some(eq_rel) = slice.find('=') else {
            return false;
        };
        let after_eq = &slice[eq_rel + 1..];
        if !after_eq.starts_with('"') || !after_eq.ends_with('"') || after_eq.len() < 2 {
            return false;
        }
    }
    true
}

fn round_preserving_scale(val: f64, ref_scale: f64) -> f64 {
    if ref_scale >= 1.0e-2 {
        round4(val)
    } else if val == 0.0 {
        0.0
    } else {
        val
    }
}

/// Computes single-pass O(file_size) affine mutation splices on `doc`.
fn build_affine_mutated_xml(
    doc: &FlameDocument,
    seed: u64,
    strength: f64,
) -> Result<Option<String>, DocumentError> {
    let mut rng = SplitMix64::new(seed ^ 0xAFF1_4E00_0000_0001);
    let source = doc.active_flame_xml();
    let parsed = sanitize_indexed_xform_attrs(source);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc.root_element();

    let mut splices: Vec<(Range<usize>, String)> = Vec::new();
    for tf in doc.transforms() {
        let Some([a, b, c, d, e, f]) = tf.coefs() else {
            continue;
        };
        let id = tf.id();
        let angle = rng.range_f64(-0.45, 0.45) * strength;
        let (s, co) = angle.sin_cos();
        let sc_x = 1.0 + rng.range_f64(-0.22, 0.22) * strength;
        let sc_y = 1.0 + rng.range_f64(-0.22, 0.22) * strength;
        let na_raw = (a * co - b * s) * sc_x;
        let nb_raw = (a * s + b * co) * sc_x;
        let nc_raw = (c * co - d * s) * sc_y;
        let nd_raw = (c * s + d * co) * sc_y;

        let lin_scale = a.abs().max(b.abs()).max(c.abs()).max(d.abs());
        let trans_scale = e.abs().max(f.abs());
        let trans_step = (trans_scale * 0.25).max(0.35);
        let ne_raw = e + rng.range_f64(-trans_step, trans_step) * strength;
        let nf_raw = f + rng.range_f64(-trans_step, trans_step) * strength;

        if ![na_raw, nb_raw, nc_raw, nd_raw, ne_raw, nf_raw]
            .iter()
            .all(|v| v.is_finite())
        {
            continue;
        }

        let mut na = round_preserving_scale(na_raw, lin_scale);
        let mut nb = round_preserving_scale(nb_raw, lin_scale);
        let mut nc = round_preserving_scale(nc_raw, lin_scale);
        let mut nd = round_preserving_scale(nd_raw, lin_scale);
        // Preserve nonsingularity if the original linear part had nonzero determinant.
        let orig_det = a * d - b * c;
        if orig_det.is_finite() && orig_det != 0.0 && (na * nd - nb * nc) == 0.0 {
            na = na_raw;
            nb = nb_raw;
            nc = nc_raw;
            nd = nd_raw;
        }
        let ne = round_preserving_scale(ne_raw, trans_scale.max(1.0));
        let nf = round_preserving_scale(nf_raw, trans_scale.max(1.0));
        let next = [na, nb, nc, nd, ne, nf];
        if !next.iter().all(|v| v.is_finite()) {
            continue;
        }

        let node = locate_transform(root, doc.layout(), id)?;
        let (span, raw_value) = coefs_span(source, node, id)?;
        let Ok(token_ranges) = coef_token_ranges(raw_value) else {
            continue;
        };
        let orig = [a, b, c, d, e, f];
        for i in 0..6 {
            if next[i] != orig[i] {
                let abs_start = span.start + token_ranges[i].start;
                let abs_end = span.start + token_ranges[i].end;
                splices.push((abs_start..abs_end, format_num(next[i])));
            }
        }
    }

    if splices.is_empty() {
        return Ok(None);
    }
    let out = apply_disjoint_splices(source, splices)?;
    Ok((out != source).then_some(out))
}

/// Computes single-pass O(file_size) variation mutation splices on `doc`.
fn build_variation_mutated_xml(
    doc: &FlameDocument,
    seed: u64,
    strength: f64,
) -> Result<Option<String>, DocumentError> {
    let mut rng = SplitMix64::new(seed ^ 0x7A21_A710_0000_0002);
    let is_solid = doc.is_solid();
    let source = doc.active_flame_xml();
    let parsed = sanitize_indexed_xform_attrs(source);
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let root = xml_doc.root_element();

    let mut splices: Vec<(Range<usize>, String)> = Vec::new();
    for tf in doc.transforms() {
        let id = tf.id();
        let node = locate_transform(root, doc.layout(), id)?;
        let resolved = tf.variations();

        // Count active (nonzero) variations that are NOT mutated so we know whether
        // jittering mutable variations could leave the transform with zero active variations.
        let mut active_immutable = 0usize;
        let mut active_mutable: Vec<(&str, f64)> = Vec::new();
        for v in &resolved {
            if v.amount == 0.0 {
                continue;
            }
            if is_mutable_variation_name(&v.name) {
                active_mutable.push((v.name.as_str(), v.amount));
            } else {
                active_immutable += 1;
            }
        }

        // Compute candidate new amounts for active mutable variations.
        let mut next_amounts: Vec<(&str, f64, f64)> = Vec::with_capacity(active_mutable.len());
        let mut remaining_nonzero = active_immutable;
        for &(vname, amt) in &active_mutable {
            let delta = rng.range_f64(-0.35, 0.35) * strength;
            let mut next = round4((amt + delta).clamp(-2.5, 2.5));
            if next != 0.0 {
                remaining_nonzero += 1;
            }
            next_amounts.push((vname, amt, next));
            let _ = &mut next;
        }
        // Never allow jitter to zero out the last active variation on a transform.
        if remaining_nonzero == 0 && !next_amounts.is_empty() {
            let (_, orig_amt, ref mut first_next) = next_amounts[0];
            *first_next = if orig_amt >= 0.0 { 0.05 } else { -0.05 };
        }

        // Map raw attribute names on this node to their exact quoted value spans.
        let mut attr_spans: Vec<(&str, Range<usize>)> = Vec::new();
        for attr in node.attributes() {
            if let Some((raw_name, val_range, _, _)) = raw_attr_parts(source, &attr) {
                attr_spans.push((raw_name, val_range));
            }
        }

        for (vname, orig_amt, next_amt) in next_amounts {
            if next_amt != orig_amt {
                if let Some((_, val_range)) = attr_spans.iter().find(|(n, _)| *n == vname) {
                    splices.push((val_range.clone(), format_num(next_amt)));
                }
            }
        }

        // Optionally blend in one clean cross-platform variation if < 3 variations are present.
        if resolved.len() < 3 && rng.next_f64() < 0.45 * strength {
            let canonical = xform_tag_is_canonical_double_quoted(source, node);
            let pool = match (is_solid, canonical) {
                (true, true) => SOLID_SECONDARY_VAR_POOL,
                (true, false) => CORE_NON_CANONICAL_SOLID_POOL,
                (false, true) => ORDINARY_VAR_POOL,
                (false, false) => CORE_NON_CANONICAL_ORDINARY_POOL,
            };
            let &(cand_name, cand_params) = rng.pick(pool);
            let already_present = attr_spans.iter().any(|(n, _)| *n == cand_name)
                || cand_params
                    .iter()
                    .any(|&(p, _)| attr_spans.iter().any(|(n, _)| *n == p));
            if !already_present {
                let add_amt = round4(rng.range_f64(0.1, 0.35) * strength.max(0.25)).max(0.05);
                if let Ok(insert_at) = find_opening_tag_insert_point(source, node, id) {
                    let mut insertion = format!(" {cand_name}=\"{}\"", format_num(add_amt));
                    for &(pname, pval) in cand_params {
                        insertion.push_str(&format!(" {pname}=\"{}\"", format_num(pval)));
                    }
                    splices.push((insert_at..insert_at, insertion));
                }
            }
        }
    }

    if splices.is_empty() {
        return Ok(None);
    }
    let out = apply_disjoint_splices(source, splices)?;
    Ok((out != source).then_some(out))
}

fn format_hex_byte_preserving_case(
    val: u8,
    orig_hi: u8,
    orig_lo: u8,
    default_lower: bool,
) -> [u8; 2] {
    let encode_nibble = |n: u8, orig: u8| -> u8 {
        if n < 10 {
            b'0' + n
        } else {
            let lower = if matches!(orig, b'a'..=b'f') {
                true
            } else if matches!(orig, b'A'..=b'F') {
                false
            } else {
                default_lower
            };
            (if lower { b'a' } else { b'A' }) + (n - 10)
        }
    };
    [
        encode_nibble(val >> 4, orig_hi),
        encode_nibble(val & 0x0F, orig_lo),
    ]
}

fn build_palette_mutated_xml(
    doc: &FlameDocument,
    layer: Option<usize>,
    seed: u64,
    strength: f64,
) -> Result<Option<String>, DocumentError> {
    let parsed = sanitize_indexed_xform_attrs(doc.active_flame_xml());
    let xml_doc =
        Document::parse(&parsed).map_err(|error| DocumentError::MalformedXml(error.to_string()))?;
    let palette_node = locate_palette_node(&xml_doc, doc.layout(), layer)?;
    let offsets = extract_palette_hex_offsets(doc.active_flame_xml(), palette_node)?;
    let Some(cur_rgb) = doc.palette_rgb(layer) else {
        return Err(DocumentError::InvalidPalette {
            reason: "could not decode palette RGB".to_owned(),
        });
    };

    let mut rng = SplitMix64::new(seed ^ 0x9A1E_77E0_0000_0003);
    let target_rgb = generate_palette_rgb(rng.next_u64());
    let shift = ((rng.range_f64(-96.0, 96.0) * strength).round() as i32).rem_euclid(256) as usize;
    let orig_bytes = doc.active_flame_xml().as_bytes();
    let default_lower = offsets
        .iter()
        .take(32)
        .any(|&pos| matches!(orig_bytes[pos], b'a'..=b'f'));

    let mut out = orig_bytes.to_vec();
    let mut changed = false;
    for i in 0..256 {
        let src = cur_rgb[(i + 256 - shift) % 256];
        let dst = target_rgb[i];
        for ch in 0..3 {
            let v = f64::from(src[ch]) * (1.0 - strength) + f64::from(dst[ch]) * strength;
            let blended = (v + 0.5).clamp(0.0, 255.0) as u8;
            // Skip unchanged RGB channel bytes so casing-only rewrites can never occur.
            if blended == cur_rgb[i][ch] {
                continue;
            }
            let pos_hi = offsets[i * 6 + ch * 2];
            let pos_lo = offsets[i * 6 + ch * 2 + 1];
            let [hi, lo] = format_hex_byte_preserving_case(
                blended,
                orig_bytes[pos_hi],
                orig_bytes[pos_lo],
                default_lower,
            );
            if out[pos_hi] != hi {
                out[pos_hi] = hi;
                changed = true;
            }
            if out[pos_lo] != lo {
                out[pos_lo] = lo;
                changed = true;
            }
        }
    }
    if !changed {
        return Ok(None);
    }
    let candidate = String::from_utf8(out).map_err(|_| DocumentError::InvalidPalette {
        reason: "palette mutation produced invalid UTF-8".to_owned(),
    })?;
    Ok(Some(candidate))
}

impl FlameDocument {
    /// Losslessly mutates all editable ordinary `<xform>` transforms' 2×3 affine coefficients
    /// atomically in a **single undo step** (`O(source.len())` memory), preserving every other
    /// XML byte untouched (including `<finalxform>` elements).
    pub fn mutate_affines(&mut self, seed: u64, strength: f64) -> Result<bool, DocumentError> {
        validate_strength(strength)?;
        if strength == 0.0 {
            return Ok(false);
        }
        let Some(candidate) = build_affine_mutated_xml(self, seed, strength)? else {
            return Ok(false);
        };
        self.commit_root_candidate(candidate)
    }

    /// Losslessly mutates recognized active variation weights (and optionally blends a safe
    /// cross-platform variation) across ordinary `<xform>` transforms in a **single undo step**
    /// (`O(source.len())` memory), leaving `<finalxform>` elements untouched.
    pub fn mutate_variations(&mut self, seed: u64, strength: f64) -> Result<bool, DocumentError> {
        validate_strength(strength)?;
        if strength == 0.0 {
            return Ok(false);
        }
        let Some(candidate) = build_variation_mutated_xml(self, seed, strength)? else {
            return Ok(false);
        };
        self.commit_root_candidate(candidate)
    }

    /// Losslessly mutates the 256-entry RGB `<palette>` in-place (preserving CRLF/LF,
    /// indentation, comments, and hex casing) in a **single undo step**.
    pub fn mutate_palette(
        &mut self,
        layer: Option<usize>,
        seed: u64,
        strength: f64,
    ) -> Result<bool, DocumentError> {
        validate_strength(strength)?;
        validate_layer_index(self, layer)?;
        if strength == 0.0 {
            self.palette_rotatable(layer)?;
            return Ok(false);
        }
        let Some(candidate) = build_palette_mutated_xml(self, layer, seed, strength)? else {
            return Ok(false);
        };
        self.commit_root_candidate(candidate)
    }

    /// Atomically applies affine, variation, and (when a rotatable `<palette>` is present
    /// on the validated layer) palette mutations in a **single undo step** (`O(source.len())` memory).
    pub fn mutate_all(
        &mut self,
        layer: Option<usize>,
        seed: u64,
        strength: f64,
    ) -> Result<bool, DocumentError> {
        validate_strength(strength)?;
        validate_layer_index(self, layer)?;
        if strength == 0.0 {
            return Ok(false);
        }
        let mut current_xml = self.active_flame_xml().to_owned();
        let mut changed = false;

        if let Some(next_xml) = build_affine_mutated_xml(self, seed, strength)? {
            current_xml = next_xml;
            changed = true;
        }
        let step_doc = if changed {
            FlameDocument::open(&current_xml)?
        } else {
            FlameDocument::open(self.active_flame_xml())?
        };
        if let Some(next_xml) = build_variation_mutated_xml(&step_doc, seed, strength)? {
            current_xml = next_xml;
            changed = true;
        }
        let pal_doc = if changed {
            FlameDocument::open(&current_xml)?
        } else {
            step_doc
        };
        if pal_doc.palette_rotatable(layer).is_ok() {
            if let Some(next_xml) = build_palette_mutated_xml(&pal_doc, layer, seed, strength)? {
                current_xml = next_xml;
                changed = true;
            }
        }

        if !changed || current_xml == self.active_flame_xml() {
            return Ok(false);
        }
        self.commit_root_candidate(current_xml)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutable_variation_base_names_table_is_sorted_and_excludes_specials() {
        assert!(MUTABLE_VARIATION_BASE_NAMES.windows(2).all(|w| w[0] < w[1]));
        for special in ["dc_perlin", "sattractor3D", "subflame_wf", "obj_mesh_wf"] {
            assert!(!is_mutable_variation_name(special));
            assert!(!is_mutable_variation_name(&format!("{special}#1#")));
        }
        assert!(!is_mutable_variation_name("custom_id"));
        assert!(!is_mutable_variation_name("dc_cyl_offset"));
        assert!(!is_mutable_variation_name("ns:linear3D"));
        assert!(is_mutable_variation_name("linear3D"));
        assert!(is_mutable_variation_name("nBlur#1#"));
    }
}
