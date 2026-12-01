//! The Project panel: the mod's assets (icon and flag thumbnails,
//! translations, sources) and a small form for `mod.toml`.

use crate::actions::Action;
use crate::icons;
use crate::kit;
use egui::{RichText, TextureHandle, Ui, Vec2};
use march_project::Manifest;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Icon,
    Flag,
    Translation,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub kind: AssetKind,
    /// Project-relative.
    pub rel: PathBuf,
}

const IMAGE_EXTS: &[&str] = &["png", "tga"];

/// Files under `icons/`, `flags/` and `loc/`, sorted by kind then path.
pub fn scan_assets(root: &Path) -> Vec<Asset> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else if let Ok(rel) = p.strip_prefix(root) {
                out.push(rel.to_owned());
            }
        }
    }
    let mut out = Vec::new();
    for (folder, kind) in [
        ("icons", AssetKind::Icon),
        ("flags", AssetKind::Flag),
        ("loc", AssetKind::Translation),
    ] {
        let mut files = Vec::new();
        walk(root, &root.join(folder), &mut files);
        files.sort();
        out.extend(files.into_iter().map(|rel| {
            let image = rel
                .extension()
                .is_some_and(|e| IMAGE_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()));
            let kind = match kind {
                AssetKind::Icon | AssetKind::Flag if !image => AssetKind::Other,
                k => k,
            };
            Asset { kind, rel }
        }));
    }
    out
}

/// `text` with `[table] key = "value"` set to `value` (the old value's
/// text replaced; everything else, comments included, kept). `None` when
/// the key is not there.
pub fn set_toml_string(text: &str, table: &str, key: &str, value: &str) -> Option<String> {
    let (_, key_end) = march_build::source::toml_key_span(text, table, key)?;
    let key_end = key_end as usize;
    let line_end = text[key_end..]
        .find('\n')
        .map_or(text.len(), |i| key_end + i);
    let eq = key_end + text[key_end..line_end].find('=')? + 1;
    let after = &text[eq..line_end];
    let start = eq + (after.len() - after.trim_start().len());
    let rest = &text[start..line_end];
    let end = if let Some(body) = rest.strip_prefix('"') {
        let mut escaped = false;
        let close = body.char_indices().find(|&(_, c)| {
            let hit = c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            hit
        })?;
        start + 1 + close.0 + 1
    } else {
        let cut = rest.find('#').unwrap_or(rest.len());
        start + rest[..cut].trim_end().len()
    };
    let quoted = toml::Value::String(value.to_owned()).to_string();
    Some(format!("{}{}{}", &text[..start], quoted, &text[end..]))
}

#[derive(Debug, Clone, Default)]
struct ManifestForm {
    name: String,
    version: String,
    game_version: String,
    mods: Vec<(String, String)>,
    variants: Vec<(String, String)>,
    error: Option<String>,
}

impl ManifestForm {
    fn from_text(text: &str) -> ManifestForm {
        match Manifest::parse(text) {
            Ok(m) => ManifestForm {
                name: m.r#mod.name.clone(),
                version: m.r#mod.version.to_string(),
                game_version: m.r#mod.game_version.clone(),
                mods: m
                    .mods
                    .iter()
                    .map(|(k, d)| {
                        let what = d
                            .name
                            .clone()
                            .or_else(|| d.workshop.map(|w| format!("workshop {w}")))
                            .or_else(|| d.path.as_ref().map(|p| p.display().to_string()))
                            .unwrap_or_default();
                        (k.clone(), what)
                    })
                    .collect(),
                variants: m
                    .variants
                    .iter()
                    .map(|(k, v)| (k.clone(), v.with.join(", ")))
                    .collect(),
                error: None,
            },
            Err(e) => ManifestForm {
                error: Some(e.to_string()),
                ..ManifestForm::default()
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Assets,
    Manifest,
}

#[derive(Default)]
pub struct ProjectPanel {
    page: Page,
    assets: Vec<Asset>,
    scanned: Option<Instant>,
    thumbs: HashMap<PathBuf, Option<TextureHandle>>,
    form: Option<ManifestForm>,
    /// mod.toml text the form was loaded from.
    form_source: String,
}

const RESCAN: Duration = Duration::from_secs(2);
const THUMB: f32 = 56.0;
const LOADS_PER_FRAME: usize = 6;

fn load_thumb(ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
    let img = image::open(path).ok()?;
    let small = img.thumbnail(96, 96).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    let colour = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    Some(ctx.load_texture(path.to_string_lossy(), colour, egui::TextureOptions::LINEAR))
}

impl ProjectPanel {
    /// Forget the form so it reloads from disk (after writing mod.toml).
    pub fn reload_manifest(&mut self) {
        self.form = None;
    }

    pub fn ui(&mut self, ui: &mut Ui, root: &Path, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.page,
                Page::Assets,
                format!("{} Assets", icons::IMAGE),
            );
            ui.selectable_value(
                &mut self.page,
                Page::Manifest,
                format!("{} mod.toml", icons::PACKAGE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if kit::icon_button(ui, icons::FOLDER_OPEN, "Open the project folder", true)
                    .clicked()
                {
                    actions.push(Action::OpenExternal(root.to_owned()));
                }
            });
        });
        ui.separator();
        match self.page {
            Page::Assets => self.assets_ui(ui, root, actions),
            Page::Manifest => self.manifest_ui(ui, root, actions),
        }
    }

    fn assets_ui(&mut self, ui: &mut Ui, root: &Path, actions: &mut Vec<Action>) {
        if self.scanned.is_none_or(|t| t.elapsed() > RESCAN) {
            self.assets = scan_assets(root);
            self.scanned = Some(Instant::now());
        }
        if self.assets.is_empty() {
            kit::empty_state(
                ui,
                icons::IMAGE,
                "No assets yet",
                "Put PNG images in icons/ (focus and idea icons) or flags/ — the build converts them.",
            );
            return;
        }
        let mut loads = 0;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (kind, title) in [
                    (AssetKind::Icon, "Icons"),
                    (AssetKind::Flag, "Flags"),
                    (AssetKind::Translation, "Translations"),
                    (AssetKind::Other, "Other files"),
                ] {
                    let items: Vec<&Asset> =
                        self.assets.iter().filter(|a| a.kind == kind).collect();
                    if items.is_empty() {
                        continue;
                    }
                    kit::section_header(ui, &format!("{title} · {}", items.len()));
                    match kind {
                        AssetKind::Icon | AssetKind::Flag => {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                                for a in items {
                                    let path = root.join(&a.rel);
                                    if !self.thumbs.contains_key(&path) && loads < LOADS_PER_FRAME {
                                        loads += 1;
                                        let t = load_thumb(ui.ctx(), &path);
                                        self.thumbs.insert(path.clone(), t);
                                    }
                                    let tex = self.thumbs.get(&path).cloned().flatten();
                                    tile(ui, a, tex.as_ref(), actions, root);
                                }
                            });
                        }
                        _ => {
                            for a in items {
                                let r = kit::list_row(
                                    ui,
                                    0.0,
                                    false,
                                    icons::TRANSLATE,
                                    &a.rel.to_string_lossy().replace('\\', "/"),
                                    None,
                                    false,
                                );
                                if r.double_clicked() {
                                    actions.push(Action::OpenExternal(root.join(&a.rel)));
                                }
                            }
                        }
                    }
                }
                if loads == LOADS_PER_FRAME {
                    ui.ctx().request_repaint();
                }
            });
    }

    fn manifest_ui(&mut self, ui: &mut Ui, root: &Path, actions: &mut Vec<Action>) {
        let text = std::fs::read_to_string(root.join("mod.toml")).unwrap_or_default();
        if self.form.is_none()
            || (text != self.form_source && self.form.as_ref().is_some_and(|f| f.error.is_some()))
        {
            self.form = Some(ManifestForm::from_text(&text));
            self.form_source = text.clone();
        }
        let form = self.form.as_mut().expect("loaded");
        if let Some(e) = &form.error
            && form.name.is_empty()
        {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("mod.toml cannot be read: {e}"),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("manifest-form")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        kit::field_row(ui, "Name", |ui| {
                            ui.add(egui::TextEdit::singleline(&mut form.name).desired_width(240.0));
                        });
                        kit::field_row(ui, "Version", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut form.version).desired_width(120.0),
                            );
                        });
                        kit::field_row(ui, "Game version", |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut form.game_version)
                                    .desired_width(120.0),
                            )
                            .on_hover_text("Game versions the mod works with, e.g. 1.20.*");
                        });
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let changed = self.form_source != text || {
                        let saved = ManifestForm::from_text(&text);
                        saved.name != form.name
                            || saved.version != form.version
                            || saved.game_version != form.game_version
                    };
                    if ui
                        .add_enabled(
                            changed,
                            egui::Button::new(format!("{} Apply", icons::FLOPPY_DISK)),
                        )
                        .clicked()
                    {
                        actions.push(Action::WriteManifest {
                            name: form.name.trim().to_owned(),
                            version: form.version.trim().to_owned(),
                            game_version: form.game_version.trim().to_owned(),
                        });
                    }
                    if let Some(e) = &form.error {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                });
                kit::section_header(ui, "Mods it needs");
                if form.mods.is_empty() {
                    ui.label(RichText::new("None").color(kit::weak(ui)));
                }
                for (key, what) in &form.mods {
                    ui.horizontal(|ui| {
                        ui.monospace(key);
                        ui.label(RichText::new(what).color(kit::weak(ui)));
                    });
                }
                kit::section_header(ui, "Variants");
                ui.horizontal(|ui| {
                    ui.monospace("default");
                    ui.label(
                        RichText::new("every mod not named by a variant").color(kit::weak(ui)),
                    );
                });
                for (key, with) in &form.variants {
                    ui.horizontal(|ui| {
                        ui.monospace(key);
                        ui.label(RichText::new(format!("with {with}")).color(kit::weak(ui)));
                    });
                }
                ui.add_space(6.0);
                if ui
                    .link(format!(
                        "{} Edit mod.toml in your editor",
                        icons::ARROW_SQUARE_OUT
                    ))
                    .clicked()
                {
                    actions.push(Action::OpenExternal(root.join("mod.toml")));
                }
            });
    }

    /// Shows an error under the form (e.g. an invalid version).
    pub fn set_form_error(&mut self, error: Option<String>) {
        if let Some(f) = &mut self.form {
            f.error = error;
        }
    }
}

fn tile(
    ui: &mut Ui,
    a: &Asset,
    tex: Option<&TextureHandle>,
    actions: &mut Vec<Action>,
    root: &Path,
) {
    let name = a
        .rel
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(THUMB + 12.0, THUMB + 28.0), egui::Sense::click());
    let v = ui.visuals();
    let fill = if resp.hovered() {
        v.widgets.hovered.weak_bg_fill
    } else {
        v.extreme_bg_color
    };
    let img_rect = egui::Rect::from_min_size(rect.min + Vec2::new(6.0, 4.0), Vec2::splat(THUMB));
    ui.painter()
        .rect_filled(img_rect.expand(2.0), v.widgets.inactive.corner_radius, fill);
    match tex {
        Some(t) => {
            let size = t.size_vec2();
            let scale = (THUMB / size.x.max(size.y)).min(1.0);
            let r = egui::Rect::from_center_size(img_rect.center(), size * scale);
            ui.painter().image(
                t.id(),
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        None => {
            ui.painter().text(
                img_rect.center(),
                egui::Align2::CENTER_CENTER,
                icons::IMAGE,
                egui::FontId::proportional(22.0),
                kit::weak(ui),
            );
        }
    }
    let label = ui.painter().layout_no_wrap(
        name.clone(),
        egui::FontId::proportional(11.0),
        v.text_color(),
    );
    let label_pos = egui::pos2(
        rect.center().x - (label.size().x.min(rect.width())) / 2.0,
        img_rect.bottom() + 6.0,
    );
    ui.painter()
        .with_clip_rect(rect)
        .galley(label_pos, label, v.text_color());
    let resp = resp.on_hover_text(a.rel.to_string_lossy().replace('\\', "/"));
    if resp.double_clicked() {
        actions.push(Action::OpenExternal(root.join(&a.rel)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_toml_string_keeps_everything_else() {
        let text = "# my mod\n[mod]\nname = \"Old \\\"x\\\"\"  # shown in the launcher\nid = \"m\"\nversion = \"0.1.0\"\n";
        let out = set_toml_string(text, "mod", "name", "New").unwrap();
        assert_eq!(
            out,
            "# my mod\n[mod]\nname = \"New\"  # shown in the launcher\nid = \"m\"\nversion = \"0.1.0\"\n"
        );
        let out = set_toml_string(&out, "mod", "version", "0.2.0").unwrap();
        assert!(out.ends_with("version = \"0.2.0\"\n"), "{out}");
        assert_eq!(set_toml_string(text, "mod", "missing", "x"), None);
    }

    #[test]
    fn scan_assets_sorts_by_kind() {
        let dir = tempfile::tempdir().unwrap();
        for f in [
            "icons/b.png",
            "icons/a.png",
            "flags/BEL.tga",
            "loc/translations.csv",
            "icons/readme.txt",
        ] {
            let p = dir.path().join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let kinds: Vec<(AssetKind, String)> = scan_assets(dir.path())
            .into_iter()
            .map(|a| (a.kind, a.rel.to_string_lossy().replace('\\', "/")))
            .collect();
        assert_eq!(
            kinds,
            [
                (AssetKind::Icon, "icons/a.png".into()),
                (AssetKind::Icon, "icons/b.png".into()),
                (AssetKind::Other, "icons/readme.txt".into()),
                (AssetKind::Flag, "flags/BEL.tga".into()),
                (AssetKind::Translation, "loc/translations.csv".into()),
            ]
        );
    }
}
