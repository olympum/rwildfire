// SPDX-License-Identifier: GPL-3.0-or-later

// Math.pow(x, 0.5) on Temurin 8 x86-64 uses x87, including when
// interpreted. StrictMath.pow and hardware sqrt are not equivalent to it.
// See HotSpot MacroAssembler::fast_pow at adoptium/jdk8u 211b90e67931.
#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
pub(crate) fn half_power(x: f64) -> f64 {
    if !(x > 0.0 && x.is_finite()) {
        return if x == 0.0 { 0.0 } else { x.sqrt() };
    }
    let mut result = 0.0;
    let mut env = [0_u32; 7];
    let control = 0x037f_u16;
    let exponent = 0.5_f64;
    // SAFETY: operands point to appropriately sized live storage. The
    // x86-64 ABI leaves the x87 stack empty; maximum depth is three and
    // all pushes are popped. Restore control and status before returning.
    unsafe {
        core::arch::asm!(
            "fnstenv [{env}]",
            "fldcw [{control}]",
            "fld qword ptr [{exponent}]",
            "fld qword ptr [{input}]",
            "fyl2x",
            "fld st(0)",
            "frndint",
            "fsub st(1), st(0)",
            "fxch st(1)",
            "f2xm1",
            "fld1",
            "faddp st(1), st(0)",
            // Scaling by the integral exponent in ST(1) is exact here:
            // the exponent of a finite positive input's root is bounded.
            "fscale",
            "fstp qword ptr [{output}]",
            "fstp st(0)",
            "fldenv [{env}]",
            env = in(reg) env.as_mut_ptr(),
            control = in(reg) &control,
            exponent = in(reg) &exponent,
            input = in(reg) &x,
            output = in(reg) &mut result,
            options(nostack, preserves_flags),
        );
    }
    result
}
