//! The place chips widget on its own (headless): × and "+ Add" report what
//! was clicked, and a chip never gets wider than its row, however long the
//! name.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_map::{Country, Map, MapInput, RgbImage};
use march_studio_ui::places::{ChipAction, PlaceLookup, place_chips};
use march_studio_ui::{PickedItem, Theme, ThemeKind, install_fonts};
use std::sync::Arc;

struct State {
    items: Vec<PickedItem>,
    lookup: PlaceLookup,
    width: f32,
    actions: Vec<ChipAction>,
}

fn lookup() -> PlaceLookup {
    let map = Map::build(MapInput {
        image: RgbImage {
            width: 1,
            height: 1,
            pixels: vec![[1, 2, 3]],
        },
        countries: vec![
            Country {
                tag: "BEL".into(),
                name: "Belgium".into(),
                color: [190, 160, 40],
                capital: None,
            },
            Country {
                tag: "LNG".into(),
                name: "The United Provinces of a Very Long Country Name Indeed".into(),
                color: [20, 60, 120],
                capital: None,
            },
        ],
        ..MapInput::default()
    });
    PlaceLookup::new(Some(Arc::new(map)), None)
}

fn harness(items: Vec<PickedItem>, width: f32) -> Harness<'static, State> {
    let mut h = Harness::builder()
        .with_size([400.0, 300.0])
        .with_context_setup(|ctx| {
            install_fonts(ctx);
            Theme::get(ThemeKind::Slate).apply(ctx);
        })
        .build_ui_state(
            |ui, s: &mut State| {
                ui.allocate_ui(egui::vec2(s.width, 300.0), |ui| {
                    ui.set_max_width(s.width);
                    if let Some(a) =
                        place_chips(ui, &s.items, &s.lookup, &|_| None, "Add countries")
                    {
                        s.actions.push(a);
                    }
                });
            },
            State {
                items,
                lookup: lookup(),
                width,
                actions: Vec::new(),
            },
        );
    h.run_steps(2);
    h
}

#[test]
fn remove_and_add_report_their_item() {
    let items = vec![
        PickedItem::Country("BEL".into()),
        PickedItem::Country("FRA".into()),
    ];
    let mut h = harness(items, 380.0);
    // Known: the name; unknown: the tag.
    h.get_by_role_and_label(egui::Role::Label, "Belgium");
    h.get_by_label("Remove FRA").click();
    h.run_steps(2);
    h.get_by_label("Add countries").click();
    h.run_steps(2);
    assert_eq!(
        h.state().actions,
        vec![ChipAction::Remove(1), ChipAction::Add]
    );
}

#[test]
fn a_long_name_is_cut_to_the_row() {
    let width = 160.0;
    let items = vec![
        PickedItem::Country("LNG".into()),
        PickedItem::Country("BEL".into()),
    ];
    let h = harness(items, width);
    let long = h
        .get_by_role_and_label(
            egui::Role::Label,
            "The United Provinces of a Very Long Country Name Indeed",
        )
        .rect();
    assert!(long.width() <= width + 0.5, "{long:?}");
    // The × of the cut chip stays inside it, clickable.
    let x = h.get_by_label("Remove The United Provinces of a Very Long Country Name Indeed");
    assert!(long.contains_rect(x.rect().shrink(1.5)), "{:?}", x.rect());
    // The next chip goes to the next row.
    let bel = h.get_by_role_and_label(egui::Role::Label, "Belgium").rect();
    assert!(bel.top() >= long.bottom(), "{bel:?} {long:?}");
}
