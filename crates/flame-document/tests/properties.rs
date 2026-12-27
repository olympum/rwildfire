// SPDX-License-Identifier: GPL-3.0-or-later
//! Specification-based property tests for `rwildfire-flame-document`.

use proptest::prelude::*;
use rwildfire_flame_document::{Diagnostic, DocumentError, FlameDocument, Layout, TransformId};

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 96,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn coord() -> impl Strategy<Value = f64> {
    (-1000i32..=1000i32).prop_map(|n| f64::from(n) / 16.0)
}

fn ws() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just(' '), Just('\t')], 1..=3)
        .prop_map(|chars| chars.into_iter().collect())
}

fn opt_ws() -> impl Strategy<Value = String> {
    proptest::collection::vec(prop_oneof![Just(' '), Just('\t')], 0..=2)
        .prop_map(|chars| chars.into_iter().collect())
}

#[derive(Clone, Debug)]
enum Op {
    Translate { idx: usize, dx: f64, dy: f64 },
    Set { idx: usize, x: f64, y: f64 },
    Undo,
    Redo,
}

fn op_strategy(xform_count: usize) -> impl Strategy<Value = Op> {
    prop_oneof![
        // Single-axis and dual-axis translates (including explicit zeros on either axis).
        (0..xform_count, coord(), Just(0.0)).prop_map(|(idx, dx, dy)| Op::Translate {
            idx,
            dx,
            dy
        }),
        (0..xform_count, Just(0.0), coord()).prop_map(|(idx, dx, dy)| Op::Translate {
            idx,
            dx,
            dy
        }),
        (0..xform_count, coord(), coord()).prop_map(|(idx, dx, dy)| Op::Translate { idx, dx, dy }),
        (0..xform_count, coord(), coord()).prop_map(|(idx, x, y)| Op::Set { idx, x, y }),
        Just(Op::Undo),
        Just(Op::Redo),
    ]
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn arbitrary_edit_undo_redo_sequences_match_independent_splice_model(
        c0 in coord(),
        c1 in coord(),
        c2 in coord(),
        c3 in coord(),
        tx in coord(),
        ty in coord(),
        lead in opt_ws(),
        trail in opt_ws(),
        sep1 in ws(),
        sep2 in ws(),
        sep3 in ws(),
        sep4 in ws(),
        sep5 in ws(),
        layered in any::<bool>(),
        ops in proptest::collection::vec(op_strategy(2), 1..=16),
    ) {
        let render_xml = |a_tx: &str, a_ty: &str, b_tx: &str, b_ty: &str| {
            let coefs_a = format!("{lead}{c0}{sep1}{c1}{sep2}{c2}{sep3}{c3}{sep4}{a_tx}{sep5}{a_ty}{trail}");
            let coefs_b = format!("0.5 0 0 0.5 {b_tx} {b_ty}");
            if layered {
                format!(
                    "<!-- keep comment -->\n<jwf-flame custom=\"keep &amp; ok\">\n  <layer weight=\"1\">\n    <xform weight=\"1\" coefs=\"{coefs_a}\" linear3D=\"1\" />\n    <xform weight=\"1\" coefs=\"{coefs_b}\" linear3D=\"1\" />\n    <finalxform weight=\"0\" coefs=\"1 0 0 1 0 0\" />\n    <bgxform weight=\"0\" coefs=\"1 0 0 1 0 0\" />\n    <palette count=\"1\" format=\"RGB\">000000</palette>\n  </layer>\n</jwf-flame>\n"
                )
            } else {
                format!(
                    "<!-- keep comment -->\n<flame custom=\"keep &amp; ok\" sld_render_enabled=\"1\">\n  <xform weight=\"1\" coefs=\"{coefs_a}\" linear3D=\"1\" />\n  <xform weight=\"1\" coefs=\"{coefs_b}\" linear3D=\"1\" />\n  <finalxform weight=\"0\" coefs=\"1 0 0 1 0 0\" />\n  <bgxform weight=\"0\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"1\" format=\"RGB\">000000</palette>\n</flame>\n"
                )
            }
        };

        let init_state = (tx.to_string(), ty.to_string(), "-1.25".to_owned(), "2.5".to_owned());
        let xml = render_xml(&init_state.0, &init_state.1, &init_state.2, &init_state.3);

        let mut doc = FlameDocument::open(&xml).unwrap();
        prop_assert_eq!(doc.layout(), if layered { Layout::Layered } else { Layout::Ordinary });
        prop_assert_eq!(doc.is_solid(), !layered);
        prop_assert_eq!(doc.layer_count(), 1);
        prop_assert!(doc.diagnostics().is_empty(), "valid finalxform/bgxform/palette must produce zero diagnostics");
        prop_assert_eq!(doc.transforms().len(), 2);

        let id_for = |idx: usize| {
            if layered {
                TransformId::layered(0, idx)
            } else {
                TransformId::ordinary(idx)
            }
        };

        // Independent state + XML model: never copies doc.xml().
        let mut history = vec![(
            [tx, ty, -1.25, 2.5],
            init_state,
        )];
        let mut cursor = 0usize;
        let mut expected_rev = 0u64;

        for op in ops {
            match op {
                Op::Translate { idx, dx, dy } => {
                    let id = id_for(idx);
                    let (mut nums, mut tokens) = history[cursor].clone();
                    let (cur_x, cur_y) = if idx == 0 { (nums[0], nums[1]) } else { (nums[2], nums[3]) };
                    let (nx, ny) = (cur_x + dx, cur_y + dy);
                    let changed = doc.translate(id, dx, dy).unwrap();
                    let should_change = cur_x != nx || cur_y != ny;
                    prop_assert_eq!(changed, should_change);
                    if should_change {
                        if idx == 0 {
                            if cur_x != nx { nums[0] = nx; tokens.0 = nx.to_string(); }
                            if cur_y != ny { nums[1] = ny; tokens.1 = ny.to_string(); }
                        } else {
                            if cur_x != nx { nums[2] = nx; tokens.2 = nx.to_string(); }
                            if cur_y != ny { nums[3] = ny; tokens.3 = ny.to_string(); }
                        }
                        expected_rev += 1;
                        history.truncate(cursor + 1);
                        history.push((nums, tokens));
                        cursor += 1;
                    }
                }
                Op::Set { idx, x, y } => {
                    let id = id_for(idx);
                    let (mut nums, mut tokens) = history[cursor].clone();
                    let (cur_x, cur_y) = if idx == 0 { (nums[0], nums[1]) } else { (nums[2], nums[3]) };
                    let changed = doc.set_translation(id, x, y).unwrap();
                    let should_change = cur_x != x || cur_y != y;
                    prop_assert_eq!(changed, should_change);
                    if should_change {
                        if idx == 0 {
                            if cur_x != x { nums[0] = x; tokens.0 = x.to_string(); }
                            if cur_y != y { nums[1] = y; tokens.1 = y.to_string(); }
                        } else {
                            if cur_x != x { nums[2] = x; tokens.2 = x.to_string(); }
                            if cur_y != y { nums[3] = y; tokens.3 = y.to_string(); }
                        }
                        expected_rev += 1;
                        history.truncate(cursor + 1);
                        history.push((nums, tokens));
                        cursor += 1;
                    }
                }
                Op::Undo => {
                    let undone = doc.undo();
                    prop_assert_eq!(undone, cursor > 0);
                    if undone {
                        cursor -= 1;
                        expected_rev += 1;
                    }
                }
                Op::Redo => {
                    let redone = doc.redo();
                    prop_assert_eq!(redone, cursor + 1 < history.len());
                    if redone {
                        cursor += 1;
                        expected_rev += 1;
                    }
                }
            }
            let (ref nums, ref tok) = history[cursor];
            let expected_xml = render_xml(&tok.0, &tok.1, &tok.2, &tok.3);
            prop_assert_eq!(doc.xml(), expected_xml.as_str());
            prop_assert_eq!(doc.save(), expected_xml.as_str());
            prop_assert_eq!(doc.revision(), expected_rev);
            prop_assert_eq!(doc.can_undo(), cursor > 0);
            prop_assert_eq!(doc.can_redo(), cursor + 1 < history.len());
            prop_assert_eq!(doc.transform(id_for(0)).unwrap().coefs().unwrap(), [c0, c1, c2, c3, nums[0], nums[1]]);
            prop_assert_eq!(doc.transform(id_for(1)).unwrap().coefs().unwrap(), [0.5, 0.0, 0.0, 0.5, nums[2], nums[3]]);
        }

        // Unwind exactly `cursor` undos to verify byte-exact restoration to the original XML.
        for _ in 0..cursor {
            prop_assert!(doc.undo());
        }
        prop_assert!(!doc.undo());
        prop_assert_eq!(doc.xml(), xml.as_str());
        let owned = doc.into_xml();
        prop_assert_eq!(owned, xml);
    }

    #[test]
    fn half_nonfinite_and_overflowing_edits_fail_before_lookup_without_corrupting_history(
        finite in coord(),
        bad in prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)],
    ) {
        let xml = "<flame><xform coefs=\"1 0 0 1 1e308 -1e308\" /></flame>";
        let mut doc = FlameDocument::open(xml).unwrap();
        let id = TransformId::ordinary(0);
        let unknown = TransformId::ordinary(99);
        // Create both undo and redo history before testing rejections.
        prop_assert!(doc.set_translation(id, 1.0, 2.0).unwrap());
        prop_assert!(doc.set_translation(id, 3.0, 4.0).unwrap());
        prop_assert!(doc.undo());
        prop_assert!(doc.can_undo() && doc.can_redo());
        let snapshot_xml = doc.xml().to_owned();
        let snapshot_rev = doc.revision();

        // Check non-finite rejection on both known and unknown ids after EACH call.
        for (target, is_translate, x, y) in [
            (id, false, finite, bad),
            (id, false, bad, finite),
            (unknown, false, finite, bad),
            (unknown, false, bad, finite),
            (id, true, finite, bad),
            (id, true, bad, finite),
            (unknown, true, finite, bad),
            (unknown, true, bad, finite),
        ] {
            let result = if is_translate {
                doc.translate(target, x, y)
            } else {
                doc.set_translation(target, x, y)
            };
            prop_assert_eq!(result, Err(DocumentError::NonFiniteTranslation));
            prop_assert_eq!(doc.xml(), snapshot_xml.as_str());
            prop_assert_eq!(doc.revision(), snapshot_rev);
            prop_assert!(doc.can_undo() && doc.can_redo());
        }

        // Check finite-delta sum overflow individually after each call.
        let mut big = FlameDocument::open(xml).unwrap();
        for (dx, dy) in [(1.0e308, 0.0), (0.0, -1.0e308)] {
            prop_assert_eq!(big.translate(id, dx, dy), Err(DocumentError::NonFiniteTranslation));
            prop_assert_eq!(big.xml(), xml);
            prop_assert_eq!(big.revision(), 0);
            prop_assert!(!big.can_undo());
        }
    }

    #[test]
    fn transform_id_accessors_and_display_match_address(
        layer in 0usize..64,
        index in 0usize..64,
    ) {
        let ord = TransformId::ordinary(index);
        prop_assert_eq!(ord.layer(), None);
        prop_assert_eq!(ord.index(), index);
        prop_assert_eq!(ord.to_string(), format!("xform[{index}]"));

        let lay = TransformId::layered(layer, index);
        prop_assert_eq!(lay.layer(), Some(layer));
        prop_assert_eq!(lay.index(), index);
        prop_assert_eq!(lay.to_string(), format!("layer[{layer}]/xform[{index}]"));
    }
}

#[test]
fn nested_children_inside_transforms_and_error_display_are_reported() {
    let xml = concat!(
        "<flame>",
        "  <xform coefs=\"1 0 0 1 0 0\"><extra-x /></xform>",
        "  <finalxform coefs=\"1 0 0 1 0 0\"><extra-f /></finalxform>",
        "  <bgxform coefs=\"1 0 0 1 0 0\"><extra-b /></bgxform>",
        "</flame>"
    );
    let doc = FlameDocument::open(xml).unwrap();
    assert_eq!(
        doc.diagnostics(),
        &[
            Diagnostic::UnsupportedElement {
                path: "flame/xform[0]".to_owned(),
                name: "extra-x".to_owned(),
            },
            Diagnostic::UnsupportedElement {
                path: "flame/finalxform".to_owned(),
                name: "extra-f".to_owned(),
            },
            Diagnostic::UnsupportedElement {
                path: "flame/bgxform".to_owned(),
                name: "extra-b".to_owned(),
            },
        ]
    );

    assert!(DocumentError::MalformedXml("bad".to_owned())
        .to_string()
        .contains("bad"));
    assert!(DocumentError::UnsupportedRoot("svg".to_owned())
        .to_string()
        .contains("svg"));
    assert!(DocumentError::UnknownTransform(TransformId::ordinary(2))
        .to_string()
        .contains("xform[2]"));
    assert!(DocumentError::MissingCoefs(TransformId::layered(1, 0))
        .to_string()
        .contains("layer[1]/xform[0]"));
    assert!(DocumentError::MalformedCoefs {
        transform: TransformId::ordinary(0),
        reason: "short".to_owned(),
    }
    .to_string()
    .contains("short"));
    assert!(DocumentError::NonFiniteTranslation
        .to_string()
        .contains("finite"));
    assert!(DocumentError::InvalidAttributeSpan {
        transform: TransformId::ordinary(0),
        attribute: "coefs",
    }
    .to_string()
    .contains("coefs"));
    assert!(!DocumentError::EditNotApplied.to_string().is_empty());
}
