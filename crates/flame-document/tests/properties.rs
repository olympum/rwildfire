// SPDX-License-Identifier: GPL-3.0-or-later
//! Specification-based property tests for `rwildfire-flame-document`.

use proptest::prelude::*;
use rwildfire_flame_document::{
    AffineVertex, Diagnostic, DocumentError, FlameDocument, Layout, TransformId,
};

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

    #[test]
    fn full_2x3_affine_splicing_preserves_untouched_tokens_and_geometric_invariants(
        c0 in coord(),
        c1 in coord(),
        c2 in coord(),
        c3 in coord(),
        c4 in coord(),
        c5 in coord(),
        n0 in coord(),
        n1 in coord(),
        n2 in coord(),
        n3 in coord(),
        n4 in coord(),
        n5 in coord(),
        sep1 in ws(),
        sep2 in ws(),
        sep3 in ws(),
        sep4 in ws(),
        sep5 in ws(),
        angle_deg in -360i32..=360i32,
        sx in prop_oneof![-4.0_f64..-0.25_f64, 0.25_f64..=4.0_f64],
        sy in prop_oneof![-4.0_f64..-0.25_f64, 0.25_f64..=4.0_f64],
        shx in -2.0_f64..=2.0_f64,
        shy in -2.0_f64..=2.0_f64,
        wx in coord(),
        wy in coord(),
    ) {
        let prefix = "<!-- header --><flame custom=\"keep &amp; ok\">\n  <xform weight=\"1\" coefs=\"";
        let suffix = "\" linear3D=\"1\" nBlur#1#=\"0.5\" />\n  <unknown-node/>\n</flame>\n";
        let init_coefs = [c0, c1, c2, c3, c4, c5];
        let next_coefs = [n0, n1, n2, n3, n4, n5];
        let init_str = [
            c0.to_string(),
            c1.to_string(),
            c2.to_string(),
            c3.to_string(),
            c4.to_string(),
            c5.to_string(),
        ];
        let xml = format!(
            "{prefix}{}{sep1}{}{sep2}{}{sep3}{}{sep4}{}{sep5}{}{suffix}",
            init_str[0], init_str[1], init_str[2], init_str[3], init_str[4], init_str[5]
        );
        let id = TransformId::ordinary(0);

        // 1. set_coefs splices ONLY changed tokens, preserving exact whitespace & surrounding bytes.
        let mut doc = FlameDocument::open(&xml).unwrap();
        let changed = doc.set_coefs(id, next_coefs).unwrap();
        prop_assert_eq!(changed, init_coefs != next_coefs);
        let exp_tok: Vec<String> = (0..6)
            .map(|i| {
                if init_coefs[i] == next_coefs[i] {
                    init_str[i].clone()
                } else {
                    next_coefs[i].to_string()
                }
            })
            .collect();
        let expected_xml = format!(
            "{prefix}{}{sep1}{}{sep2}{}{sep3}{}{sep4}{}{sep5}{}{suffix}",
            exp_tok[0], exp_tok[1], exp_tok[2], exp_tok[3], exp_tok[4], exp_tok[5]
        );
        prop_assert_eq!(doc.xml(), expected_xml.as_str());
        if changed {
            prop_assert!(doc.undo());
            prop_assert_eq!(doc.xml(), xml.as_str());
            prop_assert!(doc.redo());
            prop_assert_eq!(doc.xml(), expected_xml.as_str());
        }

        // 2. rotate_affine matches exact CCW rotation of both basis vectors and leaves origin untouched.
        let mut rot_doc = FlameDocument::open(&xml).unwrap();
        let rad = f64::from(angle_deg).to_radians();
        let (sin_r, cos_r) = rad.sin_cos();
        let _ = rot_doc.rotate_affine(id, rad).unwrap();
        let r = rot_doc.transform(id).unwrap().coefs().unwrap();
        prop_assert_eq!(r[4].to_bits(), c4.to_bits());
        prop_assert_eq!(r[5].to_bits(), c5.to_bits());
        prop_assert!((r[0] - (c0 * cos_r - c1 * sin_r)).abs() <= 1e-10);
        prop_assert!((r[1] - (c0 * sin_r + c1 * cos_r)).abs() <= 1e-10);
        prop_assert!((r[2] - (c2 * cos_r - c3 * sin_r)).abs() <= 1e-10);
        prop_assert!((r[3] - (c2 * sin_r + c3 * cos_r)).abs() <= 1e-10);

        // 3. scale_affine scales X by sx, Y by sy, leaving origin (e, f) untouched.
        let mut sc_doc = FlameDocument::open(&xml).unwrap();
        let _ = sc_doc.scale_affine(id, sx, sy).unwrap();
        let s = sc_doc.transform(id).unwrap().coefs().unwrap();
        prop_assert_eq!(s[4].to_bits(), c4.to_bits());
        prop_assert_eq!(s[5].to_bits(), c5.to_bits());
        prop_assert!((s[0] - c0 * sx).abs() <= 1e-11);
        prop_assert!((s[1] - c1 * sx).abs() <= 1e-11);
        prop_assert!((s[2] - c2 * sy).abs() <= 1e-11);
        prop_assert!((s[3] - c3 * sy).abs() <= 1e-11);

        // 4. shear_affine matches exact basis shear, leaves origin untouched, and shear(0, 0) is no-op.
        let mut sh_doc = FlameDocument::open(&xml).unwrap();
        prop_assert!(!sh_doc.shear_affine(id, 0.0, 0.0).unwrap());
        prop_assert_eq!(sh_doc.revision(), 0);
        let _ = sh_doc.shear_affine(id, shx, shy).unwrap();
        let sh = sh_doc.transform(id).unwrap().coefs().unwrap();
        prop_assert_eq!(sh[4].to_bits(), c4.to_bits());
        prop_assert_eq!(sh[5].to_bits(), c5.to_bits());
        prop_assert!((sh[0] - (c0 + shx * c1)).abs() <= 1e-10);
        prop_assert!((sh[1] - (shy * c0 + c1)).abs() <= 1e-10);
        prop_assert!((sh[2] - (c2 + shx * c3)).abs() <= 1e-10);
        prop_assert!((sh[3] - (shy * c2 + c3)).abs() <= 1e-10);

        // 5. move_affine_vertex moves ONLY the named triangle vertex in world space and keeps the other two pinned.
        let [o0, x0, y0] = FlameDocument::open(&xml)
            .unwrap()
            .transform(id)
            .unwrap()
            .triangle()
            .unwrap();
        for (vertex, expected_verts) in [
            (AffineVertex::Origin, [[wx, wy], x0, y0]),
            (AffineVertex::XAxis, [o0, [wx, wy], y0]),
            (AffineVertex::YAxis, [o0, x0, [wx, wy]]),
        ] {
            let mut vdoc = FlameDocument::open(&xml).unwrap();
            let _ = vdoc.move_affine_vertex(id, vertex, [wx, wy]).unwrap();
            let [o1, x1, y1] = vdoc.transform(id).unwrap().triangle().unwrap();
            for (got, exp) in [o1, x1, y1].into_iter().zip(expected_verts) {
                prop_assert!((got[0] - exp[0]).abs() <= 1e-10);
                prop_assert!((got[1] - exp[1]).abs() <= 1e-10);
            }
            if vdoc.can_undo() {
                prop_assert!(vdoc.undo());
                prop_assert_eq!(vdoc.xml(), xml.as_str());
            }
        }

        // 6. Non-finite inputs, unknown ids, and finite overflow fail closed without corrupting undo/redo.
        let mut nf = FlameDocument::open(&xml).unwrap();
        let _ = nf.set_coefs(id, [1.5, 0.25, -0.25, 1.5, 0.5, -0.5]).unwrap();
        let _ = nf.set_coefs(id, [2.0, 0.0, 0.0, 2.0, 1.0, 1.0]).unwrap();
        prop_assert!(nf.undo());
        let saved_xml = nf.xml().to_owned();
        let saved_rev = nf.revision();
        let saved_undo = nf.can_undo();
        let saved_redo = nf.can_redo();
        prop_assert_eq!(
            nf.set_coefs(id, [f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]),
            Err(DocumentError::NonFiniteCoefs)
        );
        prop_assert_eq!(nf.rotate_affine(id, f64::INFINITY), Err(DocumentError::NonFiniteCoefs));
        prop_assert_eq!(nf.scale_affine(id, f64::NAN, 1.0), Err(DocumentError::NonFiniteCoefs));
        prop_assert_eq!(nf.shear_affine(id, 0.0, f64::NEG_INFINITY), Err(DocumentError::NonFiniteCoefs));
        prop_assert_eq!(
            nf.move_affine_vertex(id, AffineVertex::XAxis, [f64::NAN, 0.0]),
            Err(DocumentError::NonFiniteCoefs)
        );
        prop_assert_eq!(
            nf.set_coefs(TransformId::ordinary(99), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            Err(DocumentError::UnknownTransform(TransformId::ordinary(99)))
        );
        prop_assert_eq!(nf.xml(), saved_xml.as_str());
        prop_assert_eq!(nf.revision(), saved_rev);
        prop_assert_eq!(nf.can_undo(), saved_undo);
        prop_assert_eq!(nf.can_redo(), saved_redo);
    }
}

#[test]
fn affine_edge_cases_preserve_spellings_shortcircuit_large_origin_and_handle_overflow_safe_centroid(
) {
    // 1. Preserved `-0` and exponent spellings stay verbatim on untouched tokens.
    let spell_xml = "<flame><xform coefs=\"1e0 -0.0 0.00 1.0e+0 0.5 -0.25\" /></flame>";
    let mut doc = FlameDocument::open(spell_xml).unwrap();
    let id = TransformId::ordinary(0);
    assert!(doc.set_coefs(id, [1.0, 0.0, 0.0, 1.0, 2.0, -0.25]).unwrap());
    assert_eq!(
        doc.xml(),
        "<flame><xform coefs=\"1e0 -0.0 0.00 1.0e+0 2 -0.25\" /></flame>"
    );

    // 2. Moving Origin to its exact current large value is a no-op (no basis loss, Redo preserved).
    let large_xml = "<flame><xform coefs=\"1 0 0 1 9007199254740992 0\" /></flame>";
    let mut ldoc = FlameDocument::open(large_xml).unwrap();
    assert!(ldoc
        .move_affine_vertex(id, AffineVertex::Origin, [9007199254740992.0, 1.0])
        .unwrap());
    assert!(ldoc.undo());
    assert!(ldoc.can_redo());
    assert!(!ldoc
        .move_affine_vertex(id, AffineVertex::Origin, [9007199254740992.0, 0.0])
        .unwrap());
    assert!(ldoc.can_redo());
    assert_eq!(ldoc.xml(), large_xml);

    // 3. Overflow-safe centroid succeeds even when all three vertices are at f64::MAX.
    let max_xml = format!("<flame><xform coefs=\"0 0 0 0 {} 0\" /></flame>", f64::MAX);
    let mdoc = FlameDocument::open(&max_xml).unwrap();
    let centroid = mdoc.transform(id).unwrap().triangle_centroid().unwrap();
    assert!(centroid[0].is_finite() && (centroid[0] - f64::MAX).abs() / f64::MAX < 1e-12);

    // 4. Finite scale/shear arithmetic overflow fails closed without changing XML.
    let mut odoc = FlameDocument::open(&format!(
        "<flame><xform coefs=\"{} 0 0 1 0 0\" /></flame>",
        1.0e308_f64
    ))
    .unwrap();
    assert_eq!(
        odoc.scale_affine(id, 10.0, 1.0),
        Err(DocumentError::NonFiniteCoefs)
    );
    assert_eq!(
        odoc.shear_affine(id, 0.0, 10.0),
        Err(DocumentError::NonFiniteCoefs)
    );
    assert_eq!(odoc.revision(), 0);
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
