// SPDX-License-Identifier: GPL-3.0-or-later
use crate::document::{Drag, OpenDocument};
use crate::preview::{self, Snapshot};
use rwildfire_flame_document::{FlameDocument, TransformId};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const ORDINARY: &str = include_str!("../../../fixtures/translation-only.flame");
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn solid_cpu_backend_can_stop_during_sampling() {
    let seen = Cell::new(0);
    let cancel_during_work = || {
        seen.set(seen.get() + 1);
        seen.get() >= 16
    };
    assert_eq!(
        rwildfire_cpu::render_solid_preview(SOLID, cancel_during_work).unwrap_err(),
        "render cancelled"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_preview_reports_the_linux_renderer_boundary() {
    let document = FlameDocument::open(ORDINARY).unwrap();
    let error = match preview::render(
        Snapshot::new(&document, Path::new("demo.flame")),
        &AtomicBool::new(false),
    ) {
        Ok(_) => panic!("Windows preview unexpectedly rendered"),
        Err(error) => error,
    };
    assert_eq!(error, preview::UNAVAILABLE_REASON);
}
