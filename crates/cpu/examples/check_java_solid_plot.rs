// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/angle_reduce.rs"]
mod angle_reduce;
#[path = "../src/antialias.rs"]
mod antialias;
#[path = "../src/camera_matrix.rs"]
mod camera_matrix;
#[allow(dead_code)] // Standalone oracle uses only projection and jitter helpers.
#[path = "../src/fast_pow.rs"]
mod fast_pow;
#[path = "../src/fast_sin.rs"]
mod fast_sin;
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[path = "../src/java_half_power.rs"]
mod java_half_power;
#[path = "../src/java_log.rs"]
mod java_log;
#[path = "../src/marsaglia.rs"]
mod marsaglia;
#[path = "../src/solid_camera.rs"]
mod solid_camera;
#[path = "../src/solid_plot.rs"]
mod solid_plot;
#[allow(dead_code)] // Standalone oracle uses only projection and jitter helpers.
#[path = "../src/solid_shadow.rs"]
mod solid_shadow;
use solid_plot::{PlotPoint, Plotter};
use std::io::{Cursor, Read};

fn take<const N: usize>(data: &mut impl Read) -> [u8; N] {
    let mut buffer = [0; N];
    data.read_exact(&mut buffer).unwrap();
    buffer
}
fn boolean(data: &mut impl Read) -> bool {
    match take::<1>(data)[0] {
        0 => false,
        1 => true,
        _ => panic!("invalid boolean"),
    }
}
fn real(data: &mut impl Read) -> f64 {
    f64::from_be_bytes(take(data))
}
fn integer(data: &mut impl Read) -> usize {
    u32::from_be_bytes(take(data)) as usize
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read(std::env::args_os().nth(1).ok_or("expected plot trace")?)?;
    let mut data = Cursor::new(&source);
    let rows = integer(&mut data);
    let raster = [322, 242];
    let view = solid_camera::View::new(
        solid_camera::Camera {
            orientation: [1.4227924062257775, 0.0, 0.0, 0.0],
            perspective: 0.2168,
            position: [0.0; 3],
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            focus: None,
        },
        [160, 120],
        raster,
        1,
        78.72,
        [0.11, -0.24],
    );
    let plotter = Plotter {
        view: &view,
        raster,
        lights: &[Some(solid_shadow::LightProjection::new(34.0, 110.0)), None],
        antialias: antialias::Antialias {
            amount: 0.25,
            radius: 0.5,
        },
    };
    let mut rng = marsaglia::Marsaglia::seeded(741103597);
    let (mut shadow_only, mut receiver, mut cameras, mut lights) = (0, 0, 0, 0);
    for row in 0..rows {
        let world = std::array::from_fn(|_| real(&mut data));
        let hidden = boolean(&mut data);
        let receive_only_shadows = boolean(&mut data);
        let expected_light =
            boolean(&mut data).then(|| std::array::from_fn(|_| real(&mut data).to_bits()));
        let expected_camera = boolean(&mut data).then(|| {
            (
                [integer(&mut data), integer(&mut data)],
                real(&mut data).to_bits(),
                0.0_f64.to_bits(),
            )
        });
        let mut light = None;
        let camera = plotter.route(
            PlotPoint {
                world,
                hidden,
                receive_only_shadows,
            },
            &mut rng,
            |i, p| {
                assert_eq!(i, 0);
                assert!(light.replace(p.map(f64::to_bits)).is_none());
            },
        );
        assert_eq!(light, expected_light, "light row {row}");
        assert_eq!(
            camera
                .as_ref()
                .map(|s| (s.pixel, s.depth.to_bits(), s.focus_distance.to_bits())),
            expected_camera,
            "camera row {row}"
        );
        cameras += usize::from(camera.is_some());
        lights += usize::from(light.is_some());
        shadow_only += usize::from(light.is_some() && camera.is_none());
        receiver += usize::from(receive_only_shadows && camera.is_some());
    }
    assert_eq!(
        rng.next().to_bits(),
        real(&mut data).to_bits(),
        "final jitter RNG position"
    );
    assert_eq!(data.position() as usize, source.len());
    assert!(shadow_only > 0 && receiver > 0);
    println!("Solid plot: {rows} rows, {cameras} camera, {lights} light, {shadow_only} off-camera casters, {receiver} visible receivers");
    Ok(())
}
