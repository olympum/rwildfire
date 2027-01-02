// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    filter, pixel_xml, render, scene, solid_ao, solid_pixels, solid_raster, solid_shading,
    solid_shadow,
};
use std::io::Write;

type Error = Box<dyn std::error::Error>;

/// Fixed output size of the experimental solid CPU still path.
pub const SOLID_PREVIEW_SIZE: [usize; 2] = [160, 120];

pub(crate) fn render_resolved(
    raster: &solid_raster::ResolvedRaster,
    dimensions: [usize; 2],
    stride: usize,
    filter: &filter::Kernel,
    settings: &pixel_xml::PixelSettings,
    bokeh: Option<&crate::solid_post_dof::Bokeh>,
) -> Vec<[u8; 3]> {
    render_resolved_threads(
        raster,
        dimensions,
        stride,
        filter,
        settings,
        bokeh,
        1,
        &|| false,
    )
    .expect("infallible single-thread solid render")
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_resolved_threads(
    raster: &solid_raster::ResolvedRaster,
    dimensions: [usize; 2],
    stride: usize,
    filter: &filter::Kernel,
    settings: &pixel_xml::PixelSettings,
    bokeh: Option<&crate::solid_post_dof::Bokeh>,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<[u8; 3]>, String> {
    let nlights = settings.lighting.lights.len();
    let surfaces: Vec<_> = raster
        .bins
        .iter()
        .enumerate()
        .map(|(i, bin)| {
            bin.present.then(|| solid_shading::Surface {
                rgb: bin.rgb.map(f64::from),
                normal: Some(bin.normal.map(f64::from)),
                occlusion: f64::from(bin.ao),
                material: f64::from(bin.material),
                background: [0.0; 3],
                visibility: raster
                    .has_shadows
                    .then_some(&raster.visibility[i * nlights..(i + 1) * nlights]),
            })
        })
        .collect();
    let distances: Vec<_> = raster.bins.iter().map(|bin| bin.distance).collect();
    solid_pixels::SolidPixels {
        raster: &surfaces,
        distances: &distances,
        stride,
        lighting: &settings.lighting,
        filter,
        oversample: settings.oversample,
    }
    .render_cancellable_threads(dimensions, &settings.tone, bokeh, threads, cancelled)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShadowMode {
    Off,
    Fast,
    Smooth,
}

#[derive(Clone, Copy)]
struct LightRasterConfig {
    cast: bool,
    altitude: f64,
    azimuth: f64,
    shadow_intensity: f64,
}

struct RasterSettings {
    shadow_mode: ShadowMode,
    dof: f64,
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    focus: Option<crate::solid_camera::Focus>,
    ao_enabled: bool,
    ao: solid_ao::AoSettings,
    lights: Vec<LightRasterConfig>,
    ppu_scale: f64,
    size: i32,
    bias: f64,
    smooth_radius: f64,
}

impl RasterSettings {
    fn header(&self, dims: [usize; 2], oversample: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(77 + self.lights.len() * 25);
        for size in dims {
            out.extend((size as u32).to_be_bytes());
        }
        out.extend(self.dof.to_be_bytes());
        out.extend((oversample as u32).to_be_bytes());
        out.push(u8::from(self.ao_enabled));
        for v in [self.ao.search_radius, self.ao.blur_radius, self.ao.falloff] {
            out.extend(v.to_be_bytes());
        }
        for v in [
            self.ao.radial_samples as u32,
            self.ao.azimuth_samples as u32,
            self.size as u32,
        ] {
            out.extend(v.to_be_bytes());
        }
        for v in [self.ppu_scale, self.bias] {
            out.extend(v.to_be_bytes());
        }
        out.extend((self.lights.len() as u32).to_be_bytes());
        for light in &self.lights {
            out.push(u8::from(light.cast));
            for v in [light.altitude, light.azimuth, light.shadow_intensity] {
                out.extend(v.to_be_bytes());
            }
        }
        out
    }
}

fn raster_settings(
    root: roxmltree::Node<'_, '_>,
    ppu_scale: f64,
    shadow_mode: ShadowMode,
) -> Result<RasterSettings, String> {
    let real = |key: &str, default| -> Result<f64, String> {
        let v = match root.attribute(key) {
            Some(v) => v.parse::<f64>().map_err(|_| format!("invalid {key}"))?,
            None => default,
        };
        if !v.is_finite() {
            return Err(format!("missing or nonfinite {key}"));
        }
        Ok(v)
    };
    let natural = |key, default, min, max| -> Result<u32, String> {
        let v = match root.attribute(key) {
            Some(v) => v.parse::<u32>().map_err(|_| format!("invalid {key}"))?,
            None => default,
        };
        if !(min..=max).contains(&v) {
            return Err(format!("unsupported {key}: {v}"));
        }
        Ok(v)
    };
    let ao_enabled = natural("sld_render_ao_enabled", 1, 0, 1)? != 0;
    let ao = solid_ao::AoSettings {
        search_radius: real("sld_render_ao_search_radius", 4.0)?,
        blur_radius: real("sld_render_ao_blur_radius", 1.5)?,
        falloff: real("sld_render_ao_falloff", 0.5)?,
        radial_samples: natural("sld_render_ao_radius_samples", 6, 1, 16)? as usize,
        azimuth_samples: natural("sld_render_ao_azimuth_samples", 7, 1, 16)? as usize,
    };
    const MAX_SOLID_LIGHTS: usize = 16;
    let canonical_index = |suffix: &str| -> Option<usize> {
        let idx = suffix.parse::<usize>().ok()?;
        (suffix == idx.to_string()).then_some(idx)
    };
    let explicit_light_count = match root.attribute("sld_render_ligtht_count") {
        None => None,
        Some(raw) => {
            let count =
                canonical_index(raw).ok_or_else(|| "invalid sld_render_ligtht_count".to_owned())?;
            if count > MAX_SOLID_LIGHTS {
                return Err(format!("unsupported sld_render_ligtht_count: {count}"));
            }
            Some(count)
        }
    };
    for attr in root.attributes() {
        let name = attr.name();
        if let Some(rest) = name.strip_prefix("sld_render_light_") {
            let digits_start = rest
                .rfind(|c: char| !c.is_ascii_digit())
                .map_or(0, |pos| pos + 1);
            let index = canonical_index(&rest[digits_start..]);
            let Some(limit) = explicit_light_count else {
                return Err("orphan light attribute requires sld_render_ligtht_count".into());
            };
            if index.is_none_or(|idx| idx >= limit) {
                return Err("orphan light attribute exceeds sld_render_ligtht_count".into());
            }
        }
    }
    let lights = match explicit_light_count {
        None => vec![
            LightRasterConfig {
                cast: true,
                altitude: 55.0,
                azimuth: -22.0,
                shadow_intensity: 0.8,
            },
            LightRasterConfig {
                cast: false,
                altitude: 64.0,
                azimuth: 55.0,
                shadow_intensity: 0.7,
            },
        ],
        Some(light_count) => {
            let mut lights = Vec::with_capacity(light_count);
            for i in 0..light_count {
                let cast = match root.attribute(format!("sld_render_light_shadows{i}").as_str()) {
                    None | Some("1") => true,
                    Some("0") => false,
                    _ => return Err("invalid cast-shadow flag".into()),
                };
                lights.push(LightRasterConfig {
                    cast,
                    altitude: real(&format!("sld_render_light_altitude{i}"), 0.0)?,
                    azimuth: real(&format!("sld_render_light_azimuth{i}"), 0.0)?,
                    shadow_intensity: real(&format!("sld_render_light_shadow_intensity{i}"), 0.8)?,
                });
            }
            lights
        }
    };
    let dof = real("cam_dof", 0.0)?;
    let new_dof = match root.attribute("new_dof") {
        Some("1") => true,
        None | Some("0") => false,
        Some(_) => return Err("unsupported new_dof value".into()),
    };
    let area = real("cam_dof_area", 0.5)?;
    let center = [
        real("cam_xfocus", 0.0)?,
        real("cam_yfocus", 0.0)?,
        real("cam_zfocus", 0.0)?,
    ];
    let cam_z = real("cam_zpos", 0.0)?;
    if dof != 0.0 {
        if !(dof > 1e-8 && dof <= 1.0) {
            return Err("active camera depth of field requires cam_dof in (1e-8, 1.0]".into());
        }
        if new_dof {
            if real("cam_dof_exponent", 2.0)? != 2.0 {
                return Err("active camera depth of field requires new exponent-two focus".into());
            }
            if !area.is_finite() || area < 0.0 {
                return Err("unsupported focus area".into());
            }
        }
    }
    #[cfg(not(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    )))]
    let _ = (center, cam_z);
    let raw_size = root
        .attribute("sld_render_shadowmap_size")
        .map_or(Ok(2048_i32), |v| {
            v.parse::<i32>()
                .map_err(|_| "invalid sld_render_shadowmap_size".to_owned())
        })?;
    let has_active_shadows = shadow_mode != ShadowMode::Off && lights.iter().any(|l| l.cast);
    if has_active_shadows {
        if raw_size <= 0 {
            return Err(format!("unsupported sld_render_shadowmap_size: {raw_size}"));
        }
        let scaled = f64::from(raw_size) * ppu_scale;
        let resolved = ((scaled + 0.5) as i32).max(64);
        if !scaled.is_finite() || resolved > 2048 {
            return Err(format!(
                "unsupported effective shadowmap size: {resolved} (raw {raw_size})"
            ));
        }
    }
    let size = raw_size;
    let bias = real("sld_render_shadowmap_bias", 0.01)?;
    let smooth_radius = real("sld_render_shadow_smooth_radius", 1.0)?;
    if shadow_mode == ShadowMode::Smooth && smooth_radius < 0.0 {
        return Err("unsupported negative sld_render_shadow_smooth_radius".into());
    }
    Ok(RasterSettings {
        shadow_mode,
        dof,
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        focus: (dof != 0.0).then_some(if new_dof {
            crate::solid_camera::Focus::New { center, area }
        } else {
            crate::solid_camera::Focus::Legacy { cam_z }
        }),
        ao_enabled,
        ao,
        lights,
        ppu_scale,
        size,
        bias,
        smooth_radius,
    })
}

pub(crate) struct Prepared {
    scene: scene::Scene,
    settings: render::StillSettings,
    config: RasterSettings,
}

pub(crate) fn prepare(xml: &str, contract: scene::StillContract) -> Result<Prepared, Error> {
    let [width, height] = SOLID_PREVIEW_SIZE;
    prepare_sized(xml, contract, width, height, 20, render::PREVIEW_SEED)
}

fn prepare_sized(
    xml: &str,
    contract: scene::StillContract,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
) -> Result<Prepared, Error> {
    if !cfg!(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    )) {
        return Err("solid still verification requires Linux or Windows x86-64".into());
    }
    let normalized = scene::normalize_indexed_attrs(xml)?;
    let doc = roxmltree::Document::parse(&normalized)?;
    let root = doc.root_element();
    for attr in root.attributes() {
        if attr.name().starts_with("sld_render_") && doc.input_text()[attr.range()].contains('&') {
            return Err(format!("non-canonical entity or quoting in {}", attr.name()).into());
        }
    }
    if root.attribute("sld_render_enabled") != Some("1") {
        return Err("expected solid fixture".into());
    }
    if root
        .attribute("background_image")
        .is_some_and(|s| !s.is_empty())
    {
        return Err(if cfg!(target_os = "windows") {
            "Windows CPU preview does not open external background images; save remains available"
        } else {
            "solid preview does not open external background images"
        }
        .into());
    }
    // SolidRenderSettings starts at OFF, and the reader only replaces that
    // default when sld_render_shadow_type is present.
    let shadow_mode = match root.attribute("sld_render_shadow_type") {
        Some("FAST") => ShadowMode::Fast,
        Some("SMOOTH") => ShadowMode::Smooth,
        None | Some("OFF") => ShadowMode::Off,
        Some(other) => return Err(format!("unsupported solid shadow type: {other}").into()),
    };
    let scene = scene::parse_still_root(root, contract, true, |key, _| {
        // These settings are parsed or used by the downstream native
        // raster/pixel replay, not by the direct orbit sampler.
        // The 3.00-era flags, SSAO keys and light x/y/z attributes have no
        // reader in JWildfire 9.20's AbstractFlameReader (it reads only the
        // ATTR_SLD_RENDER_* names below), so the pinned renderer ignores
        // them. They remain accepted here as legacy no-ops.
        const GLOBAL: &[&str] = &[
            "sld_render_enabled",
            "sld_render_lights_enabled",
            "sld_render_shadows_enabled",
            "sld_render_ssao_enabled",
            "sld_render_ssao_intensity",
            "sld_render_ao_enabled",
            "sld_render_ao_intensity",
            "sld_render_ao_search_radius",
            "sld_render_ao_blur_radius",
            "sld_render_ao_radius_samples",
            "sld_render_ao_azimuth_samples",
            "sld_render_ao_falloff",
            "sld_render_ao_affect_diffuse",
            "sld_render_shadow_type",
            "sld_render_shadow_smooth_radius",
            "sld_render_shadowmap_size",
            "sld_render_shadowmap_bias",
            "sld_render_material_count",
            "sld_render_ligtht_count",
            "post_bokeh_filter_kernel",
            "post_bokeh_intensity",
            "post_bokeh_brightness",
            "post_bokeh_size",
            "post_bokeh_activation",
        ];
        const INDEXED: &[&str] = &[
            "sld_render_light_altitude",
            "sld_render_light_azimuth",
            "sld_render_light_x",
            "sld_render_light_y",
            "sld_render_light_z",
            "sld_render_light_intensity",
            "sld_render_light_red",
            "sld_render_light_green",
            "sld_render_light_blue",
            "sld_render_light_shadows",
            "sld_render_light_shadow_intensity",
            "sld_render_material_diffuse",
            "sld_render_material_ambient",
            "sld_render_material_phong",
            "sld_render_material_phong_size",
            "sld_render_material_phong_red",
            "sld_render_material_phong_green",
            "sld_render_material_phong_blue",
            "sld_render_material_refl_map_intensity",
            "sld_render_material_refl_map_filename",
            "sld_render_material_refl_mappping",
            "sld_render_material_light_diif_func",
        ];
        GLOBAL.contains(&key) || {
            let digits_start = key
                .rfind(|c: char| !c.is_ascii_digit())
                .map_or(key.len(), |pos| pos + 1);
            let stem = &key[..digits_start];
            let suffix = &key[digits_start..];
            suffix
                .parse::<usize>()
                .ok()
                .is_some_and(|idx| idx < 16 && suffix == idx.to_string())
                && INDEXED.contains(&stem)
        }
    })?;
    for attr in root.attributes() {
        if attr.name().starts_with("sld_render_") {
            let raw = &doc.input_text()[attr.range()];
            let canonical = format!("{}=\"{}\"", attr.name(), attr.value());
            if raw != canonical {
                return Err(format!("non-canonical entity or quoting in {}", attr.name()).into());
            }
        }
    }
    let settings = render::RenderRequest::new(width, height, quality, seed)
        .resolve(&scene)?
        .settings();
    let config = raster_settings(
        root,
        (width as f64 / scene.width as f64 + height as f64 / scene.height as f64) / 2.0,
        shadow_mode,
    )?;
    Ok(Prepared {
        scene,
        settings,
        config,
    })
}

/// Experimental fixed-contract solid renderer used by the pinned Linux corpus oracle.
#[doc(hidden)]
pub fn render_solid_oracle(xml: &str, raster_output: impl Write) -> Result<Vec<[u8; 3]>, Error> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("solid still verification requires Linux x86-64".into());
    }
    render_solid(
        xml,
        scene::StillContract::LINUX_CORPUS,
        || false,
        |dims, raster| write_raster(raster_output, dims, raster),
    )
}

/// Experimental fixed-contract solid renderer for explicit CPU no-denoising captures.
#[doc(hidden)]
pub fn render_solid_no_denoising_oracle(
    xml: &str,
    raster_output: impl Write,
) -> Result<Vec<[u8; 3]>, Error> {
    render_solid(
        xml,
        scene::StillContract::CPU_NO_DENOISING,
        || false,
        |dims, raster| write_raster(raster_output, dims, raster),
    )
}

/// Experimental fixed-size solid preview under the Linux corpus contract.
/// Cancellation is checked between stages and during orbit sampling.
pub fn render_solid_preview(
    xml: &str,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<[u8; 3]>, String> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("solid still verification requires Linux x86-64".into());
    }
    render_solid(
        xml,
        scene::StillContract::LINUX_CORPUS,
        cancelled,
        |_, _| Ok(()),
    )
    .map_err(|error| error.to_string())
}

/// Experimental fixed-size solid preview under the explicit no-denoising contract
/// (or per-job CPU no-denoising when `accept_optix_metadata` is true).
pub fn render_solid_preview_no_denoising(
    xml: &str,
    accept_optix_metadata: bool,
    cancelled: impl Fn() -> bool,
) -> Result<Vec<[u8; 3]>, String> {
    let contract = if accept_optix_metadata {
        scene::StillContract::CPU_NO_DENOISING
    } else {
        scene::StillContract::EXPLICIT_NO_DENOISING
    };
    render_solid(xml, contract, cancelled, |_, _| Ok(())).map_err(|error| error.to_string())
}

/// Multi-threaded fixed-size solid preview under the Linux corpus contract.
/// `threads == 1` is bit-identical to `render_solid_preview`.
pub fn render_solid_preview_threads(
    xml: &str,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<[u8; 3]>, String> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("solid still verification requires Linux x86-64".into());
    }
    let threads = render::validate_threads(threads)?;
    if threads == 1 {
        return render_solid_preview(xml, cancelled);
    }
    let [width, height] = SOLID_PREVIEW_SIZE;
    render_solid_sized_threads(
        xml,
        scene::StillContract::LINUX_CORPUS,
        width,
        height,
        20,
        render::PREVIEW_SEED,
        threads,
        cancelled,
    )
    .map_err(|error| error.to_string())
}

/// Multi-threaded fixed-size solid preview under the explicit no-denoising contract
/// (or per-job CPU no-denoising when `accept_optix_metadata` is true).
/// `threads == 1` is bit-identical to `render_solid_preview_no_denoising`.
pub fn render_solid_preview_no_denoising_threads(
    xml: &str,
    accept_optix_metadata: bool,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<[u8; 3]>, String> {
    let threads = render::validate_threads(threads)?;
    if threads == 1 {
        return render_solid_preview_no_denoising(xml, accept_optix_metadata, cancelled);
    }
    let contract = if accept_optix_metadata {
        scene::StillContract::CPU_NO_DENOISING
    } else {
        scene::StillContract::EXPLICIT_NO_DENOISING
    };
    let [width, height] = SOLID_PREVIEW_SIZE;
    render_solid_sized_threads(
        xml,
        contract,
        width,
        height,
        20,
        render::PREVIEW_SEED,
        threads,
        cancelled,
    )
    .map_err(|error| error.to_string())
}

/// Validate solid XML, pixel/bokeh/shadow settings, dimensions, budget, thread count,
/// and multi-threaded memory ceiling without sampling any orbits.
#[allow(clippy::too_many_arguments)]
pub fn validate_solid_still(
    xml: &str,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
    threads: usize,
    accept_optix_metadata: bool,
    explicit_no_denoising: bool,
) -> Result<[usize; 2], String> {
    let threads = render::validate_threads(threads)?;
    let contract = if explicit_no_denoising {
        if accept_optix_metadata {
            scene::StillContract::CPU_NO_DENOISING
        } else {
            scene::StillContract::EXPLICIT_NO_DENOISING
        }
    } else {
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Err("solid still verification requires Linux x86-64".into());
        }
        scene::StillContract::LINUX_CORPUS
    };
    let pipeline = prepare_pipeline(xml, contract, width, height, quality, seed)
        .map_err(|error| error.to_string())?;
    check_solid_memory_budget(&pipeline, threads)?;
    Ok([pipeline.scene.width, pipeline.scene.height])
}

fn check_solid_memory_budget(pipeline: &SolidPipeline, threads: usize) -> Result<(), String> {
    let peak = solid_raster::SolidRaster::estimated_peak_bytes_for(
        pipeline.dims,
        &pipeline.raster_lights,
        pipeline.config.shadow_mode == ShadowMode::Smooth,
    );
    if peak > render::MAX_TOTAL_RASTER_BYTES {
        return Err("solid raster exceeds memory budget".into());
    }
    if threads > 1 {
        let per_worker =
            solid_raster::SolidRaster::estimated_bytes_for(pipeline.dims, &pipeline.raster_lights);
        if per_worker > render::MAX_TOTAL_RASTER_BYTES {
            return Err("solid raster exceeds multi-threaded memory budget".into());
        }
    }
    Ok(())
}

/// Multi-threaded solid still render at custom `(width, height, quality, seed)`.
/// `threads == 1` runs the exact single-thread oracle sampling loop.
#[allow(clippy::too_many_arguments)]
pub fn render_solid_still_threads(
    xml: &str,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
    threads: usize,
    accept_optix_metadata: bool,
    explicit_no_denoising: bool,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<[u8; 3]>, String> {
    let threads = render::validate_threads(threads)?;
    let contract = if explicit_no_denoising {
        if accept_optix_metadata {
            scene::StillContract::CPU_NO_DENOISING
        } else {
            scene::StillContract::EXPLICIT_NO_DENOISING
        }
    } else {
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Err("solid still verification requires Linux x86-64".into());
        }
        scene::StillContract::LINUX_CORPUS
    };
    render_solid_sized_threads(
        xml, contract, width, height, quality, seed, threads, cancelled,
    )
    .map_err(|error| error.to_string())
}

struct SolidPipeline {
    scene: scene::Scene,
    settings: render::StillSettings,
    config: RasterSettings,
    dims: [usize; 2],
    lights: Vec<Option<solid_shadow::LightProjection>>,
    raster_lights: Vec<Option<(solid_shadow::LightProjection, solid_shadow::FastShadowMap)>>,
    pixels: pixel_xml::PixelSettings,
    bokeh: Option<crate::solid_post_dof::Bokeh>,
    filter: filter::Kernel,
}

fn prepare_pipeline(
    xml: &str,
    contract: scene::StillContract,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
) -> Result<SolidPipeline, Error> {
    let Prepared {
        scene,
        settings,
        config,
    } = prepare_sized(xml, contract, width, height, quality, seed)?;
    let dims = [settings.raster_width, settings.raster_height];
    let mut lights = Vec::with_capacity(config.lights.len());
    let mut raster_lights = Vec::with_capacity(config.lights.len());
    for light in &config.lights {
        if config.shadow_mode != ShadowMode::Off && light.cast {
            let project = || solid_shadow::LightProjection::new(light.altitude, light.azimuth);
            lights.push(Some(project()));
            raster_lights.push(Some((
                project(),
                solid_shadow::FastShadowMap::new(
                    config.size,
                    config.ppu_scale,
                    config.bias,
                    light.shadow_intensity,
                ),
            )));
        } else {
            lights.push(None);
            raster_lights.push(None);
        }
    }
    let normalized = scene::normalize_indexed_attrs(xml)?;
    let pixels = pixel_xml::resolve(xml, true)?;
    let doc = roxmltree::Document::parse(&normalized)?;
    let root = doc.root_element();
    let bokeh = if config.dof > 1e-8 {
        if !matches!(
            root.attribute("post_bokeh_filter_kernel"),
            None | Some("SINEPOW15")
        ) {
            return Err("unsupported post-bokeh filter kernel".into());
        }
        let value = |key, default, max| -> Result<f64, Error> {
            let v = root.attribute(key).map_or(Ok(default), str::parse)?;
            if !(0.0..=max).contains(&v) {
                return Err(format!("unsupported {key}").into());
            }
            Ok(v)
        };
        Some(crate::solid_post_dof::Bokeh {
            intensity: value("post_bokeh_intensity", 0.005, 1.0)?,
            brightness: value("post_bokeh_brightness", 1.0, 16.0)?,
            size: value("post_bokeh_size", 2.0, 8.0)?,
            activation: value("post_bokeh_activation", 0.2, 1.0)?,
        })
    } else {
        None
    };
    let filter = pixels.kernel.build(pixels.radius, pixels.oversample);
    if pixels.oversample != settings.oversample
        || filter.border(pixels.oversample) != settings.border
    {
        return Err("inconsistent raster and pixel filter".into());
    }
    Ok(SolidPipeline {
        scene,
        settings,
        config,
        dims,
        lights,
        raster_lights,
        pixels,
        bokeh,
        filter,
    })
}

#[allow(clippy::too_many_arguments)]
fn render_solid_sized_threads(
    xml: &str,
    contract: scene::StillContract,
    width: usize,
    height: usize,
    quality: usize,
    seed: i64,
    threads: usize,
    cancelled: &(impl Fn() -> bool + Sync),
) -> Result<Vec<[u8; 3]>, Error> {
    render::check_cancelled(cancelled)?;
    let pipeline = prepare_pipeline(xml, contract, width, height, quality, seed)?;
    check_solid_memory_budget(&pipeline, threads)?;
    let SolidPipeline {
        scene,
        settings,
        config,
        dims,
        lights,
        raster_lights,
        pixels,
        bokeh,
        filter,
    } = pipeline;
    let raster = if threads == 1 {
        let cell = std::cell::RefCell::new(solid_raster::SolidRaster::new(dims, raster_lights));
        render::sample_solid_with_settings(
            &scene,
            settings,
            &lights,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            config.focus,
            |hits| {
                let mut r = cell.borrow_mut();
                for &hit in hits {
                    r.camera(hit);
                }
            },
            |light_idx, samples| {
                let mut r = cell.borrow_mut();
                for &sample in samples {
                    r.light(light_idx, sample);
                }
            },
            cancelled,
        )?;
        cell.into_inner()
    } else {
        let base = solid_raster::SolidRaster::new(dims, raster_lights);
        render::sample_solid_multi(
            &scene,
            settings,
            &lights,
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            config.focus,
            base,
            threads,
            cancelled,
        )?
    };
    render::check_cancelled(cancelled)?;
    let raster = raster.finish_cancellable_with_shadows_threads(
        config.ao_enabled.then_some(&config.ao),
        config.dof,
        settings.oversample,
        (config.shadow_mode == ShadowMode::Smooth).then_some(config.smooth_radius),
        threads,
        cancelled,
    )?;
    render::check_cancelled(cancelled)?;
    let rgb = render_resolved_threads(
        &raster,
        [width, height],
        dims[0],
        &filter,
        &pixels,
        bokeh.as_ref(),
        threads,
        cancelled,
    )?;
    render::check_cancelled(cancelled)?;
    Ok(rgb)
}

fn render_solid(
    xml: &str,
    contract: scene::StillContract,
    cancelled: impl Fn() -> bool,
    capture: impl FnOnce([usize; 2], &solid_raster::ResolvedRaster) -> std::io::Result<()>,
) -> Result<Vec<[u8; 3]>, Error> {
    render::check_cancelled(&cancelled)?;
    let [width, height] = SOLID_PREVIEW_SIZE;
    let SolidPipeline {
        scene,
        settings,
        config,
        dims,
        lights,
        raster_lights,
        pixels,
        bokeh,
        filter,
    } = prepare_pipeline(xml, contract, width, height, 20, render::PREVIEW_SEED)?;
    let raster = std::cell::RefCell::new(solid_raster::SolidRaster::new(dims, raster_lights));
    render::sample_solid_with_settings(
        &scene,
        settings,
        &lights,
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        config.focus,
        |hits| {
            let mut r = raster.borrow_mut();
            for &hit in hits {
                r.camera(hit);
            }
        },
        |light_idx, samples| {
            let mut r = raster.borrow_mut();
            for &sample in samples {
                r.light(light_idx, sample);
            }
        },
        &cancelled,
    )?;
    render::check_cancelled(&cancelled)?;
    let raster = raster.into_inner().finish_cancellable_with_shadows(
        config.ao_enabled.then_some(&config.ao),
        config.dof,
        settings.oversample,
        (config.shadow_mode == ShadowMode::Smooth).then_some(config.smooth_radius),
        &cancelled,
    )?;
    render::check_cancelled(&cancelled)?;
    let rgb = render_resolved(
        &raster,
        SOLID_PREVIEW_SIZE,
        dims[0],
        &filter,
        &pixels,
        bokeh.as_ref(),
    );
    render::check_cancelled(cancelled)?;
    capture(dims, &raster)?;
    Ok(rgb)
}

/// Generate independent batch bytes for the pinned oracle.
#[doc(hidden)]
pub fn solid_oracle_batches(xml: &str) -> Result<Vec<u8>, Error> {
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return Err("solid still verification requires Linux x86-64".into());
    }
    let Prepared {
        scene,
        settings,
        config,
    } = prepare(xml, scene::StillContract::LINUX_CORPUS)?;
    pixel_xml::resolve(xml, true)?;
    let dims = [settings.raster_width, settings.raster_height];
    if config.shadow_mode != ShadowMode::Fast {
        return Err("solid batch capture requires FAST shadows".into());
    }
    let lights: Vec<_> = config
        .lights
        .iter()
        .map(|light| {
            light
                .cast
                .then(|| solid_shadow::LightProjection::new(light.altitude, light.azimuth))
        })
        .collect();
    let batches = std::cell::RefCell::new(config.header(dims, settings.oversample));
    render::sample_solid(
        &scene,
        &lights,
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        config.focus,
        |hits| {
            let mut out = batches.borrow_mut();
            out.extend((-1_i32).to_be_bytes());
            out.extend((hits.len() as u32).to_be_bytes());
            for hit in hits {
                for v in hit.pixel {
                    out.extend((v as u32).to_be_bytes());
                }
                for v in [hit.depth]
                    .into_iter()
                    .chain(hit.origin)
                    .chain(hit.rgb)
                    .chain([hit.material, hit.distance])
                {
                    out.extend(v.to_be_bytes());
                }
                out.push(u8::from(hit.receive_only));
            }
        },
        |light_idx, samples| {
            let mut out = batches.borrow_mut();
            out.extend((light_idx as i32).to_be_bytes());
            out.extend((samples.len() as u32).to_be_bytes());
            for v in samples.iter().flatten() {
                out.extend(v.to_be_bytes());
            }
        },
        || false,
    )?;
    let mut generated = batches.into_inner();
    generated.extend((-2_i32).to_be_bytes());
    Ok(generated)
}

fn write_raster(
    mut out: impl Write,
    [w, h]: [usize; 2],
    raster: &solid_raster::ResolvedRaster,
) -> std::io::Result<()> {
    let nlights = raster.light_count;
    for v in [w as u32, h as u32, nlights as u32] {
        out.write_all(&v.to_be_bytes())?;
    }
    let shadows = u8::from(raster.has_shadows);
    for (i, bin) in raster.bins.iter().enumerate() {
        let vis = &raster.visibility[i * nlights..(i + 1) * nlights];
        let bit = u8::from(bin.present);
        out.write_all(&[bit, bit, 1, 1, shadows])?;
        for v in bin
            .rgb
            .into_iter()
            .chain(bin.normal)
            .chain([bin.depth, bin.ao, bin.material])
            .map(f64::from)
            .chain([bin.distance])
            .chain(
                vis.iter()
                    .copied()
                    .map(|value| if raster.has_shadows { value } else { 0.0 }),
            )
        {
            out.write_all(&v.to_be_bytes())?;
        }
    }
    out.flush()
}

#[cfg(all(
    test,
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
mod tests {
    use super::*;
    use crate::scene::StillContract;

    #[test]
    fn fast_generalization_pins_multilight_shadowmap_and_guards() {
        let base_fast = include_str!("../../../fixtures/solid-waves22.flame");

        // 1. Both lights casting, 1 light, 0 casting lights, omitted light count (defaults to 2 lights),
        //    3 lights, 0 lights, and 3 materials all prepare & resolve cleanly under FAST.
        let both_cast = base_fast.replace(
            r#"sld_render_light_shadows1="0""#,
            r#"sld_render_light_shadows1="1""#,
        );
        let p_both = prepare(&both_cast, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_both.config.lights.len(), 2);
        assert!(p_both.config.lights[0].cast && p_both.config.lights[1].cast);
        let px_both = pixel_xml::resolve(&both_cast, true).unwrap();
        assert!(px_both.shadows);

        let zero_cast = base_fast.replace(
            r#"sld_render_light_shadows0="1""#,
            r#"sld_render_light_shadows0="0""#,
        );
        let px_zero_cast = pixel_xml::resolve(&zero_cast, true).unwrap();
        // Matches Flame.isWithShadows(): FAST with 0 casting lights disables shadows.
        assert!(!px_zero_cast.shadows);

        let one_light = base_fast
            .replace(r#"sld_render_ligtht_count="2""#, r#"sld_render_ligtht_count="1""#)
            .replace(
                r#" sld_render_light_altitude1="55" sld_render_light_azimuth1="-15" sld_render_light_shadows1="0""#,
                "",
            );
        let p_one = prepare(&one_light, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_one.config.lights.len(), 1);
        assert!(p_one.config.lights[0].cast);

        let omitted_angles = one_light
            .replace(r#" sld_render_light_altitude0="34""#, "")
            .replace(r#" sld_render_light_azimuth0="110""#, "");
        let p_omitted_angles = prepare(&omitted_angles, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_omitted_angles.config.lights[0].altitude, 0.0);
        assert_eq!(p_omitted_angles.config.lights[0].azimuth, 0.0);

        let omitted_count = one_light
            .replace(r#" sld_render_ligtht_count="1""#, "")
            .replace(
                r#" sld_render_light_altitude0="34" sld_render_light_azimuth0="110" sld_render_light_shadows0="1" sld_render_light_shadow_intensity0="1""#,
                "",
            );
        let p_default_lights = prepare(&omitted_count, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_default_lights.config.lights.len(), 2);
        assert_eq!(p_default_lights.config.lights[0].altitude, 55.0);
        assert_eq!(p_default_lights.config.lights[0].azimuth, -22.0);
        assert!(p_default_lights.config.lights[0].cast);
        assert_eq!(p_default_lights.config.lights[1].altitude, 64.0);
        assert_eq!(p_default_lights.config.lights[1].azimuth, 55.0);
        assert!(!p_default_lights.config.lights[1].cast);
        assert_eq!(p_default_lights.config.lights[1].shadow_intensity, 0.7);
        let px_def = pixel_xml::resolve(&omitted_count, true).unwrap();
        assert_eq!(px_def.lighting.lights.len(), 2);
        assert_eq!(px_def.lighting.lights[0].intensity, 0.8);
        assert_eq!(px_def.lighting.lights[1].intensity, 0.6);

        let three_lights = base_fast
            .replace(r#"sld_render_ligtht_count="2""#, r#"sld_render_ligtht_count="3""#)
            .replace(
                r#"sld_render_light_shadows1="0""#,
                r#"sld_render_light_shadows1="0" sld_render_light_altitude2="25" sld_render_light_azimuth2="40" sld_render_light_shadows2="1""#,
            );
        let p_three = prepare(&three_lights, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_three.config.lights.len(), 3);
        assert!(p_three.config.lights[2].cast);

        let zero_lights = one_light
            .replace(r#"sld_render_ligtht_count="1""#, r#"sld_render_ligtht_count="0""#)
            .replace(
                r#" sld_render_light_altitude0="34" sld_render_light_azimuth0="110" sld_render_light_shadows0="1" sld_render_light_shadow_intensity0="1""#,
                "",
            );
        let p_zero = prepare(&zero_lights, StillContract::LINUX_CORPUS).unwrap();
        assert_eq!(p_zero.config.lights.len(), 0);
        assert!(!pixel_xml::resolve(&zero_lights, true).unwrap().shadows);

        // 2. Large raw shadowmap_size scaled down by ppu_scale is admitted; effective > 2048 or <= 0 rejected.
        let large_scaled = base_fast
            .replace(r#"size="160 120""#, r#"size="1920 1080""#)
            .replace(
                r#"sld_render_shadowmap_size="256""#,
                r#"sld_render_shadowmap_size="9600""#,
            );
        assert!(prepare(&large_scaled, StillContract::LINUX_CORPUS).is_ok());

        // 3. FAST admits #222 solid features (oversample 3, MITCHELL, non-COSA, 3 materials, RECT+param1, legacy DOF, hypertile3D2).
        let fast_full = base_fast
            .replace(
                r#"oversample="1" filter="1.0""#,
                r#"oversample="3" filter="1.0" filter_kernel="MITCHELL" cam_dof="0.12" new_dof="1" cam_dof_shape="RECT" cam_dof_param1="0.6" sld_render_material_count="3" sld_render_material_light_diif_func2="COSA_HALVE_SQUARE""#,
            )
            .replace(r#"linear3D="1""#, r#"hypertile3D2="0.6" mod_gamma="0.4" linear3D="0.4" linear3D_fx_priority="1""#);
        assert!(prepare(&fast_full, StillContract::LINUX_CORPUS).is_ok());
        let px_full = pixel_xml::resolve(&fast_full, true).unwrap();
        assert_eq!(px_full.oversample, 3);
        assert_eq!(px_full.lighting.materials.len(), 3);

        let fast_legacy_dof = base_fast.replace(
            r#"sld_render_enabled="1""#,
            r#"sld_render_enabled="1" cam_dof="0.12" cam_zpos="3.5""#,
        );
        assert!(prepare(&fast_legacy_dof, StillContract::LINUX_CORPUS).is_ok());

        // 4. End-to-end FAST and SMOOTH renders prove a second caster, 1-light, 0-caster, 0-light,
        //    and SMOOTH softening (default and custom radius) each change RGB, while smooth_radius=0
        //    falls back to exact FAST parity and cancellation aborts cleanly.
        let rgb_base = render_solid_preview(base_fast, || false).unwrap();
        let rgb_both = render_solid_preview(&both_cast, || false).unwrap();
        let rgb_zero_cast = render_solid_preview(&zero_cast, || false).unwrap();
        let rgb_one = render_solid_preview(&one_light, || false).unwrap();
        let rgb_zero_lights = render_solid_preview(&zero_lights, || false).unwrap();
        assert_ne!(rgb_base, rgb_both, "second casting light must change RGB");
        assert_ne!(rgb_base, rgb_zero_cast, "zero casters must change RGB");
        assert_ne!(rgb_base, rgb_one, "one light must change RGB");
        assert_ne!(rgb_base, rgb_zero_lights, "zero lights must change RGB");

        let base_off = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="OFF""#,
        );
        let smooth_zero = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="0""#,
        );
        let smooth_r2 = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="2.0""#,
        );
        let smooth_r4 = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="4.0""#,
        );
        let rgb_off = render_solid_preview(&base_off, || false).unwrap();
        let rgb_smooth_zero = render_solid_preview(&smooth_zero, || false).unwrap();
        let rgb_smooth_r2 = render_solid_preview(&smooth_r2, || false).unwrap();
        let rgb_smooth_r4 = render_solid_preview(&smooth_r4, || false).unwrap();
        assert_ne!(rgb_smooth_r2, rgb_off, "SMOOTH r=2 must differ from OFF");
        assert_ne!(rgb_smooth_r2, rgb_base, "SMOOTH r=2 must differ from FAST");
        assert_ne!(
            rgb_smooth_r2, rgb_smooth_r4,
            "smooth_radius=4.0 must differ from 2.0"
        );
        assert_eq!(rgb_smooth_zero, rgb_base, "smooth_radius=0 must match FAST");
        // Cancel specifically inside the SMOOTH raster resolution pass (after sampling completes).
        let mut raster = solid_raster::SolidRaster::new(
            [8, 8],
            vec![Some((
                solid_shadow::LightProjection::new(34.0, 110.0),
                solid_shadow::FastShadowMap::new(64, 1.0, 0.01, 0.8),
            ))],
        );
        raster.camera(solid_raster::CameraHit {
            pixel: [4, 4],
            depth: 1.0,
            origin: [0.0, 0.0, 1.0],
            rgb: [1.0, 1.0, 1.0],
            material: 0.0,
            distance: 0.0,
            receive_only: false,
        });
        let polls = std::cell::Cell::new(0usize);
        let cancel_err = raster
            .finish_cancellable_with_shadows(None, 0.0, 1, Some(100.0), &|| {
                let n = polls.get() + 1;
                polls.set(n);
                n >= 3
            })
            .err()
            .expect("SMOOTH pass must honor mid-scan cancellation");
        assert!(cancel_err.contains("cancelled"), "{cancel_err}");
        assert!(polls.get() >= 3);

        // 5. Fail-closed rejections: BOGUS, negative/non-finite/non-canonical smooth_radius, light_count > 16,
        //    material_count == 0 or > 16, leading-zero indexed attrs, entity-encoded solid attrs,
        //    orphan light attr, omitted light_count with light attr, effective shadowmap > 2048,
        //    shadowmap <= 0, invalid cast flag, cam_dof > 1.0.
        for bad in [
            base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="BOGUS""#,
            ),
            base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="-0.1""#,
            ),
            base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="NaN""#,
            ),
            base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius='2.0'"#,
            ),
            base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius = "2.0""#,
            ),
            base_fast.replace(
                r#"sld_render_ligtht_count="2""#,
                r#"sld_render_ligtht_count="17""#,
            ),
            base_fast.replace(
                r#"sld_render_enabled="1""#,
                r#"sld_render_enabled="1" sld_render_material_count="0""#,
            ),
            base_fast.replace(
                r#"sld_render_enabled="1""#,
                r#"sld_render_enabled="1" sld_render_material_count="17""#,
            ),
            base_fast.replace(
                r#"sld_render_light_altitude0="34""#,
                r#"sld_render_light_altitude00="34""#,
            ),
            base_fast.replace(
                r#"sld_render_enabled="1""#,
                r#"sld_render_enabled="1" sld_render_material_count="2" sld_render_material_diffuse01="0.5""#,
            ),
            base_fast.replace(
                r#"sld_render_enabled="1""#,
                r#"sld_render_enabled="1" sld_render_material_count="&#49;""#,
            ),
            base_fast.replace(
                r#"sld_render_ligtht_count="2""#,
                r#"sld_render_ligtht_count="1""#,
            ),
            base_fast.replace(r#" sld_render_ligtht_count="2""#, ""),
            base_fast.replace(
                r#"sld_render_shadowmap_size="256""#,
                r#"sld_render_shadowmap_size="4096""#,
            ),
            base_fast.replace(
                r#"sld_render_shadowmap_size="256""#,
                r#"sld_render_shadowmap_size="0""#,
            ),
            base_fast.replace(
                r#"sld_render_light_shadows0="1""#,
                r#"sld_render_light_shadows0="2""#,
            ),
            base_fast.replace(
                r#"sld_render_enabled="1""#,
                r#"sld_render_enabled="1" cam_dof="1.5""#,
            ),
        ] {
            let res = prepare(&bad, StillContract::LINUX_CORPUS)
                .and_then(|_| pixel_xml::resolve(&bad, true).map(|_| ()));
            assert!(res.is_err(), "expected fail-closed rejection for: {bad}");
        }
    }

    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    #[test]
    fn multithreaded_solid_off_fast_smooth_determinism_bounds_and_cancellation() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let base_fast = include_str!("../../../fixtures/solid-waves22.flame");
        let base_off = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="OFF""#,
        );
        let base_smooth = base_fast.replace(
            r#"sld_render_shadow_type="FAST""#,
            r#"sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="1.25""#,
        );

        for (label, xml) in [
            ("OFF", base_off.as_str()),
            ("FAST", base_fast),
            ("SMOOTH", base_smooth.as_str()),
        ] {
            // 1. threads == 1 is bit-identical to single-thread preview and still path.
            let single = render_solid_preview_no_denoising(xml, true, || false)
                .unwrap_or_else(|e| panic!("{label} single-thread failed: {e}"));
            let t1_preview = render_solid_preview_no_denoising_threads(xml, true, 1, &|| false)
                .unwrap_or_else(|e| panic!("{label} threads=1 preview failed: {e}"));
            let t1_still = render_solid_still_threads(
                xml,
                SOLID_PREVIEW_SIZE[0],
                SOLID_PREVIEW_SIZE[1],
                20,
                render::PREVIEW_SEED,
                1,
                true,
                true,
                &|| false,
            )
            .unwrap_or_else(|e| panic!("{label} threads=1 still failed: {e}"));
            assert_eq!(
                single, t1_preview,
                "{label}: threads=1 preview must match single-thread"
            );
            assert_eq!(
                single, t1_still,
                "{label}: threads=1 still must match single-thread"
            );

            // 2. threads == 4 repeats byte-for-byte identically and produces non-empty output.
            let mt_a = render_solid_preview_no_denoising_threads(xml, true, 4, &|| false)
                .unwrap_or_else(|e| panic!("{label} threads=4 run A failed: {e}"));
            let mt_b = render_solid_preview_no_denoising_threads(xml, true, 4, &|| false)
                .unwrap_or_else(|e| panic!("{label} threads=4 run B failed: {e}"));
            assert_eq!(mt_a, mt_b, "{label}: threads=4 must repeat identically");
            assert!(
                mt_a.iter().any(|&px| px != [0, 0, 0]),
                "{label}: threads=4 must render non-empty solid output"
            );

            // 3. Low-quality warmup fallback (quality=1) completes cleanly and repeats identically.
            let low_a = render_solid_still_threads(
                xml,
                64,
                48,
                1,
                render::PREVIEW_SEED,
                4,
                true,
                true,
                &|| false,
            )
            .unwrap_or_else(|e| panic!("{label} low-quality run A failed: {e}"));
            let low_b = render_solid_still_threads(
                xml,
                64,
                48,
                1,
                render::PREVIEW_SEED,
                4,
                true,
                true,
                &|| false,
            )
            .unwrap_or_else(|e| panic!("{label} low-quality run B failed: {e}"));
            assert_eq!(
                low_a, low_b,
                "{label}: low-quality fallback must repeat identically"
            );
        }

        // 4. Fail-closed thread bounds.
        for bad in [0, render::MAX_RENDER_THREADS + 1, usize::MAX] {
            assert!(
                render_solid_preview_no_denoising_threads(&base_off, true, bad, &|| false).is_err()
            );
            assert!(render_solid_still_threads(
                &base_off,
                64,
                48,
                5,
                render::PREVIEW_SEED,
                bad,
                true,
                true,
                &|| false
            )
            .is_err());
        }

        // 5. Cooperative cancellation: immediate and mid-flight.
        let cancelled = AtomicBool::new(true);
        assert_eq!(
            render_solid_preview_no_denoising_threads(&base_off, true, 4, &|| {
                cancelled.load(Ordering::Relaxed)
            })
            .unwrap_err(),
            "render cancelled"
        );
        let polls = AtomicUsize::new(0);
        assert_eq!(
            render_solid_still_threads(
                &base_off,
                160,
                120,
                80,
                render::PREVIEW_SEED,
                4,
                true,
                true,
                &|| polls.fetch_add(1, Ordering::Relaxed) >= 5
            )
            .unwrap_err(),
            "render cancelled"
        );
        // 6. Extreme-coordinate finalxform producing NaN shadow-map scale during warmup
        //    must not panic during multi-threaded shadow merge (debug or release).
        let nan_scale_fast = base_fast.replace(
            "  <palette",
            "  <finalxform weight=\"1\" linear3D=\"1\" coefs=\"1 0 0 1 1e100 1e100\" />\n  <palette",
        );
        let nan_a = render_solid_still_threads(
            &nan_scale_fast,
            64,
            48,
            20,
            render::PREVIEW_SEED,
            4,
            true,
            true,
            &|| false,
        )
        .expect("extreme-coordinate FAST multi-thread must not panic");
        let nan_b = render_solid_still_threads(
            &nan_scale_fast,
            64,
            48,
            20,
            render::PREVIEW_SEED,
            4,
            true,
            true,
            &|| false,
        )
        .expect("extreme-coordinate FAST multi-thread repeat");
        assert_eq!(nan_a, nan_b);
    }

    #[test]
    fn parallel_solid_ao_smooth_shadows_and_pixels_are_bit_identical_to_sequential() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        // 1. Marsaglia::skip matches calling next() N times bit-for-bit.
        let mut r_step = crate::marsaglia::Marsaglia::seeded(32851137);
        let mut r_skip = crate::marsaglia::Marsaglia::seeded(32851137);
        for _ in 0..10_321 {
            let _ = r_step.next();
        }
        r_skip.skip(10_321);
        for _ in 0..64 {
            assert_eq!(r_step.next().to_bits(), r_skip.next().to_bits());
        }

        // 2. solid_ao::calculate_cancellable_threads is bit-identical to sequential across
        //    1-row, odd, and even dimensions, blurred (blur >= 0.42) & unblurred (blur < 0.42),
        //    mixed empty/present pixels.
        let ao_blur = solid_ao::AoSettings {
            search_radius: 4.0,
            blur_radius: 8.0,
            falloff: 0.5,
            radial_samples: 4,
            azimuth_samples: 5,
        };
        let ao_noblur = solid_ao::AoSettings {
            search_radius: 4.0,
            blur_radius: 0.25,
            falloff: 0.5,
            radial_samples: 4,
            azimuth_samples: 5,
        };
        let mut verified_blur_active = false;
        for ([w, h], settings) in [
            ([19, 1], &ao_blur),
            ([37, 23], &ao_blur),
            ([37, 23], &ao_noblur),
            ([40, 32], &ao_blur),
        ] {
            let n = w * h;
            let mut depth = vec![-f32::MAX; n];
            let mut normals = vec![[-f32::MAX; 3]; n];
            for i in 0..n {
                if i % 3 != 0 {
                    let x = (i % w) as f32 / w as f32;
                    let y = (i / w) as f32 / h as f32;
                    depth[i] = 0.5 * x - 0.3 * y + 0.1;
                    let len = (x * x + y * y + 1.0).sqrt();
                    normals[i] = [x / len, y / len, 1.0 / len];
                }
            }
            let seq = solid_ao::calculate_cancellable(w, h, &depth, &normals, settings, &|| false)
                .unwrap();
            if w == 40 && h == 32 {
                let seq_noblur =
                    solid_ao::calculate_cancellable(w, h, &depth, &normals, &ao_noblur, &|| false)
                        .unwrap();
                assert_ne!(
                    seq, seq_noblur,
                    "AO blur test must exercise the blur >= 0.42 smoothing branch"
                );
                verified_blur_active = true;
            }
            for threads in [1, 2, 4, 8, render::MAX_RENDER_THREADS] {
                let par = solid_ao::calculate_cancellable_threads(
                    w,
                    h,
                    &depth,
                    &normals,
                    settings,
                    threads,
                    &|| false,
                )
                .unwrap();
                assert_eq!(seq.len(), par.len());
                for (idx, (&a, &b)) in seq.iter().zip(&par).enumerate() {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "AO mismatch at {w}x{h} t={threads} pixel={idx}"
                    );
                }
            }
            let cancelled = AtomicBool::new(true);
            assert_eq!(
                solid_ao::calculate_cancellable_threads(
                    w,
                    h,
                    &depth,
                    &normals,
                    settings,
                    4,
                    &|| cancelled.load(Ordering::Relaxed)
                )
                .unwrap_err(),
                "render cancelled"
            );
        }

        assert!(verified_blur_active);

        // 3. SolidRaster::finish_cancellable_with_shadows_threads (OFF, FAST, SMOOTH, 0 lights)
        //    and SolidPixels::render_cancellable_threads (with and without Bokeh) are bit-identical.
        let build_populated_raster = |w: usize, h: usize, with_lights: bool| {
            let proj = solid_shadow::LightProjection::new(34.0, 110.0);
            let lights = if with_lights {
                let mut sm = solid_shadow::FastShadowMap::new(64, 1.0, 0.01, 0.8);
                for i in 0..=40_960usize {
                    let t = (i as f64) * 1.0e-4;
                    sm.plot([t - 2.0, 2.0 - t, t * 0.5]);
                }
                vec![Some((proj, sm)), None]
            } else {
                Vec::new()
            };
            let mut r = solid_raster::SolidRaster::new([w, h], lights);
            for y in 0..h {
                for x in 0..w {
                    if (x + y) % 5 != 0 {
                        let fx = x as f64 / w as f64 - 0.5;
                        let fy = y as f64 / h as f64 - 0.5;
                        let fz = 0.25 * (fx * fx - fy * fy);
                        r.camera(solid_raster::CameraHit {
                            pixel: [x, y],
                            depth: fz,
                            origin: [fx, fy, fz],
                            rgb: [120.0 + 40.0 * fx, 90.0 + 30.0 * fy, 150.0],
                            material: 0.0,
                            distance: 0.15,
                            receive_only: false,
                        });
                        if with_lights {
                            r.light(0, proj.project([fx, fy, fz + 0.1]));
                        }
                    }
                }
            }
            r
        };

        let mut verified_smooth_shadow_active = false;
        for (w, h, with_lights, smooth) in [
            (25, 19, false, None),
            (40, 32, true, None),
            (40, 32, true, Some(6.0)),
            (20, 1, true, Some(6.0)),
        ] {
            let seq_res = build_populated_raster(w, h, with_lights)
                .finish_cancellable_with_shadows(Some(&ao_blur), 0.1, 1, smooth, &|| false)
                .unwrap();
            if w == 40 && h == 32 && smooth.is_some() {
                let fast_res = build_populated_raster(w, h, with_lights)
                    .finish_cancellable_with_shadows(Some(&ao_blur), 0.1, 1, None, &|| false)
                    .unwrap();
                assert_ne!(
                    seq_res.visibility, fast_res.visibility,
                    "SMOOTH shadow test must exercise SmoothShadowKernel (differing from FAST)"
                );
                verified_smooth_shadow_active = true;
            }
            for threads in [1, 2, 4, 8, render::MAX_RENDER_THREADS] {
                let par_res = build_populated_raster(w, h, with_lights)
                    .finish_cancellable_with_shadows_threads(
                        Some(&ao_blur),
                        0.1,
                        1,
                        smooth,
                        threads,
                        &|| false,
                    )
                    .unwrap();
                assert_eq!(seq_res.bins.len(), par_res.bins.len());
                for (i, (a, b)) in seq_res.bins.iter().zip(&par_res.bins).enumerate() {
                    assert_eq!(a.present, b.present, "bin present mismatch at {i}");
                    assert_eq!(a.depth.to_bits(), b.depth.to_bits());
                    assert_eq!(a.ao.to_bits(), b.ao.to_bits());
                    assert_eq!(a.material.to_bits(), b.material.to_bits());
                    assert_eq!(a.distance.to_bits(), b.distance.to_bits());
                    for k in 0..3 {
                        assert_eq!(a.rgb[k].to_bits(), b.rgb[k].to_bits());
                        assert_eq!(a.normal[k].to_bits(), b.normal[k].to_bits());
                    }
                }
                assert_eq!(seq_res.visibility.len(), par_res.visibility.len());
                for (i, (a, b)) in seq_res
                    .visibility
                    .iter()
                    .zip(&par_res.visibility)
                    .enumerate()
                {
                    assert_eq!(
                        a.to_bits(),
                        b.to_bits(),
                        "visibility mismatch at {w}x{h} smooth={smooth:?} t={threads} i={i}"
                    );
                }
            }
            let polls = AtomicUsize::new(0);
            if h > 1 {
                assert_eq!(
                    build_populated_raster(w, h, with_lights)
                        .finish_cancellable_with_shadows_threads(
                            Some(&ao_blur),
                            0.1,
                            1,
                            smooth,
                            4,
                            &|| polls.fetch_add(1, Ordering::Relaxed) >= 2
                        )
                        .err()
                        .as_deref(),
                    Some("render cancelled")
                );
            }
        }

        assert!(verified_smooth_shadow_active);

        // 4. SolidPixels::render_cancellable_threads bit-identical to sequential (with & without Bokeh).
        let xml = include_str!("../../../fixtures/solid-waves22.flame");
        let pixels_cfg = pixel_xml::resolve(xml, true).unwrap();
        let filter = pixels_cfg
            .kernel
            .build(pixels_cfg.radius, pixels_cfg.oversample);
        let border = filter.border(pixels_cfg.oversample);
        let (out_w, out_h) = (25usize, 19usize);
        let (rw, rh) = (out_w + 2 * border, out_h + 2 * border);
        let resolved = build_populated_raster(rw, rh, true)
            .finish_cancellable_with_shadows(Some(&ao_blur), 0.1, 1, Some(1.25), &|| false)
            .unwrap();
        let bokeh = crate::solid_post_dof::Bokeh {
            intensity: 0.05,
            brightness: 1.5,
            size: 2.0,
            activation: 0.2,
        };
        for maybe_bokeh in [None, Some(&bokeh)] {
            let seq_rgb = render_resolved(
                &resolved,
                [out_w, out_h],
                rw,
                &filter,
                &pixels_cfg,
                maybe_bokeh,
            );
            for threads in [1, 2, 4, 8, render::MAX_RENDER_THREADS] {
                let par_rgb = render_resolved_threads(
                    &resolved,
                    [out_w, out_h],
                    rw,
                    &filter,
                    &pixels_cfg,
                    maybe_bokeh,
                    threads,
                    &|| false,
                )
                .unwrap();
                assert_eq!(
                    seq_rgb,
                    par_rgb,
                    "SolidPixels mismatch at t={threads} bokeh={}",
                    maybe_bokeh.is_some()
                );
            }
            assert_eq!(
                render_resolved_threads(
                    &resolved,
                    [out_w, out_h],
                    rw,
                    &filter,
                    &pixels_cfg,
                    maybe_bokeh,
                    4,
                    &|| true,
                )
                .unwrap_err(),
                "render cancelled"
            );
        }
    }

    #[test]
    fn raster_settings_and_oracle_batches_enforce_light_dof_and_shadow_bounds() {
        let base_fast = include_str!("../../../fixtures/solid-waves22.flame");

        // Strictly above MAX_SOLID_LIGHTS (16), not just == 17.
        let too_many_lights = base_fast.replace(
            r#"sld_render_ligtht_count="2""#,
            r#"sld_render_ligtht_count="18""#,
        );
        assert!(prepare(&too_many_lights, StillContract::LINUX_CORPUS).is_err());

        // cam_dof == 1e-8 is excluded by the open lower bound (1e-8, 1.0].
        let dof_at_lower_bound = base_fast.replace(
            r#"sld_render_enabled="1""#,
            r#"sld_render_enabled="1" cam_dof="1e-8""#,
        );
        assert!(prepare(&dof_at_lower_bound, StillContract::LINUX_CORPUS).is_err());

        // solid_oracle_batches requires FAST shadows and rejects SMOOTH.
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            let smooth = base_fast.replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="SMOOTH""#,
            );
            let err = solid_oracle_batches(&smooth).unwrap_err();
            assert!(err.to_string().contains("FAST"), "{err}");
        }
    }
}
