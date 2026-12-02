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
