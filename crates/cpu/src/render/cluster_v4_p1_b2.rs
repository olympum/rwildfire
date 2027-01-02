// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::variation_kernels::pow_signed;
use super::Marsaglia;
use crate::scene::{
    BusyBrad, ChaosCubes, GlynnSim1, GlynnSim2B, Mandelbox2D, Minkowskope, PolySurf, PostAsurfCrop,
    SuperShape3D, Truchet2, TruchetFill, TruchetHexFill,
};
use std::f64::consts::{FRAC_PI_4, PI, TAU};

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
fn sqrt(x: f64) -> f64 {
    crate::fast_sqrt::sqrt(x)
}

#[inline]
fn atan2(y: f64, x: f64) -> f64 {
    crate::fast_atan::atan2(y, x)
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
fn log(x: f64) -> f64 {
    crate::java_log::log(x)
}

#[inline]
fn pow(base: f64, exponent: f64) -> f64 {
    pow_signed(base, exponent)
}

#[inline]
fn java_signum(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        x
    } else if x > 0.0 {
        1.0
    } else {
        -1.0
    }
}

#[inline]
fn glsl_mod(x: f64, y: f64) -> f64 {
    x - y * (x / y).floor()
}

#[inline]
fn glsl_fract(x: f64) -> f64 {
    x - x.floor()
}

#[inline]
fn glsl_smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn glsl_mix(x: f64, y: f64, a: f64) -> f64 {
    x * (1.0 - a) + y * a
}

pub(crate) struct Hexnix3DState {
    rswtch: i32,
    fcycle: i32,
    bcycle: i32,
}

impl Hexnix3DState {
    pub(crate) fn new(rng: &mut Marsaglia) -> Self {
        Self {
            rswtch: (rng.next() * 3.0).trunc() as i32,
            fcycle: 0,
            bcycle: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        [ax, ay, az]: [f64; 3],
        [mut vx, mut vy, mut vz]: [f64; 3],
        majp: f64,
        scale: f64,
        zlift: f64,
        three_side: f64,
        amount: f64,
        rng: &mut Marsaglia,
    ) -> [f64; 3] {
        let hlift = sin(PI / 3.0);
        let seg60x = [1.0, 0.5, -0.5, -1.0, -0.5, 0.5];
        let seg60y = [0.0, -hlift, -hlift, 0.0, hlift, hlift];
        let seg120x = [0.0, cos(7.0 * PI / 6.0), cos(11.0 * PI / 6.0)];
        let seg120y = [-1.0, 0.5, 0.5];

        if self.fcycle > 5 {
            self.fcycle = 0;
            self.rswtch = (rng.next() * 3.0).trunc() as i32;
        }
        if self.bcycle > 2 {
            self.bcycle = 0;
            self.rswtch = (rng.next() * 3.0).trunc() as i32;
        }
        let lrmaj = amount;
        let smooth = if amount.abs() <= 0.5 {
            amount * 2.0
        } else {
            1.0
        };
        let pos_neg = if rng.next() < 0.5 { -1.0 } else { 1.0 };
        let abmajp = majp.abs();
        let (majplane, boost) = if abmajp <= 1.0 {
            (0, 0.0)
        } else if abmajp < 2.0 {
            (1, 0.0)
        } else {
            (2, (abmajp - 2.0) * 0.5)
        };
        if majplane == 0 {
            vz += smooth * az * scale * zlift;
        } else if majplane == 1 && majp < 0.0 {
            let gentle_z = if (-2.0..-1.0).contains(&majp) {
                abmajp - 1.0
            } else {
                1.0
            };
            if pos_neg < 0.0 {
                vz += -2.0 * (vz * gentle_z);
            }
        }
        if majplane == 2 && majp < 0.0 {
            if pos_neg > 0.0 {
                vz += smooth * (az * scale * zlift + boost);
            } else {
                vz = (vz - (2.0 * smooth * vz)) + (smooth * pos_neg * (az * scale * zlift + boost));
            }
        } else {
            vz += smooth * (az * scale * zlift + (pos_neg * boost));
        }
        if self.rswtch <= 1 {
            let loc60 = ((rng.next() * 6.0).trunc() as usize).min(5);
            let sx = seg60x[loc60];
            let sy = seg60y[loc60];
            let sm_rotx_tp = (smooth * scale * vx * sx) - (smooth * scale * vy * sy);
            let sm_roty_tp = (smooth * scale * vy * sx) + (smooth * scale * vx * sy);
            let sm_rotx_ft = (ax * smooth * scale * sx) - (ay * smooth * scale * sy);
            let sm_roty_ft = (ay * smooth * scale * sx) + (ax * smooth * scale * sy);
            vx = vx * (1.0 - smooth) + sm_rotx_tp + sm_rotx_ft + smooth * lrmaj * sx;
            vy = vy * (1.0 - smooth) + sm_roty_tp + sm_roty_ft + smooth * lrmaj * sy;
            self.fcycle += 1;
        } else {
            let loc120 = ((rng.next() * 3.0).trunc() as usize).min(2);
            let sx = seg120x[loc120];
            let sy = seg120y[loc120];
            let sm_rotx_tp = (smooth * scale * vx * sx) - (smooth * scale * vy * sy);
            let sm_roty_tp = (smooth * scale * vy * sx) + (smooth * scale * vx * sy);
            let sm_rotx_ft = (ax * smooth * scale * sx) - (ay * smooth * scale * sy);
            let sm_roty_ft = (ay * smooth * scale * sx) + (ax * smooth * scale * sy);
            vx = vx * (1.0 - smooth) + sm_rotx_tp + sm_rotx_ft + smooth * lrmaj * three_side * sx;
            vy = vy * (1.0 - smooth) + sm_roty_tp + sm_roty_ft + smooth * lrmaj * three_side * sy;
            self.bcycle += 1;
        }
        [vx, vy, vz]
    }
}

pub(crate) struct PreStabilizeState {
    table: std::sync::Arc<crate::scene::PreStabilizeTable>,
    start: bool,
}

impl PreStabilizeState {
    pub(crate) fn new(table: std::sync::Arc<crate::scene::PreStabilizeTable>) -> Self {
        Self { table, start: true }
    }

    pub(crate) fn reset(&mut self) {
        self.start = true;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        p: f64,
        dc: bool,
        in_pt: &mut [f64; 3],
        affine_color: &mut f64,
        rng: &mut Marsaglia,
    ) {
        if self.start || rng.next() < p / 1000.0 {
            self.start = false;
            let n = self.table.x.len() as i32;
            let i = rng.random_int(n) as usize;
            in_pt[0] = self.table.x[i];
            in_pt[1] = self.table.y[i];
            in_pt[2] = 0.0;
            if dc {
                *affine_color = self.table.c[i];
            }
        }
    }
}

pub(super) fn post_asurf_crop(
    [vx, vy, vz]: [f64; 3],
    cur_color: f64,
    p: &PostAsurfCrop,
    amount: f64,
) -> ([f64; 3], f64) {
    let x1 = vx * p.scalex;
    let y1 = vy * p.scaley;
    let z1 = vz * p.scalez;
    let rlen = sqrt(p.rot_x * p.rot_x + p.rot_y * p.rot_y + p.rot_z * p.rot_z);
    let (nvx, nvy, nvz) = (p.rot_x / rlen, p.rot_y / rlen, p.rot_z / rlen);
    let rad = p.angle * PI / 180.0;
    let c = crate::java_log::cos(rad);
    let s = crate::java_log::sin(rad);
    let omc = 1.0 - c;
    // Matches js.glsl.mat3 constructor (a00, a10, a20, a01, a11, a21, a02, a12, a22)
    // and vec3.times(mat3): (x*a00 + y*a10 + z*a20, x*a01 + y*a11 + z*a21, x*a02 + y*a12 + z*a22)
    let m00 = c + omc * nvx * nvx;
    let m10 = omc * nvx * nvy - s * nvz;
    let m20 = omc * nvx * nvz + s * nvy;
    let m01 = omc * nvx * nvy + s * nvz;
    let m11 = c + omc * nvy * nvy;
    let m21 = omc * nvy * nvz - s * nvx;
    let m02 = omc * nvx * nvz - s * nvy;
    let m12 = omc * nvy * nvz + s * nvx;
    let m22 = c + omc * nvz * nvz;

    let (mut px, mut py, mut pz) = (x1, y1, z1);
    let (mut ox, mut oy, mut oz) = (vx, vy, vz);
    let mut color = cur_color;
    for _ in 0..p.iterations {
        px = (px + 1.0).abs() - (px - 1.0).abs() - px;
        py = (py + 1.0).abs() - (py - 1.0).abs() - py;
        if p.mode == 0 {
            pz = (pz + 1.0).abs() - (pz - 1.0).abs() - pz;
        }
        let rr = sqrt(px * px + py * py + pz * pz);
        if rr < p.min_rr {
            let f = p.max_rr / p.min_rr;
            px *= f;
            py *= f;
            pz *= f;
        } else if rr < p.max_rr {
            let f = p.max_rr / rr;
            px *= f;
            py *= f;
            pz *= f;
        }
        let nx = px * m00 + py * m10 + pz * m20;
        let ny = px * m01 + py * m11 + pz * m21;
        let nz = px * m02 + py * m12 + pz * m22;
        px = nx + x1;
        py = ny + y1;
        pz = nz + z1;
        let rr2 = px * px + py * py + pz * pz;
        if rr2 < p.bailout {
            ox *= amount;
            oy *= amount;
            oz *= amount;
            color = crate::java_log::sin(rr2) * p.pcolor;
        } else {
            ox = 0.0;
            oy = 0.0;
            oz = 0.0;
        }
    }
    ([ox, oy, oz], color)
}

pub(super) fn post_crop_polygon(
    [vx, vy]: [f64; 2],
    kind: i32,
    radius: f64,
    invert: i32,
    amount: f64,
) -> ([f64; 2], bool) {
    // Java G.clamp(x, lo, hi) = Math.min(Math.max(x, lo), hi); safe when radius < 0 (lo > hi).
    let g_clamp = |x: f64, lo: f64, hi: f64| x.max(lo).min(hi);
    let d = match kind {
        4 => {
            let (kx, ky, kz, kw) = (-0.5, 0.86602540378, 0.57735026919, 1.73205080757);
            let mut px = vx.abs();
            let mut py = vy.abs();
            let t0 = kx * px + ky * py;
            let f0 = 2.0 * t0.min(0.0);
            px -= kx * f0;
            py -= ky * f0;
            let t1 = ky * px + kx * py;
            let f1 = 2.0 * t1.min(0.0);
            px -= ky * f1;
            py -= kx * f1;
            px -= g_clamp(px, radius * kz, radius * kw);
            py -= radius;
            sqrt(px * px + py * py) * java_signum(py)
        }
        3 => {
            let (kx, ky, kz) = (-0.9238795325, 0.3826834323, 0.4142135623);
            let mut px = vx.abs();
            let mut py = vy.abs();
            let f0 = 2.0 * (kx * px + ky * py).min(0.0);
            px -= kx * f0;
            py -= ky * f0;
            let f1 = 2.0 * (-kx * px + ky * py).min(0.0);
            px -= -kx * f1;
            py -= ky * f1;
            px -= g_clamp(px, -kz * radius, kz * radius);
            py -= radius;
            sqrt(px * px + py * py) * java_signum(py)
        }
        2 => {
            let (kx, ky, kz) = (-0.866025404, 0.5, 0.577350269);
            let mut px = vx.abs();
            let mut py = vy.abs();
            let f0 = 2.0 * (kx * px + ky * py).min(0.0);
            px -= kx * f0;
            py -= ky * f0;
            px -= g_clamp(px, -kz * radius, kz * radius);
            py -= radius;
            sqrt(px * px + py * py) * java_signum(py)
        }
        1 => {
            let (kx, ky, kz) = (0.809016994, 0.587785252, 0.726542528);
            let mut px = vx.abs();
            let mut py = -vy;
            let f0 = 2.0 * (-kx * px + ky * py).min(0.0);
            px -= -kx * f0;
            py -= ky * f0;
            let f1 = 2.0 * (kx * px + ky * py).min(0.0);
            px -= kx * f1;
            py -= ky * f1;
            px -= g_clamp(px, -radius * kz, radius * kz);
            py -= radius;
            sqrt(px * px + py * py) * java_signum(py)
        }
        0 => sqrt(vx * vx + vy * vy) - radius,
        _ => 0.0,
    };
    let mut x = vx;
    let mut y = vy;
    let mut hidden = false;
    if invert == 0 {
        if d > 0.0 {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if d <= 0.0 {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * x, amount * y], hidden)
}

pub(super) fn chaos_cubes(
    [ax, ay, az]: [f64; 3],
    cur_color: f64,
    p: &ChaosCubes,
    amount: f64,
    rng: &mut Marsaglia,
    cancelled: &dyn Fn() -> bool,
) -> Result<([f64; 3], f64), &'static str> {
    let rot_x = |pt: &mut [f64; 3], angle: f64| {
        let (y, z) = (pt[1], pt[2]);
        pt[1] = cos(angle) * y - sin(angle) * z;
        pt[2] = sin(angle) * y + cos(angle) * z;
    };
    let rot_y = |pt: &mut [f64; 3], angle: f64| {
        let (x, z) = (pt[0], pt[2]);
        pt[0] = cos(angle) * x + sin(angle) * z;
        pt[2] = -sin(angle) * x + cos(angle) * z;
    };
    let rot_z = |pt: &mut [f64; 3], angle: f64| {
        let (x, y) = (pt[0], pt[1]);
        pt[0] = cos(angle) * x - sin(angle) * y;
        pt[1] = sin(angle) * x + cos(angle) * y;
    };
    let mut pt = [ax, ay, az];
    let rx = p.rot_x.to_radians();
    let ry = p.rot_y.to_radians();
    let rz = p.rot_z.to_radians();
    if rx != 0.0 {
        rot_x(&mut pt, rx);
    }
    if ry != 0.0 {
        rot_y(&mut pt, ry);
    }
    if rz != 0.0 {
        rot_z(&mut pt, rz);
    }
    let c = pt;
    let (mut last_ix, mut last_iy, mut last_iz) = (0i32, 0i32, 0i32);
    let mut last_v_index = 0i32;
    let mut path_length = 0.0;
    for _ in 0..p.depth {
        let current_mode = if p.mode == 7 {
            if rng.next() < 0.5 {
                p.mode7_a
            } else {
                p.mode7_b
            }
        } else {
            p.mode
        };
        match current_mode {
            0..=5 => {
                const MAX_RETRIES: u32 = 10_000;
                let mut retries = 0u32;
                let (ix, iy, iz) = loop {
                    if retries >= MAX_RETRIES {
                        return Err("chaosCubes failed to select valid cube");
                    }
                    if retries > 0 && retries.is_multiple_of(256) && cancelled() {
                        return Err("render cancelled");
                    }
                    retries += 1;
                    let ix = (rng.next() * 3.0) as i32 - 1;
                    let iy = (rng.next() * 3.0) as i32 - 1;
                    let iz = (rng.next() * 3.0) as i32 - 1;
                    let valid = match current_mode {
                        0 => {
                            let hcm = i32::from(ix == 0) + i32::from(iy == 0) + i32::from(iz == 0);
                            if p.invert == 0 {
                                hcm < 2
                            } else {
                                hcm >= 2
                            }
                        }
                        1 => {
                            let hcv = ix.abs() + iy.abs() + iz.abs();
                            if p.invert == 0 {
                                hcv <= 1
                            } else {
                                hcv > 1
                            }
                        }
                        2 => {
                            let icc = ix == 0 && iy == 0 && iz == 0;
                            if p.invert == 0 {
                                !icc
                            } else {
                                icc
                            }
                        }
                        3 => {
                            let zc = i32::from(ix == 0) + i32::from(iy == 0) + i32::from(iz == 0);
                            let origin = ix == 0 && iy == 0 && iz == 0;
                            if p.invert == 0 {
                                zc < 2 || origin
                            } else {
                                zc >= 2 && !origin
                            }
                        }
                        4 => {
                            let sum = ix.abs() + iy.abs() + iz.abs();
                            if p.invert == 0 {
                                sum == 3
                            } else {
                                sum != 3
                            }
                        }
                        5 => {
                            let nz = i32::from(ix != 0) + i32::from(iy != 0) + i32::from(iz != 0);
                            if p.invert == 0 {
                                nz == 2
                            } else {
                                nz != 2
                            }
                        }
                        _ => true,
                    };
                    if valid {
                        break (ix, iy, iz);
                    }
                };
                last_ix = ix;
                last_iy = iy;
                last_iz = iz;
                pt[0] = pt[0] * p.scale_x - f64::from(ix) * p.offset * (1.0 - p.scale_x);
                pt[1] = pt[1] * p.scale_y - f64::from(iy) * p.offset * (1.0 - p.scale_y);
                pt[2] = pt[2] * p.scale_z - f64::from(iz) * p.offset * (1.0 - p.scale_z);
                if p.julia > 0 {
                    pt[0] += c[0];
                    pt[1] += c[1];
                    pt[2] += c[2];
                }
            }
            6 => {
                let vertices = [
                    [p.offset, p.offset, 0.0],
                    [p.offset, -p.offset, 0.0],
                    [-p.offset, -p.offset, 0.0],
                    [-p.offset, p.offset, 0.0],
                    [0.0, 0.0, p.offset * p.scale_y * 0.5],
                ];
                last_v_index = ((rng.next() * 5.0) as i32).min(4);
                let v = vertices[last_v_index as usize];
                pt[0] = (pt[0] + v[0]) * 0.5;
                pt[1] = (pt[1] + v[1]) * 0.5;
                pt[2] = (pt[2] + v[2]) * 0.5;
            }
            _ => {}
        }
        if p.twist_x != 0.0 {
            let a = pt[0] * p.twist_x;
            rot_x(&mut pt, a);
        }
        if p.twist_y != 0.0 {
            let a = pt[1] * p.twist_y;
            rot_y(&mut pt, a);
        }
        if p.twist_z != 0.0 {
            let a = pt[2] * p.twist_z;
            rot_z(&mut pt, a);
        }
        path_length += (pt[0] * pt[0] + pt[1] * pt[1] + pt[2] * pt[2]).sqrt();
    }
    if p.sphere_invert > 0 {
        let r2 = pt[0] * pt[0] + pt[1] * pt[1] + pt[2] * pt[2];
        if r2 > 1.0e-6 {
            let factor = (p.sphere_radius * p.sphere_radius) / r2;
            pt[0] *= factor;
            pt[1] *= factor;
            pt[2] *= factor;
        }
    }
    let mut color = cur_color;
    if p.color_mode > 0 {
        let mut calc = match p.color_mode {
            1 => (pt[0] / p.offset + pt[1] / p.offset + pt[2] / p.offset) / 3.0,
            2 => {
                if p.mode == 6 {
                    f64::from(last_v_index) / 4.0
                } else {
                    f64::from((last_ix + 1) + (last_iy + 1) * 3 + (last_iz + 1) * 9) / 26.0
                }
            }
            3 => (pt[0] * pt[0] + pt[1] * pt[1] + pt[2] * pt[2]).sqrt() / p.offset,
            4 => path_length / (f64::from(p.depth) * p.offset),
            5 => {
                let axy = crate::java_log::atan2(pt[1], pt[0]);
                let axz = crate::java_log::atan2(pt[2], pt[0]);
                (axy + axz + TAU) / (4.0 * PI)
            }
            _ => 0.0,
        };
        calc *= p.color_speed;
        calc = ((calc % 1.0) + 1.0) % 1.0;
        color += (calc - color) * amount;
    }
    Ok(([pt[0] * amount, pt[1] * amount, pt[2] * amount], color))
}

pub(super) fn poly_surf(
    [ax, ay, az]: [f64; 3],
    cur_color: f64,
    p: &PolySurf,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], f64) {
    let sign_x = if ax >= 0.0 { 1.0 } else { -1.0 };
    let sign_y = if ay >= 0.0 { 1.0 } else { -1.0 };
    let (mut xc, mut yc, mut zc) = (ax, ay, az);
    if p.julia > 0 {
        xc += p.julia_x;
        yc += p.julia_y;
        zc += p.julia_z;
    }
    if p.enable_fold > 0 {
        xc = (xc + p.fold_x).abs() - (xc - p.fold_x).abs() - xc;
        yc = (yc + p.fold_y).abs() - (yc - p.fold_y).abs() - yc;
    }
    if p.enable_offset > 0 {
        xc += p.offset_x;
        yc += p.offset_y;
        zc += p.offset_z;
    }
    let xa = xc.abs();
    let ya = yc.abs();
    let c2z = 2.0 * p.c;
    let c2 = p.c * p.c;
    let r2 = xa * xa + ya * ya + zc * zc;
    let r = amount / (r2 * c2 + c2z * zc + 1.0);
    let mut dx = r * xa;
    let mut dy = r * ya;
    let mut dz = r * (zc + p.c * r2);
    if p.rot_x != 0.0 || p.rot_y != 0.0 || p.rot_z != 0.0 {
        let (rx, ry, rz) = (
            p.rot_x.to_radians(),
            p.rot_y.to_radians(),
            p.rot_z.to_radians(),
        );
        let (cx, sx) = (cos(rx), sin(rx));
        let (cy, sy) = (cos(ry), sin(ry));
        let (cz, sz) = (cos(rz), sin(rz));
        let (ty, tz) = (dy * cx - dz * sx, dy * sx + dz * cx);
        dy = ty;
        dz = tz;
        let (tx, tz) = (dx * cy + dz * sy, -dx * sy + dz * cy);
        dx = tx;
        dz = tz;
        let (tx, ty) = (dx * cz - dy * sz, dx * sz + dy * cz);
        dx = tx;
        dy = ty;
    }
    if p.enable_invert > 0 {
        let r2_inv = dx * dx + dy * dy + dz * dz;
        if r2_inv > 1.0e-9 {
            let factor = (p.invert_radius * p.invert_radius) / r2_inv;
            dx *= factor;
            dy *= factor;
            dz *= factor;
        }
    }
    let ox = if p.mirror_x > 0 && rng.next() < 0.5 {
        -1.0
    } else {
        1.0
    } * sign_x
        * dx;
    let oy = if p.mirror_y > 0 && rng.next() < 0.5 {
        -1.0
    } else {
        1.0
    } * sign_y
        * dy;
    let oz = if p.mirror_z > 0 && rng.next() < 0.5 {
        -1.0
    } else {
        1.0
    } * dz;
    let mut color = cur_color;
    if p.color_mode > 0 {
        let mut calc = match p.color_mode {
            1 => sqrt(dx * dx + dy * dy + dz * dz),
            2 => (atan2(dy, dx) / TAU) + 0.5,
            3 => dz,
            _ => 0.0,
        };
        calc *= p.color_speed;
        calc = ((calc % 1.0) + 1.0) % 1.0;
        color += (calc - color) * amount;
    }
    ([ox, oy, oz], color)
}

pub(super) fn hexes(
    [ax, ay]: [f64; 2],
    cellsize: f64,
    power: f64,
    rotate: f64,
    scale: f64,
    amount: f64,
) -> Option<[f64; 2]> {
    if cellsize == 0.0 {
        return None;
    }
    const A_HEX: f64 = 1.0 / 3.0;
    const B_HEX: f64 = 1.732_050_807_568_877_2 / 3.0;
    const C_HEX: f64 = -1.0 / 3.0;
    const D_HEX: f64 = 1.732_050_807_568_877_2 / 3.0;
    const A_CART: f64 = 1.5;
    const B_CART: f64 = -1.5;
    const C_CART: f64 = 1.732_050_807_568_877_2 / 2.0;
    const D_CART: f64 = 1.732_050_807_568_877_2 / 2.0;
    const CELL_CHOICE: [[i32; 2]; 9] = [
        [-1, -1],
        [-1, 0],
        [-1, 1],
        [0, -1],
        [0, 0],
        [0, 1],
        [1, -1],
        [1, 0],
        [1, 1],
    ];
    let cell_centre = |x: i32, y: i32, s: f64| -> [f64; 2] {
        [
            (A_CART * f64::from(x) + B_CART * f64::from(y)) * s,
            (C_CART * f64::from(x) + D_CART * f64::from(y)) * s,
        ]
    };
    let vratio = |p: [f64; 2], q: [f64; 2], u: [f64; 2]| -> f64 {
        let pmqx = p[0] - q[0];
        let pmqy = p[1] - q[1];
        if pmqx == 0.0 && pmqy == 0.0 {
            return 1.0;
        }
        2.0 * ((u[0] - q[0]) * pmqx + (u[1] - q[1]) * pmqy) / (pmqx * pmqx + pmqy * pmqy)
    };
    let voronoi7 = |pts: &[[f64; 2]; 7], u: [f64; 2]| -> f64 {
        let mut ratiomax = -1.0e100;
        for &pt in &pts[1..] {
            let ratio = vratio(pt, pts[0], u);
            if ratio > ratiomax {
                ratiomax = ratio;
            }
        }
        ratiomax
    };
    let s = cellsize;
    let mut u = [ax, ay];
    let mut hx = ((A_HEX * u[0] + B_HEX * u[1]) / s).floor() as i32;
    let mut hy = ((C_HEX * u[0] + D_HEX * u[1]) / s).floor() as i32;
    let mut pts9 = [[0.0; 2]; 9];
    let mut idx = 0;
    for di in -1..=1 {
        for dj in -1..=1 {
            pts9[idx] = cell_centre(hx.wrapping_add(di), hy.wrapping_add(dj), s);
            idx += 1;
        }
    }
    let mut d2min = 1.0e100;
    let mut q = 0;
    for (i, pt) in pts9.iter().enumerate() {
        let d2 = (pt[0] - u[0]) * (pt[0] - u[0]) + (pt[1] - u[1]) * (pt[1] - u[1]);
        if d2 < d2min {
            d2min = d2;
            q = i;
        }
    }
    hx = hx.wrapping_add(CELL_CHOICE[q][0]);
    hy = hy.wrapping_add(CELL_CHOICE[q][1]);
    let pts7 = [
        cell_centre(hx, hy, s),
        cell_centre(hx, hy.wrapping_add(1), s),
        cell_centre(hx.wrapping_add(1), hy.wrapping_add(1), s),
        cell_centre(hx.wrapping_add(1), hy, s),
        cell_centre(hx, hy.wrapping_sub(1), s),
        cell_centre(hx.wrapping_sub(1), hy.wrapping_sub(1), s),
        cell_centre(hx.wrapping_sub(1), hy, s),
    ];
    let l1 = voronoi7(&pts7, u);
    let dxo = u[0] - pts7[0][0];
    let dyo = u[1] - pts7[0][1];
    let trg_l = pow(l1 + 1e-100, power) * scale;
    let rot_sin = sin(rotate * TAU);
    let rot_cos = cos(rotate * TAU);
    let mut vx = dxo * rot_cos + dyo * rot_sin;
    let mut vy = -dxo * rot_sin + dyo * rot_cos;
    u[0] = vx + pts7[0][0];
    u[1] = vy + pts7[0][1];
    let l2 = voronoi7(&pts7, u);
    let l = if l1 > l2 { l1 } else { l2 };
    let r = if l < 0.5 {
        trg_l / l1
    } else if l > 0.8 {
        trg_l / l2
    } else {
        ((trg_l / l1) * (0.8 - l) + (trg_l / l2) * (l - 0.5)) / 0.3
    };
    vx = vx * r + pts7[0][0];
    vy = vy * r + pts7[0][1];
    Some([amount * vx, amount * vy])
}

pub(super) fn truchet_fill([ax, ay]: [f64; 2], p: TruchetFill, amount: f64) -> [f64; 2] {
    let onen = 1.0 / p.exponent;
    let seed2 = sqrt(p.seed * 1.5) / (p.seed * 0.5) * 0.25;
    let rmax = 0.5 * (pow(2.0, onen) - 1.0) * p.width;
    let scale = 1.0 / amount;
    let x0 = ax * scale;
    let y0 = ay * scale;
    let rx = x0 - x0.round_ties_even();
    let x = if rx < 0.0 { 1.0 + rx } else { rx };
    let ry = y0 - y0.round_ties_even();
    let y = if ry < 0.0 { 1.0 + ry } else { ry };
    let tiletype = if p.seed == 0.0 {
        0.0
    } else if p.seed == 1.0 {
        1.0
    } else {
        let xr = ax.abs().round_ties_even() * seed2;
        let yr = ay.abs().round_ties_even() * seed2;
        let niter = xr + yr + xr * yr;
        let randint = (((p.seed + niter) * seed2 * 0.5) * 32747.0 + 12345.0) % 65535.0;
        randint % 2.0
    };
    let (r0, r1) = if tiletype < 1.0 {
        (
            pow(pow(x.abs(), p.exponent) + pow(y.abs(), p.exponent), onen),
            pow(
                pow((x - 1.0).abs(), p.exponent) + pow((y - 1.0).abs(), p.exponent),
                onen,
            ),
        )
    } else {
        (
            pow(
                pow((x - 1.0).abs(), p.exponent) + pow(y.abs(), p.exponent),
                onen,
            ),
            pow(
                pow(x.abs(), p.exponent) + pow((y - 1.0).abs(), p.exponent),
                onen,
            ),
        )
    };
    let (x1, y1) = if (r0 - 0.5).abs() / rmax < 1.0 {
        (2.0 * (x + ax.floor()), 2.0 * (y + ay.floor()))
    } else {
        (0.0, 0.0)
    };
    if (r1 - 0.5).abs() / rmax < 1.0 {
        [
            x1 + 2.0 * (x + ax.floor()) - ax,
            y1 + 2.0 * (y + ay.floor()) - ay,
        ]
    } else {
        [x1 - ax, y1 - ay]
    }
}

pub(super) fn truchet_hex_fill(
    [ax, ay]: [f64; 2],
    p: TruchetHexFill,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    const M_SQRT3_2: f64 = 0.8660254037844386;
    const M_SQRT3: f64 = 1.7320508075688772;
    let r1 = rng.next();
    let s1 = if rng.next() < 0.5 {
        p.spreadx
    } else {
        -p.spreadx
    };
    let rx = (log(r1) * s1).floor();
    let r2 = rng.next();
    let s2 = if rng.next() < 0.5 {
        p.spready
    } else {
        -p.spready
    };
    let rz = (log(r2) * s2).floor();
    let fx_h = M_SQRT3 * rx + M_SQRT3_2 * if rng.next() < 0.5 { rz } else { -rz };
    let fy_h = 1.5 * rz;
    let mut add = true;
    if p.seed == 1 && (rx % 2.0 == 0.0) && (rz % 2.0 == 0.0) {
        add = false;
    }
    if p.seed >= 2 {
        let mut hash_f = sin(fx_h * 12.9898 + fy_h * 78.233 + f64::from(p.seed)) * 43758.5453;
        hash_f -= hash_f.floor();
        if hash_f < 0.5 {
            add = false;
        }
    }
    let nnn = 3.0 * f64::from(p.n);
    let nnnn = 1.0 / nnn;
    let se = exp(PI * nnnn);
    let k_factor = 2.0 / (se + 1.0 / se);
    let rangle = (rng.next() * nnn).floor() * TAU * nnnn;
    let y_aux = if p.flipy == 0 {
        if add {
            ay
        } else {
            -ay
        }
    } else {
        ay
    };
    let x_aux = if p.flipx == 0 {
        if add {
            ax
        } else {
            -ax
        }
    } else {
        ax
    };
    let fy0 = y_aux * nnnn;
    let fx0 = x_aux * nnnn;
    let sn = sin(fy0 * PI + rangle);
    let cs = cos(fy0 * PI + rangle);
    let a = k_factor * exp(fx0 * PI);
    let mut fx = a * cs;
    let mut fy = a * sn;
    let mut big_a = atan2(fy, fx);
    if big_a < 0.0 {
        big_a += TAU;
    }
    big_a = (1.5 * big_a / PI).floor();
    let ang = (PI + big_a * TAU) / 3.0;
    let fx_new = fx - cos(ang) * 2.0;
    let fy_new = fy - sin(ang) * 2.0;
    if add {
        fx = M_SQRT3_2 * fx_new - 0.5 * fy_new;
        fy = 0.5 * fx_new + M_SQRT3_2 * fy_new;
    } else {
        fx = M_SQRT3_2 * fx_new + 0.5 * fy_new;
        fy = -0.5 * fx_new + M_SQRT3_2 * fy_new;
    }
    [amount * (fx * 0.5 + fx_h), amount * (fy * 0.5 + fy_h)]
}

pub(super) fn mandelbox_2d(
    [ax, ay]: [f64; 2],
    affine_color: f64,
    p: &Mandelbox2D,
    amount: f64,
) -> ([f64; 2], Option<f64>) {
    let mut x = ax;
    let mut y = ay;
    let (cx, cy) = if p.julia_mode == 1 {
        (p.julia_x, p.julia_y)
    } else {
        (x, y)
    };
    let min_r2 = p.min_radius * p.min_radius;
    let fix_r2 = p.fixed_radius * p.fixed_radius;
    let rot_rad = p.rotation.to_radians();
    let cos_r = crate::java_log::cos(rot_rad);
    let sin_r = crate::java_log::sin(rot_rad);
    let mut blended = affine_color;
    for _ in 0..p.iterations {
        if p.coloring_mode == 2 {
            let target = (crate::java_log::atan2(y, x) / TAU) + 0.5;
            blended += (target - blended) * p.color_speed;
        }
        if p.mode == 0 {
            if x > p.fold_limit {
                x = 2.0 * p.fold_limit - x;
            } else if x < -p.fold_limit {
                x = -2.0 * p.fold_limit - x;
            }
            if y > p.fold_limit {
                y = 2.0 * p.fold_limit - y;
            } else if y < -p.fold_limit {
                y = -2.0 * p.fold_limit - y;
            }
            let r2 = x * x + y * y;
            if r2 < min_r2 {
                let f = fix_r2 / min_r2;
                x *= f;
                y *= f;
            }
            x *= p.scale;
            y *= p.scale;
            if p.rotation != 0.0 {
                let xn = x * cos_r - y * sin_r;
                y = x * sin_r + y * cos_r;
                x = xn;
            }
            x += cx;
            y += cy;
        } else if p.mode == 1 {
            x *= p.scale;
            y *= p.scale;
            x += cx;
            y += cy;
            if p.rotation != 0.0 {
                let xn = x * cos_r - y * sin_r;
                y = x * sin_r + y * cos_r;
                x = xn;
            }
            if x > p.fold_limit {
                x = 2.0 * p.fold_limit - x;
            } else if x < -p.fold_limit {
                x = -2.0 * p.fold_limit - x;
            }
            if y > p.fold_limit {
                y = 2.0 * p.fold_limit - y;
            } else if y < -p.fold_limit {
                y = -2.0 * p.fold_limit - y;
            }
            let r2 = x * x + y * y;
            if r2 < min_r2 {
                let f = fix_r2 / r2;
                x *= f;
                y *= f;
            }
        } else {
            if x > p.fold_limit {
                x = 2.0 * p.fold_limit - x;
            } else if x < -p.fold_limit {
                x = -2.0 * p.fold_limit - x;
            }
            if y > p.fold_limit {
                y = 2.0 * p.fold_limit - y;
            } else if y < -p.fold_limit {
                y = -2.0 * p.fold_limit - y;
            }
            x += cx;
            y += cy;
            x *= p.scale;
            y *= p.scale;
            if p.rotation != 0.0 {
                let xn = x * cos_r - y * sin_r;
                y = x * sin_r + y * cos_r;
                x = xn;
            }
            let r2 = x * x + y * y;
            if r2 < min_r2 {
                let f = fix_r2 / r2;
                x *= f;
                y *= f;
            }
        }
    }
    let out_col = match p.coloring_mode {
        1 => Some((crate::java_log::atan2(y, x) / TAU) + 0.5),
        2 => Some(blended),
        _ => None,
    };
    ([x * amount, y * amount], out_col)
}

pub(super) fn hypercrop(
    [ax, ay, az]: [f64; 3],
    n: i32,
    rad: f64,
    zero: f64,
    amount: f64,
) -> [f64; 3] {
    let nf = f64::from(n);
    let coef = nf * 0.5 / PI;
    let (mut fx, mut fy, mut fz) = (ax, ay, az);
    let a0 = PI / nf;
    let len = 1.0 / cos(a0);
    let d = rad * sin(a0) * len;
    let angle = (atan2(ay, ax) * coef).floor() / coef + PI / nf;
    let x0 = cos(angle) * len;
    let y0 = sin(angle) * len;
    if sqrt((ax - x0) * (ax - x0) + (ay - y0) * (ay - y0)) < d {
        if zero > 1.5 {
            fx = x0;
            fy = y0;
            fz = 0.0;
        } else if zero > 0.5 {
            fx = 0.0;
            fy = 0.0;
            fz = 0.0;
        } else {
            let rangle = atan2(ay - y0, ax - x0);
            fx = x0 + cos(rangle) * d;
            fy = y0 + sin(rangle) * d;
            fz = 0.0;
        }
    }
    [fx * amount, fy * amount, fz * amount]
}

pub(super) fn minkowskope([ax, ay]: [f64; 2], p: Minkowskope, amount: f64) -> [f64; 2] {
    let alt_wave = p.frequencyx <= 0.0;
    let minkowski = |x: f64| {
        let mut pp = 0.0;
        let mut q = 1.0;
        let mut r = pp + 1.0;
        let mut s = 1.0;
        let mut d = 1.0;
        let mut y = pp;
        for _ in 0..20 {
            d *= 0.5;
            let m = pp + r;
            let n = q + s;
            if x < m / n {
                r = m;
                s = n;
            } else {
                y += d;
                pp = m;
                q = n;
            }
        }
        y + d
    };
    let minkosine = |x: f64| {
        let lp = x.abs() % 4.0;
        let mut pv = x.abs() % 2.0;
        if pv > 1.0 {
            pv = 2.0 - pv;
        }
        let mink = if alt_wave {
            minkowski(pv) - pv
        } else {
            minkowski(pv)
        };
        if (lp < 2.0) ^ (x > 0.0) {
            mink
        } else {
            -mink
        }
    };
    let tpf = 0.5 * p.frequencyx;
    let tpf2 = 0.5 * p.frequencyy;
    let pt = p.perturbation * minkosine(tpf2 * ay);
    let t = if p.damping.abs() <= EPSILON {
        p.amplitude * minkosine(tpf * ax + pt - 1.0) + p.separation
    } else {
        p.amplitude * exp(-ax.abs() * p.damping) * minkosine(tpf * ax + pt - 1.0) + p.separation
    };
    if ay.abs() <= t {
        [-amount * ax, -amount * ay]
    } else {
        [amount * ax, amount * ay]
    }
}

pub(super) fn blur_circle(amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let x = 2.0 * rng.next() - 1.0;
    let y = 2.0 * rng.next() - 1.0;
    let absx = if x < 0.0 { -x } else { x };
    let absy = if y < 0.0 { -y } else { y };
    let (perimeter, side) = if absx >= absy {
        let per = if x >= absy { absx + y } else { 5.0 * absx - y };
        (per, absx)
    } else {
        let per = if y >= absx {
            3.0 * absy - x
        } else {
            7.0 * absy + x
        };
        (per, absy)
    };
    let r = amount * side;
    let ang = FRAC_PI_4 * perimeter / side - FRAC_PI_4;
    [r * cos(ang), r * sin(ang)]
}

pub(super) fn glynn_sim1(
    [ax, ay]: [f64; 2],
    p: GlynnSim1,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let a = PI * p.phi1 / 180.0;
    let x1 = p.radius * cos(a);
    let y1 = p.radius * sin(a);
    let abs_pow = p.pow.abs();
    let circle = |rng: &mut Marsaglia| -> [f64; 2] {
        let rc = p.radius1 * (p.thickness + (1.0 - p.thickness) * rng.next());
        let phi = TAU * rng.next();
        [rc * cos(phi) + x1, rc * sin(phi) + y1]
    };
    let r = sqrt(ax * ax + ay * ay);
    let alpha = p.radius / r;
    if r < p.radius {
        let pt = circle(rng);
        [amount * pt[0], amount * pt[1]]
    } else {
        let mut pt = if rng.next() > p.contrast * pow(alpha, abs_pow) {
            [ax, ay]
        } else {
            [alpha * alpha * ax, alpha * alpha * ay]
        };
        let z = (pt[0] - x1) * (pt[0] - x1) + (pt[1] - y1) * (pt[1] - y1);
        if z < p.radius1 * p.radius1 {
            pt = circle(rng);
        }
        [amount * pt[0], amount * pt[1]]
    }
}

pub(super) fn glynn_sim2b(
    [ax, ay, az]: [f64; 3],
    p: &GlynnSim2B,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], Option<f64>) {
    let phi10 = PI * p.phi1 / 180.0;
    let phi20 = PI * p.phi2 / 180.0;
    let gamma = p.thickness * (2.0 * p.radius + p.thickness) / (p.radius + p.thickness);
    let delta = phi20 - phi10;
    let abs_pow = p.pow.abs();
    let rot_x_rad = PI * p.rot_x / 180.0;
    let rot_y_rad = PI * p.rot_y / 180.0;
    let rot_z_rad = PI * p.rot_z / 180.0;
    let circ_rot_x = PI * p.circle_rot_x / 180.0;
    let circ_rot_y = PI * p.circle_rot_y / 180.0;

    let (mut x, mut y, mut z) = (ax, ay, az);
    let r = sqrt(x * x + y * y);
    let alpha = p.radius / r;
    if r < p.radius {
        let rc = p.radius + p.thickness - gamma * rng.next();
        let phi = phi10 + delta * rng.next();
        let mut cx = rc * cos(phi);
        let mut cy = rc * sin(phi);
        let mut cz = (rng.next() - 0.5) * 2.0 * p.circle_thickness_z;
        let (sx, cxr) = (sin(circ_rot_x), cos(circ_rot_x));
        let (sy, cyr) = (sin(circ_rot_y), cos(circ_rot_y));
        let ty = cy * cxr - cz * sx;
        let tz = cy * sx + cz * cxr;
        cy = ty;
        cz = tz;
        let tx = cx * cyr + cz * sy;
        let tz = -cx * sy + cz * cyr;
        cx = tx;
        cz = tz;
        x = cx;
        y = cy;
        z = cz;
    } else if rng.next() <= p.contrast * pow(alpha, abs_pow) {
        x *= alpha * alpha;
        y *= alpha * alpha;
    }
    x *= p.scale_x;
    y *= p.scale_y;
    z *= p.scale_z;
    let tx = x + p.shear_yx * y + p.shear_zx * z;
    let ty = y + p.shear_xy * x + p.shear_zy * z;
    let tz = z + p.shear_xz * x + p.shear_yz * y;
    x = tx;
    y = ty;
    z = tz;
    let (srx, crx) = (sin(rot_x_rad), cos(rot_x_rad));
    let (sry, cry) = (sin(rot_y_rad), cos(rot_y_rad));
    let (srz, crz) = (sin(rot_z_rad), cos(rot_z_rad));
    let ry = y * crx - z * srx;
    let rz = y * srx + z * crx;
    y = ry;
    z = rz;
    let rx = x * cry + z * sry;
    let rz = -x * sry + z * cry;
    x = rx;
    z = rz;
    let rx = x * crz - y * srz;
    let ry = x * srz + y * crz;
    x = rx;
    y = ry;
    z += p.offset_z;

    let out_col = if p.color_mode == 0 {
        None
    } else {
        let mut hue = 0.0;
        if p.color_mode == 1 || p.color_mode == 3 {
            hue = (z * p.z_hue_scale) % 1.0;
            if hue < 0.0 {
                hue += 1.0;
            }
        }
        if p.color_mode == 2 || p.color_mode == 3 {
            let shift = (rng.next() - 0.5) * 2.0 * p.random_hue_amount;
            hue = (hue + shift) % 1.0;
            if hue < 0.0 {
                hue += 1.0;
            }
        }
        if p.color_mode == 4 {
            hue = p.fixed_hue;
        }
        Some(hue)
    };
    ([amount * x, amount * y, amount * z], out_col)
}

pub(super) fn super_shape_3d(p: &SuperShape3D, amount: f64, rng: &mut Marsaglia) -> [f64; 3] {
    let n1n_1 = -1.0 / p.n1_1;
    let n1n_2 = -1.0 / p.n1_2;
    let an2_1 = pow((1.0 / p.a1).abs(), p.n2_1);
    let an2_2 = pow((1.0 / p.a2).abs(), p.n2_2);
    let bn3_1 = pow((1.0 / p.b1).abs(), p.n3_1);
    let bn3_2 = pow((1.0 / p.b2).abs(), p.n3_2);
    let m4_1 = p.m1 / 4.0;
    let m4_2 = p.m2 / 4.0;
    let rho_pi = p.rho * std::f64::consts::FRAC_2_PI;
    let phi_pi = p.phi * std::f64::consts::FRAC_2_PI;

    let rho1 = rng.next() * rho_pi;
    let mut phi1 = rng.next() * phi_pi;
    let parity = (f64::from(rng.random_int(i32::MAX)) % 2.0) as i32;
    if parity == 1 {
        phi1 = -phi1;
    }
    let sinr = sin(rho1);
    let cosr = cos(rho1);
    let sinp = sin(phi1);
    let cosp = cos(phi1);
    let msinr = sin(m4_1 * rho1);
    let mcosr = cos(m4_1 * rho1);
    let msinp = sin(m4_2 * phi1);
    let mcosp = cos(m4_2 * phi1);
    let pr1 = an2_1 * pow(mcosr.abs(), p.n2_1) + bn3_1 * pow(msinr.abs(), p.n3_1);
    let pr2 = an2_2 * pow(mcosp.abs(), p.n2_2) + bn3_2 * pow(msinp.abs(), p.n3_2);
    let r1 = pow(pr1, n1n_1) + p.spiral * rho1;
    let r2 = pow(pr2, n1n_2);
    if p.toroidmap == 1 {
        [
            amount * cosr * (r1 + r2 * cosp),
            amount * sinr * (r1 + r2 * cosp),
            amount * r2 * sinp,
        ]
    } else {
        [
            amount * r1 * cosr * r2 * cosp,
            amount * r1 * sinr * r2 * cosp,
            amount * r2 * sinp,
        ]
    }
}

pub(super) fn cubic_3d(
    [ax, ay, az]: [f64; 3],
    [vx, vy, vz]: [f64; 3],
    xpand: f64,
    style: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let rchoice = (rng.next() * 8.0).trunc() as i32;
    let lattd = amount * 0.5;
    let fill = if xpand.abs() <= 1.0 {
        xpand * 0.5
    } else {
        sqrt(xpand) * 0.5
    };
    let smooth = if amount.abs() <= 0.5 {
        amount * 2.0
    } else {
        1.0
    };
    let smooth_style = if style.abs() <= 1.0 {
        style
    } else if style > 1.0 {
        1.0 + (style - 1.0) * 0.25
    } else {
        (style + 1.0) * 0.25 - 1.0
    };
    let exnze = 1.0 - (smooth_style * (1.0 - cos(atan2(ax, az))));
    let wynze = 1.0 - (smooth_style * (1.0 - sin(atan2(ay, az))));
    let znxy = if smooth_style > 1.0 {
        1.0 - (smooth_style * (1.0 - ((exnze + wynze) / 2.0 * smooth_style)))
    } else {
        1.0 - (smooth_style * (1.0 - ((exnze + wynze) / 2.0)))
    };
    let bx = (vx - (smooth * (1.0 - fill) * vx * exnze)) + (ax * smooth * fill * exnze);
    let by = (vy - (smooth * (1.0 - fill) * vy * wynze)) + (ay * smooth * fill * wynze);
    let bz = (vz - (smooth * (1.0 - fill) * vz * znxy)) + (az * smooth * fill * znxy);
    match rchoice {
        0 => [bx + lattd, by + lattd, bz + lattd],
        1 => [bx + lattd, by - lattd, bz + lattd],
        2 => [bx + lattd, by + lattd, bz - lattd],
        3 => [bx + lattd, by - lattd, bz - lattd],
        4 => [bx - lattd, by + lattd, bz + lattd],
        5 => [bx - lattd, by - lattd, bz + lattd],
        6 => [bx - lattd, by + lattd, bz - lattd],
        7 => [bx - lattd, by - lattd, bz - lattd],
        _ => [vx, vy, vz],
    }
}

pub(super) fn cubic_lattice_3d(
    [ax, ay, az]: [f64; 3],
    [vx, vy, vz]: [f64; 3],
    xpand: f64,
    style: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let fill = if xpand.abs() <= 1.0 {
        xpand * 0.5
    } else {
        sqrt(xpand) * 0.5
    };
    let (exnze, wynze, znxy) = if style.abs() >= 2.0 {
        let ex = cos(atan2(ax, az));
        let wy = sin(atan2(ay, az));
        (ex, wy, (ex + wy) / 2.0)
    } else {
        (1.0, 1.0, 1.0)
    };
    let lattd = amount;
    let rchoice = (rng.next() * 8.0).trunc() as i32;
    let bx = (vx + ax) * fill * exnze;
    let by = (vy + ay) * fill * wynze;
    let bz = (vz + az) * fill * znxy;
    match rchoice {
        0 => [bx + lattd, by + lattd, bz + lattd],
        1 => [bx + lattd, by - lattd, bz + lattd],
        2 => [bx + lattd, by + lattd, bz - lattd],
        3 => [bx + lattd, by - lattd, bz - lattd],
        4 => [bx - lattd, by + lattd, bz + lattd],
        5 => [bx - lattd, by - lattd, bz + lattd],
        6 => [bx - lattd, by + lattd, bz - lattd],
        7 => [bx - lattd, by - lattd, bz - lattd],
        _ => [vx, vy, vz],
    }
}

pub(super) fn cloverleaf_wf(
    [ax, ay]: [f64; 2],
    filled: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let a = atan2(ax, ay);
    let mut r = sin(2.0 * a) + 0.25 * sin(6.0 * a);
    if filled > 0.0 && filled > rng.next() {
        r *= rng.next();
    }
    [amount * (sin(a) * r), amount * (cos(a) * r)]
}

pub(super) fn whirligig([ax, ay]: [f64; 2], mode: i32, amount: f64) -> [f64; 2] {
    let csin = sin(ax);
    let ccos = cos(ax);
    let csinh = sinh(ay);
    let ccosh = cosh(ay);
    match mode {
        0 => [amount * ccos / ccosh, -amount * csin / csinh],
        1 => [-amount * ccos / ccosh, amount * csin / csinh],
        2 => [amount * ccos / ccosh, amount * csin / csinh],
        3 => [-amount * ccos / ccosh, -amount * csin / csinh],
        4 => [amount * csin / ccosh, -amount * ccos / csinh],
        5 => [-amount * csin / ccosh, amount * ccos / csinh],
        6 => [amount * csin / ccosh, amount * ccos / csinh],
        7 => [-amount * csin / ccosh, -amount * ccos / csinh],
        8 => [amount * csin / csinh, -amount * ccos / ccosh],
        9 => [-amount * csin / csinh, amount * ccos / ccosh],
        10 => [amount * csin / csinh, amount * ccos / ccosh],
        11 => [-amount * csin / csinh, -amount * ccos / ccosh],
        12 => [amount * ccos / csinh, -amount * csin / ccosh],
        13 => [-amount * ccos / csinh, amount * csin / ccosh],
        14 => [amount * ccos / csinh, amount * csin / ccosh],
        15 => [-amount * ccos / csinh, -amount * csin / ccosh],
        _ => [0.0, 0.0],
    }
}

pub(super) fn busybrad([ax, ay]: [f64; 2], p: &BusyBrad, amount: f64) -> [f64; 2] {
    let cell_cx = if p.grid_size == 0.0 {
        0.0
    } else {
        p.grid_size * (ax / p.grid_size).round_ties_even()
    };
    let cell_cy = if p.grid_size == 0.0 {
        0.0
    } else {
        p.grid_size * (ay / p.grid_size).round_ties_even()
    };
    let lx = (ax - cell_cx) - p.x_offset;
    let ly = (ay - cell_cy) + p.y_offset;
    let (mut tx, mut ty) = if p.mode == 0 {
        let rr = sqrt(lx * lx + ly * ly);
        if rr < amount {
            let a = atan2(ly, lx) + p.spin + p.twist * (amount - rr);
            let r2 = amount * rr;
            (r2 * cos(a), r2 * sin(a))
        } else {
            let r2 = if rr != 0.0 {
                amount * (1.0 + p.space / rr)
            } else {
                0.0
            };
            (r2 * lx, r2 * ly)
        }
    } else if p.mode == 1 {
        let modulus = sqrt(lx * lx + ly * ly);
        let n_d = f64::from(if p.n < 2 { 2 } else { p.n });
        let theta_check = atan2(ly, lx);
        let r_poly = amount * cos(PI / n_d)
            / cos(theta_check - TAU / n_d * (n_d * theta_check / TAU + 0.5).floor());
        if modulus < r_poly {
            let twist_eff = if r_poly > 1e-9 {
                p.twist * (r_poly - modulus) / r_poly
            } else {
                0.0
            };
            let theta = atan2(ly, lx) + p.spin + twist_eff;
            (modulus * cos(theta), modulus * sin(theta))
        } else {
            let nm = if modulus != 0.0 {
                amount * (1.0 + p.space / modulus)
            } else {
                0.0
            };
            (nm * lx, nm * ly)
        }
    } else {
        let rr = sqrt(lx * lx + ly * ly);
        let mod_val = if rr != 0.0 {
            amount * (1.0 + p.space / rr)
        } else {
            0.0
        };
        let dyn_spin = p.spin + mod_val * p.mod_spin_strength;
        let dyn_twist = p.twist + mod_val * p.mod_twist_strength;
        let n_d = f64::from(if p.n < 2 { 2 } else { p.n });
        let theta_check = atan2(ly, lx);
        let r_poly = amount * cos(PI / n_d)
            / cos(theta_check - TAU / n_d * (n_d * theta_check / TAU + 0.5).floor());
        if rr < r_poly {
            let twist_eff = if r_poly > 1e-9 {
                dyn_twist * (r_poly - rr) / r_poly
            } else {
                0.0
            };
            let theta = atan2(ly, lx) + dyn_spin + twist_eff;
            (rr * cos(theta), rr * sin(theta))
        } else {
            (mod_val * lx, mod_val * ly)
        }
    };
    if p.sensen_post_effect == 1 && p.sensen_fold != 0.0 {
        let nrx = (tx * p.sensen_fold).floor();
        if (nrx >= 0.0 && nrx % 2.0 == 1.0) || (nrx < 0.0 && nrx % 2.0 == 0.0) {
            tx = -tx;
        }
        let nry = (ty * p.sensen_fold).floor();
        if (nry >= 0.0 && nry % 2.0 == 1.0) || (nry < 0.0 && nry % 2.0 == 0.0) {
            ty = -ty;
        }
    }
    [cell_cx + tx - p.x_offset, cell_cy + ty + p.y_offset]
}

pub(super) fn cut_hexdots(
    [ax, ay]: [f64; 2],
    mode: i32,
    size: f64,
    zoom: f64,
    invert: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let (mut x, mut y) = if mode == 0 {
        (ax, ay)
    } else {
        (rng.next() - 0.5, rng.next() - 0.5)
    };
    let (ux, uy) = (x * zoom, y * zoom);
    let (sx, sy) = (1.0, 1.732);
    let (ax0, ay0) = (glsl_mod(ux, sx) * 2.0 - sx, glsl_mod(uy, sy) * 2.0 - sy);
    let (bx0, by0) = (
        glsl_mod(ux + sx * 0.5, sx) * 2.0 - sx,
        glsl_mod(uy + sy * 0.5, sy) * 2.0 - sy,
    );
    let col = 0.8 * (ax0 * ax0 + ay0 * ay0).min(bx0 * bx0 + by0 * by0);
    let mut hidden = false;
    if invert == 0 {
        if col > size {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if col <= size {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * x, amount * y], hidden)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cut_wood(
    [ax, ay]: [f64; 2],
    x0: f64,
    y0: f64,
    noise_freq: f64,
    noise_smoothing: f64,
    line_count: f64,
    line_width: f64,
    mode: i32,
    zoom: f64,
    invert: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let (mut x, mut y, cx, cy) = if mode == 0 {
        (ax, ay, 0.0, 0.0)
    } else {
        (rng.next(), rng.next(), 0.5, 0.5)
    };
    let rand2 = |sx: f64, sy: f64| -> f64 {
        glsl_fract(crate::java_log::sin(sx * 12.9898 + sy * 78.233) * 43758.5453123)
    };
    let stx = x * zoom + x0;
    let sty = y * zoom + y0;
    let (dx, dy) = (stx * noise_freq, sty * noise_freq);
    let (cux, cuy) = (
        glsl_smoothstep(0.0, 1.0, glsl_fract(dx)),
        glsl_smoothstep(0.0, 1.0, glsl_fract(dy)),
    );
    let (cix, ciy) = (dx.floor(), dy.floor());
    let bl = rand2(cix, ciy);
    let br = rand2(cix + 1.0, ciy);
    let tl = rand2(cix, ciy + 1.0);
    let tr = rand2(cix + 1.0, ciy + 1.0);
    let nv = glsl_mix(glsl_mix(bl, br, cux), glsl_mix(tl, tr, cux), cuy);
    let angle = crate::java_half_power::java_pow(nv, noise_smoothing);
    let ca = crate::java_log::cos(angle);
    let sa = crate::java_log::sin(angle);
    // Matches js.glsl: rotate(angle) = mat2(c, -s, s, c) -> a00=c, a10=-s, a01=s, a11=c
    // vec2.times(mat2): (a00*vx + a10*vy, vx*a01 + vy*a11)
    let (vx, vy) = (stx - 0.5, sty - 0.5);
    let ty = (vx * sa + vy * ca) + 0.5;
    let cy_line = glsl_fract(ty * line_count);
    let sm = 0.04;
    let line_val = glsl_smoothstep(0.5 - line_width, 0.5 - line_width + sm, cy_line)
        - glsl_smoothstep(0.5 + line_width - sm, 0.5 + line_width, cy_line);
    let color = glsl_mix(0.0, 1.0, line_val);
    let mut hidden = false;
    if invert == 0 {
        if color > 0.0 {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if color <= 0.0 {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * (x - cx), amount * (y - cy)], hidden)
}

pub(super) fn cut_tileillusion(
    [ax, ay]: [f64; 2],
    time: f64,
    mode: i32,
    zoom: f64,
    invert: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let f = |v: f64| v + 0.1 * sin(1.6 * v);
    let solve = |mut x0: f64, mut x1: f64, y: f64| {
        let mut y0 = f(x0);
        let mut y1 = f(x1);
        if y1 < y0 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }
        let mut xn = 0.0;
        for _ in 0..20 {
            xn = x0 + (x1 - x0) / (y1 - y0) * (y - y0);
            let yn = f(xn);
            if yn > y {
                x1 = xn;
                y1 = yn;
            } else {
                x0 = xn;
                y0 = yn;
            }
        }
        xn
    };
    let (mut x, mut y) = if mode == 0 {
        (ax, ay)
    } else {
        (rng.next() - 0.5, rng.next() - 0.5)
    };
    let mut uvx = x * zoom;
    let mut uvy = y * zoom;
    let y0 = solve(uvy - 3.0, uvy, f(uvy).floor());
    let y1 = solve(uvy, uvy + 3.0, f(uvy).floor() + 1.0);
    uvy = f(uvy);
    uvx /= y1 - y0;
    let s = glsl_mod(uvy.floor(), 2.0);
    let mut color = 0.0;
    if glsl_fract(uvy) > 0.05 {
        uvx += time * java_signum(s - 0.5);
        color = glsl_mod(uvx.floor() + uvy.floor(), 2.0);
    }
    let mut hidden = false;
    if invert == 0 {
        if color == 0.0 {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if color > 0.0 {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * x, amount * y], hidden)
}

pub(super) fn linear_t([ax, ay]: [f64; 2], pow_x: f64, pow_y: f64, amount: f64) -> [f64; 2] {
    let sgn = |v: f64| if v > 0.0 { 1.0 } else { -1.0 };
    [
        sgn(ax) * pow(ax.abs(), pow_x) * amount,
        sgn(ay) * pow(ay.abs(), pow_y) * amount,
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cut_2ewangtile(
    [ax, ay]: [f64; 2],
    x0: f64,
    y0: f64,
    mode: i32,
    zoom: f64,
    invert: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let k = 0.1;
    let k2 = (1.0 - k) / 2.0;
    let k3 = 2.0_f64.sqrt() * 0.5 - k2;
    let len2 = |ux: f64, uy: f64| sqrt(ux * ux + uy * uy);
    let step = |edge: f64, x: f64| if x < edge { 0.0 } else { 1.0 };
    let tile0 = |ux: f64, uy: f64| {
        let v = len2(ux, uy) - k3;
        let w = k2 - len2(ux.abs() - 0.5, uy - 0.5);
        glsl_mix(v, w, step(ux.abs(), uy))
    };
    let tile1 = |ux: f64, uy: f64| (len2(ux - 0.5, uy - 0.5) - 0.5).abs() - k * 0.5;
    let tile2 = |ux: f64| ux.abs() - k * 0.5;
    let tile3 = |ux: f64, uy: f64| (-ux - k * 0.5).max(k2 - len2(ux - 0.5, uy.abs() - 0.5));
    let tile4 = |ux: f64, uy: f64| k2 - len2(ux.abs() - 0.5, uy.abs() - 0.5);
    let hash = |px: f64, py: f64| {
        let mut p3x = glsl_fract(px * 0.1031);
        let mut p3y = glsl_fract(py * 0.1031);
        let mut p3z = glsl_fract(px * 0.1031);
        let d = p3x * (p3y + 19.19) + p3y * (p3z + 19.19) + p3z * (p3x + 19.19);
        p3x += d;
        p3y += d;
        p3z += d;
        glsl_fract((p3x + p3y) * p3z)
    };
    let (mut x, mut y, cx, cy) = if mode == 0 {
        (ax, ay, 0.0, 0.0)
    } else {
        (rng.next(), rng.next(), 0.5, 0.5)
    };
    let uvx = x * zoom + x0 + 0.5;
    let uvy = y * zoom + y0 + 0.5;
    let idx = uvx.floor();
    let idy = uvy.floor();
    let mut b = 0i32;
    if hash(idx, idy) >= 0.5 {
        b += 1;
    }
    if hash(-idx, -idy) >= 0.5 {
        b += 8;
    }
    if hash(idx, idy - 1.0) >= 0.5 {
        b += 4;
    }
    if hash(-(idx + 1.0), -idy) >= 0.5 {
        b += 2;
    }
    let fx = glsl_fract(uvx) - 0.5;
    let fy = glsl_fract(uvy) - 0.5;
    let v = match b {
        0 => 1.414,
        1 => tile0(fx, fy).max(0.15 - len2(fx, fy)),
        2 => tile0(fy, fx),
        3 => tile1(fx, fy),
        4 => tile0(fx, -fy),
        5 => tile2(fx),
        6 => tile1(fx, -fy),
        7 => tile3(fx, fy),
        8 => tile0(fy, -fx),
        9 => tile1(-fx, fy),
        10 => tile2(fy),
        11 => tile3(fy, fx),
        12 => tile1(-fx, -fy),
        13 => tile3(-fx, fy),
        14 => tile3(-fy, fx),
        15 => tile4(fx, fy),
        _ => 1.414,
    };
    let col = sqrt(glsl_mix(
        1.0,
        0.0,
        glsl_smoothstep(0.0, 2.0 / 2000.0, v.min((v - 0.1).abs() - 0.1) / zoom),
    ));
    let mut hidden = false;
    if invert == 0 {
        if col > 0.30 {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if col <= 0.30 {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * (x - cx), amount * (y - cy)], hidden)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cut_alientext(
    [ax, ay]: [f64; 2],
    x0: f64,
    y0: f64,
    mode: i32,
    max_subdivisions: i32,
    zoom: f64,
    invert: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 2], bool) {
    let rand2d = |nx: f64, ny: f64| {
        glsl_fract(crate::java_log::sin(nx * 129.9898 + ny * 4.1414) * 2398.5453)
    };
    let (mut x, mut y, cx, cy) = if mode == 0 {
        (ax, ay, 0.0, 0.0)
    } else {
        (rng.next(), rng.next(), 0.5, 0.5)
    };
    let uvx = x * zoom + x0;
    let uvy = (y * zoom + y0) - y0;
    let mut dims = 2.0;
    for _ in 0..=max_subdivisions {
        let ijx = (uvx * dims).floor() / dims;
        let ijy = (uvy * dims).floor() / dims;
        dims *= 2.0;
        if rand2d(ijx + 454.4543, ijy + 454.4543) > 0.3 {
            break;
        }
    }
    let size = 1.0 / dims;
    let gpx = ((uvx / size) * 7.0).floor();
    let gpy = ((uvy / size) * 7.0).floor();
    let rpx = (glsl_fract(uvx / size) * 7.0).floor();
    let rpy = (glsl_fract(uvy / size) * 7.0).floor();
    let oddx = glsl_fract(rpx * 0.5) * 2.0;
    let oddy = glsl_fract(rpy * 0.5) * 2.0;
    let rnd = rand2d(gpx, gpy);
    let step_val = if rnd < 0.5 { 0.0 } else { 1.0 };
    let mut col = oddx.max(oddy) * step_val + oddx.min(oddy);
    col *= rpx * (6.0 - rpx);
    col *= rpy * (6.0 - rpy);
    col = col.clamp(0.0, 1.0);
    let mut hidden = false;
    if invert == 0 {
        if col > 0.0 {
            x = 0.0;
            y = 0.0;
            hidden = true;
        }
    } else if col <= 0.0 {
        x = 0.0;
        y = 0.0;
        hidden = true;
    }
    ([amount * (x - cx), amount * (y - cy)], hidden)
}

pub(super) fn truchet_hex_crop(
    [ax, ay]: [f64; 2],
    wd: f64,
    mode: i32,
    inv: i32,
    seed: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    const M_SQRT3_2: f64 = 0.8660254037844386;
    const M_SQRT3: f64 = 1.7320508075688772;
    const INV_SQRT3: f64 = 0.5773502691896257;
    let x = INV_SQRT3 * ax - ay / 3.0;
    let z = 2.0 * ay / 3.0;
    let y = -x - z;
    let mut rx = x.round_ties_even();
    let ry = y.round_ties_even();
    let mut rz = z.round_ties_even();
    let x_diff = (rx - x).abs();
    let y_diff = (ry - y).abs();
    let z_diff = (rz - z).abs();
    if x_diff > y_diff && x_diff > z_diff {
        rx = -ry - rz;
    } else if y_diff > z_diff {
        let _ = -rx - rz;
    } else {
        rz = -rx - ry;
    }
    let fx_h = M_SQRT3 * rx + M_SQRT3_2 * rz;
    let fy_h = 1.5 * rz;
    let mut fx = ax - fx_h;
    let mut fy = ay - fy_h;
    let mut add = 0.0;
    if seed == 1 && rx % 2.0 == 0.0 && rz % 2.0 == 0.0 {
        add = PI / 3.0;
    }
    if seed >= 2 {
        let mut hash_f = sin(fx_h * 12.9898 + fy_h * 78.233 + f64::from(seed)) * 43758.5453;
        hash_f -= hash_f.floor();
        if hash_f < 0.5 {
            add = PI / 3.0;
        }
    }
    let angle = atan2(fy, fx) + PI / 6.0 - add;
    let coef = 1.5 / PI;
    let angle2 = (angle * coef).floor() / coef + PI / 6.0 + add;
    let x0 = cos(angle2);
    let y0 = sin(angle2);
    let dist = sqrt((fx - x0) * (fx - x0) + (fy - y0) * (fy - y0));
    let d1 = 0.5 + wd;
    let d2 = 0.5 - wd;
    let hit = if inv == 1 {
        dist > d1 || dist < d2
    } else {
        dist < d1 && dist > d2
    };
    if hit {
        if f64::from(mode) < 0.5 {
            fx = 0.0;
            fy = 0.0;
        } else if f64::from(mode) < 1.5 {
            fx = x0;
            fy = y0;
        } else {
            let rangle = atan2(fy - y0, fx - x0);
            let d = if rng.next() < 0.5 { d1 } else { d2 };
            fx = x0 + cos(rangle) * d;
            fy = y0 + sin(rangle) * d;
        }
    }
    [(fx + fx_h) * amount, (fy + fy_h) * amount]
}

pub(super) fn truchet2([ax, ay]: [f64; 2], p: Truchet2, amount: f64) -> [f64; 2] {
    const SMALL_EPSILON: f64 = 1.0e-300;
    let xp = ((ax / p.scale - (ax / p.scale).floor()) - 0.5).abs() * 2.0;
    let width = (p.width1 * (1.0 - xp) + xp * p.width2).min(1.0);
    if width <= 0.0 {
        return [ax * amount, ay * amount];
    }
    let xp2 = p.exponent1 * (1.0 - xp) + xp * p.exponent2;
    let n = xp2.min(2.0);
    if n <= 0.0 {
        return [ax * amount, ay * amount];
    }
    let onen = 1.0 / xp2;
    let seed = p.seed.abs();
    let seed2 = sqrt(seed + seed / 2.0 + SMALL_EPSILON) / (seed * 0.5 + SMALL_EPSILON) * 0.25;
    let rx = ax - ax.round_ties_even();
    let x = if rx < 0.0 { 1.0 + rx } else { rx };
    let ry = ay - ay.round_ties_even();
    let y = if ry < 0.0 { 1.0 + ry } else { ry };
    let tiletype = if seed == 0.0 {
        0.0
    } else if seed == 1.0 {
        1.0
    } else {
        let xr = ax.round_ties_even() * seed2;
        let yr = ay.round_ties_even() * seed2;
        let niter = xr + yr + xr * yr;
        let randint = (((niter + seed) * seed2 / 2.0) * 32747.0 + 12345.0) % 65535.0;
        randint % 2.0
    };
    let (r0, r1) = if tiletype < 1.0 {
        (
            pow(pow(x.abs(), n) + pow(y.abs(), n), onen),
            pow(pow((x - 1.0).abs(), n) + pow((y - 1.0).abs(), n), onen),
        )
    } else {
        (
            pow(pow((x - 1.0).abs(), n) + pow(y.abs(), n), onen),
            pow(pow(x.abs(), n) + pow((y - 1.0).abs(), n), onen),
        )
    };
    let rmax = 0.5 * (pow(2.0, onen) - 1.0) * width;
    let r00 = (r0 - 0.5).abs() / rmax;
    let r11 = (r1 - 0.5).abs() / rmax;
    if p.inverse == 0 {
        if r00 < 1.0 || r11 < 1.0 {
            [(x + ax.floor()) * amount, (y + ay.floor()) * amount]
        } else {
            [100.0, 100.0]
        }
    } else if r00 > 1.0 && r11 > 1.0 {
        [(x + ax.floor()) * amount, (y + ay.floor()) * amount]
    } else {
        [10000.0, 10000.0]
    }
}
