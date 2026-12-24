//! Constant expressions for widths and parameters, worked out by SystemVerilog's rules:
//! its operator precedence, integer division that cuts towards zero, real division as
//! soon as one side is real, and rounding to the nearest integer where a real becomes one.
//!
//! The Python version (expr.py) works the same way, down to what it gives up on.

use std::collections::HashMap;

use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::lexer::{scan, Raw};

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Int(BigInt),
    Float(f64),
}

impl Val {
    fn truth(&self) -> bool {
        match self {
            Val::Int(i) => !i.is_zero(),
            Val::Float(f) => *f != 0.0,
        }
    }
    fn f(&self) -> f64 {
        match self {
            Val::Int(i) => i.to_f64().unwrap_or(f64::NAN),
            Val::Float(f) => *f,
        }
    }
    fn int(b: bool) -> Val {
        Val::Int(BigInt::from(b as u8))
    }
    /// A real becomes the nearest integer, halves away from zero.
    pub fn to_int(&self) -> Option<BigInt> {
        match self {
            Val::Int(i) => Some(i.clone()),
            Val::Float(f) => num_bigint::ToBigInt::to_bigint(&f.round()),
        }
    }
    /// Value of a parameter declared with this type: real <-> integer as needed.
    pub fn typed(self, dtype: &str) -> Option<Val> {
        match (dtype.split_whitespace().next(), &self) {
            (None, _) => Some(self),
            (Some("real" | "shortreal" | "realtime"), _) => Some(Val::Float(self.f())).filter(|v| v.f().is_finite()),
            (_, Val::Float(_)) => self.to_int().map(Val::Int),
            _ => Some(self),
        }
    }
}

impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Val::Int(i) => write!(f, "{i}"),
            Val::Float(x) => {
                // 12 digits, which hides noise such as 0.1 + 0.2
                let x: f64 = format!("{x:.11e}").parse().unwrap_or(*x);
                let t = format!("{x:?}");
                match t.split_once('e') {
                    Some((m, e)) => {
                        let (sign, n) = e.strip_prefix('-').map_or(('+', e), |n| ('-', n));
                        write!(f, "{m}e{sign}{n:0>2}")
                    }
                    None => write!(f, "{t}"),
                }
            }
        }
    }
}

pub type Vals = HashMap<&'static str, Val>;

/// Anything that knows the values of names.
pub trait Look {
    fn look(&self, name: &str) -> Option<&Val>;
    /// Value of pkg::NAME.
    fn scoped(&self, _package: &str, _name: &str) -> Option<Val> {
        None
    }
}
impl Look for Vals {
    fn look(&self, name: &str) -> Option<&Val> {
        self.get(name)
    }
}

type T<'a> = (Raw, &'a str);

fn tokens(text: &str) -> Vec<T<'_>> {
    let (mut out, mut pos) = (Vec::new(), 0);
    loop {
        let (k, a, b) = scan(text.as_bytes(), pos);
        match k {
            Raw::End => return out,
            Raw::Comment => {}
            _ => out.push((k, &text[a..b])),
        }
        pos = b;
    }
}

pub fn num_value(s: &str) -> Option<Val> {
    if let Some(q) = s.find('\'') {
        let r = s[q + 1..].trim_start_matches(['s', 'S']);
        if r == "0" || r == "1" {
            return Some(Val::int(r == "1"));
        }
        let base = match r.as_bytes().first()?.to_ascii_lowercase() {
            b'b' => 2,
            b'o' => 8,
            b'd' => 10,
            b'h' => 16,
            _ => return None,
        };
        let d = r[1..].trim().replace('_', "");
        return BigInt::parse_bytes(d.as_bytes(), base).map(Val::Int);
    }
    let d = s.replace('_', "");
    if d.bytes().all(|c| c.is_ascii_digit()) {
        return BigInt::parse_bytes(d.as_bytes(), 10).map(Val::Int);
    }
    d.parse::<f64>().ok().map(Val::Float)
}

pub fn clog2(x: &BigInt) -> BigInt {
    if *x <= BigInt::one() { BigInt::zero() } else { BigInt::from((x - 1u8).bits()) }
}

/// Value of a constant expression, or None when it can't be worked out.
pub fn evaluate(text: &str, env: &dyn Look) -> Option<Val> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if t.bytes().all(|c| c.is_ascii_digit()) {
        return BigInt::parse_bytes(t.as_bytes(), 10).map(Val::Int);
    }
    let toks = tokens(t);
    let mut p = Eval { toks: &toks, i: 0, depth: 0, env };
    let v = p.ternary().ok()?;
    v.filter(|_| p.i == toks.len())
}

struct Syntax;
/// A part that can't be worked out is None, which only matters if the result depends on
/// it: 0 && X is 0, and 1 ? 2 : X is 2.
type Part = Result<Option<Val>, Syntax>;

/// Binary operators, loosest first.
const LEVELS: [&[&str]; 11] = [
    &["||"], &["&&"], &["|"], &["^", "~^", "^~"], &["&"], &["==", "!=", "===", "!=="], &["<", "<=", ">", ">="],
    &["<<", ">>", "<<<", ">>>"], &["+", "-"], &["*", "/", "%"], &["**"],
];

struct Eval<'a> {
    toks: &'a [T<'a>],
    i: usize,
    depth: u32,
    env: &'a dyn Look,
}

impl<'a> Eval<'a> {
    fn op(&self) -> &'a str {
        match self.toks.get(self.i) {
            Some((Raw::Op, s)) => s,
            _ => "",
        }
    }
    fn expect(&mut self, s: &str) -> Result<(), Syntax> {
        if self.op() != s {
            return Err(Syntax);
        }
        self.i += 1;
        Ok(())
    }

    fn ternary(&mut self) -> Part {
        self.depth += 1;
        if self.depth > 60 {
            return Err(Syntax);
        }
        let mut v = self.binary(0)?;
        if self.op() == "?" {
            self.i += 1;
            let a = self.ternary()?;
            self.expect(":")?;
            let b = self.ternary()?;
            v = v.and_then(|c| if c.truth() { a } else { b });
        }
        self.depth -= 1;
        Ok(v)
    }

    fn binary(&mut self, level: usize) -> Part {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut x = self.binary(level + 1)?;
        while LEVELS[level].contains(&self.op()) {
            let op = self.op();
            self.i += 1;
            let y = self.binary(level + 1)?;
            x = apply(op, x, y);
        }
        Ok(x)
    }

    fn unary(&mut self) -> Part {
        let from = self.i;
        while matches!(self.op(), "-" | "+" | "!" | "~" | "|" | "~|") {
            self.i += 1;
        }
        let to = self.i;
        let mut v = self.atom()?;
        for (_, op) in self.toks[from..to].iter().rev() {
            v = v.and_then(|x| match (*op, x) {
                ("+", x) => Some(x),
                ("-", Val::Int(i)) => Some(Val::Int(-i)),
                ("-", Val::Float(f)) => Some(Val::Float(-f)),
                ("!", x) => Some(Val::int(!x.truth())),
                ("~", Val::Int(i)) => Some(Val::Int(-i - 1)),
                ("|", Val::Int(i)) => Some(Val::int(!i.is_zero())),
                ("~|", Val::Int(i)) => Some(Val::int(i.is_zero())),
                _ => None,
            });
        }
        Ok(v)
    }

    fn atom(&mut self) -> Part {
        let &(kind, s) = self.toks.get(self.i).ok_or(Syntax)?;
        self.i += 1;
        match kind {
            Raw::Num => Ok(num_value(s)),
            Raw::Id | Raw::Esc => {
                let (mut package, mut name) = (None, s);
                while self.op() == "::" {
                    self.i += 1;
                    let Some((Raw::Id | Raw::Esc, n)) = self.toks.get(self.i) else { return Err(Syntax) };
                    (package, name) = (Some(name), n);
                    self.i += 1;
                }
                Ok(match package {
                    Some(p) => self.env.scoped(p, name),
                    None => self.env.look(name).cloned(),
                })
            }
            Raw::Op if s == "(" => {
                let v = self.ternary()?;
                self.expect(")")?;
                Ok(v)
            }
            Raw::Sys if matches!(s, "$clog2" | "$signed" | "$unsigned") => {
                self.expect("(")?;
                let v = self.ternary()?;
                self.expect(")")?;
                Ok(if s == "$clog2" { v.and_then(|x| Some(Val::Int(clog2(&x.to_int()?)))) } else { v })
            }
            _ => Err(Syntax),
        }
    }
}

const MAX_BITS: u64 = 1 << 20; // don't work out absurdly large powers and shifts

fn apply(op: &str, x: Option<Val>, y: Option<Val>) -> Option<Val> {
    let truth = |v: &Option<Val>| v.as_ref().map(|v| v.truth());
    match (op, truth(&x), truth(&y)) {
        ("&&", Some(false), _) | ("&&", _, Some(false)) => return Some(Val::int(false)),
        ("||", Some(true), _) | ("||", _, Some(true)) => return Some(Val::int(true)),
        ("&&" | "||", Some(_), Some(_)) => return Some(Val::int(op == "&&")),
        _ => {}
    }
    let (x, y) = (x?, y?);
    let (a, b) = match (&x, &y) {
        (Val::Int(a), Val::Int(b)) => (a, b),
        _ => return apply_real(op, x.f(), y.f()),
    };
    let amount = || b.to_u64().filter(|n| *n < MAX_BITS);
    Some(Val::Int(match op {
        "==" | "===" => return Some(Val::int(a == b)),
        "!=" | "!==" => return Some(Val::int(a != b)),
        "<" => return Some(Val::int(a < b)),
        "<=" => return Some(Val::int(a <= b)),
        ">" => return Some(Val::int(a > b)),
        ">=" => return Some(Val::int(a >= b)),
        "|" => a | b,
        "&" => a & b,
        "^" => a ^ b,
        "~^" | "^~" => -(a ^ b) - 1,
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" | "%" if b.is_zero() => return None,
        "/" => a / b, // both cut towards zero
        "%" => a % b,
        "**" if b.is_negative() => {
            // integer power: a fraction becomes 0
            if a.is_zero() {
                return None;
            }
            if !a.abs().is_one() {
                BigInt::zero()
            } else if b.bit(0) {
                a.clone()
            } else {
                BigInt::one()
            }
        }
        "**" => a.pow(b.to_u32().filter(|n| *n as u64 * a.bits() < MAX_BITS)?),
        ">>" | ">>>" if b.is_negative() => return None,
        // shifting out every bit leaves 0, or -1 for a negative number
        ">>" | ">>>" => a >> b.to_u64().unwrap_or(u64::MAX).min(a.bits() + 1),
        "<<" | "<<<" => a << amount()?,
        _ => return None,
    }))
}

fn apply_real(op: &str, a: f64, b: f64) -> Option<Val> {
    let v = match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        "**" => a.powf(b),
        "==" => return Some(Val::int(a == b)),
        "!=" => return Some(Val::int(a != b)),
        "<" => return Some(Val::int(a < b)),
        "<=" => return Some(Val::int(a <= b)),
        ">" => return Some(Val::int(a > b)),
        ">=" => return Some(Val::int(a >= b)),
        _ => return None, // %, shifts and bitwise operators take integers only
    };
    v.is_finite().then_some(Val::Float(v))
}

/// Number of elements of a dimension such as [7:0], [N] or [i+:4].
pub fn dim_size(dim: &str, env: &dyn Look) -> Option<BigInt> {
    let s = dim.trim();
    let s = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(s);
    let b = s.as_bytes();
    let mut depth = 0;
    let mut choices = 0; // a ? b : c inside the range: its ':' doesn't split it
    for i in 0..b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth != 0 => {}
            b'?' => choices += 1,
            b'+' | b'-' if b.get(i + 1) == Some(&b':') => return evaluate(&s[i + 2..], env)?.to_int(),
            b':' if b.get(i + 1) != Some(&b':') && (i == 0 || b[i - 1] != b':') => {
                if choices > 0 {
                    choices -= 1;
                    continue;
                }
                let x = evaluate(&s[..i], env)?.to_int()?;
                let y = evaluate(&s[i + 1..], env)?.to_int()?;
                return Some((x - y).abs() + 1);
            }
            _ => {}
        }
    }
    evaluate(s, env)?.to_int()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> String {
        let mut env = Vals::new();
        env.insert("W", Val::Int(8.into()));
        env.insert("NEG", Val::Int((-3).into()));
        env.insert("R", Val::Float(4.0));
        env.insert("EN", Val::Int(0.into()));
        evaluate(s, &env).map_or("none".into(), |v| v.to_string())
    }

    /// The same list as in the Python version's tests.
    #[test]
    fn values() {
        for (text, want) in [
            ("$clog2(W+1)", "4"), ("8'hF_F + 'b11", "258"), ("4'bxx00", "none"), ("pkg::W", "none"),
            ("128'hffffffffffffffffffffffffffffffff", "340282366920938463463374607431768211455"),
            ("7/2", "3"), ("-7/2", "-3"), ("7/-2", "-3"), ("-7%3", "-1"), ("7%-3", "1"), ("10/4.0", "2.5"),
            ("10/R", "2.5"), ("-2**2", "4"), ("NEG**2", "9"), ("2**-1", "0"), ("2.0**-1", "0.5"), ("2**3**2", "64"),
            ("!EN == 1", "1"), ("6 & 3 == 3", "0"), ("1 | 2 == 3", "1"), ("3 && 5", "1"), ("1 << 2 + 1", "8"),
            ("5 > 3 > 2", "0"), ("(EN ? W : 1) - 1", "0"), ("EN ? 1 : W > 4 ? 2 : 3", "2"), ("1 ? W : NOPE", "8"),
            ("0 && NOPE", "0"), ("1 || NOPE", "1"), ("~|EN", "1"), ("$clog2(W) + $clog2(9)", "7"), ("1/0", "none"),
            ("1.0/0", "none"), ("NOPE && 1", "none"), ("5.5 % 2", "none"), ("(1", "none"), ("1 2", "none"),
            ("2**2000000", "none"), ("0.1 + 0.2", "0.3"), ("R", "4.0"), ("2e-9 * 1", "2e-09"), ("-8 >> 100", "-1"),
        ] {
            assert_eq!(ev(text), want, "{text}");
        }
        // real powers may differ in the last digits from machine to machine
        let Some(Val::Float(p)) = evaluate("10.0 ** -3", &Vals::new()) else { panic!() };
        assert!((p - 1e-3).abs() <= 1e-9 * 1e-3);
    }

    #[test]
    fn dims() {
        let mut env = Vals::new();
        env.insert("R", Val::Float(7.6));
        for (dim, want) in [
            ("[7:0]", Some(8)), ("[4]", Some(4)), ("[$]", None), ("[]", None), ("[i+:4]", Some(4)), ("[R-1:0]", Some(8)),
            ("[7.4999999999:0]", Some(8)), ("[2.5:0]", Some(4)), ("[7.9999999999-1:0]", Some(8)),
            ("[1 ? 7 : 3 : 0]", Some(8)), ("[(0 ? 7 : 3):0]", Some(4)),
        ] {
            assert_eq!(dim_size(dim, &env), want.map(BigInt::from), "{dim}");
        }
    }

    #[test]
    fn parameter_types() {
        let t = |v: Val, d: &str| v.typed(d).unwrap().to_string();
        assert_eq!(t(Val::Float(2.5), "int"), "3");
        assert_eq!(t(Val::Float(-2.5), "logic [3:0]"), "-3");
        assert_eq!(t(Val::Float(2.5), ""), "2.5");
        assert_eq!(t(Val::Int(2.into()), "real"), "2.0");
    }
}
