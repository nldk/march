//! The pack's drawing data for editors (contract 2 §6, visuals): the event
//! window template follows the 1.20 `interface/eventwindow.gui`, sprite
//! names follow the game's `GFX_` convention. Fixtures are hand-written.

use march_diagnostics::FileId;
use march_gamepack::GamePack;
use march_gamepack::visuals::Rect;
use march_hoi4::Hoi4Pack;
use march_syntax::ast::{ItemKind, SchemaEntryKind};
use std::fs;

fn inside(inner: &Rect, w: f32, h: f32) -> bool {
    inner.x >= 0.0 && inner.y >= 0.0 && inner.right() <= w && inner.bottom() <= h
}

/// Fields and children of the bundled construct `keyword`.
fn schema_names(keyword: &str) -> Vec<String> {
    let path = Hoi4Pack::bundled_root().join("lib/event.march");
    let text = fs::read_to_string(path).unwrap();
    let (file, diags) = march_syntax::parse(FileId(0), &text);
    assert!(diags.is_empty(), "{diags:?}");
    let mut out = Vec::new();
    for item in file.items {
        let ItemKind::Construct(c) = item.kind else {
            continue;
        };
        if c.keyword.text != keyword {
            continue;
        }
        for e in c.entries {
            match e.kind {
                SchemaEntryKind::Field { name, .. } => out.push(name.text),
                SchemaEntryKind::Child { keyword, .. } => out.push(keyword.text),
                _ => {}
            }
        }
    }
    out
}

#[test]
fn hoi4_event_template_is_sane() {
    let pack = Hoi4Pack::bundled().unwrap();
    let visuals = pack.visuals().expect("HOI4 has visuals");
    let t = visuals.event_window().expect("event window template");
    assert_eq!(t.construct, "event");
    assert_eq!(t.size, (581.0, 427.0));
    let (w, h) = t.size;
    for r in [&t.title, &t.desc, &t.picture, &t.options] {
        assert!(inside(r, w, h), "{r:?} outside the window");
    }
    // Title above the description above the picture and options.
    assert!(t.title.bottom() <= t.desc.y);
    assert!(t.desc.bottom() <= t.picture.y);
    assert!(t.desc.bottom() <= t.options.y);
    // Options sit right of the picture; four of them fit beside it.
    assert!(t.options.x >= t.picture.right());
    assert!(t.options.y + 3.0 * t.option_step + t.options.h <= h);
    assert!(t.option_step >= t.options.h);
    assert!(t.title_style.size > t.desc_style.size);
    for p in &t.frame {
        assert!(p.sprite.starts_with("GFX_"), "{}", p.sprite);
        assert!(inside(&p.rect, w + 1.0, h), "{p:?}");
    }
    // Every schema item the template names exists in the event construct.
    let fields = schema_names("event");
    let mut named = vec![
        &t.title_field,
        &t.desc_field,
        &t.picture_field,
        &t.option_child,
    ];
    named.extend(t.triggered_field.iter());
    named.extend(t.mtth_field.iter());
    named.extend(t.hidden_field.iter());
    for name in named {
        assert!(fields.contains(name), "`{name}` not in {fields:?}");
    }
}

#[test]
fn hoi4_focus_hints_match_the_preview_grid() {
    let pack = Hoi4Pack::bundled().unwrap();
    let f = pack.visuals().unwrap().focus_box().expect("focus hints");
    // march_preview draws 96 × 130 px per grid unit (contract 2 §6).
    assert_eq!(f.spacing, (96.0, 130.0));
    assert!(f.icon_size.0 <= f.item_size.0 && f.icon_size.1 <= f.item_size.1);
}

#[test]
fn hoi4_sprite_names_add_gfx_prefix() {
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    assert_eq!(
        v.sprite_name("event", "picture", "report_event_generic_read_write"),
        "GFX_report_event_generic_read_write"
    );
    assert_eq!(v.sprite_name("event", "picture", "GFX_x"), "GFX_x");
    assert_eq!(
        v.sprite_name("focus", "icon", "goal_generic"),
        "GFX_goal_generic"
    );
    assert_eq!(v.sprite_name("event", "title", "x"), "x");
}

#[test]
fn hoi4_country_flags_are_the_large_tga() {
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    assert_eq!(
        v.country_flag("BEL", None).as_deref(),
        Some("gfx/flags/BEL.tga")
    );
    // With an install: the flag of the starting ideology.
    let dir = tempfile::tempdir().unwrap();
    let flags = dir.path().join("gfx/flags");
    std::fs::create_dir_all(&flags).unwrap();
    std::fs::create_dir_all(dir.path().join("history/countries")).unwrap();
    for f in ["BEL_democratic.tga", "BEL_neutrality.tga"] {
        std::fs::write(flags.join(f), b"x").unwrap();
    }
    std::fs::write(
        dir.path().join("history/countries/BEL - Belgium.txt"),
        "capital = 6\nset_politics = {\n\truling_party = democratic\n}\n",
    )
    .unwrap();
    assert_eq!(
        v.country_flag("BEL", Some(dir.path())).as_deref(),
        Some("gfx/flags/BEL_democratic.tga")
    );
    assert_eq!(
        v.country_flag("HOL", Some(dir.path())).as_deref(),
        Some("gfx/flags/HOL.tga"),
        "nothing found: the plain name"
    );
}

#[test]
fn hoi4_picture_catalog_reads_gfx_files() {
    let tmp = tempfile::tempdir().unwrap();
    let interface = tmp.path().join("interface");
    fs::create_dir_all(&interface).unwrap();
    fs::write(
        interface.join("pics.gfx"),
        r#"spriteTypes = {
    spriteType = {
        name = "GFX_report_event_b"
        texturefile = "gfx/event_pictures/report_event_b.dds"
    }
    # a comment
    spriteType = {
        name = "GFX_news_event_a"
        texturefile = "gfx/event_pictures/news_event_a.dds"
    }
}
"#,
    )
    .unwrap();
    fs::write(
        interface.join("other.gfx"),
        "spriteTypes = { spriteType = { name = \"GFX_button\" texturefile = \"gfx/interface/button.dds\" } \
         spriteType = { name = \"GFX_report_event_b\" textureFile = \"gfx/event_pictures/report_event_b.dds\" } }",
    )
    .unwrap();
    fs::write(interface.join("broken.gfx"), "spriteTypes = { {{{").unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    assert_eq!(
        v.sprite_catalog("event", "picture", Some(tmp.path())),
        vec!["news_event_a".to_owned(), "report_event_b".to_owned()]
    );
    assert!(v.sprite_catalog("event", "picture", None).is_empty());
    assert!(
        v.sprite_catalog("event", "title", Some(tmp.path()))
            .is_empty()
    );
}

/// Against the real 1.20 install (`MARCH_GAME_DIR` or detected).
#[test]
#[ignore = "needs a game install"]
fn real_install_lists_event_pictures() {
    let pack = Hoi4Pack::bundled().unwrap();
    let install = std::env::var_os("MARCH_GAME_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| pack.detect_install())
        .expect("game install");
    let pics = pack
        .visuals()
        .unwrap()
        .sprite_catalog("event", "picture", Some(&install));
    assert!(pics.len() > 500, "{}", pics.len());
    assert!(pics.contains(&"report_event_generic_read_write".to_owned()));
}

/// Fields and children of a construct in `lib/<file>`.
fn construct_items(file: &str, keyword: &str) -> Vec<String> {
    let path = Hoi4Pack::bundled_root().join("lib").join(file);
    let text = fs::read_to_string(path).unwrap();
    let (parsed, diags) = march_syntax::parse(FileId(0), &text);
    assert!(diags.is_empty(), "{diags:?}");
    let mut out = Vec::new();
    for item in parsed.items {
        let ItemKind::Construct(c) = item.kind else {
            continue;
        };
        if c.keyword.text != keyword {
            continue;
        }
        for e in c.entries {
            match e.kind {
                SchemaEntryKind::Field { name, .. } => out.push(name.text),
                SchemaEntryKind::Child { keyword, .. } => out.push(keyword.text),
                _ => {}
            }
        }
    }
    out
}

#[test]
fn hoi4_decision_panel_follows_the_game_layout() {
    let pack = Hoi4Pack::bundled().unwrap();
    let t = pack
        .visuals()
        .unwrap()
        .decision_panel()
        .expect("decision panel template");
    // countrydecisionview.gui: 502 wide entries in 41 high slots.
    assert_eq!((t.width, t.entry_height), (502.0, 41.0));
    let (w, h) = (t.width, t.entry_height);
    for r in [&t.icon, &t.name, &t.cost, &t.select, &t.progress] {
        assert!(inside(r, w + 4.0, h), "{r:?} outside an entry");
    }
    // Name, then cost, then the select button, left to right.
    assert!(t.icon.right() <= t.name.x);
    assert!(t.cost.right() <= t.select.x);
    assert!(inside(&t.category_icon, w, t.header_height));
    assert!(t.category_icon.right() <= t.category_name.x);
    assert!(t.desc_picture.right() <= t.desc_text_beside_picture.x);
    for s in [
        &t.frame,
        &t.header_sprite,
        &t.desc_sprite,
        &t.entry_sprite,
        &t.cost_icon,
        &t.timer_icon,
        &t.select_icon,
        &t.progress_good,
        &t.progress_bad,
    ] {
        let s = s.as_deref().expect("HOI4 names its art");
        assert!(s.starts_with("GFX_"), "{s}");
    }
    let category = construct_items("decision.march", &t.category_construct);
    let decision = construct_items("decision.march", &t.decision_construct);
    assert!(category.contains(&t.decision_construct), "{category:?}");
    for f in [
        &t.name_field,
        &t.desc_field,
        &t.icon_field,
        &t.picture_field,
    ] {
        assert!(category.contains(f), "`{f}` not in {category:?}");
    }
    for f in [
        &t.name_field,
        &t.desc_field,
        &t.icon_field,
        &t.cost_field,
        &t.days_field,
        &t.mission_field,
        &t.good_field,
        &t.ai_field,
    ] {
        assert!(decision.contains(f), "`{f}` not in {decision:?}");
    }
    let lib = fs::read_to_string(Hoi4Pack::bundled_root().join("lib/decision.march")).unwrap();
    assert!(!t.mission_only.is_empty());
    for n in &t.mission_only {
        assert!(
            lib.contains(&format!("clause {n}:")) || lib.contains(&format!("block {n}:")),
            "`{n}` is no clause or block of decisions"
        );
    }
    let extend = t.extend_construct.as_deref().expect("extendCategory");
    assert!(lib.contains(&format!("construct {extend} ")));
    let target = t.target_field.as_ref().expect("targeted decisions");
    assert!(decision.contains(target), "`{target}` not in {decision:?}");
}

#[test]
fn hoi4_decision_sprites_follow_the_game_naming() {
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    assert_eq!(
        v.sprite_name("decision", "icon", "generic_political_discourse"),
        "GFX_decision_generic_political_discourse"
    );
    assert_eq!(
        v.sprite_name("decisionCategory", "icon", "generic_political_actions"),
        "GFX_decision_category_generic_political_actions"
    );
    assert_eq!(
        v.sprite_name("decisionCategory", "picture", "gateway_to_europe"),
        "GFX_decision_cat_picture_gateway_to_europe"
    );
    assert_eq!(v.sprite_name("decision", "icon", "GFX_mine"), "GFX_mine");
    assert_eq!(v.sprite_name("decisionCategory", "picture", ""), "");
}

/// A hand-written stand-in for the game's decision files.
fn decision_install() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for dir in [
        "interface",
        "common/decisions",
        "localisation/english/replace",
        "common/decisions/categories",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("interface/decisions.gfx"),
        "spriteTypes = {\n\
         spriteType = { name = \"GFX_decision_category_generic\" texturefile = \"gfx/interface/decisions/a.dds\" }\n\
         spriteType = { name = \"GFX_decision_cat_picture_harbour\" texturefile = \"gfx/interface/decisions/b.dds\" }\n\
         spriteType = { name = \"GFX_decision_generic_decision\" texturefile = \"gfx/interface/decisions/c.dds\" }\n\
         spriteType = { name = \"GFX_decision_generic_army_support\" texturefile = \"gfx/interface/decisions/d.dds\" }\n\
         spriteType = { name = \"GFX_decision_AI_item_bg\" texturefile = \"gfx/interface/decisionview/f.dds\" }\n\
         spriteType = { name = \"GFX_goal_x\" texturefile = \"gfx/interface/decisions/e.dds\" }\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("common/decisions/political.txt"),
        "political_actions = {\n\
         \tboost_party_popularity = {\n\t\ticon = generic_political_discourse\n\t\tcost = 75\n\t\tdays_remove = 35\n\t\tavailable = { has_war = no }\n\t}\n\
         \tlobby = {\n\t\ticon = { key = generic_army_support trigger = { always = yes } }\n\t\tcost = @cost\n\t}\n\
         }\n\
         economy_decisions = {\n\tbuild_it = { cost = 10 }\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("common/decisions/missions.txt"),
        "political_actions = {\n\tthe_crisis = {\n\t\tdays_mission_timeout = 60\n\t\tactivation = { always = yes }\n\t}\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("localisation/english/decisions_l_english.yml"),
        "\u{feff}l_english:\n boost_party_popularity:0 \"Boost Party Popularity\"\n lobby: \"Lobby\"\n other_key:0 \"x\"\n",
    )
    .unwrap();
    fs::write(
        root.join("localisation/english/replace/fix_l_english.yml"),
        "l_english:\n lobby:0 \"Lobby the §YGenerals§!\"\n",
    )
    .unwrap();
    tmp
}

#[test]
fn hoi4_decision_catalogs_strip_their_prefix() {
    let tmp = decision_install();
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    let at = Some(tmp.path());
    assert_eq!(
        v.sprite_catalog("decision", "icon", at),
        ["generic_army_support", "generic_decision"]
    );
    assert_eq!(
        v.sprite_catalog("decisionCategory", "icon", at),
        ["generic"]
    );
    assert_eq!(
        v.sprite_catalog("decisionCategory", "picture", at),
        ["harbour"]
    );
    assert!(v.sprite_catalog("decision", "icon", None).is_empty());
}

#[test]
fn hoi4_game_category_header() {
    let tmp = decision_install();
    fs::write(
        tmp.path().join("common/decisions/categories/00_cats.txt"),
        "political_actions = {\n\ticon = generic_political_actions\n\tpicture = GFX_decision_cat_picture_x\n}\n\
         economy_decisions = { }\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("localisation/english/cats_l_english.yml"),
        "l_english:\n political_actions:0 \"Political Actions\"\n political_actions_desc:0 \"Do politics.\"\n",
    )
    .unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    let c = v
        .game_category("political_actions", Some(tmp.path()))
        .unwrap();
    assert_eq!(c.name, "Political Actions");
    assert_eq!(c.desc, "Do politics.");
    assert_eq!(c.icon, "GFX_decision_category_generic_political_actions");
    assert_eq!(c.picture.as_deref(), Some("GFX_decision_cat_picture_x"));
    let e = v
        .game_category("economy_decisions", Some(tmp.path()))
        .unwrap();
    assert_eq!(
        (e.name.as_str(), e.icon.as_str(), e.picture),
        ("economy_decisions", "GFX_decision_category_generic", None)
    );
    assert!(v.game_category("nope", Some(tmp.path())).is_none());
    assert!(v.game_category("political_actions", None).is_none());
}

#[test]
fn hoi4_game_decisions_of_a_category() {
    let tmp = decision_install();
    let pack = Hoi4Pack::bundled().unwrap();
    let v = pack.visuals().unwrap();
    let list = v.game_decisions("political_actions", Some(tmp.path()));
    let ids: Vec<&str> = list.iter().map(|d| d.id.as_str()).collect();
    // Files in name order, decisions in file order.
    assert_eq!(ids, ["the_crisis", "boost_party_popularity", "lobby"]);
    let boost = &list[1];
    assert_eq!(boost.name, "Boost Party Popularity");
    assert_eq!(boost.icon, "GFX_decision_generic_political_discourse");
    assert_eq!((boost.cost, boost.days, boost.mission_days), (75, 35, 0));
    assert!(boost.conditional);
    assert_eq!(boost.file, "common/decisions/political.txt");
    let lobby = &list[2];
    assert_eq!(lobby.name, "Lobby the Generals");
    assert_eq!(lobby.icon, "GFX_decision_generic_army_support");
    assert_eq!(lobby.cost, 0);
    assert!(!lobby.conditional);
    let crisis = &list[0];
    assert_eq!(crisis.name, "the_crisis");
    assert_eq!(crisis.icon, "GFX_decision_generic_decision");
    assert_eq!(crisis.mission_days, 60);
    assert!(v.game_decisions("no_such", Some(tmp.path())).is_empty());
    assert!(v.game_decisions("political_actions", None).is_empty());
}

/// Against the real 1.20 install (`MARCH_GAME_DIR` or detected).
#[test]
#[ignore = "needs a game install"]
fn real_install_lists_political_actions() {
    let pack = Hoi4Pack::bundled().unwrap();
    let install = std::env::var_os("MARCH_GAME_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| pack.detect_install())
        .expect("game install");
    let v = pack.visuals().unwrap();
    let list = v.game_decisions("political_actions", Some(&install));
    assert!(list.len() > 10, "{}", list.len());
    assert!(list.iter().all(|d| d.icon.starts_with("GFX_")), "{list:?}");
    let icons = v.sprite_catalog("decision", "icon", Some(&install));
    assert!(icons.contains(&"generic_political_discourse".to_owned()));
    assert!(!icons.iter().any(|i| i.starts_with("category_")));
    let pictures = v.sprite_catalog("decisionCategory", "picture", Some(&install));
    assert!(pictures.len() > 50, "{}", pictures.len());
}
