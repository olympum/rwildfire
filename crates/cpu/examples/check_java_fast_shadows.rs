// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/angle_reduce.rs"]
mod angle_reduce;
#[allow(dead_code)] // Only exp is needed by SmoothShadowKernel.
#[path = "../src/fast_pow.rs"]
mod fast_pow;
#[path = "../src/fast_sin.rs"]
mod fast_sin;
#[allow(dead_code)] // Only sqrt is needed by SmoothShadowKernel.
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[allow(dead_code)] // Standalone FAST shadow oracle does not call SMOOTH helpers.
#[path = "../src/solid_shadow.rs"]
mod solid_shadow;

struct Trace<'a>(&'a [u8]);

impl Trace<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        head.try_into().unwrap()
    }

    fn i32(&mut self) -> i32 {
        i32::from_be_bytes(self.take())
    }
    fn f32(&mut self) -> f32 {
        f32::from_be_bytes(self.take())
    }
    fn f64(&mut self) -> f64 {
        f64::from_be_bytes(self.take())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java FAST shadow trace")?;
    let data = std::fs::read(input)?;
    let mut trace = Trace(&data);
    let cases = trace.i32();
    assert!(cases >= 4);
    let mut phases = [false; 4];
    let (mut samples, mut receivers, mut shaded) = (0, 0, 0);
    for case in 0..cases {
        let map_size = trace.i32();
        let pixel_scale = trace.f64();
        let altitude = trace.f64();
        let azimuth = trace.f64();
        let intensity = trace.f64();
        let bias = trace.f64();
        let cast_count = trace.i32();
        let recv_count = trace.i32();
        assert!(cast_count > 0 && recv_count > 0);
        phases[match cast_count {
            ..=40_959 => 0,
            40_960 => 1,
            40_961 => 2,
            _ => 3,
        }] = true;
        let projection = solid_shadow::LightProjection::new(altitude, azimuth);
        let mut map = solid_shadow::FastShadowMap::new(map_size, pixel_scale, bias, intensity);
        for i in 0..cast_count {
            let world = std::array::from_fn(|_| trace.f64());
            let expected = std::array::from_fn(|_| trace.f64().to_bits());
            let actual = projection.project(world);
            assert_eq!(
                actual.map(f64::to_bits),
                expected,
                "projection case {case}, caster {i}"
            );
            map.plot(actual);
        }
        for i in 0..recv_count {
            let world = std::array::from_fn(|_| trace.f32());
            let expected = trace.f64();
            let noncasting = trace.f64();
            let actual = map.visibility(&projection, world);
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "visibility case {case}, receiver {i}"
            );
            assert_eq!(
                noncasting.to_bits(),
                1.0_f64.to_bits(),
                "noncasting case {case}, receiver {i}"
            );
            shaded += i32::from(actual < 1.0);
        }
        samples += cast_count;
        receivers += recv_count;
    }
    assert!(trace.0.is_empty());
    assert!(phases.into_iter().all(|p| p));
    assert!(shaded > 0 && shaded < receivers);
    println!("FAST shadows: {samples} projections and {receivers} receiver visibilities match Java bit-for-bit ({shaded} shaded)");
    Ok(())
}
