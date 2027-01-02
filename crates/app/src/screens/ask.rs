//! The questions that come up over a page.

use egui::{Align, Color32, Id, Key, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use launcher_core::text::{tr, tr_with};
use launcher_core::engine::needed_for_archive;
use launcher_core::words;
use launcher_core::{dlss, news, pc_settings, platform, trophies};

use crate::app::{App, Ask};
use crate::art::{self, Source, Use};
use crate::icons;
use crate::say;
use crate::screens::game;
use crate::theme::{medium, p, regular};
use crate::widgets::{Button, Kind, dialog, dialog_of, fact, field, icon_button_on_picture, switch, text, widen, words as label};

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(ask) = app.ask.clone().filter(|_| app.browser.is_none()) else { return };
    let close = match ask {
        Ask::Install { id, folder } => {
            let Some(port) = app.engine.port(&id).cloned() else { return app.ask = None };
            let mut go = false;
            let close = dialog(ctx, "install", &tr_with("install-title", &[("game", &port.game)]), |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    label(ui, &tr("folder"), regular(15.0), p().dim);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if Button::new(&tr("change"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                            let (id, port) = (id.clone(), port.clone());
                            crate::dialogs::folder(app, &folder, move |app, parent| app.ask = Some(Ask::Install { folder: app.engine.folder_in(&port, &parent), id }));
                        }
                        crate::widgets::folder(ui, &folder, regular(15.0), p().text);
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
                saves_too(ui, &mut saves);
                ui.add_space(22.0);
                careful(ui, |ui| go = Button::new(&tr("uninstall"), Kind::Danger).show(ui).clicked());
            });
            if saves != with_saves {
                app.ask = Some(Ask::Uninstall { id: id.clone(), with_saves: saves });
            }
            if go {
                app.engine.uninstall(&id, saves);
            }
            close || go
        }
        Ask::Restore { id, backup } => {
            let mut go = false;
            let close = dialog(ctx, "restore", &tr("restore-title"), |ui| {
                fact(ui, &say::why(backup.why), &say::moment(backup.at));
                ui.add_space(22.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("restore"), Kind::Main).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                });
            });
            if go {
                app.engine.restore(&id, &backup);
            }
            close || go
        }
        Ask::Reset { id } => {
            let Some(port) = app.engine.port(&id).cloned() else { return app.ask = None };
            let mut go = false;
            let close = dialog(ctx, "reset", &port.game, |ui| {
                text(ui, &tr("reset-title"), regular(16.0), p().dim);
                ui.add_space(24.0);
                careful(ui, |ui| go = Button::new(&tr("reset"), Kind::Danger).show(ui).clicked());
            });
            if go {
                app.engine.reset_settings(&id);
            }
            close || go
        }
        Ask::News { id } => {
            let Some(r) = app.state.remotes.get(&id) else { return app.ask = None };
            let lines = news::lines(&r.changes);
            list(ctx, "news", &tr_with("new-in", &[("version", &r.version.to_string())]), |ui| each_point(ui, &lines))
        }
        Ask::RemoveEverything { with_saves } => {
            let (mut saves, mut go) = (with_saves, false);
            let close = dialog(ctx, "remove-everything", &tr("remove-everything-title"), |ui| {
                saves_too(ui, &mut saves);
                ui.add_space(22.0);
                careful(ui, |ui| go = Button::new(&tr("remove-everything"), Kind::Danger).show(ui).clicked());
            });
            if saves != with_saves {
                app.ask = Some(Ask::RemoveEverything { with_saves: saves });
            }
            if go {
                app.engine.remove_everything(saves);
            }
            close || go
        }
        Ask::OwnUpdate => {
            let Some(r) = app.state.next.newer.clone() else { return app.ask = None };
            let mut go = false;
            let close = dialog_of(ctx, "own-update", &tr_with("update-title", &[("version", &r.version.to_string())]), 600.0, |ui| {
                points(ctx, ui, &news::lines(&r.changes));
                ui.add_space(20.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("update"), Kind::Main).icon(icons::UPDATE).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                });
            });
            if go {
                app.engine.update_own(true);
            }
            close || go
        }
        Ask::Sessions { id } => {
            let sessions = app.state.times.sessions(&id).to_vec();
            list(ctx, "sessions", &tr("play-time"), |ui| {
                for s in sessions.iter().rev() {
                    fact(ui, &say::moment(s.start), &say::duration(s.seconds));
                }
            })
        }
        Ask::Look { id, at } => look(app, ctx, &id, at),
        Ask::Prepare { id, safe } => {
            let (mut prepare, mut play) = (false, false);
            let close = dialog(ctx, "prepare", &tr("shaders"), |ui| {
                text(ui, &tr("ask-prepare"), regular(16.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("prepare"), Kind::Main).show(ui);
                    start_here(ui, &b);
                    prepare = b.clicked();
                    play = Button::new(&tr("play-anyway"), Kind::Plain).show(ui).clicked();
                });
            });
            if prepare {
                app.engine.prepare(&id);
            } else if play {
                app.engine.start_game(&id, safe, true);
            }
            close || prepare || play
        }
        Ask::Dlss { id, row, value } => {
            let mut go = false;
            let close = dialog(ctx, "dlss", "NVIDIA DLSS", |ui| {
                text(ui, &tr("ask-dlss"), regular(16.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("download"), Kind::Main).icon(icons::DOWNLOAD).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                    if Button::new(&tr("license"), Kind::Plain).show(ui).clicked() {
                        crate::open(dlss::LICENSE);
                    }
                });
            });
            if go {
                app.engine.fetch_dlss(&id, &row, &value);
            }
            close || go
        }
        Ask::Number { id, row } => {
            let Some(row) = app.engine.port(&id).and_then(|p| p.row(&row)).cloned() else { return app.ask = None };
            let Some(own) = row.own.clone() else { return app.ask = None };
            let mut go = false;
            let number = || app.typed.trim().replace(',', ".").parse::<f64>().ok().filter(|n| (own.range[0]..=own.range[1]).contains(n));
            let mut typed = app.typed.clone();
            let close = dialog(ctx, "number", &words::say(&row.label), |ui| {
                let r = field(ui, &mut typed, &words::say(&row.label), "");
                start_here(ui, &r);
                ui.add_space(10.0);
                text(ui, &tr_with("enter-number", &[("from", &pc_settings::plain(own.range[0])), ("to", &pc_settings::plain(own.range[1]))]), regular(15.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| go = Button::new(&tr("save"), Kind::Main).enabled(number().is_some()).show(ui).clicked());
            });
            go |= ctx.input(|i| i.key_pressed(Key::Enter));
            // Up and down count too, so it can be done by controller.
            let by = ctx.input(|i| i.num_presses(Key::ArrowUp) as f64 - i.num_presses(Key::ArrowDown) as f64);
            if by != 0.0 {
                let now = typed.trim().parse::<f64>().ok().or_else(|| pc_settings::shown_number(&row, app.state.known.get(&id).map(|k| &k.settings))).unwrap_or(own.range[0]);
                typed = pc_settings::plain((now.round() + by).clamp(own.range[0], own.range[1]));
            }
            let given = number().filter(|_| go).map(|n| pc_settings::plain(n.round()));
            app.typed = typed;
            if let Some(n) = &given {
                match (&own.key, &own.choice) {
                    (Some(key), Some(choice)) => {
                        app.engine.set(&id, key, n);
                        app.engine.set(&id, row.id(), choice);
                    }
                    _ => app.engine.set(&id, row.id(), n),
                }
            }
            close || given.is_some()
        }
        Ask::Key { id, control, slot, since } => game::keys::ask(app, ctx, &id, control, slot, since),
        Ask::Letters => super::all::letters(app, ctx),
        Ask::Pack { id, into } => {
            let mut go = false;
            // How large it is has to be counted, which takes a moment.
            let game = app.state.known.get(&id).and_then(|k| k.own.path().map(std::path::Path::to_path_buf)).unwrap_or_default();
            let size = app.game_size(&game).map_or_else(|| "\u{2026}".to_owned(), |n| say::size(needed_for_archive(n)));
            let close = dialog(ctx, "pack", &tr("archive"), |ui| {
                text(ui, &tr_with("ask-archive", &[("size", &size)]), regular(16.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("start"), Kind::Main).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                });
            });
            if go {
                app.engine.pack_game(&id, &into);
            }
            close || go
        }
        Ask::Unpack { id, into } => {
            let mut go = false;
            let game = app.state.known.get(&id).and_then(|k| k.own.path().map(std::path::Path::to_path_buf)).unwrap_or_default();
            let size = app.game_size(&game).map_or_else(|| "\u{2026}".to_owned(), say::size);
            let close = dialog(ctx, "unpack", &tr("archive"), |ui| {
                text(ui, &tr_with("ask-unpack", &[("size", &size)]), regular(16.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| {
                    let b = Button::new(&tr("start"), Kind::Main).show(ui);
                    start_here(ui, &b);
                    go = b.clicked();
                });
            });
            if go {
                app.engine.unpack_game(&id, &into);
            }
            close || go
        }
        Ask::PlayFrom { id, file, now, before } => {
            let mut answer = None;
            let close = dialog(ctx, "play-from", &tr("archive"), |ui| {
                let packed = launcher_core::archive::is_one(&file);
                let words = if packed { tr_with("ask-packed", &[("new", &say::size(now)), ("old", &say::size(before))]) } else { tr("ask-unpacked") };
                text(ui, &words, regular(16.0), p().dim);
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
                    let b = Button::new(&tr("yes"), Kind::Main).show(ui);
                    start_here(ui, &b);
                    if b.clicked() {
                        answer = Some(true);
                    }
                    if Button::new(&tr("no"), Kind::Quiet).show(ui).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if answer == Some(true) {
                app.engine.choose_game(&id, &file);
            }
            close || answer.is_some()
        }
        Ask::TrophyKey { id } => {
            let (mut go, mut typed) = (false, app.typed.clone());
            let close = dialog(ctx, "trophy-key", &tr("trophy-key"), |ui| {
                let r = field(ui, &mut typed, &tr("trophy-key"), "");
                start_here(ui, &r);
                ui.add_space(10.0);
                text(ui, &tr("trophy-key-hint"), regular(15.0), p().dim);
                ui.add_space(24.0);
                buttons(ui, |ui| go = Button::new(&tr("save"), Kind::Main).enabled(trophies::read_key(&typed).is_some()).show(ui).clicked());
            });
            go |= ctx.input(|i| i.key_pressed(Key::Enter)) && !typed.trim().is_empty();
            if go {
                app.engine.give_key(&id, &typed);
            }
            // It isn't kept anywhere but in its own file.
            app.typed = if go || close { String::new() } else { typed };
            close || go
        }
    };
    if close {
        app.ask = None;
    }
}

/// Lines with a dot before each.
fn each_point(ui: &mut Ui, lines: &[String]) {
    for l in lines {
        ui.horizontal_top(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 2.5, p().accent);
            ui.add(egui::Label::new(egui::RichText::new(l).font(regular(16.0)).color(p().text)).wrap().selectable(false));
        });
        ui.add_space(8.0);
    }
}

/// The same in a dialog, as high as the window allows.
fn points(ctx: &egui::Context, ui: &mut Ui, lines: &[String]) {
    let most = (ctx.content_rect().height() - 260.0).max(160.0);
    egui::ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(ui.available_width() - 14.0);
        each_point(ui, lines);
    });
}

/// A dialog that only shows something, which may be long.
fn list(ctx: &egui::Context, name: &str, title: &str, content: impl FnOnce(&mut Ui)) -> bool {
    let mut go = false;
    let close = dialog_of(ctx, name, title, 600.0, |ui| {
        let most = (ctx.content_rect().height() - 260.0).max(160.0);
        egui::ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            // Room for the bar that shows how far it is scrolled.
            ui.set_width(ui.available_width() - 14.0);
            content(ui);
        });
        ui.add_space(20.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = Button::new(&tr("close"), Kind::Plain).show(ui);
            start_here(ui, &b);
            go = b.clicked();
        });
    });
    close || go
}

/// One of the player's screenshots over the whole window, with the others beside it.
fn look(app: &mut App, ctx: &egui::Context, id: &str, at: usize) -> bool {
    let shots = app.state.known.get(id).map(|k| k.shots.clone()).unwrap_or_default();
    let Some(shot) = shots.get(at) else { return true };
    let window = ctx.content_rect();
    let (mut close, mut to) = (false, at as isize);
    let modal = egui::Modal::new(Id::unique("look")).frame(egui::Frame::NONE).backdrop_color(Color32::from_black_alpha(238)).show(ctx, |ui| {
        ui.set_min_size(window.size());
        let space = window.shrink2(vec2(76.0, 62.0));
        // A press beside the picture leads back, as it does in most programs.
        let beside = ui.interact(window, ui.scope_id().with("beside"), Sense::click());
        let mut on_picture = false;
        if let Some(t) = app.art.get(ctx, &Source::File(shot.path.clone()), None, space.size(), Use::Whole) {
            let place = art::fit(t.resolution_vec2(), space, ctx.pixels_per_point().min(1.0));
            ui.painter().add(egui::epaint::RectShape::filled(place, 8, Color32::WHITE).with_texture(t.id(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))));
            on_picture = beside.interact_pointer_pos().is_some_and(|p| place.contains(p));
        }
        close = beside.clicked() && !on_picture;
        let button = |ui: &mut Ui, at: egui::Pos2, icon: &str, name: &str| {
            let r = Rect::from_center_size(at, vec2(42.0, 42.0));
            ui.scope_builder(UiBuilder::new().max_rect(r), |ui| icon_button_on_picture(ui, icon, name).clicked()).inner
        };
        close |= button(ui, window.right_top() + vec2(-38.0, 32.0), icons::CLOSE, &tr("close"));
        if at > 0 && button(ui, window.left_center() + vec2(38.0, 0.0), icons::CARET_LEFT, &tr("previous")) {
            to -= 1;
        }
        if at + 1 < shots.len() && button(ui, window.right_center() + vec2(-38.0, 0.0), icons::CARET_RIGHT, &tr("next")) {
            to += 1;
        }
        let words_at = Rect::from_center_size(window.center_bottom() - vec2(0.0, 30.0), vec2(400.0, 24.0));
        ui.scope_builder(UiBuilder::new().max_rect(words_at).layout(Layout::top_down(Align::Center)), |ui| label(ui, &say::moment(shot.at), medium(15.0), Color32::from_rgb(200, 205, 214)));
    });
    to += ctx.input(|i| i64::from(i.key_pressed(Key::ArrowRight)) - i64::from(i.key_pressed(Key::ArrowLeft))) as isize;
    let to = (to.max(0) as usize).min(shots.len() - 1);
    if to != at {
        app.ask = Some(Ask::Look { id: id.to_owned(), at: to });
    }
    // The ones beside it are fetched ahead.
    for n in [to + 1, to.wrapping_sub(1)] {
        if let Some(s) = shots.get(n) {
            _ = app.art.get(ctx, &Source::File(s.path.clone()), None, window.shrink2(vec2(76.0, 62.0)).size(), Use::Whole);
        }
    }
    close || modal.should_close()
}

/// The last line of a dialog: its one action on the right, and Cancel beside it.
fn buttons(ui: &mut Ui, action: impl FnOnce(&mut Ui)) -> egui::Response {
    let row = ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
        action(ui);
        let cancel = Button::new(&tr("cancel"), Kind::Quiet).show(ui);
        if cancel.clicked() {
            ui.close();
        }
        cancel
    });
    row.inner
}

/// The same for something that takes away. The keyboard and the controller begin on Cancel then.
fn careful(ui: &mut Ui, action: impl FnOnce(&mut Ui)) {
    let cancel = buttons(ui, action);
    start_here(ui, &cancel);
}

/// Whether the saves go as well.
fn saves_too(ui: &mut Ui, saves: &mut bool) {
    let line = ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        label(ui, &tr("remove-saves-too"), regular(16.0), p().text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| switch(ui, saves, &tr("remove-saves-too")));
    });
    widen(ui, line.response.rect);
}

/// Puts the keyboard and the controller on a dialog's main button when it opens.
fn start_here(ui: &Ui, button: &egui::Response) {
    if ui.ctx().memory(|m| m.focused()).is_none() {
        button.request_focus();
    }
}
