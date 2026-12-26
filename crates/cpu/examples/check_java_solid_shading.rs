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
#[allow(dead_code)]
#[path = "../src/solid_shading.rs"]
mod solid_shading;

mod solid_trace;
use solid_shading::Surface;
use solid_trace::{lighting, Trace};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::fs::read(
        std::env::args_os()
            .nth(1)
            .ok_or("expected Java shading trace")?,
    )?;
    let mut t = Trace(&data);
    let lighting = lighting(&mut t);
    let n = lighting.lights.len();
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
