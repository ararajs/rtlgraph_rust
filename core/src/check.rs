//! A second, independent look at the source text for lines that look like instances but
//! were not read: it catches parser gaps and code that is switched off.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use regex::bytes::Regex;

use crate::design::Design;
use crate::kw::{is_keyword, word_flags, F_CONFIG, F_KEYWORD, F_SKIP_LINE};
use crate::lexer::{find, read_text, scan, Raw};
use crate::model::{Unit, UnitKind};

pub struct Missed {
    pub line: u32,
    pub type_name: String,
    pub name: String,
    pub reason: String,
    pub text: String,
}

pub struct SrcText {
    raw: String,
    /// comments, strings and `define bodies blanked, same length and line ends
    blank: Vec<u8>,
    /// start of every line, plus the end of the text
    lines: Vec<usize>,
}

fn blank(text: &str) -> Vec<u8> {
    let mut b = text.as_bytes().to_vec();
    let mut i = 0;
    while i < b.len() {
        let end = match b[i] {
            b'"' => {
                let mut j = i + 1;
                loop {
                    match b.get(j) {
                        Some(b'"') => break Some(j + 1),
                        Some(b'\\') => j += 2,
                        None | Some(b'\n') => break None,
                        _ => j += 1,
                    }
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => find(&b, i + 2, b"*/").map(|e| e + 2),
            b'/' if b.get(i + 1) == Some(&b'/') => Some(find(&b, i, b"\n").unwrap_or(b.len())),
            b'`' if b[i..].starts_with(b"`define") => {
                let mut j = i + 7;
                while j < b.len() && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                Some(j.min(b.len()))
            }
            _ => None,
        };
        match end {
            Some(e) => {
                b[i..e].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
                i = e;
            }
            None => i += 1,
        }
    }
    b
}

/// statement start: <type> [#(...)] <name> [dims] (
fn inst_like() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(concat!(
            r"(?m-u)(?:^|;)[ \t]*(?:\(\*[^*]*\*\)\s*)?",
            r"(\\\S+|`?[A-Za-z_][\w$]*(?:::[A-Za-z_][\w$]*)?)",
            r"(?:\s*#\s*(?:\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)|[\w`$.']+)\s*|\s+)",
            r"(?:(\\\S+)\s|([A-Za-z_][\w$]*))\s*(?:\[[^\]]*\]\s*)*\("
        ))
        .unwrap()
    })
}

fn block_end(s: &[u8]) -> Option<&'static [u8]> {
    Some(match s {
        b"function" => b"endfunction",
        b"task" => b"endtask",
        b"class" => b"endclass",
        b"covergroup" => b"endgroup",
        b"property" => b"endproperty",
        b"sequence" => b"endsequence",
        b"clocking" => b"endclocking",
        b"checker" => b"endchecker",
        b"specify" => b"endspecify",
        b"module" | b"macromodule" => b"endmodule",
        b"interface" => b"endinterface",
        b"program" => b"endprogram",
        b"config" => b"endconfig",
        _ => return None,
    })
}

fn is_proc(s: &[u8]) -> bool {
    matches!(s, b"always" | b"always_ff" | b"always_comb" | b"always_latch" | b"initial" | b"final")
}

type T<'a> = (bool, &'a [u8], u32);

/// Tokens as (is identifier, text, line)
fn tokens(b: &[u8], mut line: u32) -> Vec<T<'_>> {
    let (mut out, mut pos, mut counted) = (Vec::new(), 0, 0);
    loop {
        let (k, s, e) = scan(b, pos);
        line += b[counted..s].iter().filter(|c| **c == b'\n').count() as u32;
        counted = s;
        pos = e;
        match k {
            Raw::End => return out,
            Raw::Comment => {}
            Raw::Dir => {
                let name = &b[s + 1..e];
                let skip = std::str::from_utf8(name).is_ok_and(|n| word_flags(n) & F_SKIP_LINE != 0);
                if skip || name == b"pragma" {
                    pos = find(b, e, b"\n").unwrap_or(b.len());
                } else if name != b"include" {
                    out.push((false, name, line));
                }
            }
            _ => out.push((matches!(k, Raw::Id | Raw::Esc), &b[s..e], line)),
        }
    }
}

/// Lines where an instance can't be: procedural blocks, functions/tasks/classes...,
/// nested design units and bind statements.
fn not_module_level(b: &[u8], first: u32) -> HashSet<u32> {
    let mut hits = 0;
    let mut pos = 0;
    while hits < 2 {
        let (k, s, e) = scan(b, pos);
        if k == Raw::End {
            return HashSet::new(); // only the unit's own keyword (netlists): nothing to do
        }
        pos = e;
        let w = &b[s..e];
        hits += (k == Raw::Id && (is_proc(w) || w == b"bind" || block_end(w).is_some())) as usize;
    }
    let t = tokens(b, first);
    let n = t.len();
    let mut blocked = HashSet::new();
    let to_semi = |mut k: usize| {
        let mut depth = 0;
        while k < n {
            match t[k].1 {
                b"(" | b"[" | b"{" | b"'{" => depth += 1,
                b")" | b"]" | b"}" => depth -= 1,
                b";" if depth <= 0 => return k,
                _ => {}
            }
            k += 1;
        }
        n - 1
    };
    let to_end = |mut k: usize, word: &[u8], end: &[u8]| {
        let mut depth = 0;
        while k < n {
            if t[k].0 && t[k].1 == word {
                depth += 1;
            } else if t[k].0 && t[k].1 == end {
                depth -= 1;
                if depth == 0 {
                    return k;
                }
            }
            k += 1;
        }
        n - 1
    };
    let text = |k: usize| t.get(k).map_or(&b""[..], |x| x.1);
    let mut k = 1; // token 0 is the unit's own keyword
    while k < n {
        let (id, s, line) = t[k];
        let end = if !id {
            None
        } else if is_proc(s) {
            let mut j = k + 1;
            if text(j) == b"@" {
                j += 1;
                if text(j) == b"(" {
                    let mut depth = 0;
                    while j < n {
                        depth += (t[j].1 == b"(") as i32 - (t[j].1 == b")") as i32;
                        if depth == 0 {
                            break;
                        }
                        j += 1;
                    }
                }
                j += 1;
            }
            Some(if text(j) == b"begin" { to_end(j, b"begin", b"end") } else { to_semi(j) })
        } else if s == b"bind" {
            Some(to_semi(k))
        } else if let Some(e) = block_end(s) {
            let prev = text(k - 1);
            let proto = matches!(
                prev,
                b"extern" | b"pure" | b"virtual" | b"import" | b"export" | b"typedef" | b"default" | b"global"
                    | b"assert" | b"assume" | b"cover" | b"restrict" | b"expect"
            ) || s == b"interface" && text(k + 1) == b"class";
            Some(if proto { to_semi(k) } else { to_end(k, s, e) })
        } else {
            None
        };
        if let Some(e) = end {
            blocked.extend(line..=t[e].2);
            k = e;
        }
        k += 1;
    }
    blocked
}

impl Design {
    pub fn check_instances(&self, u: &Unit) -> Vec<Missed> {
        if !matches!(u.kind, UnitKind::Module | UnitKind::Program | UnitKind::Interface) || u.file.is_empty() {
            return vec![];
        }
        let cached = self.texts.borrow().get(&u.file).cloned();
        let src = cached.unwrap_or_else(|| {
            let raw = read_text(u.file.str()).unwrap_or_default();
            let mut lines = vec![0];
            lines.extend(raw.bytes().enumerate().filter(|x| x.1 == b'\n').map(|x| x.0 + 1));
            lines.push(raw.len() + 1);
            let s = Arc::new(SrcText { blank: blank(&raw), raw, lines });
            self.texts.borrow_mut().insert(u.file, s.clone());
            s
        });
        let nlines = src.lines.len() - 1;
        let (first, last) = (u.line as usize, (u.end_line as usize).min(nlines));
        if src.raw.is_empty() || last < first || first == 0 {
            return vec![];
        }
        let body = &src.blank[src.lines[first - 1]..src.lines[last] - 1];
        let mut blocked = None;
        let have: HashSet<&str> = u.instances.iter().map(|i| i.name.str()).collect();
        let mut out = Vec::new();
        let (mut line, mut counted) = (u.line, 0);
        let reserved = |s: &str| is_keyword(s) && word_flags(s) & F_CONFIG == 0;
        debug_assert!(word_flags("module") & F_KEYWORD != 0);
        for c in inst_like().captures_iter(body) {
            let (Some(tm), Some(nm)) = (c.get(1), c.get(2).or(c.get(3))) else { continue };
            line += body[counted..nm.start()].iter().filter(|c| **c == b'\n').count() as u32;
            counted = nm.start();
            let (typ, name) = (String::from_utf8_lossy(tm.as_bytes()), String::from_utf8_lossy(nm.as_bytes()));
            if have.contains(&*name) || reserved(&typ) || reserved(&name) || line == u.line {
                continue;
            }
            if blocked.get_or_insert_with(|| not_module_level(body, u.line)).contains(&line) {
                continue; // code where instances can't be
            }
            let off = self.skipped.iter().find(|s| s.file == u.file && s.first <= line && line <= s.last);
            let reason = if let Some(s) = off {
                let c = s.cond.str().trim_matches(['(', ')']);
                format!("switched off: needs `{}", if c.is_empty() { "?" } else { c })
            } else if typ.starts_with('`') {
                format!("the type comes from macro {typ}")
            } else {
                "not read by the parser (please report this line: it may be a parser gap)".into()
            };
            let l = line as usize;
            let mut text = src.raw[src.lines[l - 1]..src.lines[l] - 1].trim().to_string();
            if text.chars().count() > 90 {
                text = text.chars().take(87).chain("...".chars()).collect();
            }
            out.push(Missed { line, type_name: typ.into(), name: name.into(), reason, text });
        }
        out
    }
}
