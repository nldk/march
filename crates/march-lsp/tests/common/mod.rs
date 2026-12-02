//! In-process LSP client driving `march_lsp::run` over an in-memory connection.
#![allow(dead_code)]

use lsp_server::{Connection, Message, Notification, Request, RequestId};
use lsp_types::notification::{
    DidChangeTextDocument, DidOpenTextDocument, Exit, Initialized, Notification as _,
    PublishDiagnostics,
};
use lsp_types::request::{Initialize, Shutdown};
use lsp_types::{
    DidChangeTextDocumentParams, DidOpenTextDocumentParams, InitializeParams, InitializeResult,
    PublishDiagnosticsParams, TextDocumentContentChangeEvent, TextDocumentItem, Url,
    VersionedTextDocumentIdentifier,
};
use march_build::session::PackRegistration;
use std::collections::VecDeque;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

pub struct Client {
    conn: Connection,
    server: Option<JoinHandle<Result<(), String>>>,
    next_id: i32,
    /// Notifications received while waiting for a response.
    inbox: VecDeque<Notification>,
    pub init: InitializeResult,
}

impl Client {
    pub fn start(packs: &'static [PackRegistration]) -> Client {
        Client::start_with(march_lsp::Config::new(packs))
    }

    pub fn start_with(config: march_lsp::Config) -> Client {
        let (server_conn, conn) = Connection::memory();
        let server = std::thread::spawn(move || march_lsp::run(server_conn, config));
        let mut client = Client {
            conn,
            server: Some(server),
            next_id: 0,
            inbox: VecDeque::new(),
            init: InitializeResult::default(),
        };
        client.init = client.request::<Initialize>(InitializeParams::default());
        client.notify::<Initialized>(lsp_types::InitializedParams {});
        client
    }

    pub fn request<R: lsp_types::request::Request>(&mut self, params: R::Params) -> R::Result {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        let req = Request::new(id.clone(), R::METHOD.to_owned(), params);
        self.conn.sender.send(Message::Request(req)).unwrap();
        loop {
            match self.recv() {
                Message::Response(resp) if resp.id == id => {
                    if let Some(err) = resp.error {
                        panic!("{} failed: {}", R::METHOD, err.message);
                    }
                    return serde_json::from_value(resp.result.unwrap_or_default()).unwrap();
                }
                Message::Notification(n) => self.inbox.push_back(n),
                other => panic!("unexpected message {other:?}"),
            }
        }
    }

    /// Like [`Client::request`], but an error response is returned, not a panic.
    pub fn try_request<R: lsp_types::request::Request>(
        &mut self,
        params: R::Params,
    ) -> Result<R::Result, String> {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        let req = Request::new(id.clone(), R::METHOD.to_owned(), params);
        self.conn.sender.send(Message::Request(req)).unwrap();
        loop {
            match self.recv() {
                Message::Response(resp) if resp.id == id => {
                    if let Some(err) = resp.error {
                        return Err(err.message);
                    }
                    return Ok(serde_json::from_value(resp.result.unwrap_or_default()).unwrap());
                }
                Message::Notification(n) => self.inbox.push_back(n),
                other => panic!("unexpected message {other:?}"),
            }
        }
    }

    /// Waits until the server has handled everything sent so far (and
    /// published what that caused).
    pub fn flush(&mut self) {
        for _ in 0..2 {
            self.next_id += 1;
            let id = RequestId::from(self.next_id);
            let req = Request::new(id.clone(), "march/ping".to_owned(), ());
            self.conn.sender.send(Message::Request(req)).unwrap();
            loop {
                match self.recv() {
                    Message::Response(resp) if resp.id == id => break,
                    Message::Notification(n) => self.inbox.push_back(n),
                    other => panic!("unexpected message {other:?}"),
                }
            }
        }
    }

    /// The latest diagnostics published for `uri` once the server is idle
    /// (empty when none were published since the last wait).
    pub fn wait_diagnostics_now(&mut self, uri: &Url) -> Vec<lsp_types::Diagnostic> {
        self.flush();
        let mut last = Vec::new();
        while let Some(i) = self.inbox.iter().position(|n| {
            n.method == PublishDiagnostics::METHOD
                && n.params.get("uri").and_then(|u| u.as_str()) == Some(uri.as_str())
        }) {
            let n = self.inbox.remove(i).unwrap();
            let p: PublishDiagnosticsParams = serde_json::from_value(n.params).unwrap();
            last = p.diagnostics;
        }
        last
    }

    /// Removes and returns the received notifications with `method`.
    pub fn notifications(&mut self, method: &str) -> Vec<Notification> {
        let (found, rest): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.inbox)
            .into_iter()
            .partition(|n| n.method == method);
        self.inbox = rest;
        found.into()
    }

    pub fn notify<N: lsp_types::notification::Notification>(&mut self, params: N::Params) {
        let n = Notification::new(N::METHOD.to_owned(), params);
        self.conn.sender.send(Message::Notification(n)).unwrap();
    }

    pub fn open(&mut self, uri: &Url, text: &str) {
        self.notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "march".into(),
                version: 1,
                text: text.into(),
            },
        });
    }

    pub fn change(&mut self, uri: &Url, version: i32, text: &str) {
        self.notify::<DidChangeTextDocument>(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: uri.clone(),
                version,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.into(),
            }],
        });
    }

    fn recv(&mut self) -> Message {
        self.conn
            .receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("server did not answer within 10s")
    }

    /// The next `publishDiagnostics` for `uri`.
    pub fn wait_diagnostics(&mut self, uri: &Url) -> PublishDiagnosticsParams {
        loop {
            let found = self.inbox.iter().position(|n| {
                n.method == PublishDiagnostics::METHOD
                    && n.params.get("uri").and_then(|u| u.as_str()) == Some(uri.as_str())
            });
            if let Some(i) = found {
                let n = self.inbox.remove(i).unwrap();
                return serde_json::from_value(n.params).unwrap();
            }
            match self.recv() {
                Message::Notification(n) => self.inbox.push_back(n),
                other => panic!("unexpected message {other:?}"),
            }
        }
    }

    pub fn shutdown(mut self) {
        self.request::<Shutdown>(());
        self.notify::<Exit>(());
        let result = self.server.take().unwrap().join().unwrap();
        assert_eq!(result, Ok(()));
    }
}

pub fn uri(path: &Path) -> Url {
    Url::from_file_path(path).unwrap()
}

pub fn text_doc(uri: &Url) -> lsp_types::TextDocumentIdentifier {
    lsp_types::TextDocumentIdentifier { uri: uri.clone() }
}

pub fn doc_pos(uri: &Url, line: u32, character: u32) -> lsp_types::TextDocumentPositionParams {
    lsp_types::TextDocumentPositionParams {
        text_document: text_doc(uri),
        position: lsp_types::Position { line, character },
    }
}

/// The repository root.
pub fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

pub fn completion_labels(c: &mut Client, uri: &Url, line: u32, character: u32) -> Vec<String> {
    let resp = c.request::<lsp_types::request::Completion>(lsp_types::CompletionParams {
        text_document_position: doc_pos(uri, line, character),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    });
    let items = match resp {
        Some(lsp_types::CompletionResponse::Array(items)) => items,
        Some(lsp_types::CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    items.into_iter().map(|i| i.label).collect()
}

// ---------------------------------------------------------------------------
// Test game packs
// ---------------------------------------------------------------------------

use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GameData, GamePack, LoweringHook, Os, OutputKind, VariableSyntax};
use march_hoi4::Hoi4Pack;
use std::path::PathBuf;

/// The bundled HOI4 pack (overlay data). Its `lib/` is used when it has
/// construct files; until track D ships them, a fixture stands in.
struct TestPack {
    inner: Hoi4Pack,
    lib: PathBuf,
}

fn has_march_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.filter_map(Result::ok)
            .any(|e| e.path().extension().is_some_and(|x| x == "march"))
    })
}

fn load_test_pack() -> Result<Box<dyn GamePack>, String> {
    let inner = Hoi4Pack::bundled().map_err(|e| e.to_string())?;
    let lib = if has_march_files(inner.lib_dir()) {
        inner.lib_dir().to_owned()
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pack_lib")
    };
    Ok(Box::new(TestPack { inner, lib }))
}

fn load_broken_pack() -> Result<Box<dyn GamePack>, String> {
    Err("pack folder missing".into())
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

pub static HOI4: &[PackRegistration] = &[PackRegistration {
    id: "hoi4",
    load: load_test_pack,
    game_version: "*",
    main_template: "",
    reload_hint: no_hint,
}];

/// A construct with a plain form and a `form extend` (language gaps 2,
/// Track A), added to the pack's `lib/` by [`HOI4_EXTEND`].
pub const EXTEND_LIB: &str = "construct gadget {\n    name id prefixed\n    lower with hook \"gadget\"\n}\n\nconstruct gadget {\n    form extend\n    name object Technology\n    body: patch\n    field cost: Fixed\n    lower with hook \"gadget\"\n}\n";

/// The pack's `lib/` files plus [`EXTEND_LIB`], copied once to a folder
/// kept for the test run.
fn load_extend_pack() -> Result<Box<dyn GamePack>, String> {
    static LIB: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let inner = Hoi4Pack::bundled().map_err(|e| e.to_string())?;
    let lib = LIB.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("march-lsp-extend-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for e in std::fs::read_dir(inner.lib_dir()).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "march") {
                std::fs::copy(e.path(), dir.join(e.file_name())).unwrap();
            }
        }
        std::fs::write(dir.join("zz_extend.march"), EXTEND_LIB).unwrap();
        dir
    });
    Ok(Box::new(TestPack {
        inner,
        lib: lib.clone(),
    }))
}

/// The bundled pack with [`EXTEND_LIB`] in its `lib/`.
pub static HOI4_EXTEND: &[PackRegistration] = &[PackRegistration {
    id: "hoi4",
    load: load_extend_pack,
    game_version: "*",
    main_template: "",
    reload_hint: no_hint,
}];

pub static BROKEN: &[PackRegistration] = &[PackRegistration {
    id: "broken",
    load: load_broken_pack,
    game_version: "*",
    main_template: "",
    reload_hint: no_hint,
}];

impl GamePack for TestPack {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn data(&self) -> &PackData {
        self.inner.data()
    }
    fn lib_dir(&self) -> &Path {
        &self.lib
    }
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook> {
        self.inner.hook(name)
    }
    fn descriptor(
        &self,
        manifest: &march_project::Manifest,
        mod_dir: &Path,
    ) -> Vec<(PathBuf, Vec<u8>)> {
        self.inner.descriptor(manifest, mod_dir)
    }
    fn default_mod_dir(&self, os: Os) -> Option<PathBuf> {
        self.inner.default_mod_dir(os)
    }
    fn detect_install(&self) -> Option<PathBuf> {
        None
    }
    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError> {
        self.inner.load_game(install)
    }
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String {
        self.inner.output_path(kind, mod_id)
    }
    fn variables(&self) -> &VariableSyntax {
        self.inner.variables()
    }
    fn compare_ops(&self) -> &[march_pdx::PdxOp] {
        self.inner.compare_ops()
    }
    fn comptime_lists(&self) -> Vec<(String, String)> {
        self.inner.comptime_lists()
    }
    fn check_rules(&self) -> Option<&march_gamepack::checks::CheckRules> {
        self.inner.check_rules()
    }
    fn global_variable_prefix(&self) -> Option<&str> {
        self.inner.global_variable_prefix()
    }
}

/// A broken pack first (the default outside projects), then HOI4.
pub static BROKEN_THEN_HOI4: &[PackRegistration] = &[
    PackRegistration {
        id: "broken",
        load: load_broken_pack,
        game_version: "*",
        main_template: "",
        reload_hint: no_hint,
    },
    PackRegistration {
        id: "hoi4",
        load: load_test_pack,
        game_version: "*",
        main_template: "",
        reload_hint: no_hint,
    },
];

/// Writes a project (`mod.toml` with `game`) and its `src/` files.
pub fn project(game: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let manifest = format!(
        "[mod]\nname = \"Test\"\nid = \"test\"\nversion = \"0.1.0\"\ngame = \"{game}\"\ngame_version = \"*\"\n"
    );
    std::fs::write(tmp.path().join("mod.toml"), manifest).unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    for (rel, text) in files {
        let path = tmp.path().join("src").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    tmp
}

pub fn definition(
    c: &mut Client,
    uri: &Url,
    line: u32,
    character: u32,
) -> Vec<lsp_types::Location> {
    let resp = c.request::<lsp_types::request::GotoDefinition>(lsp_types::GotoDefinitionParams {
        text_document_position_params: doc_pos(uri, line, character),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    });
    match resp {
        None => Vec::new(),
        Some(lsp_types::GotoDefinitionResponse::Scalar(l)) => vec![l],
        Some(lsp_types::GotoDefinitionResponse::Array(v)) => v,
        Some(lsp_types::GotoDefinitionResponse::Link(v)) => v
            .into_iter()
            .map(|l| lsp_types::Location {
                uri: l.target_uri,
                range: l.target_selection_range,
            })
            .collect(),
    }
}
