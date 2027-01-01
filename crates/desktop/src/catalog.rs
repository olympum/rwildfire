// SPDX-License-Identifier: GPL-3.0-or-later
//! Curated, platform- and mode-aware catalog of deterministic variations
//! supported by `rwildfire-cpu`, with atomic insertion recipes for required defaults.

/// One-click variation insertion recipe for the desktop variation picker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct VariationSpec {
    pub(crate) name: &'static str,
    pub(crate) default_amount: f64,
    pub(crate) extra_params: &'static [(&'static str, f64)],
    pub(crate) windows_supported: bool,
    pub(crate) ordinary_supported: bool,
    pub(crate) solid_supported: bool,
}

impl VariationSpec {
    pub(crate) fn is_available(self, is_solid: bool) -> bool {
        let platform_ok = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            true
        } else {
            self.windows_supported
        };
        let mode_ok = if is_solid {
            self.solid_supported
        } else {
            self.ordinary_supported
        };
        platform_ok && mode_ok
    }
}

const fn plain(name: &'static str) -> VariationSpec {
    VariationSpec {
        name,
        default_amount: 0.5,
        extra_params: &[],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    }
}

const fn linux_only(name: &'static str) -> VariationSpec {
    VariationSpec {
        name,
        default_amount: 0.5,
        extra_params: &[],
        windows_supported: false,
        ordinary_supported: true,
        solid_supported: true,
    }
}

/// Deterministic variations addable from the desktop picker, sorted alphabetically.
/// Variations requiring external/inline hex payloads (`subflame_wf`, `obj_mesh_wf`)
/// are intentionally excluded from the one-click numeric picker.
pub(crate) const SUPPORTED_VARIATIONS: &[VariationSpec] = &[
    plain("acosech"),
    linux_only("acosh"),
    linux_only("acoth"),
    plain("affine3D"),
    plain("arch"),
    plain("asteria"),
    plain("auger"),
    plain("bCollide"),
    plain("bMod"),
    plain("bSwirl"),
    plain("bTransform"),
    linux_only("bipolar"),
    plain("blob3D"),
    plain("blur"),
    plain("blur3D"),
    plain("boarders2"),
    VariationSpec {
        name: "brownian_js",
        default_amount: 0.5,
        extra_params: &[("brownian_js_seed", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("bubble"),
    plain("bubble2"),
    plain("bubbleT3D"),
    plain("butterfly"),
    plain("butterfly3D"),
    plain("bwrands"),
    plain("bwraps7"),
    plain("circleRand"),
    plain("circlize"),
    plain("circlize2"),
    plain("cos"),
    plain("cpow"),
    plain("crackle"),
    plain("crop"),
    plain("cross"),
    plain("cross2"),
    plain("curl"),
    plain("curl3D"),
    plain("curl_sp"),
    plain("cylinder"),
    plain("cylinder_apo"),
    plain("dc_carpet"),
    plain("dc_carpet3D"),
    plain("dc_cube"),
    plain("dc_cylinder"),
    plain("dc_cylinder2"),
    plain("dc_dmodulus"),
    VariationSpec {
        name: "dc_perlin",
        default_amount: 0.0,
        extra_params: &[],
        windows_supported: true,
        ordinary_supported: false,
        solid_supported: true,
    },
    plain("diamond"),
    plain("disc"),
    plain("eCollide"),
    linux_only("eJulia"),
    plain("eMotion"),
    plain("eSwirl"),
    plain("eclipse"),
    plain("elliptic"),
    plain("epispiral"),
    plain("escher"),
    plain("extrude"),
    plain("eyefish"),
    plain("fan2"),
    plain("flatten"),
    plain("flower_db"),
    plain("flux"),
    plain("foci"),
    plain("gaussian_blur"),
    plain("glynnSim2"),
    plain("glynnSim3"),
    plain("glynnia"),
    plain("grid3d_wf"),
    plain("handkerchief"),
    plain("heart"),
    plain("hemisphere"),
    plain("hole2"),
    plain("horseshoe"),
    plain("hyperbolic"),
    plain("hypertile3D1"),
    plain("hypertile3D2"),
    VariationSpec {
        name: "inflateZ_1",
        default_amount: 0.5,
        extra_params: &[("inflateZ_1_fx_priority", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("intersection"),
    plain("inversion"),
    plain("jac_cn"),
    plain("julia"),
    VariationSpec {
        name: "julia3D",
        default_amount: 0.5,
        extra_params: &[("julia3D_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    VariationSpec {
        name: "julia3Dz",
        default_amount: 0.5,
        extra_params: &[("julia3Dz_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    VariationSpec {
        name: "julian",
        default_amount: 0.5,
        extra_params: &[("julian_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    VariationSpec {
        name: "julian2",
        default_amount: 0.5,
        extra_params: &[("julian2_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    VariationSpec {
        name: "juliaq",
        default_amount: 0.5,
        extra_params: &[("juliaq_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    VariationSpec {
        name: "juliascope",
        default_amount: 0.5,
        extra_params: &[("juliascope_power", 2.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("kaleidoscope"),
    plain("lazyTravis"),
    plain("lazyjess"),
    plain("lazysusan"),
    plain("line"),
    plain("linear"),
    plain("linear3D"),
    plain("linearT3D"),
    plain("log"),
    plain("loonie"),
    plain("loonie2"),
    plain("mobiq"),
    plain("mobius"),
    plain("mobius3D_with_inverse"),
    plain("mobiusN"),
    plain("modulus"),
    plain("murl"),
    plain("murl2"),
    plain("nBlur"),
    plain("obj_mesh_primitive_wf"),
    plain("ortho"),
    plain("ovoid3d"),
    VariationSpec {
        name: "parplot2d_wf",
        default_amount: 0.5,
        extra_params: &[("parplot2d_wf_preset_id", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("pdj"),
    plain("plane_wf"),
    plain("plusrecip"),
    plain("poincare3D"),
    plain("polar"),
    plain("polar2"),
    VariationSpec {
        name: "polarplot3d_wf",
        default_amount: 0.5,
        extra_params: &[("polarplot3d_wf_preset_id", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("popcorn"),
    plain("post_circlecrop"),
    plain("post_curl"),
    plain("post_curl3D"),
    plain("post_heat"),
    plain("post_log_tile2"),
    plain("post_mirror_wf"),
    plain("post_point_crop"),
    plain("post_point_symmetry_wf"),
    plain("post_rblur"),
    plain("post_rotate_x"),
    plain("post_rotate_y"),
    plain("post_smartcrop"),
    plain("post_spherical"),
    plain("post_trig"),
    plain("post_zscale_wf"),
    plain("post_ztranslate_wf"),
    plain("pre_blur"),
    plain("pre_blur3D"),
    plain("pre_boarders2"),
    plain("pre_bwraps2"),
    plain("pre_circlecrop"),
    plain("pre_curl"),
    plain("pre_recip"),
    plain("pre_spherical"),
    plain("pre_wave3D_wf"),
    plain("pre_zscale"),
    plain("pre_ztranslate"),
    plain("prepost_circlize"),
    plain("prepost_mobius"),
    plain("radial_blur"),
    plain("rays"),
    plain("rays1"),
    plain("rays2"),
    plain("rectangles"),
    plain("ripple"),
    plain("rippled"),
    plain("scrambly"),
    plain("scry"),
    plain("scry2"),
    plain("separation"),
    plain("shredlin"),
    plain("sineblur"),
    plain("sphere_nja"),
    plain("spherical"),
    plain("spherical3D"),
    plain("spherical3D_wf"),
    plain("sphericalN"),
    plain("spiral"),
    plain("split"),
    plain("splits"),
    linux_only("sqrt_atanh"),
    plain("square"),
    plain("square3D"),
    plain("squarize"),
    plain("squish"),
    plain("starblur"),
    plain("swirl"),
    plain("synth"),
    plain("tanh"),
    VariationSpec {
        name: "target",
        default_amount: 0.5,
        extra_params: &[
            ("target_even", 0.5),
            ("target_odd", 0.5),
            ("target_size", 0.5),
        ],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("taurus"),
    plain("truchet_ae"),
    plain("twoface"),
    plain("unpolar"),
    plain("voron"),
    VariationSpec {
        name: "w",
        default_amount: 0.5,
        extra_params: &[("w_angle", 0.0), ("w_hypergon", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("waffle"),
    plain("waveblur_wf"),
    plain("waves"),
    plain("waves2"),
    plain("waves22"),
    plain("waves2_3D"),
    plain("waves2_radial"),
    plain("waves2b"),
    plain("waves3"),
    plain("waves3_wf"),
    plain("wedge"),
    plain("whorl"),
    plain("xerf"),
    plain("xtrb"),
    VariationSpec {
        name: "yplot3d_wf",
        default_amount: 0.5,
        extra_params: &[("yplot3d_wf_preset_id", 1.0)],
        windows_supported: true,
        ordinary_supported: true,
        solid_supported: true,
    },
    plain("zcone"),
    plain("zscale"),
    plain("ztranslate"),
];

/// Filters available `SUPPORTED_VARIATIONS` for the current platform and render mode
/// case-insensitively by substring match on `query` (prefix matches ranked first).
pub(crate) fn filter_variations(query: &str, is_solid: bool) -> Vec<VariationSpec> {
    let q = query.trim().to_ascii_lowercase();
    let mut prefix = Vec::new();
    let mut inner = Vec::new();
    for &spec in SUPPORTED_VARIATIONS {
        if !spec.is_available(is_solid) {
            continue;
        }
        if q.is_empty() {
            prefix.push(spec);
            continue;
        }
        let lower = spec.name.to_ascii_lowercase();
        if lower.starts_with(&q) {
            prefix.push(spec);
        } else if lower.contains(&q) {
            inner.push(spec);
        }
    }
    prefix.extend(inner);
    prefix
}
