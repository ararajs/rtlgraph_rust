//! A scrolling table / tree that only draws the rows on screen.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};

#[derive(Default, Clone)]
pub struct Row {
    pub cells: Vec<String>,
    pub depth: usize,
    /// Some(is open) for rows that can be opened
    pub open: Option<bool>,
    pub col: Option<Color32>,
    pub bg: Option<Color32>,
}

impl Row {
    pub fn new(cells: Vec<String>) -> Row {
        Row { cells, ..Default::default() }
    }
    pub fn col(mut self, rgb: u32) -> Row {
        self.col = Some(crate::rgb(rgb));
        self
    }
}

#[derive(Default)]
pub struct Event {
    pub clicked: Option<usize>,
    pub double: Option<usize>,
    pub toggled: Option<usize>,
}

const ROW_H: f32 = 20.0;

/// `cols`: heading and first width of each column.  Widths can be dragged.
pub fn show(
    ui: &mut Ui, id: &str, cols: &[(&str, f32)], n: usize, selected: Option<usize>, scroll_to: Option<usize>,
    row: impl Fn(usize) -> Row,
) -> Event {
    let mut ev = Event::default();
    let id = ui.make_persistent_id(id);
    let mut widths: Vec<f32> =
        ui.data_mut(|d| d.get_persisted::<Vec<f32>>(id)).unwrap_or_else(|| cols.iter().map(|c| c.1).collect());
    let font = FontId::proportional(13.0);
    let mut area = egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]);
    if let Some(k) = scroll_to {
        area = area.vertical_scroll_offset((k as f32 * ROW_H - ui.available_height() / 2.0).max(0.0));
    }
    let head = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H + 2.0), Sense::hover()).0;
    ui.spacing_mut().item_spacing.y = 0.0;
    let out = area.show_rows(ui, ROW_H, n, |ui, range| {
        let total: f32 = widths.iter().sum::<f32>().max(ui.available_width());
        for k in range {
            let r = row(k);
            let (rect, resp) = ui.allocate_exact_size(vec2(total, ROW_H), Sense::click());
            let sel = selected == Some(k);
            let bg = if sel {
                Some(ui.visuals().selection.bg_fill)
            } else if resp.hovered() {
                Some(Color32::from_rgb(0xee, 0xf3, 0xfa))
            } else {
                r.bg
            };
            if let Some(bg) = bg {
                ui.painter().rect_filled(rect, 0.0, bg);
            }
            let col = if sel { Color32::BLACK } else { r.col.unwrap_or(ui.visuals().text_color()) };
            let mut x = rect.left();
            let last = r.cells.len().max(1) - 1;
            for (c, text) in r.cells.iter().enumerate() {
                let w = if c == last { rect.right() - x } else { widths.get(c).copied().unwrap_or(100.0) };
                let mut tx = x + 6.0;
                if c == 0 {
                    tx += r.depth as f32 * 14.0;
                    if let Some(open) = r.open {
                        let at = Rect::from_min_size(pos2(tx - 2.0, rect.top()), vec2(14.0, ROW_H));
                        arrow(ui, at, open);
                        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| p.x < at.right() + 2.0) {
                            ev.toggled = Some(k);
                        }
                    }
                    tx += 14.0 * (r.open.is_some() || r.depth > 0) as u8 as f32;
                }
                let cell = Rect::from_min_max(pos2(tx, rect.top()), pos2(x + w - 4.0, rect.bottom()));
                if cell.width() > 4.0 && !text.is_empty() {
                    let g = ui.painter().layout_no_wrap(text.clone(), font.clone(), col);
                    let cut = g.size().x > cell.width();
                    let at = pos2(tx, rect.center().y - g.size().y / 2.0);
                    ui.painter().with_clip_rect(cell.intersect(ui.clip_rect())).galley(at, g, col);
                    if cut && resp.hover_pos().is_some_and(|p| cell.contains(p)) {
                        resp.clone().on_hover_text_at_pointer(text);
                    }
                }
                x += w;
            }
            if ev.toggled != Some(k) {
                if resp.clicked() {
                    ev.clicked = Some(k);
                }
                if resp.double_clicked() {
                    ev.double = Some(k);
                }
            }
        }
    });
    // headings follow the sideways scroll
    let p = ui.painter().with_clip_rect(head);
    p.rect_filled(head, 0.0, Color32::from_gray(0xf0));
    p.hline(head.x_range(), head.bottom(), Stroke::new(1.0, Color32::from_gray(0xcc)));
    let mut x = head.left() - out.state.clamped_offset().x;
    for (c, (name, _)) in cols.iter().enumerate() {
        p.text(pos2(x + 6.0, head.center().y), Align2::LEFT_CENTER, name, font.clone(), Color32::from_gray(0x44));
        x += widths[c];
        if c + 1 < cols.len() && head.x_range().contains(x) {
            p.vline(x, head.y_range().shrink(4.0), Stroke::new(1.0, Color32::from_gray(0xc0)));
            let grip = Rect::from_center_size(pos2(x, head.center().y), vec2(8.0, head.height()));
            let r = ui.interact(grip, id.with(c), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if r.dragged() {
                widths[c] = (widths[c] + r.drag_delta().x).max(24.0);
            }
        }
    }
    ui.data_mut(|d| d.insert_persisted(id, widths));
    ev
}

fn arrow(ui: &Ui, r: Rect, open: bool) {
    let c = r.center();
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.5)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.5, 0.0), c + vec2(-2.0, 4.0)]
    };
    ui.painter().add(egui::Shape::convex_polygon(pts, Color32::from_gray(0x70), Stroke::NONE));
}

/// Rows that contain other rows.
pub struct Tree<K> {
    pub nodes: Vec<Node<K>>,
    /// nodes on show, top to bottom
    pub rows: Vec<usize>,
}

pub struct Node<K> {
    pub row: Row,
    pub key: K,
    kids: Vec<usize>,
    /// children exist but have not been made yet
    lazy: bool,
}

impl<K> Default for Tree<K> {
    fn default() -> Self {
        Tree { nodes: vec![], rows: vec![] }
    }
}

impl<K> Tree<K> {
    /// Add under `parent` (a node number) or at the top.
    pub fn add(&mut self, parent: Option<usize>, mut row: Row, key: K) -> usize {
        let n = self.nodes.len();
        match parent {
            None => self.rows.push(n),
            Some(p) => {
                row.depth = self.nodes[p].row.depth + 1;
                self.nodes[p].row.open.get_or_insert(false);
                self.nodes[p].kids.push(n);
            }
        }
        self.nodes.push(Node { row, key, kids: vec![], lazy: false });
        n
    }
    /// Mark a node as having children that `toggle` must ask for.
    pub fn set_lazy(&mut self, n: usize) {
        self.nodes[n].lazy = true;
        self.nodes[n].row.open = Some(false);
    }
    /// True once: the caller must now add the children, before `toggle`.
    pub fn take_lazy(&mut self, n: usize) -> bool {
        std::mem::take(&mut self.nodes[n].lazy)
    }
    pub fn toggle(&mut self, at: usize) {
        let n = self.rows[at];
        let Some(open) = self.nodes[n].row.open else { return };
        self.nodes[n].row.open = Some(!open);
        if open {
            let d = self.nodes[n].row.depth;
            let end = self.rows[at + 1..].iter().position(|&r| self.nodes[r].row.depth <= d);
            let end = end.map_or(self.rows.len(), |e| at + 1 + e);
            self.rows.drain(at + 1..end);
        } else {
            let mut v = Vec::new();
            self.open_rows(n, &mut v);
            self.rows.splice(at + 1..at + 1, v);
        }
    }
    fn open_rows(&self, n: usize, out: &mut Vec<usize>) {
        for &k in &self.nodes[n].kids {
            out.push(k);
            if self.nodes[k].row.open == Some(true) {
                self.open_rows(k, out);
            }
        }
    }
    pub fn key(&self, at: usize) -> Option<&K> {
        self.rows.get(at).map(|&n| &self.nodes[n].key)
    }
    pub fn show(&self, ui: &mut Ui, id: &str, cols: &[(&str, f32)], sel: Option<usize>, to: Option<usize>) -> Event {
        show(ui, id, cols, self.rows.len(), sel, to, |k| self.nodes[self.rows[k]].row.clone())
    }
}
