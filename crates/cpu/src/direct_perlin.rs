// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 DCPerlinFunc and NoiseTools; see NOTICE.md.
include!("direct_perlin_tables.in");

pub(crate) fn simplex(v: [f64; 3]) -> f64 {
    const G: f64 = 1.0 / 6.0;
    let skew = (v[0] + v[1] + v[2]) * (1.0 / 3.0);
    let lattice = v.map(|a| (a + skew).floor() as i32);
    let unskew = f64::from(lattice[0].wrapping_add(lattice[1]).wrapping_add(lattice[2])) * G;
    let [x, y, z] = std::array::from_fn(|i| v[i] - (f64::from(lattice[i]) - unskew));
    let order = if x >= y {
        if y >= z {
            [0, 1, 2]
        } else if x >= z {
            [0, 2, 1]
        } else {
            [2, 0, 1]
        }
    } else if y < z {
        [2, 1, 0]
    } else if x < z {
        [1, 2, 0]
    } else {
        [1, 0, 2]
    };
    let base = lattice.map(|i| (i & 1023) as usize);
    let mut offset = [0; 3];
    let mut noise = 0.0;
    for corner in 0..4 {
        let [i, j, k] = std::array::from_fn(|a| base[a] + offset[a]);
        let hash = |i: usize| PERM[i & 1023];
        let [a, b, c] = GRAD[hash(i + hash(j + hash(k)))];
        let [dx, dy, dz] = if corner == 0 {
            [x, y, z]
        } else {
            std::array::from_fn(|i| [x, y, z][i] - offset[i] as f64 + (corner as f64 * G))
        };
        let t = 0.6 - dx * dx - dy * dy - dz * dz;
        if t > 0.0 {
            let t = t * t;
            noise += t * t * (a * dx + b * dy + c * dz);
        }
        if let Some(&axis) = order.get(corner) {
            offset[axis] = 1;
        }
    }
    32.0 * noise
}
