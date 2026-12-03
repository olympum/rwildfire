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

pub(crate) struct Tone {
    pub(crate) gamma: f64,
    pub(crate) opacity: f64,
    pub(crate) saturation: f64,
    pub(crate) background: [u8; 3],
}

impl Tone {
    pub(crate) fn pixel(&self, solid: Option<([f64; 3], f64)>) -> [u8; 3] {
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
                let bg = (i32::from(255 - alpha) * i32::from(self.background[i])) >> 8;
                fg.wrapping_add(bg).clamp(0, 255) as u8
            })
        } else {
            self.background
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
                pixels.push(tone.pixel(solid));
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
