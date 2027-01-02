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
    let bad_kernel = attributed.replace(
        r#"filter_kernel="MITCHELL_SMOOTH""#,
        r#"filter_kernel="LANCZOS""#,
    );
    let bad_sharpness =
        attributed.replace(r#"filter_sharpness="4.0""#, r#"filter_sharpness="NaN""#);
    assert!(rwildfire_cpu::scene::parse_linux_corpus_still(&attributed).is_ok());
    assert!(rwildfire_cpu::scene::parse_linux_corpus_still(&bad_kernel).is_err());
    assert!(rwildfire_cpu::scene::parse_linux_corpus_still(&bad_sharpness).is_err());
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

    #[test]
    fn vertex_rotate_and_scale_drags_coalesce_to_one_undo_step_and_hit_test_prioritizes_handles() {
        use crate::app::{hit_test_triangles, CanvasHit};
        use rwildfire_flame_document::AffineVertex;

        let source = "<flame><xform coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><xform coefs=\"0.5 0 0 0.5 2 0\" linear3D=\"1\" /></flame>";
        let mut doc = FlameDocument::open(source).unwrap();
        let id0 = TransformId::ordinary(0);
        let id1 = TransformId::ordinary(1);

        // 1. Vertex drag on XAxis moves only X tip and coalesces multiple pointer moves into one undo step.
        let init = doc.transform(id0).unwrap().coefs().unwrap();
        let mut vdrag = Drag::new_vertex(id0, init, AffineVertex::XAxis, [100.0, 100.0], 0.01);
        assert!(vdrag.move_to([150.0, 80.0]));
        assert!(vdrag.move_to([180.0, 60.0]));
        assert_eq!(
            doc.xml(),
            source,
            "vertex preview must not mutate authoritative doc"
        );
        let preview_doc = vdrag.preview(&doc).unwrap();
        let preview_c = preview_doc.transform(id0).unwrap().coefs().unwrap();
        assert!((preview_c[0] - 1.8).abs() < 1e-9 && (preview_c[1] - 0.4).abs() < 1e-9);
        assert_eq!(&preview_c[2..6], &[0.0, 1.0, 0.0, 0.0]);
        assert!(vdrag.apply(&mut doc).unwrap());
        assert_eq!(doc.revision(), 1);
        assert!(doc.undo());
        assert_eq!(doc.xml(), source);

        // 2. Rotate drag (90 deg CCW from +X to +Y), Scale drag (2x), pivot guard, and quick-rotate sign.
        let mut rdrag = Drag::new_rotate(id0, init, [100.0, 100.0], [150.0, 100.0], 0.01);
        assert!(rdrag.move_to([100.0, 50.0]));
        assert!(rdrag.apply(&mut doc).unwrap());
        let rc = doc.transform(id0).unwrap().coefs().unwrap();
        assert!(rc[0].abs() < 1e-9 && (rc[1] - 1.0).abs() < 1e-9);
        assert!((rc[2] + 1.0).abs() < 1e-9 && rc[3].abs() < 1e-9);
        assert!(doc.undo());
        assert_eq!(doc.xml(), source);

        // Scale drag too close to pivot returns None; valid scale drag returning to start is a strict no-op.
        assert!(Drag::new_scale(id0, init, [100.0, 100.0], [100.5, 100.0], 0.01).is_none());
        let mut sdrag = Drag::new_scale(id0, init, [100.0, 100.0], [150.0, 100.0], 0.01).unwrap();
        assert!(sdrag.move_to([200.0, 100.0]));
        assert!(sdrag.move_to([150.0, 100.0]));
        assert!(
            !sdrag.apply(&mut doc).unwrap(),
            "returning scale drag to start must be no-op"
        );
        assert!(sdrag.move_to([200.0, 100.0]));
        assert!(sdrag.apply(&mut doc).unwrap());
        let sc = doc.transform(id0).unwrap().coefs().unwrap();
        assert!((sc[0] - 2.0).abs() < 1e-9 && (sc[3] - 2.0).abs() < 1e-9);
        assert!(doc.undo());
        assert_eq!(doc.xml(), source);

        // Inspector +15° lifts identity X tip upward (+Y in world space); -15° lowers it (-Y).
        assert!(crate::app::quick_rotate_radians(true) > 0.0);
        assert!(crate::app::quick_rotate_radians(false) < 0.0);
        assert!(doc
            .rotate_affine(id0, crate::app::quick_rotate_radians(true))
            .unwrap());
        assert!(doc.transform(id0).unwrap().coefs().unwrap()[1] > 0.25);
        assert!(doc.undo());
        assert!(doc
            .rotate_affine(id0, crate::app::quick_rotate_radians(false))
            .unwrap());
        assert!(doc.transform(id0).unwrap().coefs().unwrap()[1] < -0.25);
        assert!(doc.undo());

        // 3. Triangle hit-testing: nearest explicit handle (incl. centroid), degenerate/collinear rejection.
        let tris = vec![
            (id0, [[100.0_f32, 100.0], [200.0, 100.0], [100.0, 0.0]]),
            (id1, [[300.0_f32, 100.0], [360.0, 100.0], [300.0, 40.0]]),
        ];
        assert_eq!(
            hit_test_triangles([202.0, 101.0], Some(id0), &tris, 13.0),
            Some(CanvasHit::Vertex {
                id: id0,
                vertex: AffineVertex::XAxis
            })
        );
        assert_eq!(
            hit_test_triangles([101.0, 3.0], Some(id0), &tris, 13.0),
            Some(CanvasHit::Vertex {
                id: id0,
                vertex: AffineVertex::YAxis
            })
        );
        assert_eq!(
            hit_test_triangles([102.0, 99.0], Some(id0), &tris, 13.0),
            Some(CanvasHit::Vertex {
                id: id0,
                vertex: AffineVertex::Origin
            })
        );
        assert_eq!(
            hit_test_triangles([125.0, 75.0], Some(id0), &tris, 13.0),
            Some(CanvasHit::Translate { id: id0 })
        );
        assert_eq!(
            hit_test_triangles([315.0, 85.0], Some(id0), &tris, 13.0),
            Some(CanvasHit::Select { id: id1 })
        );
        assert_eq!(
            hit_test_triangles([500.0, 500.0], Some(id0), &tris, 13.0),
            None
        );

        // Collapsed/collinear selected triangle must NOT intercept clicks anywhere else on the canvas.
        let collapsed = vec![
            (id0, [[100.0_f32, 100.0], [100.0, 100.0], [100.0, 100.0]]),
            (id1, [[300.0_f32, 100.0], [360.0, 100.0], [300.0, 40.0]]),
        ];
        assert_eq!(
            hit_test_triangles([315.0, 85.0], Some(id0), &collapsed, 13.0),
            Some(CanvasHit::Select { id: id1 })
        );
        assert_eq!(
            hit_test_triangles([500.0, 500.0], Some(id0), &collapsed, 13.0),
            None
        );
        // On a small triangle where handles overlap, clicking right on the centroid selects Translate.
        let small = vec![(id0, [[100.0_f32, 100.0], [112.0, 100.0], [100.0, 88.0]])];
        assert_eq!(
            hit_test_triangles([104.0, 96.0], Some(id0), &small, 13.0),
            Some(CanvasHit::Translate { id: id0 })
        );
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn progressive_draft_and_final_stages_render_and_draft_is_never_exportable() {
        use crate::app::{initial_preview_stage, should_refine_after_frame};
        use crate::export::{write_preview_png, ReadyPreview};
        use crate::preview::{Frame, PreviewStage, Worker};
        use std::sync::mpsc;
        use std::time::Duration;

        // Progressive policy checks:
        assert_eq!(
            initial_preview_stage(false, false, false),
            PreviewStage::Draft
        );
        assert_eq!(
            initial_preview_stage(false, true, false),
            PreviewStage::Final
        );
        assert_eq!(
            initial_preview_stage(false, false, true),
            PreviewStage::Final
        );
        assert_eq!(
            initial_preview_stage(true, true, false),
            PreviewStage::Draft
        );
        assert!(should_refine_after_frame(PreviewStage::Draft, false));
        assert!(!should_refine_after_frame(PreviewStage::Draft, true));
        assert!(!should_refine_after_frame(PreviewStage::Final, false));

        // Controlled Worker round-trip: Draft -> auto Final refinement -> superseded Draft filtered.
        let (tx, rx) = mpsc::channel();
        let worker = Worker::spawn(
            move |snap, _cancelled| {
                Ok(Frame {
                    size: [2, 2],
                    rgb: vec![u8::from(snap.stage() == PreviewStage::Final); 12],
                    stage: snap.stage(),
                })
            },
            move || {
                let _ = tx.send(());
            },
        )
        .unwrap();
        let doc = FlameDocument::open(ORDINARY).unwrap();
        let path = Path::new("demo.flame");
        worker.submit(
            Snapshot::new(&doc, path).with_stage(initial_preview_stage(false, false, false)),
        );
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let f1 = worker.take().unwrap().unwrap();
        assert_eq!(f1.stage, PreviewStage::Draft);
        assert!(should_refine_after_frame(f1.stage, false));
        worker.submit(Snapshot::new(&doc, path).with_stage(PreviewStage::Final));
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let f2 = worker.take().unwrap().unwrap();
        assert_eq!(f2.stage, PreviewStage::Final);
        assert!(!should_refine_after_frame(f2.stage, false));

        let cancel = AtomicBool::new(false);
        let draft = preview::render(
            Snapshot::new(&doc, path)
                .with_threads(4)
                .with_stage(PreviewStage::Draft),
            &cancel,
        )
        .unwrap();
        assert_eq!(draft.stage, PreviewStage::Draft);
        assert_eq!(draft.size, [160, 120]);
        assert!(draft.rgb.iter().any(|&v| v > 20));

        // Direct write_preview_png must reject Draft frames before creating any file.
        let dir = tempfile::tempdir().unwrap();
        let draft_out = dir.path().join("draft.png");
        assert_eq!(
            write_preview_png(&draft_out, &draft).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert!(
            !draft_out.exists(),
            "rejected Draft must not create output file"
        );

        // Defense in depth: a Draft frame wrapped in ReadyPreview is NEVER returned for export.
        let draft_ready = ReadyPreview::new(42, draft);
        assert!(
            draft_ready.frame_if_current(42).is_none(),
            "Draft frame must never be exposed for preview PNG export"
        );

        let final_frame = preview::render(
            Snapshot::new(&doc, path)
                .with_threads(4)
                .with_stage(PreviewStage::Final),
            &cancel,
        )
        .unwrap();
        assert_eq!(final_frame.stage, PreviewStage::Final);
        assert_eq!(final_frame.size, [320, 240]);
        let final_ready = ReadyPreview::new(42, final_frame);
        assert!(final_ready.frame_if_current(42).is_some());

        #[cfg(target_arch = "x86_64")]
        {
            let solid_doc = FlameDocument::open(SOLID).unwrap();
            let solid_draft = preview::render(
                Snapshot::new(&solid_doc, Path::new("solid.flame"))
                    .with_threads(4)
                    .with_stage(PreviewStage::Draft),
                &cancel,
            )
            .unwrap();
            assert_eq!(solid_draft.stage, PreviewStage::Draft);
            assert_eq!(solid_draft.size, [96, 72]);
            assert!(solid_draft.rgb.iter().any(|&v| v > 0));

            // Solid draft respects cpu_no_denoising OPTIX contract without rewriting XML.
            let optix_solid = SOLID.replacen("<flame ", r#"<flame ai_post_denoiser="OPTIX" "#, 1);
            let optix_doc = FlameDocument::open(&optix_solid).unwrap();
            let solid_optix_draft = preview::render(
                Snapshot::new(&optix_doc, Path::new("solid.flame"))
                    .with_cpu_no_denoising(true)
                    .with_threads(4)
                    .with_stage(PreviewStage::Draft),
                &cancel,
            )
            .unwrap();
            assert_eq!(solid_optix_draft.stage, PreviewStage::Draft);
            assert_eq!(solid_optix_draft.size, [96, 72]);
        }
    }

    #[test]
    fn variation_catalog_is_sorted_unique_valid_and_every_recipe_validates_in_cpu_renderer() {
        use crate::catalog::{filter_variations, SUPPORTED_VARIATIONS};
        use crate::document::AttrDrag;

        assert!(SUPPORTED_VARIATIONS.len() >= 190);
        for pair in SUPPORTED_VARIATIONS.windows(2) {
            assert!(
                pair[0].name < pair[1].name,
                "SUPPORTED_VARIATIONS not strictly sorted: {} >= {}",
                pair[0].name,
                pair[1].name
            );
        }
        // Prefix matches rank ahead of inner substring matches, case-insensitively.
        let wave_hits = filter_variations("WAVES2", false);
        assert!(wave_hits.first().is_some_and(|s| s.name == "waves2"));
        assert!(wave_hits.iter().any(|s| s.name == "waves22"));
        let blur_hits = filter_variations("blur", false);
        let first_inner = blur_hits.iter().position(|s| !s.name.starts_with("blur"));
        let last_prefix = blur_hits.iter().rposition(|s| s.name.starts_with("blur"));
        if let (Some(fi), Some(lp)) = (first_inner, last_prefix) {
            assert!(lp < fi, "prefix matches must precede inner matches");
        }

        // Every available catalog recipe MUST insert cleanly and pass CPU renderer validation
        // on both ordinary and (when x86_64) solid flames!
        let id0 = TransformId::ordinary(0);
        let path = Path::new("catalog.flame");
        let mut ord_failures = Vec::new();
        for spec in filter_variations("", false) {
            let mut doc = FlameDocument::open(ORDINARY).unwrap();
            if let Err(e) =
                doc.add_xform_variation(id0, spec.name, spec.default_amount, spec.extra_params)
            {
                ord_failures.push(format!("{}: doc err {e}", spec.name));
                continue;
            }
            let snap = Snapshot::new(&doc, path).with_threads(1);
            if let Err(e) = preview::validate_snapshot(&snap) {
                ord_failures.push(format!("{}: {e}", spec.name));
            }
        }
        let mut solid_failures = Vec::new();
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        for spec in filter_variations("", true) {
            let mut doc = FlameDocument::open(SOLID).unwrap();
            if let Err(e) =
                doc.add_xform_variation(id0, spec.name, spec.default_amount, spec.extra_params)
            {
                solid_failures.push(format!("{}: doc err {e}", spec.name));
                continue;
            }
            let snap = Snapshot::new(&doc, path).with_threads(1);
            if let Err(e) = preview::validate_snapshot(&snap) {
                solid_failures.push(format!("{}: {e}", spec.name));
            }
        }
        assert!(
            ord_failures.is_empty() && solid_failures.is_empty(),
            "ORDINARY FAILURES ({}):\n{}\n\nSOLID FAILURES ({}):\n{}",
            ord_failures.len(),
            ord_failures.join("\n"),
            solid_failures.len(),
            solid_failures.join("\n")
        );

        // AttrDrag previews without mutating authoritative doc and commits in one undo step.
        let mut doc = FlameDocument::open(ORDINARY).unwrap();
        let drag = AttrDrag {
            id: id0,
            attr: "swirl".to_owned(),
            value: 0.75,
        };
        let draft = drag.preview(&doc).unwrap();
        assert!(draft.xml().contains("swirl=\"0.75\""));
        assert_eq!(doc.xml(), ORDINARY);
        assert!(drag.apply(&mut doc).unwrap());
        assert_eq!(doc.revision(), 1);
        assert!(doc.xml().contains("swirl=\"0.75\""));

        // Edited flame with added transform + variation still renders cleanly in CPU preview.
        let added = doc.add_transform(None).unwrap();
        assert!(doc.set_weight(added, 0.8).unwrap());
        let frame = preview::render(
            Snapshot::new(&doc, Path::new("edited.flame"))
                .with_threads(4)
                .with_stage(preview::PreviewStage::Draft),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(frame.size, [160, 120]);
        assert!(frame.rgb.iter().any(|&v| v > 16));

        while doc.undo() {}
        assert_eq!(doc.xml(), ORDINARY);
    }

    #[test]
    fn root_camera_tone_palette_and_solid_lighting_edits_validate_and_render_in_cpu_preview() {
        use crate::document::{
            apply_root_scalar, viewport_pan_mapping, wheel_zoom_log2, RootDrag, RootScalarTarget,
        };
        use rwildfire_flame_document::SolidShadowType;

        // 0. Exact viewport pan mapping (cam_zoom + output/doc size ratio + 2D inverse roll)
        //    and reciprocal wheel zoom coalescing!
        let zoomed_rolled_xml =
            ORDINARY.replacen("size=\"160 120\"", "size=\"160 120\" cam_zoom=\"2\"", 1);
        let mut zoomed_doc = FlameDocument::open(&zoomed_rolled_xml).unwrap();
        assert!(zoomed_doc.set_rotate(90.0).unwrap());
        let zcam = zoomed_doc.camera();
        let (upp, roll_rad) =
            viewport_pan_mapping(zcam, false, Some([320.0, 240.0]), [320.0, 240.0], 240.0);
        // Document 160x120 -> preview 320x240 (size_ratio=2), cam_zoom=2, scale=zcam.scale:
        // eff_ppu = scale * 2 * 2 = 4 * scale; 1:1 display => upp = 1 / (4 * scale).
        let expected_upp = 1.0 / (zcam.scale * 4.0);
        assert!((upp - expected_upp).abs() < 1e-12);
        assert!((roll_rad - (-std::f64::consts::FRAC_PI_2)).abs() < 1e-12);
        // Dragging +40 points right with 90° roll shifts center along +Y (inverse of -90°).
        let mut rolled_pan = RootDrag::new_pan([0.0, 0.0], [100.0, 100.0], upp, roll_rad);
        assert!(rolled_pan.move_pointer([140.0, 100.0]));
        let rolled_draft = rolled_pan.preview(&zoomed_doc).unwrap();
        assert!(rolled_draft.camera().center[0].abs() < 1e-12);
        assert!((rolled_draft.camera().center[1] - (40.0 * expected_upp)).abs() < 1e-12);

        // Reciprocal wheel zoom: +100 then -100 cancels back to exact starting scale,
        // and multi-step wheel gesture coalesces into a single Undo step.
        assert!((wheel_zoom_log2(100.0) + wheel_zoom_log2(-100.0)).abs() < 1e-12);
        let mut wheel_doc = FlameDocument::open(ORDINARY).unwrap();
        let start_scale = wheel_doc.camera().scale;
        let mut z_drag = RootDrag::new_zoom(start_scale);
        assert!(z_drag.apply_wheel_delta(100.0));
        assert!(z_drag.apply_wheel_delta(100.0));
        assert!(z_drag.apply(&mut wheel_doc).unwrap());
        assert_eq!(
            wheel_doc.revision(),
            1,
            "coalesced wheel zoom is 1 undo step"
        );
        assert!((wheel_doc.camera().scale - start_scale * 2.0_f64.powf(0.5)).abs() < 1e-9);
        assert!(wheel_doc.undo());
        assert_eq!(wheel_doc.xml(), ORDINARY);

        // 1. Ordinary flame: RootDrag Pan/Orbit/Scalar + palette shift pixel diff + camera reset.
        let mut doc = FlameDocument::open(ORDINARY).unwrap();
        let orig_cam = doc.camera();
        let path = Path::new("scene_test.flame");
        let base_frame = preview::render(
            Snapshot::new(&doc, path)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft),
            &AtomicBool::new(false),
        )
        .unwrap();

        let (ord_upp, ord_roll) =
            viewport_pan_mapping(orig_cam, false, Some([160.0, 120.0]), [160.0, 120.0], 120.0);
        let mut pan = RootDrag::new_pan(orig_cam.center, [100.0, 100.0], ord_upp, ord_roll);
        assert!(pan.move_pointer([150.0, 125.0]));
        let draft = pan.preview(&doc).unwrap();
        assert_eq!(doc.xml(), ORDINARY, "draft preview must not mutate doc");
        assert!(preview::validate_snapshot(&Snapshot::new(&draft, path).with_threads(1)).is_ok());
        assert!(pan.apply(&mut doc).unwrap());
        assert_eq!(doc.revision(), 1);

        let mut orbit = RootDrag::new_orbit(0.0, 0.0, [200.0, 200.0]);
        assert!(orbit.move_pointer([250.0, 175.0]));
        assert!(orbit.apply(&mut doc).unwrap());
        assert!(preview::validate_snapshot(&Snapshot::new(&doc, path).with_threads(1)).is_ok());

        assert!(doc.zoom_camera(1.25).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::Rotate, 15.0).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::CamPerspective, 0.15).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::Brightness, 5.5).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::Gamma, 3.5).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::GammaThreshold, 0.06).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::Vibrancy, 0.9).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::Saturation, 1.2).unwrap());
        assert!(apply_root_scalar(&mut doc, RootScalarTarget::BackgroundR, 0.1).unwrap());
        assert!(doc.rotate_palette(None, 32).unwrap());
        assert!(preview::validate_snapshot(&Snapshot::new(&doc, path).with_threads(1)).is_ok());
        let edited_frame = preview::render(
            Snapshot::new(&doc, path)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_ne!(
            base_frame.rgb, edited_frame.rgb,
            "camera/tone/palette edits must visibly change rendered pixels"
        );

        // Reset camera restores original camera in 1 atomic undo step.
        let rev_before_reset = doc.revision();
        assert!(doc.set_camera(orig_cam).unwrap());
        assert_eq!(doc.revision(), rev_before_reset + 1);
        assert_eq!(doc.camera(), orig_cam);
        assert!(preview::validate_snapshot(&Snapshot::new(&doc, path).with_threads(1)).is_ok());

        while doc.undo() {}
        assert_eq!(doc.xml(), ORDINARY);

        // 2. Solid flame: OFF -> SMOOTH -> FAST, AO toggle/intensity, light edits -> real pixel diff!
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        {
            let mut sld = FlameDocument::open(SOLID).unwrap();
            let spath = Path::new("solid_scene.flame");
            assert!(sld.is_solid());
            let solid_before = preview::render(
                Snapshot::new(&sld, spath)
                    .with_threads(2)
                    .with_stage(preview::PreviewStage::Draft),
                &AtomicBool::new(false),
            )
            .unwrap();
            // SOLID starts at FAST, so setting Fast is a no-op; switching OFF -> SMOOTH modifies XML.
            assert!(!sld.set_solid_shadow_type(SolidShadowType::Fast).unwrap());
            assert!(sld.set_solid_shadow_type(SolidShadowType::Off).unwrap());
            assert!(
                preview::validate_snapshot(&Snapshot::new(&sld, spath).with_threads(1)).is_ok()
            );
            assert!(sld.set_solid_shadow_type(SolidShadowType::Smooth).unwrap());
            assert!(apply_root_scalar(&mut sld, RootScalarTarget::SolidSmoothRadius, 1.5).unwrap());
            assert!(sld.set_solid_ao_enabled(false).unwrap());
            assert!(apply_root_scalar(&mut sld, RootScalarTarget::SolidAoIntensity, 0.9).unwrap());
            assert!(
                apply_root_scalar(&mut sld, RootScalarTarget::SolidLightAltitude(0), 20.0).unwrap()
            );
            assert!(
                apply_root_scalar(&mut sld, RootScalarTarget::SolidLightAzimuth(0), 75.0).unwrap()
            );
            assert!(
                apply_root_scalar(&mut sld, RootScalarTarget::SolidLightIntensity(0), 1.5).unwrap()
            );
            assert!(sld.set_solid_light_cast_shadows(0, false).unwrap());
            assert!(sld.set_solid_light_cast_shadows(0, true).unwrap());
            assert!(
                preview::validate_snapshot(&Snapshot::new(&sld, spath).with_threads(1)).is_ok()
            );

            let solid_after = preview::render(
                Snapshot::new(&sld, spath)
                    .with_threads(2)
                    .with_stage(preview::PreviewStage::Draft),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(solid_after.size, [96, 72]);
            assert_ne!(
                solid_before.rgb, solid_after.rgb,
                "solid lighting & shadow edits must visibly change rendered pixels"
            );

            while sld.undo() {}
            assert_eq!(sld.xml(), SOLID);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// PR 4 audited proptest 4: affine triangle hit-testing handle priority (including
        /// overlapping handles), on-line collinear rejection, Drag::new_scale pivot guard,
        /// independent geometric verification across all 6 drag modes, and single-undo coalescing.
        #[test]
        fn dt_pr4_affine_hit_test_and_drag_invariants(
            ox in 40.0_f32..=200.0,
            oy in 40.0_f32..=200.0,
            vx in 35.0_f32..=120.0,
            vy in 35.0_f32..=120.0,
            dx_mag in 10.0_f32..=60.0,
            dy_mag in 10.0_f32..=60.0,
            dx_neg in any::<bool>(),
            dy_neg in any::<bool>(),
            kind_sel in 0_u8..=5,
        ) {
            use crate::app::{hit_test_triangles, CanvasHit};
            use rwildfire_flame_document::AffineVertex;

            let id0 = TransformId::ordinary(0);
            let o = [ox, oy];
            let x = [ox + vx, oy];
            let y = [ox, oy - vy];
            let tris = vec![(id0, [o, x, y])];
            let centroid = [(o[0] + x[0] + y[0]) / 3.0, (o[1] + x[1] + y[1]) / 3.0];

            // 1. Explicit handle priority & nearest-handle competition when handles overlap.
            prop_assert_eq!(
                hit_test_triangles(x, Some(id0), &tris, 13.0),
                Some(CanvasHit::Vertex { id: id0, vertex: AffineVertex::XAxis })
            );
            prop_assert_eq!(
                hit_test_triangles(y, Some(id0), &tris, 13.0),
                Some(CanvasHit::Vertex { id: id0, vertex: AffineVertex::YAxis })
            );
            prop_assert_eq!(
                hit_test_triangles(o, Some(id0), &tris, 13.0),
                Some(CanvasHit::Vertex { id: id0, vertex: AffineVertex::Origin })
            );
            prop_assert_eq!(
                hit_test_triangles(centroid, Some(id0), &tris, 13.0),
                Some(CanvasHit::Translate { id: id0 })
            );
            // Small triangle where O and X are both within 13pt: pointer closer to X must pick X.
            let tight = vec![(id0, [[100.0_f32, 100.0], [110.0, 100.0], [100.0, 90.0]])];
            prop_assert_eq!(
                hit_test_triangles([109.0, 100.0], Some(id0), &tight, 13.0),
                Some(CanvasHit::Vertex { id: id0, vertex: AffineVertex::XAxis })
            );
            // 2. Strictly ON the collinear segment and >13pt away from every handle (vx >= 35 -> 0.5*vx >= 17.5).
            //    This probe specifically depends on the `area2.abs() <= 1e-4` guard!
            let col = vec![(id0, [o, [ox + vx, oy], [ox + 2.0 * vx, oy]])];
            prop_assert_eq!(hit_test_triangles([ox + vx * 0.5, oy], Some(id0), &col, 13.0), None);

            // 3. Drag::new_scale refuses points < 1.0 screen points from pivot.
            let base = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            prop_assert!(Drag::new_scale(id0, base, o, [ox + 0.5, oy], 0.01).is_none());
            prop_assert!(Drag::new_scale(id0, base, o, [ox + 10.0, oy], 0.01).is_some());

            // 4. All 6 drag modes (Translate, Origin, XAxis, YAxis, Rotate, Scale) execute TWO
            //    nontrivial pointer moves, verify exact independent geometry, require changed==true
            //    and revision==1, and restore exact original XML on a single undo.
            let dx = if dx_neg { -dx_mag } else { dx_mag };
            let dy = if dy_neg { -dy_mag } else { dy_mag };
            let upp = 0.01_f64;
            let mut doc = FlameDocument::open(ORDINARY).unwrap();
            let init = doc.transform(id0).unwrap().coefs().unwrap();
            let [a0, b0, c0, d0, e0, f0] = init;

            let (mut drag, start_pt, end_pt) = match kind_sel {
                0 => (Drag::new(id0, [e0, f0], o, upp), o, [o[0] + dx, o[1] + dy]),
                1 => (
                    Drag::new_vertex(id0, init, AffineVertex::Origin, o, upp),
                    o,
                    [o[0] + dx, o[1] + dy],
                ),
                2 => (
                    Drag::new_vertex(id0, init, AffineVertex::XAxis, x, upp),
                    x,
                    [x[0] + dx, x[1] + dy],
                ),
                3 => (
                    Drag::new_vertex(id0, init, AffineVertex::YAxis, y, upp),
                    y,
                    [y[0] + dx, y[1] + dy],
                ),
                4 => (
                    Drag::new_rotate(id0, init, o, x, upp),
                    x,
                    // Non-collinear end point relative to o -> guaranteed nonzero rotation angle.
                    [x[0] + dx * 0.5, o[1] + dy],
                ),
                _ => (
                    Drag::new_scale(id0, init, o, x, upp).unwrap(),
                    x,
                    // Distinct radius from o (vx >= 35, +dx_mag >= 10 -> strictly larger radius).
                    [x[0] + dx_mag, oy],
                ),
            };
            let mid_pt = [(start_pt[0] + end_pt[0]) * 0.5, (start_pt[1] + end_pt[1]) * 0.5];
            prop_assert!(drag.move_to(mid_pt));
            prop_assert!(drag.move_to(end_pt));
            let draft = drag.preview(&doc).unwrap();
            prop_assert_eq!(doc.xml(), ORDINARY);
            prop_assert!(drag.apply(&mut doc).unwrap());
            prop_assert_eq!(doc.xml(), draft.xml());
            prop_assert_eq!(doc.revision(), 1);

            let got = doc.transform(id0).unwrap().coefs().unwrap();
            let wdx = f64::from(end_pt[0] - start_pt[0]) * upp;
            let wdy = -f64::from(end_pt[1] - start_pt[1]) * upp;
            let expected = match kind_sel {
                0 => [a0, b0, c0, d0, e0 + wdx, f0 + wdy],
                1 => [a0 - wdx, b0 - wdy, c0 - wdx, d0 - wdy, e0 + wdx, f0 + wdy],
                2 => [a0 + wdx, b0 + wdy, c0, d0, e0, f0],
                3 => [a0, b0, c0 + wdx, d0 + wdy, e0, f0],
                4 => {
                    let a_start = f64::from(o[1] - start_pt[1]).atan2(f64::from(start_pt[0] - o[0]));
                    let a_end = f64::from(o[1] - end_pt[1]).atan2(f64::from(end_pt[0] - o[0]));
                    let (s, c) = (a_end - a_start).sin_cos();
                    [a0 * c - b0 * s, a0 * s + b0 * c, c0 * c - d0 * s, c0 * s + d0 * c, e0, f0]
                }
                _ => {
                    let r0 = f64::from(start_pt[0] - o[0]).hypot(f64::from(o[1] - start_pt[1]));
                    let r1 = f64::from(end_pt[0] - o[0]).hypot(f64::from(o[1] - end_pt[1]));
                    let f = (r1 / r0).clamp(0.05, 20.0);
                    [a0 * f, b0 * f, c0 * f, d0 * f, e0, f0]
                }
            };
            for i in 0..6 {
                prop_assert!((got[i] - expected[i]).abs() < 1e-10);
            }
            prop_assert!(doc.undo());
            prop_assert_eq!(doc.xml(), ORDINARY);
        }

        /// PR 4 audited proptest 5: exact viewport pan inverse-roll projection identity with
        /// unequal width/height aspect scaling (`160x100` -> `320x240`), nonzero reciprocal wheel
        /// zoom coalescing and opposite-direction cancellation.
        #[test]
        fn dt_pr4_viewport_pan_roll_wheel_and_progressive_stage_contracts(
            scale in 10.0_f64..=400.0,
            cam_zoom in 0.25_f64..=4.0,
            rotate_deg in -360.0_f64..=360.0,
            dsx in -150.0_f32..=150.0,
            dsy in -150.0_f32..=150.0,
            wheel_mag in 10.0_f32..=350.0,
            wheel_neg in any::<bool>(),
        ) {
            use crate::document::{viewport_pan_mapping, wheel_zoom_log2, RootDrag};

            // 1. Exact inverse-roll projection identity with UNEQUAL W/H ratios:
            //    doc 160x100 -> preview 320x240 gives w_ratio=2.0, h_ratio=2.4, avg=2.2.
            //    A width-only implementation (2.0 instead of 2.2) fails immediately!
            let xml = format!(
                "<flame size=\"160 100\" center=\"0 0\" scale=\"{scale}\" cam_zoom=\"{cam_zoom}\" rotate=\"{rotate_deg}\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>"
            );
            let doc = FlameDocument::open(&xml).unwrap();
            let cam = doc.camera();
            let preview_native = [320.0_f32, 240.0];
            let displayed = [480.0_f32, 360.0];
            let (upp, roll_rad) =
                viewport_pan_mapping(cam, false, Some(preview_native), displayed, 360.0);
            let mut pan = RootDrag::new_pan(cam.center, [100.0, 100.0], upp, roll_rad);
            let end_pt = [100.0_f32 + dsx, 100.0_f32 + dsy];
            let actual_dsx = f64::from(end_pt[0] - 100.0_f32);
            let actual_dsy = f64::from(end_pt[1] - 100.0_f32);
            let _ = pan.move_pointer(end_pt);
            let panned = pan.preview(&doc).unwrap();
            let [cx_new, cy_new] = panned.camera().center;

            let angle = -std::f64::consts::PI * rotate_deg / 180.0;
            let (s, c) = angle.sin_cos();
            let sx_units = -cx_new * c - cy_new * s;
            let sy_units = cx_new * s - cy_new * c;
            let eff_ppu = scale * cam_zoom * ((320.0 / 160.0 + 240.0 / 100.0) * 0.5);
            let disp_per_unit = eff_ppu * (f64::from(displayed[0]) / f64::from(preview_native[0]));
            let observed_dsx = sx_units * disp_per_unit;
            let observed_dsy = sy_units * disp_per_unit;
            prop_assert!((observed_dsx - actual_dsx).abs() < 1e-8);
            prop_assert!((observed_dsy - actual_dsy).abs() < 1e-8);

            // 2. Independent exponential reciprocal wheel zoom: nonzero delta MUST change scale,
            //    two same-direction deltas coalesce to 1 undo step matching 2^(2*d/400), and
            //    opposing (+d, -d) through RootDrag cancels back to exact starting scale!
            let wheel_delta = if wheel_neg { -wheel_mag } else { wheel_mag };
            let independent_factor = 2.0_f64.powf(f64::from(wheel_delta) / 400.0);
            let f_pos = 2.0_f64.powf(wheel_zoom_log2(wheel_delta));
            let f_neg = 2.0_f64.powf(wheel_zoom_log2(-wheel_delta));
            prop_assert!((f_pos - independent_factor).abs() < 1e-12);
            prop_assert!((f_pos * f_neg - 1.0).abs() < 1e-12);

            let mut zdoc = FlameDocument::open(&xml).unwrap();
            let mut zdrag = RootDrag::new_zoom(scale);
            prop_assert!(zdrag.apply_wheel_delta(wheel_delta));
            prop_assert!(zdrag.apply_wheel_delta(wheel_delta));
            prop_assert!(zdrag.apply(&mut zdoc).unwrap());
            prop_assert_eq!(zdoc.revision(), 1);
            let expected_scale = scale * independent_factor * independent_factor;
            prop_assert!((zdoc.camera().scale - expected_scale).abs() <= expected_scale * 1e-9);
            prop_assert!(zdoc.undo());
            prop_assert_eq!(zdoc.xml(), xml.as_str());

            // Extreme-scale and NaN/Inf/large-burst invariants on RootDrag::Zoom:
            // - NaN / Inf deltas are ignored without corrupting subsequent valid deltas;
            // - Subnormal start (1e-310) scaled by +1024 log2 stays finite (~0.0179);
            // - Near-f64::MAX zoom-in rejects overflow cleanly without mutating state;
            // - Large opposing bursts (+1600, -1600) cancel to exact start_scale.
            let mut ext_drag = RootDrag::new_zoom(1.0e-310);
            prop_assert!(!ext_drag.apply_wheel_delta(f32::NAN));
            prop_assert!(!ext_drag.apply_wheel_delta(f32::INFINITY));
            prop_assert!(ext_drag.apply_wheel_delta(400.0 * 1024.0));
            let RootDrag::Zoom { current_scale, .. } = ext_drag else {
                unreachable!();
            };
            prop_assert!(current_scale.is_finite() && (current_scale - (1.0e-310_f64.log2() + 1024.0).exp2()).abs() <= 1e-12);

            let mut max_drag = RootDrag::new_zoom(f64::MAX / 1.5);
            prop_assert!(!max_drag.apply_wheel_delta(400.0));
            prop_assert_eq!(max_drag, RootDrag::new_zoom(f64::MAX / 1.5));

            let mut burst_drag = RootDrag::new_zoom(scale);
            prop_assert!(burst_drag.apply_wheel_delta(1600.0));
            prop_assert!(burst_drag.apply_wheel_delta(-1600.0));
            let mut burst_doc = FlameDocument::open(&xml).unwrap();
            prop_assert!(!burst_drag.apply(&mut burst_doc).unwrap());
            prop_assert_eq!(burst_doc.revision(), 0);

            // Opposite-direction pair (+d then -d) cancels cleanly within floating-point tolerance.
            let mut cancel_doc = FlameDocument::open(&xml).unwrap();
            let mut cancel_drag = RootDrag::new_zoom(scale);
            prop_assert!(cancel_drag.apply_wheel_delta(wheel_delta));
            prop_assert!(cancel_drag.apply_wheel_delta(-wheel_delta));
            let _ = cancel_drag.apply(&mut cancel_doc).unwrap();
            prop_assert!((cancel_doc.camera().scale - scale).abs() <= scale * 1e-12);
        }
    }

    #[test]
    fn v2_pr1_templates_random_seeds_and_mutations_validate_and_render_nonempty_previews() {
        use rwildfire_flame_document::{generate_random_flame, FlameTemplate};
        use std::collections::HashMap;

        // Checks genuine foreground coverage against the dominant background RGB color
        // (cannot be fooled by a single atypical corner pixel or a blank frame).
        let has_foreground_coverage = |rgb: &[u8]| -> bool {
            let pixels = rgb.as_chunks::<3>().0;
            if pixels.len() < 64 {
                return false;
            }
            let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
            for &px in pixels.iter().step_by(7) {
                *counts.entry(px).or_insert(0) += 1;
            }
            let (&bg, _) = counts.iter().max_by_key(|(_, &c)| c).unwrap();
            let fg_count = pixels
                .iter()
                .filter(|px| {
                    px[0].abs_diff(bg[0]) > 12
                        || px[1].abs_diff(bg[1]) > 12
                        || px[2].abs_diff(bg[2]) > 12
                })
                .count();
            fg_count > 30
        };

        let tmp = tempfile::tempdir().unwrap();

        // 1. Every built-in template validates, renders foreground pixels, starts dirty until saved,
        //    and mutates into another non-blank frame that restores cleanly on 1 undo.
        for &tpl in FlameTemplate::ALL {
            #[cfg(not(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )))]
            if tpl.is_solid() {
                continue;
            }
            let doc = tpl.build();
            let mut open = OpenDocument::from_generated(doc, tpl.suggested_filename());
            assert!(
                open.dirty(),
                "freshly generated {} must be marked unsaved until save_copy",
                tpl.name()
            );
            let save_path = tmp.path().join(tpl.suggested_filename());
            open.save_copy(&save_path).unwrap();
            assert!(!open.dirty(), "save_copy must mark generated flame clean");

            let snap = Snapshot::new(&open.document, &open.path)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft);
            preview::validate_snapshot(&snap)
                .unwrap_or_else(|e| panic!("template {} failed validation: {e}", tpl.name()));
            let frame = preview::render(snap, &AtomicBool::new(false))
                .unwrap_or_else(|e| panic!("template {} failed render: {e}", tpl.name()));
            assert!(
                has_foreground_coverage(&frame.rgb),
                "template {} rendered blank/flat frame",
                tpl.name()
            );

            // Mutate All marks dirty, validates, visibly changes rendered pixels without going blank,
            // and restores cleanly on 1 undo.
            let orig_xml = open.document.xml().to_owned();
            assert!(open.document.mutate_all(None, 4242, 0.45).unwrap());
            assert!(open.dirty());
            assert_eq!(open.document.revision(), 1);
            let mut_snap = Snapshot::new(&open.document, &open.path)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft);
            preview::validate_snapshot(&mut_snap).unwrap_or_else(|e| {
                panic!("mutated template {} failed validation: {e}", tpl.name())
            });
            let mut_frame = preview::render(mut_snap, &AtomicBool::new(false)).unwrap();
            assert_ne!(frame.rgb, mut_frame.rgb);
            assert!(
                has_foreground_coverage(&mut_frame.rgb),
                "mutated template {} collapsed to blank frame",
                tpl.name()
            );
            assert!(open.document.undo());
            assert_eq!(open.document.xml(), orig_xml);
            assert!(!open.dirty());
        }

        // 2. Single-quoted legacy import stays CPU-valid after variation mutation (seed 115, strength 1.0).
        let pal_hex = "FF8040".repeat(256);
        let legacy_sq = format!(
            "<flame name='sq' size='120 120' center='0 0' scale='40' quality='10' oversample='1' filter='0.0' brightness='4' gamma='4' gamma_threshold='0.04' vibrancy='1' background='0 0 0' background_type='SINGLE_COLOR' bg_transparency='0'><xform weight='1' color='0.2' coefs='0.6 0 0 0.6 0 0' linear3D='1' /><palette count='256' format='RGB'>{pal_hex}</palette></flame>"
        );
        let mut sq_doc = FlameDocument::open(&legacy_sq).unwrap();
        preview::validate_snapshot(&Snapshot::new(&sq_doc, Path::new("sq.flame"))).unwrap();
        let _ = sq_doc.mutate_variations(115, 1.0).unwrap();
        preview::validate_snapshot(&Snapshot::new(&sq_doc, Path::new("sq.flame"))).unwrap();

        // 3. Random sweep (including solid seed 579 regression): every ordinary & solid seed
        //    validates in CPU renderer, and sampled seeds + seed 579 render rich foreground coverage.
        for seed in 0..32u64 {
            let ord = generate_random_flame(seed + 1000, false);
            let p = Path::new("random-ord.flame");
            let snap = Snapshot::new(&ord, p)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft);
            preview::validate_snapshot(&snap)
                .unwrap_or_else(|e| panic!("ordinary seed {seed} failed validation: {e}"));
            if seed < 6 {
                let frame = preview::render(snap, &AtomicBool::new(false)).unwrap();
                assert!(
                    has_foreground_coverage(&frame.rgb),
                    "ordinary random seed {seed} rendered empty frame"
                );
            }

            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            {
                let sld = generate_random_flame(seed + 2000, true);
                let sp = Path::new("random-solid.flame");
                let ssnap = Snapshot::new(&sld, sp)
                    .with_threads(2)
                    .with_stage(preview::PreviewStage::Draft);
                preview::validate_snapshot(&ssnap)
                    .unwrap_or_else(|e| panic!("solid seed {seed} failed validation: {e}"));
                if seed < 4 {
                    let sframe = preview::render(ssnap, &AtomicBool::new(false)).unwrap();
                    assert!(
                        has_foreground_coverage(&sframe.rgb),
                        "solid random seed {seed} rendered empty frame"
                    );
                }
            }
        }

        // Explicit regression for solid seed 579 (previously could generate Z-only transform).
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        {
            let s579 = generate_random_flame(579, true);
            let ssnap = Snapshot::new(&s579, Path::new("solid-579.flame"))
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft);
            preview::validate_snapshot(&ssnap).unwrap();
            let sframe = preview::render(ssnap, &AtomicBool::new(false)).unwrap();
            assert!(
                has_foreground_coverage(&sframe.rgb),
                "solid random seed 579 collapsed to empty/point geometry:\n{}",
                s579.xml()
            );
        }
    }

    #[test]
    fn v2_pr2_finalxform_post_3d_chaos_and_layers_validate_and_render_in_cpu() {
        use rwildfire_flame_document::FlameTemplate;

        // 1. Ordinary flame: add <finalxform>, drag its post-affine via Drag::for_post,
        //    edit chaos weights, validate and render each step in rwildfire-cpu.
        let mut doc = FlameTemplate::SierpinskiClassic.build();
        let path = Path::new("v2-pr2-ord.flame");
        let base_frame = preview::render(
            Snapshot::new(&doc, path)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft),
            &AtomicBool::new(false),
        )
        .unwrap();

        let fid = doc.add_final_transform(None).unwrap();
        assert!(doc.rotate_affine(fid, 0.45).unwrap());
        let mut post_drag =
            Drag::new_post_translate(fid, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [100.0, 100.0], 0.01);
        assert!(post_drag.move_to([135.0, 80.0]));
        assert!(post_drag.apply(&mut doc).unwrap());
        assert!(doc.transform(fid).unwrap().post_coefs().is_some());
        assert!(doc
            .set_chaos_weight(TransformId::ordinary(0), 1, 0.1)
            .unwrap());
        let edited_snap = Snapshot::new(&doc, path)
            .with_threads(2)
            .with_stage(preview::PreviewStage::Draft);
        preview::validate_snapshot(&edited_snap).unwrap();
        let edited_frame = preview::render(edited_snap, &AtomicBool::new(false)).unwrap();
        assert_ne!(base_frame.rgb, edited_frame.rgb);
        assert!(doc.clear_chaos_row(TransformId::ordinary(0)).unwrap());
        assert!(doc.remove_final_transform(None).unwrap());
        preview::validate_snapshot(&Snapshot::new(&doc, path)).unwrap();

        // 2. Solid 3D flame: yzCoefs, zxCoefs, post-affine, and <finalxform> validate in CPU renderer.
        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        {
            let mut sdoc = FlameTemplate::SolidSculpt.build();
            let spath = Path::new("v2-pr2-solid.flame");
            let x0 = TransformId::ordinary(0);
            assert!(sdoc
                .set_yz_coefs(x0, [0.75, 0.2, -0.2, 0.75, 0.1, -0.1])
                .unwrap());
            assert!(sdoc
                .set_zx_coefs(x0, [0.85, -0.1, 0.1, 0.85, 0.0, 0.15])
                .unwrap());
            assert!(sdoc
                .set_post_coefs(x0, [0.95, 0.05, -0.05, 0.95, 0.02, -0.02])
                .unwrap());
            let sfid = sdoc.add_final_transform(None).unwrap();
            assert!(sdoc.set_color(sfid, 0.5).unwrap());
            let ssnap = Snapshot::new(&sdoc, spath)
                .with_threads(2)
                .with_stage(preview::PreviewStage::Draft);
            preview::validate_snapshot(&ssnap).unwrap();
            let _ = preview::render(ssnap, &AtomicBool::new(false)).unwrap();
        }

        // 3. Layered <jwf-flame>: add_layer, duplicate_layer, weight/density, layer finalxform,
        //    and delete_layer all validate and render cleanly in rwildfire-cpu.
        let pal = "FF9040".repeat(256);
        let layered_xml = format!(
            "<jwf-flame name=\"layered\" size=\"160 120\" center=\"0 0\" scale=\"45\" quality=\"15\" oversample=\"1\" filter=\"0.0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.04\" vibrancy=\"1\" background=\"0 0 0\" background_type=\"SINGLE_COLOR\" bg_transparency=\"0\">\n\
  <layer weight=\"1\" density=\"1\" visible=\"1\">\n\
    <xform weight=\"1\" color=\"0.2\" symmetry=\"0.2\" coefs=\"0.5 0 0 0.5 -0.3 0\" linear3D=\"1\" />\n\
    <xform weight=\"1\" color=\"0.8\" symmetry=\"0.2\" coefs=\"0.5 0 0 0.5 0.3 0\" spherical=\"0.8\" linear3D=\"0.2\" />\n\
    <palette count=\"256\" format=\"RGB\">{pal}</palette>\n\
  </layer>\n\
</jwf-flame>\n"
        );
        let mut ldoc = FlameDocument::open(&layered_xml).unwrap();
        let lpath = Path::new("v2-pr2-layered.flame");
        preview::validate_snapshot(&Snapshot::new(&ldoc, lpath)).unwrap();
        let l1 = ldoc.add_layer().unwrap();
        assert!(ldoc.set_layer_weight(l1, 0.6).unwrap());
        assert!(ldoc.set_layer_density(l1, 0.8).unwrap());
        let l1_fid = ldoc.add_final_transform(Some(l1)).unwrap();
        assert!(ldoc.translate(l1_fid, 0.1, 0.1).unwrap());
        let l2 = ldoc.duplicate_layer(l1).unwrap();
        let lsnap = Snapshot::new(&ldoc, lpath)
            .with_threads(2)
            .with_stage(preview::PreviewStage::Draft);
        preview::validate_snapshot(&lsnap).unwrap();
        let _ = preview::render(lsnap, &AtomicBool::new(false)).unwrap();
        ldoc.delete_layer(l2).unwrap();
        preview::validate_snapshot(&Snapshot::new(&ldoc, lpath)).unwrap();
    }

    #[test]
    fn variation_spec_is_available_respects_mode_flags() {
        use crate::catalog::VariationSpec;

        let ordinary_only = VariationSpec {
            name: "ordinary_only",
            default_amount: 0.5,
            extra_params: &[],
            windows_supported: true,
            ordinary_supported: true,
            solid_supported: false,
        };
        let solid_only = VariationSpec {
            name: "solid_only",
            default_amount: 0.5,
            extra_params: &[],
            windows_supported: true,
            ordinary_supported: false,
            solid_supported: true,
        };
        assert!(ordinary_only.is_available(false));
        assert!(!ordinary_only.is_available(true));
        assert!(!solid_only.is_available(false));
        assert!(solid_only.is_available(true));
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn validate_solid_snapshot_honors_cpu_no_denoising_flag() {
        // LINUX_CORPUS has denoiser_fallback=true (accepts OIDN), while CPU_NO_DENOISING
        // has denoiser_fallback=false (must fail closed on OIDN).
        let xml = SOLID.replacen("<flame ", r#"<flame ai_post_denoiser="OIDN" "#, 1);
        assert_ne!(SOLID, xml);
        let document = FlameDocument::open(&xml).unwrap();
        let path = Path::new("solid-oidn.flame");
        assert!(preview::validate_snapshot(&Snapshot::new(&document, path)).is_ok());
        assert!(preview::validate_snapshot(
            &Snapshot::new(&document, path).with_cpu_no_denoising(true)
        )
        .is_err());
    }
}
