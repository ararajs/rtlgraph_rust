//! Command-line / filelist (.f) handling in the style of VCS / Xcelium / Questa.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::{Captures, Regex};

use crate::pathutil::*;

pub const SOURCE_EXT: [&str; 8] = [".sv", ".v", ".svp", ".vp", ".vg", ".vo", ".svi", ".sva"];
pub const HEADER_EXT: [&str; 5] = [".svh", ".vh", ".h", ".inc", ".vinc"];
pub const SKIP_FILE: &str = ".rtlgraphignore";

macro_rules! re {
    ($s:expr) => {{
        static R: OnceLock<Regex> = OnceLock::new();
        R.get_or_init(|| Regex::new($s).unwrap())
    }};
}

/// Absolute path to the file the OS really opens.  '..' after a symlinked folder means
/// the parent of the link's target, so on POSIX such paths are resolved on disk.
pub fn canon_path(path: &str) -> String {
    if !cfg!(windows) && path.split('/').any(|c| c == "..") {
        return realpath(&join(&cwd(), path));
    }
    abspath(path)
}

fn home() -> Option<String> {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok()
}

pub fn expand_env(s: &str) -> String {
    let s = re!(r"\$\{(\w+)\}|\$\((\w+)\)|\$(\w+)").replace_all(s, |m: &Captures| {
        let n = m.get(1).or(m.get(2)).or(m.get(3)).map_or("", |x| x.as_str());
        std::env::var(n).unwrap_or_else(|_| m[0].to_string())
    });
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Some(h) = home() {
            return h + &s[1..];
        }
    }
    s.into_owned()
}

struct Rule {
    base: String,
    pat: String,
    dir_only: bool,
    anchored: bool,
    text: String,
    list: String,
}

/// Files, folders and modules not to read, from .rtlgraphignore files (written like a
/// .gitignore, plus `module:NAME` lines).
#[derive(Default)]
pub struct SkipList {
    rules: Vec<Rule>,
    pub modules: Vec<String>,
    pub files: Vec<String>,
}

impl SkipList {
    pub fn load(&mut self, path: &str) -> bool {
        let path = abspath(path);
        if self.files.contains(&path) || !is_file(&path) {
            return false;
        }
        let Ok(text) = crate::lexer::read_text(&path) else { return false };
        self.files.push(path.clone());
        let base = dirname(&path).to_string();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(m) = re!(r"^module\s*[: ]\s*(\S+)$").captures(line) {
                self.modules.push(m[1].to_string());
                continue;
            }
            let mut pat = line.trim_end_matches('/').to_string();
            let anchored = pat.contains('/') || line.starts_with('/');
            if anchored {
                pat = fwd(&normcase(&normpath(&join(&base, pat.trim_start_matches('/')))));
            }
            self.rules.push(Rule {
                base: base.clone(), pat, dir_only: line.ends_with('/'), anchored, text: line.to_string(),
                list: path.clone(),
            });
        }
        true
    }

    pub fn matches(&self, path: &str, dir: bool) -> bool {
        self.rule_for(path, dir).is_some()
    }

    /// The rule that skips `path`, as "'line' in list".
    pub fn rule_for(&self, path: &str, dir: bool) -> Option<String> {
        if self.rules.is_empty() {
            return None;
        }
        let p = abspath(path);
        let pn = fwd(&normcase(&p));
        self.rules
            .iter()
            .find(|r| {
                if r.anchored {
                    let mut cand = pn.as_str();
                    let mut first = true;
                    loop {
                        if fnmatch(cand, &r.pat) && !(r.dir_only && first && !dir) {
                            return true;
                        }
                        match cand.rfind('/') {
                            Some(k) if k > 0 => cand = &cand[..k],
                            _ => return false,
                        }
                        first = false;
                    }
                }
                let Some(rel) = relpath(&p, &r.base).filter(|x| !x.starts_with("..")) else { return false };
                let rel = fwd(&rel);
                let parts: Vec<&str> = rel.split('/').collect();
                parts.iter().enumerate().any(|(k, part)| {
                    fnmatch(&normcase(part), &normcase(&r.pat))
                        && !(r.dir_only && k == parts.len() - 1 && !dir)
                })
            })
            .map(|r| format!("'{}' in {}", r.text, r.list))
    }

    pub fn module_skipped(&self, name: &str) -> bool {
        self.modules.iter().any(|g| fnmatch(name, g))
    }
}

pub struct SourceSet {
    pub files: Vec<String>,
    pub incdirs: Vec<String>,
    /// name, value text ("" for a plain define), in order
    pub defines: Vec<(String, String)>,
    pub libdirs: Vec<String>,
    pub libfiles: Vec<String>,
    pub libext: Vec<String>,
    /// headers found by folder scans (macro sources)
    pub headers: Vec<String>,
    pub skip: SkipList,
    pub skipped: Vec<String>,
    pub src_ext: Vec<String>,
    pub scanned: Vec<String>,
    pub warnings: Vec<String>,
    seen: HashSet<String>,
    /// real path of folders, so files in them need no lookup each
    dirs: HashMap<String, String>,
    header_set: HashSet<String>,
}

fn real_key(p: &str) -> String {
    normcase(&realpath(p))
}

fn ends_with_any<S: AsRef<str>>(low: &str, exts: &[S]) -> bool {
    exts.iter().any(|e| low.ends_with(&e.as_ref().to_lowercase()))
}

impl Default for SourceSet {
    fn default() -> Self {
        SourceSet {
            files: vec![], incdirs: vec![], defines: vec![], libdirs: vec![], libfiles: vec![],
            libext: vec![".sv".into(), ".v".into()], headers: vec![], skip: SkipList::default(),
            skipped: vec![], src_ext: SOURCE_EXT.iter().map(|s| s.to_string()).collect(), scanned: vec![],
            warnings: vec![], seen: HashSet::new(), dirs: HashMap::new(), header_set: HashSet::new(),
        }
    }
}

impl SourceSet {
    pub fn add_file(&mut self, path: &str) {
        let link = std::fs::symlink_metadata(path).map_or(true, |m| m.is_symlink());
        self.add_known(path, link);
    }

    /// Add a file; the same file reached through a link counts once.
    fn add_known(&mut self, path: &str, link: bool) {
        let p = canon_path(path);
        let key = if link {
            real_key(&p)
        } else {
            let d = dirname(&p);
            let real = self.dirs.entry(d.to_string()).or_insert_with(|| realpath(d));
            normcase(&join(real, basename(&p)))
        };
        if self.seen.insert(key) {
            self.files.push(p);
        }
    }

    pub fn add_incdir(&mut self, d: &str) {
        let d = canon_path(d);
        if !self.incdirs.contains(&d) {
            self.incdirs.push(d);
        }
    }

    pub fn define(&mut self, text: &str) {
        let (k, v) = text.split_once('=').unwrap_or((text, ""));
        match self.defines.iter_mut().find(|d| d.0 == k) {
            Some(d) => d.1 = v.to_string(),
            None => self.defines.push((k.to_string(), v.to_string())),
        }
    }

    /// Scan a folder at any depth.  Symlinked folders are followed, each real folder
    /// once, so link loops can't hang it.  Folders with headers become include folders.
    pub fn add_dir(&mut self, d: &str) {
        let d = canon_path(d);
        self.scanned.push(d.clone());
        let mut found = Vec::new();
        self.walk(&d, &mut found, &mut HashSet::new());
        self.add_incdir(&d);
        // packages first so a human reading the file order sees them on top
        let mut keyed: Vec<(bool, String)> = found
            .into_iter()
            .map(|p: String| {
                let b = basename(&p).to_lowercase();
                (!(b.contains("pkg") || b.contains("package")), p)
            })
            .collect();
        keyed.sort();
        for (_, f) in keyed {
            self.add_file(&f);
        }
    }

    fn walk(&mut self, root: &str, found: &mut Vec<String>, visited: &mut HashSet<String>) {
        let rd = match std::fs::read_dir(root) {
            Ok(r) => r,
            Err(e) => {
                self.warnings.push(format!("cannot read folder {root}: {}", os_error(&e)));
                return;
            }
        };
        if !visited.insert(real_key(root)) {
            return;
        }
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let is_dir = match e.file_type() {
                Ok(t) if t.is_symlink() => e.path().is_dir(),
                Ok(t) => t.is_dir(),
                Err(_) => false,
            };
            if is_dir { dirs.push(n) } else { files.push(n) }
        }
        dirs.sort();
        files.sort();
        if files.iter().any(|f| f == SKIP_FILE) {
            self.skip.load(&join(root, SKIP_FILE));
        }
        let mut keep = Vec::new();
        for x in dirs {
            if x.starts_with('.') {
                continue;
            }
            let p = join(root, &x);
            if self.skip.matches(&p, true) {
                self.skipped.push(format!("{}{SEP}", normpath(&p)));
            } else {
                keep.push(p);
            }
        }
        let mut has_hdr = false;
        for f in files {
            let low = f.to_lowercase();
            if ends_with_any(&low, &self.src_ext) {
                found.push(join(root, &f));
            } else if ends_with_any(&low, &HEADER_EXT) {
                has_hdr = true;
                let hp = abspath(&join(root, &f));
                if self.header_set.insert(hp.clone()) {
                    self.headers.push(hp);
                }
            }
        }
        if has_hdr {
            self.add_incdir(root);
        }
        for p in keep {
            self.walk(&p, found, visited);
        }
    }

    /// Plain-language answer to "was this file read, and if not, why?"
    pub fn explain(&self, path: &str) -> String {
        let p = canon_path(path);
        let real = real_key(&p);
        if !exists(&p) {
            return format!("not found: {p}");
        }
        for (k, f) in self.files.iter().enumerate() {
            if real_key(f) == real {
                let how = if normcase(f) == normcase(&p) { String::new() } else { format!(" (as {f})") };
                return format!("read: source file {} of {}{how}", k + 1, self.files.len());
            }
        }
        if self.libfiles.iter().any(|f| real_key(f) == real) {
            return "read: library file (-v)".into();
        }
        if let Some(r) = self.skip.rule_for(&p, is_dir(&p)) {
            return format!("not read: skipped by {r}");
        }
        let low = p.to_lowercase();
        let e = ext(&p);
        if ends_with_any(&low, &HEADER_EXT) {
            return format!(
                "not read as a source: it's a header ({e}). Headers are read when a file \
                 `includes them, and their `defines are used as a fallback"
            );
        }
        if !ends_with_any(&low, &self.src_ext) {
            return format!(
                "not read: '{}' is not a source extension ({}). Add it with +srcext+{}",
                if e.is_empty() { "(none)" } else { e },
                self.src_ext.join(" "),
                if e.is_empty() { ".ext" } else { e }
            );
        }
        let inside = self.scanned.iter().find_map(|d| {
            relpath(&p, d).filter(|r| !r.starts_with("..")).map(|r| (d, fwd(&r)))
        });
        let Some((d, rel)) = inside else {
            let s = self.scanned.join(", ");
            return format!(
                "not read: it is not inside any folder that was scanned ({}) and not in a filelist",
                if s.is_empty() { "none" } else { &s }
            );
        };
        let mut cur = d.clone();
        let parts: Vec<&str> = rel.split('/').collect();
        for part in &parts[..parts.len() - 1] {
            cur = join(&cur, part);
            if part.starts_with('.') {
                return format!("not read: folder '{cur}' starts with a dot, and those are skipped");
            }
            if let Some(r) = self.skip.rule_for(&cur, true) {
                return format!("not read: folder {cur} is skipped by {r}");
            }
            if std::fs::read_dir(&cur).is_err() {
                return format!("not read: folder {cur} can't be opened (permissions)");
            }
        }
        "not read, and no rule explains it; please report this".into()
    }

    /// Drop skipped files (rules from lists loaded after a file was added count too).
    fn apply_skip(&mut self) {
        let (skip, skipped) = (&self.skip, &mut self.skipped);
        for l in [&mut self.files, &mut self.libfiles, &mut self.headers] {
            l.retain(|f| {
                let hit = skip.matches(f, false);
                if hit && !skipped.contains(f) {
                    skipped.push(f.clone());
                }
                !hit
            });
        }
    }

    fn add_srcext(&mut self, list: &str) {
        for e in list.split('+').filter(|e| !e.is_empty()) {
            let e = if e.starts_with('.') { e.to_string() } else { format!(".{e}") };
            if !self.src_ext.iter().any(|x| x.eq_ignore_ascii_case(&e)) {
                self.src_ext.push(e);
            }
        }
    }
}

fn os_error(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or(&s).trim_end_matches('.').to_string()
}

fn resolve(path: &str, base: &str) -> String {
    let path = expand_env(path);
    if is_abs(&path) {
        return path;
    }
    let cand = join(base, &path);
    if exists(&cand) || has_magic(&path) || !exists(&path) {
        return cand;
    }
    abspath(&path)
}

/// A source argument, with the filelist and line it came from.
#[derive(Clone)]
pub struct Arg {
    pub text: String,
    pub from: Option<(String, usize)>,
}

pub fn args_of(v: &[String]) -> Vec<Arg> {
    v.iter().map(|s| Arg { text: s.clone(), from: None }).collect()
}

fn filelist_tokens(path: &str) -> Vec<Arg> {
    let Ok(text) = crate::lexer::read_text(path) else { return vec![] };
    // /* ... */ comments, but not the '/*' inside a path glob like rtl/*.sv; newlines are
    // kept so line numbers stay right
    let text = re!(r"(^|\s)/\*[\s\S]*?\*/").replace_all(&text, |m: &Captures| {
        m[0].chars().map(|c| if c == '\n' { '\n' } else { ' ' }).collect::<String>()
    });
    let path = abspath(path);
    let mut out = Vec::new();
    for (no, line) in text.split('\n').enumerate() {
        let line = re!(r"(^|\s)(//|#).*$").replace(line, "");
        for t in line.split_whitespace() {
            let b = t.as_bytes();
            let quoted = b.len() >= 2 && b[0] == b[b.len() - 1] && matches!(b[0], b'"' | b'\'');
            let t = if quoted { &t[1..t.len() - 1] } else { t };
            out.push(Arg { text: t.to_string(), from: Some((path.clone(), no + 1)) });
        }
    }
    out
}

/// "file not found" with the places that were tried and where the path came from.
fn not_found(kind: &str, a: &Arg, base: &str) -> String {
    let path = expand_env(&a.text);
    let mut tried = vec![];
    if is_abs(&path) {
        tried.push(path.clone());
    } else {
        tried.push(normpath(&join(base, &path)));
        let c = abspath(&path);
        if !tried.contains(&c) {
            tried.push(c);
        }
    }
    let mut msg = format!("{kind} not found: {}", a.text);
    if path != a.text {
        msg += &format!(" (= {path})");
    }
    let mut left: Vec<String> = re!(r"\$\{?(\w+)\}?|\$\((\w+)\)")
        .captures_iter(&path)
        .map(|m| format!("${}", m.get(1).or(m.get(2)).map_or("", |x| x.as_str())))
        .collect();
    if !left.is_empty() {
        left.sort();
        left.dedup();
        msg += &format!("; environment variable {} not set", left.join(", "));
    }
    match &a.from {
        Some((f, line)) => {
            msg += &format!("; from {f} line {line}; looked next to the filelist: {}", tried[0]);
            if let Some(t) = tried.get(1) {
                msg += &format!(", and from the folder you ran in: {t}");
            }
        }
        None => msg += &format!("; looked for: {}", tried.join(" and ")),
    }
    msg
}

const TAKES_VALUE: [&str; 15] = [
    "-timescale", "-top", "-l", "-o", "-work", "-lib", "-L", "-sv_lib", "-sverilog_ext", "-Mdir", "-P",
    "-load", "-reflib", "-cm", "-ntb_opts",
];

/// Build a source set from command-line style arguments (files, folders, options).
pub fn parse_args(args: &[Arg]) -> SourceSet {
    let mut src = SourceSet::default();
    src.skip.load(&join(&cwd(), SKIP_FILE));
    // +srcext+ affects folder scans, so it counts before any folder is scanned
    for a in args {
        if let Some(e) = a.text.strip_prefix("+srcext+") {
            src.add_srcext(e);
        }
    }
    read_args(args, &cwd(), &mut src, 0);
    src.apply_skip();
    src
}

fn read_filelist(path: &str, src: &mut SourceSet, depth: usize) {
    let p = canon_path(path);
    let dir = dirname(&p).to_string();
    src.skip.load(&join(&dir, SKIP_FILE));
    read_args(&filelist_tokens(&p), &dir, src, depth + 1);
}

fn read_args(args: &[Arg], base: &str, src: &mut SourceSet, depth: usize) {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].text.as_str();
        let next = args.get(i + 1).filter(|n| !n.text.is_empty());
        i += 1;
        if let Some(nx) = next {
            let v = nx.text.as_str();
            i += 1;
            match a {
                "-f" | "-F" | "-file" => {
                    let fl = resolve(v, base);
                    if depth > 20 || !is_file(&fl) {
                        src.warnings.push(not_found("filelist", nx, base));
                    } else {
                        read_filelist(&fl, src, depth);
                    }
                    continue;
                }
                "--skip" | "-skip" => {
                    let sk = resolve(v, base);
                    if !src.skip.load(&sk) && !src.skip.files.contains(&abspath(&sk)) {
                        src.warnings.push(format!("skip list not found: {v}"));
                    }
                    continue;
                }
                "-I" | "-incdir" => {
                    src.add_incdir(&resolve(v, base));
                    continue;
                }
                "-D" | "-define" => {
                    src.define(v);
                    continue;
                }
                "-y" => {
                    src.libdirs.push(canon_path(&resolve(v, base)));
                    continue;
                }
                "-v" => {
                    src.libfiles.push(canon_path(&resolve(v, base)));
                    continue;
                }
                _ => i -= 1,
            }
        }
        if let Some(r) = a.strip_prefix("+incdir+") {
            for d in r.split('+').filter(|d| !d.is_empty()) {
                src.add_incdir(&resolve(d, base));
            }
        } else if let Some(r) = a.strip_prefix("+define+") {
            r.split('+').filter(|d| !d.is_empty()).for_each(|d| src.define(d));
        } else if let Some(r) = a.strip_prefix("+srcext+") {
            src.add_srcext(r);
        } else if let Some(r) = a.strip_prefix("+libext+") {
            src.libext = r.split('+').filter(|e| !e.is_empty()).map(String::from).collect();
        } else if a.starts_with("-I") && a.len() > 2 {
            src.add_incdir(&resolve(&a[2..], base));
        } else if a.starts_with("-D") && a.len() > 2 {
            src.define(&a[2..]);
        } else if a.starts_with(['-', '+']) {
            // unknown tool option; the ones known to take a value skip it too
            if TAKES_VALUE.contains(&a) {
                i += 1;
            }
        } else {
            // ordinary files, by far the most common: one look at the disk is enough
            let p = expand_env(a);
            let p = if is_abs(&p) { p } else { join(base, &p) };
            if !has_magic(&p) && !p.to_lowercase().ends_with(".f") {
                if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                    src.add_known(&p, false);
                    continue;
                }
            }
            let p = resolve(a, base);
            if has_magic(&p) {
                for g in glob(&p) {
                    if is_dir(&g) { src.add_dir(&g) } else { src.add_file(&g) }
                }
            } else if is_dir(&p) {
                src.skip.load(&join(&p, SKIP_FILE));
                src.add_dir(&p);
            } else if is_file(&p) {
                if p.to_lowercase().ends_with(".f") {
                    if depth <= 20 {
                        read_filelist(&p, src, depth);
                    }
                } else {
                    src.add_file(&p);
                }
            } else {
                src.warnings.push(not_found("file", &args[i - 1], base));
            }
        }
    }
}
