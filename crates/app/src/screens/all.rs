//! Every game on a page of its own: a picture for each, a search, and the choice between all of them and those that are
//! there.

use egui::accesskit::Role;
use egui::{Align, Color32, CornerRadius, Id, Layout, Modal, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::text::tr;
use launcher_pad::Button as Press;

use crate::app::{App, Ask};
use crate::art::Use;
use crate::icons;
use crate::screens::home::{GAP, across, edge, one_of};
use crate::screens::library::{self, UNDER, by_name, card};
use crate::theme::{bold, icon, medium, p, regular};
use crate::widgets::{choices, focus_ring, hover, icon_button, keys_in_use, search, words};

/// The line with the name of the page and the search, and the space under it.
const TOP: f32 = 30.0;
const BAR: f32 = 38.0;
const UNDER_BAR: f32 = 24.0;
const BELOW: f32 = 20.0;
/// Of that so much scrolls with the cards, for the mark around the first ones.
const MARK: f32 = 8.0;

/// How many cards are side by side, and the size of a picture. Very wide windows have larger ones.
fn grid(window: Vec2) -> (usize, Vec2) {
    let width = window.x - 2.0 * edge(window.x);
    let n = if width > 1700.0 { ((width + GAP) / (300.0 + GAP)).floor() as usize } else { across(width) };
    (n, one_of(width, n))
}

/// The pictures of this page, to be made ahead.
pub fn pictures(app: &App, window: Vec2) -> Vec<(String, Use, Vec2)> {
    let one = grid(window).1;
    by_name(app.engine.ports()).into_iter().map(|p| (p.id.clone(), Use::Tile, one)).collect()
}

/// A name as it is searched: small letters and numbers, without what stands between them.
fn plain(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

/// Whether a game is meant by these words. Each of them is in its name or its port's.
fn meant(port: &Port, find: &str) -> bool {
    let name = plain(&format!("{} {}", port.game, port.port));
    plain(find).split_whitespace().all(|w| name.contains(w))
}

/// The games the page shows now.
fn shown<'a>(app: &App, all: &'a [Port]) -> Vec<&'a Port> {
    by_name(all).into_iter().filter(|p| meant(p, &app.find) && (!app.only_there || app.state.installed(&p.id).is_some())).collect()
}

/// The first of them.
fn first(app: &App) -> Option<String> {
    shown(app, app.engine.ports()).first().map(|p| p.id.clone())
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let engine = app.engine.clone();
    for b in std::mem::take(&mut app.wishes) {
        match b {
            Press::LeftShoulder | Press::RightShoulder => {
                app.only_there = !app.only_there;
                (app.scroll_to, app.go_on) = (Some(0.0), first(app));
            }
            Press::North => app.ask = Some(Ask::Letters),
            Press::Back => library::open_or_close(app, ui.ctx()),
            _ => {}
        }
    }
    let by = std::mem::take(&mut app.pad_scroll);
    if by != 0.0 {
        app.scroll_to = Some((app.scrolled.0 + by * 22.0).max(0.0));
    }
    let window = ui.max_rect();
    let edge = edge(window.width());
    let (left, right) = (window.left() + edge, window.right() - edge);
    let before = (app.find.clone(), app.only_there);
    let entered = head(app, ui, Rect::from_min_max(pos2(left, window.top() + TOP), pos2(right, window.top() + TOP + BAR)));
    if before != (app.find.clone(), app.only_there) {
        app.scroll_to = Some(0.0);
    }

    let shown = shown(app, engine.ports());
    if let Some(p) = shown.first().filter(|_| entered && !app.find.trim().is_empty()) {
        return take(app, p);
    }
    let (n, one) = grid(window.size());
    let rest = window.with_min_y(window.top() + TOP + BAR + UNDER_BAR - MARK);
    let mut below = ui.new_child(UiBuilder::new().max_rect(rest).id_salt("all"));
    below.set_clip_rect(rest.intersect(ui.clip_rect()));
    let mut area = egui::ScrollArea::vertical().id_salt("all").auto_shrink(false);
    if let Some(y) = app.scroll_to.take() {
        area = area.vertical_scroll_offset(y);
    }
    let out = area.show(&mut below, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(MARK);
        if shown.is_empty() {
            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            let at = Rect::from_min_max(pos2(left, at.top()), pos2(right, at.bottom()));
            ui.scope_builder(UiBuilder::new().max_rect(at), |ui| words(ui, &tr("no-games"), regular(16.0), p().dim));
        }
        for row in shown.chunks(n) {
            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), one.y + UNDER + GAP), Sense::hover());
            for (i, port) in row.iter().enumerate() {
                let r = card(app, ui, port, Rect::from_min_size(pos2(left + i as f32 * (one.x + GAP), at.top()), one), Use::Tile, "", window.size());
                // Whoever came back by mouse goes on from there too, once the keys are taken.
                if app.from_all && app.taken.as_deref() == Some(port.id.as_str()) && ui.memory(|m| m.focused().is_none()) {
                    app.first = Some(r.id);
                }
                if app.ask.is_none() && app.go_on.as_deref() == Some(port.id.as_str()) {
                    app.go_on = None;
                    if keys_in_use(ui.ctx()) {
                        r.request_focus();
                    }
                }
                if r.clicked() {
                    take(app, port);
                }
            }
        }
        ui.add_space(BELOW);
    });
    app.scrolled = (out.state.clamped_offset().y, f32::INFINITY);
}

/// Opens a game's page from here, so the way back is here too.
fn take(app: &mut App, port: &Port) {
    app.choose(&port.id);
    app.from_all = true;
}

/// The name of the page, the search and which games are shown. Says whether Enter was pressed in the search.
fn head(app: &mut App, ui: &mut Ui, at: Rect) -> bool {
    let c = p();
    let mut entered = false;
    ui.scope_builder(UiBuilder::new().max_rect(at).id_salt("head").layout(Layout::left_to_right(Align::Center)), |ui| {
        if app.closed > 0.0 {
            // The library isn't there itself, so the way to it is here.
            ui.scope(|ui| {
                ui.multiply_opacity(app.closed);
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(-12.0 * app.closed);
                if icon_button(ui, icons::SIDEBAR, &tr("open-library")).clicked() {
                    library::open(app, ui.ctx());
                }
            });
            ui.add_space(8.0 - 50.0 * (1.0 - app.closed));
        }
        words(ui, &tr("all-games"), bold(30.0), c.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            choices(ui, &mut app.only_there, &[(false, tr("all")), (true, tr("installed"))], &tr("games"));
            let wide = (ui.available_width() - 20.0).clamp(130.0, 250.0);
            // Whoever just begins to write means the search.
            let free = app.ask.is_none() && app.browser.is_none() && !app.over;
            entered = search(ui, &mut app.find, &tr("search"), wide, free, at.left());
            if entered && app.pad {
                // A controller has no letters.
                (app.ask, entered) = (Some(Ask::Letters), false);
            }
        });
    });
    entered
}

/// The letters, as they lie side by side.
const LETTERS: [&str; 4] = ["ABCDEFGHIJ", "KLMNOPQRST", "UVWXYZ", "1234567890"];
const KEY: Vec2 = vec2(50.0, 44.0);
const APART: f32 = 6.0;

/// Letters to search with by controller, at the bottom of the window, so the games found can be seen above them. Says
/// whether they are to go.
pub fn letters(app: &mut App, ctx: &egui::Context) -> bool {
    let c = p();
    let wide = 10.0 * KEY.x + 9.0 * APART;
    let low = if app.pad { super::hints::HIGH } else { 0.0 } + 18.0;
    let area = Modal::default_area(Id::unique("letters")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -low));
    let frame = egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(16).inner_margin(18);
    let begun = Id::unique("letters-begun");
    let shown = Modal::new(Id::unique("letters")).area(area).frame(frame).backdrop_color(Color32::from_black_alpha(70)).show(ctx, |ui| {
        ui.set_width(wide);
        ui.spacing_mut().item_spacing = vec2(APART, APART);
        // What is written so far.
        let (at, _) = ui.allocate_exact_size(vec2(wide, 40.0), Sense::hover());
        ui.painter().rect(at, 10, c.ground, Stroke::new(1.0, c.line), StrokeKind::Inside);
        ui.painter().text(pos2(at.left() + 21.0, at.center().y), egui::Align2::CENTER_CENTER, icons::SEARCH, icon(19.0), c.dim);
        let (says, colour) = if app.find.is_empty() { (tr("search"), c.dim) } else { (app.find.clone(), c.text) };
        ui.painter().text(pos2(at.left() + 40.0, at.center().y), egui::Align2::LEFT_CENTER, says, regular(16.0), colour);
        for (n, row) in LETTERS.iter().enumerate() {
            ui.horizontal(|ui| {
                for l in row.chars() {
                    let r = key(ui, KEY.x, &l.to_string(), None);
                    if l == 'A' && ui.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(begun), true)) {
                        r.request_focus();
                    }
                    if r.clicked() {
                        app.find.extend(l.to_lowercase());
                    }
                }
                if n == 2 {
                    let two = 2.0 * KEY.x + APART;
                    if key(ui, two, &launcher_core::words::say("Space"), None).clicked() && !app.find.is_empty() && !app.find.ends_with(' ') {
                        app.find.push(' ');
                    }
                    if key(ui, two, &launcher_core::words::say("Backspace"), Some(icons::BACKSPACE)).clicked() {
                        app.find.pop();
                    }
                }
            });
        }
    });
    let close = shown.should_close();
    if close {
        ctx.data_mut(|d| d.remove::<bool>(begun));
        app.go_on = first(app);
    }
    app.scroll_to = Some(0.0);
    close
}

fn key(ui: &mut Ui, wide: f32, says: &str, picture: Option<&str>) -> egui::Response {
    let c = p();
    let (at, _) = ui.allocate_exact_size(vec2(wide, KEY.y), Sense::hover());
    let r = ui.interact(at, ui.scope_id().with(says), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, says));
    let t = hover(ui, &r);
    ui.painter().rect_filled(at, CornerRadius::same(9), c.raised_hover.gamma_multiply(0.55 + 0.45 * t));
    let (text, font) = picture.map_or_else(|| (says, medium(17.0)), |i| (i, icon(22.0)));
    ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, text, font, c.text);
    focus_ring(ui, &r, at, 9);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_found_by_what_people_write() {
        let all = launcher_core::catalog::load();
        let found = |find: &str| all.iter().filter(|p| meant(p, find)).map(|p| p.id.as_str()).collect::<Vec<_>>();
        assert_eq!(found("demons souls"), ["regaliant"]);
        assert_eq!(found("Demon's"), ["regaliant"]);
        assert_eq!(found("colossus shadow"), ["sotc"]);
        assert_eq!(found("  INFAMOUS "), ["iss", "ifl"]);
        assert_eq!(found("tlg-port"), ["tlg"]);
        assert_eq!(found("").len(), all.len());
        assert!(found("zelda").is_empty());
    }
}
