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
#[path = "../src/filter.rs"]
mod filter;
#[allow(dead_code)]
#[path = "../src/saturation.rs"]
mod saturation;
#[allow(dead_code)]
#[path = "../src/solid_pixels.rs"]
mod solid_pixels;
#[allow(dead_code)]
#[path = "../src/solid_shading.rs"]
mod solid_shading;
mod solid_trace;
use solid_pixels::{SolidPixels, Tone};
use solid_shading::Surface;
use solid_trace::{lighting, Trace};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let settings = std::fs::read(args.next().ok_or("expected settings")?)?;
    let mut t = Trace(&settings);
    let lighting = lighting(&mut t);
    let oversample = t.size();
    assert!((1..=2).contains(&oversample));
    let radius = t.double();
    let kind = match t.take::<1>()[0] {
        0 => filter::PrimaryKernel::MitchellSmooth,
        1 => filter::PrimaryKernel::Gaussian,
        _ => return Err("unsupported kernel".into()),
    };
    assert!(kind.supports_radius(radius));
    let filter = kind.build(radius, oversample);
    assert!(filter.size > 1, "empty filter is outside this replay");
    let tone = Tone {
        background: [
            t.size().try_into()?,
            t.size().try_into()?,
            t.size().try_into()?,
        ],
        gamma: t.double(),
        opacity: t.double(),
        saturation: t.double(),
    };
    assert!(t.0.is_empty());
    let bytes = std::fs::read(args.next().ok_or("expected solid raster")?)?;
    let mut t = Trace(&bytes);
    let (w, h, nlights) = (t.size(), t.size(), t.size());
    assert_eq!(nlights, lighting.lights.len());
    let border = filter.border(oversample);
    let dim = |d: usize| {
        assert!(d > 2 * border && (d - 2 * border).is_multiple_of(oversample));
        (d - 2 * border) / oversample
    };
    let (width, height) = (dim(w), dim(h));
    let mut vis = Vec::new();
    let mut raster = Vec::new();
    for _ in 0..w * h {
        let (has_color, has_normal, _, _, has_shadows) =
            (t.flag(), t.flag(), t.flag(), t.flag(), t.flag());
        let (rgb, normal, _, occlusion, material, dof) = (
            t.triple(),
            t.triple(),
            t.double(),
            t.double(),
            t.double(),
            t.double(),
        );
        assert_eq!(dof, 0.0, "DOF outside this replay");
        vis.extend((0..nlights).map(|_| t.double()));
        raster.push((has_color && has_normal).then_some((
            rgb,
            normal,
            occlusion,
            material,
            has_shadows,
        )));
    }
    assert!(t.0.is_empty());
    let raster: Vec<_> = raster
        .into_iter()
        .enumerate()
        .map(|(i, bin)| {
            bin.map(|(rgb, normal, occlusion, material, has_shadows)| {
                assert!(material >= 0.0, "receive-only shadows outside pixel replay");
                Surface {
                    rgb,
                    normal: Some(normal),
                    occlusion,
                    material,
                    background: [0.0; 3],
                    visibility: has_shadows.then_some(&vis[i * nlights..(i + 1) * nlights]),
                }
            })
        })
        .collect();
    let render = SolidPixels {
        raster: &raster,
        stride: w,
        lighting: &lighting,
        filter: &filter,
        oversample,
    };
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&tone.pixel(render.shade(x, y)));
        }
    }
    std::fs::write(args.next().ok_or("expected pixel output path")?, pixels)?;
    Ok(())
}
