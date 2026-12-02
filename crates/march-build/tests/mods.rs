mod common;

use common::*;
use march_build::mods::{ModSearch, check_mods, game_file_layers, workshop_dirs_for_install};
use std::fs;
use std::path::{Path, PathBuf};

const REL: &str = "history/countries/XYZ - Somewhere.txt";

#[test]
fn variant_patches_included_mods_file() {
    let tmp = tempfile::tempdir().unwrap();
    let install = tmp.path().join("game");
    let (one, two) = (tmp.path().join("one"), tmp.path().join("two"));
    write(&install, REL, "capital = 1");
    write(&one, REL, "capital = 2");
    fs::create_dir_all(&two).unwrap();
    let rel = Path::new(REL);
    // default variant: the game's own file
    assert_eq!(
        game_file_layers(&install, &[], rel),
        Some(install.join(REL))
    );
    // a mod that has it wins over the game
    assert_eq!(
        game_file_layers(&install, &[one.clone(), two.clone()], rel),
        Some(one.join(REL))
    );
    // the last mod in order that has it wins
    write(&two, REL, "capital = 3");
    assert_eq!(
        game_file_layers(&install, &[one.clone(), two.clone()], rel),
        Some(two.join(REL))
    );
    assert_eq!(
        game_file_layers(&install, &[two.clone(), one.clone()], rel),
        Some(one.join(REL))
    );
}

#[test]
fn game_file_layers_none_when_nobody_has_it() {
    let tmp = tempfile::tempdir().unwrap();
    let mods: Vec<PathBuf> = vec![tmp.path().join("m")];
    fs::create_dir_all(&mods[0]).unwrap();
    assert_eq!(
        game_file_layers(tmp.path(), &mods, Path::new("history/countries/NOPE.txt")),
        None
    );
}

#[test]
fn replace_path_hides_game_file() {
    let tmp = tempfile::tempdir().unwrap();
    let install = tmp.path().join("game");
    let (base, overhaul) = (tmp.path().join("base"), tmp.path().join("overhaul"));
    write(&install, REL, "capital = 1");
    write(&base, REL, "capital = 2");
    write(
        &overhaul,
        "descriptor.mod",
        "name = \"Overhaul\"\nreplace_path = \"history/countries\"\n",
    );
    let rel = Path::new(REL);
    // the overhaul replaces the folder and lacks the file: nobody has it
    assert_eq!(
        game_file_layers(&install, &[base.clone(), overhaul.clone()], rel),
        None
    );
    // once it has the file, it is the one
    write(&overhaul, REL, "capital = 3");
    assert_eq!(
        game_file_layers(&install, &[base.clone(), overhaul.clone()], rel),
        Some(overhaul.join(REL))
    );
    // a mod after it still wins; other folders are not replaced
    assert_eq!(
        game_file_layers(&install, &[overhaul.clone(), base.clone()], rel),
        Some(base.join(REL))
    );
    write(&install, "history/states/1-A.txt", "id = 1");
    assert_eq!(
        game_file_layers(&install, &[overhaul], Path::new("history/states/1-A.txt")),
        Some(install.join("history/states/1-A.txt"))
    );
}

#[test]
fn reports_missing_mods_as_w0901_and_finds_installed_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("p");
    let steamapps = tmp.path().join("steam/steamapps");
    let install = steamapps.join("common/Some Game");
    fs::create_dir_all(&install).unwrap();
    write(&steamapps, "workshop/content/12345/111/descriptor.mod", "");
    write(&tmp.path().join("other"), "descriptor.mod", "");
    let mod_dir = tmp.path().join("mods");
    write(
        &mod_dir,
        "ugc_333.mod",
        &format!(
            "name=\"x\"\npath=\"{}\"\n",
            tmp.path()
                .join("dl/333")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    );
    fs::create_dir_all(tmp.path().join("dl/333")).unwrap();

    write(
        &root,
        "mod.toml",
        &format!(
            "{MOD_TOML}\n[mods]\nfrom-workshop = {{ workshop = 111 }}\nfrom-path = {{ path = \"../other\" }}\nvia-launcher = {{ workshop = 333 }}\nmissing = {{ workshop = 222 }}\nmissing-path = {{ path = \"../nope\" }}\n"
        ),
    );
    let p = load(&root);
    let search = ModSearch {
        workshop_dirs: workshop_dirs_for_install(&install),
        mod_dir: Some(mod_dir),
        app_id: None,
    };
    let (status, diags) = check_mods(&p, &search);

    let found: Vec<_> = status
        .iter()
        .map(|s| (s.key.as_str(), s.location.is_some()))
        .collect();
    assert_eq!(
        found,
        [
            ("from-path", true),
            ("from-workshop", true),
            ("missing", false),
            ("missing-path", false),
            ("via-launcher", true)
        ]
    );
    assert_eq!(diags.len(), 2);
    assert!(diags.iter().all(|d| d.code == "W0901"));
    let text = &p.sources.files()[0].text;
    let span = diags[0].primary.span;
    assert_eq!(&text[span.start as usize..span.end as usize], "missing");
    assert_eq!(
        status[1].location.as_deref(),
        Some(steamapps.join("workshop/content/12345/111").as_path())
    );
}

#[test]
fn app_id_restricts_the_workshop_search_to_the_game() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("p");
    let steamapps = tmp.path().join("steam/steamapps");
    let install = steamapps.join("common/Some Game");
    fs::create_dir_all(&install).unwrap();
    write(&steamapps, "workshop/content/999/111/descriptor.mod", "");
    write(
        &root,
        "mod.toml",
        &format!("{MOD_TOML}\n[mods]\nother-game = {{ workshop = 111 }}\n"),
    );
    let p = load(&root);
    let search = |app_id| ModSearch {
        workshop_dirs: workshop_dirs_for_install(&install),
        mod_dir: None,
        app_id,
    };
    let (status, _) = check_mods(&p, &search(Some(12345)));
    assert!(
        status[0].location.is_none(),
        "another game's item is not ours"
    );
    let (status, _) = check_mods(&p, &search(Some(999)));
    assert!(status[0].location.is_some());
}
