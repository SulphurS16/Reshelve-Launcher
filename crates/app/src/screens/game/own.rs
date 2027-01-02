//! What a game needs besides its settings: the player's own copy of it, the shaders for their graphics
//! card, and the key that opens the names of a PS4 game's trophies.

use std::path::Path;

use egui::Ui;
use launcher_core::archive;
use launcher_core::catalog::Port;
use launcher_core::engine::{Known, Shaders};
use launcher_core::game_files::Own;
use launcher_core::install::{Stage, usual_cache};
use launcher_core::platform::SHORTCUT;
use launcher_core::shortcuts::On;
use launcher_core::text::{tr, tr_with};
use launcher_core::words::heard;

use crate::app::{App, Ask, Status, status_words};
use crate::icons;
use crate::theme::{p, regular};
use crate::widgets::{Button, Kind, Said, row_of, switch, words};

const ROW: f32 = 66.0;

/// Where the player's copy of the game is, and whether it is whole.
pub fn game(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, known: &Known) {
    if port.game_files.is_none() {
        return;
    }
    let mut below = match &known.own {
        Own::Here(p) => p.display().to_string(),
        Own::Gone(p) => format!("{} {}", tr("game-folder-gone"), p.display()),
        Own::NotChosen => tr("needs-game-folder"),
        Own::NotAsked => String::new(),
    };
    for l in &known.said {
        below = format!("{below} \u{b7} {}", heard(l));
    }
    // Until there is one, the line itself says what to choose.
    let hint = if matches!(known.own, Own::NotChosen) { String::new() } else { tr("game-folder-hint") };
    row_of(ui, Said { name: &tr("game-folder"), below: &below, hint: &hint, ..Said::default() }, ROW, |ui| {
        ui.add_enabled_ui(*status == Status::Ready, |ui| {
            let here = known.own.path().is_some();
            if Button::new(&tr(if here { "change" } else { "choose" }), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                super::choose_game(app, port);
            }
        });
        if let Own::Here(p) = &known.own {
            if port.file_list().is_some() || port.asks().is_some_and(|a| a.whole.is_some()) {
                ui.add_enabled_ui(*status == Status::Ready, |ui| {
                    if Button::new(&tr("check-files"), Kind::Quiet).show(ui).clicked() {
                        app.engine.check_game(&port.id);
                    }
                });
            }
            if Button::new(&tr("open"), Kind::Quiet).show(ui).clicked() {
                crate::open_folder(if p.is_dir() { p } else { p.parent().unwrap_or(p) });
            }
        }
    });
}

/// Asks for the folder of a game's update that lies apart from the game.
pub fn choose_update(app: &mut App, port: &Port) {
    let from = app.state.known.get(&port.id).and_then(|k| k.apart.clone().or_else(|| k.own.path().map(Path::to_path_buf)));
    let from = from.and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| app.places.home.clone());
    let id = port.id.clone();
    crate::dialogs::folder(app, &from, move |app, folder| app.engine.choose_update(&id, Some(&folder)));
}

/// The game's update where it lies apart, and the game as one file.
pub fn more_of_the_game(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, known: &Known) {
    let Some(g) = &port.game_files else { return };
    let update = g.update.as_ref().and_then(|k| known.settings.get(k)).filter(|v| !v.is_empty());
    if update.is_some() || known.apart.is_some() {
        let hint = tr_with("update-folder-hint", &[("version", &g.version)]);
        row_of(ui, Said { name: &tr("update-folder"), below: update.map_or("", String::as_str), hint: &hint, ..Said::default() }, ROW, |ui| {
            ui.add_enabled_ui(*status == Status::Ready, |ui| {
                if Button::new(&tr(if update.is_some() { "change" } else { "choose" }), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                    choose_update(app, port);
                }
                if update.is_some() && Button::new(&tr("clear"), Kind::Quiet).show(ui).clicked() {
                    app.engine.choose_update(&port.id, None);
                }
            });
        });
    }
    if let Own::Here(p) = &known.own
        && g.archive
    {
        let packed = archive::is_one(p);
        let busy = matches!(status, Status::Working(Stage::Packing(_) | Stage::Spreading(_)));
        let below = if busy { status_words(status) } else { String::new() };
        let (hint, word, picture) = if packed { ("unpack-hint", "unpack", icons::FOLDER_OPEN) } else { ("archive-hint", "compress", icons::ARCHIVE) };
        row_of(ui, Said { name: &tr("archive"), below: &below, hint: &tr(hint), ..Said::default() }, ROW, |ui| {
            if busy {
                if Button::new(&tr("stop"), Kind::Plain).show(ui).clicked() {
                    app.engine.cancel(&port.id);
                }
                return;
            }
            ui.add_enabled_ui(*status == Status::Ready, |ui| {
                if Button::new(&tr(word), Kind::Plain).icon(picture).show(ui).clicked() {
                    let id = port.id.clone();
                    crate::dialogs::folder(app, p.parent().unwrap_or(p), move |app, into| app.ask = Some(if packed { Ask::Unpack { id, into } } else { Ask::Pack { id, into } }));
                }
            });
        });
    }
}

/// Where the port has its shaders and logs, for ports that can have them on another drive.
pub fn cache(app: &mut App, ui: &mut Ui, port: &Port, status: &Status, known: &Known) {
    let Some(at) = known.at.as_ref().filter(|a| a.cache != a.player && port.keeps().is_some_and(|k| k.cache_moved.is_some())) else { return };
    let moved = usual_cache(port, &app.places).is_some_and(|u| u != at.cache);
    row_of(ui, Said { name: &tr("shaders-and-logs"), below: &at.cache.display().to_string(), hint: &tr("shaders-and-logs-hint"), ..Said::default() }, ROW, |ui| {
        ui.add_enabled_ui(*status == Status::Ready, |ui| {
            if Button::new(&tr("move"), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                let id = port.id.clone();
                crate::dialogs::folder(app, &at.cache, move |app, to| app.engine.move_cache(&id, Some(to)));
            }
            if moved && Button::new(&tr("default"), Kind::Quiet).show(ui).clicked() {
                app.engine.move_cache(&port.id, None);
            }
        });
        if Button::new(&tr("open"), Kind::Quiet).enabled(at.cache.is_dir()).show(ui).clicked() {
            crate::open_folder(&at.cache);
        }
    });
}

/// Whether the port is kept up to date without asking.
pub fn automatic(app: &App, ui: &mut Ui, port: &Port) {
    if !app.engine.can_be_automatic(&port.id) {
        return;
    }
    let name = tr("update-automatically");
    row_of(ui, Said { name: &name, hint: &tr("update-automatically-hint"), ..Said::default() }, 54.0, |ui| {
        let mut on = app.state.library.automatic.contains(&port.id);
        if switch(ui, &mut on, &name).changed() {
            app.engine.set_automatic(&port.id, on);
        }
    });
}

/// Shortcuts on the desktop and in the system's menu, and the place in Steam's own list where Steam is. `says` has
/// for each of them what it does and what went wrong with it. Gives the one the player changed and what it is to
/// be. None there is Steam.
pub fn starts(ui: &mut Ui, height: f32, shortcuts: [bool; 2], steam: Option<bool>, says: &dyn Fn(Option<On>) -> [String; 2]) -> Option<(Option<On>, bool)> {
    let shortcuts = [(Some(On::Desktop), "desktop-shortcut", shortcuts[0]), (Some(On::Menu), "menu-shortcut", shortcuts[1])];
    let mut changed = None;
    for (at, name, there) in shortcuts.into_iter().filter(|_| !SHORTCUT.is_empty()).chain(steam.map(|there| (None, "steam-shortcut", there))) {
        let (name, [hint, below]) = (tr(name), says(at));
        row_of(ui, Said { name: &name, below: &below, hint: &hint, ..Said::default() }, height, |ui| {
            let mut now = there;
            if switch(ui, &mut now, &name).changed() {
                changed = Some((at, now));
            }
        });
    }
    changed
}

/// Where the game can be started from besides the launcher.
pub fn shortcuts(app: &App, ui: &mut Ui, port: &Port, known: &Known) {
    let says = |at| {
        let hint = match at {
            Some(On::Desktop) => "desktop-shortcut-hint",
            Some(On::Menu) => "menu-shortcut-hint",
            None => "steam-shortcut-hint",
        };
        [tr(hint), String::new()]
    };
    let Some((at, there)) = starts(ui, 54.0, known.shortcuts, known.steam, &says) else { return };
    let port = port.clone();
    let id = port.id.clone();
    match at {
        Some(on) => app.engine.shortcut(&id, on, there, move || crate::art::shortcut_icon(&port)),
        None => app.engine.in_steam(&id, there, move || (crate::covers::of(&port, crate::theme::fonts()), crate::art::shortcut_icon(&port))),
    }
}

/// Whether the shaders are made for this graphics card. Only the player has that begun.
pub fn shaders(app: &App, ui: &mut Ui, port: &Port, status: &Status, known: &Known) {
    if port.asks().is_none_or(|a| a.shaders.is_none()) {
        return;
    }
    let now = app.state.shaders.get(&port.id).copied().unwrap_or_default();
    let (preparing, below) = match status {
        Status::Working(Stage::Preparing(_)) => (true, status_words(status)),
        _ if !known.own.ready() => (false, tr("not-prepared")),
        _ => (false, tr(match now {
            Shaders::Unknown | Shaders::Asking => "checking",
            Shaders::Missing => "not-prepared",
            Shaders::Ready => "prepared",
            Shaders::Nearly => "nearly-prepared",
        })),
    };
    row_of(ui, Said { name: &tr("shaders"), below: &below, hint: &tr("shaders-hint"), ..Said::default() }, ROW, |ui| {
        if preparing {
            if Button::new(&tr("stop"), Kind::Plain).show(ui).clicked() {
                app.engine.cancel(&port.id);
            }
        } else if matches!(now, Shaders::Missing | Shaders::Nearly) || !known.own.ready() {
            ui.add_enabled_ui(*status == Status::Ready && known.own.ready(), |ui| {
                if Button::new(&tr("prepare"), Kind::Plain).show(ui).clicked() {
                    app.engine.prepare(&port.id);
                }
            });
        }
    });
}

/// The player's own key for the names of the trophies. It is never shown again once it is there.
pub fn trophy_key(app: &mut App, ui: &mut Ui, port: &Port, known: &Known) {
    if !super::takes_key(port) {
        return;
    }
    row_of(ui, Said { name: &tr("trophy-key"), hint: &tr("trophy-key-hint"), ..Said::default() }, ROW, |ui| {
        if known.key {
            if Button::new(&tr("clear"), Kind::Plain).show(ui).clicked() {
                app.engine.forget_key(&port.id);
            }
            words(ui, &tr("saved"), regular(15.0), p().dim);
        } else if Button::new(&tr("enter"), Kind::Plain).icon(icons::KEY).show(ui).clicked() {
            app.typed.clear();
            app.ask = Some(Ask::TrophyKey { id: port.id.clone() });
        }
    });
}
