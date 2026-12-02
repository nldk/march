//! Hook "setup": a country's starting position or a state's setup
//! (packs/hoi4/lib/setup.march) as changes on top of the game's own
//! history file ([`march_ir::ir::FilePatch`]); the build applies them to
//! the file as it stands in the install (and the variant's mods).
//!
//! At the top of a setup a change is a [`PatchOp`] (`Set` replaces the
//! game's value in every DLC branch and carries past the game's later
//! re-sets; `+=` adds unconditionally; `-=` removes everywhere). Inside
//! `at <date> { … }` and `withDlc` / `withoutDlc` the same entries become
//! plain history effects: a date block after the game's blocks of that
//! date, or a `has_dlc` `if`.
//!
//! Country file: `capital`, `set_stability`, `set_war_support`,
//! `set_research_slots`, `set_convoys`, `set_politics`, `set_popularities`,
//! `recruit_character` / `promote_character`, `add_ideas`,
//! `set_technology`, `set_country_flag`, `set_variable`, `give_guarantee`,
//! `set_autonomy`, `create_faction_from_template` / `add_to_faction`,
//! `add_opinion_modifier` (a number: with a static modifier in
//! `common/opinion_modifiers/<mod>_setup_opinions.txt`; an opinion
//! modifier: that one, or `remove_opinion_modifier` for `-=`). Links where the
//! country is the junior side are effects of the other country in this
//! country's file (`FRA = { add_to_faction = BEL }`).
//!
//! State file: `state = { manpower state_category resources history = {
//! owner controller add_core_of add_claim_by buildings victory_points } }`.
//!
//! The `army` child is lowered by the army hook (part 4 track C), not here.

use crate::util::{block, ctx, ident, kv};
use march_codegen::lower_arg;
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::LoweringHook;
use march_ir::ir::{
    EntryOp, FilePatch, IrArg, IrBlock, IrDecl, IrEntry, IrLoc, OutputFile, PatchStep, PatchTarget,
};
use march_ir::{LoweringInput, LoweringOutput};
use march_pdx::patch::PatchOp;
use march_pdx::{Fixed, PdxNode, PdxValue};

/// Hook-level setup errors (a change the game's files cannot express).
pub(crate) const SETUP_ERROR: &str = "E1322";

pub(crate) struct SetupHook;

impl LoweringHook for SetupHook {
    /// The setup writes its own localisation keys (a faction's name).
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        // `setup State(6)` has the state id as its generated id.
        let state =
            !decl.generated_id.is_empty() && decl.generated_id.chars().all(|c| c.is_ascii_digit());
        let mut l = Lowering {
            mod_id: &input.mod_id,
            checker_loc: &input.loc,
            tag: decl.generated_id.clone(),
            state,
            steps: Vec::new(),
            opinions: Vec::new(),
            loc: Vec::new(),
            errors: Vec::new(),
        };
        let mut top = Emit::Patch { from: None };
        l.decl(decl, &mut top);
        if !l.errors.is_empty() {
            return Err(l.errors);
        }
        let target = if state {
            PatchTarget::State(decl.generated_id.parse().unwrap_or(0))
        } else {
            PatchTarget::Country(decl.generated_id.clone())
        };
        let mut files = Vec::new();
        let mut steps = l.steps;
        // The starting army (track C, crates/march-hoi4/src/army/setup.rs):
        // its OOB files and its changes to the same country file.
        if !state {
            let armies = crate::army::setup_armies(input, &decl.generated_id)?;
            files.extend(armies.files);
            steps.extend(armies.steps);
        }
        if !l.opinions.is_empty() {
            files.push(OutputFile {
                path: format!(
                    "common/opinion_modifiers/{}_setup_opinions.txt",
                    input.mod_id
                ),
                nodes: vec![block("opinion_modifiers", l.opinions)],
            });
        }
        Ok(LoweringOutput {
            files,
            loc: l.loc,
            // A setup that changes nothing in the file (only new files)
            // leaves it alone.
            patches: if steps.is_empty() {
                Vec::new()
            } else {
                vec![FilePatch {
                    target,
                    steps,
                    span: decl.span,
                }]
            },
        })
    }

    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        let id = input.decl.generated_id.as_str();
        if id.is_empty() || id.bytes().all(|b| b.is_ascii_digit()) {
            return Vec::new();
        }
        crate::army::setup_armies(input, id)
            .map(|a| a.warnings)
            .unwrap_or_default()
    }
}

/// Where the entries of one declaration (or section) go.
enum Emit {
    /// Patch ops on the file; `from`: the date of an enclosing `at` (for
    /// carry-forward), `None` at the start.
    Patch { from: Option<String> },
    /// Plain history effects (inside `at` / `withDlc`).
    Effects(Vec<PdxNode>),
}

struct Lowering<'a> {
    mod_id: &'a str,
    /// The checker's localisation (String fields are keys into it).
    checker_loc: &'a [IrLoc],
    /// The country tag or state id.
    tag: String,
    state: bool,
    steps: Vec<PatchStep>,
    opinions: Vec<PdxNode>,
    loc: Vec<IrLoc>,
    errors: Vec<Diagnostic>,
}

/// Which block of the file a change is in.
#[derive(Clone, Copy, PartialEq)]
enum In {
    /// The top of a country file, or a state's `history`.
    History,
    /// A state's `state = { … }` block (manpower, category, resources).
    State,
}

fn value(arg: &IrArg) -> PdxValue {
    lower_arg(arg, &ctx())
}

fn text_of(v: &PdxValue) -> String {
    march_codegen::key_text(v)
}

/// The items of a list value (`spirits = [A, B]`).
fn list_items(arg: &IrArg) -> Vec<PdxValue> {
    match value(arg) {
        PdxValue::Block(nodes) => nodes.into_iter().map(|n| n.value).collect(),
        v => vec![v],
    }
}

/// `0.6` (a Percent) → `60` as `set_popularities` takes it.
fn percent_points(v: &PdxValue) -> PdxValue {
    match v {
        PdxValue::Fixed(Fixed(t)) => crate::util::fixed_or_int(t * 100),
        PdxValue::Int(i) => PdxValue::Int(i * 100),
        other => other.clone(),
    }
}

/// Adds `key = { … path … = value }` to an effect list, merging into a
/// block of the same key already there (`set_politics`, `buildings`).
fn put(nodes: &mut Vec<PdxNode>, path: &[String], v: PdxValue) {
    let (first, rest) = path.split_first().expect("non-empty path");
    if rest.is_empty() {
        nodes.push(kv(first, v));
        return;
    }
    let existing = nodes
        .iter_mut()
        .rev()
        .find(|n| n.key == *first && matches!(n.value, PdxValue::Block(_)));
    match existing {
        Some(PdxNode {
            value: PdxValue::Block(inner),
            ..
        }) => put(inner, rest, v),
        _ => {
            let mut inner = Vec::new();
            put(&mut inner, rest, v);
            nodes.push(block(first, inner));
        }
    }
}

fn path(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| k.to_string()).collect()
}

impl Lowering<'_> {
    fn error(&mut self, message: String, span: Span) {
        self.errors
            .push(Diagnostic::error(SETUP_ERROR, message, span));
    }

    fn within(&self, place: In) -> Vec<String> {
        match (self.state, place) {
            (false, _) => Vec::new(),
            (true, In::History) => path(&["state", "history"]),
            (true, In::State) => path(&["state"]),
        }
    }

    fn step(
        &mut self,
        place: In,
        op: PatchOp,
        carry: Vec<Vec<String>>,
        from: &Option<String>,
        span: Span,
    ) {
        self.steps.push(PatchStep {
            within: self.within(place),
            op,
            carry,
            carry_from: from.clone(),
            span,
        });
    }

    /// `path = v` replaces the game's value (carrying forward past later
    /// re-sets of `carry`).
    fn set(
        &mut self,
        emit: &mut Emit,
        place: In,
        p: Vec<String>,
        carry: Vec<String>,
        v: PdxValue,
        span: Span,
    ) {
        match emit {
            Emit::Patch { from } => {
                let from = from.clone();
                let carry = if carry.is_empty() {
                    Vec::new()
                } else {
                    vec![carry]
                };
                self.step(
                    place,
                    PatchOp::Set { path: p, value: v },
                    carry,
                    &from,
                    span,
                );
            }
            Emit::Effects(nodes) => {
                if place == In::State {
                    self.error(
                        "this is not part of the state's history: change it outside `at` / `withDlc`"
                            .into(),
                        span,
                    );
                    return;
                }
                put(nodes, &p, v);
            }
        }
    }

    /// `key = item`, unconditionally.
    fn add(&mut self, emit: &mut Emit, key: &str, item: PdxValue, span: Span) {
        match emit {
            Emit::Patch { from } => {
                let from = from.clone();
                self.step(
                    In::History,
                    PatchOp::AddItem {
                        path: path(&[key]),
                        item,
                    },
                    Vec::new(),
                    &from,
                    span,
                );
            }
            Emit::Effects(nodes) => nodes.push(kv(key, item)),
        }
    }

    /// Removes `item` of `key` wherever the file has it; inside sections
    /// the effect `undo` (`remove_ideas`), when the game has one.
    fn remove(
        &mut self,
        emit: &mut Emit,
        key: &str,
        undo: Option<&str>,
        item: PdxValue,
        span: Span,
    ) {
        match emit {
            Emit::Patch { from } => {
                let from = from.clone();
                self.step(
                    In::History,
                    PatchOp::RemoveItem {
                        path: path(&[key]),
                        item,
                    },
                    Vec::new(),
                    &from,
                    span,
                );
            }
            Emit::Effects(nodes) => match undo {
                Some(u) => nodes.push(kv(u, item)),
                None => self.error(
                    format!("`-=` here has no history effect (`{key}` cannot be undone at a date or per DLC); remove it at the start instead"),
                    span,
                ),
            },
        }
    }

    /// History effects, as they are.
    fn raw(&mut self, emit: &mut Emit, place: In, nodes: Vec<PdxNode>, span: Span) {
        match emit {
            Emit::Patch { from } => {
                let from = from.clone();
                self.step(place, PatchOp::Raw(nodes), Vec::new(), &from, span);
            }
            Emit::Effects(out) => out.extend(nodes),
        }
    }

    fn entries<'d>(&self, decl: &'d IrDecl, name: &str) -> &'d [IrEntry] {
        match decl.blocks.get(name) {
            Some(IrBlock::Entries(e)) => e,
            _ => &[],
        }
    }

    fn decl(&mut self, decl: &IrDecl, emit: &mut Emit) {
        if self.state {
            self.state_fields(decl, emit);
        } else {
            self.country_fields(decl, emit);
        }
        for child in &decl.children {
            match child.construct.as_str() {
                "at" => self.at(child, emit),
                "withDlc" | "withoutDlc" => self.with_dlc(child, emit),
                "politics" => self.politics(child, emit),
                "diplomacy" => self.diplomacy(child, emit),
                "provinceBuildings" => self.province_buildings(child, emit),
                // Lowered by the army hook (part 4 track C).
                _ => {}
            }
        }
    }

    /// `at 1939.1.1 { … }`: a date block after the game's blocks of that
    /// date; its changes carry forward from that date.
    fn at(&mut self, child: &IrDecl, emit: &mut Emit) {
        let date = child.generated_id.clone();
        let first = self.steps.len();
        let mut inner = Emit::Effects(Vec::new());
        self.decl(child, &mut inner);
        let Emit::Effects(nodes) = inner else {
            unreachable!()
        };
        // Sets inside carry from this date: what `put` wrote at the top of
        // the block (`set_stability`, `set_politics.ruling_party`, …).
        if nodes.is_empty() {
            return;
        }
        let carry: Vec<Vec<String>> = carried(&nodes);
        match emit {
            Emit::Patch { .. } => {
                self.steps.truncate(first);
                self.steps.push(PatchStep {
                    within: self.within(In::History),
                    op: PatchOp::AppendDateBlock {
                        date: date.clone(),
                        nodes,
                    },
                    carry,
                    carry_from: Some(date),
                    span: child.span,
                });
            }
            Emit::Effects(_) => self.error(
                "`at` inside `at` or `withDlc`: write the date block at the top of the setup"
                    .into(),
                child.span,
            ),
        }
    }

    /// `withDlc "X" { … }` → `if = { limit = { has_dlc = "X" } … }`.
    fn with_dlc(&mut self, child: &IrDecl, emit: &mut Emit) {
        let dlc = PdxNode::new("has_dlc", PdxValue::Str(child.generated_id.clone()));
        let limit = if child.construct == "withoutDlc" {
            block("NOT", vec![dlc])
        } else {
            dlc
        };
        let mut inner = Emit::Effects(Vec::new());
        self.decl(child, &mut inner);
        let Emit::Effects(nodes) = inner else {
            unreachable!()
        };
        // Only an army (track C writes its own `if`): nothing here.
        if nodes.is_empty() {
            return;
        }
        let mut body = vec![block("limit", vec![limit])];
        body.extend(nodes);
        self.raw(emit, In::History, vec![block("if", body)], child.span);
    }

    fn country_fields(&mut self, d: &IrDecl, emit: &mut Emit) {
        let scalar = [
            ("capital", "capital"),
            ("stability", "set_stability"),
            ("warSupport", "set_war_support"),
            ("researchSlots", "set_research_slots"),
            ("convoys", "set_convoys"),
        ];
        for (field, key) in scalar {
            if let Some(t) = d.fields.get(field) {
                self.set(
                    emit,
                    In::History,
                    path(&[key]),
                    path(&[key]),
                    value(&t.node),
                    t.span,
                );
            }
        }
        if let Some(t) = d.fields.get("leader") {
            let who = value(&t.node);
            self.add(emit, "recruit_character", who.clone(), t.span);
            self.set(
                emit,
                In::History,
                path(&["promote_character"]),
                path(&["promote_character"]),
                who,
                t.span,
            );
        }
        // List fields: (field, file key, effect undoing one item).
        let lists = [
            ("recruit", "recruit_character", Some("retire_character")),
            ("spirits", "add_ideas", Some("remove_ideas")),
            ("flags", "set_country_flag", Some("clr_country_flag")),
        ];
        for (field, key, undo) in lists {
            self.list(d, emit, field, key, undo);
        }
        self.research(d, emit);
        for e in self.entries(d, "variables").to_vec() {
            let effect = match e.op {
                EntryOp::Set => "set_variable",
                EntryOp::Add => "add_to_variable",
                EntryOp::Sub => "subtract_from_variable",
            };
            let name = text_of(&value(&e.key));
            let v = e.value.as_ref().map(value).unwrap_or(PdxValue::Int(0));
            self.raw(
                emit,
                In::History,
                vec![block(effect, vec![kv(&name, v)])],
                e.span,
            );
        }
    }

    /// A list field: `+=` adds `key = item`, `-=` removes it, `=` replaces
    /// every item the file has.
    fn list(&mut self, d: &IrDecl, emit: &mut Emit, field: &str, key: &str, undo: Option<&str>) {
        if let Some(t) = d.fields.get(field) {
            match emit {
                Emit::Patch { from } => {
                    let from = from.clone();
                    self.step(In::History, PatchOp::Remove { path: path(&[key]) }, Vec::new(), &from, t.span);
                }
                Emit::Effects(_) => self.error(
                    format!("`{field} = [..]` replaces the game's list at the start; inside `at` / `withDlc` use `+=` / `-=`"),
                    t.span,
                ),
            }
            for item in list_items(&t.node) {
                self.add(emit, key, item, t.span);
            }
        }
        for e in self.entries(d, field).to_vec() {
            let item = value(&e.key);
            match e.op {
                EntryOp::Sub => self.remove(emit, key, undo, item, e.span),
                _ => self.add(emit, key, item, e.span),
            }
        }
    }

    /// `research += [x]` → `set_technology = { x = 1 }`; `-=` removes the
    /// technology from every `set_technology` of the file.
    fn research(&mut self, d: &IrDecl, emit: &mut Emit) {
        let mut added = Vec::new();
        let mut span = d.span;
        if let Some(t) = d.fields.get("research") {
            if let Emit::Patch { from } = emit {
                let from = from.clone();
                self.step(
                    In::History,
                    PatchOp::Remove {
                        path: path(&["set_technology"]),
                    },
                    Vec::new(),
                    &from,
                    t.span,
                );
            }
            span = t.span;
            added.extend(list_items(&t.node));
        }
        for e in self.entries(d, "research").to_vec() {
            match e.op {
                EntryOp::Sub => self.remove(emit, "set_technology", None, value(&e.key), e.span),
                _ => {
                    span = e.span;
                    added.push(value(&e.key));
                }
            }
        }
        if !added.is_empty() {
            let techs = added
                .iter()
                .map(|t| kv(&text_of(t), PdxValue::Int(1)))
                .collect();
            self.raw(
                emit,
                In::History,
                vec![block("set_technology", techs)],
                span,
            );
        }
    }

    fn politics(&mut self, d: &IrDecl, emit: &mut Emit) {
        let fields = [
            ("ruling", "ruling_party"),
            ("lastElection", "last_election"),
            ("electionFrequency", "election_frequency"),
            ("electionsAllowed", "elections_allowed"),
        ];
        for (field, key) in fields {
            if let Some(t) = d.fields.get(field) {
                let mut v = value(&t.node);
                if field == "lastElection" {
                    v = PdxValue::Str(text_of(&v));
                }
                if field == "electionsAllowed" {
                    v = match text_of(&v).as_str() {
                        "yes" | "true" | "1" => ident("yes"),
                        _ => ident("no"),
                    };
                }
                let p = path(&["set_politics", key]);
                self.set(emit, In::History, p.clone(), p, v, t.span);
            }
        }
        for e in self.entries(d, "popularity").to_vec() {
            if e.op != EntryOp::Set {
                self.error(
                    "popularities are set: `democratic = 60%` (they should sum to 100%)".into(),
                    e.span,
                );
                continue;
            }
            let ideology = text_of(&value(&e.key));
            let v = percent_points(&e.value.as_ref().map(value).unwrap_or(PdxValue::Int(0)));
            self.set(
                emit,
                In::History,
                path(&["set_popularities", &ideology]),
                path(&["set_popularities"]),
                v,
                e.span,
            );
        }
    }

    fn diplomacy(&mut self, d: &IrDecl, emit: &mut Emit) {
        let tag = self.tag.clone();
        self.list(d, emit, "guarantee", "give_guarantee", None);
        if let Some(t) = d.fields.get("puppet") {
            for p in list_items(&t.node) {
                self.raw(
                    emit,
                    In::History,
                    vec![autonomy(p, "autonomy_puppet")],
                    t.span,
                );
            }
        }
        for e in self.entries(d, "puppet").to_vec() {
            if e.op == EntryOp::Sub {
                self.error(
                    "`puppet -=`: ending a subject the game starts with is not supported; write `paradox { … }`".into(),
                    e.span,
                );
                continue;
            }
            self.raw(
                emit,
                In::History,
                vec![autonomy(value(&e.key), "autonomy_puppet")],
                e.span,
            );
        }
        if let Some(t) = d.fields.get("overlord") {
            let level = d
                .fields
                .get("autonomy")
                .map(|a| text_of(&value(&a.node)))
                .unwrap_or_else(|| "autonomy_puppet".into());
            let overlord = text_of(&value(&t.node));
            let effect = block(&overlord, vec![autonomy(ident(tag.clone()), &level)]);
            self.raw(emit, In::History, vec![effect], t.span);
        } else if let Some(t) = d.fields.get("autonomy") {
            self.error(
                "`autonomy` is the level under `overlord`; give `overlord` too".into(),
                t.span,
            );
        }
        if let Some(t) = d.fields.get("joinFaction") {
            let leader = text_of(&value(&t.node));
            let effect = block(&leader, vec![kv("add_to_faction", ident(tag.clone()))]);
            self.raw(emit, In::History, vec![effect], t.span);
        }
        for e in self.entries(d, "opinion").to_vec() {
            let target = text_of(&value(&e.key));
            let mut v = e.value.as_ref().map(value).unwrap_or(PdxValue::Int(0));
            // An opinion modifier (the mod's or the game's): added, or
            // removed with `-=`.
            if let PdxValue::Ident(modifier) = &v {
                let effect = if e.op == EntryOp::Sub {
                    "remove_opinion_modifier"
                } else {
                    "add_opinion_modifier"
                };
                let effect = block(
                    effect,
                    vec![
                        kv("target", ident(target)),
                        kv("modifier", ident(modifier.clone())),
                    ],
                );
                self.raw(emit, In::History, vec![effect], e.span);
                continue;
            }
            if e.op == EntryOp::Sub {
                v = match v {
                    PdxValue::Int(i) => PdxValue::Int(-i),
                    PdxValue::Fixed(Fixed(f)) => PdxValue::Fixed(Fixed(-f)),
                    other => other,
                };
            }
            let name = format!("{}_setup_{tag}_{target}", self.mod_id);
            if !self.opinions.iter().any(|o| o.key == name) {
                self.opinions.push(block(&name, vec![kv("value", v)]));
            }
            let effect = block(
                "add_opinion_modifier",
                vec![kv("target", ident(target)), kv("modifier", ident(name))],
            );
            self.raw(emit, In::History, vec![effect], e.span);
        }
        for f in d.children.iter().filter(|c| c.construct == "faction") {
            self.faction(f, emit);
        }
    }

    fn faction(&mut self, d: &IrDecl, emit: &mut Emit) {
        let template = d
            .fields
            .get("template")
            .map(|t| text_of(&value(&t.node)))
            .unwrap_or_else(|| "faction_template_generic".into());
        let create = match d.fields.get("name") {
            Some(t) => {
                let key = format!("{}_setup_{}_faction", self.mod_id, self.tag);
                self.loc.push(IrLoc {
                    key: key.clone(),
                    text: {
                        let v = text_of(&value(&t.node));
                        self.checker_loc
                            .iter()
                            .find(|l| l.key == v)
                            .map_or(v, |l| l.text.clone())
                    },
                    span: t.span,
                });
                block(
                    "create_faction_from_template",
                    vec![kv("template", ident(template)), kv("name", ident(key))],
                )
            }
            None => kv("create_faction_from_template", ident(template)),
        };
        let mut nodes = vec![create];
        let mut members: Vec<PdxValue> = d
            .fields
            .get("members")
            .map(|t| list_items(&t.node))
            .unwrap_or_default();
        for e in self.entries(d, "members").to_vec() {
            if e.op == EntryOp::Sub {
                self.error("a new faction has no members to remove".into(), e.span);
                continue;
            }
            members.push(value(&e.key));
        }
        nodes.extend(members.into_iter().map(|m| kv("add_to_faction", m)));
        self.raw(emit, In::History, nodes, d.span);
    }

    fn state_fields(&mut self, d: &IrDecl, emit: &mut Emit) {
        if let Some(t) = d.fields.get("owner") {
            let owner = value(&t.node);
            self.set(
                emit,
                In::History,
                path(&["owner"]),
                path(&["owner"]),
                owner.clone(),
                t.span,
            );
            // The controller follows the owner unless given.
            if !d.fields.contains_key("controller") {
                self.set(
                    emit,
                    In::History,
                    path(&["controller"]),
                    path(&["controller"]),
                    owner,
                    t.span,
                );
            }
        }
        if let Some(t) = d.fields.get("controller") {
            let v = value(&t.node);
            self.set(
                emit,
                In::History,
                path(&["controller"]),
                path(&["controller"]),
                v,
                t.span,
            );
        }
        self.list(d, emit, "cores", "add_core_of", Some("remove_core_of"));
        self.list(d, emit, "claims", "add_claim_by", Some("remove_claim_by"));
        if let Some(t) = d.fields.get("category") {
            let v = value(&t.node);
            self.set(
                emit,
                In::State,
                path(&["state_category"]),
                Vec::new(),
                v,
                t.span,
            );
        }
        if let Some(t) = d.fields.get("manpower") {
            let v = value(&t.node);
            self.set(emit, In::State, path(&["manpower"]), Vec::new(), v, t.span);
        }
        for e in self.entries(d, "buildings").to_vec() {
            let Some(v) = self.level(&e) else { continue };
            let b = text_of(&value(&e.key));
            let p = path(&["buildings", &b]);
            self.set(emit, In::History, p.clone(), p, v, e.span);
        }
        for e in self.entries(d, "resources").to_vec() {
            let Some(v) = self.level(&e) else { continue };
            let r = text_of(&value(&e.key));
            self.set(
                emit,
                In::State,
                path(&["resources", &r]),
                Vec::new(),
                v,
                e.span,
            );
        }
        for e in self.entries(d, "victoryPoints").to_vec() {
            let Some(v) = self.level(&e) else { continue };
            let province = value(&e.key);
            let vp = block(
                "victory_points",
                vec![PdxNode::bare(province), PdxNode::bare(v)],
            );
            self.raw(emit, In::History, vec![vp], e.span);
        }
    }

    /// `provinceBuildings Province(6446) { naval_base = 3 }`.
    fn province_buildings(&mut self, d: &IrDecl, emit: &mut Emit) {
        let province = d.generated_id.clone();
        for e in self.entries(d, "body").to_vec() {
            let Some(v) = self.level(&e) else { continue };
            let b = text_of(&value(&e.key));
            let p = path(&["buildings", &province, &b]);
            self.set(emit, In::History, p.clone(), p, v, e.span);
        }
    }

    /// The value of a `key = value` entry; `+=` / `-=` are errors (a level
    /// is set, not changed).
    fn level(&mut self, e: &IrEntry) -> Option<PdxValue> {
        if e.op != EntryOp::Set {
            self.error(
                "write the new value: `key = value` (`+=` / `-=` are for lists)".into(),
                e.span,
            );
            return None;
        }
        e.value.as_ref().map(value)
    }
}

/// `set_autonomy = { target = X autonomous_state = level }`.
fn autonomy(target: PdxValue, level: &str) -> PdxNode {
    block(
        "set_autonomy",
        vec![kv("target", target), kv("autonomous_state", ident(level))],
    )
}

/// The top-level keys (and `set_politics` / `buildings` children) an
/// `at` block sets, which carry forward from its date.
fn carried(nodes: &[PdxNode]) -> Vec<Vec<String>> {
    let scalars = [
        "capital",
        "set_stability",
        "set_war_support",
        "set_research_slots",
        "set_convoys",
        "promote_character",
        "owner",
        "controller",
        "set_popularities",
    ];
    let mut out = Vec::new();
    for n in nodes {
        if scalars.contains(&n.key.as_str()) {
            out.push(vec![n.key.clone()]);
        } else if (n.key == "set_politics" || n.key == "buildings")
            && let PdxValue::Block(inner) = &n.value
        {
            for c in inner {
                out.push(vec![n.key.clone(), c.key.clone()]);
            }
        }
    }
    out
}
