// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from JWildfire 9.20 GammaCorrectionFilter.HSLRGBConverter
// (Andreas Maschke, LGPL-2.1-or-later). See NOTICE.md.
pub(crate) fn saturate(rgb: [u8; 3], adjustment: f64) -> [u8; 3] {
    if adjustment == 0.0 {
        return rgb;
    }
    let [red, green, blue] = rgb.map(|channel| f64::from(channel) / 255.0);
    let max = red.max(green.max(blue));
    let min = red.min(green.min(blue));
    let light = (min + max) / 2.0;
    let mut hue = 1.0;
    let mut saturation = 0.0;
    let delta = max - min;
    // Inputs are byte channels: the smallest nonzero difference exceeds Java's epsilon.
    if delta != 0.0 {
        saturation = delta
            / if light <= 0.5 {
                min + max
            } else {
                2.0 - max - min
            };
        hue = if red == max {
            if green == min {
                5.0 + (max - blue) / delta
            } else {
                1.0 - (max - green) / delta
            }
        } else if green == max {
            if blue == min {
                1.0 + (max - red) / delta
            } else {
                3.0 - (max - blue) / delta
            }
        } else if red == min {
            3.0 + (max - green) / delta
        } else {
            5.0 - (max - red) / delta
        };
        hue /= 6.0;
    }
    let saturation = (saturation + adjustment).clamp(0.0, 1.0);
    let v = if light <= 0.5 {
        light * (1.0 + saturation)
    } else {
        light + saturation - light * saturation
    };
    if v <= 0.0 {
        return [0; 3];
    }
    let hue = hue.clamp(0.0, 1.0) * 6.0;
    let sector = hue as u8;
    let fraction = hue - f64::from(sector);
    let y = light + light - v;
    let x = y + (v - y) * fraction;
    let z = v - (v - y) * fraction;
    match sector {
        1 => [z, v, y],
        2 => [y, v, x],
        3 => [y, z, v],
        4 => [x, y, v],
        5 => [v, y, z],
        _ => [v, x, y],
    }
    .map(|channel| (channel * 255.0 + 0.5) as u8)
}
