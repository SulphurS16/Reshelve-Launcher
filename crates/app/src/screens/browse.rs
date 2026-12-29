//! The launcher's own window for choosing a folder, for a controller and a big screen.

use std::path::Path;

use egui::{Align, Context, Key, Layout, Ui, vec2};
use launcher_core::text::tr;

use crate::app::App;
use crate::icons;
use crate::theme::{p, regular};
use crate::widgets::{Button, Kind, dialog_of, menu_line, words};

/// What a folder is called in the list.
fn name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut b) = app.browser.take() else { return };
    let up = b.at.as_ref().map(|a| a.parent().map(Path::to_path_buf));
    let back = ctx.input(|i| i.key_pressed(Key::Escape));
    let (mut to, mut take, mut leave) = (None, false, false);
    let line = |ui: &mut Ui, picture: &str, label: &str, fresh: &mut bool| menu_line(ui, picture, label, "", p().text, std::mem::take(fresh)).clicked();
    let close = dialog_of(ctx, "browse", &tr("folder"), 640.0, |ui| {
        let at = b.at.as_ref().map(|a| a.display().to_string()).unwrap_or_default();
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(egui::RichText::new(at).font(regular(15.0)).color(p().dim)).truncate().selectable(false));
        });
        ui.add_space(10.0);
        let high = (ctx.content_rect().height() - 300.0).clamp(150.0, 420.0);
        egui::ScrollArea::vertical().id_salt(&b.at).max_height(high).min_scrolled_height(high).auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_width(ui.available_width() - 14.0);
            if let Some(up) = &up
                && line(ui, icons::FOLDER_UP, "..", &mut b.fresh)
            {
                to = Some(up.clone());
            }
            for f in &b.inside {
                if line(ui, if b.at.is_none() && f.parent().is_none() { icons::DRIVE } else { icons::FOLDER }, &name(f), &mut b.fresh) {
                    to = Some(Some(f.clone()));
                }
            }
        });
        ui.add_space(18.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::right_to_left(Align::Center), |ui| {
            take = Button::new(&tr("select"), Kind::Main).icon(icons::CHECK).enabled(b.at.is_some()).show(ui).clicked();
            leave = Button::new(&tr("cancel"), Kind::Quiet).show(ui).clicked();
        });
        _ = words;
    });
    if take && let Some(at) = b.at.take() {
        return (b.then)(app, at);
    }
    match (back, up) {
        // The way back is one folder up, and out of the window from the top.
        (true, Some(up)) => to = Some(up),
        _ if close || leave => return,
        _ => {}
    }
    if let Some(to) = to {
        b.open(app, to);
    }
    app.browser = Some(b);
}
