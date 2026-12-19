//! A game's page.

use egui::epaint::{Mesh, RectShape, Vertex, WHITE_UV};
use egui::{Color32, Rect, Sense, Shape, Ui, pos2, vec2};
use launcher_core::catalog::Port;
use launcher_core::text::tr;

use crate::app::{App, Status, status_words};
use crate::art;
use crate::icons;
use crate::theme::{EDGE, bold, p, regular};
use crate::widgets::{Button, Kind, icon_button_on_picture, words};

const TOP: f32 = 300.0;

pub fn show(app: &mut App, ui: &mut Ui, id: &str) {
    let Some(port) = app.ports.iter().find(|x| x.id == id).cloned() else { return app.back() };
    let status = app.status(&port);
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        top(app, ui, &port, &status);
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.add_space(EDGE);
            match status {
                Status::Ready => {
                    let play = Button::new(&tr("play"), Kind::Main).icon(icons::PLAY).big().show(ui);
                    app.first.get_or_insert(play.id);
                }
                Status::NotInstalled => {
                    let install = Button::new(&tr("install"), Kind::Main).icon(icons::DOWNLOAD).big().show(ui);
                    app.first.get_or_insert(install.id);
                }
                Status::Coming => {}
            }
            links(ui, &port);
        });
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
        let version = app.library.ports.get(&port.id).map(|i| format!("{} {}", port.port, i.version));
        words(ui, &version.unwrap_or_else(|| format!("{} · {}", port.port, status_words(status))), regular(16.0), soft);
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
        crate::open(ui.ctx(), &url);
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
