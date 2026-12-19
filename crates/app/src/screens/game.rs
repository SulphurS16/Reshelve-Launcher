//! A game's page.

use egui::epaint::{Mesh, RectShape, Vertex, WHITE_UV};
use egui::{Color32, Rect, Sense, Shape, Ui, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::install::Stage;
use launcher_core::text::{tr, tr_with};
use launcher_core::trouble::Trouble;

use crate::app::{App, Ask, Status, part, status_words};
use crate::art;
use crate::icons;
use crate::say;
use crate::theme::{EDGE, bold, icon_full, medium, p, regular};
use crate::widgets::{Button, Kind, icon_button_on_picture, progress, row, words};

const TOP: f32 = 300.0;

pub fn show(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(port) = app.engine.port(id).cloned() else { return app.back() };
    let status = app.status(&port);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        top(app, ui, &port, &status);
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.add_space(EDGE);
            ui.set_min_height(50.0);
            actions(app, ui, &port, &status);
            links(ui, &port);
        });
        let width = (ui.available_width() - 2.0 * EDGE).min(860.0);
        ui.horizontal(|ui| {
            ui.add_space(EDGE);
            ui.vertical(|ui| {
                ui.set_width(width);
                if let Status::Working(stage) = &status {
                    working(app, ui, &port, stage);
                }
                if let Some(t) = app.state.troubles.get(&port.id).cloned() {
                    trouble(app, ui, &port, &t);
                }
                if status == Status::Ready {
                    ui.add_space(26.0);
                    installed(app, ui, &port);
                }
                ui.add_space(30.0);
            });
        });
    });
}

/// The one thing a player most likely wants, big and first.
fn actions(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    match status {
        Status::Ready => {
            let play = Button::new(&tr("play"), Kind::Main).icon(icons::PLAY).big().enabled(crate::PLAY_WORKS).show(ui);
            app.first.get_or_insert(play.id);
        }
        Status::NotInstalled => {
            let word = if app.state.parts.contains_key(&port.id) { "resume" } else { "install" };
            let install = Button::new(&tr(word), Kind::Main).icon(icons::DOWNLOAD).big().show(ui);
            app.first.get_or_insert(install.id);
            if install.clicked() {
                app.ask_install(port);
            }
            if Button::new(&tr("locate"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked()
                && let Some(folder) = crate::dialogs::folder(&app.settings.library(&app.places))
                && let Err(t) = app.engine.locate(&port.id, &folder)
            {
                app.engine.fail(&port.id, t);
            }
        }
        Status::Working(Stage::Downloading(..) | Stage::Starting | Stage::Checking) => {
            let stop = Button::new(&tr("stop"), Kind::Plain).big().show(ui);
            app.first.get_or_insert(stop.id);
            if stop.clicked() {
                app.engine.cancel(&port.id);
            }
        }
        Status::Working(_) | Status::Coming => {}
    }
}

fn working(app: &App, ui: &mut Ui, port: &Port, stage: &Stage) {
    let c = p();
    ui.add_space(26.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    progress(ui, line, part(stage));
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        words(ui, &status_words(&Status::Working(*stage)), medium(15.0), c.text);
        if let Stage::Downloading(done, all) = stage {
            let mut more = tr_with("downloaded", &[("done", &say::size(*done)), ("total", &say::size(*all))]);
            let speed = app.state.jobs.get(&port.id).map_or(0.0, |j| j.speed);
            if speed > 0.0 {
                more = format!("{more} \u{b7} {}", tr_with("a-second", &[("size", &say::size(speed as u64))]));
            }
            words(ui, &more, regular(15.0), c.dim);
        }
    });
}

fn trouble(app: &mut App, ui: &mut Ui, port: &Port, t: &Trouble) {
    let c = p();
    ui.add_space(26.0);
    ui.horizontal(|ui| {
        words(ui, icons::WARNING, icon_full(20.0), c.bad);
        words(ui, &say::trouble(t, port), medium(16.0), c.text);
        if Button::new(&tr("close"), Kind::Quiet).show(ui).clicked() {
            app.engine.dismiss(&port.id);
        }
    });
}

/// Where it is, how much room it takes, and the way to get rid of it.
fn installed(app: &mut App, ui: &mut Ui, port: &Port) {
    let Some(i) = app.state.installed(&port.id).cloned() else { return };
    let c = p();
    row(ui, &tr("folder"), |ui| {
        if Button::new(&tr("open-folder"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
            crate::open_folder(&i.folder);
        }
        ui.add(egui::Label::new(egui::RichText::new(i.folder.display().to_string()).font(regular(15.0)).color(c.dim)).truncate().selectable(false));
    });
    row(ui, &tr("size-on-disk"), |ui| {
        _ = words(ui, &say::size(app.state.sizes.get(&port.id).copied().unwrap_or(0)), regular(15.0), c.dim);
    });
    row(ui, &tr("uninstall"), |ui| {
        if Button::new(&tr("uninstall"), Kind::Plain).show(ui).clicked() {
            app.ask = Some(Ask::Uninstall { id: port.id.clone(), with_saves: false });
        }
    });
}

fn top(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    let c = p();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOP), Sense::hover());
    let painter = ui.painter().clone();
    let ground = app.art.ground(ui.ctx(), port);
    painter.add(RectShape::filled(rect, 0, Color32::WHITE).with_texture(ground.id(), art::cover(ground.resolution_vec2(), rect.size())));
    if let Some(logo) = app.art.logo(ui.ctx(), port) {
        let space = Rect::from_min_max(pos2(rect.center().x + 20.0, rect.top() + 34.0), pos2(rect.right() - EDGE - 10.0, rect.bottom() - 56.0));
        painter.image(logo.id(), art::fit(logo.resolution_vec2(), space), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    // The picture fades into a dark page. On a light one it ends in a clear edge, darkened for the words.
    let (from, into) = if c.dark { (130.0, c.ground) } else { (170.0, Color32::from_black_alpha(200)) };
    fade_down(&painter, Rect::from_min_max(pos2(rect.left(), rect.bottom() - from), rect.max), into);
    let (bright, soft) = (Color32::from_rgb(240, 241, 245), Color32::from_rgb(178, 185, 198));

    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(EDGE, 20.0))));
    let back = Rect::from_min_size(rect.min + vec2(EDGE - 12.0, 18.0), vec2(42.0, 42.0));
    inside.scope_builder(egui::UiBuilder::new().max_rect(back), |ui| {
        if icon_button_on_picture(ui, icons::ARROW_LEFT, &tr("back")).clicked() {
            app.back();
        }
    });
    let words_at = Rect::from_min_max(pos2(rect.left() + EDGE, rect.bottom() - if c.dark { 84.0 } else { 92.0 }), pos2(rect.right() - EDGE, rect.bottom()));
    inside.scope_builder(egui::UiBuilder::new().max_rect(words_at), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        words(ui, &port.game, bold(36.0), bright);
        let line = match app.state.installed(&port.id) {
            Some(i) => format!("{} {}", port.port, i.version),
            None => format!("{} \u{b7} {}", port.port, status_words(status)),
        };
        words(ui, &line, regular(16.0), soft);
    });
}

/// GitHub, Discord, and a place to report a bug.
fn links(ui: &mut Ui, port: &Port) {
    let mut open = None;
    if let Some(page) = port.github_page()
        && Button::new("GitHub", Kind::Plain).icon(icons::GITHUB).show(ui).clicked()
    {
        open = Some(page);
    }
    if let Some(invite) = &port.discord
        && Button::new(&tr("discord"), Kind::Plain).icon(icons::DISCORD).show(ui).clicked()
    {
        open = Some(invite.clone());
    }
    if let Some(page) = port.new_issue_page()
        && Button::new(&tr("report-a-bug"), Kind::Plain).icon(icons::BUG).show(ui).clicked()
    {
        open = Some(page);
    }
    if let Some(url) = open {
        crate::open(&url);
    }
}

/// From nothing at the top to the colour at the bottom.
fn fade_down(painter: &egui::Painter, rect: Rect, colour: Color32) {
    let mut m = Mesh::default();
    // A few steps that start slowly, so no edge shows where it begins.
    const STEPS: u32 = 12;
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let y = egui::lerp(rect.top()..=rect.bottom(), t);
        let colour = colour.gamma_multiply(t * t * (3.0 - 2.0 * t));
        m.vertices.push(Vertex { pos: pos2(rect.left(), y), uv: WHITE_UV, color: colour });
        m.vertices.push(Vertex { pos: pos2(rect.right(), y), uv: WHITE_UV, color: colour });
        if i > 0 {
            let n = i * 2;
            m.indices.extend([n - 2, n - 1, n, n - 1, n + 1, n]);
        }
    }
    painter.add(Shape::mesh(m));
}
