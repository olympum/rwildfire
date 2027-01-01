// SPDX-License-Identifier: GPL-3.0-or-later
#[allow(dead_code)]
#[path = "../src/weighting_field.rs"]
mod weighting_field;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java cubic trace")?;
    let data = std::fs::read(input)?;
    assert_eq!(data.len(), 16_384 * 32);
    for (i, row) in data.as_chunks::<32>().0.iter().enumerate() {
        let values = row.as_chunks::<8>().0;
        let [x, y, z, expected] = std::array::from_fn(|j| f64::from_be_bytes(values[j]));
        let (seed, frequency, gain, lacunarity, octaves) = if i < 8192 {
            (1337, 1.0, 0.5, 2.0, 3)
        } else {
            (1289, 1.7304, 0.012, 0.524, 3)
        };
        let params = weighting_field::FractalParams::new(
            weighting_field::FractalKind::Fbm,
            octaves,
            gain as f32,
            lacunarity as f32,
        );
        let actual = weighting_field::sample_noise(
            weighting_field::NoiseKind::CubicFractal(params),
            [x, y, z],
            seed,
            frequency as f32,
        );
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "row {i}: ({x}, {y}, {z})"
        );
    }
    println!("Cubic weighting: 16384 input points match Java bit-for-bit");
    Ok(())
}
