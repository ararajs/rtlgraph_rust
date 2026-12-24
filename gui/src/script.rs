//! `--script "command; command; ..."` drives the window, for tests and screenshots:
//!
//!   open MODULE | into INSTANCE | up | back | box INSTANCE | pin INSTANCE.PIN (or PORT)
//!   left N | right N | gen | def NAME [VALUE] | undef NAME | zoom F | fit
//!   on/off labels|wires|logic|group | svg FILE | shot FILE.png | print | quit

use eframe::egui;

use crate::app::App;
use crate::scene::PARENT;

pub struct Script {
    todo: std::vec::IntoIter<String>,
    wait: u32,
}

impl Script {
    pub fn new(s: &str) -> Script {
        let v: Vec<String> = s.split(';').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
        Script { todo: v.into_iter(), wait: 3 }
    }

    /// Run the next command once the last one has settled; false when finished.
    pub fn step(&mut self, a: &mut App, ctx: &egui::Context) -> bool {
        if a.busy() {
            self.wait = 3;
            return true;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return true;
        }
        let Some(line) = self.todo.next() else { return false };
        self.wait = 3;
        let (cmd, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let arg = arg.trim();
        let find = |a: &App, n: &str| a.scene.as_ref()?.boxes.iter().position(|b| b.title == n || b.name.str() == n);
        let mut ok = true;
        match cmd {
            "open" => a.show_path(vec![(arg.into(), arg.into())], true),
            "into" | "box" => match find(a, arg) {
                Some(k) if cmd == "into" => a.descend(k),
                Some(k) => a.focus_box(k, None),
                None => ok = false,
            },
            "pin" => {
                let (owner, name) = match arg.split_once('.') {
                    Some((b, p)) => (find(a, b), p),
                    None => (Some(PARENT), arg),
                };
                let pin = owner.and_then(|o| a.scene.as_ref()?.find_pin(o, name, None));
                ok = pin.is_some();
                a.pick_pin(pin);
            }
            "up" => a.go_up(),
            "back" => a.go_back(),
            "left" => a.left = arg.parse().unwrap_or(0),
            "right" => a.right = arg.parse().unwrap_or(0),
            "gen" => a.generate(),
            "def" => {
                let (n, v) = arg.split_once(' ').unwrap_or((arg, ""));
                a.set_define(n, Some(Some(v.into())), ctx);
            }
            "undef" => a.set_define(arg, Some(None), ctx),
            "zoom" => a.view.zoom_by(arg.parse().unwrap_or(1.0), None),
            "fit" => a.view.fit = Some(1.6),
            "on" | "off" => {
                let on = cmd == "on";
                match arg {
                    "labels" => a.options.labels = on,
                    "wires" => a.options.wires = on,
                    "logic" => a.options.logic = on,
                    "group" => a.options.group = on,
                    _ => ok = false,
                }
                a.relayout();
            }
            "svg" => a.save_svg(arg),
            "print" => println!("{}", a.status),
            "shot" => {
                let file = arg.to_string();
                ctx.request_screenshot(move |img| {
                    let px: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                    if let Err(e) = crate::png::write(&file, img.resolution()[0], img.resolution()[1], &px) {
                        eprintln!("{file}: {e}");
                    }
                });
            }
            "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => ok = false,
        }
        if !ok {
            eprintln!("script: can't do '{line}'");
        }
        true
    }
}
