//! The launcher's own settings.

use egui::{Ui, vec2};
use launcher_core::branding;
use launcher_core::settings::{Look, WhilePlaying};
use launcher_core::text::{self, tr, tr_with};

use crate::app::{App, Ask};
use crate::{icons, letters};
use crate::theme::{EDGE, bold, p};
use crate::widgets::{Button, Kind, Said, choices, icon_button, pick, row, row_of, switch, words};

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
        letters::install(ui.ctx(), text::language());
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
        all.extend(text::languages().map(|(code, name)| (Some(code.to_owned()), name.to_owned())));
        pick(ui, &mut app.settings.language, &all, &tr("language"), 240.0, &|_| false);
    });
    let folder = app.settings.library(&app.places).display().to_string();
    row_of(ui, Said { name: &tr("library-folder"), below: &folder, ..Said::default() }, 66.0, |ui| {
        if Button::new(&tr("change"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
            crate::dialogs::folder(app, &app.settings.library(&app.places), |app, folder| {
                app.settings.library_folder = Some(folder);
                app.save_settings();
            });
        }
    });
    row(ui, &tr("while-playing"), |ui| {
        let all = [(WhilePlaying::Minimize, tr("minimize")), (WhilePlaying::StayOpen, tr("stay-open")), (WhilePlaying::Hide, tr("hide"))];
        choices(ui, &mut app.settings.while_playing, &all, &tr("while-playing"));
    });
    let mut big = app.big;
    row(ui, &tr("big-screen"), |ui| _ = switch(ui, &mut big, &tr("big-screen")));
    if big != app.big {
        app.settings.big_screen = big;
        app.set_big(ui.ctx(), big);
    }
    if app.has_discord() {
        row(ui, &tr("discord-status"), |ui| _ = switch(ui, &mut app.settings.discord_status, &tr("discord-status")));
    }
    row(ui, &tr("update-automatically"), |ui| _ = switch(ui, &mut app.settings.update_automatically, &tr("update-automatically")));
    row_of(ui, Said { name: &tr("version"), below: branding::version(), ..Said::default() }, 66.0, |ui| {
        if let Some(v) = app.state.next.before.clone().filter(|_| app.state.next.working.is_none())
            && Button::new(&tr_with("go-back", &[("version", &v.to_string())]), Kind::Plain).icon(icons::ARROW_BACK).show(ui).clicked()
        {
            app.settings.declined = Some(branding::version().to_owned());
            app.engine.own_back();
        }
    });
    ui.add_space(26.0);
    let free = app.state.jobs.is_empty() && app.state.running.is_empty();
    if Button::new(&tr("remove-everything"), Kind::Plain).icon(icons::TRASH).enabled(free).show(ui).clicked() {
        app.ask = Some(Ask::RemoveEverything { with_saves: false });
    }
}
