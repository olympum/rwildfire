// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::{JavaRandom, Marsaglia};
use crate::scene::{Grid3DWf, PlaneWf, Ripple, Synth};
use std::collections::HashMap;
use std::f64::consts::{FRAC_2_PI, FRAC_PI_2, PI, TAU};

const SMALL_EPSILON: f64 = 1.0e-300;
const EPSILON: f64 = 0.00000001;
const MAX_GRID3D_SPREAD_ENTRIES: usize = 524_288;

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

type SpreadCache = Option<(JavaRandom, HashMap<(i32, i32, i32), f64>)>;

pub(super) struct Grid3DWfState {
    size: SpreadCache,
    alpha: SpreadCache,
    beta: SpreadCache,
    gamma: SpreadCache,
}

impl Grid3DWfState {
    pub(super) fn new(g: Grid3DWf) -> Self {
        let mk = |spread: f64| {
            if spread > EPSILON {
                Some((JavaRandom::new(123), HashMap::new()))
            } else {
                None
            }
        };
        Self {
            size: mk(g.size_spread),
            alpha: mk(g.alpha_spread),
            beta: mk(g.beta_spread),
            gamma: mk(g.gamma_spread),
        }
    }

    fn lookup(
        slot: &mut SpreadCache,
        spread: f64,
        key: (i32, i32, i32),
    ) -> Result<f64, &'static str> {
        let Some((jrng, map)) = slot.as_mut() else {
            return Ok(0.0);
        };
        if let Some(&val) = map.get(&key) {
            return Ok(val);
        }
        if map.len() >= MAX_GRID3D_SPREAD_ENTRIES {
            return Err("grid3d_wf spread cache exceeded limit");
        }
        let val = -jrng.next_double() * spread + spread;
        map.insert(key, val);
        Ok(val)
    }
}

pub(super) fn eval_grid3d_wf(
    g: Grid3DWf,
    state: Option<&mut Grid3DWfState>,
    in_p: [f64; 3],
    rng: &mut Marsaglia,
) -> Result<([f64; 3], Option<f64>), &'static str> {
    let cxn = (in_p[0] / g.size) as i32;
    let cyn = (in_p[1] / g.size) as i32;
    let czn = (in_p[2] / g.size) as i32;
    let key = (cxn, cyn, czn);
    let mut state = state;
    let size_spread = if let Some(st) = state.as_deref_mut() {
        Grid3DWfState::lookup(&mut st.size, g.size_spread, key)?
    } else {
        0.0
    };
    let sizescl = g.spacing * (g.size + size_spread * 0.1);
    let (mut dx, mut dy, mut dz) = (0.0, 0.0, 0.0);
    let mut next_color = None;
    match rng.random_int(3) {
        0 => {
            let left = rng.next() < 0.5;
            dx = sizescl * if left { -0.5 } else { 0.5 };
            dy = sizescl * (rng.next() - 0.5);
            dz = sizescl * (rng.next() - 0.5);
            next_color = Some(if left { g.c[0] } else { g.c[1] });
        }
        1 => {
            let top = rng.next() < 0.5;
            dx = sizescl * (rng.next() - 0.5);
            dy = sizescl * if top { -0.5 } else { 0.5 };
            dz = sizescl * (rng.next() - 0.5);
            next_color = Some(if top { g.c[2] } else { g.c[3] });
        }
        2 => {
            let front = rng.next() < 0.5;
            dx = sizescl * (rng.next() - 0.5);
            dy = sizescl * (rng.next() - 0.5);
            dz = sizescl * if front { -0.5 } else { 0.5 };
            next_color = Some(if front { g.c[4] } else { g.c[5] });
        }
        _ => {}
    }
    if g.do_rotate {
        let (a_sp, b_sp, g_sp) = if let Some(st) = state {
            (
                Grid3DWfState::lookup(&mut st.alpha, g.alpha_spread, key)?,
                Grid3DWfState::lookup(&mut st.beta, g.beta_spread, key)?,
                Grid3DWfState::lookup(&mut st.gamma, g.gamma_spread, key)?,
            )
        } else {
            (0.0, 0.0, 0.0)
        };
        let a = g.alpha + a_sp;
        let b = g.beta + b_sp;
        let gm = g.gamma + g_sp;
        let sina = crate::fast_sin::sin(a);
        let cosa = crate::fast_sin::cos(a);
        let sinb = crate::fast_sin::sin(b);
        let cosb = crate::fast_sin::cos(b);
        let sing = crate::fast_sin::sin(gm);
        let cosg = crate::fast_sin::cos(gm);
        let dxr = dx * (cosb * cosg)
            + dy * (cosg * sina * sinb - cosa * sing)
            + dz * (cosa * cosg * sinb + sina * sing);
        let dyr = dx * (cosb * sing)
            + dy * (cosa * cosg + sina * sinb * sing)
            + dz * (-cosg * sina + cosa * sinb * sing);
        let dzr = dx * (-sinb) + dy * (cosb * sina) + dz * (cosa * cosb);
        dx = dxr;
        dy = dyr;
        dz = dzr;
    }
    Ok((
        [
            f64::from(cxn) * g.size + dx,
            f64::from(cyn) * g.size + dy,
            f64::from(czn) * g.size + dz,
        ],
        next_color,
    ))
}

pub(super) fn eval_plane_wf(
    p: PlaneWf,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], Option<f64>) {
    let mut next_color = None;
    let mut set_color = |u: f64, v: f64| {
        if p.direct_color {
            let c = match p.color_mode {
                2 => v + 0.5,
                3 => (v + 0.5) * (u + 0.5),
                _ => u + 0.5,
            }
            .clamp(0.0, 1.0);
            next_color = Some(c);
        }
    };
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    match p.axis {
        0 => {
            x = 0.5 - rng.next();
            y = 0.5 - rng.next();
            z = p.position + 0.0;
            set_color(x, y);
            x *= p.size;
            y *= p.size;
        }
        1 => {
            y = 0.5 - rng.next();
            z = 0.5 - rng.next();
            x = p.position + 0.0;
            set_color(y, z);
            y *= p.size;
            z *= p.size;
        }
        2 => {
            x = 0.5 - rng.next();
            z = 0.5 - rng.next();
            y = p.position + 0.0;
            set_color(z, x);
            x *= p.size;
            z *= p.size;
        }
        _ => {}
    }
    ([amount * x, amount * y, amount * z], next_color)
}

fn synth_value(s: &Synth, theta: f64) -> f64 {
    let mut theta_factor = s.a;
    let mut x = 0.0;
    for w in &s.waves {
        if w.amp == 0.0 {
            continue;
        }
        let mut z = w.phs + theta * w.frq;
        let mut y = z / TAU;
        y -= y.floor();
        if w.skew != 0.0 {
            z = 0.5 + 0.5 * w.skew;
            if y > z {
                y = 0.5 + 0.5 * (y - z) / (1.0 - z + SMALL_EPSILON);
            } else {
                y = 0.5 - 0.5 * (z - y) / (z + SMALL_EPSILON);
            }
        }
        match w.wave_type {
            0 => x = crate::fast_sin::sin(y * TAU),
            1 => x = crate::fast_sin::cos(y * TAU),
            2 => {
                x = if y > 0.5 { 1.0 } else { -1.0 };
            }
            3 => x = 1.0 - 2.0 * y,
            4 => {
                x = if y > 0.5 {
                    3.0 - 4.0 * y
                } else {
                    2.0 * y - 1.0
                };
            }
            5 => x = 8.0 * (y - 0.5) * (y - 0.5) - 1.0,
            6 => x = 2.0 * crate::fast_sqrt::sqrt(y) - 1.0,
            7 => {
                y -= 0.5;
                y *= TAU / w.frq;
                x = 1.0 / (crate::fast_sin::cos(y) + SMALL_EPSILON) - 1.0;
            }
            8 => {
                y -= 0.5;
                y *= TAU / w.frq;
                let cz = crate::fast_sin::cos(y);
                x = cz / (1.0 + SMALL_EPSILON - cz);
            }
            _ => {}
        }
        match w.layer {
            0 => theta_factor += w.amp * x,
            1 => theta_factor *= 1.0 + w.amp * x,
            2 => {
                let cand = s.a + w.amp * x;
                theta_factor = if theta_factor > cand {
                    theta_factor
                } else {
                    cand
                };
            }
            3 => {
                let cand = s.a + w.amp * x;
                theta_factor = if theta_factor < cand {
                    theta_factor
                } else {
                    cand
                };
            }
            _ => {}
        }
    }
    theta_factor * s.mix + (1.0 - s.mix)
}

fn synth_bezier_quad_map(mut x: f64, mut m: f64) -> f64 {
    let mut a = 1.0;
    if m < 0.0 {
        m = -m;
        a = -1.0;
    }
    if x < 0.0 {
        x = -x;
        a = -a;
    }
    let inv_m = if m > 1.0e-10 { 1.0 / m } else { 1.0e10 };
    let l = if (2.0 - m) > 2.0 * m {
        2.0 - m
    } else {
        2.0 * m
    };
    if x > l || m == 1.0 {
        return a * x;
    }
    if m < 1.0 && x <= 1.0 {
        let t = if (m - 0.5) * (m - 0.5) > 1.0e-10 {
            (-m + crate::fast_sqrt::sqrt(m * m + (1.0 - 2.0 * m) * x)) / (1.0 - 2.0 * m)
        } else {
            x
        };
        return a * (x + (m - 1.0) * t * t);
    }
    if 1.0 < m && x <= 1.0 {
        let t = if (m - 2.0) * (m - 2.0) > 1.0e-10 {
            (-inv_m + crate::fast_sqrt::sqrt(inv_m * inv_m + (1.0 - 2.0 * inv_m) * x))
                / (1.0 - 2.0 * inv_m)
        } else {
            x
        };
        return a * (x + (m - 1.0) * t * t);
    }
    if m < 1.0 {
        let t = crate::fast_sqrt::sqrt((x - 1.0) / (l - 1.0));
        return a * (x + (m - 1.0) * t * t + 2.0 * (1.0 - m) * t + (m - 1.0));
    }
    let t = (1.0 - m) + crate::fast_sqrt::sqrt((m - 1.0) * (m - 1.0) + (x - 1.0));
    a * (x + (m - 1.0) * t * t - 2.0 * (m - 1.0) * t + (m - 1.0))
}

#[inline]
fn synth_interpolate(x: f64, m: f64, smooth: i32) -> f64 {
    match smooth {
        1 => synth_bezier_quad_map(x, m),
        _ => x * m,
    }
}

fn synth_sincos(s: &Synth, theta: f64) -> (f64, f64) {
    let mut sv = crate::fast_sin::sin(theta);
    let mut cv = crate::fast_sin::cos(theta);
    match s.smooth {
        0 => {
            sv *= synth_value(s, theta);
            cv *= synth_value(s, theta + PI / 2.0);
        }
        1 => {
            sv = (1.0 - s.mix) * sv + (synth_value(s, theta) - 1.0);
            cv = (1.0 - s.mix) * cv + (synth_value(s, theta + PI / 2.0) - 1.0);
        }
        _ => {}
    }
    (sv, cv)
}

/// Evaluates `SynthFunc.transform`; returns `(xy, overwrite)` (`MODE_DISC` overwrites `pVarTP.x/y`).
pub(super) fn eval_synth(
    s: &Synth,
    ax: f64,
    ay: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    match s.mode {
        5 => {
            let radius = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
            let theta = crate::fast_atan::atan2(ax, ay);
            let tf = synth_value(s, theta);
            let r = synth_interpolate(radius, tf, s.smooth);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        7 => {
            let tf = synth_value(s, ax);
            (
                [amount * ax, amount * synth_interpolate(ay, tf, s.smooth)],
                false,
            )
        }
        6 => {
            let tf = synth_value(s, ay);
            (
                [amount * synth_interpolate(ax, tf, s.smooth), amount * ay],
                false,
            )
        }
        8 => {
            let tfx = synth_value(s, ay);
            let ox = amount * synth_interpolate(ax, tfx, s.smooth);
            let tfy = synth_value(s, ax);
            let oy = amount * synth_interpolate(ay, tfy, s.smooth);
            ([ox, oy], false)
        }
        0 => {
            let r0 = crate::formula::fast_math_pow(
                ax * ax + ay * ay + SMALL_EPSILON,
                (s.power + 1.0) / 2.0,
            );
            let theta = crate::fast_atan::atan2(ax, ay);
            let tf = synth_value(s, theta);
            let r = synth_interpolate(r0, tf, s.smooth);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        1 => {
            let r2 = ax * ax + ay * ay;
            let r0 = crate::fast_sqrt::sqrt(r2) / (r2 / 4.0 + 1.0);
            let theta = crate::fast_atan::atan2(ax, ay);
            let tf = synth_value(s, theta);
            let r = synth_interpolate(r0, tf, s.smooth);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        2 => {
            let r0 = (rng.next() + rng.next() + 0.002 * rng.next()) / 2.002;
            let theta = TAU * rng.next() - PI;
            let vx = r0 * crate::fast_sin::sin(theta);
            let vy = r0 * crate::fast_sin::cos(theta);
            let r1 = crate::formula::fast_math_pow(r0 * r0 + SMALL_EPSILON, s.power / 2.0);
            let tf = synth_value(s, theta);
            let r = amount * synth_interpolate(r1, tf, s.smooth);
            ([vx * r, vy * r], false)
        }
        3 => {
            let r0 = 0.5 * (rng.next() + rng.next());
            let theta = TAU * rng.next() - PI;
            let r1 = crate::formula::fast_math_pow(r0 * r0 + SMALL_EPSILON, -s.power / 2.0);
            let tf = synth_value(s, theta);
            let r = synth_interpolate(r1, tf, s.smooth);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        12 => {
            let r0 = 1.0 + 0.1 * (rng.next() + rng.next() - 1.0) * s.power;
            let theta = TAU * rng.next() - PI;
            let tf = synth_value(s, theta);
            let r = synth_interpolate(r0, tf, s.smooth);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        13 => {
            let theta = TAU * rng.next() - PI;
            let r0 = crate::formula::fast_math_pow(rng.next() + SMALL_EPSILON, s.power);
            let r = synth_value(s, theta) + 0.1 * r0;
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        14 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let theta = crate::fast_atan::atan2(ax, ay) - 1.0 + synth_value(s, r);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        15 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let theta = crate::fast_atan::atan2(ax, ay);
            let sv = crate::fast_sin::sin(theta);
            let cv = crate::fast_sin::cos(theta);
            let mu = synth_value(s, r) - 1.0;
            ([amount * (ax + mu * cv), amount * (ay - mu * sv)], false)
        }
        16 => {
            let r0 =
                crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let theta = crate::fast_atan::atan2(ax, ay) - 1.0 + synth_value(s, r0);
            let sv = crate::fast_sin::sin(theta);
            let cv = crate::fast_sin::cos(theta);
            let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
            ([amount * r * sv, amount * r * cv], false)
        }
        4 => {
            let vy0 = 1.0 + 0.1 * (rng.next() + rng.next() - 1.0) * s.power;
            let theta = 2.0 * crate::fast_ejulia::asin((rng.next() - 0.5) * 2.0);
            let tf = synth_value(s, theta);
            let vy = synth_interpolate(vy0, tf, s.smooth);
            ([amount * (theta / PI), amount * (vy - 1.0)], false)
        }
        9 => (
            [amount * (ax + synth_value(s, ay) - 1.0), amount * ay],
            false,
        ),
        10 => (
            [amount * ax, amount * (ay + synth_value(s, ax) - 1.0)],
            false,
        ),
        11 => (
            [
                amount * (ax + synth_value(s, ay) - 1.0),
                amount * (ay + synth_value(s, ax) - 1.0),
            ],
            false,
        ),
        1001 => (
            [
                amount * (synth_value(s, ax) - 1.0 + (1.0 - s.mix) * crate::fast_sin::sin(ax)),
                amount * (synth_value(s, ay) - 1.0 + (1.0 - s.mix) * crate::fast_sin::sin(ay)),
            ],
            false,
        ),
        1002 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let (sv, cv) = synth_sincos(s, r);
            (
                [amount * (sv * ax - cv * ay), amount * (cv * ax + sv * ay)],
                false,
            )
        }
        1003 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let theta = crate::fast_atan::atan2(ax, ay);
            let (sv, cv) = synth_sincos(s, theta);
            ([amount * sv / r, amount * cv * r], false)
        }
        1004 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 4.0);
            let mut theta = crate::fast_atan::atan2(ax, ay) / 2.0;
            if rng.next() < 0.5 {
                theta += PI;
            }
            let (sv, cv) = synth_sincos(s, theta);
            ([amount * r * cv, amount * r * sv], false)
        }
        1005 => {
            let theta = crate::fast_atan::atan2(ax, ay) / PI;
            let r = PI
                * crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let (sv, cv) = synth_sincos(s, r);
            ([amount * sv * theta, amount * cv * theta], true)
        }
        1006 => {
            let mut r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
            let theta = crate::fast_atan::atan2(ax, ay);
            let mu = s.power * s.power + SMALL_EPSILON;
            r += -2.0 * mu * f64::from(((r + mu) / (2.0 * mu)) as i32) + r * (1.0 - mu);
            let (sv, cv) = synth_sincos(s, theta);
            ([amount * sv * r, amount * cv * r], false)
        }
        1007 => {
            let r = crate::formula::fast_math_pow(ax * ax + ay * ay + SMALL_EPSILON, s.power / 2.0);
            let (sv, _) = synth_sincos(s, ax);
            ([amount * r * sv, amount * r * ay], false)
        }
        17 => {
            let mu = synth_value(s, ax) - 1.0;
            ([amount * ax, amount * (2.0 * mu - ay)], false)
        }
        18 => {
            let mu = synth_value(s, ax) - 1.0;
            let rx = synth_value(s, ay) - 1.0;
            ([amount * (2.0 * rx - ax), amount * (2.0 * mu - ay)], false)
        }
        19 => {
            let r0 = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
            let theta = crate::fast_atan::atan2(ax, ay);
            let tf = synth_value(s, theta);
            let r1 = synth_interpolate(r0, tf, s.smooth);
            let r = crate::formula::fast_math_pow(r1, s.power);
            (
                [
                    amount * r * crate::fast_sin::sin(theta),
                    amount * r * crate::fast_sin::cos(theta),
                ],
                false,
            )
        }
        _ => ([0.0, 0.0], false),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_loonie2(
    sides: i32,
    star: f64,
    circle_param: f64,
    ax: f64,
    ay: f64,
    init_amount: f64,
    amount: f64,
) -> [f64; 2] {
    let sqrvvar = init_amount * init_amount;
    let a = TAU / f64::from(sides);
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let as_ = -FRAC_PI_2 * star;
    let sins = crate::fast_sin::sin(as_);
    let coss = crate::fast_sin::cos(as_);
    let ac = FRAC_PI_2 * circle_param;
    let sinc = crate::fast_sin::sin(ac);
    let cosc = crate::fast_sin::cos(ac);

    let mut xrt = ax;
    let mut yrt = ay;
    let mut r2 = xrt * coss + yrt.abs() * sins;
    let circ = crate::fast_sqrt::sqrt(xrt * xrt + yrt * yrt);
    let mut i = 0;
    while i < sides - 1 {
        let swp = xrt * cosa - yrt * sina;
        yrt = xrt * sina + yrt * cosa;
        xrt = swp;
        r2 = java_max(r2, xrt * coss + yrt.abs() * sins);
        i += 1;
    }
    r2 = r2 * cosc + circ * sinc;
    if i > 1 {
        r2 *= r2;
    } else {
        r2 = r2.abs() * r2;
    }
    if r2 > 0.0 && r2 < sqrvvar {
        let r = amount * crate::fast_sqrt::sqrt((sqrvvar / r2 - 1.0).abs());
        [r * ax, r * ay]
    } else if r2 < 0.0 {
        let r = amount / crate::fast_sqrt::sqrt((sqrvvar / r2).abs() - 1.0);
        [r * ax, r * ay]
    } else {
        [amount * ax, amount * ay]
    }
}

#[inline]
fn circle_rand_noise(x: i32, y: i32) -> f64 {
    const AM: f64 = 1.0 / 2147483647.0;
    let mut n = x.wrapping_add(y.wrapping_mul(57));
    n = (n << 13) ^ n;
    let h = n
        .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15731).wrapping_add(789221))
        .wrapping_add(1376312589)
        & 0x7fff_ffff;
    f64::from(h) * AM
}

pub(super) fn eval_circle_rand(
    sc: f64,
    dens: f64,
    x_span: f64,
    y_span: f64,
    seed: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut iter = 0;
    let (mut x, mut y, mut m, mut n);
    loop {
        x = x_span * (1.0 - 2.0 * rng.next());
        y = y_span * (1.0 - 2.0 * rng.next());
        m = (0.5 * x / sc).floor() as i32;
        n = (0.5 * y / sc).floor() as i32;
        x -= f64::from(m.wrapping_mul(2).wrapping_add(1)) * sc;
        y -= f64::from(n.wrapping_mul(2).wrapping_add(1)) * sc;
        let u = crate::fast_sqrt::sqrt(x * x + y * y);
        iter += 1;
        if iter > 100 {
            break;
        }
        if !(circle_rand_noise(m.wrapping_add(seed), n) > dens
            || u > (0.3 + 0.7 * circle_rand_noise(m.wrapping_add(10), n.wrapping_add(3))) * sc)
        {
            break;
        }
    }
    [
        amount * (x + f64::from(m.wrapping_mul(2).wrapping_add(1)) * sc),
        amount * (y + f64::from(n.wrapping_mul(2).wrapping_add(1)) * sc),
    ]
}

pub(crate) struct ScramblyTable {
    current_l: i32,
    cella: f64,
    cellainv: f64,
    mzcella: f64,
    mx_rd: Vec<i32>,
}

impl ScramblyTable {
    pub(crate) fn try_new(l: i32, seed: i32, byrows: i32, cellsize: f64) -> Result<Self, String> {
        let sgn = if l < 0 {
            -1
        } else if l > 0 {
            1
        } else {
            0
        };
        let ll = l.wrapping_mul(sgn).clamp(3, 25);
        let ll2 = (ll * ll) as usize;
        let mut mx_rd = vec![0i32; 626];
        if (0..=50).contains(&seed) {
            for (j, slot) in mx_rd.iter_mut().enumerate().take(ll2) {
                *slot = (seed + j as i32 + 1) % (ll * ll);
            }
        } else {
            for (j, slot) in mx_rd.iter_mut().enumerate().take(ll2) {
                *slot = j as i32;
            }
            if byrows == 0 {
                Self::mx_randflip(0, ll * ll, seed, &mut mx_rd)?;
            } else {
                for j in 0..ll {
                    Self::mx_randflip(ll * j, ll * (1 + j), seed.wrapping_add(j), &mut mx_rd)?;
                }
            }
        }
        let cella = cellsize / f64::from(ll);
        let mzcella = 0.5 * cellsize;
        let cellainv = 1.0 / cella;
        Ok(Self {
            current_l: ll,
            cella,
            cellainv,
            mzcella,
            mx_rd,
        })
    }

    fn mx_randflip(idxmin: i32, idxmax: i32, seed: i32, mxrdp: &mut [i32]) -> Result<(), String> {
        let mut prn: i32 = 1;
        let mut j = idxmin;
        loop {
            prn = prn.wrapping_mul(1103515245).wrapping_add(12345);
            prn = (prn & (0xFFFF_0000_u32 as i32)) | ((prn << 8) & 0xFF00) | ((prn >> 8) & 0x00FF);
            prn = if (prn & 4) != 0 {
                prn.wrapping_sub(seed)
            } else {
                prn ^ seed
            };
            if prn < 0 {
                prn = prn.wrapping_neg();
            }
            let mut ridx = 1 + j;
            if idxmax > ridx {
                ridx = ridx.wrapping_add(prn % (idxmax - ridx));
            } else {
                break;
            }
            if ridx < 0 || (ridx as usize) >= mxrdp.len() {
                return Err("scrambly PRNG produced out-of-bounds shuffle index".into());
            }
            mxrdp.swap(ridx as usize, j as usize);
            j += 1;
        }
        Ok(())
    }

    pub(super) fn eval(&self, ax: f64, ay: f64, amount: f64) -> [f64; 2] {
        let mut vx = (ax + self.mzcella) * self.cellainv;
        let mut vy = (ay + self.mzcella) * self.cellainv;
        let mut ix = vx.floor() as i32;
        let mut iy = vy.floor() as i32;
        if self.current_l <= 0 || ix < 0 || ix >= self.current_l || iy < 0 || iy >= self.current_l {
            [amount * ax, amount * ay]
        } else {
            vx -= f64::from(ix);
            vy -= f64::from(iy);
            let swp = self.mx_rd[(ix + self.current_l * iy) as usize];
            iy = swp / self.current_l;
            ix = swp % self.current_l;
            vx = (vx + f64::from(ix)) * self.cella - self.mzcella;
            vy = (vy + f64::from(iy)) * self.cella - self.mzcella;
            [amount * vx, amount * vy]
        }
    }
}

pub(super) fn eval_bcollide(num: i32, a: f64, ax: f64, ay: f64, amount: f64) -> [f64; 2] {
    let b_cn_pi = f64::from(num) * std::f64::consts::FRAC_1_PI;
    let pi_b_cn = PI / f64::from(num);
    let b_ca = PI * a;
    let b_ca_b_cn = b_ca / f64::from(num);
    let tau = 0.5
        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay));
    let mut sigma =
        PI - crate::fast_atan::atan2(ay, ax + 1.0) - crate::fast_atan::atan2(ay, 1.0 - ax);
    let alt = (sigma * b_cn_pi) as i32;
    if alt % 2 == 0 {
        sigma = f64::from(alt) * pi_b_cn + (sigma + b_ca_b_cn) % pi_b_cn;
    } else {
        sigma = f64::from(alt) * pi_b_cn + (sigma - b_ca_b_cn) % pi_b_cn;
    }
    let sinht = crate::fast_ejulia::sinh(tau);
    let cosht = crate::fast_ejulia::cosh(tau);
    let sins = crate::fast_sin::sin(sigma);
    let coss = crate::fast_sin::cos(sigma);
    let temp = cosht - coss;
    [amount * sinht / temp, amount * sins / temp]
}

pub(super) fn eval_rays1(ax: f64, ay: f64, amount: f64) -> [f64; 2] {
    let t = ax * ax + ay * ay;
    let u =
        1.0 / crate::fast_tan::tan(crate::fast_sqrt::sqrt(t)) + (amount * (FRAC_2_PI * FRAC_2_PI));
    [amount * u * t / ax, amount * u * t / ay]
}

pub(super) fn eval_waffle(
    slices: i32,
    xthickness: f64,
    ythickness: f64,
    rotation: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let vcosr = amount * crate::fast_sin::cos(rotation);
    let vsinr = amount * crate::fast_sin::sin(rotation);
    let slices_f = f64::from(slices);
    let (a, r) = match rng.random_int(5) {
        0 => (
            (f64::from(rng.random_int(slices)) + rng.next() * xthickness) / slices_f,
            (f64::from(rng.random_int(slices)) + rng.next() * ythickness) / slices_f,
        ),
        1 => (
            (f64::from(rng.random_int(slices)) + rng.next()) / slices_f,
            (f64::from(rng.random_int(slices)) + ythickness) / slices_f,
        ),
        2 => (
            (f64::from(rng.random_int(slices)) + xthickness) / slices_f,
            (f64::from(rng.random_int(slices)) + rng.next()) / slices_f,
        ),
        3 => (
            rng.next(),
            (f64::from(rng.random_int(slices)) + ythickness + rng.next() * (1.0 - ythickness))
                / slices_f,
        ),
        4 => (
            (f64::from(rng.random_int(slices)) + xthickness + rng.next() * (1.0 - xthickness))
                / slices_f,
            rng.next(),
        ),
        _ => (0.0, 0.0),
    };
    [vcosr * a + vsinr * r, -vsinr * a + vcosr * r]
}

pub(super) fn eval_ripple(r: Ripple, ax: f64, ay: f64, amount: f64) -> [f64; 2] {
    let x = ax * r.s - r.centerx;
    let y = ay * r.s + r.centery;
    let mut d = if r.fixed_dist_calc {
        crate::fast_sqrt::sqrt(x * x + y * y)
    } else {
        crate::fast_sqrt::sqrt(x * x * y * y)
    };
    if d < SMALL_EPSILON {
        d = SMALL_EPSILON;
    }
    let nx = x / d;
    let ny = y / d;
    let wave = crate::fast_sin::cos(r.f * d - r.vxp);
    let d1 = wave * r.pxa + d;
    let d2 = wave * r.pixa + d;
    let u1 = r.centerx + nx * d1;
    let v1 = -r.centery + ny * d1;
    let u2 = r.centerx + nx * d2;
    let v2 = -r.centery + ny * d2;
    [
        amount * (u1 + (u2 - u1) * r.p) * r.is,
        amount * (v1 + (v2 - v1) * r.p) * r.is,
    ]
}

pub(super) fn eval_bmod(
    radius: f64,
    distance: f64,
    ax: f64,
    ay: f64,
    amount: f64,
) -> Option<[f64; 2]> {
    let mut tau = 0.5
        * (crate::java_log::log((ax + 1.0) * (ax + 1.0) + ay * ay)
            - crate::java_log::log((ax - 1.0) * (ax - 1.0) + ay * ay));
    let sigma = PI - crate::fast_atan::atan2(ay, ax + 1.0) - crate::fast_atan::atan2(ay, 1.0 - ax);
    if tau < radius && -tau < radius {
        tau = (tau + radius + distance * radius) % (2.0 * radius) - radius;
    }
    let sinht = crate::fast_ejulia::sinh(tau);
    let cosht = crate::fast_ejulia::cosh(tau);
    let sins = crate::fast_sin::sin(sigma);
    let coss = crate::fast_sin::cos(sigma);
    let temp = cosht - coss;
    if temp == 0.0 {
        return None;
    }
    Some([amount * sinht / temp, amount * sins / temp])
}

pub(super) fn eval_murl2(c: f64, power: i32, ax: f64, ay: f64, amount: f64) -> [f64; 2] {
    let p2 = f64::from(power) / 2.0;
    let (invp, vp) = if power != 0 {
        let invp = 1.0 / f64::from(power);
        let vp = if c == -1.0 {
            0.0
        } else {
            amount * crate::formula::fast_math_pow(c + 1.0, 2.0 / f64::from(power))
        };
        (invp, vp)
    } else {
        (
            100_000_000_000.0,
            amount * crate::formula::fast_math_pow(c + 1.0, 4.0),
        )
    };
    let a0 = crate::fast_atan::atan2(ay, ax) * f64::from(power);
    let sina = crate::fast_sin::sin(a0);
    let cosa = crate::fast_sin::cos(a0);
    let r0 = c * crate::formula::fast_math_pow(ax * ax + ay * ay, p2);
    let re0 = r0 * cosa + 1.0;
    let im0 = r0 * sina;
    let r1 = crate::formula::fast_math_pow(re0 * re0 + im0 * im0, invp);
    let a1 = crate::fast_atan::atan2(im0, re0) * 2.0 * invp;
    let re = r1 * crate::fast_sin::cos(a1);
    let im = r1 * crate::fast_sin::sin(a1);
    let rl = vp / (r1 * r1);
    [rl * (ax * re + ay * im), rl * (ay * re - ax * im)]
}
