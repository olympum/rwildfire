// SPDX-License-Identifier: GPL-3.0-or-later
use rwildfire_flame_document::{Diagnostic, DocumentError, FlameDocument, Layout, TransformId};

const ORDINARY: &str = include_str!("../../../fixtures/translation-only.flame");
const SOLID: &str = include_str!("../../../fixtures/solid-waves22.flame");
const LAYERED: &str = include_str!("../../../fixtures/layer-rounds.flame");

#[test]
fn opens_ordinary_flame_with_planar_transforms() {
    let document = FlameDocument::open(ORDINARY).expect("ordinary fixture opens");

    assert_eq!(document.layout(), Layout::Ordinary);
    assert!(!document.is_solid());
    assert_eq!(document.layer_count(), 1);
    assert_eq!(document.transforms().len(), 3);
    assert!(document.diagnostics().is_empty());
    assert_eq!(document.xml(), ORDINARY);
    assert_eq!(document.save(), ORDINARY);

    let transform = document
        .transform(TransformId::ordinary(0))
        .expect("first transform");
    assert_eq!(
        transform.coefs(),
        Some([0.55, 0.12, -0.12, 0.55, -0.48, -0.22])
    );
    assert_eq!(transform.translation(), Some([-0.48, -0.22]));
    assert!(transform.is_editable());
    assert_eq!(transform.id(), TransformId::ordinary(0));
    assert_eq!(TransformId::ordinary(0).layer(), None);
    assert_eq!(TransformId::ordinary(0).index(), 0);
}

#[test]
fn opens_solid_and_layered_layouts() {
    let solid = FlameDocument::open(SOLID).expect("solid fixture opens");
    assert_eq!(solid.layout(), Layout::Ordinary);
    assert!(solid.is_solid());
    assert_eq!(solid.transforms().len(), 3);
    assert!(solid.diagnostics().is_empty());
    assert_eq!(
        solid
            .transform(TransformId::ordinary(1))
            .expect("second solid transform")
            .translation(),
        Some([0.45, -0.25])
    );

    let layered = FlameDocument::open(LAYERED).expect("layered fixture opens");
    assert_eq!(layered.layout(), Layout::Layered);
    assert!(!layered.is_solid());
    assert_eq!(layered.layer_count(), 3);
    assert_eq!(layered.transforms().len(), 6);
    assert!(layered.diagnostics().is_empty());
    assert_eq!(
        layered
            .transform(TransformId::layered(0, 0))
            .expect("first transform of layer 0")
            .translation(),
        Some([-0.26, -0.12])
    );
    assert_eq!(
        layered
            .transform(TransformId::layered(2, 1))
            .expect("second transform of layer 2")
            .translation(),
        Some([0.23, 0.17])
    );
    assert_eq!(layered.transform(TransformId::ordinary(0)), None);
    assert_eq!(layered.transform(TransformId::layered(1, 2)), None);
}

#[test]
fn ordinary_translation_edit_changes_only_translation_tokens_and_undoes_exactly() {
    let mut document = FlameDocument::open(ORDINARY).expect("ordinary fixture opens");
    let original = document.xml().to_owned();
    let id = TransformId::ordinary(0);

    assert!(document.set_translation(id, 1.25, -2.5).unwrap());

    let expected = original.replacen(
        "0.55 0.12 -0.12 0.55 -0.48 -0.22",
        "0.55 0.12 -0.12 0.55 1.25 -2.5",
        1,
    );
    assert_eq!(document.xml(), expected);
    assert_eq!(
        document
            .transform(id)
            .expect("edited transform")
            .translation(),
        Some([1.25, -2.5])
    );
    assert_eq!(document.revision(), 1);
    assert!(document.can_undo());
    assert!(!document.can_redo());

    assert!(document.undo());
    assert_eq!(document.xml(), original);
    assert_eq!(
        document
            .transform(id)
            .expect("restored transform")
            .translation(),
        Some([-0.48, -0.22])
    );
    assert!(!document.can_undo());
    assert!(document.can_redo());
    assert_eq!(document.revision(), 2);
}

#[test]
fn solid_translation_edit_and_undo_restore_exact_bytes() {
    let mut document = FlameDocument::open(SOLID).expect("solid fixture opens");
    let original = document.xml().to_owned();
    let id = TransformId::ordinary(0);

    assert!(document.set_translation(id, 1.25, -2.5).unwrap());
    assert!(document
        .xml()
        .contains(r#"coefs="0.55 0.12 -0.12 0.55 1.25 -2.5""#));
    assert!(document.xml().contains("sld_render_enabled=\"1\""));
    assert!(document.xml().contains("waves22_freqx=\"8.7\""));

    assert!(document.undo());
    assert_eq!(document.xml(), original);
}

#[test]
fn layered_translation_edit_preserves_other_layers_and_final_xform() {
    let mut document = FlameDocument::open(LAYERED).expect("layered fixture opens");
    let original = document.xml().to_owned();
    let id = TransformId::layered(0, 0);

    assert!(document.set_translation(id, 1.5, -2.5).unwrap());

    let expected = original.replacen(
        "0.58 0.14 -0.14 0.58 -0.26 -0.12",
        "0.58 0.14 -0.14 0.58 1.5 -2.5",
        1,
    );
    assert_eq!(document.xml(), expected);
    assert!(document
        .xml()
        .contains("<finalxform coefs=\"0.94 0.08 -0.12 0.96 0.03 -0.02\""));
    assert!(document
        .xml()
        .contains("<layer name=\"Layer 3\" visible=\"1\" weight=\"0.661\" density=\"0.91\">"));

    assert!(document.undo());
    assert_eq!(document.xml(), original);
}

#[test]
fn unknown_xml_is_reported_and_retained_after_edit_and_undo() {
    let xml = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<?editor preserve='me'?>\n",
        "<!-- π before the transform -->\n",
        "<flame name='custom' future_attr='α'>\n",
        "  <xform weight='1' coefs='1  0\t0 1 0 0' future_xform_attr='keep'/>\n",
        "  <future-plugin mode='opaque'><nested key='v'/></future-plugin>\n",
        "</flame>\n",
    );
    let mut document = FlameDocument::open(xml).expect("unknown elements do not block opening");

    assert_eq!(document.diagnostics().len(), 1);
    assert!(matches!(
        &document.diagnostics()[0],
        Diagnostic::UnsupportedElement { path, name }
            if path.as_str() == "flame" && name == "future-plugin"
    ));

    let id = TransformId::ordinary(0);
    assert!(document.set_translation(id, 2.0, -3.0).unwrap());
    let expected = xml.replace("1  0\t0 1 0 0", "1  0\t0 1 2 -3");
    assert_eq!(document.xml(), expected);
    assert!(document.xml().contains("future_attr='α'"));
    assert!(document.xml().contains("future_xform_attr='keep'"));
    assert!(document
        .xml()
        .contains("<future-plugin mode='opaque'><nested key='v'/></future-plugin>"));
    assert!(document.xml().contains("<?editor preserve='me'?>"));
    assert!(document.xml().contains("<!-- π before the transform -->"));

    assert!(document.undo());
    assert_eq!(document.xml(), xml);
}

#[test]
fn unknown_layer_children_are_reported_at_their_parent_path() {
    let xml = concat!(
        "<jwf-flame name='layered-custom'>\n",
        "  <layer name='Layer 1' visible='1'>\n",
        "    <xform weight='1' coefs='1 0 0 1 0 0'/>\n",
        "    <future-child keep='yes'/>\n",
        "  </layer>\n",
        "</jwf-flame>\n",
    );
    let mut document = FlameDocument::open(xml).expect("layered custom doc opens");
    assert_eq!(document.layout(), Layout::Layered);
    assert!(matches!(
        &document.diagnostics()[0],
        Diagnostic::UnsupportedElement { path, name }
            if path.as_str() == "jwf-flame/layer[0]" && name == "future-child"
    ));

    assert!(document
        .set_translation(TransformId::layered(0, 0), 0.5, 1.5)
        .unwrap());
    assert!(document.xml().contains("<future-child keep='yes'/>"));
}

#[test]
fn unreadable_coefs_are_reported_and_never_rewritten() {
    let xml = "<flame name='bad'><xform coefs='1 2 3'/><xform weight='1'/><xform coefs='1 0 0 1 0 0'/></flame>";
    let mut document = FlameDocument::open(xml).expect("bad coefs do not block opening");

    assert_eq!(document.transforms().len(), 3);
    assert!(document.diagnostics().iter().any(|diagnostic| matches!(
        diagnostic,
        Diagnostic::MalformedCoefs { transform, .. }
            if *transform == TransformId::ordinary(0)
    )));
    assert!(document.diagnostics().iter().any(|diagnostic| matches!(
        diagnostic,
        Diagnostic::MissingCoefs { transform }
            if *transform == TransformId::ordinary(1)
    )));
    assert!(!document
        .transform(TransformId::ordinary(0))
        .expect("first transform")
        .is_editable());

    assert!(matches!(
        document.set_translation(TransformId::ordinary(0), 1.0, 2.0),
        Err(DocumentError::MalformedCoefs { .. })
    ));
    assert!(matches!(
        document.set_translation(TransformId::ordinary(1), 1.0, 2.0),
        Err(DocumentError::MissingCoefs(_))
    ));
    assert_eq!(document.xml(), xml);
    assert_eq!(document.revision(), 0);
    assert!(!document.can_undo());

    assert!(document
        .set_translation(TransformId::ordinary(2), 1.0, 2.0)
        .unwrap());
    assert_eq!(
        document
            .transform(TransformId::ordinary(2))
            .expect("third transform")
            .translation(),
        Some([1.0, 2.0])
    );
    assert!(document.undo());
    assert_eq!(document.xml(), xml);
}

#[test]
fn translate_is_relative_and_noop_deltas_do_not_create_undo() {
    let xml = "<flame name='custom'><xform coefs='1 0 0 1 0 0'/></flame>";
    let mut document = FlameDocument::open(xml).expect("custom doc opens");
    let id = TransformId::ordinary(0);

    assert!(document.translate(id, 1.5, -2.25).unwrap());
    assert_eq!(
        document.xml(),
        "<flame name='custom'><xform coefs='1 0 0 1 1.5 -2.25'/></flame>"
    );
    assert_eq!(document.revision(), 1);

    assert!(!document.translate(id, 0.0, 0.0).unwrap());
    assert_eq!(document.revision(), 1);
    assert!(document.can_undo());
    assert!(document.undo());
    assert_eq!(document.xml(), xml);
}

#[test]
fn undo_redo_and_new_edit_clear_redo() {
    let mut document = FlameDocument::open(ORDINARY).expect("ordinary fixture opens");
    let original = document.xml().to_owned();
    let id = TransformId::ordinary(0);

    assert!(document.set_translation(id, 1.0, 1.0).unwrap());
    let first = document.xml().to_owned();
    assert!(document.set_translation(id, 2.0, 2.0).unwrap());
    let second = document.xml().to_owned();
    assert_ne!(first, second);
    assert_eq!(document.revision(), 2);

    assert!(document.undo());
    assert_eq!(document.xml(), first);
    assert!(document.undo());
    assert_eq!(document.xml(), original);
    assert!(document.redo());
    assert_eq!(document.xml(), first);
    assert_eq!(document.revision(), 5);

    assert!(document.set_translation(id, 3.0, 3.0).unwrap());
    let third = document.xml().to_owned();
    assert!(!document.can_redo());
    assert!(!document.redo());
    assert_eq!(document.xml(), third);
}

#[test]
fn rejects_malformed_and_non_flame_xml() {
    assert!(matches!(
        FlameDocument::open("<flame>"),
        Err(DocumentError::MalformedXml(_))
    ));
    assert!(matches!(
        FlameDocument::open("<not-flame/>"),
        Err(DocumentError::UnsupportedRoot(_))
    ));
    assert!(matches!(
        FlameDocument::open("<f:flame xmlns:f='urn:example'/>"),
        Err(DocumentError::UnsupportedRoot(_))
    ));
}

#[test]
fn unknown_transform_addresses_and_non_finite_values_change_nothing() {
    let mut document = FlameDocument::open(LAYERED).expect("layered fixture opens");
    let original = document.xml().to_owned();

    assert!(matches!(
        document.set_translation(TransformId::layered(1, 2), 0.0, 0.0),
        Err(DocumentError::UnknownTransform(_))
    ));
    assert!(matches!(
        document.set_translation(TransformId::ordinary(0), 0.0, 0.0),
        Err(DocumentError::UnknownTransform(_))
    ));
    assert!(matches!(
        document.set_translation(TransformId::layered(0, 0), f64::NAN, 0.0),
        Err(DocumentError::NonFiniteTranslation)
    ));
    assert!(matches!(
        document.translate(TransformId::layered(0, 0), 0.0, f64::INFINITY),
        Err(DocumentError::NonFiniteTranslation)
    ));
    assert_eq!(document.xml(), original);
    assert_eq!(document.revision(), 0);
}

#[test]
fn saved_xml_reopens_with_the_edited_translation() {
    let mut document = FlameDocument::open(ORDINARY).expect("ordinary fixture opens");
    let id = TransformId::ordinary(0);
    assert!(document.set_translation(id, 1.25, -2.5).unwrap());

    let saved = document.save().to_owned();
    let reopened = FlameDocument::open(&saved).expect("saved XML reopens");
    assert_eq!(reopened.xml(), saved);
    assert_eq!(
        reopened
            .transform(id)
            .expect("reopened transform")
            .translation(),
        Some([1.25, -2.5])
    );
    assert!(reopened.diagnostics().is_empty());
}

#[test]
fn setting_the_same_translation_is_a_noop() {
    let mut document = FlameDocument::open(ORDINARY).expect("ordinary fixture opens");
    let original = document.xml().to_owned();
    let id = TransformId::ordinary(0);

    assert!(!document.set_translation(id, -0.48, -0.22).unwrap());
    assert_eq!(document.xml(), original);
    assert_eq!(document.revision(), 0);
    assert!(!document.can_undo());
}

#[test]
fn removing_lineart_and_qode_cleans_up_legacy_parameter_aliases() {
    let xml = r#"<flame size="64 64" center="0 0" scale="20">
  <xform weight="1" color="0.5" symmetry="0" linear3D="0.5" linearT="0.4" lT_powX="1.2" lT_powY="0.8" q_ode="0.3" q_ode01="0.1" q_ode03="0.5" q_ode12="-0.2" coefs="1 0 0 1 0 0" />
</flame>"#;
    let mut doc = FlameDocument::open(xml).expect("opens");
    let id = TransformId::ordinary(0);
    let vars = doc.transform(id).unwrap().variations();
    let names: Vec<_> = vars.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, vec!["linear3D", "linearT", "q_ode"]);
    assert!(doc.remove_xform_variation(id, "linearT").unwrap());
    assert!(!doc.xml().contains("lT_powX"));
    assert!(!doc.xml().contains("lT_powY"));
    assert!(doc.remove_xform_variation(id, "q_ode").unwrap());
    assert!(!doc.xml().contains("q_ode01"));
    assert!(!doc.xml().contains("q_ode03"));
    assert!(!doc.xml().contains("q_ode12"));
}
