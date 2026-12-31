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

#[cfg(test)]
mod tests {
    use super::{log, log10};

    #[test]
    fn log10_handles_special_values_and_matches_temurin_bits() {
        assert_eq!(log10(0.0), f64::NEG_INFINITY);
        assert_eq!(log10(-0.0), f64::NEG_INFINITY);
        assert!(log10(-1.0).is_nan());
        assert!(log10(f64::NAN).is_nan());
        assert_eq!(log10(f64::INFINITY), f64::INFINITY);
        assert_eq!(log10(1.0).to_bits(), 0.0_f64.to_bits());
        assert_eq!(log10(10.0).to_bits(), 1.0_f64.to_bits());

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
        }
    }
}
