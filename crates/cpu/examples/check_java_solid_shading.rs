// SPDX-License-Identifier: GPL-3.0-or-later
#[allow(dead_code)]
#[path = "../src/angle_reduce.rs"]
mod angle_reduce;
#[allow(dead_code)]
#[path = "../src/fast_atan.rs"]
mod fast_atan;
#[allow(dead_code)]
#[path = "../src/fast_pow.rs"]
mod fast_pow;
#[allow(dead_code)]
#[path = "../src/fast_sin.rs"]
mod fast_sin;
#[allow(dead_code)]
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[path = "../src/solid_shading.rs"]
mod solid_shading;

use solid_shading::{Light, Lighting, Material, Surface};

struct Trace<'a>(&'a [u8]);
impl Trace<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        head.try_into().unwrap()
    }
    fn size(&mut self) -> usize {
        u32::from_be_bytes(self.take()) as usize
    }
    fn double(&mut self) -> f64 {
        f64::from_be_bytes(self.take())
    }
    fn triple(&mut self) -> [f64; 3] {
        std::array::from_fn(|_| self.double())
    }
    fn flag(&mut self) -> bool {
        match self.take::<1>()[0] {
            0 => false,
            1 => true,
            _ => panic!("invalid flag"),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::fs::read(
        std::env::args_os()
            .nth(1)
            .ok_or("expected Java shading trace")?,
    )?;
    let mut t = Trace(&data);
    let balance = t.triple();
    let ao = t.flag();
    let ao_params = [t.double(), t.double()];
    let n = t.size();
    let lighting = Lighting {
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
            })
            .collect(),
    };
    let rows = t.size();
    let mut shaded = 0;
    let mut shadows = Vec::with_capacity(n);
    for i in 0..rows {
        let has_normal = t.flag();
        let has_shadows = t.flag();
        let (normal, rgb, background) = (t.triple(), t.triple(), t.triple());
        let (material, occlusion, weight) = (t.double(), t.double(), t.double());
        shadows.clear();
        shadows.extend((0..n).map(|_| t.double()));
        let surface = Surface {
            normal: has_normal.then_some(normal),
            rgb,
            background,
            material,
            occlusion,
            visibility: has_shadows.then_some(shadows.as_slice()),
        };
        let expected = t.flag();
        let colors = t.triple();
        let actual = lighting.shade(&surface, weight);
        assert_eq!(actual.is_some(), expected, "shading flag at row {i}");
        if let Some(rgb) = actual {
            shaded += 1;
            assert_eq!(
                rgb.map(|v| if v.is_nan() {
                    0x7ff8_0000_0000_0000
                } else {
                    v.to_bits()
                }),
                colors.map(f64::to_bits),
                "shading row {i}, material {material}, Java {colors:?}, Rust {rgb:?}"
            );
        }
    }
    assert!(t.0.is_empty());
    assert!(shaded > 0 && shaded < rows);
    println!("Solid shading: {rows} rows ({shaded} shaded) match Java bit-for-bit");
    Ok(())
}
