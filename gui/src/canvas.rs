//! The schematic view: drawing, zoom, panning, picking.

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::app::App;
use crate::rgb;
use crate::scene::{cloud, At, Highlight, Scene, Shape, P, PARENT, What};

const MIN_ZOOM: f32 = 0.03;
const MAX_ZOOM: f32 = 6.0;

pub struct View {
    pub zoom: f32,
    /// where model point (0, 0) is, from the corner of the canvas
    pub pan: Vec2,
    pub fit: Option<f32>,
    pub size: Vec2,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: 1.0, pan: Vec2::ZERO, fit: None, size: vec2(800.0, 600.0) }
    }
}

impl View {
    pub fn zoom_by(&mut self, f: f32, at: Option<Vec2>) {
        let at = at.unwrap_or(self.size / 2.0);
        let z = (self.zoom * f).clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = at + (self.pan - at) * (z / self.zoom);
        self.zoom = z;
    }
    fn fit_to(&mut self, s: &Scene, max: f32) {
        let (w, h) = (s.max.0 - s.min.0, s.max.1 - s.min.1);
        self.zoom = ((self.size.x - 20.0) / w).min((self.size.y - 20.0) / h).clamp(MIN_ZOOM, max);
        self.pan = vec2(self.size.x - (s.min.0 + s.max.0) * self.zoom, self.size.y - (s.min.1 + s.max.1) * self.zoom)
            / 2.0;
    }
}

fn paint(p: &egui::Painter, clip: Rect, org: Pos2, z: f32, shapes: &[Shape]) {
    let at = |q: P| org + vec2(q.0, q.1) * z;
    let seen = |a: P, b: P| Rect::from_two_pos(at(a), at(b)).expand(4.0).intersects(clip);
    let line = |w: f32, c: u32| Stroke::new((w * z).max(1.0), rgb(c));
    for s in shapes {
        match s {
            Shape::Line { pts, col, w } => {
                let st = line(*w, *col);
                for q in pts.windows(2).filter(|q| seen(q[0], q[1])) {
                    p.line_segment([at(q[0]), at(q[1])], st);
                }
            }
            Shape::Rect { min, max, fill, col, w, dash, round } => {
                if !seen(*min, *max) {
                    continue;
                }
                let r = Rect::from_min_max(at(*min), at(*max));
                let radius = CornerRadius::same((round * z).min(255.0) as u8);
                if let Some(f) = fill {
                    p.rect_filled(r, radius, rgb(*f));
                }
                if *dash && z > 0.15 {
                    let c = round * z * 0.3;
                    let (a, b) = (r.min, r.max);
                    let ring = [
                        pos2(a.x + c, a.y), pos2(b.x - c, a.y), pos2(b.x, a.y + c), pos2(b.x, b.y - c),
                        pos2(b.x - c, b.y), pos2(a.x + c, b.y), pos2(a.x, b.y - c), pos2(a.x, a.y + c),
                        pos2(a.x + c, a.y),
                    ];
                    p.extend(egui::Shape::dashed_line(&ring, line(*w, *col), 5.0 * z.max(0.6), 3.0 * z.max(0.6)));
                } else {
                    p.rect_stroke(r, radius, line(*w, *col), egui::StrokeKind::Middle);
                }
            }
            Shape::Cloud { min, max, fill, col, w } => {
                if !seen(*min, *max) {
                    continue;
                }
                let mut pts: Vec<Pos2> = cloud(*min, *max).into_iter().map(at).collect();
                // the scallops are convex one by one, the outline as a whole is not
                let n = pts.len() / 8;
                for (k, arc) in pts.chunks(8).enumerate() {
                    let mut a = arc.to_vec();
                    let next = pts[((k + 1) * 8) % pts.len()];
                    a.push(if k + 1 == n / 2 { pos2(at(*max).x, a[0].y) } else if k + 1 == n { pos2(at(*min).x, a[0].y) } else { next });
                    p.add(egui::Shape::convex_polygon(a, rgb(*fill), Stroke::NONE));
                }
                let body = Rect::from_min_max(pos2(at(*min).x, pts[0].y), pos2(at(*max).x, pts[pts.len() / 2].y));
                p.rect_filled(body, 0.0, rgb(*fill));
                pts.insert(pts.len() / 2, pos2(at(*max).x, pts[0].y));
                pts.push(pos2(at(*min).x, body.bottom()));
                p.add(egui::Shape::closed_line(pts, line(*w, *col)));
            }
            Shape::Dot { c, r, col } if seen(*c, *c) => {
                p.circle_filled(at(*c), r * z, rgb(*col));
            }
            Shape::Ring { c, r, col, w } if seen(*c, *c) => {
                p.circle_stroke(at(*c), r * z, line(*w, *col));
            }
            Shape::Text { at: q, a, size, bold, text, col } => {
                // half-unit steps, so zooming doesn't fill the font cache
                let px = (size * z * 2.0).round() / 2.0;
                if px < 4.5 {
                    continue;
                }
                let len = text.chars().count() as f32 * size * 0.65;
                if !seen((q.0 - len, q.1 - size * 1.5), (q.0 + len, q.1 + size * 1.5)) {
                    continue;
                }
                let al = match a {
                    At::TopLeft => Align2::LEFT_TOP,
                    At::TopMid => Align2::CENTER_TOP,
                    At::Left => Align2::LEFT_CENTER,
                    At::Right => Align2::RIGHT_CENTER,
                    At::BottomLeft => Align2::LEFT_BOTTOM,
                    At::BottomRight => Align2::RIGHT_BOTTOM,
                };
                let f = FontId::monospace(px);
                p.text(at(*q), al, text, f.clone(), rgb(*col));
                if *bold && px >= 9.0 {
                    p.text(at(*q) + vec2(0.6, 0.0), al, text, f, rgb(*col));
                }
            }
            _ => {}
        }
    }
}

/// Things that can only happen once the scene is no longer being looked at.
enum Do {
    Into(usize),
    Focus(usize, Option<String>),
    FocusUnit,
    Pick(Option<usize>),
    Up,
    Source(usize, bool),
    AsTop(usize),
    Generate(Option<usize>),
}

impl App {
    pub fn canvas(&mut self, ui: &mut Ui) {
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        self.view.size = rect.size();
        let Some(scene) = &self.scene else {
            let t = if self.busy() { "Reading the design..." } else { "Open files, a filelist or a folder: File menu" };
            painter.text(rect.center(), Align2::CENTER_CENTER, t, FontId::proportional(18.0), rgb(0x64748b));
            return;
        };
        if let Some(max) = self.view.fit.take() {
            self.view.fit_to(scene, max);
        }
        if resp.dragged() {
            self.view.pan += resp.drag_delta();
        }
        let pointer = resp.hover_pos();
        if let Some(m) = pointer {
            let (scroll, shift, pinch) = ui.input(|i| (i.smooth_scroll_delta(), i.modifiers.shift, i.zoom_delta()));
            if shift || scroll.x != 0.0 {
                self.view.pan.x += scroll.x + if shift { scroll.y } else { 0.0 };
            } else if scroll.y != 0.0 {
                self.view.zoom_by((scroll.y * 0.004).exp(), Some(m - rect.min));
            }
            if pinch != 1.0 {
                self.view.zoom_by(pinch, Some(m - rect.min));
            }
        }
        let (z, org) = (self.view.zoom, rect.min + self.view.pan);
        paint(&painter, rect, org, z, &scene.shapes);
        if let Some(h) = &self.highlight {
            paint(&painter, rect, org, z, &h.shapes);
        }

        let model = |p: Pos2| -> P { ((p.x - org.x) / z, (p.y - org.y) / z) };
        let mut todo = None;
        let hit = pointer.map(model).map(|p| (scene.pin_at(p, self.cw, 5.0 / z), scene.box_at(p)));
        if let Some((pin, bx)) = hit {
            if pin.is_some() || bx.is_some() {
                ui.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if let (false, Some(t)) = (resp.dragged(), self.tip(scene, pin, bx)) {
                resp.clone().on_hover_text_at_pointer(egui::RichText::new(t).monospace());
            }
            if resp.double_clicked() {
                todo = bx.map(Do::Into);
            } else if resp.clicked() {
                todo = Some(match (pin, bx) {
                    (Some(p), _) => Do::Pick(Some(p)),
                    (_, Some(b)) => Do::Focus(b, None),
                    _ => Do::FocusUnit,
                });
            }
            if resp.secondary_clicked() {
                self.menu_box = bx;
            }
        }
        resp.context_menu(|ui| {
            let d = &self.design;
            match self.menu_box.and_then(|b| scene.boxes.get(b).map(|x| (b, x))) {
                Some((k, b)) => {
                    let known = d.as_ref().is_some_and(|d| d.module(b.type_name).is_some());
                    if known && ui.button(format!("Go into {}", b.type_name)).clicked() {
                        todo = Some(Do::Into(k));
                    }
                    if ui.button("Show where it is used").clicked() {
                        todo = Some(Do::Source(k, false));
                    }
                    if known {
                        if ui.button("Show module source").clicked() {
                            todo = Some(Do::Source(k, true));
                        }
                        if ui.button(format!("Open {} as top", b.type_name)).clicked() {
                            todo = Some(Do::AsTop(k));
                        }
                        if ui.button(format!("Generate for {}...", b.type_name)).clicked() {
                            todo = Some(Do::Generate(Some(k)));
                        }
                    }
                }
                None => {
                    if ui.button("Up one level").clicked() {
                        todo = Some(Do::Up);
                    }
                    if ui.button("Fit").clicked() {
                        self.view.fit = Some(1.6);
                    }
                    if ui.button("Generate for this module...").clicked() {
                        todo = Some(Do::Generate(None));
                    }
                }
            }
        });
        if let Some(t) = todo {
            self.act(t);
        }
    }

    fn act(&mut self, t: Do) {
        let type_of = |a: &App, k: usize| a.scene.as_ref().map(|s| s.boxes[k].type_name.to_string()).unwrap_or_default();
        match t {
            Do::Into(k) => self.descend(k),
            Do::Focus(k, port) => {
                self.set_highlight(None);
                self.focus_box(k, port);
            }
            Do::FocusUnit => {
                self.set_highlight(None);
                self.focus_current();
            }
            Do::Pick(p) => self.pick_pin(p),
            Do::Up => self.go_up(),
            Do::Source(k, module) => {
                let Some((f, l)) = self.box_place(k, module) else { return };
                self.source.open(f, l);
                self.right = 4;
            }
            Do::AsTop(k) => {
                let n = type_of(self, k);
                self.show_path(vec![(n.clone(), n)], true);
            }
            Do::Generate(k) => {
                match k {
                    Some(k) => {
                        let n = type_of(self, k);
                        self.focus_unit(&n);
                    }
                    None => self.focus_current(),
                }
                self.right = 3;
            }
        }
    }

    /// Highlight the net on a pin, and select the pin's box.
    pub fn pick_pin(&mut self, pin: Option<usize>) {
        let Some((owner, name)) =
            pin.and_then(|p| self.scene.as_ref().map(|s| (s.pins[p].owner, s.pins[p].pin.name.clone())))
        else {
            return;
        };
        if owner != PARENT {
            self.focus_box(owner, Some(name));
        } else {
            self.focus_current();
        }
        self.set_highlight(pin);
    }

    pub fn set_highlight(&mut self, pin: Option<usize>) {
        self.highlight = None;
        let (Some(p), Some(s)) = (pin, &self.scene) else { return };
        match s.highlight(p) {
            None => self.status = format!("{} is not connected", s.pins[p].pin.name),
            Some(h) => {
                let names: Vec<&str> = h.names.iter().map(|s| s.as_str()).collect();
                self.status = format!("net {}: {} connection(s)", names.join(", "), h.count);
                self.highlight = Some(h);
            }
        }
    }

    /// After the scene was laid out again, find the highlighted pin in it.
    pub fn keep_highlight(&mut self, old: Option<Highlight>) {
        let (Some(h), Some(s)) = (old, &self.scene) else { return };
        let (owner, name, left) = h.key;
        self.set_highlight(s.find_pin(owner, &name, Some(left)));
    }

    fn tip(&self, s: &Scene, pin: Option<usize>, bx: Option<usize>) -> Option<String> {
        if let Some(q) = pin.map(|p| &s.pins[p]) {
            let p = &q.pin;
            let mut t = format!("{}  {} {}", p.name, p.direction, p.type_text);
            let w = p.width_label();
            if !w.is_empty() {
                t += &if w.starts_with('[') { format!("  {w}") } else { format!("  [{w} bits]") };
            }
            if q.clock {
                t += "  (clock)";
            }
            if q.owner != PARENT {
                t += &format!("\nconnected to: {}", p.expr.filter(|e| !e.is_empty()).unwrap_or("(open)"));
            }
            if !p.cond.is_empty() {
                t += &format!("\nunder `{}", p.cond);
            }
            return Some(t);
        }
        let (What::Logic(v), Some(u)) = (&s.boxes[bx?].what, self.current()) else { return None };
        let mut l: Vec<&str> = v.iter().take(6).map(|&k| u.logic[k].text.str()).collect();
        let more = format!("... {} more", v.len().saturating_sub(6));
        if v.len() > 6 {
            l.push(&more);
        }
        Some(l.join("\n"))
    }
}
