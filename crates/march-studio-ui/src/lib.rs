//! Theme, fonts, icons, widgets and the shared studio context for MARCH Studio.
//! Interfaces pinned by docs/superpowers/plans/2026-12-01-march-studio-part1.md (Task 0).

use std::path::PathBuf;

pub mod widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Wartime,
    Slate,
}

pub struct Theme {
    pub kind: ThemeKind,
}

impl Theme {
    pub fn get(kind: ThemeKind) -> Theme {
        Theme { kind }
    }
    pub fn apply(&self, _ctx: &egui::Context) {
        todo!("track 2")
    }
}

pub fn install_fonts(_ctx: &egui::Context) {
    todo!("track 2")
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    None,
    Decl(march_edit::DeclPath),
    File(PathBuf),
}

pub struct SpriteCache {
    pub game_dir: Option<PathBuf>,
    pub project_root: PathBuf,
}

impl SpriteCache {
    pub fn new(game_dir: Option<PathBuf>, project_root: PathBuf) -> Self {
        SpriteCache {
            game_dir,
            project_root,
        }
    }
    pub fn texture(&mut self, _ctx: &egui::Context, _sprite: &str) -> egui::TextureHandle {
        todo!("track 2")
    }
}

#[derive(Default)]
pub struct Toasts;

impl Toasts {
    pub fn info(&mut self, _msg: impl Into<String>) {
        todo!("track 2")
    }
    pub fn error(&mut self, _msg: impl Into<String>) {
        todo!("track 2")
    }
    pub fn ui(&mut self, _ctx: &egui::Context) {
        todo!("track 2")
    }
}

pub struct StudioCtx<'a> {
    pub ws: &'a mut march_edit::Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
}
