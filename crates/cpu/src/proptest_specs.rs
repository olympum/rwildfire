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
    fast_tan::tan,
    filter::PrimaryKernel,
    indexed_xml,
    marsaglia::Marsaglia,
    pixel_xml,
    saturation::saturate,
    solid_ao::{self, AoSettings},
    solid_camera::{Camera, View},
    solid_pixels::{SolidPixels, Tone},
    solid_plot::{PlotPoint, Plotter},
    solid_post_dof::Bokeh,
    solid_raster::{CameraHit, SolidRaster},
    solid_shading::{Light, LightDiffFuncPreset, Lighting, Material, Surface},
    solid_shadow::{FastShadowMap, LightProjection},
};
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use crate::{
    render::{RenderRequest, Sampler},
    scene,
    scene::StillContract,
    solid_camera::Focus,
    solid_still,
};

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

proptest! {
    #![proptest_config(config())]

    #[test]
    fn fast_tan_matches_std_tan_across_table_cotangent_fold_and_large_angles(
        small in 0.0_f64..1.34,
        cotan in 1.35_f64..1.56,
        folded in 1.58_f64..3.13,
        mid in 3.2_f64..1590.0,
        large in 1600.0_f64..50_000.0,
        sign in prop_oneof![Just(1.0_f64), Just(-1.0_f64)],
    ) {
        prop_assert_eq!(tan(0.0).to_bits(), 0.0_f64.to_bits());
        // `fast_tan::tan` checks `angle < 0.0`, matching JWildfire's sign handling for -0.0.
        prop_assert_eq!(tan(-0.0).to_bits(), 0.0_f64.to_bits());

        for x in [small, cotan, folded, mid, large] {
            let angle = sign * x;
            let expected = angle.tan();
            if angle.cos().abs() < 1.0e-3 || expected.abs() > 1.0e4 {
                continue;
            }
            let got = tan(angle);
            prop_assert!(got.is_finite(), "angle={angle} got={got}");
            prop_assert!(
                (got - expected).abs() <= 1.0e-12 * (1.0 + expected.abs()),
                "angle={angle} got={got} expected={expected}"
            );
            prop_assert!((tan(-angle) + got).abs() <= 1.0e-12 * (1.0 + got.abs()));
        }

        // Pin exact folding boundary (index == 4096) and immediate neighbor (index == 4097),
        // plus the exact cotangent-table switch boundary (index == 3505 == TABS_SIZE).
        let step = std::f64::consts::FRAC_PI_2 / 4096.0;
        let half_pi = std::f64::consts::FRAC_PI_2;
        let tan_half_pi = tan(half_pi);
        let tan_neg_half_pi = tan(-half_pi);
        prop_assert!(tan_half_pi.is_finite() && tan_half_pi > 1.0e15, "got={tan_half_pi}");
        prop_assert_eq!(tan_neg_half_pi.to_bits(), (-tan_half_pi).to_bits());
        for angle in [3505.0 * step, 4095.0 * step, 4097.0 * step] {
            let expected = angle.tan();
            let got = tan(angle);
            prop_assert!(
                (got - expected).abs() <= 1.0e-12 * (1.0 + expected.abs()),
                "angle={angle} got={got} expected={expected}"
            );
        }

        // Pin large-angle reduction branches where remainder_two_pi falls below -pi/2 or above +pi/2.
        let over_half_pi = 1600.0 - 1600.0_f64.rem_euclid(std::f64::consts::TAU) + 2.1;
        let under_neg_half_pi = -over_half_pi;
        for angle in [over_half_pi, under_neg_half_pi] {
            let expected = angle.tan();
            let got = tan(angle);
            prop_assert!(
                (got - expected).abs() <= 1.0e-12 * (1.0 + expected.abs()),
                "angle={angle} got={got} expected={expected}"
            );
        }

        // Pin near-boundary modulo threshold (just below and just above MAX_VALUE_FOR_INT_MODULO).
        for angle in [1592.3_f64, 1592.5_f64, -1592.3_f64, -1592.5_f64] {
            let expected = angle.tan();
            let got = tan(angle);
            prop_assert!(
                (got - expected).abs() <= 1.0e-12 * (1.0 + expected.abs()),
                "angle={angle} got={got} expected={expected}"
            );
        }
    }

    #[test]
    fn light_projection_matches_euler_rotation_and_is_orthonormal(
        altitude in -180.0_f64..=180.0_f64,
        azimuth in -360.0_f64..=360.0_f64,
        px in -10.0_f64..=10.0_f64,
        py in -10.0_f64..=10.0_f64,
        pz in -10.0_f64..=10.0_f64,
    ) {
        let proj = LightProjection::new(altitude, azimuth);
        let a = (-altitude).to_radians();
        let b = (-azimuth).to_radians();
        // Ry(b) * p, then Rx(a).
        let rx = px * b.cos() + pz * b.sin();
        let ry = py;
        let rz = -px * b.sin() + pz * b.cos();
        let expected = [
            rx,
            ry * a.cos() - rz * a.sin(),
            ry * a.sin() + rz * a.cos(),
        ];
        let got = proj.project([px, py, pz]);
        for i in 0..3 {
            prop_assert!(
                (got[i] - expected[i]).abs() <= 1.0e-11 * (1.0 + expected[i].abs()),
                "alt={altitude} az={azimuth} axis={i} got={} expected={}",
                got[i],
                expected[i]
            );
        }
        let norm_in = px * px + py * py + pz * pz;
        let norm_out = got[0] * got[0] + got[1] * got[1] + got[2] * got[2];
        prop_assert!((norm_out - norm_in).abs() <= 1.0e-10 * (1.0 + norm_in));
    }

    #[test]
    fn tone_pixel_composites_gamma_opacity_coverage_background_and_saturation(
        r in 0.0_f64..=250.0_f64,
        g in 0.0_f64..=250.0_f64,
        b in 0.0_f64..=250.0_f64,
        bg_r in any::<u8>(),
        bg_g in any::<u8>(),
        bg_b in any::<u8>(),
        gamma in prop_oneof![Just(0.0_f64), 0.5_f64..=4.0_f64],
        opacity in 0.25_f64..=2.0_f64,
        coverage in -0.25_f64..=1.0_f64,
        saturation in 0.0_f64..=2.0_f64,
    ) {
        let tone = Tone {
            gamma,
            opacity,
            saturation,
            background: [bg_r, bg_g, bg_b],
        };
        let sat_adj = (saturation - 1.0).max(-1.0);
        prop_assert_eq!(tone.pixel(None), saturate([bg_r, bg_g, bg_b], sat_adj));

        let inv_gamma = if gamma == 0.0 { 0.0 } else { 1.0 / gamma };
        let alpha_scale = 1.0 - (3.0 * (opacity - 1.0)).atan() / 1.25;
        let alpha_f = coverage.max(0.0).powf(1.0 + inv_gamma) * 255.0 * alpha_scale + 0.5;
        let fg_rgb = [r, g, b];
        let bg = [bg_r, bg_g, bg_b];
        let composite_with_alpha = |alpha: u8| {
            let expected_rgb: [u8; 3] = std::array::from_fn(|i| {
                let fg = (fg_rgb[i] + 0.5) as i32;
                let blended_bg = (i32::from(255 - alpha) * i32::from(bg[i])) >> 8;
                fg.wrapping_add(blended_bg).clamp(0, 255) as u8
            });
            saturate(expected_rgb, sat_adj)
        };
        let alpha_main = alpha_f as u8;
        let got = tone.pixel(Some((fg_rgb, coverage)));
        // When `fast_pow`/`fast_atan` lands within ~1e-8 of an integer alpha rounding threshold,
        // a 1-step alpha difference can legitimately cross a saturation hue sector boundary;
        // accept either adjacent integer alpha only inside that narrow rounding band.
        let near_int = (alpha_f - alpha_f.round()).abs() < 1.0e-6;
        let candidates: Vec<[u8; 3]> = if near_int {
            let lo = (alpha_f.floor().clamp(0.0, 255.0)) as u8;
            let hi = (alpha_f.ceil().clamp(0.0, 255.0)) as u8;
            vec![composite_with_alpha(lo), composite_with_alpha(hi)]
        } else {
            vec![composite_with_alpha(alpha_main)]
        };
        let matched = candidates
            .iter()
            .any(|exp| (0..3).all(|i| got[i].abs_diff(exp[i]) <= 1));
        prop_assert!(
            matched,
            "got={got:?} candidates={candidates:?} alpha_f={alpha_f} gamma={gamma} opacity={opacity} cov={coverage}"
        );
    }

    #[test]
    fn indexed_xml_normalization_preserves_non_xform_and_enforces_fail_closed_boundaries(
        base in "[a-zA-Z][a-zA-Z0-9]{0,10}",
        idx in 0u16..=9999u16,
        idx2 in 0u16..=9999u16,
        param in prop_oneof![Just(String::new()), "[a-zA-Z][a-zA-Z0-9]{0,10}".prop_map(|s| format!("_{s}"))],
        val in -100i32..=100i32,
        tag in prop_oneof![Just("xform"), Just("finalxform")],
        safe_text in "[A-Za-z0-9 _.-]{1,16}",
        bad_digits in prop_oneof![Just(String::new()), Just("12345".to_owned()), Just("1a".to_owned()), Just("-1".to_owned())],
    ) {
        prop_assume!(idx != idx2);
        // Plain XML without `#` or reserved marker borrows input verbatim without allocating.
        let plain = format!("<flame name=\"{safe_text}\"><{tag} {base}=\"{val}\"/></flame>");
        let plain_norm = indexed_xml::normalize_indexed_attrs(&plain).unwrap();
        prop_assert!(matches!(plain_norm, std::borrow::Cow::Borrowed(_)));
        prop_assert_eq!(plain_norm.as_ref(), plain.as_str());

        // Document whose only `#` is in a comment/value (no indexed xform attr) stays Borrowed.
        let hash_outside = format!(
            "<!-- note #{idx}# --><flame name=\"{safe_text}#{idx}#\"><{tag} {base}=\"{val}\"/></flame>"
        );
        let outside_norm = indexed_xml::normalize_indexed_attrs(&hash_outside).unwrap();
        prop_assert!(matches!(outside_norm, std::borrow::Cow::Borrowed(_)));
        prop_assert_eq!(outside_norm.as_ref(), hash_outside.as_str());

        // Multiple indexed attributes rewrite bijectively to exact expected XML that parses
        // cleanly with `roxmltree`, leaving comments, CDATA, PIs, flame attribute values
        // (even containing `#` or IDX_MARKER), and `name="&amp;"` byte-for-byte untouched.
        let marker = indexed_xml::IDX_MARKER;
        let comment = format!("<!-- {base}#{idx}# {marker} -->");
        let cdata = format!("<![CDATA[{base}#{idx}# {marker}]]>");
        let pi = format!("<?jwf {base}#{idx}# {marker}?>");
        let doc = format!(
            "{pi}\n{comment}\n<flame name=\"{safe_text}#{idx}# {marker}\">\n  \
             <{tag} name=\"{safe_text}&amp;ok\" {base}#{idx}#{param}=\"{val}\" {base}#{idx2}#=\"{val}\"/>\n  \
             {cdata}\n</flame>"
        );
        let expected_doc = format!(
            "{pi}\n{comment}\n<flame name=\"{safe_text}#{idx}# {marker}\">\n  \
             <{tag} name=\"{safe_text}&amp;ok\" {base}{marker}{idx}__{param}=\"{val}\" {base}{marker}{idx2}__=\"{val}\"/>\n  \
             {cdata}\n</flame>"
        );
        let rewritten = indexed_xml::normalize_indexed_attrs(&doc).unwrap();
        prop_assert!(matches!(rewritten, std::borrow::Cow::Owned(_)));
        prop_assert_eq!(rewritten.as_ref(), expected_doc.as_str());
        prop_assert!(roxmltree::Document::parse(rewritten.as_ref()).is_ok());

        // Reserved marker in ANY tag's attribute name must be rejected.
        let reserved_attr = format!("<flame {base}{marker}1__=\"1\"><{tag} {base}=\"1\"/></flame>");
        let err = indexed_xml::normalize_indexed_attrs(&reserved_attr).unwrap_err();
        prop_assert!(err.contains("reserved attribute token"), "{err}");

        // Malformed `#` digits / missing closing `#` must fail closed.
        let bad_dig_doc = format!("<flame><{tag} {base}#{bad_digits}#=\"{val}\"/></flame>");
        let err = indexed_xml::normalize_indexed_attrs(&bad_dig_doc).unwrap_err();
        prop_assert!(err.contains("invalid indexed attribute name"), "{err}");
        let unclosed_doc = format!("<flame><{tag} {base}#{idx}=\"{val}\"/></flame>");
        let err = indexed_xml::normalize_indexed_attrs(&unclosed_doc).unwrap_err();
        prop_assert!(err.contains("invalid indexed attribute name"), "{err}");

        // Non-canonical syntax on indexed tag (single quotes, spaces around `=`, entity in
        // non-name attribute, non-space tag delimiter) must fail closed.
        for bad in [
            format!("<flame><{tag} {base}#{idx}#='{val}'/></flame>"),
            format!("<flame><{tag} {base}#{idx}# = \"{val}\"/></flame>"),
            format!("<flame><{tag} {base}#{idx}#=\"&#49;\"/></flame>"),
            format!("<flame><{tag} other='1' {base}#{idx}#=\"{val}\"/></flame>"),
            format!("<flame><{tag}\n{base}#{idx}#=\"{val}\"/></flame>"),
        ] {
            let err = indexed_xml::normalize_indexed_attrs(&bad).unwrap_err();
            prop_assert!(err.contains("canonical double-quoted syntax"), "{bad} -> {err}");
        }
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(config())]

    #[test]
    fn nblur_bounds_alias_precedence_and_sampling_invariants(
        edges in prop_oneof![Just(1i32), Just(3i32), Just(5i32), Just(16384i32), 3i32..=64i32],
        over_edges in prop_oneof![Just(16385i32), 16385i32..=50_000i32],
        stripes in prop_oneof![Just(-1024i32), Just(-3i32), Just(0i32), Just(4i32), Just(1024i32), -16i32..=16i32],
        over_stripes in prop_oneof![Just(1025i32), Just(-1025i32), 1025i32..=5000i32],
        ratio_stripes in 0.1_f64..=1.9_f64,
        ratio_hole in 0.0_f64..=0.85_f64,
        circum_circle in 0i32..=1i32,
        equal_blur in 0i32..=1i32,
        exact_calc in 0i32..=1i32,
        seed in any::<i64>(),
    ) {
        // Bounds enforcement: edges <= 16384 and |stripes| <= 1024 admitted; above caps fail closed.
        let make = |e: &str, s: &str| {
            ORDINARY_BASE.replacen(
                "linear3D=\"0.75\"",
                &format!(
                    "nBlur=\"0.8\" nBlur_numEdges=\"{e}\" nBlur_numStripes=\"{s}\" \
                     nBlur_ratioStripes=\"{ratio_stripes}\" nBlur_ratioHole=\"{ratio_hole}\" \
                     nBlur_circumCircle=\"{circum_circle}\" nBlur_equalBlur=\"{equal_blur}\" \
                     nBlur_exactCalc=\"{exact_calc}\""
                ),
                1,
            )
        };
        let valid_xml = make(&edges.to_string(), &stripes.to_string());
        let parsed = scene::parse(&valid_xml);
        prop_assert!(parsed.is_ok(), "valid nBlur rejected: {:?}", parsed.err());

        // Exact half-integer FTOI boundary caps: 16384.4 admitted vs 16384.5 rejected;
        // ±1024.4 admitted vs ±1024.5 rejected.
        prop_assert!(scene::parse(&make("16384.4", "1024.4")).is_ok());
        prop_assert!(scene::parse(&make("16384.4", "-1024.4")).is_ok());
        for bad_e in [over_edges.to_string(), "16384.5".to_owned()] {
            let over_e_err = scene::parse(&make(&bad_e, "0")).err().unwrap();
            prop_assert!(over_e_err.contains("16384 edges"), "{bad_e} -> {over_e_err}");
        }
        for bad_s in [over_stripes.to_string(), "1024.5".to_owned(), "-1024.5".to_owned()] {
            let over_s_err = scene::parse(&make("5", &bad_s)).err().unwrap();
            prop_assert!(over_s_err.contains("1024 stripes"), "{bad_s} -> {over_s_err}");
        }

        // Orphan nb_* alias without nBlur fails closed.
        let orphan_xml = ORDINARY_BASE.replacen(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" nb_numEdges=\"5\"",
            1,
        );
        let orphan_err = scene::parse(&orphan_xml).err().unwrap();
        prop_assert!(orphan_err.contains("nBlur"), "{orphan_err}");

        // Primary nBlur_* overrides nb_* alias in BOTH attribute orders, and alias-only works.
        let single_nblur = |attrs: &str| {
            format!(
                "<flame name=\"nb\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" \
                 preserve_z=\"0\" oversample=\"1\" filter=\"0\" quality=\"1\" background=\"0 0 0\" \
                 brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  \
                 <xform weight=\"1.0\" color=\"0.5\" symmetry=\"0.0\" {attrs} coefs=\"1 0 0 1 0 0\" />\n  \
                 <palette count=\"256\" format=\"RGB\">{}</palette>\n</flame>",
                "808080".repeat(256),
            )
        };
        let s_primary = scene::parse(&single_nblur(&format!("nBlur=\"0.8\" nBlur_numEdges=\"{edges}\""))).unwrap();
        let s_alias_before = scene::parse(&single_nblur(&format!("nBlur=\"0.8\" nb_numEdges=\"17\" nBlur_numEdges=\"{edges}\""))).unwrap();
        let s_alias_after = scene::parse(&single_nblur(&format!("nBlur=\"0.8\" nBlur_numEdges=\"{edges}\" nb_numEdges=\"17\""))).unwrap();
        let r_primary = RenderRequest::new(16, 16, 1, seed).resolve(&s_primary).unwrap().render().unwrap();
        let r_before = RenderRequest::new(16, 16, 1, seed).resolve(&s_alias_before).unwrap().render().unwrap();
        let r_after = RenderRequest::new(16, 16, 1, seed).resolve(&s_alias_after).unwrap().render().unwrap();
        prop_assert_eq!(&r_primary, &r_before);
        prop_assert_eq!(&r_primary, &r_after);

        // Alias-only nb_numEdges="7" matches primary nBlur_numEdges="7" and differs from default (3).
        let s_alias_only = scene::parse(&single_nblur("nBlur=\"0.8\" nb_numEdges=\"7\"")).unwrap();
        let s_seven = scene::parse(&single_nblur("nBlur=\"0.8\" nBlur_numEdges=\"7\"")).unwrap();
        let s_default = scene::parse(&single_nblur("nBlur=\"0.8\"")).unwrap();
        let p_alias = Sampler::new(&s_alias_only, 32, 32).step().point;
        let p_seven = Sampler::new(&s_seven, 32, 32).step().point;
        let p_def = Sampler::new(&s_default, 32, 32).step().point;
        prop_assert_eq!(p_alias[0].to_bits(), p_seven[0].to_bits());
        prop_assert_eq!(p_alias[1].to_bits(), p_seven[1].to_bits());
        prop_assert_ne!(p_alias, p_def);

        // Stripes (0 vs +4 vs -4), exactCalc (0 vs 1), and circumCircle (0 vs 1) all produce
        // distinct, finite sample traces on a single-xform nBlur scene.
        let sample4 = |attrs: &str| {
            let sc = scene::parse(&single_nblur(attrs)).unwrap();
            let mut s = Sampler::new(&sc, 32, 32);
            std::array::from_fn::<_, 4, _>(|_| s.step().point)
        };
        let trace_zero = sample4("nBlur=\"0.8\" nBlur_numEdges=\"5\" nBlur_numStripes=\"0\"");
        let trace_pos = sample4("nBlur=\"0.8\" nBlur_numEdges=\"5\" nBlur_numStripes=\"4\" nBlur_ratioStripes=\"1.4\"");
        let trace_neg = sample4("nBlur=\"0.8\" nBlur_numEdges=\"5\" nBlur_numStripes=\"-4\" nBlur_ratioStripes=\"1.4\"");
        prop_assert_ne!(trace_zero, trace_pos);
        prop_assert_ne!(trace_zero, trace_neg);
        prop_assert_ne!(trace_pos, trace_neg);

        let trace_inexact = sample4("nBlur=\"0.8\" nBlur_numEdges=\"3\" nBlur_ratioHole=\"0.6\" nBlur_exactCalc=\"0\" nBlur_circumCircle=\"0\"");
        let trace_exact = sample4("nBlur=\"0.8\" nBlur_numEdges=\"3\" nBlur_ratioHole=\"0.6\" nBlur_exactCalc=\"1\" nBlur_circumCircle=\"0\"");
        let trace_circle = sample4("nBlur=\"0.8\" nBlur_numEdges=\"3\" nBlur_ratioHole=\"0.6\" nBlur_exactCalc=\"1\" nBlur_circumCircle=\"1\"");
        prop_assert_ne!(trace_inexact, trace_exact);
        prop_assert_ne!(trace_exact, trace_circle);

        // Random moderate-edge single-xform sampling stays finite and deterministic.
        if edges <= 64 && stripes.abs() <= 16 {
            let sc = scene::parse(&single_nblur(&format!(
                "nBlur=\"0.8\" nBlur_numEdges=\"{edges}\" nBlur_numStripes=\"{stripes}\" \
                 nBlur_ratioStripes=\"{ratio_stripes}\" nBlur_ratioHole=\"{ratio_hole}\" \
                 nBlur_circumCircle=\"{circum_circle}\" nBlur_equalBlur=\"{equal_blur}\" \
                 nBlur_exactCalc=\"{exact_calc}\""
            ))).unwrap();
            let mut sa = Sampler::new(&sc, 32, 32);
            let mut sb = Sampler::new(&sc, 32, 32);
            for _ in 0..8 {
                let pa = sa.step().point;
                let pb = sb.step().point;
                for i in 0..2 {
                    prop_assert!(pa[i].is_finite(), "non-finite nBlur point: {pa:?}");
                    prop_assert_eq!(pa[i].to_bits(), pb[i].to_bits());
                }
            }
        }
    }

    #[test]
    fn ordinary_active_dof_focus_bounds_and_fade_contracts(
        area in 0.05_f64..=2.0_f64,
        cam_z in -2.0_f64..=2.0_f64,
        cz_offset in -1.5_f64..=1.5_f64,
        mid_fade in 0.01_f64..=0.99_f64,
        exponent in 0.5_f64..=4.0_f64,
        shape_idx in 0usize..5usize,
        fade_endpoint in prop_oneof![Just(0.0_f64), Just(1.0_f64)],
        seed in prop_oneof![1i64..=65535i64],
    ) {
        // Focus::New smoothstep contract: 0 inside near-focus, monotonic in transition band, exact dist outside area.
        let view_new = View::new(
            Camera {
                orientation: [0.0; 4],
                perspective: 0.0,
                position: [0.0; 3],
                focus: Some(Focus::New {
                    center: [0.0, 0.0, 0.0],
                    area,
                }),
            },
            [100, 100],
            [100, 100],
            0,
            10.0,
            [0.0, 0.0],
        );
        let fade = area / 2.25;
        let near = area - fade;
        let p_in = view_new.project([0.0, 0.0, near * 0.5]).unwrap();
        prop_assert_eq!(p_in[3], 0.0);
        let p_mid1 = view_new.project([0.0, 0.0, near + fade * 0.25]).unwrap();
        let p_mid2 = view_new.project([0.0, 0.0, near + fade * 0.75]).unwrap();
        prop_assert!(p_mid1[3] > 0.0 && p_mid1[3] < p_mid2[3] && p_mid2[3] < area);
        let outside_z = area + 0.5;
        let p_out = view_new.project([0.0, 0.0, outside_z]).unwrap();
        prop_assert!((p_out[3] - outside_z).abs() <= 1.0e-12);

        // Focus::Legacy contract: max(cam_z - cz, 0.0).
        let view_legacy = View::new(
            Camera {
                orientation: [0.0; 4],
                perspective: 0.0,
                position: [0.0; 3],
                focus: Some(Focus::Legacy { cam_z }),
            },
            [100, 100],
            [100, 100],
            0,
            10.0,
            [0.0, 0.0],
        );
        let z = cam_z + cz_offset;
        let pl = view_legacy.project([0.0, 0.0, z]).unwrap();
        let expected_legacy = (cam_z - z).max(0.0);
        prop_assert!((pl[3] - expected_legacy).abs() <= 1.0e-12);

        // Ordinary rendering contract: active DOF across all 5 shapes and both fade endpoints
        // (0.0 and 1.0) actually alters the ordinary render vs cam_dof=0, and fade=0 differs from fade=1.
        let shapes = [
            ("BUBBLE", ""),
            ("RECT", " cam_dof_param1=\"0.6\""),
            ("CLOVERLEAF", ""),
            ("SINEBLUR", " cam_dof_param1=\"1.3\""),
            ("NBLUR", " cam_dof_param1=\"5\" cam_dof_param2=\"-2\" cam_dof_param3=\"1.2\" cam_dof_param4=\"0.1\" cam_dof_param5=\"0\""),
        ];
        let (shape_name, extra) = shapes[shape_idx];
        let no_dof_xml = ORDINARY_BASE.replacen(
            "center=\"0 0\"",
            "center=\"0 0\" cam_pitch=\"0.35\" cam_persp=\"0.25\"",
            1,
        );
        let no_dof_sc = scene::parse(&no_dof_xml).unwrap();
        let no_dof_img = RenderRequest::new(24, 24, 2, seed).resolve(&no_dof_sc).unwrap().render().unwrap();

        let make_dof_xml = |shape: &str, ex: &str, fade_v: f64, a: f64, exp: f64| {
            ORDINARY_BASE.replacen(
                "center=\"0 0\"",
                &format!(
                    "center=\"0 0\" cam_pitch=\"0.35\" cam_persp=\"0.25\" cam_dof=\"0.45\" new_dof=\"1\" \
                     cam_dof_shape=\"{shape}\" cam_dof_area=\"{a}\" cam_dof_exponent=\"{exp}\" \
                     cam_dof_fade=\"{fade_v}\"{ex}"
                ),
                1,
            )
        };
        let sc = scene::parse(&make_dof_xml(shape_name, extra, fade_endpoint, area, exponent)).unwrap();
        let img_a = RenderRequest::new(24, 24, 2, seed).resolve(&sc).unwrap().render().unwrap();
        let img_b = RenderRequest::new(24, 24, 2, seed).resolve(&sc).unwrap().render().unwrap();
        prop_assert_eq!(&img_a, &img_b);

        // With tight area (0.05) every shape must visibly blur vs cam_dof=0, and fade=0 != fade=1.
        let tight_sc = scene::parse(&make_dof_xml(shape_name, extra, fade_endpoint, 0.05, 2.0)).unwrap();
        let tight_img = RenderRequest::new(24, 24, 2, seed).resolve(&tight_sc).unwrap().render().unwrap();
        prop_assert_ne!(
            &tight_img,
            &no_dof_img,
            "active DOF shape {} did not alter ordinary render",
            shape_name
        );
        let other_fade = if fade_endpoint == 0.0 { 1.0 } else { 0.0 };
        let other_fade_sc = scene::parse(&make_dof_xml(shape_name, extra, other_fade, 0.05, 2.0)).unwrap();
        let other_fade_img = RenderRequest::new(24, 24, 2, seed).resolve(&other_fade_sc).unwrap().render().unwrap();
        prop_assert_ne!(
            &tight_img,
            &other_fade_img,
            "cam_dof_fade 0 vs 1 must differ for {}",
            shape_name
        );

        let nondet_dof = ORDINARY_BASE.replacen(
            "center=\"0 0\"",
            &format!("center=\"0 0\" cam_dof=\"0.3\" cam_dof_fade=\"{mid_fade}\""),
            1,
        );
        let err = scene::parse(&nondet_dof).err().unwrap();
        prop_assert!(err.contains("non-deterministic cam_dof_fade"), "{err}");

        // Extra param beyond shape arity fails closed for BUBBLE/CLOVERLEAF/RECT/SINEBLUR.
        if shape_idx < 4 {
            let extra_param = if shape_idx == 0 || shape_idx == 2 {
                "cam_dof_param1=\"0.5\""
            } else {
                "cam_dof_param2=\"0.5\""
            };
            let bad_param_xml = ORDINARY_BASE.replacen(
                "center=\"0 0\"",
                &format!("center=\"0 0\" cam_dof=\"0.3\" cam_dof_shape=\"{shape_name}\" {extra_param}"),
                1,
            );
            let err = scene::parse(&bad_param_xml).err().unwrap();
            prop_assert!(err.contains("unsupported flame attribute: cam_dof_param"), "{err}");
        }
    }

    #[test]
    fn ecollide_wedge_and_epispiral_preserve_analytical_invariants_and_guards(
        ax in -4.0_f64..=4.0_f64,
        ay in -4.0_f64..=4.0_f64,
        amount in prop_oneof![-2.0_f64..-0.05_f64, 0.05_f64..=2.0_f64],
        wedge_angle in -2.5_f64..=2.5_f64,
        wedge_hole in -1.0_f64..=1.0_f64,
        wedge_count in 1i32..=8i32,
        wedge_swirl in -2.0_f64..=2.0_f64,
        epi_n in 1.0_f64..=12.0_f64,
        epi_holes in -1.5_f64..=1.5_f64,
        epi_thickness in 0.05_f64..=1.5_f64,
        ec_num in 1i32..=8i32,
        ec_a in -1.0_f64..=1.0_f64,
    ) {
        // Use exact round-trip f64 formatting (`{val}`) so XML parsing yields the exact same
        // f64 inputs fed to the analytical oracles.
        let make_single = |var_attrs: &str, px: f64, py: f64| {
            format!(
                "<flame name=\"prop\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" \
                 preserve_z=\"0\" oversample=\"1\" filter=\"0\" quality=\"1\" background=\"0 0 0\" \
                 brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  \
                 <xform weight=\"1.0\" color=\"0.5\" symmetry=\"0.0\" {var_attrs} coefs=\"0 0 0 0 {px} {py}\" />\n  \
                 <palette count=\"256\" format=\"RGB\">{}</palette>\n</flame>",
                "808080".repeat(256),
            )
        };

        // 1. Wedge full directional & radial check against independent std::f64 formula.
        let wedge_xml = make_single(
            &format!(
                "wedge=\"{amount}\" wedge_angle=\"{wedge_angle}\" wedge_hole=\"{wedge_hole}\" \
                 wedge_count=\"{wedge_count}\" wedge_swirl=\"{wedge_swirl}\""
            ),
            ax,
            ay,
        );
        let wedge_sc = scene::parse(&wedge_xml).unwrap();
        let wpt = Sampler::new(&wedge_sc, 64, 64).step().point;
        let r_in = ax.hypot(ay) + 1.0e-300;
        let expected_r = (amount * (r_in + wedge_hole)).abs();
        let got_r = wpt[0].hypot(wpt[1]);
        prop_assert!(
            (got_r - expected_r).abs() <= 1.0e-10 * (1.0 + expected_r),
            "wedge radius mismatch: got={got_r} expected={expected_r} ax={ax} ay={ay}"
        );
        let raw_a = ay.atan2(ax) + wedge_swirl * r_in;
        let sector_arg = (f64::from(wedge_count) * raw_a + std::f64::consts::PI) / std::f64::consts::TAU;
        if (sector_arg - sector_arg.round()).abs() > 1.0e-6 {
            let c = sector_arg.floor();
            let comp = 1.0 - wedge_angle * f64::from(wedge_count) / std::f64::consts::TAU;
            let out_a = raw_a * comp + c * wedge_angle;
            let exp_wx = amount * (r_in + wedge_hole) * out_a.cos();
            let exp_wy = amount * (r_in + wedge_hole) * out_a.sin();
            prop_assert!(
                (wpt[0] - exp_wx).abs() <= 1.0e-9 * (1.0 + exp_wx.abs())
                    && (wpt[1] - exp_wy).abs() <= 1.0e-9 * (1.0 + exp_wy.abs()),
                "wedge directional mismatch: got={wpt:?} exp=({exp_wx},{exp_wy})"
            );
        }

        // 2. Epispiral zero-thickness exact formula, origin check, and nonzero-thickness radial bounds.
        let theta = ay.atan2(ax);
        let cos_nt = (epi_n * theta).cos();
        if cos_nt.abs() > 0.05 {
            let epi_xml = make_single(
                &format!(
                    "epispiral=\"{amount}\" epispiral_n=\"{epi_n}\" epispiral_thickness=\"0.0\" epispiral_holes=\"{epi_holes}\""
                ),
                ax,
                ay,
            );
            let epi_sc = scene::parse(&epi_xml).unwrap();
            let ept = Sampler::new(&epi_sc, 64, 64).step().point;
            let expected_t = amount * (1.0 / cos_nt - epi_holes);
            let exp_x = expected_t * theta.cos();
            let exp_y = expected_t * theta.sin();
            prop_assert!(
                (ept[0] - exp_x).abs() <= 1.0e-9 * (1.0 + exp_x.abs())
                    && (ept[1] - exp_y).abs() <= 1.0e-9 * (1.0 + exp_y.abs()),
                "epispiral mismatch: got={ept:?} exp=({exp_x},{exp_y})"
            );

            // Nonzero thickness: signed radial projection along (cos theta, sin theta) must fall
            // within the interval between -amount*holes and amount*(thickness/cos(n*theta) - holes).
            let epi_thick_xml = make_single(
                &format!(
                    "epispiral=\"{amount}\" epispiral_n=\"{epi_n}\" epispiral_thickness=\"{epi_thickness}\" epispiral_holes=\"{epi_holes}\""
                ),
                ax,
                ay,
            );
            let epi_thick_sc = scene::parse(&epi_thick_xml).unwrap();
            let etpt = Sampler::new(&epi_thick_sc, 64, 64).step().point;
            let proj_r = etpt[0] * theta.cos() + etpt[1] * theta.sin();
            let perp = -etpt[0] * theta.sin() + etpt[1] * theta.cos();
            let end0 = amount * (-epi_holes);
            let end1 = amount * (epi_thickness / cos_nt - epi_holes);
            let (lo, hi) = if end0 <= end1 { (end0, end1) } else { (end1, end0) };
            let tol = 1.0e-8 * (1.0 + hi.abs() + lo.abs());
            prop_assert!(
                perp.abs() <= tol && proj_r >= lo - tol && proj_r <= hi + tol,
                "epispiral thickness out of radial band: proj={proj_r} perp={perp} band=[{lo},{hi}]"
            );
        }
        // Origin pin: atan2(0, 0) = 0 -> cos(0) = 1 -> (amount * (1 - holes), 0).
        let epi_origin = scene::parse(&make_single(
            &format!("epispiral=\"{amount}\" epispiral_n=\"{epi_n}\" epispiral_thickness=\"0.0\" epispiral_holes=\"{epi_holes}\""),
            0.0,
            0.0,
        ))
        .unwrap();
        let eopt = Sampler::new(&epi_origin, 64, 64).step().point;
        let exp_ox = amount * (1.0 - epi_holes);
        prop_assert!((eopt[0] - exp_ox).abs() <= 1.0e-12 * (1.0 + exp_ox.abs()));
        prop_assert!(eopt[1].abs() <= 1.0e-12);

        // 3. eCollide confocal-ellipse invariant via independent focal distances hypot(ax±1, ay)
        //    plus y-sign symmetry under ay -> -ay and sensitivity to (num, a).
        let ec_xml = make_single(
            &format!("eCollide=\"{amount}\" eCollide_num=\"{ec_num}\" eCollide_a=\"{ec_a}\""),
            ax,
            ay,
        );
        let ec_sc = scene::parse(&ec_xml).unwrap();
        let ecpt = Sampler::new(&ec_sc, 64, 64).step().point;
        prop_assert!(ecpt[0].is_finite() && ecpt[1].is_finite());
        let xmax = 0.5 * ((ax + 1.0).hypot(ay) + (ax - 1.0).hypot(ay));
        if xmax > 1.05 {
            let a_axis = amount * xmax;
            let b_axis = amount * (xmax * xmax - 1.0).sqrt();
            let ellipse = (ecpt[0] / a_axis).powi(2) + (ecpt[1] / b_axis).powi(2);
            prop_assert!(
                (ellipse - 1.0).abs() <= 1.0e-9,
                "eCollide left confocal ellipse: ellipse={ellipse} xmax={xmax} pt={ecpt:?}"
            );
            if ay.abs() > 1.0e-3 {
                let ec_neg_xml = make_single(
                    &format!("eCollide=\"{amount}\" eCollide_num=\"{ec_num}\" eCollide_a=\"{ec_a}\""),
                    ax,
                    -ay,
                );
                let ec_neg_sc = scene::parse(&ec_neg_xml).unwrap();
                let ecpt_neg = Sampler::new(&ec_neg_sc, 64, 64).step().point;
                prop_assert!((ecpt[0] - ecpt_neg[0]).abs() <= 1.0e-10 * (1.0 + ecpt[0].abs()));
                prop_assert!((ecpt[1] + ecpt_neg[1]).abs() <= 1.0e-10 * (1.0 + ecpt[1].abs()));
            }
        }
        // Directional check: changing eCollide_a (with ay > 0, off-axis) changes output point.
        let ec_a0 = scene::parse(&make_single("eCollide=\"1.0\" eCollide_num=\"3\" eCollide_a=\"0.0\"", 0.7, 0.9)).unwrap();
        let ec_a1 = scene::parse(&make_single("eCollide=\"1.0\" eCollide_num=\"3\" eCollide_a=\"0.4\"", 0.7, 0.9)).unwrap();
        let ec_n5 = scene::parse(&make_single("eCollide=\"1.0\" eCollide_num=\"5\" eCollide_a=\"0.4\"", 0.7, 0.9)).unwrap();
        let p_a0 = Sampler::new(&ec_a0, 64, 64).step().point;
        let p_a1 = Sampler::new(&ec_a1, 64, 64).step().point;
        let p_n5 = Sampler::new(&ec_n5, 64, 64).step().point;
        prop_assert_ne!(p_a0, p_a1);
        prop_assert_ne!(p_a1, p_n5);

        // Paired orphan parameter guards: identical base fixture is admitted; adding orphan fails
        // with the parameter-specific diagnostic.
        let base_ok = make_single("linear3D=\"1.0\"", 0.5, 0.5);
        prop_assert!(scene::parse(&base_ok).is_ok());
        for (orphan_attr, diag) in [
            ("eCollide_num=\"3\"", "eCollide parameters require"),
            ("wedge_angle=\"0.5\"", "wedge parameters require"),
            ("epispiral_n=\"4.0\"", "epispiral parameters require"),
        ] {
            let err = scene::parse(&make_single(&format!("linear3D=\"1.0\" {orphan_attr}"), 0.5, 0.5))
                .err()
                .unwrap();
            prop_assert!(err.contains(diag), "{orphan_attr} -> {err}");
        }
    }
}

#[test]
fn fast_shadow_map_enforces_warmup_margin_rounding_stride_bias_and_clamping() {
    let identity = LightProjection::new(0.0, 0.0);

    // Negative map_size falls back to 64 bins; shadow_intensity clamps to [0, 1].
    // Use an exact binary bias (0.25) so the equality boundary is representable in f32.
    let mut map = FastShadowMap::new(-10, 1.0, 0.25, 0.6);
    let corners = [
        [0.0, 0.0, 1.0],
        [100.0, 0.0, 1.0],
        [0.0, 100.0, 1.0],
        [100.0, 100.0, 1.0],
    ];
    for i in 0..40_960 {
        map.plot(corners[i % corners.len()]);
        if i == 0 || i == 40_959 {
            // Warming shadow map must stay unshadowed.
            assert_eq!(map.visibility(&identity, [0.0, 0.0, -50.0]), 1.0);
        }
    }
    // The 40,961st plot triggers initialization without inserting itself.
    map.plot([20.0, 60.0, 500.0]);
    assert_eq!(map.visibility(&identity, [20.0, 60.0, 100.0]), 1.0);

    // After initialization, plot an asymmetric occluder (x != y) to pin row stride y * size + x.
    map.plot([20.0, 60.0, 50.0]);
    assert!((map.visibility(&identity, [20.0, 60.0, 49.0]) - 0.4).abs() < 1e-12);
    // Swapped coordinates must remain unshadowed.
    assert_eq!(map.visibility(&identity, [60.0, 20.0, 49.0]), 1.0);
    // Exact bias boundary (z - bias = 49.75) is lit; strictly behind it is shadowed.
    assert_eq!(map.visibility(&identity, [20.0, 60.0, 49.75]), 1.0);
    assert!((map.visibility(&identity, [20.0, 60.0, 49.5]) - 0.4).abs() < 1e-12);
    // A smaller depth does not overwrite the maximum depth stored in the bin.
    map.plot([20.0, 60.0, 10.0]);
    assert!((map.visibility(&identity, [20.0, 60.0, 40.0]) - 0.4).abs() < 1e-12);
    // EMPTY sentinel (including on an occupied (x, y) bin in Z) and out-of-bounds queries never shadow.
    assert_eq!(map.visibility(&identity, [20.0, 60.0, -f32::MAX]), 1.0);
    assert_eq!(map.visibility(&identity, [-f32::MAX, 60.0, -50.0]), 1.0);
    assert_eq!(map.visibility(&identity, [20.0, -f32::MAX, -50.0]), 1.0);
    assert_eq!(map.visibility(&identity, [-100.0, 60.0, -50.0]), 1.0);
    assert_eq!(map.visibility(&identity, [200.0, 60.0, -50.0]), 1.0);

    // Half-bin +0.5 rounding, row-0 indexing (y * size + x vs - x), and x == size upper bound
    // with exact 3% margin on [0, 100] -> lo = -3, hi = 103, span = 106, size = 64.
    let scale = 64.0 / 106.0;
    let offset = 3.0 * scale;
    let lo_x = -3.0;
    let lo_y = -3.0;
    let hi_x = 103.0;
    // Bin 0 separation: 0.6/scale rounds to bin 1 with +0.5, while 0.4/scale rounds to bin 0.
    // With -0.5, both truncate toward zero into bin 0 and falsely collide.
    map.plot([lo_x + 0.6 / scale, lo_y, 80.0]);
    assert_eq!(
        map.visibility(&identity, [(lo_x + 0.4 / scale) as f32, lo_y as f32, 0.0]),
        1.0
    );
    // Row 0 with positive x pins y * size + x (subtraction underflows usize on iy == 0, ix > 0).
    let bin_center_x = (20.0 - offset) / scale;
    let bin_center_y = (40.0 - offset) / scale;
    map.plot([bin_center_x, lo_y, 90.0]);
    assert!(
        (map.visibility(&identity, [bin_center_x as f32, lo_y as f32, 0.0]) - 0.4).abs() < 1e-12
    );
    // Upper bound x == size (hi_x) must be rejected instead of wrapping onto (0, iy + 1).
    let next_row_y = (1.0 - offset) / scale;
    map.plot([hi_x, lo_y, 120.0]);
    assert_eq!(
        map.visibility(&identity, [lo_x as f32, next_row_y as f32, 0.0]),
        1.0
    );
    // Standard interior rounding check at (20, 40).
    map.plot([bin_center_x, bin_center_y, 80.0]);
    assert!(
        (map.visibility(
            &identity,
            [
                (bin_center_x - 0.4 / scale) as f32,
                bin_center_y as f32,
                0.0
            ]
        ) - 0.4)
            .abs()
            < 1e-12
    );
    assert_eq!(
        map.visibility(
            &identity,
            [
                (bin_center_x + 0.6 / scale) as f32,
                bin_center_y as f32,
                0.0
            ]
        ),
        1.0
    );
    assert_eq!(
        map.visibility(
            &identity,
            [
                bin_center_x as f32,
                (bin_center_y + 0.6 / scale) as f32,
                0.0
            ]
        ),
        1.0
    );

    // Degenerate zero-span input falls back to the 0.001 span floor.
    let mut flat = FastShadowMap::new(100, 1.0, 0.0, 2.0);
    for _ in 0..40_961 {
        flat.plot([5.0, 5.0, 1.0]);
    }
    // Shadow intensity > 1.0 clamps residual light to 0.0.
    assert_eq!(flat.visibility(&identity, [5.0, 5.0, 0.0]), 0.0);
    // Just outside the 0.001 span floor must miss the map and stay lit.
    assert_eq!(flat.visibility(&identity, [5.002, 5.0, 0.0]), 1.0);
    // Non-identity projection rotates the queried origin before lookup.
    let rotated = LightProjection::new(90.0, 0.0);
    assert_eq!(flat.visibility(&rotated, [5.0, 5.0, 0.0]), 1.0);
    // Negative shadow_intensity clamps residual light to 1.0.
    let mut bright = FastShadowMap::new(64, 1.0, 0.0, -0.5);
    for _ in 0..40_961 {
        bright.plot([0.0, 0.0, 10.0]);
    }
    assert_eq!(bright.visibility(&identity, [0.0, 0.0, 0.0]), 1.0);
}

#[test]
fn solid_pixels_shade_and_render_apply_oversampling_weights_distances_and_bokeh() {
    // Use oversample = 3 so os * os (9) != os + os (6).
    let os = 3;
    let kernel = PrimaryKernel::Gaussian.build(1.0, os);
    assert!(kernel.size > 1);
    let border = kernel.border(os);
    assert!(border > 0);

    let lighting = Lighting {
        balance: [1.0; 3],
        ao: None,
        lights: vec![Light {
            direction: [0.0, 0.0, 1.0],
            cast: false,
            intensity: 1.0,
            rgb: [0.5, 0.25, 0.75],
        }],
        materials: vec![Material {
            ambient: 0.4,
            diffuse: 0.6,
            phong: 0.0,
            exponent: 1.0,
            phong_rgb: [0.0; 3],
            reflection_intensity: 0.0,
            light_diff_func: LightDiffFuncPreset::Cosa,
        }],
    };
    let stride = 8;
    let height = 8;
    let mut raster: Vec<Option<Surface<'_>>> = Vec::with_capacity(stride * height);
    let mut distances = Vec::with_capacity(stride * height);
    for y in 0..height {
        for x in 0..stride {
            let idx = y * stride + x;
            distances.push(1.0 + idx as f64 * 0.25);
            if x == 3 && y == 3 {
                // Present bin without a normal must be skipped.
                raster.push(Some(Surface {
                    normal: None,
                    rgb: [255.0; 3],
                    background: [0.0; 3],
                    material: 0.0,
                    occlusion: 0.0,
                    visibility: None,
                }));
            } else if (2..=5).contains(&x) && (2..=5).contains(&y) {
                raster.push(Some(Surface {
                    normal: Some([0.0, 0.0, 1.0]),
                    rgb: [20.0 * x as f64, 30.0 * y as f64, 100.0],
                    background: [0.0; 3],
                    material: 0.0,
                    occlusion: 0.0,
                    visibility: None,
                }));
            } else {
                raster.push(None);
            }
        }
    }
    let pixels = SolidPixels {
        raster: &raster,
        distances: &distances,
        stride,
        lighting: &lighting,
        filter: &kernel,
        oversample: os,
    };

    // Query (1, 1) covers populated bins including (3, 3) with None normal.
    // Compute expected RGB/coverage/distance independently from surface ambient+diffuse terms
    // (ambient=0.4, diffuse=0.6, light=(0,0,1), normal=(0,0,1) => cosa=1, light_rgb=[0.5, 0.25, 0.75]).
    let (solid, dist) = pixels.shade(1, 1);
    let (got_rgb, got_cov) = solid.expect("expected lit solid pixel");
    let mut exp_rgb = [0.0; 3];
    let mut exp_cov = 0.0;
    let mut exp_dist = 0.0;
    let light_rgb = [0.5, 0.25, 0.75];
    for (sx, sy, weight) in kernel.taps(os, os, border) {
        if sx >= stride {
            continue;
        }
        if let Some(Some(bin)) = raster.get(sy * stride + sx) {
            if bin.normal.is_none() {
                continue;
            }
            let w = weight / (os * os) as f64;
            for i in 0..3 {
                // JWildfire solid shading: obj * ambient + (light_rgb + obj * ambient / 3) * diffuse, scaled by w * 255.
                let obj = bin.rgb[i] / 255.0;
                let raw = obj * 0.4 + (light_rgb[i] + obj * 0.4 / 3.0) * 0.6;
                exp_rgb[i] += raw * w * 255.0;
            }
            exp_cov += w;
            exp_dist += w * distances[sy * stride + sx];
        }
    }
    for i in 0..3 {
        assert!(
            (got_rgb[i] - exp_rgb[i]).abs() <= 1.0e-11 * (1.0 + exp_rgb[i].abs()),
            "channel {i}: got={} exp={}",
            got_rgb[i],
            exp_rgb[i]
        );
    }
    assert!((got_cov - exp_cov).abs() <= 1.0e-12);
    assert!((dist - exp_dist).abs() <= 1.0e-11 * (1.0 + exp_dist.abs()));

    // Missing-normal-only control: a raster populated solely with normal=None must return None.
    let mut no_normal_raster: Vec<Option<Surface<'_>>> =
        (0..stride * height).map(|_| None).collect();
    no_normal_raster[3 * stride + 3] = Some(Surface {
        normal: None,
        rgb: [255.0; 3],
        background: [0.0; 3],
        material: 0.0,
        occlusion: 0.0,
        visibility: None,
    });
    let no_normal_pixels = SolidPixels {
        raster: &no_normal_raster,
        distances: &distances,
        stride,
        lighting: &lighting,
        filter: &kernel,
        oversample: os,
    };
    assert!(no_normal_pixels.shade(1, 1).0.is_none());

    // Empty out-of-range pixel returns (None, 0.0).
    let (empty_solid, empty_dist) = pixels.shade(20, 20);
    assert!(empty_solid.is_none());
    assert_eq!(empty_dist, 0.0);

    // Right-edge query exercises the x >= stride guard and never wraps onto the next row.
    // On a 6x4 raster with only (0, 1) (index 6) populated, shade(2, 0) with os = 3 visits
    // sx in 6..=16 at sy = 0, so index 0 * 6 + 6 == 6 would falsely hit (0, 1) without the guard.
    let mut wrap_raster: Vec<Option<Surface<'_>>> = (0..24).map(|_| None).collect();
    wrap_raster[6] = Some(Surface {
        normal: Some([0.0, 0.0, 1.0]),
        rgb: [255.0; 3],
        background: [0.0; 3],
        material: 0.0,
        occlusion: 0.0,
        visibility: None,
    });
    let wrap_distances = vec![2.0; 24];
    let wrap_pixels = SolidPixels {
        raster: &wrap_raster,
        distances: &wrap_distances,
        stride: 6,
        lighting: &lighting,
        filter: &kernel,
        oversample: os,
    };
    let (edge_solid, edge_dist) = wrap_pixels.shade(2, 0);
    assert!(edge_solid.is_none());
    assert_eq!(edge_dist, 0.0);

    // Tone clipping + gamma == 0.0 + saturation + render with and without bokeh.
    let tone = Tone {
        gamma: 0.0,
        opacity: 1.5,
        saturation: 1.0,
        background: [20, 40, 60],
    };
    assert_eq!(tone.pixel(Some(([-50.0, 300.0, 128.0], 1.0)))[0], 0);
    assert_eq!(tone.pixel(Some(([-50.0, 300.0, 128.0], 1.0)))[1], 255);
    let plain = pixels.render([3, 3], &tone, None);
    assert_eq!(plain.len(), 9);
    let with_bokeh = pixels.render(
        [3, 3],
        &tone,
        Some(&Bokeh {
            intensity: 0.5,
            brightness: 2.0,
            size: 1.5,
            activation: 0.1,
        }),
    );
    assert_eq!(with_bokeh.len(), 9);
    assert_ne!(plain, with_bokeh);
}
