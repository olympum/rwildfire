// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::variation_kernels::{complex_radius, pow_signed, JavaComplex as Complex};
use super::{BlurState, Marsaglia};
use crate::scene::{
    CheckerboardWf, ConeVar, DcGnarly, DcKaleidotile, Disc3, ExpMulti, Glitchy1, Glitchy2,
    Gridout3D, Hourglass3D, Hypertile3D2b, Hypertile3Db, JubiQ, JuliaScope3Db, MandelbrotVar,
    NPolar, NgonVar, PRose3D, PixelFlow, PostBWraps2, PrimitivesWf, Rhodonea, STwin, Vibration2,
};
use std::f64::consts::{FRAC_1_PI, FRAC_2_PI, FRAC_PI_2, PI, TAU};

const SMALL_EPSILON: f64 = 1.0e-300;
const EPSILON: f64 = 0.00000001;

#[inline]
fn sin(x: f64) -> f64 {
    crate::fast_sin::sin(x)
}

#[inline]
fn cos(x: f64) -> f64 {
    crate::fast_sin::cos(x)
}

#[inline]
fn tan(x: f64) -> f64 {
    crate::fast_tan::tan(x)
}

#[inline]
fn atan(x: f64) -> f64 {
    crate::fast_atan::atan(x)
}

#[inline]
fn atan2(y: f64, x: f64) -> f64 {
    crate::fast_atan::atan2(y, x)
}

#[inline]
fn sqrt(x: f64) -> f64 {
    crate::fast_sqrt::sqrt(x)
}

#[inline]
fn pow(a: f64, b: f64) -> f64 {
    pow_signed(a, b)
}

#[inline]
fn log(x: f64) -> f64 {
    crate::java_log::log(x)
}

#[inline]
fn exp(x: f64) -> f64 {
    crate::fast_ejulia::exp(x)
}

#[inline]
fn sinh(x: f64) -> f64 {
    crate::fast_ejulia::sinh(x)
}

#[inline]
fn cosh(x: f64) -> f64 {
    crate::fast_ejulia::cosh(x)
}

#[inline]
fn acos(x: f64) -> f64 {
    crate::fast_ejulia::acos(x)
}

#[inline]
fn precalc_sqrt(x: f64, y: f64) -> f64 {
    sqrt(x * x + y * y) + SMALL_EPSILON
}

#[inline]
fn precalc_atan(x: f64, y: f64) -> f64 {
    atan2(x, y)
}

#[inline]
fn precalc_atan_yx(x: f64, y: f64) -> f64 {
    atan2(y, x)
}

#[inline]
fn jenkins_hash(mut a: i32) -> f64 {
    a = (a ^ 61) ^ (a >> 16);
    a = a.wrapping_add(a << 3);
    a ^= a >> 4;
    a = a.wrapping_mul(0x27d4_eb2d_u32 as i32);
    a ^= a >> 15;
    f64::from(a) / f64::from(i32::MAX)
}

#[inline]
fn java_i32_from_f64(v: f64) -> i32 {
    if v.is_nan() {
        0
    } else if v >= f64::from(i32::MAX) {
        i32::MAX
    } else if v <= f64::from(i32::MIN) {
        i32::MIN
    } else {
        v as i32
    }
}

#[inline]
fn java_random_int(rng: &mut Marsaglia, max: i32) -> i32 {
    let v = (rng.next() * f64::from(max)) as i32;
    if v < max {
        v
    } else {
        max - 1
    }
}

#[inline]
fn java_util_random_first_double(seed: i32) -> f64 {
    const MULT: u64 = 0x0005_DEEC_E66D;
    const MASK: u64 = (1u64 << 48) - 1;
    let mut s = ((seed as i64 as u64) ^ MULT) & MASK;
    let mut next = |bits: u32| -> u32 {
        s = s.wrapping_mul(MULT).wrapping_add(11) & MASK;
        (s >> (48 - bits)) as u32
    };
    let hi = u64::from(next(26));
    let lo = u64::from(next(27));
    ((hi << 27) + lo) as f64 / ((1u64 << 53) as f64)
}

pub(crate) struct MandelbrotState {
    rand_gen: Marsaglia,
    x0: f64,
    y0: f64,
    z0: f64,
    p_idx: usize,
    xp: Vec<f64>,
    yp: Vec<f64>,
    zp: Vec<f64>,
}

impl MandelbrotState {
    pub(crate) fn new(seed: i32) -> Self {
        Self {
            rand_gen: Marsaglia::seeded(i64::from(seed)),
            x0: 0.0,
            y0: 0.0,
            z0: 0.0,
            p_idx: 0,
            xp: Vec::new(),
            yp: Vec::new(),
            zp: Vec::new(),
        }
    }

    pub(crate) fn step(
        &mut self,
        p: MandelbrotVar,
        amount: f64,
        rng: &mut Marsaglia,
        cancelled: &impl Fn() -> bool,
    ) -> [f64; 3] {
        let mut x1 = self.x0;
        let mut x = self.x0;
        let mut y1 = self.y0;
        let mut y = self.y0;
        let inverted = self.rand_gen.next() < f64::from(p.invert);
        let mut curr_iter = if inverted { 0 } else { p.iter };
        let mut k = 0;
        while {
            if cancelled() {
                return [0.0; 3];
            }
            let cond_k = k < 10;
            k += 1;
            cond_k
                && ((inverted && curr_iter < p.iter)
                    || (!inverted
                        && (curr_iter >= p.iter
                            || (p.skin < 1.0
                                && f64::from(curr_iter)
                                    < 0.1 * f64::from(p.iter) * (1.0 - p.skin)))))
        } {
            if self.x0 == 0.0 && self.y0 == 0.0 {
                if p.max_points > 0 {
                    let max_pts = p.max_points as usize;
                    if self.xp.len() >= max_pts {
                        self.x0 = self.xp[self.p_idx];
                        self.y0 = self.yp[self.p_idx];
                        self.z0 = self.zp[self.p_idx];
                        self.p_idx += 1;
                        if self.p_idx >= max_pts {
                            self.p_idx = 0;
                        }
                    } else {
                        self.x0 = (p.xmax - p.xmin) * self.rand_gen.next() + p.xmin;
                        self.y0 = (p.ymax - p.ymin) * self.rand_gen.next() + p.ymin;
                        self.z0 = self.rand_gen.next() * p.rnd_z_range;
                        self.xp.push(self.x0);
                        self.yp.push(self.y0);
                        self.zp.push(self.z0);
                    }
                } else {
                    self.x0 = (p.xmax - p.xmin) * self.rand_gen.next() + p.xmin;
                    self.y0 = (p.ymax - p.ymin) * self.rand_gen.next() + p.ymin;
                    self.z0 = self.rand_gen.next() * p.rnd_z_range;
                }
            } else {
                self.x0 += (p.skin + 0.001) * (self.rand_gen.next() - 0.5);
                self.y0 += (p.skin + 0.001) * (self.rand_gen.next() - 0.5);
            }
            x1 = self.x0;
            y1 = self.y0;
            x = self.x0;
            y = self.y0;
            curr_iter = 0;
            while x * x + y * y < 4.0 && curr_iter < p.iter {
                if (curr_iter & 255) == 0 && cancelled() {
                    return [0.0; 3];
                }
                let xtemp = x * x - y * y + self.x0;
                y = 2.0 * x * y + self.y0;
                x = xtemp;
                curr_iter += 1;
            }
            if curr_iter >= p.iter
                || p.skin == 1.0
                || f64::from(curr_iter) < 0.1 * (f64::from(p.iter) * (1.0 - p.skin))
            {
                self.x0 = 0.0;
                self.y0 = 0.0;
            }
        }
        if k >= 10 {
            let v = 50_000.0 - rng.next() * 100_000.0;
            x1 = v;
            y1 = v;
        }
        [amount * (x1 + p.cx * x), amount * (y1 + p.cy * y), self.z0]
    }
}

pub(crate) struct Curliecue2State {
    s: f64,
    x0: f64,
    y0: f64,
    theta: f64,
    phi: f64,
}

impl Curliecue2State {
    pub(crate) fn new(seed: i32) -> Self {
        Self {
            s: java_util_random_first_double(seed),
            x0: 0.0,
            y0: 0.0,
            theta: 0.0,
            phi: 0.0,
        }
    }

    pub(crate) fn step(&mut self, amount: f64) -> [f64; 2] {
        let x1 = self.x0 + 0.001 * crate::java_log::cos(self.phi);
        let y1 = self.y0 + 0.001 * crate::java_log::sin(self.phi);
        self.x0 = x1;
        self.y0 = y1;
        self.phi = (self.theta + self.phi) % (2.0 * PI);
        self.theta = (self.theta + 2.0 * PI * self.s) % (2.0 * PI);
        [amount * self.x0, amount * self.y0]
    }
}

fn inside_unit_triangle(px: f64, py: f64) -> bool {
    let v0x = 0.0;
    let v0y = 1.0;
    let v1x = 1.0;
    let v1y = 0.0;
    let v2x = px;
    let v2y = py;
    let dot00 = v0x * v0x + v0y * v0y;
    let dot01 = v0x * v1x + v0y * v1y;
    let dot02 = v0x * v2x + v0y * v2y;
    let dot11 = v1x * v1x + v1y * v1y;
    let dot12 = v1x * v2x + v1y * v2y;
    let inv_denom = 1.0 / (dot00 * dot11 - dot01 * dot01);
    let u = (dot11 * dot02 - dot01 * dot12) * inv_denom;
    let v = (dot00 * dot12 - dot01 * dot02) * inv_denom;
    (u >= 0.0) && (v >= 0.0) && (u + v < 1.0)
}

pub(crate) fn primitives_wf(
    az: f64,
    p: PrimitivesWf,
    amount: f64,
    preserve_z: bool,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let p_sina = sqrt(3.0) / 2.0;
    let p_cosa = 0.5;
    match p.shape {
        0 => {
            let radius = if p.filled == 0 || rng.next() < 0.05 {
                amount
            } else {
                amount * rng.next()
            };
            let a = rng.next() * 2.0 * PI;
            let dz = if preserve_z { amount * az } else { 0.0 };
            [radius * cos(a), radius * sin(a), dz]
        }
        2 => {
            let size = amount;
            let (mut dx, mut dy, mut dz) = (0.0, 0.0, 0.0);
            match java_random_int(rng, 3) {
                0 => {
                    let left = rng.next() < 0.5;
                    dx = if p.filled == 0 || rng.next() < 0.05 {
                        size * if left { -0.5 } else { 0.5 }
                    } else {
                        size * (rng.next() - 0.5)
                    };
                    dy = size * (rng.next() - 0.5);
                    dz = size * (rng.next() - 0.5);
                }
                1 => {
                    let top = rng.next() < 0.5;
                    dx = size * (rng.next() - 0.5);
                    dy = if p.filled == 0 || rng.next() < 0.05 {
                        size * if top { -0.5 } else { 0.5 }
                    } else {
                        size * (rng.next() - 0.5)
                    };
                    dz = size * (rng.next() - 0.5);
                }
                2 => {
                    let front = rng.next() < 0.5;
                    dx = size * (rng.next() - 0.5);
                    dy = size * (rng.next() - 0.5);
                    dz = if p.filled == 0 || rng.next() < 0.05 {
                        size * if front { -0.5 } else { 0.5 }
                    } else {
                        size * (rng.next() - 0.5)
                    };
                }
                _ => {}
            }
            [dx, dy, dz]
        }
        3 => {
            let size = amount;
            let (mut dx, mut dy) = (0.0, 0.0);
            if p.filled == 1 && rng.next() < 0.5 {
                dx = size * (rng.next() - 0.5);
                dy = size * (rng.next() - 0.5);
            } else {
                match java_random_int(rng, 2) {
                    0 => {
                        let left = rng.next() < 0.5;
                        dx = if p.filled == 0 || rng.next() < 0.05 {
                            size * if left { -0.5 } else { 0.5 }
                        } else {
                            size * (rng.next() - 0.5)
                        };
                        dy = size * (rng.next() - 0.5);
                    }
                    1 => {
                        let top = rng.next() < 0.5;
                        dx = size * (rng.next() - 0.5);
                        dy = if p.filled == 0 || rng.next() < 0.05 {
                            size * if top { -0.5 } else { 0.5 }
                        } else {
                            size * (rng.next() - 0.5)
                        };
                    }
                    _ => {}
                }
            }
            let dz = if preserve_z { amount * az } else { 0.0 };
            [dx, dy, dz]
        }
        4 => {
            let dx = rng.next();
            let dy = rng.next();
            let (ox, oy) = if inside_unit_triangle(dx, dy) {
                (if rng.next() < 0.5 { dx } else { -dx }, -dy)
            } else {
                (0.0, 0.0)
            };
            let dz = if preserve_z { amount * az } else { 0.0 };
            [ox, oy, dz]
        }
        5 => {
            let size = amount;
            let mut tx = rng.next();
            let mut ty = rng.next();
            if inside_unit_triangle(tx, ty) {
                tx *= size;
                ty *= size;
                match java_random_int(rng, 5) {
                    0 => [
                        size * (rng.next() - 0.5),
                        size * 0.5,
                        size * (rng.next() - 0.5),
                    ],
                    1 => [
                        -size * 0.5 + p_cosa * ty,
                        size * 0.5 - p_sina * ty,
                        if rng.next() < 0.5 { tx } else { -tx } * 0.5,
                    ],
                    2 => [
                        size * 0.5 - p_cosa * ty,
                        0.5 * size - p_sina * ty,
                        if rng.next() < 0.5 { tx } else { -tx } * 0.5,
                    ],
                    3 => [
                        if rng.next() < 0.5 { tx } else { -tx } * 0.5,
                        0.5 * size - p_sina * ty,
                        -size * 0.5 + p_cosa * ty,
                    ],
                    4 => [
                        if rng.next() < 0.5 { tx } else { -tx } * 0.5,
                        0.5 * size - p_sina * ty,
                        size * 0.5 - p_cosa * ty,
                    ],
                    _ => [0.0, 0.0, 0.0],
                }
            } else {
                [0.0, 0.0, 0.0]
            }
        }
        6 => {
            let radius = if p.filled == 0 || rng.next() < 0.05 {
                p.a
            } else {
                p.a * rng.next()
            };
            let alpha = rng.next() * 2.0 * PI;
            let x = radius * cos(alpha);
            let y = radius * sin(alpha);
            let beta = rng.next() * 2.0 * PI;
            [
                (y + p.b + p.b) * sin(beta) * amount,
                x * amount,
                (y + p.b + p.b) * cos(beta) * amount,
            ]
        }
        _ => {
            let radius = if p.filled == 0 || rng.next() < 0.05 {
                amount
            } else {
                amount * rng.next()
            };
            let a = rng.next() * 2.0 * PI;
            let sina = sin(a);
            let cosa = cos(a);
            let b = rng.next() * 2.0 * PI;
            let sinb = sin(b);
            let cosb = cos(b);
            [radius * sina * cosb, radius * sina * sinb, radius * cosa]
        }
    }
}

pub(crate) fn pixel_flow(
    [ax, ay]: [f64; 2],
    p: PixelFlow,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], Option<f64>) {
    let a_rad = p.angle * 0.017_453_292_5;
    let sina = sin(a_rad);
    let cosa = cos(a_rad);
    let mut blockx = java_i32_from_f64((ax * p.width).floor());
    blockx = java_i32_from_f64(
        f64::from(blockx) + (2.0 - 4.0 * jenkins_hash(blockx.wrapping_mul(p.seed).wrapping_add(1))),
    );
    let mut blocky = java_i32_from_f64((ay * p.width).floor());
    blocky = java_i32_from_f64(
        f64::from(blocky) + (2.0 - 4.0 * jenkins_hash(blocky.wrapping_mul(p.seed).wrapping_add(1))),
    );
    let neg_seed = p.seed.wrapping_neg();
    let flen = (jenkins_hash(blocky.wrapping_add(blockx.wrapping_mul(neg_seed)))
        + jenkins_hash(blockx.wrapping_add(blocky.wrapping_mul(p.seed) / 2)))
        * 0.5;
    let r01 = rng.next();
    let fade = flen * r01 * r01 * r01 * r01;
    (
        [amount * p.len * cosa * fade, amount * p.len * sina * fade],
        p.enable_dc.then_some(r01),
    )
}

pub(crate) fn hypertile3db([ax, ay, az]: [f64; 3], p: Hypertile3Db, amount: f64) -> [f64; 3] {
    let r2 = ax * ax + ay * ay + az * az;
    let x2cx = p.c2x * ax;
    let y2cy = p.c2y * ay;
    let d = amount / (p.c2 * r2 + x2cx - y2cy + 1.0);
    [
        d * (ax * p.s2x - p.cx * (y2cy - r2 - 1.0)),
        d * (ay * p.s2y + p.cy * (-x2cx - r2 - 1.0)),
        d * (az * p.s2z),
    ]
}

pub(crate) fn hypertile3d2b(
    [ax, ay, az]: [f64; 3],
    p: Hypertile3D2b,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let r2 = ax * ax + ay * ay + az * az;
    let x2cx = p.c2x * ax;
    let x = ax * p.s2x - p.cx * (-r2 - 1.0);
    let y = ay * p.s2y;
    let vr = amount / (p.c2 * r2 + x2cx + p.h);
    let a = f64::from(java_random_int(rng, i32::MAX)) * p.pa;
    let sina = sin(a);
    let cosa = cos(a);
    [
        vr * (x * cosa + y * sina),
        vr * (y * cosa - x * sina),
        vr * (az * p.s2z),
    ]
}

pub(crate) fn glitchy1([ax, ay, az]: [f64; 3], p: Glitchy1, amount: f64) -> [f64; 3] {
    let mut x = ax;
    let mut y = ay;
    let mut z = az;
    if p.scale[0] != 0.0 {
        let nr = f64::from(java_i32_from_f64(((x - p.shift[0]) * p.scale[0]).floor()));
        let n = f64::from(p.n[0]);
        if (nr >= 0.0 && nr % n == f64::from(p.n[0] - 1)) || (nr < 0.0 && nr % n == 0.0) {
            x = 2.0 * p.shift[0] - x;
        }
    }
    if p.scale[1] != 0.0 {
        let nr = f64::from(java_i32_from_f64(((y - p.shift[1]) * p.scale[1]).floor()));
        let n = f64::from(p.n[1]);
        if (nr >= 0.0 && nr % n == f64::from(p.n[1] - 1)) || (nr < 0.0 && nr % n == 0.0) {
            y = 2.0 * p.shift[1] - y;
        }
    }
    if p.scale[2] != 0.0 {
        let nr = f64::from(java_i32_from_f64(((z - p.shift[2]) * p.scale[2]).floor()));
        let n = f64::from(p.n[2]);
        if (nr >= 0.0 && nr % n == f64::from(p.n[2] - 1)) || (nr < 0.0 && nr % n == 0.0) {
            z = 2.0 * p.shift[2] - z;
        }
    }
    let uu = p.u * ax;
    let vv = p.v * (p.k * uu + p.h * ay);
    let ww = p.w * (p.k * uu - p.h * ay);
    let mut blocku = java_i32_from_f64((uu * p.width).floor());
    blocku = java_i32_from_f64(
        f64::from(blocku) + (2.0 - 4.0 * jenkins_hash(blocku.wrapping_mul(p.seed).wrapping_add(1))),
    );
    let mut blockv = java_i32_from_f64((vv * p.width).floor());
    blockv = java_i32_from_f64(
        f64::from(blockv) + (2.0 - 4.0 * jenkins_hash(blockv.wrapping_mul(p.seed).wrapping_add(1))),
    );
    let mut blockw = java_i32_from_f64((ww * p.width).floor());
    blockw = java_i32_from_f64(
        f64::from(blockw) + (2.0 - 4.0 * jenkins_hash(blockw.wrapping_mul(p.seed).wrapping_add(1))),
    );
    let uv = blocku.wrapping_add(blockv);
    let flen = jenkins_hash(uv.wrapping_add(blockw.wrapping_mul(p.seed.wrapping_neg())))
        + jenkins_hash(uv.wrapping_add(blockw.wrapping_mul(p.seed) / 2));
    [amount * x * flen, amount * y * flen, amount * z * flen]
}

pub(crate) fn glitchy2([ax, ay]: [f64; 2], p: &Glitchy2, amount: f64) -> Option<[f64; 2]> {
    let mut count = 0;
    let mut x = 0.0;
    let mut y = 0.0;
    for (idx, q) in p.quads.iter().enumerate() {
        let hit = match idx {
            0 => ax > q.shiftx && ay > q.shifty,
            1 => ax > q.shiftx && ay < q.shifty,
            2 => ax < q.shiftx && ay > q.shifty,
            _ => ax < q.shiftx && ay < q.shifty,
        };
        if hit {
            let re_u = q.re[0] * ax - q.im[0] * ay + q.re[1];
            let im_u = q.re[0] * ay + q.im[0] * ax + q.im[1];
            let re_v = q.re[2] * ax - q.im[2] * ay + q.re[3];
            let im_v = q.re[2] * ay + q.im[2] * ax + q.im[3];
            let d = re_v * re_v + im_v * im_v;
            if d == 0.0 {
                return None;
            }
            x += amount * (q.pz_sin * ay + q.pz_cos * ax) + q.x + d * (re_u * re_v + im_u * im_v);
            y += amount * (q.pz_cos * ay - q.pz_sin * ax) + q.y + d * (im_u * re_v - re_u * im_v);
            count += 1;
        }
    }
    let out = if p.mode != 0 {
        if count == 0 {
            [amount / ay, amount / ax]
        } else {
            [amount / y / f64::from(count), amount / x / f64::from(count)]
        }
    } else if count == 0 {
        [amount * ax, amount * ay]
    } else {
        [amount * x / f64::from(count), amount * y / f64::from(count)]
    };
    Some(out)
}

pub(crate) fn prose3d(
    [ax, ay]: [f64; 2],
    p: &PRose3D,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let mut pos_neg = 1;
    let mut length = p.l;
    let mut num_petals = p.k;
    let constant = p.c;
    let scale_z1 = p.z1;
    let scale_z2 = p.z2;
    let mut smooth12 = p.opt.abs();
    let mut smooth3 = p.opt3.abs();
    let op_scale = p.opt_sc.abs();
    let mut ghost = p.transp * p.transp;
    let wag_scale = p.wagsc;
    let curve_scale = p.crvsc;
    let frequency = p.f * TAU;
    let wig_scale = p.wigsc * 0.5;
    let rad = sqrt(ax * ax + ay * ay);
    let curve1 = rad / length;
    let curve2 = curve1 * curve1;
    let curve3 = (rad - length * 0.5) / length;
    let curve4 = curve2 * curve2;
    if smooth12 > 2.0 {
        smooth12 = 2.0;
    }
    let anti_opt1 = 2.0 - smooth12;
    let ghost_prep = rng.next();
    let th = atan2(ay, ax);
    let sth = sin(th);
    let cth = cos(th);
    let mut opt_dir = 1.0_f64.copysign(p.opt);
    let petals_sign = 1.0_f64.copysign(p.k);
    if p.opt3 < 0.0 {
        opt_dir = -1.0;
    }
    if smooth3 > 1.0 {
        smooth3 = 1.0;
    }
    if length == 0.0 {
        length = 0.000_001;
    }
    if num_petals.abs() < 0.0001 {
        num_petals = 0.0001 * petals_sign;
    }
    if rng.next() < 0.5 {
        pos_neg = -1;
    }
    let pang = if p.cycle == 0.0 {
        th / p.cycle + EPSILON
    } else {
        th / p.cycle
    };
    let wig = pang * frequency * 0.5 + p.offset * p.cycle;
    let (wag, wag3) = if opt_dir < 0.0 {
        (
            sin(curve1 * PI * op_scale)
                + wag_scale * 0.4 * rad
                + curve_scale * 0.5 * sin(curve2 * PI),
            sin(curve4 * PI * op_scale)
                + wag_scale * (rad * rad) * 0.4
                + curve_scale * 0.5 * cos(curve3 * PI),
        )
    } else {
        (
            sin(curve1 * PI * op_scale)
                + wag_scale * 0.4 * rad
                + curve_scale * 0.5 * cos(curve3 * PI),
            sin(curve4 * PI * op_scale)
                + wag_scale * (rad * rad) * 0.4
                + curve_scale * 0.5 * sin(curve2 * PI),
        )
    };
    let wag2 =
        sin(curve2 * PI * op_scale) + wag_scale * 0.4 * rad + curve_scale * 0.5 * cos(curve3 * PI);
    let wag12 = if smooth12 <= 1.0 {
        wag
    } else {
        wag2 * (1.0 - anti_opt1) + wag * anti_opt1
    };
    let waggle = if smooth3 == 0.0 {
        wag12
    } else {
        wag12 * (1.0 - smooth3) + wag3 * smooth3
    };
    if opt_dir > 0.0 {
        ghost = 0.0;
    }
    let half_rad_sq = (rad * 0.5) * (rad * 0.5);
    if ghost_prep < ghost && pos_neg < 0 {
        [
            amount * 0.5 * p.ref_sc * (length * cos(num_petals * th + constant)) * cth,
            amount * 0.5 * p.ref_sc * (length * cos(num_petals * th + constant)) * sth,
            amount * -0.5 * ((scale_z2 * waggle + half_rad_sq * sin(wig) * wig_scale) + p.dist),
        ]
    } else {
        [
            amount * 0.5 * (length * cos(num_petals * th + constant)) * cth,
            amount * 0.5 * (length * cos(num_petals * th + constant)) * sth,
            amount * 0.5 * ((scale_z1 * waggle + half_rad_sq * sin(wig) * wig_scale) + p.dist),
        ]
    }
}

pub(crate) fn checkerboard_wf(
    p: CheckerboardWf,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], f64) {
    let get_color = |u: f64, v: f64| {
        let idx = ((u / p.checker_size).floor() + (v / p.checker_size).floor()) % 2.0;
        let c = if idx < 1.0 {
            p.checker_color1
        } else {
            p.checker_color2
        };
        c.clamp(0.0, 1.0)
    };
    let get_disp = |u: f64, v: f64| {
        let idx = ((u / p.checker_size).floor() + (v / p.checker_size).floor()) % 2.0;
        if idx < 1.0 {
            p.displ_amount
        } else {
            0.0
        }
    };
    let (mut x, mut y, mut z, col) = if p.with_sides == 0 || p.displ_amount.abs() < EPSILON {
        let x = rng.next();
        let y = rng.next();
        (x, y, get_disp(x, y), get_color(x, y))
    } else if p.max_checks > 0 && rng.next() < p.side_prob {
        let (x, y) = if rng.next() < 0.5 {
            (
                f64::from(java_random_int(rng, p.max_checks + 1)) * p.checker_size,
                rng.next(),
            )
        } else {
            (
                rng.next(),
                f64::from(java_random_int(rng, p.max_checks + 1)) * p.checker_size,
            )
        };
        (x, y, p.displ_amount * rng.next(), p.side_color)
    } else {
        let x = rng.next();
        let y = rng.next();
        (x, y, get_disp(x, y), get_color(x, y))
    };
    x = (x - 0.5) * p.size;
    y = (y - 0.5) * p.size;
    z = z * p.size + p.position;
    let out = match p.axis {
        0 => [amount * x, amount * y, amount * z],
        1 => [amount * z, amount * x, amount * y],
        _ => [amount * y, amount * z, amount * x],
    };
    (out, col)
}

pub(crate) fn juliascope3db(
    [ax, ay, az]: [f64; 3],
    p: JuliaScope3Db,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let z = az / f64::from(p.abs_power) + p.warp;
    let r2d = ax * ax * p.za + ay * ay * p.zb;
    let rz = amount * p.zamount * pow(r2d + z * z, p.c_power * p.zdist);
    let rnd = java_random_int(rng, p.abs_power);
    let a = if (rnd & 1) == 0 {
        (2.0 * PI * f64::from(rnd) + atan2(ay, ax)) / p.power
    } else {
        (2.0 * PI * f64::from(rnd) - atan2(ay, ax)) / p.power
    };
    let r = if p.r_type != 0 {
        amount * pow(ax * ax + ay * ay + az * az, p.c_power)
    } else {
        amount * pow(ax * ax + ay * ay, p.c_power)
    };
    let dz = if p.mode != 0 {
        rz * z * (sin(p.wave1) * cos(p.wave2))
    } else {
        rz * z
    };
    [r * cos(a), r * sin(a), dz]
}

pub(crate) fn vibration2([ax, ay]: [f64; 2], p: &Vibration2, amount: f64) -> [f64; 2] {
    let modulate = |amp: f64, freq: f64, x: f64| amp * cos(x * freq * TAU);
    let d1 = ax * cos(p.dir) + ay * sin(p.dir);
    let dir_l = p.dir + modulate(p.dm, p.dmfreq, d1);
    let angle_l = p.angle + modulate(p.tm, p.tmfreq, d1);
    let freq_l = modulate(p.fm, p.fmfreq, d1) / p.freq;
    let amp_l = p.amp + p.amp * modulate(p.am, p.amfreq, d1);
    let total_angle = angle_l + dir_l;
    let d1b = ax * cos(dir_l) + ay * sin(dir_l);
    let local_amp = amp_l * sin(d1b * (p.freq * TAU) + freq_l + TAU * p.phase / p.freq);
    let mut x = ax + local_amp * cos(total_angle);
    let mut y = ay + local_amp * sin(total_angle);

    let d2 = ax * cos(p.dir2) + ay * sin(p.dir2);
    let dir_l = p.dir2 + modulate(p.d2m, p.d2mfreq, d2);
    let angle_l = p.angle2 + modulate(p.t2m, p.t2mfreq, d2);
    let freq_l = modulate(p.f2m, p.f2mfreq, d2) / p.freq2;
    let amp_l = p.amp2 + p.amp2 * modulate(p.a2m, p.a2mfreq, d2);
    let total_angle = angle_l + dir_l;
    let d2b = ax * cos(dir_l) + ay * sin(dir_l);
    let local_amp = amp_l * sin(d2b * (p.freq2 * TAU) + freq_l + TAU * p.phase2 / p.freq2);
    x += local_amp * cos(total_angle);
    y += local_amp * sin(total_angle);
    [amount * x, amount * y]
}

pub(super) fn dc_gnarly(
    [ax, ay]: [f64; 2],
    p: &DcGnarly,
    amount: f64,
    blur_state: &mut BlurState<6>,
    rng: &mut Marsaglia,
    cur_color: f64,
) -> ([f64; 2], f64, f64, bool) {
    let mut x0 = ax;
    let mut y0 = ay;
    if p.blur > 0.0 {
        let r_ang = rng.next() * 2.0 * PI;
        let sina = sin(r_ang);
        let cosa = cos(r_ang);
        let [a, b, c, d, e, f] = blur_state.draws;
        let r = p.blur * (a + b + c + d + e + f - 3.0);
        blur_state.draws[blur_state.index] = rng.next();
        blur_state.index = (blur_state.index + 1) & 5;
        x0 += r * cosa;
        y0 += r * sina;
    } else if p.blur < 0.0 {
        x0 += rng.next() * p.blur * 2.0 - p.blur;
        y0 += rng.next() * p.blur * 2.0 - p.blur;
    }
    let asinh_fn = |x: f64| log(x + sqrt(x * x + 1.0));
    let (x1, y1) = match p.mode {
        1 => (
            cos(p.freqx1 * y0 + sin(p.freqx2 * (y0 + sin(p.freqx3 * y0)))) * p.scalex,
            cos(p.freqy1 * x0 + sin(p.freqy2 * (x0 + sin(p.freqy3 * x0)))) * p.scaley,
        ),
        2 => (
            sin(p.freqx1 * y0 + sin(p.freqx2 * (y0 + cos(p.freqx3 * y0)))) * p.scalex,
            sin(p.freqy1 * x0 + sin(p.freqy2 * (x0 + cos(p.freqy3 * x0)))) * p.scaley,
        ),
        3 => (
            cos(p.freqx1 * y0 + sin(p.freqx2 * (x0 + sin(p.freqx3 * y0)))) * p.scalex,
            cos(p.freqy1 * x0 + sin(p.freqy2 * (y0 + sin(p.freqy3 * x0)))) * p.scaley,
        ),
        4 => (
            sin(p.freqx1 * y0 + sin(sqrt((p.freqx2 * (y0 + cos(p.freqx3 * y0))).abs()))) * p.scalex,
            sin(p.freqy1 * x0 + sin(sqrt((p.freqy2 * (x0 + cos(p.freqy3 * x0))).abs()))) * p.scaley,
        ),
        5 => (
            cos(p.freqx1 * y0 + asinh_fn(p.freqx2 * (y0 + sin(p.freqx3 * y0)))) * p.scalex,
            cos(p.freqy1 * x0 + asinh_fn(p.freqy2 * (x0 + sin(p.freqy3 * x0)))) * p.scaley,
        ),
        6 => (
            cos(p.freqx1 * y0 + tan(p.freqx2 * (y0 + sin(p.freqx3 * y0)))) * p.scalex,
            cos(p.freqy1 * x0 + tan(p.freqy2 * (x0 + sin(p.freqy3 * x0)))) * p.scaley,
        ),
        7 => {
            let tx = p.freqx2 * (y0 + cos(p.freqx3 * y0));
            let ty = p.freqy2 * (x0 + cos(p.freqy3 * x0));
            (
                sin(p.freqx1 * y0 + sin(tx * tx)) * p.scalex,
                sin(p.freqy1 * x0 + sin(ty * ty)) * p.scaley,
            )
        }
        8 => {
            let tx = p.freqx2 * (x0 + cos(p.freqx3 * y0));
            let ty = p.freqy2 * (y0 + cos(p.freqy3 * x0));
            (
                sin(p.freqx1 * y0 + sin(tx * tx)) * p.scalex,
                sin(p.freqy1 * x0 + sin(ty * ty)) * p.scaley,
            )
        }
        _ => (sin(p.freqx1 * y0) * p.scalex, sin(p.freqy1 * x0) * p.scaley),
    };
    let s1 = log(sqrt(x1 * x1 + y1 * y1)) * p.distort;
    let new_color = if p.dc != 0 {
        (cos(x0 + x1 * p.color1 + s1) + sin(y0 + y1 * p.color2 + s1)).abs() % p.fmag
    } else {
        cur_color
    };
    let dz = new_color * p.scale_z + p.offset_z;
    (
        [amount * (x0 + x1) / 2.0, amount * (y0 + y1) / 2.0],
        new_color,
        dz,
        p.reset_z > 0,
    )
}

pub(crate) fn dc_kaleidotile(
    [ax, ay]: [f64; 2],
    p: DcKaleidotile,
    old_color: &mut f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], f64) {
    let xin = ax * 0.831;
    let yin = ay * 0.831;
    let c45 = cos(45.0);
    let s45 = sin(45.0);
    let (dx, dy, new_color) = if rng.next() < 0.5 {
        let dx = ((p.w * xin) * c45 - yin * s45 + p.e) + p.r;
        let dy = if yin > 0.0 {
            ((p.w * yin) * c45 + xin * s45 + p.q + p.e) + p.t
        } else {
            (p.w * yin) * c45 + xin * s45 - p.q - p.e
        };
        (dx, dy, *old_color * p.c11 + p.c12)
    } else {
        let dx = ((-p.w * xin) * c45 - yin * s45 - p.e) - p.r;
        let dy = if yin > 0.0 {
            ((-p.w * yin) * c45 + xin * s45 - p.q - p.e) - p.t
        } else {
            (-p.w * yin) * c45 + xin * s45 + p.q + p.e
        };
        (dx, dy, *old_color * p.c21 + p.c22)
    };
    *old_color = new_color;
    ([dx, dy], new_color % 1.0)
}

pub(crate) fn ngon([ax, ay]: [f64; 2], p: NgonVar, amount: f64) -> [f64; 2] {
    let r_factor = pow(ax * ax + ay * ay, p.power / 2.0);
    let theta = precalc_atan_yx(ax, ay);
    let b = 2.0 * PI / p.sides;
    let mut phi = theta - b * (theta / b).floor();
    if phi > b / 2.0 {
        phi -= b;
    }
    let mut amp = p.corners * (1.0 / (cos(phi) + SMALL_EPSILON) - 1.0) + p.circle;
    amp /= r_factor + SMALL_EPSILON;
    [amount * ax * amp, amount * ay * amp]
}

pub(crate) fn gridout3d([ax, ay, az]: [f64; 3], p: &Gridout3D, amount: f64) -> [f64; 3] {
    let x = ax.round_ties_even() * p.xx;
    let y = ay.round_ties_even() * p.yy;
    if y <= 0.0 {
        if x > 0.0 {
            if -y >= x {
                [
                    amount * (ax + p.xa),
                    amount * (ay + p.ya),
                    amount * (az + p.za),
                ]
            } else {
                [
                    amount * (ax + p.xb),
                    amount * (ay + p.yb),
                    amount * (az + p.zb),
                ]
            }
        } else if y <= x {
            [
                amount * (ax + p.xc),
                amount * (ay + p.yc),
                amount * (az + p.zc),
            ]
        } else {
            [
                amount * (ax + p.xd),
                amount * (ay - p.yd),
                amount * (az + p.zd),
            ]
        }
    } else if x > 0.0 {
        if y >= x {
            [
                amount * (ax - p.xe),
                amount * (ay + p.ye),
                amount * (az * p.ze),
            ]
        } else {
            [
                amount * (ax + p.xf),
                amount * (ay + p.yf),
                amount * (az * p.zf),
            ]
        }
    } else if y > -x {
        [
            amount * (ax - p.xg),
            amount * (ay + p.yg),
            amount * (az * p.zg),
        ]
    } else {
        [
            amount * (ax + p.xh),
            amount * (ay - p.yh),
            amount * (az * p.zh),
        ]
    }
}

pub(crate) fn rhodonea(
    [ax, ay]: [f64; 2],
    p: &Rhodonea,
    amount: f64,
    rng: &mut Marsaglia,
    var_x: &mut f64,
    var_y: &mut f64,
    hidden: &mut bool,
) {
    let rin = p.spread_split * sqrt(ax * ax + ay * ay);
    let tin = atan2(ay, ax);
    let t = p.cycles * (tin + p.cycle_offset * 2.0 * PI);
    let mut r = cos(p.k * t) + p.radial_offset;
    if p.fill != 0.0 {
        r += p.fill * (rng.next() - 0.5);
    }
    let x = r * cos(t);
    let y = r * sin(t);
    let expansion = ((p.cycles * (tin + PI)) / (p.cycles_to_close * 2.0 * PI)).floor();
    let adjusted_amount = amount + expansion * p.metacycle_expansion;
    if rin.abs() > r.abs() {
        match p.outer_mode {
            0 => {
                *var_x += adjusted_amount * x;
                *var_y += adjusted_amount * y;
            }
            1 => {
                let rinx = (rin * p.outer_spread * p.outer_spread_ratio)
                    - (p.outer_spread * p.outer_spread_ratio)
                    + 1.0;
                let riny = (rin * p.outer_spread) - p.outer_spread + 1.0;
                *var_x += adjusted_amount * rinx * x;
                *var_y += adjusted_amount * riny * y;
                if *var_y == 0.0 {
                    *var_x = 0.0;
                }
            }
            2 => {
                let xin = if x < 0.0 { -ax.abs() } else { ax.abs() };
                let yin = if y < 0.0 { -ay.abs() } else { ay.abs() };
                *var_x += adjusted_amount * (x + p.outer_spread * p.outer_spread_ratio * (xin - x));
                *var_y += adjusted_amount * (y + p.outer_spread * (yin - y));
            }
            3 => {
                let xin = if x < 0.0 { -ax.abs() } else { ax.abs() };
                let yin = if y < 0.0 { -ay.abs() } else { ay.abs() };
                *var_x += adjusted_amount * (x + p.outer_spread * p.outer_spread_ratio * xin);
                *var_y += adjusted_amount * (y + p.outer_spread * yin);
            }
            4 => {
                let rinx = 0.5 * rin + p.outer_spread * p.outer_spread_ratio;
                let riny = 0.5 * rin + p.outer_spread;
                *var_x += adjusted_amount * rinx * x;
                *var_y += adjusted_amount * riny * y;
            }
            5 => {
                *var_x += ax;
                *var_y += ay;
            }
            6 => *hidden = true,
            _ => {
                *var_x += adjusted_amount * x;
                *var_y += adjusted_amount * y;
            }
        }
    } else {
        match p.inner_mode {
            0 => {
                *var_x += adjusted_amount * x;
                *var_y += adjusted_amount * y;
            }
            1 => {
                let rinx = (rin * p.inner_spread * p.inner_spread_ratio)
                    - (p.inner_spread * p.inner_spread_ratio)
                    + 1.0;
                let riny = (rin * p.inner_spread) - p.inner_spread + 1.0;
                *var_x += adjusted_amount * rinx * x;
                *var_y += adjusted_amount * riny * y;
                if *var_y == 0.0 {
                    *var_x = 0.0;
                }
            }
            2 => {
                let xin = if x < 0.0 { -ax.abs() } else { ax.abs() };
                let yin = if y < 0.0 { -ay.abs() } else { ay.abs() };
                *var_x += adjusted_amount * (x - p.inner_spread * p.inner_spread_ratio * (x - xin));
                *var_y += adjusted_amount * (y - p.inner_spread * (y - yin));
            }
            3 => {
                let xin = if x < 0.0 { -ax.abs() } else { ax.abs() };
                let yin = if y < 0.0 { -ay.abs() } else { ay.abs() };
                *var_x += adjusted_amount * (x - p.inner_spread * p.inner_spread_ratio * xin);
                *var_y += adjusted_amount * (y - p.inner_spread * yin);
            }
            4 => {
                let rinx = 0.5 * rin + p.inner_spread * p.inner_spread_ratio;
                let riny = 0.5 * rin + p.inner_spread;
                *var_x += adjusted_amount * rinx * x;
                *var_y += adjusted_amount * riny * y;
            }
            5 => *hidden = true,
            6 => {
                *var_x += ax;
                *var_y += ay;
            }
            _ => {
                *var_x += adjusted_amount * x;
                *var_y += adjusted_amount * y;
            }
        }
    }
}

pub(crate) fn hourglass3d([ax, ay]: [f64; 2], p: Hourglass3D, amount: f64) -> [f64; 3] {
    let vkx = amount * p.kx;
    let vky = amount * p.ky;
    let vkz = amount * p.kz;
    if p.limit == 0 {
        let sn = sin(ax);
        let cn = cos(ax);
        let sh = sinh(ay);
        let ch = cosh(ay);
        [vkx * ch * sn, vky * sh, vkz * ch * cn]
    } else if p.zero == 0 {
        let sn = sin(ax);
        let cn = cos(ax);
        let sh = sinh(ay);
        let ch = cosh(ay);
        if ch <= p.h {
            [vkx * ch * sn, vky * sh, vkz * ch * cn]
        } else {
            let sgn = if sh < 0.0 {
                -1.0
            } else if sh > 0.0 {
                1.0
            } else {
                0.0
            };
            [vkx * p.h * sn, vky * sgn * p.hb, vkz * p.h * cn]
        }
    } else {
        let ch = cosh(ay);
        if ch <= p.h {
            let sh = sinh(ay);
            let sn = sin(ax);
            let cn = cos(ax);
            [vkx * ch * sn, vky * sh, vkz * ch * cn]
        } else {
            [0.0, 0.0, 0.0]
        }
    }
}

pub(crate) fn jubiq(
    [ax, ay, az]: [f64; 3],
    p: &JubiQ,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let [t1, x1, y1, z1] = p.qa;
    let [t3, x3, y3, z3] = p.qb;
    let [t4, x4, y4, z4] = p.qc;
    let [t5, x5, y5, z5] = p.qd;
    let nt = t1 * ax - x1 * ay - y1 * az + t3;
    let nx = t1 * ay + x1 * ax - z1 * az + x3;
    let ny = t1 * az + y1 * ax + z1 * ay + y3;
    let nz = z1 * ax + x1 * az - y1 * ay + z3;
    let dt = t4 * ax - x4 * ay - y4 * az + t5;
    let dx = t4 * ay + x4 * ax - z4 * az + x5;
    let dy = t4 * az + y4 * ax + z4 * ay + y5;
    let dz = z4 * ax + x4 * az - y4 * ay + z5;
    let ni = amount / (dt * dt + dx * dx + dy * dy + dz * dz);

    let x = p.a * ax + p.b * ay + (nt * dt + nx * dx + ny * dy + nz * dz) * ni + p.e;
    let y = p.c * ax + p.d * ay + (nx * dt - nt * dx - ny * dz + nz * dy) * ni + p.f;
    let angle = (atan2(y, x) + TAU * f64::from(java_random_int(rng, i32::MAX) % p.abs_n))
        / f64::from(p.power);
    let r = amount * pow(x * x + y * y, p.c_n);
    let oz = match p.zmode {
        0 => {
            let z = az / 2.0;
            let r2d = ax * ax + ay * ay;
            let r3d = sqrt(r2d + z * z);
            let r2 = amount / (sqrt(r3d) * r3d);
            (ny * dt - nt * dy - nz * dx + nx * dz) * ni + r2 * z
        }
        1 => {
            let z = az / p.abs_power;
            let r2d = ax * ax + ay * ay;
            let r2 = amount * pow(r2d + z * z, p.c_power);
            (ny * dt - nt * dy - nz * dx + nx * dz) * ni + r2 * z
        }
        2 => (ny * dt - nt * dy - nz * dx + nx * dz) * ni + az,
        _ => 0.0,
    };
    [r * cos(angle), r * sin(angle), oz]
}

pub(crate) fn exp_multi(
    [ax, ay]: [f64; 2],
    p: ExpMulti,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut z = Complex::new(ax, ay);
    z.exp();
    z.div(Complex::new(p.re, p.im));
    if p.sqr != 0.0 {
        z.sqr();
        z.scale(p.sqr);
    }
    z.add(Complex::new(p.re_add, p.im_add));
    z.sqrt();
    if p.asech != 0.0 {
        z.asech();
        z.scale(p.asech);
    }
    if p.acosech != 0.0 {
        z.acosech();
        z.scale(p.acosech);
    }
    if p.acoth != 0.0 {
        z.acoth();
        z.scale(p.acoth);
    }
    z.scale(amount * FRAC_2_PI);
    if rng.next() < 0.5 {
        [z.re, z.im]
    } else {
        [-z.re, -z.im]
    }
}

pub(crate) fn sqrt_hyperbolic(
    [ax, ay]: [f64; 2],
    kind: u8,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut z = Complex::new(ax, ay);
    z.sqrt();
    match kind {
        0 => z.acosh(),
        1 => z.asinh(),
        _ => z.asech(),
    }
    z.scale(amount * FRAC_2_PI);
    if rng.next() < 0.5 {
        [z.re, z.im]
    } else {
        [-z.re, -z.im]
    }
}

pub(crate) fn sec2_bs(
    [ax, ay]: [f64; 2],
    [x1, x2, y1, y2]: [f64; 4],
    amount: f64,
) -> Option<[f64; 2]> {
    let secsin = sin(ax * x1);
    let seccos = cos(ax * x2);
    let secsinh = sinh(ay * y1);
    let seccosh = cosh(ay * y2);
    let d = cos(2.0 * ax) + cosh(2.0 * ay);
    if d == 0.0 {
        return None;
    }
    let secden = 2.0 / d;
    Some([
        amount * secden * seccos * seccosh,
        amount * secden * secsin * secsinh,
    ])
}

pub(crate) fn twintrian([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let r = rng.next() * amount * precalc_sqrt(ax, ay);
    let sinr = sin(r);
    let cosr = cos(r);
    let mut diff = crate::java_log::log10(sinr * sinr) + cosr;
    if diff.abs() < SMALL_EPSILON {
        diff = -30.0;
    }
    [amount * ax * diff, amount * ax * (diff - sinr * PI)]
}

pub(crate) fn cosq([ax, ay, az]: [f64; 3], amount: f64) -> [f64; 3] {
    let abs_v = complex_radius(ay, az);
    let s = sin(ax);
    let c = cos(ax);
    let sh = sinh(abs_v);
    let ch = cosh(abs_v);
    let cc = -amount * s * sh / abs_v;
    [amount * c * ch, cc * ay, cc * az]
}

pub(crate) fn coshq([ax, ay, az]: [f64; 3], amount: f64) -> [f64; 3] {
    let abs_v = complex_radius(ay, az);
    let s = sin(abs_v);
    let c = cos(abs_v);
    let sh = sinh(ax);
    let ch = cosh(ax);
    let cc = amount * sh * s / abs_v;
    [amount * ch * c, cc * ay, cc * az]
}

pub(crate) fn npolar(
    [ax, ay]: [f64; 2],
    p: NPolar,
    base_amount: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let vvar = base_amount / PI;
    let vvar_2 = vvar * 0.5;
    let x = if p.is_odd != 0 {
        ax
    } else {
        vvar * atan2(ax, ay)
    };
    let y = if p.is_odd != 0 {
        ay
    } else {
        vvar_2 * log(ax * ax + ay * ay)
    };
    let angle = (atan2(y, x) + TAU * f64::from(java_random_int(rng, i32::MAX) % p.abs_n))
        / f64::from(p.nnz);
    let r = amount
        * pow(x * x + y * y, p.cn)
        * if p.is_odd == 0 {
            1.0
        } else {
            f64::from(p.parity)
        };
    let cosa = cos(angle) * r;
    let sina = sin(angle) * r;
    if p.is_odd != 0 {
        [cosa, sina]
    } else {
        [
            vvar_2 * log(cosa * cosa + sina * sina),
            vvar * atan2(cosa, sina),
        ]
    }
}

pub(crate) fn apollony([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let r = sqrt(3.0);
    let dx = 1.0 + r - ax;
    let denom = pow(dx, 2.0) + ay * ay;
    let a0 = 3.0 * dx / denom - (1.0 + r) / (2.0 + r);
    let b0 = 3.0 * ay / denom;
    let ab2 = a0 * a0 + b0 * b0;
    let f1x = a0 / ab2;
    let f1y = -b0 / ab2;
    let w = (4.0 * rng.next()) as i32;
    let (x, y) = match w % 3 {
        0 => (a0, b0),
        1 => (-f1x / 2.0 - f1y * r / 2.0, f1x * r / 2.0 - f1y / 2.0),
        _ => (-f1x / 2.0 + f1y * r / 2.0, -f1x * r / 2.0 - f1y / 2.0),
    };
    [x * amount, y * amount]
}

pub(crate) fn panorama2([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let aux = 1.0 / (sqrt(ax * ax + ay * ay) + 1.0);
    let x1 = ax * aux;
    let y1 = ay * aux;
    let aux2 = sqrt(x1 * x1 + y1 * y1);
    [amount * atan2(x1, y1) * FRAC_1_PI, amount * (aux2 - 0.5)]
}

pub(crate) fn coth([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let cothsin = sin(2.0 * ay);
    let cothcos = cos(2.0 * ay);
    let cothsinh = sinh(2.0 * ax);
    let cothcosh = cosh(2.0 * ax);
    let d = cothcosh - cothcos;
    if d == 0.0 {
        return None;
    }
    let den = 1.0 / d;
    Some([amount * den * cothsinh, amount * den * cothsin])
}

pub(crate) fn coth2_bs(
    [ax, ay]: [f64; 2],
    [x1, x2, y1, y2]: [f64; 4],
    amount: f64,
) -> Option<[f64; 2]> {
    let cothsin = sin(y1 * ay);
    let cothcos = cos(y2 * ay);
    let cothsinh = sinh(x1 * ax);
    let cothcosh = cosh(x2 * ax);
    let d = cothcosh - cothcos;
    if d == 0.0 {
        return None;
    }
    let den = 1.0 / d;
    Some([amount * den * cothsinh, amount * den * cothsin])
}

pub(crate) fn csch([ax, ay]: [f64; 2], amount: f64) -> Option<[f64; 2]> {
    let cschsin = sin(ay);
    let cschcos = cos(ay);
    let cschsinh = sinh(ax);
    let cschcosh = cosh(ax);
    let d = cosh(2.0 * ax) - cos(2.0 * ay);
    if d == 0.0 {
        return None;
    }
    let den = 2.0 / d;
    Some([
        amount * den * cschsinh * cschcos,
        -(amount * den * cschcosh * cschsin),
    ])
}

pub(crate) fn sinh_var([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    [amount * sinh(ax) * cos(ay), amount * cosh(ax) * sin(ay)]
}

pub(crate) fn julia3dq(
    [ax, ay, az]: [f64; 3],
    inv_power: f64,
    abs_inv_power: f64,
    half_inv_power: f64,
    inv_power_2pi: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let a = atan2(ay, ax) * inv_power + f64::from(java_random_int(rng, i32::MAX)) * inv_power_2pi;
    let sina = sin(a);
    let cosa = cos(a);
    let z = az * abs_inv_power;
    let r2d = ax * ax + ay * ay;
    let r = amount * pow(r2d + z * z, half_inv_power);
    let dz = r * z;
    let r2 = r * sqrt(r2d);
    [r2 * cosa, r2 * sina, dz]
}

pub(crate) fn rings2([ax, ay]: [f64; 2], dx: f64, amount: f64) -> Option<[f64; 2]> {
    let l = precalc_sqrt(ax, ay);
    if dx == 0.0 || l == 0.0 {
        return None;
    }
    let k = java_i32_from_f64((l / dx + 1.0) / 2.0);
    let r = amount * (2.0 - dx * (f64::from(k.wrapping_mul(2)) / l + 1.0));
    Some([r * ax, r * ay])
}

pub(crate) fn jac_sn([ax, ay]: [f64; 2], k: f64, amount: f64) -> [f64; 2] {
    let [x_sn, x_cn, x_dn] = super::cluster_o3_p3::jacobi_elliptic(ax, k);
    let [y_sn, y_cn, y_dn] = super::cluster_o3_p3::jacobi_elliptic(ay, 1.0 - k);
    let num_x = x_sn * y_dn;
    let num_y = x_cn * x_dn * y_cn * y_sn;
    let denom = (x_sn * x_sn) * (y_sn * y_sn) * k + y_cn * y_cn;
    let inv = amount / (SMALL_EPSILON + denom);
    [inv * num_x, inv * num_y]
}

pub(crate) fn fibonacci2([ax, ay]: [f64; 2], sc: f64, sc2: f64, amount: f64) -> [f64; 2] {
    const M_SQRT5: f64 = 2.236_067_977_499_79;
    #[allow(clippy::approx_constant)]
    const M_PHI: f64 = 1.618_033_988_749_895;
    let ffive = 1.0 / M_SQRT5;
    let fnatlog = log(M_PHI);
    let a = ay * fnatlog;
    let snum1 = sin(a);
    let cnum1 = cos(a);
    let b = -(ax * PI + ay * fnatlog);
    let snum2 = sin(b);
    let cnum2 = cos(b);
    let eradius1 = sc * exp(sc2 * (ax * fnatlog));
    let eradius2 = sc * exp(sc2 * -(ax * fnatlog - ay * PI));
    [
        amount * (eradius1 * cnum1 - eradius2 * cnum2) * ffive,
        amount * (eradius1 * snum1 - eradius2 * snum2) * ffive,
    ]
}

pub(crate) fn stwin([ax, ay]: [f64; 2], p: STwin, amount: f64) -> [f64; 2] {
    let x = ax * amount * 0.05;
    let y = ay * amount * 0.05;
    let x2 = x * x + p.offset_x2 * 0.0001;
    let y2 = y * y + p.offset_y2 * 0.0001;
    let mut result = (x2 - y2) * sin(TAU * p.distort * (x + y + p.offset_xy * 0.1));
    let mut div = x2 + y2;
    if div == 0.0 {
        div = 1.0;
    }
    result /= div;
    [amount * ax + result, amount * ay + result]
}

pub(crate) fn post_bwraps2([vx, vy]: [f64; 2], p: PostBWraps2, amount: f64) -> [f64; 2] {
    if p.cellsize.abs() < SMALL_EPSILON {
        return [amount * vx, amount * vy];
    }
    let cx = ((vx / p.cellsize).floor() + 0.5) * p.cellsize;
    let cy = ((vy / p.cellsize).floor() + 0.5) * p.cellsize;
    let mut lx = vx - cx;
    let mut ly = vy - cy;
    if lx * lx + ly * ly > p.r2 {
        return [amount * vx, amount * vy];
    }
    lx *= p.g2;
    ly *= p.g2;
    let r = p.rfactor / ((lx * lx + ly * ly) / 4.0 + 1.0);
    lx *= r;
    ly *= r;
    let r2 = (lx * lx + ly * ly) / p.r2;
    let theta = p.inner_twist * (1.0 - r2) + p.outer_twist * r2;
    let s = sin(theta);
    let c = cos(theta);
    [
        amount * (cx + c * lx + s * ly),
        amount * (cy - s * lx + c * ly),
    ]
}

pub(crate) fn rays3([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let t = ax * ax + ay * ay;
    let t2 = t * t;
    let u = 1.0 / sqrt(cos(sin(t2 + SMALL_EPSILON) * sin(1.0 / t2 + SMALL_EPSILON)));
    [
        (amount / 10.0) * u * cos(t) * t / ax,
        (amount / 10.0) * u * tan(t) * t / ay,
    ]
}

pub(crate) fn rose_wf(
    [ax, ay]: [f64; 2],
    amp: f64,
    waves: i32,
    filled: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let a = precalc_atan(ax, ay);
    let mut r = amp * cos(f64::from(waves) * a);
    if filled > 0.0 && filled > rng.next() {
        r *= rng.next();
    }
    [amount * (sin(a) * r), amount * (cos(a) * r)]
}

pub(crate) fn atan_var([ax, ay]: [f64; 2], mode: i32, stretch: f64, amount: f64) -> [f64; 2] {
    let norm = (1.0 / FRAC_PI_2) * amount;
    match mode {
        0 => [amount * ax, norm * atan(stretch * ay)],
        1 => [norm * atan(stretch * ax), amount * ay],
        2 => [norm * atan(stretch * ax), norm * atan(stretch * ay)],
        _ => [0.0, 0.0],
    }
}

pub(crate) fn cone_var(
    [ax, ay]: [f64; 2],
    p: ConeVar,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let r = amount / sqrt(ax * ax * p.warp + ay * ay + p.size1) * p.size2;
    let w = (p.weight * rng.next()) as i32;
    let xx = precalc_atan(ax, ay) * p.radius1 + PI * f64::from(w) * p.radius2;
    [r * cos(xx * p.xwave), r * sin(xx * p.ywave), r * p.height]
}

pub(crate) fn edisc([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let tmp = ax * ax + ay * ay + 1.0;
    let tmp2 = 2.0 * ax;
    let r1 = sqrt(tmp + tmp2);
    let r2 = sqrt(tmp - tmp2);
    let xmax = (r1 + r2) * 0.5;
    let a1 = log(xmax + sqrt(xmax - 1.0));
    let a2 = -acos(ax / xmax);
    let w = amount / 11.570_346_32;
    let mut snv = sin(a1);
    let csv = cos(a1);
    let snhu = sinh(a2);
    let cshu = cosh(a2);
    if ay > 0.0 {
        snv = -snv;
    }
    [w * cshu * csv, w * snhu * snv]
}

pub(crate) fn fan([ax, ay]: [f64; 2], c20: f64, c21: f64, amount: f64) -> [f64; 2] {
    let dx = PI * c20 * c20 + SMALL_EPSILON;
    let dx2 = dx / 2.0;
    let th = precalc_atan(ax, ay);
    let a = if (th + c21 - f64::from(java_i32_from_f64((th + c21) / dx)) * dx) > dx2 {
        th - dx2
    } else {
        th + dx2
    };
    let r = amount * sqrt(ax * ax + ay * ay);
    [r * cos(a), r * sin(a)]
}

pub(crate) fn popcorn2_3d(
    [ax, ay, az]: [f64; 3],
    var_z: f64,
    [px, py, pz, pc]: [f64; 4],
    amount: f64,
) -> ([f64; 2], f64) {
    let tmp_vv = if amount.abs() <= 1.0 {
        amount.abs() * amount
    } else {
        amount
    };
    let temp_pz = if var_z == 0.0 {
        tmp_vv * sin(tan(pc)) * atan2(ay, ax)
    } else {
        var_z
    };
    let temp_tz = if az == 0.0 {
        tmp_vv * sin(tan(pc)) * atan2(ay, ax)
    } else {
        az
    };
    (
        [
            amount * 0.5 * (ax + px * sin(tan(pc * ay))),
            amount * 0.5 * (ay + py * sin(tan(pc * ax))),
        ],
        temp_pz + tmp_vv * (pz * sin(tan(pc)) * temp_tz),
    )
}

pub(crate) fn arcsech2([ax, ay]: [f64; 2], amount: f64) -> [f64; 3] {
    let mut z = Complex::new(ax, ay);
    z.recip();
    let mut z2 = z;
    z2.dec();
    z2.sqrt();
    let mut z3 = z;
    z3.inc();
    z3.sqrt();
    z3.mul(z2);
    z.add(z3);
    z.log();
    z.scale(amount * 2.0 * FRAC_1_PI);
    if z.im < 0.0 {
        [z.re, z.im, 1.0]
    } else {
        [-z.re, z.im, -1.0]
    }
}

pub(crate) fn disc3([ax, ay]: [f64; 2], p: Disc3, amount: f64) -> [f64; 2] {
    let r_pi = PI * sqrt(ax * p.d * ax * p.e + ay * p.f * ay * p.g);
    let sinr = sin(r_pi) * p.a;
    let cosr = cos(r_pi) * p.b;
    let r = amount * precalc_atan(ax, ay) / PI * p.c;
    [sinr * p.h * r, cosr * p.h * r]
}

pub(crate) fn disc3d([ax, ay, az]: [f64; 3], pi_param: f64, amount: f64) -> [f64; 3] {
    let r = sqrt(ay * ay + ax * ax + SMALL_EPSILON);
    let a = pi_param * r;
    let vv = amount * atan2(ax, ay) / (pi_param + SMALL_EPSILON);
    [vv * sin(a), vv * cos(a), vv * (r * cos(az))]
}
