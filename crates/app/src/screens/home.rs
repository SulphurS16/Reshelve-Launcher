//! The first page: the game played last with its picture large at the top, the other games below it, and what is
//! new in the ports. For somebody who has played none yet, the first one that is there or can be got.

use std::cmp::Reverse;

use egui::accesskit::Role;
use egui::{Align, Color32, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::news;
use launcher_core::text::tr;

use crate::app::{App, Ask, Status, part, status_words};
use crate::art::{Use, shade, smooth};
use crate::icons;
use crate::say;
use crate::screens::{game, library};
use crate::theme::{ON_PICTURE, bold, medium, p, regular};
use crate::widgets::{Button, Kind, card, focus_ring, hover, line, progress, words};

/// The space between the cards, and between their rows.
const GAP: f32 = 16.0;
/// How wide a game's card is at least.
const NARROWEST: f32 = 190.0;
/// The name and the state under a game's picture.
const UNDER: f32 = 50.0;
/// The name over the games and over what is new, with the space above it.
const NAME: f32 = 30.0;
const ABOVE: f32 = 26.0;
const NEWS: f32 = 84.0;
const BELOW: f32 = 20.0;
/// How far the picture goes on under the games in the dark look.
const SPILL: f32 = 60.0;

/// Where everything has its place in a window of this size.
struct Plan {
    edge: f32,
    head: f32,
    /// How many games are side by side, and the size of a picture.
    across: usize,
    one: Vec2,
    /// How many of the news are side by side, and their rows.
    news: (usize, usize),
}

fn plan(window: Vec2, others: usize) -> Plan {
    let edge = game::edge(window.x);
    let width = window.x - 2.0 * edge;
    let fit = (((width + GAP) / (NARROWEST + GAP)).floor() as usize).max(2);
    // One row is always full.
    let across = if others >= 3 { fit.min(others) } else { fit.min(3) };
    let wide = (width - GAP * (across - 1) as f32) / across as f32;
    let one = vec2(wide, (wide / 2.0).round());
    let news = if width >= 1200.0 { (3, 1) } else if width >= 620.0 { (2, 1) } else { (1, 2) };
    // The picture takes what they leave over, so all of it fits into the window where that can be.
    let rows = others.div_ceil(across) as f32;
    let games = if others == 0 { 0.0 } else { ABOVE + NAME + rows * (one.y + UNDER) + (rows - 1.0) * GAP };
    let below = games + ABOVE - 4.0 + NAME + news.1 as f32 * (NEWS + GAP) - GAP + BELOW;
    Plan { edge, head: (window.y - below).clamp(window.y * 0.42, window.y * 0.6).clamp(270.0, 760.0).round(), across, one, news }
}

/// How large the picture at the top is.
fn large(window: Vec2, plan: &Plan) -> Vec2 {
    vec2(window.x, plan.head + if p().dark { SPILL } else { 0.0 })
}

/// The pictures of this page in a window of this size, to be made ahead.
pub fn pictures(app: &App, window: Vec2) -> Vec<(String, Use, Vec2)> {
    let first = app.latest();
    let plan = plan(window, app.engine.ports().len() - 1);
    app.engine.ports().iter().map(|p| if p.id == first { (p.id.clone(), Use::Large, large(window, &plan)) } else { (p.id.clone(), Use::Card, plan.one) }).collect()
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let first = app.latest();
    let Some(port) = app.engine.port(&first).cloned() else { return };
    let status = app.status(&port);
    game::ask_ahead(app, &port, &status);
    for b in std::mem::take(&mut app.wishes) {
        game::common(app, ui.ctx(), b, &port, &status);
    }
    let by = std::mem::take(&mut app.pad_scroll);
    if by != 0.0 {
        app.scroll_to = Some((app.scrolled.0 + by * 22.0).max(0.0));
    }
    let window = ui.max_rect();
    let others: Vec<Port> = app.engine.ports().iter().filter(|p| p.id != first).cloned().collect();
    let plan = plan(window.size(), others.len());
    let mut area = egui::ScrollArea::vertical().id_salt("home").auto_shrink(false);
    if let Some(y) = app.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let shown = area.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (top, _) = ui.allocate_exact_size(vec2(window.width(), plan.head), Sense::hover());
        // Its picture goes on below it.
        let all = ui.clip_rect().union(top);
        latest(app, &mut free(ui, all, "top"), &port, &status, Rect::from_min_size(top.min, large(window.size(), &plan)), top, plan.edge);
        let (left, right) = (window.left() + plan.edge, window.right() - plan.edge);

        if !others.is_empty() {
            name(ui, left, right, ABOVE, "games");
        }
        let rows = others.len().div_ceil(plan.across);
        for (n, row) in others.chunks(plan.across).enumerate() {
            let (at, _) = ui.allocate_exact_size(vec2(window.width(), plan.one.y + UNDER), Sense::hover());
            for (i, port) in row.iter().enumerate() {
                one(app, ui, port, Rect::from_min_size(pos2(left + i as f32 * (plan.one.x + GAP), at.top()), plan.one));
            }
            if n + 1 < rows {
                ui.add_space(GAP);
            }
        }

        let new = whats_new(app, plan.news.0 * plan.news.1);
        if !new.is_empty() {
            name(ui, left, right, ABOVE - 4.0, "whats-new");
            let wide = (right - left - GAP * (plan.news.0 - 1) as f32) / plan.news.0 as f32;
            for (n, row) in new.chunks(plan.news.0).enumerate() {
                if n > 0 {
                    ui.add_space(GAP);
                }
                let (at, _) = ui.allocate_exact_size(vec2(window.width(), NEWS), Sense::hover());
                for (i, port) in row.iter().enumerate() {
                    news_of(app, ui, port, Rect::from_min_size(pos2(left + i as f32 * (wide + GAP), at.top()), vec2(wide, NEWS)));
                }
            }
        }
        ui.add_space(BELOW);
    });
    app.scrolled = (shown.state.clamped_offset().y, f32::INFINITY);
}

/// The name over a part of the page.
fn name(ui: &mut Ui, left: f32, right: f32, above: f32, key: &str) {
    ui.add_space(above);
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), NAME), Sense::hover());
    let at = Rect::from_min_max(pos2(left, at.top()), pos2(right, at.bottom()));
    words(&mut free(ui, at, key), &tr(key), medium(15.0), p().dim);
}

/// Something in a place already chosen, which the page goes on below as if it weren't there.
fn free(ui: &mut Ui, at: Rect, id: &str) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(at).id_salt(id).layout(Layout::top_down(Align::Min)))
}

/// The game at the top. Its picture leads to its page.
fn latest(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, picture: Rect, top: Rect, edge: f32) {
    let c = p();
    // Not for the keys, which reach the page by the library.
    if ui.interact(top, ui.scope_id().with("latest"), Sense::CLICK).clicked() {
        app.choose(&port.id);
    }
    let painter = ui.painter().clone();
    app.art.port(&painter, port, port.art.picture.as_ref(), Use::Large, picture, 0, 1.0);
    let night = if c.dark { c.ground } else { Color32::from_rgb(9, 11, 15) };
    let most = if c.dark { 1.0 } else { 0.8 };
    shade(&painter, picture, night, |u, v| {
        let down = most * smooth(0.42, 0.98, v);
        let left = 0.74 * (1.0 - smooth(0.05, 0.72, u)) * smooth(0.08, 0.62, v);
        1.0 - (1.0 - down) * (1.0 - left)
    });
    library::way_back(app, ui, top);

    let (left, right) = (top.left() + edge, top.right() - edge);
    let y = top.bottom() - if c.dark { 6.0 } else { 28.0 };
    let title = if top.width() > 900.0 { 42.0 } else { 34.0 };
    let trouble = app.state.troubles.get(&port.id).map(|t| say::trouble(t, port));
    // What it is at, or else when it was played.
    let (says, colour) = match (&trouble, status) {
        (Some(t), _) => (t.clone(), ON_PICTURE.bad),
        (None, Status::Working(_) | Status::Coming) => (status_words(status), Color32::from_rgb(200, 205, 214)),
        _ => (about(app, port), Color32::from_rgb(200, 205, 214)),
    };
    let about = Rect::from_min_max(pos2(left, y - 93.0), pos2(right, y - 71.0));
    let name = Rect::from_min_max(pos2(left, about.top() - 3.0 - title * 1.2), pos2(right, about.top() - 3.0));
    ui.scope_builder(UiBuilder::new().max_rect(name), |ui| words(ui, &port.game, bold(title), Color32::from_rgb(244, 245, 248)));
    ui.scope_builder(UiBuilder::new().max_rect(about), |ui| {
        ui.add(egui::Label::new(egui::RichText::new(&says).font(regular(16.0)).color(colour)).truncate().selectable(false));
    });
    if let Status::Working(stage) = status {
        progress(ui, Rect::from_min_size(pos2(left, y - 63.0), vec2(260.0, 4.0)), part(stage));
    }
    let buttons = Rect::from_min_max(pos2(left, y - 50.0), pos2(right, y));
    ui.scope_builder(UiBuilder::new().max_rect(buttons).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        game::main_button(app, ui, port, status, true);
        game::update_button(app, ui, port, status);
    });
}

/// When a game was played and how long in all, or what it is before that.
fn about(app: &App, port: &Port) -> String {
    let there = app.state.installed(&port.id).is_some();
    match app.state.times.last(&port.id) {
        Some(last) if there => format!("{} \u{b7} {}", say::last_played(last), say::duration(app.state.times.total(&port.id))),
        _ if there => tr("not-played"),
        _ => app.state.remotes.get(&port.id).map_or_else(|| port.port.clone(), |r| format!("{} {}", port.port, r.version)),
    }
}

/// One of the other games: its picture, its name and how it is.
fn one(app: &mut App, ui: &mut Ui, port: &Port, at: Rect) {
    let c = p();
    let status = app.status(port);
    let (says, colour) = library::says(app, port, &status);
    let whole = at.with_max_y(at.bottom() + UNDER);
    let r = ui.interact(whole, ui.scope_id().with(("game", &port.id)), Sense::click());
    let name = format!("{} {}, {says}", tr("games"), port.game);
    r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
    let t = hover(ui, &r);
    app.art.port(ui.painter(), port, port.art.picture.as_ref(), Use::Card, at, 12, 1.0 + 0.04 * t);
    ui.painter().rect_stroke(at, 12, Stroke::new(1.0, c.line.gamma_multiply(0.8)), StrokeKind::Inside);
    line(ui.painter(), pos2(at.left(), at.bottom() + 19.0), at.width(), &port.game, medium(15.0), c.text);
    ui.painter().circle_filled(pos2(at.left() + 4.0, at.bottom() + 40.0), 3.5, colour);
    line(ui.painter(), pos2(at.left() + 15.0, at.bottom() + 40.0), at.width() - 15.0, &says, regular(14.0), c.dim);
    if let Status::Working(stage) = &status {
        progress(ui, Rect::from_min_max(pos2(at.left() + 12.0, at.bottom() - 12.0), pos2(at.right() - 12.0, at.bottom() - 8.0)), part(stage));
    }
    focus_ring(ui, &r, at, 12);
    if r.clicked() {
        app.choose(&port.id);
    }
}

/// The ports with something new, those with an update waiting first and then the newest.
fn whats_new(app: &App, most: usize) -> Vec<Port> {
    let mut all: Vec<(bool, Reverse<Option<String>>, Port)> = app
        .engine
        .ports()
        .iter()
        .filter_map(|p| {
            let r = app.state.remotes.get(&p.id)?;
            let told = !news::lines(&r.changes).is_empty() && app.status(p) != Status::Coming;
            told.then(|| (app.state.newer(&p.id).is_none(), Reverse(r.published.clone()), p.clone()))
        })
        .collect();
    all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    all.into_iter().take(most).map(|(_, _, p)| p).collect()
}

/// What is new in one of them, in a line. All of it is a press away.
fn news_of(app: &mut App, ui: &mut Ui, port: &Port, at: Rect) {
    let c = p();
    let Some(r) = app.state.remotes.get(&port.id) else { return };
    let (title, first) = (format!("{} {}", port.game, r.version), news::lines(&r.changes).into_iter().next().unwrap_or_default());
    let pressed = card(ui, at, &format!("{} {title}", tr("whats-new")), Sense::click()).clicked();
    let waits = app.status(port) == Status::Ready && app.state.newer(&port.id).is_some();
    let word = tr("update");
    let button = Button::new(&word, Kind::Main).icon(icons::UPDATE);
    let taken = if waits { button.size(ui).x + 16.0 } else { 0.0 };
    let room = at.width() - 36.0 - taken;
    line(ui.painter(), at.min + vec2(18.0, 27.0), room, &title, medium(15.0), c.text);
    line(ui.painter(), at.min + vec2(18.0, 55.0), room, &first, regular(14.0), c.dim);
    let place = Rect::from_min_size(pos2(at.right() - taken, at.center().y - 19.0), vec2(taken - 16.0, 38.0));
    if waits && button.show(&mut free(ui, place, &port.id)).clicked() {
        app.engine.update(&port.id);
    } else if pressed {
        app.ask = Some(Ask::News { id: port.id.clone() });
    }
}
