// SPDX-License-Identifier: GPL-3.0-or-later
pub struct Trace<'a>(pub &'a [u8]);
impl Trace<'_> {
    pub fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        head.try_into().unwrap()
    }
    pub fn size(&mut self) -> usize {
        u32::from_be_bytes(self.take()) as usize
    }
    pub fn double(&mut self) -> f64 {
        f64::from_be_bytes(self.take())
    }
    pub fn triple(&mut self) -> [f64; 3] {
        std::array::from_fn(|_| self.double())
    }
    pub fn flag(&mut self) -> bool {
        match self.take::<1>()[0] {
            0 => false,
            1 => true,
            _ => panic!("invalid flag"),
        }
    }
}

pub fn lighting(t: &mut Trace<'_>) -> Lighting {
    let balance = t.triple();
    let ao = t.flag();
    let ao_params = [t.double(), t.double()];
    let n = t.size();
    Lighting {
        balance,
        ao: ao.then_some(ao_params),
        lights: (0..n)
            .map(|_| Light {
                cast: t.flag(),
                direction: Light::direction(t.double(), t.double()),
                intensity: t.double(),
                rgb: t.triple(),
            })
            .collect(),
        materials: (0..t.size())
            .map(|_| Material {
                ambient: t.double(),
                diffuse: t.double(),
                phong: t.double(),
                exponent: t.double(),
                phong_rgb: t.triple(),
                reflection_intensity: t.double(),
                light_diff_func: LightDiffFuncPreset::Cosa,
            })
            .collect(),
    }
}
use crate::solid_shading::{Light, LightDiffFuncPreset, Lighting, Material};
