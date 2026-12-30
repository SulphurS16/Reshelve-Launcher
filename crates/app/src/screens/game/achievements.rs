//! The achievements: the unlocked ones first, with their day, then the others with how far they are.

use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};
use launcher_core::achievements::Achievement;
use launcher_core::catalog::Port;
use launcher_core::text::{tr, tr_with};

use super::overview::icon;
use crate::app::{App, Ask};
use crate::icons;
use crate::say;
use crate::theme::{bold, icon_full, medium, p, regular};
use crate::widgets::{Button, Kind, progress, words};

const ROW: f32 = 86.0;
const GAP: f32 = 40.0;

pub fn show(app: &mut App, ui: &mut Ui, port: &Port) {
    let c = p();
    let Some(all) = app.state.known.get(&port.id).and_then(|k| k.achievements.clone()) else {
        return super::nothing(ui, &super::without_copy(app, port));
    };
    let width = ui.available_width();
    let (some, count) = (all.unlocked(), all.0.len());
    let (head, r) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let said = tr_with("some-of", &[("n", &some.to_string()), ("all", &count.to_string())]);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, &said));
    let galley = ui.painter().layout_no_wrap(said.clone(), bold(22.0), c.text);
    let end = head.left() + galley.size().x;
    // On the right those of all games together, once there are several.
    let others: Vec<(usize, usize)> = app.state.known.values().filter_map(|k| k.achievements.as_ref()).map(|a| (a.unlocked(), a.0.len())).collect();
    let mut head = head;
    if others.len() > 1 {
        let (some, count) = others.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let said = format!("{}  {}", tr("all-games"), tr_with("some-of", &[("n", &some.to_string()), ("all", &count.to_string())]));
        let g = ui.painter().layout_no_wrap(said.clone(), medium(15.0), c.dim);
        let at = Rect::from_min_size(pos2(head.right() - g.size().x, head.center().y - g.size().y / 2.0), g.size());
        ui.interact(at, ui.scope_id().with("all-games"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, &said));
        ui.painter().galley(at.min, g, c.dim);
        head.max.x = at.left() - 22.0;
    }
    ui.painter().galley(pos2(head.left(), head.center().y - galley.size().y / 2.0), galley, c.text);
    progress(ui, Rect::from_min_max(pos2(end + 22.0, head.center().y - 4.0), pos2(head.right(), head.center().y + 4.0)), Some(some as f32 / count.max(1) as f32));
    ui.add_space(14.0);
    if super::takes_key(port) && !app.state.known.get(&port.id).is_some_and(|k| k.key) {
        // Without the key they are only numbers, so this is the place to give it.
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            words(ui, &tr("trophy-key-hint"), regular(15.0), c.dim);
            if Button::new(&tr("enter"), Kind::Plain).icon(icons::KEY).show(ui).clicked() {
                app.typed.clear();
                app.ask = Some(Ask::TrophyKey { id: port.id.clone() });
            }
        });
        ui.add_space(8.0);
    }

    // Some ports let the player see the hidden ones too, and the game shows them then.
    let shown = port.achievements.as_ref().and_then(|a| a.hidden.as_ref()).is_some_and(|(key, is)| app.state.known.get(&port.id).is_some_and(|k| k.settings.get(key) == Some(is)));
    let across = if width >= 860.0 { 2 } else { 1 };
    let wide = (width - GAP * (across - 1) as f32) / across as f32;
    let sorted = all.newest_first();
    let (place, _) = ui.allocate_exact_size(vec2(width, sorted.len().div_ceil(across) as f32 * ROW), Sense::hover());
    for (i, a) in sorted.into_iter().enumerate() {
        let at = Rect::from_min_size(place.min + vec2((i % across) as f32 * (wide + GAP), (i / across) as f32 * ROW), vec2(wide, ROW));
        // Those out of sight are only room, so a long list costs nothing.
        if ui.is_rect_visible(at) {
            entry(app, ui, a, at, a.hidden && a.at.is_none() && !shown);
        }
    }
}

/// One of them. A secret one says no more than that it is there.
fn entry(app: &mut App, ui: &Ui, a: &Achievement, at: Rect, secret: bool) {
    let c = p();
    let name = if secret { tr("hidden-achievement") } else { a.name.clone() };
    let r = ui.interact(at, ui.scope_id().with(("achievement", a.id)), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, &name));
    icon(app, ui, a, Rect::from_min_size(at.min + vec2(0.0, 13.0), vec2(60.0, 60.0)), secret);

    // On the right the day it was unlocked, or how far it is.
    let right = match (a.at, a.progress) {
        (Some(t), _) => say::day(t),
        (None, Some((n, all))) if !secret => tr_with("some-of", &[("n", &n.to_string()), ("all", &all.to_string())]),
        _ => String::new(),
    };
    let cup = pos2(at.right() - 10.0, at.center().y);
    ui.painter().text(cup, Align2::CENTER_CENTER, icons::TROPHY, icon_full(18.0), say::cup(a.grade, c.dark).gamma_multiply(if a.at.is_some() { 1.0 } else { 0.35 }));
    let day = ui.painter().layout_no_wrap(right, regular(14.0), c.dim);
    let end = cup.x - 22.0 - day.size().x;
    ui.painter().galley(pos2(end, at.center().y - day.size().y / 2.0), day, c.dim);

    let left = at.left() + 78.0;
    let line = |y: f32, text: &str, font, colour| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(end - 16.0 - left);
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(left, y - g.size().y / 2.0), g, colour);
    };
    let faint = if a.at.is_some() { c.text } else { c.dim };
    if secret || a.detail.is_empty() {
        line(at.center().y, &name, medium(16.0), faint);
    } else {
        let going = a.at.is_none() && a.progress.is_some();
        let up = if going { 5.0 } else { 0.0 };
        line(at.center().y - 11.0 - up, &name, medium(16.0), faint);
        line(at.center().y + 11.0 - up, &a.detail, regular(14.0), c.dim);
        if let (true, Some((n, all))) = (going, a.progress) {
            let bar = Rect::from_min_max(pos2(left, at.center().y + 23.0), pos2((left + 220.0).min(end - 16.0), at.center().y + 27.0));
            progress(ui, bar, Some(n as f32 / all.max(1) as f32));
        }
    }
    ui.painter().hline(at.x_range(), at.bottom() - 0.5, Stroke::new(1.0, c.line.gamma_multiply(0.7)));
}
