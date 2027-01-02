// Adapted from JWildfire 9.20 (Copyright Andreas Maschke, LGPL-2.1-or-later):
// FilterKernel, FilterHolder, MitchellSmoothFilterKernel, MitchellFilterKernel,
// GaussianFilterKernel and LogDensityFilter. Distributed under GPL-3.0-or-later.
#[derive(Clone, Copy)]
pub(crate) enum PrimaryKernel {
    MitchellSmooth,
    Mitchell,
    Gaussian,
    SinePow10,
    Hermite,
    BSpline,
    CatRom,
}

impl PrimaryKernel {
    pub(crate) fn supports_radius(self, radius: f64) -> bool {
        (0.0..=1.0).contains(&radius)
    }

    pub(crate) fn build(self, radius: f64, oversample: usize) -> Kernel {
        match self {
            Self::MitchellSmooth => Kernel::mitchell_smooth(radius, oversample),
            Self::Mitchell => Kernel::new(radius, oversample, 2.0, |t| {
                mitchell(t, 1.0 / 3.0, 1.0 / 3.0)
            }),
            Self::Gaussian => Kernel::gaussian(radius, oversample),
            Self::SinePow10 => Kernel::sine_pow10(radius, oversample),
            Self::Hermite => Kernel::new(radius, oversample, 1.0, |t| {
                let t = t.abs();
                if t < 1.0 {
                    (2.0 * t - 3.0) * t * t + 1.0
                } else {
                    0.0
                }
            }),
            Self::BSpline => Kernel::new(radius, oversample, 2.0, |t| {
                let t = t.abs();
                if t < 1.0 {
                    let tt = t * t;
                    (0.5 * tt * t) - tt + (2.0 / 3.0)
                } else if t < 2.0 {
                    let s = 2.0 - t;
                    (1.0 / 6.0) * (s * s * s)
                } else {
                    0.0
                }
            }),
            Self::CatRom => Kernel::new(radius, oversample, 2.0, |x| {
                if x < -2.0 {
                    0.0
                } else if x < -1.0 {
                    0.5 * (4.0 + x * (8.0 + x * (5.0 + x)))
                } else if x < 0.0 {
                    0.5 * (2.0 + x * x * (-5.0 - 3.0 * x))
                } else if x < 1.0 {
                    0.5 * (2.0 + x * x * (-5.0 + 3.0 * x))
                } else if x < 2.0 {
                    0.5 * (4.0 + x * (-8.0 + x * (5.0 - x)))
                } else {
                    0.0
                }
            }),
        }
    }

    pub(crate) fn sharpens(self) -> bool {
        !matches!(
            self,
            Self::Gaussian | Self::SinePow10 | Self::Hermite | Self::BSpline
        )
    }
}

pub(crate) struct Kernel {
    pub(crate) size: usize,
    pub(crate) weights: Vec<f64>,
}

impl Kernel {
    pub(crate) fn mitchell_smooth(radius: f64, oversample: usize) -> Self {
        Self::new(radius, oversample, 2.0, |t| mitchell(t, 0.42, 0.29))
    }

    pub(crate) fn sine_pow10(radius: f64, oversample: usize) -> Self {
        Self::new(radius, oversample, 1.0, |x| {
            let v = crate::fast_ejulia::acos(
                2.0 * crate::fast_ejulia::exp(10.0 * crate::java_log::log10(x)) * 2.0 - 1.0,
            ) / std::f64::consts::PI;
            if v.is_finite() {
                v
            } else {
                0.0
            }
        })
    }

    pub(crate) fn gaussian(radius: f64, oversample: usize) -> Self {
        Self::new(radius, oversample, 1.5, |x| {
            (-2.0 * x * x).exp() * (2.0 / std::f64::consts::PI).sqrt()
        })
    }

    fn new(radius: f64, oversample: usize, support: f64, coefficient: impl Fn(f64) -> f64) -> Self {
        let width = (2.0 * oversample as f64 * support * radius) as usize;
        if width == 0 {
            return Self {
                size: 1,
                weights: vec![1.0],
            };
        }
        let size = (width + 1) | 1;
        let adjust = support * size as f64 / width as f64;
        let mut weights = Vec::with_capacity(size * size);
        let mut sum = 0.0;
        for i in 0..size {
            for j in 0..size {
                let u = ((2.0 * i as f64 + 1.0) / size as f64 - 1.0) * adjust;
                let v = ((2.0 * j as f64 + 1.0) / size as f64 - 1.0) * adjust;
                let weight = coefficient((u * u + v * v).sqrt());
                sum += weight;
                weights.push(weight);
            }
        }
        for weight in &mut weights {
            *weight = *weight / sum * oversample as f64 * oversample as f64;
        }
        Self { size, weights }
    }

    pub(crate) fn taps(
        &self,
        x: usize,
        y: usize,
        border: usize,
    ) -> impl Iterator<Item = (usize, usize, f64)> + '_ {
        // Java offsets the kernel center by one subpixel, then adds the raster border.
        let half = self.size / 2;
        self.weights
            .iter()
            .copied()
            .enumerate()
            .filter_map(move |(i, w)| {
                Some((
                    (x + border + 1 + i % self.size).checked_sub(half)?,
                    (y + border + 1 + i / self.size).checked_sub(half)?,
                    w,
                ))
            })
    }

    pub(crate) fn border(&self, oversample: usize) -> usize {
        self.size.saturating_sub(oversample) / 2
    }
}

fn mitchell(t: f64, b: f64, c: f64) -> f64 {
    let tt = t * t;
    if t < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * (t * tt)
            + (-18.0 + 12.0 * b + 6.0 * c) * tt
            + (6.0 - 2.0 * b))
            / 6.0
    } else if t < 2.0 {
        ((-b - 6.0 * c) * (t * tt)
            + (6.0 * b + 30.0 * c) * tt
            + (-12.0 * b - 48.0 * c) * t
            + (8.0 * b + 24.0 * c))
            / 6.0
    } else {
        0.0
    }
}
