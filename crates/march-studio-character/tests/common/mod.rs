//! A fake Studio for the character view: documents in memory, recorded
//! edits, a check by the real driver, a small game data set, and (for
//! screenshots) the Studio's sprite cache over the user's install.

#![allow(dead_code)]

use egui::{Context, TextureHandle};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_driver::check_project;
use march_edit::{DeclInfo, DeclPath, EditOp};
use march_gamepack::{GameData, GameObject, GamePack};
use march_hoi4::Hoi4Pack;
use march_sema::CheckOutput;
use march_studio_character::CharacterHost;
use march_studio_event::code_box;
use march_studio_inspector::model::source::Schemas;
use march_studio_ui::{PickRequest, SpriteCache};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const EXAMPLE: &str = include_str!("../../../../examples/valid/character_basic.march");
pub const FILE: &str = "src/characters.march";

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

pub fn character_path(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("character".into(), name.into())],
    }
}

/// The pack's construct schemas.
pub fn schemas() -> Arc<Schemas> {
    march_studio_inspector::pack_schemas(&Hoi4Pack::bundled().unwrap())
}

pub fn path(name: &str) -> DeclPath {
    character_path(name)
}

/// Character `name` read from `text`.
pub fn read(text: &str, name: &str) -> march_studio_character::model::CharacterModel {
    march_studio_character::model::CharacterModel::read(text, &path(name), &schemas()).unwrap()
}

pub fn role_path(name: &str, role: &str) -> DeclPath {
    let mut p = character_path(name);
    p.segments.push((role.into(), String::new()));
    p
}

/// Checks a project whose only file is `src/characters.march` = `text`.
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
    Arc::new(checked.output)
}

fn obj(id: &str, name: &str, roles: Option<&str>) -> GameObject {
    GameObject {
        id: id.into(),
        name: name.into(),
        props: roles
            .map(|r| BTreeMap::from([("roles".to_owned(), r.to_owned())]))
            .unwrap_or_default(),
    }
}

/// A few game objects, like the installed game gives them.
pub fn small_game() -> GameData {
    let mut g = GameData::default();
    g.objects.insert(
        "Country".into(),
        vec![obj("BEL", "Belgium", None), obj("FRA", "France", None)],
    );
    g.objects.insert(
        "SubIdeology".into(),
        vec![
            obj("despotism", "despotism", None),
            obj("conservatism", "conservatism", None),
        ],
    );
    g.objects.insert(
        "LeaderTrait".into(),
        vec![
            obj("cautious", "Cautious", Some("countryLeader")),
            obj(
                "captain_of_industry",
                "Captain of Industry",
                Some("advisor"),
            ),
        ],
    );
    g.objects.insert(
        "UnitLeaderTrait".into(),
        vec![
            obj(
                "career_officer",
                "Career Officer",
                Some("corpsCommander fieldMarshal"),
            ),
            obj(
                "organizer",
                "Organizer",
                Some("corpsCommander fieldMarshal"),
            ),
            obj("seawolf", "Sea Wolf", Some("navyLeader")),
            obj("lucky", "Lucky", None),
        ],
    );
    g
}

pub struct FakeHost {
    pub texts: HashMap<PathBuf, String>,
    pub check: Option<Arc<CheckOutput>>,
    pub game: Option<Arc<GameData>>,
    pub ops: Vec<EditOp>,
    pub selected: Option<DeclPath>,
    pub pack: Option<Hoi4Pack>,
    pub install: Option<PathBuf>,
    pub root: PathBuf,
    /// Keeps a temporary project folder alive.
    pub tmp: Option<tempfile::TempDir>,
    pub sprites: Option<SpriteCache>,
    /// Every sprite asked for.
    pub asked: Vec<String>,
    pub picks: Vec<PickRequest>,
    pub errors: Vec<String>,
}

impl FakeHost {
    pub fn new(text: &str) -> FakeHost {
        let tmp = tempfile::tempdir().unwrap();
        FakeHost {
            texts: HashMap::from([(PathBuf::from(FILE), text.to_owned())]),
            check: None,
            game: Some(Arc::new(small_game())),
            ops: Vec::new(),
            selected: None,
            pack: Some(Hoi4Pack::bundled().unwrap()),
            install: None,
            root: tmp.path().to_owned(),
            tmp: Some(tmp),
            sprites: None,
            asked: Vec::new(),
            picks: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub fn checked(text: &str) -> FakeHost {
        FakeHost {
            check: Some(check(text)),
            ..FakeHost::new(text)
        }
    }

    /// Sprites from the installed game (and the game's data) when found.
    pub fn with_install(mut self) -> FakeHost {
        if let Some(install) = game_install() {
            self.sprites = Some(SpriteCache::new(Some(install.clone()), self.root.clone()));
            if let Ok(g) = Hoi4Pack::bundled().unwrap().load_game(Some(&install)) {
                self.game = Some(Arc::new(g));
            }
            self.install = Some(install);
        } else {
            self.sprites = Some(SpriteCache::new(None, self.root.clone()));
        }
        self
    }
}

impl CharacterHost for FakeHost {
    fn source(&self, file: &Path) -> Option<String> {
        self.texts.get(file).cloned()
    }
    fn check(&self) -> Option<Arc<CheckOutput>> {
        self.check.clone()
    }
    fn game(&self) -> Option<Arc<GameData>> {
        self.game.clone()
    }
    fn schemas(&mut self) -> Arc<Schemas> {
        march_studio_inspector::pack_schemas(&Hoi4Pack::bundled().unwrap())
    }
    fn decls(&self) -> Vec<DeclInfo> {
        Vec::new()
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
        Some(self.root.clone())
    }
    fn sprite(&mut self, ctx: &Context, name: &str) -> Option<TextureHandle> {
        self.asked.push(name.to_owned());
        let cache = self.sprites.as_mut()?;
        let tex = cache.texture(ctx, name);
        (!cache.is_missing(name)).then_some(tex)
    }
    fn condition_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn effect_list(&mut self, ui: &mut egui::Ui, _: &DeclPath, _: &str, source: &str) {
        code_box(ui, source);
    }
    fn error(&mut self, message: String) {
        self.errors.push(message);
    }
    fn request_pick(&mut self, req: PickRequest) {
        self.picks.push(req);
    }
}

/// The HOI4 install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}

/// A small PNG.
pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([(x * 4) as u8, (y * 2) as u8, 120, 255])
    })
    .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
    .unwrap();
    out
}
