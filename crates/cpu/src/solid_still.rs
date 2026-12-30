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
    .render(dimensions, &settings.tone, bokeh)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShadowMode {
    Off,
    Fast,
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
    lights: [[f64; 3]; 2],
    ppu_scale: f64,
    size: i32,
    bias: f64,
}

impl RasterSettings {
    fn header(&self, dims: [usize; 2], oversample: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(127);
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
        out.extend(2_u32.to_be_bytes());
        for (i, light) in self.lights.iter().enumerate() {
            out.push(u8::from(i == 0));
            for v in light {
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
    let default_angle = match shadow_mode {
        ShadowMode::Off => 0.0,
        ShadowMode::Fast => f64::NAN,
    };
    let mut lights = [[0.0; 3]; 2];
    for (i, light) in lights.iter_mut().enumerate() {
        *light = [
            real(&format!("sld_render_light_altitude{i}"), default_angle)?,
            real(&format!("sld_render_light_azimuth{i}"), default_angle)?,
            real(&format!("sld_render_light_shadow_intensity{i}"), 0.8)?,
        ];
    }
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
        if shadow_mode == ShadowMode::Fast {
            if !new_dof || real("cam_dof_exponent", 2.0)? != 2.0 {
                return Err("active camera depth of field requires new exponent-two focus".into());
            }
            if !(0.0..=1.0).contains(&area) {
                return Err("unsupported focus area".into());
            }
        } else if new_dof {
            if real("cam_dof_exponent", 2.0)? != 2.0 {
                return Err("active camera depth of field requires new exponent-two focus".into());
            }
            if !(0.0..=1.0).contains(&area) {
                return Err("unsupported focus area".into());
            }
        }
    }
    #[cfg(not(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    )))]
    let _ = (center, cam_z);
    // The 9.20 reader still stores these two fields for an OFF flame, but
    // no shadow calculator is allocated, so the render path never reads
    // them. Accept their legacy values without applying the FAST bounds.
    let (size, bias) = match shadow_mode {
        ShadowMode::Fast => (
            natural("sld_render_shadowmap_size", 2048, 256, 2048)? as i32,
            real("sld_render_shadowmap_bias", 0.01)?,
        ),
        ShadowMode::Off => (
            root.attribute("sld_render_shadowmap_size")
                .map_or(Ok(2048), |v| {
                    v.parse::<i32>()
                        .map_err(|_| "invalid sld_render_shadowmap_size".to_owned())
                })?,
            real("sld_render_shadowmap_bias", 0.01)?,
        ),
    };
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
    })
}

pub(crate) struct Prepared {
    scene: scene::Scene,
    settings: render::StillSettings,
    config: RasterSettings,
}

pub(crate) fn prepare(xml: &str, contract: scene::StillContract) -> Result<Prepared, Error> {
    if !cfg!(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    )) {
        return Err("solid still verification requires Linux or Windows x86-64".into());
    }
    let doc = roxmltree::Document::parse(xml)?;
    let root = doc.root_element();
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
    // default when sld_render_shadow_type is present. SMOOTH is outside this
    // bounded slice.
    let shadow_mode = match root.attribute("sld_render_shadow_type") {
        Some("FAST") => ShadowMode::Fast,
        None | Some("OFF") => ShadowMode::Off,
        Some(other) => return Err(format!("unsupported solid shadow type: {other}").into()),
    };
    if root.attribute("sld_render_ligtht_count") != Some("2") {
        return Err("expected two lights".into());
    }
    if shadow_mode == ShadowMode::Fast
        && (root.attribute("sld_render_light_shadows0") != Some("1")
            || root.attribute("sld_render_light_shadows1") != Some("0"))
    {
        return Err("expected FAST shadows with two lights, first casting".into());
    }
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
        GLOBAL.contains(&key)
            || key
                .strip_suffix(['0', '1'])
                .is_some_and(|stem| INDEXED.contains(&stem))
    })?;
    let [width, height] = SOLID_PREVIEW_SIZE;
    let settings = render::RenderRequest::new(width, height, 20, 741103597)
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

fn render_solid(
    xml: &str,
    contract: scene::StillContract,
    cancelled: impl Fn() -> bool,
    capture: impl FnOnce([usize; 2], &solid_raster::ResolvedRaster) -> std::io::Result<()>,
) -> Result<Vec<[u8; 3]>, Error> {
    render::check_cancelled(&cancelled)?;
    let Prepared {
        scene,
        settings,
        config,
    } = prepare(xml, contract)?;
    let dims = [settings.raster_width, settings.raster_height];
    let (lights, raster_lights) = match config.shadow_mode {
        ShadowMode::Fast => {
            let [altitude, azimuth, intensity] = config.lights[0];
            let project = || solid_shadow::LightProjection::new(altitude, azimuth);
            (
                [Some(project()), None],
                vec![
                    Some((
                        project(),
                        solid_shadow::FastShadowMap::new(
                            config.size,
                            config.ppu_scale,
                            config.bias,
                            intensity,
                        ),
                    )),
                    None,
                ],
            )
        }
        // OFF never allocates a light projection or a shadow map, so the
        // renderer emits no shadow batches and shades with full visibility.
        ShadowMode::Off => ([None, None], vec![None, None]),
    };
    let pixels = pixel_xml::resolve(xml, true)?;
    let doc = roxmltree::Document::parse(xml)?;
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
    let raster = std::cell::RefCell::new(solid_raster::SolidRaster::new(dims, raster_lights));
    render::sample_solid(
        &scene,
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
        |samples| {
            let mut r = raster.borrow_mut();
            for &sample in samples {
                r.light(0, sample);
            }
        },
        &cancelled,
    )?;
    render::check_cancelled(&cancelled)?;
    let raster = raster.into_inner().finish_cancellable(
        config.ao_enabled.then_some(&config.ao),
        config.dof,
        settings.oversample,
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
    let [altitude, azimuth, _] = config.lights[0];
    let lights = [
        Some(solid_shadow::LightProjection::new(altitude, azimuth)),
        None,
    ];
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
        |samples| {
            let mut out = batches.borrow_mut();
            out.extend(0_i32.to_be_bytes());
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
    for v in [w as u32, h as u32, 2] {
        out.write_all(&v.to_be_bytes())?;
    }
    let shadows = u8::from(raster.has_shadows);
    for (bin, vis) in raster.bins.iter().zip(raster.visibility.as_chunks::<2>().0) {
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
