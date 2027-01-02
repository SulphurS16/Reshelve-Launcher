//! What the controller's buttons do here, along the bottom of the window while one is in use.

use egui::{Align2, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use launcher_core::text::tr;
use launcher_pad::{Button, Family};

use crate::app::{App, Screen};
use crate::icons;
use crate::theme::{bold, icon, medium, p};

pub const HIGH: f32 = 46.0;

/// How a button looks on the controller in hand: a sign from the icons, or a word.
fn sign(b: Button, f: Family) -> (&'static str, bool) {
    match (b, f) {
        (Button::South, Family::PlayStation) => (icons::CLOSE, true),
        (Button::East, Family::PlayStation) => (icons::CIRCLE, true),
        // Nintendo has its A on the right and its B below.
        (Button::South, Family::Switch) | (Button::East, Family::Xbox) => ("B", false),
        (Button::South, Family::Xbox) | (Button::East, Family::Switch) => ("A", false),
        (Button::LeftShoulder, Family::Xbox) => ("LB", false),
        (Button::LeftShoulder, Family::PlayStation) => ("L1", false),
        (Button::LeftShoulder, Family::Switch) => ("L", false),
        (Button::RightShoulder, Family::Xbox) => ("RB", false),
        (Button::RightShoulder, Family::PlayStation) => ("R1", false),
        (Button::RightShoulder, Family::Switch) => ("R", false),
        (Button::North, Family::PlayStation) => (icons::TRIANGLE, true),
        (Button::North, Family::Xbox) => ("Y", false),
        (Button::North, Family::Switch) => ("X", false),
        (Button::Start, Family::Switch) => ("+", false),
        (Button::Start, _) => (icons::LIST, true),
        _ => ("", false),
    }
}

/// Draws one button and gives where it ends.
fn button(ui: &Ui, at: Pos2, b: Button, f: Family) -> f32 {
    let c = p();
    let (text, picture) = sign(b, f);
    let font = if picture { icon(15.0) } else { bold(12.5) };
    let words = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), c.text);
    let wide = (words.size().x + 14.0).max(26.0);
    let place = Rect::from_min_size(pos2(at.x, at.y - 13.0), vec2(wide, 26.0));
    ui.painter().rect(place, 13, c.raised_hover, Stroke::new(1.0, c.line), StrokeKind::Inside);
    ui.painter().text(place.center(), Align2::CENTER_CENTER, text, font, c.text);
    place.right()
}

pub fn show(app: &App, ui: &Ui, at: Rect) {
    let c = p();
    ui.painter().rect_filled(at, 0, c.ground);
    ui.painter().hline(at.x_range(), at.top() + 0.5, Stroke::new(1.0, c.line));
    let page = app.screen != Screen::Settings && app.ask.is_none() && app.browser.is_none();
    let mut all: Vec<(&[Button], String)> = vec![(&[Button::South], tr("select")), (&[Button::East], tr("back"))];
    if page && app.screen != Screen::Home {
        all.push((&[Button::LeftShoulder, Button::RightShoulder], tr("switch-parts")));
    }
    if page {
        all.push(if app.screen == Screen::All { (&[Button::North], tr("search")) } else { (&[Button::Start], tr("play")) });
    }
    let mut x = at.right() - 24.0;
    // From the right, so the first one is where the thumb is.
    for (buttons, does) in all.iter().rev() {
        let words = ui.painter().layout_no_wrap(does.clone(), medium(14.5), c.dim);
        let signs: f32 = buttons.iter().map(|b| button_width(ui, *b, app.family) + 6.0).sum();
        let begin = x - words.size().x - signs - 2.0;
        let mut now = begin;
        for b in *buttons {
            now = button(ui, pos2(now, at.center().y), *b, app.family) + 6.0;
        }
        ui.painter().galley(pos2(now + 2.0, at.center().y - words.size().y / 2.0), words, c.dim);
        x = begin - 26.0;
    }
}

fn button_width(ui: &Ui, b: Button, f: Family) -> f32 {
    let (text, picture) = sign(b, f);
    let font = if picture { icon(15.0) } else { bold(12.5) };
    (ui.painter().layout_no_wrap(text.to_owned(), font, p().text).size().x + 14.0).max(26.0)
}
