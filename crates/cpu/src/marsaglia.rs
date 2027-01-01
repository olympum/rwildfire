// SPDX-License-Identifier: GPL-3.0-or-later
// JWildfire 9.20 MarsagliaRandomGenerator translation; see NOTICE.md.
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
