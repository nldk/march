//! The LSP message loop (synchronous, `lsp-server`) and conversion between
//! LSP types and [`Analysis`] queries.

use crate::analysis::{Analysis, Semantics, SyntaxOnly};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidChangeWatchedFiles, DidCloseTextDocument, DidOpenTextDocument,
    LogMessage, Notification as _, PublishDiagnostics,
};
use lsp_types::request::{
    Completion, DocumentSymbolRequest, Formatting, GotoDefinition, HoverRequest, Request as _,
    SemanticTokensFullRequest,
};
use lsp_types::{
    CompletionOptions, DiagnosticRelatedInformation, DiagnosticSeverity, Location,
    LogMessageParams, MessageType, NumberOrString, OneOf, PublishDiagnosticsParams,
    ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, TextEdit, Url,
};
use march_build::session::PackRegistration;
use march_build::tools::LanguageServer;
use march_diagnostics::{Diagnostic, FileId, Severity};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

pub struct Config {
    /// Game packs to choose from by `mod.game`; files outside a project use
    /// the first one.
    pub packs: &'static [PackRegistration],
    /// Builds the semantic layer (the type checker once it exists).
    pub semantics: fn() -> Box<dyn Semantics>,
}

impl Config {
    pub fn new(packs: &'static [PackRegistration]) -> Config {
        Config {
            packs,
            semantics: || Box::new(SyntaxOnly),
        }
    }
}

/// `march lsp`: the server on stdin/stdout.
pub struct MarchLanguageServer {
    pub packs: &'static [PackRegistration],
    /// Builds the semantic layer ([`Config::semantics`]).
    pub semantics: fn() -> Box<dyn Semantics>,
}

impl LanguageServer for MarchLanguageServer {
    fn run(&self) -> Result<(), String> {
        let (connection, io) = Connection::stdio();
        let config = Config {
            packs: self.packs,
            semantics: self.semantics,
        };
        run(connection, config)?;
        io.join().map_err(|e| e.to_string())
    }
}

fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
        document_formatting_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        definition_provider: Some(OneOf::Left(true)),
        semantic_tokens_provider: Some(
            lsp_types::SemanticTokensOptions {
                legend: crate::semantic::legend(),
                full: Some(lsp_types::SemanticTokensFullOptions::Bool(true)),
                range: None,
                work_done_progress_options: Default::default(),
            }
            .into(),
        ),
        hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec!["@".into(), ".".into()]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Runs the server on `connection` until the client sends `shutdown` and
/// `exit` (or disconnects).
pub fn run(connection: Connection, config: Config) -> Result<(), String> {
    let caps = serde_json::to_value(capabilities()).map_err(|e| e.to_string())?;
    connection.initialize(caps).map_err(|e| e.to_string())?;
    let mut server = Server {
        conn: &connection,
        analysis: Analysis::new((config.semantics)(), config.packs),
        dirty: BTreeSet::new(),
        uris: HashMap::new(),
    };
    while let Ok(msg) = connection.receiver.recv() {
        match msg {
            Message::Request(req) => {
                if connection
                    .handle_shutdown(&req)
                    .map_err(|e| e.to_string())?
                {
                    return Ok(());
                }
                let resp = server.request(req);
                server.send(Message::Response(resp));
            }
            Message::Notification(n) => server.notification(n),
            Message::Response(_) => {}
        }
        // Debounce: publish once the queue of pending edits is drained.
        if connection.receiver.is_empty() {
            server.publish_diagnostics();
        }
        server.log_pack_errors();
    }
    Ok(())
}

struct Server<'c> {
    conn: &'c Connection,
    analysis: Analysis,
    /// Files whose diagnostics must be (re)published.
    dirty: BTreeSet<FileId>,
    /// URIs as the client sent them, for files it opened.
    uris: HashMap<FileId, Url>,
}

fn path_of(uri: &Url) -> PathBuf {
    uri.to_file_path()
        .unwrap_or_else(|_| PathBuf::from(uri.as_str()))
}

fn params<P: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<P, Response> {
    serde_json::from_value(value).map_err(|e| {
        Response::new_err(
            lsp_server::RequestId::from(0),
            ErrorCode::InvalidParams as i32,
            e.to_string(),
        )
    })
}

impl Server<'_> {
    fn send(&self, msg: Message) {
        // The client went away; the loop ends on the next receive.
        let _ = self.conn.sender.send(msg);
    }

    fn uri(&self, id: FileId) -> Option<Url> {
        self.uris
            .get(&id)
            .cloned()
            .or_else(|| Url::from_file_path(&self.analysis.doc(id).path).ok())
    }

    fn log_pack_errors(&mut self) {
        for message in std::mem::take(&mut self.analysis.pack_errors) {
            let p = LogMessageParams {
                typ: MessageType::ERROR,
                message,
            };
            self.send(Message::Notification(Notification::new(
                LogMessage::METHOD.to_owned(),
                p,
            )));
        }
    }

    fn notification(&mut self, n: Notification) {
        match n.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let Ok(p) = params::<lsp_types::DidOpenTextDocumentParams>(n.params) else {
                    return;
                };
                let doc = p.text_document;
                let id = self.analysis.open(&path_of(&doc.uri), doc.text);
                self.uris.insert(id, doc.uri);
                self.dirty.insert(id);
            }
            DidChangeTextDocument::METHOD => {
                let Ok(p) = params::<lsp_types::DidChangeTextDocumentParams>(n.params) else {
                    return;
                };
                // Full sync: the last change holds the whole text.
                if let Some(change) = p.content_changes.into_iter().last() {
                    let id = self
                        .analysis
                        .change(&path_of(&p.text_document.uri), change.text);
                    self.dirty.insert(id);
                }
            }
            DidChangeWatchedFiles::METHOD => {
                let Ok(p) = params::<lsp_types::DidChangeWatchedFilesParams>(n.params) else {
                    return;
                };
                for change in p.changes {
                    self.analysis.disk_changed(&path_of(&change.uri));
                }
            }
            DidCloseTextDocument::METHOD => {
                let Ok(p) = params::<lsp_types::DidCloseTextDocumentParams>(n.params) else {
                    return;
                };
                if let Some(id) = self.analysis.close(&path_of(&p.text_document.uri)) {
                    self.dirty.insert(id);
                }
            }
            _ => return,
        }
        // Semantic diagnostics of one file can depend on every other file.
        self.dirty.extend(self.analysis.open_files());
    }

    fn publish_diagnostics(&mut self) {
        for id in std::mem::take(&mut self.dirty) {
            let Some(uri) = self.uri(id) else { continue };
            let doc = self.analysis.doc(id);
            let diagnostics = if doc.open {
                let diags = self.analysis.diagnostics(id);
                let doc = self.analysis.doc(id);
                diags
                    .iter()
                    .map(|d| to_lsp_diagnostic(d, &uri, doc))
                    .collect()
            } else {
                Vec::new()
            };
            let p = PublishDiagnosticsParams {
                uri,
                diagnostics,
                version: None,
            };
            self.send(Message::Notification(Notification::new(
                PublishDiagnostics::METHOD.to_owned(),
                p,
            )));
        }
    }

    fn request(&mut self, req: Request) -> Response {
        let id = req.id.clone();
        let result = match req.method.as_str() {
            Formatting::METHOD => self.formatting(req.params),
            Completion::METHOD => self.completion(req.params),
            DocumentSymbolRequest::METHOD => self.document_symbols(req.params),
            HoverRequest::METHOD => self.hover(req.params),
            GotoDefinition::METHOD => self.definition(req.params),
            SemanticTokensFullRequest::METHOD => self.semantic_tokens(req.params),
            _ => {
                return Response::new_err(
                    id,
                    ErrorCode::MethodNotFound as i32,
                    format!("unsupported request {}", req.method),
                );
            }
        };
        match result {
            Ok(value) => Response::new_ok(id, value),
            Err(mut resp) => {
                resp.id = id;
                resp
            }
        }
    }

    fn file(&self, uri: &Url) -> Option<FileId> {
        self.analysis.file_of(&path_of(uri))
    }

    fn formatting(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::DocumentFormattingParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let doc = self.analysis.doc(id);
        let edits = match self.analysis.format(id) {
            Some(text) if text != doc.text => vec![TextEdit {
                range: doc.lines.range(0, doc.text.len() as u32),
                new_text: text,
            }],
            _ => Vec::new(),
        };
        Ok(serde_json::to_value(edits).expect("serialisable"))
    }
}

impl Server<'_> {
    /// The file and byte offset a position request points at.
    fn locate(&self, p: &lsp_types::TextDocumentPositionParams) -> Option<(FileId, u32)> {
        let id = self.file(&p.text_document.uri)?;
        Some((id, self.analysis.doc(id).lines.offset(p.position)))
    }

    fn completion(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::CompletionParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position) else {
            return Ok(serde_json::Value::Null);
        };
        let items = self.analysis.completions(id, offset);
        Ok(serde_json::to_value(items).expect("serialisable"))
    }
}

impl Server<'_> {
    fn hover(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::HoverParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position_params) else {
            return Ok(serde_json::Value::Null);
        };
        let Some((value, start, end)) = self.analysis.hover(id, offset) else {
            return Ok(serde_json::Value::Null);
        };
        let hover = lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value,
            }),
            range: Some(self.analysis.doc(id).lines.range(start, end)),
        };
        Ok(serde_json::to_value(hover).expect("serialisable"))
    }
}

impl Server<'_> {
    fn document_symbols(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::DocumentSymbolParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let doc = self.analysis.doc(id);
        let symbols: Vec<lsp_types::DocumentSymbol> = doc
            .symbols
            .iter()
            .map(|s| to_document_symbol(s, doc))
            .collect();
        Ok(
            serde_json::to_value(lsp_types::DocumentSymbolResponse::Nested(symbols))
                .expect("serialisable"),
        )
    }
}

impl Server<'_> {
    fn definition(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::GotoDefinitionParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position_params) else {
            return Ok(serde_json::Value::Null);
        };
        let locations: Vec<Location> = self
            .analysis
            .definition(id, offset)
            .into_iter()
            .filter_map(|(file, span)| {
                Some(Location {
                    uri: self.uri(file)?,
                    range: self.analysis.doc(file).lines.range(span.start, span.end),
                })
            })
            .collect();
        if locations.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        let resp = lsp_types::GotoDefinitionResponse::Array(locations);
        Ok(serde_json::to_value(resp).expect("serialisable"))
    }
}

impl Server<'_> {
    fn semantic_tokens(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::SemanticTokensParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let tokens = lsp_types::SemanticTokens {
            result_id: None,
            data: self.analysis.semantic_tokens(id),
        };
        Ok(
            serde_json::to_value(lsp_types::SemanticTokensResult::Tokens(tokens))
                .expect("serialisable"),
        )
    }
}

#[allow(deprecated)] // `DocumentSymbol::deprecated` must still be written
fn to_document_symbol(
    s: &crate::symbols::Symbol,
    doc: &crate::analysis::Document,
) -> lsp_types::DocumentSymbol {
    use crate::symbols::SymKind;
    use lsp_types::SymbolKind;
    let kind = match s.kind {
        SymKind::Function => SymbolKind::FUNCTION,
        SymKind::Class => SymbolKind::CLASS,
        SymKind::Const => SymbolKind::CONSTANT,
        SymKind::Construct => SymbolKind::STRUCT,
        SymKind::Declaration => SymbolKind::OBJECT,
        SymKind::Extern => SymbolKind::VARIABLE,
        SymKind::Extend => SymbolKind::NAMESPACE,
        SymKind::ExtendVar => SymbolKind::PROPERTY,
    };
    // The selection range must lie inside the range.
    let span = s.span.join(s.name_span);
    let children: Vec<_> = s
        .children
        .iter()
        .map(|c| to_document_symbol(c, doc))
        .collect();
    let name = if s.name.is_empty() {
        s.detail.clone()
    } else {
        s.name.clone()
    };
    lsp_types::DocumentSymbol {
        name,
        detail: Some(s.detail.clone()),
        kind,
        tags: None,
        deprecated: None,
        range: doc.lines.range(span.start, span.end),
        selection_range: doc.lines.range(s.name_span.start, s.name_span.end),
        children: (!children.is_empty()).then_some(children),
    }
}

fn to_lsp_diagnostic(
    d: &Diagnostic,
    uri: &Url,
    doc: &crate::analysis::Document,
) -> lsp_types::Diagnostic {
    let span = d.primary.span;
    let mut message = d.message.clone();
    if !d.primary.message.is_empty() {
        message.push_str(&format!(" ({})", d.primary.message));
    }
    if let Some(help) = &d.help {
        message.push_str(&format!("\nhelp: {help}"));
    }
    let related: Vec<DiagnosticRelatedInformation> = d
        .secondary
        .iter()
        .filter(|l| l.span.file == span.file)
        .map(|l| DiagnosticRelatedInformation {
            location: Location {
                uri: uri.clone(),
                range: doc.lines.range(l.span.start, l.span.end),
            },
            message: l.message.clone(),
        })
        .collect();
    lsp_types::Diagnostic {
        range: doc.lines.range(span.start, span.end),
        severity: Some(match d.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
            Severity::Note => DiagnosticSeverity::INFORMATION,
        }),
        code: Some(NumberOrString::String(d.code.to_owned())),
        source: Some("march".to_owned()),
        message,
        related_information: (!related.is_empty()).then_some(related),
        ..Default::default()
    }
}
