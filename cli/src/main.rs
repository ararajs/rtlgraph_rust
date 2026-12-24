//! rtlgraph on the command line: no window, no libraries to install.

mod report;

use std::io::Write;

use rtlgraph_core::design::Design;
use rtlgraph_core::filelist::{args_of, parse_args};
use rtlgraph_core::generate::{Generator, GENERATORS};
use rtlgraph_core::json::Json;
use rtlgraph_core::pathutil::{is_dir, join, short_path};
use rtlgraph_core::VERSION;

const HELP: &str = "\
usage: rtlgraph [sources and simulator options] [options]

SystemVerilog hierarchy viewer. Any argument not listed below is a source file, a folder
or a simulator-style option (-f, +incdir+, +define+, -I, -D, -y, -v, +libext+, +srcext+).

  --tree [TOP]          print the instance tree (of TOP or of every top module)
  --ports MODULE        print parameters and ports
  --detail MODULE       print instances with each pin's connection, and the internal logic
  --defines             list the macros the design uses
  --check [MODULE]      look for lines that seem to be instances but were not read
  --why FILE            say whether FILE is read, and if not, why
  --gen MODULE          generate structs, interface and helpers
    --what LIST         which ones, comma separated (default all):
                        {GENERATORS}
    --prefix NAME       name prefix for generated code (default: module name)
    --out DIR           output folder (default .)
  --force NAME[=VALUE]  force a macro defined, whatever the sources say
  --undef NAME          force a macro undefined
  --skip FILE           extra skip list (same format as .rtlgraphignore)
  --warnings            print warnings
  --session FILE        open a saved session (.json)
  --top MODULE          module to start from
  --headless, --no-gui  never open the window; same as RTLGRAPH_HEADLESS=1
  --version             print the version
  -h, --help            print this

With none of the actions the window (rtlgraph-gui) opens if it is installed next to this
program; otherwise the instance tree is printed.
";

#[derive(Default)]
struct Opts {
    headless: bool,
    top: Option<String>,
    session: Option<String>,
    force: Vec<String>,
    undef: Vec<String>,
    tree: Option<String>,
    ports: Option<String>,
    detail: Option<String>,
    defines: bool,
    why: Vec<String>,
    check: Option<String>,
    gen: Option<String>,
    what: Option<String>,
    prefix: Option<String>,
    out: Option<String>,
    warnings: bool,
    dump: bool,
    rest: Vec<String>,
}

fn fail(msg: &str) -> ! {
    eprintln!("rtlgraph: {msg} (see --help)");
    std::process::exit(2);
}

fn parse_opts(argv: Vec<String>) -> Opts {
    let mut o = Opts::default();
    let mut it = argv.into_iter().peekable();
    while let Some(a) = it.next() {
        let (name, given) = match a.split_once('=') {
            Some((n, v)) if a.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        let mut value = || match given.clone().or_else(|| it.next_if(|n| !n.starts_with('-'))) {
            Some(v) => v,
            None => fail(&format!("{name} needs a value")),
        };
        match name.as_str() {
            "-h" | "--help" => {
                let l: Vec<&str> = GENERATORS.iter().map(|g| g.0).collect();
                let l = format!("{},\n{}{}", l[..6].join(","), " ".repeat(24), l[6..].join(","));
                print!("{}", HELP.replace("{GENERATORS}", &l));
                std::process::exit(0);
            }
            "--version" => {
                println!("rtlgraph {VERSION}");
                std::process::exit(0);
            }
            "--headless" | "--no-gui" => o.headless = true,
            "--defines" => o.defines = true,
            "--warnings" => o.warnings = true,
            "--no-cache" | "--clear-cache" => {} // the Python version's; there is no cache here
            "--dump-all" => o.dump = true,
            "--top" => o.top = Some(value()),
            "--session" => o.session = Some(value()),
            "--force" => o.force.push(value()),
            "--undef" => o.undef.push(value()),
            "--ports" => o.ports = Some(value()),
            "--detail" => o.detail = Some(value()),
            "--why" => o.why.push(value()),
            "--gen" => o.gen = Some(value()),
            "--what" => o.what = Some(value()),
            "--prefix" => o.prefix = Some(value()),
            "--out" => o.out = Some(value()),
            "--skip" => {
                let v = value();
                o.rest.extend(["--skip".to_string(), v]);
            }
            "--tree" | "--check" => {
                let v = given.or_else(|| it.next_if(|n| !n.starts_with('-'))).unwrap_or_default();
                *(if name == "--tree" { &mut o.tree } else { &mut o.check }) = Some(v);
            }
            _ => o.rest.push(a),
        }
    }
    o
}

/// Start the window program that sits next to this one.  Returns why it didn't run.
fn open_window(argv: &[String]) -> Result<i32, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let gui = exe.with_file_name(format!("rtlgraph-gui{}", std::env::consts::EXE_SUFFIX));
    if !gui.is_file() {
        return Err("the window program (rtlgraph-gui) is not next to this one".into());
    }
    match std::process::Command::new(&gui).args(argv).status() {
        Ok(s) if s.code() == Some(3) => Err("the window can't open".into()),
        Ok(s) => Ok(s.code().unwrap_or(1)),
        Err(e) => Err(format!("rtlgraph-gui can't start ({e})")),
    }
}

fn main() {
    let argv: Vec<String> =
        std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let mut o = parse_opts(argv.clone());
    let headless = o.headless || std::env::var("RTLGRAPH_HEADLESS").is_ok_and(|v| !v.is_empty() && v != "0");
    let actions = o.tree.is_some()
        || o.ports.is_some()
        || o.detail.is_some()
        || o.defines
        || o.gen.is_some()
        || o.check.is_some()
        || o.dump;
    if !actions && o.why.is_empty() {
        if !headless {
            match open_window(&argv) {
                Ok(code) => std::process::exit(code),
                Err(why) => eprintln!(
                    "rtlgraph: {why}; running headless. Use --tree/--ports/--detail/--defines/--gen, or \
                     --headless to skip this check."
                ),
            }
        }
        o.tree = Some(o.top.clone().unwrap_or_default());
    }

    if let Some(f) = &o.session {
        let Some(s) = std::fs::read_to_string(f).ok().and_then(|t| Json::parse(&t)) else {
            fail(&format!("cannot read session {f}"));
        };
        if let Some(d) = s.get("cwd").and_then(|c| c.as_str()).filter(|d| is_dir(d)) {
            let _ = std::env::set_current_dir(d);
        }
        if let Some(Json::List(l)) = s.get("args") {
            let mut args: Vec<String> = l.iter().filter_map(|x| x.as_str()).map(String::from).collect();
            args.append(&mut o.rest);
            o.rest = args;
        }
        if let Some(Json::Map(m)) = s.get("forced") {
            for (k, v) in m {
                match v.as_str() {
                    Some(v) => o.force.push(format!("{k}={v}")),
                    None => o.undef.push(k.clone()),
                }
            }
        }
    }

    let src = parse_args(&args_of(&o.rest));
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::with_capacity(1 << 16, stdout.lock());
    for w in &o.why {
        let _ = writeln!(out, "{w}: {}", src.explain(w));
    }
    if !o.why.is_empty() && !actions {
        return;
    }
    let mut d = Design::new(src);
    for f in &o.force {
        let (k, v) = f.split_once('=').unwrap_or((f, ""));
        d.forced.insert(k.to_string(), Some(v.to_string()));
    }
    for u in &o.undef {
        d.forced.insert(u.clone(), None);
    }
    let d = d.build(None);
    let s = &d.stats;
    let undef = if s.undefined > 0 { format!(", {} undefined modules", s.undefined) } else { String::new() };
    let hint = if o.warnings || d.warnings.is_empty() { "" } else { " (--warnings to list them)" };
    eprintln!(
        "rtlgraph: {} files, {} units, {} packages, {} warnings, {:.2}s{undef}{hint}",
        s.files, s.units, s.packages, d.warnings.len(), s.seconds
    );
    if o.warnings {
        for (f, line, msg) in &d.warnings {
            let at = match (f.is_empty(), line) {
                (true, _) => String::new(),
                (_, 0) => format!("{}: ", short_path(f.str())),
                _ => format!("{}:{line}: ", short_path(f.str())),
            };
            eprintln!("  {at}{msg}");
        }
    }
    let code = match run(&o, &d, &mut out).and_then(|c| out.flush().map(|_| c)) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => 0, // e.g. piped into head
        Err(e) => {
            eprintln!("rtlgraph: {e}");
            1
        }
    };
    // skip freeing a large design piece by piece
    std::process::exit(code);
}

fn run(o: &Opts, d: &Design, out: &mut dyn Write) -> std::io::Result<i32> {
    let mut code = 0;
    if let Some(t) = &o.tree {
        code |= report::tree(d, t, out)?;
    }
    if let Some(m) = &o.ports {
        code |= report::ports(d, m, out)?;
    }
    if let Some(m) = &o.detail {
        code |= report::detail(d, m, out)?;
    }
    if let Some(m) = &o.check {
        code |= report::check(d, m, out)?;
    }
    if o.defines {
        report::defines(d, out)?;
    }
    if o.dump {
        report::dump_all(d, out)?;
    }
    if let Some(m) = &o.gen {
        let Some(u) = d.module_named(m) else {
            writeln!(out, "no such module: {m}")?;
            return Ok(1);
        };
        let g = Generator::new(d, u, o.prefix.as_deref());
        let dir = o.out.as_deref().unwrap_or(".");
        std::fs::create_dir_all(dir)?;
        let what = o.what.as_deref().unwrap_or("all");
        let list: Vec<&str> = if what == "all" {
            GENERATORS.iter().map(|g| g.0).collect()
        } else {
            what.split(',').map(|s| s.trim()).collect()
        };
        for k in list {
            let Some(text) = g.generate(k) else {
                eprintln!("rtlgraph: --what doesn't know '{k}' (see --help)");
                code = 2;
                continue;
            };
            let p = join(dir, &g.filename(k));
            std::fs::write(&p, text)?;
            writeln!(out, "wrote {p}")?;
        }
    }
    Ok(code)
}
