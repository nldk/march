//! Inside a declaration that changes a game object (`body: patch` with
//! `name object T`, e.g. `setup BEL { … }`, `setup State(6) { … }`): the
//! game's own value of the field under the cursor ("game: 70%"), read from
//! the game's file with the pack's `StartData` at the first bookmark (or
//! the date of an enclosing `at <date>` section), for a player with every
//! DLC.

use crate::analysis::Analysis;
use crate::hover::Word;
use crate::pack::PackInfo;
use crate::walk::decl_chain;
use march_diagnostics::FileId;
use march_gamepack::start::{Date, DlcSet};
use march_syntax::ast::{DeclName, ExprKind, GenericDecl};

/// The game object a patch declaration names.
enum Target {
    /// A tag (`setup BEL`).
    Tag(String),
    /// A numbered object (`setup State(6)`).
    Numbered(u32),
}

fn target(d: &GenericDecl) -> Option<Target> {
    match d.name.as_ref()? {
        DeclName::Ident(i) => Some(Target::Tag(i.text.clone())),
        DeclName::Object(e) => match &e.kind {
            ExprKind::Call { args, .. } => match &args.first()?.value.kind {
                ExprKind::Int(n) => u32::try_from(*n).ok().map(Target::Numbered),
                _ => None,
            },
            _ => None,
        },
        DeclName::Str(_) => None,
    }
}

/// The headers of the blocks still open at the end of `text` (`setup BEL`,
/// `politics`, `at 1939.1.1`), outermost first. Strings and `//` comments
/// are skipped.
fn open_blocks(text: &str) -> Vec<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut header = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                header.push('"');
                while let Some(s) = chars.next() {
                    header.push(s);
                    if s == '\\' {
                        chars.next();
                    } else if s == '"' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                for s in chars.by_ref() {
                    if s == '\n' {
                        break;
                    }
                }
                header.clear();
            }
            '{' => {
                stack.push(header.trim().to_owned());
                header.clear();
            }
            '}' => {
                stack.pop();
                header.clear();
            }
            ';' | '\n' | '=' => header.clear(),
            c => header.push(c),
        }
    }
    stack
}

/// The date of the innermost `at <date>` declaration around the cursor.
fn date_of_chain(chain: &[&GenericDecl]) -> Option<Date> {
    chain.iter().rev().find_map(|d| date_of(d))
}

fn date_of(d: &GenericDecl) -> Option<Date> {
    match &d.name {
        Some(DeclName::Object(e)) => match e.kind {
            ExprKind::Date { year, month, day } => {
                Some(Date(u16::try_from(year).ok()?, month as u8, day as u8))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether `word` is followed by `=`, `+=`, `-=` or `{` (a field or block
/// being written, not a value).
fn written(text: &str, word: &Word) -> bool {
    let rest = text[word.end as usize..].trim_start_matches([' ', '\t']);
    rest.starts_with('=')
        || rest.starts_with("+=")
        || rest.starts_with("-=")
        || rest.starts_with('{')
}

impl Analysis {
    /// "game: …" for the field at `word`, when it is in a patch
    /// declaration and the game is installed.
    pub(crate) fn game_value_hover(&mut self, id: FileId, word: &Word) -> Option<String> {
        let pack = self.pack_for(id)?;
        let install = self.install_of(&pack)?;
        let doc = self.doc(id);
        if word.attribute || !written(&doc.text, word) {
            return None;
        }
        let chain = decl_chain(&doc.ast, word.start);
        let top = *chain.first()?;
        let info = pack.construct_of(top)?;
        if info.body.as_deref() != Some("patch") {
            return None;
        }
        let target = target(top)?;
        let sections: Vec<&str> = info.sections.iter().map(|(k, _)| k.as_str()).collect();
        let mut path: Vec<String> = Vec::new();
        let mut at = date_of_chain(&chain);
        let mut inner = info;
        // The blocks around the word inside the declaration's body
        // (`politics {`, `at 1939.1.1 {`), from its text: nested entries
        // are blocks or declarations alike.
        let body_start = top.keyword.span.end as usize;
        for header in open_blocks(&doc.text[body_start..word.start as usize])
            .iter()
            .skip(1)
        {
            let mut words = header.split_whitespace();
            let Some(kw) = words.next() else { continue };
            if sections.contains(&kw) {
                if let Some(d) = words.next().and_then(Date::parse) {
                    at = Some(d);
                }
            } else {
                path.push(kw.to_owned());
                inner = pack.construct(kw)?;
            }
        }
        // Only fields and blocks have a game value (not `politics {`).
        let entry = inner.fields.iter().any(|(n, _, _)| *n == word.text)
            || inner.blocks.iter().any(|(n, _)| *n == word.text);
        if !entry {
            return None;
        }
        path.push(word.text.clone());
        let field = path.join(".");
        game_value(&pack, &install, &target, at, &field)
    }
}

fn game_value(
    pack: &PackInfo,
    install: &std::path::Path,
    target: &Target,
    at: Option<Date>,
    field: &str,
) -> Option<String> {
    let start = pack.pack.start_data(install)?;
    let rel = match target {
        Target::Tag(t) => start.country_file(t)?,
        Target::Numbered(n) => start.state_file(*n)?,
    };
    let text = std::fs::read_to_string(install.join(&rel)).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    let (nodes, _) = march_pdx::reader::read_script_verbatim(text, FileId(0));
    let date = at
        .or_else(|| start.bookmarks().first().map(|b| b.date))
        .unwrap_or(Date(1, 1, 1));
    let dlc = DlcSet::all(&start.dlcs());
    let value = match target {
        Target::Tag(t) => start
            .read_country_start(t, &nodes, date, &dlc)
            .value_text(field),
        Target::Numbered(_) => start.read_state(&nodes, date, &dlc).value_text(field),
    };
    let shown = rel.to_string_lossy().replace('\\', "/");
    Some(match value {
        Some(v) => format!("game: `{v}` (at {date}, every DLC; `{shown}`)"),
        None => format!("game: not set (at {date}; `{shown}`)"),
    })
}
