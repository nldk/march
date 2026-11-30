mod common;

use common::*;
use march_build::mods::{ModSearch, check_mods, workshop_dirs_for_install};
use std::fs;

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
