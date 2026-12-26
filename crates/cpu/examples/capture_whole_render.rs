use rwildfire_cpu::{backdrop::load_scene_file, scene, Antialias, RenderRequest};
use std::{
    error::Error,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (corpus, no_denoising, solid_no_denoising, args) = match args.split_last() {
        Some((arg, rest)) if arg == "--solid-no-denoising" => (false, false, true, rest),
        Some((arg, rest)) if arg == "--cpu-no-denoising" => (false, true, false, rest),
        Some((arg, rest)) if arg == "--corpus" => (true, false, false, rest),
        _ => (false, false, false, args.as_slice()),
    };
    let [flame, prefix, width, height, quality, seed, amount, radius] = args else {
        return Err("expected FLAME PREFIX WIDTH HEIGHT QUALITY SEED AMOUNT RADIUS [--corpus | --cpu-no-denoising | --solid-no-denoising]".into());
    };
    if solid_no_denoising {
        if [width.as_str(), height, quality, seed, amount, radius]
            != ["160", "120", "20", "741103597", "0.25", "0.5"]
        {
            eprintln!("solid no-denoising capture requires 160 120 20 741103597 0.25 0.5");
            std::process::exit(21);
        }
        let xml = fs::read_to_string(flame)?;
        let mut raster = Vec::new();
        let pixels = match rwildfire_cpu::render_solid_no_denoising_oracle(&xml, &mut raster) {
            Ok(pixels) => pixels,
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(21);
            }
        };
        fs::write(Path::new(prefix).with_extension("solid"), raster)?;
        fs::write(
            Path::new(prefix).with_extension("rgb"),
            pixels.as_flattened(),
        )?;
        return Ok(());
    }
    let scene = if no_denoising {
        let xml = fs::read_to_string(flame)?;
        let scene = scene::parse_cpu_no_denoising_still(&xml)?;
        if scene.background_image_path().is_some() {
            return Err("CPU no-denoising capture does not open external backdrops".into());
        }
        scene
    } else if corpus {
        let bytes = fs::read(flame)?;
        if [width.as_str(), height, quality, seed, amount, radius]
            == ["160", "120", "20", "741103597", "0.25", "0.5"]
        {
            if let Ok(xml) = std::str::from_utf8(&bytes) {
                if roxmltree::Document::parse(xml).is_ok_and(|doc| {
                    doc.root_element().attribute("sld_render_enabled") == Some("1")
                }) {
                    let mut raster = Vec::new();
                    let pixels = match rwildfire_cpu::render_solid_oracle(xml, &mut raster) {
                        Ok(pixels) => pixels,
                        Err(err) => {
                            eprintln!("{err}");
                            std::process::exit(21);
                        }
                    };
                    fs::write(Path::new(prefix).with_extension("solid"), raster)?;
                    fs::write(
                        Path::new(prefix).with_extension("rgb"),
                        pixels.as_flattened(),
                    )?;
                    return Ok(());
                }
            }
        }
        let scene = match std::str::from_utf8(&bytes)
            .map_err(|err| err.to_string())
            .and_then(if cfg!(target_os = "linux") {
                scene::parse_linux_corpus_still
            } else {
                scene::parse_with_density_radius_zero
            }) {
            Ok(scene) => scene,
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(21);
            }
        };
        if scene.background_image_path().is_some() {
            eprintln!("external backdrop");
            std::process::exit(22);
        }
        scene
    } else {
        load_scene_file(Path::new(flame))?
    };
    let mut request = RenderRequest::from_scene(
        &scene,
        width.parse()?,
        height.parse()?,
        quality.parse()?,
        seed.parse()?,
    );
    if corpus || amount != "document" || radius != "document" {
        request.antialias = Antialias {
            amount: amount.parse()?,
            radius: radius.parse()?,
        };
    }
    let job = request.resolve(&scene)?;
    let settings = job.settings();
    let mut output = BufWriter::new(fs::File::create(
        Path::new(prefix).with_extension("raster"),
    )?);
    for dimension in [settings.raster_width, settings.raster_height] {
        output.write_all(&u32::try_from(dimension)?.to_be_bytes())?;
    }
    let capture = |bins: &[rwildfire_cpu::Bin]| {
        let write = || -> std::io::Result<()> {
            for bin in bins {
                output.write_all(&bin.count.to_be_bytes())?;
                for channel in bin.rgb {
                    output.write_all(&channel.to_be_bytes())?;
                }
            }
            output.flush()
        };
        let mut write = write;
        write().map_err(|err| err.to_string())
    };
    let (extension, pixels) = if scene.bg_transparency {
        ("rgba", job.render_rgba_with_raster(capture)?)
    } else {
        ("rgb", job.render_with_raster(capture)?)
    };
    fs::write(Path::new(prefix).with_extension(extension), pixels)?;
    Ok(())
}
