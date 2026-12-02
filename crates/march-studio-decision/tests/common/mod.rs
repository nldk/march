//! A fake Studio for the decision view: documents in memory, recorded
//! edits, a check by the real driver, the real theme and fonts, and (for
//! screenshots) game sprites read from the user's install at run time.

#![allow(dead_code)]

use egui::{Context, TextureHandle};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_driver::check_project;
use march_edit::{DeclPath, EditOp};
use march_gamepack::{GameData, GamePack};
use march_hoi4::Hoi4Pack;
use march_map::{Country, Map, MapInput, ProvinceDef, ProvinceKind, RgbImage, State};
use march_sema::CheckOutput;
use march_studio_decision::DecisionHost;
use march_studio_event::{EventHost, code_box};
use march_studio_ui::{SpriteCache, Theme, ThemeKind};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXAMPLE: &str = include_str!("../../../../examples/valid/decisions_basic.march");
pub const FILE: &str = "src/decisions.march";

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

pub fn category_path(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("decisionCategory".into(), name.into())],
    }
}

pub fn decision_path(category: &str, name: &str) -> DeclPath {
    let mut p = category_path(category);
    p.segments.push(("decision".into(), name.into()));
    p
}

/// Checks a project whose only file is `src/decisions.march` = `text`.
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

/// The game id the checker gave category `name`.
pub fn category_id(check: &CheckOutput, name: &str) -> String {
    check
        .symbols
        .defs
        .iter()
        .find(|d| d.name == name)
        .and_then(|d| d.generated_ids.first().cloned())
        .expect("generated id")
}

pub struct FakeHost {
    pub texts: HashMap<PathBuf, String>,
    pub check: Option<Arc<CheckOutput>>,
    pub ops: Vec<EditOp>,
    /// The Studio's selection (the view writes and follows it).
    pub selected: Option<DeclPath>,
    pub pack: Option<Hoi4Pack>,
    pub install: Option<PathBuf>,
    pub sprites: Option<SpriteCache>,
    pub picks: Vec<march_studio_ui::PickRequest>,
    /// The loaded map the harness shares with the view
    /// (`march_studio_ui::shared::set_map`): names on place chips.
    pub map: Option<Arc<Map>>,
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
            picks: Vec::new(),
            map: None,
        }
    }

    pub fn with_map(mut self) -> FakeHost {
        self.map = Some(small_map());
        self
    }

    pub fn checked(text: &str) -> FakeHost {
        FakeHost {
            check: Some(check(text)),
            ..FakeHost::new(text)
        }
    }

    /// Game art from `install` (read at run time, never stored).
    pub fn with_art(mut self, install: &Path) -> FakeHost {
        self.sprites = Some(SpriteCache::new(
            Some(install.to_owned()),
            std::env::temp_dir(),
        ));
        self.install = Some(install.to_owned());
        self
    }

    /// Applies the recorded `ReplaceText` edits to the document, in order.
    pub fn text_after(&self) -> String {
        let mut text = self.texts[&PathBuf::from(FILE)].clone();
        for op in &self.ops {
            if let EditOp::ReplaceText {
                start,
                end,
                text: t,
                ..
            } = op
            {
                text = format!("{}{t}{}", &text[..*start as usize], &text[*end as usize..]);
            }
        }
        text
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
        let cache = self.sprites.as_mut()?;
        let tex = cache.texture(ctx, name);
        (!cache.is_missing(name)).then_some(tex)
    }
    fn effect_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn condition_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn request_pick(&mut self, req: march_studio_ui::PickRequest) {
        self.picks.push(req);
    }
}

impl DecisionHost for FakeHost {
    fn selected(&self) -> Option<DeclPath> {
        self.selected.clone()
    }
}

/// The HOI4 install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}

/// The Studio's theme and fonts on a test context.
pub fn setup(ctx: &Context, kind: ThemeKind) {
    march_studio_ui::install_fonts(ctx);
    Theme::get(kind).apply(ctx);
}

/// A stand-in game install: decision sprites (names only) and the game's
/// decisions of category `category`.
pub fn fake_install(category: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for dir in [
        "interface",
        "common/decisions/categories",
        "localisation/english",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("interface/decisions.gfx"),
        "spriteTypes = {\n\
         spriteType = { name = \"GFX_decision_generic_decision\" texturefile = \"gfx/interface/decisions/a.dds\" }\n\
         spriteType = { name = \"GFX_decision_generic_army_support\" texturefile = \"gfx/interface/decisions/b.dds\" }\n\
         spriteType = { name = \"GFX_decision_category_generic\" texturefile = \"gfx/interface/decisions/c.dds\" }\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("common/decisions/game.txt"),
        format!(
            "{category} = {{\n\tboost_popularity = {{\n\t\tcost = 75\n\t\tdays_remove = 35\n\t\tavailable = {{ has_war = no }}\n\t}}\n}}\n"
        ),
    )
    .unwrap();
    fs::write(
        root.join("localisation/english/game_l_english.yml"),
        format!("l_english:\n boost_popularity:0 \"Boost Popularity\"\n {category}:0 \"Political Actions\"\n {category}_desc:0 \"What the government can do.\"\n"),
    )
    .unwrap();
    fs::write(
        root.join("common/decisions/categories/cats.txt"),
        format!("{category} = {{\n\ticon = generic_political_actions\n}}\n"),
    )
    .unwrap();
    tmp
}

/// A small stand-in map of the Low Countries: states 6 (Flanders), 7
/// (Wallonia), 8 (Antwerp), 9 (Limburg) and 10 (Luxembourg) and their
/// countries, with the game's names.
pub fn small_map() -> Arc<Map> {
    let states = [
        (6, "Flanders", "BEL"),
        (7, "Wallonia", "BEL"),
        (8, "Antwerp", "BEL"),
        (9, "Limburg", "HOL"),
        (10, "Luxembourg", "LUX"),
    ];
    let color = |i: usize| [10 * (i as u8 + 1), 0, 0];
    let provinces: Vec<ProvinceDef> = (0..states.len())
        .map(|i| ProvinceDef {
            id: i as u32 + 1,
            color: color(i),
            kind: ProvinceKind::Land,
            coastal: None,
            terrain: "plains".into(),
            continent: 1,
        })
        .collect();
    let country = |tag: &str, name: &str, c: [u8; 3]| Country {
        tag: tag.into(),
        name: name.into(),
        color: c,
        capital: None,
    };
    Arc::new(Map::build(MapInput {
        image: RgbImage {
            width: states.len() as u32,
            height: 1,
            pixels: (0..states.len()).map(color).collect(),
        },
        provinces,
        states: states
            .iter()
            .enumerate()
            .map(|(i, (id, name, owner))| State {
                id: *id,
                key: format!("STATE_{id}"),
                name: (*name).into(),
                provinces: vec![i as u32 + 1],
                owner: Some((*owner).into()),
                ..State::default()
            })
            .collect(),
        countries: vec![
            country("BEL", "Belgium", [190, 160, 40]),
            country("HOL", "Netherlands", [230, 120, 30]),
            country("LUX", "Luxembourg", [90, 140, 200]),
            country("ENG", "United Kingdom", [170, 40, 50]),
            country("FRA", "France", [50, 80, 170]),
        ],
        ..MapInput::default()
    }))
}
