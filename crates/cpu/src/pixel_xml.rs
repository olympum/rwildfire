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
    let normalized = crate::indexed_xml::normalize_indexed_attrs(xml)?;
    let doc = roxmltree::Document::parse(&normalized)?;
    let n = doc.root_element();
    for a in n.attributes() {
        if a.name().starts_with("sld_render_")
            || matches!(
                a.name(),
                "background_type"
                    | "background"
                    | "background_ul"
                    | "background_ur"
                    | "background_ll"
                    | "background_lr"
                    | "background_cc"
            )
        {
            let raw = &doc.input_text()[a.range()];
            let canonical = format!("{}=\"{}\"", a.name(), a.value());
            if raw != canonical {
                return Err(format!("non-canonical entity or quoting in {}", a.name()).into());
            }
        }
    }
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
    // OFF default.
    let shadow_type_enabled = match attr("sld_render_shadow_type") {
        Some("FAST" | "SMOOTH") => true,
        None | Some("OFF") => false,
        _ => return Err("unsupported solid shadow type".into()),
    };
    let valid_children = match n.tag_name().name() {
        "flame" => n.children().filter(|c| c.is_element()).all(|c| {
            matches!(
                c.tag_name().name(),
                "xform" | "finalxform" | "palette" | "color"
            )
        }),
        "jwf-flame" => {
            let layers: Vec<_> = n.children().filter(|c| c.is_element()).collect();
            (1..=16).contains(&layers.len())
                && layers.iter().all(|layer| {
                    layer.tag_name().name() == "layer"
                        && layer.children().filter(|c| c.is_element()).all(|c| {
                            matches!(
                                c.tag_name().name(),
                                "xform" | "finalxform" | "palette" | "color"
                            )
                        })
                })
        }
        _ => false,
    };
    if !valid_children
        || n.tag_name().namespace().is_some()
        || attr("sld_render_enabled") != Some("1")
        || !matches!(attr("bg_transparency"), None | Some("0"))
        || attr("background_image").is_some_and(|s| !s.is_empty())
        || (!focus_validated && real("cam_dof", 0.0)? != 0.0)
    {
        return Err(
            "expected opaque solid without active DOF or background transforms/images".into(),
        );
    }
    let color = |key| -> Result<[u8; 3], Box<dyn std::error::Error>> {
        let mut result = [0; 3];
        if let Some(value) = attr(key) {
            let mut fields = value.split(' ');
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
    let (background, gradient) =
        match attr("background_type").unwrap_or(if attr("background").is_some() {
            "SINGLE_COLOR"
        } else {
            "GRADIENT_2X2_C"
        }) {
            "SINGLE_COLOR" => (color("background")?, None),
            kind @ ("GRADIENT_2X2" | "GRADIENT_2X2_C") => {
                let corners = [
                    color("background_ul")?,
                    color("background_ur")?,
                    color("background_ll")?,
                    color("background_lr")?,
                ];
                let center = if kind == "GRADIENT_2X2_C" {
                    Some(color("background_cc")?)
                } else {
                    None
                };
                let is_all_black =
                    corners.iter().all(|&c| c == [0; 3]) && center.is_none_or(|c| c == [0; 3]);
                if is_all_black {
                    ([0; 3], None)
                } else {
                    (
                        [0; 3],
                        Some(crate::solid_pixels::SolidGradient { corners, center }),
                    )
                }
            }
            _ => return Err("unsupported solid background".into()),
        };
    let oversample = match attr("oversample") {
        Some("1") => 1,
        Some("2") => 2,
        Some("3") => 3,
        Some("4") => 4,
        Some("5") => 5,
        Some("6") => 6,
        _ => return Err("unsupported solid oversample".into()),
    };
    let kernel = match (attr("filter_kernel"), attr("filter_type")) {
        (None | Some("MITCHELL_SMOOTH"), None | Some("GLOBAL_SHARPENING")) => {
            PrimaryKernel::MitchellSmooth
        }
        (Some("GAUSSIAN"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::Gaussian
        }
        (Some("MITCHELL"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::Mitchell
        }
        (Some("SINEPOW10"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::SinePow10
        }
        (Some("HERMITE"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::Hermite
        }
        (Some("BSPLINE"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::BSpline
        }
        (Some("CATROM"), None | Some("GLOBAL_SMOOTHING" | "GLOBAL_SHARPENING")) => {
            PrimaryKernel::CatRom
        }
        (
            None
            | Some(
                "MITCHELL_SMOOTH" | "GAUSSIAN" | "MITCHELL" | "SINEPOW10" | "HERMITE" | "BSPLINE"
                | "CATROM",
            ),
            _,
        ) => {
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
        gradient,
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
    const MAX_SOLID_LIGHTS: usize = 16;
    const MAX_SOLID_MATERIALS: usize = 16;
    let canonical_index = |suffix: &str| -> Option<usize> {
        let idx = suffix.parse::<usize>().ok()?;
        (suffix == idx.to_string()).then_some(idx)
    };
    let explicit_light_count = match attr("sld_render_ligtht_count") {
        None => None,
        Some(raw) => {
            let count = canonical_index(raw).ok_or("invalid sld_render_ligtht_count")?;
            if count > MAX_SOLID_LIGHTS {
                return Err("unsupported light count".into());
            }
            Some(count)
        }
    };
    for attribute in n.attributes() {
        let name = attribute.name();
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
            // SolidRenderSettings.setupDefaultLights()
            Light {
                cast: true,
                direction: Light::direction(55.0, -22.0),
                intensity: 0.8,
                rgb: [1.0, 1.0, 1.0],
            },
            Light {
                cast: false,
                direction: Light::direction(64.0, 55.0),
                intensity: 0.6,
                rgb: [1.0, 1.0, 1.0],
            },
        ],
        Some(light_count) => {
            let mut lights = Vec::with_capacity(light_count);
            for i in 0..light_count {
                let key = |field| format!("sld_render_light_{field}{i}");
                let cast = match attr(&key("shadows")) {
                    None | Some("1") => true,
                    Some("0") => false,
                    _ => return Err("invalid cast-shadow flag".into()),
                };
                // DistantLight initializes both angles to zero.
                lights.push(Light {
                    cast,
                    direction: Light::direction(
                        real(&key("altitude"), 0.0)?,
                        real(&key("azimuth"), 0.0)?,
                    ),
                    intensity: real(&key("intensity"), 0.5)?,
                    rgb: [
                        real(&key("red"), 0.0)?,
                        real(&key("green"), 0.0)?,
                        real(&key("blue"), 0.0)?,
                    ],
                });
            }
            lights
        }
    };
    let shadows = shadow_type_enabled && lights.iter().any(|l| l.cast);
    let explicit_material_count = match attr("sld_render_material_count") {
        None => None,
        Some(raw) => {
            let count = canonical_index(raw).ok_or("invalid sld_render_material_count")?;
            if count == 0 || count > MAX_SOLID_MATERIALS {
                return Err("unsupported material count".into());
            }
            Some(count)
        }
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
            let index = canonical_index(&rest[digits_start..]);
            let limit = explicit_material_count.unwrap_or(0);
            if index.is_none_or(|idx| idx >= limit) {
                return Err("orphan material attribute exceeds sld_render_material_count".into());
            }
        }
    }
    let materials = match explicit_material_count {
        None => vec![Material {
            ambient: 0.5,
            diffuse: 0.7,
            phong: 0.6,
            exponent: 24.0,
            phong_rgb: [1.0; 3],
            reflection_intensity: 0.5,
            light_diff_func: LightDiffFuncPreset::Cosa,
        }],
        Some(material_count) => {
            let mut materials = Vec::with_capacity(material_count);
            for i in 0..material_count {
                let key = |field| format!("sld_render_material_{field}{i}");
                if attr(&key("refl_map_filename")).is_some_and(|s| !s.is_empty()) {
                    return Err("reflection maps are unsupported".into());
                }
                let light_diff_func = match attr(&key("light_diif_func")) {
                    None | Some("COSA") => LightDiffFuncPreset::Cosa,
                    Some("COSA_SQUARE") => LightDiffFuncPreset::CosaSquare,
                    Some("COSA_HALVE") => LightDiffFuncPreset::CosaHalve,
                    Some("COSA_HALVE_SQUARE") => LightDiffFuncPreset::CosaHalveSquare,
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
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_rounds_background_channels_and_gates_unvalidated_dof() {
        let base = include_str!("../../../fixtures/solid-waves22.flame");
        let resolved = resolve(base, false).unwrap();
        // solid-waves22.flame sets background="0.2 0.51 0.9" -> rounded [51, 130, 230].
        assert_eq!(resolved.tone.background, [51, 130, 230]);

        let with_dof = base.replace(
            r#"sld_render_enabled="1""#,
            r#"sld_render_enabled="1" cam_dof="0.12""#,
        );
        assert!(resolve(&with_dof, false).is_err());
        assert!(resolve(&with_dof, true).is_ok());
    }
}
