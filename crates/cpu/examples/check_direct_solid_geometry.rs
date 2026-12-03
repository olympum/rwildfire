// SPDX-License-Identifier: GPL-3.0-or-later
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let xml = std::fs::read_to_string(args.next().ok_or("expected fixture")?)?;
    let reference = args
        .next()
        .ok_or("expected reference trace, -, or --render")?;
    let output = args.next();
    let rgb_output = if reference == "--render" {
        Some(args.next().ok_or("expected RGB output")?)
    } else {
        None
    };
    if args.next().is_some() || ((reference == "-" || reference == "--render") && output.is_none())
    {
        return Err(
            "usage: check_direct_solid_geometry FLAME REFERENCE [OUTPUT], or FLAME - OUTPUT".into(),
        );
    }
    if let Some(rgb_output) = rgb_output {
        let pixels = rwildfire_cpu::render_solid_oracle(
            &xml,
            std::io::BufWriter::new(std::fs::File::create(output.unwrap())?),
        )?;
        std::fs::write(rgb_output, pixels.as_flattened())?;
        return Ok(());
    }
    let generated = rwildfire_cpu::solid_oracle_batches(&xml)?;
    if reference != "-" {
        let expected = std::fs::read(reference)?;
        if generated != expected {
            let first = generated
                .iter()
                .zip(&expected)
                .position(|(a, b)| a != b)
                .unwrap_or(generated.len().min(expected.len()));
            return Err(format!(
                "Rust batch differs from Java at byte {first} (Rust length {}, Java length {})",
                generated.len(),
                expected.len()
            )
            .into());
        }
        println!("Direct solid batches match Java byte-for-byte");
    }
    if let Some(output) = output {
        std::fs::write(output, generated)?;
    }
    Ok(())
}
