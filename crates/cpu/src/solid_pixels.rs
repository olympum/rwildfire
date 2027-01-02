// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 LogDensityFilter and GammaCorrectionFilter
// (Andreas Maschke, LGPL-2.1-or-later). See NOTICE.md.
use crate::{
    fast_atan::atan,
    fast_pow::pow,
    filter::Kernel,
    saturation::saturate,
    solid_shading::{Lighting, Surface},
};

#[derive(Clone, Copy)]
pub(crate) struct SolidGradient {
    pub(crate) corners: [[u8; 3]; 4],
    pub(crate) center: Option<[u8; 3]>,
}

// JWildfire LogDensityFilter.calculateBGColor, evaluated in output-pixel coordinates.
pub(crate) fn gradient_color_at(
    corners: [[u8; 3]; 4],
    center: Option<[u8; 3]>,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> [u8; 3] {
    let lerp = |s: f64, e, t| s + (e - s) * t;
    let bilerp = |[ul, ur, ll, lr]: [f64; 4], x, y| lerp(lerp(ul, ur, x), lerp(ll, lr, x), y);
    if let Some(center) = center {
        // Java splits at floor(size / 2) - 1; the far edge may extrapolate.
        let split_x = (width / 2) as f64 - 1.0;
        let split_y = (height / 2) as f64 - 1.0;
        let (x, y) = (x as f64, y as f64);
        let left = x <= split_x;
        let top = y <= split_y;
        let tx = if left { x } else { x - split_x } / split_x;
        let ty = if top { y } else { y - split_y } / split_y;
        std::array::from_fn(|i| {
            let [ul, ur, ll, lr] = corners.map(|c| f64::from(c[i]));
            let cc = f64::from(center[i]);
            let quad = match (left, top) {
                (true, true) => [ul, lerp(ul, ur, 0.5), lerp(ll, ul, 0.5), cc],
                (true, false) => [lerp(ul, ll, 0.5), cc, ll, lerp(ll, lr, 0.5)],
                (false, true) => [lerp(ul, ur, 0.5), ur, cc, lerp(ur, lr, 0.5)],
                (false, false) => [cc, lerp(ur, lr, 0.5), lerp(ll, lr, 0.5), lr],
            };
            (bilerp(quad, tx, ty) + 0.5) as u8
        })
    } else {
        let tx = x as f64 / (width - 1) as f64;
        let ty = y as f64 / (height - 1) as f64;
        std::array::from_fn(|i| (bilerp(corners.map(|c| f64::from(c[i])), tx, ty) + 0.5) as u8)
    }
}

pub(crate) struct Tone {
    pub(crate) gamma: f64,
    pub(crate) opacity: f64,
    pub(crate) saturation: f64,
    pub(crate) background: [u8; 3],
    pub(crate) gradient: Option<SolidGradient>,
}

impl Tone {
    #[cfg(test)]
    pub(crate) fn pixel(&self, solid: Option<([f64; 3], f64)>) -> [u8; 3] {
        self.pixel_with_bg(solid, self.background)
    }

    pub(crate) fn pixel_at(
        &self,
        solid: Option<([f64; 3], f64)>,
        x: usize,
        y: usize,
        [width, height]: [usize; 2],
    ) -> [u8; 3] {
        let bg = match self.gradient {
            Some(gradient) => {
                gradient_color_at(gradient.corners, gradient.center, x, y, width, height)
            }
            None => self.background,
        };
        self.pixel_with_bg(solid, bg)
    }

    fn pixel_with_bg(&self, solid: Option<([f64; 3], f64)>, background: [u8; 3]) -> [u8; 3] {
        let rgb = if let Some((rgb, coverage)) = solid {
            let gamma = if self.gamma == 0.0 {
                self.gamma
            } else {
                1.0 / self.gamma
            };
            let alpha_scale = 1.0 - atan(3.0 * (self.opacity - 1.0)) / 1.25;
            let alpha = (pow(coverage.max(0.0), 1.0 + gamma) * 255.0 * alpha_scale + 0.5) as u8;
            std::array::from_fn(|i| {
                let fg = (rgb[i] + 0.5) as i32;
                let bg = (i32::from(255 - alpha) * i32::from(background[i])) >> 8;
                fg.wrapping_add(bg).clamp(0, 255) as u8
            })
        } else {
            background
        };
        saturate(rgb, (self.saturation - 1.0).max(-1.0))
    }
}

pub(crate) struct SolidPixels<'a, 'b> {
    pub(crate) raster: &'a [Option<Surface<'b>>],
    pub(crate) distances: &'a [f64],
    pub(crate) stride: usize,
    pub(crate) lighting: &'a Lighting,
    pub(crate) filter: &'a Kernel,
    pub(crate) oversample: usize,
}
impl SolidPixels<'_, '_> {
    #[allow(dead_code)]
    pub(crate) fn render(
        &self,
        [width, height]: [usize; 2],
        tone: &Tone,
        bokeh: Option<&crate::solid_post_dof::Bokeh>,
    ) -> Vec<[u8; 3]> {
        let mut pixels = Vec::with_capacity(width * height);
        let mut distances = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let (solid, distance) = self.shade(x, y);
                pixels.push(tone.pixel_at(solid, x, y, [width, height]));
                if bokeh.is_some() {
                    distances.push(distance);
                }
            }
        }
        if let Some(bokeh) = bokeh {
            crate::solid_post_dof::apply(width, height, &mut pixels, &distances, bokeh);
        }
        pixels
    }

    /// Multi-threaded solid pixel shading bit-identical to `render`.
    #[allow(dead_code)]
    pub(crate) fn render_cancellable_threads(
        &self,
        [width, height]: [usize; 2],
        tone: &Tone,
        bokeh: Option<&crate::solid_post_dof::Bokeh>,
        threads: usize,
        cancelled: &(impl Fn() -> bool + Sync),
    ) -> Result<Vec<[u8; 3]>, String> {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

        if cancelled() {
            return Err("render cancelled".into());
        }
        if threads <= 1 || height < 2 {
            let mut pixels = Vec::with_capacity(width * height);
            let mut distances = Vec::new();
            for y in 0..height {
                if cancelled() {
                    return Err("render cancelled".into());
                }
                for x in 0..width {
                    let (solid, distance) = self.shade(x, y);
                    pixels.push(tone.pixel_at(solid, x, y, [width, height]));
                    if bokeh.is_some() {
                        distances.push(distance);
                    }
                }
            }
            if cancelled() {
                return Err("render cancelled".into());
            }
            if let Some(bokeh) = bokeh {
                crate::solid_post_dof::apply(width, height, &mut pixels, &distances, bokeh);
                if cancelled() {
                    return Err("render cancelled".into());
                }
            }
            return Ok(pixels);
        }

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

        let workers = threads.min(height);
        let rows_per_band = height.div_ceil(workers);
        let band_elems = rows_per_band * width;
        let mut pixels = vec![[0u8; 3]; width * height];
        let mut distances = if bokeh.is_some() {
            vec![0.0_f64; width * height]
        } else {
            Vec::new()
        };
        let failed = AtomicBool::new(false);
        let mut spawn_err: Option<String> = None;
        let worker_err = std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            if bokeh.is_some() {
                for (band_idx, (px_chunk, dist_chunk)) in pixels
                    .chunks_mut(band_elems)
                    .zip(distances.chunks_mut(band_elems))
                    .enumerate()
                {
                    let y_start = band_idx * rows_per_band;
                    let failed_ref = &failed;
                    match std::thread::Builder::new().spawn_scoped(
                        scope,
                        move || -> Result<(), String> {
                            let mut guard = StopGuard {
                                flag: failed_ref,
                                armed: true,
                            };
                            for (local_y, (px_row, dist_row)) in px_chunk
                                .chunks_mut(width)
                                .zip(dist_chunk.chunks_mut(width))
                                .enumerate()
                            {
                                if cancelled() || failed_ref.load(Relaxed) {
                                    if cancelled() {
                                        guard.armed = false;
                                    }
                                    return Err("render cancelled".into());
                                }
                                let y = y_start + local_y;
                                for x in 0..width {
                                    let (solid, distance) = self.shade(x, y);
                                    px_row[x] = tone.pixel_at(solid, x, y, [width, height]);
                                    dist_row[x] = distance;
                                }
                            }
                            guard.armed = false;
                            Ok(())
                        },
                    ) {
                        Ok(h) => handles.push(h),
                        Err(err) => {
                            failed.store(true, Relaxed);
                            spawn_err = Some(format!("failed to spawn solid-shade worker: {err}"));
                            break;
                        }
                    }
                }
            } else {
                for (band_idx, px_chunk) in pixels.chunks_mut(band_elems).enumerate() {
                    let y_start = band_idx * rows_per_band;
                    let failed_ref = &failed;
                    match std::thread::Builder::new().spawn_scoped(
                        scope,
                        move || -> Result<(), String> {
                            let mut guard = StopGuard {
                                flag: failed_ref,
                                armed: true,
                            };
                            for (local_y, px_row) in px_chunk.chunks_mut(width).enumerate() {
                                if cancelled() || failed_ref.load(Relaxed) {
                                    if cancelled() {
                                        guard.armed = false;
                                    }
                                    return Err("render cancelled".into());
                                }
                                let y = y_start + local_y;
                                for (x, dst) in px_row.iter_mut().enumerate() {
                                    let (solid, _) = self.shade(x, y);
                                    *dst = tone.pixel_at(solid, x, y, [width, height]);
                                }
                            }
                            guard.armed = false;
                            Ok(())
                        },
                    ) {
                        Ok(h) => handles.push(h),
                        Err(err) => {
                            failed.store(true, Relaxed);
                            spawn_err = Some(format!("failed to spawn solid-shade worker: {err}"));
                            break;
                        }
                    }
                }
            }
            let mut first_non_cancel: Option<String> = None;
            let mut first_cancel: Option<String> = None;
            for h in handles {
                let res = h
                    .join()
                    .unwrap_or_else(|_| Err("solid-shade worker panicked".into()));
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
        if let Some(bokeh) = bokeh {
            crate::solid_post_dof::apply(width, height, &mut pixels, &distances, bokeh);
            if cancelled() {
                return Err("render cancelled".into());
            }
        }
        Ok(pixels)
    }

    pub(crate) fn shade(&self, x: usize, y: usize) -> (Option<([f64; 3], f64)>, f64) {
        let os = self.oversample;
        let border = self.filter.border(os);
        let mut rgb = [0.0; 3];
        let mut coverage = 0.0;
        let mut count = 0;
        let mut distance = 0.0;
        let mut add = |x: usize, y: usize, weight| {
            if x >= self.stride {
                return;
            }
            let Some(Some(bin)) = self.raster.get(y * self.stride + x) else {
                return;
            };
            if let Some(contribution) = self.lighting.shade(bin, weight) {
                for (sum, v) in rgb.iter_mut().zip(contribution) {
                    *sum += v;
                }
                coverage += weight;
                distance += weight * self.distances[y * self.stride + x];
                count += 1;
            }
        };
        for (sx, sy, weight) in self.filter.taps(x * os, y * os, border) {
            add(sx, sy, weight / (os * os) as f64);
        }
        ((count > 0).then_some((rgb, coverage)), distance)
    }
}
