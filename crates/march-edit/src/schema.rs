//! What the editor needs from the pack's construct schemas (read from the
//! pack's `lib/` files): how a construct is named and which of its entries
//! are fields, clauses and blocks.

use march_diagnostics::FileId;
use march_gamepack::GamePack;
use march_syntax::ast::{BodyContext, ClauseSchemaKind, ItemKind, SchemaEntryKind, SchemaName};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub(crate) struct Schema {
    pub name: SchemaName,
    pub fields: Vec<String>,
    /// Clause name → it holds references (`refs` / `refs any`).
    pub clauses: HashMap<String, bool>,
    pub blocks: Vec<String>,
    pub body: Option<BodyContext>,
}

impl Schema {
    /// Declarations of this construct have a generated game ID.
    pub fn id_bearing(&self) -> bool {
        matches!(self.name, SchemaName::IdNumeric | SchemaName::IdPrefixed)
    }

    /// Loose statements form the body (`body: effect|trigger`).
    pub fn statement_body(&self) -> bool {
        matches!(self.body, Some(BodyContext::Effect | BodyContext::Trigger))
    }
}

/// Construct keyword → schema (a `form extend` schema: `extend <keyword>`).
pub(crate) fn load(pack: &dyn GamePack) -> HashMap<String, Schema> {
    let (lib, _) = march_sema::load_pack_lib(pack, FileId(u32::MAX / 2));
    let mut out = HashMap::new();
    for file in lib {
        for item in &file.ast.items {
            let ItemKind::Construct(c) = &item.kind else {
                continue;
            };
            let mut s = Schema {
                name: SchemaName::None,
                fields: Vec::new(),
                clauses: HashMap::new(),
                blocks: Vec::new(),
                body: None,
            };
            for e in &c.entries {
                match &e.kind {
                    SchemaEntryKind::Name(n) => s.name = n.clone(),
                    SchemaEntryKind::Field { name, .. } => s.fields.push(name.text.clone()),
                    SchemaEntryKind::Clause { name, kind, .. } => {
                        let refs = !matches!(kind, ClauseSchemaKind::Trigger);
                        s.clauses.insert(name.text.clone(), refs);
                    }
                    SchemaEntryKind::Block { name, .. } => s.blocks.push(name.text.clone()),
                    SchemaEntryKind::Body(b) => s.body = Some(b.clone()),
                    _ => {}
                }
            }
            // A `form extend` schema has its own key, `extend <keyword>`.
            let key = if c
                .entries
                .iter()
                .any(|e| matches!(e.kind, SchemaEntryKind::FormExtend))
            {
                format!("extend {}", c.keyword.text)
            } else {
                c.keyword.text.clone()
            };
            // An overloaded keyword (`setup BEL` / `setup State(6)`): the
            // entries of every schema.
            match out.get_mut(&key) {
                Some(prev) => {
                    let prev: &mut Schema = prev;
                    prev.fields.extend(s.fields);
                    prev.blocks.extend(s.blocks);
                    prev.clauses.extend(s.clauses);
                }
                None => {
                    out.insert(key, s);
                }
            }
        }
    }
    out
}
