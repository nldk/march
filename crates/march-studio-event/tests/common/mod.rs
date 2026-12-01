//! A fake Studio for the event view: documents in memory, recorded edits,
//! a check by the real driver, and (for screenshots) game sprites read from
//! the user's install at run time.

#![allow(dead_code)]

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_diagnostics::FileId;
use march_driver::check_project;
use march_edit::{DeclPath, EditOp};
use march_gamepack::{GameData, GamePack};
use march_hoi4::Hoi4Pack;
use march_pdx::PdxValue;
use march_sema::CheckOutput;
use march_studio_event::{EventHost, code_box};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXAMPLE: &str = include_str!("../../../../examples/valid/event_conditions.march");
pub const FILE: &str = "src/events.march";

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

pub fn event_path(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("event".into(), name.into())],
    }
}

/// Checks a project whose only file is `src/events.march` = `text`.
pub fn check(text: &str) -> Arc<CheckOutput> {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("mod.toml"), MOD_TOML).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join(FILE), text).unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (mut project, _) = Project::load(
        root,
        &LoadOptions {
            offline: true,
            ..Default::default()
        },
    )
    .unwrap();
    project.register_pack_lib(&pack);
    let variant = resolve_variant(&project.manifest, &VariantSpec::Default, false).unwrap();
    let checked = check_project(
        &project,
        &variant,
        &pack,
        GameData::default(),
        &Default::default(),
    );
    assert!(!checked.has_errors(), "{:?}", checked.all_diagnostics());
    Arc::new(checked.output)
}

pub struct FakeHost {
    pub texts: HashMap<PathBuf, String>,
    pub check: Option<Arc<CheckOutput>>,
    pub ops: Vec<EditOp>,
    pub selected: Option<DeclPath>,
    pub pack: Option<Hoi4Pack>,
    pub install: Option<PathBuf>,
    pub sprites: Option<Sprites>,
}

impl FakeHost {
    pub fn new(text: &str) -> FakeHost {
        FakeHost {
            texts: HashMap::from([(PathBuf::from(FILE), text.to_owned())]),
            check: None,
            ops: Vec::new(),
            selected: None,
            pack: Some(Hoi4Pack::bundled().unwrap()),
            install: None,
            sprites: None,
        }
    }

    pub fn checked(text: &str) -> FakeHost {
        FakeHost {
            check: Some(check(text)),
            ..FakeHost::new(text)
        }
    }
}

impl EventHost for FakeHost {
    fn source(&self, file: &Path) -> Option<&str> {
        self.texts.get(file).map(String::as_str)
    }
    fn check(&self) -> Option<Arc<CheckOutput>> {
        self.check.clone()
    }
    fn apply(&mut self, op: EditOp) {
        self.ops.push(op);
    }
    fn select(&mut self, decl: DeclPath) {
        self.selected = Some(decl);
    }
    fn pack(&self) -> Option<&dyn GamePack> {
        self.pack.as_ref().map(|p| p as &dyn GamePack)
    }
    fn install(&self) -> Option<PathBuf> {
        self.install.clone()
    }
    fn sprite(&mut self, ctx: &Context, name: &str) -> Option<TextureHandle> {
        self.sprites.as_mut()?.texture(ctx, name)
    }
    fn effect_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn condition_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
}

/// The HOI4 install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}

/// Game sprites by GFX name, decoded from the install's DDS files (test
/// stand-in for the Studio's SpriteCache).
pub struct Sprites {
    install: PathBuf,
    files: HashMap<String, String>,
    cache: HashMap<String, Option<TextureHandle>>,
}

impl Sprites {
    pub fn new(install: &Path) -> Sprites {
        let mut files = HashMap::new();
        for entry in fs::read_dir(install.join("interface"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "gfx") {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let (nodes, _) =
                march_pdx::reader::read_script(&String::from_utf8_lossy(&bytes), FileId(0));
            index(&nodes, &mut files);
        }
        Sprites {
            install: install.to_owned(),
            files,
            cache: HashMap::new(),
        }
    }

    fn texture(&mut self, ctx: &Context, name: &str) -> Option<TextureHandle> {
        if let Some(t) = self.cache.get(name) {
            return t.clone();
        }
        let tex = self
            .files
            .get(name)
            .and_then(|rel| decode_dds(&self.install.join(rel)))
            .map(|img| ctx.load_texture(name, img, TextureOptions::LINEAR));
        self.cache.insert(name.to_owned(), tex.clone());
        tex
    }
}

fn index(nodes: &[march_pdx::PdxNode], out: &mut HashMap<String, String>) {
    for n in nodes {
        let PdxValue::Block(children) = &n.value else {
            continue;
        };
        let get = |k: &str| {
            children
                .iter()
                .find(|c| c.key.eq_ignore_ascii_case(k))
                .and_then(|c| match &c.value {
                    PdxValue::Str(s) | PdxValue::Ident(s) => Some(s.clone()),
                    _ => None,
                })
        };
        if let (Some(name), Some(tex)) = (get("name"), get("texturefile")) {
            out.insert(name, tex.replace('\\', "/"));
        } else {
            index(children, out);
        }
    }
}

/// Uncompressed DDS (what the event art uses) → RGBA.
fn decode_dds(path: &Path) -> Option<ColorImage> {
    let bytes = fs::read(path).ok()?;
    let dds = ddsfile::Dds::read(&mut &bytes[..]).ok()?;
    let (w, h) = (dds.get_width() as usize, dds.get_height() as usize);
    let data = dds.get_data(0).ok()?;
    let spf = &dds.header.spf;
    let (bits, masks) = match (spf.rgb_bit_count, spf.r_bit_mask) {
        (Some(bits), Some(r)) => (
            bits as usize,
            [
                r,
                spf.g_bit_mask?,
                spf.b_bit_mask?,
                spf.a_bit_mask.unwrap_or(0),
            ],
        ),
        // DX10 header: B8G8R8A8.
        _ => (32, [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000]),
    };
    let step = bits / 8;
    if step < 3 || data.len() < w * h * step {
        return None;
    }
    let channel = |px: u32, mask: u32| -> u8 {
        if mask == 0 {
            return 255;
        }
        ((px & mask) >> mask.trailing_zeros()) as u8
    };
    let mut rgba = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let mut px = 0u32;
        for b in 0..step {
            px |= (data[i * step + b] as u32) << (8 * b);
        }
        rgba.extend([
            channel(px, masks[0]),
            channel(px, masks[1]),
            channel(px, masks[2]),
            channel(px, masks[3]),
        ]);
    }
    Some(ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// Stand-ins for the Studio themes (track 2 owns the real ones): the
/// palette ideas of spec §8a applied to egui's visuals.
#[derive(Clone, Copy, Debug)]
pub enum Look {
    Wartime,
    Slate,
}

pub fn apply_look(ctx: &Context, look: Look) {
    let (bg, panel, faint, extreme, text, accent, border, radius) = match look {
        Look::Wartime => (
            Color32::from_rgb(30, 29, 24),
            Color32::from_rgb(36, 34, 28),
            Color32::from_rgb(44, 42, 34),
            Color32::from_rgb(22, 21, 17),
            Color32::from_rgb(226, 216, 190),
            Color32::from_rgb(201, 164, 92),
            Color32::from_rgb(78, 70, 52),
            2u8,
        ),
        Look::Slate => (
            Color32::from_rgb(27, 30, 35),
            Color32::from_rgb(31, 35, 41),
            Color32::from_rgb(38, 43, 50),
            Color32::from_rgb(20, 23, 27),
            Color32::from_rgb(214, 219, 226),
            Color32::from_rgb(86, 156, 255),
            Color32::from_rgb(56, 62, 72),
            6u8,
        ),
    };
    let mut v = egui::Visuals::dark();
    v.panel_fill = bg;
    v.window_fill = panel;
    v.faint_bg_color = faint;
    v.extreme_bg_color = extreme;
    v.override_text_color = Some(text);
    v.selection.bg_fill = accent.linear_multiply(0.35);
    v.selection.stroke = egui::Stroke::new(1.0, accent);
    v.hyperlink_color = accent;
    v.window_stroke = egui::Stroke::new(1.0, border);
    let r = egui::CornerRadius::same(radius);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);
    v.widgets.inactive.weak_bg_fill = faint;
    v.widgets.inactive.bg_fill = Color32::from_rgb(58, 56, 48).lerp_to_gamma(bg, 0.2);
    v.widgets.hovered.weak_bg_fill = faint.lerp_to_gamma(accent, 0.15);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);
    v.window_corner_radius = egui::CornerRadius::same(radius + 2);
    ctx.set_visuals(v);
}

/// egui's fonts plus Phosphor (the Studio installs its own; track 2).
/// `false`: Phosphor was not found, icons will be missing.
pub fn install_fonts(ctx: &Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(bytes) = phosphor_font() {
        fonts.font_data.insert(
            "phosphor".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(fam)
                .or_default()
                .push("phosphor".into());
        }
        ctx.set_fonts(fonts);
        return true;
    }
    ctx.set_fonts(fonts);
    false
}

/// Phosphor's font from the local cargo registry (the Studio bundles it).
fn phosphor_font() -> Option<Vec<u8>> {
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo")))?;
    for entry in fs::read_dir(home.join("registry/src")).ok()?.flatten() {
        let p = entry.path().join("egui-phosphor-0.14.0/res/Phosphor.ttf");
        if let Ok(b) = fs::read(p) {
            return Some(b);
        }
    }
    None
}
