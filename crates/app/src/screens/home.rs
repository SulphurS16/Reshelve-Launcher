//! The first page: the game played last with its picture large at the top, one row of those played before it, and what
//! is new in the ports. For somebody who has played none yet, the first ones that are there or can be got.

use std::cmp::Reverse;

use egui::accesskit::Role;
use egui::{Align, Align2, Color32, Layout, Rect, Sense, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::news;
use launcher_core::text::tr;

use crate::app::{App, Ask, Status, part, status_words};
use crate::art::{Use, shade, smooth};
use crate::icons;
use crate::say;
use crate::screens::library::{UNDER, by_name, card};
use crate::screens::{game, library};
use crate::theme::{EDGE, ON_PICTURE, bold, icon, medium, mix, p, regular};
use crate::widgets::{self, Button, Kind, focus_ring, hover, line, progress, words};

/// The space between the cards, and between their rows.
pub const GAP: f32 = 16.0;
/// What is on this page and the one with all games is no wider than this, however wide the window is.
const WIDEST: f32 = 2040.0;
/// The name over the games and over what is new, with the space above it.
const NAME: f32 = 30.0;
const ABOVE: f32 = 26.0;
const NEWS: f32 = 84.0;
const BELOW: f32 = 20.0;
/// How far the picture goes on under the games in the dark look.
const SPILL: f32 = 60.0;

/// The space beside what is on the page.
pub fn edge(window: f32) -> f32 {
    ((window - WIDEST) / 2.0).max(EDGE)
}

/// How many cards are side by side where there is so much room. They are larger where there is more.
pub fn across(width: f32) -> usize {
    let least = if width < 1000.0 { 190.0 } else if width < 1500.0 { 230.0 } else { 270.0 };
    (((width + GAP) / (least + GAP)).floor() as usize).max(2)
}

/// The size of a card's picture with so many of them side by side.
pub fn one_of(width: f32, across: usize) -> Vec2 {
    let wide = (width - GAP * (across - 1) as f32) / across as f32;
    vec2(wide, (wide / 2.0).round())
}

/// Where everything has its place in a window of this size.
struct Plan {
    edge: f32,
    head: f32,
    /// How many games are in the row, and the size of a picture.
    across: usize,
    one: Vec2,
    /// How many of the news are side by side, and their rows.
    news: (usize, usize),
}

fn plan(window: Vec2, others: usize) -> Plan {
    let edge = edge(window.x);
    let width = window.x - 2.0 * edge;
    let fit = across(width);
    // The row is always full.
    let across = if others >= 3 { fit.min(others) } else { fit.min(3) };
    let one = one_of(width, across);
    let news = if width >= 1700.0 { (4, 1) } else if width >= 1200.0 { (3, 1) } else if width >= 620.0 { (2, 1) } else { (1, 2) };
    // The picture takes what they leave over, so all of it fits into the window where that can be.
    let games = if others == 0 { 0.0 } else { ABOVE + NAME + one.y + UNDER };
    let below = games + ABOVE - 6.0 + NAME + news.1 as f32 * (NEWS + GAP) - GAP + BELOW;
    Plan { edge, head: (window.y - below).clamp(window.y * 0.42, window.y * 0.76).max(270.0).round(), across, one, news }
}

/// The games for the row: those played last, then what else is there, and then what can be got. Also whether all of
/// them were played.
fn row(app: &App, first: &str, most: usize) -> (Vec<Port>, bool) {
    let played = |p: &Port| app.state.times.last(&p.id).filter(|_| !matches!(app.status(p), Status::Coming | Status::NotInstalled));
    let mut all = by_name(app.engine.ports());
    all.retain(|p| p.id != first);
    all.sort_by_cached_key(|p| {
        let rank = match app.status(p) {
            Status::Coming => 2,
            Status::NotInstalled => 1,
            _ => 0,
        };
        // Those never played have no time, and come last among those that are there.
        (rank, Reverse(played(p)))
    });
    all.truncate(most);
    (all.iter().map(|p| (*p).clone()).collect(), all.iter().all(|p| played(p).is_some()))
}

/// How large the picture at the top is.
fn large(window: Vec2, plan: &Plan) -> Vec2 {
    vec2(window.x, plan.head + if p().dark { SPILL } else { 0.0 })
}

/// The pictures of this page in a window of this size, to be made ahead.
pub fn pictures(app: &App, window: Vec2) -> Vec<(String, Use, Vec2)> {
    let first = app.latest();
    let plan = plan(window, app.engine.ports().len() - 1);
    let row = row(app, &first, plan.across).0.into_iter().map(|p| (p.id, Use::Card, plan.one));
    std::iter::once((first.clone(), Use::Large, large(window, &plan))).chain(row).collect()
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
    let plan = plan(window.size(), app.engine.ports().len() - 1);
    let (others, played) = row(app, &first, plan.across);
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
            let of = if played { "recently-played" } else { "games" };
            let line = name(ui, left, right, ABOVE, of);
            let (at, _) = ui.allocate_exact_size(vec2(window.width(), plan.one.y + UNDER), Sense::hover());
            for (i, port) in others.iter().enumerate() {
                let place = Rect::from_min_size(pos2(left + i as f32 * (plan.one.x + GAP), at.top()), plan.one);
                if card(app, ui, port, place, Use::Card, &format!("{} ", tr(of)), window.size()).clicked() {
                    app.choose(&port.id);
                }
            }
            if more(ui, line) {
                app.go_all();
            }
        }

        let new = whats_new(app, plan.news.0 * plan.news.1);
        if !new.is_empty() {
            name(ui, left, right, ABOVE - 6.0, "whats-new");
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

/// The name over a part of the page. Gives its line.
fn name(ui: &mut Ui, left: f32, right: f32, above: f32, key: &str) -> Rect {
    ui.add_space(above);
    let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), NAME), Sense::hover());
    let at = Rect::from_min_max(pos2(left, at.top()), pos2(right, at.bottom()));
    words(&mut free(ui, at, key), &tr(key), medium(15.0), p().dim);
    at
}

/// The way to all games, at the end of the line over the row. Says whether it was pressed.
fn more(ui: &Ui, line: Rect) -> bool {
    let c = p();
    let says = tr("all-games");
    let wide = ui.painter().layout_no_wrap(says.clone(), medium(14.5), c.text).size().x;
    let at = Rect::from_min_max(pos2(line.right() - wide - 20.0, line.top() - 5.0), pos2(line.right(), line.top() + 23.0));
    let r = ui.interact(at, ui.scope_id().with("more"), Sense::click());
    // Another one than that of the library, for who hears it.
    r.widget_info(|| WidgetInfo::labeled(Role::Link, true, format!("{}, {says}", tr("more"))));
    let colour = mix(c.dim, c.text, 0.4 + 0.6 * hover(ui, &r));
    ui.painter().text(at.left_center(), Align2::LEFT_CENTER, says.clone(), medium(14.5), colour);
    ui.painter().text(pos2(at.right() - 6.0, at.center().y), Align2::CENTER_CENTER, icons::CARET_RIGHT, icon(14.0), colour);
    focus_ring(ui, &r, at.expand2(vec2(6.0, 0.0)), 8);
    r.clicked()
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
    let title = if top.width() > 1800.0 { 54.0 } else if top.width() > 900.0 { 42.0 } else { 34.0 };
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
    let pressed = widgets::card(ui, at, &format!("{} {title}", tr("whats-new")), Sense::click()).clicked();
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
