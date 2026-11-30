use std::process::Command;

#[test]
fn version_flag_prints_name_and_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_march"))
        .arg("--version")
        .output()
        .expect("run march");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.starts_with("march 0.1.0"), "stdout was: {stdout:?}");
}
