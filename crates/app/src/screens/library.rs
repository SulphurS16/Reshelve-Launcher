//! The first screen: every port as a card, installed or not.

use egui::accesskit::Role;
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::install::Stage;
use launcher_core::text::tr;

use crate::app::{App, Screen, Status, part, status_words};
use crate::art::Use;
use crate::icons;
use crate::say;
use crate::theme::{CARD_RADIUS, EDGE, bold, medium, mix, p, regular};
use crate::widgets::{Button, Kind, focus_ring, hover, icon_button, progress, words};

const GAP: f32 = 24.0;
/// The part of a card under its picture.
const FOOT: f32 = 78.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, 84.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(vec2(width, 84.0));
        ui.add_space(EDGE);
        words(ui, &tr("library"), bold(26.0), p().text);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(EDGE - 10.0);
            if icon_button(ui, icons::GEAR, &tr("settings")).clicked() {
                app.go(Screen::Settings);
            }
        });
    });

    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let room = ui.available_width() - 2.0 * EDGE;
        let ports = app.engine.ports().to_vec();
        // As many as fit side by side, but never so few ports that the row looks empty.
        let fit = ((room + GAP) / (340.0 + GAP)).floor().max(1.0) as usize;
        let columns = fit.min(ports.len().max(2));
        let wide = ((room - GAP * (columns - 1) as f32) / columns as f32).min(600.0);
        let size = vec2(wide, (wide * 9.0 / 16.0).round() + FOOT);
        let rows = ports.len().div_ceil(columns);
        let height = rows as f32 * (size.y + GAP) + 16.0;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        for (i, port) in ports.iter().enumerate() {
            let at = all.min + vec2(EDGE + (i % columns) as f32 * (size.x + GAP), 4.0 + (i / columns) as f32 * (size.y + GAP));
            card(app, ui, port, Rect::from_min_size(at, size));
        }
    });
}

fn card(app: &mut App, ui: &mut Ui, port: &Port, rect: Rect) {
    let c = p();
    let status = app.status(port);
    let response = ui.interact(rect, ui.scope_id().with(&port.id), Sense::click());
    let trouble = app.state.troubles.get(&port.id).map(|t| say::trouble(t, port));
    let says = trouble.clone().unwrap_or_else(|| status_words(&status));
    let name = format!("{}, {says}", port.game);
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
    if app.first.is_none() {
        app.first = Some(response.id);
    }
    let t = hover(ui, &response);
    let painter = ui.painter().clone();

    let picture = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - FOOT));
    let foot = Rect::from_min_max(pos2(rect.left(), picture.bottom()), rect.max);
    let (top, bottom) = (CornerRadius { nw: CARD_RADIUS, ne: CARD_RADIUS, sw: 0, se: 0 }, CornerRadius { nw: 0, ne: 0, sw: CARD_RADIUS, se: CARD_RADIUS });
    let shown = port.art.card.as_ref().or(port.art.picture.as_ref());
    app.art.port(&painter, port, shown, Use::Small, picture, top, 1.0 + 0.05 * t);
    if shown.is_none() {
        title_card(ui, port, picture.shrink2(vec2(picture.width() * 0.1, picture.height() * 0.14)));
    }
    if response.hovered() || response.has_focus() {
        // Its page is likely next, so its picture is fetched already.
        app.art.expect(ui.ctx(), port, super::game::picture(ui.ctx().content_rect().size(), &status));
    }
    painter.rect_filled(foot, bottom, mix(c.raised, c.raised_hover, t * 0.6));
    painter.rect_stroke(rect, CARD_RADIUS, Stroke::new(1.0, mix(c.line, c.dim, t * 0.5)), StrokeKind::Inside);

    let left = foot.left() + 20.0;
    let line = foot.center().y;
    let word = tr(match status {
        Status::Ready => "play",
        Status::NotInstalled => "install",
        _ => "stop",
    });
    let button = match status {
        Status::Ready => Some(Button::new(&word, Kind::Main).icon(icons::PLAY)),
        Status::NotInstalled => Some(Button::new(&word, Kind::Plain).icon(icons::DOWNLOAD)),
        Status::Working(Stage::Downloading(..)) => Some(Button::new(&word, Kind::Plain)),
        _ => None,
    };
    let action = button.as_ref().map(|b| b.size(ui));
    let room = foot.right() - 20.0 - action.map_or(0.0, |s| s.x + 14.0) - left;
    let game = painter.layout(port.game.clone(), medium(17.0), c.text, f32::INFINITY);
    let clip = painter.with_clip_rect(Rect::from_min_size(pos2(left, foot.top()), vec2(room, foot.height())));
    clip.galley(pos2(left, line - 3.0 - game.size().y), game, c.text);
    let colour = match (&trouble, &status) {
        (Some(_), _) => c.bad,
        (_, Status::Ready | Status::Running) => c.good,
        (_, Status::Working(_)) => c.accent,
        _ => c.dim,
    };
    clip.circle_filled(pos2(left + 4.0, line + 14.0), 3.5, colour);
    clip.text(pos2(left + 15.0, line + 14.0), Align2::LEFT_CENTER, &says, regular(14.0), c.dim);
    if let Status::Working(stage) = &status {
        progress(ui, Rect::from_min_size(foot.min - vec2(0.0, 2.0), vec2(foot.width(), 4.0)), part(stage));
    }

    if let (Some(size), Some(button)) = (action, button) {
        let at = Rect::from_center_size(pos2(foot.right() - 20.0 - size.x / 2.0, line), size);
        if button.show_at(ui, at, response.id.with("action")).clicked() {
            match status {
                Status::Working(_) => app.engine.cancel(&port.id),
                Status::Ready if app.state.known.get(&port.id).is_some_and(|k| k.own.ready()) => app.engine.play(&port.id, false),
                // It has to be told where the player's copy is first, and its page asks for that.
                Status::Ready => app.go(Screen::Game(port.id.clone())),
                Status::NotInstalled => {
                    app.go(Screen::Game(port.id.clone()));
                    app.ask_install(port);
                }
                _ => {}
            }
        }
    }
    focus_ring(ui, &response, rect, CARD_RADIUS);
    if response.clicked() {
        app.go(Screen::Game(port.id.clone()));
    }
}

/// A port without art of its own: the game's name on its colours.
pub fn title_card(ui: &Ui, port: &Port, space: Rect) {
    let glow = Color32::from_rgb(port.art.glow.0[0], port.art.glow.0[1], port.art.glow.0[2]);
    let colour = mix(glow, Color32::WHITE, 0.72);
    // As large as fits on two lines.
    let mut size = (space.height() * 0.24).clamp(16.0, 54.0);
    loop {
        let mut job = egui::text::LayoutJob::simple(port.game.clone(), bold(size), colour, space.width());
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        if size < 16.0 || (galley.rows.len() <= 2 && galley.size().x <= space.width()) {
            ui.painter().galley(pos2(space.center().x, space.center().y - galley.size().y / 2.0), galley, colour);
            return;
        }
        size -= 2.0;
    }
}
