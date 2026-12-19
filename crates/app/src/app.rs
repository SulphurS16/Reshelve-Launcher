//! The launcher's window: which screen is shown, and what every screen shares.

use egui::{Key, PointerButton, Ui};
use launcher_core::catalog::{self, Port};
use launcher_core::library::Library;
use launcher_core::platform::{Places, Window};
use launcher_core::settings::{Settings, WindowSize};
use launcher_core::text::{self, tr};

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
}

pub struct App {
    pub places: Places,
    pub settings: Settings,
    pub ports: Vec<Port>,
    pub library: Library,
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
    pub fn new(cc: &eframe::CreationContext, places: Places, settings: Settings, behind: bool) -> App {
        theme::install_fonts(&cc.egui_ctx);
        text::choose(settings.language.as_deref());
        let window = raw_window(cc);
        let library = Library::load(&places);
        let mut app = App { ports: catalog::load(), library, art: Art::default(), screen: Screen::Library, before: Vec::new(), first: None, window, behind, places, settings };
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
        if self.library.ports.contains_key(&port.id) {
            Status::Ready
        } else if port.repository.is_some() && port.here().is_some() {
            Status::NotInstalled
        } else {
            Status::Coming
        }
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
        if back && !egui::Popup::is_any_open(ctx) {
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
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::p().ground.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if !self.behind {
            self.save_settings();
        }
        log::info!("closed");
    }
}

/// How a state is said.
pub fn status_words(s: &Status) -> String {
    tr(match s {
        Status::Coming => "coming",
        Status::NotInstalled => "not-installed",
        Status::Ready => "ready",
    })
}
