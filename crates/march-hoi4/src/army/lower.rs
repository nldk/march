//! `army { … }` → the game's order-of-battle files and the effects that
//! load them. Shapes of the 1.20 files `history/units/BEL_WW_1936_lar_ncns.txt`
//! (templates, `units`, `instant_effect`) and `BEL_1936_air_bba.txt`
//! (`air_wings`, airframe designs with `creator` / `version_name`).

use super::data::DLC_SEPARATOR;
use crate::util::{block, ident, kv};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::start::Date;
use march_ir::ir::{IrArg, IrBlock, IrDecl, IrEffect, IrLoc};
use march_ir::{BuildContext, OutputFile};
use march_pdx::{Fixed, PdxNode, PdxValue};

/// Most regiment columns, regiments per column and support companies of a
/// template (the game's template designer).
pub const MAX_COLUMNS: usize = 5;
pub const MAX_ROWS: usize = 5;
pub const MAX_SUPPORT: usize = 5;

/// Where an army is lowered.
#[derive(Debug, Clone)]
pub struct ArmyCx<'a> {
    pub mod_id: &'a str,
    /// The country (`BEL`).
    pub tag: &'a str,
    /// The date the army starts (file names; `1936.1.1` → `1936`).
    pub date: Date,
    /// Names a conditional army's files (`by_blood_alone` for
    /// `withDlc "By Blood Alone"`, `no_by_blood_alone` for `withoutDlc`);
    /// `None` for the setup's own army.
    pub variant: Option<String>,
    /// DLC every player who gets this army owns (an enclosing `withDlc`).
    pub granted_dlc: &'a [String],
    pub build: &'a BuildContext,
}

/// A lowered army.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArmyLowered {
    /// `history/units/…` files.
    pub files: Vec<OutputFile>,
    /// Effects loading them, for the country's history file:
    /// `set_oob = "<land file>"` when the army has a land part (templates,
    /// divisions, production lines or `paradox { }`), `set_air_oob =
    /// "<air file>"` when it has air wings. `set_oob` replaces any OOB
    /// registered before it (1.20 effects documentation), so a later
    /// conditional army replaces the land / air part it has.
    pub effects: Vec<PdxNode>,
    pub warnings: Vec<Diagnostic>,
}

/// The keys of the country history file an army replaces (every
/// occurrence, in every DLC branch): the land and air OOB registrations.
/// The navy's (`set_naval_oob`) is kept.
pub const OOB_KEYS: [&str; 3] = ["set_oob", "oob", "set_air_oob"];

/// `variant` part of a file name: lower case, `_` for anything else.
pub fn file_slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

/// `<mod>_<TAG>_<date>[_<variant>]`: the land OOB's name (the air OOB adds
/// `_air`).
pub fn oob_name(cx: &ArmyCx) -> String {
    let Date(y, m, d) = cx.date;
    let date = if (m, d) == (1, 1) {
        y.to_string()
    } else {
        format!("{y}_{m}_{d}")
    };
    let mut name = format!("{}_{}_{date}", cx.mod_id, cx.tag);
    if let Some(v) = cx
        .variant
        .as_deref()
        .map(file_slug)
        .filter(|v| !v.is_empty())
    {
        name.push('_');
        name.push_str(&v);
    }
    name
}

fn constant<'a>(d: &'a IrDecl, field: &str) -> Option<&'a PdxValue> {
    match &d.fields.get(field)?.node {
        IrArg::Const(v) => Some(v),
        _ => None,
    }
}

fn field_span(d: &IrDecl, field: &str) -> Span {
    d.fields.get(field).map_or(d.span, |t| t.span)
}

fn text_of(v: &PdxValue) -> Option<String> {
    match v {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        PdxValue::Fixed(f) => Some(f.to_string()),
        _ => None,
    }
}

/// An `Ident` field; `none` (the schemas' default) → `None`.
fn ident_field(d: &IrDecl, field: &str) -> Option<String> {
    constant(d, field)
        .and_then(text_of)
        .filter(|s| s != "none" && !s.is_empty())
}

fn int_field(d: &IrDecl, field: &str) -> i64 {
    match constant(d, field) {
        Some(PdxValue::Int(i)) => *i,
        Some(PdxValue::Fixed(f)) => f.0 / 1000,
        Some(PdxValue::Ident(s) | PdxValue::Str(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

/// A `Percent` field in thousandths.
fn percent_field(d: &IrDecl, field: &str, default: i64) -> i64 {
    match constant(d, field) {
        Some(PdxValue::Fixed(f)) => f.0,
        Some(PdxValue::Int(i)) => i * 1000,
        _ => default,
    }
}

/// A `String` field's text (localisation entry `<id>.<field>`).
fn text_field(loc: &[IrLoc], d: &IrDecl, field: &str) -> Option<String> {
    crate::focus::field_text(loc, d, field)
        .map(|l| l.text)
        .filter(|t| !t.is_empty())
}

/// The name written after the keyword (`template Infanterie`,
/// `division "1e"`): the localisation entry keyed by the declaration's ID.
fn header_name(loc: &[IrLoc], d: &IrDecl) -> Option<String> {
    loc.iter()
        .find(|l| l.key == d.generated_id)
        .map(|l| l.text.clone())
}

fn items(v: Option<&PdxValue>) -> Vec<&PdxValue> {
    match v {
        Some(PdxValue::Block(nodes)) => nodes.iter().map(|n| &n.value).collect(),
        _ => Vec::new(),
    }
}

fn fixed(thousandths: i64) -> PdxValue {
    PdxValue::Fixed(Fixed(thousandths))
}

fn quoted(s: &str) -> PdxValue {
    PdxValue::Str(s.to_string())
}

fn error(code: &'static str, msg: impl Into<String>, span: Span) -> Diagnostic {
    Diagnostic::error(code, msg, span)
}

/// The raw `paradox { }` texts of a body block; any other statement is E1344.
fn verbatim(d: &IrDecl, block_name: &str, errors: &mut Vec<Diagnostic>) -> Vec<PdxNode> {
    let mut out = Vec::new();
    if let Some(IrBlock::Effect(effects)) = d.blocks.get(block_name) {
        for e in effects {
            match e {
                IrEffect::Raw { text, .. } => out.push(PdxNode::raw(text.trim().to_string())),
                other => errors.push(
                    error(
                        "E1344",
                        format!(
                            "`{}` takes only `paradox {{ … }}` besides its fields",
                            d.construct
                        ),
                        effect_span(other).unwrap_or(d.span),
                    )
                    .with_help(
                        "write game script the army language has no field for as `paradox { … }`",
                    ),
                ),
            }
        }
    }
    out
}

fn effect_span(e: &IrEffect) -> Option<Span> {
    match e {
        IrEffect::Call { span, .. }
        | IrEffect::If { span, .. }
        | IrEffect::Scoped { span, .. }
        | IrEffect::Iterate { span, .. }
        | IrEffect::SetVar { span, .. }
        | IrEffect::VarOp { span, .. }
        | IrEffect::CallScripted { span, .. }
        | IrEffect::Raw { span, .. }
        | IrEffect::SetTemp { span, .. }
        | IrEffect::TempOp { span, .. } => Some(*span),
    }
}

struct Dlc<'a> {
    cx: &'a ArmyCx<'a>,
}

impl Dlc<'_> {
    /// E1342 when `id` of `kind` needs a DLC the army may not assume.
    fn check(&self, kind: &str, id: &str, what: &str, span: Span, errors: &mut Vec<Diagnostic>) {
        let Some(needs) = self.cx.build.dlc_of(kind, id) else {
            return;
        };
        for dlc in needs.split(DLC_SEPARATOR) {
            let granted = self.cx.granted_dlc.iter().any(|d| d == dlc)
                || self.cx.build.requires_dlc.iter().any(|d| d == dlc);
            if !granted {
                errors.push(
                    error(
                        "E1342",
                        format!("{what} `{id}` needs the DLC \"{dlc}\""),
                        span,
                    )
                    .with_help(format!(
                        "put it inside `withDlc \"{dlc}\" {{ army {{ … }} }}`, or add \"{dlc}\" to \
                         `requires_dlc` in mod.toml if the mod needs that DLC"
                    )),
                );
            }
        }
    }
}

struct Template<'a> {
    decl: &'a IrDecl,
    /// MARCH name (after `template`).
    key: String,
    /// The game's name.
    game_name: String,
}

fn template_node(t: &Template, dlc: &Dlc, errors: &mut Vec<Diagnostic>) -> PdxNode {
    let d = t.decl;
    let mut body = vec![kv("name", quoted(&t.game_name))];
    if let Some(group) = ident_field(d, "namesGroup") {
        body.push(kv("division_names_group", ident(group)));
    }
    let columns = items(constant(d, "regiments"));
    let span = field_span(d, "regiments");
    if columns.len() > MAX_COLUMNS {
        errors.push(
            error(
                "E1340",
                format!(
                    "template `{}` has {} columns of regiments; the game allows {MAX_COLUMNS}",
                    t.key,
                    columns.len()
                ),
                span,
            )
            .with_help("a division template has at most 5 × 5 regiments and 5 support companies"),
        );
    }
    let mut regiments = Vec::new();
    for (x, column) in columns.iter().enumerate() {
        let rows = items(Some(column));
        if rows.len() > MAX_ROWS {
            errors.push(
                error(
                    "E1340",
                    format!(
                        "column {} of template `{}` has {} regiments; the game allows {MAX_ROWS}",
                        x + 1,
                        t.key,
                        rows.len()
                    ),
                    span,
                )
                .with_help(
                    "a division template has at most 5 × 5 regiments and 5 support companies",
                ),
            );
        }
        for (y, unit) in rows.iter().enumerate() {
            let Some(id) = text_of(unit) else { continue };
            dlc.check("SubUnit", &id, "sub-unit", span, errors);
            regiments.push(block(
                &id,
                vec![
                    kv("x", PdxValue::Int(x as i64)),
                    kv("y", PdxValue::Int(y as i64)),
                ],
            ));
        }
    }
    body.push(block("regiments", regiments));
    let support = items(constant(d, "support"));
    let sspan = field_span(d, "support");
    if support.len() > MAX_SUPPORT {
        errors.push(
            error(
                "E1340",
                format!(
                    "template `{}` has {} support companies; the game allows {MAX_SUPPORT}",
                    t.key,
                    support.len()
                ),
                sspan,
            )
            .with_help("a division template has at most 5 × 5 regiments and 5 support companies"),
        );
    }
    if !support.is_empty() {
        let mut nodes = Vec::new();
        for (y, unit) in support.iter().enumerate() {
            let Some(id) = text_of(unit) else { continue };
            dlc.check("SubUnit", &id, "support company", sspan, errors);
            nodes.push(block(
                &id,
                vec![kv("x", PdxValue::Int(0)), kv("y", PdxValue::Int(y as i64))],
            ));
        }
        body.push(block("support", nodes));
    }
    body.extend(verbatim(d, "body", errors));
    block("division_template", body)
}

fn division_node(
    d: &IrDecl,
    loc: &[IrLoc],
    templates: &[Template],
    errors: &mut Vec<Diagnostic>,
) -> PdxNode {
    let mut body = Vec::new();
    if let Some(name) = header_name(loc, d) {
        body.push(kv("name", quoted(&name)));
    }
    // With a name too (1.20 FIN_1936.txt does this) the name shows and the
    // order still takes its slot in the names group.
    let order = int_field(d, "nameOrder");
    if order > 0 {
        body.push(block(
            "division_name",
            vec![
                kv("is_name_ordered", ident("yes")),
                kv("name_order", PdxValue::Int(order)),
            ],
        ));
    }
    if let Some(p) = constant(d, "at").and_then(text_of) {
        let p = p.parse::<i64>().map(PdxValue::Int).unwrap_or(ident(p));
        body.push(kv("location", p));
    }
    let key = ident_field(d, "template").unwrap_or_default();
    let game_name = match templates.iter().find(|t| t.key == key) {
        Some(t) => t.game_name.clone(),
        None => {
            let known: Vec<&str> = templates.iter().map(|t| t.key.as_str()).collect();
            errors.push(
                error(
                    "E1341",
                    format!("no template `{key}` in this army"),
                    field_span(d, "template"),
                )
                .with_help(if known.is_empty() {
                    "declare it with `template Name { regiments = [[…]] }`".to_string()
                } else {
                    format!("templates of this army: {}", known.join(", "))
                }),
            );
            key.clone()
        }
    };
    body.push(kv("division_template", quoted(&game_name)));
    let experience = percent_field(d, "experience", 0);
    if experience != 0 {
        body.push(kv("start_experience_factor", fixed(experience)));
    }
    let equipment = percent_field(d, "equipment", 1000);
    if equipment != 1000 {
        body.push(kv("start_equipment_factor", fixed(equipment)));
    }
    let manpower = percent_field(d, "manpower", 1000);
    if manpower != 1000 {
        body.push(kv("start_manpower_factor", fixed(manpower)));
    }
    body.extend(verbatim(d, "body", errors));
    block("division", body)
}

fn production_node(
    d: &IrDecl,
    loc: &[IrLoc],
    cx: &ArmyCx,
    dlc: &Dlc,
    errors: &mut Vec<Diagnostic>,
) -> PdxNode {
    let equipment = ident_field(d, "equipment").unwrap_or_default();
    dlc.check(
        "EquipmentType",
        &equipment,
        "equipment",
        field_span(d, "equipment"),
        errors,
    );
    let creator = ident_field(d, "creator").unwrap_or_else(|| cx.tag.to_string());
    let mut eq = vec![
        kv("type", ident(equipment)),
        kv("creator", quoted(&creator)),
    ];
    if let Some(design) = text_field(loc, d, "design") {
        eq.push(kv("version_name", quoted(&design)));
    }
    let mut body = vec![
        block("equipment", eq),
        kv(
            "requested_factories",
            PdxValue::Int(int_field(d, "factories")),
        ),
        kv("progress", fixed(percent_field(d, "progress", 0))),
    ];
    let efficiency = int_field(d, "efficiency");
    if efficiency != 0 {
        body.push(kv("efficiency", PdxValue::Int(efficiency)));
    }
    if let Some(m) = ident_field(d, "manufacturer") {
        body.push(kv("industrial_manufacturer", ident(format!("mio:{m}"))));
    }
    let amount = int_field(d, "amount");
    if amount != 0 {
        body.push(kv("amount", PdxValue::Int(amount)));
    }
    if let Some(name) = text_field(loc, d, "name") {
        body.push(kv("name", quoted(&name)));
    }
    body.extend(verbatim(d, "body", errors));
    block("add_equipment_production", body)
}

/// The wing's nodes in its state's block: `<equipment> = { … }`, then its
/// `name` and `ace`.
fn wing_nodes(
    d: &IrDecl,
    loc: &[IrLoc],
    cx: &ArmyCx,
    dlc: &Dlc,
    errors: &mut Vec<Diagnostic>,
) -> Vec<PdxNode> {
    let equipment = ident_field(d, "equipment").unwrap_or_default();
    dlc.check(
        "EquipmentType",
        &equipment,
        "equipment",
        field_span(d, "equipment"),
        errors,
    );
    let owner = ident_field(d, "owner").unwrap_or_else(|| cx.tag.to_string());
    let mut body = vec![
        kv("owner", quoted(&owner)),
        kv("amount", PdxValue::Int(int_field(d, "amount"))),
    ];
    if let Some(c) = ident_field(d, "creator") {
        body.push(kv("creator", quoted(&c)));
    }
    if let Some(design) = text_field(loc, d, "design") {
        body.push(kv("version_name", quoted(&design)));
    }
    body.extend(verbatim(d, "body", errors));
    let mut out = vec![block(&equipment, body)];
    if let Some(name) = text_field(loc, d, "name") {
        out.push(kv("name", quoted(&name)));
    }
    let ace = verbatim(d, "ace", errors);
    if !ace.is_empty() {
        out.push(block("ace", ace));
    }
    out
}

/// Lowers one `army` declaration (its children are templates, divisions,
/// air wings and production lines; `loc` holds their names).
pub fn lower_army(
    army: &IrDecl,
    loc: &[IrLoc],
    cx: &ArmyCx,
) -> Result<ArmyLowered, Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let dlc = Dlc { cx };
    if !cx.build.game_data {
        warnings.push(
            Diagnostic::warning(
                "W1340",
                "which sub-units and equipment need a DLC is not checked: no game data",
                army.span,
            )
            .with_help("configure the game install (`--game-dir`, MARCH_GAME_DIR) to check them"),
        );
    }
    let of = |kw: &'static str| army.children.iter().filter(move |c| c.construct == kw);

    let mut templates: Vec<Template> = Vec::new();
    for t in of("template") {
        let key = header_name(loc, t).unwrap_or_default();
        if templates.iter().any(|o| o.key == key) {
            errors.push(error(
                "E1341",
                format!("template `{key}` is declared twice in this army"),
                t.span,
            ));
            continue;
        }
        let game_name = text_field(loc, t, "name").unwrap_or_else(|| key.clone());
        templates.push(Template {
            decl: t,
            key,
            game_name,
        });
    }
    for (i, t) in templates.iter().enumerate() {
        if templates[..i].iter().any(|o| o.game_name == t.game_name) {
            errors.push(error(
                "E1341",
                format!(
                    "two templates of this army are named \"{}\" in the game",
                    t.game_name
                ),
                t.decl.span,
            ));
        }
    }

    let mut land: Vec<PdxNode> = templates
        .iter()
        .map(|t| template_node(t, &dlc, &mut errors))
        .collect();
    land.extend(verbatim(army, "body", &mut errors));
    let divisions: Vec<PdxNode> = of("division")
        .map(|d| division_node(d, loc, &templates, &mut errors))
        .collect();
    if !divisions.is_empty() {
        land.push(block("units", divisions));
    }
    let production: Vec<PdxNode> = of("production")
        .map(|p| production_node(p, loc, cx, &dlc, &mut errors))
        .collect();
    if !production.is_empty() {
        land.push(block("instant_effect", production));
    }

    // Wings in written order, wings in a row at the same state in one state
    // block (a state may get several blocks, as in 1.20 ENG_1936_air_bba.txt).
    let mut states: Vec<(String, Vec<PdxNode>)> = Vec::new();
    for w in of("airWing") {
        let state = constant(w, "at").and_then(text_of).unwrap_or_default();
        let nodes = wing_nodes(w, loc, cx, &dlc, &mut errors);
        match states.last_mut().filter(|(s, _)| *s == state) {
            Some((_, list)) => list.extend(nodes),
            None => states.push((state, nodes)),
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let name = oob_name(cx);
    let mut out = ArmyLowered {
        warnings,
        ..ArmyLowered::default()
    };
    if !land.is_empty() {
        out.files.push(OutputFile {
            path: format!("history/units/{name}.txt"),
            nodes: land,
        });
        out.effects.push(kv("set_oob", quoted(&name)));
    }
    if !states.is_empty() {
        let air = format!("{name}_air");
        let wings = states
            .into_iter()
            .map(|(state, nodes)| block(&state, nodes))
            .collect();
        out.files.push(OutputFile {
            path: format!("history/units/{air}.txt"),
            nodes: vec![block("air_wings", wings)],
        });
        out.effects.push(kv("set_air_oob", quoted(&air)));
    }
    Ok(out)
}

/// The `army` hook: a top-level `army for TAG { … }` (until it is a part of
/// a country setup) writes its OOB files for 1936.1.1.
pub(crate) struct ArmyHook;

impl march_gamepack::LoweringHook for ArmyHook {
    /// Template and division names are written into the OOB files, not
    /// localised.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(
        &self,
        input: &march_ir::LoweringInput,
    ) -> Result<march_ir::LoweringOutput, Vec<Diagnostic>> {
        let army = &input.decl;
        let Some(march_ir::ir::IrScopeRef::Literal(tag)) = &army.for_target else {
            return Err(vec![error(
                "E1343",
                "an army needs its country: `army for BEL { … }`",
                army.span,
            )]);
        };
        let cx = ArmyCx {
            mod_id: &input.mod_id,
            tag,
            date: Date(1936, 1, 1),
            variant: None,
            granted_dlc: &[],
            build: &input.build,
        };
        let lowered = lower_army(army, &input.loc, &cx)?;
        Ok(march_ir::LoweringOutput {
            files: lowered.files,
            loc: Vec::new(),
        })
    }

    fn lint(&self, input: &march_ir::LoweringInput) -> Vec<Diagnostic> {
        let army = &input.decl;
        let Some(march_ir::ir::IrScopeRef::Literal(tag)) = &army.for_target else {
            return Vec::new();
        };
        let cx = ArmyCx {
            mod_id: &input.mod_id,
            tag,
            date: Date(1936, 1, 1),
            variant: None,
            granted_dlc: &[],
            build: &input.build,
        };
        lower_army(army, &input.loc, &cx)
            .map(|l| l.warnings)
            .unwrap_or_default()
    }
}
