// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from pinned JWildfire 9.20 CrackleFunc and VoronoiTools
// (slobo777 / Andreas Maschke, LGPL-2.1-or-later). See NOTICE.md.

use crate::marsaglia::Marsaglia;

const CACHE_NUM: i32 = 10;
const CACHE_WIDTH: usize = 21;

fn position(x: i32, y: i32, z: f64, s: f64, distort: f64) -> [f64; 2] {
    let fx = f64::from(x);
    let fy = f64::from(y);
    let e = [fx * 2.5, fy * 2.5, z * 2.5];
    let f = [fy * 2.5 + 30.2, fx * 2.5 - 12.1, z * 2.5 + 19.8];
    [
        (fx + distort * crate::direct_perlin::simplex(e)) * s,
        (fy + distort * crate::direct_perlin::simplex(f)) * s,
    ]
}

fn vratio(p: [f64; 2], q: [f64; 2], u: [f64; 2]) -> f64 {
    let pmqx = p[0] - q[0];
    let pmqy = p[1] - q[1];
    if pmqx == 0.0 && pmqy == 0.0 {
        return 1.0;
    }
    2.0 * ((u[0] - q[0]) * pmqx + (u[1] - q[1]) * pmqy) / (pmqx * pmqx + pmqy * pmqy)
}

fn closest(pts: &[[f64; 2]; 9], u: [f64; 2]) -> usize {
    let mut d2min = 1.0e100;
    let mut best = 0;
    for (i, p) in pts.iter().enumerate() {
        let d2 = (p[0] - u[0]) * (p[0] - u[0]) + (p[1] - u[1]) * (p[1] - u[1]);
        if d2 < d2min {
            d2min = d2;
            best = i;
        }
    }
    best
}

fn voronoi(pts: &[[f64; 2]; 9], q: usize, u: [f64; 2]) -> f64 {
    let mut ratiomax = -1.0e100;
    for (i, &p) in pts.iter().enumerate() {
        if i != q {
            let ratio = vratio(p, pts[q], u);
            if ratio > ratiomax {
                ratiomax = ratio;
            }
        }
    }
    ratiomax
}

#[derive(Clone)]
pub(crate) struct CrackleCache {
    cells: [[[f64; 2]; CACHE_WIDTH]; CACHE_WIDTH],
}

impl CrackleCache {
    pub(crate) fn new(cellsize: f64, distort: f64, z: f64) -> Self {
        let s = cellsize / 2.0;
        let mut cells = [[[0.0; 2]; CACHE_WIDTH]; CACHE_WIDTH];
        for x in -CACHE_NUM..=CACHE_NUM {
            for y in -CACHE_NUM..=CACHE_NUM {
                cells[(x + CACHE_NUM) as usize][(y + CACHE_NUM) as usize] =
                    position(x, y, z, s, distort);
            }
        }
        Self { cells }
    }

    fn cached_position(&self, x: i32, y: i32, z: f64, s: f64, distort: f64) -> [f64; 2] {
        if (-CACHE_NUM..=CACHE_NUM).contains(&x) && (-CACHE_NUM..=CACHE_NUM).contains(&y) {
            self.cells[(x + CACHE_NUM) as usize][(y + CACHE_NUM) as usize]
        } else {
            position(x, y, z, s, distort)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate(
        &self,
        cellsize: f64,
        power: f64,
        distort: f64,
        scale: f64,
        z: f64,
        ax: f64,
        ay: f64,
        amount: f64,
        rng: &mut Marsaglia,
    ) -> Option<[f64; 2]> {
        self.evaluate_with_l(cellsize, power, distort, scale, z, ax, ay, amount, rng)
            .map(|(xy, _)| xy)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn evaluate_with_l(
        &self,
        cellsize: f64,
        power: f64,
        distort: f64,
        scale: f64,
        z: f64,
        ax: f64,
        ay: f64,
        amount: f64,
        rng: &mut Marsaglia,
    ) -> Option<([f64; 2], f64)> {
        if cellsize == 0.0 {
            return None;
        }
        let s = cellsize / 2.0;
        let u = if amount != 0.0 {
            let blurr = (rng.next() + rng.next()) / 2.0 + (rng.next() - 0.5) / 4.0;
            let theta = 2.0 * std::f64::consts::PI * rng.next();
            [
                blurr * crate::fast_sin::sin(theta),
                blurr * crate::fast_sin::cos(theta),
            ]
        } else {
            [ax, ay]
        };
        let mut xcv = (u[0] / s).floor() as i32;
        let mut ycv = (u[1] / s).floor() as i32;
        let mut pts = [[0.0; 2]; 9];
        let mut idx = 0;
        for di in -1..=1 {
            for dj in -1..=1 {
                pts[idx] =
                    self.cached_position(xcv.wrapping_add(di), ycv.wrapping_add(dj), z, s, distort);
                idx += 1;
            }
        }
        let q = closest(&pts, u);
        const OFFSET: [[i32; 2]; 9] = [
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
        xcv = xcv.wrapping_add(OFFSET[q][0]);
        ycv = ycv.wrapping_add(OFFSET[q][1]);
        idx = 0;
        for di in -1..=1 {
            for dj in -1..=1 {
                pts[idx] =
                    self.cached_position(xcv.wrapping_add(di), ycv.wrapping_add(dj), z, s, distort);
                idx += 1;
            }
        }
        let l = voronoi(&pts, 4, u);
        let mut dx = u[0] - pts[4][0];
        let mut dy = u[1] - pts[4][1];
        let trg_l = crate::formula::fast_math_pow(l + 1e-100, power) * scale;
        let r = trg_l / (l + 1e-100);
        dx = dx * r + pts[4][0];
        dy = dy * r + pts[4][1];
        Some(([amount * dx, amount * dy], l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_position_requires_both_axes_in_bounds_and_evaluate_uses_offset_zero() {
        let (cellsize, distort, z) = (0.5, 10.0, 0.7);
        let s = cellsize / 2.0;
        let cache = CrackleCache::new(cellsize, distort, z);

        // One axis in range and the other out of range must compute fresh position (not panic/read cache).
        assert_eq!(
            cache.cached_position(0, CACHE_NUM + 1, z, s, distort),
            position(0, CACHE_NUM + 1, z, s, distort)
        );
        assert_eq!(
            cache.cached_position(CACHE_NUM + 1, 0, z, s, distort),
            position(CACHE_NUM + 1, 0, z, s, distort)
        );

        // Find a deterministic seed where the first 3x3 nearest cell is index 0 (OFFSET[0] = [-1, -1]).
        let mut hit_q0 = false;
        for seed in 1_i64..20_000 {
            let mut probe = Marsaglia::seeded(seed);
            let blurr = (probe.next() + probe.next()) / 2.0 + (probe.next() - 0.5) / 4.0;
            let theta = 2.0 * std::f64::consts::PI * probe.next();
            let u = [
                blurr * crate::fast_sin::sin(theta),
                blurr * crate::fast_sin::cos(theta),
            ];
            let mut xcv = (u[0] / s).floor() as i32;
            let mut ycv = (u[1] / s).floor() as i32;
            let mut pts = [[0.0; 2]; 9];
            let mut idx = 0;
            for di in -1..=1 {
                for dj in -1..=1 {
                    pts[idx] = cache.cached_position(
                        xcv.wrapping_add(di),
                        ycv.wrapping_add(dj),
                        z,
                        s,
                        distort,
                    );
                    idx += 1;
                }
            }
            if closest(&pts, u) == 0 {
                xcv = xcv.wrapping_add(-1);
                ycv = ycv.wrapping_add(-1);
                idx = 0;
                for di in -1..=1 {
                    for dj in -1..=1 {
                        pts[idx] = cache.cached_position(
                            xcv.wrapping_add(di),
                            ycv.wrapping_add(dj),
                            z,
                            s,
                            distort,
                        );
                        idx += 1;
                    }
                }
                let l = voronoi(&pts, 4, u);
                let trg_l = crate::formula::fast_math_pow(l + 1e-100, 1.5) * 0.75;
                let r = trg_l / (l + 1e-100);
                let expected = [
                    (u[0] - pts[4][0]) * r + pts[4][0],
                    (u[1] - pts[4][1]) * r + pts[4][1],
                ];
                let mut rng = Marsaglia::seeded(seed);
                let got = cache
                    .evaluate(cellsize, 1.5, distort, 0.75, z, 0.0, 0.0, 1.0, &mut rng)
                    .unwrap();
                assert_eq!(got.map(f64::to_bits), expected.map(f64::to_bits));
                hit_q0 = true;
                break;
            }
        }
        assert!(hit_q0, "expected a seed that selects OFFSET[0] = [-1, -1]");
    }
}
