//! Country flags for the hover card and the legend: the game pack's
//! `Visuals::country_flag` names the picture (the same choice the rest of
//! the Studio shows), read from the install at runtime and never copied,
//! decoded once per tag and kept as egui textures. A country without a
//! flag image shows its colour swatch instead.

use march_gamepack::GamePack;
use march_studio_ui::sprites::{DecodedImage, decode_image};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where flags come from: the project's game pack and its install.
#[derive(Clone)]
pub struct FlagSource {
    pub pack: Arc<dyn GamePack>,
    pub install: PathBuf,
}

impl FlagSource {
    /// The image of `tag`'s flag, if the pack names one that decodes.
    pub fn image(&self, tag: &str) -> Option<DecodedImage> {
        let rel = self
            .pack
            .visuals()?
            .country_flag(tag, Some(&self.install))?;
        decode_flag(&self.install.join(rel))
    }
}

/// Decodes a flag image (TGA, PNG or DDS).
pub fn decode_flag(path: &Path) -> Option<DecodedImage> {
    let bytes = std::fs::read(path).ok()?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    decode_image(&bytes, ext)
        .ok()
        .filter(|i| i.width > 0 && i.height > 0)
}

/// Flag textures by tag (`None`: the country has no usable flag).
#[derive(Default)]
pub struct Flags {
    source: Option<FlagSource>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
}

impl Flags {
    pub fn new(source: Option<FlagSource>) -> Flags {
        Flags {
            source,
            textures: HashMap::new(),
        }
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// `tag`'s flag texture, loaded the first time it is asked for.
    pub fn get(&mut self, ctx: &egui::Context, tag: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(tag) {
            return t.clone();
        }
        let texture = self.source.as_ref().and_then(|s| s.image(tag)).map(|img| {
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [img.width as usize, img.height as usize],
                &img.rgba,
            );
            ctx.load_texture(
                format!("march-map-flag:{tag}"),
                color,
                egui::TextureOptions::LINEAR,
            )
        });
        self.textures.insert(tag.to_owned(), texture.clone());
        texture
    }
}
