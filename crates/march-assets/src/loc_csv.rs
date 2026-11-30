//! The translation table as CSV.
//!
//! Layout (one header row, one row per key):
//!
//! ```text
//! key,english,french,german,french_hash,german_hash
//! belgium.title,Liège,Liège,Lüttich,h1f0a…,h1f0a…
//! ```
//!
//! - Column 1 is `key`, column 2 the default language (the source text, for
//!   the translator's reference), then one column per other language, then
//!   one `<language>_hash` column per language: the [`source_hash`] of the
//!   source text that translation was made for. Hash columns go last so
//!   translators can ignore them.
//! - Written as UTF-8 **with** BOM (so Excel detects UTF-8), `,` separated,
//!   CRLF row ends, quotes only where needed.
//! - Read tolerantly: BOM optional, `,`/`;`/tab separator detected from the
//!   header row, CRLF inside cells becomes LF, hash columns optional, empty
//!   rows skipped, empty cells mean "no translation".

use crate::codes;
use march_diagnostics::{Diagnostic, FileId, Span};
use std::collections::{BTreeMap, HashSet};

const BOM: &[u8] = b"\xEF\xBB\xBF";
const HASH_SUFFIX: &str = "_hash";

/// All translations of a project: source text plus one column per language.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocTable {
    /// Language of the source text (`english`).
    pub default_language: String,
    /// Other languages, in column order.
    pub languages: Vec<String>,
    pub rows: Vec<LocRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocRow {
    pub key: String,
    /// Source text in the default language.
    pub source: String,
    /// By language; absent = not translated.
    pub translations: BTreeMap<String, Translation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub text: String,
    /// [`source_hash`] of the source text this translation was made for.
    /// `None` (no hash cell) = unknown, treated as current.
    pub source_hash: Option<String>,
}

impl LocTable {
    pub fn row(&self, key: &str) -> Option<&LocRow> {
        self.rows.iter().find(|r| r.key == key)
    }
}

/// Stable hash of a source text: `h` + 16 lowercase hex digits of the
/// 64-bit FNV-1a hash of its UTF-8 bytes. The `h` keeps spreadsheet
/// programs from reading the cell as a number.
pub fn source_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in text.as_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("h{hash:016x}")
}

/// Writes the table as CSV (see the module docs for the layout).
pub fn write_csv(table: &LocTable) -> Vec<u8> {
    let mut out = BOM.to_vec();
    {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut out);
        let mut header = vec!["key".to_owned(), table.default_language.clone()];
        header.extend(table.languages.iter().cloned());
        header.extend(table.languages.iter().map(|l| format!("{l}{HASH_SUFFIX}")));
        writer.write_record(&header).expect("writing to a Vec");
        for row in &table.rows {
            let mut record = vec![row.key.as_str(), row.source.as_str()];
            let translation = |lang: &String| row.translations.get(lang);
            record.extend(
                table
                    .languages
                    .iter()
                    .map(|l| translation(l).map_or("", |t| t.text.as_str())),
            );
            record.extend(table.languages.iter().map(|l| {
                translation(l)
                    .and_then(|t| t.source_hash.as_deref())
                    .unwrap_or("")
            }));
            writer.write_record(&record).expect("writing to a Vec");
        }
        writer.flush().expect("writing to a Vec");
    }
    out
}

/// Reads a translation CSV. Errors: E1005 (not UTF-8, no `key` header, no
/// default-language column, duplicate column, syntax error, row without a
/// key), E1006 (duplicate key; the first row wins). On E1005 for the file
/// as a whole the returned table is empty.
pub fn read_csv(bytes: &[u8], file: FileId) -> (LocTable, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let (bom_len, body) = match bytes.strip_prefix(BOM) {
        Some(rest) => (BOM.len(), rest),
        None => (0, bytes),
    };
    let at = |offset: u64| {
        let offset = u32::try_from(offset as usize + bom_len).unwrap_or(u32::MAX);
        Span::new(file, offset, offset)
    };
    let malformed =
        |message: String, span: Span| Diagnostic::error(codes::MALFORMED_CSV, message, span);

    let text = match std::str::from_utf8(body) {
        Ok(text) => text,
        Err(e) => {
            let span = at(e.valid_up_to() as u64);
            diags.push(
                malformed("translation file is not valid UTF-8".into(), span)
                    .with_help("save it as \"CSV UTF-8\" in your spreadsheet program"),
            );
            return (LocTable::default(), diags);
        }
    };

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(sniff_delimiter(text))
        .from_reader(text.as_bytes());
    let mut records = reader.records();

    let header = match records.next() {
        Some(Ok(header)) => header,
        Some(Err(e)) => {
            diags.push(malformed(
                format!("cannot read translation file: {e}"),
                at(0),
            ));
            return (LocTable::default(), diags);
        }
        None => {
            diags.push(malformed("translation file is empty".into(), at(0)));
            return (LocTable::default(), diags);
        }
    };
    let names: Vec<&str> = header.iter().map(str::trim).collect();
    if !names.first().is_some_and(|n| n.eq_ignore_ascii_case("key")) {
        diags.push(malformed(
            "the first column of a translation file must be `key`".into(),
            at(0),
        ));
        return (LocTable::default(), diags);
    }
    let Some(default_language) = names.get(1).filter(|n| !n.is_empty()) else {
        diags.push(malformed(
            "the second column must be the default language (e.g. `english`)".into(),
            at(0),
        ));
        return (LocTable::default(), diags);
    };

    // Column index → role.
    let mut seen = HashSet::from([default_language.to_string()]);
    let mut languages: Vec<(usize, String)> = Vec::new();
    let mut hashes: Vec<(usize, String)> = Vec::new();
    let is_language = |name: &str| names[2..].contains(&name);
    for (i, &name) in names.iter().enumerate().skip(2) {
        if name.is_empty() {
            continue; // trailing empty columns spreadsheets like to add
        }
        if !seen.insert(name.to_owned()) {
            diags.push(malformed(format!("column `{name}` appears twice"), at(0)));
            return (LocTable::default(), diags);
        }
        match name.strip_suffix(HASH_SUFFIX) {
            Some(lang) if is_language(lang) => hashes.push((i, lang.to_owned())),
            _ => languages.push((i, name.to_owned())),
        }
    }

    let mut table = LocTable {
        default_language: default_language.to_string(),
        languages: languages.iter().map(|(_, l)| l.clone()).collect(),
        rows: Vec::new(),
    };
    let mut keys: HashSet<String> = HashSet::new();
    for record in records {
        let record = match record {
            Ok(record) => record,
            Err(e) => {
                let offset = e.position().map_or(0, |p| p.byte());
                diags.push(malformed(
                    format!("cannot read translation file: {e}"),
                    at(offset),
                ));
                break;
            }
        };
        let span = at(record.position().map_or(0, |p| p.byte()));
        let cell = |i: usize| record.get(i).unwrap_or("").replace("\r\n", "\n");
        if record.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let key = cell(0).trim().to_owned();
        if key.is_empty() {
            diags.push(malformed("row has text but no key".into(), span));
            continue;
        }
        if !keys.insert(key.clone()) {
            diags.push(Diagnostic::error(
                codes::DUPLICATE_CSV_KEY,
                format!("key `{key}` appears more than once; the first row is used"),
                span,
            ));
            continue;
        }
        let mut row = LocRow {
            key,
            source: cell(1),
            translations: BTreeMap::new(),
        };
        for (i, lang) in &languages {
            let text = cell(*i);
            if text.is_empty() {
                continue;
            }
            let source_hash = hashes
                .iter()
                .find(|(_, l)| l == lang)
                .map(|(h, _)| cell(*h).trim().to_owned())
                .filter(|h| !h.is_empty());
            row.translations
                .insert(lang.clone(), Translation { text, source_hash });
        }
        table.rows.push(row);
    }
    (table, diags)
}

/// `,` unless the header row has none and uses `;` or tabs (spreadsheet
/// programs in some locales save with `;`).
fn sniff_delimiter(text: &str) -> u8 {
    let header = text.lines().next().unwrap_or("");
    [b',', b';', b'\t']
        .into_iter()
        .find(|&d| header.as_bytes().contains(&d))
        .unwrap_or(b',')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str, hash: Option<&str>) -> Translation {
        Translation {
            text: text.into(),
            source_hash: hash.map(Into::into),
        }
    }

    fn table() -> LocTable {
        LocTable {
            default_language: "english".into(),
            languages: vec!["french".into(), "japanese".into()],
            rows: vec![
                LocRow {
                    key: "city".into(),
                    source: "Liège".into(),
                    translations: BTreeMap::from([
                        ("french".into(), t("Liège", Some(&source_hash("Liège")))),
                        ("japanese".into(), t("日本, \"リエージュ\"", None)),
                    ]),
                },
                LocRow {
                    key: "desc".into(),
                    source: "Line one,\nline \"two\"".into(),
                    translations: BTreeMap::from([(
                        "french".into(),
                        t("Ligne un,\nligne « deux »", Some("habc")),
                    )]),
                },
                LocRow {
                    key: "untranslated".into(),
                    source: "Hello".into(),
                    translations: BTreeMap::new(),
                },
            ],
        }
    }

    fn read_ok(bytes: &[u8]) -> LocTable {
        let (table, diags) = read_csv(bytes, FileId(0));
        assert!(diags.is_empty(), "{diags:?}");
        table
    }

    #[test]
    fn source_hash_is_stable() {
        assert_eq!(source_hash(""), "hcbf29ce484222325");
        assert_eq!(source_hash("a"), "haf63dc4c8601ec8c");
        assert_ne!(source_hash("Liège"), source_hash("Liege"));
    }

    #[test]
    fn csv_round_trip() {
        let bytes = write_csv(&table());
        assert_eq!(read_ok(&bytes), table());
    }

    #[test]
    fn csv_layout() {
        let bytes = write_csv(&table());
        assert!(bytes.starts_with(BOM), "BOM for Excel");
        let text = std::str::from_utf8(&bytes[3..]).unwrap();
        let header = text.split("\r\n").next().unwrap();
        assert_eq!(
            header,
            "key,english,french,japanese,french_hash,japanese_hash"
        );
        assert!(text.contains("\"Line one,\nline \"\"two\"\"\""), "{text}");
        assert!(text.ends_with("untranslated,Hello,,,,\r\n"), "{text}");
    }

    #[test]
    fn reads_without_bom() {
        let bytes = write_csv(&table());
        assert_eq!(read_ok(&bytes[3..]), table());
    }

    #[test]
    fn reads_semicolons_and_crlf_in_cells() {
        let csv = "key;english;french\r\na;\"one\r\ntwo\";\"un\r\ndeux\"\r\n;;\r\nb;x;\r\n";
        let table = read_ok(csv.as_bytes());
        assert_eq!(table.languages, ["french"]);
        assert_eq!(table.rows.len(), 2, "empty row skipped");
        assert_eq!(table.rows[0].source, "one\ntwo");
        assert_eq!(table.rows[0].translations["french"], t("un\ndeux", None));
        assert!(
            table.rows[1].translations.is_empty(),
            "empty cell = missing"
        );
    }

    #[test]
    fn hash_column_without_language_is_a_language() {
        let table = read_ok(b"key,english,old_hash\nk,a,b\n");
        assert_eq!(table.languages, ["old_hash"]);
    }

    #[test]
    fn not_utf8_is_e1005() {
        let (table, diags) = read_csv(b"key,english,french\nk,Li\xe8ge,x\n", FileId(3));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E1005");
        assert_eq!(diags[0].primary.span.file, FileId(3));
        assert_eq!(diags[0].primary.span.start, 23);
        assert!(diags[0].help.as_deref().unwrap().contains("UTF-8"));
        assert!(table.rows.is_empty());
    }

    #[test]
    fn missing_key_header_is_e1005() {
        let (_, diags) = read_csv(b"name,english\nk,a\n", FileId(0));
        assert_eq!(diags[0].code, "E1005");
        let (_, diags) = read_csv(b"key\nk\n", FileId(0));
        assert_eq!(diags[0].code, "E1005");
        let (_, diags) = read_csv(b"", FileId(0));
        assert_eq!(diags[0].code, "E1005");
    }

    #[test]
    fn duplicate_key_is_e1006() {
        let csv = "\u{feff}key,english,french\nk,a,first\nk,b,second\n";
        let (table, diags) = read_csv(csv.as_bytes(), FileId(0));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E1006");
        assert_eq!(diags[0].primary.span.start, 3 + 29, "offset includes BOM");
        assert_eq!(table.rows.len(), 1);
        assert_eq!(table.rows[0].translations["french"].text, "first");
    }
}
