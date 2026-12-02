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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java solid AO trace")?;
    let data = std::fs::read(input)?;
    let words: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_be_bytes)
        .collect();
    let (width, height) = (words[0] as usize, words[1] as usize);
    assert_eq!((width, height), (322, 242));
    let n = width * height;
    let exp_offset = (2 + 6 * n) * 4;
    assert_eq!(data.len(), exp_offset + 8192 * 16);
    for (i, row) in data[exp_offset..].as_chunks::<16>().0.iter().enumerate() {
        let [arg, expected] = row.as_chunks::<8>().0 else {
            unreachable!()
        };
        let arg = f64::from_be_bytes(*arg);
        assert_eq!(
            solid_ao::exp(arg).to_bits(),
            u64::from_be_bytes(*expected),
            "AO exp row {i}: {arg}"
        );
    }
    println!("Solid AO exp: 8192 binary64 results match Java bit-for-bit");
    let (mut depth, mut normals) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for [z, nx, ny, nz] in words[2..2 + 4 * n]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|row| row.map(f32::from_bits))
    {
        depth.push(z);
        normals.push([nx, ny, nz]);
    }
    for (case, blur_radius) in [0.25, 1.5].into_iter().enumerate() {
        let actual = solid_ao::calculate(
            width,
            height,
            &depth,
            &normals,
            &solid_ao::AoSettings {
                search_radius: 4.0,
                blur_radius,
                falloff: 0.5,
                radial_samples: 6,
                azimuth_samples: 7,
            },
        );
        let expected = &words[2 + (4 + case) * n..2 + (5 + case) * n];
        assert_eq!(actual.len(), expected.len());
        let mut positive = 0;
        for (i, (v, &bits)) in actual.into_iter().zip(expected).enumerate() {
            assert!(v.is_finite() && v >= 0.0);
            assert_eq!(
                v.to_bits(),
                bits,
                "AO blur {blur_radius} at ({}, {})",
                i % width,
                i / width
            );
            positive += usize::from(v > 0.0);
        }
        assert!(positive > n / 2);
        println!(
            "Solid AO (blur {blur_radius}): {n} bins match Java bit-for-bit ({positive} positive)"
        );
    }
    Ok(())
}
