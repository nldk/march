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
        let (server_conn, conn) = Connection::memory();
        let server =
            std::thread::spawn(move || march_lsp::run(server_conn, march_lsp::Config::new(packs)));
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
