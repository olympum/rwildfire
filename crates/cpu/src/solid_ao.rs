// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 AOCalculator (Andreas Maschke, LGPL-2.1-or-later).
use crate::{
    fast_atan::atan2,
    fast_sin::{cos, sin},
    fast_sqrt::sqrt,
    marsaglia::Marsaglia,
};

pub(crate) use crate::fast_pow::exp;

pub(crate) struct AoSettings {
    pub(crate) search_radius: f64,
    pub(crate) blur_radius: f64,
    pub(crate) falloff: f64,
    pub(crate) radial_samples: usize,
    pub(crate) azimuth_samples: usize,
}

#[allow(dead_code)]
pub(crate) fn calculate(
    width: usize,
    height: usize,
    depth: &[f32],
    normals: &[[f32; 3]],
    settings: &AoSettings,
) -> Vec<f32> {
    calculate_cancellable(width, height, depth, normals, settings, &|| false)
        .expect("infallible AO calculation")
}

pub(crate) fn calculate_cancellable(
    width: usize,
    height: usize,
    depth: &[f32],
    normals: &[[f32; 3]],
    settings: &AoSettings,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let len = width
        .checked_mul(height)
        .expect("AO raster dimensions overflow");
    assert!(width > 0 && height > 0);
    assert_eq!(depth.len(), len);
    assert_eq!(normals.len(), len);
    let image_size = sqrt(f64::from(
        (width as i32)
            .wrapping_mul(width as i32)
            .wrapping_add((height as i32).wrapping_mul(height as i32)),
    ));
    let radius = settings.search_radius.clamp(0.25, 120.0) * image_size / 500.0;
    let blur = settings.blur_radius.clamp(0.25, 10.0) * image_size / 500.0;
    let falloff = settings.falloff.clamp(0.0, 10.0);
    let radial = settings.radial_samples.clamp(1, 128);
    let azimuth = settings.azimuth_samples.clamp(1, 128);
    let dr = radius / radial as f64;
    let da = std::f64::consts::TAU / azimuth as f64;
    let jitter = dr / 10.0;
    let coord = |v: f64, bound: usize| ((v + 0.5) as usize).min(bound - 1);
    let mut rng = Marsaglia::seeded(32851137);
    let mut output = vec![0.0_f32; len];
    for (i, dst) in output.iter_mut().enumerate() {
        if i % width == 0 && cancelled() {
            return Err("render cancelled".into());
        }
        if depth[i] == -f32::MAX || normals[i][0] == -f32::MAX {
            continue;
        }
        let z0 = f64::from(depth[i]);
        let [nx, ny, nz] = normals[i].map(f64::from);
        let x0 = (i % width) as f64;
        let y0 = (i / width) as f64;
        let mut angle = (0.5 - rng.next()) * da / 4.0;
        for _ in 0..azimuth {
            let (dx, dy) = (cos(angle), sin(angle));
            let mut r0 = dr;
            let mut prev = 0.0;
            for _ in 0..radial {
                let r = r0 + (0.5 - rng.next()) * jitter;
                let x = x0 + r * dx + (0.5 - rng.next()) * jitter;
                let y = y0 + r * dy + (0.5 - rng.next()) * jitter;
                let z = f64::from(depth[coord(y, height) * width + coord(x, width)]);
                let h = atan2(z - z0, r) + 0.001;
                let norm = sqrt(x * x + y * y);
                let (rx, ry) = (x / norm, y / norm);
                let t = nx * rx + ry * ny;
                let tx = -(ry * nx * ny - rx * ny * ny - rx * nz * nz) / t;
                let ty = (ry * nx * nx + ry * nz * nz - nx * rx * ny) / t;
                let tz = (-ry * ny * nz - nx * rx * nz) / t;
                let ta = atan2(tz, sqrt(tx * tx + ty * ty));
                let ao = sin(h) - sin(ta);
                if ao > prev {
                    prev = ao;
                    let dist = r / radius;
                    *dst = (f64::from(*dst) + ao * exp(-dist * dist * falloff) * 0.5) as f32;
                }
                r0 += dr;
            }
            angle += da;
        }
    }
    if blur >= 0.42 {
        smooth(width, height, &output, blur, cancelled)
    } else {
        Ok(output)
    }
}

fn smooth(
    width: usize,
    height: usize,
    source: &[f32],
    radius: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let span = (3.0 * radius) as usize;
    let size = (span + 1) | 1;
    let adjust = 1.5 * size as f64 / span as f64;
    let mut weights = Vec::with_capacity(size * size);
    let mut sum = 0.0;
    for x in 0..size {
        for y in 0..size {
            let u = ((2.0 * x as f64 + 1.0) / size as f64 - 1.0) * adjust;
            let v = ((2.0 * y as f64 + 1.0) / size as f64 - 1.0) * adjust;
            let t = sqrt(u * u + v * v);
            let weight = exp(-2.0 * t * t) * sqrt(2.0 / std::f64::consts::PI);
            sum += weight;
            weights.push(weight);
        }
    }
    for weight in &mut weights {
        *weight /= sum;
    }
    let center = size / 2;
    let mut out = Vec::with_capacity(source.len());
    for i in 0..source.len() {
        if i % width == 0 && cancelled() {
            return Err("render cancelled".into());
        }
        let (x, y) = (i % width, i / width);
        let mut v = 0.0;
        for k in 0..size {
            if let Some(px) = (x + k).checked_sub(center).filter(|&p| p < width) {
                for l in 0..size {
                    if let Some(py) = (y + l).checked_sub(center).filter(|&p| p < height) {
                        v += f64::from(source[py * width + px]) * weights[k * size + l];
                    }
                }
            }
        }
        out.push((v * 0.1) as f32);
    }
    Ok(out)
}
