//! Every PC setting the port has, read from and written to the files the game itself uses. They can't
//! be changed while the game runs, because it writes the files from its own memory.

use egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, vec2};
use launcher_core::catalog::{Group, Kind, Port, Row};
use launcher_core::pc_settings::{Values, rows};
use launcher_core::platform::Monitor;
use launcher_core::text::tr;

use crate::app::{App, Ask, Status};
use crate::say;
use crate::theme::{medium, p};
use crate::widgets::{self, Button, pick, row_of, slider, switch, words};

const HEAD: f32 = 42.0;
const ROW: f32 = 52.0;
const AFTER: f32 = 26.0;
const GAP: f32 = 48.0;

pub fn show(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    let (Some(s), Some(known)) = (&port.settings, app.state.known.get(&port.id).cloned()) else { return };
    let Some(folder) = app.state.installed(&port.id).map(|i| i.folder.clone()) else { return };
    let running = *status == Status::Running;
    if running {
        super::nothing(ui, &tr("close-game-first"));
        ui.add_space(18.0);
    }
    if rows(s).any(|r| matches!(r.kind, Kind::Monitor | Kind::Resolution | Kind::RefreshRate | Kind::SoundDevice)) {
        app.devices.look(ui.ctx());
    }
    // Rows for something the player doesn't have aren't there at all.
    let test = app.places.test_root.is_some();
    let seen = |g: &Group| g.rows.iter().filter(|r| !(r.outside && test) && r.only_with.as_ref().is_none_or(|f| folder.join(f).is_file())).cloned().collect::<Vec<Row>>();
    let groups: Vec<(String, Vec<Row>)> = s.groups.iter().map(|g| (g.name.clone(), seen(g))).filter(|(_, r)| !r.is_empty()).collect();

    // In two columns where there is room, each group in the one that is shorter so far.
    let width = ui.available_width();
    let across = if width >= 900.0 { 2 } else { 1 };
    let wide = if across == 2 { (width - GAP) / 2.0 } else { width.min(760.0) };
    let top = ui.cursor().min;
    let mut ends = vec![0.0f32; across];
    let mut new: Vec<(String, String)> = Vec::new();
    for (name, rows) in &groups {
        let column = if across == 2 && ends[1] < ends[0] { 1 } else { 0 };
        let height = HEAD + rows.len() as f32 * ROW;
        let at = Rect::from_min_size(top + vec2(column as f32 * (wide + GAP), ends[column]), vec2(wide, height));
        ends[column] += height + AFTER;
        ui.new_child(UiBuilder::new().max_rect(at).id_salt(name)).scope(|ui| {
            if running {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.allocate_ui_with_layout(vec2(wide, HEAD), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(vec2(wide, HEAD));
                words(ui, &tr(&format!("pc-group-{name}")), medium(15.0), p().dim)
            });
            for r in rows {
                let label = tr(&format!("pc-{}", r.name));
                row_of(ui, &label, ROW, |ui| {
                    if let Some(v) = control(app, ui, r, &label, &known.settings, &folder, (wide * 0.46).clamp(170.0, 260.0)) {
                        new.push((r.name.clone(), v));
                    }
                });
            }
        });
    }
    for (row, value) in new {
        app.engine.set(&port.id, &row, &value);
    }
    ui.allocate_rect(Rect::from_min_size(top, vec2(width, ends.iter().copied().fold(0.0, f32::max) - AFTER)), Sense::hover());
    ui.add_space(24.0);
    if !running && Button::new(&tr("reset-settings"), widgets::Kind::Plain).show(ui).clicked() {
        app.ask = Some(Ask::Reset { id: port.id.clone() });
    }
}

/// A row's own control. Gives what the file should hold when the player changed it.
fn control(app: &App, ui: &mut Ui, r: &Row, label: &str, values: &Values, folder: &std::path::Path, width: f32) -> Option<String> {
    let now = values.get(&r.name).cloned().unwrap_or_else(|| r.default.clone());
    let mut all: Vec<(String, String)> = match r.kind {
        Kind::Switch => {
            let mut on = now == "1";
            return switch(ui, &mut on, label).changed().then(|| if on { "1".into() } else { "0".into() });
        }
        Kind::Number => {
            let value = now.parse().or_else(|_| r.default.parse()).unwrap_or(0.0);
            return slider(ui, value, r.range?, label, width).map(widgets::number);
        }
        Kind::Choice | Kind::Preset => {
            let there = |c: &String| r.needs.get(c).is_none_or(|f| folder.join(f).is_file());
            r.choices.iter().enumerate().filter(|(i, c)| there(c) || r.value(*i) == now).map(|(i, c)| (r.value(i), say::choice(c))).collect()
        }
        Kind::Monitor => {
            let m = &app.devices.monitors;
            // The main one is written as nothing, so the game follows when the player makes another one the main one.
            m.iter().enumerate().map(|(i, m)| if i == 0 { (String::new(), m.name.clone()) } else { (m.id.clone(), m.name.clone()) }).collect()
        }
        Kind::Resolution => {
            let mut all = vec![(String::new(), tr("pc-choice-desktop"))];
            for (w, h, _) in monitor(app, values).map(|m| m.modes.as_slice()).unwrap_or_default() {
                let one = (format!("{w}x{h}"), format!("{w} \u{d7} {h}"));
                if !all.contains(&one) {
                    all.push(one);
                }
            }
            all
        }
        Kind::RefreshRate => {
            let mut rates: Vec<u32> = monitor(app, values).map(|m| m.modes.iter().map(|(_, _, hz)| *hz).collect()).unwrap_or_default();
            rates.sort_by(|a, b| b.cmp(a));
            rates.dedup();
            std::iter::once(("0".to_owned(), tr("pc-choice-automatic"))).chain(rates.iter().map(|hz| (hz.to_string(), format!("{hz} Hz")))).collect()
        }
        Kind::SoundDevice => std::iter::once((String::new(), tr("pc-choice-system"))).chain(app.devices.sounds.iter().cloned()).collect(),
    };
    if !all.iter().any(|(v, _)| *v == now) {
        // Something this PC doesn't have now, or a newer version of the port knows. It stays chosen.
        let shown = if r.kind == Kind::Monitor && now.is_empty() { tr("pc-choice-main-monitor") } else { now.trim_start_matches(r"\\.\").to_owned() };
        all.push((now.clone(), shown));
    }
    let mut value = now;
    pick(ui, &mut value, &all, label, width).then_some(value)
}

/// The monitor the game is set to, which decides what it can show.
fn monitor<'a>(app: &'a App, values: &Values) -> Option<&'a Monitor> {
    let all = &app.devices.monitors;
    let id = values.get("monitor").map_or("", String::as_str);
    all.iter().find(|m| m.id == id).or_else(|| all.first())
}
