// SPDX-License-Identifier: GPL-3.0-or-later
// Safe MathLib formula parser/evaluator and JWildfire 9.20 ParPlot2DWFFunc
// preset table adapted from JWildfire 9.20 ParPlot2DWFFunc,
// ParPlot2DWFFuncPresets, MathLib, and odk.lang.FastMath (Andreas Maschke,
// LGPL-2.1-or-later; Jafama Apache-2.0). See NOTICE.md.

pub(crate) const MAX_FORMULA_BYTES: usize = 4096;
const MAX_EXPR_DEPTH: usize = 64;
const MAX_OPS: usize = 512;
const MAX_STACK: usize = 64;
pub(crate) const MAX_SCENE_PLOT_OPS: usize = 2048;

#[derive(Clone, Copy, Debug)]
enum Op {
    PushConst(f64),
    PushVar0,
    PushVar1,
    PushParam(u8),
    Neg,
    Add,
    Sub,
    Mul,
    Div,
    Sin,
    Cos,
    Tan,
    Sqrt,
    Exp,
    Log,
    Log10,
    Sinh,
    Cosh,
    Acos,
    Atan,
    Sqr,
    Fabs,
    Trunc,
    Frac,
    Rint,
    Pow,
    Atan2,
    Fmod,
    Min,
    Max,
}

#[derive(Clone, Debug)]
pub(crate) struct CompiledFormula {
    ops: Vec<Op>,
    /// Bitmask of referenced `param_a..param_f` (bits 0..=5).
    pub(crate) used_params: u8,
}

impl CompiledFormula {
    pub(crate) fn compile(source: &str, var0: &str, var1: &str) -> Result<Self, String> {
        if source.len() > MAX_FORMULA_BYTES {
            return Err("plot formula exceeds maximum length".into());
        }
        if !source.is_ascii() {
            return Err("plot formula contains non-ASCII characters".into());
        }
        let mut parser = Parser {
            bytes: source.as_bytes(),
            pos: 0,
            var0,
            var1,
            ops: Vec::new(),
            used_params: 0,
            depth: 0,
        };
        let ty = parser.parse_additive()?;
        parser.skip_ws();
        if parser.pos != parser.bytes.len() {
            return Err("unexpected trailing token in plot formula".into());
        }
        if let ExprType::Int(v) = ty {
            parser.push_op(Op::PushConst(f64::from(v)))?;
        }
        verify_stack_depth(&parser.ops)?;
        Ok(Self {
            ops: parser.ops,
            used_params: parser.used_params,
        })
    }

    pub(crate) fn op_count(&self) -> usize {
        self.ops.len()
    }

    pub(crate) fn eval(&self, var0: f64, var1: f64, params: &[f64; 6]) -> f64 {
        let mut stack = [0.0_f64; MAX_STACK];
        let mut sp = 0_usize;
        for &op in &self.ops {
            match op {
                Op::PushConst(v) => {
                    stack[sp] = v;
                    sp += 1;
                }
                Op::PushVar0 => {
                    stack[sp] = var0;
                    sp += 1;
                }
                Op::PushVar1 => {
                    stack[sp] = var1;
                    sp += 1;
                }
                Op::PushParam(idx) => {
                    stack[sp] = params[idx as usize];
                    sp += 1;
                }
                Op::Neg => stack[sp - 1] = -stack[sp - 1],
                Op::Add => {
                    sp -= 1;
                    stack[sp - 1] += stack[sp];
                }
                Op::Sub => {
                    sp -= 1;
                    stack[sp - 1] -= stack[sp];
                }
                Op::Mul => {
                    sp -= 1;
                    stack[sp - 1] *= stack[sp];
                }
                Op::Div => {
                    sp -= 1;
                    stack[sp - 1] /= stack[sp];
                }
                Op::Sin => stack[sp - 1] = crate::fast_sin::sin(stack[sp - 1]),
                Op::Cos => stack[sp - 1] = crate::fast_sin::cos(stack[sp - 1]),
                Op::Tan => stack[sp - 1] = crate::fast_tan::tan(stack[sp - 1]),
                Op::Sqrt => stack[sp - 1] = crate::fast_sqrt::sqrt(stack[sp - 1]),
                Op::Exp => stack[sp - 1] = crate::fast_ejulia::exp(stack[sp - 1]),
                Op::Log => {
                    let v = stack[sp - 1];
                    stack[sp - 1] = if v.is_nan() || v < 0.0 {
                        f64::NAN
                    } else if v == 0.0 {
                        f64::NEG_INFINITY
                    } else if v == f64::INFINITY {
                        f64::INFINITY
                    } else {
                        crate::java_log::log(v)
                    };
                }
                Op::Log10 => {
                    let v = stack[sp - 1];
                    stack[sp - 1] = if v.is_nan() || v < 0.0 {
                        f64::NAN
                    } else if v == 0.0 {
                        f64::NEG_INFINITY
                    } else if v == f64::INFINITY {
                        f64::INFINITY
                    } else {
                        crate::java_log::log10(v)
                    };
                }
                Op::Sinh => stack[sp - 1] = crate::fast_ejulia::sinh(stack[sp - 1]),
                Op::Cosh => stack[sp - 1] = crate::fast_ejulia::cosh(stack[sp - 1]),
                Op::Acos => stack[sp - 1] = crate::fast_ejulia::acos(stack[sp - 1]),
                Op::Atan => stack[sp - 1] = crate::fast_atan::atan(stack[sp - 1]),
                Op::Sqr => {
                    let v = stack[sp - 1];
                    stack[sp - 1] = v * v;
                }
                Op::Fabs => stack[sp - 1] = stack[sp - 1].abs(),
                Op::Trunc => {
                    let v = stack[sp - 1];
                    stack[sp - 1] = if v < 0.0 { v.ceil() } else { v.floor() };
                }
                Op::Frac => {
                    let v = stack[sp - 1];
                    let t = if v < 0.0 { v.ceil() } else { v.floor() };
                    stack[sp - 1] = v - t;
                }
                Op::Rint => stack[sp - 1] = stack[sp - 1].round_ties_even(),
                Op::Pow => {
                    sp -= 1;
                    stack[sp - 1] = fast_math_pow(stack[sp - 1], stack[sp]);
                }
                Op::Atan2 => {
                    sp -= 1;
                    stack[sp - 1] = crate::fast_atan::atan2(stack[sp - 1], stack[sp]);
                }
                Op::Fmod => {
                    sp -= 1;
                    stack[sp - 1] %= stack[sp];
                }
                Op::Min => {
                    sp -= 1;
                    stack[sp - 1] = java_min(stack[sp - 1], stack[sp]);
                }
                Op::Max => {
                    sp -= 1;
                    stack[sp - 1] = java_max(stack[sp - 1], stack[sp]);
                }
            }
        }
        stack[0]
    }
}

/// Exact port of Java `Math.min(double, double)` (preserves NaN and signed zero).
#[inline]
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && b.is_sign_negative() {
        return b;
    }
    if a <= b {
        a
    } else {
        b
    }
}

/// Exact port of Java `Math.max(double, double)` (preserves NaN and signed zero).
#[inline]
fn java_max(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 && a.is_sign_negative() {
        return b;
    }
    if a >= b {
        a
    } else {
        b
    }
}

/// Exact port of `odk.lang.FastMath.pow(double, double)` used by `MathLib.pow`.
pub(crate) fn fast_math_pow(value: f64, power: f64) -> f64 {
    const TWO_POW_52: f64 = 4503599627370496.0;
    if power == 0.0 {
        return 1.0;
    }
    if power == 1.0 {
        return value;
    }
    if power == 2.0 {
        return value * value;
    }
    if value <= 0.0 || value.is_nan() {
        let int_parity = if power.abs() >= TWO_POW_52 * 2.0 {
            1_i32
        } else if power.abs() <= 2_147_483_647.0 {
            let p = power as i32;
            if power == f64::from(p) {
                if (p & 1) == 0 {
                    1
                } else {
                    -1
                }
            } else {
                0
            }
        } else {
            let p = power as i64;
            if power == p as f64 {
                if (p & 1) == 0 {
                    1
                } else {
                    -1
                }
            } else if power.is_nan() {
                return f64::NAN;
            } else {
                0
            }
        };
        if value == 0.0 {
            if power < 0.0 {
                return if int_parity < 0 {
                    1.0 / value
                } else {
                    f64::INFINITY
                };
            }
            return if int_parity < 0 { value } else { 0.0 };
        }
        if value == f64::NEG_INFINITY {
            return if int_parity < 0 {
                if power < 0.0 {
                    -0.0
                } else {
                    f64::NEG_INFINITY
                }
            } else if power < 0.0 {
                0.0
            } else {
                f64::INFINITY
            };
        }
        return if int_parity != 0 {
            f64::from(int_parity) * crate::fast_ejulia::exp(power * crate::fast_pow::log(-value))
        } else {
            f64::NAN
        };
    }
    crate::fast_ejulia::exp(power * crate::fast_pow::log(value))
}

fn verify_stack_depth(ops: &[Op]) -> Result<(), String> {
    let mut depth = 0_usize;
    for &op in ops {
        match op {
            Op::PushConst(_) | Op::PushVar0 | Op::PushVar1 | Op::PushParam(_) => {
                depth += 1;
                if depth > MAX_STACK {
                    return Err("plot formula exceeds evaluation stack limit".into());
                }
            }
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Pow
            | Op::Atan2
            | Op::Fmod
            | Op::Min
            | Op::Max => {
                if depth < 2 {
                    return Err("invalid plot formula stack state".into());
                }
                depth -= 1;
            }
            Op::Neg
            | Op::Sin
            | Op::Cos
            | Op::Tan
            | Op::Sqrt
            | Op::Exp
            | Op::Log
            | Op::Log10
            | Op::Sinh
            | Op::Cosh
            | Op::Acos
            | Op::Atan
            | Op::Sqr
            | Op::Fabs
            | Op::Trunc
            | Op::Frac
            | Op::Rint => {
                if depth < 1 {
                    return Err("invalid plot formula stack state".into());
                }
            }
        }
    }
    if depth != 1 {
        return Err("invalid plot formula final stack depth".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum ExprType {
    /// Java `int` constant expression (not yet emitted into `ops`).
    Int(i32),
    /// Java `double` expression (already emitted onto the evaluation stack).
    Double,
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    var0: &'a str,
    var1: &'a str,
    ops: Vec<Op>,
    used_params: u8,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn push_op(&mut self, op: Op) -> Result<(), String> {
        if self.ops.len() >= MAX_OPS {
            return Err("plot formula exceeds operation limit".into());
        }
        self.ops.push(op);
        Ok(())
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_EXPR_DEPTH {
            return Err("plot formula exceeds nesting depth limit".into());
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn parse_additive(&mut self) -> Result<ExprType, String> {
        self.enter()?;
        let mut lhs = self.parse_multiplicative()?;
        loop {
            self.skip_ws();
            let op_byte = match self.peek() {
                Some(b @ (b'+' | b'-')) => {
                    if self.bytes.get(self.pos + 1) == Some(&b) {
                        return Err(
                            "increment/decrement operators are not supported in plot formulas"
                                .into(),
                        );
                    }
                    self.pos += 1;
                    b
                }
                _ => break,
            };
            let rhs_start = self.ops.len();
            let rhs = self.parse_multiplicative()?;
            lhs = match (lhs, rhs) {
                (ExprType::Int(a), ExprType::Int(b)) => {
                    let v = if op_byte == b'+' {
                        a.wrapping_add(b)
                    } else {
                        a.wrapping_sub(b)
                    };
                    ExprType::Int(v)
                }
                (ExprType::Int(a), ExprType::Double) => {
                    if self.ops.len() >= MAX_OPS {
                        return Err("plot formula exceeds operation limit".into());
                    }
                    self.ops.insert(rhs_start, Op::PushConst(f64::from(a)));
                    self.push_op(if op_byte == b'+' { Op::Add } else { Op::Sub })?;
                    ExprType::Double
                }
                (ExprType::Double, ExprType::Int(b)) => {
                    self.push_op(Op::PushConst(f64::from(b)))?;
                    self.push_op(if op_byte == b'+' { Op::Add } else { Op::Sub })?;
                    ExprType::Double
                }
                (ExprType::Double, ExprType::Double) => {
                    self.push_op(if op_byte == b'+' { Op::Add } else { Op::Sub })?;
                    ExprType::Double
                }
            };
        }
        self.leave();
        Ok(lhs)
    }

    fn parse_multiplicative(&mut self) -> Result<ExprType, String> {
        self.enter()?;
        let mut lhs = self.parse_unary()?;
        loop {
            self.skip_ws();
            let op_byte = match self.peek() {
                Some(b @ (b'*' | b'/')) => {
                    if b == b'/' && matches!(self.bytes.get(self.pos + 1), Some(b'/' | b'*')) {
                        return Err("comments are not supported in plot formulas".into());
                    }
                    self.pos += 1;
                    b
                }
                _ => break,
            };
            let rhs_start = self.ops.len();
            let rhs = self.parse_unary()?;
            lhs = match (lhs, rhs) {
                (ExprType::Int(a), ExprType::Int(b)) => {
                    let v = if op_byte == b'*' {
                        a.wrapping_mul(b)
                    } else {
                        if b == 0 {
                            return Err("integer division by zero in plot formula".into());
                        }
                        a.wrapping_div(b)
                    };
                    ExprType::Int(v)
                }
                (ExprType::Int(a), ExprType::Double) => {
                    if self.ops.len() >= MAX_OPS {
                        return Err("plot formula exceeds operation limit".into());
                    }
                    self.ops.insert(rhs_start, Op::PushConst(f64::from(a)));
                    self.push_op(if op_byte == b'*' { Op::Mul } else { Op::Div })?;
                    ExprType::Double
                }
                (ExprType::Double, ExprType::Int(b)) => {
                    self.push_op(Op::PushConst(f64::from(b)))?;
                    self.push_op(if op_byte == b'*' { Op::Mul } else { Op::Div })?;
                    ExprType::Double
                }
                (ExprType::Double, ExprType::Double) => {
                    self.push_op(if op_byte == b'*' { Op::Mul } else { Op::Div })?;
                    ExprType::Double
                }
            };
        }
        self.leave();
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<ExprType, String> {
        self.enter()?;
        self.skip_ws();
        let res = match self.peek() {
            Some(b'+') => {
                if self.bytes.get(self.pos + 1) == Some(&b'+') {
                    return Err(
                        "increment/decrement operators are not supported in plot formulas".into(),
                    );
                }
                self.pos += 1;
                self.parse_unary()?
            }
            Some(b'-') => {
                if self.bytes.get(self.pos + 1) == Some(&b'-') {
                    return Err(
                        "increment/decrement operators are not supported in plot formulas".into(),
                    );
                }
                self.pos += 1;
                self.skip_ws();
                // Special Java rule: `-2147483648` is a valid `int` literal.
                if let Some(v) = self.try_parse_neg_i32_min() {
                    ExprType::Int(v)
                } else {
                    match self.parse_unary()? {
                        ExprType::Int(v) => ExprType::Int(v.wrapping_neg()),
                        ExprType::Double => {
                            self.push_op(Op::Neg)?;
                            ExprType::Double
                        }
                    }
                }
            }
            _ => self.parse_primary()?,
        };
        self.leave();
        Ok(res)
    }

    fn try_parse_neg_i32_min(&mut self) -> Option<i32> {
        const MIN_STR: &[u8] = b"2147483648";
        if self.bytes[self.pos..].starts_with(MIN_STR) {
            let after = self.pos + MIN_STR.len();
            let next = self.bytes.get(after).copied();
            if !matches!(
                next,
                Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'd' | b'D' | b'f' | b'F' | b'l' | b'L')
            ) {
                self.pos = after;
                return Some(i32::MIN);
            }
        }
        None
    }

    fn parse_primary(&mut self) -> Result<ExprType, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_additive()?;
                self.skip_ws();
                if self.peek() != Some(b')') {
                    return Err("unclosed parenthesis in plot formula".into());
                }
                self.pos += 1;
                Ok(inner)
            }
            Some(b'0'..=b'9' | b'.') => self.parse_number(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'_') => self.parse_ident_or_call(),
            _ => Err("unexpected token in plot formula".into()),
        }
    }

    fn parse_number(&mut self) -> Result<ExprType, String> {
        let start = self.pos;
        let mut has_digits = false;
        let mut has_dot = false;
        let mut has_exp = false;
        let mut is_float = false;
        while let Some(b'0'..=b'9') = self.peek() {
            has_digits = true;
            self.pos += 1;
        }
        let int_end = self.pos;
        if self.peek() == Some(b'.') {
            has_dot = true;
            is_float = true;
            self.pos += 1;
            while let Some(b'0'..=b'9') = self.peek() {
                has_digits = true;
                self.pos += 1;
            }
        }
        let mantissa_end = self.pos;
        if !has_digits {
            return Err("invalid numeric literal in plot formula".into());
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            has_exp = true;
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return Err("missing exponent digits in plot formula".into());
            }
        }
        let num_end = self.pos;
        let mut has_double_suffix = false;
        if let Some(suffix) = self.peek() {
            match suffix {
                b'd' | b'D' => {
                    has_double_suffix = true;
                    is_float = true;
                    self.pos += 1;
                }
                b'f' | b'F' | b'l' | b'L' | b'x' | b'X' | b'b' | b'B' => {
                    return Err("unsupported numeric literal suffix in plot formula".into());
                }
                _ => {}
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..num_end])
            .map_err(|_| String::from("invalid UTF-8 in plot formula"))?;
        if is_float {
            let int_part = &self.bytes[start..int_end];
            // Match bundled Janino: reject leading-zero non-decimal forms (`01d`, `01e2`, `0e0`).
            if !has_dot
                && int_part.first() == Some(&b'0')
                && (int_part.len() > 1 || has_exp || has_double_suffix)
            {
                return Err(format!("unsupported leading-zero float literal: {text}"));
            }
            let value = text
                .parse::<f64>()
                .map_err(|_| format!("invalid float literal in plot formula: {text}"))?;
            if !value.is_finite() {
                return Err(format!("non-finite float literal in plot formula: {text}"));
            }
            let nonzero_mantissa = self.bytes[start..mantissa_end]
                .iter()
                .any(|b| matches!(b, b'1'..=b'9'));
            if value == 0.0 && nonzero_mantissa {
                return Err(format!("floating-point literal underflow: {text}"));
            }
            self.push_op(Op::PushConst(value))?;
            Ok(ExprType::Double)
        } else {
            // Reject octal literals (`010`, `07`) so we never disagree with Java radix rules.
            if text.len() > 1 && text.starts_with('0') {
                return Err(format!("unsupported leading-zero integer literal: {text}"));
            }
            let value = text
                .parse::<i32>()
                .map_err(|_| format!("integer literal out of Java int range: {text}"))?;
            Ok(ExprType::Int(value))
        }
    }

    fn parse_ident_or_call(&mut self) -> Result<ExprType, String> {
        let start = self.pos;
        while matches!(
            self.peek(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_')
        ) {
            self.pos += 1;
        }
        let ident = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("invalid identifier in plot formula"))?;
        self.skip_ws();
        if self.peek() == Some(b'(') {
            self.pos += 1;
            return self.parse_call(ident);
        }
        if ident == self.var0 {
            self.push_op(Op::PushVar0)?;
            return Ok(ExprType::Double);
        }
        if ident == self.var1 {
            self.push_op(Op::PushVar1)?;
            return Ok(ExprType::Double);
        }
        match ident {
            "param_a" => {
                self.used_params |= 1 << 0;
                self.push_op(Op::PushParam(0))?;
            }
            "param_b" => {
                self.used_params |= 1 << 1;
                self.push_op(Op::PushParam(1))?;
            }
            "param_c" => {
                self.used_params |= 1 << 2;
                self.push_op(Op::PushParam(2))?;
            }
            "param_d" => {
                self.used_params |= 1 << 3;
                self.push_op(Op::PushParam(3))?;
            }
            "param_e" => {
                self.used_params |= 1 << 4;
                self.push_op(Op::PushParam(4))?;
            }
            "param_f" => {
                self.used_params |= 1 << 5;
                self.push_op(Op::PushParam(5))?;
            }
            "pi" | "M_PI" => self.push_op(Op::PushConst(std::f64::consts::PI))?,
            "M_PI_2" => self.push_op(Op::PushConst(std::f64::consts::PI * 0.5))?,
            "M_PI_4" => self.push_op(Op::PushConst(std::f64::consts::PI * 0.25))?,
            "M_1_PI" => self.push_op(Op::PushConst(1.0 / std::f64::consts::PI))?,
            "M_2_PI" => self.push_op(Op::PushConst(2.0 / std::f64::consts::PI))?,
            "M_2PI" => self.push_op(Op::PushConst(2.0 * std::f64::consts::PI))?,
            "M_1_2PI" => self.push_op(Op::PushConst((1.0 / std::f64::consts::PI) / 2.0))?,
            "M_SQRT2" => self.push_op(Op::PushConst(2.0_f64.sqrt()))?,
            "M_E" => self.push_op(Op::PushConst(std::f64::consts::E))?,
            "M_LOG2E" => self.push_op(Op::PushConst(std::f64::consts::LOG2_E))?,
            "EPSILON" => self.push_op(Op::PushConst(1.0e-8))?,
            "SMALL_EPSILON" => self.push_op(Op::PushConst(1.0e-300))?,
            _ => return Err(format!("unsupported plot formula identifier: {ident}")),
        }
        Ok(ExprType::Double)
    }

    fn parse_call(&mut self, name: &str) -> Result<ExprType, String> {
        let (op, expected_arity) = match name {
            "sin" => (Op::Sin, 1),
            "cos" => (Op::Cos, 1),
            "tan" => (Op::Tan, 1),
            "sqrt" => (Op::Sqrt, 1),
            "exp" => (Op::Exp, 1),
            "log" => (Op::Log, 1),
            "log10" => (Op::Log10, 1),
            "sinh" => (Op::Sinh, 1),
            "cosh" => (Op::Cosh, 1),
            "acos" => (Op::Acos, 1),
            "atan" => (Op::Atan, 1),
            "sqr" => (Op::Sqr, 1),
            "fabs" => (Op::Fabs, 1),
            "trunc" => (Op::Trunc, 1),
            "frac" => (Op::Frac, 1),
            "rint" => (Op::Rint, 1),
            "pow" => (Op::Pow, 2),
            "atan2" => (Op::Atan2, 2),
            "fmod" => (Op::Fmod, 2),
            "min" => (Op::Min, 2),
            "max" => (Op::Max, 2),
            _ => return Err(format!("unsupported plot formula function: {name}")),
        };
        for arg_idx in 0..expected_arity {
            if arg_idx > 0 {
                self.skip_ws();
                if self.peek() != Some(b',') {
                    return Err(format!("expected comma in {name}(...)"));
                }
                self.pos += 1;
            }
            if let ExprType::Int(v) = self.parse_additive()? {
                self.push_op(Op::PushConst(f64::from(v)))?;
            }
        }
        self.skip_ws();
        if self.peek() != Some(b')') {
            return Err(format!("expected closing parenthesis in {name}(...)"));
        }
        self.pos += 1;
        self.push_op(op)?;
        Ok(ExprType::Double)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ParPlot2dPreset {
    pub(crate) xformula: &'static str,
    pub(crate) yformula: &'static str,
    pub(crate) zformula: &'static str,
    pub(crate) umin: f64,
    pub(crate) umax: f64,
    pub(crate) vmin: f64,
    pub(crate) vmax: f64,
    pub(crate) params: [f64; 6],
}

const DEFAULT_PARPLOT2D_PRESET: ParPlot2dPreset = ParPlot2dPreset {
    xformula: "u",
    yformula: "0.0",
    zformula: "v",
    umin: f64::from_bits(0xbff0000000000000),
    umax: f64::from_bits(0x3ff0000000000000),
    vmin: f64::from_bits(0xbff0000000000000),
    vmax: f64::from_bits(0x3ff0000000000000),
    params: [0.0; 6],
};

// All 47 presets (0..=46) from JWildfire 9.20 `parplot2d_wf_presets.txt`
// with exact IEEE-754 bounds and parameter bits from `ParPlot2DWFFuncPresets`.
const PARPLOT2D_PRESETS: &[ParPlot2dPreset] = &[
    // 0
    ParPlot2dPreset {
        xformula: "cos(u)*(4.0+cos(v))",
        yformula: "sin(u)*(4.0+cos(v))",
        zformula: "4.0*sin(2.0*u)+sin(v)*(1.2-sin(v))",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 1
    ParPlot2dPreset {
        xformula: "cos(v)*sin(2*u)",
        yformula: "sin(v)*sin(2*u)",
        zformula: "sin(2*v)*sqr((cos(u)))",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 2
    ParPlot2dPreset {
        xformula: "cos(u)*(exp(u/10.0)-1)*(cos(v)+0.8)",
        yformula: "sin(u)*(exp(u/10.0)-1)*(cos(v)+0.8)",
        zformula: "(exp(u/10.0)-1)*sin(v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x402f6a7a2955385e),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 3
    ParPlot2dPreset {
        xformula: "cos(v)*(2.0+sin(u+v/3.0))",
        yformula: "sin(v)*(2.0+sin(u+v/3.0))",
        zformula: "cos(u+v/3.0)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 4
    ParPlot2dPreset {
        xformula: "cos(u)*(2.0+cos(v))",
        yformula: "sin(u)*(2.0+cos(v))",
        zformula: "(u-2.0*pi)+sin(v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x402921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 5
    ParPlot2dPreset {
        xformula: "u*cos(v)",
        yformula: "u*sin(v)",
        zformula: "sqr(cos(4.0*u))*exp(0-u)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 6
    ParPlot2dPreset {
        xformula: "cos(u)*(2.0+sqr(cos(u/2.0))*sin(v))",
        yformula: "sin(u)*(2.0+sqr(cos(u/2.0))*sin(v))",
        zformula: "sqr(cos(u/2.0))*cos(v)",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 7
    ParPlot2dPreset {
        xformula: "cos(u)*(4.0+cos(v))",
        yformula: "sin(u)*(4.0+cos(v))",
        zformula: "3.0*sin(u)+(sin(3.0*v)*(1.2+sin(3.0*v)))",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 8
    ParPlot2dPreset {
        xformula: "u*cos(v)",
        yformula: "v*cos(u)",
        zformula: "u*v*sin(u)*sin(v)",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 9
    ParPlot2dPreset {
        xformula: "cos(u)*sin(v*v*v/(pi*pi))",
        yformula: "sin(u)*sin(v)",
        zformula: "cos(v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 10
    ParPlot2dPreset {
        xformula: "cos(u)*((cos(3.0*u)+2.0)*sin(v)+0.5)",
        yformula: "sin(u)*((cos(3.0*u)+2)*sin(v)+0.5)",
        zformula: "(cos(3.0*u)+2.0)*cos(v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 11
    ParPlot2dPreset {
        xformula: "sin(u)*sin(v)+0.05*cos(20.0*v)",
        yformula: "cos(u)*sin(v)+0.05*cos(20.0*u)",
        zformula: "cos(v)",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 12
    ParPlot2dPreset {
        xformula: "2.0*(1.0-exp(u/(6.0*pi)))*cos(u)*sqr(cos(v/2.0))",
        yformula: "2.0*(-1.0+exp(u/(6.0*pi)))*sin(u)*sqr(cos(v/2.0))",
        zformula: "1.0-exp(u/(3.0*pi))-sin(v)+exp(u/(6.0*pi))*sin(v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4032d97c7f3321d2),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 13
    ParPlot2dPreset {
        xformula: "(6.0+2.0*cos(u*v))*cos(u)",
        yformula: "(6.0+2.0*cos(u*v))*sin(u)",
        zformula: "(2.0*u+2.0*sin(u*v))",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4032d97c7f3321d2),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x4032d97c7f3321d2),
        params: [0.0; 6],
    },
    // 14
    ParPlot2dPreset {
        xformula: "(1.0+0.25*cos(75.0*u))*cos(u)",
        yformula: "(1.0+0.25*cos(75.0*u))*sin(u)",
        zformula: "u+sin(75.0*u)",
        umin: f64::from_bits(0xc01921fb54442d18),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0xc01921fb54442d18),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 15
    ParPlot2dPreset {
        xformula: "7.83*cos((v-pi)/2.0)*(cos(16.4*v))",
        yformula: "7.83*cos((v-pi)/2.0)*(sin(16.4*v))",
        zformula: "7.83*sin((v-pi)/2.0)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 16
    ParPlot2dPreset {
        xformula: "(2.0 + sin(7.0*u + 5.0*v))*cos(u)*sin(v)",
        yformula: "(2.0 + sin(7.0*u + 5.0*v))*sin(u)*sin(v)",
        zformula: "(2.0 + sin(7.0*u + 5.0*v))*cos(v)",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 17
    ParPlot2dPreset {
        xformula: "sin(u)*sin(v)",
        yformula: "cos(v)*cos(u)",
        zformula: "sin(sin(u)+cos(v))",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 18
    ParPlot2dPreset {
        xformula: "(2.0*v*cos(u))",
        yformula: "2.0*v*(sin(u))+v*fabs(cos(u))",
        zformula: "cos(3.0*v)*sin(3.0*v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4018000000000000),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x4018000000000000),
        params: [0.0; 6],
    },
    // 19
    ParPlot2dPreset {
        xformula: "v*sin(fabs(u))",
        yformula: "u*sin(fabs(v))",
        zformula: "u+fabs(sin(v*u))",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 20
    ParPlot2dPreset {
        xformula: "cos(u)*(6.0-(5.0/4.0+sin(3.0-v))*sin(v-3.0-u))",
        yformula: "(6.0-(5.0/4.0+sin(3.0*v))*sin(v-3.0*u))*sin(u)",
        zformula: "-cos(v-3.0*u)*(5.0/4.0+sin(3.0*v))",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 21
    ParPlot2dPreset {
        xformula: "(4.0+(sin(4.0*(v+2.0*u))+1.25)*cos(v))*cos(u)",
        yformula: "(4.0+(sin(4.0*(v+2.0*u))+1.25)*cos(v))*sin(u)",
        zformula: "((sin(4*(v+2.0*u))+1.25)*sin(v))",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 22
    ParPlot2dPreset {
        xformula: "u",
        yformula: "sin(v)*(u*u*u+2.0*u*u-2.0*u+2.0)/5.0",
        zformula: "cos(v)*(u*u*u+2.0*u*u-2.0*u+2.0)/5.0",
        umin: f64::from_bits(0xc002666666666666),
        umax: f64::from_bits(0x3ff4cccccccccccd),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 23
    ParPlot2dPreset {
        xformula: "-0.8*u+(2*0.75*cosh(0.5*u)*sinh(0.5*u))/(0.5*((sqrt(0.75)*sqr(cosh(0.5*u))) +sqr(0.5*sin(sqrt(0.75)*v))))",
        yformula: "(2.0*sqrt(0.75)*cosh(0.5*u)*(-(sqrt(0.75)*cos(v)*cos(sqrt(0.75)*v))-sin(v)*sin(sqrt(0.75)*v)))/(0.5*sqr((sqrt(0.75)*cosh(0.5*u)) +sqr(0.5*sin(sqrt(0.75)*v))))",
        zformula: "(2.0*sqrt(0.75)*cosh(0.5*u)*(-(sqrt(0.75)*sin(v)*cos(sqrt(0.75)*v))+cos(v)*sin(sqrt(0.75)*v)))/(0.5*sqr((sqrt(0.75)*cosh(0.5*u)) +sqr(0.5*sin(sqrt(0.75)*v))))",
        umin: f64::from_bits(0xc02e000000000000),
        umax: f64::from_bits(0x402e000000000000),
        vmin: f64::from_bits(0xc0388ccccccccccd),
        vmax: f64::from_bits(0x4036000000000000),
        params: [0.0; 6],
    },
    // 24
    ParPlot2dPreset {
        xformula: "cos(u+0)+0.06*sin(1*v)",
        yformula: "cos(15.0*u+0)-0.6*cos(1*v)",
        zformula: "sin(12.0*u+0)+0.06*sin(1*v)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0xbfe0000000000000),
        vmax: f64::from_bits(0x3fe0000000000000),
        params: [0.0; 6],
    },
    // 25
    ParPlot2dPreset {
        xformula: "(cos(2.0*u))/(sqrt(2.0)+sin(2.0*v))",
        yformula: "sin(2.0*u)/(sqrt(2.0)+sin(2.0*v))",
        zformula: "v/(sqrt(5.0)+cos(2.0*v))",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc008000000000000),
        vmax: f64::from_bits(0x4020000000000000),
        params: [0.0; 6],
    },
    // 26
    ParPlot2dPreset {
        xformula: "2.0*sin(3.0*u)/(2.0+cos(v))",
        yformula: "2.0*(sin(u)+2.0*sin(2.0*u))/(2.0+cos(v+2.0*pi/3.0))",
        zformula: "(cos(u)-2.0*cos(2.0*u))*(2.0+cos(v))*(2.0+cos(v+2.0*pi/3.0))/4.0",
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 27
    ParPlot2dPreset {
        xformula: "pow(1.2,u)*(1+cos(v))*cos(u)",
        yformula: "pow(1.2,u)*(1+cos(v))*sin(u)",
        zformula: "pow(1.2,u)*sin(v)-1.5*pow(1.2,u)",
        umin: f64::from_bits(0xc028000000000000),
        umax: f64::from_bits(0x4018000000000000),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 28
    ParPlot2dPreset {
        xformula: "u*cos(u)*(cos(v)+1)",
        yformula: "u*sin(u)*(cos(v)+1)",
        zformula: "u*sin(v)-((u+3.0)/8.0*pi)*u/3.0",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4034000000000000),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 29
    ParPlot2dPreset {
        xformula: "cos(u)*cos(v)+3.0*cos(u)*(1.5+sin(u*5.0/3.0)/2.0)",
        yformula: "sin(u)*cos(v)+3.0*sin(u)*(1.5+sin(u*5.0/3.0)/2.0)",
        zformula: "sin(v)+2*cos(u*5/3)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4034000000000000),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 30
    ParPlot2dPreset {
        xformula: "0.1*cos(u)",
        yformula: "-0.1*sin(u)",
        zformula: "v+0.1*sin(u)",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0xbfe0000000000000),
        vmax: f64::from_bits(0x3fe0000000000000),
        params: [0.0; 6],
    },
    // 31
    ParPlot2dPreset {
        xformula: "(u/(pi+pi))*(1.0-2.0*v*v)*cos(u)",
        yformula: "(u/(pi+pi))*(1.0-2.0*v*v)*sin(u)",
        zformula: "v",
        umin: f64::from_bits(0x3fe0c152454731ee),
        umax: f64::from_bits(0x401b3a259c71bb2e),
        vmin: f64::from_bits(0xbfe0000000000000),
        vmax: f64::from_bits(0x3fe0000000000000),
        params: [0.0; 6],
    },
    // 32
    ParPlot2dPreset {
        xformula: "(3.0+2.0*cos(v))*cos(u)",
        yformula: "(3.0+2.0*cos(v))*sin(u)",
        zformula: "u+2.0*sin(v)",
        umin: f64::from_bits(0xc02921fb53c8d4f1),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [0.0; 6],
    },
    // 33
    ParPlot2dPreset {
        xformula: "u+(1.0/10.0)*sin(10.0*v)",
        yformula: "((2.0*v)/3.0)*(1.2-(1.0/(1.0+u*u)))",
        zformula: "sin(pi*v)/(2.0*pi*v)",
        umin: f64::from_bits(0xc008000000000000),
        umax: f64::from_bits(0x4008000000000000),
        vmin: f64::from_bits(0xc00921fb54442d18),
        vmax: f64::from_bits(0x400921fb54442d18),
        params: [0.0; 6],
    },
    // 34
    ParPlot2dPreset {
        xformula: "(v/3.0)*cos(u-(pi+pi)/3.0)",
        yformula: "(v/3.0)*sin(u-(pi+pi)/3.0)",
        zformula: "u/10.0+(v*v)/2",
        umin: f64::from_bits(0xc01921fb54442d18),
        umax: f64::from_bits(0x401921fb54442d18),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x3fe0000000000000),
        params: [0.0; 6],
    },
    // 35
    ParPlot2dPreset {
        xformula: "u*cos(v)",
        yformula: "u*sin(v)",
        zformula: "exp(-u*u)*(sin(param_a*pi*(u))-u*cos(param_b*v))",
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4000000000000000),
        vmin: f64::from_bits(0x0000000000000000),
        vmax: f64::from_bits(0x401921fb54442d18),
        params: [
            f64::from_bits(0x4000000000000000),
            f64::from_bits(0x4014000000000000),
            0.0,
            0.0,
            0.0,
            0.0,
        ],
    },
    // 36
    ParPlot2dPreset {
        xformula: "u*param_a",
        yformula: "v*param_b",
        zformula: "u*param_c+v*param_d",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 1.0, 0.0, 0.0],
    },
    // 37
    ParPlot2dPreset {
        xformula: "u*param_a",
        yformula: "v*param_b",
        zformula: "sin(v*param_c)* param_d",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 1.0, 0.0, 0.0],
    },
    // 38
    ParPlot2dPreset {
        xformula: "cos(u*param_a)*sin(v*param_b)",
        yformula: "sin(u*param_c)*sin(v*param_d)",
        zformula: "sin(v*param_e)",
        umin: f64::from_bits(0xc00921fb5a7ed197),
        umax: f64::from_bits(0x400921fb5a7ed197),
        vmin: f64::from_bits(0xc00921fb5a7ed197),
        vmax: f64::from_bits(0x400921fb5a7ed197),
        params: [1.0, 1.0, 1.0, 1.0, 1.0, 0.0],
    },
    // 39
    ParPlot2dPreset {
        xformula: "cos(u*param_a)*sin(v*param_b)",
        yformula: "sin(u*param_c)*sin(v*param_d)",
        zformula: "cos(v*param_e)",
        umin: f64::from_bits(0xc00921fb5a7ed197),
        umax: f64::from_bits(0x400921fb5a7ed197),
        vmin: f64::from_bits(0xc00921fb5a7ed197),
        vmax: f64::from_bits(0x400921fb5a7ed197),
        params: [1.0, 1.0, 1.0, 1.0, 1.0, 0.0],
    },
    // 40
    ParPlot2dPreset {
        xformula: "u*cos(v*param_a)-u*param_b",
        yformula: "v*cos(u*param_c)-v*param_d",
        zformula: "u*v*sin(u*param_e)*sin(v*param_f)-u/v",
        umin: f64::from_bits(0xc00921fb5a7ed197),
        umax: f64::from_bits(0x400921fb5a7ed197),
        vmin: f64::from_bits(0xc00921fb5a7ed197),
        vmax: f64::from_bits(0x400921fb5a7ed197),
        params: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    },
    // 41
    ParPlot2dPreset {
        xformula: "cos(u*param_a)*sin(u*param_b)-u*param_c",
        yformula: "sin(u*param_d)*cos(v*param_e)-u*param_f",
        zformula: "cos(u)*sin(u)",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    },
    // 42
    ParPlot2dPreset {
        xformula: "cos(u*param_a)*sin(u*param_b)-u*param_c",
        yformula: "(v/param_d)*cos(u*param_e)-v*param_f",
        zformula: "cos(u)*sin(u)",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 3.0, 1.0, 1.0],
    },
    // 43
    ParPlot2dPreset {
        xformula: "cos(v*param_a)+sin(v*param_b)-u*param_c",
        yformula: "(v/param_d)*cos(u*param_e)-v*param_f",
        zformula: "cos(u)-sin(u)",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 3.0, 1.0, 1.0],
    },
    // 44
    ParPlot2dPreset {
        xformula: "cos(u*param_a)*sin(v*param_b)-u-v",
        yformula: "sin(v*param_c)*cos(v*param_d)-u*param_e",
        zformula: "cos(u*param_f)*sin(u*param_f)",
        umin: f64::from_bits(0xc022d97c7f2c85f0),
        umax: f64::from_bits(0x4022d97c7f2c85f0),
        vmin: f64::from_bits(0xc022d97c7f2c85f0),
        vmax: f64::from_bits(0x4022d97c7f2c85f0),
        params: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
    },
    // 45
    ParPlot2dPreset {
        xformula: "cos(u)*sin(u)-v",
        yformula: "(v/3)*cos(u)-v",
        zformula: "cos(u)*sin(u)",
        umin: f64::from_bits(0xc01921fb53c8d4f1),
        umax: f64::from_bits(0x401921fb53c8d4f1),
        vmin: f64::from_bits(0xc01921fb53c8d4f1),
        vmax: f64::from_bits(0x401921fb53c8d4f1),
        params: [0.0; 6],
    },
    // 46
    ParPlot2dPreset {
        xformula: "cos(u)*sin(v)+(u*v)",
        yformula: "sin(v)*cos(v)*(u+v)",
        zformula: "cos(u)*sin(u)",
        umin: f64::from_bits(0xc01921fb53c8d4f1),
        umax: f64::from_bits(0x401921fb53c8d4f1),
        vmin: f64::from_bits(0xc01921fb53c8d4f1),
        vmax: f64::from_bits(0x401921fb53c8d4f1),
        params: [0.0; 6],
    },
];

pub(crate) fn parplot2d_preset(id: i32) -> &'static ParPlot2dPreset {
    usize::try_from(id)
        .ok()
        .and_then(|idx| PARPLOT2D_PRESETS.get(idx))
        .unwrap_or(&DEFAULT_PARPLOT2D_PRESET)
}

#[derive(Clone, Copy)]
pub(crate) struct PolarPlot3dPreset {
    pub(crate) formula: &'static str,
    pub(crate) tmin: f64,
    pub(crate) tmax: f64,
    pub(crate) umin: f64,
    pub(crate) umax: f64,
    pub(crate) cylindrical: i32,
    pub(crate) params: [f64; 6],
}

const DEFAULT_POLARPLOT3D_PRESET: PolarPlot3dPreset = PolarPlot3dPreset {
    formula: "1.0",
    tmin: f64::from_bits(0xc00921f9f01b866e),
    tmax: f64::from_bits(0x400921f9f01b866e),
    umin: f64::from_bits(0x0000000000000000),
    umax: f64::from_bits(0x400921f9f01b866e),
    cylindrical: 0,
    params: [0.0; 6],
};

// All 10 presets (0..=9) from JWildfire 9.20 `polarplot3d_wf_presets.txt`.
const POLARPLOT3D_PRESETS: &[PolarPlot3dPreset] = &[
    // 0
    PolarPlot3dPreset {
        formula: "sin(param_a*u) + param_b",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        cylindrical: 0,
        params: [5.0, 2.0, 0.0, 0.0, 0.0, 0.0],
    },
    // 1
    PolarPlot3dPreset {
        formula: "sin(param_a*u) + param_b",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        cylindrical: 1,
        params: [5.0, 2.0, 0.0, 0.0, 0.0, 0.0],
    },
    // 2
    PolarPlot3dPreset {
        formula: "u",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4012cccccccccccd),
        cylindrical: 0,
        params: [0.0; 6],
    },
    // 3
    PolarPlot3dPreset {
        formula: "(sin(param_a*t) + cos(param_b*u)) + param_c",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xbff921fafc8b007a),
        umax: f64::from_bits(0x3ff921fafc8b007a),
        cylindrical: 0,
        params: [5.0, 6.0, 0.25, 0.0, 0.0, 0.0],
    },
    // 4
    PolarPlot3dPreset {
        formula: "(sin(param_a*t + param_b*u)) + param_c",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xbff921fafc8b007a),
        umax: f64::from_bits(0x3ff921fafc8b007a),
        cylindrical: 0,
        params: [5.0, 7.0, 0.0, 0.0, 0.0, 0.0],
    },
    // 5
    PolarPlot3dPreset {
        formula: "(sin(param_a*t + param_b*u)) + param_c",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xc008000000000000),
        umax: f64::from_bits(0x4008000000000000),
        cylindrical: 1,
        params: [4.0, 4.0, 1.0, 0.0, 0.0, 0.0],
    },
    // 6
    PolarPlot3dPreset {
        formula: "sin(param_a*t)+param_b*u",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xc000000000000000),
        umax: f64::from_bits(0x4000000000000000),
        cylindrical: 1,
        params: [4.0, 1.25, 0.0, 0.0, 0.0, 0.0],
    },
    // 7
    PolarPlot3dPreset {
        formula: "t / (param_a + u) + param_b",
        tmin: f64::from_bits(0xc012d97c80841ede),
        tmax: f64::from_bits(0x4012d97c80841ede),
        umin: f64::from_bits(0x0000000000000000),
        umax: f64::from_bits(0x4004000000000000),
        cylindrical: 1,
        params: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    // 8
    PolarPlot3dPreset {
        formula: "sqr(u) + param_a",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xbff8000000000000),
        umax: f64::from_bits(0x3ff8000000000000),
        cylindrical: 1,
        params: [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    // 9
    PolarPlot3dPreset {
        formula: "cos(param_a*t + sin(param_b*u)) + param_c",
        tmin: f64::from_bits(0xc00921fb54442d18),
        tmax: f64::from_bits(0x400921fb54442d18),
        umin: f64::from_bits(0xc00921fb54442d18),
        umax: f64::from_bits(0x400921fb54442d18),
        cylindrical: 0,
        params: [2.0, 3.0, 0.0, 0.0, 0.0, 0.0],
    },
];

pub(crate) fn polarplot3d_preset(id: i32) -> &'static PolarPlot3dPreset {
    usize::try_from(id)
        .ok()
        .and_then(|idx| POLARPLOT3D_PRESETS.get(idx))
        .unwrap_or(&DEFAULT_POLARPLOT3D_PRESET)
}

#[derive(Clone, Copy)]
pub(crate) struct YPlot3dPreset {
    pub(crate) formula: &'static str,
    pub(crate) xmin: f64,
    pub(crate) xmax: f64,
    pub(crate) ymin: f64,
    pub(crate) ymax: f64,
    pub(crate) params: [f64; 6],
}

const DEFAULT_YPLOT3D_PRESET: YPlot3dPreset = YPlot3dPreset {
    formula: "0.0",
    xmin: f64::from_bits(0xbff0000000000000),
    xmax: f64::from_bits(0x3ff0000000000000),
    ymin: f64::from_bits(0xbff0000000000000),
    ymax: f64::from_bits(0x3ff0000000000000),
    params: [0.0; 6],
};

// All 7 presets (0..=6) from JWildfire 9.20 `yplot3d_wf_presets.txt`.
const YPLOT3D_PRESETS: &[YPlot3dPreset] = &[
    // 0
    YPlot3dPreset {
        formula: "sin(2*exp(-4*(x*x+z*z)))",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 1
    YPlot3dPreset {
        formula: "cos(x*z*12)/6",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 2
    YPlot3dPreset {
        formula: "cos(sqrt(x*x+z*z)*14)*exp(-2*(x*x+z*z))",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 3
    YPlot3dPreset {
        formula: "cos(atan(x/z)*8)/4*sin(sqrt(x*x+z*z)*3)",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 4
    YPlot3dPreset {
        formula: "(sin(x)*sin(x)+cos(z)*cos(z))/(5+x*x+z*z)",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 5
    YPlot3dPreset {
        formula: "cos(2*pi*(x+z))*(1-sqrt(x*x+z*z))",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
    // 6
    YPlot3dPreset {
        formula: "sin(x*x+z*z)",
        xmin: f64::from_bits(0xc008000000000000),
        xmax: f64::from_bits(0x4000000000000000),
        ymin: f64::from_bits(0xc000000000000000),
        ymax: f64::from_bits(0x4000000000000000),
        params: [0.0; 6],
    },
];

pub(crate) fn yplot3d_preset(id: i32) -> &'static YPlot3dPreset {
    usize::try_from(id)
        .ok()
        .and_then(|idx| YPLOT3D_PRESETS.get(idx))
        .unwrap_or(&DEFAULT_YPLOT3D_PRESET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_math_pow_and_presets_match_pinned_java_bits() {
        assert_eq!(fast_math_pow(1.2, -3.5).to_bits(), 0x3fe0e7af352a2a6b);
        assert_eq!(fast_math_pow(1.2, 4.25).to_bits(), 0x40015cc79f67e090);
        assert_eq!(fast_math_pow(-2.5, 3.0).to_bits(), 0xc02f400000000000);
        assert_eq!(fast_math_pow(0.0, 0.0).to_bits(), 1.0_f64.to_bits());
        assert_eq!(fast_math_pow(-2.5, 2.0).to_bits(), 6.25_f64.to_bits());
        assert!(fast_math_pow(-2.5, 0.5).is_nan());
        assert_eq!(crate::fast_ejulia::exp(-1.75).to_bits(), 0x3fc63e397e022073);
        assert_eq!(crate::fast_ejulia::exp(2.35).to_bits(), 0x4024f89c984f43ec);

        let u = 1.234567;
        let v = -0.876543;
        for (id, expected) in [
            (
                0,
                [0x3ff87e357051e15e, 0x40118520b0c75604, 0x3fef520d635e2b94],
            ),
            (
                12,
                [0xbfa2bff9b5880d76, 0x3fbad2ead9fae292, 0xbfc892c2ffd25f24],
            ),
            (
                23,
                [0x3fe7f88b2d27475c, 0xc00726d0e37eace6, 0x3fc0e62f0b8b6261],
            ),
            (
                27,
                [0x3fe5aedbdfb49806, 0x3fff0524820936ec, 0xc006babecc372f04],
            ),
            (
                29,
                [0x400110c03ca06acf, 0x40186a004817eac4, 0xbffb443c042a2b6e],
            ),
            (
                35,
                [0x3fe946c873b144d4, 0xbfee5c99ce3affad, 0x3fd371fc9dfc5b4b],
            ),
        ] {
            let p = parplot2d_preset(id);
            let fx = CompiledFormula::compile(p.xformula, "u", "v").expect("xformula");
            let fy = CompiledFormula::compile(p.yformula, "u", "v").expect("yformula");
            let fz = CompiledFormula::compile(p.zformula, "u", "v").expect("zformula");
            assert_eq!(
                [
                    fx.eval(u, v, &p.params).to_bits(),
                    fy.eval(u, v, &p.params).to_bits(),
                    fz.eval(u, v, &p.params).to_bits(),
                ],
                expected,
                "preset {id}"
            );
        }

        // All 47 presets + default preset compile cleanly and evaluate finitely.
        for id in -1..=46 {
            let p = parplot2d_preset(id);
            let fx = CompiledFormula::compile(p.xformula, "u", "v").expect("x");
            let fy = CompiledFormula::compile(p.yformula, "u", "v").expect("y");
            let fz = CompiledFormula::compile(p.zformula, "u", "v").expect("z");
            assert!(fx.eval(0.5, 0.7, &p.params).is_finite(), "preset {id} x");
            assert!(fy.eval(0.5, 0.7, &p.params).is_finite(), "preset {id} y");
            assert!(fz.eval(0.5, 0.7, &p.params).is_finite(), "preset {id} z");
        }
        // Independent Java 9.20 reference bits for PolarPlot3D and YPlot3D presets.
        for (id, expected) in [
            (0, 0x400791b6028a7f42),
            (6, 0xc0008fed0e205bb8),
            (7, 0x4023fffcd0a0f1b9),
            (9, 0xbfd96b7b191014d3),
        ] {
            let p = polarplot3d_preset(id);
            let f = CompiledFormula::compile(p.formula, "t", "u").expect("polar");
            assert_eq!(f.eval(u, v, &p.params).to_bits(), expected, "polar {id}");
        }
        for id in -1..=9 {
            let p = polarplot3d_preset(id);
            let f = CompiledFormula::compile(p.formula, "t", "u").expect("polar");
            assert!(f.eval(0.5, 0.7, &p.params).is_finite(), "polar {id}");
        }
        for (id, expected) in [
            (0, 0x3f2b4b9b6f25b5eb),
            (2, 0xbf7d4de34f69b313),
            (3, 0xbfac5fc6c5d060cf),
            (5, 0x3fd4a7fd4b6596d8),
        ] {
            let p = yplot3d_preset(id);
            let f = CompiledFormula::compile(p.formula, "x", "z").expect("yplot");
            assert_eq!(f.eval(u, v, &p.params).to_bits(), expected, "yplot {id}");
        }
        for id in -1..=6 {
            let p = yplot3d_preset(id);
            let f = CompiledFormula::compile(p.formula, "x", "z").expect("yplot");
            assert!(f.eval(0.5, 0.7, &p.params).is_finite(), "yplot {id}");
        }
    }

    #[test]
    fn formula_parser_enforces_java_typing_and_fail_closed_guards() {
        let p = [1.5, 2.5, 3.5, 4.5, 5.5, 6.5];
        // Java int division vs promoted double division.
        let int_div = CompiledFormula::compile("5/3", "u", "v").expect("5/3");
        assert_eq!(int_div.eval(0.0, 0.0, &p), 1.0);
        let dbl_div = CompiledFormula::compile("u*5/3", "u", "v").expect("u*5/3");
        assert_eq!(dbl_div.eval(1.0, 0.0, &p), 5.0 / 3.0);
        let min_i32 = CompiledFormula::compile("-2147483648", "u", "v").expect("min i32");
        assert_eq!(min_i32.eval(0.0, 0.0, &p), -2_147_483_648.0);
        // Tracks referenced params in bitmask.
        let used = CompiledFormula::compile("param_b + param_f * u", "u", "v").expect("params");
        assert_eq!(used.used_params, (1 << 1) | (1 << 5));
        assert_eq!(used.eval(2.0, 0.0, &p), 2.5 + 6.5 * 2.0);
        // Spaced unary minus works (`u - -v`), adjacent `++`/`--` are rejected.
        let spaced = CompiledFormula::compile("u - -v", "u", "v").expect("u - -v");
        assert_eq!(spaced.eval(2.0, 3.0, &p), 5.0);
        // Valid float boundary literals and log(-1) -> NaN.
        let zero_exp =
            CompiledFormula::compile("0.0e-9999 + 4.94e-324", "u", "v").expect("subnorm");
        assert_eq!(zero_exp.eval(0.0, 0.0, &p).to_bits(), 1);
        let neg_log = CompiledFormula::compile("log(u)", "u", "v").expect("log");
        assert!(neg_log.eval(-1.0, 0.0, &p).is_nan());
        assert_eq!(neg_log.eval(0.0, 0.0, &p), f64::NEG_INFINITY);
        // Rejects legacy JEP syntax, ++/--, underflow, unknown functions/idents, octal, float suffix, div-by-0, depth.
        for bad in [
            "sin(2*v)*(cos(u))^2",
            "++u",
            "--u",
            "u++v",
            "u--v",
            "1e-9999",
            "0e0",
            "01d",
            "abs(u)",
            "Math.sin(u)",
            "1/0",
            "010 + u",
            "1.0f + u",
            "u /* comment */",
            "u // comment",
            "sin(u, v)",
            "pow(u)",
            "u + ",
            "   ",
        ] {
            assert!(CompiledFormula::compile(bad, "u", "v").is_err(), "{bad}");
        }
        let deep = format!("{}u{}", "(".repeat(70), ")".repeat(70));
        assert!(CompiledFormula::compile(&deep, "u", "v").is_err());
    }
}
