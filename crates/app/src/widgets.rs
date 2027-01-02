//! The launcher's own controls. Each one can be reached by keyboard and controller, shows when it is
//! chosen that way, and has a name for screen readers (which is also how a scripted run finds it).

use egui::accesskit::Role;
use egui::{Align2, Color32, CornerRadius, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::art::smooth;
use crate::icons;
use crate::theme::{BUTTON_RADIUS, CARD_RADIUS, ON_PICTURE, bold, icon, icon_full, medium, mix, p, regular};

/// How long a control takes to light up under the mouse, and a switch to go over.
const SOON: f32 = 0.12;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one that matters most on the screen.
    Main,
    Plain,
    /// No ground until it is pointed at.
    Quiet,
    /// On a picture, which is dark in both looks.
    Glass,
    /// Takes something away.
    Danger,
}

/// Room for a control, known by its name and not by how many came before it: when something appears
/// above a button while the player clicks it, it is still the same button.
fn place(ui: &mut Ui, size: Vec2, name: &str, sense: Sense) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(name);
    ui.data_mut(|d| d.insert_temp(Id::unique("last-placed"), id));
    (rect, ui.interact(rect, id, sense))
}

/// The control that was drawn last.
pub fn last_placed(ui: &Ui) -> Option<Id> {
    ui.data(|d| d.get_temp(Id::unique("last-placed")))
}

/// For the arrow keys the last control is as wide as its line. Otherwise they would miss it on the way from
/// something on the other side.
pub fn widen(ui: &Ui, line: Rect) {
    if let Some(id) = last_placed(ui) {
        ui.ctx().check_for_id_clash(id, line, "line");
    }
}

pub struct Button<'a> {
    pub label: &'a str,
    pub icon: Option<&'a str>,
    /// The icon's own colour, where it isn't the words'.
    pub tint: Option<Color32>,
    pub kind: Kind,
    pub big: bool,
    pub enabled: bool,
    /// The label is only said when the button is pointed at, and to screen readers.
    pub only_icon: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str, kind: Kind) -> Button<'a> {
        Button { label, icon: None, tint: None, kind, big: false, enabled: true, only_icon: false }
    }

    pub fn only_icon(self, icon: &'a str) -> Button<'a> {
        Button { icon: Some(icon), only_icon: true, ..self }
    }

    pub fn icon(self, icon: &'a str) -> Button<'a> {
        Button { icon: Some(icon), ..self }
    }

    pub fn big(self) -> Button<'a> {
        Button { big: true, ..self }
    }

    pub fn enabled(self, enabled: bool) -> Button<'a> {
        Button { enabled, ..self }
    }

    pub fn size(&self, ui: &Ui) -> Vec2 {
        let (height, font, pad) = if self.big { (50.0, bold(17.0), 28.0) } else { (38.0, medium(15.0), 16.0) };
        if self.only_icon {
            return Vec2::splat(height);
        }
        let text = ui.painter().layout_no_wrap(self.label.to_owned(), font, p().text).size().x;
        vec2(text + 2.0 * pad + if self.icon.is_some() { height * 0.5 + 4.0 } else { 0.0 }, height)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = self.size(ui);
        let (rect, response) = place(ui, size, self.label, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint(ui, rect, &response);
        if self.only_icon { response.on_hover_text(self.label) } else { response }
    }

    /// This button as it comes out of a single icon and goes back into it, with `open` from 0 to 1. It
    /// stays the same one all the way, known as `name`, whatever it says.
    pub fn out_of(self, ui: &mut Ui, picture: &str, name: &str, open: f32) -> Response {
        let full = self.size(ui);
        let (rect, response) = place(ui, vec2(egui::lerp(full.y..=full.x, open), full.y), name, Sense::click());
        let says = if open > 0.5 { self.label } else { name };
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, says));
        let text = self.ground(ui, rect, &response);
        let within = |seen: f32| {
            let mut painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            painter.multiply_opacity(seen);
            painter
        };
        // Where the icon goes, the new one comes, and the words after it.
        within(1.0 - smooth(0.0, 0.4, open)).text(pos2(rect.left() + full.y / 2.0, rect.center().y), Align2::CENTER_CENTER, picture, icon(full.y * 0.45), text);
        let whole = Rect::from_min_size(rect.min - vec2(13.0 * (1.0 - open), 0.0), full);
        self.contents(&within(smooth(0.2, 0.9, open)), whole, text);
        focus_ring(ui, &response, rect, BUTTON_RADIUS);
        if open > 0.5 { response } else { response.on_hover_text(name) }
    }

    fn paint(&self, ui: &Ui, rect: Rect, response: &Response) {
        let (label, enabled) = (self.label.to_owned(), self.enabled);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
        if !ui.is_rect_visible(rect) {
            return;
        }
        let text = self.ground(ui, rect, response);
        if let (true, Some(i)) = (self.only_icon, self.icon) {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, i, icon(rect.height() * 0.45), text);
        } else {
            self.contents(ui.painter(), rect, text);
        }
        focus_ring(ui, response, rect, BUTTON_RADIUS);
    }

    /// What is under the words. Gives back their colour.
    fn ground(&self, ui: &Ui, rect: Rect, response: &Response) -> Color32 {
        // The big ones are on a picture.
        let c = if self.big { ON_PICTURE } else { p() };
        let t = hover(ui, response);
        let (fill, text) = match self.kind {
            Kind::Main => (mix(c.accent, c.accent_hover, t), c.on_accent),
            Kind::Plain => (mix(c.raised, c.raised_hover, t), c.text),
            Kind::Quiet => (c.raised_hover.gamma_multiply(t), mix(c.dim, c.text, t)),
            Kind::Glass => (mix(Color32::from_black_alpha(120), Color32::from_black_alpha(190), t), mix(Color32::from_rgb(226, 229, 235), Color32::WHITE, t)),
            Kind::Danger => (mix(c.bad, c.text, 0.15 * t), c.ground),
        };
        let fade = if self.enabled { 1.0 } else { 0.45 };
        let held = response.is_pointer_button_down_on();
        let fill = if held && self.kind != Kind::Glass { mix(fill, c.ground, 0.18) } else { fill };
        let painter = ui.painter();
        painter.rect_filled(rect, BUTTON_RADIUS, fill.gamma_multiply(fade));
        let line = match self.kind {
            Kind::Plain => Some(c.line),
            Kind::Glass => Some(Color32::from_white_alpha(26)),
            _ => None,
        };
        if let Some(l) = line {
            painter.rect_stroke(rect, BUTTON_RADIUS, Stroke::new(1.0, l.gamma_multiply(fade)), StrokeKind::Inside);
        }
        text.gamma_multiply(fade)
    }

    /// The icon and the words, in the middle of their place.
    fn contents(&self, painter: &egui::Painter, rect: Rect, text: Color32) {
        let font = if self.big { bold(17.0) } else { medium(15.0) };
        let galley = painter.layout_no_wrap(self.label.to_owned(), font, text);
        let picture = self.icon.map(|i| {
            let size = rect.height() * 0.46;
            let full = self.kind == Kind::Main || [icons::GITHUB, icons::DISCORD, icons::STAR].contains(&i);
            let font = if full { icon_full(size) } else { icon(size) };
            painter.layout_no_wrap(i.to_owned(), font, self.tint.unwrap_or(text))
        });
        let gap = if picture.is_some() { 9.0 } else { 0.0 };
        let width = galley.size().x + picture.as_ref().map_or(0.0, |g| g.size().x) + gap;
        let mut x = rect.center().x - width / 2.0;
        if let Some(g) = picture {
            let w = g.size().x;
            painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, text);
            x += w + gap;
        }
        painter.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, text);
    }
}

/// A round button that is only an icon. Its name shows when it is pointed at.
pub fn icon_button(ui: &mut Ui, picture: &str, name: &str) -> Response {
    round_button(ui, picture, name, None)
}

/// The same on a picture, which is dark in both looks.
pub fn icon_button_on_picture(ui: &mut Ui, picture: &str, name: &str) -> Response {
    round_button(ui, picture, name, Some(Color32::from_black_alpha(110)))
}

fn round_button(ui: &mut Ui, picture: &str, name: &str, ground: Option<Color32>) -> Response {
    let (rect, response) = place(ui, Vec2::splat(42.0), name, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let c = p();
    let t = hover(ui, &response);
    let (fill, colour) = match ground {
        Some(g) => (mix(g, Color32::from_black_alpha(190), t), mix(Color32::from_rgb(205, 210, 220), Color32::WHITE, t)),
        None => (c.raised_hover.gamma_multiply(t), mix(c.dim, c.text, t)),
    };
    ui.painter().rect_filled(rect, 21, fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, picture, icon(23.0), colour);
    focus_ring(ui, &response, rect, 21);
    response.on_hover_text(name)
}

/// On or off.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (rect, mut response) = place(ui, vec2(46.0, 26.0), name, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, name));
    let c = p();
    let t = ui.ctx().animate_bool_with_time(response.id.with("on"), *on, SOON);
    let off = mix(c.raised_hover, c.dim, 0.25 + 0.2 * hover(ui, &response));
    ui.painter().rect_filled(rect, 13, mix(off, c.accent, t));
    let x = egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 9.5, mix(c.text, c.on_accent, if c.dark { t } else { 1.0 }));
    focus_ring(ui, &response, rect, 13);
    response
}

/// A few choices side by side, one of them chosen.
pub fn choices<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, all: &[(T, String)], name: &str) -> bool {
    let c = p();
    let font = medium(14.5);
    let widths: Vec<f32> = all.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.clone(), font.clone(), c.text).size().x + 30.0).collect();
    let size = vec2(widths.iter().sum::<f32>() + 6.0, 38.0);
    // One stop for the keys, where left and right take another one, and Enter the next.
    let (rect, whole) = place(ui, size, name, Sense::focusable_noninteractive());
    ui.painter().rect(rect, BUTTON_RADIUS, c.raised, Stroke::new(1.0, c.line), StrokeKind::Inside);
    let mut changed = false;
    if whole.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(whole.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let now = all.iter().position(|(v, _)| v == value).unwrap_or(0);
        let (by, on) = ui.input(|i| (i.num_presses(egui::Key::ArrowRight) as isize - i.num_presses(egui::Key::ArrowLeft) as isize, i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)));
        let to = if on { (now + 1) % all.len() } else { now.saturating_add_signed(by).min(all.len() - 1) };
        changed = to != now;
        *value = all[to].0;
    }
    let mut x = rect.left() + 3.0;
    for (i, ((v, label), w)) in all.iter().zip(&widths).enumerate() {
        let part = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, rect.height() - 6.0));
        x += w;
        let response = ui.interact(part, whole.id.with(i), Sense::CLICK);
        if response.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        let chosen = *value == *v;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, label));
        let t = hover(ui, &response);
        let (ground, words) = if chosen { (c.accent, c.on_accent) } else { (c.raised_hover.gamma_multiply(0.6 * t), mix(c.dim, c.text, t)) };
        ui.painter().rect_filled(part, BUTTON_RADIUS - 3, ground);
        ui.painter().text(part.center(), Align2::CENTER_CENTER, label, font.clone(), words);
    }
    whole.widget_info(|| WidgetInfo::labeled(Role::RadioGroup, ui.is_enabled(), name));
    focus_ring(ui, &whole, rect, BUTTON_RADIUS);
    changed
}

/// A place that holds something and can be pressed to give it something else.
pub fn cell(ui: &mut Ui, holds: &str, name: &str, width: f32) -> Response {
    let c = p();
    let (rect, response) = place(ui, vec2(width, 38.0), name, Sense::click());
    response.widget_info(|| WidgetInfo { current_text_value: Some(holds.to_owned()), ..WidgetInfo::labeled(Role::Button, ui.is_enabled(), name) });
    let t = hover(ui, &response);
    ui.painter().rect(rect, BUTTON_RADIUS, mix(c.raised, c.raised_hover, t), Stroke::new(1.0, c.line), StrokeKind::Inside);
    let mut job = egui::text::LayoutJob::simple_singleline(holds.to_owned(), regular(15.0), c.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 26.0);
    let g = ui.painter().layout_job(job);
    let cut = g.elided;
    ui.painter().galley(pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, c.text);
    focus_ring(ui, &response, rect, BUTTON_RADIUS);
    if cut { response.on_hover_text(holds) } else { response }
}

/// One choice out of a list that opens. `again` says of which the chosen one counts too when it is taken
/// once more.
pub fn pick<T: Clone + PartialEq>(ui: &mut Ui, value: &mut T, all: &[(T, String)], name: &str, width: f32, again: &dyn Fn(&T) -> bool) -> bool {
    let c = p();
    let now = all.iter().find(|(v, _)| v == value).map_or("", |(_, l)| l.as_str()).to_owned();
    let (rect, response) = place(ui, vec2(width, 38.0), name, Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, true, name);
        info.current_text_value = Some(now.clone());
        info
    });
    let t = hover(ui, &response);
    ui.painter().rect(rect, BUTTON_RADIUS, mix(c.raised, c.raised_hover, t), Stroke::new(1.0, c.line), StrokeKind::Inside);
    let inside = ui.painter().with_clip_rect(rect.shrink2(vec2(12.0, 0.0)).with_max_x(rect.right() - 34.0));
    inside.text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, &now, regular(15.0), c.text);
    ui.painter().text(pos2(rect.right() - 20.0, rect.center().y), Align2::CENTER_CENTER, icons::CARET_DOWN, icon(15.0), c.dim);
    focus_ring(ui, &response, rect, BUTTON_RADIUS);

    let mut changed = false;
    // Long names, such as those of sound devices, are read in full here.
    let longest = all.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.clone(), medium(15.0), c.text).size().x).fold(0.0, f32::max);
    menu(ui, &response, (longest + 52.0).clamp(width, width.max(440.0)), |ui, start| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (v, label) in all {
                let chosen = v == value;
                let (line, r) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, chosen, label));
                let t = hover(ui, &r);
                ui.painter().rect_filled(line, BUTTON_RADIUS - 3, p().raised_hover.gamma_multiply(t));
                ui.painter().text(pos2(line.left() + 10.0, line.center().y), Align2::LEFT_CENTER, label, if chosen { medium(15.0) } else { regular(15.0) }, p().text);
                if chosen {
                    ui.painter().text(pos2(line.right() - 14.0, line.center().y), Align2::CENTER_CENTER, icons::CHECK, icon(15.0), p().accent);
                }
                focus_ring(ui, &r, line.shrink(4.0), BUTTON_RADIUS - 6);
                if start && chosen {
                    r.request_focus();
                }
                if r.clicked() {
                    changed = !chosen || again(v);
                    *value = v.clone();
                    ui.close();
                }
            }
        });
    });
    changed
}

/// A list or a small menu under its button. Opened by keyboard, the arrow keys stay in it until it
/// closes and then go on from its button. `start` says when its first or chosen line should take them.
pub fn menu(ui: &Ui, button: &Response, width: f32, content: impl FnOnce(&mut Ui, bool)) {
    let (enter, open) = (button.id.with("enter"), button.id.with("open"));
    let keys = keys_in_use(ui.ctx());
    if button.clicked() && keys {
        ui.data_mut(|d| d.insert_temp(enter, true));
    }
    let shown = egui::Popup::menu(button).gap(8.0).width(width).show(|ui| {
        if keys {
            let layer = ui.layer_id();
            ui.memory_mut(|m| m.set_modal_layer(layer));
        }
        let start = !ui.is_sizing_pass() && ui.data_mut(|d| d.remove_temp::<bool>(enter)).is_some();
        content(ui, start);
    });
    let was = ui.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(open), shown.is_some()));
    if was && shown.is_none() && keys {
        button.request_focus();
    }
}

/// A row of numbers on a line from the least to the most, `at` the one chosen. Gives another one when the
/// player lets go.
pub fn steps(ui: &mut Ui, at: usize, all: &[String], name: &str, width: f32) -> Option<usize> {
    let c = p();
    let (rect, response) = place(ui, vec2(width, 38.0), name, Sense::click_and_drag());
    let words = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), regular(15.0), c.dim);
    let widest = all.iter().map(|t| words(t).size().x).fold(0.0, f32::max).min(width * 0.6);
    let line = Rect::from_min_max(pos2(rect.left() + widest + 21.0, rect.top()), pos2(rect.right() - 9.0, rect.bottom()));
    let last = all.len().saturating_sub(1).max(1);
    // While it is held the new one only lives here.
    let held = response.id.with("held");
    let mut now = ui.data(|d| d.get_temp::<usize>(held)).unwrap_or(at);
    let mut new = None;
    if let Some(p) = response.interact_pointer_pos() {
        now = (((p.x - line.left()) / line.width()).clamp(0.0, 1.0) * last as f32).round() as usize;
        ui.data_mut(|d| d.insert_temp(held, now));
    }
    if response.drag_stopped() || response.clicked() {
        ui.data_mut(|d| d.remove::<usize>(held));
        new = Some(now);
    }
    if response.has_focus() {
        // Left and right change it here, up and down still lead to the other controls.
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        let by = ui.input(|i| i.num_presses(egui::Key::ArrowRight) as isize - i.num_presses(egui::Key::ArrowLeft) as isize);
        if by != 0 {
            now = now.saturating_add_signed(by).min(last);
            new = Some(now);
        }
    }
    let says = all.get(now).cloned().unwrap_or_default();
    response.widget_info(|| WidgetInfo { current_text_value: Some(says.clone()), ..WidgetInfo::slider(ui.is_enabled(), now as f64, name) });
    let t = hover(ui, &response);
    let x = egui::lerp(line.x_range(), now as f32 / last as f32);
    let groove = Rect::from_center_size(line.center(), vec2(line.width(), 5.0));
    ui.painter().rect_filled(groove, 3, if c.dark { c.line } else { c.raised_hover });
    ui.painter().rect_filled(groove.with_max_x(x), 3, c.accent);
    ui.painter().circle_filled(pos2(x, line.center().y), 8.0 + t, c.accent);
    let g = words(&says);
    ui.painter().galley(pos2(rect.left() + widest - g.size().x, rect.center().y - g.size().y / 2.0), g, c.dim);
    focus_ring(ui, &response, rect, BUTTON_RADIUS);
    new.filter(|n| *n != at)
}

/// A field to write in.
pub fn field(ui: &mut Ui, text: &mut String, name: &str, example: &str) -> Response {
    let c = p();
    let edit = egui::TextEdit::singleline(text)
        .font(regular(16.0))
        .desired_width(f32::INFINITY)
        .margin(egui::Margin::symmetric(14, 10))
        .hint_text(egui::RichText::new(example).color(c.dim.gamma_multiply(0.7)))
        .background_color(c.ground);
    let r = ui.add(edit);
    let said = text.clone();
    r.widget_info(|| WidgetInfo { current_text_value: Some(said.clone()), ..WidgetInfo::labeled(Role::TextInput, true, name) });
    let line = if r.has_focus() { c.accent } else { c.line };
    ui.painter().rect_stroke(r.rect, BUTTON_RADIUS, Stroke::new(1.0, line), StrokeKind::Inside);
    r
}

/// A field to search with, and a way to empty it. `free`: nothing lies over the page, and whoever just begins to write
/// means this one. For the arrow keys it begins at `from` already. Says whether Enter was pressed in it.
pub fn search(ui: &mut Ui, text: &mut String, name: &str, width: f32, free: bool, from: f32) -> bool {
    let c = p();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
    let id = ui.scope_id().with("search");
    if ui.interact(rect, id.with("place"), Sense::CLICK).clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if free && !ui.memory(|m| m.has_focus(id)) {
        let begun: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect());
        // A space presses what is chosen with the keys.
        if !begun.trim().is_empty() {
            text.push_str(&begun);
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(text.chars().count()))));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let ground = ui.painter().add(egui::Shape::Noop);
    ui.painter().text(pos2(rect.left() + 19.0, rect.center().y), Align2::CENTER_CENTER, icons::SEARCH, icon(18.0), c.dim);
    let empty = text.is_empty();
    let inner = Rect::from_min_max(pos2(rect.left() + 36.0, rect.top() + 2.0), pos2(rect.right() - if empty { 12.0 } else { 34.0 }, rect.bottom() - 2.0));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .font(regular(15.0))
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(inner.width())
        .min_size(inner.size())
        .align(Align2::LEFT_CENTER)
        .hint_text(egui::RichText::new(name).color(c.dim))
        // Up and down lead out of it, and so do left and right while there is nothing to go through.
        .event_filter(egui::EventFilter { horizontal_arrows: !empty, ..Default::default() });
    let r = ui.put(inner, edit);
    ui.ctx().check_for_id_clash(id, rect.with_min_x(from), "line");
    let said = text.clone();
    r.widget_info(|| WidgetInfo { current_text_value: Some(said.clone()), ..WidgetInfo::labeled(Role::TextInput, true, name) });
    let line = if r.has_focus() { c.accent } else { c.line };
    ui.painter().set(ground, egui::epaint::RectShape::new(rect, BUTTON_RADIUS, c.raised, Stroke::new(1.0, line), StrokeKind::Inside));
    if !text.is_empty() {
        // Escape does the same, so the keys don't stop here.
        let at = Rect::from_center_size(pos2(rect.right() - 19.0, rect.center().y), Vec2::splat(28.0));
        let b = ui.interact(at, id.with("empty"), Sense::CLICK);
        b.widget_info(|| WidgetInfo::labeled(Role::Button, true, launcher_core::text::tr("clear")));
        let t = hover(ui, &b);
        ui.painter().rect_filled(at, 14, c.raised_hover.gamma_multiply(t));
        ui.painter().text(at.center(), Align2::CENTER_CENTER, icons::CLOSE, icon(15.0), mix(c.dim, c.text, t));
        if b.clicked() {
            text.clear();
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// The names of a part's pages, one of them open. They go on below where the line is full.
pub fn pages(ui: &mut Ui, open: &mut String, all: &[(String, String)]) -> bool {
    let c = p();
    let mut changed = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.horizontal_wrapped(|ui| {
            for (id, name) in all {
                let wide = ui.painter().layout_no_wrap(name.clone(), medium(15.0), c.text).size().x + 28.0;
                let (rect, r) = place(ui, vec2(wide, 36.0), id, Sense::click());
                let on = open == id;
                r.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, name));
                let t = hover(ui, &r);
                ui.painter().rect_filled(rect, 18, if on { c.raised_hover } else { c.raised_hover.gamma_multiply(0.6 * t) });
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, medium(15.0), if on { c.text } else { mix(c.dim, c.text, t) });
                focus_ring(ui, &r, rect, 18);
                if r.clicked() && !on {
                    open.clone_from(id);
                    changed = true;
                }
            }
        });
    });
    changed
}

/// One of a page's parts, with a line under the one that is open.
pub fn tab(ui: &Ui, rect: Rect, name: &str, open: bool) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("tab", name)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, open, name));
    let c = p();
    let t = hover(ui, &response);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, medium(16.0), if open { c.text } else { mix(c.dim, c.text, t) });
    if open {
        ui.painter().rect_filled(rect.with_min_y(rect.bottom() - 3.0), 1, c.accent);
    }
    if response.has_focus() && keys_in_use(ui.ctx()) {
        ui.painter().rect_stroke(rect.shrink2(vec2(-8.0, 7.0)), CornerRadius::same(8), Stroke::new(2.0, c.accent), StrokeKind::Middle);
        ui.scroll_to_rect(rect.expand(24.0), None);
    }
    response
}

/// A line of a small menu, with something more about it on its right.
pub fn menu_item(ui: &mut Ui, picture: &str, label: &str, more: &str, colour: Color32, start: bool) -> bool {
    let r = menu_line(ui, picture, label, more, colour, start);
    if r.clicked() {
        ui.close();
    }
    r.clicked()
}

/// The same without closing what it is in.
pub fn menu_line(ui: &mut Ui, picture: &str, label: &str, more: &str, colour: Color32, start: bool) -> Response {
    let (line, r) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    if start {
        r.request_focus();
    }
    r.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, label));
    let t = hover(ui, &r);
    ui.painter().rect_filled(line, BUTTON_RADIUS - 3, p().raised_hover.gamma_multiply(t));
    ui.painter().text(pos2(line.left() + 22.0, line.center().y), Align2::CENTER_CENTER, picture, icon(19.0), if colour == p().text { p().dim } else { colour });
    ui.painter().text(pos2(line.left() + 42.0, line.center().y), Align2::LEFT_CENTER, label, regular(15.0), colour);
    ui.painter().text(pos2(line.right() - 12.0, line.center().y), Align2::RIGHT_CENTER, more, regular(14.0), p().dim);
    focus_ring(ui, &r, line.shrink(4.0), BUTTON_RADIUS - 6);
    r
}

/// A card that can be pressed, in a place already chosen.
pub fn card(ui: &Ui, rect: Rect, name: &str, sense: Sense) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("card", name)), sense);
    response.widget_info(|| WidgetInfo::labeled(if sense.senses_click() { Role::Button } else { Role::Label }, true, name));
    let c = p();
    let t = if sense.senses_click() { hover(ui, &response) } else { 0.0 };
    ui.painter().rect(rect, CARD_RADIUS, mix(c.raised, c.raised_hover, t * 0.6), Stroke::new(1.0, mix(c.line, c.dim, t * 0.4)), StrokeKind::Inside);
    focus_ring(ui, &response, rect, CARD_RADIUS);
    response
}

/// What a line of a page says besides its control.
#[derive(Clone, Copy, Default)]
pub struct Said<'a> {
    pub name: &'a str,
    /// Smaller, under the name.
    pub below: &'a str,
    /// What it does. Said while the line is pointed at or chosen with the keys.
    pub hint: &'a str,
    /// The control does nothing as things are.
    pub idle: bool,
}

/// A line of a page: its name on the left, its control on the right.
pub fn row_of(ui: &mut Ui, said: Said, height: f32, control: impl FnOnce(&mut Ui)) {
    let c = p();
    let width = ui.available_width();
    let whole = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    ui.allocate_rect(whole, Sense::hover());
    ui.data_mut(|d| d.remove::<Id>(Id::unique("last-placed")));
    // The control comes first, because the name has what it leaves over.
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(whole).id_salt(("line", said.name)).layout(egui::Layout::right_to_left(egui::Align::Center)));
    if said.idle {
        right.disable();
    }
    control(&mut right);
    let room = Rect::from_min_max(whole.min, pos2((right.min_rect().left() - 14.0).max(whole.left() + 60.0), whole.max.y));
    let words = |text: &str, font: egui::FontId, colour: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.width());
        ui.painter().layout_job(job)
    };
    let fade = if ui.is_enabled() { 1.0 } else { 0.5 };
    let name = words(said.name, regular(16.0), if said.idle { c.dim } else { c.text }.gamma_multiply(fade));
    let mut cut = name.elided;
    let mut taken = [name.size().x; 2];
    let r = ui.interact(room, ui.scope_id().with(("name", said.name)), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, said.name));
    if said.below.is_empty() {
        ui.painter().galley(pos2(room.left(), room.center().y - name.size().y / 2.0), name, c.text);
    } else {
        let below = words(said.below, regular(13.5), c.dim.gamma_multiply(fade));
        cut |= below.elided;
        taken[1] = below.size().x;
        ui.painter().galley(pos2(room.left(), room.center().y - name.size().y - 0.5), name, c.text);
        ui.painter().galley(pos2(room.left(), room.center().y + 2.5), below, c.dim);
        ui.interact(room.with_min_y(room.center().y), ui.scope_id().with(("below", said.name)), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, said.below));
    }
    let control = last_placed(ui);
    widen(ui, whole);
    let on = if keys_in_use(ui.ctx()) { control.is_some_and(|id| ui.ctx().memory(|m| m.has_focus(id))) } else { ui.rect_contains_pointer(whole) };
    let said_there = said.hint.is_empty() || on && explain(ui, r.id, room, taken, !said.below.is_empty(), said.hint);
    // Where words were cut off, they are read in full in a box under the line, and what it does where the line
    // has no room for it.
    let more = [if cut { said.name } else { "" }, if cut { said.below } else { "" }, if said_there { "" } else { said.hint }].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    if !more.is_empty() {
        hint(ui, r.id, on, room, &more);
    }
    ui.painter().hline(whole.x_range(), whole.bottom() - 0.5, Stroke::new(1.0, c.line.gamma_multiply(0.7)));
}

/// What a line does, in the line itself between its name and its control, so it hides nothing and is there at once.
/// `taken` is how far the name and what is under it reach. Says whether there was room.
fn explain(ui: &Ui, id: Id, room: Rect, taken: [f32; 2], two: bool, text: &str) -> bool {
    const BESIDE: f32 = 28.0;
    /// Close enough for three of them in a line of the usual height.
    const HIGH: f32 = 16.0;
    let of = |part: Rect, taken: f32| {
        let at = part.with_min_x(part.left() + taken + BESIDE);
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), regular(13.5), p().dim, at.width().max(0.0));
        job.sections.iter_mut().for_each(|s| s.format.line_height = Some(HIGH));
        let galley = ui.painter().layout_job(job);
        (at.width() >= 160.0 && galley.size().y <= at.height() - 6.0).then_some((at, galley))
    };
    // Beside both, or only beside the name, where what is under it is long.
    let Some((at, galley)) = of(room, taken[0].max(taken[1])).or_else(|| two.then(|| of(room.with_max_y(room.center().y + 1.0), taken[0])).flatten()) else { return false };
    let there = Align2::LEFT_CENTER.anchor_size(at.left_center(), galley.size());
    ui.interact(there, id.with("does"), Sense::hover()).widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    ui.painter().galley(there.min, galley, p().dim);
    true
}

/// A few words that come up under a line once the mouse rests anywhere on it, or its control stays chosen with
/// the keys. On the way through a page they don't, so they never hide the next line from somebody going on.
fn hint(ui: &Ui, id: Id, on: bool, under: Rect, text: &str) {
    let ctx = ui.ctx();
    let open = id.with("hint");
    if !on {
        return ctx.data_mut(|d| d.remove::<(f64, bool)>(open));
    }
    let now = ctx.input(|i| i.time);
    let (since, was) = ctx.data(|d| d.get_temp::<(f64, bool)>(open)).unwrap_or((now, false));
    let rests = if keys_in_use(ctx) { (now - since) as f32 } else { ctx.input(|i| i.pointer.time_since_last_movement()) };
    let left = ui.style().interaction.tooltip_delay - rests;
    let quiet = !egui::Popup::is_any_open(ctx) && !ctx.input(|i| i.pointer.any_down());
    if !was && left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(left));
    }
    let shows = quiet && (was || left <= 0.0);
    ctx.data_mut(|d| d.insert_temp(open, (since, shows)));
    if shows {
        egui::Tooltip::always_open(ctx.clone(), ui.layer_id(), id, egui::PopupAnchor::ParentRect(under)).show(|ui| {
            ui.set_max_width(360.0);
            ui.add(egui::Label::new(egui::RichText::new(text).font(regular(14.5)).color(p().text)).selectable(false));
        });
    }
}

/// How far something is, as a line that fills. `None` is at work without saying how far.
pub fn progress(ui: &Ui, rect: Rect, part: Option<f32>) {
    let c = p();
    let radius = (rect.height() / 2.0) as u8;
    ui.painter().rect_filled(rect, radius, if c.dark { c.line } else { c.raised_hover });
    let filled = match part {
        Some(f) if f <= 0.0 => return,
        Some(f) => Rect::from_min_size(rect.min, vec2((rect.width() * f.clamp(0.0, 1.0)).max(rect.height()), rect.height())),
        None => {
            let t = ui.input(|i| i.time) as f32 * 0.7 % 1.0;
            let wide = rect.width() * 0.3;
            let x = rect.left() - wide + (rect.width() + wide) * t;
            ui.ctx().request_repaint();
            Rect::from_min_max(pos2(x.max(rect.left()), rect.top()), pos2((x + wide).min(rect.right()), rect.bottom()))
        }
    };
    ui.painter().rect_filled(filled, radius, c.accent);
}

/// A small window over the page, with a title and whatever is in it. Says whether it should close.
pub fn dialog(ctx: &egui::Context, name: &str, title: &str, content: impl FnOnce(&mut Ui)) -> bool {
    dialog_of(ctx, name, title, 460.0, content)
}

/// The same as wide as it has to be, as far as the window allows.
pub fn dialog_of(ctx: &egui::Context, name: &str, title: &str, width: f32, content: impl FnOnce(&mut Ui)) -> bool {
    let c = p();
    let frame = egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(16).inner_margin(28);
    let shown = egui::Modal::new(Id::unique(name)).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
        ui.set_width(width.min(ctx.content_rect().width() - 100.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        words(ui, title, bold(21.0), c.text);
        ui.add_space(18.0);
        content(ui);
    });
    shown.should_close()
}

/// A name and what it is, on one line of a dialog.
pub fn fact(ui: &mut Ui, name: &str, value: &str) {
    let c = p();
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        words(ui, name, regular(15.0), c.dim);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(value).font(regular(15.0)).color(c.text)).truncate().selectable(false));
        });
    });
}

/// A short word at the bottom that goes by itself, for something that went `well` or is just so. It slides in from
/// under the window's edge and out again. `since` is when it came. Says whether it is still there.
pub fn notice(ctx: &egui::Context, text: &str, well: bool, since: f64) -> bool {
    const STAYS: f64 = 3.5;
    const SLIDES: f64 = 0.24;
    let t = ctx.input(|i| i.time) - since;
    if t > STAYS {
        return false;
    }
    let up = smooth(0.0, 1.0, (t.min(STAYS - t) / SLIDES) as f32);
    if up < 1.0 { ctx.request_repaint() } else { ctx.request_repaint_after(std::time::Duration::from_secs_f64((STAYS - SLIDES - t).max(0.0))) }
    let c = p();
    let place = vec2(0.0, egui::lerp(50.0..=-28.0, up));
    egui::Area::new(Id::unique("notice")).order(egui::Order::Tooltip).interactable(false).constrain(false).anchor(Align2::CENTER_BOTTOM, place).show(ctx, |ui| {
        egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(22).inner_margin(egui::Margin::symmetric(20, 12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                if well {
                    words(ui, icons::CHECK, icon(17.0), c.good);
                }
                words(ui, text, medium(15.0), c.text);
            });
        });
    });
    true
}

/// How much a control is pointed at or chosen, from 0 to 1, moving softly.
pub fn hover(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool_with_time(r.id.with("hover"), r.hovered() || (r.has_focus() && keys_in_use(ui.ctx())), SOON)
}

/// Whether the player moves with the keyboard or a controller right now. Only then is the chosen
/// control marked, so the mark never gets in a mouse player's way.
pub fn keys_in_use(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("keys-in-use")).unwrap_or(false))
}

pub fn set_keys_in_use(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("keys-in-use"), on));
}

pub fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: u8) {
    if r.has_focus() && keys_in_use(ui.ctx()) {
        ui.painter().rect_stroke(rect.expand(3.0), CornerRadius::same(radius.saturating_add(3)), Stroke::new(2.0, p().accent), StrokeKind::Middle);
        ui.scroll_to_rect(rect.expand(24.0), None);
    }
}

/// Words on a line from here, its middle, that end in dots where the room does.
pub fn line(painter: &egui::Painter, at: egui::Pos2, room: f32, text: &str, font: egui::FontId, colour: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let words = painter.layout_job(job);
    painter.galley(at - vec2(0.0, words.size().y / 2.0), words, colour);
}

/// Words on the page, which screen readers read too.
pub fn words(ui: &mut Ui, text: &str, font: egui::FontId, colour: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(colour)).selectable(false))
}

/// A folder on the rest of a line. Where that is too short for it, its beginning goes, as its end says more.
pub fn folder(ui: &mut Ui, path: &std::path::Path, font: egui::FontId, colour: Color32) -> Response {
    let whole = path.display().to_string();
    let room = ui.available_width();
    let fits = |t: &str| ui.painter().layout_no_wrap(t.to_owned(), font.clone(), colour).size().x <= room;
    let sign = std::path::MAIN_SEPARATOR;
    let short = |n: usize| whole.match_indices(['\\', '/']).nth(n).map(|(at, _)| format!("\u{2026}{sign}{}", &whole[at + 1..]));
    let shown = if fits(&whole) { None } else { (0..).map_while(short).find(|t| fits(t)) };
    let cut = shown.is_some();
    let r = ui.add(egui::Label::new(egui::RichText::new(shown.unwrap_or_else(|| whole.clone())).font(font).color(colour)).truncate().selectable(false));
    if cut { r.on_hover_text(whole) } else { r }
}

/// The same over as many lines as they need.
pub fn text(ui: &mut Ui, text: &str, font: egui::FontId, colour: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(colour)).wrap().selectable(false))
}
