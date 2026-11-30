use march_project::paths::*;
use std::path::Path;

#[test]
fn output_layout() {
    assert_eq!(
        output_dir(Path::new("/p"), "default", "belgium_rework"),
        Path::new("/p/target/default/belgium_rework")
    );
}

#[test]
fn descriptor_path_windows() {
    assert_eq!(
        descriptor_path_value(r"C:\Users\x\Documents\Paradox Interactive\Hearts of Iron IV\mod\m"),
        "C:/Users/x/Documents/Paradox Interactive/Hearts of Iron IV/mod/m"
    );
}

#[test]
fn descriptor_path_unix_with_spaces() {
    assert_eq!(
        descriptor_path_value("/home/a/.local/share/Paradox Interactive/Hearts of Iron IV/mod/m"),
        "/home/a/.local/share/Paradox Interactive/Hearts of Iron IV/mod/m"
    );
}

#[test]
fn source_map_roundtrip() {
    let map = SourceMap {
        entries: vec![SourceMapEntry {
            out_file: "events/m.txt".into(),
            out_line: 3,
            src_file: "src/events.march".into(),
            src_start: 10,
            src_end: 20,
        }],
    };
    let json = map.to_json();
    assert_eq!(SourceMap::from_json(&json).unwrap(), map);
}
