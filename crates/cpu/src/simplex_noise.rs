// SPDX-License-Identifier: GPL-3.0-or-later
// Adapts the 3D SimplexFractal FBM path of FastNoise, copyright (c) 2017
// Jordan Peck (MIT, see LICENSE-FASTNOISE), from the pinned JWildfire 9.20
// tree at 2a26806eb7487ea60eb3b1a554c8a73120d54343.
// The weighting wrapper casts point and parameters to float before GetNoise.
// Keep Java float operation order and FastFloor’s negative-integer behavior.
const X_PRIME: i32 = 1619;
const Y_PRIME: i32 = 31337;
const Z_PRIME: i32 = 6971;

const F3: f32 = (1.0_f64 / 3.0_f64) as f32;
const G3: f32 = (1.0_f64 / 6.0_f64) as f32;
const G33: f32 = G3 * 3.0 - 1.0;

const GRAD_3D: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

fn fast_floor(f: f32) -> i32 {
    if f >= 0.0 {
        f as i32
    } else {
        (f as i32).wrapping_sub(1)
    }
}

fn hash3d(seed: i32, x: i32, y: i32, z: i32) -> i32 {
    let mut hash = seed;
    hash ^= X_PRIME.wrapping_mul(x);
    hash ^= Y_PRIME.wrapping_mul(y);
    hash ^= Z_PRIME.wrapping_mul(z);

    let squared = hash.wrapping_mul(hash);
    hash = squared.wrapping_mul(hash).wrapping_mul(60493);
    (hash >> 13) ^ hash
}

fn grad_coord_3d(seed: i32, x: i32, y: i32, z: i32, xd: f32, yd: f32, zd: f32) -> f32 {
    let g = &GRAD_3D[(hash3d(seed, x, y, z) & 15) as usize];
    xd * g[0] + yd * g[1] + zd * g[2]
}

fn single_simplex(seed: i32, x: f32, y: f32, z: f32) -> f32 {
    let mut t = (x + y + z) * F3;
    let i = fast_floor(x + t);
    let j = fast_floor(y + t);
    let k = fast_floor(z + t);

    t = (i.wrapping_add(j).wrapping_add(k) as f32) * G3;
    let x0 = x - (i as f32 - t);
    let y0 = y - (j as f32 - t);
    let z0 = z - (k as f32 - t);

    let (i1, j1, k1, i2, j2, k2) = if x0 >= y0 {
        if y0 >= z0 {
            (1, 0, 0, 1, 1, 0)
        } else if x0 >= z0 {
            (1, 0, 0, 1, 0, 1)
        } else {
            (0, 0, 1, 1, 0, 1)
        }
    } else if y0 < z0 {
        (0, 0, 1, 0, 1, 1)
    } else if x0 < z0 {
        (0, 1, 0, 0, 1, 1)
    } else {
        (0, 1, 0, 1, 1, 0)
    };

    let x1 = x0 - (i1 as f32) + G3;
    let y1 = y0 - (j1 as f32) + G3;
    let z1 = z0 - (k1 as f32) + G3;
    let x2 = x0 - (i2 as f32) + F3;
    let y2 = y0 - (j2 as f32) + F3;
    let z2 = z0 - (k2 as f32) + F3;
    let x3 = x0 + G33;
    let y3 = y0 + G33;
    let z3 = z0 + G33;

    t = 0.6_f32 - x0 * x0 - y0 * y0 - z0 * z0;
    let n0 = if t < 0.0 {
        0.0
    } else {
        t *= t;
        t * t * grad_coord_3d(seed, i, j, k, x0, y0, z0)
    };

    t = 0.6_f32 - x1 * x1 - y1 * y1 - z1 * z1;
    let n1 = if t < 0.0 {
        0.0
    } else {
        t *= t;
        t * t
            * grad_coord_3d(
                seed,
                i.wrapping_add(i1),
                j.wrapping_add(j1),
                k.wrapping_add(k1),
                x1,
                y1,
                z1,
            )
    };

    t = 0.6_f32 - x2 * x2 - y2 * y2 - z2 * z2;
    let n2 = if t < 0.0 {
        0.0
    } else {
        t *= t;
        t * t
            * grad_coord_3d(
                seed,
                i.wrapping_add(i2),
                j.wrapping_add(j2),
                k.wrapping_add(k2),
                x2,
                y2,
                z2,
            )
    };

    t = 0.6_f32 - x3 * x3 - y3 * y3 - z3 * z3;
    let n3 = if t < 0.0 {
        0.0
    } else {
        t *= t;
        t * t
            * grad_coord_3d(
                seed,
                i.wrapping_add(1),
                j.wrapping_add(1),
                k.wrapping_add(1),
                x3,
                y3,
                z3,
            )
    };

    32.0 * (n0 + n1 + n2 + n3)
}

pub(crate) fn fbm(
    point: [f64; 3],
    seed: i32,
    frequency: f64,
    gain: f64,
    lacunarity: f64,
    octaves: i32,
) -> f64 {
    let frequency = frequency as f32;
    let gain = gain as f32;
    let lacunarity = lacunarity as f32;
    let mut x = point[0] as f32;
    let mut y = point[1] as f32;
    let mut z = point[2] as f32;
    x *= frequency;
    y *= frequency;
    z *= frequency;

    let mut amp = gain;
    let mut amp_fractal = 1.0_f32;
    for _ in 1..octaves {
        amp_fractal += amp;
        amp *= gain;
    }
    let fractal_bounding = 1.0_f32 / amp_fractal;

    let mut octave_seed = seed;
    let mut sum = single_simplex(octave_seed, x, y, z);
    let mut amp = 1.0_f32;
    for _ in 1..octaves {
        x *= lacunarity;
        y *= lacunarity;
        z *= lacunarity;

        amp *= gain;
        octave_seed = octave_seed.wrapping_add(1);
        sum += single_simplex(octave_seed, x, y, z) * amp;
    }

    (sum * fractal_bounding) as f64
}
