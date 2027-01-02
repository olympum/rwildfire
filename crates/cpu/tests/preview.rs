mod support;
use rwildfire_cpu::{render, scene::parse, RenderRequest, PREVIEW_SEED};

#[cfg(target_os = "linux")]
#[test]
fn gradient_map_fallback_is_scoped_to_missing_windows_resources() {
    use rwildfire_cpu::scene::parse_linux_corpus_still;
    let source = include_str!("../../../fixtures/fallback-gradient-map.flame");
    let path = r"Z:\rwildfire-missing-gradient-map.png";
    assert!(parse_linux_corpus_still(source).is_ok());
    assert_eq!(
        parse(source).err().as_deref(),
        Some("unsupported flame attribute: gradient_map")
    );
    let local = source.replace(path, "backdrop.png");
    assert_eq!(
        parse_linux_corpus_still(&local).err().as_deref(),
        Some("unsupported gradient map resource (expected a missing Windows path)")
    );
}

#[test]
fn circlize_generalizes_staged_peers_and_rejects_non_native_priority() {
    let source = include_str!("../../../fixtures/circlize-modulus.flame");
    assert!(parse(source).is_ok());
    assert_eq!(
        parse(&source.replace(
            r#"prepost_circlize_fx_priority="2""#,
            r#"prepost_circlize_fx_priority="0""#,
        ))
        .err()
        .as_deref(),
        Some("unsupported prepost_circlize priority override")
    );
    assert!(parse(&source.replace(
        r#"prepost_circlize_fx_priority="2""#,
        r#"prepost_circlize_fx_priority="2" pre_blur="0.2""#,
    ))
    .is_ok());
}

#[test]
fn simplex_amount_weighting_accepts_generalized_modes_and_rejects_invalid() {
    let source = include_str!("../../../fixtures/weighted-rhodonea.flame");
    assert!(parse(source).is_ok());
    for (old, new) in [
        (r#"wfield_input="AFFINE""#, r#"wfield_input="POSITION""#),
        (
            r#"wfield_fract_noise_fract_type="FBM""#,
            r#"wfield_fract_noise_fract_type="BILLOW""#,
        ),
        (
            r#"wfield_input="AFFINE""#,
            r#"wfield_input="AFFINE" wfield_color_intensity="0.4""#,
        ),
        (r#"inversion="0.16""#, r#"inversion="0.16" linear3D="0.2""#),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(parse(&source.replace(old, new)).is_ok(), "rejected {new}");
    }
    for (old, new, diagnostic) in [
        (
            r#"wfield_input="AFFINE""#,
            r#"wfield_input="BOGUS""#,
            "unsupported weighting field input: BOGUS",
        ),
        (
            r#"wfield_fract_noise_fract_type="FBM""#,
            r#"wfield_fract_noise_fract_type="UNKNOWN""#,
            "unsupported weighting field fractal type: UNKNOWN",
        ),
        (
            r#"inversion_a="0.16" inversion_b="0.78" inversion_c="0.99""#,
            r#"inversion_a="3" inversion_b="1" inversion_c="0""#,
            "unsupported Rhodonea period or p-norm",
        ),
        (
            r#"inversion_a="0.16" inversion_b="0.78""#,
            r#"inversion_a="1" inversion_b="2""#,
            "unsupported Rhodonea period or p-norm",
        ),
        (
            r#"inversion_b="0.78""#,
            r#"inversion_b="0""#,
            "unsupported Rhodonea period or p-norm",
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert_eq!(
            parse(&source.replace(old, new)).err().as_deref(),
            Some(diagnostic)
        );
    }
}

#[test]
fn dc_cylinder2_parses_native_parameters_and_rejects_orphans() {
    use rwildfire_cpu::scene::VariationKind;

    let source = include_str!("../../../fixtures/dc-cylinder2.flame");
    let scene = parse(source).unwrap();
    let variation = scene.layers[0].transforms[0]
        .variations
        .iter()
        .find(|v| matches!(v.kind, VariationKind::DcCylinder2 { .. }))
        .expect("dc_cylinder2 variation");
    assert_eq!(variation.amount, 0.37);
    let VariationKind::DcCylinder2 {
        offset,
        angle,
        scale,
        x,
        y,
        blur,
    } = variation.kind
    else {
        unreachable!()
    };
    assert_eq!(
        [offset, angle, scale, x, y, blur],
        [0.13, 0.51, 0.62, 0.2, 0.27, 0.64]
    );

    let parameters = r#"dc_cylinder2_offset="0.13" dc_cylinder2_angle="0.51" dc_cylinder2_scale="0.62" dc_cylinder2_x="0.2" dc_cylinder2_y="0.27" dc_cylinder2_blur="0.64" "#;
    assert_eq!(source.matches(parameters).count(), 1);
    let defaults = parse(&source.replace(parameters, "")).unwrap();
    let VariationKind::DcCylinder2 {
        offset,
        angle,
        scale,
        x,
        y,
        blur,
    } = defaults.layers[0].transforms[0]
        .variations
        .iter()
        .find(|v| matches!(v.kind, VariationKind::DcCylinder2 { .. }))
        .expect("dc_cylinder2 variation")
        .kind
    else {
        unreachable!()
    };
    assert_eq!(
        [offset, angle, scale, x, y, blur],
        [0.0, 0.0, 0.5, 0.125, 0.125, 1.0]
    );

    let field = r#"dc_cylinder2="0.37""#;
    assert_eq!(source.matches(field).count(), 1);
    assert_eq!(
        parse(&source.replace(field, "")).err().as_deref(),
        Some("dc_cylinder2 parameters require a dc_cylinder2 variation")
    );
    assert!(
        parse(&source.replace(r#"dc_cylinder2_blur="0.64""#, r#"dc_cylinder2_blur="NaN""#))
            .is_err()
    );
}

#[test]
fn dc_cylinder2_changes_a_deterministic_preview() {
    let source = include_str!("../../../fixtures/dc-cylinder2.flame");
    let without = source.replace(
        r#" dc_cylinder2="0.37" dc_cylinder2_offset="0.13" dc_cylinder2_angle="0.51" dc_cylinder2_scale="0.62" dc_cylinder2_x="0.2" dc_cylinder2_y="0.27" dc_cylinder2_blur="0.64""#,
        "",
    );
    assert_ne!(source, without);
    let render = |xml: &str| render(&parse(xml).unwrap(), 80, 60, 16).unwrap();
    let with = render(source);
    assert_eq!(with, render(source));
    assert_ne!(with, render(&without));
    assert!(with.iter().any(|&channel| channel > 24));
}

#[test]
fn waveblur_rejects_non_native_priority_and_orphan_parameters() {
    let source = include_str!("../../../fixtures/waveblur.flame");
    let variation = r#"waveblur_wf="0.25""#;
    assert_eq!(source.matches(variation).count(), 1);
    assert!(parse(source).is_ok());
    for (replacement, expected) in [
        ("", "waveblur_wf parameters require a waveblur_wf variation"),
        (
            r#"waveblur_wf="0.25" waveblur_wf_fx_priority="-1""#,
            "unsupported waveblur_wf priority override",
        ),
    ] {
        assert_eq!(
            parse(&source.replace(variation, replacement))
                .err()
                .as_deref(),
            Some(expected)
        );
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn bipolar_and_ejulia_fail_closed_at_import_boundaries() {
    let source = include_str!("../../../fixtures/bipolar-ejulia.flame");
    assert!(parse(source).is_ok());
    for (old, new, diagnostic) in [
        (
            r#"bipolar="0.25""#,
            "",
            "bipolar parameters require a bipolar variation",
        ),
        (
            r#"bipolar="0.25""#,
            r#"bipolar="0.25" bipolar_fx_priority="-1""#,
            "unsupported bipolar priority override",
        ),
        (
            r#"eJulia="0.8""#,
            "",
            "eJulia parameters require a eJulia variation",
        ),
        (
            r#"eJulia="0.8""#,
            r#"eJulia="0.8" eJulia_fx_priority="1""#,
            "unsupported eJulia priority override",
        ),
        (
            r#"eJulia_power="-3.6""#,
            r#"eJulia_power="0.49""#,
            "unsupported zero eJulia power",
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert_eq!(
            parse(&source.replace(old, new)).err().as_deref(),
            Some(diagnostic)
        );
    }
}

#[test]
fn solid_waves22_remains_unsupported() {
    let source = include_str!("../../../fixtures/solid-waves22.flame");
    assert_eq!(
        parse(source).err().as_deref(),
        Some("unsupported flame attribute: sld_render_enabled")
    );
}

#[test]
fn cubic_color_accepts_generalized_modes_and_rejects_invalid() {
    let source = include_str!("../../../fixtures/cubic-color.flame");
    assert!(parse(source).is_ok());
    for (old, new) in [
        (r#"wfield_input="POSITION""#, r#"wfield_input="AFFINE""#),
        (
            r#"wfield_fract_noise_fract_type="FBM""#,
            r#"wfield_fract_noise_fract_type="BILLOW""#,
        ),
        (
            r#"wfield_color_intensity="4.2""#,
            r#"wfield_color_intensity="4.2" wfield_jitter_intensity="0.2""#,
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(parse(&source.replace(old, new)).is_ok(), "rejected {new}");
    }
    for (old, new) in [
        (r#"wfield_input="POSITION""#, r#"wfield_input="UNKNOWN""#),
        (
            r#"wfield_fract_noise_fract_type="FBM""#,
            r#"wfield_fract_noise_fract_type="INVALID""#,
        ),
        (
            r#"wfield_fract_noise_octaves="3""#,
            r#"wfield_fract_noise_octaves="33""#,
        ),
        (
            r#"wfield_type="CUBIC_FRACTAL_NOISE""#,
            r#"wfield_type="IMAGE_MAP""#,
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(parse(&source.replace(old, new)).is_err(), "accepted {new}");
    }
}

#[test]
fn cellular_weighting_accepts_generalized_modes_and_rejects_invalid() {
    let source = include_str!("../../../fixtures/waves22.flame");
    assert!(parse(source).is_ok());
    assert_eq!(source.matches(r#"wfield_color_intensity="0""#).count(), 1);
    let colored = include_str!("../../../fixtures/cellular-color.flame");
    assert!(parse(colored).is_ok());
    for (old, new) in [
        (r#"wfield_input="AFFINE""#, r#"wfield_input="POSITION""#),
        (
            r#"wfield_cell_noise_return_type="DISTANCE2""#,
            r#"wfield_cell_noise_return_type="DISTANCE""#,
        ),
        (
            r#"<xform weight="1""#,
            r#"<xform color_type="NONE" weight="1""#,
        ),
    ] {
        assert_eq!(colored.matches(old).count(), 1);
        assert!(parse(&colored.replace(old, new)).is_ok(), "rejected {new}");
    }
    let active = source.replace(
        r#"wfield_var_amount_intensity="0""#,
        r#"wfield_var_amount_intensity="0.1""#,
    );
    assert!(parse(&active).is_ok());
    let image_map = source.replace("CELLULAR_NOISE", "IMAGE_MAP");
    assert_eq!(
        parse(&image_map).err().as_deref(),
        Some("unsupported weighting field type: IMAGE_MAP")
    );
    let bad_ret = colored.replace(
        r#"wfield_cell_noise_return_type="DISTANCE2""#,
        r#"wfield_cell_noise_return_type="NOISE_LOOKUP""#,
    );
    assert_eq!(
        parse(&bad_ret).err().as_deref(),
        Some("unsupported weighting field cellular return type: NOISE_LOOKUP")
    );
}

#[test]
fn complex_sine_is_limited_to_final_transforms() {
    let source = include_str!("../../../fixtures/csin-final.flame");
    assert!(parse(source).is_ok());
    let ordinary = source.replace("<finalxform ", r#"<xform weight="1" color="0.5" "#);
    assert_eq!(
        parse(&ordinary).err().as_deref(),
        Some("csin is supported only in final transforms")
    );
}

#[test]
fn affine_value_and_perlin_reject_unsupported_input_and_parameter_slot() {
    let source = include_str!("../../../fixtures/chaos-transitions.flame");
    let marker = r#"<xform weight="0.625""#;
    assert_eq!(source.matches(marker).count(), 1);
    for mode in ["VALUE_NOISE", "PERLIN_NOISE"] {
        let with_field = |attributes: &str| {
            source.replace(
                marker,
                &format!(r#"<xform wfield_type="{mode}" {attributes} weight="0.625""#),
            )
        };
        assert!(parse(&with_field(
            r#"wfield_input="AFFINE" wfield_var_amount_intensity="0.3""#
        ))
        .is_ok());
        assert!(parse(&with_field(
            r#"wfield_input="POSITION" wfield_var_amount_intensity="0.3""#
        ))
        .is_ok());
        for (attributes, diagnostic) in [
            (
                r#"wfield_input="BOGUS""#,
                "unsupported weighting field input",
            ),
            (
                r#"wfield_var_param2_intensity="0.5" wfield_var_param2_var_name="linear3D" wfield_var_param2_param_name="amount""#,
                "unsupported active weighting field parameter target",
            ),
            (
                r#"wfield_var_param1_intensity="0.5" wfield_var_param1_var_name="eclipse" wfield_var_param1_param_name="shift""#,
                "unsupported active weighting field parameter target",
            ),
        ] {
            assert!(parse(&with_field(attributes)).is_err_and(|error| error.contains(diagnostic)));
        }
    }
}

#[test]
fn pre_waves22_does_not_count_as_an_ordinary_variation() {
    let source = include_str!("../../../fixtures/waves22.flame").replace(
        r#"waves22="0.75""#,
        r#"waves22="0.75" waves22_fx_priority="-1""#,
    );
    assert!(parse(&source).is_ok());
    let ordinary = r#"bubble="0.25""#;
    assert_eq!(source.matches(ordinary).count(), 1);
    assert_eq!(
        parse(&source.replace(ordinary, "")).err().as_deref(),
        Some("invalid xform weight, color or variation amounts")
    );
    assert!(parse(&source.replace(ordinary, r#"mobius_dragon_3D="0.25""#)).is_ok());
}

#[test]
fn bwraps7_rejects_non_native_priority_and_orphan_parameters() {
    let source = include_str!("../../../fixtures/bwraps7.flame");
    let selector = r#"bwraps7="0.65""#;
    assert_eq!(source.matches(selector).count(), 1);
    assert!(parse(source).is_ok());
    assert!(parse(&source.replace(selector, r#"bwraps7="0.65" bwraps7_fx_priority="0""#)).is_ok());
    for (replacement, expected) in [
        ("", "bwraps7 parameters require a bwraps7 variation"),
        (
            r#"bwraps7="0.65" bwraps7_fx_priority="-1""#,
            "unsupported bwraps7 priority override",
        ),
        (
            r#"bwraps7="0.65" bwraps7_fx_priority="1""#,
            "unsupported bwraps7 priority override",
        ),
    ] {
        assert_eq!(
            parse(&source.replace(selector, replacement))
                .err()
                .as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn radial_waves_require_native_priority_and_a_variation_for_parameters() {
    let source = include_str!("../../../fixtures/waves2-radial.flame");
    let selector = r#"waves2_radial="0.65""#;
    assert_eq!(source.matches(selector).count(), 1);
    assert!(parse(source).is_ok());
    for (replacement, diagnostic) in [
        (
            "",
            "waves2_radial parameters require a waves2_radial variation",
        ),
        (
            r#"waves2_radial="0.65" waves2_radial_fx_priority="-1""#,
            "unsupported waves2_radial priority override",
        ),
        (
            r#"waves2_radial="0.65" waves2_radial_fx_priority="1""#,
            "unsupported waves2_radial priority override",
        ),
    ] {
        let mutated = source.replace(selector, replacement);
        assert!(
            matches!(parse(&mutated), Err(error) if error == diagnostic),
            "{diagnostic}"
        );
    }
}

#[test]
fn waves22_rejects_unsupported_priorities_and_orphan_settings() {
    let foreground = include_str!("../../../fixtures/waves22.flame");
    let background = include_str!("../../../fixtures/background-swirl.flame");
    for (source, old, new, diagnostic) in [
        (
            background,
            " waves22_fx_priority=\"-1\"",
            "",
            "unsupported bgxform waves22 priority",
        ),
        (
            background,
            " waves22_fx_priority=\"-1\"",
            " waves22_fx_priority=\"0\"",
            "unsupported bgxform waves22 priority",
        ),
        (
            background,
            " waves22=\"0.552\"",
            "",
            "bgxform waves22 parameters require waves22",
        ),
        (
            foreground,
            " waves22=\"0.75\"",
            "",
            "waves22 parameters require",
        ),
        (
            foreground,
            " waves22=\"0.75\"",
            " waves22=\"0.75\" waves22_fx_priority=\"1\"",
            "unsupported waves22 priority override",
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(
            matches!(parse(&source.replace(old, new)), Err(error) if error.contains(diagnostic)),
            "{diagnostic}"
        );
    }
}

#[test]
fn background_and_inversion_reject_unsupported_modes() {
    let source = include_str!("../../../fixtures/background-swirl.flame");
    assert!(parse(source).is_ok());
    for (old, new, diagnostic) in [
        (
            r#"weight="1.1""#,
            r#"weight="0""#,
            "unsupported bgxform weight",
        ),
        (
            r#"weight="1.1""#,
            r#"weight="4.01""#,
            "unsupported bgxform weight",
        ),
        (r#"weight="1.1""#, "", "missing weight"),
        (
            r#"swirl3D_wf="1.33""#,
            r#"swirl3D_wf="0""#,
            "unsupported bgxform variation",
        ),
        (
            r#"swirl3D_wf_n="7.6""#,
            r#"swirl3D_wf_n="7.6" swirl3D_wf_fx_priority="1""#,
            "unsupported bgxform variation",
        ),
        (
            r#"swirl3D_wf_n="7.6""#,
            r#"swirl3D_wf_n="7.6" mod_gamma="0.5""#,
            "unsupported bgxform mod_gamma",
        ),
        (
            r#"coefs="1 0 0 1 0.21 0.19" />"#,
            r#"coefs="1 0 0 1 0.21 0.19"><unknown /></bgxform>"#,
            "unsupported bgxform variation",
        ),
        (
            r#"background_type="SINGLE_COLOR""#,
            r#"background_type="SINGLE_COLOR" background_image="unused.png""#,
            "bgxform requires a single-layer",
        ),
        (
            r#"background_type="SINGLE_COLOR""#,
            r#"background_type="GRADIENT_2X2" background_ul="0.5 0 0" background_ur="0 0 0" background_ll="0 0 0" background_lr="0 0 0""#,
            "bgxform requires a single-layer",
        ),
        (
            r#"cam_zoom="0.83""#,
            r#"cam_zoom="0.83" gradientEditorHueCurve_enabled="false""#,
            "unsupported jwf-flame attribute: gradientEditorHueCurve_enabled",
        ),
        (
            r#"weight="1.1""#,
            r#"weight="-1.1""#,
            "unsupported bgxform weight",
        ),
        (
            r#"cam_zoom="0.83""#,
            r#"cam_zoom="0.83" saturation="0.5""#,
            "bgxform requires a single-layer",
        ),
        (
            r#"swirl3D_wf="1.33""#,
            r#"dc_hoshi="1.33""#,
            "unsupported bgxform:",
        ),
        (
            r#"color_type="DIFFUSION""#,
            r#"color_type="TARGET""#,
            "unsupported bgxform variation, color mode or priority",
        ),
        (
            r#"inversion_shape="5""#,
            r#"inversion_shape="7""#,
            "unsupported inversion shape",
        ),
        (
            r#"post_smartcrop_radius="-0.42" post_smartcrop_distortion="0""#,
            r#"post_smartcrop_radius="-0.42" post_smartcrop_distortion="NaN""#,
            "invalid post_smartcrop_distortion",
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(
            parse(&source.replace(old, new))
                .err()
                .is_some_and(|error| error.starts_with(diagnostic)),
            "{diagnostic}"
        );
    }
    let (header, tail) = source.split_once(" <layer ").unwrap();
    let (layer, _) = tail.split_once(" </layer>").unwrap();
    let two_layers =
        format!("{header} <layer {layer} </layer> <layer {layer} </layer></jwf-flame>");
    let inner = layer.split_once('>').unwrap().1;
    let legacy = format!(
        "{}{inner}</flame>",
        header.replacen("<jwf-flame", "<flame", 1)
    );
    for unsupported in [two_layers, legacy] {
        assert!(parse(&unsupported)
            .err()
            .unwrap()
            .starts_with("bgxform requires a single-layer"));
    }
    for (key, value) in [("imode", 3.0), ("ring_mode", 3.0), ("color_measure", 5.0)] {
        let source = source.replace(
            r#"inversion_shape="5""#,
            &format!(r#"inversion_shape="5" inversion_{key}="{value}""#),
        );
        assert_eq!(
            parse(&source).err().unwrap(),
            format!("unsupported inversion_{key}")
        );
    }
    for (key, value) in [
        ("imode", 1.0),
        ("hide_uninverted", 1.0),
        ("ring_mode", 1.0),
        ("pnorm_point", 1.5),
        ("pnorm_pmod", 2.0),
        ("pnorm_smod", 2.0),
        ("draw_shape", 0.1),
        ("passthrough", 0.1),
        ("color_measure", 1.0),
    ] {
        let accepted = source.replace(
            r#"inversion_shape="5""#,
            &format!(r#"inversion_shape="5" inversion_{key}="{value}""#),
        );
        assert!(
            parse(&accepted).is_ok(),
            "inversion_{key}={value} should parse"
        );
    }
}

#[test]
fn sampler_uses_affine_planes_mutated_after_parsing() {
    let palette = "808080".repeat(256);
    let source = format!(
        r#"<flame size="40 30" center="0 0" scale="12">
        <xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1" />
        <palette count="256" format="RGB">{palette}</palette>
    </flame>"#
    );
    let mut scene = parse(&source).unwrap();
    let transform = &mut scene.layers[0].transforms[0];
    transform.affine = [0.0, 0.0, 0.0, 0.0, 0.25, 0.5];
    let sample = rwildfire_cpu::Sampler::new(&scene, 40, 30).step();
    assert_eq!(sample.point, [0.25, 0.5]);
}

#[test]
fn affine_planes_reject_nonfinite_and_incomplete_coefficients() {
    let source = include_str!("../../../fixtures/preserve-z.flame");
    assert!(parse(source).is_ok());
    for (old, new, key) in [
        ("zxPost=\"0.91", "zxPost=\"NaN", "zxPost"),
        (
            "yzCoefs=\"0.98 0.12 -0.08 0.93 0.02 -0.03\"",
            "yzCoefs=\"1 0 0 1 0\"",
            "yzCoefs",
        ),
    ] {
        assert_eq!(source.matches(old).count(), 1);
        assert!(matches!(parse(&source.replace(old, new)), Err(e) if e.contains(key)));
    }
}

#[test]
fn cross_is_finite_on_the_exact_diagonal() {
    let source = include_str!("../../../fixtures/zero-singular.flame");
    let old = "coefs=\"0 0 0 0 -1 0\" linear3D=\"1.0\" curl3D=\"0.0\" curl3D_cx=\"1.0\" curl3D_cy=\"0.0\" curl3D_cz=\"0.0\"";
    assert_eq!(source.matches(old).count(), 1);
    let xml = source.replace(old, "coefs=\"0 0 0 0 0.25 -0.25\" cross=\"1e-150\"");
    let scene = parse(&xml).unwrap();
    let point = rwildfire_cpu::Sampler::new(&scene, 200, 150).step();
    assert!((point.point[0] - 0.25).abs() < 1e-15, "{:?}", point.point);
    assert!((point.point[1] + 0.25).abs() < 1e-15, "{:?}", point.point);
}

#[test]
fn gamma_and_threshold_reject_negative_and_nonfinite_values() {
    let source = include_str!("../../../fixtures/solid-background-rgba.flame");
    for (field, original) in [("gamma", "4.0"), ("gamma_threshold", "0.04")] {
        let attr = format!("{field}=\"{original}\"");
        assert_eq!(source.matches(&attr).count(), 1);
        assert!(parse(&source.replace(&attr, &format!("{field}=\"0\""))).is_ok());
        for invalid in ["-0.1", "NaN"] {
            assert!(
                parse(&source.replace(&attr, &format!("{field}=\"{invalid}\""))).is_err(),
                "{field}={invalid}"
            );
        }
    }
}

#[test]
fn material_import_accepts_only_finite_zero() {
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse(source).is_ok());
    for key in ["material", "material_speed"] {
        let attr = format!("{key}=\"0.0\"");
        let end = source
            .rfind(&attr)
            .expect("final transform material attribute");
        for value in ["0.25", "NaN"] {
            let mut invalid = source.to_owned();
            invalid.replace_range(end..end + attr.len(), &format!("{key}=\"{value}\""));
            let expected = if value == "NaN" {
                key.to_owned()
            } else {
                format!("unsupported nonzero {key}")
            };
            assert!(
                matches!(parse(&invalid), Err(e) if e.contains(&expected)),
                "{key}={value}"
            );
        }
    }
    let solid = source.replacen("<flame ", "<flame sld_render_enabled=\"1\" ", 1);
    assert!(matches!(parse(&solid), Err(e) if e.contains("sld_render_enabled")));
}

#[test]
fn color_types_admit_unset_but_reject_unsupported_modes() {
    let source = include_str!("../../../fixtures/final-chain.flame");
    let unset = source.replace("color_type=\"NONE\"", "color_type=\"UNSET\"");
    assert_ne!(source, unset);
    assert!(parse(&unset).is_ok());
    let target = source.replace("color_type=\"DIFFUSION\"", "color_type=\"TARGET\"");
    assert_ne!(source, target);
    assert!(matches!(parse(&target), Err(e) if e == "unsupported color_type: TARGET"));
}

#[test]
fn inactive_dof_configuration_requires_valid_inactive_settings() {
    let fixture = include_str!("../../../fixtures/inactive-dof.flame");
    assert!(parse(fixture).is_ok());
    assert!(parse(&fixture.replace("new_dof=\"1\"", "new_dof=\"0\"")).is_ok());
    for (old, new, expected) in [
        ("BUBBLE", "HEART", "unsupported cam_dof_shape"),
        (
            "new_dof=\"1\"",
            "new_dof=\"2\"",
            "unsupported new_dof value",
        ),
        ("cam_zfocus=\"0.28\"", "cam_zfocus=\"inf\"", "cam_zfocus"),
        ("cam_zpos=\"0.9\"", "cam_zpos=\"inf\"", "cam_zpos"),
    ] {
        let invalid = fixture.replace(old, new);
        assert!(matches!(parse(&invalid), Err(message) if message.contains(expected)));
    }
    for strength in ["0.2", "-0.2"] {
        let active_nondet = fixture.replace("cam_dof=\"0\"", &format!("cam_dof=\"{strength}\""));
        assert!(
            matches!(parse(&active_nondet), Err(message) if message == "unsupported non-deterministic cam_dof_fade")
        );
        for fade in ["0", "1"] {
            let active_det =
                active_nondet.replace("cam_dof_fade=\"0.7\"", &format!("cam_dof_fade=\"{fade}\""));
            assert!(parse(&active_det).is_ok(), "active DOF fade={fade}");
        }
    }
}

#[test]
fn splits_rejects_orphan_and_nonfinite_shears() {
    let source = include_str!("../../../fixtures/ordered-variations.flame");
    assert!(parse(source).is_ok());
    assert!(
        matches!(parse(&source.replace(" splits=\"0.0625\"", "")), Err(reason) if reason.contains("splits parameters require"))
    );
    assert!(
        matches!(parse(&source.replace("splits_lshear=\"0.07\"", "splits_lshear=\"NaN\"")), Err(reason) if reason.contains("splits_lshear"))
    );
}

#[test]
fn explicit_priorities_require_present_variations_and_native_values() {
    let source = include_str!("../../../fixtures/pre-blur.flame");
    assert!(parse(source).is_ok());
    for (old, new, diagnostic) in [
        (
            "linear3D_fx_priority=\"0\"",
            "linear3D_fx_priority=\"-1\"",
            "linear3D priority override",
        ),
        (
            "pre_blur_fx_priority=\"-1\"",
            "pre_blur_fx_priority=\"0\"",
            "pre_blur priority override",
        ),
        (
            "pre_blur_fx_priority=\"-1\"",
            "pre_blur_fx_priority=\"bad\"",
            "pre_blur priority override",
        ),
        (
            "linear3D_fx_priority=\"0\"",
            "weight_fx_priority=\"0\"",
            "weight_fx_priority requires",
        ),
    ] {
        let invalid = source.replace(old, new);
        assert_ne!(source, invalid);
        assert!(matches!(parse(&invalid), Err(e) if e.contains(diagnostic)));
    }
}

#[test]
fn new_variations_reject_orphans_and_priority_overrides() {
    let source = include_str!("../../../fixtures/ordered-variations.flame");
    assert!(parse(source).is_ok());
    for (old, new, expected) in [
        (
            "scry2_sides=\"2\"",
            "scry2_sides=\"2\" scry2_fx_priority=\"1\"",
            "unsupported scry2 priority override",
        ),
        (
            "pre_curl=\"0.8\"",
            "pre_curl=\"0.8\" pre_curl_fx_priority=\"0\"",
            "unsupported pre_curl priority override",
        ),
        (" line=\"0\"", "", "line_fx_priority requires"),
    ] {
        assert_ne!(source, source.replace(old, new));
        assert!(
            matches!(parse(&source.replace(old, new)), Err(reason) if reason.contains(expected)),
            "{new}: {expected}"
        );
    }
}

#[test]
fn nblur_accepts_stripes_exact_sampling_and_enforces_bounds() {
    let source = include_str!("../../../fixtures/ordered-variations.flame");
    assert!(parse(source).is_ok());
    for ok_attr in [
        "nBlur_numStripes=\"-3\" nBlur_ratioStripes=\"1.4\"",
        "nBlur_exactCalc=\"1\" nBlur_ratioHole=\"0.99\"",
        "nBlur_numEdges=\"3000\"",
        "nb_numEdges=\"6\" nb_numStripes=\"2\"",
    ] {
        assert!(
            parse(&source.replace(
                "nBlur=\"0.11\" nBlur_ratioHole=\"0.8\"",
                &format!("nBlur=\"0.11\" {ok_attr}")
            ))
            .is_ok(),
            "{ok_attr}"
        );
    }
    for (attr, expected) in [
        ("nBlur_numStripes=\"-1025\"", "1024 stripes"),
        ("nBlur_numStripes=\"1025\"", "1024 stripes"),
        ("nBlur_numEdges=\"16385\"", "16384 edges"),
    ] {
        assert!(
            matches!(parse(&source.replace("nBlur=\"0.11\"", &format!("nBlur=\"0.11\" {attr}"))), Err(reason) if reason.contains(expected)),
            "{attr}"
        );
    }
}

#[test]
fn julian_requires_deterministic_supported_power() {
    let xml = include_str!("../../../fixtures/ordered-variations.flame");
    assert!(parse(xml).is_ok());
    for replacement in [
        "",
        " julian_power=\"0.49\"",
        " julian_power=\"-2147483648\"",
    ] {
        assert!(
            matches!(parse(&xml.replace(" julian_power=\"2.5\"", replacement)), Err(reason) if reason.contains("julian_power")),
            "{replacement}"
        );
    }
}

#[test]
fn elliptic_rejects_precision_and_orphan_parameters() {
    let source = include_str!("../../../fixtures/elliptic.flame");
    assert!(parse(source).is_ok());
    for (from, to, expected) in [
        (
            "elliptic_mode=\"0\"",
            "elliptic_mode=\"1.5\"",
            "unsupported elliptic precision mode",
        ),
        (
            "elliptic=\"0.4\" ",
            "",
            "elliptic_mode requires an elliptic variation",
        ),
    ] {
        assert!(
            matches!(parse(&source.replace(from, to)), Err(message) if message.contains(expected))
        );
    }
}

#[test]
fn gradient_editor_metadata_rejects_active_chained_and_invalid_curves() {
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse(source).is_ok());
    for (from, to, error) in [
        (
            "hue_curve_enabled=\"false\"",
            "hue_curve_enabled=\"true\"",
            "unsupported enabled gradient editor curve",
        ),
        (
            "hue_curve_locked",
            "hue_curve_parent_curve",
            "unsupported flame attribute",
        ),
        (
            "hue_curve_y1=\"190\"",
            "hue_curve_y1=\"NaN\"",
            "grad_edit_hue_curve_y1",
        ),
        (
            "hue_curve_x1",
            "hue_curve_x2",
            "invalid grad_edit_hue_curve_x2",
        ),
        (
            "hue_curve_point_count=\"2\"",
            "hue_curve_point_count=\"257\"",
            "invalid grad_edit_hue_curve_point_count",
        ),
    ] {
        assert!(
            matches!(parse(&source.replace(from, to)), Err(message) if message.contains(error)),
            "{to}"
        );
    }
}

#[test]
fn depth_export_settings_are_validated_for_color_stills() {
    let scene = include_str!("../../../fixtures/preserve-z.flame");
    assert!(parse(scene).is_ok());
    assert!(parse(&scene.replace("POST_DEPTH", "PRE_ZBUF")).is_ok());
    for (from, to, expected) in [
        ("2.25", "NaN", "zbuffer_scale"),
        (
            "zbuffer_bias=\"0.2\"",
            "zbuffer_bias=\"inf\"",
            "zbuffer_bias",
        ),
        ("-0.15", "invalid", "zbuffer_shift"),
        ("POST_DEPTH", "unknown", "zbuffer_filename"),
    ] {
        assert!(
            matches!(parse(&scene.replace(from, to)), Err(message) if message.contains(expected)),
            "{expected}"
        );
    }
}

#[test]
fn post_blur_requires_an_inactive_radius_and_finite_parameters() {
    let scene = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse(scene).is_ok());
    for (from, to, expected) in [
        (
            "radius=\"0\"",
            "radius=\"3\"",
            "active post blur is unsupported",
        ),
        ("radius=\"0\"", "radius=\"0.5\"", "invalid post_blur_radius"),
        ("fade=\"0.77\"", "fade=\"NaN\"", "post_blur_fade"),
        ("falloff=\"1.8\"", "falloff=\"inf\"", "post_blur_falloff"),
    ] {
        assert!(
            matches!(parse(&scene.replace(from, to)), Err(message) if message.contains(expected)),
            "{expected}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_corpus_resolves_unavailable_denoisers_without_weakening_preview() {
    use rwildfire_cpu::scene::{parse_linux_corpus_still, parse_with_density_radius_zero};
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    for selector in [
        " ai_post_denoiser=\"OPTIX\"",
        " ai_post_denoiser=\"OIDN\"",
        "",
    ] {
        let requested = source.replace(" ai_post_denoiser=\"NONE\"", selector);
        assert_ne!(source, requested);
        assert!(parse_linux_corpus_still(&requested).is_ok());
        assert!(parse(&requested).is_err());
        assert!(parse_with_density_radius_zero(&requested).is_err());
        for (old, new, diagnostic) in [
            (
                "only_for_cpu=\"1\"",
                "only_for_cpu=\"2\"",
                "ai_post_denoiser_only_for_cpu",
            ),
            (
                "blend=\"0.11111\"",
                "blend=\"NaN\"",
                "post_optix_denoiser_blend",
            ),
        ] {
            let invalid = requested.replace(old, new);
            assert_ne!(invalid, requested);
            assert!(matches!(parse_linux_corpus_still(&invalid), Err(e) if e.contains(diagnostic)));
        }
    }
}

#[test]
fn denoiser_import_requires_explicit_none_for_companion_settings() {
    let scene = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse(scene).is_ok());
    for replacement in [
        "",
        "ai_post_denoiser=\"OPTIX\"",
        "ai_post_denoiser=\"OIDN\"",
        "ai_post_denoiser=\"unknown\"",
    ] {
        assert!(
            matches!(parse(&scene.replace("ai_post_denoiser=\"NONE\"", replacement)), Err(message) if message == "unsupported ai_post_denoiser settings")
        );
    }
    let no_selector = scene.replace("ai_post_denoiser=\"NONE\"", "");
    for companion in [
        "ai_post_denoiser_only_for_cpu=\"1\"",
        "post_optix_denoiser_blend=\"0.11111\"",
    ] {
        assert!(
            matches!(parse(&no_selector.replace(companion, "")), Err(message) if message == "unsupported ai_post_denoiser settings")
        );
    }
    assert!(parse(&scene.replace("0.11111", "NaN")).is_err());
    assert!(parse(&scene.replace("ai_post_denoiser=", "post_optix_denoiser=")).is_err());
}

#[test]
fn explicit_no_denoising_contract_rejects_active_requests() {
    use rwildfire_cpu::scene::parse_explicit_no_denoising_still;
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse_explicit_no_denoising_still(source).is_ok());
    for selector in [
        " ai_post_denoiser=\"OPTIX\"",
        " ai_post_denoiser=\"OIDN\"",
        " ai_post_denoiser=\"unknown\"",
    ] {
        let requested = source.replace(" ai_post_denoiser=\"NONE\"", selector);
        assert_ne!(source, requested);
        assert!(
            parse_explicit_no_denoising_still(&requested).is_err(),
            "{selector}"
        );
    }
    let no_selector = source.replace(" ai_post_denoiser=\"NONE\"", "");
    let plain = no_selector
        .replace(" ai_post_denoiser_only_for_cpu=\"1\"", "")
        .replace(" post_optix_denoiser_blend=\"0.11111\"", "");
    assert!(parse_explicit_no_denoising_still(&plain).is_ok());
    for companion in [
        " ai_post_denoiser_only_for_cpu=\"1\"",
        " post_optix_denoiser_blend=\"0.11111\"",
    ] {
        let invalid = no_selector.replace(companion, "");
        assert!(
            parse_explicit_no_denoising_still(&invalid).is_err(),
            "{companion}"
        );
    }
    assert!(parse_explicit_no_denoising_still(&source.replace("0.11111", "NaN")).is_err());
    let density = include_str!("../../../fixtures/zero-radius-sinepow.flame")
        .replace("de_radius=\"0\"", "de_radius=\"1\"");
    assert!(parse_explicit_no_denoising_still(&density).is_ok());
}

#[test]
fn cpu_no_denoising_choice_accepts_only_known_optix_metadata() {
    use rwildfire_cpu::scene::{parse_cpu_no_denoising_still, parse_explicit_no_denoising_still};
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    let optix = source.replace(" ai_post_denoiser=\"NONE\"", " ai_post_denoiser=\"OPTIX\"");
    assert_ne!(source, optix);

    // The ordinary and strict explicit contracts keep failing closed; only the
    // per-job CPU no-denoising choice accepts the known active request.
    assert!(parse(&optix).is_err());
    assert!(parse_explicit_no_denoising_still(&optix).is_err());
    let scene = parse_cpu_no_denoising_still(&optix).unwrap();
    let first = RenderRequest::from_scene(&scene, 64, 48, 12, PREVIEW_SEED)
        .resolve(&scene)
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(first.len(), 64 * 48 * 3);
    assert!(first.iter().any(|&channel| channel > 24));

    // The CPU-only flag is known metadata; absent, 0, and 1 are accepted.
    for flag in [
        " ai_post_denoiser_only_for_cpu=\"0\"",
        " ai_post_denoiser_only_for_cpu=\"1\"",
        "",
    ] {
        let requested = optix.replace(" ai_post_denoiser_only_for_cpu=\"1\"", flag);
        assert!(parse_cpu_no_denoising_still(&requested).is_ok(), "{flag:?}");
    }
    assert!(
        parse_cpu_no_denoising_still(&optix.replace(" post_optix_denoiser_blend=\"0.11111\"", ""))
            .is_ok(),
        "the blend is optional known metadata"
    );

    // Unknown selectors, malformed companion values, and companion settings
    // without a selector still fail closed.
    for requested in [
        optix.replace("OPTIX", "OIDN"),
        optix.replace("OPTIX", "unknown"),
        optix.replace(
            "ai_post_denoiser_only_for_cpu=\"1\"",
            "ai_post_denoiser_only_for_cpu=\"2\"",
        ),
        optix.replace(
            "ai_post_denoiser_only_for_cpu=\"1\"",
            "ai_post_denoiser_only_for_cpu=\"true\"",
        ),
        optix.replace("0.11111", "NaN"),
        optix.replace("0.11111", "inf"),
        optix.replace(" ai_post_denoiser=\"OPTIX\"", ""),
        optix.replace("post_optix_denoiser_blend=", "post_optix_denoiser_unknown="),
    ] {
        assert_ne!(requested, optix);
        assert!(
            parse_cpu_no_denoising_still(&requested).is_err(),
            "{requested}"
        );
    }

    // An explicit NONE or an omitted selector remains usable under the choice.
    assert!(parse_cpu_no_denoising_still(source).is_ok());
    assert!(parse_cpu_no_denoising_still(
        &source
            .replace(" ai_post_denoiser=\"NONE\"", "")
            .replace(" ai_post_denoiser_only_for_cpu=\"1\"", "")
            .replace(" post_optix_denoiser_blend=\"0.11111\"", "")
    )
    .is_ok());
}

#[test]
fn explicit_no_denoising_contract_accepts_java_writer_defaults_without_linux_fallbacks() {
    use rwildfire_cpu::scene::parse_explicit_no_denoising_still;
    let writer = include_str!("../../../fixtures/translation-only.flame").replacen(
        "<flame ",
        r#"<flame de_radius="1.0" ai_post_denoiser="NONE" ai_post_denoiser_only_for_cpu="1" post_optix_denoiser_blend="0.11111" filter_type="GLOBAL_SHARPENING" filter_kernel="MITCHELL_SMOOTH" filter_sharpness="4.0" filter_low_density="0.025" "#,
        1,
    );
    let scene = parse_explicit_no_denoising_still(&writer).unwrap();
    assert!(
        parse(&writer).is_err(),
        "strict loader accepted writer defaults"
    );
    let render = || {
        RenderRequest::from_scene(&scene, 320, 240, 12, PREVIEW_SEED)
            .resolve(&scene)
            .unwrap()
            .render()
            .unwrap()
    };
    let first = render();
    assert_eq!(first.len(), 320 * 240 * 3);
    assert!(first.iter().any(|&channel| channel > 24));
    assert_eq!(first, render(), "bounded preview is not deterministic");
    let gradient = include_str!("../../../fixtures/fallback-gradient-map.flame");
    assert!(parse_explicit_no_denoising_still(gradient).is_err());
}

#[test]
fn transform_color_modifiers_parse_and_reject_nonfinite() {
    let fixture = include_str!("../../../fixtures/white-level.flame");
    let baseline = parse(fixture).expect("baseline scene");
    let baseline_rgb = RenderRequest::from_scene(&baseline, 48, 36, 4, PREVIEW_SEED)
        .resolve(&baseline)
        .unwrap()
        .render()
        .unwrap();
    for key in ["mod_gamma", "mod_contrast", "mod_saturation", "mod_hue"] {
        let active = fixture.replace(&format!("{key}=\"0.0\""), &format!("{key}=\"0.5\""));
        let scene = parse(&active).expect(key);
        let rgb = RenderRequest::from_scene(&scene, 48, 36, 4, PREVIEW_SEED)
            .resolve(&scene)
            .unwrap()
            .render()
            .unwrap();
        assert_ne!(rgb, baseline_rgb, "{key} must change ordinary RGB");
    }
    for key in [
        "mod_gamma",
        "mod_gamma_speed",
        "mod_contrast",
        "mod_contrast_speed",
        "mod_saturation",
        "mod_saturation_speed",
        "mod_hue",
        "mod_hue_speed",
    ] {
        let invalid = fixture.replace(&format!("{key}=\"0.0\""), &format!("{key}=\"NaN\""));
        assert!(parse(&invalid).is_err(), "{key} NaN must fail closed");
    }
}

#[test]
fn mixer_import_accepts_supported_modes_and_enforces_guards() {
    let fixture = include_str!("../../../fixtures/adaptive-mitchell.flame");
    assert!(parse(fixture).is_ok());
    for mode in ["OFF", "BRIGHTNESS", "RGB", "FULL"] {
        let active = fixture.replace("mixer_mode=\"OFF\"", &format!("mixer_mode=\"{mode}\""));
        assert!(parse(&active).is_ok(), "{mode}");
    }
    let unknown = fixture.replace("mixer_mode=\"OFF\"", "mixer_mode=\"unknown\"");
    assert!(matches!(parse(&unknown), Err(message) if message == "unsupported mixer_mode"));
    let off_curve = fixture.replace(
        "mixer_mode=\"OFF\"",
        "mixer_mode=\"OFF\" mixer_rr_curve_enabled=\"false\"",
    );
    assert!(parse(&off_curve).is_ok());
    let parent = fixture.replace(
        "mixer_mode=\"OFF\"",
        "mixer_mode=\"BRIGHTNESS\" mixer_rr_curve_parent_curve=\"foo\"",
    );
    assert!(
        matches!(parse(&parent), Err(message) if message == "unsupported channel mixer parent_curve")
    );
    let noncanon = fixture.replace("mixer_mode=\"OFF\"", "mixer_mode='BRIGHTNESS'");
    assert!(parse(&noncanon).is_err());
    let huge_span = fixture.replace(
        "mixer_mode=\"OFF\"",
        "mixer_mode=\"BRIGHTNESS\" mixer_rr_curve_point_count=\"2\" mixer_rr_curve_x0=\"0\" mixer_rr_curve_y0=\"0\" mixer_rr_curve_x1=\"1000000\" mixer_rr_curve_y1=\"25600\"",
    );
    assert!(parse(&huge_span).is_err());
}

#[test]
fn timeline_fields_do_not_enable_animation() {
    let fixture = include_str!("../../../fixtures/perspective-alias.flame");
    for (old, value, expected) in [
        ("frame=\"47\"", "frame=\"2147483648\"", "invalid frame"),
        (
            "frame_count=\"150\"",
            "frame_count=\"1.5\"",
            "invalid frame_count",
        ),
        ("fps=\"30\"", "fps=\"NaN\"", "invalid fps"),
        (
            "frame=\"47\"",
            "frame=\"47\" camZoomCurve_enabled=\"true\"",
            "unsupported flame attribute: camZoomCurve_enabled",
        ),
        (
            "frame=\"47\"",
            "frame=\"47\" motion_blur_length=\"33\"",
            "unsupported motion blur settings",
        ),
    ] {
        assert!(
            matches!(parse(&fixture.replace(old, value)), Err(message) if message == expected),
            "{value}"
        );
    }
}

#[test]
fn motion_rejects_unproven_combinations() {
    let source = include_str!("../../../fixtures/chaos-transitions.flame");
    let motion = source.replacen("<flame ", "<flame motion_blur_length=\"2\" ", 1);
    assert!(parse(&motion).is_ok());
    let null_row = motion.replacen("chaos=\"0 1 0.4\"", "chaos=\"0 0 0\"", 1);
    let random_setup = motion.replacen("linear3D=\"1\"", "linear3D=\"1\" blur3D=\"0.1\"", 1);
    let curve = source.replacen("<flame ", r#"<flame camYawCurve_enabled="true" camYawCurve_interpolation="LINEAR" camYawCurve_point_count="2" camYawCurve_x0="0" camYawCurve_y0="0" camYawCurve_x1="2" camYawCurve_y1="15" "#, 1);
    for (xml, expected) in [
        (null_row, "motion blur with a null chaos row is unsupported"),
        (
            random_setup,
            "motion blur with random variation setup is unsupported",
        ),
        (curve, "camera curves require active motion blur"),
    ] {
        assert!(matches!(parse(&xml), Err(message) if message == expected));
    }
}

#[test]
fn post_symmetry_rejects_unsupported_modes_and_invalid_parameters() {
    let fixture = include_str!("../../../fixtures/adaptive-mitchell.flame");
    assert!(parse(fixture).is_ok());
    for mode in ["X_AXIS", "Y_AXIS"] {
        let active = fixture.replace(
            "post_symmetry_type=\"NONE\"",
            &format!("post_symmetry_type=\"{mode}\""),
        );
        assert!(parse(&active).is_ok(), "{mode} should be supported");
    }
    for mode in ["unknown", "Z_AXIS"] {
        let active = fixture.replace(
            "post_symmetry_type=\"NONE\"",
            &format!("post_symmetry_type=\"{mode}\""),
        );
        assert!(
            matches!(parse(&active), Err(message) if message == "unsupported post_symmetry_type or order"),
            "{mode}"
        );
    }
    for (from, to, key) in [
        ("order=\"5\"", "order=\"1.5\"", "post_symmetry_order"),
        (
            "rotation=\"23\"",
            "rotation=\"inf\"",
            "post_symmetry_rotation",
        ),
    ] {
        assert!(
            matches!(parse(&fixture.replace(from, to)), Err(message) if message.contains(key)),
            "{key}"
        );
    }
}

#[test]
fn legacy_sinepow_rejects_active_filter_and_density_radius() {
    let source = include_str!("../../../fixtures/zero-radius-sinepow.flame");
    assert!(parse(source).is_ok());
    for (old, new, diagnostic) in [
        (
            "filter=\"0.0\"",
            "filter=\"0.5\"",
            "unsupported filter kernel",
        ),
        (
            "de_radius=\"0\"",
            "de_radius=\"1\"",
            "active density estimation",
        ),
    ] {
        assert!(source.contains(old));
        assert!(
            matches!(parse(&source.replace(old, new)), Err(reason) if reason.contains(diagnostic))
        );
    }
}

#[test]
fn audit_density_override_does_not_relax_other_import_guards() {
    use rwildfire_cpu::scene::parse_with_density_radius_zero;
    let source = include_str!("../../../fixtures/zero-radius-sinepow.flame");
    let active = source.replace("de_radius=\"0\"", "de_radius=\"1\"");
    assert_ne!(source, active);
    assert!(matches!(parse(&active), Err(e) if e == "active density estimation is unsupported"));
    assert!(parse_with_density_radius_zero(&active).is_ok());
    for (old, new, diagnostic) in [
        ("de_radius=\"1\"", "de_radius=\"NaN\"", "de_radius"),
        ("de_curve=\"0.7\"", "de_curve=\"inf\"", "de_curve"),
        (
            "filter=\"0.0\"",
            "filter=\"0.7\"",
            "unsupported filter kernel",
        ),
    ] {
        let invalid = active.replace(old, new);
        assert_ne!(active, invalid);
        assert!(
            matches!(parse_with_density_radius_zero(&invalid), Err(e) if e.contains(diagnostic))
        );
    }
}

#[test]
fn active_adaptive_filter_indicator_is_rejected() {
    let fixture = include_str!("../../../fixtures/adaptive-mitchell.flame");
    let active = fixture.replace("filter_indicator=\"0\"", "filter_indicator=\"1\"");
    assert!(
        matches!(parse(&active), Err(message) if message == "unsupported non-default filter_indicator")
    );
}

#[test]
fn neutral_fields_load_and_report_specific_unsupported_values() {
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    assert!(parse(source).is_ok());
    for (old, new, expected) in [
        (
            r#"smooth_gradient="0""#,
            r#"smooth_gradient="true""#,
            "expected smooth_gradient 0 or 1",
        ),
        (
            r#"estimator_enabled="0""#,
            r#"estimator_enabled="1""#,
            "unsupported non-default estimator_enabled",
        ),
    ] {
        assert_eq!(
            parse(&source.replace(old, new)).err().as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn saturation_accepts_finite_nondefault_values_and_rejects_nonfinite_values() {
    let source = include_str!("../../../fixtures/neutral-fields.flame");
    let with_saturation =
        |value: &str| source.replace(r#"saturation="1.0""#, &format!(r#"saturation="{value}""#));
    assert_eq!(parse(&with_saturation("0.5")).unwrap().saturation, 0.5);
    for (input, expected) in [
        ("NaN", "invalid saturation: NaN"),
        ("inf", "invalid saturation: inf"),
    ] {
        assert_eq!(
            parse(&with_saturation(input)).err().as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn unsupported_variation_is_not_silently_discarded() {
    let modified = support::flame(false).replacen("linear3D=", "swirl3D=", 1);
    let Err(error) = parse(&modified) else {
        panic!("unsupported variation was accepted");
    };
    assert!(error.contains("swirl3D"), "{error}");
}

#[test]
fn mitchell_smooth_three_quarters_requires_fixed_sharpening() {
    let source = include_str!("../../../fixtures/legacy-mitchell-smooth.flame");
    assert!(parse(source).is_ok());
    assert!(parse(&source.replace(" filter_type=\"GLOBAL_SHARPENING\"", "")).is_ok());
    for (old, new, diagnostic) in [
        (
            "MITCHELL_SMOOTH\" filter_type=\"GLOBAL_SHARPENING",
            "MITCHELL_SINEPOW\" filter_type=\"ADAPTIVE",
            "unsupported radius",
        ),
        (
            " filter_kernel=\"MITCHELL_SMOOTH\"",
            "",
            "unsupported filter kernel",
        ),
        (
            "GLOBAL_SHARPENING",
            "GLOBAL_SMOOTHING",
            "unsupported filter kernel",
        ),
        (
            "filter=\"0.75\"",
            "filter=\"0.5\"",
            "unsupported filter kernel",
        ),
        (
            "filter_sharpness=\"2.75\"",
            "filter_sharpness=\"NaN\"",
            "filter_sharpness",
        ),
    ] {
        let invalid = source.replace(old, new);
        assert_ne!(source, invalid);
        assert!(
            matches!(parse(&invalid), Err(e) if e.contains(diagnostic)),
            "{new}: {diagnostic}"
        );
    }
    let mut adaptive = parse(include_str!("../../../fixtures/adaptive-mitchell.flame")).unwrap();
    adaptive.filter_radius = 0.75;
    assert!(
        matches!(RenderRequest::from_scene(&adaptive, 160, 120, 20, PREVIEW_SEED).resolve(&adaptive), Err(e) if e.contains("unsupported radius"))
    );
}

#[test]
fn legacy_kernel_requires_an_explicit_radius_and_fixed_mode() {
    let source = include_str!("../../../fixtures/zero-radius-gaussian.flame");
    for modified in [
        source.replace("GAUSSIAN", "UNKNOWN"),
        source.replace(" filter=\"0.0\"", ""),
        source.replace("GLOBAL_SMOOTHING", "ADAPTIVE"),
    ] {
        let Err(error) = parse(&modified) else {
            panic!("unsupported reconstruction settings were accepted");
        };
        assert!(error.contains("unsupported filter kernel"), "{error}");
    }
}

#[test]
fn spherical_variation_changes_a_deterministic_preview() {
    let run = |spherical| render(&parse(&support::flame(spherical)).unwrap(), 80, 60, 16).unwrap();
    let linear = run(false);
    let spherical = run(true);
    for image in [&linear, &spherical] {
        assert_eq!(image.len(), 80 * 60 * 3);
        assert!(
            image
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|p| p.iter().any(|&c| c > 24))
                .count()
                > 80
        );
    }
    assert_eq!(spherical, run(true));
    assert_ne!(linear, spherical);
}

#[test]
fn resolved_still_reports_padding_and_starts_a_fresh_job_per_render() {
    let mut scene = parse(&support::flame(true)).unwrap();
    scene.filter_radius = 1.0;
    let request = RenderRequest::new(80, 60, 16, PREVIEW_SEED);
    let still = request.resolve(&scene).unwrap();
    let settings = still.settings();
    assert_eq!(settings.request, request);
    assert_eq!(
        (
            settings.raster_width,
            settings.raster_height,
            settings.border
        ),
        (84, 64, 2)
    );
    assert_eq!(settings.sample_budget, 86_016);
    assert_eq!(settings.pixels_per_unit, 24.0);
    assert_eq!(settings.filter_radius, 1.0);
    let first = still.render().unwrap();
    let other = RenderRequest::new(80, 60, 16, 42)
        .resolve(&scene)
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(first.len(), 80 * 60 * 3);
    assert_ne!(first, other, "the render job must honor the supplied seed");
    assert_eq!(first, still.render().unwrap());
}

#[test]
fn resolution_rejects_oversized_jobs_before_rendering() {
    let scene = parse(&support::flame(false)).unwrap();
    for request in [
        RenderRequest::new(0, 60, 16, PREVIEW_SEED),
        RenderRequest::new(80, 60, 0, PREVIEW_SEED),
        RenderRequest::new(932, 662, 500, PREVIEW_SEED),
        RenderRequest::new(80, 60, usize::MAX, PREVIEW_SEED),
    ] {
        assert!(request.resolve(&scene).is_err(), "accepted {request:?}");
    }
}

#[test]
fn dragon_rejects_mixed_normal_variations_and_invalid_parameters() {
    let source = include_str!("../../../fixtures/mobius-dragon.flame");
    let field = "mobius_dragon_3D=\"0.65\"";
    assert!(parse(source).is_ok());
    assert_eq!(source.matches(field).count(), 1);
    for (replacement, reason) in [
        ("", "parameters require"),
        (
            "mobius_dragon_3D=\"0.65\" linear3D=\"0.25\"",
            "sole ordinary variation",
        ),
        (
            "mobius_dragon_3D=\"0.65\" mobius_dragon_3D_x_add=\"NaN\"",
            "mobius_dragon_3D_x_add",
        ),
    ] {
        assert!(matches!(parse(&source.replace(field, replacement)), Err(e) if e.contains(reason)));
    }
}

#[test]
fn separation_parameters_reject_orphans_and_nonfinite_values() {
    let source = include_str!("../../../fixtures/ordered-variations.flame");
    let amount = " separation=\"0.065\"";
    assert_eq!(source.matches(amount).count(), 1);
    assert!(
        matches!(parse(&source.replace(amount, "")), Err(e) if e.contains("separation parameters require"))
    );
    let param = "separation_xinside=\"-0.13\"";
    assert_eq!(source.matches(param).count(), 1);
    assert!(
        matches!(parse(&source.replace(param, "separation_xinside=\"NaN\"")), Err(e) if e.contains("separation_xinside"))
    );
}

#[test]
fn final_chaos_rows_require_one_finite_nonnegative_multiplier_per_xform() {
    let source = include_str!("../../../fixtures/final-chain.flame");
    let field = "chaos=\"0.15 0 2\"";
    assert_eq!(source.matches(field).count(), 1);
    assert!(parse(source).is_ok());
    for row in ["1 1", "1 1 1 1", "1 NaN 1", "1 -0.5 1", ""] {
        let xml = source.replace(field, &format!("chaos=\"{row}\""));
        assert!(
            matches!(parse(&xml), Err(e) if e.contains("chaos")),
            "accepted final chaos {row:?}"
        );
    }
}

#[test]
fn invalid_chaos_rows_are_rejected_by_the_loader() {
    let fixture = include_str!("../../../fixtures/chaos-transitions.flame");
    for (row, expected) in [
        ("0 1", "one nonnegative multiplier per xform"),
        ("-1 1 0.4", "one nonnegative multiplier per xform"),
        ("0 1e308 1e308", "nonfinite weight"),
    ] {
        let xml = fixture.replacen("chaos=\"0 1 0.4\"", &format!("chaos=\"{row}\""), 1);
        let Err(error) = parse(&xml) else {
            panic!("accepted chaos row {row}");
        };
        assert!(error.contains(expected), "{row}: {error}");
    }
}

#[test]
fn layered_editor_curve_metadata_requires_explicit_disabled_flag() {
    let fixture = include_str!("../../../fixtures/layer-rounds.flame");
    let insert = |attrs: &str| fixture.replacen("<layer ", &format!("<layer {attrs} "), 1);
    let disabled = r#"gradientEditorHueCurve_enabled="false" gradientEditorHueCurve_point_count="1" gradientEditorHueCurve_x0="0" gradientEditorHueCurve_y0="87.5""#;
    assert!(parse(&insert(disabled)).is_ok());
    for (attrs, expected) in [
        (
            disabled.replace("false", "true"),
            "unsupported enabled gradient editor curve",
        ),
        (
            disabled.replacen(r#"gradientEditorHueCurve_enabled="false" "#, "", 1),
            "missing disabled flag",
        ),
        (disabled.replace("y0", "z0"), "unsupported layer attribute"),
        (
            disabled.replace("y0", "y1"),
            "invalid gradientEditorHueCurve_y1",
        ),
    ] {
        assert!(
            matches!(parse(&insert(&attrs)), Err(e) if e.contains(expected)),
            "{attrs}"
        );
    }
}

#[test]
fn batch_variations_reject_orphans_and_flatten_priority_override() {
    let source = include_str!("../../../fixtures/preserve-z.flame");
    for (field, replacement, expected) in [
        ("waves2=\"0.11\"", "", "waves2 parameters require"),
        ("mobius=\"0.015\"", "", "mobius parameters require"),
        (
            "flatten_fx_priority=\"1\"",
            "flatten_fx_priority=\"0\"",
            "unsupported flatten priority override",
        ),
    ] {
        assert_eq!(source.matches(field).count(), 1);
        assert!(
            matches!(parse(&source.replace(field, replacement)), Err(e) if e.contains(expected))
        );
    }
}

#[test]
fn post_stages_reject_orphan_parameters_and_priority_overrides() {
    let source = include_str!("../../../fixtures/post-stages.flame");
    for (field, replacement, expected) in [
        (
            r#"post_circlecrop="0.94""#,
            "",
            "post_circlecrop parameters require",
        ),
        (
            r#"post_point_crop="0.09""#,
            "",
            "post_point_crop parameters require",
        ),
        (
            r#"post_mirror_wf="1""#,
            "",
            "post_mirror_wf parameters require",
        ),
        (
            r#"post_spherical="0.18""#,
            r#"post_spherical_fx_priority="1""#,
            "requires a supported post_spherical variation",
        ),
        (
            r#"post_spherical="0.18""#,
            r#"post_spherical="0.18" post_spherical_fx_priority="0""#,
            "unsupported post_spherical priority override",
        ),
    ] {
        assert_eq!(source.matches(field).count(), 1);
        assert!(
            matches!(parse(&source.replace(field, replacement)), Err(e) if e.contains(expected))
        );
    }
    let native = source.replace(
        r#"post_spherical="0.18""#,
        r#"post_spherical="0.18" post_spherical_fx_priority="1""#,
    );
    assert!(parse(&native).is_ok());
}

#[test]
fn w_requires_deterministic_parameters() {
    let source = include_str!("../../../fixtures/w-boundary.flame");
    assert!(parse(source).is_ok());
    for (field, expected) in [
        (r#"w_angle="0.72""#, "random Java defaults"),
        (r#"w_hypergon="0.31""#, "random Java defaults"),
        (r#"w="0.84""#, "w parameters require"),
    ] {
        assert_eq!(source.matches(field).count(), 1);
        assert!(matches!(parse(&source.replace(field, "")), Err(e) if e.contains(expected)));
    }
}

#[test]
fn layered_resolution_reports_full_rounds() {
    let scene = parse(include_str!("../../../fixtures/layer-rounds.flame")).unwrap();
    let still = RenderRequest::new(160, 120, 20, PREVIEW_SEED)
        .resolve(&scene)
        .unwrap();
    assert_eq!(still.settings().sample_budget, 406_722);
}

#[test]
fn ordinary_scene_still_rejects_oversample_above_three() {
    let source = include_str!("../../../fixtures/translation-only.flame");
    assert_eq!(source.matches(r#"oversample="3""#).count(), 1);
    assert_eq!(
        parse(&source.replace(r#"oversample="3""#, r#"oversample="4""#))
            .err()
            .as_deref(),
        Some("oversample must be in 1..=3")
    );
    let mut scene = parse(source).unwrap();
    scene.oversample = 4;
    assert_eq!(
        RenderRequest::new(160, 120, 20, PREVIEW_SEED)
            .resolve(&scene)
            .err()
            .as_deref(),
        Some("oversample must be in 1..=3")
    );
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[test]
fn solid_ao_checks_cancellation_during_oversampled_pass() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let source = include_str!("../../../fixtures/solid-waves22.flame")
        .replace(r#" sld_render_shadow_type="FAST""#, "")
        .replace(
            r#"oversample="1" filter="1.0""#,
            r#"oversample="3" filter="1.0" filter_kernel="MITCHELL" sld_render_ao_blur_radius="10""#,
        );
    // Count how many times cancellation is checked during orbit sampling with AO disabled,
    // then cancel just after orbit sampling completes so cancellation fires inside AO.
    let no_ao = source.replace(
        r#"sld_render_ao_enabled="1""#,
        r#"sld_render_ao_enabled="0""#,
    );
    let baseline_checks = AtomicUsize::new(0);
    rwildfire_cpu::render_solid_preview_no_denoising(&no_ao, false, || {
        baseline_checks.fetch_add(1, Ordering::Relaxed);
        false
    })
    .unwrap();
    let orbit_checks = baseline_checks.load(Ordering::Relaxed);
    assert!(orbit_checks > 2);

    let ao_checks = AtomicUsize::new(0);
    let err = rwildfire_cpu::render_solid_preview_no_denoising(&source, false, || {
        // Flip true mid-AO: after orbit checks + 5 AO row checks.
        ao_checks.fetch_add(1, Ordering::Relaxed) >= orbit_checks + 5
    })
    .unwrap_err();
    assert_eq!(err, "render cancelled");
    let total_checks = ao_checks.load(Ordering::Relaxed);
    assert!(
        total_checks >= orbit_checks + 5 && total_checks < orbit_checks + 64,
        "expected cancellation inside AO rows; got {total_checks} vs orbit {orbit_checks}"
    );
}
