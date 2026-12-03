// SPDX-License-Identifier: GPL-3.0-or-later
use crate::marsaglia::Marsaglia;

/// Legacy random projection jitter, separate from the reconstruction filter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Antialias {
    pub amount: f64,
    pub radius: f64,
}

impl Antialias {
    pub(crate) fn jitter(self, rng: &mut Marsaglia) -> [f64; 2] {
        if self.amount > 1.0e-8 && self.radius > 1.0e-8 && rng.next() > 1.0 - self.amount {
            let dr = crate::fast_pow::exp(
                self.radius * crate::fast_sqrt::sqrt(-crate::java_log::log(rng.next())),
            ) - 1.0;
            let da = rng.next() * 2.0 * std::f64::consts::PI;
            [dr * crate::fast_sin::cos(da), dr * crate::fast_sin::sin(da)]
        } else {
            [0.0; 2]
        }
    }
}
