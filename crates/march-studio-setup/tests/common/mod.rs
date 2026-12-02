//! A fake Studio for the setup view: documents in memory (edits applied
//! to them, as the workspace does), a fixture start reader standing in
//! for the pack's (bookmarks, DLC branches, a later date block), a few game
//! objects, and (for screenshots) the Studio's sprite cache over the
//! user's install.

#![allow(dead_code)]

use egui::{Context, TextureHandle};
use march_edit::{DeclInfo, DeclPath, EditOp};
use march_gamepack::start::{Bookmark, CountryStart, Date, DlcSet, StartData, StateStart};
use march_gamepack::{GameObject, GamePack};
use march_hoi4::Hoi4Pack;
use march_pdx::PdxNode;
use march_studio_setup::SetupHost;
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

/// The start reader of a small made-up game: Belgium's start, with a DLC
/// branch and a later date block that re-sets stability and politics.
pub struct FakeStart;

pub const DLC_A: &str = "Expansion A";
pub const DLC_B: &str = "Expansion B";

impl StartData for FakeStart {
    fn dlcs(&self) -> Vec<String> {
        vec![DLC_A.into(), DLC_B.into()]
    }
    fn bookmarks(&self) -> Vec<Bookmark> {
        vec![
            Bookmark {
                name: "The Gathering Storm".into(),
                date: Date(1936, 1, 1),
            },
            Bookmark {
                name: "Blitzkrieg".into(),
                date: Date(1939, 8, 14),
            },
        ]
    }
    fn country_file(&self, tag: &str) -> Option<PathBuf> {
        (tag == "BEL").then(|| PathBuf::from("history/countries/BEL - Belgium.txt"))
    }
    fn state_file(&self, _id: u32) -> Option<PathBuf> {
        None
    }
    fn read_country(&self, _nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> CountryStart {
        let mut c = CountryStart {
            capital: Some(6),
            stability: Some(0.45),
            war_support: Some(0.15),
            research_slots: Some(3),
            convoys: Some(40),
            recruited: vec!["BEL_paul_van_zeeland".into()],
            leader: Some("BEL_leopold_iii".into()),
            spirits: vec!["BEL_neutrality_idea".into()],
            research: vec!["infantry_weapons".into(), "tech_support".into()],
            flags: vec!["BEL_neutral".into()],
            variables: BTreeMap::from([("neutrality_points".into(), 5.0)]),
            ..Default::default()
        };
        c.politics.ruling = Some("democratic".into());
        c.politics.last_election = Some(Date(1932, 11, 27));
        c.politics.election_frequency = Some(48);
        c.politics.elections_allowed = Some(true);
        c.politics.popularity = BTreeMap::from([
            ("democratic".into(), 0.6),
            ("fascism".into(), 0.15),
            ("communism".into(), 0.05),
            ("neutrality".into(), 0.2),
        ]);
        c.diplomacy.opinions = BTreeMap::from([("HOL".into(), 10)]);
        if dlc.contains(DLC_A) {
            c.spirits.push("BEL_divided_nation".into());
            c.diplomacy.guarantees = vec!["LUX".into()];
        }
        if dlc.contains(DLC_B) {
            c.research.push("gw_artillery".into());
        }
        if at >= Date(1939, 1, 1) {
            c.stability = Some(0.3);
            c.politics.ruling = Some("neutrality".into());
            c.spirits.retain(|s| s != "BEL_divided_nation");
        }
        c
    }
    fn read_state(&self, _nodes: &[PdxNode], _at: Date, _dlc: &DlcSet) -> StateStart {
        StateStart::default()
    }
}

fn obj(id: &str, name: &str, props: &[(&str, &str)]) -> GameObject {
    GameObject {
        id: id.into(),
        name: name.into(),
        props: props
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

/// A few game objects, like the installed game gives them.
pub fn small_game() -> HashMap<String, Vec<GameObject>> {
    let mut g = HashMap::new();
    g.insert(
        "Country".into(),
        vec![
            obj("BEL", "Belgium", &[]),
            obj("HOL", "Netherlands", &[]),
            obj("LUX", "Luxembourg", &[]),
            obj("FRA", "France", &[]),
            obj("GER", "Germany", &[]),
            obj("ENG", "United Kingdom", &[]),
        ],
    );
    g.insert(
        "State".into(),
        vec![obj("6", "Brabant", &[]), obj("7", "Flanders", &[])],
    );
    g.insert(
        "Idea".into(),
        vec![
            obj("BEL_neutrality_idea", "Neutrality", &[]),
            obj("BEL_divided_nation", "Divided Nation", &[]),
            obj("limited_conscription", "Limited Conscription", &[]),
        ],
    );
    g.insert(
        "Technology".into(),
        vec![
            obj(
                "infantry_weapons",
                "Infantry Equipment I",
                &[("category", "infantry")],
            ),
            obj(
                "infantry_weapons1",
                "Infantry Equipment II",
                &[("category", "infantry")],
            ),
            obj(
                "tech_support",
                "Support Equipment",
                &[("category", "infantry")],
            ),
            obj("gw_artillery", "Artillery I", &[("category", "artillery")]),
            obj(
                "basic_machine_tools",
                "Basic Machine Tools",
                &[("category", "industry")],
            ),
        ],
    );
    g.insert(
        "ResearchCategory".into(),
        vec![
            obj("infantry", "Infantry", &[]),
            obj("artillery", "Artillery", &[]),
            obj("industry", "Industry", &[]),
        ],
    );
    g
}

/// Applies a text op the way the workspace does (AddDecl appends).
pub fn apply_text(text: &str, op: &EditOp) -> String {
    match op {
        EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } => {
            let mut s = text.to_owned();
            s.replace_range(*start as usize..*end as usize, t);
            s
        }
        EditOp::AddDecl { text: t, .. } => {
            if text.trim().is_empty() {
                format!("{t}\n")
            } else {
                format!("{}\n\n{t}\n", text.trim_end())
            }
        }
        other => panic!("unexpected op {other:?}"),
    }
}

pub struct FakeHost {
    pub texts: HashMap<PathBuf, String>,
    pub objects: HashMap<String, Vec<GameObject>>,
    /// `None`: no game install.
    pub start: Option<Arc<dyn StartData>>,
    pub ops: Vec<EditOp>,
    pub pack: Option<Hoi4Pack>,
    pub install: Option<PathBuf>,
    pub root: PathBuf,
    pub tmp: Option<tempfile::TempDir>,
    pub sprites: Option<SpriteCache>,
    pub picks: Vec<PickRequest>,
    pub decls: Vec<DeclInfo>,
}

impl FakeHost {
    pub fn new(text: &str) -> FakeHost {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = FakeHost {
            texts: HashMap::from([(PathBuf::from(FILE), text.to_owned())]),
            objects: small_game(),
            start: Some(Arc::new(FakeStart)),
            ops: Vec::new(),
            pack: Some(Hoi4Pack::bundled().unwrap()),
            install: None,
            root: tmp.path().to_owned(),
            tmp: Some(tmp),
            sprites: None,
            picks: Vec::new(),
            decls: Vec::new(),
        };
        h.refresh_decls();
        h
    }

    /// No game install: no start reader, no game objects.
    pub fn without_game(text: &str) -> FakeHost {
        FakeHost {
            start: None,
            objects: HashMap::new(),
            ..FakeHost::new(text)
        }
    }

    /// Sprites (flags) from the installed game, when found.
    pub fn with_install(mut self) -> FakeHost {
        if let Some(install) = game_install() {
            self.sprites = Some(SpriteCache::new(Some(install.clone()), self.root.clone()));
            self.install = Some(install);
        } else {
            self.sprites = Some(SpriteCache::new(None, self.root.clone()));
        }
        self
    }

    pub fn text(&self) -> &str {
        &self.texts[Path::new(FILE)]
    }

    /// The top-level declarations of the file, as the workspace lists them.
    fn refresh_decls(&mut self) {
        let text = self.text().to_owned();
        let (file, _) = march_syntax::parse(march_diagnostics::FileId(0), &text);
        self.decls = file
            .items
            .iter()
            .filter_map(|it| match &it.kind {
                march_syntax::ast::ItemKind::Declaration(d) => {
                    let name = match &d.name {
                        Some(march_syntax::ast::DeclName::Ident(i)) => i.text.clone(),
                        _ => return None,
                    };
                    Some(DeclInfo {
                        path: DeclPath {
                            file: PathBuf::from(FILE),
                            segments: vec![(d.keyword.text.clone(), name.clone())],
                        },
                        keyword: d.keyword.text.clone(),
                        name,
                        span: it.span,
                        generated_id: None,
                        read_only: false,
                    })
                }
                _ => None,
            })
            .collect();
    }
}

impl SetupHost for FakeHost {
    fn source(&self, file: &Path) -> Option<String> {
        self.texts.get(file).cloned()
    }
    fn apply(&mut self, op: EditOp) {
        let file = match &op {
            EditOp::ReplaceText { file, .. } | EditOp::AddDecl { file, .. } => file.clone(),
            _ => PathBuf::from(FILE),
        };
        let text = self.texts.get(&file).cloned().unwrap_or_default();
        self.texts.insert(file, apply_text(&text, &op));
        self.ops.push(op);
        self.refresh_decls();
    }
    fn start_data(&mut self) -> Option<Arc<dyn StartData>> {
        self.start.clone()
    }
    fn game_nodes(&mut self, _rel: &Path) -> Option<Arc<Vec<PdxNode>>> {
        self.start.as_ref().map(|_| Arc::new(Vec::new()))
    }
    fn game_objects(&self, kind: &str) -> Vec<GameObject> {
        self.objects.get(kind).cloned().unwrap_or_default()
    }
    fn decls(&self) -> Vec<DeclInfo> {
        self.decls.clone()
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
        let cache = self.sprites.as_mut()?;
        let tex = cache.texture(ctx, name);
        (!cache.is_missing(name)).then_some(tex)
    }
    fn request_pick(&mut self, req: PickRequest) {
        self.picks.push(req);
    }
}

/// The game install (`MARCH_GAME_DIR` or detected), if any.
pub fn game_install() -> Option<PathBuf> {
    std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| Hoi4Pack::bundled().ok()?.detect_install())
        .filter(|p| p.join("interface").is_dir())
}

/// A setup as a mod writes it, with the mod's own spirit and characters.
pub const MOD: &str = r#"setup BEL {
    stability = 65%
    politics {
        popularity { democratic = 58%; fascism = 17%; communism = 5%; neutrality = 20% }
    }
    leader = HubertPierlot
    recruit += [PaulHenriSpaak]
    spirits += [WarEconomy]
    research += [game.infantry_weapons1]
    research -= [game.tech_support]
    diplomacy {
        guarantee += [HOL]
        opinion { GER = -10 }
    }
    flags += [rework_active]
}

spirit WarEconomy {
    name = "War Economy"
    modifiers {
        stability = 5%
        war_support = 5%
    }
}

character HubertPierlot for BEL {
    name = "Hubert Pierlot"
    portrait = portrait_BEL_hubert_pierlot
}

character PaulHenriSpaak for BEL {
    name = "Paul-Henri Spaak"
}
"#;
