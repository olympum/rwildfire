// SPDX-License-Identifier: GPL-3.0-or-later

#[test]
fn complex_argument_keeps_java_extreme_quadrant_rounding() {
    assert_eq!(
        java_complex_arg(1e30, -1.0).to_bits(),
        0x3ff9_21fb_5444_2d19
    );
    assert_eq!(
        java_complex_arg(-1e30, -1.0).to_bits(),
        0xbff9_21fb_5444_2d19
    );
    assert_eq!(java_complex_arg(1e30, 1.0), std::f64::consts::FRAC_PI_2);
    assert_eq!(
        java_complex_arg(f64::INFINITY, -1.0),
        std::f64::consts::FRAC_PI_2
    );
}

#[test]
fn affine_identity_tolerance_controls_linear_path_but_not_full_translations() {
    let point = [0.25, 0.5, 0.75];
    let affine_planes = |point, planes: [[f64; 6]; 3]| {
        let planes = planes.each_ref();
        AffinePath::new(planes).apply(point, planes)
    };
    let near = [1.0, 0.0, 0.0, 1.0, 5e-9, -5e-9];
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(affine_planes(point, [near, identity, identity]), point);
    let flat = [2.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    assert_eq!(affine_planes(point, [flat, near, near]), [0.5, 0.5, 0.75]);
    assert_eq!(
        affine_planes(point, [near, flat, near]),
        [0.25 + 5e-9 + 5e-9, 1.0 - 5e-9, 0.75 - 5e-9]
    );
}

#[test]
fn extrude_pins_strict_root_face_boundary_signed_zero_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |amount, root_face| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            kind: VariationKind::Extrude { root_face },
            amount,
        }],
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let extrude_draw = |rng: &mut Marsaglia| {
        let r1 = ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
        let r2 = ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
        ((r1 ^ (r2 << 15)) & 0x0fff_ffff) as f64 / 0x0fff_ffff_u32 as f64
    };
    let mut ref_rng = Marsaglia::seeded(741103597);
    let u1 = extrude_draw(&mut ref_rng);
    let mut after_2_rng = Marsaglia::seeded(741103597);
    let _ = extrude_draw(&mut after_2_rng);
    let next_after_2 = after_2_rng.next();
    let u2 = extrude_draw(&mut ref_rng);
    let next_after_4 = ref_rng.next();

    // Strict `<`: root_face == u1 must take the 4-draw `else` branch.
    let mut rng_eq = Marsaglia::seeded(741103597);
    let xform_eq = make_xform(0.5, u1);
    let mut state_eq = VariationState::new(&xform_eq, &mut rng_eq);
    let mut p_eq = Point {
        x: 0.2,
        y: -0.3,
        z: 1.25,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_eq.apply(&xform_eq, &mut rng_eq, &mut state_eq, true);
    assert_eq!(p_eq.z.to_bits(), (0.5 * u2).to_bits());
    assert_eq!(rng_eq.next().to_bits(), next_after_4.to_bits());

    // Strict `<`: root_face == u1.next_up() must take the 2-draw root-face branch and ignore preserve_z.
    let mut rng_gt = Marsaglia::seeded(741103597);
    let xform_gt = make_xform(0.5, u1.next_up());
    let mut state_gt = VariationState::new(&xform_gt, &mut rng_gt);
    let mut p_gt = Point {
        x: 0.2,
        y: -0.3,
        z: 1.25,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_gt.apply(&xform_gt, &mut rng_gt, &mut state_gt, true);
    assert_eq!(p_gt.z.to_bits(), 0.5_f64.to_bits());
    assert_eq!(rng_gt.next().to_bits(), next_after_2.to_bits());

    // Signed zero: Java `pAmount < 0 ? 0 : pAmount` preserves `-0.0` bits, while `-0.45` yields `+0.0`.
    for (amount, expected_bits) in [
        (-0.0_f64, (-0.0_f64).to_bits()),
        (-0.45_f64, 0.0_f64.to_bits()),
    ] {
        let mut rng_sign = Marsaglia::seeded(741103597);
        let xform_sign = make_xform(amount, 2.0);
        let mut state_sign = VariationState::new(&xform_sign, &mut rng_sign);
        let mut p_sign = Point {
            x: 0.2,
            y: -0.3,
            z: 1.25,
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p_sign.apply(&xform_sign, &mut rng_sign, &mut state_sign, true);
        assert_eq!(p_sign.z.to_bits(), expected_bits);
    }
}

#[test]
fn flower_db_pins_fold_radius_stem_clamp_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |variations| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations,
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let run = |variations, input: [f64; 3], preserve_z| {
        let mut rng = Marsaglia::seeded(741103597);
        let xform = make_xform(variations);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z)
    };

    // Exact Java formula check with fold and stem_length == 0 (unclamped) vs != 0 (clamped),
    // and verify preserve_z == true does NOT add amount * az.
    let base = VariationKind::FlowerDb {
        petals: 6.0,
        petal_split: 2.3,
        petal_spread: -6.04,
        stem_thickness: 1.0,
        stem_length: 0.0,
        petal_fold_strength: 0.75,
        petal_fold_radius: 0.1,
    };
    let (x0, y0, z0) = run(
        vec![crate::scene::Variation {
            kind: base,
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    let (x1, y1, z1) = run(
        vec![crate::scene::Variation {
            kind: base,
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        true,
    );
    assert_eq!(
        (x0.to_bits(), y0.to_bits(), z0.to_bits()),
        (x1.to_bits(), y1.to_bits(), z1.to_bits())
    );

    // Exact strict `>` boundary on petal_fold_radius: rnew == radius must not fold.
    let rnew = crate::fast_sqrt::sqrt(x0 * x0 + y0 * y0);
    let (_, _, z_no_fold) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 2.3,
                petal_spread: -6.04,
                stem_thickness: 1.0,
                stem_length: 0.0,
                petal_fold_strength: 0.75,
                petal_fold_radius: rnew,
            },
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    assert!(z0 > z_no_fold);
    let (_, _, z_zero_strength) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 2.3,
                petal_spread: -6.04,
                stem_thickness: 1.0,
                stem_length: 0.0,
                petal_fold_strength: 0.0,
                petal_fold_radius: 0.0,
            },
            amount: 0.26,
        }],
        [0.6, -0.8, 1.25],
        false,
    );
    assert_eq!(z_no_fold.to_bits(), z_zero_strength.to_bits());

    // Stem clamp: when stem_length > 0 and z <= -stem_length, z clamps to -stem_length.
    let (_, _, z_clamped) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 0.0,
                petal_spread: 1.0,
                stem_thickness: 2.0,
                stem_length: 0.5,
                petal_fold_strength: 0.0,
                petal_fold_radius: 1.0,
            },
            amount: 0.1,
        }],
        [0.2, 0.3, 0.0],
        false,
    );
    assert_eq!(z_clamped.to_bits(), (-0.5_f64).to_bits());

    // Attribute order matters because rnew inspects accumulated pVarTP.x/y.
    let make_fdb_fold = || crate::scene::Variation {
        kind: VariationKind::FlowerDb {
            petals: 6.0,
            petal_split: 0.0,
            petal_spread: 1.0,
            stem_thickness: 1.0,
            stem_length: 0.0,
            petal_fold_strength: 1.5,
            petal_fold_radius: 0.2,
        },
        amount: 0.25,
    };
    let make_lin = || crate::scene::Variation {
        kind: VariationKind::Linear3D,
        amount: 1.0,
    };
    let (_, _, z_lin_first) = run(vec![make_lin(), make_fdb_fold()], [0.6, 0.4, 0.0], false);
    let (_, _, z_fdb_first) = run(vec![make_fdb_fold(), make_lin()], [0.6, 0.4, 0.0], false);
    assert_ne!(z_lin_first.to_bits(), z_fdb_first.to_bits());

    // Strict `>` vs `>=` on petal_fold_radius via signed-zero z:
    // Extrude with amount = -0.0 sets z = -0.0; FlowerDb with stem_thickness = 0.0
    // and (2/r - 1) > 0 does (-0.0) - (+0.0) = -0.0; `>=` would then add `+0.0`,
    // flipping `-0.0` to `+0.0`, while strict `>` preserves `-0.0`.
    let make_signed_zero_fold = |petal_fold_radius| {
        vec![
            crate::scene::Variation {
                kind: VariationKind::Extrude { root_face: 2.0 },
                amount: -0.0,
            },
            crate::scene::Variation {
                kind: VariationKind::FlowerDb {
                    petals: 6.0,
                    petal_split: 0.0,
                    petal_spread: 1.0,
                    stem_thickness: 0.0,
                    stem_length: 0.0,
                    petal_fold_strength: 0.75,
                    petal_fold_radius,
                },
                amount: 0.26,
            },
        ]
    };
    let (xf, yf, zf) = run(make_signed_zero_fold(0.0), [0.6, -0.8, 0.0], false);
    let exact_rnew = crate::fast_sqrt::sqrt(xf * xf + yf * yf);
    assert_ne!(zf.to_bits(), (-0.0_f64).to_bits());
    let (_, _, z_strict_gt) = run(make_signed_zero_fold(exact_rnew), [0.6, -0.8, 0.0], false);
    assert_eq!(z_strict_gt.to_bits(), (-0.0_f64).to_bits());

    // Singular stem cases: r = +0.0 -> -inf, r = -0.0 -> +inf, zero thickness -> NaN,
    // and negative stem_length clamping up to -stem_length > 0.
    let singular_var = |amount, stem_thickness, stem_length| {
        vec![crate::scene::Variation {
            kind: VariationKind::FlowerDb {
                petals: 6.0,
                petal_split: 0.0,
                petal_spread: 1.0,
                stem_thickness,
                stem_length,
                petal_fold_strength: 0.0,
                petal_fold_radius: 1.0,
            },
            amount,
        }]
    };
    let (_, _, z_pos_zero) = run(singular_var(0.0, 1.0, 0.0), [0.5, 0.5, 0.0], false);
    assert_eq!(z_pos_zero, f64::NEG_INFINITY);
    let (_, _, z_neg_zero) = run(singular_var(-0.0, 1.0, 0.0), [0.5, 0.5, 0.0], false);
    assert_eq!(z_neg_zero, f64::INFINITY);
    let (_, _, z_nan) = run(singular_var(0.0, 0.0, 0.0), [0.5, 0.5, 0.0], false);
    assert!(z_nan.is_nan());
    let (_, _, z_neg_stem) = run(singular_var(0.1, 2.0, -0.5), [0.2, 0.3, 0.0], false);
    assert_eq!(z_neg_stem.to_bits(), 0.5_f64.to_bits());
}

#[test]
fn glynn_sim2_pins_radius_threshold_rng_draws_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_kind = |radius: f64, thickness: f64, contrast: f64, pow: f64, phi1: f64, phi2: f64| {
        let phi10 = std::f64::consts::PI * phi1 / 180.0;
        let phi20 = std::f64::consts::PI * phi2 / 180.0;
        VariationKind::GlynnSim2 {
            radius,
            thickness,
            contrast,
            phi10,
            gamma: thickness * (2.0 * radius + thickness) / (radius + thickness),
            delta: phi20 - phi10,
            abs_pow: pow.abs(),
        }
    };
    let make_xform = |amount, kind| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { kind, amount }],
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let run = |seed, amount, kind, input: [f64; 3], preserve_z| {
        let mut rng = Marsaglia::seeded(seed);
        let xform = make_xform(amount, kind);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, rng.next())
    };

    // Strict `<`: r == radius (1.0) takes the 1-draw `else` branch, not the 2-draw `circle` branch.
    let mut r1 = Marsaglia::seeded(741103597);
    let draw0 = r1.next();
    let after_1 = r1.next();
    let after_2 = r1.next();

    let kind = make_kind(1.0, 0.1, 0.5, -1.5, 86.28, 150.0);
    let (x_eq, y_eq, z_eq, next_eq) = run(741103597, 0.75, kind, [1.0, 0.0, 1.25], true);
    assert_eq!(next_eq.to_bits(), after_1.to_bits());
    assert_eq!(z_eq.to_bits(), (0.75_f64 * 1.25).to_bits());
    assert_eq!(x_eq.to_bits(), 0.75_f64.to_bits());
    assert_eq!(y_eq.to_bits(), 0.0_f64.to_bits());

    // Inside radius (r < 1.0): consumes 2 draws (first for radius, second for angle) and ignores preserve_z when false.
    let (x_in, y_in, z_in, next_in) = run(741103597, 0.75, kind, [0.5, 0.0, 1.25], false);
    assert_eq!(next_in.to_bits(), after_2.to_bits());
    assert_eq!(z_in.to_bits(), 0.0_f64.to_bits());
    let gamma = 0.1_f64 * (2.0 * 1.0 + 0.1) / (1.0 + 0.1);
    let phi10 = std::f64::consts::PI * 86.28 / 180.0;
    let phi20 = std::f64::consts::PI * 150.0 / 180.0;
    let rc_expected = 1.0 + 0.1 - gamma * draw0;
    let phi_expected = phi10 + (phi20 - phi10) * after_1;
    assert_eq!(
        x_in.to_bits(),
        (0.75 * (rc_expected * crate::fast_sin::cos(phi_expected))).to_bits()
    );
    assert_eq!(
        y_in.to_bits(),
        (0.75 * (rc_expected * crate::fast_sin::sin(phi_expected))).to_bits()
    );

    // Negative radius with pow=2.0 (exact alpha*alpha = 0.25) vs non-integer pow=1.5 (NaN threshold -> else branch).
    let (x_neg_even, _, _, _) = run(
        741103597,
        1.0,
        make_kind(-1.0, 0.1, 0.5, 2.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    // draw0 (~0.7516) > 0.5 * (-0.5)^2 (0.125) -> keeps x = 2.0.
    assert_eq!(x_neg_even.to_bits(), 2.0_f64.to_bits());
    let (x_neg_nan, _, _, _) = run(
        741103597,
        1.0,
        make_kind(-1.0, 0.1, 0.5, 1.5, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    // (-0.5)^1.5 is NaN -> `draw0 > NaN` is false -> alpha^2 * x = 0.25 * 2.0 = 0.5.
    assert_eq!(x_neg_nan.to_bits(), 0.5_f64.to_bits());

    // Outside radius (r = 2.0, alpha = 0.5, abs_pow = 0.0 -> pow = 1.0):
    // strict `>` boundary: contrast == draw0 takes the `else` (alpha^2) branch,
    // while contrast == draw0.next_down() takes the identity branch.
    let (x_le, _, _, _) = run(
        741103597,
        1.0,
        make_kind(1.0, 0.1, draw0, 0.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    let (x_gt, _, _, _) = run(
        741103597,
        1.0,
        make_kind(1.0, 0.1, draw0.next_down(), 0.0, 110.0, 150.0),
        [2.0, 0.0, 0.0],
        false,
    );
    assert_eq!(x_le.to_bits(), 0.5_f64.to_bits());
    assert_eq!(x_gt.to_bits(), 2.0_f64.to_bits());
}

#[test]
fn lazy_jess_pins_n2_polygon_corner_flip_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_kind = |n: i32, spin: f64, space: f64, corner: i32| {
        let n = n.max(2);
        let vertex =
            std::f64::consts::PI * f64::from(n.wrapping_sub(2)) / f64::from(2i32.wrapping_mul(n));
        let sin_vertex = crate::fast_sin::sin(vertex);
        let pie_slice = std::f64::consts::TAU / f64::from(n);
        let half_slice = pie_slice / 2.0;
        let corner_rotation = f64::from(corner.wrapping_sub(1)) * pie_slice;
        VariationKind::LazyJess {
            n,
            spin,
            space,
            vertex,
            sin_vertex,
            pie_slice,
            half_slice,
            corner_rotation,
        }
    };
    let run = |amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z)
    };

    // n == 2 strict `<` boundary: |x| == amount takes the outer space branch; preserve_z adds amount * az.
    let k2 = make_kind(2, std::f64::consts::FRAC_PI_2, 0.5, 3);
    let (xo, yo, zo) = run(1.0, k2, [1.0, 0.0, 1.5], true);
    assert_eq!(xo.to_bits(), 1.5_f64.to_bits());
    assert_eq!(yo.to_bits(), 0.0_f64.to_bits());
    assert_eq!(zo.to_bits(), 1.5_f64.to_bits());

    // n == 2 corner flip: input inside |x| < 1.0 (0.1, 2.0) rotated by pi/2 gives x = -2.0 (|x| >= 1.0),
    // triggering the corner flip (note y -= amount * modulus * sina).
    let (xc, yc, zc) = run(1.0, k2, [0.1, 2.0, 1.5], false);
    assert_eq!(zc.to_bits(), 0.0_f64.to_bits());
    // With spin = pi/2, corner = 3 -> corner_rotation = 2*pi, rotated point flips into corner branch.
    let modulus = crate::fast_sqrt::sqrt(0.1_f64 * 0.1 + 2.0 * 2.0);
    let t1 = crate::fast_atan::atan2(2.0, 0.1) + std::f64::consts::FRAC_PI_2;
    let rx = modulus * crate::fast_sin::cos(t1);
    let ry = modulus * crate::fast_sin::sin(t1);
    let t2 = crate::fast_atan::atan2(ry, rx) - std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU;
    assert_eq!(xc.to_bits(), (modulus * crate::fast_sin::cos(t2)).to_bits());
    assert_eq!(
        yc.to_bits(),
        (-(modulus * crate::fast_sin::sin(t2))).to_bits()
    );

    // n == 4 polygon path: inside, corner flip at (0.75, 0.75) pinning recomputed modulus
    // and second amount multiply, and outer space branch at (3.0, 0.0).
    let k4 = make_kind(4, std::f64::consts::FRAC_PI_4, 0.25, 2);
    let (x4_in, y4_in, z4_in) = run(0.8, k4, [0.1, 0.2, 2.0], true);
    assert_eq!(z4_in.to_bits(), (0.8_f64 * 2.0).to_bits());
    let m_in = crate::fast_sqrt::sqrt(0.1_f64 * 0.1 + 0.2 * 0.2);
    let t_in =
        crate::fast_atan::atan2(0.2, 0.1) + std::f64::consts::FRAC_PI_4 + std::f64::consts::TAU;
    assert_eq!(
        x4_in.to_bits(),
        (0.8 * m_in * crate::fast_sin::cos(t_in)).to_bits()
    );
    assert_eq!(
        y4_in.to_bits(),
        (0.8 * m_in * crate::fast_sin::sin(t_in)).to_bits()
    );

    let (x4_flip, y4_flip, _) = run(0.8, k4, [0.75, 0.75, 0.0], false);
    let m0 = crate::fast_sqrt::sqrt(0.75_f64 * 0.75 + 0.75 * 0.75);
    let t0 =
        crate::fast_atan::atan2(0.75, 0.75) + std::f64::consts::FRAC_PI_4 + std::f64::consts::TAU;
    let rx = 0.8 * m0 * crate::fast_sin::cos(t0);
    let ry = 0.8 * m0 * crate::fast_sin::sin(t0);
    let m1 = crate::fast_sqrt::sqrt(rx * rx + ry * ry);
    let t1 = crate::fast_atan::atan2(ry, rx) - std::f64::consts::FRAC_PI_4
        + std::f64::consts::FRAC_PI_2
        + std::f64::consts::TAU;
    assert_eq!(
        x4_flip.to_bits(),
        (0.8 * m1 * crate::fast_sin::cos(t1)).to_bits()
    );
    assert_eq!(
        y4_flip.to_bits(),
        (-(0.8 * m1 * crate::fast_sin::sin(t1))).to_bits()
    );

    let (x4_out, y4_out, _) = run(0.8, k4, [3.0, 0.0, 0.0], false);
    let expected_out: f64 = 0.8 * (1.0 + 0.25 / 3.0) * 3.0;
    assert_eq!(x4_out.to_bits(), expected_out.to_bits());
    assert_eq!(y4_out.to_bits(), 0.0_f64.to_bits());
}

#[test]
fn fract_julia_pins_iterate_clip_z_fill_direct_color_and_powers() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_base = || crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Julia {
            power: 2,
            xseed: 0.35,
            yseed: 0.09,
        },
        max_iter: 100,
        xmin: -1.0,
        xmax: 1.0,
        ymin: -1.2,
        ymax: 1.2,
        direct_color: 1,
        scalez: 1.0,
        clip_iter_min: 4,
        clip_iter_max: -5,
        max_clip_iter: 3,
        scale: 3.8,
        offsetx: 0.0,
        offsety: 0.0,
        offsetz: 0.0,
        z_fill: 0.0,
        z_logscale: 0,
        color_only: 0,
    };
    let run = |seed, amount, fj, input: [f64; 3], start_color, preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::EscapeFract(fj),
                amount,
            }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: start_color,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden, rng.next())
    };

    // color_only = 1 with point (3.0, 0.0): bails out on first nextIteration() (xs=9 >= 4),
    // so Java `while ((currIter++ < pMaxIter) && !bailout())` returns currIter = 2.
    let mut fj = make_base();
    fj.color_only = 1;
    fj.clip_iter_min = 0;
    fj.clip_iter_max = 0;
    fj.max_iter = 10;
    let (x0, y0, z0, c0, hidden0, _) = run(741103597, 1.0, fj, [3.0, 0.0, 5.0], 0.1, true);
    assert!(!hidden0);
    assert_eq!(x0.to_bits(), 0.0_f64.to_bits());
    assert_eq!(y0.to_bits(), 0.0_f64.to_bits());
    let expected_z: f64 = 3.8 * 1.0 * (1.0 / 10.0 * (2.0 / 10.0));
    assert_eq!(z0.to_bits(), expected_z.to_bits()); // also proves preserve_z is ignored!
    assert_eq!(c0.to_bits(), (0.1_f64 + 2.0 / 10.0).to_bits());

    // Clip hides point when iterCount <= clip_iter_min or iterCount >= max_iter + clip_iter_max.
    fj.clip_iter_min = 2;
    let (_, _, _, _, hidden_clip, _) = run(741103597, 1.0, fj, [3.0, 0.0, 0.0], 0.1, false);
    assert!(hidden_clip);
    fj.clip_iter_min = 0;
    fj.clip_iter_max = -8; // max_iter(10) + (-8) == 2 == iterCount -> inclusive upper clip hides!
    let (_, _, _, _, hidden_upper, _) = run(741103597, 1.0, fj, [3.0, 0.0, 0.0], 0.1, false);
    assert!(hidden_upper);

    // Direct color wrap (> 1.0 subtracts 1.0) and strict `z_fill > 1e-8` boundary:
    // z_fill == 1e-8 consumes 0 RNG draws; z_fill == 1e-8.next_up() consumes 1 draw; z_fill == 1.0 consumes 2 draws.
    let mut r_ref = Marsaglia::seeded(741103597);
    let draw0 = r_ref.next();
    let u_interp = r_ref.next();
    let after_2 = r_ref.next();

    let mut fj_eps = make_base();
    fj_eps.color_only = 1;
    fj_eps.clip_iter_min = 0;
    fj_eps.clip_iter_max = 0;
    fj_eps.max_iter = 10;
    fj_eps.z_fill = 1.0e-8;
    let (_, _, _, _, _, next_eps) = run(741103597, 1.0, fj_eps, [3.0, 0.0, 0.0], 0.0, false);
    assert_eq!(next_eps.to_bits(), draw0.to_bits());
    fj_eps.z_fill = 1.0e-8_f64.next_up();
    let (_, _, _, _, _, next_above) = run(741103597, 1.0, fj_eps, [3.0, 0.0, 0.0], 0.0, false);
    assert_eq!(next_above.to_bits(), u_interp.to_bits());

    let mut fj_fill = make_base();
    fj_fill.color_only = 1;
    fj_fill.clip_iter_min = 0;
    fj_fill.clip_iter_max = 0;
    fj_fill.max_iter = 10;
    fj_fill.z_fill = 1.0;
    let (_, _, z_fill_out, c_wrap, hidden_fill, next_rng) =
        run(741103597, 1.0, fj_fill, [3.0, 0.0, 0.0], 0.9, false);
    assert!(!hidden_fill);
    assert_eq!(next_rng.to_bits(), after_2.to_bits());
    assert_eq!(c_wrap.to_bits(), ((0.9_f64 + 0.2) - 1.0).to_bits());
    let z_cur = 3.8 * (0.1 * 0.2);
    let z_prev = 3.8 * (0.1 * 0.1);
    assert_eq!(
        z_fill_out.to_bits(),
        ((z_prev - z_cur) * u_interp + z_cur).to_bits()
    );

    // Powers 2..=6 at (-0.9, 0.5) with default seeds (0.35, 0.09) and max_iter=50:
    // five distinct Java escape counts (6, 5, 7, 4, 51 — where 51 pins max_iter+1 non-escape).
    for (power, expected_iters) in [(2, 6), (3, 5), (4, 7), (5, 4), (6, 51)] {
        let mut fjp = make_base();
        fjp.color_only = 1;
        fjp.clip_iter_min = 0;
        fjp.clip_iter_max = 0;
        fjp.max_iter = 50;
        fjp.kind = crate::scene::EscapeFractKind::Julia {
            power,
            xseed: 0.35,
            yseed: 0.09,
        };
        let (_, _, zp, cp, hp, _) = run(741103597, 1.0, fjp, [-0.9, 0.5, 0.0], 0.0, false);
        assert!(!hp);
        let ratio = f64::from(expected_iters) / 50.0;
        let expected_color = if ratio > 1.0 {
            (ratio - 1.0).clamp(0.0, 1.0)
        } else {
            ratio.clamp(0.0, 1.0)
        };
        assert_eq!(cp.to_bits(), expected_color.to_bits(), "power={power}");
        assert_eq!(
            zp.to_bits(),
            (3.8 * (0.1 * ratio)).to_bits(),
            "power={power}"
        );
    }
}

#[test]
fn fract_dragon_pins_iterate_z_logscale_clip_and_direct_color() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_base = || crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Dragon {
            xseed: 1.4,
            yseed: 0.85,
        },
        max_iter: 100,
        xmin: -0.25,
        xmax: 1.2,
        ymin: -0.75,
        ymax: 0.75,
        direct_color: 1,
        scalez: 1.0,
        clip_iter_min: 0,
        clip_iter_max: 0,
        max_clip_iter: 3,
        scale: 5.0,
        offsetx: -0.5,
        offsety: 0.0,
        offsetz: 0.0,
        z_fill: 0.0,
        z_logscale: 1,
        color_only: 1,
    };
    let run = |seed, amount, fd, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::EscapeFract(fd),
                amount,
            }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden)
    };

    // Independent Java 9.20 reference vector: (0.5, 0.5) with default dragon seeds (1.4, 0.85)
    // and max_iter=100 escapes at currIter=61; verify exact z_logscale=1 (Temurin 8u512 Z bits
    // 0x3fb3daf3e6123db8), direct_color, and preserve_z independence.
    let expected_iters = 61i32;
    let mut fd = make_base();
    let (_, _, z_log, c_log, hidden) = run(741103597, 0.75, fd, [0.5, 0.5, 4.0], true);
    assert!(!hidden);
    let expected_z_log =
        5.0 * 0.75 * (1.0 / 10.0 * crate::java_log::log10(1.0 + f64::from(expected_iters) / 100.0));
    assert_eq!(z_log.to_bits(), expected_z_log.to_bits());
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(z_log.to_bits(), 0x3fb3_daf3_e612_3db8_u64);
    assert_eq!(
        c_log.to_bits(),
        (f64::from(expected_iters) / 100.0).to_bits()
    );

    // z_fill == 1.0 with z_logscale == 1 interpolates between log10(1 + iter/max) and log10(1 + (iter-1)/max).
    let mut r_ref = Marsaglia::seeded(741103597);
    let _draw0 = r_ref.next();
    let u_interp = r_ref.next();
    fd.z_fill = 1.0;
    let (_, _, z_log_fill, _, _) = run(741103597, 0.75, fd, [0.5, 0.5, 0.0], false);
    let prev_z_log = 5.0
        * 0.75
        * (1.0 / 10.0 * crate::java_log::log10(1.0 + f64::from(expected_iters - 1) / 100.0));
    assert_eq!(
        z_log_fill.to_bits(),
        ((prev_z_log - expected_z_log) * u_interp + expected_z_log).to_bits()
    );

    // Non-escaping fixed point (0.0, 0.0) returns max_iter + 1 (11 for max_iter=10) and is clipped by clip_iter_max=-1.
    let mut fd_fixed = make_base();
    fd_fixed.max_iter = 10;
    fd_fixed.z_logscale = 0;
    let (_, _, z_fixed, _, hidden_fixed) = run(741103597, 1.0, fd_fixed, [0.0, 0.0, 0.0], false);
    assert!(!hidden_fixed);
    assert_eq!(
        z_fixed.to_bits(),
        (5.0_f64 * (0.1 * (11.0 / 10.0))).to_bits()
    );
    fd_fixed.clip_iter_max = -1;
    let (_, _, _, _, hidden_clipped) = run(741103597, 1.0, fd_fixed, [0.0, 0.0, 0.0], false);
    assert!(hidden_clipped);
}

#[test]
fn fract_pearls_and_post_curl3d_pin_iterate_singular_origin_and_additive_post() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |variations, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations,
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, p.color, p.hidden)
    };

    let make_pearls = |max_iter, z_logscale| crate::scene::EscapeFract {
        kind: crate::scene::EscapeFractKind::Pearls {
            xseed: 0.0,
            yseed: -0.31,
        },
        max_iter,
        xmin: -2.0,
        xmax: 2.0,
        ymin: -2.0,
        ymax: 2.0,
        direct_color: 1,
        scalez: 5.0,
        clip_iter_min: 0,
        clip_iter_max: 0,
        max_clip_iter: 3,
        scale: 2.45,
        offsetx: 0.0,
        offsety: 0.0,
        offsetz: 0.14,
        z_fill: 0.0,
        z_logscale,
        color_only: 1,
    };

    // Near-origin (0.05, 0.0) jumps via 1/(xs+ys) on iteration 1 and escapes immediately (currIter=3):
    // iter 0 -> nextIteration sets (cx, cy) = (0, 0.31/0.05 - 0.31*0.05) = (0, 6.1845);
    // iter 1 -> xs+ys still 0.0025 < 4 -> nextIteration updates xs=0, ys=6.1845^2 >= 4;
    // iter 2 -> bailout() true -> while increments currIter to 3 and exits.
    let (_, _, z_p, c_p, h_p) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::EscapeFract(make_pearls(100, 1)),
            amount: 0.5,
        }],
        [0.05, 0.0, 2.0],
        true,
    );
    assert!(!h_p);
    assert_eq!(c_p.to_bits(), (3.0_f64 / 100.0).to_bits());
    let expected_z =
        2.45_f64 * 0.5 * (5.0 / 10.0 * crate::java_log::log10(1.0 + 3.0 / 100.0) + 0.14);
    assert_eq!(z_p.to_bits(), expected_z.to_bits());

    // Exact origin (0.0, 0.0) divides by 0 -> NaN -> bailout (NaN >= 4.0) is false -> returns max_iter + 1 (11).
    let (_, _, z_origin, _, h_origin) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::EscapeFract(make_pearls(10, 0)),
            amount: 1.0,
        }],
        [0.0, 0.0, 0.0],
        false,
    );
    assert!(!h_origin);
    assert_eq!(
        z_origin.to_bits(),
        (2.45_f64 * (0.5 * (11.0 / 10.0) + 0.14)).to_bits()
    );

    // Enforced post curl3D (priority 1) adds curl3D(pVarTP) onto pVarTP rather than replacing it
    // or reading pAffineTP.
    let make_lin = || crate::scene::Variation {
        kind: VariationKind::Linear3D,
        amount: 0.5,
    };
    let make_post_curl = || crate::scene::Variation {
        kind: VariationKind::PostCurl3D {
            cx: 0.2,
            cy: -0.3,
            cz: 0.1,
        },
        amount: 0.8,
    };
    let (px, py, pz, _, _) = run(vec![make_lin(), make_post_curl()], [1.0, -2.0, 0.5], false);
    // After Linear3D(0.5): (vx, vy, vz) = (0.5, -1.0, 0.25).
    let (vx, vy, vz) = (0.5_f64, -1.0_f64, 0.25_f64);
    let r2 = vx * vx + vy * vy + vz * vz;
    let c2 = 0.2_f64 * 0.2 + (-0.3) * (-0.3) + 0.1 * 0.1;
    let r = 0.8 / (r2 * c2 + (2.0 * 0.2) * vx - (2.0 * -0.3) * vy + (2.0 * 0.1) * vz + 1.0);
    assert_eq!(px.to_bits(), (vx + r * (vx + 0.2 * r2)).to_bits());
    assert_eq!(py.to_bits(), (vy + r * (vy - (-0.3) * r2)).to_bits());
    assert_eq!(pz.to_bits(), (vz + r * (vz + 0.1 * r2)).to_bits());

    // Post-stage attribute order: post curl3D before flatten zeroes Z, while flatten before post curl3D leaves curl3D's Z.
    let make_flat = || crate::scene::Variation {
        kind: VariationKind::Flatten,
        amount: 1.0,
    };
    let (_, _, z_curl_then_flat, _, _) = run(
        vec![make_lin(), make_post_curl(), make_flat()],
        [1.0, -2.0, 0.5],
        false,
    );
    let (_, _, z_flat_then_curl, _, _) = run(
        vec![make_lin(), make_flat(), make_post_curl()],
        [1.0, -2.0, 0.5],
        false,
    );
    assert_eq!(z_curl_then_flat.to_bits(), 0.0_f64.to_bits());
    assert_ne!(z_flat_then_curl.to_bits(), 0.0_f64.to_bits());
}

#[test]
fn hypertile3d2_poincare3d_ovoid3d_taurus_pin_formulas_rng_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |seed, amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xform, &mut rng, &mut state, preserve_z);
        (p.x, p.y, p.z, rng.next())
    };

    // Hypertile3D2 (p=3, q=7 -> r > 0): consumes exactly 1 RNG draw and ignores preserve_z.
    let mut r_ref = Marsaglia::seeded(741103597);
    let draw0 = r_ref.next();
    let after_1 = r_ref.next();
    let pa = 2.0 * std::f64::consts::PI / 3.0;
    let qa = 2.0 * std::f64::consts::PI / 7.0;
    let r =
        -(crate::fast_sin::cos(pa) - 1.0) / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
    let cx = 1.0 / crate::fast_sqrt::sqrt(1.0 + r);
    let c2 = cx * cx;
    let ht = VariationKind::Hypertile3D2 {
        pa,
        cx,
        c2,
        c2x: 2.0 * cx,
        s2x: 1.0 + c2,
        s2y: 1.0 - c2,
        s2z: 1.0 - c2,
    };
    let (hx0, hy0, hz0, hnext0) = run(741103597, 0.8, ht, [0.4, -0.5, 0.7], false);
    let (hx1, hy1, hz1, _) = run(741103597, 0.8, ht, [0.4, -0.5, 0.7], true);
    assert_eq!(
        (hx0.to_bits(), hy0.to_bits(), hz0.to_bits()),
        (hx1.to_bits(), hy1.to_bits(), hz1.to_bits())
    );
    assert_eq!(hnext0.to_bits(), after_1.to_bits());
    let rint = ((draw0 * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
    let a = f64::from(rint) * pa;
    let r2 = 0.4_f64 * 0.4 + (-0.5) * (-0.5) + 0.7 * 0.7;
    let vr = 0.8 / (c2 * r2 + (2.0 * cx) * 0.4 + 1.0);
    let lx = 0.4 * (1.0 + c2) - cx * (-r2 - 1.0);
    let ly = -0.5 * (1.0 - c2);
    assert_eq!(
        hx0.to_bits(),
        (vr * (lx * crate::fast_sin::cos(a) + ly * crate::fast_sin::sin(a))).to_bits()
    );
    assert_eq!(
        hy0.to_bits(),
        (vr * (ly * crate::fast_sin::cos(a) - lx * crate::fast_sin::sin(a))).to_bits()
    );
    assert_eq!(hz0.to_bits(), (vr * (0.7 * (1.0 - c2))).to_bits());

    // Poincare3D: nonzero (r, a, b) with 0 RNG draws and preserve_z ignored.
    let ah = 0.3 * std::f64::consts::FRAC_PI_2;
    let bh = -0.4 * std::f64::consts::FRAC_PI_2;
    let pcx = -0.25 * crate::fast_sin::cos(ah) * crate::fast_sin::cos(bh);
    let pcy = 0.25 * crate::fast_sin::sin(ah) * crate::fast_sin::cos(bh);
    let pcz = -0.25 * crate::fast_sin::sin(bh);
    let pc2 = pcx * pcx + pcy * pcy + pcz * pcz;
    let p3d = VariationKind::Poincare3D {
        cx: pcx,
        cy: pcy,
        cz: pcz,
        c2: pc2,
        c2x: 2.0 * pcx,
        c2y: 2.0 * pcy,
        c2z: 2.0 * pcz,
        s2x: pcx * pcx - pcy * pcy - pcz * pcz + 1.0,
        s2y: pcy * pcy - pcx * pcx - pcz * pcz + 1.0,
        s2z: pcz * pcz - pcy * pcy - pcx * pcx + 1.0,
    };
    let (px0, py0, pz0, pnext) = run(741103597, 0.6, p3d, [0.4, -0.5, 0.7], false);
    let (px1, py1, pz1, _) = run(741103597, 0.6, p3d, [0.4, -0.5, 0.7], true);
    assert_eq!(pnext.to_bits(), draw0.to_bits());
    assert_eq!(
        (px0.to_bits(), py0.to_bits(), pz0.to_bits()),
        (px1.to_bits(), py1.to_bits(), pz1.to_bits())
    );
    let d = 0.6 / (pc2 * r2 - 2.0 * pcx * 0.4 - 2.0 * pcy * (-0.5) - 2.0 * pcz * 0.7 + 1.0);
    assert_eq!(
        pz0.to_bits(),
        (d * (0.7 * (pcz * pcz - pcy * pcy - pcx * pcx + 1.0)
            + pcz * (2.0 * pcy * (-0.5) + 2.0 * pcx * 0.4 - r2 - 1.0)))
            .to_bits()
    );

    // Ovoid3D: SMALL_EPSILON (1e-300) keeps exact origin finite (0, 0, 0), and scales nonzero point.
    let ov = VariationKind::Ovoid3D {
        x: 0.5,
        y: 1.25,
        z: -0.75,
    };
    let (ox0, oy0, oz0, _) = run(741103597, 1.0, ov, [0.0, 0.0, 0.0], true);
    assert_eq!(
        (ox0.to_bits(), oy0.to_bits(), oz0.to_bits()),
        (0.0_f64.to_bits(), 0.0_f64.to_bits(), 0.0_f64.to_bits())
    );
    let (ox, oy, oz, _) = run(741103597, -0.4, ov, [1.0, 2.0, 2.0], true);
    let r_ov = -0.4_f64 / (9.0 + 1.0e-300);
    assert_eq!(ox.to_bits(), (1.0 * r_ov * 0.5).to_bits());
    assert_eq!(oy.to_bits(), (2.0 * r_ov * 1.25).to_bits());
    assert_eq!(oz.to_bits(), (2.0 * r_ov * -0.75).to_bits());

    // Taurus: z += amount * (sor * cy) + ((1.0 - sor) * ay) — amount does NOT multiply (1.0 - sor) * ay.
    let tau = VariationKind::Taurus {
        r: 3.0,
        n: 5.0,
        inv: 1.5,
        sor: 0.4,
    };
    let (tx0, ty0, tz0, _) = run(741103597, 0.25, tau, [0.6, -0.8, 1.5], false);
    let (tx1, ty1, tz1, _) = run(741103597, 0.25, tau, [0.6, -0.8, 1.5], true);
    assert_eq!(
        (tx0.to_bits(), ty0.to_bits(), tz0.to_bits()),
        (tx1.to_bits(), ty1.to_bits(), tz1.to_bits())
    );
    let ir = (1.5 * 3.0) + ((1.0 - 1.5) * (3.0 * crate::fast_sin::cos(5.0 * 0.6)));
    assert_eq!(
        tx0.to_bits(),
        (0.25 * (crate::fast_sin::cos(0.6) * (ir + crate::fast_sin::sin(-0.8)))).to_bits()
    );
    assert_eq!(
        ty0.to_bits(),
        (0.25 * (crate::fast_sin::sin(0.6) * (ir + crate::fast_sin::sin(-0.8)))).to_bits()
    );
    assert_eq!(
        tz0.to_bits(),
        (0.25 * (0.4 * crate::fast_sin::cos(-0.8)) + ((1.0 - 0.4) * -0.8)).to_bits()
    );
}

#[test]
fn bubble_t3d_pins_stripes_holes_blur_exponent_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |amount, kind, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut point = Point {
            hidden: false,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        point.apply(&xform, &mut rng, &mut state, preserve_z);
        (point.x, point.y, point.z, rng.next())
    };
    let mut reference_rng = Marsaglia::seeded(741103597);
    let expected_rng_next = reference_rng.next();

    // Case 1: plain bubbleT3D (no stripes, no hole, exponent_z=1.0), pure 3D (preserve_z ignored), 0 RNG draws.
    let plain = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: std::f64::consts::PI,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: 0.0,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: false,
        s: 0.0,
        c: 0.0,
    };
    let (px0, py0, pz0, prng) = run(0.75, plain, [0.8, -0.6, 2.5], false);
    let (px1, py1, pz1, _) = run(0.75, plain, [0.8, -0.6, 2.5], true);
    assert_eq!(prng.to_bits(), expected_rng_next.to_bits());
    assert_eq!(
        (px0.to_bits(), py0.to_bits(), pz0.to_bits()),
        (px1.to_bits(), py1.to_bits(), pz1.to_bits())
    );
    let rad: f64 = (0.8_f64 * 0.8 + (-0.6_f64) * (-0.6)) / 4.0 + 1.0; // 1.25
    assert_eq!(px0.to_bits(), (0.75_f64 * (0.8 / rad)).to_bits());
    assert_eq!(py0.to_bits(), (0.75_f64 * (-0.6 / rad)).to_bits());
    assert_eq!(pz0.to_bits(), (0.75_f64 * (2.0 / rad - 1.0)).to_bits());

    // Case 2: exponent_z > 2.0 takes the atan2(sqr(x^2 + y^2), z) branch with inv_hole=true.
    let angle = (30.0_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let exp3 = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: angle,
        exponent_z: 3.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: std::f64::consts::PI - angle,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: true,
        s: 0.0,
        c: 0.0,
    };
    let (ex, ey, ez, _) = run(1.0, exp3, [0.8, -0.6, 0.0], false);
    assert_eq!(ex.to_bits(), (0.8_f64 / rad).to_bits());
    assert_eq!(ey.to_bits(), (-0.6_f64 / rad).to_bits());
    assert_eq!(
        ez.to_bits(),
        (2.0_f64 / crate::fast_pow::pow(rad, 3.0) - 1.0).to_bits()
    );

    // Case 3: stripes with modus_blur=0 zeros out masked stripe points.
    let ang_strip = std::f64::consts::PI / 4.0;
    let masked = VariationKind::BubbleT3D {
        number_of_stripes: 4,
        ratio_of_stripes: 0.5,
        angle_of_hole: std::f64::consts::PI,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: 0.0,
        ang_strip1: 0.5 * ang_strip,
        ang_strip2: 2.0 * ang_strip,
        inv_hole: false,
        s: crate::fast_sin::sin(ang_strip),
        c: crate::fast_sin::cos(ang_strip),
    };
    // atan2(1.0, 0.1) ~= 1.471 rad; modulo 2*pi/4 = pi/2 ~= 1.5708 -> 1.471 > 0.5*pi/4 -> zeroed.
    let (mx, my, mz, _) = run(1.0, masked, [1.0, 0.1, 0.5], false);
    assert_eq!((mx, my, mz), (0.0, 0.0, 0.0));

    // Case 4: exponent_z=2 uses exact FastMath.pow(rad, 2) == rad * rad, keeping the point unmasked
    // right on the hole boundary (independent Java 9.20 reference vector).
    let hole_rad =
        std::f64::consts::PI - (93.8570124176146_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let exp2_boundary = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: hole_rad,
        exponent_z: 2.0,
        symmetry_z: 0,
        modus_blur: 0,
        ang_hole_comp: std::f64::consts::PI - hole_rad,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: false,
        s: 0.0,
        c: 0.0,
    };
    let (bx, by, bz, _) = run(1.0, exp2_boundary, [0.0, 0.8, 0.0], false);
    assert_eq!(bx.to_bits(), 0.0_f64.to_bits());
    assert_eq!(by.to_bits(), 0.689655172413793_f64.to_bits());
    assert_eq!(bz.to_bits(), 0.48632580261593295_f64.to_bits());

    // Case 5: inv_hole with modus_blur=1 at (0, 20) enters inverse-hole blur on a nonzero point.
    let inv_angle = (25.0_f64 / 360.0 * std::f64::consts::TAU) / 2.0;
    let inv_blur = VariationKind::BubbleT3D {
        number_of_stripes: 0,
        ratio_of_stripes: 1.0,
        angle_of_hole: inv_angle,
        exponent_z: 1.0,
        symmetry_z: 0,
        modus_blur: 1,
        ang_hole_comp: std::f64::consts::PI - inv_angle,
        ang_strip1: 0.0,
        ang_strip2: 0.0,
        inv_hole: true,
        s: 0.0,
        c: 0.0,
    };
    let (ix, iy, iz, _) = run(1.0, inv_blur, [0.0, 20.0, 0.0], false);
    assert!(ix == 0.0 && iy.is_finite() && iy != 0.0 && iz.is_finite() && iz != 0.0);
}

#[test]
fn brownian_js_pins_canvas_cycling_line_dot_rng_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |kind, amount| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { kind, amount }],
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };

    // Level 1 produces 2 segments; canvas cycles 0 -> 1 -> 0 across successive calls.
    let canvas = BrownianCanvas::new(1, 3.0, 644);
    assert_eq!(canvas.segments.len(), 2);
    assert_eq!(canvas.segments[0][0], 0.0);
    assert_eq!(canvas.segments[0][1], 0.0);
    assert_eq!(canvas.segments[0][2], canvas.segments[1][0]);
    assert_eq!(canvas.segments[0][3], canvas.segments[1][1]);
    assert_eq!(canvas.segments[1][2], 0.0);
    assert_eq!(canvas.segments[1][3], 0.0);

    // Line-only mode with preserve_z toggle: preserve_z adds amount * az (VARTYPE_2D).
    let line_kind = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.03,
        line_threshold: 1.0,
        point_threshold: 1.0,
    };
    let xform = make_xform(line_kind, 0.75);
    let mut rng0 = Marsaglia::seeded(741103597);
    let mut state0 = VariationState::new(&xform, &mut rng0);
    let mut p0 = Point {
        x: 0.2,
        y: -0.3,
        z: 1.5,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p0.apply(&xform, &mut rng0, &mut state0, false);

    let mut rng1 = Marsaglia::seeded(741103597);
    let mut state1 = VariationState::new(&xform, &mut rng1);
    let mut p1 = Point {
        x: 0.2,
        y: -0.3,
        z: 1.5,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p1.apply(&xform, &mut rng1, &mut state1, true);
    assert_eq!(p0.x.to_bits(), p1.x.to_bits());
    assert_eq!(p0.y.to_bits(), p1.y.to_bits());
    assert_eq!(p0.z.to_bits(), 0.0_f64.to_bits());
    assert_eq!(p1.z.to_bits(), (0.75_f64 * 1.5).to_bits());

    // Line-only with thickness != 0 consumes 4 RNG draws (rnd + d + 2 thickness);
    // Point-only with point_thickness == 0 consumes 1 RNG draw (rnd only).
    let mut ref_rng = Marsaglia::seeded(741103597);
    for _ in 0..4 {
        let _ = ref_rng.next();
    }
    assert_eq!(rng0.next().to_bits(), ref_rng.next().to_bits());

    let dot_zero = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.0,
        line_threshold: 0.0,
        point_threshold: 1.0,
    };
    let xform_dot = make_xform(dot_zero, 1.0);
    let mut rng_d = Marsaglia::seeded(741103597);
    let mut state_d = VariationState::new(&xform_dot, &mut rng_d);
    let mut pd = Point {
        x: 0.2,
        y: -0.3,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[0][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[0][1].to_bits());
    let mut ref_d = Marsaglia::seeded(741103597);
    let _ = ref_d.next();
    assert_eq!(rng_d.next().to_bits(), ref_d.next().to_bits());
    // Second call advances to segment 1; third call wraps back to segment 0.
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[1][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[1][1].to_bits());
    pd.apply(&xform_dot, &mut rng_d, &mut state_d, false);
    assert_eq!(pd.x.to_bits(), canvas.segments[0][0].to_bits());
    assert_eq!(pd.y.to_bits(), canvas.segments[0][1].to_bits());

    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for seed = i32::MIN,
    // level = 1, variation = 3.0 across 3 calls (seg 0 -> seg 1 -> wraparound seg 0).
    let min_seed_kind = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: i32::MIN,
        line_thickness: 0.005,
        point_thickness: 0.0,
        line_threshold: 0.0,
        point_threshold: 1.0,
    };
    let xform_min = make_xform(min_seed_kind, 1.0);
    let mut rng_m = Marsaglia::seeded(741103597);
    let mut state_m = VariationState::new(&xform_min, &mut rng_m);
    let mut pm = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    assert_eq!((pm.x.to_bits(), pm.y.to_bits()), (0, 0));
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        (pm.x.to_bits(), pm.y.to_bits()),
        (0xc003_c77d_6d03_ebc2, 0x3f78_4dec_5909_4abe)
    );
    assert!(pm.x != 0.0 && pm.y != 0.0);
    pm.apply(&xform_min, &mut rng_m, &mut state_m, false);
    assert_eq!((pm.x.to_bits(), pm.y.to_bits()), (0, 0));

    // Zero show weights (show_lines = show_points = 0 -> NaN thresholds) output (0, 0)
    // while advancing the canvas and consuming the single selection RNG draw.
    let zero_show = VariationKind::BrownianJs {
        level: 1,
        variation: 3.0,
        seed: 644,
        line_thickness: 0.005,
        point_thickness: 0.03,
        line_threshold: f64::NAN,
        point_threshold: f64::NAN,
    };
    let xform_z = make_xform(zero_show, 1.0);
    let mut rng_z = Marsaglia::seeded(741103597);
    let mut state_z = VariationState::new(&xform_z, &mut rng_z);
    let mut pz = Point {
        x: 0.5,
        y: -0.5,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pz.apply(&xform_z, &mut rng_z, &mut state_z, false);
    assert_eq!((pz.x.to_bits(), pz.y.to_bits()), (0, 0));
    let mut ref_z = Marsaglia::seeded(741103597);
    let _ = ref_z.next();
    assert_eq!(rng_z.next().to_bits(), ref_z.next().to_bits());
}

#[test]
fn obj_mesh_wf_default_cube_pins_scale_offset_rng_and_ignores_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |amount, scale, offset, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                kind: VariationKind::ObjMeshWf { scale, offset },
                amount,
            }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut state = VariationState::new(&xform, &mut rng);
        let mut point = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        point.apply(&xform, &mut rng, &mut state, preserve_z);
        (point.x, point.y, point.z, rng.next())
    };
    let (x0, y0, z0, rng0) = run(
        0.8,
        [1.5, 0.75, 2.0],
        [0.2, -0.3, 0.5],
        [0.4, -0.6, 3.0],
        false,
    );
    let (x1, y1, z1, rng1) = run(
        0.8,
        [1.5, 0.75, 2.0],
        [0.2, -0.3, 0.5],
        [0.4, -0.6, 3.0],
        true,
    );
    assert_eq!(
        (x0.to_bits(), y0.to_bits(), z0.to_bits(), rng0.to_bits()),
        (x1.to_bits(), y1.to_bits(), z1.to_bits(), rng1.to_bits())
    );
    // Independent JWildfire 9.20 reference bits for OBJMeshWFFunc default cube.
    assert_eq!(x0.to_bits(), 0xbfe1_570c_2c32_a8d9);
    assert_eq!(y0.to_bits(), 0x3fd7_0a3d_6666_6667);
    assert_eq!(z0.to_bits(), 0xbff0_00cb_12fd_4fe0);
    let mut ref_rng = Marsaglia::seeded(741103597);
    for _ in 0..3 {
        let _ = ref_rng.next();
    }
    assert_eq!(rng0.to_bits(), ref_rng.next().to_bits());
}

#[test]
fn obj_mesh_primitive_wf_propagates_errors_cancellation_and_selector_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |primitive, subdiv_level, subdiv_smooth_passes| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            amount: 1.0,
            kind: VariationKind::ObjMeshPrimitiveWf {
                primitive,
                scale: [1.0; 3],
                offset: [0.0; 3],
                subdiv_level,
                subdiv_smooth_passes,
                subdiv_smooth_lambda: 0.42,
                subdiv_smooth_mu: -0.45,
            },
        }],
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    // Direct Rust scene initialization propagates mandelbulb and budget errors instead of cube fallback.
    assert!(VariationState::try_new(&make_xform(24, 0, 12), &mut rng, &|| false).is_err());
    assert!(VariationState::try_new(&make_xform(25, 3, 12), &mut rng, &|| false).is_err());
    // Cancellation aborts mesh construction cleanly.
    assert_eq!(
        VariationState::try_new(&make_xform(11, 2, 12), &mut rng, &|| true)
            .err()
            .as_deref(),
        Some("render cancelled")
    );
    // XML selector FTOI boundaries, primitive_reference hex validation, mixed ordinary+final budget,
    // and smoothing work budget.
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let with_prim = |attrs: &str| {
        base.replace(
            "linear3D=\"1\"",
            &format!("linear3D=\"0.35\" obj_mesh_primitive_wf=\"0.65\" {attrs}"),
        )
    };
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"23.5\"")).is_err());
    let drop_xml = with_prim("obj_mesh_primitive_wf_primitive=\"24.5\"");
    assert!(parse_solid(&drop_xml).is_ok());
    let drop_doc = roxmltree::Document::parse(&drop_xml).expect("valid xml");
    let drop_scene = crate::scene::parse_still_root(
        drop_doc.root_element(),
        crate::scene::StillContract::LINUX_CORPUS,
        true,
        |_, _| true,
    )
    .expect("drop");
    assert_eq!(
        drop_scene.layers[0]
            .transforms
            .iter()
            .flat_map(|t| &t.variations)
            .find_map(|v| match v.kind {
                VariationKind::ObjMeshPrimitiveWf { primitive, .. } => Some(primitive),
                _ => None,
            }),
        Some(25)
    );
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"1e20\"")).is_ok());
    assert!(parse_solid(&with_prim("obj_mesh_primitive_wf_primitive=\"-1e20\"")).is_ok());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"F\""
    ))
    .is_err());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"GG\""
    ))
    .is_err());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive_reference=\"0aFF\""
    ))
    .is_ok());
    assert!(parse_solid(&with_prim(
        "obj_mesh_primitive_wf_primitive=\"0\" obj_mesh_primitive_wf_subdiv_level=\"4\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"24\""
    ))
    .is_err());
    let mixed_budget = with_prim(
        "obj_mesh_primitive_wf_primitive=\"0\" obj_mesh_primitive_wf_subdiv_level=\"4\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"0\"",
    )
    .replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"0.0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"25\" obj_mesh_primitive_wf_subdiv_level=\"2\" obj_mesh_primitive_wf_subdiv_smooth_passes=\"0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    assert!(parse_solid(&mixed_budget).is_err());
}

#[test]
fn parplot2d_wf_pins_solid_modes_color_modes_preserve_z_and_error_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let preset = crate::formula::parplot2d_preset(35);
    let formulas = vec![
        crate::formula::CompiledFormula::compile(preset.xformula, "u", "v").unwrap(),
        crate::formula::CompiledFormula::compile(preset.yformula, "u", "v").unwrap(),
        crate::formula::CompiledFormula::compile(preset.zformula, "u", "v").unwrap(),
    ];
    let make_xform = |solid, direct_color, color_mode, bad_idx| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation {
            amount: 0.75,
            kind: VariationKind::ParPlot2dWf {
                x_formula: if bad_idx { 9 } else { 0 },
                y_formula: 1,
                z_formula: 2,
                umin: preset.umin,
                du: preset.umax - preset.umin,
                vmin: preset.vmin,
                dv: preset.vmax - preset.vmin,
                params: preset.params,
                direct_color,
                color_mode,
                solid,
            },
        }],
        weighting_field: None,
        attractor: None,
        plot_formulas: formulas.clone(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    assert!(VariationState::try_new(&make_xform(1, 1, 3, true), &mut rng, &|| false).is_err());

    // solid=1 consumes 2 RNG draws and ignores preserve_z.
    let run_case = |solid, direct_color, color_mode, preserve_z| {
        let xf = make_xform(solid, direct_color, color_mode, false);
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut pt = Point {
            x: 0.4,
            y: 0.6,
            z: 3.0,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut r, &mut st, preserve_z);
        (pt.x, pt.y, pt.z, pt.color, r.next())
    };
    let s1_a = run_case(1, 1, 3, false);
    let s1_b = run_case(1, 1, 3, true);
    assert_eq!(
        (
            s1_a.0.to_bits(),
            s1_a.1.to_bits(),
            s1_a.2.to_bits(),
            s1_a.3.to_bits(),
            s1_a.4.to_bits()
        ),
        (
            s1_b.0.to_bits(),
            s1_b.1.to_bits(),
            s1_b.2.to_bits(),
            s1_b.3.to_bits(),
            s1_b.4.to_bits()
        )
    );
    let mut ref_rng = Marsaglia::seeded(741103597);
    let _ = ref_rng.next();
    let _ = ref_rng.next();
    assert_eq!(s1_a.4.to_bits(), ref_rng.next().to_bits());

    // solid=0 consumes 0 RNG draws and uses affine (x, y) directly.
    let s0_u = run_case(0, 1, 1, false);
    let s0_v = run_case(0, 1, 2, false);
    let s0_uv = run_case(0, 1, 3, false);
    let s0_cm = run_case(0, 1, 0, false);
    let mut ref_zero = Marsaglia::seeded(741103597);
    assert_eq!(s0_u.4.to_bits(), ref_zero.next().to_bits());
    assert!((s0_u.3 - 0.4).abs() < 1e-12);
    assert!((s0_v.3 - 0.6).abs() < 1e-12);
    assert!((s0_uv.3 - 0.24).abs() < 1e-12);
    // CM_COLORMAP with inactive colormap preserves incoming color (clamped to [0, 1]).
    assert_eq!(s0_cm.3.to_bits(), 0.25_f64.to_bits());
    // direct_color <= 0 leaves incoming color untouched, negative solid still draws 2 RNGs.
    let s_neg_nodc = run_case(-1, 0, 1, false);
    assert_eq!(s_neg_nodc.3.to_bits(), 0.25_f64.to_bits());
    assert_eq!(s_neg_nodc.4.to_bits(), s1_a.4.to_bits());
    // Zero-width u/v bounds preserve NaN through color clamp.
    let mut zero_xf = make_xform(0, 1, 1, false);
    if let VariationKind::ParPlot2dWf { ref mut du, .. } = zero_xf.variations[0].kind {
        *du = 0.0;
    }
    let mut r_nan = Marsaglia::seeded(741103597);
    let mut st_nan = VariationState::new(&zero_xf, &mut r_nan);
    let mut pt_nan = Point {
        x: 0.4,
        y: 0.6,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt_nan.apply(&zero_xf, &mut r_nan, &mut st_nan, false);
    assert!(pt_nan.color.is_nan());
    // Non-UTF-8 hex in discarded xformula/preset_id_reference succeeds when preset_id >= 0,
    // reversed bounds swap cleanly, and aggregate scene plot op budget fails closed.
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    let non_utf8_preset = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" parplot2d_wf=\"0.65\" parplot2d_wf_preset_id=\"35\" parplot2d_wf_xformula=\"FF\" parplot2d_wf_preset_id_reference=\"FF\" parplot2d_wf_umin=\"2.0\" parplot2d_wf_umax=\"-2.0\"",
    );
    assert!(parse_solid(&non_utf8_preset).is_ok());
    let heavy_expr = std::iter::repeat_n("sin(u)", 120)
        .collect::<Vec<_>>()
        .join("+");
    let heavy_hex: String = heavy_expr.bytes().map(|b| format!("{b:02X}")).collect();
    let final_heavy = format!(
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"0.0\" parplot2d_wf=\"1\" parplot2d_wf_umin=\"0\" parplot2d_wf_umax=\"1\" parplot2d_wf_vmin=\"0\" parplot2d_wf_vmax=\"1\" parplot2d_wf_xformula=\"{heavy_hex}\" parplot2d_wf_yformula=\"{heavy_hex}\" parplot2d_wf_zformula=\"{heavy_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
    );
    let over_budget = base.replace("</flame>", &(final_heavy.repeat(3) + "</flame>"));
    assert!(parse_solid(&over_budget).is_err());
}

#[test]
fn polarplot3d_and_yplot3d_pin_empty_formula_modes_and_bounds() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |kind, formulas| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations: vec![crate::scene::Variation { amount: 0.8, kind }],
        weighting_field: None,
        attractor: None,
        plot_formulas: formulas,
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let mut rng = Marsaglia::seeded(741103597);
    // Out-of-bounds formula indices propagate errors from VariationState::try_new.
    assert!(VariationState::try_new(
        &make_xform(
            VariationKind::PolarPlot3dWf {
                formula: Some(0),
                tmin: -1.0,
                dt: 2.0,
                umin: -1.0,
                du: 2.0,
                rmin: -2.0,
                dr: 4.0,
                cylindrical: 0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode: 2,
            },
            Vec::new(),
        ),
        &mut rng,
        &|| false,
    )
    .is_err());
    assert!(VariationState::try_new(
        &make_xform(
            VariationKind::YPlot3dWf {
                formula: Some(0),
                xmin: -1.0,
                dx: 2.0,
                ymin: -1.0,
                dy: 2.0,
                zmin: -2.0,
                dz: 4.0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode: 3,
            },
            Vec::new(),
        ),
        &mut rng,
        &|| false,
    )
    .is_err());

    // Empty formula (None) is a pure no-op consuming 0 RNG draws for both variations.
    for kind in [
        VariationKind::PolarPlot3dWf {
            formula: None,
            tmin: -1.0,
            dt: 2.0,
            umin: -1.0,
            du: 2.0,
            rmin: -2.0,
            dr: 4.0,
            cylindrical: 0,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 2,
        },
        VariationKind::YPlot3dWf {
            formula: None,
            xmin: -1.0,
            dx: 2.0,
            ymin: -1.0,
            dy: 2.0,
            zmin: -2.0,
            dz: 4.0,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 3,
        },
    ] {
        let xf = make_xform(kind, Vec::new());
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut pt = Point {
            x: 0.4,
            y: 0.6,
            z: 1.2,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut r, &mut st, true);
        let mut ref_r = Marsaglia::seeded(741103597);
        assert_eq!(r.next().to_bits(), ref_r.next().to_bits());
        assert_eq!((pt.x, pt.y, pt.z, pt.color), (0.0, 0.0, 0.0, 0.25));
    }

    // PolarPlot3dWf default color_mode (e.g. 99) leaves color unchanged, whereas YPlot3dWf
    // default color_mode falls back to CM_Z.
    let f_polar = crate::formula::CompiledFormula::compile("1.0", "t", "u").unwrap();
    let xf_polar = make_xform(
        VariationKind::PolarPlot3dWf {
            formula: Some(0),
            tmin: 0.0,
            dt: 2.0,
            umin: 0.0,
            du: 2.0,
            rmin: -2.0,
            dr: 4.0,
            cylindrical: 1,
            params: [0.0; 6],
            direct_color: 1,
            color_mode: 99,
        },
        vec![f_polar],
    );
    let mut r = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(&xf_polar, &mut r);
    let mut pt = Point {
        x: 0.0,
        y: 0.0,
        z: 3.0,
        color: 0.3,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt.apply(&xf_polar, &mut r, &mut st, true);
    assert_eq!(pt.color.to_bits(), 0.3_f64.to_bits());

    // YPlot3dWf unknown color_mode (99) falls back to CM_Z (3).
    let run_yplot_cm = |color_mode| {
        let f = crate::formula::CompiledFormula::compile("x+z", "x", "z").unwrap();
        let xf = make_xform(
            VariationKind::YPlot3dWf {
                formula: Some(0),
                xmin: -1.0,
                dx: 2.0,
                ymin: -1.0,
                dy: 2.0,
                zmin: -2.0,
                dz: 4.0,
                params: [0.0; 6],
                direct_color: 1,
                color_mode,
            },
            vec![f],
        );
        let mut r = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut r);
        let mut p = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.3,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xf, &mut r, &mut st, false);
        p.color.to_bits()
    };
    assert_eq!(run_yplot_cm(99), run_yplot_cm(3));

    // XML reader cases: empty vs whitespace-only formula, nonnegative preset overriding
    // non-UTF-8 formula resource, and missing referenced PolarPlot param without preset.
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid =
        |xml: &str| crate::solid_still::prepare(xml, crate::scene::StillContract::LINUX_CORPUS);
    let polar_empty = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_tmin=\"-1\" polarplot3d_wf_tmax=\"1\" polarplot3d_wf_umin=\"-1\" polarplot3d_wf_umax=\"1\" polarplot3d_wf_cylindrical=\"0\" polarplot3d_wf_formula=\"\"",
    );
    assert!(parse_solid(&polar_empty).is_ok());
    assert!(parse_solid(&polar_empty.replace(
        "polarplot3d_wf_formula=\"\"",
        "polarplot3d_wf_formula=\"20\""
    ))
    .is_err());
    let yplot_empty = base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" yplot3d_wf=\"0.65\" yplot3d_wf_xmin=\"-1\" yplot3d_wf_xmax=\"1\" yplot3d_wf_ymin=\"-1\" yplot3d_wf_ymax=\"1\" yplot3d_wf_formula=\"\"",
    );
    assert!(parse_solid(&yplot_empty).is_ok());
    assert!(parse_solid(
        &yplot_empty.replace("yplot3d_wf_formula=\"\"", "yplot3d_wf_formula=\"20\"")
    )
    .is_err());
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_preset_id=\"6\" polarplot3d_wf_formula=\"FF\"",
    ))
    .is_ok());
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" yplot3d_wf=\"0.65\" yplot3d_wf_preset_id=\"3\" yplot3d_wf_formula=\"FF\"",
    ))
    .is_ok());
    // "param_a+t" in hex = 706172616D5F612B74; missing param_a fails closed without preset_id.
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.35\" polarplot3d_wf=\"0.65\" polarplot3d_wf_tmin=\"-1\" polarplot3d_wf_tmax=\"1\" polarplot3d_wf_umin=\"-1\" polarplot3d_wf_umax=\"1\" polarplot3d_wf_cylindrical=\"0\" polarplot3d_wf_formula=\"706172616D5F612B74\"",
    ))
    .is_err());
}

#[test]
fn waves2b_pins_normal_post_safediv_sgn_and_preserve_z() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run = |variations, input: [f64; 3], preserve_z| {
        let xform = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations,
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xform, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xform, &mut rng, &mut st, preserve_z);
        (pt.x, pt.y, pt.z)
    };
    let w = crate::scene::Waves2B {
        freqx: 1.75,
        freqy: 2.25,
        pwx: 1.3,
        pwy: -0.8,
        six: 2.0 - 0.5,
        scaleinfx: 0.5,
        siy: 0.75 - 1.5,
        scaleinfy: 1.5,
        unity: 1.2,
    };
    // Match independent Java 9.20 reference bits (normal + preserve_z; note Point::apply starts var at 0).
    let (nx, ny, nz) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves2B(w),
            amount: 0.65,
        }],
        [0.4, -0.6, 1.5],
        true,
    );
    assert_eq!((nx + 0.1).to_bits(), 0xbfe235d57d88ba5d, "waves2b normal x");
    assert_eq!((ny - 0.2).to_bits(), 0xbff3092fd26d1af0, "waves2b normal y");
    assert_eq!((nz + 0.3).to_bits(), 0x3ff4666666666667, "waves2b normal z");

    // safediv branch (unity = -0.5 < 1e-10) + sgn(-0.0) == +1.0.
    let w_safe = crate::scene::Waves2B {
        freqx: 1.5,
        freqy: 2.5,
        pwx: 1.0,
        pwy: 1.0,
        six: 1.0,
        scaleinfx: 1.0,
        siy: -0.75,
        scaleinfy: 1.5,
        unity: -0.5,
    };
    let (sx, sy, sz) = run(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves2B(w_safe),
            amount: 0.5,
        }],
        [0.0, -0.0, 2.0],
        true,
    );
    assert_eq!(
        [sx.to_bits(), sy.to_bits(), sz.to_bits()],
        [0xbdd49da7e361ce4c, 0x3df9c511dc3a41e0, 0x3ff0000000000000]
    );

    // Enforced post waves2b (priority 1) snapshots pVarTP before updating x/y/z and respects preserve_z.
    let post_vars = || {
        vec![
            crate::scene::Variation {
                kind: VariationKind::Linear3D,
                amount: 0.5,
            },
            crate::scene::Variation {
                kind: VariationKind::PostWaves2B(w),
                amount: 0.65,
            },
        ]
    };
    let (px0, py0, pz0) = run(post_vars(), [0.8, -1.2, 3.0], false);
    let (px1, py1, pz1) = run(post_vars(), [0.8, -1.2, 3.0], true);
    assert_eq!(
        (px0.to_bits(), py0.to_bits()),
        (px1.to_bits(), py1.to_bits())
    );
    // Linear3D(0.5) turns [0.8, -1.2, 3.0] -> [0.4, -0.6, 1.5]; post waves2b adds (nx, ny, 0.65*1.5).
    assert_eq!(px0.to_bits(), (0.4 + nx).to_bits());
    assert_eq!(py0.to_bits(), (-0.6 + ny).to_bits());
    assert_eq!(pz0.to_bits(), 1.5_f64.to_bits());
    assert_eq!(pz1.to_bits(), (1.5_f64 + 0.65 * 1.5).to_bits());
}

#[test]
fn small_solid_batch_pins_java_reference_bits() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let make_xform = |variations| Transform {
        draw_mode: DrawMode::Normal,
        color_type: ColorType::None,
        weight: 1.0,
        chaos: None,
        color: 0.0,
        symmetry: 0.0,
        affine: identity,
        affine_yz_zx: [identity, identity],
        post: [identity, identity, identity],
        variations,
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    let run_once = |variations, input: [f64; 3], preserve_z| {
        let xform = make_xform(variations);
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xform, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xform, &mut rng, &mut st, preserve_z);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    // 1. spherical3D_wf non-regular exponent + inverted (invert=2 -> subtract).
    assert_eq!(
        run_once(
            vec![crate::scene::Variation {
                kind: VariationKind::Spherical3DWf {
                    invert: true,
                    exponent: 3.5,
                    regular_form: false,
                },
                amount: 0.75,
            }],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0xbfcd9dc11c6b74df, 0x3fd63650d55097a7, 0xbfdd9dc11c6b74df]
    );

    // 2. waves3_wf sin/cos + exp damping + preserve_z (true vs false).
    let w3_var = || {
        vec![crate::scene::Variation {
            kind: VariationKind::Waves3Wf(crate::scene::Waves3Wf {
                scalex: 0.4,
                scaley: -0.3,
                freqx: 2.1,
                freqy: -1.7,
                use_cos_x: false,
                use_cos_y: true,
                damping_x: crate::fast_ejulia::exp(0.35),
                damping_y: crate::fast_ejulia::exp(-0.25),
            }),
            amount: 0.6,
        }]
    };
    let w3_pz1 = run_once(w3_var(), [0.4, -0.6, 0.8], true);
    let w3_pz0 = run_once(w3_var(), [0.4, -0.6, 0.8], false);
    assert_eq!(
        w3_pz1,
        [0x3fe8eaeb50d93800, 0xbfd62b0e42313df9, 0x3fdeb851eb851eb8]
    );
    assert_eq!(w3_pz0, [w3_pz1[0], w3_pz1[1], 0.0_f64.to_bits()]);

    // 3. waves2_3D normal + enforced post (priority 1).
    let w23_bits = run_once(
        vec![crate::scene::Variation {
            kind: VariationKind::Waves23D {
                freq: 3.2,
                scale: 0.85,
            },
            amount: 0.55,
        }],
        [0.4, -0.6, 0.8],
        false,
    );
    assert_eq!(
        w23_bits,
        [0xbfcc1181b05ab950, 0x3fbe2ce2f62c6d08, 0x3fd2bf87f8a2bcf5]
    );
    let post_w23 = run_once(
        vec![
            crate::scene::Variation {
                kind: VariationKind::Linear3D,
                amount: 1.0,
            },
            crate::scene::Variation {
                kind: VariationKind::PostWaves23D {
                    freq: 3.2,
                    scale: 0.85,
                },
                amount: 0.55,
            },
        ],
        [0.4, -0.6, 0.8],
        false,
    );
    assert_eq!(
        post_w23,
        [
            (0.4 + f64::from_bits(w23_bits[0])).to_bits(),
            (-0.6 + f64::from_bits(w23_bits[1])).to_bits(),
            (0.8 + f64::from_bits(w23_bits[2])).to_bits(),
        ]
    );

    // 4. post_curl3D replaces pVarTP with amount-scaled coefficients and -c2y sign.
    assert_eq!(
        run_once(
            vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 1.0,
                },
                crate::scene::Variation {
                    kind: VariationKind::NativePostCurl3D {
                        cx: 0.3,
                        cy: -0.4,
                        cz: 0.5,
                    },
                    amount: 0.7,
                },
            ],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0x3fd892dc9917cb77, 0xbfe1a7b9611a7b96, 0x3fe7060475a91171]
    );

    // 5. pre_blur3D 4 consecutive steps from seed 741103597 (pins the Java & 5 slot mask).
    let pb_xform = make_xform(vec![
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.5,
        },
        crate::scene::Variation {
            kind: VariationKind::Linear3D,
            amount: 1.0,
        },
    ]);
    let mut rng = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(&pb_xform, &mut rng);
    let mut pt = Point {
        x: 0.25,
        y: -0.5,
        z: 0.75,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    for _ in 0..4 {
        pt.apply(&pb_xform, &mut rng, &mut st, false);
    }
    assert_eq!(
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
        [0x3fe7faed6a07a3cd, 0xbfe304735e492075, 0x3fd08b76c6f201d2]
    );

    // 6. ztranslate adds amount to z regardless of preserve_z.
    assert_eq!(
        run_once(
            vec![crate::scene::Variation {
                kind: VariationKind::ZTranslate,
                amount: -1.25,
            }],
            [0.4, -0.6, 0.8],
            false,
        ),
        [0.0_f64.to_bits(), 0.0_f64.to_bits(), (-1.25_f64).to_bits()]
    );

    // 7. Tools.FTOI flag rounding and independent per-instance PreBlur3D buffers.
    let xml = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "")
        .replace(
            "linear3D=\"1\"",
            "spherical3D_wf=\"0.5\" spherical3D_wf_invert=\"-1.6\" spherical3D_wf_exponent=\"2.000000005\" waves3_wf=\"0.5\" waves3_wf_use_cos_x=\"2\" waves3_wf_use_cos_y=\"0.6\" waves3_wf_dampx=\"1e-9\"",
        );
    let doc = roxmltree::Document::parse(&xml).expect("valid xml");
    let parsed = crate::scene::parse_still_root(
        doc.root_element(),
        crate::scene::StillContract::LINUX_CORPUS,
        true,
        |k, _| k.starts_with("sld_"),
    )
    .expect("valid solid small-batch xml");
    let vars = &parsed.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::Spherical3DWf { .. }))
        })
        .expect("transform with spherical3D_wf")
        .variations;
    assert!(matches!(
        vars[0].kind,
        VariationKind::Spherical3DWf {
            invert: true,
            regular_form: true,
            ..
        }
    ));
    assert!(matches!(
        vars[1].kind,
        VariationKind::Waves3Wf(crate::scene::Waves3Wf {
            use_cos_x: false,
            use_cos_y: true,
            damping_x,
            ..
        }) if damping_x == 1.0
    ));
    let two_pb = make_xform(vec![
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.4,
        },
        crate::scene::Variation {
            kind: VariationKind::PreBlur3D,
            amount: 0.3,
        },
        crate::scene::Variation {
            kind: VariationKind::Linear3D,
            amount: 1.0,
        },
    ]);
    let mut rng_two = Marsaglia::seeded(741103597);
    let st_two = VariationState::new(&two_pb, &mut rng_two);
    assert_eq!(st_two.pre_blur3d.len(), 2);
    assert_ne!(st_two.pre_blur3d[0].1.draws, st_two.pre_blur3d[1].1.draws);
}

#[test]
fn subflame_wf_pins_java_bits_nested_color_modes_refuse_and_guards() {
    let hex_encode = |s: &str| -> String {
        let mut out = String::with_capacity(s.len() * 2);
        for b in s.as_bytes() {
            out.push_str(&format!("{b:02X}"));
        }
        out
    };
    let pal = "000000".repeat(256);
    let inner_leaf = format!(
        "<flame name=\"leaf\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" preserve_z=\"1\" oversample=\"1\" filter=\"0.4\" quality=\"1\" background=\"0 0 0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  <xform weight=\"0.6\" color=\"0.2\" symmetry=\"0.3\" opacity=\"0.5\" linear3D=\"0.7\" spherical=\"0.3\" coefs=\"0.8 -0.2 0.2 0.8 0.1 -0.15\" />\n  <xform weight=\"0.4\" color=\"0.8\" symmetry=\"-0.2\" opacity=\"0.0\" linear3D=\"1.0\" coefs=\"0.5 0.0 0.0 0.5 -0.2 0.25\" />\n  <xform weight=\"0.5\" color=\"0.65\" symmetry=\"0.1\" linear3D=\"0.5\" ztranslate=\"0.3\" coefs=\"0.7 0.1 -0.1 0.7 0.15 0.05\" />\n  <finalxform weight=\"0.0\" color=\"0.9\" symmetry=\"0.0\" linear3D=\"0.85\" coefs=\"1 0 0 1 0.05 -0.05\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let inner_leaf_hex = hex_encode(&inner_leaf);
    let inner_nested = format!(
        "<flame name=\"mid\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" preserve_z=\"0\" new_linear=\"1\" oversample=\"1\" filter=\"0.4\" quality=\"1\" background=\"0 0 0\" brightness=\"4\" gamma=\"4\" gamma_threshold=\"0.01\">\n  <xform weight=\"0.7\" color=\"0.3\" symmetry=\"0.2\" subflame_wf=\"1.0\" subflame_wf_scale=\"0.75\" subflame_wf_angle=\"25.0\" subflame_wf_offset_x=\"0.1\" subflame_wf_offset_y=\"-0.2\" subflame_wf_offset_z=\"0.05\" subflame_wf_colorscale_z=\"0.3\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n  <xform weight=\"0.3\" color=\"0.7\" symmetry=\"0.0\" linear3D=\"0.6\" coefs=\"0.6 0.1 -0.1 0.6 0.0 0.1\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let inner_nested_hex = hex_encode(&inner_nested);

    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_"),
        )
    };

    // 1. Pin single-level 5th iteration against Java 9.20 reference bits (including pAmount=2.5 ignored,
    //    scale/angle/offset/colorscale_z, CM_DIRECT, hidden+stochastic skips, and finalxform DIFFUSION default).
    let single_xml = base.replace(
        "linear3D=\"1\"",
        &format!(
            "subflame_wf=\"2.5\" subflame_wf_fx_priority=\"0\" subflame_wf_scale=\"1.35\" subflame_wf_angle=\"37.5\" subflame_wf_offset_x=\"0.25\" subflame_wf_offset_y=\"-0.4\" subflame_wf_offset_z=\"0.15\" subflame_wf_colorscale_z=\"0.6\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_leaf_hex}\""
        ),
    );
    let isolate_subflame = |scene: &mut Scene| {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = scene.layers[0]
            .transforms
            .iter_mut()
            .find(|t| {
                t.variations
                    .iter()
                    .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
            })
            .expect("subflame transform");
        xf.variations
            .retain(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }));
        xf.affine = identity;
        xf.affine_yz_zx = [identity, identity];
        xf.post = [identity, identity, identity];
    };
    let mut single_scene = parse_solid(&single_xml).expect("valid single subflame");
    isolate_subflame(&mut single_scene);
    let xf_single = single_scene.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .expect("subflame transform");
    let mut rng = Marsaglia::seeded(741103597);
    let mut st = VariationState::new(xf_single, &mut rng);
    let mut last_bits = [0u64; 4];
    for _ in 0..5 {
        let mut pt = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(xf_single, &mut rng, &mut st, false);
        last_bits = [
            pt.x.to_bits(),
            pt.y.to_bits(),
            pt.z.to_bits(),
            pt.color.to_bits(),
        ];
    }
    assert_eq!(
        last_bits,
        [
            0x3fffacbe001ad012,
            0x3fd8e9ef56aeb90a,
            0x3ff3f53710c64367,
            0x3fe5ce6ecfcee780,
        ]
    );

    // Verify pAmount=1.0 produces the exact same bits as pAmount=2.5, and CM_OFF keeps outer color.
    let mut single_amt1 =
        parse_solid(&single_xml.replace("subflame_wf=\"2.5\"", "subflame_wf=\"1.0\""))
            .expect("valid single amt=1");
    isolate_subflame(&mut single_amt1);
    let xf_amt1 = single_amt1.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    let mut rng1 = Marsaglia::seeded(741103597);
    let mut st1 = VariationState::new(xf_amt1, &mut rng1);
    let mut pt1 = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: true,
    };
    for _ in 0..5 {
        pt1.x = 0.0;
        pt1.y = 0.0;
        pt1.z = 0.0;
        pt1.color = 0.25;
        pt1.hidden = true;
        pt1.apply(xf_amt1, &mut rng1, &mut st1, false);
    }
    assert_eq!(
        [
            pt1.x.to_bits(),
            pt1.y.to_bits(),
            pt1.z.to_bits(),
            pt1.color.to_bits(),
        ],
        last_bits
    );
    // !q.doHide clears outer hidden flag.
    assert!(!pt1.hidden);

    // 2. Pin nested depth-2 subflame (with new_linear="1" overriding preserve_z) over 3 steps.
    let nested_xml = base.replace(
        "linear3D=\"1\"",
        &format!(
            "subflame_wf=\"1.0\" subflame_wf_fx_priority=\"0\" subflame_wf_scale=\"0.9\" subflame_wf_angle=\"-20.0\" subflame_wf_offset_x=\"-0.1\" subflame_wf_offset_y=\"0.3\" subflame_wf_offset_z=\"-0.05\" subflame_wf_colorscale_z=\"0.25\" subflame_wf_color_mode=\"0\" subflame_wf_flame=\"{inner_nested_hex}\""
        ),
    );
    let mut nested_scene = parse_solid(&nested_xml).expect("valid nested subflame");
    isolate_subflame(&mut nested_scene);
    let xf_nested = nested_scene.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    assert!(xf_nested.subflames[0].preserve_z);
    let mut rng_n = Marsaglia::seeded(741103597);
    let mut st_n = VariationState::new(xf_nested, &mut rng_n);
    let mut nested_bits = [0u64; 4];
    for _ in 0..3 {
        let mut pt = Point {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.5,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(xf_nested, &mut rng_n, &mut st_n, false);
        nested_bits = [
            pt.x.to_bits(),
            pt.y.to_bits(),
            pt.z.to_bits(),
            pt.color.to_bits(),
        ];
    }
    assert_eq!(
        nested_bits,
        [
            0x3fc39317a7ba3f9b,
            0xbf9fab62bfdf92f0,
            0x3fe665b99b1e9a52,
            0x3fe631e6e75baeee,
        ]
    );

    // Verify CM_OFF vs CM_DIRECT in isolation (identical geometry, differing only in color_mode).
    let mut single_off = parse_solid(&single_xml.replace(
        "subflame_wf_color_mode=\"0\"",
        "subflame_wf_color_mode=\"-1\"",
    ))
    .expect("valid single CM_OFF");
    isolate_subflame(&mut single_off);
    let xf_off = single_off.layers[0]
        .transforms
        .iter()
        .find(|t| {
            t.variations
                .iter()
                .any(|v| matches!(v.kind, VariationKind::SubFlameWf { .. }))
        })
        .unwrap();
    let mut rng_off = Marsaglia::seeded(741103597);
    let mut st_off = VariationState::new(xf_off, &mut rng_off);
    let mut pt_off = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.25,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    for _ in 0..5 {
        pt_off.x = 0.0;
        pt_off.y = 0.0;
        pt_off.z = 0.0;
        pt_off.color = 0.25;
        pt_off.apply(xf_off, &mut rng_off, &mut st_off, false);
    }
    assert_eq!(
        [pt_off.x.to_bits(), pt_off.y.to_bits(), pt_off.z.to_bits()],
        [last_bits[0], last_bits[1], last_bits[2]]
    );
    assert_ne!(pt_off.color.to_bits(), last_bits[3]);

    // 3. NaN/Inf recovery pins exact Java 9.20 bits (reinit_existing + reset_fresh), and cancellation aborts init.
    st_n.subflames[0].1.p.x = f64::NAN;
    let mut pt_rec = Point {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        color: 0.5,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt_rec.apply(xf_nested, &mut rng_n, &mut st_n, false);
    assert_eq!(
        [
            pt_rec.x.to_bits(),
            pt_rec.y.to_bits(),
            pt_rec.z.to_bits(),
            pt_rec.color.to_bits(),
        ],
        [
            0x3fb62cd614ffdb22,
            0xbfb68facfeee045c,
            0x3fe5fe2494dc140c,
            0x3fe56ab4a03d8d14,
        ]
    );
    assert!(VariationState::try_new(xf_nested, &mut rng_n, &|| true).is_err());

    // 4. Depth limit: depth 3 accepted, depth 4 rejected; fail-closed guards (including adjacent >< tags).
    let mut chain = "<flame name=\"d\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>".to_string();
    for _ in 0..2 {
        let h = hex_encode(&chain);
        chain = format!(
            "<flame name=\"d\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{h}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
        );
    }
    let depth3_hex = hex_encode(&chain);
    let depth3_xml = base.replace(
        "linear3D=\"1\"",
        &format!("subflame_wf=\"1\" subflame_wf_flame=\"{depth3_hex}\""),
    );
    assert!(parse_solid(&depth3_xml).is_ok());
    let depth4_hex = hex_encode(&format!(
        "<flame name=\"d4\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{depth3_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    assert!(parse_solid(&base.replace(
        "linear3D=\"1\"",
        &format!("subflame_wf=\"1\" subflame_wf_flame=\"{depth4_hex}\""),
    ))
    .is_err());

    // Motion curves (snake_case & camelCase), bgxform, non-flame root, adjacent >< tags,
    // invalid palette / <color> child, multiplicative step fanout, retained mesh budget,
    // node budget, color_mode outside {-1,0}, sequence != 0.
    let bad_curve = hex_encode(
        "<flame name=\"b\" cam_zoom_curve_enabled=\"true\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_camel_curve = hex_encode(
        "<flame name=\"b\" camZoomCurve_enabled=\"true\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_bg = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <bgxform weight=\"1\" color=\"0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let bad_root = hex_encode(
        "<flames>\n  <flame name=\"b\">\n    <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  </flame>\n</flames>",
    );
    let bad_adjacent = hex_encode(
        "<flame name=\"b\"><xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" /></flame>",
    );
    let bad_palette = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">ZZ</palette>\n</flame>",
    );
    let entity_pal = format!("&#x30;{}", &pal[1..]);
    let bad_palette_entity = hex_encode(&format!(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{entity_pal}</palette>\n</flame>"
    ));
    let bad_color_tag = hex_encode(
        "<flame name=\"b\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <color index=\"256\" rgb=\"0 0 0\" />\n</flame>",
    );
    // Out-of-range primitive fallback cube (12 faces) at subdiv_level 5 (12,288 faces) * 41 = 503,808 > 500,000.
    let mut fallback_prims = String::from("<flame name=\"fb\">\n");
    for _ in 0..41 {
        fallback_prims.push_str(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"999\" obj_mesh_primitive_wf_subdiv_level=\"5\" coefs=\"1 0 0 1 0 0\" />\n",
        );
    }
    fallback_prims.push_str("</flame>");
    let bad_fallback_mesh = hex_encode(&fallback_prims);
    // Two nested stochastic/hidden layers multiply 1000 * 1000 > MAX_SUBFLAME_STEP_FANOUT.
    let bad_fanout = hex_encode(&format!(
        "<flame name=\"f\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" opacity=\"0.5\" subflame_wf=\"1\" subflame_wf_flame=\"{inner_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    // 10 sibling depth-2 subflames (each reinit_fanout = 1,890) inside a depth-1 parent push
    // recovery warm-up + 43 * 1,935 = 102,105 > MAX_SUBFLAME_STEP_FANOUT (100,000), while staying
    // within depth 3 and MAX_SUBFLAME_NODES (21 <= 64).
    let tiny_leaf_hex = hex_encode(
        "<flame name=\"l\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let mid_leaf_hex = hex_encode(&format!(
        "<flame name=\"m2\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{tiny_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n</flame>"
    ));
    let mut sibling_reinit = String::from("<flame name=\"sib\">\n");
    for _ in 0..10 {
        sibling_reinit.push_str(&format!(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{mid_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
        ));
    }
    sibling_reinit.push_str("</flame>");
    let bad_sibling_reinit_fanout = hex_encode(&sibling_reinit);
    // Unsubdivided primitive 25 (12,384 faces) repeated 41 times exceeds 500,000 retained faces.
    let mut many_prims = String::from("<flame name=\"m\">\n");
    for _ in 0..41 {
        many_prims.push_str(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" obj_mesh_primitive_wf=\"1\" obj_mesh_primitive_wf_primitive=\"25\" coefs=\"1 0 0 1 0 0\" />\n",
        );
    }
    many_prims.push_str("</flame>");
    let bad_mesh_budget = hex_encode(&many_prims);
    // 65 subflame nodes (1 parent + 64 children) exceeds MAX_SUBFLAME_NODES = 64.
    let mut many_nodes = String::from("<flame name=\"n\">\n");
    for _ in 0..64 {
        many_nodes.push_str(&format!(
            "  <xform weight=\"1\" color=\"0\" symmetry=\"0\" subflame_wf=\"1\" subflame_wf_flame=\"{tiny_leaf_hex}\" coefs=\"1 0 0 1 0 0\" />\n"
        ));
    }
    many_nodes.push_str("</flame>");
    let bad_node_budget = hex_encode(&many_nodes);
    for bad in [
        base.replace("linear3D=\"1\"", "subflame_wf=\"1\""),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_curve}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_camel_curve}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_bg}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_root}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_adjacent}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_palette}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_palette_entity}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_color_tag}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_fallback_mesh}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_fanout}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_sibling_reinit_fanout}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_mesh_budget}\""),
        ),
        base.replace(
            "linear3D=\"1\"",
            &format!("subflame_wf=\"1\" subflame_wf_flame=\"{bad_node_budget}\""),
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"NaN\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_color_mode=\"inf\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_flame_is_sequence=\"1\"",
        ),
        single_xml.replace(
            "subflame_wf_color_mode=\"0\"",
            "subflame_wf_flame_is_sequence=\"2\"",
        ),
    ] {
        assert!(parse_solid(&bad).is_err());
    }
}

#[test]
fn mod_color_and_enforced_post_priorities_pin_java_bits_and_guards() {
    let run_post = |post_kind: VariationKind, amount: f64, preserve_z: bool| -> [u64; 3] {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 0.5,
                },
                crate::scene::Variation {
                    kind: post_kind,
                    amount,
                },
            ],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    // 1. Pin all 6 enforced post-priority variations against Temurin 8 / JWildfire 9.20 bits.
    let w2 = VariationKind::PostWaves2 {
        sx: 0.3,
        sy: -0.2,
        fx: 2.5,
        fy: 1.7,
    };
    assert_eq!(
        run_post(w2, 0.7, true),
        [0x3fc93292a5362170, 0xbfe1d063c1d25b06, 0x3fe5c28f5c28f5c2]
    );
    assert_eq!(
        run_post(w2, 0.7, false),
        [0x3fc93292a5362170, 0xbfe1d063c1d25b06, 0x3fd999999999999a]
    );

    let mob = VariationKind::PostMobius {
        coeffs: [1.2, -0.3, 0.4, 0.25, -0.2, 0.5, 0.9, -0.15],
    };
    assert_eq!(
        run_post(mob, 0.65, true),
        [0x3fe1b0e2ec0e554c, 0xbfda6cf1bcb0b21a, 0x3fe51eb851eb851f]
    );
    assert_eq!(
        run_post(mob, 0.65, false),
        [0x3fe1b0e2ec0e554c, 0xbfda6cf1bcb0b21a, 0x3fd999999999999a]
    );
    // Zero denominator in PostMobius returns early without applying preserve_z.
    let mob_zero = VariationKind::PostMobius {
        coeffs: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    assert_eq!(
        run_post(mob_zero, 0.65, true),
        [
            (0.2_f64).to_bits(),
            (-0.3_f64).to_bits(),
            (0.4_f64).to_bits()
        ]
    );

    assert_eq!(
        run_post(VariationKind::PostLinear3D, 0.75, false),
        [0x3fd6666666666667, 0xbfe0cccccccccccc, 0x3fe6666666666667]
    );
    assert_eq!(
        run_post(
            VariationKind::PostBlob3D {
                low: 0.25,
                high: 1.35,
                waves: 5.0,
            },
            0.6,
            false
        ),
        [0x3fd3ca2aee73d251, 0xbfddaf4065adbb7a, 0x3fdc1f776927af4b]
    );

    let pa = 2.0 * std::f64::consts::PI / 3.0;
    let qa = 2.0 * std::f64::consts::PI / 7.0;
    let r =
        -(crate::fast_sin::cos(pa) - 1.0) / (crate::fast_sin::cos(pa) + crate::fast_sin::cos(qa));
    let cx = 1.0 / crate::fast_sqrt::sqrt(1.0 + r);
    let c2 = cx * cx;
    let ht_post = VariationKind::PostHypertile3D2 {
        pa,
        cx,
        c2,
        c2x: 2.0 * cx,
        s2x: 1.0 + c2,
        s2y: 1.0 - c2,
        s2z: 1.0 - c2,
    };
    assert_eq!(
        run_post(ht_post, 0.8, false),
        [0x3fc57d6c116f4819, 0x3fc2d9693e2c4810, 0x3fe527b2f0213b10]
    );
    // Verify PostHypertile3D2 consumes exactly 1 RNG draw (no trailing draw).
    {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![
                crate::scene::Variation {
                    kind: VariationKind::Linear3D,
                    amount: 0.5,
                },
                crate::scene::Variation {
                    kind: ht_post,
                    amount: 0.8,
                },
            ],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, false);
        let mut ref_rng = Marsaglia::seeded(741103597);
        let _draw0 = ref_rng.next();
        assert_eq!(rng.next().to_bits(), ref_rng.next().to_bits());
    }

    let sp = VariationKind::PostSplits {
        x: 0.35,
        y: -0.25,
        lshear: 0.12,
        rshear: -0.18,
        ushear: 0.22,
        dshear: -0.09,
    };
    assert_eq!(
        run_post(sp, 0.55, true),
        [0x3fe1a9fbe76c8b44, 0xbfdb4bc6a7ef9db2, 0x3fe3d70a3d70a3d8]
    );
    assert_eq!(
        run_post(sp, 0.55, false),
        [0x3fe1a9fbe76c8b44, 0xbfdb4bc6a7ef9db2, 0x3fd999999999999a]
    );

    // 2. Parser & fail-closed guards for mod_* color effects and enforced post-priority overrides.
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_"),
        )
    };
    let ordinary = include_str!("../../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    // Valid shadow-free solid with all 8 mod_* attributes + all 6 post-priority overrides.
    let valid_mod = base.replace(
        "linear3D=\"1\"",
        "mod_gamma=\"0.5\" mod_gamma_speed=\"-0.2\" mod_contrast=\"0.3\" mod_contrast_speed=\"0.1\" mod_saturation=\"-0.4\" mod_saturation_speed=\"0.2\" mod_hue=\"0.15\" mod_hue_speed=\"-0.1\" linear3D=\"1\"",
    );
    assert!(parse_solid(&valid_mod).is_ok());

    for (var, extra) in [
        (
            "waves2",
            "waves2=\"0.5\" waves2_fx_priority=\"1\" waves2_scalex=\"0.2\" waves2_freqx=\"2.0\"",
        ),
        (
            "mobius",
            "mobius=\"0.5\" mobius_fx_priority=\"1\" mobius_re_a=\"1.0\" mobius_re_d=\"1.0\"",
        ),
        ("linear3D", "linear3D=\"0.5\" linear3D_fx_priority=\"1\""),
        (
            "blob3D",
            "blob3D=\"0.5\" blob3D_fx_priority=\"1\" blob3D_low=\"0.2\" blob3D_high=\"1.0\" blob3D_waves=\"4.0\"",
        ),
        (
            "hypertile3D2",
            "hypertile3D2=\"0.5\" hypertile3D2_fx_priority=\"1\" hypertile3D2_p=\"3\" hypertile3D2_q=\"7\"",
        ),
        (
            "splits",
            "splits=\"0.5\" splits_fx_priority=\"1\" splits_x=\"0.2\" splits_y=\"0.1\"",
        ),
    ] {
        let ok_xml = base.replace(
            "linear3D=\"1\"",
            &format!("spherical3D=\"1\" {extra}"),
        );
        assert!(parse_solid(&ok_xml).is_ok(), "expected ok for post {var}");
        // FAST and SMOOTH shadows are admitted; BOGUS shadow type, weighted xform, non-canonical quotes, priority -1 / 2, and ordinary scenes must reject.
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\""
        ))
        .is_ok());
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"SMOOTH\""
        ))
        .is_ok());
        assert!(parse_solid(&ok_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\""
        ))
        .is_err());
        assert!(parse_solid(&ok_xml.replace(
            "spherical3D=\"1\"",
            "wfield_type=\"IMAGE_MAP\" spherical3D=\"1\""
        ))
        .is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority='1'")).is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"-2\"")).is_err());
        assert!(parse_solid(&ok_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"2\"")).is_err());
        let ord_xml = if var == "linear3D" {
            ordinary.replace(
                "linear3D=\"0.75\"",
                "linear3D=\"0.75\" linear3D_fx_priority=\"1\"",
            )
        } else {
            ordinary.replace("linear3D=\"0.75\"", &format!("linear3D=\"0.75\" {extra}"))
        };
        assert!(parse_ordinary(&ord_xml).is_ok());
        assert!(parse_ordinary(&ord_xml.replace("_fx_priority=\"1\"", "_fx_priority=\"2\"")).is_err());
    }
    // Non-zero mod_gamma succeeds on FAST, SMOOTH, and ordinary scenes, and fails on BOGUS, non-canonical solid (including signed zero), and non-finite.
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"FAST\""
    ))
    .is_ok());
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"SMOOTH\""
    ))
    .is_ok());
    assert!(parse_solid(&valid_mod.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\""
    ))
    .is_err());
    assert!(parse_solid(&valid_mod.replace("mod_gamma=\"0.5\"", "mod_gamma='0.5'")).is_err());
    assert!(
        parse_solid(&base.replace("linear3D=\"1\"", "mod_gamma='-0.0' linear3D=\"1\"")).is_err()
    );
    assert!(parse_solid(&valid_mod.replace("mod_gamma=\"0.5\"", "mod_gamma=\"NaN\"")).is_err());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "mod_gamma=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "mod_gamma=\"NaN\" linear3D=\"0.75\"")
    )
    .is_err());
}

#[test]
fn ordinary_color_mods_pin_java_bits_and_prefinal_semantics() {
    let base = [
        210.0 * 200.0 / 256.0,
        95.0 * 200.0 / 256.0,
        40.0 * 200.0 / 256.0,
    ];
    let bits = |rgb: [f64; 3]| [rgb[0].to_bits(), rgb[1].to_bits(), rgb[2].to_bits()];
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for DefaultRenderIterationState.transformPlotColor.
    let g = transform_plot_color(base, [0.85, 0.0, 0.0, 0.0]);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        bits(g),
        [0x4080556a93989ecf, 0x406d8e5f5438bdd8, 0x4058e3ae97c3fe2f]
    );
    assert!((g[0] - 522.6770393298592).abs() < 1e-10);
    assert_eq!(
        bits(transform_plot_color(base, [0.0, -0.6, 0.0, 0.0])),
        [0x4063980000000000, 0x4055380000000000, 0x4049400000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.75, 0.0])),
        [0x406ade1000000000, 0x404cdb4000000000, 0xc0317b8000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.0, 0.35])),
        [0x403f000000000000, 0x4064800000000000, 0x4055c00000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.0, 0.0, 0.0, -0.8])),
        [0x4064800000000000, 0x403f000000000000, 0x403f000000000000]
    );
    assert_eq!(
        bits(transform_plot_color(base, [0.65, 0.4, -0.35, 0.25])),
        [0x405f000000000000, 0x406fe00000000000, 0x4061000000000000]
    );
    assert_eq!(
        bits(transform_plot_color([0.0; 3], [0.85, 0.0, 0.0, 0.0])),
        [0, 0, 0]
    );
    // Exact Java Math.pow (fdlibm + 1^inf == NaN) and HSL early-return saturation parity:
    let c1 = transform_plot_color(
        [
            106.0 * 200.0 / 256.0,
            194.0 * 200.0 / 256.0,
            46.0 * 200.0 / 256.0,
        ],
        [0.65, -9.151_391_432_205_003e-6, 0.0, 0.0],
    );
    assert_eq!(
        bits(c1),
        [0x4068caeeefffffff, 0x4076b0094c8ef9dc, 0x405584ad3f343f49]
    );
    assert_eq!((c1[0] as f32).to_bits(), 0x43465777);
    let c2 = transform_plot_color(
        [
            4.0 * 200.0 / 256.0,
            244.0 * 200.0 / 256.0,
            164.0 * 200.0 / 256.0,
        ],
        [0.0, 0.0, -0.999_999_995, -0.8],
    );
    assert_eq!(c2, [128.0, 128.0, 127.0]);
    let c3 = transform_plot_color([1.0, 1.0, 1.0], [4.2, 0.0, 0.0, 0.0]);
    assert!(c3.iter().all(|v| v.is_nan()));

    // Ordinary fail-closed XML spelling, chaos spacing, and subflame embedded-root checks.
    let tr = include_str!("../../../../fixtures/translation-only.flame");
    assert!(crate::scene::parse(
        &tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" extrude='0.4'")
    )
    .is_err());
    assert!(crate::scene::parse(
        &tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" extrude=\"&#48;.4\"")
    )
    .is_err());
    let pal = "FF402020FF402040FF".repeat(85) + "FF4020";
    let bad_sf_root = format!(
        "<flame name=\"bad\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" sld_render_enabled=\"1\" sld_render_shadowmap_size=\"bad\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let bad_sf_hex: String = bad_sf_root.bytes().map(|b| format!("{b:02X}")).collect();
    assert!(crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{bad_sf_hex}\"")
    ))
    .is_err());
    let gm_sf_root = format!(
        "<flame name=\"gm\" version=\"JWildfire 9.20\" size=\"64 64\" center=\"0 0\" scale=\"20\" gradient_map=\"C:\\missing.png\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let gm_sf_hex: String = gm_sf_root.bytes().map(|b| format!("{b:02X}")).collect();
    assert!(crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{gm_sf_hex}\"")
    ))
    .is_err());
    // Hidden-subflame retry cancellation completes promptly.
    let hidden_sf = format!(
        "<flame name=\"hid\" version=\"JWildfire 9.20\" size=\"16 16\" center=\"0 0\" scale=\"4\">\n  <xform weight=\"1\" color=\"0\" symmetry=\"0\" opacity=\"0\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\" />\n  <palette count=\"256\" format=\"RGB\">{pal}</palette>\n</flame>"
    );
    let hidden_hex: String = hidden_sf.bytes().map(|b| format!("{b:02X}")).collect();
    let hidden_scene = crate::scene::parse(&tr.replace(
        "linear3D=\"0.75\"",
        &format!("linear3D=\"0.5\" subflame_wf=\"0.5\" subflame_wf_flame=\"{hidden_hex}\""),
    ))
    .expect("hidden subflame parses");
    let calls = std::cell::Cell::new(0usize);
    let res = RenderRequest::from_scene(&hidden_scene, 32, 32, 10, PREVIEW_SEED)
        .resolve(&hidden_scene)
        .unwrap()
        .render_cancellable(|| {
            let n = calls.get() + 1;
            calls.set(n);
            n >= 4
        });
    assert_eq!(res.err().as_deref(), Some("render cancelled"));
    assert!(
        calls.get() <= 32,
        "cancellation stalled: {} checks",
        calls.get()
    );

    // Final xform color modifiers must NOT alter transformPlotColor(p), which reads pre-final `p`.
    let base_xml = include_str!("../../../../fixtures/white-level.flame");
    let with_final_plain = base_xml.replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"1.0\" linear3D=\"1.0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let with_final_mod = base_xml.replace(
        "</flame>",
        "  <finalxform weight=\"0.0\" color=\"0.0\" symmetry=\"1.0\" mod_gamma=\"1.5\" mod_contrast=\"0.8\" mod_saturation=\"0.8\" mod_hue=\"0.4\" linear3D=\"1.0\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
    );
    let s1 = crate::scene::parse(&with_final_plain).expect("plain final");
    let s2 = crate::scene::parse(&with_final_mod).expect("mod final");
    let r1 = RenderRequest::from_scene(&s1, 48, 36, 4, PREVIEW_SEED)
        .resolve(&s1)
        .unwrap()
        .render()
        .unwrap();
    let r2 = RenderRequest::from_scene(&s2, 48, 36, 4, PREVIEW_SEED)
        .resolve(&s2)
        .unwrap()
        .render()
        .unwrap();
    assert_eq!(
        r1, r2,
        "finalxform mod_* must not alter transformPlotColor(p)"
    );
}

#[test]
fn nblur_full_and_indexed_multi_instance_pin_java_bits_and_guards() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    #[allow(clippy::too_many_arguments)]
    let run_nblur = |edges: i32,
                     stripes: i32,
                     ratio_stripes: f64,
                     mut hole: f64,
                     circle: bool,
                     linear: bool,
                     equal: bool,
                     mut exact_calc: bool,
                     mut highlight: f64,
                     amount: f64,
                     preserve_z: bool| {
        if circle {
            exact_calc = false;
            highlight = 0.1;
        } else {
            highlight = highlight.max(0.1);
        }
        if hole > 0.95 && exact_calc && !circle {
            hole = 0.95;
        }
        let xf = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation {
                amount,
                kind: VariationKind::NBlur {
                    edges: edges.max(3),
                    stripes,
                    ratio_stripes: ratio_stripes.clamp(0.0, 2.0),
                    hole: hole.clamp(0.0, 1.0),
                    circle,
                    linear,
                    equal,
                    exact_calc,
                    highlight,
                },
            }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut out = [0u64; 3];
        for _ in 0..4 {
            let mut p = Point {
                x: 0.3,
                y: -0.4,
                z: 1.25,
                color: 0.5,
                palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            out = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        }
        (out, rng.next().to_bits())
    };
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for NBlurFunc.
    assert_eq!(
        run_nblur(3000, 0, 1.0, 0.2, false, true, true, false, 1.0, 0.85, true),
        (
            [0xbfe41442bba162c3, 0x3fdf851ec619f551, 0x3ff100009c62aac5],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(6, 3, 1.4, 0.15, false, true, true, false, 1.2, 0.75, false),
        (
            [0xbfc320389c6576db, 0x3fe38149b6f769b0, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(5, 4, 0.55, 0.2, false, false, false, false, 0.8, 0.6, true),
        (
            [0xbfc1880eea37ff99, 0xbfdb72e20373c246, 0x3fe8000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(7, -3, 1.4, 0.1, false, true, true, false, 1.5, 0.9, false),
        (
            [0xbfcde6f04b2abc1e, 0x3fe8fa07100a3750, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(8, -4, 0.5, 0.25, false, true, false, false, 0.5, 0.7, true),
        (
            [0xbfc352886ada17d9, 0x3fe3ba124f210dbf, 0x3fee4e9658bfa304],
            0x3fed70df6d7ae1bf
        )
    );
    assert_eq!(
        run_nblur(5, 2, 1.3, 0.99, false, true, true, true, 1.0, 1.1, true),
        (
            [0x3fdb4e22f2798419, 0xbfea1c08acf10395, 0x3ff721d5d2bdd233],
            0x3fdd35e9f63a6bd4
        )
    );
    assert_eq!(
        run_nblur(5, -2, 0.7, 0.4, true, true, false, true, 2.0, 0.8, false),
        (
            [0xbfcb02c488868f99, 0xbfe6b918e6f9d2e4, 0x0000000000000000],
            0x3fed70df6d7ae1bf
        )
    );

    // Multi-instance #N# variation parsing, per-instance parameter binding, state isolation, and fail-closed guards.
    let base = include_str!("../../../../fixtures/translation-only.flame");
    let multi = base.replace(
        "linear3D=\"0.75\"",
        "nBlur=\"0.4\" nBlur_numEdges=\"5\" nBlur_numStripes=\"2\" \
         nBlur#1#=\"0.35\" nBlur#1#_numEdges=\"8\" nBlur#1#_numStripes=\"-3\" \
         pre_blur=\"0.1\" pre_blur#1#=\"0.2\" \
         post_point_crop=\"1\" post_point_crop_x_offset=\"0.1\" post_point_crop_x_width=\"0.2\" post_point_crop_point_crop_enable=\"1\" \
         post_point_crop#1#=\"1\" post_point_crop#1#_y_offset=\"-0.1\" post_point_crop#1#_y_width=\"0.2\" post_point_crop#1#_point_crop_enable=\"1\" \
         waves2=\"0.2\" waves2_scalex=\"0.1\" waves2#1#=\"0.15\" waves2#1#_scalex=\"0.3\" waves2#1#_fx_priority=\"1\"",
    );
    let scene = crate::scene::parse(&multi).expect("valid multi-instance #N# scene");
    let vars = &scene.layers[0].transforms[0].variations;
    let nblurs: Vec<_> = vars
        .iter()
        .filter_map(|v| match v.kind {
            VariationKind::NBlur { edges, stripes, .. } => Some((edges, stripes)),
            _ => None,
        })
        .collect();
    assert_eq!(nblurs, vec![(5, 2), (8, -3)]);
    let mut rng = Marsaglia::seeded(741103597);
    let st = VariationState::new(&scene.layers[0].transforms[0], &mut rng);
    assert_eq!(st.nblur.len(), 2);
    assert_eq!(st.pre_blur.len(), 2);
    assert_eq!(st.point_crop_previous.len(), 2);
    assert_ne!(st.pre_blur[0].1.draws, st.pre_blur[1].1.draws);

    // Solid scene with #N# indexed variations also parses cleanly.
    let solid_base = include_str!("../../../../fixtures/solid-waves22.flame");
    let solid_multi = solid_base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.6\" linear3D#1#=\"0.4\" linear3D#1#_fx_priority=\"1\"",
    );
    assert!(
        crate::solid_still::prepare(&solid_multi, crate::scene::StillContract::LINUX_CORPUS)
            .is_ok()
    );

    // Primary-over-alias precedence and indexed fallback to unindexed nb_* aliases.
    let prec_xml = base.replace(
        "linear3D=\"0.75\"",
        "linear3D=\"0.2\" nBlur=\"0.4\" nBlur_numEdges=\"7\" nb_numEdges=\"5\" nBlur#1#=\"0.3\" nb_numStripes=\"-2\" nb_ratioStripes=\"0\" nb_ratioHole=\"-0.5\"",
    );
    let prec_scene = crate::scene::parse(&prec_xml).expect("primary-over-alias + indexed fallback");
    assert!(matches!(
        prec_scene.layers[0].transforms[0].variations[1].kind,
        VariationKind::NBlur {
            edges: 7,
            stripes: -2,
            ratio_stripes,
            hole,
            ..
        } if ratio_stripes == 0.0 && hole == 0.0
    ));
    assert!(matches!(
        prec_scene.layers[0].transforms[0].variations[2].kind,
        VariationKind::NBlur {
            edges: 5,
            stripes: -2,
            ratio_stripes,
            hole,
            ..
        } if ratio_stripes == 0.0 && hole == 0.0
    ));

    // Negative stripes in-place reinit flips neg_stripes to false (matching Java NBlurFunc.init),
    // while fresh_subflame reinit restores neg_stripes to true.
    let neg_xf = &prec_scene.layers[0].transforms[0];
    let mut neg_rng = Marsaglia::seeded(42);
    let mut neg_st = VariationState::new(neg_xf, &mut neg_rng);
    assert!(neg_st.nblur[0].1.neg_stripes);
    neg_st.reinit(neg_xf, &mut neg_rng, false, &|| false);
    assert!(!neg_st.nblur[0].1.neg_stripes);
    neg_st.reinit(neg_xf, &mut neg_rng, true, &|| false);
    assert!(neg_st.nblur[0].1.neg_stripes);

    // Indexed eclipse + eclipse#1# with active weighting field succeeds.
    let ecl_xml = base.replace(
        "linear3D=\"0.75\"",
        "wfield_type=\"VALUE_NOISE\" wfield_var_param1_var_name=\"eclipse\" wfield_var_param1_param_name=\"shift\" wfield_var_param1_intensity=\"0.5\" eclipse=\"0.5\" eclipse_shift=\"0.2\" eclipse#1#=\"0.4\" eclipse#1#_shift=\"-0.3\"",
    );
    assert!(crate::scene::parse(&ecl_xml).is_ok());

    // Reserved marker text in comments, CDATA, or flame name does not collide with attribute names.
    let safe_marker_xml = base
        .replace("name=\"", "name=\"__rwf_idx_9__ ")
        .replace("</flame>", "<!-- __rwf_idx_1__ --></flame>");
    assert!(crate::scene::parse(&safe_marker_xml).is_ok());

    // Solid nBlur cancellation terminates promptly during warm-up/sampling.
    let solid_nblur = solid_base.replace(
        "linear3D=\"1\"",
        "linear3D=\"0.2\" nBlur=\"0.8\" nBlur_numEdges=\"1000\" nBlur_exactCalc=\"1\" nBlur_ratioHole=\"0.95\"",
    );
    let cancel_err = crate::solid_still::render_solid_preview(&solid_nblur, || true);
    assert!(cancel_err.is_err());

    // Per-transform variation count cap fails closed.
    let mut many = String::from("linear3D=\"0.1\"");
    for idx in 1..=130 {
        many.push_str(&format!(" linear3D#{idx}#=\"0.01\""));
    }
    assert!(crate::scene::parse(&base.replace("linear3D=\"0.75\"", &many)).is_err());

    // Fail-closed guards for malformed #N# syntax, orphans, reserved tokens, non-canonical quoting, and indexed non-variations.
    for bad in [
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"0.2\" linear3D#1#_bogus=\"1\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"0.2\" linear3D#1#=\"0.3\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" nBlur#1#_numEdges=\"5\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#_fx_priority=\"1\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D##=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#abc#=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#extra=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#_='0.2'"),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#='0.2'"),
        base.replace("linear3D=\"0.75\"", "linear3D='0.75' linear3D#1#=\"0.2\""),
        base.replace("<xform ", "<xform\n ")
            .replace("linear3D=\"0.75\"", "linear3D=\"0.75\" linear3D#1#=\"0.2\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D#1#=\"&#48;.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" weight#1#=\"0.5\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" nBlur_numEdges#1#=\"5\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" linear3D__rwf_idx_1__=\"0.2\"",
        ),
        base.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" nb_numEdges=\"5\""),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" nBlur=\"0.5\" nBlur_circumCircle=\"1\" nBlur_exactCalc=\"bogus\"",
        ),
        base.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" nBlur=\"0.5\" nBlur_circumCircle=\"1\" nBlur_highlightEdges=\"NaN\"",
        ),
    ] {
        assert!(
            crate::scene::parse(&bad).is_err(),
            "expected err for: {bad}"
        );
    }
}

#[test]
fn off_dof_crackle_and_linear_pin_java_bits_and_guards() {
    let run_var = |kind: VariationKind, amount: f64, preserve_z: bool| -> ([u64; 3], u64) {
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let xf = Transform {
            draw_mode: crate::scene::DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: 0.4,
            y: -0.6,
            z: 0.8,
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        (
            [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
            rng.next().to_bits(),
        )
    };

    // 1. Pin CrackleFunc (cached cell, uncached |XCv|>10 cell, zero-cellsize early return,
    //    and CPU ignoring preserve_z) + LinearFunc (preserve_z on/off) against Java 9.20 bits.
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.35,
                power: 0.25,
                distort: 0.75,
                scale: 0.9,
                z: 0.4,
            },
            0.8,
            true,
        ),
        (
            [0xbfc9a34849e6bb4d, 0xbfe571c089837eb0, 0x0000000000000000],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.03,
                power: 0.3,
                distort: 1.1,
                scale: 1.2,
                z: -0.5,
            },
            0.65,
            true,
        ),
        (
            [0xbfc622cbedd19b3b, 0xbfe19146eea8e7f2, 0x0000000000000000],
            0x3feb0239a9f60473,
        )
    );
    // Zero cellsize returns early with 0 RNG draws.
    assert_eq!(
        run_var(
            VariationKind::Crackle {
                cellsize: 0.0,
                power: 0.2,
                distort: 0.0,
                scale: 1.0,
                z: 0.0,
            },
            0.8,
            true,
        ),
        (
            [0x0000000000000000, 0x0000000000000000, 0x0000000000000000],
            0x3fe80d55fb701aac,
        )
    );
    // LinearFunc respects preserve_z and draws 0 RNGs.
    assert_eq!(
        run_var(VariationKind::Linear, 0.75, true),
        (
            [0x3fd3333333333334, 0xbfdccccccccccccc, 0x3fe3333333333334],
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_var(VariationKind::Linear, 0.75, false),
        (
            [0x3fd3333333333334, 0xbfdccccccccccccc, 0x0000000000000000],
            0x3fe80d55fb701aac,
        )
    );

    // 2. Parser & fail-closed guards for OFF-shadow DOF shapes/param1, legacy/new DOF, crackle, and linear.
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let ordinary = include_str!("../../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    // Valid OFF-shadow DOF shapes + crackle + linear.
    let rect_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"RECT\" cam_dof_param1=\"0.6\"",
    );
    assert!(parse_solid(&rect_xml).is_ok());
    let clover_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"CLOVERLEAF\"",
    );
    assert!(parse_solid(&clover_xml).is_ok());
    let sine_xml = base.replace(
        "sld_render_enabled=\"1\"",
        "sld_render_enabled=\"1\" cam_dof=\"0.2\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_param1=\"1.8\"",
    );
    assert!(parse_solid(&sine_xml).is_ok());
    let crackle_xml = base.replace(
        "linear3D=\"1\"",
        "crackle=\"0.8\" crackle_cellsize=\"0.4\" crackle_power=\"0.2\" crackle_distort=\"0.5\" crackle_scale=\"1.0\" crackle_z=\"0.1\" linear=\"0.2\"",
    );
    assert!(parse_solid(&crackle_xml).is_ok());

    // Fail-closed rejections: unsupported DOF shape, cam_dof_param1 on BUBBLE/CLOVERLEAF/FAST,
    // non-canonical DOF attrs, crackle/linear on FAST/ordinary/weighted/non-canonical/bad priority/orphan param.
    for bad in [
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"STARBLUR\"",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_param1=\"0.5\"",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape=\"CLOVERLEAF\" cam_dof_param1=\"0.5\"",
        ),
        rect_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        ),
        rect_xml.replace("cam_dof_shape=\"RECT\"", "cam_dof_shape='RECT'"),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof='-0.0'",
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" cam_dof_shape='BUBBLE'",
        ),
        crackle_xml.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        ),
        crackle_xml.replace(
            "crackle=\"0.8\"",
            "wfield_type=\"IMAGE_MAP\" crackle=\"0.8\"",
        ),
        crackle_xml.replace("crackle=\"0.8\"", "crackle='0.8'"),
        crackle_xml.replace(
            "crackle=\"0.8\"",
            "crackle=\"0.8\" crackle_fx_priority=\"2\"",
        ),
        crackle_xml.replace("linear=\"0.2\"", "linear=\"0.2\" linear_fx_priority=\"2\""),
        base.replace("linear3D=\"1\"", "linear3D=\"1\" crackle_cellsize=\"0.5\""),
    ] {
        assert!(parse_solid(&bad).is_err(), "expected err for: {bad}");
    }
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "crackle=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(
        &ordinary.replace("linear3D=\"0.75\"", "linear=\"0.5\" linear3D=\"0.75\"")
    )
    .is_ok());
    assert!(parse_ordinary(&ordinary.replace(
        "linear3D=\"0.75\"",
        "crackle=\"0.5\" crackle_fx_priority=\"2\" linear3D=\"0.75\""
    ))
    .is_err());
    assert!(
        parse_ordinary(&ordinary.replace("size=\"", "cam_dof_shape=\"STARBLUR\" size=\"")).is_err()
    );
}

#[test]
fn ordinary_dof_and_ecollide_wedge_epispiral_pin_java_bits_and_guards() {
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let run_var = |kind: VariationKind, amount: f64, preserve_z: bool| -> ([[u64; 3]; 4], u64) {
        let xf = Transform {
            draw_mode: DrawMode::Normal,
            color_type: ColorType::None,
            weight: 1.0,
            chaos: None,
            color: 0.0,
            symmetry: 0.0,
            affine: identity,
            affine_yz_zx: [identity, identity],
            post: [identity, identity, identity],
            variations: vec![crate::scene::Variation { kind, amount }],
            weighting_field: None,
            attractor: None,
            plot_formulas: Vec::new(),
            color_mods: [[0.5, 0.0]; 4],
            subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
        };
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let pts = [
            [0.3, -0.4, 1.25],
            [-0.7, 0.55, -0.8],
            [0.0, 0.0, 0.5],
            [1.2, -0.9, 0.3],
        ];
        let mut outs = [[0u64; 3]; 4];
        for (slot, [px, py, pz]) in outs.iter_mut().zip(pts) {
            let mut p = Point {
                x: px,
                y: py,
                z: pz,
                color: 0.5,
                palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            *slot = [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()];
        }
        (outs, rng.next().to_bits())
    };
    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for all 4 inputs (incl. origin) of eCollide, wedge, epispiral.
    assert_eq!(
        run_var(VariationKind::ECollide { num: 5, a: 0.35 }, 0.85, true),
        (
            [
                [0x3fac9ae6b7a74d52, 0xbfd69aa95dc98bd2, 0x3ff1000000000000],
                [0xbfd97fec8fe6c79f, 0x3fe0ec8ce5635c5a, 0xbfe5c28f5c28f5c3],
                [0xbfc7bbe66b3f6783, 0x0000000000000000, 0x3fdb333333333333],
                [0x3fe1bb00a6cb3a11, 0xbff06347957b2acc, 0x3fd051eb851eb852],
            ],
            0x3fe80d55fb701aac
        )
    );
    assert_eq!(
        run_var(VariationKind::ECollide { num: 1, a: 0.0 }, 0.7, false).0[3],
        [0x3feae147ae147ae1, 0xbfe428f5c28f5c2a, 0x0000000000000000]
    );
    assert_eq!(
        run_var(
            VariationKind::Wedge {
                angle: 1.2,
                hole: 0.25,
                count: 3,
                swirl: -0.4,
            },
            0.8,
            true,
        ),
        (
            [
                [0xbfb0f45ac53fb1fe, 0xbfe3152a3ae775be, 0x3ff0000000000000],
                [0xbfddbb165e22e0f8, 0x3fe91ef5938799d2, 0xbfe47ae147ae147c],
                [0x3fc999999999999a, 0x81576d95ae132426, 0x3fd999999999999a],
                [0xbfcc9738d709ad93, 0xbff61cf1e00bef0d, 0x3fceb851eb851eb8],
            ],
            0x3fe80d55fb701aac
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Wedge {
                angle: std::f64::consts::PI * 0.5,
                hole: 0.0,
                count: 1,
                swirl: 0.1,
            },
            0.6,
            false,
        )
        .0[3],
        [0x3fead9870b609541, 0xbfd4d5f76400a374, 0x0000000000000000]
    );
    assert_eq!(
        run_var(
            VariationKind::Epispiral {
                n: 5.5,
                thickness: 0.35,
                holes: -0.5,
            },
            0.75,
            true,
        ),
        (
            [
                [0x3fe138216ca0b73a, 0xbfe6f581e62b9ef7, 0x3fee000000000000],
                [0xbfe518731d6a0f61, 0x3fe09335e0410c15, 0xbfe3333333333334],
                [0x3fe28a5b632847ea, 0x0000000000000000, 0x3fd8000000000000],
                [0x3fc66c66e58478e5, 0xbfc0d14d2c235aad, 0x3fcccccccccccccc],
            ],
            0x3feb0239a9f60473
        )
    );
    assert_eq!(
        run_var(
            VariationKind::Epispiral {
                n: 4.0,
                thickness: 0.0,
                holes: 1.2,
            },
            0.9,
            false,
        )
        .0[3],
        [0xbffb7c7a2a3a1516, 0x3ff49d5b9fab8fd2, 0x0000000000000000]
    );

    // Verify parsed eCollide_num clamps <= 0 to 1.
    let base_tr = include_str!("../../../../fixtures/translation-only.flame");
    for num_val in ["0", "-5"] {
        let sc = crate::scene::parse(&base_tr.replace(
            "linear3D=\"0.75\"",
            &format!("eCollide=\"0.5\" eCollide_num=\"{num_val}\""),
        ))
        .expect("clamped eCollide_num");
        assert!(matches!(
            sc.layers[0].transforms[0].variations[0].kind,
            VariationKind::ECollide { num: 1, .. }
        ));
    }

    // Independent JWildfire 9.20 (Temurin 8u512-b09) reference bits for ordinary active camera DOF.
    let run_dof = |attrs: &str| -> ([u64; 2], u64) {
        let xml = base_tr
            .replace("size=\"160 120\"", "size=\"800 600\"")
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                &format!("center=\"0 0\" cam_persp=\"0.25\" {attrs}"),
            );
        let mut scene = crate::scene::parse(&xml).expect("valid ordinary DOF scene");
        scene.pitch_degrees = 20.0;
        scene.yaw_degrees = -15.0;
        let view = View::new(
            &scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [scene.yaw_degrees, scene.bank_degrees],
        );
        let mut rng = Marsaglia::seeded(741103597);
        let prj = view
            .project([0.65, -0.45, -0.35], Some(&mut rng), &|| false)
            .expect("projected inside view");
        ([prj[0].to_bits(), prj[1].to_bits()], rng.next().to_bits())
    };
    #[cfg(all(
        any(target_os = "linux", target_os = "windows"),
        target_arch = "x86_64"
    ))]
    {
        assert_eq!(
            run_dof("cam_dof=\"0.4\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.2\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.3\" cam_dof_fade=\"1.0\" cam_xfocus=\"0.1\" cam_yfocus=\"-0.1\" cam_zfocus=\"0.2\""),
            ([0x40025f48e40cc4a6, 0x3ff0f58fd532ae1f], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.5\" new_dof=\"0\" cam_dof_shape=\"BUBBLE\" cam_dof_scale=\"1.0\" cam_dof_fade=\"0.0\" cam_zpos=\"0.6\""),
            ([0x400231479da6d81a, 0x3ff091d64ce7ca7c], 0x3fec20edfc3841dc)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.4\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.15\" cam_dof_exponent=\"3.368\" cam_dof_scale=\"1.2\" cam_dof_fade=\"1.0\""),
            ([0x40025cc321c4fa2c, 0x3ff0fa5bb4a03e8f], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"RECT\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"35.0\" cam_dof_fade=\"1.0\" cam_dof_param1=\"0.67\""),
            ([0x4002332fd36111ad, 0x3ff17b752ace4a22], 0x3fe1891b15a31236)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"CLOVERLEAF\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"-25.0\" cam_dof_fade=\"0.0\""),
            ([0x40021186485720f7, 0x3ff12942764f6252], 0x3feb0239a9f60473)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\" cam_dof_param1=\"1.4\""),
            ([0x4002401f668073ce, 0x3ff130d0905bc177], 0x3fe1891b15a31236)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"0.0\" cam_dof_param1=\"1.0\""),
            ([0x4002307f147a65ab, 0x3ff12b0030e2dcf1], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"NBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_rotate=\"20.0\" cam_dof_fade=\"1.0\" cam_dof_param1=\"5\" cam_dof_param2=\"-2\" cam_dof_param3=\"1.3\" cam_dof_param4=\"0.2\" cam_dof_param5=\"0\""),
            ([0x4002326842c7f289, 0x3ff0ff90b9d194e3], 0x3feb0239a9f60473)
        );
        // Zero exponent, negative exponent, and negative SineBlur power (clamped to 0.0).
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.1\" cam_dof_exponent=\"0.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\""),
            ([0x400230501bdda9fd, 0x3ff14ee0407b0c21], 0x3fe80d55fb701aac)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"BUBBLE\" cam_dof_area=\"0.1\" cam_dof_exponent=\"-2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\""),
            ([0x40026a1da7b78c44, 0x3ff0e0f7956fdc2b], 0x3fe8ea80b6b1d501)
        );
        assert_eq!(
            run_dof("cam_dof=\"0.45\" new_dof=\"1\" cam_dof_shape=\"SINEBLUR\" cam_dof_area=\"0.1\" cam_dof_exponent=\"2.0\" cam_dof_scale=\"1.1\" cam_dof_fade=\"1.0\" cam_dof_param1=\"-1.5\""),
            ([0x400230501bdda9fd, 0x3ff14ee0407b0c21], 0x3fe1891b15a31236)
        );
        // Pin x87 1-ULP half_power boundary (d2 = 0x1.c7bda76013b2ap-1): x87=0x3fee30d54d178d98 vs sqrt=...8d99.
        let x87_dist = crate::java_half_power::half_power(f64::from_bits(0x3fec_7bda_7601_3b2a));
        let sqrt_dist = f64::from_bits(0x3fec_7bda_7601_3b2a).sqrt();
        assert_eq!(x87_dist.to_bits(), 0x3fee_30d5_4d17_8d98);
        assert_eq!(sqrt_dist.to_bits(), 0x3fee_30d5_4d17_8d99);
        let mut boundary_area = x87_dist / (1.0 - 1.0 / 2.25);
        while boundary_area - boundary_area / 2.25 < x87_dist {
            boundary_area = boundary_area.next_up();
        }
        assert!(x87_dist <= boundary_area - boundary_area / 2.25);
        assert!(sqrt_dist > boundary_area - boundary_area / 2.25);
        let boundary_xml = base_tr
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                &format!(
                    "center=\"0 0\" cam_dof=\"0.5\" new_dof=\"1\" cam_dof_area=\"{boundary_area:.17}\" cam_dof_exponent=\"2.0\" cam_dof_fade=\"1.0\""
                ),
            );
        let b_scene = crate::scene::parse(&boundary_xml).expect("boundary dof scene");
        let b_view = View::new(
            &b_scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [0.0, 0.0],
        );
        let mut b_rng = Marsaglia::seeded(741103597);
        let expected_first = Marsaglia::seeded(741103597).next().to_bits();
        let px = f64::from_bits(0x3fe5_2b70_e471_cd45);
        let py = f64::from_bits(0x3f89_8027_4706_9380);
        let pz = f64::from_bits(0x3fe5_8575_0541_da38);
        assert!(b_view
            .project([px, py, pz], Some(&mut b_rng), &|| false)
            .is_some());
        assert_eq!(
            b_rng.next().to_bits(),
            expected_first,
            "x87 half_power boundary must skip blur and consume zero RNG draws"
        );
        // Pre-roll NaN (q.isNaN()) is rejected, while post-roll Inf * 0.0 NaN maps to pixel (0, 0).
        let inf_xml = base_tr
            .replace(" rotate=\"13\"", "")
            .replace(
                " cam_pos_x=\"0.19\" cam_pos_y=\"-0.11\" cam_pos_z=\"0.21\"",
                "",
            )
            .replace(
                "center=\"0 0\"",
                "center=\"0 0\" cam_dof=\"0.5\" new_dof=\"1\" cam_dof_area=\"0.1\" cam_dof_exponent=\"0.0\" cam_dof_fade=\"1.0\"",
            );
        let inf_scene = crate::scene::parse(&inf_xml).expect("inf dof scene");
        let inf_view = View::new(
            &inf_scene,
            [160, 120],
            [160, 120],
            0,
            50.0,
            Antialias::default(),
            [0.0, 0.0],
        );
        let mut inf_rng = Marsaglia::seeded(741103597);
        assert!(
            inf_view
                .project([f64::NAN, 0.0, 0.0], Some(&mut inf_rng), &|| false)
                .is_none(),
            "pre-roll NaN must be rejected"
        );
        assert_eq!(
            inf_view.plot_pixel([2.0, 0.0, 0.0], &mut inf_rng, &|| false),
            Some([0, 0]),
            "post-roll Inf * 0.0 NaN must map to pixel (0, 0) matching Java"
        );
    }

    // Fail-closed guards for ordinary DOF (incl. canonical quoting/entities) and eCollide/wedge/epispiral.
    for bad in [
        base_tr.replace("size=\"", "cam_dof=\"0.3\" cam_dof_fade=\"0.5\" size=\""),
        base_tr.replace("size=\"", "cam_dof='0.3' size=\""),
        base_tr.replace("size=\"", "cam_dof=\"&#48;.3\" size=\""),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"STARBLUR\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"BUBBLE\" cam_dof_param1=\"0.5\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"RECT\" cam_dof_param2=\"1\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"NBLUR\" cam_dof_param1=\"16385\" size=\"",
        ),
        base_tr.replace(
            "size=\"",
            "cam_dof=\"0.3\" cam_dof_shape=\"NBLUR\" cam_dof_param2=\"1025\" size=\"",
        ),
        base_tr.replace("size=\"", "de_filter_radius=\"NaN\" size=\""),
        base_tr.replace("size=\"", "de_radius=\"1.0\" size=\""),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" eCollide_num=\"3\""),
        base_tr.replace("linear3D=\"0.75\"", "eCollide='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "eCollide=\"&#48;.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" eCollide=\"0.5\" eCollide_fx_priority=\"2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" eCollide=\"0.5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.75\" wedge_swirl=\"0.2\""),
        base_tr.replace("linear3D=\"0.75\"", "wedge='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" wedge=\"0.5\" wedge_fx_priority=\"2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" wedge=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" epispiral_holes=\"2\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "epispiral='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" epispiral=\"0.5\" epispiral_fx_priority=\"2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" epispiral=\"0.5\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr3_legacy_attrs_post_smartcrop_and_ztrio_pin_java_bits_and_guards() {
    let make_pt = |x, y, z, color| Point {
        x,
        y,
        z,
        color,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };

    let base_tr = include_str!("../../../../fixtures/translation-only.flame");
    let parse_first_xf = |attrs: &str| {
        let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
        let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
        let mut xf = sc.layers.remove(0).transforms.remove(0);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        xf
    };

    // 1. Pinned Java 9.20 (Temurin 8u512-b09) reference bits for parsed pre_ztranslate, zcone, zscale.
    {
        let mut rng = Marsaglia::seeded(12345);
        let xf = parse_first_xf("pre_ztranslate=\"-0.65\" zcone=\"0.85\" zscale=\"-1.3\"");
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = make_pt(-0.75, 1.25, 0.4, 0.3);
        p.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p.z.to_bits(), 0x3ff90675e53f17e3_u64);
        assert_eq!(rng.next().to_bits(), 0x3fd44f67e3a89ed0_u64);
    }

    // 2. Pinned Java 9.20 bits for parsed post_smartcrop polygon mode (roundstr, roundwidth, distortion, edge, scatter, offset)
    //    plus the java_log::log vs fast_pow::log distinguishing case ((2, 8, 0.4), power=5, distortion=1.3).
    {
        let mut rng = Marsaglia::seeded(54321);
        let xf = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"0.9\" post_smartcrop_power=\"5\" \
             post_smartcrop_radius=\"0.6\" post_smartcrop_roundstr=\"0.35\" \
             post_smartcrop_roundwidth=\"1.4\" post_smartcrop_distortion=\"1.25\" \
             post_smartcrop_edge=\"0.15\" post_smartcrop_scatter=\"0.25\" \
             post_smartcrop_offset=\"0.08\" post_smartcrop_cropmode=\"1\" post_smartcrop_static=\"2\"",
        );
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = make_pt(1.2, -0.8, 0.5, 0.7);
        p.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(st.abort_error, None);
        assert_eq!(p.x.to_bits(), 0x3fe6805ddd96b733_u64);
        assert_eq!(p.y.to_bits(), 0xbfde007d27739eed_u64);
        assert_eq!(p.z.to_bits(), 0x3fdccccccccccccd_u64);
        assert_eq!(rng.next().to_bits(), 0x3fcecd83093d9b06_u64);

        let mut rng_log = Marsaglia::seeded(1);
        let xf_log = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"5\" \
             post_smartcrop_distortion=\"1.3\"",
        );
        let mut st_log = VariationState::new(&xf_log, &mut rng_log);
        let mut p_log = make_pt(2.0, 8.0, 0.4, 0.0);
        p_log.apply(&xf_log, &mut rng_log, &mut st_log, false);
        assert_eq!(st_log.abort_error, None);
        assert_eq!(p_log.x.to_bits(), 0x3fd33dbf6f1a2377_u64);
    }

    // 3. Pinned Java 9.20 bits for parsed post_smartcrop cropmode=2 stateful carry,
    //    multi-instance #1# state isolation, shared alias fallback, reinit reset, and NaN geometry abort.
    {
        let mut rng = Marsaglia::seeded(11223);
        let xf = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"0.75\" post_smartcrop_power=\"4\" \
             post_smartcrop_radius=\"1\" post_smartcrop_cropmode=\"2\" post_smartcrop_static=\"-1\"",
        );
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p1 = make_pt(0.3, 0.4, -0.2, 0.85);
        p1.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p1.color.to_bits(), 0x3feb333333333333_u64);
        let mut p2 = make_pt(2.0, 1.5, 0.4, 0.2);
        p2.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(p2.x.to_bits(), 0x3fcccccccccccccc_u64);
        assert_eq!(p2.y.to_bits(), 0x3fd3333333333334_u64);
        assert_eq!(p2.z.to_bits(), 0xbfc3333333333334_u64);
        assert_eq!(p2.color.to_bits(), 0x3feb333333333333_u64);
        // Reinit resets carry state back to zero.
        st.reinit(&xf, &mut rng, false, &|| false);
        let mut p3 = make_pt(2.0, 1.5, 0.4, 0.2);
        p3.apply(&xf, &mut rng, &mut st, false);
        assert_eq!([p3.x, p3.y, p3.z, p3.color], [0.0, 0.0, 0.0, 0.0]);

        // Indexed-only post_smartcrop#1#/#2#: #1# uses its own radius=2 (inside -> stores carry),
        // #2# inherits shared post_scrop_radius=0.5 (outside -> recalls its own isolated zero carry, not #1#'s).
        let xf_idx = parse_first_xf(
            "linear3D=\"1\" post_smartcrop#1#=\"1\" post_smartcrop#1#_radius=\"2\" \
             post_smartcrop#1#_power=\"4\" post_smartcrop#1#_cropmode=\"2\" post_smartcrop#1#_static=\"-1\" \
             post_smartcrop#2#=\"1\" post_scrop_radius=\"0.5\" post_smartcrop#2#_power=\"4\" \
             post_smartcrop#2#_cropmode=\"2\" post_smartcrop#2#_static=\"-1\"",
        );
        let mut st_idx = VariationState::new(&xf_idx, &mut rng);
        let mut pi = make_pt(0.8, 0.0, 0.1, 0.6);
        pi.apply(&xf_idx, &mut rng, &mut st_idx, false);
        assert_eq!(st_idx.smart_crop_previous[0].1, [0.8, 0.0, 0.1, 0.6]);
        assert_eq!(st_idx.smart_crop_previous[1].1, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!([pi.x, pi.y, pi.z, pi.color], [0.0, 0.0, 0.0, 0.0]);

        // Finite parameters producing NaN geometry (roundstr=1, roundwidth=0 on +X axis) fail closed.
        let xf_nan = parse_first_xf(
            "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"4\" \
             post_smartcrop_roundstr=\"1\" post_smartcrop_roundwidth=\"0\"",
        );
        let mut st_nan = VariationState::new(&xf_nan, &mut rng);
        let mut p_nan = make_pt(1.0, 0.0, 0.0, 0.0);
        p_nan.apply(&xf_nan, &mut rng, &mut st_nan, false);
        assert_eq!(
            st_nan.abort_error,
            Some("post_smartcrop produced non-finite crop geometry")
        );
    }

    // 4. Legacy root de_filter_radius, ordinary-then-final xform antialias_amount/radius override semantics, and fail-closed guards.
    let with_de = base_tr.replace("size=\"", "de_filter_radius=\"7\" size=\"");
    assert!(crate::scene::parse(&with_de).is_ok());

    let with_xform_aa = base_tr.replace(
        "linear3D=\"0.75\"",
        "antialias_amount=\"0.75\" antialias_radius=\"0.36\" linear3D=\"0.75\"",
    );
    let sc_aa = crate::scene::parse(&with_xform_aa).unwrap();
    assert_eq!(sc_aa.antialias.amount, 0.75);
    assert_eq!(sc_aa.antialias.radius, 0.36);
    // Finalxform placed BEFORE ordinary xform still wins in Java ordinary-then-final order.
    let interleaved_aa = base_tr
        .replacen(
            "<xform ",
            "<finalxform antialias_amount=\"0.75\" antialias_radius=\"0.36\" color=\"0\" symmetry=\"1\" linear3D=\"1\" coefs=\"1 0 0 1 0 0\"/>\n  <xform ",
            1,
        )
        .replacen(
            "linear3D=\"0.75\"",
            "antialias_amount=\"0.4\" antialias_radius=\"0.2\" linear3D=\"0.75\"",
            1,
        );
    let sc_inter = crate::scene::parse(&interleaved_aa).unwrap();
    assert_eq!(sc_inter.antialias.amount, 0.75);
    assert_eq!(sc_inter.antialias.radius, 0.36);

    let with_zero_aa = base_tr.replace(
        "linear3D=\"0.75\"",
        "antialias_amount=\"0\" antialias_radius=\"-0.5\" linear3D=\"0.75\"",
    );
    let sc_zero = crate::scene::parse(&with_zero_aa).unwrap();
    assert_eq!(sc_zero.antialias.amount, 0.25);
    assert_eq!(sc_zero.antialias.radius, 0.5);

    for bad in [
        base_tr.replace("size=\"", "de_filter_radius='7' size=\""),
        base_tr.replace("size=\"", "de_filter_radius=\"NaN\" size=\""),
        base_tr.replace("size=\"", "de_filter_radius=\"7\" size='160 120' name='x' ignore=\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "antialias_amount='0.75' linear3D=\"0.75\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "antialias_radius=\"NaN\" linear3D=\"0.75\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_scrop_power=\"5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "linear3D=\"0.5\" post_smartcrop='1'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D='0.75' zcone=\"0.5\" bubble=\"0.25\"",
        ),
        base_tr
            .replacen("<xform ", "<xform\t", 1)
            .replacen("linear3D=\"0.75\"", "zcone=\"0.5\"", 1),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" post_smartcrop=\"1\" post_smartcrop_power=\"10\" post_smartcrop_roundstr=\"1e308\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" post_smartcrop=\"1\" post_smartcrop_fx_priority=\"0\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "zcone='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" zcone=\"0.5\" zcone_fx_priority=\"2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" zcone=\"0.5\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "zscale='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" zscale=\"0.5\" zscale_fx_priority=\"2\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "pre_ztranslate='0.5'"),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.5\" pre_ztranslate=\"0.5\" pre_ztranslate_fx_priority=\"0\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr4_compact_deterministic_vars_pin_java_bits_and_guards() {
    let base_tr = include_str!("../../../../fixtures/translation-only.flame");
    let run_case = |attrs: &str, input: [f64; 3], preserve_z: bool, seed: i64| -> ([u64; 3], u64) {
        let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
        let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
        let mut xf = sc.layers.remove(0).transforms.remove(0);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(seed);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.0,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xf, &mut rng, &mut st, preserve_z);
        assert_eq!(st.abort_error, None);
        (
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            rng.next().to_bits(),
        )
    };

    // Pinned Temurin 8u512-b09 JWildfire 9.20 reference bits across all 10 PR 4 variations.
    type Pr4Case<'a> = (&'a str, [f64; 3], bool, i64, [u64; 3], u64);
    let cases: &[Pr4Case<'_>] = &[
        (
            "bTransform=\"0.85\" bTransform_rotate=\"0.35\" bTransform_power=\"3\" bTransform_move=\"-0.2\" bTransform_split=\"0.15\"",
            [0.45, -0.7, 0.3],
            true,
            1001,
            [0x3ff04ff33b65c246_u64, 0xc00963554229112a_u64, 0x3fd051eb851eb852_u64],
            0x3fedd0044c3ba009_u64,
        ),
        (
            "bTransform=\"0.85\" bTransform_rotate=\"0.35\" bTransform_power=\"3\" bTransform_move=\"-0.2\" bTransform_split=\"0.15\"",
            [-0.45, 0.7, -0.2],
            false,
            1002,
            [0xbfcdd525e0f4c194_u64, 0x3fc10ab25affa4e8_u64, 0x0000000000000000_u64],
            0x3fd616e5702c2dcb_u64,
        ),
        (
            "loonie=\"1.5\"",
            [0.4, -0.5, 0.25],
            true,
            1003,
            [0x3ff45649b4c5820d_u64, 0xbff96bdc21f6e290_u64, 0x3fd8000000000000_u64],
            0x3fda4e7e0ab49cfc_u64,
        ),
        (
            "loonie=\"0.5\"",
            [0.8, -0.6, 0.25],
            false,
            1004,
            [0x3fd999999999999a_u64, 0xbfd3333333333333_u64, 0x0000000000000000_u64],
            0x3fe6f300fb2de602_u64,
        ),
        (
            "loonie=\"1.2\"",
            [0.0, 0.0, 0.3],
            true,
            1005,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fd70a3d70a3d70a_u64],
            0x3fc3cafc132795f8_u64,
        ),
        (
            "eyefish=\"0.9\"",
            [-0.6, 0.8, -0.4],
            true,
            1006,
            [0xbfe147ae147ae148_u64, 0x3fe70a3d70a3d70b_u64, 0xbfd70a3d70a3d70b_u64],
            0x3fef2780fbbe4f02_u64,
        ),
        (
            "eyefish=\"0.9\"",
            [0.0, 0.0, 0.5],
            false,
            1007,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fba0e07de341c10_u64,
        ),
        (
            "rays=\"0.7\"",
            [0.55, -0.35, 0.2],
            true,
            1008,
            [0xc01feae0580ad94b_u64, 0x4009ace437f021a2_u64, 0x3fc1eb851eb851eb_u64],
            0x3fea70c94034e192_u64,
        ),
        (
            "rays=\"0.7\"",
            [0.0, 0.0, -0.1],
            false,
            1009,
            [0x7e278574bcee3750_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fceb0deb03d61bd_u64,
        ),
        (
            "bSwirl=\"0.8\" bSwirl_in=\"0.25\" bSwirl_out=\"-0.4\"",
            [0.6, -0.5, 0.35],
            true,
            1010,
            [0x3fdcf4d8e4dad29b_u64, 0xbfd6c43879ab0ff8_u64, 0x3fd1eb851eb851eb_u64],
            0x3fe06f7f03a0defe_u64,
        ),
        (
            "sphericalN=\"0.95\" sphericalN_power=\"3.7\" sphericalN_dist=\"1.4\"",
            [-0.45, 0.85, 0.25],
            true,
            1012,
            [0xbfde0b0e5c6e9a7b_u64, 0x3fec5fc673bdcac7_u64, 0x3fce666666666666_u64],
            0x3fdebe05e03d7c0c_u64,
        ),
        (
            "sphericalN#1#=\"0.95\" SphericalN_Power=\"3.7\" SphericalN_Dist=\"1.4\"",
            [-0.45, 0.85, 0.25],
            true,
            1012,
            [0xbfde0b0e5c6e9a7b_u64, 0x3fec5fc673bdcac7_u64, 0x3fce666666666666_u64],
            0x3fdebe05e03d7c0c_u64,
        ),
        (
            "sphericalN=\"0.95\" sphericalN_power=\"3.7\" sphericalN_dist=\"1.4\"",
            [0.0, 0.0, 0.25],
            true,
            1013,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fce666666666666_u64],
            0x3fbb2c75203658ea_u64,
        ),
        (
            "whorl=\"1.2\" whorl_inside=\"0.3\" whorl_outside=\"-0.45\"",
            [0.4, -0.3, 0.5],
            true,
            1014,
            [0x3fe2c21bac892522_u64, 0xbfc0613afb3b725c_u64, 0x3fe3333333333333_u64],
            0x3f49fc0a0033f814_u64,
        ),
        (
            "whorl=\"0.4\" whorl_inside=\"0.3\" whorl_outside=\"-0.45\"",
            [0.4, -0.3, 0.5],
            false,
            1015,
            [0xbfc354fb5e59477e_u64, 0xbfc0c830b7044ae4_u64, 0x0000000000000000_u64],
            0x3febec3f0277d87e_u64,
        ),
        (
            "shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
            [1.1, -0.8, 0.35],
            true,
            1016,
            [0x3ff00e5604189375_u64, 0xbfddf3b645a1cac1_u64, 0x3fd428f5c28f5c29_u64],
            0x3fd05c01fc20b804_u64,
        ),
        (
            "shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
            [-1.6, 0.4, -0.2],
            false,
            1017,
            [0xbff96a7ef9db22d1_u64, 0x3fe5e353f7ced918_u64, 0x0000000000000000_u64],
            0x3fe3b7bf01e76f7e_u64,
        ),
        (
            "eMotion=\"0.8\" eMotion_move=\"0.45\" eMotion_rotate=\"-0.6\"",
            [0.7, 0.5, 0.25],
            true,
            1018,
            [0x3fe86989c0a3e885_u64, 0x3fa2858aeb0106ef_u64, 0x3fc999999999999a_u64],
            0x3fe06280fea0c502_u64,
        ),
        (
            "eMotion=\"0.8\" eMotion_move=\"0.45\" eMotion_rotate=\"-0.6\"",
            [-0.3, -0.2, -0.4],
            false,
            1019,
            [0xbfe882d1ac27dad4_u64, 0xbfd687ee8bbb2f92_u64, 0x0000000000000000_u64],
            0x3fd7067e02ae0cfc_u64,
        ),
        (
            "butterfly=\"0.85\"",
            [-0.6, 0.45, 0.3],
            true,
            1020,
            [0xbfd46e0590d261fa_u64, 0x3fdea508593b92f8_u64, 0x3fd051eb851eb852_u64],
            0x3fe89700ff312e02_u64,
        ),
        (
            "butterfly=\"0.85\"",
            [0.0, 0.0, 0.3],
            false,
            1021,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x0000000000000000_u64],
            0x3fba75f80634ebf0_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_next) in cases {
        let (xyz, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "xyz mismatch for {attrs} at {input:?}");
        assert_eq!(next, exp_next, "rng mismatch for {attrs} at {input:?}");
    }

    // shredlin overwrites (assigns) pVarTP.x and pVarTP.y rather than adding, while still adding preserve_z.
    let (shred_over, _) = run_case(
        "linear3D=\"2\" shredlin=\"0.9\" shredlin_xdistance=\"0.75\" shredlin_xwidth=\"0.4\" shredlin_ydistance=\"1.25\" shredlin_ywidth=\"-0.6\"",
        [1.1, -0.8, 0.35],
        true,
        1016,
    );
    assert_eq!(shred_over[0], 0x3ff00e5604189375_u64);
    assert_eq!(shred_over[1], 0xbfddf3b645a1cac1_u64);
    assert_eq!(shred_over[2], (2.0_f64 * 0.35 + 0.9 * 0.35).to_bits());

    // whorl adds SMALL_EPSILON (1e-300) in getPrecalcSqrt(): pin (0, 0) at amount=1 and equality boundary amount=1e-300.
    let (whorl_zero, _) = run_case("whorl=\"1\"", [0.0, 0.0, 0.25], true, 1);
    assert_eq!(
        whorl_zero,
        [
            0x01a552b75f6a7b41_u64,
            0x01711d968c609ae7_u64,
            0x3fd0000000000000_u64,
        ]
    );
    let (whorl_eq, _) = run_case("whorl=\"1e-300\"", [0.0, 0.0, 0.25], true, 1);
    assert!(f64::from_bits(whorl_eq[0]).is_nan());
    assert!(f64::from_bits(whorl_eq[1]).is_nan());
    assert_eq!(whorl_eq[2], 0x01856e1fc2f8f359_u64);

    // bSwirl with temp == 0 early return leaves nonzero accumulator (including Z with preserve_z=true) untouched.
    let (bs_early, _) = run_case(
        "linear3D=\"1\" bSwirl=\"0.8\" bSwirl_in=\"0\" bSwirl_out=\"-15707961968.266365\"",
        [1.0e-10, 1.0, 0.35],
        true,
        1,
    );
    assert_eq!(
        bs_early,
        [
            0x3ddb7cdfd9d7bdbb_u64,
            0x3ff0000000000000_u64,
            0x3fd6666666666666_u64,
        ]
    );

    // bSwirl with tau == 0 and in != 0 produces NaN denominator (non-zero) and still adds preserve_z.
    let (bs_zero, _) = run_case(
        "bSwirl=\"0.8\" bSwirl_in=\"0.25\" bSwirl_out=\"-0.4\"",
        [0.0, 0.5, 0.35],
        true,
        1011,
    );
    assert!(f64::from_bits(bs_zero[0]).is_nan());
    assert!(f64::from_bits(bs_zero[1]).is_nan());
    assert_eq!(bs_zero[2], 0x3fd1eb851eb851eb_u64);

    // Primary sphericalN_power and sphericalN_dist override legacy SphericalN_Power/SphericalN_Dist aliases.
    let (sp_prim, _) = run_case(
        "sphericalN=\"0.95\" sphericalN_power=\"3.7\" SphericalN_Power=\"9\" sphericalN_dist=\"1.4\" SphericalN_Dist=\"9\"",
        [-0.45, 0.85, 0.25],
        true,
        1012,
    );
    assert_eq!(
        sp_prim,
        [
            0xbfde0b0e5c6e9a7b_u64,
            0x3fec5fc673bdcac7_u64,
            0x3fce666666666666_u64
        ]
    );

    // PostSmartCrop passes incoming non-finite XY through without aborting (allowing 1000-iter orbit recovery).
    let (sc_nonfin, _) = run_case(
        "linear3D=\"1\" post_smartcrop=\"1\" post_smartcrop_power=\"4\" post_smartcrop_radius=\"1\"",
        [f64::NAN, 0.0, 0.1],
        false,
        1,
    );
    assert!(f64::from_bits(sc_nonfin[0]).is_nan());

    // Early indexed-instance cap boundary: 128 accepted, 129 rejected.
    let loonie_128: String = (1..=128)
        .map(|i| format!("loonie#{i}#=\"0.01\""))
        .collect::<Vec<_>>()
        .join(" ");
    let loonie_129: String = (1..=129)
        .map(|i| format!("loonie#{i}#=\"0.01\""))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(crate::scene::parse(&base_tr.replacen(
        "linear3D=\"0.75\" bubble=\"0.25\"",
        &loonie_128,
        1
    ))
    .is_ok());
    assert!(crate::scene::parse(&base_tr.replacen(
        "linear3D=\"0.75\" bubble=\"0.25\"",
        &loonie_129,
        1
    ))
    .is_err());

    // Fail-closed guards (including JWildfire scanner delimiter edge cases).
    let explicit_close_sibling = base_tr
        .replacen("linear3D=\"0.75\"", "sphericalN=\"0.5\"", 1)
        .replacen(
            "linear3D=\"1\" post=\"1 0 0 1 0.00000001 0\" />",
            "linear3D=\"1\" post=\"1 0 0 1 0.00000001 0\"></xform>",
            1,
        );
    for bad in [
        explicit_close_sibling,
        base_tr.replace(
            "linear3D=\"0.75\"",
            "name=\"hello/>world\" sphericalN=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" bTransform_power=\"3\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" SphericalN_Power=\"4\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "sphericalN#1#=\"1\" SphericalN_Power#1#=\"4\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "loonie=\"0.5\" loonie_fx_priority=\"2\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "eyefish='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "linear3D='0.75' rays=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" bSwirl=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "whorl=\"0.5\" whorl_fx_priority=\"-2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "shredlin=\"0.5\" shredlin_xdistance=\"NaN\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "eMotion=\"0.5\" eMotion_rotate=\"Infinity\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "butterfly=\"0.5\" butterfly_fx_priority=\"2\"",
        ),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn pr5_post_pre_julia_complex_pin_java_bits_and_guards() {
    let base_tr = include_str!("../../../../fixtures/translation-only.flame");
    let run_case =
        |attrs: &str, input: [f64; 3], preserve_z: bool, seed: i64| -> ([u64; 3], bool, u64) {
            let xml = base_tr.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
            let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
            let mut xf = sc.layers.remove(0).transforms.remove(0);
            let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
            xf.affine = id;
            xf.affine_yz_zx = [id, id];
            xf.post = [id, id, id];
            xf.color = 0.0;
            xf.symmetry = 1.0;
            let mut rng = Marsaglia::seeded(seed);
            let mut st = VariationState::new(&xf, &mut rng);
            let mut p = Point {
                x: input[0],
                y: input[1],
                z: input[2],
                color: 0.0,
                palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
                material: 0.0,
                color_mods: [0.0; 4],
                hidden: false,
            };
            p.apply(&xf, &mut rng, &mut st, preserve_z);
            assert_eq!(st.abort_error, None);
            (
                [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
                p.hidden,
                rng.next().to_bits(),
            )
        };

    // Pinned Temurin 8u512-b09 JWildfire 9.20 reference bits across all 10 PR 5 variations.
    type Pr5Case<'a> = (&'a str, [f64; 3], bool, i64, [u64; 3], bool, u64);
    let cases: &[Pr5Case<'_>] = &[
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"3\"",
            [0.6, -0.8, 0.35],
            true,
            2001,
            [0xbfc728ba0fc4cf4c_u64, 0x3fea939f9879cd08_u64, 0x3fb962fc962fc963_u64],
            false,
            0x3fdcc8b458399169_u64,
        ),
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"-2\"",
            [-0.4, 0.5, -0.2],
            false,
            2002,
            [0xbfdd731c079c1e7c_u64, 0x3feea3077e145766_u64, 0xbfc53c04deece9f9_u64],
            false,
            0x3fc180dda02301bb_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\" post_rblur_center_y=\"-0.25\"",
            [0.8, 0.5, 0.2],
            true,
            2003,
            [0x3fdedf1738d43546_u64, 0x3fe42fdd3dc838a9_u64, 0x3fc999999999999a_u64],
            false,
            0x3fe869b749b0d36f_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\" post_rblur_center_y=\"-0.25\"",
            [0.2, -0.2, 0.2],
            true,
            2004,
            [0x3fc70a3d70a3d70b_u64, 0xbfc70a3d70a3d70b_u64, 0x3fc999999999999a_u64],
            false,
            0x3fd032db132065b6_u64,
        ),
        (
            "linear3D=\"1\" post_curl=\"0.85\" post_curl_c1=\"0.35\" post_curl_c2=\"-0.2\"",
            [-0.5, 0.7, 0.4],
            true,
            2005,
            [0xbfcec202d93ffbb7_u64, 0x3febee7cd8a0a3c2_u64, 0x3fd999999999999a_u64],
            false,
            0x3fa9741f5432e83f_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"1\" linear3D=\"1\"",
            [1.2, 0.5, 0.3],
            true,
            2006,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fd3333333333333_u64],
            true,
            0x3fdee3fb703dc7f7_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"1\" linear3D=\"1\"",
            [0.2, -0.1, 0.3],
            true,
            2007,
            [0x3fc851eb851eb852_u64, 0xbfbae147ae147ae2_u64, 0x3fd3333333333333_u64],
            false,
            0x3fedc970b43b92e1_u64,
        ),
        (
            "pre_circlecrop=\"0.9\" pre_circlecrop_radius=\"0.75\" pre_circlecrop_x=\"0.1\" pre_circlecrop_y=\"-0.15\" pre_circlecrop_scatter_area=\"0.4\" pre_circlecrop_zero=\"0\" linear3D=\"1\"",
            [1.2, 0.5, 0.3],
            true,
            2008,
            [0x3fe899e4e8f172dc_u64, 0x3fcf6270d77734c1_u64, 0x3fd3333333333333_u64],
            false,
            0x3fd60a3e402c147c_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"3\" julian2_dist=\"1.2\" julian2_a=\"0.9\" julian2_b=\"-0.2\" julian2_c=\"0.3\" julian2_d=\"1.1\" julian2_e=\"0.15\" julian2_f=\"-0.25\"",
            [0.5, -0.7, 0.3],
            true,
            2009,
            [0x3feb7f97706d7b6f_u64, 0xbfd054d00a66f0a6_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3fcefdc9d03dfb94_u64,
        ),
        (
            "linear3D=\"1\" post_log_tile2=\"0.8\" post_log_tile2_spreadx=\"1.5\" post_log_tile2_spready=\"2.5\" post_log_tile2_spreadz=\"0.75\"",
            [0.4, -0.6, 0.25],
            true,
            2010,
            [0x3fd47ae147ae147c_u64, 0x400c28f5c28f5c2a_u64, 0x3fc999999999999a_u64],
            false,
            0x3fda52d28934a5a5_u64,
        ),
        (
            "cpow=\"0.9\" cpow_r=\"1.25\" cpow_i=\"-0.35\" cpow_power=\"2.5\"",
            [-0.5, 0.8, 0.3],
            true,
            2011,
            [0x3ff286e610bdee50_u64, 0xbfcb8cdae442be4c_u64, 0x3fd147ae147ae148_u64],
            false,
            0x3fe2b7aa64256f55_u64,
        ),
        (
            "log=\"0.85\"",
            [-0.6, 0.8, 0.35],
            true,
            2012,
            [0x0000000000000000_u64, 0x3ffe1d4c4690c373_u64, 0x3fd30a3d70a3d70a_u64],
            false,
            0x3fab0fe090361fc1_u64,
        ),
        (
            "polar2=\"0.9\"",
            [0.45, -0.75, 0.25],
            true,
            2013,
            [0x3fe7d88647c2266a_u64, 0xbfa3a559e425f659_u64, 0x3fcccccccccccccd_u64],
            false,
            0x3fed96be08fb2d7c_u64,
        ),
        (
            "flux=\"0.8\" flux_spread=\"0.45\"",
            [0.35, -0.65, 0.4],
            true,
            2014,
            [0x3ffb5451a5dac414_u64, 0xbffdf088c08e9a31_u64, 0x3fd47ae147ae147c_u64],
            false,
            0x3fca0e07de341c10_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_hide, exp_next) in cases {
        let (xyz, hidden, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "xyz mismatch for {attrs} at {input:?}");
        assert_eq!(hidden, exp_hide, "hidden mismatch for {attrs} at {input:?}");
        assert_eq!(next, exp_next, "rng mismatch for {attrs} at {input:?}");
    }

    // Edge cases: non-unit log separating java_log vs fast_pow, near-pole post_curl (+1e-300),
    // negative-power cpow (floor vs trunc), julia3Dz origin & i32::MIN, julian2 negative & i32::MIN,
    // omitted post_rblur_center_y (default 1.0), chained pre_circlecrop hide->unhide, staged post_circlecrop hide,
    // and FastMath.round negative half-tie + log(0) behavior.
    let edge_cases: &[Pr5Case<'_>] = &[
        (
            "log=\"0.85\"",
            [0.83, 0.9, 0.35],
            true,
            3001,
            [0x3fc60473ed6fa813_u64, 0x3fe6767a968274bd_u64, 0x3fd30a3d70a3d70a_u64],
            false,
            0x3fd08f7a23a11ef4_u64,
        ),
        (
            "linear3D=\"1\" post_curl=\"1\" post_curl_c1=\"-1\" post_curl_c2=\"0\"",
            [1.0, 0.0, 0.2],
            true,
            3002,
            [0x0000000000000000_u64, 0x0000000000000000_u64, 0x3fc999999999999a_u64],
            false,
            0x3febd282eeb7a506_u64,
        ),
        (
            "cpow=\"0.9\" cpow_r=\"1.25\" cpow_i=\"-0.35\" cpow_power=\"-2.5\"",
            [-0.5, 0.8, 0.3],
            true,
            3003,
            [0x3fb6e3b652b827c9_u64, 0x3fe5d22939fa4a9f_u64, 0x3fd147ae147ae148_u64],
            false,
            0x3fe96fcce432df9a_u64,
        ),
        (
            "julia3Dz=\"0.85\" julia3Dz_power=\"-2147483648\"",
            [0.6, -0.8, 0.35],
            true,
            3005,
            [0xbf9633daeea4583b_u64, 0xbfeb30ef2900ab71_u64, 0x3de30a3d70a3d70a_u64],
            false,
            0x3fd832ac88306559_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"-3\" julian2_dist=\"1.2\"",
            [0.5, -0.7, 0.3],
            true,
            3006,
            [0xbfc7b8861e38e51d_u64, 0xbfec45ea9f896096_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3feedda7d83dbb50_u64,
        ),
        (
            "julian2=\"0.85\" julian2_power=\"-2147483648\" julian2_dist=\"1.2\"",
            [0.5, -0.7, 0.3],
            true,
            3007,
            [0xbfeb24242e5d939a_u64, 0x3fac9b25b2224a73_u64, 0x3fd051eb851eb852_u64],
            false,
            0x3fdcbb8d2839771a_u64,
        ),
        (
            "linear3D=\"1\" post_rblur=\"0.9\" post_rblur_strength=\"0.65\" post_rblur_offset=\"0.3\" post_rblur_center_x=\"0.15\"",
            [0.8, 0.5, 0.2],
            true,
            3008,
            [0x3fe4570273b3cfaf_u64, 0x3fcd5e4832749afe_u64, 0x3fc999999999999a_u64],
            false,
            0x3fe9f1f0ceb3e3e2_u64,
        ),
        (
            "pre_circlecrop=\"1\" pre_circlecrop_radius=\"0.5\" pre_circlecrop_zero=\"1\" \
             pre_circlecrop#1#=\"0.9\" pre_circlecrop#1#_radius=\"1\" pre_circlecrop#1#_x=\"0.2\" pre_circlecrop#1#_zero=\"1\" \
             linear3D=\"1\"",
            [1.0, 0.0, 0.3],
            true,
            3009,
            [0x3f947ae147ae1478_u64, 0x0000000000000000_u64, 0x3fd3333333333333_u64],
            false,
            0x3fd3434e1d26869c_u64,
        ),
    ];
    for &(attrs, input, pz, seed, exp_xyz, exp_hide, exp_next) in edge_cases {
        let (xyz, hidden, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "edge xyz mismatch for {attrs} at {input:?}");
        assert_eq!(
            hidden, exp_hide,
            "edge hidden mismatch for {attrs} at {input:?}"
        );
        assert_eq!(next, exp_next, "edge rng mismatch for {attrs} at {input:?}");
    }

    // julia3Dz at exact origin (0, 0, 0.3): x=0, y=0, z=NaN.
    let (j3z_orig, _, j3z_orig_next) = run_case(
        "julia3Dz=\"0.85\" julia3Dz_power=\"3\"",
        [0.0, 0.0, 0.3],
        true,
        3004,
    );
    assert_eq!(j3z_orig[0], 0);
    assert_eq!(j3z_orig[1], 0);
    assert!(f64::from_bits(j3z_orig[2]).is_nan());
    assert_eq!(j3z_orig_next, 0x3fcaaced403559da_u64);

    // Staged hide interaction: pre_circlecrop keeps point visible (inside radius 2), then post_circlecrop hides it (outside radius 0.5).
    let (staged_xyz, staged_hide, _) = run_case(
        "pre_circlecrop=\"1\" pre_circlecrop_radius=\"2\" pre_circlecrop_zero=\"1\" \
         linear3D=\"1\" post_circlecrop=\"1\" post_circlecrop_radius=\"0.5\" post_circlecrop_zero=\"1\"",
        [1.0, 0.0, 0.2],
        false,
        3010,
    );
    assert!(staged_hide);
    assert_eq!([staged_xyz[0], staged_xyz[1]], [0, 0]);

    // FastMath.round semantics used by post_log_tile2: half-ties round toward +inf (-0.5 -> 0, -1.5 -> -1)
    // and log(0) saturates to i64::MIN as f64.
    let fast_round = |val: f64| ((val + 0.5).floor() as i64) as f64;
    assert_eq!(fast_round(-0.5), 0.0);
    assert_eq!(fast_round(-1.5), -1.0);
    assert_eq!(fast_round(crate::java_log::log(0.0)), i64::MIN as f64);

    // julian2 with power=0 early-returns before consuming RNG or adding preserve_z.
    let (jn2_zero, _, jn2_next) = run_case(
        "linear3D=\"1\" julian2=\"0.85\" julian2_power=\"0\"",
        [0.5, -0.7, 0.3],
        true,
        2009,
    );
    let mut ref_rng = Marsaglia::seeded(2009);
    assert_eq!(
        jn2_zero,
        [0.5_f64.to_bits(), (-0.7_f64).to_bits(), 0.3_f64.to_bits()]
    );
    assert_eq!(jn2_next, ref_rng.next().to_bits());

    // Fail-closed guards (including comment-hidden scanner markers and indexed-instance isolation).
    for bad in [
        base_tr
            .replacen(
                "<xform ",
                "<!-- <xform weight=\"7\" linear3D=\"1\" /> -->\n  <xform ",
                1,
            )
            .replacen("linear3D=\"0.75\"", "log=\"0.5\"", 1),
        base_tr.replace("linear3D=\"0.75\"", "julia3Dz=\"0.5\""),
        base_tr.replace("linear3D=\"0.75\"", "julia3Dz=\"0.5\" julia3Dz_power=\"0\""),
        base_tr.replace("linear3D=\"0.75\"", "julian2=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "julian2=\"0.5\" julian2_power=\"3\" julian2#1#=\"0.5\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_curl#1#_c1=\"0.2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "flux#1#=\"0.5\" flux#1#_fx_priority=\"2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" linear3D=\"0.75\" post_log_tile2#1#=\"1\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_rblur=\"1\" post_rblur_fx_priority=\"0\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" post_curl_c1=\"0.2\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "linear3D=\"0.75\" pre_circlecrop=\"1\" pre_circlecrop_fx_priority=\"0\"",
        ),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "wfield_type=\"IMAGE_MAP\" linear3D=\"0.75\" post_log_tile2=\"1\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "cpow='0.5'"),
        base_tr.replace("linear3D=\"0.75\"", "linear3D='0.75' log=\"0.5\""),
        base_tr.replace(
            "linear3D=\"0.75\"",
            "polar2=\"0.5\" polar2_fx_priority=\"2\"",
        ),
        base_tr.replace("linear3D=\"0.75\"", "flux=\"0.5\" flux_spread=\"NaN\""),
    ] {
        assert!(crate::scene::parse(&bad).is_err(), "expected err: {bad}");
    }
}

#[test]
fn longtail_solid_batch_pins_java_bits_and_guards() {
    let base = include_str!("../../../../fixtures/solid-waves22.flame")
        .replace(" sld_render_shadow_type=\"FAST\"", "");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let ordinary = include_str!("../../../../fixtures/translation-only.flame");
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };

    let run_xml = |attrs: &str, preserve_z: bool, input: [f64; 3]| -> ([u64; 3], u64, u64) {
        let xml = base
            .replace(
                "preserve_z=\"1\"",
                if preserve_z {
                    "preserve_z=\"1\""
                } else {
                    "preserve_z=\"0\""
                },
            )
            .replacen("linear3D=\"1\"", attrs, 1);
        let mut scene = parse_solid(&xml).unwrap_or_else(|e| panic!("failed parsing {attrs}: {e}"));
        let mut xf = scene.layers.remove(0).transforms.remove(2);
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = identity;
        xf.affine_yz_zx = [identity, identity];
        xf.post = [identity, identity, identity];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(741103597);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut pt = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.25,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        pt.apply(&xf, &mut rng, &mut st, preserve_z);
        (
            [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
            pt.color.to_bits(),
            rng.next().to_bits(),
        )
    };

    // 1. Pin all 10 PR 3 variations (15 modes/priorities) bit-for-bit against JWildfire 9.20.
    assert_eq!(
        run_xml(
            "bwrands=\"0.8\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"1.0\" bwrands_petals_chance=\"0.0\" bwrands_inner_twist=\"0.3\" bwrands_outer_twist=\"-0.2\"",
            true,
            [0.45, 0.55, 0.8],
        ),
        (
            [0x3fe6490288bb62d5, 0x3fe32ca69bc97327, 0x3fe47ae147ae147c],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "bwrands=\"0.8\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"0.0\" bwrands_petals_chance=\"1.0\" bwrands_minpetals=\"4\" bwrands_maxpetals=\"9\"",
            true,
            [0.45, 0.55, 0.8],
        ),
        (
            [0x3fe565be6e674ba7, 0x3fe16baae726476c, 0x3fe47ae147ae147c],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" bwrands=\"0.7\" bwrands_fx_priority=\"1\" bwrands_cellsize=\"1.0\" bwrands_loonie_chance=\"0.0\" bwrands_petals_chance=\"0.0\" bwrands_gain=\"1.5\" bwrands_space=\"0.2\"",
            true,
            [0.9, 1.1, 0.8],
        ),
        (
            [0x3feca32d83ab8ec4, 0x3fee6eb2dd845076, 0x3fe5c28f5c28f5c2],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "juliascope=\"0.85\" juliascope_power=\"3\" juliascope_dist=\"1.25\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0xbfe1d9d6f6ef9399, 0xbfdf49a5d57c41e1, 0x3fe5c28f5c28f5c3],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "voron=\"0.4\" voron_k=\"2.75\" voron_step=\"0.51\" voron_num=\"3\" voron_xseed=\"5\" voron_yseed=\"7\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc7f915bba46d0d, 0xbfc39a3d6f24e6a5, 0x3fd47ae147ae147c],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" voron=\"0.4\" voron_fx_priority=\"1\" voron_k=\"2.75\" voron_step=\"0.51\" voron_num=\"3\" voron_xseed=\"5\" voron_yseed=\"7\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd0e88206223352, 0xbfe06f8046d9b3fe, 0x3fe1eb851eb851ec],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "dc_cube=\"0.75\" dc_cube_c1=\"0.15\" dc_cube_c2=\"0.28\" dc_cube_c3=\"0.35\" dc_cube_c4=\"0.45\" dc_cube_c5=\"0.55\" dc_cube_c6=\"0.65\" dc_cube_x=\"1.2\" dc_cube_y=\"0.8\" dc_cube_z=\"1.5\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3feccccccccccccc, 0x3fd35334c1d9d99d, 0x3feb4a17777e942f],
            0x3fd1eb851eb851ec,
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_xml(
            "split=\"0.7\" split_xsize=\"0.45\" split_ysize=\"0.65\"",
            true,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd1eb851eb851eb, 0xbfdae147ae147ae1, 0x3fe1eb851eb851eb],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "hypertile3D1=\"0.78\" hypertile3D1_p=\"4\" hypertile3D1_q=\"5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc06e0f476c941b, 0xbfe81374b7d47665, 0x3fd06e0ebcd98f0e],
            0x3fd0000000000000,
            0x3fec20edfc3841dc,
        )
    );
    assert_eq!(
        run_xml(
            "bubble2=\"-0.412\" bubble2_x=\"1.2\" bubble2_y=\"0.9\" bubble2_z=\"0.35\"",
            false,
            [0.4, -0.6, -0.8],
        ),
        (
            [0xbfc39f691d62ec53, 0x3fc61356410f49df, 0x3fe205f347b975bb],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"0.6\" pre_wave3D_wf_phase=\"0.25\" pre_wave3D_wf_damping=\"0.05\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd84aa359b131b8, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"3\" pre_wave3D_wf_wavelen=\"0.6\" pre_wave3D_wf_phase=\"0.25\" pre_wave3D_wf_damping=\"0.05\" pre_wave3D_wf_centre_x=\"0.1\" pre_wave3D_wf_centre_y=\"-0.2\" pre_wave3D_wf_centre_z=\"0.15\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fd2403d5aeb210a, 0xbfda77c946064e2e, 0x3fe2b486bc1852b9],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.948\" pre_wave3D_wf_fx_priority=\"1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"2.78\" pre_wave3D_wf_phase=\"0.0\" pre_wave3D_wf_damping=\"0.01\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "curl_sp=\"1.0\" curl_sp_pow=\"0.94\" curl_sp_c1=\"-0.01\" curl_sp_c2=\"0.03\" curl_sp_sx=\"0.1\" curl_sp_sy=\"-0.05\" curl_sp_dc=\"0.4\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fe0722fe18b8e19, 0xbfe55fffbd1d54a4, 0x3ff0329b196a48cc],
            0x3fd20cdeb5150f9e,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"0.9\" post_zscale_wf_fx_priority=\"0\" post_zscale_wf_ztranslate=\"0.25\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fe4cccccccccccd],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"0.9\" post_zscale_wf_fx_priority=\"1\" post_zscale_wf_ztranslate=\"0.25\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0xbfd3333333333333, 0x3fe3851eb851eb86],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    // Zero wavelength in pre_wave3D_wf canonicalizes NaN to Java's positive quiet NaN (0x7ff8...).
    assert_eq!(
        run_xml(
            "pre_wave3D_wf=\"0.9\" pre_wave3D_wf_fx_priority=\"-1\" pre_wave3D_wf_axis=\"2\" pre_wave3D_wf_wavelen=\"0.0\" pre_wave3D_wf_phase=\"0.0\" pre_wave3D_wf_damping=\"0.0\" linear3D=\"0.5\"",
            false,
            [0.4, -0.6, 0.8],
        ),
        (
            [0x3fc999999999999a, 0x7ff8000000000000, 0x3fd999999999999a],
            0x3fd0000000000000,
            0x3fe80d55fb701aac,
        )
    );
    // bwrands with preserve_z=false leaves accumulated -0.0 untouched (matching Java).
    assert_eq!(
        run_xml(
            "post_zscale_wf=\"-0.0\" post_zscale_wf_ztranslate=\"-0.0\" bwrands=\"0.8\" bwrands_cellsize=\"1.0\"",
            false,
            [0.45, 0.55, 0.8],
        )
        .0[2],
        (-0.0_f64).to_bits()
    );

    // 2. Fail-closed guards: juliascope missing/zero power, bad priorities, FAST/ordinary/weighted/non-canonical/orphan params.
    for bad in [
        base.replacen("linear3D=\"1\"", "juliascope=\"0.5\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "juliascope=\"0.5\" juliascope_power=\"0\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "linear3D=\"0.5\" pre_wave3D_wf=\"0.5\" pre_wave3D_wf_fx_priority=\"0\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "bwrands=\"0.5\" bwrands_fx_priority=\"-2\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "voron=\"0.5\" voron_fx_priority=\"-2\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "dc_cube=\"0.5\" dc_cube_fx_priority=\"2\"",
            1,
        ),
        base.replacen("linear3D=\"1\"", "split=\"0.5\" split_fx_priority=\"2\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "hypertile3D1=\"0.5\" hypertile3D1_fx_priority=\"2\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "bubble2=\"0.5\" bubble2_fx_priority=\"2\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "curl_sp=\"0.5\" curl_sp_fx_priority=\"2\"",
            1,
        ),
        base.replacen(
            "linear3D=\"1\"",
            "post_zscale_wf=\"0.5\" post_zscale_wf_fx_priority=\"-2\"",
            1,
        ),
        base.replace(
            "sld_render_enabled=\"1\"",
            "sld_render_enabled=\"1\" sld_render_shadow_type=\"BOGUS\"",
        )
        .replacen("linear3D=\"1\"", "bwrands=\"0.5\"", 1),
        base.replacen(
            "linear3D=\"1\"",
            "wfield_type=\"IMAGE_MAP\" voron=\"0.5\"",
            1,
        ),
        base.replacen("linear3D=\"1\"", "dc_cube='0.5'", 1),
        base.replacen("linear3D=\"1\"", "linear3D=\"1\" curl_sp_pow=\"1.2\"", 1),
    ] {
        assert!(parse_solid(&bad).is_err(), "expected err for: {bad}");
    }
    for ordinary_ok in [
        "bwrands=\"0.5\"",
        "juliascope=\"0.5\" juliascope_power=\"2\"",
        "voron=\"0.5\"",
        "dc_cube=\"0.5\"",
        "split=\"0.5\"",
        "hypertile3D1=\"0.5\"",
        "bubble2=\"0.5\"",
        "pre_wave3D_wf=\"0.5\"",
        "curl_sp=\"0.5\"",
        "post_zscale_wf=\"0.5\"",
    ] {
        assert!(
            parse_ordinary(&ordinary.replace(
                "linear3D=\"0.75\"",
                &format!("{ordinary_ok} linear3D=\"0.75\"")
            ))
            .is_ok(),
            "expected ordinary ok for: {ordinary_ok}"
        );
    }
}

#[test]
fn shadowed_3d_cluster_pins_java_bits_and_guards() {
    let base = include_str!("../../../../fixtures/solid-waves22.flame");
    let ordinary = include_str!("../../../../fixtures/translation-only.flame");
    let parse_solid = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            true,
            |k, _| k.starts_with("sld_") || k.starts_with("post_bokeh_"),
        )
    };
    let parse_ordinary = |xml: &str| {
        let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        crate::scene::parse_still_root(
            doc.root_element(),
            crate::scene::StillContract::LINUX_CORPUS,
            false,
            |_, _| false,
        )
    };
    let eval_steps = |var_attrs: &str,
                      seed: i64,
                      pz: bool,
                      init_col: f64,
                      steps: usize|
     -> Vec<([u64; 3], u64, u64)> {
        let xml = base
            .replace(
                "preserve_z=\"1\"",
                if pz {
                    "preserve_z=\"1\""
                } else {
                    "preserve_z=\"0\""
                },
            )
            .replacen("linear3D=\"1\"", var_attrs, 1);
        let mut scene =
            parse_solid(&xml).unwrap_or_else(|e| panic!("parse failed for {var_attrs}: {e}"));
        let mut t = scene.layers.remove(0).transforms.remove(2);
        let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        t.affine = [0.8, -0.2, 0.3, 0.9, 0.15, -0.25];
        t.affine_yz_zx = [identity, identity];
        t.post = [identity, identity, identity];
        t.color = 0.0;
        t.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(&t, &mut rng);
        state.affine = AffinePath::Identity;
        let mut out = Vec::with_capacity(steps);
        for _ in 0..steps {
            let mut pt = Point {
                hidden: false,
                palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
                x: 0.3,
                y: -0.4,
                z: 0.5,
                color: init_col,
                material: 0.0,
                color_mods: [0.0; 4],
            };
            pt.apply(&t, &mut rng, &mut state, pz);
            let next = rng.next().to_bits();
            out.push((
                [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
                pt.color.to_bits(),
                next,
            ));
        }
        out
    };

    // 1. mobiq
    let mobiq_out = eval_steps(
        r#"mobiq="0.85" mobiq_qat="1.1" mobiq_qax="0.2" mobiq_qay="-0.3" mobiq_qaz="0.4" mobiq_qbt="-0.1" mobiq_qbx="0.5" mobiq_qby="0.2" mobiq_qbz="-0.2" mobiq_qct="0.3" mobiq_qcx="-0.4" mobiq_qcy="0.1" mobiq_qcz="0.25" mobiq_qdt="0.9" mobiq_qdx="0.15" mobiq_qdy="-0.2" mobiq_qdz="0.35""#,
        103,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mobiq_out[0],
        (
            [0x3fd54dc2cf307fb8, 0xbfb8b9c0f077f513, 0x3fdd9e847565083b],
            0,
            0x3fca3f0067347e01
        )
    );

    // 2. mobius3D_with_inverse (normalize=1 and normalize=0, 2 draws each)
    let m3d_n1 = eval_steps(
        r#"mobius3D_with_inverse="0.65" mobius3D_with_inverse_a_re="1.8" mobius3D_with_inverse_a_im="0.2" mobius3D_with_inverse_aj="-0.1" mobius3D_with_inverse_ak="0.15" mobius3D_with_inverse_b_re="0.3" mobius3D_with_inverse_b_im="-0.9" mobius3D_with_inverse_bj="0.2" mobius3D_with_inverse_bk="-0.05" mobius3D_with_inverse_c_re="-0.2" mobius3D_with_inverse_c_im="-0.8" mobius3D_with_inverse_cj="0.15" mobius3D_with_inverse_ck="0.1" mobius3D_with_inverse_d_re="0.4" mobius3D_with_inverse_d_im="0.3" mobius3D_with_inverse_dj="-0.2" mobius3D_with_inverse_dk="0.05" mobius3D_with_inverse_normalize="1""#,
        105,
        true,
        0.0,
        2,
    );
    assert_eq!(
        m3d_n1[0],
        (
            [0xc007dba40a517d82, 0x3ff50f42bf6d9264, 0x400012355bdc1d0b],
            0,
            0x3fdad7949835af29
        )
    );
    assert_eq!(
        m3d_n1[1],
        (
            [0x3fa4b92c347d582a, 0x3fcaeda3bfd4aa79, 0xbf99ccf7626c3903],
            0,
            0x3fe582cef02b059e
        )
    );
    let m3d_n0 = eval_steps(
        r#"mobius3D_with_inverse="0.65" mobius3D_with_inverse_a_re="1.8" mobius3D_with_inverse_a_im="0.2" mobius3D_with_inverse_aj="-0.1" mobius3D_with_inverse_ak="0.15" mobius3D_with_inverse_b_re="0.3" mobius3D_with_inverse_b_im="-0.9" mobius3D_with_inverse_bj="0.2" mobius3D_with_inverse_bk="-0.05" mobius3D_with_inverse_c_re="-0.2" mobius3D_with_inverse_c_im="-0.8" mobius3D_with_inverse_cj="0.15" mobius3D_with_inverse_ck="0.1" mobius3D_with_inverse_d_re="0.4" mobius3D_with_inverse_d_im="0.3" mobius3D_with_inverse_dj="-0.2" mobius3D_with_inverse_dk="0.05" mobius3D_with_inverse_normalize="0""#,
        104,
        true,
        0.0,
        2,
    );
    assert_eq!(
        m3d_n0[0],
        (
            [0x3fa6dcc7d5503924, 0x3fce9166453c793b, 0x3f895b56f6e7a71b],
            0,
            0x3fefcfa4203f9f48
        )
    );
    assert_eq!(
        m3d_n0[1],
        (
            [0xbff81168b2c8ca46, 0x3fec72d22ddea62e, 0x3ffe1b7b930c1428],
            0,
            0x3fed78561c3af0ac
        )
    );

    // 3. mobiusN (power=2.4, power clamp |0.3|->1.0, and post priority 1)
    let mn_24 = eval_steps(
        r#"mobiusN="0.9" mobiusN_power="2.4" mobiusN_dist="1.25""#,
        106,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mn_24[0],
        (
            [0x3fd7c6d9bba2001d, 0xbfe1b022d61571ff, 0x3fdccccccccccccd],
            0,
            0x3fc5621d202ac43a
        )
    );
    let mn_cl = eval_steps(
        r#"mobiusN="0.9" mobiusN_power="0.3" mobiusN_dist="1.0""#,
        107,
        false,
        0.0,
        1,
    );
    assert_eq!(
        mn_cl[0],
        (
            [0x3fa885c9dc5b9e10, 0xbfe54e4102156011, 0],
            0,
            0x3fe81d18dc303a32
        )
    );
    let mn_post = eval_steps(
        r#"linear3D="1" mobiusN="0.9" mobiusN_fx_priority="1" mobiusN_power="2.4" mobiusN_dist="1.25""#,
        106,
        true,
        0.0,
        1,
    );
    assert_eq!(
        mn_post[0],
        (
            [0x3fe57d06776a99a8, 0xbfee7cefa2e23ecc, 0x3fee666666666666],
            0,
            0x3fc5621d202ac43a
        )
    );
    {
        let origin_xml = base.replacen(
            "linear3D=\"1\"",
            r#"mobiusN="1.0" mobiusN_re_a="1" mobiusN_re_b="0" mobiusN_re_c="0" mobiusN_re_d="1" mobiusN_im_a="0" mobiusN_im_b="0" mobiusN_im_c="0" mobiusN_im_d="0" mobiusN_power="4" mobiusN_dist="-0.25""#,
            1,
        );
        let mut sc = parse_solid(&origin_xml).unwrap();
        let mut xf = sc.layers.remove(0).transforms.remove(2);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        let mut rng = Marsaglia::seeded(107);
        let mut st = VariationState::new(&xf, &mut rng);
        st.affine = AffinePath::Identity;
        let mut pt = Point {
            hidden: false,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        pt.apply(&xf, &mut rng, &mut st, false);
        assert_eq!(
            (
                [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()],
                rng.next().to_bits()
            ),
            (
                [0x81a56e1fc2f8f694, 0x00000000017a38b7, 0],
                0x3fe81d18dc303a32
            )
        );
    }

    // 4. square3D
    let sq3d = eval_steps(r#"square3D="1.25""#, 108, true, 0.0, 1);
    assert_eq!(
        sq3d[0],
        (
            [0xbfdbaf8043675f00, 0x3fc998ebd0d331d7, 0x3fe38234373f0468],
            0,
            0x3fde6b72d7bcd6e6
        )
    );

    // 5. truchet_ae (explicit angle stateful 3 steps + omitted angle matches copied-flame cosang=1 + reinit lifecycle + min-seed)
    let tae_steps = eval_steps(
        r#"truchet_ae="0.8" truchet_ae_seed="7" truchet_ae_step="0.45" truchet_ae_width="0.3" truchet_ae_angle="0.25" truchet_ae_layout="2" truchet_ae_style="3""#,
        109,
        true,
        0.0,
        3,
    );
    assert_eq!(
        tae_steps[0],
        (
            [0xbff0000000000000, 0x3ff0000000000000, 0x3fd999999999999a],
            0x3fe0000000000000,
            0x3fb2d01fe025a040
        )
    );
    assert_eq!(
        tae_steps[1],
        (
            [0xbff8000000000000, 0x3ff8000000000000, 0x3fd999999999999a],
            0x3fe8000000000000,
            0x3fcd00c8ff3a0192
        )
    );
    assert_eq!(
        tae_steps[2],
        (
            [0xbfd0000000000000, 0x3fd0000000000000, 0x3fd999999999999a],
            0x3fec000000000000,
            0x3fd46d8b1e28db16
        )
    );
    let tae_omit = eval_steps(
        r#"truchet_ae="0.8" truchet_ae_layout="0" truchet_ae_style="5""#,
        110,
        false,
        0.0,
        1,
    );
    assert_eq!(
        tae_omit[0],
        (
            [0x3ff0000000000000, 0x3ffb333333333333, 0],
            0x3fe0000000000000,
            0x3fe06a8d9820d51b
        )
    );
    {
        let xml = base.replacen(
            "linear3D=\"1\"",
            r#"truchet_ae="0.8" truchet_ae_seed="-2147483648" truchet_ae_step="0.8" truchet_ae_layout="0" truchet_ae_style="0""#,
            1,
        );
        let sc = parse_solid(&xml).unwrap();
        let xf = &sc.layers[0].transforms[2];
        match xf.variations[0].kind {
            VariationKind::TruchetAE(tae) => {
                assert_eq!(tae.seed, i32::MIN);
                assert_eq!(tae.cosang, 1.0);
                assert_eq!(tae.sinang, 0.0);
            }
            _ => panic!("expected TruchetAE"),
        }
        let mut rng = Marsaglia::seeded(109);
        let mut st = VariationState::new(xf, &mut rng);
        st.truchet_ae[0].1 = [1.0, 2.0, 0.3, 0.4];
        st.reinit(xf, &mut rng, false, &|| false);
        assert_eq!(st.truchet_ae[0].1, [1.0, 2.0, 0.3, 0.4]);
        st.reinit(xf, &mut rng, true, &|| false);
        assert_eq!(st.truchet_ae[0].1, [0.0; 4]);
    }

    // 6. dc_carpet3D (direct unit check with exact affine input (0.3, -0.4, 0.5) matching Java probe)
    let dcc1 = eval_steps(
        r#"dc_carpet3D="0.75" dc_carpet3D_origin="0.7" dc_carpet3D_stretch_x="1.2" dc_carpet3D_stretch_y="0.9" dc_carpet3D_scale_x="0.8" dc_carpet3D_scale_y="1.1" dc_carpet3D_scale_z="0.5" dc_carpet3D_offset_z="0.1" dc_carpet3D_reset_z="0" dc_carpet3D_sides="1""#,
        101,
        true,
        0.4,
        1,
    );
    assert_eq!(
        dcc1[0],
        (
            [0xbfe26e978d4fdf3b, 0xbff05e353f7ced93, 0x3fe47391beaa80bd],
            0x3fc999999999999a,
            0x3fd54e28c02a9c52
        )
    );
    let dcc2 = eval_steps(
        r#"dc_carpet3D="0.75" dc_carpet3D_reset_z="1" dc_carpet3D_scale_z="0.6" dc_carpet3D_offset_z="-0.2""#,
        102,
        true,
        0.35,
        1,
    );
    assert_eq!(
        dcc2[0],
        (
            [0x3ff070a3d70a3d70, 0x3f970a3d70a3d710, 0xbfb851eb851eb853],
            0x3fc6666666666666,
            0x3fe3d9dd8727b3bb
        )
    );

    // 7. Admission across OFF, FAST, SMOOTH + fail-closed guards (priority overrides, orphans, weighting, non-canonical, ordinary)
    for v in [
        r#"dc_carpet3D="0.5""#,
        r#"mobiq="0.5""#,
        r#"mobius3D_with_inverse="0.5""#,
        r#"mobiusN="0.5""#,
        r#"linear3D="1" mobiusN="0.5" mobiusN_fx_priority="1""#,
        r#"square3D="0.5""#,
        r#"truchet_ae="0.5""#,
    ] {
        for sh in ["OFF", "FAST", "SMOOTH"] {
            let ok = base
                .replacen(
                    r#"sld_render_shadow_type="FAST""#,
                    &format!(r#"sld_render_shadow_type="{sh}""#),
                    1,
                )
                .replacen(r#"linear3D="1""#, v, 1);
            assert!(parse_solid(&ok).is_ok(), "expected ok for {sh} {v}");
        }
        let ord_attr = if v.contains("linear3D=") {
            v.to_string()
        } else {
            format!("{v} linear3D=\"0.75\"")
        };
        assert!(
            parse_ordinary(&ordinary.replace("linear3D=\"0.75\"", &ord_attr)).is_ok(),
            "ordinary must accept {v}"
        );
    }
    for bad in [
        r#"dc_carpet3D="0.5" dc_carpet3D_fx_priority="2""#,
        r#"mobiq="0.5" mobiq_fx_priority="2""#,
        r#"mobius3D_with_inverse="0.5" mobius3D_with_inverse_fx_priority="2""#,
        r#"mobiusN="0.5" mobiusN_fx_priority="-2""#,
        r#"square3D="0.5" square3D_fx_priority="2""#,
        r#"truchet_ae="0.5" truchet_ae_fx_priority="2""#,
        r#"linear3D="1" dc_carpet3D_origin="0.5""#,
        r#"linear3D="1" mobiq_qat="1.0""#,
        r#"linear3D="1" mobius3D_with_inverse_a_re="1.0""#,
        r#"linear3D="1" mobiusN_power="2.0""#,
        r#"linear3D="1" truchet_ae_seed="1""#,
        r#"wfield_type="IMAGE_MAP" mobiq="0.5""#,
        "square3D='0.5'",
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }
}

#[test]
fn pr2_quick_wins_pin_java_bits_and_guards() {
    use crate::scene::{parse, StillContract};

    let parse_solid = |xml: &str| crate::solid_still::prepare(xml, StillContract::LINUX_CORPUS);
    let eval_auger = |attrs: &str, init: [f64; 3]| -> [u64; 3] {
        let xml = format!(
            r#"<flame size="160 120" scale="25" center="0 0" preserve_z="1"><xform weight="1" color="0" symmetry="1" {attrs} coefs="1 0 0 1 0 0"/><palette count="256" format="RGB">{}</palette></flame>"#,
            "FFFFFF".repeat(256)
        );
        let sc = parse(&xml).unwrap();
        let xf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(1);
        let mut vs = VariationState::new(xf, &mut rng);
        let mut pt = Point {
            x: init[0],
            y: init[1],
            z: init[2],
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            hidden: false,
        };
        pt.apply(xf, &mut rng, &mut vs, true);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    // Auger normal (fx_priority="0" / omitted) with preserve_z=1 matches Java 9.20 reference bits.
    let norm_bits = eval_auger(
        r#"auger="0.85" auger_freq="2.35" auger_weight="0.65" auger_sym="-0.4" auger_scale="1.75""#,
        [0.7, -1.2, 0.45],
    );
    let expected_nx = f64::from_bits(0x3fe9c2b6dd68cb60) - 0.1;
    let expected_ny = f64::from_bits(0xbfb3a3beb901f98b) + 0.2;
    let expected_nz = f64::from_bits(0x3fe5d70a3d70a3d7) - 0.3;
    assert!((f64::from_bits(norm_bits[0]) - expected_nx).abs() <= 1e-15);
    assert!((f64::from_bits(norm_bits[1]) - expected_ny).abs() <= 1e-15);
    assert!((f64::from_bits(norm_bits[2]) - expected_nz).abs() <= 1e-15);

    // Auger post (fx_priority="1") after linear3D="1" matches exact Java 9.20 bits.
    let post_bits = eval_auger(
        r#"linear3D="1" auger="0.85" auger_fx_priority="1" auger_freq="2.35" auger_weight="0.65" auger_sym="-0.4" auger_scale="1.75""#,
        [0.7, -1.2, 0.45],
    );
    assert_eq!(
        post_bits,
        [0x3ff67af5084dff4a, 0xbff13a3beb901f98, 0x3feaa3d70a3d70a4]
    );

    // Parser guards for inert de_filter_*, auger (-1/0/1 + #N# + finalxform), and multi-layer solid jwf-flame.
    let ord = include_str!("../../../../fixtures/adaptive-mitchell.flame");
    let with_de = ord.replacen(
        "<flame ",
        r#"<flame de_filter_amount="0.5" de_filter_curve="0.4" de_filter_adjust="0.2" "#,
        1,
    );
    assert!(parse(&with_de).is_ok());
    assert!(parse(&ord.replacen("<flame ", r#"<flame de_filter_amount='0.5' "#, 1)).is_err());
    assert!(parse(&ord.replacen("<flame ", r#"<flame de_filter_curve="NaN" "#, 1)).is_err());

    let with_auger = ord.replacen(
        r#"linear3D="1""#,
        r#"auger="0.4" auger_freq="2.1" auger#1#="0.2" auger#1#_fx_priority="1" auger#1#_sym="-0.3""#,
        1,
    );
    assert!(parse(&with_auger).is_ok());
    let bad_auger_prio = ord.replacen(r#"linear3D="1""#, r#"auger="0.4" auger_fx_priority="2""#, 1);
    assert!(parse(&bad_auger_prio).is_err());

    // Multi-layer solid jwf-flame parses cleanly with canonical_solid_xml (including XML entities in name).
    let solid = include_str!("../../../../fixtures/solid-waves22.flame");
    let body_start = solid.find('>').unwrap() + 1;
    let body_end = solid.rfind("</flame>").unwrap();
    let header = solid[..body_start - 1]
        .replacen("<flame ", "<jwf-flame ", 1)
        .replace(" smooth_gradient=\"1\"", "");
    let inner = &solid[body_start..body_end];
    let jwf_solid = format!(
        "{}>\n  <layer weight=\"1\" visible=\"1\" density=\"1\" smooth_gradient=\"1\">\n{}\n  </layer>\n</jwf-flame>",
        header,
        inner,
    );
    assert!(parse_solid(&jwf_solid).is_ok());
    let jwf_entity_name = jwf_solid.replacen(r#"name=""#, r#"name="A&amp;B "#, 1);
    assert!(parse_solid(&jwf_entity_name).is_ok());
    let jwf_bad_quote = jwf_solid.replacen("<jwf-flame ", "<jwf-flame cam_dof='0' ", 1);
    assert!(parse_solid(&jwf_bad_quote).is_err());
}

#[test]
fn pr3_cluster_a_pins_java_bits_and_guards() {
    use crate::scene::{parse, StillContract};

    let eval_one = |attrs: &str, seed: i64, init: [f64; 3]| -> [u64; 3] {
        let xml = format!(
            r#"<flame size="160 120" scale="25" center="0 0" preserve_z="1"><xform weight="1" color="0" symmetry="1" {attrs} coefs="1 0 0 1 0 0"/><palette count="256" format="RGB">{}</palette></flame>"#,
            "FFFFFF".repeat(256)
        );
        let sc = parse(&xml).unwrap();
        let xf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(seed);
        let mut vs = VariationState::new(xf, &mut rng);
        let mut pt = Point {
            x: init[0],
            y: init[1],
            z: init[2],
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            hidden: false,
        };
        pt.apply(xf, &mut rng, &mut vs, true);
        [pt.x.to_bits(), pt.y.to_bits(), pt.z.to_bits()]
    };

    assert_eq!(
        eval_one(r#"polar="0.85""#, 42, [0.7, -1.2, 0.45]),
        [0x3fe6a0bf21a1643a, 0x3fd52cc5f044ebbc, 0x3fd87ae147ae147b]
    );
    assert_eq!(
        eval_one(r#"polar="0.85""#, 42, [0.0, 0.0, 0.5]),
        [0x0000000000000000, 0xbfeb333333333333, 0x3fdb333333333333]
    );
    assert_eq!(
        eval_one(
            r#"linear3D="1" post_ztranslate_wf="-0.35""#,
            42,
            [0.7, -1.2, 0.45]
        ),
        [0x3fe6666666666666, 0xbff3333333333333, 0x3fb999999999999c]
    );
    assert_eq!(
        eval_one(r#"acosech="0.75""#, 101, [0.7, -1.2, 0.45]),
        [0x3fe348e3dc1bc33c, 0x3fd2be793c6fd43b, 0x3fd599999999999a]
    );
    assert_eq!(
        eval_one(r#"arch="0.65""#, 102, [0.7, -1.2, 0.45]),
        [0x3fe3c7eaeab61d99, 0xbffe6c404a4890ae, 0x3fd2b851eb851eb9]
    );
    assert_eq!(
        eval_one(
            r#"lazyTravis="0.6" lazyTravis_spin_in="1.2" lazyTravis_spin_out="-0.7" lazyTravis_space="0.8""#,
            42,
            [0.7, -1.2, 0.45]
        ),
        [0xbff3333333333333, 0x3fd0a3d70a3d70a0, 0x3fd147ae147ae148]
    );
    assert_eq!(
        eval_one(
            r#"lazyTravis="0.6" lazyTravis_spin_in="1.2" lazyTravis_spin_out="-0.7" lazyTravis_space="0.8""#,
            42,
            [-0.35, 0.25, 0.45]
        ),
        [0x3fcae147ae147ae1, 0x3f926e978d4fdf2d, 0x3fd147ae147ae148]
    );
    let pt_pre = eval_one(
        r#"linear3D="1" post_trig="0.8" post_trig_reciprocalpow="1.1" post_trig_log_dividepow="0.4" post_trig_sqrtpow="0.7" post_trig_exppow="0.5" post_trig_logpow="0.6""#,
        103,
        [0.7, -1.2, 0.45],
    );
    let pt_all = eval_one(
        r#"linear3D="1" post_trig="0.7" post_trig_reciprocalpow="0.8" post_trig_asinhpow="0.2" post_trig_acoshpow="0.25" post_trig_atanhpow="0.15" post_trig_asinpow="0.1" post_trig_acospow="0.12" post_trig_atanpow="0.18" post_trig_sinpow="0.22" post_trig_cospow="0.19" post_trig_tanpow="0.11" post_trig_sinhpow="0.13" post_trig_coshpow="0.14" post_trig_tanhpow="0.16""#,
        104,
        [0.7, -1.2, 0.45],
    );
    assert_eq!(
        pt_pre,
        [0xbfd3429aa8cd4c7a, 0xbfbc1a19e32eb20a, 0x3fe9eb851eb851ec]
    );
    assert_eq!(
        pt_all,
        [0x3fd3227ddefc5fa9, 0x3fc717243bc36f14, 0x3fe87ae147ae147b]
    );
    // Verify post_trig preserve_z adds amount * pAffineTP.z (az), NOT amount * pVarTP.z (z):
    // with linear3D="2", accumulated z = 0.9 while az = 0.45 -> 0.9 + 0.8 * 0.45 = 1.26 (NOT 1.62).
    let pt_diff_z = eval_one(
        r#"linear3D="2" post_trig="0.8" post_trig_reciprocalpow="1""#,
        103,
        [0.7, -1.2, 0.45],
    );
    assert_eq!(pt_diff_z[2], (0.9_f64 + 0.8 * 0.45).to_bits());

    // Fail-closed guards across ordinary & solid (bad priorities, orphans, #N# isolation, finalxform, canonical tags).
    let base = include_str!("../../../../fixtures/solid-waves22.flame");
    let parse_solid = |xml: &str| crate::solid_still::prepare(xml, StillContract::LINUX_CORPUS);
    for ok in [
        r#"linear3D="1" post_trig="0.5" post_trig_fx_priority="1" post_trig#1#="0.2" post_trig#1#_sinpow="0.4""#,
        r#"lazyTravis="0.6" lazyTravis#1#="0.3" lazyTravis#1#_space="0.5""#,
        r#"polar="0.5" acosech="0.3" arch="0.2" post_ztranslate_wf="0.1""#,
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, ok, 1)).is_ok(),
            "{ok}"
        );
    }
    let with_final = base.replacen(
        "</flame>",
        "  <finalxform color=\"0\" symmetry=\"1\" polar=\"0.5\" post_trig=\"0.7\" post_trig_sinpow=\"0.5\" post_ztranslate_wf=\"0.1\" coefs=\"1 0 0 1 0 0\"/>\n</flame>",
        1,
    );
    assert!(parse_solid(&with_final).is_ok());
    for bad in [
        r#"linear3D="1" post_trig="0.5" post_trig_fx_priority="0""#,
        r#"linear3D="1" post_trig_sinpow="0.5""#,
        r#"linear3D="1" post_trig="0.5" post_trig#1#_sinpow="0.5""#,
        r#"lazyTravis="0.5" lazyTravis_fx_priority="2""#,
        r#"linear3D="1" lazyTravis_space="0.5""#,
        r#"polar="0.5" polar_fx_priority="2""#,
        r#"polar#1#="0.5" polar#1#_fx_priority="2""#,
        r#"linear3D="1" post_ztranslate_wf="0.5" post_ztranslate_wf_fx_priority="0""#,
        r#"acosech="0.5" acosech_fx_priority="2""#,
        r#"arch="0.5" arch_fx_priority="-2""#,
        r#"wfield_type="IMAGE_MAP" polar="0.5""#,
        "arch='0.5'",
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }
    // Canonical opening-tag checks: double space in coefs and newline after sibling <xform.
    let ord = include_str!("../../../../fixtures/translation-only.flame");
    let dbl_space = ord
        .replacen(r#"coefs="0.55"#, r#"coefs="0.55 "#, 1)
        .replacen(r#"linear3D="0.75""#, r#"polar="0.75""#, 1);
    assert!(parse(&dbl_space).is_err());
    let sib_nl = ord
        .replacen(r#"linear3D="0.75""#, r#"polar="0.75""#, 1)
        .replacen("\n  <xform ", "\n  <xform\n    ", 1);
    assert!(parse(&sib_nl).is_err());
}

#[test]
fn pr4_cluster_b_pins_java_bits_and_guards() {
    use crate::scene::{parse, StillContract};

    let palette = "808080".repeat(256);
    let eval_full = |attrs: &str, seed: i64, p_in: [f64; 3], c_in: f64| -> ([u64; 3], u64, bool) {
        let xml = format!(
            r#"<flame size="32 32" center="0 0" scale="10" preserve_z="1">
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" {attrs}/>
  <palette count="256" format="RGB">{palette}</palette>
</flame>"#
        );
        let scene = parse(&xml).unwrap_or_else(|e| panic!("parse failed for {attrs}: {e}"));
        let t = &scene.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(seed);
        let mut state = VariationState::new(t, &mut rng);
        let mut p = Point {
            x: p_in[0],
            y: p_in[1],
            z: p_in[2],
            color: c_in,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(t, &mut rng, &mut state, true);
        (
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            p.color.to_bits(),
            p.hidden,
        )
    };

    // Pinned JWildfire 9.20 reference bits (Temurin 8u512-b09):
    // 1. pre_recip (pre-only + linear3D="1" pass-through, and all 8 sum ops).
    let (v, _, _) = eval_full(
        r#"pre_recip="0.9" pre_recip_reciprocalpow="0.8" pre_recip_dividepow="0.5" pre_recip_sqrtpow="0.7" pre_recip_zx_mult="1.2" pre_recip_zy_mult="-0.9" pre_recip_zx_add="0.15" pre_recip_zy_add="-0.25" linear3D="1""#,
        17,
        [0.45, -0.35, 0.2],
        0.3,
    );
    assert_eq!(v[0], 0xbff6_7580_5da6_8231);
    assert_eq!(v[1], 0x3fe9_fe05_41dc_e14a);
    assert_eq!(v[2], (0.9 * 0.2_f64 + 0.2).to_bits());
    let (v, _, _) = eval_full(
        r#"pre_recip="0.75" pre_recip_reciprocalpow="0.4" pre_recip_asinhpow="0.2" pre_recip_acoshpow="0.25" pre_recip_atanhpow="0.15" pre_recip_asechpow="0.3" pre_recip_acosechpow="0.35" pre_recip_acothpow="0.18" pre_recip_logpow="0.22" pre_recip_exppow="0.12" linear3D="1""#,
        29,
        [0.6, -0.4, 0.3],
        0.3,
    );
    assert_eq!(v[0], 0x3f88_687d_2d45_c6c0);
    assert_eq!(v[1], 0xbfbd_2154_76e2_bdcb);
    assert_eq!(v[2], (0.75 * 0.3_f64 + 0.3).to_bits());

    // 2. pre_bwraps2 (inside bubble & outside bubble, passed through linear3D="1").
    let (v, _, _) = eval_full(
        r#"pre_bwraps2="0.85" pre_bwraps2_cellsize="1.2" pre_bwraps2_space="0.25" pre_bwraps2_gain="1.8" pre_bwraps2_inner_twist="0.4" pre_bwraps2_outer_twist="-0.6" linear3D="1""#,
        7,
        [0.55, 0.52, 0.3],
        0.2,
    );
    assert_eq!(v, [0x3fda_6e01_65e3_ab0d, 0x3fdb_9ed2_b203_1864, 0x3fd3_3333_3333_3333]);
    let (v, _, _) = eval_full(
        r#"pre_bwraps2="0.85" pre_bwraps2_cellsize="1.2" pre_bwraps2_space="0.25" pre_bwraps2_gain="1.8" pre_bwraps2_inner_twist="0.4" pre_bwraps2_outer_twist="-0.6" linear3D="1""#,
        7,
        [0.05, 0.05, 0.3],
        0.2,
    );
    assert_eq!(v, [0x3fa5_c28f_5c28_f5c3, 0x3fa5_c28f_5c28_f5c3, 0x3fd3_3333_3333_3333]);

    // 3. cross2 (alias of cross).
    assert_eq!(
        eval_full(r#"cross2="0.7""#, 7, [0.45, -0.25, 0.3], 0.2).0,
        [0x4001_ffff_ffff_ffff, 0xbff3_ffff_ffff_ffff, 0x3fca_e147_ae14_7ae1]
    );

    // 4. inversion shapes 0, 1, 2, 3 + imode + hide_uninverted + ring_mode + pnorm + color_measure.
    let (v, _, hide) = eval_full(
        r#"inversion="0.8" inversion_shape="0" inversion_scale="1.2" inversion_imode="1" inversion_hide_uninverted="1""#,
        11,
        [1.5, -0.6, 0.3],
        0.4,
    );
    assert_eq!(v, [0x3fe5_2fab_4152_fab4, 0xbfd0_f2ef_6775_955d, 0x3fce_b851_eb85_1eb8]);
    assert!(!hide);
    let (v, _, hide) = eval_full(
        r#"inversion="0.8" inversion_shape="0" inversion_scale="1.2" inversion_imode="1" inversion_hide_uninverted="1""#,
        11,
        [0.3, -0.2, 0.3],
        0.4,
    );
    assert_eq!(v, [0x3fd3_3333_3333_3333, 0xbfc9_9999_9999_999a, 0x3fd3_3333_3333_3333]);
    assert!(hide);
    let (v, c, hide) = eval_full(
        r#"inversion="0.9" inversion_shape="1" inversion_scale="1.1" inversion_rotation="0.25" inversion_a="1.3" inversion_b="0.8" inversion_pnorm_point="2.0" inversion_pnorm_shape="2.0" inversion_pnorm_pmod="0.776" inversion_pnorm_smod="0.672" inversion_color_measure="4" inversion_color_gradient="2" inversion_color_low_threshold="0.2" inversion_color_high_threshold="1.4""#,
        13,
        [0.7, -0.5, 0.25],
        0.4,
    );
    assert_eq!(v, [0x3fe4_d4dd_1531_0d66, 0xbfdd_c260_676a_a56e, 0x3fcc_cccc_cccc_cccd]);
    assert_eq!(c, 0x3fd7_096e_3325_03c1);
    assert!(!hide);
    assert_eq!(
        eval_full(
            r#"inversion="0.85" inversion_shape="2" inversion_a="1.2" inversion_b="1.5""#,
            13,
            [1.1, 0.2, 0.3],
            0.4,
        )
        .0,
        [0x3ff2_303e_3fce_335a, 0x3fca_74b7_a2a0_4ab1, 0x3fd0_51eb_851e_b852]
    );
    assert_eq!(
        eval_full(
            r#"inversion="0.9" inversion_shape="3" inversion_a="5.0" inversion_scale="1.3" inversion_rotation="0.15" inversion_ring_mode="1" inversion_ring_scale="0.5""#,
            13,
            [0.9, -0.4, 0.2],
            0.4,
        )
        .0,
        [0x3fef_ab19_6d9a_6d6a, 0xbfdc_264f_7dde_9a24, 0x3fc7_0a3d_70a3_d70b]
    );

    // 5. circlize, truchet (fast & extended), kaleidoscope (y>0 & y<0), cos.
    assert_eq!(
        eval_full(r#"circlize="0.8" circlize_hole="0.35""#, 7, [-0.6, 0.25, 0.3], 0.2).0,
        [0xbfed_1feb_c923_aec2, 0x3fd3_c5e3_67a3_0d67, 0x3fce_b851_eb85_1eb8]
    );
    let (v, c, _) = eval_full(
        r#"truchet="0.9" truchet_extended="0" truchet_exponent="1.7" truchet_arc_width="0.85" truchet_rotation="0.3" truchet_size="1.4" truchet_seed="42.0" truchet_direct_color="1""#,
        7,
        [0.35, 0.45, 0.3],
        0.2,
    );
    assert_eq!(v, [0x3fe5_caee_9adc_15da, 0x3fec_04e9_a288_ae61, 0x3fd1_47ae_147a_e148]);
    assert_eq!(c, 0x3fd4_e85b_36fc_a58a);
    let (v, c, _) = eval_full(
        r#"truchet="1.0" truchet_extended="1" truchet_exponent="2.0" truchet_arc_width="0.9" truchet_rotation="0.0" truchet_size="1.2" truchet_seed="17.5" truchet_direct_color="1""#,
        7,
        [0.45, 0.55, 0.3],
        0.2,
    );
    assert_eq!(v, [0x3fe1_47ae_147a_e148, 0x3fe5_1eb8_51eb_851f, 0x3fd3_3333_3333_3333]);
    assert_eq!(c, 0x3fd7_4549_4781_612a);
    assert_eq!(
        eval_full(
            r#"kaleidoscope="0.8" kaleidoscope_pull="0.2" kaleidoscope_rotate="1.3" kaleidoscope_line_up="0.7" kaleidoscope_x="0.15" kaleidoscope_y="-0.25""#,
            7,
            [0.4, 0.5, 0.3],
            0.2,
        )
        .0,
        [0x3fe6_53af_d119_71fb, 0x3ff5_4f23_3999_137b, 0x3fce_b851_eb85_1eb8]
    );
    assert_eq!(
        eval_full(
            r#"kaleidoscope="0.8" kaleidoscope_pull="0.2" kaleidoscope_rotate="1.3" kaleidoscope_line_up="0.7" kaleidoscope_x="0.15" kaleidoscope_y="-0.25""#,
            7,
            [0.4, -0.5, 0.3],
            0.2,
        )
        .0,
        [0x3ff8_c724_ec2b_867e, 0xbfec_d5cb_3a34_115a, 0x3fce_b851_eb85_1eb8]
    );
    assert_eq!(
        eval_full(r#"cos="0.75""#, 7, [0.6, -0.45, 0.3], 0.2).0,
        [0x3fe5_d902_70de_1bf6, 0x3fc9_3963_d011_8dfa, 0x3fcc_cccc_cccc_cccc]
    );

    // 6. post_rotate_x, post_rotate_y, squish, unpolar, julia, sineblur.
    assert_eq!(
        eval_full(r#"linear3D="1" post_rotate_x="0.65""#, 7, [0.3, 0.7, -0.4], 0.2).0,
        [0x3fd3_3333_3333_3333, 0x3f99_491a_739a_3750, 0xbfe9_c980_c83b_fcb8]
    );
    assert_eq!(
        eval_full(r#"linear3D="1" post_rotate_y="-0.45""#, 7, [0.3, 0.7, -0.4], 0.2).0,
        [0xbfa0_3567_120f_e404, 0x3fe6_6666_6666_6666, 0xbfdf_ef90_46fe_e838]
    );
    assert_eq!(
        eval_full(r#"squish="0.85" squish_power="5""#, 19, [-0.6, 0.35, 0.3], 0.2).0,
        [0xbfe0_51eb_851e_b852, 0x3fae_76c8_b439_5833, 0x3fd0_51eb_851e_b852]
    );
    assert_eq!(
        eval_full(r#"unpolar="0.9""#, 7, [0.7, -0.4, 0.3], 0.2).0,
        [0x3faf_ab82_34c6_0ff4, 0x3fb2_ccc9_64b0_cf3e, 0x3fd1_47ae_147a_e148]
    );
    assert_eq!(
        eval_full(r#"julia="0.8""#, 23, [0.55, -0.35, 0.3], 0.2).0,
        [0x3fd3_e49e_08c3_f5b3, 0x3fe2_1e8a_cab9_096f, 0x3fce_b851_eb85_1eb8]
    );
    assert_eq!(
        eval_full(r#"sineblur="0.8" sineblur_power="1.0""#, 31, [0.2, 0.3, 0.4], 0.2).0,
        [0x3fe2_3351_9fbe_7ecd, 0xbfb7_af88_2b57_05c5, 0x3fd4_7ae1_47ae_147c]
    );
    assert_eq!(
        eval_full(r#"sineblur="0.8" sineblur_power="2.5""#, 31, [0.2, 0.3, 0.4], 0.2).0,
        [0x3fe7_5d86_53c8_f3fd, 0xbfbe_6838_7d02_f24c, 0x3fd4_7ae1_47ae_147c]
    );

    // 7. Fail-closed guards across solid & ordinary (priorities, orphans, #N#, weighting fields, canonical tags).
    let base = include_str!("../../../../fixtures/solid-waves22.flame");
    let parse_solid = |xml: &str| crate::solid_still::prepare(xml, StillContract::LINUX_CORPUS);
    for ok in [
        r#"pre_recip="0.5" pre_recip_fx_priority="-1" pre_bwraps2="0.4" pre_bwraps2_fx_priority="-1" cross2="0.3" circlize="0.2" post_rotate_x="0.25" post_rotate_y="-0.15""#,
        r#"truchet="0.5" truchet#1#="0.3" truchet#1#_seed="7" kaleidoscope="0.4" cos="0.2" squish="0.3" unpolar="0.2" julia="0.4" sineblur="0.2""#,
        r#"inversion="0.8" inversion_shape="0" inversion_imode="2" inversion_ring_mode="1" inversion_ring_scale="0.6""#,
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, ok, 1)).is_ok(),
            "{ok}"
        );
    }
    for bad in [
        r#"linear3D="1" pre_recip="0.5" pre_recip_fx_priority="0""#,
        r#"linear3D="1" pre_recip_exppow="0.5""#,
        r#"linear3D="1" pre_bwraps2="0.5" pre_bwraps2_fx_priority="0""#,
        r#"linear3D="1" pre_bwraps2_gain="1.5""#,
        r#"cross2="0.5" cross2_fx_priority="2""#,
        r#"circlize="0.5" circlize_fx_priority="2""#,
        r#"linear3D="1" circlize_hole="0.2""#,
        r#"truchet="0.5" truchet_fx_priority="2""#,
        r#"linear3D="1" truchet_seed="5""#,
        r#"kaleidoscope="0.5" kaleidoscope_fx_priority="2""#,
        r#"cos="0.5" cos_fx_priority="-2""#,
        r#"linear3D="1" post_rotate_x="0.5" post_rotate_x_fx_priority="0""#,
        r#"linear3D="1" post_rotate_y="0.5" post_rotate_y_fx_priority="0""#,
        r#"squish="0.5" squish_fx_priority="2""#,
        r#"unpolar="0.5" unpolar_fx_priority="2""#,
        r#"julia="0.5" julia_fx_priority="2""#,
        r#"sineblur="0.5" sineblur_fx_priority="2""#,
        r#"wfield_type="IMAGE_MAP" julia="0.5""#,
        "julia='0.5'",
        "inversion='0.5' inversion_shape=\"0\"",
        r#"inversion="1" inversion_shape="4" inversion_a="2" inversion_pnorm_shape='3'"#,
        r#"inversion="0.5" inversion_shape="7""#,
        r#"inversion="0.5" inversion_imode="3""#,
        r#"inversion="0.5" inversion_ring_mode="3""#,
        r#"inversion="0.5" inversion_color_measure="5""#,
    ] {
        assert!(
            parse_solid(&base.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }

    // 8. Regression checks from adversarial review:
    // - Rhodonea NaN fallback retains (-0.0001, 0, 0) from getMaxCurvePoint -> (-1e-8, 0, 0.3).
    assert_eq!(
        eval_full(
            r#"inversion="1" inversion_shape="4" inversion_a="1e308""#,
            7,
            [-1.0, 0.0, 0.3],
            0.4,
        )
        .0,
        [(-1.0e-8_f64).to_bits(), 0.0_f64.to_bits(), 0.3_f64.to_bits()]
    );
    // - inversion draw_shape and passthrough early returns skip preserve_z and consume expected RNG draws.
    let (v_pass, _, _) = eval_full(
        r#"inversion="0.8" inversion_shape="0" inversion_passthrough="1.0""#,
        7,
        [0.4, -0.3, 0.5],
        0.2,
    );
    assert_eq!(v_pass, [0.4_f64.to_bits(), (-0.3_f64).to_bits(), 0.0_f64.to_bits()]);
    let (v_draw, _, _) = eval_full(
        r#"inversion="0.8" inversion_shape="0" inversion_scale="1.2" inversion_draw_shape="1.0" inversion_shape_thickness="2.0""#,
        7,
        [0.4, -0.3, 0.5],
        0.2,
    );
    assert_eq!(v_draw[2], 0.0_f64.to_bits());
    // - pre_recip exp finite boundary at x = 709.782712893384 (0x40862e42fefa39ef).
    let (v_exp, _, _) = eval_full(
        r#"pre_recip="1e-308" pre_recip_reciprocalpow="0" pre_recip_exppow="1" pre_recip_zx_mult="0" pre_recip_zy_mult="0" pre_recip_zx_add="709.782712893384" linear3D="1""#,
        7,
        [0.1, 0.2, 0.0],
        0.2,
    );
    assert!(f64::from_bits(v_exp[0]).is_finite());
    assert_eq!(v_exp[1], 0.0_f64.to_bits());
    // - Adjacent <xform .../><xform .../> and <finalxform .../><finalxform .../> must be rejected by canonical_opening_tag.
    let adj_xf = format!(
        r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" cross2="1"/><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1"/><palette count="256" format="RGB">{palette}</palette></flame>"#
    );
    assert!(parse(&adj_xf).is_err());
    let sep_xf = adj_xf.replace("/><xform ", "/> <xform ");
    assert!(parse(&sep_xf).is_ok());
    let adj_final = format!(
        r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1"/><finalxform color="0" symmetry="1" coefs="1 0 0 1 0 0" julia="1"/><finalxform color="0" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1"/><palette count="256" format="RGB">{palette}</palette></flame>"#
    );
    assert!(parse(&adj_final).is_err());
    let sep_final = adj_final.replace("/><finalxform ", "/> <finalxform ");
    assert!(parse(&sep_final).is_ok());
}

#[test]
fn o4_pr1_falloff2_and_falloff3_pin_java_bits_and_guards() {
    use crate::scene::{parse, StillContract};

    // Direct kernel reference-bit pins captured from pinned JWildfire 9.20 (Temurin 8u512-b09):
    let run_f2 = |kind: u8,
                  invert: bool,
                  scatter: f64,
                  mindist: f64,
                  muls: [f64; 4],
                  center: [f64; 3],
                  in_p: [f64; 3],
                  base_vp: [f64; 3],
                  vc: f64,
                  amount: f64| {
        let mut rng = Marsaglia::seeded(741_103_597);
        let f = crate::scene::Falloff2 {
            rmax: 0.04 * scatter,
            mindist,
            mul_x: muls[0],
            mul_y: muls[1],
            mul_z: muls[2],
            mul_c: muls[3],
            x0: center[0],
            y0: center[1],
            z0: center[2],
            invert,
            kind,
        };
        let ([dx, dy, dz], c) =
            eval_falloff2(f, in_p[0], in_p[1], in_p[2], vc, amount, &mut rng);
        (
            [
                (base_vp[0] + dx).to_bits(),
                (base_vp[1] + dy).to_bits(),
                (base_vp[2] + dz).to_bits(),
                c.to_bits(),
            ],
            rng.next().to_bits(),
        )
    };
    assert_eq!(
        run_f2(
            0,
            false,
            2.5,
            0.2,
            [0.8, 0.6, 0.4, 0.5],
            [0.1, -0.2, 0.05],
            [0.6, -0.4, 0.25],
            [0.1, -0.1, 0.2],
            0.7,
            0.75,
        ),
        (
            [
                0x3fe223f06e0ef5ce,
                0xbfd8a6ebc7605380,
                0x3fd95c1bb448e98d,
                0x3fe6ba72dd4fe5e1,
            ],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_f2(
            1,
            true,
            2.5,
            0.2,
            [0.8, 0.6, 0.4, 0.5],
            [0.1, -0.2, 0.05],
            [0.6, -0.4, 0.25],
            [0.1, -0.1, 0.2],
            0.7,
            0.75,
        ),
        (
            [
                0x3fe1f1fce4b8944c,
                0xbfd98ebef692595e,
                0x3fdcd47f69b99e8b,
                0x3fe69906449df444,
            ],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_f2(
            2,
            false,
            2.5,
            0.2,
            [0.8, 0.6, 0.4, 0.5],
            [0.1, -0.2, 0.05],
            [0.6, -0.4, 0.25],
            [0.1, -0.1, 0.2],
            0.7,
            0.75,
        ),
        (
            [
                0x3fe225eb6e10c03c,
                0xbfd983c1ce60b210,
                0x3fd8e602ccd0fa74,
                0x3fe6ba72dd4fe5e1,
            ],
            0x3feb0239a9f60473,
        )
    );
    // post_falloff2 (type 1): reads pVarTP and adds back into pVarTP.
    assert_eq!(
        run_f2(
            1,
            false,
            1.8,
            0.1,
            [0.9, 0.7, 0.5, 0.6],
            [0.0, 0.0, 0.0],
            [-0.5, 0.7, -0.2],
            [-0.5, 0.7, -0.2],
            0.45,
            0.8,
        ),
        (
            [
                0xbfee147bdca32278,
                0x3ff45dc04de36cc8,
                0xbfd755cca295d4fc,
                0x3fddfc8fcafa9a94,
            ],
            0x3feb0239a9f60473,
        )
    );

    let run_f3 = |blur_type: u8,
                  blur_shape: u8,
                  blur_strength: f64,
                  min_distance: f64,
                  invert_distance: bool,
                  muls: [f64; 4],
                  center: [f64; 3],
                  alpha: f64,
                  in_p: [f64; 4],
                  base_vp: Option<[f64; 3]>,
                  amount: f64| {
        let mut rng = Marsaglia::seeded(741_103_597);
        let f = crate::scene::Falloff3 {
            blur_type,
            blur_shape,
            r_max: 0.04 * blur_strength,
            min_distance,
            invert_distance,
            mul_x: muls[0],
            mul_y: muls[1],
            mul_z: muls[2],
            mul_c: muls[3],
            center_x: center[0],
            center_y: center[1],
            center_z: center[2],
            alpha,
        };
        let v_out = eval_falloff3(f, in_p[0], in_p[1], in_p[2], in_p[3], &mut rng);
        let [bx, by, bz] = base_vp.unwrap_or([0.0, 0.0, 0.0]);
        (
            [
                (bx + v_out[0] * amount).to_bits(),
                (by + v_out[1] * amount).to_bits(),
                (bz + v_out[2] * amount).to_bits(),
                (v_out[3] % 1.0).abs().to_bits(),
            ],
            rng.next().to_bits(),
        )
    };
    assert_eq!(
        run_f3(
            0,
            0,
            2.0,
            0.15,
            false,
            [0.9, 0.7, 0.5, 0.4],
            [0.1, -0.1, 0.05],
            0.35,
            [0.5, -0.6, 0.3, 0.25],
            Some([0.1, 0.2, -0.1]),
            0.9,
        ),
        (
            [
                0x3fe1e0f468e1b4b7,
                0xbfd5be6190425e4b,
                0x3fc5d2dcd43b4dc1,
                0x3fd00d851d6db86d,
            ],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_f3(
            1,
            1,
            2.0,
            0.15,
            false,
            [0.9, 0.7, 0.5, 0.4],
            [0.1, -0.1, 0.05],
            0.35,
            [0.5, -0.6, 0.3, 0.25],
            Some([0.1, 0.2, -0.1]),
            0.9,
        ),
        (
            [
                0x3fe20aa99a59d16f,
                0xbfd55dce7d248bfb,
                0x3fc660130fef4703,
                0x3fd008ce39d423a2,
            ],
            0x3feb0239a9f60473,
        )
    );
    assert_eq!(
        run_f3(
            2,
            0,
            2.0,
            0.15,
            true,
            [0.9, 0.7, 0.5, 0.4],
            [0.1, -0.1, 0.05],
            0.35,
            [0.5, -0.6, 0.3, 0.25],
            Some([0.1, 0.2, -0.1]),
            0.9,
        ),
        (
            [
                0x3fe10f3a68d663d4,
                0xbfd6d86fcfa1d293,
                0x3fc3eb0ad1bdce11,
                0x3fce683802a305ad,
            ],
            0x3feb0239a9f60473,
        )
    );
    // pre_falloff3 (blur_type=2, blur_shape=1): overwrites affine point.
    assert_eq!(
        run_f3(
            2,
            1,
            3.0,
            0.1,
            false,
            [0.8, 0.6, 0.4, 0.5],
            [0.0, 0.0, 0.0],
            0.5,
            [0.6, -0.5, 0.2, 0.4],
            None,
            0.85,
        ),
        (
            [
                0x3fe1da22aad27521,
                0xbfd82a599dbfe908,
                0x3fcac235bc92ca7a,
                0x3fdc448520bf66cc,
            ],
            0x3feb0239a9f60473,
        )
    );
    // post_falloff3 (blur_type=1, blur_shape=0): overwrites pVarTP and updates color.
    assert_eq!(
        run_f3(
            1,
            0,
            2.5,
            0.1,
            false,
            [0.7, 0.8, 0.5, 0.6],
            [0.0, 0.0, 0.0],
            0.25,
            [-0.4, 0.6, -0.3, 0.65],
            None,
            0.7,
        ),
        (
            [
                0xbfd3601bf809a96a,
                0x3fdaa063ae7198dd,
                0xbfcaab50e76ebfc6,
                0x3fe4dcdce67abe1b,
            ],
            0x3feb0239a9f60473,
        )
    );
    // Radial falloff3 at exact origin returns input unchanged without NaN.
    let mut rng_origin = Marsaglia::seeded(741_103_597);
    let f3_rad = crate::scene::Falloff3 {
        blur_type: 1,
        blur_shape: 0,
        r_max: 0.08,
        min_distance: 0.0,
        invert_distance: false,
        mul_x: 1.0,
        mul_y: 1.0,
        mul_z: 1.0,
        mul_c: 1.0,
        center_x: 0.0,
        center_y: 0.0,
        center_z: 0.0,
        alpha: 0.5,
    };
    assert_eq!(
        eval_falloff3(f3_rad, 0.0, 0.0, 0.0, 0.35, &mut rng_origin),
        [0.0, 0.0, 0.0, 0.35]
    );
    assert_eq!(rng_origin.next().to_bits(), 0x3feb0239a9f60473);

    // End-to-end Point::apply color lifecycle check:
    // - pre_falloff3 writes pVarTP.color in Java, which TransformationPrepareVariationsStep
    //   immediately overwrites back to affine_color, so final color remains affine_color.
    // - falloff3 reads affine_color (not an earlier falloff2's mutated pVarTP.color).
    let palette = "808080".repeat(256);
    let xml_pre = format!(
        r#"<flame size="32 32" center="0 0" scale="10" preserve_z="1">
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" pre_falloff3="1" pre_falloff3_blur_strength="4" pre_falloff3_min_distance="0" pre_falloff3_mul_c="1" linear3D="1"/>
  <palette count="256" format="RGB">{palette}</palette>
</flame>"#
    );
    let sc_pre = parse(&xml_pre).unwrap();
    let t_pre = &sc_pre.layers[0].transforms[0];
    let mut rng_pre = Marsaglia::seeded(741_103_597);
    let mut st_pre = VariationState::new(t_pre, &mut rng_pre);
    let mut p_pre = Point {
        x: 0.6,
        y: -0.5,
        z: 0.2,
        color: 0.4,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_pre.apply(t_pre, &mut rng_pre, &mut st_pre, true);
    assert_eq!(p_pre.color.to_bits(), 0.4_f64.to_bits());

    // falloff2 mutates pVarTP.color, then falloff3 (mul_c=0) reads affine_color (0.4), NOT pVarTP.color.
    let xml_f2_f3 = format!(
        r#"<flame size="32 32" center="0 0" scale="10" preserve_z="1">
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" falloff2="1" falloff2_scatter="4" falloff2_mindist="0" falloff2_mul_c="1" falloff3="1" falloff3_blur_strength="4" falloff3_min_distance="0" falloff3_mul_c="0"/>
  <palette count="256" format="RGB">{palette}</palette>
</flame>"#
    );
    let sc_f2_f3 = parse(&xml_f2_f3).unwrap();
    let t_f2_f3 = &sc_f2_f3.layers[0].transforms[0];
    let mut rng_f2_f3 = Marsaglia::seeded(741_103_597);
    let mut st_f2_f3 = VariationState::new(t_f2_f3, &mut rng_f2_f3);
    let mut p_f2_f3 = Point {
        x: 0.6,
        y: -0.5,
        z: 0.2,
        color: 0.4,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    p_f2_f3.apply(t_f2_f3, &mut rng_f2_f3, &mut st_f2_f3, true);
    assert_eq!(p_f2_f3.color.to_bits(), 0.4_f64.to_bits());

    // Staged-only transforms with pre_falloff3/post_falloff2/post_falloff3 alone must not satisfy is_ordinary().
    for staged_only in [
        r#"pre_falloff3="1""#,
        r#"post_falloff2="1""#,
        r#"post_falloff3="1""#,
    ] {
        let xml_staged = format!(
            r#"<flame size="32 32" center="0 0" scale="10">
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" {staged_only}/>
  <palette count="256" format="RGB">{palette}</palette>
</flame>"#
        );
        // Staged-only xforms are valid JWildfire 9.20 scenes; empty xforms (no variations) fail closed.
        assert!(
            parse(&xml_staged).is_ok(),
            "staged-only {staged_only} should be admitted"
        );
    }

    // Fail-closed guards across ordinary & solid, including #N#, bad priorities, orphans,
    // weighting fields, non-canonical tags, and malformed spaced attribute names.
    let base_solid = include_str!("../../../../fixtures/solid-waves22.flame");
    let parse_solid = |xml: &str| crate::solid_still::prepare(xml, StillContract::LINUX_CORPUS);
    for ok in [
        r#"falloff2="0.7" falloff2_type="2" falloff2_invert="1" falloff2#1#="0.3" falloff2#1#_scatter="2.0""#,
        r#"linear3D="1" post_falloff2="0.5" post_falloff2_fx_priority="1" post_falloff2_type="1""#,
        r#"pre_falloff3="0.8" pre_falloff3_fx_priority="-1" pre_falloff3_blur_type="2" linear3D="1""#,
        r#"falloff3="0.6" falloff3_fx_priority="0" post_falloff3="0.9" post_falloff3_fx_priority="1" post_falloff3_blur_shape="1""#,
    ] {
        assert!(
            parse_solid(&base_solid.replacen(r#"linear3D="1""#, ok, 1)).is_ok(),
            "{ok}"
        );
    }
    for bad in [
        r#"falloff2="0.5" falloff2_fx_priority="2""#,
        r#"linear3D="1" falloff2_scatter="2.0""#,
        r#"falloff2="0.5" falloff2#1#_scatter="2.0""#,
        r#"linear3D="1" post_falloff2="0.5" post_falloff2_fx_priority="0""#,
        r#"linear3D="1" post_falloff2_mindist="0.2""#,
        r#"falloff3="0.5" falloff3_fx_priority="2""#,
        r#"linear3D="1" falloff3_alpha="0.3""#,
        r#"linear3D="1" pre_falloff3="0.5" pre_falloff3_fx_priority="0""#,
        r#"linear3D="1" pre_falloff3_blur_type="1""#,
        r#"linear3D="1" post_falloff3="0.5" post_falloff3_fx_priority="0""#,
        r#"linear3D="1" post_falloff3_blur_shape="1""#,
        r#"wfield_type="IMAGE_MAP" falloff2="0.5""#,
        r#"wfield_type="IMAGE_MAP" post_falloff3="0.5""#,
        "falloff2='0.5'",
        r#"linear3D="1" smush rod="1.0""#,
        r#"linear3D="1" hourglass_pinch z="0.0""#,
    ] {
        assert!(
            parse_solid(&base_solid.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }
}

#[test]
fn o4_pr2_procedural_3d_and_wave_cluster_pins_java_bits_and_guards() {
    use crate::scene::{parse, StillContract};

    let palette = "808080".repeat(256);
    let eval_case = |attrs: &str, p_in: [f64; 3], c_in: f64, preserve_z: bool| -> ([u64; 4], u64) {
        let pz = if preserve_z { "1" } else { "0" };
        let xml = format!(
            r#"<flame size="32 32" center="0 0" scale="10" preserve_z="{pz}">
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" {attrs}/>
  <palette count="256" format="RGB">{palette}</palette>
</flame>"#
        );
        let scene = parse(&xml).unwrap_or_else(|e| panic!("parse failed for {attrs}: {e}"));
        let t = &scene.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(42);
        let mut state = VariationState::new(t, &mut rng);
        let mut p = Point {
            x: p_in[0],
            y: p_in[1],
            z: p_in[2],
            color: c_in,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(t, &mut rng, &mut state, preserve_z);
        (
            [
                p.x.to_bits(),
                p.y.to_bits(),
                p.z.to_bits(),
                p.color.to_bits(),
            ],
            rng.next().to_bits(),
        )
    };

    // Pinned JWildfire 9.20 reference bits (Temurin 8u512-b09, seed=42):
    assert_eq!(
        eval_case(
            r#"linear3D="0.2" synth="0.85" synth_a="1.1" synth_mode="3" synth_power="-1.5" synth_mix="0.8" synth_smooth="1" synth_b="0.6" synth_b_type="2" synth_b_skew="0.3" synth_b_frq="3.0" synth_b_layer="0" synth_c="0.4" synth_c_type="7" synth_c_frq="5.0" synth_c_layer="1""#,
            [0.5, -0.5, 0.0],
            0.3,
            false,
        ),
        (
            [
                0x3fc9d140eb317abf,
                0x3fceb987beda82a5,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe33fad39e67f5a,
        )
    );
    // synth mode 1005 (MODE_DISC) overwrites accumulated pVarTP.x/y from prior linear.
    assert_eq!(
        eval_case(
            r#"linear="15" synth="0.9" synth_mode="1005" synth_power="1.2" synth_smooth="1" synth_mix="0.7" synth_b="0.5" synth_b_type="8" synth_b_frq="4.0""#,
            [0.6, -0.3, 0.2],
            0.3,
            false,
        ),
        (
            [
                0x40035057d4339036,
                0x40017fffff20c436,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    // grid3d_wf with nonzero size_spread and beta_spread (JavaRandom(123) + rotation + color).
    {
        let mut rng = Marsaglia::seeded(42);
        let g = crate::scene::Grid3DWf {
            size: 0.2,
            size_spread: 0.5,
            spacing: 0.8,
            alpha: 0.3,
            alpha_spread: 0.0,
            beta: 0.0,
            beta_spread: 0.4,
            gamma: 0.0,
            gamma_spread: 0.0,
            c: [0.15, 0.85, 0.3, 0.4, 0.5, 0.6],
            do_rotate: true,
        };
        let mut st = cluster_o4_p2::Grid3DWfState::new(g);
        let ([dx, dy, dz], nc) =
            cluster_o4_p2::eval_grid3d_wf(g, Some(&mut st), [0.45, -0.65, 0.25], &mut rng).unwrap();
        assert_eq!(
            [
                (0.1 + dx).to_bits(),
                (0.2 + dy).to_bits(),
                (-0.1 + dz).to_bits(),
                nc.unwrap().to_bits(),
            ],
            [
                0x3fe066534e6deed1,
                0xbfd4b2daaf8e6e45,
                0x3fc203bd46e41f65,
                0x3fd999999999999a,
            ]
        );
        assert_eq!(rng.next().to_bits(), 0x3fe5f51e07ebea3c);
    }
    // plane_wf (axis=2 ZX, color_mode=3 UV).
    {
        let mut rng = Marsaglia::seeded(42);
        let p = crate::scene::PlaneWf {
            position: 1.5,
            size: 4.0,
            axis: 2,
            direct_color: true,
            color_mode: 3,
        };
        let ([dx, dy, dz], nc) = cluster_o4_p2::eval_plane_wf(p, 0.75, &mut rng);
        assert_eq!(
            [
                (0.1 + dx).to_bits(),
                (-0.2 + dy).to_bits(),
                (0.3 + dz).to_bits(),
                nc.unwrap().to_bits(),
            ],
            [
                0xbfcf8532b70bd733,
                0x3fed99999999999a,
                0xbfb8be69f6fe49ac,
                0x3fc21ac86297b334,
            ]
        );
        assert_eq!(rng.next().to_bits(), 0x3fe17ae682e2f5cd);
    }
    assert_eq!(
        eval_case(
            r#"loonie2="0.8" loonie2_sides="5" loonie2_star="0.25" loonie2_circle="-0.15""#,
            [0.35, -0.45, 0.2],
            0.3,
            false,
        ),
        (
            [
                0x3fe855523af19e63,
                0xbfef492094ed8280,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    assert_eq!(
        eval_case(
            r#"circleRand="0.75" circleRand_Sc="0.8" circleRand_Dens="0.7" circleRand_X="6.0" circleRand_Y="5.0" circleRand_Seed="17""#,
            [0.1, 0.2, 0.3],
            0.3,
            false,
        ),
        (
            [
                0xbfdaa43533f5486a,
                0xbfe85d933240bb23,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe5f51e07ebea3c,
        )
    );
    assert_eq!(
        eval_case(
            r#"scrambly="0.9" scrambly_l="5" scrambly_seed="77" scrambly_byrows="1" scrambly_cellsize="2.0""#,
            [0.35, -0.25, 0.1],
            0.3,
            false,
        ),
        (
            [
                0x3fe599999999999a,
                0xbfcccccccccccccd,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    assert_eq!(
        eval_case(
            r#"bCollide="0.85" bCollide_num="3" bCollide_a="0.4""#,
            [0.4, -0.5, 0.2],
            0.3,
            false,
        ),
        (
            [
                0x3fd2795fa4311108,
                0xbfcf1beb9bf7a67c,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    // rays1 overwrites prior linear accumulation.
    assert_eq!(
        eval_case(r#"linear="10" rays1="0.7""#, [0.5, -0.6, 0.2], 0.3, false),
        (
            [
                0x3ff1a916c775e99e,
                0xbfed6f25f719dab2,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    assert_eq!(
        eval_case(
            r#"waffle="0.8" waffle_slices="7" waffle_xthickness="0.4" waffle_ythickness="0.6" waffle_rotation="0.5""#,
            [0.1, 0.2, 0.3],
            0.3,
            false,
        ),
        (
            [
                0x3fe4eff5728c5110,
                0x3fc2446c71411da4,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe5f51e07ebea3c,
        )
    );
    assert_eq!(
        eval_case(r#"rippled="0.9""#, [0.6, -0.7, 0.2], 0.3, false),
        (
            [
                0x3fd7e223f03f1c62,
                0xbfda9c4b115448a3,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    // ripple overwrites prior linear accumulation.
    assert_eq!(
        eval_case(
            r#"linear="10" ripple="0.85" ripple_frequency="2.5" ripple_velocity="1.3" ripple_amplitude="0.8" ripple_centerx="0.1" ripple_centery="-0.2" ripple_phase="0.35" ripple_scale="1.2" ripple_fixed_dist_calc="1""#,
            [0.6, -0.4, 0.2],
            0.3,
            false,
        ),
        (
            [
                0x3fdf452c30b28f4f,
                0xbfd441f50235cd15,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    assert_eq!(
        eval_case(
            r#"bMod="0.8" bMod_radius="1.5" bMod_distance="0.6""#,
            [0.4, -0.5, 0.2],
            0.3,
            false,
        ),
        (
            [
                0xbfe2bfcca00c4771,
                0xbfcfd740e38a294c,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    // bMod skips preserve_z on temp == 0 early return (at x=0, y=1e100 -> tau=0, sigma=0 -> cosh(0)-cos(0)=0).
    let (bm_zero, _) = eval_case(r#"bMod="0.8""#, [0.0, 1.0e100, 0.5], 0.3, true);
    assert_eq!(bm_zero[2], 0.0_f64.to_bits());
    assert_eq!(
        eval_case(r#"twoface="0.75""#, [0.6, -0.4, 0.2], 0.3, false),
        (
            [
                0x3febb13b13b13b13,
                0xbfe2762762762763,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    assert_eq!(
        eval_case(r#"twoface="0.75""#, [-0.6, -0.4, 0.2], 0.3, false),
        (
            [
                0xbfdccccccccccccc,
                0xbfd3333333333334,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );
    // murl2 uses Java `(int)` truncation on `power` (4.9 -> 4, NOT 5).
    assert_eq!(
        eval_case(
            r#"murl2="0.8" murl2_c="0.35" murl2_power="4.9""#,
            [0.5, -0.4, 0.2],
            0.3,
            false,
        ),
        (
            [
                0x3fdee2a6c440d6e0,
                0xbfd80a9c988bb5ce,
                0x0000000000000000,
                0x3fd3333333333333,
            ],
            0x3fe3b17ff5a76300,
        )
    );

    // Fail-closed guards across ordinary & solid.
    let base_solid = include_str!("../../../../fixtures/solid-waves22.flame");
    let parse_solid = |xml: &str| crate::solid_still::prepare(xml, StillContract::LINUX_CORPUS);
    for ok in [
        r#"synth="0.7" synth_mode="5" synth_b="0.4" synth#1#="0.2" synth#1#_mode="1""#,
        r#"linear3D="1" grid3d_wf="1" grid3d_wf_fx_priority="1" grid3d_wf_size="0.2""#,
        r#"plane_wf="1" plane_wf_colormap_filename="" plane_wf_displ_map_filename="" plane_wf_direct_color="0" plane_wf_color_mode="0""#,
        r#"loonie2="0.5" circleRand="0.2" scrambly="0.3" bCollide="0.2" rays1="0.1" waffle="0.2" rippled="0.1" ripple="0.2" bMod="0.2" twoface="0.2" murl2="0.2""#,
    ] {
        assert!(
            parse_solid(&base_solid.replacen(r#"linear3D="1""#, ok, 1)).is_ok(),
            "{ok}"
        );
    }
    for bad in [
        r#"synth="0.5" synth_fx_priority="2""#,
        r#"linear3D="1" synth_b_frq="2.0""#,
        r#"grid3d_wf="1" grid3d_wf_size_spread="0.5" grid3d_wf#1#="1" grid3d_wf#1#_beta_spread="0.3""#,
        r#"plane_wf="1" plane_wf_colormap_filename="6162""#,
        r#"plane_wf="1" plane_wf_displ_map_filename="6162""#,
        r#"plane_wf="1" plane_wf_colormap_filename="abc""#,
        r#"plane_wf="1" plane_wf_receive_only_shadows="1""#,
        r#"plane_wf="1" plane_wf_direct_color="1" plane_wf_color_mode="0""#,
        r#"linear3D="1" loonie2_sides="5""#,
        r#"circleRand="1" circleRand_fx_priority="2""#,
        r#"scrambly="1" scrambly_fx_priority="-2""#,
        r#"wfield_type="IMAGE_MAP" synth="1""#,
        "murl2='1'",
        r#"dla_wf="1""#,
    ] {
        assert!(
            parse_solid(&base_solid.replacen(r#"linear3D="1""#, bad, 1)).is_err(),
            "expected err for: {bad}"
        );
    }
    // synth carries `x` forward across unrecognized wave types (Java SynthFunc.java:752):
    // mode=7 (RAWY), b=1 (type=2 square at x=1 -> y=1/(2pi)<0.5 -> x=-1), c=1 (type=9 unrecognized -> reuses x=-1)
    // -> theta_factor = 1 + (-1) + (-1) = -1 -> out = (1, -1).
    let (synth_carry, _) = eval_case(
        r#"synth="1" synth_mode="7" synth_b="1" synth_b_type="2" synth_c="1" synth_c_type="9""#,
        [1.0, 1.0, 0.0],
        0.3,
        false,
    );
    assert_eq!(synth_carry[0], 1.0_f64.to_bits());
    assert_eq!(synth_carry[1], (-1.0_f64).to_bits());

    // plane_wf adds +0.0 displacement to position, turning -0.0 into +0.0 on the fixed axis.
    let mut rng_pz = Marsaglia::seeded(42);
    let ([_, py_z, _], _) = cluster_o4_p2::eval_plane_wf(
        crate::scene::PlaneWf {
            position: -0.0,
            size: 1.0,
            axis: 2,
            direct_color: false,
            color_mode: 1,
        },
        1.0,
        &mut rng_pz,
    );
    assert_eq!(py_z.to_bits(), 0.0_f64.to_bits());

    // scrambly seed=-1043945858 with l=4, byrows=0 hits i32::MIN in mx_randflip -> fail closed.
    let bad_scrambly = format!(
        r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" scrambly="1" scrambly_l="4" scrambly_byrows="0" scrambly_seed="-1043945858"/><palette count="256" format="RGB">{palette}</palette></flame>"#
    );
    assert!(parse(&bad_scrambly).is_err());

    // Multi-layer grid3d_wf with nonzero spread across separate layers must be rejected.
    let multi_layer_grid = format!(
        r#"<flame size="32 32" center="0 0" scale="10">
  <layer weight="1" visible="1"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" grid3d_wf="1" grid3d_wf_size_spread="0.5"/><palette count="256" format="RGB">{palette}</palette></layer>
  <layer weight="1" visible="1"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" grid3d_wf="1" grid3d_wf_size_spread="0.5"/><palette count="256" format="RGB">{palette}</palette></layer>
</flame>"#
    );
    assert!(parse(&multi_layer_grid).is_err());
}

#[test]
fn o4_pr3_weighting_fields_pin_java_bits_and_guards() {
    use crate::weighting_field::{
        sample_noise, CellularDistance, CellularReturn, FractalKind, FractalParams, NoiseKind,
    };

    let pts = [[0.37, -1.25, 0.81], [-2.14, 0.63, -0.49], [0.0, 0.0, 0.0]];
    let seed = 2027_i32;
    let freq = 1.375_f32;
    let fp = |kind| FractalParams::new(kind, 4, 0.45_f32, 2.15_f32);

    // Reference bits generated by pinned JWildfire 9.20 (Temurin 8u512-b09) WeightingFieldType.
    let cases: &[(&str, NoiseKind, [u64; 3])] = &[
        (
            "VALUE_NOISE",
            NoiseKind::Value,
            [0xbfd524baa0000000, 0x3fbbe41c40000000, 0x3fe2dac6a0000000],
        ),
        (
            "PERLIN_NOISE",
            NoiseKind::Perlin,
            [0x3fa3818960000000, 0x3fb4847740000000, 0x0000000000000000],
        ),
        (
            "SIMPLEX_NOISE",
            NoiseKind::Simplex,
            [0xbfd3f114c0000000, 0xbfe1733220000000, 0x0000000000000000],
        ),
        (
            "CUBIC_NOISE",
            NoiseKind::Cubic,
            [0xbfb8505160000000, 0x3fa5c1fde0000000, 0x3fc6589fa0000000],
        ),
        (
            "WHITE_NOISE",
            NoiseKind::WhiteNoise,
            [0x3fe0ff7980000000, 0xbfe4edb2a0000000, 0x3fe2dac6a0000000],
        ),
        (
            "VALUE_FRACTAL_FBM",
            NoiseKind::ValueFractal(fp(FractalKind::Fbm)),
            [0xbfd6dce8c0000000, 0xbfbf52e900000000, 0x3fd2769a20000000],
        ),
        (
            "VALUE_FRACTAL_BILLOW",
            NoiseKind::ValueFractal(fp(FractalKind::Billow)),
            [0xbfd0f41a40000000, 0xbfe02bc820000000, 0xbfccd68940000000],
        ),
        (
            "VALUE_FRACTAL_RIGID_MULTI",
            NoiseKind::ValueFractal(fp(FractalKind::RigidMulti)),
            [0x3fce4605c0000000, 0x3fde0ff160000000, 0xbfcf91f240000000],
        ),
        (
            "PERLIN_FRACTAL_FBM",
            NoiseKind::PerlinFractal(fp(FractalKind::Fbm)),
            [0xbf9b02ac00000000, 0xbfa60dde40000000, 0x0000000000000000],
        ),
        (
            "PERLIN_FRACTAL_BILLOW",
            NoiseKind::PerlinFractal(fp(FractalKind::Billow)),
            [0xbfeb83dce0000000, 0xbfe27b5b00000000, 0xbff0000000000000],
        ),
        (
            "PERLIN_FRACTAL_RIGID_MULTI",
            NoiseKind::PerlinFractal(fp(FractalKind::RigidMulti)),
            [0x3fd359fc40000000, 0x3fddb84840000000, 0x3fd06872e0000000],
        ),
        (
            "SIMPLEX_FRACTAL_FBM",
            NoiseKind::SimplexFractal(fp(FractalKind::Fbm)),
            [0xbfd7321040000000, 0xbfd1fc2e40000000, 0x0000000000000000],
        ),
        (
            "SIMPLEX_FRACTAL_BILLOW",
            NoiseKind::SimplexFractal(fp(FractalKind::Billow)),
            [0xbfb7bee560000000, 0xbfb0713900000000, 0xbff0000000000000],
        ),
        (
            "SIMPLEX_FRACTAL_RIGID_MULTI",
            NoiseKind::SimplexFractal(fp(FractalKind::RigidMulti)),
            [0x3fdb2525e0000000, 0xbf92df8f00000000, 0x3fd06872e0000000],
        ),
        (
            "CUBIC_FRACTAL_FBM",
            NoiseKind::CubicFractal(fp(FractalKind::Fbm)),
            [0xbfbead1980000000, 0xbfaccbe360000000, 0x3fb5e1e640000000],
        ),
        (
            "CUBIC_FRACTAL_BILLOW",
            NoiseKind::CubicFractal(fp(FractalKind::Billow)),
            [0xbfe854b980000000, 0xbfe947e420000000, 0xbfe8a79860000000],
        ),
        (
            "CUBIC_FRACTAL_RIGID_MULTI",
            NoiseKind::CubicFractal(fp(FractalKind::RigidMulti)),
            [0x3fd19f8160000000, 0x3fd6af2ca0000000, 0x3fbb7a2f60000000],
        ),
        (
            "CELL_EUCLIDIAN_CELL_VALUE",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::CellValue,
            },
            [0x3fc663adc0000000, 0xbfeba56f60000000, 0x0000000000000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::Distance,
            },
            [0xbfdb4dac40000000, 0xbfea336600000000, 0xbfe9851ec0000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE2",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::Distance2,
            },
            [0xbfd28906c0000000, 0xbfe32f4a80000000, 0xbfe5fc2ac0000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE_ADD",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::DistanceAdd,
            },
            [0x3fd2294d00000000, 0xbfdac56100000000, 0xbfdf029300000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE_SUB",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::DistanceSub,
            },
            [0xbfeb9dad40000000, 0xbfe8fbe4a0000000, 0xbfec770c00000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE_MUL",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::DistanceMul,
            },
            [0xbfe2f732c0000000, 0xbfedad7380000000, 0xbfedf8d2e0000000],
        ),
        (
            "CELL_EUCLIDIAN_DISTANCE_DIV",
            NoiseKind::Cellular {
                distance: CellularDistance::Euclidian,
                ret: CellularReturn::DistanceDiv,
            },
            [0xbfc8af8200000000, 0xbfe184eb00000000, 0xbfd6970ac0000000],
        ),
        (
            "CELL_MANHATTAN_CELL_VALUE",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::CellValue,
            },
            [0xbfe338a480000000, 0xbfeba56f60000000, 0xbfe67a5b40000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::Distance,
            },
            [0xbf53df0000000000, 0xbfd8a95700000000, 0xbfd65c7080000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE2",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::Distance2,
            },
            [0x3fc4546500000000, 0xbfabcd1c00000000, 0xbfd452f780000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE_ADD",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::DistanceAdd,
            },
            [0x3ff2859500000000, 0x3fe1ee82c0000000, 0x3fd5509800000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE_SUB",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::DistanceSub,
            },
            [0xbfeae0f740000000, 0xbfe5682640000000, 0xbfeefb4380000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE_MUL",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::DistanceMul,
            },
            [0x3fc4265700000000, 0xbfdacc2b40000000, 0xbfe1cac400000000],
        ),
        (
            "CELL_MANHATTAN_DISTANCE_DIV",
            NoiseKind::Cellular {
                distance: CellularDistance::Manhattan,
                ret: CellularReturn::DistanceDiv,
            },
            [0xbfc1ad6380000000, 0xbfd6671d00000000, 0xbfa7e11200000000],
        ),
        (
            "CELL_NATURAL_CELL_VALUE",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::CellValue,
            },
            [0xbfe338a480000000, 0xbfeba56f60000000, 0x0000000000000000],
        ),
        (
            "CELL_NATURAL_DISTANCE",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::Distance,
            },
            [0x3fe6b18d00000000, 0xbfca204600000000, 0xbfbd74d400000000],
        ),
        (
            "CELL_NATURAL_DISTANCE2",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::Distance2,
            },
            [0x3feb532f00000000, 0x3fd627c780000000, 0xbfa2a63000000000],
        ),
        (
            "CELL_NATURAL_DISTANCE_ADD",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::DistanceAdd,
            },
            [0x4004812f00000000, 0x3ff245e900000000, 0x3feb270280000000],
        ),
        (
            "CELL_NATURAL_DISTANCE_SUB",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::DistanceSub,
            },
            [0xbfeb5e5e00000000, 0xbfdcc81580000000, 0xbfed7bc880000000],
        ),
        (
            "CELL_NATURAL_DISTANCE_MUL",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::DistanceMul,
            },
            [0x4001596240000000, 0x3fb247e800000000, 0xbfc2daa080000000],
        ),
        (
            "CELL_NATURAL_DISTANCE_DIV",
            NoiseKind::Cellular {
                distance: CellularDistance::Natural,
                ret: CellularReturn::DistanceDiv,
            },
            [0xbfb3fc4300000000, 0xbfda296b00000000, 0xbfb4e48d00000000],
        ),
    ];

    for &(label, kind, expected) in cases {
        for (i, &pt) in pts.iter().enumerate() {
            let actual = sample_noise(kind, pt, seed, freq);
            assert_eq!(
                actual.to_bits(),
                expected[i],
                "{label} pt[{i}]={pt:?}: got 0x{:016x}, want 0x{:016x}",
                actual.to_bits(),
                expected[i]
            );
        }
    }

    // Edge cases pinned against JWildfire 9.20 (Temurin 8u512-b09):
    // seed wrap at i32::MAX, signed zero, Inf, f64->f32 overflow, NaN, and cellular 0.5 boundary.
    assert_eq!(
        sample_noise(
            NoiseKind::SimplexFractal(FractalParams::new(FractalKind::Fbm, 4, 0.5, 2.0)),
            [0.37, -1.25, 0.81],
            i32::MAX,
            1.0
        )
        .to_bits(),
        0xbfd00dcfc0000000
    );
    for (label, pt, expected) in [
        ("WN_NEG_ZERO", [-0.0, 0.0, -0.0], 0xbfe87a02a0000000),
        (
            "WN_INF",
            [f64::INFINITY, f64::NEG_INFINITY, 1.0],
            0xbfe4e68300000000,
        ),
        ("WN_OVERFLOW", [1e40, -1e40, 0.5], 0xbfda2cf140000000),
        ("WN_NAN", [f64::NAN, 0.5, 0.5], 0x3f50522a80000000),
    ] {
        let actual = sample_noise(NoiseKind::WhiteNoise, pt, 1337, 1.0);
        assert_eq!(actual.to_bits(), expected, "{label}");
    }
    let cell_euc_d2 = NoiseKind::Cellular {
        distance: CellularDistance::Euclidian,
        ret: CellularReturn::Distance2,
    };
    for (label, pt, expected) in [
        ("CELL_HALF", [0.5, -0.5, 1.5], 0xbfcb805880000000),
        ("CELL_INF", [f64::INFINITY, 0.0, 0.0], 0x412e847c00000000),
        ("CELL_NAN", [f64::NAN, 0.0, 0.0], 0x7ff8000000000000),
    ] {
        let actual = sample_noise(cell_euc_d2, pt, 1337, 1.0);
        assert_eq!(actual.to_bits(), expected, "{label}");
    }

    // Verify fail-closed rejection of IMAGE_MAP, unknown enums, out-of-range octaves,
    // non-f32 frequency/gain/lacunarity (even under NONE/VALUE_NOISE), unsupported active
    // var_param targets, canonical XML violations, and JWildfire curve attributes.
    let palette = "808080".repeat(256);
    let make = |attrs: &str| {
        format!(
            r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" linear3D="1" {attrs}/><palette count="256" format="RGB">{palette}</palette></flame>"#
        )
    };
    for bad in [
        r#"wfield_type="IMAGE_MAP" wfield_cmap_filename="foo.png" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="IMAGE_MAP""#,
        r#"wfield_type="BOGUS_NOISE" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="VALUE_NOISE" wfield_input="OTHER" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_fract_type="UNKNOWN" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_octaves="0" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_octaves="33" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="VALUE_NOISE" wfield_fract_noise_octaves="33""#,
        r#"wfield_type="NONE" wfield_noise_frequency="1e40""#,
        r#"wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_gain="1e40" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_lacunarity="1e40" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="CELLULAR_NOISE" wfield_cell_noise_dist_function="CHEBYSHEV" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="CELLULAR_NOISE" wfield_cell_noise_return_type="NOISE_LOOKUP" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="PERLIN_NOISE" wfield_noise_frequency="1e40" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="PERLIN_NOISE" wfield_var_param2_intensity="0.5" wfield_var_param2_var_name="linear3D" wfield_var_param2_param_name="amount""#,
        r#"wfield_type="PERLIN_NOISE" wfield_var_param1_intensity="0.5" wfield_var_param1_var_name="eclipse" wfield_var_param1_param_name="shift""#,
        r#"wfield_type="PERLIN_NOISE" wfield_color_intensityCurve_enabled="true""#,
        r#"wfield_type="PERLIN_NOISE" weightingFieldColorIntensityCurve_enabled="true""#,
        r#"wfield_type='VALUE_NOISE' wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="VALUE&#95;NOISE" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type = "VALUE_NOISE" wfield_var_amount_intensity="0.5""#,
    ] {
        assert!(
            crate::scene::parse(&make(bad)).is_err(),
            "expected weighting field parse failure for: {bad}"
        );
    }

    // Empty var_param var_name is inert in JWildfire 9.20, and NONE type disables weighting.
    for good in [
        r#"wfield_type="NONE" wfield_var_amount_intensity="0.5""#,
        r#"wfield_type="CELLULAR_NOISE" wfield_var_param1_intensity="0.5" wfield_var_param1_var_name="" wfield_var_param1_param_name="" wfield_var_amount_intensity="0.25""#,
        r#"wfield_type="WHITE_NOISE" wfield_input="POSITION" wfield_jitter_intensity="0.3""#,
    ] {
        assert!(
            crate::scene::parse(&make(good)).is_ok(),
            "expected weighting field parse success for: {good}"
        );
    }

    // Stage/init-amount/color-propagation unit checks with nonzero VALUE_NOISE sample at (0.37, -1.25, 0.81).
    let wf_attrs = r#"wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_noise_seed="2027" wfield_noise_frequency="1.375" wfield_var_amount_intensity="0.6""#;
    let wf_val = sample_noise(NoiseKind::Value, [0.37, -1.25, 0.81], 2027, 1.375_f32);
    let factor = 1.0 + wf_val * 0.6;
    assert!((factor - 1.0).abs() > 0.05);

    let step_one = |xform_attrs: &str, preserve_z: bool| -> Point {
        let xml = format!(
            r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" {xform_attrs}/><palette count="256" format="RGB">{palette}</palette></flame>"#
        );
        let scene = crate::scene::parse(&xml).expect("valid xform");
        let xf = &scene.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(17);
        let mut st = VariationState::new(xf, &mut rng);
        let mut pt = Point {
            hidden: false,
            palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.37,
            y: -1.25,
            z: 0.81,
            color: 0.4,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        pt.apply(xf, &mut rng, &mut st, preserve_z);
        pt
    };

    // 1. Native post_crop scales in-bounds output by modulated amount.
    let pc = step_one(
        &format!(r#"{wf_attrs} linear3D="1" post_crop="0.8" post_crop_left="-5" post_crop_right="5" post_crop_top="-5" post_crop_bottom="5""#),
        false,
    );
    let expected_pc_x = (0.8 * factor) * (1.0 * factor * 0.37);
    assert!((pc.x - expected_pc_x).abs() < 1e-12, "post_crop must modulate amount");

    // 2. post_zscale_wf at priority 0 modulates amount; at fx_priority="1" (enforced post) uses unmodulated v.amount.
    let pzs0 = step_one(&format!(r#"{wf_attrs} linear3D="1" post_zscale_wf="0.5" post_zscale_wf_ztranslate="0.1""#), false);
    let pzs1 = step_one(&format!(r#"{wf_attrs} linear3D="1" post_zscale_wf="0.5" post_zscale_wf_fx_priority="1" post_zscale_wf_ztranslate="0.1""#), false);
    let expected_z0 = (0.5 * factor) * (1.0 * factor * 0.81) + 0.1;
    let expected_z1 = 0.5 * (1.0 * factor * 0.81) + 0.1;
    assert_eq!(pzs0.z.to_bits(), expected_z0.to_bits(), "priority 0 post_zscale_wf must modulate");
    assert_eq!(pzs1.z.to_bits(), expected_z1.to_bits(), "enforced priority 1 post_zscale_wf must not modulate");

    // 3. unpolar uses init-cached variation.amount for XY, modulated amount for preserve_z.
    let unp_wf = step_one(&format!(r#"{wf_attrs} unpolar="0.7""#), true);
    let unp_plain = step_one(r#"unpolar="0.7""#, true);
    assert_eq!(unp_wf.x.to_bits(), unp_plain.x.to_bits(), "unpolar X must use init-cached amount");
    assert_eq!(unp_wf.y.to_bits(), unp_plain.y.to_bits(), "unpolar Y must use init-cached amount");
    assert_eq!(unp_wf.z.to_bits(), (0.7 * factor * 0.81).to_bits(), "unpolar preserve_z must use modulated amount");

    // 4. color_type="NONE" with wfield_color_intensity propagates modulated scalar color into a following DIFFUSION final.
    let xml_none = format!(
        r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" color_type="NONE" symmetry="1" coefs="1 0 0 1 0 0" wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_noise_seed="2027" wfield_noise_frequency="1.375" wfield_color_intensity="3.0" linear3D="1"/><finalxform color="0.2" color_type="DIFFUSION" symmetry="0.5" coefs="1 0 0 1 0 0" linear3D="1"/><palette count="256" format="RGB">{palette}</palette></flame>"#
    );
    let sc_none = crate::scene::parse(&xml_none).expect("valid NONE+final");
    let mut rng = Marsaglia::seeded(17);
    let mut st0 = VariationState::new(&sc_none.layers[0].transforms[0], &mut rng);
    let mut stf = VariationState::new(&sc_none.layers[0].final_transforms[0], &mut rng);
    let mut pt = Point {
        hidden: false,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        x: 0.37,
        y: -1.25,
        z: 0.81,
        color: 0.4,
        material: 0.0,
        color_mods: [0.0; 4],
    };
    pt.apply(&sc_none.layers[0].transforms[0], &mut rng, &mut st0, false);
    assert!(pt.palette_color.is_none());
    let expected_mid = 0.4 * (1.0 + wf_val * (3.0 * 0.1));
    assert_eq!(pt.color.to_bits(), expected_mid.to_bits());
    pt.apply(&sc_none.layers[0].final_transforms[0], &mut rng, &mut stf, false);
    let expected_final = expected_mid * 0.75 + 0.2 * 0.25;
    assert_eq!(pt.palette_color.unwrap().to_bits(), expected_final.to_bits());
}

#[test]
fn multithreaded_ordinary_determinism_bit_identity_bounds_and_cancellation() {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    // 1. worker_seed maps every worker_idx in 0..=MAX_RENDER_THREADS to a pairwise-distinct
    //    non-zero 16-bit Marsaglia seed (1..=65535), even when base_seed == 0.
    for base_seed in [0_i64, 1, -1, 42, PREVIEW_SEED, i64::MIN, i64::MAX] {
        let mut seen = HashSet::new();
        for worker_idx in 0..=MAX_RENDER_THREADS {
            let s = worker_seed(base_seed, worker_idx);
            let low16 = s & 0xffff;
            assert!(
                (1..=65_535).contains(&low16),
                "worker_seed({base_seed}, {worker_idx}) produced degenerate low-16-bit seed {low16}"
            );
            assert!(
                seen.insert(low16),
                "worker_seed({base_seed}, {worker_idx}) collided on low-16-bit seed {low16}"
            );
        }
    }

    // 2. default_render_threads is always within 1..=MAX_RENDER_THREADS.
    let def_threads = default_render_threads();
    assert!((1..=MAX_RENDER_THREADS).contains(&def_threads));

    // 3. threads == 1 is 100% bit-identical to the single-thread oracle path for RGB, RGBA, and raster.
    let xml = include_str!("../../../../fixtures/chaos-transitions.flame");
    let scene = crate::scene::parse(xml).expect("chaos-transitions fixture");
    let still = RenderRequest::from_scene(&scene, 64, 48, 25, PREVIEW_SEED)
        .resolve(&scene)
        .expect("resolve still");

    let mut raster_1a = Vec::new();
    let rgb_single = still
        .render_with_raster(|bins| {
            raster_1a = bins.to_vec();
            Ok(())
        })
        .expect("single-thread RGB");
    let mut raster_1b = Vec::new();
    let rgb_t1 = still
        .render_with_raster_threads(
            1,
            |bins| {
                raster_1b = bins.to_vec();
                Ok(())
            },
            &|| false,
        )
        .expect("threads=1 RGB");
    assert_eq!(rgb_single, rgb_t1, "threads=1 RGB must match single-thread oracle bit-for-bit");
    assert_eq!(
        raster_1a.len(),
        raster_1b.len(),
        "threads=1 raster length must match"
    );
    for (a, b) in raster_1a.iter().zip(&raster_1b) {
        assert_eq!(a.count, b.count);
        for (ca, cb) in a.rgb.iter().zip(b.rgb) {
            assert_eq!(ca.to_bits(), cb.to_bits());
        }
    }
    let rgba_single = still.render_rgba().expect("single-thread RGBA");
    let rgba_t1 = still.render_rgba_threads(1).expect("threads=1 RGBA");
    assert_eq!(
        rgba_single, rgba_t1,
        "threads=1 RGBA must match single-thread oracle bit-for-bit"
    );

    // 4. shade_threads is bit-identical to sequential shade for odd/even/1-row heights and RGB/RGBA.
    for (w, h) in [(32, 1), (37, 37), (40, 24)] {
        let s = RenderRequest::from_scene(&scene, w, h, 10, PREVIEW_SEED)
            .resolve(&scene)
            .expect("resolve shade test");
        let mut bins = Vec::new();
        let seq_rgb = s
            .render_with_raster(|b| {
                bins = b.to_vec();
                Ok(())
            })
            .expect("seq rgb");
        for threads in [1, 2, 4, 8, MAX_RENDER_THREADS] {
            let par_rgb = shade_threads(
                s.scene,
                s.settings,
                &bins,
                &s.filter,
                false,
                threads,
                &|| false,
            )
            .expect("shade_threads rgb");
            assert_eq!(seq_rgb, par_rgb, "shade_threads RGB mismatch at {w}x{h} t={threads}");
            let seq_rgba = shade(s.scene, s.settings, &bins, &s.filter, true, || false)
                .expect("seq rgba");
            let par_rgba = shade_threads(
                s.scene,
                s.settings,
                &bins,
                &s.filter,
                true,
                threads,
                &|| false,
            )
            .expect("shade_threads rgba");
            assert_eq!(seq_rgba, par_rgba, "shade_threads RGBA mismatch at {w}x{h} t={threads}");
        }
    }

    // 5. threads > 1 repeats byte-for-byte identically across runs for fixed (seed, threads),
    //    produces non-empty imagery, and varies with seed / thread count.
    for threads in [2, 4, 8] {
        let a = still.render_threads(threads).expect("mt RGB run 1");
        let b = still.render_threads(threads).expect("mt RGB run 2");
        assert_eq!(a, b, "threads={threads} RGB must repeat identically");
        assert!(
            a.iter().any(|&v| v > 0),
            "threads={threads} RGB must produce non-empty image"
        );
        let ra = still.render_rgba_threads(threads).expect("mt RGBA run 1");
        let rb = still.render_rgba_threads(threads).expect("mt RGBA run 2");
        assert_eq!(ra, rb, "threads={threads} RGBA must repeat identically");
    }
    let mt4_seed1 = still.render_threads(4).expect("mt4 seed1");
    let still_seed2 = RenderRequest::from_scene(&scene, 64, 48, 25, PREVIEW_SEED + 7)
        .resolve(&scene)
        .expect("resolve seed2");
    let mt4_seed2 = still_seed2.render_threads(4).expect("mt4 seed2");
    assert_ne!(mt4_seed1, rgb_single, "multi-thread streams must differ from single-thread stream");
    assert_ne!(mt4_seed1, mt4_seed2, "different seeds must produce different output");

    // 6. Fail-closed thread bounds.
    for bad in [0, MAX_RENDER_THREADS + 1, usize::MAX] {
        assert!(still.render_threads(bad).is_err());
        assert!(still.render_rgba_threads(bad).is_err());
        assert!(still.render_cancellable_threads(bad, &|| false).is_err());
        assert!(still.render_rgba_cancellable_threads(bad, &|| false).is_err());
        assert!(still
            .render_with_raster_threads(bad, |_| Ok(()), &|| false)
            .is_err());
    }

    // 7. Cooperative cancellation: immediate and mid-flight.
    let always = AtomicBool::new(true);
    assert_eq!(
        still
            .render_cancellable_threads(4, &|| always.load(Ordering::Relaxed))
            .unwrap_err(),
        "render cancelled"
    );
    assert_eq!(
        still
            .render_rgba_cancellable_threads(4, &|| always.load(Ordering::Relaxed))
            .unwrap_err(),
        "render cancelled"
    );
    let big_still = RenderRequest::from_scene(&scene, 160, 120, 100, PREVIEW_SEED)
        .resolve(&scene)
        .expect("resolve big");
    let polls = AtomicUsize::new(0);
    let err = big_still
        .render_cancellable_threads(4, &|| polls.fetch_add(1, Ordering::Relaxed) >= 5)
        .unwrap_err();
    assert_eq!(err, "render cancelled");
}

#[test]
fn o3_pr3_variations_and_modes_match_pinned_java_bits() {
    use crate::scene::{DcDModulus, Intersection, PostHeat, XTrb};

    // 1. Pinned Temurin 8u512-b09 JWildfire 9.20 64-bit reference values (vp init = (0.1, -0.2, 0.3)).
    let check_add2 = |label: &str, [dx, dy]: [f64; 2], exp_x: u64, exp_y: u64| {
        assert_eq!((0.1 + dx).to_bits(), exp_x, "{label} x");
        assert_eq!((-0.2 + dy).to_bits(), exp_y, "{label} y");
    };
    let check_add3 = |label: &str, [dx, dy, dz]: [f64; 3], exp_x: u64, exp_y: u64, exp_z: u64| {
        assert_eq!((0.1 + dx).to_bits(), exp_x, "{label} x");
        assert_eq!((-0.2 + dy).to_bits(), exp_y, "{label} y");
        assert_eq!((0.3 + dz).to_bits(), exp_z, "{label} z");
    };

    check_add2(
        "jac_cn",
        cluster_o3_p3::jac_cn([0.45, -0.65], 0.37, 0.8),
        0x3feeef79c2468b0c_u64,
        0x3fb06d71559b57ec_u64,
    );
    check_add2(
        "jac_cn_neg",
        cluster_o3_p3::jac_cn([0.45, -0.65], -0.4, 0.8),
        0x3ff1132b21c46926_u64,
        0x3fc0230d47bc4508_u64,
    );
    check_add2(
        "jac_cn_zero",
        cluster_o3_p3::jac_cn([0.45, -0.65], 0.0, 0.8),
        0x3ff02d7a3f6ebaec_u64,
        0x3fb79b91fa215ac8_u64,
    );
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "xtrb",
            cluster_o3_p3::xtrb(
                [0.45, -0.65],
                XTrb::new(3, 1.2, 0.4, 0.9, 0.8, 1.1),
                0.75,
                &mut rng,
            ),
            0x3f9c98b71714dc64_u64,
            0x3fd2bc658347036b_u64,
        );
    }
    check_add2(
        "squarize",
        cluster_o3_p3::squarize([0.45, -0.65], 0.8),
        0x3fe2cdd3b9ec8160_u64,
        0xbfeaa379c8aeaf76_u64,
    );
    {
        let mut rng = Marsaglia::seeded(12345);
        let rangle = std::f64::consts::PI * 32.0 / 180.0;
        let s = crate::fast_sin::sin(rangle);
        let c = crate::fast_sin::cos(rangle);
        let mut old_color = 0.5;
        let (delta, col) = cluster_o3_p3::dc_dmodulus(
            [0.45, -0.65],
            DcDModulus {
                x: 1.5,
                y: 1.2,
                angle: 32.0,
                coscos: c * c,
                sinsin: s * s,
                sincos: s * c,
                shiftx: 0.1,
                shifty: -0.15,
                color1: 0.2,
                speed1: 0.3,
                color2: 0.8,
                speed2: -0.2,
                square: true,
            },
            0.8,
            &mut old_color,
            &mut rng,
        );
        check_add2(
            "dc_dmodulus",
            delta,
            0xbfefd53c1f94acf7_u64,
            0x3fbaaf829e1a6074_u64,
        );
        assert_eq!(col.to_bits(), 0x3fd947ae147ae148_u64, "dc_dmodulus col");
    }
    {
        // Omitted dc_dmodulus_angle matches explicit angle="45" (JWildfire Flame.makeCopy replays setParameter).
        let base = include_str!("../../../../fixtures/translation-only.flame");
        let omitted = crate::scene::parse(&base.replace(r#"linear3D="0.75""#, r#"dc_dmodulus="0.8""#))
            .expect("omitted dc_dmodulus_angle parses");
        let explicit = crate::scene::parse(
            &base.replace(r#"linear3D="0.75""#, r#"dc_dmodulus="0.8" dc_dmodulus_angle="45""#),
        )
        .expect("explicit dc_dmodulus_angle=45 parses");
        let (VariationKind::DcDModulus(a), VariationKind::DcDModulus(b)) = (
            omitted.layers[0].transforms[0].variations[0].kind,
            explicit.layers[0].transforms[0].variations[0].kind,
        ) else {
            panic!("expected DcDModulus");
        };
        assert_eq!(a.coscos.to_bits(), b.coscos.to_bits());
        assert_eq!(a.sinsin.to_bits(), b.sinsin.to_bits());
        assert_eq!(a.sincos.to_bits(), b.sincos.to_bits());
        assert_ne!(a.coscos, 0.0, "default angle=45 must produce nonzero coscos");
    }
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "intersection",
            cluster_o3_p3::intersection(
                [0.45, -0.65],
                Intersection {
                    xwidth: 3.5,
                    xtilesize: 0.6,
                    xmod1: 0.4,
                    xmod2: 1.2,
                    xheight: 0.7,
                    yheight: 5.0,
                    ytilesize: 0.5,
                    ymod1: 0.3,
                    ymod2: 1.0,
                    ywidth: 0.5,
                },
                &mut rng,
            ),
            0xbff6e147ae147ae0_u64,
            0x3f916872b020c488_u64,
        );
    }
    check_add3(
        "linearT3D",
        cluster_o3_p3::linear_t3d([-0.45, 0.0, 0.25], [1.4, 2.0, 0.75], 0.8),
        0xbfc4ae513de1b2a9_u64,
        0xbfc999999999999a_u64,
        0x3fe2a6a5c2994b1f_u64,
    );
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "starblur",
            cluster_o3_p3::starblur(7, 0.55, 0.8, &mut rng),
            0x3fd35b1b2d570022_u64,
            0xbfbfb6d3897bda91_u64,
        );
    }
    check_add2(
        "circlize2",
        cluster_o3_p3::circlize2([0.45, -0.65], 0.25, 0.8),
        0x3fde3d2a491e2dfc_u64,
        0xbfea1e00da55f44c_u64,
    );
    check_add2(
        "murl",
        cluster_o3_p3::murl([0.45, -0.65], 0.35, 3, 0.8),
        0x3fe2751529760b9a_u64,
        0xbfeb643667beb47a_u64,
    );
    {
        let mut rng = Marsaglia::seeded(12345);
        let b = cluster_o3_p3::boarders2_point([0.45, -0.65], 0.45, 0.6, 0.3, 0.8, &mut rng);
        check_add2(
            "boarders2",
            b,
            0x3fde978d4fdf3b66_u64,
            0xbfe6978d4fdf3b66_u64,
        );
        assert_eq!(b[0].to_bits(), 0x3fd83126e978d4ff_u64, "pre_boarders2 ax");
        assert_eq!(b[1].to_bits(), 0xbfe03126e978d4ff_u64, "pre_boarders2 ay");
    }
    check_add2(
        "handkerchief",
        cluster_o3_p3::handkerchief([0.45, -0.65], 0.8),
        0xbf90bef168bce634_u64,
        0xbfd3d5b147426f72_u64,
    );
    {
        let [rx, ry] = cluster_o3_p3::rays2([0.45, -0.65], 0.8);
        assert_eq!(rx.to_bits(), 0xbfc12ed99dc43fc9_u64, "rays2 x");
        assert_eq!(ry.to_bits(), 0x3fb7cab729371d3e_u64, "rays2 y");
    }
    check_add2(
        "ortho_in",
        cluster_o3_p3::ortho([0.45, -0.35], 0.7, -0.4, 0.8),
        0x3fdb7b86ee9e22f6_u64,
        0xbfa196333e37f8ec_u64,
    );
    check_add2(
        "ortho_out",
        cluster_o3_p3::ortho([-1.25, 0.85], 0.7, -0.4, 0.8),
        0xbff8dd53161079a6_u64,
        0x3fbe677f163eb060_u64,
    );
    check_add3(
        "cylinder_apo",
        cluster_o3_p3::cylinder_apo([0.45, -0.65], 0.8),
        0x3fdcab948b2dd1b8_u64,
        0xbfe70a3d70a3d70a_u64,
        0x3ff05362939e7fac_u64,
    );
    check_add2(
        "hyperbolic",
        cluster_o3_p3::hyperbolic([0.45, -0.65], 0.8),
        0x3fe5a1cac0831270_u64,
        0xbfe70a3d70a3d70c_u64,
    );
    check_add2(
        "tanh",
        cluster_o3_p3::tanh_var([0.45, -0.65], 0.8).expect("nonzero denom"),
        0x3fe2a71edd112908_u64,
        0xbfe4e7b1f910719d_u64,
    );
    check_add2(
        "eSwirl",
        cluster_o3_p3::e_swirl([0.45, -0.65], 0.34, -0.06, 0.7),
        0x3fe7ea008b6a6a17_u64,
        0xbfe09ebf08691125_u64,
    );
    check_add3(
        "butterfly3D",
        cluster_o3_p3::butterfly_3d([0.45, -0.65], 0.8),
        0x3fd233afa70ff504_u64,
        0xbfe7727ae03edf10_u64,
        0x3fd9f0410b65b6f6_u64,
    );
    {
        let mut v = [0.1, -0.2, 0.3];
        cluster_o3_p3::sphere_nja([0.45, -0.65, 0.25], [0.1, -0.2, 0.3], 1.3, 0.8, &mut v);
        assert_eq!(v[0].to_bits(), 0x3fd97acc2f88b084_u64, "sphere_nja x");
        assert_eq!(v[1].to_bits(), 0xbfe4f383432103c4_u64, "sphere_nja y");
        assert_eq!(v[2].to_bits(), 0xbfb155d121a22d7c_u64, "sphere_nja z");
    }
    {
        let [px, py, pz] = cluster_o3_p3::post_heat(
            [0.1, -0.2, 0.3],
            PostHeat {
                theta_period: 1.2,
                theta_phase: 0.3,
                theta_amp: 0.5,
                phi_period: 0.9,
                phi_phase: 0.0,
                phi_amp: 0.4,
                r_period: 1.5,
                r_phase: 0.0,
                r_amp: 0.25,
            },
            0.8,
        );
        assert_eq!(px.to_bits(), 0x3fc4e99f8216dd63_u64, "post_heat x");
        assert_eq!(py.to_bits(), 0xbfd78cc6ec91b2fa_u64, "post_heat y");
        assert_eq!(pz.to_bits(), 0x3fda32e1ed383a95_u64, "post_heat z");
    }
    check_add2(
        "target",
        cluster_o3_p3::target([0.45, -0.65], 0.7, -0.5, 0.85),
        0x3fc775e6a77659d4_u64,
        0xbfef8eb4b7e5f2c8_u64,
    );
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "asteria",
            cluster_o3_p3::asteria([0.45, -0.65], 0.35, 0.8, &mut rng),
            0x3fd6251af8cca909_u64,
            0xbfdfc33ca514cca9_u64,
        );
    }
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "glynnSim3_in",
            cluster_o3_p3::glynn_sim3([0.45, -0.65], 1.0, 0.2, 0.6, 2.0, 0.8, &mut rng),
            0xbfd2d4562ac110e8_u64,
            0x3fe59c48b647ffa4_u64,
        );
    }
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "glynnSim3_out",
            cluster_o3_p3::glynn_sim3([1.45, -0.65], 1.0, 0.2, 0.6, 2.0, 0.8, &mut rng),
            0x3ff428f5c28f5c29_u64,
            0xbfe70a3d70a3d70a_u64,
        );
    }
    {
        let mut rng = Marsaglia::seeded(12345);
        check_add2(
            "juliaq",
            cluster_o3_p3::juliaq([0.45, -0.65], 5, 2, 0.8, &mut rng),
            0x3fa8664fd7379a10_u64,
            0xbfeda497fb91d128_u64,
        );
    }
    check_add2(
        "escher",
        cluster_o3_p3::escher([0.45, -0.65], 0.45, 0.8),
        0x3fe183b3c665329e_u64,
        0xbfeb365b2f83c52c_u64,
    );

    // 2. End-to-end Point::apply verification for CropNormal (clamp & zero/hide), DcCylinder (4-draw init + ring buffer),
    //    ColorType::Distance, and PreMirror (post_mirror_wf_fx_priority="-1").
    let make_transform = |color_type: ColorType, variations: Vec<crate::scene::Variation>| Transform {
        draw_mode: DrawMode::Normal,
        color_type,
        weight: 1.0,
        chaos: None,
        color: 0.2,
        symmetry: 0.5,
        affine: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        affine_yz_zx: [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]; 2],
        post: [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]; 3],
        variations,
        weighting_field: None,
        attractor: None,
        plot_formulas: Vec::new(),
        color_mods: [[0.5, 0.0]; 4],
        subflames: Vec::new(),
            glitchy2: Vec::new(),
            priority_overrides: Vec::new(),
            pre_stabilize_tables: Vec::new(),
    };
    {
        let t_clamp = make_transform(
            ColorType::Distance,
            vec![crate::scene::Variation {
                amount: 0.8,
                kind: VariationKind::CropNormal {
                    bounds: [-0.5, 0.5, -0.4, 0.4],
                    scatter: 0.25,
                    zero: false,
                },
            }],
        );
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(&t_clamp, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.85,
            y: -0.65,
            z: 0.25,
            color: 0.35,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(&t_clamp, &mut rng, &mut st, true);
        assert!(!p.hidden);
        assert_eq!(p.x.to_bits(), 0x3fd791a8cfa25685_u64, "crop_clamp x");
        assert_eq!(p.y.to_bits(), 0xbfd3deef0c27bddf_u64, "crop_clamp y");
        assert_eq!(p.z.to_bits(), (0.8 * 0.25_f64).to_bits(), "crop_clamp z");
        assert!(p.palette_color.is_none());
        let expected_dist = crate::fast_sqrt::sqrt(
            (0.85 - p.x).powi(2) + (-0.65 - p.y).powi(2) + (0.25 - p.z).powi(2),
        );
        let expected_idx = (((0.2 + expected_dist * 1.5) * 254.0 + 0.5) as i32 % 256) as usize;
        assert_eq!(p.direct_palette_index, Some(expected_idx), "exact DISTANCE palette index");

        // NONE preserves direct_palette_index; DIFFUSION replaces it with palette_color.
        let t_none = make_transform(
            ColorType::None,
            vec![crate::scene::Variation {
                amount: 1.0,
                kind: VariationKind::Linear3D,
            }],
        );
        let mut st_none = VariationState::new(&t_none, &mut rng);
        p.apply(&t_none, &mut rng, &mut st_none, true);
        assert_eq!(p.direct_palette_index, Some(expected_idx), "NONE preserves DISTANCE index");
        assert!(p.palette_color.is_none());

        let t_diff = make_transform(
            ColorType::Diffusion,
            vec![crate::scene::Variation {
                amount: 1.0,
                kind: VariationKind::Linear3D,
            }],
        );
        let mut st_diff = VariationState::new(&t_diff, &mut rng);
        p.apply(&t_diff, &mut rng, &mut st_diff, true);
        assert!(p.direct_palette_index.is_none(), "DIFFUSION clears direct DISTANCE index");
        assert_eq!(p.palette_color, Some(p.color));

        // Mutated public Transform with negative DISTANCE index must return Err, never panic.
        let base_xml = include_str!("../../../../fixtures/translation-only.flame");
        let mut mutated = crate::scene::parse(&base_xml.replace(
            r#"linear3D="0.75""#,
            r#"color_type="DISTANCE" linear3D="0.75""#,
        ))
        .expect("valid DISTANCE scene");
        mutated.layers[0].transforms[0].color = -0.1;
        mutated.layers[0].transforms[0].symmetry = -1.0;
        let still = RenderRequest::from_scene(&mutated, 16, 12, 1, PREVIEW_SEED)
            .resolve(&mutated)
            .expect("resolve mutated scene");
        let err = still.render().unwrap_err();
        assert!(
            err.contains("distance color index out of range"),
            "expected out-of-range error, got `{err}`"
        );

        let t_zero = make_transform(
            ColorType::None,
            vec![crate::scene::Variation {
                amount: 0.8,
                kind: VariationKind::CropNormal {
                    bounds: [-0.5, 0.5, -0.4, 0.4],
                    scatter: 0.0,
                    zero: true,
                },
            }],
        );
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(&t_zero, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.85,
            y: -0.65,
            z: 0.25,
            color: 0.35,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(&t_zero, &mut rng, &mut st, true);
        assert!(p.hidden);
        assert_eq!(p.x, 0.0);
        assert_eq!(p.y, 0.0);
        assert_eq!(p.z, 0.0, "crop zero early return skips preserve_z");
    }
    {
        let t_cyl = make_transform(
            ColorType::Diffusion,
            vec![crate::scene::Variation {
                amount: 0.8,
                kind: VariationKind::DcCylinder {
                    offset: 0.2,
                    angle: 0.4,
                    scale: 0.6,
                    x: 0.25,
                    y: 0.35,
                    blur: 0.8,
                },
            }],
        );
        // Run DcCylinder through Point::apply for 5 steps to exercise full ring wrap (index 0..3 -> 0) and exact RNG advancement.
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(&t_cyl, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.45,
            y: -0.65,
            z: 0.25,
            color: 0.35,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        let mut expected_rng = Marsaglia::seeded(12345);
        let mut expected_draws = [
            expected_rng.next(),
            expected_rng.next(),
            expected_rng.next(),
            expected_rng.next(),
        ];
        let ldcs = 1.0 / 0.6;
        for step in 0..5 {
            let (ax, ay) = (p.x, p.y);
            p.apply(&t_cyl, &mut rng, &mut st, true);
            let a = expected_rng.next() * std::f64::consts::TAU;
            let sr = crate::fast_sin::sin(a);
            let cr = crate::fast_sin::cos(a);
            let rr = 0.8 * (expected_draws.iter().sum::<f64>() - 2.0);
            expected_draws[step & 3] = expected_rng.next();
            let ex = 0.8 * crate::fast_sin::sin(ax + rr * sr) * 0.25;
            let ey = rr + ay * 0.35;
            let ez = 0.8 * crate::fast_sin::cos(ax + rr * cr);
            let ecol = (0.5
                * (ldcs
                    * (crate::fast_sin::cos(0.4) * ex + crate::fast_sin::sin(0.4) * ey + 0.2)
                    + 1.0))
                .abs()
                % 1.0;
            assert_eq!(p.x.to_bits(), ex.to_bits(), "dc_cylinder step {step} x");
            assert_eq!(p.y.to_bits(), ey.to_bits(), "dc_cylinder step {step} y");
            assert_eq!(p.z.to_bits(), ez.to_bits(), "dc_cylinder step {step} z");
            assert_eq!(p.color.to_bits(), ecol.to_bits(), "dc_cylinder step {step} col");
        }
        assert_eq!(rng.next().to_bits(), expected_rng.next().to_bits(), "dc_cylinder post-wrap RNG alignment");
    }
    {
        // PreMirror (post_mirror_wf_fx_priority="-1") with nonzero color_shift + staged neighbor + FTOI axis threshold.
        let t_pm = make_transform(
            ColorType::Diffusion,
            vec![
                crate::scene::Variation {
                    amount: 1.0,
                    kind: VariationKind::PreMirror {
                        axis: [true, true, true],
                        shift: [0.2, -0.1, 0.3],
                        scale: [1.5, 0.8],
                        color_shift: [0.15, 0.25, 0.35],
                    },
                },
                crate::scene::Variation {
                    amount: 1.0,
                    kind: VariationKind::Linear3D,
                },
            ],
        );
        let mut rng = Marsaglia::seeded(7);
        let mut st = VariationState::new(&t_pm, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
            x: 0.4,
            y: -0.3,
            z: 0.5,
            color: 0.2,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        let mut expected_rng = Marsaglia::seeded(7);
        let (mut ax, mut ay, mut az) = (0.4_f64, -0.3_f64, 0.5_f64);
        let mut col: f64 = 0.2 * 0.75 + 0.2 * 0.25;
        if expected_rng.next() < 0.5 {
            ax = 1.5 * (-ax - 0.2);
            ay *= 0.8;
            col = (col + 0.15) % 1.0;
        }
        if expected_rng.next() < 0.5 {
            ax *= 1.5;
            ay = 0.8 * (-ay - -0.1);
            col = (col + 0.25) % 1.0;
        }
        if expected_rng.next() < 0.5 {
            az = -az - 0.3;
            col = (col + 0.35) % 1.0;
        }
        p.apply(&t_pm, &mut rng, &mut st, true);
        assert_eq!(p.x.to_bits(), ax.to_bits());
        assert_eq!(p.y.to_bits(), ay.to_bits());
        assert_eq!(p.z.to_bits(), az.to_bits());
        assert_eq!(p.color.to_bits(), col.to_bits());
    }
    // 4096x4096 solid must be rejected at threads=1 by peak memory budget before allocation.
    {
        let solid_base = include_str!("../../../../fixtures/solid-waves22.flame")
            .replace(
                r#"sld_render_shadow_type="FAST""#,
                r#"sld_render_shadow_type="OFF""#,
            )
            .replace(r#"size="160 120""#, r#"size="4096 4096""#);
        let err =
            crate::validate_solid_still(&solid_base, 4096, 4096, 1, PREVIEW_SEED, 1, true, true)
                .unwrap_err();
        assert!(
            err.contains("solid raster exceeds memory budget"),
            "expected solid memory budget error, got `{err}`"
        );
    }

    // 3. Fail-closed parser guards for PR 3 modes & variations.
    let base = include_str!("../../../../fixtures/translation-only.flame");
    for (label, xml, expected) in [
        (
            "xtrb_power_zero",
            base.replace(r#"linear3D="0.75""#, r#"xtrb="0.5" xtrb_power="0""#),
            "xtrb_power must round to a nonzero integer",
        ),
        (
            "xtrb_radius_zero",
            base.replace(r#"linear3D="0.75""#, r#"xtrb="0.5" xtrb_radius="0""#),
            "xtrb_radius must be nonzero",
        ),
        (
            "starblur_power_zero",
            base.replace(r#"linear3D="0.75""#, r#"starblur="0.5" starblur_power="0.1""#),
            "starblur_power must round to a nonzero integer",
        ),
        (
            "juliaq_power_zero",
            base.replace(r#"linear3D="0.75""#, r#"juliaq="0.5" juliaq_power="0.1""#),
            "juliaq_power must round to a nonzero integer",
        ),
        (
            "sphere_nja_stretch_zero",
            base.replace(r#"linear3D="0.75""#, r#"sphere_nja="0.5" sphere_nja_stretch="0""#),
            "sphere_nja_stretch must be nonzero",
        ),
        (
            "dc_cylinder_bad_desc_hex",
            base.replace(
                r#"linear3D="0.75""#,
                r#"dc_cylinder#1#="0.5" dc_cylinder#1#_description="G""#,
            ),
            "invalid dc_cylinder_description hex",
        ),
        (
            "premirror_single_quote",
            base.replace(
                r#"linear3D="0.75""#,
                r#"linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority='-1'"#,
            ),
            "pre post_mirror_wf requires canonical double-quoted attributes",
        ),
        (
            "premirror_newline_tag",
            base.replace(
                "<xform ",
                "<xform\n  ",
            )
            .replace(
                r#"linear3D="0.75""#,
                r#"linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority="-1""#,
            ),
            "pre post_mirror_wf requires canonical double-quoted attributes",
        ),
        (
            "target_missing_params",
            base.replace(r#"linear3D="0.75""#, r#"target="0.5" target_even="0.1""#),
            "missing target_odd",
        ),
        (
            "juliaq_missing_power",
            base.replace(r#"linear3D="0.75""#, r#"juliaq="0.5" juliaq_divisor="2""#),
            "missing juliaq_power",
        ),
        (
            "is_looped_invalid",
            base.replace(r#"scale="50""#, r#"scale="50" is_looped="2""#),
            "is_looped must be 0 or 1",
        ),
        (
            "size_too_large",
            base.replace(r#"size="160 120""#, r#"size="20000 120""#),
            "invalid size, camera or tone settings",
        ),
        (
            "brightness_negative",
            base.replace(r#"brightness="4.0""#, r#"brightness="-0.5""#),
            "invalid size, camera or tone settings",
        ),
        (
            "dup_prepost_circlize",
            base.replace(
                r#"linear3D="0.75""#,
                r#"linear3D="0.75" prepost_circlize="0.5" prepost_circlize#1#="0.3""#,
            ),
            "multiple prepost_circlize variations on one transform are unsupported",
        ),
        (
            "dla_wf_nondet",
            base.replace(r#"linear3D="0.75""#, r#"dla_wf="0.5""#),
            "unsupported xform attribute: dla_wf",
        ),
        (
            "post_brush_stroke_ext",
            base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" post_brush_stroke_wf="0.5""#),
            "unsupported xform attribute: post_brush_stroke_wf",
        ),
        (
            "orphan_lt_pow",
            base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" lT_powX="1.2""#),
            "linearT3D parameters require a linearT3D variation",
        ),
        (
            "orphan_dc_cyl",
            base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" cyl_x="0.2""#),
            "dc_cylinder parameters require a dc_cylinder variation",
        ),
    ] {
        assert_ne!(xml, base, "{label}: fixture replacement anchor did not match");
        let err = crate::scene::parse(&xml).err().unwrap_or_default();
        assert!(
            err.contains(expected),
            "{label}: expected `{expected}`, got `{err}`"
        );
    }
    // Positive parser checks for raised XML size, brightness=0, negative low_density_brightness, is_looped, DISTANCE, PreMirror.
    for (label, xml) in [
        (
            "4k_size_neg_ldb_looped",
            base.replace(r#"size="160 120""#, r#"size="3600 2400" is_looped="0" low_density_brightness="-4.64""#),
        ),
        (
            "brightness_zero",
            base.replace(r#"brightness="4.0""#, r#"brightness="0.0""#),
        ),
        (
            "distance_and_premirror",
            base.replace(
                r#"linear3D="0.75""#,
                r#"color_type="DISTANCE" linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority="-1" post_mirror_wf_xaxis="0.49999999999999994""#,
            ),
        ),
        (
            "xtrb_i32_min_power",
            base.replace(r#"linear3D="0.75""#, r#"xtrb="0.5" xtrb_power="-2147483648""#),
        ),
        (
            "indexed_alt_params",
            base.replace(
                r#"linear3D="0.75""#,
                r#"linearT3D#1#="0.5" lT_powX="1.25" dc_cylinder#1#="0.3" cyl_x="0.2" dc_cylinder#1#_description="6162""#,
            ),
        ),
        (
            "final_only_circlize",
            base.replace(
                "</flame>",
                "  <finalxform color=\"0\" symmetry=\"1\" prepost_circlize=\"0.4\" coefs=\"1 0 0 1 0 0\" />\n</flame>",
            ),
        ),
    ] {
        assert_ne!(xml, base, "{label}: fixture replacement anchor did not match");
        assert!(
            crate::scene::parse(&xml).is_ok(),
            "{label}: expected Ok, got {:?}",
            crate::scene::parse(&xml).err()
        );
    }
}

#[test]
fn v2_pr3_variations_match_pinned_java_920_bits_and_enforce_guards() {
    let ax = 0.45_f64;
    let ay = -0.65_f64;
    let az = 0.25_f64;
    let amt = 0.8_f64;
    let seed = 12345_i64;

    let check3 = |label: &str, got: [f64; 3], exp: [u64; 3]| {
        assert_eq!(got[0].to_bits(), exp[0], "{label} x bits");
        assert_eq!(got[1].to_bits(), exp[1], "{label} y bits");
        assert_eq!(got[2].to_bits(), exp[2], "{label} z bits");
    };
    let check2 = |label: &str, got: [f64; 2], ex: u64, ey: u64| {
        assert_eq!(got[0].to_bits(), ex, "{label} x bits");
        assert_eq!(got[1].to_bits(), ey, "{label} y bits");
    };

    // Pinned Java 9.20 (Temurin 8u512-b09) reference bits for Wave 3A + 3B + 3C + dc_perlin.
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "post_colorscale_wf",
            cluster_v2_p3::post_colorscale_wf(
                [ax, ay, az],
                0.37,
                crate::scene::PostColorScaleWf {
                    scale_x: 0.0,
                    scale_y: 0.0,
                    scale_z: 0.5,
                    offset_z: 0.0,
                    reset_z: 0.0,
                    sides: 0.0,
                },
                amt,
                &mut rng,
            ),
            [0x3fdccccccccccccd, 0xbfe4cccccccccccd, 0x3fd978d4fdf3b646],
        );
    }
    {
        let mut out = [0.0; 3];
        cluster_v2_p3::onion2(
            [ax, ay, az],
            crate::scene::Onion2 {
                meeting_pt: 0.5,
                circle_a: 1.0,
                circle_b: 1.0,
                shift: [0.0; 3],
                top_crop: 0.0,
                stretch: 1.0,
            },
            amt,
            &mut out,
        );
        check3(
            "onion2",
            out,
            [0x3fd9e472291c4b88, 0xbfe2b336013f1a1c, 0xbfe90ae0972f0b59],
        );
    }
    check3(
        "sph3D",
        cluster_v2_p3::sph3d([ax, ay, az], 0.75, 1.0, amt),
        [0x3fe427c02cca1cd5, 0xbfed1cf924406289, 0x3fd6650e6aa7ae42],
    );
    check2(
        "devil_warp",
        cluster_v2_p3::devil_warp(
            [ax, ay],
            crate::scene::DevilWarp {
                a: 2.0,
                b: 1.0,
                effect: 1.0,
                warp: 0.5,
                rmin: -0.24,
                rmax: 100.0,
            },
        ),
        0x3fd9feefe4091d81,
        0xbfe2c657ebcdb1c1,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "parallel",
            cluster_v2_p3::parallel(
                [ax, ay],
                crate::scene::ParallelVar {
                    x1width: 5.0,
                    x1tilesize: 0.5,
                    x1mod1: 0.3,
                    x1mod2: 1.0,
                    x1height: 0.5,
                    x1move: 1.0,
                    x2width: 5.0,
                    x2tilesize: 0.5,
                    x2mod1: 0.3,
                    x2mod2: 1.0,
                    x2height: 0.5,
                    x2move: 1.0,
                },
                amt,
                &mut rng,
            ),
            0xbffc666666666666,
            0x3fed99999999999a,
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "phoenix_julia",
            cluster_v2_p3::phoenix_julia([ax, ay], 3.0, 1.0, -0.5, 0.0, amt, &mut rng),
            0xbfb4fdfe1d82b127,
            0x3fe78679a3df3279,
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "glynnia3",
            cluster_v2_p3::glynnia3([ax, ay], 1.0, 1.0, 0.0, 0.0, amt, amt, &mut rng).unwrap(),
            0xbfe980d4dc0b2e48,
            0xbfdab999d9e9db44,
        );
    }
    check2(
        "collideoscope",
        cluster_v2_p3::collideoscope([ax, ay], 0.2, 1, amt),
        0xbf8d7ee8560f5416,
        0xbfe43bbb713bd2f4,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "pointgrid3d_wf",
            cluster_v2_p3::pointgrid3d_wf(
                crate::scene::PointGrid3DWf {
                    xmin: -3.0,
                    xmax: 3.0,
                    xcount: 10,
                    ymin: -3.0,
                    ymax: 3.0,
                    ycount: 10,
                    zmin: -1.0,
                    zmax: 1.0,
                    zcount: 10,
                    distortion: 2.3,
                    seed: 1234,
                },
                amt,
                &mut rng,
            ),
            [0xbff5f83d94096120, 0xbfff47cfe5663db4, 0xbfcbea9b5204a200],
        );
    }
    check2(
        "spin_z",
        cluster_v2_p3::spin_z([ax, ay], amt),
        0xbfdeaa0d0d034580,
        0xbfe41f6dadce5214,
    );
    check2(
        "secant2",
        cluster_v2_p3::secant2([ax, ay], amt).unwrap(),
        0x3fd70a3d70a3d70b,
        0x3fc88e58911e8a6d,
    );
    check2(
        "csc",
        cluster_v2_p3::csc([ax, ay], amt).unwrap(),
        0x3fe41dbc55ba555e,
        0x3fe7ce702afc9cfe,
    );
    check2(
        "sec",
        cluster_v2_p3::sec([ax, ay], amt).unwrap(),
        0x3fe5ac7f48c30096,
        0xbfc7f0d3c636a059,
    );
    check2(
        "sech",
        cluster_v2_p3::sech([ax, ay], amt).unwrap(),
        0x3fea6f97329151f2,
        0x3fd0f521b2d2996c,
    );
    check2(
        "sin",
        cluster_v2_p3::sin_var([ax, ay], amt),
        0x3fdb248f70314dc9,
        0xbfe00fa02d2cc413,
    );
    check2(
        "sinusoidal",
        cluster_v2_p3::sinusoidal([ax, ay], amt),
        0x3fd6452e24c76b51,
        0xbfdefc4c9c1fbf7a,
    );
    check2(
        "tan",
        cluster_v2_p3::tan_var([ax, ay], amt).unwrap(),
        0x3fcef0a3412bbfbc,
        0xbfe0c550418a08c8,
    );
    check2(
        "fisheye",
        cluster_v2_p3::fisheye([ax, ay], amt),
        0xbfe296158c915b7c,
        0x3fd9bc1dd6531c35,
    );
    check2(
        "bent",
        cluster_v2_p3::bent([ax, ay], amt),
        0x3fd70a3d70a3d70b,
        0xbfd0a3d70a3d70a4,
    );
    check2(
        "flipcircle",
        cluster_v2_p3::flipcircle([ax, ay], amt),
        0x3fd70a3d70a3d70b,
        0x3fe0a3d70a3d70a4,
    );
    check2(
        "spiralwing",
        cluster_v2_p3::spiralwing([ax, ay], amt),
        0x3fe073bf1bb673d4,
        0x3fbb05d8e1a7f8b8,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "noise",
            cluster_v2_p3::noise_var([ax, ay], amt, &mut rng),
            0xbf9202aabca73756,
            0xbface1f7fc880841,
        );
    }
    check2(
        "perspective",
        cluster_v2_p3::perspective([ax, ay], 0.62, 2.2, amt).unwrap(),
        0x3fd283f5f8897a4a,
        0xbfce10bb3fa0174d,
    );
    check2(
        "circus",
        cluster_v2_p3::circus([ax, ay], 0.92, amt),
        0x3fd532617c1bda50,
        0xbfde9e1b089a0275,
    );
    check2(
        "circlesplit",
        cluster_v2_p3::circlesplit([ax, ay], 1.0, 0.5, amt),
        0x3fe2ce4ea8806c38,
        0xbfeb29ffd6f2636f,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        let (out, hidden) = cluster_v2_p3::crop3d(
            [1.5, ay, az],
            crate::scene::Crop3D {
                left: -1.0,
                right: 1.0,
                top: -1.0,
                bottom: 1.0,
                floor: -1.0,
                ceiling: 1.0,
                scatter_area: 0.0,
                zero: false,
            },
            amt,
            &mut rng,
        );
        assert!(!hidden);
        check3(
            "crop3D",
            out,
            [0x3fe999999999999a, 0xbfe0a3d70a3d70a4, 0x3fc999999999999a],
        );
    }
    {
        let mut aff = [ax, ay, az];
        check3(
            "lazysensen",
            cluster_v2_p3::lazysensen_mutate(&mut aff, [1.0, 1.0, 0.0], amt),
            [0x3fd70a3d70a3d70b, 0xbfe0a3d70a3d70a4, 0x3fc999999999999a],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        let mut st = BlurState::<4>::new(&mut rng);
        check3(
            "exblur",
            cluster_v2_p3::exblur(
                [ax, ay, az],
                crate::scene::ExBlur {
                    dist: 0.5,
                    r: 0.25,
                    origin: [0.0; 3],
                },
                amt,
                &mut st,
                &mut rng,
            ),
            [0xbfc6dada14e6b2f5, 0x3fc6ccd1135afef7, 0xbfa7a1e5d98d8261],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "pie",
            cluster_v2_p3::pie(6.0, 0.0, 0.5, amt, &mut rng),
            0xbfc8bf978028c6e9,
            0x3fd2a5755e8a1517,
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "pie3D",
            cluster_v2_p3::pie3d(7.0, 0.0, 0.5, amt, &mut rng),
            [0xbfb88c5cf7e181e6, 0x3fd5854fadc12b5a, 0x3fbeaa9bf2d2d50b],
        );
    }
    check2(
        "blob",
        cluster_v2_p3::blob([ax, ay], 0.3, 1.2, 6.0, amt),
        0x3fd62cbd9d8503dd,
        0xbfe003de4718f48d,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "vogel",
            cluster_v2_p3::vogel([ax, ay], 20, 1.0, amt, &mut rng),
            0xbf9eb4220fc93f5a,
            0xc010e7f831a51811,
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "julian3Dx",
            cluster_v2_p3::julian3dx(
                [ax, ay],
                crate::scene::JuliaN3Dx {
                    power: 3,
                    dist: 1.0,
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    e: 0.0,
                    f: 0.0,
                },
                amt,
                &mut rng,
            ),
            [0x3fe6317a2b241b07, 0xbfcd974d8edaceb3, 0x3fc1c12e88e9af39],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "log_db",
            cluster_v2_p3::log_db([ax, ay], 1.0, 1.0, amt, amt, &mut rng),
            0xbfc8106e7b528566,
            0xc02aad594d4d7904,
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "cpow3",
            cluster_v2_p3::cpow3(
                [ax, ay],
                crate::scene::CPow3 {
                    r: 1.0,
                    d: 1.0,
                    divisor: 1.0,
                    spread: 1.0,
                },
                amt,
                &mut rng,
            ),
            0x3fd70a3d70a3d70b,
            0xbfe0a3d70a3d70a4,
        );
    }
    check3(
        "scry_3D",
        cluster_v2_p3::scry_3d([ax, ay, az], amt),
        [0x3fd1ed624943c8cf, 0xbfd9e51c30f0220f, 0x3fc3eb50c32edf1f],
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "conic",
            cluster_v2_p3::conic([ax, ay], 1.0, 0.0, amt, &mut rng),
            0x3fb7933f8c944a14,
            0xbfc106ca574ea747,
        );
    }
    check2(
        "layered_spiral",
        cluster_v2_p3::layered_spiral([ax, ay], 1.0, amt),
        0x3fd2af414ca06cad,
        0x3fcaf6169fad0bc7,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "flower",
            cluster_v2_p3::flower([ax, ay], 0.4, 7.0, amt, &mut rng).unwrap(),
            0xbfa126505c67f207,
            0x3fa8c5908579b2ed,
        );
    }
    check3(
        "loonie_3D",
        cluster_v2_p3::loonie_3d([ax, ay, az], amt).unwrap(),
        [0x3fd70a3d70a3d70b, 0xbfe0a3d70a3d70a4, 0x3fb999999999999a],
    );
    check2(
        "epispiral_wf",
        cluster_v2_p3::epispiral_wf([ax, ay], 4.0, amt).unwrap(),
        0xbfd35f5694183bff,
        0x3fdbfb7d0ecdabf5,
    );
    check2(
        "waves2_wf",
        cluster_v2_p3::waves2_wf(
            [ax, ay],
            crate::scene::Waves2Wf {
                scalex: 0.25,
                scaley: 0.5,
                freqx: std::f64::consts::FRAC_PI_2,
                freqy: std::f64::consts::FRAC_PI_4,
                use_cos_x: 1,
                use_cos_y: 0,
                dampx: 0.0,
                dampy: 0.0,
            },
            amt,
        ),
        0x3fddba5d0105e9b0,
        0xbfd86b5e04680c78,
    );
    check2(
        "waves4_wf",
        cluster_v2_p3::waves4_wf(
            [ax, ay],
            crate::scene::Waves2Wf {
                scalex: 0.25,
                scaley: 0.5,
                freqx: std::f64::consts::FRAC_PI_2,
                freqy: std::f64::consts::FRAC_PI_4,
                use_cos_x: 1,
                use_cos_y: 0,
                dampx: -0.05,
                dampy: 0.04,
            },
            amt,
        ),
        0x3fd33868a785874d,
        0xbfdf8573ada87b34,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "post_julia3Dq",
            cluster_v2_p3::post_julia3dq([ax, ay, az], 3, 2, amt, &mut rng),
            [0x3fb4cb2905caa52b, 0x3fe592d8e26c2fbf, 0x3fc252f40ccf5768],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "lissajous",
            cluster_v2_p3::lissajous(
                crate::scene::Lissajous {
                    tmin: -std::f64::consts::PI,
                    tmax: std::f64::consts::PI,
                    a: 3.0,
                    b: 2.0,
                    c: 0.0,
                    d: 0.0,
                    e: 0.0,
                },
                amt,
                &mut rng,
            ),
            0x3fce648843238900,
            0xbfe32b8fb3c71823,
        );
    }
    check2(
        "cell",
        cluster_v2_p3::cell([ax, ay], 0.6, amt),
        0x3fd70a3d70a3d70b,
        0xbffe147ae147ae14,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        let mut out = [0.0; 2];
        cluster_v2_p3::cell2(
            [ax, ay],
            crate::scene::Cell2 {
                size: 0.6,
                mirror_x: 1,
                mirror_y: 1,
                a: 1.0,
                space_ya: 2.0,
                space_xa: 2.0,
                space_yb: 2.0,
                space_xb: 2.0,
                move_xa: 1.0,
                space_yc: 2.0,
                move_ya: 1.0,
                space_xc: 2.0,
                space_yd: 2.0,
                move_yb: 1.0,
                space_xd: 2.0,
                move_xb: 1.0,
            },
            amt,
            &mut rng,
            &mut out,
        );
        check2("cell2", out, 0xbfd70a3d70a3d70b, 0x3ffe147ae147ae14);
    }
    check2(
        "trade",
        cluster_v2_p3::trade(
            [ax, ay],
            crate::scene::TradeVar {
                r1: 1.0,
                d1: 1.0,
                r2: 1.0,
                d2: 1.0,
            },
            amt,
        ),
        0x3fd70a3d70a3d70b,
        0xbfe0a3d70a3d70a4,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "yin_yang",
            cluster_v2_p3::yin_yang(
                [ax, ay],
                crate::scene::YinYang {
                    radius: 0.5,
                    ang1: 0.0,
                    ang2: 0.0,
                    dual_t: true,
                    outside: false,
                },
                amt,
                &mut rng,
            ),
            0x3fe28f5c28f5c28f,
            0xbfd0a3d70a3d70a4,
        );
    }
    {
        let mut out = [0.08, -0.07, 0.05];
        let mut hidden = false;
        cluster_v2_p3::post_mandelbox3d_crop(
            &mut out,
            &mut hidden,
            crate::scene::PostMandelbox3dCrop {
                scale: 2.0,
                radius: 0.5,
                f: 1.0,
                iterations: 12,
                bailout: 16.0,
            },
            0.9,
        );
        assert!(!hidden);
        check3(
            "post_mandelbox3d_crop",
            out,
            [0x3f9722fa073c3d16, 0xbf943e9ac654b573, 0x3f8cebb8890b4c5a],
        );
    }
    check3(
        "splits3D",
        cluster_v2_p3::splits3d([ax, ay, az], [0.1, 0.3, 0.2], amt),
        [0x3fdc28f5c28f5c2a, 0xbfe851eb851eb852, 0x3fd70a3d70a3d70b],
    );
    check2(
        "wdisc",
        cluster_v2_p3::wdisc([ax, ay], amt),
        0x3fa6fde834484ae8,
        0xbfceeecbfbc9c236,
    );
    check2(
        "hole",
        cluster_v2_p3::hole([ax, ay], 1.0, false, amt),
        0x3fe0ba389b14d824,
        0xbfe8296e3556ff51,
    );
    check2(
        "curve",
        cluster_v2_p3::curve(
            [ax, ay],
            crate::scene::CurveVar {
                xamp: 0.25,
                yamp: 0.5,
                xlength: 1.0,
                ylength: 1.0,
            },
            amt,
        ),
        0x3fdf6de00e095054,
        0xbfc8bee30e30f068,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "log_tile2",
            cluster_v2_p3::log_tile2([ax, ay, az], [2.0, 2.0, 0.0], amt, &mut rng),
            [0x3fd70a3d70a3d70b, 0xc00dc28f5c28f5c4, 0x3fc999999999999a],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "cannabiscurve_wf",
            cluster_v2_p3::cannabiscurve_wf([ax, ay], 0.85, amt, &mut rng),
            0xbfbde4c49f192e60,
            0xbfb4b211f7fdbda7,
        );
    }
    check2(
        "panorama1",
        cluster_v2_p3::panorama1([ax, ay], amt),
        0x3fe4aa6354a13afb,
        0x3fb89c8fbc1d6100,
    );
    check2(
        "blocky",
        cluster_v2_p3::blocky([ax, ay], 1.0, 1.0, 4.0, amt, amt),
        0x3fbba991351e203b,
        0xbfc636d702c93428,
    );
    check2(
        "rational3",
        cluster_v2_p3::rational3(
            [ax, ay],
            crate::scene::Rational3 {
                a: 0.5,
                b: 0.0,
                c: 0.25,
                d: 1.0,
                e: 0.0,
                f: 0.9,
                g: 0.0,
                h: 1.0,
            },
            amt,
        ),
        0x3fe6bb260ed7969b,
        0x3fcf43ec4d05fc39,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        let (delta, col) = cluster_v2_p3::dc_perlin(
            [ax, ay],
            crate::scene::DcPerlin {
                shape: 0,
                map: 0,
                select_centre: 0.0,
                select_range: 1.0,
                centre: 0.25,
                range: 0.25,
                edge: 0.0,
                scale: 1.0,
                octaves: 2,
                amps: 2.0,
                freqs: 2.0,
                z: 0.0,
                select_bailout: 10,
                color_only: false,
            },
            amt,
            &mut rng,
        );
        check2("dc_perlin", delta, 0xbfc2b42693bf01e7, 0xbfd38223465a377a);
        assert_eq!(col.to_bits(), 0x3fd36d13dce3ccf3, "dc_perlin color bits");
    }
    {
        let (delta, do_z) = cluster_v2_p3::tqmirror(
            [ax, ay],
            crate::scene::TqMirror {
                a: 1.0,
                b: 1.0,
                c: 1.0,
                d: 1.0,
                e: 1.0,
                f: 0.0,
                g: 1.0,
                h: -1.0,
                i: 1.0,
                j: 1.0,
                k: 1.0,
                l: 0.0,
                m: 0.0,
                n: 0.0,
                o: 0.0,
                p: 0.0,
                q: 0.0,
                r: 1.0,
                s: 1.0,
                var_type: 0,
                mode: 0,
            },
            amt,
        );
        assert!(do_z);
        check2("tqmirror", delta, 0xbfe4cccccccccccd, 0xbfdccccccccccccd);
    }
    {
        let mut out = [ax, ay, az];
        let mut color = 0.37;
        let mut rng = Marsaglia::seeded(seed);
        cluster_v2_p3::post_axis_symmetry_wf(
            &mut out,
            &mut color,
            crate::scene::PostAxisSymmetryWf {
                axis: 0,
                centre: [0.25, 0.5, 0.5],
                rotation: 30.0,
                shift1: [0.0; 3],
                shift2: [0.0; 3],
            },
            amt,
            amt,
            &mut rng,
        );
        check3(
            "post_axis_symmetry_wf",
            out,
            [0x3fc8e926fa6d84d4, 0xbfe978408b32582a, 0x3fd0000000000000],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "bubble_wf",
            cluster_v2_p3::bubble_wf([ax, ay], amt, &mut rng),
            [0x3fd3ed2e37e7a53a, 0xbfdcc85f344e9953, 0xbfe2ae5b54692ae7],
        );
    }
    check2(
        "waves23",
        cluster_v2_p3::waves23([ax, ay], 0.05, 0.05, 7.0, 13.0, amt),
        0x3fd7bf048d8faf8c,
        0xbfe13116ac4f842e,
    );
    check2(
        "power",
        cluster_v2_p3::power_var([ax, ay], amt),
        0xbfe269ad041a45ea,
        0x3fd97ea0ca9a882f,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "parabola",
            cluster_v2_p3::parabola([ax, ay], 1.0, 0.5, amt, &mut rng),
            0x3fb06a8b35760f03,
            0x3fb123f4f3e15b36,
        );
    }
    check3(
        "onion",
        cluster_v2_p3::onion([ax, ay, az], 0.0, 0.0, amt),
        [0x3fdccccccccccccd, 0xbfe4cccccccccccd, 0x3fc052c189924bc8],
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "spirograph",
            cluster_v2_p3::spirograph(
                crate::scene::Spirograph {
                    a: 3.0,
                    b: 2.0,
                    d: 0.0,
                    tmin: -1.0,
                    tmax: 1.0,
                    ymin: -1.0,
                    ymax: 1.0,
                    c1: 0.0,
                    c2: 0.0,
                },
                amt,
                &mut rng,
            ),
            0x400902e8dc07447a,
            0xc0004f02f0e4974f,
        );
    }
    {
        let mut out = [0.0; 3];
        cluster_v2_p3::octagon([ax, ay, az], [0.0; 3], 1, amt, &mut out);
        check3(
            "octagon",
            out,
            [0x3fec869536202ed0, 0xbff49a166e33b008, 0x3fdfb1fb1fb1fb20],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "shredded",
            cluster_v2_p3::shredded(
                [ax, ay, az],
                crate::scene::Shredded {
                    x1: 1.0,
                    x2: 3.0,
                    x3: 1.0,
                    x_blur_amount: 0.1,
                    y1: 1.0,
                    y2: 3.0,
                    y3: 1.0,
                    y_blur_amount: 0.1,
                    z1: 1.0,
                    z2: 3.0,
                    z3: 1.0,
                    z_blur_amount: 0.1,
                    var_type: 0,
                    blur: 0,
                },
                amt,
                &mut rng,
            ),
            [0xbfcc4f4053d0859a, 0x3fc39953eb419792, 0x3fc999999999999a],
        );
    }
    {
        let mut rng = Marsaglia::seeded(seed);
        check2(
            "checks",
            cluster_v2_p3::checks([ax, ay], 3.0, 3.0, 1.0, 0.5, amt, &mut rng),
            0x4006147ae147ae15,
            0x3ffed769abaf9a58,
        );
    }
    check2(
        "fdisc",
        cluster_v2_p3::fdisc(
            [ax, ay],
            crate::scene::FDisc {
                ashift: 1.0,
                rshift: 1.0,
                xshift: 0.0,
                yshift: 0.0,
                term1: 1.0,
                term2: 0.0,
                term3: 0.0,
                term4: 0.0,
            },
            amt,
        ),
        0xbfd08cf2ffbe160b,
        0xbfb97bc41c093cf0,
    );
    {
        let mut rng = Marsaglia::seeded(seed);
        check3(
            "bbox3D",
            cluster_v2_p3::bbox3d([0.3, 0.25, 0.2], 0.05, amt, &mut rng).unwrap(),
            [0xbfb09dd3e4213ba7, 0x3fc680132ef9ccf4, 0x3fc18623f9563f7a],
        );
    }

    // Fail-closed parser boundary tests for Wave 3A+3B+3C + inert/inactive attrs.
    let base = include_str!("../../../../fixtures/translation-only.flame");
    for (label, xml, expected) in [
        (
            "phoenix_missing_power",
            base.replace(r#"linear3D="0.75""#, r#"phoenix_julia="0.5""#),
            "phoenix_julia requires explicit phoenix_julia_power",
        ),
        (
            "phoenix_zero_power",
            base.replace(r#"linear3D="0.75""#, r#"phoenix_julia="0.5" phoenix_julia_power="0""#),
            "phoenix_julia_power must be nonzero",
        ),
        (
            "julian3dx_missing_power",
            base.replace(r#"linear3D="0.75""#, r#"julian3Dx="0.5""#),
            "missing julian3Dx_power",
        ),
        (
            "post_julia3dq_missing_power",
            base.replace(r#"linear3D="0.75""#, r#"post_julia3Dq="0.5""#),
            "missing post_julia3Dq_power",
        ),
        (
            "pointgrid3d_zero_count",
            base.replace(r#"linear3D="0.75""#, r#"pointgrid3d_wf="0.5" pointgrid3d_wf_xcount="0""#),
            "pointgrid3d_wf counts must be positive",
        ),
        (
            "cam_zdimish_nonzero",
            base.replace(r#"scale="50""#, r#"scale="50" cam_zdimish="0.25""#),
            "unsupported nonzero cam_zdimish",
        ),
        (
            "cam_dof_param6_active",
            base.replace(r#"scale="50""#, r#"scale="50" cam_dof="0.1" cam_dof_param6="0.5""#),
            "unsupported flame attribute: cam_dof_param6",
        ),
        (
            "ambiguous_cpow_r",
            base.replace(r#"linear3D="0.75""#, r#"cpow="0.3" cpow3="0.3" cpow_r="1.2""#),
            "ambiguous cpow_r with both cpow and cpow3",
        ),
        (
            "orphan_octa_x",
            base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" octa_x="0.5""#),
            "octagon parameters require an octagon variation",
        ),
        (
            "orphan_phoenix_alias",
            base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" phoenix_power="3""#),
            "phoenix_julia parameters require a phoenix_julia variation",
        ),
        (
            "loop_frames_non_canonical",
            base.replace(r#"scale="50""#, "scale='50' loop_frames='100'"),
            "loop_frames requires canonical double-quoted attributes",
        ),
        (
            "dc_perlin_bad_hex_desc",
            base.replace(r#"linear3D="0.75""#, r#"dc_perlin="0.5" dc_perlin_description="zz""#),
            "invalid dc_perlin_description hex",
        ),
        (
            "cpow1_d_rejected",
            base.replace(
                r#"linear3D="0.75""#,
                r#"cpow#1#="0.3" cpow#1#_d="0.9" cpow3="0.4""#,
            ),
            "unsupported xform attribute: cpow#1#_d",
        ),
        (
            "lazysensen_coexists_with_normal",
            base.replace(r#"linear3D="0.75""#, r#"polar="0.5" lazysensen="0.5""#),
            "lazysensen cannot be combined with other normal-stage variations",
        ),
    ] {
        assert_ne!(xml, base, "{label}: anchor did not match");
        let err = crate::scene::parse(&xml).err().unwrap_or_default();
        assert!(
            err.contains(expected),
            "{label}: expected `{expected}`, got `{err}`"
        );
    }
    // Positive parser checks for prepost_affine, tqmirror preset ordering, aliases, and inert root attrs.
    let parsed_ppa = crate::scene::parse(&base.replace(
        r#"linear3D="0.75""#,
        r#"prepost_affine="0.8" prepost_affine_yaw="25" prepost_affine_pitch="-15" prepost_affine_move_x="0.2" linear3D="0.75""#,
    ))
    .expect("prepost_affine parses");
    if let VariationKind::PrePostAffine(p) = parsed_ppa.layers[0].transforms[0].variations[0].kind {
        check3(
            "prepost_affine_post",
            cluster_v2_p3::prepost_affine_post([ax, ay, az], p, amt),
            [0x3fe7df7f20fb1e1c, 0xbfd06a7c1ffadf87, 0x3fd1a67206999170],
        );
    } else {
        panic!("expected PrePostAffine");
    }
    for (label, xml) in [
        (
            "inert_root_attrs",
            base.replace(
                r#"scale="50""#,
                r#"scale="50" loop_frames="100" grad_edit_color_curves="" cam_zdimish="0" cam_dof_param6="0.25""#,
            ),
        ),
        (
            "aliases_and_post_dc_perlin",
            base.replace(
                r#"linear3D="0.75""#,
                r#"phoenix_julia="0.4" phoenix_power="3" cpow3="0.3" cpow_r="1.1" cpow_d="0.9" octagon="0.3" octa_x="0.1" dc_perlin="0.4" dc_perlin_fx_priority="1""#,
            ),
        ),
    ] {
        assert!(
            crate::scene::parse(&xml).is_ok(),
            "{label}: expected Ok, got {:?}",
            crate::scene::parse(&xml).err()
        );
    }

    // Codex review regressions:
    // 1. devil_warp negative base with integer exponents (2.0 -> 4.0, 3.0 -> -8.0).
    let dw_even = cluster_v2_p3::devil_warp(
        [1.0, 1.0],
        crate::scene::DevilWarp {
            a: 0.0,
            b: -6.0,
            effect: 1.0,
            warp: 2.0,
            rmin: -100.0,
            rmax: 100.0,
        },
    );
    assert_eq!(dw_even, [4.0, 4.0], "devil_warp negative base even exponent");
    let dw_odd = cluster_v2_p3::devil_warp(
        [1.0, 1.0],
        crate::scene::DevilWarp {
            a: 0.0,
            b: -6.0,
            effect: 1.0,
            warp: 3.0,
            rmin: -100.0,
            rmax: 100.0,
        },
    );
    assert!(
        dw_odd[0].is_finite() && dw_odd[0] < 0.0,
        "devil_warp negative base odd exponent should be finite negative, got {dw_odd:?}"
    );

    // 2. loonie_3D zero-Z FDLIBM atan2 witness matching Java 8 Math.atan2 on Linux and Windows.
    let l3d_z0 = cluster_v2_p3::loonie_3d([0.7545125357981337, -0.8371641520707249, 0.0], 0.8)
        .expect("nonzero r2");
    assert_eq!(
        l3d_z0[2].to_bits(),
        (0.8 * f64::from_bits(0xbfea_cafd_3c7b_ea75_u64) * 0.5).to_bits(),
        "loonie_3D zero-Z must use Java FDLIBM atan2"
    );

    // 3. tqmirror_preset applies preset before explicit params regardless of XML attribute order.
    let tq_a = crate::scene::parse(&base.replace(
        r#"linear3D="0.75""#,
        r#"tqmirror="0.5" tqmirror_preset="1" tqmirror_a="0""#,
    ))
    .expect("tqmirror preset-then-a");
    let tq_b = crate::scene::parse(&base.replace(
        r#"linear3D="0.75""#,
        r#"tqmirror="0.5" tqmirror_a="0" tqmirror_preset="1""#,
    ))
    .expect("tqmirror a-then-preset");
    match (
        tq_a.layers[0].transforms[0].variations[0].kind,
        tq_b.layers[0].transforms[0].variations[0].kind,
    ) {
        (VariationKind::TqMirror(pa), VariationKind::TqMirror(pb)) => {
            assert_eq!(pa.a, 0.0);
            assert_eq!(pb.a, 0.0);
            assert_eq!(pa.f, 0.0);
            assert_eq!(pb.f, 0.0);
            assert_eq!(pa.h, -1.0);
            assert_eq!(pb.h, -1.0);
        }
        _ => panic!("expected TqMirror"),
    }

    // 4. Indexed cpow#1#_r coexists cleanly with cpow3 without false ambiguity.
    assert!(crate::scene::parse(&base.replace(
        r#"linear3D="0.75""#,
        r#"cpow#1#="0.3" cpow#1#_r="1.1" cpow3="0.4""#,
    ))
    .is_ok());

    // 5. Enforced-post dc_perlin uses unmodulated v.amount when a weighting field is active.
    let wf_post_xml = base
        .replace(r#"scale="50""#, r#"scale="50" preserve_z="1""#)
        .replace(
            r#"linear3D="0.75" bubble="0.25""#,
            r#"wfield_type="PERLIN_NOISE" wfield_input="POSITION" wfield_var_amount_intensity="1.0" linear3D="1.0" dc_perlin="0.5" dc_perlin_fx_priority="1""#,
        );
    let wf_scene = crate::scene::parse(&wf_post_xml).expect("post dc_perlin + wfield");
    let xf = &wf_scene.layers[0].transforms[0];
    let mut rng = Marsaglia::seeded(12345);
    let mut st = VariationState::new(xf, &mut rng);
    let mut pt = Point {
        hidden: false,
        palette_color: None,
        direct_palette_index: None,
                direct_rgb: None,
            rgb_color: false,
        x: 0.3,
        y: -0.4,
        z: 1.0,
        color: 0.2,
        material: 0.0,
        color_mods: [0.0; 4],
    };
    pt.apply(xf, &mut rng, &mut st, true);
    // linear3D gets modulated amount (1 + w), producing z1 = 1 + w; post dc_perlin adds 0.5 * z1 (unmodulated),
    // so pt.z must equal 1.5 * z1 rather than (1 + 0.5 * (1 + w)) * z1.
    let wf_val = xf
        .weighting_field
        .as_ref()
        .expect("wfield")
        .sample([0.3, -0.4, 1.0]);
    assert!(
        wf_val.abs() > 1e-6,
        "expected nonzero weighting field sample, got {wf_val}"
    );
    let z1 = 1.0 * (1.0 + wf_val);
    let expected_z = z1 + 0.5 * z1;
    assert_eq!(
        pt.z.to_bits(),
        expected_z.to_bits(),
        "post dc_perlin must use unmodulated v.amount"
    );
}

#[test]
fn v3_pr3_parity_2300_pins_java_bits_and_guards() {
    let base = include_str!("../../../../fixtures/translation-only.flame");
    let run_case = |attrs: &str, input: [f64; 3], preserve_z: bool, seed: i64| -> ([u64; 3], u64, u64) {
        let xml = base.replacen("linear3D=\"0.75\" bubble=\"0.25\"", attrs, 1);
        let mut sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse {attrs}: {e}"));
        let mut xf = sc.layers.remove(0).transforms.remove(0);
        let id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        xf.affine = id;
        xf.affine_yz_zx = [id, id];
        xf.post = [id, id, id];
        xf.color = 0.0;
        xf.symmetry = 1.0;
        let mut rng = Marsaglia::seeded(seed);
        let mut st = VariationState::new(&xf, &mut rng);
        let mut p = Point {
            x: input[0],
            y: input[1],
            z: input[2],
            color: 0.25,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            material: 0.0,
            color_mods: [0.0; 4],
            hidden: false,
        };
        p.apply(&xf, &mut rng, &mut st, preserve_z);
        assert_eq!(st.abort_error, None);
        (
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            p.color.to_bits(),
            rng.next().to_bits(),
        )
    };

    // Pinned Temurin 8u512-b09 JWildfire 9.20 reference bits across Wave A priorities & Wave B/C/D variations.
    type V3Case<'a> = (&'a str, &'a str, [f64; 3], bool, i64, [u64; 3], u64, u64);
    let cases: &[V3Case<'_>] = &[
        ("mandelbrot", "mandelbrot=\"0.7\" mandelbrot_iter=\"50\" mandelbrot_xmin=\"-1.5\" mandelbrot_xmax=\"1.0\" mandelbrot_ymin=\"-1.2\" mandelbrot_ymax=\"1.2\" mandelbrot_invert=\"0\" mandelbrot_skin=\"0.2\" mandelbrot_cx=\"0.1\" mandelbrot_cy=\"-0.1\" mandelbrot_max_points=\"1000\" mandelbrot_seed=\"42\" mandelbrot_rnd_z_range=\"0.3\"", [0.35, -0.45, 0.2], true, 3001, [0x3fd94cbabc840395_u64, 0x3fcf28155531ac8c_u64, 0x3fd13dbc832f4845_u64], 0x3fd0000000000000_u64, 0x3fd08f7a23a11ef4_u64),
        ("primitives_wf", "primitives_wf=\"0.8\" primitives_wf_shape=\"2\" primitives_wf_a=\"1.1\" primitives_wf_b=\"0.9\" primitives_wf_filled=\"1\"", [0.4, -0.3, 0.25], true, 3002, [0x3fd7f84549fcbd58_u64, 0x3fd42e3c22c1f612_u64, 0x3fd48b8d1c5c4a4d_u64], 0x3fd0000000000000_u64, 0x3fee897382bd12e7_u64),
        ("pixel_flow", "pixel_flow=\"0.75\" pixel_flow_angle=\"35\" pixel_flow_len=\"0.4\" pixel_flow_width=\"150\" pixel_flow_seed=\"7\" pixel_flow_enable_dc=\"1\"", [0.5, -0.6, 0.15], true, 3003, [0x3d949be0f7c31daa_u64, 0x3d8cdc6b90912a15_u64, 0x3fbccccccccccccc_u64], 0x3f633d1140267a22_u64, 0x3fe96fcce432df9a_u64),
        ("hypertile3Db", "hypertile3Db=\"0.8\" hypertile3Db_p=\"5\" hypertile3Db_q=\"4\" hypertile3Db_n=\"2\"", [0.3, 0.4, -0.2], true, 3004, [0xbfc8903c565ba023_u64, 0x3fa4e2304b9a6163_u64, 0xbfc957ec3a6750cd_u64], 0x3fd0000000000000_u64, 0x3febf8fd1137f1fa_u64),
        ("hypertile3D2b", "hypertile3D2b=\"0.8\" hypertile3D2b_p=\"5\" hypertile3D2b_q=\"4\"", [-0.35, 0.55, 0.25], true, 3005, [0x3fd8ca9e59c5548c_u64, 0x3fd98d366792d64a_u64, 0x3fc73a8e92aadd75_u64], 0x3fd0000000000000_u64, 0x3fd832ac88306559_u64),
        ("glitchy1", "glitchy1=\"0.7\"", [0.45, -0.5, 0.2], true, 3006, [0x3fd3f3d0b9ddaa31_u64, 0xbfd62b59b212bd19_u64, 0x3fc1bc47c1a89747_u64], 0x3fd0000000000000_u64, 0x3fe3c47d10a788fa_u64),
        ("glitchy2", "glitchy2=\"0.7\"", [0.45, -0.5, 0.2], true, 3007, [0x3fcf5c28f5c28f5b_u64, 0x3fcc395810624dd1_u64, 0x3fc1eb851eb851eb_u64], 0x3fd0000000000000_u64, 0x3fe055c2efe0ab86_u64),
        ("pRose3D", "pRose3D=\"0.8\" pRose3D_l=\"1.1\" pRose3D_k=\"4\" pRose3D_c=\"0.2\" pRose3D_z1=\"0.8\" pRose3D_z2=\"0.6\" pRose3D_refSc=\"0.9\" pRose3D_opt=\"0.5\" pRose3D_optSc=\"0.4\" pRose3D_opt3=\"0.2\" pRose3D_transp=\"0.3\" pRose3D_dist=\"1.0\" pRose3D_wagsc=\"0.2\" pRose3D_f=\"3\" pRose3D_wigsc=\"0.1\" pRose3D_offset=\"0.05\"", [0.5, -0.4, 0.3], true, 3008, [0xbfd19a588b78a029_u64, 0x3fcc2a27458dcd0f_u64, 0x3fe31a08df459599_u64], 0x3fd0000000000000_u64, 0x3fe9f1f0ceb3e3e2_u64),
        ("checkerboard_wf", "checkerboard_wf=\"0.9\" checkerboard_wf_position=\"0.2\" checkerboard_wf_size=\"1.5\" checkerboard_wf_axis=\"2\" checkerboard_wf_displ_amount=\"0.15\" checkerboard_wf_checker_color1=\"0.1\" checkerboard_wf_checker_color2=\"0.8\" checkerboard_wf_side_color=\"0.5\" checkerboard_wf_checker_size=\"0.25\" checkerboard_wf_with_sides=\"1\"", [0.4, -0.35, 0.2], true, 3009, [0xbfd131f0257263e1_u64, 0x3fc70a3d70a3d70b_u64, 0x3fd35acd29b04f34_u64], 0x3fe999999999999a_u64, 0x3fd30c993da61932_u64),
        ("juliascope3Db", "juliascope3Db=\"0.85\" juliascope3Db_power=\"3\" juliascope3Db_dist=\"1.2\"", [0.5, -0.6, 0.3], true, 3010, [0x3fe798b69553ddab_u64, 0xbfcc5facb7baae66_u64, 0x3fb3c6a448276b1d_u64], 0x3fd0000000000000_u64, 0x3fe61091d82c2124_u64),
        ("vibration2", "vibration2=\"0.75\" vibration2_dir=\"0.5\" vibration2_angle=\"0.8\" vibration2_freq=\"2.0\" vibration2_amp=\"0.6\" vibration2_phase=\"0.3\" vibration2_dir2=\"1.2\" vibration2_angle2=\"0.4\" vibration2_freq2=\"1.5\" vibration2_amp2=\"0.5\" vibration2_phase2=\"0.7\"", [0.6, -0.4, 0.2], true, 3011, [0x3fd51f84a67a0520_u64, 0xbfd47ae62ea63464_u64, 0x3fc3333333333334_u64], 0x3fd0000000000000_u64, 0x3fef413d0f7e827a_u64),
        ("dc_gnarly", "dc_gnarly=\"0.8\" dc_gnarly_mode=\"2\" dc_gnarly_scalex=\"0.15\" dc_gnarly_scaley=\"0.15\" dc_gnarly_freqx1=\"3.2\" dc_gnarly_freqy1=\"3.1\" dc_gnarly_freqx2=\"2.1\" dc_gnarly_freqy2=\"2.2\" dc_gnarly_blur=\"1.5\" dc_gnarly_color1=\"0.2\" dc_gnarly_color2=\"0.7\"", [0.45, -0.55, 0.25], true, 3012, [0xbfcd48816f6fc270_u64, 0xbfd2a0e749bcd2ba_u64, 0x0000000000000000_u64], 0x3fd0bfd3bb49f294_u64, 0x3fe2bad345a575a7_u64),
        ("dc_kaleidotile", "dc_kaleidotile=\"0.8\" dc_kaleidotile_pull=\"0.2\" dc_kaleidotile_rotate=\"1.1\" dc_kaleidotile_line_up=\"0.9\" dc_kaleidotile_x=\"0.15\" dc_kaleidotile_y=\"-0.1\" dc_kaleidotile_color1=\"0.2\" dc_kaleidotile_speed1=\"0.4\" dc_kaleidotile_color2=\"0.8\" dc_kaleidotile_speed2=\"0.6\"", [0.5, -0.4, 0.2], true, 3013, [0xbff01dbaa6efb0dd_u64, 0x3ffa547f3a548a42_u64, 0x3fc47ae147ae147c_u64], 0x3fe1eb851eb851ec_u64, 0x3fedc31d1c3b863a_u64),
        ("ngon", "ngon=\"0.8\" ngon_circle=\"1.2\" ngon_corners=\"1.5\" ngon_power=\"2.5\" ngon_sides=\"5\"", [0.6, -0.5, 0.3], true, 3014, [0x3ff4fa60fb5cde19_u64, 0xbff17b50d1780e6b_u64, 0x3fceb851eb851eb8_u64], 0x3fd0000000000000_u64, 0x3fda1b05e334360c_u64),
        ("gridout3D", "gridout3D=\"0.8\"", [-0.6, 0.4, 0.35], true, 3015, [0xbfdeb851eb851eb8_u64, 0xbfdeb851eb851eb8_u64, 0x3fd1eb851eb851eb_u64], 0x3fd0000000000000_u64, 0x3fddb07a1cbb60f4_u64),
        ("rhodonea", "rhodonea=\"0.85\" rhodonea_knumer=\"5\" rhodonea_kdenom=\"3\" rhodonea_inner_mode=\"2\" rhodonea_outer_mode=\"1\" rhodonea_fill=\"0.3\"", [0.4, -0.5, 0.2], true, 3016, [0xbfbbefe19e896614_u64, 0x3fde46e644bd38d9_u64, 0x3fc5c28f5c28f5c3_u64], 0x3fd0000000000000_u64, 0x3fea8a57a03514af_u64),
        ("hourglass3D", "hourglass3D=\"0.8\" hourglass3D_maxheight=\"1.2\"", [0.5, -0.4, 0.3], true, 3017, [0x3fda896115ccbc3c_u64, 0xbfd507d019373f0f_u64, 0x3fe8499940a89254_u64], 0x3fd0000000000000_u64, 0x3fca8ef437351de8_u64),
        ("jubiQ", "jubiQ=\"0.85\" jubiQ_power=\"3\" jubiQ_dist=\"1.1\" jubiQ_a=\"0.9\" jubiQ_b=\"0.1\" jubiQ_c=\"-0.1\" jubiQ_d=\"1.1\" jubiQ_e=\"0.05\" jubiQ_f=\"-0.05\"", [0.45, -0.55, 0.25], true, 3018, [0xbfe347300f32acad_u64, 0xbfe020a5be5c7c6a_u64, 0x3fc6307b2127bf52_u64], 0x3fd0000000000000_u64, 0x3f633ac800267590_u64),
        ("exp_multi", "exp_multi=\"0.75\" exp_multi_re=\"0.8\" exp_multi_im=\"0.4\"", [0.5, -0.4, 0.3], true, 3019, [0x3fd433c008d0871f_u64, 0x3fcc7dec85c09663_u64, 0x3fcccccccccccccc_u64], 0x3fd0000000000000_u64, 0x3fe2d7cc5c25af99_u64),
        ("curliecue2", "curliecue2=\"0.8\" curliecue2_seed=\"17\"", [0.4, -0.3, 0.2], true, 3020, [0x3f4a36e2eb1c432d_u64, 0x0000000000000000_u64, 0x3fc47ae147ae147c_u64], 0x3fd0000000000000_u64, 0x3fea54fd0d34a9fa_u64),
        ("cosq_npolar_apollony", "cosq=\"0.3\" npolar=\"0.3\" npolar_parity=\"1\" npolar_n=\"3\" apollony=\"0.3\"", [0.45, -0.5, 0.25], true, 3021, [0x3fe7216575a33284_u64, 0xbfb6130634e76594_u64, 0x3fbd9b5a7633b113_u64], 0x3fd0000000000000_u64, 0x3fe122f20f6245e4_u64),
        ("jac_sn", "jac_sn=\"0.3\" jac_sn_k=\"0.6\"", [0.5, -0.35, 0.2], true, 3022, [0x3fc371019a3448bc_u64, 0xbfb6e04b5475d1b8_u64, 0x3faeb851eb851eb8_u64], 0x3fd0000000000000_u64, 0x3fe2207d0ca440fa_u64),
        ("fibonacci2", "fibonacci2=\"0.3\" fibonacci2_sc=\"0.9\" fibonacci2_sc2=\"1.1\"", [0.5, -0.35, 0.2], true, 3022, [0x3fc342b381e1c601_u64, 0x3f4ce8f51dfdc426_u64, 0x3faeb851eb851eb8_u64], 0x3fd0000000000000_u64, 0x3fe2207d0ca440fa_u64),
        ("stwin", "stwin=\"0.3\" stwin_distort=\"0.8\" stwin_offset_xy=\"0.2\"", [0.5, -0.35, 0.2], true, 3022, [0x3fc816fad688449c_u64, 0xbfb119b8676a580e_u64, 0x3faeb851eb851eb8_u64], 0x3fd0000000000000_u64, 0x3fe2207d0ca440fa_u64),
        ("jac_sn_fibo_stwin", "jac_sn=\"0.3\" jac_sn_k=\"0.6\" fibonacci2=\"0.3\" fibonacci2_sc=\"0.9\" fibonacci2_sc2=\"1.1\" stwin=\"0.3\" stwin_distort=\"0.8\" stwin_offset_xy=\"0.2\"", [0.5, -0.35, 0.2], true, 3022, [0x3fdf6557f94f29ac_u64, 0xbfc3e018e8d2171f_u64, 0x3fc70a3d70a3d70a_u64], 0x3fd0000000000000_u64, 0x3fe2207d0ca440fa_u64),
        ("atan_alias_rose_csch", "atan=\"0.4\" atanMode=\"1\" atanStretch=\"1.4\" rose_wf=\"0.3\" rose_wf_amp=\"0.8\" rose_wf_waves=\"5\" rose_wf_filled=\"0.4\" csch=\"0.25\"", [0.4, -0.55, 0.25], true, 3023, [0x3fde0847604ed422_u64, 0xbfb82cb59ca27fcc_u64, 0x3fce666666666666_u64], 0x3fd0000000000000_u64, 0x3fede992ac3bd325_u64),
        ("pre_spherical_enforced", "spherical=\"0.4\" spherical_fx_priority=\"-1\" linear3D=\"1.0\"", [0.5, -0.4, 0.3], true, 3024, [0x3fef9c18f9c18f9c_u64, 0xbfe949ad949ad94a_u64, 0x3fdae147ae147ae1_u64], 0x3fd0000000000000_u64, 0x3fd3d7fa1827aff4_u64),
        ("post_mobiq_enforced", "linear3D=\"0.9\" mobiq=\"0.5\" mobiq_fx_priority=\"1\"", [0.5, -0.4, 0.3], true, 3025, [0x3fe599999999999a_u64, 0xbfe147ae147ae148_u64, 0x3fd9eb851eb851ec_u64], 0x3fd0000000000000_u64, 0x3fea2e42f4745c86_u64),
        ("normal_mandelbox3d_crop", "linear3D=\"0.8\" post_mandelbox3d_crop=\"1.0\" post_mandelbox3d_crop_fx_priority=\"0\" post_mandelbox3d_crop_iterations=\"4\" post_mandelbox3d_crop_scale=\"2.0\"", [0.5, -0.4, 0.3], true, 3026, [0x3fd999999999999a_u64, 0xbfd47ae147ae147c_u64, 0x3fceb851eb851eb8_u64], 0x3fd0000000000000_u64, 0x3fab77d0b836efa1_u64),
    ];
    for &(label, attrs, input, pz, seed, exp_xyz, exp_color, exp_next) in cases {
        let (xyz, color, next) = run_case(attrs, input, pz, seed);
        assert_eq!(xyz, exp_xyz, "{label}: xyz mismatch");
        assert_eq!(color, exp_color, "{label}: color mismatch");
        assert_eq!(next, exp_next, "{label}: rng mismatch");
    }

    // Wave A: color_type="CYCLIC" wraps positively and negatively into [0, 1).
    let cyc_xml = base.replacen(
        "color=\"0.1\"",
        "color=\"0.2\" symmetry=\"0.85\" color_type=\"CYCLIC\"",
        1,
    );
    let cyc_sc = crate::scene::parse(&cyc_xml).expect("CYCLIC parses");
    let xf_cyc = &cyc_sc.layers[0].transforms[0];
    let mut rng = Marsaglia::seeded(99);
    let mut st = VariationState::new(xf_cyc, &mut rng);
    let mut pt = Point {
        x: 0.2,
        y: -0.3,
        z: 0.1,
        color: 0.4,
        palette_color: None,
        direct_palette_index: None,
        direct_rgb: None,
            rgb_color: false,
        material: 0.0,
        color_mods: [0.0; 4],
        hidden: false,
    };
    pt.apply(xf_cyc, &mut rng, &mut st, false);
    assert_eq!(pt.color.to_bits(), ((0.4_f64 + 0.85) % 1.0).to_bits());

    // Wave A: Apophysis <color> children populate exact indices and leave unset entries black (RGBPalette.transformColors).
    let color_xml = base.replace(
        &base[base.find("<palette ").unwrap()..base.find("</palette>").unwrap() + "</palette>".len()],
        "<color index=\"0\" rgb=\"10 20 30\" />\n  <color index=\"2\" rgb=\"255 128 64\" />\n  <color index=\"255\" rgb=\"255 255 255\" />",
    );
    let color_sc = crate::scene::parse(&color_xml).expect("<color> palette parses");
    assert_eq!(color_sc.layers[0].palette[0], [10, 20, 30]);
    assert_eq!(color_sc.layers[0].palette[1], [0, 0, 0]);
    assert_eq!(color_sc.layers[0].palette[2], [255, 128, 64]);
    assert_eq!(color_sc.layers[0].palette[255], [255, 255, 255]);

    // Wave A: X_AXIS / Y_AXIS defaults and inert root attrs parse cleanly.
    let axis_xml = base.replace(
        r#"scale="50""#,
        r#"scale="50" post_symmetry_type="X_AXIS" gradient_mod_shift="0.2" shading_blurRadius="3" shading_ambient="0.4" image_mix_value="0.5""#,
    );
    let axis_sc = crate::scene::parse(&axis_xml).expect("X_AXIS + inert root attrs parse");
    match axis_sc.post_symmetry {
        Some(crate::scene::PostSymmetry::Axis {
            y_axis: false,
            distance,
            rotation,
            ..
        }) => {
            assert_eq!(distance, 1.25);
            assert_eq!(rotation, 6.0);
        }
        other => panic!("expected XAxis default, got {other:?}"),
    }

    // Wave A: solid Tone::pixel_at uses GRADIENT_2X2 background.
    let tone_grad = crate::solid_pixels::Tone {
        gamma: 4.0,
        opacity: 1.0,
        saturation: 1.0,
        background: [0, 0, 0],
        gradient: Some(crate::solid_pixels::SolidGradient {
            corners: [[10, 20, 30], [200, 100, 50], [40, 80, 120], [250, 240, 230]],
            center: None,
        }),
    };
    assert_eq!(tone_grad.pixel_at(None, 0, 0, [16, 16]), [10, 20, 30]);
    assert_eq!(tone_grad.pixel_at(None, 15, 15, [16, 16]), [250, 240, 230]);

    // Fail-closed parser guards for PR 3.
    for (label, xml, needle) in [
        ("pRose3D_missing_k", base.replace(r#"linear3D="0.75""#, r#"pRose3D="0.5""#), "pRose3D_k"),
        ("checkerboard_missing_colors", base.replace(r#"linear3D="0.75""#, r#"checkerboard_wf="0.5""#), "checkerboard_wf"),
        ("juliascope3Db_missing_power", base.replace(r#"linear3D="0.75""#, r#"juliascope3Db="0.5""#), "juliascope3Db_power"),
        ("hourglass3D_missing_maxheight", base.replace(r#"linear3D="0.75""#, r#"hourglass3D="0.5""#), "hourglass3D_maxheight"),
        ("jubiQ_missing_power", base.replace(r#"linear3D="0.75""#, r#"jubiQ="0.5""#), "jubiQ_power"),
        ("julia3Dq_missing_power", base.replace(r#"linear3D="0.75""#, r#"julia3Dq="0.5""#), "julia3Dq_power"),
        ("mandelbrot_iter_cap", base.replace(r#"linear3D="0.75""#, r#"mandelbrot="0.5" mandelbrot_iter="10001""#), "mandelbrot_iter"),
        ("mandelbrot_max_points_cap", base.replace(r#"linear3D="0.75""#, r#"mandelbrot="0.5" mandelbrot_max_points="100001""#), "mandelbrot_max_points"),
        ("orphan_atan_alias", base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" atanMode="1""#), "atan parameters require an atan variation"),
        ("ngon_bad_priority", base.replace(r#"linear3D="0.75""#, r#"ngon="0.5" ngon_fx_priority="2""#), "unsupported ngon priority override"),
        ("post_bwraps2_bad_priority", base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" post_bwraps2="0.5" post_bwraps2_fx_priority="0""#), "unsupported post_bwraps2 priority override"),
        ("pre_rotate_x_bad_priority", base.replace(r#"linear3D="0.75""#, r#"linear3D="0.75" pre_rotate_x="0.5" pre_rotate_x_fx_priority="0""#), "unsupported pre_rotate_x priority override"),
        ("color_index_oob", color_xml.replace(r#"index="255""#, r#"index="256""#), "color index out of range"),
        ("inert_noncanonical", base.replace(r#"scale="50""#, "scale='50' gradient_mod_shift='0.2'"), "gradient_mod_shift requires canonical double-quoted attributes"),
    ] {
        assert_ne!(xml, base, "{label}: anchor did not match");
        let err = crate::scene::parse(&xml).err().unwrap_or_default();
        assert!(err.contains(needle), "{label}: expected `{needle}`, got `{err}`");
    }
}

#[test]
fn v3_pr3_codex_regression_tests() {
    let pal = "000000".repeat(128) + &"ffffff".repeat(128);
    let make_scene = |root_extra: &str, xform_attrs: &str| {
        format!(
            r#"<flame name="t" size="64 64" center="0 0" scale="20" oversample="1" filter="0.0" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01" {root_extra}>
  <xform weight="1" color="0.5" symmetry="0" coefs="1 0 0 1 0 0" {xform_attrs} />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
        )
    };
    let eval_one = |xform_attrs: &str, pt_in: [f64; 3], preserve_z: bool| -> Point {
        let xml = make_scene(if preserve_z { r#"preserve_z="1""# } else { "" }, xform_attrs);
        let sc = crate::scene::parse(&xml).unwrap();
        let tf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(tf, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: pt_in[0],
            y: pt_in[1],
            z: pt_in[2],
            color: 0.0,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(tf, &mut rng, &mut st, preserve_z);
        p
    };

    // 1. Pinned Temurin 8u512-b09 Java 9.20 reference bits for dc_gnarly mode 8, rings2 wrapping, glitchy1 deg-to-rad, bulge FastMath.sqrt.
    let g8 = eval_one(
        r#"dc_gnarly="1" dc_gnarly_mode="8" dc_gnarly_blur="0""#,
        [0.0, 1.0, 0.0],
        false,
    );
    assert_eq!(g8.x.to_bits(), 0xbf8f_fbf3_e6b3_43a7);
    assert_eq!(g8.y.to_bits(), 0x3fdf_8bb2_7984_8b12);
    assert_eq!(g8.color.to_bits(), 0x3fe9_3e57_8ef6_b05c);

    let r2 = eval_one(r#"rings2="1" rings2_val="0""#, [30.0, 0.0, 0.0], false);
    assert_eq!(r2.x.to_bits(), 0x4052_3cc7_6fd6_26be);
    assert_eq!(r2.y.to_bits(), 0x0000_0000_0000_0000);

    let g1 = eval_one(
        r#"glitchy1="0.85" glitchy1_angle="3.0""#,
        [0.37, -0.61, 0.23],
        false,
    );
    assert_eq!(g1.x.to_bits(), 0x3fd3_ebb5_2b59_3fdd);
    assert_eq!(g1.y.to_bits(), 0xbfe0_6bd0_2731_5ab2);
    assert_eq!(g1.z.to_bits(), 0x3fc8_c42d_587c_cbf0);

    let bulge = eval_one(
        r#"bulge="0.1""#,
        [
            f64::from_bits(0xbfb6_b252_1bec_a380),
            f64::from_bits(0x3fc5_a307_d93a_0a2f),
            0.0,
        ],
        false,
    );
    assert_eq!(bulge.x.to_bits(), 0xbf5b_b9f8_18bd_ccda);
    assert_eq!(bulge.y.to_bits(), 0x3f6a_6e8e_afba_b8ff);

    // 2. Mandelbrot aggregate budgets (instances, max_points, iter) + inner-loop cancellation.
    assert!(crate::scene::parse(&make_scene(
        "",
        r#"mandelbrot="0.5" mandelbrot_max_points="60000" mandelbrot#1#="0.5" mandelbrot#1#_max_points="60000""#,
    ))
    .is_err());
    assert!(crate::scene::parse(&make_scene(
        "",
        r#"mandelbrot="0.5" mandelbrot_iter="6000" mandelbrot#1#="0.5" mandelbrot#1#_iter="6000""#,
    ))
    .is_err());
    let nine_mb = (0..9)
        .map(|i| {
            if i == 0 {
                r#"mandelbrot="0.1" mandelbrot_iter="10""#.to_owned()
            } else {
                format!(r#"mandelbrot#{i}#="0.1" mandelbrot#{i}#_iter="10""#)
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert!(crate::scene::parse(&make_scene("", &nine_mb)).is_err());
    let mb_sc = crate::scene::parse(&make_scene(
        "",
        r#"mandelbrot="1" mandelbrot_iter="10000" mandelbrot_invert="1""#,
    ))
    .unwrap();
    let mb_tf = &mb_sc.layers[0].transforms[0];
    let mut rng = Marsaglia::seeded(1);
    let mut st = VariationState::new(mb_tf, &mut rng);
    let mut pt = Point {
        hidden: false,
        palette_color: None,
        direct_palette_index: None,
        direct_rgb: None,
        rgb_color: false,
        x: 0.1,
        y: 0.2,
        z: 0.0,
        color: 0.5,
        material: 0.0,
        color_mods: [0.0; 4],
    };
    let checks = std::cell::Cell::new(0usize);
    pt.apply_inner(mb_tf, &mut rng, &mut st, false, &|| {
        checks.set(checks.get() + 1);
        true
    });
    assert!(checks.get() >= 1);

    // 3. checkerboard_wf tiny/non-positive checker_size rejected before overflow.
    for bad_sz in ["1e-12", "0", "-0.2"] {
        assert!(crate::scene::parse(&make_scene(
            "",
            &format!(
                r#"checkerboard_wf="0.5" checkerboard_wf_checker_color1="0.1" checkerboard_wf_checker_color2="0.2" checkerboard_wf_side_color="0.3" checkerboard_wf_checker_size="{bad_sz}""#
            ),
        ))
        .is_err());
    }

    // 4. Nested subflames: ColorType::None clears rgb_color while preserving inherited RGB channels.
    let leaf_xml = format!(
        r#"<flame name="leaf" size="64 64" center="0 0" scale="20" oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="1" symmetry="0" linear3D="1" coefs="1 0 0 1 0 0" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
    );
    let leaf_hex = leaf_xml.as_bytes().iter().map(|b| format!("{b:02X}")).collect::<String>();
    let mid_xml = format!(
        r#"<flame name="mid" size="64 64" center="0 0" scale="20" oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="0" symmetry="0" subflame_wf="1" subflame_wf_color_mode="-2" subflame_wf_flame="{leaf_hex}" coefs="1 0 0 1 0 0" />
  <finalxform color_type="NONE" linear3D="1" coefs="1 0 0 1 0 0" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
    );
    let mid_hex = mid_xml.as_bytes().iter().map(|b| format!("{b:02X}")).collect::<String>();
    let outer_m0 = eval_one(
        &format!(r#"subflame_wf="1" subflame_wf_color_mode="0" subflame_wf_flame="{mid_hex}""#),
        [0.1, 0.2, 0.0],
        false,
    );
    assert!(
        !outer_m0.rgb_color && outer_m0.direct_rgb.is_none(),
        "outer CM_DIRECT must NOT inherit rgb_color after middle ColorType::None finalxform"
    );
    let outer_m1 = eval_one(
        &format!(r#"subflame_wf="1" subflame_wf_color_mode="1" subflame_wf_flame="{mid_hex}""#),
        [0.1, 0.2, 0.0],
        false,
    );
    assert!(
        (outer_m1.color - (200.0 / 256.0)).abs() < 1e-12,
        "outer CM_RED must still read inherited white RGB through middle ColorType::None finalxform, got {}",
        outer_m1.color
    );

    // 5. Subflame smooth_gradient="1" interpolates midpoint between black(0) and white(1) as gray.
    let bw_pal = format!("000000ffffff{}", "000000".repeat(254));
    let smooth_leaf_xml = format!(
        r#"<flame name="sl" size="64 64" center="0 0" scale="20" smooth_gradient="1" oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="{:.17}" symmetry="-1" linear3D="1" coefs="1 0 0 1 0 0" />
  <palette count="256" format="RGB">{bw_pal}</palette>
</flame>"#,
        0.5 / 254.0
    );
    let sl_hex = smooth_leaf_xml
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<String>();
    let sl_pt = eval_one(
        &format!(r#"subflame_wf="1" subflame_wf_color_mode="-2" subflame_wf_flame="{sl_hex}""#),
        [0.1, 0.2, 0.0],
        false,
    );
    let rgb = sl_pt.direct_rgb.expect("CM_FLAME sets direct_rgb");
    let expected_mid = 0.5 * raster_channel(255);
    assert!(
        (rgb[0] - expected_mid).abs() < 1e-6,
        "expected interpolated gray ~{expected_mid}, got {rgb:?}"
    );

    // 6. Weighting field + init-cached coefficients (hourglass3D, idisc, npolar even) and priority-0 post_mandelbox3d_crop.
    let wf_attrs = r#"wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_var_amount_intensity="2.5""#;
    let hg_plain = eval_one(
        r#"hourglass3D="0.7" hourglass3D_maxheight="2.0""#,
        [0.3, 0.4, 0.5],
        false,
    );
    let hg_wf = eval_one(
        &format!(r#"hourglass3D="0.7" hourglass3D_maxheight="2.0" {wf_attrs}"#),
        [0.3, 0.4, 0.5],
        false,
    );
    assert_eq!(
        (hg_plain.x.to_bits(), hg_plain.y.to_bits(), hg_plain.z.to_bits()),
        (hg_wf.x.to_bits(), hg_wf.y.to_bits(), hg_wf.z.to_bits())
    );

    let id_plain = eval_one(r#"idisc="0.7""#, [0.3, 0.4, 0.5], true);
    let id_wf = eval_one(&format!(r#"idisc="0.7" {wf_attrs}"#), [0.3, 0.4, 0.5], true);
    assert_eq!(
        (id_plain.x.to_bits(), id_plain.y.to_bits()),
        (id_wf.x.to_bits(), id_wf.y.to_bits()),
        "idisc XY uses init-cached base amount"
    );
    assert_ne!(
        id_plain.z.to_bits(),
        id_wf.z.to_bits(),
        "idisc preserve_z uses weighted effective amount"
    );

    let pm_plain = eval_one(
        r#"linear3D="1" post_mandelbox3d_crop="0.9" post_mandelbox3d_crop_fx_priority="0" post_mandelbox3d_crop_iterations="2""#,
        [0.3, 0.4, 0.5],
        false,
    );
    let pm_wf = eval_one(
        &format!(
            r#"linear3D="1" post_mandelbox3d_crop="0.9" post_mandelbox3d_crop_fx_priority="0" post_mandelbox3d_crop_iterations="2" {wf_attrs}"#
        ),
        [0.3, 0.4, 0.5],
        false,
    );
    assert_ne!(pm_plain.x.to_bits(), pm_wf.x.to_bits()); // linear3D was weighted, crop runs with base amount

    // 7. Adjacent <color> elements without separator rejected; pixel_flow bare aliases match prefixed.
    let adj_color = r#"<flame name="c" size="64 64" center="0 0" scale="20" oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1" />
  <color index="0" rgb="10 20 30"/><color index="1" rgb="40 50 60"/>
</flame>"#;
    assert!(crate::scene::parse(adj_color).is_err());

    let pf_pref = eval_one(
        r#"pixel_flow="0.5" pixel_flow_angle="35" pixel_flow_len="0.2" pixel_flow_width="120" pixel_flow_seed="9" pixel_flow_enable_dc="1""#,
        [0.3, -0.4, 0.1],
        false,
    );
    let pf_bare = eval_one(
        r#"pixel_flow="0.5" angle="35" len="0.2" width="120" seed="9" enable_dc="1""#,
        [0.3, -0.4, 0.1],
        false,
    );
    assert_eq!(
        (pf_pref.x.to_bits(), pf_pref.y.to_bits(), pf_pref.color.to_bits()),
        (pf_bare.x.to_bits(), pf_bare.y.to_bits(), pf_bare.color.to_bits())
    );
    assert!(crate::scene::parse(&make_scene("", r#"linear3D="1" angle="35""#)).is_err());

    // 8. Solid pixel_xml canonical quoting & literal-space split + small-dim gradient zero-divisor parity.
    let solid_base = format!(
        r#"<flame name="s" size="64 64" center="0 0" scale="20" oversample="2" filter="1.0" quality="1" sld_render_enabled="1" background_type="GRADIENT_2X2" background_ul="0.1 0.2 0.3" background_ur="0.4 0.5 0.6" background_ll="0.2 0.3 0.4" background_lr="0.5 0.6 0.7" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1" />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
    );
    assert!(crate::pixel_xml::resolve(&solid_base, false).is_ok());
    assert!(crate::pixel_xml::resolve(
        &solid_base.replace(r#"background_ul="0.1 0.2 0.3""#, "background_ul='0.1 0.2 0.3'"),
        false,
    )
    .is_err());
    assert!(crate::pixel_xml::resolve(
        &solid_base.replace(r#"background_ul="0.1 0.2 0.3""#, r#"background_ul="0.1  0.2 0.3""#),
        false,
    )
    .is_err());
    let g2x2_corners = [[25, 51, 76], [102, 128, 153], [51, 76, 102], [128, 153, 178]];
    assert_eq!(
        crate::solid_pixels::gradient_color_at(g2x2_corners, None, 0, 0, 1, 1),
        [0, 0, 0]
    );
    let g2x2c_corners = [[20, 40, 60], [80, 100, 120], [140, 160, 180], [200, 220, 240]];
    assert_eq!(
        crate::solid_pixels::gradient_color_at(g2x2c_corners, Some([110, 120, 130]), 0, 0, 2, 2),
        [0, 0, 0]
    );
    assert_eq!(
        crate::solid_pixels::gradient_color_at(g2x2c_corners, Some([110, 120, 130]), 0, 0, 3, 3),
        [0, 0, 0]
    );
    assert_eq!(
        crate::solid_pixels::gradient_color_at(g2x2c_corners, Some([110, 120, 130]), 1, 1, 4, 4),
        [110, 120, 130]
    );
}

#[test]
fn v4_pr1_parity_2450_pins_java_bits_and_guards() {
    let base = include_str!("../../../../fixtures/translation-only.flame");
    let pal = "808080".repeat(256);
    let make_scene = |root_extra: &str, xform_attrs: &str| {
        format!(
            r#"<flame name="v4" size="64 64" center="0 0" scale="20" oversample="1" filter="0.0" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01" {root_extra}>
  <xform weight="1" color="0.5" symmetry="1" coefs="1 0 0 1 0 0" {xform_attrs} />
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
        )
    };
    let eval_xf = |xform_attrs: &str, pt_in: [f64; 3], preserve_z: bool| -> Point {
        let xml = make_scene(if preserve_z { r#"preserve_z="1""# } else { "" }, xform_attrs);
        let sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("parse `{xform_attrs}`: {e}"));
        let tf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(tf, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: pt_in[0],
            y: pt_in[1],
            z: pt_in[2],
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(tf, &mut rng, &mut st, preserve_z);
        assert_eq!(st.abort_error, None);
        p
    };

    // 1. Pinned Temurin 8u512-b09 JWildfire 9.20 64-bit reference values across Waves B1/B2/B3.
    type V4NormCase<'a> = (&'a str, &'a str, [f64; 3], bool, [u64; 3], bool);
    let norm_cases: &[V4NormCase<'_>] = &[
        ("attractor_flow", r#"attractor_flow="0.75""#, [0.3, -0.4, 0.2], true, [0xbfb4a7bbfb4dd959, 0xbfd8afa7d8f03080, 0xbfb583e1042d65e8], false),
        ("ho", r#"ho="0.8""#, [0.3, -0.4, 0.2], false, [0x40076048de7d7a40, 0x3feccc0d15683de0, 0xbfef6b4ad6ef09fa], false),
        ("tanhq", r#"tanhq="0.7""#, [0.3, -0.4, 0.2], false, [0x3fe8968731f42b3d, 0xbfeaf04dec95450c, 0x3fdaf04dec95450c], false),
        ("minkQM", r#"minkQM="0.8""#, [0.35, -0.45, 0.2], true, [0x3fca000666666667, 0xbfd866699999999a, 0x3fc47ae147ae147c], false),
        ("hex_modulus", r#"hex_modulus="0.9""#, [0.3, -0.4, 0.2], true, [0x3fd147ae147ae148, 0xbfd70a3d70a3d70b, 0x3fc70a3d70a3d70b], false),
        ("stripfit", r#"stripfit="0.8""#, [0.3, 1.4, 0.2], true, [0xbfe851eb851eb852, 0xbfdeb851eb851eba, 0x3fc47ae147ae147c], false),
        ("chaosCubes", r#"chaosCubes="0.75""#, [0.3, -0.4, 0.2], false, [0xbfd2823686df1e00, 0x3fc139855230daf0, 0xbfe1c20df1180308], false),
        ("polySurf", r#"polySurf="0.75""#, [0.3, -0.4, 0.2], false, [0xbfe7d9f48821a93a, 0x3fd604442ee3feab, 0x3fde58a75da4eb67], false),
        ("mandelbox2D", r#"mandelbox2D="0.7""#, [0.3, -0.4, 0.2], true, [0x3ff05a8f5c28f5d9, 0xbff1c33333333307, 0x3fc1eb851eb851eb], false),
        ("superShape3d", r#"superShape3d="0.8""#, [0.3, -0.4, 0.2], false, [0xbfd05af70b2fc772, 0x3fe1dd479ab11e96, 0x3fc108f4f659a902], false),
        ("busybrad", r#"busybrad="0.8""#, [0.3, -0.4, 0.2], true, [0x3fd700703b2ef8ae, 0xbfd63f2febf01081, 0x3fc47ae147ae147c], false),
        ("cut_wood", r#"cut_wood="0.8""#, [0.3, -0.4, 0.2], true, [0xbfc2b42693bf01e7, 0xbfd38223465a377a, 0x3fc47ae147ae147c], false),
        ("cut_2ewangtile", r#"cut_2ewangtile="0.8""#, [0.3, -0.4, 0.2], true, [0xbfd999999999999a, 0xbfd999999999999a, 0x3fc47ae147ae147c], true),
        ("linearT", r#"linearT="0.8""#, [0.3, -0.4, 0.2], true, [0x3fc8256139a9c194, 0xbfd671fa3b356279, 0x3fc47ae147ae147c], false),
    ];
    for &(label, attrs, pt_in, pz, exp, exp_hide) in norm_cases {
        let p = eval_xf(attrs, pt_in, pz);
        assert_eq!(
            [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()],
            exp,
            "{label}: xyz mismatch"
        );
        assert_eq!(p.hidden, exp_hide, "{label}: hide mismatch");
    }
    for &(label, attrs, exp_xy) in &[
        ("hexes", r#"hexes="0.8""#, [0xbfc3e946ca0e0753_u64, 0xbfd794616f96da76_u64]),
        ("truchet_hex_crop", r#"truchet_hex_crop="0.8""#, [0x3fceb851eb851eb8_u64, 0xbfd47ae147ae147c_u64]),
        ("truchet2", r#"truchet2="0.8""#, [0x3fceb851eb851eb8_u64, 0xbfd47ae147ae147c_u64]),
    ] {
        let p = eval_xf(attrs, [0.3, -0.4, 0.2], false);
        assert_eq!([p.x.to_bits(), p.y.to_bits()], exp_xy, "{label}: xy mismatch");
    }

    // Post-stage & non-zero vp reference bits (Temurin 8u512-b09):
    let eval_with_vp = |attrs: &str, ap: [f64; 3], vp: [f64; 3], pz: bool| -> Point {
        // Use linear3D="1" on an xform whose affine produces vp, or test post-variations after linear3D="1"
        // when ap == vp. For distinct ap and vp, use two-stage: pre_ztranslate/coefs -> linear3D="1" -> post.
        let xml = make_scene(if pz { r#"preserve_z="1""# } else { "" }, &format!(r#"linear3D="1" {attrs}"#));
        let sc = crate::scene::parse(&xml).unwrap();
        let tf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(12345);
        let mut st = VariationState::new(tf, &mut rng);
        // Set point = vp so linear3D="1" sets pVarTP = vp, then post-variation runs on pVarTP.
        let _ = ap;
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: vp[0],
            y: vp[1],
            z: vp[2],
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(tf, &mut rng, &mut st, pz);
        p
    };
    let p_btc = eval_with_vp(r#"post_bulbtorus_crop="1.0""#, [0.3, -0.4, 0.2], [0.25, -0.35, 0.15], false);
    assert_eq!(
        [p_btc.x.to_bits(), p_btc.y.to_bits(), p_btc.z.to_bits(), p_btc.color.to_bits()],
        [0x3fd0000000000000, 0xbfd6666666666666, 0x3fc3333333333333, 0x3fdc3fde16eaa819],
        "post_bulbtorus_crop"
    );
    let p_asurf = eval_with_vp(r#"post_asurf_crop="0.9""#, [0.3, -0.4, 0.2], [0.2, -0.3, 0.1], false);
    assert_eq!(
        [p_asurf.x.to_bits(), p_asurf.y.to_bits(), p_asurf.z.to_bits(), p_asurf.color.to_bits()],
        [0x3facebb8890b4c5a, 0xbfb5b0ca66c87943, 0x3f9cebb8890b4c5a, 0xbfefff76fb9b80cb],
        "post_asurf_crop"
    );
    let p_cpoly = eval_with_vp(r#"post_crop_polygon="0.9""#, [0.3, -0.4, 0.2], [0.15, -0.1, 0.2], true);
    assert_eq!(
        [p_cpoly.x.to_bits(), p_cpoly.y.to_bits(), p_cpoly.z.to_bits()],
        [0x3fc147ae147ae148, 0xbfb70a3d70a3d70b, 0x3fd851eb851eb852],
        "post_crop_polygon"
    );

    // 2. Wave A: spatial kernels HERMITE/BSPLINE/CATROM/SINEPOW10, inert attrs, and generalized priorities.
    for kernel in ["HERMITE", "BSPLINE", "CATROM", "SINEPOW10"] {
        let xml = base.replace(
            r#"filter="0.0""#,
            &format!(r#"filter="0.75" filter_kernel="{kernel}""#),
        );
        assert_ne!(xml, base, "{kernel}: filter anchor did not match");
        let sc = crate::scene::parse(&xml).unwrap_or_else(|e| panic!("{kernel}: {e}"));
        let req = RenderRequest::from_scene(&sc, 16, 16, 1, PREVIEW_SEED);
        let still = req.resolve(&sc).unwrap_or_else(|e| panic!("{kernel} resolve: {e}"));
        let rgb = still.render().unwrap_or_else(|e| panic!("{kernel} render: {e}"));
        assert_eq!(rgb.len(), 16 * 16 * 3);
    }
    assert!(crate::scene::parse(&base.replace(
        r#"scale="50""#,
        r#"scale="50" bpm="120" cam_zdimcolor="0 0 0" cam_zdimdist="1.5" shading_lightPosX_0="0.5""#,
    ))
    .is_ok());
    assert!(crate::scene::parse(&base.replace(
        r#"linear3D="0.75""#,
        r#"linear3D="0.75" mirror_pre_post_translations="1""#,
    ))
    .is_ok());
    assert!(crate::scene::parse(&make_scene(
        "",
        r#"pre_blur="0.2" pre_blur_fx_priority="0" linear3D="1" post_log_tile2="0.5" post_log_tile2_fx_priority="-1""#,
    ))
    .is_ok());

    // 3. Fail-closed parser guards for PR 1.
    for (label, xml, needle) in [
        ("y_missing_hypergon", make_scene("", r#"y="0.5""#), "y_hypergon"),
        ("pow_block_missing_num", make_scene("", r#"pow_block="0.5""#), "pow_block_numerator"),
        ("q_ode_missing_p3", make_scene("", r#"q_ode="0.5""#), "q_ode_q_ode03"),
        ("pre_stabilize_missing_seed", make_scene("", r#"pre_stabilize="0.5" linear3D="1""#), "pre_stabilize_seed"),
        ("pre_stabilize_n_cap", make_scene("", r#"pre_stabilize="0.5" pre_stabilize_seed="7" pre_stabilize_n="65537" linear3D="1""#), "pre_stabilize_n"),
        ("pointgrid_nonpos", make_scene("", r#"pointgrid_wf="0.5" pointgrid_wf_xcount="0""#), "pointgrid_wf xcount and ycount must be positive"),
        ("hypershift2_nonpos_p", make_scene("", r#"hypershift2="0.5" hypershift2_p="0""#), "hypershift2 p and q must be positive"),
        ("mandelbox2d_iter_cap", make_scene("", r#"mandelbox2D="0.5" mandelbox2D_iterations="1001""#), "mandelbox2D_iterations"),
        ("invalid_priority_2", make_scene("", r#"linear3D="1" ho="0.5" ho_fx_priority="2""#), "unsupported ho priority override"),
        ("dla_wf_refused", make_scene("", r#"dla_wf="0.5""#), "unsupported xform attribute: dla_wf"),
        ("unknown_spaced_attr", make_scene("", r#"linear3D="1" hourglass_pinch z="0""#), "expected '='"),
        ("noncanonical_bpm", base.replace(r#"scale="50""#, "scale='50' bpm='120'"), "bpm requires canonical double-quoted attributes"),
        ("noncanonical_cam_zdimdist", base.replace(r#"scale="50""#, "scale='50' cam_zdimdist='1.5'"), "cam_zdimdist requires canonical double-quoted attributes"),
        ("noncanonical_mirror_pre_post", base.replace(r#"linear3D="0.75""#, "linear3D='0.75' mirror_pre_post_translations='1'"), "mirror_pre_post_translations requires canonical double-quoted attributes"),
        ("nonzero_cam_zdimish", base.replace(r#"scale="50""#, r#"scale="50" cam_zdimish="0.2" cam_zdimdist="1.5""#), "cam_zdimish"),
    ] {
        let err = crate::scene::parse(&xml).err().unwrap_or_default();
        assert!(err.contains(needle), "{label}: expected `{needle}`, got `{err}`");
    }

    // 4. Codex review regression tests (v4 PR 1):
    // #1: Negative polygon radii must never panic in crop_polygon or post_crop_polygon (types 1..=4).
    for kind in 1..=4 {
        let _ = eval_xf(
            &format!(r#"crop_polygon="0.8" crop_polygon_type="{kind}" crop_polygon_radius="-0.5""#),
            [0.3, -0.4, 0.2],
            false,
        );
        let _ = eval_xf(
            &format!(r#"linear3D="1" post_crop_polygon="0.8" post_crop_polygon_type="{kind}" post_crop_polygon_radius="-0.5""#),
            [0.3, -0.4, 0.2],
            false,
        );
    }

    // #2: chaosCubes must abort cleanly on degenerate all-zero seed instead of looping forever.
    {
        let xml = make_scene("", r#"chaosCubes="1" chaosCubes_mode="1" chaosCubes_invert="0""#);
        let sc = crate::scene::parse(&xml).unwrap();
        let tf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(0);
        let mut st = VariationState::new(tf, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: 0.1,
            y: 0.2,
            z: 0.3,
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(tf, &mut rng, &mut st, false);
        assert_eq!(st.abort_error, Some("chaosCubes failed to select valid cube"));
    }

    // #3: Aggregate pre_stabilize_n across scene & recovery Arc-sharing (no reallocation).
    assert!(crate::scene::parse(&make_scene(
        "",
        r#"pre_stabilize="0.5" pre_stabilize_seed="1" pre_stabilize_n="40000" pre_stabilize#1#="0.5" pre_stabilize#1#_seed="2" pre_stabilize#1#_n="40000" linear3D="1""#,
    ))
    .is_err());

    // #5: EnforcedPre and EnforcedNormal post_log_tile2 match native formula & consume all 6 RNG draws.
    for (label, attrs) in [
        ("pre", r#"post_log_tile2="0.7" post_log_tile2_fx_priority="-1" post_log_tile2_spreadx="1.5" post_log_tile2_spready="2.0" linear3D="1""#),
        ("normal", r#"linear3D="1" post_log_tile2="0.7" post_log_tile2_fx_priority="0" post_log_tile2_spreadx="1.5" post_log_tile2_spready="2.0""#),
    ] {
        let sc = crate::scene::parse(&make_scene("", attrs)).unwrap();
        let tf = &sc.layers[0].transforms[0];
        let mut rng = Marsaglia::seeded(4242);
        let mut st = VariationState::new(tf, &mut rng);
        let mut p = Point {
            hidden: false,
            palette_color: None,
            direct_palette_index: None,
            direct_rgb: None,
            rgb_color: false,
            x: 0.3,
            y: -0.4,
            z: 0.2,
            color: 0.5,
            material: 0.0,
            color_mods: [0.0; 4],
        };
        p.apply(tf, &mut rng, &mut st, true);
        let mut ref_rng = Marsaglia::seeded(4242);
        for _ in 0..6 {
            let _ = ref_rng.next();
        }
        assert_eq!(rng.next().to_bits(), ref_rng.next().to_bits(), "{label}: must consume exact 6 RNG draws");
    }

    // #6: Generic EnforcedPost variation must NOT inherit affine weighting field amount or eclipse shift modulation.
    {
        let wf = r#"wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_var_amount_intensity="2.5" wfield_var_param1_intensity="2.0" wfield_var_param1_var_name="eclipse" wfield_var_param1_param_name="shift""#;
        let a = eval_xf(r#"linear3D="0.5" eclipse="0.6" eclipse_shift="0.3" eclipse_fx_priority="1""#, [0.3, -0.4, 0.2], false);
        let b = eval_xf(&format!(r#"linear3D="0.5" eclipse="0.6" eclipse_shift="0.3" eclipse_fx_priority="1" {wf}"#), [0.3, -0.4, 0.2], false);
        // Compare eclipse applied to the post-linear3D point with unmodulated eclipse amount=0.6 & shift=0.3:
        let lin_b = eval_xf(
            r#"linear3D="0.5" wfield_type="VALUE_NOISE" wfield_input="AFFINE" wfield_var_amount_intensity="2.5""#,
            [0.3, -0.4, 0.2],
            false,
        );
        let expected_b = eval_xf(r#"linear3D="1" eclipse="0.6" eclipse_shift="0.3" eclipse_fx_priority="1""#, [lin_b.x, lin_b.y, lin_b.z], false);
        assert_ne!(a.x.to_bits(), b.x.to_bits());
        assert_eq!((b.x.to_bits(), b.y.to_bits()), (expected_b.x.to_bits(), expected_b.y.to_bits()));
    }

    // #7: pre_subflame_wf propagates child direct RGB (color_mode=-2) and child hide flag.
    {
        let leaf = format!(
            r#"<flame name="l" size="32 32" center="0 0" scale="10" oversample="1" filter="0.0" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">
  <xform weight="1" color="1" symmetry="0" linear3D="1" coefs="1 0 0 1 0 0" />
  <palette count="256" format="RGB">{}</palette>
</flame>"#,
            "ffffff".repeat(256)
        );
        let hex = leaf.as_bytes().iter().map(|b| format!("{b:02X}")).collect::<String>();
        let p = eval_xf(
            &format!(r#"pre_subflame_wf="1" pre_subflame_wf_color_mode="-2" pre_subflame_wf_flame="{hex}" linear3D="1""#),
            [0.2, -0.3, 0.0],
            false,
        );
        assert!(p.rgb_color && p.direct_rgb.is_some(), "pre_subflame_wf CM_FLAME must propagate direct RGB");
    }

    // #8: Aggregate iteration budget includes mandelbox2D & crackle budget includes dc_crackle_wf.
    {
        let many_mb = (0..101)
            .map(|i| {
                if i == 0 {
                    r#"mandelbox2D="0.1" mandelbox2D_iterations="1000""#.to_owned()
                } else {
                    format!(r#"mandelbox2D#{i}#="0.1" mandelbox2D#{i}#_iterations="1000""#)
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(crate::scene::parse(&make_scene("", &many_mb)).is_err());
        let many_cr = (0..17)
            .map(|i| {
                if i == 0 {
                    r#"dc_crackle_wf="0.1""#.to_owned()
                } else {
                    format!(r#"dc_crackle_wf#{i}#="0.1""#)
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        assert!(crate::scene::parse(&make_scene("", &many_cr)).is_err());
    }

    // #10: Paired sibling with whitespace in closing tag must fail canonical guard.
    assert!(crate::scene::parse(&format!(
        r#"<flame size="32 32" center="0 0" scale="10"><xform weight="1" color="0.5" coefs="1 0 0 1 0 0" linear3D="1"></xform ><xform weight="0" color="0.5" coefs="1 0 0 1 0 0" blur3D="0"/><palette count="256" format="RGB">{pal}</palette></flame>"#
    ))
    .is_err());

    // #11: attractor_flow and dc_cracklep_wf explicit params win over preset regardless of XML attribute order.
    {
        let p_first = eval_xf(r#"attractor_flow="0.8" attractor_flow_preset="2" attractor_flow_yScale="0.5""#, [0.3, -0.4, 0.2], false);
        let p_last = eval_xf(r#"attractor_flow="0.8" attractor_flow_yScale="0.5" attractor_flow_preset="2""#, [0.3, -0.4, 0.2], false);
        assert_eq!((p_first.x.to_bits(), p_first.y.to_bits(), p_first.z.to_bits()), (p_last.x.to_bits(), p_last.y.to_bits(), p_last.z.to_bits()));

        let c_first = eval_xf(r#"dc_cracklep_wf="0.8" dc_cracklep_wf_preset="1" dc_cracklep_wf_cellsize="0.9""#, [0.3, -0.4, 0.2], false);
        let c_last = eval_xf(r#"dc_cracklep_wf="0.8" dc_cracklep_wf_cellsize="0.9" dc_cracklep_wf_preset="1""#, [0.3, -0.4, 0.2], false);
        assert_eq!((c_first.x.to_bits(), c_first.y.to_bits(), c_first.color.to_bits()), (c_last.x.to_bits(), c_last.y.to_bits(), c_last.color.to_bits()));
    }

    // #12: Non-GLSL spaced Fac. and arbitrary dotted indexed names must remain rejected.
    assert!(crate::scene::parse(&make_scene("", r#"linear3D="1" linear3D_Red Fac.="1.0""#)).is_err());
    assert!(crate::scene::parse(&make_scene("", r#"linear3D#1#="1" linear3D#1#_foo.bar="1.0""#)).is_err());
}

#[test]
fn v4_pr3_hot_path_optimizations_preserve_bit_exact_parity() {
    let fnv64 = |bytes: &[u8]| -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    };
    let pal = (0..256)
        .map(|i| format!("{:02X}{:02X}{:02X}", i, (i * 3) & 255, (255 - i) & 255))
        .collect::<String>();
    // Exercise all 8 inline-dispatched normal variations + preserve_z="1" + pre/post stage-skip
    // vs active pre/post stages + single-orbit fast path + fused non-sharpen filter shading,
    // pinned directly to Temurin 8u512-b09 JWildfire 9.20 WholeRenderProbe outputs.
    let xml_inline_filtered = format!(
        r#"<flame name="hot" size="48 36" center="0 0" scale="16" quality="4" oversample="1" filter="0.6" filter_kernel="GAUSSIAN" brightness="4" gamma="4" gamma_threshold="0.04" vibrancy="1" preserve_z="1" background="0 0 0" background_type="SINGLE_COLOR" bg_transparency="0">
  <xform weight="1" color="0.1" coefs="0.6 0.1 -0.1 0.6 -0.2 0.1" linear3D="0.3" linear="0.2" bubble="0.15" spherical="0.15" spherical3D="0.1" swirl="0.15" sinusoidal="0.15" waves22="0.2" waves22_scalex="0.2" waves22_scaley="0.2" waves22_freqx="2" waves22_freqy="2" waves22_modex="0" waves22_modey="0" waves22_powerx="2" waves22_powery="2"/>
  <xform weight="1" color="0.8" coefs="0.5 -0.2 0.2 0.5 0.25 -0.15" pre_zscale="0.8" linear3D="0.7" post_zscale_wf="0.9"/>
  <palette count="256" format="RGB">{pal}</palette>
</flame>"#
    );
    let scene = crate::scene::parse(&xml_inline_filtered).unwrap();
    let resolved = crate::RenderRequest::from_scene(&scene, 48, 36, 4, 77)
        .resolve(&scene)
        .unwrap();
    let mut raster_gauss = Vec::new();
    let rgb_1t = resolved
        .render_with_raster(|r| {
            raster_gauss = r.to_vec();
            Ok(())
        })
        .unwrap();
    assert_eq!(rgb_1t.len(), 5184);
    assert_eq!(
        fnv64(&rgb_1t),
        0xc3c8_1503_06eb_896a,
        "1T GAUSSIAN RGB must match pinned Java 9.20 byte-for-byte"
    );

    // Pinned Java 9.20 RGBA (bg_transparency="1") with fused non-sharpen filter shading.
    let xml_rgba = xml_inline_filtered.replace(r#"bg_transparency="0""#, r#"bg_transparency="1""#);
    let rgba_scene = crate::scene::parse(&xml_rgba).unwrap();
    let rgba_1t = crate::RenderRequest::from_scene(&rgba_scene, 48, 36, 4, 77)
        .resolve(&rgba_scene)
        .unwrap()
        .render_rgba_threads(1)
        .unwrap();
    assert_eq!(rgba_1t.len(), 6912);
    assert_eq!(
        fnv64(&rgba_1t),
        0xe41f_e42d_f105_620e,
        "1T GAUSSIAN RGBA must match pinned Java 9.20 byte-for-byte"
    );

    // Real adaptive sharpening kernel (`MITCHELL_SINEPOW` + `ADAPTIVE`) pinned to Java 9.20;
    // must share identical density raster with `GAUSSIAN` while producing sharpened RGB.
    let xml_sharp = xml_inline_filtered.replace(
        r#"filter_kernel="GAUSSIAN""#,
        r#"filter_kernel="MITCHELL_SINEPOW" filter_type="ADAPTIVE" filter_sharpness="4.0" filter_low_density="0.025""#,
    );
    let sharp_scene = crate::scene::parse(&xml_sharp).unwrap();
    let mut raster_sharp = Vec::new();
    let rgb_sharp = crate::RenderRequest::from_scene(&sharp_scene, 48, 36, 4, 77)
        .resolve(&sharp_scene)
        .unwrap()
        .render_with_raster(|r| {
            raster_sharp = r.to_vec();
            Ok(())
        })
        .unwrap();
    let raster_bits = |r: &[crate::Bin]| -> Vec<(u32, [u32; 3])> {
        r.iter()
            .map(|b| {
                (
                    b.count,
                    [b.rgb[0].to_bits(), b.rgb[1].to_bits(), b.rgb[2].to_bits()],
                )
            })
            .collect()
    };
    assert_eq!(raster_bits(&raster_gauss), raster_bits(&raster_sharp));
    assert_eq!(rgb_sharp.len(), 5184);
    assert_eq!(
        fnv64(&rgb_sharp),
        0x74d3_0a2b_7ff6_ddd5,
        "1T ADAPTIVE MITCHELL_SINEPOW RGB must match pinned Java 9.20 byte-for-byte"
    );
    assert_ne!(rgb_1t, rgb_sharp);

    // Multi-thread (4T) repeatability across runs.
    let rgb_4a = resolved.render_threads(4).unwrap();
    let rgb_4b = resolved.render_threads(4).unwrap();
    assert_eq!(rgb_4a, rgb_4b);
    assert_eq!(rgb_4a.len(), 5184);
    assert!(rgb_4a.iter().any(|&b| b > 0));
}
