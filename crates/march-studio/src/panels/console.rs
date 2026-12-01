//! The Console: live check results, the last build's diagnostics and
//! output, and the game's error log mapped back to source (`march log`),
//! each diagnostic with "go to".

use crate::actions::Action;
use crate::icons;
use crate::jobs::{ConsoleDiag, DiagSource, JobKind, LineKind};
use crate::kit;
use egui::{Color32, RichText, Ui};
use march_diagnostics::Severity;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleLine {
    pub kind: LineKind,
    pub text: String,
}

const MAX_LINES: usize = 500;

#[derive(Debug)]
pub struct Console {
    pub lines: Vec<ConsoleLine>,
    diags: BTreeMap<u8, (DiagSource, Vec<ConsoleDiag>)>,
    show_errors: bool,
    show_warnings: bool,
    show_output: bool,
}

impl Default for Console {
    fn default() -> Self {
        Console {
            lines: Vec::new(),
            diags: BTreeMap::new(),
            show_errors: true,
            show_warnings: true,
            show_output: true,
        }
    }
}

fn order(source: DiagSource) -> u8 {
    match source {
        DiagSource::Live => 0,
        DiagSource::Build => 1,
        DiagSource::GameLog => 2,
    }
}

fn title(source: DiagSource) -> &'static str {
    match source {
        DiagSource::Live => "Live check",
        DiagSource::Build => "Last build",
        DiagSource::GameLog => "Game log",
    }
}

impl Console {
    pub fn push(&mut self, kind: LineKind, text: impl Into<String>) {
        self.lines.push(ConsoleLine {
            kind,
            text: text.into(),
        });
        if self.lines.len() > MAX_LINES {
            self.lines.drain(..self.lines.len() - MAX_LINES);
        }
    }

    pub fn set_diags(&mut self, source: DiagSource, diags: Vec<ConsoleDiag>) {
        self.diags.insert(order(source), (source, diags));
    }

    pub fn diags(&self, source: DiagSource) -> &[ConsoleDiag] {
        self.diags
            .get(&order(source))
            .map_or(&[], |(_, d)| d.as_slice())
    }

    /// (errors, warnings) over all sources.
    pub fn counts(&self) -> (usize, usize) {
        let all = self.diags.values().flat_map(|(_, d)| d);
        let mut c = (0, 0);
        for d in all {
            match d.severity {
                Severity::Error => c.0 += 1,
                Severity::Warning => c.1 += 1,
                Severity::Note => {}
            }
        }
        c
    }

    /// Every line of output (tests).
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn severity_style(ui: &Ui, severity: Severity) -> (&'static str, Color32) {
    match severity {
        Severity::Error => (icons::X_CIRCLE, ui.visuals().error_fg_color),
        Severity::Warning => (icons::WARNING, ui.visuals().warn_fg_color),
        Severity::Note => (icons::INFO, kit::weak(ui)),
    }
}

fn line_style(ui: &Ui, kind: LineKind) -> (&'static str, Color32) {
    match kind {
        LineKind::Info => (icons::TERMINAL_WINDOW, kit::weak(ui)),
        LineKind::Success => (icons::CHECK_CIRCLE, Color32::from_rgb(0x7f, 0xb8, 0x6a)),
        LineKind::Warning => (icons::WARNING, ui.visuals().warn_fg_color),
        LineKind::Error => (icons::X_CIRCLE, ui.visuals().error_fg_color),
    }
}

fn chip(ui: &mut Ui, on: &mut bool, icon: &str, colour: Color32, text: String) {
    // A toggle: filled while on, the label in its own colour.
    let v = ui.visuals();
    let (fill, text_colour) = if *on {
        (v.widgets.inactive.weak_bg_fill, colour)
    } else {
        (
            egui::Color32::TRANSPARENT,
            kit::weak(ui).gamma_multiply(0.7),
        )
    };
    let label = RichText::new(format!("{icon} {text}")).color(text_colour);
    let r = ui
        .add(egui::Button::new(label).fill(fill))
        .on_hover_text(if *on { "Hide these" } else { "Show these" });
    if r.clicked() {
        *on = !*on;
    }
}

pub fn ui(ui: &mut Ui, console: &mut Console, job_running: bool, actions: &mut Vec<Action>) {
    let (errors, warnings) = console.counts();
    ui.horizontal(|ui| {
        let err = ui.visuals().error_fg_color;
        let warn = ui.visuals().warn_fg_color;
        let weak = kit::weak(ui);
        chip(
            ui,
            &mut console.show_errors,
            icons::X_CIRCLE,
            err,
            errors.to_string(),
        );
        chip(
            ui,
            &mut console.show_warnings,
            icons::WARNING,
            warn,
            warnings.to_string(),
        );
        chip(
            ui,
            &mut console.show_output,
            icons::TERMINAL_WINDOW,
            weak,
            "Output".into(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::icon_button(ui, icons::BROOM, "Clear the output", true).clicked() {
                console.lines.clear();
            }
            if ui
                .add_enabled(
                    !job_running,
                    // Icon only where the panel is narrow.
                    egui::Button::new(if ui.available_width() > 150.0 {
                        format!("{} Read game log", icons::GAME_CONTROLLER)
                    } else {
                        icons::GAME_CONTROLLER.to_owned()
                    }),
                )
                .on_hover_text("Show the game's error.log entries about this mod at their source")
                .clicked()
            {
                actions.push(Action::Run(JobKind::ReadLog));
            }
        });
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut any = false;
            for (source, diags) in console.diags.values() {
                let shown: Vec<&ConsoleDiag> = diags
                    .iter()
                    .filter(|d| match d.severity {
                        Severity::Error => console.show_errors,
                        Severity::Warning => console.show_warnings,
                        Severity::Note => console.show_output,
                    })
                    .collect();
                if shown.is_empty() {
                    continue;
                }
                any = true;
                kit::section_header(ui, title(*source));
                for d in shown {
                    diag_row(ui, d, actions);
                }
            }
            if console.show_output && !console.lines.is_empty() {
                any = true;
                kit::section_header(ui, "Output");
                // Newest first, so the latest result is always in view.
                for line in console.lines.iter().rev() {
                    let (icon, colour) = line_style(ui, line.kind);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(icon).color(colour));
                        ui.label(&line.text);
                    });
                }
            }
            if !any {
                kit::empty_state(
                    ui,
                    icons::CHECK_CIRCLE,
                    "No problems",
                    "Errors, warnings and build output appear here.",
                );
            }
        });
}

/// `⊗ E0102 src/main.march:3:5  message…` — the location is the go-to link,
/// the message wraps below it when long.
fn diag_row(ui: &mut Ui, d: &ConsoleDiag, actions: &mut Vec<Action>) {
    let (icon, colour) = severity_style(ui, d.severity);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(icon).color(colour));
        ui.label(RichText::new(&d.code).monospace().color(kit::weak(ui)));
        match &d.file {
            Some(file) if !d.location.is_empty() => {
                if ui
                    .link(RichText::new(&d.location).size(12.0))
                    .on_hover_text("Go to")
                    .clicked()
                {
                    actions.push(Action::GoTo {
                        file: file.clone(),
                        offset: d.offset,
                    });
                }
            }
            _ if !d.location.is_empty() => {
                ui.label(RichText::new(&d.location).size(12.0).color(kit::weak(ui)));
            }
            _ => {}
        }
        let text = ui.label(&d.message);
        if let Some(help) = &d.help {
            text.on_hover_text(help);
        }
    });
}
