//! Text reports: tree, ports, detail, check, defines.

use std::io::{Result, Write};

use rtlgraph_core::design::Design;
use rtlgraph_core::expr::Look;
use rtlgraph_core::generate::{Generator, GENERATORS};
use rtlgraph_core::pathutil::short_path;
use rtlgraph_core::sym::Sym;
use rtlgraph_core::view::instance_pins;

pub fn tree(d: &Design, top: &str, out: &mut dyn Write) -> Result<i32> {
    if !top.is_empty() {
        let Some(u) = d.module_named(top) else {
            writeln!(out, "no such module: {top}")?;
            return Ok(1);
        };
        writeln!(out, "{top}")?;
        branch(d, u.name, &mut String::new(), 0, &mut Vec::new(), out)?;
        return Ok(0);
    }
    for (u, why) in d.tops() {
        match why {
            Some(w) => writeln!(out, "{}   [not under any top module: {w}]", u.name)?,
            None => writeln!(out, "{}", u.name)?,
        }
        branch(d, u.name, &mut String::new(), 0, &mut Vec::new(), out)?;
    }
    Ok(0)
}

fn branch(
    d: &Design, name: Sym, prefix: &mut String, depth: usize, seen: &mut Vec<Sym>, out: &mut dyn Write,
) -> Result<()> {
    let Some(u) = d.module(name) else { return Ok(()) };
    if depth > 50 {
        return Ok(());
    }
    for (k, i) in u.instances.iter().enumerate() {
        let last = k + 1 == u.instances.len();
        let kind = d.inst_kind(i);
        write!(out, "{prefix}{}{}{} : {}", if last { "`-- " } else { "|-- " }, i.name, i.array, i.type_name)?;
        if kind != "module" {
            write!(out, "  [{kind}]")?;
        }
        if !i.cond.is_empty() {
            write!(out, "  `{}", i.cond)?;
        }
        if !i.gen.is_empty() {
            write!(out, "  gen:{}", i.gen)?;
        }
        writeln!(out)?;
        if seen.contains(&i.type_name) {
            continue;
        }
        prefix.push_str(if last { "    " } else { "|   " });
        seen.push(name);
        branch(d, i.type_name, prefix, depth + 1, seen, out)?;
        seen.pop();
        prefix.truncate(prefix.len() - 4);
    }
    Ok(())
}

pub fn ports(d: &Design, name: &str, out: &mut dyn Write) -> Result<i32> {
    let Some(u) = d.unit_named(name) else {
        writeln!(out, "no such module: {name}")?;
        return Ok(1);
    };
    let env = d.default_env(u);
    writeln!(out, "{} {}  ({}:{})", u.kind.text(), u.name, u.file, u.line)?;
    for p in &u.params {
        let v = env.look(p.name.str()).map_or(String::new(), |v| format!("   -> {v}"));
        let kind = if p.local { "localparam" } else { "parameter" };
        writeln!(out, "  {kind:<10} {:<20} = {}{v}", p.name, p.value)?;
    }
    for p in &u.ports {
        let w = d.port_width(u, p, &env).map_or(String::new(), |w| format!("[{w} bits]"));
        let c = if p.cond.is_empty() { String::new() } else { format!("   `{}", p.cond) };
        writeln!(out, "  {:<9} {:<28} {:<24} {w}{c}", p.direction_text(), p.type_text(), p.name)?;
    }
    Ok(0)
}

/// Text version of the schematic: instances with every pin's connection, then the
/// internal logic.
pub fn detail(d: &Design, name: &str, out: &mut dyn Write) -> Result<i32> {
    let Some(u) = d.module_named(name) else {
        writeln!(out, "no such module: {name}")?;
        return Ok(1);
    };
    let env = d.default_env(u);
    writeln!(out, "{} {}  ({}:{})", u.kind.text(), u.name, short_path(u.file.str()), u.line)?;
    for n in d.notes_for(u) {
        writeln!(out, "  note: {n}")?;
    }
    if u.instances.is_empty() {
        writeln!(out, "  no instances")?;
    }
    for i in &u.instances {
        write!(out, "  {}{} : {}", i.name, i.array, i.type_name)?;
        let params = u.inst_params(i);
        if !params.is_empty() {
            let v: Vec<String> = params
                .iter()
                .map(|(n, v)| if n.is_empty() { v.to_string() } else { format!("{n}={v}") })
                .collect();
            write!(out, " #({})", v.join(", "))?;
        }
        let kind = d.inst_kind(i);
        if kind != "module" {
            write!(out, "  [{kind}]")?;
        }
        if !i.gen.is_empty() {
            write!(out, "  gen:{}", i.gen)?;
        }
        if !i.cond.is_empty() {
            write!(out, "  `{}", i.cond)?;
        }
        writeln!(out)?;
        let pins = instance_pins(d, u, i, &env);
        let wn = pins.iter().map(|p| p.name.chars().count()).max().unwrap_or(0);
        for p in &pins {
            let mut w = p.width_label();
            if w.starts_with('[') {
                w.pop();
                w = w.trim_start_matches('[').to_string();
            }
            if !w.is_empty() {
                w = format!("[{w}]");
            }
            let arrow = match p.direction {
                "input" => "<-",
                "output" => "->",
                "inout" => "<>",
                _ => "--",
            };
            let e = p.expr.filter(|e| !e.is_empty()).unwrap_or("(open)");
            writeln!(out, "      {:<9} {:<wn$} {w:<6} {arrow} {e}", p.direction, p.name)?;
        }
    }
    if !u.logic.is_empty() {
        writeln!(out, "  internal logic:")?;
        let list = |v: &[Sym]| {
            let l: Vec<&str> = v.iter().map(|s| s.str()).filter(|s| env.look(s).is_none()).collect();
            if l.is_empty() { "-".to_string() } else { l.join(", ") }
        };
        for l in &u.logic {
            let label = if l.label.str() == "assign" { "" } else { l.label.str() };
            let clk: Vec<&str> = l.clocks.iter().map(|s| s.str()).collect();
            let clk = if clk.is_empty() { String::new() } else { format!("   clock: {}", clk.join(", ")) };
            writeln!(
                out, "    {:<7} {label:<12} {} -> {}{clk}   (line {})",
                l.kind.text(), list(&l.reads), list(&l.writes), l.line
            )?;
        }
    }
    Ok(0)
}

pub fn check(d: &Design, name: &str, out: &mut dyn Write) -> Result<i32> {
    let mut units: Vec<_> = match d.module_named(name) {
        Some(u) => vec![u],
        None if name.is_empty() => d.units().collect(),
        None => {
            writeln!(out, "no such module: {name}")?;
            writeln!(out, "0 possible missed instance(s) in 1 module(s) checked")?;
            return Ok(1);
        }
    };
    units.sort_by_key(|u| u.name.str());
    let mut total = 0;
    for u in &units {
        for m in d.check_instances(u) {
            total += 1;
            writeln!(
                out, "{}:{}: {} {} (in {}) looks like an instance but isn't shown: {}\n    {}",
                short_path(u.file.str()), m.line, m.type_name, m.name, u.name, m.reason, m.text
            )?;
        }
    }
    writeln!(out, "{total} possible missed instance(s) in {} module(s) checked", units.len())?;
    Ok(0)
}

pub fn defines(d: &Design, out: &mut dyn Write) -> Result<()> {
    for r in &d.defines {
        let v: String = r.value.replace('\n', " ").chars().take(60).collect();
        writeln!(
            out, "{:<28} {:<10} {:<6} tested:{:<3} {v}",
            r.name, if r.defined { "defined" } else { "undefined" }, if r.guard { "guard" } else { "" },
            r.tested.len()
        )?;
    }
    Ok(())
}

/// Everything about every module, for comparing against the Python version.
pub fn dump_all(d: &Design, out: &mut dyn Write) -> Result<()> {
    tree(d, "", out)?;
    let mut names: Vec<&str> =
        d.units().map(|u| u.name.str()).chain(d.packages.iter().map(|&i| d.all[i].name.str())).collect();
    names.sort_unstable();
    names.dedup();
    for n in names {
        ports(d, n, out)?;
        let Some(u) = d.module_named(n) else { continue };
        detail(d, n, out)?;
        let g = Generator::new(d, u, None);
        for (k, _) in GENERATORS {
            writeln!(out, "=== {}\n{}", g.filename(k), g.generate(k).unwrap_or_default())?;
        }
    }
    check(d, "", out)?;
    defines(d, out)
}
