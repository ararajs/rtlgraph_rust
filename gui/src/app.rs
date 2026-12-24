//! State of the window: the design, where we are in it, and what is selected.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, FontId, Key, Modifiers, Ui};

use rtlgraph_core::design::Design;
use rtlgraph_core::filelist::{args_of, parse_args};
use rtlgraph_core::generate::GENERATORS;
use rtlgraph_core::json::Json;
use rtlgraph_core::model::Unit;
use rtlgraph_core::pathutil::{cwd, is_dir};
use rtlgraph_core::sym::Sym;

use crate::canvas::View;
use crate::code::Source;
use crate::rgb;
use crate::scene::{Highlight, Options, Scene, What};
use crate::script::Script;
use crate::table::{Row, Tree};

/// Label and module name, from the top down.
pub type Path = Vec<(String, String)>;
type Forced = HashMap<String, Option<String>>;

/// What the command line asked for.
#[derive(Default)]
pub struct Start {
    args: Vec<String>,
    top: Option<String>,
    session: Option<String>,
    forced: Forced,
    script: Option<String>,
}

impl Start {
    pub fn from_args(argv: impl Iterator<Item = String>) -> Start {
        let mut s = Start::default();
        let mut it = argv;
        while let Some(a) = it.next() {
            let (name, given) = match a.split_once('=') {
                Some((n, v)) if a.starts_with("--") => (n.to_string(), Some(v.to_string())),
                _ => (a.clone(), None),
            };
            let mut value = || given.clone().or_else(|| it.next());
            match name.as_str() {
                "--top" => s.top = value(),
                "--session" => s.session = value(),
                "--script" => s.script = value(),
                "--force" => {
                    if let Some(v) = value() {
                        let (k, x) = v.split_once('=').unwrap_or((&v, ""));
                        s.forced.insert(k.into(), Some(x.into()));
                    }
                }
                "--undef" => {
                    if let Some(k) = value() {
                        s.forced.insert(k, None);
                    }
                }
                "--skip" => {
                    if let Some(v) = value() {
                        s.args.extend(["--skip".into(), v]);
                    }
                }
                "--warnings" | "--no-cache" | "--clear-cache" => {}
                _ => s.args.push(a),
            }
        }
        s
    }
}

struct Loading {
    done: Receiver<Design>,
    progress: Arc<Mutex<(usize, usize, String)>>,
}

/// Which module of the hierarchy a tree row stands for.
pub struct HierKey {
    pub path: Path,
}

/// What a double click on a row of the Ports tab can highlight.
pub enum PortKey {
    Pin(String),
    Other,
}

#[derive(Clone, PartialEq)]
pub enum Focus {
    None,
    Unit(String),
    Box(usize),
}

pub enum Dialog {
    Open(String),
    Skip { path: String, text: String },
    Macro { name: String, value: String },
    Help,
}

pub struct App {
    pub design: Option<Design>,
    loading: Option<Loading>,
    pub args: Vec<String>,
    pub forced: Forced,
    want_top: Option<String>,
    pub path: Path,
    history: Vec<Path>,
    pub status: String,
    pub cw: f32,

    pub options: Options,
    pub view: View,
    pub scene: Option<Scene>,
    pub highlight: Option<Highlight>,
    pub menu_box: Option<usize>,

    pub focus: Focus,
    pub left: usize,
    pub right: usize,
    pub hier: Tree<HierKey>,
    pub hier_sel: Option<usize>,
    pub filter: String,
    pub focus_filter: bool,
    /// names shown in the Modules tab
    pub mods: Vec<(&'static str, Row)>,
    pub mods_sel: Option<usize>,
    pub def_filter: String,
    pub def_sel: Option<String>,
    pub def_value: String,
    pub guards: bool,
    pub auto_apply: bool,
    pub files: Vec<(&'static str, Row)>,

    pub info: String,
    pub ports: Tree<PortKey>,
    pub ports_sel: Option<usize>,
    pub ports_to: Option<usize>,
    pub params: Vec<Row>,
    /// module whose instances are listed, and the rows (instance number)
    pub inst_unit: String,
    pub insts: Tree<Option<usize>>,
    pub insts_sel: Option<usize>,
    pub gen_unit: Option<String>,
    pub gen_prefix: String,
    pub gen_on: Vec<bool>,
    pub gen_files: Vec<(String, String)>,
    pub gen_pick: usize,
    pub source: Source,
    pub dialog: Option<Dialog>,
    pub script: Option<Script>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Start) -> App {
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Light);
        ctx.all_styles_mut(|s| {
            s.visuals.selection.bg_fill = rgb(0xbfdbfe);
            s.visuals.selection.stroke.color = Color32::BLACK;
            s.visuals.override_text_color = Some(rgb(0x1f2937));
            s.spacing.button_padding = egui::vec2(8.0, 3.0);
        });
        let mut a = App {
            design: None, loading: None, args: start.args, forced: start.forced, want_top: start.top,
            path: vec![], history: vec![], status: "Ready".into(), cw: 7.2,
            options: Options { labels: true, wires: false, logic: true, group: true },
            view: View::default(), scene: None, highlight: None, menu_box: None,
            focus: Focus::None, left: 0, right: 0, hier: Tree::default(), hier_sel: None, filter: String::new(),
            focus_filter: false, mods: vec![], mods_sel: None, def_filter: String::new(), def_sel: None,
            def_value: String::new(), guards: false, auto_apply: true, files: vec![],
            info: String::new(), ports: Tree::default(), ports_sel: None, ports_to: None, params: vec![],
            inst_unit: String::new(), insts: Tree::default(), insts_sel: None, gen_unit: None,
            gen_prefix: String::new(), gen_on: GENERATORS.iter().map(|g| g.0 != "tikz").collect(),
            gen_files: vec![], gen_pick: 0, source: Source::default(), dialog: None,
            script: start.script.as_deref().map(Script::new),
        };
        if let Some(p) = start.session {
            a.load_session(&p, ctx);
        } else if !a.args.is_empty() {
            a.reload(ctx);
        }
        a
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }

    pub fn load(&mut self, args: Vec<String>, ctx: &egui::Context) {
        self.args = args;
        self.path.clear();
        self.history.clear();
        self.want_top = None;
        self.reload(ctx);
    }

    /// Read everything again in the background; the current design stays on screen.
    pub fn reload(&mut self, ctx: &egui::Context) {
        if self.args.is_empty() {
            return;
        }
        let (tx, done) = channel();
        let progress = Arc::new(Mutex::new((0, 0, String::new())));
        let (args, forced, show, ctx) = (self.args.clone(), self.forced.clone(), progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut d = Design::new(parse_args(&args_of(&args)));
            d.forced = forced;
            let d = d.build(Some(&|i, n, p| {
                if let Ok(mut g) = show.lock() {
                    *g = (i, n, p.to_string());
                }
                ctx.request_repaint();
            }));
            // the window may have been closed, or another reload started
            let _ = tx.send(d);
            ctx.request_repaint();
        });
        self.loading = Some(Loading { done, progress });
    }

    fn poll(&mut self) {
        let Some(l) = &self.loading else { return };
        match l.done.try_recv() {
            Ok(d) => {
                self.loading = None;
                self.built(d);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.loading = None;
                self.status = "Reading the design failed; please report this".into();
            }
            Err(_) => {}
        }
    }

    fn built(&mut self, d: Design) {
        let s = &d.stats;
        let undef = if s.undefined > 0 { format!(", {} undefined modules", s.undefined) } else { String::new() };
        self.status = format!(
            "{} files, {} modules/interfaces, {} packages, {} warnings{undef} in {:.2}s",
            s.files, s.units, s.packages, d.warnings.len(), s.seconds
        );
        let keep = !self.path.is_empty() && self.path.iter().all(|p| d.module_named(&p.1).is_some());
        let top = self
            .want_top
            .take()
            .filter(|t| d.module_named(t).is_some())
            .or_else(|| d.tops().first().map(|t| t.0.name.to_string()))
            .or_else(|| d.units().map(|u| u.name.to_string()).min());
        self.design = Some(d);
        self.source.clear();
        self.gen_files.clear();
        self.fill_left();
        if keep {
            self.relayout();
            self.refocus();
            return;
        }
        self.scene = None;
        self.highlight = None;
        match top {
            Some(t) => self.show_path(vec![(t.clone(), t)], false),
            None => self.path.clear(),
        }
    }

    // -- navigation ----------------------------------------------------------------
    pub fn current(&self) -> Option<&Unit> {
        self.design.as_ref()?.module_named(&self.path.last()?.1)
    }

    pub fn relayout(&mut self) {
        let old = self.highlight.take();
        self.scene = match (self.current(), &self.design) {
            (Some(u), Some(d)) => Some(Scene::build(d, u, self.options, self.cw)),
            _ => None,
        };
        self.menu_box = None;
        self.keep_highlight(old);
    }

    pub fn show_path(&mut self, path: Path, remember: bool) {
        let Some(name) = path.last().map(|p| p.1.clone()) else { return };
        if self.design.as_ref().is_none_or(|d| d.module_named(&name).is_none()) {
            self.status = format!("{name} has no definition to go into");
            return;
        }
        if remember && !self.path.is_empty() && self.path != path {
            self.history.push(self.path.clone());
            self.status = String::new();
        }
        self.path = path;
        self.highlight = None;
        self.relayout();
        self.view.fit = Some(1.3);
        self.focus_current();
    }

    pub fn go_up(&mut self) {
        if self.path.len() > 1 {
            self.show_path(self.path[..self.path.len() - 1].to_vec(), true);
        } else if let (Some(u), Some(d)) = (self.current(), &self.design) {
            // a module that uses the current one, if any
            if let Some(p) = d.parents(u.name).first().map(|p| p.to_string()) {
                self.show_path(vec![(p.clone(), p)], true);
            }
        }
    }

    pub fn go_back(&mut self) {
        if let Some(p) = self.history.pop() {
            self.show_path(p, false);
        }
    }

    pub fn descend(&mut self, k: usize) {
        let Some(b) = self.scene.as_ref().and_then(|s| s.boxes.get(k)) else { return };
        let label = match &b.what {
            What::Logic(_) => return self.focus_box(k, None),
            What::Group(v) => format!("{}\u{d7}{}", b.type_name, v.len()),
            What::Inst(_) => b.name.to_string(),
        };
        let mut p = self.path.clone();
        p.push((label, b.type_name.to_string()));
        self.show_path(p, true);
    }

    /// File and line of a box: where it is used, or its module.
    pub fn box_place(&self, k: usize, module: bool) -> Option<(&'static str, usize)> {
        let (s, u, d) = (self.scene.as_ref()?, self.current()?, self.design.as_ref()?);
        let b = s.boxes.get(k)?;
        if module {
            let m = d.module(b.type_name)?;
            return Some((m.file.str(), m.line as usize));
        }
        let at = |f: Sym, l: u32| Some((f.str(), l as usize));
        match &b.what {
            What::Inst(i) => at(u.instances[*i].file, u.instances[*i].line),
            What::Group(v) => at(u.instances[v[0]].file, u.instances[v[0]].line),
            What::Logic(v) => at(u.logic[v[0]].file, u.logic[v[0]].line),
        }
    }

    // -- sessions --------------------------------------------------------------------
    pub fn save_session(&mut self, file: &str) {
        let s = |x: &str| Json::Str(x.into());
        let j = Json::Map(vec![
            ("cwd".into(), s(&cwd())),
            ("args".into(), Json::List(self.args.iter().map(|a| s(a)).collect())),
            (
                "forced".into(),
                Json::Map(self.forced.iter().map(|(k, v)| (k.clone(), v.as_ref().map_or(Json::Null, |v| s(v)))).collect()),
            ),
            ("path".into(), Json::List(self.path.iter().map(|p| Json::List(vec![s(&p.0), s(&p.1)])).collect())),
        ]);
        self.save(file, &(j.write() + "\n"));
    }

    pub fn load_session(&mut self, file: &str, ctx: &egui::Context) {
        let Some(j) = std::fs::read_to_string(file).ok().and_then(|t| Json::parse(&t)) else {
            self.status = format!("Cannot read session {file}");
            return;
        };
        if let Some(d) = j.get("cwd").and_then(|c| c.as_str()).filter(|d| is_dir(d)) {
            let _ = std::env::set_current_dir(d);
        }
        let list = |v: Option<&Json>| match v {
            Some(Json::List(l)) => l.clone(),
            _ => vec![],
        };
        let args: Vec<String> = list(j.get("args")).iter().filter_map(|a| a.as_str()).map(String::from).collect();
        if let Some(Json::Map(m)) = j.get("forced") {
            self.forced = m.iter().map(|(k, v)| (k.clone(), v.as_str().map(String::from))).collect();
        }
        self.load(args, ctx);
        self.path = list(j.get("path"))
            .into_iter()
            .filter_map(|p| match p {
                Json::List(v) => Some((v.first()?.as_str()?.to_string(), v.get(1)?.as_str()?.to_string())),
                _ => None,
            })
            .collect();
    }

    pub fn save(&mut self, file: &str, text: &str) {
        self.status = match std::fs::write(file, text) {
            Ok(()) => format!("Saved {file}"),
            Err(e) => format!("Cannot write {file}: {e}"),
        };
    }

    // -- window ------------------------------------------------------------------------
    fn keys(&mut self, ctx: &egui::Context) {
        let ctrl = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if ctrl(Key::O) {
            self.dialog = Some(Dialog::Open(String::new()));
        }
        if ctrl(Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if ctrl(Key::F) {
            self.left = 1;
            self.focus_filter = true;
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) {
            self.reload(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
            self.go_back();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k));
        if hit(Key::Backspace) {
            self.go_up();
        }
        if hit(Key::Plus) || hit(Key::Equals) {
            self.view.zoom_by(1.25, None);
        }
        if hit(Key::Minus) {
            self.view.zoom_by(0.8, None);
        }
        if hit(Key::F) || hit(Key::Num0) {
            self.view.fit = Some(1.6);
        }
        if hit(Key::Num1) {
            self.view.zoom_by(1.0 / self.view.zoom, None);
        }
        if hit(Key::Escape) {
            self.highlight = None;
        }
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.button("Back").on_hover_text("Alt+Left").clicked() {
                self.go_back();
            }
            if ui.button("Up").on_hover_text("Backspace").clicked() {
                self.go_up();
            }
            ui.separator();
            let mut go = None;
            for (i, (label, name)) in self.path.iter().enumerate() {
                if i > 0 {
                    ui.label("\u{203a}");
                }
                let t = if label == name { label.clone() } else { format!("{label} ({name})") };
                if ui.button(t).clicked() {
                    go = Some(i);
                }
            }
            if let Some(i) = go {
                self.show_path(self.path[..=i].to_vec(), true);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let before = self.options;
                ui.checkbox(&mut self.options.labels, "Net labels");
                ui.checkbox(&mut self.options.logic, "Logic");
                ui.checkbox(&mut self.options.wires, "Wires");
                if before != self.options {
                    self.relayout();
                }
                ui.separator();
                if ui.button("100%").on_hover_text("1").clicked() {
                    self.view.zoom_by(1.0 / self.view.zoom, None);
                }
                if ui.button("Fit").on_hover_text("F or 0").clicked() {
                    self.view.fit = Some(1.6);
                }
                if ui.button("+").clicked() {
                    self.view.zoom_by(1.25, None);
                }
                ui.add_sized([44.0, 18.0], egui::Label::new(format!("{:.0}%", self.view.zoom * 100.0)));
                if ui.button("\u{2212}").clicked() {
                    self.view.zoom_by(0.8, None);
                }
            });
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(l) = &self.loading {
                if let Ok(p) = l.progress.lock() {
                    let f = p.0 as f32 / p.1.max(1) as f32;
                    ui.add(egui::ProgressBar::new(f).desired_width(180.0).text(format!("{} / {}", p.0, p.1)));
                    ui.label(rtlgraph_core::pathutil::basename(&p.2));
                }
                return;
            }
            ui.label(&self.status);
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.cw = ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(12.0), '0'));
        self.poll();
        self.keys(&ctx);
        if let Some(mut s) = self.script.take() {
            if s.step(self, &ctx) {
                self.script = Some(s);
            }
            ctx.request_repaint();
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("tools").show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("left").default_size(320.0).show(ui, |ui| self.left_tabs(ui));
        egui::Panel::right("right").default_size(470.0).show(ui, |ui| self.right_tabs(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui));
        self.dialogs(&ctx);
    }
}
