// SPDX-License-Identifier: GPL-3.0-or-later
use crate::marsaglia::Marsaglia;

pub(super) fn bwrands_step(
    bw: &crate::scene::BWRands,
    vx: f64,
    vy: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    const SMALL_EPSILON: f64 = 1.0e-300;
    let linear_out = || [amount * vx, amount * vy];
    if bw.cellsize.abs() < SMALL_EPSILON {
        return linear_out();
    }
    let ix = (vx / bw.cellsize).floor() as i32;
    let iy = (vy / bw.cellsize).floor() as i32;
    let cx = (f64::from(ix) + 0.5) * bw.cellsize;
    let cy = (f64::from(iy) + 0.5) * bw.cellsize;

    let bytemix = |a: i32, b: i32| (a & 0x5A5A) ^ (b & 0xA5A5);
    let bytexim = |a: i32, b: i32| (a & 0xAAAA) ^ (b & 0x5555);
    let byteshf = |a: i32, b: i32| ((a << 8) ^ (b >> 8)) & 0xFFFF;
    let byteprimes = |a: i32, b: i32| {
        ((a.wrapping_mul(857).wrapping_sub(4)) & 0xFF00)
            ^ ((b.wrapping_neg().wrapping_mul(977).wrapping_add(8)) & 0x00FF)
    };

    let mut xx = ix ^ 0xB641;
    let mut yy = iy ^ 0x9D81;
    let xy = xx.wrapping_mul(yy).wrapping_add(bw.seed) & 0xFFFF;
    xx &= 0xFFFF;
    yy &= 0xFFFF;

    let tt = bytemix(xx, yy);
    yy = bytemix(yy, xx);
    xx = tt;
    let tt = byteshf(xx, xy);
    yy = byteshf(xy, yy);
    xx = tt;
    let tt = bytexim(xx, yy);
    yy = bytexim(yy, xx);
    xx = tt;

    let mut ssz = f64::from(xx) / 65535.0;
    ssz = bw.rmin + ssz * (1.0 - bw.rmin);
    let aan = bw.rrot * std::f64::consts::TAU * f64::from(yy) / 65535.0;

    let tt = byteprimes(xx, yy);
    yy = byteprimes(yy, xx);
    xx = tt;

    let mut loonie_chance = -f64::from(xx) / 65535.0 + bw.loonie_chance;
    let mut petals_chance = if loonie_chance < 0.0 {
        loonie_chance + bw.petals_chance
    } else {
        0.0
    };
    let n_petals = if bw.pety == 0 {
        f64::from(bw.petx)
    } else {
        f64::from(bw.petx + (yy >> 3) % (1 + bw.pety))
    };
    if loonie_chance <= petals_chance {
        loonie_chance = -1.0;
    }

    let mut lx = vx - cx;
    let mut ly = vy - cy;
    let mut vv2 = ssz * bw.r2;
    if lx * lx + ly * ly > vv2 {
        return linear_out();
    }

    if loonie_chance > 0.0 {
        let r = crate::fast_sqrt::sqrt(vv2 / (lx * lx + ly * ly) - 1.0);
        lx *= r;
        ly *= r;
        vv2 = 1.0;
    } else if petals_chance > 0.0 {
        let mut flwr = n_petals / std::f64::consts::TAU
            * (std::f64::consts::PI + crate::fast_atan::atan2(ly, lx));
        flwr -= f64::from(flwr as i32);
        flwr = (flwr - 0.5).abs() * 2.0;
        let r = crate::fast_sqrt::sqrt(lx * lx + ly * ly);
        petals_chance = rng.next();
        if petals_chance < 0.5 * (flwr + 0.5) {
            lx *= (1.0 - r) * (flwr * 1.1);
            ly *= (1.0 - r) * (flwr * 1.1);
        } else {
            vv2 = crate::fast_sqrt::sqrt(vv2);
            lx *= (vv2 - r * (1.0 - flwr)) / (r + SMALL_EPSILON);
            ly *= (vv2 - r * (1.0 - flwr)) / (r + SMALL_EPSILON);
        }
        vv2 = 1.0;
    } else {
        lx *= bw.g2;
        ly *= bw.g2;
        let r = bw.rfactor / ((lx * lx + ly * ly) / (4.0 * ssz) + 1.0);
        lx *= r;
        ly *= r;
        vv2 = crate::fast_sqrt::sqrt(ssz);
    }

    let r = vv2 * (lx * lx + ly * ly) / bw.r2;
    let theta = bw.inner_twist * (1.0 - r) + bw.outer_twist * r;
    let s = crate::fast_sin::sin(theta + aan);
    let c = crate::fast_sin::cos(theta + aan);
    let out_x = cx + c * lx + s * ly;
    let out_y = cy - s * lx + c * ly;
    [amount * out_x, amount * out_y]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn voron_step(
    k: f64,
    step: f64,
    num: i32,
    xseed: i32,
    yseed: i32,
    ax: f64,
    ay: f64,
    amount: f64,
) -> [f64; 2] {
    const AM: f64 = 1.0 / 2_147_483_647.0;
    let discret_noise = |x: i32| -> f64 {
        let n = (x << 13) ^ x;
        let h = n
            .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15_731).wrapping_add(789_221))
            .wrapping_add(1_376_312_589)
            & 0x7fff_ffff;
        f64::from(h) * AM
    };
    let mut rmin = 20.0;
    let mut x0 = 0.0;
    let mut y0 = 0.0;
    let m = (ax / step).floor() as i32;
    let n = (ay / step).floor() as i32;
    for i in -1..=1 {
        let m1 = m.wrapping_add(i);
        for j in -1..=1 {
            let n1 = n.wrapping_add(j);
            let k_cnt = (1.0
                + (f64::from(num)
                    * discret_noise(
                        19_i32
                            .wrapping_mul(m1)
                            .wrapping_add(257_i32.wrapping_mul(n1))
                            .wrapping_add(xseed),
                    ))
                .floor()) as i32;
            for l in 0..k_cnt {
                let px = (discret_noise(
                    l.wrapping_add(64_i32.wrapping_mul(m1))
                        .wrapping_add(15_i32.wrapping_mul(n1))
                        .wrapping_add(xseed),
                ) + f64::from(m1))
                    * step;
                let py = (discret_noise(
                    l.wrapping_add(21_i32.wrapping_mul(m1))
                        .wrapping_add(33_i32.wrapping_mul(n1))
                        .wrapping_add(yseed),
                ) + f64::from(n1))
                    * step;
                let ox = ax - px;
                let oy = ay - py;
                let r = crate::fast_sqrt::sqrt(ox * ox + oy * oy);
                if r < rmin {
                    rmin = r;
                    x0 = px;
                    y0 = py;
                }
            }
        }
    }
    [amount * (k * (ax - x0) + x0), amount * (k * (ay - y0) + y0)]
}

pub(super) fn mobius_n_step(
    m: &crate::scene::MobiusN,
    ax: f64,
    ay: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let z = 4.0 * m.dist / m.power;
    // XYZPoint.getPrecalcSqrt() adds MathLib.SMALL_EPSILON (1e-300).
    let precalc_sqrt = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0e-300;
    let r = crate::formula::fast_math_pow(precalc_sqrt, z);
    let alpha = crate::fast_atan::atan2(ay, ax) * m.power;
    let px = r * crate::fast_sin::cos(alpha);
    let py = r * crate::fast_sin::sin(alpha);
    let real_u = m.re[0] * px - m.im[0] * py + m.re[1];
    let imag_u = m.re[0] * py + m.im[0] * px + m.im[1];
    let real_v = m.re[2] * px - m.im[2] * py + m.re[3];
    let imag_v = m.re[2] * py + m.im[2] * px + m.im[3];
    let rad_v = real_v * real_v + imag_v * imag_v;
    let ux = (real_u * real_v + imag_u * imag_v) / rad_v;
    let uy = (imag_u * real_v - real_u * imag_v) / rad_v;
    let inv_z = 1.0 / z;
    let r2 = crate::formula::fast_math_pow(crate::fast_sqrt::sqrt(ux * ux + uy * uy), inv_z);
    let n = (m.power * rng.next()).floor();
    let alpha2 = (crate::fast_atan::atan2(uy, ux) + n * std::f64::consts::TAU) / m.power.floor();
    [
        amount * r2 * crate::fast_sin::cos(alpha2),
        amount * r2 * crate::fast_sin::sin(alpha2),
    ]
}

pub(super) fn truchet_ae_step(
    tae: &crate::scene::TruchetAE,
    state: &mut [f64; 4],
    rng: &mut Marsaglia,
) -> (f64, f64, f64) {
    const AM: f64 = 1.0 / 2_147_483_647.0;
    const M_SQ3_2: f64 = 0.866_025_403_784_438_6;
    let dn1 = |x: i32| -> f64 {
        let n = x.wrapping_shl(13) ^ x;
        let v = n
            .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15_731).wrapping_add(789_221))
            .wrapping_add(1_376_312_589);
        f64::from(v & 0x7fff_ffff) * AM
    };
    let fmod2 = |num: f64, den: f64| -> f64 {
        let mut tmp = num % den;
        if tmp < 0.0 && den > 0.0 {
            tmp += den;
        }
        tmp
    };
    let jmin = |a: f64, b: f64| -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a < b {
            a
        } else {
            b
        }
    };
    let jmax = |a: f64, b: f64| -> f64 {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if a > b {
            a
        } else {
            b
        }
    };
    let [mut sx, mut sy, mut z1, mut z2] = *state;
    let i = (4.0 * rng.next()).floor() as i32;
    let mut u1 = 0.0;
    let mut v1 = 0.0;
    if (0..4).contains(&i) {
        let idx = i as usize;
        match tae.layout {
            1 => match idx {
                0 => {
                    u1 = -sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = -sx * 0.5 + 1.0;
                    v1 = -sy * 0.5 - 1.0;
                }
                _ => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = -sy * 0.5 - 1.0;
                }
            },
            2 => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
                2 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                _ => {
                    u1 = -sx * 0.5 - 1.0;
                    v1 = -sy * 0.5 + 1.0;
                }
            },
            3 => match idx {
                0 => {
                    u1 = sx * 0.5;
                    v1 = sy * 0.5;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = -sy * 0.5 - 1.0;
                    v1 = sx * 0.5 - 1.0;
                }
                _ => {
                    u1 = sy * 0.5 + 1.0;
                    v1 = -sx * 0.5 + 1.0;
                }
            },
            4 => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 + M_SQ3_2;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + M_SQ3_2;
                }
                2 => {
                    u1 = sx * 0.5;
                    v1 = sy * 0.5 - M_SQ3_2;
                }
                _ => {
                    u1 = sx * 0.5;
                    v1 = -sy * 0.5 + M_SQ3_2;
                }
            },
            _ => match idx {
                0 => {
                    u1 = sx * 0.5 + 1.0;
                    let mut j = sy * 0.5 + 1.0 + 0.7;
                    if j > 2.0 {
                        j -= 2.0;
                    }
                    v1 = j;
                }
                1 => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 + 1.0;
                }
                2 => {
                    u1 = sx * 0.5 + 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
                _ => {
                    u1 = sx * 0.5 - 1.0;
                    v1 = sy * 0.5 - 1.0;
                }
            },
        }
        z1 = fmod2(tae.k[idx][0][0] * z1 + tae.k[idx][0][1], 1.0);
        // Upstream uses denominator 0.5 for branch 2 in every layout.
        let den_b = if idx == 2 { 0.5 } else { 1.0 };
        z2 = fmod2(tae.k[idx][1][0] * z2 + tae.k[idx][1][1], den_b);
    }
    let uu1 = tae.cosang * u1 - tae.sinang * v1;
    let vv1 = tae.sinang * u1 + tae.cosang * v1;
    let m = (uu1 / tae.step).floor() as i32;
    let n = (vv1 / tae.step).floor() as i32;
    let u = uu1 / tae.step - f64::from(m);
    let v = vv1 / tae.step - f64::from(n);
    let chance = dn1(m
        .wrapping_add(34_i32.wrapping_mul(n))
        .wrapping_add(tae.seed));
    let w = tae.width;
    let z = match tae.style {
        0 => {
            if chance > 0.5 {
                if ((v < u + 1.0 - w) && (v > u + w)) || ((v < u - w) && (v > u - 1.0 + w)) {
                    z1
                } else {
                    z2
                }
            } else if ((v < -u + 1.0 - w) && (v > -u + w))
                || ((v > -u + 1.0 + w) && (v < -u + 2.0 - w))
            {
                z1
            } else {
                z2
            }
        }
        1 => {
            let square = jmax((u - 0.5).abs(), (v - 0.5).abs()) - 0.5 * (1.0 - w);
            let cond = if chance < 0.25 {
                u > v
            } else if chance < 0.5 {
                u > 1.0 - v
            } else if chance < 0.75 {
                u < v
            } else {
                u < 1.0 - v
            };
            if (square < 0.0) ^ cond {
                z1
            } else {
                z2
            }
        }
        2 => {
            let mut cir = if chance < 0.5 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v))
            } else {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)))
            };
            cir = ((cir - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w);
            if cir < 0.0 {
                z1
            } else {
                z2
            }
        }
        3 => {
            let cir = if chance < 0.333_333 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                let c = jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v));
                ((c - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w)
            } else if chance < 0.666_666 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                let c = jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)));
                ((c - 0.5).abs() - 0.5).abs() - 0.5 * (1.0 - w)
            } else {
                0.5 * w - jmin((u - 0.5).abs(), (v - 0.5).abs())
            };
            if cir < 0.0 {
                z1
            } else {
                z2
            }
        }
        4 => {
            let square = jmax((u - 0.5).abs(), (v - 0.5).abs()) - 0.5 * (1.0 - w);
            let cond = if chance < 0.125 {
                u > v
            } else if chance < 0.25 {
                u > 1.0 - v
            } else if chance < 0.375 {
                u < v
            } else if chance < 0.5 {
                u < 1.0 - v
            } else if chance < 0.625 {
                u < 0.5
            } else if chance < 0.75 {
                v < 0.5
            } else if chance < 0.875 {
                u > 0.5
            } else {
                v > 0.5
            };
            if (square < 0.0) ^ cond {
                z1
            } else {
                z2
            }
        }
        5 => {
            let inv = (m % 2 == 0) ^ (n % 2 == 0);
            if chance < 0.5 {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0));
                let mut cir = jmin(d1, crate::fast_sqrt::sqrt(u * u + v * v));
                let mut square = cir;
                cir = cir.abs() - 0.5;
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v),
                );
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)),
                );
                square = square.abs() - w;
                if (cir < 0.0) ^ (square < 0.0) ^ inv {
                    z1
                } else {
                    z2
                }
            } else {
                let d1 = crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + v * v);
                let mut cir = jmin(d1, crate::fast_sqrt::sqrt(u * u + (v - 1.0) * (v - 1.0)));
                let mut square = cir;
                cir = cir.abs() - 0.5;
                square = jmin(
                    square,
                    crate::fast_sqrt::sqrt((u - 1.0) * (u - 1.0) + (v - 1.0) * (v - 1.0)),
                );
                square = jmin(square, crate::fast_sqrt::sqrt(u * u + v * v));
                square = square.abs() - w;
                if (cir < 0.0) ^ (square < 0.0) ^ inv {
                    z2
                } else {
                    z1
                }
            }
        }
        _ => 0.0,
    };
    sx = u1;
    sy = v1;
    *state = [sx, sy, z, z];
    (u1, v1, z)
}

pub(super) fn waves2b_delta(w: crate::scene::Waves2B, ax: f64, ay: f64) -> (f64, f64) {
    let safediv = |q: f64, r: f64| if r < 1.0e-10 { 1.0 / r } else { q / r };
    let sgn = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let csx = safediv(w.unity, w.unity + ax * ax) * w.six + w.scaleinfx;
    let csy = safediv(w.unity, w.unity + ay * ay) * w.siy + w.scaleinfy;
    let wx = crate::fast_sin::sin(
        sgn(ay) * crate::formula::fast_math_pow(ay.abs() + 1.0e-10, w.pwx) * w.freqx,
    );
    let wy = crate::fast_sin::sin(
        sgn(ax) * crate::formula::fast_math_pow(ax.abs() + 1.0e-10, w.pwy) * w.freqy,
    );
    (ax + csx * wx, ay + csy * wy)
}

// Numerical Recipes Chebyshev fit, as evaluated by JWildfire MathLib.erf.
pub(super) fn xerf_component(value: f64, radius_sq: f64) -> f64 {
    if value.abs() >= 2.0 {
        return value / radius_sq;
    }
    let t = 1.0 / (1.0 + 0.5 * value.abs());
    let polynomial = [
        -0.82215223,
        1.48851587,
        -1.13520398,
        0.27886807,
        -0.18628806,
        0.09678418,
        0.37409196,
        1.00002368,
    ]
    .into_iter()
    .fold(0.17087277, |tail, coefficient| coefficient + t * tail);
    let magnitude = 1.0 - t * crate::fast_pow::exp(-value * value - 1.26551223 + t * polynomial);
    if value >= 0.0 {
        magnitude
    } else {
        -magnitude
    }
}

pub(super) fn bwraps7(
    [x, y]: [f64; 2],
    cell: f64,
    space: f64,
    gain: f64,
    [inner, outer]: [f64; 2],
) -> [f64; 2] {
    if cell.abs() < 1.0e-300 {
        return [x, y];
    }
    let radius = 0.5 * (cell / (1.0 + space * space));
    let r2 = radius * radius;
    let cx = ((x / cell).floor() + 0.5) * cell;
    let cy = ((y / cell).floor() + 0.5) * cell;
    let mut u = x - cx;
    let mut v = y - cy;
    if u * u + v * v > r2 {
        return [x, y];
    }
    let g2 = gain * gain + 1.0e-6;
    let max = g2 * radius;
    let max = if max > 2.0 {
        1.0
    } else {
        max * (1.0 / (max * max / 4.0 + 1.0))
    };
    u *= g2;
    v *= g2;
    let scale = (radius / max) / ((u * u + v * v) / 4.0 + 1.0);
    u *= scale;
    v *= scale;
    let r = (u * u + v * v) / r2;
    let theta = inner * (1.0 - r) + outer * r;
    let sin = crate::fast_sin::sin(theta);
    let cos = crate::fast_sin::cos(theta);
    [cx + cos * u + sin * v, cy - sin * u + cos * v]
}

pub(super) fn affine3d(
    [x, y, z]: [f64; 3],
    affine: &crate::scene::Affine3D,
    amount: f64,
) -> [f64; 3] {
    let [sx, sy, sz] = affine.scale;
    let [sin_x, sin_y, sin_z] = affine.sin;
    let [cos_x, cos_y, cos_z] = affine.cos;
    let [tx, ty, tz] = affine.translate;
    // Keep Java's separate shear/no-shear evaluation order; folding the
    // rotations into a matrix would reassociate floating-point operations.
    let (cy_x, sy_x, ry, rz) = if let Some([xy, xz, yx, yz, zx, zy]) = affine.scaled_shear {
        let u = xy * y + xz * z + sx * x;
        let v = yx * x + yz * z + sy * y;
        let w = zx * x + zy * y + sz * z;
        (
            cos_y * u,
            -sin_y * u,
            cos_x * v - sin_x * w,
            sin_x * v + cos_x * w,
        )
    } else {
        (
            cos_y * sx * x,
            -sin_y * sx * x,
            cos_x * sy * y - sin_x * sz * z,
            cos_x * sz * z + sin_x * sy * y,
        )
    };
    let rx = cy_x + sin_y * rz;
    [
        amount * (cos_z * rx - sin_z * ry + tx),
        amount * (sin_z * rx + cos_z * ry + ty),
        amount * (sy_x + cos_y * rz + tz),
    ]
}

pub(super) fn waves22([x, y]: [f64; 2], waves: crate::scene::Waves22, amount: f64) -> [f64; 2] {
    std::array::from_fn(|i| {
        let wave = crate::fast_sin::sin([y, x][i] * waves.frequencies[i]);
        let base = if waves.shift[i] {
            0.5 * (1.0 + wave)
        } else {
            wave
        };
        let offset = pow_signed(base, f64::from(waves.powers[i])) * waves.scales[i];
        amount * ([x, y][i] + offset)
    })
}

// Signed powers used by Hole2 and Waves22.
pub(super) fn pow_signed(base: f64, exponent: f64) -> f64 {
    if exponent == 2.0 {
        return base * base;
    }
    if exponent == 0.0 || exponent == 1.0 || base > 0.0 || base.is_nan() {
        return crate::fast_pow::pow(base, exponent);
    }
    let integer = exponent == exponent.trunc();
    let odd = exponent.abs() < 9_007_199_254_740_992.0 && integer && (exponent as i64 & 1) != 0;
    if base == 0.0 {
        return if exponent < 0.0 {
            if odd {
                1.0 / base
            } else {
                f64::INFINITY
            }
        } else if odd {
            base
        } else {
            0.0
        };
    }
    if base == f64::NEG_INFINITY {
        return if exponent < 0.0 {
            if odd {
                -0.0
            } else {
                0.0
            }
        } else if odd {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if !integer {
        return f64::NAN;
    }
    let result = crate::fast_pow::pow(-base, exponent);
    if odd {
        -result
    } else {
        result
    }
}

pub(super) fn complex_mag_inv(re: f64, im: f64) -> f64 {
    let mag2 = re * re + im * im;
    if mag2 < 1e-100 {
        1.0
    } else {
        1.0 / mag2
    }
}

pub(super) fn java_complex_arg(y: f64, x: f64) -> f64 {
    // Java rounds back into the negative-x quadrant even when the ratio
    // is too large to retain a meaningful correction to pi/2.
    let x_high = (x.abs().to_bits() >> 32) as i32;
    let y_high = (y.abs().to_bits() >> 32) as i32;
    if x < 0.0 && x.is_finite() && y.is_finite() && ((y_high - x_high) >> 20) > 60 {
        return f64::from_bits(std::f64::consts::FRAC_PI_2.to_bits() + 1).copysign(y);
    }
    libm::atan2(y, x)
}

// Complex.AtanH divides first, then takes the regularized complex log.
pub(super) fn complex_atanh(re: f64, im: f64) -> [f64; 2] {
    let dr = -(re - 1.0);
    let di = -im;
    let nr = re + 1.0;
    let inv = complex_mag_inv(dr, di);
    let re = (im * di + nr * dr) * inv;
    let im = (im * dr - nr * di) * inv;
    [
        (0.5 * crate::java_log::log(re * re + im * im + 1e-20)) * 0.5,
        (0.0 + java_complex_arg(im, re)) * 0.5,
    ]
}

pub(super) fn complex_radius(x: f64, y: f64) -> f64 {
    let (mut lo, mut hi) = (x.abs(), y.abs());
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    if lo.is_nan() || hi.is_nan() {
        return if lo.is_infinite() || hi.is_infinite() {
            f64::INFINITY
        } else {
            f64::NAN
        };
    }
    if hi - lo == hi {
        return hi;
    }
    const BIG: f64 = f64::from_bits((1023 + 750) << 52);
    const SMALL: f64 = f64::from_bits((1023 - 750) << 52);
    let scale = if lo > f64::from_bits((1023 + 450) << 52) {
        lo *= SMALL;
        hi *= SMALL;
        BIG
    } else if hi < f64::from_bits((1023 - 450) << 52) {
        lo *= BIG;
        hi *= BIG;
        SMALL
    } else {
        1.0
    };
    scale * crate::fast_sqrt::sqrt(lo * lo + hi * hi)
}

pub(super) fn curl(x: f64, y: f64, c1: f64, c2: f64, amount: f64) -> [f64; 2] {
    let re = 1.0 + c1 * x + c2 * (x * x - y * y);
    let im = c1 * y + 2.0 * c2 * x * y;
    let r = amount / (re * re + im * im);
    [(x * re + y * im) * r, (y * re - x * im) * r]
}

pub(super) fn scry2_radius(x: f64, y: f64, sides: i32, star: f64, circle: f64) -> f64 {
    use crate::fast_sin::{cos, sin};
    use std::f64::consts::{FRAC_PI_2, TAU};
    let turn = TAU / f64::from(sides);
    let (sin_turn, cos_turn) = (sin(turn), cos(turn));
    let star_angle = -FRAC_PI_2 * star;
    let (sin_star, cos_star) = (sin(star_angle), cos(star_angle));
    let mut px = x;
    let mut py = y;
    let mut r = px * cos_star + py.abs() * sin_star;
    for _ in 1..sides {
        [px, py] = [px * cos_turn - py * sin_turn, px * sin_turn + py * cos_turn];
        let next = px * cos_star + py.abs() * sin_star;
        // Math.max propagates NaN, unlike f64::max.
        if r.is_nan() || next.is_nan() {
            return f64::NAN;
        }
        r = r.max(next);
    }
    let angle = FRAC_PI_2 * circle;
    r * cos(angle) + crate::fast_sqrt::sqrt(x * x + y * y) * sin(angle)
}

fn crop_axis(value: f64, min: f64, max: f64, scatter: f64, rng: &mut Marsaglia) -> f64 {
    let span = (max - min) * 0.5 * scatter;
    if value < min {
        min + rng.next() * span
    } else if value > max {
        max - rng.next() * span
    } else {
        value
    }
}

pub(super) fn crop(
    point: [f64; 2],
    bounds: [f64; 4],
    scatter: f64,
    zero: bool,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let [x, y] = point;
    let [left, right, top, bottom] = bounds;
    let (xmin, xmax) = (left.min(right), left.max(right));
    let (ymin, ymax) = (top.min(bottom), top.max(bottom));
    if zero && (x < xmin || x > xmax || y < ymin || y > ymax) {
        return ([0.0, 0.0], true);
    }
    let x = crop_axis(x, xmin, xmax, scatter, rng);
    let y = crop_axis(y, ymin, ymax, scatter, rng);
    ([amount * x, amount * y], false)
}

/// Exact port of JWildfire `org.jwildfire.base.mathlib.Complex` (dark-beam).
#[derive(Clone, Copy)]
pub(super) struct JavaComplex {
    pub(super) re: f64,
    pub(super) im: f64,
}

impl JavaComplex {
    pub(super) fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub(super) fn flip(&mut self) {
        std::mem::swap(&mut self.re, &mut self.im);
    }

    pub(super) fn inc(&mut self) {
        self.re += 1.0;
    }

    pub(super) fn dec(&mut self) {
        self.re -= 1.0;
    }

    pub(super) fn scale(&mut self, mul: f64) {
        self.re *= mul;
        self.im *= mul;
    }

    pub(super) fn sqr(&mut self) {
        let r2 = self.re * self.re - self.im * self.im;
        let i2 = 2.0 * self.re * self.im;
        self.re = r2;
        self.im = i2;
    }

    pub(super) fn add(&mut self, zz: Self) {
        self.re += zz.re;
        self.im += zz.im;
    }

    pub(super) fn mul(&mut self, zz: Self) {
        if zz.im == 0.0 {
            self.scale(zz.re);
            return;
        }
        let r2 = self.re * zz.re - self.im * zz.im;
        let i2 = self.re * zz.im + self.im * zz.re;
        self.re = r2;
        self.im = i2;
    }

    pub(super) fn recip(&mut self) {
        let mi = complex_mag_inv(self.re, self.im);
        self.re *= mi;
        self.im = -self.im * mi;
    }

    pub(super) fn div(&mut self, zz: Self) {
        let r2 = self.im * zz.im + self.re * zz.re;
        let i2 = self.im * zz.re - self.re * zz.im;
        let m2 = complex_mag_inv(zz.re, zz.im);
        self.re = r2 * m2;
        self.im = i2 * m2;
    }

    pub(super) fn sqrt(&mut self) {
        let rad = complex_radius(self.re, self.im);
        let sb = if self.im < 0.0 { -1.0 } else { 1.0 };
        self.im = sb * (0.5 * (rad - self.re)).sqrt();
        self.re = (0.5 * (rad + self.re)).sqrt();
    }

    pub(super) fn log(&mut self) {
        let re = 0.5 * crate::java_log::log(self.re * self.re + self.im * self.im + 1e-20);
        let im = 0.0 + java_complex_arg(self.im, self.re);
        self.re = re;
        self.im = im;
    }

    pub(super) fn exp(&mut self) {
        let r = crate::java_log::exp(self.re);
        let angle = self.im;
        self.re = r * crate::java_log::cos(angle);
        self.im = r * crate::java_log::sin(angle);
    }

    pub(super) fn sinh(&mut self) {
        let e = crate::java_log::exp(self.re);
        let er = 1.0 / e;
        let rr = 0.5 * (e - er);
        let ri = rr + er;
        self.re = crate::java_log::cos(self.im) * rr;
        self.im = crate::java_log::sin(self.im) * ri;
    }

    pub(super) fn cosh(&mut self) {
        let e = crate::java_log::exp(self.re);
        let er = 1.0 / e;
        let rr = 0.5 * (e - er);
        let ri = rr + er;
        self.re = crate::java_log::cos(self.im) * ri;
        self.im = crate::java_log::sin(self.im) * rr;
    }

    pub(super) fn sin(&mut self) {
        self.flip();
        self.sinh();
        self.flip();
    }

    pub(super) fn cos(&mut self) {
        self.flip();
        self.cosh();
        self.flip();
    }

    pub(super) fn atanh(&mut self) {
        let [re, im] = complex_atanh(self.re, self.im);
        self.re = re;
        self.im = im;
    }

    pub(super) fn asinh(&mut self) {
        let mut d = *self;
        d.sqr();
        d.inc();
        d.sqrt();
        self.add(d);
        self.log();
    }

    pub(super) fn acosh(&mut self) {
        let mut d = *self;
        d.sqr();
        d.dec();
        d.sqrt();
        self.add(d);
        self.log();
    }

    pub(super) fn acosech(&mut self) {
        self.recip();
        self.acosh();
    }

    pub(super) fn asech(&mut self) {
        self.recip();
        self.asinh();
    }

    pub(super) fn acoth(&mut self) {
        self.recip();
        self.atanh();
    }

    pub(super) fn atan(&mut self) {
        self.flip();
        self.atanh();
        self.flip();
    }

    pub(super) fn asin(&mut self) {
        self.flip();
        self.asinh();
        self.flip();
    }

    pub(super) fn acos(&mut self) {
        self.flip();
        self.asinh();
        self.flip();
        self.re = (std::f64::consts::PI / 2.0) - self.re;
        self.im = -self.im;
    }
}

#[inline]
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else if b > a {
        b
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_positive() {
            a
        } else {
            b
        }
    } else {
        a
    }
}

#[inline]
fn java_frac(value: f64) -> f64 {
    let trunc = if value < 0.0 {
        value.ceil()
    } else {
        value.floor()
    };
    value - trunc
}

pub(super) fn eval_falloff2(
    f: crate::scene::Falloff2,
    in_x: f64,
    in_y: f64,
    in_z: f64,
    in_color: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], f64) {
    let dx0 = in_x - f.x0;
    let dy0 = in_y - f.y0;
    let dz0 = in_z - f.z0;
    let compute_d = || {
        let mut d = crate::fast_sqrt::sqrt(dx0 * dx0 + dy0 * dy0 + dz0 * dz0);
        if f.invert {
            d = 1.0 - d;
        }
        if d < 0.0 {
            d = 0.0;
        }
        d = (d - f.mindist) * f.rmax;
        if d < 0.0 {
            d = 0.0;
        }
        d
    };
    match f.kind {
        1 => {
            let r_in = crate::fast_sqrt::sqrt(in_x * in_x + in_y * in_y + in_z * in_z) + 1.0e-6;
            let d = compute_d();
            let sigma = crate::fast_ejulia::asin(in_z / r_in) + f.mul_z * rng.next() * d;
            let phi = crate::fast_atan::atan2(in_y, in_x) + f.mul_y * rng.next() * d;
            let r = r_in + f.mul_x * rng.next() * d;
            let sins = crate::fast_sin::sin(sigma);
            let coss = crate::fast_sin::cos(sigma);
            let sinp = crate::fast_sin::sin(phi);
            let cosp = crate::fast_sin::cos(phi);
            let c = java_frac(in_color + f.mul_c * rng.next() * d).abs();
            (
                [
                    amount * (r * coss * cosp),
                    amount * (r * coss * sinp),
                    amount * sins,
                ],
                c,
            )
        }
        2 => {
            let d = compute_d();
            let sigma = d * rng.next() * 2.0 * std::f64::consts::PI;
            let phi = d * rng.next() * std::f64::consts::PI;
            let r = d * rng.next();
            let sins = crate::fast_sin::sin(sigma);
            let coss = crate::fast_sin::cos(sigma);
            let sinp = crate::fast_sin::sin(phi);
            let cosp = crate::fast_sin::cos(phi);
            let c = java_frac(in_color + f.mul_c * rng.next() * d).abs();
            (
                [
                    amount * (in_x + f.mul_x * r * coss * cosp),
                    amount * (in_y + f.mul_y * r * coss * sinp),
                    amount * (in_z + f.mul_z * r * sins),
                ],
                c,
            )
        }
        _ => {
            let d = compute_d();
            let dx = amount * (in_x + f.mul_x * rng.next() * d);
            let dy = amount * (in_y + f.mul_y * rng.next() * d);
            let dz = amount * (in_z + f.mul_z * rng.next() * d);
            let c = java_frac(in_color + f.mul_c * rng.next() * d).abs();
            ([dx, dy, dz], c)
        }
    }
}

pub(super) fn eval_falloff3(
    f: crate::scene::Falloff3,
    in_x: f64,
    in_y: f64,
    in_z: f64,
    in_c: f64,
    rng: &mut Marsaglia,
) -> [f64; 4] {
    const M_E: f64 = std::f64::consts::E;
    const M_2PI: f64 = 2.0 * std::f64::consts::PI;
    const EPSILON: f64 = 0.00000001;
    let rx = rng.next() - 0.5;
    let ry = rng.next() - 0.5;
    let rz = rng.next() - 0.5;
    let rc = rng.next() - 0.5;

    let radius = match f.blur_shape {
        1 => java_max(
            (in_x - f.center_x).abs(),
            java_max((in_y - f.center_y).abs(), (in_z - f.center_z).abs()),
        ),
        _ => {
            let dx = in_x - f.center_x;
            let dy = in_y - f.center_y;
            let dz = in_z - f.center_z;
            crate::fast_sqrt::sqrt(dx * dx + dy * dy + dz * dz)
        }
    };
    let base = if f.invert_distance {
        java_max(1.0 - radius, 0.0)
    } else {
        java_max(radius, 0.0)
    };
    let dist = java_max((base - f.min_distance) * f.r_max, 0.0);

    match f.blur_type {
        1 => {
            if in_x == 0.0 && in_y == 0.0 && in_z == 0.0 {
                return [in_x, in_y, in_z, in_c];
            }
            let r_in = crate::fast_sqrt::sqrt(in_x * in_x + in_y * in_y + in_z * in_z);
            let a = f.mul_y * dist + f.alpha * dist / crate::fast_sqrt::sqrt(f.r_max);
            let b = f.mul_z * dist;
            let sigma = crate::fast_ejulia::asin(in_z / r_in) + b * rz;
            let phi = crate::fast_atan::atan2(in_y, in_x) + a * ry;
            let r = r_in + f.mul_x * rx * dist;
            let sigma_s = crate::fast_sin::sin(sigma);
            let sigma_c = crate::fast_sin::cos(sigma);
            let phi_s = crate::fast_sin::sin(phi);
            let phi_c = crate::fast_sin::cos(phi);
            [
                r * sigma_c * phi_c,
                r * sigma_c * phi_s,
                r * sigma_s,
                in_c + f.mul_c * rc * dist,
            ]
        }
        2 => {
            let sgnd = |x: f64| if x < 0.0 { -1.0 } else { 1.0 };
            let log_scale = |x: f64| {
                if x == 0.0 {
                    0.0
                } else {
                    crate::java_log::log((x.abs() + 1.0) * M_E) * sgnd(x) / M_E
                }
            };
            let log_map = |x: f64| {
                if x == 0.0 {
                    0.0
                } else {
                    (M_E + crate::java_log::log(x * M_E)) / 4.0 * sgnd(x)
                }
            };
            let coeff = if f.r_max <= EPSILON {
                dist
            } else {
                dist + f.alpha * (log_map(dist) - dist)
            };
            [
                in_x + log_map(f.mul_x) * log_scale(rx) * coeff,
                in_y + log_map(f.mul_y) * log_scale(ry) * coeff,
                in_z + log_map(f.mul_z) * log_scale(rz) * coeff,
                in_c + log_map(f.mul_c) * log_scale(rc) * coeff,
            ]
        }
        _ => {
            let sigma = dist * ry * M_2PI;
            let phi = dist * rz * std::f64::consts::PI;
            let rad = dist * rx;
            let sigma_s = crate::fast_sin::sin(sigma);
            let sigma_c = crate::fast_sin::cos(sigma);
            let phi_s = crate::fast_sin::sin(phi);
            let phi_c = crate::fast_sin::cos(phi);
            [
                in_x + f.mul_x * rad * sigma_c * phi_c,
                in_y + f.mul_y * rad * sigma_c * phi_s,
                in_z + f.mul_z * rad * sigma_s,
                in_c + f.mul_c * dist * rc,
            ]
        }
    }
}
