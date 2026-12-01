//! Bundled fonts (see `assets/fonts/LICENSES.md`) and the Phosphor icon font.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// Serif family used for Wartime headings (Libre Baskerville, bold).
pub const SERIF: &str = "march-serif";
/// Semi-bold UI family (Inter SemiBold).
pub const UI_STRONG: &str = "march-ui-strong";
/// Icon-only family (Phosphor regular). Icons also resolve in every other
/// family, so `format!("{} Save", icons::FLOPPY_DISK)` works in any label.
pub const ICONS: &str = "march-icons";

const INTER: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
const LIBRE_BASKERVILLE: &[u8] = include_bytes!("../assets/fonts/LibreBaskerville-Variable.ttf");
/// The Phosphor icon font (regular), for hosts that build their own fonts.
pub const PHOSPHOR: &[u8] = include_bytes!("../assets/fonts/Phosphor-Regular.ttf");

/// The font definitions the Studio uses; egui's own fonts stay as fallbacks.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, data: FontData| {
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
    };
    add("inter", FontData::from_static(INTER));
    add(
        "inter-semibold",
        FontData::from_static(INTER_SEMIBOLD).tweak(FontTweak::default()),
    );
    add(
        "jetbrains-mono",
        FontData::from_static(JETBRAINS_MONO).tweak(FontTweak {
            y_offset_factor: 0.02,
            ..FontTweak::default()
        }),
    );
    add(
        "libre-baskerville",
        FontData::from_static(LIBRE_BASKERVILLE).tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", 700.0)]),
            scale: 0.92,
            y_offset_factor: 0.04,
            ..FontTweak::default()
        }),
    );
    add(
        "phosphor",
        FontData::from_static(PHOSPHOR).tweak(FontTweak {
            y_offset_factor: 0.06,
            ..FontTweak::default()
        }),
    );

    let defaults_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let defaults_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let family = |first: &str, rest: &[String]| -> Vec<String> {
        let mut v = vec![first.to_owned(), "phosphor".to_owned()];
        if first != "inter" {
            v.push("inter".to_owned());
        }
        v.extend(rest.iter().cloned());
        v
    };
    fonts
        .families
        .insert(FontFamily::Proportional, family("inter", &defaults_prop));
    fonts.families.insert(
        FontFamily::Monospace,
        family("jetbrains-mono", &defaults_mono),
    );
    fonts.families.insert(
        FontFamily::Name(SERIF.into()),
        family("libre-baskerville", &defaults_prop),
    );
    fonts.families.insert(
        FontFamily::Name(UI_STRONG.into()),
        family("inter-semibold", &defaults_prop),
    );
    let mut icons = vec!["phosphor".to_owned(), "inter".to_owned()];
    icons.extend(defaults_prop);
    fonts.families.insert(FontFamily::Name(ICONS.into()), icons);
    fonts
}

/// Installs the bundled fonts. Call once at start-up (themes only change
/// sizes and families, never the font set).
pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(font_definitions());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_install_without_panic() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        crate::Theme::get(crate::ThemeKind::Wartime).apply(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.heading("Heading");
            ui.label(format!("{} icon", crate::icons::GEAR));
            ui.code("focus x {}");
        });
        out.textures_delta.clear();
        let defs = font_definitions();
        for name in [SERIF, UI_STRONG, ICONS] {
            assert!(defs.families.contains_key(&FontFamily::Name(name.into())));
        }
        assert_eq!(defs.families[&FontFamily::Proportional][0], "inter");
        assert_eq!(defs.families[&FontFamily::Monospace][0], "jetbrains-mono");
    }
}
