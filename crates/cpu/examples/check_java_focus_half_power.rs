// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "../src/java_half_power.rs"]
mod java_half_power;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let data = std::fs::read(
        std::env::args_os()
            .nth(1)
            .ok_or("expected half-power trace")?,
    )?;
    assert_eq!(data.len(), (65536 + 6) * 16);
    let mut distinct_from_sqrt = 0;
    for (row, pair) in data.as_chunks::<16>().0.iter().enumerate() {
        let x = f64::from_be_bytes(pair[..8].try_into()?);
        let expected = u64::from_be_bytes(pair[8..].try_into()?);
        assert_eq!(
            java_half_power::half_power(x).to_bits(),
            expected,
            "half-power row {row}: {x:e}"
        );
        if x > 0.0 && x.sqrt().to_bits() != expected {
            distinct_from_sqrt += 1;
        }
    }
    assert!(
        distinct_from_sqrt > 0,
        "oracle cannot distinguish half-power from sqrt"
    );
    println!(
        "{} half-powers match Java bit-for-bit ({distinct_from_sqrt} differ from sqrt)",
        data.len() / 16
    );
    Ok(())
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    std::process::exit(2);
}
