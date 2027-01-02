// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::{BlurState, Marsaglia};
use crate::scene::{
    CPow3, Cell2, Crop3D, CurveVar, DcPerlin, DevilWarp, ExBlur, FDisc, JuliaN3Dx, Lissajous,
    Onion2, ParallelVar, PointGrid3DWf, PostAxisSymmetryWf, PostColorScaleWf, PostMandelbox3dCrop,
    PrePostAffine, Rational3, Shredded, Spirograph, TqMirror, TradeVar, Waves2Wf, YinYang,
};
use std::f64::consts::{FRAC_1_PI, FRAC_PI_2, PI, TAU};

const SMALL_EPSILON: f64 = 1.0e-300;
const EPSILON: f64 = 0.00000001;

#[inline]
fn fast_round(val: f64) -> f64 {
    ((val + 0.5).floor() as i64) as f64
}

#[inline]
fn precalc_sqrt(x: f64, y: f64) -> f64 {
    crate::fast_sqrt::sqrt(x * x + y * y) + SMALL_EPSILON
}

pub(crate) fn post_colorscale_wf(
    [px, py, pz]: [f64; 3],
    color: f64,
    p: PostColorScaleWf,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let x = px + amount * p.scale_x * px;
    let y = py + amount * p.scale_y * py;
    let dz = color * p.scale_z * amount + p.offset_z;
    let z = if p.reset_z > 0.0 {
        dz
    } else if p.sides > 0.0 {
        pz + dz * rng.next()
    } else {
        pz + dz
    };
    [x, y, z]
}

pub(crate) fn onion2([ax, ay, az]: [f64; 3], p: Onion2, amount: f64, out: &mut [f64; 3]) {
    let ix = ax - p.shift[0];
    let iy = ay - p.shift[1];
    let iz = az - p.shift[2];
    let psqrt = precalc_sqrt(ix, iy);
    let t = psqrt / p.stretch - FRAC_PI_2;
    let (mut r, mut z) = if t > p.meeting_pt {
        let mut r = crate::fast_sin::cos(t);
        let tan_m = crate::fast_tan::tan(p.meeting_pt);
        let z = if tan_m != 0.0 {
            let mut z = crate::fast_ejulia::exp(crate::fast_sin::cos(p.meeting_pt) - r) / tan_m
                + crate::fast_sin::sin(p.meeting_pt)
                - 1.0 / tan_m;
            if z > p.top_crop && p.top_crop > 0.0 {
                z = p.top_crop;
                r = 0.0;
            }
            z
        } else {
            p.top_crop
        };
        (r, z)
    } else {
        (crate::fast_sin::cos(t), crate::fast_sin::sin(t))
    };
    r *= p.circle_a * amount;
    z *= p.circle_b * amount;

    out[0] += r * (ix / psqrt);
    out[1] += r * (iy / psqrt);
    out[2] += z;

    out[0] += r * iz * (ix / psqrt);
    out[1] += r * iz * (iy / psqrt);
    out[2] += iz * z / (r * r + z * z);

    out[0] += p.shift[0];
    out[1] += p.shift[1];
    out[2] += p.shift[2];
}

pub(crate) fn sph3d([ax, ay, az]: [f64; 3], px: f64, py: f64, amount: f64) -> [f64; 3] {
    // Matches JWildfire 9.20 Sph3DFunc verbatim: zz uses parameter x, not z.
    const SPH3D_EPSILON: f64 = 10.0e-30;
    let xx = px * ax;
    let yy = py * ay;
    let zz = px * az;
    let r = amount / (xx * xx + yy * yy + zz * zz + SPH3D_EPSILON);
    [ax * r, ay * r, az * r]
}

pub(crate) fn devil_warp([ax, ay]: [f64; 2], p: DevilWarp) -> [f64; 2] {
    let r2 = 1.0 / (ax * ax + ay * ay);
    let mut r = crate::formula::fast_math_pow(ax * ax + r2 * p.b * ay * ay, p.warp)
        - crate::formula::fast_math_pow(ay * ay + r2 * p.a * ax * ax, p.warp);
    if r > p.rmax {
        r = p.rmax;
    } else if r < p.rmin {
        r = p.rmin;
    }
    r *= p.effect;
    [ax * (1.0 + r), ay * (1.0 + r)]
}

pub(crate) fn parallel(
    [ax, ay]: [f64; 2],
    p: ParallelVar,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    if rng.next() < 0.5 {
        let mut x1 = -p.x1width;
        if rng.next() < 0.5 {
            x1 = p.x1width;
        }
        let dx = p.x1tilesize * (ax + fast_round(x1 * crate::java_log::log(rng.next())));
        let xr1 = p.x1mod2 * p.x1mod1;
        let dy = if ay > p.x1mod1 {
            p.x1height * (-p.x1mod1 + (ay + p.x1mod1) % xr1) + amount * p.x1move
        } else if ay < -p.x1mod1 {
            p.x1height * (p.x1mod1 - (p.x1mod1 - ay) % xr1) + amount * p.x1move
        } else {
            p.x1height * ay + amount * p.x1move
        };
        [dx, dy]
    } else {
        let mut x2 = -p.x2width;
        if rng.next() < 0.5 {
            x2 = p.x2width;
        }
        let dx = p.x2tilesize * (ax + fast_round(x2 * crate::java_log::log(rng.next())));
        let xr2 = p.x2mod2 * p.x2mod1;
        let dy = if ay > p.x2mod1 {
            p.x2height * (-p.x2mod1 + (ay + p.x2mod1) % xr2) - amount * p.x2move
        } else if ay < -p.x2mod1 {
            p.x2height * (p.x2mod1 - (p.x2mod1 - ay) % xr2) - amount * p.x2move
        } else {
            p.x2height * ay - amount * p.x2move
        };
        [dx, dy]
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn phoenix_julia(
    [ax, ay]: [f64; 2],
    power: f64,
    dist: f64,
    x_distort: f64,
    y_distort: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let inv_n = dist / power;
    let inv_2pi_n = TAU / power;
    let cn = dist / power / 2.0;
    let pre_x = ax * (x_distort + 1.0);
    let pre_y = ay * (y_distort + 1.0);
    let a = crate::fast_atan::atan2(pre_y, pre_x) * inv_n
        + f64::from(rng.random_int(i32::MAX)) * inv_2pi_n;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let r = amount * crate::fast_pow::pow(ax * ax + ay * ay, cn);
    [r * cosa, r * sina]
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn glynnia3(
    [ax, ay]: [f64; 2],
    rscale: f64,
    dscale: f64,
    rthresh: f64,
    ythresh: f64,
    init_amount: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> Option<[f64; 2]> {
    let vvar2 = init_amount * crate::fast_sqrt::sqrt(2.0) / 2.0;
    let r = rscale * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    if r > rthresh && ay > ythresh {
        if rng.next() > 0.5 {
            let d = dscale * crate::fast_sqrt::sqrt(r + ax);
            if d == 0.0 {
                return None;
            }
            Some([vvar2 * d, -(vvar2 / d * ay)])
        } else {
            let d = dscale * (r + ax);
            let dx = crate::fast_sqrt::sqrt(r * (ay * ay + d * d));
            if dx == 0.0 {
                return None;
            }
            let r = amount / dx;
            Some([r * d, r * ay])
        }
    } else if rng.next() > 0.5 {
        let d = dscale * crate::fast_sqrt::sqrt(r + ax);
        if d == 0.0 {
            return None;
        }
        Some([-(vvar2 * d), -(vvar2 / d * ay)])
    } else {
        let d = dscale * (r + ax);
        let dx = crate::fast_sqrt::sqrt(r * (ay * ay + d * d));
        if dx == 0.0 {
            return None;
        }
        let r = amount / dx;
        Some([-(r * d), r * ay])
    }
}

pub(crate) fn collideoscope([ax, ay]: [f64; 2], a_param: f64, num: i32, amount: f64) -> [f64; 2] {
    let kn_pi = f64::from(num) * FRAC_1_PI;
    let pi_kn = PI / f64::from(num);
    let ka = PI * a_param;
    let ka_kn = ka / f64::from(num);
    let mut a = crate::fast_atan::atan2(ay, ax);
    let r = amount * crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    if a >= 0.0 {
        let alt = (a * kn_pi) as i32;
        if alt % 2 == 0 {
            a = f64::from(alt) * pi_kn + (ka_kn + a) % pi_kn;
        } else {
            a = f64::from(alt) * pi_kn + (-ka_kn + a) % pi_kn;
        }
    } else {
        let alt = (-a * kn_pi) as i32;
        if alt % 2 != 0 {
            a = -(f64::from(alt) * pi_kn + (-ka_kn - a) % pi_kn);
        } else {
            a = -(f64::from(alt) * pi_kn + (ka_kn - a) % pi_kn);
        }
    }
    [r * crate::fast_sin::cos(a), r * crate::fast_sin::sin(a)]
}

pub(crate) fn pointgrid3d_wf(p: PointGrid3DWf, amount: f64, rng: &mut Marsaglia) -> [f64; 3] {
    let dx = (p.xmax - p.xmin) / f64::from(p.xcount);
    let dy = (p.ymax - p.ymin) / f64::from(p.ycount);
    let dz = (p.zmax - p.zmin) / f64::from(p.zcount);
    let x_idx = rng.random_int(p.xcount);
    let y_idx = rng.random_int(p.ycount);
    let z_idx = rng.random_int(p.zcount);
    let mut x = p.xmin + dx * f64::from(x_idx);
    let mut y = p.ymin + dy * f64::from(y_idx);
    let mut z = p.zmin + dz * f64::from(z_idx);
    if p.distortion > 0.0 {
        let xseed = i64::from(
            p.seed
                .wrapping_add(1563)
                .wrapping_mul(x_idx)
                .wrapping_add(z_idx),
        );
        let mut srg = Marsaglia::seeded(xseed);
        let distx = (0.5 - srg.next()) * p.distortion;
        let yseed = i64::from(
            p.seed
                .wrapping_add(6715)
                .wrapping_mul(y_idx)
                .wrapping_add(x_idx),
        );
        srg = Marsaglia::seeded(yseed);
        let disty = (0.5 - srg.next()) * p.distortion;
        let zseed = i64::from(
            p.seed
                .wrapping_add(4761)
                .wrapping_mul(z_idx)
                .wrapping_add(y_idx),
        );
        srg = Marsaglia::seeded(zseed);
        let distz = (0.5 - srg.next()) * p.distortion;
        x += distx;
        y += disty;
        z += distz;
    }
    [x * amount, y * amount, z * amount]
}

#[inline]
pub(crate) fn spin_z([x, y]: [f64; 2], init_amount: f64) -> [f64; 2] {
    let s = crate::fast_sin::sin(init_amount * FRAC_PI_2);
    let c = crate::fast_sin::cos(init_amount * FRAC_PI_2);
    let ny = c * y - s * x;
    let nx = s * y + c * x;
    [nx, ny]
}

pub(crate) fn secant2([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let r = amount * precalc_sqrt(ax, ay);
    let cr = crate::fast_sin::cos(r);
    if cr == 0.0 {
        return None;
    }
    let icr = 1.0 / cr;
    let dy = if cr < 0.0 {
        amount * (icr + 1.0)
    } else {
        amount * (icr - 1.0)
    };
    Some([amount * ax, dy])
}

pub(crate) fn csc([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let cscsin = crate::fast_sin::sin(ax);
    let csccos = crate::fast_sin::cos(ax);
    let cscsinh = crate::fast_ejulia::sinh(ay);
    let csccosh = crate::fast_ejulia::cosh(ay);
    let d = crate::fast_ejulia::cosh(2.0 * ay) - crate::fast_sin::cos(2.0 * ax);
    if d == 0.0 {
        return None;
    }
    let cscden = 2.0 / d;
    Some([
        amount * cscden * cscsin * csccosh,
        -(amount * cscden * csccos * cscsinh),
    ])
}

pub(crate) fn sec([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let secsin = crate::fast_sin::sin(ax);
    let seccos = crate::fast_sin::cos(ax);
    let secsinh = crate::fast_ejulia::sinh(ay);
    let seccosh = crate::fast_ejulia::cosh(ay);
    let d = crate::fast_sin::cos(2.0 * ax) + crate::fast_ejulia::cosh(2.0 * ay);
    if d == 0.0 {
        return None;
    }
    let secden = 2.0 / d;
    Some([
        amount * secden * seccos * seccosh,
        amount * secden * secsin * secsinh,
    ])
}

pub(crate) fn sech([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let sechsin = crate::fast_sin::sin(ay);
    let sechcos = crate::fast_sin::cos(ay);
    let sechsinh = crate::fast_ejulia::sinh(ax);
    let sechcosh = crate::fast_ejulia::cosh(ax);
    let d = crate::fast_sin::cos(2.0 * ay) + crate::fast_ejulia::cosh(2.0 * ax);
    if d == 0.0 {
        return None;
    }
    let sechden = 2.0 / d;
    Some([
        amount * sechden * sechcos * sechcosh,
        -(amount * sechden * sechsin * sechsinh),
    ])
}

pub(crate) fn sin_var([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let sinsin = crate::fast_sin::sin(ax);
    let sincos = crate::fast_sin::cos(ax);
    let sinsinh = crate::fast_ejulia::sinh(ay);
    let sincosh = crate::fast_ejulia::cosh(ay);
    [amount * sinsin * sincosh, amount * sincos * sinsinh]
}

pub(crate) fn sinusoidal([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    [
        amount * crate::fast_sin::sin(ax),
        amount * crate::fast_sin::sin(ay),
    ]
}

pub(crate) fn tan_var([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let tansin = crate::fast_sin::sin(2.0 * ax);
    let tancos = crate::fast_sin::cos(2.0 * ax);
    let tansinh = crate::fast_ejulia::sinh(2.0 * ay);
    let tancosh = crate::fast_ejulia::cosh(2.0 * ay);
    let d = tancos + tancosh;
    if d == 0.0 {
        return None;
    }
    let tanden = 1.0 / d;
    Some([amount * tanden * tansin, amount * tanden * tansinh])
}

pub(crate) fn fisheye([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let raw_r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let r = 2.0 * raw_r / (raw_r + 1.0);
    let psqrt = raw_r + SMALL_EPSILON;
    let cos_a = ay / psqrt;
    let sin_a = ax / psqrt;
    [amount * r * cos_a, amount * r * sin_a]
}

pub(crate) fn bent([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let nx = if ax < 0.0 { ax + ax } else { ax };
    let ny = if ay < 0.0 { ay * 0.5 } else { ay };
    [amount * nx, amount * ny]
}

pub(crate) fn flipcircle([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let dy = if ax * ax + ay * ay > amount * amount {
        amount * ay
    } else {
        -(amount * ay)
    };
    [amount * ax, dy]
}

pub(crate) fn spiralwing([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let c1 = ax * ax;
    let c2 = ay * ay;
    let d = amount / (c1 + c2 + SMALL_EPSILON);
    let sc2 = crate::fast_sin::sin(c2);
    [
        d * crate::fast_sin::cos(c1) * sc2,
        d * crate::fast_sin::sin(c1) * sc2,
    ]
}

pub(crate) fn noise_var([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let a = rng.next() * 2.0 * PI;
    let sinr = crate::fast_sin::sin(a);
    let cosr = crate::fast_sin::cos(a);
    let r = amount * rng.next();
    [ax * r * cosr, ay * r * sinr]
}

pub(crate) fn perspective(
    [ax, ay]: [f64; 2],
    angle: f64,
    dist: f64,
    amount: f64,
) -> Option<[f64; 2]> {
    let ang = angle * PI / 2.0;
    let vsin = crate::fast_sin::sin(ang);
    let vfcos = dist * crate::fast_sin::cos(ang);
    let d = dist - ay * vsin;
    if d == 0.0 {
        return None;
    }
    let t = 1.0 / d;
    Some([amount * dist * ax * t, amount * vfcos * ay * t])
}

pub(crate) fn circus([ax, ay]: [f64; 2], scale: f64, amount: f64) -> [f64; 2] {
    let mut r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let a = crate::fast_atan::atan2(ay, ax);
    let s = crate::fast_sin::sin(a);
    let c = crate::fast_sin::cos(a);
    if r <= 1.0 {
        r *= scale;
    } else {
        r *= 1.0 / scale;
    }
    [amount * r * c, amount * r * s]
}

pub(crate) fn circlesplit(
    [ax, ay]: [f64; 2],
    cs_radius: f64,
    cs_split: f64,
    amount: f64,
) -> [f64; 2] {
    let r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    let (x1, y1) = if r < cs_radius - cs_split {
        (ax, ay)
    } else {
        let a = crate::fast_atan::atan2(ay, ax);
        let len = r + cs_split;
        (crate::fast_sin::cos(a) * len, crate::fast_sin::sin(a) * len)
    };
    [amount * x1, amount * y1]
}

pub(crate) fn crop3d(
    [ax, ay, az]: [f64; 3],
    p: Crop3D,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], bool) {
    let xmin = p.left.min(p.right);
    let xmax = p.left.max(p.right);
    let ymin = p.top.min(p.bottom);
    let ymax = p.top.max(p.bottom);
    let zmin = p.floor.min(p.ceiling);
    let zmax = p.floor.max(p.ceiling);
    let w = (xmax - xmin) * 0.5 * p.scatter_area;
    let h = (ymax - ymin) * 0.5 * p.scatter_area;
    let l = (zmax - zmin) * 0.5 * p.scatter_area;
    let mut x = ax;
    let mut y = ay;
    let mut z = az;
    if (x < xmin || x > xmax || y < ymin || y > ymax || z < zmin || z > zmax) && p.zero {
        return ([0.0, 0.0, 0.0], true);
    }
    if x < xmin {
        x = xmin + rng.next() * w;
    } else if x > xmax {
        x = xmax - rng.next() * w;
    }
    if y < ymin {
        y = ymin + rng.next() * h;
    } else if y > ymax {
        y = ymax - rng.next() * h;
    }
    if z < zmin {
        z = zmin + rng.next() * l;
    } else if z > zmax {
        z = zmax - rng.next() * l;
    }
    ([amount * x, amount * y, amount * z], false)
}

pub(crate) fn lazysensen_mutate(affine: &mut [f64; 3], scale: [f64; 3], amount: f64) -> [f64; 3] {
    for i in 0..3 {
        if scale[i] != 0.0 {
            let nr = (affine[i] * scale[i]).floor() as i32;
            if nr >= 0 {
                if nr % 2 == 1 {
                    affine[i] = -affine[i];
                }
            } else if nr % 2 == 0 {
                affine[i] = -affine[i];
            }
        }
    }
    [amount * affine[0], amount * affine[1], amount * affine[2]]
}

pub(super) fn exblur(
    [ax, ay, az]: [f64; 3],
    p: ExBlur,
    amount: f64,
    state: &mut BlurState<4>,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let ox = ax - p.origin[0];
    let oy = ay + p.origin[1];
    let oz = az - p.origin[2];
    let n = ox * ox + oy * oy + oz * oz;
    let [r0, r1, r2, r3] = state.draws;
    let rr = amount * crate::fast_pow::pow(n, p.dist) * (r0 + r1 + r2 + r3 - 2.0);
    let theta = crate::fast_atan::atan2(oy, ox);
    let phi = crate::fast_ejulia::acos(oz / crate::fast_sqrt::sqrt(n));
    let su = crate::fast_sin::sin(theta);
    let cu = crate::fast_sin::cos(theta);
    let sv = crate::fast_sin::sin(phi);
    let cv = crate::fast_sin::cos(phi);
    let t1 = rng.next() * TAU;
    let sru = crate::fast_sin::sin(t1);
    let cru = crate::fast_sin::cos(t1);
    let t2 = rng.next() * TAU;
    let srv = crate::fast_sin::sin(t2);
    let crv = crate::fast_sin::cos(t2);
    state.draws[state.index] = rng.next();
    state.index = (state.index + 1) & 3;
    let rsrv = p.r * srv;
    [
        rr * (sv * cu + rsrv * cru),
        rr * (sv * su + rsrv * sru),
        rr * (cv + p.r * crv),
    ]
}

pub(crate) fn pie(
    slices: f64,
    rotation: f64,
    thickness: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let sl = (rng.next() * slices + 0.5) as i32;
    let a = rotation + 2.0 * PI * (f64::from(sl) + rng.next() * thickness) / slices;
    let r = amount * rng.next();
    [r * crate::fast_sin::cos(a), r * crate::fast_sin::sin(a)]
}

pub(crate) fn pie3d(
    slices: f64,
    rotation: f64,
    thickness: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let sl = (rng.next() * slices + 0.5) as i32;
    let a = rotation + 2.0 * PI * (f64::from(sl) + rng.next() * thickness) / slices;
    let r = amount * rng.next();
    [
        r * crate::fast_sin::cos(a),
        r * crate::fast_sin::sin(a),
        r * crate::fast_sin::sin(r),
    ]
}

pub(crate) fn blob([ax, ay]: [f64; 2], low: f64, high: f64, waves: f64, amount: f64) -> [f64; 2] {
    let a = crate::fast_atan::atan2(ax, ay);
    let mut r = crate::fast_sqrt::sqrt(ax * ax + ay * ay);
    r *= low + (high - low) * (0.5 + 0.5 * crate::fast_sin::sin(waves * a));
    let nx = crate::fast_sin::sin(a) * r;
    let ny = crate::fast_sin::cos(a) * r;
    [amount * nx, amount * ny]
}

pub(crate) fn vogel(
    [ax, ay]: [f64; 2],
    n: i32,
    scale: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    #[allow(clippy::approx_constant)]
    const M_PHI: f64 = 1.618_033_988_749_895;
    const M_2PI_PHI2: f64 = TAU / (M_PHI * M_PHI);
    let i = rng.random_int(n) + 1;
    let a = f64::from(i) * M_2PI_PHI2;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let r = amount * (precalc_sqrt(ax, ay) + crate::fast_sqrt::sqrt(f64::from(i)));
    [r * (cosa + scale * ax), r * (sina + scale * ay)]
}

pub(crate) fn julian3dx(
    [ax, ay]: [f64; 2],
    p: JuliaN3Dx,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let power_f = f64::from(p.power);
    let abs_n = power_f.abs();
    let cn = (p.dist / power_f - 1.0) / 2.0;
    // Matches JWildfire 9.20 JuliaN3DXFunc verbatim: z = pAffineTP.x / absN.
    let z = ax / abs_n;
    let radius_square = ax * ax + ay * ay;
    let radius_out = amount * crate::fast_pow::pow(radius_square + z * z, cn);
    let dz = radius_out * z;
    let x = p.a * ax + p.b * ay + p.e;
    let y = p.c * ax + p.d * ay + p.f;
    let rand = f64::from((rng.next() * abs_n) as i32);
    let alpha = (crate::fast_atan::atan2(y, x) + TAU * rand) / power_f;
    let gamma = radius_out * crate::fast_sqrt::sqrt(radius_square);
    [
        gamma * crate::fast_sin::cos(alpha),
        gamma * crate::fast_sin::sin(alpha),
        dz,
    ]
}

pub(crate) fn log_db(
    [ax, ay]: [f64; 2],
    base: f64,
    fix_period: f64,
    init_amount: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut denom = 0.5;
    if base > 1e-20 {
        #[allow(clippy::approx_constant)]
        const LOG_DB_E: f64 = 2.71828182845905;
        denom /= crate::java_log::log(LOG_DB_E * base);
    }
    denom *= init_amount;
    let mut fixpe = PI;
    if fix_period > 1e-20 {
        fixpe *= fix_period;
    }
    let mut fix_atan_period = 0.0;
    for _ in 0..7 {
        let mut adp = rng.random_int(10) - 5;
        if adp.abs() >= 3 {
            adp = 0;
        }
        fix_atan_period += f64::from(adp);
    }
    fix_atan_period *= fixpe;
    let dx = denom * crate::java_log::log(ax * ax + ay * ay);
    let dy = amount * (crate::fast_atan::atan2(ay, ax) + fix_atan_period);
    [dx, dy]
}

pub(crate) fn cpow3([ax, ay]: [f64; 2], p: CPow3, amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let ang = 2.0 * PI / p.divisor;
    let log_d = if p.d < 0.0 {
        -crate::java_log::log(-p.d)
    } else {
        crate::java_log::log(p.d)
    };
    let p_a = crate::fast_atan::atan2(log_d * p.r, 2.0 * PI);
    let cos_pa = crate::fast_sin::cos(p_a);
    let sin_pa = crate::fast_sin::sin(p_a);
    let tc = cos_pa * p.r * cos_pa / p.divisor;
    let td = cos_pa * p.r * sin_pa / p.divisor;
    let half_c = tc / 2.0;
    let half_d = td / 2.0;
    let coeff = if td == 0.0 {
        0.0
    } else {
        -0.095 * p.spread / td
    };

    let mut a = crate::fast_atan::atan2(ay, ax);
    if a < 0.0 {
        a += 2.0 * PI;
    }
    if crate::fast_sin::cos(a / 2.0) < rng.next() * 2.0 - 1.0 {
        a -= 2.0 * PI;
    }
    let dir = if rng.next() < 0.5 {
        2.0 * PI
    } else {
        -2.0 * PI
    };
    a += dir * fast_round(crate::java_log::log(rng.next()) * coeff);
    let lnr2 = crate::java_log::log(ax * ax + ay * ay);
    let r = amount * crate::fast_ejulia::exp(half_c * lnr2 - td * a);
    let th = tc * a + half_d * lnr2 + ang * (p.divisor * rng.next()).floor();
    [r * crate::fast_sin::cos(th), r * crate::fast_sin::sin(th)]
}

pub(crate) fn scry_3d([ax, ay, az]: [f64; 3], amount: f64) -> [f64; 3] {
    let inv = 1.0 / (amount + SMALL_EPSILON);
    let t = ax * ax + ay * ay + az * az;
    let r = 1.0 / (crate::fast_sqrt::sqrt(t) * (t + inv));
    let kikr = crate::fast_atan::atan2(ay, ax);
    let footzee = if az != 0.0 { az } else { kikr };
    [ax * r, ay * r, footzee * r]
}

pub(crate) fn conic(
    [ax, ay]: [f64; 2],
    eccentricity: f64,
    holes: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let psqrt = precalc_sqrt(ax, ay);
    let ct = ax / psqrt;
    let r = amount * (rng.next() - holes) * eccentricity / (1.0 + eccentricity * ct) / psqrt;
    [r * ax, r * ay]
}

pub(crate) fn layered_spiral([ax, ay]: [f64; 2], radius: f64, amount: f64) -> [f64; 2] {
    let a = ax * radius;
    let t = ax * ax + ay * ay + EPSILON;
    [
        amount * a * crate::fast_sin::cos(t),
        amount * a * crate::fast_sin::sin(t),
    ]
}

pub(crate) fn flower(
    [ax, ay]: [f64; 2],
    holes: f64,
    petals: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> Option<[f64; 2]> {
    let theta = crate::fast_atan::atan2(ay, ax);
    let d = precalc_sqrt(ax, ay);
    if d == 0.0 {
        return None;
    }
    let r = amount * (rng.next() - holes) * crate::fast_sin::cos(petals * theta) / d;
    Some([r * ax, r * ay])
}

pub(crate) fn loonie_3d([ax, ay, az]: [f64; 3], amount: f64) -> Option<[f64; 3]> {
    let sqrvvar = amount * amount;
    // Matches JWildfire 9.20 Loonie_3DFunc which calls Java Math.atan2 (FDLIBM).
    let kikr = crate::java_log::atan2(ay, ax);
    let ef_tez = if az == 0.0 { kikr } else { az };
    let r2 = ax * ax + ay * ay + ef_tez * ef_tez;
    if r2 < EPSILON {
        return None;
    }
    if r2 < sqrvvar {
        let r = amount * crate::fast_sqrt::sqrt(sqrvvar / r2 - 1.0);
        Some([r * ax, r * ay, r * ef_tez * 0.5])
    } else {
        Some([amount * ax, amount * ay, amount * ef_tez * 0.5])
    }
}

pub(crate) fn epispiral_wf([ax, ay]: [f64; 2], waves: f64, amount: f64) -> Option<[f64; 2]> {
    let a = crate::fast_atan::atan2(ax, ay);
    let d = crate::fast_sin::cos(waves * a);
    if d == 0.0 {
        return None;
    }
    let r = 0.5 / d;
    let nx = crate::fast_sin::sin(a) * r;
    let ny = crate::fast_sin::cos(a) * r;
    Some([amount * nx, amount * ny])
}

pub(crate) fn waves2_wf([ax, ay]: [f64; 2], p: Waves2Wf, amount: f64) -> [f64; 2] {
    let dx_damp = if p.dampx.abs() < EPSILON {
        1.0
    } else {
        crate::fast_ejulia::exp(p.dampx)
    };
    let dy_damp = if p.dampy.abs() < EPSILON {
        1.0
    } else {
        crate::fast_ejulia::exp(p.dampy)
    };
    let wx = if p.use_cos_x == 1 {
        crate::fast_sin::cos(ay * p.freqx)
    } else {
        crate::fast_sin::sin(ay * p.freqx)
    };
    let wy = if p.use_cos_y == 1 {
        crate::fast_sin::cos(ax * p.freqy)
    } else {
        crate::fast_sin::sin(ax * p.freqy)
    };
    [
        amount * (ax + dx_damp * p.scalex * wx) * dx_damp,
        amount * (ay + dy_damp * p.scaley * wy) * dy_damp,
    ]
}

pub(crate) fn waves4_wf([ax, ay]: [f64; 2], p: Waves2Wf, amount: f64) -> [f64; 2] {
    let dx_damp = if p.dampx.abs() < EPSILON {
        1.0
    } else {
        crate::fast_ejulia::exp(p.dampx)
    };
    let dy_damp = if p.dampy.abs() < EPSILON {
        1.0
    } else {
        crate::fast_ejulia::exp(p.dampy)
    };
    let tx = ay * p.freqx;
    let ty = ax * p.freqy;
    let sx = if p.use_cos_x == 1 {
        dx_damp
            * p.scalex
            * crate::fast_sin::cos(tx)
            * crate::fast_sin::sin(tx)
            * crate::fast_sin::cos(tx)
    } else {
        dx_damp
            * p.scalex
            * crate::fast_sin::sin(tx)
            * crate::fast_sin::cos(tx)
            * crate::fast_sin::sin(tx)
    };
    let sy = if p.use_cos_y == 1 {
        dy_damp
            * p.scaley
            * crate::fast_sin::cos(ty)
            * crate::fast_sin::sin(ty)
            * crate::fast_sin::cos(ty)
    } else {
        dy_damp
            * p.scaley
            * crate::fast_sin::sin(ty)
            * crate::fast_sin::cos(ty)
            * crate::fast_sin::sin(ty)
    };
    [amount * (ax + sx) * dx_damp, amount * (ay + sy) * dy_damp]
}

pub(crate) fn post_julia3dq(
    [px, py, pz]: [f64; 3],
    power: i32,
    divisor: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let inv_power = f64::from(divisor) / f64::from(power);
    let abs_inv_power = inv_power.abs();
    let half_inv_power = 0.5 * inv_power - 0.5;
    let inv_power_2pi = TAU / f64::from(power);
    let a = crate::fast_atan::atan2(py, px) * inv_power
        + f64::from(rng.random_int(i32::MAX)) * inv_power_2pi;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let z = pz * abs_inv_power;
    let r2d = px * px + py * py;
    let mut r = amount * crate::fast_pow::pow(r2d + z * z, half_inv_power);
    let nz = r * z;
    r *= crate::fast_sqrt::sqrt(r2d);
    [r * cosa, r * sina, nz]
}

pub(crate) fn lissajous(p: Lissajous, amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let t = (p.tmax - p.tmin) * rng.next() + p.tmin;
    let y = rng.next() - 0.5;
    let x1 = crate::fast_sin::sin(p.a * t + p.d);
    let y1 = crate::fast_sin::sin(p.b * t);
    [
        amount * (x1 + p.c * t + p.e * y),
        amount * (y1 + p.c * t + p.e * y),
    ]
}

pub(crate) fn cell([ax, ay]: [f64; 2], size: f64, amount: f64) -> [f64; 2] {
    let inv_cell_size = 1.0 / size;
    let mut x = (ax * inv_cell_size).floor() as i32;
    let mut y = (ay * inv_cell_size).floor() as i32;
    let dx = ax - f64::from(x) * size;
    let dy = ay - f64::from(y) * size;
    if y >= 0 {
        if x >= 0 {
            y = y.wrapping_mul(2);
            x = x.wrapping_mul(2);
        } else {
            y = y.wrapping_mul(2);
            x = -(x.wrapping_mul(2).wrapping_add(1));
        }
    } else if x >= 0 {
        y = -(y.wrapping_mul(2).wrapping_add(1));
        x = x.wrapping_mul(2);
    } else {
        y = -(y.wrapping_mul(2).wrapping_add(1));
        x = -(x.wrapping_mul(2).wrapping_add(1));
    }
    [
        amount * (dx + f64::from(x) * size),
        -(amount * (dy + f64::from(y) * size)),
    ]
}

pub(crate) fn cell2(
    [ax, ay]: [f64; 2],
    p: Cell2,
    amount: f64,
    rng: &mut Marsaglia,
    out: &mut [f64; 2],
) {
    let inv_cell_size = p.a / p.size;
    let mut x = f64::from((ax * inv_cell_size).floor() as i32);
    let mut y = f64::from((ay * inv_cell_size).floor() as i32);
    let dx = ax - x * p.size;
    let dy = ay - y * p.size;
    if y >= 0.0 {
        if x >= 0.0 {
            y *= p.space_ya;
            x *= p.space_xa;
        } else {
            y *= p.space_yb;
            x = -(p.space_xb * x + p.move_xa);
        }
    } else if x >= 0.0 {
        y = -(p.space_yc * y + p.move_ya);
        x *= p.space_xc;
    } else {
        y = -(p.space_yd * y + p.move_yb);
        x = -(p.space_xd * x + p.move_xb);
    }
    out[0] += amount * (dx + x * p.size);
    out[1] -= amount * (dy + y * p.size);
    if p.mirror_x > 0 && rng.next() < 0.5 {
        out[0] = -out[0];
    }
    if p.mirror_y > 0 && rng.next() < 0.5 {
        out[1] = -out[1];
    }
}

pub(crate) fn trade([ax, ay]: [f64; 2], p: TradeVar, amount: f64) -> [f64; 2] {
    let c1 = p.r1 + p.d1;
    let c2 = p.r2 + p.d2;
    if ax > 0.0 {
        let mut r = crate::fast_sqrt::sqrt((c1 - ax) * (c1 - ax) + ay * ay);
        if r <= p.r1 {
            r *= p.r2 / p.r1;
            let a = crate::fast_atan::atan2(ay, c1 - ax);
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            [amount * (r * c - c2), amount * r * s]
        } else {
            [amount * ax, amount * ay]
        }
    } else {
        let mut r = crate::fast_sqrt::sqrt((-c2 - ax) * (-c2 - ax) + ay * ay);
        if r <= p.r2 {
            r *= p.r1 / p.r2;
            let a = crate::fast_atan::atan2(ay, -c2 - ax);
            let s = crate::fast_sin::sin(a);
            let c = crate::fast_sin::cos(a);
            [amount * (r * c + c1), amount * r * s]
        } else {
            [amount * ax, amount * ay]
        }
    }
}

pub(crate) fn yin_yang(
    [ax, ay]: [f64; 2],
    p: YinYang,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let sina = crate::fast_sin::sin(PI * p.ang1);
    let cosa = crate::fast_sin::cos(PI * p.ang1);
    let sinb = crate::fast_sin::sin(PI * p.ang2);
    let cosb = crate::fast_sin::cos(PI * p.ang2);
    let mut xx = ax;
    let mut yy = ay;
    let mut inv = 1.0;
    let mut rr = p.radius;
    let r2 = xx * xx + yy * yy;
    if r2 < 1.0 {
        let mut nx = xx * cosa - yy * sina;
        let mut ny = xx * sina + yy * cosa;
        if p.dual_t && rng.next() > 0.5 {
            inv = -1.0;
            rr = 1.0 - p.radius;
            nx = xx * cosb - yy * sinb;
            ny = xx * sinb + yy * cosb;
        }
        xx = nx;
        yy = ny;
        if yy > 0.0 {
            let t = crate::fast_sqrt::sqrt(1.0 - yy * yy);
            let k = xx / t;
            let t1 = (t - 0.5) * 2.0;
            let alfa = (1.0 - k) * 0.5;
            let beta = 1.0 - alfa;
            let dx = alfa * (rr - 1.0);
            let k1 = alfa * rr + beta;
            [
                amount * (t1 * k1 + dx) * inv,
                amount * crate::fast_sqrt::sqrt(1.0 - t1 * t1) * k1 * inv,
            ]
        } else {
            [
                amount * (xx * (1.0 - rr) + rr) * inv,
                amount * (yy * (1.0 - rr)) * inv,
            ]
        }
    } else if p.outside {
        [amount * ax, amount * ay]
    } else {
        [0.0, 0.0]
    }
}

pub(crate) fn post_mandelbox3d_crop(
    out: &mut [f64; 3],
    hidden: &mut bool,
    p: PostMandelbox3dCrop,
    amount: f64,
) {
    let mut x = out[0] * 6.0;
    let mut y = out[1] * 6.0;
    let mut z = out[2] * 6.0;
    let x1 = x;
    let y1 = y;
    let z1 = z;
    let r = p.radius;
    for _ in 0..p.iterations {
        if x > 1.0 {
            x = 2.0 - x;
        } else if x < -1.0 {
            x = -2.0 - x;
        }
        if y > 1.0 {
            y = 2.0 - y;
        } else if y < -1.0 {
            y = -2.0 - y;
        }
        if z > 1.0 {
            z = 2.0 - z;
        } else if z < -1.0 {
            z = -2.0 - z;
        }
        x *= p.f;
        y *= p.f;
        z *= p.f;

        let mag = crate::fast_sqrt::sqrt(x * x + y * y + z * z);
        if mag < r {
            let rr = r * r;
            x /= rr;
            y /= rr;
            z /= rr;
        } else if mag < 1.0 {
            let mm = mag * mag;
            x /= mm;
            y /= mm;
            z /= mm;
        }
        x *= p.scale;
        y *= p.scale;
        z *= p.scale;
        x += x1;
        y += y1;
        z += z1;

        if mag < p.bailout {
            *hidden = false;
            out[0] *= amount;
            out[1] *= amount;
            out[2] *= amount;
        } else {
            *hidden = true;
            *out = [0.0, 0.0, 0.0];
        }
    }
}

pub(crate) fn splits3d([ax, ay, az]: [f64; 3], [px, py, pz]: [f64; 3], amount: f64) -> [f64; 3] {
    let dx = if ax >= 0.0 {
        amount * (ax + px)
    } else {
        amount * (ax - px)
    };
    let dy = if ay >= 0.0 {
        amount * (ay + py)
    } else {
        amount * (ay - py)
    };
    let dz = if az >= 0.0 {
        amount * (az + pz)
    } else {
        amount * (az - pz)
    };
    [dx, dy, dz]
}

pub(crate) fn wdisc([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let mut a = PI / (crate::fast_sqrt::sqrt(ax * ax + ay * ay) + 1.0);
    let r = crate::fast_atan::atan2(ay, ax) * FRAC_1_PI;
    if r > 0.0 {
        a = PI - a;
    }
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    [amount * r * cosa, amount * r * sina]
}

pub(crate) fn hole([ax, ay]: [f64; 2], a_param: f64, inside: bool, amount: f64) -> [f64; 2] {
    let alpha = crate::fast_atan::atan2(ay, ax);
    let delta = crate::formula::fast_math_pow(alpha / PI + 1.0, a_param);
    let r = if inside {
        amount * delta / (ax * ax + ay * ay + delta)
    } else {
        amount * crate::fast_sqrt::sqrt(ax * ax + ay * ay + delta)
    };
    [
        r * crate::fast_sin::cos(alpha),
        r * crate::fast_sin::sin(alpha),
    ]
}

pub(crate) fn curve([ax, ay]: [f64; 2], p: CurveVar, amount: f64) -> [f64; 2] {
    let pc_xlen = (p.xlength * p.xlength).max(1e-20);
    let pc_ylen = (p.ylength * p.ylength).max(1e-20);
    [
        amount * (ax + p.xamp * crate::fast_ejulia::exp(-ay * ay / pc_xlen)),
        amount * (ay + p.yamp * crate::fast_ejulia::exp(-ax * ax / pc_ylen)),
    ]
}

pub(crate) fn log_tile2(
    [ax, ay, az]: [f64; 3],
    [sx_p, sy_p, sz_p]: [f64; 3],
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let sx = if rng.next() < 0.5 { sx_p } else { -sx_p };
    let sy = if rng.next() < 0.5 { sy_p } else { -sy_p };
    let sz = if rng.next() < 0.5 { sz_p } else { -sz_p };
    [
        amount * (ax + sx * fast_round(crate::java_log::log(rng.next()))),
        amount * (ay + sy * fast_round(crate::java_log::log(rng.next()))),
        amount * (az + sz * fast_round(crate::java_log::log(rng.next()))),
    ]
}

pub(crate) fn cannabiscurve_wf(
    [ax, ay]: [f64; 2],
    filled: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut a = crate::fast_atan::atan2(ax, ay);
    let mut r = (1.0 + 9.0 / 10.0 * crate::fast_sin::cos(8.0 * a))
        * (1.0 + 1.0 / 10.0 * crate::fast_sin::cos(24.0 * a))
        * (9.0 / 10.0 + 1.0 / 10.0 * crate::fast_sin::cos(200.0 * a))
        * (1.0 + crate::fast_sin::sin(a));
    a += PI / 2.0;
    if filled > 0.0 && filled > rng.next() {
        r *= rng.next();
    }
    let nx = crate::fast_sin::sin(a) * r;
    let ny = crate::fast_sin::cos(a) * r;
    [amount * nx, amount * ny]
}

pub(crate) fn panorama1([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let aux = 1.0 / crate::fast_sqrt::sqrt(ax * ax + ay * ay + 1.0);
    let x1 = ax * aux;
    let y1 = ay * aux;
    let aux = crate::fast_sqrt::sqrt(x1 * x1 + y1 * y1);
    [
        amount * crate::fast_atan::atan2(x1, y1) * FRAC_1_PI,
        amount * (aux - 0.5),
    ]
}

pub(crate) fn blocky(
    [ax, ay]: [f64; 2],
    px: f64,
    py: f64,
    mp: f64,
    init_amount: f64,
    amount: f64,
) -> [f64; 2] {
    let v = init_amount / FRAC_PI_2;
    let t = (crate::fast_sin::cos(ax) + crate::fast_sin::cos(ay)) / mp + 1.0;
    let r = amount / t;
    let tmp = ay * ay + ax * ax + 1.0;
    let x2 = 2.0 * ax;
    let y2 = 2.0 * ay;
    let xmax = 0.5 * (crate::fast_sqrt::sqrt(tmp + x2) + crate::fast_sqrt::sqrt(tmp - x2));
    let ymax = 0.5 * (crate::fast_sqrt::sqrt(tmp + y2) + crate::fast_sqrt::sqrt(tmp - y2));
    let sqrt_safe = |val: f64| {
        if val < 0.0 {
            0.0
        } else {
            crate::fast_sqrt::sqrt(val)
        }
    };
    let a = ax / xmax;
    let b = sqrt_safe(1.0 - a * a);
    let dx = v * crate::fast_atan::atan2(a, b) * r * px;
    let a = ay / ymax;
    let b = sqrt_safe(1.0 - a * a);
    let dy = v * crate::fast_atan::atan2(a, b) * r * py;
    [dx, dy]
}

pub(crate) fn rational3([ax, ay]: [f64; 2], p: Rational3, amount: f64) -> [f64; 2] {
    let xsqr = ax * ax;
    let ysqr = ay * ay;
    let xcb = xsqr * ax;
    let ycb = ysqr * ay;
    let zt3 = xcb - 3.0 * ax * ysqr;
    let zt2 = xsqr - ysqr;
    let zb3 = 3.0 * xsqr * ay - ycb;
    let zb2 = 2.0 * ax * ay;
    let tr = (p.a * zt3) + (p.b * zt2) + (p.c * ax) + p.d;
    let ti = (p.a * zb3) + (p.b * zb2) + (p.c * ay);
    let br = (p.e * zt3) + (p.f * zt2) + (p.g * ax) + p.h;
    let bi = (p.e * zb3) + (p.f * zb2) + (p.g * ay);
    let r3den = 1.0 / (br * br + bi * bi);
    [
        amount * (tr * br + ti * bi) * r3den,
        amount * (ti * br - tr * bi) * r3den,
    ]
}

pub(crate) fn dc_perlin(
    [ax, ay]: [f64; 2],
    p: DcPerlin,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], f64) {
    let mut notch_bottom = p.select_centre - p.select_range;
    if notch_bottom > 0.75 {
        notch_bottom = 0.75;
    }
    if notch_bottom < -2.0 {
        notch_bottom = -3.0;
    }
    let notch_top = (p.select_centre + p.select_range).clamp(-0.75, 3.0);

    let mut vx = 0.0;
    let mut vy = 0.0;
    let mut noise_val;
    let mut t = 0_i32;
    loop {
        let mut e = 0.0;
        if amount == 0.0 {
            vx = ax;
            vy = ay;
        } else {
            match p.shape {
                0 => {
                    vx = (1.0 + p.edge) * ((if p.color_only { ax } else { rng.next() }) - 0.5);
                    vy = (1.0 + p.edge) * ((if p.color_only { ay } else { rng.next() }) - 0.5);
                    let r = if vx * vx > vy * vy { vx } else { vy };
                    if r > 1.0 - p.edge {
                        e = 0.5 * (r - 1.0 + p.edge) / p.edge;
                    }
                }
                1 => {
                    let mut r = rng.next() + rng.next();
                    if r > 1.0 {
                        r = 2.0 - r;
                    }
                    r *= 1.0 + p.edge;
                    if r > 1.0 - p.edge {
                        e = 0.5 * (r - 1.0 + p.edge) / p.edge;
                    }
                    let theta = rng.next() * TAU;
                    vx = 0.5 * r * crate::fast_sin::sin(theta);
                    vy = 0.5 * r * crate::fast_sin::cos(theta);
                }
                2 => {
                    let r = (1.0 + p.edge) * rng.next();
                    if r > 1.0 - p.edge {
                        e = 0.5 * (r - 1.0 + p.edge) / p.edge;
                    }
                    let theta = rng.next() * TAU;
                    vx = 0.5 * r * crate::fast_sin::sin(theta);
                    vy = 0.5 * r * crate::fast_sin::cos(theta);
                }
                _ => {}
            }
        }

        let v = match p.map {
            0 => [p.scale * vx, p.scale * vy, p.scale * p.z],
            1 => {
                let r = 1.0 / (vx * vx + vy * vy + SMALL_EPSILON);
                [p.scale * vx * r, p.scale * vy * r, p.scale * p.z]
            }
            2 => {
                let r = 1.0 / (vx * vx + vy * vy + 0.5);
                [p.scale * vx * r, p.scale * vy * r, p.scale * p.z]
            }
            3 => {
                let r = 1.0 / (vx * vx + vy * vy + 0.25);
                [p.scale * vx * r, p.scale * vy * r, p.scale * p.z]
            }
            4 => {
                let r = 0.25 - (vx * vx + vy * vy);
                let r = crate::fast_sqrt::sqrt(if r < 0.0 { -r } else { r });
                [p.scale * vx, p.scale * vy, p.scale * (r + p.z)]
            }
            5 => {
                let r = 0.25 - (vx * vx + vy * vy);
                let r = crate::fast_sqrt::sqrt(if r < 0.0 { -r } else { r });
                [p.scale * vx, p.scale * vy, p.scale * (2.0 * r + p.z)]
            }
            _ => [0.0, 0.0, 0.0],
        };

        let mut u = v;
        let mut a = 1.0;
        let mut sum = 0.0;
        for _ in 0..p.octaves {
            sum += crate::direct_perlin::simplex(u) / a;
            a *= p.amps;
            u[0] *= p.freqs;
            u[1] *= p.freqs;
            u[2] *= p.freqs;
        }
        noise_val = sum;
        if noise_val > 0.0 {
            e = noise_val * (1.0 + e * e * 20.0) + 2.0 * e;
        } else {
            e = noise_val * (1.0 + e * e * 20.0) - 2.0 * e;
        }
        let cond = (e < notch_bottom || e > notch_top) && t < p.select_bailout;
        t += 1;
        if !cond {
            break;
        }
    }

    let col = p.centre + p.range * noise_val;
    ([amount * vx, amount * vy], col - col.floor())
}

pub(crate) fn tqmirror([x, y]: [f64; 2], p: TqMirror, amount: f64) -> ([f64; 2], bool) {
    if amount * p.d + x < p.l || amount * p.e + y < p.m {
        if p.var_type != 0 {
            return ([x * p.r, y * p.s], false);
        }
        return ([y * p.r, x * p.s], true);
    }
    let delta = if x < p.n && y < p.o {
        [x + amount * p.f, y + amount * p.g]
    } else {
        let in_box = x + p.q < amount
            && y < amount * p.a
            && x + amount * p.b > p.l
            && y + amount * p.c > p.p;
        match p.mode {
            0 => {
                if in_box {
                    [-(y * p.h), -(x * p.i)]
                } else {
                    [x * p.j, y * p.k]
                }
            }
            1 => {
                if in_box {
                    [-(y * p.h), -(x * p.i)]
                } else {
                    [-(x * p.j), -(y * p.k)]
                }
            }
            2 => {
                if in_box {
                    [y * p.h, -(x * p.i)]
                } else {
                    [x * p.j, -(y * p.k)]
                }
            }
            _ => [0.0, 0.0],
        }
    };
    (delta, true)
}

pub(crate) fn prepost_affine_inv(
    [ax, ay, az]: [f64; 3],
    p: PrePostAffine,
    amount: f64,
) -> [f64; 3] {
    if amount == 0.0 {
        return [ax, ay, az];
    }
    let x = ax - p.move_v[0];
    let y = ay - p.move_v[1];
    let z = az - p.move_v[2];
    [
        (p.icoef[0][0] * x + p.icoef[0][1] * y + p.icoef[0][2] * z) / (amount * p.scale[0]),
        (p.icoef[1][0] * x + p.icoef[1][1] * y + p.icoef[1][2] * z) / (amount * p.scale[1]),
        (p.icoef[2][0] * x + p.icoef[2][1] * y + p.icoef[2][2] * z) / (amount * p.scale[2]),
    ]
}

pub(crate) fn prepost_affine_post(
    [px, py, pz]: [f64; 3],
    p: PrePostAffine,
    amount: f64,
) -> [f64; 3] {
    if amount == 0.0 {
        return [px, py, pz];
    }
    let x = amount * p.scale[0] * px;
    let y = amount * p.scale[1] * py;
    let z = amount * p.scale[2] * pz;
    [
        p.coef[0][0] * x + p.coef[0][1] * y + p.coef[0][2] * z + p.move_v[0],
        p.coef[1][0] * x + p.coef[1][1] * y + p.coef[1][2] * z + p.move_v[1],
        p.coef[2][0] * x + p.coef[2][1] * y + p.coef[2][2] * z + p.move_v[2],
    ]
}

pub(crate) fn post_axis_symmetry_wf(
    out: &mut [f64; 3],
    color: &mut f64,
    p: PostAxisSymmetryWf,
    init_amount: f64,
    amount: f64,
    rng: &mut Marsaglia,
) {
    if amount.abs() <= EPSILON {
        return;
    }
    let a = p.rotation * TAU / 180.0 / 2.0;
    let do_rotate = a.abs() > EPSILON;
    let sina = crate::fast_sin::sin(a);
    let cosa = crate::fast_sin::cos(a);
    let halve_dist = init_amount / 2.0;
    match p.axis {
        0 => {
            let mut dx = out[0] - p.centre[0];
            if rng.next() < 0.5 {
                let mut ax = p.centre[0] + dx + halve_dist;
                let mut ay = out[1];
                if do_rotate {
                    dx = ax - p.centre[0];
                    let dy = ay - p.centre[1];
                    ax = p.centre[0] + dx * cosa + dy * sina;
                    ay = p.centre[1] + dy * cosa - dx * sina;
                }
                out[0] = ax;
                out[1] = ay;
                *color = (*color + p.shift1[0]) % 1.0;
            } else {
                let mut bx = p.centre[0] - dx - halve_dist;
                let mut by = out[1];
                if do_rotate {
                    dx = bx - p.centre[0];
                    let dy = by - p.centre[1];
                    bx = p.centre[0] + dx * cosa - dy * sina;
                    by = p.centre[1] + dy * cosa + dx * sina;
                }
                out[0] = bx;
                out[1] = by;
                *color = (*color + p.shift2[0]) % 1.0;
            }
        }
        1 => {
            let mut dy = out[1] - p.centre[1];
            if rng.next() < 0.5 {
                let mut ax = out[0];
                let mut ay = p.centre[1] + dy + halve_dist;
                if do_rotate {
                    let dx = ax - p.centre[0];
                    dy = ay - p.centre[1];
                    ax = p.centre[0] + dx * cosa + dy * sina;
                    ay = p.centre[1] + dy * cosa - dx * sina;
                }
                out[0] = ax;
                out[1] = ay;
                *color = (*color + p.shift1[1]) % 1.0;
            } else {
                let mut bx = out[0];
                let mut by = p.centre[1] - dy - halve_dist;
                if do_rotate {
                    let dx = bx - p.centre[0];
                    dy = by - p.centre[1];
                    bx = p.centre[0] + dx * cosa - dy * sina;
                    by = p.centre[1] + dy * cosa + dx * sina;
                    // Matches JWildfire 9.20 PostAxisSymmetryWFFunc verbatim.
                    *color = (*color + p.shift2[1]) % 1.0;
                }
                out[0] = bx;
                out[1] = by;
            }
        }
        _ => {
            let mut dz = out[2] - p.centre[2];
            if rng.next() < 0.5 {
                let mut ax = out[0];
                let mut az = p.centre[2] + dz + halve_dist;
                if do_rotate {
                    let dx = ax - p.centre[0];
                    dz = az - p.centre[2];
                    ax = p.centre[0] + dx * cosa + dz * sina;
                    // Matches JWildfire 9.20 PostAxisSymmetryWFFunc verbatim (centre_y).
                    az = p.centre[1] + dz * cosa - dx * sina;
                }
                out[0] = ax;
                out[2] = az;
                *color = (*color + p.shift1[2]) % 1.0;
            } else {
                let mut bx = out[0];
                let mut bz = p.centre[2] - dz - halve_dist;
                if do_rotate {
                    let dx = bx - p.centre[0];
                    dz = bz - p.centre[2];
                    bx = p.centre[0] + dx * cosa - dz * sina;
                    bz = p.centre[1] + dz * cosa + dx * sina;
                }
                out[0] = bx;
                out[2] = bz;
                *color = (*color + p.shift2[2]) % 1.0;
            }
        }
    }
}

pub(crate) fn bubble_wf([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 3] {
    let r = (ax * ax + ay * ay) / 4.0 + 1.0;
    let t = amount / r;
    let dz = if rng.next() < 0.5 {
        -(amount * (2.0 / r - 1.0))
    } else {
        amount * (2.0 / r - 1.0)
    };
    [t * ax, t * ay, dz]
}

pub(crate) fn waves23(
    [ax, ay]: [f64; 2],
    scalex: f64,
    scaley: f64,
    freqx: f64,
    freqy: f64,
    amount: f64,
) -> [f64; 2] {
    const M_1_2PI: f64 = FRAC_1_PI / 2.0;
    let mx = ay * freqx * M_1_2PI;
    let mut fx = mx - mx.floor();
    if fx > 0.5 {
        fx = 0.5 - fx;
    }
    let my = ax * freqy * M_1_2PI;
    let mut fy = my - my.floor();
    if fy > 0.5 {
        fy = 0.5 - fy;
    }
    [amount * (ax + fx * scalex), amount * (ay + fy * scaley)]
}

pub(crate) fn pre_sinusoidal3d([ax, ay, az]: [f64; 3], amount: f64) -> [f64; 3] {
    let nx = amount * crate::fast_sin::sin(ax);
    let ny = amount * crate::fast_sin::sin(ay);
    let nz = amount * crate::fast_atan::atan2(nx * nx, ny * ny) * crate::fast_sin::cos(az);
    [nx, ny, nz]
}

pub(crate) fn power_var([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let psqrt = precalc_sqrt(ax, ay);
    let sin_a = ax / psqrt;
    let cos_a = ay / psqrt;
    let r = amount * crate::fast_pow::pow(psqrt, sin_a);
    [r * cos_a, r * sin_a]
}

pub(crate) fn parabola(
    [ax, ay]: [f64; 2],
    width: f64,
    height: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let r = precalc_sqrt(ax, ay);
    let sr = crate::fast_sin::sin(r);
    let cr = crate::fast_sin::cos(r);
    [
        height * amount * sr * sr * rng.next(),
        width * amount * cr * rng.next(),
    ]
}

pub(crate) fn onion([ax, ay, az]: [f64; 3], cx: f64, cy: f64, amount: f64) -> [f64; 3] {
    let r0 = if amount == 0.0 { 1.0 } else { amount };
    let x0 = ax - cx;
    let y0 = ay - cy;
    let d0 = x0 * x0 + y0 * y0;
    let dr = crate::fast_sqrt::sqrt(d0);
    #[allow(clippy::approx_constant)]
    const ONION_SQRT2_A: f64 = 1.41421356;
    #[allow(clippy::approx_constant)]
    const ONION_SQRT2_B: f64 = 1.414213569;
    let (mut x1, mut y1, z1) = if d0 <= r0 * r0 {
        (x0, y0, -crate::fast_sqrt::sqrt(r0 * r0 - d0))
    } else if 2.0 * r0 - dr > r0 / ONION_SQRT2_A {
        let x1 = (2.0 * r0 - dr) * x0 / dr;
        let y1 = (2.0 * r0 - dr) * y0 / dr;
        let z1 = crate::fast_sqrt::sqrt(r0 * r0 - (x1 * x1 + y1 * y1));
        (x1, y1, z1)
    } else {
        let z1 = crate::fast_ejulia::exp(dr - r0 - (r0 - r0 / ONION_SQRT2_B)) - 1.0
            + (r0 / ONION_SQRT2_B);
        let x1 = (2.0 * r0 - dr) * x0 / dr;
        let y1 = (2.0 * r0 - dr) * y0 / dr;
        (x1, y1, z1)
    };
    x1 += cx;
    y1 += cy;
    [x1, y1, z1 + az]
}

pub(crate) fn spirograph(p: Spirograph, amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let t = (p.tmax - p.tmin) * rng.next() + p.tmin;
    let y = (p.ymax - p.ymin) * rng.next() + p.ymin;
    let ab = p.a + p.b;
    let x1 = ab * crate::fast_sin::cos(t) - p.c1 * crate::fast_sin::cos(ab / p.b * t);
    let y1 = ab * crate::fast_sin::sin(t) - p.c2 * crate::fast_sin::sin(ab / p.b * t);
    [
        amount * (x1 + p.d * crate::fast_sin::cos(t) + y),
        amount * (y1 + p.d * crate::fast_sin::sin(t) + y),
    ]
}

pub(crate) fn octagon(
    [ax, ay, az]: [f64; 3],
    [px, py, pz]: [f64; 3],
    mode: i32,
    amount: f64,
    out: &mut [f64; 3],
) {
    let x2 = ax * ax;
    let y2 = ay * ay;
    let mut r = x2 * x2 + y2 * y2 + 2.0 * az * az;
    if r == 0.0 {
        r = SMALL_EPSILON;
    }
    let mut t =
        ax.abs() + ay.abs() + 2.0 * crate::fast_sqrt::sqrt(if mode > 1 { az.abs() } else { az });
    if t == 0.0 {
        t = SMALL_EPSILON;
    }
    let (m, splits) = match mode {
        0 => {
            if r <= amount / 2.0 {
                (1.0 + 1.0 / t, true)
            } else {
                (1.0 / r, false)
            }
        }
        1 => {
            if r <= amount / 2.0 {
                (1.0 + 1.0 / t, true)
            } else if amount >= 0.0 {
                (1.0 / r + 1.0 / t, true)
            } else {
                (1.0 + 1.0 / r, true)
            }
        }
        2 => {
            if r <= amount / 2.0 {
                (1.0 + 1.0 / t, true)
            } else {
                (1.0 + 1.0 / r, false)
            }
        }
        3 => {
            if r <= amount / 2.0 {
                (1.0 / t, true)
            } else {
                (1.0 / r, false)
            }
        }
        4 => (1.0 / r, r <= amount / 2.0),
        5 => {
            if t <= amount / 2.0 {
                (1.0 / t, true)
            } else {
                (1.0 / r, false)
            }
        }
        6 => {
            if t <= amount / 2.0 {
                (1.0 + 1.0 / t, true)
            } else {
                (1.0 + 1.0 / r, false)
            }
        }
        _ => (1.0, false),
    };
    out[0] += amount * m * ax;
    out[1] += amount * m * ay;
    out[2] += amount * m * az;
    if splits {
        out[0] += amount * if ax >= 0.0 { ax + px } else { ax - px };
        out[1] += amount * if ay >= 0.0 { ay + py } else { ay - py };
        out[2] += amount * if az >= 0.0 { az + pz } else { az - pz };
    }
}

pub(crate) fn shredded(
    [ax, ay, az]: [f64; 3],
    p: Shredded,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let fx = (p.x2 * ax).floor();
    let fy = (p.y2 * ay).floor();
    let fz = (p.z2 * az).floor();
    let sx = crate::fast_sin::sin(p.x1 * fx);
    let cy = crate::fast_sin::cos(p.y1 * fy);
    let sz = crate::fast_sin::sin(p.z1 * fz);
    if p.blur != 0 {
        match p.var_type {
            2 => [
                amount * p.x3 * sx
                    + (p.x_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ax,
                amount * p.y3 * cy
                    + (p.y_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ay,
                amount * p.z3 * sz + (p.z_blur_amount * crate::fast_sin::sin(TAU * rng.next())),
            ],
            1 => [
                amount * p.x3 * sx
                    + (p.x_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ay,
                amount * p.y3 * cy
                    + (p.y_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ax,
                amount * p.z3 * sz + (p.z_blur_amount * crate::fast_sin::sin(TAU * rng.next())),
            ],
            0 => [
                amount * p.x3 * (sx + crate::fast_sin::cos(p.x1 * (p.x2 * ay).floor()))
                    + (p.x_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ay,
                amount * p.y3 * (cy + crate::fast_sin::sin(p.y1 * (p.y2 * ax).floor()))
                    + (p.y_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * ax,
                amount * p.z3 * (sz + crate::fast_sin::cos(p.z1 * fz))
                    + (p.z_blur_amount * crate::fast_sin::sin(TAU * rng.next())) * az,
            ],
            _ => [0.0, 0.0, 0.0],
        }
    } else {
        match p.var_type {
            2 => [
                amount * p.x3 * sx * ax,
                amount * p.y3 * cy * ay,
                amount * p.z3 * sz * az,
            ],
            1 => [
                amount * p.x3 * sx * ay,
                amount * p.y3 * cy * ax,
                amount * p.z3 * sz * az,
            ],
            0 => [
                amount * p.x3 * (sx + crate::fast_sin::cos(p.x1 * (p.x2 * ay).floor())) * ay,
                amount * p.y3 * (cy + crate::fast_sin::sin(p.y1 * (p.y2 * ax).floor())) * ax,
                amount * p.z3 * (sz + crate::fast_sin::cos(p.z1 * fz)) * az,
            ],
            _ => [0.0, 0.0, 0.0],
        }
    }
}

pub(crate) fn checks(
    [ax, ay]: [f64; 2],
    px: f64,
    py: f64,
    size: f64,
    rnd: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let cs = 1.0 / (size + EPSILON);
    let ncx = -px;
    let ncy = -py;
    let is_xy =
        ((ax * cs).round_ties_even() as i32).wrapping_add((ay * cs).round_ties_even() as i32);
    let rnx = rnd * rng.next();
    let rny = rnd * rng.next();
    let (dx, dy) = if is_xy % 2 == 0 {
        (ncx + rnx, ncy)
    } else {
        (px, py + rny)
    };
    [amount * (ax + dx), amount * (ay + dy)]
}

pub(crate) fn fdisc([ax, ay]: [f64; 2], p: FDisc, amount: f64) -> [f64; 2] {
    let afactor = TAU / (precalc_sqrt(ax, ay) + p.ashift);
    let r = (crate::fast_atan::atan2(ay, ax) * FRAC_1_PI + p.rshift) * 0.5;
    let xfactor = crate::fast_sin::cos(afactor + p.xshift);
    let yfactor = crate::fast_sin::sin(afactor + p.yshift);
    let pr = amount * r;
    let prx = pr * xfactor;
    let pry = pr * yfactor;
    [
        (p.term1 * prx) + (p.term2 * ax * prx) + (p.term3 * ax * pr) + (p.term4 * ax),
        (p.term1 * pry) + (p.term2 * ay * pry) + (p.term3 * ay * pr) + (p.term4 * ay),
    ]
}

pub(crate) fn bbox3d(
    [dx, dy, dz]: [f64; 3],
    r: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> Option<[f64; 3]> {
    let length = |[a, b, c]: [f64; 3]| crate::fast_sqrt::sqrt(a * a + b * b + c * c);
    for _ in 0..50 {
        let x = rng.next() - 0.5;
        let y = rng.next() - 0.5;
        let z = rng.next() - 0.5;
        let px = x.abs() - dx;
        let py = y.abs() - dy;
        let pz = z.abs() - dz;
        let qx = (px + r).abs() - r;
        let qy = (py + r).abs() - r;
        let qz = (pz + r).abs() - r;
        let d1 = length([px.max(0.0), qy.max(0.0), qz.max(0.0)]) + px.max(qy.max(qz)).min(0.0);
        let d2 = length([qx.max(0.0), py.max(0.0), qz.max(0.0)]) + qx.max(py.max(qz)).min(0.0);
        let d3 = length([qx.max(0.0), qy.max(0.0), pz.max(0.0)]) + qx.max(qy.max(pz)).min(0.0);
        if d1.min(d2).min(d3) < 0.0 {
            return Some([amount * x, amount * y, amount * z]);
        }
    }
    None
}
