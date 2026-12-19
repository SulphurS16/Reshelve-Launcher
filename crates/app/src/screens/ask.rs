//! The questions that come up over a page.

use egui::{Align, Layout, Ui, vec2};
use launcher_core::platform;
use launcher_core::text::{tr, tr_with};

use crate::app::{App, Ask};
use crate::icons;
use crate::say;
use crate::theme::{p, regular};
use crate::widgets::{Button, Kind, dialog, fact, switch, words};

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(ask) = app.ask.clone() else { return };
    let close = match ask {
        Ask::Install { id, folder } => {
            let Some(port) = app.engine.port(&id).cloned() else { return app.ask = None };
            let mut go = false;
            let close = dialog(ctx, "install", &tr_with("install-title", &[("game", &port.game)]), |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    words(ui, &tr("folder"), regular(15.0), p().dim);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Button::new(&tr("change"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked()
                            && let Some(parent) = crate::dialogs::folder(&folder)
                        {
                            app.ask = Some(Ask::Install { id: id.clone(), folder: app.engine.folder_in(&port, &parent) });
                        }
                        ui.add(egui::Label::new(egui::RichText::new(folder.display().to_string()).font(regular(15.0))).truncate().selectable(false));
                    });
                });
                // Both lines are always there, so nothing moves when an answer comes in.
                let known = |n: Option<u64>| n.map_or_else(|| "\u{2026}".to_owned(), say::size);
                fact(ui, &tr("download-size"), &known(app.state.remotes.get(&id).map(|r| r.zip.size)));
                fact(ui, &tr("free-space"), &known(platform::free_space(&folder).ok()));
                ui.add_space(22.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("install"), Kind::Main).icon(icons::DOWNLOAD).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                });
            });
            if go {
                app.engine.install(&id, folder);
            }
            close || go
        }
        Ask::Uninstall { id, with_saves } => {
            let Some(port) = app.engine.port(&id).cloned() else { return app.ask = None };
            let (mut saves, mut go) = (with_saves, false);
            let close = dialog(ctx, "uninstall", &tr_with("uninstall-title", &[("port", &port.port)]), |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    words(ui, &tr("remove-saves-too"), regular(16.0), p().text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| switch(ui, &mut saves, &tr("remove-saves-too")));
                });
                ui.add_space(22.0);
                buttons(ui, |ui| go = Button::new(&tr("uninstall"), Kind::Danger).show(ui).clicked());
            });
            if saves != with_saves {
                app.ask = Some(Ask::Uninstall { id: id.clone(), with_saves: saves });
            }
            if go {
                app.engine.uninstall(&id, saves);
            }
            close || go
        }
    };
    if close {
        app.ask = None;
    }
}

/// The last line of a dialog: its one action on the right, and Cancel beside it.
fn buttons(ui: &mut Ui, action: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
        action(ui);
        if Button::new(&tr("cancel"), Kind::Quiet).show(ui).clicked() {
            ui.close();
        }
    });
}

/// Puts the keyboard and the controller on a dialog's main button when it opens.
fn start_here(ui: &Ui, button: &egui::Response) {
    if ui.ctx().memory(|m| m.focused()).is_none() {
        button.request_focus();
    }
}
