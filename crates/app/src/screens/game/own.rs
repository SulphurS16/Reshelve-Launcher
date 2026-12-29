//! What a game needs besides its settings: the player's own copy of it, the shaders for their graphics
//! card, and the key that opens the names of a PS4 game's trophies.

use egui::Ui;
use launcher_core::catalog::Port;
use launcher_core::engine::{Known, Shaders};
use launcher_core::game_files::Own;
use launcher_core::install::Stage;
use launcher_core::text::tr;
use launcher_core::words::heard;

use crate::app::{App, Ask, Status, status_words};
use crate::icons;
use crate::theme::{p, regular};
use crate::widgets::{Button, Kind, Said, row_of, words};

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
    row_of(ui, Said { name: &tr("game-folder"), below: &below, ..Said::default() }, ROW, |ui| {
        ui.add_enabled_ui(*status == Status::Ready, |ui| {
            let here = known.own.path().is_some();
            if Button::new(&tr(if here { "change" } else { "choose" }), Kind::Plain).icon(icons::FOLDER_OPEN).show(ui).clicked() {
                super::choose_game(app, port);
            }
        });
        if let Own::Here(p) = &known.own {
            if port.asks().is_some_and(|a| a.whole.is_some()) {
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

/// Whether the shaders are made for this graphics card. Only the player has that begun.
pub fn shaders(app: &App, ui: &mut Ui, port: &Port, status: &Status, known: &Known) {
    if !port.asks().is_some_and(|a| a.shaders.is_some()) {
        return;
    }
    let now = app.state.shaders.get(&port.id).copied().unwrap_or_default();
    let (preparing, below) = match status {
        Status::Working(Stage::Preparing(_)) => (true, status_words(status)),
        _ if !known.own.ready() => (false, tr("not-prepared")),
        _ => (false, tr(match now {
            Shaders::Unknown | Shaders::Asking => "checking",
            Shaders::Missing => "not-prepared",
            Shaders::Ready => "ready",
            Shaders::Nearly => "nearly-prepared",
        })),
    };
    row_of(ui, Said { name: &tr("shaders"), below: &below, ..Said::default() }, ROW, |ui| {
        if preparing {
            if Button::new(&tr("stop"), Kind::Plain).show(ui).clicked() {
                app.engine.cancel(&port.id);
            }
        } else if matches!(now, Shaders::Missing | Shaders::Nearly) || !known.own.ready() {
            ui.add_enabled_ui(*status == Status::Ready && known.own.ready(), |ui| {
                if Button::new(&tr("prepare"), Kind::Plain).icon(icons::LIGHTNING).show(ui).clicked() {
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
