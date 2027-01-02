// SPDX-License-Identifier: GPL-3.0-or-later
use super::canonical::canonical_attr_tokens;
use super::{
    affine_plane, allowed_xform_attrs, child_elements, finite, number, required, strip_index,
    AttrLookup, ColorType, Element, AFFINE3D_PARAMS, ATTRACTOR_FIXED, ATTRACTOR_NUMERIC,
};

pub(super) struct XformHeader {
    pub(super) color_mods: [[f64; 2]; 4],
    pub(super) chaos: Option<Vec<f64>>,
    pub(super) weight: f64,
    pub(super) color: f64,
    pub(super) symmetry: f64,
    pub(super) color_type: ColorType,
    pub(super) affine: [f64; 6],
    pub(super) affine_yz_zx: [[f64; 6]; 2],
    pub(super) post: [[f64; 6]; 3],
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_xform_variation_attrs(
    c: Element<'_, '_>,
    is_final: bool,
    in_subflame: bool,
    allow_solid_focus: bool,
    shadow_free_solid: bool,
    xform_count: usize,
    is_canonical_solid: &dyn Fn() -> bool,
    is_canonical_tag: &dyn Fn() -> bool,
) -> Result<XformHeader, String> {
    allowed_xform_attrs(
        c,
        &[
            "name",
            "weight",
            "color",
            "symmetry",
            "color_type",
            "material",
            "material_speed",
            "mirror_pre_post_translations",
            "opacity",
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
            "coefs",
            "yzCoefs",
            "zxCoefs",
            "post",
            "yzPost",
            "zxPost",
            "chaos",
            "linear3D",
            "affine3D",
            "spherical3D",
            "spherical",
            "cylinder",
            "nBlur",
            "nBlur_numEdges",
            "nBlur_numStripes",
            "nBlur_ratioStripes",
            "nBlur_ratioHole",
            "nBlur_circumCircle",
            "nBlur_adjustToLinear",
            "nBlur_equalBlur",
            "nBlur_exactCalc",
            "nBlur_highlightEdges",
            "nb_numEdges",
            "nb_numStripes",
            "nb_ratioStripes",
            "nb_ratioHole",
            "nb_circumCircle",
            "nb_adjustToLinear",
            "nb_equalBlur",
            "nb_exactCalc",
            "nb_highlightEdges",
            "radial_blur",
            "radial_blur_angle",
            "curl",
            "curl_c1",
            "curl_c2",
            "gaussian_blur",
            "splits",
            "splits_x",
            "splits_y",
            "splits_lshear",
            "splits_rshear",
            "splits_ushear",
            "splits_dshear",
            "waves",
            "bubble",
            "lazysusan",
            "lazysusan_space",
            "lazysusan_twist",
            "lazysusan_spin",
            "lazysusan_x",
            "lazysusan_y",
            "bwraps7",
            "bwraps7_cellsize",
            "bwraps7_space",
            "bwraps7_gain",
            "bwraps7_inner_twist",
            "bwraps7_outer_twist",
            "spiral",
            "pdj",
            "pdj_a",
            "pdj_b",
            "pdj_c",
            "pdj_d",
            "disc",
            "hemisphere",
            "swirl",
            "rectangles",
            "rectangles_x",
            "rectangles_y",
            "curl3D",
            "curl3D_cx",
            "curl3D_cy",
            "curl3D_cz",
            "heart",
            "horseshoe",
            "cross",
            "bipolar",
            "bipolar_shift",
            "eJulia",
            "eJulia_power",
            "acosh",
            "acoth",
            "sqrt_atanh",
            "separation",
            "mobius_dragon_3D",
            "mobius_dragon_3D_re",
            "mobius_dragon_3D_im",
            "mobius_dragon_3D_x_spread",
            "mobius_dragon_3D_y_spread",
            "mobius_dragon_3D_z_spread",
            "mobius_dragon_3D_x_add",
            "mobius_dragon_3D_y_add",
            "mobius_dragon_3D_log_spread",
            "mobius_dragon_3D_line_enable",
            "mobius_dragon_3D_line_weight",
            "mobius_dragon_3D_line_color_shift",
            "mobius_dragon_3D_mag_color",
            "mobius_dragon_3D_mag_color_scale",
            "mobius_dragon_3D_iterations",
            "separation_x",
            "separation_xinside",
            "separation_y",
            "separation_yinside",
            "fan2",
            "fan2_x",
            "fan2_y",
            "diamond",
            "popcorn",
            "blur",
            "blur3D",
            "pre_blur",
            "pre_curl",
            "pre_curl_c1",
            "pre_curl_c2",
            "scry",
            "scry2",
            "scry2_sides",
            "scry2_star",
            "scry2_circle",
            "line",
            "line_delta",
            "line_phi",
            "pre_crop",
            "pre_crop_left",
            "pre_crop_right",
            "pre_crop_top",
            "pre_crop_bottom",
            "pre_crop_scatter_area",
            "pre_crop_zero",
            "xerf",
            "glynnia",
            "waveblur_wf",
            "waveblur_wf_count",
            "waveblur_wf_phase",
            "waveblur_wf_amplitude_z",
            "waveblur_wf_damping_z",
            "waveblur_wf_direct_color",
            "waveblur_wf_color_scale",
            "waveblur_wf_color_offset",
            "dc_carpet",
            "dc_carpet_origin",
            "dc_cylinder2",
            "dc_cylinder2_offset",
            "dc_cylinder2_angle",
            "dc_cylinder2_scale",
            "dc_cylinder2_x",
            "dc_cylinder2_y",
            "dc_cylinder2_blur",
            "waves2_radial",
            "waves2_radial_w2r_scalex",
            "waves2_radial_w2r_scaley",
            "waves2_radial_w2r_freqx",
            "waves2_radial_w2r_freqy",
            "waves2_radial_w2r_null",
            "waves2_radial_w2r_distance",
            "waves22",
            "waves22_scalex",
            "waves22_scaley",
            "waves22_freqx",
            "waves22_freqy",
            "waves22_modex",
            "waves22_modey",
            "waves22_powerx",
            "waves22_powery",
            "waves3",
            "waves3_scalex",
            "waves3_scaley",
            "waves3_freqx",
            "waves3_freqy",
            "waves3_sx_freq",
            "waves3_sy_freq",
            "waves2",
            "square",
            "mobius",
            "flatten",
            "w",
            "w_angle",
            "w_hypergon",
            "w_hypergon_n",
            "w_hypergon_r",
            "w_star",
            "w_star_n",
            "w_star_slope",
            "w_lituus",
            "w_lituus_a",
            "w_super",
            "w_super_m",
            "w_super_n1",
            "w_super_n2",
            "w_super_n3",
            "pre_spherical",
            "hole2",
            "hole2_a",
            "hole2_b",
            "hole2_c",
            "hole2_d",
            "hole2_inside",
            "hole2_shape",
            "plusrecip",
            "plusrecip_ar",
            "plusrecip_ai",
            "prepost_circlize",
            "prepost_circlize_n",
            "prepost_circlize_rotation",
            "prepost_circlize_reverse",
            "modulus",
            "modulus_x",
            "modulus_y",
            "prepost_mobius",
            "prepost_mobius_re_a",
            "prepost_mobius_im_a",
            "prepost_mobius_re_b",
            "prepost_mobius_im_b",
            "prepost_mobius_re_c",
            "prepost_mobius_im_c",
            "prepost_mobius_re_d",
            "prepost_mobius_im_d",
            "inversion",
            "inversion_scale",
            "inversion_rotation",
            "inversion_shape",
            "inversion_imode",
            "inversion_hide_uninverted",
            "inversion_a",
            "inversion_b",
            "inversion_c",
            "inversion_d",
            "inversion_e",
            "inversion_f",
            "inversion_ring_mode",
            "inversion_ring_scale",
            "inversion_pnorm_point",
            "inversion_pnorm_shape",
            "inversion_pnorm_pmod",
            "inversion_pnorm_smod",
            "inversion_draw_shape",
            "inversion_shape_thickness",
            "inversion_passthrough",
            "inversion_guides_enabled",
            "inversion_color_measure",
            "inversion_color_gradient",
            "inversion_color_low_threshold",
            "inversion_color_high_threshold",
            "post_smartcrop",
            "post_smartcrop_power",
            "post_smartcrop_radius",
            "post_smartcrop_roundstr",
            "post_smartcrop_roundwidth",
            "post_smartcrop_distortion",
            "post_smartcrop_edge",
            "post_smartcrop_scatter",
            "post_smartcrop_offset",
            "post_smartcrop_cropmode",
            "post_smartcrop_static",
            "post_scrop_power",
            "post_scrop_radius",
            "post_scrop_roundstr",
            "post_scrop_roundwidth",
            "post_scrop_distortion",
            "post_scrop_edge",
            "post_scrop_scatter",
            "post_scrop_offset",
            "post_scrop_cropmode",
            "post_scrop_static",
            "post_point_crop",
            "post_point_crop_x_offset",
            "post_point_crop_y_offset",
            "post_point_crop_z_offset",
            "post_point_crop_point_hide_enable",
            "post_point_crop_point_crop_enable",
            "post_point_crop_x_width",
            "post_point_crop_y_width",
            "post_point_crop_z_width",
            "post_circlecrop",
            "post_circlecrop_radius",
            "post_circlecrop_x",
            "post_circlecrop_y",
            "post_circlecrop_scatter_area",
            "post_circlecrop_zero",
            "post_mirror_wf",
            "post_mirror_wf_xaxis",
            "post_mirror_wf_yaxis",
            "post_mirror_wf_zaxis",
            "post_mirror_wf_xshift",
            "post_mirror_wf_yshift",
            "post_mirror_wf_zshift",
            "post_mirror_wf_xscale",
            "post_mirror_wf_yscale",
            "post_mirror_wf_xcolorshift",
            "post_mirror_wf_ycolorshift",
            "post_mirror_wf_zcolorshift",
            "post_spherical",
            "waves2_scalex",
            "waves2_scaley",
            "waves2_freqx",
            "waves2_freqy",
            "mobius_re_a",
            "mobius_im_a",
            "mobius_re_b",
            "mobius_im_b",
            "mobius_re_c",
            "mobius_im_c",
            "mobius_re_d",
            "mobius_im_d",
            "post_crop",
            "post_crop_left",
            "post_crop_right",
            "post_crop_top",
            "post_crop_bottom",
            "post_crop_scatter_area",
            "post_crop_zero",
            "julia3D",
            "julia3D_power",
            "julian",
            "julian_power",
            "julian_dist",
            "foci",
            "csin",
            "csin_stretch",
            "eclipse",
            "eclipse_shift",
            "elliptic",
            "elliptic_mode",
        ],
        |key, value, c| {
            if AFFINE3D_PARAMS.iter().any(|&(name, _)| key == name) {
                if c.attribute("affine3D").is_none() {
                    return Err("affine3D parameters require an affine3D variation".into());
                }
                return Ok(true);
            }
            if matches!(key, "pre_zscale" | "pre_zscale_fx_priority") {
                if !shadow_free_solid || is_final {
                    return Err("pre_zscale requires a supported solid xform".into());
                }
                return Ok(true);
            }
            if matches!(key, "inflateZ_1" | "inflateZ_1_fx_priority") {
                if !shadow_free_solid || is_final {
                    return Err("inflateZ_1 requires a supported solid xform".into());
                }
                if c.attribute("inflateZ_1_fx_priority") != Some("1") {
                    return Err("inflateZ_1 requires explicit post priority 1".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_point_symmetry_wf"
                    | "post_point_symmetry_wf_fx_priority"
                    | "post_point_symmetry_wf_centre_x"
                    | "post_point_symmetry_wf_centre_y"
                    | "post_point_symmetry_wf_order"
                    | "post_point_symmetry_wf_colorshift"
            ) {
                if c.attribute("post_point_symmetry_wf").is_none() {
                    return Err(
                            "post_point_symmetry_wf parameters require a post_point_symmetry_wf variation"
                                .into(),
                        );
                }
                if !shadow_free_solid {
                    return Err("post_point_symmetry_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err(
                        "post_point_symmetry_wf requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(key, "extrude" | "extrude_fx_priority" | "extrude_root_face") {
                if c.attribute("extrude").is_none() {
                    return Err("extrude parameters require an extrude variation".into());
                }
                if !shadow_free_solid {
                    return Err("extrude requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("extrude requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "flower_db"
                    | "flower_db_fx_priority"
                    | "flower_db_petals"
                    | "flower_db_petal_split"
                    | "flower_db_petal_spread"
                    | "flower_db_stem_thickness"
                    | "flower_db_stem_length"
                    | "flower_db_petal_fold_strength"
                    | "flower_db_petal_fold_radius"
            ) {
                if c.attribute("flower_db").is_none() {
                    return Err("flower_db parameters require a flower_db variation".into());
                }
                if !shadow_free_solid {
                    return Err("flower_db requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("flower_db requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "glynnSim2"
                    | "glynnSim2_fx_priority"
                    | "glynnSim2_radius"
                    | "glynnSim2_thickness"
                    | "glynnSim2_contrast"
                    | "glynnSim2_pow"
                    | "glynnSim2_phi1"
                    | "glynnSim2_phi2"
            ) {
                if c.attribute("glynnSim2").is_none() {
                    return Err("glynnSim2 parameters require a glynnSim2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("glynnSim2 requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("glynnSim2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "lazyjess"
                    | "lazyjess_fx_priority"
                    | "lazyjess_n"
                    | "lazyjess_spin"
                    | "lazyjess_space"
                    | "lazyjess_corner"
            ) {
                if c.attribute("lazyjess").is_none() {
                    return Err("lazyjess parameters require a lazyjess variation".into());
                }
                if !shadow_free_solid {
                    return Err("lazyjess requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("lazyjess requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "fract_julia_wf"
                    | "fract_julia_wf_fx_priority"
                    | "fract_julia_wf_power"
                    | "fract_julia_wf_xseed"
                    | "fract_julia_wf_yseed"
                    | "fract_julia_wf_max_iter"
                    | "fract_julia_wf_xmin"
                    | "fract_julia_wf_xmax"
                    | "fract_julia_wf_ymin"
                    | "fract_julia_wf_ymax"
                    | "fract_julia_wf_buddhabrot_mode"
                    | "fract_julia_wf_buddhabrot_min_iter"
                    | "fract_julia_wf_direct_color"
                    | "fract_julia_wf_scalez"
                    | "fract_julia_wf_clip_iter_min"
                    | "fract_julia_wf_clip_iter_max"
                    | "fract_julia_wf_max_clip_iter"
                    | "fract_julia_wf_scale"
                    | "fract_julia_wf_offsetx"
                    | "fract_julia_wf_offsety"
                    | "fract_julia_wf_offsetz"
                    | "fract_julia_wf_z_fill"
                    | "fract_julia_wf_z_logscale"
                    | "fract_julia_wf_color_only"
            ) {
                if c.attribute("fract_julia_wf").is_none() {
                    return Err(
                        "fract_julia_wf parameters require a fract_julia_wf variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("fract_julia_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("fract_julia_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "fract_dragon_wf"
                    | "fract_dragon_wf_fx_priority"
                    | "fract_dragon_wf_xseed"
                    | "fract_dragon_wf_yseed"
                    | "fract_dragon_wf_max_iter"
                    | "fract_dragon_wf_xmin"
                    | "fract_dragon_wf_xmax"
                    | "fract_dragon_wf_ymin"
                    | "fract_dragon_wf_ymax"
                    | "fract_dragon_wf_buddhabrot_mode"
                    | "fract_dragon_wf_buddhabrot_min_iter"
                    | "fract_dragon_wf_direct_color"
                    | "fract_dragon_wf_scalez"
                    | "fract_dragon_wf_clip_iter_min"
                    | "fract_dragon_wf_clip_iter_max"
                    | "fract_dragon_wf_max_clip_iter"
                    | "fract_dragon_wf_scale"
                    | "fract_dragon_wf_offsetx"
                    | "fract_dragon_wf_offsety"
                    | "fract_dragon_wf_offsetz"
                    | "fract_dragon_wf_z_fill"
                    | "fract_dragon_wf_z_logscale"
                    | "fract_dragon_wf_color_only"
            ) {
                if c.attribute("fract_dragon_wf").is_none() {
                    return Err(
                        "fract_dragon_wf parameters require a fract_dragon_wf variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("fract_dragon_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err(
                        "fract_dragon_wf requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(
                key,
                "fract_pearls_wf"
                    | "fract_pearls_wf_fx_priority"
                    | "fract_pearls_wf_xseed"
                    | "fract_pearls_wf_yseed"
                    | "fract_pearls_wf_max_iter"
                    | "fract_pearls_wf_xmin"
                    | "fract_pearls_wf_xmax"
                    | "fract_pearls_wf_ymin"
                    | "fract_pearls_wf_ymax"
                    | "fract_pearls_wf_buddhabrot_mode"
                    | "fract_pearls_wf_buddhabrot_min_iter"
                    | "fract_pearls_wf_direct_color"
                    | "fract_pearls_wf_scalez"
                    | "fract_pearls_wf_clip_iter_min"
                    | "fract_pearls_wf_clip_iter_max"
                    | "fract_pearls_wf_max_clip_iter"
                    | "fract_pearls_wf_scale"
                    | "fract_pearls_wf_offsetx"
                    | "fract_pearls_wf_offsety"
                    | "fract_pearls_wf_offsetz"
                    | "fract_pearls_wf_z_fill"
                    | "fract_pearls_wf_z_logscale"
                    | "fract_pearls_wf_color_only"
            ) {
                if c.attribute("fract_pearls_wf").is_none() {
                    return Err(
                        "fract_pearls_wf parameters require a fract_pearls_wf variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("fract_pearls_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err(
                        "fract_pearls_wf requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(
                key,
                "hypertile3D2" | "hypertile3D2_fx_priority" | "hypertile3D2_p" | "hypertile3D2_q"
            ) {
                if c.attribute("hypertile3D2").is_none() {
                    return Err("hypertile3D2 parameters require a hypertile3D2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("hypertile3D2 requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("hypertile3D2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "poincare3D"
                    | "poincare3D_fx_priority"
                    | "poincare3D_r"
                    | "poincare3D_a"
                    | "poincare3D_b"
            ) {
                if c.attribute("poincare3D").is_none() {
                    return Err("poincare3D parameters require a poincare3D variation".into());
                }
                if !shadow_free_solid {
                    return Err("poincare3D requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("poincare3D requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "ovoid3d" | "ovoid3d_fx_priority" | "ovoid3d_x" | "ovoid3d_y" | "ovoid3d_z"
            ) {
                if c.attribute("ovoid3d").is_none() {
                    return Err("ovoid3d parameters require an ovoid3d variation".into());
                }
                if !shadow_free_solid {
                    return Err("ovoid3d requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("ovoid3d requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "taurus"
                    | "taurus_fx_priority"
                    | "taurus_r"
                    | "taurus_n"
                    | "taurus_inv"
                    | "taurus_sor"
            ) {
                if c.attribute("taurus").is_none() {
                    return Err("taurus parameters require a taurus variation".into());
                }
                if !shadow_free_solid {
                    return Err("taurus requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("taurus requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "bubbleT3D"
                    | "bubbleT3D_fx_priority"
                    | "bubbleT3D_number_of_stripes"
                    | "bubbleT3D_ratio_of_stripes"
                    | "bubbleT3D_angle_of_hole"
                    | "bubbleT3D_exponent_z"
                    | "bubbleT3D_symmetry_z"
                    | "bubbleT3D_modus_blur"
            ) {
                if c.attribute("bubbleT3D").is_none() {
                    return Err("bubbleT3D parameters require a bubbleT3D variation".into());
                }
                if !shadow_free_solid {
                    return Err("bubbleT3D requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("bubbleT3D requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "brownian_js"
                    | "brownian_js_fx_priority"
                    | "brownian_js_level"
                    | "brownian_js_variation"
                    | "brownian_js_seed"
                    | "brownian_js_line_thickness"
                    | "brownian_js_show_lines"
                    | "brownian_js_show_points"
                    | "brownian_js_point_thickness"
            ) {
                if c.attribute("brownian_js").is_none() {
                    return Err("brownian_js parameters require a brownian_js variation".into());
                }
                if !shadow_free_solid {
                    return Err("brownian_js requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("brownian_js requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "obj_mesh_wf"
                    | "obj_mesh_wf_fx_priority"
                    | "obj_mesh_wf_scale_x"
                    | "obj_mesh_wf_scale_y"
                    | "obj_mesh_wf_scale_z"
                    | "obj_mesh_wf_offset_x"
                    | "obj_mesh_wf_offset_y"
                    | "obj_mesh_wf_offset_z"
                    | "obj_mesh_wf_subdiv_level"
                    | "obj_mesh_wf_subdiv_smooth_passes"
                    | "obj_mesh_wf_subdiv_smooth_lambda"
                    | "obj_mesh_wf_subdiv_smooth_mu"
                    | "obj_mesh_wf_blend_colormap"
                    | "obj_mesh_wf_displ_amount"
                    | "obj_mesh_wf_blend_displ_map"
                    | "obj_mesh_wf_receive_only_shadows"
                    | "obj_mesh_wf_obj_filename"
                    | "obj_mesh_wf_colormap_filename"
                    | "obj_mesh_wf_displ_map_filename"
            ) {
                if c.attribute("obj_mesh_wf").is_none() {
                    return Err("obj_mesh_wf parameters require an obj_mesh_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("obj_mesh_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("obj_mesh_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "obj_mesh_primitive_wf"
                    | "obj_mesh_primitive_wf_fx_priority"
                    | "obj_mesh_primitive_wf_primitive"
                    | "obj_mesh_primitive_wf_scale_x"
                    | "obj_mesh_primitive_wf_scale_y"
                    | "obj_mesh_primitive_wf_scale_z"
                    | "obj_mesh_primitive_wf_offset_x"
                    | "obj_mesh_primitive_wf_offset_y"
                    | "obj_mesh_primitive_wf_offset_z"
                    | "obj_mesh_primitive_wf_subdiv_level"
                    | "obj_mesh_primitive_wf_subdiv_smooth_passes"
                    | "obj_mesh_primitive_wf_subdiv_smooth_lambda"
                    | "obj_mesh_primitive_wf_subdiv_smooth_mu"
                    | "obj_mesh_primitive_wf_blend_colormap"
                    | "obj_mesh_primitive_wf_displ_amount"
                    | "obj_mesh_primitive_wf_blend_displ_map"
                    | "obj_mesh_primitive_wf_receive_only_shadows"
                    | "obj_mesh_primitive_wf_colormap_filename"
                    | "obj_mesh_primitive_wf_displ_map_filename"
                    | "obj_mesh_primitive_wf_primitive_reference"
            ) {
                if c.attribute("obj_mesh_primitive_wf").is_none() {
                    return Err(
                            "obj_mesh_primitive_wf parameters require an obj_mesh_primitive_wf variation"
                                .into(),
                        );
                }
                if !shadow_free_solid {
                    return Err("obj_mesh_primitive_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err(
                        "obj_mesh_primitive_wf requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(
                key,
                "parplot2d_wf"
                    | "parplot2d_wf_fx_priority"
                    | "parplot2d_wf_preset_id"
                    | "parplot2d_wf_use_preset"
                    | "parplot2d_wf_umin"
                    | "parplot2d_wf_umax"
                    | "parplot2d_wf_vmin"
                    | "parplot2d_wf_vmax"
                    | "parplot2d_wf_direct_color"
                    | "parplot2d_wf_color_mode"
                    | "parplot2d_wf_blend_colormap"
                    | "parplot2d_wf_displ_amount"
                    | "parplot2d_wf_blend_displ_map"
                    | "parplot2d_wf_solid"
                    | "parplot2d_wf_param_a"
                    | "parplot2d_wf_param_b"
                    | "parplot2d_wf_param_c"
                    | "parplot2d_wf_param_d"
                    | "parplot2d_wf_param_e"
                    | "parplot2d_wf_param_f"
                    | "parplot2d_wf_xformula"
                    | "parplot2d_wf_yformula"
                    | "parplot2d_wf_zformula"
                    | "parplot2d_wf_colormap_filename"
                    | "parplot2d_wf_displ_map_filename"
                    | "parplot2d_wf_preset_id_reference"
            ) {
                if c.attribute("parplot2d_wf").is_none() {
                    return Err("parplot2d_wf parameters require a parplot2d_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("parplot2d_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("parplot2d_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "polarplot3d_wf"
                    | "polarplot3d_wf_fx_priority"
                    | "polarplot3d_wf_preset_id"
                    | "polarplot3d_wf_tmin"
                    | "polarplot3d_wf_tmax"
                    | "polarplot3d_wf_umin"
                    | "polarplot3d_wf_umax"
                    | "polarplot3d_wf_rmin"
                    | "polarplot3d_wf_rmax"
                    | "polarplot3d_wf_cylindrical"
                    | "polarplot3d_wf_direct_color"
                    | "polarplot3d_wf_color_mode"
                    | "polarplot3d_wf_blend_colormap"
                    | "polarplot3d_wf_displ_amount"
                    | "polarplot3d_wf_blend_displ_map"
                    | "polarplot3d_wf_param_a"
                    | "polarplot3d_wf_param_b"
                    | "polarplot3d_wf_param_c"
                    | "polarplot3d_wf_param_d"
                    | "polarplot3d_wf_param_e"
                    | "polarplot3d_wf_param_f"
                    | "polarplot3d_wf_formula"
                    | "polarplot3d_wf_colormap_filename"
                    | "polarplot3d_wf_displ_map_filename"
            ) {
                if c.attribute("polarplot3d_wf").is_none() {
                    return Err(
                        "polarplot3d_wf parameters require a polarplot3d_wf variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("polarplot3d_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("polarplot3d_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "yplot3d_wf"
                    | "yplot3d_wf_fx_priority"
                    | "yplot3d_wf_preset_id"
                    | "yplot3d_wf_xmin"
                    | "yplot3d_wf_xmax"
                    | "yplot3d_wf_ymin"
                    | "yplot3d_wf_ymax"
                    | "yplot3d_wf_zmin"
                    | "yplot3d_wf_zmax"
                    | "yplot3d_wf_direct_color"
                    | "yplot3d_wf_color_mode"
                    | "yplot3d_wf_blend_colormap"
                    | "yplot3d_wf_displ_amount"
                    | "yplot3d_wf_blend_displ_map"
                    | "yplot3d_wf_param_a"
                    | "yplot3d_wf_param_b"
                    | "yplot3d_wf_param_c"
                    | "yplot3d_wf_param_d"
                    | "yplot3d_wf_param_e"
                    | "yplot3d_wf_param_f"
                    | "yplot3d_wf_formula"
                    | "yplot3d_wf_colormap_filename"
                    | "yplot3d_wf_displ_map_filename"
                    | "yplot3d_wf_preset_id_reference"
            ) {
                if c.attribute("yplot3d_wf").is_none() {
                    return Err("yplot3d_wf parameters require a yplot3d_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("yplot3d_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("yplot3d_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "waves2b"
                    | "waves2b_fx_priority"
                    | "waves2b_freqx"
                    | "waves2b_freqy"
                    | "waves2b_pwx"
                    | "waves2b_pwy"
                    | "waves2b_scalex"
                    | "waves2b_scaleinfx"
                    | "waves2b_scaley"
                    | "waves2b_scaleinfy"
                    | "waves2b_unity"
                    | "waves2b_jacok"
                    | "waves2b_description"
            ) {
                if c.attribute("waves2b").is_none() {
                    return Err("waves2b parameters require a waves2b variation".into());
                }
                if !shadow_free_solid {
                    return Err("waves2b requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("waves2b requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            for (var_name, allowed_keys) in [
                ("ztranslate", &["ztranslate", "ztranslate_fx_priority"][..]),
                ("pre_blur3D", &["pre_blur3D", "pre_blur3D_fx_priority"][..]),
                (
                    "waves2_3D",
                    &[
                        "waves2_3D",
                        "waves2_3D_fx_priority",
                        "waves2_3D_freq",
                        "waves2_3D_scale",
                    ][..],
                ),
                (
                    "spherical3D_wf",
                    &[
                        "spherical3D_wf",
                        "spherical3D_wf_fx_priority",
                        "spherical3D_wf_invert",
                        "spherical3D_wf_exponent",
                    ][..],
                ),
                (
                    "waves3_wf",
                    &[
                        "waves3_wf",
                        "waves3_wf_fx_priority",
                        "waves3_wf_scalex",
                        "waves3_wf_scaley",
                        "waves3_wf_freqx",
                        "waves3_wf_freqy",
                        "waves3_wf_use_cos_x",
                        "waves3_wf_use_cos_y",
                        "waves3_wf_dampx",
                        "waves3_wf_dampy",
                    ][..],
                ),
                (
                    "post_curl3D",
                    &[
                        "post_curl3D",
                        "post_curl3D_fx_priority",
                        "post_curl3D_cx",
                        "post_curl3D_cy",
                        "post_curl3D_cz",
                    ][..],
                ),
            ] {
                if allowed_keys.contains(&key) {
                    if c.attribute(var_name).is_none() {
                        return Err(format!(
                            "{var_name} parameters require a {var_name} variation"
                        ));
                    }
                    if !shadow_free_solid {
                        return Err(format!("{var_name} requires a supported solid xform"));
                    }
                    if !is_canonical_solid() {
                        return Err(format!(
                            "{var_name} requires canonical double-quoted attributes"
                        ));
                    }
                    return Ok(true);
                }
            }
            if matches!(
                key,
                "subflame_wf"
                    | "subflame_wf_fx_priority"
                    | "subflame_wf_scale"
                    | "subflame_wf_angle"
                    | "subflame_wf_offset_x"
                    | "subflame_wf_offset_y"
                    | "subflame_wf_offset_z"
                    | "subflame_wf_colorscale_z"
                    | "subflame_wf_color_mode"
                    | "subflame_wf_use_colors"
                    | "subflame_wf_flame_is_sequence"
                    | "subflame_wf_flame_sequence_start"
                    | "subflame_wf_flame_sequence_end"
                    | "subflame_wf_flame_sequence_repeat"
                    | "subflame_wf_flame_sequence_digits"
                    | "subflame_wf_flame"
                    | "subflame_wf_flame_filename"
            ) {
                if c.attribute("subflame_wf").is_none() {
                    return Err("subflame_wf parameters require a subflame_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("subflame_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("subflame_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "linear" | "linear_fx_priority") {
                if c.attribute("linear").is_none() {
                    return Err("linear parameters require a linear variation".into());
                }
                if !shadow_free_solid {
                    return Err("linear requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("linear requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "crackle"
                    | "crackle_fx_priority"
                    | "crackle_cellsize"
                    | "crackle_power"
                    | "crackle_distort"
                    | "crackle_scale"
                    | "crackle_z"
            ) {
                if c.attribute("crackle").is_none() {
                    return Err("crackle parameters require a crackle variation".into());
                }
                if !shadow_free_solid {
                    return Err("crackle requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("crackle requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "bwrands"
                    | "bwrands_fx_priority"
                    | "bwrands_cellsize"
                    | "bwrands_space"
                    | "bwrands_gain"
                    | "bwrands_inner_twist"
                    | "bwrands_outer_twist"
                    | "bwrands_seed"
                    | "bwrands_rrot"
                    | "bwrands_rmin"
                    | "bwrands_loonie_chance"
                    | "bwrands_petals_chance"
                    | "bwrands_minpetals"
                    | "bwrands_maxpetals"
            ) {
                if c.attribute("bwrands").is_none() {
                    return Err("bwrands parameters require a bwrands variation".into());
                }
                if !shadow_free_solid {
                    return Err("bwrands requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("bwrands requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "juliascope" | "juliascope_fx_priority" | "juliascope_power" | "juliascope_dist"
            ) {
                if c.attribute("juliascope").is_none() {
                    return Err("juliascope parameters require a juliascope variation".into());
                }
                if !shadow_free_solid {
                    return Err("juliascope requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("juliascope requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "voron"
                    | "voron_fx_priority"
                    | "voron_k"
                    | "voron_step"
                    | "voron_num"
                    | "voron_xseed"
                    | "voron_yseed"
            ) {
                if c.attribute("voron").is_none() {
                    return Err("voron parameters require a voron variation".into());
                }
                if !shadow_free_solid {
                    return Err("voron requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("voron requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "dc_cube"
                    | "dc_cube_fx_priority"
                    | "dc_cube_c1"
                    | "dc_cube_c2"
                    | "dc_cube_c3"
                    | "dc_cube_c4"
                    | "dc_cube_c5"
                    | "dc_cube_c6"
                    | "dc_cube_x"
                    | "dc_cube_y"
                    | "dc_cube_z"
            ) {
                if c.attribute("dc_cube").is_none() {
                    return Err("dc_cube parameters require a dc_cube variation".into());
                }
                if !shadow_free_solid {
                    return Err("dc_cube requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("dc_cube requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "split" | "split_fx_priority" | "split_xsize" | "split_ysize"
            ) {
                if c.attribute("split").is_none() {
                    return Err("split parameters require a split variation".into());
                }
                if !shadow_free_solid {
                    return Err("split requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("split requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "hypertile3D1" | "hypertile3D1_fx_priority" | "hypertile3D1_p" | "hypertile3D1_q"
            ) {
                if c.attribute("hypertile3D1").is_none() {
                    return Err("hypertile3D1 parameters require a hypertile3D1 variation".into());
                }
                if !shadow_free_solid {
                    return Err("hypertile3D1 requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("hypertile3D1 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "bubble2" | "bubble2_fx_priority" | "bubble2_x" | "bubble2_y" | "bubble2_z"
            ) {
                if c.attribute("bubble2").is_none() {
                    return Err("bubble2 parameters require a bubble2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("bubble2 requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("bubble2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "pre_wave3D_wf"
                    | "pre_wave3D_wf_fx_priority"
                    | "pre_wave3D_wf_axis"
                    | "pre_wave3D_wf_wavelen"
                    | "pre_wave3D_wf_phase"
                    | "pre_wave3D_wf_damping"
                    | "pre_wave3D_wf_centre_x"
                    | "pre_wave3D_wf_centre_y"
                    | "pre_wave3D_wf_centre_z"
            ) {
                if c.attribute("pre_wave3D_wf").is_none() {
                    return Err("pre_wave3D_wf parameters require a pre_wave3D_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("pre_wave3D_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("pre_wave3D_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "curl_sp"
                    | "curl_sp_fx_priority"
                    | "curl_sp_pow"
                    | "curl_sp_c1"
                    | "curl_sp_c2"
                    | "curl_sp_sx"
                    | "curl_sp_sy"
                    | "curl_sp_dc"
            ) {
                if c.attribute("curl_sp").is_none() {
                    return Err("curl_sp parameters require a curl_sp variation".into());
                }
                if !shadow_free_solid {
                    return Err("curl_sp requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("curl_sp requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_zscale_wf" | "post_zscale_wf_fx_priority" | "post_zscale_wf_ztranslate"
            ) {
                if c.attribute("post_zscale_wf").is_none() {
                    return Err(
                        "post_zscale_wf parameters require a post_zscale_wf variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("post_zscale_wf requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("post_zscale_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "dc_carpet3D"
                    | "dc_carpet3D_fx_priority"
                    | "dc_carpet3D_origin"
                    | "dc_carpet3D_color_a"
                    | "dc_carpet3D_color_b"
                    | "dc_carpet3D_color_c"
                    | "dc_carpet3D_color_d"
                    | "dc_carpet3D_color_e"
                    | "dc_carpet3D_color_f"
                    | "dc_carpet3D_stretch_x"
                    | "dc_carpet3D_stretch_y"
                    | "dc_carpet3D_scale_x"
                    | "dc_carpet3D_scale_y"
                    | "dc_carpet3D_scale_z"
                    | "dc_carpet3D_offset_z"
                    | "dc_carpet3D_reset_z"
                    | "dc_carpet3D_sides"
            ) {
                if c.attribute("dc_carpet3D").is_none() {
                    return Err("dc_carpet3D parameters require a dc_carpet3D variation".into());
                }
                if !shadow_free_solid {
                    return Err("dc_carpet3D requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("dc_carpet3D requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "mobiq"
                    | "mobiq_fx_priority"
                    | "mobiq_qat"
                    | "mobiq_qax"
                    | "mobiq_qay"
                    | "mobiq_qaz"
                    | "mobiq_qbt"
                    | "mobiq_qbx"
                    | "mobiq_qby"
                    | "mobiq_qbz"
                    | "mobiq_qct"
                    | "mobiq_qcx"
                    | "mobiq_qcy"
                    | "mobiq_qcz"
                    | "mobiq_qdt"
                    | "mobiq_qdx"
                    | "mobiq_qdy"
                    | "mobiq_qdz"
            ) {
                if c.attribute("mobiq").is_none() {
                    return Err("mobiq parameters require a mobiq variation".into());
                }
                if !shadow_free_solid {
                    return Err("mobiq requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("mobiq requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "mobius3D_with_inverse"
                    | "mobius3D_with_inverse_fx_priority"
                    | "mobius3D_with_inverse_a_re"
                    | "mobius3D_with_inverse_a_im"
                    | "mobius3D_with_inverse_aj"
                    | "mobius3D_with_inverse_ak"
                    | "mobius3D_with_inverse_b_re"
                    | "mobius3D_with_inverse_b_im"
                    | "mobius3D_with_inverse_bj"
                    | "mobius3D_with_inverse_bk"
                    | "mobius3D_with_inverse_c_re"
                    | "mobius3D_with_inverse_c_im"
                    | "mobius3D_with_inverse_cj"
                    | "mobius3D_with_inverse_ck"
                    | "mobius3D_with_inverse_d_re"
                    | "mobius3D_with_inverse_d_im"
                    | "mobius3D_with_inverse_dj"
                    | "mobius3D_with_inverse_dk"
                    | "mobius3D_with_inverse_normalize"
            ) {
                if c.attribute("mobius3D_with_inverse").is_none() {
                    return Err(
                            "mobius3D_with_inverse parameters require a mobius3D_with_inverse variation"
                                .into(),
                        );
                }
                if !shadow_free_solid {
                    return Err("mobius3D_with_inverse requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err(
                        "mobius3D_with_inverse requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(
                key,
                "mobiusN"
                    | "mobiusN_fx_priority"
                    | "mobiusN_re_a"
                    | "mobiusN_re_b"
                    | "mobiusN_re_c"
                    | "mobiusN_re_d"
                    | "mobiusN_im_a"
                    | "mobiusN_im_b"
                    | "mobiusN_im_c"
                    | "mobiusN_im_d"
                    | "mobiusN_power"
                    | "mobiusN_dist"
            ) {
                if c.attribute("mobiusN").is_none() {
                    return Err("mobiusN parameters require a mobiusN variation".into());
                }
                if !shadow_free_solid {
                    return Err("mobiusN requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("mobiusN requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "square3D" | "square3D_fx_priority") {
                if c.attribute("square3D").is_none() {
                    return Err("square3D parameters require a square3D variation".into());
                }
                if !shadow_free_solid {
                    return Err("square3D requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("square3D requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "truchet_ae"
                    | "truchet_ae_fx_priority"
                    | "truchet_ae_seed"
                    | "truchet_ae_step"
                    | "truchet_ae_width"
                    | "truchet_ae_angle"
                    | "truchet_ae_layout"
                    | "truchet_ae_style"
                    | "truchet_ae_K01A"
                    | "truchet_ae_K02A"
                    | "truchet_ae_K01B"
                    | "truchet_ae_K02B"
                    | "truchet_ae_K11A"
                    | "truchet_ae_K12A"
                    | "truchet_ae_K11B"
                    | "truchet_ae_K12B"
                    | "truchet_ae_K21A"
                    | "truchet_ae_K22A"
                    | "truchet_ae_K21B"
                    | "truchet_ae_K22B"
                    | "truchet_ae_K31A"
                    | "truchet_ae_K32A"
                    | "truchet_ae_K31B"
                    | "truchet_ae_K32B"
            ) {
                if c.attribute("truchet_ae").is_none() {
                    return Err("truchet_ae parameters require a truchet_ae variation".into());
                }
                if !shadow_free_solid {
                    return Err("truchet_ae requires a supported solid xform".into());
                }
                if !is_canonical_solid() {
                    return Err("truchet_ae requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "eCollide" | "eCollide_fx_priority" | "eCollide_num" | "eCollide_a"
            ) {
                if c.attribute("eCollide").is_none() {
                    return Err("eCollide parameters require an eCollide variation".into());
                }
                if !shadow_free_solid {
                    return Err("eCollide requires a supported solid xform".into());
                }
                if !canonical_attr_tokens(
                    c.elem,
                    &[
                        "eCollide",
                        "eCollide_fx_priority",
                        "eCollide_num",
                        "eCollide_a",
                    ],
                ) {
                    return Err("eCollide requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "wedge"
                    | "wedge_fx_priority"
                    | "wedge_angle"
                    | "wedge_hole"
                    | "wedge_count"
                    | "wedge_swirl"
            ) {
                if c.attribute("wedge").is_none() {
                    return Err("wedge parameters require a wedge variation".into());
                }
                if !shadow_free_solid {
                    return Err("wedge requires a supported solid xform".into());
                }
                if !canonical_attr_tokens(
                    c.elem,
                    &[
                        "wedge",
                        "wedge_fx_priority",
                        "wedge_angle",
                        "wedge_hole",
                        "wedge_count",
                        "wedge_swirl",
                    ],
                ) {
                    return Err("wedge requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "epispiral"
                    | "epispiral_fx_priority"
                    | "epispiral_n"
                    | "epispiral_thickness"
                    | "epispiral_holes"
            ) {
                if c.attribute("epispiral").is_none() {
                    return Err("epispiral parameters require an epispiral variation".into());
                }
                if !shadow_free_solid {
                    return Err("epispiral requires a supported solid xform".into());
                }
                if !canonical_attr_tokens(
                    c.elem,
                    &[
                        "epispiral",
                        "epispiral_fx_priority",
                        "epispiral_n",
                        "epispiral_thickness",
                        "epispiral_holes",
                    ],
                ) {
                    return Err("epispiral requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "zcone" | "zcone_fx_priority") {
                if c.attribute("zcone").is_none() {
                    return Err("zcone parameters require a zcone variation".into());
                }
                if !shadow_free_solid {
                    return Err("zcone requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("zcone requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "zscale" | "zscale_fx_priority") {
                if c.attribute("zscale").is_none() {
                    return Err("zscale parameters require a zscale variation".into());
                }
                if !shadow_free_solid {
                    return Err("zscale requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("zscale requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "pre_ztranslate" | "pre_ztranslate_fx_priority") {
                if c.attribute("pre_ztranslate").is_none() {
                    return Err(
                        "pre_ztranslate parameters require a pre_ztranslate variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("pre_ztranslate requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("pre_ztranslate requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "bTransform"
                    | "bTransform_fx_priority"
                    | "bTransform_rotate"
                    | "bTransform_power"
                    | "bTransform_move"
                    | "bTransform_split"
            ) {
                if c.attribute("bTransform").is_none() {
                    return Err("bTransform parameters require a bTransform variation".into());
                }
                if !shadow_free_solid {
                    return Err("bTransform requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("bTransform requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "loonie" | "loonie_fx_priority") {
                if c.attribute("loonie").is_none() {
                    return Err("loonie parameters require a loonie variation".into());
                }
                if !shadow_free_solid {
                    return Err("loonie requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("loonie requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "eyefish" | "eyefish_fx_priority") {
                if c.attribute("eyefish").is_none() {
                    return Err("eyefish parameters require an eyefish variation".into());
                }
                if !shadow_free_solid {
                    return Err("eyefish requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("eyefish requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "rays" | "rays_fx_priority") {
                if c.attribute("rays").is_none() {
                    return Err("rays parameters require a rays variation".into());
                }
                if !shadow_free_solid {
                    return Err("rays requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("rays requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "bSwirl" | "bSwirl_fx_priority" | "bSwirl_in" | "bSwirl_out"
            ) {
                if c.attribute("bSwirl").is_none() {
                    return Err("bSwirl parameters require a bSwirl variation".into());
                }
                if !shadow_free_solid {
                    return Err("bSwirl requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("bSwirl requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "sphericalN" | "sphericalN_fx_priority" | "sphericalN_power" | "sphericalN_dist"
            ) {
                if c.attribute("sphericalN").is_none() {
                    return Err("sphericalN parameters require a sphericalN variation".into());
                }
                if !shadow_free_solid {
                    return Err("sphericalN requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("sphericalN requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "SphericalN_Power" | "SphericalN_Dist") {
                if c.inst.is_some()
                    || !c
                        .elem
                        .attributes()
                        .any(|a| strip_index(a.name()).0 == "sphericalN")
                {
                    return Err("sphericalN parameters require a sphericalN variation".into());
                }
                if !shadow_free_solid {
                    return Err("sphericalN requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("sphericalN requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "whorl" | "whorl_fx_priority" | "whorl_inside" | "whorl_outside"
            ) {
                if c.attribute("whorl").is_none() {
                    return Err("whorl parameters require a whorl variation".into());
                }
                if !shadow_free_solid {
                    return Err("whorl requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("whorl requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "shredlin"
                    | "shredlin_fx_priority"
                    | "shredlin_xdistance"
                    | "shredlin_xwidth"
                    | "shredlin_ydistance"
                    | "shredlin_ywidth"
            ) {
                if c.attribute("shredlin").is_none() {
                    return Err("shredlin parameters require a shredlin variation".into());
                }
                if !shadow_free_solid {
                    return Err("shredlin requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("shredlin requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "eMotion" | "eMotion_fx_priority" | "eMotion_move" | "eMotion_rotate"
            ) {
                if c.attribute("eMotion").is_none() {
                    return Err("eMotion parameters require an eMotion variation".into());
                }
                if !shadow_free_solid {
                    return Err("eMotion requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("eMotion requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "butterfly" | "butterfly_fx_priority") {
                if c.attribute("butterfly").is_none() {
                    return Err("butterfly parameters require a butterfly variation".into());
                }
                if !shadow_free_solid {
                    return Err("butterfly requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("butterfly requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "julia3Dz" | "julia3Dz_fx_priority" | "julia3Dz_power") {
                if c.attribute("julia3Dz").is_none() {
                    return Err("julia3Dz parameters require a julia3Dz variation".into());
                }
                if !shadow_free_solid {
                    return Err("julia3Dz requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("julia3Dz requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_rblur"
                    | "post_rblur_fx_priority"
                    | "post_rblur_strength"
                    | "post_rblur_offset"
                    | "post_rblur_center_x"
                    | "post_rblur_center_y"
            ) {
                if c.attribute("post_rblur").is_none() {
                    return Err("post_rblur parameters require a post_rblur variation".into());
                }
                if !shadow_free_solid {
                    return Err("post_rblur requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_rblur requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_curl" | "post_curl_fx_priority" | "post_curl_c1" | "post_curl_c2"
            ) {
                if c.attribute("post_curl").is_none() {
                    return Err("post_curl parameters require a post_curl variation".into());
                }
                if !shadow_free_solid {
                    return Err("post_curl requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_curl requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "pre_circlecrop"
                    | "pre_circlecrop_fx_priority"
                    | "pre_circlecrop_radius"
                    | "pre_circlecrop_x"
                    | "pre_circlecrop_y"
                    | "pre_circlecrop_scatter_area"
                    | "pre_circlecrop_zero"
            ) {
                if c.attribute("pre_circlecrop").is_none() {
                    return Err(
                        "pre_circlecrop parameters require a pre_circlecrop variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("pre_circlecrop requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("pre_circlecrop requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "julian2"
                    | "julian2_fx_priority"
                    | "julian2_power"
                    | "julian2_dist"
                    | "julian2_a"
                    | "julian2_b"
                    | "julian2_c"
                    | "julian2_d"
                    | "julian2_e"
                    | "julian2_f"
            ) {
                if c.attribute("julian2").is_none() {
                    return Err("julian2 parameters require a julian2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("julian2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("julian2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_log_tile2"
                    | "post_log_tile2_fx_priority"
                    | "post_log_tile2_spreadx"
                    | "post_log_tile2_spready"
                    | "post_log_tile2_spreadz"
            ) {
                if c.attribute("post_log_tile2").is_none() {
                    return Err(
                        "post_log_tile2 parameters require a post_log_tile2 variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("post_log_tile2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_log_tile2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "cpow" | "cpow_fx_priority" | "cpow_r" | "cpow_i" | "cpow_power"
            ) {
                if key == "cpow_r"
                    && c.inst.is_none()
                    && c.attribute("cpow").is_none()
                    && c.has_any_variation("cpow3")
                {
                    if !shadow_free_solid {
                        return Err("cpow3 requires a supported solid xform".into());
                    }
                    if !is_canonical_tag() {
                        return Err("cpow3 requires canonical double-quoted attributes".into());
                    }
                    return Ok(true);
                }
                if key == "cpow_r"
                    && c.inst.is_none()
                    && c.attribute("cpow").is_some()
                    && c.has_any_variation("cpow3")
                {
                    return Err("ambiguous cpow_r with both cpow and cpow3".into());
                }
                if c.attribute("cpow").is_none() {
                    return Err("cpow parameters require a cpow variation".into());
                }
                if !shadow_free_solid {
                    return Err("cpow requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("cpow requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "log" | "log_fx_priority") {
                if c.attribute("log").is_none() {
                    return Err("log parameters require a log variation".into());
                }
                if !shadow_free_solid {
                    return Err("log requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("log requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "polar2" | "polar2_fx_priority") {
                if c.attribute("polar2").is_none() {
                    return Err("polar2 parameters require a polar2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("polar2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("polar2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "flux" | "flux_fx_priority" | "flux_spread") {
                if c.attribute("flux").is_none() {
                    return Err("flux parameters require a flux variation".into());
                }
                if !shadow_free_solid {
                    return Err("flux requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("flux requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "post_trig"
                    | "post_trig_fx_priority"
                    | "post_trig_reciprocalpow"
                    | "post_trig_log_dividepow"
                    | "post_trig_sqrtpow"
                    | "post_trig_exppow"
                    | "post_trig_logpow"
                    | "post_trig_asinhpow"
                    | "post_trig_acoshpow"
                    | "post_trig_atanhpow"
                    | "post_trig_asinpow"
                    | "post_trig_acospow"
                    | "post_trig_atanpow"
                    | "post_trig_sinpow"
                    | "post_trig_cospow"
                    | "post_trig_tanpow"
                    | "post_trig_sinhpow"
                    | "post_trig_coshpow"
                    | "post_trig_tanhpow"
            ) {
                if c.attribute("post_trig").is_none() {
                    return Err("post_trig parameters require a post_trig variation".into());
                }
                if !shadow_free_solid {
                    return Err("post_trig requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_trig requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "lazyTravis"
                    | "lazyTravis_fx_priority"
                    | "lazyTravis_spin_in"
                    | "lazyTravis_spin_out"
                    | "lazyTravis_space"
            ) {
                if c.attribute("lazyTravis").is_none() {
                    return Err("lazyTravis parameters require a lazyTravis variation".into());
                }
                if !shadow_free_solid {
                    return Err("lazyTravis requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("lazyTravis requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "polar" | "polar_fx_priority") {
                if c.attribute("polar").is_none() {
                    return Err("polar parameters require a polar variation".into());
                }
                if !shadow_free_solid {
                    return Err("polar requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("polar requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "post_ztranslate_wf" | "post_ztranslate_wf_fx_priority") {
                if c.attribute("post_ztranslate_wf").is_none() {
                    return Err(
                        "post_ztranslate_wf parameters require a post_ztranslate_wf variation"
                            .into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("post_ztranslate_wf requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err(
                        "post_ztranslate_wf requires canonical double-quoted attributes".into(),
                    );
                }
                return Ok(true);
            }
            if matches!(key, "acosech" | "acosech_fx_priority") {
                if c.attribute("acosech").is_none() {
                    return Err("acosech parameters require an acosech variation".into());
                }
                if !shadow_free_solid {
                    return Err("acosech requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("acosech requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "arch" | "arch_fx_priority") {
                if c.attribute("arch").is_none() {
                    return Err("arch parameters require an arch variation".into());
                }
                if !shadow_free_solid {
                    return Err("arch requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("arch requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "pre_recip"
                    | "pre_recip_fx_priority"
                    | "pre_recip_reciprocalpow"
                    | "pre_recip_dividepow"
                    | "pre_recip_sqrtpow"
                    | "pre_recip_asinhpow"
                    | "pre_recip_acoshpow"
                    | "pre_recip_atanhpow"
                    | "pre_recip_asechpow"
                    | "pre_recip_acosechpow"
                    | "pre_recip_acothpow"
                    | "pre_recip_logpow"
                    | "pre_recip_exppow"
                    | "pre_recip_zx_mult"
                    | "pre_recip_zy_mult"
                    | "pre_recip_zx_add"
                    | "pre_recip_zy_add"
            ) {
                if c.attribute("pre_recip").is_none() {
                    return Err("pre_recip parameters require a pre_recip variation".into());
                }
                if !shadow_free_solid {
                    return Err("pre_recip requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("pre_recip requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "pre_bwraps2"
                    | "pre_bwraps2_fx_priority"
                    | "pre_bwraps2_cellsize"
                    | "pre_bwraps2_space"
                    | "pre_bwraps2_gain"
                    | "pre_bwraps2_inner_twist"
                    | "pre_bwraps2_outer_twist"
            ) {
                if c.attribute("pre_bwraps2").is_none() {
                    return Err("pre_bwraps2 parameters require a pre_bwraps2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("pre_bwraps2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("pre_bwraps2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "cross2" | "cross2_fx_priority") {
                if c.attribute("cross2").is_none() {
                    return Err("cross2 parameters require a cross2 variation".into());
                }
                if !shadow_free_solid {
                    return Err("cross2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("cross2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "circlize" | "circlize_fx_priority" | "circlize_hole") {
                if c.attribute("circlize").is_none() {
                    return Err("circlize parameters require a circlize variation".into());
                }
                if !shadow_free_solid {
                    return Err("circlize requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("circlize requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "truchet"
                    | "truchet_fx_priority"
                    | "truchet_extended"
                    | "truchet_exponent"
                    | "truchet_arc_width"
                    | "truchet_rotation"
                    | "truchet_size"
                    | "truchet_seed"
                    | "truchet_direct_color"
            ) {
                if c.attribute("truchet").is_none() {
                    return Err("truchet parameters require a truchet variation".into());
                }
                if !shadow_free_solid {
                    return Err("truchet requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("truchet requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "kaleidoscope"
                    | "kaleidoscope_fx_priority"
                    | "kaleidoscope_pull"
                    | "kaleidoscope_rotate"
                    | "kaleidoscope_line_up"
                    | "kaleidoscope_x"
                    | "kaleidoscope_y"
            ) {
                if c.attribute("kaleidoscope").is_none() {
                    return Err("kaleidoscope parameters require a kaleidoscope variation".into());
                }
                if !shadow_free_solid {
                    return Err("kaleidoscope requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("kaleidoscope requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "cos" | "cos_fx_priority") {
                if c.attribute("cos").is_none() {
                    return Err("cos parameters require a cos variation".into());
                }
                if !shadow_free_solid {
                    return Err("cos requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("cos requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "post_rotate_x" | "post_rotate_x_fx_priority") {
                if c.attribute("post_rotate_x").is_none() {
                    return Err("post_rotate_x parameters require a post_rotate_x variation".into());
                }
                if !shadow_free_solid {
                    return Err("post_rotate_x requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_rotate_x requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "post_rotate_y" | "post_rotate_y_fx_priority") {
                if c.attribute("post_rotate_y").is_none() {
                    return Err("post_rotate_y parameters require a post_rotate_y variation".into());
                }
                if !shadow_free_solid {
                    return Err("post_rotate_y requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("post_rotate_y requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "squish" | "squish_fx_priority" | "squish_power") {
                if c.attribute("squish").is_none() {
                    return Err("squish parameters require a squish variation".into());
                }
                if !shadow_free_solid {
                    return Err("squish requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("squish requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "unpolar" | "unpolar_fx_priority") {
                if c.attribute("unpolar").is_none() {
                    return Err("unpolar parameters require an unpolar variation".into());
                }
                if !shadow_free_solid {
                    return Err("unpolar requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("unpolar requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "julia" | "julia_fx_priority") {
                if c.attribute("julia").is_none() {
                    return Err("julia parameters require a julia variation".into());
                }
                if !shadow_free_solid {
                    return Err("julia requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("julia requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "sineblur" | "sineblur_fx_priority" | "sineblur_power") {
                if c.attribute("sineblur").is_none() {
                    return Err("sineblur parameters require a sineblur variation".into());
                }
                if !shadow_free_solid {
                    return Err("sineblur requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("sineblur requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            for var_name in ["falloff2", "post_falloff2"] {
                if key == var_name
                    || key.strip_prefix(var_name).is_some_and(|rest| {
                        matches!(
                            rest,
                            "_fx_priority"
                                | "_scatter"
                                | "_mindist"
                                | "_mul_x"
                                | "_mul_y"
                                | "_mul_z"
                                | "_mul_c"
                                | "_x0"
                                | "_y0"
                                | "_z0"
                                | "_invert"
                                | "_type"
                        )
                    })
                {
                    if c.attribute(var_name).is_none() {
                        return Err(format!(
                            "{var_name} parameters require a {var_name} variation"
                        ));
                    }
                    if !shadow_free_solid {
                        return Err(format!("{var_name} requires a supported solid xform"));
                    }
                    if !is_canonical_tag() {
                        return Err(format!(
                            "{var_name} requires canonical double-quoted attributes"
                        ));
                    }
                    return Ok(true);
                }
            }
            for var_name in ["falloff3", "pre_falloff3", "post_falloff3"] {
                if key == var_name
                    || key.strip_prefix(var_name).is_some_and(|rest| {
                        matches!(
                            rest,
                            "_fx_priority"
                                | "_blur_type"
                                | "_blur_shape"
                                | "_blur_strength"
                                | "_min_distance"
                                | "_invert_distance"
                                | "_mul_x"
                                | "_mul_y"
                                | "_mul_z"
                                | "_mul_c"
                                | "_center_x"
                                | "_center_y"
                                | "_center_z"
                                | "_alpha"
                        )
                    })
                {
                    if c.attribute(var_name).is_none() {
                        return Err(format!(
                            "{var_name} parameters require a {var_name} variation"
                        ));
                    }
                    if !shadow_free_solid {
                        return Err(format!("{var_name} requires a supported solid xform"));
                    }
                    if !is_canonical_tag() {
                        return Err(format!(
                            "{var_name} requires canonical double-quoted attributes"
                        ));
                    }
                    return Ok(true);
                }
            }
            if key == "synth"
                || key.strip_prefix("synth_").is_some_and(|rest| {
                    matches!(
                        rest,
                        "fx_priority"
                            | "a"
                            | "mode"
                            | "power"
                            | "mix"
                            | "smooth"
                            | "b"
                            | "b_type"
                            | "b_skew"
                            | "b_frq"
                            | "b_phs"
                            | "b_layer"
                            | "c"
                            | "c_type"
                            | "c_skew"
                            | "c_frq"
                            | "c_phs"
                            | "c_layer"
                            | "d"
                            | "d_type"
                            | "d_skew"
                            | "d_frq"
                            | "d_phs"
                            | "d_layer"
                            | "e"
                            | "e_type"
                            | "e_skew"
                            | "e_frq"
                            | "e_phs"
                            | "e_layer"
                            | "f"
                            | "f_type"
                            | "f_skew"
                            | "f_frq"
                            | "f_phs"
                            | "f_layer"
                    )
                })
            {
                if c.attribute("synth").is_none() {
                    return Err("synth parameters require a synth variation".into());
                }
                if !shadow_free_solid {
                    return Err("synth requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("synth requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if key == "grid3d_wf"
                || key.strip_prefix("grid3d_wf_").is_some_and(|rest| {
                    matches!(
                        rest,
                        "fx_priority"
                            | "size"
                            | "size_spread"
                            | "spacing"
                            | "alpha"
                            | "alpha_spread"
                            | "beta"
                            | "beta_spread"
                            | "gamma"
                            | "gamma_spread"
                            | "c1"
                            | "c2"
                            | "c3"
                            | "c4"
                            | "c5"
                            | "c6"
                    )
                })
            {
                if c.attribute("grid3d_wf").is_none() {
                    return Err("grid3d_wf parameters require a grid3d_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("grid3d_wf requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("grid3d_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if key == "plane_wf"
                || key.strip_prefix("plane_wf_").is_some_and(|rest| {
                    matches!(
                        rest,
                        "fx_priority"
                            | "position"
                            | "size"
                            | "axis"
                            | "direct_color"
                            | "color_mode"
                            | "blend_colormap"
                            | "displ_amount"
                            | "blend_displ_map"
                            | "calc_color_idx"
                            | "receive_only_shadows"
                            | "colormap_filename"
                            | "displ_map_filename"
                    )
                })
            {
                if c.attribute("plane_wf").is_none() {
                    return Err("plane_wf parameters require a plane_wf variation".into());
                }
                if !shadow_free_solid {
                    return Err("plane_wf requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("plane_wf requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            for (var_name, suffixes) in [
                ("loonie2", &["fx_priority", "sides", "star", "circle"][..]),
                (
                    "circleRand",
                    &["fx_priority", "Sc", "Dens", "X", "Y", "Seed"][..],
                ),
                (
                    "scrambly",
                    &["fx_priority", "l", "seed", "byrows", "cellsize"][..],
                ),
                ("bCollide", &["fx_priority", "num", "a"][..]),
                ("rays1", &["fx_priority"][..]),
                (
                    "waffle",
                    &[
                        "fx_priority",
                        "slices",
                        "xthickness",
                        "ythickness",
                        "rotation",
                    ][..],
                ),
                ("rippled", &["fx_priority"][..]),
                (
                    "ripple",
                    &[
                        "fx_priority",
                        "frequency",
                        "velocity",
                        "amplitude",
                        "centerx",
                        "centery",
                        "phase",
                        "scale",
                        "fixed_dist_calc",
                    ][..],
                ),
                ("bMod", &["fx_priority", "radius", "distance"][..]),
                ("twoface", &["fx_priority"][..]),
                ("murl2", &["fx_priority", "c", "power"][..]),
                ("jac_cn", &["fx_priority", "k"][..]),
                (
                    "xtrb",
                    &["fx_priority", "power", "radius", "width", "dist", "a", "b"][..],
                ),
                ("squarize", &["fx_priority"][..]),
                (
                    "dc_dmodulus",
                    &[
                        "fx_priority",
                        "x",
                        "y",
                        "angle",
                        "shiftx",
                        "shifty",
                        "color1",
                        "speed1",
                        "color2",
                        "speed2",
                        "square",
                    ][..],
                ),
                (
                    "intersection",
                    &[
                        "fx_priority",
                        "xwidth",
                        "xtilesize",
                        "xmod1",
                        "xmod2",
                        "xheight",
                        "yheight",
                        "ytilesize",
                        "ymod1",
                        "ymod2",
                        "ywidth",
                    ][..],
                ),
                ("linearT3D", &["fx_priority", "powX", "powY", "powZ"][..]),
                ("starblur", &["fx_priority", "power", "range"][..]),
                ("circlize2", &["fx_priority", "hole"][..]),
                ("murl", &["fx_priority", "c", "power"][..]),
                ("boarders2", &["fx_priority", "c", "left", "right"][..]),
                ("pre_boarders2", &["fx_priority", "c", "left", "right"][..]),
                (
                    "crop",
                    &[
                        "fx_priority",
                        "left",
                        "right",
                        "top",
                        "bottom",
                        "scatter_area",
                        "zero",
                    ][..],
                ),
                ("handkerchief", &["fx_priority"][..]),
                ("rays2", &["fx_priority"][..]),
                ("ortho", &["fx_priority", "in", "out"][..]),
                ("cylinder_apo", &["fx_priority"][..]),
                ("hyperbolic", &["fx_priority"][..]),
                ("tanh", &["fx_priority"][..]),
                ("eSwirl", &["fx_priority", "in", "out"][..]),
                ("butterfly3D", &["fx_priority"][..]),
                (
                    "sphere_nja",
                    &[
                        "fx_priority",
                        "circle_a",
                        "circle_b",
                        "shift_x",
                        "shift_y",
                        "shift_z",
                        "stretch",
                    ][..],
                ),
                (
                    "post_heat",
                    &[
                        "fx_priority",
                        "theta_period",
                        "theta_phase",
                        "theta_amp",
                        "phi_period",
                        "phi_phase",
                        "phi_amp",
                        "r_period",
                        "r_phase",
                        "r_amp",
                    ][..],
                ),
                ("target", &["fx_priority", "even", "odd", "size"][..]),
                ("asteria", &["fx_priority", "alpha"][..]),
                (
                    "glynnSim3",
                    &[
                        "fx_priority",
                        "radius",
                        "thickness",
                        "thickness2",
                        "contrast",
                        "pow",
                    ][..],
                ),
                ("juliaq", &["fx_priority", "power", "divisor"][..]),
                ("escher", &["fx_priority", "beta"][..]),
                (
                    "dc_cylinder",
                    &[
                        "fx_priority",
                        "offset",
                        "angle",
                        "scale",
                        "x",
                        "y",
                        "blur",
                        "description",
                    ][..],
                ),
                (
                    "dc_perlin",
                    &[
                        "fx_priority",
                        "shape",
                        "map",
                        "select_centre",
                        "select_range",
                        "centre",
                        "range",
                        "edge",
                        "scale",
                        "octaves",
                        "amps",
                        "freqs",
                        "z",
                        "select_bailout",
                        "color_only",
                        "description",
                    ][..],
                ),
                (
                    "post_colorscale_wf",
                    &[
                        "fx_priority",
                        "scale_x",
                        "scale_y",
                        "scale_z",
                        "offset_z",
                        "reset_z",
                        "sides",
                    ][..],
                ),
                (
                    "onion2",
                    &[
                        "fx_priority",
                        "meeting_pt",
                        "circle_a",
                        "circle_b",
                        "shift_x",
                        "shift_y",
                        "shift_z",
                        "top_crop",
                        "stretch",
                    ][..],
                ),
                ("sph3D", &["fx_priority", "x", "y", "z"][..]),
                (
                    "devil_warp",
                    &["fx_priority", "a", "b", "effect", "warp", "rmin", "rmax"][..],
                ),
                (
                    "parallel",
                    &[
                        "fx_priority",
                        "x1width",
                        "x1tilesize",
                        "x1mod1",
                        "x1mod2",
                        "x1height",
                        "x1move",
                        "x2width",
                        "x2tilesize",
                        "x2mod1",
                        "x2mod2",
                        "x2height",
                        "x2move",
                    ][..],
                ),
                (
                    "phoenix_julia",
                    &["fx_priority", "power", "dist", "x_distort", "y_distort"][..],
                ),
                (
                    "glynnia3",
                    &["fx_priority", "rscale", "dscale", "rthresh", "ythresh"][..],
                ),
                ("collideoscope", &["fx_priority", "a", "num"][..]),
                (
                    "pointgrid3d_wf",
                    &[
                        "fx_priority",
                        "xmin",
                        "xmax",
                        "xcount",
                        "ymin",
                        "ymax",
                        "ycount",
                        "zmin",
                        "zmax",
                        "zcount",
                        "distortion",
                        "seed",
                    ][..],
                ),
                ("post_spin_z", &["fx_priority"][..]),
                ("pre_spin_z", &["fx_priority"][..]),
                ("secant2", &["fx_priority"][..]),
                ("csc", &["fx_priority"][..]),
                ("sec", &["fx_priority"][..]),
                ("sech", &["fx_priority"][..]),
                ("sin", &["fx_priority"][..]),
                ("sinusoidal", &["fx_priority"][..]),
                ("tan", &["fx_priority"][..]),
                ("fisheye", &["fx_priority"][..]),
                ("bent", &["fx_priority"][..]),
                ("flipcircle", &["fx_priority"][..]),
                ("spiralwing", &["fx_priority"][..]),
                ("noise", &["fx_priority"][..]),
                ("perspective", &["fx_priority", "angle", "dist"][..]),
                ("circus", &["fx_priority", "scale"][..]),
                ("circlesplit", &["fx_priority", "cs_radius", "cs_split"][..]),
                (
                    "crop3D",
                    &[
                        "fx_priority",
                        "left",
                        "right",
                        "top",
                        "bottom",
                        "floor",
                        "ceiling",
                        "scatter_area",
                        "zero",
                    ][..],
                ),
                (
                    "lazysensen",
                    &["fx_priority", "scale_x", "scale_y", "scale_z"][..],
                ),
                (
                    "exblur",
                    &[
                        "fx_priority",
                        "dist",
                        "r",
                        "x_origin",
                        "y_origin",
                        "z_origin",
                    ][..],
                ),
                (
                    "pie",
                    &["fx_priority", "slices", "rotation", "thickness"][..],
                ),
                (
                    "pie3D",
                    &["fx_priority", "slices", "rotation", "thickness"][..],
                ),
                ("blob", &["fx_priority", "low", "high", "waves"][..]),
                ("vogel", &["fx_priority", "n", "scale"][..]),
                (
                    "julian3Dx",
                    &["fx_priority", "power", "dist", "a", "b", "c", "d", "e", "f"][..],
                ),
                ("log_db", &["fx_priority", "base", "fix_period"][..]),
                ("cpow3", &["fx_priority", "r", "d", "divisor", "spread"][..]),
                ("scry_3D", &["fx_priority"][..]),
                ("conic", &["fx_priority", "eccentricity", "holes"][..]),
                ("layered_spiral", &["fx_priority", "radius"][..]),
                ("flower", &["fx_priority", "holes", "petals"][..]),
                ("loonie_3D", &["fx_priority"][..]),
                ("epispiral_wf", &["fx_priority", "waves"][..]),
                (
                    "waves2_wf",
                    &[
                        "fx_priority",
                        "scalex",
                        "scaley",
                        "freqx",
                        "freqy",
                        "use_cos_x",
                        "use_cos_y",
                        "dampx",
                        "dampy",
                    ][..],
                ),
                (
                    "waves4_wf",
                    &[
                        "fx_priority",
                        "scalex",
                        "scaley",
                        "freqx",
                        "freqy",
                        "use_cos_x",
                        "use_cos_y",
                        "dampx",
                        "dampy",
                    ][..],
                ),
                ("post_julia3Dq", &["fx_priority", "power", "divisor"][..]),
                (
                    "lissajous",
                    &["fx_priority", "tmin", "tmax", "a", "b", "c", "d", "e"][..],
                ),
                ("cell", &["fx_priority", "size"][..]),
                (
                    "cell2",
                    &[
                        "fx_priority",
                        "size",
                        "mirror_x",
                        "mirror_y",
                        "a",
                        "space_ya",
                        "space_xa",
                        "space_yb",
                        "space_xb",
                        "move_xa",
                        "space_yc",
                        "move_ya",
                        "space_xc",
                        "space_yd",
                        "move_yb",
                        "space_xd",
                        "move_xb",
                    ][..],
                ),
                ("trade", &["fx_priority", "r1", "d1", "r2", "d2"][..]),
                (
                    "yin_yang",
                    &["fx_priority", "radius", "ang1", "ang2", "dual_t", "outside"][..],
                ),
                (
                    "post_mandelbox3d_crop",
                    &[
                        "fx_priority",
                        "scale",
                        "radius",
                        "f",
                        "iterations",
                        "bailout",
                    ][..],
                ),
                ("splits3D", &["fx_priority", "x", "y", "z"][..]),
                ("wdisc", &["fx_priority"][..]),
                ("hole", &["fx_priority", "a", "inside"][..]),
                (
                    "curve",
                    &["fx_priority", "xamp", "yamp", "xlength", "ylength"][..],
                ),
                (
                    "log_tile2",
                    &["fx_priority", "spreadx", "spready", "spreadz"][..],
                ),
                ("cannabiscurve_wf", &["fx_priority", "filled"][..]),
                ("panorama1", &["fx_priority"][..]),
                ("blocky", &["fx_priority", "x", "y", "mp"][..]),
                (
                    "rational3",
                    &["fx_priority", "a", "b", "c", "d", "e", "f", "g", "h"][..],
                ),
                (
                    "tqmirror",
                    &[
                        "fx_priority",
                        "preset",
                        "a",
                        "b",
                        "c",
                        "d",
                        "e",
                        "f",
                        "g",
                        "h",
                        "i",
                        "j",
                        "k",
                        "l",
                        "m",
                        "n",
                        "o",
                        "p",
                        "q",
                        "r",
                        "s",
                        "type",
                        "mode",
                    ][..],
                ),
                (
                    "prepost_affine",
                    &[
                        "fx_priority",
                        "scale_x",
                        "scale_y",
                        "scale_z",
                        "yaw",
                        "pitch",
                        "roll",
                        "move_x",
                        "move_y",
                        "move_z",
                    ][..],
                ),
                (
                    "post_axis_symmetry_wf",
                    &[
                        "fx_priority",
                        "axis",
                        "centre_x",
                        "centre_y",
                        "centre_z",
                        "rotation",
                        "x1colorshift",
                        "y1colorshift",
                        "z1colorshift",
                        "x2colorshift",
                        "y2colorshift",
                        "z2colorshift",
                    ][..],
                ),
                ("bubble_wf", &["fx_priority"][..]),
                (
                    "waves23",
                    &["fx_priority", "scalex", "scaley", "freqx", "freqy"][..],
                ),
                ("pre_sinusoidal3d", &["fx_priority"][..]),
                ("power", &["fx_priority"][..]),
                ("parabola", &["fx_priority", "width", "height"][..]),
                ("onion", &["fx_priority", "centre_x", "centre_y"][..]),
                (
                    "spirograph",
                    &[
                        "fx_priority",
                        "a",
                        "b",
                        "d",
                        "tmin",
                        "tmax",
                        "ymin",
                        "ymax",
                        "c1",
                        "c2",
                    ][..],
                ),
                ("octagon", &["fx_priority", "x", "y", "z", "mode"][..]),
                (
                    "post_affine3D",
                    &[
                        "fx_priority",
                        "translateX",
                        "translateY",
                        "translateZ",
                        "scaleX",
                        "scaleY",
                        "scaleZ",
                        "rotateX",
                        "rotateY",
                        "rotateZ",
                        "shearXY",
                        "shearXZ",
                        "shearYX",
                        "shearYZ",
                        "shearZX",
                        "shearZY",
                    ][..],
                ),
                (
                    "shredded",
                    &[
                        "fx_priority",
                        "x1",
                        "x2",
                        "x3",
                        "x_blur_amount",
                        "y1",
                        "y2",
                        "y3",
                        "y_blur_amount",
                        "z1",
                        "z2",
                        "z3",
                        "z_blur_amount",
                        "type",
                        "blur",
                    ][..],
                ),
                ("checks", &["fx_priority", "x", "y", "size", "rnd"][..]),
                (
                    "fdisc",
                    &[
                        "fx_priority",
                        "ashift",
                        "rshift",
                        "xshift",
                        "yshift",
                        "term1",
                        "term2",
                        "term3",
                        "term4",
                    ][..],
                ),
                ("bbox3D", &["fx_priority", "dx", "dy", "dz", "r"][..]),
                (
                    "mandelbrot",
                    &[
                        "fx_priority",
                        "iter",
                        "xmin",
                        "xmax",
                        "ymin",
                        "ymax",
                        "invert",
                        "skin",
                        "cx",
                        "cy",
                        "max_points",
                        "seed",
                        "rnd_z_range",
                    ][..],
                ),
                (
                    "primitives_wf",
                    &["fx_priority", "shape", "a", "b", "filled"][..],
                ),
                (
                    "pixel_flow",
                    &["fx_priority", "angle", "len", "width", "seed", "enable_dc"][..],
                ),
                (
                    "hypertile3Db",
                    &[
                        "fx_priority",
                        "p",
                        "q",
                        "n",
                        "b",
                        "c",
                        "d",
                        "e",
                        "f",
                        "g",
                        "h",
                        "i",
                        "j",
                        "k",
                    ][..],
                ),
                (
                    "hypertile3D2b",
                    &[
                        "fx_priority",
                        "p",
                        "q",
                        "b",
                        "c",
                        "d",
                        "e",
                        "f",
                        "g",
                        "h",
                        "i",
                        "j",
                        "k",
                    ][..],
                ),
                (
                    "glitchy1",
                    &[
                        "fx_priority",
                        "scale_x",
                        "shift_x",
                        "n_x",
                        "scale_y",
                        "shift_y",
                        "n_y",
                        "scale_z",
                        "shift_z",
                        "n_z",
                        "width",
                        "seed",
                        "angle",
                        "u",
                        "v",
                        "w",
                    ][..],
                ),
                (
                    "glitchy2",
                    &[
                        "fx_priority",
                        "mode",
                        "lr_spin",
                        "lr_x",
                        "lr_shiftx",
                        "lr_y",
                        "lr_shifty",
                        "lr_re_a",
                        "lr_re_b",
                        "lr_re_c",
                        "lr_re_d",
                        "lr_im_a",
                        "lr_im_b",
                        "lr_im_c",
                        "lr_im_d",
                        "ur_spin",
                        "ur_x",
                        "ur_shiftx",
                        "ur_y",
                        "ur_shifty",
                        "ur_re_a",
                        "ur_re_b",
                        "ur_re_c",
                        "ur_re_d",
                        "ur_im_a",
                        "ur_im_b",
                        "ur_im_c",
                        "ur_im_d",
                        "ll_spin",
                        "ll_x",
                        "ll_shiftx",
                        "ll_y",
                        "ll_shifty",
                        "ll_re_a",
                        "ll_re_b",
                        "ll_re_c",
                        "ll_re_d",
                        "ll_im_a",
                        "ll_im_b",
                        "ll_im_c",
                        "ll_im_d",
                        "ul_spin",
                        "ul_x",
                        "ul_shiftx",
                        "ul_y",
                        "ul_shifty",
                        "ul_re_a",
                        "ul_re_b",
                        "ul_re_c",
                        "ul_re_d",
                        "ul_im_a",
                        "ul_im_b",
                        "ul_im_c",
                        "ul_im_d",
                    ][..],
                ),
                (
                    "pRose3D",
                    &[
                        "fx_priority",
                        "l",
                        "k",
                        "c",
                        "z1",
                        "z2",
                        "refSc",
                        "opt",
                        "optSc",
                        "opt3",
                        "transp",
                        "dist",
                        "wagsc",
                        "srvsc",
                        "f",
                        "wigsc",
                        "offset",
                    ][..],
                ),
                (
                    "checkerboard_wf",
                    &[
                        "fx_priority",
                        "position",
                        "size",
                        "axis",
                        "checker_size",
                        "displ_amount",
                        "checker_color1",
                        "checker_color2",
                        "side_color",
                        "with_sides",
                    ][..],
                ),
                (
                    "juliascope3Db",
                    &[
                        "fx_priority",
                        "power",
                        "dist",
                        "type",
                        "warp",
                        "za",
                        "zb",
                        "zamount",
                        "zdist",
                        "mode",
                        "wave1",
                        "wave2",
                    ][..],
                ),
                (
                    "vibration2",
                    &[
                        "fx_priority",
                        "dir",
                        "angle",
                        "freq",
                        "amp",
                        "phase",
                        "dir2",
                        "angle2",
                        "freq2",
                        "amp2",
                        "phase2",
                        "dm",
                        "dmfreq",
                        "tm",
                        "tmfreq",
                        "fm",
                        "fmfreq",
                        "am",
                        "amfreq",
                        "d2m",
                        "d2mfreq",
                        "t2m",
                        "t2mfreq",
                        "f2m",
                        "f2mfreq",
                        "a2m",
                        "a2mfreq",
                    ][..],
                ),
                (
                    "dc_gnarly",
                    &[
                        "fx_priority",
                        "mode",
                        "scalex",
                        "scaley",
                        "freqx1",
                        "freqy1",
                        "freqx2",
                        "freqy2",
                        "freqx3",
                        "freqy3",
                        "dc",
                        "color1",
                        "color2",
                        "fmag",
                        "distort",
                        "blur",
                        "scale_z",
                        "offset_z",
                        "reset_z",
                    ][..],
                ),
                (
                    "dc_kaleidotile",
                    &[
                        "fx_priority",
                        "pull",
                        "rotate",
                        "line_up",
                        "x",
                        "y",
                        "color1",
                        "speed1",
                        "color2",
                        "speed2",
                    ][..],
                ),
                (
                    "ngon",
                    &["fx_priority", "circle", "corners", "power", "sides"][..],
                ),
                (
                    "gridout3D",
                    &[
                        "fx_priority",
                        "xx",
                        "yy",
                        "xa",
                        "xb",
                        "xc",
                        "xd",
                        "xe",
                        "xf",
                        "xg",
                        "xh",
                        "ya",
                        "yb",
                        "yc",
                        "yd",
                        "ye",
                        "yf",
                        "yg",
                        "yh",
                        "za",
                        "zb",
                        "zc",
                        "zd",
                        "ze",
                        "zf",
                        "zg",
                        "zh",
                    ][..],
                ),
                (
                    "rhodonea",
                    &[
                        "fx_priority",
                        "knumer",
                        "kdenom",
                        "inner_mode",
                        "outer_mode",
                        "inner_spread",
                        "outer_spread",
                        "inner_spread_ratio",
                        "outer_spread_ratio",
                        "spread_split",
                        "fill",
                        "radial_offset",
                        "cycles",
                        "cycle_offset",
                        "metacycles",
                        "metacycle_expansion",
                    ][..],
                ),
                (
                    "hourglass3D",
                    &[
                        "fx_priority",
                        "kx",
                        "ky",
                        "kz",
                        "maxheight",
                        "limit",
                        "zero",
                    ][..],
                ),
                (
                    "jubiQ",
                    &[
                        "fx_priority",
                        "power",
                        "dist",
                        "a",
                        "b",
                        "c",
                        "d",
                        "e",
                        "f",
                        "qat",
                        "qax",
                        "qay",
                        "qaz",
                        "qbt",
                        "qbx",
                        "qby",
                        "qbz",
                        "qct",
                        "qcx",
                        "qcy",
                        "qcz",
                        "qdt",
                        "qdx",
                        "qdy",
                        "qdz",
                        "zmode",
                    ][..],
                ),
                (
                    "exp_multi",
                    &[
                        "fx_priority",
                        "re",
                        "im",
                        "re_add",
                        "im_add",
                        "sqr",
                        "asech",
                        "acosech",
                        "acoth",
                    ][..],
                ),
                ("sqrt_acosh", &["fx_priority"][..]),
                ("sqrt_asinh", &["fx_priority"][..]),
                ("sqrt_asech", &["fx_priority"][..]),
                ("sec2_bs", &["fx_priority", "x1", "x2", "y1", "y2"][..]),
                ("twintrian", &["fx_priority"][..]),
                ("curliecue2", &["fx_priority", "seed"][..]),
                ("whitney_umbrella", &["fx_priority"][..]),
                ("cosq", &["fx_priority"][..]),
                ("npolar", &["fx_priority", "parity", "n"][..]),
                ("cylinder2", &["fx_priority"][..]),
                ("apollony", &["fx_priority"][..]),
                ("panorama2", &["fx_priority"][..]),
                ("coth", &["fx_priority"][..]),
                ("bi_linear", &["fx_priority"][..]),
                (
                    "dc_linear",
                    &["fx_priority", "offset", "angle", "scale"][..],
                ),
                ("julia3Dq", &["fx_priority", "power", "divisor"][..]),
                ("rings2", &["fx_priority", "val"][..]),
                ("jac_sn", &["fx_priority", "k"][..]),
                ("fibonacci2", &["fx_priority", "sc", "sc2"][..]),
                (
                    "stwin",
                    &[
                        "fx_priority",
                        "distort",
                        "offset_xy",
                        "offset_x2",
                        "offset_y2",
                    ][..],
                ),
                (
                    "post_bwraps2",
                    &[
                        "fx_priority",
                        "cellsize",
                        "space",
                        "gain",
                        "inner_twist",
                        "outer_twist",
                    ][..],
                ),
                ("tangent3D", &["fx_priority"][..]),
                ("rays3", &["fx_priority"][..]),
                ("sinh", &["fx_priority"][..]),
                (
                    "colorscale_wf",
                    &[
                        "fx_priority",
                        "scale_x",
                        "scale_y",
                        "scale_z",
                        "offset_z",
                        "reset_z",
                        "sides",
                    ][..],
                ),
                ("ennepers", &["fx_priority"][..]),
                ("log_apo", &["fx_priority", "base"][..]),
                ("rose_wf", &["fx_priority", "amp", "waves", "filled"][..]),
                ("csch", &["fx_priority"][..]),
                ("atan", &["fx_priority", "Mode", "Stretch"][..]),
                ("bent2", &["fx_priority", "x", "y"][..]),
                ("blade", &["fx_priority"][..]),
                ("bulge", &["fx_priority", "N"][..]),
                (
                    "cone",
                    &[
                        "fx_priority",
                        "radius1",
                        "radius2",
                        "size1",
                        "size2",
                        "ywave",
                        "xwave",
                        "height",
                        "warp",
                        "weight",
                    ][..],
                ),
                ("cosine", &["fx_priority"][..]),
                ("cot", &["fx_priority"][..]),
                ("coshq", &["fx_priority"][..]),
                ("edisc", &["fx_priority"][..]),
                ("ex", &["fx_priority"][..]),
                ("exp", &["fx_priority"][..]),
                ("exponential", &["fx_priority"][..]),
                ("fan", &["fx_priority"][..]),
                ("flipy", &["fx_priority"][..]),
                ("idisc", &["fx_priority"][..]),
                ("ovoid", &["fx_priority", "x", "y"][..]),
                ("popcorn2", &["fx_priority", "x", "y", "c"][..]),
                ("popcorn2_3D", &["fx_priority", "x", "y", "z", "c"][..]),
                ("pre_rotate_x", &["fx_priority"][..]),
                ("pre_rotate_y", &["fx_priority"][..]),
                ("hypertile", &["fx_priority", "p", "q", "n"][..]),
                ("hypertile1", &["fx_priority", "p", "q"][..]),
                ("hypertile2", &["fx_priority", "p", "q"][..]),
                ("hypertile3D", &["fx_priority", "p", "q", "n"][..]),
                ("mcarpet", &["fx_priority", "x", "y", "twist", "tilt"][..]),
                ("bsplit", &["fx_priority", "x", "y"][..]),
                ("arcsinh", &["fx_priority"][..]),
                ("arcsech2", &["fx_priority"][..]),
                ("coth2_bs", &["fx_priority", "x1", "x2", "y1", "y2"][..]),
                ("exp2_bs", &["fx_priority", "x1", "y1", "y2"][..]),
                (
                    "disc3",
                    &["fx_priority", "a", "b", "c", "d", "e", "f", "g", "h"][..],
                ),
                ("disc3d", &["fx_priority", "pi"][..]),
                ("pre_disc3d", &["fx_priority", "pi"][..]),
                (
                    "attractor_flow",
                    &[
                        "fx_priority",
                        "preset",
                        "attractorMode",
                        "waveMode",
                        "zMode",
                        "yScale",
                        "xScale",
                        "zScale",
                        "xAmplitude",
                        "yAmplitude",
                        "zAmplitude",
                        "freqX",
                        "freqY",
                        "phaseX",
                        "phaseY",
                    ][..],
                ),
                ("ho", &["fx_priority", "xpow", "ypow", "zpow"][..]),
                (
                    "xheart",
                    &["fx_priority", "angle", "ratio", "description"][..],
                ),
                ("stripes", &["fx_priority", "space", "warp"][..]),
                (
                    "post_dcztransl",
                    &["fx_priority", "x0", "x1", "factor", "overwrite", "clamp"][..],
                ),
                ("roundspher3D", &["fx_priority"][..]),
                (
                    "oscilloscope",
                    &[
                        "fx_priority",
                        "separation",
                        "frequency",
                        "amplitude",
                        "damping",
                    ][..],
                ),
                (
                    "oscilloscope2",
                    &[
                        "fx_priority",
                        "separation",
                        "frequencyx",
                        "frequencyy",
                        "amplitude",
                        "perturbation",
                        "damping",
                    ][..],
                ),
                (
                    "post_bulbtorus_crop",
                    &[
                        "fx_priority",
                        "power1",
                        "power2",
                        "iterations",
                        "bailout",
                        "scaleX",
                        "scaleY",
                        "ScaleZ",
                        "color",
                    ][..],
                ),
                (
                    "minkQM",
                    &["fx_priority", "a", "b", "c", "dd", "e", "f"][..],
                ),
                ("invpolar", &["fx_priority"][..]),
                (
                    "crop_triangle",
                    &["fx_priority", "x1", "y1", "x2", "y2", "x3", "y3"][..],
                ),
                (
                    "crop_vesica",
                    &["fx_priority", "width", "height", "invert"][..],
                ),
                (
                    "circleLinear",
                    &[
                        "fx_priority",
                        "Sc",
                        "K",
                        "Dens1",
                        "Dens2",
                        "Reverse",
                        "Seed",
                    ][..],
                ),
                (
                    "y",
                    &[
                        "fx_priority",
                        "hypergon",
                        "hypergon_n",
                        "hypergon_r",
                        "star",
                        "star_n",
                        "star_slope",
                        "lituus",
                        "lituus_a",
                        "super",
                        "super_m",
                        "super_n1",
                        "super_n2",
                        "super_n3",
                    ][..],
                ),
                (
                    "z",
                    &[
                        "fx_priority",
                        "hypergon",
                        "hypergon_n",
                        "hypergon_r",
                        "star",
                        "star_n",
                        "star_slope",
                        "lituus",
                        "lituus_a",
                        "super",
                        "super_m",
                        "super_n1",
                        "super_n2",
                        "super_n3",
                    ][..],
                ),
                ("svf", &["fx_priority", "n"][..]),
                (
                    "gdoffs",
                    &[
                        "fx_priority",
                        "delta_x",
                        "delta_y",
                        "area_x",
                        "area_y",
                        "center_x",
                        "center_y",
                        "gamma",
                        "square",
                    ][..],
                ),
                (
                    "dc_bubble",
                    &["fx_priority", "centerx", "centery", "scale", "invert"][..],
                ),
                ("ePush", &["fx_priority", "push", "dist", "rotate"][..]),
                ("eMod", &["fx_priority", "radius", "distance"][..]),
                ("inflateZ_6", &["fx_priority"][..]),
                (
                    "barycentroid",
                    &["fx_priority", "a", "b", "c", "d", "description"][..],
                ),
                (
                    "heart_wf",
                    &[
                        "fx_priority",
                        "scale_x",
                        "shift_t",
                        "scale_r_left",
                        "scale_r_right",
                    ][..],
                ),
                ("tancos", &["fx_priority"][..]),
                ("squirrel", &["fx_priority", "a", "b"][..]),
                (
                    "pow_block",
                    &[
                        "fx_priority",
                        "numerator",
                        "denominator",
                        "root",
                        "correctn",
                        "correctd",
                    ][..],
                ),
                (
                    "wedge_julia",
                    &["fx_priority", "power", "dist", "count", "angle"][..],
                ),
                (
                    "wedge_sph",
                    &["fx_priority", "angle", "hole", "count", "swirl"][..],
                ),
                (
                    "tile_reverse",
                    &["fx_priority", "space", "reversal", "vertical"][..],
                ),
                (
                    "pointgrid_wf",
                    &[
                        "fx_priority",
                        "xmin",
                        "xmax",
                        "xcount",
                        "ymin",
                        "ymax",
                        "ycount",
                        "distortion",
                        "seed",
                    ][..],
                ),
                ("wallpaper_js", &["fx_priority", "a", "b", "c"][..]),
                ("tanhq", &["fx_priority"][..]),
                ("hypershift2", &["fx_priority", "p", "q"][..]),
                ("ztwister", &["fx_priority", "twist", "base"][..]),
                (
                    "combimirror",
                    &[
                        "fx_priority",
                        "vmirror",
                        "vmove",
                        "hmirror",
                        "hmove",
                        "zmirror",
                        "zmove",
                        "pmirror",
                        "pmovex",
                        "pmovey",
                        "vcolorshift",
                        "hcolorshift",
                        "zcolorshift",
                        "pcolorshift",
                    ][..],
                ),
                (
                    "super_shape",
                    &["fx_priority", "rnd", "m", "n1", "n2", "n3", "holes"][..],
                ),
                (
                    "projective",
                    &[
                        "fx_priority",
                        "A",
                        "B",
                        "C",
                        "A1",
                        "B1",
                        "C1",
                        "A2",
                        "B2",
                        "C2",
                    ][..],
                ),
                ("sqrt_acosech", &["fx_priority"][..]),
                ("sqrt_acoth", &["fx_priority"][..]),
                ("lace_js", &["fx_priority"][..]),
                ("hex_modulus", &["fx_priority", "size"][..]),
                ("lozi", &["fx_priority", "a", "b", "c"][..]),
                ("dinis_surface_wf", &["fx_priority", "a", "b"][..]),
                ("deltaA", &["fx_priority"][..]),
                (
                    "waves42",
                    &[
                        "fx_priority",
                        "scalex",
                        "scaley",
                        "freqx",
                        "freqy",
                        "cont",
                        "yfact",
                        "freqx2",
                    ][..],
                ),
                (
                    "q_ode",
                    &[
                        "fx_priority",
                        "q_ode01",
                        "q_ode02",
                        "q_ode03",
                        "q_ode04",
                        "q_ode05",
                        "q_ode06",
                        "q_ode07",
                        "q_ode08",
                        "q_ode09",
                        "q_ode10",
                        "q_ode11",
                        "q_ode12",
                    ][..],
                ),
                ("anamorphcyl", &["fx_priority", "a", "b", "k"][..]),
                ("stripfit", &["fx_priority", "dx"][..]),
                ("blur_zoom", &["fx_priority", "length", "x", "y"][..]),
                (
                    "hexnix3D",
                    &[
                        "fx_priority",
                        "majp",
                        "scale",
                        "zlift",
                        "3side",
                        "description",
                    ][..],
                ),
                (
                    "pre_stabilize",
                    &["fx_priority", "n", "seed", "p", "dc"][..],
                ),
                (
                    "post_asurf_crop",
                    &[
                        "fx_priority",
                        "iterations",
                        "bailout",
                        "scaleX",
                        "scaleY",
                        "scaleZ",
                        "color",
                        "mode",
                        "angle",
                        "rot_x",
                        "rot_y",
                        "rot_z",
                        "minR",
                        "maxR",
                    ][..],
                ),
                (
                    "dc_crackle_wf",
                    &[
                        "fx_priority",
                        "cellsize",
                        "power",
                        "distort",
                        "scale",
                        "z",
                        "color_scale",
                        "color_offset",
                    ][..],
                ),
                (
                    "dc_cracklep_wf",
                    &[
                        "fx_priority",
                        "preset",
                        "cellsize",
                        "power",
                        "distort",
                        "scale",
                        "z",
                        "color_scale",
                        "color_offset",
                    ][..],
                ),
                (
                    "post_crop_polygon",
                    &["fx_priority", "type", "radius", "invert"][..],
                ),
                (
                    "chaosCubes",
                    &[
                        "fx_priority",
                        "mode",
                        "mode7_A",
                        "mode7_B",
                        "depth",
                        "twistX",
                        "twistY",
                        "twistZ",
                        "scaleX",
                        "scaleY",
                        "scaleZ",
                        "offset",
                        "rotX",
                        "rotY",
                        "rotZ",
                        "invert",
                        "julia",
                        "colorMode",
                        "colorSpeed",
                        "sphereInvert",
                        "sphereRadius",
                        "description",
                    ][..],
                ),
                (
                    "polySurf",
                    &[
                        "fx_priority",
                        "c",
                        "mirrorX",
                        "mirrorY",
                        "mirrorZ",
                        "julia",
                        "juliaX",
                        "juliaY",
                        "juliaZ",
                        "enableFold",
                        "foldX",
                        "foldY",
                        "rotX",
                        "rotY",
                        "rotZ",
                        "enableOffset",
                        "offsetX",
                        "offsetY",
                        "offsetZ",
                        "enableInvert",
                        "invertRadius",
                        "colorMode",
                        "colorSpeed",
                        "description",
                    ][..],
                ),
                (
                    "hexes",
                    &["fx_priority", "cellsize", "power", "rotate", "scale"][..],
                ),
                (
                    "truchet_fill",
                    &["fx_priority", "exponent", "arc_width", "seed"][..],
                ),
                (
                    "truchet_hex_fill",
                    &[
                        "fx_priority",
                        "n",
                        "flipx",
                        "flipy",
                        "spreadx",
                        "spready",
                        "seed",
                    ][..],
                ),
                (
                    "mandelbox2D",
                    &[
                        "fx_priority",
                        "mandelboxMode",
                        "iterations",
                        "scale",
                        "foldLimit",
                        "minRadius",
                        "fixedRadius",
                        "rotation",
                        "juliaMode",
                        "juliaX",
                        "juliaY",
                        "coloringMode",
                        "colorSpeed",
                    ][..],
                ),
                ("hypercrop", &["fx_priority", "n", "rad", "zero"][..]),
                (
                    "minkowskope",
                    &[
                        "fx_priority",
                        "separation",
                        "frequencyx",
                        "frequencyy",
                        "amplitude",
                        "perturbation",
                        "damping",
                    ][..],
                ),
                ("blur_circle", &["fx_priority"][..]),
                (
                    "glynnSim1",
                    &[
                        "fx_priority",
                        "radius",
                        "radius1",
                        "phi1",
                        "thickness",
                        "pow",
                        "contrast",
                    ][..],
                ),
                (
                    "glynnSim2B",
                    &[
                        "fx_priority",
                        "radius",
                        "thickness",
                        "contrast",
                        "pow",
                        "phi1",
                        "phi2",
                        "rotX",
                        "rotY",
                        "rotZ",
                        "offsetZ",
                        "scaleX",
                        "scaleY",
                        "scaleZ",
                        "shearXY",
                        "shearXZ",
                        "shearYX",
                        "shearYZ",
                        "shearZX",
                        "shearZY",
                        "circleRotX",
                        "circleRotY",
                        "circleThicknessZ",
                        "colorMode",
                        "fixedHue",
                        "zHueScale",
                        "randomHueAmount",
                    ][..],
                ),
                (
                    "superShape3d",
                    &[
                        "fx_priority",
                        "rho",
                        "phi",
                        "m1",
                        "m2",
                        "a1",
                        "a2",
                        "b1",
                        "b2",
                        "n1_1",
                        "n1_2",
                        "n2_1",
                        "n2_2",
                        "n3_1",
                        "n3_2",
                        "spiral",
                        "toroidmap",
                    ][..],
                ),
                (
                    "cubic3D",
                    &["fx_priority", "xpand", "style", "description"][..],
                ),
                (
                    "cubicLattice_3D",
                    &["fx_priority", "xpand", "style", "description"][..],
                ),
                ("cloverleaf_wf", &["fx_priority", "filled"][..]),
                ("whirligig", &["fx_priority", "Mode"][..]),
                (
                    "busybrad",
                    &[
                        "fx_priority",
                        "mode",
                        "gridSize",
                        "xOffset",
                        "yOffset",
                        "spin",
                        "twist",
                        "space",
                        "n",
                        "corner",
                        "mod_spin_strength",
                        "mod_twist_strength",
                        "sensen_post_effect",
                        "sensen_fold",
                    ][..],
                ),
                (
                    "cut_hexdots",
                    &["fx_priority", "mode", "size", "zoom", "invert"][..],
                ),
                (
                    "cut_wood",
                    &[
                        "fx_priority",
                        "shiftX",
                        "shiftY",
                        "freq",
                        "smooth",
                        "LineCount",
                        "LineWidth",
                        "mode",
                        "zoom",
                        "invert",
                    ][..],
                ),
                (
                    "cut_tileillusion",
                    &["fx_priority", "time", "mode", "zoom", "invert"][..],
                ),
                (
                    "fract_salamander_wf",
                    &[
                        "fx_priority",
                        "xseed",
                        "yseed",
                        "max_iter",
                        "xmin",
                        "xmax",
                        "ymin",
                        "ymax",
                        "buddhabrot_mode",
                        "buddhabrot_min_iter",
                        "direct_color",
                        "scalez",
                        "clip_iter_min",
                        "clip_iter_max",
                        "max_clip_iter",
                        "scale",
                        "offsetx",
                        "offsety",
                        "offsetz",
                        "z_fill",
                        "z_logscale",
                        "color_only",
                    ][..],
                ),
                (
                    "pre_subflame_wf",
                    &[
                        "fx_priority",
                        "scale",
                        "angle",
                        "offset_x",
                        "offset_y",
                        "offset_z",
                        "colorscale_z",
                        "color_mode",
                        "use_colors",
                        "flame_is_sequence",
                        "flame_sequence_start",
                        "flame_sequence_end",
                        "flame_sequence_repeat",
                        "flame_sequence_digits",
                        "flame",
                        "flame_filename",
                    ][..],
                ),
                (
                    "ringsubflame",
                    &[
                        "fx_priority",
                        "hide_inner",
                        "innerradius",
                        "outerradius",
                        "thickness",
                        "contrast",
                        "pow",
                        "scatter_area",
                        "hide_outer",
                        "scale",
                        "angle",
                        "offset_x",
                        "offset_y",
                        "offset_z",
                        "colorscale_z",
                        "color_mode",
                        "use_colors",
                        "flame_is_sequence",
                        "flame_sequence_start",
                        "flame_sequence_end",
                        "flame_sequence_repeat",
                        "flame_sequence_digits",
                        "flame",
                        "flame_filename",
                    ][..],
                ),
                (
                    "crop_polygon",
                    &["fx_priority", "type", "radius", "invert"][..],
                ),
                ("linearT", &["fx_priority", "powX", "powY"][..]),
                (
                    "cut_2ewangtile",
                    &["fx_priority", "seed", "mode", "zoom", "invert"][..],
                ),
                (
                    "cut_alientext",
                    &[
                        "fx_priority",
                        "seed",
                        "mode",
                        "subdivisions",
                        "zoom",
                        "invert",
                    ][..],
                ),
                (
                    "truchet_hex_crop",
                    &["fx_priority", "wd", "mode", "inv", "seed"][..],
                ),
                (
                    "truchet2",
                    &[
                        "fx_priority",
                        "exponent1",
                        "exponent2",
                        "width1",
                        "width2",
                        "scale",
                        "seed",
                        "inverse",
                    ][..],
                ),
            ] {
                if key == var_name
                    || key
                        .strip_prefix(var_name)
                        .and_then(|r| r.strip_prefix('_'))
                        .is_some_and(|rest| suffixes.contains(&rest))
                {
                    if c.attribute(var_name).is_none() {
                        return Err(format!(
                            "{var_name} parameters require a {var_name} variation"
                        ));
                    }
                    if !shadow_free_solid {
                        return Err(format!("{var_name} requires a supported solid xform"));
                    }
                    if !is_canonical_tag() {
                        return Err(format!(
                            "{var_name} requires canonical double-quoted attributes"
                        ));
                    }
                    return Ok(true);
                }
            }
            if c.inst.is_none() && matches!(key, "atanMode" | "atanStretch") {
                if !c.has_any_variation("atan") {
                    return Err("atan parameters require an atan variation".into());
                }
                if !shadow_free_solid {
                    return Err("atan requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("atan requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none() && key == "whirligigMode" {
                if !c.has_any_variation("whirligig") {
                    return Err("whirligig parameters require a whirligig variation".into());
                }
                if !shadow_free_solid {
                    return Err("whirligig requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("whirligig requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "mskope_separation"
                        | "mskope_frequencyx"
                        | "mskope_frequencyy"
                        | "mskope_amplitude"
                        | "mskope_perturbation"
                        | "mskope_damping"
                )
            {
                if !c.has_any_variation("minkowskope") {
                    return Err("minkowskope parameters require a minkowskope variation".into());
                }
                if !shadow_free_solid {
                    return Err("minkowskope requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("minkowskope requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "GlynnSim1_radius"
                        | "GlynnSim1_radius1"
                        | "GlynnSim1_Phi1"
                        | "GlynnSim1_thickness"
                        | "GlynnSim1_pow"
                        | "GlynnSim1_contrast"
                )
            {
                if !c.has_any_variation("glynnSim1") {
                    return Err("glynnSim1 parameters require a glynnSim1 variation".into());
                }
                if !shadow_free_solid {
                    return Err("glynnSim1 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("glynnSim1 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "oscope_separation"
                        | "oscope_frequency"
                        | "oscope_amplitude"
                        | "oscope_damping"
                )
            {
                if !c.has_any_variation("oscilloscope") {
                    return Err("oscilloscope parameters require an oscilloscope variation".into());
                }
                if !shadow_free_solid {
                    return Err("oscilloscope requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("oscilloscope requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "osco2_separation"
                        | "osco2_frequencyx"
                        | "osco2_frequencyy"
                        | "osco2_amplitude"
                        | "osco2_perturbation"
                        | "osco2_damping"
                )
            {
                if !c.has_any_variation("oscilloscope2") {
                    return Err(
                        "oscilloscope2 parameters require an oscilloscope2 variation".into(),
                    );
                }
                if !shadow_free_solid {
                    return Err("oscilloscope2 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("oscilloscope2 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "pr_A"
                        | "pr_B"
                        | "pr_C"
                        | "pr_A1"
                        | "pr_B1"
                        | "pr_C1"
                        | "pr_A2"
                        | "pr_B2"
                        | "pr_C2"
                )
            {
                if !c.has_any_variation("projective") {
                    return Err("projective parameters require a projective variation".into());
                }
                if !shadow_free_solid {
                    return Err("projective requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("projective requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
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
                if !c.has_any_variation("q_ode") {
                    return Err("q_ode parameters require a q_ode variation".into());
                }
                if !shadow_free_solid {
                    return Err("q_ode requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("q_ode requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none() && matches!(key, "angle" | "len" | "width" | "seed" | "enable_dc") {
                if !c.has_any_variation("pixel_flow") {
                    return Err("pixel_flow parameters require a pixel_flow variation".into());
                }
                if !shadow_free_solid {
                    return Err("pixel_flow requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("pixel_flow requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(key, "lT_powX" | "lT_powY" | "lT_powZ") {
                if !c.has_any_variation("linearT3D")
                    && !(key != "lT_powZ" && c.has_any_variation("linearT"))
                {
                    return Err("linearT3D parameters require a linearT3D variation".into());
                }
                if !shadow_free_solid {
                    return Err("linearT3D requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("linearT3D requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "dc_cyl_offset" | "dc_cyl_angle" | "dc_cyl_scale" | "cyl_x" | "cyl_y" | "cyl_blur"
            ) {
                if !c.has_any_variation("dc_cylinder") {
                    return Err("dc_cylinder parameters require a dc_cylinder variation".into());
                }
                if !shadow_free_solid {
                    return Err("dc_cylinder requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("dc_cylinder requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none()
                && matches!(
                    key,
                    "phoenix_power" | "phoenix_dist" | "x_distort" | "y_distort"
                )
            {
                if !c.has_any_variation("phoenix_julia") {
                    return Err("phoenix_julia parameters require a phoenix_julia variation".into());
                }
                if !shadow_free_solid {
                    return Err("phoenix_julia requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("phoenix_julia requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none() && matches!(key, "cpow_d" | "cpow_divisor" | "cpow_spread") {
                if !c.has_any_variation("cpow3") {
                    return Err("cpow3 parameters require a cpow3 variation".into());
                }
                if !shadow_free_solid {
                    return Err("cpow3 requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("cpow3 requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if c.inst.is_none() && matches!(key, "octa_x" | "octa_y" | "octa_z" | "octa_mode") {
                if !c.has_any_variation("octagon") {
                    return Err("octagon parameters require an octagon variation".into());
                }
                if !shadow_free_solid {
                    return Err("octagon requires a supported solid xform".into());
                }
                if !is_canonical_tag() {
                    return Err("octagon requires canonical double-quoted attributes".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "blob3D" | "blob3D_fx_priority" | "blob3D_low" | "blob3D_high" | "blob3D_waves"
            ) {
                if c.attribute("blob3D").is_none() {
                    return Err("blob3D parameters require a blob3D variation".into());
                }
                if !shadow_free_solid || is_final {
                    return Err("blob3D requires a supported solid xform".into());
                }
                return Ok(true);
            }
            if matches!(
                key,
                "auger"
                    | "auger_fx_priority"
                    | "auger_freq"
                    | "auger_weight"
                    | "auger_sym"
                    | "auger_scale"
            ) {
                if c.attribute("auger").is_none() {
                    return Err("auger parameters require an auger variation".into());
                }
                if !in_subflame && !is_canonical_tag() {
                    return Err("auger requires canonical double-quoted attributes".into());
                }
                if let Some(prio) = c.attribute("auger_fx_priority") {
                    if !matches!(prio, "-1" | "0" | "1") {
                        return Err("unsupported auger priority override".into());
                    }
                }
                return Ok(true);
            }
            if key == "sattractor3D" || key.starts_with("sattractor3D_") {
                return Ok(allow_solid_focus
                    && !is_final
                    && c.attribute("sattractor3D").is_some()
                    && (matches!(key, "sattractor3D" | "sattractor3D_fx_priority")
                        || ATTRACTOR_NUMERIC.contains(&key)
                        || ATTRACTOR_FIXED.iter().any(|&(known, _)| key == known)));
            }
            if key.starts_with("wfield_") {
                if !is_canonical_solid() {
                    return Err(
                        "weighting fields require canonical double-quoted attributes".into(),
                    );
                }
                if let Some(wt) = c.attribute("wfield_type") {
                    if wt == "IMAGE_MAP" {
                        return Err("unsupported weighting field type: IMAGE_MAP".into());
                    }
                    if !matches!(
                        wt,
                        "NONE"
                            | "CELLULAR_NOISE"
                            | "CUBIC_NOISE"
                            | "CUBIC_FRACTAL_NOISE"
                            | "PERLIN_NOISE"
                            | "PERLIN_FRACTAL_NOISE"
                            | "SIMPLEX_NOISE"
                            | "SIMPLEX_FRACTAL_NOISE"
                            | "VALUE_NOISE"
                            | "VALUE_FRACTAL_NOISE"
                            | "WHITE_NOISE"
                    ) {
                        return Err(format!("unsupported weighting field type: {wt}"));
                    }
                }
                return match key {
                    "wfield_type" => Ok(true),
                    "wfield_input" => {
                        if matches!(value, "AFFINE" | "POSITION") {
                            Ok(true)
                        } else {
                            Err(format!("unsupported weighting field input: {value}"))
                        }
                    }
                    "wfield_color_intensity"
                    | "wfield_var_amount_intensity"
                    | "wfield_jitter_intensity"
                    | "wfield_var_param1_intensity"
                    | "wfield_var_param2_intensity"
                    | "wfield_var_param3_intensity"
                    | "wfield_cmap_xsize"
                    | "wfield_cmap_ysize"
                    | "wfield_cmap_xcentre"
                    | "wfield_cmap_ycentre" => {
                        finite(value, key)?;
                        Ok(true)
                    }
                    "wfield_noise_frequency"
                    | "wfield_fract_noise_gain"
                    | "wfield_fract_noise_lacunarity" => {
                        let v = finite(value, key)?;
                        if !(v as f32).is_finite() {
                            return Err(format!("{key} must fit Java float"));
                        }
                        Ok(true)
                    }
                    "wfield_noise_seed" => {
                        value.parse::<i32>().map_err(|_| format!("invalid {key}"))?;
                        Ok(true)
                    }
                    "wfield_fract_noise_octaves" => {
                        let octaves = value.parse::<i32>().map_err(|_| format!("invalid {key}"))?;
                        if !(1..=32).contains(&octaves) {
                            return Err(format!("unsupported weighting field octaves: {octaves}"));
                        }
                        Ok(true)
                    }
                    "wfield_fract_noise_fract_type" => {
                        if matches!(value, "FBM" | "BILLOW" | "RIGID_MULTI") {
                            Ok(true)
                        } else {
                            Err(format!("unsupported weighting field fractal type: {value}"))
                        }
                    }
                    "wfield_cell_noise_return_type" => {
                        if matches!(
                            value,
                            "CELL_VALUE"
                                | "DISTANCE"
                                | "DISTANCE2"
                                | "DISTANCE_ADD"
                                | "DISTANCE_SUB"
                                | "DISTANCE_MUL"
                                | "DISTANCE_DIV"
                        ) {
                            Ok(true)
                        } else {
                            Err(format!(
                                "unsupported weighting field cellular return type: {value}"
                            ))
                        }
                    }
                    "wfield_cell_noise_dist_function" => {
                        if matches!(value, "EUCLIDIAN" | "MANHATTAN" | "NATURAL") {
                            Ok(true)
                        } else {
                            Err(format!(
                                "unsupported weighting field cellular distance function: {value}"
                            ))
                        }
                    }
                    "wfield_var_param1_var_name"
                    | "wfield_var_param1_param_name"
                    | "wfield_var_param2_var_name"
                    | "wfield_var_param2_param_name"
                    | "wfield_var_param3_var_name"
                    | "wfield_var_param3_param_name"
                    | "wfield_cmap_filename" => Ok(true),
                    _ => Ok(false),
                };
            }
            Ok(key.ends_with("_fx_priority"))
        },
    )?;
    if !child_elements(c)?.is_empty() {
        return Err("xform children are unsupported".into());
    }
    let mut color_mods = [[0.5, 0.0]; 4];
    for (slot, (val_key, speed_key)) in [
        ("mod_gamma", "mod_gamma_speed"),
        ("mod_contrast", "mod_contrast_speed"),
        ("mod_saturation", "mod_saturation_speed"),
        ("mod_hue", "mod_hue_speed"),
    ]
    .into_iter()
    .enumerate()
    {
        let val = number(c, val_key, 0.0)?;
        let speed = number(c, speed_key, 0.0)?;
        for (key, num) in [(val_key, val), (speed_key, speed)] {
            if num != 0.0 {
                if !shadow_free_solid {
                    return Err(format!("unsupported non-default {key}"));
                }
                if !is_canonical_solid() {
                    return Err(format!("{key} requires canonical double-quoted attributes"));
                }
            } else if c.attribute(key).is_some() && !is_canonical_solid() {
                return Err(format!("{key} requires canonical double-quoted attributes"));
            }
        }
        color_mods[slot] = [(1.0 + speed) * 0.5, val * (1.0 - speed) * 0.5];
    }
    let chaos = if let Some(chaos) = c.attribute("chaos") {
        let values = chaos
            .split_whitespace()
            .map(|v| finite(v, "chaos"))
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != xform_count || values.iter().any(|v| *v < 0.0) {
            return Err("chaos requires one nonnegative multiplier per xform".into());
        }
        // Layer.refreshModWeightTables only reads ordinary rows. Finals
        // run in document order without a weighted selection.
        if is_final {
            None
        } else {
            Some(values)
        }
    } else {
        None
    };
    let (weight, color) = if is_final {
        (number(c, "weight", 0.0)?, number(c, "color", 0.0)?)
    } else {
        (
            finite(&required(c, "weight")?, "weight")?,
            finite(&required(c, "color")?, "color")?,
        )
    };
    // Material does not enter the supported nonsolid raster. Only admit defaults.
    for key in ["material", "material_speed"] {
        if number(c, key, 0.0)? != 0.0 {
            return Err(format!("unsupported nonzero {key}"));
        }
    }
    if c.attribute("mirror_pre_post_translations").is_some() {
        if !in_subflame && !is_canonical_tag() {
            return Err(
                "mirror_pre_post_translations requires canonical double-quoted attributes".into(),
            );
        }
        let _ = number(c, "mirror_pre_post_translations", 0.0)?;
    }
    let symmetry = number(c, "symmetry", 0.)?;
    let color_type = match c.attribute("color_type") {
        None | Some("UNSET") => {
            if in_subflame || !is_final {
                ColorType::Diffusion
            } else {
                ColorType::None
            }
        }
        Some("DIFFUSION") => ColorType::Diffusion,
        Some("NONE") => ColorType::None,
        Some("DISTANCE") => {
            if !in_subflame && !is_canonical_tag() {
                return Err(
                    "color_type=\"DISTANCE\" requires canonical double-quoted attributes".into(),
                );
            }
            ColorType::Distance
        }
        Some("CYCLIC") => {
            if !in_subflame && !is_canonical_tag() {
                return Err(
                    "color_type=\"CYCLIC\" requires canonical double-quoted attributes".into(),
                );
            }
            ColorType::Cyclic
        }
        Some(mode) => return Err(format!("unsupported color_type: {mode}")),
    };
    let affine = affine_plane(c, "coefs", true)?;
    let affine_yz_zx = [
        affine_plane(c, "yzCoefs", false)?,
        affine_plane(c, "zxCoefs", false)?,
    ];
    let post = [
        affine_plane(c, "post", false)?,
        affine_plane(c, "yzPost", false)?,
        affine_plane(c, "zxPost", false)?,
    ];
    if c.attribute("pdj").is_none()
        && ["pdj_a", "pdj_b", "pdj_c", "pdj_d"]
            .iter()
            .any(|key| c.attribute(*key).is_some())
    {
        return Err("pdj parameters require a pdj variation".into());
    }
    if c.attribute("rectangles").is_none()
        && (c.attribute("rectangles_x").is_some() || c.attribute("rectangles_y").is_some())
    {
        return Err("rectangles parameters require a rectangles variation".into());
    }
    if c.attribute("curl3D").is_none()
        && ["curl3D_cx", "curl3D_cy", "curl3D_cz"]
            .iter()
            .any(|key| c.attribute(*key).is_some())
    {
        return Err("curl3D parameters require a curl3D variation".into());
    }
    if c.attribute("fan2").is_none()
        && (c.attribute("fan2_x").is_some() || c.attribute("fan2_y").is_some())
    {
        return Err("fan2 parameters require a fan2 variation".into());
    }
    if c.attribute("julia3D").is_none() && c.attribute("julia3D_power").is_some() {
        return Err("julia3D_power requires a julia3D variation".into());
    }
    if c.attribute("splits").is_none()
        && [
            "splits_x",
            "splits_y",
            "splits_lshear",
            "splits_rshear",
            "splits_ushear",
            "splits_dshear",
        ]
        .iter()
        .any(|key| c.attribute(*key).is_some())
    {
        return Err("splits parameters require a splits variation".into());
    }
    if c.attribute("mobius_dragon_3D").is_none()
        && [
            "mobius_dragon_3D_re",
            "mobius_dragon_3D_im",
            "mobius_dragon_3D_x_spread",
            "mobius_dragon_3D_y_spread",
            "mobius_dragon_3D_z_spread",
            "mobius_dragon_3D_x_add",
            "mobius_dragon_3D_y_add",
            "mobius_dragon_3D_log_spread",
            "mobius_dragon_3D_line_enable",
            "mobius_dragon_3D_line_weight",
            "mobius_dragon_3D_line_color_shift",
            "mobius_dragon_3D_mag_color",
            "mobius_dragon_3D_mag_color_scale",
            "mobius_dragon_3D_iterations",
        ]
        .iter()
        .any(|key| c.attribute(*key).is_some())
    {
        return Err("mobius_dragon_3D parameters require the variation".into());
    }
    if c.attribute("separation").is_none()
        && [
            "separation_x",
            "separation_xinside",
            "separation_y",
            "separation_yinside",
        ]
        .iter()
        .any(|key| c.attribute(*key).is_some())
    {
        return Err("separation parameters require a separation variation".into());
    }
    if c.attribute("csin").is_none() && c.attribute("csin_stretch").is_some() {
        return Err("csin_stretch requires a csin variation".into());
    }
    if c.attribute("eclipse").is_none() && c.attribute("eclipse_shift").is_some() {
        return Err("eclipse_shift requires an eclipse variation".into());
    }
    if c.attribute("elliptic").is_none() && c.attribute("elliptic_mode").is_some() {
        return Err("elliptic_mode requires an elliptic variation".into());
    }
    if c.attribute("julian").is_none()
        && ["julian_power", "julian_dist"]
            .iter()
            .any(|key| c.attribute(*key).is_some())
    {
        return Err("julian parameters require a julian variation".into());
    }
    for (kind, params) in [
        (
            "hole2",
            &[
                "hole2_a",
                "hole2_b",
                "hole2_c",
                "hole2_d",
                "hole2_inside",
                "hole2_shape",
            ][..],
        ),
        (
            "w",
            &[
                "w_angle",
                "w_hypergon",
                "w_hypergon_n",
                "w_hypergon_r",
                "w_star",
                "w_star_n",
                "w_star_slope",
                "w_lituus",
                "w_lituus_a",
                "w_super",
                "w_super_m",
                "w_super_n1",
                "w_super_n2",
                "w_super_n3",
            ][..],
        ),
        ("pre_curl", &["pre_curl_c1", "pre_curl_c2"][..]),
        ("scry2", &["scry2_sides", "scry2_star", "scry2_circle"][..]),
        ("line", &["line_delta", "line_phi"][..]),
        ("plusrecip", &["plusrecip_ar", "plusrecip_ai"][..]),
        (
            "prepost_circlize",
            &[
                "prepost_circlize_n",
                "prepost_circlize_rotation",
                "prepost_circlize_reverse",
            ][..],
        ),
        ("modulus", &["modulus_x", "modulus_y"][..]),
        (
            "prepost_mobius",
            &[
                "prepost_mobius_re_a",
                "prepost_mobius_im_a",
                "prepost_mobius_re_b",
                "prepost_mobius_im_b",
                "prepost_mobius_re_c",
                "prepost_mobius_im_c",
                "prepost_mobius_re_d",
                "prepost_mobius_im_d",
            ][..],
        ),
        (
            "inversion",
            &[
                "inversion_scale",
                "inversion_rotation",
                "inversion_shape",
                "inversion_imode",
                "inversion_hide_uninverted",
                "inversion_a",
                "inversion_b",
                "inversion_c",
                "inversion_d",
                "inversion_e",
                "inversion_f",
                "inversion_ring_mode",
                "inversion_ring_scale",
                "inversion_pnorm_point",
                "inversion_pnorm_shape",
                "inversion_pnorm_pmod",
                "inversion_pnorm_smod",
                "inversion_draw_shape",
                "inversion_shape_thickness",
                "inversion_passthrough",
                "inversion_guides_enabled",
                "inversion_color_measure",
                "inversion_color_gradient",
                "inversion_color_low_threshold",
                "inversion_color_high_threshold",
            ][..],
        ),
        (
            "post_smartcrop",
            &[
                "post_smartcrop_power",
                "post_smartcrop_radius",
                "post_smartcrop_roundstr",
                "post_smartcrop_roundwidth",
                "post_smartcrop_distortion",
                "post_smartcrop_edge",
                "post_smartcrop_scatter",
                "post_smartcrop_offset",
                "post_smartcrop_cropmode",
                "post_smartcrop_static",
            ][..],
        ),
        (
            "post_point_crop",
            &[
                "post_point_crop_x_offset",
                "post_point_crop_y_offset",
                "post_point_crop_z_offset",
                "post_point_crop_point_hide_enable",
                "post_point_crop_point_crop_enable",
                "post_point_crop_x_width",
                "post_point_crop_y_width",
                "post_point_crop_z_width",
            ][..],
        ),
        (
            "post_circlecrop",
            &[
                "post_circlecrop_radius",
                "post_circlecrop_x",
                "post_circlecrop_y",
                "post_circlecrop_scatter_area",
                "post_circlecrop_zero",
            ][..],
        ),
        (
            "post_mirror_wf",
            &[
                "post_mirror_wf_xaxis",
                "post_mirror_wf_yaxis",
                "post_mirror_wf_zaxis",
                "post_mirror_wf_xshift",
                "post_mirror_wf_yshift",
                "post_mirror_wf_zshift",
                "post_mirror_wf_xscale",
                "post_mirror_wf_yscale",
                "post_mirror_wf_xcolorshift",
                "post_mirror_wf_ycolorshift",
                "post_mirror_wf_zcolorshift",
            ][..],
        ),
        (
            "waveblur_wf",
            &[
                "waveblur_wf_count",
                "waveblur_wf_phase",
                "waveblur_wf_amplitude_z",
                "waveblur_wf_damping_z",
                "waveblur_wf_direct_color",
                "waveblur_wf_color_scale",
                "waveblur_wf_color_offset",
            ][..],
        ),
        (
            "lazysusan",
            &[
                "lazysusan_space",
                "lazysusan_twist",
                "lazysusan_spin",
                "lazysusan_x",
                "lazysusan_y",
            ][..],
        ),
        ("dc_carpet", &["dc_carpet_origin"][..]),
        (
            "dc_cylinder2",
            &[
                "dc_cylinder2_offset",
                "dc_cylinder2_angle",
                "dc_cylinder2_scale",
                "dc_cylinder2_x",
                "dc_cylinder2_y",
                "dc_cylinder2_blur",
            ][..],
        ),
        (
            "waves2_radial",
            &[
                "waves2_radial_w2r_scalex",
                "waves2_radial_w2r_scaley",
                "waves2_radial_w2r_freqx",
                "waves2_radial_w2r_freqy",
                "waves2_radial_w2r_null",
                "waves2_radial_w2r_distance",
            ][..],
        ),
        ("eJulia", &["eJulia_power"][..]),
        ("bipolar", &["bipolar_shift"][..]),
        (
            "bwraps7",
            &[
                "bwraps7_cellsize",
                "bwraps7_space",
                "bwraps7_gain",
                "bwraps7_inner_twist",
                "bwraps7_outer_twist",
            ][..],
        ),
        (
            "waves22",
            &[
                "waves22_scalex",
                "waves22_scaley",
                "waves22_freqx",
                "waves22_freqy",
                "waves22_modex",
                "waves22_modey",
                "waves22_powerx",
                "waves22_powery",
            ][..],
        ),
        (
            "waves3",
            &[
                "waves3_scalex",
                "waves3_scaley",
                "waves3_freqx",
                "waves3_freqy",
                "waves3_sx_freq",
                "waves3_sy_freq",
            ][..],
        ),
        (
            "waves2",
            &[
                "waves2_scalex",
                "waves2_scaley",
                "waves2_freqx",
                "waves2_freqy",
            ][..],
        ),
        (
            "mobius",
            &[
                "mobius_re_a",
                "mobius_im_a",
                "mobius_re_b",
                "mobius_im_b",
                "mobius_re_c",
                "mobius_im_c",
                "mobius_re_d",
                "mobius_im_d",
            ][..],
        ),
        (
            "nBlur",
            &[
                "nBlur_numEdges",
                "nBlur_numStripes",
                "nBlur_ratioStripes",
                "nBlur_ratioHole",
                "nBlur_circumCircle",
                "nBlur_adjustToLinear",
                "nBlur_equalBlur",
                "nBlur_exactCalc",
                "nBlur_highlightEdges",
            ][..],
        ),
        ("radial_blur", &["radial_blur_angle"][..]),
        ("curl", &["curl_c1", "curl_c2"][..]),
    ] {
        if c.attribute(kind).is_none() && params.iter().any(|key| c.attribute(*key).is_some()) {
            return Err(format!("{kind} parameters require a {kind} variation"));
        }
    }
    for name in ["pre_crop", "post_crop"] {
        for key in ["left", "right", "top", "bottom", "scatter_area", "zero"] {
            if c.attribute(name).is_none()
                && c.attribute(format!("{name}_{key}").as_str()).is_some()
            {
                return Err(format!("{name} parameters require a {name} variation"));
            }
        }
    }
    let has_any_post_smartcrop = c
        .attributes()
        .any(|a| strip_index(a.name()).0 == "post_smartcrop");
    if !has_any_post_smartcrop
        && [
            "post_scrop_power",
            "post_scrop_radius",
            "post_scrop_roundstr",
            "post_scrop_roundwidth",
            "post_scrop_distortion",
            "post_scrop_edge",
            "post_scrop_scatter",
            "post_scrop_offset",
            "post_scrop_cropmode",
            "post_scrop_static",
        ]
        .iter()
        .any(|key| c.attribute(*key).is_some())
    {
        return Err("post_smartcrop parameters require a post_smartcrop variation".into());
    }
    let has_any_nblur = c.attributes().any(|a| strip_index(a.name()).0 == "nBlur");
    if !has_any_nblur
        && [
            "nb_numEdges",
            "nb_numStripes",
            "nb_ratioStripes",
            "nb_ratioHole",
            "nb_circumCircle",
            "nb_adjustToLinear",
            "nb_equalBlur",
            "nb_exactCalc",
            "nb_highlightEdges",
        ]
        .iter()
        .any(|key| c.attribute(*key).is_some())
    {
        return Err("nBlur parameters require a nBlur variation".into());
    }
    Ok(XformHeader {
        color_mods,
        chaos,
        weight,
        color,
        symmetry,
        color_type,
        affine,
        affine_yz_zx,
        post,
    })
}
