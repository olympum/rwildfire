// SPDX-License-Identifier: GPL-3.0-or-later
use crate::document::{Drag, OpenDocument};
use crate::preview::{self, Snapshot};
use rwildfire_flame_document::{FlameDocument, TransformId};
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const ORDINARY: &str = include_str!("../../../fixtures/translation-only.flame");
#[cfg(any(
    all(target_os = "linux", target_arch = "x86_64"),
    target_os = "windows"
))]
const SOLID: &str = include_str!("../../../fixtures/solid-waves22.flame");

#[test]
fn one_drag_edits_only_translation_tokens_and_one_undo_restores_the_source() {
    let source = "<?xml version='1.0'?>\r\n<flame custom='keep &amp; preserve'>\r\n  <!-- untouched -->\r\n  <xform coefs='1  0 0  1  0.125  -0.5' new_variation='0.5' />\r\n  <unknown-element arbitrary='yes' />\r\n</flame>\r\n";
    let expected = source.replace("0.125  -0.5", "0.375  -0.75");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.flame");
    fs::write(&path, source).unwrap();
    let mut file = OpenDocument::open(path.clone()).unwrap();
    let mut drag = Drag::new(
        TransformId::ordinary(0),
        [0.125, -0.5],
        [30., 80.],
        0.015625,
    );
    assert!(drag.move_to([55., 87.]));
    assert!(drag.move_to([46., 96.]));
    assert_eq!(drag.preview(&file.document).unwrap().xml(), expected);
    assert_eq!(
        file.document.xml(),
        source,
        "draft wrote into the authoritative document"
    );
    assert!(drag.apply(&mut file.document).unwrap());
    assert!(file.dirty());
    let copy = dir.path().join("copy.flame");
    file.save_copy(&copy).unwrap();
    assert!(!file.dirty());
    assert_eq!(fs::read_to_string(copy).unwrap(), expected);
    assert_eq!(fs::read_to_string(path).unwrap(), source);
    assert!(file.document.undo());
    assert_eq!(file.document.xml(), source);
    assert!(!file.document.can_undo());
    assert!(file.dirty(), "undo differs from the last saved copy");
}

#[test]
fn save_copy_never_overwrites_same_path_or_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.flame");
    let existing = dir.path().join("existing.flame");
    fs::write(&source, ORDINARY).unwrap();
    fs::write(&existing, b"unrelated").unwrap();
    let mut file = OpenDocument::open(source.clone()).unwrap();
    assert!(file
        .document
        .translate(TransformId::ordinary(0), 0.5, 0.)
        .unwrap());
    for path in [&source, &existing] {
        assert_eq!(
            file.save_copy(path).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert!(file.dirty(), "failed write cleared the dirty marker");
    }
    assert_eq!(fs::read_to_string(source).unwrap(), ORDINARY);
    assert_eq!(fs::read(&existing).unwrap(), b"unrelated");

    // A symlink is another existing destination and must stay untouched.
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias.flame");
        std::os::unix::fs::symlink(&existing, &alias).unwrap();
        assert_eq!(
            file.save_copy(&alias).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert!(file.dirty(), "failed write cleared the dirty marker");
        assert!(alias.is_symlink());
        assert_eq!(fs::read(&existing).unwrap(), b"unrelated");
    }
}

#[test]
fn per_job_cpu_no_denoising_choice_accepts_optix_without_rewriting() {
    let xml = ORDINARY.replacen(
        "<flame ",
        r#"<flame de_radius="1.0" ai_post_denoiser="OPTIX" ai_post_denoiser_only_for_cpu="1" post_optix_denoiser_blend="0.11111" filter_type="GLOBAL_SHARPENING" filter_kernel="MITCHELL_SMOOTH" filter_sharpness="4.0" filter_low_density="0.025" "#,
        1,
    );
    assert_ne!(ORDINARY, xml);
    let document = FlameDocument::open(&xml).unwrap();
    let path = Path::new("demo.flame");
    assert!(
        !Snapshot::new(&document, path).cpu_no_denoising(),
        "the CPU no-denoising choice must be explicit"
    );

    let frame = preview::render(
        Snapshot::new(&document, path).with_cpu_no_denoising(true),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(frame.size, [320, 240]);
    assert_eq!(frame.rgb.len(), 320 * 240 * 3);
    assert!(frame.rgb.iter().any(|&channel| channel > 24));
    assert_eq!(
        document.xml(),
        xml.as_str(),
        "accepted OPTIX metadata rewrote the document"
    );

    // An unknown active selector still fails closed under the choice.
    let unknown = xml.replace("ai_post_denoiser=\"OPTIX\"", "ai_post_denoiser=\"unknown\"");
    let document = FlameDocument::open(&unknown).unwrap();
    let before = document.xml().to_owned();
    let error = match preview::render(
        Snapshot::new(&document, path).with_cpu_no_denoising(true),
        &AtomicBool::new(false),
    ) {
        Ok(_) => panic!("CPU no-denoising choice accepted an unknown denoiser"),
        Err(error) => error,
    };
    assert!(error.contains("unsupported ai_post_denoiser"), "{error}");
    assert_eq!(
        document.xml(),
        before.as_str(),
        "failed preview rewrote the raw XML"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn ordinary_and_solid_previews_use_the_edited_snapshot() {
    for (xml, dimensions) in [
        (ORDINARY, [320, 240]),
        #[cfg(target_arch = "x86_64")]
        (SOLID, [160, 120]),
    ] {
        let path = Path::new("demo.flame");
        let cancel = AtomicBool::new(false);
        let mut document = FlameDocument::open(xml).unwrap();
        let original = Snapshot::new(&document, path);
        assert!(document
            .translate(TransformId::ordinary(0), 0.5, 0.375)
            .unwrap());
        let edited = preview::render(Snapshot::new(&document, path), &cancel).unwrap();
        let original = preview::render(original, &cancel).unwrap();
        assert_eq!(original.size, dimensions);
        assert_eq!(original.rgb.len(), dimensions[0] * dimensions[1] * 3);
        assert_eq!(edited.rgb.len(), original.rgb.len());
        let changed = original
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .zip(edited.rgb.as_chunks::<3>().0)
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 100,
            "edited preview did not visibly change: {dimensions:?}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_preview_accepts_java_writer_filter_defaults_not_other_thresholds() {
    let attributed = ORDINARY.replacen(
        r#"filter="0.0""#,
        r#"filter="0.0" filter_kernel="MITCHELL_SMOOTH" filter_type="GLOBAL_SHARPENING" filter_sharpness="4.0" filter_low_density="0.025""#,
        1,
    );
    let non_default = attributed.replace(r#"filter_sharpness="4.0""#, r#"filter_sharpness="4.5""#);
    assert!(rwildfire_cpu::scene::parse_linux_corpus_still(&attributed).is_ok());
    assert!(rwildfire_cpu::scene::parse_linux_corpus_still(&non_default).is_err());
    assert!(rwildfire_cpu::scene::parse(&attributed).is_err());
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[test]
fn solid_cpu_backend_can_stop_during_sampling() {
    let seen = Cell::new(0);
    let cancel_during_work = || {
        seen.set(seen.get() + 1);
        seen.get() >= 16
    };
    #[cfg(target_os = "linux")]
    let result = rwildfire_cpu::render_solid_preview(SOLID, cancel_during_work);
    #[cfg(target_os = "windows")]
    let result = rwildfire_cpu::render_solid_preview_no_denoising(SOLID, false, cancel_during_work);
    assert_eq!(result.unwrap_err(), "render cancelled");
}

#[cfg(target_os = "windows")]
fn run_windows_preview_with_choice(
    xml: &str,
    cpu_no_denoising: bool,
) -> (FlameDocument, Result<preview::Frame, String>) {
    let document = FlameDocument::open(xml).unwrap();
    let result = preview::render(
        Snapshot::new(&document, Path::new("demo.flame")).with_cpu_no_denoising(cpu_no_denoising),
        &AtomicBool::new(false),
    );
    (document, result)
}

#[cfg(target_os = "windows")]
fn run_windows_preview(xml: &str) -> (FlameDocument, Result<preview::Frame, String>) {
    run_windows_preview_with_choice(xml, false)
}

/// Native Windows runtime evidence for the bounded ordinary CPU path. The
/// input is a public, repository-authored synthetic flame, and the test runs
/// only on a Windows host; it does not compare pixels with Java or Linux.
#[cfg(target_os = "windows")]
#[test]
fn windows_ordinary_preview_renders_a_bounded_no_denoising_frame() {
    // Match the pinned Java writer's ordinary metadata: an explicit NONE
    // denoiser with companions, nonzero density radius, and default filter
    // thresholds. The explicit no-denoising contract accepts this unchanged.
    let java_writer = ORDINARY.replacen(
        "<flame ",
        r#"<flame de_radius="1.0" ai_post_denoiser="NONE" ai_post_denoiser_only_for_cpu="1" post_optix_denoiser_blend="0.11111" filter_type="GLOBAL_SHARPENING" filter_kernel="MITCHELL_SMOOTH" filter_sharpness="4.0" filter_low_density="0.025" "#,
        1,
    );
    assert_ne!(ORDINARY, java_writer);
    let (document, first) = run_windows_preview(&java_writer);
    let first = first.unwrap();
    assert_eq!(first.size, [320, 240]);
    assert_eq!(first.rgb.len(), 320 * 240 * 3);
    assert!(first.rgb.iter().any(|&channel| channel > 24));
    let (_, second) = run_windows_preview(&java_writer);
    assert_eq!(
        second.unwrap().rgb,
        first.rgb,
        "Windows ordinary preview is not deterministic"
    );
    assert_eq!(
        document.xml(),
        java_writer.as_str(),
        "preview rewrote the raw XML"
    );

    // Active denoising is rejected, never silently resolved to NONE.
    let active = ORDINARY.replacen("<flame ", r#"<flame ai_post_denoiser="OPTIX" "#, 1);
    let (document, result) = run_windows_preview(&active);
    let before = document.xml().to_owned();
    let error = match result {
        Ok(_) => panic!("Windows preview accepted active denoising"),
        Err(error) => error,
    };
    assert!(error.contains("unsupported ai_post_denoiser"), "{error}");
    assert_eq!(
        document.xml(),
        before.as_str(),
        "failed preview rewrote the raw XML"
    );

    // The explicit per-job choice accepts the same known OPTIX request and
    // still leaves the document bytes untouched.
    let (document, result) = run_windows_preview_with_choice(&active, true);
    let frame = result.unwrap();
    assert_eq!(frame.size, [320, 240]);
    assert_eq!(
        document.xml(),
        active.as_str(),
        "accepted OPTIX metadata rewrote the document"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_preview_refuses_external_backdrops() {
    let input = include_str!("../../../fixtures/image-backdrop.flame");
    let (_, result) = run_windows_preview(input);
    assert!(result.is_err_and(|error| error.contains("does not open external background images")));
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[test]
fn windows_solid_preview_renders_bounded_no_denoising_frame() {
    assert!(preview::Mode::Ordinary.supported());
    assert!(preview::Mode::ExperimentalSolid.supported());
    let (document, first) = run_windows_preview(SOLID);
    let first = first.unwrap();
    assert_eq!(first.size, [160, 120]);
    assert_eq!(first.rgb.len(), 160 * 120 * 3);
    assert!(first.rgb.iter().any(|&channel| channel > 24));
    let (_, second) = run_windows_preview(SOLID);
    assert_eq!(
        second.unwrap().rgb,
        first.rgb,
        "Windows solid preview is not deterministic"
    );
    assert_eq!(document.xml(), SOLID, "solid preview rewrote the raw XML");

    let active_optix = SOLID.replacen("<flame ", r#"<flame ai_post_denoiser="OPTIX" "#, 1);
    let (document, result) = run_windows_preview(&active_optix);
    let error = match result {
        Ok(_) => panic!("Windows solid preview accepted active denoising by default"),
        Err(error) => error,
    };
    assert!(error.contains("unsupported ai_post_denoiser"), "{error}");
    assert_eq!(document.xml(), active_optix.as_str());

    let (document, result) = run_windows_preview_with_choice(&active_optix, true);
    let optix_frame = result.unwrap();
    assert_eq!(optix_frame.size, [160, 120]);
    assert_eq!(optix_frame.rgb, first.rgb);
    assert_eq!(document.xml(), active_optix.as_str());

    let active_oidn = SOLID.replacen("<flame ", r#"<flame ai_post_denoiser="OIDN" "#, 1);
    assert!(run_windows_preview_with_choice(&active_oidn, true)
        .1
        .is_err());

    let unknown_denoiser = SOLID.replacen("<flame ", r#"<flame ai_post_denoiser="UNKNOWN" "#, 1);
    assert!(run_windows_preview_with_choice(&unknown_denoiser, true)
        .1
        .is_err());

    let backdrop = SOLID.replacen("<flame ", r#"<flame background_image="backdrop.png" "#, 1);
    let backdrop_err = match run_windows_preview(&backdrop).1 {
        Ok(_) => panic!("Windows solid preview accepted an external backdrop"),
        Err(error) => error,
    };
    assert!(
        backdrop_err.contains("does not open external background images"),
        "{backdrop_err}"
    );

    let gradient_map = SOLID.replacen(
        "<flame ",
        r#"<flame gradient_map="C:\missing\gradient.png" "#,
        1,
    );
    assert!(run_windows_preview(&gradient_map).1.is_err());

    let smooth = SOLID.replacen(
        r#"sld_render_shadow_type="FAST""#,
        r#"sld_render_shadow_type="SMOOTH""#,
        1,
    );
    assert!(run_windows_preview(&smooth).1.is_ok());

    let bogus = SOLID.replacen(
        r#"sld_render_shadow_type="FAST""#,
        r#"sld_render_shadow_type="BOGUS""#,
        1,
    );
    assert!(run_windows_preview(&bogus).1.is_err());
}

mod proptest_specs {
    use super::*;
    use proptest::prelude::*;

    fn config() -> ProptestConfig {
        ProptestConfig {
            cases: 48,
            failure_persistence: None,
            ..ProptestConfig::default()
        }
    }

    fn small_coord() -> impl Strategy<Value = f64> {
        (-256i32..=256i32).prop_map(|n| f64::from(n) / 16.0)
    }

    fn pointer_coord() -> impl Strategy<Value = f32> {
        (-256i16..=256i16).prop_map(|n| f32::from(n) / 2.0)
    }

    proptest! {
        #![proptest_config(config())]

        #[test]
        fn drag_stages_relative_to_origin_without_mutating_authoritative_document(
            init_x in small_coord(),
            init_y in small_coord(),
            start_x in pointer_coord(),
            start_y in pointer_coord(),
            moves in proptest::collection::vec((pointer_coord(), pointer_coord()), 1..=8),
            return_to_origin in any::<bool>(),
        ) {
            let xml = format!(
                "<flame><xform coefs=\"1 0 0 1 {init_x} {init_y}\" linear3D=\"1\" /></flame>"
            );
            let mut doc = FlameDocument::open(&xml).unwrap();
            let id = TransformId::ordinary(0);
            let scale = 0.0625;
            let mut drag = Drag::new(id, [init_x, init_y], [start_x, start_y], scale);
            let mut expected = [init_x, init_y];

            // Include a repeated pointer position and optional return-to-origin to test no-op semantics.
            let mut sequence = moves;
            if let Some(&last) = sequence.last() {
                sequence.push(last);
            }
            if return_to_origin {
                sequence.push((start_x, start_y));
            }

            for (px, py) in sequence {
                let next = [
                    init_x + f64::from(px - start_x) * scale,
                    init_y - f64::from(py - start_y) * scale,
                ];
                let moved = drag.move_to([px, py]);
                prop_assert_eq!(moved, next != expected);
                expected = next;
                prop_assert_eq!(drag.target, expected);
                // Previewing must never mutate the authoritative document.
                let draft = drag.preview(&doc).unwrap();
                prop_assert_eq!(draft.transform(id).unwrap().translation(), Some(expected));
                prop_assert_eq!(doc.xml(), xml.as_str());
            }

            // Non-finite pointer moves leave drag state unchanged.
            prop_assert!(!drag.move_to([f32::NAN, start_y]));
            prop_assert!(!drag.move_to([start_x, f32::INFINITY]));
            prop_assert_eq!(drag.target, expected);

            // Applying once commits the staged translation and one undo restores it.
            let applied = drag.apply(&mut doc).unwrap();
            prop_assert_eq!(applied, expected != [init_x, init_y]);
            prop_assert_eq!(doc.transform(id).unwrap().translation(), Some(expected));
            if applied {
                prop_assert!(doc.undo());
                prop_assert_eq!(doc.xml(), xml.as_str());
            } else {
                prop_assert_eq!(doc.xml(), xml.as_str());
            }
        }
    }

    #[test]
    fn open_document_rejects_directories_and_oversized_xml_and_tracks_dirty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(OpenDocument::open(dir.path().to_path_buf()).is_err());

        // Exact 16 MiB cap: exact 16 MiB opens cleanly; 16 MiB + 1 byte is rejected before XML parsing.
        let exact_path = dir.path().join("exact.flame");
        let shell = "<flame></flame>";
        let mut exact = String::with_capacity(16 * 1024 * 1024);
        exact.push_str("<flame>");
        exact.push_str(&" ".repeat(16 * 1024 * 1024 - shell.len()));
        exact.push_str("</flame>");
        assert_eq!(exact.len(), 16 * 1024 * 1024);
        fs::write(&exact_path, &exact).unwrap();
        assert!(OpenDocument::open(exact_path).is_ok());

        let huge_path = dir.path().join("huge.flame");
        exact.push(' ');
        assert_eq!(exact.len(), 16 * 1024 * 1024 + 1);
        fs::write(&huge_path, &exact).unwrap();
        let err = OpenDocument::open(huge_path).err().unwrap();
        assert!(err.contains("16 MiB"), "{err}");

        // Valid size just below cap opens cleanly and tracks dirty state.
        let ok_path = dir.path().join("ok.flame");
        fs::write(&ok_path, ORDINARY).unwrap();
        let mut open = OpenDocument::open(ok_path).unwrap();
        assert!(!open.dirty());
        assert!(open
            .document
            .translate(TransformId::ordinary(0), 0.25, 0.0)
            .unwrap());
        assert!(open.dirty());
        let copy = dir.path().join("saved.flame");
        open.save_copy(&copy).unwrap();
        assert!(!open.dirty());
    }
}
