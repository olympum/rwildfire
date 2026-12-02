// SPDX-License-Identifier: GPL-3.0-or-later
#[path = "../src/fast_ejulia.rs"]
mod fast_ejulia;
#[path = "../src/fast_sqrt.rs"]
mod fast_sqrt;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input = std::env::args_os()
        .nth(1)
        .ok_or("expected Java eJulia math capture")?;
    let data = std::fs::read(input)?;
    const ROWS: usize = 65_536 + 2 * 53 + 6 * 10 + 1;
    assert_eq!(data.len(), ROWS * 40, "invalid oracle trace length");
    for (index, row) in data.as_chunks::<40>().0.iter().enumerate() {
        let values = row.as_chunks::<8>().0;
        let [angle, hyper, acos, sinh, cosh] =
            std::array::from_fn(|i| f64::from_be_bytes(values[i]));
        for (name, input, actual, expected) in [
            ("acos", angle, fast_ejulia::acos(angle), acos),
            ("sinh", hyper, fast_ejulia::sinh(hyper), sinh),
            ("cosh", hyper, fast_ejulia::cosh(hyper), cosh),
        ] {
            if expected.is_nan() {
                assert!(
                    actual.is_nan(),
                    "row {index}: {name}({input:?}) should be NaN"
                );
            } else {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "row {index}: {name}({input:?})"
                );
            }
        }
    }
    println!("eJulia math: {ROWS} input pairs match Java bit-for-bit (NaNs by class)");
    Ok(())
}
