use rwildfire_cpu::{backdrop::load_scene_file, RenderRequest, PREVIEW_SEED};
use std::{env, fs::OpenOptions, io::BufWriter, process::ExitCode};

const USAGE: &str = "Usage: rwildfire-cpu INPUT.flame OUTPUT.png [SAMPLES_PER_PIXEL]\nSingle-thread CPU preview. Writes a new PNG at twice the scene size. Default: 100 samples/pixel.
       rwildfire-cpu --solid-corpus INPUT.flame OUTPUT.png
Experimental solid still: Linux x86-64, 160x120, quality 20, fixed seed, opaque FAST or OFF shadows; active DOF requires FAST with new exponent-two focus and SINEPOW15.";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.iter().any(|v| v == "--help" || v == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|arg| arg == "--solid-corpus") {
        return match args.as_slice() {
            [_, input, output] => report(run_solid(input, output)),
            _ => {
                eprintln!("{USAGE}");
                ExitCode::from(2)
            }
        };
    }
    let quality = match args.get(2) {
        None => Some(100),
        Some(v) => v.to_str().and_then(|v| v.parse().ok()).filter(|v| *v > 0),
    };
    if let (2..=3, Some(quality)) = (args.len(), quality) {
        report(run(&args[0], &args[1], quality))
    } else {
        eprintln!("{USAGE}");
        ExitCode::from(2)
    }
}

fn report(result: Result<(), Box<dyn std::error::Error>>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rwildfire-cpu: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_solid(
    input: &std::ffi::OsStr,
    output: &std::ffi::OsStr,
) -> Result<(), Box<dyn std::error::Error>> {
    let xml = std::fs::read_to_string(input)?;
    let pixels = rwildfire_cpu::render_solid_oracle(&xml, std::io::sink())?;
    write_png(
        output,
        [160, 120],
        png::ColorType::Rgb,
        pixels.as_flattened(),
    )
}

fn run(
    input: &std::ffi::OsStr,
    output: &std::ffi::OsStr,
    quality: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let scene = load_scene_file(std::path::Path::new(input))?;
    let width = scene.width.checked_mul(2).ok_or("image width overflow")?;
    let height = scene.height.checked_mul(2).ok_or("image height overflow")?;
    let job =
        RenderRequest::from_scene(&scene, width, height, quality, PREVIEW_SEED).resolve(&scene)?;
    let (color, pixels) = if scene.bg_transparency {
        (png::ColorType::Rgba, job.render_rgba()?)
    } else {
        (png::ColorType::Rgb, job.render()?)
    };
    write_png(output, [width, height], color, &pixels)
}

fn write_png(
    output: &std::ffi::OsStr,
    [width, height]: [usize; 2],
    color: png::ColorType,
    pixels: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut png = png::Encoder::new(
        BufWriter::new(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?,
        ),
        width as u32,
        height as u32,
    );
    png.set_color(color);
    png.set_depth(png::BitDepth::Eight);
    let mut writer = png.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}
