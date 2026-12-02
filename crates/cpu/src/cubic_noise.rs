// SPDX-License-Identifier: GPL-3.0-or-later
// Port of FastNoise.java at JWildfire 2a26806e, copyright 2017 Jordan Peck.
// Original MIT terms are in LICENSE-FASTNOISE.

fn interpolate([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    let p = (d - c) - (a - b);
    t * t * t * p + t * t * ((a - b) - p) + t * (c - a) + b
}

fn cubic(seed: i32, point: [f32; 3]) -> f32 {
    let base = point.map(|v| {
        if v >= 0.0 {
            v as i32
        } else {
            (v as i32).wrapping_sub(1)
        }
    });
    let [tx, ty, tz] = std::array::from_fn(|i| point[i] - base[i] as f32);
    let lattice = base.map(|v| [-1, 0, 1, 2].map(|offset| v.wrapping_add(offset)));
    let [xs, ys, zs] = lattice;
    interpolate(
        zs.map(|z| {
            interpolate(
                ys.map(|y| {
                    interpolate(
                        xs.map(|x| {
                            let n = seed
                                ^ x.wrapping_mul(1619)
                                ^ y.wrapping_mul(31337)
                                ^ z.wrapping_mul(6971);
                            n.wrapping_mul(n).wrapping_mul(n).wrapping_mul(60493) as f32
                                / 2147483648.0
                        }),
                        tx,
                    )
                }),
                ty,
            )
        }),
        tz,
    ) * (1.0 / 3.375)
}

pub(crate) fn fbm(
    point: [f64; 3],
    mut seed: i32,
    frequency: f64,
    gain: f64,
    lacunarity: f64,
    octaves: i32,
) -> f64 {
    let mut point = point.map(|v| v as f32 * frequency as f32);
    let gain = gain as f32;
    let lacunarity = lacunarity as f32;
    let mut normalization = 1.0_f32;
    let mut a = gain;
    for _ in 1..octaves {
        normalization += a;
        a *= gain;
    }
    let mut sum = cubic(seed, point);
    let mut a = 1.0_f32;
    for _ in 1..octaves {
        point = point.map(|v| v * lacunarity);
        a *= gain;
        seed = seed.wrapping_add(1);
        sum += cubic(seed, point) * a;
    }
    f64::from(sum * (1.0 / normalization))
}
