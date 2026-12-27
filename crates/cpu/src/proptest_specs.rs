// SPDX-License-Identifier: GPL-3.0-or-later
//! Crate-internal specification property tests for `rwildfire-cpu` primitives.
//!
//! Kept under `#[cfg(test)]` so internal modules are verified directly without
//! exposing test-only public APIs.

use proptest::prelude::*;

use crate::{
    antialias::Antialias,
    fast_atan::atan2,
    fast_pow::{exp, log},
    fast_sin::{cos, sin},
    fast_sqrt::sqrt,
    filter::PrimaryKernel,
    marsaglia::Marsaglia,
    pixel_xml,
    saturation::saturate,
    solid_shading::{Light, LightDiffFuncPreset, Lighting, Material, Surface},
};
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use crate::{scene, scene::StillContract, solid_still};

const SOLID_BASE: &str = include_str!("../../../fixtures/solid-waves22.flame");
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
const ORDINARY_BASE: &str = include_str!("../../../fixtures/translation-only.flame");

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 96,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn solid_off_base() -> String {
    SOLID_BASE.replacen(" sld_render_shadow_type=\"FAST\"", "", 1)
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn finite_param() -> impl Strategy<Value = f64> {
    (-200i32..=200i32).prop_map(|n| f64::from(n) / 16.0)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn marsaglia_is_deterministic_nonconstant_and_bounded(seed in any::<i64>()) {
        let mut a = Marsaglia::seeded(seed);
        let mut b = Marsaglia::seeded(seed);
        let mut first = 0.0;
        let mut saw_distinct = false;
        for step in 0..32 {
            let va = a.next();
            let vb = b.next();
            prop_assert_eq!(va.to_bits(), vb.to_bits());
            prop_assert!(va.is_finite() && (0.0..=1.000001).contains(&va));
            if step == 0 {
                first = va;
            } else if va.to_bits() != first.to_bits() {
                saw_distinct = true;
            }
        }
        // Any non-degenerate seed must advance state across draws.
        if (seed << 16) as i32 != 0 {
            prop_assert!(saw_distinct);
        }
        let mut other = Marsaglia::seeded(seed.wrapping_add(1));
        prop_assert_ne!(Marsaglia::seeded(seed).next().to_bits(), other.next().to_bits());
    }

    #[test]
    fn fast_trig_and_math_match_standard_identities_and_quadrants(
        x in -1.0e5_f64..1.0e5_f64,
        pos in 1.0e-12_f64..1.0e12_f64,
        y in -1.0e4_f64..1.0e4_f64,
    ) {
        let s = sin(x);
        let c = cos(x);
        prop_assert!(s.is_finite() && c.is_finite());
        prop_assert!((s - x.sin()).abs() < 1e-11);
        prop_assert!((c - x.cos()).abs() < 1e-11);
        prop_assert!((s * s + c * c - 1.0).abs() < 1e-12);
        prop_assert!((sin(-x) + s).abs() < 1e-12);
        prop_assert!((cos(-x) - c).abs() < 1e-12);

        let r = sqrt(pos);
        prop_assert!(r.is_finite() && r >= 0.0);
        prop_assert!(((r * r - pos) / pos).abs() < 1e-12);

        let l = log(pos);
        prop_assert!(l.is_finite());
        prop_assert!(((exp(l) - pos) / pos).abs() < 1e-11);

        if x != 0.0 || y != 0.0 {
            let a = atan2(y, x);
            prop_assert!(a.is_finite());
            prop_assert!((a - y.atan2(x)).abs() < 1e-11);
            if y != 0.0 {
                prop_assert!((atan2(-y, x) + a).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn saturation_matches_jwildfire_hsl_invariants(
        r in any::<u8>(),
        g in any::<u8>(),
        b in any::<u8>(),
        gray in any::<u8>(),
        mid_gray in 16u8..=240u8,
        adj in -2.0_f64..=2.0_f64,
        neg_adj in -2.0_f64..=0.0_f64,
        pos_adj in 0.25_f64..=1.0_f64,
    ) {
        prop_assert_eq!(saturate([r, g, b], 0.0), [r, g, b]);
        prop_assert_eq!(saturate([0, 0, 0], adj), [0, 0, 0]);
        prop_assert_eq!(saturate([255, 255, 255], adj), [255, 255, 255]);
        prop_assert_eq!(saturate([gray, gray, gray], neg_adj), [gray, gray, gray]);

        // JWildfire's HSLRGBConverter initializes achromatic hue to 1.0 (red), so
        // positive saturation adjustments on mid-gray visibly tint toward red (R > G == B).
        let tinted = saturate([mid_gray, mid_gray, mid_gray], pos_adj);
        prop_assert!(tinted[0] > mid_gray && tinted[1] == tinted[2] && tinted[1] < mid_gray);

        let desat = saturate([r, g, b], -1.0);
        prop_assert_eq!(desat[0], desat[1]);
        prop_assert_eq!(desat[1], desat[2]);
    }

    #[test]
    fn primary_filter_kernels_are_odd_symmetric_and_normalized(
        kernel_idx in 0usize..4,
        radius_step in 1u32..=100,
        oversample in 1usize..=6,
    ) {
        let (kernel, radius) = match kernel_idx {
            0 => (PrimaryKernel::MitchellSmooth, if radius_step % 2 == 0 { 0.75 } else { 1.0 }),
            1 => (PrimaryKernel::Mitchell, f64::from(radius_step) / 100.0),
            2 => (PrimaryKernel::Gaussian, f64::from(radius_step) / 100.0),
            _ => (PrimaryKernel::SinePow10, 0.0),
        };
        prop_assert!(kernel.supports_radius(radius));
        prop_assert!(!kernel.supports_radius(-0.01));
        prop_assert!(!kernel.supports_radius(1.01));
        let built = kernel.build(radius, oversample);
        prop_assert_eq!(built.size % 2, 1);
        prop_assert_eq!(built.weights.len(), built.size * built.size);
        prop_assert!(built.weights.iter().all(|w| w.is_finite()));

        let border = built.border(oversample);
        if built.size <= oversample {
            prop_assert_eq!(border, 0);
        } else {
            prop_assert!(border * 2 + oversample == built.size || border * 2 + oversample + 1 == built.size);
        }

        if built.size == 1 {
            prop_assert_eq!(built.weights.as_slice(), &[1.0]);
        } else {
            let sum: f64 = built.weights.iter().sum();
            let expected = (oversample * oversample) as f64;
            prop_assert!((sum - expected).abs() < 1e-9, "sum={sum} expected={expected}");
            for i in 0..built.size {
                for j in 0..built.size {
                    let w = built.weights[i * built.size + j];
                    let wt = built.weights[j * built.size + i];
                    let wf = built.weights[(built.size - 1 - i) * built.size + j];
                    prop_assert!((w - wt).abs() < 1e-12);
                    prop_assert!((w - wf).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn solid_light_direction_is_unit_and_shading_is_nonzero_and_linear_in_weight(
        altitude in -180.0_f64..=180.0_f64,
        azimuth in -360.0_f64..=360.0_f64,
        weight in 0.25_f64..=4.0_f64,
        preset_idx in 0usize..4,
    ) {
        let dir = Light::direction(altitude, azimuth);
        let norm_sq = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
        prop_assert!((norm_sq - 1.0).abs() < 1e-12);

        let preset = [
            LightDiffFuncPreset::Cosa,
            LightDiffFuncPreset::CosaSquare,
            LightDiffFuncPreset::CosaHalve,
            LightDiffFuncPreset::CosaHalveSquare,
        ][preset_idx];
        let lighting = Lighting {
            balance: [1.0; 3],
            ao: Some([0.4, 0.2]),
            lights: vec![Light {
                direction: dir,
                cast: false,
                intensity: 1.0,
                rgb: [0.8, 0.7, 0.6],
            }],
            materials: vec![Material {
                ambient: 0.5,
                diffuse: 0.6,
                phong: 0.7,
                exponent: 12.0,
                phong_rgb: [1.0, 0.9, 0.8],
                reflection_intensity: 0.5,
                light_diff_func: preset,
            }],
        };
        let mut surface = Surface {
            normal: None,
            rgb: [120.0, 90.0, 60.0],
            background: [10.0, 20.0, 30.0],
            material: 0.0,
            occlusion: 0.25,
            visibility: None,
        };
        prop_assert!(lighting.shade(&surface, weight).is_none());

        surface.normal = Some([0.0, 0.0, 1.0]);
        let unit = lighting.shade(&surface, 1.0).unwrap();
        let scaled = lighting.shade(&surface, weight).unwrap();
        // Ambient alone (0.5 - 0.25*0.4 = 0.4) guarantees strictly positive RGB.
        for c in 0..3 {
            prop_assert!(unit[c] > 0.0 && scaled[c].is_finite() && scaled[c] > 0.0);
            prop_assert!((scaled[c] - unit[c] * weight).abs() <= 1e-9 * (1.0 + scaled[c].abs()));
        }
    }

    #[test]
    fn antialias_threshold_leaves_rng_untouched_when_inactive_and_jitters_above_threshold(
        seed in any::<i64>(),
        tiny in prop_oneof![Just(0.0), Just(1.0e-8), -1.0_f64..=1.0e-8_f64],
    ) {
        let mut rng_a = Marsaglia::seeded(seed);
        let mut rng_ref = Marsaglia::seeded(seed);
        prop_assert_eq!(Antialias { amount: tiny, radius: 0.5 }.jitter(&mut rng_a), [0.0, 0.0]);
        prop_assert_eq!(Antialias { amount: 0.5, radius: tiny }.jitter(&mut rng_a), [0.0, 0.0]);
        // Inactive jitter must not advance the RNG stream.
        prop_assert_eq!(rng_a.next().to_bits(), rng_ref.next().to_bits());

        // Active with amount=1.0 and radius > 1e-8 always jitters when next() > 0.
        let mut rng_active = Marsaglia::seeded(seed);
        let j = Antialias { amount: 1.0, radius: 0.5 }.jitter(&mut rng_active);
        prop_assert!(j[0].is_finite() && j[1].is_finite());
        prop_assert_ne!(j, [0.0, 0.0]);
    }

    #[test]
    fn pixel_xml_rejects_fast_oversample_and_non_cosa_under_fast_but_accepts_under_off(
        os in prop_oneof![Just(3usize), Just(6usize), 3usize..=6usize],
        preset in prop_oneof![Just("COSA_SQUARE"), Just("COSA_HALVE"), Just("COSA_HALVE_SQUARE")],
    ) {
        let fast_os = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{os}\""), 1);
        let err = pixel_xml::resolve(&fast_os, false).err().unwrap().to_string();
        prop_assert!(err.contains("OFF shadows"), "{err}");

        let off_os = fast_os.replacen(" sld_render_shadow_type=\"FAST\"", "", 1);
        let resolved = pixel_xml::resolve(&off_os, false).unwrap();
        prop_assert_eq!(resolved.oversample, os);

        let fast_diff = SOLID_BASE.replacen(
            "sld_render_enabled=\"1\"",
            &format!("sld_render_enabled=\"1\" sld_render_material_count=\"1\" sld_render_material_light_diif_func0=\"{preset}\""),
            1,
        );
        let diff_err = pixel_xml::resolve(&fast_diff, false).err().unwrap().to_string();
        prop_assert!(diff_err.contains("OFF shadows"), "{diff_err}");

        let off_diff = fast_diff.replacen(" sld_render_shadow_type=\"FAST\"", "", 1);
        prop_assert!(pixel_xml::resolve(&off_diff, false).is_ok());
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(config())]

    #[test]
    fn solid_extrude_accepts_shadow_free_and_rejects_fast_or_bad_priority(
        amount in (-200i32..=200i32).prop_filter("nonzero", |&n| n != 0).prop_map(|n| f64::from(n) / 16.0),
        root_face in finite_param(),
        bad_priority in prop_oneof![Just(-1i32), Just(1i32), -10i32..=-1i32, 1i32..=10i32],
    ) {
        let base = solid_off_base();
        let valid = base.replacen(
            "linear3D=\"1\"",
            &format!("linear3D=\"1\" extrude=\"{amount}\" extrude_fx_priority=\"0\" extrude_root_face=\"{root_face}\""),
            1,
        );
        prop_assert!(solid_still::prepare(&valid, StillContract::LINUX_CORPUS).is_ok());

        let bad_prio = valid.replacen(
            "extrude_fx_priority=\"0\"",
            &format!("extrude_fx_priority=\"{bad_priority}\""),
            1,
        );
        let prio_err = solid_still::prepare(&bad_prio, StillContract::LINUX_CORPUS).err().unwrap().to_string();
        prop_assert!(prio_err.contains("priority override"), "{prio_err}");

        let fast = valid.replacen(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\"",
            1,
        );
        let fast_err = solid_still::prepare(&fast, StillContract::LINUX_CORPUS).err().unwrap().to_string();
        prop_assert!(fast_err.contains("shadow-free solid"), "{fast_err}");

        let non_solid = ORDINARY_BASE.replacen(
            "linear3D=\"0.75\"",
            &format!("linear3D=\"0.75\" extrude=\"{amount}\""),
            1,
        );
        let non_solid_err = scene::parse(&non_solid).err().unwrap();
        prop_assert!(non_solid_err.contains("shadow-free solid"), "{non_solid_err}");
    }

    #[test]
    fn solid_post_point_symmetry_order_cap_and_priority_fail_closed(
        cx in finite_param(),
        cy in finite_param(),
        shift in finite_param(),
        valid_order in prop_oneof![Just("-3".to_owned()), Just("1".to_owned()), Just("1023.5".to_owned()), Just("1024".to_owned()), (-16i32..=1024i32).prop_map(|n| n.to_string())],
        over_cap_order in prop_oneof![Just("1024.5".to_owned()), Just("1025".to_owned()), (1025i32..=5000i32).prop_map(|n| n.to_string())],
        bad_priority in prop_oneof![Just(0i32), Just(-1i32), Just(2i32), -10i32..=0i32, 2i32..=10i32],
    ) {
        let base = solid_off_base();
        let make = |order: &str, prio: i32| {
            base.replacen(
                "linear3D=\"1\"",
                &format!(
                    "linear3D=\"1\" post_point_symmetry_wf=\"0.75\" post_point_symmetry_wf_fx_priority=\"{prio}\" \
                     post_point_symmetry_wf_centre_x=\"{cx}\" post_point_symmetry_wf_centre_y=\"{cy}\" \
                     post_point_symmetry_wf_order=\"{order}\" post_point_symmetry_wf_colorshift=\"{shift}\""
                ),
                1,
            )
        };
        prop_assert!(solid_still::prepare(&make(&valid_order, 1), StillContract::LINUX_CORPUS).is_ok());
        let cap_err = solid_still::prepare(&make(&over_cap_order, 1), StillContract::LINUX_CORPUS).err().unwrap().to_string();
        prop_assert!(cap_err.contains("order"), "{cap_err}");
        let prio_err = solid_still::prepare(&make("4", bad_priority), StillContract::LINUX_CORPUS).err().unwrap().to_string();
        prop_assert!(prio_err.contains("priority override"), "{prio_err}");
    }

    #[test]
    fn solid_canonical_xml_rejects_noncanonical_spellings_and_accepts_safe_names(
        safe_word in "[A-Za-z0-9 _.]{1,24}",
    ) {
        let base = solid_off_base().replacen("linear3D=\"1\"", "linear3D=\"1\" extrude=\"0.5\"", 1);
        let with_name = base.replacen("<xform ", &format!("<xform name=\"xmlns {safe_word}\" "), 1);
        prop_assert!(solid_still::prepare(&with_name, StillContract::LINUX_CORPUS).is_ok());

        for noncanonical in [
            format!("<!-- {safe_word} -->\n{base}"),
            format!("<?jwf {safe_word} ?>\n{base}"),
            base.replacen("<xform ", "<xform\n", 1),
            base.replacen("<palette ", "<palette\t", 1),
            base.replacen("</flame>", "</flame >", 1),
            base.replacen("extrude=\"0.5\"", "extrude='0.5'", 1),
            base.replacen("<xform ", "<xform xmlns:xml=\"http://www.w3.org/XML/1998/namespace\" ", 1),
            base.replacen("<xform ", &format!("<xform name=\"{safe_word}>x\" "), 1),
        ] {
            let err = solid_still::prepare(&noncanonical, StillContract::LINUX_CORPUS)
                .err()
                .unwrap()
                .to_string();
            prop_assert!(err.contains("canonical double-quoted attributes"), "{err}");
        }
    }

    #[test]
    fn solid_oversample_bounds_fail_closed(
        good_off_os in prop_oneof![Just(1usize), Just(6usize), 1usize..=6usize],
        bad_off_os in prop_oneof![Just(0usize), Just(7usize), 7usize..=32usize],
        good_fast_os in prop_oneof![Just(1usize), Just(2usize)],
        bad_fast_os in prop_oneof![Just(3usize), 3usize..=16usize],
    ) {
        let ok_off = solid_off_base().replacen("oversample=\"1\"", &format!("oversample=\"{good_off_os}\""), 1);
        prop_assert!(solid_still::prepare(&ok_off, StillContract::LINUX_CORPUS).and_then(|_| pixel_xml::resolve(&ok_off, true)).is_ok());

        let off = solid_off_base().replacen("oversample=\"1\"", &format!("oversample=\"{bad_off_os}\""), 1);
        prop_assert!(solid_still::prepare(&off, StillContract::LINUX_CORPUS).is_err());

        let ok_fast = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{good_fast_os}\""), 1);
        prop_assert!(solid_still::prepare(&ok_fast, StillContract::LINUX_CORPUS).and_then(|_| pixel_xml::resolve(&ok_fast, true)).is_ok());

        let fast = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{bad_fast_os}\""), 1);
        let fast_admitted = solid_still::prepare(&fast, StillContract::LINUX_CORPUS)
            .and_then(|_| pixel_xml::resolve(&fast, true));
        prop_assert!(fast_admitted.is_err());
    }
}
