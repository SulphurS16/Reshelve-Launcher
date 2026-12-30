//! Every key and button of the game. A key is given by pressing it, a controller's button is taken from a
//! list, so that one can be changed without the controller at hand.

use egui::{Align, Context, Event, Id, Key as Pressed, Layout, PointerButton, Rect, Sense, Ui, UiBuilder, vec2};
use launcher_core::catalog::{KeyNames, Keys, Port};
use launcher_core::engine::Known;
use launcher_core::keys::{self, Hand, Key, called, takes, with_modifiers};
use launcher_core::platform;
use launcher_core::text::{tr, tr_with};
use launcher_core::words::say;

use crate::app::{App, Ask};
use crate::theme::{medium, p, regular};
use crate::widgets::{Button, Kind, Said, cell, dialog, pick, row_of, text, words};

const ROW: f32 = 50.0;
const HEAD: f32 = 34.0;
const GAP: f32 = 56.0;

/// What an input is called, as it stands on the player's own keyboard.
fn name(k: &Keys, input: &str) -> String {
    called(k, input, &platform::sign_on)
}

/// Everything a control is given to, or that it has nothing.
fn all_of(k: &Keys, inputs: &[String]) -> String {
    if inputs.is_empty() { tr("no-key") } else { inputs.iter().map(|i| name(k, i)).collect::<Vec<_>>().join(", ") }
}

pub fn show(app: &mut App, ui: &mut Ui, port: &Port, known: &Known, off: bool) {
    let Some(k) = &port.keys else { return };
    let width = ui.available_width();
    let across = if width >= 1200.0 { 2 } else { 1 };
    let wide = if across == 2 { (width - GAP) / 2.0 } else { width.min(900.0) };
    let each = k.controls.len().div_ceil(across);
    // Some ports give a control a second key too.
    let slots: &[Option<usize>] = if k.second { &[Some(1), Some(0)] } else { &[None] };
    let cell_wide = (wide * if k.second { 0.23 } else { 0.32 }).clamp(130.0, 210.0);
    let (all, _) = ui.allocate_exact_size(vec2(width, HEAD + each as f32 * ROW), Sense::hover());
    let pad: Vec<(String, String)> = k.pad.iter().map(|(n, _)| (n.clone(), name(k, n))).chain([(String::new(), tr("no-key"))]).collect();
    let mut new: Option<(usize, Option<String>)> = None;
    for column in 0..across {
        let at = Rect::from_min_size(all.min + vec2(column as f32 * (wide + GAP), 0.0), vec2(wide, all.height()));
        ui.new_child(UiBuilder::new().max_rect(at).id_salt(("keys", column))).scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 0.0);
            ui.allocate_ui_with_layout(vec2(wide, HEAD), Layout::right_to_left(Align::Center), |ui| {
                for t in ["controller", "second-key", "keyboard-and-mouse"].into_iter().filter(|t| k.second || *t != "second-key") {
                    ui.allocate_ui_with_layout(vec2(cell_wide, HEAD), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(cell_wide);
                        words(ui, &tr(t), medium(14.0), p().dim);
                    });
                }
            });
            if off {
                ui.disable();
            }
            for (i, c) in k.controls.iter().enumerate().skip(column * each).take(each) {
                let label = say(&c.label);
                let hint = c.hint.as_ref().map(|t| say(t)).unwrap_or_default();
                row_of(ui, Said { name: &label, hint: &hint, ..Said::default() }, ROW, |ui| {
                    let of = |all: &[keys::Inputs]| all.get(i).cloned().unwrap_or_default();
                    let (hand, button) = (of(&known.keys.keys), of(&known.keys.pad));
                    let mut now = button.first().cloned().unwrap_or_default();
                    ui.add_enabled_ui(takes(k, i, Hand::Pad), |ui| {
                        // Where a control has several buttons all of them are said.
                        let mut pad = pad.clone();
                        if let (true, Some(one)) = (button.len() > 1, pad.iter_mut().find(|(n, _)| *n == now)) {
                            one.1 = all_of(k, &button);
                        }
                        if pick(ui, &mut now, &pad, &format!("{label}, {}", tr("controller")), cell_wide, &|_| false) {
                            new = Some((i, Some(now.clone()).filter(|n| !n.is_empty())));
                        }
                    });
                    for slot in slots.iter().copied() {
                        let name = if slot == Some(1) { format!("{label}, {}", tr("second-key")) } else { label.clone() };
                        ui.add_enabled_ui(takes(k, i, Hand::Keys), |ui| {
                            if cell(ui, &all_of(k, in_slot(&hand, slot)), &name, cell_wide).clicked() {
                                app.ask = Some(Ask::Key { id: port.id.clone(), control: i, slot, since: ui.ctx().cumulative_frame_nr() });
                            }
                        });
                    }
                });
            }
        });
    }
    if let Some((control, input)) = new {
        app.engine.bind(&port.id, control, Hand::Pad, None, input);
    }
    ui.add_space(24.0);
    ui.add_enabled_ui(!off, |ui| {
        if Button::new(&tr("reset-keys"), Kind::Plain).show(ui).clicked() {
            app.engine.reset_keys(&port.id);
        }
    });
}

/// The inputs a place shows: all of them, or the first or second one alone.
fn in_slot(all: &[String], slot: Option<usize>) -> &[String] {
    match slot {
        Some(n) => all.get(n..n + 1).unwrap_or_default(),
        None => all,
    }
}

/// Waits for the new key. Says whether the dialog is over.
pub fn ask(app: &App, ctx: &Context, id: &str, control: usize, slot: Option<usize>, since: u64) -> bool {
    let Some((port, known)) = app.engine.port(id).cloned().zip(app.state.known.get(id).cloned()) else { return true };
    let Some(k) = &port.keys else { return true };
    let Some(c) = k.controls.get(control) else { return true };
    let label = say(&c.label);
    let now = known.keys.keys.get(control).map(|i| all_of(k, in_slot(i, slot))).unwrap_or_default();
    let (mut none, mut cancel, mut buttons) = (false, false, Rect::NOTHING);
    // Looked at first, because a dialog takes the key for itself.
    let keeps = ctx.input(|i| i.key_pressed(Pressed::Escape));
    dialog(ctx, "key", &label, |ui| {
        text(ui, &tr_with("press-new-key", &[("name", &label), ("now", &now)]), regular(16.0), p().dim);
        ui.add_space(24.0);
        let r = ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
            none = Button::new(&tr("no-key"), Kind::Plain).show(ui).clicked();
            cancel = Button::new(&tr("cancel"), Kind::Quiet).show(ui).clicked();
        });
        buttons = r.response.rect;
        // A key pressed here is meant for the game, never for a button.
        ui.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
    });
    if none {
        app.engine.bind(id, control, Hand::Keys, slot, None);
    }
    if none || cancel || keeps {
        return true;
    }
    // The press that opened this isn't the answer yet.
    if ctx.cumulative_frame_nr() <= since {
        return false;
    }
    match pressed(ctx, k.names, buttons) {
        Some(input) => {
            app.engine.bind(id, control, Hand::Keys, slot, Some(input));
            true
        }
        None => false,
    }
}

/// What the player has just pressed, as the port's file calls it. Shift, Ctrl and Alt count once they are
/// let go, because they may be held for another key.
fn pressed(ctx: &Context, names: KeyNames, buttons: Rect) -> Option<String> {
    let held = Id::unique("held-modifier");
    let events = ctx.input(|i| i.events.clone());
    for e in events {
        let (key, holds) = match e {
            Event::Key { key, physical_key, pressed: true, repeat: false, .. } => (key_of(names, key, physical_key), modifier(key).is_some()),
            Event::Key { key, pressed: false, .. } if ctx.data(|d| d.get_temp::<Pressed>(held)) == Some(key) => {
                ctx.data_mut(|d| d.remove::<Pressed>(held));
                return keys::name(names, key_of(names, key, None)?);
            }
            Event::PointerButton { pos, button, pressed: true, .. } if !buttons.contains(pos) => {
                let n = match button {
                    PointerButton::Primary => 1,
                    PointerButton::Secondary => 2,
                    PointerButton::Middle => 3,
                    PointerButton::Extra1 => 4,
                    PointerButton::Extra2 => 5,
                };
                (Some(Key::Mouse(n)), false)
            }
            Event::MouseWheel { delta, .. } if delta.y != 0.0 => (Some(if delta.y > 0.0 { Key::WheelUp } else { Key::WheelDown }), false),
            _ => continue,
        };
        if holds && with_modifiers(names) {
            if let Event::Key { key, .. } = e {
                ctx.data_mut(|d| d.insert_temp(held, key));
            }
            continue;
        }
        let Some(name) = key.and_then(|k| keys::name(names, k)) else { continue };
        let with = ctx.data_mut(|d| {
            let with = d.get_temp::<Pressed>(held);
            d.remove::<Pressed>(held);
            with
        });
        let with = with.and_then(modifier);
        return Some(with.map_or_else(|| name.clone(), |m| format!("{m}+{name}")));
    }
    None
}

fn modifier(key: Pressed) -> Option<&'static str> {
    Some(match key {
        Pressed::ShiftLeft | Pressed::ShiftRight => "Shift",
        Pressed::ControlLeft | Pressed::ControlRight => "Ctrl",
        Pressed::AltLeft | Pressed::AltRight => "Alt",
        _ => return None,
    })
}

/// The window library's key as the ports' files know it. `place` is the key an American keyboard has there.
fn key_of(names: KeyNames, key: Pressed, place: Option<Pressed>) -> Option<Key> {
    let sign = |k: Pressed| k.name().chars().next().filter(|c| k.name().len() == 1 && c.is_ascii_alphanumeric());
    // Letters go by what stands on them, or by their place where a file has them so. Everything else goes
    // by its place.
    let k = if names != KeyNames::Iss && sign(key).is_some() { key } else { place.unwrap_or(key) };
    if let Some(c) = sign(k) {
        return Some(if c.is_ascii_digit() { platform::number_pad().map_or(Key::Letter(c), Key::Pad) } else { Key::Letter(c) });
    }
    if let Some(n) = k.name().strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| *n <= 24) {
        return Some(Key::Function(n));
    }
    Some(Key::Named(match k {
        Pressed::Space => "Space",
        Pressed::Enter => "Enter",
        Pressed::Tab => "Tab",
        Pressed::Backspace => "Backspace",
        Pressed::ArrowUp => "Up Arrow",
        Pressed::ArrowDown => "Down Arrow",
        Pressed::ArrowLeft => "Left Arrow",
        Pressed::ArrowRight => "Right Arrow",
        Pressed::ShiftLeft => "Left Shift",
        Pressed::ShiftRight => "Right Shift",
        Pressed::ControlLeft => "Left Ctrl",
        Pressed::ControlRight => "Right Ctrl",
        Pressed::AltLeft => "Left Alt",
        Pressed::AltRight => "Right Alt",
        Pressed::Insert => "Insert",
        Pressed::Delete => "Delete",
        Pressed::Home => "Home",
        Pressed::End => "End",
        Pressed::PageUp => "Page Up",
        Pressed::PageDown => "Page Down",
        Pressed::CapsLock => "Caps Lock",
        Pressed::Minus => "-",
        Pressed::Equals => "=",
        Pressed::OpenBracket => "[",
        Pressed::CloseBracket => "]",
        Pressed::Semicolon => ";",
        Pressed::Quote => "'",
        Pressed::Comma => ",",
        Pressed::Period => ".",
        Pressed::Slash => "/",
        Pressed::Backslash => "\\",
        Pressed::Backtick => "`",
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_by_their_letter_or_their_place() {
        // A German keyboard has Z where an American one has Y.
        let of = |n, k, p| keys::name(n, key_of(n, k, Some(p)).unwrap()).unwrap();
        assert_eq!(of(KeyNames::Iss, Pressed::Z, Pressed::Y), "Y");
        assert_eq!(of(KeyNames::Sotc, Pressed::Z, Pressed::Y), "Z");
        assert_eq!([of(KeyNames::Regaliant, Pressed::F5, Pressed::F5), of(KeyNames::Iss, Pressed::ShiftLeft, Pressed::ShiftLeft), of(KeyNames::Sotc, Pressed::Num7, Pressed::Num7)], ["F5", "LeftShift", "7"]);
        // Every name given here is one the files know.
        for k in Pressed::ALL {
            if let Some(key) = key_of(KeyNames::Iss, *k, None) {
                assert!([KeyNames::Regaliant, KeyNames::Sotc, KeyNames::Iss].iter().all(|n| keys::name(*n, key).is_some_and(|t| !t.is_empty())), "{k:?}");
            }
        }
    }
}
