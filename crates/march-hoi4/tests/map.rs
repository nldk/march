//! The HOI4 map source (`GamePack::map_source`). Fixtures are tiny
//! hand-written files; the real-install test is ignored.

use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_map::{AdjacencyKind, CacheStatus, Map, ProvinceKind, RgbImage, write_bmp};
use std::path::{Path, PathBuf};
use std::time::Instant;

mod common;

fn color(c: char) -> [u8; 3] {
    let n = c as u8;
    [n, 255 - n, n / 2]
}

/// ```text
/// AABBS    1 A, 2 B, 3 C, 4 D land; 5 S sea
/// CCDDS
/// ```
fn fake_install(name: &str) -> PathBuf {
    let dir = common::temp_dir(name);
    let rows = ["AABBS", "CCDDS"];
    let image = RgbImage {
        width: 5,
        height: 2,
        pixels: rows.iter().flat_map(|r| r.chars().map(color)).collect(),
    };
    std::fs::create_dir_all(dir.join("map")).unwrap();
    std::fs::write(dir.join("map/provinces.bmp"), write_bmp(&image)).unwrap();
    let def = |id: u32, c: char, rest: &str| {
        let [r, g, b] = color(c);
        format!("{id};{r};{g};{b};{rest}\n")
    };
    let definitions = String::from("0;0;0;0;land;false;unknown;0\n")
        + &def(1, 'A', "land;false;plains;1")
        + &def(2, 'B', "land;true;forest;1")
        + &def(3, 'C', "land;false;hills;2")
        + &def(4, 'D', "land;true;urban;2")
        + &def(5, 'S', "sea;true;ocean;0");
    common::write_tree(
        &dir,
        &[
            ("launcher-settings.json", r#"{ "rawVersion": "9.9.9" }"#),
            (
                "map/default.map",
                "definitions = \"definition.csv\"\nprovinces = \"provinces.bmp\"\n\
                 adjacencies = \"adjacencies.csv\"\ncontinent = \"continent.txt\"\n",
            ),
            ("map/definition.csv", &definitions),
            (
                "map/adjacencies.csv",
                "From;To;Type;Through;start_x;start_y;stop_x;stop_y;adjacency_rule_name;Comment\n\
                 1;4;sea;5;-1;-1;-1;-1;;Strait\n\
                 1;3;impassable;-1;-1;-1;-1;-1;;Wall\n\
                 -1;-1;;-1;-1;-1;-1;-1;-1;\n\
                 2;3;sea;5;-1;-1;-1;-1;;after the end marker\n",
            ),
            ("map/continent.txt", "continents = {\n\teurope\n\tasia\n}\n"),
            ("map/supply_nodes.txt", "1 1 \n1 4 \n"),
            ("map/railways.txt", "2 3 1 2 4 \n1 2 3 4\nbad line\n"),
            (
                "map/strategicregions/1-North.txt",
                "strategic_region={\n\tid=1\n\tname=\"STRATEGICREGION_1\"\n\tprovinces={\n\t\t1 2 5\n\t}\n}\n",
            ),
            (
                "history/states/1-Alpha.txt",
                "state={
	id=1
	name=\"STATE_1\"
	manpower = 1000
	state_category = town
	history={
		owner = AAA
		victory_points = { 1 5 }
		buildings = {
			infrastructure = 2
			arms_factory = 1
			2 = { naval_base = 3 }
		}
		add_core_of = AAA
		add_claim_by = BBB
		1936.1.1 = { add_core_of = BBB }
		1939.1.1 = { owner = BBB controller = BBB }
	}
	provinces={ 2 1 }
	impassable = yes
	resources={
		oil=12
		steel=4.500
	}
}
",
            ),
            (
                "history/states/2-Beta.txt",
                "state={ id=2 name=\"STATE_2\" manpower = 50 state_category = city
	history={ owner = BBB controller = AAA victory_points = { 3 1.5 } victory_points = { 4 2 } }
	provinces={ 3 4 } }
",
            ),
            (
                "common/country_tags/00_countries.txt",
                "AAA = \"countries/Alpha.txt\"\nBBB\t= \"countries/Beta.txt\"\n",
            ),
            (
                "common/country_tags/zz_dynamic_countries.txt",
                "dynamic_tags = yes\nD01 = \"countries/D01.txt\"\n",
            ),
            (
                "common/countries/Alpha.txt",
                "graphical_culture = x\ncolor = rgb { 10 20 30 }\n",
            ),
            ("common/countries/Beta.txt", "color = { 40 50 60 }\n"),
            (
                "common/countries/colors.txt",
                "BBB = {\n\tcolor = HSV { 0 1 1 }\n\tcolor_ui = rgb { 1 2 3 }\n}\n",
            ),
            (
                "localisation/english/fake_l_english.yml",
                "l_english:\n AAA:0 \"Alphaland\"\n BBB_DEF:0 \"Betaland\"\n STATE_1:0 \"Alpha State\"\n STRATEGICREGION_1:0 \"North Sea\"\n",
            ),
        ],
    );
    dir
}

fn load(install: &Path, cache: &Path) -> (Map, CacheStatus) {
    let pack = Hoi4Pack::bundled().unwrap();
    let source = pack.map_source().expect("HOI4 has a map");
    march_map::load_cached(source, install, cache).unwrap()
}

#[test]
fn provinces_adjacencies_and_continents() {
    let install = fake_install("map-provinces");
    let (map, _) = load(&install, &common::temp_dir("map-provinces-cache"));
    assert!(map.warnings().is_empty(), "{:?}", map.warnings());
    assert!(map.wraps_x());
    assert_eq!(map.province_at(0, 0), Some(1));
    assert_eq!(map.province_at(4, 1), Some(5));
    let a = map.province(1).unwrap();
    assert_eq!(a.kind(), ProvinceKind::Land);
    assert_eq!(a.def.terrain, "plains");
    assert_eq!(a.def.continent, 1);
    assert!(!a.coastal);
    assert!(map.province(2).unwrap().coastal);
    assert_eq!(map.province(5).unwrap().kind(), ProvinceKind::Sea);
    assert_eq!(map.continents(), ["europe", "asia"]);
    let strait = map.adjacency(4, 1).unwrap();
    assert_eq!(strait.kind, AdjacencyKind::Crossing);
    assert_eq!(strait.through, Some(5));
    assert!(map.province(1).unwrap().neighbours.contains(&4));
    assert_eq!(map.adjacency(1, 3).unwrap().kind, AdjacencyKind::Impassable);
    assert!(map.adjacency(2, 3).is_none(), "after the -1 end line");
    // The map wraps: province 1 (left edge) touches 5 (right edge).
    assert!(map.province(1).unwrap().neighbours.contains(&5));
}

#[test]
fn states_at_the_start_date() {
    let install = fake_install("map-states");
    let (map, _) = load(&install, &common::temp_dir("map-states-cache"));
    let s = map.state(1).unwrap();
    assert_eq!(s.key, "STATE_1");
    assert_eq!(s.name, "Alpha State");
    assert_eq!(s.provinces, vec![1, 2]);
    assert_eq!(s.owner.as_deref(), Some("AAA"), "1939 history not applied");
    assert_eq!(s.controller, None);
    assert_eq!(s.cores, vec!["AAA", "BBB"], "1936.1.1 history applied");
    assert_eq!(s.claims, vec!["BBB"]);
    assert_eq!(s.manpower, 1000);
    assert_eq!(s.category.as_deref(), Some("town"));
    assert_eq!(s.buildings.get("infrastructure"), Some(&2));
    assert_eq!(s.buildings.get("arms_factory"), Some(&1));
    assert_eq!(s.province_buildings[&2].get("naval_base"), Some(&3));
    assert_eq!(s.victory_points, vec![(1, 5.0)]);
    assert!(s.impassable);

    let t = map.state(2).unwrap();
    assert_eq!(t.name, "STATE_2", "no localisation: the key");
    assert_eq!(t.owner.as_deref(), Some("BBB"));
    assert_eq!(t.controller.as_deref(), Some("AAA"));
    assert_eq!(t.victory_points, vec![(3, 1.5), (4, 2.0)]);
    assert_eq!(map.owner_at(2, 1), Some("BBB"));
    assert_eq!(map.controller_of(3), Some("AAA"));
}

#[test]
fn reads_resources_supply_nodes_railways() {
    let install = fake_install("map-supply");
    let (map, _) = load(&install, &common::temp_dir("map-supply-cache"));
    let alpha = map.state(1).unwrap();
    assert_eq!(alpha.resources["oil"], 12.0);
    assert_eq!(alpha.resources["steel"], 4.5);
    assert_eq!(map.supply_nodes(), &[1, 4]);
    assert_eq!(map.railways().len(), 2);
    assert_eq!(map.railways()[0].level, 2);
    assert_eq!(map.railways()[0].provinces, vec![1, 2, 4]);
    assert_eq!(map.railways()[1].provinces, vec![3, 4]);
}

#[test]
fn look_paths_exist() {
    let install = fake_install("map-look");
    std::fs::write(install.join("map/rivers.bmp"), b"BM").unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let look = pack.map_source().unwrap().look(&install);
    assert_eq!(look.rivers, Some(install.join("map/rivers.bmp")));
    assert_eq!(look.heightmap, None, "missing files are left out");
    assert!(look.sea_level.is_some());
    if let Some(game) = pack.detect_install() {
        let look = pack.map_source().unwrap().look(&game);
        assert!(look.colormap.is_some() && look.water_colormap.is_some());
        assert!(look.heightmap.is_some() && look.rivers.is_some());
    }
}

#[test]
fn flag_prefers_the_ruling_party() {
    let install = fake_install("map-flags");
    for (rel, text) in [
        (
            "history/countries/AAA - Alphaland.txt",
            "capital = 1\nset_politics = { ruling_party = fascism last_election = \"1932.1.1\" }\n",
        ),
        (
            "history/countries/BBB - Betaland.txt",
            "capital = 2\n1939.1.1 = { set_politics = { ruling_party = communism } }\n",
        ),
        (
            "history/countries/DDD - Deltaland.txt",
            "IF = { limit = { has_dlc = \"X\" } set_politics = { ruling_party = democratic } }\n",
        ),
        ("gfx/flags/medium/DDD_democratic.tga", "x"),
        ("gfx/flags/AAA.tga", "x"),
        ("gfx/flags/AAA_fascism.tga", "x"),
        ("gfx/flags/medium/AAA_fascism.tga", "x"),
        ("gfx/flags/medium/AAA.tga", "x"),
        ("gfx/flags/BBB.tga", "x"),
        ("gfx/flags/BBB_communism.tga", "x"),
    ] {
        let p = install.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    let pack = Hoi4Pack::bundled().unwrap();
    let source = pack.map_source().unwrap();
    let flags = install.join("gfx/flags");
    assert_eq!(
        source.flag(&install, "AAA"),
        vec![
            flags.join("medium/AAA_fascism.tga"),
            flags.join("medium/AAA.tga"),
            flags.join("AAA_fascism.tga"),
            flags.join("AAA.tga"),
        ]
    );
    // No ruling party at the start (only a later one): the plain flag,
    // never another ideology's.
    assert_eq!(source.flag(&install, "BBB"), vec![flags.join("BBB.tga")]);
    // Set inside a DLC branch.
    assert_eq!(
        source.flag(&install, "DDD"),
        vec![flags.join("medium/DDD_democratic.tga")]
    );
    assert!(source.flag(&install, "CCC").is_empty());
}

#[test]
fn country_capitals_from_history() {
    let install = fake_install("map-capitals");
    let dir = install.join("history/countries");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("AAA - Alphaland.txt"),
        "capital = 2\nset_politics = { ruling_party = fascism }\n1939.1.1 = { capital = 1 }\n",
    )
    .unwrap();
    let (map, _) = load(&install, &common::temp_dir("map-capitals-cache"));
    assert_eq!(map.country("AAA").unwrap().capital, Some(2), "the start's");
    assert_eq!(map.country("BBB").unwrap().capital, None, "no history file");
}

#[test]
fn countries_and_regions() {
    let install = fake_install("map-countries");
    let (map, _) = load(&install, &common::temp_dir("map-countries-cache"));
    let a = map.country("AAA").unwrap();
    assert_eq!((a.name.as_str(), a.color), ("Alphaland", [10, 20, 30]));
    let b = map.country("BBB").unwrap();
    assert_eq!(b.name, "Betaland", "the _DEF name when the tag has none");
    assert_eq!(b.color, [255, 0, 0], "colors.txt wins; HSV converted");
    assert!(map.country("D01").is_none(), "dynamic tags are skipped");
    let region = map.region_of(5).unwrap();
    assert_eq!((region.id, region.name.as_str()), (1, "North Sea"));
    assert_eq!(region.provinces, vec![1, 2, 5]);
}

#[test]
fn cached_under_the_game_version() {
    let install = fake_install("map-cache");
    let cache = common::temp_dir("map-cache-cache");
    let (first, status) = load(&install, &cache);
    assert_eq!(status, CacheStatus::Built);
    assert!(cache.join("9.9.9/map.bin").is_file());
    let (second, status) = load(&install, &cache);
    assert_eq!(status, CacheStatus::Hit);
    assert_eq!(first, second);
    // Editing a state file rebuilds.
    let path = install.join("history/states/2-Beta.txt");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("owner = BBB", "owner = AAA ")).unwrap();
    let (third, status) = load(&install, &cache);
    assert_eq!(status, CacheStatus::Built);
    assert_eq!(third.owner_of(3), Some("AAA"));
}

#[test]
fn bad_lines_become_warnings() {
    let install = fake_install("map-bad");
    let path = install.join("map/definition.csv");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("6;1;2\nnot a line\n");
    std::fs::write(&path, text).unwrap();
    let (map, _) = load(&install, &common::temp_dir("map-bad-cache"));
    assert_eq!(map.provinces().len(), 5);
    assert_eq!(map.warnings().len(), 2, "{:?}", map.warnings());
}

#[test]
fn missing_bitmap_is_an_error() {
    let install = fake_install("map-missing");
    std::fs::remove_file(install.join("map/provinces.bmp")).unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let source = pack.map_source().unwrap();
    assert!(march_map::load(source, &install).is_err());
}

/// Cold and warm load of the installed game's map. Run with
/// `cargo test --release -p march-hoi4 --test map -- --ignored --nocapture`.
#[test]
#[ignore = "needs the game installed"]
fn real_install_timings() {
    let pack = Hoi4Pack::bundled().unwrap();
    let install = std::env::var_os("MARCH_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| pack.detect_install())
        .expect("game install");
    let source = pack.map_source().unwrap();
    let cache = common::temp_dir("map-real-cache");

    let start = Instant::now();
    let (cold, status) = march_map::load_cached(source, &install, &cache).unwrap();
    let cold_time = start.elapsed();
    assert_eq!(status, CacheStatus::Built);

    let start = Instant::now();
    let (warm, status) = march_map::load_cached(source, &install, &cache).unwrap();
    let warm_time = start.elapsed();
    assert_eq!(status, CacheStatus::Hit);
    assert_eq!(cold, warm);

    let start = Instant::now();
    let borders = warm.borders();
    let borders_time = start.elapsed();

    let cache_size = std::fs::metadata(march_map::cache_path(source, &install, &cache))
        .unwrap()
        .len();
    eprintln!(
        "map {}x{}: {} provinces, {} states, {} countries, {} regions, {} border segments, {} warnings",
        warm.width(),
        warm.height(),
        warm.provinces().len(),
        warm.states().count(),
        warm.countries().count(),
        warm.regions().len(),
        borders.len(),
        warm.warnings().len()
    );
    for w in warm.warnings().iter().take(10) {
        eprintln!("  warning: {w}");
    }
    eprintln!(
        "cold {cold_time:?}, warm {warm_time:?}, borders {borders_time:?}, cache file {:.1} MB",
        cache_size as f64 / 1e6
    );
    assert!(warm.provinces().len() > 10_000);
    assert!(warm.states().count() > 1_000);
    assert!(warm.countries().count() > 100);
    // Every land province with a state has an owner with a colour.
    let palette = warm.palette(march_map::ColorMode::Political);
    assert_eq!(palette.len(), warm.id_bound());
}
