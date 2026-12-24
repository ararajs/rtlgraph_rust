//! Display helpers shared by the command line and the window: pins of units and
//! instances, and the nets an expression refers to.

use std::collections::{BTreeSet, HashMap};

use crate::design::{Design, Env};
use crate::kw::is_keyword;
use crate::lexer::{scan, Raw};
use crate::model::*;
use crate::sym::{Sym, NONE};

/// Pin names and directions of built-in gate primitives.
pub fn gate_pins(gate: &str, n: usize) -> Vec<(String, &'static str)> {
    let s = |v: &[(&str, &'static str)]| v.iter().map(|x| (x.0.to_string(), x.1)).collect();
    let num = |c: char, n: usize, d: &'static str| (0..n).map(move |k| (format!("{c}{k}"), d));
    match gate {
        "and" | "nand" | "or" | "nor" | "xor" | "xnor" => {
            let mut v = vec![("y".to_string(), "output")];
            v.extend(num('i', n.saturating_sub(1), "input"));
            v
        }
        "buf" | "not" => {
            let mut v: Vec<_> = num('y', n.saturating_sub(1), "output").collect();
            v.push(("a".to_string(), "input"));
            v
        }
        "bufif0" | "bufif1" | "notif0" | "notif1" => s(&[("y", "output"), ("a", "input"), ("en", "input")]),
        "nmos" | "pmos" | "rnmos" | "rpmos" => s(&[("d", "output"), ("s", "input"), ("g", "input")]),
        "cmos" | "rcmos" => s(&[("d", "output"), ("s", "input"), ("ng", "input"), ("pg", "input")]),
        "pullup" | "pulldown" => num('y', n, "output").collect(),
        _ => num('t', n, "inout").collect(),
    }
}

/// Base identifiers referenced by a connection expression.
pub fn nets_of(expr: &str) -> BTreeSet<&str> {
    let mut out = BTreeSet::new();
    let b = expr.as_bytes();
    let (mut pos, mut depth, mut prev) = (0, 0, b' ');
    loop {
        let (k, s, e) = scan(b, pos);
        pos = e;
        let w = &expr[s..e];
        match k {
            Raw::End => return out,
            Raw::Op if w == "[" => depth += 1,
            Raw::Op if w == "]" => depth -= 1,
            Raw::Esc => {
                out.insert(w);
            }
            Raw::Id if depth <= 0 && prev != b'.' && !is_keyword(w) => {
                out.insert(w);
            }
            _ => {}
        }
        if e > s {
            prev = b[e - 1];
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pin {
    pub name: String,
    pub direction: &'static str,
    pub type_text: String,
    pub width: Option<i128>,
    /// what it is connected to; None when open
    pub expr: Option<&'static str>,
    pub cond: Sym,
    pub is_interface: bool,
    /// type and modport of the port it belongs to, for looking inside structs
    pub dtype: Sym,
    pub modport: Sym,
    packed: Option<String>,
}

impl Pin {
    fn bare(name: String, direction: &'static str, type_text: &str, width: Option<i128>, expr: Option<Sym>) -> Pin {
        Pin {
            name, direction, type_text: type_text.into(), width, expr: expr.map(|e| e.str()), cond: Sym(0),
            is_interface: false, dtype: Sym(0), modport: Sym(0), packed: None,
        }
    }
    /// A plain net going into or out of a piece of logic.
    pub fn net(name: &'static str, direction: &'static str, width: Option<i128>) -> Pin {
        Pin { expr: Some(name), ..Pin::bare(name.into(), direction, "", width, None) }
    }
    fn of_port(d: &Design, u: &Unit, p: &Port, env: &Env, expr: Option<Sym>) -> Pin {
        Pin {
            name: p.name.str().to_string(),
            direction: p.direction_text(),
            type_text: p.type_text(),
            width: d.port_width(u, p, env),
            expr: expr.map(|e| e.str()),
            cond: p.cond,
            is_interface: p.is_interface,
            dtype: p.dtype,
            modport: p.modport,
            packed: Some(cat(&p.packed)),
        }
    }
    pub fn width_label(&self) -> String {
        match (self.is_interface, self.width, &self.packed) {
            (true, ..) | (_, Some(1), _) | (_, None, None) => String::new(),
            (_, Some(w), _) => w.to_string(),
            (_, None, Some(p)) if p.is_empty() => "?".into(),
            (_, None, Some(p)) => p.clone(),
        }
    }
}

pub fn unit_pins(d: &Design, u: &Unit) -> Vec<Pin> {
    let env = d.default_env(u);
    u.ports.iter().map(|p| Pin::of_port(d, u, p, &env, Some(p.name))).collect()
}

/// Every pin of an instance with what it is connected to.
pub fn instance_pins(d: &Design, parent: &Unit, i: &Instance, parent_env: &Env) -> Vec<Pin> {
    let conns = parent.conns(i);
    let child = d.module(i.type_name);
    if d.inst_kind(i) == "gate" {
        let mut names = gate_pins(i.type_name.str(), conns.len()).into_iter();
        return conns
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let (n, dir) = names.next().unwrap_or_else(|| (format!("t{k}"), "inout"));
                Pin::bare(n, dir, "", Some(1), Some(c.1))
            })
            .collect();
    }
    let Some(child) = child else {
        let name = |k: usize, n: Sym| {
            if n.is_empty() || n.str() == "*" { format!("p{k}") } else { n.str().to_string() }
        };
        return conns.iter().enumerate().map(|(k, c)| Pin::bare(name(k, c.0), "?", "", None, Some(c.1))).collect();
    };
    let params = parent.inst_params(i);
    let own;
    let shared;
    let env: &Env = if params.is_empty() {
        shared = d.default_env(child);
        &shared
    } else {
        own = d.param_env(child, params, Some(parent_env));
        &own
    };
    let positional: Vec<Sym> = conns.iter().filter(|c| c.0 == NONE).map(|c| c.1).collect();
    let star = conns.iter().any(|c| c.0.str() == "*");
    let mut named: HashMap<Sym, Sym> = HashMap::new();
    let mut order = Vec::new();
    for c in conns.iter().filter(|c| c.0 != NONE && c.0.str() != "*") {
        if named.insert(c.0, c.1).is_none() {
            order.push(c.0);
        }
    }
    let mut pins: Vec<Pin> = child
        .ports
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let expr = if !positional.is_empty() {
                positional.get(k).copied()
            } else {
                named.get(&p.name).copied().or(if star { Some(p.name) } else { None })
            };
            Pin::of_port(d, child, p, env, expr)
        })
        .collect();
    // connections to ports the module does not have (e.g. removed by `ifdef)
    order.retain(|n| !child.ports.iter().any(|p| p.name == *n));
    for n in order {
        pins.push(Pin::bare(n.str().to_string(), "?", "missing port", None, named.get(&n).copied()));
    }
    pins
}

/// Instances grouped by type, in order of first use.
pub fn group_instances(v: &[Instance]) -> Vec<(Sym, Vec<usize>)> {
    let mut idx: HashMap<Sym, usize> = HashMap::new();
    let mut out: Vec<(Sym, Vec<usize>)> = Vec::new();
    for (k, i) in v.iter().enumerate() {
        let g = *idx.entry(i.type_name).or_insert_with(|| {
            out.push((i.type_name, vec![]));
            out.len() - 1
        });
        out[g].1.push(k);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::nets_of;

    #[test]
    fn nets() {
        let v = |s| nets_of(s).into_iter().collect::<Vec<_>>();
        assert_eq!(v("{a[W-1:0], b.c, 4'hF, \\bus[3] }"), ["\\bus[3]", "a", "b"]);
        assert_eq!(v("sel ? x[i[1]] : 8'd3"), ["sel", "x"]);
        assert!(v("").is_empty());
    }
}
