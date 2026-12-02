//! A fake Studio for the spirit view: documents in memory, recorded edits,
//! a check by the real driver, and (for screenshots) the Studio's own
//! SpriteCache reading the user's install at run time.

#![allow(dead_code)]

use egui::{Context, TextureHandle};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_driver::check_project;
use march_edit::{DeclPath, EditOp};
use march_gamepack::{GameData, GamePack};
use march_hoi4::Hoi4Pack;
use march_sema::CheckOutput;
use march_studio_spirit::{SpiritHost, code_box};
use march_studio_ui::SpriteCache;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXAMPLE: &str = include_str!("../../../../examples/valid/spirit_basic.march");
pub const FILE: &str = "src/spirits.march";

pub const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

pub fn spirit_path(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("spirit".into(), name.into())],
    }
}

/// Checks a project whose only file is `src/spirits.march` = `text`.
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
    pub root: Option<PathBuf>,
    pub sprites: Option<SpriteCache>,
    /// What the fake modifier picker returns when its button is clicked.
    pub next_modifier: Option<String>,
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
            root: None,
            sprites: None,
            next_modifier: None,
        }
    }

    pub fn checked(text: &str) -> FakeHost {
        FakeHost {
            check: Some(check(text)),
            ..FakeHost::new(text)
        }
    }

    /// Game art from `install`, the mod's icons from `root`.
    pub fn with_art(mut self, install: Option<PathBuf>, root: &Path) -> FakeHost {
        self.sprites = Some(SpriteCache::new(install.clone(), root.to_owned()));
        self.install = install;
        self.root = Some(root.to_owned());
        self
    }
}

impl SpiritHost for FakeHost {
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
    fn project_root(&self) -> Option<PathBuf> {
        self.root.clone()
    }
    fn sprite(&mut self, ctx: &Context, name: &str) -> Option<TextureHandle> {
        let s = self.sprites.as_mut()?;
        let tex = s.texture(ctx, name);
        (!s.is_missing(name)).then_some(tex)
    }
    fn sprite_names(&mut self, prefix: &str) -> Vec<String> {
        self.sprites
            .as_mut()
            .map(|s| s.sprite_names(prefix))
            .unwrap_or_default()
    }
    fn effect_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, &dedent(source));
    }
    fn condition_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn modifier_menu(&mut self, ui: &mut egui::Ui, _: egui::Id, label: &str) -> Option<String> {
        // Like the Inspector: "+ Label" is a link, "Label" an add button.
        let shown = match label.strip_prefix("+ ") {
            Some(_) => label.to_owned(),
            None => format!("{}  {label}", march_studio_ui::icons::PLUS),
        };
        let r = ui.add(egui::Button::new(shown).frame(false));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let clicked = r.clicked();
        if clicked {
            self.next_modifier.take()
        } else {
            None
        }
    }
}

/// Statements one per line without their indentation.
fn dedent(source: &str) -> String {
    source.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

/// The HOI4 install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}

/// The Studio's theme and fonts.
pub fn setup(ctx: &Context, kind: march_studio_ui::ThemeKind) {
    march_studio_ui::install_fonts(ctx);
    march_studio_ui::Theme::get(kind).apply(ctx);
}
