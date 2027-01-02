// SPDX-License-Identifier: GPL-3.0-or-later
//! Specification-based property tests for public `rwildfire-cpu` contracts.

use proptest::prelude::*;
use rwildfire_cpu::{scene, RenderRequest, PREVIEW_SEED};

const ORDINARY_BASE: &str = include_str!("../../../fixtures/translation-only.flame");
const SOLID_BASE: &str = include_str!("../../../fixtures/solid-waves22.flame");

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn ordinary_oversample_bounds_accept_one_to_three_and_reject_outside(
        good_os in 1usize..=3usize,
        bad_os in prop_oneof![Just(0usize), Just(4usize), 4usize..=32usize],
    ) {
        let ok = ORDINARY_BASE.replacen("oversample=\"3\"", &format!("oversample=\"{good_os}\""), 1);
        prop_assert!(scene::parse(&ok).is_ok());
        prop_assert!(scene::parse_linux_corpus_still(&ok).is_ok());
        prop_assert!(scene::parse_explicit_no_denoising_still(&ok).is_ok());
        prop_assert!(scene::parse_cpu_no_denoising_still(&ok).is_ok());

        let xml = ORDINARY_BASE.replacen("oversample=\"3\"", &format!("oversample=\"{bad_os}\""), 1);
        prop_assert!(scene::parse(&xml).is_err());
        prop_assert!(scene::parse_linux_corpus_still(&xml).is_err());
        prop_assert!(scene::parse_explicit_no_denoising_still(&xml).is_err());
        prop_assert!(scene::parse_cpu_no_denoising_still(&xml).is_err());
    }

    #[test]
    fn ordinary_parsers_accept_extrude_and_reject_bad_priority(
        amount in (-100i32..=100i32).prop_filter("nonzero", |&n| n != 0).prop_map(|n| f64::from(n) / 16.0),
    ) {
        let with_extrude = ORDINARY_BASE.replacen(
            "linear3D=\"0.75\"",
            &format!("linear3D=\"0.75\" extrude=\"{amount}\""),
            1,
        );
        prop_assert!(scene::parse(&with_extrude).is_ok());
        prop_assert!(scene::parse_explicit_no_denoising_still(&with_extrude).is_ok());
        #[cfg(target_os = "linux")]
        prop_assert!(scene::parse_linux_corpus_still(&with_extrude).is_ok());
        let bad_prio = with_extrude.replacen(
            &format!("extrude=\"{amount}\""),
            &format!("extrude=\"{amount}\" extrude_fx_priority=\"2\""),
            1,
        );
        let err = scene::parse(&bad_prio).err().unwrap();
        prop_assert!(err.contains("priority override"), "{err}");
        prop_assert!(scene::parse_explicit_no_denoising_still(&bad_prio).is_err());
        #[cfg(target_os = "linux")]
        prop_assert!(scene::parse_linux_corpus_still(&bad_prio).is_err());
    }

    #[test]
    fn explicit_no_denoising_rejects_unknown_and_near_miss_denoiser_names(
        bad_name in prop_oneof![
            Just("optix".to_owned()),
            Just("OPTIX ".to_owned()),
            Just(" NONE".to_owned()),
            Just("OIDN".to_owned()),
            "[A-Z]{2,12}".prop_filter("not NONE or OPTIX", |s| s != "NONE" && s != "OPTIX"),
        ],
    ) {
        let xml = ORDINARY_BASE.replacen("<flame ", &format!("<flame ai_post_denoiser=\"{bad_name}\" "), 1);
        prop_assert!(scene::parse_explicit_no_denoising_still(&xml).is_err());
        prop_assert!(scene::parse_cpu_no_denoising_still(&xml).is_err());
    }

    #[test]
    fn render_request_accepts_positive_dimensions_and_rejects_zeroes(
        good in 1usize..=64usize,
    ) {
        let scene = scene::parse(ORDINARY_BASE).unwrap();
        prop_assert!(RenderRequest::from_scene(&scene, good, good, 10, PREVIEW_SEED).resolve(&scene).is_ok());
        prop_assert!(RenderRequest::from_scene(&scene, 0, good, 10, PREVIEW_SEED).resolve(&scene).is_err());
        prop_assert!(RenderRequest::from_scene(&scene, good, 0, 10, PREVIEW_SEED).resolve(&scene).is_err());
        prop_assert!(RenderRequest::from_scene(&scene, good, good, 0, PREVIEW_SEED).resolve(&scene).is_err());
    }
}

#[test]
fn ordinary_parsers_reject_solid_fixture() {
    assert!(scene::parse(SOLID_BASE).is_err());
    assert!(scene::parse_explicit_no_denoising_still(SOLID_BASE).is_err());
}
