//! The launcher's own settings.

use egui::{Ui, vec2};
use launcher_core::settings::{Look, WhilePlaying};
use launcher_core::text::{self, tr};

use crate::app::App;
use crate::icons;
use crate::theme::{EDGE, bold, p, regular};
use crate::widgets::{Button, Kind, choices, icon_button, pick, row, switch, words};

pub fn show(app: &mut App, ui: &mut Ui) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(vec2(width, 84.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(vec2(width, 84.0));
        ui.add_space(EDGE - 12.0);
        if icon_button(ui, icons::ARROW_LEFT, &tr("back")).clicked() {
            app.back();
        }
        words(ui, &tr("settings"), bold(26.0), p().text);
    });

    let before = app.settings.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let width = (ui.available_width() - 2.0 * EDGE).min(860.0);
        ui.horizontal(|ui| {
            ui.add_space(EDGE);
            ui.vertical(|ui| {
                ui.set_width(width);
                rows(app, ui);
                ui.add_space(30.0);
            });
        });
    });
    if app.settings.look != before.look {
        app.apply_look(ui.ctx());
    }
    if app.settings.language != before.language {
        text::choose(app.settings.language.as_deref());
    }
    if app.settings != before {
        app.save_settings();
    }
}

fn rows(app: &mut App, ui: &mut Ui) {
    row(ui, &tr("look"), |ui| {
        choices(ui, &mut app.settings.look, &[(Look::Dark, tr("dark")), (Look::Light, tr("light"))], &tr("look"));
    });
    row(ui, &tr("language"), |ui| {
        let mut all = vec![(None, tr("system-language"))];
        all.extend(text::languages().into_iter().map(|(code, name)| (Some(code.to_owned()), name)));
        pick(ui, &mut app.settings.language, &all, &tr("language"), 240.0);
    });
    row(ui, &tr("library-folder"), |ui| {
        if Button::new(&tr("change"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked()
            && let Some(folder) = crate::dialogs::folder(&app.settings.library(&app.places))
        {
            app.settings.library_folder = Some(folder);
        }
        let folder = app.settings.library(&app.places);
        ui.add(egui::Label::new(egui::RichText::new(folder.display().to_string()).font(regular(15.0)).color(p().dim)).truncate());
    });
    row(ui, &tr("while-playing"), |ui| {
        let all = [(WhilePlaying::Minimize, tr("minimize")), (WhilePlaying::StayOpen, tr("stay-open")), (WhilePlaying::Hide, tr("hide"))];
        choices(ui, &mut app.settings.while_playing, &all, &tr("while-playing"));
    });
    row(ui, &tr("discord-status"), |ui| _ = switch(ui, &mut app.settings.discord_status, &tr("discord-status")));
    row(ui, &tr("update-automatically"), |ui| _ = switch(ui, &mut app.settings.update_automatically, &tr("update-automatically")));
}
