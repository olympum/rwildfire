// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;
#[path = "../src/marsaglia.rs"]
mod marsaglia;
#[path = "../src/strange_attractor.rs"]
mod strange_attractor;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let native = std::fs::read(args.next().ok_or("expected trace")?)?;
    let radius = args.next().ok_or("expected radius")?.parse()?;
    let mesh = strange_attractor::Attractor::build(
        5000,
        1000,
        radius,
        0.03,
        [0.1, 0.0, 0.0],
        [-0.21700000000000003, 0.2692, 1.1],
    )?;
    let mut rng = marsaglia::Marsaglia::seeded(741103597);
    let mut generated = Vec::new();
    for _ in 0..8192 {
        for v in mesh.sample(&mut rng) {
            generated.extend(v.to_be_bytes());
        }
    }
    generated.extend(rng.next().to_be_bytes());
    if generated != native {
        let i = generated
            .iter()
            .zip(&native)
            .position(|(a, b)| a != b)
            .unwrap_or(native.len().min(generated.len()));
        return Err(format!("attractor trace mismatch at byte {i}").into());
    }
    println!("8192 attractor samples and next RNG value match Java bit-for-bit");
    Ok(())
}
