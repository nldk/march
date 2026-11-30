//! Translation workflow over [`LocTable`]: export for translators, import
//! their work, build per-language [`LocFile`]s, report what is missing or
//! stale.
//!
//! The table stored in the project's `loc/` folder is the record of all
//! translations. Each translation remembers the [`source_hash`] of the
//! source text it was made for; when the source text changes, the hash no
//! longer matches and the translation is **stale** (still used, but
//! reported) until a translator updates it.

use crate::codes;
use crate::loc_csv::{LocRow, LocTable, Translation, source_hash};
use march_diagnostics::{Diagnostic, Span};
use march_pdx::LocFile;
use std::collections::{HashMap, HashSet};

/// Refreshes the table from the current source text: one row per source
/// entry in source order, source column = current text, translations and
/// their hashes kept from `store`. Rows for keys the source no longer has
/// are dropped (see [`TranslationReport::obsolete`] to list them first).
/// Languages: `languages` in order, then any other language of `store`.
pub fn export(source: &LocFile, store: Option<&LocTable>, languages: &[String]) -> LocTable {
    let stored = store.map(|s| s.languages.as_slice()).unwrap_or_default();
    let by_key: HashMap<&str, &LocRow> = store
        .map(|s| s.rows.iter().map(|r| (r.key.as_str(), r)).collect())
        .unwrap_or_default();
    LocTable {
        default_language: source.language.clone(),
        languages: merge_languages(&source.language, languages, stored),
        rows: source
            .entries
            .iter()
            .map(|(key, text)| LocRow {
                key: key.clone(),
                source: text.clone(),
                translations: by_key
                    .get(key.as_str())
                    .map(|r| r.translations.clone())
                    .unwrap_or_default(),
            })
            .collect(),
    }
}

/// `first` then `second`, without duplicates and without `default`.
fn merge_languages(default: &str, first: &[String], second: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for lang in first.iter().chain(second) {
        if lang != default && !out.contains(lang) {
            out.push(lang.clone());
        }
    }
    out
}

/// Merges a table returned by a translator into `store` and returns the new
/// store. For every non-empty translation cell in `incoming`:
/// - text differs from the store's translation → saved with the hash of the
///   source text in `incoming`'s row (what the translator saw);
/// - text unchanged, or the store has no translation there → keeps
///   `incoming`'s hash cell; if that cell is empty (an export leaves it empty
///   for untranslated texts; a translator may clear it to confirm that an
///   unchanged translation is still right), the hash of `incoming`'s source
///   is recorded.
///
/// Empty cells never delete a translation. Rows unknown to the store are
/// added; the store's source column and row order are kept.
pub fn import(store: Option<&LocTable>, incoming: &LocTable) -> LocTable {
    let mut merged = store.cloned().unwrap_or_else(|| LocTable {
        default_language: incoming.default_language.clone(),
        ..LocTable::default()
    });
    merged.languages = merge_languages(
        &merged.default_language,
        &merged.languages,
        &incoming.languages,
    );
    let mut index: HashMap<String, usize> = merged
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.key.clone(), i))
        .collect();
    for row in &incoming.rows {
        let i = *index.entry(row.key.clone()).or_insert_with(|| {
            merged.rows.push(LocRow {
                key: row.key.clone(),
                source: row.source.clone(),
                translations: Default::default(),
            });
            merged.rows.len() - 1
        });
        let target = &mut merged.rows[i];
        for (lang, incoming_t) in &row.translations {
            let changed = target
                .translations
                .get(lang)
                .is_some_and(|stored| stored.text != incoming_t.text);
            let source_hash = match &incoming_t.source_hash {
                Some(hash) if !changed => hash.clone(),
                _ => source_hash(&row.source),
            };
            target.translations.insert(
                lang.clone(),
                Translation {
                    text: incoming_t.text.clone(),
                    source_hash: Some(source_hash),
                },
            );
        }
    }
    merged
}

/// What to write for a key that has no translation in a language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// The source text (players see the default language).
    Source,
    /// Nothing (the game shows the key or its own fallback).
    Omit,
}

/// One localisation file per language of the table (except the default
/// language, which comes from `source`), with the keys of `source` in its
/// order. Stale translations are used as they are.
pub fn to_loc_files(table: &LocTable, source: &LocFile, fallback: Fallback) -> Vec<LocFile> {
    let by_key = rows_by_key(table);
    table
        .languages
        .iter()
        .filter(|lang| **lang != source.language)
        .map(|lang| LocFile {
            language: lang.clone(),
            entries: source
                .entries
                .iter()
                .filter_map(|(key, text)| {
                    let translated = by_key
                        .get(key.as_str())
                        .and_then(|r| r.translations.get(lang))
                        .map(|t| t.text.clone());
                    let text = match fallback {
                        Fallback::Source => Some(translated.unwrap_or_else(|| text.clone())),
                        Fallback::Omit => translated,
                    };
                    text.map(|text| (key.clone(), text))
                })
                .collect(),
        })
        .collect()
}

fn rows_by_key(table: &LocTable) -> HashMap<&str, &LocRow> {
    table.rows.iter().map(|r| (r.key.as_str(), r)).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationReport {
    pub languages: Vec<LanguageReport>,
    /// Keys in the table that the source no longer has.
    pub obsolete: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageReport {
    pub language: String,
    /// Number of source entries.
    pub total: usize,
    /// Entries with a translation (stale ones included).
    pub translated: usize,
    /// Keys without a translation, in source order.
    pub missing: Vec<String>,
    /// Keys whose translation was made for a different source text.
    pub stale: Vec<String>,
}

/// Missing and stale translations per language (`languages` in order, then
/// any other language of the table).
pub fn report(table: &LocTable, source: &LocFile, languages: &[String]) -> TranslationReport {
    let by_key = rows_by_key(table);
    let languages = merge_languages(&source.language, languages, &table.languages)
        .into_iter()
        .map(|language| {
            let mut missing = Vec::new();
            let mut stale = Vec::new();
            for (key, text) in &source.entries {
                let translation = by_key
                    .get(key.as_str())
                    .and_then(|r| r.translations.get(&language));
                match translation {
                    None => missing.push(key.clone()),
                    Some(Translation {
                        source_hash: Some(hash),
                        ..
                    }) if *hash != source_hash(text) => stale.push(key.clone()),
                    Some(_) => {}
                }
            }
            LanguageReport {
                total: source.entries.len(),
                translated: source.entries.len() - missing.len(),
                language,
                missing,
                stale,
            }
        })
        .collect();
    let keys: HashSet<&str> = source.entries.iter().map(|(k, _)| k.as_str()).collect();
    TranslationReport {
        languages,
        obsolete: table
            .rows
            .iter()
            .filter(|r| !keys.contains(r.key.as_str()))
            .map(|r| r.key.clone())
            .collect(),
    }
}

/// `` `a`, `b`, `c` `` and "and N more" after five keys.
fn key_list(keys: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut list = keys
        .iter()
        .take(SHOWN)
        .map(|k| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    if keys.len() > SHOWN {
        list.push_str(&format!(" and {} more", keys.len() - SHOWN));
    }
    list
}

impl TranslationReport {
    /// One W1003 (missing) and one W1004 (stale) per language that has any,
    /// and one W1005 if there are obsolete keys. `span` is where to point
    /// (usually the translation file).
    pub fn to_diagnostics(&self, span: Span) -> Vec<Diagnostic> {
        let mut diags = Vec::new();
        for lang in &self.languages {
            if !lang.missing.is_empty() {
                diags.push(
                    Diagnostic::warning(
                        codes::MISSING_TRANSLATIONS,
                        format!(
                            "{}: {} of {} texts are not translated: {}",
                            lang.language,
                            lang.missing.len(),
                            lang.total,
                            key_list(&lang.missing)
                        ),
                        span,
                    )
                    .with_help("run the localisation export and send the file to a translator"),
                );
            }
            if !lang.stale.is_empty() {
                diags.push(
                    Diagnostic::warning(
                        codes::STALE_TRANSLATIONS,
                        format!(
                            "{}: {} translations were made for an older source text: {}",
                            lang.language,
                            lang.stale.len(),
                            key_list(&lang.stale)
                        ),
                        span,
                    )
                    .with_help(format!(
                        "update them, or clear their `{}_hash` cells to confirm they are still right",
                        lang.language
                    )),
                );
            }
        }
        if !self.obsolete.is_empty() {
            diags.push(Diagnostic::warning(
                codes::OBSOLETE_TRANSLATIONS,
                format!(
                    "{} translated keys no longer exist in the source: {}",
                    self.obsolete.len(),
                    key_list(&self.obsolete)
                ),
                span,
            ));
        }
        diags
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loc_csv::{read_csv, write_csv};
    use march_diagnostics::FileId;
    use std::collections::BTreeMap;

    fn source(entries: &[(&str, &str)]) -> LocFile {
        LocFile {
            language: "english".into(),
            entries: entries
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    fn langs(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    fn tr(text: &str, src: &str) -> Translation {
        Translation {
            text: text.into(),
            source_hash: Some(source_hash(src)),
        }
    }

    fn store() -> LocTable {
        LocTable {
            default_language: "english".into(),
            languages: langs(&["german", "french"]),
            rows: vec![
                LocRow {
                    key: "a".into(),
                    source: "Old A".into(),
                    translations: BTreeMap::from([("french".into(), tr("Vieux A", "Old A"))]),
                },
                LocRow {
                    key: "gone".into(),
                    source: "Gone".into(),
                    translations: BTreeMap::from([("french".into(), tr("Parti", "Gone"))]),
                },
                LocRow {
                    key: "b".into(),
                    source: "B".into(),
                    translations: BTreeMap::from([("french".into(), tr("B fr", "B"))]),
                },
            ],
        }
    }

    #[test]
    fn export_keeps_translations_and_hashes() {
        let src = source(&[("b", "B"), ("a", "New A"), ("c", "C")]);
        let table = export(&src, Some(&store()), &langs(&["french", "dutch"]));
        assert_eq!(table.default_language, "english");
        assert_eq!(table.languages, ["french", "dutch", "german"]);
        let keys: Vec<_> = table.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["b", "a", "c"]);
        let a = table.row("a").unwrap();
        assert_eq!(a.source, "New A");
        assert_eq!(
            a.translations["french"],
            tr("Vieux A", "Old A"),
            "old hash kept"
        );
        assert!(table.row("c").unwrap().translations.is_empty());
    }

    #[test]
    fn export_without_store() {
        let table = export(&source(&[("a", "A")]), None, &langs(&["french", "english"]));
        assert_eq!(
            table.languages,
            ["french"],
            "default language is not a column twice"
        );
        assert_eq!(table.rows[0].source, "A");
    }

    #[test]
    fn import_changed_cell_gets_new_hash() {
        let mut incoming = export(&source(&[("a", "New A"), ("b", "B")]), Some(&store()), &[]);
        incoming.rows[0]
            .translations
            .get_mut("french")
            .unwrap()
            .text = "Nouveau A".into();
        let merged = import(Some(&store()), &incoming);
        let a = merged.row("a").unwrap();
        assert_eq!(a.translations["french"], tr("Nouveau A", "New A"));
        assert_eq!(a.source, "Old A", "store source column kept");
        assert_eq!(
            merged.row("b").unwrap().translations["french"],
            tr("B fr", "B")
        );
        assert!(merged.row("gone").is_some(), "import never drops rows");
    }

    #[test]
    fn import_cleared_hash_confirms() {
        let mut incoming = export(&source(&[("a", "New A")]), Some(&store()), &[]);
        incoming.rows[0]
            .translations
            .get_mut("french")
            .unwrap()
            .source_hash = None;
        let merged = import(Some(&store()), &incoming);
        assert_eq!(
            merged.row("a").unwrap().translations["french"],
            tr("Vieux A", "New A")
        );
    }

    #[test]
    fn import_adds_rows_languages_and_never_deletes() {
        let mut incoming = LocTable {
            default_language: "english".into(),
            languages: langs(&["french", "dutch"]),
            rows: vec![
                LocRow {
                    key: "b".into(),
                    source: "B".into(),
                    translations: BTreeMap::new(), // french cell emptied
                },
                LocRow {
                    key: "new".into(),
                    source: "New".into(),
                    translations: BTreeMap::new(),
                },
            ],
        };
        incoming.rows[1].translations.insert(
            "dutch".into(),
            Translation {
                text: "Nieuw".into(),
                source_hash: None,
            },
        );
        let merged = import(Some(&store()), &incoming);
        assert_eq!(merged.languages, ["german", "french", "dutch"]);
        assert_eq!(merged.row("b").unwrap().translations["french"].text, "B fr");
        let new = merged.row("new").unwrap();
        assert_eq!(new.source, "New");
        assert_eq!(new.translations["dutch"], tr("Nieuw", "New"));
        assert_eq!(merged.rows.last().unwrap().key, "new");
    }

    #[test]
    fn import_without_store() {
        let incoming = export(&source(&[("a", "A")]), Some(&store()), &[]);
        let merged = import(None, &incoming);
        assert_eq!(
            merged.row("a").unwrap().translations["french"],
            tr("Vieux A", "Old A")
        );
    }

    #[test]
    fn report_missing_and_stale() {
        let src = source(&[("a", "New A"), ("b", "B"), ("c", "C")]);
        let mut table = store();
        table.rows[2].translations.insert(
            "german".into(),
            Translation {
                text: "B de".into(),
                source_hash: None,
            },
        );
        let report = report(&table, &src, &langs(&["french"]));
        assert_eq!(report.obsolete, ["gone"]);
        let [french, german] = &report.languages[..] else {
            panic!("{report:?}")
        };
        assert_eq!(french.language, "french");
        assert_eq!((french.total, french.translated), (3, 2));
        assert_eq!(french.missing, ["c"]);
        assert_eq!(french.stale, ["a"]);
        assert_eq!(german.language, "german");
        assert_eq!(german.missing, ["a", "c"]);
        assert!(german.stale.is_empty(), "no hash = trusted");

        let span = Span::new(FileId(4), 0, 0);
        let diags = report.to_diagnostics(span);
        let codes: Vec<_> = diags.iter().map(|d| d.code).collect();
        assert_eq!(codes, ["W1003", "W1004", "W1003", "W1005"]);
        assert!(diags[0].message.contains("french"), "{}", diags[0].message);
        assert!(diags[0].message.contains("1 of 3"), "{}", diags[0].message);
        assert!(diags[1].message.contains("`a`"), "{}", diags[1].message);
        assert!(diags.iter().all(|d| d.primary.span == span));
    }

    #[test]
    fn to_loc_files_fallback() {
        let src = source(&[("a", "New A"), ("c", "C")]);
        let files = to_loc_files(&store(), &src, Fallback::Source);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].language, "german");
        assert_eq!(
            files[0].entries,
            [("a".into(), "New A".into()), ("c".into(), "C".into())]
        );
        assert_eq!(files[1].language, "french");
        assert_eq!(
            files[1].entries,
            [("a".into(), "Vieux A".into()), ("c".into(), "C".into())]
        );
        let files = to_loc_files(&store(), &src, Fallback::Omit);
        assert!(files[0].entries.is_empty());
        assert_eq!(files[1].entries, [("a".to_string(), "Vieux A".to_string())]);
    }

    #[test]
    fn full_round_trip_through_csv() {
        let src = source(&[
            ("city", "Liège"),
            ("quote", "He said \"no\", then left."),
            ("lines", "First\nSecond"),
        ]);
        let exported = export(&src, None, &langs(&["french", "japanese"]));
        let bytes = write_csv(&exported);

        // A translator fills in cells in a spreadsheet program, which saves
        // CRLF line ends inside cells.
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        let filled = text
            .replace("city,Liège,,,", "city,Liège,Liège,日本のリエージュ,")
            .replace(
                "\"First\nSecond\",,,",
                "\"First\nSecond\",\"Un,\r\n\"\"deux\"\"\",,",
            );
        let (incoming, diags) = read_csv(filled.as_bytes(), FileId(0));
        assert!(diags.is_empty(), "{diags:?}");

        let store = import(None, &incoming);
        let files = to_loc_files(&store, &src, Fallback::Omit);
        assert_eq!(files[0].language, "french");
        assert_eq!(
            files[0].entries,
            [
                ("city".to_string(), "Liège".to_string()),
                ("lines".to_string(), "Un,\n\"deux\"".to_string()),
            ]
        );
        assert_eq!(
            files[1].entries,
            [("city".to_string(), "日本のリエージュ".to_string())]
        );

        let r = report(&store, &src, &[]);
        assert_eq!(r.languages[0].missing, ["quote"]);
        assert!(r.languages[0].stale.is_empty());

        // The source changes: the French translation of `city` becomes stale.
        let src2 = source(&[
            ("city", "Liège (city)"),
            ("quote", "x"),
            ("lines", "First\nSecond"),
        ]);
        let refreshed = export(&src2, Some(&store), &[]);
        let (reread, diags) = read_csv(&write_csv(&refreshed), FileId(0));
        assert!(diags.is_empty());
        assert_eq!(reread, refreshed);
        let r = report(&reread, &src2, &[]);
        assert_eq!(r.languages[0].stale, ["city"]);
        assert_eq!(r.languages[1].stale, ["city"]);
    }
}
