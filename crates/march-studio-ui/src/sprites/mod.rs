//! Sprite and image textures for the Studio: GFX sprite names from the game
//! install and the mod's build output, or image paths, decoded once and kept
//! in an LRU of egui textures. Anything that cannot be found or decoded shows
//! one shared placeholder, and [`SpriteCache::missing_reason`] says why.

pub mod dds;
pub mod gfx;
mod lru;

pub use dds::{DecodedImage, decode_dds};
pub use gfx::{GfxSprite, parse_gfx};
pub use lru::Lru;

use egui::{ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// How many textures stay loaded.
pub const TEXTURE_CAPACITY: usize = 512;
const IMAGE_EXTENSIONS: [&str; 3] = ["dds", "png", "tga"];

/// Decodes `.dds`, `.png` or `.tga` bytes (`ext` is a hint; DDS is also
/// recognised by its magic bytes).
pub fn decode_image(bytes: &[u8], ext: &str) -> Result<DecodedImage, String> {
    if bytes.starts_with(b"DDS ") || ext.eq_ignore_ascii_case("dds") {
        return decode_dds(bytes);
    }
    let format = if bytes.starts_with(b"\x89PNG") || ext.eq_ignore_ascii_case("png") {
        image::ImageFormat::Png
    } else if ext.eq_ignore_ascii_case("tga") {
        image::ImageFormat::Tga
    } else {
        return Err(format!("unsupported image type `.{ext}`"));
    };
    let img = image::load_from_memory_with_format(bytes, format)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    Ok(DecodedImage {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

/// Where a sprite's texture lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteDef {
    pub name: String,
    /// Absolute path of the texture file.
    pub texture: PathBuf,
    pub frames: u32,
    /// From the mod's build output rather than the game.
    pub from_mod: bool,
}

pub struct SpriteCache {
    game_dir: Option<PathBuf>,
    project_root: PathBuf,
    index: Option<HashMap<String, SpriteDef>>,
    textures: Lru<String, TextureHandle>,
    missing: HashMap<String, String>,
    placeholder: Option<TextureHandle>,
}

fn looks_like_path(s: &str) -> bool {
    s.contains('/')
        || s.contains('\\')
        || Path::new(s)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

fn gfx_files(interface: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(interface)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gfx")))
        .collect();
    files.sort();
    files
}

/// Mod folders in the build output: `<root>/target/<variant>/<mod>/`.
fn mod_output_dirs(project_root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let Ok(variants) = std::fs::read_dir(project_root.join("target")) else {
        return dirs;
    };
    for variant in variants.flatten() {
        for m in std::fs::read_dir(variant.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if m.path().join("interface").is_dir() {
                dirs.push(m.path());
            }
        }
    }
    dirs.sort();
    dirs
}

/// The file itself, or the same path with another image extension (gfx
/// files often name a `.tga` that ships as `.dds`).
fn existing_image(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    IMAGE_EXTENSIONS
        .iter()
        .map(|e| path.with_extension(e))
        .find(|p| p.is_file())
}

impl SpriteCache {
    pub fn new(game_dir: Option<PathBuf>, project_root: PathBuf) -> Self {
        SpriteCache {
            game_dir,
            project_root,
            index: None,
            textures: Lru::new(TEXTURE_CAPACITY),
            missing: HashMap::new(),
            placeholder: None,
        }
    }

    pub fn game_dir(&self) -> Option<&Path> {
        self.game_dir.as_deref()
    }

    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Changes the game folder (Settings) and forgets everything loaded.
    pub fn set_game_dir(&mut self, game_dir: Option<PathBuf>) {
        self.game_dir = game_dir;
        self.refresh();
    }

    /// Forgets the sprite index and textures; call after a build so new
    /// mod sprites appear.
    pub fn refresh(&mut self) {
        self.index = None;
        self.textures.clear();
        self.missing.clear();
    }

    fn index(&mut self) -> &HashMap<String, SpriteDef> {
        if self.index.is_none() {
            let mut index = HashMap::new();
            let mut roots: Vec<(PathBuf, bool)> = Vec::new();
            if let Some(game) = &self.game_dir {
                roots.push((game.clone(), false));
            }
            roots.extend(
                mod_output_dirs(&self.project_root)
                    .into_iter()
                    .map(|d| (d, true)),
            );
            for (root, from_mod) in roots {
                for file in gfx_files(&root.join("interface")) {
                    let Ok(bytes) = std::fs::read(&file) else {
                        continue;
                    };
                    let text = String::from_utf8_lossy(&bytes);
                    for s in parse_gfx(&text) {
                        index.insert(
                            s.name.clone(),
                            SpriteDef {
                                name: s.name,
                                texture: root.join(&s.texture_file),
                                frames: s.frames,
                                from_mod,
                            },
                        );
                    }
                }
            }
            self.index = Some(index);
        }
        self.index.as_ref().expect("index was just built")
    }

    /// Number of known sprite names (game + mod).
    pub fn sprite_count(&mut self) -> usize {
        self.index().len()
    }

    /// Sorted sprite names starting with `prefix` (for icon pickers, e.g.
    /// `"GFX_goal_"`).
    pub fn sprite_names(&mut self, prefix: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .index()
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        names.sort();
        names
    }

    /// Where `sprite` (a GFX name or an image path relative to the project
    /// or game folder) would be loaded from.
    pub fn resolve(&mut self, sprite: &str) -> Option<SpriteDef> {
        if looks_like_path(sprite) {
            let rel = sprite.replace('\\', "/");
            let mut candidates = vec![self.project_root.join(&rel)];
            if let Some(game) = &self.game_dir {
                candidates.push(game.join(&rel));
            }
            if let Some(texture) = candidates.iter().find_map(|p| existing_image(p)) {
                return Some(SpriteDef {
                    name: sprite.to_owned(),
                    texture,
                    frames: 1,
                    from_mod: false,
                });
            }
            // Some sprite names end in `.dds`; fall through to the index.
        }
        self.index().get(sprite).cloned()
    }

    /// The texture for a GFX sprite name or image path; the placeholder if it
    /// cannot be found or decoded.
    pub fn texture(&mut self, ctx: &egui::Context, sprite: &str) -> egui::TextureHandle {
        if let Some(t) = self.textures.get(&sprite.to_owned()) {
            return t.clone();
        }
        if self.missing.contains_key(sprite) {
            return self.placeholder(ctx);
        }
        match self.load(sprite) {
            Ok(img) => {
                let color = ColorImage::from_rgba_unmultiplied(
                    [img.width as usize, img.height as usize],
                    &img.rgba,
                );
                let handle =
                    ctx.load_texture(format!("sprite:{sprite}"), color, TextureOptions::LINEAR);
                self.textures.insert(sprite.to_owned(), handle.clone());
                handle
            }
            Err(reason) => {
                self.missing.insert(sprite.to_owned(), reason);
                self.placeholder(ctx)
            }
        }
    }

    fn load(&mut self, sprite: &str) -> Result<DecodedImage, String> {
        let def = self.resolve(sprite).ok_or_else(|| {
            if self.game_dir.is_none() && !looks_like_path(sprite) {
                format!("`{sprite}` not found (no game folder set)")
            } else {
                format!("`{sprite}` not found")
            }
        })?;
        let path = existing_image(&def.texture)
            .ok_or_else(|| format!("texture {} does not exist", def.texture.display()))?;
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let img = decode_image(&bytes, ext).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(img.first_frame(def.frames))
    }

    /// True once `sprite` was requested and could not be shown.
    pub fn is_missing(&self, sprite: &str) -> bool {
        self.missing.contains_key(sprite)
    }

    /// Why `sprite` shows the placeholder.
    pub fn missing_reason(&self, sprite: &str) -> Option<&str> {
        self.missing.get(sprite).map(String::as_str)
    }

    /// The shared placeholder texture (a neutral hatched tile that reads
    /// as "no image" in either theme).
    pub fn placeholder(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        self.placeholder
            .get_or_insert_with(|| {
                ctx.load_texture(
                    "sprite:placeholder",
                    placeholder_image(),
                    TextureOptions::LINEAR,
                )
            })
            .clone()
    }
}

/// 64×64: translucent grey tile, light border, sparse diagonal hatching.
pub fn placeholder_image() -> ColorImage {
    const N: usize = 64;
    let mut pixels = Vec::with_capacity(N * N);
    for y in 0..N {
        for x in 0..N {
            let border = x < 2 || y < 2 || x >= N - 2 || y >= N - 2;
            let hatch = (x + y) % 12 < 2;
            let a = if border {
                150
            } else if hatch {
                70
            } else {
                34
            };
            pixels.push(egui::Color32::from_white_alpha(a));
        }
    }
    ColorImage::new([N, N], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_dds(path: &Path, w: u32, h: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 255]));
        fs::write(
            path,
            march_assets::dds::encode_dds(&img, march_assets::dds::DdsFormat::Bgra8),
        )
        .unwrap();
    }

    fn write_gfx(dir: &Path, file: &str, body: &str) {
        fs::create_dir_all(dir.join("interface")).unwrap();
        fs::write(
            dir.join("interface").join(file),
            format!("spriteTypes = {{ {body} }}"),
        )
        .unwrap();
    }

    #[test]
    fn missing_sprite_uses_placeholder() {
        let root = tempfile::tempdir().unwrap();
        let mut cache = SpriteCache::new(None, root.path().to_path_buf());
        let ctx = egui::Context::default();
        let tex = cache.texture(&ctx, "GFX_goal_does_not_exist");
        let placeholder = cache.placeholder(&ctx);
        assert_eq!(tex.id(), placeholder.id());
        assert_eq!(tex.size(), [64, 64]);
        assert!(cache.is_missing("GFX_goal_does_not_exist"));
        assert!(
            cache
                .missing_reason("GFX_goal_does_not_exist")
                .unwrap()
                .contains("no game folder")
        );
        // A path that does not exist, and a game dir that does not exist.
        let mut cache = SpriteCache::new(
            Some(root.path().join("no-such-game")),
            root.path().to_path_buf(),
        );
        assert_eq!(
            cache.texture(&ctx, "icons/nope.png").id(),
            cache.placeholder(&ctx).id()
        );
        assert_eq!(
            cache.texture(&ctx, "GFX_x").id(),
            cache.placeholder(&ctx).id()
        );
        assert_eq!(cache.sprite_count(), 0);
    }

    #[test]
    fn sprite_from_game_install_loads() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        write_gfx(
            &game,
            "goals.gfx",
            r#"spriteType = { name = "GFX_goal_x" texturefile = "gfx/goals/x.dds" }"#,
        );
        write_dds(&game.join("gfx/goals/x.dds"), 20, 10);
        let mut cache = SpriteCache::new(Some(game), dir.path().join("project"));
        let ctx = egui::Context::default();
        let tex = cache.texture(&ctx, "GFX_goal_x");
        assert_eq!(tex.size(), [20, 10]);
        assert_ne!(tex.id(), cache.placeholder(&ctx).id());
        assert!(!cache.is_missing("GFX_goal_x"));
        // Cached: same texture again.
        assert_eq!(cache.texture(&ctx, "GFX_goal_x").id(), tex.id());
        assert_eq!(cache.sprite_names("GFX_goal_"), ["GFX_goal_x"]);
    }

    #[test]
    fn mod_output_overrides_game_sprite() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        let project = dir.path().join("project");
        write_gfx(
            &game,
            "goals.gfx",
            r#"spriteType = { name = "GFX_goal_x" texturefile = "gfx/x.dds" }"#,
        );
        write_dds(&game.join("gfx/x.dds"), 4, 4);
        let mod_dir = project.join("target/default/my_mod");
        write_gfx(
            &mod_dir,
            "my_mod_icons.gfx",
            r#"spriteType = { name = "GFX_goal_x" texturefile = "gfx/m.dds" } spriteType = { name = "GFX_my_mod__tank" texturefile = "gfx/t.tga" }"#,
        );
        write_dds(&mod_dir.join("gfx/m.dds"), 8, 8);
        // Named .tga in the gfx file, shipped as .dds.
        write_dds(&mod_dir.join("gfx/t.dds"), 6, 6);
        let mut cache = SpriteCache::new(Some(game), project);
        let ctx = egui::Context::default();
        assert_eq!(cache.texture(&ctx, "GFX_goal_x").size(), [8, 8]);
        assert!(cache.resolve("GFX_goal_x").unwrap().from_mod);
        assert_eq!(cache.texture(&ctx, "GFX_my_mod__tank").size(), [6, 6]);
    }

    #[test]
    fn image_path_loads_directly() {
        let dir = tempfile::tempdir().unwrap();
        let icons = dir.path().join("icons");
        fs::create_dir_all(&icons).unwrap();
        let png = image::RgbaImage::from_pixel(5, 7, image::Rgba([1, 2, 3, 255]));
        png.save(icons.join("tank.png")).unwrap();
        let mut cache = SpriteCache::new(None, dir.path().to_path_buf());
        let ctx = egui::Context::default();
        assert_eq!(cache.texture(&ctx, "icons/tank.png").size(), [5, 7]);
        assert!(cache.resolve("icons\\tank.png").is_some());
    }

    #[test]
    fn multi_frame_sprite_shows_first_frame() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        write_gfx(
            &game,
            "a.gfx",
            r#"spriteType = { name = "GFX_strip" texturefile = "gfx/s.dds" noOfFrames = 4 }"#,
        );
        write_dds(&game.join("gfx/s.dds"), 40, 10);
        let mut cache = SpriteCache::new(Some(game), dir.path().join("p"));
        let ctx = egui::Context::default();
        assert_eq!(cache.texture(&ctx, "GFX_strip").size(), [10, 10]);
    }

    #[test]
    fn corrupt_texture_uses_placeholder_with_reason() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        write_gfx(
            &game,
            "a.gfx",
            r#"spriteType = { name = "GFX_bad" texturefile = "gfx/bad.dds" }"#,
        );
        fs::create_dir_all(game.join("gfx")).unwrap();
        fs::write(game.join("gfx/bad.dds"), b"DDS garbage").unwrap();
        let mut cache = SpriteCache::new(Some(game), dir.path().join("p"));
        let ctx = egui::Context::default();
        assert_eq!(
            cache.texture(&ctx, "GFX_bad").id(),
            cache.placeholder(&ctx).id()
        );
        assert!(cache.missing_reason("GFX_bad").unwrap().contains("bad.dds"));
    }

    /// Run with `cargo test -p march-studio-ui -- --ignored real_game`.
    #[test]
    #[ignore = "needs a local HOI4 install"]
    fn real_game_goal_icons_decode() {
        let home = std::env::var_os("HOME").expect("HOME");
        let game =
            PathBuf::from(home).join(".local/share/Steam/steamapps/common/Hearts of Iron IV");
        assert!(game.is_dir(), "no game at {}", game.display());
        let mut cache = SpriteCache::new(Some(game), std::env::temp_dir());
        let t = std::time::Instant::now();
        let count = cache.sprite_count();
        eprintln!("indexed {count} sprites in {:?}", t.elapsed());
        assert!(count > 1000);
        let ctx = egui::Context::default();
        let names = cache.sprite_names("GFX_goal_generic_");
        assert!(names.len() > 20, "{names:?}");
        let t = std::time::Instant::now();
        let mut failed = Vec::new();
        for n in &names {
            let tex = cache.texture(&ctx, n);
            if cache.is_missing(n) {
                failed.push((n.clone(), cache.missing_reason(n).unwrap().to_owned()));
            } else {
                assert!(tex.size()[0] > 10);
            }
        }
        eprintln!("decoded {} goal icons in {:?}", names.len(), t.elapsed());
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// Decodes every sprite of the game and reports what fails.
    #[test]
    #[ignore = "needs a local HOI4 install; slow"]
    fn real_game_all_sprites_report() {
        let home = std::env::var_os("HOME").expect("HOME");
        let game =
            PathBuf::from(home).join(".local/share/Steam/steamapps/common/Hearts of Iron IV");
        let mut cache = SpriteCache::new(Some(game), std::env::temp_dir());
        let names = cache.sprite_names("");
        let mut reasons: HashMap<String, usize> = HashMap::new();
        let mut failed = 0;
        for n in &names {
            if let Err(e) = cache.load(n) {
                failed += 1;
                let key = e.rsplit(": ").next().unwrap_or(&e).to_owned();
                let key = if key.contains("not exist") {
                    "missing file".to_owned()
                } else {
                    key
                };
                *reasons.entry(key).or_default() += 1;
            }
        }
        eprintln!("{failed}/{} failed: {reasons:#?}", names.len());
        let decode_errors: usize = reasons
            .iter()
            .filter(|(k, _)| k.as_str() != "missing file")
            .map(|(_, v)| v)
            .sum();
        assert!(decode_errors * 100 < names.len(), "{reasons:#?}");
    }
}
