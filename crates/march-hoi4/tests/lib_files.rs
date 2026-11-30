//! The pack's construct declarations (`packs/hoi4/lib`) can't be compiled
//! here (parser is another track), so check them at text level: every
//! construct exists and names a hook the pack provides.

use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;

#[test]
fn lib_files_declare_constructs() {
    let pack = Hoi4Pack::bundled().unwrap();
    let mut text = String::new();
    for entry in std::fs::read_dir(pack.lib_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "march") {
            text.push_str(&std::fs::read_to_string(path).unwrap());
        }
    }
    for (keyword, header, hook) in [
        ("event", "construct event for scope {", "event"),
        ("option", "construct option {", "option"),
        (
            "focusTree",
            "construct focusTree for Country {",
            "focusTree",
        ),
        ("focus", "construct focus {", "focus"),
        ("test", "construct test for Country {", "test"),
        ("expect", "construct expect {", "expect"),
    ] {
        let start = text
            .find(header)
            .unwrap_or_else(|| panic!("construct {keyword} missing"));
        let body = &text[start..];
        let body = &body[..body.find("\n}").unwrap()];
        assert!(
            body.contains(&format!("lower with hook \"{hook}\"")),
            "{keyword}"
        );
        assert!(pack.hook(hook).is_some(), "hook {hook} missing");
    }
    // Fields the hooks read.
    for needle in [
        "child option many",
        "child focus many",
        "clause when: trigger",
        "field meanTimeToHappen: Days = 0 days",
        "field time: Days = 70 days",
        "clause requires: refs Focus",
        "clause excludes: refs any Focus",
        "block reward: effect in Country",
        "defines Event",
        "defines Focus",
        "layout\n",
        "child expect many",
        "block setup: effect",
        "body: trigger",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
}
