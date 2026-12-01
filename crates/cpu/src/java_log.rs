// SPDX-License-Identifier: GPL-3.0-or-later

// Temurin 8's x86-64 Math.log uses the x87 logarithm, not the ODK
// implementation used by its variation power functions.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) use crate::fast_pow::log;
