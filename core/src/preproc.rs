//! Preprocessor working on lexer tokens: `define/`undef, `ifdef and friends (with the
//! SV-2023 expression form), `include, and macro expansion with arguments, defaults,
//! `` pasting and `" strings.
//!
//! Every output token remembers its file and the `ifdef condition it was active under.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::filelist::{canon_path, SourceSet};
use crate::kw;
use crate::lexer::{self, Define, Lexed, Params, Tok, DEFINE, DIR, ID, INCLUDE, NUM, OP, STR};
use crate::pathutil::{dirname, join};
use crate::sym::{Interner, Sym};

const MAX_DEPTH: usize = 64;
/// Characters one macro use may expand to, nested uses included.  A macro that ends up in
/// its own arguments can double at every level, which the depth limit alone does not stop.
/// Every use counts 20 on top of its text, so that many tiny ones stop soon as well.
const MAX_TEXT: usize = 2_000_000;

pub struct Macro {
    pub params: Params,
    pub body: Rc<str>,
    pub file: Sym,
    pub line: u32,
    /// tokens of the body, for macros without parameters
    lexed: OnceCell<Rc<Lexed>>,
}

impl Macro {
    pub fn new(params: Params, body: Rc<str>, file: Sym, line: u32) -> Rc<Macro> {
        Rc::new(Macro { params, body, file, line, lexed: OnceCell::new() })
    }
    pub fn same(&self, o: &Macro) -> bool {
        self.params == o.params && self.body == o.body
    }
}

pub type Macros = HashMap<Sym, Rc<Macro>>;
pub type Warning = (Sym, u32, String);

pub struct Early {
    pub name: Sym,
    pub used: bool,
    pub file: Sym,
    pub line: u32,
    pub def_file: Sym,
    pub def_line: u32,
}

pub struct Skipped {
    pub file: Sym,
    pub first: u32,
    pub last: u32,
    pub cond: Sym,
}

/// A map that remembers insertion order.
pub struct OrdMap<V> {
    idx: HashMap<Sym, usize>,
    pub items: Vec<(Sym, V)>,
}
impl<V> Default for OrdMap<V> {
    fn default() -> Self {
        OrdMap { idx: HashMap::new(), items: Vec::new() }
    }
}
impl<V> OrdMap<V> {
    pub fn get(&self, k: Sym) -> Option<&V> {
        self.idx.get(&k).map(|&i| &self.items[i].1)
    }
    pub fn entry(&mut self, k: Sym, new: impl FnOnce() -> V) -> &mut V {
        let i = *self.idx.entry(k).or_insert_with(|| {
            self.items.push((k, new()));
            self.items.len() - 1
        });
        &mut self.items[i].1
    }
}

#[derive(Default)]
pub struct Output {
    pub toks: Vec<Tok>,
    pub ctxs: Vec<(Sym, Sym)>,
    /// (first token, ctx) runs
    pub runs: Vec<(u32, u32)>,
    pub includes: Vec<Sym>,
    pub tested: OrdMap<Vec<(Sym, u32)>>,
    pub defined: OrdMap<Vec<Rc<Macro>>>,
    pub guards: HashSet<Sym>,
    pub warnings: Vec<Warning>,
    pub early: Vec<Early>,
    pub skipped: Vec<Skipped>,
    /// macros looked for in the design-wide table, with whether one was there
    pub late_deps: HashMap<Sym, Option<Rc<Macro>>>,
}

/// State shared by all files of a build.
pub struct Shared<'a> {
    pub src: &'a SourceSet,
    pub forced: &'a HashMap<Sym, Option<String>>,
    pub macros: Macros,
    pub late: Macros,
    pub headers: HashMap<Sym, Rc<Lexed>>,
    pub resolved: HashMap<(Sym, Sym), Option<Sym>>,
}

struct Cond {
    parent: bool,
    active: bool,
    taken: bool,
    label: String,
    prev: Vec<String>,
    skip_from: Option<u32>,
}

struct Frame {
    src: Rc<Lexed>,
    i: usize,
    file: Sym,
    line: Option<u32>,
    is_file: bool,
    depth: usize,
}

struct Pre<'a, 'b> {
    sh: &'a mut Shared<'b>,
    it: &'a mut Interner,
    res: Output,
    own: HashMap<Sym, HashSet<Sym>>,
    ctx_ids: HashMap<(Sym, Sym), u32>,
    conds: Vec<Cond>,
    stack: Vec<Frame>,
    cur_file: Sym,
    cond_label: Sym,
    active: bool,
    cur_ctx: u32,
    expanded: usize,
    too_deep: bool,
}

fn own_defines(l: &Lexed) -> HashSet<Sym> {
    l.toks.iter().filter(|t| t.kind() == DEFINE).map(|t| l.defines[t.sym().0 as usize].name).collect()
}

pub fn header_tokens(path: Sym, sh: &mut HashMap<Sym, Rc<Lexed>>, it: &mut Interner) -> Option<Rc<Lexed>> {
    if let Some(l) = sh.get(&path) {
        return Some(l.clone());
    }
    let text = lexer::read_text(path.str()).ok()?;
    let l = Rc::new(lexer::lex(&text, it));
    sh.insert(path, l.clone());
    Some(l)
}

pub fn run(path: Sym, lexed: Lexed, sh: &mut Shared, it: &mut Interner) -> Output {
    let n = lexed.toks.len();
    let lexed = Rc::new(lexed);
    let mut p = Pre {
        sh, it, res: Output::default(), own: HashMap::new(), ctx_ids: HashMap::new(), conds: vec![],
        stack: vec![], cur_file: path, cond_label: kw::EMPTY, active: true, cur_ctx: 0,
        expanded: 0, too_deep: false,
    };
    p.res.toks.reserve(n);
    p.cur_ctx = p.ctx();
    p.own.insert(path, own_defines(&lexed));
    p.detect_guard(&lexed);
    p.stack.push(Frame { src: lexed, i: 0, file: path, line: None, is_file: true, depth: 0 });
    p.main();
    if !p.conds.is_empty() {
        let m = format!("missing `endif ({} open)", p.conds.len());
        p.res.warnings.push((path, 0, m));
    }
    p.res
}

enum Item {
    T(Tok),
    Def(Rc<Define>, u32),
}

fn negated(prev: &[String]) -> String {
    prev.iter()
        .map(|p| match p.strip_prefix('!') {
            Some(x) => x.to_string(),
            None => format!("!{p}"),
        })
        .collect::<Vec<_>>()
        .join(" && ")
}

impl Pre<'_, '_> {
    fn warn(&mut self, line: u32, msg: String) {
        self.res.warnings.push((self.cur_file, line, msg));
    }

    fn lookup_late(&mut self, name: Sym, record: bool, line: u32, used: bool) -> Option<Rc<Macro>> {
        if let Some(m) = self.sh.macros.get(&name) {
            return Some(m.clone());
        }
        if !record || self.sh.forced.contains_key(&name) {
            return None;
        }
        if self.own.get(&self.cur_file).is_some_and(|o| o.contains(&name)) {
            return None;
        }
        let lm = self.sh.late.get(&name).cloned();
        self.res.late_deps.entry(name).or_insert_with(|| lm.clone());
        let lm = lm?;
        if lm.file == self.cur_file {
            return None;
        }
        self.res.early.push(Early {
            name, used, file: self.cur_file, line, def_file: lm.file, def_line: lm.line,
        });
        Some(lm)
    }

    fn close_skip(&mut self, line: u32) {
        if let Some(c) = self.conds.last_mut() {
            if let Some(first) = c.skip_from.take() {
                let cond = self.it.intern(&c.label);
                self.res.skipped.push(Skipped { file: self.cur_file, first, last: line, cond });
            }
        }
    }

    fn open_skip(&mut self, line: u32) {
        if let Some(c) = self.conds.last_mut() {
            if c.parent && !c.active {
                c.skip_from = Some(line);
            }
        }
    }

    fn ctx(&mut self) -> u32 {
        let key = (self.cur_file, self.cond_label);
        let ctxs = &mut self.res.ctxs;
        *self.ctx_ids.entry(key).or_insert_with(|| {
            ctxs.push(key);
            ctxs.len() as u32 - 1
        })
    }

    fn refresh_cond(&mut self) {
        let l: Vec<&str> = self.conds.iter().map(|c| c.label.as_str()).filter(|s| !s.is_empty()).collect();
        self.cond_label = self.it.intern(&l.join(" && "));
        self.active = self.conds.last().map_or(true, |c| c.active);
        self.cur_ctx = self.ctx();
    }

    #[inline]
    fn next(&mut self) -> Option<Tok> {
        loop {
            let fr = self.stack.last_mut()?;
            if let Some(&t) = fr.src.toks.get(fr.i) {
                fr.i += 1;
                return Some(match fr.line {
                    Some(l) => Tok::new(t.kind(), t.sym(), l),
                    None => t,
                });
            }
            let was_file = fr.is_file;
            self.stack.pop();
            if was_file {
                if let Some(f) = self.stack.last() {
                    self.cur_file = f.file;
                }
                self.cur_ctx = self.ctx();
            }
        }
    }

    /// Next token, with the define it carries (its number is only valid in its frame).
    fn next_item(&mut self) -> Option<Item> {
        let t = self.next()?;
        if t.kind() == DEFINE {
            let d = self.stack.last()?.src.defines[t.sym().0 as usize].clone();
            return Some(Item::Def(d, t.line));
        }
        Some(Item::T(t))
    }

    fn note_tested(&mut self, name: Sym, line: u32) {
        let f = self.cur_file;
        let l = self.res.tested.entry(name, Vec::new);
        if l.len() < 50 {
            l.push((f, line));
        }
    }

    /// The operand of `ifdef/`ifndef/`elsif: (value, label)
    fn read_condition(&mut self, line: u32, record: bool) -> (bool, String) {
        let Some(t) = self.next() else { return (false, "?".into()) };
        if t.sym() == kw::LPAREN && t.kind() == OP {
            let (mut ops, mut labels, mut depth) = (Vec::new(), Vec::new(), 1);
            while let Some(u) = self.next() {
                let s = u.sym();
                if u.kind() == OP && s == kw::LPAREN {
                    depth += 1;
                } else if u.kind() == OP && s == kw::RPAREN {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                if u.kind() == DEFINE {
                    continue;
                }
                labels.push(s.str());
                if u.kind() == ID {
                    self.note_tested(s, line);
                    ops.push(C::Val(self.lookup_late(s, record, line, false).is_some()));
                } else {
                    match s {
                        kw::AND2 => ops.push(C::And),
                        kw::OR2 => ops.push(C::Or),
                        kw::BANG => ops.push(C::Not),
                        kw::LPAREN => ops.push(C::Open),
                        kw::RPAREN => ops.push(C::Close),
                        kw::ARROW => ops.push(C::Le),
                        kw::IFF2 => ops.push(C::Eq),
                        _ => {}
                    }
                }
            }
            return (eval_cond(&ops), format!("({})", labels.join(" ")));
        }
        if t.kind() == DEFINE {
            return (false, "?".into());
        }
        let name = t.sym();
        self.note_tested(name, line);
        (self.lookup_late(name, record, line, false).is_some(), name.str().to_string())
    }

    fn resolve_include(&mut self, raw: Sym, line: u32) -> Option<Sym> {
        let mut s = raw.str().trim().to_string();
        for _ in 0..MAX_DEPTH {
            if !s.starts_with('`') {
                break;
            }
            let b = s.as_bytes();
            let mut e = 1;
            while e < b.len() && lexer::is_word(b[e]) {
                e += 1;
            }
            let name = self.it.intern(&s[1..e]);
            match self.sh.macros.get(&name) {
                Some(m) => s = m.body.trim().to_string(),
                None => break,
            }
        }
        let (fname, quoted) = match (s.strip_prefix('"'), s.strip_prefix('<')) {
            (Some(r), _) if r.find('"').is_some_and(|k| k > 0) => (r[..r.find('"')?].to_string(), true),
            (_, Some(r)) if r.find('>').is_some_and(|k| k > 0) => (r[..r.find('>')?].to_string(), false),
            _ => {
                self.warn(line, format!("cannot read `include {s}"));
                return None;
            }
        };
        let key = (self.cur_file, self.it.intern(&s));
        let hit = match self.sh.resolved.get(&key) {
            Some(r) => *r,
            None => {
                let mut cands = Vec::new();
                if quoted {
                    cands.push(join(dirname(self.cur_file.str()), &fname));
                }
                cands.extend(self.sh.src.incdirs.iter().map(|d| join(d, &fname)));
                if quoted {
                    cands.push(fname.clone());
                }
                let r = cands
                    .iter()
                    .find(|c| std::path::Path::new(c).is_file())
                    .map(|c| self.it.intern(&canon_path(c)));
                self.sh.resolved.insert(key, r);
                r
            }
        };
        if hit.is_none() {
            self.warn(line, format!("`include file not found: {fname}"));
        }
        hit
    }

    fn detect_guard(&mut self, l: &Lexed) {
        if let [a, b, c, ..] = l.toks[..] {
            if a.kind() == DIR && a.sym() == kw::IFNDEF && c.kind() == DEFINE && b.kind() == ID {
                let d = l.defines[c.sym().0 as usize].name;
                if d == b.sym() {
                    self.res.guards.insert(d);
                }
            }
        }
    }

    fn push(&mut self, src: Rc<Lexed>, line: Option<u32>, depth: usize) {
        self.stack.push(Frame { src, i: 0, file: self.cur_file, line, is_file: false, depth });
    }

    fn put_back(&mut self, item: Item, depth: usize) {
        let l = match item {
            Item::T(t) => Lexed { toks: vec![t], defines: vec![], directives: false },
            Item::Def(d, line) => {
                Lexed { toks: vec![Tok::new(DEFINE, Sym(0), line)], defines: vec![d], directives: true }
            }
        };
        self.push(Rc::new(l), None, depth);
    }

    /// Ok(args) or, when no '(' follows, Err(the token read instead).
    fn read_macro_args(&mut self) -> Result<Vec<String>, Option<Item>> {
        match self.next_item() {
            Some(Item::T(t)) if t.kind() == OP && t.sym() == kw::LPAREN => {}
            other => return Err(other),
        }
        let (mut args, mut cur, mut first, mut depth) = (Vec::new(), String::new(), true, 1);
        while let Some(u) = self.next() {
            let s = u.sym();
            if u.kind() == OP {
                match s {
                    kw::LPAREN | kw::LBRACK | kw::LBRACE | kw::TICKBRACE => depth += 1,
                    kw::RPAREN | kw::RBRACK | kw::RBRACE => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    kw::COMMA if depth == 1 => {
                        args.push(std::mem::take(&mut cur));
                        first = true;
                        continue;
                    }
                    _ => {}
                }
            }
            if !first {
                cur.push(' ');
            }
            first = false;
            match u.kind() {
                DIR => {
                    cur.push('`');
                    cur.push_str(s.str());
                }
                DEFINE => {}
                _ => cur.push_str(s.str()),
            }
        }
        args.push(cur);
        Ok(args)
    }

    #[inline]
    fn emit(&mut self, kind: u8, s: Sym, line: u32) {
        if self.res.runs.last().map_or(true, |r| r.1 != self.cur_ctx) {
            self.res.runs.push((self.res.toks.len() as u32, self.cur_ctx));
        }
        self.res.toks.push(Tok::new(kind, s, line));
    }

    fn main(&mut self) {
        while let Some(t) = self.next() {
            match t.kind() {
                DIR => self.directive(t.sym(), t.line),
                DEFINE => {
                    if !self.active {
                        continue;
                    }
                    let Some(fr) = self.stack.last() else { continue };
                    let d = fr.src.defines[t.sym().0 as usize].clone();
                    let m = Macro::new(d.params.clone(), d.body.clone(), self.cur_file, t.line);
                    let l = self.res.defined.entry(d.name, Vec::new);
                    if l.len() < 20 {
                        l.push(m.clone());
                    }
                    if !self.sh.forced.contains_key(&d.name) {
                        self.sh.macros.insert(d.name, m);
                    }
                }
                INCLUDE => {
                    if self.active {
                        self.include(t.sym(), t.line);
                    }
                }
                k => {
                    if self.active {
                        self.emit(k, t.sym(), t.line);
                    }
                }
            }
        }
    }

    fn include(&mut self, raw: Sym, line: u32) {
        let Some(p) = self.resolve_include(raw, line) else { return };
        if self.stack.len() > MAX_DEPTH {
            self.warn(line, "`include nesting too deep".into());
            return;
        }
        let Some(l) = header_tokens(p, &mut self.sh.headers, self.it) else { return };
        self.own.entry(p).or_insert_with(|| own_defines(&l));
        if !self.res.includes.contains(&p) {
            self.res.includes.push(p);
        }
        self.detect_guard(&l);
        let depth = self.stack.last().map_or(0, |f| f.depth);
        self.stack.push(Frame { src: l, i: 0, file: p, line: None, is_file: true, depth });
        self.cur_file = p;
        self.cur_ctx = self.ctx();
    }

    fn directive(&mut self, name: Sym, line: u32) {
        match name {
            kw::IFDEF | kw::IFNDEF => {
                let parent = self.active;
                let (mut val, mut label) = self.read_condition(line, parent);
                if name == kw::IFNDEF {
                    val = !val;
                    label = format!("!{label}");
                }
                self.conds.push(Cond {
                    parent, active: parent && val, taken: val, prev: vec![label.clone()], label, skip_from: None,
                });
                self.open_skip(line);
                self.refresh_cond();
            }
            kw::ELSIF => {
                let Some(c) = self.conds.last() else {
                    self.warn(line, "`elsif without `ifdef".into());
                    return;
                };
                let (parent, taken) = (c.parent, c.taken);
                self.close_skip(line);
                let (val, label) = self.read_condition(line, parent && !taken);
                if let Some(c) = self.conds.last_mut() {
                    c.active = parent && !taken && val;
                    c.taken = taken || val;
                    c.label = format!("{} && {}", negated(&c.prev), label);
                    c.prev.push(label);
                }
                self.open_skip(line);
                self.refresh_cond();
            }
            kw::ELSE => {
                if self.conds.is_empty() {
                    self.warn(line, "`else without `ifdef".into());
                    return;
                }
                self.close_skip(line);
                if let Some(c) = self.conds.last_mut() {
                    c.active = c.parent && !c.taken;
                    c.taken = true;
                    c.label = negated(&c.prev);
                }
                self.open_skip(line);
                self.refresh_cond();
            }
            kw::ENDIF => {
                if self.conds.is_empty() {
                    self.warn(line, "`endif without `ifdef".into());
                    return;
                }
                self.close_skip(line);
                self.conds.pop();
                self.refresh_cond();
            }
            _ if !self.active => {}
            kw::UNDEF => {
                if let Some(u) = self.next() {
                    if u.kind() != DEFINE && !self.sh.forced.contains_key(&u.sym()) {
                        self.sh.macros.remove(&u.sym());
                    }
                }
            }
            kw::UNDEFINEALL => {
                let forced = self.sh.forced;
                self.sh.macros.retain(|k, _| forced.contains_key(k));
            }
            kw::FILE => {
                let s = self.it.intern(&format!("\"{}\"", self.cur_file.str().replace('\\', "/")));
                self.emit(STR, s, line);
            }
            kw::LINE => {
                let s = self.it.intern(&line.to_string());
                self.emit(NUM, s, line);
            }
            _ => self.expand(name, line),
        }
    }

    /// Count the text of one more expansion.  True once the macro use has gone over the
    /// limit, with one warning when it does.
    fn too_long(&mut self, text: &str, name: Sym, line: u32) -> bool {
        let before = self.expanded;
        self.expanded += text.chars().count() + 20;
        if self.expanded > MAX_TEXT && before <= MAX_TEXT {
            self.warn(line, format!("macro text too long at `{name}, the rest is left out"));
        }
        self.expanded > MAX_TEXT
    }

    fn expand(&mut self, name: Sym, line: u32) {
        let depth = self.stack.last().map_or(0, |f| f.depth);
        let Some(m) = self.lookup_late(name, true, line, true) else {
            match self.read_macro_args() {
                // `NAME(...) we know nothing about: leave the whole call out.  Kept in, it
                // reads like an instance and swallows the next statement.
                Ok(_) => self.warn(line, format!("undefined macro `{name}(...) left out")),
                Err(back) => {
                    self.warn(line, format!("undefined macro `{name}"));
                    let s = self.it.intern(&format!("`{name}"));
                    self.emit(ID, s, line);
                    if let Some(t) = back {
                        let depth = self.stack.last().map_or(0, |f| f.depth);
                        self.put_back(t, depth);
                    }
                }
            }
            return;
        };
        let depth = depth + 1;
        if depth > MAX_DEPTH {
            // once per macro use
            if !self.too_deep {
                self.too_deep = true;
                self.warn(line, format!("macro recursion too deep at `{name}"));
            }
            return;
        }
        if depth == 1 {
            self.expanded = 0;
            self.too_deep = false;
        }
        let toks = if let Some(params) = &m.params {
            let args = match self.read_macro_args() {
                Ok(a) => a,
                Err(back) => {
                    if let Some(t) = back {
                        self.put_back(t, depth - 1);
                    }
                    Vec::new()
                }
            };
            let text = substitute(&m.body, params, &args);
            if self.too_long(&text, name, line) {
                return;
            }
            Rc::new(lexer::lex(&text, self.it))
        } else {
            if self.too_long(&m.body, name, line) {
                return;
            }
            let it = &mut *self.it;
            m.lexed.get_or_init(|| Rc::new(lexer::lex(&substitute(&m.body, &[], &[]), it))).clone()
        };
        if !toks.toks.is_empty() {
            self.push(toks, Some(line), depth);
        }
    }
}

/// Text-level substitution of macro arguments into the body.
fn substitute(body: &str, params: &[(String, Option<String>)], args: &[String]) -> String {
    let mut map: HashMap<&str, &str> = HashMap::new();
    for (i, (name, default)) in params.iter().enumerate() {
        let mut a = args.get(i).map_or("", |s| s.trim());
        if a.is_empty() {
            a = default.as_deref().unwrap_or("").trim();
        }
        map.insert(name, a);
    }
    let b = body.as_bytes();
    let mut out = String::with_capacity(body.len() + 32);
    let (mut i, mut from) = (0, 0);
    let ident = |c: u8| lexer::is_word(c) || c == b'$';
    while i < b.len() {
        let rest = &body[i..];
        let (len, repl): (usize, &str) = if rest.starts_with("`\\`\"") {
            (4, "\\\"")
        } else if rest.starts_with("`\"") {
            (2, "\"")
        } else if rest.starts_with("``") {
            (2, "")
        } else if b[i] == b'"' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            i = if j < b.len() { j + 1 } else { i + 1 };
            continue;
        } else if b[i] == b'\\' || b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let mut e = i + 1;
            if b[i] == b'\\' {
                while e < b.len() && !b[e].is_ascii_whitespace() {
                    e += 1;
                }
            } else {
                while e < b.len() && ident(b[e]) {
                    e += 1;
                }
            }
            // `NAME is a nested macro call, not an argument (but ``NAME is a paste)
            let call = i > 0 && b[i - 1] == b'`' && !(i > 1 && b[i - 2] == b'`');
            match map.get(&body[i..e]) {
                Some(r) if !call => (e - i, *r),
                _ => {
                    i = e;
                    continue;
                }
            }
        } else {
            i += 1;
            continue;
        };
        out.push_str(&body[from..i]);
        out.push_str(repl);
        i += len;
        from = i;
    }
    out.push_str(&body[from..]);
    out
}

/// Pieces of an `ifdef ( ) expression.
#[derive(Clone, Copy, PartialEq)]
enum C {
    Val(bool),
    And,
    Or,
    Not,
    Open,
    Close,
    Le, // ->
    Eq, // <->
}

/// `!` binds looser than `->`/`<->` here, tighter than `&&`, `||` (as in the Python tool).
fn eval_cond(v: &[C]) -> bool {
    fn or(v: &[C], i: &mut usize) -> Option<bool> {
        let mut x = and(v, i)?;
        while v.get(*i) == Some(&C::Or) {
            *i += 1;
            let y = and(v, i)?;
            x = x || y;
        }
        Some(x)
    }
    fn and(v: &[C], i: &mut usize) -> Option<bool> {
        let mut x = not(v, i)?;
        while v.get(*i) == Some(&C::And) {
            *i += 1;
            let y = not(v, i)?;
            x = x && y;
        }
        Some(x)
    }
    fn not(v: &[C], i: &mut usize) -> Option<bool> {
        if v.get(*i) == Some(&C::Not) {
            *i += 1;
            return Some(!not(v, i)?);
        }
        let mut l = atom(v, i)?;
        let mut chain = true;
        let mut any = false;
        while let Some(&op @ (C::Le | C::Eq)) = v.get(*i) {
            *i += 1;
            let r = atom(v, i)?;
            chain = chain && if op == C::Le { l <= r } else { l == r };
            l = r;
            any = true;
        }
        Some(if any { chain } else { l })
    }
    fn atom(v: &[C], i: &mut usize) -> Option<bool> {
        let t = *v.get(*i)?;
        *i += 1;
        match t {
            C::Val(b) => Some(b),
            C::Open => {
                let x = or(v, i)?;
                let ok = v.get(*i) == Some(&C::Close);
                *i += 1;
                ok.then_some(x)
            }
            _ => None,
        }
    }
    let mut i = 0;
    or(v, &mut i).filter(|_| i == v.len()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitution() {
        let p = vec![("N".to_string(), None), ("T".to_string(), Some("logic".to_string()))];
        let a = vec!["x ".to_string()];
        assert_eq!(substitute("T u_``N; `N `\"N`\" \"N\"", &p, &a), "logic u_x; `N \"x\" \"N\"");
    }

    #[test]
    fn conditions() {
        use C::*;
        assert!(eval_cond(&[Val(true), And, Not, Val(false)]));
        assert!(eval_cond(&[Val(false), Le, Val(true)]));
        assert!(!eval_cond(&[Val(true), Val(true)]));
        assert!(eval_cond(&[Open, Val(false), Or, Val(true), Close, And, Val(true)]));
    }
}
