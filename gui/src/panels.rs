//! The menus, the tabs on both sides, and the dialogs.

use eframe::egui::{self, text::LayoutJob, RichText, TextEdit, Ui};

use rtlgraph_core::design::{Design, Env};
use rtlgraph_core::expr::Look;
use rtlgraph_core::filelist::SKIP_FILE;
use rtlgraph_core::generate::{Generator, GENERATORS};
use rtlgraph_core::model::*;
use rtlgraph_core::pathutil::{basename, cwd, join, short_path};
use rtlgraph_core::sym::Sym;
use rtlgraph_core::view::{group_instances, instance_pins, unit_pins, Pin};

use crate::app::{App, Dialog, Focus, HierKey, Path, PortKey};
use crate::code::colour;
use crate::scene::{dir_colour, What, PARENT};
use crate::table::{self, Row, Tree};

const GREY: u32 = 0x777777;

fn cells(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn width_text(w: Option<i128>) -> String {
    w.map_or("?".into(), |w| w.to_string())
}

fn place(f: Sym, l: u32) -> String {
    format!("{}:{l}", basename(f.str()))
}

fn kind_colour(kind: &str) -> Option<u32> {
    match kind {
        "interface" => Some(0x1f5c1f),
        "unresolved" | "skipped" => Some(0x888888),
        "gate" => Some(0x6e5400),
        _ => None,
    }
}

fn tint(r: Row, c: Option<u32>) -> Row {
    match c {
        Some(c) => r.col(c),
        None => r,
    }
}

impl App {
    // ================================================================ menu
    pub fn menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Open files...").clicked() {
                    let f = rfd::FileDialog::new()
                        .add_filter("SystemVerilog / Verilog", &["sv", "v", "svh", "vh", "vg", "vo"])
                        .add_filter("All files", &["*"])
                        .pick_files();
                    if let Some(v) = f {
                        let mut a: Vec<String> = v.iter().map(|p| p.to_string_lossy().into_owned()).collect();
                        if let Some(d) = &self.design {
                            a.extend(d.src.incdirs.iter().map(|d| format!("+incdir+{d}")));
                        }
                        self.load(a, &ctx);
                    }
                }
                if ui.button("Open filelist (.f)...").clicked() {
                    let f = rfd::FileDialog::new()
                        .add_filter("Filelist", &["f", "vc", "lst"])
                        .add_filter("All files", &["*"])
                        .pick_file();
                    if let Some(p) = f {
                        self.load(vec!["-f".into(), p.to_string_lossy().into_owned()], &ctx);
                    }
                }
                if ui.button("Open folder...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.load(vec![p.to_string_lossy().into_owned()], &ctx);
                    }
                }
                if ui.button("Open by typing...   Ctrl+O").clicked() {
                    self.dialog = Some(Dialog::Open(String::new()));
                }
                if ui.button("Add include dir...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.args.push(format!("+incdir+{}", p.to_string_lossy()));
                        self.reload(&ctx);
                    }
                }
                if ui.button("Skip list (.rtlgraphignore)...").clicked() {
                    self.open_skip_list();
                }
                ui.separator();
                if ui.button("Reload   F5").clicked() {
                    self.reload(&ctx);
                }
                ui.separator();
                let session = || rfd::FileDialog::new().add_filter("rtlgraph session", &["json"]);
                if ui.button("Save session...").clicked() {
                    if let Some(p) = session().set_file_name("rtlgraph_session.json").save_file() {
                        self.save_session(&p.to_string_lossy());
                    }
                }
                if ui.button("Load session...").clicked() {
                    if let Some(p) = session().pick_file() {
                        self.load_session(&p.to_string_lossy(), &ctx);
                    }
                }
                ui.separator();
                if ui.button("Export view as SVG...").clicked() {
                    let name = format!("{}.svg", self.path.last().map_or("view", |p| &p.1));
                    if let Some(p) = rfd::FileDialog::new().set_file_name(name).save_file() {
                        self.save_svg(&p.to_string_lossy());
                    }
                }
                if ui.button("Export TikZ symbol of module...").clicked() {
                    self.save_tikz();
                }
                ui.separator();
                if ui.button("Quit   Ctrl+Q").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("View", |ui| {
                if ui.button("Up one level   Backspace").clicked() {
                    self.go_up();
                }
                if ui.button("Back   Alt+Left").clicked() {
                    self.go_back();
                }
                ui.separator();
                if ui.button("Zoom in   +").clicked() {
                    self.view.zoom_by(1.25, None);
                }
                if ui.button("Zoom out   \u{2212}").clicked() {
                    self.view.zoom_by(0.8, None);
                }
                if ui.button("Fit   F").clicked() {
                    self.view.fit = Some(1.6);
                }
                if ui.button("Actual size   1").clicked() {
                    self.view.zoom_by(1.0 / self.view.zoom, None);
                }
                ui.separator();
                let before = self.options;
                ui.checkbox(&mut self.options.labels, "Net labels on pins");
                ui.checkbox(&mut self.options.wires, "Draw wires");
                ui.checkbox(&mut self.options.logic, "Internal logic (assigns, always blocks)");
                ui.checkbox(&mut self.options.group, "Group large modules by type");
                if before != self.options {
                    self.relayout();
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("How to use").clicked() {
                    self.dialog = Some(Dialog::Help);
                }
            });
        });
    }

    pub fn save_svg(&mut self, file: &str) {
        let Some(s) = &self.scene else { return };
        let t = s.to_svg(self.highlight.as_ref().map_or(&[], |h| &h.shapes));
        self.save(file, &t);
    }

    fn save_tikz(&mut self) {
        let name = self.gen_unit.clone().or_else(|| self.path.last().map(|p| p.1.clone()));
        let (Some(d), Some(n)) = (&self.design, name) else { return };
        let Some(u) = d.module_named(&n) else { return };
        let g = Generator::new(d, u, None);
        let text = g.generate("tikz").unwrap_or_default();
        if let Some(p) = rfd::FileDialog::new().set_file_name(g.filename("tikz")).save_file() {
            self.save(&p.to_string_lossy(), &text);
        }
    }

    // ================================================================ left side
    pub fn left_tabs(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let n = self.design.as_ref().map_or(0, |d| d.warnings.len());
            let files = if n > 0 { format!("Files ({n} warnings)") } else { "Files".into() };
            for (i, t) in ["Hierarchy", "Modules", "Defines", &files].iter().enumerate() {
                ui.selectable_value(&mut self.left, i, *t);
            }
        });
        ui.separator();
        if self.design.is_none() {
            return;
        }
        match self.left {
            0 => self.hier_tab(ui),
            1 => self.modules_tab(ui),
            2 => self.defines_tab(ui),
            _ => self.files_tab(ui),
        }
    }

    pub fn fill_left(&mut self) {
        self.hier = Tree::default();
        self.hier_sel = None;
        self.mods_sel = None;
        let Some(d) = &self.design else { return };
        for (u, why) in d.tops() {
            let extra = why.as_ref().map_or(String::new(), |w| format!("  (not under any top: {w})"));
            let row = Row::new(vec![u.name.to_string(), format!("{}{extra}", u.kind.text())]);
            let path = vec![(u.name.to_string(), u.name.to_string())];
            let n = self.hier.add(None, tint(row, why.map(|_| 0x888888)), HierKey { path });
            if !u.instances.is_empty() {
                self.hier.set_lazy(n);
            }
        }
        let mut mods: Vec<&Unit> = d.units().chain(d.packages.iter().map(|&i| &d.all[i])).collect();
        mods.sort_by_key(|u| u.name.str().to_lowercase());
        self.mods = mods
            .iter()
            .map(|u| {
                let c = vec![u.name.to_string(), u.kind.text().into(), basename(u.file.str()).into()];
                (u.name.str(), tint(Row::new(c), kind_colour(u.kind.text())))
            })
            .collect();
        let mut units: std::collections::HashMap<Sym, Vec<&str>> = Default::default();
        for u in &d.all {
            units.entry(u.file).or_default().push(u.name.str());
        }
        self.files = d
            .files
            .iter()
            .map(|f| {
                let v = units.get(f).map_or(String::new(), |v| v[..v.len().min(20)].join(", "));
                (f.str(), Row::new(vec![basename(f.str()).into(), v]))
            })
            .collect();
        for f in &d.src.skipped {
            self.files.push(("", Row::new(vec![short_path(f), "not read (skip list)".into()]).col(0x888888)));
        }
        if self.hier.rows.len() == 1 {
            self.toggle_hier(0);
        }
    }

    fn toggle_hier(&mut self, at: usize) {
        let n = self.hier.rows[at];
        if self.hier.take_lazy(n) {
            self.fill_hier(n);
        }
        // the selected row moves when rows above it come or go
        let key = self.hier_sel.map(|s| self.hier.rows[s]);
        self.hier.toggle(at);
        self.hier_sel = key.and_then(|k| self.hier.rows.iter().position(|&r| r == k));
    }

    fn fill_hier(&mut self, n: usize) {
        let path = self.hier.nodes[n].key.path.clone();
        let (Some(d), Some(last)) = (&self.design, path.last()) else { return };
        let Some(u) = d.module_named(&last.1) else { return };
        let mut gates = Vec::new();
        let many = u.instances.len() > 2000;
        let add = |tree: &mut Tree<HierKey>, label: String, t: Sym, kind: &'static str, step: String| {
            let mut p: Path = path.clone();
            p.push((step, t.to_string()));
            let row = tint(Row::new(vec![label, t.to_string()]), kind_colour(kind));
            let k = tree.add(Some(n), row, HierKey { path: p });
            if d.module(t).is_some_and(|m| !m.instances.is_empty()) {
                tree.set_lazy(k);
            }
        };
        for (t, list) in group_instances(&u.instances) {
            let kind = d.inst_kind(&u.instances[list[0]]);
            if kind == "gate" {
                gates.push(format!("{t}\u{d7}{}", list.len()));
            } else if many && list.len() > 20 {
                let l = format!("{t}  \u{d7}{}", list.len());
                add(&mut self.hier, l, t, kind, format!("{t}\u{d7}{}", list.len()));
            } else {
                for i in list.iter().map(|&k| &u.instances[k]) {
                    add(&mut self.hier, format!("{}{}", i.name, i.array), t, kind, i.name.to_string());
                }
            }
        }
        if !gates.is_empty() {
            gates.sort();
            let row = Row::new(vec![format!("gates: {}", gates.join(", ")), String::new()]).col(0x6e5400);
            self.hier.add(Some(n), row, HierKey { path: vec![] });
        }
    }

    fn hier_tab(&mut self, ui: &mut Ui) {
        let e = self.hier.show(ui, "hier", &[("Instance", 170.0), ("Module", 140.0)], self.hier_sel, None);
        if let Some(k) = e.clicked {
            self.hier_sel = Some(k);
            if let Some(p) = self.hier.key(k).map(|h| h.path.clone()).filter(|p| !p.is_empty()) {
                self.show_path(p, true);
            }
        }
        if let Some(k) = e.toggled.or(e.double) {
            self.toggle_hier(k);
        }
    }

    fn modules_tab(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Filter");
            let r = ui.add(TextEdit::singleline(&mut self.filter).desired_width(f32::INFINITY));
            if std::mem::take(&mut self.focus_filter) {
                r.request_focus();
            }
            if r.changed() {
                self.mods_sel = None;
            }
        });
        let f = self.filter.trim().to_lowercase();
        let v: Vec<usize> = (0..self.mods.len()).filter(|&i| self.mods[i].0.to_lowercase().contains(&f)).collect();
        let cols = [("Name", 160.0), ("Kind", 70.0), ("File", 100.0)];
        let e = table::show(ui, "mods", &cols, v.len(), self.mods_sel, None, |k| self.mods[v[k]].1.clone());
        if let Some(k) = e.clicked {
            self.mods_sel = Some(k);
            self.focus_unit(self.mods[v[k]].0);
        }
        if let Some(k) = e.double {
            let n = self.mods[v[k]].0.to_string();
            if self.design.as_ref().is_some_and(|d| d.module_named(&n).is_some()) {
                self.show_path(vec![(n.clone(), n)], true);
            } else {
                self.right = 0;
            }
        }
    }

    fn defines_tab(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(TextEdit::singleline(&mut self.def_filter).desired_width(f32::INFINITY));
        });
        let mut act: Option<Option<Option<String>>> = None; // Some(None) = as in source
        egui::Panel::bottom("defs").show_separator_line(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Value");
                ui.add(TextEdit::singleline(&mut self.def_value).desired_width(f32::INFINITY));
            });
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.def_sel.is_some(), |ui| {
                    if ui.button("Define").clicked() {
                        act = Some(Some(Some(self.def_value.clone())));
                    }
                    if ui.button("Undefine").clicked() {
                        act = Some(Some(None));
                    }
                    if ui.button("As in source").clicked() {
                        act = Some(None);
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui.button("New macro...").clicked() {
                    self.dialog = Some(Dialog::Macro { name: String::new(), value: String::new() });
                }
                ui.checkbox(&mut self.guards, "Include guards");
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.auto_apply, "Re-parse on change");
                if !self.auto_apply && ui.button("Apply").clicked() {
                    self.reload(&ctx);
                }
            });
            ui.label(RichText::new("Double-click a macro to flip it. Yellow rows override the source.").weak());
        });
        let Some(d) = &self.design else { return };
        let f = self.def_filter.trim().to_lowercase();
        let mut rows: Vec<(&str, Row)> = Vec::new();
        // overrides for macros that were not there when the design was last read
        let mut fresh: Vec<&String> =
            self.forced.keys().filter(|n| !d.defines.iter().any(|r| r.name.str() == *n)).collect();
        fresh.sort();
        for n in fresh {
            let mut r = Row::new(vec![n.clone(), "to be applied".into(), String::new(), String::new()]);
            r.bg = Some(crate::rgb(0xfff3c4));
            rows.push((n, r));
        }
        for r in &d.defines {
            let forced = self.forced.get(r.name.str());
            if r.guard && !self.guards && forced.is_none() || !r.name.str().to_lowercase().contains(&f) {
                continue;
            }
            let state = match forced {
                Some(Some(_)) => "forced on".to_string(),
                Some(None) => "forced off".to_string(),
                None => format!(
                    "{}{}", if r.defined { "defined" } else { "undefined" }, if r.cmdline { " (cmd)" } else { "" }
                ),
            };
            let mut v: String = r.value.replace('\n', " ").chars().take(80).collect();
            if let Some(p) = &r.params {
                v = format!("({}) {v}", p.join(","));
            }
            let mut row = Row::new(vec![r.name.to_string(), state, v, r.tested.len().to_string()]);
            if !r.defined {
                row = row.col(0x999999);
            }
            if forced.is_some() {
                row.bg = Some(crate::rgb(0xfff3c4));
            }
            rows.push((r.name.str(), row));
        }
        let sel = self.def_sel.as_ref().and_then(|n| rows.iter().position(|r| r.0 == n));
        let cols = [("Macro", 120.0), ("State", 80.0), ("Value", 60.0), ("Uses", 40.0)];
        let e = table::show(ui, "defs", &cols, rows.len(), sel, None, |k| rows[k].1.clone());
        let name = |k: Option<usize>| k.map(|k| rows[k].0.to_string());
        let (clicked, double) = (name(e.clicked), name(e.double));
        if let Some(n) = clicked {
            let r = d.defines.iter().find(|r| r.name.str() == n);
            self.def_value = match (self.forced.get(&n), r) {
                (Some(Some(v)), _) => v.clone(),
                (_, Some(r)) if r.params.is_none() => r.value.clone(),
                _ => String::new(),
            };
            let at = r.and_then(|r| r.places.first().map(|p| (p.0, p.1)).or(r.tested.first().copied()));
            if let Some((f, l)) = at {
                self.source.open(f.str(), l as usize);
            }
            self.def_sel = Some(n);
        }
        if let Some(n) = double {
            let on = match self.forced.get(&n) {
                Some(v) => v.is_some(),
                None => d.defines.iter().any(|r| r.name.str() == n && r.defined),
            };
            let v = if on { None } else { Some(self.def_value.clone()) };
            self.set_define(&n, Some(v), &ctx);
        } else if let (Some(a), Some(n)) = (act, self.def_sel.clone()) {
            self.set_define(&n, a, &ctx);
        }
    }

    /// Override a macro: Some(Some(value)) defines it, Some(None) undefines it, None goes
    /// back to what the source says.
    pub fn set_define(&mut self, name: &str, to: Option<Option<String>>, ctx: &egui::Context) {
        match to {
            Some(v) => self.forced.insert(name.into(), v),
            None => self.forced.remove(name),
        };
        if self.auto_apply {
            self.reload(ctx);
        } else {
            self.status = format!("Override set for `{name}; press Apply to re-parse");
        }
    }

    fn files_tab(&mut self, ui: &mut Ui) {
        let mut open = None;
        egui::Panel::bottom("warnings").resizable(true).default_size(260.0).show(ui, |ui| {
            let Some(d) = &self.design else { return };
            let row = |k: usize| {
                let (f, l, m) = &d.warnings[k];
                let at = match (f.is_empty(), l) {
                    (true, _) => "-".into(),
                    (_, 0) => basename(f.str()).to_string(),
                    _ => place(*f, *l),
                };
                Row::new(vec![at, m.clone()])
            };
            let n = d.warnings.len();
            let e = table::show(ui, "warns", &[("Where", 120.0), ("Message", 900.0)], n, None, None, row);
            if let Some(k) = e.clicked.filter(|&k| !d.warnings[k].0.is_empty()) {
                open = Some((d.warnings[k].0.str(), d.warnings[k].1.max(1) as usize));
            }
        });
        let cols = [("File", 150.0), ("Modules", 400.0)];
        let e = table::show(ui, "files", &cols, self.files.len(), None, None, |k| self.files[k].1.clone());
        if let Some(k) = e.clicked.filter(|&k| !self.files[k].0.is_empty()) {
            open = Some((self.files[k].0, 1));
        }
        if let Some((f, l)) = open {
            self.source.open(f, l);
            self.right = 4;
        }
    }

    // ================================================================ right side
    pub fn focus_current(&mut self) {
        if let Some(p) = self.path.last() {
            let n = p.1.clone();
            self.focus_unit(&n);
        }
    }

    /// Show the same thing again after the design was re-read.
    pub fn refocus(&mut self) {
        match self.focus.clone() {
            Focus::Unit(n) if self.design.as_ref().is_some_and(|d| d.unit_named(&n).is_some()) => self.focus_unit(&n),
            _ => self.focus_current(),
        }
    }

    pub fn focus_unit(&mut self, name: &str) {
        self.focus = Focus::Unit(name.into());
        self.fill_right(None);
    }

    pub fn focus_box(&mut self, k: usize, port: Option<String>) {
        self.focus = Focus::Box(k);
        self.fill_right(Some(k));
        if let Some(p) = port {
            let at = (0..self.ports.rows.len()).find(|&r| matches!(self.ports.key(r), Some(PortKey::Pin(n)) if *n == p));
            self.ports_sel = at;
            self.ports_to = at;
        }
    }

    fn fill_right(&mut self, bx: Option<usize>) {
        self.ports = Tree::default();
        self.ports_sel = None;
        self.params.clear();
        let Some(d) = &self.design else { return };
        let name = match &self.focus {
            Focus::Unit(n) => n.clone(),
            _ => String::new(),
        };
        let parent = self.path.last().and_then(|p| d.module_named(&p.1));
        let b = bx.and_then(|k| self.scene.as_ref().map(|s| &s.boxes[k]));
        let mut child: Option<&Unit> = None;
        let mut src = None;
        let ports = &mut self.ports;
        if let (Some(b), Some(u)) = (b, parent) {
            child = d.module(b.type_name);
            match &b.what {
                What::Logic(v) => {
                    let l = &u.logic[v[0]];
                    let mut t = format!("{}\n{}", b.title, place(l.file, l.line));
                    if v.len() > 1 {
                        t += &format!("  (+{} more)", v.len() - 1);
                    }
                    for &k in v.iter().take(4) {
                        t += &format!("\n{}", u.logic[k].text);
                    }
                    if v.len() > 4 {
                        t += "\n...";
                    }
                    self.info = t;
                    for p in b.pins() {
                        add_pin(d, None, ports, p, false);
                    }
                    src = Some((l.file, l.line));
                }
                What::Inst(k) => {
                    let i = &u.instances[*k];
                    let mut t = format!(
                        "instance {}{} of {}  [{}]\n{}", i.name, i.array, i.type_name, b.kind, place(i.file, i.line)
                    );
                    if !i.gen.is_empty() {
                        t += &format!("   generate: {}", i.gen);
                    }
                    if !i.cond.is_empty() {
                        t += &format!("   `ifdef: {}", i.cond);
                    }
                    if child.is_none() && b.kind == "unresolved" {
                        t += "\nNo definition found (black box)";
                    }
                    self.info = t;
                    let env = d.default_env(u);
                    for p in instance_pins(d, u, i, &env) {
                        add_pin(d, child, ports, &p, true);
                    }
                    let over = u.inst_params(i);
                    match child {
                        Some(c) => self.params = param_rows(d, c, over, Some(&env)),
                        None => {
                            for (k, (n, v)) in over.iter().enumerate() {
                                let n = if n.is_empty() { format!("#{k}") } else { n.to_string() };
                                self.params.push(Row::new(vec![n, "override".into(), "".into(), v.to_string()]));
                            }
                        }
                    }
                    src = Some((i.file, i.line));
                }
                What::Group(v) => {
                    self.info = format!("{} instances of {} {}", v.len(), b.kind, b.type_name);
                    match child {
                        Some(c) => {
                            self.info += &format!("\n{}", place(c.file, c.line));
                            unit_pins(d, c).iter().for_each(|p| add_pin(d, Some(c), ports, p, false));
                            self.params = param_rows(d, c, &[], None);
                        }
                        None => self.info += "\nno definition found (black box)",
                    }
                }
            }
        } else if let Some(u) = d.unit_named(&name) {
            child = Some(u);
            let mut t = format!("{} {}\n{}", u.kind.text(), u.name, place(u.file, u.line));
            let users = d.parents(u.name);
            if !users.is_empty() {
                let l: Vec<&str> = users.iter().take(8).map(|s| s.str()).collect();
                t += &format!("\nused in: {}{}", l.join(", "), if users.len() > 8 { " ..." } else { "" });
            }
            if u.kind == UnitKind::Package {
                t += &format!("\n{} typedefs, {} parameters", u.typedefs.len(), u.params.len());
                package_rows(d, u, ports);
            } else {
                let notes = d.notes_for(u);
                for n in notes.iter().take(5) {
                    t += &format!("\nNote: {n}");
                }
                if notes.len() > 5 {
                    t += &format!("\n... {} more (Files tab)", notes.len() - 5);
                }
                if u.kind == UnitKind::Interface {
                    interface_rows(d, u, ports);
                } else {
                    unit_pins(d, u).iter().for_each(|p| add_pin(d, Some(u), ports, p, false));
                }
            }
            self.info = t;
            self.params = param_rows(d, u, &[], None);
            src = Some((u.file, u.line));
        }
        let gen_unit =
            child.filter(|u| !matches!(u.kind, UnitKind::Package | UnitKind::Udp)).map(|u| u.name.to_string());
        if let Some(n) = gen_unit.clone().filter(|_| gen_unit != self.gen_unit || self.gen_prefix.is_empty()) {
            self.gen_prefix = n;
        }
        self.gen_unit = gen_unit;
        // a box without instances of its own keeps the list of the module it is in
        let list = child.filter(|u| !u.instances.is_empty()).or(parent);
        let list_name = list.map_or(String::new(), |u| u.name.to_string());
        self.insts = list.map(|u| instance_rows(d, u)).unwrap_or_default();
        self.inst_unit = list_name;
        self.insts_sel = None;
        if let Some((f, l)) = src {
            let (f, l) = (f.str(), l as usize);
            self.source.open(f, l);
        }
    }

    pub fn right_tabs(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (i, t) in ["Ports", "Params", "Instances", "Generate", "Source"].iter().enumerate() {
                ui.selectable_value(&mut self.right, i, *t);
            }
        });
        ui.separator();
        if self.design.is_none() {
            return;
        }
        match self.right {
            0 => self.ports_tab(ui),
            1 => {
                let cols = [("Name", 120.0), ("Kind", 75.0), ("Type", 70.0), ("Value", 120.0), ("=", 60.0)];
                table::show(ui, "params", &cols, self.params.len(), None, None, |k| self.params[k].clone());
            }
            2 => self.instances_tab(ui),
            3 => self.generate_tab(ui),
            _ => {
                ui.label(RichText::new(format!("{} : {}", short_path(&self.source.path), self.source.line)).weak());
                self.source.show(ui);
            }
        }
    }

    fn ports_tab(&mut self, ui: &mut Ui) {
        ui.add(egui::Label::new(self.info.as_str()).wrap().selectable(true));
        ui.add_space(4.0);
        egui::Panel::bottom("ports-buttons").show_separator_line(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Copy port list").clicked() {
                    let l: Vec<String> = self.ports.nodes.iter().filter(|n| n.row.depth == 0)
                        .map(|n| n.row.cells.join("\t")).collect();
                    ui.copy_text(l.join("\n"));
                    self.status = "Port list copied".into();
                }
                if ui.button("Copy instantiation template").clicked() {
                    if let Some(t) = self.template() {
                        ui.copy_text(t);
                        self.status = "Instantiation template copied".into();
                    }
                }
                if ui.button("Open in canvas").clicked() {
                    match self.focus.clone() {
                        Focus::Box(k) => self.descend(k),
                        Focus::Unit(n) => self.show_path(vec![(n.clone(), n)], true),
                        Focus::None => {}
                    }
                }
            });
        });
        let cols = [
            ("Port", 120.0), ("Dir", 60.0), ("Type", 115.0), ("Width", 45.0), ("Connected to", 100.0), ("`ifdef", 70.0),
        ];
        let e = self.ports.show(ui, "ports", &cols, self.ports_sel, self.ports_to.take());
        if let Some(k) = e.toggled {
            self.ports.toggle(k);
            self.ports_sel = None;
        }
        if let Some(k) = e.clicked {
            self.ports_sel = Some(k);
            if let Some(PortKey::Pin(n)) = self.ports.key(k) {
                let owner = match self.focus {
                    Focus::Box(b) => Some(b),
                    Focus::Unit(_) if self.current().map(|u| u.name.str()) == self.focus_name() => Some(PARENT),
                    _ => None,
                };
                let pin = owner.and_then(|o| self.scene.as_ref()?.find_pin(o, n, None));
                self.set_highlight(pin);
            }
        }
    }

    fn focus_name(&self) -> Option<&str> {
        match &self.focus {
            Focus::Unit(n) => Some(n),
            _ => None,
        }
    }

    /// Ready-to-paste instantiation of the selected module.
    fn template(&self) -> Option<String> {
        let u = self.design.as_ref()?.module_named(self.gen_unit.as_ref()?)?;
        let p: Vec<String> =
            u.params.iter().filter(|p| !p.local).map(|p| format!("  .{}({})", p.name, p.value)).collect();
        let w = u.ports.iter().map(|p| p.name.str().len()).max().unwrap_or(1);
        let c: Vec<String> = u.ports.iter().map(|p| format!("  .{0:<w$}({0:<w$})", p.name)).collect();
        let p = if p.is_empty() { String::new() } else { format!("#(\n{}\n) ", p.join(",\n")) };
        Some(format!("{} {p}u_{} (\n{}\n);\n", u.name, u.name, c.join(",\n")))
    }

    fn instances_tab(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(format!("Instances in {}. Double-click one to go into it.", self.inst_unit)).weak());
        let cols = [("Instance / port", 150.0), ("Module / net", 130.0), ("Kind", 70.0), ("Where", 110.0)];
        let e = self.insts.show(ui, "insts", &cols, self.insts_sel, None);
        if let Some(k) = e.toggled {
            self.insts.toggle(k);
            self.insts_sel = None;
        }
        if e.clicked.is_some() {
            self.insts_sel = e.clicked;
        }
        let Some(k) = e.double.and_then(|k| *self.insts.key(k)?) else { return };
        let Some(u) = self.design.as_ref().and_then(|d| d.module_named(&self.inst_unit)) else { return };
        let i = &u.instances[k];
        let step = (i.name.to_string(), i.type_name.to_string());
        let mut p = if self.path.last().is_some_and(|p| p.1 == self.inst_unit) {
            self.path.clone()
        } else {
            vec![(self.inst_unit.clone(), self.inst_unit.clone())]
        };
        p.push(step);
        self.show_path(p, true);
    }

    pub fn generate(&mut self) {
        let u = self.design.as_ref().zip(self.gen_unit.as_ref()).and_then(|(d, n)| Some((d, d.module_named(n)?)));
        let Some((d, u)) = u else {
            self.status = "Select a module first: click its box, or pick it in Modules".into();
            return;
        };
        let g = Generator::new(d, u, Some(self.gen_prefix.trim()));
        self.gen_files = GENERATORS
            .iter()
            .zip(&self.gen_on)
            .filter(|(_, on)| **on)
            .filter_map(|(k, _)| Some((g.filename(k.0), g.generate(k.0)?)))
            .collect();
        self.gen_pick = 0;
        self.status = format!("Generated {} file(s) for {}", self.gen_files.len(), u.name);
    }

    fn generate_tab(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(format!("Module: {}", self.gen_unit.as_deref().unwrap_or("-"))).strong());
        ui.horizontal(|ui| {
            ui.label("Name prefix");
            ui.add(TextEdit::singleline(&mut self.gen_prefix).desired_width(220.0));
            if let Some(n) = self.gen_unit.clone().filter(|n| *n != self.gen_prefix) {
                if ui.button("Use module name").clicked() {
                    self.gen_prefix = n;
                }
            }
        });
        egui::Grid::new("kinds").num_columns(2).show(ui, |ui| {
            for (i, (_, label)) in GENERATORS.iter().enumerate() {
                ui.checkbox(&mut self.gen_on[i], *label);
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Generate").clicked() {
                self.generate();
            }
            if ui.button("Save all to folder...").clicked() {
                if self.gen_files.is_empty() {
                    self.generate();
                }
                if let Some(dir) = Some(()).filter(|_| !self.gen_files.is_empty()).and_then(|_| rfd::FileDialog::new().pick_folder()) {
                    let bad = self.gen_files.iter().find_map(|(n, t)| std::fs::write(dir.join(n), t).err());
                    self.status = match bad {
                        Some(e) => format!("Cannot write to {}: {e}", dir.display()),
                        None => format!("Saved {} files to {}", self.gen_files.len(), dir.display()),
                    };
                }
            }
        });
        if self.gen_files.is_empty() {
            return;
        }
        self.gen_pick = self.gen_pick.min(self.gen_files.len() - 1);
        ui.separator();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("gen-file")
                .width(260.0)
                .selected_text(self.gen_files[self.gen_pick].0.clone())
                .show_ui(ui, |ui| {
                    for (i, f) in self.gen_files.iter().enumerate() {
                        ui.selectable_value(&mut self.gen_pick, i, f.0.as_str());
                    }
                });
            let (name, text) = self.gen_files[self.gen_pick].clone();
            if ui.button("Copy").clicked() {
                ui.copy_text(text.clone());
                self.status = format!("Copied {name}");
            }
            if ui.button("Save as...").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name(&name).save_file() {
                    self.save(&p.to_string_lossy(), &text);
                }
            }
        });
        let pick = self.gen_pick;
        egui::ScrollArea::both().id_salt(("gen", pick)).auto_shrink([false, false]).show(ui, |ui| {
            let mut paint = |ui: &Ui, t: &dyn egui::TextBuffer, _wrap: f32| {
                let mut job = LayoutJob::default();
                colour(&mut job, t.as_str(), 12.0, false);
                job.wrap.max_width = f32::INFINITY;
                ui.fonts_mut(|f| f.layout_job(job))
            };
            ui.add(
                TextEdit::multiline(&mut self.gen_files[pick].1)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .layouter(&mut paint),
            );
        });
    }

    // ================================================================ dialogs
    fn open_skip_list(&mut self) {
        let used = self.design.as_ref().and_then(|d| d.src.skip.files.first().cloned());
        let path = used.unwrap_or_else(|| join(&cwd(), SKIP_FILE));
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        self.dialog = Some(Dialog::Skip { path, text });
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.dialog.take() else { return };
        let mut open = true;
        let mut ok = false;
        let title = match &dlg {
            Dialog::Open(_) => "Open",
            Dialog::Skip { .. } => "Skip list",
            Dialog::Macro { .. } => "New macro",
            Dialog::Help => "How to use",
        };
        let w = egui::Window::new(title).collapsible(false).open(&mut open).default_width(520.0);
        w.show(ctx, |ui| match &mut dlg {
            Dialog::Open(t) => {
                ui.label("Files, folders and simulator options, as on the command line:");
                ui.label(RichText::new("-f rtl.f     rtl/ tb/top.sv     +incdir+inc +define+SYNTHESIS").monospace());
                let r = ui.add(TextEdit::singleline(t).desired_width(500.0).font(egui::TextStyle::Monospace));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ok = true;
                } else if t.is_empty() {
                    r.request_focus();
                }
                ok |= ui.button("Open").clicked();
            }
            Dialog::Skip { path, text } => {
                ui.label(format!("{}\n\nFiles, folders and modules not to read, one per line, like a .gitignore:", short_path(path)));
                ui.label(RichText::new("stubs/      tb/**      *_bb.v      module:vendor_*").monospace());
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    ui.add(TextEdit::multiline(text).code_editor().desired_rows(14).desired_width(500.0));
                });
                ok = ui.button("Save and re-read").clicked();
            }
            Dialog::Macro { name, value } => {
                egui::Grid::new("macro").show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(name);
                    ui.end_row();
                    ui.label("Value");
                    ui.text_edit_singleline(value);
                    ui.end_row();
                });
                ok = ui.button("Define").clicked();
            }
            Dialog::Help => {
                ui.label(HELP);
            }
        });
        if ok {
            match dlg {
                Dialog::Open(t) => self.load(split_args(&t), ctx),
                Dialog::Skip { path, text } => {
                    self.save(&path, &(text.trim_end().to_string() + "\n"));
                    self.reload(ctx);
                }
                Dialog::Macro { name, value } => {
                    let n = name.trim().trim_start_matches('`').to_string();
                    if !n.is_empty() {
                        self.set_define(&n, Some(Some(value)), ctx);
                    }
                }
                Dialog::Help => {}
            }
        } else if open && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.dialog = Some(dlg);
        }
    }
}

const HELP: &str = "\
Click a box to see its ports, parameters and source.
Double-click a box to go into it; Backspace goes up, Alt+Left goes back.
Click a pin or a port to highlight its net. Escape clears it.
Right-click a box for its source, or to open it as the top.

Wheel zooms at the pointer, dragging moves the view, Shift+wheel moves sideways.
F or 0 fits the view, 1 shows it at 100%, + and - zoom.

Clouds are internal logic: purple for combinational, blue for registers.
A dashed box labelled 'pass' only passes signals through.

Defines: double-click a macro to flip it and re-read the design.
Generate: structs, interfaces and converters for the selected module.
F5 re-reads the files. Ctrl+F searches the modules.";

/// Split typed arguments on spaces, keeping \"quoted parts\" together.
fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (Vec::new(), String::new(), false, false);
    for c in s.chars() {
        match c {
            '"' => {
                quote = !quote;
                any = true;
            }
            c if c.is_whitespace() && !quote => {
                if any {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

// ==================================================================== rows
fn add_pin(d: &Design, unit: Option<&Unit>, t: &mut Tree<PortKey>, p: &Pin, with_net: bool) {
    let net = if with_net { p.expr.filter(|e| !e.is_empty()).unwrap_or("(open)") } else { "" };
    let mut w = p.width_label();
    if w.is_empty() && !p.is_interface && p.direction != "?" {
        w = "1".into();
    }
    let row = Row::new(cells(&[&p.name, p.direction, &p.type_text, &w, net, p.cond.str()]));
    let n = t.add(None, row.col(dir_colour(p.direction)), PortKey::Pin(p.name.clone()));
    if p.is_interface {
        let Some(i) = d.module(p.dtype) else { return };
        let mp = i.modports.iter().find(|m| m.0 == p.modport && !p.modport.is_empty()).map(|m| &m.1);
        let sigs: Vec<(Sym, Sym)> = match mp {
            Some(v) if !v.is_empty() => v.clone(),
            _ => i.signals.iter().map(|s| (Sym(0), s.name)).collect(),
        };
        for (dir, s) in sigs {
            t.add(Some(n), Row::new(cells(&[s.str(), dir.str()])).col(0x555555), PortKey::Other);
        }
    } else if let Some(u) = unit {
        add_members(d, u, t, n, p.dtype.str(), 0);
    }
}

/// Fields of a struct type, or the names of an enum, below a row.
fn add_members(d: &Design, u: &Unit, t: &mut Tree<PortKey>, n: usize, dtype: &str, depth: usize) {
    if depth > 4 {
        return;
    }
    let Some(td) = d.struct_of(dtype, u) else {
        if let Some(e) = d.lookup_typedef(dtype, Some(u)).filter(|e| e.kind == TdKind::Enum) {
            let v: Vec<&str> = e.items.iter().map(|i| i.str()).collect();
            let row = Row::new(cells(&[&format!("enum {}", e.base), "", &v.join(", ")]));
            t.add(Some(n), row.col(0x555555), PortKey::Other);
        }
        return;
    };
    let (env, scope) = d.typedef_scope(td);
    for m in &td.members {
        let w = d.width_of(m.dtype, &m.packed, scope, &env).map_or(String::new(), |w| w.to_string());
        let ty = format!("{} {}", m.dtype, cat(&m.packed)).trim().to_string() + &cat(&m.unpacked);
        let k = t.add(Some(n), Row::new(cells(&[m.name.str(), "", &ty, &w])).col(0x555555), PortKey::Other);
        add_members(d, scope.unwrap_or(u), t, k, m.dtype.str(), depth + 1);
    }
}

fn interface_rows(d: &Design, u: &Unit, t: &mut Tree<PortKey>) {
    let env = d.default_env(u);
    let row = |p: &Port| {
        let w = width_text(d.port_width(u, p, &env));
        Row::new(cells(&[p.name.str(), p.direction.str(), &p.type_text(), &w, "", p.cond.str()]))
    };
    for p in &u.ports {
        t.add(None, row(p).col(dir_colour(p.direction_text())), PortKey::Pin(p.name.to_string()));
    }
    let s = t.add(None, Row::new(cells(&["signals"])), PortKey::Other);
    for p in &u.signals {
        t.add(Some(s), row(p), PortKey::Other);
    }
    if !u.signals.is_empty() {
        t.toggle(t.rows.len() - 1);
    }
    for (name, items) in &u.modports {
        let m = t.add(None, Row::new(cells(&[&format!("modport {name}")])), PortKey::Other);
        for (dir, s) in items {
            t.add(Some(m), Row::new(cells(&[s.str(), dir.str()])).col(dir_colour(dir.str())), PortKey::Other);
        }
    }
}

fn package_rows(d: &Design, u: &Unit, t: &mut Tree<PortKey>) {
    for td in &u.typedefs {
        let (kind, base) = match td.kind {
            TdKind::Struct => ("struct", if td.packed { "packed" } else { "" }),
            TdKind::Union => ("union", if td.packed { "packed" } else { "" }),
            TdKind::Enum => ("enum", td.base.str()),
            TdKind::Alias => ("alias", td.base.str()),
        };
        let w = d.width_of_typedef(td).map_or(String::new(), |w| w.to_string());
        let n = t.add(None, Row::new(cells(&[td.name.str(), kind, base, &w])), PortKey::Other);
        if td.kind != TdKind::Alias {
            add_members(d, u, t, n, td.name.str(), 0);
        }
    }
}

fn param_rows(d: &Design, u: &Unit, over: &[(Sym, Sym)], parent: Option<&Env>) -> Vec<Row> {
    let env = d.param_env(u, over, parent);
    let mut plain = u.params.iter().filter(|p| !p.local);
    let set: Vec<(Sym, Sym)> = over
        .iter()
        .filter_map(|&(n, v)| if n.is_none() { plain.next().map(|p| (p.name, v)) } else { Some((n, v)) })
        .collect();
    u.params
        .iter()
        .map(|p| {
            let o = set.iter().find(|s| s.0 == p.name && !p.local).map(|s| s.1);
            let kind = match (p.is_type, p.local) {
                (true, _) => "type",
                (_, true) => "localparam",
                _ => "parameter",
            };
            let v = env.look(p.name.str()).map_or(String::new(), |v| v.to_string());
            let v = if v.is_empty() && p.is_type { String::new() } else { v };
            let r = Row::new(cells(&[p.name.str(), kind, p.dtype.str(), o.unwrap_or(p.value).str(), &v]));
            tint(r, if p.local { Some(GREY) } else { o.map(|_| 0xb45309) })
        })
        .collect()
}

fn instance_rows(d: &Design, u: &Unit) -> Tree<Option<usize>> {
    const LIMIT: usize = 20_000;
    let mut t = Tree::default();
    for (k, i) in u.instances.iter().enumerate().take(LIMIT) {
        let kind = d.inst_kind(i);
        let c = vec![format!("{}{}", i.name, i.array), i.type_name.to_string(), kind.into(), place(i.file, i.line)];
        let n = t.add(None, tint(Row::new(c), kind_colour(kind)), Some(k));
        for (j, (p, e)) in u.conns(i).iter().enumerate().take(200) {
            let p = if p.is_empty() { format!(".#{j}") } else { format!(".{p}") };
            let e = if e.is_empty() { "(open)" } else { e.str() };
            t.add(Some(n), Row::new(cells(&[&p, e])).col(0x555555), None);
        }
    }
    if u.instances.len() > LIMIT {
        t.add(None, Row::new(vec![format!("... {} more", u.instances.len() - LIMIT)]), None);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::split_args;

    #[test]
    fn typed_arguments() {
        assert_eq!(split_args(r#" -f "my dir/a.f"  +define+X "#), ["-f", "my dir/a.f", "+define+X"]);
        assert!(split_args("  ").is_empty());
    }
}
