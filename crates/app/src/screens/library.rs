//! The library: at the left of the open page the ways to Home and to all games, and the installed ones below them. It
//! can be closed, and then the page has the whole window. In a narrow window it lies over the page instead.

use egui::accesskit::Role;
use egui::emath::easing::cubic_in_out;
use egui::text::LayoutJob;
use egui::{Align, Align2, Area, Color32, CornerRadius, Id, Layout, Mesh, Modal, Rect, Response, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2};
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
/// The lines of Home and All Games, and a game's with the space to the next one.
const LINE: f32 = 46.0;
const ITEM: f32 = 54.0;
const NEXT: f32 = 2.0;
const ROUND: u8 = 10;
/// The name and the state under a game's picture, where it is a card.
pub const UNDER: f32 = 50.0;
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
    match app.screen {
        Screen::Home => super::home::show(app, &mut beside),
        Screen::All => super::all::show(app, &mut beside),
        _ => {
            let id = app.open();
            super::game::show(app, &mut beside, &id);
        }
    }
    fetch_ahead(app, ui.ctx(), page.size());
    if app.over {
        over_the_page(app, ui, all);
    }
}

/// Makes the other pages' pictures while nothing else is to do, so each has its own the moment it is opened. First
/// those of the two pages everybody comes to, then the games' own, and of these the ones in the list first.
fn fetch_ahead(app: &mut App, ctx: &egui::Context, page: egui::Vec2) {
    // The memory is the game's while one runs.
    if app.state.running.is_empty() {
        let mut all = super::home::pictures(app, page);
        all.extend(super::all::pictures(app, page));
        let (there, others): (Vec<_>, Vec<_>) = app.engine.ports().iter().partition(|p| listed(app, p));
        all.extend(there.into_iter().chain(others).map(|p| (p.id.clone(), Use::Page, super::game::picture(page, p, &app.status(p), app.state.installed(&p.id).is_some()))));
        app.art.ahead(ctx, page, all.iter().filter_map(|(id, as_, size)| Some((app.engine.port(id)?, *as_, *size))));
    }
}

/// The games by their names, where an article at the beginning doesn't count.
pub fn by_name(all: &[Port]) -> Vec<&Port> {
    let mut all: Vec<&Port> = all.iter().collect();
    all.sort_by_cached_key(|p| {
        let name = p.game.to_lowercase();
        name.strip_prefix("the ").map(str::to_owned).unwrap_or(name)
    });
    all
}

/// Whether a game is in the list: it is there, or is about to be, or something about it has to be said.
fn listed(app: &App, port: &Port) -> bool {
    app.state.installed(&port.id).is_some() || app.state.jobs.contains_key(&port.id) || app.state.troubles.contains_key(&port.id)
}

/// What a controller's View does.
pub fn open_or_close(app: &mut App, ctx: &egui::Context) {
    if app.closed < 0.5 { app.keep_library(false) } else { open(app, ctx) }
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
    let ground = mix(c.ground, c.raised, if c.dark { 0.55 } else { 0.75 });
    ui.painter().rect_filled(at, 0, ground);
    ui.painter().vline(at.right() - 0.5, at.y_range(), Stroke::new(1.0, c.line));

    let top = Rect::from_min_max(at.min + vec2(24.0, 18.0), pos2(at.right() - 12.0, at.top() + 60.0));
    ui.scope_builder(UiBuilder::new().max_rect(top).layout(Layout::left_to_right(Align::Center)), |ui| {
        words(ui, &tr("library"), bold(21.0), c.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = icon_button(ui, icons::SIDEBAR, &tr("close-library"));
            walked(ui, &close);
            if close.clicked() {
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
    let engine = app.engine.clone();
    let there: Vec<&Port> = by_name(engine.ports()).into_iter().filter(|p| listed(app, p)).collect();
    let open = (app.screen == Screen::Games).then(|| app.open());
    let home = Rect::from_min_size(pos2(at.left() + 10.0, at.top() + 72.0), vec2(WIDE - 21.0, LINE));
    if page_line(app, &ui, home, icons::HOUSE, "home", None, app.screen == Screen::Home) {
        app.go_home();
    }
    // A game that isn't in the list is one of those on this page.
    let elsewhere = open.as_ref().is_some_and(|id| !there.iter().any(|p| p.id == *id));
    let all = home.translate(vec2(0.0, LINE + NEXT));
    if page_line(app, &ui, all, icons::GRID, "all-games", Some(engine.ports().len()), app.screen == Screen::All || elsewhere) {
        app.go_all();
    }
    let games = Rect::from_min_max(pos2(at.left() + 10.0, all.bottom() + 8.0), pos2(at.right() - 11.0, if next.is_some() { above.top() } else { settings.top() } - 8.0));
    let shown = ui.scope_builder(UiBuilder::new().max_rect(games), |ui| {
        egui::ScrollArea::vertical().id_salt("games").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = NEXT;
            if !there.is_empty() {
                let (at, _) = ui.allocate_exact_size(vec2(games.width(), 32.0), Sense::hover());
                let installed = there.iter().filter(|p| app.state.installed(&p.id).is_some()).count();
                heading(ui, at, &tr("installed"), installed);
            }
            for port in &there {
                let (at, _) = ui.allocate_exact_size(vec2(games.width(), ITEM), Sense::hover());
                game(app, ui, port, at, page, open.as_deref() == Some(port.id.as_str()));
            }
        })
    });
    let shown = shown.inner;
    if shown.content_size.y - shown.state.clamped_offset().y > shown.inner_rect.height() + 1.0 {
        fade_out(&ui, games, ground);
    }

    if let Some((says, part, bad)) = next {
        let r = ui.interact(above, ui.scope_id().with("next-version"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &says));
        walked(&ui, &r);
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

/// The way to a page that isn't a game's, above the games, with how many are on it. `on`: it is marked as the open one.
/// Says whether it is to be opened, also when it is open already, which then begins anew.
fn page_line(app: &mut App, ui: &Ui, at: Rect, picture: &str, name: &str, count: Option<usize>, on: bool) -> bool {
    let c = p();
    let r = ui.interact(at, ui.scope_id().with(name), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Link, true, on, tr(name)));
    if on {
        app.first = Some(r.id);
    }
    let t = hover(ui, &r);
    mark(ui, at, on, t);
    let colour = if on { c.text } else { mix(c.dim, c.text, 0.35 + 0.65 * t) };
    // In line with the pictures and the names of the games.
    ui.painter().text(pos2(at.left() + 32.0, at.center().y), Align2::CENTER_CENTER, picture, icon(22.0), colour);
    ui.painter().text(pos2(at.left() + 65.0, at.center().y), Align2::LEFT_CENTER, tr(name), medium(15.0), colour);
    if let Some(n) = count {
        ui.painter().text(pos2(at.right() - 14.0, at.center().y), Align2::RIGHT_CENTER, n.to_string(), regular(14.0), c.dim);
    }
    focus_ring(ui, &r, at, ROUND);
    let came = came(ui, &r, on);
    if r.clicked() {
        // Over the page it has done its part, also when that page is open already.
        app.over = false;
    }
    r.clicked() || came
}

/// The name over the games, and how many there are. While the very first one is still on its way it has no number yet.
fn heading(ui: &Ui, at: Rect, name: &str, count: usize) {
    let c = p();
    let text = |x: f32, side: Align2, words: String, font| _ = ui.painter().text(pos2(x, at.center().y), side, words, font, c.dim);
    text(at.left() + 14.0, Align2::LEFT_CENTER, name.to_owned(), medium(13.5));
    let says = if count > 0 {
        text(at.right() - 14.0, Align2::RIGHT_CENTER, count.to_string(), regular(13.5));
        format!("{name}, {count}")
    } else {
        name.to_owned()
    };
    ui.interact(at, ui.scope_id().with("heading"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, &says));
}

/// The list goes over into its ground where it goes on below.
fn fade_out(ui: &Ui, at: Rect, ground: Color32) {
    const SOFT: f32 = 30.0;
    let mut m = Mesh::default();
    for (y, colour) in [(at.bottom() - SOFT, Color32::TRANSPARENT), (at.bottom(), ground)] {
        for x in [at.left() - 4.0, at.right()] {
            m.colored_vertex(pos2(x, y), colour);
        }
    }
    m.indices.extend([0, 1, 2, 1, 3, 2]);
    ui.painter().add(egui::Shape::mesh(m));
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

/// Notes that the keys are at something of the library. Gives what they were at the last time, and whether that was
/// just now.
fn walked(ui: &Ui, r: &Response) -> Option<(Id, bool)> {
    r.has_focus().then(|| {
        let now = ui.ctx().cumulative_pass_nr();
        let (when, last) = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(Id::unique("walked-to"), (0, Id::NULL)), (now, r.id)));
        (last, when + 1 >= now)
    })
}

/// Whether the keys have just come to a line of the library, which opens it as a click does. The window library
/// moves the mark after everything is drawn, so it can't be asked. From the page they come to the open line first,
/// whichever is nearest. Otherwise a step to the left would open another page.
fn came(ui: &Ui, r: &Response, on: bool) -> bool {
    let open = Id::unique("open-line");
    if on {
        ui.data_mut(|d| d.insert_temp(open, r.id));
    }
    let Some((last, just)) = walked(ui, r) else { return false };
    if on || just && last == r.id || !keys_in_use(ui.ctx()) {
        return false;
    }
    let open = ui.data(|d| d.get_temp::<Id>(open)).filter(|id| !just && ui.ctx().read_response(*id).is_some());
    if let Some(id) = open {
        ui.memory_mut(|m| m.request_focus(id));
        ui.ctx().request_discard("the keys come to the open one");
    }
    open.is_none()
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
    walked(ui, &r);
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

fn game(app: &mut App, ui: &mut Ui, port: &Port, at: Rect, page: egui::Vec2, on: bool) {
    let c = p();
    let status = app.status(port);
    let (says, colour) = says(app, port, &status);
    let r = ui.interact(at, ui.scope_id().with(&port.id), Sense::click());
    let name = format!("{}, {says}", port.game);
    r.widget_info(|| WidgetInfo::selected(Role::Link, true, on, &name));
    if on {
        app.first = Some(r.id);
    }
    // One that was opened elsewhere may be out of sight.
    if on && ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or(Id::unique("in-sight"), Id::NULL), r.id)) != r.id {
        ui.scroll_to_rect(at.expand(6.0), None);
    }
    let t = hover(ui, &r);
    let painter = ui.painter().clone();
    mark(ui, at, on, t);
    let picture = Rect::from_center_size(pos2(at.left() + 32.0, at.center().y), vec2(42.0, 42.0));
    app.art.thumb(&painter, port, picture, 8);
    let left = picture.right() + 11.0;
    let room = at.right() - left - 5.0;
    line(&painter, pos2(left, at.center().y - 10.0), room, &port.game, medium(15.0), if on { c.text } else { mix(c.dim, c.text, 0.35 + 0.65 * t) });
    painter.circle_filled(pos2(left + 4.0, at.center().y + 12.0), 3.5, colour);
    line(&painter, pos2(left + 15.0, at.center().y + 12.0), room - 15.0, &says, regular(14.0), c.dim);
    if let Status::Working(stage) = &status {
        progress(ui, Rect::from_min_size(pos2(left, at.bottom() - 5.0), vec2(room, 3.0)), part(stage));
    }
    focus_ring(ui, &r, at, ROUND);
    let came = came(ui, &r, on);
    if r.clicked() {
        app.over = false;
    }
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

/// A game with its picture, its name under it and how it is. `before` is said before its name to a screen reader. On
/// the page with all games those that aren't there are a little darker. `page` is the size of the page it is on.
pub fn card(app: &mut App, ui: &Ui, port: &Port, at: Rect, as_: Use, before: &str, page: egui::Vec2) -> Response {
    let c = p();
    let status = app.status(port);
    let (says, colour) = says(app, port, &status);
    let r = ui.interact(at.with_max_y(at.bottom() + UNDER), ui.scope_id().with(("card", &port.id)), Sense::click());
    let name = format!("{before}{}, {says}", port.game);
    r.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
    if ui.is_rect_visible(r.rect) {
        let t = hover(ui, &r);
        let light = if as_ == Use::Tile && app.state.installed(&port.id).is_none() { egui::lerp(if c.dark { 0.72 } else { 0.88 }..=1.0, t) } else { 1.0 };
        app.art.port(ui.painter(), port, port.art.picture.as_ref(), as_, at, 12, 1.0 + 0.04 * t, light);
        if !app.art.by_processor {
            ui.painter().rect_stroke(at, 12, Stroke::new(1.0, c.line.gamma_multiply(0.8)), StrokeKind::Inside);
        }
        line(ui.painter(), pos2(at.left(), at.bottom() + 19.0), at.width(), &port.game, medium(15.0), c.text);
        ui.painter().circle_filled(pos2(at.left() + 4.0, at.bottom() + 40.0), 3.5, colour);
        line(ui.painter(), pos2(at.left() + 15.0, at.bottom() + 40.0), at.width() - 15.0, &says, regular(14.0), c.dim);
        if let Status::Working(stage) = &status {
            progress(ui, Rect::from_min_max(pos2(at.left() + 12.0, at.bottom() - 12.0), pos2(at.right() - 12.0, at.bottom() - 8.0)), part(stage));
        }
    }
    if r.hovered() || r.has_focus() {
        // Its page is likely next, as in the list.
        app.art.expect(ui.ctx(), port, Use::Page, super::game::picture(page, port, &status, app.state.installed(&port.id).is_some()));
    }
    focus_ring(ui, &r, at, 12);
    r
}
