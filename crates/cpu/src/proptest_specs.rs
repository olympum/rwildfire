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
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use crate::java_log;
use crate::{
    antialias::Antialias,
    channel_mixer::{ChannelMixer, CurveInterpolation, MixerCurve, FILTER_SCALE},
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
        bad_priority in prop_oneof![Just(-2i32), Just(2i32), -10i32..=-2i32, 2i32..=10i32],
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
            gradient: None,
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
        gradient: None,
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

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(config())]

    /// Scanner-safety invariants for `canonical_opening_tag` and `has_non_element_angle_brackets`
    /// exercised through `scene::parse` (no test-only production seams).
    #[test]
    fn canonical_opening_tag_and_non_element_angle_bracket_invariants(
        comment_body in "[A-Za-z0-9 _.:;/]{0,24}",
        pi_body in "[A-Za-z0-9 _.:;/]{0,16}",
        var_name in prop_oneof![Just("polar"), Just("cross2"), Just("julia"), Just("arch")],
        angle_char in prop_oneof![Just('<'), Just('>')],
        amount in prop_oneof![-1.5_f64..-0.1_f64, 0.1_f64..=1.5_f64],
    ) {
        let pal = "808080".repeat(256);
        let mk_doc = |prolog: &str, body: &str| {
            format!(
                "{prolog}<flame name=\"ok\" version=\"JWildfire 9.20\" size=\"32 32\" center=\"0 0\" scale=\"10\">\n  \
                 {body}\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };
        let good_xf = format!(
            "<xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {var_name}=\"{amount}\" coefs=\"1 0 0 1 0 0\"/>"
        );
        // Valid XML declaration + plain comment + plain PI + separated sibling xforms must pass.
        let valid = mk_doc(
            &format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!-- {comment_body} --><?note {pi_body}?>"),
            &format!("{good_xf} <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>"),
        );
        prop_assert!(scene::parse(&valid).is_ok(), "valid canonical doc rejected: {valid}");

        // 1. Single-quoted attribute value must fail closed.
        let single_quote = mk_doc(
            "",
            &good_xf.replacen(&format!("{var_name}=\"{amount}\""), &format!("{var_name}='{amount}'"), 1),
        );
        prop_assert!(scene::parse(&single_quote).is_err());

        // 2. Non-space separator after `<xform` (newline) must fail closed.
        let nl_opener = mk_doc("", &good_xf.replacen("<xform ", "<xform\n", 1));
        prop_assert!(scene::parse(&nl_opener).is_err());

        // 3. Literal `>` inside an attribute value must fail closed.
        let gt_in_attr = mk_doc("", &good_xf.replacen("coefs=", "name=\"a>b\" coefs=", 1));
        prop_assert!(scene::parse(&gt_in_attr).is_err());

        // 4. Explicit closing `</xform>` tag must fail closed.
        let explicit_close = mk_doc(
            "",
            &format!("{}</xform>", good_xf.trim_end_matches("/>").to_owned() + ">"),
        );
        prop_assert!(scene::parse(&explicit_close).is_err());

        // 5. `<` or `>` inside prolog comment or PI must fail closed (`has_non_element_angle_brackets`).
        let bad_comment = mk_doc(&format!("<!-- {comment_body}{angle_char}x -->"), &good_xf);
        prop_assert!(scene::parse(&bad_comment).is_err());
        let bad_pi = mk_doc(&format!("<?note {pi_body}{angle_char}x?>"), &good_xf);
        prop_assert!(scene::parse(&bad_pi).is_err());

        // 6. Double space inside vector attribute `coefs` must fail closed.
        let dbl_space = mk_doc(
            "",
            &good_xf.replacen("coefs=\"1 0 0 1 0 0\"", "coefs=\"1  0 0 1 0 0\"", 1),
        );
        prop_assert!(scene::parse(&dbl_space).is_err());

        // 7. Adjacent `<xform .../><xform .../>` and `<finalxform .../><finalxform .../>` (0 separating bytes)
        //    must fail closed because Java's AbstractFlameReader advances to `pe + 3`.
        let adj_xf = mk_doc(
            "",
            &format!("{good_xf}<xform weight=\"1\" color=\"0.5\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>"),
        );
        prop_assert!(scene::parse(&adj_xf).is_err());
        let adj_final = mk_doc(
            "",
            &format!(
                "<xform weight=\"1\" color=\"0.5\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/> \
                 <finalxform color=\"0\" symmetry=\"1\" {var_name}=\"{amount}\" coefs=\"1 0 0 1 0 0\"/>\
                 <finalxform color=\"0\" symmetry=\"1\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>"
            ),
        );
        prop_assert!(scene::parse(&adj_final).is_err());
    }

    /// `post_smartcrop` radial/polygon/carry/alias contracts, legacy ordinary-then-final AA
    /// precedence, and inert `de_filter_*` root attributes.
    #[test]
    fn post_smartcrop_modes_alias_precedence_and_legacy_inert_attrs(
        px in prop_oneof![-3.0_f64..-0.2_f64, 0.2_f64..=3.0_f64],
        py in prop_oneof![-3.0_f64..-0.2_f64, 0.2_f64..=3.0_f64],
        radius in 0.4_f64..=2.0_f64,
        power in prop_oneof![Just(0.0_f64), Just(3.0_f64), Just(4.0_f64), Just(6.0_f64)],
        de_rad in finite_param(),
        de_amt in finite_param(),
        de_curve in finite_param(),
        de_adj in finite_param(),
        root_aa in 0.05_f64..=1.0_f64,
        ord_aa in 0.05_f64..=1.5_f64,
        fin_aa in 0.05_f64..=2.0_f64,
    ) {
        let pal = "808080".repeat(256);
        let mk_sc = |flame_extra: &str, xf_extra: &str, tail_extra: &str| {
            format!(
                "<flame name=\"sc\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" {flame_extra}>\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" linear3D=\"1\" {xf_extra} coefs=\"0 0 0 0 {px} {py}\"/>\n  \
                 {tail_extra}<palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };

        // 1. Alias `post_scrop_*` matches canonical `post_smartcrop_*` bit-for-bit using non-default
        //    `cropmode="0"`, and canonical takes precedence when both appear on the same transform.
        let canonical = scene::parse(&mk_sc(
            "",
            &format!("post_smartcrop=\"1\" post_smartcrop_power=\"{power}\" post_smartcrop_radius=\"{radius}\" post_smartcrop_cropmode=\"0\""),
            "",
        ))
        .unwrap();
        let aliased = scene::parse(&mk_sc(
            "",
            &format!("post_smartcrop=\"1\" post_scrop_power=\"{power}\" post_scrop_radius=\"{radius}\" post_scrop_cropmode=\"0\""),
            "",
        ))
        .unwrap();
        let both = scene::parse(&mk_sc(
            "",
            &format!("post_smartcrop=\"1\" post_smartcrop_power=\"{power}\" post_smartcrop_radius=\"{radius}\" post_smartcrop_cropmode=\"0\" post_scrop_radius=\"9.5\" post_scrop_cropmode=\"1\""),
            "",
        ))
        .unwrap();
        let s_can = Sampler::new(&canonical, 64, 64).step();
        let s_ali = Sampler::new(&aliased, 64, 64).step();
        let s_both = Sampler::new(&both, 64, 64).step();
        prop_assert_eq!(s_can.point[0].to_bits(), s_ali.point[0].to_bits());
        prop_assert_eq!(s_can.point[1].to_bits(), s_ali.point[1].to_bits());
        prop_assert_eq!(s_can.point[0].to_bits(), s_both.point[0].to_bits());
        prop_assert_eq!(s_can.point[1].to_bits(), s_both.point[1].to_bits());

        // 2. Polygon mode with `distortion == 0` (`power == 4`, `cropmode == 1`, `static == 2`)
        //    is a pure circle of radius `radius`: interior points stay unchanged, exterior points
        //    snap onto radius `radius`.
        let circ_sc = scene::parse(&mk_sc(
            "",
            &format!("post_smartcrop=\"1\" post_smartcrop_power=\"4\" post_smartcrop_distortion=\"0\" post_smartcrop_radius=\"{radius}\" post_smartcrop_cropmode=\"1\" post_smartcrop_static=\"2\""),
            "",
        ))
        .unwrap();
        let r_in = px.hypot(py);
        let circ_pt = Sampler::new(&circ_sc, 64, 64).step().point;
        if r_in < radius - 1.0e-6 {
            prop_assert!((circ_pt[0] - px).abs() <= 1.0e-12 && (circ_pt[1] - py).abs() <= 1.0e-12);
        } else if r_in > radius + 1.0e-6 {
            prop_assert!(
                (circ_pt[0].hypot(circ_pt[1]) - radius).abs() <= 1.0e-9 * (1.0 + radius),
                "cropped circle point off boundary: got={} radius={radius}",
                circ_pt[0].hypot(circ_pt[1])
            );
        }

        // 3. Negative radius flips inside/outside cropping (`radius < 0`, `cropmode == 0` zeroes
        //    interior points while keeping exterior points unchanged), `cropmode == 2` carries the
        //    last uncropped point (initially `(0, 0)`), and radial sector mode (`power == 0`,
        //    `radius == -1`, `workpower == pi`) crops angles `< pi` onto `{0, pi}` while preserving radius.
        let neg_sc = scene::parse(&mk_sc(
            "",
            &format!("post_smartcrop=\"1\" post_smartcrop_power=\"4\" post_smartcrop_distortion=\"0\" post_smartcrop_radius=\"-{radius}\" post_smartcrop_cropmode=\"0\" post_smartcrop_static=\"2\""),
            "",
        ))
        .unwrap();
        let neg_pt = Sampler::new(&neg_sc, 64, 64).step().point;
        if r_in < radius - 1.0e-6 {
            prop_assert_eq!(neg_pt, [0.0, 0.0]);
        } else if r_in > radius + 1.0e-6 {
            prop_assert!((neg_pt[0] - px).abs() <= 1.0e-12 && (neg_pt[1] - py).abs() <= 1.0e-12);
        }
        let carry_sc = scene::parse(&mk_sc(
            "",
            "post_smartcrop=\"1\" post_smartcrop_power=\"4\" post_smartcrop_distortion=\"0\" post_smartcrop_radius=\"0.05\" post_smartcrop_cropmode=\"2\" post_smartcrop_static=\"2\"",
            "",
        ))
        .unwrap();
        // Every input has r_in >= 0.2 > 0.05, so cropmode=2 always carries initial (0, 0).
        prop_assert_eq!(Sampler::new(&carry_sc, 64, 64).step().point, [0.0, 0.0]);
        let sector_sc = scene::parse(&mk_sc(
            "",
            "post_smartcrop=\"1\" post_smartcrop_power=\"0\" post_smartcrop_radius=\"-1.0\" post_smartcrop_cropmode=\"1\" post_smartcrop_static=\"2\"",
            "",
        ))
        .unwrap();
        let sector_pt = Sampler::new(&sector_sc, 64, 64).step().point;
        prop_assert!(
            (sector_pt[0].hypot(sector_pt[1]) - r_in).abs() <= 1.0e-9 * (1.0 + r_in),
            "radial sector mode altered radius: got={} expected={r_in}",
            sector_pt[0].hypot(sector_pt[1])
        );
        // For py > 0 (angle in (0, pi)), `xang > pi` is false so `(xang > pi) == false` crops onto y == 0.
        if py > 0.2 {
            prop_assert!(
                sector_pt[1].abs() <= 1.0e-9 * (1.0 + r_in),
                "negative-radius radial sector failed to crop upper half-plane: pt={sector_pt:?}"
            );
        }

        // 4. Legacy ordinary-then-final `antialias_amount` precedence: positive xform AA overrides
        //    root AA, `0` leaves it unchanged, and finalxform AA wins over ordinary xform AA even
        //    when written before `<xform>` in XML; inert `de_filter_*` root attrs leave output invariant.
        let clean = scene::parse(&mk_sc(&format!("antialias_amount=\"{root_aa}\""), "", "")).unwrap();
        prop_assert_eq!(clean.antialias.amount.to_bits(), root_aa.to_bits());
        let with_zero_xf_aa = scene::parse(&mk_sc(
            &format!("antialias_amount=\"{root_aa}\" de_filter_radius=\"{de_rad}\" de_filter_amount=\"{de_amt}\" de_filter_curve=\"{de_curve}\" de_filter_adjust=\"{de_adj}\""),
            "antialias_amount=\"0\"",
            "",
        ))
        .unwrap();
        prop_assert_eq!(with_zero_xf_aa.antialias.amount.to_bits(), root_aa.to_bits());
        let p0 = Sampler::new(&clean, 64, 64).step().point;
        let p1 = Sampler::new(&with_zero_xf_aa, 64, 64).step().point;
        prop_assert_eq!(p0[0].to_bits(), p1[0].to_bits());
        prop_assert_eq!(p0[1].to_bits(), p1[1].to_bits());

        let with_ord_aa = scene::parse(&mk_sc(
            &format!("antialias_amount=\"{root_aa}\""),
            &format!("antialias_amount=\"{ord_aa}\""),
            "",
        ))
        .unwrap();
        prop_assert_eq!(with_ord_aa.antialias.amount.to_bits(), ord_aa.to_bits());
        // Finalxform placed BEFORE ordinary xform still wins because JWildfire reads ordinary then final.
        let fin_before_ord = format!(
            "<flame name=\"aa\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" antialias_amount=\"{root_aa}\">\n  \
             <finalxform color=\"0\" symmetry=\"1\" linear3D=\"1\" antialias_amount=\"{fin_aa}\" coefs=\"1 0 0 1 0 0\"/>\n  \
             <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" linear3D=\"1\" antialias_amount=\"{ord_aa}\" coefs=\"0 0 0 0 {px} {py}\"/>\n  \
             <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
        );
        let fin_wins = scene::parse(&fin_before_ord).unwrap();
        prop_assert_eq!(fin_wins.antialias.amount.to_bits(), fin_aa.to_bits());
    }

    /// `ChannelMixer` / `Envelope` nonlinear interpolation & black-pixel NaN contracts,
    /// plus exact analytical `auger` stage-priority (`-1`/`0`/`1`) verification.
    #[test]
    fn channel_mixer_envelope_and_auger_priority_invariants(
        r_raw in 100.0_f64..=23000.0_f64,
        g_raw in 100.0_f64..=23000.0_f64,
        b_raw in 100.0_f64..=23000.0_f64,
        ax in prop_oneof![-2.5_f64..-0.2_f64, 0.2_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.2_f64, 0.2_f64..=2.5_f64],
        freq in 0.5_f64..=4.0_f64,
        weight in 0.1_f64..=1.5_f64,
    ) {
        // 1. Off mode preserves raw RGB bit-for-bit including -0.0 and NaN payloads.
        let off = ChannelMixer::Off;
        prop_assert!(!off.is_active());
        let raw_special = [-0.0_f64, f64::from_bits(0x7ff8_0000_0000_1234), b_raw];
        let mapped_off = off.map_rgb(raw_special);
        for c in 0..3 {
            prop_assert_eq!(mapped_off[c].to_bits(), raw_special[c].to_bits());
        }

        // 2. Black `[0, 0, 0]` produces `[NaN, NaN, NaN]` under Brightness (Java 0.0 / 0.0),
        //    whereas positive brightness yields finite outputs; zero curve collapses positive RGB to 0.
        let zero_mix = ChannelMixer::Brightness(Box::new(MixerCurve::default_zero()));
        prop_assert!(zero_mix.map_rgb([0.0, 0.0, 0.0]).iter().all(|v| v.is_nan()));
        prop_assert_eq!(zero_mix.map_rgb([r_raw, g_raw, b_raw]), [0.0, 0.0, 0.0]);

        // 3. Nonlinear 5-knot curve distinguishes Linear, Spline, and Bezier across interior knots
        //    while agreeing on exact endpoints [0, 25600].
        let xs = vec![0, 6400, 12800, 19200, 25600];
        let ys = vec![0.0, 1000.0, 24000.0, 18000.0, 25600.0];
        let c_lin = MixerCurve::new(xs.clone(), ys.clone(), CurveInterpolation::Linear).unwrap();
        let c_spl = MixerCurve::new(xs.clone(), ys.clone(), CurveInterpolation::Spline).unwrap();
        let c_bez = MixerCurve::new(xs.clone(), ys.clone(), CurveInterpolation::Bezier).unwrap();
        let m_lin = ChannelMixer::Rgb(Box::new([c_lin.clone(), c_lin.clone(), c_lin.clone()]));
        let m_spl = ChannelMixer::Rgb(Box::new([c_spl.clone(), c_spl.clone(), c_spl.clone()]));
        let m_bez = ChannelMixer::Rgb(Box::new([c_bez.clone(), c_bez.clone(), c_bez.clone()]));
        prop_assert!(m_lin.is_active() && m_spl.is_active() && m_bez.is_active());
        // Exact endpoint agreement at 0 and 25600:
        prop_assert_eq!(m_lin.map_rgb([0.0, 25600.0, 0.0]), [0.0, 25600.0, 0.0]);
        prop_assert_eq!(m_spl.map_rgb([0.0, 25600.0, 0.0]), [0.0, 25600.0, 0.0]);
        prop_assert_eq!(m_bez.map_rgb([0.0, 25600.0, 0.0]), [0.0, 25600.0, 0.0]);
        // At interior query 8000 (between knots 6400 and 12800), Linear != Spline != Bezier!
        let v_lin = m_lin.map_rgb([8000.0, r_raw, g_raw])[0];
        let v_spl = m_spl.map_rgb([8000.0, r_raw, g_raw])[0];
        let v_bez = m_bez.map_rgb([8000.0, r_raw, g_raw])[0];
        prop_assert!((v_lin - v_spl).abs() > 10.0, "Linear vs Spline collapsed: {v_lin} vs {v_spl}");
        prop_assert!((v_lin - v_bez).abs() > 10.0, "Linear vs Bezier collapsed: {v_lin} vs {v_bez}");
        prop_assert!((v_spl - v_bez).abs() > 10.0, "Spline vs Bezier collapsed: {v_spl} vs {v_bez}");
        // Positive input under identity Brightness stays close to identity across the
        // non-zero bisectable prefix [100, 23000], while queries past the 3.75*subdiv
        // midpoint (e.g. 24500) reproduce JWildfire 9.20's zero-padded vSX.length tail.
        let id_curve = MixerCurve::new(
            xs.clone(),
            vec![0.0, 64.0 * FILTER_SCALE, 128.0 * FILTER_SCALE, 192.0 * FILTER_SCALE, 256.0 * FILTER_SCALE],
            CurveInterpolation::Linear,
        )
        .unwrap();
        prop_assert_eq!(id_curve.evaluate(24500.0).to_bits(), 0.0_f64.to_bits());
        let bright_id = ChannelMixer::Brightness(Box::new(id_curve));
        let mb = bright_id.map_rgb([r_raw, g_raw, b_raw]);
        for c in 0..3 {
            let raw = [r_raw, g_raw, b_raw][c];
            prop_assert!((mb[c] - raw).abs() <= 1.0e-6 * (1.0 + raw), "brightness id drift: raw={raw} got={}", mb[c]);
        }

        // 4. Aggregate interpolation budget decrements across multiple curves and rejects when exhausted.
        let mut budget = 1500usize;
        let small_xs = vec![0, 100, 200];
        let small_ys = vec![0.0, 150.0, 200.0];
        prop_assert!(MixerCurve::new_with_budget(small_xs.clone(), small_ys.clone(), CurveInterpolation::Spline, &mut budget).is_ok());
        prop_assert!(budget < 1500, "budget was not decremented");
        // Second curve with much larger span exhausts the remaining budget and fails closed.
        prop_assert!(MixerCurve::new_with_budget(xs, ys, CurveInterpolation::Spline, &mut budget).is_err());

        // 5. Exact analytical `auger` stage-priority separation (`-1` pre vs `0` normal vs `1` post)
        //    composed with `spherical` (kills stage misrouting with zero flaky collisions).
        let pal = "808080".repeat(256);
        let sym = 0.25_f64;
        let scale = 0.9_f64;
        let amt = 0.6_f64;
        let auger_delta = |x: f64, y: f64| -> (f64, f64) {
            let s = (freq * x).sin();
            let t = (freq * y).sin();
            let dy = y + weight * (scale * s * 0.5 + y.abs() * s);
            let dx = x + weight * (scale * t * 0.5 + x.abs() * t);
            (amt * (x + sym * (dx - x)), amt * dy)
        };
        let spherical_fn = |x: f64, y: f64| -> (f64, f64) {
            let inv_r2 = 1.0 / (x * x + y * y + 1.0e-300);
            (x * inv_r2, y * inv_r2)
        };
        let mk_auger = |prio: i32| {
            format!(
                "<flame name=\"aug\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" spherical=\"1\" \
                 auger=\"{amt}\" auger_fx_priority=\"{prio}\" auger_freq=\"{freq}\" auger_weight=\"{weight}\" \
                 auger_sym=\"{sym}\" auger_scale=\"{scale}\" coefs=\"0 0 0 0 {ax} {ay}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };
        let p_pre = Sampler::new(&scene::parse(&mk_auger(-1)).unwrap(), 64, 64).step().point;
        let p_norm = Sampler::new(&scene::parse(&mk_auger(0)).unwrap(), 64, 64).step().point;
        let p_post = Sampler::new(&scene::parse(&mk_auger(1)).unwrap(), 64, 64).step().point;

        let (adx, ady) = auger_delta(ax, ay);
        let (pre_ax, pre_ay) = (ax + adx, ay + ady);
        let (exp_pre_x, exp_pre_y) = spherical_fn(pre_ax, pre_ay);
        let (sx, sy) = spherical_fn(ax, ay);
        let (exp_norm_x, exp_norm_y) = (sx + adx, sy + ady);
        let (pad_x, pad_y) = auger_delta(sx, sy);
        let (exp_post_x, exp_post_y) = (sx + pad_x, sy + pad_y);

        if exp_pre_x.is_finite() && exp_pre_y.is_finite() && pre_ax.hypot(pre_ay) > 0.05 {
            prop_assert!(
                (p_pre[0] - exp_pre_x).abs() <= 1.0e-8 * (1.0 + exp_pre_x.abs())
                    && (p_pre[1] - exp_pre_y).abs() <= 1.0e-8 * (1.0 + exp_pre_y.abs()),
                "auger pre mismatch: got={p_pre:?} exp=({exp_pre_x},{exp_pre_y})"
            );
        }
        prop_assert!(
            (p_norm[0] - exp_norm_x).abs() <= 1.0e-8 * (1.0 + exp_norm_x.abs())
                && (p_norm[1] - exp_norm_y).abs() <= 1.0e-8 * (1.0 + exp_norm_y.abs()),
            "auger normal mismatch: got={p_norm:?} exp=({exp_norm_x},{exp_norm_y})"
        );
        prop_assert!(
            (p_post[0] - exp_post_x).abs() <= 1.0e-8 * (1.0 + exp_post_x.abs())
                && (p_post[1] - exp_post_y).abs() <= 1.0e-8 * (1.0 + exp_post_y.abs()),
            "auger post mismatch: got={p_post:?} exp=({exp_post_x},{exp_post_y})"
        );
        prop_assert!(scene::parse(&mk_auger(2)).is_err());
        prop_assert!(scene::parse(&mk_auger(-2)).is_err());
    }

    /// Analytical and boundary invariants for `#293` and `#294` variations:
    /// `whorl`, `shredlin`, `bSwirl`, `pre_circlecrop`, `post_log_tile2`, and `julian2` / `julia3Dz`.
    #[test]
    fn compact_and_complex_variation_boundary_invariants(
        ax in prop_oneof![-3.0_f64..-0.15_f64, 0.15_f64..=3.0_f64],
        ay in prop_oneof![-3.0_f64..-0.15_f64, 0.15_f64..=3.0_f64],
        amount in 0.2_f64..=2.0_f64,
        w_in in -1.5_f64..=1.5_f64,
        w_out in -1.5_f64..=1.5_f64,
        xwidth in 0.1_f64..=0.95_f64,
        ywidth in 0.1_f64..=0.95_f64,
        xdistance in 0.25_f64..=2.0_f64,
        ydistance in 0.25_f64..=2.0_f64,
        power in prop_oneof![-6i32..=-1i32, 1i32..=6i32],
    ) {
        let pal = "808080".repeat(256);
        let mk_one = |attrs: &str, px: f64, py: f64| {
            format!(
                "<flame name=\"c\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {attrs} coefs=\"0 0 0 0 {px} {py}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };

        // 1. Whorl exact analytical formula (verifies both `inside` and `outside` and strict `<` vs `>=` switch).
        let r_in = ax.hypot(ay);
        if (r_in - amount).abs() > 0.05 {
            let whorl_sc = scene::parse(&mk_one(
                &format!("whorl=\"{amount}\" whorl_inside=\"{w_in}\" whorl_outside=\"{w_out}\""),
                ax,
                ay,
            ))
            .unwrap();
            let wp = Sampler::new(&whorl_sc, 64, 64).step().point;
            let a_exp = if r_in < amount {
                ay.atan2(ax) + w_in / (amount - r_in)
            } else {
                ay.atan2(ax) + w_out / (amount - r_in)
            };
            let exp_wx = amount * r_in * a_exp.cos();
            let exp_wy = amount * r_in * a_exp.sin();
            prop_assert!(
                (wp[0] - exp_wx).abs() <= 1.0e-8 * (1.0 + exp_wx.abs())
                    && (wp[1] - exp_wy).abs() <= 1.0e-8 * (1.0 + exp_wy.abs()),
                "whorl analytical mismatch: got={wp:?} exp=({exp_wx},{exp_wy})"
            );
        }

        // 2. Shredlin exact analytical check with DISTINCT X and Y parameters.
        let fx = (ax / xdistance).fract().abs();
        let fy = (ay / ydistance).fract().abs();
        if fx > 0.05 && fx < 0.95 && fy > 0.05 && fy < 0.95 {
            let attrs = format!(
                "shredlin=\"{amount}\" shredlin_xdistance=\"{xdistance}\" shredlin_xwidth=\"{xwidth}\" \
                 shredlin_ydistance=\"{ydistance}\" shredlin_ywidth=\"{ywidth}\""
            );
            let sp = Sampler::new(&scene::parse(&mk_one(&attrs, ax, ay)).unwrap(), 64, 64).step().point;
            let shred_axis = |v: f64, dist: f64, width: f64| {
                let s = if v < 0.0 { 1.0 } else { 0.0 };
                let q = v / dist;
                let qi = q.trunc();
                amount * dist * ((q - qi) * width + qi + (0.5 - s) * (1.0 - width))
            };
            let exp_sx = shred_axis(ax, xdistance, xwidth);
            let exp_sy = shred_axis(ay, ydistance, ywidth);
            prop_assert!(
                (sp[0] - exp_sx).abs() <= 1.0e-10 * (1.0 + exp_sx.abs())
                    && (sp[1] - exp_sy).abs() <= 1.0e-10 * (1.0 + exp_sy.abs()),
                "shredlin mismatch: got={sp:?} exp=({exp_sx},{exp_sy})"
            );
        }

        // 3. bSwirl exact analytical check for non-singular points (kills deleted/zeroed kernel).
        let bs_in = 0.2_f64;
        let bs_out = -0.1_f64;
        let bs_sc = scene::parse(&mk_one(
            &format!("bSwirl=\"{amount}\" bSwirl_in=\"{bs_in}\" bSwirl_out=\"{bs_out}\""),
            ax,
            ay,
        ))
        .unwrap();
        let bs_pt = Sampler::new(&bs_sc, 64, 64).step().point;
        let tau = 0.5 * (((ax + 1.0).powi(2) + ay * ay).ln() - ((ax - 1.0).powi(2) + ay * ay).ln());
        if tau.abs() > 1.0e-4 {
            let sigma = std::f64::consts::PI - ay.atan2(ax + 1.0) - ay.atan2(1.0 - ax) + tau * bs_out + bs_in / tau;
            let temp = tau.cosh() - sigma.cos();
            if temp.abs() > 1.0e-4 {
                let exp_bx = amount * tau.sinh() / temp;
                let exp_by = amount * sigma.sin() / temp;
                prop_assert!(
                    (bs_pt[0] - exp_bx).abs() <= 1.0e-8 * (1.0 + exp_bx.abs())
                        && (bs_pt[1] - exp_by).abs() <= 1.0e-8 * (1.0 + exp_by.abs()),
                    "bSwirl mismatch: got={bs_pt:?} exp=({exp_bx},{exp_by})"
                );
            }
        }

        // 4. pre_circlecrop: `zero="0"` projects exterior points radially along `(ax/r, ay/r) * radius`,
        //    while `zero="1"` hides exterior points (`Sample::hidden == true`) and keeps interior unhidden.
        let cc_r = 1.0;
        let cc0_sc = scene::parse(&mk_one(
            &format!("pre_circlecrop=\"1\" pre_circlecrop_radius=\"{cc_r}\" pre_circlecrop_x=\"0\" pre_circlecrop_y=\"0\" pre_circlecrop_scatter_area=\"0\" pre_circlecrop_zero=\"0\" linear3D=\"1\""),
            ax,
            ay,
        ))
        .unwrap();
        let cc0 = Sampler::new(&cc0_sc, 64, 64).step();
        if r_in <= cc_r - 1.0e-6 {
            prop_assert!((cc0.point[0] - ax).abs() <= 1.0e-12 && (cc0.point[1] - ay).abs() <= 1.0e-12);
        } else if r_in >= cc_r + 1.0e-6 {
            let exp_cx = cc_r * (ax / r_in);
            let exp_cy = cc_r * (ay / r_in);
            prop_assert!(
                (cc0.point[0] - exp_cx).abs() <= 1.0e-9 && (cc0.point[1] - exp_cy).abs() <= 1.0e-9,
                "pre_circlecrop exterior projection mismatch: got={:?} exp=({exp_cx},{exp_cy})",
                cc0.point
            );
        }
        let cc1_sc = scene::parse(&mk_one(
            &format!("pre_circlecrop=\"1\" pre_circlecrop_radius=\"{cc_r}\" pre_circlecrop_x=\"0\" pre_circlecrop_y=\"0\" pre_circlecrop_scatter_area=\"0\" pre_circlecrop_zero=\"1\" linear3D=\"1\""),
            ax,
            ay,
        ))
        .unwrap();
        let cc1 = Sampler::new(&cc1_sc, 64, 64).step();
        if r_in <= cc_r - 1.0e-6 {
            prop_assert!((cc1.point[0] - ax).abs() <= 1.0e-12 && (cc1.point[1] - ay).abs() <= 1.0e-12);
        } else if r_in >= cc_r + 1.0e-6 {
            prop_assert_eq!(cc1.point, [0.0, 0.0]);
        }

        // 5. post_log_tile2: nonzero spread shifts each coordinate by an integer multiple of `spread`
        //    before scaling by `amount` (`(got / amount - a) / spread` is an integer), and zero spread
        //    reduces strictly to linear scaling.
        let spread_x = 0.75_f64;
        let spread_y = 1.25_f64;
        let plt_nz = scene::parse(&mk_one(
            &format!("linear3D=\"1\" post_log_tile2=\"{amount}\" post_log_tile2_spreadx=\"{spread_x}\" post_log_tile2_spready=\"{spread_y}\" post_log_tile2_spreadz=\"0\""),
            ax,
            ay,
        ))
        .unwrap();
        let plt_pt = Sampler::new(&plt_nz, 64, 64).step().point;
        let kx = (plt_pt[0] / amount - ax) / spread_x;
        let ky = (plt_pt[1] / amount - ay) / spread_y;
        prop_assert!((kx - kx.round()).abs() <= 1.0e-9, "post_log_tile2 non-integer x tile step: kx={kx}");
        prop_assert!((ky - ky.round()).abs() <= 1.0e-9, "post_log_tile2 non-integer y tile step: ky={ky}");

        // 6. `julia3Dz` rejects `power == 0`; `julian2` handles `power == 0` without altering another
        //    variation's contribution (`linear3D="1"` passes through unchanged); `julian2` and `julia3Dz`
        //    at `i32::MIN` stay finite with radius `amount * r^(dist / -2^31) ≈ amount`!
        prop_assert!(scene::parse(&mk_one("julia3Dz=\"1\" julia3Dz_power=\"0\"", ax, ay)).is_err());
        let j2_zero = scene::parse(&mk_one("linear3D=\"1\" julian2=\"1\" julian2_power=\"0\"", ax, ay)).unwrap();
        let j2_zero_pt = Sampler::new(&j2_zero, 64, 64).step().point;
        prop_assert!((j2_zero_pt[0] - ax).abs() <= 1.0e-12 && (j2_zero_pt[1] - ay).abs() <= 1.0e-12);
        let j2_min = scene::parse(&mk_one(&format!("julian2=\"{amount}\" julian2_power=\"-2147483648\""), ax, ay)).unwrap();
        let j2_min_pt = Sampler::new(&j2_min, 64, 64).step().point;
        prop_assert!((j2_min_pt[0].hypot(j2_min_pt[1]) - amount).abs() <= 1.0e-6 * (1.0 + amount));
        let j3_min = scene::parse(&mk_one(&format!("julia3Dz=\"{amount}\" julia3Dz_power=\"-2147483648\""), ax, ay)).unwrap();
        let j3_min_pt = Sampler::new(&j3_min, 64, 64).step().point;
        prop_assert!((j3_min_pt[0].hypot(j3_min_pt[1]) - amount).abs() <= 1.0e-6 * (1.0 + amount));
        let j2_sc = scene::parse(&mk_one(&format!("julian2=\"{amount}\" julian2_power=\"{power}\" julian2_dist=\"1\""), ax, ay)).unwrap();
        let j2_pt = Sampler::new(&j2_sc, 64, 64).step().point;
        let exp_j2_r = amount * r_in.powf(1.0 / f64::from(power));
        prop_assert!(
            (j2_pt[0].hypot(j2_pt[1]) - exp_j2_r).abs() <= 1.0e-9 * (1.0 + exp_j2_r),
            "julian2 radius mismatch: got={} exp={exp_j2_r}",
            j2_pt[0].hypot(j2_pt[1])
        );
    }

    /// Analytical, boundary, and guard invariants for PR 3 & PR 4 families:
    /// `java_log::{sin,cos,exp}`, `post_trig`, `polar`, `arch`, `pre_recip`, `pre_bwraps2`,
    /// `post_rotate_x`/`post_rotate_y`, and generalized `inversion` (shapes 0, 1, 3).
    #[test]
    fn cluster_a_and_b_algebraic_and_boundary_invariants(
        ax in prop_oneof![-2.5_f64..-0.2_f64, 0.2_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.2_f64, 0.2_f64..=2.5_f64],
        az in prop_oneof![-2.0_f64..-0.2_f64, 0.2_f64..=2.0_f64],
        amount in 0.2_f64..=1.8_f64,
        angle in -100.0_f64..=100.0_f64,
        rot_amt in -2.0_f64..=2.0_f64,
    ) {
        // 1. `java_log::sin` / `cos` match std `sin`/`cos` to <= 1e-14 across both x87 (|x| <= pi/4)
        //    and FDLIBM 5.3 medium range (|x| > pi/4) on both Linux and Windows x86-64.
        let s = java_log::sin(angle);
        let c = java_log::cos(angle);
        prop_assert!((s - angle.sin()).abs() <= 1.0e-14, "java_log::sin drift at {angle}");
        prop_assert!((c - angle.cos()).abs() <= 1.0e-14, "java_log::cos drift at {angle}");

        let pal = "808080".repeat(256);
        let mk_3d = |attrs: &str| {
            format!(
                "<flame name=\"ab\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" preserve_z=\"1\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {attrs} coefs=\"0 0 0 0 {ax} {ay}\" yzCoefs=\"1 0 0 0 0 {az}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };

        // 2. Polar exact analytical formula using JWildfire's 8-digit R_PI = 0.31830989 constant.
        let pol_pt = Sampler::new(&scene::parse(&mk_3d(&format!("polar=\"{amount}\""))).unwrap(), 64, 64).step().point;
        #[allow(clippy::approx_constant)]
        let exp_px = amount * (ax.atan2(ay) * 0.31830989);
        let exp_py = amount * (ax.hypot(ay) - 1.0);
        prop_assert!((pol_pt[0] - exp_px).abs() <= 1.0e-10 * (1.0 + exp_px.abs()));
        prop_assert!((pol_pt[1] - exp_py).abs() <= 1.0e-10 * (1.0 + exp_py.abs()));

        // 3. Arch algebraic curve invariant: non-zero finite sample on `(x/amount)^2 + (x^2/(amount*y))^2 == 1`.
        let arch_scene = scene::parse(&mk_3d(&format!("arch=\"{amount}\""))).unwrap();
        let mut arch_sampler = Sampler::new(&arch_scene, 64, 64);
        let mut saw_nonzero_arch = false;
        for _ in 0..4 {
            let arch_pt = arch_sampler.step().point;
            prop_assert!(arch_pt[0].is_finite() && arch_pt[1].is_finite());
            if arch_pt[1].abs() > 1.0e-6 {
                saw_nonzero_arch = true;
                let sinr = arch_pt[0] / amount;
                let cosr = (arch_pt[0] * arch_pt[0]) / (amount * arch_pt[1]);
                prop_assert!(
                    (sinr * sinr + cosr * cosr - 1.0).abs() <= 1.0e-9,
                    "arch curve identity failed: pt={arch_pt:?} amount={amount}"
                );
            }
        }
        prop_assert!(saw_nonzero_arch, "arch produced zero across 4 consecutive draws");

        // 4. `pre_bwraps2` reduces to linear scaling at `cellsize == 0` AND distorts points inside
        //    a non-zero bubble cell (`gain == 2.5, inner_twist == 0.6`).
        let pbw_lin = Sampler::new(
            &scene::parse(&mk_3d(&format!("pre_bwraps2=\"{amount}\" pre_bwraps2_cellsize=\"0\" linear3D=\"1\""))).unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!((pbw_lin[0] - amount * ax).abs() <= 1.0e-12 * (1.0 + (amount * ax).abs()));
        prop_assert!((pbw_lin[1] - amount * ay).abs() <= 1.0e-12 * (1.0 + (amount * ay).abs()));
        let pbw_bub = Sampler::new(
            &scene::parse(&format!(
                "<flame name=\"b\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" pre_bwraps2=\"{amount}\" pre_bwraps2_cellsize=\"2.0\" pre_bwraps2_gain=\"2.5\" pre_bwraps2_inner_twist=\"0.6\" linear3D=\"1\" coefs=\"0 0 0 0 1.25 1.15\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            ))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(
            (pbw_bub[0] - amount * 1.25).abs() > 1.0e-3 || (pbw_bub[1] - amount * 1.15).abs() > 1.0e-3,
            "pre_bwraps2 inside-bubble distortion collapsed to linear: {pbw_bub:?}"
        );

        // 5. `post_rotate_x` and `post_rotate_y` match exact single-rotation formulas AND round-trip via `-rot_amt`.
        let theta = rot_amt * std::f64::consts::FRAC_PI_2;
        let rotx_one = Sampler::new(
            &scene::parse(&mk_3d(&format!("linear3D=\"1\" post_rotate_x=\"{rot_amt}\""))).unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let exp_ry = theta.sin() * az + theta.cos() * ay;
        prop_assert!((rotx_one[0] - ax).abs() <= 1.0e-12 * (1.0 + ax.abs()));
        prop_assert!((rotx_one[1] - exp_ry).abs() <= 1.0e-9 * (1.0 + exp_ry.abs()));
        let roty_one = Sampler::new(
            &scene::parse(&mk_3d(&format!("linear3D=\"1\" post_rotate_y=\"{rot_amt}\""))).unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let exp_rx = theta.cos() * ax - theta.sin() * az;
        prop_assert!((roty_one[0] - exp_rx).abs() <= 1.0e-9 * (1.0 + exp_rx.abs()));
        prop_assert!((roty_one[1] - ay).abs() <= 1.0e-12 * (1.0 + ay.abs()));
        let rotx_rt = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "linear3D=\"1\" post_rotate_x=\"{rot_amt}\" post_rotate_x#1#=\"{}\"",
                -rot_amt
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(
            (rotx_rt[0] - ax).abs() <= 1.0e-10 * (1.0 + ax.abs())
                && (rotx_rt[1] - ay).abs() <= 1.0e-10 * (1.0 + ay.abs() + az.abs())
        );
        let roty_rt = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "linear3D=\"1\" post_rotate_y=\"{rot_amt}\" post_rotate_y#1#=\"{}\"",
                -rot_amt
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(
            (roty_rt[0] - ax).abs() <= 1.0e-10 * (1.0 + ax.abs() + az.abs())
                && (roty_rt[1] - ay).abs() <= 1.0e-10 * (1.0 + ay.abs())
        );

        // 6. `post_trig` reciprocal checks BOTH exact XY complex reciprocal AND `preserve_z` using `az`
        //    (NOT `z = 2 * az` from `linear3D="2"`), verified by rotating `z` into `y` via `post_rotate_x="1"`.
        let pt_rot = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "linear3D=\"2\" post_trig=\"{amount}\" post_trig_reciprocalpow=\"1\" post_rotate_x=\"1\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let inv_m2 = 1.0 / ((2.0 * ax).powi(2) + (2.0 * ay).powi(2));
        let exp_pt_x = amount * (2.0 * ax) * inv_m2;
        let exp_pt_z = 2.0 * az + amount * az;
        prop_assert!((pt_rot[0] - exp_pt_x).abs() <= 1.0e-10 * (1.0 + exp_pt_x.abs()));
        prop_assert!(
            (pt_rot[1] - exp_pt_z).abs() <= 1.0e-10 * (1.0 + exp_pt_z.abs()),
            "post_trig preserve_z should add amount*az (not amount*z): got={} exp={exp_pt_z}",
            pt_rot[1]
        );

        // 7. `pre_recip` checks BOTH exact XY complex reciprocal AND `preserve_z` accumulation across
        //    the pre->normal stage boundary (`y' = (amount + 1) * az`).
        let pr_rot = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "pre_recip=\"{amount}\" pre_recip_reciprocalpow=\"1\" linear3D=\"1\" post_rotate_x=\"1\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let exp_pr_x = amount * ax / (ax * ax + ay * ay);
        let exp_pr_z = amount * az + az;
        prop_assert!((pr_rot[0] - exp_pr_x).abs() <= 1.0e-10 * (1.0 + exp_pr_x.abs()));
        prop_assert!(
            (pr_rot[1] - exp_pr_z).abs() <= 1.0e-10 * (1.0 + exp_pr_z.abs()),
            "pre_recip preserve_z lost across stage boundary: got={} exp={exp_pr_z}",
            pr_rot[1]
        );

        // 8. Generalized `inversion` directional checks across shape 0 (Circle + imode=1), shape 1
        //    (Ellipse), and shape 3 (RegularPolygon).
        let r2 = ax * ax + ay * ay;
        let r_in = r2.sqrt();
        let inv_std = Sampler::new(
            &scene::parse(&mk_3d("inversion=\"1\" inversion_shape=\"0\" inversion_scale=\"1\""))
                .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(
            (inv_std[0] - ax / r2).abs() <= 1.0e-9 && (inv_std[1] - ay / r2).abs() <= 1.0e-9,
            "circle inversion directional mismatch: got={inv_std:?} exp=({},{})",
            ax / r2,
            ay / r2
        );
        let inv_ext = Sampler::new(
            &scene::parse(&mk_3d("inversion=\"1\" inversion_shape=\"0\" inversion_scale=\"1\" inversion_imode=\"1\""))
                .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        if r_in < 1.0 - 1.0e-6 {
            prop_assert!((inv_ext[0] - ax).abs() <= 1.0e-12 && (inv_ext[1] - ay).abs() <= 1.0e-12);
        } else if r_in > 1.0 + 1.0e-6 {
            prop_assert!((inv_ext[0] - inv_std[0]).abs() <= 1.0e-12 && (inv_ext[1] - inv_std[1]).abs() <= 1.0e-12);
        }
        // Shape 1 (Ellipse a=1.5, b=0.8): r_curve = (a*b) / sqrt((b*cos t)^2 + (a*sin t)^2).
        let inv_ell = Sampler::new(
            &scene::parse(&mk_3d("inversion=\"1\" inversion_shape=\"1\" inversion_a=\"1.5\" inversion_b=\"0.8\""))
                .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let t_ang = ay.atan2(ax);
        let r_ell = (1.5 * 0.8) / ((0.8 * t_ang.cos()).powi(2) + (1.5 * t_ang.sin()).powi(2)).sqrt();
        let ell_ratio = (r_ell * r_ell) / r2;
        prop_assert!(
            (inv_ell[0] - ell_ratio * ax).abs() <= 1.0e-8 * (1.0 + (ell_ratio * ax).abs())
                && (inv_ell[1] - ell_ratio * ay).abs() <= 1.0e-8 * (1.0 + (ell_ratio * ay).abs()),
            "ellipse inversion mismatch: got={inv_ell:?}"
        );
        // Shape 3 (RegularPolygon n=5): r_curve = cos(pi/5) / cos(|t| % (2pi/5) - pi/5).
        let inv_poly = Sampler::new(
            &scene::parse(&mk_3d("inversion=\"1\" inversion_shape=\"3\" inversion_a=\"5\""))
                .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let theta_p = (t_ang % std::f64::consts::TAU).abs();
        let r_poly = (std::f64::consts::PI / 5.0).cos()
            / (theta_p % (std::f64::consts::TAU / 5.0) - std::f64::consts::PI / 5.0).cos();
        let poly_ratio = (r_poly * r_poly) / r2;
        prop_assert!(
            (inv_poly[0] - poly_ratio * ax).abs() <= 1.0e-8 * (1.0 + (poly_ratio * ax).abs())
                && (inv_poly[1] - poly_ratio * ay).abs() <= 1.0e-8 * (1.0 + (poly_ratio * ay).abs()),
            "polygon inversion mismatch: got={inv_poly:?}"
        );
    }
}

fn encode_png_bytes(
    width: u32,
    height: u32,
    color_type: png::ColorType,
    bit_depth: png::BitDepth,
    trns: Option<&[u8]>,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color_type);
        encoder.set_depth(bit_depth);
        if let Some(trns_bytes) = trns {
            encoder.set_trns(trns_bytes.to_vec());
        }
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(data).expect("png data");
        writer.finish().expect("png finish");
    }
    out
}

fn ref_saturate(rgb: [u8; 3], adjustment: f64) -> [u8; 3] {
    if adjustment == 0.0 {
        return rgb;
    }
    let [red, green, blue] = rgb.map(|c| f64::from(c) / 255.0);
    let max = red.max(green.max(blue));
    let min = red.min(green.min(blue));
    let light = (min + max) / 2.0;
    let delta = max - min;
    let (hue, sat) = if delta == 0.0 {
        (1.0, 0.0)
    } else {
        let sat = delta
            / if light <= 0.5 {
                min + max
            } else {
                2.0 - max - min
            };
        let raw_hue = if red == max {
            if green == min {
                5.0 + (max - blue) / delta
            } else {
                1.0 - (max - green) / delta
            }
        } else if green == max {
            if blue == min {
                1.0 + (max - red) / delta
            } else {
                3.0 - (max - blue) / delta
            }
        } else if red == min {
            3.0 + (max - green) / delta
        } else {
            5.0 - (max - red) / delta
        };
        (raw_hue / 6.0, sat)
    };
    let sat = (sat + adjustment).clamp(0.0, 1.0);
    let v = if light <= 0.5 {
        light * (1.0 + sat)
    } else {
        light + sat - light * sat
    };
    if v <= 0.0 {
        return [0; 3];
    }
    let h = hue.clamp(0.0, 1.0) * 6.0;
    let sector = h as u8;
    let frac = h - f64::from(sector);
    let y = 2.0 * light - v;
    let x = y + (v - y) * frac;
    let z = v - (v - y) * frac;
    match sector {
        1 => [z, v, y],
        2 => [y, v, x],
        3 => [y, z, v],
        4 => [x, y, v],
        5 => [v, y, z],
        _ => [v, x, y],
    }
    .map(|ch| (ch * 255.0 + 0.5) as u8)
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn backdrop_png_decoding_premultiplication_and_bilinear_sampling_match_spec(
        width in 2usize..=5usize,
        height in 2usize..=5usize,
        rgba in any::<bool>(),
        seed in any::<u8>(),
        alpha_choice in prop_oneof![Just(0u8), Just(1u8), Just(127u8), Just(128u8), Just(254u8), Just(255u8), 2u8..=253u8],
    ) {
        let mut expected_rgb = vec![[0u8; 3]; width * height];
        let bpp = if rgba { 4 } else { 3 };
        let mut raw = Vec::with_capacity(width * height * bpp);
        for (i, dst) in expected_rgb.iter_mut().enumerate() {
            let r = seed.wrapping_add((i * 37) as u8);
            let g = seed.wrapping_add((i * 73 + 19) as u8);
            let b = seed.wrapping_add((i * 113 + 7) as u8);
            raw.extend_from_slice(&[r, g, b]);
            if rgba {
                let a = if i % 2 == 0 { alpha_choice } else { ((i * 53 + 17) & 0xff) as u8 };
                raw.push(a);
                let alpha = u32::from(a);
                let recip = ((255_u32 << 24) + alpha / 2).checked_div(alpha).unwrap_or(0);
                *dst = [r, g, b].map(|ch| {
                    let premul = (u32::from(ch) * alpha + 127) / 255;
                    ((premul * recip + (1 << 23)) >> 24) as u8
                });
            } else {
                *dst = [r, g, b];
            }
        }
        let encoded = encode_png_bytes(
            width as u32,
            height as u32,
            if rgba { png::ColorType::Rgba } else { png::ColorType::Rgb },
            png::BitDepth::Eight,
            None,
            &raw,
        );
        let backdrop = crate::BackdropImage::read_png(std::io::Cursor::new(encoded)).unwrap();

        // Exact same-size sampling and out-of-bounds zero fallback.
        for y in 0..height {
            for x in 0..width {
                prop_assert_eq!(backdrop.sample(x, y, width, height), expected_rgb[y * width + x]);
            }
        }
        prop_assert_eq!(backdrop.sample(width, 0, width, height), [0; 3]);
        prop_assert_eq!(backdrop.sample(0, height, width, height), [0; 3]);

        // Bilinear endpoint-mapped resampling into strictly larger non-square target.
        let (out_w, out_h) = (width * 2 + 1, height * 2 + 1);
        let pixel = |px: usize, py: usize| -> [u8; 3] {
            if px >= width || py >= height { [0; 3] } else { expected_rgb[py * width + px] }
        };
        for oy in 0..out_h {
            for ox in 0..out_w {
                let sx = ox as f64 * (width - 1) as f64 / (out_w - 1) as f64;
                let sy = oy as f64 * (height - 1) as f64 / (out_h - 1) as f64;
                let (ix, iy) = (sx as usize, sy as usize);
                let (tx, ty) = (sx.fract(), sy.fract());
                let (ul, ur, ll, lr) = (
                    pixel(ix, iy),
                    pixel(ix + 1, iy),
                    pixel(ix, iy + 1),
                    pixel(ix + 1, iy + 1),
                );
                let exp: [u8; 3] = std::array::from_fn(|c| {
                    let top = f64::from(ul[c]) + (f64::from(ur[c]) - f64::from(ul[c])) * tx;
                    let bot = f64::from(ll[c]) + (f64::from(lr[c]) - f64::from(ll[c])) * tx;
                    (top + (bot - top) * ty + 0.5) as u8
                });
                prop_assert_eq!(backdrop.sample(ox, oy, out_w, out_h), exp);
            }
        }
    }

    #[test]
    fn camera_matrix_is_orthonormal_proper_rotation_and_matches_euler_formula(
        pitch in -180.0_f64..=180.0_f64,
        yaw in -180.0_f64..=180.0_f64,
        roll in -180.0_f64..=180.0_f64,
        bank in -180.0_f64..=180.0_f64,
    ) {
        let m = crate::camera_matrix::matrix(pitch, yaw, roll, bank);
        let [sp, sy, sr, sb] = [pitch, -yaw, roll, bank].map(|v| v.to_radians().sin());
        let [cp, cy, cr, cb] = [pitch, -yaw, roll, bank].map(|v| v.to_radians().cos());
        let a = sp * sb * sr - cb * cr;
        let b = cr * sp * sb + cb * sr;
        let expected = [
            [-cp * sr * sy - a * cy, -cp * cy * sr + a * sy, cb * sp * sr + cr * sb],
            [cp * cr * sy + b * cy, cp * cr * cy - b * sy, -cb * cr * sp + sb * sr],
            [-cp * cy * sb + sp * sy, cp * sb * sy + cy * sp, cp * cb],
        ];
        for r in 0..3 {
            for c in 0..3 {
                prop_assert!((m[r][c] - expected[r][c]).abs() <= 1.0e-11);
                let dot: f64 = (0..3).map(|k| m[r][k] * m[c][k]).sum();
                let want = if r == c { 1.0 } else { 0.0 };
                prop_assert!((dot - want).abs() <= 1.0e-11);
            }
        }
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        prop_assert!((det - 1.0).abs() <= 1.0e-11);
    }

    #[test]
    fn saturation_matches_independent_hsl_model_across_all_sectors(
        hi in 160u8..=255u8,
        mid in 80u8..=159u8,
        lo in 0u8..=79u8,
        sector in 0u8..6u8,
        adj in -1.2_f64..=1.2_f64,
        shift_high in any::<bool>(),
    ) {
        let base = match sector {
            0 => [hi, mid, lo],
            1 => [hi, lo, mid],
            2 => [mid, hi, lo],
            3 => [lo, hi, mid],
            4 => [lo, mid, hi],
            _ => [mid, lo, hi],
        };
        let rgb = if shift_high {
            base.map(|v| v.saturating_add(64).max(128))
        } else {
            base.map(|v| v / 2)
        };
        prop_assert_eq!(saturate(rgb, adj), ref_saturate(rgb, adj));
    }

    #[test]
    fn solid_camera_projection_matches_perspective_translation_and_quintic_fade(
        pitch in -60.0_f64..=60.0_f64,
        yaw in -60.0_f64..=60.0_f64,
        persp in 0.05_f64..=0.4_f64,
        tx in -0.5_f64..=0.5_f64,
        ty in -0.5_f64..=0.5_f64,
        tz in -0.4_f64..=0.8_f64,
        area in 0.2_f64..=1.5_f64,
        t in 0.1_f64..=0.9_f64,
        pt_z in -0.4_f64..=0.4_f64,
    ) {
        let border = 4usize;
        let ppu = 20.0;
        let image = [100usize, 80usize];
        let raster = [120usize, 96usize];
        let center = [0.25, -0.15];
        let view = View::new(
            Camera {
                orientation: [pitch, yaw, 15.0, -10.0],
                perspective: persp,
                position: [tx, ty, tz],
                #[cfg(all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64"))]
                focus: Some(Focus::New { center: [0.0, 0.0, 0.0], area }),
            },
            image,
            raster,
            border,
            ppu,
            center,
        );
        let m = crate::camera_matrix::matrix(pitch, yaw, 15.0, -10.0);
        let world = [0.1, -0.05, pt_z];
        let [cx0, cy0, cz0] = m.map(|[a, b, c]| a * world[0] + b * world[1] + c * world[2]);
        let (cx, cy, cz) = (cx0 + tx, cy0 + ty, cz0 + tz);
        let zr = 1.0 - persp * cz + tz;
        prop_assume!(zr >= 1e-3);
        let corner = [center[0] - image[0] as f64 / ppu / 2.0, center[1] - image[1] as f64 / ppu / 2.0];
        let border_units = border as f64 / ppu;
        let origin = [corner[0] - border_units, corner[1] - border_units];
        let span = [image[0] as f64 / ppu + 2.0 * border_units, image[1] as f64 / ppu + 2.0 * border_units];
        let scale = [raster[0] as f64 / span[0], raster[1] as f64 / span[1]];
        let sx = cx / zr - origin[0];
        let sy = cy / zr - origin[1];
        prop_assume!(sx >= 0.0 && sx <= span[0] && sy >= 0.0 && sy <= span[1]);

        let got = view.project(world).expect("inside view");
        prop_assert!((got[0] - sx * scale[0]).abs() <= 1.0e-10);
        prop_assert!((got[1] - sy * scale[1]).abs() <= 1.0e-10);
        prop_assert!((got[2] - cz * scale[0]).abs() <= 1.0e-10);

        // Exact quintic smoothstep check inside Focus::New transition band.
        let fade_view = View::new(
            Camera {
                orientation: [0.0; 4],
                perspective: 0.0,
                position: [0.0; 3],
                #[cfg(all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64"))]
                focus: Some(Focus::New { center: [0.0; 3], area }),
            },
            [100, 100],
            [100, 100],
            0,
            10.0,
            [0.0, 0.0],
        );
        let fade = area / 2.25;
        let near = area - fade;
        let dist = near + t * fade;
        let got_fade = fade_view.project([0.0, 0.0, dist]).expect("in fade band");
        #[cfg(all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64"))]
        {
            let expected_dist = t * t * t * (t * (t * 6.0 - 15.0) + 10.0) * dist;
            prop_assert!((got_fade[3] - expected_dist).abs() <= 1.0e-11);
        }
        #[cfg(not(all(any(target_os = "linux", target_os = "windows"), target_arch = "x86_64")))]
        prop_assert_eq!(got_fade[3], 0.0);
    }

    #[test]
    fn solid_geometry_tracks_depth_winner_and_sixteen_pair_normals(
        a in -0.5_f64..=0.5_f64,
        b in -0.5_f64..=0.5_f64,
        c in -0.5_f64..=0.5_f64,
        d in -1.0_f64..=1.0_f64,
        e in -1.0_f64..=1.0_f64,
        mask in 0u8..=255u8,
    ) {
        use crate::solid_geometry::SolidGeometry;

        let mut geo = SolidGeometry::new(3, 3);
        prop_assert_eq!(geo.depth_at(1, 1), None);
        prop_assert_eq!(geo.normal_at(1, 1), None);

        // Plot f32-narrowed tie-break: equal f32 depth retains first origin.
        prop_assert!(geo.plot(0, 0, 1.0, [0.0, 0.0, 1.0]));
        prop_assert!(!geo.plot(0, 0, 1.0 + 1e-12, [9.0, 9.0, 9.0]));
        prop_assert!(!geo.plot(0, 0, 0.5, [8.0, 8.0, 8.0]));
        prop_assert_eq!(geo.depth_at(0, 0), Some(1.0_f32));
        prop_assert!(geo.plot(0, 0, 1.5, [1.0, 1.0, 1.5]));
        prop_assert_eq!(geo.depth_at(0, 0), Some(1.5_f32));

        // Populate 3x3 grid with non-planar surface and verify all 16 neighbor pairs.
        let mut grid = SolidGeometry::new(3, 3);
        let mut origins = [[None::<[f64; 3]>; 3]; 3];
        let surface = |x: usize, y: usize| {
            let (fx, fy) = (x as f64 - 1.0, y as f64 - 1.0);
            [fx, fy, a * fx * fx + b * fy * fy + c * fx * fy + d * fx + e * fy]
        };
        let center_o = surface(1, 1);
        grid.plot(1, 1, center_o[2], center_o);
        origins[1][1] = Some(center_o.map(|v| f64::from(v as f32)));
        let neighbors = [
            (0usize, 1usize), (1, 0), (2, 1), (1, 2),
            (0, 0), (2, 0), (2, 2), (0, 2),
        ];
        for (bit, &(nx, ny)) in neighbors.iter().enumerate() {
            if (mask & (1 << bit)) != 0 {
                let p = surface(nx, ny);
                grid.plot(nx, ny, p[2], p);
                origins[ny][nx] = Some(p.map(|v| f64::from(v as f32)));
            }
        }
        let pairs: [[(isize, isize); 2]; 16] = [
            [(0, 1), (1, 0)], [(1, 0), (0, -1)], [(0, -1), (-1, 0)], [(-1, 0), (0, 1)],
            [(-1, 1), (1, 1)], [(1, 1), (1, -1)], [(1, -1), (-1, -1)], [(-1, -1), (-1, 1)],
            [(0, 1), (1, 1)], [(1, 1), (1, 0)], [(1, 0), (1, -1)], [(1, -1), (0, -1)],
            [(0, -1), (-1, -1)], [(-1, -1), (-1, 0)], [(-1, 0), (-1, 1)], [(-1, 1), (0, 1)],
        ];
        let c3 = origins[1][1].unwrap();
        let diff = |(dx, dy): (isize, isize)| -> Option<[f64; 3]> {
            let p = origins[(1 + dy) as usize][(1 + dx) as usize]?;
            Some(std::array::from_fn(|i| c3[i] - p[i]))
        };
        let (mut nx, mut ny, mut nz, mut count) = (0.0, 0.0, 0.0, 0);
        for [pa, pb] in pairs {
            if let (Some(va), Some(vb)) = (diff(pa), diff(pb)) {
                nx += va[1] * vb[2] - va[2] * vb[1];
                ny += va[2] * vb[0] - va[0] * vb[2];
                nz += va[0] * vb[1] - va[1] * vb[0];
                count += 1;
                if count == 8 { break; }
            }
        }
        let r = (nx * nx + ny * ny + nz * nz).sqrt();
        let expected = if r > 1e-8 {
            Some([(nx / r) as f32, (ny / r) as f32, (nz / r) as f32])
        } else {
            None
        };
        match (grid.normal_at(1, 1), expected) {
            (None, None) => {}
            (Some(got), Some(exp)) => {
                for i in 0..3 {
                    prop_assert!((got[i] - exp[i]).abs() <= 1.0e-5, "got={got:?} exp={exp:?}");
                }
            }
            (got, exp) => prop_assert!(false, "normal mismatch got={got:?} exp={exp:?}"),
        }
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// PR 1 (`falloff2`/`falloff3`) algebraic, distance-norm, invert, origin, and guard invariants.
    #[test]
    fn o4_pr1_falloff2_and_falloff3_algebraic_and_guard_invariants(
        ax in prop_oneof![-2.5_f64..-0.3_f64, 0.3_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.3_f64, 0.3_f64..=2.5_f64],
        az in prop_oneof![-2.0_f64..-0.2_f64, 0.2_f64..=2.0_f64],
        amount in 0.25_f64..=1.75_f64,
        scatter in 0.5_f64..=2.5_f64,
    ) {
        let pal = "808080".repeat(256);
        let mk_3d = |attrs: &str, x: f64, y: f64, z: f64| {
            format!(
                "<flame name=\"f\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" preserve_z=\"1\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {attrs} coefs=\"0 0 0 0 {x} {y}\" yzCoefs=\"1 0 0 0 0 {z}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };
        let r_in = (ax * ax + ay * ay + az * az).sqrt();

        // 1. falloff2 (type=0 and type=2): inside mindist (d <= mindist, invert=0),
        //    perturbation is identically zero -> output equals exact amount * (ax, ay).
        let big_mindist = r_in + 0.5;
        for kind in [0, 2] {
            let sc = scene::parse(&mk_3d(
                &format!(
                    "falloff2=\"{amount}\" falloff2_scatter=\"{scatter}\" falloff2_mindist=\"{big_mindist}\" \
                     falloff2_mul_x=\"1\" falloff2_mul_y=\"1\" falloff2_mul_z=\"1\" falloff2_invert=\"0\" falloff2_type=\"{kind}\""
                ),
                ax,
                ay,
                az,
            ))
            .unwrap();
            let pt = Sampler::new(&sc, 64, 64).step().point;
            prop_assert!((pt[0] - amount * ax).abs() <= 1.0e-11 * (1.0 + (amount * ax).abs()));
            prop_assert!((pt[1] - amount * ay).abs() <= 1.0e-11 * (1.0 + (amount * ay).abs()));
        }

        // 2. falloff2 (type=0): outside mindist with mul_x=1, mul_y=0, mul_z=0:
        //    y stays exact amount * ay while x shifts strictly in [amount*ax, amount*(ax + d)].
        let sc_out = scene::parse(&mk_3d(
            &format!(
                "falloff2=\"{amount}\" falloff2_scatter=\"{scatter}\" falloff2_mindist=\"0.05\" \
                 falloff2_mul_x=\"1\" falloff2_mul_y=\"0\" falloff2_mul_z=\"0\" falloff2_invert=\"0\" falloff2_type=\"0\""
            ),
            ax,
            ay,
            az,
        ))
        .unwrap();
        let d_rmax = (r_in - 0.05) * (0.04 * scatter);
        let mut sampler_out = Sampler::new(&sc_out, 64, 64);
        let mut saw_x_shift = false;
        for _ in 0..4 {
            let pt = sampler_out.step().point;
            prop_assert!((pt[1] - amount * ay).abs() <= 1.0e-11 * (1.0 + (amount * ay).abs()));
            let lo = amount * ax - 1.0e-9;
            let hi = amount * (ax + d_rmax) + 1.0e-9;
            prop_assert!(pt[0] >= lo && pt[0] <= hi, "falloff2 x out of bounds: got={} range=[{lo},{hi}]", pt[0]);
            if (pt[0] - amount * ax).abs() > 1.0e-7 {
                saw_x_shift = true;
            }
        }
        prop_assert!(saw_x_shift, "falloff2 outside mindist never perturbed X");

        // 2b. falloff2 type=2 (spherical radial blur) differs from type=0 (positive-octant linear)
        //     outside mindist and stays within spherical radius amount * d_rmax of amount * (ax, ay).
        let sc_t0 = scene::parse(&mk_3d(
            &format!(
                "falloff2=\"{amount}\" falloff2_scatter=\"{scatter}\" falloff2_mindist=\"0.05\" \
                 falloff2_mul_x=\"1\" falloff2_mul_y=\"1\" falloff2_mul_z=\"1\" falloff2_invert=\"0\" falloff2_type=\"0\""
            ),
            ax,
            ay,
            az,
        ))
        .unwrap();
        let sc_t2 = scene::parse(&mk_3d(
            &format!(
                "falloff2=\"{amount}\" falloff2_scatter=\"{scatter}\" falloff2_mindist=\"0.05\" \
                 falloff2_mul_x=\"1\" falloff2_mul_y=\"1\" falloff2_mul_z=\"1\" falloff2_invert=\"0\" falloff2_type=\"2\""
            ),
            ax,
            ay,
            az,
        ))
        .unwrap();
        let mut s_t0 = Sampler::new(&sc_t0, 64, 64);
        let mut s_t2 = Sampler::new(&sc_t2, 64, 64);
        let mut t2_differs = false;
        for _ in 0..4 {
            let p0 = s_t0.step().point;
            let p2 = s_t2.step().point;
            let dist2 = (p2[0] - amount * ax).hypot(p2[1] - amount * ay);
            prop_assert!(
                dist2 <= amount * d_rmax + 1.0e-8,
                "falloff2 type=2 exceeded radial bound: dist={dist2} bound={}",
                amount * d_rmax
            );
            if (p2[0] - p0[0]).abs() > 1.0e-9 || (p2[1] - p0[1]).abs() > 1.0e-9 {
                t2_differs = true;
            }
        }
        prop_assert!(t2_differs, "falloff2 type=2 collapsed to type=0");

        // 3. falloff2 invert="1": far point (r = 2.0 > 1.0) clamps 1 - r -> 0 -> exact linear scaling.
        let sc_inv = scene::parse(&mk_3d(
            &format!(
                "falloff2=\"{amount}\" falloff2_scatter=\"{scatter}\" falloff2_mindist=\"0\" \
                 falloff2_mul_x=\"1\" falloff2_mul_y=\"1\" falloff2_invert=\"1\" falloff2_type=\"0\""
            ),
            2.0,
            0.5,
            0.0,
        ))
        .unwrap();
        let inv_pt = Sampler::new(&sc_inv, 64, 64).step().point;
        prop_assert!((inv_pt[0] - amount * 2.0).abs() <= 1.0e-11);
        prop_assert!((inv_pt[1] - amount * 0.5).abs() <= 1.0e-11);

        // 4. falloff3 blur_shape=1 (L_inf cube norm) vs blur_shape=0 (L2 sphere norm):
        //    at (0.8, 0.8, 0), L_inf = 0.8 < 0.95 < L2 = 1.1314; cube is unperturbed while sphere perturbs.
        let sc_cube = scene::parse(&mk_3d(
            &format!(
                "falloff3=\"{amount}\" falloff3_blur_type=\"0\" falloff3_blur_shape=\"1\" \
                 falloff3_min_distance=\"0.95\" falloff3_mul_x=\"1\" falloff3_mul_y=\"1\" falloff3_blur_strength=\"{scatter}\""
            ),
            0.8,
            0.8,
            0.0,
        ))
        .unwrap();
        let cube_pt = Sampler::new(&sc_cube, 64, 64).step().point;
        prop_assert!((cube_pt[0] - amount * 0.8).abs() <= 1.0e-11);
        prop_assert!((cube_pt[1] - amount * 0.8).abs() <= 1.0e-11);

        let sc_sphere = scene::parse(&mk_3d(
            &format!(
                "falloff3=\"{amount}\" falloff3_blur_type=\"0\" falloff3_blur_shape=\"0\" \
                 falloff3_min_distance=\"0.95\" falloff3_mul_x=\"1\" falloff3_mul_y=\"1\" falloff3_blur_strength=\"{scatter}\""
            ),
            0.8,
            0.8,
            0.0,
        ))
        .unwrap();
        let mut s_sphere = Sampler::new(&sc_sphere, 64, 64);
        let mut sphere_perturbed = false;
        for _ in 0..4 {
            let p = s_sphere.step().point;
            if (p[0] - amount * 0.8).abs() > 1.0e-6 || (p[1] - amount * 0.8).abs() > 1.0e-6 {
                sphere_perturbed = true;
            }
        }
        prop_assert!(sphere_perturbed, "falloff3 sphere norm must perturb (0.8, 0.8, 0) outside mindist=0.95");

        // 5. falloff3 radial (blur_type=1) at exact origin (0, 0, 0) stays finite [0, 0] (no 0/0 NaN).
        let sc_orig = scene::parse(&mk_3d(
            "falloff3=\"1\" falloff3_blur_type=\"1\" falloff3_min_distance=\"0\" falloff3_blur_strength=\"1\"",
            0.0,
            0.0,
            0.0,
        ))
        .unwrap();
        let orig_pt = Sampler::new(&sc_orig, 64, 64).step().point;
        prop_assert_eq!(orig_pt, [0.0, 0.0]);

        // 6. Fail-closed guards for unsupported falloff2/falloff3 priority and non-canonical solid quoting.
        let solid_ok = format!(
            "<flame name=\"s\" version=\"JWildfire 9.20\" sld_render_enabled=\"1\" sld_render_shadow_type=\"OFF\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
             <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" falloff2=\"1\" falloff2_scatter=\"1\" coefs=\"1 0 0 1 0 0\"/>\n  \
             <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
        );
        prop_assert!(solid_still::prepare(&solid_ok, StillContract::LINUX_CORPUS).is_ok());
        prop_assert!(solid_still::prepare(
            &solid_ok.replace("falloff2_scatter=\"1\"", "falloff2_scatter='1'"),
            StillContract::LINUX_CORPUS,
        )
        .is_err());
        prop_assert!(scene::parse(&mk_3d("falloff2=\"1\" falloff2_fx_priority=\"2\"", ax, ay, az)).is_err());
    }

    /// PR 2 (`plane_wf`, `grid3d_wf`, `synth`, `twoface`, `loonie2`) analytical, geometry, and guard invariants.
    #[test]
    fn o4_pr2_procedural_3d_and_wave_cluster_invariants(
        ax in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        az in prop_oneof![-2.0_f64..-0.25_f64, 0.25_f64..=2.0_f64],
        amount in 0.3_f64..=1.8_f64,
        pos in -2.0_f64..=2.0_f64,
        plane_size in 0.5_f64..=4.0_f64,
        synth_a in 0.25_f64..=2.0_f64,
    ) {
        let pal = "808080".repeat(256);
        let mk_3d = |attrs: &str| {
            format!(
                "<flame name=\"p2\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" preserve_z=\"1\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {attrs} coefs=\"0 0 0 0 {ax} {ay}\" yzCoefs=\"1 0 0 0 0 {az}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };

        // 1. plane_wf: axis=1 fixes X == amount*position with |Y| <= 0.5*amount*size;
        //    axis=2 fixes Y == amount*position with |X| <= 0.5*amount*size;
        //    axis=0 fixes Z == amount*position (verified via post_rotate_x="1" mapping Z -> Y).
        let half = 0.5 * amount * plane_size + 1.0e-9;
        let p_ax1 = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "plane_wf=\"{amount}\" plane_wf_axis=\"1\" plane_wf_position=\"{pos}\" plane_wf_size=\"{plane_size}\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!((p_ax1[0] - amount * pos).abs() <= 1.0e-11 * (1.0 + (amount * pos).abs()));
        prop_assert!(p_ax1[1].abs() <= half);

        let p_ax2 = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "plane_wf=\"{amount}\" plane_wf_axis=\"2\" plane_wf_position=\"{pos}\" plane_wf_size=\"{plane_size}\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(p_ax2[0].abs() <= half);
        prop_assert!((p_ax2[1] - amount * pos).abs() <= 1.0e-11 * (1.0 + (amount * pos).abs()));

        let p_ax0 = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "plane_wf=\"{amount}\" plane_wf_axis=\"0\" plane_wf_position=\"{pos}\" plane_wf_size=\"{plane_size}\" post_rotate_x=\"1\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert!(p_ax0[0].abs() <= half);
        prop_assert!((p_ax0[1] - amount * pos).abs() <= 1.0e-11 * (1.0 + (amount * pos).abs()));

        // 2. grid3d_wf (do_rotate=0, spacing=1, size=0.5, spreads=0): output stays inside cube cell
        //    [cxn*size - 0.25, cxn*size + 0.25] along X and Y (scaled by amount=1).
        let gsize = 0.5_f64;
        let sc_grid = scene::parse(&mk_3d(
            "grid3d_wf=\"1\" grid3d_wf_size=\"0.5\" grid3d_wf_spacing=\"1\" grid3d_wf_alpha=\"0\" grid3d_wf_beta=\"0\" grid3d_wf_gamma=\"0\" \
             grid3d_wf_size_spread=\"0\" grid3d_wf_alpha_spread=\"0\" grid3d_wf_beta_spread=\"0\" grid3d_wf_gamma_spread=\"0\"",
        ))
        .unwrap();
        let gp = Sampler::new(&sc_grid, 64, 64).step().point;
        let cx = f64::from((ax / gsize) as i32) * gsize;
        let cy = f64::from((ay / gsize) as i32) * gsize;
        prop_assert!((gp[0] - cx).abs() <= 0.25 + 1.0e-9, "grid3d_wf x outside cell: got={} cx={cx}", gp[0]);
        prop_assert!((gp[1] - cy).abs() <= 0.25 + 1.0e-9, "grid3d_wf y outside cell: got={} cy={cy}", gp[1]);

        // 3. synth (mode=5 radial, smooth=0, mix=1, zero waves): reduces strictly to amount * synth_a * (ax, ay).
        let sc_synth = scene::parse(&mk_3d(&format!(
            "synth=\"{amount}\" synth_mode=\"5\" synth_smooth=\"0\" synth_mix=\"1\" synth_a=\"{synth_a}\" \
             synth_b=\"0\" synth_c=\"0\" synth_d=\"0\" synth_e=\"0\" synth_f=\"0\""
        )))
        .unwrap();
        let sp = Sampler::new(&sc_synth, 64, 64).step().point;
        let exp_sx = amount * synth_a * ax;
        let exp_sy = amount * synth_a * ay;
        prop_assert!((sp[0] - exp_sx).abs() <= 1.0e-8 * (1.0 + exp_sx.abs()));
        prop_assert!((sp[1] - exp_sy).abs() <= 1.0e-8 * (1.0 + exp_sy.abs()));

        // 4. twoface: exact branch split on ax > 0 (circle inversion ax/r^2, ay/r^2) vs ax <= 0 (linear).
        let tf_pt = Sampler::new(
            &scene::parse(&mk_3d(&format!("twoface=\"{amount}\""))).unwrap(),
            64,
            64,
        )
        .step()
        .point;
        if ax > 0.0 {
            let r2 = ax * ax + ay * ay;
            let ex = amount * ax / r2;
            let ey = amount * ay / r2;
            prop_assert!((tf_pt[0] - ex).abs() <= 1.0e-10 * (1.0 + ex.abs()));
            prop_assert!((tf_pt[1] - ey).abs() <= 1.0e-10 * (1.0 + ey.abs()));
        } else {
            prop_assert!((tf_pt[0] - amount * ax).abs() <= 1.0e-11 * (1.0 + (amount * ax).abs()));
            prop_assert!((tf_pt[1] - amount * ay).abs() <= 1.0e-11 * (1.0 + (amount * ay).abs()));
        }

        // 5. loonie2 (sides=4, star=0, circle=1 -> pure circular metric r2 = x^2 + y^2):
        //    when r^2 < amount^2, scales by amount * sqrt(amount^2 / r^2 - 1); at r^2 >= amount^2
        //    (including exact threshold (amount, 0)), scales by amount.
        let l2_pt = Sampler::new(
            &scene::parse(&mk_3d(&format!(
                "loonie2=\"{amount}\" loonie2_sides=\"4\" loonie2_star=\"0\" loonie2_circle=\"1\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let r2 = ax * ax + ay * ay;
        let sqr = amount * amount;
        if (r2 - sqr).abs() > 1.0e-6 {
            let expected_scale = if r2 < sqr {
                amount * (sqr / r2 - 1.0).sqrt()
            } else {
                amount
            };
            prop_assert!(
                (l2_pt[0] - expected_scale * ax).abs() <= 1.0e-8 * (1.0 + (expected_scale * ax).abs())
                    && (l2_pt[1] - expected_scale * ay).abs() <= 1.0e-8 * (1.0 + (expected_scale * ay).abs()),
                "loonie2 circle mismatch: got={l2_pt:?} scale={expected_scale} in=({ax},{ay})"
            );
        }
        // Exact boundary r^2 == amount^2 at (amount, 0) with pure square metric (sides=4, star=0, circle=0,
        // so cosc=1, sinc=0 and r2 == amount^2 with zero transcendental rounding): strict `<` stays linear
        // (`amount^2`), whereas mutating `<` to `<=` collapses it to 0.
        let l2_edge_xml = format!(
            "<flame name=\"e\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
             <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" loonie2=\"{amount}\" loonie2_sides=\"4\" loonie2_star=\"0\" loonie2_circle=\"0\" coefs=\"0 0 0 0 {amount} 0\"/>\n  \
             <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
        );
        let l2_edge = Sampler::new(&scene::parse(&l2_edge_xml).unwrap(), 64, 64)
            .step()
            .point;
        prop_assert!(
            (l2_edge[0] - sqr).abs() <= 1.0e-9 && l2_edge[1].abs() <= 1.0e-9,
            "loonie2 exact boundary r^2 == sqr must stay linear: got={l2_edge:?} exp=({sqr}, 0)"
        );

        // 6. Fail-closed guards for unsupported plane_wf external resources, non-finite synth, and bad priority.
        prop_assert!(scene::parse(&mk_3d("plane_wf=\"1\" plane_wf_colormap_filename=\"6162\"")).is_err());
        prop_assert!(scene::parse(&mk_3d("plane_wf=\"1\" plane_wf_displ_map_filename=\"zz\"")).is_err());
        prop_assert!(scene::parse(&mk_3d("synth=\"1\" synth_mode=\"NaN\"")).is_err());
        prop_assert!(scene::parse(&mk_3d("synth=\"1\" synth_fx_priority=\"2\"")).is_err());
    }

    /// PR 3 (`wfield_*`) determinism, zero-intensity identity, exact var-amount modulation, and fail-closed guards.
    #[test]
    fn o4_pr3_weighting_fields_and_guards_invariants(
        ax in -3.0_f64..=3.0_f64,
        ay in -3.0_f64..=3.0_f64,
        az in -3.0_f64..=3.0_f64,
        seed in -10_000_i32..=10_000_i32,
        freq in 0.1_f32..=4.0_f32,
        intensity in -5.0_f64..=5.0_f64,
    ) {
        use crate::weighting_field::{
            sample_noise, CellularDistance, CellularReturn, FractalKind, FractalParams, NoiseKind,
        };

        // 1. All procedural NoiseKind variants are finite and bit-identical across repeated calls.
        let fp = FractalParams::new(FractalKind::Fbm, 3, 0.5, 2.0);
        let kinds = [
            NoiseKind::Value,
            NoiseKind::ValueFractal(fp),
            NoiseKind::Perlin,
            NoiseKind::PerlinFractal(fp),
            NoiseKind::Simplex,
            NoiseKind::SimplexFractal(fp),
            NoiseKind::Cubic,
            NoiseKind::CubicFractal(fp),
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::Distance,
            },
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::Distance2,
            },
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::CellValue,
            },
        ];
        let inv_f = 1.0 / f64::from(freq);
        let probe_pts = [
            [0.37 * inv_f, 0.71 * inv_f, 1.13 * inv_f],
            [4.73 * inv_f, -3.41 * inv_f, 2.97 * inv_f],
            [-5.29 * inv_f, 6.31 * inv_f, -4.83 * inv_f],
        ];
        for kind in kinds {
            let a = sample_noise(kind, [ax, ay, az], seed, freq);
            let b = sample_noise(kind, [ax, ay, az], seed, freq);
            prop_assert!(a.is_finite(), "non-finite noise sample for {:?}", kind);
            prop_assert_eq!(a.to_bits(), b.to_bits(), "non-deterministic noise for {:?}", kind);
            // Kill constant-zero or constant-value noise implementations.
            let probes: Vec<f64> = probe_pts
                .iter()
                .map(|&pt| sample_noise(kind, pt, seed, freq))
                .collect();
            prop_assert!(
                probes.iter().any(|v| v.abs() > 1.0e-6),
                "noise collapsed to zero across probe points for {:?}",
                kind
            );
            prop_assert!(
                probes.windows(2).any(|w| (w[0] - w[1]).abs() > 1.0e-6),
                "noise collapsed to constant across probe points for {:?}",
                kind
            );
        }

        // 2. Through XML + Sampler: zero intensities leave linear3D bit-identical to no wfield;
        //    non-zero wfield_var_amount_intensity scales linear3D by exact (1 + wf_val * 0.1 * intensity).
        let pal = "808080".repeat(256);
        let mk_wf = |wf_attrs: &str| {
            format!(
                "<flame name=\"wf\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"10\" preserve_z=\"1\">\n  \
                 <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" {wf_attrs} linear3D=\"1\" coefs=\"0 0 0 0 {ax} {ay}\" yzCoefs=\"1 0 0 0 0 {az}\"/>\n  \
                 <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
            )
        };
        let plain = Sampler::new(&scene::parse(&mk_wf("")).unwrap(), 64, 64).step().point;
        let zero_wf = Sampler::new(
            &scene::parse(&mk_wf(&format!(
                "wfield_type=\"PERLIN_NOISE\" wfield_input=\"AFFINE\" wfield_noise_seed=\"{seed}\" \
                 wfield_noise_frequency=\"{freq}\" wfield_var_amount_intensity=\"0\" \
                 wfield_color_intensity=\"0\" wfield_jitter_intensity=\"0\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        prop_assert_eq!(plain[0].to_bits(), zero_wf[0].to_bits());
        prop_assert_eq!(plain[1].to_bits(), zero_wf[1].to_bits());

        let active_wf = Sampler::new(
            &scene::parse(&mk_wf(&format!(
                "wfield_type=\"PERLIN_NOISE\" wfield_input=\"AFFINE\" wfield_noise_seed=\"{seed}\" \
                 wfield_noise_frequency=\"{freq}\" wfield_var_amount_intensity=\"{intensity}\""
            )))
            .unwrap(),
            64,
            64,
        )
        .step()
        .point;
        let wf_val = sample_noise(NoiseKind::Perlin, [ax, ay, az], seed, freq);
        let factor = if wf_val.abs() > 1.0e-8 && intensity.abs() > 1.0e-8 {
            1.0 + wf_val * intensity
        } else {
            1.0
        };
        prop_assert!(
            (active_wf[0] - factor * ax).abs() <= 1.0e-12 * (1.0 + (factor * ax).abs())
                && (active_wf[1] - factor * ay).abs() <= 1.0e-12 * (1.0 + (factor * ay).abs()),
            "wfield var-amount modulation mismatch: got={active_wf:?} exp=({},{})",
            factor * ax,
            factor * ay
        );

        // 3. Fail-closed guards: non-portable IMAGE_MAP/COLOR_MAP, invalid octaves, NaN freq,
        //    and non-canonical solid quoting must all fail closed.
        for bad in [
            "wfield_type=\"IMAGE_MAP\"",
            "wfield_type=\"COLOR_MAP\"",
            "wfield_type=\"UNKNOWN_NOISE\"",
            "wfield_type=\"PERLIN_FRACTAL_NOISE\" wfield_fractal_noise_octaves=\"0\"",
            "wfield_type=\"PERLIN_FRACTAL_NOISE\" wfield_fractal_noise_octaves=\"17\"",
            "wfield_type=\"VALUE_NOISE\" wfield_noise_frequency=\"NaN\"",
        ] {
            prop_assert!(scene::parse(&mk_wf(bad)).is_err(), "expected rejection for {bad}");
        }
        let solid_bad = format!(
            "<flame name=\"sw\" version=\"JWildfire 9.20\" sld_render_enabled=\"1\" sld_render_shadow_type=\"OFF\" size=\"64 64\" center=\"0 0\" scale=\"10\">\n  \
             <xform weight=\"1\" color=\"0.5\" symmetry=\"0\" wfield_type='VALUE_NOISE' linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>\n  \
             <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
        );
        prop_assert!(solid_still::prepare(&solid_bad, StillContract::LINUX_CORPUS).is_err());
    }

    /// PR 4 multi-threaded invariants: `worker_seed` 16-bit non-zero bijection, associative
    /// solid geometry/shadow merges (including ties and NaN scales), and render repeatability/bounds.
    #[test]
    fn o4_pr4_multithreaded_seed_merge_and_determinism_invariants(
        base_seed in any::<i64>(),
        threads in 2usize..=6usize,
        d_a in prop_oneof![Just(-f32::MAX), -10.0_f32..=10.0_f32],
        d_b in prop_oneof![Just(-f32::MAX), -10.0_f32..=10.0_f32],
        d_c in prop_oneof![Just(-f32::MAX), -10.0_f32..=10.0_f32],
    ) {
        use crate::render::{validate_threads, worker_seed, MAX_RENDER_THREADS};
        use crate::solid_geometry::SolidGeometry;
        use std::collections::HashSet;

        // 1. worker_seed maps 0..=MAX_RENDER_THREADS bijectively onto non-zero 1..=65535 low-16-bit Marsaglia seeds.
        let mut seen = HashSet::with_capacity(MAX_RENDER_THREADS + 1);
        for idx in 0..=MAX_RENDER_THREADS {
            let s = worker_seed(base_seed, idx);
            let low16 = s & 0xffff;
            prop_assert!((1..=65_535).contains(&low16));
            prop_assert!(seen.insert(low16), "worker_seed collision at idx={idx} for base_seed={base_seed}");
        }

        // 2. validate_threads accepts 1..=MAX_RENDER_THREADS and rejects 0 and > MAX_RENDER_THREADS.
        prop_assert_eq!(validate_threads(threads).unwrap(), threads);
        prop_assert!(validate_threads(0).is_err());
        prop_assert!(validate_threads(MAX_RENDER_THREADS + 1).is_err());

        // 3. SolidGeometry::merge_pixel is strictly associative ((A (+) B) (+) C == A (+) (B (+) C)),
        //    actually picks the maximum depth winner (killing always-false merge), and keeps first winner on exact ties.
        let mk_geom = |d: f32, tag: f64| {
            let mut g = SolidGeometry::new(1, 1);
            if d > -f32::MAX {
                g.plot(0, 0, f64::from(d), [tag, tag + 1.0, tag + 2.0]);
            }
            g
        };
        let (gb, gc) = (mk_geom(d_b, 2.0), mk_geom(d_c, 3.0));
        let mut lhs = mk_geom(d_a, 1.0);
        lhs.merge_pixel(0, gb.depths()[0], gb.origins()[0]);
        lhs.merge_pixel(0, gc.depths()[0], gc.origins()[0]);
        let mut bc = mk_geom(d_b, 2.0);
        bc.merge_pixel(0, gc.depths()[0], gc.origins()[0]);
        let mut rhs = mk_geom(d_a, 1.0);
        rhs.merge_pixel(0, bc.depths()[0], bc.origins()[0]);
        prop_assert_eq!(lhs.depths()[0].to_bits(), rhs.depths()[0].to_bits());
        for k in 0..3 {
            prop_assert_eq!(lhs.origins()[0][k].to_bits(), rhs.origins()[0][k].to_bits());
        }
        let mut exp_depth = -f32::MAX;
        let mut exp_tag: Option<f32> = None;
        for (d, tag) in [(d_a, 1.0_f32), (d_b, 2.0_f32), (d_c, 3.0_f32)] {
            if d > exp_depth {
                exp_depth = d;
                exp_tag = Some(tag);
            }
        }
        prop_assert_eq!(lhs.depths()[0].to_bits(), exp_depth.to_bits());
        if let Some(tag) = exp_tag {
            prop_assert_eq!(lhs.origins()[0][0].to_bits(), tag.to_bits());
        }
        // Verify explicit first-winner tie-break on exact equal depth: A (tag 1.0) must beat B (tag 2.0).
        let tie_d = if d_a > -f32::MAX { d_a } else { 0.5_f32 };
        let mut tie_a = mk_geom(tie_d, 1.0);
        let tie_b = mk_geom(tie_d, 2.0);
        prop_assert!(!tie_a.merge_pixel(0, tie_b.depths()[0], tie_b.origins()[0]));
        prop_assert_eq!(tie_a.origins()[0][0].to_bits(), 1.0_f32.to_bits());

        // 3b. FastShadowMap::merge_ready_from merges ready shadow maps associatively for both
        //     finite-scale and extreme-coordinate (NaN-scale) maps without panicking.
        let proj = LightProjection::new(0.0, 0.0);
        let test_origin = [0.1_f32, 0.2_f32, 1.0_f32];
        let p_test = proj.project(test_origin.map(f64::from));
        let mut sm_base = FastShadowMap::new(64, 1.0, 0.01, 0.8);
        let mut sm_nan = FastShadowMap::new(64, 1.0, 0.01, 0.8);
        for i in 0..=40_960usize {
            let t = (i as f64) * 1.0e-4;
            sm_base.plot([p_test[0] + t - 2.0, p_test[1] + 2.0 - t, p_test[2]]);
            sm_nan.plot([1.0e100, 1.0e100, 1.0e100]);
        }
        prop_assert!(sm_base.is_ready() && sm_nan.is_ready());
        let mut m1 = sm_base.clone_empty_ready().unwrap();
        let mut m2 = sm_base.clone_empty_ready().unwrap();
        m1.plot([p_test[0], p_test[1], p_test[2] - 0.5]);
        m2.plot([p_test[0], p_test[1], p_test[2] + 0.5]);
        prop_assert_eq!(m1.visibility(&proj, test_origin).to_bits(), 1.0_f64.to_bits());
        let mut m12 = m1.clone_empty_ready().unwrap();
        m12.merge_ready_from(&m1);
        m12.merge_ready_from(&m2);
        let mut m21 = m1.clone_empty_ready().unwrap();
        m21.merge_ready_from(&m2);
        m21.merge_ready_from(&m1);
        prop_assert_eq!(
            m12.visibility(&proj, test_origin).to_bits(),
            m21.visibility(&proj, test_origin).to_bits()
        );
        // Closer occluder (z = p_test[2] + 0.5 from m2) must shadow test_origin (kills no-op shadow merge).
        prop_assert!(m12.visibility(&proj, test_origin) < 1.0);
        let mut nan_dst = sm_nan.clone_empty_ready().unwrap();
        nan_dst.merge_ready_from(&sm_nan);

        // 4. Ordinary render_threads(threads) repeats byte-for-byte identically for arbitrary seed & threads,
        //    and threads == 1 matches single-thread render() bit-for-bit.
        let xml = include_str!("../../../fixtures/translation-only.flame");
        let sc = scene::parse(xml).unwrap();
        let still = RenderRequest::from_scene(&sc, 16, 12, 5, base_seed)
            .resolve(&sc)
            .unwrap();
        let r_a = still.render_threads(threads).unwrap();
        let r_b = still.render_threads(threads).unwrap();
        prop_assert_eq!(r_a, r_b);
        let r_single = still.render().unwrap();
        let r_t1 = still.render_threads(1).unwrap();
        prop_assert_eq!(r_single, r_t1);
        prop_assert_eq!(
            still.render_cancellable_threads(threads, &|| true).unwrap_err(),
            "render cancelled"
        );
    }
}

#[test]
fn backdrop_read_png_rejects_invalid_dimensions_and_formats() {
    for bad in [
        encode_png_bytes(
            1,
            2,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            None,
            &[0; 6],
        ),
        encode_png_bytes(
            2,
            1,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            None,
            &[0; 6],
        ),
        encode_png_bytes(
            2,
            2,
            png::ColorType::Grayscale,
            png::BitDepth::Eight,
            None,
            &[0; 4],
        ),
        encode_png_bytes(
            2,
            2,
            png::ColorType::Rgb,
            png::BitDepth::Sixteen,
            None,
            &[0; 24],
        ),
        encode_png_bytes(
            2,
            2,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            Some(&[0, 0, 0, 0, 0, 0]),
            &[0; 12],
        ),
    ] {
        assert!(crate::BackdropImage::read_png(std::io::Cursor::new(bad)).is_err());
    }
}

#[test]
fn solid_geometry_normal_exercises_cardinal_and_diagonal_minus_one_pairs() {
    use crate::solid_geometry::SolidGeometry;

    // Pair index 2: [(0, -1), (-1, 0)] — only (1, 0) and (0, 1) present around (1, 1).
    let mut g1 = SolidGeometry::new(3, 3);
    g1.plot(1, 1, 0.0, [0.0, 0.0, 0.0]);
    g1.plot(1, 0, 0.0, [0.0, -1.0, 0.5]);
    g1.plot(0, 1, 0.0, [-1.0, 0.0, -0.25]);
    let n1 = g1.normal_at(1, 1).expect("pair [(0,-1),(-1,0)] normal");
    let raw1: [f64; 3] = [
        1.0 * 0.25 - (-0.5) * 0.0,
        (-0.5) * 1.0 - 0.0 * 0.25,
        0.0 * 0.0 - 1.0 * 1.0,
    ];
    let r1 = (raw1[0] * raw1[0] + raw1[1] * raw1[1] + raw1[2] * raw1[2]).sqrt();
    for i in 0..3 {
        assert!((n1[i] - (raw1[i] / r1) as f32).abs() <= 1.0e-6);
    }

    // Pair index 12: [(0, -1), (-1, -1)] — only (1, 0) and (0, 0) present around (1, 1).
    let mut g2 = SolidGeometry::new(3, 3);
    g2.plot(1, 1, 0.0, [0.0, 0.0, 0.0]);
    g2.plot(1, 0, 0.0, [0.0, -1.0, 0.3]);
    g2.plot(0, 0, 0.0, [-1.0, -1.0, -0.4]);
    let n2 = g2.normal_at(1, 1).expect("pair [(0,-1),(-1,-1)] normal");
    let raw2: [f64; 3] = [
        1.0 * 0.4 - (-0.3) * 1.0,
        (-0.3) * 1.0 - 0.0 * 0.4,
        0.0 * 1.0 - 1.0 * 1.0,
    ];
    let r2 = (raw2[0] * raw2[0] + raw2[1] * raw2[1] + raw2[2] * raw2[2]).sqrt();
    for i in 0..3 {
        assert!((n2[i] - (raw2[i] / r2) as f32).abs() <= 1.0e-6);
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
proptest! {
    #![proptest_config(ProptestConfig {
        cases: 24,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// PR 1: Parallel solid AO, SmoothShadowKernel, and SolidPixels::render are bit-identical
    /// to sequential across arbitrary odd/even/1-row dimensions, oversamples, blur/smooth radii,
    /// thread counts, and honor cooperative cancellation.
    #[test]
    fn o3_pr1_parallel_solid_ao_smooth_shadow_and_pixels_properties(
        w in 5usize..=25usize,
        h in prop_oneof![Just(1usize), 2usize..=19usize],
        threads in prop_oneof![Just(2usize), Just(3usize), Just(4usize), Just(7usize), Just(8usize)],
        blur_active in any::<bool>(),
        smooth_active in any::<bool>(),
        oversample in 1usize..=3usize,
        use_bokeh in any::<bool>(),
        seed_offset in 0i64..=10_000i64,
    ) {
        use crate::{solid_ao, solid_post_dof, solid_raster, solid_shadow, solid_still};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        // 1. Marsaglia::skip(steps) matches advancing sequentially bit-for-bit.
        let steps = (w * h * 7) + (seed_offset as usize % 512);
        let mut r_step = crate::marsaglia::Marsaglia::seeded(32_851_137 + seed_offset);
        let mut r_skip = crate::marsaglia::Marsaglia::seeded(32_851_137 + seed_offset);
        for _ in 0..steps {
            let _ = r_step.next();
        }
        r_skip.skip(steps);
        for _ in 0..8 {
            prop_assert_eq!(r_step.next().to_bits(), r_skip.next().to_bits());
        }

        // 2. solid_ao::calculate_cancellable_threads bit-identical to sequential (blurred & unblurred).
        // `AoParams::new` scales `search_radius * hypot(w, h) / 500.0` and `blur_radius * hypot(w, h) / 500.0`,
        // activating Gaussian blur when `blur >= 0.42`. Using `search_radius = 60.0` (~3.5px radius)
        // with a sharp depth step at `y = ao_h / 2` forces AO sampling to read neighbors across
        // worker row-band boundaries.
        let ao_w = if blur_active { w.max(24) } else { w.max(16) };
        let ao_h = if blur_active && h > 1 {
            h.max(16)
        } else if h > 1 {
            h.max(8)
        } else {
            h
        };
        let ao_settings = solid_ao::AoSettings {
            search_radius: 60.0,
            blur_radius: if blur_active { 10.0 } else { 0.25 },
            falloff: 0.5,
            radial_samples: 3,
            azimuth_samples: 4,
        };
        let n = ao_w * ao_h;
        let mut depth = vec![-f32::MAX; n];
        let mut normals = vec![[-f32::MAX; 3]; n];
        let mut flat_depth = vec![-f32::MAX; n];
        for i in 0..n {
            if i % 3 != 0 {
                let x = i % ao_w;
                let y = i / ao_w;
                let fx = x as f32 / ao_w as f32;
                let fy = y as f32 / ao_h as f32;
                let step = if y >= ao_h / 2 { 1.5_f32 } else { -0.5_f32 };
                depth[i] = step + 0.2 * fx - 0.1 * fy;
                flat_depth[i] = -0.5_f32;
                let len = (fx * fx + fy * fy + 1.0).sqrt();
                normals[i] = [fx / len, fy / len, 1.0 / len];
            }
        }
        let seq_ao =
            solid_ao::calculate_cancellable(ao_w, ao_h, &depth, &normals, &ao_settings, &|| false)
                .expect("seq AO");
        let par_ao = solid_ao::calculate_cancellable_threads(
            ao_w,
            ao_h,
            &depth,
            &normals,
            &ao_settings,
            threads,
            &|| false,
        )
        .expect("par AO");
        prop_assert_eq!(seq_ao.len(), par_ao.len());
        for (idx, (&a, &b)) in seq_ao.iter().zip(&par_ao).enumerate() {
            prop_assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "AO mismatch at {}x{} t={} blur={} i={}",
                ao_w,
                ao_h,
                threads,
                blur_active,
                idx
            );
        }
        if ao_h > 1 {
            // Positive control: neighboring depth step across y = ao_h / 2 must alter AO vs flat plane.
            let flat_ao = solid_ao::calculate_cancellable(
                ao_w,
                ao_h,
                &flat_depth,
                &normals,
                &ao_settings,
                &|| false,
            )
            .expect("flat AO");
            prop_assert_ne!(&seq_ao, &flat_ao, "neighboring depth step must alter AO");
        }
        // Positive control on multi-row non-trivial raster: active blur (>= 0.42) must change AO vs unblurred.
        if blur_active && ao_h > 1 {
            let unblurred = solid_ao::calculate_cancellable(
                ao_w,
                ao_h,
                &depth,
                &normals,
                &solid_ao::AoSettings {
                    blur_radius: 0.25,
                    ..ao_settings
                },
                &|| false,
            )
            .expect("unblurred AO");
            prop_assert_ne!(&seq_ao, &unblurred, "active AO blur must alter output");
        }
        // Worker-thread cancellation probe: caller thread always sees `false`; worker thread triggers cancel.
        if ao_h > 1 {
            let caller = std::thread::current().id();
            let worker_hit = AtomicBool::new(false);
            let cancel_ao = solid_ao::calculate_cancellable_threads(
                ao_w,
                ao_h,
                &depth,
                &normals,
                &ao_settings,
                threads,
                &|| {
                    if std::thread::current().id() != caller {
                        worker_hit.store(true, Ordering::Relaxed);
                        true
                    } else {
                        false
                    }
                },
            );
            let cancel_ao_err = cancel_ao.err();
            prop_assert_eq!(cancel_ao_err.as_deref(), Some("render cancelled"));
            prop_assert!(worker_hit.load(Ordering::Relaxed), "AO worker must poll cancellation");

            // Also probe cancellation specifically inside the AO Gaussian blur workers (after all `ao_h` sampling row polls).
            if blur_active {
                let worker_polls = AtomicUsize::new(0);
                let blur_worker_hit = AtomicBool::new(false);
                let cancel_blur = solid_ao::calculate_cancellable_threads(
                    ao_w,
                    ao_h,
                    &depth,
                    &normals,
                    &ao_settings,
                    threads,
                    &|| {
                        if std::thread::current().id() != caller {
                            let n = worker_polls.fetch_add(1, Ordering::Relaxed);
                            if n >= ao_h {
                                blur_worker_hit.store(true, Ordering::Relaxed);
                                return true;
                            }
                        }
                        false
                    },
                );
                let cancel_blur_err = cancel_blur.err();
                prop_assert_eq!(cancel_blur_err.as_deref(), Some("render cancelled"));
                prop_assert!(
                    blur_worker_hit.load(Ordering::Relaxed),
                    "AO blur worker must poll cancellation"
                );
            }
        }

        // 3. SolidRaster::finish_cancellable_with_shadows_threads bit-identical (FAST & SMOOTH).
        let proj = solid_shadow::LightProjection::new(0.0, 0.0);
        let build_raster = |rw: usize, rh: usize| {
            let mut sm = solid_shadow::FastShadowMap::new(64, 1.0, 0.01, 0.8);
            // Push > 40,960 warmup points spanning [-1, 1] x [-1, 1] so the shadow map transitions
            // to `Ready`, then plot an occluder plane at z = +0.8 over the left half (x <= 0.0)
            // so left-half camera hits are shadowed while right-half hits are lit.
            for i in 0..=40_960usize {
                let u = ((i % 256) as f64 / 255.0) * 2.0 - 1.0;
                let v = (((i / 256) % 256) as f64 / 255.0) * 2.0 - 1.0;
                sm.plot([u, v, -1.0]);
            }
            assert!(sm.is_ready(), "shadow map must exit warmup");
            for iy in 0..64usize {
                let fy = iy as f64 / 63.0 - 0.5;
                for ix in 0..32usize {
                    let fx = ix as f64 / 63.0 - 0.5;
                    sm.plot([fx, fy, 0.8]);
                }
            }
            let mut r = solid_raster::SolidRaster::new([rw, rh], vec![Some((proj, sm)), None]);
            for y in 0..rh {
                for x in 0..rw {
                    if (x + y) % 5 != 0 {
                        let fx = x as f64 / rw as f64 - 0.5;
                        let fy = y as f64 / rh as f64 - 0.5;
                        let fz = 0.1 * (fx * fx - fy * fy);
                        // Row-varying defocus distance so bokeh has multi-pixel spatial support.
                        let dist = 1.5 + 3.0 * (y as f64 / rh as f64);
                        r.camera(solid_raster::CameraHit {
                            pixel: [x, y],
                            depth: fz,
                            origin: [fx, fy, fz],
                            rgb: [
                                if (x + y) % 2 == 0 { 240.0 } else { 40.0 },
                                90.0 + 30.0 * fy,
                                150.0,
                            ],
                            material: 0.0,
                            distance: dist,
                            receive_only: false,
                        });
                        if x < rw / 2 {
                            r.light(0, proj.project([fx, fy, 0.8]));
                        }
                    }
                }
            }
            r
        };
        let sm_w = if smooth_active { w.max(20) } else { w };
        let sm_h = if smooth_active && h > 1 { h.max(16) } else { h };
        // `SmoothShadowKernel::new` uses `radius = round(r * 6 * hypot(w, h) / 1000)`.
        // At `radius == 1`, total Gaussian weight is < 1.0 so `1.0 / total` clamps every
        // pixel to `1.0`. Using `r = 18.0` with `hypot(sm_w, sm_h) >= 25.6` yields
        // `radius >= 3`, producing genuine sub-1.0 penumbra visibility gradients.
        let smooth_radius = smooth_active.then_some(18.0);
        let seq_res = build_raster(sm_w, sm_h)
            .finish_cancellable_with_shadows(Some(&ao_settings), 0.1, 1, smooth_radius, &|| false)
            .expect("seq raster finish");
        let par_res = build_raster(sm_w, sm_h)
            .finish_cancellable_with_shadows_threads(
                Some(&ao_settings),
                0.1,
                1,
                smooth_radius,
                threads,
                &|| false,
            )
            .expect("par raster finish");
        prop_assert_eq!(seq_res.bins.len(), par_res.bins.len());
        for (i, (a, b)) in seq_res.bins.iter().zip(&par_res.bins).enumerate() {
            prop_assert_eq!(a.present, b.present, "bin present at {}", i);
            prop_assert_eq!(a.depth.to_bits(), b.depth.to_bits());
            prop_assert_eq!(a.ao.to_bits(), b.ao.to_bits());
            prop_assert_eq!(a.material.to_bits(), b.material.to_bits());
            prop_assert_eq!(a.distance.to_bits(), b.distance.to_bits());
            for k in 0..3 {
                prop_assert_eq!(a.rgb[k].to_bits(), b.rgb[k].to_bits());
                prop_assert_eq!(a.normal[k].to_bits(), b.normal[k].to_bits());
            }
        }
        prop_assert_eq!(seq_res.visibility.len(), par_res.visibility.len());
        for (i, (a, b)) in seq_res.visibility.iter().zip(&par_res.visibility).enumerate() {
            prop_assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "visibility mismatch at {}x{} smooth={} t={} i={}",
                sm_w,
                sm_h,
                smooth_active,
                threads,
                i
            );
        }
        if smooth_active && sm_h > 1 {
            let fast_res = build_raster(sm_w, sm_h)
                .finish_cancellable_with_shadows(Some(&ao_settings), 0.1, 1, None, &|| false)
                .expect("fast raster finish");
            prop_assert_ne!(
                &seq_res.visibility,
                &fast_res.visibility,
                "active SMOOTH shadow radius must differ from FAST"
            );
            prop_assert!(
                seq_res.visibility.iter().any(|&v| v < 0.99),
                "active SMOOTH shadow must produce sub-1.0 shadowed visibility"
            );
        }
        if sm_h > 1 {
            // Worker-thread cancellation probe inside smooth-shadow / visibility pass (skip past `sm_h` normal-extraction polls).
            let caller = std::thread::current().id();
            let worker_polls = AtomicUsize::new(0);
            let vis_worker_hit = AtomicBool::new(false);
            let cancel_res = build_raster(sm_w, sm_h).finish_cancellable_with_shadows_threads(
                None,
                0.1,
                1,
                smooth_radius,
                threads,
                &|| {
                    if std::thread::current().id() != caller {
                        let n = worker_polls.fetch_add(1, Ordering::Relaxed);
                        if n >= sm_h {
                            vis_worker_hit.store(true, Ordering::Relaxed);
                            return true;
                        }
                    }
                    false
                },
            );
            let cancel_res_err = cancel_res.err();
            prop_assert_eq!(cancel_res_err.as_deref(), Some("render cancelled"));
            prop_assert!(
                vis_worker_hit.load(Ordering::Relaxed),
                "shadow/visibility worker must poll cancellation"
            );
        }

        // 4. SolidPixels::render_cancellable_threads bit-identical across arbitrary dims & oversamples 1..=3.
        let xml = include_str!("../../../fixtures/solid-waves22.flame")
            .replace("oversample=\"1\"", &format!("oversample=\"{oversample}\""));
        let pixels_cfg = crate::pixel_xml::resolve(&xml, true).expect("pixel settings");
        let filter = pixels_cfg
            .kernel
            .build(pixels_cfg.radius, pixels_cfg.oversample);
        let border = filter.border(pixels_cfg.oversample);
        let out_w = if use_bokeh { (w / 2).max(8) } else { (w / 2).max(1) };
        let out_h = if use_bokeh && h > 1 {
            (h / 2).max(6)
        } else {
            (h / 2).max(1)
        };
        let rw = out_w * oversample + 2 * border;
        let rh = out_h * oversample + 2 * border;
        // Large DOF factor (80.0) gives resolved distances > 2 pixels so bokeh spreads across neighboring rows.
        let resolved = build_raster(rw, rh)
            .finish_cancellable_with_shadows(None, 80.0, oversample, None, &|| false)
            .expect("resolved for pixels");
        let bokeh = solid_post_dof::Bokeh {
            intensity: 0.4,
            brightness: 2.0,
            size: 2.5,
            activation: 0.05,
        };
        let maybe_bokeh = use_bokeh.then_some(&bokeh);
        let seq_rgb = solid_still::render_resolved_threads(
            &resolved,
            [out_w, out_h],
            rw,
            &filter,
            &pixels_cfg,
            maybe_bokeh,
            1,
            &|| false,
        )
        .expect("seq solid pixels");
        let par_rgb = solid_still::render_resolved_threads(
            &resolved,
            [out_w, out_h],
            rw,
            &filter,
            &pixels_cfg,
            maybe_bokeh,
            threads,
            &|| false,
        )
        .expect("par solid pixels");
        prop_assert_eq!(
            &seq_rgb,
            &par_rgb,
            "SolidPixels mismatch at {}x{} os={} t={} bokeh={}",
            out_w,
            out_h,
            oversample,
            threads,
            use_bokeh
        );
        if use_bokeh && out_h >= 4 {
            let no_bokeh = solid_still::render_resolved_threads(
                &resolved,
                [out_w, out_h],
                rw,
                &filter,
                &pixels_cfg,
                None,
                1,
                &|| false,
            )
            .expect("no-bokeh solid pixels");
            prop_assert_ne!(
                &seq_rgb,
                &no_bokeh,
                "active spatial bokeh must alter shaded RGB pixels"
            );
        }
        if out_h > 1 {
            // Worker-thread cancellation probe for SolidPixels (both bokeh and non-bokeh paths).
            let caller = std::thread::current().id();
            let px_worker_hit = AtomicBool::new(false);
            let cancel_px = solid_still::render_resolved_threads(
                &resolved,
                [out_w, out_h],
                rw,
                &filter,
                &pixels_cfg,
                maybe_bokeh,
                threads,
                &|| {
                    if std::thread::current().id() != caller {
                        px_worker_hit.store(true, Ordering::Relaxed);
                        true
                    } else {
                        false
                    }
                },
            );
            let cancel_px_err = cancel_px.err();
            prop_assert_eq!(cancel_px_err.as_deref(), Some("render cancelled"));
            prop_assert!(
                px_worker_hit.load(Ordering::Relaxed),
                "SolidPixels worker must poll cancellation (bokeh={})",
                use_bokeh
            );
        }
    }

    /// PR 3: Independent algebraic, geometric, symmetry, identity, engine-mode, and fail-closed
    /// guard invariants for DISTANCE coloring, generalized prepost_circlize, PreMirror, inert
    /// is_looped, XML size/tone/solid-memory boundaries, and deterministic variation kernels.
    #[test]
    fn o3_pr3_modes_and_variations_invariants(
        ax in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        az in -2.0_f64..=2.0_f64,
        amount in prop_oneof![-1.8_f64..-0.2_f64, 0.2_f64..=1.8_f64],
        hole in -0.2_f64..=0.5_f64,
        even in prop_oneof![-2.5_f64..-0.3_f64, 0.3_f64..=2.5_f64],
        odd in prop_oneof![-2.5_f64..-0.3_f64, 0.3_f64..=2.5_f64],
        size in 0.25_f64..=2.0_f64,
        stretch in prop_oneof![-2.0_f64..-0.3_f64, 0.3_f64..=2.0_f64],
        e_in in -1.5_f64..=1.5_f64,
        e_out in -1.5_f64..=1.5_f64,
        bad_color in -1.0_f64..-0.05_f64,
    ) {
        use crate::render::cluster_o3_p3 as v;
        use crate::scene::{PostHeat, VariationKind};

        // 1. squarize: maps (ax, ay) onto L-infinity square of half-side |amount| * hypot(ax, ay).
        let [sq_x, sq_y] = v::squarize([ax, ay], amount);
        let r = ax.hypot(ay);
        prop_assert!(
            (sq_x.abs().max(sq_y.abs()) - amount.abs() * r).abs() <= 1.0e-7,
            "squarize L-inf norm mismatch: ({sq_x}, {sq_y}) vs {}",
            amount.abs() * r
        );

        // 2. cylinder_apo: (dx/amount)^2 + (dz/amount)^2 == 1 and dy == amount * ay.
        let [cy_x, cy_y, cy_z] = v::cylinder_apo([ax, ay], amount);
        prop_assert!(((cy_x / amount).hypot(cy_z / amount) - 1.0).abs() <= 1.0e-9);
        prop_assert_eq!(cy_y.to_bits(), (amount * ay).to_bits());

        // 3. hyperbolic: dx * dy == amount^2 * (ax / r) * (ay / r).
        let [hy_x, hy_y] = v::hyperbolic([ax, ay], amount);
        let expected_prod = amount * amount * (ax * ay) / (ax * ax + ay * ay);
        prop_assert!((hy_x * hy_y - expected_prod).abs() <= 1.0e-7);

        // 4. handkerchief: odd symmetry f(-x, -y) == -f(x, y) AND nontrivial nonzero norm (r * |amount|).
        let [hk_x, hk_y] = v::handkerchief([ax, ay], amount);
        let [hk_nx, hk_ny] = v::handkerchief([-ax, -ay], amount);
        prop_assert!((hk_x + hk_nx).abs() <= 1.0e-9);
        prop_assert!((hk_y + hk_ny).abs() <= 1.0e-9);
        prop_assert!(
            hk_x.hypot(hk_y) > 0.01 * amount.abs() * r,
            "handkerchief must not vanish identically: ({hk_x}, {hk_y})"
        );

        // 5. circlize2: radial norm equals |amount * (max(|ax|, |ay|) + hole)|.
        let [c2_x, c2_y] = v::circlize2([ax, ay], hole, amount);
        let expected_c2_r = (amount * (ax.abs().max(ay.abs()) + hole)).abs();
        prop_assert!((c2_x.hypot(c2_y) - expected_c2_r).abs() <= 1.0e-7);

        // 6. tanh_var: nonsingular inputs (|ax| >= 0.25) MUST return Some, satisfy complex parity,
        //    and match nonzero tanh(ax) on the real axis; pole (0, pi/2) returns None.
        let [tx, ty] = v::tanh_var([ax, ay], amount).expect("nonsingular tanh_var must return Some");
        let [nx, ny] = v::tanh_var([-ax, ay], amount).expect("symmetric denom");
        let [mx, my] = v::tanh_var([ax, -ay], amount).expect("conjugate denom");
        prop_assert!((tx + nx).abs() <= 1.0e-9);
        prop_assert!((ty - ny).abs() <= 1.0e-9);
        prop_assert!((tx - mx).abs() <= 1.0e-9);
        prop_assert!((ty + my).abs() <= 1.0e-9);
        let [tr_x, tr_y] = v::tanh_var([ax, 0.0], amount).expect("real-axis tanh_var");
        prop_assert!((tr_x - amount * ax.tanh()).abs() <= 1.0e-7);
        prop_assert!(tr_y.abs() <= 1.0e-12);
        prop_assert!(v::tanh_var([0.0, std::f64::consts::FRAC_PI_2], amount).is_none());

        // 7. butterfly_3d: horizontal mirror f(-x, y) == (-dx, dy, dz), dz sign matches amount,
        //    and nontrivial nonzero output away from origin.
        let [bf_x, bf_y, bf_z] = v::butterfly_3d([ax, ay], amount);
        let [bf_nx, bf_ny, bf_nz] = v::butterfly_3d([-ax, ay], amount);
        prop_assert!((bf_x + bf_nx).abs() <= 1.0e-12);
        prop_assert!((bf_y - bf_ny).abs() <= 1.0e-12);
        prop_assert!((bf_z - bf_nz).abs() <= 1.0e-12);
        prop_assert!(bf_x.abs() > 1.0e-6 && bf_z.abs() > 1.0e-6);
        if amount > 0.0 {
            prop_assert!(bf_z > 0.0);
        } else {
            prop_assert!(bf_z < 0.0);
        }

        // 8. target: preserves input radius regardless of even/odd/size AND rotates point when nonzero twist.
        let [tg_x, tg_y] = v::target([ax, ay], even, odd, size);
        prop_assert!((tg_x.hypot(tg_y) - r).abs() <= 1.0e-7);
        let [tg0_x, tg0_y] = v::target([ax, ay], 0.0, 0.0, size);
        prop_assert!((tg0_x - ax).abs() <= 1.0e-7 && (tg0_y - ay).abs() <= 1.0e-7);
        prop_assert!(
            (tg_x - ax).hypot(tg_y - ay) > 1.0e-4,
            "nonzero even/odd target must rotate away from identity"
        );

        // 9. post_heat with r_amp == 0 preserves 3D spherical norm ||v|| AND moves away from identity.
        let heat = PostHeat {
            theta_period: 1.3,
            theta_phase: 0.25,
            theta_amp: 0.6,
            phi_period: 0.9,
            phi_phase: -0.4,
            phi_amp: 0.5,
            r_period: 1.5,
            r_phase: 0.1,
            r_amp: 0.0,
        };
        let [hx, hy, hz] = v::post_heat([ax, ay, az], heat, amount);
        let r3 = (ax * ax + ay * ay + az * az).sqrt();
        let hr3 = (hx * hx + hy * hy + hz * hz).sqrt();
        prop_assert!((hr3 - r3).abs() <= 1.0e-7);
        prop_assert!(
            ((hx - ax).powi(2) + (hy - ay).powi(2) + (hz - az).powi(2)).sqrt() > 1.0e-4,
            "active post_heat must displace point on the sphere"
        );

        // 10. Identity limits: escher(beta=0), murl(c=0), ortho(in=0, out=0), linear_t3d(pow=1).
        let [es_x, es_y] = v::escher([ax, ay], 0.0, amount);
        prop_assert!((es_x - amount * ax).abs() <= 1.0e-7);
        prop_assert!((es_y - amount * ay).abs() <= 1.0e-7);

        let [mu_x, mu_y] = v::murl([ax, ay], 0.0, 3, amount);
        prop_assert!((mu_x - amount * ax).abs() <= 1.0e-12);
        prop_assert!((mu_y - amount * ay).abs() <= 1.0e-12);

        let [or_x, or_y] = v::ortho([ax, ay], 0.0, 0.0, amount);
        prop_assert!((or_x - amount * ax).abs() <= 1.0e-6);
        prop_assert!((or_y - amount * ay).abs() <= 1.0e-6);

        let [lt_x, lt_y, lt_z] = v::linear_t3d([ax, ay, az], [1.0, 1.0, 1.0], amount);
        prop_assert!((lt_x - amount * ax).abs() <= 1.0e-12);
        prop_assert!((lt_y - amount * ay).abs() <= 1.0e-12);
        prop_assert!((lt_z - amount * az).abs() <= 1.0e-12);
        // Zero-input sgn(0.0) == -1.0 law.
        let [lt0_x, _, _] = v::linear_t3d([0.0, 1.0, 1.0], [0.0, 1.0, 1.0], amount);
        prop_assert_eq!(lt0_x.to_bits(), (-amount).to_bits());

        // 11. jac_cn(ax, 0, k=0) reduces to [amount / cosh(ax), 0].
        let [jc_x, jc_y] = v::jac_cn([ax, 0.0], 0.0, amount);
        prop_assert!((jc_x - amount / ax.cosh()).abs() <= 1.0e-7);
        prop_assert!(jc_y.abs() <= 1.0e-12);

        // 12. sphere_nja(shift=0, z=0) maps onto sphere of radius |amount|.
        let mut sn = [0.0; 3];
        v::sphere_nja([ax, ay, 0.0], [0.0; 3], stretch, amount, &mut sn);
        let sn_r = (sn[0] * sn[0] + sn[1] * sn[1] + sn[2] * sn[2]).sqrt();
        prop_assert!((sn_r - amount.abs()).abs() <= 1.0e-7);

        // 13. asteria outside both unit circles reduces to identity [amount * ax, amount * ay].
        let mut rng = crate::marsaglia::Marsaglia::seeded(42);
        let big_x = 3.0 * ax.signum();
        let big_y = 3.0 * ay.signum();
        let [as_x, as_y] = v::asteria([big_x, big_y], 0.4, 1.0, &mut rng);
        prop_assert_eq!(as_x.to_bits(), big_x.to_bits());
        prop_assert_eq!(as_y.to_bits(), big_y.to_bits());

        // 14. eSwirl stays finite for non-degenerate points and uses exact xmax^2 (no NaN near xmax=1).
        let [ew_x, ew_y] = v::e_swirl([ax, ay], e_in, e_out, amount);
        prop_assert!(ew_x.is_finite() && ew_y.is_finite());

        // 15. Engine modes & parser/boundary invariants.
        let base = include_str!("../../../fixtures/translation-only.flame");
        let render_tiny = |xml: &str| -> Vec<u8> {
            let sc = crate::scene::parse(xml).expect("parse tiny flame");
            crate::RenderRequest::from_scene(&sc, 16, 12, 2, crate::PREVIEW_SEED)
                .resolve(&sc)
                .expect("resolve tiny flame")
                .render()
                .expect("render tiny flame")
        };

        // 15a. Valid color_type="DISTANCE" (including modulo-256 wrap when color + dist*(sym+1) >= 1)
        //      renders cleanly and alters output vs DIFFUSION and across distinct distance multipliers.
        let dist_xml_a = base.replace(
            r#"linear3D="0.75""#,
            r#"color_type="DISTANCE" symmetry="-0.5" linear3D="0.75""#,
        );
        let dist_xml_wrap = base
            .replace(r#"color="0.1""#, r#"color="0.9""#)
            .replace(
                r#"linear3D="0.75""#,
                r#"color_type="DISTANCE" symmetry="0.95" linear3D="0.75""#,
            );
        prop_assert_ne!(&dist_xml_a, base);
        let rgb_diff = render_tiny(base);
        let rgb_dist_a = render_tiny(&dist_xml_a);
        let rgb_dist_wrap = render_tiny(&dist_xml_wrap);
        prop_assert_ne!(&rgb_dist_a, &rgb_diff, "DISTANCE coloring must differ from DIFFUSION");
        prop_assert_ne!(&rgb_dist_wrap, &rgb_dist_a, "DISTANCE symmetry wrap must alter palette mapping");

        // 15b. Generalized prepost_circlize with a non-commuting peer: reverse=0 vs reverse=1 alters
        //      stage ordering, finalxform-only circlize renders, and duplicate circlize is rejected.
        let circ_fwd = base.replace(
            r#"linear3D="0.75""#,
            r#"prepost_circlize="0.6" prepost_circlize_reverse="0" waves2="0.4" waves2_scalex="0.5" waves2_freqx="2.0""#,
        );
        let circ_rev = base.replace(
            r#"linear3D="0.75""#,
            r#"prepost_circlize="0.6" prepost_circlize_reverse="1" waves2="0.4" waves2_scalex="0.5" waves2_freqx="2.0""#,
        );
        let circ_peer_only = base.replace(
            r#"linear3D="0.75""#,
            r#"waves2="0.4" waves2_scalex="0.5" waves2_freqx="2.0""#,
        );
        let rgb_cfwd = render_tiny(&circ_fwd);
        let rgb_crev = render_tiny(&circ_rev);
        let rgb_cpeer = render_tiny(&circ_peer_only);
        prop_assert_ne!(&rgb_cfwd, &rgb_cpeer, "prepost_circlize must alter non-commuting peer output");
        prop_assert_ne!(&rgb_cfwd, &rgb_crev, "prepost_circlize reverse=0 vs reverse=1 must differ");
        let circ_fx = base.replace(
            "  <palette",
            "  <finalxform color=\"0\" coefs=\"1 0 0 1 0 0\" prepost_circlize=\"0.6\" />\n  <palette",
        );
        prop_assert_ne!(&circ_fx, base);
        prop_assert_ne!(render_tiny(&circ_fx), rgb_diff, "finalxform-only prepost_circlize must render and alter output");
        let circ_dup = base.replace(
            r#"linear3D="0.75""#,
            r#"prepost_circlize="0.6" prepost_circlize#1#="0.3""#,
        );
        prop_assert!(crate::scene::parse(&circ_dup).is_err(), "duplicate prepost_circlize must fail closed");

        // 15c. PreMirror (`post_mirror_wf` with `fx_priority="-1"`) axis rounding (`ftoi`) and active flip.
        let pm_on = base.replace(
            r#"linear3D="0.75""#,
            r#"linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority="-1" post_mirror_wf_xaxis="0.6" post_mirror_wf_yaxis="0" post_mirror_wf_zaxis="0""#,
        );
        let pm_off = base.replace(
            r#"linear3D="0.75""#,
            r#"linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority="-1" post_mirror_wf_xaxis="0.4" post_mirror_wf_yaxis="0" post_mirror_wf_zaxis="0""#,
        );
        let sc_pm_on = crate::scene::parse(&pm_on).expect("PreMirror xaxis=0.6");
        let sc_pm_off = crate::scene::parse(&pm_off).expect("PreMirror xaxis=0.4");
        let active_axis = sc_pm_on.layers[0].transforms[0]
            .variations
            .iter()
            .find_map(|var| match var.kind {
                VariationKind::PreMirror { axis, .. } => Some(axis),
                _ => None,
            });
        let inactive_axis = sc_pm_off.layers[0].transforms[0]
            .variations
            .iter()
            .find_map(|var| match var.kind {
                VariationKind::PreMirror { axis, .. } => Some(axis),
                _ => None,
            });
        prop_assert_eq!(active_axis, Some([true, false, false]));
        prop_assert_eq!(inactive_axis, Some([false, false, false]));
        prop_assert_ne!(render_tiny(&pm_on), render_tiny(&pm_off), "active PreMirror axis must change render");

        // 15d. Inert `is_looped`, raised XML `size`, `brightness`, `low_density_brightness`,
        //      and single-thread solid peak memory budget boundaries.
        let looped_0 = base.replace("<flame ", "<flame is_looped=\"0\" ");
        let looped_1 = base.replace("<flame ", "<flame is_looped=\"1\" ");
        prop_assert_eq!(render_tiny(&looped_0), render_tiny(&looped_1));
        prop_assert!(crate::scene::parse(&base.replace("<flame ", "<flame is_looped=\"2\" ")).is_err());
        let size_ok = base.replace(r#"size="160 120""#, r#"size="16384 16384""#);
        let size_bad = base.replace(r#"size="160 120""#, r#"size="16385 16""#);
        prop_assert_ne!(&size_ok, base);
        prop_assert!(crate::scene::parse(&size_ok).is_ok());
        prop_assert!(crate::scene::parse(&size_bad).is_err());
        let br_ok = base.replace(r#"brightness="4.0""#, r#"brightness="0""#);
        let br_bad = base.replace(r#"brightness="4.0""#, r#"brightness="-0.1""#);
        prop_assert_ne!(&br_ok, base);
        prop_assert!(crate::scene::parse(&br_ok).is_ok());
        prop_assert!(crate::scene::parse(&br_bad).is_err());
        prop_assert!(crate::scene::parse(&base.replace("<flame ", "<flame low_density_brightness=\"NaN\" ")).is_err());
        let solid_base = include_str!("../../../fixtures/solid-waves22.flame");
        let huge_solid = solid_base.replace(r#"size="160 120""#, r#"size="4096 4096""#);
        prop_assert_ne!(&huge_solid, solid_base);
        let solid_err = crate::validate_solid_still(
            &huge_solid,
            4096,
            4096,
            1,
            crate::PREVIEW_SEED,
            1,
            false,
            true,
        )
        .err()
        .unwrap_or_default();
        prop_assert!(
            solid_err.contains("memory budget") || solid_err.contains("MiB"),
            "4096x4096 solid must fail closed on 1T memory budget, got: {solid_err}"
        );

        // 15e. dc_dmodulus omitted angle equals explicit 45 degrees.
        let sc_omit = crate::scene::parse(&base.replace(r#"linear3D="0.75""#, r#"dc_dmodulus="0.5""#))
            .expect("omitted dc_dmodulus");
        let sc_45 = crate::scene::parse(
            &base.replace(r#"linear3D="0.75""#, r#"dc_dmodulus="0.5" dc_dmodulus_angle="45""#),
        )
        .expect("explicit dc_dmodulus=45");
        let (VariationKind::DcDModulus(da), VariationKind::DcDModulus(db)) = (
            sc_omit.layers[0].transforms[0].variations[0].kind,
            sc_45.layers[0].transforms[0].variations[0].kind,
        ) else {
            prop_assert!(false, "expected DcDModulus");
            unreachable!();
        };
        prop_assert_eq!(da.coscos.to_bits(), db.coscos.to_bits());
        prop_assert_eq!(da.sinsin.to_bits(), db.sinsin.to_bits());
        prop_assert!(da.coscos > 0.4);

        // 15f. Mutated public Transform with negative DISTANCE color index must fail closed (never panic).
        let mut sc_dist = crate::scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            r#"color_type="DISTANCE" linear3D="0.75""#,
        ))
        .expect("valid DISTANCE scene");
        sc_dist.layers[0].transforms[0].color = bad_color;
        sc_dist.layers[0].transforms[0].symmetry = -1.0;
        let still = crate::RenderRequest::from_scene(&sc_dist, 16, 12, 1, crate::PREVIEW_SEED)
            .resolve(&sc_dist)
            .expect("resolve mutated DISTANCE");
        let err = still.render().unwrap_err();
        prop_assert!(err.contains("distance color index out of range"), "{err}");

        // 15g. Zero-denominator variation params and non-canonical PreMirror must fail closed.
        for (xml, expected) in [
            (
                base.replace(r#"linear3D="0.75""#, r#"starblur="0.5" starblur_power="0.2""#),
                "starblur_power must round to a nonzero integer",
            ),
            (
                base.replace(r#"linear3D="0.75""#, r#"juliaq="0.5" juliaq_power="-0.2""#),
                "juliaq_power must round to a nonzero integer",
            ),
            (
                base.replace(r#"linear3D="0.75""#, r#"xtrb="0.5" xtrb_radius="0""#),
                "xtrb_radius must be nonzero",
            ),
            (
                base.replace(r#"linear3D="0.75""#, r#"sphere_nja="0.5" sphere_nja_stretch="0""#),
                "sphere_nja_stretch must be nonzero",
            ),
            (
                base.replace(
                    r#"linear3D="0.75""#,
                    r#"linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority='-1'"#,
                ),
                "pre post_mirror_wf requires canonical double-quoted attributes",
            ),
        ] {
            let err = crate::scene::parse(&xml).err().unwrap_or_default();
            prop_assert!(
                err.contains(expected),
                "expected `{}`, got `{}`",
                expected,
                err
            );
        }
    }

    /// Desktop Studio v2 PR 3 property invariants: inert/inactive root attributes, gamma==0 parity,
    /// tqmirror_preset attribute-order invariance, cpow#1#/cpow3 alias isolation, lazysensen
    /// mixed-normal rejection, Wave 3A/3B/3C analytical laws (spin_z, prepost_affine invertibility,
    /// devil_warp integer negative-base pow, loonie_3D radial/atan2, sph3D, sinusoidal, bent,
    /// flipcircle, splits3D), and enforced-post dc_perlin unmodulated amount under active wfield.
    #[test]
    fn v2_pr4_cluster_v2_p3_analytical_parity_and_guard_invariants(
        ax in (-40i32..=40i32).prop_filter("nonzero ax", |&n| n != 0).prop_map(|n| f64::from(n) / 16.0),
        ay in (-40i32..=40i32).prop_filter("nonzero ay", |&n| n != 0).prop_map(|n| f64::from(n) / 16.0),
        az in (-40i32..=40i32).prop_map(|n| f64::from(n) / 16.0),
        amt in (1i32..=24i32).prop_map(|n| f64::from(n) / 8.0),
        yaw in (-180i32..=180i32).prop_map(f64::from),
        pitch in (-80i32..=80i32).prop_map(f64::from),
        roll in (-180i32..=180i32).prop_map(f64::from),
        sx in (4i32..=20i32).prop_map(|n| f64::from(n) / 8.0),
        sy in (4i32..=20i32).prop_map(|n| f64::from(n) / 8.0),
        sz in (4i32..=20i32).prop_map(|n| f64::from(n) / 8.0),
        mx in (-16i32..=16i32).prop_map(|n| f64::from(n) / 8.0),
        my in (-16i32..=16i32).prop_map(|n| f64::from(n) / 8.0),
        mz in (-16i32..=16i32).prop_map(|n| f64::from(n) / 8.0),
        loop_frames in 0u32..=1000u32,
        dof_p6 in (-20i32..=20i32).prop_map(|n| f64::from(n) / 10.0),
        tq_preset in 1i32..=3i32,
        tq_a in (-16i32..=16i32).prop_map(|n| f64::from(n) / 8.0),
        tq_b in (-16i32..=16i32).prop_map(|n| f64::from(n) / 8.0),
        wf_intensity in (5i32..=30i32).prop_map(|n| f64::from(n) / 10.0),
    ) {
        use crate::render::cluster_v2_p3;
        use crate::scene::VariationKind;

        let base = ORDINARY_BASE;
        let render_tiny = |xml: &str| -> Vec<u8> {
            let sc = scene::parse(xml).expect("parse tiny v2-pr3 scene");
            let req = RenderRequest::from_scene(&sc, 16, 12, 1, crate::PREVIEW_SEED);
            req.resolve(&sc).expect("resolve").render().expect("render")
        };
        let render_tiny_with_raster = |xml: &str| -> (Vec<(u32, [u32; 3])>, Vec<u8>) {
            let sc = scene::parse(xml).expect("parse tiny v2-pr3 scene");
            let req = RenderRequest::from_scene(&sc, 16, 12, 1, crate::PREVIEW_SEED);
            let mut raster = Vec::new();
            let rgb = req
                .resolve(&sc)
                .expect("resolve")
                .render_with_raster(|bins| {
                    raster = bins
                        .iter()
                        .map(|b| (b.count, b.rgb.map(f32::to_bits)))
                        .collect();
                    Ok(())
                })
                .expect("render with raster");
            (raster, rgb)
        };

        // 1. Inert/inactive root attributes match omitted byte-for-byte; active forms fail closed.
        let (base_raster, base_rgb) = render_tiny_with_raster(base);
        let inert_xml = base.replace(
            r#"scale="50""#,
            &format!(
                r#"scale="50" loop_frames="{loop_frames}" grad_edit_color_curves="" cam_zdimish="0" cam_dof_param6="{dof_p6}""#
            ),
        );
        prop_assert_eq!(render_tiny(&inert_xml), base_rgb.clone());
        prop_assert!(scene::parse(&base.replace(r#"scale="50""#, r#"scale="50" cam_zdimish="0.25""#)).is_err());
        prop_assert!(scene::parse(&base.replace(r#"scale="50""#, r#"scale="50" cam_dof="0.2" cam_dof_param6="0.5""#)).is_err());
        prop_assert!(scene::parse(&base.replace(r#"scale="50""#, "scale='50' loop_frames='100'")).is_err());

        // 2. Changing ONLY gamma="4.0" -> gamma="0" (keeping threshold fixed) preserves exact raster
        //    bytes while producing distinct finite RGB.
        let g0_xml = base.replace(r#"gamma="4.0""#, r#"gamma="0""#);
        let (g0_raster, g0_rgb) = render_tiny_with_raster(&g0_xml);
        prop_assert_eq!(g0_raster, base_raster);
        prop_assert_ne!(g0_rgb, base_rgb);

        // 3. tqmirror_preset applies independent preset table before explicit params regardless of XML order.
        let tq_first = scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            &format!(r#"tqmirror="0.5" tqmirror_preset="{tq_preset}" tqmirror_a="{tq_a}" tqmirror_b="{tq_b}""#),
        ))
        .expect("tqmirror preset first");
        let tq_last = scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            &format!(r#"tqmirror="0.5" tqmirror_a="{tq_a}" tqmirror_b="{tq_b}" tqmirror_preset="{tq_preset}""#),
        ))
        .expect("tqmirror preset last");
        let (VariationKind::TqMirror(pa), VariationKind::TqMirror(pb)) = (
            tq_first.layers[0].transforms[0].variations[0].kind,
            tq_last.layers[0].transforms[0].variations[0].kind,
        ) else {
            prop_assert!(false, "expected TqMirror");
            unreachable!();
        };
        let (exp_f, exp_g, exp_h, exp_i, exp_o) = match tq_preset {
            1 => (0.0_f64, 1.0_f64, -1.0_f64, 1.0_f64, 0.0_f64),
            2 => (0.0_f64, 0.0_f64, -1.0_f64, -1.0_f64, 0.0_f64),
            _ => (1.0_f64, 0.0_f64, 1.0_f64, 1.0_f64, -1.0_f64),
        };
        prop_assert_eq!(pa.a.to_bits(), tq_a.to_bits());
        prop_assert_eq!(pa.b.to_bits(), tq_b.to_bits());
        prop_assert_eq!(pa.f.to_bits(), exp_f.to_bits());
        prop_assert_eq!(pa.g.to_bits(), exp_g.to_bits());
        prop_assert_eq!(pa.h.to_bits(), exp_h.to_bits());
        prop_assert_eq!(pa.i.to_bits(), exp_i.to_bits());
        prop_assert_eq!(pa.o.to_bits(), exp_o.to_bits());
        prop_assert_eq!(pa.a.to_bits(), pb.a.to_bits());
        prop_assert_eq!(pa.b.to_bits(), pb.b.to_bits());
        prop_assert_eq!(pa.f.to_bits(), pb.f.to_bits());
        prop_assert_eq!(pa.h.to_bits(), pb.h.to_bits());
        let tq_override = scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            &format!(r#"tqmirror="0.5" tqmirror_f="{tq_a}" tqmirror_preset="{tq_preset}""#),
        ))
        .expect("tqmirror explicit f override");
        let VariationKind::TqMirror(po) = tq_override.layers[0].transforms[0].variations[0].kind
        else {
            prop_assert!(false, "expected TqMirror");
            unreachable!();
        };
        prop_assert_eq!(po.f.to_bits(), tq_a.to_bits());

        // 4. cpow#1# / cpow3 alias isolation and lazysensen mixed-normal rejection.
        prop_assert!(scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            r#"cpow#1#="0.3" cpow#1#_r="1.1" cpow3="0.4""#,
        ))
        .is_ok());
        prop_assert!(scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            r#"cpow="0.3" cpow3="0.4" cpow_r="1.1""#,
        ))
        .is_err());
        prop_assert!(scene::parse(&base.replace(
            r#"linear3D="0.75""#,
            r#"cpow#1#="0.3" cpow#1#_d="0.9" cpow3="0.4""#,
        ))
        .is_err());
        prop_assert!(scene::parse(&base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            r#"polar="0.4" lazysensen="0.5""#,
        ))
        .is_err());
        prop_assert!(scene::parse(&base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            r#"pre_blur="0.1" lazysensen="0.5" post_spin_z="0.2""#,
        ))
        .is_ok());

        // 5. spin_z matches independent clockwise rotation by amt * pi/2, preserves norm, and inverts via -amt.
        let spun = cluster_v2_p3::spin_z([ax, ay], amt);
        let theta = amt * std::f64::consts::FRAC_PI_2;
        let (st, ct) = theta.sin_cos();
        let exp_sx = ct * ax + st * ay;
        let exp_sy = ct * ay - st * ax;
        prop_assert!(
            (spun[0] - exp_sx).abs() <= 1e-11 && (spun[1] - exp_sy).abs() <= 1e-11,
            "spin_z mismatch: got={spun:?}, exp=[{exp_sx}, {exp_sy}]"
        );
        let unspun = cluster_v2_p3::spin_z(spun, -amt);
        prop_assert!((unspun[0] - ax).abs() <= 1e-11 && (unspun[1] - ay).abs() <= 1e-11);

        // 6. prepost_affine_inv matches independent shift/inverse-matrix/scale contract AND
        //    prepost_affine_post(prepost_affine_inv(p, params, amt), params, amt) == p.
        let ppa_xml = base.replace(
            r#"linear3D="0.75""#,
            &format!(
                r#"prepost_affine="{amt}" prepost_affine_scale_x="{sx}" prepost_affine_scale_y="{sy}" prepost_affine_scale_z="{sz}" prepost_affine_yaw="{yaw}" prepost_affine_pitch="{pitch}" prepost_affine_roll="{roll}" prepost_affine_move_x="{mx}" prepost_affine_move_y="{my}" prepost_affine_move_z="{mz}""#
            ),
        );
        let ppa_sc = scene::parse(&ppa_xml).expect("parse prepost_affine");
        let VariationKind::PrePostAffine(ppa) = ppa_sc.layers[0].transforms[0].variations[0].kind
        else {
            prop_assert!(false, "expected PrePostAffine");
            unreachable!();
        };
        // Check pure translation + scale (zero rotation) against exact closed-form inverse
        // so identity stubs cannot satisfy the round-trip test.
        let ppa_tr_xml = base.replace(
            r#"linear3D="0.75""#,
            &format!(
                r#"prepost_affine="{amt}" prepost_affine_scale_x="{sx}" prepost_affine_scale_y="{sy}" prepost_affine_scale_z="{sz}" prepost_affine_move_x="{mx}" prepost_affine_move_y="{my}" prepost_affine_move_z="{mz}""#
            ),
        );
        let ppa_tr_sc = scene::parse(&ppa_tr_xml).expect("parse prepost_affine tr");
        let VariationKind::PrePostAffine(ppa_tr) =
            ppa_tr_sc.layers[0].transforms[0].variations[0].kind
        else {
            prop_assert!(false, "expected PrePostAffine");
            unreachable!();
        };
        let inv_tr = cluster_v2_p3::prepost_affine_inv([ax, ay, az], ppa_tr, amt);
        prop_assert!((inv_tr[0] - (ax - mx) / (amt * sx)).abs() <= 1e-11);
        prop_assert!((inv_tr[1] - (ay - my) / (amt * sy)).abs() <= 1e-11);
        prop_assert!((inv_tr[2] - (az - mz) / (amt * sz)).abs() <= 1e-11);

        let inv = cluster_v2_p3::prepost_affine_inv([ax, ay, az], ppa, amt);
        let back = cluster_v2_p3::prepost_affine_post(inv, ppa, amt);
        let tol = 1e-9 * (1.0 + ax.abs() + ay.abs() + az.abs() + mx.abs() + my.abs() + mz.abs());
        prop_assert!(
            (back[0] - ax).abs() <= tol
                && (back[1] - ay).abs() <= tol
                && (back[2] - az).abs() <= tol,
            "prepost_affine invertibility violated: in={:?}, back={:?}",
            [ax, ay, az],
            back
        );

        // 7. devil_warp negative-base integer exponents stay finite with exact parity (even > 0, odd < 0).
        let dw_even = cluster_v2_p3::devil_warp(
            [1.0, 1.0],
            crate::scene::DevilWarp {
                a: 0.0,
                b: -6.0,
                effect: 1.0,
                warp: 2.0,
                rmin: -100.0,
                rmax: 100.0,
            },
        );
        prop_assert_eq!(dw_even, [4.0, 4.0]);
        let dw_odd = cluster_v2_p3::devil_warp(
            [1.0, 1.0],
            crate::scene::DevilWarp {
                a: 0.0,
                b: -6.0,
                effect: 1.0,
                warp: 3.0,
                rmin: -100.0,
                rmax: 100.0,
            },
        );
        prop_assert!(dw_odd[0].is_finite() && dw_odd[0] < 0.0);

        // 8. loonie_3D inner & outer radial formulas for all 3 coordinates (including nonzero Z)
        //    plus zero-Z FDLIBM atan2 bit-exactness.
        let ef_tez = if az == 0.0 { libm::atan2(ay, ax) } else { az };
        let r2 = ax * ax + ay * ay + ef_tez * ef_tez;
        let l3d = cluster_v2_p3::loonie_3d([ax, ay, az], amt).expect("nonzero r2");
        let factor = if r2 < amt * amt {
            amt * ((amt * amt) / r2 - 1.0).sqrt()
        } else {
            amt
        };
        let ltol = 1e-11 * (1.0 + factor.abs());
        prop_assert!((l3d[0] - factor * ax).abs() <= ltol);
        prop_assert!((l3d[1] - factor * ay).abs() <= ltol);
        prop_assert!((l3d[2] - factor * ef_tez * 0.5).abs() <= ltol);
        let l3d_z0 = cluster_v2_p3::loonie_3d([ax, ay, 0.0], amt).expect("nonzero 2d r2");
        let z0_k = libm::atan2(ay, ax);
        let r2_z0 = ax * ax + ay * ay + z0_k * z0_k;
        if r2_z0 >= amt * amt {
            prop_assert_eq!(l3d_z0[2].to_bits(), (amt * z0_k * 0.5).to_bits());
        } else {
            let f_in = amt * ((amt * amt) / r2_z0 - 1.0).sqrt();
            prop_assert!((l3d_z0[2] - f_in * z0_k * 0.5).abs() <= 1e-11 * (1.0 + f_in.abs()));
        }

        // 9. sph3D inversion law, sinusoidal exact sin law, bent quadrant law, flipcircle sign law, splits3D sign law.
        let s3 = cluster_v2_p3::sph3d([ax, ay, az], 1.0, 1.0, amt);
        let sph_denom = ax * ax + ay * ay + az * az + 10.0e-30;
        prop_assert!((s3[0] - amt * ax / sph_denom).abs() <= 1e-12 * (1.0 + s3[0].abs()));
        prop_assert!((s3[1] - amt * ay / sph_denom).abs() <= 1e-12 * (1.0 + s3[1].abs()));
        prop_assert!((s3[2] - amt * az / sph_denom).abs() <= 1e-12 * (1.0 + s3[2].abs()));

        let sinu = cluster_v2_p3::sinusoidal([ax, ay], amt);
        prop_assert!((sinu[0] - amt * ax.sin()).abs() <= 1e-12);
        prop_assert!((sinu[1] - amt * ay.sin()).abs() <= 1e-12);

        let b = cluster_v2_p3::bent([ax, ay], amt);
        let exp_bx = if ax >= 0.0 { amt * ax } else { amt * 2.0 * ax };
        let exp_by = if ay >= 0.0 { amt * ay } else { amt * ay * 0.5 };
        prop_assert!((b[0] - exp_bx).abs() <= 1e-12 && (b[1] - exp_by).abs() <= 1e-12);

        let fc = cluster_v2_p3::flipcircle([ax, ay], amt);
        let exp_fcy = if ax * ax + ay * ay > amt * amt {
            amt * ay
        } else {
            -amt * ay
        };
        prop_assert!((fc[0] - amt * ax).abs() <= 1e-12 && (fc[1] - exp_fcy).abs() <= 1e-12);

        let sp = cluster_v2_p3::splits3d([ax, ay, az], [0.3, 0.4, 0.5], amt);
        prop_assert_eq!(sp[0] > amt * ax, ax >= 0.0);
        prop_assert_eq!(sp[1] > amt * ay, ay >= 0.0);
        prop_assert_eq!(sp[2] > amt * az, az >= 0.0);

        // 10. Enforced-post dc_perlin uses unmodulated v.amount under active weighting field
        //     (paired with amount-invariant ordinary `devil_warp` so wfield_var_amount_intensity
        //     has zero effect on post dc_perlin, while a positive control proves post dc_perlin
        //     is actively rendered and normal-stage dc_perlin IS modulated).
        let post_wf_on = base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            &format!(
                r#"wfield_type="PERLIN_NOISE" wfield_input="POSITION" wfield_var_amount_intensity="{wf_intensity}" devil_warp="1.0" dc_perlin="{amt}" dc_perlin_fx_priority="1""#
            ),
        );
        let post_wf_off = base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            &format!(
                r#"wfield_type="PERLIN_NOISE" wfield_input="POSITION" wfield_var_amount_intensity="0" devil_warp="1.0" dc_perlin="{amt}" dc_perlin_fx_priority="1""#
            ),
        );
        let devil_only = base.replace(r#"linear3D="0.75" bubble="0.25""#, r#"devil_warp="1.0""#);
        let post_off_rgb = render_tiny(&post_wf_off);
        prop_assert_ne!(&post_off_rgb, &render_tiny(&devil_only));
        prop_assert_eq!(render_tiny(&post_wf_on), post_off_rgb);
        let norm_wf_on = base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            &format!(
                r#"wfield_type="PERLIN_NOISE" wfield_input="POSITION" wfield_var_amount_intensity="{wf_intensity}" devil_warp="1.0" dc_perlin="{amt}""#
            ),
        );
        let norm_wf_off = base.replace(
            r#"linear3D="0.75" bubble="0.25""#,
            &format!(
                r#"wfield_type="PERLIN_NOISE" wfield_input="POSITION" wfield_var_amount_intensity="0" devil_warp="1.0" dc_perlin="{amt}""#
            ),
        );
        prop_assert_ne!(render_tiny(&norm_wf_on), render_tiny(&norm_wf_off));
    }

    /// PR 3 (`v3_pr3_parity_2300`) Wave A engine modes + Wave B/C/D analytical, boundary & fail-closed invariants.
    #[test]
    fn v3_pr4_parity_wave_2300_modes_and_variations_invariants(
        ax in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        ay in prop_oneof![-2.5_f64..-0.25_f64, 0.25_f64..=2.5_f64],
        az in prop_oneof![-1.5_f64..-0.25_f64, 0.25_f64..=1.5_f64],
        amt in 0.25_f64..=1.5_f64,
        cyc_sym in -1.0_f64..=1.0_f64,
        color_idx in 1usize..255,
        rgb_ch in any::<[u8; 3]>(),
        angle_deg in -180.0_f64..=180.0_f64,
        wf_intensity in prop_oneof![-3.0_f64..-0.5_f64, 0.5_f64..=3.0_f64],
    ) {
        use crate::render::{cluster_v3_p3, Antialias, RenderRequest};

        let pal = "204080".repeat(128) + &"E0A030".repeat(128);
        let mk_ord = |root_extra: &str, xf_attrs: &str| {
            format!(
                r#"<flame name="v3p4" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0" quality="2" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.04" {root_extra}>
  <xform weight="1" color="0.25" symmetry="0" coefs="0 0 0 0 {ax} {ay}" yzCoefs="1 0 0 0 0 {az}" {xf_attrs} />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
            )
        };
        let render_ord = |xml: &str| -> Vec<u8> {
            let sc = scene::parse(xml).expect("parse ordinary");
            RenderRequest {
                width: 32,
                height: 32,
                quality: 4,
                seed: 741103597,
                antialias: Antialias {
                    amount: 0.0,
                    radius: 0.5,
                },
            }
            .resolve(&sc)
            .expect("resolve")
            .render()
            .expect("render")
        };

        // 1. Wave A: X_AXIS vs Y_AXIS post_symmetry differ on single-layer ordinary and fail closed on layered & solid.
        let base_tr = include_str!("../../../fixtures/translation-only.flame");
        let x_axis = base_tr.replace(
            r#"scale="50""#,
            r#"scale="50" post_symmetry_type="X_AXIS" post_symmetry_distance="0.9" post_symmetry_rotation="12""#,
        );
        let y_axis = base_tr.replace(
            r#"scale="50""#,
            r#"scale="50" post_symmetry_type="Y_AXIS" post_symmetry_distance="0.9" post_symmetry_rotation="12""#,
        );
        prop_assert_ne!(render_ord(&x_axis), render_ord(&y_axis));
        let layered_axis = format!(
            r#"<jwf-flame name="l" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0" post_symmetry_type="X_AXIS">
  <layer weight="1" density="1" visible="1"><xform weight="1" color="0.2" coefs="1 0 0 1 0 0" linear3D="1" /><palette count="256" format="RGB">{pal}</palette></layer>
</jwf-flame>"#
        );
        prop_assert!(scene::parse(&layered_axis).is_err());
        let solid_axis = format!(
            r#"<flame name="s" size="32 32" center="0 0" scale="12" oversample="2" filter="1.0" sld_render_enabled="1" sld_render_shadow_type="OFF" post_symmetry_type="Y_AXIS">
  <xform weight="1" color="0.2" coefs="1 0 0 1 0 0" linear3D="1" /><palette count="256" format="RGB">{pal}</palette>
</flame>"#
        );
        prop_assert!(solid_still::prepare(&solid_axis, StillContract::LINUX_CORPUS).is_err());

        // 2. Wave A: color_type="CYCLIC" matches exact `(prev + symmetry) % 1.0` wrap into [0, 1)
        //    and explicitly exercises both positive and negative wrap boundaries (distinguishing from Diffusion).
        let cyc_xml = format!(
            r#"<flame name="cyc" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0" quality="2" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.04">
  <xform weight="1" color="0.73" color_type="CYCLIC" symmetry="{cyc_sym}" coefs="0 0 0 0 {ax} {ay}" yzCoefs="1 0 0 0 0 {az}" linear3D="1" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
        );
        let cyc_sc = scene::parse(&cyc_xml).expect("parse CYCLIC");
        let mut cyc_sampler = Sampler::new(&cyc_sc, 32, 32);
        let mut prev_c = cyc_sampler.step().color;
        prop_assert!((0.0..1.0).contains(&prev_c), "CYCLIC color {prev_c} outside [0, 1)");
        for _ in 0..7 {
            let c = cyc_sampler.step().color;
            let mut exp_c = (prev_c + cyc_sym) % 1.0;
            if exp_c < 0.0 {
                exp_c += 1.0;
            }
            prop_assert_eq!(
                c.to_bits(),
                exp_c.to_bits(),
                "CYCLIC step mismatch for sym={}",
                cyc_sym
            );
            prop_assert!((0.0..1.0).contains(&c), "CYCLIC color {c} outside [0, 1)");
            prev_c = c;
        }
        for sym_witness in [0.6_f64, -0.6_f64] {
            let w_xml = format!(
                r#"<flame name="cw" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0">
  <xform weight="1" color="0.73" color_type="CYCLIC" symmetry="{sym_witness}" coefs="0 0 0 0 0.5 0.5" linear3D="1" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
            );
            let w_sc = scene::parse(&w_xml).unwrap();
            let mut ws = Sampler::new(&w_sc, 32, 32);
            let mut p0 = ws.step().color;
            let mut saw_wrap = false;
            for _ in 0..5 {
                let p1 = ws.step().color;
                if (sym_witness > 0.0 && p0 + sym_witness >= 1.0)
                    || (sym_witness < 0.0 && p0 + sym_witness < 0.0)
                {
                    saw_wrap = true;
                }
                let mut exp = (p0 + sym_witness) % 1.0;
                if exp < 0.0 {
                    exp += 1.0;
                }
                prop_assert_eq!(p1.to_bits(), exp.to_bits());
                p0 = p1;
            }
            prop_assert!(saw_wrap, "CYCLIC witness sym={sym_witness} must cross wrap boundary");
        }

        // 3. Wave A: Apophysis <color> entries populate the requested slot, default unset slots to [0, 0, 0],
        //    and fail closed on 0-byte adjacent <color/><color/> siblings.
        let sparse_xml = format!(
            r#"<flame name="c" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0">
  <xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1" />
  <color index="{color_idx}" rgb="{} {} {}" />
</flame>"#,
            rgb_ch[0], rgb_ch[1], rgb_ch[2]
        );
        let sparse_sc = scene::parse(&sparse_xml).expect("parse sparse <color>");
        prop_assert_eq!(sparse_sc.layers[0].palette[color_idx], rgb_ch);
        prop_assert_eq!(sparse_sc.layers[0].palette[0], [0, 0, 0]);
        let adjacent_xml = sparse_xml.replace(
            &format!(r#"<color index="{color_idx}" rgb="{} {} {}" />"#, rgb_ch[0], rgb_ch[1], rgb_ch[2]),
            &format!(
                r#"<color index="0" rgb="1 2 3" /><color index="{color_idx}" rgb="{} {} {}" />"#,
                rgb_ch[0], rgb_ch[1], rgb_ch[2]
            ),
        );
        prop_assert!(scene::parse(&adjacent_xml).is_err());

        // 4. Wave A: solid GRADIENT_2X2 / GRADIENT_2X2_C canonical quoting & literal-space split + small-dim safety.
        let solid_grad = format!(
            r#"<flame name="sg" size="32 32" center="0 0" scale="12" oversample="2" filter="1.0" sld_render_enabled="1" background_type="GRADIENT_2X2_C" background_ul="0.1 0.2 0.3" background_ur="0.4 0.5 0.6" background_ll="0.2 0.3 0.4" background_lr="0.5 0.6 0.7" background_cc="0.3 0.4 0.5" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
        );
        prop_assert!(crate::pixel_xml::resolve(&solid_grad, false).is_ok());
        prop_assert!(crate::pixel_xml::resolve(
            &solid_grad.replace(r#"background_cc="0.3 0.4 0.5""#, "background_cc='0.3 0.4 0.5'"),
            false,
        )
        .is_err());
        prop_assert!(crate::pixel_xml::resolve(
            &solid_grad.replace(r#"background_cc="0.3 0.4 0.5""#, r#"background_cc="0.3  0.4 0.5""#),
            false,
        )
        .is_err());
        // Small-dim zero-divisor parity: 1x1 GRADIENT_2X2 and 2x2/3x3 GRADIENT_2X2_C never panic and yield [0,0,0] at (0,0).
        let corners = [rgb_ch, [10, 20, 30], [40, 50, 60], [70, 80, 90]];
        prop_assert_eq!(crate::solid_pixels::gradient_color_at(corners, None, 0, 0, 1, 1), [0, 0, 0]);
        prop_assert_eq!(crate::solid_pixels::gradient_color_at(corners, Some(rgb_ch), 0, 0, 2, 2), [0, 0, 0]);
        prop_assert_eq!(crate::solid_pixels::gradient_color_at(corners, Some(rgb_ch), 0, 0, 3, 3), [0, 0, 0]);

        // 5. Wave B/C/D: Mandelbrot aggregate budgets (instances, total max_points, total iter) + checkerboard_wf overflow guard.
        prop_assert!(scene::parse(&mk_ord(
            "",
            r#"mandelbrot="0.5" mandelbrot_max_points="60000" mandelbrot#1#="0.5" mandelbrot#1#_max_points="60000""#,
        ))
        .is_err());
        prop_assert!(scene::parse(&mk_ord(
            "",
            r#"mandelbrot="0.5" mandelbrot_iter="6000" mandelbrot#1#="0.5" mandelbrot#1#_iter="6000""#,
        ))
        .is_err());
        prop_assert!(scene::parse(&mk_ord(
            "",
            r#"checkerboard_wf="0.5" checkerboard_wf_checker_color1="0.1" checkerboard_wf_checker_color2="0.2" checkerboard_wf_side_color="0.3" checkerboard_wf_checker_size="1e-12""#,
        ))
        .is_err());

        // 6. dc_gnarly mode 7 vs mode 8 exact analytical formulas (no coincidence risk) + fixed witness separation.
        {
            let sc7 = scene::parse(&mk_ord(
                "",
                &format!(r#"dc_gnarly="{amt}" dc_gnarly_mode="7" dc_gnarly_blur="0""#),
            ))
            .unwrap();
            let sc8 = scene::parse(&mk_ord(
                "",
                &format!(r#"dc_gnarly="{amt}" dc_gnarly_mode="8" dc_gnarly_blur="0""#),
            ))
            .unwrap();
            let p7 = Sampler::new(&sc7, 32, 32).step().point;
            let p8 = Sampler::new(&sc8, 32, 32).step().point;
            let (fx1, fx2, fx3, sx) = (3.5_f64, 2.0_f64, 5.0_f64, 0.05_f64);
            let (fy1, fy2, fy3, sy) = (3.5_f64, 2.0_f64, 5.0_f64, 0.05_f64);
            let t7x = fx2 * (ay + crate::fast_sin::cos(fx3 * ay));
            let t7y = fy2 * (ax + crate::fast_sin::cos(fy3 * ax));
            let x1_7 = crate::fast_sin::sin(fx1 * ay + crate::fast_sin::sin(t7x * t7x)) * sx;
            let y1_7 = crate::fast_sin::sin(fy1 * ax + crate::fast_sin::sin(t7y * t7y)) * sy;
            prop_assert_eq!(p7[0].to_bits(), (amt * (ax + x1_7) / 2.0).to_bits());
            prop_assert_eq!(p7[1].to_bits(), (amt * (ay + y1_7) / 2.0).to_bits());

            let t8x = fx2 * (ax + crate::fast_sin::cos(fx3 * ay));
            let t8y = fy2 * (ay + crate::fast_sin::cos(fy3 * ax));
            let x1_8 = crate::fast_sin::sin(fx1 * ay + crate::fast_sin::sin(t8x * t8x)) * sx;
            let y1_8 = crate::fast_sin::sin(fy1 * ax + crate::fast_sin::sin(t8y * t8y)) * sy;
            prop_assert_eq!(p8[0].to_bits(), (amt * (ax + x1_8) / 2.0).to_bits());
            prop_assert_eq!(p8[1].to_bits(), (amt * (ay + y1_8) / 2.0).to_bits());

            let w_xml = |mode: i32| {
                format!(
                    r#"<flame name="g" size="32 32" center="0 0" scale="12" oversample="1" filter="0.0">
  <xform weight="1" color="0.25" symmetry="0" coefs="0 0 0 0 0.7 -0.3" dc_gnarly="1" dc_gnarly_mode="{mode}" dc_gnarly_blur="0" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
                )
            };
            let wp7 = Sampler::new(&scene::parse(&w_xml(7)).unwrap(), 32, 32).step().point;
            let wp8 = Sampler::new(&scene::parse(&w_xml(8)).unwrap(), 32, 32).step().point;
            prop_assert!(
                (wp7[0] - wp8[0]).abs() > 1e-4 || (wp7[1] - wp8[1]).abs() > 1e-4,
                "dc_gnarly mode 7 and mode 8 collapsed on fixed witness: {wp7:?} vs {wp8:?}"
            );
        }

        // 7. rings2 32-bit wrapping multiply k.wrapping_mul(2) at dx = SMALL_EPSILON (val = 0) & large radius.
        let r2 = cluster_v3_p3::rings2([30.0, 0.0], 1.0e-300_f64.max(1.0e-8), 1.0).unwrap();
        let dx = 1.0e-8_f64;
        let l = crate::fast_sqrt::sqrt(30.0 * 30.0) + 1.0e-300;
        let k = ((l / dx + 1.0) / 2.0) as i32; // saturates i32::MAX -> wrapping_mul(2) == -2!
        let exp_r = 2.0 - dx * (f64::from(k.wrapping_mul(2)) / l + 1.0);
        prop_assert_eq!(r2[0].to_bits(), (exp_r * 30.0).to_bits());

        // 8. bulge FastMath.sqrt law & glitchy1 (angle / 180.0) * PI deg-to-rad order.
        let bulge_sc = scene::parse(&mk_ord("", &format!(r#"bulge="{amt}" bulge_N="2""#))).unwrap();
        let bp = Sampler::new(&bulge_sc, 32, 32).step().point;
        let br = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
        let brn = crate::java_half_power::java_pow(br, 2.0);
        prop_assert_eq!(bp[0].to_bits(), (amt * (brn * ax / br)).to_bits());
        prop_assert_eq!(bp[1].to_bits(), (amt * (brn * ay / br)).to_bits());

        let g1_sc = scene::parse(&mk_ord("", &format!(r#"glitchy1="{amt}" glitchy1_angle="{angle_deg}""#))).unwrap();
        let crate::scene::VariationKind::Glitchy1(g1) =
            g1_sc.layers[0].transforms[0].variations[0].kind
        else {
            prop_assert!(false, "expected Glitchy1");
            unreachable!();
        };
        let rad = (angle_deg / 180.0) * std::f64::consts::PI;
        prop_assert_eq!(g1.h.to_bits(), crate::fast_sin::sin(rad).to_bits());
        prop_assert_eq!(g1.k.to_bits(), crate::fast_sin::cos(rad).to_bits());

        // 9. Weighting-field init-cached base amount for hourglass3D, idisc, and even-parity npolar
        //    vs effective weighted amount for idisc/npolar preserve_z.
        let wf_on = format!(
            r#"wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_var_amount_intensity="{wf_intensity}""#
        );
        let hg_plain = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"hourglass3D="{amt}" hourglass3D_maxheight="2.0""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let hg_wf = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"hourglass3D="{amt}" hourglass3D_maxheight="2.0" {wf_on}"#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        prop_assert_eq!(hg_plain[0].to_bits(), hg_wf[0].to_bits());
        prop_assert_eq!(hg_plain[1].to_bits(), hg_wf[1].to_bits());

        let id_plain = Sampler::new(
            &scene::parse(&mk_ord(r#"preserve_z="1""#, &format!(r#"idisc="{amt}""#))).unwrap(),
            32,
            32,
        )
        .step();
        let id_wf = Sampler::new(
            &scene::parse(&mk_ord(r#"preserve_z="1""#, &format!(r#"idisc="{amt}" {wf_on}"#))).unwrap(),
            32,
            32,
        )
        .step();
        prop_assert_eq!(id_plain.point[0].to_bits(), id_wf.point[0].to_bits());
        prop_assert_eq!(id_plain.point[1].to_bits(), id_wf.point[1].to_bits());
        // If wfield actually evaluated nonzero at (ax, ay, az), preserve_z must differ.
        let wf_sample = crate::weighting_field::sample_noise(
            crate::weighting_field::NoiseKind::Value,
            [ax, ay, az],
            1337,
            1.0,
        );
        if wf_sample.abs() > 1e-4 {
            prop_assert_ne!(id_plain.z.to_bits(), id_wf.z.to_bits());
        }

        // 10. pixel_flow bare aliases match prefixed names and fail closed when orphaned;
        //     all 6 randomized-default variations fail closed when required params are omitted.
        let pf_pref = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"pixel_flow="{amt}" pixel_flow_angle="{angle_deg}" pixel_flow_seed="9""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let pf_bare = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"pixel_flow="{amt}" angle="{angle_deg}" seed="9""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        prop_assert_eq!(pf_pref[0].to_bits(), pf_bare[0].to_bits());
        prop_assert_eq!(pf_pref[1].to_bits(), pf_bare[1].to_bits());
        prop_assert!(scene::parse(&mk_ord("", r#"linear3D="1" angle="45""#)).is_err());
        for omitted in [
            r#"pRose3D="0.5""#,
            r#"checkerboard_wf="0.5""#,
            r#"juliascope3Db="0.5""#,
            r#"hourglass3D="0.5""#,
            r#"jubiQ="0.5""#,
            r#"julia3Dq="0.5""#,
        ] {
            prop_assert!(scene::parse(&mk_ord("", omitted)).is_err(), "{omitted} must fail closed");
        }
    }

    #[test]
    fn v4_pr4_parity_wave_2450_and_hot_path_invariants(
        ax in -1.2f64..=1.2,
        ay in -1.2f64..=1.2,
        az in -0.8f64..=0.8,
        amt in 0.25f64..=1.5,
        pow_x in 0.5f64..=2.5,
        pow_y in 0.5f64..=2.5,
        radius in 0.35f64..=0.95,
        oversample in 1usize..=2,
        seed in 1i64..=5000,
    ) {
        prop_assume!(
            ax.abs() > 0.12
                && ay.abs() > 0.12
                && az.abs() > 0.12
                && (crate::fast_sin::sin(2.0 * ax) - crate::fast_sin::sin(ax)).abs() > 0.05
        );
        let pal = (0..256)
            .map(|i| format!("{:02X}{:02X}{:02X}", i, (i * 3) & 255, (255 - i) & 255))
            .collect::<String>();
        let mk_ord = |root_extra: &str, xattrs: &str| {
            format!(
                r#"<flame name="v4p4" size="32 32" center="0 0" scale="10" oversample="1" filter="0.0" {root_extra}>
  <xform weight="1" color="0.5" symmetry="0" coefs="0 0 0 0 {ax} {ay}" yzCoefs="1 0 0 0 0 {az}" {xattrs} />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
            )
        };

        // 1. Wave A filter kernels (`Hermite`, `BSpline`, `CatRom`, `SinePow10`): exact
        //    symmetry, normalization to `oversample^2`, sharpens() contract, non-negative weights
        //    for smoothing kernels, plus discriminating center-peak & CatRom negative side-lobe checks.
        for (kernel, expect_sharpens) in [
            (crate::filter::PrimaryKernel::Hermite, false),
            (crate::filter::PrimaryKernel::BSpline, false),
            (crate::filter::PrimaryKernel::CatRom, true),
            (crate::filter::PrimaryKernel::SinePow10, false),
        ] {
            prop_assert_eq!(kernel.sharpens(), expect_sharpens);
            let k = kernel.build(radius, oversample);
            prop_assert!(k.size >= 1 && k.size % 2 == 1);
            prop_assert_eq!(k.weights.len(), k.size * k.size);
            let sum: f64 = k.weights.iter().sum();
            let expected_sum = (oversample * oversample) as f64;
            prop_assert!(
                (sum - expected_sum).abs() <= 1e-12,
                "kernel weights sum={sum} != {expected_sum} for radius={radius} os={oversample}"
            );
            let mid = k.size / 2;
            let center_w = k.weights[mid * k.size + mid];
            let corner_w = k.weights[0];
            if k.size > 1 {
                prop_assert!(
                    center_w > corner_w,
                    "filter kernel must peak at center ({center_w} <= corner {corner_w})"
                );
            }
            for y in 0..k.size {
                for x in 0..k.size {
                    let w = k.weights[y * k.size + x];
                    let w_mx = k.weights[y * k.size + (k.size - 1 - x)];
                    let w_my = k.weights[(k.size - 1 - y) * k.size + x];
                    prop_assert!((w - w_mx).abs() <= 1e-14);
                    prop_assert!((w - w_my).abs() <= 1e-14);
                    if !expect_sharpens {
                        prop_assert!(w >= -1e-15, "smoothing kernel had negative weight {w}");
                    }
                }
            }
        }
        // CatRom at radius=0.8, oversample=1 MUST exhibit a strictly negative sharpening side lobe.
        let catrom_k = crate::filter::PrimaryKernel::CatRom.build(0.8, 1);
        prop_assert!(
            catrom_k.weights.iter().any(|&w| w < -1e-4),
            "CatRom sharpening kernel must have negative side lobes"
        );

        // 2. Wave A `cam_dof_area >= 0` exact boundary (`0.0` and `2.5` accepted; `-1e-6` rejected),
        //    `<bgxform>` visible background rendering difference vs omitted control + parser
        //    negatives, and scoped 4-class GLSL spaced-attr normalization across Red/Green/Blue
        //    + indexed `#1#` parsed back through `roxmltree`.
        let solid_dof = |area_str: &str| {
            SOLID_BASE.replacen(
                "sld_render_enabled=\"1\"",
                &format!(
                    "sld_render_enabled=\"1\" cam_dof=\"0.1\" new_dof=\"1\" cam_dof_area=\"{area_str}\" cam_dof_exponent=\"2.0\""
                ),
                1,
            )
        };
        prop_assert!(crate::validate_solid_still(&solid_dof("0.0"), 32, 32, 1, 1, 1, true, true).is_ok());
        prop_assert!(crate::validate_solid_still(&solid_dof("2.5"), 32, 32, 1, 1, 1, true, true).is_ok());
        let neg_dof = crate::validate_solid_still(&solid_dof("-0.000001"), 32, 32, 1, 1, 1, true, true);
        prop_assert!(
            matches!(&neg_dof, Err(e) if e.contains("unsupported focus area")),
            "negative cam_dof_area must fail closed with focus area error, got {neg_dof:?}"
        );

        let bgx_xml = format!(
            r#"<jwf-flame name="bgx" size="16 16" center="0 0" scale="10" oversample="1" filter="0.0" background="0 0 0" background_type="SINGLE_COLOR" shading_blurFade="0.5" shading_lightPosX_0="1.5" bpm="120">
  <layer weight="1" density="1">
    <xform weight="1" color="0.5" symmetry="0" coefs="0 0 0 0 {ax} {ay}" linear3D="1" />
    <bgxform weight="1" color_type="NONE" coefs="1 0 0 1 0 0" swirl3D_wf="1" />
    <palette count="256" format="RGB">{pal}</palette>
  </layer>
</jwf-flame>"#
        );
        let bgx_no_bg_xml = bgx_xml.replace(
            r#"<bgxform weight="1" color_type="NONE" coefs="1 0 0 1 0 0" swirl3D_wf="1" />"#,
            "",
        );
        let bgx_sc = scene::parse(&bgx_xml).unwrap();
        let no_bgx_sc = scene::parse(&bgx_no_bg_xml).unwrap();
        let rgb_with_bgx = crate::render(&bgx_sc, 16, 16, 1).unwrap();
        let rgb_without_bgx = crate::render(&no_bgx_sc, 16, 16, 1).unwrap();
        prop_assert_ne!(
            rgb_with_bgx,
            rgb_without_bgx,
            "<bgxform> must visibly alter rendered background pixels vs omitted control"
        );
        let bgx_bad = bgx_xml.replace(r#"swirl3D_wf="1""#, r#"linear3D="1""#);
        prop_assert!(scene::parse(&bgx_bad).is_err());
        let non_canon_shading = bgx_xml.replace(
            r#"shading_lightPosX_0="1.5""#,
            "shading_lightPosX_0='1.5'",
        );
        prop_assert!(scene::parse(&non_canon_shading).is_err());

        for glsl in [
            "glsl_kaleidocomplex",
            "glsl_kaliset2",
            "glsl_squares",
            "glsl_acrilic",
        ] {
            let raw_glsl = format!(
                r#"<xform {glsl}="1" {glsl}_Red Fac.="1.25" {glsl}_Green Fac.="0.5" {glsl}_Blue Fac.="0.75" {glsl}#1#="0.5" {glsl}#1#_Green Fac.="0.25"/>"#
            );
            let norm = crate::indexed_xml::normalize_indexed_attrs(&raw_glsl).unwrap();
            let doc = roxmltree::Document::parse(&norm).unwrap();
            let elem = doc.root_element();
            prop_assert_eq!(elem.attribute(format!("{glsl}_Red_Fac.").as_str()), Some("1.25"));
            prop_assert_eq!(elem.attribute(format!("{glsl}_Green_Fac.").as_str()), Some("0.5"));
            prop_assert_eq!(elem.attribute(format!("{glsl}_Blue_Fac.").as_str()), Some("0.75"));
            let has_indexed_green = elem.attributes().any(|a| {
                a.name().ends_with("_Green_Fac.")
                    && a.value() == "0.25"
                    && a.name() != format!("{glsl}_Green_Fac.")
            });
            prop_assert!(
                has_indexed_green,
                "indexed GLSL Green Fac. missing from normalized XML: {norm}"
            );
        }
        prop_assert!(
            scene::parse(&mk_ord("", r#"linear3D="1" linear3D_Red Fac.="1.0""#)).is_err()
        );
        prop_assert!(
            scene::parse(&mk_ord("", r#"linear3D#1#="1" linear3D#1#_foo.bar="1.0""#)).is_err()
        );

        // 3. Wave A generalized `fx_priority` overrides: pre (-1) vs normal (0) vs post (1)
        //    produce distinct exact analytical formulas with `linear3D="2"`, plus explicit
        //    `post_log_tile2_fx_priority="0"` overrides a post-default variation into normal stage,
        //    and invalid priorities fail closed.
        let p_pre = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"sinusoidal="{amt}" sinusoidal_fx_priority="-1" linear3D="2""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let p_norm = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"sinusoidal="{amt}" sinusoidal_fx_priority="0" linear3D="2""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let p_post = Sampler::new(
            &scene::parse(&mk_ord("", &format!(r#"linear3D="2" sinusoidal="{amt}" sinusoidal_fx_priority="1""#))).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let exp_pre_x = 2.0 * (ax + amt * crate::fast_sin::sin(ax));
        let exp_norm_x = 2.0 * ax + amt * crate::fast_sin::sin(ax);
        let exp_post_x = 2.0 * ax + amt * crate::fast_sin::sin(2.0 * ax);
        prop_assert!((p_pre[0] - exp_pre_x).abs() <= 1e-11 * (1.0 + exp_pre_x.abs()));
        prop_assert!((p_norm[0] - exp_norm_x).abs() <= 1e-11 * (1.0 + exp_norm_x.abs()));
        prop_assert!((p_post[0] - exp_post_x).abs() <= 1e-11 * (1.0 + exp_post_x.abs()));
        prop_assert!((p_pre[0] - p_norm[0]).abs() > 1e-3);
        prop_assert!((p_post[0] - p_norm[0]).abs() > 1e-4);

        let pb_pre = Sampler::new(
            &scene::parse(&mk_ord("", r#"pre_blur="0.5" linear3D="2""#)).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        let pb_norm = Sampler::new(
            &scene::parse(&mk_ord("", r#"pre_blur="0.5" pre_blur_fx_priority="0" linear3D="2""#)).unwrap(),
            32,
            32,
        )
        .step()
        .point;
        prop_assert_ne!(
            [pb_pre[0].to_bits(), pb_pre[1].to_bits()],
            [pb_norm[0].to_bits(), pb_norm[1].to_bits()],
            "explicit fx_priority=\"0\" on pre_blur must differ from default pre stage"
        );
        for bad_prio in ["-2", "2", "abc"] {
            let bad_xml = mk_ord("", &format!(r#"sinusoidal="1" sinusoidal_fx_priority="{bad_prio}""#));
            prop_assert!(scene::parse(&bad_xml).is_err());
        }

        // 4. PR 1 Wave B non-trivial analytical & symmetry laws (`linearT`, `stripfit` inside &
        //    outside strip, `hex_modulus` oddness + wrapping, `tanhq` oddness + real-axis tanh).
        let lt_s = Sampler::new(
            &scene::parse(&mk_ord(
                r#"preserve_z="1""#,
                &format!(r#"linearT="{amt}" linearT_powX="{pow_x}" linearT_powY="{pow_y}""#),
            ))
            .unwrap(),
            32,
            32,
        )
        .step();
        let exp_ltx = amt * ax.signum() * ax.abs().powf(pow_x);
        let exp_lty = amt * ay.signum() * ay.abs().powf(pow_y);
        prop_assert!((lt_s.point[0] - exp_ltx).abs() <= 1e-11 * (1.0 + exp_ltx.abs()));
        prop_assert!((lt_s.point[1] - exp_lty).abs() <= 1e-11 * (1.0 + exp_lty.abs()));
        prop_assert_eq!(lt_s.z.to_bits(), (amt * az).to_bits());

        let mk_sign = |sx: f64, sy: f64, sz: f64, xattrs: &str| {
            format!(
                r#"<flame name="sym" size="32 32" center="0 0" scale="10" oversample="1" filter="0.0" preserve_z="1">
  <xform weight="1" color="0.5" symmetry="0" coefs="0 0 0 0 {sx} {sy}" yzCoefs="1 0 0 0 0 {sz}" {xattrs} />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
            )
        };
        let ay_in = ay * 0.5;
        let sf_in = Sampler::new(
            &scene::parse(&mk_sign(ax, ay_in, az, &format!(r#"stripfit="{amt}" stripfit_dx="1.0""#))).unwrap(),
            32,
            32,
        )
        .step();
        prop_assert!((sf_in.point[0] - amt * ax).abs() <= 1e-12);
        prop_assert!((sf_in.point[1] - amt * ay_in).abs() <= 1e-12);
        prop_assert_eq!(sf_in.z.to_bits(), (amt * az).to_bits());

        let ay_out = ay.abs() + 1.5;
        let sf_out = Sampler::new(
            &scene::parse(&mk_sign(ax, ay_out, az, &format!(r#"stripfit="{amt}" stripfit_dx="1.0""#))).unwrap(),
            32,
            32,
        )
        .step();
        let fity = (ay_out + 1.0) % 2.0;
        let exp_sfox = amt * ax + (ay_out - fity + 1.0) * -0.5;
        let exp_sfoy = amt * (-1.0 + fity);
        prop_assert!((sf_out.point[0] - exp_sfox).abs() <= 1e-11 * (1.0 + exp_sfox.abs()));
        prop_assert!((sf_out.point[1] - exp_sfoy).abs() <= 1e-11 * (1.0 + exp_sfoy.abs()));

        let hm_pos = Sampler::new(&scene::parse(&mk_sign(ax, ay, az, &format!(r#"hex_modulus="{amt}""#))).unwrap(), 32, 32).step().point;
        let hm_neg = Sampler::new(&scene::parse(&mk_sign(-ax, -ay, az, &format!(r#"hex_modulus="{amt}""#))).unwrap(), 32, 32).step().point;
        prop_assert!((hm_pos[0] + hm_neg[0]).abs() <= 1e-11);
        prop_assert!((hm_pos[1] + hm_neg[1]).abs() <= 1e-11);
        let hm_wrap = Sampler::new(&scene::parse(&mk_sign(2.5, 1.5, 0.0, &format!(r#"hex_modulus="{amt}""#))).unwrap(), 32, 32).step().point;
        let wrap_r = hm_wrap[0].hypot(hm_wrap[1]);
        prop_assert!(
            wrap_r < amt * 1.1 && wrap_r > 1e-4,
            "hex_modulus(2.5, 1.5) must wrap into bounded non-zero hex cell, got {hm_wrap:?}"
        );

        let tq_pos = Sampler::new(&scene::parse(&mk_sign(ax, ay, az, &format!(r#"tanhq="{amt}""#))).unwrap(), 32, 32).step();
        let tq_neg = Sampler::new(&scene::parse(&mk_sign(-ax, -ay, -az, &format!(r#"tanhq="{amt}""#))).unwrap(), 32, 32).step();
        prop_assert!((tq_pos.point[0] + tq_neg.point[0]).abs() <= 1e-11);
        prop_assert!((tq_pos.point[1] + tq_neg.point[1]).abs() <= 1e-11);
        prop_assert!((tq_pos.z + tq_neg.z).abs() <= 1e-11);
        let tq_cplx = Sampler::new(&scene::parse(&mk_sign(ax, ay, 0.0, &format!(r#"tanhq="{amt}""#))).unwrap(), 32, 32).step();
        let inv_q2 = amt / (ax * ax + ay * ay);
        let exp_tx = 0.5 * (2.0 * ax).sinh() * inv_q2;
        let exp_ty = 0.5 * (2.0 * ay).sin() * inv_q2;
        prop_assert!(
            (tq_cplx.point[0] - exp_tx).abs() <= 1e-9 * (1.0 + exp_tx.abs())
                && (tq_cplx.point[1] - exp_ty).abs() <= 1e-9 * (1.0 + exp_ty.abs())
                && tq_cplx.z.abs() <= 1e-12,
            "tanhq on complex plane (ax, ay, 0) must match 0.5*(sinh(2a), sin(2b))*amt/(a^2+b^2): got=({:?}, {}) exp=({exp_tx}, {exp_ty}, 0)",
            tq_cplx.point,
            tq_cplx.z
        );

        // 5. PR 3 CPU hot-loop inline variations (ALL 8: `linear3D`, `linear`, `bubble`, `spherical`,
        //    `spherical3D`, `swirl`, `sinusoidal`, `waves22`) match independent analytical
        //    formulas with BOTH `preserve_z="0"` and `preserve_z="1"`.
        let r2 = ax * ax + ay * ay;
        let r3_2 = r2 + az * az;
        let b_rad = r2 / 4.0 + 1.0;
        let b_z = amt * (2.0 / b_rad - 1.0);
        let (sin_r2, cos_r2) = (crate::fast_sin::sin(r2), crate::fast_sin::cos(r2));
        let w22_x = amt * (ax + crate::fast_sin::sin(ay * 2.0).powi(2) * 0.2);
        let w22_y = amt * (ay + crate::fast_sin::sin(ax * 3.0).powi(2) * 0.3);
        let inline_checks: [(String, [f64; 2], f64, f64); 8] = [
            (format!(r#"linear3D="{amt}""#), [amt * ax, amt * ay], amt * az, amt * az),
            (format!(r#"linear="{amt}""#), [amt * ax, amt * ay], 0.0, amt * az),
            (format!(r#"bubble="{amt}""#), [amt * ax / b_rad, amt * ay / b_rad], b_z, b_z),
            (
                format!(r#"spherical="{amt}""#),
                [amt * ax / (r2 + 1.0e-300), amt * ay / (r2 + 1.0e-300)],
                0.0,
                amt * az,
            ),
            (
                format!(r#"spherical3D="{amt}""#),
                [amt * ax / (r3_2 + 1.0e-300), amt * ay / (r3_2 + 1.0e-300)],
                amt * az / (r3_2 + 1.0e-300),
                amt * az / (r3_2 + 1.0e-300),
            ),
            (
                format!(r#"swirl="{amt}""#),
                [amt * (ax * sin_r2 - ay * cos_r2), amt * (ax * cos_r2 + ay * sin_r2)],
                0.0,
                amt * az,
            ),
            (
                format!(r#"sinusoidal="{amt}""#),
                [amt * crate::fast_sin::sin(ax), amt * crate::fast_sin::sin(ay)],
                0.0,
                amt * az,
            ),
            (
                format!(r#"waves22="{amt}" waves22_scalex="0.2" waves22_scaley="0.3" waves22_freqx="2" waves22_freqy="3" waves22_modex="0" waves22_modey="0" waves22_powerx="2" waves22_powery="2""#),
                [w22_x, w22_y],
                0.0,
                amt * az,
            ),
        ];
        for (xattrs, exp_xy, exp_z0, exp_z1) in inline_checks {
            let s0 = Sampler::new(&scene::parse(&mk_ord(r#"preserve_z="0""#, &xattrs)).unwrap(), 32, 32).step();
            let s1 = Sampler::new(&scene::parse(&mk_ord(r#"preserve_z="1""#, &xattrs)).unwrap(), 32, 32).step();
            prop_assert!((s0.point[0] - exp_xy[0]).abs() <= 1e-11 * (1.0 + exp_xy[0].abs()));
            prop_assert!((s0.point[1] - exp_xy[1]).abs() <= 1e-11 * (1.0 + exp_xy[1].abs()));
            prop_assert!((s0.z - exp_z0).abs() <= 1e-11 * (1.0 + exp_z0.abs()));
            prop_assert!((s1.point[0] - exp_xy[0]).abs() <= 1e-11 * (1.0 + exp_xy[0].abs()));
            prop_assert!((s1.point[1] - exp_xy[1]).abs() <= 1e-11 * (1.0 + exp_xy[1].abs()));
            prop_assert!((s1.z - exp_z1).abs() <= 1e-11 * (1.0 + exp_z1.abs()));
        }

        // 6. PR 3 `has_pre`/`has_post` stage-skip equivalence & NON-COMMUTING stage placement:
        //    identity `pre_zscale="1"` + `post_zscale_wf="1"` matches omitted stages bit-for-bit,
        //    while non-commuting `spherical3D="1"` distinguishes `pre_zscale="2"` (changes r3^2!)
        //    from `post_zscale_wf="2"` (scales z only after spherical3D!).
        let s_plain = Sampler::new(&scene::parse(&mk_ord(r#"preserve_z="1""#, r#"spherical3D="1""#)).unwrap(), 32, 32).step();
        let s_ident = Sampler::new(
            &scene::parse(&mk_ord(r#"preserve_z="1""#, r#"pre_zscale="1" spherical3D="1" post_zscale_wf="1""#)).unwrap(),
            32,
            32,
        )
        .step();
        prop_assert_eq!(s_plain.point[0].to_bits(), s_ident.point[0].to_bits());
        prop_assert_eq!(s_plain.point[1].to_bits(), s_ident.point[1].to_bits());
        prop_assert_eq!(s_plain.z.to_bits(), s_ident.z.to_bits());

        let s_pre2 = Sampler::new(&scene::parse(&mk_ord(r#"preserve_z="1""#, r#"pre_zscale="2" spherical3D="1""#)).unwrap(), 32, 32).step();
        let s_post2 = Sampler::new(&scene::parse(&mk_ord(r#"preserve_z="1""#, r#"spherical3D="1" post_zscale_wf="2""#)).unwrap(), 32, 32).step();
        let r3_pre2 = ax * ax + ay * ay + (2.0 * az) * (2.0 * az) + 1.0e-300;
        prop_assert!((s_pre2.point[0] - ax / r3_pre2).abs() <= 1e-11 * (1.0 + (ax / r3_pre2).abs()));
        prop_assert!((s_post2.point[0] - ax / (r3_2 + 1.0e-300)).abs() <= 1e-11 * (1.0 + (ax / r3_2).abs()));
        prop_assert!((s_post2.z - 2.0 * az / (r3_2 + 1.0e-300)).abs() <= 1e-11 * (1.0 + (2.0 * az / r3_2).abs()));
        prop_assert!((s_pre2.point[0] - s_post2.point[0]).abs() > 1e-4);

        // 7. PR 3 single-orbit fast path + fused non-sharpen `shade_row`: non-empty repeatable 1T
        //    and 4T renders with distinct per-thread streams (`r1a != r4a`, proving `threads=4`
        //    actually spawns distinct multi-thread worker streams).
        let hot_xml = format!(
            r#"<flame name="hot" size="24 18" center="0 0" scale="8" quality="2" oversample="1" filter="0.6" filter_kernel="GAUSSIAN" brightness="4" gamma="4" gamma_threshold="0.04" vibrancy="1" preserve_z="1" background="0 0 0" background_type="SINGLE_COLOR" bg_transparency="0">
  <xform weight="1" color="0.2" coefs="0.5 0.1 -0.1 0.5 -0.2 0.1" linear3D="0.5" swirl="0.3" waves22="0.2" waves22_scalex="0.2" waves22_scaley="0.2" waves22_freqx="2" waves22_freqy="2" waves22_modex="0" waves22_modey="0" waves22_powerx="2" waves22_powery="2"/>
  <xform weight="1" color="0.8" coefs="0.5 -0.1 0.1 0.5 0.2 -0.1" linear3D="0.8"/>
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
        );
        let hot_sc = scene::parse(&hot_xml).unwrap();
        let req = crate::RenderRequest::from_scene(&hot_sc, 24, 18, 2, seed)
            .resolve(&hot_sc)
            .unwrap();
        let r1a = req.render_threads(1).unwrap();
        let r1b = req.render_threads(1).unwrap();
        let r4a = req.render_threads(4).unwrap();
        let r4b = req.render_threads(4).unwrap();
        prop_assert_eq!(r1a.len(), 24 * 18 * 3);
        prop_assert_eq!(&r1a, &r1b);
        prop_assert_eq!(&r4a, &r4b);
        prop_assert!(r1a.iter().any(|&b| b > 0), "1T hot-path render must be non-empty");
        prop_assert!(r4a.iter().any(|&b| b > 0), "4T hot-path render must be non-empty");
        prop_assert_ne!(&r1a, &r4a, "4T worker streams must not silently collapse to 1T");
    }
}
