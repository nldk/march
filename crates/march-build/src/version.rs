//! Matching the installed game's version against `mod.game_version`
//! (spec §7.2: warn when they differ, W0902).

/// Whether `installed` (`1.20.0.0`, `v1.20.4`) is covered by `pattern`
/// (`1.20.*`, `1.*`, `1.20`). Dot-separated parts are compared in order; a
/// `*` part matches everything from there on. A pattern without `*` that
/// is shorter than the installed version matches as a prefix (`1.20` covers
/// `1.20.0.0`); a longer one does not match.
pub fn matches(pattern: &str, installed: &str) -> bool {
    let clean = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_owned();
    let (pattern, installed) = (clean(pattern), clean(installed));
    let mut have = installed.split('.');
    for want in pattern.split('.') {
        if want == "*" {
            return true;
        }
        match have.next() {
            Some(part) if part == want => {}
            _ => return false,
        }
    }
    true
}
