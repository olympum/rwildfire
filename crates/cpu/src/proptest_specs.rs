// SPDX-License-Identifier: GPL-3.0-or-later
//! Crate-internal specification property tests for `rwildfire-cpu` primitives.
//!
//! Kept under `#[cfg(test)]` so internal modules are verified directly without
//! exposing test-only public APIs.

use proptest::prelude::*;

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use crate::java_half_power::half_power;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use crate::java_log;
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
    solid_ao::{self, AoSettings},
    solid_camera::{Camera, View},
    solid_plot::{PlotPoint, Plotter},
    solid_raster::{CameraHit, SolidRaster},
    solid_shading::{Light, LightDiffFuncPreset, Lighting, Material, Surface},
    solid_shadow::{FastShadowMap, LightProjection},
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
        let u = (seed << 16) as i32;
        let (mut w, mut z) = (u, u >> 16);
        let mut first = 0.0;
        let mut saw_distinct = false;
        for step in 0..32 {
            z = 36969i32.wrapping_mul(z & 65535).wrapping_add(z >> 16);
            w = 18000i32.wrapping_mul(w & 65535).wrapping_add(w >> 16);
            let expected = (f64::from((z << 16).wrapping_add(w)) * (1.0 / 2147483647.0)).abs();
            let va = a.next();
            let vb = b.next();
            prop_assert_eq!(va.to_bits(), vb.to_bits());
            prop_assert_eq!(va.to_bits(), expected.to_bits());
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

        let mut unseeded = Marsaglia::unseeded();
        let (mut uw, mut uz) = (12_244_355_i32, 34_384_i32);
        for _ in 0..4 {
            uz = 36969i32.wrapping_mul(uz & 65535).wrapping_add(uz >> 16);
            uw = 18000i32.wrapping_mul(uw & 65535).wrapping_add(uw >> 16);
            let expected = (f64::from((uz << 16).wrapping_add(uw)) * (1.0 / 2147483647.0)).abs();
            prop_assert_eq!(unseeded.next().to_bits(), expected.to_bits());
        }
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
        seed in any::<i64>().prop_filter("nonzero low 16 bits", |s| (*s << 16) as i32 != 0),
        tiny in prop_oneof![Just(0.0), Just(1.0e-8), -1.0_f64..=1.0e-8_f64],
        amount in 0.05_f64..=0.95_f64,
        radius in 0.05_f64..=1.0_f64,
    ) {
        let mut rng_a = Marsaglia::seeded(seed);
        let mut rng_ref = Marsaglia::seeded(seed);
        prop_assert_eq!(Antialias { amount: tiny, radius: 0.5 }.jitter(&mut rng_a), [0.0, 0.0]);
        prop_assert_eq!(Antialias { amount: 0.5, radius: tiny }.jitter(&mut rng_a), [0.0, 0.0]);
        // Inactive jitter must not advance the RNG stream.
        prop_assert_eq!(rng_a.next().to_bits(), rng_ref.next().to_bits());

        // Active jitter consumes 1 draw on rejection and 3 draws on acceptance,
        // mapping the third draw across the full [0, 2*pi) angle range.
        let mut rng_prob = Marsaglia::seeded(seed);
        let mut rng_expected = Marsaglia::seeded(seed);
        let u_accept = rng_expected.next();
        let actual = Antialias { amount, radius }.jitter(&mut rng_prob);
        if u_accept > 1.0 - amount {
            let u_r = rng_expected.next();
            let u_a = rng_expected.next();
            let dr = exp(radius * sqrt(-crate::java_log::log(u_r))) - 1.0;
            let da = u_a * 2.0 * std::f64::consts::PI;
            prop_assert_eq!(actual[0].to_bits(), (dr * cos(da)).to_bits());
            prop_assert_eq!(actual[1].to_bits(), (dr * sin(da)).to_bits());
        } else {
            prop_assert_eq!(actual, [0.0, 0.0]);
        }
        prop_assert_eq!(rng_prob.next().to_bits(), rng_expected.next().to_bits());

        // Exact acceptance boundary (rng.next() == 1.0 - amount) must reject and consume 1 draw.
        if (1.0 - u_accept) > 1.0e-8 {
            let mut rng_eq = Marsaglia::seeded(seed);
            let mut rng_eq_ref = Marsaglia::seeded(seed);
            let _ = rng_eq_ref.next();
            let boundary_amt = 1.0 - u_accept;
            if 1.0 - boundary_amt == u_accept {
                let eq_res = Antialias {
                    amount: boundary_amt,
                    radius,
                }
                .jitter(&mut rng_eq);
                prop_assert_eq!(eq_res, [0.0, 0.0]);
                prop_assert_eq!(rng_eq.next().to_bits(), rng_eq_ref.next().to_bits());
            }
        }

        // Full-probability jitter covers all four quadrants over consecutive draws.
        let mut rng_quads = Marsaglia::seeded(741_103_597);
        let mut seen = [false; 4];
        for _ in 0..32 {
            let [jx, jy] = Antialias { amount: 1.0, radius: 0.5 }.jitter(&mut rng_quads);
            prop_assert!(jx.is_finite() && jy.is_finite());
            prop_assert_ne!([jx, jy], [0.0, 0.0]);
            let q = usize::from(jx < 0.0) | (usize::from(jy < 0.0) << 1);
            seen[q] = true;
        }
        prop_assert!(seen.into_iter().all(|hit| hit));
    }

    #[test]
    fn solid_plotter_routes_visibility_lights_and_rounds_pixel_centers(
        x in 1.0_f64..8.0_f64,
        y in 1.0_f64..8.0_f64,
        z in -4.0_f64..4.0_f64,
        seed in any::<i64>().prop_filter("nonzero low 16 bits", |s| (*s << 16) as i32 != 0),
    ) {
        let view = View::new(
            Camera {
                orientation: [0.0; 4],
                perspective: 0.0,
                position: [0.0; 3],
                #[cfg(all(
                    any(target_os = "linux", target_os = "windows"),
                    target_arch = "x86_64"
                ))]
                focus: None,
            },
            [10, 10],
            [10, 10],
            0,
            1.0,
            [5.0, 5.0],
        );
        let light0 = LightProjection::new(15.0, 25.0);
        let light2 = LightProjection::new(-20.0, 40.0);
        let lights = [Some(light0), None, Some(light2)];
        let plotter = Plotter {
            view: &view,
            raster: [10, 10],
            lights: &lights,
            antialias: Antialias::default(),
        };

        // Hidden points neither emit light samples nor consume RNG.
        let mut rng_hidden = Marsaglia::seeded(seed);
        let mut rng_ref = Marsaglia::seeded(seed);
        let mut emitted = Vec::new();
        let hidden = plotter.route(
            PlotPoint {
                world: [x, y, z],
                hidden: true,
                receive_only_shadows: false,
            },
            &mut rng_hidden,
            |idx, pt| emitted.push((idx, pt)),
        );
        prop_assert!(hidden.is_none());
        prop_assert!(emitted.is_empty());
        prop_assert_eq!(rng_hidden.next().to_bits(), rng_ref.next().to_bits());

        // Visible receive-only points skip light emission and round with +0.5 on both axes.
        let mut rng_recv = Marsaglia::seeded(seed);
        let recv = plotter.route(
            PlotPoint {
                world: [x, y, z],
                hidden: false,
                receive_only_shadows: true,
            },
            &mut rng_recv,
            |idx, pt| emitted.push((idx, pt)),
        );
        prop_assert!(emitted.is_empty());
        let sample = recv.unwrap();
        prop_assert_eq!(sample.pixel, [(x + 0.5) as usize, (y + 0.5) as usize]);
        prop_assert_eq!(sample.depth.to_bits(), z.to_bits());
        prop_assert_eq!(sample.focus_distance.to_bits(), 0.0_f64.to_bits());

        // Shadow casters emit to every active light even when outside the camera frustum.
        let outside = [15.0, 15.0, z];
        let mut rng_out = Marsaglia::seeded(seed);
        let mut rng_out_ref = Marsaglia::seeded(seed);
        let out_res = plotter.route(
            PlotPoint {
                world: outside,
                hidden: false,
                receive_only_shadows: false,
            },
            &mut rng_out,
            |idx, pt| emitted.push((idx, pt)),
        );
        prop_assert!(out_res.is_none());
        prop_assert_eq!(emitted.len(), 2);
        prop_assert_eq!(emitted[0].0, 0);
        prop_assert_eq!(emitted[0].1.map(f64::to_bits), lights[0].as_ref().unwrap().project(outside).map(f64::to_bits));
        prop_assert_eq!(emitted[1].0, 2);
        prop_assert_eq!(emitted[1].1.map(f64::to_bits), lights[2].as_ref().unwrap().project(outside).map(f64::to_bits));
        prop_assert_eq!(rng_out.next().to_bits(), rng_out_ref.next().to_bits());

        // Upper pixel bounds reject coordinates whose rounded pixel equals raster width/height.
        let mut rng_edge = Marsaglia::seeded(seed);
        let edge_x = plotter.route(
            PlotPoint {
                world: [9.6, 5.0, 0.0],
                hidden: false,
                receive_only_shadows: true,
            },
            &mut rng_edge,
            |_, _| {},
        );
        prop_assert!(edge_x.is_none());
        let edge_y = plotter.route(
            PlotPoint {
                world: [5.0, 9.6, 0.0],
                hidden: false,
                receive_only_shadows: true,
            },
            &mut rng_edge,
            |_, _| {},
        );
        prop_assert!(edge_y.is_none());

        // Active jitter shifts the routed pixel using the RNG stream.
        let jitter_plotter = Plotter {
            view: &view,
            raster: [10, 10],
            lights: &[],
            antialias: Antialias {
                amount: 1.0,
                radius: 0.25,
            },
        };
        let mut rng_j = Marsaglia::seeded(seed);
        let mut rng_j_ref = Marsaglia::seeded(seed);
        let [dx, dy] = Antialias {
            amount: 1.0,
            radius: 0.25,
        }
        .jitter(&mut rng_j_ref);
        let got_j = jitter_plotter.route(
            PlotPoint {
                world: [x, y, z],
                hidden: false,
                receive_only_shadows: true,
            },
            &mut rng_j,
            |_, _| {},
        );
        let expected_x = usize::try_from((x + dx + 0.5) as i32).ok().filter(|&v| v < 10);
        let expected_y = usize::try_from((y + dy + 0.5) as i32).ok().filter(|&v| v < 10);
        match (expected_x, expected_y) {
            (Some(ex), Some(ey)) => prop_assert_eq!(got_j.unwrap().pixel, [ex, ey]),
            _ => prop_assert!(got_j.is_none()),
        }
    }

    #[test]
    fn solid_raster_resolves_nonsquare_geometry_dof_and_cancellation(
        w in 3usize..=4,
        extra_h in 1usize..=3,
        dof in 0.1_f64..=2.0_f64,
        oversample in 1usize..=4,
        distance in 0.5_f64..=5.0_f64,
    ) {
        let h = w + extra_h;
        let build_raster = |with_light: bool| {
            let lights = if with_light {
                vec![
                    None,
                    Some((
                        LightProjection::new(0.0, 0.0),
                        FastShadowMap::new(64, 1.0, 0.01, 0.5),
                    )),
                ]
            } else {
                vec![]
            };
            let mut raster = SolidRaster::new([w, h], lights);
            if with_light {
                raster.light(1, [0.0, 0.0, 1.0]);
            }
            for y in 0..h {
                for x in 0..w {
                    if x == w - 1 && y == h - 1 {
                        continue;
                    }
                    let z = 0.25 * x as f64 + 0.5 * y as f64;
                    raster.camera(CameraHit {
                        pixel: [x, y],
                        depth: z,
                        origin: [x as f64, y as f64, z],
                        rgb: [x as f64, y as f64, 1.0],
                        material: 1.0,
                        distance,
                        receive_only: false,
                    });
                }
            }
            // Equal depth must keep the first sample; strictly greater depth replaces it.
            raster.camera(CameraHit {
                pixel: [1, 1],
                depth: 0.75,
                origin: [1.0, 1.0, 0.75],
                rgb: [99.0, 99.0, 99.0],
                material: 9.0,
                distance: 99.0,
                receive_only: false,
            });
            raster.camera(CameraHit {
                pixel: [0, 0],
                depth: 2.0,
                origin: [0.0, 0.0, 2.0],
                rgb: [-1.0, 5.0, 5.0],
                material: 2.0,
                distance,
                receive_only: true,
            });
            raster
        };

        let resolved = build_raster(true).finish_cancellable(None, dof, oversample, &|| false).unwrap();
        prop_assert!(resolved.has_shadows);
        prop_assert_eq!(resolved.bins.len(), w * h);
        prop_assert_eq!(resolved.visibility.len(), w * h * 2);
        // Empty light slot returns 1.0; warming shadow slot returns 1.0 (not shadowed).
        prop_assert!(resolved.visibility.iter().all(|&v| v == 1.0));

        // Pixel (0,0) won the deeper negative-RGB receive-only hit.
        prop_assert_eq!(resolved.bins[0].rgb, [0.0; 3]);
        prop_assert_eq!(resolved.bins[0].material, -1.0);
        // Pixel (1,1) retained its first hit on equal depth.
        let tie = &resolved.bins[w + 1];
        prop_assert_eq!(tie.rgb, [1.0, 1.0, 1.0]);
        prop_assert_eq!(tie.material, 1.0);
        prop_assert!(tie.present);
        let expected_dist = (f64::from(distance as f32) * (dof * sqrt((w * w + h * h) as f64) / (1000.0 * oversample as f64))).abs();
        prop_assert!((tie.distance - expected_dist).abs() < 1e-12);
        // Verify non-square indexing for normal_at / depth_at on bottom-left (0, h - 1)
        // of plane z = 0.25*x + 0.5*y (all in-bounds neighbor pairs produce [-(-0.25), -(-0.5), -1] normalized).
        let bl = &resolved.bins[(h - 1) * w];
        prop_assert!(bl.present);
        prop_assert!((bl.depth - (0.5 * (h - 1) as f64) as f32).abs() < 1e-6);
        let inv_norm = 1.0 / sqrt(0.25 * 0.25 + 0.5 * 0.5 + 1.0);
        prop_assert!((f64::from(bl.normal[0]) - 0.25 * inv_norm).abs() < 1e-5);
        prop_assert!((f64::from(bl.normal[1]) - 0.5 * inv_norm).abs() < 1e-5);
        prop_assert!((f64::from(bl.normal[2]) - (-inv_norm)).abs() < 1e-5);
        // Corner (w - 1, h - 1) had no hit, so it is absent and zeroed.
        let empty = &resolved.bins[w * h - 1];
        prop_assert!(!empty.present);
        prop_assert_eq!(empty.rgb, [0.0; 3]);
        prop_assert_eq!(empty.normal, [0.0; 3]);
        prop_assert_eq!(empty.depth, 0.0);

        let no_dof = build_raster(false).finish_cancellable(None, 1.0e-8, oversample, &|| false).unwrap();
        prop_assert!(!no_dof.has_shadows);
        prop_assert!(no_dof.bins.iter().all(|b| b.distance == 0.0));

        let ao = AoSettings {
            search_radius: 120.0,
            blur_radius: 0.25,
            falloff: 1.0,
            radial_samples: 4,
            azimuth_samples: 8,
        };
        prop_assert!(build_raster(false).finish_cancellable(Some(&ao), 0.0, 1, &|| true).is_err());
        let with_ao = build_raster(false).finish_cancellable(Some(&ao), 0.0, 1, &|| false).unwrap();
        let ref_depth: Vec<f32> = with_ao
            .bins
            .iter()
            .map(|b| if b.present { b.depth } else { -f32::MAX })
            .collect();
        let ref_normals: Vec<[f32; 3]> = with_ao
            .bins
            .iter()
            .map(|b| if b.present { b.normal } else { [-f32::MAX; 3] })
            .collect();
        let expected_ao =
            solid_ao::calculate_cancellable(w, h, &ref_depth, &ref_normals, &ao, &|| false)
                .unwrap();
        for (bin, exp_ao) in with_ao.bins.iter().zip(expected_ao) {
            prop_assert_eq!(bin.ao.to_bits(), exp_ao.to_bits());
        }
        prop_assert_eq!(with_ao.bins[w * h - 1].ao, 0.0);
    }

    #[test]
    fn pixel_xml_accepts_oversample_and_non_cosa_under_off_fast_smooth_and_rejects_bogus(
        os in prop_oneof![Just(3usize), Just(6usize), 3usize..=6usize],
        preset in prop_oneof![Just("COSA_SQUARE"), Just("COSA_HALVE"), Just("COSA_HALVE_SQUARE")],
    ) {
        let fast_os = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{os}\""), 1);
        let resolved_fast = pixel_xml::resolve(&fast_os, false).unwrap();
        prop_assert_eq!(resolved_fast.oversample, os);

        let off_os = fast_os.replacen(" sld_render_shadow_type=\"FAST\"", "", 1);
        let resolved = pixel_xml::resolve(&off_os, false).unwrap();
        prop_assert_eq!(resolved.oversample, os);

        let smooth_os = fast_os.replacen("sld_render_shadow_type=\"FAST\"", "sld_render_shadow_type=\"SMOOTH\"", 1);
        let resolved_smooth = pixel_xml::resolve(&smooth_os, false).unwrap();
        prop_assert_eq!(resolved_smooth.oversample, os);

        let bogus_os = fast_os.replacen("sld_render_shadow_type=\"FAST\"", "sld_render_shadow_type=\"BOGUS\"", 1);
        prop_assert!(pixel_xml::resolve(&bogus_os, false).is_err());

        let fast_diff = SOLID_BASE.replacen(
            "sld_render_enabled=\"1\"",
            &format!("sld_render_enabled=\"1\" sld_render_material_count=\"1\" sld_render_material_light_diif_func0=\"{preset}\""),
            1,
        );
        prop_assert!(pixel_xml::resolve(&fast_diff, false).is_ok());

        let smooth_diff = fast_diff.replacen("sld_render_shadow_type=\"FAST\"", "sld_render_shadow_type=\"SMOOTH\"", 1);
        prop_assert!(pixel_xml::resolve(&smooth_diff, false).is_ok());

        let off_diff = fast_diff.replacen(" sld_render_shadow_type=\"FAST\"", "", 1);
        prop_assert!(pixel_xml::resolve(&off_diff, false).is_ok());
    }
}

#[test]
fn solid_raster_routes_light_samples_into_shadow_map() {
    let mut raster = SolidRaster::new(
        [2, 2],
        vec![
            None,
            Some((
                LightProjection::new(0.0, 0.0),
                FastShadowMap::new(64, 1.0, 0.01, 0.5),
            )),
        ],
    );
    raster.camera(CameraHit {
        pixel: [0, 0],
        depth: 2.0,
        origin: [0.0, 0.0, 2.0],
        rgb: [1.0, 1.0, 1.0],
        material: 0.0,
        distance: 0.0,
        receive_only: false,
    });
    // Exhaust FastShadowMap warmup (40_960 samples) and cover (0, 0) at z = 10.0.
    for _ in 0..40_961 {
        raster.light(1, [0.0, 0.0, 10.0]);
    }
    let resolved = raster.finish_cancellable(None, 0.0, 1, &|| false).unwrap();
    assert_eq!(resolved.visibility[0], 1.0);
    assert_eq!(resolved.visibility[1], 0.5);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
proptest! {
    #![proptest_config(config())]

    #[test]
    fn java_log_matches_special_and_positive_contracts(
        pos in 1.0e-12_f64..1.0e12_f64,
        neg in -1.0e12_f64..-1.0e-12_f64,
    ) {
        prop_assert_eq!(java_log::log(0.0), f64::NEG_INFINITY);
        prop_assert_eq!(java_log::log(-0.0), f64::NEG_INFINITY);
        prop_assert_eq!(java_log::log(f64::INFINITY), f64::INFINITY);
        prop_assert_eq!(java_log::log(f64::NAN).to_bits(), f64::NAN.to_bits());
        prop_assert_eq!(java_log::log(neg).to_bits(), f64::NAN.to_bits());

        let got = java_log::log(pos);
        let expected = pos.ln();
        prop_assert!(got.is_finite());
        prop_assert!((got - expected).abs() <= 1e-13 * (1.0 + expected.abs()));
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(config())]

    #[test]
    fn java_half_power_matches_special_and_positive_contracts(
        pos in 1.0e-12_f64..1.0e12_f64,
        neg in -1.0e12_f64..-1.0e-12_f64,
    ) {
        prop_assert_eq!(half_power(0.0).to_bits(), 0.0_f64.to_bits());
        prop_assert_eq!(half_power(-0.0).to_bits(), 0.0_f64.to_bits());
        prop_assert_eq!(half_power(f64::INFINITY), f64::INFINITY);
        prop_assert!(half_power(f64::NAN).is_nan());
        prop_assert!(half_power(neg).is_nan());

        let root = half_power(pos);
        prop_assert!(root.is_finite() && root > 0.0);
        prop_assert!(((root * root - pos) / pos).abs() < 1e-13);
    }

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
        prop_assert!(solid_still::prepare(&fast, StillContract::LINUX_CORPUS).is_ok());

        let smooth = valid.replacen(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"SMOOTH\"",
            1,
        );
        prop_assert!(solid_still::prepare(&smooth, StillContract::LINUX_CORPUS).is_ok());

        let bogus = valid.replacen(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
            1,
        );
        let bogus_err = solid_still::prepare(&bogus, StillContract::LINUX_CORPUS).err().unwrap().to_string();
        prop_assert!(bogus_err.contains("unsupported solid shadow type"), "{bogus_err}");

        let non_solid = ORDINARY_BASE.replacen(
            "linear3D=\"0.75\"",
            &format!("linear3D=\"0.75\" extrude=\"{amount}\" extrude_fx_priority=\"0\" extrude_root_face=\"{root_face}\""),
            1,
        );
        prop_assert!(scene::parse(&non_solid).is_ok());
        let non_solid_bad_prio = non_solid.replacen(
            "extrude_fx_priority=\"0\"",
            &format!("extrude_fx_priority=\"{bad_priority}\""),
            1,
        );
        let non_solid_err = scene::parse(&non_solid_bad_prio).err().unwrap();
        prop_assert!(non_solid_err.contains("priority override"), "{non_solid_err}");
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
        good_os in prop_oneof![Just(1usize), Just(6usize), 1usize..=6usize],
        bad_os in prop_oneof![Just(0usize), Just(7usize), 7usize..=32usize],
    ) {
        let ok_off = solid_off_base().replacen("oversample=\"1\"", &format!("oversample=\"{good_os}\""), 1);
        prop_assert!(solid_still::prepare(&ok_off, StillContract::LINUX_CORPUS).and_then(|_| pixel_xml::resolve(&ok_off, true)).is_ok());

        let off = solid_off_base().replacen("oversample=\"1\"", &format!("oversample=\"{bad_os}\""), 1);
        prop_assert!(solid_still::prepare(&off, StillContract::LINUX_CORPUS).is_err());

        let ok_fast = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{good_os}\""), 1);
        prop_assert!(solid_still::prepare(&ok_fast, StillContract::LINUX_CORPUS).and_then(|_| pixel_xml::resolve(&ok_fast, true)).is_ok());

        let fast = SOLID_BASE.replacen("oversample=\"1\"", &format!("oversample=\"{bad_os}\""), 1);
        let fast_admitted = solid_still::prepare(&fast, StillContract::LINUX_CORPUS)
            .and_then(|_| pixel_xml::resolve(&fast, true));
        prop_assert!(fast_admitted.is_err());
    }
}
