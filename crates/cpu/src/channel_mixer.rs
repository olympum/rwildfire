// SPDX-License-Identifier: GPL-3.0-or-later

//! JWildfire 9.20 `ChannelMixerMode` (`BrightnessColorFunc`, `RGBColorFunc`,
//! `FullColorFunc`) and `org.jwildfire.envelope.Envelope` interpolation.

const SMALL: f64 = 1.0e-5;
pub(crate) const FILTER_SCALE: f64 = 100.0;
const SCALE: f64 = 256.0 * FILTER_SCALE;
const MAX_POINTS: usize = 256;
const MAX_SUBDIV: usize = 65_536;
pub(crate) const MAX_TOTAL_INTERP_POINTS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CurveInterpolation {
    Spline,
    Bezier,
    Linear,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MixerCurve {
    y: Vec<f64>,
    xmin: i32,
    xmax: i32,
    vsx: Vec<f64>,
    vsy: Vec<f64>,
}

impl MixerCurve {
    pub(crate) fn default_identity() -> Self {
        let x = vec![0, 6400, 12800, 19200, 25600];
        let y = vec![0.0, SCALE / 4.0, SCALE / 2.0, SCALE * 3.0 / 4.0, SCALE];
        Self::new(x, y, CurveInterpolation::Spline).expect("default mixer curve is valid")
    }

    pub(crate) fn default_zero() -> Self {
        let x = vec![0, 6400, 12800, 19200, 25600];
        let y = vec![0.0; 5];
        Self::new(x, y, CurveInterpolation::Spline).expect("zero mixer curve is valid")
    }

    pub(crate) fn new(
        x: Vec<i32>,
        y: Vec<f64>,
        interpolation: CurveInterpolation,
    ) -> Result<Self, String> {
        let mut budget = MAX_TOTAL_INTERP_POINTS;
        Self::new_with_budget(x, y, interpolation, &mut budget)
    }

    pub(crate) fn new_with_budget(
        x: Vec<i32>,
        y: Vec<f64>,
        interpolation: CurveInterpolation,
        remaining_points: &mut usize,
    ) -> Result<Self, String> {
        if x.len() != y.len() || x.len() > MAX_POINTS {
            return Err("invalid channel mixer curve point count".into());
        }
        if y.iter().any(|v| !v.is_finite()) {
            return Err("channel mixer curve values must be finite".into());
        }
        let (xmin, xmax) = if let Some(&first) = x.first() {
            let mut mn = first;
            let mut mx = first;
            for &v in &x[1..] {
                if v < mn {
                    mn = v;
                } else if v > mx {
                    mx = v;
                }
            }
            (mn, mx)
        } else {
            (0, 0)
        };
        let (vsx, vsy) = if x.len() >= 2 {
            let subdiv = calc_subdiv_prv(&x)?;
            let dnum_cap = x
                .len()
                .checked_mul(subdiv + 5)
                .filter(|&cap| cap <= *remaining_points)
                .ok_or_else(|| "channel mixer curve subdivision exceeds limit".to_string())?;
            *remaining_points -= dnum_cap;
            let x_f64: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
            let mode = if x.len() > 2 {
                interpolation
            } else {
                CurveInterpolation::Linear
            };
            let vsx = interpolate(&x_f64, subdiv, dnum_cap, mode)?;
            let vsy = interpolate(&y, subdiv, dnum_cap, mode)?;
            if vsx.len() != vsy.len() {
                return Err("channel mixer curve interpolation length mismatch".into());
            }
            (vsx, vsy)
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(Self {
            y,
            xmin,
            xmax,
            vsx,
            vsy,
        })
    }

    pub(crate) fn evaluate(&self, time: f64) -> f64 {
        let size = self.y.len();
        if size == 0 {
            return 0.0;
        }
        if size == 1 {
            return self.y[0];
        }
        if time <= f64::from(self.xmin) {
            return self.y[0];
        }
        if time >= f64::from(self.xmax) {
            return self.y[size - 1];
        }
        let vsnum = self.vsx.len();
        if vsnum == 0 {
            return 0.0;
        }
        let mut indl: isize = -1;
        let mut indr: isize = -1;
        let mut low: isize = 0;
        let mut high: isize = (vsnum as isize) - 1;
        while low <= high {
            let mid = ((low as usize) + (high as usize)) >> 1;
            let mid_val = self.vsx[mid];
            if mid_val < time {
                low = (mid as isize) + 1;
                indl = mid as isize;
            } else if mid_val > time {
                indr = mid as isize;
                high = (mid as isize) - 1;
            } else {
                return self.vsy[mid];
            }
        }
        if indl >= 0 && indr >= 0 {
            let il = indl as usize;
            let ir = indr as usize;
            let xdist = self.vsx[ir] - self.vsx[il];
            if xdist < 0.00000001 {
                self.vsy[il]
            } else {
                self.vsy[il] + (time - self.vsx[il]) / xdist * (self.vsy[ir] - self.vsy[il])
            }
        } else if indl >= 0 {
            self.vsy[indl as usize]
        } else if indr >= 0 {
            self.vsy[indr as usize]
        } else {
            0.0
        }
    }
}

fn calc_subdiv_prv(x: &[i32]) -> Result<usize, String> {
    let mut xdistmax = x[1].wrapping_sub(x[0]);
    for pair in x[1..].windows(2) {
        let xdist = pair[1].wrapping_sub(pair[0]);
        if xdist > xdistmax {
            xdistmax = xdist;
        }
    }
    let raw = 1.6 * f64::from(xdistmax) + 0.5;
    if !raw.is_finite() || raw > MAX_SUBDIV as f64 {
        return Err("channel mixer curve subdivision exceeds limit".into());
    }
    let subdiv = (raw as i32).max(3) as usize;
    Ok(subdiv)
}

fn interpolate(
    src: &[f64],
    subdiv: usize,
    dnum_cap: usize,
    mode: CurveInterpolation,
) -> Result<Vec<f64>, String> {
    let snum = src.len();
    let mut dest = Vec::with_capacity(dnum_cap);
    match mode {
        CurveInterpolation::Linear => {
            if snum < 2 {
                return Err("linear interpolation requires at least 2 points".into());
            }
            for i in 0..(snum - 1) {
                let mut x0 = src[i];
                let x1 = src[i + 1];
                let dx = (x1 - x0) / (subdiv - 1) as f64;
                for _ in 0..subdiv {
                    dest.push(x0);
                    x0 += dx;
                }
            }
        }
        CurveInterpolation::Spline => {
            if snum < 3 {
                return Err("spline interpolation requires at least 3 points".into());
            }
            let du = 1.0 / subdiv as f64;
            for i in 0..(snum - 1) {
                let mut u = 0.0;
                loop {
                    let val = if i == 0 {
                        eval_spline(u, src[i], src[i], src[i + 1], src[i + 2])
                    } else if i == snum - 2 {
                        eval_spline(u, src[i - 1], src[i], src[i + 1], src[i + 1])
                    } else {
                        eval_spline(u, src[i - 1], src[i], src[i + 1], src[i + 2])
                    };
                    if dest.len() >= dnum_cap {
                        return Err("spline interpolation overflow".into());
                    }
                    dest.push(val);
                    u += du;
                    if u >= 1.0 + SMALL {
                        break;
                    }
                }
            }
        }
        CurveInterpolation::Bezier => {
            if snum < 3 {
                return Err("bezier interpolation requires at least 3 points".into());
            }
            let du = 1.0 / subdiv as f64;
            for i in 1..(snum - 1) {
                let mut u = 0.0;
                loop {
                    let xm1 = if i == 1 {
                        src[i - 1]
                    } else {
                        0.5 * (src[i - 1] + src[i])
                    };
                    let xm3 = if i == snum - 2 {
                        src[i + 1]
                    } else {
                        0.5 * (src[i] + src[i + 1])
                    };
                    let xm2 = src[i];
                    if dest.len() >= dnum_cap {
                        return Err("bezier interpolation overflow".into());
                    }
                    dest.push(eval_bezier(u, xm1, xm2, xm3));
                    u += du;
                    if u >= 1.0 + SMALL {
                        break;
                    }
                }
            }
        }
    }
    // JWildfire's Interpolation allocates `new double[snum * (subdiv + 5)]` and
    // Envelope.evaluate() bisects over `vSX.length` rather than `getDnum()`.
    dest.resize(dnum_cap, 0.0);
    Ok(dest)
}

fn eval_spline(u: f64, xa: f64, xb: f64, xc: f64, xd: f64) -> f64 {
    let b = 0.5;
    let mut c = u * u * u * (-b * xa + (2.0 - b) * xb + (b - 2.0) * xc + b * xd);
    c += u * u * (2.0 * b * xa + (b - 3.0) * xb + (3.0 - 2.0 * b) * xc - b * xd);
    c += u * (-b * xa + b * xc);
    c + xb
}

fn eval_bezier(u: f64, xa: f64, xb: f64, xc: f64) -> f64 {
    let h = u * u;
    let mut c = xa - xb - xb + xc;
    c *= h;
    let mut h2 = -xa - xa + xb + xb;
    h2 *= u;
    c += h2;
    c + xa
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum ChannelMixer {
    #[default]
    Off,
    Brightness(Box<MixerCurve>),
    Rgb(Box<[MixerCurve; 3]>),
    Full(Box<[[MixerCurve; 3]; 3]>),
}

impl ChannelMixer {
    pub(crate) fn is_active(&self) -> bool {
        !matches!(self, Self::Off)
    }

    pub(crate) fn map_rgb(&self, raw: [f64; 3]) -> [f64; 3] {
        let [r, g, b] = raw;
        match self {
            Self::Off => raw,
            Self::Brightness(env) => {
                let brightness = 0.2990 * r + 0.5880 * g + 0.1130 * b;
                let factor = env.evaluate(brightness) / brightness;
                [factor * r, factor * g, factor * b]
            }
            Self::Rgb(envs) => [
                envs[0].evaluate(r),
                envs[1].evaluate(g),
                envs[2].evaluate(b),
            ],
            Self::Full(envs) => [
                envs[0][0].evaluate(r) + envs[0][1].evaluate(g) + envs[0][2].evaluate(b),
                envs[1][0].evaluate(r) + envs[1][1].evaluate(g) + envs[1][2].evaluate(b),
                envs[2][0].evaluate(r) + envs[2][1].evaluate(g) + envs[2][2].evaluate(b),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_mixer_pins_java_920_reference_bits_and_guards() {
        let r = 9876.5;
        let g = 14321.25;
        let b = 3456.75;

        let rr = MixerCurve::new(
            vec![0, 6400, 12800, 19200, 25600],
            vec![0.0, 4200.0, 15100.0, 22300.0, 25600.0],
            CurveInterpolation::Spline,
        )
        .unwrap();
        let brightness = ChannelMixer::Brightness(Box::new(rr.clone()));
        let [br, bg, bb] = brightness.map_rgb([r, g, b]);
        assert_eq!(br.to_bits(), 0x40c6178371952e37);
        assert_eq!(bg.to_bits(), 0x40d004571e27ed48);
        assert_eq!(bb.to_bits(), 0x40aeeda95cac1212);

        let gg = MixerCurve::new(
            vec![0, 8000, 16000, 25600],
            vec![500.0, 9100.0, 14200.0, 25000.0],
            CurveInterpolation::Bezier,
        )
        .unwrap();
        let bb_curve = MixerCurve::new(
            vec![0, 12800, 25600],
            vec![100.0, 18000.0, 24000.0],
            CurveInterpolation::Linear,
        )
        .unwrap();
        let rgb = ChannelMixer::Rgb(Box::new([rr.clone(), gg.clone(), bb_curve.clone()]));
        let [rr_out, gg_out, bb_out] = rgb.map_rgb([r, g, b]);
        assert_eq!(rr_out.to_bits(), 0x40c3834782f99dc3);
        assert_eq!(gg_out.to_bits(), 0x0000000000000000);
        assert_eq!(bb_out.to_bits(), 0x40b3460c7fffff95);

        let rg = MixerCurve::new(
            vec![0, 25600],
            vec![0.0, 3200.0],
            CurveInterpolation::Linear,
        )
        .unwrap();
        let gb = MixerCurve::new(
            vec![0, 12800, 25600],
            vec![0.0, 2100.0, 500.0],
            CurveInterpolation::Bezier,
        )
        .unwrap();
        let z = MixerCurve::default_zero();
        let full = ChannelMixer::Full(Box::new([
            [rr, rg, z.clone()],
            [z.clone(), gg, gb],
            [z.clone(), z, bb_curve],
        ]));
        let [fr, fg, fb] = full.map_rgb([r, g, b]);
        assert_eq!(fr.to_bits(), 0x40c3834782f99dc3);
        assert_eq!(fg.to_bits(), 0x0000000000000000);
        assert_eq!(fb.to_bits(), 0x40b3460c7fffff95);

        // Fail-closed bounds: excessive span / point count / nonfinite y / aggregate budget
        assert!(MixerCurve::new(
            vec![0, 1_000_000],
            vec![0.0, 1.0],
            CurveInterpolation::Linear
        )
        .is_err());
        assert!(MixerCurve::new(
            vec![0, 100],
            vec![0.0, f64::NAN],
            CurveInterpolation::Linear
        )
        .is_err());
        assert!(MixerCurve::new(vec![0; 257], vec![0.0; 257], CurveInterpolation::Linear).is_err());

        // Zero-point, one-point, negative/unsorted x, and wrapping i32 span match Java Interpolation.java.
        let empty = MixerCurve::new(vec![], vec![], CurveInterpolation::Spline).unwrap();
        assert_eq!(empty.evaluate(100.0), 0.0);
        let single = MixerCurve::new(vec![10], vec![42.5], CurveInterpolation::Spline).unwrap();
        assert_eq!(single.evaluate(-5.0), 42.5);
        assert_eq!(single.evaluate(50.0), 42.5);
        let wrapped = MixerCurve::new(
            vec![i32::MIN, i32::MAX],
            vec![1.0, 2.0],
            CurveInterpolation::Linear,
        )
        .unwrap();
        assert_eq!(wrapped.evaluate(f64::from(i32::MIN)), 1.0);
        assert_eq!(wrapped.evaluate(f64::from(i32::MAX)), 2.0);
        let neg_unsorted = MixerCurve::new(
            vec![100, -50, 200],
            vec![10.0, 20.0, 30.0],
            CurveInterpolation::Linear,
        )
        .unwrap();
        assert_eq!(neg_unsorted.evaluate(-100.0), 10.0);
        assert_eq!(neg_unsorted.evaluate(250.0), 30.0);

        // Brightness == 0 produces NaN (matching Java 0.0 / 0.0).
        let zero_bright = brightness.map_rgb([0.0, 0.0, 0.0]);
        assert!(zero_bright.iter().all(|v| v.is_nan()));

        // Aggregate budget rejects cumulative allocations across multiple FULL curves.
        let mut budget = MAX_TOTAL_INTERP_POINTS;
        let big_x: Vec<i32> = (0..30).map(|i| i * 32000).collect();
        let big_y: Vec<f64> = vec![0.0; 30];
        assert!(
            MixerCurve::new_with_budget(big_x, big_y, CurveInterpolation::Linear, &mut budget)
                .is_err()
        );

        // Pin eval_bezier directly and confirm Bezier's final segment endpoint uses src[i + 1].
        let u = 0.25;
        let (xa, xb, xc) = (2.0, 7.0, 1.0);
        let expected_bez = (1.0 - u) * (1.0 - u) * xa + 2.0 * u * (1.0 - u) * xb + u * u * xc;
        assert!((eval_bezier(u, xa, xb, xc) - expected_bez).abs() < 1e-12);
        let bez_src = [1.0, 5.0, 13.0];
        let bez = interpolate(&bez_src, 4, 24, CurveInterpolation::Bezier).unwrap();
        let mut last_bez = 0.0;
        let mut bu = 0.0;
        while bu < 1.0 + SMALL {
            last_bez = eval_bezier(bu, bez_src[0], bez_src[1], bez_src[2]);
            bu += 0.25;
        }
        assert!(bez.iter().any(|&v| (v - last_bez).abs() < 1e-12));
        assert!((bez[4] - eval_bezier(1.0, bez_src[0], bez_src[1], bez_src[2])).abs() < 1e-12);

        // Exact xdist == 1e-8 boundary must interpolate linearly rather than returning vsy[il].
        let narrow = MixerCurve {
            y: vec![10.0, 20.0],
            xmin: -1,
            xmax: 1,
            vsx: vec![0.0, 1.0e-8],
            vsy: vec![10.0, 20.0],
        };
        assert!((narrow.evaluate(0.5e-8) - 15.0).abs() < 1e-12);

        // Full mixer row 1 must sum all three channel contributions (2 + 3 + 5 = 10, not 2 * 3 + 5 = 11).
        let const_curve = |v: f64| MixerCurve {
            y: vec![v, v],
            xmin: 0,
            xmax: 10,
            vsx: vec![0.0, 10.0],
            vsy: vec![v, v],
        };
        let (c2, c3, c5) = (const_curve(2.0), const_curve(3.0), const_curve(5.0));
        let full_sum = ChannelMixer::Full(Box::new([
            [c2.clone(), c3.clone(), c5.clone()],
            [c2.clone(), c3.clone(), c5.clone()],
            [c2, c3, c5],
        ]));
        assert_eq!(full_sum.map_rgb([5.0, 5.0, 5.0]), [10.0, 10.0, 10.0]);
    }
}
