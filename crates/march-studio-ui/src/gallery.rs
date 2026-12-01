//! Every widget on one page, laid out like the Studio (toolbar, hierarchy,
//! scene, inspector). Used by the `widget_gallery` example and the
//! screenshot harness; not part of the Studio itself.

use crate::widgets::{self, CodeDiagnostic, DropdownItem, ListRow, Section, Tone};
use crate::{SpriteCache, Theme, ThemeKind, Toasts, icons};
use egui::{Frame, Margin, RichText, ScrollArea, Stroke, Ui, vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logic {
    And,
    Or,
}

pub struct GalleryState {
    pub theme: ThemeKind,
    applied: Option<ThemeKind>,
    pub search: String,
    pub selected_row: usize,
    pub selected_card: usize,
    pub name: String,
    pub id: String,
    pub time: f64,
    pub cost: f64,
    pub icon: Option<usize>,
    pub icon_items: Vec<DropdownItem>,
    pub hidden: bool,
    pub once: bool,
    pub logic: Logic,
    pub grid: bool,
    pub code: String,
    pub code_small: String,
    pub sprites: SpriteCache,
    pub toasts: Toasts,
}

const ICON_SPRITES: [&str; 6] = [
    "GFX_goal_generic_production",
    "GFX_goal_generic_construct_civ_factory",
    "GFX_goal_generic_allies_build_infantry",
    "GFX_goal_generic_political_pressure",
    "GFX_goal_generic_army_doctrines",
    "GFX_goal_generic_navy_doctrines_tactics",
];

const SAMPLE_CODE: &str = r#"// Belgium: industry branch
@layout(below: industrial_effort)
focus build_factories {
    name: "Build Factories"
    time = 70 days
    icon = "GFX_goal_generic_construct_civ_factory"
    reward {
        add_building_construction(type: civ_factory, level: 2)
        add_stability(0.05)
        unknown_effect(3)
    }
}
"#;

impl GalleryState {
    /// `game_dir` gives real sprites when the game is installed.
    pub fn new(theme: ThemeKind, game_dir: Option<PathBuf>) -> Self {
        let icon_items = ICON_SPRITES
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let label = s.trim_start_matches("GFX_goal_generic_").replace('_', " ");
                let mut label = label;
                if let Some(c) = label.get_mut(0..1) {
                    c.make_ascii_uppercase();
                }
                DropdownItem::new(label)
                    .icon(icons::IMAGE)
                    .detail(format!("#{i}"))
                    .group(if i < 3 { "Economy" } else { "Military" })
            })
            .collect();
        let mut toasts = Toasts::default();
        toasts.success("Built default → target/default/belgium_rework");
        toasts.warning("W1101 event “A Peaceful Day” is never fired");
        GalleryState {
            theme,
            applied: None,
            search: String::new(),
            selected_row: 2,
            selected_card: 0,
            name: "Industrial Effort".into(),
            id: "BEL_industrial_effort".into(),
            time: 70.0,
            cost: 10.0,
            icon: Some(0),
            icon_items,
            hidden: false,
            once: true,
            logic: Logic::And,
            grid: true,
            code: SAMPLE_CODE.into(),
            code_small: "has_war == false\n&& stability > 50%".into(),
            sprites: SpriteCache::new(game_dir, std::env::temp_dir()),
            toasts,
        }
    }
}

fn panel<R>(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = &theme.palette;
    Frame::new()
        .fill(p.bg_panel)
        .stroke(Stroke::new(theme.metrics.border_width, p.border))
        .corner_radius(theme.radius_large())
        .inner_margin(Margin::same(theme.metrics.space[2] as i8))
        .show(ui, add)
        .inner
}

pub fn show(ui: &mut Ui, state: &mut GalleryState) {
    if state.applied != Some(state.theme) {
        Theme::get(state.theme).apply(ui.ctx());
        state.applied = Some(state.theme);
    }
    let theme = Theme::current(ui.ctx());
    let p = theme.palette.clone();
    let gap = theme.metrics.space[1];
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0.0, p.bg_app);
    Frame::new()
        .fill(p.bg_app)
        .inner_margin(Margin::same(gap as i8))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            toolbar(ui, &theme, state);
            let h = ui.available_height();
            ui.horizontal_top(|ui| {
                ui.set_min_height(h);
                ui.allocate_ui_with_layout(
                    vec2(250.0, h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(h);
                        hierarchy(ui, &theme, state)
                    },
                );
                let right_w = 340.0;
                let mid_w = ui.available_width() - right_w - gap;
                ui.allocate_ui_with_layout(
                    vec2(mid_w, h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_size(vec2(mid_w, h));
                        scene(ui, &theme, state)
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(right_w, h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_size(vec2(right_w, h));
                        inspector(ui, &theme, state)
                    },
                );
            });
        });
    state.toasts.ui(ui.ctx());
}

fn toolbar(ui: &mut Ui, theme: &Theme, state: &mut GalleryState) {
    let p = &theme.palette;
    Frame::new()
        .fill(p.bg_panel)
        .stroke(Stroke::new(theme.metrics.border_width, p.border))
        .corner_radius(theme.radius_large())
        .inner_margin(Margin::symmetric(theme.metrics.space[2] as i8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icons::CROWN).size(18.0).color(p.accent));
                ui.label(
                    RichText::new("MARCH Studio")
                        .font(theme.heading_font(16.0))
                        .color(p.text),
                );
                widgets::caption(ui, "Widget gallery");
                ui.add_space(16.0);
                if widgets::primary_button(ui, Some(icons::PLAY), "Play").clicked() {
                    state.toasts.info("Play: build · install · start the game");
                }
                widgets::secondary_button(ui, Some(icons::HAMMER), "Build");
                widgets::ghost_button(ui, Some(icons::EYE), "Preview");
                ui.add_space(4.0);
                widgets::icon_button(ui, icons::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)");
                widgets::icon_button(ui, icons::ARROW_U_UP_RIGHT, "Redo (Ctrl+Shift+Z)");
                widgets::toggle_icon_button(ui, icons::SQUARES_FOUR, &mut state.grid, "Show grid");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::segmented(
                        ui,
                        &mut state.theme,
                        &[(ThemeKind::Wartime, "Wartime"), (ThemeKind::Slate, "Slate")],
                    );
                    widgets::caption(ui, "Theme");
                    ui.add_space(12.0);
                    ui.label(RichText::new("belgium_rework").italics().color(p.text_weak));
                    widgets::badge(ui, "default", Tone::Neutral);
                });
            });
        });
}

fn hierarchy(ui: &mut Ui, theme: &Theme, state: &mut GalleryState) {
    panel(ui, theme, |ui| {
        ui.set_min_height(ui.available_height());
        ui.set_width(ui.available_width());
        widgets::section_header(ui, Some(icons::LIST), "Hierarchy");
        widgets::search_input(ui, &mut state.search, "Filter…");
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        let rows: [(&str, &str, usize, Option<&str>); 10] = [
            (icons::TREE_STRUCTURE, "Focus trees", 0, Some("2")),
            (icons::TREE_STRUCTURE, "Belgium", 1, None),
            (icons::TREE_STRUCTURE, "Generic", 1, None),
            (icons::NEWSPAPER, "Events", 0, Some("3")),
            (icons::NEWSPAPER, "Crisis in Brussels", 1, None),
            (icons::NEWSPAPER, "A Peaceful Day", 1, None),
            (icons::NEWSPAPER, "Royal Question", 1, None),
            (icons::FUNCTION, "Functions & classes", 0, Some("5")),
            (icons::FLASK, "Tests", 0, Some("1")),
            (icons::FILE_CODE, "src/main.march", 0, None),
        ];
        let q = state.search.to_lowercase();
        for (i, (icon, text, depth, trailing)) in rows.iter().enumerate() {
            if !q.is_empty() && !text.to_lowercase().contains(&q) {
                continue;
            }
            let mut row = ListRow::new(text)
                .icon(icon)
                .depth(*depth)
                .selected(state.selected_row == i)
                .dirty(i == 1)
                .error(i == 6);
            if let Some(t) = trailing {
                row = row.trailing(t);
            }
            if row.show(ui).clicked() {
                state.selected_row = i;
            }
        }
        ui.spacing_mut().item_spacing.y = theme.metrics.space[1];
        ui.add_space(theme.metrics.space[2]);
        widgets::section_header(ui, Some(icons::LIGHTBULB), "Ideas");
        if widgets::empty_state(
            ui,
            icons::LIGHTBULB,
            "No national spirits yet",
            "National spirits arrive in a later part of the Studio. Write them in code for now.",
            Some((icons::PLUS, "New spirit")),
        ) {
            state.toasts.info("Not in part 1");
        }
    });
}

fn scene(ui: &mut Ui, theme: &Theme, state: &mut GalleryState) {
    panel(ui, theme, |ui| {
        ui.set_min_height(ui.available_height());
        ScrollArea::vertical().id_salt("scene").show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_header(ui, Some(icons::CUBE), "Buttons");
            ui.horizontal_wrapped(|ui| {
                widgets::primary_button(ui, Some(icons::FLOPPY_DISK), "Save");
                widgets::secondary_button(ui, Some(icons::PLUS), "New focus");
                widgets::secondary_button(ui, None, "Cancel");
                widgets::ghost_button(ui, Some(icons::COPY), "Duplicate");
                widgets::danger_button(ui, Some(icons::TRASH), "Delete");
                ui.add_enabled_ui(false, |ui| {
                    widgets::secondary_button(ui, None, "Disabled");
                });
            });
            ui.horizontal_wrapped(|ui| {
                widgets::icon_button(ui, icons::PENCIL_SIMPLE, "Edit");
                widgets::icon_button(ui, icons::PUSH_PIN, "Pin here");
                widgets::icon_button(ui, icons::LINK, "Add prerequisite");
                widgets::icon_button(ui, icons::DOTS_THREE, "More");
                ui.add_space(8.0);
                widgets::badge(ui, "focus", Tone::Accent);
                widgets::badge(ui, "built", Tone::Success);
                widgets::badge(ui, "2 warnings", Tone::Warning);
                widgets::badge(ui, "E0301", Tone::Error);
                widgets::badge(ui, "read-only", Tone::Neutral);
                ui.add_space(8.0);
                widgets::kbd(ui, "Ctrl+S");
                widgets::kbd(ui, "Ctrl+Shift+S");
            });

            ui.add_space(theme.metrics.space[1]);
            widgets::section_header(ui, Some(icons::SQUARES_FOUR), "Cards");
            ui.horizontal(|ui| {
                let titles = [
                    ("Industrial Effort", "70 days"),
                    ("Build Factories", "35 days"),
                    ("Seek Allies", "70 days"),
                ];
                let w = ((ui.available_width() - 2.0 * theme.metrics.space[1]) / 3.0).max(120.0);
                for (i, (t, d)) in titles.iter().enumerate() {
                    ui.allocate_ui_with_layout(
                        vec2(w, 120.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            let r = widgets::card(ui, state.selected_card == i, |ui| {
                                ui.set_width(w - 2.0 * theme.metrics.space[2] - 2.0);
                                ui.vertical_centered(|ui| {
                                    let tex = state.sprites.texture(ui.ctx(), ICON_SPRITES[i]);
                                    ui.add(
                                        egui::Image::new(&tex).fit_to_exact_size(vec2(56.0, 50.0)),
                                    );
                                    ui.label(
                                        RichText::new(*t)
                                            .font(theme.strong_font(13.0))
                                            .color(theme.palette.text),
                                    );
                                    ui.label(
                                        RichText::new(format!("{} {d}", icons::CLOCK))
                                            .size(12.0)
                                            .color(theme.palette.text_weak),
                                    );
                                });
                            });
                            if r.response.clicked() {
                                state.selected_card = i;
                            }
                        },
                    );
                }
            });

            ui.add_space(theme.metrics.space[1]);
            widgets::section_header(ui, Some(icons::CODE), "Code box");
            let diags = code_diagnostics(&state.code);
            widgets::CodeBox::new(&mut state.code)
                .id_salt("gallery_code")
                .diagnostics(&diags)
                .rows(12)
                .show(ui);

            ui.add_space(theme.metrics.space[1]);
            widgets::section_header(ui, Some(icons::INFO), "Toasts");
            ui.horizontal(|ui| {
                if widgets::secondary_button(ui, Some(icons::CHECK_CIRCLE), "Success").clicked() {
                    state.toasts.success("Installed to the mod folder");
                }
                if widgets::secondary_button(ui, Some(icons::INFO), "Info").clicked() {
                    state.toasts.info("Undo history kept after save");
                }
                if widgets::secondary_button(ui, Some(icons::X_CIRCLE), "Error").clicked() {
                    state
                        .toasts
                        .error("Build failed: 1 error in src/belgium.march");
                }
            });
        });
    });
}

fn code_diagnostics(code: &str) -> Vec<CodeDiagnostic> {
    let mut out = Vec::new();
    if let Some(at) = code.find("unknown_effect") {
        out.push(CodeDiagnostic::error(
            at..at + "unknown_effect".len(),
            "E0301: unknown effect `unknown_effect`",
        ));
    }
    if let Some(at) = code.find("0.05") {
        out.push(CodeDiagnostic::warning(
            at..at + 4,
            "W1204: stability change below 1% has no visible effect",
        ));
    }
    out
}

fn inspector(ui: &mut Ui, theme: &Theme, state: &mut GalleryState) {
    panel(ui, theme, |ui| {
        ui.set_min_height(ui.available_height());
        ScrollArea::vertical().id_salt("inspector").show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_header(ui, Some(icons::SLIDERS_HORIZONTAL), "Inspector");
            ui.horizontal(|ui| {
                let tex = state.sprites.texture(ui.ctx(), ICON_SPRITES[0]);
                ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(40.0, 36.0)));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    widgets::heading(ui, &state.name);
                    ui.horizontal(|ui| {
                        widgets::badge(ui, "focus", Tone::Accent);
                        ui.label(
                            RichText::new("src/belgium.march:12")
                                .font(egui::FontId::monospace(11.0))
                                .color(theme.palette.text_faint),
                        );
                    });
                });
            });
            ui.add_space(theme.metrics.space[0]);
            Section::new("General").icon(icons::GEAR).show(ui, |ui| {
                widgets::field_row(ui, "Name", |ui| {
                    widgets::text_input(ui, &mut state.name, "Shown in game")
                });
                widgets::field_row_help(
                    ui,
                    "ID",
                    "Generated from the name; @id overrides it",
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.id)
                                .font(egui::TextStyle::Monospace)
                                .margin(Margin::symmetric(8, 4))
                                .desired_width(ui.available_width()),
                        )
                    },
                );
                widgets::field_row(ui, "Icon", |ui| {
                    widgets::SearchDropdown::new("gallery_icon", &mut state.icon, &state.icon_items)
                        .show(ui)
                });
                widgets::field_row(ui, "Time", |ui| {
                    widgets::number_input(ui, &mut state.time, "days")
                });
                widgets::field_row(ui, "Cost", |ui| {
                    widgets::number_input(ui, &mut state.cost, "weeks")
                });
            });
            Section::new("Behaviour")
                .icon(icons::TARGET)
                .show(ui, |ui| {
                    widgets::field_row(ui, "Hidden", |ui| {
                        widgets::toggle_switch(ui, &mut state.hidden, "")
                    });
                    widgets::field_row(ui, "Once only", |ui| {
                        widgets::toggle_switch(ui, &mut state.once, "")
                    });
                    widgets::field_row(ui, "Prerequisites", |ui| {
                        widgets::segmented(
                            ui,
                            &mut state.logic,
                            &[(Logic::And, "All of"), (Logic::Or, "Any of")],
                        )
                    });
                });
            Section::new("Available")
                .icon(icons::CHECK_CIRCLE)
                .show(ui, |ui| {
                    let diags = [];
                    widgets::CodeBox::new(&mut state.code_small)
                        .id_salt("gallery_cond")
                        .diagnostics(&diags)
                        .rows(2)
                        .line_numbers(false)
                        .show(ui);
                });
            Section::new("Reward")
                .icon(icons::SPARKLE)
                .default_open(false)
                .show(ui, |ui| {
                    ui.label("collapsed by default");
                });
        });
    });
}
