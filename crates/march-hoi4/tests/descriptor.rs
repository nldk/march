use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use march_project::Manifest;
use std::path::{Path, PathBuf};

fn manifest(extra: &str) -> Manifest {
    Manifest::parse(&format!(
        "[mod]\nname = \"Belgium \\\"Rework\\\"\"\nid = \"belgium_rework\"\nversion = \"0.3.0\"\n\
         game = \"hoi4\"\ngame_version = \"1.20.*\"\n{extra}"
    ))
    .unwrap()
}

fn files(m: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, String)> {
    Hoi4Pack::bundled()
        .unwrap()
        .descriptor(m, mod_dir)
        .into_iter()
        .map(|(p, b)| (p, String::from_utf8(b).unwrap()))
        .collect()
}

#[test]
fn descriptor_files() {
    let out = files(
        &manifest(""),
        Path::new("/home/u/.local/share/Paradox Interactive/Hearts of Iron IV/mod/belgium_rework"),
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].0, PathBuf::from("belgium_rework/descriptor.mod"));
    assert_eq!(
        out[0].1,
        "version=\"0.3.0\"\nname=\"Belgium \\\"Rework\\\"\"\nsupported_version=\"1.20.*\"\n"
    );
    assert_eq!(out[1].0, PathBuf::from("belgium_rework.mod"));
    assert_eq!(
        out[1].1,
        "version=\"0.3.0\"\nname=\"Belgium \\\"Rework\\\"\"\nsupported_version=\"1.20.*\"\n\
         path=\"/home/u/.local/share/Paradox Interactive/Hearts of Iron IV/mod/belgium_rework\"\n"
    );
}

#[test]
fn path_escaping() {
    let out = files(
        &manifest(""),
        Path::new(
            r#"C:\Users\x\Documents\Paradox "Interactive"\Hearts of Iron IV\mod\belgium_rework"#,
        ),
    );
    assert!(
        out[1].1.ends_with(
            "path=\"C:/Users/x/Documents/Paradox \\\"Interactive\\\"/Hearts of Iron IV/mod/belgium_rework\"\n"
        ),
        "{}",
        out[1].1
    );
}

#[test]
fn dependencies() {
    let m = manifest(
        "[mods]\n\"Kaiserreich\" = { workshop = 1521695605 }\n\
         \"Other Mod\" = { path = \"../other\", load = \"after\" }\n\
         \"Loaded Later\" = { path = \"../later\", load = \"before\" }\n",
    );
    let out = files(&m, Path::new("/mods/belgium_rework"));
    let expected = "dependencies={\n\t\"Kaiserreich\"\n\t\"Other Mod\"\n}\n";
    assert!(out[0].1.contains(expected), "{}", out[0].1);
    assert!(out[1].1.contains(expected));
    assert!(!out[0].1.contains("Loaded Later"));
}
