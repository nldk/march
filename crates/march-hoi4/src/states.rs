//! Hook "setup" (packs/hoi4/lib/setup.march): setups (`setup BEL { … }`,
//! `setup State(6) { … }`, lowered by crate::setup) and, Studio part 5,
//! a state setup's `provinces += / -=`, new states (`state Kempen { … }`)
//! and province changes (`province Province(6446) { terrain = forest }`).
//! They share one hook because province membership is decided for the
//! whole build at once: one [`crate::states_layout::StateLayout`], checked
//! in `check_all` and written by `lower_all` (crate::states_lower).

use crate::states_layout::{MapFacts, resolve};
use march_diagnostics::Diagnostic;
use march_gamepack::{GameData, LoweringHook};
use march_ir::ir::{BuildContext, EntryOp, FilePatch, IrBlock, IrDecl, IrLoc, PatchTarget};
use march_ir::{LoweringInput, LoweringOutput};
use march_map::{ProvinceId, ProvinceKind, StateId};
use std::collections::{BTreeMap, BTreeSet};

/// `provinces = [...]` in a game state's setup, or `provinces` inside
/// `at` / `withDlc` (a state's provinces are not history).
pub(crate) const PROVINCES_ASSIGN: &str = "E1397";
/// `setup State(n)` of one of the mod's new states.
pub(crate) const NEW_STATE_SETUP: &str = "E1398";

pub(crate) struct StatesHook;

impl LoweringHook for StatesHook {
    /// The setup writes its own localisation keys; a new state writes
    /// `STATE_<id>` (in `lower_all`).
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        crate::setup::SetupHook.lint(input)
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        let state_setup = decl.generated_id.bytes().all(|b| b.is_ascii_digit());
        match decl.construct.as_str() {
            "setup" if !state_setup => crate::setup::SetupHook.lower(input),
            "setup" => {
                let mut errors = Vec::new();
                let new = input
                    .build
                    .game_object("State", &decl.generated_id)
                    .is_some_and(|o| o.contains_key("mod_object"));
                if new {
                    return Err(vec![Diagnostic::error(
                        NEW_STATE_SETUP,
                        format!(
                            "state {} is one of the mod's new states: its setup goes in its `state` declaration",
                            decl.generated_id
                        ),
                        decl.span,
                    )]);
                }
                provinces_ops(decl, true, &mut errors);
                if !errors.is_empty() {
                    return Err(errors);
                }
                crate::setup::SetupHook.lower(input)
            }
            "state" => {
                let mut errors = Vec::new();
                for child in &decl.children {
                    provinces_ops(child, false, &mut errors);
                }
                if !errors.is_empty() {
                    return Err(errors);
                }
                Ok(LoweringOutput::default())
            }
            _ => Ok(LoweringOutput::default()),
        }
    }

    /// The layout's checks (E1390–E1396, E1399, E1323, E1324, W1390–W1393), on the map as the
    /// build sees the game files; without an install, the checks that need
    /// no map.
    fn check_all(&self, decls: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
        if !touches_layout(decls) {
            return Vec::new();
        }
        let map = MapFacts::cached(&build.game_files);
        let empty = MapFacts::default();
        resolve(map.as_deref().unwrap_or(&empty), decls).1
    }

    /// Changed game states (patches), new state files with `STATE_<id>`,
    /// and the map files that follow; nothing when the layout has errors
    /// (`check_all` reported them). Without an install, one empty patch of
    /// a map file per declaration, which the build reports as E0909.
    fn lower_all(
        &self,
        decls: &[(&IrDecl, &[IrLoc])],
        mod_id: &str,
        build: &BuildContext,
    ) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let tops: Vec<&IrDecl> = decls.iter().map(|(d, _)| *d).collect();
        if !touches_layout(&tops) {
            return Ok(LoweringOutput::default());
        }
        let Some(map) = MapFacts::cached(&build.game_files) else {
            // No install: a change to the game's files the build reports
            // (E0909), as it does for setups; checking alone is fine.
            return Ok(LoweringOutput {
                patches: tops
                    .iter()
                    .filter(|d| touches_layout(std::slice::from_ref(d)))
                    .map(|d| FilePatch {
                        target: PatchTarget::File(
                            if d.construct == "province" {
                                "map/definition.csv"
                            } else {
                                "map/buildings.txt"
                            }
                            .into(),
                        ),
                        steps: Vec::new(),
                        span: d.span,
                    })
                    .collect(),
                ..LoweringOutput::default()
            });
        };
        let (layout, diags) = resolve(&map, &tops);
        if diags
            .iter()
            .any(|d| d.severity == march_diagnostics::Severity::Error)
        {
            return Ok(LoweringOutput::default());
        }
        crate::states_lower::lower_layout(decls, mod_id, build, &map, &layout)
    }
}

/// Whether the declarations change provinces or terrain at all.
pub(crate) fn touches_layout(decls: &[&IrDecl]) -> bool {
    decls.iter().any(|d| match d.construct.as_str() {
        "state" | "province" => true,
        "setup" => d.blocks.contains_key("provinces") || d.fields.contains_key("provinces"),
        _ => false,
    })
}

/// E1397: in a game state's setup `provinces` takes only `+=` / `-=`; in
/// a section (`at`, `withDlc`) it is not allowed at all.
fn provinces_ops(decl: &IrDecl, top: bool, errors: &mut Vec<Diagnostic>) {
    if let Some(IrBlock::Entries(entries)) = decl.blocks.get("provinces") {
        for e in entries {
            if !top {
                errors.push(Diagnostic::error(
                    PROVINCES_ASSIGN,
                    "a state's provinces are not history: change them outside `at` / `withDlc`",
                    e.span,
                ));
            } else if e.op == EntryOp::Set {
                errors.push(
                    Diagnostic::error(
                        PROVINCES_ASSIGN,
                        "a game state's provinces are changed with `provinces += [...]` (moved in) and `provinces -= [...]` (moved out), not replaced",
                        e.span,
                    )
                    .with_help(
                        "the game needs every state number, so a game state keeps at least one province; a province listed with `+=` leaves the state it was in",
                    ),
                );
            }
        }
    }
    if let Some(f) = decl.fields.get("provinces") {
        errors.push(Diagnostic::error(
            PROVINCES_ASSIGN,
            if top {
                "a game state's provinces are changed with `provinces += [...]` and `provinces -= [...]`, not replaced"
            } else {
                "a state's provinces are not history: change them outside `at` / `withDlc`"
            },
            f.span,
        ));
    }
    for child in &decl.children {
        if matches!(child.construct.as_str(), "at" | "withDlc" | "withoutDlc") {
            provinces_ops(child, false, errors);
        }
    }
}

/// The game data after the state layout (`GamePack::game_after_declarations`),
/// for compile-time reads: each province's `state` is the state it ends
/// in, and each changed or new state's `coastal` and `continent` follow
/// its provinces (as `crate::game` derives them). Read from the game
/// data alone (its provinces' `state` and `lake`), without the map;
/// `None` when nothing moves.
pub(crate) fn game_after(game: &GameData, decls: &[&IrDecl]) -> Option<GameData> {
    if !touches_layout(decls) {
        return None;
    }
    let mut map = MapFacts::default();
    // Per province: lake, coastal, continent.
    let mut info: BTreeMap<ProvinceId, (bool, bool, Option<String>)> = BTreeMap::new();
    for o in game.objects.get("Province")? {
        let Ok(p) = o.id.parse::<ProvinceId>() else {
            continue;
        };
        let yes = |k: &str| o.props.get(k).is_some_and(|v| v == "yes");
        map.kinds.insert(
            p,
            if yes("lake") {
                ProvinceKind::Lake
            } else {
                ProvinceKind::Land
            },
        );
        if let Some(s) = o.props.get("state").and_then(|s| s.parse().ok()) {
            map.states.entry(s).or_default().push(p);
        }
        info.insert(
            p,
            (
                yes("lake"),
                yes("coastal"),
                o.props.get("continent").cloned(),
            ),
        );
    }
    let (layout, _) = resolve(&map, decls);
    if layout.changed.is_empty() && layout.new_states.is_empty() {
        return None;
    }
    let mut game = game.clone();
    for o in game.objects.get_mut("Province").into_iter().flatten() {
        let Ok(p) = o.id.parse::<ProvinceId>() else {
            continue;
        };
        match layout.state_of.get(&p) {
            Some(s) => {
                o.props.insert("state".to_owned(), s.to_string());
            }
            None => {
                o.props.remove("state");
            }
        }
    }
    let touched: BTreeSet<StateId> = layout
        .changed
        .iter()
        .copied()
        .chain(layout.new_states.iter().map(|n| n.id))
        .collect();
    for s in game.objects.get_mut("State").into_iter().flatten() {
        let Some(id) =
            s.id.parse::<StateId>()
                .ok()
                .filter(|id| touched.contains(id))
        else {
            continue;
        };
        let land: Vec<&(bool, bool, Option<String>)> = layout
            .provinces_of(&map, id)
            .iter()
            .filter_map(|p| info.get(p))
            .filter(|i| !i.0)
            .collect();
        if !land.is_empty() {
            let coastal = land.iter().any(|i| i.1);
            s.props.insert("coastal".to_owned(), yes_no(coastal));
            match land.iter().find_map(|i| i.2.clone()) {
                Some(c) => s.props.insert("continent".to_owned(), c),
                None => s.props.remove("continent"),
            };
        }
        s.props
            .entry("coastal".to_owned())
            .or_insert_with(|| yes_no(false));
    }
    Some(game)
}

fn yes_no(b: bool) -> String {
    if b { "yes" } else { "no" }.to_owned()
}
