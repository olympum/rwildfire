// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 LightViewCalculator and FAST ShadowCalculator
// (Andreas Maschke, LGPL-2.1-or-later).
use crate::fast_sin::{cos, sin};

const EMPTY: f32 = -f32::MAX;
const WARMUP: usize = 40_960;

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
