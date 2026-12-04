//! What the server knows about a game pack: its data (effects, triggers,
//! properties, …) and the construct schemas declared in its `lib/` code.

use march_gamepack::GamePack;
use march_gamepack::data::{CallDef, PackData, ParamDef, ParamType, ParamUnit, PropertyDef};
use march_syntax::ast::{
    self, BodyContext, ClauseSchemaKind, ConstructFor, Context, ItemKind, SchemaEntryKind, TypeExpr,
};
use std::path::PathBuf;

pub struct PackInfo {
    pub id: String,
    pub pack: Box<dyn GamePack>,
    pub constructs: Vec<ConstructInfo>,
    /// `.march` files under the pack's `lib/` folder: (path, text).
    pub lib_files: Vec<(PathBuf, String)>,
}

#[derive(Debug, Clone)]
pub struct ConstructInfo {
    pub keyword: String,
    /// `for scope`, `for Country`, or empty.
    pub for_text: String,
    pub doc: String,
    /// (name, type, has default)
    pub fields: Vec<(String, String, bool)>,
    /// (name, `trigger` or `refs Focus`)
    pub clauses: Vec<(String, String)>,
    /// (name, `effect` / `trigger in Country`)
    pub blocks: Vec<(String, String)>,
    pub children: Vec<String>,
    pub body: Option<String>,
    pub defines: Option<String>,
    /// `name object T`: `T` (`Country`, `State` for the two `setup`s).
    pub name_object: Option<String>,
    /// `section kw: T`: (kw, T).
    pub sections: Vec<(String, String)>,
    /// `form extend`: the schema of `extend <keyword> <game object>`.
    pub extend: bool,
}

impl PackInfo {
    pub fn load(pack: Box<dyn GamePack>) -> PackInfo {
        let mut lib_files = Vec::new();
        crate::workspace::walk(pack.lib_dir(), &mut lib_files);
        lib_files.sort();
        let mut constructs = Vec::new();
        let lib_files: Vec<(PathBuf, String)> = lib_files
            .into_iter()
            .filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)))
            .collect();
        for (_, text) in &lib_files {
            let (file, _) = march_syntax::parse(march_diagnostics::FileId(0), text);
            constructs.extend(constructs_of(&file));
        }
        PackInfo {
            id: pack.id().to_owned(),
            pack,
            constructs,
            lib_files,
        }
    }

    pub fn data(&self) -> &PackData {
        self.pack.data()
    }

    /// The plain construct of `keyword` (not its `form extend` one).
    pub fn construct(&self, keyword: &str) -> Option<&ConstructInfo> {
        self.constructs
            .iter()
            .find(|c| c.keyword == keyword && !c.extend)
    }

    /// The `form extend` construct of `keyword`.
    pub fn extend_construct(&self, keyword: &str) -> Option<&ConstructInfo> {
        self.constructs
            .iter()
            .find(|c| c.keyword == keyword && c.extend)
    }

    /// Constructs that can be extended (`extend <keyword> <object>`).
    pub fn extendable(&self) -> impl Iterator<Item = &ConstructInfo> {
        self.constructs.iter().filter(|c| c.extend)
    }

    /// The construct of `keyword` whose `name object` type is
    /// `name_type` (an overloaded keyword such as `setup`), else the first.
    pub fn construct_named(&self, keyword: &str, name_type: &str) -> Option<&ConstructInfo> {
        self.constructs
            .iter()
            .find(|c| {
                c.keyword == keyword && !c.extend && c.name_object.as_deref() == Some(name_type)
            })
            .or_else(|| self.construct(keyword))
    }

    /// The construct a declaration uses: for an overloaded keyword, the
    /// one whose `name object` type its name looks like (`setup State(6)`,
    /// `setup Brabant` → `State`; `setup BEL` → `Country`).
    pub fn construct_of(&self, d: &ast::GenericDecl) -> Option<&ConstructInfo> {
        let kw = d.keyword.text.as_str();
        if d.extend {
            return self.extend_construct(kw);
        }
        let overloaded = self
            .constructs
            .iter()
            .filter(|c| c.keyword == kw && !c.extend)
            .count()
            > 1;
        if !overloaded {
            return self.construct(kw);
        }
        let ty = match &d.name {
            Some(ast::DeclName::Object(e)) => match &e.kind {
                ast::ExprKind::Call { callee, .. } => match &callee.kind {
                    ast::ExprKind::Path(p) if p.len() == 1 => p[0].text.clone(),
                    _ => String::new(),
                },
                ast::ExprKind::Date { .. } => "Date".into(),
                _ => String::new(),
            },
            // A country tag: up to three letters or digits, upper case.
            Some(ast::DeclName::Ident(i))
                if i.text.len() <= 3
                    && i.text
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) =>
            {
                "Country".into()
            }
            Some(ast::DeclName::Ident(_)) => "State".into(),
            _ => String::new(),
        };
        self.construct_named(kw, &ty)
    }
}

/// `List<Focus>` as written.
pub fn type_text(t: &TypeExpr) -> String {
    let mut s = t
        .name
        .iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join(".");
    if !t.args.is_empty() {
        let args: Vec<String> = t.args.iter().map(type_text).collect();
        s.push_str(&format!("<{}>", args.join(", ")));
    }
    s
}

fn constructs_of(file: &ast::SourceFile) -> Vec<ConstructInfo> {
    let mut out = Vec::new();
    let mut doc: Vec<String> = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::DocComment(d) => doc.push(d.text.clone()),
            ItemKind::Construct(c) => {
                out.push(construct_info(c, doc.join("\n")));
                doc.clear();
            }
            _ => doc.clear(),
        }
    }
    out
}

fn construct_info(c: &ast::ConstructDecl, doc: String) -> ConstructInfo {
    let mut info = ConstructInfo {
        keyword: c.keyword.text.clone(),
        for_text: match &c.for_kind {
            None => String::new(),
            Some(ConstructFor::AnyScope) => "for scope".into(),
            Some(ConstructFor::Type(t)) => format!("for {}", type_text(t)),
        },
        doc,
        fields: Vec::new(),
        clauses: Vec::new(),
        blocks: Vec::new(),
        children: Vec::new(),
        body: None,
        defines: None,
        name_object: None,
        sections: Vec::new(),
        extend: false,
    };
    for e in &c.entries {
        match &e.kind {
            SchemaEntryKind::Field { name, ty, default } => {
                info.fields
                    .push((name.text.clone(), type_text(ty), default.is_some()));
            }
            SchemaEntryKind::Clause { name, kind, scope } => {
                let k = match kind {
                    ClauseSchemaKind::Trigger => match scope {
                        Some(t) => format!("trigger in {}", type_text(t)),
                        None => "trigger".to_owned(),
                    },
                    ClauseSchemaKind::Refs(t) => format!("refs {}", type_text(t)),
                    ClauseSchemaKind::RefsAny(t) => format!("refs any {}", type_text(t)),
                };
                info.clauses.push((name.text.clone(), k));
            }
            SchemaEntryKind::Block { name, ctx, scope } => {
                let mut k = match ctx {
                    Context::Effect => "effect".to_owned(),
                    Context::Trigger => "trigger".to_owned(),
                    Context::Modifier => "modifier".to_owned(),
                    Context::Map(key, value) => {
                        format!("map {} -> {}", type_text(key), type_text(value))
                    }
                };
                if let Some(s) = scope {
                    k.push_str(&format!(" in {}", type_text(s)));
                }
                info.blocks.push((name.text.clone(), k));
            }
            SchemaEntryKind::Child { keyword, .. } => info.children.push(keyword.text.clone()),
            SchemaEntryKind::Body(b) => {
                info.body = Some(match b {
                    BodyContext::Effect => "effect".to_owned(),
                    BodyContext::Trigger => "trigger".to_owned(),
                    BodyContext::Decls => "decls".to_owned(),
                    BodyContext::None => "none".to_owned(),
                    BodyContext::Patch => "patch".to_owned(),
                    BodyContext::Map(key, value) => {
                        format!("map {} -> {}", type_text(key), type_text(value))
                    }
                });
            }
            SchemaEntryKind::Defines(d) => info.defines = Some(d.text.clone()),
            SchemaEntryKind::Name(ast::SchemaName::Object(t)) => {
                info.name_object = Some(t.text.clone());
            }
            SchemaEntryKind::Section { keyword, ty } => {
                info.sections.push((keyword.text.clone(), type_text(ty)));
            }
            SchemaEntryKind::FormExtend => info.extend = true,
            SchemaEntryKind::Name(_)
            | SchemaEntryKind::Layout
            | SchemaEntryKind::Lower(_)
            | SchemaEntryKind::From(_)
            | SchemaEntryKind::ScopesByObject
            | SchemaEntryKind::AddsObject { .. } => {}
        }
    }
    info
}

impl ConstructInfo {
    /// Markdown summary for hover and completion docs.
    pub fn markdown(&self) -> String {
        let mut head = if self.extend {
            format!("extend {}", self.keyword)
        } else {
            format!("construct {}", self.keyword)
        };
        if let Some(t) = &self.name_object {
            head.push_str(&format!(" <{t}>"));
        }
        if !self.for_text.is_empty() {
            head.push(' ');
            head.push_str(&self.for_text);
        }
        let mut lines = vec![format!("```march\n{head}\n```")];
        if !self.doc.is_empty() {
            lines.push(self.doc.clone());
        }
        let mut entries = Vec::new();
        if let Some(d) = &self.defines {
            entries.push(format!("- defines `{d}`"));
        }
        for (n, t, default) in &self.fields {
            let opt = if *default { " (optional)" } else { "" };
            entries.push(format!("- field `{n}: {t}`{opt}"));
        }
        for (n, k) in &self.clauses {
            entries.push(format!("- clause `{n}({k})`"));
        }
        for (n, k) in &self.blocks {
            entries.push(format!("- block `{n} {{ }}` ({k})"));
        }
        for c in &self.children {
            entries.push(format!("- child `{c}`"));
        }
        for (s, t) in &self.sections {
            entries.push(format!("- section `{s} <{t}> {{ }}` (the same entries)"));
        }
        if let Some(b) = &self.body {
            entries.push(format!("- body: {b}"));
        }
        if !entries.is_empty() {
            lines.push(entries.join("\n"));
        }
        lines.join("\n\n")
    }
}

/// `Int`, `Country`, `Ideology`, `Event`…
fn param_type_name(ty: &ParamType) -> String {
    match ty {
        ParamType::Int => "Int".to_owned(),
        ParamType::Fixed => "Fixed".to_owned(),
        ParamType::Bool => "Bool".to_owned(),
        ParamType::Ident => "Ident".to_owned(),
        ParamType::String => "String".to_owned(),
        ParamType::Scope(s) | ParamType::Enum(s) | ParamType::Ref(s) => s.clone(),
        ParamType::Raw => "Raw".to_owned(),
    }
}

/// `Int`, `Percent`, `Country`, `Ideology`…
pub fn param_type_text(p: &ParamDef) -> String {
    let base = param_type_name(&p.ty);
    match p.unit {
        Some(ParamUnit::Percent) => "Percent".to_owned(),
        Some(ParamUnit::Days) => "Days".to_owned(),
        None => base,
    }
}

/// The name a pack parameter is written with in MARCH: its `march_name`,
/// else its game name in camelCase (`instant_build` → `instantBuild`).
pub fn param_name(p: &ParamDef) -> String {
    match &p.march_name {
        Some(n) => n.clone(),
        None => march_gamepack::data::camel_case(&p.name),
    }
}

/// `addPoliticalPower(value: Int)`.
pub fn call_signature(c: &CallDef) -> String {
    let params: Vec<String> = c
        .params
        .iter()
        .map(|p| {
            let opt = if p.optional { "?" } else { "" };
            format!("{}{opt}: {}", param_name(p), param_type_text(p))
        })
        .collect();
    format!("{}({})", c.march_name, params.join(", "))
}

pub fn call_markdown(kind: &str, c: &CallDef) -> String {
    let scopes = if c.scopes.is_empty() {
        "any scope".to_owned()
    } else {
        c.scopes.join(", ")
    };
    let mut s = format!(
        "```march\n{kind} {}\n```\nScopes: {scopes} · game: `{}`",
        call_signature(c),
        c.game_name
    );
    if !c.description.is_empty() {
        s.push_str("\n\n");
        s.push_str(&c.description);
    }
    s
}

pub fn property_type(p: &PropertyDef) -> String {
    match (p.unit, &p.ty) {
        (Some(ParamUnit::Percent), _) => "Percent".to_owned(),
        (Some(ParamUnit::Days), _) => "Days".to_owned(),
        (None, Some(ty)) => param_type_name(ty),
        (None, None) => "Int".to_owned(),
    }
}

pub fn property_markdown(data: &PackData, p: &PropertyDef) -> String {
    let mut s = format!(
        "```march\n{}.{}: {}\n```",
        p.scope,
        p.name,
        property_type(p)
    );
    let ops: Vec<&str> = p
        .kinds
        .iter()
        .map(|k| match k {
            march_gamepack::data::Sugar::AddAssign => "`+=` `-=`",
            march_gamepack::data::Sugar::Assign => "`=`",
            march_gamepack::data::Sugar::Compare => "`<` `>` …",
            march_gamepack::data::Sugar::BoolProperty => "condition",
            march_gamepack::data::Sugar::Equals => "`==`",
        })
        .collect();
    if !ops.is_empty() {
        s.push_str(&format!("\nOperators: {}", ops.join(", ")));
    }
    if let Some(e) = p.effect.as_deref().and_then(|e| data.effect(e)) {
        s.push_str(&format!("\n\nEffect `{}`: {}", e.game_name, e.description));
    }
    if let Some(t) = p.trigger.as_deref().and_then(|t| data.trigger(t)) {
        s.push_str(&format!("\n\nTrigger `{}`: {}", t.game_name, t.description));
    }
    s
}

/// Names whose meaning is fixed by contract 1 (§2.3, §4, §5.1).
pub const KEYWORDS: &[&str] = &[
    "import",
    "pub",
    "let",
    "var",
    "const",
    "effect",
    "trigger",
    "comptime",
    "fn",
    "class",
    "extend",
    "construct",
    "extern",
    "static",
    "assert",
    "if",
    "else",
    "for",
    "in",
    "where",
    "while",
    "return",
    "true",
    "false",
    "paradox",
    "this",
];

pub const PREDECLARED: &[&str] = &["root", "prev", "from"];

pub const BUILTIN_TYPES: &[&str] = &[
    "Bool", "Int", "Fixed", "Percent", "Days", "String", "Ident", "List",
];

/// (name, signature, description)
pub const ATTRIBUTES: &[(&str, &str, &str)] = &[
    ("id", "@id(\"x\") / @id(12)", "Pin the generated ID."),
    (
        "layout",
        "@layout(below: X) / @layout(x: 3, y: 2) / @layout(dx: 1, dy: 0)",
        "Placement override for constructs whose schema enables layout.",
    ),
    (
        "renamedFrom",
        "@renamedFrom(Old)",
        "Keep the old generated ID (save compatibility).",
    ),
    (
        "deprecated",
        "@deprecated(\"msg\")",
        "Warning W0501 at each use.",
    ),
    (
        "allow",
        "@allow(lintName, …)",
        "Silence the named warnings inside.",
    ),
    (
        "debugOnly",
        "@debugOnly",
        "Only included in `--debug` builds.",
    ),
    (
        "inline",
        "@inline",
        "Always inline this effect/trigger function.",
    ),
    (
        "scriptedEffect",
        "@scriptedEffect",
        "Always emit one scripted effect/trigger for this function.",
    ),
    (
        "if",
        "@if(expr)",
        "Include only if `expr` (compile-time) is true; `@if(…) { … }` is a conditional group.",
    ),
    (
        "file",
        "@file(\"path\")",
        "Output file for a top-level `paradox { }` block.",
    ),
];
