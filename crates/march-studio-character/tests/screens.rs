//! Screenshots of the character editor in both themes, rendered offscreen
//! with wgpu, written to `target/studio-screens/character-*.png` for
//! review. With a game install the portraits and trait names come from the
//! game (read at run time, never stored); a third set shows the editor
//! without one. Skipped when no GPU adapter is available.

mod common;

use common::{FakeHost, character_path, game_install, png};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_character::CharacterView;
use march_studio_ui::{Theme, ThemeKind, icons as icon};
use std::path::PathBuf;

/// Characters as a mod would write them, with the game's own portraits.
const CAST: &str = r#"character HubertPierlot for BEL {
    name = "Hubert Pierlot"
    portrait = portrait_BEL_hubert_pierlot
    recruitAtStart = true
    promoteAtStart = true
    countryLeader {
        ideology = conservatism
        traits = [BEL_determined_prime_minister]
    }
    advisor {
        slot = politicalAdvisor
        cost = 100
        traits = [captain_of_industry]
        available (stability > 30%)
    }
}

character MauriceGamelin for FRA {
    name = "Maurice Gamelin"
    portrait = portrait_FRA_maurice_gamelin
    recruitAtStart = true
    fieldMarshal {
        skill = 2
        defense = 3
        planning = 2
        traits = [old_guard, inflexible_strategist, career_officer, defensive_doctrine]
    }
}

character BruceFraser for ENG {
    name = "Bruce Fraser"
    portrait = portrait_ENG_bruce_fraser
    navyLeader {
        skill = 4
        attack = 3
        defense = 2
        traits = [blockade_runner]
    }
}

character NewRecruit {
    name = "New Recruit"
}

event Reshuffle for Country BEL {
    title = "A Reshuffle"
    option "Bring in Pierlot" {
        recruitCharacter(HubertPierlot)
    }
}
"#;

struct State {
    view: CharacterView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `click`: accessible labels to click before the shot.
fn shoot(theme: ThemeKind, with_game: bool, who: &str, name: &str, click: &[&str]) {
    let mut host = FakeHost::checked(CAST);
    if with_game {
        host = host.with_install();
    } else {
        host.game = None;
        host.sprites = Some(march_studio_ui::SpriteCache::new(None, host.root.clone()));
    }
    // One of the mod's own portraits, for the picker.
    let dir = host.root.join("icons/portraits");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("my_general.png"), png(156, 210)).unwrap();
    let state = State {
        view: CharacterView::new(character_path(who)),
        host,
    };
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(egui::vec2(1440.0, 900.0))
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| {
                march_studio_ui::install_fonts(ctx);
                Theme::get(theme).apply(ctx);
            })
            .allow_missing_glyphs()
            .wgpu()
            .build_ui_state(
                |ui, s: &mut State| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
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
    for label in click {
        h.get_by_label(label).click();
        h.run_steps(6);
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
fn screenshots_both_themes() {
    if game_install().is_none() {
        eprintln!("no game install: shots use the fallback look");
    }
    let add_trait = format!("{}  Add trait", icon::PLUS);
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(
            theme,
            true,
            "HubertPierlot",
            &format!("character-leader-{tag}"),
            &[],
        );
        shoot(
            theme,
            true,
            "MauriceGamelin",
            &format!("character-general-{tag}"),
            &[],
        );
        shoot(
            theme,
            true,
            "BruceFraser",
            &format!("character-admiral-{tag}"),
            &[],
        );
        shoot(
            theme,
            true,
            "HubertPierlot",
            &format!("character-portrait-picker-{tag}"),
            &["Change portrait"],
        );
        shoot(
            theme,
            true,
            "MauriceGamelin",
            &format!("character-trait-picker-{tag}"),
            &[&add_trait],
        );
        shoot(
            theme,
            false,
            "NewRecruit",
            &format!("character-empty-{tag}"),
            &[],
        );
        shoot(
            theme,
            false,
            "HubertPierlot",
            &format!("character-nogame-{tag}"),
            &[],
        );
    }
}
