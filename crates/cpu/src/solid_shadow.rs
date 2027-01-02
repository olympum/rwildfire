// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 LightViewCalculator and FAST/SMOOTH ShadowCalculator
// (Andreas Maschke, LGPL-2.1-or-later).
use crate::{
    fast_pow::exp,
    fast_sin::{cos, sin},
    fast_sqrt::sqrt,
};

const EMPTY: f32 = -f32::MAX;
const WARMUP: usize = 40_960;

#[derive(Clone, Copy)]
pub(crate) struct LightProjection([[f64; 3]; 3]);

impl LightProjection {
    pub(crate) fn new(altitude: f64, azimuth: f64) -> Self {
        let radians = |degrees: f64| degrees / 180.0 * std::f64::consts::PI;
        let (alpha, beta) = (radians(-altitude), radians(-azimuth));
        let (sa, ca, sb, cb) = (sin(alpha), cos(alpha), sin(beta), cos(beta));
        Self([
            [cb, 0.0, sb],
            [sa * sb, ca, -sa * cb],
            [-ca * sb, sa, ca * cb],
        ])
    }

    pub(crate) fn project(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        self.0.map(|[a, b, c]| x * a + y * b + z * c)
    }
}

pub(crate) struct FastShadowMap {
    size: usize,
    bias: f64,
    residual_light: f64,
    phase: ShadowPhase,
}

enum ShadowPhase {
    Warming(Vec<[f32; 3]>),
    Ready(DepthMap),
}

struct DepthMap {
    size: usize,
    scale: [f64; 2],
    offset: [f64; 2],
    bins: Vec<f32>,
}

impl FastShadowMap {
    pub(crate) fn new(
        map_size: i32,
        pixels_per_unit_scale: f64,
        bias: f64,
        shadow_intensity: f64,
    ) -> Self {
        // Negative and NaN sizes also take Java's 64-bin floor.
        let size = ((f64::from(map_size) * pixels_per_unit_scale + 0.5) as i32).max(64) as usize;
        Self {
            size,
            bias,
            residual_light: 1.0 - shadow_intensity.clamp(0.0, 1.0),
            phase: ShadowPhase::Warming(Vec::with_capacity(WARMUP)),
        }
    }

    pub(crate) fn plot(&mut self, sample: [f64; 3]) {
        match &mut self.phase {
            ShadowPhase::Ready(map) => map.plot(sample),
            ShadowPhase::Warming(points) if points.len() < WARMUP => {
                points.push(sample.map(|v| v as f32))
            }
            ShadowPhase::Warming(points) => {
                // The sample that triggers initialization is not inserted upstream.
                self.phase = ShadowPhase::Ready(DepthMap::new(self.size, points));
            }
        }
    }

    pub(crate) fn visibility(&self, projection: &LightProjection, origin: [f32; 3]) -> f64 {
        let mut light = 1.0;
        if !origin.contains(&EMPTY) {
            let projected = projection.project(origin.map(f64::from));
            let depth = match &self.phase {
                ShadowPhase::Warming(_) => Some(EMPTY),
                ShadowPhase::Ready(map) => map.index(projected).map(|i| map.bins[i]),
            };
            if depth.is_some_and(|z| projected[2] < f64::from(z) - self.bias) {
                light = 0.0;
            }
        }
        (light + self.residual_light).clamp(0.0, 1.0)
    }

    pub(crate) fn accelerated_visibility(
        &self,
        projection: &LightProjection,
        origin: [f32; 3],
    ) -> f32 {
        if origin.contains(&EMPTY) {
            return EMPTY;
        }
        let projected = projection.project(origin.map(f64::from));
        let Some(depth) = (match &self.phase {
            ShadowPhase::Warming(_) => Some(EMPTY),
            ShadowPhase::Ready(map) => map.index(projected).map(|i| map.bins[i]),
        }) else {
            return EMPTY;
        };
        if projected[2] < f64::from(depth) - self.bias {
            0.0
        } else {
            1.0
        }
    }

    pub(crate) fn residual_light(&self) -> f64 {
        self.residual_light
    }

    #[allow(dead_code)]
    pub(crate) fn is_ready(&self) -> bool {
        matches!(self.phase, ShadowPhase::Ready(_))
    }

    #[allow(dead_code)]
    pub(crate) fn estimated_bytes(&self) -> usize {
        self.size
            .saturating_mul(self.size)
            .saturating_mul(std::mem::size_of::<f32>())
    }

    #[allow(dead_code)]
    pub(crate) fn clone_empty_ready(&self) -> Option<Self> {
        let ShadowPhase::Ready(map) = &self.phase else {
            return None;
        };
        Some(Self {
            size: self.size,
            bias: self.bias,
            residual_light: self.residual_light,
            phase: ShadowPhase::Ready(DepthMap {
                size: map.size,
                scale: map.scale,
                offset: map.offset,
                bins: vec![EMPTY; map.bins.len()],
            }),
        })
    }

    #[allow(dead_code)]
    pub(crate) fn merge_ready_from(&mut self, other: &Self) {
        let (ShadowPhase::Ready(dst), ShadowPhase::Ready(src)) = (&mut self.phase, &other.phase)
        else {
            unreachable!("merge_ready_from requires both shadow maps to be initialized");
        };
        debug_assert_eq!(dst.size, src.size);
        debug_assert_eq!(dst.scale.map(f64::to_bits), src.scale.map(f64::to_bits));
        debug_assert_eq!(dst.offset.map(f64::to_bits), src.offset.map(f64::to_bits));
        for (d, &s) in dst.bins.iter_mut().zip(&src.bins) {
            if s > *d {
                *d = s;
            }
        }
    }
}

pub(crate) struct SmoothShadowKernel {
    radius: usize,
    stride: usize,
    size: usize,
    weights: Vec<f64>,
}

impl SmoothShadowKernel {
    pub(crate) fn new(raw_smooth_radius: f64, img_size: f64) -> Option<Self> {
        let raw = if raw_smooth_radius < 1.0e-8 {
            0.0
        } else {
            raw_smooth_radius
        };
        let scaled = raw * 6.0 * img_size / 1000.0;
        let radius_i32 = ((scaled.abs() + 0.5).copysign(scaled) as i32).min(128);
        if radius_i32 < 1 {
            return None;
        }
        let radius = radius_i32 as usize;
        let size = 2 * radius + 1;
        let inv_radius = 1.0 / (radius as f64) * 1.5;
        let norm = sqrt(2.0 / std::f64::consts::PI);
        let mut weights = vec![0.0_f64; size * size];
        for k in -radius_i32..=radius_i32 {
            let x = (k + radius_i32) as usize;
            let k_scaled = f64::from(k) * inv_radius;
            let k_sq = k_scaled * k_scaled;
            for l in -radius_i32..=radius_i32 {
                let y = (l + radius_i32) as usize;
                let l_scaled = f64::from(l) * inv_radius;
                let r = sqrt(k_sq + l_scaled * l_scaled);
                weights[x * size + y] = exp(-2.0 * r * r) * norm;
            }
        }
        Some(Self {
            radius,
            stride: radius / 8 + 1,
            size,
            weights,
        })
    }

    pub(crate) fn evaluate(
        &self,
        acc: &[f32],
        width: usize,
        height: usize,
        px: usize,
        py: usize,
        residual_light: f64,
    ) -> f64 {
        // Upstream ShadowCalculator.calcSmoothShadowIntensity initializes visibility to 1.0.
        let mut vis = 1.0_f64;
        let mut total = 0.0_f64;
        let r = self.radius as isize;
        let dl = self.stride as isize;
        let mut k = -r;
        while k <= r {
            let dst_x = px as isize + k;
            if dst_x >= 0 && (dst_x as usize) < width {
                let row_offset = ((k + r) as usize) * self.size;
                let mut l = -r;
                while l <= r {
                    let dst_y = py as isize + l;
                    if dst_y >= 0 && (dst_y as usize) < height {
                        let v = acc[dst_y as usize * width + dst_x as usize];
                        if v > EMPTY {
                            let intensity = self.weights[row_offset + ((l + r) as usize)];
                            total += intensity;
                            vis += f64::from(v) * intensity;
                        }
                    }
                    l += dl;
                }
            }
            k += dl;
        }
        if total > 1.0e-8 {
            vis /= total;
        }
        (vis + residual_light).clamp(0.0, 1.0)
    }
}

impl DepthMap {
    fn new(size: usize, points: &[[f32; 3]]) -> Self {
        let mut lo = [points[0][0], points[0][1]];
        let mut hi = lo;
        for p in points {
            for i in 0..2 {
                if p[i] < lo[i] {
                    lo[i] = p[i];
                } else if p[i] > hi[i] {
                    hi[i] = p[i];
                }
            }
        }
        for i in 0..2 {
            let margin = 0.03 * f64::from(hi[i] - lo[i]);
            lo[i] = (f64::from(lo[i]) - margin) as f32;
            hi[i] = (f64::from(hi[i]) + margin) as f32;
        }
        let scale = std::array::from_fn(|i| {
            let span = f64::from(hi[i] - lo[i]);
            size as f64 / if span < 0.001 { 0.001 } else { span }
        });
        let offset = std::array::from_fn(|i| f64::from(-lo[i]) * scale[i]);
        let mut map = Self {
            size,
            scale,
            offset,
            bins: vec![
                EMPTY;
                size.checked_mul(size)
                    .expect("shadow map dimensions overflow")
            ],
        };
        for &p in points {
            map.plot(p.map(f64::from));
        }
        map
    }

    fn index(&self, [x, y, _]: [f64; 3]) -> Option<usize> {
        let coord = |i: usize, v: f64| (self.scale[i] * v + self.offset[i] + 0.5) as i32;
        let (x, y) = (coord(0, x), coord(1, y));
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < self.size && y < self.size).then(|| y * self.size + x)
    }

    fn plot(&mut self, sample: [f64; 3]) {
        if let Some(i) = self.index(sample) {
            if sample[2] > f64::from(self.bins[i]) {
                self.bins[i] = sample[2] as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_shadow_kernel_pins_java_920_weights_and_bounds() {
        // Radius < 1 returns None (falls back to FAST).
        assert!(SmoothShadowKernel::new(0.0, 200.0).is_none());
        assert!(SmoothShadowKernel::new(1.0e-9, 200.0).is_none());
        assert!(SmoothShadowKernel::new(0.1, 200.0).is_none());

        // Exact Java 9.20 GaussianFilterKernel weights for radius = 1 (img_size = 200, raw = 1.0 -> FTOI(1.2) = 1).
        let k1 = SmoothShadowKernel::new(1.0, 200.0).expect("radius 1");
        assert_eq!(k1.radius, 1);
        assert_eq!(k1.stride, 1);
        assert_eq!(k1.weights[0].to_bits(), 0x3f19cffe5a81b824); // (-1, -1)
        assert_eq!(k1.weights[1].to_bits(), 0x3f8227213fd77689); // (-1, 0)
        assert_eq!(k1.weights[4].to_bits(), 0x3fe9884533d43651); // (0, 0)
        assert_eq!(k1.weights[8].to_bits(), 0x3f19cffe5a81b824); // (1, 1)

        // Radius = 5 (img_size = 1000, raw = 0.83333333 -> FTOI(5.0) = 5).
        let k5 = SmoothShadowKernel::new(5.0 / 6.0, 1000.0).expect("radius 5");
        assert_eq!(k5.radius, 5);
        assert_eq!(k5.stride, 1);
        assert_eq!(k5.weights[0].to_bits(), 0x3f19cffe5a81b80b); // (-5, -5)
        assert_eq!(k5.weights[5].to_bits(), 0x3f8227213fd7767f); // (-5, 0)
        assert_eq!(k5.weights[5 * 11 + 5].to_bits(), 0x3fe9884533d43651); // (0, 0)

        // Clip to 128 and stride = 128 / 8 + 1 = 17.
        let kmax = SmoothShadowKernel::new(1000.0, 1000.0).expect("clipped 128");
        assert_eq!(kmax.radius, 128);
        assert_eq!(kmax.stride, 17);

        // Verify upstream quirk: vis initializes to 1.0 before weighted sum / total.
        // With all acc entries == 0.0 around (1, 1) in a 3x3 grid, vis = 1.0 / sum(weights),
        // then + residual_light, clamped to [0, 1].
        let acc = vec![0.0_f32; 9];
        let total: f64 = k1.weights.iter().sum();
        let expected = (1.0 / total + 0.2).clamp(0.0, 1.0);
        assert_eq!(
            k1.evaluate(&acc, 3, 3, 1, 1, 0.2).to_bits(),
            expected.to_bits()
        );
        // With all acc entries == EMPTY, total == 0 -> vis stays 1.0 -> clamped to 1.0.
        let empty = vec![EMPTY; 9];
        assert_eq!(k1.evaluate(&empty, 3, 3, 1, 1, 0.2), 1.0);

        // Stride > 1 check: radius = 12 -> stride = 12 / 8 + 1 = 2 (samples even offsets -12, -10, ..., 12).
        let k12 = SmoothShadowKernel::new(2.0, 1000.0).expect("radius 12");
        assert_eq!(k12.radius, 12);
        assert_eq!(k12.stride, 2);
        let side = 25usize;
        let center = 12usize;
        let mut grid = vec![0.0_f32; side * side];
        let base_vis = k12.evaluate(&grid, side, side, center, center, 0.0);
        // Changing an odd-offset neighbor (+1, 0) must be skipped by stride=2.
        grid[center * side + (center + 1)] = 1.0;
        assert_eq!(
            k12.evaluate(&grid, side, side, center, center, 0.0)
                .to_bits(),
            base_vis.to_bits(),
            "stride=2 must skip odd-offset neighbor"
        );
        // Changing an even-offset neighbor (+2, 0) must be sampled by stride=2.
        grid[center * side + (center + 2)] = 1.0;
        assert_ne!(
            k12.evaluate(&grid, side, side, center, center, 0.0)
                .to_bits(),
            base_vis.to_bits(),
            "stride=2 must sample even-offset neighbor"
        );

        // Non-symmetric stride (radius = 16 -> stride = 3, visiting -16,-13,...,+2,...,+14)
        // pins `+k` / `+l` direction and exact weighted `+= f64::from(v) * intensity`.
        let k16 = SmoothShadowKernel::new(16.0 / 6.0, 1000.0).expect("radius 16");
        assert_eq!(k16.radius, 16);
        assert_eq!(k16.stride, 3);
        let side16 = 33usize;
        let c16 = 16usize;
        let mut grid16 = vec![0.0_f32; side16 * side16];
        grid16[(c16 + 2) * side16 + (c16 + 2)] = 0.5;
        let mut total16 = 0.0_f64;
        let mut k = -16_isize;
        while k <= 16 {
            let mut l = -16_isize;
            while l <= 16 {
                total16 += k16.weights[((k + 16) as usize) * k16.size + ((l + 16) as usize)];
                l += 3;
            }
            k += 3;
        }
        let w22 = k16.weights[18 * k16.size + 18];
        let expected16 = ((1.0 + 0.5 * w22) / total16).clamp(0.0, 1.0);
        assert_eq!(
            k16.evaluate(&grid16, side16, side16, c16, c16, 0.0)
                .to_bits(),
            expected16.to_bits(),
            "asymmetric stride=3 grid must sample (+2, +2) with +k/+l and exact weight"
        );
    }

    #[test]
    fn fast_shadow_map_accelerated_visibility_subtracts_bias() {
        let proj = LightProjection::new(0.0, 0.0);
        let bias = 0.25;
        let mut map = FastShadowMap::new(64, 1.0, bias, 1.0);
        for i in 0..WARMUP {
            let p = match i % 5 {
                0 => [-1.0, -1.0, 0.0],
                1 => [1.0, -1.0, 0.0],
                2 => [-1.0, 1.0, 0.0],
                3 => [1.0, 1.0, 0.0],
                _ => [0.0, 0.0, 0.0],
            };
            map.plot(p);
        }
        // Trigger initialization from Warming -> Ready.
        map.plot([0.0, 0.0, 0.0]);
        assert!(map.is_ready());
        // With depth at (0, 0) equal to 0.0 and bias = 0.25:
        // z = -0.1 is between depth - bias (-0.25) and depth + bias (+0.25) -> unshadowed (1.0).
        // z = -0.3 is strictly below depth - bias (-0.25) -> shadowed (0.0).
        assert_eq!(map.accelerated_visibility(&proj, [0.0, 0.0, -0.1]), 1.0);
        assert_eq!(map.accelerated_visibility(&proj, [0.0, 0.0, -0.3]), 0.0);
    }
}
