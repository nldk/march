//! A fake Studio for the canvas: fixed check output, records edits.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use march_edit::{DeclInfo, EditError, EditOp};
use march_gamepack::GamePack;
use march_sema::CheckOutput;
use march_studio_focus::{FocusHost, IconSource};
use march_studio_ui::{Selection, ThemeKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct FakeHost {
    pub pack: Arc<dyn GamePack>,
    pub out: Arc<CheckOutput>,
    pub decls: Vec<DeclInfo>,
    pub applied: Vec<EditOp>,
    pub selection: Selection,
    pub theme: ThemeKind,
    pub errors: Vec<String>,
    pub icons: GameIcons,
    /// Refuse every edit (a broken file).
    pub refuse: bool,
}

impl FakeHost {
    pub fn new(text: &str) -> FakeHost {
        let pack = super::pack();
        let out = super::check(&pack, text);
        let decls = super::decls(&out, text);
        FakeHost {
            pack: Arc::new(pack),
            out: Arc::new(out),
            decls,
            applied: Vec::new(),
            selection: Selection::None,
            theme: ThemeKind::Wartime,
            errors: Vec::new(),
            icons: GameIcons::default(),
            refuse: false,
        }
    }
}

impl FocusHost for FakeHost {
    fn pack(&self) -> Arc<dyn GamePack> {
        self.pack.clone()
    }
    fn latest_check(&self) -> Option<(u64, Arc<CheckOutput>)> {
        Some((1, self.out.clone()))
    }
    fn decls(&self) -> Vec<DeclInfo> {
        self.decls.clone()
    }
    fn doc_version(&self, _file: &Path) -> Option<u64> {
        Some(self.applied.len() as u64 + 1)
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        if self.refuse {
            return Err(EditError::Broken {
                file: "src/main.march".into(),
                message: "expected `}`".into(),
            });
        }
        self.applied.push(op);
        Ok(())
    }
    fn request_check(&mut self) {}
    fn selection(&self) -> Selection {
        self.selection.clone()
    }
    fn set_selection(&mut self, selection: Selection) {
        self.selection = selection;
    }
    fn theme(&self) -> ThemeKind {
        self.theme
    }
    fn icons(&mut self) -> &mut dyn IconSource {
        &mut self.icons
    }
    fn error(&mut self, message: String) {
        self.errors.push(message);
    }
}

/// Focus icons straight from an installed game's `gfx/interface/goals`
/// (uncompressed 32-bit DDS only), for screenshots; stands in for the
/// Studio's sprite cache.
#[derive(Default)]
pub struct GameIcons {
    pub dir: Option<PathBuf>,
    cache: HashMap<String, Option<TextureHandle>>,
}

impl GameIcons {
    pub fn from_install() -> GameIcons {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let dir = std::env::var_os("MARCH_GAME_DIR")
            .map(PathBuf::from)
            .into_iter()
            .chain([home.join(".local/share/Steam/steamapps/common/Hearts of Iron IV")])
            .map(|g| g.join("gfx/interface/goals"))
            .find(|d| d.is_dir());
        GameIcons {
            dir,
            cache: HashMap::new(),
        }
    }
}

/// Decodes an uncompressed 32-bit DDS (the format of vanilla goal icons).
fn decode_dds(bytes: &[u8]) -> Option<ColorImage> {
    let u32_at = |o: usize| -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(o..o + 4)?.try_into().ok()?))
    };
    if bytes.get(0..4)? != b"DDS " {
        return None;
    }
    let (h, w) = (u32_at(12)? as usize, u32_at(16)? as usize);
    let bits = u32_at(88)?;
    if bits != 32 {
        return None;
    }
    let masks = [u32_at(92)?, u32_at(96)?, u32_at(100)?, u32_at(104)?];
    let chan = |px: u32, m: u32| -> u8 {
        if m == 0 {
            return 255;
        }
        ((px & m) >> m.trailing_zeros()) as u8
    };
    let data = bytes.get(128..128 + w * h * 4)?;
    let pixels = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            let px = u32::from_le_bytes(*c);
            egui::Color32::from_rgba_unmultiplied(
                chan(px, masks[0]),
                chan(px, masks[1]),
                chan(px, masks[2]),
                chan(px, masks[3]),
            )
        })
        .collect();
    Some(ColorImage::new([w, h], pixels))
}

impl IconSource for GameIcons {
    fn icon(&mut self, ctx: &Context, sprite: &str) -> Option<TextureHandle> {
        let dir = self.dir.clone()?;
        self.cache
            .entry(sprite.to_string())
            .or_insert_with(|| {
                let name = sprite.strip_prefix("GFX_").unwrap_or(sprite);
                let bytes = std::fs::read(dir.join(format!("{name}.dds"))).ok()?;
                let img = decode_dds(&bytes)?;
                Some(ctx.load_texture(sprite, img, TextureOptions::LINEAR))
            })
            .clone()
    }
}
