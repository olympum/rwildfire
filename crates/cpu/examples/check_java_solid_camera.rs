// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/angle_reduce.rs"]
mod angle_reduce;
#[path = "../src/camera_matrix.rs"]
mod camera_matrix;
#[path = "../src/fast_sin.rs"]
mod fast_sin;
#[path = "../src/solid_camera.rs"]
mod solid_camera;
use solid_camera::{Camera, View};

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
    fn doubles<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| f64::from_be_bytes(self.take()))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::fs::read(std::env::args_os().nth(1).ok_or("expected camera trace")?)?;
    let mut t = Trace(&data);
    let mut total = 0;
    let mut accepted = 0;
    for c in 0..t.size() {
        let (image, border, raster) = ([t.size(), t.size()], t.size(), [t.size(), t.size()]);
        let [ppu] = t.doubles();
        let center = t.doubles();
        let orientation = t.doubles();
        let [perspective] = t.doubles();
        let position = t.doubles();
        let camera = Camera {
            orientation,
            perspective,
            position,
        };
        let view = View::new(camera, image, raster, border, ppu, center);
        for row in 0..t.size() {
            let xyz = t.doubles();
            total += 1;
            let expected = match t.take::<1>()[0] {
                0 => None,
                1 => Some(t.doubles::<3>()),
                _ => panic!("invalid acceptance flag"),
            };
            let actual = view.project(xyz);
            assert_eq!(
                actual.map(|v| v.map(f64::to_bits)),
                expected.map(|v| v.map(f64::to_bits)),
                "camera case {c}, row {row}: {xyz:?}, Java {expected:?}, Rust {actual:?}"
            );
            accepted += usize::from(actual.is_some());
        }
    }
    assert!(t.0.is_empty());
    assert!(accepted > 0 && total > accepted);
    println!("Solid camera: {total} decisions ({accepted} accepted) match Java bit-for-bit");
    Ok(())
}
