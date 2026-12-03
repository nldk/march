//! What panels ask the app to do. Panels only read state while drawing and
//! queue actions; the app applies them after the frame's UI.

use crate::jobs::JobKind;
use crate::layout::SceneTab;
use march_edit::{DeclPath, EditOp};
use march_studio_ui::Selection;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Select(Selection),
    /// Open (or focus) an editor tab.
    Open(SceneTab),
    /// Open (or focus) the Map tab.
    OpenMap,
    /// Select a state, province or country and show it on the Map tab.
    ShowOnMap(Selection),
    /// Open the declaration in its editor (focus tree, event, or code).
    OpenDecl(DeclPath),
    /// Open country `tag`'s starting position in the setup editor (its
    /// `setup` declaration, or a new one written on the first edit).
    EditSetup(String),
    /// Open a file's code tab with the cursor at a byte offset.
    GoTo {
        file: PathBuf,
        offset: u32,
    },
    Edit(EditOp),
    /// Ask for a name, then add a declaration from a template.
    NewDecl {
        keyword: String,
        noun: String,
        template: String,
        file: PathBuf,
    },
    /// Ask for a name, then add a declaration inside `parent` (a decision
    /// in a decision category).
    NewChild {
        parent: DeclPath,
        keyword: String,
        noun: String,
        template: String,
    },
    Save(PathBuf),
    /// Save the file of the active editor (or the selection).
    SaveCurrent,
    SaveAll,
    Undo,
    Redo,
    Run(JobKind),
    StopWatching,
    OpenProject(PathBuf),
    /// Remove a project from the recent list.
    ForgetRecent(PathBuf),
    CloseProject,
    /// Read the project again from disk (sources, mod.toml, game data);
    /// asks first when files have unsaved changes.
    ReloadProject,
    ShowNewProject,
    ShowOpenProject,
    ShowSettings,
    ResetLayout,
    /// Open a file or folder with the system's default program.
    OpenExternal(PathBuf),
    /// Rewrite `[mod]` values in mod.toml (form in the Project panel).
    WriteManifest {
        name: String,
        version: String,
        game_version: String,
    },
}
