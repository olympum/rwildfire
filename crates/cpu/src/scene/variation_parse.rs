// SPDX-License-Identifier: GPL-3.0-or-later
use super::PreStabilizeTable;
use super::{
    display_attr_name, finite, ftoi, number, parse_subflame_xml, quat_div1, quat_mul, quat_sub,
    read_affine3d, read_affine3d_prefixed, read_waves22, required, strip_index, AttrLookup,
    AttractorFlow, BWRands, BusyBrad, CPow3, Cell2, ChaosCubes, CheckerboardWf, CircleLinear,
    CombiMirror, ConeVar, Crop3D, CropTriangle, CurveVar, CutWood, DcCarpet3D, DcDModulus,
    DcGnarly, DcKaleidotile, DcPerlin, DevilWarp, Disc3, Element, EscapeFract, EscapeFractKind,
    ExBlur, ExpMulti, FDisc, Falloff2, Falloff3, GDOffs, Glitchy1, Glitchy2, Glitchy2Quad,
    GlynnSim1, GlynnSim2B, Grid3DWf, Gridout3D, Hourglass3D, Hypertile3D2b, Hypertile3Db,
    Intersection, Inversion, JubiQ, JuliaN3Dx, JuliaScope3Db, Lissajous, Mandelbox2D,
    MandelbrotVar, MinkQM, Minkowskope, Mobiq, Mobius3DWithInverse, MobiusN, NPolar, NgonVar,
    Onion2, Oscilloscope, Oscilloscope2, PRose3D, ParallelVar, PixelFlow, PlaneWf, PointGrid3DWf,
    PolySurf, PostAsurfCrop, PostAxisSymmetryWf, PostBWraps2, PostBulbTorusCrop, PostColorScaleWf,
    PostHeat, PostMandelbox3dCrop, PostSmartCrop, PostTrig, PrePostAffine, PreRecip, PrimitivesWf,
    PriorityOverride, Projective, QOde, Rational3, Rhodonea, RingSubFlame, Ripple, STwin, Shredded,
    Spirograph, SubFlameBudget, SubFlamePlan, SuperShape, SuperShape3D, Synth, SynthWave, TqMirror,
    TradeVar, Truchet, Truchet2, TruchetAE, TruchetFill, TruchetHexFill, VarScope, Variation,
    VariationKind, Vibration2, Waves2B, Waves2Wf, Waves3Wf, XTrb, YZVar, YinYang,
};

pub(super) struct ParsedVariations {
    pub(super) variations: Vec<Variation>,
    pub(super) priority_overrides: Vec<PriorityOverride>,
    pub(super) plot_formulas: Vec<crate::formula::CompiledFormula>,
    pub(super) subflames: Vec<SubFlamePlan>,
    pub(super) glitchy2: Vec<Glitchy2>,
    pub(super) pre_stabilize_tables: Vec<std::sync::Arc<PreStabilizeTable>>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn parse_xform_variations(
    c: Element<'_, '_>,
    is_final: bool,
    shadow_free_solid: bool,
    is_canonical_solid: &dyn Fn() -> bool,
    is_canonical_tag: &dyn Fn() -> bool,
    budget: &mut SubFlameBudget,
) -> Result<ParsedVariations, String> {
    // AbstractFlameReader inserts variations as it walks XML attributes;
    // XForm initializes in that order and preserves it within each stage.
    let mut priorities: Vec<_> = c
        .attributes()
        .filter_map(|attr| {
            attr.name()
                .strip_suffix("_fx_priority")
                .map(|name| (name, attr.value()))
        })
        .collect();
    let mut variations = Vec::new();
    let mut priority_overrides = Vec::new();
    let mut plot_formulas = Vec::new();
    let mut subflames = Vec::new();
    let mut glitchy2 = Vec::new();
    let mut pre_stabilize_tables = Vec::new();
    let elem = c;
    let mut matched_indexed = std::collections::HashSet::new();
    for attr in elem.attributes() {
        let raw_name = attr.name();
        let (canon_name, inst) = strip_index(raw_name);
        if let Some((inst_prefix, _)) = inst {
            if raw_name != inst_prefix {
                continue;
            }
        }
        let c = VarScope { elem, inst };
        let mut kind = match canon_name.as_ref() {
            "sattractor3D" => VariationKind::StrangeAttractor,
            "dc_perlin" => {
                if let Some(raw) = c.attribute("dc_perlin_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid dc_perlin_description hex".into());
                    }
                }
                VariationKind::DcPerlin(DcPerlin {
                    shape: ftoi(number(c, "dc_perlin_shape", 0.0)?).clamp(0, 2),
                    map: ftoi(number(c, "dc_perlin_map", 0.0)?).clamp(0, 5),
                    select_centre: number(c, "dc_perlin_select_centre", 0.0)?.clamp(-1.0, 1.0),
                    select_range: number(c, "dc_perlin_select_range", 1.0)?.clamp(0.1, 2.0),
                    centre: number(c, "dc_perlin_centre", 0.25)?,
                    range: number(c, "dc_perlin_range", 0.25)?,
                    edge: number(c, "dc_perlin_edge", 0.0)?,
                    scale: number(c, "dc_perlin_scale", 1.0)?,
                    octaves: ftoi(number(c, "dc_perlin_octaves", 2.0)?).clamp(1, 5),
                    amps: number(c, "dc_perlin_amps", 2.0)?,
                    freqs: number(c, "dc_perlin_freqs", 2.0)?,
                    z: number(c, "dc_perlin_z", 0.0)?,
                    select_bailout: ftoi(number(c, "dc_perlin_select_bailout", 10.0)?)
                        .clamp(2, 1000),
                    color_only: ftoi(number(c, "dc_perlin_color_only", 0.0)?).clamp(0, 1) != 0,
                })
            }
            "linear3D" => VariationKind::Linear3D,
            "affine3D" => VariationKind::Affine3D(read_affine3d(c)?),
            "spherical3D" => VariationKind::Spherical3D,
            "spherical" => VariationKind::Spherical,
            "cylinder" => VariationKind::Cylinder,
            "nBlur" => {
                let nb_num = |param: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("nBlur_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    let alt = format!("nb_{param}");
                    if let Some(raw) = elem.attribute(alt.as_str()) {
                        return finite(raw, &alt);
                    }
                    Ok(default)
                };
                let nb_int = |param: &str, default: f64| -> Result<i32, String> {
                    nb_num(param, default).map(|v| (v.abs() + 0.5).copysign(v) as i32)
                };
                let nb_flag = |param: &str, default: f64| -> Result<bool, String> {
                    nb_int(param, default).map(|v| v.clamp(0, 1) != 0)
                };
                let edges = nb_int("numEdges", 3.0)?.max(3);
                if edges > 16_384 {
                    return Err("nBlur supports at most 16384 edges".into());
                }
                let stripes = nb_int("numStripes", 0.0)?;
                if stripes.unsigned_abs() > 1024 {
                    return Err("nBlur supports at most 1024 stripes".into());
                }
                let circle = nb_flag("circumCircle", 0.0)?;
                let raw_exact = nb_flag("exactCalc", 0.0)?;
                let raw_highlight = nb_num("highlightEdges", 1.0)?;
                let exact_calc = if circle { false } else { raw_exact };
                let mut hole = nb_num("ratioHole", 0.0)?.clamp(0.0, 1.0);
                if hole > 0.95 && exact_calc && !circle {
                    hole = 0.95;
                }
                let highlight = if circle { 0.1 } else { raw_highlight.max(0.1) };
                VariationKind::NBlur {
                    edges,
                    stripes,
                    ratio_stripes: nb_num("ratioStripes", 1.0)?.clamp(0.0, 2.0),
                    hole,
                    circle,
                    linear: nb_flag("adjustToLinear", 1.0)?,
                    equal: nb_flag("equalBlur", 1.0)?,
                    exact_calc,
                    highlight,
                }
            }
            "radial_blur" => VariationKind::RadialBlur {
                angle: number(c, "radial_blur_angle", 0.5)?,
            },
            "curl" => VariationKind::Curl {
                c1: number(c, "curl_c1", 0.1)?,
                c2: number(c, "curl_c2", 0.0)?,
            },
            "gaussian_blur" => VariationKind::GaussianBlur,
            "splits" => VariationKind::Splits {
                x: number(c, "splits_x", 0.4)?,
                y: number(c, "splits_y", 0.6)?,
                lshear: number(c, "splits_lshear", 0.0)?,
                rshear: number(c, "splits_rshear", 0.0)?,
                ushear: number(c, "splits_ushear", 0.0)?,
                dshear: number(c, "splits_dshear", 0.0)?,
            },
            "waves" => VariationKind::Waves,
            "bwraps7" => VariationKind::BWraps7 {
                cell: number(c, "bwraps7_cellsize", 1.0)?,
                space: number(c, "bwraps7_space", 0.0)?,
                gain: number(c, "bwraps7_gain", 2.0)?,
                twist: [
                    number(c, "bwraps7_inner_twist", 0.0)?,
                    number(c, "bwraps7_outer_twist", 0.0)?,
                ],
            },
            "lazysusan" => VariationKind::LazySusan {
                space: number(c, "lazysusan_space", 0.4)?,
                twist: number(c, "lazysusan_twist", 0.2)?,
                spin: number(c, "lazysusan_spin", 0.1)?,
                center: [
                    number(c, "lazysusan_x", 0.1)?,
                    number(c, "lazysusan_y", 0.2)?,
                ],
            },
            "bubble" => VariationKind::Bubble,
            "spiral" => VariationKind::Spiral,
            "pdj" => VariationKind::Pdj {
                a: number(c, "pdj_a", 1.0)?,
                b: number(c, "pdj_b", 2.0)?,
                c: number(c, "pdj_c", 3.0)?,
                d: number(c, "pdj_d", 4.0)?,
            },
            "disc" => VariationKind::Disc,
            "hemisphere" => VariationKind::Hemisphere,
            "swirl" => VariationKind::Swirl,
            "heart" => VariationKind::Heart,
            "horseshoe" => VariationKind::Horseshoe,
            "cross" | "cross2" => VariationKind::Cross,
            "eJulia" => {
                if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                    return Err("eJulia requires the Linux x86-64 Java math backend".into());
                }
                let raw = number(c, "eJulia_power", 2.0)?;
                let power = (raw.abs() + 0.5).copysign(raw) as i32;
                if power == 0 {
                    return Err("unsupported zero eJulia power".into());
                }
                VariationKind::EJulia { power }
            }
            "bipolar" => {
                if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                    return Err("bipolar requires the Linux x86-64 Java math backend".into());
                }
                VariationKind::Bipolar {
                    shift: number(c, "bipolar_shift", 0.0)?,
                }
            }
            key @ ("acosh" | "acoth" | "sqrt_atanh") => {
                if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
                    return Err(format!("{key} requires the Linux x86-64 Java math backend"));
                }
                match key {
                    "acosh" => VariationKind::Acosh,
                    "acoth" => VariationKind::Acoth,
                    _ => VariationKind::SqrtAtanh,
                }
            }
            "mobius_dragon_3D" => {
                let param = |name, default| number(c, &format!("mobius_dragon_3D_{name}"), default);
                let bounded = |name, default, max: i32| -> Result<i32, String> {
                    let v = param(name, default)?;
                    let rounded = (v.abs() + 0.5).copysign(v) as i32;
                    Ok(rounded.clamp(0, max))
                };
                // The line branch changes color temporarily; the final assignment overwrites it.
                param("line_color_shift", 0.1)?;
                VariationKind::MobiusDragon {
                    divisor: [param("re", 1.0)?, param("im", 0.0)?],
                    spread: [
                        param("x_spread", 1.0)?,
                        param("y_spread", 0.0)?,
                        param("z_spread", 0.0)?,
                    ],
                    offset: [param("x_add", 0.0)?, param("y_add", 0.0)?],
                    log_spread: param("log_spread", 271_828.0 / 100_000.0)?,
                    line_enable: bounded("line_enable", 1.0, 1)? == 1,
                    line_weight: param("line_weight", 0.125)?,
                    mag_color: bounded("mag_color", 1.0, 1)? == 1,
                    mag_color_scale: param("mag_color_scale", 0.5)?,
                    iterations: bounded("iterations", 1.0, 24)? as u8,
                }
            }
            "xerf" => VariationKind::Xerf,
            "glynnia" => VariationKind::Glynnia,
            "square" => VariationKind::Square,
            "flatten" => VariationKind::Flatten,
            "pre_spherical" => VariationKind::PreSpherical,
            "pre_zscale" => VariationKind::PreZScale,
            "pre_ztranslate" => VariationKind::PreZTranslate,
            "zcone" => VariationKind::ZCone,
            "zscale" => VariationKind::ZScale,
            "bTransform" => VariationKind::BTransform {
                rotate: number(c, "bTransform_rotate", 0.0)?,
                power: ftoi(number(c, "bTransform_power", 1.0)?).clamp(1, i32::MAX),
                r#move: number(c, "bTransform_move", 0.0)?,
                split: number(c, "bTransform_split", 0.0)?,
            },
            "loonie" => VariationKind::Loonie,
            "eyefish" => VariationKind::Eyefish,
            "rays" => VariationKind::Rays,
            "bSwirl" => VariationKind::BSwirl {
                r#in: number(c, "bSwirl_in", 0.0)?,
                out: number(c, "bSwirl_out", 0.0)?,
            },
            "sphericalN" => {
                let sp_num = |primary: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(primary) {
                        return finite(raw, primary);
                    }
                    if let Some(raw) = elem.attribute(alt) {
                        return finite(raw, alt);
                    }
                    Ok(default)
                };
                VariationKind::SphericalN {
                    power: sp_num("sphericalN_power", "SphericalN_Power", 3.0)?,
                    dist: sp_num("sphericalN_dist", "SphericalN_Dist", 1.0)?,
                }
            }
            "whorl" => VariationKind::Whorl {
                inside: number(c, "whorl_inside", 0.10)?,
                outside: number(c, "whorl_outside", 0.20)?,
            },
            "shredlin" => VariationKind::Shredlin {
                xdistance: number(c, "shredlin_xdistance", 1.0)?,
                xwidth: number(c, "shredlin_xwidth", 0.5)?.clamp(-1.0, 1.0),
                ydistance: number(c, "shredlin_ydistance", 1.0)?,
                ywidth: number(c, "shredlin_ywidth", 0.5)?.clamp(-1.0, 1.0),
            },
            "eMotion" => VariationKind::EMotion {
                r#move: number(c, "eMotion_move", 0.0)?,
                rotate: number(c, "eMotion_rotate", 0.0)?,
            },
            "butterfly" => VariationKind::Butterfly,
            "julia3Dz" => {
                let raw = finite(&required(c, "julia3Dz_power")?, "julia3Dz_power")?;
                let power = ftoi(raw);
                if power == 0 {
                    return Err("julia3Dz_power must round to a nonzero integer".into());
                }
                VariationKind::Julia3DZ { power }
            }
            "post_rblur" => VariationKind::PostRBlur {
                s2: 2.0 * number(c, "post_rblur_strength", 1.0)?,
                offset: number(c, "post_rblur_offset", 1.0)?,
                center_x: number(c, "post_rblur_center_x", 0.0)?,
                center_y: number(c, "post_rblur_center_y", 1.0)?,
            },
            "post_curl" => VariationKind::PostCurl {
                c1: number(c, "post_curl_c1", 0.0)?,
                c2: number(c, "post_curl_c2", 0.0)?,
            },
            "pre_circlecrop" => VariationKind::PreCircleCrop {
                radius: number(c, "pre_circlecrop_radius", 1.0)?,
                x: number(c, "pre_circlecrop_x", 0.0)?,
                y: number(c, "pre_circlecrop_y", 0.0)?,
                c_a: number(c, "pre_circlecrop_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                zero: ftoi(number(c, "pre_circlecrop_zero", 1.0)?),
            },
            "julian2" => {
                let raw = finite(&required(c, "julian2_power")?, "julian2_power")?;
                let power = ftoi(raw);
                let dist = number(c, "julian2_dist", 1.0)?;
                let (abs_n, c_n) = if power == 0 {
                    (0, 0.0)
                } else {
                    (power.wrapping_abs(), dist / f64::from(power) * 0.5)
                };
                VariationKind::JuliaN2 {
                    power,
                    abs_n,
                    c_n,
                    a: number(c, "julian2_a", 1.0)?,
                    b: number(c, "julian2_b", 0.0)?,
                    c: number(c, "julian2_c", 0.0)?,
                    d: number(c, "julian2_d", 1.0)?,
                    e: number(c, "julian2_e", 0.0)?,
                    f: number(c, "julian2_f", 0.0)?,
                }
            }
            "post_log_tile2" => VariationKind::PostLogTile2 {
                spreadx: number(c, "post_log_tile2_spreadx", 2.0)?,
                spready: number(c, "post_log_tile2_spready", 2.0)?,
                spreadz: number(c, "post_log_tile2_spreadz", 0.0)?,
            },
            "cpow" => VariationKind::CPow {
                r: number(c, "cpow_r", 1.0)?,
                i: number(c, "cpow_i", 0.1)?,
                power: number(c, "cpow_power", 1.5)?,
            },
            "log" => VariationKind::Log,
            "polar2" => VariationKind::Polar2,
            "flux" => VariationKind::Flux {
                spread: number(c, "flux_spread", 0.30)?,
            },
            "post_trig" => VariationKind::PostTrig(PostTrig {
                reciprocalpow: number(c, "post_trig_reciprocalpow", 1.0)?,
                log_dividepow: number(c, "post_trig_log_dividepow", 0.0)?,
                sqrtpow: number(c, "post_trig_sqrtpow", 0.0)?,
                exppow: number(c, "post_trig_exppow", 0.0)?,
                logpow: number(c, "post_trig_logpow", 0.0)?,
                asinhpow: number(c, "post_trig_asinhpow", 0.0)?,
                acoshpow: number(c, "post_trig_acoshpow", 0.0)?,
                atanhpow: number(c, "post_trig_atanhpow", 0.0)?,
                asinpow: number(c, "post_trig_asinpow", 0.0)?,
                acospow: number(c, "post_trig_acospow", 0.0)?,
                atanpow: number(c, "post_trig_atanpow", 0.0)?,
                sinpow: number(c, "post_trig_sinpow", 0.0)?,
                cospow: number(c, "post_trig_cospow", 0.0)?,
                tanpow: number(c, "post_trig_tanpow", 0.0)?,
                sinhpow: number(c, "post_trig_sinhpow", 0.0)?,
                coshpow: number(c, "post_trig_coshpow", 0.0)?,
                tanhpow: number(c, "post_trig_tanhpow", 0.0)?,
            }),
            "lazyTravis" => VariationKind::LazyTravis {
                spin_in: 4.0 * number(c, "lazyTravis_spin_in", 1.0)?,
                spin_out: 4.0 * number(c, "lazyTravis_spin_out", 0.5)?,
                space: number(c, "lazyTravis_space", std::f64::consts::FRAC_PI_2)?,
            },
            "polar" => VariationKind::Polar,
            "post_ztranslate_wf" => VariationKind::PostZTranslateWf,
            "acosech" => VariationKind::Acosech,
            "arch" => VariationKind::Arch,
            "pre_recip" => VariationKind::PreRecip(PreRecip {
                reciprocalpow: number(c, "pre_recip_reciprocalpow", 1.0)?,
                dividepow: number(c, "pre_recip_dividepow", 0.0)?,
                sqrtpow: number(c, "pre_recip_sqrtpow", 0.0)?,
                asinhpow: number(c, "pre_recip_asinhpow", 0.0)?,
                acoshpow: number(c, "pre_recip_acoshpow", 0.0)?,
                atanhpow: number(c, "pre_recip_atanhpow", 0.0)?,
                asechpow: number(c, "pre_recip_asechpow", 0.0)?,
                acosechpow: number(c, "pre_recip_acosechpow", 0.0)?,
                acothpow: number(c, "pre_recip_acothpow", 0.0)?,
                logpow: number(c, "pre_recip_logpow", 0.0)?,
                exppow: number(c, "pre_recip_exppow", 0.0)?,
                zx_mult: number(c, "pre_recip_zx_mult", 1.0)?,
                zy_mult: number(c, "pre_recip_zy_mult", 1.0)?,
                zx_add: number(c, "pre_recip_zx_add", 0.0)?,
                zy_add: number(c, "pre_recip_zy_add", 0.0)?,
            }),
            "pre_bwraps2" => {
                let cellsize = number(c, "pre_bwraps2_cellsize", 1.0)?;
                let space = number(c, "pre_bwraps2_space", 0.0)?;
                let gain = number(c, "pre_bwraps2_gain", 2.0)?;
                let inner_twist = number(c, "pre_bwraps2_inner_twist", 0.0)?;
                let outer_twist = number(c, "pre_bwraps2_outer_twist", 0.0)?;
                let radius = 0.5 * (cellsize / (1.0 + space * space));
                let g2 = gain * gain / cellsize + 1.0e-6;
                let mut max_bubble = g2 * radius;
                if max_bubble > 2.0 {
                    max_bubble = 1.0;
                } else {
                    max_bubble *= 1.0 / ((max_bubble * max_bubble) / 4.0 + 1.0);
                }
                let r2 = radius * radius;
                let rfactor = radius / max_bubble;
                VariationKind::PreBWraps2 {
                    cellsize,
                    inner_twist,
                    outer_twist,
                    g2,
                    r2,
                    rfactor,
                }
            }
            "circlize" => VariationKind::Circlize {
                hole: number(c, "circlize_hole", 0.40)?,
            },
            "truchet" => {
                let extended = ftoi(number(c, "truchet_extended", 0.0)?).clamp(0, 1);
                let exponent = number(c, "truchet_exponent", 2.0)?.clamp(0.001, 2.0);
                let arc_width = number(c, "truchet_arc_width", 0.5)?.clamp(0.001, 1.0);
                let rotation = number(c, "truchet_rotation", 0.0)?;
                let size = number(c, "truchet_size", 1.0)?.clamp(0.001, 10.0);
                let seed = number(c, "truchet_seed", 50.0)?;
                let direct_color = ftoi(number(c, "truchet_direct_color", 0.0)?).clamp(0, 1);
                VariationKind::Truchet(Truchet {
                    extended,
                    exponent,
                    arc_width,
                    rotation,
                    size,
                    seed,
                    direct_color,
                })
            }
            "kaleidoscope" => VariationKind::Kaleidoscope {
                pull: number(c, "kaleidoscope_pull", 0.0)?,
                rotate: number(c, "kaleidoscope_rotate", 1.0)?,
                line_up: number(c, "kaleidoscope_line_up", 1.0)?,
                x: number(c, "kaleidoscope_x", 0.0)?,
                y: number(c, "kaleidoscope_y", 0.0)?,
            },
            "cos" => VariationKind::Cos,
            "post_rotate_x" => VariationKind::PostRotateX,
            "post_rotate_y" => VariationKind::PostRotateY,
            "squish" => {
                let power = ftoi(number(c, "squish_power", 2.0)?).clamp(2, i32::MAX);
                VariationKind::Squish {
                    power,
                    inv_power: 1.0 / f64::from(power),
                }
            }
            "unpolar" => VariationKind::Unpolar,
            "julia" => VariationKind::Julia,
            "sineblur" => VariationKind::SineBlur {
                power: number(c, "sineblur_power", 1.0)?,
            },
            name @ ("falloff2" | "post_falloff2") => {
                let p = |k, d| number(c, &format!("{name}_{k}"), d);
                let scatter = p("scatter", 1.0)?.max(1.0e-6);
                let mindist = p("mindist", 0.5)?.max(0.0);
                let params = Falloff2 {
                    rmax: 0.04 * scatter,
                    mindist,
                    mul_x: p("mul_x", 1.0)?.clamp(0.0, 1.0),
                    mul_y: p("mul_y", 1.0)?.clamp(0.0, 1.0),
                    mul_z: p("mul_z", 0.0)?.clamp(0.0, 1.0),
                    mul_c: p("mul_c", 0.0)?.clamp(0.0, 1.0),
                    x0: p("x0", 0.0)?,
                    y0: p("y0", 0.0)?,
                    z0: p("z0", 0.0)?,
                    invert: ftoi(p("invert", 0.0)?).clamp(0, 1) != 0,
                    kind: ftoi(p("type", 0.0)?).clamp(0, 2) as u8,
                };
                if name == "post_falloff2" {
                    VariationKind::PostFalloff2(params)
                } else {
                    VariationKind::Falloff2(params)
                }
            }
            name @ ("falloff3" | "pre_falloff3" | "post_falloff3") => {
                let p = |k, d| number(c, &format!("{name}_{k}"), d);
                let blur_strength = p("blur_strength", 1.0)?.max(1.0e-6);
                let min_distance = p("min_distance", 0.5)?.max(0.0);
                let params = Falloff3 {
                    blur_type: ftoi(p("blur_type", 0.0)?).clamp(0, 2) as u8,
                    blur_shape: ftoi(p("blur_shape", 0.0)?).clamp(0, 1) as u8,
                    r_max: 0.04 * blur_strength,
                    min_distance,
                    invert_distance: ftoi(p("invert_distance", 0.0)?).clamp(0, 1) != 0,
                    mul_x: p("mul_x", 1.0)?.clamp(0.0, 1.0),
                    mul_y: p("mul_y", 1.0)?.clamp(0.0, 1.0),
                    mul_z: p("mul_z", 0.0)?.clamp(0.0, 1.0),
                    mul_c: p("mul_c", 0.0)?.clamp(0.0, 1.0),
                    center_x: p("center_x", 0.0)?,
                    center_y: p("center_y", 0.0)?,
                    center_z: p("center_z", 0.0)?,
                    alpha: p("alpha", 0.0)?,
                };
                match name {
                    "pre_falloff3" => VariationKind::PreFalloff3(params),
                    "post_falloff3" => VariationKind::PostFalloff3(params),
                    _ => VariationKind::Falloff3(params),
                }
            }
            "synth" => {
                let p = |k: &str, d| number(c, &format!("synth_{k}"), d);
                let read_wave = |prefix: &str| -> Result<SynthWave, String> {
                    Ok(SynthWave {
                        amp: p(prefix, 0.0)?,
                        wave_type: ftoi(p(&format!("{prefix}_type"), 0.0)?),
                        skew: p(&format!("{prefix}_skew"), 0.0)?,
                        frq: p(&format!("{prefix}_frq"), 1.0)?,
                        phs: p(&format!("{prefix}_phs"), 0.0)?,
                        layer: ftoi(p(&format!("{prefix}_layer"), 0.0)?),
                    })
                };
                VariationKind::Synth(Synth {
                    a: p("a", 1.0)?,
                    mode: ftoi(p("mode", 3.0)?),
                    power: p("power", -2.0)?,
                    mix: p("mix", 1.0)?,
                    smooth: ftoi(p("smooth", 0.0)?),
                    waves: [
                        read_wave("b")?,
                        read_wave("c")?,
                        read_wave("d")?,
                        read_wave("e")?,
                        read_wave("f")?,
                    ],
                })
            }
            "grid3d_wf" => {
                let p = |k, d| number(c, &format!("grid3d_wf_{k}"), d);
                let alpha = p("alpha", 0.0)?;
                let alpha_spread = p("alpha_spread", 0.0)?;
                let beta = p("beta", 0.0)?;
                let beta_spread = p("beta_spread", 0.0)?;
                let gamma = p("gamma", 0.0)?;
                let gamma_spread = p("gamma_spread", 0.0)?;
                let eps = 1.0e-8;
                let do_rotate = alpha.abs() > eps
                    || beta.abs() > eps
                    || gamma.abs() > eps
                    || alpha_spread.abs() > eps
                    || beta_spread.abs() > eps
                    || gamma_spread.abs() > eps;
                VariationKind::Grid3DWf(Grid3DWf {
                    size: p("size", 0.1)?,
                    size_spread: p("size_spread", 0.0)?,
                    spacing: p("spacing", 0.75)?,
                    alpha,
                    alpha_spread,
                    beta,
                    beta_spread,
                    gamma,
                    gamma_spread,
                    c: [
                        p("c1", 0.1)?.clamp(0.0, 1.0),
                        p("c2", 0.2)?.clamp(0.0, 1.0),
                        p("c3", 0.3)?.clamp(0.0, 1.0),
                        p("c4", 0.4)?.clamp(0.0, 1.0),
                        p("c5", 0.5)?.clamp(0.0, 1.0),
                        p("c6", 0.6)?.clamp(0.0, 1.0),
                    ],
                    do_rotate,
                })
            }
            "plane_wf" => {
                for res_key in ["plane_wf_colormap_filename", "plane_wf_displ_map_filename"] {
                    if let Some(raw_fn) = c.attribute(res_key) {
                        if !raw_fn.len().is_multiple_of(2)
                            || !raw_fn.bytes().all(|b| b.is_ascii_hexdigit())
                        {
                            return Err(format!("invalid {res_key} hex"));
                        }
                        if !raw_fn.is_empty() {
                            return Err(format!("unsupported non-empty {res_key}"));
                        }
                    }
                }
                let p = |k, d| number(c, &format!("plane_wf_{k}"), d);
                let position = p("position", 3.0)?;
                let size = p("size", 10.0)?;
                let axis = ftoi(p("axis", 2.0)?).clamp(0, 2) as u8;
                let direct_color = ftoi(p("direct_color", 1.0)?).clamp(0, 1) > 0;
                let color_mode = ftoi(p("color_mode", 3.0)?).clamp(0, 3) as u8;
                let _ = ftoi(p("blend_colormap", 0.0)?).clamp(0, 1);
                let _ = p("displ_amount", 0.0)?;
                let _ = ftoi(p("blend_displ_map", 0.0)?).clamp(0, 1);
                let _ = ftoi(p("calc_color_idx", 0.0)?).clamp(0, 1);
                let receive_only_shadows = ftoi(p("receive_only_shadows", 0.0)?).clamp(0, 1);
                if receive_only_shadows != 0 {
                    return Err("unsupported plane_wf_receive_only_shadows".into());
                }
                if direct_color && color_mode == 0 {
                    return Err("unsupported plane_wf colormap color_mode".into());
                }
                VariationKind::PlaneWf(PlaneWf {
                    position,
                    size,
                    axis,
                    direct_color,
                    color_mode,
                })
            }
            "loonie2" => VariationKind::Loonie2 {
                sides: ftoi(number(c, "loonie2_sides", 4.0)?).clamp(1, 50),
                star: number(c, "loonie2_star", 0.15)?.clamp(-1.0, 1.0),
                circle: number(c, "loonie2_circle", 0.25)?.clamp(-1.0, 1.0),
            },
            "circleRand" => VariationKind::CircleRand {
                sc: number(c, "circleRand_Sc", 1.0)?,
                dens: number(c, "circleRand_Dens", 0.5)?,
                x: number(c, "circleRand_X", 10.0)?,
                y: number(c, "circleRand_Y", 10.0)?,
                seed: ftoi(number(c, "circleRand_Seed", 0.0)?),
            },
            "scrambly" => {
                let l = ftoi(number(c, "scrambly_l", 3.0)?);
                let seed = ftoi(number(c, "scrambly_seed", 51.0)?);
                let byrows = ftoi(number(c, "scrambly_byrows", 0.0)?);
                let cellsize = number(c, "scrambly_cellsize", 0.1)?.clamp(1.0e-20, 1.0e20);
                crate::render::cluster_o4_p2::ScramblyTable::try_new(l, seed, byrows, cellsize)?;
                VariationKind::Scrambly {
                    l,
                    seed,
                    byrows,
                    cellsize,
                }
            }
            "bCollide" => VariationKind::BCollide {
                num: ftoi(number(c, "bCollide_num", 1.0)?).clamp(1, i32::MAX),
                a: number(c, "bCollide_a", 0.0)?.clamp(0.0, 1.0),
            },
            "rays1" => VariationKind::Rays1,
            "waffle" => VariationKind::Waffle {
                slices: ftoi(number(c, "waffle_slices", 6.0)?),
                xthickness: number(c, "waffle_xthickness", 0.5)?,
                ythickness: number(c, "waffle_ythickness", 0.5)?,
                rotation: number(c, "waffle_rotation", 0.0)?,
            },
            "rippled" => VariationKind::Rippled,
            "ripple" => {
                let p = |k, d| number(c, &format!("ripple_{k}"), d);
                let frequency = p("frequency", 2.0)?;
                let velocity = p("velocity", 1.0)?;
                let amplitude = p("amplitude", 0.5)?;
                let centerx = p("centerx", 0.0)?;
                let centery = p("centery", 0.0)?;
                let phase = p("phase", 0.0)?;
                let scale = p("scale", 1.0)?;
                let fixed_dist_calc = ftoi(p("fixed_dist_calc", 0.0)?) != 0;
                let f = frequency * 5.0;
                let a = amplitude * 0.01;
                let pv = phase * std::f64::consts::TAU - std::f64::consts::PI;
                let s = if scale == 0.0 { 1.0e-300 } else { scale };
                let is = 1.0 / s;
                let vxp = velocity * pv;
                let pxa = pv * a;
                let pixa = (std::f64::consts::PI - pv) * a;
                VariationKind::Ripple(Ripple {
                    f,
                    s,
                    p: pv,
                    is,
                    pxa,
                    pixa,
                    vxp,
                    centerx,
                    centery,
                    fixed_dist_calc,
                })
            }
            "bMod" => VariationKind::BMod {
                radius: number(c, "bMod_radius", 1.0)?.clamp(0.0, f64::MAX),
                distance: number(c, "bMod_distance", 0.0)?.clamp(0.0, 2.0),
            },
            "twoface" => VariationKind::TwoFace,
            "murl2" => VariationKind::Murl2 {
                c: number(c, "murl2_c", 0.1)?,
                power: number(c, "murl2_power", 3.0)? as i32,
            },
            "w" => {
                if c.attribute("w_angle").is_none() || c.attribute("w_hypergon").is_none() {
                    return Err(
                        "w requires explicit w_angle and w_hypergon (random Java defaults)".into(),
                    );
                }
                let n = |key, default| number(c, key, default);
                let sides = |key, default| {
                    n(key, default).map(|v| ((v.abs() + 0.5).copysign(v) as i32).max(3) as f64)
                };
                VariationKind::W {
                    angle: n("w_angle", 0.0)?,
                    hypergon: [
                        n("w_hypergon", 0.0)?,
                        sides("w_hypergon_n", 4.0)?,
                        n("w_hypergon_r", 1.0)?,
                    ],
                    star: [
                        n("w_star", 0.0)?,
                        sides("w_star_n", 5.0)?,
                        n("w_star_slope", 2.0)?,
                    ],
                    lituus: [n("w_lituus", 0.0)?, n("w_lituus_a", 1.0)?],
                    supershape: [
                        n("w_super", 0.0)?,
                        n("w_super_m", 1.0)?,
                        n("w_super_n1", 1.0)?,
                        n("w_super_n2", 1.0)?,
                        n("w_super_n3", 0.0)?,
                    ],
                }
            }
            "hole2" => {
                let int = |key, upper| {
                    number(c, key, 0.0)
                        .map(|v| ((v.abs() + 0.5).copysign(v) as i32).clamp(0, upper))
                };
                VariationKind::Hole2 {
                    a: number(c, "hole2_a", 1.0)?,
                    b: number(c, "hole2_b", 2.0)?,
                    c: number(c, "hole2_c", 1.0)?,
                    d: number(c, "hole2_d", 1.0)?,
                    inside: int("hole2_inside", 1)? == 1,
                    shape: int("hole2_shape", 9)? as u8,
                }
            }
            "plusrecip" => VariationKind::PlusRecip {
                re: number(c, "plusrecip_ar", 4.0)?,
                im: number(c, "plusrecip_ai", 0.0)?,
            },
            "prepost_circlize" => {
                let integer = |key, default| -> Result<i32, String> {
                    let raw = number(c, key, default)?;
                    Ok((raw.abs() + 0.5).copysign(raw) as i32)
                };
                VariationKind::PrePostCirclize {
                    sides: f64::from(integer("prepost_circlize_n", 4.0)?.clamp(3, 50)),
                    rotation: match c.attribute("prepost_circlize_rotation") {
                        Some(v) => {
                            finite(v, "prepost_circlize_rotation")? * std::f64::consts::PI / 180.0
                        }
                        None => std::f64::consts::FRAC_PI_4,
                    },
                    reverse: integer("prepost_circlize_reverse", 0.0)? > 0,
                }
            }
            "modulus" => VariationKind::Modulus {
                limits: [number(c, "modulus_x", 0.2)?, number(c, "modulus_y", 0.5)?],
            },
            "prepost_mobius" => VariationKind::PrePostMobius {
                coeffs: [
                    number(c, "prepost_mobius_re_a", 1.0)?,
                    number(c, "prepost_mobius_im_a", 0.0)?,
                    number(c, "prepost_mobius_re_b", 0.0)?,
                    number(c, "prepost_mobius_im_b", 0.0)?,
                    number(c, "prepost_mobius_re_c", 0.0)?,
                    number(c, "prepost_mobius_im_c", 0.0)?,
                    number(c, "prepost_mobius_re_d", 1.0)?,
                    number(c, "prepost_mobius_im_d", 0.0)?,
                ],
            },
            "post_spherical" => VariationKind::PostSpherical,
            "inflateZ_1" => VariationKind::PostInflateZ,
            "post_point_symmetry_wf" => {
                let raw_order = number(c, "post_point_symmetry_wf_order", 3.0)?;
                let ftoi = if raw_order > 0.0 {
                    (raw_order + 0.5) as i64
                } else if raw_order < 0.0 {
                    -((raw_order.abs() + 0.5) as i64)
                } else {
                    0
                };
                if ftoi > 1024 {
                    return Err("unsupported post_point_symmetry_wf order".into());
                }
                VariationKind::PostPointSymmetry {
                    centre: [
                        number(c, "post_point_symmetry_wf_centre_x", 0.25)?,
                        number(c, "post_point_symmetry_wf_centre_y", 0.5)?,
                    ],
                    order: ftoi.max(1) as usize,
                    colorshift: number(c, "post_point_symmetry_wf_colorshift", 0.0)?,
                }
            }
            "blob3D" => VariationKind::Blob3D {
                low: number(c, "blob3D_low", 0.3)?,
                high: number(c, "blob3D_high", 1.2)?,
                waves: number(c, "blob3D_waves", 6.0)?,
            },
            "extrude" => VariationKind::Extrude {
                root_face: number(c, "extrude_root_face", 0.5)?,
            },
            "flower_db" => VariationKind::FlowerDb {
                petals: number(c, "flower_db_petals", 6.0)?,
                petal_split: number(c, "flower_db_petal_split", 0.0)?,
                petal_spread: number(c, "flower_db_petal_spread", 1.0)?,
                stem_thickness: number(c, "flower_db_stem_thickness", 1.0)?,
                stem_length: number(c, "flower_db_stem_length", 0.0)?,
                petal_fold_strength: number(c, "flower_db_petal_fold_strength", 0.0)?,
                petal_fold_radius: number(c, "flower_db_petal_fold_radius", 1.0)?,
            },
            "glynnSim2" => {
                let radius = number(c, "glynnSim2_radius", 1.0)?;
                let thickness = number(c, "glynnSim2_thickness", 0.1)?.clamp(0.0, 1.0);
                let contrast = number(c, "glynnSim2_contrast", 0.5)?.clamp(0.0, 1.0);
                let pow = number(c, "glynnSim2_pow", 1.5)?;
                let phi1 = number(c, "glynnSim2_phi1", 110.0)?;
                let phi2 = number(c, "glynnSim2_phi2", 150.0)?;
                let phi10 = std::f64::consts::PI * phi1 / 180.0;
                let phi20 = std::f64::consts::PI * phi2 / 180.0;
                VariationKind::GlynnSim2 {
                    radius,
                    thickness,
                    contrast,
                    phi10,
                    gamma: thickness * (2.0 * radius + thickness) / (radius + thickness),
                    delta: phi20 - phi10,
                    abs_pow: pow.abs(),
                }
            }
            "lazyjess" => {
                let ftoi = |val: f64| -> i32 {
                    if val > 0.0 {
                        (val + 0.5) as i32
                    } else if val < 0.0 {
                        (0.0 - (val.abs() + 0.5)) as i32
                    } else {
                        0
                    }
                };
                let n = ftoi(number(c, "lazyjess_n", 4.0)?).max(2);
                let spin = number(c, "lazyjess_spin", std::f64::consts::PI)?;
                let space = number(c, "lazyjess_space", 0.0)?;
                let corner = ftoi(number(c, "lazyjess_corner", 1.0)?);
                let vertex = std::f64::consts::PI * f64::from(n.wrapping_sub(2))
                    / f64::from(2i32.wrapping_mul(n));
                let sin_vertex = crate::fast_sin::sin(vertex);
                let pie_slice = std::f64::consts::TAU / f64::from(n);
                let half_slice = pie_slice / 2.0;
                let corner_rotation = f64::from(corner.wrapping_sub(1)) * pie_slice;
                VariationKind::LazyJess {
                    n,
                    spin,
                    space,
                    vertex,
                    sin_vertex,
                    pie_slice,
                    half_slice,
                    corner_rotation,
                }
            }
            name @ ("fract_julia_wf"
            | "fract_dragon_wf"
            | "fract_pearls_wf"
            | "fract_salamander_wf") => {
                let ftoi = |val: f64| -> i32 {
                    if val > 0.0 {
                        (val + 0.5) as i32
                    } else if val < 0.0 {
                        (0.0 - (val.abs() + 0.5)) as i32
                    } else {
                        0
                    }
                };
                let param = |suffix, default| number(c, &format!("{name}_{suffix}"), default);
                let buddhabrot_mode = ftoi(param("buddhabrot_mode", 0.0)?);
                if buddhabrot_mode > 0 {
                    return Err(format!("unsupported {name} buddhabrot_mode"));
                }
                let _buddhabrot_min_iter = ftoi(param("buddhabrot_min_iter", 7.0)?);
                let (kind, work_factor, defs) = match name {
                    "fract_julia_wf" => {
                        let power = ftoi(param("power", 2.0)?).max(2);
                        if power > 16 {
                            return Err("unsupported fract_julia_wf power".into());
                        }
                        (
                            EscapeFractKind::Julia {
                                power,
                                xseed: param("xseed", 0.35)?,
                                yseed: param("yseed", 0.09)?,
                            },
                            power,
                            (-1.0, 1.0, -1.2, 1.2, 4.0, 3.8, 0.0),
                        )
                    }
                    "fract_dragon_wf" => (
                        EscapeFractKind::Dragon {
                            xseed: param("xseed", 1.4)?,
                            yseed: param("yseed", 0.85)?,
                        },
                        1,
                        (-0.25, 1.2, -0.75, 0.75, 4.0, 5.0, -0.5),
                    ),
                    "fract_salamander_wf" => (
                        EscapeFractKind::Salamander {
                            xseed: param("xseed", 0.8)?,
                            yseed: param("yseed", -0.15)?,
                        },
                        1,
                        (-2.0, 2.0, -2.0, 2.0, 1.0, 2.45, 0.0),
                    ),
                    _ => (
                        EscapeFractKind::Pearls {
                            xseed: param("xseed", 0.0)?,
                            yseed: param("yseed", -0.31)?,
                        },
                        1,
                        (-2.0, 2.0, -2.0, 2.0, 1.0, 2.45, 0.0),
                    ),
                };
                let max_iter = ftoi(param("max_iter", 100.0)?);
                if !(1..=1_000).contains(&max_iter) {
                    return Err(format!("unsupported {name} max_iter"));
                }
                let max_clip_iter = ftoi(param("max_clip_iter", 3.0)?);
                if !(0..=64).contains(&max_clip_iter) {
                    return Err(format!("unsupported {name} max_clip_iter"));
                }
                if i64::from(work_factor) * i64::from(max_iter) * i64::from(max_clip_iter.max(1))
                    > 100_000
                {
                    return Err(format!("unsupported {name} iteration budget"));
                }
                VariationKind::EscapeFract(EscapeFract {
                    kind,
                    max_iter,
                    xmin: param("xmin", defs.0)?,
                    xmax: param("xmax", defs.1)?,
                    ymin: param("ymin", defs.2)?,
                    ymax: param("ymax", defs.3)?,
                    direct_color: ftoi(param("direct_color", 1.0)?),
                    scalez: param("scalez", 1.0)?,
                    clip_iter_min: ftoi(param("clip_iter_min", defs.4)?),
                    clip_iter_max: ftoi(param("clip_iter_max", -5.0)?),
                    max_clip_iter,
                    scale: param("scale", defs.5)?,
                    offsetx: param("offsetx", defs.6)?,
                    offsety: param("offsety", 0.0)?,
                    offsetz: param("offsetz", 0.0)?,
                    z_fill: param("z_fill", 0.0)?.clamp(0.0, 1.0),
                    z_logscale: ftoi(param("z_logscale", 0.0)?).clamp(0, 1),
                    color_only: ftoi(param("color_only", 0.0)?).clamp(0, 1),
                })
            }
            "hypertile3D2" => {
                let ftoi = |val: f64| -> i32 {
                    if val > 0.0 {
                        (val + 0.5) as i32
                    } else if val < 0.0 {
                        (0.0 - (val.abs() + 0.5)) as i32
                    } else {
                        0
                    }
                };
                let p = ftoi(number(c, "hypertile3D2_p", 3.0)?).max(3);
                let q = ftoi(number(c, "hypertile3D2_q", 7.0)?).max(3);
                let pa = 2.0 * std::f64::consts::PI / f64::from(p);
                let qa = 2.0 * std::f64::consts::PI / f64::from(q);
                let cos_pa = crate::fast_sin::cos(pa);
                let cos_qa = crate::fast_sin::cos(qa);
                let r = -(cos_pa - 1.0) / (cos_pa + cos_qa);
                let cx = if r > 0.0 {
                    1.0 / crate::fast_sqrt::sqrt(1.0 + r)
                } else {
                    1.0
                };
                let c2 = cx * cx;
                VariationKind::Hypertile3D2 {
                    pa,
                    cx,
                    c2,
                    c2x: 2.0 * cx,
                    s2x: 1.0 + c2,
                    s2y: 1.0 - c2,
                    s2z: 1.0 - c2,
                }
            }
            "poincare3D" => {
                let r = number(c, "poincare3D_r", 0.0)?;
                let a = number(c, "poincare3D_a", 0.0)?;
                let b = number(c, "poincare3D_b", 0.0)?;
                let a_half = a * std::f64::consts::FRAC_PI_2;
                let b_half = b * std::f64::consts::FRAC_PI_2;
                let cx = -r * crate::fast_sin::cos(a_half) * crate::fast_sin::cos(b_half);
                let cy = r * crate::fast_sin::sin(a_half) * crate::fast_sin::cos(b_half);
                let cz = -r * crate::fast_sin::sin(b_half);
                let cx2 = cx * cx;
                let cy2 = cy * cy;
                let cz2 = cz * cz;
                VariationKind::Poincare3D {
                    cx,
                    cy,
                    cz,
                    c2: cx2 + cy2 + cz2,
                    c2x: 2.0 * cx,
                    c2y: 2.0 * cy,
                    c2z: 2.0 * cz,
                    s2x: cx2 - cy2 - cz2 + 1.0,
                    s2y: cy2 - cx2 - cz2 + 1.0,
                    s2z: cz2 - cy2 - cx2 + 1.0,
                }
            }
            "ovoid3d" => VariationKind::Ovoid3D {
                x: number(c, "ovoid3d_x", 0.92)?,
                y: number(c, "ovoid3d_y", 0.92)?,
                z: number(c, "ovoid3d_z", 0.92)?,
            },
            "taurus" => VariationKind::Taurus {
                r: number(c, "taurus_r", 3.0)?,
                n: number(c, "taurus_n", 5.0)?,
                inv: number(c, "taurus_inv", 1.5)?,
                sor: number(c, "taurus_sor", 1.0)?,
            },
            "bubbleT3D" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let mut number_of_stripes = ftoi(number(c, "bubbleT3D_number_of_stripes", 0.0)?);
                if number_of_stripes < 0 {
                    number_of_stripes = 0;
                }
                if number_of_stripes > 256 {
                    return Err("unsupported bubbleT3D_number_of_stripes".into());
                }
                let mut ratio_of_stripes =
                    number(c, "bubbleT3D_ratio_of_stripes", 1.0)?.clamp(0.0, 2.0);
                let mut angle_of_hole = number(c, "bubbleT3D_angle_of_hole", 0.0)?;
                let exponent_z = number(c, "bubbleT3D_exponent_z", 1.0)?;
                let symmetry_z = ftoi(number(c, "bubbleT3D_symmetry_z", 0.0)?);
                let modus_blur = ftoi(number(c, "bubbleT3D_modus_blur", 0.0)?);
                let (ang_strip1, ang_strip2, s, c_val) = if number_of_stripes != 0 {
                    let ang_strip = std::f64::consts::PI / f64::from(number_of_stripes);
                    let ang_strip2 = 2.0 * ang_strip;
                    let s = crate::fast_sin::sin(ang_strip);
                    let c_val = crate::fast_sin::cos(ang_strip);
                    ratio_of_stripes = ratio_of_stripes.clamp(0.01, 1.99);
                    (ratio_of_stripes * ang_strip, ang_strip2, s, c_val)
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };
                if symmetry_z == 1 {
                    if angle_of_hole < 0.0 {
                        angle_of_hole = angle_of_hole.abs();
                    }
                    if angle_of_hole > 179.9 {
                        angle_of_hole = 179.9;
                    }
                }
                let (inv_hole, angle_of_hole) = if angle_of_hole < 0.0 {
                    let a = angle_of_hole.abs();
                    (true, (a / 360.0 * std::f64::consts::TAU) / 2.0)
                } else {
                    (
                        false,
                        std::f64::consts::PI
                            - (angle_of_hole / 360.0 * std::f64::consts::TAU) / 2.0,
                    )
                };
                let ang_hole_comp = std::f64::consts::PI - angle_of_hole;
                VariationKind::BubbleT3D {
                    number_of_stripes,
                    ratio_of_stripes,
                    angle_of_hole,
                    exponent_z,
                    symmetry_z,
                    modus_blur,
                    ang_hole_comp,
                    ang_strip1,
                    ang_strip2,
                    inv_hole,
                    s,
                    c: c_val,
                }
            }
            "brownian_js" => {
                if c.attribute("brownian_js_seed").is_none() {
                    return Err("brownian_js requires an explicit nonzero brownian_js_seed".into());
                }
                let seed = number(c, "brownian_js_seed", 0.0)? as i32;
                if seed == 0 {
                    return Err("brownian_js requires an explicit nonzero brownian_js_seed".into());
                }
                let raw_level = number(c, "brownian_js_level", 10.0)?;
                let level = ((raw_level.abs() + 0.5).copysign(raw_level) as i32).clamp(1, 15);
                let variation = number(c, "brownian_js_variation", 3.0)?;
                let line_thickness = number(c, "brownian_js_line_thickness", 0.5)? / 100.0;
                let show_lines = number(c, "brownian_js_show_lines", 1.0)?;
                let show_points = number(c, "brownian_js_show_points", 0.0)?;
                let point_thickness = number(c, "brownian_js_point_thickness", 3.0)? / 100.0;
                let show_sum = show_lines + show_points;
                let line_fraction = show_lines / show_sum;
                let point_fraction = show_points / show_sum;
                VariationKind::BrownianJs {
                    level,
                    variation,
                    seed,
                    line_thickness,
                    point_thickness,
                    line_threshold: line_fraction,
                    point_threshold: line_fraction + point_fraction,
                }
            }
            "obj_mesh_wf" => {
                if let Some(raw) = c.attribute("obj_mesh_wf_obj_filename") {
                    if !raw.is_empty() {
                        return Err("unsupported non-empty obj_mesh_wf_obj_filename".into());
                    }
                }
                if let Some(raw) = c.attribute("obj_mesh_wf_colormap_filename") {
                    if !raw.is_empty() {
                        return Err("unsupported non-empty obj_mesh_wf_colormap_filename".into());
                    }
                }
                if let Some(raw) = c.attribute("obj_mesh_wf_displ_map_filename") {
                    if !raw.is_empty() {
                        return Err("unsupported non-empty obj_mesh_wf_displ_map_filename".into());
                    }
                }
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let receive_only =
                    ftoi(number(c, "obj_mesh_wf_receive_only_shadows", 0.0)?).clamp(0, 1);
                if receive_only != 0 {
                    return Err("unsupported obj_mesh_wf_receive_only_shadows".into());
                }
                let _ = ftoi(number(c, "obj_mesh_wf_subdiv_level", 0.0)?).clamp(0, 6);
                let _ = ftoi(number(c, "obj_mesh_wf_subdiv_smooth_passes", 12.0)?).clamp(0, 24);
                let _ = number(c, "obj_mesh_wf_subdiv_smooth_lambda", 0.42)?;
                let _ = number(c, "obj_mesh_wf_subdiv_smooth_mu", -0.45)?;
                let _ = ftoi(number(c, "obj_mesh_wf_blend_colormap", 0.0)?).clamp(0, 1);
                let _ = number(c, "obj_mesh_wf_displ_amount", 0.0)?;
                let _ = ftoi(number(c, "obj_mesh_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                VariationKind::ObjMeshWf {
                    scale: [
                        number(c, "obj_mesh_wf_scale_x", 1.0)?,
                        number(c, "obj_mesh_wf_scale_y", 1.0)?,
                        number(c, "obj_mesh_wf_scale_z", 1.0)?,
                    ],
                    offset: [
                        number(c, "obj_mesh_wf_offset_x", 0.0)?,
                        number(c, "obj_mesh_wf_offset_y", 0.0)?,
                        number(c, "obj_mesh_wf_offset_z", 0.0)?,
                    ],
                }
            }
            "obj_mesh_primitive_wf" => {
                if let Some(raw) = c.attribute("obj_mesh_primitive_wf_colormap_filename") {
                    if !raw.is_empty() {
                        return Err(
                            "unsupported non-empty obj_mesh_primitive_wf_colormap_filename".into(),
                        );
                    }
                }
                if let Some(raw) = c.attribute("obj_mesh_primitive_wf_displ_map_filename") {
                    if !raw.is_empty() {
                        return Err(
                            "unsupported non-empty obj_mesh_primitive_wf_displ_map_filename".into(),
                        );
                    }
                }
                if let Some(raw) = c.attribute("obj_mesh_primitive_wf_primitive_reference") {
                    if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid obj_mesh_primitive_wf_primitive_reference hex".into());
                    }
                }
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let receive_only = ftoi(number(
                    c,
                    "obj_mesh_primitive_wf_receive_only_shadows",
                    0.0,
                )?)
                .clamp(0, 1);
                if receive_only != 0 {
                    return Err("unsupported obj_mesh_primitive_wf_receive_only_shadows".into());
                }
                let primitive = ftoi(number(c, "obj_mesh_primitive_wf_primitive", 0.0)?);
                let subdiv_level =
                    ftoi(number(c, "obj_mesh_primitive_wf_subdiv_level", 0.0)?).clamp(0, 6);
                let subdiv_smooth_passes = ftoi(number(
                    c,
                    "obj_mesh_primitive_wf_subdiv_smooth_passes",
                    12.0,
                )?)
                .clamp(0, 24);
                let subdiv_smooth_lambda =
                    number(c, "obj_mesh_primitive_wf_subdiv_smooth_lambda", 0.42)?;
                let subdiv_smooth_mu = number(c, "obj_mesh_primitive_wf_subdiv_smooth_mu", -0.45)?;
                let _ = ftoi(number(c, "obj_mesh_primitive_wf_blend_colormap", 0.0)?).clamp(0, 1);
                let _ = number(c, "obj_mesh_primitive_wf_displ_amount", 0.0)?;
                let _ = ftoi(number(c, "obj_mesh_primitive_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                if let Some(raw_faces) = crate::obj_mesh::primitive_raw_face_count(primitive)? {
                    if subdiv_level > 0 {
                        let factor = 1_usize << (2 * subdiv_level as u32);
                        if raw_faces
                            .checked_mul(factor)
                            .is_none_or(|n| n > crate::obj_mesh::MAX_SUBDIV_FACES)
                        {
                            return Err(
                                "unsupported obj_mesh_primitive_wf subdivided face budget".into()
                            );
                        }
                    }
                }
                VariationKind::ObjMeshPrimitiveWf {
                    primitive,
                    scale: [
                        number(c, "obj_mesh_primitive_wf_scale_x", 1.0)?,
                        number(c, "obj_mesh_primitive_wf_scale_y", 1.0)?,
                        number(c, "obj_mesh_primitive_wf_scale_z", 1.0)?,
                    ],
                    offset: [
                        number(c, "obj_mesh_primitive_wf_offset_x", 0.0)?,
                        number(c, "obj_mesh_primitive_wf_offset_y", 0.0)?,
                        number(c, "obj_mesh_primitive_wf_offset_z", 0.0)?,
                    ],
                    subdiv_level,
                    subdiv_smooth_passes,
                    subdiv_smooth_lambda,
                    subdiv_smooth_mu,
                }
            }
            "parplot2d_wf" => {
                let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                    let Some(raw) = c.attribute(attr_name) else {
                        return Ok(None);
                    };
                    if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!("invalid {attr_name} hex"));
                    }
                    Ok(Some(raw))
                };
                let decode_hex_formula = |raw: &str, attr_name: &str| -> Result<String, String> {
                    if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                        return Err("plot formula exceeds maximum length".into());
                    }
                    let mut out = Vec::with_capacity(raw.len() / 2);
                    for chunk in raw.as_bytes().as_chunks::<2>().0 {
                        let hex_val = |b: u8| match b {
                            b'0'..=b'9' => b - b'0',
                            b'a'..=b'f' => b - b'a' + 10,
                            b'A'..=b'F' => b - b'A' + 10,
                            _ => unreachable!(),
                        };
                        out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                    }
                    String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                };
                // AbstractFlameReader hex-decodes all resources before applying parameters,
                // without requiring UTF-8 for discarded or read-only resources.
                let xml_x_hex = validate_hex("parplot2d_wf_xformula")?;
                let xml_y_hex = validate_hex("parplot2d_wf_yformula")?;
                let xml_z_hex = validate_hex("parplot2d_wf_zformula")?;
                if let Some(cmap) = validate_hex("parplot2d_wf_colormap_filename")? {
                    if !cmap.is_empty() {
                        return Err("unsupported non-empty parplot2d_wf_colormap_filename".into());
                    }
                }
                if let Some(dmap) = validate_hex("parplot2d_wf_displ_map_filename")? {
                    if !dmap.is_empty() {
                        return Err("unsupported non-empty parplot2d_wf_displ_map_filename".into());
                    }
                }
                let _ = validate_hex("parplot2d_wf_preset_id_reference")?;
                if let Some(raw) = c.attribute("parplot2d_wf_use_preset") {
                    let _ = finite(raw, "parplot2d_wf_use_preset")?;
                }
                let opt_number = |name: &str| -> Result<Option<f64>, String> {
                    c.attribute(name).map(|raw| finite(raw, name)).transpose()
                };
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let preset_id = opt_number("parplot2d_wf_preset_id")?.map(ftoi);
                let xml_umin = opt_number("parplot2d_wf_umin")?;
                let xml_umax = opt_number("parplot2d_wf_umax")?;
                let xml_vmin = opt_number("parplot2d_wf_vmin")?;
                let xml_vmax = opt_number("parplot2d_wf_vmax")?;
                let xml_params = [
                    opt_number("parplot2d_wf_param_a")?,
                    opt_number("parplot2d_wf_param_b")?,
                    opt_number("parplot2d_wf_param_c")?,
                    opt_number("parplot2d_wf_param_d")?,
                    opt_number("parplot2d_wf_param_e")?,
                    opt_number("parplot2d_wf_param_f")?,
                ];
                let compile_or_zero = |src: &str| {
                    crate::formula::CompiledFormula::compile(
                        if src.is_empty() { "0.0" } else { src },
                        "u",
                        "v",
                    )
                };
                let (fx, fy, fz, mut umin, mut umax, mut vmin, mut vmax, params) = if let Some(
                    pid,
                ) =
                    preset_id.filter(|&id| id >= 0)
                {
                    // setParameter("preset_id") runs after resources and resets formulas,
                    // bounds, and params to the preset before later XML params override.
                    let preset = crate::formula::parplot2d_preset(pid);
                    let fx = compile_or_zero(preset.xformula)?;
                    let fy = compile_or_zero(preset.yformula)?;
                    let fz = compile_or_zero(preset.zformula)?;
                    let mut params = preset.params;
                    for (dst, src) in params.iter_mut().zip(xml_params) {
                        if let Some(v) = src {
                            *dst = v;
                        }
                    }
                    (
                        fx,
                        fy,
                        fz,
                        xml_umin.unwrap_or(preset.umin),
                        xml_umax.unwrap_or(preset.umax),
                        xml_vmin.unwrap_or(preset.vmin),
                        xml_vmax.unwrap_or(preset.vmax),
                        params,
                    )
                } else {
                    // Without preset_id >= 0, JWildfire's constructor seeds a random preset;
                    // require explicit formulas, bounds, and any referenced param_a..f.
                    let (Some(hx), Some(hy), Some(hz)) = (xml_x_hex, xml_y_hex, xml_z_hex) else {
                        return Err(
                            "parplot2d_wf without preset_id requires explicit formulas".into()
                        );
                    };
                    let (Some(umin), Some(umax), Some(vmin), Some(vmax)) =
                        (xml_umin, xml_umax, xml_vmin, xml_vmax)
                    else {
                        return Err(
                            "parplot2d_wf without preset_id requires explicit u/v bounds".into(),
                        );
                    };
                    let sx = decode_hex_formula(hx, "parplot2d_wf_xformula")?;
                    let sy = decode_hex_formula(hy, "parplot2d_wf_yformula")?;
                    let sz = decode_hex_formula(hz, "parplot2d_wf_zformula")?;
                    let fx = compile_or_zero(&sx)?;
                    let fy = compile_or_zero(&sy)?;
                    let fz = compile_or_zero(&sz)?;
                    let used = fx.used_params | fy.used_params | fz.used_params;
                    let mut params = [0.0; 6];
                    for (i, dst) in params.iter_mut().enumerate() {
                        if let Some(v) = xml_params[i] {
                            *dst = v;
                        } else if (used & (1 << i)) != 0 {
                            return Err(
                                        "parplot2d_wf without preset_id requires explicit referenced params"
                                            .into(),
                                    );
                        }
                    }
                    (fx, fy, fz, umin, umax, vmin, vmax, params)
                };
                if umin > umax {
                    std::mem::swap(&mut umin, &mut umax);
                }
                if vmin > vmax {
                    std::mem::swap(&mut vmin, &mut vmax);
                }
                let direct_color = ftoi(number(c, "parplot2d_wf_direct_color", 1.0)?);
                let color_mode = ftoi(number(c, "parplot2d_wf_color_mode", 3.0)?);
                let solid = ftoi(number(c, "parplot2d_wf_solid", 1.0)?);
                let _ = ftoi(number(c, "parplot2d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                let _ = number(c, "parplot2d_wf_displ_amount", 0.0)?;
                let _ = ftoi(number(c, "parplot2d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                let x_formula = plot_formulas.len();
                plot_formulas.push(fx);
                let y_formula = plot_formulas.len();
                plot_formulas.push(fy);
                let z_formula = plot_formulas.len();
                plot_formulas.push(fz);
                VariationKind::ParPlot2dWf {
                    x_formula,
                    y_formula,
                    z_formula,
                    umin,
                    du: umax - umin,
                    vmin,
                    dv: vmax - vmin,
                    params,
                    direct_color,
                    color_mode,
                    solid,
                }
            }
            "polarplot3d_wf" => {
                let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                    let Some(raw) = c.attribute(attr_name) else {
                        return Ok(None);
                    };
                    if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!("invalid {attr_name} hex"));
                    }
                    Ok(Some(raw))
                };
                let decode_hex_formula = |raw: &str, attr_name: &str| -> Result<String, String> {
                    if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                        return Err("plot formula exceeds maximum length".into());
                    }
                    let mut out = Vec::with_capacity(raw.len() / 2);
                    for chunk in raw.as_bytes().as_chunks::<2>().0 {
                        let hex_val = |b: u8| match b {
                            b'0'..=b'9' => b - b'0',
                            b'a'..=b'f' => b - b'a' + 10,
                            b'A'..=b'F' => b - b'A' + 10,
                            _ => unreachable!(),
                        };
                        out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                    }
                    String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                };
                let xml_formula_hex = validate_hex("polarplot3d_wf_formula")?;
                if let Some(cmap) = validate_hex("polarplot3d_wf_colormap_filename")? {
                    if !cmap.is_empty() {
                        return Err("unsupported non-empty polarplot3d_wf_colormap_filename".into());
                    }
                }
                if let Some(dmap) = validate_hex("polarplot3d_wf_displ_map_filename")? {
                    if !dmap.is_empty() {
                        return Err(
                            "unsupported non-empty polarplot3d_wf_displ_map_filename".into()
                        );
                    }
                }
                let opt_number = |name: &str| -> Result<Option<f64>, String> {
                    c.attribute(name).map(|raw| finite(raw, name)).transpose()
                };
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let preset_id = opt_number("polarplot3d_wf_preset_id")?.map(ftoi);
                let xml_tmin = opt_number("polarplot3d_wf_tmin")?;
                let xml_tmax = opt_number("polarplot3d_wf_tmax")?;
                let xml_umin = opt_number("polarplot3d_wf_umin")?;
                let xml_umax = opt_number("polarplot3d_wf_umax")?;
                let xml_cyl = opt_number("polarplot3d_wf_cylindrical")?.map(ftoi);
                let xml_params = [
                    opt_number("polarplot3d_wf_param_a")?,
                    opt_number("polarplot3d_wf_param_b")?,
                    opt_number("polarplot3d_wf_param_c")?,
                    opt_number("polarplot3d_wf_param_d")?,
                    opt_number("polarplot3d_wf_param_e")?,
                    opt_number("polarplot3d_wf_param_f")?,
                ];
                let (compiled, mut tmin, mut tmax, mut umin, mut umax, cylindrical, params) =
                    if let Some(pid) = preset_id.filter(|&id| id >= 0) {
                        let preset = crate::formula::polarplot3d_preset(pid);
                        let compiled = if preset.formula.is_empty() {
                            None
                        } else {
                            Some(crate::formula::CompiledFormula::compile(
                                preset.formula,
                                "t",
                                "u",
                            )?)
                        };
                        let mut params = preset.params;
                        for (dst, src) in params.iter_mut().zip(xml_params) {
                            if let Some(v) = src {
                                *dst = v;
                            }
                        }
                        (
                            compiled,
                            xml_tmin.unwrap_or(preset.tmin),
                            xml_tmax.unwrap_or(preset.tmax),
                            xml_umin.unwrap_or(preset.umin),
                            xml_umax.unwrap_or(preset.umax),
                            xml_cyl.unwrap_or(preset.cylindrical),
                            params,
                        )
                    } else {
                        let Some(hf) = xml_formula_hex else {
                            return Err(
                                "polarplot3d_wf without preset_id requires explicit formula".into(),
                            );
                        };
                        let (Some(tmin), Some(tmax), Some(umin), Some(umax), Some(cyl)) =
                            (xml_tmin, xml_tmax, xml_umin, xml_umax, xml_cyl)
                        else {
                            return Err(
                                    "polarplot3d_wf without preset_id requires explicit bounds and cylindrical"
                                        .into(),
                                );
                        };
                        let src = decode_hex_formula(hf, "polarplot3d_wf_formula")?;
                        let compiled = if src.is_empty() {
                            None
                        } else {
                            Some(crate::formula::CompiledFormula::compile(&src, "t", "u")?)
                        };
                        let used = compiled.as_ref().map_or(0, |f| f.used_params);
                        let mut params = [0.0; 6];
                        for (i, dst) in params.iter_mut().enumerate() {
                            if let Some(v) = xml_params[i] {
                                *dst = v;
                            } else if (used & (1 << i)) != 0 {
                                return Err(
                                        "polarplot3d_wf without preset_id requires explicit referenced params"
                                            .into(),
                                    );
                            }
                        }
                        (compiled, tmin, tmax, umin, umax, cyl, params)
                    };
                let mut rmin = number(c, "polarplot3d_wf_rmin", -2.0)?;
                let mut rmax = number(c, "polarplot3d_wf_rmax", 2.0)?;
                if tmin > tmax {
                    std::mem::swap(&mut tmin, &mut tmax);
                }
                if umin > umax {
                    std::mem::swap(&mut umin, &mut umax);
                }
                if rmin > rmax {
                    std::mem::swap(&mut rmin, &mut rmax);
                }
                let direct_color = ftoi(number(c, "polarplot3d_wf_direct_color", 1.0)?);
                let color_mode = ftoi(number(c, "polarplot3d_wf_color_mode", 2.0)?);
                let _ = ftoi(number(c, "polarplot3d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                let _ = number(c, "polarplot3d_wf_displ_amount", 0.0)?;
                let _ = ftoi(number(c, "polarplot3d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                let formula = compiled.map(|f| {
                    let idx = plot_formulas.len();
                    plot_formulas.push(f);
                    idx
                });
                VariationKind::PolarPlot3dWf {
                    formula,
                    tmin,
                    dt: tmax - tmin,
                    umin,
                    du: umax - umin,
                    rmin,
                    dr: rmax - rmin,
                    cylindrical,
                    params,
                    direct_color,
                    color_mode,
                }
            }
            "yplot3d_wf" => {
                let validate_hex = |attr_name: &str| -> Result<Option<&str>, String> {
                    let Some(raw) = c.attribute(attr_name) else {
                        return Ok(None);
                    };
                    if raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(format!("invalid {attr_name} hex"));
                    }
                    Ok(Some(raw))
                };
                let decode_hex_formula = |raw: &str, attr_name: &str| -> Result<String, String> {
                    if raw.len() / 2 > crate::formula::MAX_FORMULA_BYTES {
                        return Err("plot formula exceeds maximum length".into());
                    }
                    let mut out = Vec::with_capacity(raw.len() / 2);
                    for chunk in raw.as_bytes().as_chunks::<2>().0 {
                        let hex_val = |b: u8| match b {
                            b'0'..=b'9' => b - b'0',
                            b'a'..=b'f' => b - b'a' + 10,
                            b'A'..=b'F' => b - b'A' + 10,
                            _ => unreachable!(),
                        };
                        out.push((hex_val(chunk[0]) << 4) | hex_val(chunk[1]));
                    }
                    String::from_utf8(out).map_err(|_| format!("non-UTF-8 {attr_name}"))
                };
                let xml_formula_hex = validate_hex("yplot3d_wf_formula")?;
                if let Some(cmap) = validate_hex("yplot3d_wf_colormap_filename")? {
                    if !cmap.is_empty() {
                        return Err("unsupported non-empty yplot3d_wf_colormap_filename".into());
                    }
                }
                if let Some(dmap) = validate_hex("yplot3d_wf_displ_map_filename")? {
                    if !dmap.is_empty() {
                        return Err("unsupported non-empty yplot3d_wf_displ_map_filename".into());
                    }
                }
                let _ = validate_hex("yplot3d_wf_preset_id_reference")?;
                let opt_number = |name: &str| -> Result<Option<f64>, String> {
                    c.attribute(name).map(|raw| finite(raw, name)).transpose()
                };
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let preset_id = opt_number("yplot3d_wf_preset_id")?.map(ftoi);
                let xml_xmin = opt_number("yplot3d_wf_xmin")?;
                let xml_xmax = opt_number("yplot3d_wf_xmax")?;
                let xml_ymin = opt_number("yplot3d_wf_ymin")?;
                let xml_ymax = opt_number("yplot3d_wf_ymax")?;
                let xml_params = [
                    opt_number("yplot3d_wf_param_a")?,
                    opt_number("yplot3d_wf_param_b")?,
                    opt_number("yplot3d_wf_param_c")?,
                    opt_number("yplot3d_wf_param_d")?,
                    opt_number("yplot3d_wf_param_e")?,
                    opt_number("yplot3d_wf_param_f")?,
                ];
                let (compiled, mut xmin, mut xmax, mut ymin, mut ymax, params) = if let Some(pid) =
                    preset_id.filter(|&id| id >= 0)
                {
                    let preset = crate::formula::yplot3d_preset(pid);
                    let compiled = if preset.formula.is_empty() {
                        None
                    } else {
                        Some(crate::formula::CompiledFormula::compile(
                            preset.formula,
                            "x",
                            "z",
                        )?)
                    };
                    let mut params = preset.params;
                    for (dst, src) in params.iter_mut().zip(xml_params) {
                        if let Some(v) = src {
                            *dst = v;
                        }
                    }
                    (
                        compiled,
                        xml_xmin.unwrap_or(preset.xmin),
                        xml_xmax.unwrap_or(preset.xmax),
                        xml_ymin.unwrap_or(preset.ymin),
                        xml_ymax.unwrap_or(preset.ymax),
                        params,
                    )
                } else {
                    let Some(hf) = xml_formula_hex else {
                        return Err("yplot3d_wf without preset_id requires explicit formula".into());
                    };
                    let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) =
                        (xml_xmin, xml_xmax, xml_ymin, xml_ymax)
                    else {
                        return Err(
                            "yplot3d_wf without preset_id requires explicit x/y bounds".into()
                        );
                    };
                    let src = decode_hex_formula(hf, "yplot3d_wf_formula")?;
                    let compiled = if src.is_empty() {
                        None
                    } else {
                        Some(crate::formula::CompiledFormula::compile(&src, "x", "z")?)
                    };
                    let used = compiled.as_ref().map_or(0, |f| f.used_params);
                    let mut params = [0.0; 6];
                    for (i, dst) in params.iter_mut().enumerate() {
                        if let Some(v) = xml_params[i] {
                            *dst = v;
                        } else if (used & (1 << i)) != 0 {
                            return Err(
                                "yplot3d_wf without preset_id requires explicit referenced params"
                                    .into(),
                            );
                        }
                    }
                    (compiled, xmin, xmax, ymin, ymax, params)
                };
                let mut zmin = number(c, "yplot3d_wf_zmin", -2.0)?;
                let mut zmax = number(c, "yplot3d_wf_zmax", 2.0)?;
                if xmin > xmax {
                    std::mem::swap(&mut xmin, &mut xmax);
                }
                if ymin > ymax {
                    std::mem::swap(&mut ymin, &mut ymax);
                }
                if zmin > zmax {
                    std::mem::swap(&mut zmin, &mut zmax);
                }
                let direct_color = ftoi(number(c, "yplot3d_wf_direct_color", 1.0)?);
                let color_mode = ftoi(number(c, "yplot3d_wf_color_mode", 3.0)?);
                let _ = ftoi(number(c, "yplot3d_wf_blend_colormap", 0.0)?).clamp(0, 1);
                let _ = number(c, "yplot3d_wf_displ_amount", 0.0)?;
                let _ = ftoi(number(c, "yplot3d_wf_blend_displ_map", 0.0)?).clamp(0, 1);
                let formula = compiled.map(|f| {
                    let idx = plot_formulas.len();
                    plot_formulas.push(f);
                    idx
                });
                VariationKind::YPlot3dWf {
                    formula,
                    xmin,
                    dx: xmax - xmin,
                    ymin,
                    dy: ymax - ymin,
                    zmin,
                    dz: zmax - zmin,
                    params,
                    direct_color,
                    color_mode,
                }
            }
            "inversion" => {
                let param = |name, default| number(c, &format!("inversion_{name}"), default);
                let shape_raw = param("shape", 0.0)?;
                let shape_i = shape_raw as i32;
                let shape_id = match shape_i {
                    0..=6 if f64::from(shape_i) == shape_raw => shape_i as u8,
                    _ => return Err("unsupported inversion shape (expected 0..=6)".into()),
                };
                let imode_raw = param("imode", 0.0)?;
                let imode_i = imode_raw as i32;
                let imode = match imode_i {
                    0..=2 if f64::from(imode_i) == imode_raw => imode_i as u8,
                    _ => return Err("unsupported inversion_imode".into()),
                };
                let hide_uninverted = param("hide_uninverted", 0.0)? == 1.0;
                let ring_mode_raw = param("ring_mode", 0.0)?;
                let ring_mode_i = ring_mode_raw as i32;
                let ring_mode = match ring_mode_i {
                    0..=2 if f64::from(ring_mode_i) == ring_mode_raw => ring_mode_i as u8,
                    _ => return Err("unsupported inversion_ring_mode".into()),
                };
                let ring_scale = param("ring_scale", 1.0)?;
                let pnorm_point = param("pnorm_point", 2.0)?;
                let pnorm_shape = param("pnorm_shape", 2.0)?;
                let pnorm_pmod = param("pnorm_pmod", 1.0)?;
                let pnorm_smod = param("pnorm_smod", 1.0)?;
                let draw_shape = param("draw_shape", 0.0)?;
                let shape_thickness = param("shape_thickness", 0.0)?;
                let passthrough = param("passthrough", 0.0)?;
                let _ = param("guides_enabled", 1.0)?;
                let color_measure_raw = param("color_measure", 0.0)?;
                let color_measure_i = color_measure_raw as i32;
                let color_measure = match color_measure_i {
                    0..=4 if f64::from(color_measure_i) == color_measure_raw => {
                        color_measure_i as u8
                    }
                    _ => return Err("unsupported inversion_color_measure".into()),
                };
                let color_gradient_i = param("color_gradient", 1.0)? as i32;
                let color_gradient = if color_gradient_i == 2 { 2 } else { 1 };
                let color_low_thresh = param("color_low_threshold", 0.0)?;
                let color_high_thresh = param("color_high_threshold", 1.0)?;
                let generalized = shape_id < 4
                    || (shape_id == 4 && pnorm_shape != 2.0)
                    || imode != 0
                    || hide_uninverted
                    || ring_mode != 0
                    || pnorm_point != 2.0
                    || pnorm_pmod != 1.0
                    || pnorm_smod != 1.0
                    || draw_shape != 0.0
                    || passthrough != 0.0
                    || color_measure != 0;
                if generalized && !is_canonical_tag() {
                    return Err("inversion requires canonical double-quoted attributes".into());
                }
                let scale = param("scale", 1.0)?;
                let (ring_rmin, ring_rmax) = if ring_scale <= scale {
                    let rmin = ring_scale * scale;
                    (rmin, (scale * scale) / rmin)
                } else {
                    let rmax = ring_scale * scale;
                    ((scale * scale) / rmax, rmax)
                };
                let a = param("a", 1.0)?;
                let b = param("b", 1.0)?;
                let offset = param("c", 0.0)?;
                if shape_id == 4 {
                    let k = a / b;
                    let single_ray = if k.fract() == 0.0 {
                        k % 2.0 == 0.0 || offset != 0.0
                    } else {
                        a.fract() != 0.0 || b.fract() != 0.0
                    };
                    if !k.is_finite() || !single_ray {
                        return Err("unsupported Rhodonea period or p-norm".into());
                    }
                }
                VariationKind::Inversion(Inversion {
                    shape_id,
                    scale,
                    rotation: param("rotation", 0.0)? * std::f64::consts::PI,
                    shape: [
                        a,
                        b,
                        offset,
                        param("d", 0.0)?,
                        param("e", 0.0)?,
                        param("f", 0.0)?,
                    ],
                    imode,
                    hide_uninverted,
                    ring_mode,
                    ring_scale,
                    ring_rmin,
                    ring_rmax,
                    pnorm_point,
                    pnorm_shape,
                    pnorm_pmod,
                    pnorm_smod,
                    draw_shape,
                    shape_thickness,
                    passthrough,
                    color_measure,
                    color_gradient,
                    color_low_thresh,
                    color_high_thresh,
                })
            }
            "post_smartcrop" => {
                if !is_canonical_tag() {
                    return Err("post_smartcrop requires canonical double-quoted attributes".into());
                }
                let sc_num = |param: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("post_smartcrop_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    let alt = format!("post_scrop_{param}");
                    if let Some(raw) = elem.attribute(alt.as_str()) {
                        return finite(raw, &alt);
                    }
                    Ok(default)
                };
                let power = sc_num("power", 4.0)?;
                let radius = sc_num("radius", 1.0)?;
                let roundstr = sc_num("roundstr", 0.0)?;
                let roundwidth = sc_num("roundwidth", 1.0)?;
                let distortion = sc_num("distortion", 1.0)?;
                let edge = sc_num("edge", 0.0)?;
                let scatter = sc_num("scatter", 0.0)?;
                let offset = sc_num("offset", 0.0)?;
                let cropmode = ftoi(sc_num("cropmode", 1.0)?).clamp(0, 2);
                let static_mode = ftoi(sc_num("static", 2.0)?).clamp(-1, 2);
                let mode = (power > 0.0) == (radius > 0.0);
                let workradius = radius.abs();
                let mut workpower = power.abs();
                let (radial, alpha, roundcoeff) = if workpower < 2.0 {
                    workpower *= std::f64::consts::PI;
                    (true, 0.0, 0.0)
                } else {
                    let alpha = std::f64::consts::TAU / workpower;
                    let roundcoeff = roundstr / crate::fast_sin::sin(alpha / 2.0) / workpower * 2.0;
                    (false, alpha, roundcoeff)
                };
                if !workradius.is_finite()
                    || !workpower.is_finite()
                    || !alpha.is_finite()
                    || !roundcoeff.is_finite()
                {
                    return Err("post_smartcrop derived parameters must be finite".into());
                }
                VariationKind::PostSmartCrop(PostSmartCrop {
                    mode,
                    radial,
                    workradius,
                    workpower,
                    alpha,
                    roundcoeff,
                    roundstr,
                    roundwidth,
                    distortion,
                    edge,
                    scatter,
                    offset,
                    cropmode,
                    static_mode,
                })
            }
            "post_point_crop" => VariationKind::PostPointCrop {
                offset: [
                    number(c, "post_point_crop_x_offset", 0.0)?,
                    number(c, "post_point_crop_y_offset", 0.0)?,
                    number(c, "post_point_crop_z_offset", 0.0)?,
                ],
                width: [
                    number(c, "post_point_crop_x_width", 0.0)?,
                    number(c, "post_point_crop_y_width", 0.0)?,
                    number(c, "post_point_crop_z_width", 0.0)?,
                ],
                hide: number(c, "post_point_crop_point_hide_enable", 1.0)? >= 1.0,
                restore: number(c, "post_point_crop_point_crop_enable", 1.0)? >= 1.0,
            },
            "post_circlecrop" => {
                let zero = number(c, "post_circlecrop_zero", 1.0)?;
                VariationKind::PostCircleCrop {
                    center: [
                        number(c, "post_circlecrop_x", 0.0)?,
                        number(c, "post_circlecrop_y", 0.0)?,
                    ],
                    radius: number(c, "post_circlecrop_radius", 1.0)?,
                    scatter: number(c, "post_circlecrop_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                    hide: (zero.abs() + 0.5).copysign(zero) as i32 == 1,
                }
            }
            "post_mirror_wf" => {
                let axis = |key| {
                    number(
                        c,
                        key,
                        if key == "post_mirror_wf_xaxis" {
                            1.0
                        } else {
                            0.0
                        },
                    )
                    .map(|v| ftoi(v) > 0)
                };
                VariationKind::PostMirror {
                    axis: [
                        axis("post_mirror_wf_xaxis")?,
                        axis("post_mirror_wf_yaxis")?,
                        axis("post_mirror_wf_zaxis")?,
                    ],
                    shift: [
                        number(c, "post_mirror_wf_xshift", 0.0)?,
                        number(c, "post_mirror_wf_yshift", 0.0)?,
                        number(c, "post_mirror_wf_zshift", 0.0)?,
                    ],
                    scale: [
                        number(c, "post_mirror_wf_xscale", 1.0)?,
                        number(c, "post_mirror_wf_yscale", 1.0)?,
                    ],
                    color_shift: [
                        number(c, "post_mirror_wf_xcolorshift", 0.0)?,
                        number(c, "post_mirror_wf_ycolorshift", 0.0)?,
                        number(c, "post_mirror_wf_zcolorshift", 0.0)?,
                    ],
                }
            }
            "waveblur_wf" => {
                let integer = |key, default| -> Result<i32, String> {
                    let raw = number(c, key, default)?;
                    Ok((raw.abs() + 0.5).copysign(raw) as i32)
                };
                VariationKind::WaveBlur {
                    count: integer("waveblur_wf_count", 5.0)?.max(1),
                    phase: number(c, "waveblur_wf_phase", 0.0)?,
                    amplitude_z: number(c, "waveblur_wf_amplitude_z", 0.5)?,
                    damping_z: number(c, "waveblur_wf_damping_z", 0.0)?.max(0.0),
                    direct_color: integer("waveblur_wf_direct_color", 0.0)? > 0,
                    color_scale: number(c, "waveblur_wf_color_scale", 0.5)?,
                    color_offset: number(c, "waveblur_wf_color_offset", 0.0)?,
                }
            }
            "dc_carpet" => VariationKind::DcCarpet {
                origin: number(c, "dc_carpet_origin", 1.0)?,
            },
            "dc_cylinder2" => VariationKind::DcCylinder2 {
                offset: number(c, "dc_cylinder2_offset", 0.0)?,
                angle: number(c, "dc_cylinder2_angle", 0.0)?,
                scale: number(c, "dc_cylinder2_scale", 0.5)?,
                x: number(c, "dc_cylinder2_x", 0.125)?,
                y: number(c, "dc_cylinder2_y", 0.125)?,
                blur: number(c, "dc_cylinder2_blur", 1.0)?,
            },
            "waves2_radial" => VariationKind::Waves2Radial {
                scales: [
                    number(c, "waves2_radial_w2r_scalex", 0.1)?,
                    number(c, "waves2_radial_w2r_scaley", 0.1)?,
                ],
                frequencies: [
                    number(c, "waves2_radial_w2r_freqx", 7.0)?,
                    number(c, "waves2_radial_w2r_freqy", 13.0)?,
                ],
                inner: number(c, "waves2_radial_w2r_null", 2.0)?,
                outer: number(c, "waves2_radial_w2r_distance", 10.0)?,
            },
            "waves22" => VariationKind::Waves22(read_waves22(c)?),
            "ztranslate" => VariationKind::ZTranslate,
            "pre_blur3D" => VariationKind::PreBlur3D,
            "waves2_3D" => VariationKind::Waves23D {
                freq: number(c, "waves2_3D_freq", 2.0)?,
                scale: number(c, "waves2_3D_scale", 1.0)?,
            },
            "spherical3D_wf" => {
                let raw_invert = number(c, "spherical3D_wf_invert", 0.0)?;
                let invert = ((raw_invert.abs() + 0.5).copysign(raw_invert) as i32) != 0;
                let exponent = number(c, "spherical3D_wf_exponent", 2.0)?;
                VariationKind::Spherical3DWf {
                    invert,
                    exponent,
                    regular_form: (exponent - 2.0).abs() < 1.0e-8,
                }
            }
            "waves3_wf" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let dampx = number(c, "waves3_wf_dampx", 0.0)?;
                let dampy = number(c, "waves3_wf_dampy", 0.0)?;
                VariationKind::Waves3Wf(Waves3Wf {
                    scalex: number(c, "waves3_wf_scalex", 0.25)?,
                    scaley: number(c, "waves3_wf_scaley", 0.5)?,
                    freqx: number(c, "waves3_wf_freqx", std::f64::consts::FRAC_PI_2)?,
                    freqy: number(c, "waves3_wf_freqy", std::f64::consts::FRAC_PI_4)?,
                    use_cos_x: ftoi(number(c, "waves3_wf_use_cos_x", 1.0)?) == 1,
                    use_cos_y: ftoi(number(c, "waves3_wf_use_cos_y", 0.0)?) == 1,
                    damping_x: if dampx.abs() < 1.0e-8 {
                        1.0
                    } else {
                        crate::fast_ejulia::exp(dampx)
                    },
                    damping_y: if dampy.abs() < 1.0e-8 {
                        1.0
                    } else {
                        crate::fast_ejulia::exp(dampy)
                    },
                })
            }
            "post_curl3D" => VariationKind::NativePostCurl3D {
                cx: number(c, "post_curl3D_cx", 0.0)?,
                cy: number(c, "post_curl3D_cy", 0.0)?,
                cz: number(c, "post_curl3D_cz", 0.0)?,
            },
            "subflame_wf" => {
                if let Some(raw_fn) = c.attribute("subflame_wf_flame_filename") {
                    if !raw_fn.len().is_multiple_of(2)
                        || !raw_fn.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err("invalid subflame_wf_flame_filename hex".into());
                    }
                    if !raw_fn.is_empty() {
                        return Err("unsupported non-empty subflame_wf_flame_filename".into());
                    }
                }
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let seq = ftoi(number(c, "subflame_wf_flame_is_sequence", 0.0)?).clamp(0, 2);
                if seq != 0 {
                    return Err("unsupported subflame_wf_flame_is_sequence mode".into());
                }
                let _ = ftoi(number(c, "subflame_wf_flame_sequence_start", 1.0)?);
                let _ = ftoi(number(c, "subflame_wf_flame_sequence_end", 0.0)?);
                let _ = ftoi(number(c, "subflame_wf_flame_sequence_repeat", 1.0)?);
                let _ = ftoi(number(c, "subflame_wf_flame_sequence_digits", 4.0)?);
                let _ = number(c, "subflame_wf_use_colors", 0.0)?;
                let color_mode =
                    ftoi(number(c, "subflame_wf_color_mode", -1.0)?).clamp(-2, 4) as i8;
                let raw_flame = c
                    .attribute("subflame_wf_flame")
                    .ok_or("subflame_wf requires non-empty inline subflame_wf_flame XML")?;
                let sub_plan = parse_subflame_xml(raw_flame, budget)?;
                let plan = subflames.len();
                subflames.push(sub_plan);
                let angle = number(c, "subflame_wf_angle", 0.0)?;
                let rad = angle * std::f64::consts::PI / 180.0;
                VariationKind::SubFlameWf {
                    plan,
                    scale: number(c, "subflame_wf_scale", 1.0)?,
                    cosa: crate::fast_sin::cos(rad),
                    sina: crate::fast_sin::sin(rad),
                    offset: [
                        number(c, "subflame_wf_offset_x", 0.0)?,
                        number(c, "subflame_wf_offset_y", 0.0)?,
                        number(c, "subflame_wf_offset_z", 0.0)?,
                    ],
                    colorscale_z: number(c, "subflame_wf_colorscale_z", 0.0)?,
                    color_mode,
                }
            }
            "linear" => VariationKind::Linear,
            "crackle" => VariationKind::Crackle {
                cellsize: number(c, "crackle_cellsize", 1.0)?,
                power: number(c, "crackle_power", 0.2)?,
                distort: number(c, "crackle_distort", 0.0)?,
                scale: number(c, "crackle_scale", 1.0)?,
                z: number(c, "crackle_z", 0.0)?,
            },
            "bwrands" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let cellsize = number(c, "bwrands_cellsize", 1.0)?;
                let space = number(c, "bwrands_space", 0.0)?;
                let gain = number(c, "bwrands_gain", 1.25)?;
                let inner_twist = number(c, "bwrands_inner_twist", 0.0)?;
                let outer_twist = number(c, "bwrands_outer_twist", 0.0)?;
                let seed = ftoi(number(c, "bwrands_seed", 3210.0)?);
                let rrot = number(c, "bwrands_rrot", 1.0)?.clamp(0.0, 1.0);
                let rmin = number(c, "bwrands_rmin", 0.25)?.clamp(0.0, 1.0);
                let loonie_chance = number(c, "bwrands_loonie_chance", 0.5)?.clamp(0.0, 1.0);
                let petals_chance = number(c, "bwrands_petals_chance", 0.5)?.clamp(0.0, 1.0);
                let minpetals = ftoi(number(c, "bwrands_minpetals", 3.0)?).clamp(1, 1000);
                let maxpetals = ftoi(number(c, "bwrands_maxpetals", 20.0)?).clamp(1, 1000);
                let radius = 0.5 * (cellsize / (1.0 + space * space));
                let g2 = gain * gain / radius + 1.0e-6;
                let mut max_bubble = g2 * radius;
                if max_bubble > 2.0 {
                    max_bubble = 1.0;
                } else {
                    max_bubble *= 1.0 / ((max_bubble * max_bubble) / 4.0 + 1.0);
                }
                let r2 = radius * radius;
                let rfactor = radius / max_bubble;
                let petx = minpetals.min(maxpetals);
                let pety = (maxpetals - minpetals).abs();
                VariationKind::BWRands(BWRands {
                    cellsize,
                    inner_twist,
                    outer_twist,
                    seed,
                    rrot,
                    rmin,
                    loonie_chance,
                    petals_chance,
                    g2,
                    r2,
                    rfactor,
                    petx,
                    pety,
                })
            }
            "juliascope" => {
                let raw = finite(&required(c, "juliascope_power")?, "juliascope_power")?;
                if raw.abs() >= 2_147_483_647.5 {
                    return Err("juliascope_power out of i32 range".into());
                }
                let power = (raw + 0.5).floor() as i32;
                if power == 0 || power == i32::MIN {
                    return Err(
                            "juliascope_power must round to a nonzero power with representable absolute value"
                                .into(),
                        );
                }
                let dist = number(c, "juliascope_dist", 1.0)?;
                VariationKind::JuliaScope {
                    power,
                    abs_power: power.abs(),
                    c_power: dist / f64::from(power) * 0.5,
                }
            }
            "voron" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                VariationKind::Voron {
                    k: number(c, "voron_k", 0.99)?,
                    step: number(c, "voron_step", 0.25)?,
                    num: ftoi(number(c, "voron_num", 1.0)?).clamp(1, 25),
                    xseed: ftoi(number(c, "voron_xseed", 3.0)?).max(1),
                    yseed: ftoi(number(c, "voron_yseed", 7.0)?).max(1),
                }
            }
            "dc_cube" => VariationKind::DcCube {
                colors: [
                    number(c, "dc_cube_c1", 0.1)?.clamp(0.0, 1.0),
                    number(c, "dc_cube_c2", 0.2)?.clamp(0.0, 1.0),
                    number(c, "dc_cube_c3", 0.3)?.clamp(0.0, 1.0),
                    number(c, "dc_cube_c4", 0.4)?.clamp(0.0, 1.0),
                    number(c, "dc_cube_c5", 0.5)?.clamp(0.0, 1.0),
                    number(c, "dc_cube_c6", 0.6)?.clamp(0.0, 1.0),
                ],
                scale: [
                    number(c, "dc_cube_x", 1.0)?,
                    number(c, "dc_cube_y", 1.0)?,
                    number(c, "dc_cube_z", 1.0)?,
                ],
            },
            "split" => VariationKind::Split {
                xsize: number(c, "split_xsize", 0.40)?,
                ysize: number(c, "split_ysize", 0.60)?,
            },
            "hypertile3D1" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                let p = ftoi(number(c, "hypertile3D1_p", 3.0)?).clamp(3, i32::MAX);
                let q = ftoi(number(c, "hypertile3D1_q", 7.0)?).clamp(3, i32::MAX);
                let pa = 2.0 * std::f64::consts::PI / f64::from(p);
                let qa = 2.0 * std::f64::consts::PI / f64::from(q);
                let r0 = -(crate::fast_sin::cos(pa) - 1.0)
                    / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                let r = if r0 > 0.0 {
                    1.0 / crate::fast_sqrt::sqrt(1.0 + r0)
                } else {
                    1.0
                };
                let c2 = r * r;
                VariationKind::Hypertile3D1 {
                    pa,
                    r,
                    c2,
                    s2z: 1.0 - c2,
                }
            }
            "bubble2" => VariationKind::Bubble2 {
                x: number(c, "bubble2_x", 1.0)?,
                y: number(c, "bubble2_y", 1.0)?,
                z: number(c, "bubble2_z", 0.0)?,
            },
            "pre_wave3D_wf" => {
                let ftoi = |raw: f64| (raw.abs() + 0.5).copysign(raw) as i32;
                VariationKind::PreWave3DWf {
                    axis: ftoi(number(c, "pre_wave3D_wf_axis", 2.0)?).clamp(0, 3) as u8,
                    wavelen: number(c, "pre_wave3D_wf_wavelen", 0.5)?,
                    phase: number(c, "pre_wave3D_wf_phase", 0.0)?,
                    damping: number(c, "pre_wave3D_wf_damping", 0.01)?,
                    centre: [
                        number(c, "pre_wave3D_wf_centre_x", 0.0)?,
                        number(c, "pre_wave3D_wf_centre_y", 0.0)?,
                        number(c, "pre_wave3D_wf_centre_z", 0.0)?,
                    ],
                }
            }
            "curl_sp" => {
                let pow_raw = number(c, "curl_sp_pow", 1.0)?;
                let c1 = number(c, "curl_sp_c1", -0.01)?;
                let c2 = number(c, "curl_sp_c2", 0.03)?;
                let sx = number(c, "curl_sp_sx", 0.0)?;
                let sy = number(c, "curl_sp_sy", 0.0)?;
                let dc = number(c, "curl_sp_dc", 0.0)?;
                let power = if pow_raw == 0.0 { 1.0e-300 } else { pow_raw };
                VariationKind::CurlSp {
                    power,
                    power_inv: 1.0 / power,
                    c1,
                    c2,
                    c2_x2: 2.0 * c2,
                    sx,
                    sy,
                    dc_adjust: 0.1 * dc,
                }
            }
            "post_zscale_wf" => VariationKind::ZScaleWf {
                ztranslate: number(c, "post_zscale_wf_ztranslate", 0.0)?,
            },
            "dc_carpet3D" => VariationKind::DcCarpet3D(DcCarpet3D {
                h: 0.1 * number(c, "dc_carpet3D_origin", 0.5)?,
                color_a: number(c, "dc_carpet3D_color_a", 0.5)?,
                color_b: number(c, "dc_carpet3D_color_b", 1.0)?,
                color_c: number(c, "dc_carpet3D_color_c", 1.0)?,
                color_d: number(c, "dc_carpet3D_color_d", 1.0)?,
                color_e: number(c, "dc_carpet3D_color_e", 0.5)?,
                color_f: number(c, "dc_carpet3D_color_f", 1.0)?,
                stretch_x: number(c, "dc_carpet3D_stretch_x", 1.0)?,
                stretch_y: number(c, "dc_carpet3D_stretch_y", 1.0)?,
                scale_x: number(c, "dc_carpet3D_scale_x", 1.0)?,
                scale_y: number(c, "dc_carpet3D_scale_y", 1.0)?,
                scale_z: number(c, "dc_carpet3D_scale_z", 1.0)?,
                offset_z: number(c, "dc_carpet3D_offset_z", 0.0)?,
                reset_z: number(c, "dc_carpet3D_reset_z", 0.0)?,
                sides: number(c, "dc_carpet3D_sides", 0.0)?,
            }),
            "mobiq" => VariationKind::Mobiq(Mobiq {
                a: [
                    number(c, "mobiq_qat", 1.0)?,
                    number(c, "mobiq_qax", 0.0)?,
                    number(c, "mobiq_qay", 0.0)?,
                    number(c, "mobiq_qaz", 0.0)?,
                ],
                b: [
                    number(c, "mobiq_qbt", 0.0)?,
                    number(c, "mobiq_qbx", 0.0)?,
                    number(c, "mobiq_qby", 0.0)?,
                    number(c, "mobiq_qbz", 0.0)?,
                ],
                c: [
                    number(c, "mobiq_qct", 0.0)?,
                    number(c, "mobiq_qcx", 0.0)?,
                    number(c, "mobiq_qcy", 0.0)?,
                    number(c, "mobiq_qcz", 0.0)?,
                ],
                d: [
                    number(c, "mobiq_qdt", 1.0)?,
                    number(c, "mobiq_qdx", 0.0)?,
                    number(c, "mobiq_qdy", 0.0)?,
                    number(c, "mobiq_qdz", 0.0)?,
                ],
            }),
            "mobius3D_with_inverse" => {
                let pre = [
                    [
                        number(c, "mobius3D_with_inverse_a_re", 2.0)?,
                        number(c, "mobius3D_with_inverse_a_im", 0.0)?,
                        number(c, "mobius3D_with_inverse_aj", 0.0)?,
                        number(c, "mobius3D_with_inverse_ak", 0.0)?,
                    ],
                    [
                        number(c, "mobius3D_with_inverse_b_re", 0.0)?,
                        number(c, "mobius3D_with_inverse_b_im", -1.0)?,
                        number(c, "mobius3D_with_inverse_bj", 0.0)?,
                        number(c, "mobius3D_with_inverse_bk", 0.0)?,
                    ],
                    [
                        number(c, "mobius3D_with_inverse_c_re", 0.0)?,
                        number(c, "mobius3D_with_inverse_c_im", -1.0)?,
                        number(c, "mobius3D_with_inverse_cj", 0.0)?,
                        number(c, "mobius3D_with_inverse_ck", 0.0)?,
                    ],
                    [
                        number(c, "mobius3D_with_inverse_d_re", 0.0)?,
                        number(c, "mobius3D_with_inverse_d_im", 0.0)?,
                        number(c, "mobius3D_with_inverse_dj", 0.0)?,
                        number(c, "mobius3D_with_inverse_dk", 0.0)?,
                    ],
                ];
                let normalize = number(c, "mobius3D_with_inverse_normalize", 1.0)? == 1.0;
                let mobius = if normalize {
                    let det = quat_sub(quat_mul(pre[0], pre[3]), quat_mul(pre[1], pre[2]));
                    let denom = quat_mul(det, det);
                    [
                        quat_div1(pre[0], denom),
                        quat_div1(pre[1], denom),
                        quat_div1(pre[2], denom),
                        quat_div1(pre[3], denom),
                    ]
                } else {
                    pre
                };
                VariationKind::Mobius3DWithInverse(Mobius3DWithInverse { mobius })
            }
            "mobiusN" => {
                let mut power = number(c, "mobiusN_power", 1.8)?;
                if power.abs() < 1.0 {
                    power = 1.0;
                }
                VariationKind::MobiusN(MobiusN {
                    re: [
                        number(c, "mobiusN_re_a", 1.1)?,
                        number(c, "mobiusN_re_b", 0.0)?,
                        number(c, "mobiusN_re_c", 0.20)?,
                        number(c, "mobiusN_re_d", 0.9)?,
                    ],
                    im: [
                        number(c, "mobiusN_im_a", 0.10)?,
                        number(c, "mobiusN_im_b", -0.22)?,
                        number(c, "mobiusN_im_c", -0.05)?,
                        number(c, "mobiusN_im_d", 0.10)?,
                    ],
                    power,
                    dist: number(c, "mobiusN_dist", 1.0)?,
                })
            }
            "square3D" => VariationKind::Square3D,
            "truchet_ae" => {
                let ftoi = |v: f64| -> i32 {
                    if v > 0.0 {
                        (v + 0.5) as i32
                    } else if v < 0.0 {
                        (0.0 - (v.abs() + 0.5)) as i32
                    } else {
                        0
                    }
                };
                // Both FlameRenderer.createRenderPackets() and SubFlameWFFunc.init() copy the
                // flame before sampling, which calls setParameter("angle", 0.0) when omitted.
                let angle = number(c, "truchet_ae_angle", 0.0)?;
                let sinang = crate::fast_sin::sin(angle * std::f64::consts::PI);
                let cosang = crate::fast_sin::cos(angle * std::f64::consts::PI);
                VariationKind::TruchetAE(TruchetAE {
                    seed: ftoi(number(c, "truchet_ae_seed", 0.0)?),
                    layout: ftoi(number(c, "truchet_ae_layout", 0.0)?).clamp(0, 4),
                    style: ftoi(number(c, "truchet_ae_style", 0.0)?).clamp(0, 5),
                    step: number(c, "truchet_ae_step", 0.5)?,
                    width: number(c, "truchet_ae_width", 0.25)?,
                    sinang,
                    cosang,
                    k: [
                        [
                            [
                                number(c, "truchet_ae_K01A", 0.5)?,
                                number(c, "truchet_ae_K02A", 0.5)?,
                            ],
                            [
                                number(c, "truchet_ae_K01B", 0.5)?,
                                number(c, "truchet_ae_K02B", 0.5)?,
                            ],
                        ],
                        [
                            [
                                number(c, "truchet_ae_K11A", 0.5)?,
                                number(c, "truchet_ae_K12A", 0.5)?,
                            ],
                            [
                                number(c, "truchet_ae_K11B", 0.5)?,
                                number(c, "truchet_ae_K12B", 0.5)?,
                            ],
                        ],
                        [
                            [
                                number(c, "truchet_ae_K21A", 0.5)?,
                                number(c, "truchet_ae_K22A", 0.5)?,
                            ],
                            [
                                number(c, "truchet_ae_K21B", 0.5)?,
                                number(c, "truchet_ae_K22B", 0.5)?,
                            ],
                        ],
                        [
                            [
                                number(c, "truchet_ae_K31A", 0.5)?,
                                number(c, "truchet_ae_K32A", 0.5)?,
                            ],
                            [
                                number(c, "truchet_ae_K31B", 0.5)?,
                                number(c, "truchet_ae_K32B", 0.5)?,
                            ],
                        ],
                    ],
                })
            }
            "eCollide" => VariationKind::ECollide {
                num: ftoi(number(c, "eCollide_num", 1.0)?).max(1),
                a: number(c, "eCollide_a", 0.0)?.clamp(0.0, 1.0),
            },
            "wedge" => VariationKind::Wedge {
                angle: number(c, "wedge_angle", std::f64::consts::PI * 0.5)?,
                hole: number(c, "wedge_hole", 0.0)?,
                count: ftoi(number(c, "wedge_count", 1.0)?),
                swirl: number(c, "wedge_swirl", 0.1)?,
            },
            "epispiral" => VariationKind::Epispiral {
                n: number(c, "epispiral_n", 6.0)?,
                thickness: number(c, "epispiral_thickness", 0.0)?,
                holes: number(c, "epispiral_holes", 1.0)?,
            },
            "waves2b" => {
                if c.attribute("waves2b_description").is_some_and(|raw| {
                    raw.len() % 2 != 0 || !raw.bytes().all(|b| b.is_ascii_hexdigit())
                }) {
                    return Err("invalid waves2b_description hex".into());
                }
                let pwx = number(c, "waves2b_pwx", 1.0)?.clamp(-10.0, 10.0);
                let pwy = number(c, "waves2b_pwy", 1.5)?.clamp(-10.0, 10.0);
                if pwx.abs() < 1.0e-4 || pwy.abs() < 1.0e-4 {
                    return Err(
                        "waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported".into(),
                    );
                }
                let _ = number(c, "waves2b_jacok", 0.25)?.clamp(-1.0, 1.0);
                let scalex = number(c, "waves2b_scalex", 2.0)?;
                let scaleinfx = number(c, "waves2b_scaleinfx", 1.0)?;
                let scaley = number(c, "waves2b_scaley", 0.75)?;
                let scaleinfy = number(c, "waves2b_scaleinfy", 1.5)?;
                VariationKind::Waves2B(Waves2B {
                    freqx: number(c, "waves2b_freqx", 1.5)?,
                    freqy: number(c, "waves2b_freqy", 2.5)?,
                    pwx,
                    pwy,
                    six: scalex - scaleinfx,
                    scaleinfx,
                    siy: scaley - scaleinfy,
                    scaleinfy,
                    unity: number(c, "waves2b_unity", 1.0)?,
                })
            }
            "waves3" => VariationKind::Waves3([
                number(c, "waves3_scalex", 0.05)?,
                number(c, "waves3_scaley", 0.05)?,
                number(c, "waves3_freqx", 7.0)?,
                number(c, "waves3_freqy", 13.0)?,
                number(c, "waves3_sx_freq", 0.0)?,
                number(c, "waves3_sy_freq", 2.0)?,
            ]),
            "waves2" => VariationKind::Waves2 {
                sx: number(c, "waves2_scalex", 0.25)?,
                sy: number(c, "waves2_scaley", 0.5)?,
                fx: number(c, "waves2_freqx", std::f64::consts::FRAC_PI_2)?,
                fy: number(c, "waves2_freqy", std::f64::consts::FRAC_PI_4)?,
            },
            "mobius" => VariationKind::Mobius {
                coeffs: [
                    number(c, "mobius_re_a", 0.1)?,
                    number(c, "mobius_im_a", 0.2)?,
                    number(c, "mobius_re_b", 0.2)?,
                    number(c, "mobius_im_b", -0.12)?,
                    number(c, "mobius_re_c", -0.15)?,
                    number(c, "mobius_im_c", -0.15)?,
                    number(c, "mobius_re_d", 0.21)?,
                    number(c, "mobius_im_d", 0.1)?,
                ],
            },
            "separation" => VariationKind::Separation {
                x: number(c, "separation_x", 0.5)?,
                xinside: number(c, "separation_xinside", 0.05)?,
                y: number(c, "separation_y", 0.25)?,
                yinside: number(c, "separation_yinside", 0.025)?,
            },
            "fan2" => VariationKind::Fan2 {
                x: number(c, "fan2_x", 0.5)?,
                y: number(c, "fan2_y", 1.2)?,
            },
            "diamond" => VariationKind::Diamond,
            "popcorn" => VariationKind::Popcorn,
            "blur" => VariationKind::Blur,
            "blur3D" => VariationKind::Blur3D,
            "pre_blur" => VariationKind::PreBlur,
            "pre_curl" => VariationKind::PreCurl {
                c1: number(c, "pre_curl_c1", 0.0)?,
                c2: number(c, "pre_curl_c2", 0.0)?,
            },
            "auger" => VariationKind::Auger {
                freq: number(c, "auger_freq", 1.0)?,
                weight: number(c, "auger_weight", 0.5)?,
                sym: number(c, "auger_sym", 0.1)?,
                scale: number(c, "auger_scale", 0.9)?,
            },
            "scry" => VariationKind::Scry,
            "scry2" => {
                let sides = number(c, "scry2_sides", 4.0)?;
                VariationKind::Scry2 {
                    sides: (((sides.abs() + 0.5).copysign(sides)) as i32).clamp(1, 50),
                    star: number(c, "scry2_star", 0.0)?.clamp(-1.0, 1.0),
                    circle: number(c, "scry2_circle", 0.0)?.clamp(-1.0, 1.0),
                }
            }
            "line" => VariationKind::Line {
                delta: number(c, "line_delta", 0.0)?,
                phi: number(c, "line_phi", 0.0)?,
            },
            name @ ("pre_crop" | "post_crop") => {
                let post = name == "post_crop";
                let param = |key, default| number(c, &format!("{name}_{key}"), default);
                let zero = param("zero", 0.0)?;
                VariationKind::Crop {
                    post,
                    bounds: [
                        param("left", -1.0)?,
                        param("right", 1.0)?,
                        param("top", -1.0)?,
                        param("bottom", 1.0)?,
                    ],
                    scatter: param("scatter_area", 0.0)?.clamp(-1.0, 1.0),
                    zero: ((zero.abs() + 0.5).copysign(zero) as i32) > 0,
                }
            }
            "foci" => VariationKind::Foci,
            "csin" => {
                if !is_final {
                    return Err("csin is supported only in final transforms".into());
                }
                VariationKind::CSin {
                    stretch: number(c, "csin_stretch", 1.5)?,
                }
            }
            "eclipse" => VariationKind::Eclipse {
                shift: number(c, "eclipse_shift", 0.1)?.clamp(-2.0, 2.0),
            },
            "elliptic" => {
                let raw = number(c, "elliptic_mode", 1.0)?;
                let mode = (raw.abs() + 0.5).copysign(raw) as i32;
                if mode >= 2 {
                    return Err("unsupported elliptic precision mode".into());
                }
                VariationKind::Elliptic { mirror: mode == 1 }
            }
            "julian" => {
                let raw = finite(&required(c, "julian_power")?, "julian_power")?;
                let power = (raw.abs() + 0.5).copysign(raw) as i32;
                if power == 0 || power == i32::MIN {
                    return Err("julian_power must round to a nonzero power with representable absolute value".into());
                }
                VariationKind::JuliaN {
                    power,
                    dist: number(c, "julian_dist", 1.0)?,
                }
            }
            "julia3D" => {
                let power = finite(&required(c, "julia3D_power")?, "julia3D_power")?;
                let power = ((power.abs() + 0.5).copysign(power)) as i32;
                if power == 0 {
                    return Err("julia3D_power rounds to zero".into());
                }
                VariationKind::Julia3D { power }
            }
            "curl3D" => VariationKind::Curl3D {
                cx: number(c, "curl3D_cx", 0.0)?,
                cy: number(c, "curl3D_cy", 0.05)?,
                cz: number(c, "curl3D_cz", 0.05)?,
            },
            "rectangles" => VariationKind::Rectangles {
                x: number(c, "rectangles_x", 0.3)?,
                y: number(c, "rectangles_y", 0.2)?,
            },
            "jac_cn" => VariationKind::JacCn {
                k: number(c, "jac_cn_k", 0.5)?.clamp(-1.0, 1.0),
            },
            "xtrb" => {
                let power = ftoi(number(c, "xtrb_power", 2.0)?);
                if power == 0 {
                    return Err("xtrb_power must round to a nonzero integer".into());
                }
                let radius = number(c, "xtrb_radius", 1.0)?;
                if radius == 0.0 {
                    return Err("xtrb_radius must be nonzero".into());
                }
                VariationKind::XTrb(XTrb::new(
                    power,
                    radius,
                    number(c, "xtrb_width", 0.5)?,
                    number(c, "xtrb_dist", 1.0)?,
                    number(c, "xtrb_a", 1.0)?,
                    number(c, "xtrb_b", 1.0)?,
                ))
            }
            "squarize" => VariationKind::Squarize,
            "dc_dmodulus" => {
                // JWildfire copies the flame before rendering and in SubFlameWFFunc.init(),
                // replaying setParameter("angle", 45.0) even when omitted in XML.
                let angle = number(c, "dc_dmodulus_angle", 45.0)?;
                let rangle = std::f64::consts::PI * angle / 180.0;
                let s = crate::fast_sin::sin(rangle);
                let ca = crate::fast_sin::cos(rangle);
                let (coscos, sinsin, sincos) = (ca * ca, s * s, s * ca);
                let square = ftoi(number(c, "dc_dmodulus_square", 1.0)?).clamp(0, 1) != 0;
                VariationKind::DcDModulus(DcDModulus {
                    x: number(c, "dc_dmodulus_x", 2.0)?,
                    y: number(c, "dc_dmodulus_y", 2.0)?,
                    angle,
                    coscos,
                    sinsin,
                    sincos,
                    shiftx: number(c, "dc_dmodulus_shiftx", 0.0)?,
                    shifty: number(c, "dc_dmodulus_shifty", 0.0)?,
                    color1: number(c, "dc_dmodulus_color1", 0.0)?,
                    speed1: number(c, "dc_dmodulus_speed1", 0.0)?,
                    color2: number(c, "dc_dmodulus_color2", 1.0)?,
                    speed2: number(c, "dc_dmodulus_speed2", 0.0)?,
                    square,
                })
            }
            "intersection" => VariationKind::Intersection(Intersection {
                xwidth: number(c, "intersection_xwidth", 5.0)?,
                xtilesize: number(c, "intersection_xtilesize", 0.50)?,
                xmod1: number(c, "intersection_xmod1", 0.30)?,
                xmod2: number(c, "intersection_xmod2", 1.0)?,
                xheight: number(c, "intersection_xheight", 0.50)?,
                yheight: number(c, "intersection_yheight", 5.0)?,
                ytilesize: number(c, "intersection_ytilesize", 0.50)?,
                ymod1: number(c, "intersection_ymod1", 0.30)?,
                ymod2: number(c, "intersection_ymod2", 1.0)?,
                ywidth: number(c, "intersection_ywidth", 0.50)?,
            }),
            "linearT3D" => {
                let param = |key: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(key) {
                        finite(raw, key)
                    } else if let Some(raw) = elem.attribute(alt) {
                        finite(raw, alt)
                    } else {
                        Ok(default)
                    }
                };
                VariationKind::LinearT3D {
                    pow: [
                        param("linearT3D_powX", "lT_powX", 1.35)?,
                        param("linearT3D_powY", "lT_powY", 0.85)?,
                        param("linearT3D_powZ", "lT_powZ", 1.15)?,
                    ],
                }
            }
            "starblur" => {
                let power = ftoi(number(c, "starblur_power", 5.0)?);
                if power == 0 {
                    return Err("starblur_power must round to a nonzero integer".into());
                }
                VariationKind::StarBlur {
                    power,
                    range: number(c, "starblur_range", 0.40162283177245456)?,
                }
            }
            "circlize2" => VariationKind::Circlize2 {
                hole: number(c, "circlize2_hole", 0.0)?,
            },
            "murl" => VariationKind::Murl {
                c: number(c, "murl_c", 0.1)?,
                power: number(c, "murl_power", 1.0)? as i32,
            },
            "boarders2" => VariationKind::Boarders2 {
                c: number(c, "boarders2_c", 0.4)?,
                left: number(c, "boarders2_left", 0.65)?,
                right: number(c, "boarders2_right", 0.35)?,
            },
            "pre_boarders2" => VariationKind::PreBoarders2 {
                c: number(c, "pre_boarders2_c", 0.4)?,
                left: number(c, "pre_boarders2_left", 0.65)?,
                right: number(c, "pre_boarders2_right", 0.35)?,
            },
            "crop" => {
                let zero = ftoi(number(c, "crop_zero", 0.0)?).clamp(0, 1) != 0;
                VariationKind::CropNormal {
                    bounds: [
                        number(c, "crop_left", -1.0)?,
                        number(c, "crop_right", 1.0)?,
                        number(c, "crop_top", -1.0)?,
                        number(c, "crop_bottom", 1.0)?,
                    ],
                    scatter: number(c, "crop_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                    zero,
                }
            }
            "handkerchief" => VariationKind::Handkerchief,
            "rays2" => VariationKind::Rays2,
            "ortho" => VariationKind::Ortho {
                in_p: number(c, "ortho_in", 0.0)?,
                out_p: number(c, "ortho_out", 0.0)?,
            },
            "cylinder_apo" => VariationKind::CylinderApo,
            "hyperbolic" => VariationKind::Hyperbolic,
            "tanh" => VariationKind::TanhVar,
            "eSwirl" => VariationKind::ESwirl {
                in_p: number(c, "eSwirl_in", 1.2)?,
                out_p: number(c, "eSwirl_out", 0.2)?,
            },
            "butterfly3D" => VariationKind::Butterfly3D,
            "sphere_nja" => {
                number(c, "sphere_nja_circle_a", 1.0)?;
                number(c, "sphere_nja_circle_b", 1.0)?;
                let stretch = number(c, "sphere_nja_stretch", 1.0)?;
                if stretch == 0.0 {
                    return Err("sphere_nja_stretch must be nonzero".into());
                }
                VariationKind::SphereNja {
                    shift: [
                        number(c, "sphere_nja_shift_x", 0.0)?,
                        number(c, "sphere_nja_shift_y", 0.0)?,
                        number(c, "sphere_nja_shift_z", 0.0)?,
                    ],
                    stretch,
                }
            }
            "post_heat" => VariationKind::PostHeat(PostHeat {
                theta_period: number(c, "post_heat_theta_period", 0.0)?,
                theta_phase: number(c, "post_heat_theta_phase", 0.0)?,
                theta_amp: number(c, "post_heat_theta_amp", 0.0)?,
                phi_period: number(c, "post_heat_phi_period", 0.0)?,
                phi_phase: number(c, "post_heat_phi_phase", 0.0)?,
                phi_amp: number(c, "post_heat_phi_amp", 0.0)?,
                r_period: number(c, "post_heat_r_period", 0.0)?,
                r_phase: number(c, "post_heat_r_phase", 0.0)?,
                r_amp: number(c, "post_heat_r_amp", 0.0)?,
            }),
            "target" => VariationKind::Target {
                even: finite(&required(c, "target_even")?, "target_even")?,
                odd: finite(&required(c, "target_odd")?, "target_odd")?,
                size: finite(&required(c, "target_size")?, "target_size")?,
            },
            "asteria" => VariationKind::Asteria {
                alpha: number(c, "asteria_alpha", 0.0)?,
            },
            "glynnSim3" => {
                number(c, "glynnSim3_thickness2", 0.0)?;
                VariationKind::GlynnSim3 {
                    radius: number(c, "glynnSim3_radius", 1.0)?,
                    thickness: number(c, "glynnSim3_thickness", 0.1)?,
                    contrast: number(c, "glynnSim3_contrast", 0.5)?.clamp(0.0, 1.0),
                    pow: number(c, "glynnSim3_pow", 1.5)?,
                }
            }
            "juliaq" => {
                let power = ftoi(finite(&required(c, "juliaq_power")?, "juliaq_power")?);
                if power == 0 {
                    return Err("juliaq_power must round to a nonzero integer".into());
                }
                VariationKind::JuliaQ {
                    power,
                    divisor: ftoi(number(c, "juliaq_divisor", 2.0)?),
                }
            }
            "escher" => VariationKind::Escher {
                beta: number(c, "escher_beta", 0.30)?,
            },
            "dc_cylinder" => {
                if let Some(raw) = c.attribute("dc_cylinder_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid dc_cylinder_description hex".into());
                    }
                }
                let param = |key: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(key) {
                        finite(raw, key)
                    } else if let Some(raw) = elem.attribute(alt) {
                        finite(raw, alt)
                    } else {
                        Ok(default)
                    }
                };
                VariationKind::DcCylinder {
                    offset: param("dc_cylinder_offset", "dc_cyl_offset", 0.0)?,
                    angle: param("dc_cylinder_angle", "dc_cyl_angle", 0.0)?,
                    scale: param("dc_cylinder_scale", "dc_cyl_scale", 0.5)?,
                    x: param("dc_cylinder_x", "cyl_x", 0.125)?,
                    y: param("dc_cylinder_y", "cyl_y", 0.125)?,
                    blur: param("dc_cylinder_blur", "cyl_blur", 1.0)?,
                }
            }
            "post_colorscale_wf" => VariationKind::PostColorScaleWf(PostColorScaleWf {
                scale_x: number(c, "post_colorscale_wf_scale_x", 0.0)?,
                scale_y: number(c, "post_colorscale_wf_scale_y", 0.0)?,
                scale_z: number(c, "post_colorscale_wf_scale_z", 0.5)?,
                offset_z: number(c, "post_colorscale_wf_offset_z", 0.0)?,
                reset_z: number(c, "post_colorscale_wf_reset_z", 0.0)?,
                sides: number(c, "post_colorscale_wf_sides", 0.0)?,
            }),
            "onion2" => {
                let raw_stretch = number(c, "onion2_stretch", 1.0)?;
                let stretch = if raw_stretch > 0.0 { raw_stretch } else { 1.0 };
                VariationKind::Onion2(Onion2 {
                    meeting_pt: number(c, "onion2_meeting_pt", 0.5)?,
                    circle_a: number(c, "onion2_circle_a", 1.0)?,
                    circle_b: number(c, "onion2_circle_b", 1.0)?,
                    shift: [
                        number(c, "onion2_shift_x", 0.0)?,
                        number(c, "onion2_shift_y", 0.0)?,
                        number(c, "onion2_shift_z", 0.0)?,
                    ],
                    top_crop: number(c, "onion2_top_crop", 0.0)?,
                    stretch,
                })
            }
            "sph3D" => VariationKind::Sph3D {
                x: number(c, "sph3D_x", 0.75)?,
                y: number(c, "sph3D_y", 1.0)?,
                z: number(c, "sph3D_z", 0.5)?,
            },
            "devil_warp" => VariationKind::DevilWarp(DevilWarp {
                a: number(c, "devil_warp_a", 2.0)?,
                b: number(c, "devil_warp_b", 1.0)?,
                effect: number(c, "devil_warp_effect", 1.0)?,
                warp: number(c, "devil_warp_warp", 0.5)?,
                rmin: number(c, "devil_warp_rmin", -0.24)?,
                rmax: number(c, "devil_warp_rmax", 100.0)?,
            }),
            "parallel" => VariationKind::Parallel(ParallelVar {
                x1width: number(c, "parallel_x1width", 5.0)?,
                x1tilesize: number(c, "parallel_x1tilesize", 0.50)?,
                x1mod1: number(c, "parallel_x1mod1", 0.30)?,
                x1mod2: number(c, "parallel_x1mod2", 1.0)?,
                x1height: number(c, "parallel_x1height", 0.50)?,
                x1move: number(c, "parallel_x1move", 1.0)?,
                x2width: number(c, "parallel_x2width", 5.0)?,
                x2tilesize: number(c, "parallel_x2tilesize", 0.50)?,
                x2mod1: number(c, "parallel_x2mod1", 0.30)?,
                x2mod2: number(c, "parallel_x2mod2", 1.0)?,
                x2height: number(c, "parallel_x2height", 0.50)?,
                x2move: number(c, "parallel_x2move", 1.0)?,
            }),
            "phoenix_julia" => {
                let param = |key: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(key) {
                        finite(raw, key)
                    } else if let Some(raw) = elem.attribute(alt) {
                        finite(raw, alt)
                    } else {
                        Ok(default)
                    }
                };
                let power = if let Some(raw) = c.attribute("phoenix_julia_power") {
                    finite(raw, "phoenix_julia_power")?
                } else if let Some(raw) = elem.attribute("phoenix_power") {
                    finite(raw, "phoenix_power")?
                } else {
                    return Err("phoenix_julia requires explicit phoenix_julia_power".into());
                };
                if power == 0.0 {
                    return Err("phoenix_julia_power must be nonzero".into());
                }
                VariationKind::PhoenixJulia {
                    power,
                    dist: param("phoenix_julia_dist", "phoenix_dist", 1.0)?,
                    x_distort: param("phoenix_julia_x_distort", "x_distort", -0.5)?,
                    y_distort: param("phoenix_julia_y_distort", "y_distort", 0.0)?,
                }
            }
            "glynnia3" => VariationKind::Glynnia3 {
                rscale: number(c, "glynnia3_rscale", 1.0)?,
                dscale: number(c, "glynnia3_dscale", 1.0)?,
                rthresh: number(c, "glynnia3_rthresh", 0.0)?,
                ythresh: number(c, "glynnia3_ythresh", 0.0)?,
            },
            "collideoscope" => VariationKind::Collideoscope {
                a: number(c, "collideoscope_a", 0.20)?.clamp(0.0, 1.0),
                num: ftoi(number(c, "collideoscope_num", 1.0)?).clamp(1, i32::MAX),
            },
            "pointgrid3d_wf" => {
                let xcount = ftoi(number(c, "pointgrid3d_wf_xcount", 10.0)?);
                let ycount = ftoi(number(c, "pointgrid3d_wf_ycount", 10.0)?);
                let zcount = ftoi(number(c, "pointgrid3d_wf_zcount", 10.0)?);
                if xcount <= 0 || ycount <= 0 || zcount <= 0 {
                    return Err("pointgrid3d_wf counts must be positive".into());
                }
                VariationKind::PointGrid3DWf(PointGrid3DWf {
                    xmin: number(c, "pointgrid3d_wf_xmin", -3.0)?,
                    xmax: number(c, "pointgrid3d_wf_xmax", 3.0)?,
                    xcount,
                    ymin: number(c, "pointgrid3d_wf_ymin", -3.0)?,
                    ymax: number(c, "pointgrid3d_wf_ymax", 3.0)?,
                    ycount,
                    zmin: number(c, "pointgrid3d_wf_zmin", -1.0)?,
                    zmax: number(c, "pointgrid3d_wf_zmax", 1.0)?,
                    zcount,
                    distortion: number(c, "pointgrid3d_wf_distortion", 2.3)?,
                    seed: ftoi(number(c, "pointgrid3d_wf_seed", 1234.0)?),
                })
            }
            "post_spin_z" => VariationKind::PostSpinZ,
            "pre_spin_z" => VariationKind::PreSpinZ,
            "secant2" => VariationKind::Secant2,
            "csc" => VariationKind::Csc,
            "sec" => VariationKind::Sec,
            "sech" => VariationKind::Sech,
            "sin" => VariationKind::SinVar,
            "sinusoidal" => VariationKind::Sinusoidal,
            "tan" => VariationKind::TanVar,
            "fisheye" => VariationKind::Fisheye,
            "bent" => VariationKind::Bent,
            "flipcircle" => VariationKind::FlipCircle,
            "spiralwing" => VariationKind::SpiralWing,
            "noise" => VariationKind::NoiseVar,
            "perspective" => VariationKind::Perspective {
                angle: number(c, "perspective_angle", 0.62)?,
                dist: number(c, "perspective_dist", 2.2)?,
            },
            "circus" => VariationKind::Circus {
                scale: number(c, "circus_scale", 0.92)?,
            },
            "circlesplit" => VariationKind::CircleSplit {
                cs_radius: number(c, "circlesplit_cs_radius", 1.0)?,
                cs_split: number(c, "circlesplit_cs_split", 0.5)?,
            },
            "crop3D" => VariationKind::Crop3D(Crop3D {
                left: number(c, "crop3D_left", -1.0)?,
                right: number(c, "crop3D_right", 1.0)?,
                top: number(c, "crop3D_top", -1.0)?,
                bottom: number(c, "crop3D_bottom", 1.0)?,
                floor: number(c, "crop3D_floor", -1.0)?,
                ceiling: number(c, "crop3D_ceiling", 1.0)?,
                scatter_area: number(c, "crop3D_scatter_area", 0.0)?.clamp(-1.0, 1.0),
                zero: ftoi(number(c, "crop3D_zero", 0.0)?).clamp(0, 1) != 0,
            }),
            "lazysensen" => VariationKind::LazySensen {
                scale: [
                    number(c, "lazysensen_scale_x", 1.0)?,
                    number(c, "lazysensen_scale_y", 1.0)?,
                    number(c, "lazysensen_scale_z", 0.0)?,
                ],
            },
            "exblur" => VariationKind::ExBlur(ExBlur {
                dist: number(c, "exblur_dist", 0.50)?,
                r: number(c, "exblur_r", 0.25)?,
                origin: [
                    number(c, "exblur_x_origin", 0.0)?,
                    number(c, "exblur_y_origin", 0.0)?,
                    number(c, "exblur_z_origin", 0.0)?,
                ],
            }),
            "pie" => VariationKind::Pie {
                slices: number(c, "pie_slices", 6.0)?,
                rotation: number(c, "pie_rotation", 0.0)?,
                thickness: number(c, "pie_thickness", 0.5)?,
            },
            "pie3D" => VariationKind::Pie3D {
                slices: number(c, "pie3D_slices", 7.0)?,
                rotation: number(c, "pie3D_rotation", 0.0)?,
                thickness: number(c, "pie3D_thickness", 0.5)?,
            },
            "blob" => VariationKind::Blob {
                low: number(c, "blob_low", 0.3)?,
                high: number(c, "blob_high", 1.2)?,
                waves: number(c, "blob_waves", 6.0)?,
            },
            "vogel" => VariationKind::Vogel {
                n: ftoi(number(c, "vogel_n", 20.0)?).clamp(1, i32::MAX),
                scale: number(c, "vogel_scale", 1.0)?,
            },
            "julian3Dx" => {
                let power = ftoi(finite(&required(c, "julian3Dx_power")?, "julian3Dx_power")?);
                if power == 0 {
                    return Err("julian3Dx_power must round to a nonzero integer".into());
                }
                VariationKind::JuliaN3Dx(JuliaN3Dx {
                    power,
                    dist: number(c, "julian3Dx_dist", 1.0)?,
                    a: number(c, "julian3Dx_a", 1.0)?,
                    b: number(c, "julian3Dx_b", 0.0)?,
                    c: number(c, "julian3Dx_c", 0.0)?,
                    d: number(c, "julian3Dx_d", 1.0)?,
                    e: number(c, "julian3Dx_e", 0.0)?,
                    f: number(c, "julian3Dx_f", 0.0)?,
                })
            }
            "log_db" => VariationKind::LogDb {
                base: number(c, "log_db_base", 1.0)?,
                fix_period: number(c, "log_db_fix_period", 1.0)?,
            },
            "cpow3" => {
                let param = |key: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(key) {
                        finite(raw, key)
                    } else if let Some(raw) = elem.attribute(alt) {
                        finite(raw, alt)
                    } else {
                        Ok(default)
                    }
                };
                let raw_div = param("cpow3_divisor", "cpow_divisor", 1.0)?;
                VariationKind::CPow3(CPow3 {
                    r: param("cpow3_r", "cpow_r", 1.0)?,
                    d: param("cpow3_d", "cpow_d", 1.0)?,
                    divisor: if raw_div == 0.0 { 1.0 } else { raw_div },
                    spread: param("cpow3_spread", "cpow_spread", 1.0)?,
                })
            }
            "scry_3D" => VariationKind::Scry3D,
            "conic" => VariationKind::Conic {
                eccentricity: number(c, "conic_eccentricity", 1.0)?,
                holes: number(c, "conic_holes", 0.0)?,
            },
            "layered_spiral" => VariationKind::LayeredSpiral {
                radius: number(c, "layered_spiral_radius", 1.0)?,
            },
            "flower" => VariationKind::Flower {
                holes: number(c, "flower_holes", 0.40)?,
                petals: number(c, "flower_petals", 7.0)?,
            },
            "loonie_3D" => VariationKind::Loonie3D,
            "epispiral_wf" => VariationKind::EpispiralWf {
                waves: number(c, "epispiral_wf_waves", 4.0)?,
            },
            "waves2_wf" => VariationKind::Waves2Wf(Waves2Wf {
                scalex: number(c, "waves2_wf_scalex", 0.25)?,
                scaley: number(c, "waves2_wf_scaley", 0.5)?,
                freqx: number(c, "waves2_wf_freqx", std::f64::consts::FRAC_PI_2)?,
                freqy: number(c, "waves2_wf_freqy", std::f64::consts::FRAC_PI_4)?,
                use_cos_x: ftoi(number(c, "waves2_wf_use_cos_x", 1.0)?),
                use_cos_y: ftoi(number(c, "waves2_wf_use_cos_y", 0.0)?),
                dampx: number(c, "waves2_wf_dampx", 0.0)?,
                dampy: number(c, "waves2_wf_dampy", 0.0)?,
            }),
            "waves4_wf" => VariationKind::Waves4Wf(Waves2Wf {
                scalex: number(c, "waves4_wf_scalex", 0.25)?,
                scaley: number(c, "waves4_wf_scaley", 0.5)?,
                freqx: number(c, "waves4_wf_freqx", std::f64::consts::FRAC_PI_2)?,
                freqy: number(c, "waves4_wf_freqy", std::f64::consts::FRAC_PI_4)?,
                use_cos_x: ftoi(number(c, "waves4_wf_use_cos_x", 1.0)?),
                use_cos_y: ftoi(number(c, "waves4_wf_use_cos_y", 0.0)?),
                dampx: number(c, "waves4_wf_dampx", 0.0)?,
                dampy: number(c, "waves4_wf_dampy", 0.0)?,
            }),
            "post_julia3Dq" => {
                let power = ftoi(finite(
                    &required(c, "post_julia3Dq_power")?,
                    "post_julia3Dq_power",
                )?);
                if power == 0 {
                    return Err("post_julia3Dq_power must round to a nonzero integer".into());
                }
                VariationKind::PostJulia3Dq {
                    power,
                    divisor: ftoi(number(c, "post_julia3Dq_divisor", 2.0)?),
                }
            }
            "lissajous" => VariationKind::Lissajous(Lissajous {
                tmin: number(c, "lissajous_tmin", -std::f64::consts::PI)?,
                tmax: number(c, "lissajous_tmax", std::f64::consts::PI)?,
                a: number(c, "lissajous_a", 3.0)?,
                b: number(c, "lissajous_b", 2.0)?,
                c: number(c, "lissajous_c", 0.0)?,
                d: number(c, "lissajous_d", 0.0)?,
                e: number(c, "lissajous_e", 0.0)?,
            }),
            "cell" => VariationKind::Cell {
                size: number(c, "cell_size", 0.60)?,
            },
            "cell2" => VariationKind::Cell2(Cell2 {
                size: number(c, "cell2_size", 0.60)?,
                mirror_x: ftoi(number(c, "cell2_mirror_x", 0.0)?),
                mirror_y: ftoi(number(c, "cell2_mirror_y", 0.0)?),
                a: number(c, "cell2_a", 1.0)?,
                space_ya: number(c, "cell2_space_ya", 2.0)?,
                space_xa: number(c, "cell2_space_xa", 2.0)?,
                space_yb: number(c, "cell2_space_yb", 2.0)?,
                space_xb: number(c, "cell2_space_xb", 2.0)?,
                move_xa: number(c, "cell2_move_xa", 1.0)?,
                space_yc: number(c, "cell2_space_yc", 2.0)?,
                move_ya: number(c, "cell2_move_ya", 1.0)?,
                space_xc: number(c, "cell2_space_xc", 2.0)?,
                space_yd: number(c, "cell2_space_yd", 2.0)?,
                move_yb: number(c, "cell2_move_yb", 1.0)?,
                space_xd: number(c, "cell2_space_xd", 2.0)?,
                move_xb: number(c, "cell2_move_xb", 1.0)?,
            }),
            "trade" => VariationKind::Trade(TradeVar {
                r1: number(c, "trade_r1", 1.0)?.clamp(1.0e-8, f64::MAX),
                d1: number(c, "trade_d1", 1.0)?.clamp(0.0, f64::MAX),
                r2: number(c, "trade_r2", 1.0)?.clamp(1.0e-8, f64::MAX),
                d2: number(c, "trade_d2", 1.0)?.clamp(0.0, f64::MAX),
            }),
            "yin_yang" => VariationKind::YinYang(YinYang {
                radius: number(c, "yin_yang_radius", 0.5)?.clamp(0.0, 1.0),
                ang1: number(c, "yin_yang_ang1", 0.0)?,
                ang2: number(c, "yin_yang_ang2", 0.0)?,
                dual_t: ftoi(number(c, "yin_yang_dual_t", 1.0)?).clamp(0, 1) != 0,
                outside: ftoi(number(c, "yin_yang_outside", 0.0)?).clamp(0, 1) != 0,
            }),
            "post_mandelbox3d_crop" => VariationKind::PostMandelbox3dCrop(PostMandelbox3dCrop {
                scale: number(c, "post_mandelbox3d_crop_scale", 2.0)?,
                radius: number(c, "post_mandelbox3d_crop_radius", 0.5)?,
                f: number(c, "post_mandelbox3d_crop_f", 1.0)?,
                iterations: ftoi(number(c, "post_mandelbox3d_crop_iterations", 12.0)?)
                    .clamp(0, 250),
                bailout: number(c, "post_mandelbox3d_crop_bailout", 16.0)?,
            }),
            "splits3D" => VariationKind::Splits3D {
                x: number(c, "splits3D_x", 0.1)?,
                y: number(c, "splits3D_y", 0.3)?,
                z: number(c, "splits3D_z", 0.2)?,
            },
            "wdisc" => VariationKind::WDisc,
            "hole" => VariationKind::Hole {
                a: number(c, "hole_a", 1.0)?,
                inside: ftoi(number(c, "hole_inside", 0.0)?).clamp(0, 1) != 0,
            },
            "curve" => VariationKind::Curve(CurveVar {
                xamp: number(c, "curve_xamp", 0.25)?,
                yamp: number(c, "curve_yamp", 0.5)?,
                xlength: number(c, "curve_xlength", 1.0)?,
                ylength: number(c, "curve_ylength", 1.0)?,
            }),
            "log_tile2" => VariationKind::LogTile2 {
                spread: [
                    number(c, "log_tile2_spreadx", 2.0)?,
                    number(c, "log_tile2_spready", 2.0)?,
                    number(c, "log_tile2_spreadz", 0.0)?,
                ],
            },
            "cannabiscurve_wf" => VariationKind::CannabisCurveWf {
                filled: number(c, "cannabiscurve_wf_filled", 0.85)?,
            },
            "panorama1" => VariationKind::Panorama1,
            "blocky" => VariationKind::BlockY {
                x: number(c, "blocky_x", 1.0)?,
                y: number(c, "blocky_y", 1.0)?,
                mp: number(c, "blocky_mp", 4.0)?,
            },
            "rational3" => VariationKind::Rational3(Rational3 {
                a: number(c, "rational3_a", 0.5)?,
                b: number(c, "rational3_b", 0.0)?,
                c: number(c, "rational3_c", 0.25)?,
                d: number(c, "rational3_d", 1.0)?,
                e: number(c, "rational3_e", 0.0)?,
                f: number(c, "rational3_f", 0.9)?,
                g: number(c, "rational3_g", 0.0)?,
                h: number(c, "rational3_h", 1.0)?,
            }),
            "tqmirror" => {
                // JWildfire AbstractFlameReader applies preset first, then explicit parameters
                // regardless of XML attribute order.
                let preset = ftoi(number(c, "tqmirror_preset", 0.0)?);
                let (df, dg, dh, di, do_val) = match preset {
                    1 => (0.0, 1.0, -1.0, 1.0, 0.0),
                    2 => (0.0, 0.0, -1.0, -1.0, 0.0),
                    3 => (1.0, 0.0, 1.0, 1.0, -1.0),
                    _ => (1.0, 1.0, 1.0, 1.0, 0.0),
                };
                VariationKind::TqMirror(TqMirror {
                    a: number(c, "tqmirror_a", 1.0)?,
                    b: number(c, "tqmirror_b", 1.0)?,
                    c: number(c, "tqmirror_c", 1.0)?,
                    d: number(c, "tqmirror_d", 1.0)?,
                    e: number(c, "tqmirror_e", 1.0)?,
                    f: number(c, "tqmirror_f", df)?,
                    g: number(c, "tqmirror_g", dg)?,
                    h: number(c, "tqmirror_h", dh)?,
                    i: number(c, "tqmirror_i", di)?,
                    j: number(c, "tqmirror_j", 1.0)?,
                    k: number(c, "tqmirror_k", 1.0)?,
                    l: number(c, "tqmirror_l", 0.0)?,
                    m: number(c, "tqmirror_m", 0.0)?,
                    n: number(c, "tqmirror_n", 0.0)?,
                    o: number(c, "tqmirror_o", do_val)?,
                    p: number(c, "tqmirror_p", 0.0)?,
                    q: number(c, "tqmirror_q", 0.0)?,
                    r: number(c, "tqmirror_r", 1.0)?,
                    s: number(c, "tqmirror_s", 1.0)?,
                    var_type: number(c, "tqmirror_type", 0.0)?.clamp(0.0, 1.0) as i32,
                    mode: number(c, "tqmirror_mode", 0.0)?.clamp(0.0, 2.0) as i32,
                })
            }
            "prepost_affine" => {
                let nz = |val: f64| if val == 0.0 { 1.0e-8 } else { val };
                let sx = nz(number(c, "prepost_affine_scale_x", 1.0)?);
                let sy = nz(number(c, "prepost_affine_scale_y", 1.0)?);
                let sz = nz(number(c, "prepost_affine_scale_z", 1.0)?);
                let yaw = number(c, "prepost_affine_yaw", 0.0)?;
                let pitch = number(c, "prepost_affine_pitch", 0.0)?;
                let roll = number(c, "prepost_affine_roll", 0.0)?;
                let d2r = std::f64::consts::PI / 180.0;
                let sinyaw = crate::fast_sin::sin(yaw * d2r);
                let cosyaw = crate::fast_sin::cos(yaw * d2r);
                let sinpitch = crate::fast_sin::sin(pitch * d2r);
                let cospitch = crate::fast_sin::cos(pitch * d2r);
                let sinroll = crate::fast_sin::sin(roll * d2r);
                let cosroll = crate::fast_sin::cos(roll * d2r);
                let coef = [
                    [
                        cosyaw * cosroll - sinyaw * sinpitch * sinroll,
                        -sinyaw * cosroll - cosyaw * sinpitch * sinroll,
                        -cospitch * sinroll,
                    ],
                    [sinyaw * cospitch, cosyaw * cospitch, -sinpitch],
                    [
                        cosyaw * sinroll + sinyaw * sinpitch * cosroll,
                        cosyaw * sinpitch * cosroll - sinyaw * sinroll,
                        cospitch * cosroll,
                    ],
                ];
                let icoef = [
                    [coef[0][0], coef[1][0], coef[2][0]],
                    [coef[0][1], coef[1][1], coef[2][1]],
                    [coef[0][2], coef[1][2], coef[2][2]],
                ];
                VariationKind::PrePostAffine(PrePostAffine {
                    scale: [sx, sy, sz],
                    move_v: [
                        number(c, "prepost_affine_move_x", 0.0)?,
                        number(c, "prepost_affine_move_y", 0.0)?,
                        number(c, "prepost_affine_move_z", 0.0)?,
                    ],
                    coef,
                    icoef,
                })
            }
            "post_axis_symmetry_wf" => VariationKind::PostAxisSymmetryWf(PostAxisSymmetryWf {
                axis: ftoi(number(c, "post_axis_symmetry_wf_axis", 0.0)?).clamp(0, 2),
                centre: [
                    number(c, "post_axis_symmetry_wf_centre_x", 0.25)?,
                    number(c, "post_axis_symmetry_wf_centre_y", 0.5)?,
                    number(c, "post_axis_symmetry_wf_centre_z", 0.5)?,
                ],
                rotation: number(c, "post_axis_symmetry_wf_rotation", 30.0)?,
                shift1: [
                    number(c, "post_axis_symmetry_wf_x1colorshift", 0.0)?,
                    number(c, "post_axis_symmetry_wf_y1colorshift", 0.0)?,
                    number(c, "post_axis_symmetry_wf_z1colorshift", 0.0)?,
                ],
                shift2: [
                    number(c, "post_axis_symmetry_wf_x2colorshift", 0.0)?,
                    number(c, "post_axis_symmetry_wf_y2colorshift", 0.0)?,
                    number(c, "post_axis_symmetry_wf_z2colorshift", 0.0)?,
                ],
            }),
            "bubble_wf" => VariationKind::BubbleWf,
            "waves23" => VariationKind::Waves23 {
                scalex: number(c, "waves23_scalex", 0.05)?,
                scaley: number(c, "waves23_scaley", 0.05)?,
                freqx: number(c, "waves23_freqx", 7.0)?,
                freqy: number(c, "waves23_freqy", 13.0)?,
            },
            "pre_sinusoidal3d" => VariationKind::PreSinusoidal3D,
            "power" => VariationKind::PowerVar,
            "parabola" => VariationKind::Parabola {
                width: number(c, "parabola_width", 1.0)?,
                height: number(c, "parabola_height", 0.5)?,
            },
            "onion" => VariationKind::Onion {
                centre_x: number(c, "onion_centre_x", 0.0)?,
                centre_y: number(c, "onion_centre_y", 0.0)?,
            },
            "spirograph" => VariationKind::Spirograph(Spirograph {
                a: number(c, "spirograph_a", 3.0)?,
                b: number(c, "spirograph_b", 2.0)?,
                d: number(c, "spirograph_d", 0.0)?,
                tmin: number(c, "spirograph_tmin", -1.0)?,
                tmax: number(c, "spirograph_tmax", 1.0)?,
                ymin: number(c, "spirograph_ymin", -1.0)?,
                ymax: number(c, "spirograph_ymax", 1.0)?,
                c1: number(c, "spirograph_c1", 0.0)?,
                c2: number(c, "spirograph_c2", 0.0)?,
            }),
            "octagon" => {
                let param = |key: &str, alt: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(key) {
                        finite(raw, key)
                    } else if let Some(raw) = elem.attribute(alt) {
                        finite(raw, alt)
                    } else {
                        Ok(default)
                    }
                };
                VariationKind::Octagon {
                    x: param("octagon_x", "octa_x", 0.0)?,
                    y: param("octagon_y", "octa_y", 0.0)?,
                    z: param("octagon_z", "octa_z", 0.0)?,
                    mode: ftoi(param("octagon_mode", "octa_mode", 1.0)?).clamp(0, 6),
                }
            }
            "post_affine3D" => {
                VariationKind::PostAffine3D(read_affine3d_prefixed(c, "post_affine3D")?)
            }
            "shredded" => VariationKind::Shredded(Shredded {
                x1: number(c, "shredded_x1", 1.0)?,
                x2: number(c, "shredded_x2", 3.0)?,
                x3: number(c, "shredded_x3", 1.0)?,
                x_blur_amount: number(c, "shredded_x_blur_amount", 0.1)?,
                y1: number(c, "shredded_y1", 1.0)?,
                y2: number(c, "shredded_y2", 3.0)?,
                y3: number(c, "shredded_y3", 1.0)?,
                y_blur_amount: number(c, "shredded_y_blur_amount", 0.1)?,
                z1: number(c, "shredded_z1", 1.0)?,
                z2: number(c, "shredded_z2", 3.0)?,
                z3: number(c, "shredded_z3", 1.0)?,
                z_blur_amount: number(c, "shredded_z_blur_amount", 0.1)?,
                var_type: number(c, "shredded_type", 0.0)?.clamp(0.0, 2.0) as i32,
                blur: number(c, "shredded_blur", 0.0)?.clamp(0.0, 1.0) as i32,
            }),
            "checks" => VariationKind::Checks {
                x: number(c, "checks_x", 3.0)?,
                y: number(c, "checks_y", 3.0)?,
                size: number(c, "checks_size", 1.0)?,
                rnd: number(c, "checks_rnd", 0.5)?,
            },
            "fdisc" => VariationKind::FDisc(FDisc {
                ashift: number(c, "fdisc_ashift", 1.0)?,
                rshift: number(c, "fdisc_rshift", 1.0)?,
                xshift: number(c, "fdisc_xshift", 0.0)?,
                yshift: number(c, "fdisc_yshift", 0.0)?,
                term1: number(c, "fdisc_term1", 1.0)?,
                term2: number(c, "fdisc_term2", 0.0)?,
                term3: number(c, "fdisc_term3", 0.0)?,
                term4: number(c, "fdisc_term4", 0.0)?,
            }),
            "bbox3D" => VariationKind::BBox3D {
                d: [
                    number(c, "bbox3D_dx", 0.30)?.clamp(0.0, 0.5),
                    number(c, "bbox3D_dy", 0.25)?.clamp(0.0, 0.5),
                    number(c, "bbox3D_dz", 0.20)?.clamp(0.0, 0.5),
                ],
                r: number(c, "bbox3D_r", 0.05)?.clamp(0.0, 0.25),
            },
            "mandelbrot" => {
                let iter = ftoi(number(c, "mandelbrot_iter", 100.0)?);
                if !(0..=10_000).contains(&iter) {
                    return Err("mandelbrot_iter out of supported bounds (0..=10000)".into());
                }
                let mut max_points = ftoi(number(c, "mandelbrot_max_points", -1.0)?);
                if max_points > 0 && max_points < 100 {
                    max_points = 100;
                }
                if max_points > 100_000 {
                    return Err("mandelbrot_max_points exceeds bound (100000)".into());
                }
                budget.mandelbrot_instances = budget.mandelbrot_instances.saturating_add(1);
                if budget.mandelbrot_instances > super::MAX_MANDELBROT_INSTANCES {
                    return Err(format!(
                        "mandelbrot instance count exceeds bound ({})",
                        super::MAX_MANDELBROT_INSTANCES
                    ));
                }
                if max_points > 0 {
                    budget.mandelbrot_total_max_points = budget
                        .mandelbrot_total_max_points
                        .saturating_add(max_points as usize);
                    if budget.mandelbrot_total_max_points > super::MAX_MANDELBROT_TOTAL_POINTS {
                        return Err(format!(
                            "aggregate mandelbrot_max_points exceeds bound ({})",
                            super::MAX_MANDELBROT_TOTAL_POINTS
                        ));
                    }
                }
                budget.mandelbrot_total_iter =
                    budget.mandelbrot_total_iter.saturating_add(iter as usize);
                if budget.mandelbrot_total_iter > super::MAX_MANDELBROT_TOTAL_ITER {
                    return Err(format!(
                        "aggregate mandelbrot_iter exceeds bound ({})",
                        super::MAX_MANDELBROT_TOTAL_ITER
                    ));
                }
                VariationKind::Mandelbrot(MandelbrotVar {
                    iter,
                    xmin: number(c, "mandelbrot_xmin", -1.6)?,
                    xmax: number(c, "mandelbrot_xmax", 1.6)?,
                    ymin: number(c, "mandelbrot_ymin", -1.2)?,
                    ymax: number(c, "mandelbrot_ymax", 1.2)?,
                    invert: ftoi(number(c, "mandelbrot_invert", 0.0)?),
                    skin: number(c, "mandelbrot_skin", 0.012)?,
                    cx: number(c, "mandelbrot_cx", 0.0)?,
                    cy: number(c, "mandelbrot_cy", 0.0)?,
                    max_points,
                    seed: ftoi(number(c, "mandelbrot_seed", 1234.0)?),
                    rnd_z_range: number(c, "mandelbrot_rnd_z_range", 0.0)?,
                })
            }
            "primitives_wf" => VariationKind::PrimitivesWf(PrimitivesWf {
                shape: ftoi(number(c, "primitives_wf_shape", 1.0)?),
                a: number(c, "primitives_wf_a", 1.0)?,
                b: number(c, "primitives_wf_b", 1.0)?,
                filled: ftoi(number(c, "primitives_wf_filled", 0.0)?).clamp(0, 1),
            }),
            "pixel_flow" => {
                let pf_num = |prefixed: &str, alias: &str, default: f64| -> Result<f64, String> {
                    if let Some(raw) = c.attribute(prefixed) {
                        finite(raw, prefixed)
                    } else if let Some(raw) = elem.attribute(alias) {
                        finite(raw, alias)
                    } else {
                        Ok(default)
                    }
                };
                VariationKind::PixelFlow(PixelFlow {
                    angle: pf_num("pixel_flow_angle", "angle", 90.0)?,
                    len: pf_num("pixel_flow_len", "len", 0.1)?,
                    width: pf_num("pixel_flow_width", "width", 200.0)?,
                    seed: ftoi(pf_num("pixel_flow_seed", "seed", 42.0)?),
                    enable_dc: (pf_num("pixel_flow_enable_dc", "enable_dc", 0.0)?.clamp(0.0, 1.0)
                        as i32)
                        == 1,
                })
            }
            "hypertile3Db" => {
                let p_val = ftoi(number(c, "hypertile3Db_p", 3.0)?).max(3);
                let q_val = ftoi(number(c, "hypertile3Db_q", 7.0)?).max(3);
                let n_val = ftoi(number(c, "hypertile3Db_n", 0.0)?).max(0);
                let b = number(c, "hypertile3Db_b", 2.0)?;
                let c_p = number(c, "hypertile3Db_c", 2.0)?;
                let d = number(c, "hypertile3Db_d", 1.0)?;
                let e = number(c, "hypertile3Db_e", 1.0)?;
                let f = number(c, "hypertile3Db_f", 1.0)?;
                let g = number(c, "hypertile3Db_g", 2.0)?;
                let h = number(c, "hypertile3Db_h", 2.0)?;
                let i = number(c, "hypertile3Db_i", 1.0)?;
                let j = number(c, "hypertile3Db_j", 1.0)?;
                let k = number(c, "hypertile3Db_k", 1.0)?;
                let pa = b * std::f64::consts::PI / f64::from(p_val);
                let qa = c_p * std::f64::consts::PI / f64::from(q_val);
                let r_raw = -(crate::fast_sin::cos(pa) - d)
                    / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                let r = if r_raw > 0.0 {
                    e / crate::fast_sqrt::sqrt(f + r_raw)
                } else {
                    1.0
                };
                let na = f64::from(n_val) * pa;
                let cx = r * crate::fast_sin::cos(na);
                let cy = r * crate::fast_sin::sin(na);
                VariationKind::Hypertile3Db(Hypertile3Db {
                    c2x: g * cx,
                    c2y: h * cy,
                    c2: cx * cx + cy * cy,
                    s2x: i + cx * cx - cy * cy,
                    s2y: j + cy * cy - cx * cx,
                    s2z: k - cy * cy - cx * cx,
                    cx,
                    cy,
                })
            }
            "hypertile3D2b" => {
                let p_val = ftoi(number(c, "hypertile3D2b_p", 3.0)?).max(3);
                let q_val = ftoi(number(c, "hypertile3D2b_q", 7.0)?).max(3);
                let b = number(c, "hypertile3D2b_b", 2.0)?;
                let c_p = number(c, "hypertile3D2b_c", 2.0)?;
                let d = number(c, "hypertile3D2b_d", 1.0)?;
                let e = number(c, "hypertile3D2b_e", 1.0)?;
                let f = number(c, "hypertile3D2b_f", 1.0)?;
                let g = number(c, "hypertile3D2b_g", 2.0)?;
                let h = number(c, "hypertile3D2b_h", 1.0)?;
                let i = number(c, "hypertile3D2b_i", 1.0)?;
                let j = number(c, "hypertile3D2b_j", 1.0)?;
                let k = number(c, "hypertile3D2b_k", 1.0)?;
                let pa = b * std::f64::consts::PI / f64::from(p_val);
                let qa = c_p * std::f64::consts::PI / f64::from(q_val);
                let r_raw = -(crate::fast_sin::cos(pa) - d)
                    / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                let cx = if r_raw > 0.0 {
                    e / crate::fast_sqrt::sqrt(f + r_raw)
                } else {
                    1.0
                };
                VariationKind::Hypertile3D2b(Hypertile3D2b {
                    pa,
                    cx,
                    c2: cx * cx,
                    c2x: g * cx,
                    s2x: i + cx * cx,
                    s2y: j - cx * cx,
                    s2z: k - cx * cx,
                    h,
                })
            }
            "glitchy1" => {
                let angle = number(c, "glitchy1_angle", 30.0)?;
                let rad = (angle / 180.0) * std::f64::consts::PI;
                VariationKind::Glitchy1(Glitchy1 {
                    scale: [
                        number(c, "glitchy1_scale_x", 1.0)?,
                        number(c, "glitchy1_scale_y", 1.0)?,
                        number(c, "glitchy1_scale_z", 0.0)?,
                    ],
                    shift: [
                        number(c, "glitchy1_shift_x", 0.0)?,
                        number(c, "glitchy1_shift_y", 0.0)?,
                        number(c, "glitchy1_shift_z", 0.0)?,
                    ],
                    n: [
                        ftoi(number(c, "glitchy1_n_x", 2.0)?).clamp(1, 100),
                        ftoi(number(c, "glitchy1_n_y", 2.0)?).clamp(1, 100),
                        ftoi(number(c, "glitchy1_n_z", 2.0)?).clamp(1, 100),
                    ],
                    width: number(c, "glitchy1_width", 1.0)?,
                    seed: ftoi(number(c, "glitchy1_seed", 42.0)?),
                    u: number(c, "glitchy1_u", 1.0)?,
                    v: number(c, "glitchy1_v", 1.0)?,
                    w: number(c, "glitchy1_w", 1.0)?,
                    h: crate::fast_sin::sin(rad),
                    k: crate::fast_sin::cos(rad),
                })
            }
            "glitchy2" => {
                let parse_quad =
                    |prefix: &str, default_spin: f64| -> Result<Glitchy2Quad, String> {
                        let k = |suffix: &str| format!("glitchy2_{prefix}_{suffix}");
                        let spin = number(c, &k("spin"), default_spin)?;
                        let ang = spin * std::f64::consts::FRAC_PI_2;
                        Ok(Glitchy2Quad {
                            x: number(c, &k("x"), 0.0)?,
                            y: number(c, &k("y"), 0.0)?,
                            shiftx: number(c, &k("shiftx"), 0.0)?,
                            shifty: number(c, &k("shifty"), 0.0)?,
                            re: [
                                number(c, &k("re_a"), 0.0)?,
                                number(c, &k("re_b"), 0.0)?,
                                number(c, &k("re_c"), 0.0)?,
                                number(c, &k("re_d"), 1.0)?,
                            ],
                            im: [
                                number(c, &k("im_a"), 0.0)?,
                                number(c, &k("im_b"), 0.0)?,
                                number(c, &k("im_c"), 0.0)?,
                                number(c, &k("im_d"), 0.0)?,
                            ],
                            pz_sin: crate::fast_sin::sin(ang),
                            pz_cos: crate::fast_sin::cos(ang),
                        })
                    };
                let index = glitchy2.len();
                glitchy2.push(Glitchy2 {
                    mode: number(c, "glitchy2_mode", 0.0)?.clamp(0.0, 1.0) as i32,
                    quads: [
                        parse_quad("lr", 1.0)?,
                        parse_quad("ur", -1.0)?,
                        parse_quad("ll", -1.0)?,
                        parse_quad("ul", 1.0)?,
                    ],
                });
                VariationKind::Glitchy2 { index }
            }
            "pRose3D" => {
                let Some(raw_k) = c.attribute("pRose3D_k") else {
                    return Err("pRose3D requires explicit pRose3D_k (randomized default)".into());
                };
                let k = finite(raw_k, "pRose3D_k")?;
                let cycle = if k == 0.0 {
                    std::f64::consts::TAU / (k + 0.000_001)
                } else {
                    std::f64::consts::TAU / k
                };
                VariationKind::PRose3D(PRose3D {
                    l: number(c, "pRose3D_l", 1.0)?,
                    k,
                    c: number(c, "pRose3D_c", 0.0)?,
                    z1: number(c, "pRose3D_z1", 1.0)?,
                    z2: number(c, "pRose3D_z2", 1.0)?,
                    ref_sc: number(c, "pRose3D_refSc", 1.0)?,
                    opt: number(c, "pRose3D_opt", 1.0)?,
                    opt_sc: number(c, "pRose3D_optSc", 1.0)?,
                    opt3: number(c, "pRose3D_opt3", 0.0)?,
                    transp: number(c, "pRose3D_transp", 0.5)?,
                    dist: number(c, "pRose3D_dist", 1.0)?,
                    wagsc: number(c, "pRose3D_wagsc", 0.0)?,
                    crvsc: number(c, "pRose3D_srvsc", 0.0)?,
                    f: number(c, "pRose3D_f", 3.0)?,
                    wigsc: number(c, "pRose3D_wigsc", 0.0)?,
                    offset: number(c, "pRose3D_offset", 0.0)?,
                    cycle,
                })
            }
            "checkerboard_wf" => {
                let req_f = |name: &str| -> Result<f64, String> {
                    let Some(raw) = c.attribute(name) else {
                        return Err(format!(
                            "checkerboard_wf requires explicit {name} (randomized default)"
                        ));
                    };
                    finite(raw, name)
                };
                let checker_color1 = req_f("checkerboard_wf_checker_color1")?.clamp(0.0, 1.0);
                let checker_color2 = req_f("checkerboard_wf_checker_color2")?.clamp(0.0, 1.0);
                let side_color = req_f("checkerboard_wf_side_color")?.clamp(0.0, 1.0);
                let checker_size = req_f("checkerboard_wf_checker_size")?;
                if checker_size <= 0.0
                    || !(1.0 / checker_size).is_finite()
                    || 1.0 / checker_size >= f64::from(i32::MAX - 1)
                {
                    return Err("checkerboard_wf_checker_size out of supported range".into());
                }
                let displ_amount = number(c, "checkerboard_wf_displ_amount", 0.05)?;
                let side_area = 4.0 * displ_amount;
                let side_prob = side_area / (1.0 + side_area);
                let mut max_checks = ftoi(1.0 / checker_size);
                if f64::from(max_checks) * checker_size >= 1.0 {
                    max_checks -= 1;
                }
                if max_checks == i32::MAX {
                    return Err("checkerboard_wf_checker_size out of supported range".into());
                }
                VariationKind::CheckerboardWf(CheckerboardWf {
                    position: number(c, "checkerboard_wf_position", 3.0)?,
                    size: number(c, "checkerboard_wf_size", 10.0)?,
                    axis: ftoi(number(c, "checkerboard_wf_axis", 2.0)?).clamp(0, 2),
                    displ_amount,
                    checker_color1,
                    checker_color2,
                    side_color,
                    checker_size,
                    with_sides: ftoi(number(c, "checkerboard_wf_with_sides", 1.0)?).clamp(0, 1),
                    side_prob,
                    max_checks,
                })
            }
            "juliascope3Db" => {
                let Some(raw_pow) = c.attribute("juliascope3Db_power") else {
                    return Err(
                        "juliascope3Db requires explicit juliascope3Db_power (randomized default)"
                            .into(),
                    );
                };
                let power = finite(raw_pow, "juliascope3Db_power")?;
                let dist = number(c, "juliascope3Db_dist", 1.0)?;
                let abs_power = ftoi(power).wrapping_abs();
                if abs_power <= 0 {
                    return Err("juliascope3Db requires nonzero integer absPower".into());
                }
                VariationKind::JuliaScope3Db(JuliaScope3Db {
                    power,
                    abs_power,
                    c_power: dist / power * 0.5,
                    r_type: number(c, "juliascope3Db_type", 0.0)?.clamp(0.0, 1.0) as i32,
                    warp: number(c, "juliascope3Db_warp", 0.0)?,
                    za: number(c, "juliascope3Db_za", 1.0)?,
                    zb: number(c, "juliascope3Db_zb", 1.0)?,
                    zamount: number(c, "juliascope3Db_zamount", 1.0)?,
                    zdist: number(c, "juliascope3Db_zdist", 1.0)?,
                    mode: number(c, "juliascope3Db_mode", 0.0)?.clamp(0.0, 1.0) as i32,
                    wave1: number(c, "juliascope3Db_wave1", 1.0)?,
                    wave2: number(c, "juliascope3Db_wave2", 1.0)?,
                })
            }
            #[allow(clippy::approx_constant)]
            "vibration2" => VariationKind::Vibration2(Vibration2 {
                dir: number(c, "vibration2_dir", 0.0)?,
                angle: number(c, "vibration2_angle", 1.5708)?,
                freq: number(c, "vibration2_freq", 1.0)?,
                amp: number(c, "vibration2_amp", 0.25)?,
                phase: number(c, "vibration2_phase", 0.0)?,
                dir2: number(c, "vibration2_dir2", 1.5708)?,
                angle2: number(c, "vibration2_angle2", 1.5708)?,
                freq2: number(c, "vibration2_freq2", 1.0)?,
                amp2: number(c, "vibration2_amp2", 0.25)?,
                phase2: number(c, "vibration2_phase2", 0.0)?,
                dm: number(c, "vibration2_dm", 0.0)?,
                dmfreq: number(c, "vibration2_dmfreq", 0.1)?,
                tm: number(c, "vibration2_tm", 0.0)?,
                tmfreq: number(c, "vibration2_tmfreq", 0.1)?,
                fm: number(c, "vibration2_fm", 0.0)?,
                fmfreq: number(c, "vibration2_fmfreq", 0.1)?,
                am: number(c, "vibration2_am", 0.0)?,
                amfreq: number(c, "vibration2_amfreq", 0.1)?,
                d2m: number(c, "vibration2_d2m", 0.0)?,
                d2mfreq: number(c, "vibration2_d2mfreq", 0.1)?,
                t2m: number(c, "vibration2_t2m", 0.0)?,
                t2mfreq: number(c, "vibration2_t2mfreq", 0.1)?,
                f2m: number(c, "vibration2_f2m", 0.0)?,
                f2mfreq: number(c, "vibration2_f2mfreq", 0.1)?,
                a2m: number(c, "vibration2_a2m", 0.0)?,
                a2mfreq: number(c, "vibration2_a2mfreq", 0.1)?,
            }),
            "dc_gnarly" => VariationKind::DcGnarly(DcGnarly {
                mode: ftoi(number(c, "dc_gnarly_mode", 1.0)?).clamp(0, 8),
                scalex: number(c, "dc_gnarly_scalex", 0.05)?,
                scaley: number(c, "dc_gnarly_scaley", 0.05)?,
                freqx1: number(c, "dc_gnarly_freqx1", 3.5)?,
                freqy1: number(c, "dc_gnarly_freqy1", 3.5)?,
                freqx2: number(c, "dc_gnarly_freqx2", 2.0)?,
                freqy2: number(c, "dc_gnarly_freqy2", 2.0)?,
                freqx3: number(c, "dc_gnarly_freqx3", 5.0)?,
                freqy3: number(c, "dc_gnarly_freqy3", 5.0)?,
                dc: ftoi(number(c, "dc_gnarly_dc", 1.0)?).clamp(0, 1),
                color1: number(c, "dc_gnarly_color1", 5.0)?,
                color2: number(c, "dc_gnarly_color2", 5.0)?,
                fmag: number(c, "dc_gnarly_fmag", 1.0)?.clamp(0.05, 1.0),
                distort: number(c, "dc_gnarly_distort", 0.0)?,
                blur: number(c, "dc_gnarly_blur", 5.0)?,
                scale_z: number(c, "dc_gnarly_scale_z", 0.0)?,
                offset_z: number(c, "dc_gnarly_offset_z", 0.0)?,
                reset_z: ftoi(number(c, "dc_gnarly_reset_z", 0.0)?).clamp(0, 1),
            }),
            "dc_kaleidotile" => {
                let speed1 = number(c, "dc_kaleidotile_speed1", 0.0)?;
                let speed2 = number(c, "dc_kaleidotile_speed2", 0.0)?;
                let color1 = number(c, "dc_kaleidotile_color1", 0.0)?;
                let color2 = number(c, "dc_kaleidotile_color2", 1.0)?;
                VariationKind::DcKaleidotile(DcKaleidotile {
                    q: number(c, "dc_kaleidotile_pull", -1.5)?,
                    w: number(c, "dc_kaleidotile_rotate", 0.0)?,
                    e: number(c, "dc_kaleidotile_line_up", 1.0)?,
                    r: number(c, "dc_kaleidotile_x", 0.0)?,
                    t: number(c, "dc_kaleidotile_y", 0.0)?,
                    c11: (1.0 + speed1) / 2.0,
                    c12: color1 * (1.0 - speed1) / 2.0,
                    c21: (1.0 + speed2) / 2.0,
                    c22: color2 * (1.0 - speed2) / 2.0,
                })
            }
            "ngon" => VariationKind::Ngon(NgonVar {
                circle: number(c, "ngon_circle", 1.0)?,
                corners: number(c, "ngon_corners", 2.0)?,
                power: number(c, "ngon_power", 3.0)?,
                sides: number(c, "ngon_sides", 5.0)?,
            }),
            "gridout3D" => VariationKind::Gridout3D(Gridout3D {
                xx: number(c, "gridout3D_xx", 1.0)?,
                yy: number(c, "gridout3D_yy", 1.0)?,
                xa: number(c, "gridout3D_xa", 1.0)?,
                xb: number(c, "gridout3D_xb", 0.0)?,
                xc: number(c, "gridout3D_xc", 1.0)?,
                xd: number(c, "gridout3D_xd", 0.0)?,
                xe: number(c, "gridout3D_xe", 1.0)?,
                xf: number(c, "gridout3D_xf", 0.0)?,
                xg: number(c, "gridout3D_xg", 1.0)?,
                xh: number(c, "gridout3D_xh", 0.0)?,
                ya: number(c, "gridout3D_ya", 0.0)?,
                yb: number(c, "gridout3D_yb", 1.0)?,
                yc: number(c, "gridout3D_yc", 0.0)?,
                yd: number(c, "gridout3D_yd", 1.0)?,
                ye: number(c, "gridout3D_ye", 0.0)?,
                yf: number(c, "gridout3D_yf", 1.0)?,
                yg: number(c, "gridout3D_yg", 0.0)?,
                yh: number(c, "gridout3D_yh", 1.0)?,
                za: number(c, "gridout3D_za", 0.0)?,
                zb: number(c, "gridout3D_zb", 0.0)?,
                zc: number(c, "gridout3D_zc", 0.0)?,
                zd: number(c, "gridout3D_zd", 0.0)?,
                ze: number(c, "gridout3D_ze", 1.0)?,
                zf: number(c, "gridout3D_zf", 1.0)?,
                zg: number(c, "gridout3D_zg", 1.0)?,
                zh: number(c, "gridout3D_zh", 1.0)?,
            }),
            "rhodonea" => {
                let mut kn = number(c, "rhodonea_knumer", 3.0)?;
                let mut kd = number(c, "rhodonea_kdenom", 4.0)?;
                let k = kn / kd;
                let radial_offset = number(c, "rhodonea_radial_offset", 0.0)?;
                let mode_clamp = |raw: f64| {
                    let m = raw.floor() as i32;
                    if !(0..=6).contains(&m) {
                        0
                    } else {
                        m
                    }
                };
                let inner_mode = mode_clamp(number(c, "rhodonea_inner_mode", 1.0)?);
                let outer_mode = mode_clamp(number(c, "rhodonea_outer_mode", 1.0)?);
                let inner_spread = number(c, "rhodonea_inner_spread", 0.0)?;
                let outer_spread = number(c, "rhodonea_outer_spread", 0.0)?;
                let fill = number(c, "rhodonea_fill", 0.0)?;
                let cycles_param = number(c, "rhodonea_cycles", 0.0)?;
                let metacycles = number(c, "rhodonea_metacycles", 1.0)?;
                let cycles_to_close = if k % 1.0 == 0.0 {
                    if k % 2.0 == 0.0
                        || radial_offset != 0.0
                        || inner_spread != 0.0
                        || outer_spread != 0.0
                        || fill != 0.0
                    {
                        1.0
                    } else {
                        0.5
                    }
                } else if kn % 1.0 == 0.0 && kd % 1.0 == 0.0 {
                    let mut a = (kn as i64).unsigned_abs();
                    let mut b = (kd as i32 as i64).unsigned_abs();
                    while b != 0 {
                        let t = a % b;
                        a = b;
                        b = t;
                    }
                    let g = (a as i32) as f64;
                    if g != 1.0 && g != 0.0 {
                        kn /= g;
                        kd /= g;
                    }
                    if kn % 2.0 == 0.0 || kd % 2.0 == 0.0 {
                        kd
                    } else {
                        kd / 2.0
                    }
                } else {
                    16.0
                };
                let cycles = if cycles_param == 0.0 {
                    cycles_to_close * metacycles
                } else {
                    cycles_param
                };
                VariationKind::Rhodonea(Rhodonea {
                    k,
                    radial_offset,
                    inner_mode,
                    outer_mode,
                    inner_spread,
                    outer_spread,
                    inner_spread_ratio: number(c, "rhodonea_inner_spread_ratio", 1.0)?,
                    outer_spread_ratio: number(c, "rhodonea_outer_spread_ratio", 1.0)?,
                    spread_split: number(c, "rhodonea_spread_split", 1.0)?,
                    cycles,
                    cycles_to_close,
                    cycle_offset: number(c, "rhodonea_cycle_offset", 0.0)?,
                    metacycle_expansion: number(c, "rhodonea_metacycle_expansion", 0.0)?,
                    fill,
                })
            }
            "hourglass3D" => {
                let Some(raw_mh) = c.attribute("hourglass3D_maxheight") else {
                    return Err(
                        "hourglass3D requires explicit hourglass3D_maxheight (randomized default)"
                            .into(),
                    );
                };
                let maxheight = finite(raw_mh, "hourglass3D_maxheight")?.max(0.1);
                let kx = number(c, "hourglass3D_kx", 1.0)?.max(1.0e-8);
                let ky = number(c, "hourglass3D_ky", 1.0)?.max(1.0e-8);
                let kz = number(c, "hourglass3D_kz", 1.0)?.max(1.0e-8);
                let limit = if number(c, "hourglass3D_limit", 1.0)? <= 1.0e-8 {
                    0
                } else {
                    1
                };
                let zero = if number(c, "hourglass3D_zero", 0.0)? <= 1.0e-8 {
                    0
                } else {
                    1
                };
                let r = maxheight / ky;
                let h = crate::fast_sqrt::sqrt(1.0 + r * r);
                let hb = crate::fast_sqrt::sqrt(h * h - 1.0);
                VariationKind::Hourglass3D(Hourglass3D {
                    kx,
                    ky,
                    kz,
                    h,
                    hb,
                    limit,
                    zero,
                })
            }
            "jubiQ" => {
                let Some(raw_pow) = c.attribute("jubiQ_power") else {
                    return Err("jubiQ requires explicit jubiQ_power (randomized default)".into());
                };
                let power = ftoi(finite(raw_pow, "jubiQ_power")?);
                let abs_n = power.wrapping_abs();
                if abs_n <= 0 {
                    return Err("jubiQ requires nonzero power".into());
                }
                let dist = number(c, "jubiQ_dist", 1.0)?;
                VariationKind::JubiQ(JubiQ {
                    power,
                    abs_n,
                    c_n: dist / f64::from(power) * 0.5,
                    abs_power: f64::from(power).abs(),
                    c_power: (1.0 / f64::from(power) - 1.0) * 0.5,
                    a: number(c, "jubiQ_a", 1.0)?,
                    b: number(c, "jubiQ_b", 0.0)?,
                    c: number(c, "jubiQ_c", 0.0)?,
                    d: number(c, "jubiQ_d", 1.0)?,
                    e: number(c, "jubiQ_e", 0.0)?,
                    f: number(c, "jubiQ_f", 0.0)?,
                    qa: [
                        number(c, "jubiQ_qat", 0.0)?,
                        number(c, "jubiQ_qax", 0.0)?,
                        number(c, "jubiQ_qay", 0.0)?,
                        number(c, "jubiQ_qaz", 0.0)?,
                    ],
                    qb: [
                        number(c, "jubiQ_qbt", 0.0)?,
                        number(c, "jubiQ_qbx", 0.0)?,
                        number(c, "jubiQ_qby", 0.0)?,
                        number(c, "jubiQ_qbz", 0.0)?,
                    ],
                    qc: [
                        number(c, "jubiQ_qct", 0.0)?,
                        number(c, "jubiQ_qcx", 0.0)?,
                        number(c, "jubiQ_qcy", 0.0)?,
                        number(c, "jubiQ_qcz", 0.0)?,
                    ],
                    qd: [
                        number(c, "jubiQ_qdt", 1.0)?,
                        number(c, "jubiQ_qdx", 0.0)?,
                        number(c, "jubiQ_qdy", 0.0)?,
                        number(c, "jubiQ_qdz", 0.0)?,
                    ],
                    zmode: number(c, "jubiQ_zmode", 0.0)?.clamp(0.0, 2.0) as i32,
                })
            }
            "exp_multi" => VariationKind::ExpMulti(ExpMulti {
                re: number(c, "exp_multi_re", 1.0)?,
                im: number(c, "exp_multi_im", 0.0)?,
                re_add: number(c, "exp_multi_re_add", 0.0)?,
                im_add: number(c, "exp_multi_im_add", 0.0)?,
                sqr: number(c, "exp_multi_sqr", 0.0)?,
                asech: number(c, "exp_multi_asech", 0.0)?,
                acosech: number(c, "exp_multi_acosech", 0.0)?,
                acoth: number(c, "exp_multi_acoth", 1.0)?,
            }),
            "sqrt_acosh" => VariationKind::SqrtAcosh,
            "sqrt_asinh" => VariationKind::SqrtAsinh,
            "sqrt_asech" => VariationKind::SqrtAsech,
            "sec2_bs" => VariationKind::Sec2Bs([
                number(c, "sec2_bs_x1", 1.25)?,
                number(c, "sec2_bs_x2", 0.75)?,
                number(c, "sec2_bs_y1", 1.5)?,
                number(c, "sec2_bs_y2", 0.5)?,
            ]),
            "twintrian" => VariationKind::Twintrian,
            "curliecue2" => VariationKind::Curliecue2 {
                seed: number(c, "curliecue2_seed", 1000.0)? as i32,
            },
            "whitney_umbrella" => VariationKind::WhitneyUmbrella,
            "cosq" => VariationKind::Cosq,
            "npolar" => {
                let parity = ftoi(number(c, "npolar_parity", 0.0)?);
                let n = ftoi(number(c, "npolar_n", 1.0)?);
                let nnz = if n == 0 { 1 } else { n };
                let abs_n = nnz.wrapping_abs();
                if abs_n <= 0 {
                    return Err("npolar_n out of range".into());
                }
                VariationKind::NPolar(NPolar {
                    parity,
                    nnz,
                    is_odd: parity.wrapping_abs() % 2,
                    abs_n,
                    cn: 1.0 / f64::from(nnz) / 2.0,
                })
            }
            "cylinder2" => VariationKind::Cylinder2,
            "apollony" => VariationKind::Apollony,
            "panorama2" => VariationKind::Panorama2,
            "coth" => VariationKind::Coth,
            "bi_linear" => VariationKind::BiLinear,
            "dc_linear" => {
                let scale = number(c, "dc_linear_scale", 0.8)?;
                VariationKind::DcLinear {
                    offset: number(c, "dc_linear_offset", 0.0)?,
                    angle: number(c, "dc_linear_angle", 0.3)?,
                    ldcs: 1.0 / if scale == 0.0 { 10.0e-6 } else { scale },
                }
            }
            "julia3Dq" => {
                let Some(raw_pow) = c.attribute("julia3Dq_power") else {
                    return Err(
                        "julia3Dq requires explicit julia3Dq_power (randomized default)".into(),
                    );
                };
                let power = ftoi(finite(raw_pow, "julia3Dq_power")?);
                let divisor = ftoi(number(c, "julia3Dq_divisor", 2.0)?);
                let inv_power = f64::from(divisor) / f64::from(power);
                VariationKind::Julia3Dq {
                    inv_power,
                    abs_inv_power: inv_power.abs(),
                    half_inv_power: 0.5 * inv_power - 0.5,
                    inv_power_2pi: std::f64::consts::TAU / f64::from(power),
                }
            }
            "rings2" => {
                let val = number(c, "rings2_val", 0.01)?;
                VariationKind::Rings2 {
                    dx: val * val + 1.0e-8,
                }
            }
            "jac_sn" => VariationKind::JacSn {
                k: number(c, "jac_sn_k", 0.5)?.clamp(-1.0, 1.0),
            },
            "fibonacci2" => VariationKind::Fibonacci2 {
                sc: number(c, "fibonacci2_sc", 1.0)?,
                sc2: number(c, "fibonacci2_sc2", 1.0)?,
            },
            "stwin" => VariationKind::STwin(STwin {
                distort: number(c, "stwin_distort", 1.0)?,
                offset_xy: number(c, "stwin_offset_xy", 0.0)?,
                offset_x2: number(c, "stwin_offset_x2", 0.0)?,
                offset_y2: number(c, "stwin_offset_y2", 0.0)?,
            }),
            "post_bwraps2" => {
                let cellsize = number(c, "post_bwraps2_cellsize", 1.0)?;
                let space = number(c, "post_bwraps2_space", 0.0)?;
                let gain = number(c, "post_bwraps2_gain", 2.0)?;
                let radius = 0.5 * (cellsize / (1.0 + space * space));
                let g2 = gain * gain / cellsize + 1.0e-6;
                let mut max_bubble = g2 * radius;
                if max_bubble > 2.0 {
                    max_bubble = 1.0;
                } else {
                    max_bubble *= 1.0 / ((max_bubble * max_bubble) / 4.0 + 1.0);
                }
                VariationKind::PostBWraps2(PostBWraps2 {
                    cellsize,
                    inner_twist: number(c, "post_bwraps2_inner_twist", 0.0)?,
                    outer_twist: number(c, "post_bwraps2_outer_twist", 0.0)?,
                    g2,
                    r2: radius * radius,
                    rfactor: radius / max_bubble,
                })
            }
            "tangent3D" => VariationKind::Tangent3D,
            "rays3" => VariationKind::Rays3,
            "sinh" => VariationKind::SinhVar,
            "colorscale_wf" => VariationKind::ColorScaleWf(PostColorScaleWf {
                scale_x: number(c, "colorscale_wf_scale_x", 0.0)?,
                scale_y: number(c, "colorscale_wf_scale_y", 0.0)?,
                scale_z: number(c, "colorscale_wf_scale_z", 0.5)?,
                offset_z: number(c, "colorscale_wf_offset_z", 0.0)?,
                reset_z: number(c, "colorscale_wf_reset_z", 0.0)?,
                sides: number(c, "colorscale_wf_sides", 0.0)?,
            }),
            "ennepers" => VariationKind::Ennepers,
            #[allow(clippy::approx_constant)]
            "log_apo" => {
                let base = number(c, "log_apo_base", 2.718_281_828_459_05)?;
                VariationKind::LogApo {
                    denom: 0.5 / crate::java_log::log(base),
                }
            }
            "rose_wf" => VariationKind::RoseWf {
                amp: number(c, "rose_wf_amp", 0.5)?,
                waves: ftoi(number(c, "rose_wf_waves", 4.0)?),
                filled: number(c, "rose_wf_filled", 0.85)?,
            },
            "csch" => VariationKind::Csch,
            "atan" => {
                let mode_raw = if let Some(raw) = c.attribute("atan_Mode") {
                    finite(raw, "atan_Mode")?
                } else if let Some(raw) = elem.attribute("atanMode") {
                    finite(raw, "atanMode")?
                } else {
                    0.0
                };
                let stretch = if let Some(raw) = c.attribute("atan_Stretch") {
                    finite(raw, "atan_Stretch")?
                } else if let Some(raw) = elem.attribute("atanStretch") {
                    finite(raw, "atanStretch")?
                } else {
                    1.0
                };
                VariationKind::AtanVar {
                    mode: ftoi(mode_raw).clamp(0, 2),
                    stretch,
                }
            }
            "bent2" => VariationKind::Bent2 {
                x: number(c, "bent2_x", 1.0)?,
                y: number(c, "bent2_y", 1.0)?,
            },
            "blade" => VariationKind::Blade,
            "bulge" => VariationKind::Bulge {
                n: number(c, "bulge_N", 2.0)?,
            },
            "cone" => VariationKind::Cone(ConeVar {
                radius1: number(c, "cone_radius1", 0.5)?,
                radius2: number(c, "cone_radius2", 1.0)?,
                size1: number(c, "cone_size1", 0.5)?,
                size2: number(c, "cone_size2", 2.0)?,
                ywave: number(c, "cone_ywave", 1.0)?,
                xwave: number(c, "cone_xwave", 1.0)?,
                height: number(c, "cone_height", 1.0)?,
                warp: number(c, "cone_warp", 1.0)?,
                weight: number(c, "cone_weight", 2.0)?,
            }),
            "cosine" => VariationKind::Cosine,
            "cot" => VariationKind::Cot,
            "coshq" => VariationKind::Coshq,
            "edisc" => VariationKind::EDisc,
            "ex" => VariationKind::Ex,
            "exp" => VariationKind::ExpVar,
            "exponential" => VariationKind::Exponential,
            "fan" => VariationKind::Fan,
            "flipy" => VariationKind::FlipY,
            "idisc" => VariationKind::IDisc,
            "ovoid" => VariationKind::Ovoid {
                x: number(c, "ovoid_x", 0.94)?,
                y: number(c, "ovoid_y", 0.94)?,
            },
            "popcorn2" => VariationKind::Popcorn2 {
                x: number(c, "popcorn2_x", 1.0)?,
                y: number(c, "popcorn2_y", 0.5)?,
                c: number(c, "popcorn2_c", 1.5)?,
            },
            "popcorn2_3D" => VariationKind::Popcorn23D([
                number(c, "popcorn2_3D_x", 0.1)?,
                number(c, "popcorn2_3D_y", 0.1)?,
                number(c, "popcorn2_3D_z", 0.1)?,
                number(c, "popcorn2_3D_c", 3.0)?,
            ]),
            "pre_rotate_x" => VariationKind::PreRotateX,
            "pre_rotate_y" => VariationKind::PreRotateY,
            "hypertile" => {
                let p_val = ftoi(number(c, "hypertile_p", 3.0)?).max(3);
                let q_val = ftoi(number(c, "hypertile_q", 7.0)?).max(3);
                let n_val = ftoi(number(c, "hypertile_n", 1.0)?).max(0);
                let pa = std::f64::consts::TAU / f64::from(p_val);
                let qa = std::f64::consts::TAU / f64::from(q_val);
                let r_raw = (1.0 - crate::fast_sin::cos(pa))
                    / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa))
                    + 1.0;
                let r = if r_raw > 0.0 {
                    1.0 / crate::fast_sqrt::sqrt(r_raw)
                } else {
                    1.0
                };
                let a = f64::from(n_val) * pa;
                VariationKind::Hypertile {
                    re: r * crate::fast_sin::cos(a),
                    im: r * crate::fast_sin::sin(a),
                }
            }
            "hypertile1" | "hypertile2" => {
                let is_2 = canon_name.as_ref() == "hypertile2";
                let p_val = ftoi(number(
                    c,
                    if is_2 { "hypertile2_p" } else { "hypertile1_p" },
                    3.0,
                )?)
                .max(3);
                let q_val = ftoi(number(
                    c,
                    if is_2 { "hypertile2_q" } else { "hypertile1_q" },
                    7.0,
                )?)
                .max(3);
                let pa = std::f64::consts::TAU / f64::from(p_val);
                let qa = std::f64::consts::TAU / f64::from(q_val);
                let r2 = 1.0
                    - (crate::fast_sin::cos(pa) - 1.0)
                        / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                let r = if r2 > 0.0 {
                    1.0 / crate::fast_sqrt::sqrt(r2)
                } else {
                    1.0
                };
                if is_2 {
                    VariationKind::Hypertile2 { pa, r }
                } else {
                    VariationKind::Hypertile1 { pa, r }
                }
            }
            "hypertile3D" => {
                let p_val = ftoi(number(c, "hypertile3D_p", 3.0)?).max(3);
                let q_val = ftoi(number(c, "hypertile3D_q", 7.0)?).max(3);
                let n_val = ftoi(number(c, "hypertile3D_n", 0.0)?).max(0);
                let pa = std::f64::consts::TAU / f64::from(p_val);
                let qa = std::f64::consts::TAU / f64::from(q_val);
                let r_raw = -(crate::fast_sin::cos(pa) - 1.0)
                    / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
                let r = if r_raw > 0.0 {
                    1.0 / crate::fast_sqrt::sqrt(1.0 + r_raw)
                } else {
                    1.0
                };
                let na = f64::from(n_val) * pa;
                let cx = r * crate::fast_sin::cos(na);
                let cy = r * crate::fast_sin::sin(na);
                VariationKind::Hypertile3D(Hypertile3Db {
                    c2x: 2.0 * cx,
                    c2y: 2.0 * cy,
                    c2: cx * cx + cy * cy,
                    s2x: 1.0 + cx * cx - cy * cy,
                    s2y: 1.0 + cy * cy - cx * cx,
                    s2z: 1.0 - cy * cy - cx * cx,
                    cx,
                    cy,
                })
            }
            "mcarpet" => VariationKind::MCarpet {
                x: number(c, "mcarpet_x", 1.0)?,
                y: number(c, "mcarpet_y", 0.75)?,
                twist: number(c, "mcarpet_twist", 0.5)?,
                tilt: number(c, "mcarpet_tilt", -0.25)?,
            },
            "bsplit" => VariationKind::BSplit {
                x: number(c, "bsplit_x", 0.0)?,
                y: number(c, "bsplit_y", 0.0)?,
            },
            "arcsinh" => VariationKind::Arcsinh,
            "arcsech2" => VariationKind::Arcsech2,
            "coth2_bs" => VariationKind::Coth2Bs([
                number(c, "coth2_bs_x1", 2.0)?,
                number(c, "coth2_bs_x2", 2.0)?,
                number(c, "coth2_bs_y1", 2.0)?,
                number(c, "coth2_bs_y2", 2.0)?,
            ]),
            "exp2_bs" => VariationKind::Exp2Bs([
                number(c, "exp2_bs_x1", 1.0)?,
                number(c, "exp2_bs_y1", 1.0)?,
                number(c, "exp2_bs_y2", 1.0)?,
            ]),
            "disc3" => VariationKind::Disc3(Disc3 {
                a: number(c, "disc3_a", 1.0)?,
                b: number(c, "disc3_b", 1.0)?,
                c: number(c, "disc3_c", 1.0)?,
                d: number(c, "disc3_d", 1.0)?,
                e: number(c, "disc3_e", 1.0)?,
                f: number(c, "disc3_f", 1.0)?,
                g: number(c, "disc3_g", 1.0)?,
                h: number(c, "disc3_h", 1.0)?,
            }),
            "disc3d" => VariationKind::Disc3D {
                pi: number(c, "disc3d_pi", std::f64::consts::PI)?,
            },
            "pre_disc3d" => VariationKind::PreDisc3D {
                pi: number(c, "pre_disc3d_pi", std::f64::consts::PI)?,
            },
            "attractor_flow" => {
                let mut af = AttractorFlow {
                    attractor_mode: 0,
                    wave_mode: 0,
                    z_mode: 0,
                    y_scale: -1.7,
                    x_scale: 1.8,
                    z_scale: 1.5,
                    x_amplitude: -0.5,
                    y_amplitude: -1.9,
                    z_amplitude: 1.2,
                    freq_x: 1.0,
                    freq_y: 1.0,
                    phase_x: 0.0,
                    phase_y: 0.0,
                };
                if let Some(raw) = c.attribute("attractor_flow_preset") {
                    match finite(raw, "attractor_flow_preset")? as i32 {
                        1 => {
                            af.attractor_mode = 0;
                            af.wave_mode = 0;
                            af.z_mode = 0;
                            af.y_scale = -1.7;
                            af.x_scale = 1.8;
                            af.x_amplitude = -0.5;
                            af.y_amplitude = -1.9;
                            af.freq_x = 1.0;
                            af.freq_y = 1.0;
                            af.phase_x = 0.0;
                            af.phase_y = 0.0;
                        }
                        2 => {
                            af.attractor_mode = 1;
                            af.wave_mode = 1;
                            af.z_mode = 0;
                            af.y_scale = -2.0;
                            af.x_scale = -2.0;
                            af.x_amplitude = 1.2;
                            af.y_amplitude = -1.9;
                        }
                        3 => {
                            af.attractor_mode = 2;
                            af.wave_mode = 2;
                            af.z_mode = 0;
                            af.y_scale = 1.6;
                            af.x_scale = -1.9;
                            af.x_amplitude = 1.2;
                            af.y_amplitude = -1.8;
                        }
                        4 => {
                            af.attractor_mode = 0;
                            af.wave_mode = 0;
                            af.z_mode = 1;
                            af.y_scale = 1.2;
                            af.x_scale = 1.2;
                            af.z_scale = 1.4;
                            af.x_amplitude = -1.8;
                            af.y_amplitude = -1.3;
                            af.z_amplitude = 1.1;
                        }
                        _ => {}
                    }
                }
                for a in elem.attributes() {
                    let (cn, a_inst) = strip_index(a.name());
                    if a_inst != inst {
                        continue;
                    }
                    let Some(param) = cn.strip_prefix("attractor_flow_") else {
                        continue;
                    };
                    if param == "fx_priority" || param == "preset" {
                        continue;
                    }
                    let v = finite(a.value(), a.name())?;
                    match param {
                        "attractorMode" => af.attractor_mode = v as i32,
                        "waveMode" => af.wave_mode = v as i32,
                        "zMode" => af.z_mode = v as i32,
                        "yScale" => af.y_scale = v,
                        "xScale" => af.x_scale = v,
                        "zScale" => af.z_scale = v,
                        "xAmplitude" => af.x_amplitude = v,
                        "yAmplitude" => af.y_amplitude = v,
                        "zAmplitude" => af.z_amplitude = v,
                        "freqX" => af.freq_x = v,
                        "freqY" => af.freq_y = v,
                        "phaseX" => af.phase_x = v,
                        "phaseY" => af.phase_y = v,
                        _ => {}
                    }
                }
                VariationKind::AttractorFlow(af)
            }
            "ho" => VariationKind::Ho {
                xpow: number(c, "ho_xpow", 3.0)?,
                ypow: number(c, "ho_ypow", 3.0)?,
                zpow: number(c, "ho_zpow", 3.0)?,
            },
            "xheart" => {
                if let Some(raw) = c.attribute("xheart_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid xheart_description hex".into());
                    }
                }
                VariationKind::XHeart {
                    angle: number(c, "xheart_angle", 0.0)?,
                    ratio: number(c, "xheart_ratio", 0.0)?,
                }
            }
            "stripes" => VariationKind::Stripes {
                space: number(c, "stripes_space", 0.2)?,
                warp: number(c, "stripes_warp", 0.6)?,
            },
            "post_dcztransl" => {
                let x0_raw = number(c, "post_dcztransl_x0", 0.0)?.clamp(0.0, 1.0);
                let x1_raw = number(c, "post_dcztransl_x1", 1.0)?.clamp(0.0, 1.0);
                let x0 = if x0_raw < x1_raw { x0_raw } else { x1_raw };
                let x1 = if x0_raw > x1_raw { x0_raw } else { x1_raw };
                let diff = x1 - x0;
                VariationKind::PostDczTransl {
                    x0,
                    x1_m_x0: if diff == 0.0 { 1.0e-300 } else { diff },
                    factor: number(c, "post_dcztransl_factor", 1.0)?,
                    overwrite: ftoi(number(c, "post_dcztransl_overwrite", 1.0)?).clamp(0, 1) != 0,
                    clamp: ftoi(number(c, "post_dcztransl_clamp", 0.0)?).clamp(0, 1) != 0,
                }
            }
            "roundspher3D" => VariationKind::RoundSpher3D,
            "oscilloscope" => {
                let osc = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("oscilloscope_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::Oscilloscope(Oscilloscope {
                    separation: osc("separation", "oscope_separation", 1.0)?,
                    frequency: osc("frequency", "oscope_frequency", std::f64::consts::PI)?,
                    amplitude: osc("amplitude", "oscope_amplitude", 1.0)?,
                    damping: osc("damping", "oscope_damping", 0.0)?,
                })
            }
            "oscilloscope2" => {
                let osc = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("oscilloscope2_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::Oscilloscope2(Oscilloscope2 {
                    separation: osc("separation", "osco2_separation", 1.0)?,
                    frequencyx: osc("frequencyx", "osco2_frequencyx", std::f64::consts::PI)?,
                    frequencyy: osc("frequencyy", "osco2_frequencyy", std::f64::consts::PI)?,
                    amplitude: osc("amplitude", "osco2_amplitude", 1.0)?,
                    perturbation: osc("perturbation", "osco2_perturbation", 1.0)?,
                    damping: osc("damping", "osco2_damping", 0.0)?,
                })
            }
            "post_bulbtorus_crop" => VariationKind::PostBulbTorusCrop(PostBulbTorusCrop {
                power1: number(c, "post_bulbtorus_crop_power1", 9.0)?,
                power2: number(c, "post_bulbtorus_crop_power2", 9.0)?,
                iterations: ftoi(number(c, "post_bulbtorus_crop_iterations", 12.0)?).clamp(0, 250),
                bailout: number(c, "post_bulbtorus_crop_bailout", 16.0)?,
                scalex: number(c, "post_bulbtorus_crop_scaleX", 1.0)?,
                scaley: number(c, "post_bulbtorus_crop_scaleY", 1.0)?,
                scalez: number(c, "post_bulbtorus_crop_ScaleZ", 1.0)?,
                pcolor: number(c, "post_bulbtorus_crop_color", 1.0)?,
            }),
            "minkQM" => VariationKind::MinkQM(MinkQM {
                a: number(c, "minkQM_a", 1.0)?,
                b: number(c, "minkQM_b", 1.0)?,
                c: number(c, "minkQM_c", 1.0)?,
                dd: number(c, "minkQM_dd", 1.0)?,
                e: number(c, "minkQM_e", 0.5)?,
                f: ftoi(number(c, "minkQM_f", 20.0)?).clamp(1, 50),
            }),
            "invpolar" => VariationKind::InvPolar,
            "crop_triangle" => VariationKind::CropTriangle(CropTriangle {
                x1: number(c, "crop_triangle_x1", 0.0)?,
                y1: number(c, "crop_triangle_y1", 0.5)?,
                x2: number(c, "crop_triangle_x2", 0.5)?,
                y2: number(c, "crop_triangle_y2", 0.5)?,
                x3: number(c, "crop_triangle_x3", 0.0)?,
                y3: number(c, "crop_triangle_y3", -0.5)?,
            }),
            "crop_vesica" => VariationKind::CropVesica {
                width: number(c, "crop_vesica_width", 0.2)?,
                height: number(c, "crop_vesica_height", 0.1)?,
                invert: (number(c, "crop_vesica_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            },
            "circleLinear" => VariationKind::CircleLinear(CircleLinear {
                sc: number(c, "circleLinear_Sc", 1.0)?,
                k: number(c, "circleLinear_K", 0.5)?,
                dens1: number(c, "circleLinear_Dens1", 0.5)?,
                dens2: number(c, "circleLinear_Dens2", 0.5)?,
                reverse: number(c, "circleLinear_Reverse", 1.0)?,
                seed: ftoi(number(c, "circleLinear_Seed", 0.0)?),
            }),
            "y" | "z" => {
                let is_z = canon_name.as_ref() == "z";
                let pfx = if is_z { "z" } else { "y" };
                let Some(raw_hyp) = c.attribute(&format!("{pfx}_hypergon")) else {
                    return Err(format!(
                        "{pfx} requires explicit {pfx}_hypergon (randomized default)"
                    ));
                };
                let Some(raw_star) = c.attribute(&format!("{pfx}_star")) else {
                    return Err(format!(
                        "{pfx} requires explicit {pfx}_star (randomized default)"
                    ));
                };
                let yz = YZVar {
                    hypergon: finite(raw_hyp, &format!("{pfx}_hypergon"))?,
                    hypergon_n: ftoi(number(c, &format!("{pfx}_hypergon_n"), 4.0)?).max(3),
                    hypergon_r: number(c, &format!("{pfx}_hypergon_r"), 1.0)?,
                    star: finite(raw_star, &format!("{pfx}_star"))?,
                    star_n: ftoi(number(c, &format!("{pfx}_star_n"), 5.0)?).max(3),
                    star_slope: number(c, &format!("{pfx}_star_slope"), 2.0)?,
                    lituus: number(c, &format!("{pfx}_lituus"), 0.0)?,
                    lituus_a: number(c, &format!("{pfx}_lituus_a"), 1.0)?,
                    super_v: number(c, &format!("{pfx}_super"), 0.0)?,
                    super_m: number(c, &format!("{pfx}_super_m"), 1.0)?,
                    super_n1: number(c, &format!("{pfx}_super_n1"), 1.0)?,
                    super_n2: number(c, &format!("{pfx}_super_n2"), 1.0)?,
                    super_n3: number(c, &format!("{pfx}_super_n3"), 0.0)?,
                };
                if is_z {
                    VariationKind::ZVar(yz)
                } else {
                    VariationKind::YVar(yz)
                }
            }
            "svf" => VariationKind::Svf {
                n: number(c, "svf_n", 2.0)?,
            },
            "gdoffs" => VariationKind::GDOffs(GDOffs {
                delta_x: number(c, "gdoffs_delta_x", 0.0)?,
                delta_y: number(c, "gdoffs_delta_y", 0.0)?,
                area_x: number(c, "gdoffs_area_x", 2.0)?,
                area_y: number(c, "gdoffs_area_y", 2.0)?,
                center_x: number(c, "gdoffs_center_x", 0.0)?,
                center_y: number(c, "gdoffs_center_y", 0.0)?,
                gamma: ftoi(number(c, "gdoffs_gamma", 1.0)?),
                square: ftoi(number(c, "gdoffs_square", 0.0)?),
            }),
            "dc_bubble" => VariationKind::DcBubble {
                centerx: number(c, "dc_bubble_centerx", 0.0)?,
                centery: number(c, "dc_bubble_centery", 0.0)?,
                scale: number(c, "dc_bubble_scale", 1.0)?,
                invert: (number(c, "dc_bubble_invert", 1.0)? as i32).clamp(0, 1),
            },
            "ePush" => VariationKind::EPush {
                push: number(c, "ePush_push", 0.0)?,
                dist: number(c, "ePush_dist", 1.0)?,
                rotate: number(c, "ePush_rotate", 0.0)?,
            },
            "eMod" => VariationKind::EMod {
                radius: number(c, "eMod_radius", 1.0)?.max(0.0),
                distance: number(c, "eMod_distance", 0.0)?.clamp(0.0, 2.0),
            },
            "inflateZ_6" => VariationKind::InflateZ6,
            "barycentroid" => {
                if let Some(raw) = c.attribute("barycentroid_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid barycentroid_description hex".into());
                    }
                }
                VariationKind::Barycentroid {
                    coeffs: [
                        number(c, "barycentroid_a", 1.0)?,
                        number(c, "barycentroid_b", 0.0)?,
                        number(c, "barycentroid_c", 0.0)?,
                        number(c, "barycentroid_d", 1.0)?,
                    ],
                }
            }
            "heart_wf" => VariationKind::HeartWf {
                scale_x: number(c, "heart_wf_scale_x", 1.0)?,
                shift_t: number(c, "heart_wf_shift_t", 0.0)?,
                scale_r_left: number(c, "heart_wf_scale_r_left", 1.0)?,
                scale_r_right: number(c, "heart_wf_scale_r_right", 1.0)?,
            },
            "tancos" => VariationKind::TanCos,
            "squirrel" => VariationKind::Squirrel {
                a: number(c, "squirrel_a", 1.0)?,
                b: number(c, "squirrel_b", 1.0)?,
            },
            "pow_block" => {
                let Some(raw_num) = c.attribute("pow_block_numerator") else {
                    return Err(
                        "pow_block requires explicit pow_block_numerator (randomized default)"
                            .into(),
                    );
                };
                let Some(raw_den) = c.attribute("pow_block_denominator") else {
                    return Err(
                        "pow_block requires explicit pow_block_denominator (randomized default)"
                            .into(),
                    );
                };
                VariationKind::PowBlock {
                    numerator: finite(raw_num, "pow_block_numerator")?,
                    denominator: finite(raw_den, "pow_block_denominator")?,
                    root: number(c, "pow_block_root", 1.0)?,
                    correctn: number(c, "pow_block_correctn", 1.0)?,
                    correctd: number(c, "pow_block_correctd", 1.0)?,
                }
            }
            "wedge_julia" => VariationKind::WedgeJulia {
                power: number(c, "wedge_julia_power", 7.0)?,
                dist: number(c, "wedge_julia_dist", 0.2)?,
                count: number(c, "wedge_julia_count", 2.0)?,
                angle: number(c, "wedge_julia_angle", 0.3)?,
            },
            "wedge_sph" => VariationKind::WedgeSph {
                angle: number(c, "wedge_sph_angle", 0.2)?,
                hole: number(c, "wedge_sph_hole", 0.2)?,
                count: number(c, "wedge_sph_count", 2.0)?,
                swirl: number(c, "wedge_sph_swirl", 0.3)?,
            },
            "tile_reverse" => VariationKind::TileReverse {
                space: number(c, "tile_reverse_space", 1.0)?,
                reversal: number(c, "tile_reverse_reversal", 1.0)?,
                vertical: ftoi(number(c, "tile_reverse_vertical", 0.0)?),
            },
            "pointgrid_wf" => {
                let xcount = ftoi(number(c, "pointgrid_wf_xcount", 32.0)?);
                let ycount = ftoi(number(c, "pointgrid_wf_ycount", 32.0)?);
                if xcount <= 0 || ycount <= 0 {
                    return Err("pointgrid_wf xcount and ycount must be positive".into());
                }
                VariationKind::PointGridWf {
                    xmin: number(c, "pointgrid_wf_xmin", -3.0)?,
                    xmax: number(c, "pointgrid_wf_xmax", 3.0)?,
                    xcount,
                    ymin: number(c, "pointgrid_wf_ymin", -3.0)?,
                    ymax: number(c, "pointgrid_wf_ymax", 3.0)?,
                    ycount,
                    distortion: number(c, "pointgrid_wf_distortion", 2.3)?,
                    seed: ftoi(number(c, "pointgrid_wf_seed", 1234.0)?),
                }
            }
            "wallpaper_js" => VariationKind::WallpaperJs {
                a: number(c, "wallpaper_js_a", 1.156)?,
                b: number(c, "wallpaper_js_b", -0.28)?,
                c: number(c, "wallpaper_js_c", 21.288)?,
            },
            "tanhq" => VariationKind::Tanhq,
            "hypershift2" => {
                let p_val = ftoi(number(c, "hypershift2_p", 3.0)?);
                let q_val = ftoi(number(c, "hypershift2_q", 7.0)?);
                if p_val <= 0 || q_val <= 0 {
                    return Err("hypershift2 p and q must be positive".into());
                }
                VariationKind::Hypershift2 { p: p_val, q: q_val }
            }
            "ztwister" => VariationKind::ZTwister {
                twist: number(c, "ztwister_twist", 4.2)?,
                base: number(c, "ztwister_base", std::f64::consts::E)?,
            },
            "combimirror" => VariationKind::CombiMirror(CombiMirror {
                vmirror: number(c, "combimirror_vmirror", 1.0)?,
                vmove: number(c, "combimirror_vmove", 0.05)?,
                hmirror: number(c, "combimirror_hmirror", 0.5)?,
                hmove: number(c, "combimirror_hmove", 0.35)?,
                zmirror: number(c, "combimirror_zmirror", 0.0)?,
                zmove: number(c, "combimirror_zmove", 0.0)?,
                pmirror: number(c, "combimirror_pmirror", 0.0)?,
                pmovex: number(c, "combimirror_pmovex", 0.05)?,
                pmovey: number(c, "combimirror_pmovey", 0.0)?,
                vcolorshift: number(c, "combimirror_vcolorshift", 0.0)?,
                hcolorshift: number(c, "combimirror_hcolorshift", 0.0)?,
                zcolorshift: number(c, "combimirror_zcolorshift", 0.0)?,
                pcolorshift: number(c, "combimirror_pcolorshift", 0.0)?,
            }),
            "super_shape" => VariationKind::SuperShape(SuperShape {
                rnd: number(c, "super_shape_rnd", 3.0)?,
                m: number(c, "super_shape_m", 1.0)?,
                n1: number(c, "super_shape_n1", 1.0)?,
                n2: number(c, "super_shape_n2", 1.0)?,
                n3: number(c, "super_shape_n3", 1.0)?,
                holes: number(c, "super_shape_holes", 0.0)?,
            }),
            "projective" => {
                let pr = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("projective_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::Projective(Projective {
                    a: pr("A", "pr_A", 0.0)?,
                    b: pr("B", "pr_B", -0.4)?,
                    c: pr("C", "pr_C", 1.0)?,
                    a1: pr("A1", "pr_A1", 1.0)?,
                    b1: pr("B1", "pr_B1", 0.1)?,
                    c1: pr("C1", "pr_C1", 0.0)?,
                    a2: pr("A2", "pr_A2", 0.0)?,
                    b2: pr("B2", "pr_B2", 1.2)?,
                    c2: pr("C2", "pr_C2", 0.0)?,
                })
            }
            "sqrt_acosech" => VariationKind::SqrtAcosech,
            "sqrt_acoth" => VariationKind::SqrtAcoth,
            "lace_js" => VariationKind::LaceJs,
            "hex_modulus" => VariationKind::HexModulus {
                size: number(c, "hex_modulus_size", 1.0)?,
            },
            "lozi" => VariationKind::Lozi {
                a: number(c, "lozi_a", 0.5)?,
                b: number(c, "lozi_b", 1.0)?,
                c: number(c, "lozi_c", 1.0)?,
            },
            "dinis_surface_wf" => VariationKind::DinisSurfaceWf {
                a: number(c, "dinis_surface_wf_a", 0.8)?,
                b: number(c, "dinis_surface_wf_b", 0.2)?,
            },
            "deltaA" => VariationKind::DeltaA,
            "waves42" => VariationKind::Waves42 {
                scalex: number(c, "waves42_scalex", 0.05)?,
                scaley: number(c, "waves42_scaley", 0.05)?,
                freqx: number(c, "waves42_freqx", 7.0)?,
                freqy: number(c, "waves42_freqy", 13.0)?,
                cont: (number(c, "waves42_cont", 0.0)?.clamp(0.0, 1.0)) as i32,
                yfact: number(c, "waves42_yfact", 0.1)?,
                freqx2: number(c, "waves42_freqx2", 1.0)?,
            },
            "q_ode" => {
                let mut coeffs = [0.0; 12];
                for (i, slot) in coeffs.iter_mut().enumerate() {
                    let short = format!("q_ode{:02}", i + 1);
                    let primary = format!("q_ode_{short}");
                    let raw = c.attribute(&primary).or_else(|| {
                        if inst.is_none() {
                            elem.attribute(short.as_str())
                        } else {
                            None
                        }
                    });
                    *slot = match raw {
                        Some(v) => finite(v, &primary)?,
                        None => match i {
                            0 | 6 => 0.0,
                            1 | 7 => 1.0,
                            _ => {
                                return Err(format!(
                                    "q_ode requires explicit {primary} (randomized default)"
                                ));
                            }
                        },
                    };
                }
                VariationKind::QOde(QOde { c: coeffs })
            }
            "anamorphcyl" => VariationKind::AnamorphCyl {
                a: number(c, "anamorphcyl_a", 1.0)?,
                b: number(c, "anamorphcyl_b", 1.3)?,
                k: number(c, "anamorphcyl_k", 3.0)?,
            },
            "stripfit" => VariationKind::Stripfit {
                dx: number(c, "stripfit_dx", 1.0)?,
            },
            "blur_zoom" => VariationKind::BlurZoom {
                length: number(c, "blur_zoom_length", 0.24)?,
                x: number(c, "blur_zoom_x", 0.20)?,
                y: number(c, "blur_zoom_y", -0.10)?,
            },
            "hexnix3D" => {
                if let Some(raw) = c.attribute("hexnix3D_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid hexnix3D_description hex".into());
                    }
                }
                VariationKind::Hexnix3D {
                    majp: number(c, "hexnix3D_majp", 1.0)?,
                    scale: number(c, "hexnix3D_scale", 0.25)?,
                    zlift: number(c, "hexnix3D_zlift", 0.0)?,
                    three_side: number(c, "hexnix3D_3side", 0.67)?,
                }
            }
            "pre_stabilize" => {
                let Some(raw_seed) = c.attribute("pre_stabilize_seed") else {
                    return Err(
                        "pre_stabilize requires explicit pre_stabilize_seed (randomized default)"
                            .into(),
                    );
                };
                let seed = ftoi(finite(raw_seed, "pre_stabilize_seed")?);
                let n = ftoi(number(c, "pre_stabilize_n", 4.0)?).max(1);
                if n > 65_536 {
                    return Err("pre_stabilize_n exceeds maximum supported size".into());
                }
                const MAX_PRE_STABILIZE_ENTRIES_PER_SCENE: usize = 65_536;
                let n = n as usize;
                budget.pre_stabilize_entries = budget.pre_stabilize_entries.saturating_add(n);
                if budget.pre_stabilize_entries > MAX_PRE_STABILIZE_ENTRIES_PER_SCENE {
                    return Err(
                        "scene aggregate pre_stabilize_n exceeds maximum supported table budget"
                            .into(),
                    );
                }
                let table = pre_stabilize_tables.len();
                pre_stabilize_tables.push(std::sync::Arc::new(PreStabilizeTable::new(n, seed)));
                VariationKind::PreStabilize {
                    table,
                    p: number(c, "pre_stabilize_p", 0.1)?,
                    dc: ftoi(number(c, "pre_stabilize_dc", 0.0)?).clamp(0, 1) != 0,
                }
            }
            "post_asurf_crop" => VariationKind::PostAsurfCrop(PostAsurfCrop {
                iterations: ftoi(number(c, "post_asurf_crop_iterations", 12.0)?).clamp(0, 250),
                bailout: number(c, "post_asurf_crop_bailout", 16.0)?,
                scalex: number(c, "post_asurf_crop_scaleX", 1.0)?,
                scaley: number(c, "post_asurf_crop_scaleY", 1.0)?,
                scalez: number(c, "post_asurf_crop_scaleZ", 1.0)?,
                pcolor: number(c, "post_asurf_crop_color", 1.0)?.clamp(0.0, 1.0),
                mode: ftoi(number(c, "post_asurf_crop_mode", 1.0)?).clamp(0, 1),
                angle: number(c, "post_asurf_crop_angle", 0.0)?,
                rot_x: number(c, "post_asurf_crop_rot_x", 0.0)?,
                rot_y: number(c, "post_asurf_crop_rot_y", 0.0)?,
                rot_z: number(c, "post_asurf_crop_rot_z", 1.0)?,
                min_rr: number(c, "post_asurf_crop_minR", 0.25)?,
                max_rr: number(c, "post_asurf_crop_maxR", 1.0)?,
            }),
            "dc_crackle_wf" => VariationKind::DcCrackleWf {
                cellsize: number(c, "dc_crackle_wf_cellsize", 1.0)?,
                power: number(c, "dc_crackle_wf_power", 0.2)?,
                distort: number(c, "dc_crackle_wf_distort", 0.0)?,
                scale: number(c, "dc_crackle_wf_scale", 1.0)?,
                z: number(c, "dc_crackle_wf_z", 0.0)?,
                color_scale: number(c, "dc_crackle_wf_color_scale", 0.5)?,
                color_offset: number(c, "dc_crackle_wf_color_offset", 0.0)?,
                preset_variant: false,
            },
            "dc_cracklep_wf" => {
                let mut cellsize = 1.0;
                let mut power = 0.2;
                let mut distort = 0.0;
                let mut scale = 1.0;
                let mut z = 0.0;
                let mut color_scale = 0.5;
                let mut color_offset = 0.0;
                if let Some(raw) = c.attribute("dc_cracklep_wf_preset") {
                    let v = finite(raw, "dc_cracklep_wf_preset")?;
                    let preset_vals: Option<(f64, f64, f64, f64, f64)> = match ftoi(v) {
                        0 => Some((1.0, 0.2, 0.0, 1.0, 0.0)),
                        1 => Some((0.5, 0.5, 1.0, 0.95, 10.0)),
                        2 => Some((0.5, 0.01, 0.5, 1.0, 0.0)),
                        3 => Some((0.05, 0.9, 0.9, 0.5, 0.0)),
                        4 => Some((0.5, 1.0, 1.0, 0.93, 10.0)),
                        5 => Some((1.0, 1.0, 0.0, 0.9, 0.0)),
                        6 => Some((0.8, 0.5, 0.5, 0.8, 0.5)),
                        7 => Some((0.2, 0.01, 0.0, 0.4, 2.0)),
                        8 => Some((1.0, 0.5, 0.25, 0.5, 0.0)),
                        9 => Some((0.6, 0.75, 1.0, 0.25, 0.75)),
                        10 => Some((0.5, 25.0, 0.0, 9.0, 6.0)),
                        11 => Some((0.2, 1.0, 0.0, 0.4, 0.0)),
                        12 => Some((1.5, 0.01, 0.0, 0.4, 0.0)),
                        13 => Some((8.0, 0.01, 0.0, 0.4, 0.0)),
                        14 => Some((0.2, 0.05, 1.0, 5.0, 0.0)),
                        15 => Some((0.07, 0.05, 0.5, 9.0, 6.0)),
                        16 => Some((0.2, 0.1, 0.0, 1.5, 2.0)),
                        17 => Some((0.297494, 0.662265, 0.0708866, 0.228156, 0.0)),
                        18 => Some((0.205939, 1.0, 0.0, 0.6298, 0.35)),
                        19 => Some((0.5, 0.001, 1.0, 2.0, 0.0)),
                        20 => Some((0.5, 0.0005, 0.748, 1.465, 6.0)),
                        _ => None,
                    };
                    if let Some((cs, pw, ds, sc, zv)) = preset_vals {
                        cellsize = cs;
                        power = pw;
                        distort = ds;
                        scale = sc;
                        z = zv;
                    }
                }
                for a in elem.attributes() {
                    let (cn, a_inst) = strip_index(a.name());
                    if a_inst != inst {
                        continue;
                    }
                    let Some(param) = cn.strip_prefix("dc_cracklep_wf_") else {
                        continue;
                    };
                    if param == "fx_priority" || param == "preset" {
                        continue;
                    }
                    let v = finite(a.value(), a.name())?;
                    match param {
                        "cellsize" => cellsize = v,
                        "power" => power = v,
                        "distort" => distort = v,
                        "scale" => scale = v,
                        "z" => z = v,
                        "color_scale" => color_scale = v,
                        "color_offset" => color_offset = v,
                        _ => {}
                    }
                }
                VariationKind::DcCrackleWf {
                    cellsize,
                    power,
                    distort,
                    scale,
                    z,
                    color_scale,
                    color_offset,
                    preset_variant: true,
                }
            }
            "post_crop_polygon" => VariationKind::PostCropPolygon {
                kind: (number(c, "post_crop_polygon_type", 4.0)?.clamp(0.0, 4.0)) as i32,
                radius: number(c, "post_crop_polygon_radius", 0.35)?,
                invert: (number(c, "post_crop_polygon_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            },
            "chaosCubes" => {
                if let Some(raw) = c.attribute("chaosCubes_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid chaosCubes_description hex".into());
                    }
                }
                VariationKind::ChaosCubes(ChaosCubes {
                    mode: (number(c, "chaosCubes_mode", 0.0)?.clamp(0.0, 7.0)) as i32,
                    mode7_a: (number(c, "chaosCubes_mode7_A", 0.0)?.clamp(0.0, 5.0)) as i32,
                    mode7_b: (number(c, "chaosCubes_mode7_B", 1.0)?.clamp(0.0, 5.0)) as i32,
                    depth: (number(c, "chaosCubes_depth", 5.0)?.clamp(1.0, 15.0)) as i32,
                    twist_x: number(c, "chaosCubes_twistX", 0.0)?,
                    twist_y: number(c, "chaosCubes_twistY", 0.0)?,
                    twist_z: number(c, "chaosCubes_twistZ", 0.0)?,
                    scale_x: number(c, "chaosCubes_scaleX", 0.3333333)?,
                    scale_y: number(c, "chaosCubes_scaleY", 0.3333333)?,
                    scale_z: number(c, "chaosCubes_scaleZ", 0.3333333)?,
                    offset: number(c, "chaosCubes_offset", 1.0)?,
                    rot_x: number(c, "chaosCubes_rotX", 0.0)?,
                    rot_y: number(c, "chaosCubes_rotY", 0.0)?,
                    rot_z: number(c, "chaosCubes_rotZ", 0.0)?,
                    invert: i32::from(number(c, "chaosCubes_invert", 0.0)? > 0.5),
                    julia: i32::from(number(c, "chaosCubes_julia", 0.0)? > 0.5),
                    color_mode: (number(c, "chaosCubes_colorMode", 0.0)?.clamp(0.0, 5.0)) as i32,
                    color_speed: number(c, "chaosCubes_colorSpeed", 1.0)?,
                    sphere_invert: i32::from(number(c, "chaosCubes_sphereInvert", 0.0)? > 0.5),
                    sphere_radius: number(c, "chaosCubes_sphereRadius", 1.0)?,
                })
            }
            "polySurf" => {
                if let Some(raw) = c.attribute("polySurf_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid polySurf_description hex".into());
                    }
                }
                VariationKind::PolySurf(PolySurf {
                    c: number(c, "polySurf_c", 0.3)?,
                    mirror_x: ftoi(number(c, "polySurf_mirrorX", 1.0)?).clamp(0, 1),
                    mirror_y: ftoi(number(c, "polySurf_mirrorY", 1.0)?).clamp(0, 1),
                    mirror_z: ftoi(number(c, "polySurf_mirrorZ", 0.0)?).clamp(0, 1),
                    julia: ftoi(number(c, "polySurf_julia", 0.0)?).clamp(0, 1),
                    julia_x: number(c, "polySurf_juliaX", 0.0)?,
                    julia_y: number(c, "polySurf_juliaY", 0.0)?,
                    julia_z: number(c, "polySurf_juliaZ", 0.0)?,
                    enable_fold: ftoi(number(c, "polySurf_enableFold", 0.0)?).clamp(0, 1),
                    fold_x: number(c, "polySurf_foldX", 1.0)?,
                    fold_y: number(c, "polySurf_foldY", 1.0)?,
                    rot_x: number(c, "polySurf_rotX", 0.0)?,
                    rot_y: number(c, "polySurf_rotY", 0.0)?,
                    rot_z: number(c, "polySurf_rotZ", 0.0)?,
                    enable_offset: ftoi(number(c, "polySurf_enableOffset", 1.0)?).clamp(0, 1),
                    offset_x: number(c, "polySurf_offsetX", 1.0)?,
                    offset_y: number(c, "polySurf_offsetY", 1.0)?,
                    offset_z: number(c, "polySurf_offsetZ", 0.0)?,
                    enable_invert: ftoi(number(c, "polySurf_enableInvert", 0.0)?).clamp(0, 1),
                    invert_radius: number(c, "polySurf_invertRadius", 1.0)?,
                    color_mode: ftoi(number(c, "polySurf_colorMode", 0.0)?).clamp(0, 2),
                    color_speed: number(c, "polySurf_colorSpeed", 1.0)?,
                })
            }
            "hexes" => VariationKind::Hexes {
                cellsize: number(c, "hexes_cellsize", 1.0)?,
                power: number(c, "hexes_power", 1.0)?,
                rotate: number(c, "hexes_rotate", 0.166)?,
                scale: number(c, "hexes_scale", 1.0)?,
            },
            "truchet_fill" => {
                // Notice in TruchetFillFunc.java: pexponent & arc_width default to 0.0 before setParameter,
                // then init() clamps pexponent to [0.001, 2.0] and arc_width to [0.001, 1.0].
                let pexponent = number(c, "truchet_fill_exponent", 0.0)?;
                let arc_width = number(c, "truchet_fill_arc_width", 0.0)?;
                VariationKind::TruchetFill(TruchetFill {
                    exponent: pexponent.clamp(0.001, 2.0),
                    width: arc_width.clamp(0.001, 1.0),
                    seed: number(c, "truchet_fill_seed", 0.0)?,
                })
            }
            "truchet_hex_fill" => VariationKind::TruchetHexFill(TruchetHexFill {
                n: number(c, "truchet_hex_fill_n", 3.0)? as i32,
                flipx: (number(c, "truchet_hex_fill_flipx", 1.0)?.clamp(0.0, 1.0)) as i32,
                flipy: (number(c, "truchet_hex_fill_flipy", 1.0)?.clamp(0.0, 1.0)) as i32,
                spreadx: number(c, "truchet_hex_fill_spreadx", 1.0)?,
                spready: number(c, "truchet_hex_fill_spready", 1.0)?,
                seed: number(c, "truchet_hex_fill_seed", 13.0)? as i32,
            }),
            "mandelbox2D" => {
                let iters = (number(c, "mandelbox2D_iterations", 10.0)? as i32).max(0);
                if iters > 1_000 {
                    return Err("mandelbox2D_iterations exceeds maximum".into());
                }
                VariationKind::Mandelbox2D(Mandelbox2D {
                    mode: ftoi(number(c, "mandelbox2D_mandelboxMode", 0.0)?).clamp(0, 2),
                    iterations: iters,
                    scale: number(c, "mandelbox2D_scale", -1.5)?,
                    fold_limit: number(c, "mandelbox2D_foldLimit", 1.0)?,
                    min_radius: number(c, "mandelbox2D_minRadius", 0.5)?,
                    fixed_radius: number(c, "mandelbox2D_fixedRadius", 1.0)?,
                    rotation: number(c, "mandelbox2D_rotation", 0.0)?,
                    julia_mode: ftoi(number(c, "mandelbox2D_juliaMode", 0.0)?).clamp(0, 1),
                    julia_x: number(c, "mandelbox2D_juliaX", 0.4)?,
                    julia_y: number(c, "mandelbox2D_juliaY", 0.6)?,
                    coloring_mode: ftoi(number(c, "mandelbox2D_coloringMode", 0.0)?).clamp(0, 2),
                    color_speed: number(c, "mandelbox2D_colorSpeed", 0.5)?,
                })
            }
            "hypercrop" => VariationKind::Hypercrop {
                n: ftoi(number(c, "hypercrop_n", 4.0)?),
                rad: number(c, "hypercrop_rad", 1.0)?,
                zero: number(c, "hypercrop_zero", 0.0)?,
            },
            "minkowskope" => {
                let msk = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("minkowskope_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::Minkowskope(Minkowskope {
                    separation: msk("separation", "mskope_separation", 0.5)?,
                    frequencyx: msk("frequencyx", "mskope_frequencyx", -2.0)?,
                    frequencyy: msk("frequencyy", "mskope_frequencyy", 2.0)?,
                    amplitude: msk("amplitude", "mskope_amplitude", 0.5)?,
                    perturbation: msk("perturbation", "mskope_perturbation", 1.0)?,
                    damping: msk("damping", "mskope_damping", 0.0)?,
                })
            }
            "blur_circle" => VariationKind::BlurCircle,
            "glynnSim1" => {
                let gs1 = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("glynnSim1_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::GlynnSim1(GlynnSim1 {
                    radius: gs1("radius", "GlynnSim1_radius", 1.0)?,
                    radius1: gs1("radius1", "GlynnSim1_radius1", 0.1)?,
                    phi1: gs1("phi1", "GlynnSim1_Phi1", 110.0)?,
                    thickness: gs1("thickness", "GlynnSim1_thickness", 0.1)?.clamp(0.0, 1.0),
                    pow: gs1("pow", "GlynnSim1_pow", 1.5)?,
                    contrast: gs1("contrast", "GlynnSim1_contrast", 0.5)?.clamp(0.0, 1.0),
                })
            }
            "glynnSim2B" => VariationKind::GlynnSim2B(GlynnSim2B {
                radius: number(c, "glynnSim2B_radius", 1.0)?,
                thickness: number(c, "glynnSim2B_thickness", 0.1)?.clamp(0.0, 1.0),
                contrast: number(c, "glynnSim2B_contrast", 0.5)?.clamp(0.0, 1.0),
                pow: number(c, "glynnSim2B_pow", 1.5)?,
                phi1: number(c, "glynnSim2B_phi1", 110.0)?,
                phi2: number(c, "glynnSim2B_phi2", 150.0)?,
                rot_x: number(c, "glynnSim2B_rotX", 0.0)?,
                rot_y: number(c, "glynnSim2B_rotY", 0.0)?,
                rot_z: number(c, "glynnSim2B_rotZ", 0.0)?,
                offset_z: number(c, "glynnSim2B_offsetZ", 0.0)?,
                scale_x: number(c, "glynnSim2B_scaleX", 1.0)?,
                scale_y: number(c, "glynnSim2B_scaleY", 1.0)?,
                scale_z: number(c, "glynnSim2B_scaleZ", 1.0)?,
                shear_xy: number(c, "glynnSim2B_shearXY", 0.0)?,
                shear_xz: number(c, "glynnSim2B_shearXZ", 0.0)?,
                shear_yx: number(c, "glynnSim2B_shearYX", 0.0)?,
                shear_yz: number(c, "glynnSim2B_shearYZ", 0.0)?,
                shear_zx: number(c, "glynnSim2B_shearZX", 0.0)?,
                shear_zy: number(c, "glynnSim2B_shearZY", 0.0)?,
                circle_rot_x: number(c, "glynnSim2B_circleRotX", 0.0)?,
                circle_rot_y: number(c, "glynnSim2B_circleRotY", 0.0)?,
                circle_thickness_z: number(c, "glynnSim2B_circleThicknessZ", 0.0)?,
                color_mode: number(c, "glynnSim2B_colorMode", 0.0)? as i32,
                fixed_hue: number(c, "glynnSim2B_fixedHue", 0.0)?.clamp(0.0, 1.0),
                z_hue_scale: number(c, "glynnSim2B_zHueScale", 1.0)?,
                random_hue_amount: number(c, "glynnSim2B_randomHueAmount", 0.0)?.clamp(0.0, 1.0),
            }),
            "superShape3d" => VariationKind::SuperShape3D(SuperShape3D {
                rho: number(c, "superShape3d_rho", 9.9)?,
                phi: number(c, "superShape3d_phi", 2.5)?,
                m1: number(c, "superShape3d_m1", 6.0)?,
                m2: number(c, "superShape3d_m2", 3.0)?,
                a1: number(c, "superShape3d_a1", 1.0)?,
                a2: number(c, "superShape3d_a2", 1.0)?,
                b1: number(c, "superShape3d_b1", 1.0)?,
                b2: number(c, "superShape3d_b2", 1.0)?,
                n1_1: number(c, "superShape3d_n1_1", 1.0)?,
                n1_2: number(c, "superShape3d_n1_2", 1.0)?,
                n2_1: number(c, "superShape3d_n2_1", 1.0)?,
                n2_2: number(c, "superShape3d_n2_2", 1.0)?,
                n3_1: number(c, "superShape3d_n3_1", 1.0)?,
                n3_2: number(c, "superShape3d_n3_2", 1.0)?,
                spiral: number(c, "superShape3d_spiral", 0.0)?,
                toroidmap: ftoi(number(c, "superShape3d_toroidmap", 0.0)?).clamp(0, 1),
            }),
            "cubic3D" => {
                if let Some(raw) = c.attribute("cubic3D_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid cubic3D_description hex".into());
                    }
                }
                VariationKind::Cubic3D {
                    xpand: number(c, "cubic3D_xpand", 0.25)?,
                    style: number(c, "cubic3D_style", 1.0)?,
                }
            }
            "cubicLattice_3D" => {
                if let Some(raw) = c.attribute("cubicLattice_3D_description") {
                    if !raw.len().is_multiple_of(2) || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("invalid cubicLattice_3D_description hex".into());
                    }
                }
                VariationKind::CubicLattice3D {
                    xpand: number(c, "cubicLattice_3D_xpand", 0.2)?,
                    style: number(c, "cubicLattice_3D_style", 1.0)?,
                }
            }
            "cloverleaf_wf" => VariationKind::CloverLeafWf {
                filled: number(c, "cloverleaf_wf_filled", 0.85)?,
            },
            "whirligig" => {
                let mode_raw = if let Some(raw) = c.attribute("whirligig_Mode") {
                    finite(raw, "whirligig_Mode")?
                } else if inst.is_none() {
                    if let Some(raw) = elem.attribute("whirligigMode") {
                        finite(raw, "whirligigMode")?
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                VariationKind::Whirligig {
                    mode: ftoi(mode_raw).clamp(0, 15),
                }
            }
            "busybrad" => {
                let _ = ftoi(number(c, "busybrad_corner", 1.0)?);
                VariationKind::BusyBrad(BusyBrad {
                    mode: ftoi(number(c, "busybrad_mode", 2.0)?),
                    grid_size: number(c, "busybrad_gridSize", 1.0)?,
                    x_offset: number(c, "busybrad_xOffset", 0.0)?,
                    y_offset: number(c, "busybrad_yOffset", 0.0)?,
                    spin: number(c, "busybrad_spin", 0.1)?,
                    twist: number(c, "busybrad_twist", 0.2)?,
                    space: number(c, "busybrad_space", 0.4)?,
                    n: ftoi(number(c, "busybrad_n", 4.0)?),
                    mod_spin_strength: number(c, "busybrad_mod_spin_strength", 0.0)?,
                    mod_twist_strength: number(c, "busybrad_mod_twist_strength", 0.0)?,
                    sensen_post_effect: ftoi(number(c, "busybrad_sensen_post_effect", 0.0)?),
                    sensen_fold: number(c, "busybrad_sensen_fold", 1.0)?,
                })
            }
            "cut_hexdots" => VariationKind::CutHexDots {
                mode: (number(c, "cut_hexdots_mode", 1.0)?.clamp(0.0, 1.0)) as i32,
                size: number(c, "cut_hexdots_size", 0.5)?.clamp(0.01, 1.0),
                zoom: number(c, "cut_hexdots_zoom", 4.0)?.clamp(0.1, 50.0),
                invert: (number(c, "cut_hexdots_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            },
            "cut_wood" => VariationKind::CutWood(CutWood {
                x0: number(c, "cut_wood_shiftX", 0.0)?,
                y0: number(c, "cut_wood_shiftY", 0.0)?,
                noise_freq: number(c, "cut_wood_freq", 1.8)?.clamp(0.1, 2.0),
                noise_smoothing: number(c, "cut_wood_smooth", 1.0)?.clamp(0.0, 1.0),
                line_count: number(c, "cut_wood_LineCount", 20.0)?.clamp(1.0, 50.0),
                line_width: number(c, "cut_wood_LineWidth", 0.2)?.clamp(0.1, 0.5),
                mode: (number(c, "cut_wood_mode", 1.0)?.clamp(0.0, 1.0)) as i32,
                zoom: number(c, "cut_wood_zoom", 2.5)?,
                invert: (number(c, "cut_wood_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            }),
            "cut_tileillusion" => VariationKind::CutTileIllusion {
                time: number(c, "cut_tileillusion_time", 0.0)?,
                mode: (number(c, "cut_tileillusion_mode", 1.0)?.clamp(0.0, 1.0)) as i32,
                zoom: number(c, "cut_tileillusion_zoom", 15.0)?.clamp(0.1, 50.0),
                invert: (number(c, "cut_tileillusion_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            },
            "pre_subflame_wf" => {
                if let Some(raw_fn) = c.attribute("pre_subflame_wf_flame_filename") {
                    if !raw_fn.len().is_multiple_of(2)
                        || !raw_fn.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err("invalid pre_subflame_wf_flame_filename hex".into());
                    }
                    if !raw_fn.is_empty() {
                        return Err("unsupported non-empty pre_subflame_wf_flame_filename".into());
                    }
                }
                let seq = ftoi(number(c, "pre_subflame_wf_flame_is_sequence", 0.0)?).clamp(0, 2);
                if seq != 0 {
                    return Err("unsupported pre_subflame_wf_flame_is_sequence mode".into());
                }
                let _ = ftoi(number(c, "pre_subflame_wf_flame_sequence_start", 1.0)?);
                let _ = ftoi(number(c, "pre_subflame_wf_flame_sequence_end", 0.0)?);
                let _ = ftoi(number(c, "pre_subflame_wf_flame_sequence_repeat", 1.0)?);
                let _ = ftoi(number(c, "pre_subflame_wf_flame_sequence_digits", 4.0)?);
                let _ = number(c, "pre_subflame_wf_use_colors", 0.0)?;
                let color_mode =
                    ftoi(number(c, "pre_subflame_wf_color_mode", -1.0)?).clamp(-2, 4) as i8;
                let raw_flame = c
                    .attribute("pre_subflame_wf_flame")
                    .ok_or("pre_subflame_wf requires non-empty inline pre_subflame_wf_flame XML")?;
                let sub_plan = parse_subflame_xml(raw_flame, budget)?;
                let plan = subflames.len();
                subflames.push(sub_plan);
                let angle = number(c, "pre_subflame_wf_angle", 0.0)?;
                let rad = angle * std::f64::consts::PI / 180.0;
                VariationKind::PreSubFlameWf {
                    plan,
                    scale: number(c, "pre_subflame_wf_scale", 1.0)?,
                    cosa: crate::fast_sin::cos(rad),
                    sina: crate::fast_sin::sin(rad),
                    offset: [
                        number(c, "pre_subflame_wf_offset_x", 0.0)?,
                        number(c, "pre_subflame_wf_offset_y", 0.0)?,
                        number(c, "pre_subflame_wf_offset_z", 0.0)?,
                    ],
                    colorscale_z: number(c, "pre_subflame_wf_colorscale_z", 0.0)?,
                    color_mode,
                }
            }
            "ringsubflame" => {
                if let Some(raw_fn) = c.attribute("ringsubflame_flame_filename") {
                    if !raw_fn.len().is_multiple_of(2)
                        || !raw_fn.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        return Err("invalid ringsubflame_flame_filename hex".into());
                    }
                    if !raw_fn.is_empty() {
                        return Err("unsupported non-empty ringsubflame_flame_filename".into());
                    }
                }
                let seq = ftoi(number(c, "ringsubflame_flame_is_sequence", 0.0)?).clamp(0, 2);
                if seq != 0 {
                    return Err("unsupported ringsubflame_flame_is_sequence mode".into());
                }
                let _ = ftoi(number(c, "ringsubflame_flame_sequence_start", 1.0)?);
                let _ = ftoi(number(c, "ringsubflame_flame_sequence_end", 0.0)?);
                let _ = ftoi(number(c, "ringsubflame_flame_sequence_repeat", 1.0)?);
                let _ = ftoi(number(c, "ringsubflame_flame_sequence_digits", 4.0)?);
                let _ = number(c, "ringsubflame_use_colors", 0.0)?;
                let color_mode =
                    ftoi(number(c, "ringsubflame_color_mode", -1.0)?).clamp(-2, 4) as i8;
                let raw_flame = c
                    .attribute("ringsubflame_flame")
                    .ok_or("ringsubflame requires non-empty inline ringsubflame_flame XML")?;
                let sub_plan = parse_subflame_xml(raw_flame, budget)?;
                let plan = subflames.len();
                subflames.push(sub_plan);
                let angle = number(c, "ringsubflame_angle", 0.0)?;
                let rad = angle * std::f64::consts::PI / 180.0;
                let radius = number(c, "ringsubflame_innerradius", 0.5)?;
                let thickness = number(c, "ringsubflame_thickness", 0.0)?.clamp(0.0, 1.0);
                let radius1 = radius + thickness;
                let radius2 = (radius * radius) / radius1;
                let gamma = radius1 / (radius1 + radius2);
                let scatter_area = number(c, "ringsubflame_scatter_area", 0.0)?;
                VariationKind::RingSubFlame(RingSubFlame {
                    plan,
                    scale: number(c, "ringsubflame_scale", 1.0)?,
                    cosa: crate::fast_sin::cos(rad),
                    sina: crate::fast_sin::sin(rad),
                    offset: [
                        number(c, "ringsubflame_offset_x", 0.0)?,
                        number(c, "ringsubflame_offset_y", 0.0)?,
                        number(c, "ringsubflame_offset_z", 0.0)?,
                    ],
                    colorscale_z: number(c, "ringsubflame_colorscale_z", 0.0)?,
                    color_mode,
                    hide: (number(c, "ringsubflame_hide_inner", 0.0)?.clamp(0.0, 1.0)) as i32,
                    radius,
                    radius1,
                    radius2,
                    gamma,
                    contrast: number(c, "ringsubflame_contrast", 0.0)?.clamp(0.0, 1.0),
                    abs_pow: number(c, "ringsubflame_pow", 1.0)?.abs(),
                    cropradius: number(c, "ringsubflame_outerradius", 1.0)?,
                    ca: scatter_area.clamp(-1.0, 1.0),
                    zero: (number(c, "ringsubflame_hide_outer", 1.0)?.clamp(0.0, 1.0)) as i32,
                })
            }
            "crop_polygon" => VariationKind::CropPolygon {
                kind: (number(c, "crop_polygon_type", 4.0)?.clamp(0.0, 4.0)) as i32,
                radius: number(c, "crop_polygon_radius", 0.35)?,
                invert: (number(c, "crop_polygon_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
            },
            "linearT" => {
                let lt = |param: &str, alt: &str, default: f64| -> Result<f64, String> {
                    let primary = format!("linearT_{param}");
                    if let Some(raw) = c.attribute(&primary) {
                        return finite(raw, &primary);
                    }
                    if inst.is_none() {
                        if let Some(raw) = elem.attribute(alt) {
                            return finite(raw, alt);
                        }
                    }
                    Ok(default)
                };
                VariationKind::LinearT {
                    pow_x: lt("powX", "lT_powX", 1.2)?,
                    pow_y: lt("powY", "lT_powY", 0.9)?,
                }
            }
            "cut_2ewangtile" => {
                let seed = number(c, "cut_2ewangtile_seed", 1000.0)? as i32;
                let mut s = ((seed as i64 as u64) ^ 0x5DEE_CE66D) & ((1u64 << 48) - 1);
                let mut next_double = || {
                    s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
                    let hi = (s >> 22) << 27;
                    s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
                    let lo = s >> 21;
                    ((hi + lo) as f64) / ((1u64 << 53) as f64)
                };
                let x0 = f64::from(seed) * next_double();
                let y0 = f64::from(seed) * next_double();
                VariationKind::Cut2eWangTile {
                    x0,
                    y0,
                    mode: (number(c, "cut_2ewangtile_mode", 1.0)?.clamp(0.0, 1.0)) as i32,
                    zoom: number(c, "cut_2ewangtile_zoom", 25.0)?,
                    invert: (number(c, "cut_2ewangtile_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
                }
            }
            "cut_alientext" => {
                let seed = number(c, "cut_alientext_seed", 1000.0)? as i32;
                let mut s = ((seed as i64 as u64) ^ 0x5DEE_CE66D) & ((1u64 << 48) - 1);
                let mut next_double = || {
                    s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
                    let hi = (s >> 22) << 27;
                    s = (s.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
                    let lo = s >> 21;
                    ((hi + lo) as f64) / ((1u64 << 53) as f64)
                };
                let x0 = f64::from(seed) * next_double();
                let y0 = f64::from(seed) * next_double();
                VariationKind::CutAlienText {
                    x0,
                    y0,
                    mode: (number(c, "cut_alientext_mode", 1.0)?.clamp(0.0, 1.0)) as i32,
                    subdivisions: (number(c, "cut_alientext_subdivisions", 3.0)?.clamp(0.0, 4.0))
                        as i32,
                    zoom: number(c, "cut_alientext_zoom", 1.0)?,
                    invert: (number(c, "cut_alientext_invert", 0.0)?.clamp(0.0, 1.0)) as i32,
                }
            }
            "truchet_hex_crop" => VariationKind::TruchetHexCrop {
                wd: number(c, "truchet_hex_crop_wd", 0.05)?.clamp(0.0, 5.0),
                mode: (number(c, "truchet_hex_crop_mode", 0.0)?.clamp(0.0, 2.0)) as i32,
                inv: (number(c, "truchet_hex_crop_inv", 0.0)?.clamp(0.0, 1.0)) as i32,
                seed: number(c, "truchet_hex_crop_seed", 13.0)? as i32,
            },
            "truchet2" => VariationKind::Truchet2(Truchet2 {
                exponent1: number(c, "truchet2_exponent1", 1.0)?.clamp(-1.0, 3.0),
                exponent2: number(c, "truchet2_exponent2", 2.0)?.clamp(-1.0, 3.0),
                width1: number(c, "truchet2_width1", 0.5)?.clamp(-1.0, 2.0),
                width2: number(c, "truchet2_width2", 0.5)?.clamp(-1.0, 2.0),
                scale: number(c, "truchet2_scale", 10.0)?,
                seed: number(c, "truchet2_seed", 50.0)?,
                inverse: ftoi(number(c, "truchet2_inverse", 0.0)?).clamp(0, 1),
            }),
            _ => continue,
        };
        if let Some((inst_prefix, _)) = inst {
            matched_indexed.insert(inst_prefix);
        }
        let mut priority_override = PriorityOverride::Native;
        if let Some(index) = priorities.iter().position(|(name, _)| *name == attr.name()) {
            let (raw_prio_name, priority) = priorities.remove(index);
            let name = display_attr_name(raw_prio_name);
            let native = match kind {
                VariationKind::PrePostCirclize { .. }
                | VariationKind::PrePostMobius { .. }
                | VariationKind::PrePostAffine(_) => 2,
                VariationKind::PreBlur
                | VariationKind::PreBlur3D
                | VariationKind::PreWave3DWf { .. }
                | VariationKind::PreCurl { .. }
                | VariationKind::PreSpherical
                | VariationKind::PreZScale
                | VariationKind::PreZTranslate
                | VariationKind::PreCircleCrop { .. }
                | VariationKind::PreAuger { .. }
                | VariationKind::PreRecip(_)
                | VariationKind::PreBWraps2 { .. }
                | VariationKind::PreFalloff3(_)
                | VariationKind::PreBoarders2 { .. }
                | VariationKind::PreSpinZ
                | VariationKind::PreSinusoidal3D
                | VariationKind::PreRotateX
                | VariationKind::PreRotateY
                | VariationKind::PreDisc3D { .. }
                | VariationKind::PreStabilize { .. }
                | VariationKind::PreSubFlameWf { .. }
                | VariationKind::Crop { post: false, .. } => -1,
                VariationKind::Crop { post: true, .. }
                | VariationKind::PostBWraps2(_)
                | VariationKind::Flatten
                | VariationKind::PostColorScaleWf(_)
                | VariationKind::PostSpinZ
                | VariationKind::PostJulia3Dq { .. }
                | VariationKind::PostMandelbox3dCrop(_)
                | VariationKind::PostAxisSymmetryWf(_)
                | VariationKind::PostAffine3D(_)
                | VariationKind::PostFalloff2(_)
                | VariationKind::PostFalloff3(_)
                | VariationKind::PostSmartCrop(_)
                | VariationKind::PostRBlur { .. }
                | VariationKind::PostCurl { .. }
                | VariationKind::PostLogTile2 { .. }
                | VariationKind::PostTrig(_)
                | VariationKind::PostZTranslateWf
                | VariationKind::PostRotateX
                | VariationKind::PostRotateY
                | VariationKind::PostPointCrop { .. }
                | VariationKind::PostCircleCrop { .. }
                | VariationKind::PostMirror { .. }
                | VariationKind::PostHeat(_)
                | VariationKind::PostInflateZ
                | VariationKind::NativePostCurl3D { .. }
                | VariationKind::PostSpherical
                | VariationKind::PostPointSymmetry { .. }
                | VariationKind::PostDczTransl { .. }
                | VariationKind::PostAsurfCrop(_)
                | VariationKind::PostCropPolygon { .. } => 1,
                _ => 0,
            };
            match (kind, priority.parse::<i32>().ok()) {
                (VariationKind::Waves22(waves), Some(-1)) => {
                    kind = VariationKind::PreWaves22(waves);
                }
                (
                    VariationKind::Auger {
                        freq,
                        weight,
                        sym,
                        scale,
                    },
                    Some(-1),
                ) => {
                    kind = VariationKind::PreAuger {
                        freq,
                        weight,
                        sym,
                        scale,
                    };
                }
                (
                    VariationKind::Auger {
                        freq,
                        weight,
                        sym,
                        scale,
                    },
                    Some(1),
                ) => {
                    kind = VariationKind::PostAuger {
                        freq,
                        weight,
                        sym,
                        scale,
                    };
                }
                (VariationKind::Waves2B(waves), Some(1)) => {
                    kind = VariationKind::PostWaves2B(waves);
                }
                (VariationKind::Waves23D { freq, scale }, Some(1)) => {
                    kind = VariationKind::PostWaves23D { freq, scale };
                }
                (VariationKind::BWRands(bw), Some(1)) => {
                    kind = VariationKind::PostBWRands(bw);
                }
                (
                    VariationKind::Voron {
                        k,
                        step,
                        num,
                        xseed,
                        yseed,
                    },
                    Some(1),
                ) => {
                    kind = VariationKind::PostVoron {
                        k,
                        step,
                        num,
                        xseed,
                        yseed,
                    };
                }
                (VariationKind::PreWave3DWf { .. }, Some(1)) => {
                    kind = VariationKind::PostNoopPreWave3DWf;
                }
                (VariationKind::ZScaleWf { ztranslate }, Some(1)) => {
                    kind = VariationKind::PostZScaleWf { ztranslate };
                }
                (VariationKind::MobiusN(m), Some(1)) => {
                    kind = VariationKind::PostMobiusN(m);
                }
                (VariationKind::Grid3DWf(g), Some(1)) => {
                    kind = VariationKind::PostGrid3DWf(g);
                }
                (VariationKind::DcPerlin(p), Some(1)) => {
                    kind = VariationKind::PostDcPerlin(p);
                }
                (VariationKind::Spherical, Some(-1)) => {
                    if !is_canonical_tag() {
                        return Err(
                            "pre spherical requires canonical double-quoted attributes".into()
                        );
                    }
                    kind = VariationKind::PreSphericalEnforced;
                }
                (VariationKind::Mobiq(m), Some(-1)) => {
                    kind = VariationKind::PreMobiq(m);
                }
                (VariationKind::Mobiq(m), Some(1)) => {
                    kind = VariationKind::PostMobiq(m);
                }
                (VariationKind::Mobius3DWithInverse(m), Some(-1)) => {
                    kind = VariationKind::PreMobius3DWithInverse(m);
                }
                (VariationKind::Mobius3DWithInverse(m), Some(1)) => {
                    kind = VariationKind::PostMobius3DWithInverse(m);
                }
                (VariationKind::PostMandelbox3dCrop(p), Some(0)) => {
                    if !is_canonical_tag() {
                        return Err(
                            "normal post_mandelbox3d_crop requires canonical double-quoted attributes"
                                .into(),
                        );
                    }
                    kind = VariationKind::NormalMandelbox3dCrop(p);
                }
                (
                    VariationKind::PostMirror {
                        axis,
                        shift,
                        scale,
                        color_shift,
                    },
                    Some(-1),
                ) => {
                    if !is_canonical_tag() {
                        return Err(
                            "pre post_mirror_wf requires canonical double-quoted attributes".into(),
                        );
                    }
                    kind = VariationKind::PreMirror {
                        axis,
                        shift,
                        scale,
                        color_shift,
                    };
                }
                (
                    VariationKind::Curl3D { .. }
                    | VariationKind::Waves2 { .. }
                    | VariationKind::Mobius { .. }
                    | VariationKind::Linear3D
                    | VariationKind::Blob3D { .. }
                    | VariationKind::Hypertile3D2 { .. }
                    | VariationKind::Splits { .. },
                    Some(1),
                ) => {
                    if !shadow_free_solid {
                        return Err(format!(
                                "unsupported {name} priority override: post {name} requires a supported solid xform"
                            ));
                    }
                    if !is_canonical_solid() {
                        return Err(format!(
                            "post {name} requires canonical double-quoted attributes"
                        ));
                    }
                    kind = match kind {
                        VariationKind::Curl3D { cx, cy, cz } => {
                            VariationKind::PostCurl3D { cx, cy, cz }
                        }
                        VariationKind::Waves2 { sx, sy, fx, fy } => {
                            VariationKind::PostWaves2 { sx, sy, fx, fy }
                        }
                        VariationKind::Mobius { coeffs } => VariationKind::PostMobius { coeffs },
                        VariationKind::Linear3D => VariationKind::PostLinear3D,
                        VariationKind::Blob3D { low, high, waves } => {
                            VariationKind::PostBlob3D { low, high, waves }
                        }
                        VariationKind::Hypertile3D2 {
                            pa,
                            cx,
                            c2,
                            c2x,
                            s2x,
                            s2y,
                            s2z,
                        } => VariationKind::PostHypertile3D2 {
                            pa,
                            cx,
                            c2,
                            c2x,
                            s2x,
                            s2y,
                            s2z,
                        },
                        VariationKind::Splits {
                            x,
                            y,
                            lshear,
                            rshear,
                            ushear,
                            dshear,
                        } => VariationKind::PostSplits {
                            x,
                            y,
                            lshear,
                            rshear,
                            ushear,
                            dshear,
                        },
                        _ => unreachable!("matched post-override variation kind"),
                    };
                }
                (_, Some(priority)) if priority == native => {}
                (k, Some(-1))
                    if native == 0
                        && !matches!(
                            k,
                            VariationKind::SubFlameWf { .. }
                                | VariationKind::RingSubFlame(_)
                                | VariationKind::StrangeAttractor
                        ) =>
                {
                    if !is_canonical_tag() {
                        return Err(format!(
                            "pre {name} requires canonical double-quoted attributes"
                        ));
                    }
                    priority_override = PriorityOverride::EnforcedPre;
                }
                (k, Some(1))
                    if native == 0
                        && !matches!(
                            k,
                            VariationKind::SubFlameWf { .. }
                                | VariationKind::RingSubFlame(_)
                                | VariationKind::StrangeAttractor
                        ) =>
                {
                    if !is_canonical_tag() {
                        return Err(format!(
                            "post {name} requires canonical double-quoted attributes"
                        ));
                    }
                    priority_override = PriorityOverride::EnforcedPost;
                }
                (VariationKind::PostLogTile2 { .. } | VariationKind::PreBlur, Some(0)) => {
                    if !is_canonical_tag() {
                        return Err(format!(
                            "normal {name} requires canonical double-quoted attributes"
                        ));
                    }
                    priority_override = PriorityOverride::EnforcedNormal;
                }
                (VariationKind::PostLogTile2 { .. }, Some(-1)) => {
                    if !is_canonical_tag() {
                        return Err(format!(
                            "pre {name} requires canonical double-quoted attributes"
                        ));
                    }
                    priority_override = PriorityOverride::EnforcedPre;
                }
                _ => return Err(format!("unsupported {name} priority override")),
            }
        }
        if variations.len() >= 128 {
            return Err("transform exceeds maximum supported variation count".into());
        }
        variations.push(Variation {
            kind,
            amount: finite(attr.value(), attr.name())?,
        });
        priority_overrides.push(priority_override);
    }
    if let Some((name, _)) = priorities.first() {
        let name = display_attr_name(name);
        return Err(format!(
            "{name}_fx_priority requires a supported {name} variation"
        ));
    }
    for attr in elem.attributes() {
        if let Some((inst_prefix, _)) = strip_index(attr.name()).1 {
            if !matched_indexed.contains(inst_prefix) {
                return Err(format!(
                    "unsupported indexed variation attribute: {}",
                    display_attr_name(attr.name())
                ));
            }
        }
    }
    if variations
        .iter()
        .any(|v| matches!(v.kind, VariationKind::LazySensen { .. }))
        && variations.iter().filter(|v| v.kind.is_ordinary()).count() > 1
    {
        return Err(
            "lazysensen cannot be combined with other normal-stage variations on one transform"
                .into(),
        );
    }
    if priority_overrides
        .iter()
        .all(|&p| p == PriorityOverride::Native)
    {
        priority_overrides.clear();
    }
    Ok(ParsedVariations {
        variations,
        priority_overrides,
        plot_formulas,
        subflames,
        glitchy2,
        pre_stabilize_tables,
    })
}
