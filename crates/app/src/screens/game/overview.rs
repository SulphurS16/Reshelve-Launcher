//! The first part: the play time, the latest achievements, what is new, and the player's screenshots.

use egui::text::LayoutJob;
use egui::{Align, Align2, Color32, FontId, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use launcher_core::achievements::Achievement;
use launcher_core::catalog::Port;
use launcher_core::news;
use launcher_core::text::{tr, tr_with};

use super::Tab;
use crate::app::{App, Ask};
use crate::art::Source;
use crate::icons;
use crate::say;
use crate::theme::{bold, icon_full, medium, p, regular};
use crate::widgets::{Button, Kind, card, focus_ring, hover, progress, words};

const GAP: f32 = 20.0;
const PAD: f32 = 20.0;
const HEIGHT: f32 = 150.0;
const LINE: f32 = 23.0;

/// The space between the cards and the screenshots, and the line with their name.
const BETWEEN: f32 = 22.0;
const NAME: f32 = 40.0;

/// Whether the three cards fit side by side.
fn together(width: f32) -> bool {
    width >= 860.0
}

/// How many screenshots are side by side, and the size of each.
fn row(width: f32) -> (usize, egui::Vec2) {
    let across = if width >= 900.0 { 4 } else if width >= 600.0 { 3 } else { 2 };
    let wide = (width - APART * (across - 1) as f32) / across as f32;
    (across, vec2(wide, (wide / 2.0).round()))
}
const APART: f32 = 16.0;

/// How high all of it is for a game that is played.
pub fn height(width: f32) -> f32 {
    let cards = if together(width) { HEIGHT } else { 2.0 * HEIGHT + GAP };
    cards + BETWEEN + NAME + row(width).1.y
}

pub fn show(app: &mut App, ui: &mut Ui, port: &Port, there: bool) {
    let width = ui.available_width();
    let changes = app.state.remotes.get(&port.id).map(|r| (r.version.to_string(), news::lines(&r.changes))).filter(|(_, l)| !l.is_empty());
    if !there {
        // Before it is installed, what it can do now says the most.
        if let Some((version, lines)) = changes {
            let width = width.min(760.0);
            let rows: usize = lines.iter().map(|l| point(ui, l, width - 2.0 * PAD - DOT, 2).rows.len()).sum::<usize>().min(8);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 2.0 * PAD + 26.0 + rows as f32 * LINE), Sense::hover());
            new_in(app, ui, port, rect, &version, &lines);
        }
        return;
    }
    let cards = 1 + usize::from(port.achievements.is_some()) + usize::from(changes.is_some());
    // Three side by side where they fit, the play time a little smaller than the others.
    let together = together(width) || cards < 3;
    let rows = if together { 1.0 } else { 2.0 };
    let (all, _) = ui.allocate_exact_size(vec2(width, rows * HEIGHT + (rows - 1.0) * GAP), Sense::hover());
    let across = if together { cards } else { 2 };
    let room = width - GAP * (across - 1) as f32;
    let first = room * [1.0, 1.0, 0.42, 0.27][across];
    let other = if across > 1 { (room - first) / (across - 1) as f32 } else { room };
    let mut x = all.left();
    let mut next = |wide: f32| {
        let r = Rect::from_min_size(pos2(x, all.top()), vec2(wide, HEIGHT));
        x += wide + GAP;
        r
    };
    played(app, ui, port, next(first));
    if port.achievements.is_some() {
        latest(app, ui, port, next(other));
    }
    if let Some((version, lines)) = changes {
        let rect = if together { next(other) } else { Rect::from_min_size(pos2(all.left(), all.bottom() - HEIGHT), vec2(width, HEIGHT)) };
        new_in(app, ui, port, rect, &version, &lines);
    }
    ui.add_space(BETWEEN);
    screenshots(app, ui, port);
}

/// One line of words that ends in dots where the room ends.
fn line(ui: &Ui, at: egui::Pos2, width: f32, text: &str, font: FontId, colour: Color32) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at, galley, colour);
}

fn title(ui: &Ui, rect: Rect, text: &str) {
    ui.painter().text(rect.min + vec2(PAD, PAD - 2.0), Align2::LEFT_TOP, text, medium(14.0), p().dim);
}

fn played(app: &mut App, ui: &Ui, port: &Port, rect: Rect) {
    let c = p();
    let (total, last) = (app.state.times.total(&port.id), app.state.times.last(&port.id));
    let name = last.map_or_else(|| format!("{}, {}", tr("play-time"), tr("not-played")), |l| format!("{}, {}, {}", tr("play-time"), say::duration(total), say::last_played(l)));
    let r = card(ui, rect, &name, if last.is_some() { Sense::click() } else { Sense::hover() });
    title(ui, rect, &tr("play-time"));
    let (left, width) = (rect.left() + PAD, rect.width() - 2.0 * PAD);
    match last {
        Some(last) => {
            // Words need more room than numbers.
            let time = say::duration(total);
            let fits = |size: f32| ui.painter().layout_no_wrap(time.clone(), bold(size), c.text).size().x <= width;
            let size = [30.0, 25.0, 21.0].into_iter().find(|s| fits(*s)).unwrap_or(17.0);
            line(ui, pos2(left, rect.top() + 46.0 + (30.0 - size) * 0.6), width, &time, bold(size), c.text);
            line(ui, pos2(left, rect.top() + 94.0), width, &say::last_played(last), regular(15.0), c.dim);
        }
        None => line(ui, pos2(left, rect.top() + 50.0), width, &tr("not-played"), medium(17.0), c.text),
    }
    if r.clicked() {
        app.ask = Some(Ask::Sessions { id: port.id.clone() });
    }
}

fn latest(app: &mut App, ui: &Ui, port: &Port, rect: Rect) {
    let c = p();
    let Some(all) = app.state.known.get(&port.id).and_then(|k| k.achievements.clone()) else {
        card(ui, rect, &tr("achievements"), Sense::hover());
        title(ui, rect, &tr("achievements"));
        let mut job = LayoutJob::simple(super::without_copy(app, port), regular(15.0), c.dim, rect.width() - 2.0 * PAD);
        job.wrap.max_rows = 3;
        let words = ui.painter().layout_job(job);
        ui.painter().galley(rect.min + vec2(PAD, 48.0), words, c.dim);
        return;
    };
    let (some, count) = (all.unlocked(), all.0.len());
    let words = tr_with("some-of", &[("n", &some.to_string()), ("all", &count.to_string())]);
    let r = card(ui, rect, &format!("{}, {words}", tr("achievements")), Sense::click());
    title(ui, rect, &tr("achievements"));
    let galley = ui.painter().layout_no_wrap(words, medium(17.0), c.text);
    let (y, end) = (rect.top() + 57.0, rect.left() + PAD + galley.size().x);
    ui.painter().galley(pos2(rect.left() + PAD, y - galley.size().y / 2.0), galley, c.text);
    progress(ui, Rect::from_min_max(pos2(end + 16.0, y - 3.0), pos2(rect.right() - PAD, y + 3.0)), Some(some as f32 / count.max(1) as f32));
    // As many of the newest as fit. With none yet, the first ones that aren't secret, waiting.
    const ICON: f32 = 46.0;
    let fit = ((rect.width() - 2.0 * PAD + 10.0) / (ICON + 10.0)).floor() as usize;
    let newest: Vec<&Achievement> = all.newest_first().into_iter().filter(|a| if some > 0 { a.at.is_some() } else { !a.hidden }).take(fit).collect();
    for (i, a) in newest.into_iter().enumerate() {
        let at = Rect::from_min_size(pos2(rect.left() + PAD + i as f32 * (ICON + 10.0), rect.bottom() - PAD - ICON), vec2(ICON, ICON));
        icon(app, ui, a, at);
        ui.interact(at, r.id.with(a.id), Sense::hover()).on_hover_text(&a.name);
    }
    if r.clicked() {
        app.open_tab(Tab::Achievements, ui.ctx());
    }
}

/// An achievement's own picture, pale until it is unlocked. A cup stands in where there is none.
pub fn icon(app: &mut App, ui: &Ui, a: &Achievement, at: Rect) {
    let c = p();
    ui.painter().rect_filled(at, 9, if c.dark { c.line } else { c.raised_hover });
    let source = a.icon.clone().map(Source::Piece).filter(|s| !app.art.broken(s));
    let secret = a.hidden && a.at.is_none();
    match source {
        Some(s) if !secret => app.art.small(ui.painter(), &s, at, 9, 1.0, if a.at.is_some() { 1.0 } else { 0.32 }),
        _ => {
            let (picture, colour) = if secret { (icons::LOCK, c.dim) } else { (icons::TROPHY, say::cup(a.grade, c.dark)) };
            ui.painter().text(at.center(), Align2::CENTER_CENTER, picture, icon_full(at.height() * 0.46), colour.gamma_multiply(if a.at.is_some() { 1.0 } else { 0.6 }));
        }
    }
}

/// The room before a point of a list, with its dot.
const DOT: f32 = 16.0;

/// A point over a few rows at most, which ends in dots if it goes on.
fn point(ui: &Ui, text: &str, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), regular(15.0), p().text, width);
    job.wrap.max_rows = rows;
    job.sections.iter_mut().for_each(|s| s.format.line_height = Some(LINE));
    ui.painter().layout_job(job)
}

fn new_in(app: &mut App, ui: &Ui, port: &Port, rect: Rect, version: &str, lines: &[String]) {
    let c = p();
    let name = tr_with("new-in", &[("version", version)]);
    let r = card(ui, rect, &name, Sense::click());
    title(ui, rect, &name);
    let mut left = ((rect.height() - 2.0 * PAD - 26.0 + 10.0) / LINE).floor() as usize;
    let mut at = rect.min + vec2(PAD, PAD + 24.0);
    for l in lines {
        if left == 0 {
            break;
        }
        let g = point(ui, l, rect.width() - 2.0 * PAD - DOT, left.min(2));
        ui.painter().circle_filled(at + vec2(3.0, LINE / 2.0), 2.5, c.accent);
        left -= g.rows.len().min(left);
        let high = g.rows.len() as f32 * LINE;
        ui.painter().galley(at + vec2(DOT, 0.0), g, c.text);
        at.y += high;
    }
    if r.clicked() {
        app.ask = Some(Ask::News { id: port.id.clone() });
    }
}

fn screenshots(app: &mut App, ui: &mut Ui, port: &Port) {
    let c = p();
    let shots = app.state.known.get(&port.id).map(|k| k.shots.clone()).unwrap_or_default();
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, NAME - 6.0), Sense::hover());
    ui.new_child(UiBuilder::new().max_rect(head).layout(Layout::left_to_right(Align::Center))).scope(|ui| {
        words(ui, &tr("your-screenshots"), medium(15.0), c.dim);
        if let Some(folder) = shots.first().and_then(|s| s.path.parent()) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Button::new(&tr("open-folder"), Kind::Quiet).only_icon(icons::FOLDER_OPEN).show(ui).clicked() {
                    crate::open_folder(folder);
                }
            });
        }
    });
    ui.add_space(6.0);
    if shots.is_empty() {
        return super::nothing(ui, &tr("no-screenshots"));
    }
    let (across, size) = row(width);
    let (all, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
    for (i, s) in shots.iter().take(across).enumerate() {
        let at = Rect::from_min_size(all.min + vec2(i as f32 * (size.x + APART), 0.0), size);
        let r = ui.interact(at, ui.scope_id().with(("shot", i)), Sense::click());
        let name = format!("{} {}", tr("your-screenshots"), say::moment(s.at));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Image, true, &name));
        let t = hover(ui, &r);
        ui.painter().rect_filled(at, 12, c.raised);
        app.art.small(ui.painter(), &Source::File(s.path.clone()), at, 12, 1.0 + 0.04 * t, 1.0);
        ui.painter().rect_stroke(at, 12, egui::Stroke::new(1.0, c.line.gamma_multiply(0.8)), egui::StrokeKind::Inside);
        focus_ring(ui, &r, at, 12);
        if r.clicked() {
            app.ask = Some(Ask::Look { id: port.id.clone(), at: i });
        }
    }
}
