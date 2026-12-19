//! The launcher's window: which screen is shown, and what every screen shares.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Key, PointerButton, Ui};
use launcher_core::catalog::Port;
use launcher_core::engine::{Engine, State};
use launcher_core::install::Stage;
use launcher_core::net::Net;
use launcher_core::platform::{Places, Window};
use launcher_core::settings::{Settings, WindowSize};
use launcher_core::text::{self, tr, tr_with};

use crate::art::Art;
use crate::{screens, theme, widgets};

#[derive(Clone, PartialEq, Debug)]
pub enum Screen {
    Library,
    Game(String),
    Settings,
}

/// What a port is doing, as its card and its page say it.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Coming,
    NotInstalled,
    Ready,
    Working(Stage),
}

/// A question over the page.
#[derive(Clone, Debug)]
pub enum Ask {
    Install { id: String, folder: PathBuf },
    Uninstall { id: String, with_saves: bool },
}

pub struct App {
    pub places: Places,
    pub settings: Settings,
    pub engine: Engine,
    /// The engine's state as this frame shows it.
    pub state: Arc<State>,
    pub ask: Option<Ask>,
    pub art: Art,
    pub screen: Screen,
    /// Where Back goes.
    before: Vec<Screen>,
    /// The control the arrow keys and a controller start from.
    pub first: Option<egui::Id>,
    window: Option<Window>,
    /// A test run's window stays behind every other one.
    behind: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, places: Places, settings: Settings, ports: Vec<Port>, net: Net, behind: bool) -> App {
        theme::install_fonts(&cc.egui_ctx);
        text::choose(settings.language.as_deref());
        let window = raw_window(cc);
        let wake = cc.egui_ctx.clone();
        let engine = Engine::start(places.clone(), ports, net, settings.library(&places), move || wake.request_repaint());
        let state = engine.state();
        let mut app = App { engine, state, ask: None, art: Art::default(), screen: Screen::Library, before: Vec::new(), first: None, window, behind, places, settings };
        app.apply_look(&cc.egui_ctx);
        app
    }

    pub fn apply_look(&mut self, ctx: &egui::Context) {
        theme::apply(ctx, self.settings.look);
        if let Some(w) = &self.window {
            w.colour_title_bar(theme::rgb(theme::p().ground), theme::rgb(theme::p().text));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if theme::p().dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.places);
    }

    pub fn status(&self, port: &Port) -> Status {
        if let Some(j) = self.state.jobs.get(&port.id) {
            Status::Working(j.stage)
        } else if self.state.installed(&port.id).is_some() {
            Status::Ready
        } else if port.here().is_some() {
            Status::NotInstalled
        } else {
            Status::Coming
        }
    }

    /// Asks where a port should go, with the usual place filled in.
    pub fn ask_install(&mut self, port: &Port) {
        let folder = self.engine.folder_in(port, &self.settings.library(&self.places));
        self.ask = Some(Ask::Install { id: port.id.clone(), folder });
    }

    pub fn go(&mut self, to: Screen) {
        log::debug!("to {to:?}");
        self.before.push(std::mem::replace(&mut self.screen, to));
        self.first = None;
    }

    pub fn back(&mut self) {
        if let Some(s) = self.before.pop() {
            log::debug!("back to {s:?}");
            self.screen = s;
            self.first = None;
        }
    }

    /// Back by Escape, Backspace or the mouse's back button, and which of mouse and keys is in use.
    fn keys(&mut self, ctx: &egui::Context) {
        let (moves, mouse, back) = ctx.input(|i| {
            let moves = [Key::Tab, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|k| i.key_pressed(*k));
            let mouse = i.pointer.delta().length_sq() > 0.5 || i.pointer.any_pressed();
            (moves, mouse, i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Extra1))
        });
        if moves {
            widgets::set_keys_in_use(ctx, true);
            if ctx.memory(|m| m.focused().is_none()) && let Some(id) = self.first {
                // The first press only shows where the player is. The next one moves on from there.
                ctx.memory_mut(|m| {
                    m.request_focus(id);
                    m.move_focus(egui::FocusDirection::None);
                });
            }
        } else if mouse {
            widgets::set_keys_in_use(ctx, false);
        }
        if back && self.ask.is_none() && !egui::Popup::is_any_open(ctx) {
            self.back();
        }
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        if self.behind {
            return;
        }
        let now = ctx.input(|i| {
            let v = i.viewport();
            v.inner_rect.filter(|_| v.minimized != Some(true)).map(|r| WindowSize { width: r.width(), height: r.height(), maximized: v.maximized.unwrap_or(false) })
        });
        if let Some(mut now) = now {
            // The size to come back to is the one before it was maximized.
            if let (true, Some(old)) = (now.maximized, self.settings.window) {
                (now.width, now.height) = (old.width, old.height);
            }
            self.settings.window = Some(now);
        }
    }
}

#[cfg(windows)]
fn raw_window(cc: &eframe::CreationContext) -> Option<Window> {
    use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(Window::from_raw(h.hwnd.get())),
        _ => None,
    }
}

#[cfg(not(windows))]
fn raw_window(_: &eframe::CreationContext) -> Option<Window> {
    None
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.behind && let Some(w) = &self.window {
            w.send_to_back();
        }
        self.state = self.engine.state();
        self.keys(&ctx);
        self.remember_window(&ctx);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::p().ground)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            match self.screen.clone() {
                Screen::Library => screens::library::show(self, ui),
                Screen::Game(id) => screens::game::show(self, ui, &id),
                Screen::Settings => screens::settings::show(self, ui),
            }
        });
        screens::ask::show(self, &ctx);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::p().ground.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if !self.behind {
            self.save_settings();
        }
        self.engine.finish();
        log::info!("closed");
    }
}

/// How a state is said.
pub fn status_words(s: &Status) -> String {
    tr(match s {
        Status::Coming => "coming",
        Status::NotInstalled => "not-installed",
        Status::Ready => "ready",
        Status::Working(Stage::Downloading(done, all)) => {
            let percent = (*done as f64 / (*all).max(1) as f64 * 100.0).floor();
            return tr_with("downloading", &[("percent", &format!("{percent}"))]);
        }
        Status::Working(Stage::Starting) => "starting",
        Status::Working(Stage::Checking) => "checking",
        Status::Working(Stage::Unpacking) => "unpacking",
        Status::Working(Stage::Removing) => "removing",
    })
}

/// How far a stage is, from 0 to 1, where that can be said.
pub fn part(stage: &Stage) -> Option<f32> {
    match stage {
        Stage::Downloading(done, all) => Some((*done as f64 / (*all).max(1) as f64) as f32),
        _ => None,
    }
}
