// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 RasterFloatIntForSolidRendering and
// NormalsCalculator (Andreas Maschke, LGPL-2.1-or-later). See NOTICE.md.

const EMPTY: f32 = -f32::MAX;
const PAIRS: [[(isize, isize); 2]; 16] = [
    [(0, 1), (1, 0)],
    [(1, 0), (0, -1)],
    [(0, -1), (-1, 0)],
    [(-1, 0), (0, 1)],
    [(-1, 1), (1, 1)],
    [(1, 1), (1, -1)],
    [(1, -1), (-1, -1)],
    [(-1, -1), (-1, 1)],
    [(0, 1), (1, 1)],
    [(1, 1), (1, 0)],
    [(1, 0), (1, -1)],
    [(1, -1), (0, -1)],
    [(0, -1), (-1, -1)],
    [(-1, -1), (-1, 0)],
    [(-1, 0), (-1, 1)],
    [(-1, 1), (0, 1)],
];

pub(crate) struct SolidGeometry {
    width: usize,
    height: usize,
    depth: Vec<f32>,
    origins: Vec<[f32; 3]>,
}

impl SolidGeometry {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        let len = width
            .checked_mul(height)
            .expect("solid raster dimensions overflow");
        Self {
            width,
            height,
            depth: vec![EMPTY; len],
            origins: vec![[EMPTY; 3]; len],
        }
    }

    fn index(&self, x: usize, y: usize) -> usize {
        assert!(x < self.width && y < self.height);
        y * self.width + x
    }

    // Java compares depths after narrowing to float; equal depth retains the first sample.
    pub(crate) fn plot(&mut self, x: usize, y: usize, depth: f64, origin: [f64; 3]) -> bool {
        let i = self.index(x, y);
        let depth = depth as f32;
        if depth > self.depth[i] {
            self.depth[i] = depth;
            self.origins[i] = origin.map(|v| v as f32);
            true
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub(crate) fn depths(&self) -> &[f32] {
        &self.depth
    }

    #[allow(dead_code)]
    pub(crate) fn origins(&self) -> &[[f32; 3]] {
        &self.origins
    }

    #[allow(dead_code)]
    pub(crate) fn merge_pixel(&mut self, i: usize, depth: f32, origin: [f32; 3]) -> bool {
        if depth > self.depth[i] {
            self.depth[i] = depth;
            self.origins[i] = origin;
            true
        } else {
            false
        }
    }

    pub(crate) fn depth_at(&self, x: usize, y: usize) -> Option<f32> {
        let depth = self.depth[self.index(x, y)];
        (depth != EMPTY).then_some(depth)
    }

    // Finalize from the winning origins, not the randomly refreshed interim normals.
    pub(crate) fn normal_at(&self, x: usize, y: usize) -> Option<[f32; 3]> {
        let center = self.origins[self.index(x, y)].map(f64::from);
        if center[2].partial_cmp(&f64::from(EMPTY)) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        let offset = |(dx, dy): (isize, isize)| {
            let x = x.checked_add_signed(dx)?;
            let y = y.checked_add_signed(dy)?;
            if x >= self.width || y >= self.height {
                return None;
            }
            let p = self.origins[self.index(x, y)].map(f64::from);
            (p[2] > f64::from(EMPTY)).then(|| std::array::from_fn::<_, 3, _>(|i| center[i] - p[i]))
        };
        let (mut nx, mut ny, mut nz) = (0.0, 0.0, 0.0);
        let mut count = 0;
        for [a, b] in PAIRS {
            if let (Some([ax, ay, az]), Some([bx, by, bz])) = (offset(a), offset(b)) {
                nx += ay * bz - az * by;
                ny += az * bx - ax * bz;
                nz += ax * by - ay * bx;
                count += 1;
                if count == 8 {
                    break;
                }
            }
        }
        let r = crate::fast_sqrt::sqrt(nx * nx + ny * ny + nz * nz);
        if r > 1e-8 {
            Some([(nx / r) as f32, (ny / r) as f32, (nz / r) as f32])
        } else {
            None
        }
    }
}
