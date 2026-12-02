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
#[path = "../src/solid_shadow.rs"]
mod solid_shadow;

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

#[derive(Clone, Copy)]
struct Surface {
    origin: [f32; 3],
    rgb: [f32; 3],
    material: f32,
    dof: f32,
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
    let mut lights: Vec<_> = (0..nlights)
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
    let n = w.checked_mul(h).expect("raster dimensions overflow");
    let mut geom = solid_geometry::SolidGeometry::new(w, h);
    let mut surfaces = vec![
        Surface {
            origin: [-f32::MAX; 3],
            rgb: [0.0; 3],
            material: 0.0,
            dof: 0.0
        };
        n
    ];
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
                let (x, y) = (trace.size(), trace.size());
                let (depth, origin, rgb, material, distance, receive_only) = (
                    trace.double(),
                    trace.triple(),
                    trace.triple(),
                    trace.double(),
                    trace.double(),
                    trace.flag(),
                );
                if geom.plot(x, y, depth, origin) {
                    surfaces[y * w + x] = Surface {
                        origin: origin.map(|v| v as f32),
                        rgb: if rgb.into_iter().all(|v| v >= 0.0) {
                            rgb.map(|v| v as f32)
                        } else {
                            [0.0; 3]
                        },
                        material: if receive_only { -1.0 } else { material as f32 },
                        dof: distance as f32,
                    };
                }
            }
        } else {
            assert_eq!(
                count, 8192,
                "expected full light batches from the native worker"
            );
            light_count += count;
            let (_, map) = lights[usize::try_from(light)?]
                .as_mut()
                .expect("batch from noncasting light");
            for _ in 0..count {
                map.plot(trace.triple());
            }
        }
    }
    assert!(trace.0.is_empty());
    assert!(camera_count > 0 && light_count > 40960);
    let depth: Vec<_> = (0..n)
        .map(|i| geom.depth_at(i % w, i / w).unwrap_or(-f32::MAX))
        .collect();
    let normals: Vec<_> = (0..n)
        .map(|i| geom.normal_at(i % w, i / w).unwrap_or([-f32::MAX; 3]))
        .collect();
    let occlusion = if ao_enabled {
        solid_ao::calculate(w, h, &depth, &normals, &settings)
    } else {
        vec![0.0; n]
    };
    let (wf, hf) = (w as f64, h as f64);
    let dof_amount = if dof > 1e-8 {
        dof * fast_sqrt::sqrt(wf * wf + hf * hf) / (1000.0 * oversample as f64)
    } else {
        0.0
    };
    for value in [w, h, nlights] {
        out.write_all(&u32::try_from(value)?.to_be_bytes())?;
    }
    let mut occupied = 0;
    let mut shaded = 0;
    for i in 0..n {
        let surface = surfaces[i];
        let present = normals[i][0] != -f32::MAX;
        occupied += usize::from(present);
        let bit = u8::from(present);
        out.write_all(&[bit, bit, 1, 1, 1])?;
        let (rgb, normal, z) = if present {
            (surface.rgb, normals[i], depth[i])
        } else {
            ([0.0; 3], [0.0; 3], 0.0)
        };
        for value in rgb
            .into_iter()
            .chain(normal)
            .chain([z, occlusion[i], surface.material])
            .map(f64::from)
            .chain([(f64::from(surface.dof) * dof_amount).abs()])
        {
            out.write_all(&value.to_be_bytes())?;
        }
        for light in &lights {
            let visibility = light.as_ref().map_or(1.0, |(projection, map)| {
                map.visibility(projection, surface.origin)
            });
            shaded += usize::from(visibility < 1.0);
            out.write_all(&visibility.to_be_bytes())?;
        }
    }
    out.flush()?;
    assert!(occupied > 0 && shaded > 0);
    println!("Solid batches: {camera_count} camera, {light_count} light, {occupied} occupied, {shaded} shadowed light bins");
    Ok(())
}
