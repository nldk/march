//! The welcome screen: recent projects, New project, Open project.

use crate::actions::Action;
use crate::icons;
use crate::kit;
use crate::settings::{RecentProjects, ThemeChoice, ago, now_secs};
use egui::{RichText, Sense, Ui, Vec2};

fn action_card(ui: &mut Ui, icon: &str, title: &str, body: &str, width: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 92.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let v = ui.visuals();
    let (fill_accent, accent_text) = kit::accent(ui);
    let hovered = resp.hovered();
    let t = ui.ctx().animate_bool(resp.id, hovered);
    let fill = v
        .extreme_bg_color
        .lerp_to_gamma(v.widgets.hovered.weak_bg_fill, t);
    let stroke = egui::Stroke::new(
        1.0,
        v.widgets
            .noninteractive
            .bg_stroke
            .color
            .lerp_to_gamma(accent_text, t * 0.8),
    );
    let radius = v.window_corner_radius;
    let p = ui.painter();
    p.rect(rect, radius, fill, stroke, egui::StrokeKind::Inside);
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 40.0, rect.center().y),
        Vec2::splat(44.0),
    );
    p.rect_filled(
        icon_rect,
        radius,
        fill_accent.gamma_multiply(0.25 + 0.15 * t),
    );
    p.text(
        icon_rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(24.0),
        accent_text,
    );
    p.text(
        egui::pos2(rect.left() + 76.0, rect.center().y - 10.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(16.0),
        v.strong_text_color(),
    );
    p.text(
        egui::pos2(rect.left() + 76.0, rect.center().y + 12.0),
        egui::Align2::LEFT_CENTER,
        body,
        egui::FontId::proportional(12.5),
        kit::weak(ui),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn ui(
    ui: &mut Ui,
    recent: &RecentProjects,
    theme: &mut ThemeChoice,
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width().min(680.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.08).clamp(24.0, 90.0));
                ui.label(
                    RichText::new("MARCH")
                        .font(march_studio_ui::Theme::current(ui.ctx()).heading_font(44.0))
                        .color(kit::accent(ui).1)
                        .extra_letter_spacing(8.0),
                );
                ui.label(RichText::new("S T U D I O").size(14.0).color(kit::weak(ui)));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Make mods visually. Everything is saved as MARCH.")
                        .color(kit::weak(ui)),
                );
                ui.add_space(28.0);
            });
            ui.horizontal(|ui| {
                let side = (ui.available_width() - width) / 2.0;
                ui.add_space(side.max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let w = (width - 12.0) / 2.0;
                        if action_card(
                            ui,
                            icons::FOLDER_PLUS,
                            "New project",
                            "Start a mod from the template",
                            w,
                        )
                        .clicked()
                        {
                            actions.push(Action::ShowNewProject);
                        }
                        ui.add_space(4.0);
                        if action_card(
                            ui,
                            icons::FOLDER_OPEN,
                            "Open project",
                            "A folder with a mod.toml",
                            w,
                        )
                        .clicked()
                        {
                            actions.push(Action::ShowOpenProject);
                        }
                    });
                    ui.add_space(22.0);
                    kit::section_header(ui, "Recent projects");
                    if recent.entries.is_empty() {
                        egui::Frame::new()
                            .fill(ui.visuals().extreme_bg_color)
                            .corner_radius(ui.visuals().window_corner_radius)
                            .inner_margin(18)
                            .show(ui, |ui| {
                                ui.set_width(width - 36.0);
                                ui.label(
                                    RichText::new("Projects you open appear here.")
                                        .color(kit::weak(ui)),
                                );
                            });
                    }
                    let now = now_secs();
                    for e in &recent.entries {
                        recent_row(ui, e, now, actions);
                    }
                    ui.add_space(26.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Theme").color(kit::weak(ui)));
                        ui.selectable_value(
                            theme,
                            ThemeChoice::Wartime,
                            ThemeChoice::Wartime.label(),
                        );
                        ui.selectable_value(theme, ThemeChoice::Slate, ThemeChoice::Slate.label());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.link(format!("{} Settings", icons::GEAR_SIX)).clicked() {
                                actions.push(Action::ShowSettings);
                            }
                            ui.label(
                                RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                    .size(11.5)
                                    .color(kit::weak(ui)),
                            );
                        });
                    });
                });
            });
        });
}

fn recent_row(
    ui: &mut Ui,
    e: &crate::settings::RecentProject,
    now: u64,
    actions: &mut Vec<Action>,
) {
    let exists = e.path.join("mod.toml").is_file();
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &e.name));
    let v = ui.visuals();
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            v.widgets.inactive.corner_radius,
            v.widgets.hovered.weak_bg_fill,
        );
    }
    let weak = kit::weak(ui);
    let p = ui.painter();
    p.text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        icons::PACKAGE,
        egui::FontId::proportional(20.0),
        if exists { kit::accent(ui).1 } else { weak },
    );
    p.text(
        egui::pos2(rect.left() + 46.0, rect.center().y - 9.0),
        egui::Align2::LEFT_CENTER,
        &e.name,
        egui::FontId::proportional(14.5),
        if exists { v.strong_text_color() } else { weak },
    );
    p.text(
        egui::pos2(rect.left() + 46.0, rect.center().y + 10.0),
        egui::Align2::LEFT_CENTER,
        e.path.display().to_string(),
        egui::FontId::proportional(11.5),
        weak,
    );
    let when = if exists {
        ago(e.opened, now)
    } else {
        "folder missing".to_owned()
    };
    p.text(
        egui::pos2(rect.right() - 40.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        when,
        egui::FontId::proportional(11.5),
        weak,
    );
    let x_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 18.0, rect.center().y),
        Vec2::splat(22.0),
    );
    let x = ui.interact(x_rect, resp.id.with("forget"), Sense::click());
    if resp.hovered() || x.hovered() {
        ui.painter().text(
            x_rect.center(),
            egui::Align2::CENTER_CENTER,
            icons::X,
            egui::FontId::proportional(14.0),
            if x.hovered() {
                v.strong_text_color()
            } else {
                weak
            },
        );
    }
    if x.on_hover_text("Remove from the list").clicked() {
        actions.push(Action::ForgetRecent(e.path.clone()));
    } else if resp.clicked() && exists {
        actions.push(Action::OpenProject(e.path.clone()));
    }
}
