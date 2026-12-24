//! SystemVerilog lexer.
//!
//! `scan` finds the next raw token in a byte slice.  `Lexer` turns a file into 8-byte
//! tokens (interned text plus kind, and the line), dropping comments, attributes and
//! directives that carry nothing structural.

use std::rc::Rc;
use std::sync::OnceLock;

use regex::bytes::Regex;

use crate::kw::{self, has, F_SKIP_LINE};
use crate::sym::{Interner, Sym};

pub const ID: u8 = 0;
pub const SYS: u8 = 1;
pub const NUM: u8 = 2;
pub const STR: u8 = 3;
pub const OP: u8 = 4;
pub const DIR: u8 = 5;
pub const DEFINE: u8 = 6;
pub const INCLUDE: u8 = 7;
pub const EOF: u8 = 8;

const BITS: u32 = 29;
const MASK: u32 = (1 << BITS) - 1;

/// Kind (3 bits) + symbol (29 bits), and the line.  For DEFINE the symbol part is an
/// index into the lexer's define list.
#[derive(Copy, Clone, Debug)]
pub struct Tok {
    v: u32,
    pub line: u32,
}

impl Tok {
    #[inline]
    pub fn new(kind: u8, s: Sym, line: u32) -> Tok {
        Tok { v: (kind as u32) << BITS | s.0, line }
    }
    #[inline]
    pub fn kind(self) -> u8 {
        (self.v >> BITS) as u8
    }
    #[inline]
    pub fn sym(self) -> Sym {
        Sym(self.v & MASK)
    }
}

pub type Params = Option<Rc<Vec<(String, Option<String>)>>>;

#[derive(Debug, PartialEq)]
pub struct Define {
    pub name: Sym,
    pub params: Params,
    pub body: Rc<str>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Raw {
    Id,
    Comment,
    Str,
    Dir,
    Esc,
    Num,
    Sys,
    Op,
    End,
}

const C_WS: u8 = 1;
const C_IDS: u8 = 2; // identifier start
const C_DIG: u8 = 4;
const C_DOL: u8 = 8;
const C_NUMX: u8 = 16; // digits of a based literal

static CLASS: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let c = i as u8;
        let mut v = 0;
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0x0b) {
            v |= C_WS;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            v |= C_IDS;
        }
        if c.is_ascii_digit() {
            v |= C_DIG;
        }
        if c == b'$' {
            v |= C_DOL;
        }
        if c.is_ascii_hexdigit() || matches!(c, b'x' | b'X' | b'z' | b'Z' | b'?' | b'_') {
            v |= C_NUMX;
        }
        t[i] = v;
        i += 1;
    }
    t
};

#[inline]
fn cls(b: &[u8], i: usize, m: u8) -> bool {
    i < b.len() && CLASS[b[i] as usize] & m != 0
}
#[inline]
pub fn is_word(c: u8) -> bool {
    CLASS[c as usize] & (C_IDS | C_DIG) != 0
}
#[inline]
fn at(b: &[u8], i: usize) -> u8 {
    if i < b.len() {
        b[i]
    } else {
        0
    }
}
#[inline]
fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while cls(b, i, C_WS) {
        i += 1;
    }
    i
}
fn digits(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'_') {
        i += 1;
    }
    i
}

pub fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from > b.len() {
        return None;
    }
    let first = pat[0];
    let mut i = from;
    while i + pat.len() <= b.len() {
        match b[i..].iter().position(|&c| c == first) {
            None => return None,
            Some(k) => {
                i += k;
                if b[i..].starts_with(pat) {
                    return Some(i);
                }
                i += 1;
            }
        }
    }
    None
}

/// `'[s]<base> digits` starting at the quote; returns the end.
fn based(b: &[u8], q: usize) -> Option<usize> {
    let mut i = q + 1;
    if matches!(at(b, i), b's' | b'S') {
        i += 1;
    }
    if !matches!(at(b, i), b'b' | b'B' | b'o' | b'O' | b'd' | b'D' | b'h' | b'H') {
        return None;
    }
    let st = skip_ws(b, i + 1);
    let mut e = st;
    while cls(b, e, C_NUMX) {
        e += 1;
    }
    if e > st {
        Some(e)
    } else {
        None
    }
}

fn exponent(b: &[u8], i: usize) -> Option<usize> {
    if !matches!(at(b, i), b'e' | b'E') {
        return None;
    }
    let mut j = i + 1;
    if matches!(at(b, j), b'+' | b'-') {
        j += 1;
    }
    let st = j;
    while cls(b, j, C_DIG) {
        j += 1;
    }
    if j > st {
        Some(j)
    } else {
        None
    }
}

fn time_unit(b: &[u8], i: usize) -> Option<usize> {
    match at(b, i) {
        b'f' | b'p' | b'n' | b'u' | b'm' if at(b, i + 1) == b's' => Some(i + 2),
        b's' => Some(i + 1),
        _ => None,
    }
}

fn number(b: &[u8], st: usize) -> usize {
    let d = digits(b, st);
    let q = skip_ws(b, d);
    if at(b, q) == b'\'' {
        if let Some(e) = based(b, q) {
            return e;
        }
    }
    if at(b, d) == b'.' && cls(b, d + 1, C_DIG) {
        let mut e = digits(b, d + 1);
        if let Some(x) = exponent(b, e) {
            e = x;
        }
        return time_unit(b, e).unwrap_or(e);
    }
    if let Some(e) = exponent(b, d) {
        return e;
    }
    if let Some(e) = time_unit(b, d) {
        if !cls(b, e, C_IDS | C_DIG | C_DOL) {
            return e;
        }
    }
    d
}

fn op_len(b: &[u8], i: usize) -> usize {
    let (c0, c1, c2, c3) = (b[i], at(b, i + 1), at(b, i + 2), at(b, i + 3));
    match (c0, c1, c2) {
        (b'<', b'<', b'<') | (b'>', b'>', b'>') => return if c3 == b'=' { 4 } else { 3 },
        (b'=', b'=', b'=' | b'?') | (b'!', b'=', b'=' | b'?') | (b'<', b'<', b'=')
        | (b'>', b'>', b'=') | (b'<', b'-', b'>') | (b'-', b'>', b'>') | (b'|', b'-', b'>')
        | (b'|', b'=', b'>') => return 3,
        _ => {}
    }
    match (c0, c1) {
        (b':', b':' | b'=' | b'/') | (b'+', b'+' | b'=' | b':') | (b'-', b'-' | b'>' | b'=' | b':')
        | (b'*', b'*' | b'=') | (b'=', b'=') | (b'!', b'=') | (b'<', b'=' | b'<') | (b'>', b'=' | b'>')
        | (b'&', b'&' | b'=') | (b'|', b'|' | b'=') | (b'/', b'=') | (b'%', b'=') | (b'^', b'=' | b'~')
        | (b'\'', b'{') | (b'#', b'#') | (b'.', b'*') | (b'~', b'&' | b'|' | b'^') | (b'@', b'@') => 2,
        _ if c0 < 0x80 => 1,
        _ if c0 >= 0xf0 => 4,
        _ if c0 >= 0xe0 => 3,
        _ => 2,
    }
}

/// End of a "string" starting at the quote, or None if it doesn't close on its line.
fn string_end(b: &[u8], st: usize) -> Option<usize> {
    let mut i = st + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            b'\n' => return None,
            _ => i += 1,
        }
    }
    None
}

/// Next raw token at or after `pos`: (kind, start, end).
#[inline]
pub fn scan(b: &[u8], pos: usize) -> (Raw, usize, usize) {
    let i = skip_ws(b, pos);
    if i >= b.len() {
        return (Raw::End, i, i);
    }
    let c = b[i];
    let k = CLASS[c as usize];
    if k & C_IDS != 0 {
        let mut e = i + 1;
        while cls(b, e, C_IDS | C_DIG | C_DOL) {
            e += 1;
        }
        return (Raw::Id, i, e);
    }
    if k & C_DIG != 0 {
        return (Raw::Num, i, number(b, i));
    }
    match c {
        b'/' if at(b, i + 1) == b'/' => {
            let e = b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |k| i + k);
            return (Raw::Comment, i, e);
        }
        b'/' if at(b, i + 1) == b'*' => {
            return (Raw::Comment, i, find(b, i + 2, b"*/").map_or(b.len(), |e| e + 2));
        }
        b'(' if at(b, i + 1) == b'*' => {
            if at(b, skip_ws(b, i + 2)) != b')' {
                if let Some(e) = find(b, i + 2, b"*)") {
                    return (Raw::Comment, i, e + 2);
                }
            }
        }
        b'"' => {
            if let Some(e) = string_end(b, i) {
                return (Raw::Str, i, e);
            }
        }
        b'`' if cls(b, i + 1, C_IDS) => {
            let mut e = i + 2;
            while cls(b, e, C_IDS | C_DIG | C_DOL) {
                e += 1;
            }
            return (Raw::Dir, i, e);
        }
        b'\\' => {
            let mut e = i + 1;
            while e < b.len() && CLASS[b[e] as usize] & C_WS == 0 {
                e += 1;
            }
            if e > i + 1 {
                return (Raw::Esc, i, e);
            }
        }
        b'\'' => {
            if let Some(e) = based(b, i) {
                return (Raw::Num, i, e);
            }
            if matches!(at(b, i + 1), b'0' | b'1' | b'x' | b'X' | b'z' | b'Z')
                && !cls(b, i + 2, C_IDS | C_DIG)
            {
                return (Raw::Num, i, i + 2);
            }
        }
        b'$' if cls(b, i + 1, C_IDS | C_DIG | C_DOL) => {
            let mut e = i + 2;
            while cls(b, e, C_IDS | C_DIG | C_DOL) {
                e += 1;
            }
            return (Raw::Sys, i, e);
        }
        _ => {}
    }
    (Raw::Op, i, (i + op_len(b, i)).min(b.len()))
}

/// Rest of a logical line, honouring backslash-newline.
fn rest_of_line(b: &[u8], mut i: usize) -> usize {
    while i < b.len() {
        match b[i] {
            b'\n' => break,
            b'\\' => {
                if i + 1 >= b.len() {
                    break;
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    i
}

/// What `include takes: "file", <file> or a macro holding it: (start, end).
fn include_arg(b: &[u8], pos: usize) -> Option<(usize, usize)> {
    let mut i = pos;
    while matches!(at(b, i), b' ' | b'\t') {
        i += 1;
    }
    match at(b, i) {
        b'"' => string_end(b, i).map(|e| (i, e)),
        b'<' => {
            let mut e = i + 1;
            while e < b.len() && b[e] != b'>' && b[e] != b'\n' {
                e += 1;
            }
            (at(b, e) == b'>').then_some((i, e + 1))
        }
        b'`' if cls(b, i + 1, C_IDS) => {
            let mut e = i + 2;
            while cls(b, e, C_IDS | C_DIG | C_DOL) {
                e += 1;
            }
            if at(b, e) == b'(' {
                let mut k = e + 1;
                while k < b.len() && b[k] != b')' && b[k] != b'\n' {
                    k += 1;
                }
                if at(b, k) == b')' {
                    e = k + 1;
                }
            }
            Some((i, e))
        }
        _ => None,
    }
}

fn strip_body_comments(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut i, mut from) = (0, 0);
    while i < b.len() {
        let e = match b[i] {
            b'"' => {
                let mut j = i + 1;
                loop {
                    match at(b, j) {
                        _ if j >= b.len() => break,
                        b'"' => {
                            j += 1;
                            break;
                        }
                        b'\\' => j += 2,
                        _ => j += 1,
                    }
                }
                i = if j <= b.len() && b[j - 1] == b'"' && j > i + 1 { j } else { i + 1 };
                continue;
            }
            b'/' if at(b, i + 1) == b'*' => find(b, i + 2, b"*/").map(|e| e + 2),
            b'/' if at(b, i + 1) == b'/' => Some(find(b, i, b"\n").unwrap_or(b.len())),
            _ => None,
        };
        match e {
            Some(e) => {
                out.push_str(&s[from..i]);
                out.push(' ');
                i = e;
                from = e;
            }
            None => i += 1,
        }
    }
    out.push_str(&s[from..]);
    out
}

fn split_top_commas(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let (mut out, mut depth, mut from, mut i) = (Vec::new(), 0i32, 0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&s[from..]);
    out
}

/// Split the text after `define into name, parameters and body.
fn parse_define(rest: &str, it: &mut Interner) -> Option<Define> {
    let b = rest.as_bytes();
    let st = skip_ws(b, 0);
    let mut pos = st;
    if at(b, st) == b'\\' {
        while pos < b.len() && !cls(b, pos, C_WS) {
            pos += 1;
        }
    } else if cls(b, st, C_IDS) {
        while cls(b, pos, C_IDS | C_DIG | C_DOL) {
            pos += 1;
        }
    }
    if pos == st {
        return None;
    }
    let name = it.intern(&rest[st..pos]);
    let mut params = None;
    if at(b, pos) == b'(' {
        let mut depth = 0;
        let mut i = pos;
        while i < b.len() {
            match b[i] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let mut v = Vec::new();
        for p in split_top_commas(&rest[pos + 1..i]) {
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            v.push(match p.split_once('=') {
                Some((n, d)) => (n.trim().to_string(), Some(d.trim().to_string())),
                None => (p.to_string(), None),
            });
        }
        pos = (i + 1).min(b.len());
        params = Some(Rc::new(v));
    }
    let body = rest[pos..].replace("\\\n", "\n");
    Some(Define { name, params, body: strip_body_comments(&body).trim().into() })
}

fn re_protect_begin() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?-u)\bprotect\b.*\bbegin_protected\b").unwrap())
}
fn re_protect_end() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?-u)`pragma\s+protect\s+end_protected[^\n]*").unwrap())
}

/// Incremental lexer over one text.
pub struct Lexer<'a> {
    text: &'a str,
    b: &'a [u8],
    pos: usize,
    line: u32,
    lpos: usize,
    pub directives: bool,
    pub defines: Vec<Rc<Define>>,
}

impl<'a> Lexer<'a> {
    pub fn new(text: &'a str) -> Self {
        Lexer { text, b: text.as_bytes(), pos: 0, line: 1, lpos: 0, directives: false, defines: Vec::new() }
    }

    pub fn next(&mut self, it: &mut Interner) -> Option<Tok> {
        loop {
            let (raw, st, end) = scan(self.b, self.pos);
            if raw == Raw::End {
                self.pos = self.b.len();
                return None;
            }
            for &c in &self.b[self.lpos..st] {
                self.line += (c == b'\n') as u32;
            }
            self.lpos = st;
            self.pos = end;
            let line = self.line;
            let kind = match raw {
                Raw::Id | Raw::Esc => ID,
                Raw::Op => {
                    if self.b[st] >= 0x80 && self.text[st..end].trim().is_empty() {
                        continue; // unicode space
                    }
                    OP
                }
                Raw::Num => NUM,
                Raw::Sys => SYS,
                Raw::Str => STR,
                Raw::Comment => continue,
                Raw::Dir => match self.directive(st, end, line, it) {
                    Some(t) => return Some(t),
                    None => continue,
                },
                Raw::End => return None,
            };
            return Some(Tok::new(kind, it.intern(&self.text[st..end]), line));
        }
    }

    fn eol(&self, pos: usize) -> usize {
        self.b[pos..].iter().position(|&c| c == b'\n').map_or(self.b.len(), |k| pos + k)
    }

    fn directive(&mut self, st: usize, end: usize, line: u32, it: &mut Interner) -> Option<Tok> {
        let name = it.intern(&self.text[st + 1..end]);
        if has(name, F_SKIP_LINE) {
            self.pos = self.eol(end);
            return None;
        }
        self.directives = true;
        match &self.text[st + 1..end] {
            "define" => {
                let e = rest_of_line(self.b, end);
                self.pos = e;
                let d = parse_define(&self.text[end..e], it)?;
                self.defines.push(Rc::new(d));
                Some(Tok::new(DEFINE, Sym(self.defines.len() as u32 - 1), line))
            }
            "include" => {
                let s = match include_arg(self.b, end) {
                    Some((a, e)) => {
                        self.pos = e;
                        it.intern(&self.text[a..e])
                    }
                    None => kw::EMPTY,
                };
                Some(Tok::new(INCLUDE, s, line))
            }
            "pragma" => {
                let e = self.eol(end);
                self.pos = e;
                if re_protect_begin().is_match(&self.b[end..e]) {
                    self.pos = re_protect_end().find_at(self.b, e).map_or(self.b.len(), |m| m.end());
                }
                None
            }
            "protected" => {
                self.pos = find(self.b, end, b"`endprotected").map_or(self.b.len(), |e| e + 13);
                None
            }
            _ => Some(Tok::new(DIR, name, line)),
        }
    }
}

/// All tokens of a text, with its `define bodies.
pub struct Lexed {
    pub toks: Vec<Tok>,
    pub defines: Vec<Rc<Define>>,
    pub directives: bool,
}

pub fn lex(text: &str, it: &mut Interner) -> Lexed {
    let mut lx = Lexer::new(text);
    let mut toks = Vec::with_capacity(text.len() / 5);
    while let Some(t) = lx.next(it) {
        toks.push(t);
    }
    Lexed { toks, defines: lx.defines, directives: lx.directives }
}

/// True if the only directives in the text are ones the lexer drops, so the file needs
/// no preprocessing.  May say false for a backtick in a comment; that is only slower.
pub fn no_directives(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    while let Some(k) = b[i..].iter().position(|&c| c == b'`') {
        let st = i + k + 1;
        let mut e = st;
        while cls(b, e, C_IDS | C_DIG | C_DOL) {
            e += 1;
        }
        if kw::word_flags(&text[st..e]) & F_SKIP_LINE == 0 {
            return false;
        }
        i = e;
    }
    true
}

/// Read a source file as text: bad UTF-8 is replaced and line ends become \n.
pub fn read_text(path: &str) -> std::io::Result<String> {
    let raw = std::fs::read(path)?;
    let s = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    if s.as_bytes().contains(&b'\r') {
        return Ok(s.replace("\r\n", "\n").replace('\r', "\n"));
    }
    Ok(s)
}
