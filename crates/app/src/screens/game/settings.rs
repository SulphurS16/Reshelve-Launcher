//! Every PC setting the port has, read from and written to the files the game itself uses, on the pages
//! the port's own launcher has. Most games write the files from their own memory, so their settings
//! can't be changed while they run.

use egui::{Rect, Sense, Ui, UiBuilder, vec2};
use launcher_core::catalog::{Kind, Need, Port, Row, Settings};
use launcher_core::engine::Known;
use launcher_core::pc_settings::Here;
use launcher_core::text::tr;
use launcher_core::words::{fill, say};

use super::{keys, own};
use crate::app::{App, Ask, Status};
use crate::widgets::{self, Button, Said, pages, pick, row_of, steps, switch};

const ROW: f32 = 54.0;
const GAP: f32 = 56.0;
/// The page with what the game needs, and the one with its keys.
const GAME: &str = "Game";
const KEYS: &str = "Key Bindings";
/// The page whose settings are in the part with the saves.
const SAVES: &str = "Saves";
/// Stands for a number the player still has to write.
const OWN: &str = "\u{1}";

/// What the player did.
enum Change {
    Set(String, String),
    /// DLSS once more, which couldn't start.
    Try(String, String),
    Ask(Ask),
}

pub fn show(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    let (Some(s), Some(known)) = (&port.settings, app.state.known.get(&port.id).cloned()) else { return };
    app.look_at_pc(&port.id);
    app.devices.look(ui.ctx());
    let all = names(port);
    if !all.iter().any(|(id, _)| *id == app.page) {
        app.page = GAME.to_owned();
    }
    if pages(ui, &mut app.page, &all) {
        app.new_part();
    }
    ui.add_space(16.0);

    let off = *status == Status::Running && !s.live;
    if off {
        super::nothing(ui, &tr("close-game-first"));
        ui.add_space(12.0);
    }
    if app.page == KEYS {
        return keys::show(app, ui, port, &known, off);
    }
    if app.page == GAME {
        ui.scope(|ui| {
            ui.set_width(ui.available_width().min(900.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            own::game(app, ui, port, status, &known);
            own::more_of_the_game(app, ui, port, status, &known);
        });
    }
    let rows = s.pages.iter().find(|p| p.name == app.page).map(|p| p.rows.clone()).unwrap_or_default();
    list(app, ui, port, &known, &rows, off);
    if app.page == GAME {
        ui.scope(|ui| {
            ui.set_width(ui.available_width().min(900.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            own::shaders(app, ui, port, status, &known);
            own::cache(app, ui, port, status, &known);
            own::trophy_key(app, ui, port, &known);
            own::automatic(app, ui, port);
            own::shortcuts(app, ui, port, &known);
            own::steam(app, ui, port, &known);
        });
    }
    ui.add_space(24.0);
    ui.add_enabled_ui(*status != Status::Running, |ui| {
        if Button::new(&tr("reset-settings"), widgets::Kind::Plain).show(ui).clicked() {
            app.ask = Some(Ask::Reset { id: port.id.clone() });
        }
    });
}

/// The names of a port's pages, each by the one it is known by and as the player reads it.
pub fn names(port: &Port) -> Vec<(String, String)> {
    let mut all = vec![(GAME.to_owned(), say(GAME))];
    for page in port.settings.iter().flat_map(|s| &s.pages).filter(|p| ![GAME, SAVES].contains(&p.name.as_str())) {
        all.push((page.name.clone(), say(&page.name)));
        if page.name == "Controls" && port.keys.is_some() {
            all.push((KEYS.to_owned(), tr("key-bindings")));
        }
    }
    all
}

/// The settings of the page with the saves, for their part.
pub fn saves(app: &mut App, ui: &mut Ui, port: &Port, known: &Known, off: bool) {
    app.look_at_pc(&port.id);
    let rows = port.settings.iter().flat_map(|s| &s.pages).find(|p| p.name == SAVES).map(|p| p.rows.clone()).unwrap_or_default();
    list(app, ui, port, known, &rows, off);
}

/// Settings below each other, in two columns where there are many and the window is wide.
fn list(app: &mut App, ui: &mut Ui, port: &Port, known: &Known, rows: &[Row], off: bool) {
    let Some(s) = &port.settings else { return };
    let mut new: Vec<Change> = Vec::new();
    {
        // What leads to the player's own big folders isn't there in a test folder.
        let test = app.places.test_root.is_some();
        let files = |f: &[String]| f.iter().any(|f| known.files.contains(f));
        let here = |r: &Row| {
            let missing = known.missing.get(r.id()).cloned().unwrap_or_default();
            move |_: &launcher_core::catalog::There, v: &str| Some(!missing.iter().any(|m| m == v))
        };
        let look = |r: &Row, what: &mut dyn FnMut(&Here)| {
            let there = here(r);
            what(&Here { values: &known.settings, pc: &known.pc, monitors: &app.devices.monitors, sounds: &app.devices.sounds, files: &files, there: &there });
        };
        let seen: Vec<&Row> = rows
            .iter()
            .filter(|r| {
                let mut shows = false;
                look(r, &mut |h| shows = h.shows(s, r));
                shows && !(r.outside && test)
            })
            .collect();
        let width = ui.available_width();
        let across = if width >= 1060.0 && seen.len() > 4 { 2 } else { 1 };
        let wide = if across == 2 { (width - GAP) / 2.0 } else { width.min(900.0) };
        let each = seen.len().div_ceil(across);
        let (all, _) = ui.allocate_exact_size(vec2(width, each as f32 * ROW), Sense::hover());
        for (column, part) in seen.chunks(each.max(1)).enumerate() {
            let at = Rect::from_min_size(all.min + vec2(column as f32 * (wide + GAP), 0.0), vec2(wide, all.height()));
            ui.new_child(UiBuilder::new().max_rect(at).id_salt(("settings", column))).scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if off {
                    ui.disable();
                }
                for r in part {
                    look(r, &mut |h| {
                        let (name, idle) = (say(&r.label), h.idle(s, r));
                        let hint = r.hint.as_ref().map(|t| say(t)).unwrap_or_default();
                        let failed = dlss_failed(r, h, known).then(|| tr("dlss-failed"));
                        let said = Said { name: &name, below: idle.as_ref().or(failed.as_ref()).map_or("", String::as_str), hint: &hint, idle: idle.is_some() };
                        row_of(ui, said, ROW, |ui| new.extend(control(ui, port, s, r, h, known, &name, (wide * 0.46).clamp(180.0, 270.0))));
                    });
                }
            });
        }
    }
    for c in new {
        match c {
            Change::Set(row, value) => app.engine.set(&port.id, &row, &value),
            Change::Try(row, value) => app.engine.try_dlss(&port.id, &row, &value),
            Change::Ask(a) => {
                app.typed.clear();
                app.ask = Some(a);
            }
        }
    }
}

/// A row's own control. Gives what the player did with it.
#[expect(clippy::too_many_arguments)]
fn control(ui: &mut Ui, port: &Port, s: &Settings, r: &Row, here: &Here, known: &Known, name: &str, width: f32) -> Option<Change> {
    let now = here.values.get(r.id()).cloned().unwrap_or_else(|| r.default.clone());
    if r.kind == Kind::Switch {
        let (off, on) = r.off_and_on();
        let mut is = now == on;
        return switch(ui, &mut is, name).changed().then(|| Change::Set(r.id().to_owned(), if is { on } else { off }.to_owned()));
    }
    let mut all = here.offers(s, r);
    if let Some(o) = &r.own {
        if let Some(c) = &o.choice {
            // One of the choices stands for the player's own number. It says which one that is.
            all.retain(|(v, _)| v != c || now == *c);
            if let Some((_, n)) = all.iter_mut().find(|(v, _)| v == c) {
                let number = o.key.as_ref().and_then(|k| here.values.get(k)).unwrap_or(&o.default);
                *n = fill("{} (Custom)", &[number]);
            }
        }
        all.push((OWN.to_owned(), tr("custom")));
    }
    if let Some(at) = all.iter().position(|(v, _)| *v == now).filter(|_| matches!(r.kind, Kind::Number | Kind::Choice) && line_up(&all)) {
        let names: Vec<String> = all.iter().map(|(_, n)| n.clone()).collect();
        return steps(ui, at, &names, name, width).map(|n| Change::Set(r.id().to_owned(), all[n].0.clone()));
    }
    let mut value = now;
    // DLSS that couldn't start is tried again by choosing it, though it is chosen already.
    let dlss = |v: &str| r.needs.get(v) == Some(&Need::Dlss) && port.dlss.is_some();
    let failed = dlss_failed(r, here, known);
    if !pick(ui, &mut value, &all, name, width, &|v| failed && dlss(v)) {
        return None;
    }
    let id = port.id.clone();
    let row = r.id().to_owned();
    Some(if value == OWN {
        Change::Ask(Ask::Number { id, row })
    } else if dlss(&value) && !known.dlss {
        Change::Ask(Ask::Dlss { id, row, value })
    } else if dlss(&value) && failed {
        Change::Try(row, value)
    } else {
        Change::Set(row, value)
    })
}

/// Whether this is the setting with DLSS among its choices, which this PC can do and which couldn't start.
fn dlss_failed(r: &Row, here: &Here, known: &Known) -> bool {
    known.dlss_failed && here.pc.dlss && r.needs.values().any(|n| *n == Need::Dlss)
}

/// Whether these are many numbers from the least to the most, which are quicker to choose on a line.
fn line_up(all: &[(String, String)]) -> bool {
    let number = |t: &str| t.split(|c: char| !c.is_ascii_digit() && c != '.').next().and_then(|n| n.parse::<f64>().ok());
    let numbers: Vec<Option<f64>> = all.iter().map(|(_, n)| number(n)).collect();
    all.len() >= 10 && numbers.windows(2).all(|w| matches!((w[0], w[1]), (Some(a), Some(b)) if a < b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_many_rising_numbers_make_a_line() {
        let of = |l: &[&str]| line_up(&l.iter().map(|t| (String::new(), (*t).to_owned())).collect::<Vec<_>>());
        let ten = ["50 %", "60 %", "70 %", "80 %", "90 %", "100 % (Original)", "110 %", "120 %", "130 %", "140 %"];
        assert!(of(&ten) && of(&["0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "1"]));
        let falling: Vec<&str> = ten.iter().rev().copied().collect();
        assert!(!of(&ten[..9]) && !of(&falling) && !of(&[&ten[..], &["Unlimited"]].concat()));
    }
}
