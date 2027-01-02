// SPDX-License-Identifier: GPL-3.0-or-later
use super::variation_kernels::*;
use super::*;

impl Point {
    fn circlize(
        [x, y]: [f64; 2],
        sides: f64,
        rotation: f64,
        amount: f64,
        to_circle: bool,
    ) -> [f64; 2] {
        use crate::fast_sin::{cos, sin};
        use std::f64::consts::{PI, TAU};
        let angle = crate::fast_atan::atan2(y, x);
        let radius = crate::fast_sqrt::sqrt(x * x + y * y) + 1e-300;
        let delta = angle - rotation;
        let sector = PI / sides;
        let factor =
            cos(sector) / cos(delta - sector * (2.0 * ((sides * delta) / TAU).floor() + 1.0));
        let target = if to_circle {
            radius / factor
        } else {
            radius * factor
        };
        let radius = (1.0 - amount) * radius + amount * target;
        [radius * cos(angle), radius * sin(angle)]
    }

    #[cfg(test)]
    pub(super) fn apply(
        &mut self,
        t: &Transform,
        rng: &mut Marsaglia,
        variation_state: &mut VariationState,
        preserve_z: bool,
    ) {
        self.apply_inner(t, rng, variation_state, preserve_z, &|| false);
    }

    pub(super) fn apply_inner(
        &mut self,
        t: &Transform,
        rng: &mut Marsaglia,
        variation_state: &mut VariationState,
        preserve_z: bool,
        cancelled: &impl Fn() -> bool,
    ) {
        let [yz, zx] = t.affine_yz_zx.each_ref();
        let [mut ax, mut ay, mut az] = variation_state
            .affine
            .apply([self.x, self.y, self.z], [&t.affine, yz, zx]);
        let wfield = t.weighting_field.as_ref().map(|field| {
            let pt = match field.input {
                crate::weighting_field::WeightingFieldInput::Affine => [ax, ay, az],
                crate::weighting_field::WeightingFieldInput::Position => [self.x, self.y, self.z],
            };
            (field, field.sample(pt))
        });
        let modulate_amount = |base: f64| -> f64 {
            if let Some((field, value)) = wfield {
                if value.abs() > 1e-8 && field.var_amount_intensity.abs() > 1e-8 {
                    return base * (1.0 + value * field.var_amount_intensity);
                }
            }
            base
        };
        let old_pos = [self.x, self.y, self.z];
        let mut affine_color = match t.color_type {
            ColorType::Diffusion => {
                let c1 = (1.0 + t.symmetry) * 0.5;
                let c2 = t.color * (1.0 - t.symmetry) * 0.5;
                self.color * c1 + c2
            }
            ColorType::Cyclic => {
                let mut c = (self.color + t.symmetry) % 1.0;
                if c < 0.0 {
                    c += 1.0;
                }
                c
            }
            ColorType::Distance | ColorType::None => self.color,
        };
        let mut direct_rgb: Option<[f64; 3]> = None;
        // Pre-stage order also determines which variation consumes the next draw.
        let mut z = 0.0;
        if variation_state.has_pre {
            for (index, v) in t.variations.iter().enumerate() {
                let amount = modulate_amount(v.amount);
                match t.priority_overrides.get(index).copied().unwrap_or_default() {
                    crate::scene::PriorityOverride::EnforcedPre => {
                        if let VariationKind::PostLogTile2 {
                            spreadx,
                            spready,
                            spreadz,
                        } = v.kind
                        {
                            let mut pt = [ax, ay, az];
                            apply_post_log_tile2(&mut pt, spreadx, spready, spreadz, amount, rng);
                            [ax, ay, az] = pt;
                            continue;
                        }
                        let mut in_pt = [ax, ay, az];
                        let in_color = affine_color;
                        self.apply_normal_variation(
                            index,
                            v,
                            amount,
                            t,
                            rng,
                            variation_state,
                            preserve_z,
                            cancelled,
                            wfield,
                            &mut in_pt,
                            in_color,
                            &mut ax,
                            &mut ay,
                            &mut az,
                            &mut affine_color,
                            &mut direct_rgb,
                        );
                        continue;
                    }
                    crate::scene::PriorityOverride::Native => {}
                    _ => continue,
                }
                match v.kind {
                    VariationKind::PrePostCirclize {
                        sides,
                        rotation,
                        reverse,
                    } => {
                        [ax, ay] = Self::circlize([ax, ay], sides, rotation, amount, !reverse);
                    }
                    VariationKind::PrePostMobius {
                        coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                    } if amount != 0.0 => {
                        let ur = dr * ax - di * ay - br;
                        let ui = dr * ay + di * ax - bi;
                        let vr = -cr * ax + ci * ay + ar;
                        let vi = -cr * ay - ci * ax + ai;
                        let denom = vr * vr + vi * vi;
                        if denom != 0.0 {
                            let scale = 1.0 / (amount * denom);
                            [ax, ay] = [scale * (ur * vr + ui * vi), scale * (ui * vr - ur * vi)];
                        }
                    }
                    VariationKind::PreWaves22(waves) => {
                        let [u, w] = waves22([ax, ay], waves, amount);
                        ax += u;
                        ay += w;
                        if preserve_z {
                            az += amount * az;
                        }
                    }
                    VariationKind::PreZScale => az *= amount,
                    VariationKind::PreZTranslate => az += amount,
                    VariationKind::PreCircleCrop {
                        radius,
                        x: cx,
                        y: cy,
                        c_a,
                        zero,
                    } => {
                        ax -= cx;
                        ay -= cy;
                        let rad = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                        let ang = crate::fast_atan::atan2(ay, ax);
                        let rdc = radius + (rng.next() * 0.5 * c_a);
                        let esc = rad > radius;
                        let cr0 = zero == 1;
                        let s = crate::fast_sin::sin(ang);
                        let c = crate::fast_sin::cos(ang);
                        self.hidden = false;
                        if cr0 && esc {
                            ax = 0.0;
                            ay = 0.0;
                            self.hidden = true;
                        } else if !cr0 && esc {
                            ax = amount * rdc * c + cx;
                            ay = amount * rdc * s + cy;
                        } else {
                            ax = amount * ax + cx;
                            ay = amount * ay + cy;
                        }
                    }
                    VariationKind::PreAuger {
                        freq,
                        weight,
                        sym,
                        scale,
                    } => {
                        let s = crate::fast_sin::sin(freq * ax);
                        let t = crate::fast_sin::sin(freq * ay);
                        let dy = ay + weight * (scale * s * 0.5 + ay.abs() * s);
                        let dx = ax + weight * (scale * t * 0.5 + ax.abs() * t);
                        ax += amount * (ax + sym * (dx - ax));
                        ay += amount * dy;
                        if preserve_z {
                            az += amount * az;
                        }
                    }
                    VariationKind::PreSpherical => {
                        let scale = amount / (ax * ax + ay * ay + 1.0e-300);
                        ax *= scale;
                        ay *= scale;
                    }
                    VariationKind::PreSphericalEnforced => {
                        let scale = amount / (ax * ax + ay * ay + 1.0e-300);
                        ax += ax * scale;
                        ay += ay * scale;
                        if preserve_z {
                            az += amount * az;
                        }
                    }
                    VariationKind::PreMobiq(m) => {
                        let [dx, dy, dz] = Self::mobiq_step(&m, [ax, ay, az], amount);
                        ax += dx;
                        ay += dy;
                        az += dz;
                    }
                    VariationKind::PreMobius3DWithInverse(m) => {
                        let [dx, dy, dz] =
                            Self::mobius3d_with_inverse_step(&m, [ax, ay, az], amount, rng);
                        ax += dx;
                        ay += dy;
                        az += dz;
                    }
                    VariationKind::PreCurl { c1, c2 } => {
                        [ax, ay] = curl(ax, ay, c1, c2, amount);
                    }
                    VariationKind::PreBlur => {
                        let state = slot_get_mut(&mut variation_state.pre_blur, index)
                            .expect("initialized pre-blur state");
                        let angle = rng.next() * 2.0 * std::f64::consts::PI;
                        let [a, b, c, d, e, f] = state.draws;
                        let radius = amount * (a + b + c + d + e + f - 3.0);
                        state.draws[state.index] = rng.next();
                        // The Java mask visits only slots 0 and 1, not all six.
                        state.index = (state.index + 1) & 5;
                        ax += radius * crate::fast_sin::cos(angle);
                        ay += radius * crate::fast_sin::sin(angle);
                    }
                    VariationKind::PreBlur3D => {
                        let state = slot_get_mut(&mut variation_state.pre_blur3d, index)
                            .expect("initialized pre_blur3D state");
                        let azimuth = rng.next() * 2.0 * std::f64::consts::PI;
                        let sina = crate::fast_sin::sin(azimuth);
                        let cosa = crate::fast_sin::cos(azimuth);
                        let [a, b, c, d, e, f] = state.draws;
                        let radius = amount * (a + b + c + d + e + f - 3.0);
                        state.draws[state.index] = rng.next();
                        // The Java mask visits only slots 0 and 1, not all six.
                        state.index = (state.index + 1) & 5;
                        let polar = rng.next() * std::f64::consts::PI;
                        let sinb = crate::fast_sin::sin(polar);
                        let cosb = crate::fast_sin::cos(polar);
                        ax += radius * sinb * cosa;
                        ay += radius * sinb * sina;
                        az += radius * cosb;
                    }
                    VariationKind::PreWave3DWf {
                        axis,
                        wavelen,
                        phase,
                        damping,
                        centre: [cx, cy, cz],
                    } => {
                        let dx = ax - cx;
                        let dy = ay - cy;
                        let dz = az - cz;
                        let r = match axis {
                            3 => crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz),
                            1 => crate::fast_sqrt::sqrt(dy * dy + dz * dz),
                            2 => crate::fast_sqrt::sqrt(dz * dz + dx * dx),
                            _ => crate::fast_sqrt::sqrt(dx * dx + dy * dy),
                        };
                        let dl = r / wavelen;
                        let mut amplitude = amount;
                        if damping.abs() > 1.0e-300 {
                            amplitude *= crate::fast_ejulia::exp(-dl * damping);
                        }
                        let wave_sin =
                            crate::fast_sin::sin(2.0 * std::f64::consts::PI * dl + phase);
                        let wave_sin = if wave_sin.is_nan() {
                            f64::from_bits(0x7ff8_0000_0000_0000)
                        } else {
                            wave_sin
                        };
                        let amp = amplitude * wave_sin;
                        match axis {
                            3 => {
                                let l =
                                    crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz) + 1.0e-16;
                                ax += (dx / l) * amp;
                                ay += (dy / l) * amp;
                                az += (dz / l) * amp;
                            }
                            1 => ax += amp,
                            2 => ay += amp,
                            _ => az += amp,
                        }
                    }
                    VariationKind::PreRecip(pr) => {
                        let m_2_pi = 2.0 / std::f64::consts::PI;
                        let mut xx = 0.0;
                        let mut yy = 0.0;
                        let mut xr = ax;
                        let mut yr = ay;
                        if pr.reciprocalpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                ax * pr.zx_mult + pr.zx_add,
                                ay * pr.zy_mult + pr.zy_add,
                            );
                            zc.recip();
                            zc.scale(amount);
                            xr = pr.reciprocalpow * zc.re;
                            yr = pr.reciprocalpow * zc.im;
                        }
                        if pr.dividepow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            let mut z2 = JavaComplex::new(xr, yr);
                            z2.dec();
                            zc.inc();
                            zc.div(z2);
                            zc.scale(amount * m_2_pi);
                            xr = pr.dividepow * zc.re;
                            yr = pr.dividepow * zc.im;
                        }
                        if pr.sqrtpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.sqrt();
                            zc.scale(amount);
                            if rng.next() < 0.5 {
                                xr = pr.sqrtpow * zc.re;
                                yr = pr.sqrtpow * zc.im;
                            } else {
                                xr = pr.sqrtpow * -zc.re;
                                yr = pr.sqrtpow * -zc.im;
                            }
                        }
                        if pr.asinhpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.asinh();
                            zc.scale(amount * m_2_pi);
                            xx += pr.asinhpow * zc.re;
                            yy += pr.asinhpow * zc.im;
                        }
                        if pr.acoshpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.acosh();
                            zc.scale(amount * m_2_pi);
                            if rng.next() < 0.5 {
                                xx += pr.acoshpow * zc.re;
                                yy += pr.acoshpow * zc.im;
                            } else {
                                xx += pr.acoshpow * -zc.re;
                                yy += pr.acoshpow * -zc.im;
                            }
                        }
                        if pr.atanhpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.atanh();
                            zc.scale(amount * m_2_pi);
                            xx += pr.atanhpow * zc.re;
                            yy += pr.atanhpow * zc.im;
                        }
                        if pr.asechpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.asech();
                            zc.scale(amount * m_2_pi);
                            xx += pr.asechpow * zc.re;
                            yy += pr.asechpow * zc.im;
                        }
                        if pr.acosechpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.acosech();
                            zc.scale(amount * m_2_pi);
                            if rng.next() < 0.5 {
                                xx += pr.acosechpow * zc.re;
                                yy += pr.acosechpow * zc.im;
                            } else {
                                xx += pr.acosechpow * -zc.re;
                                yy += pr.acosechpow * -zc.im;
                            }
                        }
                        if pr.acothpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.acoth();
                            zc.scale(amount * m_2_pi);
                            xx += pr.acothpow * zc.re;
                            yy += pr.acothpow * zc.im;
                        }
                        if pr.logpow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.log();
                            zc.scale(amount * m_2_pi);
                            xx += pr.logpow * zc.re;
                            yy += pr.logpow * zc.im;
                        }
                        if pr.exppow != 0.0 {
                            let mut zc = JavaComplex::new(
                                xr * pr.zx_mult + pr.zx_add,
                                yr * pr.zy_mult + pr.zy_add,
                            );
                            zc.exp();
                            zc.scale(amount * m_2_pi);
                            xx += pr.exppow * zc.re;
                            yy += pr.exppow * zc.im;
                        }
                        if pr.asinhpow
                            + pr.acoshpow
                            + pr.atanhpow
                            + pr.asechpow
                            + pr.acosechpow
                            + pr.acothpow
                            + pr.logpow
                            + pr.exppow
                            == 0.0
                        {
                            ax = xr;
                            ay = yr;
                        } else {
                            ax = xx;
                            ay = yy;
                        }
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                    VariationKind::PreBWraps2 {
                        cellsize,
                        inner_twist,
                        outer_twist,
                        g2,
                        r2,
                        rfactor,
                    } => {
                        let vx = ax;
                        let vy = ay;
                        if cellsize.abs() < 1.0e-300 {
                            ax = amount * vx;
                            ay = amount * vy;
                        } else {
                            let cx = ((vx / cellsize).floor() + 0.5) * cellsize;
                            let cy = ((vy / cellsize).floor() + 0.5) * cellsize;
                            let mut lx = vx - cx;
                            let mut ly = vy - cy;
                            if (lx * lx + ly * ly) > r2 {
                                ax = amount * vx;
                                ay = amount * vy;
                            } else {
                                lx *= g2;
                                ly *= g2;
                                let r = rfactor / ((lx * lx + ly * ly) / 4.0 + 1.0);
                                lx *= r;
                                ly *= r;
                                let r = (lx * lx + ly * ly) / r2;
                                let theta = inner_twist * (1.0 - r) + outer_twist * r;
                                let s = crate::fast_sin::sin(theta);
                                let c = crate::fast_sin::cos(theta);
                                let nvx = cx + c * lx + s * ly;
                                let nvy = cy - s * lx + c * ly;
                                ax = amount * nvx;
                                ay = amount * nvy;
                            }
                        }
                    }
                    VariationKind::PreFalloff3(f) => {
                        let v_out = eval_falloff3(f, ax, ay, az, affine_color, rng);
                        ax = v_out[0] * amount;
                        ay = v_out[1] * amount;
                        az = v_out[2] * amount;
                    }
                    VariationKind::PreBoarders2 { c, left, right } => {
                        [ax, ay] =
                            cluster_o3_p3::boarders2_point([ax, ay], c, left, right, amount, rng);
                    }
                    VariationKind::PreSpinZ => {
                        [ax, ay] = cluster_v2_p3::spin_z([ax, ay], v.amount);
                    }
                    VariationKind::PreSinusoidal3D => {
                        [ax, ay, az] = cluster_v2_p3::pre_sinusoidal3d([ax, ay, az], amount);
                    }
                    VariationKind::PreRotateX => {
                        let sina = crate::fast_sin::sin(amount * std::f64::consts::PI * 0.5);
                        let cosa = crate::fast_sin::cos(amount * std::f64::consts::PI * 0.5);
                        let nz = cosa * az - sina * ay;
                        ay = sina * az + cosa * ay;
                        az = nz;
                    }
                    VariationKind::PreRotateY => {
                        let sina = crate::fast_sin::sin(amount * std::f64::consts::PI * 0.5);
                        let cosa = crate::fast_sin::cos(amount * std::f64::consts::PI * 0.5);
                        let nx = cosa * ax - sina * az;
                        az = sina * ax + cosa * az;
                        ax = nx;
                    }
                    VariationKind::PreDisc3D { pi } => {
                        [ax, ay, az] = cluster_v3_p3::disc3d([ax, ay, az], pi, amount);
                    }
                    VariationKind::PreStabilize { p, dc, .. } => {
                        let st = slot_get_mut(&mut variation_state.pre_stabilize, index)
                            .expect("initialized pre_stabilize state");
                        let mut pt = [ax, ay, az];
                        st.step(p, dc, &mut pt, &mut affine_color, rng);
                        [ax, ay, az] = pt;
                    }
                    VariationKind::PreSubFlameWf {
                        plan,
                        scale,
                        cosa,
                        sina,
                        offset,
                        colorscale_z,
                        color_mode,
                    } => {
                        let sub = slot_get_mut(&mut variation_state.subflames, index)
                            .expect("initialized pre_subflame_wf state");
                        sub.step(
                            &t.subflames[plan],
                            scale,
                            cosa,
                            sina,
                            offset,
                            colorscale_z,
                            rng,
                            cancelled,
                        );
                        if let Some(err) = sub
                            .variations
                            .iter()
                            .chain(&sub.final_variations)
                            .find_map(|st| st.abort_error)
                        {
                            variation_state.abort_error = Some(err);
                            return;
                        }
                        ax = sub.q.x;
                        ay = sub.q.y;
                        az = sub.q.z;
                        self.apply_subflame_color(
                            sub,
                            color_mode,
                            &mut affine_color,
                            &mut direct_rgb,
                        );
                    }
                    VariationKind::PrePostAffine(p) => {
                        [ax, ay, az] = cluster_v2_p3::prepost_affine_inv([ax, ay, az], p, amount);
                    }
                    VariationKind::PreMirror {
                        axis,
                        shift,
                        scale: [sx, sy],
                        color_shift,
                    } if amount.abs() > 1e-8 => {
                        if axis[0] && rng.next() < 0.5 {
                            ax = sx * (-ax - shift[0]);
                            ay *= sy;
                            affine_color = (affine_color + color_shift[0]) % 1.0;
                        }
                        if axis[1] && rng.next() < 0.5 {
                            ax *= sx;
                            ay = sy * (-ay - shift[1]);
                            affine_color = (affine_color + color_shift[1]) % 1.0;
                        }
                        if axis[2] && rng.next() < 0.5 {
                            az = -az - shift[2];
                            affine_color = (affine_color + color_shift[2]) % 1.0;
                        }
                    }
                    VariationKind::Crop {
                        post: false,
                        bounds,
                        scatter,
                        zero,
                    } => {
                        let (xy, hidden) = crop([ax, ay], bounds, scatter, zero, amount, rng);
                        [ax, ay] = xy;
                        self.hidden = hidden;
                    }
                    _ => {}
                }
            }
        }
        let mut color = affine_color;
        let mut x = 0.0;
        let mut y = 0.0;
        for (var_index, variation) in t.variations.iter().enumerate() {
            let amount = modulate_amount(variation.amount);
            match t
                .priority_overrides
                .get(var_index)
                .copied()
                .unwrap_or_default()
            {
                crate::scene::PriorityOverride::Native => {
                    match &variation.kind {
                        VariationKind::Linear3D => {
                            x += amount * ax;
                            y += amount * ay;
                            z += amount * az;
                            continue;
                        }
                        VariationKind::Linear => {
                            x += amount * ax;
                            y += amount * ay;
                            if preserve_z {
                                z += amount * az;
                            }
                            continue;
                        }
                        VariationKind::Bubble => {
                            let radius = (ax * ax + ay * ay) / 4.0 + 1.0;
                            let scale = amount / radius;
                            x += scale * ax;
                            y += scale * ay;
                            z += amount * (2.0 / radius - 1.0);
                            continue;
                        }
                        VariationKind::Spherical => {
                            let r = amount / (ax * ax + ay * ay + 1.0e-300);
                            x += ax * r;
                            y += ay * r;
                            if preserve_z {
                                z += amount * az;
                            }
                            continue;
                        }
                        VariationKind::Spherical3D => {
                            let r = amount / (ax * ax + ay * ay + az * az + 1.0e-300);
                            x += ax * r;
                            y += ay * r;
                            z += az * r;
                            continue;
                        }
                        VariationKind::Swirl => {
                            let r2 = ax * ax + ay * ay;
                            let sin = crate::fast_sin::sin(r2);
                            let cos = crate::fast_sin::cos(r2);
                            x += amount * (sin * ax - cos * ay);
                            y += amount * (cos * ax + sin * ay);
                            if preserve_z {
                                z += amount * az;
                            }
                            continue;
                        }
                        VariationKind::Sinusoidal => {
                            let [dx, dy] = cluster_v2_p3::sinusoidal([ax, ay], amount);
                            x += dx;
                            y += dy;
                            if preserve_z {
                                z += amount * az;
                            }
                            continue;
                        }
                        VariationKind::Waves22(waves) => {
                            let [dx, dy] = waves22([ax, ay], *waves, amount);
                            x += dx;
                            y += dy;
                            if preserve_z {
                                z += amount * az;
                            }
                            continue;
                        }
                        _ => {}
                    }
                    let mut in_affine_pt = [ax, ay, az];
                    self.apply_normal_variation(
                        var_index,
                        variation,
                        amount,
                        t,
                        rng,
                        variation_state,
                        preserve_z,
                        cancelled,
                        wfield,
                        &mut in_affine_pt,
                        affine_color,
                        &mut x,
                        &mut y,
                        &mut z,
                        &mut color,
                        &mut direct_rgb,
                    );
                    ax = in_affine_pt[0];
                    ay = in_affine_pt[1];
                    az = in_affine_pt[2];
                }
                crate::scene::PriorityOverride::EnforcedNormal => match variation.kind {
                    VariationKind::PreBlur => {
                        let state = slot_get_mut(&mut variation_state.pre_blur, var_index)
                            .expect("initialized pre-blur state");
                        let _angle = rng.next() * 2.0 * std::f64::consts::PI;
                        state.draws[state.index] = rng.next();
                        state.index = (state.index + 1) & 5;
                    }
                    VariationKind::PostLogTile2 {
                        spreadx,
                        spready,
                        spreadz,
                    } => {
                        let mut pt = [x, y, z];
                        apply_post_log_tile2(&mut pt, spreadx, spready, spreadz, amount, rng);
                        [x, y, z] = pt;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if variation_state.has_post {
            for (index, v) in t.variations.iter().enumerate() {
                let amount = modulate_amount(v.amount);
                match t.priority_overrides.get(index).copied().unwrap_or_default() {
                    crate::scene::PriorityOverride::EnforcedPost => {
                        let mut in_pt = [x, y, z];
                        let in_color = color;
                        self.apply_normal_variation(
                            index,
                            v,
                            v.amount,
                            t,
                            rng,
                            variation_state,
                            preserve_z,
                            cancelled,
                            None,
                            &mut in_pt,
                            in_color,
                            &mut x,
                            &mut y,
                            &mut z,
                            &mut color,
                            &mut direct_rgb,
                        );
                        continue;
                    }
                    crate::scene::PriorityOverride::Native => {}
                    _ => continue,
                }
                match v.kind {
                    VariationKind::Flatten => z = 0.0,
                    VariationKind::PrePostCirclize {
                        sides,
                        rotation,
                        reverse,
                    } => {
                        [x, y] = Self::circlize([x, y], sides, rotation, amount, reverse);
                    }
                    VariationKind::PrePostMobius {
                        coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                    } if amount != 0.0 => {
                        let ur = ar * x - ai * y + br;
                        let ui = ar * y + ai * x + bi;
                        let vr = cr * x - ci * y + dr;
                        let vi = cr * y + ci * x + di;
                        let denom = vr * vr + vi * vi;
                        if denom != 0.0 {
                            let scale = amount / denom;
                            [x, y] = [scale * (ur * vr + ui * vi), scale * (ui * vr - ur * vi)];
                        }
                    }
                    VariationKind::PostSmartCrop(sc) => {
                        let (xi, yi, zi) = if sc.static_mode == 2 {
                            (x, y, z)
                        } else {
                            (ax, ay, az)
                        };
                        let ang = crate::fast_atan::atan2(yi, xi);
                        let rad = crate::fast_sqrt::sqrt(xi * xi + yi * yi);
                        if sc.radial {
                            let edge = sc.edge * (rng.next() - 0.5);
                            let mut xang = ang / std::f64::consts::TAU + 1.0 + edge;
                            xang = (xang - f64::from(xang as i32)) * std::f64::consts::TAU;
                            if xi.is_finite()
                                && yi.is_finite()
                                && (!ang.is_finite() || !edge.is_finite() || !xang.is_finite())
                            {
                                variation_state.abort_error =
                                    Some("post_smartcrop produced non-finite crop geometry");
                                return;
                            }
                            if (xang > sc.workpower) == sc.mode {
                                if sc.cropmode == 2 {
                                    let prev =
                                        *slot_get(&variation_state.smart_crop_previous, index)
                                            .expect("initialized post_smartcrop state");
                                    if sc.static_mode == 2 || sc.static_mode == -1 {
                                        [x, y, z, color] = prev;
                                    } else {
                                        x += prev[0];
                                        y += prev[1];
                                        z += prev[2];
                                        color = prev[3];
                                    }
                                } else {
                                    let a = if ((rng.next() * 2.0) as i32) > 0 {
                                        sc.workpower
                                            + (rng.next() * sc.scatter + sc.offset + edge)
                                                * std::f64::consts::PI
                                    } else {
                                        -(rng.next() * sc.scatter + sc.offset + edge)
                                            * std::f64::consts::PI
                                    };
                                    let s = crate::fast_sin::sin(a);
                                    let c = crate::fast_sin::cos(a);
                                    if sc.static_mode == 2 || sc.static_mode == -1 {
                                        x = amount * rad * c;
                                        y = amount * rad * s;
                                        z = amount * zi;
                                    } else {
                                        x += amount * rad * c;
                                        y += amount * rad * s;
                                        z += amount * zi;
                                    }
                                }
                            }
                        } else {
                            let coeff = if sc.distortion == 0.0 {
                                1.0
                            } else {
                                let mut xang = (ang + std::f64::consts::PI) / sc.alpha;
                                xang -= f64::from(xang as i32);
                                if xang >= 0.5 {
                                    xang = 1.0 - xang;
                                }
                                let mut c_val = 1.0 / crate::fast_sin::cos(xang * sc.alpha);
                                if sc.roundstr != 0.0 {
                                    let wwidth = (if sc.roundwidth != 1.0 {
                                        crate::fast_pow::exp(
                                            crate::java_log::log(xang * 2.0) * sc.roundwidth,
                                        )
                                    } else {
                                        xang * 2.0
                                    }) * sc.roundcoeff;
                                    c_val = ((1.0 - wwidth) * c_val + wwidth).abs();
                                }
                                if sc.distortion != 1.0 {
                                    c_val = crate::fast_pow::exp(
                                        crate::java_log::log(c_val) * sc.distortion,
                                    );
                                }
                                c_val
                            };
                            let xr = coeff
                                * if sc.edge != 0.0 {
                                    sc.workradius + sc.edge * (rng.next() - 0.5)
                                } else {
                                    sc.workradius
                                };
                            if xi.is_finite()
                                && yi.is_finite()
                                && (!ang.is_finite() || !coeff.is_finite() || !xr.is_finite())
                            {
                                variation_state.abort_error =
                                    Some("post_smartcrop produced non-finite crop geometry");
                                return;
                            }
                            if (rad > xr) == sc.mode {
                                if sc.cropmode == 2 {
                                    let prev =
                                        *slot_get(&variation_state.smart_crop_previous, index)
                                            .expect("initialized post_smartcrop state");
                                    if sc.static_mode == 2 || sc.static_mode == -1 {
                                        [x, y, z, color] = prev;
                                    } else {
                                        x += prev[0];
                                        y += prev[1];
                                        z += prev[2];
                                        color = prev[3];
                                    }
                                } else {
                                    let rdc = if sc.cropmode > 0 { 1.0 } else { 0.0 } * xr
                                        + coeff * (rng.next() * sc.scatter + sc.offset);
                                    let s = crate::fast_sin::sin(ang);
                                    let c = crate::fast_sin::cos(ang);
                                    if sc.static_mode == 2 || sc.static_mode == -1 {
                                        x = amount * rdc * c;
                                        y = amount * rdc * s;
                                        z = amount * zi;
                                    } else {
                                        x += amount * rdc * c;
                                        y += amount * rdc * s;
                                        z += amount * zi;
                                    }
                                }
                            } else {
                                let prev =
                                    slot_get_mut(&mut variation_state.smart_crop_previous, index)
                                        .expect("initialized post_smartcrop state");
                                prev[0] = amount * xi;
                                prev[1] = amount * yi;
                                prev[2] = amount * zi;
                                if sc.cropmode == 2 {
                                    prev[3] = color;
                                }
                                if sc.static_mode > 0 {
                                    x = prev[0];
                                    y = prev[1];
                                    z = prev[2];
                                } else {
                                    x += prev[0];
                                    y += prev[1];
                                    z += prev[2];
                                }
                            }
                        }
                    }
                    VariationKind::PostInflateZ => {
                        let angle = crate::fast_atan::atan2(y, x);
                        z += v.amount * (crate::fast_sin::sin(angle) - y * 2.0);
                    }
                    VariationKind::PostRBlur {
                        s2,
                        offset,
                        center_x,
                        center_y,
                    } => {
                        let dx = x - center_x;
                        let dy = y - center_y;
                        let mut r = crate::fast_sqrt::sqrt(dx * dx + dy * dy) - offset;
                        if r < 0.0 {
                            r = 0.0;
                        }
                        r *= s2;
                        x = amount * (x + (rng.next() - 0.5) * r);
                        y = amount * (y + (rng.next() - 0.5) * r);
                    }
                    VariationKind::PostCurl { c1, c2 } => {
                        let (tx, ty) = (x, y);
                        let c1p = c1 * v.amount;
                        let c2p = c2 * v.amount;
                        let c22p = 2.0 * c2p;
                        let re = 1.0 + c1p * tx + c2p * (tx * tx - ty * ty);
                        let im = c1p * ty + c22p * tx * ty;
                        let r = re * re + im * im + 1.0e-300;
                        x = (tx * re + ty * im) / r;
                        y = (ty * re - tx * im) / r;
                    }
                    VariationKind::PostLogTile2 {
                        spreadx,
                        spready,
                        spreadz,
                    } => {
                        let mut pt = [x, y, z];
                        apply_post_log_tile2(&mut pt, spreadx, spready, spreadz, amount, rng);
                        [x, y, z] = pt;
                    }
                    VariationKind::PostCurl3D { cx, cy, cz } => {
                        let tx = x;
                        let ty = y;
                        let tz = z;
                        let r2 = tx * tx + ty * ty + tz * tz;
                        let c2 = cx * cx + cy * cy + cz * cz;
                        let r = v.amount
                            / (r2 * c2 + (2.0 * cx) * tx - (2.0 * cy) * ty + (2.0 * cz) * tz + 1.0);
                        x += r * (tx + cx * r2);
                        y += r * (ty - cy * r2);
                        z += r * (tz + cz * r2);
                    }
                    VariationKind::PostWaves2B(w) => {
                        let (tx, ty, tz) = (x, y, z);
                        let (dx, dy) = waves2b_delta(w, tx, ty);
                        x += v.amount * dx;
                        y += v.amount * dy;
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::PostWaves23D { freq, scale } => {
                        let (tx, ty, tz) = (x, y, z);
                        let avgxy = (tx + ty) / 2.0;
                        x += v.amount * (tx + scale * crate::fast_sin::sin(ty * freq));
                        y += v.amount * (ty + scale * crate::fast_sin::sin(tx * freq));
                        z += v.amount * (tz + scale * crate::fast_sin::sin(avgxy * freq));
                    }
                    VariationKind::PostWaves2 { sx, sy, fx, fy } => {
                        let (tx, ty, tz) = (x, y, z);
                        x += v.amount * (tx + sx * crate::fast_sin::sin(ty * fx));
                        y += v.amount * (ty + sy * crate::fast_sin::sin(tx * fy));
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::PostMobius {
                        coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                    } => {
                        let (tx, ty, tz) = (x, y, z);
                        let ur = ar * tx - ai * ty + br;
                        let ui = ar * ty + ai * tx + bi;
                        let vr = cr * tx - ci * ty + dr;
                        let vi = cr * ty + ci * tx + di;
                        let denominator = vr * vr + vi * vi;
                        if denominator != 0.0 {
                            let scale = v.amount / denominator;
                            x += scale * (ur * vr + ui * vi);
                            y += scale * (ui * vr - ur * vi);
                            if preserve_z {
                                z += v.amount * tz;
                            }
                        }
                    }
                    VariationKind::PostLinear3D => {
                        let (tx, ty, tz) = (x, y, z);
                        x += v.amount * tx;
                        y += v.amount * ty;
                        z += v.amount * tz;
                    }
                    VariationKind::PostBlob3D { low, high, waves } => {
                        use crate::fast_sin::{cos, sin};
                        let (tx, ty) = (x, y);
                        let angle = crate::fast_atan::atan2(tx, ty);
                        let wave_sin = sin(waves * angle);
                        let radius = crate::fast_sqrt::sqrt(tx * tx + ty * ty)
                            * (low + (high - low) * (0.5 + 0.5 * wave_sin));
                        x += v.amount * (sin(angle) * radius);
                        y += v.amount * (cos(angle) * radius);
                        z += v.amount * (wave_sin * radius);
                    }
                    VariationKind::PostHypertile3D2 {
                        pa,
                        cx,
                        c2,
                        c2x,
                        s2x,
                        s2y,
                        s2z,
                    } => {
                        let (tx, ty, tz) = (x, y, z);
                        let r2 = tx * tx + ty * ty + tz * tz;
                        let x2cx = c2x * tx;
                        let lx = tx * s2x - cx * (-r2 - 1.0);
                        let ly = ty * s2y;
                        let vr = v.amount / (c2 * r2 + x2cx + 1.0);
                        let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                        let a = f64::from(rint) * pa;
                        let sina = crate::fast_sin::sin(a);
                        let cosa = crate::fast_sin::cos(a);
                        x += vr * (lx * cosa + ly * sina);
                        y += vr * (ly * cosa - lx * sina);
                        z += vr * (tz * s2z);
                    }
                    VariationKind::PostSplits {
                        x: split_x,
                        y: split_y,
                        lshear,
                        rshear,
                        ushear,
                        dshear,
                    } => {
                        let (tx, ty, tz) = (x, y, z);
                        if tx >= 0.0 {
                            x += v.amount * (tx + split_x);
                            y += v.amount * rshear;
                        } else {
                            x += v.amount * (tx - split_x);
                            y -= v.amount * lshear;
                        }
                        if ty >= 0.0 {
                            y += v.amount * (ty + split_y);
                            x += v.amount * ushear;
                        } else {
                            y += v.amount * (ty - split_y);
                            x -= v.amount * dshear;
                        }
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::PostBWRands(bw) => {
                        let (tx, ty, tz) = (x, y, z);
                        let [dx, dy] = bwrands_step(&bw, tx, ty, v.amount, rng);
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::PostVoron {
                        k,
                        step,
                        num,
                        xseed,
                        yseed,
                    } => {
                        let (tx, ty, tz) = (x, y, z);
                        let [dx, dy] = voron_step(k, step, num, xseed, yseed, tx, ty, v.amount);
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::PostNoopPreWave3DWf => {}
                    VariationKind::PostZScaleWf { ztranslate } => {
                        z = v.amount * z + ztranslate;
                    }
                    VariationKind::PostMobiusN(m) => {
                        let (tx, ty, tz) = (x, y, z);
                        let [dx, dy] = mobius_n_step(&m, tx, ty, v.amount, rng);
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += v.amount * tz;
                        }
                    }
                    VariationKind::NativePostCurl3D { cx, cy, cz } => {
                        let c_x = v.amount * cx;
                        let c_y = v.amount * cy;
                        let c_z = v.amount * cz;
                        let c2x = 2.0 * c_x;
                        let c2y = 2.0 * c_y;
                        let c2z = 2.0 * c_z;
                        let c_2 = c_x * c_x + c_y * c_y + c_z * c_z;
                        let r2 = x * x + y * y + z * z;
                        let r = 1.0 / (r2 * c_2 + c2x * x - c2y * y + c2z * z + 1.0);
                        x = r * (x + c_x * r2);
                        y = r * (y + c_y * r2);
                        z = r * (z + c_z * r2);
                    }
                    VariationKind::PostPointSymmetry {
                        centre: [cx, cy],
                        order,
                        colorshift,
                    } => {
                        let order = order.max(1);
                        let dx = (x - cx) * amount;
                        let dy = (y - cy) * amount;
                        let idx = ((rng.next() * order as f64) as usize).min(order - 1);
                        let [s, c] = slot_get(&variation_state.post_point_symmetry, index)
                            .map(|table| table[idx])
                            .unwrap_or([0.0, 1.0]);
                        x = cx + dx * c + dy * s;
                        y = cy + dy * c - dx * s;
                        color = (color + idx as f64 * colorshift) % 1.0;
                    }
                    VariationKind::PostSpherical => {
                        let scale = amount / (x * x + y * y + 1.0e-300);
                        x *= scale;
                        y *= scale;
                    }
                    VariationKind::PostCircleCrop {
                        center: [cx, cy],
                        radius,
                        scatter,
                        hide,
                    } => {
                        x -= cx;
                        y -= cy;
                        let escaped = crate::fast_sqrt::sqrt(x * x + y * y) > radius;
                        let scattered = radius + rng.next() * 0.5 * scatter;
                        self.hidden = escaped && hide;
                        [x, y] = if self.hidden {
                            [0.0, 0.0]
                        } else if escaped {
                            let angle = crate::fast_atan::atan2(y, x);
                            [
                                amount * scattered * crate::fast_sin::cos(angle) + cx,
                                amount * scattered * crate::fast_sin::sin(angle) + cy,
                            ]
                        } else {
                            [amount * x + cx, amount * y + cy]
                        };
                    }
                    VariationKind::PostPointCrop {
                        offset: [ox, oy, oz],
                        width: [wx, wy, wz],
                        hide,
                        restore,
                    } => {
                        let within = |d: f64, w: f64| d <= w && d >= -w;
                        let hit = if wx + wy + wz != 0.0 {
                            within(x - ox, wx)
                                || within(y - oy, wy)
                                || (z != 0.0 && within(z - oz, wz))
                        } else {
                            x == ox && y == oy && z == oz
                        };
                        if hide {
                            self.hidden = hit;
                        }
                        if hit {
                            if restore {
                                let prev = slot_get(&variation_state.point_crop_previous, index)
                                    .expect("initialized post_point_crop state");
                                [x, y, z, color] = *prev;
                            }
                        } else {
                            if restore {
                                let prev =
                                    slot_get_mut(&mut variation_state.point_crop_previous, index)
                                        .expect("initialized post_point_crop state");
                                *prev = [x, y, z, color];
                            }
                            if preserve_z {
                                z += amount * az;
                            }
                        }
                    }
                    VariationKind::PostZTranslateWf => {
                        z += amount;
                    }
                    VariationKind::PostRotateX => {
                        let sina = crate::fast_sin::sin(amount * std::f64::consts::PI * 0.5);
                        let cosa = crate::fast_sin::cos(amount * std::f64::consts::PI * 0.5);
                        let nz = cosa * z - sina * y;
                        y = sina * z + cosa * y;
                        z = nz;
                    }
                    VariationKind::PostRotateY => {
                        let sina = crate::fast_sin::sin(amount * std::f64::consts::PI * 0.5);
                        let cosa = crate::fast_sin::cos(amount * std::f64::consts::PI * 0.5);
                        let nx = cosa * x - sina * z;
                        z = sina * x + cosa * z;
                        x = nx;
                    }
                    VariationKind::PostFalloff2(f) => {
                        let ([dx, dy, dz], next_color) =
                            eval_falloff2(f, x, y, z, color, amount, rng);
                        x += dx;
                        y += dy;
                        z += dz;
                        color = next_color;
                    }
                    VariationKind::PostFalloff3(f) => {
                        let v_out = eval_falloff3(f, x, y, z, color, rng);
                        x = v_out[0] * amount;
                        y = v_out[1] * amount;
                        z = v_out[2] * amount;
                        color = (v_out[3] % 1.0).abs();
                    }
                    VariationKind::PostGrid3DWf(g) => {
                        let st = slot_get_mut(&mut variation_state.grid3d_wf, index);
                        match cluster_o4_p2::eval_grid3d_wf(g, st, [x, y, z], rng) {
                            Ok(([dx, dy, dz], next_color)) => {
                                x += dx;
                                y += dy;
                                z += dz;
                                if let Some(c) = next_color {
                                    color = c;
                                }
                            }
                            Err(err) => {
                                variation_state.abort_error = Some(err);
                                return;
                            }
                        }
                    }
                    VariationKind::PostTrig(pt) => {
                        let m_2_pi = 2.0 / std::f64::consts::PI;
                        let mut xx = 0.0;
                        let mut yy = 0.0;
                        let mut xr = x;
                        let mut yr = y;
                        if pt.reciprocalpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.recip();
                            zc.scale(amount);
                            xr = pt.reciprocalpow * zc.re;
                            yr = pt.reciprocalpow * zc.im;
                        }
                        if pt.log_dividepow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            let mut z2 = JavaComplex::new(xr, yr);
                            z2.dec();
                            zc.inc();
                            zc.div(z2);
                            zc.log();
                            zc.scale(amount * m_2_pi);
                            xr = pt.log_dividepow * zc.re;
                            yr = pt.log_dividepow * zc.im;
                        }
                        if pt.sqrtpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.sqrt();
                            zc.scale(amount);
                            if rng.next() < 0.5 {
                                xr = pt.sqrtpow * zc.re;
                                yr = pt.sqrtpow * zc.im;
                            } else {
                                xr = pt.sqrtpow * -zc.re;
                                yr = pt.sqrtpow * -zc.im;
                            }
                        }
                        if pt.exppow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.exp();
                            zc.scale(amount);
                            xr = pt.exppow * zc.re;
                            yr = pt.exppow * zc.im;
                        }
                        if pt.logpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.log();
                            zc.scale(amount);
                            xr = pt.logpow * zc.re;
                            yr = pt.logpow * zc.im;
                        }
                        if pt.asinhpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.asinh();
                            zc.scale(amount * m_2_pi);
                            xx += pt.asinhpow * zc.re;
                            yy += pt.asinhpow * zc.im;
                        }
                        if pt.acoshpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.acosh();
                            zc.scale(amount * m_2_pi);
                            if rng.next() < 0.5 {
                                xx += pt.acoshpow * zc.re;
                                yy += pt.acoshpow * zc.im;
                            } else {
                                xx += pt.acoshpow * -zc.re;
                                yy += pt.acoshpow * -zc.im;
                            }
                        }
                        if pt.atanhpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.atanh();
                            zc.scale(amount * m_2_pi);
                            xx += pt.atanhpow * zc.re;
                            yy += pt.atanhpow * zc.im;
                        }
                        if pt.asinpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.asin();
                            zc.scale(amount * m_2_pi);
                            xx += pt.asinpow * zc.re;
                            yy += pt.asinpow * zc.im;
                        }
                        if pt.acospow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.acos();
                            zc.scale(amount * m_2_pi);
                            xx += pt.acospow * zc.re;
                            yy += pt.acospow * zc.im;
                        }
                        if pt.atanpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.atan();
                            zc.scale(amount * m_2_pi);
                            xx += pt.atanpow * zc.re;
                            yy += pt.atanpow * zc.im;
                        }
                        if pt.sinpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.sin();
                            zc.scale(amount);
                            xx += pt.sinpow * zc.re;
                            yy += pt.sinpow * zc.im;
                        }
                        if pt.cospow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.cos();
                            zc.scale(amount);
                            xx += pt.cospow * zc.re;
                            yy += pt.cospow * zc.im;
                        }
                        if pt.tanpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            let mut z2 = JavaComplex::new(xr, yr);
                            zc.sin();
                            z2.cos();
                            zc.div(z2);
                            zc.scale(amount);
                            xx += pt.tanpow * zc.re;
                            yy += pt.tanpow * zc.im;
                        }
                        if pt.sinhpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.sinh();
                            zc.scale(amount);
                            xx += pt.sinhpow * zc.re;
                            yy += pt.sinhpow * zc.im;
                        }
                        if pt.coshpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            zc.cosh();
                            zc.scale(amount);
                            xx += pt.coshpow * zc.re;
                            yy += pt.coshpow * zc.im;
                        }
                        if pt.tanhpow != 0.0 {
                            let mut zc = JavaComplex::new(xr, yr);
                            let mut z2 = JavaComplex::new(xr, yr);
                            zc.sinh();
                            z2.cosh();
                            zc.div(z2);
                            zc.scale(amount);
                            xx += pt.tanhpow * zc.re;
                            yy += pt.tanhpow * zc.im;
                        }
                        if pt.asinhpow
                            + pt.acoshpow
                            + pt.atanhpow
                            + pt.sinpow
                            + pt.cospow
                            + pt.tanpow
                            + pt.sinhpow
                            + pt.coshpow
                            + pt.tanhpow
                            + pt.asinpow
                            + pt.acospow
                            + pt.atanpow
                            == 0.0
                        {
                            x = xr;
                            y = yr;
                        } else {
                            x = xx;
                            y = yy;
                        }
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                    VariationKind::PostAuger {
                        freq,
                        weight,
                        sym,
                        scale,
                    } => {
                        let (px, py, pz) = (x, y, z);
                        let s = crate::fast_sin::sin(freq * px);
                        let t = crate::fast_sin::sin(freq * py);
                        let dy = py + weight * (scale * s * 0.5 + py.abs() * s);
                        let dx = px + weight * (scale * t * 0.5 + px.abs() * t);
                        x += v.amount * (px + sym * (dx - px));
                        y += v.amount * dy;
                        if preserve_z {
                            z += v.amount * pz;
                        }
                    }
                    VariationKind::PostHeat(p) => {
                        [x, y, z] = cluster_o3_p3::post_heat([x, y, z], p, amount);
                    }
                    VariationKind::PostColorScaleWf(p) => {
                        [x, y, z] =
                            cluster_v2_p3::post_colorscale_wf([x, y, z], color, p, amount, rng);
                    }
                    VariationKind::PostSpinZ => {
                        [x, y] = cluster_v2_p3::spin_z([x, y], v.amount);
                    }
                    VariationKind::PostJulia3Dq { power, divisor } => {
                        [x, y, z] =
                            cluster_v2_p3::post_julia3dq([x, y, z], power, divisor, amount, rng);
                    }
                    VariationKind::PostMandelbox3dCrop(p) => {
                        let mut out = [x, y, z];
                        cluster_v2_p3::post_mandelbox3d_crop(&mut out, &mut self.hidden, p, amount);
                        [x, y, z] = out;
                    }
                    VariationKind::PostMobiq(m) => {
                        let [dx, dy, dz] = Self::mobiq_step(&m, [x, y, z], v.amount);
                        x += dx;
                        y += dy;
                        z += dz;
                    }
                    VariationKind::PostMobius3DWithInverse(m) => {
                        let [dx, dy, dz] =
                            Self::mobius3d_with_inverse_step(&m, [x, y, z], v.amount, rng);
                        x += dx;
                        y += dy;
                        z += dz;
                    }
                    VariationKind::PostBWraps2(p) => {
                        [x, y] = cluster_v3_p3::post_bwraps2([x, y], p, amount);
                    }
                    VariationKind::PostDczTransl {
                        x0,
                        x1_m_x0,
                        factor,
                        overwrite,
                        clamp,
                    } => {
                        let mut zf = factor * (affine_color - x0) / x1_m_x0;
                        if clamp {
                            zf = zf.clamp(0.0, 1.0);
                        }
                        x *= amount;
                        y *= amount;
                        if overwrite {
                            z = amount * zf;
                        } else {
                            z = amount * z * zf;
                        }
                    }
                    VariationKind::PostAsurfCrop(p) => {
                        let ([nx, ny, nz], nc) =
                            cluster_v4_p1_b2::post_asurf_crop([x, y, z], color, &p, amount);
                        x = nx;
                        y = ny;
                        z = nz;
                        color = nc;
                    }
                    VariationKind::PostCropPolygon {
                        kind,
                        radius,
                        invert,
                    } => {
                        let ([nx, ny], hidden) = cluster_v4_p1_b2::post_crop_polygon(
                            [x, y],
                            kind,
                            radius,
                            invert,
                            amount,
                        );
                        self.hidden = hidden;
                        x = nx;
                        y = ny;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                    VariationKind::PostDcPerlin(p) => {
                        // EnforcedPostVariationTransformationStep passes a copy of pVarTP with
                        // weightMapValue == 0, so weighting-field amount modulation does not apply.
                        let ([dx, dy], col) = cluster_v2_p3::dc_perlin([x, y], p, v.amount, rng);
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += v.amount * z;
                        }
                        color = col;
                    }
                    VariationKind::PrePostAffine(p) => {
                        [x, y, z] = cluster_v2_p3::prepost_affine_post([x, y, z], p, amount);
                    }
                    VariationKind::PostAxisSymmetryWf(p) => {
                        let mut out = [x, y, z];
                        cluster_v2_p3::post_axis_symmetry_wf(
                            &mut out, &mut color, p, v.amount, amount, rng,
                        );
                        [x, y, z] = out;
                    }
                    VariationKind::PostAffine3D(ref affine) => {
                        [x, y, z] = affine3d([x, y, z], affine, amount);
                    }
                    VariationKind::PostMirror {
                        axis,
                        shift,
                        scale: [sx, sy],
                        color_shift,
                    } if amount.abs() > 1e-8 => {
                        if axis[0] && rng.next() < 0.5 {
                            x = sx * (-x - shift[0]);
                            y *= sy;
                            color = (color + color_shift[0]) % 1.0;
                        }
                        if axis[1] && rng.next() < 0.5 {
                            x *= sx;
                            y = sy * (-y - shift[1]);
                            color = (color + color_shift[1]) % 1.0;
                        }
                        if axis[2] && rng.next() < 0.5 {
                            z = -z - shift[2];
                            color = (color + color_shift[2]) % 1.0;
                        }
                    }
                    _ => {}
                }
                if let VariationKind::Crop {
                    post: true,
                    bounds,
                    scatter,
                    zero,
                } = v.kind
                {
                    let (xy, hidden) = crop([x, y], bounds, scatter, zero, amount, rng);
                    [x, y] = xy;
                    self.hidden = hidden;
                }
            }
        }
        [self.x, self.y, self.z] = variation_state.post.apply([x, y, z], t.post.each_ref());
        self.color = color;
        if let Some((field, value)) = wfield {
            if field.jitter_intensity.abs() > 1e-8 {
                let scale = field.jitter_intensity * 0.1;
                self.x += field.sample([self.x, self.y, self.z]) * scale;
                self.y += field.sample([self.y, self.x, self.z]) * scale;
                self.z += field.sample([self.z, self.x, self.y]) * scale;
            }
            if field.color_intensity.abs() > 1e-8 {
                self.color *= 1.0 + value * (field.color_intensity * 0.1);
            }
        }
        // The current scene parser only admits default material and speed.
        self.material *= 0.5;
        for (dst, &[m1, m2]) in self.color_mods.iter_mut().zip(&t.color_mods) {
            *dst = *dst * m1 + m2;
        }
        if let Some(rgb) = direct_rgb {
            self.direct_rgb = Some(rgb);
            self.rgb_color = true;
            self.palette_color = None;
            self.direct_palette_index = None;
        } else {
            self.rgb_color = false;
            match t.color_type {
                ColorType::Diffusion | ColorType::Cyclic => {
                    self.direct_rgb = None;
                    self.palette_color = Some(self.color);
                    self.direct_palette_index = None;
                }
                ColorType::Distance => {
                    let dx = old_pos[0] - self.x;
                    let dy = old_pos[1] - self.y;
                    let dz = old_pos[2] - self.z;
                    let distance = crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz);
                    let dist_mult = t.symmetry + 1.0;
                    let idx = (((t.color + distance * dist_mult) * 254.0 + 0.5) as i32) % 256;
                    if !(0..256).contains(&idx) {
                        variation_state.abort_error = Some("distance color index out of range");
                        return;
                    }
                    self.direct_rgb = None;
                    self.direct_palette_index = Some(idx as usize);
                    self.palette_color = None;
                }
                ColorType::None => {}
            }
        }
    }

    fn mobiq_step(m: &crate::scene::Mobiq, [t2, x2, y2]: [f64; 3], amount: f64) -> [f64; 3] {
        let [t1, x1, y1, z1] = m.a;
        let [t3, x3, y3, z3] = m.b;
        let [t4, x4, y4, z4] = m.c;
        let [t5, x5, y5, z5] = m.d;
        let nt = t1 * t2 - x1 * x2 - y1 * y2 + t3;
        let nx = t1 * x2 + x1 * t2 - z1 * y2 + x3;
        let ny = t1 * y2 + y1 * t2 + z1 * x2 + y3;
        let nz = z1 * t2 + x1 * y2 - y1 * x2 + z3;
        let dt = t4 * t2 - x4 * x2 - y4 * y2 + t5;
        let dx = t4 * x2 + x4 * t2 - z4 * y2 + x5;
        let dy = t4 * y2 + y4 * t2 + z4 * x2 + y5;
        let dz = z4 * t2 + x4 * y2 - y4 * x2 + z5;
        let ni = amount / (dt * dt + dx * dx + dy * dy + dz * dz);
        [
            (nt * dt + nx * dx + ny * dy + nz * dz) * ni,
            (nx * dt - nt * dx - ny * dz + nz * dy) * ni,
            (ny * dt - nt * dy - nz * dx + nx * dz) * ni,
        ]
    }

    fn mobius3d_with_inverse_step(
        m: &crate::scene::Mobius3DWithInverse,
        [ax, ay, az]: [f64; 3],
        amount: f64,
        rng: &mut Marsaglia,
    ) -> [f64; 3] {
        let mat = if rng.next() < 0.5 {
            m.mobius
        } else {
            let neg1 = [-1.0, 0.0, 0.0, 0.0];
            [
                m.mobius[3],
                crate::scene::quat_mul(m.mobius[1], neg1),
                crate::scene::quat_mul(m.mobius[2], neg1),
                m.mobius[0],
            ]
        };
        let zin = [ax, ay, az, 0.0];
        let num = crate::scene::quat_add(crate::scene::quat_mul(zin, mat[0]), mat[1]);
        let den = crate::scene::quat_add(crate::scene::quat_mul(zin, mat[2]), mat[3]);
        let zout = crate::scene::quat_div1(num, den);
        [amount * zout[0], amount * zout[1], amount * zout[2]]
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn apply_normal_variation(
        &mut self,
        var_index: usize,
        variation: &crate::scene::Variation,
        mut amount: f64,
        t: &Transform,
        rng: &mut Marsaglia,
        variation_state: &mut VariationState,
        preserve_z: bool,
        cancelled: &impl Fn() -> bool,
        wfield: Option<(&crate::weighting_field::WeightingField, f64)>,
        in_pt: &mut [f64; 3],
        affine_color: f64,
        out_x: &mut f64,
        out_y: &mut f64,
        out_z: &mut f64,
        out_color: &mut f64,
        direct_rgb: &mut Option<[f64; 3]>,
    ) {
        let [_, _, d, e, tx, ty] = t.affine;
        let [mut ax, mut ay, mut az] = *in_pt;
        let mut x = *out_x;
        let mut y = *out_y;
        let mut z = *out_z;
        let mut color = *out_color;
        'var_step: {
            match variation.kind {
                VariationKind::PreBlur
                | VariationKind::PreBlur3D
                | VariationKind::PreWave3DWf { .. }
                | VariationKind::PreWaves22(_)
                | VariationKind::PreCurl { .. }
                | VariationKind::PreSphericalEnforced
                | VariationKind::PreMobiq(_)
                | VariationKind::PostMobiq(_)
                | VariationKind::PreMobius3DWithInverse(_)
                | VariationKind::PostMobius3DWithInverse(_)
                | VariationKind::PreRotateX
                | VariationKind::PreRotateY
                | VariationKind::PreDisc3D { .. }
                | VariationKind::PostBWraps2(_)
                | VariationKind::PostDczTransl { .. }
                | VariationKind::PreStabilize { .. }
                | VariationKind::PostAsurfCrop(_)
                | VariationKind::PostCropPolygon { .. }
                | VariationKind::PreSubFlameWf { .. }
                | VariationKind::PreSpherical
                | VariationKind::PreZScale
                | VariationKind::PreZTranslate
                | VariationKind::PreCircleCrop { .. }
                | VariationKind::PreAuger { .. }
                | VariationKind::PreRecip(_)
                | VariationKind::PreBWraps2 { .. }
                | VariationKind::PreFalloff3(_)
                | VariationKind::PreBoarders2 { .. }
                | VariationKind::PreMirror { .. }
                | VariationKind::PreSpinZ
                | VariationKind::PreSinusoidal3D
                | VariationKind::PrePostAffine(_)
                | VariationKind::PostDcPerlin(_)
                | VariationKind::PostAxisSymmetryWf(_)
                | VariationKind::PostAffine3D(_)
                | VariationKind::PostColorScaleWf(_)
                | VariationKind::PostSpinZ
                | VariationKind::PostJulia3Dq { .. }
                | VariationKind::PostMandelbox3dCrop(_)
                | VariationKind::PostFalloff2(_)
                | VariationKind::PostFalloff3(_)
                | VariationKind::PostGrid3DWf(_)
                | VariationKind::PostAuger { .. }
                | VariationKind::Crop { .. }
                | VariationKind::Flatten
                | VariationKind::PrePostCirclize { .. }
                | VariationKind::PrePostMobius { .. }
                | VariationKind::PostSmartCrop(_)
                | VariationKind::PostRBlur { .. }
                | VariationKind::PostCurl { .. }
                | VariationKind::PostLogTile2 { .. }
                | VariationKind::PostTrig(_)
                | VariationKind::PostZTranslateWf
                | VariationKind::PostRotateX
                | VariationKind::PostRotateY
                | VariationKind::PostPointCrop { .. }
                | VariationKind::PostCircleCrop { .. }
                | VariationKind::PostMirror { .. }
                | VariationKind::PostHeat(_)
                | VariationKind::PostSpherical
                | VariationKind::PostInflateZ
                | VariationKind::PostCurl3D { .. }
                | VariationKind::NativePostCurl3D { .. }
                | VariationKind::PostWaves2B(_)
                | VariationKind::PostWaves23D { .. }
                | VariationKind::PostWaves2 { .. }
                | VariationKind::PostMobius { .. }
                | VariationKind::PostLinear3D
                | VariationKind::PostBlob3D { .. }
                | VariationKind::PostHypertile3D2 { .. }
                | VariationKind::PostSplits { .. }
                | VariationKind::PostBWRands(_)
                | VariationKind::PostVoron { .. }
                | VariationKind::PostNoopPreWave3DWf
                | VariationKind::PostZScaleWf { .. }
                | VariationKind::PostMobiusN(_)
                | VariationKind::PostPointSymmetry { .. } => break 'var_step,
                VariationKind::StrangeAttractor => {
                    let [u, v, w] = t
                        .attractor
                        .as_ref()
                        .expect("validated attractor")
                        .sample(rng);
                    x += amount * u;
                    y += amount * v;
                    z += amount * w;
                }
                VariationKind::Inversion(inv) => {
                    use crate::fast_sin::{cos, sin};
                    use crate::formula::fast_math_pow as pow;
                    let curve_point = |tin: f64| -> (f64, f64, f64) {
                        let [a, b, c, d, e, f] = inv.shape;
                        let t = tin - inv.rotation;
                        let r = match inv.shape_id {
                            0 => inv.scale,
                            1 => {
                                let bc = b * cos(t);
                                let as_ = a * sin(t);
                                ((a * b) / crate::fast_sqrt::sqrt(bc * bc + as_ * as_)) * inv.scale
                            }
                            2 => {
                                let ct = cos(t);
                                let st = sin(t);
                                let r2 = (a * a * b * b) / ((b * b * ct * ct) - (a * a * st * st));
                                crate::fast_sqrt::sqrt(r2) * inv.scale
                            }
                            3 => {
                                let theta = ((tin - inv.rotation) % std::f64::consts::TAU).abs();
                                let n = a.floor();
                                (cos(std::f64::consts::PI / n)
                                    / cos(theta % (std::f64::consts::TAU / n)
                                        - std::f64::consts::PI / n))
                                    * inv.scale
                            }
                            4 => (cos((a / b) * ((tin + 0.0) - inv.rotation)) + c) * inv.scale,
                            6 => {
                                let phase = c * t / 4.0;
                                pow(
                                    pow((cos(phase) / a).abs(), e) + pow((sin(phase) / b).abs(), f),
                                    -1.0 / d,
                                ) * inv.scale
                            }
                            _ => {
                                ((a * b)
                                    / pow(
                                        pow((a * sin(t)).abs(), c) + pow((b * cos(t)).abs(), c),
                                        1.0 / c,
                                    ))
                                    * inv.scale
                            }
                        };
                        (r, r * cos(tin), r * sin(tin))
                    };

                    if inv.draw_shape > 0.0 && rng.next() < inv.draw_shape {
                        let theta = rng.next() * std::f64::consts::TAU;
                        let (_, cx, cy) = curve_point(theta);
                        x += cx;
                        y += cy;
                        if inv.shape_thickness != 0.0 {
                            x += 0.01 * (rng.next() - 0.5) * inv.shape_thickness;
                            y += 0.01 * (rng.next() - 0.5) * inv.shape_thickness;
                        }
                        break 'var_step;
                    }
                    if inv.passthrough > 0.0 && rng.next() < inv.passthrough {
                        x += ax;
                        y += ay;
                        break 'var_step;
                    }

                    let angle = crate::fast_atan::atan2(ay, ax);
                    let rin = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let (raw_rcurve, raw_xcurve, raw_ycurve) = curve_point(angle);
                    let (rcurve, xcurve, ycurve) = if inv.shape_id == 4 {
                        let abs_r = raw_rcurve.abs();
                        if abs_r > -0.0001 {
                            (abs_r, raw_xcurve, raw_ycurve)
                        } else {
                            (-0.0001, 0.0, 0.0)
                        }
                    } else {
                        (raw_rcurve, raw_xcurve, raw_ycurve)
                    };
                    let mut do_inversion = match inv.imode {
                        1 => rin > rcurve,
                        2 => rin < rcurve,
                        _ => true,
                    };
                    if do_inversion && inv.ring_mode != 0 && inv.ring_scale != 1.0 {
                        if inv.ring_mode == 1 {
                            do_inversion = rin >= inv.ring_rmin && rin <= inv.ring_rmax;
                        } else if inv.ring_mode == 2 {
                            do_inversion = rin <= inv.ring_rmin || rin >= inv.ring_rmax;
                        }
                    }
                    if do_inversion {
                        let num_scale = if inv.pnorm_shape == 2.0 && inv.pnorm_smod == 1.0 {
                            rcurve * rcurve
                        } else {
                            pow(
                                pow(xcurve.abs(), inv.pnorm_shape)
                                    + pow(ycurve.abs(), inv.pnorm_shape),
                                2.0 / (inv.pnorm_shape * inv.pnorm_smod),
                            )
                        };
                        let denom_scale = if inv.pnorm_point == 2.0 && inv.pnorm_pmod == 1.0 {
                            ax * ax + ay * ay
                        } else {
                            pow(
                                pow(ax.abs(), inv.pnorm_point) + pow(ay.abs(), inv.pnorm_point),
                                2.0 / (inv.pnorm_point * inv.pnorm_pmod),
                            )
                        };
                        let ratio = num_scale / denom_scale;
                        x += amount * (ratio * ax);
                        y += amount * (ratio * ay);
                        if preserve_z {
                            z += amount * az;
                        }
                        self.hidden = false;
                        if inv.color_measure != 0 {
                            let mut val = match inv.color_measure {
                                1 => {
                                    let xd = x - xcurve;
                                    let yd = y - ycurve;
                                    crate::fast_sqrt::sqrt(xd * xd + yd * yd)
                                }
                                2 => {
                                    let xd = ax - xcurve;
                                    let yd = ay - ycurve;
                                    crate::fast_sqrt::sqrt(xd * xd + yd * yd)
                                }
                                3 => {
                                    let xd = x - ax;
                                    let yd = y - ay;
                                    crate::fast_sqrt::sqrt(xd * xd + yd * yd)
                                }
                                _ => {
                                    let r_shape_inv = crate::fast_sqrt::sqrt(x * x + y * y);
                                    let cscale = (inv.scale * inv.scale) / (ax * ax + ay * ay);
                                    let cx = cscale * ax * amount;
                                    let cy = cscale * ay * amount;
                                    let r_circle_inv = crate::fast_sqrt::sqrt(cx * cx + cy * cy);
                                    r_shape_inv / r_circle_inv
                                }
                            };
                            let (low_v, high_v) = if inv.color_low_thresh > inv.color_high_thresh {
                                (inv.color_high_thresh, inv.color_low_thresh)
                            } else {
                                (inv.color_low_thresh, inv.color_high_thresh)
                            };
                            let base_color = if inv.color_gradient == 2 {
                                if val < low_v {
                                    val = high_v - ((low_v - val) % (high_v - low_v));
                                } else if val > high_v {
                                    val = low_v + ((val - low_v) % (high_v - low_v));
                                }
                                ((val - low_v) / (high_v - low_v)) * 255.0
                            } else if val < low_v {
                                0.0
                            } else if val >= high_v {
                                255.0
                            } else {
                                ((val - low_v) / (high_v - low_v)) * 255.0
                            };
                            color = (base_color / 255.0).clamp(0.0, 1.0);
                        }
                    } else {
                        x += ax;
                        y += ay;
                        if preserve_z {
                            z += az;
                        }
                        self.hidden = inv.hide_uninverted;
                    }
                }
                VariationKind::Scry | VariationKind::Scry2 { .. } => {
                    let (radius, squared) = if let VariationKind::Scry2 {
                        sides,
                        star,
                        circle,
                    } = variation.kind
                    {
                        let radius = scry2_radius(ax, ay, sides, star, circle);
                        let squared = if sides > 2 {
                            radius * radius
                        } else {
                            radius.abs() * radius
                        };
                        (radius, squared)
                    } else {
                        let squared = ax * ax + ay * ay;
                        (crate::fast_sqrt::sqrt(squared), squared)
                    };
                    let denominator = radius * (squared + 1.0 / amount);
                    if denominator == 0.0 {
                        break 'var_step;
                    }
                    let r = 1.0 / denominator;
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Line { delta, phi } => {
                    use crate::fast_sin::{cos, sin};
                    let azimuth = delta * std::f64::consts::PI;
                    let elevation = phi * std::f64::consts::PI;
                    let ux = cos(azimuth) * cos(elevation);
                    let uy = sin(azimuth) * cos(elevation);
                    let uz = sin(elevation);
                    let norm = crate::fast_sqrt::sqrt(ux * ux + uy * uy + uz * uz);
                    let draw = rng.next() * amount;
                    x += (ux / norm) * draw;
                    y += (uy / norm) * draw;
                    z += (uz / norm) * draw;
                }
                VariationKind::Linear3D => {
                    x += amount * ax;
                    y += amount * ay;
                    z += amount * az;
                }
                VariationKind::Auger {
                    freq,
                    weight,
                    sym,
                    scale,
                } => {
                    let s = crate::fast_sin::sin(freq * ax);
                    let t = crate::fast_sin::sin(freq * ay);
                    let dy = ay + weight * (scale * s * 0.5 + ay.abs() * s);
                    let dx = ax + weight * (scale * t * 0.5 + ax.abs() * t);
                    x += amount * (ax + sym * (dx - ax));
                    y += amount * dy;
                }
                VariationKind::LazyTravis {
                    spin_in,
                    spin_out,
                    space,
                } => {
                    let ax_abs = ax.abs();
                    let ay_abs = ay.abs();
                    if ax_abs > amount || ay_abs > amount {
                        let (s, p_raw) = if ax_abs > ay_abs {
                            let s = ax_abs;
                            let p = if ax > 0.0 {
                                s + ay + s * spin_out
                            } else {
                                5.0 * s - ay + s * spin_out
                            };
                            (s, p)
                        } else {
                            let s = ay_abs;
                            let p = if ay > 0.0 {
                                3.0 * s - ax + s * spin_out
                            } else {
                                7.0 * s + ax + s * spin_out
                            };
                            (s, p)
                        };
                        let p = p_raw % (s * 8.0);
                        let (x2, y2) = if p <= 2.0 * s {
                            let mut y2 = -(1.0 * s - p);
                            y2 += y2 / s * space;
                            (s + space, y2)
                        } else if p <= 4.0 * s {
                            let mut x2 = 3.0 * s - p;
                            x2 += x2 / s * space;
                            (x2, s + space)
                        } else if p <= 6.0 * s {
                            let mut y2 = 5.0 * s - p;
                            y2 += y2 / s * space;
                            (-(s + space), y2)
                        } else {
                            let mut x2 = -(7.0 * s - p);
                            x2 += x2 / s * space;
                            (x2, -(s + space))
                        };
                        x += amount * x2;
                        y += amount * y2;
                    } else {
                        let (s, p_raw) = if ax_abs > ay_abs {
                            let s = ax_abs;
                            let p = if ax > 0.0 {
                                s + ay + s * spin_in
                            } else {
                                5.0 * s - ay + s * spin_in
                            };
                            (s, p)
                        } else {
                            let s = ay_abs;
                            let p = if ay > 0.0 {
                                3.0 * s - ax + s * spin_in
                            } else {
                                7.0 * s + ax + s * spin_in
                            };
                            (s, p)
                        };
                        let p = p_raw % (s * 8.0);
                        if p <= 2.0 * s {
                            x += amount * s;
                            y -= amount * (s - p);
                        } else if p <= 4.0 * s {
                            x += amount * (3.0 * s - p);
                            y += amount * s;
                        } else if p <= 6.0 * s {
                            x -= amount * s;
                            y += amount * (5.0 * s - p);
                        } else {
                            x -= amount * (7.0 * s - p);
                            y -= amount * s;
                        }
                    }
                }
                VariationKind::Polar => {
                    #[allow(clippy::approx_constant)]
                    const R_PI: f64 = 0.31830989;
                    let ny = crate::fast_sqrt::sqrt(ax * ax + ay * ay) - 1.0;
                    x += amount * (crate::fast_atan::atan2(ax, ay) * R_PI);
                    y += amount * ny;
                }
                VariationKind::Acosech => {
                    let mut zc = JavaComplex::new(ax, ay);
                    zc.acosech();
                    zc.flip();
                    zc.scale(amount * (2.0 / std::f64::consts::PI));
                    if rng.next() < 0.5 {
                        y += zc.im;
                        x += zc.re;
                    } else {
                        y += -zc.im;
                        x += -zc.re;
                    }
                }
                VariationKind::Arch => {
                    let ang = rng.next() * amount * std::f64::consts::PI;
                    let sinr = crate::fast_sin::sin(ang);
                    let cosr = crate::fast_sin::cos(ang);
                    if cosr != 0.0 {
                        x += amount * sinr;
                        y += amount * (sinr * sinr) / cosr;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Circlize { hole } => {
                    let var4_pi = amount / std::f64::consts::FRAC_PI_4;
                    let absx = ax.abs();
                    let absy = ay.abs();
                    let (perimeter, side) = if absx >= absy {
                        let p = if ax >= absy {
                            absx + ay
                        } else {
                            5.0 * absx - ay
                        };
                        (p, absx)
                    } else {
                        let p = if ay >= absx {
                            3.0 * absy - ax
                        } else {
                            7.0 * absy + ax
                        };
                        (p, absy)
                    };
                    let r = var4_pi * side + hole;
                    let a = std::f64::consts::FRAC_PI_4 * perimeter / side
                        - std::f64::consts::FRAC_PI_4;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    x += r * cosa;
                    y += r * sina;
                }
                VariationKind::Truchet(tr) => {
                    use crate::formula::fast_math_pow as pow;
                    let fast_round = |val: f64| ((val + 0.5).floor() as i64) as f64;
                    let limit01 = |val: f64| val.clamp(0.0, 1.0);
                    let n = tr.exponent;
                    let onen = 1.0 / tr.exponent;
                    let mut seed = tr.seed.abs();
                    let seed2 = crate::fast_sqrt::sqrt(seed + (seed / 2.0) + 1.0e-300)
                        / ((seed * 0.5) + 1.0e-300)
                        * 0.25;
                    let r_rot = -tr.rotation;
                    let rmax = 0.5 * (pow(2.0, 1.0 / n) - 1.0) * tr.arc_width;
                    let scale =
                        (crate::fast_sin::cos(r_rot) - crate::fast_sin::sin(r_rot)) / amount;
                    let mut tx = ax * scale;
                    let mut ty = ay * scale;
                    let intx = fast_round(tx) as i32;
                    let inty = fast_round(ty) as i32;
                    let rx = tx - f64::from(intx);
                    tx = if rx < 0.0 { 1.0 + rx } else { rx };
                    let ry = ty - f64::from(inty);
                    ty = if ry < 0.0 { 1.0 + ry } else { ry };
                    let tiletype = if seed == 0.0 {
                        0.0
                    } else if seed == 1.0 {
                        1.0
                    } else {
                        let modbase = 65535.0;
                        let multiplier = 32747.0;
                        let offset = 12345.0;
                        let mut randint;
                        if tr.extended == 0 {
                            let xrand = fast_round(ax) * seed2;
                            let yrand = fast_round(ay) * seed2;
                            let niter = xrand + yrand + xrand * yrand;
                            randint = (niter + seed) * seed2 / 2.0;
                            randint = (randint * multiplier + offset) % modbase;
                        } else {
                            seed = seed.floor();
                            let xrand = fast_round(ax) as i32;
                            let yrand = fast_round(ay) as i32;
                            let mut niter = f64::from(
                                xrand
                                    .wrapping_add(yrand)
                                    .wrapping_add(xrand.wrapping_mul(yrand)),
                            )
                            .abs();
                            if niter > 1000.0 {
                                niter = 1000.0;
                            }
                            randint = seed + niter;
                            let mut randiter = 0_i32;
                            while f64::from(randiter) < niter {
                                randiter += 1;
                                randint = (randint * multiplier + offset) % modbase;
                            }
                        }
                        randint % 2.0
                    };
                    let (r0, r1) = if tr.extended == 0 {
                        if tiletype < 1.0 {
                            (
                                pow(pow(tx.abs(), n) + pow(ty.abs(), n), onen),
                                pow(pow((tx - 1.0).abs(), n) + pow((ty - 1.0).abs(), n), onen),
                            )
                        } else {
                            (
                                pow(pow((tx - 1.0).abs(), n) + pow(ty.abs(), n), onen),
                                pow(pow(tx.abs(), n) + pow((ty - 1.0).abs(), n), onen),
                            )
                        }
                    } else if tiletype == 1.0 {
                        (
                            pow(pow(tx.abs(), n) + pow(ty.abs(), n), onen),
                            pow(pow((tx - 1.0).abs(), n) + pow((ty - 1.0).abs(), n), onen),
                        )
                    } else {
                        (
                            pow(pow((tx - 1.0).abs(), n) + pow(ty.abs(), n), onen),
                            pow(pow(tx.abs(), n) + pow((ty - 1.0).abs(), n), onen),
                        )
                    };
                    if (r0 - 0.5).abs() / rmax < 1.0 {
                        if tr.direct_color == 1 {
                            color = limit01(r0);
                        }
                        x += tr.size * (tx + ax.floor());
                        y += tr.size * (ty + ay.floor());
                    }
                    if (r1 - 0.5).abs() / rmax < 1.0 {
                        if tr.direct_color == 1 {
                            color = limit01(1.0 - r1);
                        }
                        x += tr.size * (tx + ax.floor());
                        y += tr.size * (ty + ay.floor());
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Kaleidoscope {
                    pull,
                    rotate,
                    line_up,
                    x: kx,
                    y: ky,
                } => {
                    let c45 = crate::fast_sin::cos(45.0);
                    let s45 = crate::fast_sin::sin(45.0);
                    x += ((rotate * ax) * c45 - ay * s45 + line_up) + kx;
                    if ay > 0.0 {
                        y += ((rotate * ay) * c45 + ax * s45 + pull + line_up) + ky;
                    } else {
                        y += (rotate * ay) * c45 + ax * s45 - pull - line_up;
                    }
                }
                VariationKind::Cos => {
                    let cossin = crate::fast_sin::sin(ax);
                    let coscos = crate::fast_sin::cos(ax);
                    let cossinh = crate::fast_ejulia::sinh(ay);
                    let coscosh = crate::fast_ejulia::cosh(ay);
                    x += amount * coscos * coscosh;
                    y -= amount * cossin * cossinh;
                }
                VariationKind::Squish { power, inv_power } => {
                    let absx = ax.abs();
                    let absy = ay.abs();
                    let (s, mut p) = if absx > absy {
                        let p = if ax > 0.0 { ay } else { 4.0 * absx - ay };
                        (absx, p)
                    } else {
                        let p = if ay > 0.0 {
                            2.0 * absy - ax
                        } else {
                            6.0 * absy + ax
                        };
                        (absy, p)
                    };
                    p = inv_power * (p + 8.0 * s * (f64::from(power) * rng.next()).floor());
                    if p <= 1.0 * s {
                        x += amount * s;
                        y += amount * p;
                    } else if p <= 3.0 * s {
                        x += amount * (2.0 * s - p);
                        y += amount * s;
                    } else if p <= 5.0 * s {
                        x -= amount * s;
                        y += amount * (4.0 * s - p);
                    } else if p <= 7.0 * s {
                        x -= amount * (6.0 * s - p);
                        y -= amount * s;
                    } else {
                        x += amount * s;
                        y -= amount * (8.0 * s - p);
                    }
                }
                VariationKind::Unpolar => {
                    let vvar_2 = (variation.amount / std::f64::consts::PI) * 0.5;
                    let r = crate::fast_ejulia::exp(ay);
                    let s = crate::fast_sin::sin(ax);
                    let c = crate::fast_sin::cos(ax);
                    y += vvar_2 * r * c;
                    x += vvar_2 * r * s;
                }
                VariationKind::Julia => {
                    let a = crate::fast_atan::atan2(ax, ay) * 0.5
                        + std::f64::consts::PI * f64::from((2.0 * rng.next()) as i32);
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    let r =
                        amount * crate::fast_sqrt::sqrt(crate::fast_sqrt::sqrt(ax * ax + ay * ay));
                    x += r * cosa;
                    y += r * sina;
                }
                VariationKind::SineBlur { power } => {
                    let p = if power < 0.0 { 0.0 } else { power };
                    let ang = rng.next() * std::f64::consts::TAU;
                    let r = amount
                        * if p == 1.0 {
                            crate::fast_ejulia::acos(rng.next() * 2.0 - 1.0) / std::f64::consts::PI
                        } else {
                            crate::fast_ejulia::acos(
                                crate::fast_ejulia::exp(crate::java_log::log(rng.next()) * p) * 2.0
                                    - 1.0,
                            ) / std::f64::consts::PI
                        };
                    let s = crate::fast_sin::sin(ang);
                    let c = crate::fast_sin::cos(ang);
                    x += r * c;
                    y += r * s;
                }
                VariationKind::Linear => {
                    x += amount * ax;
                    y += amount * ay;
                }
                VariationKind::Falloff2(f) => {
                    let ([dx, dy, dz], next_color) =
                        eval_falloff2(f, ax, ay, az, color, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                    color = next_color;
                }
                VariationKind::Falloff3(f) => {
                    let v_out = eval_falloff3(f, ax, ay, az, affine_color, rng);
                    x += v_out[0] * amount;
                    y += v_out[1] * amount;
                    z += v_out[2] * amount;
                    color = (v_out[3] % 1.0).abs();
                }
                VariationKind::Synth(s) => {
                    let ([sx, sy], overwrite) = cluster_o4_p2::eval_synth(&s, ax, ay, amount, rng);
                    if overwrite {
                        x = sx;
                        y = sy;
                    } else {
                        x += sx;
                        y += sy;
                    }
                }
                VariationKind::Grid3DWf(g) => {
                    let st = slot_get_mut(&mut variation_state.grid3d_wf, var_index);
                    match cluster_o4_p2::eval_grid3d_wf(g, st, [ax, ay, az], rng) {
                        Ok(([dx, dy, dz], next_color)) => {
                            x += dx;
                            y += dy;
                            z += dz;
                            if let Some(c) = next_color {
                                color = c;
                            }
                        }
                        Err(err) => {
                            variation_state.abort_error = Some(err);
                            return;
                        }
                    }
                }
                VariationKind::PlaneWf(p) => {
                    let ([dx, dy, dz], next_color) = cluster_o4_p2::eval_plane_wf(p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                    if let Some(c) = next_color {
                        color = c;
                    }
                }
                VariationKind::Loonie2 {
                    sides,
                    star,
                    circle,
                } => {
                    let [dx, dy] = cluster_o4_p2::eval_loonie2(
                        sides,
                        star,
                        circle,
                        ax,
                        ay,
                        variation.amount,
                        amount,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::CircleRand {
                    sc,
                    dens,
                    x: cx,
                    y: cy,
                    seed,
                } => {
                    let [dx, dy] =
                        cluster_o4_p2::eval_circle_rand(sc, dens, cx, cy, seed, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Scrambly { .. } => {
                    let table = slot_get(&variation_state.scrambly, var_index)
                        .expect("initialized scrambly table");
                    let [dx, dy] = table.eval(ax, ay, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::BCollide { num, a } => {
                    let [dx, dy] = cluster_o4_p2::eval_bcollide(num, a, ax, ay, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Rays1 => {
                    let [nx, ny] = cluster_o4_p2::eval_rays1(ax, ay, amount);
                    x = nx;
                    y = ny;
                }
                VariationKind::Waffle {
                    slices,
                    xthickness,
                    ythickness,
                    rotation,
                } => {
                    let [dx, dy] = cluster_o4_p2::eval_waffle(
                        slices,
                        xthickness,
                        ythickness,
                        rotation,
                        variation.amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::Rippled => {
                    let d = ax * ax + ay * ay;
                    x += amount / 2.0 * (crate::dragon_tanh::tanh(d + 1.0e-300) * (2.0 * ax));
                    y += amount / 2.0 * (crate::fast_sin::cos(d + 1.0e-300) * (2.0 * ay));
                }
                VariationKind::Ripple(r) => {
                    let [nx, ny] = cluster_o4_p2::eval_ripple(r, ax, ay, amount);
                    x = nx;
                    y = ny;
                }
                VariationKind::BMod { radius, distance } => {
                    if let Some([dx, dy]) =
                        cluster_o4_p2::eval_bmod(radius, distance, ax, ay, amount)
                    {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::TwoFace => {
                    let r = if ax > 0.0 {
                        amount / (ax * ax + ay * ay)
                    } else {
                        amount
                    };
                    x += r * ax;
                    y += r * ay;
                }
                VariationKind::Murl2 { c, power } => {
                    let [dx, dy] = cluster_o4_p2::eval_murl2(c, power, ax, ay, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Crackle {
                    cellsize,
                    power,
                    distort,
                    scale,
                    z: crackle_z,
                } => {
                    let cache = slot_get(&variation_state.crackle, var_index)
                        .expect("initialized crackle cache");
                    if let Some([dx, dy]) = cache.evaluate(
                        cellsize, power, distort, scale, crackle_z, ax, ay, amount, rng,
                    ) {
                        x += dx;
                        y += dy;
                    }
                }
                VariationKind::BWRands(bw) => {
                    let [dx, dy] = bwrands_step(&bw, ax, ay, amount, rng);
                    x += dx;
                    y += dy;
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::JuliaScope {
                    power,
                    abs_power,
                    c_power,
                } => {
                    let rnd = ((rng.next() * f64::from(abs_power)) as i32).min(abs_power - 1);
                    let atan = crate::fast_atan::atan2(ay, ax);
                    let a = if (rnd & 1) == 0 {
                        (2.0 * std::f64::consts::PI * f64::from(rnd) + atan) / f64::from(power)
                    } else {
                        (2.0 * std::f64::consts::PI * f64::from(rnd) - atan) / f64::from(power)
                    };
                    let r = amount * crate::formula::fast_math_pow(ax * ax + ay * ay, c_power);
                    x += r * crate::fast_sin::cos(a);
                    y += r * crate::fast_sin::sin(a);
                }
                VariationKind::Voron {
                    k,
                    step,
                    num,
                    xseed,
                    yseed,
                } => {
                    let [dx, dy] = voron_step(k, step, num, xseed, yseed, ax, ay, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DcCube {
                    colors: [c1, c2, c3, c4, c5, c6],
                    scale: [sx, sy, sz],
                } => {
                    let p = 2.0 * rng.next() - 1.0;
                    let q = 2.0 * rng.next() - 1.0;
                    let i = (((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1)) % 3;
                    let j =
                        ((((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1)) & 1) == 1;
                    let (cx, cy, cz) = match i {
                        0 => {
                            color = if j { c1 } else { c2 };
                            (amount * if j { -1.0 } else { 1.0 }, amount * p, amount * q)
                        }
                        1 => {
                            color = if j { c3 } else { c4 };
                            (amount * p, amount * if j { -1.0 } else { 1.0 }, amount * q)
                        }
                        2 => {
                            color = if j { c5 } else { c6 };
                            (amount * p, amount * q, amount * if j { -1.0 } else { 1.0 })
                        }
                        _ => (0.0, 0.0, 0.0),
                    };
                    x += cx * sx;
                    y += cy * sy;
                    z += cz * sz;
                }
                VariationKind::Split { xsize, ysize } => {
                    if crate::fast_sin::cos(ax * xsize * std::f64::consts::PI) >= 0.0 {
                        y += amount * ay;
                    } else {
                        y -= amount * ay;
                    }
                    if crate::fast_sin::cos(ay * ysize * std::f64::consts::PI) >= 0.0 {
                        x += amount * ax;
                    } else {
                        x -= amount * ax;
                    }
                }
                VariationKind::Hypertile3D1 { pa, r, c2, s2z } => {
                    let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                    let a = f64::from(rint) * pa;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    let cx = r * cosa;
                    let cy = r * sina;
                    let s2x = 1.0 + cx * cx - cy * cy;
                    let s2y = 1.0 + cy * cy - cx * cx;
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = 2.0 * cx * ax;
                    let y2cy = 2.0 * cy * ay;
                    let d = amount / (c2 * r2 + x2cx - y2cy + 1.0);
                    x += d * (ax * s2x - cx * (y2cy - r2 - 1.0));
                    y += d * (ay * s2y + cy * (-x2cx - r2 - 1.0));
                    z += d * (az * s2z);
                }
                VariationKind::Bubble2 {
                    x: bx,
                    y: by,
                    z: bz,
                } => {
                    let t_den = (ax * ax + ay * ay + az * az) / 4.0 + 1.0;
                    let r = amount / t_den;
                    x += ax * r * bx;
                    y += ay * r * by;
                    if az >= 0.0 {
                        z += amount * (az + bz);
                    } else {
                        z += amount * (az - bz);
                    }
                    z += az * r * bz;
                }
                VariationKind::CurlSp {
                    power,
                    power_inv,
                    c1,
                    c2,
                    c2_x2,
                    sx,
                    sy,
                    dc_adjust,
                } => {
                    let powq4c = |val: f64, exp: f64| {
                        if exp == 1.0 {
                            val
                        } else {
                            let sgn = if val > 0.0 {
                                1.0
                            } else if val < 0.0 {
                                -1.0
                            } else {
                                0.0
                            };
                            crate::formula::fast_math_pow(val.abs(), exp) * sgn
                        }
                    };
                    let spread = |a: f64, b: f64| {
                        crate::fast_sqrt::sqrt(a * a + b * b) * if a > 0.0 { 1.0 } else { -1.0 }
                    };
                    let cx = powq4c(ax, power);
                    let cy = powq4c(ay, power);
                    let cz = powq4c(az, power);
                    let d = cx * cx - cy * cy;
                    let re = spread(c1 * cx + c2 * d, sx) + 1.0;
                    let im = spread(c1 * cy + c2_x2 * cx * cy, sy);
                    let c_val = powq4c(re * re + im * im, power_inv);
                    let r = amount / c_val;
                    x += (cx * re + cy * im) * r;
                    y += (cy * re - cx * im) * r;
                    z += (cz * amount) / c_val;
                    let col = color + dc_adjust * c_val;
                    color = col.clamp(0.0, 1.0);
                }
                VariationKind::ZScaleWf { ztranslate } => {
                    z = amount * z + ztranslate;
                }
                VariationKind::DcCarpet3D(d) => {
                    let x0: i32 = if rng.next() < 0.5 { -1 } else { 1 };
                    let y0: i32 = if rng.next() > 0.5 { -1 } else { 1 };
                    let px = ax + f64::from(x0) * d.stretch_x;
                    let py = ay + f64::from(y0) * d.stretch_y;
                    let xor = f64::from(x0 ^ y0);
                    let hh = -d.h + (d.color_b - xor) * d.h;
                    let [a, b, c, dd, tx, ty] = t.affine;
                    x += amount * (a * px + c * py + tx) * d.scale_x;
                    y += amount * (b * px + dd * py + ty) * d.scale_y;
                    color = (color * d.color_a * (d.color_c + hh)
                        + xor * (d.color_d - hh) * d.color_e)
                        .abs()
                        % d.color_f;
                    if preserve_z {
                        z += amount * az;
                    }
                    let dz = color * d.scale_z + d.offset_z;
                    if d.reset_z > 0.0 {
                        z = dz;
                    } else {
                        z += dz;
                        if d.sides > 0.0 {
                            z += dz * rng.next();
                        } else {
                            z += dz;
                        }
                    }
                }
                VariationKind::Mobiq(m) => {
                    let [dx, dy, dz] = Self::mobiq_step(&m, [ax, ay, az], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Mobius3DWithInverse(m) => {
                    let [dx, dy, dz] =
                        Self::mobius3d_with_inverse_step(&m, [ax, ay, az], amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::NormalMandelbox3dCrop(p) => {
                    let mut out = [x, y, z];
                    cluster_v2_p3::post_mandelbox3d_crop(
                        &mut out,
                        &mut self.hidden,
                        p,
                        variation.amount,
                    );
                    [x, y, z] = out;
                }
                VariationKind::MobiusN(m) => {
                    let [dx, dy] = mobius_n_step(&m, ax, ay, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Square3D => {
                    x += amount * (rng.next() - 0.5);
                    y += amount * (rng.next() - 0.5);
                    z += amount * (rng.next() - 0.5);
                }
                VariationKind::TruchetAE(tae) => {
                    let st = slot_get_mut(&mut variation_state.truchet_ae, var_index)
                        .expect("initialized truchet_ae state");
                    let (u1, v1, col) = truchet_ae_step(&tae, st, rng);
                    x += u1;
                    y += v1;
                    color = col;
                }
                VariationKind::ECollide { num, a } => {
                    let m_1_pi = 1.0 / std::f64::consts::PI;
                    let num_f = f64::from(num);
                    let ecn_pi = num_f * m_1_pi;
                    let pi_ecn = std::f64::consts::PI / num_f;
                    let eca_ecn = (std::f64::consts::PI * a) / num_f;
                    let sqrt_safe = |v: f64| {
                        if v <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let tmp = ay * ay + ax * ax + 1.0;
                    let tmp2 = 2.0 * ax;
                    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
                    if xmax < 1.0 {
                        xmax = 1.0;
                    }
                    let t = (ax / xmax).clamp(-1.0, 1.0);
                    let mut nu = crate::fast_ejulia::acos(t);
                    let alt = (nu * ecn_pi) as i32;
                    nu = if alt % 2 == 0 {
                        f64::from(alt) * pi_ecn + (nu + eca_ecn) % pi_ecn
                    } else {
                        f64::from(alt) * pi_ecn + (nu - eca_ecn) % pi_ecn
                    };
                    if ay <= 0.0 {
                        nu = -nu;
                    }
                    x += amount * xmax * crate::fast_sin::cos(nu);
                    y += amount
                        * crate::fast_sqrt::sqrt(xmax - 1.0)
                        * crate::fast_sqrt::sqrt(xmax + 1.0)
                        * crate::fast_sin::sin(nu);
                }
                VariationKind::Wedge {
                    angle,
                    hole,
                    count,
                    swirl,
                } => {
                    let m_1_pi = 1.0 / std::f64::consts::PI;
                    let r_in = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let mut a = crate::fast_atan::atan2(ay, ax) + swirl * r_in;
                    let count_f = f64::from(count);
                    let c = ((count_f * a + std::f64::consts::PI) * m_1_pi * 0.5).floor();
                    let comp_fac = 1.0 - angle * count_f * m_1_pi * 0.5;
                    a = a * comp_fac + c * angle;
                    let r = amount * (r_in + hole);
                    x += r * crate::fast_sin::cos(a);
                    y += r * crate::fast_sin::sin(a);
                }
                VariationKind::Epispiral {
                    n,
                    thickness,
                    holes,
                } => {
                    let theta = crate::fast_atan::atan2(ay, ax);
                    let d = crate::fast_sin::cos(n * theta);
                    if d != 0.0 {
                        let mut t = -holes;
                        if thickness.abs() > 1.0e-8 {
                            t += (rng.next() * thickness) * (1.0 / d);
                        } else {
                            t += 1.0 / d;
                        }
                        x += amount * t * crate::fast_sin::cos(theta);
                        y += amount * t * crate::fast_sin::sin(theta);
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::ZCone => {
                    z += amount * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                }
                VariationKind::ZScale => {
                    z += amount * az;
                }
                VariationKind::BTransform {
                    rotate,
                    power,
                    r#move,
                    split,
                } => {
                    let p = f64::from(power);
                    let mut tau = 0.5
                        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
                            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay))
                        / p
                        + r#move;
                    let mut sigma = std::f64::consts::PI
                        - crate::fast_atan::atan2(ay, ax + 1.0)
                        - crate::fast_atan::atan2(ay, 1.0 - ax)
                        + rotate;
                    sigma = sigma / p + std::f64::consts::TAU / p * (rng.next() * p).floor();
                    if ax >= 0.0 {
                        tau += split;
                    } else {
                        tau -= split;
                    }
                    let sinht = crate::fast_ejulia::sinh(tau);
                    let cosht = crate::fast_ejulia::cosh(tau);
                    let sins = crate::fast_sin::sin(sigma);
                    let coss = crate::fast_sin::cos(sigma);
                    let temp = cosht - coss;
                    x += amount * sinht / temp;
                    y += amount * sins / temp;
                }
                VariationKind::Loonie => {
                    let r2 = ax * ax + ay * ay;
                    let w2 = amount * amount;
                    if r2 < w2 && r2 != 0.0 {
                        let r = amount * crate::fast_sqrt::sqrt(w2 / r2 - 1.0);
                        x += r * ax;
                        y += r * ay;
                    } else {
                        x += amount * ax;
                        y += amount * ay;
                    }
                }
                VariationKind::Eyefish => {
                    let r = 2.0 * amount / (crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0);
                    x += r * ax;
                    y += r * ay;
                }
                VariationKind::Rays => {
                    let ang = amount * rng.next() * std::f64::consts::PI;
                    let r = amount / (ax * ax + ay * ay + 1.0e-300);
                    let tanr = amount * crate::fast_tan::tan(ang) * r;
                    x += tanr * crate::fast_sin::cos(ax);
                    y += tanr * crate::fast_sin::sin(ay);
                }
                VariationKind::BSwirl { r#in, out } => {
                    let tau = 0.5
                        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
                            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay));
                    let mut sigma = std::f64::consts::PI
                        - crate::fast_atan::atan2(ay, ax + 1.0)
                        - crate::fast_atan::atan2(ay, 1.0 - ax);
                    sigma = sigma + tau * out + r#in / tau;
                    let sinht = crate::fast_ejulia::sinh(tau);
                    let cosht = crate::fast_ejulia::cosh(tau);
                    let sins = crate::fast_sin::sin(sigma);
                    let coss = crate::fast_sin::cos(sigma);
                    let temp = cosht - coss;
                    if temp != 0.0 {
                        x += amount * sinht / temp;
                        y += amount * sins / temp;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::SphericalN { power, dist } => {
                    let r = crate::formula::fast_math_pow(
                        crate::fast_sqrt::sqrt(ax * ax + ay * ay),
                        dist,
                    );
                    let n = (power * rng.next()).floor() as i32;
                    let alpha = crate::fast_atan::atan2(ay, ax)
                        + f64::from(n) * std::f64::consts::TAU / power.floor();
                    let sina = crate::fast_sin::sin(alpha);
                    let cosa = crate::fast_sin::cos(alpha);
                    if r > 1.0e-300 {
                        x += amount * cosa / r;
                        y += amount * sina / r;
                    }
                }
                VariationKind::Whorl { inside, outside } => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let atan_yx = crate::fast_atan::atan2(ay, ax);
                    let a = if r < amount {
                        atan_yx + inside / (amount - r)
                    } else {
                        atan_yx + outside / (amount - r)
                    };
                    let sa = crate::fast_sin::sin(a);
                    let ca = crate::fast_sin::cos(a);
                    x += amount * r * ca;
                    y += amount * r * sa;
                }
                VariationKind::Shredlin {
                    xdistance,
                    xwidth,
                    ydistance,
                    ywidth,
                } => {
                    let xpos = if ax < 0.0 { 1.0 } else { 0.0 };
                    let ypos = if ay < 0.0 { 1.0 } else { 0.0 };
                    let xrng = ax / xdistance;
                    let yrng = ay / ydistance;
                    let xi = f64::from(xrng as i32);
                    let yi = f64::from(yrng as i32);
                    x = amount
                        * xdistance
                        * ((xrng - xi) * xwidth + xi + (0.5 - xpos) * (1.0 - xwidth));
                    y = amount
                        * ydistance
                        * ((yrng - yi) * ywidth + yi + (0.5 - ypos) * (1.0 - ywidth));
                }
                VariationKind::EMotion { r#move, rotate } => {
                    let tmp = ay * ay + ax * ax + 1.0;
                    let tmp2 = 2.0 * ax;
                    let sqrt_safe = |v: f64| {
                        if v <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
                    if xmax < 1.0 {
                        xmax = 1.0;
                    }
                    let mut mu =
                        crate::java_log::log(crate::fast_sqrt::sqrt(xmax * xmax - 1.0) + xmax);
                    let t = (ax / xmax).clamp(-1.0, 1.0);
                    let mut nu = crate::fast_ejulia::acos(t);
                    if ay < 0.0 {
                        nu *= -1.0;
                    }
                    if nu < 0.0 {
                        mu += r#move;
                    } else {
                        mu -= r#move;
                    }
                    if mu <= 0.0 {
                        mu *= -1.0;
                        nu *= -1.0;
                    }
                    nu += rotate;
                    let sinhmu = crate::fast_ejulia::sinh(mu);
                    let coshmu = crate::fast_ejulia::cosh(mu);
                    x += amount * coshmu * crate::fast_sin::cos(nu);
                    y += amount * sinhmu * crate::fast_sin::sin(nu);
                }
                VariationKind::Butterfly => {
                    let wx = amount * 1.302_940_031_741_119_7;
                    let y2 = ay * 2.0;
                    let r = wx
                        * crate::fast_sqrt::sqrt((ay * ax).abs() / (1.0e-300 + ax * ax + y2 * y2));
                    x += r * ax;
                    y += r * y2;
                }
                VariationKind::Julia3DZ { power } => {
                    let abs_power = f64::from(power).abs();
                    let c_power = 1.0 / f64::from(power) * 0.5;
                    let r2d = ax * ax + ay * ay;
                    let r = amount * crate::formula::fast_math_pow(r2d, c_power);
                    let rnd = (rng.next() * abs_power) as i32;
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(rnd))
                        / f64::from(power);
                    let sina = crate::fast_sin::sin(angle);
                    let cosa = crate::fast_sin::cos(angle);
                    x += r * cosa;
                    y += r * sina;
                    z += r * az / (crate::fast_sqrt::sqrt(r2d) * abs_power);
                }
                VariationKind::JuliaN2 {
                    power,
                    abs_n,
                    c_n,
                    a,
                    b,
                    c: jc,
                    d,
                    e,
                    f,
                } => {
                    if power != 0 {
                        let lx = a * ax + b * ay + e;
                        let ly = jc * ax + d * ay + f;
                        let r_int = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                        let angle = (crate::fast_atan::atan2(ly, lx)
                            + std::f64::consts::TAU * f64::from(r_int % abs_n))
                            / f64::from(power);
                        let r = amount * crate::formula::fast_math_pow(lx * lx + ly * ly, c_n);
                        let sina = crate::fast_sin::sin(angle);
                        let cosa = crate::fast_sin::cos(angle);
                        x += r * cosa;
                        y += r * sina;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::CPow {
                    r: cr,
                    i: ci,
                    power,
                } => {
                    let a = crate::fast_atan::atan2(ay, ax);
                    let lnr = 0.5 * crate::java_log::log(ax * ax + ay * ay);
                    let va = std::f64::consts::TAU / power;
                    let vc = cr / power;
                    let vd = ci / power;
                    let ang = vc * a + vd * lnr + va * (power * rng.next()).floor();
                    let m = amount * crate::fast_pow::exp(vc * lnr - vd * a);
                    let sa = crate::fast_sin::sin(ang);
                    let ca = crate::fast_sin::cos(ang);
                    x += m * ca;
                    y += m * sa;
                }
                VariationKind::Log => {
                    x += amount * 0.5 * crate::java_log::log(ax * ax + ay * ay);
                    y += amount * crate::fast_atan::atan2(ay, ax);
                }
                VariationKind::Polar2 => {
                    let p2v = amount / std::f64::consts::PI;
                    x += p2v * crate::fast_atan::atan2(ax, ay);
                    y += p2v / 2.0 * crate::java_log::log(ax * ax + ay * ay);
                }
                VariationKind::Flux { spread } => {
                    let xpw = ax + amount;
                    let xmw = ax - amount;
                    let avgr = amount
                        * (2.0 + spread)
                        * crate::fast_sqrt::sqrt(
                            crate::fast_sqrt::sqrt(ay * ay + xpw * xpw)
                                / crate::fast_sqrt::sqrt(ay * ay + xmw * xmw),
                        );
                    let avga =
                        (crate::fast_atan::atan2(ay, xmw) - crate::fast_atan::atan2(ay, xpw)) * 0.5;
                    x += avgr * crate::fast_sin::cos(avga);
                    y += avgr * crate::fast_sin::sin(avga);
                }
                VariationKind::Affine3D(ref affine) => {
                    let [u, v, w] = affine3d([ax, ay, az], affine, amount);
                    x += u;
                    y += v;
                    z += w;
                }
                VariationKind::Splits {
                    x: split_x,
                    y: split_y,
                    lshear,
                    rshear,
                    ushear,
                    dshear,
                } => {
                    if ax >= 0.0 {
                        x += amount * (ax + split_x);
                        y += amount * rshear;
                    } else {
                        x += amount * (ax - split_x);
                        y -= amount * lshear;
                    }
                    if ay >= 0.0 {
                        y += amount * (ay + split_y);
                        x += amount * ushear;
                    } else {
                        y += amount * (ay - split_y);
                        x -= amount * dshear;
                    }
                }
                VariationKind::GaussianBlur => {
                    let angle = rng.next() * 2.0 * std::f64::consts::PI;
                    let radius = amount * (rng.next() + rng.next() + rng.next() + rng.next() - 2.0);
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::RadialBlur { angle } => {
                    let state = slot_get_mut(&mut variation_state.radial_blur, var_index)
                        .expect("initialized radial blur state");
                    let [a, b, c, d] = state.draws;
                    let gaussian = a + b + c + d - 2.0;
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    let phase = angle * std::f64::consts::PI * 0.5;
                    let spin = amount * crate::fast_sin::sin(phase);
                    let zoom = amount * crate::fast_sin::cos(phase);
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let alpha = crate::fast_atan::atan2(ay, ax) + spin * gaussian;
                    let rz = zoom * gaussian - 1.0;
                    x += radius * crate::fast_sin::cos(alpha) + rz * ax;
                    y += radius * crate::fast_sin::sin(alpha) + rz * ay;
                }
                VariationKind::Curl { c1, c2 } => {
                    let re = 1.0 + c1 * ax + c2 * (ax * ax - ay * ay);
                    let im = c1 * ay + c2 * 2.0 * ax * ay;
                    let r = amount / (re * re + im * im);
                    x += (ax * re + ay * im) * r;
                    y += (ay * re - ax * im) * r;
                }
                VariationKind::NBlur {
                    edges,
                    ratio_stripes,
                    hole,
                    circle,
                    equal,
                    exact_calc,
                    ..
                } => {
                    let geometry = slot_get(&variation_state.nblur, var_index)
                        .expect("initialized nBlur geometry");
                    amount /= geometry.width;
                    let [nx, ny] = match geometry.sample(
                        rng,
                        edges,
                        ratio_stripes,
                        hole,
                        circle,
                        equal,
                        exact_calc,
                        cancelled,
                    ) {
                        Ok(pt) => pt,
                        Err(err) => {
                            variation_state.abort_error = Some(err);
                            return;
                        }
                    };
                    x += amount * nx;
                    y += amount * ny;
                }
                VariationKind::Cylinder => {
                    x += amount * crate::fast_sin::sin(ax);
                    y += amount * ay;
                }
                VariationKind::Spherical => {
                    let r = amount / (ax * ax + ay * ay + 1.0e-300);
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Spherical3D => {
                    let r = amount / (ax * ax + ay * ay + az * az + 1.0e-300);
                    x += ax * r;
                    y += ay * r;
                    z += az * r;
                }
                VariationKind::Waves => {
                    x += amount * (ax + d * crate::fast_sin::sin(ay / (tx * tx + 1.0e-300)));
                    y += amount * (ay + e * crate::fast_sin::sin(ax / (ty * ty + 1.0e-300)));
                }
                VariationKind::BWraps7 {
                    cell,
                    space,
                    gain,
                    twist,
                } => {
                    let [u, v] = bwraps7([ax, ay], cell, space, gain, twist);
                    x += amount * u;
                    y += amount * v;
                }
                VariationKind::Modulus { limits: [lx, ly] } => {
                    let wrap = |v: f64, limit: f64| {
                        if v > limit {
                            -limit + (v + limit) % (2.0 * limit)
                        } else if v < -limit {
                            limit - (limit - v) % (2.0 * limit)
                        } else {
                            v
                        }
                    };
                    x += amount * wrap(ax, lx);
                    y += amount * wrap(ay, ly);
                }
                VariationKind::LazySusan {
                    space,
                    twist,
                    spin,
                    center: [cx, cy],
                } => {
                    let u = ax - cx;
                    let v = ay + cy;
                    let radius = crate::fast_sqrt::sqrt(u * u + v * v);
                    if radius < amount {
                        let angle =
                            crate::fast_atan::atan2(v, u) + spin + twist * (amount - radius);
                        let scaled = amount * radius;
                        x += scaled * crate::fast_sin::cos(angle) + cx;
                        y += scaled * crate::fast_sin::sin(angle) - cy;
                    } else {
                        let scaled = amount * (1.0 + space / radius);
                        x += scaled * u + cx;
                        y += scaled * v - cy;
                    }
                }
                VariationKind::Bubble => {
                    let radius = (ax * ax + ay * ay) / 4.0 + 1.0;
                    let scale = amount / radius;
                    x += scale * ax;
                    y += scale * ay;
                    z += amount * (2.0 / radius - 1.0);
                }
                VariationKind::Spiral => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let scale = amount / radius;
                    x += (ay / radius + crate::fast_sin::sin(radius)) * scale;
                    y += (ax / radius - crate::fast_sin::cos(radius)) * scale;
                }
                VariationKind::Pdj {
                    a: pa,
                    b: pb,
                    c: pc,
                    d: pd,
                } => {
                    x += amount * (crate::fast_sin::sin(pa * ay) - crate::fast_sin::cos(pb * ax));
                    y += amount * (crate::fast_sin::sin(pc * ax) - crate::fast_sin::cos(pd * ay));
                }
                VariationKind::Disc => {
                    let radius_pi =
                        std::f64::consts::PI * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    // JWildfire getPrecalcAtan takes the affine X coordinate first.
                    let scale = amount * crate::fast_atan::atan2(ax, ay) / std::f64::consts::PI;
                    x += crate::fast_sin::sin(radius_pi) * scale;
                    y += crate::fast_sin::cos(radius_pi) * scale;
                }
                VariationKind::Curl3D { cx, cy, cz } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let c2 = cx * cx + cy * cy + cz * cz;
                    let r = amount
                        / (r2 * c2 + (2.0 * cx) * ax - (2.0 * cy) * ay + (2.0 * cz) * az + 1.0);
                    x += r * (ax + cx * r2);
                    y += r * (ay - cy * r2);
                    z += r * (az + cz * r2);
                }
                VariationKind::Blob3D { low, high, waves } => {
                    use crate::fast_sin::{cos, sin};
                    let angle = crate::fast_atan::atan2(ax, ay);
                    let wave_sin = sin(waves * angle);
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay)
                        * (low + (high - low) * (0.5 + 0.5 * wave_sin));
                    x += amount * (sin(angle) * radius);
                    y += amount * (cos(angle) * radius);
                    z += amount * (wave_sin * radius);
                }
                VariationKind::Fan2 { x: fan_x, y: fan_y } => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let angle = if ax.abs() > 1.0e-300 || ay.abs() > 1.0e-300 {
                        crate::fast_atan::atan2(ax, ay)
                    } else {
                        0.0
                    };
                    let dx = std::f64::consts::PI * (fan_x * fan_x) + 1.0e-300;
                    let half = dx * 0.5;
                    let shifted = angle + fan_y;
                    // Java narrows the quotient to a 32-bit integer before multiplying.
                    let t = shifted - f64::from((shifted / dx) as i32) * dx;
                    let a = if t > half { angle - half } else { angle + half };
                    x += amount * radius * crate::fast_sin::sin(a);
                    y += amount * radius * crate::fast_sin::cos(a);
                }
                VariationKind::Eclipse { mut shift } => {
                    if let Some((field, value)) = wfield {
                        if field.eclipse_shift_intensity.abs() > 1e-8 {
                            shift = (shift * (1.0 + value * field.eclipse_shift_intensity))
                                .clamp(-2.0, 2.0);
                        }
                    }
                    if ay.abs() <= amount {
                        let radius = crate::fast_sqrt::sqrt(amount * amount - ay * ay);
                        if ax.abs() <= radius {
                            let shifted = ax + shift * amount;
                            if shifted.abs() >= radius {
                                x -= amount * ax;
                            } else {
                                x += amount * shifted;
                            }
                        } else {
                            x += amount * ax;
                        }
                    } else {
                        x += amount * ax;
                    }
                    y += amount * ay;
                }
                VariationKind::Foci => {
                    // FociFunc uses MathLib.exp/sin/cos, i.e. the pinned fast
                    // math backend. An early return skips this variation only.
                    let expx = crate::fast_ejulia::exp(ax) * 0.5;
                    let expnx = 0.25 / expx;
                    if expx <= 1.0e-300 || expnx <= 1.0e-300 {
                        break 'var_step;
                    }
                    let siny = crate::fast_sin::sin(ay);
                    let cosy = crate::fast_sin::cos(ay);
                    let denom = expx + expnx - cosy;
                    if denom != 0.0 {
                        let scale = amount / denom;
                        x += (expx - expnx) * scale;
                        y += siny * scale;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::CSin { stretch } => {
                    // CSinFunc calls Complex.Sin, which uses java.lang.Math
                    // rather than the fast math backend.
                    let re = ax * stretch;
                    let im = ay * stretch;
                    let e = im.exp();
                    let er = 1.0 / e;
                    let sinh = 0.5 * (e - er);
                    let cosh = sinh + er;
                    let out_re = re.sin() * cosh;
                    let out_im = re.cos() * sinh;
                    x += amount * out_re;
                    y += amount * out_im;
                }
                VariationKind::Elliptic { mirror } => {
                    let safe_sqrt = |v| {
                        if v < 1.0e-300 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(v)
                        }
                    };
                    let tmp = ay * ay + ax * ax + 1.0;
                    let x2 = 2.0 * ax;
                    let xmax =
                        0.5 * (crate::fast_sqrt::sqrt(tmp + x2) + crate::fast_sqrt::sqrt(tmp - x2));
                    let a = ax / xmax;
                    let b = safe_sqrt(1.0 - a * a);
                    let positive = if mirror { rng.next() < 0.5 } else { ay > 0.0 };
                    let sign = if positive { 1.0 } else { -1.0 };
                    let scale = variation.amount * std::f64::consts::FRAC_2_PI;
                    x += scale * crate::fast_atan::atan2(a, b);
                    // The pinned FastMathLibImpl delegates log to java.lang.Math.log.
                    y += sign * scale * crate::java_log::log(xmax + safe_sqrt(xmax - 1.0));
                }
                VariationKind::JuliaN { power, dist } => {
                    let limit = power.abs();
                    let branch = ((rng.next() * f64::from(limit)) as i32).min(limit - 1);
                    let power = f64::from(power);
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(branch))
                        / power;
                    let radius =
                        amount * crate::fast_pow::pow(ax * ax + ay * ay, dist / power * 0.5);
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::Julia3D { power } => {
                    let power = f64::from(power);
                    let abs_power = power.abs();
                    let depth = az / abs_power;
                    let xy2 = ax * ax + ay * ay;
                    let radius = amount
                        * crate::fast_pow::pow(xy2 + depth * depth, (1.0 / power - 1.0) * 0.5);
                    let xy = radius * crate::fast_sqrt::sqrt(xy2);
                    let branch = (rng.next() * abs_power) as i32;
                    let angle = (crate::fast_atan::atan2(ay, ax)
                        + std::f64::consts::TAU * f64::from(branch))
                        / power;
                    x += xy * crate::fast_sin::cos(angle);
                    y += xy * crate::fast_sin::sin(angle);
                    z += radius * depth;
                }
                VariationKind::Blur => {
                    let angle = rng.next() * std::f64::consts::TAU;
                    let radius = amount * rng.next();
                    x += radius * crate::fast_sin::cos(angle);
                    y += radius * crate::fast_sin::sin(angle);
                }
                VariationKind::Blur3D => {
                    let state = slot_get_mut(&mut variation_state.blur3d, var_index)
                        .expect("initialized blur3D state");
                    let azimuth = rng.next() * 2.0 * std::f64::consts::PI;
                    let [a, b, c, d] = state.draws;
                    let radius = amount * (a + b + c + d - 2.0);
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    let polar = rng.next() * std::f64::consts::PI;
                    let xy = radius * crate::fast_sin::sin(polar);
                    x += xy * crate::fast_sin::cos(azimuth);
                    y += xy * crate::fast_sin::sin(azimuth);
                    z += radius * crate::fast_sin::cos(polar);
                }
                VariationKind::Popcorn => {
                    let shift = |v: f64| {
                        let t = crate::fast_tan::tan(3.0 * v);
                        crate::fast_sin::sin(if t.is_nan() { 0.0 } else { t })
                    };
                    x += amount * (ax + tx * shift(ay));
                    y += amount * (ay + ty * shift(ax));
                }
                VariationKind::Diamond => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    x += amount * (ax / radius) * crate::fast_sin::cos(radius);
                    y += amount * (ay / radius) * crate::fast_sin::sin(radius);
                }
                VariationKind::MobiusDragon {
                    divisor: [re, im],
                    spread,
                    offset: [dx, dy],
                    log_spread,
                    line_enable,
                    line_weight,
                    mag_color,
                    mag_color_scale,
                    iterations,
                } => {
                    let branch = rng.next();
                    let [mut u, mut v] = [ax, ay + 1.0];
                    let mag2 = re * re + im * im;
                    let inv = if mag2 < 1e-100 { 1.0 } else { 1.0 / mag2 };
                    for _ in 0..iterations {
                        let vy = ay + 1.0;
                        u = (vy * im + ax * re) * inv;
                        v = (vy * re - ax * im) * inv;
                        let scale = amount / (u * u + v * v + az * az);
                        u *= scale;
                        v = -v * scale;
                        z = -az * scale;
                        u *= amount;
                        v *= amount;
                        ax = u;
                        ay = v + 1.0;
                        if line_enable && branch < line_weight {
                            u = rng.next() * -spread[0];
                            v = 0.0;
                            z = 0.0;
                        }
                    }
                    let signed = spread.map(|s| if rng.next() < 0.5 { s } else { -s });
                    let log_base = log_spread.ln();
                    let [sx, sy, sz] = signed
                        .map(|s| s * ((rng.next().ln() / log_base + 0.5).floor() as i64) as f64);
                    if branch < 0.5 {
                        x = amount * dx + (u + sx);
                        y = amount * (dy + (v + sy)) + 1.0;
                        z = amount * (z + sz);
                    } else {
                        x = amount * (-u + sx);
                        y = amount * (-2.0 - (v + sy)) + 1.0;
                        z = amount * (-z + sz);
                    }
                    if mag_color {
                        let mag = crate::fast_sqrt::sqrt(x * x + y * y + az * az)
                            * (mag_color_scale / 6.0);
                        color += crate::dragon_tanh::tanh(mag);
                    }
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::W {
                    angle,
                    hypergon: [hypergon, hn, hr],
                    star: [star, sn, ss],
                    lituus: [lituus, la],
                    supershape: [sup, m, n1, n2, n3],
                } => {
                    use crate::fast_atan::atan2;
                    use crate::fast_sin::{cos, sin};
                    use crate::fast_sqrt::sqrt;
                    use crate::fast_tan::tan;
                    use std::f64::consts::{PI, TAU};
                    let a = atan2(ay, ax);
                    let radius = sqrt(ax * ax + ay * ay);
                    let mut turned = a + angle;
                    if turned < -PI {
                        turned += TAU;
                    }
                    if turned > PI {
                        turned -= TAU;
                    }
                    let boundary = |theta: f64| {
                        let mut total = 0.0;
                        if hypergon != 0.0 {
                            let t = tan(theta.abs() % (TAU / hn) - PI / hn);
                            let test = t * t + 1.0;
                            let d = sqrt(1.0 + hr * hr);
                            total += if test >= d * d {
                                hypergon
                            } else {
                                hypergon * (d - sqrt(d * d - test)) / sqrt(test)
                            };
                        }
                        if star != 0.0 {
                            let t = tan((theta.abs() % (TAU / sn) - PI / sn).abs());
                            let slope = tan(ss);
                            let sum = t + slope;
                            total += star * sqrt(slope * slope * (1.0 + t * t) / (sum * sum));
                        }
                        if lituus != 0.0 {
                            total += lituus * pow_signed(theta / PI + 1.0, -la);
                        }
                        if sup != 0.0 {
                            let t = theta * (m / 4.0);
                            total += sup
                                * pow_signed(
                                    pow_signed(cos(t).abs(), n2) + pow_signed(sin(t).abs(), n3),
                                    -1.0 / (n1 + 1.0e-300),
                                );
                        }
                        total
                    };
                    let limit = boundary(a);
                    if radius <= limit {
                        let shifted = amount * boundary(turned) * radius / limit;
                        x += shifted * cos(turned);
                        y += shifted * sin(turned);
                    } else {
                        x += amount * ax;
                        y += amount * ay;
                    }
                }
                VariationKind::Hole2 {
                    a,
                    b,
                    c,
                    d,
                    inside,
                    shape,
                } => {
                    use crate::fast_sin::{cos, sin};
                    use crate::fast_sqrt::sqrt;
                    use std::f64::consts::{FRAC_PI_2, PI};
                    let r2 = ax * ax + ay * ay;
                    let theta = crate::fast_atan::atan2(ay, ax) * d;
                    let delta = pow_signed(theta / PI + 1.0, a) * c;
                    let radius = match shape {
                        0 => sqrt(r2) + delta,
                        1 => sqrt(r2 + delta),
                        2 => sqrt(r2 + sin(b * theta) + delta),
                        3 => sqrt(r2 + sin(theta) + delta),
                        4 => sqrt(r2 + theta * theta - delta + 1.0),
                        5 => sqrt(r2 + crate::fast_tan::tan(theta).abs() + delta),
                        6 => sqrt(r2 * (1.0 + sin(b * theta)) + delta),
                        7 => sqrt(r2 + sin(0.5 * b * theta).abs() + delta),
                        8 => sqrt(r2 + sin(PI * sin(b * theta)) + delta),
                        9 => sqrt(
                            r2 + (sin(b * theta) + sin(2.0 * b * theta + FRAC_PI_2)) / 2.0 + delta,
                        ),
                        _ => unreachable!("bounded hole2 shape"),
                    };
                    let radial = if inside {
                        amount / radius
                    } else {
                        amount * radius
                    };
                    x += radial * cos(theta);
                    y += radial * sin(theta);
                }
                VariationKind::PlusRecip { re, im } => {
                    let aa = crate::fast_sqrt::sqrt(re * re + im * im + 1.0e-20);
                    let kr = ax * ax - ay * ay - re;
                    let ki = 2.0 * ax * ay - im;
                    let radius = complex_radius(kr, ki);
                    let sign = if ki < 0.0 { -1.0 } else { 1.0 };
                    let [mut kr, mut ki] = [
                        (0.5 * (radius + kr)).sqrt() + ax,
                        sign * (0.5 * (radius - kr)).sqrt() + ay,
                    ];
                    let r2 = kr * kr - ki * ki;
                    let i2 = 2.0 * kr * ki;
                    if crate::fast_sqrt::sqrt(r2 * r2 + i2 * i2 + 1.0e-20) < aa {
                        let scale = -1.0 / aa;
                        let [ar, ai] = [re * scale, im * scale];
                        ki = -ki;
                        if ai == 0.0 {
                            kr *= ar;
                            ki *= ar;
                        } else {
                            [kr, ki] = [kr * ar - ki * ai, kr * ai + ki * ar];
                        }
                    }
                    if kr < 0.0 {
                        kr = -kr;
                        ki = -ki;
                    }
                    x += kr * amount;
                    y += ki * amount;
                }
                VariationKind::Square => {
                    x += amount * (rng.next() - 0.5);
                    y += amount * (rng.next() - 0.5);
                }
                VariationKind::WaveBlur {
                    count,
                    phase,
                    amplitude_z,
                    damping_z,
                    direct_color,
                    color_scale,
                    color_offset,
                } => {
                    use crate::fast_ejulia::acos;
                    use crate::fast_sin::{cos, sin};
                    use std::f64::consts::{PI, TAU};
                    let angle = rng.next() * TAU;
                    let sample = 1.0 - 2.0 * rng.next();
                    let signed = if rng.next() < 0.5 { sample } else { -sample };
                    let band = ((rng.next() * f64::from(count)) as i32).min(count - 1) + 1;
                    let radius = (acos(signed) - f64::from(band) * PI + phase)
                        * (amount / (f64::from(count) * PI));
                    x += radius * cos(angle);
                    y += radius * sin(angle);
                    if direct_color {
                        color = (acos(sample) * color_scale + color_offset).clamp(0.0, 1.0);
                    }
                    if amplitude_z != 0.0 {
                        let mut height = (cos(sample) - 0.5) * amplitude_z;
                        if damping_z > 1e-300 {
                            height *= crate::fast_ejulia::exp(radius * damping_z);
                        }
                        z += amount * height;
                    }
                }
                VariationKind::DcPerlin(p) => {
                    let ([dx, dy], col) = cluster_v2_p3::dc_perlin([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                    color = col;
                }
                VariationKind::DcCarpet { origin } => {
                    let x0: i32 = if rng.next() < 0.5 { -1 } else { 1 };
                    let y0: i32 = if rng.next() > 0.5 { -1 } else { 1 };
                    let xor = f64::from(x0 ^ y0);
                    let h0 = 0.1 * origin;
                    let h = -h0 + (1.0 - xor) * h0;
                    let u = ax + f64::from(x0);
                    let v = ay + f64::from(y0);
                    let [a, b, c, d, tx, ty] = t.affine;
                    x += amount * (a * u + c * v + tx);
                    y += amount * (b * u + d * v + ty);
                    color = (color * 0.5 * (1.0 + h) + xor * (1.0 - h) * 0.5).abs() % 1.0;
                }
                VariationKind::DcCylinder2 {
                    offset,
                    angle,
                    scale: _,
                    x: px,
                    y: py,
                    blur,
                } => {
                    let state = slot_get_mut(&mut variation_state.dc_cylinder2, var_index)
                        .expect("initialized dc_cylinder2 state");
                    let a = rng.next() * std::f64::consts::TAU;
                    let sr = crate::fast_sin::sin(a);
                    let cr = crate::fast_sin::cos(a);
                    let [r0, r1, r2, r3] = state.draws;
                    let rr = blur * (r0 + r1 + r2 + r3 - 2.0);
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    x += amount * crate::fast_sin::sin(ax + rr * sr) * px;
                    y += rr * ay * py;
                    z += amount * crate::fast_sin::cos(ax + rr * cr);
                    let dot =
                        crate::fast_sin::cos(angle) * x + crate::fast_sin::sin(angle) * y + offset;
                    color = (0.5 * (state.ldcs * dot + 1.0)).abs() % 1.0;
                }
                VariationKind::Waves2Radial {
                    scales: [sx, sy],
                    frequencies: [fx, fy],
                    inner,
                    outer,
                } => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let factor = if radius < inner {
                        0.0
                    } else if radius < outer {
                        (radius - inner) / (outer - inner)
                    } else {
                        1.0
                    };
                    x += amount * (ax + factor * crate::fast_sin::sin(ay * fx) * sx);
                    y += amount * (ay + factor * crate::fast_sin::sin(ax * fy) * sy);
                }
                VariationKind::Waves22(waves) => {
                    let [dx, dy] = waves22([ax, ay], waves, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Waves3([sx, sy, fx, fy, sfx, sfy]) => {
                    use crate::fast_sin::sin;
                    let sx = 0.5 * sx * (1.0 + sin(ay * sfx));
                    let sy = 0.5 * sy * (1.0 + sin(ax * sfy));
                    x += amount * (ax + sin(ay * fx) * sx);
                    y += amount * (ay + sin(ax * fy) * sy);
                }
                VariationKind::Waves2 { sx, sy, fx, fy } => {
                    x += amount * (ax + sx * crate::fast_sin::sin(ay * fx));
                    y += amount * (ay + sy * crate::fast_sin::sin(ax * fy));
                }
                VariationKind::Mobius {
                    coeffs: [ar, ai, br, bi, cr, ci, dr, di],
                } => {
                    let ur = ar * ax - ai * ay + br;
                    let ui = ar * ay + ai * ax + bi;
                    let vr = cr * ax - ci * ay + dr;
                    let vi = cr * ay + ci * ax + di;
                    let denominator = vr * vr + vi * vi;
                    if denominator == 0.0 {
                        break 'var_step;
                    }
                    let scale = amount / denominator;
                    x += scale * (ur * vr + ui * vi);
                    y += scale * (ui * vr - ur * vi);
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::Xerf => {
                    let radius_sq = ax * ax + ay * ay + az * az;
                    let radius_sq = if radius_sq <= 1.0e-300 {
                        1.0e-300
                    } else {
                        radius_sq
                    };
                    x += xerf_component(ax, radius_sq) * amount;
                    y += xerf_component(ay, radius_sq) * amount;
                    z += xerf_component(az, radius_sq) * amount;
                }
                VariationKind::Glynnia => {
                    use crate::fast_sqrt::sqrt;
                    let r = sqrt(ax * ax + ay * ay);
                    let d = r + ax;
                    let dx = if rng.next() > 0.5 {
                        let root = sqrt(d);
                        if root == 0.0 {
                            break 'var_step;
                        }
                        let scale = variation.amount * sqrt(2.0) / 2.0;
                        y -= scale / root * ay;
                        scale * root
                    } else {
                        let norm = sqrt(r * (ay * ay + d * d));
                        if norm == 0.0 {
                            break 'var_step;
                        }
                        let scale = amount / norm;
                        y += scale * ay;
                        scale * d
                    };
                    if r >= 1.0 {
                        x += dx;
                    } else {
                        x -= dx;
                    }
                    if preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::Bipolar { shift } => {
                    use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, PI};
                    let r2 = ax * ax + ay * ay;
                    let t = r2 + 1.0;
                    let twice_x = 2.0 * ax;
                    let mut angle =
                        0.5 * crate::fast_atan::atan2(2.0 * ay, r2 - 1.0) + (-FRAC_PI_2 * shift);
                    if angle > FRAC_PI_2 {
                        angle = -FRAC_PI_2 + (angle + FRAC_PI_2) % PI;
                    } else if angle < -FRAC_PI_2 {
                        angle = FRAC_PI_2 - (FRAC_PI_2 - angle) % PI;
                    }
                    let f = t + twice_x;
                    let g = t - twice_x;
                    if g == 0.0 || f / g <= 0.0 {
                        break 'var_step;
                    }
                    x += amount * 0.25 * FRAC_2_PI * crate::java_log::log(f / g);
                    y += amount * FRAC_2_PI * angle;
                }
                VariationKind::EJulia { power } => {
                    let power_f = f64::from(power);
                    let r2 = ay * ay + ax * ax;
                    let (r2, u) = if power < 0 {
                        (1.0 / r2, ax * (1.0 / r2))
                    } else {
                        (r2, ax)
                    };
                    let sqrt = |a| {
                        if a <= 0.0 {
                            0.0
                        } else {
                            crate::fast_sqrt::sqrt(a)
                        }
                    };
                    let xmax = (sqrt(r2 + 1.0 + 2.0 * u) + sqrt(r2 + 1.0 - 2.0 * u)) * 0.5;
                    let xmax = if xmax < 1.0 { 1.0 } else { xmax };
                    let mu = crate::java_log::log(crate::fast_sqrt::sqrt(xmax * xmax - 1.0) + xmax)
                        / power_f;
                    let mut nu = crate::fast_ejulia::acos((u / xmax).clamp(-1.0, 1.0));
                    if ay < 0.0 {
                        nu *= -1.0;
                    }
                    let nu = nu / power_f
                        + std::f64::consts::TAU / power_f * (rng.next() * power_f).floor();
                    x += amount * crate::fast_ejulia::cosh(mu) * crate::fast_sin::cos(nu);
                    y += amount * crate::fast_ejulia::sinh(mu) * crate::fast_sin::sin(nu);
                }
                VariationKind::Acosh => {
                    let re = ax * ax - ay * ay - 1.0;
                    let im = 2.0 * ax * ay;
                    let radius = complex_radius(re, im);
                    let sign = if im < 0.0 { -1.0 } else { 1.0 };
                    let im = ay + sign * (0.5 * (radius - re)).sqrt();
                    let re = ax + (0.5 * (radius + re)).sqrt();
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    let u = (0.5 * crate::java_log::log(re * re + im * im + 1e-20)) * scale;
                    let v = (0.0 + java_complex_arg(im, re)) * scale;
                    if rng.next() < 0.5 {
                        y += v;
                        x += u;
                    } else {
                        y += -v;
                        x += -u;
                    }
                }
                VariationKind::Acoth => {
                    let inv = complex_mag_inv(ax, ay);
                    let [re, im] = complex_atanh(ax * inv, -ay * inv);
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    x += im * scale;
                    y += re * scale;
                }
                VariationKind::SqrtAtanh => {
                    let rad = complex_radius(ax, ay);
                    let sign = if ay < 0.0 { -1.0 } else { 1.0 };
                    let [re, im] =
                        complex_atanh((0.5 * (rad + ax)).sqrt(), sign * (0.5 * (rad - ax)).sqrt());
                    let scale = amount * std::f64::consts::FRAC_2_PI;
                    let (dx, dy) = (re * scale, im * scale);
                    if rng.next() < 0.5 {
                        x += dx;
                        y += dy;
                    } else {
                        x += -dx;
                        y += -dy;
                    }
                }
                VariationKind::Separation {
                    x: sx,
                    xinside,
                    y: sy,
                    yinside,
                } => {
                    let rx = crate::fast_sqrt::sqrt(ax * ax + sx * sx);
                    let ry = crate::fast_sqrt::sqrt(ay * ay + sy * sy);
                    if ax > 0.0 {
                        x += amount * (rx - ax * xinside);
                    } else {
                        x -= amount * (rx + ax * xinside);
                    }
                    if ay > 0.0 {
                        y += amount * (ry - ay * yinside);
                    } else {
                        y -= amount * (ry + ay * yinside);
                    }
                }
                VariationKind::Cross => {
                    let s = ax * ax - ay * ay;
                    let r = amount * crate::fast_sqrt::sqrt(1.0 / (s * s + 1.0e-300));
                    x += ax * r;
                    y += ay * r;
                }
                VariationKind::Horseshoe => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
                    let sin_a = ax / radius;
                    let cos_a = ay / radius;
                    x += amount * (sin_a * ax - cos_a * ay);
                    y += amount * (cos_a * ax + sin_a * ay);
                }
                VariationKind::Heart => {
                    let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let angle = radius * crate::fast_atan::atan2(ax, ay);
                    let scale = radius * amount;
                    x += scale * crate::fast_sin::sin(angle);
                    y -= scale * crate::fast_sin::cos(angle);
                }
                VariationKind::Swirl => {
                    let r2 = ax * ax + ay * ay;
                    let sin = crate::fast_sin::sin(r2);
                    let cos = crate::fast_sin::cos(r2);
                    x += amount * (sin * ax - cos * ay);
                    y += amount * (cos * ax + sin * ay);
                }
                VariationKind::Rectangles {
                    x: cell_x,
                    y: cell_y,
                } => {
                    let reflect = |v: f64, cell: f64| {
                        if cell.abs() < 1.0e-8 {
                            v
                        } else {
                            (2.0 * (v / cell).floor() + 1.0) * cell - v
                        }
                    };
                    x += amount * reflect(ax, cell_x);
                    y += amount * reflect(ay, cell_y);
                }
                VariationKind::Hemisphere => {
                    let r = amount / crate::fast_sqrt::sqrt(ax * ax + ay * ay + 1.0);
                    x += ax * r;
                    y += ay * r;
                    z += r;
                }
                VariationKind::Extrude { root_face } => {
                    let mut draw = || {
                        let r1 =
                            ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
                        let r2 =
                            ((rng.next() * 0x0fff_ffff_u32 as f64) as u32).min(0x0fff_ffff - 1);
                        ((r1 ^ (r2 << 15)) & 0x0fff_ffff) as f64 / 0x0fff_ffff_u32 as f64
                    };
                    if draw() < root_face {
                        z = if amount < 0.0 { 0.0 } else { amount };
                    } else {
                        z = amount * draw();
                    }
                }
                VariationKind::FlowerDb {
                    petals,
                    petal_split,
                    petal_spread,
                    stem_thickness,
                    stem_length,
                    petal_fold_strength,
                    petal_fold_radius,
                } => {
                    let t = crate::fast_atan::atan2(ay, ax);
                    let r = amount
                        * crate::fast_sqrt::sqrt(ax * ax + ay * ay)
                        * ((petal_spread + crate::fast_sin::sin(petals * t))
                            * crate::fast_sin::cos(petal_split * petals * t))
                        .abs();
                    x += crate::fast_sin::sin(t) * r;
                    y += crate::fast_sin::cos(t) * r;
                    z -= stem_thickness * ((2.0 / r) - 1.0);
                    let rnew = crate::fast_sqrt::sqrt(x * x + y * y);
                    if rnew > petal_fold_radius {
                        z += (rnew - petal_fold_radius) * petal_fold_strength;
                    }
                    if stem_length != 0.0 && z <= -stem_length {
                        z = -stem_length;
                    }
                }
                VariationKind::GlynnSim2 {
                    radius,
                    thickness,
                    contrast,
                    phi10,
                    gamma,
                    delta,
                    abs_pow,
                } => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let alpha = radius / r;
                    if r < radius {
                        let rc = radius + thickness - gamma * rng.next();
                        let phi = phi10 + delta * rng.next();
                        let sin_phi = crate::fast_sin::sin(phi);
                        let cos_phi = crate::fast_sin::cos(phi);
                        x += amount * (rc * cos_phi);
                        y += amount * (rc * sin_phi);
                    } else if rng.next() > contrast * pow_signed(alpha, abs_pow) {
                        x += amount * ax;
                        y += amount * ay;
                    } else {
                        x += amount * alpha * alpha * ax;
                        y += amount * alpha * alpha * ay;
                    }
                }
                VariationKind::LazyJess {
                    n,
                    spin,
                    space,
                    vertex,
                    sin_vertex,
                    pie_slice,
                    half_slice,
                    corner_rotation,
                } => {
                    let mut lx = ax;
                    let mut ly = ay;
                    let mut modulus = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
                    if n == 2 {
                        if lx.abs() < amount {
                            let theta = crate::fast_atan::atan2(ly, lx) + spin;
                            let sina = crate::fast_sin::sin(theta);
                            let cosa = crate::fast_sin::cos(theta);
                            lx = amount * modulus * cosa;
                            ly = amount * modulus * sina;
                            if lx.abs() < amount {
                                x += lx;
                                y += ly;
                            } else {
                                let theta =
                                    crate::fast_atan::atan2(ly, lx) - spin + corner_rotation;
                                let sina = crate::fast_sin::sin(theta);
                                let cosa = crate::fast_sin::cos(theta);
                                x += amount * modulus * cosa;
                                y -= amount * modulus * sina;
                            }
                        } else {
                            modulus = 1.0 + space / modulus;
                            x += amount * modulus * lx;
                            y += amount * modulus * ly;
                        }
                    } else {
                        let theta = crate::fast_atan::atan2(ly, lx) + std::f64::consts::TAU;
                        let theta_diff = (theta + half_slice) % pie_slice;
                        let r = amount * std::f64::consts::SQRT_2 * sin_vertex
                            / crate::fast_sin::sin(std::f64::consts::PI - theta_diff - vertex);
                        if modulus < r {
                            let theta =
                                crate::fast_atan::atan2(ly, lx) + spin + std::f64::consts::TAU;
                            let sina = crate::fast_sin::sin(theta);
                            let cosa = crate::fast_sin::cos(theta);
                            lx = amount * modulus * cosa;
                            ly = amount * modulus * sina;
                            let theta_diff = (theta + half_slice) % pie_slice;
                            let r = amount * std::f64::consts::SQRT_2 * sin_vertex
                                / crate::fast_sin::sin(std::f64::consts::PI - theta_diff - vertex);
                            modulus = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
                            if modulus < r {
                                x += lx;
                                y += ly;
                            } else {
                                let theta = crate::fast_atan::atan2(ly, lx) - spin
                                    + corner_rotation
                                    + std::f64::consts::TAU;
                                let sina = crate::fast_sin::sin(theta);
                                let cosa = crate::fast_sin::cos(theta);
                                x += amount * modulus * cosa;
                                y -= amount * modulus * sina;
                            }
                        } else {
                            modulus = 1.0 + space / modulus;
                            x += amount * modulus * lx;
                            y += amount * modulus * ly;
                        }
                    }
                }
                VariationKind::EscapeFract(ef) => {
                    self.hidden = false;
                    let mut x0 = 0.0;
                    let mut y0 = 0.0;
                    let mut iter_count = 0i32;
                    let mut clipped_out = false;
                    let iterate = |start_x: f64, start_y: f64| -> i32 {
                        let mut xs = 0.0;
                        let mut ys = 0.0;
                        let mut cx = start_x;
                        let mut cy = start_y;
                        let mut curr_iter = 0i32;
                        loop {
                            let below = curr_iter < ef.max_iter;
                            curr_iter = curr_iter.wrapping_add(1);
                            if !below || xs + ys >= 4.0 {
                                break;
                            }
                            let x1 = cx;
                            let y1 = cy;
                            xs = x1 * x1;
                            ys = y1 * y1;
                            match ef.kind {
                                crate::scene::EscapeFractKind::Julia {
                                    power,
                                    xseed,
                                    yseed,
                                } => match power {
                                    2 => {
                                        cy = 2.0 * x1 * y1 + yseed;
                                        cx = xs - ys + xseed;
                                    }
                                    3 => {
                                        let x2 = xs * x1 - 3.0 * x1 * ys + xseed;
                                        cy = 3.0 * xs * y1 - ys * y1 + yseed;
                                        cx = x2;
                                    }
                                    4 => {
                                        let x2 = xs * xs + ys * ys - 6.0 * xs * ys + xseed;
                                        cy = 4.0 * x1 * y1 * (xs - ys) + yseed;
                                        cx = x2;
                                    }
                                    _ => {
                                        let mut x2 =
                                            x1 * (xs * xs - 10.0 * xs * ys + 5.0 * ys * ys);
                                        let mut y2 =
                                            y1 * (ys * ys - 10.0 * xs * ys + 5.0 * xs * xs);
                                        for _ in 5..power {
                                            let xa = x1 * x2 - y1 * y2;
                                            let ya = x1 * y2 + x2 * y1;
                                            x2 = xa;
                                            y2 = ya;
                                        }
                                        cx = x2 + xseed;
                                        cy = y2 + yseed;
                                    }
                                },
                                crate::scene::EscapeFractKind::Dragon { xseed, yseed } => {
                                    let x2 = (x1 - xs + ys) * xseed - (y1 - 2.0 * x1 * y1) * yseed;
                                    cy = (x1 - xs + ys) * yseed + (y1 - 2.0 * x1 * y1) * xseed;
                                    cx = x2;
                                }
                                crate::scene::EscapeFractKind::Pearls { xseed, yseed } => {
                                    let denom = xs + ys;
                                    let x2 = xseed * x1
                                        - yseed * y1
                                        - ((xseed * x1 + yseed * y1) / denom);
                                    cy = xseed * y1
                                        + yseed * x1
                                        + ((xseed * y1 - yseed * x1) / denom);
                                    cx = x2;
                                }
                                crate::scene::EscapeFractKind::Salamander { xseed, yseed } => {
                                    let x2 = (xs - ys) * xseed - (2.0 * x1 * y1) * yseed - 1.0;
                                    cy = (xs - ys) * yseed + (2.0 * x1 * y1) * xseed;
                                    cx = x2;
                                }
                            }
                        }
                        curr_iter
                    };
                    for i in 0..ef.max_clip_iter {
                        if ef.color_only > 0 {
                            x0 = ax;
                            y0 = ay;
                        } else {
                            x0 = (ef.xmax - ef.xmin) * rng.next() + ef.xmin;
                            y0 = (ef.ymax - ef.ymin) * rng.next() + ef.ymin;
                        }
                        iter_count = iterate(x0, y0);
                        if (ef.clip_iter_max < 0
                            && iter_count >= ef.max_iter.wrapping_add(ef.clip_iter_max))
                            || (ef.clip_iter_min > 0 && iter_count <= ef.clip_iter_min)
                        {
                            if i == ef.max_clip_iter - 1 {
                                self.hidden = true;
                                clipped_out = true;
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    if !clipped_out {
                        if ef.color_only <= 0 {
                            x += ef.scale * amount * (x0 + ef.offsetx);
                            y += ef.scale * amount * (y0 + ef.offsety);
                        }
                        let max_iter_f = f64::from(ef.max_iter);
                        let z_from_iter = |ic: i32| {
                            let ratio = f64::from(ic) / max_iter_f;
                            let scaled = if ef.z_logscale == 1 {
                                crate::java_log::log10(1.0 + ratio)
                            } else {
                                ratio
                            };
                            ef.scale * amount * (ef.scalez / 10.0 * scaled + ef.offsetz)
                        };
                        let base = z_from_iter(iter_count);
                        let dz = if ef.z_fill > 1.0e-8 && rng.next() < ef.z_fill {
                            let prev_z = z_from_iter(iter_count.wrapping_sub(1));
                            (prev_z - base) * rng.next() + base
                        } else {
                            base
                        };
                        z += dz;
                        if ef.direct_color != 0 {
                            color += f64::from(iter_count) / max_iter_f;
                            if color > 1.0 {
                                color -= 1.0;
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                    }
                }
                VariationKind::Hypertile3D2 {
                    pa,
                    cx,
                    c2,
                    c2x,
                    s2x,
                    s2y,
                    s2z,
                } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = c2x * ax;
                    let lx = ax * s2x - cx * (-r2 - 1.0);
                    let ly = ay * s2y;
                    let vr = amount / (c2 * r2 + x2cx + 1.0);
                    let rint = ((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1);
                    let a = f64::from(rint) * pa;
                    let sina = crate::fast_sin::sin(a);
                    let cosa = crate::fast_sin::cos(a);
                    x += vr * (lx * cosa + ly * sina);
                    y += vr * (ly * cosa - lx * sina);
                    z += vr * (az * s2z);
                }
                VariationKind::Poincare3D {
                    cx,
                    cy,
                    cz,
                    c2,
                    c2x,
                    c2y,
                    c2z,
                    s2x,
                    s2y,
                    s2z,
                } => {
                    let r2 = ax * ax + ay * ay + az * az;
                    let x2cx = c2x * ax;
                    let y2cy = c2y * ay;
                    let z2cz = c2z * az;
                    let d = amount / (c2 * r2 - x2cx - y2cy - z2cz + 1.0);
                    x += d * (ax * s2x + cx * (y2cy + z2cz - r2 - 1.0));
                    y += d * (ay * s2y + cy * (x2cx + z2cz - r2 - 1.0));
                    z += d * (az * s2z + cz * (y2cy + x2cx - r2 - 1.0));
                }
                VariationKind::Ovoid3D {
                    x: ox,
                    y: oy,
                    z: oz,
                } => {
                    let t = ax * ax + ay * ay + az * az + 1.0e-300;
                    let r = amount / t;
                    x += ax * r * ox;
                    y += ay * r * oy;
                    z += az * r * oz;
                }
                VariationKind::Taurus { r, n, inv, sor } => {
                    let sx = crate::fast_sin::sin(ax);
                    let cx = crate::fast_sin::cos(ax);
                    let sy = crate::fast_sin::sin(ay);
                    let cy = crate::fast_sin::cos(ay);
                    let ir = (inv * r) + ((1.0 - inv) * (r * crate::fast_sin::cos(n * ax)));
                    x += amount * (cx * (ir + sy));
                    y += amount * (sx * (ir + sy));
                    z += amount * (sor * cy) + ((1.0 - sor) * ay);
                }
                VariationKind::BubbleT3D {
                    number_of_stripes,
                    ratio_of_stripes,
                    angle_of_hole,
                    exponent_z,
                    symmetry_z,
                    modus_blur,
                    ang_hole_comp,
                    ang_strip1,
                    ang_strip2,
                    inv_hole,
                    s,
                    c,
                } => {
                    use std::f64::consts::{FRAC_PI_2, PI, TAU};
                    let mut bx = ax;
                    let mut by = ay;
                    let mut bz;
                    let rad = (bx * bx + by * by) / 4.0 + 1.0;

                    let mut ang_xy = crate::fast_atan::atan2(bx, by);
                    if ang_xy < 0.0 {
                        ang_xy += TAU;
                    }
                    if number_of_stripes != 0 && ang_strip2 > 0.0 {
                        while ang_xy > ang_strip2 {
                            ang_xy -= ang_strip2;
                        }
                        if ang_xy > ang_strip1 {
                            if modus_blur == 0 {
                                bx = 0.0;
                                by = 0.0;
                            } else if ratio_of_stripes == 1.0 {
                                let x_tmp = c * bx - s * by;
                                let y_tmp = s * bx + c * by;
                                bx = x_tmp;
                                by = y_tmp;
                            } else {
                                let ang_rot = (ang_xy - ang_strip1) / (ang_strip2 - ang_strip1);
                                let ang_rot = ang_xy - ang_rot * ang_strip1;
                                let s_rot = crate::fast_sin::sin(ang_rot);
                                let c_rot = crate::fast_sin::cos(ang_rot);
                                let x_tmp = c_rot * bx - s_rot * by;
                                let y_tmp = s_rot * bx + c_rot * by;
                                bx = x_tmp;
                                by = y_tmp;
                            }
                        }
                    }

                    bx /= rad;
                    by /= rad;
                    let mut ang_z;
                    if bx != 0.0 || by != 0.0 {
                        bz = 2.0 / pow_signed(rad, exponent_z) - 1.0;
                        if exponent_z <= 2.0 {
                            ang_z =
                                PI - crate::fast_ejulia::acos(bz / (bx * bx + by * by + bz * bz));
                        } else {
                            let r2 = bx * bx + by * by;
                            ang_z = PI - crate::fast_atan::atan2(r2 * r2, bz);
                        }
                    } else {
                        bz = 0.0;
                        ang_z = 0.0;
                    }

                    if symmetry_z == 0 {
                        if !inv_hole {
                            if ang_z > angle_of_hole {
                                if modus_blur == 0 || exponent_z != 1.0 {
                                    bx = 0.0;
                                    by = 0.0;
                                    bz = 0.0;
                                } else {
                                    let ang_tmp =
                                        (PI - ang_z) / ang_hole_comp * angle_of_hole - FRAC_PI_2;
                                    ang_z -= FRAC_PI_2;
                                    let fac =
                                        crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                                    bx *= fac;
                                    by *= fac;
                                    bz *=
                                        crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                                }
                            }
                        } else if ang_z < angle_of_hole {
                            if modus_blur == 0 || exponent_z != 1.0 {
                                bx = 0.0;
                                by = 0.0;
                                bz = 0.0;
                            } else {
                                let ang_tmp =
                                    PI - ang_z / ang_hole_comp * angle_of_hole - FRAC_PI_2;
                                ang_z -= FRAC_PI_2;
                                let fac =
                                    crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                                bx *= fac;
                                by *= fac;
                                bz *= crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                            }
                        }
                    } else if ang_z > angle_of_hole || ang_z < (PI - angle_of_hole) {
                        if modus_blur == 0 || exponent_z != 1.0 {
                            bx = 0.0;
                            by = 0.0;
                            bz = 0.0;
                        } else {
                            let ang_tmp = if ang_z > angle_of_hole {
                                (PI - ang_z) / ang_hole_comp * (PI - 2.0 * ang_hole_comp)
                                    + ang_hole_comp
                                    - FRAC_PI_2
                            } else {
                                FRAC_PI_2
                                    - (ang_z / ang_hole_comp * (PI - 2.0 * ang_hole_comp)
                                        + ang_hole_comp)
                            };
                            ang_z -= FRAC_PI_2;
                            let fac = crate::fast_sin::cos(ang_tmp) / crate::fast_sin::cos(ang_z);
                            bx *= fac;
                            by *= fac;
                            bz *= crate::fast_sin::sin(ang_tmp) / crate::fast_sin::sin(ang_z);
                        }
                    }

                    x += amount * bx;
                    y += amount * by;
                    z += amount * bz;
                }
                VariationKind::BrownianJs {
                    line_thickness,
                    point_thickness,
                    line_threshold,
                    point_threshold,
                    ..
                } => {
                    let canvas = slot_get_mut(&mut variation_state.brownian_js, var_index)
                        .expect("validated brownian_js state");
                    let [x1, y1, x2, y2] = canvas.next_line();
                    let rnd = rng.next();
                    let (ox, oy) = if rnd < line_threshold {
                        let ydiff = y2 - y1;
                        let xdiff = x2 - x1;
                        let m = if xdiff == 0.0 { 10000.0 } else { ydiff / xdiff };
                        let line_length = crate::fast_sqrt::sqrt(xdiff * xdiff + ydiff * ydiff);
                        let d = rng.next() * line_length;
                        let mut xoffset = d / crate::fast_sqrt::sqrt(1.0 + m * m);
                        if x2 < x1 {
                            xoffset = -xoffset;
                        }
                        let mut yoffset = (m * xoffset).abs();
                        if y2 < y1 {
                            yoffset = -yoffset;
                        }
                        if line_thickness != 0.0 {
                            xoffset += (rng.next() - 0.5) * line_thickness;
                            yoffset += (rng.next() - 0.5) * line_thickness;
                        }
                        (x1 + xoffset, y1 + yoffset)
                    } else if rnd <= point_threshold {
                        let (xoffset, yoffset) = if point_thickness != 0.0 {
                            let roffset = rng.next() * point_thickness;
                            let rangle = rng.next() * std::f64::consts::TAU;
                            (
                                roffset * crate::fast_sin::cos(rangle),
                                roffset * crate::fast_sin::sin(rangle),
                            )
                        } else {
                            (0.0, 0.0)
                        };
                        (x1 + xoffset, y1 + yoffset)
                    } else {
                        (0.0, 0.0)
                    };
                    x += amount * ox;
                    y += amount * oy;
                }
                VariationKind::ObjMeshWf { scale, offset }
                | VariationKind::ObjMeshPrimitiveWf { scale, offset, .. } => {
                    let mesh = slot_get(&variation_state.obj_meshes, var_index)
                        .expect("validated obj_mesh state");
                    if let Some([mx, my, mz]) = mesh.sample(rng, scale, offset) {
                        x += amount * mx;
                        y += amount * my;
                        z += amount * mz;
                    }
                }
                VariationKind::ParPlot2dWf {
                    x_formula,
                    y_formula,
                    z_formula,
                    umin,
                    du,
                    vmin,
                    dv,
                    params,
                    direct_color,
                    color_mode,
                    solid,
                } => {
                    let (rand_u, rand_v) = if solid == 0 {
                        (ax, ay)
                    } else {
                        (rng.next(), rng.next())
                    };
                    let u = umin + rand_u * du;
                    let v = vmin + rand_v * dv;
                    let px = t.plot_formulas[x_formula].eval(u, v, &params);
                    let py = t.plot_formulas[y_formula].eval(u, v, &params);
                    let pz = t.plot_formulas[z_formula].eval(u, v, &params);
                    if direct_color > 0 {
                        match color_mode {
                            2 => color = (v - vmin) / dv,
                            1 => color = (u - umin) / du,
                            0 => {}
                            _ => color = ((v - vmin) / dv * (u - umin)) / du,
                        }
                        color = color.clamp(0.0, 1.0);
                    }
                    x += amount * px;
                    y += amount * py;
                    z += amount * pz;
                }
                VariationKind::PolarPlot3dWf {
                    formula,
                    tmin,
                    dt,
                    umin,
                    du,
                    rmin,
                    dr,
                    cylindrical,
                    params,
                    direct_color,
                    color_mode,
                } => {
                    if let Some(formula_idx) = formula {
                        let rand_t = rng.next();
                        let rand_u = rng.next();
                        let t_val = tmin + rand_t * dt;
                        let u_val = umin + rand_u * du;
                        let r_val = t.plot_formulas[formula_idx].eval(t_val, u_val, &params);
                        let (px, py, pz) = if cylindrical == 0 {
                            let su = crate::fast_sin::sin(u_val);
                            (
                                r_val * su * crate::fast_sin::cos(t_val),
                                r_val * su * crate::fast_sin::sin(t_val),
                                r_val * crate::fast_sin::cos(u_val),
                            )
                        } else {
                            (
                                r_val * crate::fast_sin::cos(t_val),
                                r_val * crate::fast_sin::sin(t_val),
                                u_val,
                            )
                        };
                        if direct_color > 0 {
                            match color_mode {
                                1 => color = (t_val - tmin) / dt,
                                2 => color = (u_val - umin) / du,
                                3 => color = (r_val - rmin) / dr,
                                4 => color = ((t_val - tmin) / dt * (u_val - umin)) / du,
                                _ => {}
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                        x += amount * px;
                        y += amount * py;
                        z += amount * pz;
                    }
                }
                VariationKind::YPlot3dWf {
                    formula,
                    xmin,
                    dx,
                    ymin,
                    dy,
                    zmin,
                    dz,
                    params,
                    direct_color,
                    color_mode,
                } => {
                    if let Some(formula_idx) = formula {
                        let rand_u = rng.next();
                        let rand_v = rng.next();
                        let px = xmin + rand_u * dx;
                        let pz = zmin + rand_v * dz;
                        let py = t.plot_formulas[formula_idx].eval(px, pz, &params);
                        if direct_color > 0 {
                            match color_mode {
                                1 => color = (px - xmin) / dx,
                                2 => color = (py - ymin) / dy,
                                0 => {}
                                4 => color = ((px - xmin) / dx * (pz - zmin)) / dz,
                                _ => color = (pz - zmin) / dz,
                            }
                            color = color.clamp(0.0, 1.0);
                        }
                        x += amount * px;
                        y += amount * py;
                        z += amount * pz;
                    }
                }
                VariationKind::Waves2B(w) => {
                    let (dx, dy) = waves2b_delta(w, ax, ay);
                    x += amount * dx;
                    y += amount * dy;
                }
                VariationKind::Waves23D { freq, scale } => {
                    let avgxy = (ax + ay) / 2.0;
                    x += amount * (ax + scale * crate::fast_sin::sin(ay * freq));
                    y += amount * (ay + scale * crate::fast_sin::sin(ax * freq));
                    z += amount * (az + scale * crate::fast_sin::sin(avgxy * freq));
                }
                VariationKind::Waves3Wf(w) => {
                    let tx = if w.use_cos_x {
                        crate::fast_sin::cos(ay * w.freqx)
                    } else {
                        crate::fast_sin::sin(ay * w.freqx)
                    };
                    x += amount * (ax + w.damping_x * w.scalex * tx * tx) * w.damping_x;
                    let ty = if w.use_cos_y {
                        crate::fast_sin::cos(ax * w.freqy)
                    } else {
                        crate::fast_sin::sin(ax * w.freqy)
                    };
                    y += amount * (ay + w.damping_y * w.scaley * ty * ty) * w.damping_y;
                }
                VariationKind::Spherical3DWf {
                    invert,
                    exponent,
                    regular_form,
                } => {
                    let r2 = ax * ax + ay * ay + az * az + 1.0e-300;
                    let r = if regular_form {
                        amount / r2
                    } else {
                        amount / crate::formula::fast_math_pow(r2, exponent / 2.0)
                    };
                    if !invert {
                        x += ax * r;
                        y += ay * r;
                        z += az * r;
                    } else {
                        x -= ax * r;
                        y -= ay * r;
                        z -= az * r;
                    }
                }
                VariationKind::ZTranslate => {
                    z += amount;
                }
                VariationKind::SubFlameWf {
                    plan,
                    scale,
                    cosa,
                    sina,
                    offset,
                    colorscale_z,
                    color_mode,
                } => {
                    let sub = slot_get_mut(&mut variation_state.subflames, var_index)
                        .expect("initialized subflame_wf state");
                    sub.step(
                        &t.subflames[plan],
                        scale,
                        cosa,
                        sina,
                        offset,
                        colorscale_z,
                        rng,
                        cancelled,
                    );
                    if let Some(err) = sub
                        .variations
                        .iter()
                        .chain(&sub.final_variations)
                        .find_map(|st| st.abort_error)
                    {
                        variation_state.abort_error = Some(err);
                        return;
                    }
                    x += sub.q.x;
                    y += sub.q.y;
                    z += sub.q.z;
                    self.apply_subflame_color(sub, color_mode, &mut color, direct_rgb);
                }
                VariationKind::JacCn { k } => {
                    let [dx, dy] = cluster_o3_p3::jac_cn([ax, ay], k, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::XTrb(p) => {
                    let [dx, dy] = cluster_o3_p3::xtrb([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Squarize => {
                    let [dx, dy] = cluster_o3_p3::squarize([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DcDModulus(p) => {
                    let old_color =
                        slot_get_mut(&mut variation_state.dc_dmodulus_old_color, var_index)
                            .expect("initialized dc_dmodulus state");
                    let ([dx, dy], new_col) =
                        cluster_o3_p3::dc_dmodulus([ax, ay], p, amount, old_color, rng);
                    x += dx;
                    y += dy;
                    color = new_col;
                }
                VariationKind::Intersection(p) => {
                    let [dx, dy] = cluster_o3_p3::intersection([ax, ay], p, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::LinearT3D { pow } => {
                    let [dx, dy, dz] = cluster_o3_p3::linear_t3d([ax, ay, az], pow, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::StarBlur { power, range } => {
                    let [dx, dy] = cluster_o3_p3::starblur(power, range, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Circlize2 { hole } => {
                    let [dx, dy] = cluster_o3_p3::circlize2([ax, ay], hole, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Murl { c, power } => {
                    let [dx, dy] = cluster_o3_p3::murl([ax, ay], c, power, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Boarders2 { c, left, right } => {
                    let [dx, dy] =
                        cluster_o3_p3::boarders2_point([ax, ay], c, left, right, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::CropNormal {
                    bounds: [left, right, top, bottom],
                    scatter,
                    zero,
                } => {
                    let xmin = left.min(right);
                    let ymin = top.min(bottom);
                    let xmax = left.max(right);
                    let ymax = top.max(bottom);
                    let w = (xmax - xmin) * 0.5 * scatter;
                    let h = (ymax - ymin) * 0.5 * scatter;
                    let mut cx = ax;
                    let mut cy = ay;
                    if (cx < xmin || cx > xmax || cy < ymin || cy > ymax) && zero {
                        x = 0.0;
                        y = 0.0;
                        self.hidden = true;
                    } else {
                        self.hidden = false;
                        if cx < xmin {
                            cx = xmin + rng.next() * w;
                        } else if cx > xmax {
                            cx = xmax - rng.next() * w;
                        }
                        if cy < ymin {
                            cy = ymin + rng.next() * h;
                        } else if cy > ymax {
                            cy = ymax - rng.next() * h;
                        }
                        x = amount * cx;
                        y = amount * cy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Handkerchief => {
                    let [dx, dy] = cluster_o3_p3::handkerchief([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Rays2 => {
                    [x, y] = cluster_o3_p3::rays2([ax, ay], amount);
                }
                VariationKind::Ortho { in_p, out_p } => {
                    let [dx, dy] = cluster_o3_p3::ortho([ax, ay], in_p, out_p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::CylinderApo => {
                    let [dx, dy, dz] = cluster_o3_p3::cylinder_apo([ax, ay], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Hyperbolic => {
                    let [dx, dy] = cluster_o3_p3::hyperbolic([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::TanhVar => {
                    if let Some([dx, dy]) = cluster_o3_p3::tanh_var([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::ESwirl { in_p, out_p } => {
                    let [dx, dy] = cluster_o3_p3::e_swirl([ax, ay], in_p, out_p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Butterfly3D => {
                    let [dx, dy, dz] = cluster_o3_p3::butterfly_3d([ax, ay], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::SphereNja { shift, stretch } => {
                    let mut v = [x, y, z];
                    cluster_o3_p3::sphere_nja([ax, ay, az], shift, stretch, amount, &mut v);
                    [x, y, z] = v;
                }
                VariationKind::Target { even, odd, size } => {
                    let [dx, dy] = cluster_o3_p3::target([ax, ay], even, odd, size);
                    x += dx;
                    y += dy;
                }
                VariationKind::Asteria { alpha } => {
                    let [dx, dy] = cluster_o3_p3::asteria([ax, ay], alpha, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::GlynnSim3 {
                    radius,
                    thickness,
                    contrast,
                    pow,
                } => {
                    let [dx, dy] = cluster_o3_p3::glynn_sim3(
                        [ax, ay],
                        radius,
                        thickness,
                        contrast,
                        pow,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::JuliaQ { power, divisor } => {
                    let [dx, dy] = cluster_o3_p3::juliaq([ax, ay], power, divisor, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Escher { beta } => {
                    let [dx, dy] = cluster_o3_p3::escher([ax, ay], beta, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Onion2(p) => {
                    let mut out = [x, y, z];
                    cluster_v2_p3::onion2([ax, ay, az], p, amount, &mut out);
                    [x, y, z] = out;
                }
                VariationKind::Sph3D {
                    x: px,
                    y: py,
                    z: _pz,
                } => {
                    let [dx, dy, dz] = cluster_v2_p3::sph3d([ax, ay, az], px, py, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::DevilWarp(p) => {
                    let [dx, dy] = cluster_v2_p3::devil_warp([ax, ay], p);
                    x += dx;
                    y += dy;
                }
                VariationKind::Parallel(p) => {
                    let [dx, dy] = cluster_v2_p3::parallel([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::PhoenixJulia {
                    power,
                    dist,
                    x_distort,
                    y_distort,
                } => {
                    let [dx, dy] = cluster_v2_p3::phoenix_julia(
                        [ax, ay],
                        power,
                        dist,
                        x_distort,
                        y_distort,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::Glynnia3 {
                    rscale,
                    dscale,
                    rthresh,
                    ythresh,
                } => {
                    if let Some([dx, dy]) = cluster_v2_p3::glynnia3(
                        [ax, ay],
                        rscale,
                        dscale,
                        rthresh,
                        ythresh,
                        variation.amount,
                        amount,
                        rng,
                    ) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Collideoscope { a, num } => {
                    let [dx, dy] = cluster_v2_p3::collideoscope([ax, ay], a, num, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::PointGrid3DWf(p) => {
                    let [dx, dy, dz] = cluster_v2_p3::pointgrid3d_wf(p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Secant2 => {
                    if let Some([dx, dy]) = cluster_v2_p3::secant2([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Csc => {
                    if let Some([dx, dy]) = cluster_v2_p3::csc([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Sec => {
                    if let Some([dx, dy]) = cluster_v2_p3::sec([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Sech => {
                    if let Some([dx, dy]) = cluster_v2_p3::sech([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::SinVar => {
                    let [dx, dy] = cluster_v2_p3::sin_var([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Sinusoidal => {
                    let [dx, dy] = cluster_v2_p3::sinusoidal([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::TanVar => {
                    if let Some([dx, dy]) = cluster_v2_p3::tan_var([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Fisheye => {
                    let [dx, dy] = cluster_v2_p3::fisheye([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Bent => {
                    let [dx, dy] = cluster_v2_p3::bent([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::FlipCircle => {
                    let [dx, dy] = cluster_v2_p3::flipcircle([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::SpiralWing => {
                    let [dx, dy] = cluster_v2_p3::spiralwing([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::NoiseVar => {
                    let [dx, dy] = cluster_v2_p3::noise_var([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Perspective { angle, dist } => {
                    if let Some([dx, dy]) =
                        cluster_v2_p3::perspective([ax, ay], angle, dist, amount)
                    {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Circus { scale } => {
                    let [dx, dy] = cluster_v2_p3::circus([ax, ay], scale, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::CircleSplit {
                    cs_radius,
                    cs_split,
                } => {
                    let [dx, dy] =
                        cluster_v2_p3::circlesplit([ax, ay], cs_radius, cs_split, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Crop3D(p) => {
                    let ([nx, ny, nz], hidden) =
                        cluster_v2_p3::crop3d([ax, ay, az], p, amount, rng);
                    x = nx;
                    y = ny;
                    z = nz;
                    self.hidden = hidden;
                }
                VariationKind::LazySensen { scale } => {
                    let mut affine = [ax, ay, az];
                    let [dx, dy, dz] = cluster_v2_p3::lazysensen_mutate(&mut affine, scale, amount);
                    [ax, ay, az] = affine;
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::ExBlur(p) => {
                    let state = slot_get_mut(&mut variation_state.exblur, var_index)
                        .expect("initialized exblur state");
                    let [dx, dy, dz] = cluster_v2_p3::exblur([ax, ay, az], p, amount, state, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Pie {
                    slices,
                    rotation,
                    thickness,
                } => {
                    let [dx, dy] = cluster_v2_p3::pie(slices, rotation, thickness, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Pie3D {
                    slices,
                    rotation,
                    thickness,
                } => {
                    let [dx, dy, dz] =
                        cluster_v2_p3::pie3d(slices, rotation, thickness, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Blob { low, high, waves } => {
                    let [dx, dy] = cluster_v2_p3::blob([ax, ay], low, high, waves, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Vogel { n, scale } => {
                    let [dx, dy] = cluster_v2_p3::vogel([ax, ay], n, scale, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::JuliaN3Dx(p) => {
                    let [dx, dy, dz] = cluster_v2_p3::julian3dx([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::LogDb { base, fix_period } => {
                    let [dx, dy] = cluster_v2_p3::log_db(
                        [ax, ay],
                        base,
                        fix_period,
                        variation.amount,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::CPow3(p) => {
                    let [dx, dy] = cluster_v2_p3::cpow3([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Scry3D => {
                    let [dx, dy, dz] = cluster_v2_p3::scry_3d([ax, ay, az], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Conic {
                    eccentricity,
                    holes,
                } => {
                    let [dx, dy] = cluster_v2_p3::conic([ax, ay], eccentricity, holes, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::LayeredSpiral { radius } => {
                    let [dx, dy] = cluster_v2_p3::layered_spiral([ax, ay], radius, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Flower { holes, petals } => {
                    if let Some([dx, dy]) =
                        cluster_v2_p3::flower([ax, ay], holes, petals, amount, rng)
                    {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Loonie3D => {
                    if let Some([dx, dy, dz]) = cluster_v2_p3::loonie_3d([ax, ay, az], amount) {
                        x += dx;
                        y += dy;
                        z += dz;
                    }
                }
                VariationKind::EpispiralWf { waves } => {
                    if let Some([dx, dy]) = cluster_v2_p3::epispiral_wf([ax, ay], waves, amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Waves2Wf(p) => {
                    let [dx, dy] = cluster_v2_p3::waves2_wf([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Waves4Wf(p) => {
                    let [dx, dy] = cluster_v2_p3::waves4_wf([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Lissajous(p) => {
                    let [dx, dy] = cluster_v2_p3::lissajous(p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Cell { size } => {
                    let [dx, dy] = cluster_v2_p3::cell([ax, ay], size, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Cell2(p) => {
                    let mut out = [x, y];
                    cluster_v2_p3::cell2([ax, ay], p, amount, rng, &mut out);
                    [x, y] = out;
                }
                VariationKind::Trade(p) => {
                    let [dx, dy] = cluster_v2_p3::trade([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::YinYang(p) => {
                    let [dx, dy] = cluster_v2_p3::yin_yang([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Splits3D {
                    x: px,
                    y: py,
                    z: pz,
                } => {
                    let [dx, dy, dz] = cluster_v2_p3::splits3d([ax, ay, az], [px, py, pz], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::WDisc => {
                    let [dx, dy] = cluster_v2_p3::wdisc([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Hole { a, inside } => {
                    let [dx, dy] = cluster_v2_p3::hole([ax, ay], a, inside, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Curve(p) => {
                    let [dx, dy] = cluster_v2_p3::curve([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::LogTile2 { spread } => {
                    let [dx, dy, dz] = cluster_v2_p3::log_tile2([ax, ay, az], spread, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::CannabisCurveWf { filled } => {
                    let [dx, dy] = cluster_v2_p3::cannabiscurve_wf([ax, ay], filled, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Panorama1 => {
                    let [dx, dy] = cluster_v2_p3::panorama1([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::BlockY { x: px, y: py, mp } => {
                    let [dx, dy] =
                        cluster_v2_p3::blocky([ax, ay], px, py, mp, variation.amount, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Rational3(p) => {
                    let [dx, dy] = cluster_v2_p3::rational3([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::TqMirror(p) => {
                    let ([dx, dy], do_z) = cluster_v2_p3::tqmirror([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                    if do_z && preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::BubbleWf => {
                    let [dx, dy, dz] = cluster_v2_p3::bubble_wf([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Waves23 {
                    scalex,
                    scaley,
                    freqx,
                    freqy,
                } => {
                    let [dx, dy] =
                        cluster_v2_p3::waves23([ax, ay], scalex, scaley, freqx, freqy, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::PowerVar => {
                    let [dx, dy] = cluster_v2_p3::power_var([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Parabola { width, height } => {
                    let [dx, dy] = cluster_v2_p3::parabola([ax, ay], width, height, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Onion { centre_x, centre_y } => {
                    let [dx, dy, dz] =
                        cluster_v2_p3::onion([ax, ay, az], centre_x, centre_y, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Spirograph(p) => {
                    let [dx, dy] = cluster_v2_p3::spirograph(p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Octagon {
                    x: px,
                    y: py,
                    z: pz,
                    mode,
                } => {
                    let mut out = [x, y, z];
                    cluster_v2_p3::octagon([ax, ay, az], [px, py, pz], mode, amount, &mut out);
                    [x, y, z] = out;
                }
                VariationKind::Shredded(p) => {
                    let [dx, dy, dz] = cluster_v2_p3::shredded([ax, ay, az], p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Checks {
                    x: px,
                    y: py,
                    size,
                    rnd,
                } => {
                    let [dx, dy] = cluster_v2_p3::checks([ax, ay], px, py, size, rnd, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::FDisc(p) => {
                    let [dx, dy] = cluster_v2_p3::fdisc([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::BBox3D { d, r } => {
                    if let Some([dx, dy, dz]) = cluster_v2_p3::bbox3d(d, r, amount, rng) {
                        self.hidden = false;
                        x += dx;
                        y += dy;
                        z += dz;
                    } else {
                        self.hidden = true;
                    }
                }
                VariationKind::DcCylinder {
                    offset,
                    angle,
                    x: cx,
                    y: cy,
                    blur,
                    ..
                } => {
                    let state = slot_get_mut(&mut variation_state.dc_cylinder2, var_index)
                        .expect("initialized dc_cylinder state");
                    let a = rng.next() * std::f64::consts::TAU;
                    let sr = crate::fast_sin::sin(a);
                    let cr = crate::fast_sin::cos(a);
                    let rr = blur
                        * (state.draws[0] + state.draws[1] + state.draws[2] + state.draws[3] - 2.0);
                    state.draws[state.index] = rng.next();
                    state.index = (state.index + 1) & 3;
                    x += amount * crate::fast_sin::sin(ax + rr * sr) * cx;
                    y += rr + ay * cy;
                    z += amount * crate::fast_sin::cos(ax + rr * cr);
                    color = (0.5
                        * (state.ldcs
                            * (crate::fast_sin::cos(angle) * x
                                + crate::fast_sin::sin(angle) * y
                                + offset)
                            + 1.0))
                        .abs()
                        % 1.0;
                }
                VariationKind::Mandelbrot(p) => {
                    let st = slot_get_mut(&mut variation_state.mandelbrot, var_index)
                        .expect("initialized mandelbrot state");
                    let [dx, dy, dz] = st.step(p, amount, rng, cancelled);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::PrimitivesWf(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::primitives_wf(az, p, amount, preserve_z, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::PixelFlow(p) => {
                    let ([dx, dy], col) = cluster_v3_p3::pixel_flow([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                    if let Some(c) = col {
                        color = c;
                    }
                }
                VariationKind::Hypertile3Db(p) | VariationKind::Hypertile3D(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::hypertile3db([ax, ay, az], p, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Hypertile3D2b(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::hypertile3d2b([ax, ay, az], p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Glitchy1(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::glitchy1([ax, ay, az], p, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Glitchy2 { index } => {
                    if let Some([dx, dy]) =
                        cluster_v3_p3::glitchy2([ax, ay], &t.glitchy2[index], amount)
                    {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::PRose3D(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::prose3d([ax, ay], &p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::CheckerboardWf(p) => {
                    let ([dx, dy, dz], col) = cluster_v3_p3::checkerboard_wf(p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                    color = col;
                }
                VariationKind::JuliaScope3Db(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::juliascope3db([ax, ay, az], p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Vibration2(p) => {
                    let [dx, dy] = cluster_v3_p3::vibration2([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DcGnarly(p) => {
                    let st = slot_get_mut(&mut variation_state.dc_gnarly, var_index)
                        .expect("initialized dc_gnarly state");
                    let ([dx, dy], new_col, dz, reset_z) =
                        cluster_v3_p3::dc_gnarly([ax, ay], &p, amount, st, rng, color);
                    x += dx;
                    y += dy;
                    color = new_col;
                    if reset_z {
                        z = dz;
                    } else {
                        z += dz;
                    }
                }
                VariationKind::DcKaleidotile(p) => {
                    let old =
                        slot_get_mut(&mut variation_state.dc_kaleidotile_old_color, var_index)
                            .expect("initialized dc_kaleidotile state");
                    let ([dx, dy], col) = cluster_v3_p3::dc_kaleidotile([ax, ay], p, old, rng);
                    x += dx;
                    y += dy;
                    color = col;
                }
                VariationKind::Ngon(p) => {
                    let [dx, dy] = cluster_v3_p3::ngon([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Gridout3D(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::gridout3d([ax, ay, az], &p, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Rhodonea(p) => {
                    cluster_v3_p3::rhodonea(
                        [ax, ay],
                        &p,
                        amount,
                        rng,
                        &mut x,
                        &mut y,
                        &mut self.hidden,
                    );
                }
                VariationKind::Hourglass3D(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::hourglass3d([ax, ay], p, variation.amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::JubiQ(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::jubiq([ax, ay, az], &p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::ExpMulti(p) => {
                    let [dx, dy] = cluster_v3_p3::exp_multi([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::SqrtAcosh => {
                    let [dx, dy] = cluster_v3_p3::sqrt_hyperbolic([ax, ay], 0, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::SqrtAsinh => {
                    let [dx, dy] = cluster_v3_p3::sqrt_hyperbolic([ax, ay], 1, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::SqrtAsech => {
                    let [dx, dy] = cluster_v3_p3::sqrt_hyperbolic([ax, ay], 2, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Sec2Bs(p) => {
                    if let Some([dx, dy]) = cluster_v3_p3::sec2_bs([ax, ay], p, amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Twintrian => {
                    let [dx, dy] = cluster_v3_p3::twintrian([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Curliecue2 { .. } => {
                    let st = slot_get_mut(&mut variation_state.curliecue2, var_index)
                        .expect("initialized curliecue2 state");
                    let [dx, dy] = st.step(amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::WhitneyUmbrella => {
                    x += amount * ax * ay;
                    y += amount * ax;
                    z += amount * ay * ay;
                }
                VariationKind::Cosq => {
                    let [dx, dy, dz] = cluster_v3_p3::cosq([ax, ay, az], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::NPolar(p) => {
                    let [dx, dy] =
                        cluster_v3_p3::npolar([ax, ay], p, variation.amount, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Cylinder2 => {
                    x += amount * ax / crate::fast_sqrt::sqrt(ax * ax + 1.0);
                    y += amount * ay;
                }
                VariationKind::Apollony => {
                    let [dx, dy] = cluster_v3_p3::apollony([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Panorama2 => {
                    let [dx, dy] = cluster_v3_p3::panorama2([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Coth => {
                    if let Some([dx, dy]) = cluster_v3_p3::coth([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::BiLinear => {
                    x += amount * ay;
                    y += amount * ax;
                }
                VariationKind::DcLinear {
                    offset,
                    angle,
                    ldcs,
                } => {
                    x += amount * ax;
                    y += amount * ay;
                    let s = crate::fast_sin::sin(angle);
                    let c_ang = crate::fast_sin::cos(angle);
                    color = (0.5 * (ldcs * (c_ang * x + s * y + offset) + 1.0)).abs() % 1.0;
                }
                VariationKind::Julia3Dq {
                    inv_power,
                    abs_inv_power,
                    half_inv_power,
                    inv_power_2pi,
                } => {
                    let [dx, dy, dz] = cluster_v3_p3::julia3dq(
                        [ax, ay, az],
                        inv_power,
                        abs_inv_power,
                        half_inv_power,
                        inv_power_2pi,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Rings2 { dx } => {
                    if let Some([ox, oy]) = cluster_v3_p3::rings2([ax, ay], dx, amount) {
                        x += ox;
                        y += oy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::JacSn { k } => {
                    let [dx, dy] = cluster_v3_p3::jac_sn([ax, ay], k, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Fibonacci2 { sc, sc2 } => {
                    let [dx, dy] = cluster_v3_p3::fibonacci2([ax, ay], sc, sc2, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::STwin(p) => {
                    let [dx, dy] = cluster_v3_p3::stwin([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Tangent3D => {
                    x += amount * crate::fast_sin::sin(ax) / crate::fast_sin::cos(ay);
                    y += amount * crate::fast_tan::tan(ay);
                    z += amount * crate::fast_tan::tan(ax);
                }
                VariationKind::Rays3 => {
                    [x, y] = cluster_v3_p3::rays3([ax, ay], amount);
                }
                VariationKind::SinhVar => {
                    let [dx, dy] = cluster_v3_p3::sinh_var([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::ColorScaleWf(p) => {
                    x += amount * p.scale_x * ax;
                    y += amount * p.scale_y * ay;
                    let dz = affine_color * p.scale_z * amount + p.offset_z;
                    if p.reset_z > 0.0 {
                        z = dz;
                    } else if p.sides > 0.0 {
                        z += dz * rng.next();
                    } else {
                        z += dz;
                    }
                }
                VariationKind::Ennepers => {
                    x = amount * (ax - (ax * ax * ax) / 3.0) + ax * (ay * ay);
                    y = amount * (ay - (ay * ay * ay) / 3.0) + ay * (ax * ax);
                }
                VariationKind::LogApo { denom } => {
                    x += amount * crate::java_log::log(ax * ax + ay * ay) * denom;
                    y += amount * crate::fast_atan::atan2(ay, ax);
                }
                VariationKind::RoseWf { amp, waves, filled } => {
                    let [dx, dy] =
                        cluster_v3_p3::rose_wf([ax, ay], amp, waves, filled, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Csch => {
                    if let Some([dx, dy]) = cluster_v3_p3::csch([ax, ay], amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::AtanVar { mode, stretch } => {
                    let [dx, dy] = cluster_v3_p3::atan_var([ax, ay], mode, stretch, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Bent2 { x: bx, y: by } => {
                    x += amount * if ax < 0.0 { ax * bx } else { ax };
                    y += amount * if ay < 0.0 { ay * by } else { ay };
                }
                VariationKind::Blade => {
                    let r = rng.next() * amount * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let sinr = crate::fast_sin::sin(r);
                    let cosr = crate::fast_sin::cos(r);
                    x += amount * ax * (cosr + sinr);
                    y += amount * ax * (cosr - sinr);
                }
                VariationKind::Bulge { n } => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let rn = crate::java_half_power::java_pow(r, n);
                    x += amount * (rn * ax / r);
                    y += amount * (rn * ay / r);
                }
                VariationKind::Cone(p) => {
                    let [dx, dy, dz] = cluster_v3_p3::cone_var([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Cosine => {
                    let r = ax * std::f64::consts::PI;
                    x += amount * crate::fast_sin::cos(r) * crate::fast_ejulia::cosh(ay);
                    y -= amount * crate::fast_sin::sin(r) * crate::fast_ejulia::sinh(ay);
                }
                VariationKind::Cot => {
                    let cotsin = crate::fast_sin::sin(2.0 * ax);
                    let cotcos = crate::fast_sin::cos(2.0 * ax);
                    let cotsinh = crate::fast_ejulia::sinh(2.0 * ay);
                    let cotcosh = crate::fast_ejulia::cosh(2.0 * ay);
                    let cotden = 1.0 / (cotcosh - cotcos);
                    x += amount * cotden * cotsin;
                    y += -(amount * cotden) * cotsinh;
                }
                VariationKind::Coshq => {
                    let [dx, dy, dz] = cluster_v3_p3::coshq([ax, ay, az], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::EDisc => {
                    let [dx, dy] = cluster_v3_p3::edisc([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Ex => {
                    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
                    let th = crate::fast_atan::atan2(ax, ay);
                    let n0 = crate::fast_sin::sin(th + r);
                    let n1 = crate::fast_sin::cos(th - r);
                    let m0 = n0 * n0 * n0;
                    let m1 = n1 * n1 * n1;
                    let rp = r * amount;
                    x += rp * (m0 + m1);
                    y += rp * (m0 - m1);
                }
                VariationKind::ExpVar => {
                    let expe = crate::fast_ejulia::exp(ax);
                    x += amount * expe * crate::fast_sin::cos(ay);
                    y += amount * expe * crate::fast_sin::sin(ay);
                }
                VariationKind::Exponential => {
                    let r = std::f64::consts::PI * ay;
                    let d = amount * crate::fast_ejulia::exp(ax - 1.0);
                    x += crate::fast_sin::cos(r) * d;
                    y += crate::fast_sin::sin(r) * d;
                }
                VariationKind::Fan => {
                    let [dx, dy] = cluster_v3_p3::fan([ax, ay], t.affine[4], t.affine[5], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::FlipY => {
                    if ax > 0.0 {
                        y -= amount * ay;
                    } else {
                        y += amount * ay;
                    }
                    x += amount * ax;
                }
                VariationKind::IDisc => {
                    let a =
                        std::f64::consts::PI / (crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0);
                    let r = crate::fast_atan::atan2(ay, ax)
                        * (variation.amount * std::f64::consts::FRAC_1_PI);
                    x += r * crate::fast_sin::cos(a);
                    y += r * crate::fast_sin::sin(a);
                }
                VariationKind::Ovoid { x: ox, y: oy } => {
                    let r = amount / (ax * ax + ay * ay + 1.0e-300);
                    x += ax * r * ox;
                    y += ay * r * oy;
                }
                VariationKind::Popcorn2 {
                    x: px,
                    y: py,
                    c: pc,
                } => {
                    x += amount * (ax + px * crate::fast_sin::sin(crate::fast_tan::tan(ay * pc)));
                    y += amount * (ay + py * crate::fast_sin::sin(crate::fast_tan::tan(ax * pc)));
                }
                VariationKind::Popcorn23D(p) => {
                    let ([dx, dy], nz) = cluster_v3_p3::popcorn2_3d([ax, ay, az], z, p, amount);
                    x += dx;
                    y += dy;
                    z = nz;
                }
                VariationKind::Hypertile { re, im } => {
                    let a = ax + re;
                    let b = ay - im;
                    let c_v = re * ax - im * ay + 1.0;
                    let d_v = re * ay + im * ax;
                    let vr = amount / (c_v * c_v + d_v * d_v);
                    x += vr * (a * c_v + b * d_v);
                    y += vr * (b * c_v - a * d_v);
                }
                VariationKind::Hypertile1 { pa, r } => {
                    let rpa =
                        f64::from(((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1))
                            * pa;
                    let re = r * crate::fast_sin::cos(rpa);
                    let im = r * crate::fast_sin::sin(rpa);
                    let a = ax + re;
                    let b = ay - im;
                    let c_v = re * ax - im * ay + 1.0;
                    let d_v = re * ay + im * ax;
                    let vr = amount / (c_v * c_v + d_v * d_v);
                    x += vr * (a * c_v + b * d_v);
                    y += vr * (b * c_v - a * d_v);
                }
                VariationKind::Hypertile2 { pa, r } => {
                    let a = ax + r;
                    let b = ay;
                    let c_v = r * ax + 1.0;
                    let d_v = r * ay;
                    let hx = a * c_v + b * d_v;
                    let hy = b * c_v - a * d_v;
                    let vr = amount / (c_v * c_v + d_v * d_v);
                    let rpa = pa
                        * f64::from(((rng.next() * f64::from(i32::MAX)) as i32).min(i32::MAX - 1));
                    let sina = crate::fast_sin::sin(rpa);
                    let cosa = crate::fast_sin::cos(rpa);
                    x += vr * (hx * cosa + hy * sina);
                    y += vr * (hy * cosa - hx * sina);
                }
                VariationKind::MCarpet {
                    x: mx,
                    y: my,
                    twist,
                    tilt,
                } => {
                    let r = amount / ((ax * ax + ay * ay) / 4.0 + 1.0);
                    x += ax * r * mx;
                    y += ay * r * my;
                    x += (1.0 - twist * (ax * ax) + ay) * amount;
                    y += tilt * ax * amount;
                }
                VariationKind::BSplit { x: bx, y: by } => {
                    if ax + bx == 0.0 || ax + bx == std::f64::consts::PI {
                        self.hidden = true;
                    } else {
                        self.hidden = false;
                        x += amount / crate::fast_tan::tan(ax + bx) * crate::fast_sin::cos(ay + by);
                        y += amount / crate::fast_sin::sin(ax + bx) * (-ay + by);
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Arcsinh => {
                    let mut zc = JavaComplex::new(ax, ay);
                    zc.asinh();
                    zc.scale(amount * std::f64::consts::FRAC_2_PI);
                    x += zc.re;
                    y += zc.im;
                }
                VariationKind::Arcsech2 => {
                    let [dx, dy, y_bias] = cluster_v3_p3::arcsech2([ax, ay], amount);
                    y += dy;
                    x += dx;
                    y += y_bias;
                }
                VariationKind::Coth2Bs(p) => {
                    if let Some([dx, dy]) = cluster_v3_p3::coth2_bs([ax, ay], p, amount) {
                        x += dx;
                        y += dy;
                        if preserve_z {
                            z += amount * az;
                        }
                    }
                }
                VariationKind::Exp2Bs([x1, y1, y2]) => {
                    let expe = crate::fast_ejulia::exp(ax * x1);
                    x += amount * expe * crate::fast_sin::cos(ay * y2);
                    y += amount * expe * crate::fast_sin::sin(ay * y1);
                }
                VariationKind::Disc3(p) => {
                    let [dx, dy] = cluster_v3_p3::disc3([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Disc3D { pi } => {
                    let [dx, dy, dz] = cluster_v3_p3::disc3d([ax, ay, az], pi, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::AttractorFlow(p) => {
                    let [dx, dy, dz] =
                        cluster_v4_p1::attractor_flow([ax, ay, az], &p, amount, preserve_z);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Ho { xpow, ypow, zpow } => {
                    let [dx, dy, dz] = cluster_v4_p1::ho([ax, ay, az], xpow, ypow, zpow, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::XHeart { angle, ratio } => {
                    let [dx, dy] = cluster_v4_p1::xheart([ax, ay], angle, ratio, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Stripes { space, warp } => {
                    let [dx, dy] = cluster_v4_p1::stripes([ax, ay], space, warp, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::RoundSpher3D => {
                    let ([dx, dy], nz) = cluster_v4_p1::roundspher3d([ax, ay, az], z, amount);
                    x += dx;
                    y += dy;
                    z = nz;
                }
                VariationKind::Oscilloscope(p) => {
                    let [dx, dy] = cluster_v4_p1::oscilloscope([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Oscilloscope2(p) => {
                    let [dx, dy] = cluster_v4_p1::oscilloscope2([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::PostBulbTorusCrop(p) => {
                    let ([nx, ny, nz], nc) =
                        cluster_v4_p1::post_bulbtorus_crop([x, y, z], color, &p, amount);
                    x = nx;
                    y = ny;
                    z = nz;
                    color = nc;
                }
                VariationKind::MinkQM(p) => {
                    let [dx, dy] = cluster_v4_p1::mink_qm([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::InvPolar => {
                    let [dx, dy] = cluster_v4_p1::invpolar([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::CropTriangle(p) => {
                    let ([dx, dy], hidden) = cluster_v4_p1::crop_triangle([ax, ay], &p, amount);
                    self.hidden = hidden;
                    x += dx;
                    y += dy;
                }
                VariationKind::CropVesica {
                    width,
                    height,
                    invert,
                } => {
                    let ([nx, ny], hidden) =
                        cluster_v4_p1::crop_vesica([ax, ay], width, height, invert, amount);
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::CircleLinear(p) => {
                    let [dx, dy] = cluster_v4_p1::circle_linear([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::YVar(p) => {
                    let [dx, dy] = cluster_v4_p1::y_or_z([ax, ay], &p, false, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::ZVar(p) => {
                    let [dx, dy] = cluster_v4_p1::y_or_z([ax, ay], &p, true, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Svf { n } => {
                    let [dx, dy, dz] = cluster_v4_p1::svf([ax, ay], n, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::GDOffs(p) => {
                    let [dx, dy] = cluster_v4_p1::gdoffs([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DcBubble {
                    centerx,
                    centery,
                    scale,
                    invert,
                } => {
                    let ([dx, dy, dz], nc) = cluster_v4_p1::dc_bubble(
                        [ax, ay],
                        [x, y],
                        centerx,
                        centery,
                        scale,
                        invert,
                        amount,
                    );
                    x += dx;
                    y += dy;
                    z += dz;
                    color = nc;
                }
                VariationKind::EPush { push, dist, rotate } => {
                    let [dx, dy] = cluster_v4_p1::epush([ax, ay], push, dist, rotate, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::EMod { radius, distance } => {
                    let [dx, dy] = cluster_v4_p1::emod([ax, ay], radius, distance, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::InflateZ6 => {
                    z += cluster_v4_p1::inflate_z6([ax, ay], amount);
                }
                VariationKind::Barycentroid { coeffs } => {
                    let [dx, dy] = cluster_v4_p1::barycentroid([ax, ay], coeffs, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::HeartWf {
                    scale_x,
                    shift_t,
                    scale_r_left,
                    scale_r_right,
                } => {
                    let [dx, dy] = cluster_v4_p1::heart_wf(
                        [ax, ay],
                        scale_x,
                        shift_t,
                        scale_r_left,
                        scale_r_right,
                        amount,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::TanCos => {
                    let [dx, dy] = cluster_v4_p1::tancos([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Squirrel { a, b } => {
                    [x, y] = cluster_v4_p1::squirrel([ax, ay], a, b, amount);
                }
                VariationKind::PowBlock {
                    numerator,
                    denominator,
                    root,
                    correctn,
                    correctd,
                } => {
                    let [dx, dy] = cluster_v4_p1::pow_block(
                        [ax, ay],
                        numerator,
                        denominator,
                        root,
                        correctn,
                        correctd,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::WedgeJulia {
                    power,
                    dist,
                    count,
                    angle,
                } => {
                    let [dx, dy] = cluster_v4_p1::wedge_julia(
                        [ax, ay],
                        power,
                        dist,
                        count,
                        angle,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::WedgeSph {
                    angle,
                    hole,
                    count,
                    swirl,
                } => {
                    let [dx, dy] =
                        cluster_v4_p1::wedge_sph([ax, ay], angle, hole, count, swirl, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::TileReverse {
                    space,
                    reversal,
                    vertical,
                } => {
                    [x, y] = cluster_v4_p1::tile_reverse(
                        [ax, ay],
                        [x, y],
                        space,
                        reversal,
                        vertical,
                        amount,
                        rng,
                    );
                }
                VariationKind::PointGridWf {
                    xmin,
                    xmax,
                    xcount,
                    ymin,
                    ymax,
                    ycount,
                    distortion,
                    seed,
                } => {
                    let [dx, dy] = cluster_v4_p1::pointgrid_wf(
                        xmin, xmax, xcount, ymin, ymax, ycount, distortion, seed, amount, rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::WallpaperJs { a, b, c } => {
                    [x, y] = cluster_v4_p1::wallpaper_js([ax, ay], [x, y], a, b, c, rng);
                }
                VariationKind::Tanhq => {
                    let [dx, dy, dz] = cluster_v4_p1::tanhq([ax, ay, az], amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Hypershift2 { p, q } => {
                    [x, y, z] = cluster_v4_p1::hypershift2([ax, ay, az], p, q, amount, rng);
                }
                VariationKind::ZTwister { twist, base } => {
                    let [dx, dy] = cluster_v4_p1::ztwister([ax, ay], z, twist, base, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::CombiMirror(p) => {
                    let ([nx, ny, nz], nc) =
                        cluster_v4_p1::combimirror([ax, ay, az], color, &p, amount, rng);
                    x = nx;
                    y = ny;
                    z = nz;
                    color = nc;
                }
                VariationKind::SuperShape(p) => {
                    let [dx, dy] = cluster_v4_p1::super_shape([ax, ay], &p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Projective(p) => {
                    let [dx, dy] = cluster_v4_p1::projective([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::SqrtAcosech => {
                    let [dx, dy] = cluster_v4_p1::sqrt_acosech([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::SqrtAcoth => {
                    let [dx, dy] = cluster_v4_p1::sqrt_acoth([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::LaceJs => {
                    let [dx, dy] = cluster_v4_p1::lace_js([ax, ay], amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::HexModulus { size } => {
                    let [dx, dy] = cluster_v4_p1::hex_modulus([ax, ay], size, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Lozi { a, b, c } => {
                    let [dx, dy] = cluster_v4_p1::lozi([ax, ay], a, b, c, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::DinisSurfaceWf { a, b } => {
                    let ([dx, dy, dz], hidden) =
                        cluster_v4_p1::dinis_surface_wf([ax, ay], a, b, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                    self.hidden = hidden;
                }
                VariationKind::DeltaA => {
                    let [dx, dy] = cluster_v4_p1::delta_a([ax, ay], amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Waves42 {
                    scalex,
                    scaley,
                    freqx,
                    freqy,
                    cont,
                    yfact,
                    freqx2,
                } => {
                    let [dx, dy] = cluster_v4_p1::waves42(
                        [ax, ay],
                        scalex,
                        scaley,
                        freqx,
                        freqy,
                        cont,
                        yfact,
                        freqx2,
                        amount,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::QOde(p) => {
                    let [dx, dy] = cluster_v4_p1::q_ode([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::AnamorphCyl { a, b, k } => {
                    [x, y] = cluster_v4_p1::anamorphcyl([ax, ay], a, b, k, amount);
                }
                VariationKind::Stripfit { dx } => {
                    let [ox, oy] = cluster_v4_p1::stripfit([ax, ay], dx, amount);
                    x += ox;
                    y += oy;
                    if amount != 0.0 && preserve_z {
                        z += amount * az;
                    }
                }
                VariationKind::BlurZoom {
                    length,
                    x: cx,
                    y: cy,
                } => {
                    let [dx, dy] = cluster_v4_p1::blur_zoom([ax, ay], length, cx, cy, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Hexnix3D {
                    majp,
                    scale,
                    zlift,
                    three_side,
                } => {
                    let st = slot_get_mut(&mut variation_state.hexnix3d, var_index)
                        .expect("initialized hexnix3D state");
                    [x, y, z] = st.step(
                        [ax, ay, az],
                        [x, y, z],
                        majp,
                        scale,
                        zlift,
                        three_side,
                        amount,
                        rng,
                    );
                }
                VariationKind::DcCrackleWf {
                    cellsize,
                    power,
                    distort,
                    scale,
                    z: cz,
                    color_scale,
                    color_offset,
                    ..
                } => {
                    let cache = slot_get(&variation_state.crackle, var_index)
                        .expect("initialized dc_crackle_wf cache");
                    if let Some(([dx, dy], l)) = cache
                        .evaluate_with_l(cellsize, power, distort, scale, cz, ax, ay, amount, rng)
                    {
                        color = (l * color_scale + color_offset).clamp(0.0, 1.0);
                        x += dx;
                        y += dy;
                    }
                }
                VariationKind::ChaosCubes(p) => {
                    match cluster_v4_p1_b2::chaos_cubes(
                        [ax, ay, az],
                        color,
                        &p,
                        amount,
                        rng,
                        cancelled,
                    ) {
                        Ok(([dx, dy, dz], nc)) => {
                            x += dx;
                            y += dy;
                            z += dz;
                            color = nc;
                        }
                        Err(err) => {
                            variation_state.abort_error = Some(err);
                            return;
                        }
                    }
                }
                VariationKind::PolySurf(p) => {
                    let ([dx, dy, dz], nc) =
                        cluster_v4_p1_b2::poly_surf([ax, ay, az], color, &p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                    color = nc;
                }
                VariationKind::Hexes {
                    cellsize,
                    power,
                    rotate,
                    scale,
                } => {
                    if let Some([dx, dy]) =
                        cluster_v4_p1_b2::hexes([ax, ay], cellsize, power, rotate, scale, amount)
                    {
                        x += dx;
                        y += dy;
                    }
                }
                VariationKind::TruchetFill(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::truchet_fill([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::TruchetHexFill(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::truchet_hex_fill([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Mandelbox2D(p) => {
                    let ([dx, dy], col) =
                        cluster_v4_p1_b2::mandelbox_2d([ax, ay], affine_color, &p, amount);
                    x += dx;
                    y += dy;
                    if let Some(c) = col {
                        color = c;
                    }
                }
                VariationKind::Hypercrop { n, rad, zero } => {
                    let [dx, dy, dz] =
                        cluster_v4_p1_b2::hypercrop([ax, ay, az], n, rad, zero, amount);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Minkowskope(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::minkowskope([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::BlurCircle => {
                    let [dx, dy] = cluster_v4_p1_b2::blur_circle(amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::GlynnSim1(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::glynn_sim1([ax, ay], p, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::GlynnSim2B(p) => {
                    let ([dx, dy, dz], col) =
                        cluster_v4_p1_b2::glynn_sim2b([ax, ay, az], &p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                    if let Some(c) = col {
                        color = c;
                    }
                }
                VariationKind::SuperShape3D(p) => {
                    let [dx, dy, dz] = cluster_v4_p1_b2::super_shape_3d(&p, amount, rng);
                    x += dx;
                    y += dy;
                    z += dz;
                }
                VariationKind::Cubic3D { xpand, style } => {
                    [x, y, z] = cluster_v4_p1_b2::cubic_3d(
                        [ax, ay, az],
                        [x, y, z],
                        xpand,
                        style,
                        amount,
                        rng,
                    );
                }
                VariationKind::CubicLattice3D { xpand, style } => {
                    [x, y, z] = cluster_v4_p1_b2::cubic_lattice_3d(
                        [ax, ay, az],
                        [x, y, z],
                        xpand,
                        style,
                        amount,
                        rng,
                    );
                }
                VariationKind::CloverLeafWf { filled } => {
                    let [dx, dy] = cluster_v4_p1_b2::cloverleaf_wf([ax, ay], filled, amount, rng);
                    x += dx;
                    y += dy;
                }
                VariationKind::Whirligig { mode } => {
                    let [dx, dy] = cluster_v4_p1_b2::whirligig([ax, ay], mode, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::BusyBrad(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::busybrad([ax, ay], &p, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::CutHexDots {
                    mode,
                    size,
                    zoom,
                    invert,
                } => {
                    let ([nx, ny], hidden) = cluster_v4_p1_b2::cut_hexdots(
                        [ax, ay],
                        mode,
                        size,
                        zoom,
                        invert,
                        amount,
                        rng,
                    );
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::CutWood(p) => {
                    let ([nx, ny], hidden) = cluster_v4_p1_b2::cut_wood(
                        [ax, ay],
                        p.x0,
                        p.y0,
                        p.noise_freq,
                        p.noise_smoothing,
                        p.line_count,
                        p.line_width,
                        p.mode,
                        p.zoom,
                        p.invert,
                        amount,
                        rng,
                    );
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::CutTileIllusion {
                    time,
                    mode,
                    zoom,
                    invert,
                } => {
                    let ([nx, ny], hidden) = cluster_v4_p1_b2::cut_tileillusion(
                        [ax, ay],
                        time,
                        mode,
                        zoom,
                        invert,
                        amount,
                        rng,
                    );
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::RingSubFlame(r) => {
                    let sub = slot_get_mut(&mut variation_state.subflames, var_index)
                        .expect("initialized ringsubflame state");
                    sub.step(
                        &t.subflames[r.plan],
                        r.scale,
                        r.cosa,
                        r.sina,
                        r.offset,
                        r.colorscale_z,
                        rng,
                        cancelled,
                    );
                    if let Some(err) = sub
                        .variations
                        .iter()
                        .chain(&sub.final_variations)
                        .find_map(|st| st.abort_error)
                    {
                        variation_state.abort_error = Some(err);
                        return;
                    }
                    let old = slot_get_mut(&mut variation_state.ring_subflame_old, var_index)
                        .expect("initialized ringsubflame old");
                    let qx = sub.q.x;
                    let qy = sub.q.y;
                    let rad0 = crate::fast_sqrt::sqrt(qx * qx + qy * qy);
                    let alpha = r.radius / rad0;
                    if rad0 < r.radius1 {
                        if r.hide == 0 {
                            let phi = std::f64::consts::TAU * rng.next();
                            let s = crate::fast_sin::sin(phi);
                            let c = crate::fast_sin::cos(phi);
                            let rr = if rng.next() < r.gamma {
                                r.radius1
                            } else {
                                r.radius2
                            };
                            x += amount * (rr * c);
                            y += amount * (rr * s);
                        } else {
                            x = old[0];
                            y = old[1];
                        }
                    } else if rng.next() > r.contrast * pow_signed(alpha, r.abs_pow) {
                        x += amount * qx;
                        y += amount * qy;
                    } else {
                        x += amount * alpha * alpha * qx;
                        y += amount * alpha * alpha * qy;
                    }
                    old[0] = x;
                    old[1] = y;
                    let rad = crate::fast_sqrt::sqrt(x * x + y * y);
                    let ang = crate::fast_atan::atan2(y, x);
                    let rdc = r.cropradius + (rng.next() * 0.5 * r.ca);
                    let esc = rad > r.cropradius;
                    let cr0 = r.zero == 1;
                    let s = crate::fast_sin::sin(ang);
                    let c = crate::fast_sin::cos(ang);
                    self.hidden = false;
                    if cr0 && esc {
                        x = 0.0;
                        y = 0.0;
                        sub.q.hidden = true;
                        self.hidden = true;
                    } else if !cr0 && esc {
                        x = amount * rdc * c;
                        y = amount * rdc * s;
                    } else {
                        x *= amount;
                        y *= amount;
                    }
                    self.apply_subflame_color(sub, r.color_mode, &mut color, direct_rgb);
                }
                VariationKind::CropPolygon {
                    kind,
                    radius,
                    invert,
                } => {
                    let ([nx, ny], hidden) =
                        cluster_v4_p1_b2::post_crop_polygon([ax, ay], kind, radius, invert, amount);
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::LinearT { pow_x, pow_y } => {
                    let [dx, dy] = cluster_v4_p1_b2::linear_t([ax, ay], pow_x, pow_y, amount);
                    x += dx;
                    y += dy;
                }
                VariationKind::Cut2eWangTile {
                    x0,
                    y0,
                    mode,
                    zoom,
                    invert,
                } => {
                    let ([nx, ny], hidden) = cluster_v4_p1_b2::cut_2ewangtile(
                        [ax, ay],
                        x0,
                        y0,
                        mode,
                        zoom,
                        invert,
                        amount,
                        rng,
                    );
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::CutAlienText {
                    x0,
                    y0,
                    mode,
                    subdivisions,
                    zoom,
                    invert,
                } => {
                    let ([nx, ny], hidden) = cluster_v4_p1_b2::cut_alientext(
                        [ax, ay],
                        x0,
                        y0,
                        mode,
                        subdivisions,
                        zoom,
                        invert,
                        amount,
                        rng,
                    );
                    self.hidden = hidden;
                    x = nx;
                    y = ny;
                }
                VariationKind::TruchetHexCrop {
                    wd,
                    mode,
                    inv,
                    seed,
                } => {
                    let [dx, dy] = cluster_v4_p1_b2::truchet_hex_crop(
                        [ax, ay],
                        wd,
                        mode,
                        inv,
                        seed,
                        amount,
                        rng,
                    );
                    x += dx;
                    y += dy;
                }
                VariationKind::Truchet2(p) => {
                    let [dx, dy] = cluster_v4_p1_b2::truchet2([ax, ay], p, amount);
                    x += dx;
                    y += dy;
                }
            }
            if preserve_z && variation.kind.has_conditional_z() {
                z += amount * az;
            }
        }
        in_pt[0] = ax;
        in_pt[1] = ay;
        in_pt[2] = az;
        *out_x = x;
        *out_y = y;
        *out_z = z;
        *out_color = color;
    }

    fn apply_subflame_color(
        &mut self,
        sub: &SubFlameState,
        color_mode: i8,
        target_color: &mut f64,
        direct_rgb: &mut Option<[f64; 3]>,
    ) {
        if !sub.q.hidden {
            self.hidden = false;
            if color_mode != -1 {
                if sub.q.rgb_color || color_mode == -2 {
                    *direct_rgb = Some(sub.q_rgb);
                    *target_color = sub.q.color;
                }
                match color_mode {
                    0 => *target_color = sub.q.color,
                    1 => *target_color = sub.q_rgb[0] / 255.0,
                    2 => *target_color = sub.q_rgb[1] / 255.0,
                    3 => *target_color = sub.q_rgb[2] / 255.0,
                    4 => {
                        *target_color =
                            (0.2990 * sub.q_rgb[0] + 0.5880 * sub.q_rgb[1] + 0.1130 * sub.q_rgb[2])
                                / 255.0;
                    }
                    _ => {}
                }
            }
        } else {
            self.hidden = true;
        }
    }
}

fn apply_post_log_tile2(
    pt: &mut [f64; 3],
    spreadx: f64,
    spready: f64,
    spreadz: f64,
    amount: f64,
    rng: &mut Marsaglia,
) {
    let sx = if rng.next() < 0.5 { spreadx } else { -spreadx };
    let sy = if rng.next() < 0.5 { spready } else { -spready };
    let sz = if rng.next() < 0.5 { spreadz } else { -spreadz };
    let fast_round = |val: f64| ((val + 0.5).floor() as i64) as f64;
    pt[0] = amount * (pt[0] + sx * fast_round(crate::java_log::log(rng.next())));
    pt[1] = amount * (pt[1] + sy * fast_round(crate::java_log::log(rng.next())));
    pt[2] = amount * (pt[2] + sz * fast_round(crate::java_log::log(rng.next())));
}
