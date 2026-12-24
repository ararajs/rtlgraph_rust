//! Design database: parses a set of files, links units, answers queries.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use num_traits::ToPrimitive;

use crate::expr::{dim_size, evaluate, Look, Val, Vals};
use crate::filelist::SourceSet;
use crate::kw::{self, has, F_GATE};
use crate::lexer::{self, Lexer, Tok, ID};
use crate::model::*;
use crate::parser::{parse, Parsed};
use crate::pathutil::{is_dir, is_file, join, normpath, short_path};
use crate::preproc::{self, Macro, Macros, Output, Shared, Skipped, Warning};
use crate::sym::{self, Interner, Sym, NONE};

fn builtin_width(t: &str) -> Option<i128> {
    Some(match t {
        "logic" | "reg" | "bit" | "wire" | "tri" | "wand" | "wor" | "uwire" | "tri0" | "tri1" | "supply0"
        | "supply1" | "triand" | "trior" | "trireg" | "" => 1,
        "byte" => 8,
        "shortint" => 16,
        "int" | "integer" | "shortreal" => 32,
        "longint" | "time" | "real" | "realtime" => 64,
        _ => return None,
    })
}

const TYPE_WORDS: [&str; 5] = ["signed", "unsigned", "var", "const", "packed"];

/// "logic [3:0][1:0]" -> ("logic", ["[3:0]", "[1:0]"])
fn split_type_dims(text: &str) -> (String, Vec<String>) {
    let (mut core, mut dims, mut depth, mut cur) = (String::new(), Vec::new(), 0, String::new());
    for c in text.chars() {
        if c == '[' {
            if depth == 0 {
                cur.clear();
            }
            depth += 1;
        }
        if depth > 0 { cur.push(c) } else { core.push(c) }
        if c == ']' {
            depth -= 1;
            if depth == 0 {
                dims.push(cur.clone());
            }
        }
    }
    (core.trim().to_string(), dims)
}

/// Values (and type parameters) visible inside a unit.
#[derive(Default, Clone)]
pub struct Env {
    vals: Vals,
    types: HashMap<&'static str, Sym>,
    /// constants of imported packages; later ones win
    bases: Vec<Arc<Vals>>,
    /// constants of every package, for pkg::NAME
    packages: Arc<Packages>,
}
type Packages = HashMap<&'static str, Arc<Vals>>;

/// What the text inside a package can refer to while its constants are worked out.
struct InPackage<'a> {
    design: &'a Design,
    name: &'static str,
    vals: &'a Vals,
    done: &'a RefCell<Packages>,
}
impl Look for InPackage<'_> {
    fn look(&self, name: &str) -> Option<&Val> {
        self.vals.get(name)
    }
    fn scoped(&self, package: &str, name: &str) -> Option<Val> {
        if package == self.name {
            return self.vals.get(name).cloned();
        }
        self.design.package_vals(package, self.done).get(name).cloned()
    }
}

impl Look for Env {
    fn scoped(&self, package: &str, name: &str) -> Option<Val> {
        self.packages.get(package)?.get(name).cloned()
    }
    fn look(&self, name: &str) -> Option<&Val> {
        self.vals.get(name).or_else(|| self.bases.iter().rev().find_map(|b| b.get(name)))
    }
}

struct Entry {
    path: Sym,
    parsed: Parsed,
    out: Output,
    /// no directives: the same in every pass
    plain: bool,
}

pub struct DefineRow {
    pub name: Sym,
    pub defined: bool,
    pub value: String,
    pub params: Option<Vec<String>>,
    pub guard: bool,
    pub forced: bool,
    pub cmdline: bool,
    pub tested: Vec<(Sym, u32)>,
    pub places: Vec<(Sym, u32, String)>,
}

#[derive(Default, Clone)]
pub struct Stats {
    pub files: usize,
    pub units: usize,
    pub packages: usize,
    pub undefined: usize,
    pub passes: usize,
    pub seconds: f64,
}

#[derive(Copy, Clone, PartialEq, Eq)]
struct TdRef {
    /// unit number, or usize::MAX for the $unit scope
    unit: usize,
    i: usize,
}

type Progress<'a> = &'a (dyn Fn(usize, usize, &str) + Sync);

#[derive(Default)]
pub struct Design {
    pub src: SourceSet,
    /// name -> value text (forced define) or None (forced undefined)
    pub forced: HashMap<String, Option<String>>,
    /// every unit read, in file order; `order`/`packages` say which ones are in use
    pub all: Vec<Unit>,
    pub order: Vec<usize>,
    pub packages: Vec<usize>,
    index: HashMap<Sym, usize>,
    pkg_index: HashMap<Sym, usize>,
    pub unit_typedefs: Vec<Typedef>,
    pub files: Vec<Sym>,
    pub warnings: Vec<Warning>,
    parents: HashMap<Sym, Vec<Sym>>,
    pub duplicates: Vec<(Sym, Vec<usize>)>,
    /// type -> (unit, instance number, uses)
    pub undefined: HashMap<Sym, (usize, usize, usize)>,
    pub skipped: Vec<Skipped>,
    pub defines: Vec<DefineRow>,
    pub stats: Stats,
    td_all: HashMap<&'static str, TdRef>,
    td_pkg: HashMap<(usize, &'static str), usize>,
    pkg_named: HashMap<&'static str, usize>,
    pkg_vals: Arc<Packages>,
    unit_envs: RefCell<HashMap<Sym, Arc<Env>>>,
    td_widths: RefCell<HashMap<(Sym, Sym), Option<i128>>>,
    pub(crate) texts: RefCell<HashMap<Sym, Arc<crate::check::SrcText>>>,
}

fn describe(u: &Unit) -> String {
    match (u.content(), u.instances.len()) {
        (0, _) => "empty".into(),
        (_, 1) => "1 instance".into(),
        (_, n) => format!("{n} instances"),
    }
}

fn macro_text(m: &Macro) -> String {
    let mut v = m.body.replace('\n', " ").trim().to_string();
    if let Some(p) = &m.params {
        let names: Vec<&str> = p.iter().map(|x| x.0.as_str()).collect();
        v = format!("({}) {}", names.join(","), v);
    }
    if v.is_empty() {
        return "empty".into();
    }
    if v.chars().count() <= 24 { v } else { v.chars().take(22).chain("..".chars()).collect() }
}

/// Parse a file that needs no preprocessing.  Files that are a plain list of modules
/// (netlists) are parsed module by module, so only one module's tokens are in memory and
/// an unbalanced bracket can't reach past its own module.  RTLGRAPH_WHOLE_FILES=1 turns
/// that off, for comparing against the Python version on broken code.
fn parse_plain(path: Sym, text: &str, it: &mut Interner, parsed: &mut Parsed) {
    let ctxs = [(path, kw::EMPTY)];
    let runs = [(0, 0)];
    let mut lx = Lexer::new(text);
    let mut toks: Vec<Tok> = Vec::new();
    let by_module = std::env::var_os("RTLGRAPH_WHOLE_FILES").is_none();
    let mut depth = 0i32;
    let mut after_end = 0; // 1: just after endmodule, 2: after its ':'
    while let Some(t) = lx.next(it) {
        let s = t.sym();
        if after_end == 1 && s == kw::COLON {
            after_end = 2;
        } else if after_end == 2 {
            after_end = 1;
        } else if after_end == 1 {
            parse(&toks, &ctxs, &runs, it, parsed);
            toks.clear();
            after_end = 0;
        }
        toks.push(t);
        if by_module && t.kind() == ID && toks[0].sym() == kw::MODULE {
            if s == kw::MODULE || s == kw::MACROMODULE {
                depth += 1;
            } else if s == kw::ENDMODULE {
                depth -= 1;
                if depth <= 0 {
                    depth = 0;
                    after_end = 1;
                }
            }
        }
    }
    parse(&toks, &ctxs, &runs, it, parsed);
}

/// Reads files on several threads and hands them over in order, staying only a few files
/// ahead.  Big ones are left to the caller, so that they are not all in memory at once.
struct Reader {
    from: Vec<std::sync::mpsc::Receiver<Option<std::io::Result<String>>>>,
    next: usize,
}

impl Reader {
    const BIG: u64 = 16 << 20;

    fn start<'s>(s: &'s std::thread::Scope<'s, '_>, files: Vec<String>) -> Reader {
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
        let n = files.len().div_ceil(8).min(cpus.min(8));
        let files = Arc::new(files);
        let from = (0..n)
            .map(|w| {
                let (tx, rx) = std::sync::mpsc::sync_channel(3);
                let files = files.clone();
                s.spawn(move || {
                    for f in files.iter().skip(w).step_by(n) {
                        let big = std::fs::metadata(f).is_ok_and(|m| m.len() > Self::BIG);
                        if tx.send((!big).then(|| lexer::read_text(f))).is_err() {
                            break;
                        }
                    }
                });
                rx
            })
            .collect();
        Reader { from, next: 0 }
    }

    /// Text of the next file, which must be `path`.
    fn read(&mut self, path: &str) -> std::io::Result<String> {
        let ready = match self.from.len() {
            0 => None,
            n => self.from[self.next % n].recv().ok().flatten(),
        };
        self.next += 1;
        ready.unwrap_or_else(|| lexer::read_text(path))
    }
}

fn parse_file(path: Sym, text: String, sh: &mut Shared, it: &mut Interner) -> Entry {
    let mut parsed = Parsed::default();
    let mut out = Output::default();
    let mut plain = true;
    let run = std::panic::AssertUnwindSafe(|| {
        if lexer::no_directives(&text) {
            parse_plain(path, &text, it, &mut parsed);
            return;
        }
        let lx = lexer::lex(&text, it);
        drop(text);
        if !lx.directives {
            parse(&lx.toks, &[(path, kw::EMPTY)], &[(0, 0)], it, &mut parsed);
            return;
        }
        plain = false;
        out = preproc::run(path, lx, sh, it);
        let toks = std::mem::take(&mut out.toks);
        parse(&toks, &out.ctxs, &out.runs, it, &mut parsed);
        out.runs = Vec::new();
    });
    if std::panic::catch_unwind(run).is_err() {
        parsed = Parsed::default();
        out.warnings = vec![(path, 0, "parser error (please report this file)".into())];
    }
    Entry { path, parsed, out, plain }
}

struct Builder<'a> {
    sh: Shared<'a>,
    it: &'a mut Interner,
    entries: Vec<Entry>,
    open_errors: Vec<Warning>,
    late_conflicts: Vec<(Sym, Vec<Rc<Macro>>)>,
    lonely: Vec<Sym>,
}

impl Builder<'_> {
    fn initial_macros(&mut self) -> Macros {
        let mut m = Macros::new();
        let cl = self.it.intern("<command line>");
        for (k, v) in &self.sh.src.defines {
            m.insert(self.it.intern(k), Macro::new(None, v.as_str().into(), cl, 0));
        }
        let fo = self.it.intern("<forced>");
        for (k, v) in self.sh.forced {
            match v {
                None => {
                    m.remove(k);
                }
                Some(v) => {
                    m.insert(*k, Macro::new(None, v.as_str().into(), fo, 0));
                }
            }
        }
        m
    }

    fn one_pass(&mut self, progress: Option<Progress>) {
        self.open_errors.clear();
        self.sh.macros = self.initial_macros();
        let mut keep: HashMap<Sym, Entry> =
            std::mem::take(&mut self.entries).into_iter().filter(|e| e.plain).map(|e| (e.path, e)).collect();
        let src = self.sh.src;
        let mut files = src.files.clone();
        let mut known: HashSet<String> = files.iter().cloned().collect();
        files.extend(src.libfiles.iter().filter(|f| known.insert(f.to_string())).cloned());
        let todo = files.iter().filter(|f| !keep.contains_key(&self.it.intern(f))).cloned().collect();
        std::thread::scope(|s| {
            let mut reader = Reader::start(s, todo);
            let mut i = 0;
            while i < files.len() {
                if let Some(p) = progress {
                    p(i, files.len(), &files[i]);
                }
                let path = self.it.intern(&files[i]);
                match keep.remove(&path) {
                    Some(e) => self.entries.push(e),
                    None => match reader.read(&files[i]) {
                        Ok(text) => self.entries.push(parse_file(path, text, &mut self.sh, self.it)),
                        Err(_) => self.open_errors.push((path, 0, "cannot open file".into())),
                    },
                }
                i += 1;
                if i == files.len() && !src.libdirs.is_empty() {
                    files.extend(self.library_lookup(&mut known));
                }
            }
        });
    }

    fn library_lookup(&self, known: &mut HashSet<String>) -> Vec<String> {
        let units = || self.entries.iter().flat_map(|e| &e.parsed.units);
        let defined: HashSet<Sym> = units().map(|u| u.name).collect();
        let wanted: HashSet<Sym> = units()
            .flat_map(|u| &u.instances)
            .map(|i| i.type_name)
            .filter(|t| !defined.contains(t) && !has(*t, F_GATE))
            .collect();
        let mut names: Vec<&str> = wanted.into_iter().map(|s| s.str()).collect();
        names.sort_unstable();
        let src = self.sh.src;
        let mut extra = Vec::new();
        for n in names {
            let hit = src
                .libdirs
                .iter()
                .flat_map(|d| src.libext.iter().map(move |e| normpath(&join(d, &format!("{n}{e}")))))
                .find(|p| !known.contains(p) && is_file(p) && !src.skip.matches(p, false));
            if let Some(p) = hit {
                known.insert(p.clone());
                extra.push(p);
            }
        }
        extra
    }

    /// First definition of every macro, wherever it is: parsed files, the headers they
    /// include, and headers found by a folder scan that nothing includes.
    fn collect_late(&mut self) -> Macros {
        let mut late = Macros::new();
        let mut conflicts: HashMap<Sym, Vec<Rc<Macro>>> = HashMap::new();
        let forced = self.sh.forced;
        let mut add = |name: Sym, m: Rc<Macro>| {
            if forced.contains_key(&name) {
                return;
            }
            match late.get(&name) {
                None => {
                    late.insert(name, m);
                }
                Some(old) if !old.same(&m) => {
                    conflicts.entry(name).or_insert_with(|| vec![old.clone()]).push(m);
                }
                _ => {}
            }
        };
        let mut included: HashSet<Sym> = HashSet::new();
        for e in &self.entries {
            included.extend(&e.out.includes);
            for (name, defs) in &e.out.defined.items {
                for m in defs {
                    add(*name, m.clone());
                }
            }
        }
        self.lonely.clear();
        for h in &self.sh.src.headers {
            let h = self.it.intern(h);
            if included.contains(&h) {
                continue;
            }
            let Some(l) = preproc::header_tokens(h, &mut self.sh.headers, self.it) else { continue };
            for t in l.toks.iter().filter(|t| t.kind() == lexer::DEFINE) {
                let d = &l.defines[t.sym().0 as usize];
                add(d.name, Macro::new(d.params.clone(), d.body.clone(), h, t.line));
            }
            if !l.defines.is_empty() {
                self.lonely.push(h);
            }
        }
        self.late_conflicts = conflicts.into_iter().collect();
        self.late_conflicts.sort_by_key(|c| c.0.str());
        late
    }

    fn defines(&self) -> Vec<DefineRow> {
        let mut rows: preproc::OrdMap<DefineRow> = Default::default();
        let new = |name| DefineRow {
            name, defined: false, value: String::new(), params: None, guard: false, forced: false,
            cmdline: false, tested: vec![], places: vec![],
        };
        for e in &self.entries {
            for (n, locs) in &e.out.tested.items {
                rows.entry(*n, || new(*n)).tested.extend(locs);
            }
            for (n, defs) in &e.out.defined.items {
                let r = rows.entry(*n, || new(*n));
                r.places.extend(defs.iter().map(|m| (m.file, m.line, m.body.to_string())));
            }
        }
        let cmd: HashSet<&str> = self.sh.src.defines.iter().map(|d| d.0.as_str()).collect();
        for n in self.sh.macros.keys().chain(self.sh.forced.keys()) {
            if cmd.contains(n.str()) || self.sh.forced.contains_key(n) {
                rows.entry(*n, || new(*n));
            }
        }
        let mut out: Vec<DefineRow> = rows.items.into_iter().map(|r| r.1).collect();
        for r in &mut out {
            r.guard = self.entries.iter().any(|e| e.out.guards.contains(&r.name));
            r.forced = self.sh.forced.contains_key(&r.name);
            r.cmdline = cmd.contains(r.name.str());
            if let Some(m) = self.sh.macros.get(&r.name) {
                r.defined = true;
                r.value = m.body.to_string();
                r.params = m.params.as_ref().map(|p| p.iter().map(|x| x.0.clone()).collect());
            }
        }
        out.sort_by_cached_key(|r| (r.guard, r.tested.is_empty(), r.name.str().to_lowercase()));
        out
    }
}

fn same_late(a: &Macros, b: &Macros) -> bool {
    a.len() == b.len() && a.iter().all(|(k, m)| b.get(k).is_some_and(|n| n.file == m.file && n.same(m)))
}

impl Design {
    pub fn new(src: SourceSet) -> Design {
        Design { src, ..Default::default() }
    }

    /// Parse everything and link, independent of file order.
    ///
    /// Pass 1 reads the files in the given order.  Every `define seen anywhere is then
    /// collected; if a file used or tested a macro before its `define was read, the
    /// files with directives are read again with that definition.  Everything else is
    /// only resolved once all files are in.
    pub fn build(mut self, progress: Option<Progress>) -> Design {
        std::thread::scope(|s| {
            // plenty of stack for deeply nested statements
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(s, move || {
                    self.build_here(progress);
                    self
                })
                .expect("cannot start a thread")
                .join()
                .unwrap_or_else(|e| std::panic::resume_unwind(e))
        })
    }

    fn build_here(&mut self, progress: Option<Progress>) {
        let t0 = Instant::now();
        let mut guard = sym::lock();
        let it = &mut *guard;
        let forced = self.forced.iter().map(|(k, v)| (it.intern(k), v.clone())).collect();
        let mut b = Builder {
            sh: Shared {
                src: &self.src, forced: &forced, macros: Macros::new(), late: Macros::new(),
                headers: HashMap::new(), resolved: HashMap::new(),
            },
            it, entries: vec![], open_errors: vec![], late_conflicts: vec![], lonely: vec![],
        };
        let mut passes = 0;
        while passes < 3 {
            passes += 1;
            b.one_pass(progress);
            let late = b.collect_late();
            if same_late(&late, &b.sh.late) {
                break;
            }
            b.sh.late = late;
            let late = &b.sh.late;
            let changed = b.entries.iter().flat_map(|e| &e.out.late_deps).any(|(n, m)| {
                match (m, late.get(n)) {
                    (None, None) => false,
                    (Some(a), Some(b)) => !a.same(b),
                    _ => true,
                }
            });
            if !changed {
                break; // nobody asked for a macro whose definition turned up later
            }
        }
        self.defines = b.defines();
        let Builder { entries, open_errors, late_conflicts, lonely, .. } = b;
        self.files = entries.iter().map(|e| e.path).collect();
        let src_warnings: Vec<Warning> = self.src.warnings.iter().map(|w| (NONE, 0, w.clone())).collect();
        self.warnings = src_warnings;
        self.warnings.extend(open_errors);
        self.link(entries, late_conflicts, lonely);
        self.stats = Stats {
            files: self.files.len(),
            units: self.order.len(),
            packages: self.packages.len(),
            undefined: self.undefined.len(),
            passes,
            seconds: t0.elapsed().as_secs_f64(),
        };
        if let Some(p) = progress {
            p(self.files.len(), self.files.len(), "");
        }
    }

    // -- linking ---------------------------------------------------------------
    fn link(&mut self, entries: Vec<Entry>, conflicts: Vec<(Sym, Vec<Rc<Macro>>)>, lonely: Vec<Sym>) {
        let mut w = std::mem::take(&mut self.warnings);
        let mut skipped_units = Vec::new();
        let mut early = Vec::new();
        let mut dup: preproc::OrdMap<Vec<usize>> = Default::default();
        for mut e in entries {
            w.append(&mut e.out.warnings);
            w.append(&mut e.parsed.warnings);
            self.unit_typedefs.append(&mut e.parsed.typedefs);
            self.skipped.append(&mut e.out.skipped);
            early.append(&mut e.out.early);
            for u in e.parsed.units {
                let (name, content, pkg) = (u.name, u.content(), u.kind == UnitKind::Package);
                if self.src.skip.module_skipped(name.str()) {
                    skipped_units.push(name);
                    continue;
                }
                let id = self.all.len();
                self.all.push(u);
                let (index, order) = if pkg {
                    (&mut self.pkg_index, &mut self.packages)
                } else {
                    (&mut self.index, &mut self.order)
                };
                match index.get(&name).copied() {
                    None => {
                        index.insert(name, id);
                        order.push(id);
                    }
                    // Same name twice.  An empty shell (stub / black box) loses to a real
                    // definition whatever the file order; otherwise the first one stays.
                    Some(old) if self.all[old].content() == 0 && content > 0 => {
                        index.insert(name, id);
                        for o in order.iter_mut().filter(|o| **o == old) {
                            *o = id;
                        }
                        dup.entry(name, Vec::new).push(old);
                    }
                    Some(_) => dup.entry(name, Vec::new).push(id),
                }
            }
        }
        self.duplicates = dup.items;
        for (name, others) in &self.duplicates {
            let Some(used) = self.unit(*name) else { continue };
            let list: Vec<String> = others
                .iter()
                .map(|&o| &self.all[o])
                .map(|o| format!("{}:{} ({})", short_path(o.file.str()), o.line, describe(o)))
                .collect();
            w.push((
                used.file,
                used.line,
                format!(
                    "{} {} is defined {} times: using {}:{} ({}); also in {}. To pick another copy, add \
                     the file(s) you don't want to .rtlgraphignore",
                    used.kind.text(), name, others.len() + 1, short_path(used.file.str()), used.line,
                    describe(used), list.join("; ")
                ),
            ));
        }

        let mut seen = HashSet::new();
        for e in &early {
            if seen.insert((e.name, e.file, e.used)) {
                let how = if e.used { "used" } else { "tested by `ifdef" };
                let df = short_path(e.def_file.str());
                let m = format!("`{} {how} before its `define; took the one in {df}:{}", e.name, e.def_line);
                w.push((e.file, e.line, m));
            }
        }
        let borrowed: HashSet<Sym> = early.iter().map(|e| e.name).collect();
        for (name, defs) in &conflicts {
            let places: Vec<String> = defs
                .iter()
                .map(|m| format!("{}:{} ({})", short_path(m.file.str()), m.line, macro_text(m)))
                .collect();
            let mut msg =
                format!("`{name} is defined {} times with different values: {}", defs.len(), places.join("; "));
            if borrowed.contains(name) {
                msg += ". Files that used it before any `define took the first one";
            }
            w.push((defs[0].file, defs[0].line, msg));
        }

        self.index_typedefs();
        let ifaces: HashSet<Sym> = self
            .order
            .iter()
            .map(|&i| &self.all[i])
            .filter(|u| u.kind == UnitKind::Interface)
            .map(|u| u.name)
            .collect();
        for &id in &self.order {
            let mut fix = Vec::new();
            let u = &self.all[id];
            for (k, p) in u.ports.iter().enumerate() {
                let known = ifaces.contains(&p.dtype);
                let mut is_if = p.is_interface;
                if known && !is_if {
                    fix.push((k, true));
                    is_if = true;
                } else if p.direction.is_empty()
                    && !is_if
                    && !p.dtype.is_empty()
                    && self.lookup_typedef(p.dtype.str(), Some(u)).is_none()
                    && p.packed.is_empty()
                {
                    // untyped/unknown: most likely an interface defined elsewhere
                    fix.push((k, false));
                    is_if = true;
                }
                if is_if && !known && p.dtype != kw::INTERFACE && !p.dtype.is_empty() {
                    let m = format!("port {} of {}: interface or type {} is not defined", p.name, u.name, p.dtype);
                    w.push((p.file, p.line, m));
                }
            }
            for pkg in &u.imports {
                if !self.pkg_index.contains_key(pkg) {
                    w.push((u.file, u.line, format!("package {pkg} (imported by {}) is not defined", u.name)));
                }
            }
            for (k, i) in u.instances.iter().enumerate() {
                let p = self.parents.entry(i.type_name).or_default();
                if p.last() != Some(&u.name) {
                    p.push(u.name);
                }
                if !i.is_gate
                    && !self.index.contains_key(&i.type_name)
                    && !has(i.type_name, F_GATE)
                    && !self.src.skip.module_skipped(i.type_name.str())
                {
                    self.undefined.entry(i.type_name).or_insert((id, k, 0)).2 += 1;
                }
            }
            for (k, clear) in fix {
                let p = &mut self.all[id].ports[k];
                p.is_interface = true;
                if clear {
                    p.direction = NONE;
                }
            }
        }
        for p in self.parents.values_mut() {
            p.sort_unstable_by_key(|s| s.str());
        }
        let mut missing: Vec<_> = self.undefined.iter().collect();
        missing.sort_unstable_by_key(|m| m.0.str());
        for (name, &(unit, k, n)) in missing {
            let u = &self.all[unit];
            let i = &u.instances[k];
            let more = if n == 1 { String::new() } else { format!(" and {} more place(s)", n - 1) };
            let m = format!("no definition for module {name} (instance {} in {}{more})", i.name, u.name);
            w.push((i.file, i.line, m));
        }
        if !self.src.skipped.is_empty() || !skipped_units.is_empty() {
            let mut names: Vec<String> = self
                .src
                .skipped
                .iter()
                .map(|f| short_path(f) + if is_dir(f) { "/" } else { "" })
                .chain(skipped_units.iter().map(|u| format!("module {u}")))
                .collect();
            let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
            names.truncate(12);
            let mut lists = self.src.skip.files.iter().map(|f| short_path(f)).collect::<Vec<_>>().join(", ");
            if lists.is_empty() {
                lists = "the skip list".into();
            }
            w.push((NONE, 0, format!("not read because of {lists}: {}{more}", names.join(", "))));
        }
        for h in lonely {
            let m = "header is not `included by any file; its `defines are only used where a macro would \
                     otherwise be undefined";
            w.push((h, 0, m.into()));
        }
        self.warnings = w;
    }

    fn index_typedefs(&mut self) {
        for (i, t) in self.unit_typedefs.iter().enumerate() {
            self.td_all.entry(t.name.str()).or_insert(TdRef { unit: usize::MAX, i });
        }
        for &p in &self.packages {
            for (i, t) in self.all[p].typedefs.iter().enumerate() {
                self.td_all.entry(t.name.str()).or_insert(TdRef { unit: p, i });
                self.td_pkg.entry((p, t.name.str())).or_insert(i);
            }
        }
        self.pkg_named = self.packages.iter().map(|&p| (self.all[p].name.str(), p)).collect();
        let done = RefCell::default();
        for &p in &self.packages {
            self.package_vals(self.all[p].name.str(), &done);
        }
        self.pkg_vals = Arc::new(done.into_inner());
    }

    // -- queries ---------------------------------------------------------------
    /// A module, interface, program, checker or UDP.
    pub fn module(&self, name: Sym) -> Option<&Unit> {
        self.index.get(&name).map(|&i| &self.all[i])
    }
    pub fn package(&self, name: Sym) -> Option<&Unit> {
        self.pkg_index.get(&name).map(|&i| &self.all[i])
    }
    pub fn unit(&self, name: Sym) -> Option<&Unit> {
        self.module(name).or_else(|| self.package(name))
    }
    pub fn units(&self) -> impl Iterator<Item = &Unit> {
        self.order.iter().map(|&i| &self.all[i])
    }
    pub fn module_named(&self, name: &str) -> Option<&Unit> {
        self.units().find(|u| u.name.str() == name)
    }
    pub fn unit_named(&self, name: &str) -> Option<&Unit> {
        self.module_named(name)
            .or_else(|| self.packages.iter().map(|&i| &self.all[i]).find(|u| u.name.str() == name))
    }
    pub fn parents(&self, name: Sym) -> &[Sym] {
        self.parents.get(&name).map_or(&[], |v| v)
    }

    pub fn inst_kind(&self, i: &Instance) -> &'static str {
        if i.is_gate || has(i.type_name, F_GATE) {
            return "gate";
        }
        match self.module(i.type_name) {
            Some(u) => u.kind.text(),
            None if self.src.skip.module_skipped(i.type_name.str()) => "skipped",
            None => "unresolved",
        }
    }

    /// Starting points for the hierarchy: modules nothing instantiates, plus a module
    /// for every part of the design those can't reach, with the reason it was added.
    pub fn tops(&self) -> Vec<(&Unit, Option<String>)> {
        let is_mod = |u: &&Unit| matches!(u.kind, UnitKind::Module | UnitKind::Program);
        let by_size = |v: &mut Vec<&Unit>| v.sort_by_key(|u| (usize::MAX - u.instances.len(), u.name.str()));
        let mut roots: Vec<&Unit> =
            self.units().filter(is_mod).filter(|u| !self.parents.contains_key(&u.name)).collect();
        by_size(&mut roots);
        let mut reach: HashSet<Sym> = HashSet::new();
        let mark = |name: Sym, reach: &mut HashSet<Sym>| {
            let mut stack = vec![name];
            while let Some(n) = stack.pop() {
                if !reach.insert(n) {
                    continue;
                }
                let Some(u) = self.module(n) else { continue };
                let mut last = kw::EMPTY;
                for t in u.instances.iter().map(|i| i.type_name) {
                    if t != last && self.index.contains_key(&t) && !reach.contains(&t) {
                        stack.push(t);
                    }
                    last = t;
                }
            }
        };
        for u in &roots {
            mark(u.name, &mut reach);
        }
        let mut out: Vec<(&Unit, Option<String>)> = roots.into_iter().map(|u| (u, None)).collect();
        let mut rest: Vec<&Unit> = self.units().filter(is_mod).filter(|u| !reach.contains(&u.name)).collect();
        by_size(&mut rest);
        for u in rest {
            if reach.contains(&u.name) {
                continue;
            }
            let ps = self.parents(u.name);
            let mut kinds: Vec<&str> =
                ps.iter().filter_map(|p| self.module(*p)).map(|p| p.kind.text()).collect();
            kinds.sort_unstable();
            kinds.dedup();
            let names = |n: usize| ps.iter().take(n).map(|p| p.str()).collect::<Vec<_>>().join(", ");
            let why = if ps.contains(&u.name) {
                "it instantiates itself".to_string()
            } else if !ps.is_empty() && kinds.iter().all(|k| matches!(*k, "interface" | "checker")) {
                format!("only instantiated inside {} {}", kinds.join("/"), names(usize::MAX))
            } else {
                let more = if ps.len() > 4 { " ..." } else { "" };
                format!("instantiated by {}{more}, which no top module reaches (a loop of instances)", names(4))
            };
            mark(u.name, &mut reach);
            out.push((u, Some(why)));
        }
        out
    }

    fn td(&self, r: TdRef) -> &Typedef {
        if r.unit == usize::MAX { &self.unit_typedefs[r.i] } else { &self.all[r.unit].typedefs[r.i] }
    }

    pub fn lookup_typedef<'a>(&'a self, dtype: &str, unit: Option<&'a Unit>) -> Option<&'a Typedef> {
        let mut name = dtype.trim();
        for w in TYPE_WORDS {
            if let Some(r) = name.strip_prefix(w).and_then(|r| r.strip_prefix(' ')) {
                name = r;
            }
        }
        let name = name.split_whitespace().next()?;
        if builtin_width(name).is_some() {
            return None;
        }
        let in_pkg = |p: usize, n: &str| self.td_pkg.get(&(p, n)).map(|&i| &self.all[p].typedefs[i]);
        if let Some((pkg, tn)) = name.rsplit_once("::") {
            let p = self.packages.iter().copied().find(|&p| self.all[p].name.str() == pkg)?;
            return in_pkg(p, tn);
        }
        if let Some(u) = unit {
            if let Some(t) = u.typedefs.iter().find(|t| t.name.str() == name) {
                return Some(t);
            }
            for i in &u.imports {
                if let Some(t) = self.pkg_index.get(i).and_then(|&p| in_pkg(p, name)) {
                    return Some(t);
                }
            }
        }
        self.td_all.get(name).map(|&r| self.td(r))
    }

    /// Constants of a package: parameters, enum items, and what it imports.
    fn package_vals(&self, name: &str, done: &RefCell<Packages>) -> Arc<Vals> {
        if let Some(v) = done.borrow().get(name) {
            return v.clone();
        }
        let Some(&p) = self.pkg_named.get(name) else { return Arc::default() };
        let p = &self.all[p];
        let name = p.name.str();
        done.borrow_mut().insert(name, Arc::default()); // packages that use each other end here
        let mut env = Vals::new();
        for i in &p.imports {
            env.extend(self.package_vals(i.str(), done).iter().map(|(k, v)| (*k, v.clone())));
        }
        let value = |env: &Vals, text: &str| evaluate(text, &InPackage { design: self, name, vals: env, done });
        for x in &p.params {
            if let Some(v) = value(&env, x.value.str()).and_then(|v| v.typed(x.dtype.str())) {
                env.insert(x.name.str(), v);
            }
        }
        for t in p.typedefs.iter().filter(|t| t.kind == TdKind::Enum) {
            let mut next = Val::Int(0.into());
            for it in &t.items {
                let (n, v) = it.str().split_once('=').unwrap_or((it.str(), ""));
                if let Some(x) = value(&env, v) {
                    next = x;
                }
                env.insert(n.trim(), next.clone());
                next = match next {
                    Val::Int(i) => Val::Int(i + 1),
                    Val::Float(f) => Val::Float(f + 1.0),
                };
            }
        }
        let env = Arc::new(env);
        done.borrow_mut().insert(name, env.clone());
        env
    }

    fn package_env(&self, name: Sym) -> Arc<Vals> {
        self.pkg_vals.get(name.str()).cloned().unwrap_or_default()
    }

    /// Nothing of its own, but pkg::NAME works.
    fn empty_env(&self) -> Env {
        Env { packages: self.pkg_vals.clone(), ..Default::default() }
    }

    /// A unit's parameters with their default values.
    pub fn default_env(&self, u: &Unit) -> Arc<Env> {
        if let Some(e) = self.unit_envs.borrow().get(&u.name) {
            return e.clone();
        }
        let e = Arc::new(self.param_env(u, &[], None));
        if self.module(u.name).is_some_and(|m| std::ptr::eq(m, u)) {
            self.unit_envs.borrow_mut().insert(u.name, e.clone());
        }
        e
    }

    /// A unit's parameters; `overrides` are an instance's #( ), evaluated in `parent`.
    pub fn param_env(&self, u: &Unit, overrides: &[(Sym, Sym)], parent: Option<&Env>) -> Env {
        let mut env = self.empty_env();
        env.bases = u.imports.iter().map(|i| self.package_env(*i)).collect();
        let mut over: HashMap<Sym, Sym> = HashMap::new();
        let mut plain = u.params.iter().filter(|p| !p.local);
        for &(name, text) in overrides {
            if !name.is_none() {
                over.insert(name, text);
            } else if let Some(p) = plain.next() {
                over.insert(p.name, text);
            }
        }
        for p in &u.params {
            let o = if p.local { None } else { over.get(&p.name).copied() };
            let text = o.unwrap_or(p.value);
            if p.is_type {
                env.types.insert(p.name.str(), text);
                continue;
            }
            let v = match (o, parent) {
                (Some(_), Some(pe)) => evaluate(text.str(), pe),
                (Some(_), None) => evaluate(text.str(), &self.empty_env()),
                _ => None,
            };
            if let Some(v) = v.or_else(|| evaluate(text.str(), &env)).and_then(|v| v.typed(p.dtype.str())) {
                env.vals.insert(p.name.str(), v);
            }
        }
        env
    }

    /// Total bit width of a type, or None if unknown.
    fn type_width<S: AsRef<str>>(
        &self, dtype: &str, packed: &[S], unit: Option<&Unit>, env: &Env, depth: u32,
    ) -> Option<i128> {
        if depth > 16 {
            return None;
        }
        let core = dtype.split_whitespace().find(|w| !TYPE_WORDS.contains(w)).unwrap_or("");
        let mut base = if let Some(w) = builtin_width(core) {
            w
        } else if let Some(t) = env.types.get(core) {
            let (tc, dims) = split_type_dims(t.str());
            if tc == core {
                return None;
            }
            self.type_width(&tc, &dims, unit, env, depth + 1)?
        } else {
            self.typedef_width(self.lookup_typedef(core, unit)?, depth + 1)?
        };
        for d in packed {
            base = base.checked_mul(dim_size(d.as_ref(), env)?.to_i128()?)?;
        }
        Some(base)
    }

    fn typedef_width(&self, td: &Typedef, depth: u32) -> Option<i128> {
        let key = (td.scope, td.name);
        if let Some(w) = self.td_widths.borrow().get(&key) {
            return *w;
        }
        let w = self.typedef_width_now(td, depth);
        if depth <= 2 {
            self.td_widths.borrow_mut().insert(key, w);
        }
        w
    }

    /// The names a typedef's own text can use: values, and the unit it is in.
    pub fn typedef_scope(&self, td: &Typedef) -> (Arc<Env>, Option<&Unit>) {
        if let Some(p) = self.package(td.scope) {
            (Arc::new(Env { bases: vec![self.package_env(td.scope)], ..self.empty_env() }), Some(p))
        } else if let Some(u) = self.module(td.scope) {
            (self.default_env(u), Some(u))
        } else {
            (Arc::new(self.empty_env()), None)
        }
    }

    pub fn width_of(&self, dtype: Sym, packed: &[Sym], unit: Option<&Unit>, env: &Env) -> Option<i128> {
        let packed: Vec<&str> = packed.iter().map(|s| s.str()).collect();
        self.type_width(dtype.str(), &packed, unit, env, 0)
    }

    pub fn width_of_typedef(&self, td: &Typedef) -> Option<i128> {
        self.typedef_width(td, 0)
    }

    fn typedef_width_now(&self, td: &Typedef, depth: u32) -> Option<i128> {
        let (env, scope) = self.typedef_scope(td);
        if matches!(td.kind, TdKind::Enum | TdKind::Alias) {
            let (core, dims) = split_type_dims(td.base.str());
            return self.type_width(&core, &dims, scope, &env, depth + 1);
        }
        let (mut sum, mut max) = (0i128, 0);
        for m in &td.members {
            let packed: Vec<&str> = m.packed.iter().map(|s| s.str()).collect();
            let mut w = self.type_width(m.dtype.str(), &packed, scope, &env, depth + 1)?;
            for d in &m.unpacked {
                w = w.checked_mul(dim_size(d.str(), &*env)?.to_i128()?)?;
            }
            sum = sum.checked_add(w)?;
            max = max.max(w);
        }
        Some(if td.kind == TdKind::Union { max } else { sum })
    }

    pub fn port_width(&self, u: &Unit, p: &Port, env: &Env) -> Option<i128> {
        if p.is_interface {
            return None;
        }
        let packed: Vec<&str> = p.packed.iter().map(|s| s.str()).collect();
        self.type_width(p.dtype.str(), &packed, Some(u), env, 0)
    }

    /// The struct or union behind a type name, if it is one.
    pub fn struct_of<'a>(&'a self, dtype: &str, unit: &'a Unit) -> Option<&'a Typedef> {
        let mut td = self.lookup_typedef(dtype, Some(unit))?;
        for _ in 0..8 {
            if td.kind != TdKind::Alias {
                break;
            }
            td = self.lookup_typedef(td.base.str(), Some(unit))?;
        }
        matches!(td.kind, TdKind::Struct | TdKind::Union).then_some(td)
    }

    /// Why a module may look different from what you expect: other definitions, code
    /// that is switched off, warnings inside it.
    pub fn notes_for(&self, u: &Unit) -> Vec<String> {
        let mut notes = Vec::new();
        for o in self.duplicates.iter().filter(|d| d.0 == u.name).flat_map(|d| &d.1) {
            let o = &self.all[*o];
            notes.push(format!(
                "another definition in {}:{} ({}) is not used", short_path(o.file.str()), o.line, describe(o)
            ));
        }
        let inside = |f: Sym, l: u32| f == u.file && u.line <= l && l <= u.end_line;
        for s in self.skipped.iter().filter(|s| inside(s.file, s.first)) {
            let c = s.cond.str().trim_start_matches('(').trim_end_matches(')');
            notes.push(format!(
                "lines {}-{} are switched off: they need `{}, which is false",
                s.first, s.last, if c.is_empty() { "?" } else { c }
            ));
        }
        for (f, line, msg) in &self.warnings {
            if inside(*f, *line) && !msg.contains(" is defined ") {
                notes.push(format!("line {line}: {msg}"));
            }
        }
        for m in self.check_instances(u) {
            notes.push(format!(
                "line {}: {} {} looks like an instance but isn't shown ({})  |  {}",
                m.line, m.type_name, m.name, m.reason, m.text
            ));
        }
        notes
    }
}
