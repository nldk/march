//! The Army tab driven like a user would (egui_kittest, no GPU).

mod common;

use common::{FakeHost, KEEPS, OWNED, setup_path};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_army::ArmyView;
use march_studio_army::model::ArmyModel;
use march_studio_ui::{PickKind, Picked, Theme, ThemeKind};

struct State {
    view: ArmyView,
    host: FakeHost,
}

fn harness(host: FakeHost) -> Harness<'static, State> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(
            |ui, s: &mut State| s.view.ui_with(ui, &mut s.host),
            State {
                view: ArmyView::new(setup_path("BEL")),
                host,
            },
        );
    h.run_steps(3);
    h
}

fn has(h: &Harness<'_, State>, text: &str) -> bool {
    h.query_by_label_contains(text).is_some()
}

fn army(h: &Harness<'_, State>) -> march_studio_army::model::ArmyBlock {
    ArmyModel::read(h.state().host.text(), &setup_path("BEL"))
        .unwrap()
        .army
        .expect("an army")
}

#[test]
fn edit_the_army_imports_then_owns() {
    let mut h = harness(FakeHost::new(KEEPS));
    // The game's army, read-only.
    assert!(has(&h, "This is the game's army (read-only)."));
    assert!(has(
        &h,
        "2 templates, 3 divisions, 1 air wing and 1 production line"
    ));
    assert!(has(&h, "1e Cavalerie"), "the game's divisions are listed");
    assert!(!has(&h, "Add a regiment"), "the designer is read-only");
    assert!(!has(&h, "New template"));
    h.query_by_label_contains("Edit the army").unwrap().click();
    h.run_steps(3);
    // One edit, the import inserted into the setup.
    assert_eq!(h.state().host.ops.len(), 1, "one undo step");
    assert_eq!(h.state().host.imported, 1);
    let a = army(&h);
    assert_eq!(a.data, common::game_army(), "the game's army, copied");
    assert!(
        h.state()
            .host
            .text()
            .starts_with("setup BEL {\n    stability = 65%\n    army {\n")
    );
    // Now the mod owns it: no banner, the designer edits.
    assert!(!has(&h, "Edit the army"));
    assert!(has(&h, "Your setup owns this army"));
    assert!(has(&h, "Add a regiment"));
    assert!(has(&h, "New template"));
}

#[test]
fn template_slot_pick_updates_width() {
    let mut h = harness(FakeHost::new(OWNED));
    // 6 infantry × 2 + artillery 3.
    assert!(h.query_by_label("15").is_some(), "width 15");
    assert!(has(&h, "approximate"));
    h.get_by_label("Add a regiment").click();
    h.run_steps(3);
    // The picker: grouped and searchable; support companies are not offered.
    assert!(has(&h, "COMBAT SUPPORT"));
    assert!(has(&h, "ARMOUR"));
    assert!(h.query_by_label("Engineer Company").is_none());
    h.get_by_label("Anti-Tank").click();
    h.run_steps(3);
    assert_eq!(h.state().host.ops.len(), 1);
    let t = &army(&h).data.templates[0];
    assert_eq!(t.regiments[3], ["anti_tank_brigade"]);
    assert!(h.query_by_label("16").is_some(), "width 15 + 1");
    assert!(h.query_by_label("Anti-Tank").is_none(), "the picker closed");
}

#[test]
fn template_slot_search_and_remove() {
    let mut h = harness(FakeHost::new(OWNED));
    h.get_by_label("Artillery, regiment 3 battalion 1").click();
    h.run_steps(3);
    h.query_by_label_contains("Remove Artillery")
        .unwrap()
        .click();
    h.run_steps(3);
    let t = &army(&h).data.templates[0];
    assert_eq!(t.regiments.len(), 2, "the emptied regiment is gone");
    assert!(h.query_by_label("12").is_some(), "width 12");
    // Support column: its picker offers support companies only.
    h.get_by_label("Add a support company").click();
    h.run_steps(3);
    assert!(has(&h, "SUPPORT COMPANIES"));
    assert!(h.query_by_label("Infantry").is_none());
    h.get_by_label("Engineer Company").click();
    h.run_steps(3);
    assert_eq!(
        army(&h).data.templates[0].support,
        ["engineer", "recon", "engineer"]
    );
}

#[test]
fn template_over_5x5_is_refused() {
    let text = "setup BEL {\n    army {\n        template Big {\n            regiments = [[infantry], [infantry], [infantry], [infantry], [infantry], [infantry]]\n        }\n    }\n}\n";
    let mut h = harness(FakeHost::new(text));
    assert!(has(&h, "Too big for the game"));
    assert!(!has(&h, "Add a regiment"));
    assert!(!has(&h, "Add a battalion"));
    assert!(!has(&h, "Add a support company"));
    // A filled slot doesn't open the picker.
    h.get_by_label("Infantry, regiment 1 battalion 1").click();
    h.run_steps(3);
    assert!(!has(&h, "Search sub-units"));
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn divisions_list_and_show_on_map() {
    let mut h = harness(FakeHost::new(OWNED));
    assert!(has(&h, "DIVISIONS (3)"));
    assert!(has(&h, "(next from name list)"));
    assert!(has(&h, "exp 10% · equipment 80%"));
    h.query_by_label_contains("Show on map").unwrap().click();
    h.run_steps(2);
    let shown = &h.state().host.shown;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, setup_path("BEL"));
    assert_eq!(shown[0].1, vec![3220, 6446]);
}

#[test]
fn division_editor_writes_fields() {
    let mut h = harness(FakeHost::new(OWNED));
    h.get_by_label("2e Infanterie").click();
    h.run_steps(3);
    // Pick on map: a province pick whose answer moves the division.
    h.query_by_label_contains("Pick on map").unwrap().click();
    h.run_steps(2);
    let req = h.state_mut().host.picks.pop().expect("a pick request");
    assert_eq!(req.kind, PickKind::Province);
    let ops = (req.on_pick)(&Picked::Province(42));
    for op in ops {
        march_studio_army::ArmyHost::apply(&mut h.state_mut().host, op);
    }
    h.run_steps(2);
    assert_eq!(army(&h).data.divisions[1].province, 42);
    // Remove it.
    h.query_by_label_contains("Remove division")
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(army(&h).data.divisions.len(), 2);
}

#[test]
fn templates_add_and_select() {
    let mut h = harness(FakeHost::new(OWNED));
    h.query_by_label_contains("New template").unwrap().click();
    h.run_steps(3);
    let a = army(&h);
    assert_eq!(a.data.templates[2].name, "NewTemplate");
    assert!(
        has(&h, "NEWTEMPLATE — DESIGNER"),
        "the new template is shown"
    );
    h.get_by_label("Chasseurs Ardennais").click();
    h.run_steps(3);
    assert!(has(&h, "CHASSEURS ARDENNAIS — DESIGNER"));
}

#[test]
fn air_wing_state_from_the_map() {
    let mut h = harness(FakeHost::new(OWNED));
    assert!(has(&h, "Fighter I"));
    h.get_by_label("State 6").click();
    h.run_steps(2);
    let req = h.state_mut().host.picks.pop().expect("a pick request");
    assert_eq!(req.kind, PickKind::State);
    for op in (req.on_pick)(&Picked::State(7)) {
        march_studio_army::ArmyHost::apply(&mut h.state_mut().host, op);
    }
    h.run_steps(2);
    assert_eq!(army(&h).data.air_wings[0].state, 7);
}

#[test]
fn without_the_game() {
    let mut host = FakeHost::new(OWNED);
    host.catalog = None;
    let mut h = harness(host);
    assert!(has(&h, "need the installed game"));
    // Slots show the ids' short labels, the picker takes a typed id.
    h.get_by_label("Add a regiment").click();
    h.run_steps(3);
    assert!(has(&h, "No game data"));
    h.get_by_label("artillery_brigade").click();
    h.run_steps(3);
    assert_eq!(
        army(&h).data.templates[0].regiments[3],
        ["artillery_brigade"]
    );
}

#[test]
fn without_a_game_army() {
    let mut host = FakeHost::new(KEEPS);
    host.start = None;
    let mut h = harness(host);
    assert!(has(&h, "keeps the game's army"));
    h.query_by_label_contains("Start an army").unwrap().click();
    h.run_steps(3);
    let a = army(&h);
    assert!(a.data.templates.is_empty());
    assert!(has(&h, "New template"));
}

#[test]
fn army_checks_are_shown() {
    let mut host = FakeHost::new(OWNED);
    let at = OWNED.find("artillery_brigade").unwrap() as u32;
    let span = march_diagnostics::Span::new(march_diagnostics::FileId(0), at, at + 17);
    host.diagnostics = vec![
        march_diagnostics::Diagnostic::error(
            "E1342",
            "`artillery_brigade` needs DLC \"La Resistance\"",
            span,
        ),
        // Outside the army: not listed.
        march_diagnostics::Diagnostic::error(
            "E0001",
            "elsewhere",
            march_diagnostics::Span::new(march_diagnostics::FileId(0), 0, 5),
        ),
    ];
    let h = harness(host);
    assert!(has(&h, "E1342"));
    assert!(has(&h, "needs DLC"));
    assert!(!has(&h, "elsewhere"));
}

#[test]
fn template_name_in_game_is_edited() {
    let mut h = harness(FakeHost::new(OWNED));
    h.get_by_label("Chasseurs Ardennais").click();
    h.run_steps(3);
    assert!(
        has(&h, "CHASSEURS ARDENNAIS — DESIGNER"),
        "the game name is shown"
    );
    // The designer's field (the topmost: the list below names it too).
    let top = |h: &Harness<'_, State>| {
        h.get_all_by_value("Chasseurs Ardennais")
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .unwrap()
            .rect()
            .center()
    };
    let at = top(&h);
    h.hover_at(at);
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.event(egui::Event::Text("Ardennes".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let text = h.state().host.text().to_owned();
    assert!(text.contains("name = \"Ardennes\""), "{text}");
    assert_eq!(
        army(&h).data.templates[1].name,
        "ChasseursArdennais",
        "the key stays"
    );
}

/// With the installed game: Belgium's own army is shown, "Edit the army"
/// writes the pack's import, and the editor reads it back as the same army
/// (templates by key, their game names kept).
#[test]
#[ignore = "needs the installed game"]
fn real_game_army_imports() {
    if common::game_install().is_none() {
        return;
    }
    let host = FakeHost::new(KEEPS).with_game(true);
    let game = host
        .start
        .clone()
        .unwrap()
        .army
        .expect("Belgium has an army");
    let mut h = harness(host);
    assert!(has(&h, "This is the game's army (read-only)."));
    h.query_by_label_contains("Edit the army").unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().host.ops.len(), 1);
    let b = army(&h);
    assert_eq!(b.data.divisions.len(), game.divisions.len());
    assert_eq!(b.data.air_wings, game.air_wings);
    assert_eq!(b.data.production, game.production);
    for (i, t) in game.templates.iter().enumerate() {
        assert_eq!(b.game_name(i), t.name);
        assert_eq!(b.data.templates[i].regiments, t.regiments);
        assert_eq!(b.data.templates[i].support, t.support);
    }
    for (d, g) in b.data.divisions.iter().zip(&game.divisions) {
        let (i, _) = b.template(&d.template).expect("a template of the army");
        assert_eq!(b.game_name(i), g.template);
        assert_eq!(d.province, g.province);
        assert_eq!(d.name, g.name);
    }
}

/// The setup editor opens a country without a `setup` yet: the Army tab
/// shows the game's army, and "Edit the army" writes the setup with it.
#[test]
fn edit_the_army_writes_a_new_setup() {
    let text = "event Hello for Country {\n    title = \"Hi\"\n}\n";
    let mut h = harness(FakeHost::new(text));
    assert!(has(&h, "This is the game's army (read-only)."));
    assert!(has(&h, "1e Cavalerie"));
    h.query_by_label_contains("Edit the army").unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().host.ops.len(), 1, "one undo step");
    let out = h.state().host.text().to_owned();
    assert!(out.starts_with(text), "the file is kept: {out}");
    assert!(
        out.contains("}\n\nsetup BEL {\n    army {\n        template Infanterie {"),
        "{out}"
    );
    assert!(out.ends_with("    }\n}\n"), "{out}");
    assert_eq!(army(&h).data, common::game_army());
    assert!(has(&h, "Your setup owns this army"));
}

/// E1342 findings in the army as the live check reports them after "Edit
/// the army": `unit` (in `text`) needs `dlc`, once per occurrence.
fn dlc_findings(text: &str, found: &[(&str, &str)]) -> Vec<march_diagnostics::Diagnostic> {
    let mut out = Vec::new();
    for (unit, dlc) in found {
        for (at, _) in text.match_indices(unit) {
            let span = march_diagnostics::Span::new(
                march_diagnostics::FileId(0),
                at as u32,
                (at + unit.len()) as u32,
            );
            out.push(march_diagnostics::Diagnostic::error(
                "E1342",
                format!("sub-unit `{unit}` needs the DLC \"{dlc}\""),
                span,
            ));
        }
    }
    out
}

#[test]
fn edit_the_army_offers_dlc_choice() {
    let mut h = harness(FakeHost::new(KEEPS));
    h.query_by_label_contains("Edit the army").unwrap().click();
    h.run_steps(3);
    let text = h.state().host.text().to_owned();
    // The import's infantry sits in several places, the cavalry
    // in one template.
    h.state_mut().host.diagnostics = dlc_findings(
        &text,
        &[
            ("infantry", "No Compromise, No Surrender"),
            ("cavalry", "By Blood Alone"),
        ],
    );
    h.run_steps(3);
    // One notice for every finding, the DLC named once each.
    assert!(has(
        &h,
        "This army uses units from No Compromise, No Surrender and By Blood Alone."
    ));
    let n = text.matches("infantry").count();
    assert!(n > 1);
    assert!(has(&h, &format!("infantry ×{n}")), "repeats are counted");
    assert!(
        h.query_by_label_contains("needs the DLC").is_none(),
        "no line per unit"
    );
    assert!(has(&h, "Require these DLC"));
    // Also keep an army for players without them: one edit; the imported
    // army moves into withDlc as it was, the game's army for players
    // without them takes its place.
    h.query_by_label_contains("Also keep an army for players without them")
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.without.as_deref(),
        Some(
            &[
                "No Compromise, No Surrender".to_string(),
                "By Blood Alone".into()
            ][..]
        )
    );
    assert_eq!(h.state().host.ops.len(), 2, "import, then one edit");
    let out = h.state().host.text().to_owned();
    let army_at = text.find("    army {").unwrap();
    let own = &text[army_at..text.rfind("    }\n").unwrap() + 6];
    let nested: String = own
        .lines()
        .map(|l| {
            if l.is_empty() {
                "\n".to_owned()
            } else {
                format!("        {l}\n")
            }
        })
        .collect();
    let expected = format!(
        "{}    army {{\n        template Infanterie {{ regiments = [[infantry, infantry]] }}\n        \
         division \"1e Infanterie\" {{ template = Infanterie; at = Province(6446) }}\n    }}\n    \
         withDlc \"No Compromise, No Surrender\" {{\n        withDlc \"By Blood Alone\" {{\n{nested}        }}\n    }}\n}}\n",
        &text[..army_at]
    );
    assert_eq!(out, expected);
    // The tab now edits the army for everyone else, and says so.
    assert_eq!(army(&h).data.templates.len(), 1);
    assert!(has(
        &h,
        "Players with No Compromise, No Surrender and By Blood Alone start with another army"
    ));
}

#[test]
fn require_dlc_from_the_notice() {
    let mut host = FakeHost::new(OWNED);
    host.diagnostics = dlc_findings(OWNED, &[("artillery_brigade", "La Resistance")]);
    let mut h = harness(host);
    assert!(has(&h, "This army uses units from La Resistance."));
    h.query_by_label_contains("Require this DLC")
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(h.state().host.required, ["La Resistance"]);
    assert!(h.state().host.ops.is_empty(), "the setup is not touched");
}
