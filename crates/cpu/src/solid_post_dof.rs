// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from pinned JWildfire 9.20 PostDOFCalculator, PostDOFBuffer and
// SinePowFilterKernel (Andreas Maschke, LGPL-2.1-or-later). See NOTICE.md.
use crate::{fast_ejulia::acos, fast_pow::exp, fast_sqrt::sqrt, marsaglia::Marsaglia};

pub(crate) struct Bokeh {
    pub(crate) intensity: f64,
    pub(crate) brightness: f64,
    pub(crate) size: f64,
    pub(crate) activation: f64,
}

fn ftoi(x: f64) -> i32 {
    if x < 0.0 {
        -((-x + 0.5) as i32)
    } else {
        (x + 0.5) as i32
    }
}

pub(crate) fn apply(
    width: usize,
    height: usize,
    pixels: &mut [[u8; 3]],
    distances: &[f64],
    bokeh: &Bokeh,
) {
    assert!(width > 0 && height > 0);
    assert_eq!(pixels.len(), width * height);
    assert!((0.0..=1.0).contains(&bokeh.intensity));
    assert!((0.0..=16.0).contains(&bokeh.brightness));
    assert!((0.0..=8.0).contains(&bokeh.size));
    assert!((0.0..=1.0).contains(&bokeh.activation));
    assert_eq!(distances.len(), pixels.len());
    let (w, h) = (width as f64, height as f64);
    let image_size = sqrt(w * w + h * h);
    let highlight_probability = bokeh.intensity * 1000.0 / image_size;
    let mut random = Marsaglia::unseeded();
    let mut accum = vec![[0.0_f32; 3]; pixels.len()];
    let mut taps = Vec::new();
    for (index, (&pixel, &distance)) in pixels.iter().zip(distances).enumerate() {
        if pixel == [0; 3] {
            continue;
        }
        let (x, y) = (index % width, index / width);
        let plain_radius = f64::from(distance as f32).abs() * 10.0;
        let mut radius = f64::from(ftoi(plain_radius).max(2));
        let mut rgb = pixel.map(f64::from);
        let [r, g, b] = rgb;
        let brightness = r * 0.2990 / 255.0 + g * 0.5880 / 255.0 + b * 0.1130 / 255.0;
        if random.next() > 1.0 - highlight_probability && brightness >= bokeh.activation {
            let intensity = (random.next() + 1.0) / 5.0;
            rgb = rgb.map(|c| {
                f64::from(ftoi(c * intensity * radius * radius * bokeh.brightness) as f32)
            });
            radius *= bokeh.size * (1.0 + random.next() * bokeh.size);
        } else {
            radius *= 1.0 + (0.5 - random.next()) * 0.1;
        }
        let inv_radius = 1.0 / plain_radius;
        let step = if radius < 2.0 {
            0.0625
        } else if radius < 9.0 {
            (radius.trunc() - 1.0) * 0.125
        } else {
            1.0
        };
        let mut step = step * 0.5;
        let max_steps = image_size.trunc();
        if radius / step > max_steps {
            step = radius / max_steps;
        }
        let mut sum = 0.0;
        taps.clear();
        if radius > 0.0 {
            let mut dx = -radius;
            while dx < radius + 1e-8 {
                let a = dx * inv_radius;
                let tx = ftoi(x as f64 + dx);
                let mut dy = -radius;
                while dy < radius + 1e-8 {
                    let b = dy * inv_radius;
                    let r = sqrt(a * a + b * b);
                    // SinePow15 has zero support at or beyond 1.0, including NaN/Inf.
                    if r < 1.0 {
                        let weight =
                            acos(2.0 * exp(15.0 * r.log10()) * 2.0 - 1.0) / std::f64::consts::PI;
                        if weight > 1e-8 {
                            sum += weight;
                            taps.push((tx, ftoi(y as f64 + dy), weight));
                        }
                    }
                    dy += step;
                }
                dx += step;
            }
        }
        if taps.is_empty() {
            taps.push((x as i32, y as i32, 1.0));
            sum = 1.0;
        }
        for &(tx, ty, weight) in &taps {
            if tx >= 0 && ty >= 0 && (tx as usize) < width && (ty as usize) < height {
                let scale = weight / sum;
                for (dest, color) in accum[ty as usize * width + tx as usize].iter_mut().zip(rgb) {
                    *dest += (color * scale) as f32;
                }
            }
        }
    }
    for (pixel, color) in pixels.iter_mut().zip(accum) {
        *pixel = color.map(|c| (f64::from(c) + 0.5) as u8);
    }
}
