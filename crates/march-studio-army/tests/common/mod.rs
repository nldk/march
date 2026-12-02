//! A fake Studio for the army view: documents in memory (edits applied to
//! them, like the workspace does), a small made-up catalog and game army,
//! recorded picks and errors; for screenshots the Studio's sprite cache
//! over the user's install.

#![allow(dead_code)]

use egui::{Context, TextureHandle};
use march_edit::{DeclPath, EditOp};
use march_gamepack::army::{ArmyCatalog, EquipmentDef, SubUnitDef};
use march_gamepack::start::{
    AirWingStart, ArmyStart, CountryStart, DivisionStart, ProductionStart, TemplateStart,
};
use march_gamepack::{GameData, GamePack};
use march_studio_army::ArmyHost;
use march_studio_army::ops::apply_text;
use march_studio_ui::{PickRequest, SpriteCache};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FILE: &str = "src/setup.march";

pub fn setup_path(tag: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("setup".into(), tag.into())],
    }
}

/// A setup that owns its army.
pub const OWNED: &str = r#"setup BEL {
    stability = 65%
    army {
        template Infanterie {
            regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
            support = [engineer, recon]
        }
        template ChasseursArdennais {
            name = "Chasseurs Ardennais"
            regiments = [[infantry, infantry], [infantry, infantry]]
            support = [recon]
        }
        division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
        division "2e Infanterie" { template = Infanterie; at = Province(6446) }
        division { template = ChasseursArdennais; at = Province(3220) }
        airWing { at = State(6); equipment = fighter_equipment_1; amount = 24 }
        production { equipment = infantry_equipment_1; factories = 3 }
    }
}
"#;

/// A setup that keeps the game's army.
pub const KEEPS: &str = "setup BEL {\n    stability = 65%\n}\n";

fn unit(
    id: &str,
    name: &str,
    abbr: &str,
    group: &str,
    width: f64,
    org: f64,
    need: &[(&str, f64)],
) -> SubUnitDef {
    SubUnitDef {
        id: id.into(),
        name: name.into(),
        abbreviation: Some(abbr.into()),
        group: group.into(),
        support: group == "support",
        sprite: Some(format!("GFX_unit_{id}_icon_medium")),
        combat_width: width,
        max_organisation: org,
        max_strength: 10.0,
        manpower: 1000.0,
        maximum_speed: None,
        need: need.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
    }
}

fn eq(id: &str, name: &str, arch: Option<&str>, year: u16, stats: &[(&str, f64)]) -> EquipmentDef {
    EquipmentDef {
        id: id.into(),
        name: name.into(),
        archetype: arch.map(Into::into),
        is_archetype: arch.is_none(),
        year: Some(year),
        stats: stats.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
    }
}

/// Made-up sub-units in the game's ids.
pub fn catalog() -> ArmyCatalog {
    let gun = [
        ("soft_attack", 6.0),
        ("hard_attack", 1.0),
        ("defense", 22.0),
        ("breakthrough", 3.0),
        ("maximum_speed", 4.0),
        ("build_cost_ic", 0.5),
    ];
    let mut c = ArmyCatalog {
        sub_units: vec![
            unit(
                "infantry",
                "Infantry",
                "INF",
                "infantry",
                2.0,
                60.0,
                &[("infantry_equipment", 100.0)],
            ),
            unit(
                "cavalry",
                "Cavalry",
                "CAV",
                "mobile",
                2.0,
                70.0,
                &[("infantry_equipment", 120.0)],
            ),
            unit(
                "light_armor",
                "Light Tanks",
                "LARM",
                "armor",
                2.0,
                10.0,
                &[("light_tank_equipment", 60.0)],
            ),
            unit(
                "artillery_brigade",
                "Artillery",
                "ART",
                "combat_support",
                3.0,
                0.0,
                &[("artillery_equipment", 24.0)],
            ),
            unit(
                "anti_tank_brigade",
                "Anti-Tank",
                "AT",
                "combat_support",
                1.0,
                0.0,
                &[("anti_tank_equipment", 24.0)],
            ),
            unit(
                "engineer",
                "Engineer Company",
                "ENG",
                "support",
                0.0,
                20.0,
                &[("infantry_equipment", 30.0)],
            ),
            unit(
                "recon",
                "Recon Company",
                "REC",
                "support",
                0.0,
                30.0,
                &[("infantry_equipment", 30.0)],
            ),
        ],
        equipment: vec![
            eq("infantry_equipment", "Infantry Equipment", None, 1918, &gun),
            eq(
                "infantry_equipment_1",
                "Infantry Equipment I",
                Some("infantry_equipment"),
                1936,
                &gun,
            ),
            eq(
                "artillery_equipment_1",
                "Artillery I",
                Some("artillery_equipment"),
                1934,
                &[
                    ("soft_attack", 25.0),
                    ("breakthrough", 6.0),
                    ("maximum_speed", 4.0),
                    ("build_cost_ic", 3.5),
                ],
            ),
            eq(
                "anti_tank_equipment_1",
                "Anti-Tank I",
                Some("anti_tank_equipment"),
                1934,
                &[
                    ("soft_attack", 4.0),
                    ("hard_attack", 20.0),
                    ("maximum_speed", 4.0),
                    ("build_cost_ic", 4.0),
                ],
            ),
            eq(
                "fighter_equipment_1",
                "Fighter I",
                Some("fighter_equipment"),
                1936,
                &[],
            ),
        ],
        tech_equipment: BTreeMap::new(),
    };
    c.sort();
    c
}

/// The game's army of BEL, made up.
pub fn game_army() -> ArmyStart {
    ArmyStart {
        templates: vec![
            TemplateStart {
                name: "Infanterie".into(),
                regiments: vec![vec!["infantry".into(); 3], vec!["infantry".into(); 3]],
                support: vec!["engineer".into()],
                names_group: None,
                ..Default::default()
            },
            TemplateStart {
                name: "Cavalerie".into(),
                regiments: vec![vec!["cavalry".into(); 2]],
                support: vec![],
                names_group: None,
                ..Default::default()
            },
        ],
        divisions: vec![
            DivisionStart {
                name: Some("1e Infanterie".into()),
                template: "Infanterie".into(),
                province: 6446,
                ..Default::default()
            },
            DivisionStart {
                name: None,
                name_order: Some(2),
                template: "Infanterie".into(),
                province: 3220,
                ..Default::default()
            },
            DivisionStart {
                name: Some("1e Cavalerie".into()),
                template: "Cavalerie".into(),
                province: 6446,
                ..Default::default()
            },
        ],
        air_wings: vec![AirWingStart {
            state: 6,
            equipment: "fighter_equipment_1".into(),
            amount: 24,
            ..Default::default()
        }],
        production: vec![ProductionStart {
            equipment: "infantry_equipment_1".into(),
            factories: 2,
            ..Default::default()
        }],
        verbatim: vec![],
    }
}

pub struct FakeHost {
    pub texts: HashMap<PathBuf, String>,
    pub ops: Vec<EditOp>,
    pub catalog: Option<Arc<ArmyCatalog>>,
    pub start: Option<CountryStart>,
    pub game: Option<Arc<GameData>>,
    pub sprites: Option<SpriteCache>,
    pub picks: Vec<PickRequest>,
    pub errors: Vec<String>,
    pub shown: Vec<(DeclPath, Vec<u32>)>,
    pub imported: usize,
    /// The live check's findings (all in [`FILE`]).
    pub diagnostics: Vec<march_diagnostics::Diagnostic>,
    /// The game's own import ("Edit the army"), when the install is used.
    pub import: Option<String>,
    /// DLC "Require these DLC" added to mod.toml.
    pub required: Vec<String>,
    /// The DLC "Also keep an army for players without them" asked to leave out.
    pub without: Option<Vec<String>>,
    pub tmp: tempfile::TempDir,
}

impl FakeHost {
    pub fn new(text: &str) -> FakeHost {
        FakeHost {
            texts: HashMap::from([(PathBuf::from(FILE), text.to_owned())]),
            ops: Vec::new(),
            catalog: Some(Arc::new(catalog())),
            start: Some(CountryStart {
                army: Some(game_army()),
                ..Default::default()
            }),
            game: None,
            sprites: None,
            picks: Vec::new(),
            errors: Vec::new(),
            shown: Vec::new(),
            imported: 0,
            diagnostics: Vec::new(),
            import: None,
            required: Vec::new(),
            without: None,
            tmp: tempfile::tempdir().unwrap(),
        }
    }

    pub fn text(&self) -> &str {
        &self.texts[Path::new(FILE)]
    }

    /// The installed game's sprites, catalog and names, when found, and
    /// with `real_army` Belgium's own army (read and imported by the pack).
    pub fn with_install(self) -> FakeHost {
        self.with_game(false)
    }

    pub fn with_game(mut self, real_army: bool) -> FakeHost {
        let root = self.tmp.path().to_owned();
        match game_install() {
            Some(install) => {
                let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
                self.catalog = pack.visuals().unwrap().army_catalog(Some(&install));
                if real_army {
                    let at = march_studio_army::host::START;
                    self.start = Some(CountryStart {
                        army: pack.army_start(&install, "BEL", at),
                        ..Default::default()
                    });
                    self.import = pack.import_army(&install, "BEL", at);
                }
                if let Ok(g) = pack.load_game(Some(&install)) {
                    self.game = Some(Arc::new(g));
                }
                self.sprites = Some(SpriteCache::new(Some(install), root));
            }
            None => self.sprites = Some(SpriteCache::new(None, root)),
        }
        self
    }
}

impl ArmyHost for FakeHost {
    fn source(&self, file: &Path) -> Option<String> {
        self.texts.get(file).cloned()
    }
    fn apply(&mut self, op: EditOp) {
        if let EditOp::ReplaceText { file, .. } = &op {
            let t = self.texts.get_mut(file).unwrap();
            *t = apply_text(t, &op);
        }
        self.ops.push(op);
    }
    fn game(&self) -> Option<Arc<GameData>> {
        self.game.clone()
    }
    fn catalog(&mut self) -> Option<Arc<ArmyCatalog>> {
        self.catalog.clone()
    }
    fn game_start(&mut self, _tag: &str) -> Option<CountryStart> {
        self.start.clone()
    }
    fn import_army(&mut self, _tag: &str) -> Option<String> {
        self.imported += 1;
        if let Some(text) = &self.import {
            return Some(text.clone());
        }
        let army = self.start.as_ref()?.army.as_ref()?;
        Some(march_studio_army::syntax::army_text(army, ""))
    }
    fn sprite(&mut self, ctx: &Context, name: &str) -> Option<TextureHandle> {
        let cache = self.sprites.as_mut()?;
        let tex = cache.texture(ctx, name);
        (!cache.is_missing(name)).then_some(tex)
    }
    fn request_pick(&mut self, req: PickRequest) {
        self.picks.push(req);
    }
    fn show_on_map(&mut self, _ctx: &Context, decl: &DeclPath, provinces: Vec<u32>) {
        self.shown.push((decl.clone(), provinces));
    }
    fn error(&mut self, message: String) {
        self.errors.push(message);
    }
    fn diagnostics(&self, _file: &Path) -> Vec<march_diagnostics::Diagnostic> {
        self.diagnostics.clone()
    }
    fn require_dlc(&mut self, dlcs: &[String]) {
        self.required.extend(dlcs.iter().cloned());
    }
    fn import_army_without(&mut self, _tag: &str, without: &[String]) -> Option<String> {
        self.without = Some(without.to_vec());
        Some(
            "army {\n    template Infanterie { regiments = [[infantry, infantry]] }\n    \
             division \"1e Infanterie\" { template = Infanterie; at = Province(6446) }\n}\n"
                .into(),
        )
    }
}

/// The HOI4 install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| march_hoi4::Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}
