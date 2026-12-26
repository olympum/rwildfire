// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    filter::PrimaryKernel,
    solid_pixels::Tone,
    solid_shading::{Light, LightDiffFuncPreset, Lighting, Material},
};

pub(super) struct PixelSettings {
    pub lighting: Lighting,
    #[allow(dead_code)]
    pub shadows: bool,
    pub oversample: usize,
    pub radius: f64,
    pub kernel: PrimaryKernel,
    pub tone: Tone,
}

pub(super) fn resolve(
    xml: &str,
    focus_validated: bool,
) -> Result<PixelSettings, Box<dyn std::error::Error>> {
    let doc = roxmltree::Document::parse(xml)?;
    let n = doc.root_element();
    let attr = |key: &str| n.attribute(key);
    let real = |key: &str, default: f64| -> Result<f64, String> {
        let v = attr(key)
            .map_or(Ok(default), str::parse)
            .map_err(|_| format!("invalid {key}"))?;
        if !v.is_finite() {
            return Err(format!("nonfinite {key}"));
        }
        Ok(v)
    };
    // A missing shadow type means the reader left SolidRenderSettings at its
    // OFF default. SMOOTH remains outside this bounded slice.
    let shadows = match attr("sld_render_shadow_type") {
        Some("FAST") => true,
        None | Some("OFF") => false,
        _ => return Err("unsupported solid shadow type".into()),
    };
    if n.tag_name().name() != "flame"
        || n.tag_name().namespace().is_some()
        || attr("sld_render_enabled") != Some("1")
        || !matches!(attr("bg_transparency"), None | Some("0"))
        || attr("background_image").is_some_and(|s| !s.is_empty())
        || n.children().filter(|c| c.is_element()).any(|c| {
            !matches!(
                c.tag_name().name(),
                "xform" | "finalxform" | "palette" | "color"
            )
        })
        || (!focus_validated && real("cam_dof", 0.0)? != 0.0)
    {
        return Err(
            "expected opaque single-layer solid without active DOF or background transforms/images"
                .into(),
        );
    }
    let color = |key| -> Result<[u8; 3], Box<dyn std::error::Error>> {
        let mut result = [0; 3];
        if let Some(value) = attr(key) {
            let mut fields = value.split_ascii_whitespace();
            for channel in &mut result {
                let v: f64 = fields.next().ok_or("missing background channel")?.parse()?;
                if !v.is_finite() {
                    return Err("nonfinite background channel".into());
                }
                *channel = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
            if fields.next().is_some() {
                return Err("extra background channel".into());
            }
        }
        Ok(result)
    };
    let background = match attr("background_type").unwrap_or(if attr("background").is_some() {
        "SINGLE_COLOR"
    } else {
        "GRADIENT_2X2_C"
    }) {
        "SINGLE_COLOR" => color("background")?,
        "GRADIENT_2X2_C" => {
            for key in [
                "background_ul",
                "background_ur",
                "background_ll",
                "background_lr",
                "background_cc",
            ] {
                if color(key)? != [0; 3] {
                    return Err("only black gradient is supported".into());
                }
            }
            [0; 3]
        }
        _ => return Err("unsupported solid background".into()),
    };
    let oversample = match attr("oversample") {
        Some("1") => 1,
        Some("2") => 2,
        Some("3") if !shadows => 3,
        Some("4") if !shadows => 4,
        Some("5") if !shadows => 5,
        Some("6") if !shadows => 6,
        Some("3" | "4" | "5" | "6") => {
            return Err("solid oversample > 2 requires OFF shadows".into());
        }
        _ => return Err("unsupported solid oversample".into()),
    };
    let kernel = match (attr("filter_kernel"), attr("filter_type")) {
        (None | Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING")) => {
            PrimaryKernel::MitchellSmooth
        }
        (Some("GAUSSIAN"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::Gaussian
        }
        (Some("MITCHELL"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) if !shadows => {
            PrimaryKernel::Mitchell
        }
        (Some("MITCHELL"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            return Err("MITCHELL solid filter kernel requires OFF shadows".into());
        }
        (None | Some("MITCHELL_SMOOTH" | "GAUSSIAN" | "MITCHELL"), _) => {
            return Err("unsupported solid filter type".into());
        }
        _ => return Err("unsupported solid filter kernel".into()),
    };
    let radius = real("filter", 0.0)?;
    if !kernel.supports_radius(radius) || kernel.build(radius, oversample).size <= 1 {
        return Err("unsupported solid filter radius".into());
    }
    let tone = Tone {
        background,
        gamma: real("gamma", 4.0)?,
        opacity: real("fg_opacity", 1.0)?,
        saturation: real("saturation", 1.0)?,
    };
    if tone.gamma <= 0.0 {
        return Err("expected positive gamma".into());
    }
    let ao = match attr("sld_render_ao_enabled") {
        Some("0") => None,
        None | Some("1") => Some([
            real("sld_render_ao_intensity", 0.6)?,
            real("sld_render_ao_affect_diffuse", 0.1)?,
        ]),
        _ => return Err("invalid AO flag".into()),
    };
    if attr("sld_render_ligtht_count") != Some("2") {
        return Err("expected two explicit lights".into());
    }
    let mut lights = Vec::new();
    for i in 0..2 {
        let key = |field| format!("sld_render_light_{field}{i}");
        let cast = match attr(&key("shadows")) {
            None | Some("1") => true,
            Some("0") => false,
            _ => return Err("invalid cast-shadow flag".into()),
        };
        if shadows && cast != (i == 0) {
            return Err("expected only the first light to cast shadows".into());
        }
        // DistantLight initializes both angles to zero. A missing modern angle
        // is therefore zero in Java, including for the 3.00-era x/y/z lights
        // whose attributes the 9.20 reader does not read.
        let default_angle = if shadows { f64::NAN } else { 0.0 };
        lights.push(Light {
            cast,
            direction: Light::direction(
                real(&key("altitude"), default_angle)?,
                real(&key("azimuth"), default_angle)?,
            ),
            intensity: real(&key("intensity"), 0.5)?,
            rgb: [
                real(&key("red"), 0.0)?,
                real(&key("green"), 0.0)?,
                real(&key("blue"), 0.0)?,
            ],
        });
    }
    let explicit_material_count = match attr("sld_render_material_count") {
        None => 0,
        Some("1") => 1,
        Some("2") => 2,
        _ => return Err("unsupported material count".into()),
    };
    for attribute in n.attributes() {
        let name = attribute.name();
        if let Some(rest) = name.strip_prefix("sld_render_material_") {
            if rest == "count" {
                continue;
            }
            let digits_start = rest
                .rfind(|c: char| !c.is_ascii_digit())
                .map_or(0, |pos| pos + 1);
            let index = rest[digits_start..].parse::<usize>().ok();
            if index.is_none_or(|idx| idx >= explicit_material_count) {
                return Err("orphan material attribute exceeds sld_render_material_count".into());
            }
        }
    }
    let materials = if explicit_material_count == 0 {
        vec![Material {
            ambient: 0.5,
            diffuse: 0.7,
            phong: 0.6,
            exponent: 24.0,
            phong_rgb: [1.0; 3],
            reflection_intensity: 0.5,
            light_diff_func: LightDiffFuncPreset::Cosa,
        }]
    } else {
        let mut materials = Vec::with_capacity(explicit_material_count);
        for i in 0..explicit_material_count {
            let key = |field| format!("sld_render_material_{field}{i}");
            if attr(&key("refl_map_filename")).is_some_and(|s| !s.is_empty()) {
                return Err("reflection maps are unsupported".into());
            }
            let light_diff_func = match attr(&key("light_diif_func")) {
                None | Some("COSA") => LightDiffFuncPreset::Cosa,
                Some("COSA_SQUARE") if !shadows => LightDiffFuncPreset::CosaSquare,
                Some("COSA_HALVE") if !shadows => LightDiffFuncPreset::CosaHalve,
                Some("COSA_HALVE_SQUARE") if !shadows => LightDiffFuncPreset::CosaHalveSquare,
                Some("COSA_SQUARE" | "COSA_HALVE" | "COSA_HALVE_SQUARE") => {
                    return Err("non-COSA material light_diff_func requires OFF shadows".into());
                }
                Some(_) => return Err("unsupported material light_diff_func".into()),
            };
            materials.push(Material {
                ambient: real(&key("ambient"), 1.0)?,
                diffuse: real(&key("diffuse"), 0.5)?,
                phong: real(&key("phong"), 1.0)?,
                exponent: real(&key("phong_size"), 24.0)?,
                phong_rgb: [
                    real(&key("phong_red"), 0.0)?,
                    real(&key("phong_green"), 0.0)?,
                    real(&key("phong_blue"), 0.0)?,
                ],
                reflection_intensity: real(&key("refl_map_intensity"), 0.5)?,
                light_diff_func,
            });
        }
        materials
    };
    let lighting = Lighting {
        balance: [
            real("balancing_red", 1.0)?,
            real("balancing_green", 1.0)?,
            real("balancing_blue", 1.0)?,
        ],
        ao,
        lights,
        materials,
    };
    Ok(PixelSettings {
        lighting,
        shadows,
        oversample,
        radius,
        kernel,
        tone,
    })
}
