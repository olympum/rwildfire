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

proptest! {
    #![proptest_config(config())]

    #[test]
    fn xform_scalar_variation_and_lifecycle_splicing_preserves_bytes_and_enforces_guards(
        weight in 0.0_f64..=50.0_f64,
        color in 0.0_f64..=1.0_f64,
        symmetry in -1.0_f64..=1.0_f64,
        opacity in 0.0_f64..=1.0_f64,
        var_amt in -10.0_f64..=10.0_f64,
        param_val in -10.0_f64..=10.0_f64,
        layered in any::<bool>(),
    ) {
        let base_xml = if layered {
            concat!(
                "<!-- keep -->\n",
                "<jwf-flame>\n",
                "  <layer weight=\"1\">\n",
                "    <xform weight=\"1\" color=\"0.2\" symmetry=\"0.1\" coefs=\"1 0 0 1 0 0\" waves=\"0.4\" waves2=\"0.6\" waves2_freqx=\"2\" nBlur=\"0.3\" nBlur_numEdges=\"4\" nBlur#1#=\"0.5\" nBlur#1#_numEdges=\"6\" />\n",
                "  </layer>\n",
                "</jwf-flame>\n",
            )
        } else {
            concat!(
                "<!-- keep -->\n",
                "<flame name=\"v\" sld_render_enabled=\"1\">\n",
                "  <xform weight=\"1\" color=\"0.2\" symmetry=\"0.1\" coefs=\"1 0 0 1 0 0\" waves=\"0.4\" waves2=\"0.6\" waves2_freqx=\"2\" nBlur=\"0.3\" nBlur_numEdges=\"4\" nBlur#1#=\"0.5\" nBlur#1#_numEdges=\"6\" />\n",
                "</flame>\n",
            )
        };
        let id0 = if layered {
            TransformId::layered(0, 0)
        } else {
            TransformId::ordinary(0)
        };
        let mut doc = FlameDocument::open(base_xml).unwrap();

        // 1. Scalar updates (existing & inserted opacity) preserve untouched XML and reject out-of-range.
        let _ = doc.set_weight(id0, weight).unwrap();
        let _ = doc.set_color(id0, color).unwrap();
        let _ = doc.set_symmetry(id0, symmetry).unwrap();
        let _ = doc.set_opacity(id0, opacity).unwrap();
        let tf = doc.transform(id0).unwrap();
        prop_assert_eq!(tf.weight(), Some(weight));
        prop_assert_eq!(tf.color(), Some(color));
        prop_assert_eq!(tf.symmetry(), Some(symmetry));
        prop_assert_eq!(tf.opacity(), Some(opacity));
        prop_assert!(doc.xml().contains("<!-- keep -->"));
        prop_assert!(doc.xml().contains("nBlur#1#=\"0.5\" nBlur#1#_numEdges=\"6\""));

        // Out-of-range / non-finite scalar values fail closed without changing XML or revision.
        let snap_xml = doc.xml().to_owned();
        let snap_rev = doc.revision();
        prop_assert!(doc.set_weight(id0, -0.1).is_err());
        prop_assert!(doc.set_color(id0, 1.01).is_err());
        prop_assert!(doc.set_symmetry(id0, -1.5).is_err());
        prop_assert!(doc.set_opacity(id0, -0.01).is_err());
        prop_assert!(doc.set_xform_numeric_attr(id0, "coefs", 1.0).is_err());
        prop_assert!(doc.set_xform_numeric_attr(id0, "bad attr", 1.0).is_err());
        prop_assert!(doc.set_xform_numeric_attr(id0, "nBlur#99999#", 1.0).is_err());
        prop_assert!(doc.set_xform_numeric_attr(id0, "swirl", f64::NAN).is_err());
        prop_assert_eq!(doc.xml(), snap_xml.as_str());
        prop_assert_eq!(doc.revision(), snap_rev);

        // 2. Editing #N#-indexed variation & parameter preserves sibling `nBlur` and `waves2`.
        let _ = doc.set_xform_numeric_attr(id0, "nBlur#1#", var_amt).unwrap();
        let _ = doc.set_xform_numeric_attr(id0, "nBlur#1#_numEdges", param_val).unwrap();
        let _ = doc.set_xform_numeric_attr(id0, "swirl", var_amt).unwrap();
        let vars = doc.transform(id0).unwrap().variations();
        let nb1 = vars.iter().find(|v| v.name == "nBlur#1#").unwrap();
        prop_assert_eq!(nb1.amount, var_amt);
        prop_assert!(nb1.params.iter().any(|(k, _, n)| k == "nBlur#1#_numEdges" && *n == Some(param_val)));
        let nb0 = vars.iter().find(|v| v.name == "nBlur").unwrap();
        prop_assert_eq!(nb0.amount, 0.3);

        // 3. Removing `waves` does NOT remove `waves2` or `waves2_freqx`; removing `nBlur#1#` keeps `nBlur`.
        prop_assert!(doc.remove_xform_variation(id0, "waves").unwrap());
        prop_assert!(!doc.remove_xform_variation(id0, "waves").unwrap());
        prop_assert!(doc.xml().contains("waves2=\"0.6\" waves2_freqx=\"2\""));
        prop_assert!(doc.remove_xform_variation(id0, "nBlur#1#").unwrap());
        prop_assert!(!doc.xml().contains("nBlur#1#"));
        prop_assert!(doc.xml().contains("nBlur=\"0.3\" nBlur_numEdges=\"4\""));
        // Protected reserved attributes cannot be removed as variations.
        prop_assert!(doc.remove_xform_variation(id0, "coefs").is_err());
        prop_assert!(doc.remove_xform_variation(id0, "weight").is_err());

        // 4. Cannot delete the last remaining transform; duplicate + add + delete work and undo cleanly.
        prop_assert_eq!(doc.delete_transform(id0), Err(DocumentError::CannotDeleteLastTransform));
        let dup_id = doc.duplicate_transform(id0).unwrap();
        prop_assert_eq!(doc.transforms().len(), 2);
        prop_assert_eq!(doc.transform(dup_id).unwrap().weight(), Some(weight));
        let added_id = doc.add_transform(if layered { Some(0) } else { None }).unwrap();
        prop_assert_eq!(doc.transforms().len(), 3);
        prop_assert_eq!(doc.transform(added_id).unwrap().weight(), Some(0.5));
        doc.delete_transform(dup_id).unwrap();
        prop_assert_eq!(doc.transforms().len(), 2);

        // 5. Unwinding all undos restores the exact original XML byte-for-byte.
        while doc.undo() {}
        prop_assert_eq!(doc.xml(), base_xml);
    }
}

#[test]
fn add_transform_expands_self_closing_flame_cleanly() {
    let mut doc = FlameDocument::open("<flame name=\"empty\" />").unwrap();
    assert!(doc.transforms().is_empty());
    let id = doc.add_transform(None).unwrap();
    assert_eq!(id, TransformId::ordinary(0));
    assert_eq!(doc.transforms().len(), 1);
    assert_eq!(
        doc.transform(id).unwrap().coefs(),
        Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    );
    assert!(doc.undo());
    assert_eq!(doc.xml(), "<flame name=\"empty\" />");
}

#[test]
fn variation_ownership_chaos_matrix_entities_and_xml_edge_cases() {
    // 1. Underscore variations (`waves2_3D`, `waves2_radial`) are distinct from `waves2`,
    //    `nb_*` aliases stay when another `nBlur` remains, and orphan `*_fx_priority` is not a variation.
    let vxml = concat!(
        "<flame>\r\n",
        "  <xform weight='&#49;' color=\"0.5\" coefs=\"1 0 0 1 0 0\" ",
        "waves2=\"0.5\" waves2_freqx=\"2\" waves2_3D=\"0.4\" waves2_radial=\"0.3\" ",
        "nBlur=\"0.2\" nBlur#1#=\"0.6\" nb_numEdges=\"5\" orphan_fx_priority=\"1\" />\r\n",
        "</flame>\r\n",
    );
    let mut vdoc = FlameDocument::open(vxml).unwrap();
    let id0 = TransformId::ordinary(0);
    assert_eq!(vdoc.transform(id0).unwrap().weight(), Some(1.0));
    // No-op semantic entity check: setting weight=1.0 does not rewrite `&#49;`.
    assert!(!vdoc.set_weight(id0, 1.0).unwrap());
    assert!(vdoc.xml().contains("weight='&#49;'"));

    let vnames: Vec<String> = vdoc
        .transform(id0)
        .unwrap()
        .variations()
        .into_iter()
        .map(|v| v.name)
        .collect();
    assert_eq!(
        vnames,
        vec!["waves2", "waves2_3D", "waves2_radial", "nBlur", "nBlur#1#"]
    );
    // Removing `waves2` deletes ONLY `waves2` and `waves2_freqx`, keeping `waves2_3D` and `waves2_radial`.
    assert!(vdoc.remove_xform_variation(id0, "waves2").unwrap());
    assert!(!vdoc.xml().contains("waves2_freqx"));
    assert!(vdoc
        .xml()
        .contains("waves2_3D=\"0.4\" waves2_radial=\"0.3\""));
    // Removing `nBlur` preserves shared `nb_numEdges` while `nBlur#1#` remains.
    assert!(vdoc.remove_xform_variation(id0, "nBlur").unwrap());
    assert!(vdoc.xml().contains("nBlur#1#=\"0.6\" nb_numEdges=\"5\""));
    // Structural 3D coefs and reserved fields are rejected by set_xform_numeric_attr.
    for bad in ["yzCoefs", "zxCoefs", "yzPost", "zxPost", "wfield_type"] {
        assert!(
            vdoc.set_xform_numeric_attr(id0, bad, 1.0).is_err(),
            "{bad} must be rejected"
        );
    }

    // 2. Collision-free `#N#` sanitization when literal `nBlur-1-` already exists on the same tag.
    let col_xml =
        "<flame><xform coefs=\"1 0 0 1 0 0\" nBlur-1-=\"0.2\" nBlur#1#=\"0.5\" /></flame>";
    let mut col_doc = FlameDocument::open(col_xml).unwrap();
    assert!(col_doc
        .set_xform_numeric_attr(id0, "nBlur#1#", 0.75)
        .unwrap());
    assert!(col_doc.xml().contains("nBlur-1-=\"0.2\" nBlur#1#=\"0.75\""));
    assert!(col_doc.undo());
    assert_eq!(col_doc.xml(), col_xml);

    // 3. Atomic chaos matrix updates across add / duplicate / delete (including finalxform & multilayer).
    let chaos_xml = concat!(
        "<jwf-flame>\n",
        "  <layer weight=\"1\">\n",
        "    <xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" chaos=\"1 2\" />\n",
        "    <xform weight=\"1\" coefs=\"1 0 0 1 1 0\" linear3D=\"1\" chaos=\"3 4\" />\n",
        "    <finalxform coefs=\"1 0 0 1 0 0\" linear3D=\"1\" chaos=\"5 6\" />\n",
        "  </layer>\n",
        "  <layer weight=\"1\">\n",
        "  </layer >\n",
        "</jwf-flame>\n",
    );
    let mut cdoc = FlameDocument::open(chaos_xml).unwrap();
    // Adding to empty layer with whitespace in `</layer >` succeeds cleanly without touching layer 0.
    let l1_0 = cdoc.add_transform(Some(1)).unwrap();
    assert_eq!(l1_0, TransformId::layered(1, 0));
    assert!(cdoc.xml().contains("</layer >"));
    // Duplicate layer 0 xform 0: chaos rows become 3-wide (`1 1 2`, `3 3 4`, final `5 5 6`).
    let dup0 = cdoc
        .duplicate_transform(TransformId::layered(0, 0))
        .unwrap();
    assert_eq!(dup0, TransformId::layered(0, 1));
    assert!(cdoc.xml().contains("chaos=\"1 1 2\""));
    assert!(cdoc.xml().contains("chaos=\"3 3 4\""));
    assert!(cdoc.xml().contains("chaos=\"5 5 6\""));
    // Add to layer 0: chaos rows become 4-wide (`... 1`).
    let added = cdoc.add_transform(Some(0)).unwrap();
    assert_eq!(added, TransformId::layered(0, 3));
    assert!(cdoc.xml().contains("chaos=\"1 1 2 1\""));
    assert!(cdoc.xml().contains("chaos=\"5 5 6 1\""));
    // Delete middle xform (index 1): drops column 1 cleanly.
    cdoc.delete_transform(TransformId::layered(0, 1)).unwrap();
    assert!(cdoc.xml().contains("chaos=\"1 2 1\""));
    assert!(cdoc.xml().contains("chaos=\"5 6 1\""));
    while cdoc.undo() {}
    assert_eq!(cdoc.xml(), chaos_xml);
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

fn synthetic_palette_hex(uppercase: bool) -> String {
    let mut out = String::new();
    for i in 0..256u32 {
        let r = i as u8;
        let g = (255 - i) as u8;
        let b = ((i * 37) % 256) as u8;
        if uppercase {
            out.push_str(&format!("{r:02X}{g:02X}{b:02X}"));
        } else {
            out.push_str(&format!("{r:02x}{g:02x}{b:02x}"));
        }
        if i % 8 == 7 && i < 255 {
            out.push_str("\n    ");
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn root_camera_tone_and_palette_rotation_splicing_are_lossless_and_invertible(
        cx in -50.0_f64..=50.0,
        cy in -50.0_f64..=50.0,
        scale in 1.0_f64..=500.0,
        rotate in -360.0_f64..=360.0,
        pitch in -3.0_f64..=3.0,
        yaw in -3.0_f64..=3.0,
        persp in -2.0_f64..=2.0,
        brightness in 0.0_f64..=50.0,
        gamma in 0.1_f64..=20.0,
        threshold in 0.0_f64..=2.0,
        vibrancy in 0.0_f64..=5.0,
        saturation in 0.0_f64..=5.0,
        bgr in 0.0_f64..=1.0,
        bgg in 0.0_f64..=1.0,
        bgb in 0.0_f64..=1.0,
        shift in -1024_i32..=1024,
    ) {
        let pal_hex = synthetic_palette_hex(true);
        let prefix = "<?xml version=\"1.0\"?>\n<!-- keep comment -->\n";
        let xform_and_pal = format!(
            "\n  <xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" />\n  <palette count=\"256\" format=\"RGB\">\n    <!-- keep inner comment -->\n    {pal_hex}\n  </palette>\n</flame>\n"
        );
        let xml = format!(
            "{prefix}<flame name=\"cam\" size=\"100 100\" center=\"0   0\" scale=\"100\" background=\"0  0  0\" custom_keep=\"exact\">{xform_and_pal}"
        );
        let mut doc = FlameDocument::open(&xml).unwrap();
        let orig_cam = doc.camera();
        let orig_pal = doc.palette_rgb(None).unwrap();

        // No-op set_camera must not dirty or mutate XML.
        prop_assert!(!doc.set_camera(orig_cam).unwrap());
        prop_assert_eq!(doc.xml(), xml.as_str());

        let _ = doc.set_center([cx, cy]).unwrap();
        let _ = doc.set_scale(scale).unwrap();
        let _ = doc.set_rotate(rotate).unwrap();
        let _ = doc.set_cam_pitch(pitch).unwrap();
        let _ = doc.set_cam_yaw(yaw).unwrap();
        let _ = doc.set_cam_perspective(persp).unwrap();
        let _ = doc.set_brightness(brightness).unwrap();
        let _ = doc.set_gamma(gamma).unwrap();
        let _ = doc.set_gamma_threshold(threshold).unwrap();
        let _ = doc.set_vibrancy(vibrancy).unwrap();
        let _ = doc.set_saturation(saturation).unwrap();
        let _ = doc.set_background([bgr, bgg, bgb]).unwrap();

        // Non-root bytes and unknown attributes remain untouched!
        prop_assert!(doc.xml().starts_with(prefix));
        prop_assert!(doc.xml().contains("custom_keep=\"exact\""));
        prop_assert!(doc.xml().ends_with(&xform_and_pal));

        let c2 = doc.camera();
        prop_assert_eq!(c2.center, [cx, cy]);
        prop_assert_eq!(c2.scale, scale);
        prop_assert_eq!(c2.rotate, rotate);
        prop_assert_eq!(c2.cam_pitch, pitch);
        prop_assert_eq!(c2.cam_yaw, yaw);
        prop_assert_eq!(c2.cam_perspective, persp);

        let t2 = doc.tone();
        prop_assert_eq!(t2.brightness, brightness);
        prop_assert_eq!(t2.gamma, gamma);
        prop_assert_eq!(t2.gamma_threshold, threshold);
        prop_assert_eq!(t2.vibrancy, vibrancy);
        prop_assert_eq!(t2.saturation, saturation);
        prop_assert_eq!(t2.background, [bgr, bgg, bgb]);

        // Palette rotation is invertible and preserves all comments, indentation & casing.
        let before_rot = doc.xml().to_owned();
        let changed = doc.rotate_palette(None, shift).unwrap();
        let norm_shift = shift.rem_euclid(256) as usize;
        prop_assert_eq!(changed, norm_shift != 0);
        let shifted_pal = doc.palette_rgb(None).unwrap();
        for i in 0..256 {
            prop_assert_eq!(shifted_pal[i], orig_pal[(i + 256 - norm_shift) % 256]);
        }
        prop_assert!(doc.xml().contains("<!-- keep inner comment -->"));
        let _ = doc.rotate_palette(None, -shift).unwrap();
        prop_assert_eq!(doc.xml(), before_rot.as_str());

        // Full undo restores original XML byte-for-byte.
        while doc.undo() {}
        prop_assert_eq!(doc.xml(), xml.as_str());
    }
}

#[test]
fn solid_lighting_layered_palette_and_fail_closed_root_guards() {
    use rwildfire_flame_document::SolidShadowType;

    // 1. Ordinary flame rejects solid lighting edits fail-closed.
    let pal_lo = synthetic_palette_hex(false);
    let ord_xml = format!(
        "<flame size=\"100 100\" center=\"0   0\" scale=\"100\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_lo}</palette></flame>"
    );
    let mut ord = FlameDocument::open(&ord_xml).unwrap();
    assert!(ord.solid_lighting().is_none());
    assert_eq!(
        ord.set_solid_shadow_type(SolidShadowType::Fast),
        Err(DocumentError::NotSolidDocument)
    );
    assert_eq!(
        ord.set_solid_ao_enabled(false),
        Err(DocumentError::NotSolidDocument)
    );
    // Token-preserving center splice keeps internal triple space when only x changes.
    assert!(ord.set_center([1.25, 0.0]).unwrap());
    assert!(ord.xml().contains("center=\"1.25   0\""));
    // Fail-closed domain bounds.
    assert!(ord.set_scale(0.0).is_err());
    assert!(ord.set_scale(-5.0).is_err());
    assert!(ord.set_scale(f64::NAN).is_err());
    assert!(ord.zoom_camera(0.0).is_err());
    assert!(ord.set_brightness(-0.1).is_err());
    assert!(ord.set_gamma(-0.1).is_err());
    assert!(ord.set_gamma_threshold(-0.1).is_err());
    assert!(ord.set_vibrancy(-0.1).is_err());
    assert!(ord.set_saturation(-0.1).is_err());
    assert!(ord.set_background([1.1, 0.0, 0.0]).is_err());
    assert!(ord.set_background([-0.1, 0.0, 0.0]).is_err());
    assert!(ord.set_cam_pitch(f64::INFINITY).is_err());
    assert!(ord.rotate_palette(Some(0), 1).is_err());

    // 2. Solid flame with omitted sld_render_ligtht_count materializes 2 default lights cleanly.
    let solid_default_xml = format!(
        "<flame size=\"100 100\" center=\"0 0\" scale=\"100\" sld_render_enabled=\"1\" sld_render_ao_enabled='1'><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_lo}</palette></flame>"
    );
    let mut sld = FlameDocument::open(&solid_default_xml).unwrap();
    let cfg = sld.solid_lighting().unwrap();
    assert_eq!(cfg.shadow_type, SolidShadowType::Off);
    assert!(cfg.ao_enabled);
    assert_eq!(cfg.explicit_light_count, None);
    assert_eq!(cfg.lights.len(), 2);
    assert_eq!(cfg.lights[0].altitude, 55.0);
    // No-op edits on defaults do not mutate XML.
    assert!(!sld.set_solid_shadow_type(SolidShadowType::Off).unwrap());
    assert!(!sld.set_solid_light_altitude(0, 55.0).unwrap());
    assert_eq!(sld.xml(), solid_default_xml);
    // Editing light 0 materializes sld_render_ligtht_count="2" atomically (no orphan light).
    assert!(sld.set_solid_light_altitude(0, 42.5).unwrap());
    assert!(sld.xml().contains("sld_render_ligtht_count=\"2\""));
    assert!(sld.xml().contains("sld_render_light_altitude0=\"42.5\""));
    assert!(sld.xml().contains("sld_render_light_altitude1=\"64\""));
    assert_eq!(
        sld.set_solid_light_altitude(2, 10.0),
        Err(DocumentError::InvalidLightIndex { index: 2, count: 2 })
    );
    // Switching single-quoted sld_render_ao_enabled='1' to false writes canonical double quotes.
    assert!(sld.set_solid_ao_enabled(false).unwrap());
    assert!(sld.xml().contains("sld_render_ao_enabled=\"0\""));
    assert!(sld.set_solid_shadow_type(SolidShadowType::Smooth).unwrap());
    assert!(sld.set_solid_shadow_smooth_radius(2.5).unwrap());
    assert!(sld.set_solid_ao_intensity(0.85).unwrap());
    assert!(sld.set_solid_light_azimuth(1, 30.0).unwrap());
    assert!(sld.set_solid_light_intensity(1, 0.9).unwrap());
    assert!(sld.set_solid_light_cast_shadows(1, true).unwrap());
    assert!(sld.set_solid_ao_intensity(-0.1).is_err());
    assert!(sld.set_solid_shadow_smooth_radius(-1.0).is_err());
    assert!(sld.set_solid_light_intensity(0, -0.5).is_err());
    let cfg2 = sld.solid_lighting().unwrap();
    assert_eq!(cfg2.shadow_type, SolidShadowType::Smooth);
    assert!(!cfg2.ao_enabled);
    assert_eq!(cfg2.ao_intensity, 0.85);
    assert_eq!(cfg2.shadow_smooth_radius, 2.5);
    assert_eq!(cfg2.lights[0].altitude, 42.5);
    assert_eq!(cfg2.lights[1].azimuth, 30.0);
    assert_eq!(cfg2.lights[1].intensity, 0.9);
    assert!(cfg2.lights[1].cast_shadows);
    while sld.undo() {}
    assert_eq!(sld.xml(), solid_default_xml);

    // 3. Malformed solid with orphan light attribute fails closed (returns None / Err).
    let orphan_xml = "<flame size=\"100 100\" center=\"0 0\" scale=\"100\" sld_render_enabled=\"1\" sld_render_light_altitude0=\"20\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut orphan = FlameDocument::open(orphan_xml).unwrap();
    assert!(orphan.solid_lighting().is_none());
    assert!(orphan.set_solid_light_altitude(0, 30.0).is_err());

    // 4. Layered palette rotation only modifies the addressed layer's palette.
    let layered_xml = format!(
        "<jwf-flame size=\"100 100\" center=\"0 0\" scale=\"100\"><layer weight=\"1\" density=\"1\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_lo}</palette></layer><layer weight=\"1\" density=\"1\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_lo}</palette></layer></jwf-flame>"
    );
    let mut layered = FlameDocument::open(&layered_xml).unwrap();
    let p0_before = layered.palette_rgb(Some(0)).unwrap();
    let p1_before = layered.palette_rgb(Some(1)).unwrap();
    assert!(layered.rotate_palette(None, 3).is_err());
    assert!(layered.rotate_palette(Some(1), 5).unwrap());
    assert_eq!(layered.palette_rgb(Some(0)).unwrap(), p0_before);
    assert_eq!(layered.palette_rgb(Some(1)).unwrap()[5], p1_before[0]);
    assert!(layered.rotate_palette(Some(1), -5).unwrap());
    assert_eq!(layered.xml(), layered_xml);

    // 5. Palette containing XML entity is displayable via palette_rgb, but rotate_palette fails closed.
    let ent_pal = pal_lo.replacen('0', "&#48;", 1);
    let ent_xml = format!(
        "<flame size=\"100 100\" center=\"0 0\" scale=\"100\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{ent_pal}</palette></flame>"
    );
    let mut ent = FlameDocument::open(&ent_xml).unwrap();
    assert!(ent.palette_rgb(None).is_some());
    assert!(ent.palette_rotatable(None).is_err());
    assert!(ent.rotate_palette(None, 1).is_err());

    // 6. CRLF mixed-case palette is both readable AND losslessly rotatable while preserving CRLF.
    let pal_crlf = synthetic_palette_hex(false).replace('\n', "\r\n");
    let crlf_xml = format!(
        "<flame size=\"100 100\" center=\"0 0\" scale=\"100\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">\r\n{pal_crlf}\r\n</palette></flame>"
    );
    let mut crlf_doc = FlameDocument::open(&crlf_xml).unwrap();
    let crlf_orig = crlf_doc.palette_rgb(None).unwrap();
    assert!(crlf_doc.palette_rotatable(None).is_ok());
    assert!(crlf_doc.rotate_palette(None, 7).unwrap());
    assert!(crlf_doc.xml().contains("\r\n"));
    assert_eq!(crlf_doc.palette_rgb(None).unwrap()[7], crlf_orig[0]);
    assert!(crlf_doc.rotate_palette(None, -7).unwrap());
    assert_eq!(crlf_doc.xml(), crlf_xml);

    // 7. Namespaced root attributes are never overwritten or stripped.
    let ns_xml = "<flame xmlns:meta=\"urn:metadata\" meta:scale=\"7\" scale=\"50\" center=\"0 0\" size=\"100 100\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut ns_doc = FlameDocument::open(ns_xml).unwrap();
    assert!(ns_doc.set_scale(60.0).unwrap());
    assert!(ns_doc.xml().contains("meta:scale=\"7\""));
    assert!(ns_doc.xml().contains(" scale=\"60\""));

    // 8. Vector splicing preserves entity-encoded & whitespace-separated untouched tokens.
    let vec_xml = "<flame size=\"100 100\" center='0   &#x31;.00' scale=\"100\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut vec_doc = FlameDocument::open(vec_xml).unwrap();
    assert!(vec_doc.set_center([2.5, 1.0]).unwrap());
    assert!(vec_doc.xml().contains("center='2.5   &#x31;.00'"));

    // 9. Self-closing root tag splices cleanly.
    let self_close = "<flame size=\"100 100\" scale=\"50\" />";
    let mut sc_doc = FlameDocument::open(self_close).unwrap();
    assert!(sc_doc.set_scale(75.0).unwrap());
    assert!(sc_doc.set_rotate(12.5).unwrap());
    assert!(sc_doc.xml().contains("scale=\"75\""));
    assert!(sc_doc.xml().contains("rotate=\"12.5\""));
    assert!(sc_doc.xml().ends_with("/>"));

    // 10. Perspective aliases: edit existing cam_persp without creating duplicate cam_perspective,
    //     and prefer cam_perspective when both exist; no-op on default 0 when absent.
    let persp_old = "<flame size=\"100 100\" scale=\"50\" cam_persp=\"0.2\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut p_old = FlameDocument::open(persp_old).unwrap();
    assert!(!p_old.set_cam_perspective(0.2).unwrap());
    assert!(p_old.set_cam_perspective(0.4).unwrap());
    assert!(p_old.xml().contains("cam_persp=\"0.4\""));
    assert!(!p_old.xml().contains("cam_perspective="));
    let persp_both = "<flame size=\"100 100\" scale=\"50\" cam_persp=\"0.1\" cam_perspective=\"0.3\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut p_both = FlameDocument::open(persp_both).unwrap();
    assert_eq!(p_both.camera().cam_perspective, 0.3);
    assert!(p_both.set_cam_perspective(0.5).unwrap());
    assert!(p_both.xml().contains("cam_persp=\"0.1\""));
    assert!(p_both.xml().contains("cam_perspective=\"0.5\""));

    // 11. Composed scale * cam_zoom overflow rejected; gamma=0 allowed ordinary, rejected solid.
    let zoom_xml = "<flame size=\"100 100\" scale=\"8e307\" cam_zoom=\"2\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut z_doc = FlameDocument::open(zoom_xml).unwrap();
    assert!(z_doc.zoom_camera(1.25).is_err());
    assert!(ord.set_gamma(0.0).unwrap());
    assert!(sld.set_gamma(0.0).is_err());

    // 12. Shadow guards: OFF with shadowmap_size=0 rejects FAST; negative smooth radius rejects SMOOTH
    //     until repaired via set_solid_shadow_smooth_radius.
    let sm_zero = "<flame size=\"100 100\" scale=\"50\" sld_render_enabled=\"1\" sld_render_shadow_type=\"OFF\" sld_render_shadowmap_size=\"0\" sld_render_shadow_smooth_radius=\"-2\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut sm_doc = FlameDocument::open(sm_zero).unwrap();
    assert!(sm_doc.set_solid_shadow_type(SolidShadowType::Fast).is_err());
    assert!(sm_doc
        .set_solid_shadow_type(SolidShadowType::Smooth)
        .is_err());
    let neg_rad = "<flame size=\"100 100\" scale=\"50\" sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\" sld_render_shadow_smooth_radius=\"-2\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut nr_doc = FlameDocument::open(neg_rad).unwrap();
    assert!(nr_doc
        .set_solid_shadow_type(SolidShadowType::Smooth)
        .is_err());
    assert!(nr_doc.set_solid_shadow_smooth_radius(1.5).unwrap());
    assert!(nr_doc
        .set_solid_shadow_type(SolidShadowType::Smooth)
        .unwrap());

    // 13. Single-color background mode switch.
    let grad_xml = "<flame size=\"100 100\" scale=\"50\" background_type=\"GRADIENT_2X2_C\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut g_doc = FlameDocument::open(grad_xml).unwrap();
    assert!(g_doc.set_single_color_background_mode().unwrap());
    assert!(g_doc.xml().contains("background_type=\"SINGLE_COLOR\""));
    assert!(!g_doc.set_single_color_background_mode().unwrap());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// PR 4 audited proptest 1: randomized xform add/duplicate/delete/undo/redo sequences
    /// preserve exact chaos matrix presence & column values on EVERY `<xform>` and
    /// `<finalxform>`, never allow deleting the last remaining xform, and preserve sibling layers.
    #[test]
    fn dt_pr4_xform_lifecycle_and_chaos_matrix_invariants(
        layered in any::<bool>(),
        initial_count in 1_usize..=3,
        ops in prop::collection::vec((0_u8..=4, 0_usize..=5), 1..=14),
    ) {
        let make_chaos_vec = |n: usize, row_seed: usize| -> Vec<String> {
            (0..n)
                .map(|c| format!("{:.2}", ((row_seed + c + 1) as f64) * 0.25))
                .collect()
        };
        let mut xforms_xml = String::new();
        let mut xform_rows: Vec<Option<Vec<String>>> = Vec::new();
        for i in 0..initial_count {
            let row = make_chaos_vec(initial_count, i);
            xforms_xml.push_str(&format!(
                "  <xform weight=\"{}\" color=\"0\" coefs=\"1 0 0 1 {} 0\" linear3D=\"1\" chaos=\"{}\" />\n",
                i + 1,
                i,
                row.join(" "),
            ));
            xform_rows.push(Some(row));
        }
        let mut final_row = make_chaos_vec(initial_count, 9);
        xforms_xml.push_str(&format!(
            "  <finalxform color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" chaos=\"{}\" />\n",
            final_row.join(" "),
        ));
        let sibling_layer = "  <layer weight=\"1\" density=\"1\">\n    <!-- sibling untouched -->\n    <xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" chaos=\"1\" />\n  </layer>\n";
        let xml = if layered {
            format!(
                "<jwf-flame size=\"100 100\" scale=\"50\">\n  <layer weight=\"1\" density=\"1\">\n{xforms_xml}  </layer>\n{sibling_layer}</jwf-flame>"
            )
        } else {
            format!("<flame size=\"100 100\" scale=\"50\">\n<!-- keep comment -->\n{xforms_xml}</flame>")
        };

        let mut doc = FlameDocument::open(&xml).unwrap();
        let target_layer = layered.then_some(0);
        type ChaosRow = Vec<String>;
        let mut history: Vec<(String, Vec<Option<ChaosRow>>, ChaosRow)> =
            vec![(xml.clone(), xform_rows.clone(), final_row.clone())];
        let mut cursor = 0_usize;

        for (op, arg) in ops {
            let count = xform_rows.len();
            match op {
                0 => {
                    // Add transform appends "1" to every existing chaos row and adds a new xform without chaos.
                    let new_id = doc.add_transform(target_layer).unwrap();
                    prop_assert_eq!(new_id.index(), count);
                    for row in xform_rows.iter_mut().flatten() {
                        row.push("1".to_owned());
                    }
                    xform_rows.push(None);
                    final_row.push("1".to_owned());
                    history.truncate(cursor + 1);
                    history.push((doc.xml().to_owned(), xform_rows.clone(), final_row.clone()));
                    cursor += 1;
                }
                1 => {
                    // Duplicate transform clones source xform at idx + 1 and clones column idx in every chaos row.
                    let idx = arg % count;
                    let id = if layered {
                        TransformId::layered(0, idx)
                    } else {
                        TransformId::ordinary(idx)
                    };
                    let new_id = doc.duplicate_transform(id).unwrap();
                    prop_assert_eq!(new_id.index(), idx + 1);
                    for row in xform_rows.iter_mut().flatten() {
                        let col = row[idx].clone();
                        row.insert(idx + 1, col);
                    }
                    let dup_row = xform_rows[idx].clone();
                    xform_rows.insert(idx + 1, dup_row);
                    let fcol = final_row[idx].clone();
                    final_row.insert(idx + 1, fcol);
                    history.truncate(cursor + 1);
                    history.push((doc.xml().to_owned(), xform_rows.clone(), final_row.clone()));
                    cursor += 1;
                }
                2 => {
                    // Delete transform removes xform idx and exact column idx, or refuses when count == 1.
                    let idx = arg % count;
                    let id = if layered {
                        TransformId::layered(0, idx)
                    } else {
                        TransformId::ordinary(idx)
                    };
                    let before_xml = doc.xml().to_owned();
                    let before_rev = doc.revision();
                    if count == 1 {
                        prop_assert_eq!(
                            doc.delete_transform(id),
                            Err(DocumentError::CannotDeleteLastTransform)
                        );
                        prop_assert_eq!(doc.xml(), before_xml.as_str());
                        prop_assert_eq!(doc.revision(), before_rev);
                    } else {
                        doc.delete_transform(id).unwrap();
                        xform_rows.remove(idx);
                        for row in xform_rows.iter_mut().flatten() {
                            row.remove(idx);
                        }
                        final_row.remove(idx);
                        history.truncate(cursor + 1);
                        history.push((doc.xml().to_owned(), xform_rows.clone(), final_row.clone()));
                        cursor += 1;
                    }
                }
                3 => {
                    let undone = doc.undo();
                    prop_assert_eq!(undone, cursor > 0);
                    if undone {
                        cursor -= 1;
                        xform_rows = history[cursor].1.clone();
                        final_row = history[cursor].2.clone();
                        prop_assert_eq!(doc.xml(), history[cursor].0.as_str());
                    }
                }
                _ => {
                    let redone = doc.redo();
                    prop_assert_eq!(redone, cursor + 1 < history.len());
                    if redone {
                        cursor += 1;
                        xform_rows = history[cursor].1.clone();
                        final_row = history[cursor].2.clone();
                        prop_assert_eq!(doc.xml(), history[cursor].0.as_str());
                    }
                }
            }

            // Independently verify every <xform> and the required <finalxform> against our exact model!
            let parsed = roxmltree::Document::parse(doc.xml()).unwrap();
            let root = parsed.root_element();
            let container = if layered {
                prop_assert!(doc.xml().contains(sibling_layer));
                root.children()
                    .find(|n| n.is_element() && n.tag_name().name() == "layer")
                    .unwrap()
            } else {
                prop_assert!(doc.xml().contains("<!-- keep comment -->"));
                root
            };
            let mut observed_xforms: Vec<Option<Vec<String>>> = Vec::new();
            let mut saw_final = false;
            for elem in container.children().filter(|n| n.is_element()) {
                match elem.tag_name().name() {
                    "xform" => {
                        let row = elem.attribute("chaos").map(|c| {
                            c.split_ascii_whitespace()
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        });
                        observed_xforms.push(row);
                    }
                    "finalxform" => {
                        saw_final = true;
                        let chaos = elem.attribute("chaos");
                        prop_assert!(chaos.is_some(), "finalxform lost its chaos attribute");
                        let toks: Vec<String> = chaos
                            .unwrap()
                            .split_ascii_whitespace()
                            .map(str::to_owned)
                            .collect();
                        prop_assert_eq!(toks, final_row.clone());
                    }
                    _ => {}
                }
            }
            prop_assert!(saw_final, "finalxform element must always be present");
            prop_assert_eq!(observed_xforms, xform_rows.clone());
        }

        while doc.undo() {}
        prop_assert_eq!(doc.xml(), xml.as_str());
        while doc.redo() {}
        prop_assert_eq!(doc.xml(), history.last().unwrap().0.as_str());
    }

    /// PR 4 audited proptest 2: root vector entity/separator preservation, namespaced metadata
    /// isolation, perspective alias preservation, CRLF palette rotation composition, and solid
    /// default-light materialization & out-of-range guards.
    #[test]
    fn dt_pr4_root_vector_alias_palette_composition_and_solid_contracts(
        new_cx in -100.0_f64..=100.0,
        new_persp in -1.5_f64..=1.5,
        k1 in -512_i32..=512,
        k2 in -512_i32..=512,
        alt0 in -90.0_f64..=90.0,
        az1 in -180.0_f64..=180.0,
        int0 in 0.0_f64..=5.0,
        use_both_persp in any::<bool>(),
    ) {
        let pal_crlf = synthetic_palette_hex(true).replace('\n', "\r\n");
        let persp_attr = if use_both_persp {
            "cam_persp=\"0.1\" cam_perspective=\"0.2\""
        } else {
            "cam_persp=\"0.1\""
        };
        let xml = format!(
            "<flame xmlns:meta=\"urn:meta\" meta:scale=\"9\" size=\"100 100\" center='0\t&#x31;.00' scale=\"50\" {persp_attr} sld_render_enabled=\"1\" sld_render_ao_enabled='1'>\r\n  <xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" />\r\n  <palette count=\"256\" format=\"RGB\">\r\n{pal_crlf}\r\n  </palette>\r\n</flame>"
        );
        let mut doc = FlameDocument::open(&xml).unwrap();
        let orig_pal = doc.palette_rgb(None).unwrap();

        // 1. Vector splice actually updates X while preserving tab + entity-encoded Y token verbatim.
        let _ = doc.set_center([new_cx, 1.0]).unwrap();
        prop_assert_eq!(doc.camera().center, [new_cx, 1.0]);
        let expected_center = format!(
            "center='{}\t&#x31;.00'",
            if new_cx == 0.0 { 0.0 } else { new_cx }
        );
        prop_assert!(doc.xml().contains(&expected_center));
        prop_assert!(doc.xml().contains("meta:scale=\"9\""));

        // 2. Perspective alias: never introduces duplicate cam_perspective when only cam_persp exists.
        let _ = doc.set_cam_perspective(new_persp).unwrap();
        prop_assert_eq!(doc.camera().cam_perspective, new_persp);
        if use_both_persp {
            prop_assert!(doc.xml().contains("cam_persp=\"0.1\""));
            prop_assert!(doc.xml().contains("cam_perspective=\""));
        } else {
            prop_assert!(!doc.xml().contains("cam_perspective="));
        }

        // 3. Solid default-light materialization + canonical double quoting + exact out-of-range error.
        let _ = doc.set_solid_light_altitude(0, alt0).unwrap();
        let _ = doc.set_solid_light_azimuth(1, az1).unwrap();
        let _ = doc.set_solid_light_intensity(0, int0).unwrap();
        let _ = doc.set_solid_ao_enabled(false).unwrap();
        prop_assert!(doc.xml().contains("sld_render_ao_enabled=\"0\""));
        let before_oob_xml = doc.xml().to_owned();
        let before_oob_rev = doc.revision();
        prop_assert_eq!(
            doc.set_solid_light_altitude(2, 10.0),
            Err(DocumentError::InvalidLightIndex { index: 2, count: 2 })
        );
        prop_assert_eq!(doc.xml(), before_oob_xml.as_str());
        prop_assert_eq!(doc.revision(), before_oob_rev);
        let sld = doc.solid_lighting().unwrap();
        if alt0 != 55.0 || az1 != 55.0 || int0 != 0.8 {
            prop_assert_eq!(sld.explicit_light_count, Some(2));
        }
        prop_assert_eq!(sld.lights[0].altitude, alt0);
        prop_assert_eq!(sld.lights[1].azimuth, az1);
        prop_assert_eq!(sld.lights[0].intensity, int0);

        // 4. Palette rotation group law: rotate(k1) then rotate(k2) == rotate(k1 + k2) byte-for-byte,
        //    and rotate(-(k1 + k2)) restores the exact pre-rotation CRLF bytes!
        let before_rot = doc.xml().to_owned();
        let mut combined = FlameDocument::open(&before_rot).unwrap();
        let _ = doc.rotate_palette(None, k1).unwrap();
        let _ = doc.rotate_palette(None, k2).unwrap();
        let _ = combined.rotate_palette(None, k1 + k2).unwrap();
        prop_assert_eq!(doc.xml(), combined.xml());
        let norm = (k1 + k2).rem_euclid(256) as usize;
        prop_assert_eq!(doc.palette_rgb(None).unwrap()[norm], orig_pal[0]);
        let _ = doc.rotate_palette(None, -(k1 + k2)).unwrap();
        prop_assert_eq!(doc.xml(), before_rot.as_str());

        while doc.undo() {}
        prop_assert_eq!(doc.xml(), xml.as_str());
    }

    /// PR 4 audited proptest 3: overlapping underscore variations (`waves2` / `waves2_3D` /
    /// `waves2_radial`), `#N#`-indexed sibling instances, and literal `-N-` collision attributes
    /// accurately apply edits and remain completely isolated under removal.
    #[test]
    fn dt_pr4_variation_ownership_and_indexed_isolation(
        w_amt in -5.0_f64..=5.0,
        nb1_edges in 3_u32..=24,
        remove_target in 0_u8..=2,
    ) {
        let xml = "<flame size=\"100 100\" scale=\"50\"><xform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" waves2=\"0.5\" waves2_freqx=\"2\" waves2_3D=\"0.4\" waves2_3D_freqx=\"3\" waves2_radial=\"0.2\" nBlur=\"0.3\" nb_numEdges=\"5\" nBlur#1#=\"0.6\" nBlur#1#_numEdges=\"7\" nBlur-1-=\"keep\" orphan_fx_priority=\"1\" /></flame>";
        let mut doc = FlameDocument::open(xml).unwrap();
        let id = TransformId::ordinary(0);

        let _ = doc.set_xform_numeric_attr(id, "waves2", w_amt).unwrap();
        let _ = doc
            .set_xform_numeric_attr(id, "nBlur#1#_numEdges", f64::from(nb1_edges))
            .unwrap();
        // Verify BOTH edited values immediately through public transform attributes before any removal.
        let tf = doc.transform(id).unwrap();
        let attr_num = |name: &str| {
            tf.attributes()
                .iter()
                .find(|a| a.name == name)
                .and_then(|a| a.numeric)
        };
        prop_assert_eq!(attr_num("waves2"), Some(w_amt));
        prop_assert_eq!(attr_num("nBlur#1#_numEdges"), Some(f64::from(nb1_edges)));
        prop_assert_eq!(attr_num("waves2_3D"), Some(0.4));
        prop_assert_eq!(attr_num("waves2_3D_freqx"), Some(3.0));
        prop_assert_eq!(attr_num("waves2_radial"), Some(0.2));
        prop_assert_eq!(attr_num("nb_numEdges"), Some(5.0));
        prop_assert!(doc.xml().contains("nBlur-1-=\"keep\""));
        prop_assert!(doc.xml().contains("orphan_fx_priority=\"1\""));

        let expected_nb1 = format!("nBlur#1#_numEdges=\"{nb1_edges}\"");
        match remove_target {
            0 => {
                prop_assert!(doc.remove_xform_variation(id, "waves2").unwrap());
                prop_assert!(!doc.xml().contains(" waves2=\""));
                prop_assert!(!doc.xml().contains("waves2_freqx="));
                prop_assert!(doc.xml().contains("waves2_3D=\"0.4\""));
                prop_assert!(doc.xml().contains("waves2_3D_freqx=\"3\""));
                prop_assert!(doc.xml().contains("waves2_radial=\"0.2\""));
                prop_assert!(doc.xml().contains(&expected_nb1));
            }
            1 => {
                prop_assert!(doc.remove_xform_variation(id, "nBlur#1#").unwrap());
                prop_assert!(!doc.xml().contains("nBlur#1#"));
                prop_assert!(doc.xml().contains("nBlur=\"0.3\""));
                prop_assert!(doc.xml().contains("nb_numEdges=\"5\""));
                prop_assert!(doc.xml().contains("nBlur-1-=\"keep\""));
                let tf2 = doc.transform(id).unwrap();
                prop_assert_eq!(
                    tf2.attributes().iter().find(|a| a.name == "waves2").and_then(|a| a.numeric),
                    Some(w_amt)
                );
            }
            _ => {
                prop_assert!(doc.remove_xform_variation(id, "nBlur").unwrap());
                prop_assert!(!doc.xml().contains(" nBlur=\""));
                prop_assert!(doc.xml().contains("nb_numEdges=\"5\""));
                prop_assert!(doc.xml().contains("nBlur#1#=\"0.6\""));
                prop_assert!(doc.xml().contains(&expected_nb1));
                prop_assert!(doc.remove_xform_variation(id, "nBlur#1#").unwrap());
                prop_assert!(!doc.xml().contains("nBlur#1#"));
                prop_assert!(!doc.xml().contains("nb_numEdges="));
                prop_assert!(doc.xml().contains("nBlur-1-=\"keep\""));
            }
        }
        prop_assert!(doc.xml().contains("orphan_fx_priority=\"1\""));
        while doc.undo() {}
        prop_assert_eq!(doc.xml(), xml);
    }

    /// PR 1 (v2): templates, deterministic random flame generator, and single-undo lossless
    /// mutations (affines, variations, palette, all) preserve unknown XML and enforce bounds.
    #[test]
    fn v2_pr1_templates_randomizer_and_lossless_mutators(
        seed in any::<u64>(),
        solid in any::<bool>(),
        strength in 0.05_f64..=1.0,
    ) {
        use rwildfire_flame_document::{generate_random_flame, FlameTemplate};

        // 1. Determinism of random flame generator.
        let r1 = generate_random_flame(seed, solid);
        let r2 = generate_random_flame(seed, solid);
        prop_assert_eq!(r1.xml(), r2.xml());
        prop_assert_eq!(r1.is_solid(), solid);
        prop_assert!(r1.transforms().len() >= 2);
        prop_assert!(r1.palette_rgb(None).is_some());

        // 2. Lossless single-undo mutations on a document with unknown XML, comments, CRLF palette,
        //    custom non-variation numeric attributes, aliases, and protected dc_perlin="0".
        let pal_crlf = synthetic_palette_hex(false).replace('\n', "\r\n");
        let xml = format!(
            "<?xml version=\"1.0\"?>\r\n<!-- keep comment -->\r\n<flame size=\"160 120\" scale=\"50\" custom_keep=\"yes\">\r\n  <xform weight=\"1\" color=\"0.2\" coefs=\"0.6 0.1 -0.1 0.6 -0.2 0.3\" linear3D=\"0.8\" swirl=\"0.2\" dc_perlin=\"0\" custom_id=\"42\" dc_cyl_offset=\"0.5\" />\r\n  <xform weight=\"0.9\" color=\"0.7\" coefs=\"0.5 -0.15 0.15 0.5 0.3 -0.2\" spherical=\"0.9\" />\r\n  <unknown-node preserve=\"1\" />\r\n  <palette count=\"256\" format=\"RGB\">\r\n{pal_crlf}\r\n  </palette>\r\n</flame>\r\n"
        );
        let orig_crlf_count = xml.matches("\r\n").count();
        let mut doc = FlameDocument::open(&xml).unwrap();

        // Fail-closed strength guards + strength=0 no-op.
        prop_assert!(!doc.mutate_affines(seed, 0.0).unwrap());
        prop_assert!(!doc.mutate_variations(seed, 0.0).unwrap());
        prop_assert!(!doc.mutate_palette(None, seed, 0.0).unwrap());
        prop_assert!(!doc.mutate_all(None, seed, 0.0).unwrap());
        prop_assert_eq!(doc.xml(), xml.as_str());
        prop_assert!(doc.mutate_affines(seed, -0.01).is_err());
        prop_assert!(doc.mutate_variations(seed, 1.01).is_err());
        prop_assert!(doc.mutate_palette(None, seed, f64::NAN).is_err());
        prop_assert!(doc.mutate_all(None, seed, f64::INFINITY).is_err());
        prop_assert!(doc.mutate_all(Some(0), seed, strength).is_err());
        prop_assert_eq!(doc.xml(), xml.as_str());

        // Each mutator commits in <= 1 undo step, preserves comments/unknown nodes/custom attrs/
        // exact CRLF count/dc_perlin="0", and restores exact original bytes on ONE undo + exact
        // mutated bytes on ONE redo.
        for mode in 0..4u8 {
            let rev0 = doc.revision();
            let changed = match mode {
                0 => doc.mutate_affines(seed, strength).unwrap(),
                1 => doc.mutate_variations(seed, strength).unwrap(),
                2 => doc.mutate_palette(None, seed, strength).unwrap(),
                _ => doc.mutate_all(None, seed, strength).unwrap(),
            };
            prop_assert_eq!(doc.revision(), rev0 + u64::from(changed));
            prop_assert!(doc.xml().contains("<!-- keep comment -->"));
            prop_assert!(doc.xml().contains("custom_keep=\"yes\""));
            prop_assert!(doc.xml().contains("custom_id=\"42\""));
            prop_assert!(doc.xml().contains("dc_cyl_offset=\"0.5\""));
            prop_assert!(doc.xml().contains("<unknown-node preserve=\"1\" />"));
            prop_assert!(doc.xml().contains("dc_perlin=\"0\""));
            prop_assert_eq!(doc.xml().matches("\r\n").count(), orig_crlf_count);
            if changed {
                let mutated_xml = doc.xml().to_owned();
                prop_assert!(doc.undo());
                prop_assert_eq!(doc.xml(), xml.as_str());
                prop_assert!(doc.redo());
                prop_assert_eq!(doc.xml(), mutated_xml.as_str());
                prop_assert!(doc.undo());
                prop_assert_eq!(doc.xml(), xml.as_str());
            }
        }

        // Templates always open cleanly.
        for &tpl in FlameTemplate::ALL {
            let built = tpl.build();
            prop_assert_eq!(built.is_solid(), tpl.is_solid());
            prop_assert!(built.transforms().len() >= 3);
            prop_assert!(built.palette_rgb(None).is_some());
        }
    }
}

#[test]
fn v2_pr1_mutator_regressions_layered_indexed_floor_casing_and_scale() {
    // 1. Known-changing witness for EVERY individual mutator (proves none can silently return Ok(false))
    //    with exact Undo + Redo round-trip.
    let pal_mixed = {
        let mut s = String::new();
        for i in 0..256 {
            let r = (i as u8).wrapping_mul(3).wrapping_add(11);
            let g = (i as u8).wrapping_mul(5).wrapping_add(37);
            let b = (i as u8).wrapping_mul(7).wrapping_add(91);
            if i % 2 == 0 {
                s.push_str(&format!("{r:02x}{g:02X}{b:02x}"));
            } else {
                s.push_str(&format!("{r:02X}{g:02x}{b:02X}"));
            }
            if i % 16 == 15 && i + 1 < 256 {
                s.push('\n');
            }
        }
        s
    };
    let layered_xml = format!(
        "<jwf-flame size=\"120 120\">\n\
  <layer weight=\"1\" density=\"1\">\n\
    <xform weight=\"1\" color=\"0.2\" coefs=\"0.6 0 0 0.6 0.1 -0.1\" nBlur#1#=\"0.5\" nBlur#1#_numEdges=\"5\" dc_perlin#1#=\"0\" custom_id=\"42\" dc_cyl_offset=\"0.25\" />\n\
    <xform weight=\"1\" color=\"0.8\" linear3D=\"0.0448\" />\n\
    <palette count=\"256\" format=\"RGB\">\n<!-- pal note -->\n{pal_mixed}\n    </palette>\n\
  </layer>\n\
  <layer weight=\"0.5\" density=\"1\">\n\
    <xform weight=\"1\" color=\"0.5\" coefs=\"1e9 0 0 1e9 0 0\" spherical=\"0.8\" />\n\
    <xform weight=\"1\" color=\"0.5\" coefs=\"1e-5 0 0 1e-5 0 0\" bubble=\"0.6\" />\n\
  </layer>\n\
</jwf-flame>\n"
    );
    let mut doc = FlameDocument::open(&layered_xml).unwrap();

    // Invalid layer index fails closed BEFORE mutating anything.
    assert!(doc.mutate_all(Some(99), 7, 0.5).is_err());
    assert!(doc.mutate_all(None, 7, 0.5).is_err());
    assert_eq!(doc.xml(), layered_xml);

    // Tiny strength (1e-6) on mixed-case palette must NOT clear redo or rewrite hex case.
    assert!(doc.mutate_affines(123, 0.4).unwrap());
    assert!(doc.undo());
    assert!(doc.can_redo());
    assert!(!doc.mutate_palette(Some(0), 0, 1e-6).unwrap());
    assert!(doc.can_redo(), "zero-byte palette no-op must preserve redo");
    assert_eq!(doc.xml(), layered_xml);

    // Every individual mutator MUST change this witness and round-trip Undo -> Redo -> Undo.
    for mode in 0..4u8 {
        let changed = match mode {
            0 => doc.mutate_affines(0, 0.05).unwrap(),
            1 => doc.mutate_variations(0, 1.0).unwrap(),
            2 => doc.mutate_palette(Some(0), 42, 0.5).unwrap(),
            _ => doc.mutate_all(Some(0), 42, 0.5).unwrap(),
        };
        assert!(changed, "mode {mode} must mutate witness");
        assert!(doc.xml().contains("<!-- pal note -->"));
        assert!(doc.xml().contains("dc_perlin#1#=\"0\""));
        assert!(doc.xml().contains("custom_id=\"42\""));
        assert!(doc.xml().contains("dc_cyl_offset=\"0.25\""));
        if mode == 0 {
            // Low-strength affine mutation preserves large magnitude (no clamp to 1.5e6)
            // and preserves nonsingular tiny 1e-5 basis.
            let big = doc
                .transform(TransformId::layered(1, 0))
                .unwrap()
                .coefs()
                .unwrap();
            assert!(
                big[0].abs() > 5.0e8,
                "large basis must not collapse: {big:?}"
            );
            let tiny = doc
                .transform(TransformId::layered(1, 1))
                .unwrap()
                .coefs()
                .unwrap();
            let det = tiny[0] * tiny[3] - tiny[1] * tiny[2];
            assert!(
                det != 0.0,
                "tiny nonsingular basis must not collapse to zero: {tiny:?}"
            );
        }
        if mode == 1 {
            // Missing-coefs transform (layer 0, xform 1) STILL gets variation mutation,
            // and its sole active variation (`linear3D="0.0448"` at seed 0, strength 1.0)
            // is NEVER zeroed out.
            let tf1 = doc.transform(TransformId::layered(0, 1)).unwrap();
            let vars = tf1.variations();
            assert!(
                vars.iter().any(|v| v.amount != 0.0),
                "sole active variation must never round to zero: {vars:?}"
            );
            // Indexed `#1#` variation on layer 0, xform 0 retains its `#1#` name and parameter.
            assert!(doc.xml().contains("nBlur#1#="));
            assert!(doc.xml().contains("nBlur#1#_numEdges=\"5\""));
        }
        let mutated = doc.xml().to_owned();
        assert!(doc.undo());
        assert_eq!(doc.xml(), layered_xml);
        assert!(doc.redo());
        assert_eq!(doc.xml(), mutated);
        assert!(doc.undo());
        assert_eq!(doc.xml(), layered_xml);
    }

    // 2. Non-canonical single-quoted `<xform>` must NEVER receive an inserted variation
    //    requiring canonical double quotes (e.g. `arch` at seed 115, strength 1.0).
    let single_quoted = "<flame size='120 120' scale='50'><xform weight='1' color='0.2' coefs='0.6 0 0 0.6 0 0' linear3D='1' /></flame>";
    let mut sq = FlameDocument::open(single_quoted).unwrap();
    let _ = sq.mutate_variations(115, 1.0).unwrap();
    assert!(!sq.xml().contains(" arch="));
    assert!(!sq.xml().contains(" polar="));
    assert!(!sq.xml().contains(" butterfly="));
}

#[test]
fn v2_pr2_finalxform_post_3d_planes_chaos_and_layers_lossless_and_guards() {
    use rwildfire_flame_document::{AffineVertex, DocumentError, MAX_LAYERS};

    let pal = synthetic_palette_hex(false).replace('\n', "\r\n");
    let ord_xml = format!(
        "<!-- header -->\r\n<flame size=\"160 120\" scale=\"50\">\r\n  <xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 -0.3 0.2\" linear3D=\"1\" />\r\n  <xform weight=\"1\" color=\"0.8\" coefs=\"0.5 0 0 0.5 0.3 -0.2\" spherical=\"1\" chaos=\"1  2.5\" />\r\n  <palette count=\"256\" format=\"RGB\">\r\n{pal}\r\n  </palette>\r\n</flame>\r\n"
    );
    let mut doc = FlameDocument::open(&ord_xml).unwrap();
    assert!(doc.final_transform(None).is_none());
    assert!(doc.layers().is_empty());
    // Layer operations fail closed on ordinary flames.
    assert!(matches!(
        doc.add_layer(),
        Err(DocumentError::NotLayeredDocument)
    ));
    assert!(matches!(
        doc.set_layer_weight(0, 0.5),
        Err(DocumentError::NotLayeredDocument)
    ));
    assert!(matches!(
        doc.delete_layer(0),
        Err(DocumentError::NotLayeredDocument)
    ));

    // 1. Add, edit, and remove <finalxform> (with post, yzCoefs, zxCoefs, indexed variation).
    let fid = doc.add_final_transform(None).unwrap();
    assert_eq!(fid, TransformId::ordinary_final());
    assert_eq!(fid.to_string(), "finalxform");
    assert!(matches!(
        doc.add_final_transform(None),
        Err(DocumentError::FinalTransformAlreadyExists)
    ));
    // <finalxform> rejects weight, duplicate, delete_transform, and chaos_row.
    assert!(doc.set_weight(fid, 1.0).is_err());
    assert!(doc.duplicate_transform(fid).is_err());
    assert!(doc.delete_transform(fid).is_err());
    assert!(doc.chaos_row(fid).is_err());

    assert!(doc.translate(fid, 0.25, -0.5).unwrap());
    assert_eq!(
        doc.transform(fid).unwrap().translation(),
        Some([0.25, -0.5])
    );
    assert!(doc.set_color(fid, 0.42).unwrap());
    assert!(doc.set_symmetry(fid, 0.75).unwrap());
    assert!(doc.set_opacity(fid, 0.9).unwrap());
    assert!(doc
        .add_xform_variation(fid, "nBlur#1#", 0.35, &[("nBlur#1#_numEdges", 5.0)])
        .unwrap());
    assert!(doc.xml().contains("nBlur#1#=\"0.35\""));
    assert!(doc.xml().contains("nBlur#1#_numEdges=\"5\""));

    // Post-affine & 3D planes on <finalxform>.
    assert!(doc.translate_post(fid, 0.1, -0.2).unwrap());
    assert_eq!(
        doc.transform(fid).unwrap().post_coefs(),
        Some([1.0, 0.0, 0.0, 1.0, 0.1, -0.2])
    );
    assert!(doc.rotate_post(fid, std::f64::consts::FRAC_PI_2).unwrap());
    assert!(doc.scale_post(fid, 0.5, 2.0).unwrap());
    assert!(doc
        .set_post_vertex(fid, AffineVertex::XAxis, [2.0, 1.0])
        .unwrap());
    assert!(doc
        .set_post_coefs(fid, [f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0])
        .is_err());
    assert!(doc.clear_post_coefs(fid).unwrap());
    assert!(doc.transform(fid).unwrap().post_coefs().is_none());
    assert!(!doc.clear_post_coefs(fid).unwrap());

    let yz = [0.8, 0.1, -0.1, 0.8, 0.05, -0.05];
    let zx = [0.9, -0.2, 0.2, 0.9, -0.1, 0.15];
    assert!(doc.set_yz_coefs(fid, yz).unwrap());
    assert_eq!(doc.transform(fid).unwrap().yz_coefs(), Some(yz));
    assert!(doc.set_zx_coefs(fid, zx).unwrap());
    assert_eq!(doc.transform(fid).unwrap().zx_coefs(), Some(zx));
    assert!(doc
        .set_yz_coefs(fid, [f64::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0])
        .is_err());
    assert!(doc.clear_yz_coefs(fid).unwrap());
    assert!(doc.clear_zx_coefs(fid).unwrap());
    assert!(doc.transform(fid).unwrap().yz_coefs().is_none());
    assert!(doc.transform(fid).unwrap().zx_coefs().is_none());

    assert!(doc.remove_final_transform(None).unwrap());
    assert!(doc.final_transform(None).is_none());
    assert!(!doc.remove_final_transform(None).unwrap());
    assert!(doc.xml().contains("<!-- header -->"));

    // 2. Direct chaos matrix cell editing & whitespace preservation.
    let x0 = TransformId::ordinary(0);
    let x1 = TransformId::ordinary(1);
    assert_eq!(doc.chaos_row(x0).unwrap(), vec![1.0, 1.0]);
    assert_eq!(doc.chaos_row(x1).unwrap(), vec![1.0, 2.5]);
    // No-op when absent and setting 1.0.
    assert!(!doc.set_chaos_weight(x0, 0, 1.0).unwrap());
    // Fail-closed negative, NaN, out-of-range.
    assert!(doc.set_chaos_weight(x0, 0, -0.1).is_err());
    assert!(doc.set_chaos_weight(x0, 0, f64::NAN).is_err());
    assert!(doc.set_chaos_weight(x0, 2, 1.0).is_err());
    // Insert chaos row on x0.
    assert!(doc.set_chaos_weight(x0, 1, 0.25).unwrap());
    assert_eq!(doc.chaos_row(x0).unwrap(), vec![1.0, 0.25]);
    // Splice single token on x1 preserving double-space separator (`chaos="1  2.5"` -> `chaos="0.5  2.5"`).
    assert!(doc.set_chaos_weight(x1, 0, 0.5).unwrap());
    assert!(doc.xml().contains("chaos=\"0.5  2.5\""));
    assert_eq!(doc.chaos_row(x1).unwrap(), vec![0.5, 2.5]);
    // Single-undo clear_chaos_row restores default [1.0, 1.0].
    let rev_before_clear = doc.revision();
    assert!(doc.clear_chaos_row(x1).unwrap());
    assert_eq!(doc.revision(), rev_before_clear + 1);
    assert_eq!(doc.chaos_row(x1).unwrap(), vec![1.0, 1.0]);
    assert!(doc.undo());
    assert!(doc.xml().contains("chaos=\"0.5  2.5\""));

    // Undo all the way back restores exact original bytes!
    while doc.undo() {}
    assert_eq!(doc.xml(), ord_xml);

    // 3. Layered <jwf-flame> Layer Manager (weight, density, add, duplicate, delete, last-layer & max-layer guards).
    let pal_lf = synthetic_palette_hex(false);
    let layered_xml = format!(
        "<!-- layered -->\n<jwf-flame size=\"120 120\" scale=\"40\">\n  <layer weight=\"0.8\" density=\"0.9\" visible=\"1\">\n    <xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" />\n    <palette count=\"256\" format=\"RGB\">\n{pal_lf}\n    </palette>\n  </layer>\n</jwf-flame>\n"
    );
    let mut ldoc = FlameDocument::open(&layered_xml).unwrap();
    assert_eq!(ldoc.layers().len(), 1);
    assert_eq!(ldoc.layers()[0].weight, 0.8);
    assert_eq!(ldoc.layers()[0].density, 0.9);
    assert!(matches!(
        ldoc.delete_layer(0),
        Err(DocumentError::CannotDeleteLastLayer)
    ));
    assert!(ldoc.set_layer_weight(0, 1.5).is_err());
    assert!(ldoc.set_layer_density(0, -0.1).is_err());
    assert!(ldoc.set_layer_weight(5, 0.5).is_err());

    assert!(ldoc.set_layer_weight(0, 0.65).unwrap());
    assert!(ldoc.set_layer_density(0, 0.75).unwrap());
    assert_eq!(ldoc.layers()[0].weight, 0.65);
    assert_eq!(ldoc.layers()[0].density, 0.75);

    let l1 = ldoc.add_layer().unwrap();
    assert_eq!(l1, 1);
    assert_eq!(ldoc.layer_count(), 2);
    let l1_fid = ldoc.add_final_transform(Some(1)).unwrap();
    assert_eq!(l1_fid, TransformId::layered_final(1));
    assert_eq!(l1_fid.to_string(), "layer[1]/finalxform");
    assert!(ldoc.layers()[1].has_final_xform);

    let l2 = ldoc.duplicate_layer(1).unwrap();
    assert_eq!(l2, 2);
    assert_eq!(ldoc.layer_count(), 3);
    assert!(ldoc.layers()[2].has_final_xform);

    ldoc.delete_layer(2).unwrap();
    assert_eq!(ldoc.layer_count(), 2);
    assert!(ldoc.xml().contains("<!-- layered -->"));

    // Undo/redo round-trip back to original XML.
    let before_undo_layered = ldoc.xml().to_owned();
    let mut undo_steps = 0;
    while ldoc.undo() {
        undo_steps += 1;
    }
    assert!(undo_steps >= 5);
    assert_eq!(ldoc.xml(), layered_xml);
    for _ in 0..undo_steps {
        assert!(ldoc.redo());
    }
    assert_eq!(ldoc.xml(), before_undo_layered);
    while ldoc.undo() {}
    assert_eq!(ldoc.xml(), layered_xml);

    // Layer cap guard (MAX_LAYERS = 16).
    while ldoc.layer_count() < MAX_LAYERS {
        ldoc.add_layer().unwrap();
    }
    assert!(matches!(
        ldoc.add_layer(),
        Err(DocumentError::TooManyLayers { max: 16 })
    ));
    assert!(matches!(
        ldoc.duplicate_layer(0),
        Err(DocumentError::TooManyLayers { max: 16 })
    ));
}

#[test]
fn v2_pr2_codex_regressions_entities_nbsp_multiple_finals_self_closing_and_mixed_newlines() {
    use rwildfire_flame_document::{AffineVertex, Diagnostic};

    // 1. Entity-encoded chaos whitespace (`1&#32;2 &#32;`): splices exact token 0 without corrupting
    //    row or clearing redo on any error.
    let chaos_xml = "<flame size=\"100 100\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" chaos=\"1&#32;2 &#32;\" /><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut doc = FlameDocument::open(chaos_xml).unwrap();
    let x0 = TransformId::ordinary(0);
    assert_eq!(doc.chaos_row(x0).unwrap(), vec![1.0, 2.0]);
    assert!(doc.set_chaos_weight(x0, 0, 0.5).unwrap());
    assert_eq!(doc.chaos_row(x0).unwrap(), vec![0.5, 2.0]);
    assert!(doc.undo());
    assert!(doc.can_redo());
    let rev_before = doc.revision();
    // Invalid negative chaos edit must leave XML, revision, undo, and redo untouched.
    assert!(doc.set_chaos_weight(x0, 0, -1.0).is_err());
    assert_eq!(doc.xml(), chaos_xml);
    assert_eq!(doc.revision(), rev_before);
    assert!(doc.can_redo());

    // 2. Entity-encoded & NBSP-separated `coefs` and `post`: parses cleanly, preserves untouched
    //    entity spellings (`&#49;`) and double-space separators, and `1e17` no-op vertex edit is a no-op.
    let ent_xml = "<flame size=\"100 100\"><xform weight=\"1\" coefs=\"&#49;  0 0 1 0 0\" post=\"&#49;  0 0 1 1e17 0\" yzCoefs=\"2&#xA0;0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let mut edoc = FlameDocument::open(ent_xml).unwrap();
    assert_eq!(
        edoc.transform(x0).unwrap().coefs(),
        Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    );
    assert_eq!(
        edoc.transform(x0).unwrap().yz_coefs(),
        Some([2.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    );
    assert!(edoc.translate(x0, 0.25, 0.0).unwrap());
    assert!(edoc.xml().contains("coefs=\"&#49;  0 0 1 0.25 0\""));
    // No-op Origin vertex at 1e17 must not collapse X basis.
    assert!(!edoc
        .set_post_vertex(x0, AffineVertex::Origin, [1e17, 0.0])
        .unwrap());
    assert!(edoc
        .set_post_coefs(x0, [1.0, 0.0, 0.0, 1.0, 1e17, 0.5])
        .unwrap());
    assert!(edoc.xml().contains("post=\"&#49;  0 0 1 1e17 0.5\""));

    // 3. Multiple <finalxform> elements are all exposed with distinct indexed IDs and targeted removal;
    //    missing-coefs <finalxform> reports MissingCoefs and can be repaired via set_coefs.
    let multi_f_xml = "<flame size=\"100 100\">\n  <xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" />\n  <finalxform linear3D=\"1\" />\n  <finalxform coefs=\"0.5 0 0 0.5 0.1 0.2\" spherical=\"1\" />\n</flame>\n";
    let mut mf = FlameDocument::open(multi_f_xml).unwrap();
    assert_eq!(mf.final_transforms().len(), 2);
    let f0 = TransformId::ordinary_final_at(0);
    let f1 = TransformId::ordinary_final_at(1);
    assert_eq!(f0.to_string(), "finalxform");
    assert_eq!(f1.to_string(), "finalxform[1]");
    assert!(f0 < f1);
    assert!(mf
        .diagnostics()
        .contains(&Diagnostic::MissingCoefs { transform: f0 }));
    // Repair missing coefs on f0.
    assert!(mf.set_coefs(f0, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).unwrap());
    assert!(!mf
        .diagnostics()
        .contains(&Diagnostic::MissingCoefs { transform: f0 }));
    // Remove f1 specifically, leaving f0 intact.
    mf.remove_final_transform_by_id(f1).unwrap();
    assert_eq!(mf.final_transforms().len(), 1);
    assert!(mf.xml().contains("linear3D=\"1\""));
    assert!(!mf.xml().contains("spherical=\"1\""));

    // 4. Self-closing <flame/> and <jwf-flame/> containers + mixed CRLF header / LF body local newline.
    let mut sc_ord = FlameDocument::open("<flame size=\"100 100\" />").unwrap();
    let sc_f = sc_ord.add_final_transform(None).unwrap();
    assert!(sc_ord.transform(sc_f).is_some());
    assert!(sc_ord.xml().contains("</flame>"));

    let mut sc_lay = FlameDocument::open("<jwf-flame size=\"100 100\" />").unwrap();
    assert_eq!(sc_lay.add_layer().unwrap(), 0);
    assert_eq!(sc_lay.layer_count(), 1);
    assert!(sc_lay.xml().contains("</jwf-flame>"));

    let mixed_nl = "<!-- crlf header -->\r\n<flame size=\"100 100\">\n  <xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" />\n</flame>\n";
    let mut mdoc = FlameDocument::open(mixed_nl).unwrap();
    mdoc.add_final_transform(None).unwrap();
    // Only the header had CRLF; the inserted finalxform line inside the LF body must use LF.
    assert_eq!(mdoc.xml().matches("\r\n").count(), 1);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// PR 1 property invariants: deterministic random generation, lossless comment/attribute
    /// preservation across all 4 mutators, valid 256-entry RGB palette invariants, single-step
    /// undo/redo byte-identity, and fail-closed invalid-strength rejection without history drift.
    #[test]
    fn v2_pr4_templates_randomizer_and_mutators_properties(
        seed in any::<u64>(),
        mut_seed in any::<u64>(),
        solid in any::<bool>(),
        strength_steps in 5u32..=100u32,
        bad_neg in -10.0f64..-0.01f64,
        bad_hi in 1.01f64..10.0f64,
    ) {
        use rwildfire_flame_document::{generate_random_flame, FlameTemplate};

        let strength = f64::from(strength_steps) / 100.0;

        // 1. Deterministic random flame generation & structural distinctness across distinct seeds
        //    (stripping the `name="..."` attribute so seed-only title changes cannot satisfy it).
        let r1 = generate_random_flame(seed, solid);
        let r2 = generate_random_flame(seed, solid);
        prop_assert_eq!(r1.xml(), r2.xml());
        prop_assert_eq!(r1.is_solid(), solid);
        prop_assert!(r1.transforms().len() >= 2);
        let r_other = generate_random_flame(seed.wrapping_add(1), solid);
        let strip_name = |s: &str| {
            let start = s.find("name=\"").unwrap();
            let end = start + 6 + s[start + 6..].find('"').unwrap() + 1;
            format!("{}{}", &s[..start], &s[end..])
        };
        prop_assert_ne!(strip_name(r1.xml()), strip_name(r_other.xml()));

        // 2. Every built-in template opens with >= 2 editable transforms and a 256-entry RGB palette.
        for tpl in FlameTemplate::ALL {
            let doc = tpl.build();
            prop_assert!(doc.transforms().len() >= 2);
            prop_assert_eq!(doc.is_solid(), tpl.is_solid());
            prop_assert_eq!(doc.palette_rgb(None).expect("template palette").len(), 256);
        }

        // 3. Inject an untouched comment + unknown root/xform attrs and verify all 4 mutators
        //    preserve them losslessly and undo/redo byte-identically in a single step.
        let marker_comment = "<!-- v2-pr4-preserve-me -->\n";
        let injected = format!(
            "{marker_comment}{}",
            r1.xml()
                .replacen("<flame ", "<flame custom_keep=\"alpha &amp; beta\" ", 1)
                .replacen("<xform ", "<xform custom_xf=\"keep42\" ", 1)
        );
        let mut doc = FlameDocument::open(&injected).expect("open injected random flame");

        for kind in 0u8..4 {
            let before = doc.xml().to_owned();
            let rev0 = doc.revision();
            let changed = match kind {
                0 => doc.mutate_affines(mut_seed, strength).unwrap(),
                1 => doc.mutate_variations(mut_seed, strength).unwrap(),
                2 => doc.mutate_palette(None, mut_seed, strength).unwrap(),
                _ => doc.mutate_all(None, mut_seed, strength).unwrap(),
            };
            prop_assert!(doc.xml().starts_with(marker_comment));
            prop_assert!(doc.xml().contains("custom_keep=\"alpha &amp; beta\""));
            prop_assert!(doc.xml().contains("custom_xf=\"keep42\""));
            let pal = doc.palette_rgb(None).expect("valid 256-entry palette after mutation");
            prop_assert_eq!(pal.len(), 256);
            if matches!(kind, 0 | 2 | 3) && strength >= 0.25 {
                prop_assert!(changed, "mutator kind={kind} at strength={strength} must mutate");
            }
            if changed {
                prop_assert_eq!(doc.revision(), rev0 + 1, "mutation must commit in exactly 1 undo step");
                prop_assert_ne!(doc.xml(), before.as_str());
                let after = doc.xml().to_owned();
                prop_assert!(doc.undo());
                prop_assert_eq!(doc.xml(), before.as_str());
                prop_assert!(doc.redo());
                prop_assert_eq!(doc.xml(), after.as_str());
                prop_assert!(doc.undo());
                prop_assert_eq!(doc.xml(), before.as_str());
            } else {
                prop_assert_eq!(doc.revision(), rev0);
                prop_assert_eq!(doc.xml(), before.as_str());
            }
        }

        // 4. Out-of-range / non-finite strength fails closed without mutating XML, revision, or redo.
        prop_assert!(doc.mutate_affines(mut_seed, 0.5).unwrap());
        prop_assert!(doc.undo());
        prop_assert!(doc.can_redo());
        let snap_xml = doc.xml().to_owned();
        let snap_rev = doc.revision();
        for bad in [bad_neg, bad_hi, f64::NAN, f64::INFINITY] {
            prop_assert!(doc.mutate_affines(mut_seed, bad).is_err());
            prop_assert!(doc.mutate_variations(mut_seed, bad).is_err());
            prop_assert!(doc.mutate_palette(None, mut_seed, bad).is_err());
            prop_assert!(doc.mutate_all(None, mut_seed, bad).is_err());
        }
        prop_assert_eq!(doc.xml(), snap_xml.as_str());
        prop_assert_eq!(doc.revision(), snap_rev);
        prop_assert!(doc.can_redo());
    }

    /// PR 2 & PR 3 document invariants: lossless <finalxform>, post/yzCoefs/zxCoefs round-trips,
    /// chaos cell splicing, layered add/dup/delete + last-layer guard, and shared unprefixed alias
    /// ownership (`phoenix_*`, `octa_*`, `cpow_*`) under `#N#` indexed peers.
    #[test]
    fn v2_pr4_finalxform_post_3d_chaos_layers_and_shared_aliases_properties(
        post_vals in prop::array::uniform6(coord()),
        yz_vals in prop::array::uniform6(coord()),
        zx_vals in prop::array::uniform6(coord()),
        chaos0 in (0u32..=400u32).prop_map(|n| f64::from(n) / 100.0),
        chaos1 in (0u32..=400u32).prop_map(|n| f64::from(n) / 100.0),
        layer_w in (0u32..=100u32).prop_map(|n| f64::from(n) / 100.0),
        layer_d in (0u32..=100u32).prop_map(|n| f64::from(n) / 100.0),
        alias_case in 0u8..3u8,
    ) {
        let pal = "102030".repeat(256);
        let ord_xml = format!(
            "<!-- keep-ord -->\n<flame size=\"120 120\" scale=\"40\">\n  <xform weight=\"1\" color=\"0.1\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" chaos=\"1.00  2.50\" />\n  <xform weight=\"1\" color=\"0.9\" coefs=\"0.5 0 0 0.5 0.2 0\" linear3D=\"1\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>\n"
        );
        let mut doc = FlameDocument::open(&ord_xml).unwrap();
        let x0 = TransformId::ordinary(0);

        // 1. <finalxform> add, duplicate-add guard, post/yzCoefs/zxCoefs round-trip & clear.
        let fid = doc.add_final_transform(None).unwrap();
        prop_assert_eq!(fid, TransformId::ordinary_final());
        prop_assert!(matches!(
            doc.add_final_transform(None),
            Err(DocumentError::FinalTransformAlreadyExists)
        ));
        let _ = doc.set_post_coefs(fid, post_vals).unwrap();
        prop_assert_eq!(doc.transform(fid).unwrap().post_coefs(), Some(post_vals));
        let _ = doc.set_yz_coefs(fid, yz_vals).unwrap();
        prop_assert_eq!(doc.transform(fid).unwrap().yz_coefs(), Some(yz_vals));
        let _ = doc.set_zx_coefs(fid, zx_vals).unwrap();
        prop_assert_eq!(doc.transform(fid).unwrap().zx_coefs(), Some(zx_vals));

        // Non-finite 3D/post edits must fail closed without clearing redo history.
        prop_assert!(doc.undo());
        prop_assert!(doc.can_redo());
        let rev_hold = doc.revision();
        prop_assert!(doc.set_post_coefs(fid, [f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]).is_err());
        prop_assert!(doc.set_yz_coefs(fid, [f64::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0]).is_err());
        prop_assert!(doc.set_zx_coefs(fid, [1.0, 0.0, 0.0, f64::NEG_INFINITY, 0.0, 0.0]).is_err());
        prop_assert_eq!(doc.revision(), rev_hold);
        prop_assert!(doc.can_redo());
        prop_assert!(doc.redo());

        prop_assert!(doc.clear_post_coefs(fid).unwrap());
        prop_assert!(doc.transform(fid).unwrap().post_coefs().is_none());
        prop_assert!(doc.clear_yz_coefs(fid).unwrap());
        prop_assert!(doc.transform(fid).unwrap().yz_coefs().is_none());
        prop_assert!(doc.clear_zx_coefs(fid).unwrap());
        prop_assert!(doc.transform(fid).unwrap().zx_coefs().is_none());
        doc.remove_final_transform_by_id(fid).unwrap();
        prop_assert!(doc.final_transforms().is_empty());

        // 2. Chaos matrix cell editing preserves exact untouched token spellings/separators and guards.
        let _ = doc.set_chaos_weight(x0, 0, chaos0).unwrap();
        prop_assert!(
            doc.xml().contains("  2.50\""),
            "editing chaos cell 0 must preserve untouched double-space separator and spelling `2.50`"
        );
        let _ = doc.set_chaos_weight(x0, 1, chaos1).unwrap();
        prop_assert_eq!(doc.chaos_row(x0).unwrap(), vec![chaos0, chaos1]);
        prop_assert!(doc.set_chaos_weight(x0, 0, -0.01).is_err());
        prop_assert!(doc.set_chaos_weight(x0, 0, f64::NAN).is_err());
        prop_assert!(doc.set_chaos_weight(x0, 2, 1.0).is_err());
        prop_assert_eq!(doc.chaos_row(x0).unwrap(), vec![chaos0, chaos1]);
        prop_assert!(doc.xml().starts_with("<!-- keep-ord -->\n"));
        while doc.undo() {}
        prop_assert_eq!(doc.xml(), ord_xml.as_str());

        // 3. Layered <jwf-flame> weight/density/add/dup/delete + last-layer guard + distinguishable dup content.
        let lay_xml = format!(
            "<!-- keep-lay -->\n<jwf-flame size=\"120 120\" scale=\"40\">\n  <layer weight=\"1\" density=\"1\" visible=\"1\" custom_layer=\"L0-unique\">\n    <xform weight=\"1\" color=\"0.37\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" />\n    <palette count=\"256\" format=\"RGB\">{pal}</palette>\n  </layer>\n</jwf-flame>\n"
        );
        let mut ldoc = FlameDocument::open(&lay_xml).unwrap();
        prop_assert!(matches!(
            ldoc.delete_layer(0),
            Err(DocumentError::CannotDeleteLastLayer)
        ));
        let _ = ldoc.set_layer_weight(0, layer_w).unwrap();
        let _ = ldoc.set_layer_density(0, layer_d).unwrap();
        prop_assert_eq!(ldoc.layers()[0].weight, layer_w);
        prop_assert_eq!(ldoc.layers()[0].density, layer_d);
        let l1 = ldoc.add_layer().unwrap();
        let l2 = ldoc.duplicate_layer(0).unwrap();
        prop_assert_eq!(ldoc.layer_count(), 3);
        prop_assert_eq!(
            ldoc.xml().matches("custom_layer=\"L0-unique\"").count(),
            2,
            "duplicate_layer(0) must clone layer 0's distinguishable XML rather than inserting a default layer"
        );
        prop_assert_eq!(ldoc.xml().matches("color=\"0.37\"").count(), 2);
        ldoc.delete_layer(l2).unwrap();
        prop_assert_eq!(ldoc.layer_count(), 2);
        prop_assert_eq!(l1, 1);
        prop_assert!(ldoc.xml().starts_with("<!-- keep-lay -->\n"));
        while ldoc.undo() {}
        prop_assert_eq!(ldoc.xml(), lay_xml.as_str());

        // 4. Shared unprefixed alias ownership under #N# indexed peers (`phoenix_*`, `octa_*`, `cpow_*`).
        let (owner, indexed, alias_attr, alias_val) = match alias_case {
            0 => ("phoenix_julia", "phoenix_julia#1#", "phoenix_power", "3"),
            1 => ("octagon", "octagon#1#", "octa_x", "0.25"),
            _ => ("cpow3", "cpow3#1#", "cpow_d", "0.9"),
        };
        let alias_xml = format!(
            "<flame size=\"120 120\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"0.5\" {owner}=\"0.4\" {alias_attr}=\"{alias_val}\" {indexed}=\"0.2\" keep_attr=\"7\" /></flame>"
        );
        let mut adoc = FlameDocument::open(&alias_xml).unwrap();
        let expected_alias = format!("{alias_attr}=\"{alias_val}\"");
        // Removing first owner MUST preserve shared unprefixed alias while #1# peer remains.
        prop_assert!(adoc.remove_xform_variation(x0, owner).unwrap());
        prop_assert!(adoc.xml().contains(&expected_alias));
        prop_assert!(adoc.xml().contains("keep_attr=\"7\""));
        // Removing last owning #1# peer MUST delete the shared unprefixed alias too.
        prop_assert!(adoc.remove_xform_variation(x0, indexed).unwrap());
        prop_assert!(!adoc.xml().contains(alias_attr));
        prop_assert!(adoc.xml().contains("keep_attr=\"7\""));
        while adoc.undo() {}
        prop_assert_eq!(adoc.xml(), alias_xml.as_str());
    }
}

#[test]
fn v3_pr2_palette_studio_lossless_presets_formats_and_guards() {
    use rwildfire_flame_document::{
        adjust_hsbc_rgb, format_map_palette, format_ugr_palette, gradient_from_stops, invert_rgb,
        parse_map_palette, parse_ugr_palette, reverse_rgb, sample_stops_from_rgb, smooth_rgb,
        GradientStop, PalettePreset, MAX_GRADIENT_STOPS, MAX_PALETTE_FILE_BYTES, MAX_SMOOTH_PASSES,
    };

    // Build a palette with lowercase hex, CRLF line breaks, and an inner XML comment.
    let mut pal_lines = String::new();
    for i in 0..256u16 {
        let r = i as u8;
        let g = (255 - i) as u8;
        let b = ((i * 3) & 0xFF) as u8;
        pal_lines.push_str(&format!("{r:02x}{g:02x}{b:02x}"));
        if i % 8 == 7 {
            pal_lines.push_str("\r\n");
        }
        if i == 127 {
            pal_lines.push_str("<!-- mid-palette-comment -->\r\n");
        }
    }
    let xml = format!(
        "<!-- outer -->\r\n<flame name=\"pal\" size=\"120 120\" scale=\"40\">\r\n  <xform weight=\"1\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\" custom_attr=\"keep\" />\r\n  <palette count=\"256\" format=\"RGB\">\r\n{pal_lines}  </palette>\r\n</flame>\r\n"
    );
    let mut doc = FlameDocument::open(&xml).unwrap();
    let orig_rgb = doc.palette_rgb(None).unwrap();

    // 1. Reverse and invert are exact involutions, single-undo, preserving comments and CRLF.
    assert!(doc.reverse_palette(None).unwrap());
    assert_eq!(doc.palette_rgb(None).unwrap(), reverse_rgb(&orig_rgb));
    assert!(doc.xml().contains("<!-- mid-palette-comment -->\r\n"));
    assert!(doc.xml().contains("custom_attr=\"keep\""));
    assert!(doc.reverse_palette(None).unwrap());
    assert_eq!(doc.palette_rgb(None).unwrap(), orig_rgb);
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(doc.xml(), xml);

    assert!(doc.invert_palette(None).unwrap());
    assert_eq!(doc.palette_rgb(None).unwrap(), invert_rgb(&orig_rgb));
    assert!(doc.invert_palette(None).unwrap());
    assert_eq!(doc.palette_rgb(None).unwrap(), orig_rgb);
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(doc.xml(), xml);

    // 2. Smooth bounds & behavior.
    assert!(doc.smooth_palette(None, 0).is_err());
    assert!(doc.smooth_palette(None, MAX_SMOOTH_PASSES + 1).is_err());
    assert!(doc.smooth_palette(None, 2).unwrap());
    assert_eq!(
        doc.palette_rgb(None).unwrap(),
        smooth_rgb(&orig_rgb, 2).unwrap()
    );
    assert!(doc.undo());
    assert_eq!(doc.xml(), xml);

    // 3. HSBC identity no-op, range guards, and contrast flattening.
    assert!(!doc.adjust_palette_hsbc(None, 0.0, 0.0, 0.0, 0.0).unwrap());
    assert!(!doc.adjust_palette_hsbc(None, 360.0, 0.0, 0.0, 0.0).unwrap());
    assert!(doc
        .adjust_palette_hsbc(None, f64::NAN, 0.0, 0.0, 0.0)
        .is_err());
    assert!(doc.adjust_palette_hsbc(None, 0.0, 1.5, 0.0, 0.0).is_err());
    assert!(doc.adjust_palette_hsbc(None, 0.0, 0.0, -1.5, 0.0).is_err());
    assert!(doc.adjust_palette_hsbc(None, 0.0, 0.0, 0.0, 1.1).is_err());
    assert_eq!(doc.xml(), xml);
    let flat = adjust_hsbc_rgb(&orig_rgb, 0.0, 0.0, 0.0, -1.0).unwrap();
    assert!(flat.iter().all(|&c| c == [128, 128, 128]));
    assert!(doc
        .adjust_palette_hsbc(None, 90.0, 0.1, -0.05, 0.2)
        .unwrap());
    assert!(doc.undo());
    assert_eq!(doc.xml(), xml);

    // 4. All 8 presets & stop gradient editor.
    for &preset in PalettePreset::ALL {
        assert!(doc.apply_palette_preset(None, preset).unwrap());
        assert_eq!(doc.palette_rgb(None).unwrap(), preset.rgb());
        assert!(doc.xml().contains("<!-- mid-palette-comment -->\r\n"));
        assert!(doc.undo());
        assert_eq!(doc.xml(), xml);
    }

    let stops = [
        GradientStop::new(1.0, [0, 0, 255]),
        GradientStop::new(0.0, [255, 0, 0]),
        GradientStop::new(0.5, [0, 255, 0]),
    ];
    let grad = gradient_from_stops(&stops).unwrap();
    assert_eq!(grad[0], [255, 0, 0]);
    assert_eq!(grad[255], [0, 0, 255]);
    assert!(doc.apply_palette_gradient(None, &stops).unwrap());
    assert_eq!(doc.palette_rgb(None).unwrap(), grad);
    assert!(doc.undo());
    assert_eq!(doc.xml(), xml);

    let sampled = sample_stops_from_rgb(&grad, 4);
    assert_eq!(sampled.len(), 4);
    assert_eq!(sampled[0].rgb, [255, 0, 0]);
    assert_eq!(sampled[3].rgb, [0, 0, 255]);

    assert!(gradient_from_stops(&[GradientStop::new(0.0, [0, 0, 0])]).is_err());
    assert!(gradient_from_stops(&[
        GradientStop::new(-0.1, [0, 0, 0]),
        GradientStop::new(1.0, [255, 255, 255]),
    ])
    .is_err());
    assert!(gradient_from_stops(&[
        GradientStop::new(f64::NAN, [0, 0, 0]),
        GradientStop::new(1.0, [255, 255, 255]),
    ])
    .is_err());
    let too_many = vec![GradientStop::new(0.5, [1, 2, 3]); MAX_GRADIENT_STOPS + 1];
    assert!(gradient_from_stops(&too_many).is_err());

    // 5. .map & .ugr format round-trip and fail-closed guards.
    let map_text = format_map_palette(&orig_rgb);
    assert_eq!(parse_map_palette(&map_text).unwrap(), orig_rgb);
    let commented_map = format!("# header\n; second\n\n{map_text}");
    assert_eq!(parse_map_palette(&commented_map).unwrap(), orig_rgb);
    assert!(parse_map_palette("255 0 0\n").is_err());
    assert!(parse_map_palette(&format!("{map_text}1 2 3\n")).is_err());
    assert!(parse_map_palette(&"256 0 0\n".repeat(256)).is_err());
    assert!(parse_map_palette(&"1 2 3 4\n".repeat(256)).is_err());
    assert!(parse_map_palette(&"0 0 0\n".repeat(MAX_PALETTE_FILE_BYTES)).is_err());

    let smooth_pal = PalettePreset::Plasma.rgb();
    let ugr_text = format_ugr_palette("Neon \"Test\" {1}", &smooth_pal);
    let (ugr_title, ugr_rgb) = parse_ugr_palette(&ugr_text).unwrap();
    assert_eq!(ugr_title.as_deref(), Some("Neon Test 1"));
    assert_eq!(ugr_rgb[0], smooth_pal[0]);
    assert_eq!(ugr_rgb[255], smooth_pal[255]);
    for i in 0..256 {
        for ch in 0..3 {
            assert!(
                smooth_pal[i][ch].abs_diff(ugr_rgb[i][ch]) <= 2,
                "ugr mismatch at {i}[{ch}]: {} vs {}",
                smooth_pal[i][ch],
                ugr_rgb[i][ch]
            );
        }
    }
    let commented_ugr = "; gradient:\nMyGrad {\ngradient:\n  title=\"index=999 color=999\"\n  index=0 color=255\n  index=399 color=16711680\n}\n";
    let (ct, crgb) = parse_ugr_palette(commented_ugr).unwrap();
    assert_eq!(ct.as_deref(), Some("index=999 color=999"));
    assert_eq!(crgb[0], [255, 0, 0]);
    assert_eq!(crgb[255], [0, 0, 255]);
    assert!(parse_ugr_palette("no gradient here").is_err());
    assert!(parse_ugr_palette("A {\ngradient:\n  index=0 color=0\n").is_err());
    assert!(
        parse_ugr_palette("A {\ngradient:\n  index=400 color=0\n  index=0 color=0\n}").is_err()
    );
    assert!(
        parse_ugr_palette("A {\ngradient:\n  index=0 color=16777216\n  index=399 color=0\n}")
            .is_err()
    );
    assert!(parse_ugr_palette("A {\ngradient:\n  index=0 color=0\n  index=10\n}").is_err());

    // 6. Layered flame palette editing modifies only the targeted layer.
    let pal_a = "112233".repeat(256);
    let pal_b = "AABBCC".repeat(256);
    let lay_xml = format!(
        "<jwf-flame size=\"100 100\">\n  <layer weight=\"1\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_a}</palette></layer>\n  <layer weight=\"1\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_b}</palette></layer>\n</jwf-flame>\n"
    );
    let mut ldoc = FlameDocument::open(&lay_xml).unwrap();
    assert!(ldoc.invert_palette(Some(0)).unwrap());
    assert_eq!(ldoc.palette_rgb(Some(0)).unwrap()[0], [0xEE, 0xDD, 0xCC]);
    assert_eq!(ldoc.palette_rgb(Some(1)).unwrap()[0], [0xAA, 0xBB, 0xCC]);
    assert!(ldoc.xml().contains(&pal_b));
    assert!(ldoc.undo());
    assert_eq!(ldoc.xml(), lay_xml);
}

#[test]
fn v3_pr2_multi_flame_packs_sibling_preservation_and_guards() {
    use rwildfire_flame_document::{Diagnostic, Layout, PalettePreset, MAX_PACK_FLAMES};

    let pal0 = "102030".repeat(256);
    let pal1 = "405060".repeat(256);
    let pal2 = "708090".repeat(256);
    let flame0 = format!(
        "<flame name=\"Alpha\" size=\"120 120\" scale=\"40\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" keep0=\"yes\" /><palette count=\"256\" format=\"RGB\">{pal0}</palette></flame>"
    );
    let flame1 = format!(
        "<flame name=\"SolidBeta\" sld_render_enabled=\"1\" size=\"120 120\" scale=\"40\"><xform weight=\"1\" coefs=\"0.8 0 0 0.8 0.1 0.2\" spherical3D=\"1\" keep1=\"yes\" /><palette count=\"256\" format=\"RGB\">{pal1}</palette></flame>"
    );
    let flame2 = format!(
        "<jwf-flame name=\"LayeredGamma\" size=\"120 120\" scale=\"40\"><layer weight=\"1\"><xform weight=\"1\" coefs=\"0.5 0 0 0.5 0 0\" swirl=\"1\" keep2=\"yes\" /><palette count=\"256\" format=\"RGB\">{pal2}</palette></layer></jwf-flame>"
    );
    let pack_xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- pack header -->\n<flames version=\"1\">\n  <meta note=\"preserve-me\" />\n  {flame0}\n  <!-- between 0 and 1 -->\n  {flame1}\n  {flame2}\n</flames>\n"
    );

    let mut doc = FlameDocument::open(&pack_xml).unwrap();
    assert!(doc.is_pack());
    assert_eq!(doc.active_flame_index(), 0);
    assert_eq!(doc.pack_flames().len(), 3);
    assert_eq!(doc.pack_flames()[0].name.as_deref(), Some("Alpha"));
    assert_eq!(doc.pack_flames()[0].layout, Layout::Ordinary);
    assert!(!doc.pack_flames()[0].solid);
    assert_eq!(doc.pack_flames()[1].name.as_deref(), Some("SolidBeta"));
    assert!(doc.pack_flames()[1].solid);
    assert_eq!(doc.pack_flames()[2].name.as_deref(), Some("LayeredGamma"));
    assert_eq!(doc.pack_flames()[2].layout, Layout::Layered);
    assert!(doc.diagnostics().contains(&Diagnostic::UnsupportedElement {
        path: "flames".to_owned(),
        name: "meta".to_owned(),
    }));
    assert_eq!(doc.active_flame_xml(), flame0);

    // Selecting flames must NOT modify XML or bump revision.
    let rev0 = doc.revision();
    assert!(!doc.select_flame(0).unwrap());
    assert!(doc.select_flame(1).unwrap());
    assert_eq!(doc.active_flame_index(), 1);
    assert!(doc.is_solid());
    assert_eq!(doc.active_flame_xml(), flame1);
    assert_eq!(doc.xml(), pack_xml);
    assert_eq!(doc.revision(), rev0);

    // Editing flame #1 (affine + palette + mutate_all) MUST leave flame #0, flame #2,
    // <meta>, and comments 100% byte-for-byte intact.
    assert!(doc.translate(TransformId::ordinary(0), 0.5, -0.25).unwrap());
    assert!(doc.xml().contains(&flame0));
    assert!(doc.xml().contains(&flame2));
    assert!(doc.xml().contains("<meta note=\"preserve-me\" />"));
    assert!(doc.xml().contains("<!-- between 0 and 1 -->"));
    assert!(doc
        .apply_palette_preset(None, PalettePreset::Plasma)
        .unwrap());
    assert!(doc.xml().contains(&flame0));
    assert!(doc.xml().contains(&flame2));
    assert!(doc.mutate_all(None, 42, 0.25).unwrap());
    assert!(doc.xml().contains(&flame0));
    assert!(doc.xml().contains(&flame2));
    while doc.undo() {}
    assert_eq!(doc.xml(), pack_xml);

    // Reordering preserves every flame's exact bytes and outer comments, tracking active index.
    assert!(doc.select_flame(2).unwrap());
    assert!(doc.move_flame(2, 0).unwrap());
    assert_eq!(doc.active_flame_index(), 0);
    assert_eq!(doc.pack_flames()[0].name.as_deref(), Some("LayeredGamma"));
    assert_eq!(doc.pack_flames()[1].name.as_deref(), Some("Alpha"));
    assert_eq!(doc.pack_flames()[2].name.as_deref(), Some("SolidBeta"));
    assert!(doc.xml().contains(&flame0));
    assert!(doc.xml().contains(&flame1));
    assert!(doc.xml().contains(&flame2));
    assert!(doc.xml().contains("<!-- between 0 and 1 -->"));
    assert!(doc.undo());
    assert_eq!(doc.xml(), pack_xml);
    assert_eq!(doc.active_flame_index(), 2);

    // Duplicate and delete inside pack.
    let dup_idx = doc.duplicate_active_flame().unwrap();
    assert_eq!(dup_idx, 3);
    assert_eq!(doc.pack_flames().len(), 4);
    assert_eq!(doc.xml().matches(&flame2).count(), 2);
    doc.delete_flame(3).unwrap();
    assert_eq!(doc.pack_flames().len(), 3);
    doc.delete_flame(0).unwrap();
    doc.delete_flame(0).unwrap();
    assert_eq!(doc.pack_flames().len(), 1);
    assert_eq!(
        doc.delete_flame(0),
        Err(DocumentError::CannotDeleteLastFlame)
    );
    while doc.undo() {}
    assert_eq!(doc.xml(), pack_xml);

    // Promoting standalone flame with XML declaration keeps declaration outside <flames>
    // and undoes back to exact standalone bytes.
    let standalone = format!("<?xml version=\"1.0\"?>\n{flame0}\n");
    let mut sdoc = FlameDocument::open(&standalone).unwrap();
    assert!(!sdoc.is_pack());
    assert_eq!(sdoc.duplicate_active_flame().unwrap(), 1);
    assert!(sdoc.is_pack());
    assert_eq!(sdoc.pack_flames().len(), 2);
    assert!(sdoc.xml().starts_with("<?xml version=\"1.0\"?>\n<flames>"));
    assert_eq!(sdoc.xml().matches(&flame0).count(), 2);
    assert!(sdoc.undo());
    assert!(!sdoc.is_pack());
    assert_eq!(sdoc.xml(), standalone);

    // Fail-closed pack guards.
    assert_eq!(
        FlameDocument::open("<flames></flames>").unwrap_err(),
        DocumentError::EmptyPack
    );
    let oversized = format!(
        "<flames>{}</flames>",
        "<flame/>".repeat(MAX_PACK_FLAMES + 1)
    );
    assert_eq!(
        FlameDocument::open(&oversized).unwrap_err(),
        DocumentError::TooManyPackFlames {
            max: MAX_PACK_FLAMES
        }
    );
    assert!(matches!(
        doc.select_flame(99),
        Err(DocumentError::InvalidFlameIndex { index: 99, .. })
    ));
}

#[test]
fn v3_pr2_codex_regressions_pack_ns_history_ugr_nibble_case_and_ties() {
    use rwildfire_flame_document::{
        format_map_palette, format_ugr_palette, gradient_from_stops, next_gap_stop_position,
        parse_map_palette, parse_ugr_palette, Diagnostic, GradientStop, MAX_DOCUMENT_BYTES,
    };

    // 1. Exact CRLF promotion with XML declaration + leading/trailing comments + undo/redo exact bytes.
    let f_body = "<flame name=\"Solo\" size=\"100 100\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>";
    let crlf_solo = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<!-- lead -->\r\n{f_body}\r\n<!-- trail -->\r\n"
    );
    let expected_promoted = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<!-- lead -->\r\n<flames>\r\n{f_body}\r\n{f_body}\r\n</flames>\r\n<!-- trail -->\r\n"
    );
    let mut pdoc = FlameDocument::open(&crlf_solo).unwrap();
    assert_eq!(pdoc.duplicate_active_flame().unwrap(), 1);
    assert_eq!(pdoc.xml(), expected_promoted);
    assert_eq!(pdoc.active_flame_index(), 1);
    // Moving a freshly duplicated byte-identical entry still updates active_flame_index and records undo.
    assert!(pdoc.move_flame(1, 0).unwrap());
    assert_eq!(pdoc.active_flame_index(), 0);
    assert!(pdoc.undo());
    assert_eq!(pdoc.active_flame_index(), 1);
    assert!(pdoc.undo());
    assert_eq!(pdoc.xml(), crlf_solo);
    assert_eq!(pdoc.active_flame_index(), 0);
    assert!(!pdoc.is_pack());
    assert!(pdoc.redo());
    assert_eq!(pdoc.xml(), expected_promoted);
    assert_eq!(pdoc.active_flame_index(), 1);

    // 2. Pack entries inheriting `<flames xmlns:v="urn:vendor">` open, select, edit, and save without
    //    injecting `xmlns:v` into saved pack XML while `active_flame_xml()` remains self-contained.
    let ns_pack = "<flames xmlns:v=\"urn:vendor\">\n  <before />\n  <flame name=\"A\" size=\"100 100\"><v:meta /><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>\n  <flame name=\"B\" size=\"100 100\"><v:meta /><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /></flame>\n  <after />\n</flames>\n";
    let mut ndoc = FlameDocument::open(ns_pack).unwrap();
    // Diagnostics strictly preserve document order: `<before/>` -> `<v:meta/>` -> `<after/>`.
    assert_eq!(
        ndoc.diagnostics(),
        &[
            Diagnostic::UnsupportedElement {
                path: "flames".to_owned(),
                name: "before".to_owned(),
            },
            Diagnostic::UnsupportedElement {
                path: "flame".to_owned(),
                name: "{urn:vendor}meta".to_owned(),
            },
            Diagnostic::UnsupportedElement {
                path: "flames".to_owned(),
                name: "after".to_owned(),
            },
        ]
    );
    assert!(ndoc.select_flame(1).unwrap());
    assert!(FlameDocument::open(ndoc.active_flame_xml()).is_ok());
    assert!(ndoc.translate(TransformId::ordinary(0), 0.5, 0.0).unwrap());
    // Saved pack XML must NOT have `xmlns:v` duplicated onto `<flame name="B">`.
    assert_eq!(ndoc.xml().matches("xmlns:v=").count(), 1);
    assert!(ndoc.xml().contains("coefs=\"1 0 0 1 0.5 0\""));
    assert!(ndoc.undo());
    assert_eq!(ndoc.xml(), ns_pack);

    // 3. Browse-away undo & redo always restore exact recorded edit endpoints.
    assert!(ndoc.select_flame(0).unwrap());
    assert!(ndoc.translate(TransformId::ordinary(0), 0.25, 0.0).unwrap());
    assert!(ndoc.select_flame(1).unwrap()); // browse away before undo
    assert!(ndoc.undo());
    assert_eq!(ndoc.active_flame_index(), 0);
    assert_eq!(ndoc.xml(), ns_pack);
    assert!(ndoc.select_flame(1).unwrap()); // browse away again before redo
    assert!(ndoc.redo());
    assert_eq!(
        ndoc.active_flame_index(),
        0,
        "redo must return to edited flame 0 rather than the browsed flame 1"
    );
    assert!(ndoc.active_flame_xml().contains("coefs=\"1 0 0 1 0.25 0\""));

    // 4. Deleting a flame with an inline trailing comment does NOT eat the preceding CRLF.
    let inline_cmt = "<flames>\r\n  <flame name=\"A\"><xform coefs=\"1 0 0 1 0 0\"/></flame>\r\n  <flame name=\"B\"><xform coefs=\"1 0 0 1 0 0\"/></flame><!-- keep-line -->\r\n</flames>\r\n";
    let mut idoc = FlameDocument::open(inline_cmt).unwrap();
    idoc.delete_flame(1).unwrap();
    assert_eq!(
        idoc.xml(),
        "<flames>\r\n  <flame name=\"A\"><xform coefs=\"1 0 0 1 0 0\"/></flame>\r\n  <!-- keep-line -->\r\n</flames>\r\n"
    );

    // 5. Lowercase nibble-preserving palette edit + entity/CDATA read-only guard.
    let pal_lower = format!("a1b2c3{}", "000000".repeat(255));
    let pal_xml = format!(
        "<flame size=\"100 100\"><xform coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_lower}</palette></flame>"
    );
    let mut lpal = FlameDocument::open(&pal_xml).unwrap();
    let mut target_rgb = lpal.palette_rgb(None).unwrap();
    target_rgb[0] = [0xA2, 0xB2, 0xC3];
    assert!(lpal.set_palette_rgb(None, &target_rgb).unwrap());
    assert!(
        lpal.xml().contains(">a2b2c3000000"),
        "single-nibble edit in lowercase entry must preserve lowercase case: {}",
        &lpal.xml()[..140]
    );
    assert!(lpal.undo());
    assert_eq!(lpal.xml(), pal_xml);

    let cdata_pal = format!(
        "<flame size=\"100 100\"><xform coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\"><![CDATA[{}]]></palette></flame>",
        "112233".repeat(256)
    );
    let mut cdoc = FlameDocument::open(&cdata_pal).unwrap();
    assert_eq!(cdoc.palette_rgb(None).unwrap()[0], [0x11, 0x22, 0x33]);
    assert!(cdoc.translate(TransformId::ordinary(0), 1.0, 0.0).unwrap());
    assert!(cdoc.undo());
    assert!(cdoc.can_redo());
    let rev_before = cdoc.revision();
    assert!(cdoc.invert_palette(None).is_err());
    assert_eq!(cdoc.xml(), cdata_pal);
    assert_eq!(cdoc.revision(), rev_before);
    assert!(cdoc.can_redo());

    // 6. Coincident gradient stop ties are consistent at 0.0, exact interior sample, and 1.0.
    let exact_mid = 128.0 / 255.0;
    let tie_stops = [
        GradientStop::new(0.0, [10, 0, 0]),
        GradientStop::new(0.0, [20, 0, 0]),
        GradientStop::new(exact_mid, [0, 30, 0]),
        GradientStop::new(exact_mid, [0, 40, 0]),
        GradientStop::new(1.0, [0, 0, 50]),
        GradientStop::new(1.0, [0, 0, 60]),
    ];
    let tie_rgb = gradient_from_stops(&tie_stops).unwrap();
    assert_eq!(tie_rgb[0], [20, 0, 0]);
    assert_eq!(tie_rgb[128], [0, 40, 0]);
    assert_eq!(tie_rgb[255], [0, 0, 60]);
    // next_gap_stop_position places new stop strictly inside the largest gap.
    let gap_pos = next_gap_stop_position(&[
        GradientStop::new(0.0, [0, 0, 0]),
        GradientStop::new(0.2, [100, 100, 100]),
        GradientStop::new(1.0, [255, 255, 255]),
    ]);
    assert!((gap_pos - 0.6).abs() < 1e-12);

    // 7. UTF-8 BOM MAP accepted; high-contrast checkerboard UGR round-trips bit-exactly;
    //    UGR handles `opacity:` section, `rotation=`, braces in titles, and rejects `smooth=yes` / malformed braces.
    let checker: [[u8; 3]; 256] = std::array::from_fn(|i| {
        if i % 2 == 0 {
            [0, 0, 0]
        } else {
            [255, 255, 255]
        }
    });
    let bom_map = format!("\u{FEFF}{}", format_map_palette(&checker));
    assert_eq!(parse_map_palette(&bom_map).unwrap(), checker);

    let checker_ugr = format_ugr_palette("Checker", &checker);
    let (_, checker_back) = parse_ugr_palette(&checker_ugr).unwrap();
    assert_eq!(
        checker_back, checker,
        "UGR export -> import must round-trip alternating black/white palette bit-exactly"
    );

    let ugr_with_opacity = "OpTest {\n  ; comment with }\ngradient:\n  title=\"Brace } Inside Title\" smooth=no rotation=0\n  index=0 color=255\n  index=200 color=65280\nopacity:\n  smooth=no index=0 opacity=255\n  index=399 opacity=128\n}\n";
    let (otitle, orgb) = parse_ugr_palette(ugr_with_opacity).unwrap();
    assert_eq!(otitle.as_deref(), Some("Brace } Inside Title"));
    assert_eq!(orgb[0], [255, 0, 0]);
    // Cyclic wrap: slot 399 wraps smoothly back toward index 0 ([255, 0, 0]) from index 200 ([0, 255, 0]).
    assert!(orgb[255][0] > 240 && orgb[255][1] < 15);

    // Rotation shifts the ring predictably.
    let rot_ugr = "Rot {\ngradient:\n  smooth=no rotation=200\n  index=0 color=255\n  index=200 color=65280\n}\n";
    let (_, rrgb) = parse_ugr_palette(rot_ugr).unwrap();
    assert_eq!(rrgb[0], [0, 255, 0]);

    // Reject missing opening brace, `smooth=yes`, and duplicate indices.
    assert!(parse_ugr_palette("gradient:\n  index=0 color=0\n  index=200 color=255\n}").is_err());
    assert!(parse_ugr_palette(
        "S {\ngradient:\n  smooth=yes\n  index=0 color=0\n  index=200 color=255\n}"
    )
    .is_err());
    assert!(
        parse_ugr_palette("D {\ngradient:\n  index=10 color=0\n  index=10 color=255\n}").is_err()
    );

    // 8. 16 MiB document cap prevents open & duplication from producing unopenable packs.
    let big_comment = "a".repeat(MAX_DOCUMENT_BYTES / 2 + 1024);
    let big_flame = format!(
        "<flame size=\"100 100\"><!-- {big_comment} --><xform coefs=\"1 0 0 1 0 0\" /></flame>"
    );
    let mut big_doc = FlameDocument::open(&big_flame).unwrap();
    assert_eq!(
        big_doc.duplicate_active_flame(),
        Err(DocumentError::DocumentTooLarge {
            max: MAX_DOCUMENT_BYTES
        })
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// PR 2 (Palette Studio transforms, `.map`/`.ugr` parser/serializer bounds & round-trips,
    /// and multi-flame `<flames>` pack lossless sibling preservation & undo/redo).
    #[test]
    fn v3_pr4_palette_transforms_formats_and_pack_properties(
        seed in any::<u64>(),
        hue in -180.0_f64..=180.0_f64,
        sat in -1.0_f64..=1.0_f64,
        bright in -1.0_f64..=1.0_f64,
        contrast in -1.0_f64..=1.0_f64,
        c0 in any::<[u8; 3]>(),
        c1 in any::<[u8; 3]>(),
        c2 in any::<[u8; 3]>(),
        mid_pos in 0.05_f64..=0.95_f64,
        tx in -4.0_f64..=4.0_f64,
        ty in -4.0_f64..=4.0_f64,
        move_from in 0usize..3,
        move_to in 0usize..3,
    ) {
        use rwildfire_flame_document::{
            format_map_palette, format_ugr_palette, gradient_from_stops, parse_map_palette,
            parse_ugr_palette, GradientStop, PalettePreset, MAX_PALETTE_FILE_BYTES,
        };

        // Deterministically synthesize a 256-entry RGB palette from `seed` via SplitMix64.
        let mut st = seed;
        let mut next_u8 = || -> u8 {
            st = st.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = st;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) & 0xFF) as u8
        };
        let pal: [[u8; 3]; 256] = std::array::from_fn(|_| [next_u8(), next_u8(), next_u8()]);
        let pal_hex: String = pal
            .iter()
            .map(|[r, g, b]| format!("{r:02X}{g:02X}{b:02X}"))
            .collect();

        // 1. `.map` and `.ugr` format -> parse round-trip bit-exactness + fail-closed bounds.
        let map_text = format_map_palette(&pal);
        prop_assert_eq!(parse_map_palette(&map_text).unwrap(), pal);
        let ugr_text = format_ugr_palette("PropGrad", &pal);
        let (title, ugr_back) = parse_ugr_palette(&ugr_text).unwrap();
        prop_assert_eq!(title.as_deref(), Some("PropGrad"));
        prop_assert_eq!(ugr_back, pal);
        // Fail-closed `.map`/`.ugr` guards: out-of-range channel, truncated, oversized.
        let bad_channel_map = format!("256 0 0\n{}", "0 0 0\n".repeat(255));
        prop_assert!(parse_map_palette(&bad_channel_map).is_err());
        let short_map = "1 2 3\n".repeat(255);
        prop_assert!(parse_map_palette(&short_map).is_err());
        let oversized = "0 0 0\n".repeat(MAX_PALETTE_FILE_BYTES / 6 + 2);
        prop_assert!(parse_map_palette(&oversized).is_err());
        prop_assert!(parse_ugr_palette(&oversized).is_err());

        // 2. Palette transforms: reverse & invert involutions, smooth constant fixed-point & local bounds,
        //    HSBC identity at (0,0,0,0) and non-finite rejection, gradient_from_stops endpoints & monotonicity.
        let flame_xml = format!(
            "<flame name=\"P\" size=\"100 100\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_hex}</palette></flame>"
        );
        let mut pdoc = FlameDocument::open(&flame_xml).unwrap();
        prop_assert!(pdoc.reverse_palette(None).unwrap());
        let rev1 = pdoc.palette_rgb(None).unwrap();
        for i in 0..256 {
            prop_assert_eq!(rev1[i], pal[255 - i]);
        }
        prop_assert!(pdoc.reverse_palette(None).unwrap());
        prop_assert_eq!(pdoc.palette_rgb(None).unwrap(), pal);

        prop_assert!(pdoc.invert_palette(None).unwrap());
        let inv1 = pdoc.palette_rgb(None).unwrap();
        for i in 0..256 {
            prop_assert_eq!(inv1[i], [255 - pal[i][0], 255 - pal[i][1], 255 - pal[i][2]]);
        }
        prop_assert!(pdoc.invert_palette(None).unwrap());
        prop_assert_eq!(pdoc.palette_rgb(None).unwrap(), pal);

        // Smooth: each output channel must stay within the [min, max] of its 3 circular neighbors,
        // and a constant palette is an exact fixed point.
        prop_assert!(pdoc.smooth_palette(None, 1).unwrap());
        let sm = pdoc.palette_rgb(None).unwrap();
        for i in 0..256 {
            let prev = pal[(i + 255) % 256];
            let cur = pal[i];
            let next = pal[(i + 1) % 256];
            for ch in 0..3 {
                let lo = prev[ch].min(cur[ch]).min(next[ch]);
                let hi = prev[ch].max(cur[ch]).max(next[ch]);
                prop_assert!(
                    (lo..=hi).contains(&sm[i][ch]),
                    "smooth_palette[{i}][{ch}]={} outside neighbor bounds [{lo},{hi}]",
                    sm[i][ch]
                );
            }
        }
        let const_hex = format!("{:02X}{:02X}{:02X}", c0[0], c0[1], c0[2]).repeat(256);
        let const_xml = format!(
            "<flame name=\"C\" size=\"100 100\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{const_hex}</palette></flame>"
        );
        let mut cdoc = FlameDocument::open(&const_xml).unwrap();
        prop_assert!(!cdoc.smooth_palette(None, 1).unwrap());
        prop_assert_eq!(cdoc.palette_rgb(None).unwrap(), [c0; 256]);

        // HSBC: (0,0,0,0) is exact identity (no-op); arbitrary finite HSBC succeeds; NaN fails closed.
        prop_assert!(!pdoc.adjust_palette_hsbc(None, 0.0, 0.0, 0.0, 0.0).unwrap());
        let _ = pdoc.adjust_palette_hsbc(None, hue, sat, bright, contrast).unwrap();
        prop_assert!(pdoc.adjust_palette_hsbc(None, f64::NAN, 0.0, 0.0, 0.0).is_err());

        // gradient_from_stops: exact endpoint colors at 0 and 255, and monotonic ramps between stops.
        let grad = gradient_from_stops(&[
            GradientStop::new(0.0, c0),
            GradientStop::new(mid_pos, c1),
            GradientStop::new(1.0, c2),
        ])
        .unwrap();
        prop_assert_eq!(grad[0], c0);
        prop_assert_eq!(grad[255], c2);
        // Pure monochrome ramp 0..255 must be non-decreasing across every slot.
        let mono = gradient_from_stops(&[
            GradientStop::new(0.0, [0, 0, 0]),
            GradientStop::new(1.0, [255, 255, 255]),
        ])
        .unwrap();
        for i in 1..256 {
            prop_assert!(mono[i][0] >= mono[i - 1][0]);
        }
        prop_assert!(gradient_from_stops(&[GradientStop::new(0.5, c0)]).is_err());

        // 3. Multi-flame pack lossless sibling preservation across edits, moves, dup/delete, and full undo/redo.
        let sibling_a = format!(
            "<flame name=\"SibA\" size=\"100 100\"><xform weight=\"1\" coefs=\"1 0 0 1 0 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">{pal_hex}</palette></flame>"
        );
        let sibling_b = "<flame name=\"SibB\" size=\"100 100\"><xform weight=\"2\" coefs=\"0.5 0 0 0.5 0.2 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">"
            .to_owned()
            + &"123456".repeat(256)
            + "</palette></flame>";
        let sibling_c = "<flame name=\"SibC\" size=\"100 100\"><xform weight=\"3\" coefs=\"0.8 0 0 0.8 -0.2 0\" linear3D=\"1\" /><palette count=\"256\" format=\"RGB\">"
            .to_owned()
            + &"ABCDEF".repeat(256)
            + "</palette></flame>";
        let pack_xml = format!(
            "<?xml version=\"1.0\"?>\n<!-- hdr -->\n<flames>\n  {sibling_a}\n  <!-- sep -->\n  {sibling_b}\n  {sibling_c}\n</flames>\n"
        );
        let mut pack = FlameDocument::open(&pack_xml).unwrap();
        prop_assert!(pack.select_flame(1).unwrap());
        let _ = pack.translate(TransformId::ordinary(0), tx, ty).unwrap();
        let _ = pack.apply_palette_preset(None, PalettePreset::Sunset).unwrap();
        // Siblings 0 and 2 plus comments MUST remain byte-for-byte intact!
        prop_assert!(pack.xml().contains(&sibling_a));
        prop_assert!(pack.xml().contains(&sibling_c));
        prop_assert!(pack.xml().contains("<!-- hdr -->"));
        prop_assert!(pack.xml().contains("<!-- sep -->"));
        // Move + duplicate + delete + undo back to exact original pack bytes.
        let mut expected_names = vec!["SibA".to_owned(), "SibB".to_owned(), "SibC".to_owned()];
        let moved_name = expected_names.remove(move_from);
        expected_names.insert(move_to, moved_name);
        let moved = pack.move_flame(move_from, move_to).unwrap();
        prop_assert_eq!(moved, move_from != move_to);
        let actual_names: Vec<String> = pack
            .pack_flames()
            .iter()
            .map(|f| f.name.clone().unwrap_or_default())
            .collect();
        prop_assert_eq!(&actual_names, &expected_names);
        prop_assert_eq!(pack.pack_flames().len(), 3);
        let expected_active = if move_from == 1 {
            move_to
        } else if move_from < 1 && move_to >= 1 {
            0
        } else if move_from > 1 && move_to <= 1 {
            2
        } else {
            1
        };
        prop_assert_eq!(pack.active_flame_index(), expected_active);
        let dup_idx = pack.duplicate_active_flame().unwrap();
        prop_assert_eq!(pack.pack_flames().len(), 4);
        prop_assert_eq!(pack.active_flame_index(), dup_idx);
        pack.delete_flame(dup_idx).unwrap();
        prop_assert_eq!(pack.pack_flames().len(), 3);
        let after_del_names: Vec<String> = pack
            .pack_flames()
            .iter()
            .map(|f| f.name.clone().unwrap_or_default())
            .collect();
        prop_assert_eq!(&after_del_names, &expected_names);
        let final_xml = pack.xml().to_owned();
        while pack.undo() {}
        prop_assert_eq!(pack.xml(), pack_xml);
        while pack.redo() {}
        prop_assert_eq!(pack.xml(), final_xml);
    }

    #[test]
    fn v4_pr4_pack_extraction_and_quoted_xmlns_properties(
        count in 2usize..=4,
        select_idx in 0usize..4,
        move_from in 0usize..4,
        move_to in 0usize..4,
        tx in -1.5f64..=1.5,
        ty in -1.5f64..=1.5,
        override_child_zero in any::<bool>(),
    ) {
        prop_assume!(tx.abs() > 1e-4 || ty.abs() > 1e-4);
        let pal = "4080C0".repeat(256);
        let mut original_raw = Vec::with_capacity(count);
        let mut entries = String::new();
        for i in 0..count {
            let own_decl = if i == 0 && override_child_zero {
                r#" xmlns:ext="https://example.invalid/own""#
            } else {
                ""
            };
            let entry = format!(
                "<flame name=\"E{i}\"{own_decl} note=\" xmlns:ext='decoy'\" ext:id=\"{i}\" size=\"64 64\" scale=\"20\"><xform weight=\"1\" color=\"0.2\" coefs=\"0.5 0 0 0.5 0 0\" linear3D=\"1\"/><palette count=\"256\" format=\"RGB\">{pal}</palette></flame>"
            );
            entries.push_str("  ");
            entries.push_str(&entry);
            entries.push('\n');
            original_raw.push(entry);
        }
        let xml = format!(
            "<flames xmlns:ext=\"https://example.invalid/outer\">\n{entries}</flames>\n"
        );
        let mut doc = FlameDocument::open(&xml).unwrap();
        prop_assert_eq!(doc.pack_namespaces().len(), 1);
        prop_assert!(doc.pack_flame_xml(count).is_none());
        prop_assert!(doc.pack_flame_raw_xml(count).is_none());

        // Independent model of entry original IDs and which original ID was translated.
        let sel = select_idx % count;
        let _ = doc.select_flame(sel).unwrap();
        let x0 = doc.transforms()[0].id();
        prop_assert!(doc.translate(x0, tx, ty).unwrap());
        let mf = move_from % count;
        let mt = move_to % count;
        let _ = doc.move_flame(mf, mt).unwrap();
        let mut model_ids: Vec<usize> = (0..count).collect();
        let moved_id = model_ids.remove(mf);
        model_ids.insert(mt, moved_id);

        for (slot, &orig_id) in model_ids.iter().enumerate() {
            let extracted = doc.pack_flame_xml(slot).expect("valid pack entry XML");
            let raw = doc.pack_flame_raw_xml(slot).expect("valid pack raw XML");

            // Parse standalone extracted XML and verify independent entry identity, namespaced
            // `ext:id`, namespace URI, and exact expected affine coefficients.
            let reopened = FlameDocument::open(&extracted).expect("extracted entry must parse");
            let exp_name = format!("E{orig_id}");
            prop_assert_eq!(
                reopened.pack_flames()[0].name.as_deref(),
                Some(exp_name.as_str()),
                "slot {} extracted wrong flame entry",
                slot
            );
            let exp_ext_id = format!("ext:id=\"{orig_id}\"");
            prop_assert!(extracted.contains(&exp_ext_id));

            if orig_id == 0 && override_child_zero {
                prop_assert!(extracted.contains("xmlns:ext=\"https://example.invalid/own\""));
                prop_assert!(!extracted.contains("https://example.invalid/outer"));
            } else {
                // Quoted decoy ` xmlns:ext='decoy'` MUST NOT suppress inheriting the real outer xmlns!
                prop_assert!(
                    extracted.contains("xmlns:ext=\"https://example.invalid/outer\""),
                    "slot {slot} (orig {orig_id}) missing inherited outer xmlns: {extracted}"
                );
            }

            let coefs = reopened.transforms()[0].coefs().unwrap();
            if orig_id == sel {
                prop_assert!((coefs[4] - tx).abs() <= 1e-9);
                prop_assert!((coefs[5] - ty).abs() <= 1e-9);
            } else {
                prop_assert_eq!(coefs, [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]);
                // Untouched sibling raw XML must remain byte-for-byte identical to the original fixture!
                prop_assert_eq!(raw, original_raw[orig_id].as_str());
            }
        }
    }
}
