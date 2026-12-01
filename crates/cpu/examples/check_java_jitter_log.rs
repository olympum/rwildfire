// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "../src/java_log.rs"]
mod java_log;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java logarithm capture")?;
    let data = std::fs::read(input)?;
    assert_eq!(data.len(), (65_536 + 11) * 16);
    for row in data.as_chunks::<16>().0 {
        let x = f64::from_be_bytes(row[..8].try_into()?);
        let expected = f64::from_be_bytes(row[8..].try_into()?);
        let actual = java_log::log(x);
        if expected.is_nan() {
            assert!(actual.is_nan(), "log({x:?}) should be NaN");
        } else {
            assert_eq!(actual.to_bits(), expected.to_bits(), "log({x:?})");
        }
    }
    println!(
        "Java Math.log: {} jitter and edge inputs match exactly (NaNs by class)",
        data.len() / 16
    );
    Ok(())
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn main() {
    println!("Java Math.log: x86-64 Linux value comparison not applicable");
}
