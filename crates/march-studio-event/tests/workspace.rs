//! The editor's edit operations applied by the real document model
//! (march-edit): each gesture's `EditOp` is accepted and the text comes out
//! as expected, re-read by the editor's own model.

mod common;

use common::{EXAMPLE, FILE, event_path};
use march_edit::Workspace;
use march_hoi4::Hoi4Pack;
use march_studio_event::model::{EventModel, TextValue};
use march_studio_event::ops;
use std::fs;
use std::path::Path;
use std::sync::Arc;

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

fn workspace(root: &Path) -> Workspace {
    fs::write(root.join("mod.toml"), MOD_TOML).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join(FILE), EXAMPLE).unwrap();
    Workspace::open(root, Arc::new(Hoi4Pack::bundled().unwrap())).unwrap()
}

fn model(ws: &Workspace) -> (String, EventModel) {
    let text = ws.document(Path::new(FILE)).unwrap().text.clone();
    let m = EventModel::read(&text, &event_path("CrisisInBrussels"), "option").unwrap();
    (text, m)
}

#[test]
fn editor_ops_apply_to_the_real_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = workspace(tmp.path());

    let (_, m) = model(&ws);
    ws.apply(ops::set_text(&m, "title", "Riots in \"Brussels\""))
        .unwrap();
    let (_, m) = model(&ws);
    assert_eq!(
        m.field_text("title"),
        TextValue::Literal("Riots in \"Brussels\"".into())
    );

    ws.apply(ops::set_picture(&m, "picture", "report_event_generic_riot"))
        .unwrap();
    ws.apply(ops::set_value(&m, "fireOnlyOnce", "true", Some("false")))
        .unwrap();
    let (_, m) = model(&ws);
    assert_eq!(m.field_source("picture"), Some("report_event_generic_riot"));
    assert_eq!(m.field_source("fireOnlyOnce"), Some("true"));

    ws.apply(ops::set_option_text(&m, 1, "Wait it out").unwrap())
        .unwrap();
    let (text, m) = model(&ws);
    assert_eq!(m.options[1].text, "Wait it out");

    ws.apply(ops::move_option(&m, &text, 1, true).unwrap())
        .unwrap();
    let (_, m) = model(&ws);
    let texts: Vec<&str> = m.options.iter().map(|o| o.text.as_str()).collect();
    assert_eq!(texts, ["Wait it out", "Call new elections"]);

    ws.apply(ops::add_option(&m, "option")).unwrap();
    let (_, m) = model(&ws);
    assert_eq!(m.options.len(), 3);
    assert_eq!(m.options[2].text, "New option");

    ws.apply(ops::remove_option(&m, 0).unwrap()).unwrap();
    let (text, m) = model(&ws);
    let texts: Vec<&str> = m.options.iter().map(|o| o.text.as_str()).collect();
    assert_eq!(texts, ["Call new elections", "New option"]);

    ws.apply(ops::set_for(&m, "Country", "FRA")).unwrap();
    let (text2, _) = model(&ws);
    assert!(
        text2.contains("event CrisisInBrussels for Country FRA {"),
        "{text2}"
    );
    // The comment above the event is untouched.
    assert!(text.starts_with("// Conditions use"), "{text}");
    assert!(text2.starts_with("// Conditions use"), "{text2}");
    let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), &text2);
    assert!(diags.is_empty(), "{diags:?}\n{text2}");
}

/// The Studio host tells a missing picture from a real one by asking the
/// sprite cache (`is_missing`), not by comparing textures.
#[test]
fn studio_host_reports_missing_sprites() {
    use march_studio_event::host::EventHost;
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = workspace(tmp.path());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]))
        .save(tmp.path().join("pic.png"))
        .unwrap();
    let mut selection = march_studio_ui::Selection::None;
    let theme = march_studio_ui::Theme::get(march_studio_ui::ThemeKind::Wartime);
    let mut sprites = march_studio_ui::SpriteCache::new(None, tmp.path().to_owned());
    let mut toasts = march_studio_ui::Toasts::default();
    let mut picker = march_studio_ui::Picker::default();
    let mut highlight = march_studio_ui::MapHighlight::default();
    let mut cx = march_studio_ui::StudioCtx {
        ws: &mut ws,
        selection: &mut selection,
        theme: &theme,
        sprites: &mut sprites,
        toasts: &mut toasts,
        picker: &mut picker,
        highlight: &mut highlight,
    };
    let ctx = egui::Context::default();
    assert!(cx.sprite(&ctx, "GFX_no_such_picture").is_none());
    let tex = cx.sprite(&ctx, "pic.png").expect("image path loads");
    assert_eq!(tex.size(), [4, 4]);
}
