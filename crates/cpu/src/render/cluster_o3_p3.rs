// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::Marsaglia;
use crate::scene::{DcDModulus, Intersection, PostHeat, XTrb};
use std::f64::consts::{FRAC_1_PI, FRAC_PI_2, FRAC_PI_4, PI, TAU};

const SMALL_EPSILON: f64 = 1.0e-300;
const EPSILON: f64 = 0.00000001;

#[inline]
fn fast_round(val: f64) -> f64 {
    ((val + 0.5).floor() as i64) as f64
}

pub(crate) fn jacobi_elliptic(uu: f64, emmc: f64) -> [f64; 3] {
    const CA: f64 = 0.0003;
    let mut sn;
    let mut cn;
    let mut dn;
    let mut em = [0.0; 13];
    let mut en = [0.0; 13];
    let mut emc = emmc;
    let mut u = uu;
    if emc != 0.0 {
        let bo = emc < 0.0;
        let mut d = 0.0;
        if bo {
            d = 1.0 - emc;
            emc = -emc / d;
            d = crate::fast_sqrt::sqrt(d);
            u *= d;
        }
        let mut a = 1.0;
        dn = 1.0;
        let mut c = 0.0;
        let mut last = 0usize;
        for i in 0..8 {
            last = i;
            em[i] = a;
            emc = crate::fast_sqrt::sqrt(emc);
            en[i] = emc;
            c = 0.5 * (a + emc);
            if (a - emc).abs() <= CA * a {
                break;
            }
            emc *= a;
            a = c;
        }
        u *= c;
        sn = crate::fast_sin::sin(u);
        cn = crate::fast_sin::cos(u);
        if sn != 0.0 {
            a = cn / sn;
            c *= a;
            for ii in (0..=last).rev() {
                let b = em[ii];
                a *= c;
                c *= dn;
                dn = (en[ii] + a) / (b + a);
                a = c / b;
            }
            a = 1.0 / crate::fast_sqrt::sqrt(c * c + 1.0);
            sn = if sn < 0.0 { -a } else { a };
            cn = c * sn;
        }
        if bo {
            std::mem::swap(&mut dn, &mut cn);
            sn /= d;
        }
    } else {
        cn = 1.0 / crate::fast_ejulia::cosh(u);
        dn = cn;
        sn = crate::dragon_tanh::tanh(u);
    }
    [sn, cn, dn]
}

pub(crate) fn jac_cn([ax, ay]: [f64; 2], k: f64, amount: f64) -> [f64; 2] {
    let [sn_x, cn_x, dn_x] = jacobi_elliptic(ax, k);
    let [sn_y, cn_y, dn_y] = jacobi_elliptic(ay, 1.0 - k);
    let num_x = cn_x * cn_y;
    let num_y = -dn_x * sn_x * dn_y * sn_y;
    let denom = (sn_x * sn_x) * (sn_y * sn_y) * k + (cn_y * cn_y);
    let denom = amount / (SMALL_EPSILON + denom);
    [denom * num_x, denom * num_y]
}

pub(super) fn xtrb([ax, ay]: [f64; 2], p: XTrb, amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let hex = |al: f64, be: f64, ga: f64, rng: &mut Marsaglia| -> [f64; 2] {
        let r = rng.next();
        if be < al {
            if ga < be {
                let (de1, ga1) = if r >= p.width3 {
                    (p.width * be, p.width * ga)
                } else {
                    let ga1 = p.width1 * ga + p.width2 * p.hc * ga / be;
                    let de1 = p.width1 * be + p.width2 * p.s2ab * (3.0 - ga / be);
                    (de1, ga1)
                };
                [p.s2a - p.ba * de1 - p.ca * ga1, de1]
            } else if ga < al {
                let (de1, ga1) = if r >= p.width3 {
                    (p.width * be, p.width * ga)
                } else {
                    let de1 = p.width1 * be + p.width2 * p.hb * be / ga;
                    let ga1 = p.width1 * ga + p.width2 * p.s2ac * (3.0 - be / ga);
                    (de1, ga1)
                };
                [p.s2a - p.ba * de1 - p.ca * ga1, de1]
            } else if r >= p.width3 {
                [p.width * al, p.width * be]
            } else {
                let be1 = p.width1 * be + p.width2 * p.hb * be / al;
                let al1 = p.width1 * al + p.width2 * p.s2ac * (3.0 - be / al);
                [al1, be1]
            }
        } else if ga < al {
            let (de1, ga1) = if r >= p.width3 {
                (p.width * al, p.width * ga)
            } else {
                let ga1 = p.width1 * ga + p.width2 * p.hc * ga / al;
                let de1 = p.width1 * al + p.width2 * p.s2ab * (3.0 - ga / al);
                (de1, ga1)
            };
            [de1, p.s2b - p.ab * de1 - p.cb * ga1]
        } else if ga < be {
            let (de1, ga1) = if r >= p.width3 {
                (p.width * al, p.width * ga)
            } else {
                let de1 = p.width1 * al + p.width2 * p.ha * al / ga;
                let ga1 = p.width1 * ga + p.width2 * p.s2bc * (3.0 - al / ga);
                (de1, ga1)
            };
            [de1, p.s2b - p.ab * de1 - p.cb * ga1]
        } else if r >= p.width3 {
            [p.width * al, p.width * be]
        } else {
            let al1 = p.width1 * al + p.width2 * p.ha * al / be;
            let be1 = p.width1 * be + p.width2 * p.s2bc * (3.0 - al / be);
            [al1, be1]
        }
    };

    let mut alpha = ay + p.radius;
    let mut beta = ax * p.sin_c - ay * p.cos_c + p.radius;
    let m = (alpha / p.s2a).floor() as i32;
    let offset_al = alpha - f64::from(m) * p.s2a;
    let n = (beta / p.s2b).floor() as i32;
    let offset_be = beta - f64::from(n) * p.s2b;
    let offset_ga = p.s2c - p.ac * offset_al - p.bc * offset_be;

    if offset_ga > 0.0 {
        [alpha, beta] = hex(offset_al, offset_be, offset_ga, rng);
    } else {
        let [al1, be1] = hex(p.s2a - offset_al, p.s2b - offset_be, -offset_ga, rng);
        alpha = p.s2a - al1;
        beta = p.s2b - be1;
    }
    alpha += f64::from(m) * p.s2a;
    beta += f64::from(n) * p.s2b;

    let inx = (beta - p.radius + (alpha - p.radius) * p.cos_c) / p.sin_c;
    let iny = alpha - p.radius;
    let angle = (crate::fast_atan::atan2(iny, inx)
        + TAU * f64::from(rng.random_int(i32::MAX) % p.abs_n))
        / f64::from(p.power);
    let r = amount * crate::formula::fast_math_pow(inx * inx + iny * iny, p.c_n);
    let sina = crate::fast_sin::sin(angle);
    let cosa = crate::fast_sin::cos(angle);
    [amount * (r * cosa), amount * (r * sina)]
}

pub(crate) fn squarize([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let s = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let mut a = crate::fast_atan::atan2(ay, ax);
    if a < 0.0 {
        a += TAU;
    }
    let p = 4.0 * s * a * FRAC_1_PI;
    if p <= s {
        [amount * s, amount * p]
    } else if p <= 3.0 * s {
        [amount * (2.0 * s - p), amount * s]
    } else if p <= 5.0 * s {
        [-amount * s, amount * (4.0 * s - p)]
    } else if p <= 7.0 * s {
        [-amount * (6.0 * s - p), -amount * s]
    } else {
        [amount * s, -amount * (8.0 * s - p)]
    }
}

pub(super) fn dc_dmodulus(
    [ax, ay]: [f64; 2],
    p: DcDModulus,
    amount: f64,
    old_color: &mut f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], f64) {
    let xr = 2.0 * p.x;
    let yr = 2.0 * p.y;
    let p2 = p.coscos / (p.coscos + p.sinsin);
    let p1 = p.sinsin / (p.coscos + p.sinsin);
    let xnew = if ax > p.x {
        -p.x + (ax + p.x) % xr
    } else if ax < -p.x {
        p.x - (p.x - ax) % xr
    } else {
        ax
    };
    let ynew = if ay > p.y {
        -p.y + (ay + p.y) % yr
    } else if ay < -p.y {
        p.y - (p.y - ay) % yr
    } else {
        ay
    };
    let c11 = (1.0 + p.speed1) / 2.0;
    let c12 = p.color1 * (1.0 - p.speed1) / 2.0;
    let c21 = (1.0 + p.speed2) / 2.0;
    let c22 = p.color2 * (1.0 - p.speed2) / 2.0;
    let draw = rng.next();
    let (mut xt, mut yt, new_color) = if p.angle <= 45.0 {
        if draw < p2 {
            (
                xnew * p.coscos + ynew * p.sincos + p.x,
                -xnew * p.sincos + ynew * p.coscos - p.y,
                *old_color * c11 + c12,
            )
        } else {
            (
                xnew * p.sincos + ynew * p.sinsin,
                -xnew * p.sinsin + ynew * p.sincos,
                *old_color * c21 + c22,
            )
        }
    } else if draw < p1 {
        (
            xnew * p.sincos + ynew * p.sinsin,
            -xnew * p.sinsin + ynew * p.sincos,
            *old_color * c21 + c22,
        )
    } else {
        (
            xnew * p.coscos + ynew * p.sincos + p.x,
            -xnew * p.sincos + ynew * p.coscos - p.y,
            *old_color * c11 + c12,
        )
    };
    xt += p.shiftx;
    yt += p.shifty;
    let delta = if !p.square {
        [amount * xt, amount * yt]
    } else {
        let dx = if xt > p.x {
            amount * (-p.x + (xt + p.x) % xr)
        } else if xt < -p.x {
            amount * (p.x - (p.x - xt) % xr)
        } else {
            amount * xt
        };
        let dy = if yt > p.y {
            amount * (-p.y + (yt + p.y) % yr)
        } else if yt < -p.y {
            amount * (p.y - (p.y - yt) % yr)
        } else {
            amount * yt
        };
        [dx, dy]
    };
    *old_color = new_color;
    (delta, new_color % 1.0)
}

pub(super) fn intersection([ax, ay]: [f64; 2], p: Intersection, rng: &mut Marsaglia) -> [f64; 2] {
    let xr1 = p.xmod2 * p.xmod1;
    let yr1 = p.ymod2 * p.ymod1;
    if rng.next() < 0.5 {
        let x = if rng.next() < 0.5 {
            p.xwidth
        } else {
            -p.xwidth
        };
        let dx = p.xtilesize * (ax + fast_round(x * crate::java_log::log(rng.next())));
        let dy = if ay > p.xmod1 {
            p.xheight * (-p.xmod1 + (ay + p.xmod1) % xr1)
        } else if ay < -p.xmod1 {
            p.xheight * (p.xmod1 - (p.xmod1 - ay) % xr1)
        } else {
            p.xheight * ay
        };
        [dx, dy]
    } else {
        let y = if rng.next() < 0.5 {
            p.yheight
        } else {
            -p.yheight
        };
        let dy = p.ytilesize * (ay + fast_round(y * crate::java_log::log(rng.next())));
        let dx = if ax > p.ymod1 {
            p.ywidth * (-p.ymod1 + (ax + p.ymod1) % yr1)
        } else if ax < -p.ymod1 {
            p.ywidth * (p.ymod1 - (p.ymod1 - ax) % yr1)
        } else {
            p.ywidth * ax
        };
        [dx, dy]
    }
}

pub(crate) fn linear_t3d([ax, ay, az]: [f64; 3], [px, py, pz]: [f64; 3], amount: f64) -> [f64; 3] {
    let sgn = |v: f64| if v > 0.0 { 1.0 } else { -1.0 };
    [
        sgn(ax) * crate::formula::fast_math_pow(ax.abs(), px) * amount,
        sgn(ay) * crate::formula::fast_math_pow(ay.abs(), py) * amount,
        sgn(az) * crate::formula::fast_math_pow(az.abs(), pz) * amount,
    ]
}

pub(super) fn starblur(power: i32, range: f64, amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let alpha0 = PI / f64::from(power);
    let length =
        crate::fast_sqrt::sqrt(1.0 + range * range - 2.0 * range * crate::fast_sin::cos(alpha0));
    let alpha = crate::fast_ejulia::asin(crate::fast_sin::sin(alpha0) * range / length);
    let mut f = rng.next() * f64::from(power) * 2.0;
    let angle = f.trunc();
    f -= angle;
    let x = f * length;
    let mut z = crate::fast_sqrt::sqrt(1.0 + x * x - 2.0 * x * crate::fast_sin::cos(alpha));
    let ai = angle as i32;
    let delta = crate::fast_ejulia::asin(crate::fast_sin::sin(alpha) * x / z);
    let angle = if ai % 2 == 0 {
        TAU / f64::from(power) * f64::from(ai / 2) + delta
    } else {
        TAU / f64::from(power) * f64::from(ai / 2) - delta
    };
    z *= crate::fast_sqrt::sqrt(rng.next());
    let ang = angle - FRAC_PI_2;
    let s = crate::fast_sin::sin(ang);
    let c = crate::fast_sin::cos(ang);
    [amount * z * c, amount * z * s]
}

pub(crate) fn circlize2([ax, ay]: [f64; 2], hole: f64, amount: f64) -> [f64; 2] {
    let absx = ax.abs();
    let absy = ay.abs();
    let (side, perimeter) = if absx >= absy {
        let p = if ax >= absy {
            absx + ay
        } else {
            5.0 * absx - ay
        };
        (absx, p)
    } else {
        let p = if ay >= absx {
            3.0 * absy - ax
        } else {
            7.0 * absy + ax
        };
        (absy, p)
    };
    let r = amount * (side + hole);
    let a = FRAC_PI_4 * perimeter / side - FRAC_PI_4;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    [r * cosa, r * sina]
}

pub(crate) fn murl([ax, ay]: [f64; 2], c: f64, power: i32, amount: f64) -> [f64; 2] {
    let mut c_eff = c;
    if power != 1 {
        c_eff /= f64::from(power) - 1.0;
    }
    let p2 = f64::from(power) / 2.0;
    let vp = amount * (c_eff + 1.0);
    let a = crate::fast_atan::atan2(ay, ax) * f64::from(power);
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let r = c_eff * crate::formula::fast_math_pow(ax * ax + ay * ay, p2);
    let re = r * cosa + 1.0;
    let im = r * sina;
    let rl = vp / (re * re + im * im);
    [rl * (ax * re + ay * im), rl * (ay * re - ax * im)]
}

pub(super) fn boarders2_point(
    [ax, ay]: [f64; 2],
    c: f64,
    left: f64,
    right: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut bc = c.abs();
    let mut cl = left.abs();
    let mut cr = right.abs();
    if bc == 0.0 {
        bc = EPSILON;
    }
    if cl == 0.0 {
        cl = EPSILON;
    }
    if cr == 0.0 {
        cr = EPSILON;
    }
    cl *= bc;
    cr = bc + bc * cr;

    let round_x = ax.round_ties_even();
    let round_y = ay.round_ties_even();
    let offset_x = ax - round_x;
    let offset_y = ay - round_y;
    if rng.next() >= cr {
        [
            amount * (offset_x * bc + round_x),
            amount * (offset_y * bc + round_y),
        ]
    } else if offset_x.abs() >= offset_y.abs() {
        if offset_x >= 0.0 {
            [
                amount * (offset_x * bc + round_x + cl),
                amount * (offset_y * bc + round_y + cl * offset_y / offset_x),
            ]
        } else {
            [
                amount * (offset_x * bc + round_x - cl),
                amount * (offset_y * bc + round_y - cl * offset_y / offset_x),
            ]
        }
    } else if offset_y >= 0.0 {
        [
            amount * (offset_x * bc + round_x + offset_x / offset_y * cl),
            amount * (offset_y * bc + round_y + cl),
        ]
    } else {
        [
            amount * (offset_x * bc + round_x - offset_x / offset_y * cl),
            amount * (offset_y * bc + round_y - cl),
        ]
    }
}

pub(crate) fn handkerchief([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let angle = crate::fast_atan::atan2(ax, ay);
    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    [
        amount * (crate::fast_sin::sin(angle + r) * r),
        amount * (crate::fast_sin::cos(angle - r) * r),
    ]
}

pub(super) fn rays2([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let t = ax * ax + ay * ay;
    let u = 1.0
        / crate::fast_sin::cos((t + SMALL_EPSILON) * crate::fast_tan::tan(1.0 / t + SMALL_EPSILON));
    [(amount / 10.0) * u * t / ax, (amount / 10.0) * u * t / ay]
}

pub(crate) fn ortho([ax, ay]: [f64; 2], in_p: f64, out_p: f64, amount: f64) -> [f64; 2] {
    let r = ax * ax + ay * ay;
    if r < 1.0 {
        if ax >= 0.0 {
            let xo = (r + 1.0) / (2.0 * ax);
            let ro = crate::fast_sqrt::sqrt((ax - xo) * (ax - xo) + ay * ay);
            let theta = crate::fast_atan::atan2(1.0, ro);
            let a = (in_p * theta + crate::fast_atan::atan2(ay, xo - ax) + theta) % (2.0 * theta)
                - theta;
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            [amount * (xo - c * ro), amount * s * ro]
        } else {
            let xo = -(r + 1.0) / (2.0 * ax);
            let ro = crate::fast_sqrt::sqrt((-ax - xo) * (-ax - xo) + ay * ay);
            let theta = crate::fast_atan::atan2(1.0, ro);
            let a = (in_p * theta + crate::fast_atan::atan2(ay, xo + ax) + theta) % (2.0 * theta)
                - theta;
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            [-amount * (xo - c * ro), amount * s * ro]
        }
    } else {
        let r_inv = 1.0 / crate::fast_sqrt::sqrt(r);
        let ta = crate::fast_atan::atan2(ay, ax);
        let ts = crate::fast_sin::sin(ta);
        let tc = crate::fast_sin::cos(ta);
        let x = r_inv * tc;
        let y = r_inv * ts;
        if x >= 0.0 {
            let xo = (x * x + y * y + 1.0) / (2.0 * x);
            let ro = crate::fast_sqrt::sqrt((x - xo) * (x - xo) + y * y);
            let theta = crate::fast_atan::atan2(1.0, ro);
            let a = (out_p * theta + crate::fast_atan::atan2(y, xo - x) + theta) % (2.0 * theta)
                - theta;
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            let nx = xo - c * ro;
            let ny = s * ro;
            let ta = crate::fast_atan::atan2(ny, nx);
            let ts = crate::fast_sin::sin(ta);
            let tc = crate::fast_sin::cos(ta);
            let nr = 1.0 / crate::fast_sqrt::sqrt(nx * nx + ny * ny);
            [amount * nr * tc, amount * nr * ts]
        } else {
            let xo = -(x * x + y * y + 1.0) / (2.0 * x);
            let ro = crate::fast_sqrt::sqrt((-x - xo) * (-x - xo) + y * y);
            let theta = crate::fast_atan::atan2(1.0, ro);
            let a = (out_p * theta + crate::fast_atan::atan2(y, xo + x) + theta) % (2.0 * theta)
                - theta;
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            let nx = xo - c * ro;
            let ny = s * ro;
            let ta = crate::fast_atan::atan2(ny, nx);
            let ts = crate::fast_sin::sin(ta);
            let tc = crate::fast_sin::cos(ta);
            let nr = 1.0 / crate::fast_sqrt::sqrt(nx * nx + ny * ny);
            [-amount * nr * tc, amount * nr * ts]
        }
    }
}

pub(crate) fn cylinder_apo([ax, ay]: [f64; 2], amount: f64) -> [f64; 3] {
    [
        amount * crate::fast_sin::sin(ax),
        amount * ay,
        amount * crate::fast_sin::cos(ax),
    ]
}

pub(crate) fn hyperbolic([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay) + SMALL_EPSILON;
    let sin_a = ax / r;
    let cos_a = ay / r;
    [amount * sin_a / r, amount * cos_a * r]
}

pub(crate) fn tanh_var([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let tanhsin = crate::fast_sin::sin(2.0 * ay);
    let tanhcos = crate::fast_sin::cos(2.0 * ay);
    let tanhsinh = crate::fast_ejulia::sinh(2.0 * ax);
    let tanhcosh = crate::fast_ejulia::cosh(2.0 * ax);
    let d = tanhcos + tanhcosh;
    if d == 0.0 {
        return None;
    }
    let tanhden = 1.0 / d;
    Some([amount * tanhden * tanhsinh, amount * tanhden * tanhsin])
}

pub(crate) fn e_swirl([ax, ay]: [f64; 2], in_p: f64, out_p: f64, amount: f64) -> [f64; 2] {
    let sqrt_safe = |x: f64| {
        if x <= 0.0 {
            0.0
        } else {
            crate::fast_sqrt::sqrt(x)
        }
    };
    let tmp = ay * ay + ax * ax + 1.0;
    let tmp2 = 2.0 * ax;
    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
    if xmax < 1.0 {
        xmax = 1.0;
    }
    let mu = crate::java_log::log(
        crate::fast_sqrt::sqrt(crate::formula::fast_math_pow(xmax, 2.0) - 1.0) + xmax,
    );
    let t = (ax / xmax).clamp(-1.0, 1.0);
    let mut nu = crate::fast_ejulia::acos(t);
    if ay < 0.0 {
        nu *= -1.0;
    }
    nu = nu + mu * out_p + in_p / mu;
    let sinhmu = crate::fast_ejulia::sinh(mu);
    let coshmu = crate::fast_ejulia::cosh(mu);
    let sinnu = crate::fast_sin::sin(nu);
    let cosnu = crate::fast_sin::cos(nu);
    [amount * coshmu * cosnu, amount * sinhmu * sinnu]
}

pub(crate) fn butterfly_3d([ax, ay]: [f64; 2], amount: f64) -> [f64; 3] {
    let wx = amount * 1.3029400317411198;
    let y2 = ay * 2.0;
    let r = wx * crate::fast_sqrt::sqrt((ay * ax).abs() / (SMALL_EPSILON + ax * ax + y2 * y2));
    [
        r * ax,
        r * y2,
        r * y2.abs() * crate::fast_sqrt::sqrt(ax * ax + ay * ay) / 4.0,
    ]
}

pub(crate) fn sphere_nja(
    [ax, ay, az]: [f64; 3],
    [sx, sy, sz]: [f64; 3],
    stretch: f64,
    amount: f64,
    var: &mut [f64; 3],
) {
    let ix = ax - sx;
    let iy = ay - sy;
    let iz = az - sz;
    let ini_sqrt = crate::fast_sqrt::sqrt(ix * ix + iy * iy) + SMALL_EPSILON;
    let t = ini_sqrt / stretch - PI / 2.0;
    let r = crate::fast_sin::cos(t) * amount;
    let z = crate::fast_sin::sin(t) * amount;
    var[0] += r * (ix / ini_sqrt);
    var[1] += r * (iy / ini_sqrt);
    var[2] += z;
    var[0] += r * iz * (ix / ini_sqrt);
    var[1] += r * iz * (iy / ini_sqrt);
    var[2] += iz * z / (r * r + z * z);
    var[0] += sx;
    var[1] += sy;
    var[2] += sz;
}

pub(crate) fn post_heat([vx, vy, vz]: [f64; 3], p: PostHeat, amount: f64) -> [f64; 3] {
    let tx = if p.theta_period == 0.0 {
        0.0
    } else {
        1.0 / p.theta_period
    };
    let px = if p.phi_period == 0.0 {
        0.0
    } else {
        1.0 / p.phi_period
    };
    let rx = if p.r_period == 0.0 {
        0.0
    } else {
        1.0 / p.r_period
    };
    let at = amount * p.theta_amp;
    let bt = TAU * tx;
    let ct = p.theta_phase * tx;
    let ap = amount * p.phi_amp;
    let bp = TAU * px;
    let cp = p.phi_phase * px;
    let ar = amount * p.r_amp;
    let br = TAU * rx;
    let cr = p.r_phase * rx;

    let mut r = crate::fast_sqrt::sqrt(vx * vx + vy * vy + vz * vz);
    let atant = crate::fast_atan::atan2(vy, vx);
    r += ar * crate::fast_sin::sin(br * r + cr);
    let sint_in = at * crate::fast_sin::sin(bt * r + ct) + atant;
    let cost = crate::fast_sin::cos(sint_in);
    let sint = crate::fast_sin::sin(sint_in);
    let acosp = if r != 0.0 { vz / r } else { 0.0 };
    let sinp_in = ap * crate::fast_sin::sin(bp * r + cp) + crate::fast_ejulia::acos(acosp);
    let cosp = crate::fast_sin::cos(sinp_in);
    let sinp = crate::fast_sin::sin(sinp_in);
    [r * cost * sinp, r * sint * sinp, r * cosp]
}

pub(crate) fn target([ax, ay]: [f64; 2], even: f64, odd: f64, size: f64) -> [f64; 2] {
    let t_size_2 = 0.5 * size;
    let mut a = crate::fast_atan::atan2(ay, ax);
    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let mut t = crate::java_log::log(r);
    if t < 0.0 {
        t -= t_size_2;
    }
    t = t.abs() % size;
    if t < t_size_2 {
        a += even;
    } else {
        a += odd;
    }
    let s = crate::fast_sin::sin(a);
    let c = crate::fast_sin::cos(a);
    [r * c, r * s]
}

pub(crate) fn asteria(
    [ax, ay]: [f64; 2],
    alpha: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let sina = crate::fast_sin::sin(PI * alpha);
    let cosa = crate::fast_sin::cos(PI * alpha);
    let x0 = amount * ax;
    let y0 = amount * ay;
    let r = x0 * x0 + y0 * y0;
    let xx = (x0.abs() - 1.0) * (x0.abs() - 1.0);
    let yy = (y0.abs() - 1.0) * (y0.abs() - 1.0);
    let r2 = crate::fast_sqrt::sqrt(yy + xx);
    let in1 = r < 1.0;
    let out2 = r2 < 1.0;
    let use_linear = if in1 && out2 { rng.next() > 0.35 } else { !in1 };
    if use_linear {
        [x0, y0]
    } else {
        let rx = x0 * cosa - y0 * sina;
        let ry = x0 * sina + y0 * cosa;
        let t = -ry.abs() + 1.0;
        let nx = rx / crate::fast_sqrt::sqrt(1.0 - ry * ry)
            * (1.0 - crate::fast_sqrt::sqrt(1.0 - t * t));
        [nx * cosa + ry * sina, -nx * sina + ry * cosa]
    }
}

pub(super) fn glynn_sim3(
    [ax, ay]: [f64; 2],
    radius: f64,
    thickness: f64,
    contrast: f64,
    pow: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let radius1 = radius + thickness;
    let radius2 = (radius * radius) / radius1;
    let gamma = radius1 / (radius1 + radius2);
    let abs_pow = pow.abs();
    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let alpha = radius / r;
    if r < radius1 {
        let phi = TAU * rng.next();
        let sin_phi = crate::fast_sin::sin(phi);
        let cos_phi = crate::fast_sin::cos(phi);
        let cr = if rng.next() < gamma { radius1 } else { radius2 };
        [amount * (cr * cos_phi), amount * (cr * sin_phi)]
    } else if rng.next() > contrast * crate::formula::fast_math_pow(alpha, abs_pow) {
        [amount * ax, amount * ay]
    } else {
        [amount * alpha * alpha * ax, amount * alpha * alpha * ay]
    }
}

pub(super) fn juliaq(
    [ax, ay]: [f64; 2],
    power: i32,
    divisor: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let pf = f64::from(power);
    let half_inv_power = 0.5 * f64::from(divisor) / pf;
    let inv_power = f64::from(divisor) / pf;
    let inv_power_2pi = TAU / pf;
    let a = crate::fast_atan::atan2(ay, ax) * inv_power
        + f64::from(rng.random_int(i32::MAX)) * inv_power_2pi;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let r = amount * crate::formula::fast_math_pow(ax * ax + ay * ay, half_inv_power);
    [r * cosa, r * sina]
}

pub(crate) fn escher([ax, ay]: [f64; 2], beta: f64, amount: f64) -> [f64; 2] {
    let a = crate::fast_atan::atan2(ay, ax);
    let lnr = 0.5 * crate::java_log::log(ax * ax + ay * ay);
    let seb = crate::fast_sin::sin(beta);
    let ceb = crate::fast_sin::cos(beta);
    let vc = 0.5 * (1.0 + ceb);
    let vd = 0.5 * seb;
    let m = amount * crate::fast_ejulia::exp(vc * lnr - vd * a);
    let n = vc * a + vd * lnr;
    [m * crate::fast_sin::cos(n), m * crate::fast_sin::sin(n)]
}
