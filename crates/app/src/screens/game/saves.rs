//! The saves: a backup by hand, where they are kept, every backup there is, the launcher's and the port's
//! own, and saves from a console.

use egui::{Align, Align2, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use launcher_core::catalog::{GameKind, Port};
use launcher_core::engine::Known;
use launcher_core::text::tr;

use super::settings;
use crate::app::{App, Ask, Status};
use crate::icons;
use crate::say;
use crate::theme::{icon, medium, p, regular};
use crate::widgets::{Button, Kind, Said, row_of, words};

const ROW: f32 = 64.0;

pub fn show(app: &mut App, ui: &mut Ui, port: &Port, status: &Status) {
    let c = p();
    let Some(known) = app.state.known.get(&port.id).cloned() else { return };
    let (Some(s), Some(at)) = (&port.saves, &known.at) else { return };
    let running = *status == Status::Running;
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        if Button::new(&tr("back-up-now"), Kind::Plain).icon(icons::SAVE).enabled(known.saves && !running).show(ui).clicked() {
            app.engine.back_up(&port.id);
        }
        let import = tr(if port.console() == GameKind::Ps5 { "import-ps5" } else { "import-ps4" });
        if s.import.is_some()
            && Button::new(&import, Kind::Plain).icon(icons::IMPORT).enabled(!running).show(ui).clicked()
        {
            let id = port.id.clone();
            crate::dialogs::folder(app, &app.places.downloads.clone(), move |app, folder| app.engine.import(&id, &folder));
        }
        let folder = launcher_core::saves::folder(s, at);
        if Button::new(&tr("open-folder"), Kind::Plain).icon(icons::FOLDER_OPEN).enabled(folder.is_dir()).show(ui).clicked() {
            crate::open_folder(&folder);
        }
    });
    ui.add_space(14.0);
    ui.scope(|ui| {
        ui.set_width(ui.available_width().min(900.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        folder(app, ui, port, &known, running);
        settings::saves(app, ui, port, &known, running);
        second_copy(app, ui, port);
    });
    ui.add_space(30.0);
    words(ui, &tr("backups"), medium(15.0), c.dim);
    ui.add_space(8.0);
    if known.backups.is_empty() {
        return super::nothing(ui, &tr("no-backups"));
    }
    let width = ui.available_width().min(900.0);
    let (all, _) = ui.allocate_exact_size(vec2(width, known.backups.len() as f32 * ROW), Sense::hover());
    for (i, b) in known.backups.iter().enumerate() {
        let at = Rect::from_min_size(all.min + vec2(0.0, i as f32 * ROW), vec2(width, ROW));
        if !ui.is_rect_visible(at) {
            continue;
        }
        let (when, why) = (say::moment(b.at), say::why(b.why));
        let r = ui.interact(at, ui.scope_id().with(("backup", b.at, i)), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Label, true, format!("{when}, {why}")));
        ui.painter().text(pos2(at.left() + 12.0, at.center().y), Align2::CENTER_CENTER, icons::SAVE, icon(20.0), c.dim);
        ui.painter().text(pos2(at.left() + 38.0, at.center().y - 10.0), Align2::LEFT_CENTER, &when, medium(16.0), c.text);
        ui.painter().text(pos2(at.left() + 38.0, at.center().y + 11.0), Align2::LEFT_CENTER, format!("{why} \u{b7} {}", say::size(b.bytes)), regular(14.0), c.dim);
        ui.painter().hline(at.x_range(), at.bottom() - 0.5, Stroke::new(1.0, c.line.gamma_multiply(0.7)));
        ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)).id_salt(("restore", b.at, i))).scope(|ui| {
            if Button::new(&tr("restore"), Kind::Plain).enabled(!running).show(ui).clicked() {
                app.ask = Some(Ask::Restore { id: port.id.clone(), backup: b.clone() });
            }
        });
    }
}

/// The player's own folder for a second copy of every backup, such as one that a cloud takes along.
fn second_copy(app: &mut App, ui: &mut Ui, port: &Port) {
    let chosen = app.state.library.copies.get(&port.id).cloned();
    let below = chosen.as_ref().map_or_else(|| tr("none"), |f| f.display().to_string());
    row_of(ui, Said { name: &tr("second-copy"), below: &below, hint: &tr("second-copy-hint"), ..Said::default() }, 66.0, |ui| {
        if Button::new(&tr(if chosen.is_some() { "change" } else { "choose" }), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
            let from = chosen.clone().or_else(|| app.places.clouds().into_iter().next()).unwrap_or_else(|| app.places.home.clone());
            let id = port.id.clone();
            crate::dialogs::folder(app, &from, move |app, to| app.engine.set_copies(&id, Some(to)));
        }
        if chosen.is_some() && Button::new(&tr("clear"), Kind::Quiet).show(ui).clicked() {
            app.engine.set_copies(&port.id, None);
        }
    });
}

/// Asks for another folder for the saves, which go along.
pub fn choose(app: &mut App, port: &Port) {
    let now = app.state.known.get(&port.id).and_then(|k| k.at.as_ref()).and_then(|a| a.saves.clone());
    let (id, from) = (port.id.clone(), now.unwrap_or_else(|| app.places.documents.clone()));
    crate::dialogs::folder(app, &from, move |app, to| app.engine.move_saves(&id, Some(to)));
}

/// Where the saves are kept, for ports that can keep them elsewhere.
fn folder(app: &mut App, ui: &mut Ui, port: &Port, known: &Known, off: bool) {
    if port.keeps().is_none_or(|k| k.saves_setting.is_none()) {
        return;
    }
    let moved = known.at.as_ref().and_then(|a| a.saves.as_ref());
    let below = moved.map_or_else(|| tr("default"), |f| f.display().to_string());
    row_of(ui, Said { name: &tr("save-folder"), below: &below, hint: &tr("save-folder-hint"), ..Said::default() }, 66.0, |ui| {
        ui.add_enabled_ui(!off, |ui| {
            if Button::new(&tr("change"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                choose(app, port);
            }
            if moved.is_some() && Button::new(&tr("default"), Kind::Quiet).show(ui).clicked() {
                app.engine.move_saves(&port.id, None);
            }
        });
    });
}
