// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 variation functions (LGPL-2.1-or-later); see NOTICE.md.
use super::variation_kernels::{complex_radius, pow_signed, JavaComplex as Complex};
use super::Marsaglia;
use crate::scene::{
    AttractorFlow, CircleLinear, CombiMirror, CropTriangle, GDOffs, MinkQM, Oscilloscope,
    Oscilloscope2, PostBulbTorusCrop, Projective, QOde, SuperShape, YZVar,
};
use std::f64::consts::{FRAC_1_PI, FRAC_2_PI, FRAC_PI_2, FRAC_PI_4, PI, TAU};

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
fn asin(x: f64) -> f64 {
    crate::fast_ejulia::asin(x)
}

#[inline]
fn acos(x: f64) -> f64 {
    crate::fast_ejulia::acos(x)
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
fn sqrt_safe(x: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        sqrt(x)
    }
}

#[inline]
fn java_acosh(x: f64) -> f64 {
    log(sqrt(x * x - 1.0) + x)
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
fn select_wave(mode: i32, value: f64) -> f64 {
    match mode {
        1 => java_signum(sin(value)),
        2 => asin(sin(value)) * (2.0 / PI),
        3 => 2.0 * (value / TAU - (0.5 + value / TAU).floor()),
        _ => sin(value),
    }
}

#[inline]
fn select_cos_wave(mode: i32, value: f64) -> f64 {
    select_wave(mode, value + FRAC_PI_2)
}

pub(super) fn attractor_flow(
    [x, y, z]: [f64; 3],
    p: &AttractorFlow,
    amount: f64,
    preserve_z: bool,
) -> [f64; 3] {
    let (new_x, new_y) = match p.attractor_mode {
        1 => (
            select_wave(p.wave_mode, p.y_scale * y) - select_cos_wave(p.wave_mode, p.x_scale * x),
            select_wave(
                p.wave_mode,
                p.x_amplitude * if p.z_mode == 1 { z } else { x },
            ) - select_cos_wave(p.wave_mode, p.y_amplitude * y),
        ),
        2 => (
            p.y_amplitude * select_wave(p.wave_mode, p.y_scale * x)
                - select_wave(p.wave_mode, p.x_scale * y),
            p.x_amplitude
                * select_cos_wave(p.wave_mode, p.y_scale * if p.z_mode == 1 { z } else { x })
                + select_cos_wave(p.wave_mode, p.x_scale * y),
        ),
        3 => {
            let g_x = p.x_amplitude * x + (2.0 * (1.0 - p.x_amplitude) * x * x) / (1.0 + x * x);
            (-x + g_x, (p.y_scale * y) + g_x)
        }
        _ => (
            select_wave(p.wave_mode, p.y_scale * y * p.freq_y + p.phase_y)
                + p.x_amplitude
                    * select_cos_wave(p.wave_mode, p.y_scale * x * p.freq_x + p.phase_x),
            select_wave(
                p.wave_mode,
                p.x_scale * if p.z_mode == 1 { z } else { x } * p.freq_x + p.phase_x,
            ) + p.y_amplitude * select_cos_wave(p.wave_mode, p.x_scale * y * p.freq_y + p.phase_y),
        ),
    };
    let dz = if preserve_z {
        if p.z_mode == 1 {
            let new_z = select_wave(p.wave_mode, p.z_scale * x)
                + p.z_amplitude * select_cos_wave(p.wave_mode, p.z_scale * z);
            (new_z - z) * amount
        } else {
            let new_z = select_wave(p.wave_mode, p.x_scale * z)
                + p.x_amplitude * select_cos_wave(p.wave_mode, p.y_amplitude * z);
            new_z * amount
        }
    } else {
        0.0
    };
    [(new_x - x) * amount, (new_y - y) * amount, dz]
}

pub(super) fn ho([u, v, w]: [f64; 3], xpow: f64, ypow: f64, zpow: f64, amount: f64) -> [f64; 3] {
    let at_omega_x = atan2(v * v, w * w);
    let at_omega_y = atan2(u * u, w * w);
    let sv = sin(v);
    let cv = cos(v);
    let su = sin(u);
    let cu = cos(u);
    let x = pow(cu * cv, xpow) + ((cu * cv) * xpow) + (0.25 * at_omega_x);
    let y = pow(su * cv, ypow) + ((su * cv) * ypow) + (0.25 * at_omega_y);
    let z = pow(sv, zpow) + sv * zpow;
    [amount * x, amount * y, amount * z]
}

pub(super) fn xheart([ax, ay]: [f64; 2], angle: f64, ratio: f64, amount: f64) -> [f64; 2] {
    let ang = FRAC_PI_4 + (0.5 * FRAC_PI_4 * angle);
    let sina = sin(ang);
    let cosa = cos(ang);
    let rat = 6.0 + 2.0 * ratio;
    let mut r2_4 = ax * ax + ay * ay + 4.0;
    if r2_4 == 0.0 {
        r2_4 = 1.0;
    }
    let bx = 4.0 / r2_4;
    let by = rat / r2_4;
    let x = cosa * (bx * ax) - sina * (by * ay);
    let y = sina * (bx * ax) + cosa * (by * ay);
    if x > 0.0 {
        [amount * x, amount * y]
    } else {
        [amount * x, -amount * y]
    }
}

pub(super) fn stripes([ax, ay]: [f64; 2], space: f64, warp: f64, amount: f64) -> [f64; 2] {
    let roundx = (ax + 0.5).floor();
    let offsetx = ax - roundx;
    [
        amount * (offsetx * (1.0 - space) + roundx),
        amount * (ay + offsetx * offsetx * warp),
    ]
}

pub(super) fn roundspher3d([ax, ay, az]: [f64; 3], var_z: f64, amount: f64) -> ([f64; 2], f64) {
    let f = sqrt(ax * ax + ay * ay);
    let temp_tz = if az == 0.0 { cos(f) } else { az };
    let temp_pz = if var_z == 0.0 { cos(f) } else { var_z };
    let d = ax * ax + ay * ay + temp_tz * temp_tz;
    let e = 1.0 / d + FRAC_2_PI * FRAC_2_PI;
    (
        [
            amount * (amount / d * ax / e),
            amount * (amount / d * ay / e),
        ],
        temp_pz + amount * (amount / d * temp_tz / e),
    )
}

pub(super) fn oscilloscope([ax, ay]: [f64; 2], p: Oscilloscope, amount: f64) -> [f64; 2] {
    let tpf = 2.0 * PI * p.frequency;
    let t = if p.damping.abs() <= EPSILON {
        p.amplitude * cos(tpf * ax) + p.separation
    } else {
        p.amplitude * exp(-ax.abs() * p.damping) * cos(tpf * ax) + p.separation
    };
    if ay.abs() <= t {
        [amount * ax, -amount * ay]
    } else {
        [amount * ax, amount * ay]
    }
}

pub(super) fn oscilloscope2([ax, ay]: [f64; 2], p: Oscilloscope2, amount: f64) -> [f64; 2] {
    let tpf = 2.0 * PI * p.frequencyx;
    let tpf2 = 2.0 * PI * p.frequencyy;
    let pt = p.perturbation * sin(tpf2 * ay);
    let t = if p.damping.abs() <= EPSILON {
        p.amplitude * cos(tpf * ax + pt) + p.separation
    } else {
        p.amplitude * exp(-ax.abs() * p.damping) * cos(tpf * ax + pt) + p.separation
    };
    if ay.abs() <= t {
        [-amount * ax, -amount * ay]
    } else {
        [amount * ax, amount * ay]
    }
}

pub(super) fn post_bulbtorus_crop(
    [vx, vy, vz]: [f64; 3],
    cur_color: f64,
    p: &PostBulbTorusCrop,
    amount: f64,
) -> ([f64; 3], f64) {
    let mut x = vx * p.scalex;
    let mut y = vy * p.scaley;
    let mut z = vz * p.scalez;
    let (x1, y1, z1) = (x, y, z);
    let (mut ox, mut oy, mut oz) = (vx, vy, vz);
    let mut color = cur_color;
    for _ in 0..p.iterations {
        let rh = (x * x + y * y).sqrt();
        let phi = crate::java_log::atan2(y, x);
        let phipow = phi * p.power1;
        let theta = crate::java_log::atan2(rh, z);
        let px = x - crate::java_log::cos(phi) * 1.5;
        let py = y - crate::java_log::sin(phi) * 1.5;
        let rhrad = (px * px + py * py + z * z).sqrt();
        let rh1 = crate::java_half_power::java_pow(rhrad, p.power2);
        let rh2 = crate::java_half_power::java_pow(rhrad, p.power1);
        let thetapow = theta * p.power2;
        let sintheta = crate::java_log::sin(thetapow) * rh2;
        x = sintheta * crate::java_log::cos(phipow) + x1;
        y = sintheta * crate::java_log::sin(phipow) + y1;
        z = crate::java_log::cos(thetapow) * rh1 + z1;
        let r = (x * x + y * y + z * z).sqrt();
        if r < p.bailout {
            ox *= amount;
            oy *= amount;
            oz *= amount;
            color = crate::java_log::sin(r) * p.pcolor;
        } else {
            ox = 0.0;
            oy = 0.0;
            oz = 0.0;
        }
    }
    ([ox, oy, oz], color)
}

pub(super) fn mink_qm([ax, ay]: [f64; 2], p: &MinkQM, amount: f64) -> [f64; 2] {
    let minkowski = |x: f64| {
        let mut pp = 0.0;
        let mut q = p.a;
        let mut r = pp + p.b;
        let mut s = p.c;
        let mut d = p.dd;
        let mut y = pp;
        for _ in 0..p.f {
            d *= p.e;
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
    let mut mnk_x = ax;
    let mut is = false;
    if mnk_x < 0.0 {
        mnk_x = -mnk_x;
        is = true;
    }
    if mnk_x > 0.0 && mnk_x < 1.0 {
        mnk_x = minkowski(mnk_x);
    }
    if is {
        mnk_x = -mnk_x;
    }
    let mut mnk_y = ay;
    let mut is = false;
    if mnk_y < 0.0 {
        mnk_y = -mnk_y;
        is = true;
    }
    if mnk_y > 0.0 && mnk_y < 1.0 {
        mnk_y = minkowski(mnk_y);
    }
    if is {
        mnk_y = -mnk_y;
    }
    [amount * mnk_x, amount * mnk_y]
}

pub(super) fn invpolar([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let ny = 1.0 + ay;
    [amount * ny * sin(ax * PI), amount * ny * cos(ax * PI)]
}

pub(super) fn crop_triangle([ax, ay]: [f64; 2], p: &CropTriangle, amount: f64) -> ([f64; 2], bool) {
    let area = |x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64| {
        ((x1 * (y2 - y3) + x2 * (y3 - y1) + x3 * (y1 - y2)) / 2.0).abs()
    };
    let a = area(p.x1, p.y1, p.x2, p.y2, p.x3, p.y3);
    let a1 = area(ax, ay, p.x2, p.y2, p.x3, p.y3);
    let a2 = area(p.x1, p.y1, ax, ay, p.x3, p.y3);
    let a3 = area(p.x1, p.y1, p.x2, p.y2, ax, ay);
    let hidden = a != a1 + a2 + a3;
    ([amount * ax, amount * ay], hidden)
}

pub(super) fn crop_vesica(
    [ax, ay]: [f64; 2],
    width: f64,
    height: f64,
    invert: i32,
    amount: f64,
) -> ([f64; 2], bool) {
    let px = ax.abs();
    let py = ay.abs();
    let r = 1.0 + height;
    let d_param = 0.8 + width;
    let b = (r * r - d_param * d_param).sqrt();
    let d = if (py - b) * d_param > px * b {
        let dy = py - b;
        sqrt(px * px + dy * dy)
    } else {
        let dx = px + d_param;
        sqrt(dx * dx + py * py) - r
    };
    let mut x = ax;
    let mut y = ay;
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

pub(super) fn circle_linear([ax, ay]: [f64; 2], p: &CircleLinear, amount: f64) -> [f64; 2] {
    const AM: f64 = 1.0 / 2147483647.0;
    let noise2 = |x: i32, y: i32| -> f64 {
        let mut n = x.wrapping_add(y.wrapping_mul(57));
        n = (n << 13) ^ n;
        let t = n
            .wrapping_mul(n.wrapping_mul(n).wrapping_mul(15731).wrapping_add(789221))
            .wrapping_add(1376312589)
            & 0x7fff_ffff;
        f64::from(t) * AM
    };
    let m = (0.5 * ax / p.sc).floor() as i32;
    let n = (0.5 * ay / p.sc).floor() as i32;
    let mut x = ax - f64::from(m.wrapping_mul(2).wrapping_add(1)) * p.sc;
    let mut y = ay - f64::from(n.wrapping_mul(2).wrapping_add(1)) * p.sc;
    let u = sqrt(x * x + y * y);
    let v = (0.3 + 0.7 * noise2(m.wrapping_add(10), n.wrapping_add(3))) * p.sc;
    let z1 = noise2(m.wrapping_add(p.seed), n);
    if z1 < p.dens1 && u < v {
        let use_k = if p.reverse > 0.0 {
            z1 < p.dens1 * p.dens2
        } else {
            z1 > p.dens1 * p.dens2
        };
        if use_k {
            x *= p.k;
            y *= p.k;
        } else {
            let z = v / u * (1.0 - p.k) + p.k;
            x *= z;
            y *= z;
        }
    }
    [
        amount * (x + f64::from(m.wrapping_mul(2).wrapping_add(1)) * p.sc),
        amount * (y + f64::from(n.wrapping_mul(2).wrapping_add(1)) * p.sc),
    ]
}

pub(super) fn y_or_z([ax, ay]: [f64; 2], p: &YZVar, is_z: bool, amount: f64) -> [f64; 2] {
    let hypergon_d = sqrt(1.0 + p.hypergon_r * p.hypergon_r);
    let hypergon_n = f64::from(p.hypergon_n);
    let lituus_a = -p.lituus_a;
    let star_n = f64::from(p.star_n);
    let star_slope = tan(p.star_slope);
    let super_m = p.super_m / 4.0;
    let super_n1 = -1.0 / (p.super_n1 + SMALL_EPSILON);

    let a = atan2(ay, ax);
    let mut total = 0.0;
    if p.hypergon != 0.0 {
        let temp1 = (a.abs() % (TAU / hypergon_n)) - PI / hypergon_n;
        let t = tan(temp1);
        let temp2 = t * t + 1.0;
        if temp2 >= hypergon_d * hypergon_d {
            total += p.hypergon;
        } else {
            total +=
                p.hypergon * (hypergon_d - sqrt(hypergon_d * hypergon_d - temp2)) / sqrt(temp2);
        }
    }
    if p.star != 0.0 {
        let temp1 = tan(((a.abs() % (TAU / star_n)) - PI / star_n).abs());
        total += p.star
            * sqrt(
                (star_slope * star_slope) * (1.0 + temp1 * temp1)
                    / ((temp1 + star_slope) * (temp1 + star_slope)),
            );
    }
    if p.lituus != 0.0 {
        total += p.lituus * pow(a / PI + 1.0, lituus_a);
    }
    if p.super_v != 0.0 {
        let ang = a * super_m;
        let s = sin(ang);
        let c = cos(ang);
        total += p.super_v
            * pow(
                pow(c.abs(), p.super_n2) + pow(s.abs(), p.super_n3),
                super_n1,
            );
    }
    let r = if is_z {
        amount * (sqrt(ax * ax + ay * ay) + total)
    } else {
        amount * (total * total) / sqrt(ax * ax + ay * ay)
    };
    [r * cos(a), r * sin(a)]
}

pub(super) fn svf([ax, ay]: [f64; 2], n: f64, amount: f64) -> [f64; 3] {
    let cn = cos(n * ay);
    let sx = sin(ax);
    let cx = cos(ax);
    let sy = sin(ay);
    let cy = cos(ay);
    [
        amount * (cy * (cn * cx)),
        amount * (cy * (cn * sx)),
        amount * (sy * cn),
    ]
}

pub(super) fn gdoffs([ax, ay]: [f64; 2], p: &GDOffs, amount: f64) -> [f64; 2] {
    let gdodx = p.delta_x * 0.1;
    let gdody = p.delta_y * 0.1;
    let gdoax = if p.area_x.abs() < 0.1 {
        0.1
    } else {
        p.area_x.abs()
    } * 2.0;
    let gdoay = if p.area_y.abs() < 0.1 {
        0.1
    } else {
        p.area_y.abs()
    } * 2.0;
    let gdob = f64::from(p.gamma) * 2.0 / gdoax.max(gdoay);
    let fclp = |a: f64| {
        if a < 0.0 {
            -(a.abs() % 1.0)
        } else {
            a.abs() % 1.0
        }
    };
    let fosc = |pv: f64, a: f64| fclp((-cos(pv * a * TAU) + 1.0) / 2.0);
    let flip = |a: f64, b: f64, c: f64| c * (b - a) + a;
    let osc_x = fosc(gdodx, 1.0);
    let osc_y = fosc(gdody, 1.0);
    let in_x = ax + p.center_x;
    let in_y = ay + p.center_y;
    let out_x = flip(
        flip(in_x, fosc(in_x, 4.0), osc_x),
        fosc(fclp(gdob * in_x), 4.0),
        osc_x,
    );
    let out_y = if p.square != 0 {
        flip(
            flip(in_y, fosc(in_y, 4.0), osc_x),
            fosc(fclp(gdob * in_y), 4.0),
            osc_x,
        )
    } else {
        flip(
            flip(in_y, fosc(in_y, 4.0), osc_y),
            fosc(fclp(gdob * in_y), 4.0),
            osc_y,
        )
    };
    [amount * out_x, amount * out_y]
}

pub(super) fn dc_bubble(
    [ax, ay]: [f64; 2],
    [vx, vy]: [f64; 2],
    centerx: f64,
    centery: f64,
    scale: f64,
    invert: i32,
    amount: f64,
) -> ([f64; 3], f64) {
    let bdcs = 1.0 / if scale == 0.0 { 10.0e-6 } else { scale };
    let r = (ax * ax + ay * ay) / 4.0 + 1.0;
    let t = amount / r;
    let dx = t * ax;
    let dy = t * ay;
    let dz = amount * (2.0 / if invert == 1 { t } else { r } - 1.0);
    let nx = vx + dx;
    let ny = vy + dy;
    let color =
        (bdcs * ((nx + centerx) * (nx + centerx) + (ny + centery) * (ny + centery))).abs() % 1.0;
    ([dx, dy, dz], color)
}

pub(super) fn epush(
    [ax, ay]: [f64; 2],
    push: f64,
    dist: f64,
    rotate: f64,
    amount: f64,
) -> [f64; 2] {
    let tmp = ay * ay + ax * ax + 1.0;
    let tmp2 = 2.0 * ax;
    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
    if xmax < 1.0 {
        xmax = 1.0;
    }
    let mut mu = java_acosh(xmax);
    let t = (ax / xmax).clamp(-1.0, 1.0);
    let mut nu = acos(t);
    if ay < 0.0 {
        nu *= -1.0;
    }
    nu += rotate;
    mu *= dist;
    mu += push;
    [amount * cosh(mu) * cos(nu), amount * sinh(mu) * sin(nu)]
}

pub(super) fn emod([ax, ay]: [f64; 2], radius: f64, distance: f64, amount: f64) -> [f64; 2] {
    let tmp = ay * ay + ax * ax + 1.0;
    let tmp2 = 2.0 * ax;
    let mut xmax = (sqrt_safe(tmp + tmp2) + sqrt_safe(tmp - tmp2)) * 0.5;
    if xmax < 1.0 {
        xmax = 1.0;
    }
    let mut mu = java_acosh(xmax);
    let t = (ax / xmax).clamp(-1.0, 1.0);
    let mut nu = acos(t);
    if ay < 0.0 {
        nu *= -1.0;
    }
    if mu < radius && -mu < radius {
        if nu > 0.0 {
            mu = ((mu + radius + distance * radius) % (2.0 * radius)) - radius;
        } else {
            mu = ((mu - radius - distance * radius) % (2.0 * radius)) + radius;
        }
    }
    [amount * cosh(mu) * cos(nu), amount * sinh(mu) * sin(nu)]
}

pub(super) fn inflate_z6([ax, ay]: [f64; 2], amount: f64) -> f64 {
    let ang = atan2(ay, ax);
    let adf = ay - ax;
    let kik = ang * sin(adf);
    amount * (1.5 - acos(sin(ang) * kik * 0.5))
}

pub(super) fn barycentroid([ax, ay]: [f64; 2], [a, b, c, d]: [f64; 4], amount: f64) -> [f64; 2] {
    let dot00 = a * a + b * b;
    let dot01 = a * c + b * d;
    let dot02 = a * ax + b * ay;
    let dot11 = c * c + d * d;
    let dot12 = c * ax + d * ay;
    let inv_denom = 1.0 / (dot00 * dot11 - dot01 * dot01);
    let u = (dot11 * dot02 - dot01 * dot12) * inv_denom;
    let v = (dot00 * dot12 - dot01 * dot02) * inv_denom;
    let sgn = |val: f64| {
        if val < 0.0 {
            -1.0
        } else if val > 0.0 {
            1.0
        } else {
            0.0
        }
    };
    let um = sqrt(u * u + ax * ax) * sgn(u);
    let vm = sqrt(v * v + ay * ay) * sgn(v);
    [amount * um, amount * vm]
}

pub(super) fn heart_wf(
    [ax, ay]: [f64; 2],
    scale_x: f64,
    shift_t: f64,
    scale_r_left: f64,
    scale_r_right: f64,
    amount: f64,
) -> [f64; 2] {
    const T_MAX: f64 = 60.0;
    let a = atan2(ax, ay);
    let r = sqrt(ax * ax + ay * ay);
    let (nx, t) = if a < 0.0 {
        let mut t = -a / PI * T_MAX * scale_r_left - shift_t;
        if t > T_MAX {
            t = T_MAX;
        }
        (
            -0.001 * (-t * t + 40.0 * t + 1200.0) * sin(PI * t / 180.0) * r,
            t,
        )
    } else {
        let mut t = a / PI * T_MAX * scale_r_right - shift_t;
        if t > T_MAX {
            t = T_MAX;
        }
        (
            0.001 * (-t * t + 40.0 * t + 1200.0) * sin(PI * t / 180.0) * r,
            t,
        )
    };
    let ny = -0.001 * (-t * t + 40.0 * t + 400.0) * cos(PI * t / 180.0) * r;
    [amount * (nx * scale_x), amount * ny]
}

pub(super) fn tancos([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let d1 = SMALL_EPSILON + ax * ax + ay * ay;
    let d2 = amount / d1;
    [
        d2 * (crate::dragon_tanh::tanh(d1) * (2.0 * ax)),
        d2 * (cos(d1) * (2.0 * ay)),
    ]
}

pub(super) fn squirrel([ax, ay]: [f64; 2], a: f64, b: f64, amount: f64) -> [f64; 2] {
    let u = (a + EPSILON) * (ax * ax) + (b + EPSILON) * (ay * ay);
    [
        cos(sqrt(u)) * tan(ax) * amount,
        sin(sqrt(u)) * tan(ay) * amount,
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pow_block(
    [ax, ay]: [f64; 2],
    numerator: f64,
    denominator: f64,
    root: f64,
    correctn: f64,
    correctd: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let mut power = denominator * correctn * 1.0 / (correctd.abs() + SMALL_EPSILON);
    if power.abs() <= SMALL_EPSILON {
        power = SMALL_EPSILON;
    }
    power = (numerator * 0.5) / power;
    let mut deneps = denominator;
    if deneps.abs() <= SMALL_EPSILON {
        deneps = SMALL_EPSILON;
    }
    deneps = 1.0 / deneps;
    let theta = atan2(ay, ax);
    let r2 = pow(ax * ax + ay * ay, power) * amount;
    let ran =
        (theta * deneps + (root * TAU * (rng.next() * denominator).floor() * deneps)) * numerator;
    [r2 * cos(ran), r2 * sin(ran)]
}

pub(super) fn wedge_julia(
    [ax, ay]: [f64; 2],
    power: f64,
    dist: f64,
    count: f64,
    angle: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let cf = 1.0 - angle * count * FRAC_1_PI * 0.5;
    let r_n = power.abs();
    let cn = dist / power / 2.0;
    let r = amount * pow(ax * ax + ay * ay, cn);
    let t_rnd = (r_n * rng.next()) as i32;
    let a = (atan2(ay, ax) + 2.0 * PI * f64::from(t_rnd)) / power;
    let c = ((count * a + PI) * FRAC_1_PI * 0.5).floor();
    let a = a * cf + c * angle;
    [r * cos(a), r * sin(a)]
}

pub(super) fn wedge_sph(
    [ax, ay]: [f64; 2],
    angle: f64,
    hole: f64,
    count: f64,
    swirl: f64,
    amount: f64,
) -> [f64; 2] {
    let r0 = 1.0 / (sqrt(ax * ax + ay * ay) + SMALL_EPSILON);
    let a = atan2(ay, ax) + swirl * r0;
    let c = ((count * a + PI) * FRAC_1_PI * 0.5).floor();
    let comp_fac = 1.0 - angle * count * FRAC_1_PI * 0.5;
    let a = a * comp_fac + c * angle;
    let r = amount * (r0 + hole);
    [r * cos(a), r * sin(a)]
}

pub(super) fn tile_reverse(
    [ax, ay]: [f64; 2],
    [vx, vy]: [f64; 2],
    space: f64,
    reversal: f64,
    vertical: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let n = rng.next();
    let rev = if reversal == 1.0 { -1.0 } else { 1.0 };
    if n < 0.5 && vertical != 1 {
        [amount * (rev * ax) + space, amount * ay]
    } else if n > 0.5 && vertical != 1 {
        [amount * (rev * ax) - space, amount * ay]
    } else if n < 0.5 && vertical == 1 {
        [amount * ax, amount * (rev * ay) + space]
    } else if n > 0.5 && vertical == 1 {
        [amount * ax, amount * (rev * ay) - space]
    } else {
        [vx, vy]
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn pointgrid_wf(
    xmin: f64,
    xmax: f64,
    xcount: i32,
    ymin: f64,
    ymax: f64,
    ycount: i32,
    distortion: f64,
    seed: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let dx = (xmax - xmin) / f64::from(xcount);
    let dy = (ymax - ymin) / f64::from(ycount);
    let x_idx = ((rng.next() * f64::from(xcount)) as i32).min(xcount - 1);
    let y_idx = ((rng.next() * f64::from(ycount)) as i32).min(ycount - 1);
    let mut x = xmin + dx * f64::from(x_idx);
    let mut y = ymin + dy * f64::from(y_idx);
    if distortion > 0.0 {
        let xseed = i64::from(
            seed.wrapping_add(1563)
                .wrapping_mul(x_idx)
                .wrapping_add(y_idx),
        );
        let mut shape_rng = Marsaglia::seeded(xseed);
        let distx = (0.5 - shape_rng.next()) * distortion;
        let yseed = i64::from(
            seed.wrapping_add(6715)
                .wrapping_mul(y_idx)
                .wrapping_add(x_idx),
        );
        shape_rng = Marsaglia::seeded(yseed);
        let disty = (0.5 - shape_rng.next()) * distortion;
        x += distx;
        y += disty;
    }
    [x * amount, y * amount]
}

pub(super) fn wallpaper_js(
    [ax, ay]: [f64; 2],
    [vx, vy]: [f64; 2],
    a: f64,
    b: f64,
    c: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    if rng.next() < 0.5 {
        let sgn = (ax as i32).signum() as f64;
        [vx + (ay - sgn * sqrt((b * ax - c).abs())), vy + (a - ax)]
    } else {
        [ax, ay]
    }
}

pub(super) fn tanhq([ax, ay, az]: [f64; 3], amount: f64) -> [f64; 3] {
    let abs_v = complex_radius(ay, az);
    let sysz = ay * ay + az * az;
    let ni = amount / (ax * ax + sysz);
    let s = sin(abs_v);
    let c = cos(abs_v);
    let sh = sinh(ax);
    let ch = cosh(ax);
    let big_c = ch * s / abs_v;
    let big_b = sh * s / abs_v;
    let stcv = sh * c;
    let nstcv = -stcv;
    let ctcv = ch * c;
    [
        (stcv * ctcv + big_c * big_b * sysz) * ni,
        (nstcv * big_b * ay + big_c * ay * ctcv) * ni,
        (nstcv * big_b * az + big_c * az * ctcv) * ni,
    ]
}

pub(super) fn hypershift2(
    [ax, ay, az]: [f64; 3],
    p: i32,
    q: i32,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 3] {
    let pf = f64::from(p);
    let qf = f64::from(q);
    let pq = PI / qf;
    let pp = PI / pf;
    let spq = sin(pq);
    let spp = sin(pp);
    let mut shift = sin(PI * 0.5 - pq - pp);
    shift /= sqrt(1.0 - spq * spq - spp * spp);
    let sin_half_pp = sin(PI / 2.0 + pp);
    let mut scale2 = 1.0 / sqrt((sin_half_pp * sin_half_pp) / (spq * spq) - 1.0);
    scale2 *= sin_half_pp / spq - 1.0;
    let scale = 1.0 - shift * shift;
    let fx = ax * scale2;
    let fy = ay * scale2;
    let rad = 1.0 / (fx * fx + fy * fy);
    let x = rad * fx + shift;
    let y = rad * fy;
    let rad = amount * scale / (x * x + y * y);
    let r_int = (rng.next() * f64::from(i32::MAX)) as i32;
    let angle = (f64::from(r_int % p) * 2.0 + 1.0) * PI / pf;
    let big_x = rad * x + shift;
    let big_y = rad * y;
    let cosa = cos(angle);
    let sina = sin(angle);
    [
        cosa * big_x - sina * big_y,
        sina * big_x + cosa * big_y,
        az * rad,
    ]
}

pub(super) fn ztwister(
    [ax, ay]: [f64; 2],
    var_z: f64,
    twist: f64,
    base: f64,
    amount: f64,
) -> [f64; 2] {
    let mut ez = twist * var_z;
    if base != 1.0 {
        ez = pow(base, ez) - 1.0;
    }
    let sinz = sin(ez);
    let cosz = cos(ez);
    [
        amount * (ax * cosz - ay * sinz),
        amount * (ax * sinz + ay * cosz),
    ]
}

pub(super) fn combimirror(
    [ax, ay, az]: [f64; 3],
    cur_color: f64,
    p: &CombiMirror,
    amount: f64,
    rng: &mut Marsaglia,
) -> ([f64; 3], f64) {
    let mut vx = ax * amount;
    let mut vy = ay * amount;
    let mut vz = az * amount;
    let mut color = cur_color;
    if rng.next() > p.pmirror / 2.0 {
        vx = -vx + p.pmovex;
        vy = -vy + p.pmovey;
        color = (color + p.pcolorshift) % 1.0;
    }
    if rng.next() < p.vmirror / 2.0 {
        vx = -vx + p.vmove;
        color = (color + p.vcolorshift) % 1.0;
    }
    if rng.next() < p.hmirror / 2.0 {
        vy = -vy + p.hmove;
        color = (color + p.hcolorshift) % 1.0;
    }
    if rng.next() < p.zmirror / 2.0 {
        vz = -vz + p.zmove;
        color = (color + p.zcolorshift) % 1.0;
    }
    ([vx, vy, vz], color)
}

pub(super) fn super_shape(
    [ax, ay]: [f64; 2],
    p: &SuperShape,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let pm_4 = p.m / 4.0;
    let pneg1_n1 = -1.0 / p.n1;
    let theta = pm_4 * atan2(ay, ax) + FRAC_PI_4;
    let t1 = pow(cos(theta).abs(), p.n2);
    let t2 = pow(sin(theta).abs(), p.n3);
    let precalc_sqrt = sqrt(ax * ax + ay * ay);
    let r = amount
        * ((p.rnd * rng.next() + (1.0 - p.rnd) * precalc_sqrt) - p.holes)
        * pow(t1 + t2, pneg1_n1)
        / precalc_sqrt;
    [r * ax, r * ay]
}

pub(super) fn projective([ax, ay]: [f64; 2], p: &Projective, amount: f64) -> [f64; 2] {
    let u = p.a * ax + p.b * ay + p.c;
    [
        amount * (p.a1 * ax + p.b1 * ay + p.c1) / u,
        amount * (p.a2 * ax + p.b2 * ay + p.c2) / u,
    ]
}

pub(super) fn sqrt_acosech([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let mut z = Complex::new(ax, ay);
    z.sqrt();
    z.acosech();
    z.scale(amount * FRAC_2_PI);
    if rng.next() < 0.5 {
        [z.re, z.im]
    } else {
        [-z.re, -z.im]
    }
}

pub(super) fn sqrt_acoth([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let mut z = Complex::new(ax, ay);
    z.sqrt();
    z.acoth();
    z.scale(amount * FRAC_2_PI);
    if rng.next() < 0.5 {
        [z.re, z.im]
    } else {
        [-z.re, -z.im]
    }
}

pub(super) fn lace_js([ax, ay]: [f64; 2], amount: f64, rng: &mut Marsaglia) -> [f64; 2] {
    let r0 = sqrt(ax * ax + ay * ay);
    let weight = rng.next();
    let (x, y) = if weight > 0.75 {
        let w = atan2(ay, ax - 1.0);
        (-r0 * sin(w) / 2.0, -r0 * cos(w) / 2.0 + 1.0)
    } else if weight > 0.50 {
        let s3 = sqrt(3.0) / 2.0;
        let w = atan2(ay - s3, ax + 0.5);
        (-r0 * sin(w) / 2.0 + s3, -r0 * cos(w) / 2.0 - 0.5)
    } else if weight > 0.25 {
        let s3 = sqrt(3.0) / 2.0;
        let w = atan2(ay + s3, ax + 0.5);
        (-r0 * sin(w) / 2.0 - s3, -r0 * cos(w) / 2.0 - 0.5)
    } else {
        let w = atan2(ay, ax);
        (-r0 * sin(w) / 2.0, -r0 * cos(w) / 2.0)
    };
    [x * amount, y * amount]
}

pub(super) fn hex_modulus([ax, ay]: [f64; 2], size: f64, amount: f64) -> [f64; 2] {
    const M_SQRT3_2: f64 = 0.8660254037844386;
    const M_SQRT3: f64 = 1.7320508075688772;
    const INV_SQRT3: f64 = 0.5773502691896257;
    let hsize = M_SQRT3_2 / size;
    let weight = amount / M_SQRT3_2;
    let big_x = ax * hsize;
    let big_y = ay * hsize;
    let x = INV_SQRT3 * big_x - big_y / 3.0;
    let z = 2.0 * big_y / 3.0;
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
    [(big_x - fx_h) * weight, (big_y - fy_h) * weight]
}

pub(super) fn lozi([ax, ay]: [f64; 2], a: f64, b: f64, c: f64, amount: f64) -> [f64; 2] {
    [(c - a * ax.abs() + ay) * amount, b * ax * amount]
}

pub(super) fn dinis_surface_wf([u, v]: [f64; 2], a: f64, b: f64, amount: f64) -> ([f64; 3], bool) {
    let sinv = sin(v);
    let dx = amount * a * cos(u) * sinv;
    let dy = amount * a * sin(u) * sinv;
    if v.abs() > EPSILON {
        let dz = -amount * (a * (cos(v) + log(tan(v.abs() / 2.0))) + b * u);
        ([dx, dy, dz], false)
    } else {
        ([dx, dy, 0.0], true)
    }
}

pub(super) fn delta_a([ax, ay]: [f64; 2], amount: f64) -> [f64; 2] {
    let avgr = amount
        * (sqrt(ay * ay + (ax + 1.0) * (ax + 1.0)) / sqrt(ay * ay + (ax - 1.0) * (ax - 1.0)));
    let avga = (atan2(ay, ax - 1.0) - atan2(ay, ax + 1.0)) / 2.0;
    [avgr * cos(avga), avgr * sin(avga)]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn waves42(
    [x0, y0]: [f64; 2],
    scalex: f64,
    scaley: f64,
    freqx: f64,
    freqy: f64,
    cont: i32,
    yfact: f64,
    freqx2: f64,
    amount: f64,
) -> [f64; 2] {
    let mut ax = (y0 * freqx2).floor();
    ax = sin(ax * 12.9898 + ax * 78.233 + 1.0 + y0 * 0.001 * yfact) * 43758.5453;
    ax -= f64::from(ax as i32);
    if cont == 1 {
        ax = if ax > 0.5 { 1.0 } else { 0.0 };
    }
    [
        amount * (x0 + sin(y0 * freqx) * ax * ax * scalex),
        amount * (y0 + sin(x0 * freqy) * scaley),
    ]
}

pub(super) fn q_ode([ax, ay]: [f64; 2], p: &QOde, amount: f64) -> [f64; 2] {
    let dx = p.c[0]
        + amount * p.c[1] * ax
        + p.c[2] * ax * ax
        + p.c[3] * ax * ay
        + p.c[4] * ay
        + p.c[5] * ay * ay;
    let dy = p.c[6]
        + p.c[7] * ax
        + p.c[8] * ax * ax
        + p.c[9] * ax * ay
        + amount * p.c[10] * ay
        + p.c[11] * ay * ay;
    [dx, dy]
}

pub(super) fn anamorphcyl([u, v]: [f64; 2], a: f64, b: f64, k: f64, amount: f64) -> [f64; 2] {
    [
        a * (v + b) * crate::java_log::cos(k * u) * amount,
        a * (v + b) * crate::java_log::sin(k * u) * amount,
    ]
}

pub(super) fn stripfit([ax, ay]: [f64; 2], dx: f64, amount: f64) -> [f64; 2] {
    if amount == 0.0 {
        return [0.0, 0.0];
    }
    let dxp = -0.5 * dx;
    let mut ox = amount * ax;
    let oy;
    if ay > 1.0 {
        let fity = (ay + 1.0) % 2.0;
        oy = amount * (-1.0 + fity);
        ox += (ay - fity + 1.0) * dxp;
    } else if ay < -1.0 {
        let fity = (1.0 - ay) % 2.0;
        oy = amount * (1.0 - fity);
        ox += (ay + fity - 1.0) * dxp;
    } else {
        oy = amount * ay;
    }
    [ox, oy]
}

pub(super) fn blur_zoom(
    [ax, ay]: [f64; 2],
    length: f64,
    cx: f64,
    cy: f64,
    amount: f64,
    rng: &mut Marsaglia,
) -> [f64; 2] {
    let z = 1.0 + length * rng.next();
    [amount * ((ax - cx) * z + cx), amount * ((ay + cy) * z - cy)]
}
