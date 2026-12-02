//! What the army view tells the Map tab through the egui context (like
//! `march_studio_ui::shared`), without widening `StudioCtx`: "Show on
//! map" asks the Map tab to switch to its Army mode for one setup.

use march_edit::DeclPath;

fn key() -> egui::Id {
    egui::Id::unique("march-studio-army-mode-request")
}

/// Asks the Map tab to show setup `decl`'s army (Army mode).
pub fn request_army_mode(ctx: &egui::Context, decl: &DeclPath) {
    ctx.data_mut(|d| d.insert_temp(key(), decl.clone()));
}

/// The pending request, taken (the Map tab calls this once per frame).
pub fn take_army_mode(ctx: &egui::Context) -> Option<DeclPath> {
    ctx.data_mut(|d| {
        let r = d.get_temp::<DeclPath>(key());
        d.remove::<DeclPath>(key());
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_is_taken_once() {
        let ctx = egui::Context::default();
        let p = DeclPath {
            file: "src/a.march".into(),
            segments: vec![("setup".into(), "BEL".into())],
        };
        assert_eq!(take_army_mode(&ctx), None);
        request_army_mode(&ctx, &p);
        assert_eq!(take_army_mode(&ctx), Some(p));
        assert_eq!(take_army_mode(&ctx), None);
    }
}
