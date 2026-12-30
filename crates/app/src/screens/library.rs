//! The library: every port in a list at the left of the open one's page, installed or not. It can be
//! closed, and then the page has the whole window. In a narrow window it lies over the page instead.

use egui::accesskit::Role;
use egui::emath::easing::cubic_in_out;
use egui::text::LayoutJob;
use egui::{Align, Align2, Area, Color32, CornerRadius, Id, Layout, Modal, Rect, Response, Sense, Shadow, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::text::{tr, tr_with};

use crate::app::{App, Ask, Screen, Status, part, status_words};
use crate::art::Use;
use crate::icons;
use crate::say;
use crate::theme::{bold, icon, medium, mix, p, regular};
use crate::widgets::{Button, Kind, focus_ring, hover, icon_button, keys_in_use, line, progress, words};

const WIDE: f32 = 264.0;
/// A window narrower than this has no room for both.
const NARROW: f32 = 1000.0;
const ITEM: f32 = 64.0;
const ROUND: u8 = 10;
/// How long it takes to open and close.
const SLIDES: f32 = 0.24;

pub fn show(app: &mut App, ui: &mut Ui) {
    let all = ui.max_rect();
    let narrow = all.width() < NARROW;
    app.over &= narrow;
    let open = ui.ctx().animate_bool_with_time_and_easing(Id::unique("library"), app.settings.library_open && !narrow, SLIDES, cubic_in_out);
    app.closed = 1.0 - open;
    let wide = (WIDE * open).round();
    let page = all.with_min_x(all.left() + wide);
    if wide > 0.0 {
        let at = Rect::from_min_size(pos2(page.left() - WIDE, all.top()), vec2(WIDE, all.height()));
        list(app, ui, at, page.size());
    }
    let mut beside = ui.new_child(UiBuilder::new().max_rect(page).id_salt("page"));
    beside.set_clip_rect(page);
    if app.screen == Screen::Home {
        super::home::show(app, &mut beside);
    } else {
        let id = app.open();
        super::game::show(app, &mut beside, &id);
    }
    fetch_ahead(app, ui.ctx(), page.size());
    if app.over {
        over_the_page(app, ui, all);
    }
}

/// Makes the other pages' pictures while nothing else is to do, so each has its own the moment it is opened.
fn fetch_ahead(app: &mut App, ctx: &egui::Context, page: egui::Vec2) {
    // The memory is the game's while one runs.
    if app.state.running.is_empty() {
        let of_games = app.engine.ports().iter().map(|p| (p.id.clone(), Use::Page, super::game::picture(page, p, &app.status(p), app.state.installed(&p.id).is_some())));
        let all: Vec<_> = of_games.chain(super::home::pictures(app, page)).collect();
        app.art.ahead(ctx, page, all.iter().filter_map(|(id, as_, size)| Some((app.engine.port(id)?, *as_, *size))));
    }
}

/// The button that brings the library back is on the page, because it isn't there itself.
pub fn open(app: &mut App, ctx: &egui::Context) {
    if ctx.content_rect().width() < NARROW { app.over = true } else { app.keep_library(true) }
}

/// Where the library was, a button with its name brings it back. `at` is the top of the page.
pub fn way_back(app: &mut App, ui: &mut Ui, at: Rect) {
    if app.closed > 0.0 {
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(at.min + vec2(24.0, 20.0), vec2(200.0, 38.0))), |ui| {
            ui.multiply_opacity(app.closed);
            if Button::new(&tr("library"), Kind::Glass).icon(icons::SIDEBAR).show(ui).clicked() {
                open(app, ui.ctx());
            }
        });
    }
}

fn over_the_page(app: &mut App, ui: &Ui, all: Rect) {
    let at = all.with_max_x(all.left() + WIDE);
    let area = Area::new(Id::unique("library-over")).fixed_pos(at.min).constrain(false);
    let before = (app.screen.clone(), app.open());
    let shown = Modal::new(Id::unique("library-over")).area(area).frame(egui::Frame::NONE).backdrop_color(Color32::from_black_alpha(140)).show(ui.ctx(), |ui| {
        ui.set_min_size(at.size());
        ui.painter().add(Shadow { offset: [0, 0], blur: 40, spread: 0, color: Color32::from_black_alpha(160) }.as_shape(at, 0));
        ui.painter().rect_filled(at, 0, p().ground);
        list(app, ui, at, all.size());
    });
    // One was taken, or the player wants none.
    if shown.should_close() || (app.screen.clone(), app.open()) != before {
        app.over = false;
    }
}

/// `page` is the size the pages beside it have.
fn list(app: &mut App, ui: &mut Ui, at: Rect, page: egui::Vec2) {
    let c = p();
    let mut ui = ui.new_child(UiBuilder::new().max_rect(at).id_salt("library"));
    ui.set_clip_rect(at.intersect(ui.clip_rect()));
    ui.painter().rect_filled(at, 0, mix(c.ground, c.raised, if c.dark { 0.55 } else { 0.75 }));
    ui.painter().vline(at.right() - 0.5, at.y_range(), Stroke::new(1.0, c.line));

    let top = Rect::from_min_max(at.min + vec2(24.0, 18.0), pos2(at.right() - 12.0, at.top() + 60.0));
    ui.scope_builder(UiBuilder::new().max_rect(top).layout(Layout::left_to_right(Align::Center)), |ui| {
        words(ui, &tr("library"), bold(21.0), c.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, icons::SIDEBAR, &tr("close-library")).clicked() {
                // Over the page it only goes for now.
                if !std::mem::take(&mut app.over) {
                    app.keep_library(false);
                }
            }
        });
    });

    let settings = Rect::from_min_max(pos2(at.left() + 10.0, at.bottom() - 58.0), pos2(at.right() - 11.0, at.bottom() - 12.0));
    // On the whole screen there is no other way out.
    let quit = app.big.then_some(settings);
    let settings = if app.big { settings.translate(vec2(0.0, -settings.height() - 2.0)) } else { settings };
    // Over the settings the launcher's own next version, while there is one.
    let next = next_version(app);
    let words = next.as_ref().map(|(says, _, bad)| {
        let mut job = LayoutJob::simple(says.clone(), medium(15.0), if *bad { c.bad } else { c.text }, settings.width() - 64.0);
        job.wrap.max_rows = if *bad { 4 } else { 1 };
        ui.painter().layout_job(job)
    });
    let high = words.as_ref().map_or(0.0, |w| w.size().y + 27.0).max(settings.height());
    let above = Rect::from_min_max(pos2(settings.left(), settings.top() - 4.0 - high), pos2(settings.right(), settings.top() - 4.0));
    let home = Rect::from_min_size(pos2(at.left() + 10.0, at.top() + 72.0), vec2(WIDE - 21.0, 46.0));
    first_page(app, &ui, home);
    let games = Rect::from_min_max(pos2(at.left() + 10.0, home.bottom() + 4.0), pos2(at.right() - 11.0, if next.is_some() { above.top() } else { settings.top() } - 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(games), |ui| {
        egui::ScrollArea::vertical().id_salt("games").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            // Room for the mark around the first one.
            ui.add_space(4.0);
            for port in app.engine.ports().to_vec() {
                let (at, _) = ui.allocate_exact_size(vec2(games.width(), ITEM), Sense::hover());
                game(app, ui, &port, at, page);
            }
        });
    });

    if let Some((says, part, bad)) = next {
        let r = ui.interact(above, ui.scope_id().with("next-version"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
        let t = hover(&ui, &r);
        let colour = if bad { c.bad } else { c.text };
        ui.painter().rect_filled(above, ROUND, c.raised_hover.gamma_multiply(0.45 + 0.4 * t));
        ui.painter().text(pos2(above.left() + 26.0, above.center().y), Align2::CENTER_CENTER, if bad { icons::WARNING } else { icons::UPDATE }, icon(22.0), colour);
        if let Some(w) = words {
            ui.painter().galley(pos2(above.left() + 52.0, above.center().y - w.size().y / 2.0), w, colour);
        }
        if let Some(f) = part {
            progress(&ui, Rect::from_min_size(pos2(above.left() + 52.0, above.bottom() - 9.0), vec2(above.width() - 66.0, 3.0)), f);
        }
        focus_ring(&ui, &r, above, ROUND);
        if r.clicked() {
            if bad {
                app.engine.dismiss_own();
            } else if part.is_some() {
                app.engine.cancel_own();
            } else {
                app.over = false;
                app.ask = Some(Ask::OwnUpdate);
            }
        }
    }

    if entry(&ui, settings, icons::GEAR, "settings") {
        app.over = false;
        app.go(Screen::Settings);
    }
    if quit.is_some_and(|at| entry(&ui, at, icons::QUIT, "quit")) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// The way to the first page, above the games.
fn first_page(app: &mut App, ui: &Ui, at: Rect) {
    let c = p();
    let on = app.screen == Screen::Home;
    let r = ui.interact(at, ui.scope_id().with("home"), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Link, true, on, tr("home")));
    if on {
        app.first = Some(r.id);
    }
    let t = hover(ui, &r);
    mark(ui, at, on, t);
    let colour = if on { c.text } else { mix(c.dim, c.text, 0.35 + 0.65 * t) };
    // In line with the pictures and the names of the games.
    ui.painter().text(pos2(at.left() + 32.0, at.center().y), Align2::CENTER_CENTER, icons::HOUSE, icon(22.0), colour);
    ui.painter().text(pos2(at.left() + 65.0, at.center().y), Align2::LEFT_CENTER, tr("home"), medium(15.0), colour);
    focus_ring(ui, &r, at, ROUND);
    let came = came(ui, &r);
    if !on && (r.clicked() || came) {
        app.go_home();
    }
}

/// What is under a line of the list: the open one is marked, and one that is pointed at lights up.
fn mark(ui: &Ui, at: Rect, on: bool, t: f32) {
    let c = p();
    if on || t > 0.0 {
        ui.painter().rect_filled(at, ROUND, if on { c.raised_hover } else { c.raised_hover.gamma_multiply(0.55 * t) });
    }
    if on {
        ui.painter().rect_filled(Rect::from_center_size(pos2(at.left() + 1.5, at.center().y), vec2(3.0, at.height() * 0.44)), CornerRadius::same(2), c.accent);
    }
}

/// Whether the keys have just come to a line of the list, which opens it as a click does. The window library
/// moves the mark after everything is drawn, so it can't be asked.
fn came(ui: &Ui, r: &Response) -> bool {
    let here = r.has_focus();
    let came = ui.data_mut(|d| {
        let last = d.get_temp_mut_or(Id::unique("walked-to"), Id::NULL);
        let came = here && *last != r.id;
        if here {
            *last = r.id;
        } else if *last == r.id {
            *last = Id::NULL;
        }
        came
    });
    came && keys_in_use(ui.ctx())
}

/// How a game is, in a word or two, and the colour of the dot before that.
pub fn says(app: &App, port: &Port, status: &Status) -> (String, Color32) {
    let c = p();
    if let Some(t) = app.state.troubles.get(&port.id) {
        return (say::trouble(t, port), c.bad);
    }
    let colour = match status {
        Status::Ready | Status::Running => c.good,
        Status::Working(_) => c.accent,
        _ => c.dim,
    };
    let newer = *status == Status::Ready && app.state.newer(&port.id).is_some();
    (if newer { tr("update-waiting") } else { status_words(status) }, colour)
}

/// A line under the games. Says whether it was pressed.
fn entry(ui: &Ui, at: Rect, picture: &str, name: &str) -> bool {
    let c = p();
    let r = ui.interact(at, ui.scope_id().with(name), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tr(name)));
    let t = hover(ui, &r);
    let colour = mix(c.dim, c.text, t);
    ui.painter().rect_filled(at, ROUND, c.raised_hover.gamma_multiply(0.7 * t));
    ui.painter().text(pos2(at.left() + 26.0, at.center().y), Align2::CENTER_CENTER, picture, icon(22.0), colour);
    ui.painter().text(pos2(at.left() + 52.0, at.center().y), Align2::LEFT_CENTER, tr(name), medium(15.0), colour);
    focus_ring(ui, &r, at, ROUND);
    r.clicked()
}

/// What is to be said of the launcher's own next version, how far it is, and whether something went wrong.
/// Nothing while a game runs that was started here.
fn next_version(app: &App) -> Option<(String, Option<Option<f32>>, bool)> {
    let next = &app.state.next;
    if let Some(t) = &next.trouble {
        return Some((say::own_trouble(t), None, true));
    }
    if next.placed {
        return Some((tr("unpacking"), Some(None), false));
    }
    if let Some(w) = &next.working {
        return Some((status_words(&Status::Working(w.stage)), Some(part(&w.stage)), false));
    }
    let playing = app.state.running.values().any(Option::is_some);
    next.newer.as_ref().filter(|_| !next.ready && !playing).map(|r| (tr_with("update-title", &[("version", &r.version.to_string())]), None, false))
}

fn game(app: &mut App, ui: &mut Ui, port: &Port, at: Rect, page: egui::Vec2) {
    let c = p();
    let status = app.status(port);
    let (says, colour) = says(app, port, &status);
    let on = app.screen != Screen::Home && app.open() == port.id;
    let r = ui.interact(at, ui.scope_id().with(&port.id), Sense::click());
    let name = format!("{}, {says}", port.game);
    r.widget_info(|| WidgetInfo::selected(Role::Link, true, on, &name));
    if on {
        app.first = Some(r.id);
    }
    let t = hover(ui, &r);
    let painter = ui.painter().clone();
    mark(ui, at, on, t);
    let picture = Rect::from_center_size(pos2(at.left() + 32.0, at.center().y), vec2(44.0, 44.0));
    app.art.thumb(&painter, port, picture, 8);
    let left = picture.right() + 11.0;
    let room = at.right() - left - 5.0;
    line(&painter, pos2(left, at.center().y - 10.0), room, &port.game, medium(15.0), if on { c.text } else { mix(c.dim, c.text, 0.35 + 0.65 * t) });
    painter.circle_filled(pos2(left + 4.0, at.center().y + 12.0), 3.5, colour);
    line(&painter, pos2(left + 15.0, at.center().y + 12.0), room - 15.0, &says, regular(14.0), c.dim);
    if let Status::Working(stage) = &status {
        progress(ui, Rect::from_min_size(pos2(left, at.bottom() - 7.0), vec2(room, 3.0)), part(stage));
    }
    focus_ring(ui, &r, at, ROUND);
    let came = came(ui, &r);
    if on {
        return;
    }
    if r.hovered() || r.has_focus() {
        // Its page is likely next, so its picture is fetched already.
        app.art.expect(ui.ctx(), port, Use::Page, super::game::picture(page, port, &status, app.state.installed(&port.id).is_some()));
    }
    if r.clicked() || came {
        app.choose(&port.id);
    }
}
