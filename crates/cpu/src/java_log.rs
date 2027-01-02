// SPDX-License-Identifier: GPL-3.0-or-later

// Temurin 8's x86-64 Math.log uses the x87 logarithm, not the ODK
// implementation used by its variation power functions.
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn log(x: f64) -> f64 {
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == f64::INFINITY {
        return x;
    }
    let mut result = 0.0;
    let mut env = [0_u32; 7];
    let control = 0x037f_u16; // Extended precision, nearest rounding, masked exceptions.
                              // SAFETY: all memory operands have the sizes their instructions require.
                              // The x86-64 ABI leaves the x87 stack empty. Two pushes and two pops
                              // balance it, and the saved environment restores status and control.
    unsafe {
        core::arch::asm!(
            "fnstenv [{env}]",
            "fldcw [{control}]",
            "fldln2",
            "fld qword ptr [{input}]",
            "fyl2x",
            "fstp qword ptr [{output}]",
            "fldenv [{env}]",
            env = in(reg) env.as_mut_ptr(),
            control = in(reg) &control,
            input = in(reg) &x,
            output = in(reg) &mut result,
            options(nostack, preserves_flags),
        );
    }
    result
}

// Keep the existing preview behavior outside the verified oracle platform.
#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
pub(crate) use crate::fast_pow::log;

// Temurin 8's x86-64 Math.log10 uses x87 fldlg2 + fyl2x, which differs by 1 ULP
// from libm/StrictMath.log10 on inputs such as 1.0 + 9.0 / 131.0.
// Non-negative finite inputs match Temurin 8u512 bit-for-bit; NaN payloads
// follow `java_log::log` (canonical quiet NaN).
#[allow(dead_code)]
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn log10(x: f64) -> f64 {
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == f64::INFINITY {
        return x;
    }
    let mut result = 0.0;
    let mut env = [0_u32; 7];
    let control = 0x037f_u16; // Extended precision, nearest rounding, masked exceptions.
                              // SAFETY: all memory operands have the sizes their instructions require.
                              // The x86-64 ABI leaves the x87 stack empty. Two pushes and two pops
                              // balance it, and the saved environment restores status and control.
    unsafe {
        core::arch::asm!(
            "fnstenv [{env}]",
            "fldcw [{control}]",
            "fldlg2",
            "fld qword ptr [{input}]",
            "fyl2x",
            "fstp qword ptr [{output}]",
            "fldenv [{env}]",
            env = in(reg) env.as_mut_ptr(),
            control = in(reg) &control,
            input = in(reg) &x,
            output = in(reg) &mut result,
            options(nostack, preserves_flags),
        );
    }
    result
}

#[allow(dead_code)]
#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
pub(crate) fn log10(x: f64) -> f64 {
    x.log10()
}

// Temurin 8's x86-64 Math.exp uses HotSpot's x87 fldl2e + f2xm1 + fscale sequence.
#[allow(dead_code)]
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return 1.0;
    }
    if x > 709.782_712_893_384 {
        return f64::INFINITY;
    }
    if x <= -745.133_219_101_941_2 {
        return 0.0;
    }
    let mut result = 0.0;
    let mut env = [0_u32; 7];
    let control = 0x037f_u16; // Extended precision, nearest rounding, masked exceptions.
                              // SAFETY: all memory operands have the sizes their instructions require;
                              // x87 stack net push/pop is balanced and saved environment is restored.
    unsafe {
        core::arch::asm!(
            "fnstenv [{env}]",
            "fldcw [{control}]",
            "fldl2e",
            "fmul qword ptr [{input}]",
            "fld st(0)",
            "frndint",
            "fxch st(1)",
            "fsub st(0), st(1)",
            "f2xm1",
            "fld1",
            "faddp st(1), st(0)",
            "fscale",
            "fstp st(1)",
            "fstp qword ptr [{output}]",
            "fldenv [{env}]",
            env = in(reg) env.as_mut_ptr(),
            control = in(reg) &control,
            input = in(reg) &x,
            output = in(reg) &mut result,
            options(nostack, preserves_flags),
        );
    }
    result
}

#[allow(dead_code)]
#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
pub(crate) fn exp(x: f64) -> f64 {
    libm::exp(x)
}

// Sun FDLIBM 5.3 __ieee754_rem_pio2 medium-range reduction (|x| <= 2^19 * pi/2),
// matching OpenJDK 8 StrictMath/Math.sin & cos outside the x87 |x| <= pi/4 range.
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn fdlibm_rem_pio2_medium(x: f64) -> Option<(i32, f64, f64)> {
    const INVPIO2: f64 = f64::from_bits(0x3fe4_5f30_6dc9_c883);
    const PIO2_1: f64 = f64::from_bits(0x3ff9_21fb_5440_0000);
    const PIO2_1T: f64 = f64::from_bits(0x3dd0_b461_1a62_6331);
    const PIO2_2: f64 = f64::from_bits(0x3dd0_b461_1a60_0000);
    const PIO2_2T: f64 = f64::from_bits(0x3ba3_198a_2e03_7073);
    const PIO2_3: f64 = f64::from_bits(0x3ba3_198a_2e00_0000);
    const PIO2_3T: f64 = f64::from_bits(0x397b_839a_2520_49c1);

    let hx = (x.to_bits() >> 32) as i32;
    let ix = hx & 0x7fff_ffff;
    if ix <= 0x4002_d97c {
        // |x| ~<= 3*pi/4
        if (ix & 0xf_ffff) != 0x9_21fb {
            if hx > 0 {
                let z = x - PIO2_1;
                if ix != 0x3ff9_21fb {
                    let y0 = z - PIO2_1T;
                    let y1 = (z - y0) - PIO2_1T;
                    return Some((1, y0, y1));
                }
                let z = z - PIO2_2;
                let y0 = z - PIO2_2T;
                let y1 = (z - y0) - PIO2_2T;
                return Some((1, y0, y1));
            }
            let z = x + PIO2_1;
            if ix != 0x3ff9_21fb {
                let y0 = z + PIO2_1T;
                let y1 = (z - y0) + PIO2_1T;
                return Some((-1, y0, y1));
            }
            let z = z + PIO2_2;
            let y0 = z + PIO2_2T;
            let y1 = (z - y0) + PIO2_2T;
            return Some((-1, y0, y1));
        }
    }
    if ix <= 0x4139_21fb {
        // |x| ~<= 2^19 * (pi/2)
        let t = x.abs();
        let n = (t * INVPIO2 + 0.5) as i32;
        let fn_val = f64::from(n);
        let mut r = t - fn_val * PIO2_1;
        let mut w = fn_val * PIO2_1T;
        let mut y0 = r - w;
        if (ix >> 20) - (((y0.to_bits() >> 52) as i32) & 0x7ff) > 16 {
            let t_prev = r;
            w = fn_val * PIO2_2;
            r = t_prev - w;
            w = fn_val * PIO2_2T - ((t_prev - r) - w);
            y0 = r - w;
            if (ix >> 20) - (((y0.to_bits() >> 52) as i32) & 0x7ff) > 49 {
                let t_prev = r;
                w = fn_val * PIO2_3;
                r = t_prev - w;
                w = fn_val * PIO2_3T - ((t_prev - r) - w);
                y0 = r - w;
                if y0 == 0.0 {
                    return None;
                }
            }
        }
        let mut y1 = (r - y0) - w;
        if hx < 0 {
            y0 = -y0;
            y1 = -y1;
            return Some((-n, y0, y1));
        }
        return Some((n, y0, y1));
    }
    None
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn fdlibm_kernel_sin(x: f64, y: f64, iy: i32) -> f64 {
    const S1: f64 = -1.666_666_666_666_663_2e-01;
    const S2: f64 = 8.333_333_333_322_49e-03;
    const S3: f64 = -1.984_126_982_985_795e-04;
    const S4: f64 = 2.755_731_370_707_006_8e-06;
    const S5: f64 = -2.505_076_025_340_686_3e-08;
    const S6: f64 = 1.589_690_995_211_55e-10;
    let ix = ((x.to_bits() >> 32) as u32) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 {
        return x;
    }
    let z = x * x;
    let v = z * x;
    let r = S2 + z * (S3 + z * (S4 + z * (S5 + z * S6)));
    if iy == 0 {
        x + v * (S1 + z * r)
    } else {
        x - ((z * (0.5 * y - v * r) - y) - v * S1)
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn fdlibm_kernel_cos(x: f64, y: f64) -> f64 {
    const C1: f64 = 4.166_666_666_666_66e-02;
    const C2: f64 = -1.388_888_888_887_411e-03;
    const C3: f64 = 2.480_158_728_947_673e-05;
    const C4: f64 = -2.755_731_435_139_066_3e-07;
    const C5: f64 = 2.087_572_321_298_175e-09;
    const C6: f64 = -1.135_964_755_778_819_5e-11;
    let ix = ((x.to_bits() >> 32) as u32) & 0x7fff_ffff;
    if ix < 0x3e40_0000 && (x as i32) == 0 {
        return 1.0;
    }
    let z = x * x;
    let r = z * (C1 + z * (C2 + z * (C3 + z * (C4 + z * (C5 + z * C6)))));
    if ix < 0x3fd3_3333 {
        1.0 - (0.5 * z - (z * r - x * y))
    } else {
        let qx = if ix > 0x3fe9_0000 {
            0.28125
        } else {
            f64::from_bits(u64::from(ix - 0x0020_0000) << 32)
        };
        let hz = 0.5 * z - qx;
        let a = 1.0 - qx;
        a - (hz - (z * r - x * y))
    }
}

// Temurin 8's x86-64 Math.sin / Math.cos use x87 fsin/fcos for |x| <= pi/4 and
// FDLIBM 5.3 (StrictMath) outside that range.
#[allow(dead_code)]
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x.abs() <= std::f64::consts::FRAC_PI_4 {
        let mut result = 0.0;
        let mut env = [0_u32; 7];
        let control = 0x037f_u16;
        // SAFETY: balanced x87 stack, valid pointers, environment restored.
        unsafe {
            core::arch::asm!(
                "fnstenv [{env}]",
                "fldcw [{control}]",
                "fld qword ptr [{input}]",
                "fsin",
                "fstp qword ptr [{output}]",
                "fldenv [{env}]",
                env = in(reg) env.as_mut_ptr(),
                control = in(reg) &control,
                input = in(reg) &x,
                output = in(reg) &mut result,
                options(nostack, preserves_flags),
            );
        }
        result
    } else if let Some((n, y0, y1)) = fdlibm_rem_pio2_medium(x) {
        match n & 3 {
            0 => fdlibm_kernel_sin(y0, y1, 1),
            1 => fdlibm_kernel_cos(y0, y1),
            2 => -fdlibm_kernel_sin(y0, y1, 1),
            _ => -fdlibm_kernel_cos(y0, y1),
        }
    } else {
        libm::sin(x)
    }
}

#[allow(dead_code)]
#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
pub(crate) fn sin(x: f64) -> f64 {
    libm::sin(x)
}

#[allow(dead_code)]
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    if x.abs() <= std::f64::consts::FRAC_PI_4 {
        let mut result = 0.0;
        let mut env = [0_u32; 7];
        let control = 0x037f_u16;
        // SAFETY: balanced x87 stack, valid pointers, environment restored.
        unsafe {
            core::arch::asm!(
                "fnstenv [{env}]",
                "fldcw [{control}]",
                "fld qword ptr [{input}]",
                "fcos",
                "fstp qword ptr [{output}]",
                "fldenv [{env}]",
                env = in(reg) env.as_mut_ptr(),
                control = in(reg) &control,
                input = in(reg) &x,
                output = in(reg) &mut result,
                options(nostack, preserves_flags),
            );
        }
        result
    } else if let Some((n, y0, y1)) = fdlibm_rem_pio2_medium(x) {
        match n & 3 {
            0 => fdlibm_kernel_cos(y0, y1),
            1 => -fdlibm_kernel_sin(y0, y1, 1),
            2 => -fdlibm_kernel_cos(y0, y1),
            _ => fdlibm_kernel_sin(y0, y1, 1),
        }
    } else {
        libm::cos(x)
    }
}

#[allow(dead_code)]
#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
pub(crate) fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// Sun FDLIBM-compatible `atan2` matching Java 8 `Math.atan2` / `StrictMath.atan2`
/// bit-for-bit across Linux and Windows x86-64.
#[allow(dead_code)]
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

#[cfg(test)]
mod tests {
    use super::{atan2, cos, exp, log, log10, sin};

    #[test]
    fn log10_handles_special_values_and_matches_temurin_bits() {
        assert_eq!(log10(0.0), f64::NEG_INFINITY);
        assert_eq!(log10(-0.0), f64::NEG_INFINITY);
        assert!(log10(-1.0).is_nan());
        assert!(log10(f64::NAN).is_nan());
        assert_eq!(log10(f64::INFINITY), f64::INFINITY);
        assert_eq!(log10(1.0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(log10(10.0).to_bits(), 1.0_f64.to_bits());

        assert!(exp(f64::NAN).is_nan());
        assert_eq!(exp(0.0).to_bits(), 1.0_f64.to_bits());
        assert_eq!(exp(f64::INFINITY), f64::INFINITY);
        assert_eq!(exp(f64::NEG_INFINITY), 0.0);
        assert!(sin(f64::NAN).is_nan());
        assert!(sin(f64::INFINITY).is_nan());
        assert!(cos(f64::NAN).is_nan());
        assert!(cos(f64::NEG_INFINITY).is_nan());
        // Witness where glibc atan2 differs by 1 ULP from Java 8 Math.atan2 / StrictMath.atan2.
        assert_eq!(
            atan2(-0.8371641520707249, 0.7545125357981337).to_bits(),
            0xbfea_cafd_3c7b_ea75_u64
        );
        assert_eq!(atan2(0.0, -0.0).to_bits(), 0x4009_21fb_5444_2d18_u64);
        assert_eq!(atan2(-0.0, -0.0).to_bits(), 0xc009_21fb_5444_2d18_u64);

        #[cfg(all(
            any(target_os = "linux", target_os = "windows"),
            target_arch = "x86_64"
        ))]
        {
            assert_eq!(log(1.0625).to_bits(), 0x3faf_0a30_c011_62a6_u64);
            // Inputs where Temurin 8 Math.log10 (x87 fldlg2+fyl2x) differs by 1 ULP from StrictMath/libm.
            for (input_bits, temurin_bits) in [
                (0x3ff1_1967_9290_9c56_u64, 0x3f9d_8c9f_0aa9_ad09_u64),
                (0x3ff1_b5bd_8ea8_0fa2_u64, 0x3fa6_93d7_f13c_efe1_u64),
                (0x3ff2_5213_8abf_82ee_u64, 0x3fae_1da6_764f_2286_u64),
            ] {
                assert_eq!(log10(f64::from_bits(input_bits)).to_bits(), temurin_bits);
            }
            // Inputs where Temurin 8 Math.exp differs from glibc or StrictMath.
            for (input_bits, temurin_bits) in [
                (0x3ffb_080e_0219_ea4a_u64, 0x4015_aa96_983c_50c0_u64),
                (0x4021_51da_712b_d04a_u64, 0x40b6_86c8_8216_56f3_u64),
                (0xbff3_3333_3333_3333_u64, 0x3fd3_46c4_167a_12df_u64),
                (0x4086_2e42_fefa_39ef_u64, 0x7fef_ffff_ffff_ff2a_u64),
                (0x4086_2e42_fefa_39f0_u64, 0x7ff0_0000_0000_0000_u64),
                (0xc087_4910_d52d_3051_u64, 0x0000_0000_0000_0001_u64),
                (0xc087_4910_d52d_3052_u64, 0x0000_0000_0000_0000_u64),
            ] {
                assert_eq!(exp(f64::from_bits(input_bits)).to_bits(), temurin_bits);
            }
            // Inputs where Temurin 8 Math.sin/cos differ from musl libm or StrictMath.
            assert_eq!(sin(0.7).to_bits(), 0x3fe4_9d6e_6946_19b8_u64);
            assert_eq!(cos(0.7).to_bits(), 0x3fe8_7996_529f_9d93_u64);
            assert_eq!(
                sin(std::f64::consts::FRAC_PI_4).to_bits(),
                0x3fe6_a09e_667f_3bcc_u64
            );
            assert_eq!(
                sin(f64::from_bits(0xbfe6_2d30_9c80_0018_u64)).to_bits(),
                0xbfe4_718b_d6f7_0ca9_u64
            );
            assert_eq!(
                cos(f64::from_bits(0x4008_612d_3034_c6e2_u64)).to_bits(),
                0xbfef_dbb9_65a1_b962_u64
            );
            assert_eq!(
                cos(f64::from_bits(0xc00a_23d4_a812_bd9a_u64)).to_bits(),
                0xbfef_bf28_6d2a_8c00_u64
            );
            assert_eq!(
                cos(f64::from_bits(0xc00b_5e4c_e1e3_4eb9_u64)).to_bits(),
                0xbfee_c234_6276_1c1c_u64
            );
            assert_eq!(
                sin(f64::from_bits(0x3ff4_c4c7_ce94_cf19_u64)).to_bits(),
                0x3fee_d129_c1c0_f0e0_u64
            );
            assert_eq!(
                sin(f64::from_bits(0xc002_4b50_6a5d_2666_u64)).to_bits(),
                0xbfe8_2477_a901_8014_u64
            );
            assert_eq!(
                cos(f64::from_bits(0x4006_d700_deb7_572d_u64)).to_bits(),
                0xbfee_b1d4_216a_c2ec_u64
            );
        }
    }
}
