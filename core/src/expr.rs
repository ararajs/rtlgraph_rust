//! Constant expressions for widths and parameters.
//!
//! Follows the Python tool exactly, including its operator precedence (Python's) and
//! what it gives up on.

use std::collections::HashMap;

use num_bigint::BigInt;
use num_integer::Integer;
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
    /// Truncated to an integer.
    pub fn to_int(&self) -> Option<BigInt> {
        match self {
            Val::Int(i) => Some(i.clone()),
            Val::Float(f) if f.is_finite() => num_bigint::ToBigInt::to_bigint(&f.trunc()),
            _ => None,
        }
    }
}

impl std::fmt::Display for Val {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Val::Int(i) => write!(f, "{i}"),
            Val::Float(x) => write!(f, "{x:?}"),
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
    eval_tokens(&tokens(t), env)
}

fn eval_tokens(t: &[T], env: &dyn Look) -> Option<Val> {
    if t.is_empty() {
        return None;
    }
    if t.iter().any(|x| x.1 == "?") {
        return ternary(t, env);
    }
    let mut v = Vec::with_capacity(t.len());
    // a negative constant takes part as "-N", as text would
    let push = |v: &mut Vec<P>, x: Val| match x {
        Val::Int(i) if i.is_negative() => v.extend([P::Op("-"), P::Num(Val::Int(-i))]),
        Val::Float(f) if f < 0.0 => v.extend([P::Op("-"), P::Num(Val::Float(-f))]),
        x => v.push(P::Num(x)),
    };
    let mut it = t.iter().copied().enumerate();
    while let Some((n, (k, s))) = it.next() {
        match k {
            Raw::Num => v.push(P::Num(num_value(s)?)),
            Raw::Id | Raw::Esc => match t.get(n + 1..n + 3) {
                Some(&[(_, "::"), (Raw::Id | Raw::Esc, name)]) => {
                    push(&mut v, env.scoped(s, name)?);
                    it.nth(1);
                }
                _ => push(&mut v, env.look(s)?.clone()),
            },
            Raw::Sys => match s {
                "$clog2" | "$signed" | "$unsigned" => v.push(P::Fun(s == "$clog2")),
                _ => return None,
            },
            Raw::Op => v.push(P::Op(match s {
                "<<<" => "<<",
                ">>>" => ">>",
                "+" | "-" | "*" | "/" | "%" | "**" | "<<" | ">>" | "&" | "|" | "^" | "~" | "(" | ")" | "=="
                | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" | "!" => s,
                _ => return None,
            })),
            _ => return None,
        }
    }
    let mut p = Ev { v: &v, i: 0 };
    let r = p.or()?;
    if p.i != v.len() {
        return None;
    }
    Some(match r {
        Val::Float(f) if f.is_finite() && f.fract() == 0.0 => Val::Int(num_bigint::ToBigInt::to_bigint(&f)?),
        r => r,
    })
}

fn ternary(t: &[T], env: &dyn Look) -> Option<Val> {
    let (mut depth, mut q) = (0, None);
    for (i, x) in t.iter().enumerate() {
        match (x.1, q) {
            ("(" | "[" | "{", _) => depth += 1,
            (")" | "]" | "}", _) => depth -= 1,
            ("?", None) if depth == 0 => q = Some(i),
            (":", Some(q)) if depth == 0 => {
                let c = eval_tokens(&t[..q], env)?;
                return eval_tokens(if c.truth() { &t[q + 1..i] } else { &t[i + 1..] }, env);
            }
            _ => {}
        }
    }
    None
}

enum P<'a> {
    Num(Val),
    Op(&'a str),
    /// $clog2 (true) or a function that returns its argument
    Fun(bool),
}

struct Ev<'a> {
    v: &'a [P<'a>],
    i: usize,
}

impl Ev<'_> {
    fn op(&self) -> &str {
        match self.v.get(self.i) {
            Some(P::Op(s)) => s,
            _ => "",
        }
    }
    fn eat(&mut self, s: &str) -> bool {
        let hit = self.op() == s;
        self.i += hit as usize;
        hit
    }
    fn or(&mut self) -> Option<Val> {
        let mut x = self.and()?;
        while self.eat("||") {
            let y = self.and()?;
            if !x.truth() {
                x = y;
            }
        }
        Some(x)
    }
    fn and(&mut self) -> Option<Val> {
        let mut x = self.not()?;
        while self.eat("&&") {
            let y = self.not()?;
            if x.truth() {
                x = y;
            }
        }
        Some(x)
    }
    fn not(&mut self) -> Option<Val> {
        if self.eat("!") {
            return Some(Val::int(!self.not()?.truth()));
        }
        let mut l = self.binary(0)?;
        let mut res = None;
        while matches!(self.op(), "==" | "!=" | "<" | ">" | "<=" | ">=") {
            let op = self.op().to_string();
            self.i += 1;
            let r = self.binary(0)?;
            let ord = match (&l, &r) {
                (Val::Int(a), Val::Int(b)) => Some(a.cmp(b)),
                _ => l.f().partial_cmp(&r.f()),
            };
            let hit = match op.as_str() {
                "==" => ord.is_some_and(|o| o.is_eq()),
                "!=" => !ord.is_some_and(|o| o.is_eq()),
                "<" => ord.is_some_and(|o| o.is_lt()),
                ">" => ord.is_some_and(|o| o.is_gt()),
                "<=" => ord.is_some_and(|o| o.is_le()),
                _ => ord.is_some_and(|o| o.is_ge()),
            };
            res = Some(res.unwrap_or(true) && hit);
            l = r;
        }
        Some(res.map_or(l, Val::int))
    }
    /// | ^ & shifts +- */% by level
    fn binary(&mut self, level: usize) -> Option<Val> {
        const OPS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];
        if level == OPS.len() {
            return self.unary();
        }
        let mut x = self.binary(level + 1)?;
        while let Some(op) = OPS[level].iter().find(|o| **o == self.op()) {
            self.i += 1;
            let y = self.binary(level + 1)?;
            x = apply(op, x, y)?;
        }
        Some(x)
    }
    fn unary(&mut self) -> Option<Val> {
        if self.eat("-") {
            return Some(match self.unary()? {
                Val::Int(i) => Val::Int(-i),
                Val::Float(f) => Val::Float(-f),
            });
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("~") {
            return match self.unary()? {
                Val::Int(i) => Some(Val::Int(-i - 1)),
                _ => None,
            };
        }
        let x = self.atom()?;
        if self.eat("**") {
            let y = self.unary()?;
            return apply("**", x, y);
        }
        Some(x)
    }
    fn atom(&mut self) -> Option<Val> {
        let t = self.v.get(self.i)?;
        self.i += 1;
        match t {
            P::Num(v) => Some(v.clone()),
            P::Op("(") => {
                let x = self.or()?;
                self.eat(")").then_some(x)
            }
            P::Fun(log) => {
                if !self.eat("(") {
                    return None;
                }
                let x = self.or()?;
                if !self.eat(")") {
                    return None;
                }
                if *log { Some(Val::Int(clog2(&x.to_int()?))) } else { Some(x) }
            }
            _ => None,
        }
    }
}

const MAX_BITS: u64 = 1 << 20;

fn apply(op: &str, x: Val, y: Val) -> Option<Val> {
    if let (Val::Int(a), Val::Int(b)) = (&x, &y) {
        return Some(Val::Int(match op {
            "|" => a | b,
            "^" => a ^ b,
            "&" => a & b,
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" | "%" if b.is_zero() => return None,
            "/" => a.div_floor(b),
            "%" => a.mod_floor(b),
            ">>" => a >> b.to_u64()?,
            "<<" => a << b.to_u64().filter(|n| *n < MAX_BITS)?,
            _ => {
                let p = a.pow(b.abs().to_u32().filter(|n| *n as u64 * a.bits() < MAX_BITS)?);
                if b.is_negative() {
                    // a plain division gives the same digits on every machine; powf may not
                    return if p.is_zero() { None } else { Some(Val::Float(1.0 / Val::Int(p).f())) };
                }
                p
            }
        }));
    }
    let (a, b) = (x.f(), y.f());
    Some(Val::Float(match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" | "%" if b == 0.0 => return None,
        "/" => (a / b).floor(),
        "%" => a - b * (a / b).floor(),
        "**" => a.powf(b),
        _ => return None,
    }))
}

/// Number of elements of a dimension such as [7:0], [N] or [i+:4].
pub fn dim_size(dim: &str, env: &dyn Look) -> Option<BigInt> {
    let s = dim.trim();
    let s = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(s);
    let b = s.as_bytes();
    let mut depth = 0;
    for i in 0..b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth != 0 => {}
            b'+' | b'-' if b.get(i + 1) == Some(&b':') => return evaluate(&s[i + 2..], env)?.to_int(),
            b':' if b.get(i + 1) != Some(&b':') && (i == 0 || b[i - 1] != b':') => {
                let x = evaluate(&s[..i], env)?.to_int()?;
                let y = evaluate(&s[i + 1..], env)?.to_int()?;
                return Some((x - y).abs() + 1);
            }
            _ => {}
        }
    }
    if matches!(s.trim(), "" | "$") {
        return None;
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
        evaluate(s, &env).map_or("none".into(), |v| v.to_string())
    }

    #[test]
    fn values() {
        assert_eq!(ev("$clog2(W+1)"), "4");
        assert_eq!(ev("W > 4 ? W*2 : 0"), "16");
        assert_eq!(ev("8'hF_F + 'b11"), "258");
        assert_eq!(ev("-7/2"), "-4");
        assert_eq!(ev("NEG**2"), "-9");
        assert_eq!(ev("2**-1"), "0.5");
        assert_eq!(ev("0**-1"), "none");
        assert_eq!(ev("3.0*2"), "6");
        assert_eq!(ev("4'bxx00"), "none");
        assert_eq!(ev("pkg::W"), "none");
        assert_eq!(ev("W && !0 || 0"), "1");
        assert_eq!(ev("128'hffffffffffffffffffffffffffffffff"), "340282366920938463463374607431768211455");
    }

    #[test]
    fn dims() {
        let env = Vals::new();
        assert_eq!(dim_size("[7:0]", &env), Some(8.into()));
        assert_eq!(dim_size("[4]", &env), Some(4.into()));
        assert_eq!(dim_size("[$]", &env), None);
    }
}
