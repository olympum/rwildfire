// SPDX-License-Identifier: GPL-3.0-or-later
// Jafama algorithm attribution: Copyright 2012–2017 Jeff Hain (Apache-2.0). See NOTICE.md.
// Tables are reproducible with oracle/DragonTanhTable.java and pinned Temurin 8.
const BITS: &[u8; (2048 + 1025 + 88) * 8] = include_bytes!("dragon_tanh.bin");

fn entry(i: usize) -> f64 {
    f64::from_be_bytes(BITS[8 * i..8 * i + 8].try_into().unwrap())
}

// Only the signed interval [-2, 44) is needed by tanh below.
fn expm1(x: f64) -> f64 {
    let idx = (x * 1024.0) as i32;
    if x.abs() < 1.0 {
        let d = x - f64::from(idx) / 1024.0;
        let j = ((idx + 1024) * 2) as usize;
        return entry(j)
            * (entry(j + 1)
                + d * (1.0 + d * (0.5 + d * (1.0 / 6.0 + d * (1.0 / 24.0 + d * (1.0 / 120.0))))));
    }
    let whole = idx / 1024;
    let fraction = idx % 1024;
    let d = x - f64::from(whole) - f64::from(fraction) / 1024.0;
    let j = if fraction <= 0 {
        ((fraction + 1024) * 2) as usize
    } else {
        (fraction + 2049) as usize
    };
    let hi = entry(3073 + 2 * whole.unsigned_abs() as usize + usize::from(whole < 0));
    hi * (entry(j) * (1.0 + d * (1.0 + d * (0.5 + d * (1.0 / 6.0 + d * (1.0 / 24.0)))))) - 1.0
}

pub(crate) fn tanh(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    let a = x.abs();
    let neg = x < 0.0;
    let value = if a < 2.7755575615628914e-17 {
        return if neg { -a * (1.0 - a) } else { x * (1.0 + a) };
    } else if a < 1.0 {
        let e = expm1(-(a + a));
        -e / (e + 2.0)
    } else if a < 22.0 {
        1.0 - 2.0 / (expm1(a + a) + 2.0)
    } else {
        1.0
    };
    if neg {
        -value
    } else {
        value
    }
}
