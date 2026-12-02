//! Screenshots of the decision editor in both themes, rendered offscreen
//! with wgpu, written to `target/studio-screens/` for review. With a game
//! install the panel uses the game's art (read at run time, never stored);
//! without one, the drawn fallback. Skipped when no GPU adapter is
//! available.

mod common;

use common::{FILE, FakeHost, category_path, fake_install, game_install, setup};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::DeclPath;
use march_studio_decision::DecisionView;
use march_studio_ui::ThemeKind;
use std::path::PathBuf;

/// The showcase category plus a mission and a picture.
const SRC: &str = r#"decisionCategory Preparations for BEL {
    name = "Belgian Preparations"
    desc = "Steps the government can take before the storm. Each one costs political power; some need a war to be near."
    icon = generic_political_actions
    picture = gateway_to_europe

    decision MobiliseReserves {
        name = "Mobilise the Reserves"
        icon = generic_army_support
        cost = 50
        fireOnlyOnce = true
        available (warSupport > 30%)
        complete { stability -= 5% }
    }

    decision ShipTheGold {
        name = "Ship the Gold Abroad"
        icon = generic_operation
        cost = 25
        days = 30 days
        fireOnlyOnce = true
        remove { politicalPower += 50 }
    }

    decision AppeaseTheRexists {
        name = "Appease the Rexists"
        icon = generic_political_discourse
        cost = 75
        reEnableAfter = 90 days
        aiWeight = 0
        visible (stability < 60%)
        complete { stability += 5% }
    }

    decision GovernmentCrisis {
        name = "Government Crisis"
        icon = generic_civil_support
        missionDays = 60 days
        isGood = false
        activation (stability < 20%)
        available (stability > 40%)
        timeout { stability -= 10% }
    }
}
"#;

const GAME_SRC: &str = include_str!("../../../examples/valid/decisions_game_category.march");
const TARGETED_SRC: &str = include_str!("../../../examples/valid/decisions_targeted.march");

struct State {
    view: DecisionView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Default)]
struct Shot<'a> {
    art: bool,
    size: Option<egui::Vec2>,
    /// Accessible labels to click before the shot.
    clicks: &'a [&'a str],
    /// Decisions added to the game's Political Actions (the game's own
    /// listed read-only).
    vanilla: bool,
    /// Targeted decisions.
    targeted: bool,
    /// Hover this label at the end.
    hover: Option<&'a str>,
    /// Targeted decisions written as this source (category `PublicWorks`).
    places: Option<&'a str>,
    /// Share the small stand-in map (names on place chips).
    map: bool,
    /// Scroll this label into view before the shot.
    scroll_to: Option<&'a str>,
}

fn shoot(kind: ThemeKind, name: &str, shot: Shot) {
    let (src, decl) = if shot.vanilla {
        (
            GAME_SRC,
            DeclPath {
                file: FILE.into(),
                segments: vec![("extendCategory".into(), "political_actions".into())],
            },
        )
    } else if let Some(src) = shot.places {
        (src, category_path("PublicWorks"))
    } else if shot.targeted {
        (TARGETED_SRC, category_path("PublicWorks"))
    } else {
        (SRC, category_path("Preparations"))
    };
    let mut host = FakeHost::checked(src);
    if shot.map {
        host = host.with_map();
    }
    // Without the game, a stand-in lists "the game's" decisions.
    let tmp = fake_install("political_actions");
    host.install = Some(tmp.path().to_owned());
    if shot.art
        && let Some(install) = game_install()
    {
        host = host.with_art(&install);
    }
    let state = State {
        view: DecisionView::new(decl),
        host,
    };
    let size = shot.size.unwrap_or(egui::vec2(1440.0, 900.0));
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(size)
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| setup(ctx, kind))
            .allow_missing_glyphs()
            .wgpu()
            .build_ui_state(
                |ui, s: &mut State| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
                    march_studio_ui::shared::set_map(ui.ctx(), s.host.map.clone());
                    s.view.ui_with(ui, &mut s.host);
                },
                state,
            )
    }));
    let Ok(mut h) = build else {
        eprintln!("no GPU adapter: screenshot {name} skipped");
        return;
    };
    h.run_steps(6);
    for label in shot.clicks {
        h.get_all_by_label(label).next().unwrap().click();
        h.run_steps(6);
    }
    if let Some(label) = shot.scroll_to {
        h.get_all_by_label(label).next().unwrap().scroll_to_me();
        h.run_steps(6);
    }
    if let Some(label) = shot.hover {
        h.get_all_by_label(label).next().unwrap().hover();
        h.run_steps(30);
    }
    match h.render() {
        Ok(img) => {
            let path = out_dir().join(format!("{name}.png"));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        }
        Err(e) => eprintln!("render failed, {name} skipped: {e}"),
    }
}

#[test]
fn decision_editor_screens() {
    for (kind, theme) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(
            kind,
            &format!("decision_editor_{theme}"),
            Shot {
                art: true,
                ..Default::default()
            },
        );
        shoot(
            kind,
            &format!("decision_editor_{theme}_no_game"),
            Shot::default(),
        );
        shoot(
            kind,
            &format!("decision_selected_{theme}"),
            Shot {
                art: true,
                clicks: &["Mobilise the Reserves"],
                hover: Some("Mobilise the Reserves"),
                ..Default::default()
            },
        );
        shoot(
            kind,
            &format!("decision_mission_{theme}"),
            Shot {
                art: true,
                clicks: &["Government Crisis"],
                ..Default::default()
            },
        );
        shoot(
            kind,
            &format!("decision_vanilla_{theme}"),
            Shot {
                art: true,
                vanilla: true,
                clicks: &["Mobilise the Unions"],
                ..Default::default()
            },
        );
    }
    for (kind, theme) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(
            kind,
            &format!("decision_targeted_{theme}"),
            Shot {
                art: true,
                targeted: true,
                clicks: &["Flood Defences"],
                ..Default::default()
            },
        );
    }
    // Lists of places as named chips: states (names from the map),
    // countries (flags from the game when installed), the hover card, a
    // narrow window, and the raw values without names.
    let states = TARGETED_SRC.replace(
        "[State(6), State(7)]",
        "[State(6) /* Flanders */, State(7), State(8), State(9), State(10), State(4242)]",
    );
    let countries = TARGETED_SRC.replace(
        "        targetArray = allies\n",
        "        targetCountries = [BEL, HOL, LUX, ENG, FRA]\n",
    );
    for (kind, theme) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(
            kind,
            &format!("decision_place_chips_{theme}"),
            Shot {
                art: true,
                map: true,
                places: Some(&states),
                clicks: &["Flood Defences"],
                scroll_to: Some("Pick target states on the map"),
                hover: Some("Wallonia"),
                ..Default::default()
            },
        );
        shoot(
            kind,
            &format!("decision_country_chips_{theme}"),
            Shot {
                art: true,
                map: true,
                places: Some(&countries),
                clicks: &["Support an Ally"],
                scroll_to: Some("Pick target countries on the map"),
                hover: Some("Remove Netherlands"),
                ..Default::default()
            },
        );
    }
    shoot(
        ThemeKind::Wartime,
        "decision_place_chips_wartime_narrow",
        Shot {
            art: true,
            map: true,
            places: Some(&states),
            size: Some(egui::vec2(700.0, 640.0)),
            clicks: &["Flood Defences"],
            scroll_to: Some("Pick target states on the map"),
            ..Default::default()
        },
    );
    shoot(
        ThemeKind::Slate,
        "decision_place_chips_slate_no_names",
        Shot {
            places: Some(&states),
            clicks: &["Flood Defences"],
            scroll_to: Some("Pick target states on the map"),
            ..Default::default()
        },
    );
    shoot(
        ThemeKind::Wartime,
        "decision_editor_wartime_narrow",
        Shot {
            art: true,
            size: Some(egui::vec2(960.0, 640.0)),
            ..Default::default()
        },
    );
    shoot(
        ThemeKind::Wartime,
        "decision_icon_picker_wartime",
        Shot {
            art: true,
            clicks: &["Change the icon of “Ship the Gold Abroad”"],
            ..Default::default()
        },
    );
}
