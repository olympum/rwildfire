// SPDX-License-Identifier: GPL-3.0-or-later
// JWildfire 9.20 MarsagliaRandomGenerator translation; see NOTICE.md.
#[derive(Clone, Copy)]
pub(crate) struct Marsaglia(i32, i32);
impl Marsaglia {
    #[allow(dead_code)] // The post-DOF replay is not connected to the public renderer yet.
    pub(crate) fn unseeded() -> Self {
        Self(12_244_355, 34_384)
    }

    pub(crate) fn seeded(seed: i64) -> Self {
        let u = (seed << 16) as i32;
        Self(u, u >> 16)
    }

    #[allow(dead_code)] // Used by parallel solid AO to align exact per-band RNG offsets.
    pub(crate) fn skip(&mut self, steps: usize) {
        let (mut s0, mut s1) = (self.0, self.1);
        for _ in 0..steps {
            s1 = 36969i32.wrapping_mul(s1 & 65535).wrapping_add(s1 >> 16);
            s0 = 18000i32.wrapping_mul(s0 & 65535).wrapping_add(s0 >> 16);
        }
        self.0 = s0;
        self.1 = s1;
    }
    pub(crate) fn next(&mut self) -> f64 {
        self.1 = 36969i32
            .wrapping_mul(self.1 & 65535)
            .wrapping_add(self.1 >> 16);
        self.0 = 18000i32
            .wrapping_mul(self.0 & 65535)
            .wrapping_add(self.0 >> 16);
        (f64::from((self.1 << 16).wrapping_add(self.0)) * (1.0 / 2147483647.0)).abs()
    }
    #[allow(dead_code)] // Included directly by standalone oracle examples.
    pub(crate) fn random_int(&mut self, max: i32) -> i32 {
        let res = (self.next() * f64::from(max)) as i32;
        if res < max {
            res
        } else {
            max.wrapping_sub(1)
        }
    }
}
