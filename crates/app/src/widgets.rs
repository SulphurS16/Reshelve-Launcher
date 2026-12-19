//! The launcher's own controls. Each one can be reached by keyboard and controller, shows when it is
//! chosen that way, and has a name for screen readers (which is also how a scripted run finds it).

use egui::accesskit::Role;
use egui::{Align2, Color32, CornerRadius, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

use crate::icons;
use crate::theme::{BUTTON_RADIUS, bold, icon, icon_full, medium, mix, p, regular};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one that matters most on the screen.
    Main,
    Plain,
    /// No ground until it is pointed at.
    Quiet,
    /// Takes something away.
    Danger,
}

/// Room for a control, known by its name and not by how many came before it: when something appears
/// above a button while the player clicks it, it is still the same button.
fn place(ui: &mut Ui, size: Vec2, name: &str, sense: Sense) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(name);
    (rect, ui.interact(rect, id, sense))
}

pub struct Button<'a> {
    pub label: &'a str,
    pub icon: Option<&'a str>,
    pub kind: Kind,
    pub big: bool,
    pub enabled: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str, kind: Kind) -> Button<'a> {
        Button { label, icon: None, kind, big: false, enabled: true }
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
        let text = ui.painter().layout_no_wrap(self.label.to_owned(), font, p().text).size().x;
        vec2(text + 2.0 * pad + if self.icon.is_some() { height * 0.5 + 4.0 } else { 0.0 }, height)
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let size = self.size(ui);
        let (rect, response) = place(ui, size, self.label, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint(ui, rect, &response);
        response
    }

    /// In a place already chosen, such as the corner of a card.
    pub fn show_at(self, ui: &mut Ui, rect: Rect, id: Id) -> Response {
        let response = ui.interact(rect, id, if self.enabled { Sense::click() } else { Sense::hover() });
        self.paint(ui, rect, &response);
        response
    }

    fn paint(&self, ui: &Ui, rect: Rect, response: &Response) {
        let (label, enabled) = (self.label.to_owned(), self.enabled);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
        if !ui.is_rect_visible(rect) {
            return;
        }
        let c = p();
        let t = hover(ui, response);
        let (fill, text) = match self.kind {
            Kind::Main => (mix(c.accent, c.accent_hover, t), c.on_accent),
            Kind::Plain => (mix(c.raised, c.raised_hover, t), c.text),
            Kind::Quiet => (c.raised_hover.gamma_multiply(t), mix(c.dim, c.text, t)),
            Kind::Danger => (mix(c.bad, c.text, 0.15 * t), c.ground),
        };
        let fade = if self.enabled { 1.0 } else { 0.45 };
        let held = response.is_pointer_button_down_on();
        let fill = if held { mix(fill, c.ground, 0.18) } else { fill };
        let painter = ui.painter();
        painter.rect_filled(rect, BUTTON_RADIUS, fill.gamma_multiply(fade));
        if self.kind == Kind::Plain {
            painter.rect_stroke(rect, BUTTON_RADIUS, Stroke::new(1.0, c.line.gamma_multiply(fade)), StrokeKind::Inside);
        }
        let font = if self.big { bold(17.0) } else { medium(15.0) };
        let galley = painter.layout_no_wrap(self.label.to_owned(), font, text.gamma_multiply(fade));
        let picture = self.icon.map(|i| {
            let size = rect.height() * 0.46;
            let full = self.kind == Kind::Main || [icons::GITHUB, icons::DISCORD].contains(&i);
            let font = if full { icon_full(size) } else { icon(size) };
            painter.layout_no_wrap(i.to_owned(), font, text.gamma_multiply(fade))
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
        focus_ring(ui, response, rect, BUTTON_RADIUS);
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
    let t = ui.ctx().animate_bool(response.id.with("on"), *on);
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
    let (rect, whole) = place(ui, size, name, Sense::hover());
    ui.painter().rect(rect, BUTTON_RADIUS, c.raised, Stroke::new(1.0, c.line), StrokeKind::Inside);
    let mut changed = false;
    let mut x = rect.left() + 3.0;
    for (i, ((v, label), w)) in all.iter().zip(&widths).enumerate() {
        let part = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, rect.height() - 6.0));
        x += w;
        let response = ui.interact(part, whole.id.with(i), Sense::click());
        if response.clicked() && *value != *v {
            *value = *v;
            changed = true;
        }
        let chosen = *value == *v;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, label));
        let t = ui.ctx().animate_bool(response.id.with("chosen"), chosen);
        ui.painter().rect_filled(part, BUTTON_RADIUS - 3, mix(c.raised_hover.gamma_multiply(0.6 * hover(ui, &response)), c.accent, t));
        ui.painter().text(part.center(), Align2::CENTER_CENTER, label, font.clone(), mix(mix(c.dim, c.text, hover(ui, &response)), c.on_accent, t));
        focus_ring(ui, &response, part, BUTTON_RADIUS - 3);
    }
    changed
}

/// One choice out of a list that opens.
pub fn pick<T: Clone + PartialEq>(ui: &mut Ui, value: &mut T, all: &[(T, String)], name: &str, width: f32) -> bool {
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
    egui::Popup::menu(&response).gap(6.0).width(width).show(|ui| {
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
                focus_ring(ui, &r, line, BUTTON_RADIUS - 3);
                if r.clicked() {
                    changed = !chosen;
                    *value = v.clone();
                    ui.close();
                }
            }
        });
    });
    changed
}

/// A line of a settings page: its name on the left, its control on the right.
pub fn row(ui: &mut Ui, name: &str, control: impl FnOnce(&mut Ui)) {
    let c = p();
    let width = ui.available_width();
    let top = ui.cursor().min;
    ui.allocate_ui_with_layout(vec2(width, 62.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(vec2(width, 62.0));
        ui.label(egui::RichText::new(name).font(regular(16.0)).color(c.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
    ui.painter().hline(top.x..=top.x + width, ui.min_rect().bottom(), Stroke::new(1.0, c.line.gamma_multiply(0.7)));
}

/// How far something is, as a line that fills. `None` is at work without saying how far.
pub fn progress(ui: &Ui, rect: Rect, part: Option<f32>) {
    let c = p();
    let radius = (rect.height() / 2.0) as u8;
    ui.painter().rect_filled(rect, radius, if c.dark { c.line } else { c.raised_hover });
    let filled = match part {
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
    let c = p();
    let frame = egui::Frame::new().fill(c.raised).stroke(Stroke::new(1.0, c.line)).corner_radius(16).inner_margin(28);
    let shown = egui::Modal::new(Id::unique(name)).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
        ui.set_width(460.0);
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

/// How much a control is pointed at or chosen, from 0 to 1, moving softly.
pub fn hover(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool(r.id.with("hover"), r.hovered() || (r.has_focus() && keys_in_use(ui.ctx())))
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

/// Words on the page, which screen readers read too.
pub fn words(ui: &mut Ui, text: &str, font: egui::FontId, colour: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(colour)).selectable(false))
}

