//! What the shell shares with every view through the egui context (like
//! [`crate::Theme::current`]), without widening [`crate::StudioCtx`]:
//!
//! - the loaded game map (`march_map::Map`), set by the shell each frame
//!   once it is loaded ([`set_map`] / [`map`]);
//! - a request to show a place in the source ([`request_go_to`]), which the
//!   shell takes once per frame ([`take_go_to`]) and opens in a code tab;
//! - a request to edit a country's starting position
//!   ([`request_edit_setup`]), which the shell takes ([`take_edit_setup`])
//!   and opens in the country setup editor.

use march_map::Map;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn map_key() -> egui::Id {
    egui::Id::unique("march-studio-shared-map")
}

fn go_to_key() -> egui::Id {
    egui::Id::unique("march-studio-shared-go-to")
}

/// Publishes the project's loaded map (or none) to every view.
pub fn set_map(ctx: &egui::Context, map: Option<Arc<Map>>) {
    ctx.data_mut(|d| match map {
        Some(m) => {
            d.insert_temp(map_key(), m);
        }
        None => {
            d.remove::<Arc<Map>>(map_key());
        }
    });
}

/// The project's loaded map, if the shell has one.
pub fn map(ctx: &egui::Context) -> Option<Arc<Map>> {
    ctx.data(|d| d.get_temp::<Arc<Map>>(map_key()))
}

/// Asks the shell to show `file` (project-relative) at byte `offset`.
pub fn request_go_to(ctx: &egui::Context, file: &Path, offset: u32) {
    ctx.data_mut(|d| d.insert_temp(go_to_key(), (file.to_owned(), offset)));
}

/// The pending go-to request, taken (the shell calls this once per frame).
pub fn take_go_to(ctx: &egui::Context) -> Option<(PathBuf, u32)> {
    ctx.data_mut(|d| {
        let r = d.get_temp::<(PathBuf, u32)>(go_to_key());
        d.remove::<(PathBuf, u32)>(go_to_key());
        r
    })
}

fn edit_setup_key() -> egui::Id {
    egui::Id::unique("march-studio-shared-edit-setup")
}

/// Asks the shell to open the starting position of country `tag` (its
/// setup declaration, or a new one written on the first edit).
pub fn request_edit_setup(ctx: &egui::Context, tag: &str) {
    ctx.data_mut(|d| d.insert_temp(edit_setup_key(), tag.to_owned()));
}

/// The pending "edit starting position" request, taken (the shell calls
/// this once per frame).
pub fn take_edit_setup(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|d| {
        let r = d.get_temp::<String>(edit_setup_key());
        d.remove::<String>(edit_setup_key());
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_is_shared_and_cleared() {
        let ctx = egui::Context::default();
        assert!(map(&ctx).is_none());
        let m = Arc::new(Map::build(march_map::MapInput {
            image: march_map::RgbImage {
                width: 1,
                height: 1,
                pixels: vec![[1, 2, 3]],
            },
            ..Default::default()
        }));
        set_map(&ctx, Some(m.clone()));
        assert!(Arc::ptr_eq(&map(&ctx).unwrap(), &m));
        set_map(&ctx, None);
        assert!(map(&ctx).is_none());
    }

    #[test]
    fn go_to_is_taken_once() {
        let ctx = egui::Context::default();
        assert_eq!(take_go_to(&ctx), None);
        request_go_to(&ctx, Path::new("src/a.march"), 12);
        assert_eq!(take_go_to(&ctx), Some((PathBuf::from("src/a.march"), 12)));
        assert_eq!(take_go_to(&ctx), None);
    }

    #[test]
    fn edit_setup_is_taken_once() {
        let ctx = egui::Context::default();
        assert_eq!(take_edit_setup(&ctx), None);
        request_edit_setup(&ctx, "BEL");
        assert_eq!(take_edit_setup(&ctx).as_deref(), Some("BEL"));
        assert_eq!(take_edit_setup(&ctx), None);
    }
}
