//! The LSP message loop (synchronous, `lsp-server`) and conversion between
//! LSP types and [`Analysis`] queries.

use crate::analysis::{Analysis, Semantics, SyntaxOnly};
use crate::checks::GroupKey;
use crate::extras::{FoldKind, InlayConfig};
use crossbeam_channel::{never, select};
use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::notification::DidChangeConfiguration;
use lsp_types::notification::{
    DidChangeTextDocument, DidChangeWatchedFiles, DidCloseTextDocument, DidOpenTextDocument,
    LogMessage, Notification as _, PublishDiagnostics, ShowMessage,
};
use lsp_types::request::{
    CodeActionRequest, Completion, DocumentHighlightRequest, DocumentLinkRequest,
    DocumentSymbolRequest, FoldingRangeRequest, Formatting, GotoDefinition, GotoTypeDefinition,
    HoverRequest, InlayHintRequest, PrepareRenameRequest, References, Rename, Request as _,
    SemanticTokensFullRequest, SignatureHelpRequest, WorkspaceSymbolRequest,
};
use lsp_types::{
    CompletionOptions, DiagnosticRelatedInformation, DiagnosticSeverity, Location,
    LogMessageParams, MessageType, NumberOrString, OneOf, PublishDiagnosticsParams,
    ServerCapabilities, ShowMessageParams, TextDocumentSyncCapability, TextDocumentSyncKind,
    TextEdit, Url,
};
use march_build::session::PackRegistration;
use march_build::tools::LanguageServer;
use march_diagnostics::{Diagnostic, FileId, Severity};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the server waits after a change before checking, so that a
/// burst of changes (opening many files, typing) is checked once.
pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// A request only for tests: answered once every pending check has run
/// and its diagnostics are published.
const SETTLE: &str = "march/ping";

pub struct Config {
    /// Game packs to choose from by `mod.game`; files outside a project use
    /// the first one.
    pub packs: &'static [PackRegistration],
    /// Builds the semantic layer (the type checker once it exists).
    pub semantics: fn() -> Box<dyn Semantics>,
    /// The game install packs are set up for, like `march build
    /// --game-dir` (default: `MARCH_GAME_DIR`, else detected by the pack).
    pub game_dir: Option<PathBuf>,
    /// The cache with the generated pack layers (default:
    /// `MARCH_CACHE_DIR`, else the user cache folder).
    pub cache_dir: Option<PathBuf>,
}

impl Config {
    pub fn new(packs: &'static [PackRegistration]) -> Config {
        Config {
            packs,
            semantics: || Box::new(SyntaxOnly),
            game_dir: std::env::var_os("MARCH_GAME_DIR")
                .filter(|d| !d.is_empty())
                .map(PathBuf::from),
            cache_dir: None,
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
            semantics: self.semantics,
            ..Config::new(self.packs)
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
            trigger_characters: Some(vec!["@".into(), ".".into(), "(".into(), ",".into()]),
            ..Default::default()
        }),
        signature_help_provider: Some(lsp_types::SignatureHelpOptions {
            trigger_characters: Some(vec!["(".into(), ",".into()]),
            retrigger_characters: Some(vec![":".into()]),
            work_done_progress_options: Default::default(),
        }),
        references_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        type_definition_provider: Some(lsp_types::TypeDefinitionProviderCapability::Simple(true)),
        rename_provider: Some(OneOf::Right(lsp_types::RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        code_action_provider: Some(lsp_types::CodeActionProviderCapability::Options(
            lsp_types::CodeActionOptions {
                code_action_kinds: Some(vec![lsp_types::CodeActionKind::QUICKFIX]),
                ..Default::default()
            },
        )),
        workspace_symbol_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(lsp_types::FoldingRangeProviderCapability::Simple(true)),
        inlay_hint_provider: Some(OneOf::Left(true)),
        document_link_provider: Some(lsp_types::DocumentLinkOptions {
            resolve_provider: Some(false),
            work_done_progress_options: Default::default(),
        }),
        ..Default::default()
    }
}

/// `march.inlayHints` settings: `{ "generatedIds": bool, "parameterNames": bool }`.
fn inlay_config(value: Option<&serde_json::Value>, current: InlayConfig) -> InlayConfig {
    let Some(v) = value else { return current };
    let flag = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
    InlayConfig {
        generated_ids: flag("generatedIds", current.generated_ids),
        parameter_names: flag("parameterNames", current.parameter_names),
    }
}

/// Runs the server on `connection` until the client sends `shutdown` and
/// `exit` (or disconnects).
pub fn run(connection: Connection, config: Config) -> Result<(), String> {
    let caps = serde_json::to_value(capabilities()).map_err(|e| e.to_string())?;
    let init = connection.initialize(caps).map_err(|e| e.to_string())?;
    let inlay = inlay_config(
        init.get("initializationOptions")
            .and_then(|o| o.get("inlayHints")),
        InlayConfig::default(),
    );
    let mut analysis = Analysis::new((config.semantics)(), config.packs);
    analysis.set_game_dirs(config.game_dir, config.cache_dir);
    let results = analysis.results();
    let mut server = Server {
        conn: &connection,
        analysis,
        dirty: BTreeSet::new(),
        uris: HashMap::new(),
        inlay,
        pending: BTreeSet::new(),
        deadline: None,
    };
    loop {
        let timer = match server.deadline {
            Some(at) => crossbeam_channel::at(at),
            None => never(),
        };
        select! {
            recv(connection.receiver) -> msg => {
                let Ok(msg) = msg else { break };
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
            }
            recv(results) -> result => {
                if let Ok(result) = result {
                    let key = result.key.clone();
                    server.analysis.accept(result);
                    server.publish_group(&key);
                }
            }
            recv(timer) -> _ => server.dispatch_pending(),
        }
        server.after_message();
    }
    Ok(())
}

struct Server<'c> {
    conn: &'c Connection,
    analysis: Analysis,
    /// Closed files whose diagnostics must be cleared.
    dirty: BTreeSet<FileId>,
    /// URIs as the client sent them, for files it opened.
    uris: HashMap<FileId, Url>,
    inlay: InlayConfig,
    /// Groups changed since their last check was started.
    pending: BTreeSet<GroupKey>,
    /// When to check `pending` (the last change plus [`DEBOUNCE`]).
    deadline: Option<Instant>,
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
        // What `march build` prints as `note: …`.
        for message in std::mem::take(&mut self.analysis.pack_notes) {
            let p = ShowMessageParams {
                typ: MessageType::WARNING,
                message: format!("MARCH: {message}"),
            };
            self.send(Message::Notification(Notification::new(
                ShowMessage::METHOD.to_owned(),
                p,
            )));
        }
    }

    /// After every message: changed groups wait [`DEBOUNCE`] for more
    /// changes; results that came in during a request are published.
    fn after_message(&mut self) {
        let touched = self.analysis.take_touched();
        if !touched.is_empty() {
            self.pending.extend(touched);
            self.deadline = Some(Instant::now() + DEBOUNCE);
        }
        for key in self.analysis.take_arrived() {
            self.publish_group(&key);
        }
        self.publish_closed();
        self.log_pack_errors();
    }

    /// Starts checking every changed group (one check each).
    fn dispatch_pending(&mut self) {
        self.deadline = None;
        for key in std::mem::take(&mut self.pending) {
            self.analysis.dispatch(&key);
        }
    }

    /// Checks what is pending now and waits for every running check.
    fn settle(&mut self) {
        self.after_message();
        self.dispatch_pending();
        let results = self.analysis.results();
        while self.analysis.checking() > 0 {
            let Ok(result) = results.recv() else { break };
            let key = result.key.clone();
            self.analysis.accept(result);
            self.publish_group(&key);
        }
    }

    /// Publishes the diagnostics of the open files of `key` that its
    /// latest check saw as they are now.
    fn publish_group(&mut self, key: &GroupKey) {
        let files: Vec<FileId> = self
            .analysis
            .open_files()
            .into_iter()
            .filter(|&id| self.analysis.key_of(id) == *key)
            .collect();
        for id in files {
            if let Some(diags) = self.analysis.published_diagnostics(id) {
                self.publish(id, &diags);
            }
        }
    }

    /// Clears the diagnostics of closed files.
    fn publish_closed(&mut self) {
        for id in std::mem::take(&mut self.dirty) {
            if !self.analysis.doc(id).open {
                self.publish(id, &[]);
            }
        }
    }

    fn publish(&mut self, id: FileId, diags: &[Diagnostic]) {
        let Some(uri) = self.uri(id) else { return };
        let doc = self.analysis.doc(id);
        let diagnostics = diags
            .iter()
            .map(|d| to_lsp_diagnostic(d, &uri, doc))
            .collect();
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

    fn notification(&mut self, n: Notification) {
        match n.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let Ok(p) = params::<lsp_types::DidOpenTextDocumentParams>(n.params) else {
                    return;
                };
                let doc = p.text_document;
                let id = self.analysis.open(&path_of(&doc.uri), doc.text);
                self.uris.insert(id, doc.uri);
                if let Some(diags) = self.analysis.published_diagnostics(id) {
                    self.publish(id, &diags);
                }
            }
            DidChangeTextDocument::METHOD => {
                let Ok(p) = params::<lsp_types::DidChangeTextDocumentParams>(n.params) else {
                    return;
                };
                // Full sync: the last change holds the whole text.
                if let Some(change) = p.content_changes.into_iter().last() {
                    self.analysis
                        .change(&path_of(&p.text_document.uri), change.text);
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
            DidChangeConfiguration::METHOD => {
                let Ok(p) = params::<lsp_types::DidChangeConfigurationParams>(n.params) else {
                    return;
                };
                let s = &p.settings;
                let hints = s
                    .get("march")
                    .and_then(|m| m.get("inlayHints"))
                    .or_else(|| s.get("inlayHints"));
                self.inlay = inlay_config(hints, self.inlay);
            }
            _ => {}
        }
    }

    fn request(&mut self, req: Request) -> Response {
        let id = req.id.clone();
        let result = match req.method.as_str() {
            Formatting::METHOD => self.formatting(req.params),
            SignatureHelpRequest::METHOD => self.signature_help(req.params),
            References::METHOD => self.references(req.params),
            DocumentHighlightRequest::METHOD => self.highlight(req.params),
            GotoTypeDefinition::METHOD => self.type_definition(req.params),
            PrepareRenameRequest::METHOD => self.prepare_rename(req.params),
            Rename::METHOD => self.rename(req.params),
            CodeActionRequest::METHOD => self.code_action(req.params),
            WorkspaceSymbolRequest::METHOD => self.workspace_symbol(req.params),
            FoldingRangeRequest::METHOD => self.folding(req.params),
            InlayHintRequest::METHOD => self.inlay_hints(req.params),
            DocumentLinkRequest::METHOD => self.document_links(req.params),
            Completion::METHOD => self.completion(req.params),
            DocumentSymbolRequest::METHOD => self.document_symbols(req.params),
            HoverRequest::METHOD => self.hover(req.params),
            GotoDefinition::METHOD => self.definition(req.params),
            SemanticTokensFullRequest::METHOD => self.semantic_tokens(req.params),
            SETTLE => {
                self.settle();
                Ok(serde_json::Value::Null)
            }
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

fn json<T: serde::Serialize>(v: T) -> serde_json::Value {
    serde_json::to_value(v).expect("serialisable")
}

fn failed(msg: String) -> Response {
    Response::new_err(
        lsp_server::RequestId::from(0),
        ErrorCode::RequestFailed as i32,
        msg,
    )
}

impl Server<'_> {
    fn location(&self, span: march_diagnostics::Span) -> Option<Location> {
        Some(Location {
            uri: self.uri(span.file)?,
            range: self
                .analysis
                .doc(span.file)
                .lines
                .range(span.start, span.end),
        })
    }

    fn workspace_edit(&self, edits: crate::nav::Edits) -> lsp_types::WorkspaceEdit {
        let mut changes = HashMap::new();
        for (file, list) in edits {
            let Some(uri) = self.uri(file) else { continue };
            let lines = &self.analysis.doc(file).lines;
            let edits: Vec<TextEdit> = list
                .into_iter()
                .map(|(s, new_text)| TextEdit {
                    range: lines.range(s.start, s.end),
                    new_text,
                })
                .collect();
            changes.insert(uri, edits);
        }
        lsp_types::WorkspaceEdit {
            changes: Some(changes),
            ..Default::default()
        }
    }

    fn signature_help(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::SignatureHelpParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position_params) else {
            return Ok(serde_json::Value::Null);
        };
        let Some(site) = crate::calls::call_at(&self.analysis.doc(id).text, offset) else {
            return Ok(serde_json::Value::Null);
        };
        let Some(sig) = self.analysis.signature_of(id, &site) else {
            return Ok(serde_json::Value::Null);
        };
        let active = sig.active(&site).map(|i| i as u32);
        let info = lsp_types::SignatureInformation {
            label: sig.label.clone(),
            documentation: sig.doc.clone().map(lsp_types::Documentation::String),
            parameters: Some(
                sig.params
                    .iter()
                    .map(|p| lsp_types::ParameterInformation {
                        label: lsp_types::ParameterLabel::Simple(p.label.clone()),
                        documentation: None,
                    })
                    .collect(),
            ),
            active_parameter: active,
        };
        Ok(json(lsp_types::SignatureHelp {
            signatures: vec![info],
            active_signature: Some(0),
            active_parameter: active,
        }))
    }

    fn references(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::ReferenceParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position) else {
            return Ok(serde_json::Value::Null);
        };
        let spans = self
            .analysis
            .references(id, offset, p.context.include_declaration);
        let locs: Vec<Location> = spans.into_iter().filter_map(|s| self.location(s)).collect();
        Ok(json(locs))
    }

    fn highlight(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::DocumentHighlightParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position_params) else {
            return Ok(serde_json::Value::Null);
        };
        let lines = self.analysis.doc(id).lines.clone();
        let hl: Vec<lsp_types::DocumentHighlight> = self
            .analysis
            .references(id, offset, true)
            .into_iter()
            .filter(|s| s.file == id)
            .map(|s| lsp_types::DocumentHighlight {
                range: lines.range(s.start, s.end),
                kind: Some(lsp_types::DocumentHighlightKind::TEXT),
            })
            .collect();
        Ok(json(hl))
    }

    fn type_definition(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::request::GotoTypeDefinitionParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position_params) else {
            return Ok(serde_json::Value::Null);
        };
        let locs: Vec<Location> = self
            .analysis
            .type_definition(id, offset)
            .into_iter()
            .filter_map(|s| self.location(s))
            .collect();
        if locs.is_empty() {
            return Ok(serde_json::Value::Null);
        }
        Ok(json(lsp_types::GotoDefinitionResponse::Array(locs)))
    }

    fn prepare_rename(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::TextDocumentPositionParams = params(p)?;
        let Some((id, offset)) = self.locate(&p) else {
            return Ok(serde_json::Value::Null);
        };
        let (span, name) = self.analysis.prepare_rename(id, offset).map_err(failed)?;
        let range = self.analysis.doc(id).lines.range(span.start, span.end);
        Ok(json(
            lsp_types::PrepareRenameResponse::RangeWithPlaceholder {
                range,
                placeholder: name,
            },
        ))
    }

    fn rename(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::RenameParams = params(p)?;
        let Some((id, offset)) = self.locate(&p.text_document_position) else {
            return Ok(serde_json::Value::Null);
        };
        let edits = self
            .analysis
            .rename(id, offset, &p.new_name)
            .map_err(failed)?;
        Ok(json(self.workspace_edit(edits)))
    }

    fn code_action(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::CodeActionParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let doc = self.analysis.doc(id);
        let (start, end) = (
            doc.lines.offset(p.range.start),
            doc.lines.offset(p.range.end),
        );
        let uri = p.text_document.uri.clone();
        let fixes = self.analysis.code_actions(id, start, end);
        let mut out = Vec::new();
        for f in fixes {
            let diag = to_lsp_diagnostic(&f.diag, &uri, self.analysis.doc(id));
            out.push(lsp_types::CodeActionOrCommand::CodeAction(
                lsp_types::CodeAction {
                    title: f.title,
                    kind: Some(lsp_types::CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![diag]),
                    edit: Some(self.workspace_edit(f.edits)),
                    is_preferred: Some(f.preferred),
                    ..Default::default()
                },
            ));
        }
        Ok(json(out))
    }

    #[allow(deprecated)] // `SymbolInformation::deprecated` must still be written
    fn workspace_symbol(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::WorkspaceSymbolParams = params(p)?;
        let found = self.analysis.workspace_symbols(&p.query);
        let syms: Vec<lsp_types::SymbolInformation> = found
            .into_iter()
            .filter_map(|(_, name, detail, kind, span)| {
                Some(lsp_types::SymbolInformation {
                    name,
                    kind: symbol_kind(kind),
                    tags: None,
                    deprecated: None,
                    location: self.location(span)?,
                    container_name: Some(detail),
                })
            })
            .collect();
        Ok(json(syms))
    }

    fn folding(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::FoldingRangeParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let doc = self.analysis.doc(id);
        let ranges: Vec<lsp_types::FoldingRange> = self
            .analysis
            .folding(id)
            .into_iter()
            .map(|(s, e, k)| lsp_types::FoldingRange {
                start_line: doc.lines.position(s).line,
                start_character: None,
                end_line: doc.lines.position(e).line,
                end_character: None,
                kind: match k {
                    FoldKind::Region => None,
                    FoldKind::Comment => Some(lsp_types::FoldingRangeKind::Comment),
                    FoldKind::Imports => Some(lsp_types::FoldingRangeKind::Imports),
                },
                collapsed_text: None,
            })
            .collect();
        Ok(json(ranges))
    }

    fn inlay_hints(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::InlayHintParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let lines = self.analysis.doc(id).lines.clone();
        let (start, end) = (lines.offset(p.range.start), lines.offset(p.range.end));
        let hints: Vec<lsp_types::InlayHint> = self
            .analysis
            .inlay_hints(id, start, end, self.inlay)
            .into_iter()
            .map(|h| lsp_types::InlayHint {
                position: lines.position(h.offset),
                label: lsp_types::InlayHintLabel::String(h.label),
                kind: Some(if h.parameter {
                    lsp_types::InlayHintKind::PARAMETER
                } else {
                    lsp_types::InlayHintKind::TYPE
                }),
                text_edits: None,
                tooltip: (!h.tooltip.is_empty())
                    .then_some(lsp_types::InlayHintTooltip::String(h.tooltip)),
                padding_left: Some(!h.parameter),
                padding_right: Some(h.parameter),
                data: None,
            })
            .collect();
        Ok(json(hints))
    }

    fn document_links(&mut self, p: serde_json::Value) -> Result<serde_json::Value, Response> {
        let p: lsp_types::DocumentLinkParams = params(p)?;
        let Some(id) = self.file(&p.text_document.uri) else {
            return Ok(serde_json::Value::Null);
        };
        let lines = self.analysis.doc(id).lines.clone();
        let links: Vec<lsp_types::DocumentLink> = self
            .analysis
            .document_links(id)
            .into_iter()
            .filter_map(|(s, path)| {
                Some(lsp_types::DocumentLink {
                    range: lines.range(s.start, s.end),
                    target: Some(Url::from_file_path(path).ok()?),
                    tooltip: Some("the file the last build wrote".into()),
                    data: None,
                })
            })
            .collect();
        Ok(json(links))
    }
}

fn symbol_kind(k: crate::symbols::SymKind) -> lsp_types::SymbolKind {
    use crate::symbols::SymKind;
    use lsp_types::SymbolKind;
    match k {
        SymKind::Function => SymbolKind::FUNCTION,
        SymKind::Class => SymbolKind::CLASS,
        SymKind::Const => SymbolKind::CONSTANT,
        SymKind::Construct => SymbolKind::STRUCT,
        SymKind::Declaration => SymbolKind::OBJECT,
        SymKind::Extern => SymbolKind::VARIABLE,
        SymKind::Extend => SymbolKind::NAMESPACE,
        SymKind::ExtendVar => SymbolKind::PROPERTY,
    }
}
