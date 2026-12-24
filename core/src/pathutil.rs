//! Path handling as text, on both Windows and POSIX.

use std::path::Path;
use std::sync::OnceLock;

/// Paths are kept with forward slashes, on Windows too.
pub const SEP: char = '/';

fn is_sep(c: char) -> bool {
    c == '/' || cfg!(windows) && c == '\\'
}

pub fn cwd() -> String {
    std::env::current_dir().map(|p| fwd(&p.to_string_lossy())).unwrap_or_else(|_| ".".into())
}

/// (drive or \\server\share, rest)
fn split_drive(p: &str) -> (&str, &str) {
    if cfg!(windows) {
        let b = p.as_bytes();
        if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
            return p.split_at(2);
        }
        if p.len() > 2 && p.chars().take(2).all(is_sep) {
            let mut seps = p.char_indices().skip(2).filter(|(_, c)| is_sep(*c));
            seps.next();
            return p.split_at(seps.next().map_or(p.len(), |x| x.0));
        }
    }
    ("", p)
}

pub fn is_abs(p: &str) -> bool {
    let (d, r) = split_drive(p);
    r.starts_with(is_sep) && (!cfg!(windows) || !d.is_empty())
}

pub fn join(a: &str, b: &str) -> String {
    if is_abs(b) || a.is_empty() {
        return b.to_string();
    }
    if b.starts_with(is_sep) {
        return format!("{}{}", split_drive(a).0, b);
    }
    if a.ends_with(is_sep) { format!("{a}{b}") } else { format!("{a}{SEP}{b}") }
}

pub fn dirname(p: &str) -> &str {
    let (d, r) = split_drive(p);
    match r.rfind(is_sep) {
        None => d,
        Some(k) => {
            let head = r[..k].trim_end_matches(is_sep);
            let n = if head.is_empty() { k + 1 } else { head.len() };
            &p[..d.len() + n]
        }
    }
}

pub fn basename(p: &str) -> &str {
    p.rsplit(is_sep).next().unwrap_or(p)
}

/// Extension with its dot, or "".
pub fn ext(p: &str) -> &str {
    let b = basename(p);
    match b.rfind('.') {
        Some(k) if b[..k].chars().any(|c| c != '.') => &b[k..],
        _ => "",
    }
}

/// Tidy separators, '.' and '..' as text.
pub fn normpath(p: &str) -> String {
    let (d, r) = split_drive(p);
    let root = r.starts_with(is_sep);
    let mut out: Vec<&str> = Vec::new();
    for c in r.split(is_sep) {
        match c {
            "" | "." => {}
            ".." if out.last().is_some_and(|l| *l != "..") => {
                out.pop();
            }
            ".." if root => {}
            _ => out.push(c),
        }
    }
    let mut s = fwd(d);
    if root {
        s.push(SEP);
    }
    s += &out.join(&SEP.to_string());
    if s.is_empty() { ".".into() } else { s }
}

pub fn abspath(p: &str) -> String {
    normpath(&if is_abs(p) { p.to_string() } else { join(&cwd(), p) })
}

/// The path with every link resolved (as given, tidied, if it doesn't exist).
pub fn realpath(p: &str) -> String {
    match std::fs::canonicalize(p) {
        Ok(q) => {
            let s = q.to_string_lossy();
            fwd(&match s.strip_prefix(r"\\?\UNC\") {
                Some(r) => format!(r"\\{r}"),
                None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
            })
        }
        Err(_) => abspath(p),
    }
}

/// For comparing: lower case with forward slashes on Windows, unchanged elsewhere.
pub fn normcase(p: &str) -> String {
    if cfg!(windows) { p.replace('\\', "/").to_lowercase() } else { p.to_string() }
}

pub fn fwd(p: &str) -> String {
    if cfg!(windows) { p.replace('\\', "/") } else { p.to_string() }
}

/// `p` relative to `base`; None when they are on different drives.
pub fn relpath(p: &str, base: &str) -> Option<String> {
    let (p, b) = (abspath(p), abspath(base));
    let ((pd, pr), (bd, br)) = (split_drive(&p), split_drive(&b));
    if normcase(pd) != normcase(bd) {
        return None;
    }
    let pv: Vec<&str> = pr.split(is_sep).filter(|s| !s.is_empty()).collect();
    let bv: Vec<&str> = br.split(is_sep).filter(|s| !s.is_empty()).collect();
    let same = pv.iter().zip(&bv).take_while(|(a, b)| normcase(a) == normcase(b)).count();
    let mut out = vec![".."; bv.len() - same];
    out.extend(&pv[same..]);
    Some(if out.is_empty() { ".".into() } else { out.join(&SEP.to_string()) })
}

/// Path relative to the launch folder when the file is under it, else as given.
pub fn short_path(p: &str) -> String {
    static START: OnceLock<String> = OnceLock::new();
    match relpath(p, START.get_or_init(cwd)) {
        Some(r) if !r.starts_with("..") => r.replace('\\', "/"),
        _ => p.replace('\\', "/"),
    }
}

pub fn is_file(p: &str) -> bool {
    Path::new(p).is_file()
}
pub fn is_dir(p: &str) -> bool {
    Path::new(p).is_dir()
}
pub fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

/// Shell-style match: * ? [abc] [!abc].  '*' also crosses '/'.
pub fn fnmatch(name: &str, pat: &str) -> bool {
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pat.chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while i < n.len() {
        let step = if j < p.len() { one(n[i], &p, j) } else { None };
        if j < p.len() && p[j] == '*' {
            back = Some((i, j + 1));
            j += 1;
        } else if let Some(nj) = step {
            i += 1;
            j = nj;
        } else if let Some((bi, bj)) = back {
            back = Some((bi + 1, bj));
            i = bi + 1;
            j = bj;
        } else {
            return false;
        }
    }
    p[j..].iter().all(|&c| c == '*')
}

/// Does one character match the pattern element at j?  Returns the next element.
fn one(c: char, p: &[char], j: usize) -> Option<usize> {
    match p[j] {
        '?' => Some(j + 1),
        '[' => {
            let neg = p.get(j + 1) == Some(&'!');
            let st = j + 1 + neg as usize;
            let Some(e) = (st + 1..p.len()).find(|&e| p[e] == ']') else {
                return (c == '[').then_some(j + 1);
            };
            let (mut k, mut hit) = (st, false);
            while k < e {
                if k + 2 < e && p[k + 1] == '-' {
                    hit |= p[k] <= c && c <= p[k + 2];
                    k += 3;
                } else {
                    hit |= p[k] == c;
                    k += 1;
                }
            }
            (hit != neg).then_some(e + 1)
        }
        x => (x == c).then_some(j + 1),
    }
}

pub fn has_magic(p: &str) -> bool {
    p.contains(['*', '?', '['])
}

/// Files and folders matching a pattern, sorted.
pub fn glob(pat: &str) -> Vec<String> {
    let (dir, base) = (dirname(pat), basename(pat));
    let dirs = if dir != pat && has_magic(dir) { glob(dir) } else { vec![dir.to_string()] };
    let mut out = Vec::new();
    for d in dirs {
        if !has_magic(base) {
            let p = join(&d, base);
            if exists(&p) {
                out.push(p);
            }
            continue;
        }
        let Ok(rd) = std::fs::read_dir(if d.is_empty() { "." } else { &d }) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if (!n.starts_with('.') || base.starts_with('.')) && fnmatch(&normcase(&n), &normcase(base)) {
                out.push(join(&d, &n));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(fnmatch("a/b/c_bb.v", "*_bb.v"));
        assert!(fnmatch("core_7", "core_[0-9]"));
        assert!(!fnmatch("core_x", "core_[!a-z]"));
        assert!(!fnmatch("abc", "ab"));
    }

    #[test]
    fn paths() {
        assert_eq!(fwd(&normpath("a/./b/../c//d")), "a/c/d");
        assert_eq!(ext("x/.sv"), "");
        assert_eq!(ext("x/a.b.sv"), ".sv");
        assert_eq!(dirname("a/b"), "a");
        assert_eq!(dirname("b"), "");
    }
}
