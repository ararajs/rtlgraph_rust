//! Light-weight structural SystemVerilog parser.
//!
//! No full syntax tree: it walks the preprocessed tokens and picks out what a hierarchy
//! viewer needs (units, parameters, ports, instances, typedefs, interface signals, and
//! which signals the internal logic reads and writes).  Everything else is skipped with
//! bracket-aware scanning, so unknown constructs do not derail the parse.

use std::collections::HashSet;

use crate::kw::{self, block_end, has, *};
use crate::lexer::{Tok, EOF, ID, NUM, OP, STR, SYS};
use crate::model::*;
use crate::preproc::Warning;
use crate::sym::{Interner, Sym, NONE};

enum Frame {
    Begin { label: Sym, looped: bool },
    /// true while inside an item, false while expecting an item label
    Case { item: bool },
}

pub struct Parser<'a> {
    toks: &'a [Tok],
    ctxs: &'a [(Sym, Sym)],
    runs: &'a [(u32, u32)],
    it: &'a mut Interner,
    out: &'a mut Parsed,
    buf: String,
}

/// What a file parsed to; also carries state between chunks of the same file.
#[derive(Default)]
pub struct Parsed {
    pub units: Vec<Unit>,
    pub typedefs: Vec<Typedef>,
    pub warnings: Vec<Warning>,
    imports: Vec<Sym>,
    loop_next: bool,
}

pub fn parse(toks: &[Tok], ctxs: &[(Sym, Sym)], runs: &[(u32, u32)], it: &mut Interner, out: &mut Parsed) {
    Parser { toks, ctxs, runs, it, out, buf: String::new() }.parse()
}

fn word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$' | b'`' | b'\\' | b'\'') || c >= 0x80
}

fn uniq(v: &[Sym]) -> Vec<Sym> {
    let mut out: Vec<Sym> = Vec::with_capacity(v.len().min(16));
    if v.len() <= 24 {
        for &x in v {
            if !out.contains(&x) {
                out.push(x);
            }
        }
    } else {
        let mut seen = HashSet::new();
        out.extend(v.iter().filter(|x| seen.insert(**x)));
    }
    out
}

struct Item {
    /// type tokens are [start, name)
    name: isize,
    unpacked: Vec<Sym>,
}

impl Parser<'_> {
    // -- token helpers ----------------------------------------------------
    #[inline]
    fn s(&self, i: usize) -> Sym {
        self.toks.get(i).map_or(kw::EMPTY, |t| t.sym())
    }
    #[inline]
    fn k(&self, i: usize) -> u8 {
        self.toks.get(i).map_or(EOF, |t| t.kind())
    }
    #[inline]
    fn n(&self) -> usize {
        self.toks.len()
    }
    fn slice(&self, a: usize, b: usize) -> &[Tok] {
        let b = b.min(self.toks.len());
        if a >= b { &[] } else { &self.toks[a..b] }
    }

    fn loc(&self, i: usize) -> (Sym, u32, Sym) {
        if self.toks.is_empty() {
            return (kw::EMPTY, 0, kw::EMPTY);
        }
        let i = i.min(self.toks.len() - 1);
        let r = self.runs.partition_point(|r| r.0 as usize <= i);
        let c = if r == 0 { 0 } else { self.runs[r - 1].1 };
        let (f, cond) = self.ctxs[c as usize];
        (f, self.toks[i].line, cond)
    }

    /// Join token texts into readable source text.
    fn join_with(it: &mut Interner, buf: &mut String, toks: impl Iterator<Item = Sym>) -> Sym {
        buf.clear();
        let mut prev = kw::EMPTY;
        let mut count = 0;
        for s in toks {
            let t = s.str();
            let p = prev.str();
            if count > 0 && !p.is_empty() && !t.is_empty()
                && word_byte(p.as_bytes()[p.len() - 1]) && word_byte(t.as_bytes()[0])
                || s == LBRACK && has(prev, F_DIM_SPACE)
                || count > 0 && has(s, F_SPACED)
                || has(prev, F_SPACED)
                || prev == COMMA
            {
                buf.push(' ');
            }
            buf.push_str(t);
            prev = s;
            count += 1;
        }
        if count == 1 {
            return prev;
        }
        it.intern(buf)
    }

    fn tjoin(&mut self, a: usize, b: usize) -> Sym {
        let b = b.min(self.toks.len());
        if a >= b {
            return kw::EMPTY;
        }
        if b - a == 1 {
            return self.toks[a].sym();
        }
        Self::join_with(self.it, &mut self.buf, self.toks[a..b].iter().map(|t| t.sym()))
    }

    fn join_syms(&mut self, v: &[Sym]) -> Sym {
        Self::join_with(self.it, &mut self.buf, v.iter().copied())
    }

    /// i at an opener; index after the matching closer.
    fn match_group(&self, mut i: usize) -> usize {
        let mut depth = 0;
        while let Some(t) = self.toks.get(i) {
            let f = kw::flags(t.sym());
            if f & F_OPEN != 0 {
                depth += 1;
            } else if f & F_CLOSE != 0 {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            i += 1;
        }
        self.n()
    }

    /// Index after the next ';' at bracket depth 0.
    fn skip_to_semi(&self, mut i: usize) -> usize {
        while let Some(t) = self.toks.get(i) {
            let s = t.sym();
            if s == SEMI {
                return i + 1;
            }
            let f = kw::flags(s);
            if f & F_OPEN != 0 {
                i = self.match_group(i);
                continue;
            }
            if f & F_END_UNIT != 0 {
                return i;
            }
            i += 1;
        }
        self.n()
    }

    /// Split [a, b) on depth-0 commas.
    fn split_commas(&self, a: usize, b: usize) -> Vec<(usize, usize)> {
        let mut items = Vec::new();
        let (mut start, mut i) = (a, a);
        while i < b {
            let s = self.s(i);
            if has(s, F_OPEN) {
                i = self.match_group(i);
                continue;
            }
            if s == COMMA {
                items.push((start, i));
                start = i + 1;
            }
            i += 1;
        }
        items.push((start, b));
        items
    }

    /// i at a block keyword; index after the matching end keyword and its label.
    fn skip_block(&self, mut i: usize, word: Sym, end: Sym) -> usize {
        let mut depth = 0;
        while let Some(t) = self.toks.get(i) {
            let s = t.sym();
            if s == word {
                depth += 1;
            } else if s == end {
                depth -= 1;
                if depth == 0 {
                    i += 1;
                    return if self.s(i) == COLON { i + 2 } else { i };
                }
            } else if has(s, F_OPEN) {
                i = self.match_group(i);
                continue;
            }
            i += 1;
        }
        self.n()
    }

    /// Optional '(...)' at i.
    fn skip_paren(&self, i: usize) -> usize {
        if self.s(i) == LPAREN { self.match_group(i) } else { i }
    }

    /// Skip one procedural statement starting at i.
    fn skip_stmt(&self, mut i: usize) -> usize {
        let n = self.n();
        loop {
            while i < n {
                let s = self.s(i);
                if s == AT {
                    i += 1;
                    if self.s(i) == LPAREN {
                        i = self.match_group(i);
                    } else if self.s(i) == STAR {
                        i += 1;
                    } else {
                        i += 1;
                        while self.s(i) == DOT {
                            i += 2;
                        }
                    }
                    continue;
                }
                if s == HASH || s == HASH2 {
                    i += 1;
                    i = if self.s(i) == LPAREN { self.match_group(i) } else { i + 1 };
                    continue;
                }
                if self.k(i) == ID && self.s(i + 1) == COLON && !has(s, F_KEYWORD) {
                    i += 2;
                    continue;
                }
                if matches!(s, UNIQUE | UNIQUE0 | PRIORITY) {
                    i += 1;
                    continue;
                }
                break;
            }
            if i >= n {
                return n;
            }
            let s = self.s(i);
            match s {
                SEMI => return i + 1,
                BEGIN => return self.skip_block(i, BEGIN, END),
                FORK => {
                    let mut depth = 0;
                    while i < n {
                        let w = self.s(i);
                        if w == FORK {
                            depth += 1;
                        } else if matches!(w, JOIN | JOIN_ANY | JOIN_NONE) {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                return if self.s(i) == COLON { i + 2 } else { i };
                            }
                        } else if has(w, F_OPEN) {
                            i = self.match_group(i);
                            continue;
                        }
                        i += 1;
                    }
                    return n;
                }
                IF => {
                    i = self.skip_stmt(self.skip_paren(i + 1));
                    if self.s(i) != ELSE {
                        return i;
                    }
                    i += 1;
                }
                CASE | CASEX | CASEZ | RANDCASE => return self.skip_block(i, s, ENDCASE),
                FOR | FOREACH | WHILE | REPEAT => i = self.skip_paren(i + 1),
                FOREVER => i += 1,
                DO => {
                    i = self.skip_stmt(i + 1);
                    return if self.s(i) == WHILE { self.skip_to_semi(i) } else { i };
                }
                WAIT => {
                    i += 1;
                    if self.s(i) == FORK {
                        return self.skip_to_semi(i);
                    }
                    i = self.skip_paren(i);
                }
                _ if has(s, F_ASSERT) => return self.skip_assertion(i),
                _ => return self.skip_to_semi(i),
            }
        }
    }

    fn skip_assertion(&self, mut i: usize) -> usize {
        i += 1;
        while matches!(self.s(i), PROPERTY | FINAL | SEQUENCE) {
            i += 1;
        }
        if self.s(i) == HASH {
            i += 2;
        }
        i = self.skip_stmt(self.skip_paren(i));
        if self.s(i) == ELSE {
            i = self.skip_stmt(i + 1);
        }
        i
    }

    // -- shared pieces ----------------------------------------------------
    /// [a, b) = <type> name <unpacked dims> [= default]; also returns the default's range.
    fn split_decl_item(&mut self, a: usize, mut b: usize) -> (Item, Option<(usize, usize)>) {
        let mut default = None;
        let mut i = a;
        while i < b {
            let s = self.s(i);
            if has(s, F_OPEN) {
                i = self.match_group(i);
                continue;
            }
            if s == EQ {
                default = Some((i + 1, b));
                b = i;
                break;
            }
            i += 1;
        }
        let mut unpacked = Vec::new();
        let mut e = b;
        while e > a && self.s(e - 1) == RBRACK {
            let mut depth = 0;
            let mut j = e as isize - 1;
            while j >= a as isize {
                let s = self.s(j as usize);
                if s == RBRACK {
                    depth += 1;
                } else if s == LBRACK {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j -= 1;
            }
            if j < a as isize {
                break;
            }
            unpacked.push(self.tjoin(j as usize, e));
            e = j as usize;
        }
        unpacked.reverse();
        (Item { name: e as isize - 1, unpacked }, default)
    }

    /// Parameter types: base text (with struct bodies as {...}) and packed dims.
    fn param_type(&mut self, a: usize, b: usize) -> Sym {
        let (mut base, mut packed) = (Vec::new(), String::new());
        let mut i = a;
        while i < b {
            let s = self.s(i);
            if s == LBRACK {
                let j = self.match_group(i);
                packed += self.tjoin(i, j).str();
                i = j;
            } else if s == LBRACE {
                base.push(BRACES);
                i = self.match_group(i);
            } else if s == HASH && i + 1 < b && self.s(i + 1) == LPAREN {
                let j = self.match_group(i + 1);
                base.extend(self.slice(i, j).iter().map(|t| t.sym()));
                i = j;
            } else {
                base.push(s);
                i += 1;
            }
        }
        let t = self.join_syms(&base);
        if packed.is_empty() {
            return self.it.intern(t.str().trim());
        }
        self.it.intern(format!("{t} {packed}").trim())
    }

    /// Type tokens -> base text and packed dims.
    fn type_list(&mut self, tt: &[Sym]) -> (Sym, Vec<Sym>) {
        let (mut base, mut packed) = (Vec::new(), Vec::new());
        let mut i = 0;
        while i < tt.len() {
            if tt[i] == LBRACK {
                let mut depth = 0;
                let mut j = i;
                while j < tt.len() {
                    if tt[j] == LBRACK {
                        depth += 1;
                    } else if tt[j] == RBRACK {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                packed.push(self.join_syms(&tt[i..(j + 1).min(tt.len())]));
                i = j + 1;
                continue;
            }
            base.push(tt[i]);
            i += 1;
        }
        (self.join_syms(&base), packed)
    }

    fn syms(&self, a: usize, b: isize, drop: impl Fn(Sym) -> bool) -> Vec<Sym> {
        if b <= a as isize {
            return vec![];
        }
        self.slice(a, b as usize).iter().map(|t| t.sym()).filter(|&s| !drop(s)).collect()
    }

    /// Declarations in [a, b), inside #( ) or after 'parameter'.
    fn parse_param_list(&mut self, a: usize, b: usize, unit: &mut Unit) {
        let (mut local, mut is_type, mut dtype) = (false, false, kw::EMPTY);
        for (x, y) in self.split_commas(a, b) {
            if x >= y {
                continue;
            }
            let mut i = x;
            let mut had_kw = false;
            if matches!(self.s(i), PARAMETER | LOCALPARAM) {
                local = self.s(i) == LOCALPARAM;
                i += 1;
                had_kw = true;
                is_type = false;
                dtype = kw::EMPTY;
            }
            if self.s(i) == TYPE {
                is_type = true;
                i += 1;
                had_kw = true;
                dtype = kw::EMPTY;
            }
            let (item, default) = self.split_decl_item(i, y);
            if item.name < i as isize {
                continue;
            }
            let ni = item.name as usize;
            if ni > i {
                dtype = self.param_type(i, ni);
            } else if had_kw {
                dtype = kw::EMPTY;
            }
            let value = default.map_or(kw::EMPTY, |(p, q)| self.tjoin(p, q));
            unit.params.push(Param { name: self.s(ni), local, dtype, value, is_type });
        }
    }

    /// Named or positional connections in [a, b), appended to the unit's pool: (at, count)
    fn parse_connections(&mut self, a: usize, b: usize, unit: &mut Unit) -> (u32, u32) {
        let at = unit.pool.len();
        let (mut x, mut i) = (a, a);
        loop {
            // [x, y) is the next item
            while i < b {
                let s = self.s(i);
                if has(s, F_OPEN) {
                    i = self.match_group(i);
                    continue;
                }
                if s == COMMA {
                    break;
                }
                i += 1;
            }
            let last = i >= b;
            let y = if last { b } else { i };
            if x >= y {
                if unit.pool.len() > at || b > a {
                    unit.pool.push((NONE, kw::EMPTY));
                }
            } else {
                let s = self.s(x);
                let c = if s == DOTSTAR {
                    (STAR, kw::EMPTY)
                } else if s == DOT && x + 1 < y {
                    let name = self.s(x + 1);
                    if x + 2 < y && self.s(x + 2) == LPAREN {
                        let e = self.match_group(x + 2);
                        (name, self.tjoin(x + 3, e - 1))
                    } else {
                        (name, name)
                    }
                } else {
                    (NONE, self.tjoin(x, y))
                };
                unit.pool.push(c);
            }
            if last {
                break;
            }
            i += 1;
            x = i;
        }
        if unit.pool.len() == at + 1 && unit.pool[at] == (NONE, kw::EMPTY) {
            unit.pool.pop();
        }
        (at as u32, (unit.pool.len() - at) as u32)
    }

    // -- top level ----------------------------------------------------------
    fn parse(&mut self) {
        let n = self.n();
        let mut i = 0;
        while i < n {
            let s = self.s(i);
            if self.k(i) != ID {
                i += 1;
                continue;
            }
            i = match s {
                INTERFACE if self.s(i + 1) == CLASS => self.skip_block(i + 1, CLASS, ENDCLASS),
                PACKAGE | PRIMITIVE => self.parse_unit(i),
                _ if has(s, F_UNIT) => self.parse_unit(i),
                TYPEDEF => {
                    let mut v = std::mem::take(&mut self.out.typedefs);
                    let j = self.parse_typedef(i, &mut v, UNIT_SCOPE);
                    self.out.typedefs = v;
                    j
                }
                CLASS => self.skip_block(i, CLASS, ENDCLASS),
                VIRTUAL if self.s(i + 1) == CLASS => self.skip_block(i + 1, CLASS, ENDCLASS),
                FUNCTION | TASK | CONFIG | COVERGROUP | PROPERTY | SEQUENCE => {
                    self.skip_block(i, s, block_end(s).unwrap_or(s))
                }
                IMPORT => {
                    let j = self.skip_to_semi(i);
                    for (x, y) in self.split_commas(i + 1, j - 1) {
                        if x < y && !self.out.imports.contains(&self.s(x)) {
                            self.out.imports.push(self.s(x));
                        }
                    }
                    j
                }
                EXTERN | BIND | EXPORT | TIMEUNIT | TIMEPRECISION | PARAMETER | LOCALPARAM | LET => {
                    self.skip_to_semi(i)
                }
                _ => i + 1,
            }
            .max(i + 1);
        }
    }

    fn parse_unit(&mut self, mut i: usize) -> usize {
        let word = self.s(i);
        let (f, line, cond) = self.loc(i);
        let kind = match word {
            INTERFACE => UnitKind::Interface,
            PROGRAM => UnitKind::Program,
            CHECKER => UnitKind::Checker,
            PACKAGE => UnitKind::Package,
            PRIMITIVE => UnitKind::Udp,
            _ => UnitKind::Module,
        };
        let end = block_end(word).unwrap_or(ENDMODULE);
        i += 1;
        while matches!(self.s(i), STATIC | AUTOMATIC) {
            i += 1;
        }
        if self.k(i) != ID {
            return i;
        }
        let mut unit = Unit::new(self.s(i), kind, f, line, cond);
        unit.imports = self.out.imports.clone();
        i += 1;
        if kind != UnitKind::Package {
            while self.s(i) == IMPORT {
                let j = self.skip_to_semi(i);
                self.record_imports(&mut unit, i + 1, j - 1);
                i = j;
            }
            if self.s(i) == HASH && self.s(i + 1) == LPAREN {
                let e = self.match_group(i + 1);
                self.parse_param_list(i + 2, e - 1, &mut unit);
                i = e;
            }
            if self.s(i) == LPAREN {
                let e = self.match_group(i);
                self.parse_port_list(&mut unit, i + 1, e - 1);
                i = e;
            }
        }
        i = self.skip_to_semi(i);
        i = self.parse_body(&mut unit, i, end);
        unit.shrink();
        self.out.units.push(unit);
        i
    }

    fn record_imports(&mut self, unit: &mut Unit, a: usize, b: usize) {
        for (x, y) in self.split_commas(a, b) {
            if x < y && !unit.imports.contains(&self.s(x)) {
                unit.imports.push(self.s(x));
            }
        }
    }

    // -- ports ----------------------------------------------------------------
    fn parse_port_list(&mut self, unit: &mut Unit, a: usize, b: usize) {
        let mut items = self.split_commas(a, b);
        items.retain(|(x, y)| x < y);
        unit.ansi = items.iter().any(|&(x, y)| {
            let s = self.s(x);
            has(s, F_DIRECTION) || y - x > 1 && s != DOT || y - x == 1 && s == INTERFACE
        });
        if !unit.ansi {
            for (x, y) in items {
                let s = self.s(x);
                let name = if s == DOT && x + 1 < y {
                    self.s(x + 1)
                } else if s == LBRACE {
                    self.tjoin(x, y)
                } else {
                    s
                };
                let (f, line, cond) = self.loc(x);
                unit.ports.push(Port::new(name, NONE, f, line, cond));
            }
            return;
        }
        for (x, y) in items {
            let mut i = x;
            let mut direction = NONE;
            if has(self.s(i), F_DIRECTION) {
                direction = self.s(i);
                i += 1;
            }
            let (item, _) = self.split_decl_item(i, y);
            if item.name < i as isize {
                continue;
            }
            let (ts, te) = (i, item.name as usize);
            let (f, line, cond) = self.loc(te);
            let mut p = Port::new(self.s(te), direction, f, line, cond);
            p.unpacked = item.unpacked;
            let prev = unit.ports.last();
            if te > ts {
                if te - ts == 3 && self.s(ts + 1) == DOT && self.k(ts) == ID && direction.is_none() {
                    p.is_interface = true;
                    p.dtype = self.s(ts);
                    p.modport = self.s(ts + 2);
                } else if self.s(ts) == INTERFACE {
                    p.is_interface = true;
                    p.dtype = INTERFACE;
                    if te - ts == 3 {
                        p.modport = self.s(ts + 2);
                    }
                } else {
                    if let (true, Some(pr)) = (direction.is_none(), prev) {
                        p.direction = pr.direction;
                    }
                    let tt = self.syms(ts, te as isize, |s| s == VAR);
                    (p.dtype, p.packed) = self.type_list(&tt);
                }
            } else if let (true, Some(pr)) = (direction.is_none(), prev) {
                p.direction = pr.direction;
                p.dtype = pr.dtype;
                p.packed = pr.packed.clone();
                p.is_interface = pr.is_interface;
                p.modport = pr.modport;
            }
            unit.ports.push(p);
        }
    }

    /// Non-ANSI body port declaration: input [3:0] a, b;
    fn parse_port_decl(&mut self, unit: &mut Unit, i: usize, index: &mut PortIndex) -> usize {
        let j = self.skip_to_semi(i);
        let direction = self.s(i);
        let mut ty = None;
        for (x, y) in self.split_commas(i + 1, j - 1) {
            if x >= y {
                continue;
            }
            let (item, _) = self.split_decl_item(x, y);
            if ty.is_none() {
                let tt = self.syms(x, item.name, |s| s == VAR);
                ty = Some(self.type_list(&tt));
            }
            let ni = item.name as usize;
            let (f, line, cond) = self.loc(ni);
            let at = index.find(unit, self.s(ni)).unwrap_or_else(|| {
                unit.ports.push(Port::new(self.s(ni), NONE, f, line, cond));
                unit.ports.len() - 1
            });
            let p = &mut unit.ports[at];
            p.direction = direction;
            if let Some((d, pk)) = &ty {
                p.dtype = *d;
                p.packed = pk.clone();
            }
            p.unpacked = item.unpacked;
            p.file = f;
            p.line = line;
            if !cond.is_empty() {
                p.cond = cond;
            }
        }
        j
    }

    // -- body -----------------------------------------------------------------
    fn parse_body(&mut self, unit: &mut Unit, mut i: usize, end: Sym) -> usize {
        let n = self.n();
        let mut frames: Vec<Frame> = Vec::new();
        let mut index = PortIndex::default();
        let iface = unit.kind == UnitKind::Interface;
        let logic = matches!(unit.kind, UnitKind::Module | UnitKind::Program | UnitKind::Interface);
        while i < n {
            let (k, s) = (self.k(i), self.s(i));
            let fl = kw::flags(s);
            if s == end {
                unit.end_line = self.toks[i].line;
                i += 1;
                return if self.s(i) == COLON { i + 2 } else { i };
            }
            if fl & F_END_UNIT != 0 {
                let m = format!("{} ended by {}", unit.name, s);
                self.out.warnings.push((unit.file, self.toks[i].line, m));
                return i;
            }
            if let Some(Frame::Case { item: item @ false }) = frames.last_mut() {
                if s == ENDCASE {
                    frames.pop();
                    i += 1;
                    continue;
                }
                *item = true;
                if s == DEFAULT {
                    i += 1;
                    if self.s(i) == COLON {
                        i += 1;
                    }
                    continue;
                }
                while i < n && self.s(i) != COLON {
                    i = if has(self.s(i), F_OPEN) { self.match_group(i) } else { i + 1 };
                }
                i += 1;
                continue;
            }
            if k != ID {
                i += 1;
                continue;
            }

            let mut done = true;
            let next = self.s(i + 1);
            if fl & F_DIRECTION != 0 {
                i = self.parse_port_decl(unit, i, &mut index);
            } else if s == PARAMETER || s == LOCALPARAM {
                let j = self.skip_to_semi(i);
                self.parse_param_list(i, j - 1, unit);
                i = j;
            } else if s == TYPEDEF {
                let mut v = std::mem::take(&mut unit.typedefs);
                i = self.parse_typedef(i, &mut v, unit.name);
                unit.typedefs = v;
            } else if s == IMPORT {
                let j = self.skip_to_semi(i);
                self.record_imports(unit, i + 1, j - 1);
                i = j;
            } else if s == MODPORT {
                i = self.parse_modport(unit, i);
            } else if fl & F_PROC != 0 {
                let j = self.skip_stmt(i + 1);
                if s != INITIAL && s != FINAL && logic {
                    self.record_always(unit, s, i, j, &frames);
                }
                i = j;
            } else if s == ASSIGN {
                let j = self.skip_to_semi(i);
                if logic {
                    self.record_assign(unit, i + 1, j - 1, &frames);
                }
                i = j;
            } else if fl & F_ASSERT != 0 {
                i = self.skip_assertion(i);
            } else if s == DEFAULT && next == CLOCKING {
                i = if self.k(i + 2) == ID && self.s(i + 3) == SEMI {
                    i + 4
                } else {
                    self.skip_block(i + 1, CLOCKING, ENDCLOCKING)
                };
            } else if (s == VIRTUAL || s == INTERFACE) && next == CLASS {
                i = self.skip_block(i + 1, CLASS, ENDCLASS);
            } else if matches!(s, MODULE | MACROMODULE | INTERFACE | PROGRAM) {
                // a design unit declared inside this one: a unit of its own
                i = self.parse_unit(i);
            } else if let Some(e) = block_end(s) {
                i = self.skip_block(i, s, e);
            } else if fl & F_TO_SEMI != 0 {
                i = self.skip_to_semi(i);
            } else if s == GENERATE || s == ENDGENERATE {
                i += 1;
                done = false;
            } else if s == BEGIN {
                let mut label = kw::EMPTY;
                i += 1;
                if self.s(i) == COLON {
                    label = self.s(i + 1);
                    i += 2;
                }
                frames.push(Frame::Begin { label, looped: self.out.loop_next });
                self.out.loop_next = false;
                done = false;
            } else if s == END {
                i += 1;
                if self.s(i) == COLON {
                    i += 2;
                }
                while matches!(frames.last(), Some(Frame::Case { .. })) {
                    frames.pop();
                }
                frames.pop();
            } else if matches!(s, IF | FOR | WHILE) {
                if s == FOR {
                    self.out.loop_next = true;
                }
                i = self.skip_paren(i + 1);
                done = false;
            } else if s == ELSE {
                i += 1;
                done = false;
            } else if s == CASE {
                i = self.skip_paren(i + 1);
                frames.push(Frame::Case { item: false });
                done = false;
            } else if s == ENDCASE {
                while matches!(frames.last(), Some(Frame::Begin { .. })) {
                    frames.pop();
                }
                frames.pop();
                i += 1;
            } else if fl & F_GATE != 0 {
                i = self.parse_gate(unit, i, &frames);
            } else if fl & (F_NET | F_DATA | F_PREFIX) != 0 {
                i = self.parse_data_decl(unit, i, iface, &mut index);
            } else if fl & F_KEYWORD != 0 && fl & F_CONFIG == 0 {
                i = self.skip_to_semi(i);
            } else if next == COLON {
                i += 2;
                if self.s(i) == BEGIN {
                    i += 1;
                    frames.push(Frame::Begin { label: s, looped: self.out.loop_next });
                    self.out.loop_next = false;
                }
                done = false;
            } else {
                i = self.parse_instance_or_decl(unit, i, &frames, iface, &mut index);
            }
            if done {
                self.out.loop_next = false;
                if let Some(Frame::Case { item }) = frames.last_mut() {
                    *item = false;
                }
            }
        }
        i
    }

    /// Generate-block path; '[*]' marks a for-loop body (repeated per iteration).
    fn gen_path(&mut self, frames: &[Frame]) -> Sym {
        if frames.is_empty() && !self.out.loop_next {
            return kw::EMPTY;
        }
        let mut out = String::new();
        for f in frames {
            if let Frame::Begin { label, looped } = f {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(if label.is_empty() { "gen" } else { label.str() });
                if *looped {
                    out.push_str("[*]");
                }
            }
        }
        if self.out.loop_next {
            out.push_str(if out.is_empty() { "for[*]" } else { ".for[*]" });
        }
        self.it.intern(&out)
    }

    fn is_name(&self, i: usize) -> bool {
        let f = kw::flags(self.s(i));
        self.k(i) == ID && (f & F_KEYWORD == 0 || f & F_CONFIG != 0)
    }

    fn parse_instance_or_decl(
        &mut self, unit: &mut Unit, i: usize, frames: &[Frame], iface: bool, index: &mut PortIndex,
    ) -> usize {
        let start = i;
        let mut j = i + 1;
        while self.s(j) == COLON2 && self.k(j + 1) == ID {
            j += 2;
        }
        let type_end = j;
        let mut params = (0, 0);
        let mut is_inst = false;
        if self.s(j) == HASH {
            is_inst = true;
            j += 1;
            if self.s(j) == LPAREN {
                let e = self.match_group(j);
                params = self.parse_connections(j + 1, e - 1, unit);
                j = e;
            } else {
                params = (unit.pool.len() as u32, 1);
                unit.pool.push((NONE, self.s(j)));
                j += 1;
            }
        }
        if self.is_name(j) {
            let mut k = j + 1;
            while self.s(k) == LBRACK {
                k = self.match_group(k);
            }
            if self.s(k) == LPAREN {
                let t = self.tjoin(start, type_end);
                return self.parse_instances(unit, t, params, j, frames, false);
            }
            if is_inst {
                return self.skip_to_semi(j);
            }
            return self.parse_data_decl(unit, start, iface, index);
        }
        if self.s(j) == LPAREN && !is_inst && type_end == start + 1 && !self.s(start).str().starts_with('`') {
            // nameless UDP instance:  my_udp (o, a, b);
            return self.parse_instances(unit, self.s(start), params, j, frames, false);
        }
        if self.s(j) == LBRACK && !is_inst {
            return self.parse_data_decl(unit, start, iface, index);
        }
        self.skip_to_semi(j)
    }

    /// j at the first instance name (or at '(' for an unnamed one); parses until ';'.
    fn parse_instances(
        &mut self, unit: &mut Unit, type_name: Sym, params: (u32, u32), mut j: usize, frames: &[Frame],
        is_gate: bool,
    ) -> usize {
        let gen = self.gen_path(frames);
        while j < self.n() {
            let at = j;
            let (mut name, mut array) = (kw::EMPTY, kw::EMPTY);
            if self.k(j) == ID {
                name = self.s(j);
                j += 1;
                let a0 = j;
                while self.s(j) == LBRACK {
                    j = self.match_group(j);
                }
                if j > a0 {
                    array = self.tjoin(a0, j);
                }
            }
            if self.s(j) != LPAREN {
                return self.skip_to_semi(j);
            }
            let e = self.match_group(j);
            let conns = self.parse_connections(j + 1, e - 1, unit);
            let (file, line, cond) = self.loc(at);
            if name.is_empty() {
                name = self.it.intern(&format!("{}_{}", type_name, unit.instances.len()));
            }
            unit.instances.push(Instance {
                type_name, name, array, gen, cond, file, line,
                conn_at: conns.0, conn_n: conns.1, param_at: params.0, param_n: params.1 as u16, is_gate,
            });
            j = e;
            match self.s(j) {
                COMMA => j += 1,
                SEMI => return j + 1,
                _ if self.k(j) == ID => {
                    // no ';' (often a macro that ends with one): don't eat the next statement
                    let (f, line, _) = self.loc(j - 1);
                    self.out.warnings.push((f, line, format!("missing ';' after instance {name}")));
                    return j;
                }
                _ => return self.skip_to_semi(j),
            }
        }
        self.n()
    }

    fn parse_gate(&mut self, unit: &mut Unit, i: usize, frames: &[Frame]) -> usize {
        let gate = self.s(i);
        let mut j = i + 1;
        if self.s(j) == LPAREN && has(self.s(j + 1), F_STRENGTH) {
            j = self.match_group(j);
        }
        if self.s(j) == HASH {
            j += 1;
            j = if self.s(j) == LPAREN { self.match_group(j) } else { j + 1 };
        }
        self.parse_instances(unit, gate, (0, 0), j, frames, true)
    }

    /// Net / variable declaration: interface signals, and types of non-ANSI ports.
    fn parse_data_decl(&mut self, unit: &mut Unit, i: usize, keep: bool, index: &mut PortIndex) -> usize {
        let j = self.skip_to_semi(i);
        if !keep && (unit.ansi || unit.ports.is_empty()) {
            return j;
        }
        let mut ty: Option<(Sym, Vec<Sym>)> = None;
        for (x, y) in self.split_commas(i, j - 1) {
            if x >= y {
                continue;
            }
            let (item, _) = self.split_decl_item(x, y);
            if item.name < x as isize || self.k(item.name as usize) != ID {
                continue;
            }
            let ni = item.name as usize;
            if ty.is_none() {
                let tt = self.syms(x, item.name, |s| has(s, F_PREFIX));
                ty = Some(self.type_list(&tt));
            }
            let Some((dtype, packed)) = &ty else { continue };
            if !unit.ansi {
                if let Some(at) = index.find(unit, self.s(ni)) {
                    let p = &mut unit.ports[at];
                    if p.packed.is_empty() && !packed.is_empty() {
                        p.packed = packed.clone();
                    }
                    if !dtype.is_empty() && (p.dtype.is_empty() || has(p.dtype, F_NET)) {
                        p.dtype = *dtype;
                    }
                    continue;
                }
            }
            if keep {
                let (f, line, cond) = self.loc(ni);
                let mut p = Port::new(self.s(ni), NONE, f, line, cond);
                p.dtype = *dtype;
                p.packed = packed.clone();
                p.unpacked = item.unpacked;
                unit.signals.push(p);
            }
        }
        j
    }

    fn parse_modport(&mut self, unit: &mut Unit, i: usize) -> usize {
        let j = self.skip_to_semi(i);
        for (x, y) in self.split_commas(i + 1, j - 1) {
            if x >= y || self.k(x) != ID {
                continue;
            }
            let mut sigs = Vec::new();
            if self.s(x + 1) == LPAREN {
                let e = self.match_group(x + 1);
                let mut direction = NONE;
                for (mut a, b) in self.split_commas(x + 2, e - 1) {
                    if a >= b {
                        continue;
                    }
                    let w = self.s(a);
                    if has(w, F_DIRECTION) || matches!(w, IMPORT | EXPORT | CLOCKING) {
                        direction = w;
                        a += 1;
                    }
                    if a >= b {
                        continue;
                    }
                    let sig = if self.s(a) == DOT && a + 1 < b {
                        self.s(a + 1)
                    } else if matches!(direction, IMPORT | EXPORT) {
                        self.tjoin(a, b)
                    } else {
                        self.s(a)
                    };
                    sigs.push((direction, sig));
                }
            }
            let name = self.s(x);
            match unit.modports.iter_mut().find(|m| m.0 == name) {
                Some(m) => m.1 = sigs,
                None => unit.modports.push((name, sigs)),
            }
        }
        j
    }

    // -- typedefs -------------------------------------------------------------
    fn parse_typedef(&mut self, i: usize, store: &mut Vec<Typedef>, scope: Sym) -> usize {
        let j = self.skip_to_semi(i);
        let (a, b) = (i + 1, j - 1);
        let (file, line, _) = self.loc(i);
        if a >= b {
            return j;
        }
        let td = |name, kind, packed, members, base, items| Typedef {
            name, kind, packed, members, base, items, scope, file, line,
        };
        let w = self.s(a);
        let mut k = a + 1;
        if matches!(w, STRUCT | UNION | ENUM) {
            let mut packed = false;
            while k < b && self.s(k) != LBRACE {
                packed |= self.s(k) == PACKED;
                k += 1;
            }
            if k >= b {
                return j;
            }
            let e = self.match_group(k);
            let name = if e < b { self.s(e) } else { kw::EMPTY };
            if w == ENUM {
                let mut base = self.tjoin(a + 1, k);
                if base.is_empty() {
                    base = INT;
                }
                let mut items = Vec::new();
                for (x, y) in self.split_commas(k + 1, e - 1) {
                    if x < y {
                        items.push(self.tjoin(x, y));
                    }
                }
                if !name.is_empty() {
                    store.push(td(name, TdKind::Enum, true, vec![], base, items));
                }
            } else {
                let members = self.parse_members(k + 1, e - 1);
                if !name.is_empty() {
                    let kind = if w == UNION { TdKind::Union } else { TdKind::Struct };
                    store.push(td(name, kind, packed, members, kw::EMPTY, vec![]));
                }
            }
            return j;
        }
        if w == CLASS || w == INTERFACE || b - a == 1 {
            return j; // forward declaration
        }
        let (item, _) = self.split_decl_item(a, b);
        if item.name <= a as isize {
            return j;
        }
        let tt = self.syms(a, item.name, |_| false);
        let (base, packed) = self.type_list(&tt);
        let mut t = format!("{} {}", base, cat(&packed)).trim().to_string();
        if !item.unpacked.is_empty() {
            t.push(' ');
            t += &cat(&item.unpacked);
        }
        let base = self.it.intern(&t);
        store.push(td(self.s(item.name as usize), TdKind::Alias, false, vec![], base, vec![]));
        j
    }

    fn parse_members(&mut self, a: usize, b: usize) -> Vec<Member> {
        let mut members = Vec::new();
        let mut i = a;
        while i < b {
            let mut j = i;
            while j < b && self.s(j) != SEMI {
                j = if has(self.s(j), F_OPEN) { self.match_group(j) } else { j + 1 };
            }
            let mut ty: Option<(Sym, Vec<Sym>)> = None;
            for (x, y) in self.split_commas(i, j) {
                if x >= y {
                    continue;
                }
                let (item, _) = self.split_decl_item(x, y);
                if item.name < x as isize {
                    continue;
                }
                if ty.is_none() {
                    let tt = self.syms(x, item.name, |s| matches!(s, RAND | RANDC));
                    ty = Some(if matches!(tt.first(), Some(&(STRUCT | UNION))) {
                        (self.join_syms(&tt), vec![]) // nested anonymous struct: kept as text
                    } else {
                        self.type_list(&tt)
                    });
                }
                if let Some((d, p)) = &ty {
                    members.push(Member {
                        dtype: *d, packed: p.clone(), name: self.s(item.name as usize), unpacked: item.unpacked,
                    });
                }
            }
            i = j + 1;
        }
        members
    }

    // -- internal logic -------------------------------------------------------
    /// Base identifiers in [a, b): outside brackets, inside brackets.
    fn ids(&self, a: usize, b: usize, out: &mut Vec<Sym>, inside: &mut Vec<Sym>) {
        let mut depth = 0;
        for k in a..b.min(self.n()) {
            let s = self.s(k);
            match self.k(k) {
                OP => {
                    depth += (s == LBRACK) as i32 - (s == RBRACK) as i32;
                    continue;
                }
                ID if !has(s, F_KEYWORD) && !s.str().starts_with('`') => {}
                _ => continue,
            }
            let prev = if k > a { self.s(k - 1) } else { kw::EMPTY };
            let next = if k + 1 < b { self.s(k + 1) } else { kw::EMPTY };
            if prev == DOT || prev == COLON2 || matches!(next, COLON2 | LPAREN | TICK) {
                continue;
            }
            if depth > 0 { inside.push(s) } else { out.push(s) }
        }
    }

    fn read_ids(&self, a: usize, b: usize, reads: &mut Vec<Sym>) {
        let mut inside = Vec::new();
        self.ids(a, b, reads, &mut inside);
        reads.append(&mut inside);
    }

    /// One procedural statement: [label :] lhs op rhs, or anything else.
    fn segment(&self, a: usize, b: usize, reads: &mut Vec<Sym>, writes: &mut Vec<Sym>) {
        if a >= b {
            return;
        }
        let (mut op, mut label_end, mut k) = (None, a, a);
        while k < b {
            let s = self.s(k);
            let f = kw::flags(s);
            if f & F_OPEN != 0 {
                k = self.match_group(k);
                continue;
            }
            if s == COLON {
                label_end = k + 1;
            } else if f & F_ASSIGN_OP != 0 {
                op = Some(k);
                break;
            }
            k += 1;
        }
        if label_end > a {
            self.read_ids(a, label_end, reads);
        }
        let Some(op) = op else {
            if self.slice(label_end, b).iter().any(|t| matches!(t.sym(), INC | DEC)) {
                self.ids(label_end, b, writes, &mut Vec::new());
            }
            self.read_ids(label_end, b, reads);
            return;
        };
        let from = writes.len();
        self.ids(label_end, op, writes, reads);
        if !matches!(self.s(op), EQ | LE) {
            reads.extend_from_slice(&writes[from..]);
        }
        self.read_ids(op + 1, b, reads);
    }

    /// Reads, writes and clocks of procedural code.
    fn analyze_proc(&self, a: usize, b: usize) -> (Vec<Sym>, Vec<Sym>, Vec<Sym>) {
        let (mut reads, mut writes, mut clocks) = (Vec::new(), Vec::new(), Vec::new());
        let (mut seg, mut k) = (a, a);
        while k < b {
            let s = self.s(k);
            let f = kw::flags(s);
            if f & F_OPEN != 0 {
                k = self.match_group(k);
                continue;
            }
            match s {
                SEMI => {
                    self.segment(seg, k, &mut reads, &mut writes);
                    seg = k + 1;
                }
                AT => {
                    self.segment(seg, k, &mut reads, &mut writes);
                    k += 1;
                    if self.s(k) == LPAREN {
                        let e = self.match_group(k);
                        for x in k + 1..e - 1 {
                            if matches!(self.s(x), POSEDGE | NEGEDGE) && self.k(x + 1) == ID {
                                clocks.push(self.s(x + 1));
                            }
                        }
                        self.read_ids(k + 1, e - 1, &mut reads);
                        k = e;
                    } else if self.s(k) == STAR {
                        k += 1;
                    } else if self.k(k) == ID {
                        reads.push(self.s(k));
                        k += 1;
                    }
                    seg = k;
                    continue;
                }
                HASH | HASH2 => {
                    self.segment(seg, k, &mut reads, &mut writes);
                    k += 1;
                    k = if self.s(k) == LPAREN { self.match_group(k) } else { k + 1 };
                    seg = k;
                    continue;
                }
                _ if f & F_SEG_BREAK != 0 => {
                    self.segment(seg, k, &mut reads, &mut writes);
                    k += 1;
                    if matches!(s, BEGIN | END | DEFAULT) && self.s(k) == COLON {
                        k += if s == DEFAULT { 1 } else { 2 };
                    }
                    seg = k;
                    continue;
                }
                _ if f & F_CONTROL != 0 || matches!(s, UNIQUE | UNIQUE0 | PRIORITY) => {
                    self.segment(seg, k, &mut reads, &mut writes);
                    k += 1;
                    if self.s(k) == LPAREN {
                        let e = self.match_group(k);
                        self.read_ids(k + 1, e - 1, &mut reads);
                        k = e;
                    }
                    seg = k;
                    continue;
                }
                _ => {}
            }
            k += 1;
        }
        self.segment(seg, b, &mut reads, &mut writes);
        (uniq(&reads), uniq(&writes), uniq(&clocks))
    }

    fn record_always(&mut self, unit: &mut Unit, word: Sym, i: usize, j: usize, frames: &[Frame]) {
        let a = i + 1;
        let kind = match word {
            ALWAYS_FF => LogicKind::Ff,
            ALWAYS_LATCH => LogicKind::Latch,
            ALWAYS_COMB => LogicKind::Comb,
            _ if self.s(a) == AT && self.s(a + 1) == LPAREN => {
                let e = self.match_group(a + 1);
                if self.slice(a + 2, e).iter().any(|t| matches!(t.sym(), POSEDGE | NEGEDGE)) {
                    LogicKind::Ff
                } else {
                    LogicKind::Comb
                }
            }
            _ => LogicKind::Comb,
        };
        let label = (a..j.min(a + 40))
            .find(|&k| self.s(k) == BEGIN && self.s(k + 1) == COLON)
            .map_or(word, |k| self.s(k + 2));
        let (reads, writes, clocks) = self.analyze_proc(a, j);
        let (file, line, cond) = self.loc(i);
        let text = self.tjoin(i, j.min(i + 24));
        let gen = self.gen_path(frames);
        unit.logic.push(Logic {
            kind, label, reads: reads.into(), writes: writes.into(), clocks: clocks.into(), sel: Box::default(),
            text, gen, file, line, cond,
        });
    }

    fn record_assign(&mut self, unit: &mut Unit, mut a: usize, b: usize, frames: &[Frame]) {
        a = self.skip_paren(a); // drive strength
        if self.s(a) == HASH {
            a += 1;
            a = if self.s(a) == LPAREN { self.match_group(a) } else { a + 1 };
        }
        let gen = self.gen_path(frames);
        for (x, y) in self.split_commas(a, b) {
            let mut k = x;
            while k < y && self.s(k) != EQ {
                k = if has(self.s(k), F_OPEN) { self.match_group(k) } else { k + 1 };
            }
            if k >= y {
                continue;
            }
            let eq = k;
            let (mut lo, mut li, mut ro, mut ri) = (vec![], vec![], vec![], vec![]);
            self.ids(x, eq, &mut lo, &mut li);
            self.ids(eq + 1, y, &mut ro, &mut ri);
            let (mut depth, mut plain, mut literal) = (0, true, false);
            for t in self.slice(eq + 1, y) {
                let s = t.sym();
                if s == LBRACK {
                    depth += 1;
                } else if s == RBRACK {
                    depth -= 1;
                } else if depth == 0 {
                    match t.kind() {
                        OP if !has(s, F_PASS_OP) => plain = false,
                        NUM | STR | SYS => literal = true,
                        _ => {}
                    }
                }
            }
            let kind = if ro.is_empty() {
                LogicKind::Const
            } else if plain && !literal {
                LogicKind::Pass
            } else {
                LogicKind::Assign
            };
            let (file, line, cond) = self.loc(x);
            let text = self.short_text(x, y);
            let mut sel = [&ri[..], &li[..]].concat();
            let reads = uniq(&[&ro[..], &sel[..]].concat());
            sel.retain(|s| !ro.contains(s));
            unit.logic.push(Logic {
                kind, label: ASSIGN, reads: reads.into(), writes: uniq(&lo).into(), clocks: Box::default(),
                sel: uniq(&sel).into(), text, gen, file, line, cond,
            });
        }
    }

    /// Source text of [x, y), cut at 120 characters.
    fn short_text(&mut self, x: usize, y: usize) -> Sym {
        // 121 tokens are more than enough to know that it needs cutting
        let y = y.min(x + 121);
        Self::join_with(self.it, &mut self.buf, self.toks[x..y].iter().map(|t| t.sym()));
        if y - x == 1 || self.buf.chars().count() <= 120 {
            return self.tjoin(x, y);
        }
        let s: String = self.buf.chars().take(117).chain("...".chars()).collect();
        self.it.intern(&s)
    }
}

/// Finds ports by name; an index is built only for long port lists.
#[derive(Default)]
struct PortIndex {
    map: std::collections::HashMap<Sym, usize>,
    seen: usize,
}

impl PortIndex {
    fn find(&mut self, unit: &Unit, name: Sym) -> Option<usize> {
        if unit.ports.len() < 32 {
            return unit.ports.iter().position(|p| p.name == name);
        }
        while self.seen < unit.ports.len() {
            self.map.entry(unit.ports[self.seen].name).or_insert(self.seen);
            self.seen += 1;
        }
        self.map.get(&name).copied()
    }
}
