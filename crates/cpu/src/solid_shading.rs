// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 LogDensityFilter.addSolidColors and COSA materials
// (Andreas Maschke, LGPL-2.1-or-later). Reflection maps are outside this slice.
use crate::{
    fast_pow::{exp, log, pow},
    fast_sin::{cos, sin},
};

// ODK has distinct square, signed-zero and negative-base paths.
fn specular_pow(base: f64, exponent: f64) -> f64 {
    if exponent == 2.0 {
        return base * base;
    }
    if base > 0.0 || exponent == 0.0 || exponent == 1.0 {
        return pow(base, exponent);
    }
    let odd = exponent.abs() % 2.0 == 1.0;
    if base == 0.0 {
        return if exponent.is_nan() {
            f64::NAN
        } else if exponent < 0.0 {
            if odd {
                1.0 / base
            } else {
                f64::INFINITY
            }
        } else if odd {
            base
        } else {
            0.0
        };
    }
    if base == f64::NEG_INFINITY && !exponent.is_nan() {
        let magnitude = if exponent < 0.0 { 0.0 } else { f64::INFINITY };
        return if odd { -magnitude } else { magnitude };
    }
    if exponent.fract() != 0.0 && !exponent.is_infinite() {
        return f64::NAN;
    }
    let positive = exp(exponent * log(-base));
    if odd {
        -positive
    } else {
        positive
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Material {
    pub(crate) ambient: f64,
    pub(crate) diffuse: f64,
    pub(crate) phong: f64,
    pub(crate) exponent: f64,
    pub(crate) phong_rgb: [f64; 3],
    pub(crate) reflection_intensity: f64,
}

pub(crate) struct Light {
    pub(crate) direction: [f64; 3],
    pub(crate) cast: bool,
    pub(crate) intensity: f64,
    pub(crate) rgb: [f64; 3],
}

impl Light {
    pub(crate) fn direction(altitude: f64, azimuth: f64) -> [f64; 3] {
        let rad = |a: f64| -a / 180.0 * std::f64::consts::PI;
        let (a, b) = (rad(altitude), rad(azimuth));
        let (sa, ca, sb, cb) = (sin(a), cos(a), sin(b), cos(b));
        [
            [cb, sa * sb, -ca * sb],
            [0.0, ca, sa],
            [sb, -sa * cb, ca * cb],
        ]
        .map(|[x, y, z]| x * 0.0 + y * 0.0 - z)
    }
}

pub(crate) struct Lighting {
    pub(crate) balance: [f64; 3],
    pub(crate) ao: Option<[f64; 2]>,
    pub(crate) lights: Vec<Light>,
    pub(crate) materials: Vec<Material>,
}

pub(crate) struct Surface<'a> {
    pub(crate) normal: Option<[f64; 3]>,
    pub(crate) rgb: [f64; 3],
    pub(crate) background: [f64; 3],
    pub(crate) material: f64,
    pub(crate) occlusion: f64,
    pub(crate) visibility: Option<&'a [f64]>,
}

impl Lighting {
    fn material(&self, index: f64) -> Option<Material> {
        if index < 0.0 {
            return None;
        }
        let last = *self.materials.last()?;
        let from = index as usize;
        if from >= self.materials.len() {
            return Some(last);
        }
        let a = self.materials[from];
        let b = self.materials[(from + 1) % self.materials.len()];
        let f = index - index.trunc();
        if f < 0.01 {
            return Some(a);
        }
        if f > 1.0 - 0.01 {
            return Some(b);
        }
        let lerp = |x, y| x + (y - x) * f;
        Some(Material {
            ambient: lerp(a.ambient, b.ambient),
            // Upstream morphMaterial overwrites diffuse with the reflection intensity.
            diffuse: lerp(a.reflection_intensity, b.reflection_intensity),
            phong: lerp(a.phong, b.phong),
            exponent: lerp(a.exponent, b.exponent),
            phong_rgb: std::array::from_fn(|i| lerp(a.phong_rgb[i], b.phong_rgb[i])),
            reflection_intensity: lerp(a.reflection_intensity, b.reflection_intensity),
        })
    }

    pub(crate) fn shade(&self, surface: &Surface<'_>, weight: f64) -> Option<[f64; 3]> {
        let normal = surface.normal?;
        let avg = surface
            .visibility
            .filter(|v| !v.is_empty())
            .map_or(1.0, |v| v.iter().sum::<f64>() / v.len() as f64);
        let visibility = |i: usize, light: &Light| {
            if light.cast {
                surface.visibility.map_or(avg, |v| v[i])
            } else {
                avg
            }
        };
        let scale = 1.0 / 255.0;
        let raw = if let Some(m) = self.material(surface.material) {
            let (mut ambient, mut diffuse) = (m.ambient, m.diffuse);
            if let Some([intensity, affect_diffuse]) = self.ao {
                let a = surface.occlusion * intensity.clamp(0.0, 4.0);
                ambient -= a;
                diffuse -= a * affect_diffuse;
            }
            let nonnegative = |v| if v <= 0.0 { 0.0 } else { v };
            ambient = nonnegative(ambient);
            diffuse = nonnegative(diffuse);
            let obj: [f64; 3] = std::array::from_fn(|i| surface.rgb[i] * self.balance[i] * scale);
            let mut raw = obj.map(|v| v * (ambient * avg));
            for (i, light) in self.lights.iter().enumerate() {
                let vis = visibility(i, light);
                let [x, y, z] = light.direction;
                let [nx, ny, nz] = normal;
                let dot = x * nx + y * ny + z * nz;
                if dot > 1e-8 {
                    let amount = vis * dot * diffuse * light.intensity;
                    for c in 0..3 {
                        raw[c] += (light.rgb[c] + obj[c] * ambient / 3.0) * amount;
                    }
                }
                if m.phong > 1e-8 {
                    let reflected = [x - 2.0 * dot * nx, y - 2.0 * dot * ny, z - 2.0 * dot * nz];
                    let vr = 0.0 * reflected[0] + 0.0 * reflected[1] + reflected[2];
                    if vr < 1e-8 {
                        let amount =
                            vis * specular_pow(-vr, m.exponent) * m.phong * light.intensity;
                        for (dst, src) in raw.iter_mut().zip(m.phong_rgb) {
                            *dst += src * amount;
                        }
                    }
                }
            }
            raw
        } else {
            let v = self
                .lights
                .iter()
                .enumerate()
                .map(|(i, l)| visibility(i, l))
                .sum::<f64>()
                .clamp(0.0, 1.0);
            surface.background.map(|c| (c * scale) * v)
        };
        Some(raw.map(|v| 0.0 + v * weight * 255.0))
    }
}
