// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/angle_reduce.rs"]
mod angle_reduce;
#[path = "../src/fast_atan.rs"]
mod fast_atan;
#[allow(dead_code)] // Only exp is needed by AO.
#[path = "../src/fast_pow.rs"]
mod fast_pow;
#[path = "../src/fast_sin.rs"]
mod fast_sin;
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[path = "../src/marsaglia.rs"]
mod marsaglia;
#[path = "../src/solid_ao.rs"]
mod solid_ao;
#[path = "../src/solid_geometry.rs"]
mod solid_geometry;
#[path = "../src/solid_raster.rs"]
mod solid_raster;
#[path = "../src/solid_shadow.rs"]
mod solid_shadow;

use solid_raster::{CameraHit, SolidRaster};
use std::io::{BufWriter, Write};

struct Trace<'a>(&'a [u8]);
impl Trace<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        head.try_into().unwrap()
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.take())
    }
    fn size(&mut self) -> usize {
        self.int().try_into().unwrap()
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
    let mut args = std::env::args_os().skip(1);
    let data = std::fs::read(args.next().ok_or("expected Java batch trace")?)?;
    let mut out = BufWriter::new(std::fs::File::create(
        args.next().ok_or("expected output raster")?,
    )?);
    let mut trace = Trace(&data);
    let (w, h) = (trace.size(), trace.size());
    let (dof, oversample) = (trace.double(), trace.size());
    let ao_enabled = trace.flag();
    let settings = solid_ao::AoSettings {
        search_radius: trace.double(),
        blur_radius: trace.double(),
        falloff: trace.double(),
        radial_samples: trace.size(),
        azimuth_samples: trace.size(),
    };
    let (map_size, scale, bias) = (trace.int(), trace.double(), trace.double());
    let nlights = trace.size();
    let lights: Vec<_> = (0..nlights)
        .map(|_| {
            let cast = trace.flag();
            let (alt, az, intensity) = (trace.double(), trace.double(), trace.double());
            cast.then(|| {
                (
                    solid_shadow::LightProjection::new(alt, az),
                    solid_shadow::FastShadowMap::new(map_size, scale, bias, intensity),
                )
            })
        })
        .collect();
    let mut raster = SolidRaster::new([w, h], lights);
    let (mut camera_count, mut light_count) = (0, 0);
    loop {
        let light = trace.int();
        if light == -2 {
            break;
        }
        let count = trace.size();
        assert!((1..=8192).contains(&count));
        if light == -1 {
            camera_count += count;
            for _ in 0..count {
                raster.camera(CameraHit {
                    pixel: [trace.size(), trace.size()],
                    depth: trace.double(),
                    origin: trace.triple(),
                    rgb: trace.triple(),
                    material: trace.double(),
                    distance: trace.double(),
                    receive_only: trace.flag(),
                });
            }
        } else {
            assert_eq!(
                count, 8192,
                "expected full light batches from the native worker"
            );
            light_count += count;
            let index = usize::try_from(light)?;
            for _ in 0..count {
                raster.light(index, trace.triple());
            }
        }
    }
    assert!(trace.0.is_empty());
    assert!(camera_count > 0 && light_count > 40960);
    let raster = raster.finish(ao_enabled.then_some(&settings), dof, oversample);
    for value in [w, h, nlights] {
        out.write_all(&u32::try_from(value)?.to_be_bytes())?;
    }
    let mut occupied = 0;
    let mut shaded = 0;
    let shadows = u8::from(raster.has_shadows);
    for (bin, visibility) in raster
        .bins
        .iter()
        .zip(raster.visibility.chunks_exact(nlights))
    {
        occupied += usize::from(bin.present);
        let bit = u8::from(bin.present);
        out.write_all(&[bit, bit, 1, 1, shadows])?;
        for value in bin
            .rgb
            .into_iter()
            .chain(bin.normal)
            .chain([bin.depth, bin.ao, bin.material])
            .map(f64::from)
            .chain([bin.distance])
        {
            out.write_all(&value.to_be_bytes())?;
        }
        for &value in visibility {
            let value = if raster.has_shadows { value } else { 0.0 };
            shaded += usize::from(value < 1.0);
            out.write_all(&value.to_be_bytes())?;
        }
    }
    out.flush()?;
    assert!(occupied > 0 && shaded > 0);
    println!("Solid batches: {camera_count} camera, {light_count} light, {occupied} occupied, {shaded} shadowed light bins");
    Ok(())
}
