//! Layout of one module as a schematic, in model units (zoom 1), and the shapes that
//! draw it.  Nothing here knows about the window.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rtlgraph_core::design::Design;
use rtlgraph_core::expr::Look;
use rtlgraph_core::model::{Logic, LogicKind, TdKind, Unit};
use rtlgraph_core::sym::Sym;
use rtlgraph_core::view::{group_instances, instance_pins, nets_of, unit_pins, Pin};

pub type P = (f32, f32);
pub type Rgb = u32;

/// fill, outline, title colour
pub fn kind_style(kind: &str) -> (Rgb, Rgb, Rgb) {
    match kind {
        "program" | "checker" => (0xf1e8fc, 0x7a4fb6, 0x47257a),
        "interface" => (0xe6f5e4, 0x3a8f3a, 0x1f5c1f),
        "udp" => (0xfdeee3, 0xc0703a, 0x7a3f15),
        "gate" => (0xfff6d6, 0xb58b00, 0x6e5400),
        "unresolved" => (0xf0f0f0, 0x8a8a8a, 0x555555),
        "skipped" => (0xf7f7f7, 0xb0b0b0, 0x777777),
        "group" => (0xeef2f7, 0x5b7088, 0x2c3e50),
        "assign" | "comb" | "latch" => (0xf5f3ff, 0x8b5cf6, 0x5b21b6),
        "ff" => (0xecfeff, 0x0e7490, 0x155e75),
        "pass" | "const" => (0xffffff, 0x6b7280, 0x374151),
        _ => (0xe8f0fc, 0x3b6fb6, 0x1d3f73),
    }
}

pub fn dir_colour(d: &str) -> Rgb {
    match d {
        "input" => 0x1f6fd1,
        "output" => 0xc2410c,
        "inout" => 0x7c3aed,
        "interface" => 0x2e8b2e,
        _ => 0x777777,
    }
}

pub const HILITE: Rgb = 0xe11d48;
const NOTE: Rgb = 0xb45309;
const LOGIC_MERGE: usize = 60; // more logic elements than this -> one cloud per kind
pub const GROUP_THRESHOLD: usize = 250; // more instances than this -> group by type
const MAX_PINS: usize = 48;
const GX: f32 = 72.0; // gaps between boxes double as wiring channels
const GY: f32 = 56.0;
const STUB: f32 = 16.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Options {
    pub labels: bool,
    pub wires: bool,
    pub logic: bool,
    pub group: bool,
}

/// Where text sits relative to its point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    TopLeft,
    TopMid,
    Left,
    Right,
    BottomLeft,
    BottomRight,
}

pub enum Shape {
    Line { pts: Vec<P>, col: Rgb, w: f32 },
    Rect { min: P, max: P, fill: Option<Rgb>, col: Rgb, w: f32, dash: bool, round: f32 },
    Cloud { min: P, max: P, fill: Rgb, col: Rgb, w: f32 },
    Dot { c: P, r: f32, col: Rgb },
    Ring { c: P, r: f32, col: Rgb, w: f32 },
    Text { at: P, a: At, size: f32, bold: bool, text: String, col: Rgb },
}

pub struct ScenePin {
    /// box number, or usize::MAX for the module's own ports
    pub owner: usize,
    pub pin: Pin,
    pub nets: BTreeSet<String>,
    pub clock: bool,
    pub left: bool,
    /// outer end of the pin
    pub at: P,
}

pub const PARENT: usize = usize::MAX;

pub enum What {
    Inst(usize),
    Group(Vec<usize>),
    Logic(Vec<usize>),
}

pub struct Box {
    pub what: What,
    /// module, gate, unresolved... or the kind of logic
    pub kind: &'static str,
    pub name: Sym,
    pub type_name: Sym,
    pub title: String,
    sub: String,
    note: String,
    left: Vec<(Pin, bool)>,
    right: Vec<(Pin, bool)>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// room for net labels beside the box
    lw: f32,
    rw: f32,
    col: usize,
    py0: f32,
}

impl Box {
    pub fn is_logic(&self) -> bool {
        matches!(self.what, What::Logic(_))
    }
    pub fn pins(&self) -> impl Iterator<Item = &Pin> {
        self.left.iter().chain(&self.right).map(|p| &p.0)
    }
    fn pill(&self) -> bool {
        self.is_logic() && matches!(self.kind, "pass" | "const")
    }
}

#[derive(Default)]
pub struct Scene {
    pub boxes: Vec<Box>,
    pub pins: Vec<ScenePin>,
    pub shapes: Vec<Shape>,
    /// corners of everything drawn
    pub min: P,
    pub max: P,
    frame: (f32, f32, f32, f32),
    cols: Vec<(f32, f32)>,
    rows: Vec<(f32, f32)>,
}

/// A net picked by the user.
pub struct Highlight {
    pub key: (usize, String, bool),
    pub names: BTreeSet<String>,
    pub count: usize,
    pub shapes: Vec<Shape>,
}

fn chars(s: &str) -> f32 {
    s.chars().count() as f32
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.into() } else { s.chars().take(max - 2).chain("..".chars()).collect() }
}

fn net_label(p: &Pin) -> String {
    match p.expr {
        None if p.direction == "?" => String::new(),
        None | Some("") => "(open)".into(),
        Some(e) => cut(e, 28),
    }
}

fn is_left(p: &Pin) -> bool {
    p.is_interface || !matches!(p.direction, "output" | "inout")
}

fn longest(v: &[(Pin, bool)], f: impl Fn(&Pin) -> f32) -> f32 {
    v.iter().take(MAX_PINS).map(|p| f(&p.0)).fold(0.0, f32::max)
}

impl Scene {
    /// `cw`: width of a character of 12-unit monospace text.
    pub fn build(d: &Design, u: &Unit, o: Options, cw: f32) -> Scene {
        let mut s = Scene::default();
        let grouped = o.group && u.instances.len() > GROUP_THRESHOLD;
        if grouped {
            s.group_boxes(d, u, cw);
        } else {
            s.inst_boxes(d, u, o, cw);
            if o.logic && !u.logic.is_empty() {
                s.logic_boxes(d, u, cw);
            }
        }
        let own = unit_pins(d, u);
        s.place(u, &own, cw);
        s.draw(u, own, o.labels && !grouped);
        if o.wires && !grouped {
            s.wires();
        }
        s.bounds(cw);
        s
    }

    fn group_boxes(&mut self, d: &Design, u: &Unit, cw: f32) {
        let mut g = group_instances(&u.instances);
        g.sort_by_key(|x| (usize::MAX - x.1.len(), x.0.str()));
        for (t, list) in g {
            let i = &u.instances[list[0]];
            let title = format!("{t} \u{d7}{}", list.len());
            let kind = d.inst_kind(i);
            self.boxes.push(Box {
                what: What::Group(list), kind, name: i.name, type_name: t, sub: kind.into(), note: String::new(),
                left: vec![], right: vec![], x: 0.0, y: 0.0, w: (cw * chars(&title) + 30.0).max(150.0), h: 52.0,
                lw: 0.0, rw: 0.0, col: 0, py0: 50.0, title,
            });
        }
    }

    fn inst_boxes(&mut self, d: &Design, u: &Unit, o: Options, cw: f32) {
        let env = d.default_env(u);
        for (k, i) in u.instances.iter().enumerate() {
            let kind = d.inst_kind(i);
            let (left, right): (Vec<_>, Vec<_>) =
                instance_pins(d, u, i, &env).into_iter().map(|p| (p, false)).partition(|p| is_left(&p.0));
            let title = format!("{}{}", i.name, i.array);
            let sub = if kind == "module" { i.type_name.to_string() } else { format!("{}  [{kind}]", i.type_name) };
            let name = |v: &[(Pin, bool)]| longest(v, |p| chars(&p.name));
            let w = [
                130.0,
                cw * (name(&left) + name(&right)) + 50.0,
                cw * chars(&title) + 24.0,
                cw * chars(&sub) + 24.0,
            ]
            .into_iter()
            .fold(0.0, f32::max);
            let room = |v: &[(Pin, bool)]| {
                if o.labels { cw * longest(v, |p| chars(&net_label(p))) + 8.0 } else { 0.0 }
            };
            let mut note = if i.gen.is_empty() { String::new() } else { format!("gen {}", i.gen) };
            if !i.cond.is_empty() {
                note += &format!("{}`{}", if note.is_empty() { "" } else { " " }, i.cond);
            }
            self.boxes.push(Box {
                what: What::Inst(k), kind, name: i.name, type_name: i.type_name, title, sub, note,
                h: 44.0 + pin_rows(&left, &right) * 18.0,
                lw: room(&left), rw: room(&right), left, right, x: 0.0, y: 0.0, w, col: 0, py0: 50.0,
            });
        }
    }

    /// Internal logic as clouds and pass-throughs.
    fn logic_boxes(&mut self, d: &Design, u: &Unit, cw: f32) {
        let env = d.default_env(u);
        let mut skip: BTreeSet<&str> = BTreeSet::new();
        let imported = u.imports.iter().filter_map(|p| d.package(*p)).flat_map(|p| &p.typedefs);
        for t in u.typedefs.iter().chain(imported).filter(|t| t.kind == TdKind::Enum) {
            skip.extend(t.items.iter().filter_map(|i| i.str().split('=').next()).map(|s| s.trim()));
        }
        let elems = logic_elements(&u.logic);
        let mut width: HashMap<String, i128> = HashMap::new();
        for p in unit_pins(d, u) {
            if let Some(w) = p.width {
                width.insert(p.name, w);
            }
        }
        let mut count: HashMap<String, usize> = HashMap::new();
        for p in &u.ports {
            *count.entry(p.name.str().into()).or_default() += 1;
        }
        for b in &self.boxes {
            let mut nets = BTreeSet::new();
            for p in b.pins() {
                let Some(e) = p.expr else { continue };
                let n = nets_of(e);
                if let (Some(w), true) = (p.width, n.contains(e.trim())) {
                    width.entry(e.trim().into()).or_insert(w);
                }
                nets.extend(n);
            }
            for n in nets {
                *count.entry(n.into()).or_default() += 1;
            }
        }
        for g in &elems {
            let nets: BTreeSet<&str> =
                g.iter().flat_map(|&k| u.logic[k].reads.iter().chain(&*u.logic[k].writes)).map(|s| s.str()).collect();
            for n in nets {
                *count.entry(n.into()).or_default() += 1;
            }
        }
        for group in elems {
            let (mut reads, mut writes, mut clocks) = (Vec::new(), Vec::new(), BTreeSet::new());
            let (mut rs, mut ws) = (BTreeSet::new(), BTreeSet::new());
            for l in group.iter().map(|&k| &u.logic[k]) {
                reads.extend(l.reads.iter().map(|s| s.str()).filter(|s| rs.insert(*s)));
                writes.extend(l.writes.iter().map(|s| s.str()).filter(|s| ws.insert(*s)));
                clocks.extend(l.clocks.iter().map(|s| s.str()));
            }
            let uses = |n: &str| count.get(n).copied().unwrap_or(0);
            let known = |n: &&&str| skip.contains(**n) || env.look(n).is_some();
            let ins: Vec<&'static str> =
                reads.iter().filter(|n| !known(n) && !ws.contains(**n) && uses(n) >= 2).copied().collect();
            let outs: Vec<&'static str> =
                writes.iter().filter(|n| !known(n) && (uses(n) >= 2 || !rs.contains(**n))).copied().collect();
            if ins.is_empty() && outs.is_empty() {
                continue;
            }
            let has = |k: LogicKind| group.iter().any(|&i| u.logic[i].kind == k);
            let only = |ks: &[LogicKind]| group.iter().all(|&i| ks.contains(&u.logic[i].kind));
            let first = &u.logic[group[0]];
            let kind = if only(&[LogicKind::Pass])
                && group.iter().any(|&i| u.logic[i].sel.iter().any(|s| ins.contains(&s.str())))
            {
                "assign" // a[i] with a signal index: that's a mux, not a wire
            } else if only(&[first.kind]) {
                first.kind.text()
            } else if only(&[LogicKind::Pass, LogicKind::Const]) {
                "pass"
            } else if has(LogicKind::Ff) {
                "ff"
            } else {
                "comb"
            };
            let many = group.len() > 1;
            let title = match kind {
                "const" if !many => {
                    let v = first.text.str().split_once('=').map_or("", |x| x.1).trim();
                    format!("tie {}", v.chars().take(16).collect::<String>())
                }
                "pass" | "const" if !many => "pass".into(),
                "pass" | "const" => format!("pass \u{d7}{}", group.len()),
                "ff" if many => format!("registers \u{d7}{}", group.len()),
                _ if many => format!("logic \u{d7}{}", group.len()),
                _ if !matches!(
                    first.label.str(),
                    "assign" | "always" | "always_ff" | "always_comb" | "always_latch"
                ) =>
                {
                    first.label.to_string()
                }
                "assign" => "assign".into(),
                k => format!("always_{k}"),
            };
            let pin = |n: &'static str, dir: &'static str| {
                (Pin::net(n, dir, width.get(n).copied()), dir == "input" && clocks.contains(n))
            };
            let left: Vec<_> = ins.iter().map(|n| pin(n, "input")).collect();
            let right: Vec<_> = outs.iter().map(|n| pin(n, "output")).collect();
            let small = matches!(kind, "pass" | "const");
            let py0 = if small { 30.0 } else { 42.0 };
            let name = |v: &[(Pin, bool)]| longest(v, |p| chars(&p.name));
            let w = (if small { 70.0f32 } else { 110.0 })
                .max(cw * (name(&left) + name(&right)) + 40.0)
                .max(cw * chars(&title) + 30.0);
            let mut note = if first.gen.is_empty() { String::new() } else { format!("gen {}", first.gen) };
            if !first.cond.is_empty() {
                note += &format!("{}`{}", if note.is_empty() { "" } else { " " }, first.cond);
            }
            self.boxes.push(Box {
                name: first.label, type_name: Sym(0), what: What::Logic(group), kind, title, sub: String::new(), note,
                h: py0 + pin_rows(&left, &right) * 18.0 - 4.0,
                left, right, x: 0.0, y: 0.0, w, lw: 0.0, rw: 0.0, col: 0, py0,
            });
        }
    }

    /// Put the boxes in a grid; spacing follows the largest box of each row and column.
    fn place(&mut self, u: &Unit, own: &[Pin], cw: f32) {
        let n = self.boxes.len();
        let mut cols = 1;
        if n > 0 {
            let full: f32 = self.boxes.iter().map(|b| b.w + b.lw + b.rw).sum::<f32>() / n as f32;
            let high: f32 = self.boxes.iter().map(|b| b.h).sum::<f32>() / n as f32;
            cols = ((n as f32 * high * 1.6 / full.max(1.0)).sqrt().round() as usize).clamp(1, n);
        }
        let mut colw = vec![0f32; if n == 0 { 0 } else { cols }];
        let mut rowh = vec![0f32; n.div_ceil(cols)];
        for (k, b) in self.boxes.iter().enumerate() {
            colw[k % cols] = colw[k % cols].max(b.w + b.lw + b.rw);
            rowh[k / cols] = rowh[k / cols].max(b.h);
        }
        let label = own
            .iter()
            .filter(|p| is_left(p))
            .map(|p| chars(&p.name) + chars(&p.width_label()) + 1.0)
            .fold(4.0, f32::max);
        let (fx, fy) = (cw * label + 70.0, 30.0);
        let lay = |sizes: &[f32], from: f32, gap: f32| {
            let mut at = from;
            let v: Vec<(f32, f32)> = sizes
                .iter()
                .map(|s| {
                    let r = (at, *s);
                    at += s + gap;
                    r
                })
                .collect();
            (v, at - gap - from)
        };
        let (cx, mut inner_w) = lay(&colw, fx + 60.0, GX);
        let (ry, mut inner_h) = lay(&rowh, fy + 40.0 + GY / 2.0, GY);
        if n == 0 {
            (inner_w, inner_h) = (300.0, 60.0);
        }
        let nl = own.iter().filter(|p| is_left(p)).count();
        let need = nl.max(own.len() - nl) as f32 * 22.0 + 70.0;
        let fw = (inner_w + 120.0).max(cw * chars(u.name.str()) + 80.0).max(360.0);
        self.frame = (fx, fy, fw, (inner_h + 100.0).max(need));
        for (k, b) in self.boxes.iter_mut().enumerate() {
            let (x, w) = cx[k % cols];
            b.col = k % cols;
            b.x = x + b.lw + (w - (b.w + b.lw + b.rw)) / 2.0;
            b.y = ry[k / cols].0;
        }
        self.cols = cx;
        self.rows = ry;
    }

    fn text(&mut self, at: P, a: At, size: f32, text: impl Into<String>, col: Rgb) {
        self.shapes.push(Shape::Text { at, a, size, bold: false, text: text.into(), col });
    }

    fn draw(&mut self, u: &Unit, own: Vec<Pin>, labels: bool) {
        let (fx, fy, fw, fh) = self.frame;
        let (_, line, title) = kind_style(u.kind.text());
        self.shapes.push(Shape::Rect {
            min: (fx, fy), max: (fx + fw, fy + fh), fill: Some(0xfbfcfe), col: line, w: 2.5, dash: false, round: 0.0,
        });
        self.shapes.push(Shape::Text {
            at: (fx + 12.0, fy + 10.0), a: At::TopLeft, size: 17.0, bold: true, text: u.name.to_string(), col: title,
        });
        let (l, r): (Vec<Pin>, Vec<Pin>) = own.into_iter().partition(is_left);
        for (v, left) in [(l, true), (r, false)] {
            let step = ((fh - 70.0) / v.len().max(1) as f32).min(26.0);
            for (i, p) in v.into_iter().enumerate() {
                let y = fy + 50.0 + i as f32 * step;
                self.pin(PARENT, p, false, if left { fx } else { fx + fw }, y, left, false);
            }
        }
        for k in 0..self.boxes.len() {
            self.draw_box(k, labels);
        }
    }

    fn draw_box(&mut self, k: usize, labels: bool) {
        let b = &mut self.boxes[k];
        let (left, right) = (b.left.clone(), b.right.clone());
        let (x, y, w, h, py0) = (b.x, b.y, b.w, b.h, b.py0);
        let (kind, pill, logic) = (b.kind, b.pill(), b.is_logic());
        let group = matches!(b.what, What::Group(_));
        let (title, sub, note) = (b.title.clone(), b.sub.clone(), b.note.clone());
        let (fill, line, tcol) = kind_style(if group { "group" } else { kind });
        let (min, max) = ((x, y), (x + w, y + h));
        if logic && !pill {
            self.shapes.push(Shape::Cloud { min, max, fill, col: line, w: 1.6 });
        } else {
            let dash = pill || matches!(kind, "unresolved" | "skipped");
            let round = if pill { 10.0 } else { 0.0 };
            self.shapes.push(Shape::Rect { min, max, fill: Some(fill), col: line, w: 1.6, dash, round });
        }
        let (at, a, size) = if logic {
            ((x + w / 2.0, y + if pill { 5.0 } else { 8.0 }), At::TopMid, if pill { 11.0 } else { 13.0 })
        } else {
            ((x + 8.0, y + 5.0), At::TopLeft, 13.0)
        };
        self.shapes.push(Shape::Text { at, a, size, bold: !pill, text: title, col: tcol });
        if !sub.is_empty() {
            self.text((x + 8.0, y + 22.0), At::TopLeft, 11.0, sub, 0x555555);
        }
        if !note.is_empty() {
            self.text((x + w, y - 2.0), At::BottomRight, 10.5, note, NOTE);
        }
        for (v, isleft) in [(left, true), (right, false)] {
            let px = if isleft { x } else { x + w };
            let more = v.len().saturating_sub(MAX_PINS);
            for (i, (p, clock)) in v.into_iter().take(MAX_PINS).enumerate() {
                let py = y + py0 + i as f32 * 18.0;
                if clock {
                    let pts = vec![(px, py - 5.0), (px + 7.0, py), (px, py + 5.0)];
                    self.shapes.push(Shape::Line { pts, col: line, w: 1.3 });
                }
                self.pin(k, p, clock, px, py, isleft, labels && !logic);
            }
            if more > 0 {
                let (dx, a) = if isleft { (8.0, At::Left) } else { (-8.0, At::Right) };
                self.text((px + dx, y + py0 + MAX_PINS as f32 * 18.0), a, 10.5, format!("+{more} more"), 0x777777);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pin(&mut self, owner: usize, p: Pin, clock: bool, x: f32, y: f32, left: bool, label: bool) {
        let col = dir_colour(p.direction);
        let out = if left { x - STUB } else { x + STUB };
        let wl = p.width_label();
        let w = if p.is_interface {
            3.0
        } else if !wl.is_empty() {
            2.4
        } else {
            1.2
        };
        self.shapes.push(Shape::Line { pts: vec![(x, y), (out, y)], col, w });
        self.shapes.push(Shape::Dot { c: (out, y), r: 3.0, col });
        let sg = if left { -1.0 } else { 1.0 };
        if owner == PARENT {
            let mut t = if p.is_interface {
                format!("{} : {}", p.name, p.type_text)
            } else if wl.is_empty() {
                p.name.clone()
            } else {
                format!("{} [{}]", p.name, wl.trim_matches(['[', ']']))
            };
            let a = if left { At::Right } else { At::Left };
            if !p.cond.is_empty() {
                t = if left { format!("`{}  {t}", p.cond) } else { format!("{t}  `{}", p.cond) };
            }
            self.text((out + sg * 6.0, y), a, 12.0, t, col);
        } else {
            let inset = if clock { 11.0 } else { 5.0 };
            self.text((x - sg * inset, y), if left { At::Left } else { At::Right }, 12.0, p.name.clone(), col);
            let l = if label { net_label(&p) } else { String::new() };
            if !l.is_empty() {
                let lc = if l == "(open)" { 0x9ca3af } else { 0x374151 };
                let a = if left { At::BottomRight } else { At::BottomLeft };
                self.text((out + sg * 4.0, y - 1.0), a, 10.5, l, lc);
            }
        }
        let nets = if owner == PARENT {
            BTreeSet::from([p.name.clone()])
        } else {
            p.expr.map(nets_of).unwrap_or_default().into_iter().map(String::from).collect()
        };
        self.pins.push(ScenePin { owner, pin: p, nets, clock, left, at: (out, y) });
    }

    // -- wires ---------------------------------------------------------------------
    /// x of the vertical gap next to a pin's end.
    fn channel(&self, p: &ScenePin) -> f32 {
        let (Some(first), Some(last)) = (self.cols.first(), self.cols.last()) else {
            return self.frame.0 + self.frame.2 / 2.0;
        };
        if p.owner == PARENT {
            return if p.left { first.0 - GX / 2.0 } else { last.0 + last.1 + GX / 2.0 };
        }
        let c = self.cols[self.boxes[p.owner].col];
        if p.left { c.0 - GX / 2.0 } else { c.0 + c.1 + GX / 2.0 }
    }

    /// Route that stays in the gaps between boxes: out of the pin to the column gap
    /// beside it, along that gap to a row gap, across, and back in.
    fn route(&self, a: &ScenePin, b: &ScenePin, track: i32) -> Vec<P> {
        let off = track as f32 * 5.0;
        let ((x1, y1), (x2, y2)) = (a.at, b.at);
        let (c1, c2) = (self.channel(a) + off, self.channel(b) + off);
        if (c1 - c2).abs() < 1.0 {
            return vec![(x1, y1), (c1, y1), (c1, y2), (x2, y2)];
        }
        let mut gaps: Vec<f32> = match self.rows.first() {
            Some(r) => vec![r.0 - GY / 2.0],
            None => vec![self.frame.1 + self.frame.3 - 20.0],
        };
        gaps.extend(self.rows.iter().map(|r| r.0 + r.1 + GY / 2.0));
        let cost = |g: &f32| (y1 - g).abs() + (y2 - g).abs() + (y1 - g).abs() * 1e-3;
        let hy = gaps.into_iter().min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap_or(y1) + off * 0.6;
        vec![(x1, y1), (c1, y1), (c1, hy), (c2, hy), (c2, y2), (x2, y2)]
    }

    fn drives(p: &ScenePin) -> bool {
        p.pin.direction == if p.owner == PARENT { "input" } else { "output" }
    }

    fn wires(&mut self) {
        const PALETTE: [Rgb; 10] = [
            0x2563eb, 0xdc2626, 0x059669, 0xd97706, 0x7c3aed, 0xdb2777, 0x0891b2, 0x4d7c0f, 0x9333ea, 0xea580c,
        ];
        let mut nets: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, p) in self.pins.iter().enumerate() {
            for n in &p.nets {
                nets.entry(n).or_default().push(i);
            }
        }
        let mut out = Vec::new();
        let drawn = nets.values().filter(|e| (2..=14).contains(&e.len()));
        for (k, ends) in drawn.enumerate() {
            let src = ends.iter().copied().find(|&i| Self::drives(&self.pins[i])).unwrap_or(ends[0]);
            for &e in ends.iter().filter(|e| **e != src) {
                let pts = self.route(&self.pins[src], &self.pins[e], (k % 7) as i32 - 3);
                out.push(Shape::Line { pts, col: PALETTE[k % PALETTE.len()], w: 1.1 });
            }
        }
        // under the boxes, over the frame
        self.shapes.splice(1..1, out);
    }

    pub fn find_pin(&self, owner: usize, name: &str, left: Option<bool>) -> Option<usize> {
        self.pins.iter().position(|p| p.owner == owner && p.pin.name == name && left.is_none_or(|l| l == p.left))
    }

    /// Everything connected to a pin; None if it isn't connected.
    pub fn highlight(&self, pin: usize) -> Option<Highlight> {
        let src = &self.pins[pin];
        let mut names = src.nets.clone();
        if names.is_empty() {
            return None;
        }
        // a pass-through (assign a = b) joins its nets
        loop {
            let before = names.len();
            for b in &self.boxes {
                if b.kind == "pass" && matches!(&b.what, What::Logic(v) if v.len() == 1) {
                    let nets: BTreeSet<String> =
                        b.pins().filter_map(|p| p.expr).flat_map(nets_of).map(String::from).collect();
                    if !nets.is_disjoint(&names) {
                        names.extend(nets);
                    }
                }
            }
            if names.len() == before {
                break;
            }
        }
        let mut shapes = Vec::new();
        let mut count = 0;
        for (i, p) in self.pins.iter().enumerate().filter(|(_, p)| !p.nets.is_disjoint(&names)) {
            count += 1;
            shapes.push(Shape::Ring { c: p.at, r: 6.0, col: HILITE, w: 2.5 });
            if i != pin {
                shapes.push(Shape::Line { pts: self.route(src, p, 0), col: HILITE, w: 2.2 });
            }
        }
        // interface instances referred to by name
        for b in self.boxes.iter().filter(|b| matches!(b.what, What::Inst(_)) && names.contains(b.name.str())) {
            shapes.push(Shape::Rect {
                min: (b.x - 4.0, b.y - 4.0), max: (b.x + b.w + 4.0, b.y + b.h + 4.0), fill: None, col: HILITE,
                w: 2.5, dash: false, round: 0.0,
            });
        }
        Some(Highlight { key: (src.owner, src.pin.name.clone(), src.left), names, count, shapes })
    }

    fn bounds(&mut self, cw: f32) {
        let (fx, fy, fw, fh) = self.frame;
        let (mut lo, mut hi) = ((fx, fy), (fx + fw, fy + fh));
        for s in &self.shapes {
            if let Shape::Text { at, a, size, text, .. } = s {
                let w = chars(text) * cw * size / 12.0;
                let x0 = match a {
                    At::Right | At::BottomRight => at.0 - w,
                    At::TopMid => at.0 - w / 2.0,
                    _ => at.0,
                };
                lo.0 = lo.0.min(x0);
                hi.0 = hi.0.max(x0 + w);
            }
        }
        self.min = (lo.0 - 10.0, lo.1 - 10.0);
        self.max = (hi.0 + 10.0, hi.1 + 10.0);
    }

    /// The box at a point.
    pub fn box_at(&self, p: P) -> Option<usize> {
        self.boxes.iter().rposition(|b| b.x <= p.0 && p.0 <= b.x + b.w && b.y <= p.1 && p.1 <= b.y + b.h)
    }

    /// The pin at a point: its stub, its dot, or its name.
    pub fn pin_at(&self, p: P, cw: f32, slack: f32) -> Option<usize> {
        self.pins.iter().position(|q| {
            if (q.at.1 - p.1).abs() > 7.0f32.max(slack) {
                return false;
            }
            let name = chars(&q.pin.name) * cw + STUB + 8.0;
            let out = if q.owner == PARENT { name } else { 5.0 };
            let inner = if q.owner == PARENT { STUB } else { name };
            let (a, b) = if q.left { (q.at.0 - out, q.at.0 + inner) } else { (q.at.0 - inner, q.at.0 + out) };
            a <= p.0 && p.0 <= b
        })
    }

    pub fn to_svg(&self, extra: &[Shape]) -> String {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let (w, h) = (self.max.0 - self.min.0, self.max.1 - self.min.1);
        let mut o = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"{:.1} {:.1} \
             {w:.1} {h:.1}\" font-family=\"DejaVu Sans Mono, Consolas, monospace\">\n",
            self.min.0, self.min.1
        );
        for s in self.shapes.iter().chain(extra) {
            o += &match s {
                Shape::Line { pts, col, w } => format!(
                    "<polyline points=\"{}\" fill=\"none\" stroke=\"#{col:06x}\" stroke-width=\"{w}\"/>\n",
                    pts.iter().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect::<Vec<_>>().join(" ")
                ),
                Shape::Rect { min, max, fill, col, w, dash, round } => format!(
                    "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{round}\" fill=\"{}\" \
                     stroke=\"#{col:06x}\" stroke-width=\"{w}\"{}/>\n",
                    min.0, min.1, max.0 - min.0, max.1 - min.1,
                    fill.map_or("none".into(), |f| format!("#{f:06x}")),
                    if *dash { " stroke-dasharray=\"5 3\"" } else { "" }
                ),
                Shape::Cloud { min, max, fill, col, w } => format!(
                    "<polygon points=\"{}\" fill=\"#{fill:06x}\" stroke=\"#{col:06x}\" stroke-width=\"{w}\"/>\n",
                    cloud(*min, *max).iter().map(|p| format!("{:.1},{:.1}", p.0, p.1)).collect::<Vec<_>>().join(" ")
                ),
                Shape::Dot { c, r, col } => {
                    format!("<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r}\" fill=\"#{col:06x}\"/>\n", c.0, c.1)
                }
                Shape::Ring { c, r, col, w } => format!(
                    "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{r}\" fill=\"none\" stroke=\"#{col:06x}\" \
                     stroke-width=\"{w}\"/>\n",
                    c.0, c.1
                ),
                Shape::Text { at, a, size, bold, text, col } => {
                    let (anchor, dy) = match a {
                        At::TopLeft => ("start", 0.9),
                        At::TopMid => ("middle", 0.9),
                        At::Left => ("start", 0.35),
                        At::Right => ("end", 0.35),
                        At::BottomLeft => ("start", -0.2),
                        At::BottomRight => ("end", -0.2),
                    };
                    format!(
                        "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"{size}\" text-anchor=\"{anchor}\"{} \
                         fill=\"#{col:06x}\">{}</text>\n",
                        at.0, at.1 + dy * size, if *bold { " font-weight=\"bold\"" } else { "" }, esc(text)
                    )
                }
            };
        }
        o + "</svg>\n"
    }
}

fn pin_rows(l: &[(Pin, bool)], r: &[(Pin, bool)]) -> f32 {
    let n = |v: &[(Pin, bool)]| v.len().min(MAX_PINS + 1);
    n(l).max(n(r)).max(1) as f32
}

/// Merge logic with identical connections; merge per kind if there is a lot.
fn logic_elements(v: &[Logic]) -> Vec<Vec<usize>> {
    let mut idx: HashMap<(LogicKind, &[Sym], &[Sym], Sym, Sym), usize> = HashMap::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (k, l) in v.iter().enumerate() {
        let at = *idx.entry((l.kind, &l.reads, &l.writes, l.gen, l.cond)).or_insert_with(|| {
            out.push(vec![]);
            out.len() - 1
        });
        out[at].push(k);
    }
    if out.len() <= LOGIC_MERGE {
        return out;
    }
    let mut by: [Vec<usize>; 3] = Default::default(); // comb, ff, pass
    for g in out {
        by[match v[g[0]].kind {
            LogicKind::Pass | LogicKind::Const => 2,
            LogicKind::Ff => 1,
            _ => 0,
        }]
        .extend(g);
    }
    by.into_iter().filter(|g| !g.is_empty()).collect()
}

/// Outline of a cloud: scalloped top and bottom.
pub fn cloud(min: P, max: P) -> Vec<P> {
    const BUMP: f32 = 7.0;
    let n = (((max.0 - min.0) / 26.0) as usize).max(2);
    let step = (max.0 - min.0) / n as f32;
    let arc = |x: f32, y: f32, dir: f32| {
        (0..8).map(move |k| {
            let t = std::f32::consts::PI * k as f32 / 8.0;
            (x - dir * step / 2.0 * t.cos(), y - dir * BUMP * t.sin())
        })
    };
    let mut p: Vec<P> = Vec::new();
    for k in 0..n {
        p.extend(arc(min.0 + step * (k as f32 + 0.5), min.1 + BUMP, 1.0));
    }
    for k in 0..n {
        p.extend(arc(max.0 - step * (k as f32 + 0.5), max.1 - BUMP, -1.0));
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtlgraph_core::filelist::{args_of, parse_args};

    fn soc(o: Options) -> Scene {
        let f = concat!(env!("CARGO_MANIFEST_DIR"), "/../examples/files.f");
        let d = Design::new(parse_args(&args_of(&["-f".into(), f.into()]))).build(None);
        Scene::build(&d, d.module_named("soc_top").unwrap(), o, 7.2)
    }
    const ALL: Options = Options { labels: true, wires: true, logic: true, group: true };

    #[test]
    fn boxes_do_not_overlap() {
        let s = soc(ALL);
        for (i, a) in s.boxes.iter().enumerate() {
            for b in &s.boxes[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{} and {}", a.title, b.title);
            }
        }
    }

    /// Wires and highlighted nets run between the boxes, never across one.
    #[test]
    fn routes_stay_clear_of_boxes() {
        let s = soc(ALL);
        let mut lines = 0;
        for i in 0..s.pins.len() {
            for sh in s.highlight(i).into_iter().flat_map(|h| h.shapes) {
                let Shape::Line { pts, .. } = sh else { continue };
                lines += 1;
                for w in pts.windows(2) {
                    let (x0, x1) = (w[0].0.min(w[1].0), w[0].0.max(w[1].0));
                    let (y0, y1) = (w[0].1.min(w[1].1), w[0].1.max(w[1].1));
                    for b in &s.boxes {
                        let hit = x1 > b.x && x0 < b.x + b.w && y1 > b.y && y0 < b.y + b.h;
                        assert!(!hit, "wire crosses {}", b.title);
                    }
                }
            }
        }
        assert!(lines > 20);
    }

    #[test]
    fn highlight_finds_every_connection() {
        let s = soc(ALL);
        let fifo = s.boxes.iter().position(|b| b.title == "u_fifo").unwrap();
        let h = s.highlight(s.find_pin(fifo, "empty", None).unwrap()).unwrap();
        assert_eq!(h.count, 4);
        assert!(s.to_svg(&h.shapes).contains("u_fifo"));
    }
}
