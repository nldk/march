mod common;

use common::rules;
use march_check::{
    ConflictInput, OtherMod, check_conflicts, installed_mods, read_descriptor, read_mod_files,
};
use march_diagnostics::Diagnostic;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn ours() -> BTreeMap<String, Vec<u8>> {
    [
        ("descriptor.mod", "name = \"Mine\"\n"),
        (
            "events/m_events.txt",
            "add_namespace = m\ncountry_event = { id = m.1 }\nnews_event = { id = shared.5 }\n",
        ),
        (
            "common/national_focus/m_tree.txt",
            "focus_tree = { id = m_tree focus = { id = m__A } focus = { id = shared_focus } }\n",
        ),
        (
            "common/ideas/m_ideas.txt",
            "ideas = { country = { m_idea = { } shared_idea = { } } }\n",
        ),
        (
            "common/scripted_effects/m_effects.txt",
            "shared_effect = { } m_effect = { }\n",
        ),
        ("common/on_actions/same.txt", "on_actions = { }\n"),
        (
            "localisation/english/m_l_english.yml",
            "\u{feff}l_english:\n m.1.title:0 \"T\"\n shared_key:0 \"x\"\n",
        ),
    ]
    .into_iter()
    .map(|(p, t)| (p.to_owned(), t.as_bytes().to_vec()))
    .collect()
}

/// Another mod clashing with [`ours`] in every way.
fn other_mod(root: &Path) -> OtherMod {
    write(root, "descriptor.mod", b"name = \"Other\"\n");
    write(root, "common/on_actions/same.txt", b"on_actions = { }\n");
    // Windows-1252 byte in a comment: still readable
    write(
        root,
        "events/other.txt",
        b"# caf\xe9\ncountry_event = { id = shared.5 }\ncountry_event = { id = other.1 }\n",
    );
    // same path as ours: only W1110, its IDs are not compared
    write(
        root,
        "events/m_events.txt",
        b"country_event = { id = m.1 }\n",
    );
    write(
        root,
        "common/national_focus/other.txt",
        b"focus_tree = { id = o focus = { id = shared_focus } }\n",
    );
    write(
        root,
        "common/ideas/other.txt",
        b"ideas = { country = { shared_idea = { } } }\n",
    );
    write(
        root,
        "common/scripted_effects/other.txt",
        b"shared_effect = { }\n",
    );
    write(
        root,
        "common/scripted_effects/broken.txt",
        b"m_effect = { }\nbroken = { \n",
    );
    write(
        root,
        "localisation/english/other_l_english.yml",
        "\u{feff}l_english:\n shared_key:0 \"y\"\n".as_bytes(),
    );
    write(
        root,
        "localisation/french/other_l_french.yml",
        "\u{feff}l_french:\n m.1.title:0 \"y\"\n".as_bytes(),
    );
    OtherMod {
        name: "Other".into(),
        root: root.to_owned(),
        replace_paths: vec!["events".into()],
    }
}

fn base_game(root: &Path) {
    write(root, "common/on_actions/same.txt", b"on_actions = { }\n");
    // same path as ours → overridden by us, no warning
    write(
        root,
        "common/ideas/m_ideas.txt",
        b"ideas = { country = { m_idea = { } } }\n",
    );
    write(
        root,
        "common/ideas/base.txt",
        b"ideas = { country = { m_idea = { } } }\n",
    );
    // folder replaced → not loaded
    write(
        root,
        "common/scripted_effects/base.txt",
        b"m_effect = { }\n",
    );
    // broken base-game file: skipped silently
    write(root, "events/base.txt", b"country_event = { id = m.1 \n");
    write(
        root,
        "localisation/english/base_l_english.yml",
        "\u{feff}l_english:\n m.1.title:0 \"z\"\n".as_bytes(),
    );
}

fn find<'a>(diags: &'a [Diagnostic], code: &str) -> Vec<&'a str> {
    diags
        .iter()
        .filter(|d| d.code == code)
        .map(|d| d.message.as_str())
        .collect()
}

fn run() -> Vec<Diagnostic> {
    let tmp = tempfile::tempdir().unwrap();
    let other = other_mod(&tmp.path().join("other"));
    base_game(&tmp.path().join("game"));
    let files = ours();
    let replaced = vec!["common/scripted_effects".to_owned()];
    let game = tmp.path().join("game");
    let diags = check_conflicts(
        &ConflictInput {
            files: &files,
            replace_paths: &replaced,
            others: std::slice::from_ref(&other),
            base_game: Some(&game),
        },
        &rules(),
    );
    assert!(
        diags
            .iter()
            .all(|d| d.severity == march_diagnostics::Severity::Warning)
    );
    diags
}

#[test]
fn same_file_path_warns_except_descriptor() {
    let diags = run();
    let same = find(&diags, "W1110");
    assert_eq!(same.len(), 2, "{same:?}");
    assert!(same[0].contains("common/on_actions/same.txt") && same[0].contains("Other"));
    assert!(same[1].contains("events/m_events.txt"));
}

#[test]
fn duplicate_ids_warn_once_per_definition() {
    let diags = run();
    let ids = find(&diags, "W1111");
    let expect = [
        "event `shared.5`",
        "focus `shared_focus`",
        "idea `shared_idea`",
        "scripted effect `shared_effect`",
        "idea `m_idea`", // against the base game's other file
    ];
    for e in expect {
        assert_eq!(
            ids.iter().filter(|m| m.contains(e)).count(),
            1,
            "{e}: {ids:?}"
        );
    }
    assert_eq!(ids.len(), expect.len(), "{ids:?}");
    assert!(ids.iter().any(|m| m.contains("base game")));
    assert!(
        !ids.iter().any(|m| m.contains("`m_effect`")),
        "broken file and replaced folder"
    );
    assert!(
        !ids.iter().any(|m| m.contains("`m.1`")),
        "same path, broken base file"
    );
}

#[test]
fn duplicate_loc_key_same_language_only() {
    let diags = run();
    let loc = find(&diags, "W1112");
    assert_eq!(loc.len(), 2, "{loc:?}");
    assert!(loc[0].contains("shared_key") && loc[0].contains("Other"));
    assert!(loc[1].contains("m.1.title") && loc[1].contains("base game"));
}

#[test]
fn replace_path_over_our_folder_warns() {
    let diags = run();
    let rp = find(&diags, "W1113");
    assert_eq!(rp.len(), 1, "{rp:?}");
    assert!(rp[0].contains("`events`"));
}

#[test]
fn broken_third_party_file_warns_and_is_skipped() {
    let diags = run();
    let broken = find(&diags, "W1114");
    assert_eq!(
        broken.len(),
        1,
        "base-game files are skipped silently: {broken:?}"
    );
    assert!(broken[0].contains("common/scripted_effects/broken.txt"));
}

#[test]
fn descriptor_reading() {
    let d = read_descriptor(
        "version=\"1\"\nname=\"Big Mod\"\npath=\"mod/big\"\nreplace_path=\"events\"\nreplace_path = \"common/ideas\"\nreplace_path=\"events/\"\n",
    );
    assert_eq!(d.name.as_deref(), Some("Big Mod"));
    assert_eq!(d.path.as_deref(), Some("mod/big"));
    assert_eq!(d.replace_paths, ["events", "common/ideas"]);
}

#[test]
fn installed_mods_reads_descriptors() {
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("user");
    let mods = user.join("mod");
    fs::create_dir_all(mods.join("rel")).unwrap();
    let abs = tmp.path().join("workshop/123");
    fs::create_dir_all(&abs).unwrap();
    write(
        &abs,
        "descriptor.mod",
        b"name=\"Abs\"\nreplace_path=\"common/ideas\"\n",
    );
    let abs_value = abs.to_string_lossy().replace('\\', "/");
    write(
        &mods,
        "a.mod",
        format!("name=\"Abs\"\npath=\"{abs_value}\"\n").as_bytes(),
    );
    write(
        &mods,
        "b.mod",
        b"name=\"Rel\"\npath=\"mod/rel\"\nreplace_path=\"events\"\n",
    );
    write(&mods, "c.mod", b"name=\"Zip\"\narchive=\"mod/zip.zip\"\n");
    write(&mods, "d.mod", b"name=\"Gone\"\npath=\"mod/gone\"\n");
    let found = installed_mods(&mods);
    let names: Vec<&str> = found.iter().map(|(_, m)| m.name.as_str()).collect();
    assert_eq!(names, ["Abs", "Rel"]);
    assert_eq!(found[0].0, mods.join("a.mod"));
    assert_eq!(
        found[0].1.replace_paths,
        ["common/ideas"],
        "from the folder's descriptor"
    );
    assert_eq!(found[1].1.root, user.join("mod/rel"));
    assert_eq!(found[1].1.replace_paths, ["events"]);
}

#[test]
fn read_mod_files_uses_forward_slashes() {
    let tmp = tempfile::tempdir().unwrap();
    write(tmp.path(), "events/a.txt", b"x");
    write(tmp.path(), "descriptor.mod", b"y");
    let files = read_mod_files(tmp.path());
    let keys: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(keys, ["descriptor.mod", "events/a.txt"]);
}
