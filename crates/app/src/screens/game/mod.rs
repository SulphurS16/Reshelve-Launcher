//! A game's page. On top a real picture of it with its name and its buttons, below that its four
//! parts. The picture goes over into the page in the dark look and ends in a clear edge in the light
//! one, where it would turn grey on the way.

mod achievements;
pub mod keys;
mod overview;
pub mod own;
mod saves;
mod settings;

use std::time::Duration;

use egui::{Align, Color32, Id, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use launcher_core::catalog::{GameKind, Port};
use launcher_core::game_files::Own;
use launcher_core::install::{Stage, newest_log};
use launcher_core::star::Star;
use launcher_core::text::{tr, tr_with};
use launcher_core::trouble::Trouble;

use launcher_pad::Button as Press;

use crate::app::{App, Ask, Status, part, status_words};
use crate::art::{Use, shade, smooth};
use crate::icons;
use crate::say;
use crate::screens::library;
use crate::theme::{EDGE, ON_PICTURE, bold, icon_full, medium, p, regular};
use crate::widgets::{Button, Kind, icon_button, menu, menu_item, progress, tab, text, words};

/// The parts of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Overview,
    Settings,
    Achievements,
    Saves,
}

impl Tab {
    fn name(self) -> String {
        tr(match self {
            Tab::Overview => "overview",
            Tab::Settings => "settings",
            Tab::Achievements => "achievements",
            Tab::Saves => "saves",
        })
    }

    /// The parts a port has something for.
    fn all(port: &Port) -> Vec<Tab> {
        let more = [(port.settings.is_some(), Tab::Settings), (port.achievements.is_some(), Tab::Achievements), (port.saves.is_some(), Tab::Saves)];
        std::iter::once(Tab::Overview).chain(more.into_iter().filter(|(has, _)| *has).map(|(_, t)| t)).collect()
    }
}

/// The line with the parts' names, in its place and when it stays at the top of the window.
const BAR: f32 = 50.0;
const STUCK: f32 = 60.0;
/// How far the picture goes on under what is below it, in the dark look.
const SPILL: f32 = 70.0;
/// No wider than this, however wide the window is.
const WIDEST: f32 = 1560.0;
/// The space over and under a part.
const ABOVE: f32 = 24.0;
const BELOW: f32 = 24.0;
/// How long the GitHub button takes to open out, and how long it waits first, so the player sees it.
const OPENS: f32 = 0.45;
const WAITS: f64 = 0.6;

/// The space beside a page's content.
pub fn edge(window: f32) -> f32 {
    ((window - WIDEST) / 2.0).max(EDGE)
}

/// How high the top of a page is, with the line of the parts' names. `there`: the port is installed.
fn head(window: egui::Vec2, status: &Status, there: bool) -> f32 {
    let high = window.y;
    match status {
        // There is nothing else to show yet, so the picture has it all.
        Status::Coming => high,
        _ if there => {
            // What the overview leaves over, so all of it fits into the window where that can be.
            let left = high - ABOVE - overview::height(window.x - 2.0 * edge(window.x)) - BELOW;
            left.clamp(high * 0.42, high * 0.6).clamp(290.0, 760.0).round()
        }
        _ => (high * 0.62).clamp(300.0, 760.0).round(),
    }
}

/// How much of it the line of the parts' names takes. Without more than one part there is none.
fn bar(port: &Port, there: bool) -> f32 {
    if there && Tab::all(port).len() > 1 { BAR } else { 0.0 }
}

/// The size a port's picture has on its page in a window of this size.
pub fn picture(window: egui::Vec2, port: &Port, status: &Status, there: bool) -> egui::Vec2 {
    let head = head(window, status, there);
    vec2(window.x, match (p().dark, status) {
        (_, Status::Coming) => head,
        (true, _) => head + SPILL,
        (false, _) => head - bar(port, there),
    })
}

pub fn show(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(port) = app.engine.as_installed(id) else { return };
    let status = app.status(&port);
    let there = app.state.installed(id).is_some();
    ask_ahead(app, &port, &status);
    let window = ui.max_rect();
    let edge = edge(window.width());
    let tabs = if there { Tab::all(&port) } else { Vec::new() };
    if !tabs.contains(&app.tab) {
        app.tab = Tab::Overview;
    }
    buttons(app, ui.ctx(), &port, &status, &tabs);
    let bar = bar(&port, there);
    let head = head(window.size(), &status, there);

    let mut area = egui::ScrollArea::vertical().id_salt(("page", id)).auto_shrink(false);
    if let Some(y) = app.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let shown = area.show(ui, |ui| {
        let (top, _) = ui.allocate_exact_size(vec2(window.width(), head), Sense::hover());
        let clip = ui.clip_rect();
        let place = Rect::from_min_max(pos2(top.left(), top.bottom() - bar), top.max);
        // Scrolled past its place, the line with the parts stays at the top of the window.
        let stuck = bar > 0.0 && place.top() < clip.top();
        // These are placed freely, and the page goes on below them as if they weren't there.
        let mut free = ui.new_child(UiBuilder::new().max_rect(clip.union(top)).id_salt("top"));
        let below = if stuck {
            let at = Rect::from_min_size(clip.min, vec2(clip.width(), STUCK));
            ui.painter().rect_filled(at, 0, p().ground);
            parts(app, &mut free, &port, &status, &tabs, at, edge, true);
            at.bottom()
        } else {
            if top.bottom() > clip.top() {
                let picture = Rect::from_min_size(top.min, picture(window.size(), &port, &status, there));
                header(app, &mut free, &port, &status, top, picture, bar, edge);
            }
            if bar > 0.0 {
                parts(app, &mut free, &port, &status, &tabs, place, edge, false);
            }
            clip.top()
        };
        if status == Status::Coming {
            return;
        }
        ui.add_space(ABOVE);
        ui.horizontal(|ui| {
            ui.add_space(edge);
            ui.vertical(|ui| {
                ui.set_width(window.width() - 2.0 * edge);
                // What is scrolled under the line can't be seen or pressed.
                ui.set_clip_rect(clip.with_min_y(below));
                if let Status::Working(stage) = &status {
                    working(app, ui, &port, stage);
                }
                if let Some(t) = app.state.troubles.get(&port.id).cloned() {
                    trouble(app, ui, &port, &t, &status);
                }
                match app.tab {
                    Tab::Overview => overview::show(app, ui, &port, there),
                    Tab::Settings => settings::show(app, ui, &port, &status),
                    Tab::Achievements => achievements::show(app, ui, &port),
                    Tab::Saves => saves::show(app, ui, &port, &status),
                }
                ui.add_space(BELOW);
            });
        });
    });
    app.scrolled = (shown.state.clamped_offset().y, head - bar);
}

/// Asks a game's port whether there are shaders to prepare, so that Play needs no time for it. Asking makes
/// nothing.
pub fn ask_ahead(app: &App, port: &Port, status: &Status) {
    if *status == Status::Ready && ready(app, port) && !app.state.shaders.contains_key(&port.id) && app.state.known.contains_key(&port.id) {
        app.engine.look_at_shaders(&port.id);
    }
}

/// What a controller's Start and View do for the game that a page shows large.
pub fn common(app: &mut App, ctx: &egui::Context, b: Press, port: &Port, status: &Status) {
    match b {
        Press::Start if *status == Status::Ready && ready(app, port) => app.engine.play(&port.id, false),
        Press::Start if *status == Status::Ready => choose_game(app, port),
        Press::Start if *status == Status::NotInstalled => app.ask_install(port),
        Press::Back => {
            let open = app.closed < 0.5;
            if open { app.keep_library(false) } else { library::open(app, ctx) }
        }
        _ => {}
    }
}

/// What a controller's other buttons do here.
fn buttons(app: &mut App, ctx: &egui::Context, port: &Port, status: &Status, tabs: &[Tab]) {
    for b in std::mem::take(&mut app.wishes) {
        let step = |now: usize, all: usize, on: bool| if on { (now + 1) % all } else { (now + all - 1) % all };
        match b {
            Press::LeftShoulder | Press::RightShoulder if tabs.len() > 1 => {
                let now = tabs.iter().position(|t| *t == app.tab).unwrap_or(0);
                app.open_tab(tabs[step(now, tabs.len(), b == Press::RightShoulder)]);
                app.show_tab = true;
            }
            Press::LeftTrigger | Press::RightTrigger if app.tab == Tab::Settings => {
                let all = settings::names(port);
                let now = all.iter().position(|(id, _)| *id == app.page).unwrap_or(0);
                app.page.clone_from(&all[step(now, all.len(), b == Press::RightTrigger)].0);
                app.new_part();
            }
            b => common(app, ctx, b, port, status),
        }
    }
    let by = std::mem::take(&mut app.pad_scroll);
    if by != 0.0 {
        app.scroll_to = Some((app.scrolled.0 + by * 22.0).max(0.0));
    }
}

/// The names of the parts. Stuck to the top of the window it also has the way to the library and Play.
#[expect(clippy::too_many_arguments)]
fn parts(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, tabs: &[Tab], at: Rect, edge: f32, stuck: bool) {
    let c = p();
    let mut x = at.left() + edge;
    if stuck {
        if app.closed > 0.0 {
            ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(pos2(x - 12.0, at.top() + 9.0), vec2(42.0, 42.0))), |ui| {
                ui.multiply_opacity(app.closed);
                if icon_button(ui, icons::SIDEBAR, &tr("open-library")).clicked() {
                    library::open(app, ui.ctx());
                }
            });
            x += 50.0 * app.closed;
        }
        let play = Rect::from_min_max(pos2(at.right() - edge - 400.0, at.top()), pos2(at.right() - edge, at.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(play).layout(Layout::right_to_left(Align::Center)), |ui| main_button(app, ui, port, status, false));
    }
    for t in tabs {
        let name = t.name();
        let wide = ui.painter().layout_no_wrap(name.clone(), medium(16.0), c.text).size().x;
        let place = Rect::from_min_size(pos2(x, at.top()), vec2(wide, at.height()));
        x += wide + 32.0;
        let r = tab(ui, place, &name, *t == app.tab);
        if r.clicked() && *t != app.tab {
            app.open_tab(*t);
        }
        // Reached by the controller's shoulders, the way on is down from its name.
        if *t == app.tab && std::mem::take(&mut app.show_tab) {
            r.request_focus();
        }
    }
    let line = if stuck { at.x_range() } else { (at.left() + edge..=at.right() - edge).into() };
    // Under the mark of the open part, which is drawn over it.
    ui.painter().hline(line, at.bottom() - 0.5, Stroke::new(1.0, c.line));
}

#[expect(clippy::too_many_arguments)]
fn header(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, rect: Rect, picture: Rect, bar: f32, edge: f32) {
    let c = p();
    let coming = *status == Status::Coming;
    let painter = ui.painter().clone();
    app.art.port(&painter, port, port.art.picture.as_ref(), Use::Page, picture, 0, 1.0);
    // Darker where the words are, and into the page's own ground where the picture ends.
    let night = if c.dark { c.ground } else { Color32::from_rgb(9, 11, 15) };
    let (from, most) = if c.dark && !coming { (0.40, 1.0) } else { (0.45, 0.78) };
    shade(&painter, picture, night, |u, v| {
        let down = most * smooth(from, 0.98, v);
        let left = 0.74 * (1.0 - smooth(0.05, 0.72, u)) * smooth(0.08, 0.62, v);
        1.0 - (1.0 - down) * (1.0 - left)
    });

    library::way_back(app, ui, rect);

    // From the bottom up, so a higher window shows more of the picture.
    let (left, right) = (rect.left() + edge, rect.right() - edge);
    let mut y = rect.bottom() - bar - if bar > 0.0 { 20.0 } else { 34.0 };
    let line = |y: &mut f32, height: f32, gap: f32| {
        let at = Rect::from_min_max(pos2(left, *y - height), pos2(right, *y));
        *y -= height + gap;
        at
    };
    let buttons = (!coming).then(|| line(&mut y, 50.0, 20.0));
    let about = line(&mut y, 22.0, 3.0);
    let size = if rect.width() > 900.0 { 42.0 } else { 34.0 };
    let name = line(&mut y, size * 1.2, 0.0);
    ui.scope_builder(UiBuilder::new().max_rect(name), |ui| words(ui, &port.game, bold(size), Color32::from_rgb(244, 245, 248)));
    let said = match app.state.installed(&port.id) {
        Some(i) => format!("{} {}", port.port, i.version),
        None => match app.state.remotes.get(&port.id).filter(|_| *status == Status::NotInstalled) {
            Some(r) => format!("{} {}", port.port, r.version),
            None => format!("{} \u{b7} {}", port.port, status_words(status)),
        },
    };
    ui.scope_builder(UiBuilder::new().max_rect(about), |ui| words(ui, &said, regular(16.0), Color32::from_rgb(200, 205, 214)));
    if let Some(at) = buttons {
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = GAPS[0];
            let start = ui.cursor().left();
            main_button(app, ui, port, status, true);
            let fit = fit(app, ui, port, status);
            if ui.cursor().left() > start {
                ui.add_space(fit.gap - GAPS[0]);
            }
            ui.spacing_mut().item_spacing.x = fit.gap;
            logs_button(app, ui, port, fit.logs);
            update_button(app, ui, port, status);
            if fit.prepare {
                prepare_button(app, ui, port);
            }
            links(app, ui, port, status);
            if app.state.installed(&port.id).is_some() {
                more(app, ui, port, status);
            }
        });
    }
}

/// Whether the player's copy of the game is there. Until that is known, it is taken to be.
fn ready(app: &App, port: &Port) -> bool {
    app.state.known.get(&port.id).is_none_or(|k| k.own.ready())
}

/// The one thing a player most likely wants. Big on the picture, small in the line at the top.
pub fn main_button(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, big: bool) {
    let button = |label: &str, kind: Kind, icon: &str, ui: &mut Ui| {
        let b = Button::new(label, kind);
        let b = if icon.is_empty() { b } else { b.icon(icon) };
        (if big { b.big() } else { b }).show(ui)
    };
    let ready = ready(app, port);
    let main = match status {
        Status::Ready if ready => {
            // It takes a moment until the port has said whether its shaders are made.
            let waits = app.state.pressed.contains_key(&port.id) || app.state.starting.contains(&port.id);
            let play = button(&tr(if waits { "starting" } else { "play" }), Kind::Main, icons::PLAY, ui);
            if play.clicked() && !waits {
                app.engine.play(&port.id, false);
            }
            play
        }
        Status::Ready => {
            let choose = button(&tr("choose-game-folder"), Kind::Main, icons::FOLDER_OPEN, ui);
            if choose.clicked() {
                choose_game(app, port);
            }
            choose
        }
        Status::Running => {
            // Something to look at, not to press.
            let words = tr("running");
            let b = Button { big, ..Button::new(&words, if big { Kind::Glass } else { Kind::Plain }) };
            let (at, r) = ui.allocate_exact_size(b.size(ui) + vec2(16.0, 0.0), Sense::hover());
            let c = p();
            let (ground, text) = if big { (Color32::from_black_alpha(130), Color32::WHITE) } else { (c.raised, c.text) };
            ui.painter().rect_filled(at, crate::theme::BUTTON_RADIUS, ground);
            let font = if big { bold(17.0) } else { medium(15.0) };
            let galley = ui.painter().layout_no_wrap(words.clone(), font, text);
            let x = at.center().x - (galley.size().x - 18.0) / 2.0;
            ui.painter().circle_filled(pos2(x - 14.0, at.center().y), 4.5, Color32::from_rgb(98, 205, 143));
            ui.painter().galley(pos2(x, at.center().y - galley.size().y / 2.0), galley, text);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, &words));
            return;
        }
        Status::NotInstalled => {
            let word = if app.state.parts.contains_key(&port.id) { "resume" } else { "install" };
            let install = button(&tr(word), Kind::Main, icons::DOWNLOAD, ui);
            if install.clicked() {
                app.ask_install(port);
            }
            if Button::new(&tr("locate"), Kind::Glass).icon(icons::FOLDER_OPEN).big().show(ui).clicked() {
                let id = port.id.clone();
                crate::dialogs::folder(app, &app.settings.library(&app.places), move |app, folder| {
                    if let Err(t) = app.engine.locate(&id, &folder) {
                        app.engine.fail(&id, t);
                    }
                });
            }
            install
        }
        Status::Working(Stage::Downloading(..) | Stage::Starting | Stage::Checking | Stage::CheckingGame | Stage::Preparing(_) | Stage::FetchingDlss(..) | Stage::Moving(_) | Stage::Packing(_) | Stage::Spreading(_) | Stage::Waiting) => {
            let stop = button(&tr("stop"), Kind::Glass, "", ui);
            if stop.clicked() {
                app.engine.cancel(&port.id);
            }
            stop
        }
        Status::Working(_) | Status::Coming => return,
    };
    if big {
        // The library's entry comes first while there is a library. Without it the page of before may have left one.
        if app.closed >= 1.0 && !app.over { app.first = Some(main.id) } else { _ = app.first.get_or_insert(main.id) }
    }
}

pub fn choose_game(app: &mut App, port: &Port) {
    let from = match app.state.known.get(&port.id).map(|k| &k.own) {
        Some(Own::Here(p) | Own::Gone(p)) => p.clone(),
        _ => app.places.home.clone(),
    };
    let id = port.id.clone();
    crate::dialogs::folder(app, &from, move |app, folder| app.engine.choose_game(&id, &folder));
}

/// How the buttons behind Play are laid out: how far apart, whether Open Logs has its words or only its icon, and
/// whether Prepare Shaders is there.
struct Fit {
    gap: f32,
    logs: bool,
    prepare: bool,
}

/// How far apart the buttons are, and how far where that isn't enough room.
const GAPS: [f32; 2] = [10.0, 6.0];

/// What there is room for. The row moves closer together first. Then Open Logs says its words only once it is pointed
/// at, and so it does while the port asks for a star, which it only does where nothing went wrong. Prepare Shaders is the
/// last to go, as Play asks about them anyway. While a newer version waits it goes before those words, because that one
/// mostly wants shaders of its own.
fn fit(app: &App, ui: &Ui, port: &Port, status: &Status) -> Fit {
    let wide = |words: &str, icon: Option<&str>| {
        let b = Button::new(words, Kind::Glass).big();
        icon.map_or(b.size(ui), |i| b.icon(i).size(ui)).x
    };
    let (logs, prepare) = (wide(&tr("open-logs"), None), wide(&tr("prepare"), None));
    let update = waits(app, port, status).then(|| wide(&tr("update"), Some(icons::UPDATE)));
    let due = *status == Status::Ready && ready(app, port) && app.engine.unprepared(&port.id);
    let asks = asks_for_a_star(app, port, status) || ui.data(|d| d.get_temp(star_open(port))).unwrap_or(false);
    let star = if asks && !due { asking(&tr("ask-for-a-star")).size(ui).x - 50.0 } else { 0.0 };
    // GitHub, Discord, Support, Report a Bug and the small menu.
    let icons = 5.0;
    // Each brings a gap before it, and the one behind Play is there already.
    let there = ui.available_width() + GAPS[0];
    let fits = |f: &Fit| {
        let mut row = vec![if f.logs { logs } else { 50.0 }];
        row.extend(update);
        row.extend(f.prepare.then_some(prepare));
        row.iter().sum::<f32>() + icons * 50.0 + star + (row.len() as f32 + icons) * f.gap <= there
    };
    let ways = [(true, true), (false, true), (true, false), (false, false)].into_iter().filter(|&(logs, prepare)| !prepare || due && (logs || update.is_none()));
    let mut all = ways.flat_map(|(logs, prepare)| GAPS.map(|gap| Fit { gap, logs, prepare }));
    all.find(fits).unwrap_or(Fit { gap: GAPS[1], logs: false, prepare: false })
}

/// Right beside Play, as in the ports' own launchers, because every report needs the log.
fn logs_button(app: &mut App, ui: &mut Ui, port: &Port, in_words: bool) {
    if app.state.installed(&port.id).is_none() {
        return;
    }
    let words = tr("open-logs");
    let b = Button::new(&words, Kind::Glass).big();
    if (if in_words { b } else { b.only_icon(icons::LOGS) }).show(ui).clicked() {
        open_logs(app, ui.ctx(), port);
    }
}

/// Whether a newer version waits and can be put in place.
fn waits(app: &App, port: &Port, status: &Status) -> bool {
    *status == Status::Ready && app.state.newer(&port.id).is_some()
}

/// Beside Play while a newer version waits. What is new in it stands on the page.
pub fn update_button(app: &App, ui: &mut Ui, port: &Port, status: &Status) {
    if waits(app, port, status) && Button::new(&tr("update"), Kind::Glass).icon(icons::UPDATE).big().show(ui).clicked() {
        app.engine.update(&port.id);
    }
}

/// Beside Play while the shaders aren't made and there is room.
fn prepare_button(app: &App, ui: &mut Ui, port: &Port) {
    if Button::new(&tr("prepare"), Kind::Glass).big().show(ui).clicked() {
        app.engine.prepare(&port.id);
    }
}

/// GitHub, Discord, a way to support the ports, and a place to report a bug.
fn links(app: &App, ui: &mut Ui, port: &Port, status: &Status) {
    let pages = [(port.discord.clone(), tr("discord"), icons::DISCORD), (port.support.clone(), tr("support"), icons::HEART), (port.new_issue_page(), tr("report-a-bug"), icons::BUG)];
    if let Some(page) = port.github_page() {
        let more = usize::from(app.state.installed(&port.id).is_some());
        github(app, ui, port, status, &page, more + pages.iter().filter(|(page, ..)| page.is_some()).count());
    }
    for (page, name, icon) in pages {
        if let Some(page) = page
            && Button::new(&name, Kind::Glass).only_icon(icon).big().show(ui).clicked()
        {
            crate::open(&page);
        }
    }
}

/// Whether the player is asked for a star now. Only beside Play, and not while something is wrong.
fn asks_for_a_star(app: &App, port: &Port, status: &Status) -> bool {
    let star = app.state.times.stars.get(&port.id).copied().unwrap_or_default();
    star.asks && *status == Status::Ready && ready(app, port) && !app.state.troubles.contains_key(&port.id)
}

fn asking(words: &str) -> Button<'_> {
    Button { tint: Some(ON_PICTURE.accent), ..Button::new(words, Kind::Glass).icon(icons::STAR).big() }
}

/// Where it is noted that the button for it is still open, which goes on for a moment.
fn star_open(port: &Port) -> Id {
    Id::unique(("star-open", &port.id))
}

/// The way to the port's page on GitHub, with so many icons `after` it. Once the player has had the time
/// to like the port, it opens out and asks for a star there.
fn github(app: &App, ui: &mut Ui, port: &Port, status: &Status, page: &str, after: usize) {
    let star = app.state.times.stars.get(&port.id).copied().unwrap_or_default();
    let words = tr("ask-for-a-star");
    let asking = asking(&words);
    let row = vec2(asking.size(ui).x + after as f32 * (50.0 + ui.spacing().item_spacing.x), 50.0);
    let wanted = asks_for_a_star(app, port, status) && row.x <= ui.available_width();

    // Every session has a movement of its own, because the launcher may have been out of sight in the
    // middle of the last one. Seen before, it is open from the start.
    let id = Id::unique(("star", &port.id, app.state.times.sessions(&port.id).len()));
    let now = ui.input(|i| i.time);
    let (since, was) = ui.data_mut(|d| *d.get_temp_mut_or(id, (now, wanted && star.seen)));
    let left = since + WAITS - now;
    if wanted != was && left > 0.0 {
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
    }
    // Nothing moves under the mouse.
    let held = left > 0.0 || ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, row));
    let opens = if held { was } else { wanted };
    ui.data_mut(|d| d.insert_temp(id, (since, opens)));
    let open = ui.ctx().animate_bool_with_time_and_easing(id, opens, OPENS, egui::emath::easing::cubic_in_out);
    ui.data_mut(|d| d.insert_temp(star_open(port), open > 0.0));

    let button = asking.out_of(ui, icons::GITHUB, "GitHub", open);
    if button.clicked() {
        crate::open(page);
        if star.asks {
            app.engine.star(&port.id, Star::answered);
        }
    } else if open == 1.0 && star.asks && !star.seen && ui.is_rect_visible(button.rect) && ui.input(|i| i.focused) {
        app.engine.star(&port.id, |s| s.seen = true);
    }
}

/// What a player needs now and then.
fn more(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    let button = Button::new(&tr("more"), Kind::Glass).only_icon(icons::DOTS).big().show(ui);
    menu(ui, &button, 280.0, |ui, start| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let c = p();
        let Some(i) = app.state.installed(&port.id).cloned() else { return };
        let known = app.state.known.get(&port.id).cloned().unwrap_or_default();
        let size = app.state.sizes.get(&port.id).map(|s| say::size(*s)).unwrap_or_default();
        if menu_item(ui, icons::FOLDER_OPEN, &tr("open-folder"), &size, c.text, start) {
            crate::open_folder(&i.folder);
        }
        if *status == Status::Ready && known.own.ready() && port.starts().is_some_and(|s| s.safe_mode.is_some()) && menu_item(ui, icons::SHIELD, &tr("safe-mode"), "", c.text, false) {
            app.engine.play(&port.id, true);
        }
        if let Some(v) = known.before.as_ref().filter(|_| *status == Status::Ready)
            && menu_item(ui, icons::ARROW_BACK, &tr_with("go-back", &[("version", &v.to_string())]), "", c.text, false)
        {
            app.engine.go_back(&port.id);
        }
        ui.add_space(5.0);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, c.line));
        ui.add_space(6.0);
        if menu_item(ui, icons::TRASH, &tr("uninstall"), "", c.bad, false) {
            app.ask = Some(Ask::Uninstall { id: port.id.clone(), with_saves: false });
        }
    });
}

/// The log of the game's last session.
fn last_log(app: &App, port: &Port) -> Option<std::path::PathBuf> {
    newest_log(port, app.state.known.get(&port.id)?.at.as_ref()?)
}

/// Opens the folder with the log of the game's last session and marks it there, so it can go into a report as it is.
fn open_logs(app: &mut App, ctx: &egui::Context, port: &Port) {
    match last_log(app, port) {
        Some(log) => crate::show_file(&log),
        None => app.say(ctx, tr("no-logs"), false),
    }
}

fn working(app: &App, ui: &mut Ui, port: &Port, stage: &Stage) {
    let c = p();
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width().min(760.0), 8.0), Sense::hover());
    progress(ui, line, part(stage));
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        words(ui, &status_words(&Status::Working(*stage)), medium(15.0), c.text);
        if let Stage::Downloading(done, all) | Stage::FetchingDlss(done, all) = stage
            && *all > 0
        {
            let mut more = tr_with("downloaded", &[("done", &say::size(*done)), ("total", &say::size(*all))]);
            let speed = app.state.jobs.get(&port.id).map_or(0.0, |j| j.speed);
            if speed > 0.0 {
                more = format!("{more} \u{b7} {}", tr_with("a-second", &[("size", &say::size(speed as u64))]));
            }
            words(ui, &more, regular(15.0), c.dim);
        }
    });
    ui.add_space(26.0);
}

fn trouble(app: &mut App, ui: &mut Ui, port: &Port, t: &Trouble, status: &Status) {
    let c = p();
    // The buttons come right behind the words, which go on below where they are many.
    let says = say::trouble(t, port);
    let logs = matches!(t, Trouble::Ended(_)) && last_log(app, port).is_some();
    // After an error one start without the player's settings may help. An update that lies apart can be named.
    let safe = matches!(t, Trouble::Ended(_)) && port.starts().is_some_and(|s| s.safe_mode.is_some()) && *status == Status::Ready;
    let apart = matches!(t, Trouble::Copy(_)) && app.state.known.get(&port.id).is_some_and(|k| k.apart.is_some());
    let gone = matches!(t, Trouble::SavesGone(_)) && port.keeps().is_some_and(|k| k.saves_setting.is_some());
    let more = if safe { tr("safe-mode") } else if gone { tr("choose") } else { tr("update-folder") };
    let (open, close) = (tr("open-logs"), tr("close"));
    let (open, more, close) = (Button::new(&open, Kind::Plain).icon(icons::LOGS), Button::new(&more, Kind::Plain).icon(if safe { icons::SHIELD } else { icons::FOLDER_OPEN }), Button::new(&close, Kind::Quiet));
    let gap = ui.spacing().item_spacing.x;
    let after = close.size(ui).x + gap + if logs { open.size(ui).x + gap } else { 0.0 } + if safe || apart || gone { more.size(ui).x + gap } else { 0.0 };
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        words(ui, icons::WARNING, icon_full(20.0), c.bad);
        let room = (ui.available_width() - after - gap).max(200.0);
        let wide = ui.painter().layout_no_wrap(says.clone(), medium(16.0), c.text).size().x;
        ui.scope(|ui| {
            ui.set_max_width(room.min(wide + 1.0));
            text(ui, &says, medium(16.0), c.text);
        });
        if logs && open.show(ui).clicked() {
            open_logs(app, ui.ctx(), port);
        }
        if (safe || apart || gone) && more.show(ui).clicked() {
            match t {
                _ if safe => app.engine.play(&port.id, true),
                Trouble::SavesGone(_) => {
                    app.engine.dismiss(&port.id);
                    saves::choose(app, port);
                }
                _ => own::choose_update(app, port),
            }
        }
        if close.show(ui).clicked() {
            app.engine.dismiss(&port.id);
        }
    });
    ui.add_space(20.0);
}

/// Whether the names of a game's trophies are locked with a key only the player has.
pub fn takes_key(port: &Port) -> bool {
    port.achievements.is_some() && port.console() == GameKind::Ps4
}

/// Why a part has nothing to show without the player's copy of the game.
fn without_copy(app: &App, port: &Port) -> String {
    match app.state.known.get(&port.id).map(|k| &k.own) {
        Some(Own::NotChosen) => tr("needs-game-folder"),
        Some(Own::Gone(_)) => tr("game-folder-gone"),
        _ => String::from("\u{2026}"),
    }
}

/// Words on the page while there is nothing better to show.
fn nothing(ui: &mut Ui, text: &str) {
    words(ui, text, regular(15.0), p().dim);
}
