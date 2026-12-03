//! Hook "ideology": new ideologies (`ideology X { … }`) and changes to the
//! game's (`extend ideology democratic { … }`), packs/hoi4/lib/
//! ideology.march. An ideology is written as the game's common/ideologies/
//! 00_ideologies.txt writes them (1.20): `<id> = { types = { <sub> = {
//! can_be_randomly_selected = no } } dynamic_faction_names = { … } color =
//! { r g b } rules = { … } can_host_government_in_exile war_impact_on_
//! world_tension faction_impact_on_world_tension can_collaborate
//! can_be_boosted modifiers faction_modifiers ai_<x> = yes
//! ai_ideology_wanted_units_factor ai_give_core_state_control_threshold }`.
//!
//! A new ideology goes where pack.toml `[ideologies] own_file` says: into
//! the game's 00_ideologies.txt by a `PatchTarget::File` patch (`false`,
//! the default: one output file with every `extend ideology` change) or
//! into the mod's own common/ideologies/<mod_id>_ideologies.txt (`true`;
//! the build merges the `ideologies` wrappers, `Hoi4Pack::merge_depth`).
//! `extend ideology X` patches the file holding `X` (a
//! `PatchTarget::Holder` in common/ideologies), key by key.
//!
//! Localisation: `<id>`, `<id>_noun`, `<id>_desc` and the per-ideology
//! modifiers' `<id>_drift`, `<id>_acceptance`, `<id>_drift_from_guarantees`
//! (the texts vanilla gives `democratic_drift` etc.), faction names
//! `<id>_faction_<n>`, sub-ideologies `<sub>` / `<sub>_desc`, party names
//! `<TAG>_<id>_party` / `<TAG>_<id>_party_long` (vanilla's
//! `BEL_democratic_party`).
//!
//! Codes: E1360 colour missing or not three values 0–255; E1361 a new
//! ideology or sub-ideology named like one of the game's (its key, or its
//! MARCH name, which would hide the game's in the mod); E1362 a rule that
//! is not one of `IdeologyRule`'s; W1360 a new ideology without
//! sub-ideologies.

use crate::util::*;
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::LoweringHook;
use march_ir::ir::{DeclForm, FilePatch, IrArg, IrBlock, IrDecl, IrLoc, PatchStep, PatchTarget};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::patch::PatchOp;
use march_pdx::{PdxNode, PdxValue};

/// The game's ideologies file (1.20 has only this one).
pub(crate) const GAME_FILE: &str = "common/ideologies/00_ideologies.txt";
const DIR: &str = "common/ideologies";

/// `ai_<x> = yes`: the values of enum `IdeologyAi`.
const AI: [&str; 4] = ["ai_democratic", "ai_communist", "ai_fascist", "ai_neutral"];

/// Every key of an ideology the hook writes (the keys of 1.20's
/// 00_ideologies.txt, plus `can_be_boosted`).
pub const IDEOLOGY_KEYS: [&str; 17] = [
    "types",
    "dynamic_faction_names",
    "color",
    "rules",
    "can_host_government_in_exile",
    "war_impact_on_world_tension",
    "faction_impact_on_world_tension",
    "can_collaborate",
    "can_be_boosted",
    "modifiers",
    "faction_modifiers",
    "ai_democratic",
    "ai_communist",
    "ai_fascist",
    "ai_neutral",
    "ai_ideology_wanted_units_factor",
    "ai_give_core_state_control_threshold",
];

/// `Bool` fields written `key = yes|no`, with the value that is not
/// written for a new ideology (the game's default).
const BOOLS: [(&str, &str, bool); 3] = [
    (
        "canHostGovernmentInExile",
        "can_host_government_in_exile",
        false,
    ),
    ("canCollaborate", "can_collaborate", false),
    ("canBeBoosted", "can_be_boosted", true),
];

pub(crate) struct IdeologyHook {
    /// pack.toml `[ideologies] own_file`.
    pub(crate) own_file: bool,
    /// `IdeologyRule` (MARCH name, game key), packs/hoi4/data/overlay/
    /// ideology.toml.
    pub(crate) rules: Vec<(String, String)>,
}

impl LoweringHook for IdeologyHook {
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let d = &input.decl;
        let mut errors = Vec::new();
        self.check_names(input, &mut errors);
        let colour = colour(d, d.form == DeclForm::Plain, &mut errors);
        let rules = self.rules(d, &mut errors);
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut loc = Vec::new();
        for sub in subs(d) {
            loc.extend(name_and_desc(input, sub));
        }
        match d.form {
            DeclForm::Plain => self.lower_new(input, colour, rules, loc),
            DeclForm::Extend => Ok(lower_extend(d, colour, rules, loc)),
        }
    }

    /// W1360: a new ideology without sub-ideologies.
    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        let d = &input.decl;
        if d.form != DeclForm::Plain || subs(d).next().is_some() {
            return Vec::new();
        }
        vec![
            Diagnostic::warning(
                "W1360",
                format!(
                    "ideology `{}` has no sub-ideology, so no country leader can have it",
                    d.generated_id
                ),
                d.span,
            )
            .with_help("add one: `subIdeology name { name = \"…\" }`".to_owned()),
        ]
    }
}

fn subs(d: &IrDecl) -> impl Iterator<Item = &IrDecl> {
    d.children.iter().filter(|c| c.construct == "subIdeology")
}

/// `can_be_randomly_selected = no` when the sub-ideology says so.
fn sub_body(sub: &IrDecl) -> Vec<PdxNode> {
    if field_bool(sub, "canBeRandomlySelected", true) {
        Vec::new()
    } else {
        vec![kv("can_be_randomly_selected", ident("no"))]
    }
}

fn fixed_field(d: &IrDecl, field: &str) -> Option<PdxValue> {
    match &d.fields.get(field)?.node {
        IrArg::Const(v @ (PdxValue::Fixed(_) | PdxValue::Int(_))) => Some(v.clone()),
        _ => None,
    }
}

/// `color = { r g b }`; E1360 when missing (`required`) or not three
/// whole numbers 0–255.
fn colour(d: &IrDecl, required: bool, errors: &mut Vec<Diagnostic>) -> Option<PdxValue> {
    let Some(typed) = d.fields.get("colour") else {
        if required {
            errors.push(colour_error(
                format!("ideology `{}` has no colour", d.generated_id),
                d.span,
            ));
        }
        return None;
    };
    let items = match &typed.node {
        IrArg::Const(PdxValue::Block(items)) => items,
        _ => return None,
    };
    if items.is_empty() && required {
        errors.push(colour_error(
            format!("ideology `{}` has no colour", d.generated_id),
            d.span,
        ));
        return None;
    }
    let values: Vec<i64> = items
        .iter()
        .filter_map(|n| match n.value {
            PdxValue::Int(i) => Some(i),
            _ => None,
        })
        .collect();
    if values.len() != 3 || items.len() != 3 || values.iter().any(|v| !(0..=255).contains(v)) {
        errors.push(colour_error(
            "an ideology's colour is three values from 0 to 255 (red, green, blue)".into(),
            typed.span,
        ));
        return None;
    }
    Some(PdxValue::Block(
        values
            .into_iter()
            .map(|v| PdxNode::bare(PdxValue::Int(v)))
            .collect(),
    ))
}

fn colour_error(message: String, span: Span) -> Diagnostic {
    Diagnostic::error("E1360", message, span)
        .with_help("give it one: `colour = rgb(130, 60, 160)`".to_owned())
}

/// The plain Levenshtein distance (for "did you mean").
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

impl IdeologyHook {
    /// E1361: a new ideology or sub-ideology whose key, or whose MARCH name
    /// (its key without the mod's prefix), is one of the game's.
    fn check_names(&self, input: &LoweringInput, errors: &mut Vec<Diagnostic>) {
        let d = &input.decl;
        let prefix = format!("{}__", input.mod_id);
        let clash = |kind: &str, id: &str| -> Option<String> {
            let bare = id.strip_prefix(&prefix).unwrap_or(id);
            [id, bare]
                .into_iter()
                .find(|n| input.build.has_object(kind, n))
                .map(str::to_owned)
        };
        if d.form == DeclForm::Plain
            && let Some(name) = clash("PartyIdeology", &d.generated_id)
        {
            errors.push(
                Diagnostic::error(
                    "E1361",
                    format!("the game already has an ideology `{name}`"),
                    d.span,
                )
                .with_help(format!(
                    "change the game's with `extend ideology {name} {{ … }}`, or give this one another name"
                )),
            );
        }
        for sub in subs(d) {
            if let Some(name) = clash("SubIdeology", &sub.generated_id) {
                errors.push(
                    Diagnostic::error(
                        "E1361",
                        format!("`{name}` is already one of the game's sub-ideologies"),
                        sub.span,
                    )
                    .with_help(
                        "give it another name: sub-ideology names are shared by every ideology (the game's own sub-ideologies cannot be changed)"
                            .to_owned(),
                    ),
                );
            }
        }
    }

    /// `rules { canPuppet = true }` → (`can_puppet`, `yes`); E1362 for a
    /// name that is not a rule.
    fn rules(&self, d: &IrDecl, errors: &mut Vec<Diagnostic>) -> Vec<(String, PdxValue)> {
        let Some(IrBlock::Entries(entries)) = d.blocks.get("rules") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in entries {
            let IrArg::Const(PdxValue::Ident(name) | PdxValue::Str(name)) = &e.key else {
                continue;
            };
            let value = match &e.value {
                Some(IrArg::Const(v)) => v.clone(),
                _ => continue,
            };
            match self.rules.iter().find(|(m, _)| m == name) {
                Some((_, game)) => out.push((game.clone(), value)),
                None => errors.push(self.unknown_rule(name, e.span)),
            }
        }
        out
    }

    fn unknown_rule(&self, name: &str, span: Span) -> Diagnostic {
        let help = match self.rules.iter().find(|(_, g)| g == name) {
            Some((m, _)) => format!("rules are written by their MARCH name: `{m}`"),
            None => {
                let close = self
                    .rules
                    .iter()
                    .map(|(m, _)| (distance(&m.to_lowercase(), &name.to_lowercase()), m))
                    .min();
                match close {
                    Some((n, m)) if n <= 4 => format!("did you mean `{m}`?"),
                    _ => format!(
                        "the rules are: {}",
                        self.rules
                            .iter()
                            .map(|(m, _)| m.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                }
            }
        };
        Diagnostic::error("E1362", format!("`{name}` is not an ideology rule"), span)
            .with_help(help)
    }

    fn lower_new(
        &self,
        input: &LoweringInput,
        colour: Option<PdxValue>,
        rules: Vec<(String, PdxValue)>,
        mut loc: Vec<IrLoc>,
    ) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let d = &input.decl;
        let id = &d.generated_id;
        let mut body = vec![block(
            "types",
            subs(d)
                .map(|s| block(&s.generated_id, sub_body(s)))
                .collect(),
        )];
        let factions = faction_names(d);
        if !factions.is_empty() {
            body.push(block(
                "dynamic_faction_names",
                (1..=factions.len())
                    .map(|n| PdxNode::bare(PdxValue::Str(format!("{id}_faction_{n}"))))
                    .collect(),
            ));
        }
        if let Some(c) = colour {
            body.push(kv("color", c));
        }
        if !rules.is_empty() {
            body.push(block(
                "rules",
                rules.into_iter().map(|(k, v)| kv(&k, v)).collect(),
            ));
        }
        let (exile, collaborate, boosted) = (BOOLS[0], BOOLS[1], BOOLS[2]);
        if field_bool(d, exile.0, exile.2) != exile.2 {
            body.push(kv(exile.1, yes()));
        }
        for (field, key) in [
            ("warImpactOnWorldTension", "war_impact_on_world_tension"),
            (
                "factionImpactOnWorldTension",
                "faction_impact_on_world_tension",
            ),
        ] {
            if let Some(v) = fixed_field(d, field) {
                body.push(kv(key, v));
            }
        }
        if field_bool(d, collaborate.0, collaborate.2) != collaborate.2 {
            body.push(kv(collaborate.1, yes()));
        }
        if field_bool(d, boosted.0, boosted.2) != boosted.2 {
            body.push(kv(boosted.1, ident("no")));
        }
        if let Some(m) = block_nodes(d, "modifiers") {
            body.push(block("modifiers", m));
        }
        if let Some(m) = block_nodes(d, "factionModifiers") {
            body.push(block("faction_modifiers", m));
        }
        body.push(kv(&field_ident(d, "ai", "ai_neutral"), yes()));
        match fixed_field(d, "aiWantedUnitsFactor") {
            Some(PdxValue::Int(1)) | None => {}
            Some(PdxValue::Fixed(f)) if f.0 == 1000 => {}
            Some(v) => body.push(kv("ai_ideology_wanted_units_factor", v)),
        }
        let threshold = field_int(d, "aiGiveCoreStateControlThreshold", 0);
        if threshold != 0 {
            body.push(kv(
                "ai_give_core_state_control_threshold",
                PdxValue::Int(threshold),
            ));
        }
        loc.extend(ideology_loc(input, &factions));
        let entry = block(id, body);
        let mut out = LoweringOutput {
            loc,
            ..Default::default()
        };
        if self.own_file {
            out.files.push(OutputFile {
                path: format!("{DIR}/{}_ideologies.txt", input.mod_id),
                nodes: vec![block("ideologies", vec![entry])],
            });
        } else {
            out.patches.push(FilePatch {
                target: PatchTarget::File(GAME_FILE.into()),
                steps: vec![step(
                    vec!["ideologies".into()],
                    PatchOp::Raw(vec![entry]),
                    d.span,
                )],
                span: d.span,
            });
        }
        Ok(out)
    }
}

/// `factionNames = ["…"]`: the texts, in order.
fn faction_names(d: &IrDecl) -> Vec<(String, Span)> {
    let Some(typed) = d.fields.get("factionNames") else {
        return Vec::new();
    };
    match &typed.node {
        IrArg::Const(PdxValue::Block(items)) => items
            .iter()
            .filter_map(|n| match &n.value {
                PdxValue::Str(s) if !s.is_empty() => Some((s.clone(), typed.span)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn step(within: Vec<String>, op: PatchOp, span: Span) -> PatchStep {
    PatchStep {
        within,
        op,
        carry: Vec::new(),
        carry_from: None,
        span,
    }
}

/// A new ideology's own localisation and its parties'.
fn ideology_loc(input: &LoweringInput, factions: &[(String, Span)]) -> Vec<IrLoc> {
    let d = &input.decl;
    let id = &d.generated_id;
    let mut loc = Vec::new();
    let entry = |key: String, text: String, span: Span| IrLoc { key, text, span };
    let name = crate::focus::field_text(&input.loc, d, "name");
    let noun = crate::focus::field_text(&input.loc, d, "noun")
        .filter(|n| !n.text.is_empty())
        .or_else(|| name.clone());
    if let Some(name) = &name {
        loc.push(entry(id.clone(), name.text.clone(), name.span));
    }
    if let Some(noun) = &noun {
        loc.push(entry(format!("{id}_noun"), noun.text.clone(), noun.span));
    }
    if let Some(desc) =
        crate::focus::field_text(&input.loc, d, "desc").filter(|l| !l.text.is_empty())
    {
        loc.push(entry(format!("{id}_desc"), desc.text, desc.span));
    }
    if let (Some(name), Some(noun)) = (&name, &noun) {
        loc.push(entry(
            format!("{id}_drift"),
            format!("Daily {} Support", noun.text),
            noun.span,
        ));
        loc.push(entry(
            format!("{id}_acceptance"),
            format!("Acceptance of {} Diplomacy", name.text),
            name.span,
        ));
        loc.push(entry(
            format!("{id}_drift_from_guarantees"),
            format!("Foreign {} Growth from Guarantees", noun.text),
            noun.span,
        ));
    }
    for (n, (text, span)) in factions.iter().enumerate() {
        loc.push(entry(
            format!("{id}_faction_{}", n + 1),
            text.clone(),
            *span,
        ));
    }
    for party in d.children.iter().filter(|c| c.construct == "party") {
        let tag = &party.generated_id;
        let Some(name) = crate::focus::field_text(&input.loc, party, "name") else {
            continue;
        };
        let long = crate::focus::field_text(&input.loc, party, "long")
            .filter(|l| !l.text.is_empty())
            .unwrap_or_else(|| name.clone());
        loc.push(entry(format!("{tag}_{id}_party"), name.text, name.span));
        loc.push(entry(
            format!("{tag}_{id}_party_long"),
            long.text,
            long.span,
        ));
    }
    loc
}

/// `extend ideology X { … }`: one `Holder` patch on the file holding `X`,
/// a step per change (inside `ideologies.X`).
fn lower_extend(
    d: &IrDecl,
    colour: Option<PdxValue>,
    rules: Vec<(String, PdxValue)>,
    loc: Vec<IrLoc>,
) -> LoweringOutput {
    let within = vec!["ideologies".to_string(), d.generated_id.clone()];
    let mut steps = Vec::new();
    let mut set = |path: &[&str], value: PdxValue, span: Span| {
        steps.push(step(
            within.clone(),
            PatchOp::Set {
                path: path.iter().map(|s| s.to_string()).collect(),
                value,
            },
            span,
        ));
    };
    let span_of = |f: &str| d.fields.get(f).map_or(d.span, |t| t.span);
    if let Some(c) = colour {
        set(&["color"], c, span_of("colour"));
    }
    for (field, key, _) in BOOLS {
        if d.fields.contains_key(field) {
            let v = if field_bool(d, field, false) {
                "yes"
            } else {
                "no"
            };
            set(&[key], ident(v), span_of(field));
        }
    }
    for (field, key) in [
        ("warImpactOnWorldTension", "war_impact_on_world_tension"),
        (
            "factionImpactOnWorldTension",
            "faction_impact_on_world_tension",
        ),
        ("aiWantedUnitsFactor", "ai_ideology_wanted_units_factor"),
    ] {
        if let Some(v) = fixed_field(d, field) {
            set(&[key], v, span_of(field));
        }
    }
    if d.fields.contains_key("aiGiveCoreStateControlThreshold") {
        let v = field_int(d, "aiGiveCoreStateControlThreshold", 0);
        set(
            &["ai_give_core_state_control_threshold"],
            PdxValue::Int(v),
            span_of("aiGiveCoreStateControlThreshold"),
        );
    }
    let mut removes = Vec::new();
    if d.fields.contains_key("ai") {
        let ai = field_ident(d, "ai", "ai_neutral");
        for other in AI.iter().filter(|a| **a != ai) {
            removes.push(step(
                within.clone(),
                PatchOp::Remove {
                    path: vec![other.to_string()],
                },
                span_of("ai"),
            ));
        }
        set(&[&ai], yes(), span_of("ai"));
    }
    for (key, value) in rules {
        set(&["rules", &key], value, d.span);
    }
    for (block_name, key) in [
        ("modifiers", "modifiers"),
        ("factionModifiers", "faction_modifiers"),
    ] {
        for node in block_nodes(d, block_name).unwrap_or_default() {
            if node.key.is_empty() {
                continue;
            }
            set(&[key, &node.key], node.value, d.span);
        }
    }
    for sub in subs(d) {
        set(
            &["types", &sub.generated_id],
            PdxValue::Block(sub_body(sub)),
            sub.span,
        );
    }
    steps.splice(0..0, removes);
    LoweringOutput {
        loc,
        patches: vec![FilePatch {
            target: PatchTarget::Holder {
                dir: DIR.into(),
                path: within.clone(),
            },
            steps,
            span: d.span,
        }],
        ..Default::default()
    }
}
