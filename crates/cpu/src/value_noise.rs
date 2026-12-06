// SPDX-License-Identifier: GPL-3.0-or-later
// Adapts the 3D Value path of FastNoise, copyright (c) 2017 Jordan Peck
// (MIT, see LICENSE-FASTNOISE), from the pinned JWildfire 9.20 tree at
// 2a26806eb7487ea60eb3b1a554c8a73120d54343.
// The weighting wrapper casts point and frequency to float before GetNoise.
// FastNoise's default Quintic interpolation is preserved.
const X_PRIME: i32 = 1619;
const Y_PRIME: i32 = 31337;
const Z_PRIME: i32 = 6971;

fn fast_floor(f: f32) -> i32 {
    if f >= 0.0 {
        f as i32
    } else {
        (f as i32).wrapping_sub(1)
    }
}

fn interp_quintic(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + t * (b - a)
}

fn val_coord_3d(seed: i32, x: i32, y: i32, z: i32) -> f32 {
    let mut n = seed;
    n ^= X_PRIME.wrapping_mul(x);
    n ^= Y_PRIME.wrapping_mul(y);
    n ^= Z_PRIME.wrapping_mul(z);

    n.wrapping_mul(n).wrapping_mul(n).wrapping_mul(60493) as f32 / 2_147_483_648.0_f32
}

fn single_value(seed: i32, x: f32, y: f32, z: f32) -> f32 {
    let x0 = fast_floor(x);
    let y0 = fast_floor(y);
    let z0 = fast_floor(z);
    let x1 = x0.wrapping_add(1);
    let y1 = y0.wrapping_add(1);
    let z1 = z0.wrapping_add(1);

    let xs = interp_quintic(x - x0 as f32);
    let ys = interp_quintic(y - y0 as f32);
    let zs = interp_quintic(z - z0 as f32);

    let xf00 = lerp(
        val_coord_3d(seed, x0, y0, z0),
        val_coord_3d(seed, x1, y0, z0),
        xs,
    );
    let xf10 = lerp(
        val_coord_3d(seed, x0, y1, z0),
        val_coord_3d(seed, x1, y1, z0),
        xs,
    );
    let xf01 = lerp(
        val_coord_3d(seed, x0, y0, z1),
        val_coord_3d(seed, x1, y0, z1),
        xs,
    );
    let xf11 = lerp(
        val_coord_3d(seed, x0, y1, z1),
        val_coord_3d(seed, x1, y1, z1),
        xs,
    );

    let yf0 = lerp(xf00, xf10, ys);
    let yf1 = lerp(xf01, xf11, ys);

    lerp(yf0, yf1, zs)
}

pub(crate) fn value(point: [f64; 3], seed: i32, frequency: f64) -> f64 {
    let frequency = frequency as f32;
    let [x, y, z] = point.map(|v| v as f32 * frequency);
    f64::from(single_value(seed, x, y, z))
}
