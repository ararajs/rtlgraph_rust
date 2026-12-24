//! Source text: colouring, and a viewer that only lays out the lines on screen.

use eframe::egui::{self, text::LayoutJob, Color32, FontId, TextFormat};

use rtlgraph_core::kw::is_keyword;
use rtlgraph_core::lexer::{scan, Raw};

use crate::rgb;

pub const SIZE: f32 = 13.0;

/// Colour a piece of SystemVerilog; `comment` says whether it starts inside /* */.
pub fn colour(job: &mut LayoutJob, text: &str, size: f32, comment: bool) {
    let mut put = |s: &str, c: Color32| job.append(s, 0.0, TextFormat::simple(FontId::monospace(size), c));
    let green = rgb(0x15803d);
    let mut pos = 0;
    if comment {
        pos = text.find("*/").map_or(text.len(), |e| e + 2);
        put(&text[..pos], green);
    }
    let b = text.as_bytes();
    loop {
        let (k, s, e) = scan(b, pos);
        put(&text[pos..s], Color32::BLACK);
        let w = &text[s..e];
        put(w, match k {
            Raw::End => return,
            Raw::Comment => green,
            Raw::Id if is_keyword(w) => rgb(0x1d4ed8),
            Raw::Dir => rgb(0xb45309),
            Raw::Str => rgb(0xa21caf),
            Raw::Num => rgb(0x0e7490),
            _ => rgb(0x111827),
        });
        pos = e;
    }
}

#[derive(Default)]
pub struct Source {
    pub path: String,
    pub line: usize,
    text: String,
    /// start of every line, and whether it starts inside a block comment
    lines: Vec<(usize, bool)>,
    longest: usize,
    jump: bool,
}

impl Source {
    pub fn open(&mut self, path: &str, line: usize) {
        if path != self.path {
            let Ok(text) = rtlgraph_core::lexer::read_text(path) else { return };
            self.lines = vec![(0, false)];
            let (mut inside, mut at) = (false, 0);
            for l in text.split_inclusive('\n') {
                at += l.len();
                inside = ends_in_comment(l, inside);
                self.lines.push((at, inside));
            }
            self.longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0).min(2000);
            self.text = text;
            self.path = path.into();
        }
        self.line = line;
        self.jump = true;
    }

    pub fn clear(&mut self) {
        *self = Source::default();
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let n = self.lines.len().max(1) - 1;
        let h = ui.fonts_mut(|f| f.row_height(&FontId::monospace(SIZE)));
        let cw = ui.fonts_mut(|f| f.glyph_width(&FontId::monospace(SIZE), '0'));
        let mut a = egui::ScrollArea::both().id_salt("source").auto_shrink([false, false]);
        if std::mem::take(&mut self.jump) {
            let y = self.line as f32 * h - ui.available_height() / 3.0;
            a = a.vertical_scroll_offset(y.max(0.0)).horizontal_scroll_offset(0.0);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        a.show_rows(ui, h, n, |ui, range| {
            ui.set_min_width((self.longest + 10) as f32 * cw);
            for k in range {
                let (st, comment) = self.lines[k];
                let l = self.text[st..self.lines[k + 1].0].trim_end_matches('\n');
                // a line of a machine-written file can be megabytes long
                let l = &l[..l.char_indices().nth(2000).map_or(l.len(), |c| c.0)];
                let mut job = LayoutJob::default();
                let grey = TextFormat::simple(FontId::monospace(SIZE), Color32::from_gray(0xa0));
                job.append(&format!("{:>6}  ", k + 1), 0.0, grey);
                colour(&mut job, l, SIZE, comment);
                job.wrap.max_width = f32::INFINITY;
                if k + 1 == self.line {
                    let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(1e5, h));
                    ui.painter().rect_filled(r, 0.0, rgb(0xfff3c4));
                }
                ui.add(egui::Label::new(job).selectable(true));
            }
        });
    }
}

fn ends_in_comment(l: &str, mut inside: bool) -> bool {
    let b = l.as_bytes();
    let mut i = 0;
    while i + 1 < b.len() {
        match (inside, b[i], b[i + 1]) {
            (true, b'*', b'/') => (inside, i) = (false, i + 1),
            (false, b'/', b'*') => (inside, i) = (true, i + 1),
            (false, b'/', b'/') => return false,
            (false, b'"', _) => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            _ => {}
        }
        i += 1;
    }
    inside
}
