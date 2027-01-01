// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 AOCalculator (Andreas Maschke, LGPL-2.1-or-later).
use crate::{
    fast_atan::atan2,
    fast_sin::{cos, sin},
    fast_sqrt::sqrt,
    marsaglia::Marsaglia,
};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(crate) use crate::fast_pow::exp;

pub(crate) struct AoSettings {
    pub(crate) search_radius: f64,
    pub(crate) blur_radius: f64,
    pub(crate) falloff: f64,
    pub(crate) radial_samples: usize,
    pub(crate) azimuth_samples: usize,
}

#[derive(Clone, Copy)]
struct AoParams {
    width: usize,
    height: usize,
    radius: f64,
    blur: f64,
    falloff: f64,
    radial: usize,
    azimuth: usize,
    dr: f64,
    da: f64,
    jitter: f64,
}

impl AoParams {
    fn new(width: usize, height: usize, settings: &AoSettings) -> Self {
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
        Self {
            width,
            height,
            radius,
            blur,
            falloff,
            radial,
            azimuth,
            dr,
            da,
            jitter,
        }
    }

    #[inline]
    fn draws_per_active_pixel(self) -> usize {
        1 + 3 * self.azimuth * self.radial
    }
}

#[inline]
fn ao_pixel(
    params: AoParams,
    i: usize,
    depth: &[f32],
    normals: &[[f32; 3]],
    rng: &mut Marsaglia,
) -> f32 {
    if depth[i] == -f32::MAX || normals[i][0] == -f32::MAX {
        return 0.0;
    }
    let coord = |v: f64, bound: usize| ((v + 0.5) as usize).min(bound - 1);
    let z0 = f64::from(depth[i]);
    let [nx, ny, nz] = normals[i].map(f64::from);
    let x0 = (i % params.width) as f64;
    let y0 = (i / params.width) as f64;
    let mut dst = 0.0_f32;
    let mut angle = (0.5 - rng.next()) * params.da / 4.0;
    for _ in 0..params.azimuth {
        let (dx, dy) = (cos(angle), sin(angle));
        let mut r0 = params.dr;
        let mut prev = 0.0;
        for _ in 0..params.radial {
            let r = r0 + (0.5 - rng.next()) * params.jitter;
            let x = x0 + r * dx + (0.5 - rng.next()) * params.jitter;
            let y = y0 + r * dy + (0.5 - rng.next()) * params.jitter;
            let z =
                f64::from(depth[coord(y, params.height) * params.width + coord(x, params.width)]);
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
                let dist = r / params.radius;
                dst = (f64::from(dst) + ao * exp(-dist * dist * params.falloff) * 0.5) as f32;
            }
            r0 += params.dr;
        }
        angle += params.da;
    }
    dst
}

#[allow(dead_code)]
struct StopGuard<'a> {
    flag: &'a AtomicBool,
    armed: bool,
}

impl Drop for StopGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.flag.store(true, Relaxed);
        }
    }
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
    let params = AoParams::new(width, height, settings);
    let mut rng = Marsaglia::seeded(32851137);
    let mut output = vec![0.0_f32; len];
    for (i, dst) in output.iter_mut().enumerate() {
        if i % width == 0 && cancelled() {
            return Err("render cancelled".into());
        }
        *dst = ao_pixel(params, i, depth, normals, &mut rng);
    }
    if params.blur >= 0.42 {
        smooth(width, height, &output, params.blur, cancelled)
    } else {
        Ok(output)
    }
}

/// Multi-threaded AO calculation bit-identical to `calculate_cancellable`.
///
/// Pre-computes the exact starting `Marsaglia` state for each row band using the
/// fixed `1 + 3 * azimuth * radial` draws per active pixel, then evaluates all
/// bands and the optional Gaussian smoothing pass in parallel.
#[allow(dead_code)]
pub(crate) fn calculate_cancellable_threads(
    width: usize,
    height: usize,
    depth: &[f32],
    normals: &[[f32; 3]],
    settings: &AoSettings,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<f32>, String> {
    if threads <= 1 || height < 2 {
        return calculate_cancellable(width, height, depth, normals, settings, cancelled);
    }
    let len = width
        .checked_mul(height)
        .expect("AO raster dimensions overflow");
    assert!(width > 0 && height > 0);
    assert_eq!(depth.len(), len);
    assert_eq!(normals.len(), len);
    if cancelled() {
        return Err("render cancelled".into());
    }
    let params = AoParams::new(width, height, settings);
    let workers = threads.min(height);
    let rows_per_band = height.div_ceil(workers);
    let band_elems = rows_per_band * width;
    let draws_per_active = params.draws_per_active_pixel();

    let mut band_rngs = Vec::with_capacity(workers);
    let mut rng = Marsaglia::seeded(32851137);
    let mut row_start = 0usize;
    while row_start < height {
        band_rngs.push(rng);
        let row_end = (row_start + rows_per_band).min(height);
        if row_end < height {
            for y in row_start..row_end {
                if cancelled() {
                    return Err("render cancelled".into());
                }
                let mut row_active = 0usize;
                for i in (y * width)..((y + 1) * width) {
                    if depth[i] != -f32::MAX && normals[i][0] != -f32::MAX {
                        row_active += 1;
                    }
                }
                if row_active > 0 {
                    rng.skip(row_active * draws_per_active);
                }
            }
        }
        row_start = row_end;
    }

    let mut output = vec![0.0_f32; len];
    let failed = AtomicBool::new(false);
    let mut spawn_err: Option<String> = None;
    let worker_err = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(band_rngs.len());
        for (band_idx, (chunk, mut band_rng)) in
            output.chunks_mut(band_elems).zip(band_rngs).enumerate()
        {
            let base_i = band_idx * band_elems;
            let failed_ref = &failed;
            match std::thread::Builder::new().spawn_scoped(scope, move || -> Result<(), String> {
                let mut guard = StopGuard {
                    flag: failed_ref,
                    armed: true,
                };
                for (local_i, dst) in chunk.iter_mut().enumerate() {
                    if local_i % width == 0 && (cancelled() || failed_ref.load(Relaxed)) {
                        if cancelled() {
                            guard.armed = false;
                        }
                        return Err("render cancelled".into());
                    }
                    *dst = ao_pixel(params, base_i + local_i, depth, normals, &mut band_rng);
                }
                guard.armed = false;
                Ok(())
            }) {
                Ok(h) => handles.push(h),
                Err(err) => {
                    failed.store(true, Relaxed);
                    spawn_err = Some(format!("failed to spawn AO worker: {err}"));
                    break;
                }
            }
        }
        let mut first_non_cancel: Option<String> = None;
        let mut first_cancel: Option<String> = None;
        for h in handles {
            let res = h
                .join()
                .unwrap_or_else(|_| Err("AO worker panicked".into()));
            if let Err(e) = res {
                if e == "render cancelled" {
                    if first_cancel.is_none() {
                        first_cancel = Some(e);
                    }
                } else if first_non_cancel.is_none() {
                    first_non_cancel = Some(e);
                }
            }
        }
        first_non_cancel.or(first_cancel)
    });
    if let Some(e) = spawn_err.or(worker_err) {
        return Err(e);
    }
    if cancelled() {
        return Err("render cancelled".into());
    }
    if params.blur >= 0.42 {
        smooth_threads(width, height, &output, params.blur, threads, cancelled)
    } else {
        Ok(output)
    }
}

fn build_smooth_kernel(radius: f64) -> (usize, Vec<f64>) {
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
    (size, weights)
}

#[inline]
fn smooth_pixel(
    [x, y]: [usize; 2],
    [width, height]: [usize; 2],
    source: &[f32],
    size: usize,
    center: usize,
    weights: &[f64],
) -> f32 {
    let mut v = 0.0;
    for k in 0..size {
        if let Some(px) = (x + k).checked_sub(center).filter(|&p| p < width) {
            let w_row = &weights[k * size..(k + 1) * size];
            for (l, &weight) in w_row.iter().enumerate() {
                if let Some(py) = (y + l).checked_sub(center).filter(|&p| p < height) {
                    v += f64::from(source[py * width + px]) * weight;
                }
            }
        }
    }
    (v * 0.1) as f32
}

fn smooth(
    width: usize,
    height: usize,
    source: &[f32],
    radius: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let (size, weights) = build_smooth_kernel(radius);
    let center = size / 2;
    let mut out = Vec::with_capacity(source.len());
    for i in 0..source.len() {
        if i % width == 0 && cancelled() {
            return Err("render cancelled".into());
        }
        let (x, y) = (i % width, i / width);
        out.push(smooth_pixel(
            [x, y],
            [width, height],
            source,
            size,
            center,
            &weights,
        ));
    }
    Ok(out)
}

#[allow(dead_code)]
fn smooth_threads(
    width: usize,
    height: usize,
    source: &[f32],
    radius: f64,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<f32>, String> {
    if threads <= 1 || height < 2 {
        return smooth(width, height, source, radius, cancelled);
    }
    let (size, weights) = build_smooth_kernel(radius);
    let center = size / 2;
    let workers = threads.min(height);
    let rows_per_band = height.div_ceil(workers);
    let band_elems = rows_per_band * width;
    let mut out = vec![0.0_f32; source.len()];
    let failed = AtomicBool::new(false);
    let mut spawn_err: Option<String> = None;
    let worker_err = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for (band_idx, chunk) in out.chunks_mut(band_elems).enumerate() {
            let y_start = band_idx * rows_per_band;
            let weights_ref = &weights;
            let failed_ref = &failed;
            match std::thread::Builder::new().spawn_scoped(scope, move || -> Result<(), String> {
                let mut guard = StopGuard {
                    flag: failed_ref,
                    armed: true,
                };
                for (local_y, row) in chunk.chunks_mut(width).enumerate() {
                    if cancelled() || failed_ref.load(Relaxed) {
                        if cancelled() {
                            guard.armed = false;
                        }
                        return Err("render cancelled".into());
                    }
                    let y = y_start + local_y;
                    for (x, dst) in row.iter_mut().enumerate() {
                        *dst = smooth_pixel(
                            [x, y],
                            [width, height],
                            source,
                            size,
                            center,
                            weights_ref,
                        );
                    }
                }
                guard.armed = false;
                Ok(())
            }) {
                Ok(h) => handles.push(h),
                Err(err) => {
                    failed.store(true, Relaxed);
                    spawn_err = Some(format!("failed to spawn AO smooth worker: {err}"));
                    break;
                }
            }
        }
        let mut first_non_cancel: Option<String> = None;
        let mut first_cancel: Option<String> = None;
        for h in handles {
            let res = h
                .join()
                .unwrap_or_else(|_| Err("AO smooth worker panicked".into()));
            if let Err(e) = res {
                if e == "render cancelled" {
                    if first_cancel.is_none() {
                        first_cancel = Some(e);
                    }
                } else if first_non_cancel.is_none() {
                    first_non_cancel = Some(e);
                }
            }
        }
        first_non_cancel.or(first_cancel)
    });
    if let Some(e) = spawn_err.or(worker_err) {
        return Err(e);
    }
    if cancelled() {
        return Err("render cancelled".into());
    }
    Ok(out)
}
