// SPDX-License-Identifier: GPL-3.0-or-later
// Port of JWildfire 9.20 LogDensityFilter.addSolidColors and LightDiffFuncPreset materials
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LightDiffFuncPreset {
    Cosa,
    CosaSquare,
    CosaHalve,
    CosaHalveSquare,
}

impl LightDiffFuncPreset {
    fn evaluate(self, cosa: f64) -> f64 {
        match self {
            Self::Cosa => cosa,
            Self::CosaSquare => cosa * cosa,
            Self::CosaHalve => cosa * 0.5 + 0.5,
            Self::CosaHalveSquare => {
                let half = cosa * 0.5 + 0.5;
                half * half
            }
        }
    }
}

#[derive(Clone, Copy)]
enum LightDiffFunc {
    Preset(LightDiffFuncPreset),
    Morphed {
        from: LightDiffFuncPreset,
        to: LightDiffFuncPreset,
        factor: f64,
    },
}

impl LightDiffFunc {
    fn evaluate(self, cosa: f64) -> f64 {
        match self {
            Self::Preset(preset) => preset.evaluate(cosa),
            Self::Morphed { from, to, factor } => {
                let d1 = from.evaluate(cosa);
                let d2 = to.evaluate(cosa);
                d1 + (d2 - d1) * factor
            }
        }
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
    pub(crate) light_diff_func: LightDiffFuncPreset,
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
    fn material(&self, index: f64) -> Option<(Material, LightDiffFunc)> {
        if index < 0.0 {
            return None;
        }
        let last = *self.materials.last()?;
        let from = index as usize;
        if from >= self.materials.len() {
            return Some((last, LightDiffFunc::Preset(last.light_diff_func)));
        }
        let a = self.materials[from];
        let b = self.materials[(from + 1) % self.materials.len()];
        let f = index - index.trunc();
        if f < 0.01 {
            return Some((a, LightDiffFunc::Preset(a.light_diff_func)));
        }
        if f > 1.0 - 0.01 {
            return Some((b, LightDiffFunc::Preset(b.light_diff_func)));
        }
        let lerp = |x, y| x + (y - x) * f;
        Some((
            Material {
                ambient: lerp(a.ambient, b.ambient),
                // Upstream morphMaterial overwrites diffuse with the reflection intensity.
                diffuse: lerp(a.reflection_intensity, b.reflection_intensity),
                phong: lerp(a.phong, b.phong),
                exponent: lerp(a.exponent, b.exponent),
                phong_rgb: std::array::from_fn(|i| lerp(a.phong_rgb[i], b.phong_rgb[i])),
                reflection_intensity: lerp(a.reflection_intensity, b.reflection_intensity),
                light_diff_func: a.light_diff_func,
            },
            LightDiffFunc::Morphed {
                from: a.light_diff_func,
                to: b.light_diff_func,
                factor: f,
            },
        ))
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
        let raw = if let Some((m, diff_func)) = self.material(surface.material) {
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
                    let amount = vis * diff_func.evaluate(dot) * diffuse * light.intensity;
                    for c in 0..3 {
                        raw[c] += (light.rgb[c] + obj[c] * ambient / 3.0) * amount;
                    }
                }
                if m.phong > 1e-8 {
                    let reflected = [x - 2.0 * dot * nx, y - 2.0 * dot * ny, z - 2.0 * dot * nz];
                    let vr = 0.0 * reflected[0] + 0.0 * reflected[1] + reflected[2];
                    if vr < 1e-8 {
                        let amount = vis
                            * specular_pow(diff_func.evaluate(-vr), m.exponent)
                            * m.phong
                            * light.intensity;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn material(preset: LightDiffFuncPreset) -> Material {
        Material {
            ambient: 0.4,
            diffuse: 0.6,
            phong: 0.8,
            exponent: 4.0,
            phong_rgb: [1.0, 0.9, 0.8],
            reflection_intensity: 0.5,
            light_diff_func: preset,
        }
    }

    #[test]
    fn morphed_light_diff_func_interpolates_diffuse_and_specular_independently() {
        let light = Light {
            direction: [0.0, 0.6, 0.8],
            cast: false,
            intensity: 1.0,
            rgb: [1.0, 1.0, 1.0],
        };
        let surface = Surface {
            normal: Some([0.0, 0.0, 1.0]),
            rgb: [128.0, 64.0, 32.0],
            background: [0.0; 3],
            material: 0.25,
            occlusion: 0.0,
            visibility: None,
        };
        // Diffuse-only morph: phong = 0 isolates diffuse evaluation.
        let mut d0 = material(LightDiffFuncPreset::CosaSquare);
        let mut d1 = material(LightDiffFuncPreset::CosaHalve);
        d0.phong = 0.0;
        d1.phong = 0.0;
        let diff_lighting = Lighting {
            balance: [1.0; 3],
            ao: None,
            lights: vec![Light {
                direction: light.direction,
                cast: light.cast,
                intensity: light.intensity,
                rgb: light.rgb,
            }],
            materials: vec![d0, d1],
        };
        let diff_shaded = diff_lighting.shade(&surface, 1.0).unwrap();
        let diff_resp = LightDiffFuncPreset::CosaSquare.evaluate(0.8)
            + (LightDiffFuncPreset::CosaHalve.evaluate(0.8)
                - LightDiffFuncPreset::CosaSquare.evaluate(0.8))
                * 0.25;
        let obj = [128.0 / 255.0, 64.0 / 255.0, 32.0 / 255.0];
        let expected_diff: [f64; 3] = std::array::from_fn(|c| {
            let base = obj[c] * 0.4;
            let added = (1.0 + obj[c] * 0.4 / 3.0) * (diff_resp * 0.5);
            (base + added) * 255.0
        });
        assert_eq!(
            diff_shaded.map(f64::to_bits),
            expected_diff.map(f64::to_bits)
        );

        // Specular-only morph: ambient = diffuse = reflection_intensity = 0 isolates specular evaluation.
        let mut s0 = material(LightDiffFuncPreset::CosaSquare);
        let mut s1 = material(LightDiffFuncPreset::CosaHalve);
        for m in [&mut s0, &mut s1] {
            m.ambient = 0.0;
            m.diffuse = 0.0;
            m.reflection_intensity = 0.0;
        }
        let spec_lighting = Lighting {
            balance: [1.0; 3],
            ao: None,
            lights: vec![light],
            materials: vec![s0, s1],
        };
        let spec_shaded = spec_lighting.shade(&surface, 1.0).unwrap();
        // reflected.z = 0.8 - 2 * 0.8 * 1.0 = -0.8 => vr = -0.8 => -vr = 0.8
        let spec_base = LightDiffFuncPreset::CosaSquare.evaluate(0.8)
            + (LightDiffFuncPreset::CosaHalve.evaluate(0.8)
                - LightDiffFuncPreset::CosaSquare.evaluate(0.8))
                * 0.25;
        let spec_amount = specular_pow(spec_base, 4.0) * 0.8;
        let expected_spec = [1.0, 0.9, 0.8].map(|c| c * spec_amount * 255.0);
        assert_eq!(
            spec_shaded.map(f64::to_bits),
            expected_spec.map(f64::to_bits)
        );
    }

    #[test]
    fn non_cosa_specular_boundary_matches_java_for_small_positive_and_zero_vr() {
        // Choose light direction [0, 1, -5e-9] with normal [0, 0, 1]:
        // dot = -5e-9 (<= 1e-8 so diffuse skipped), reflected.z = +5e-9 => vr = +5e-9 < 1e-8 => -vr = -5e-9.
        let surface = Surface {
            normal: Some([0.0, 0.0, 1.0]),
            rgb: [0.0; 3],
            background: [0.0; 3],
            material: 0.0,
            occlusion: 0.0,
            visibility: None,
        };
        for (preset, vr) in [
            (LightDiffFuncPreset::CosaSquare, 5e-9_f64),
            (LightDiffFuncPreset::CosaHalve, 5e-9_f64),
            (LightDiffFuncPreset::CosaHalveSquare, 5e-9_f64),
            (LightDiffFuncPreset::CosaSquare, -0.0_f64),
            (LightDiffFuncPreset::CosaHalve, -0.0_f64),
            (LightDiffFuncPreset::CosaHalveSquare, -0.0_f64),
        ] {
            let mut m = material(preset);
            m.ambient = 0.0;
            m.diffuse = 0.0;
            m.exponent = 2.5;
            let lighting = Lighting {
                balance: [1.0; 3],
                ao: None,
                lights: vec![Light {
                    direction: [0.0, 1.0, -vr],
                    cast: false,
                    intensity: 1.0,
                    rgb: [1.0; 3],
                }],
                materials: vec![m],
            };
            let shaded = lighting.shade(&surface, 1.0).unwrap();
            let reflected_z = -vr - 2.0 * (-vr) * 1.0;
            let expected_base = preset.evaluate(-reflected_z);
            let expected_amount = specular_pow(expected_base, 2.5) * 0.8;
            let expected = [1.0, 0.9, 0.8].map(|c| c * expected_amount * 255.0);
            assert_eq!(shaded.map(f64::to_bits), expected.map(f64::to_bits));
            assert!(shaded.iter().all(|v| v.is_finite()));
        }
    }
}
