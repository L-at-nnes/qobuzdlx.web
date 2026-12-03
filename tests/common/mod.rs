//! A scriptable HTTP server standing in for Qobuz and its CDN.

#![allow(dead_code, clippy::needless_pass_by_value)] // each test binary uses a different part of this module

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use qobuzdlx::qobuz::{Client, ClientConfig, RetryPolicy};
use std::time::Duration;
use tokio::net::TcpListener;

/// One request the server received.
#[derive(Debug, Clone)]
pub struct Call {
    pub path: String,
    pub query: HashMap<String, String>,
    /// The query string as it came, in its order.
    pub raw_query: String,
    pub headers: HeaderMap,
    pub method: axum::http::Method,
    pub body: Vec<u8>,
}

impl Call {
    pub fn param(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }

    pub fn form_value(&self, key: &str) -> String {
        url::form_urlencoded::parse(&self.body)
            .find(|(name, _)| name == key)
            .map_or_else(String::new, |(_, value)| value.into_owned())
    }

    pub fn offset(&self) -> usize {
        self.param("offset").parse().unwrap_or(0)
    }
}

/// What the server answers.
pub struct Reply {
    status: StatusCode,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    /// How long the server takes to answer.
    delay: Duration,
}

impl Reply {
    pub fn json(value: serde_json::Value) -> Self {
        Self {
            status: StatusCode::OK,
            headers: vec![("content-type", "application/json".into())],
            body: value.to_string().into_bytes(),
            delay: Duration::ZERO,
        }
    }

    pub fn text(body: impl Into<String>) -> Self {
        Self {
            status: StatusCode::OK,
            headers: Vec::new(),
            body: body.into().into_bytes(),
            delay: Duration::ZERO,
        }
    }

    pub fn bytes(body: Vec<u8>) -> Self {
        Self {
            status: StatusCode::OK,
            headers: Vec::new(),
            body,
            delay: Duration::ZERO,
        }
    }

    pub fn status(code: u16) -> Self {
        Self {
            status: StatusCode::from_u16(code).unwrap(),
            headers: Vec::new(),
            body: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    pub fn error(code: u16, message: &str) -> Self {
        Self {
            status: StatusCode::from_u16(code).unwrap(),
            ..Self::json(serde_json::json!({ "status": "error", "message": message }))
        }
    }

    /// The same answer with another status.
    pub fn with_status(mut self, code: u16) -> Self {
        self.status = StatusCode::from_u16(code).unwrap();
        self
    }

    /// Makes the server take this long to answer.
    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        let mut response = Response::new(Body::from(self.body));
        *response.status_mut() = self.status;
        for (name, value) in self.headers {
            response.headers_mut().insert(name, value.parse().unwrap());
        }
        response
    }
}

type Handler = Box<dyn Fn(&Call) -> Reply + Send + Sync>;

#[derive(Default)]
struct Shared {
    handlers: Mutex<HashMap<String, Handler>>,
    calls: Mutex<Vec<Call>>,
}

/// A server listening on a free local port, answering what the test scripted.
pub struct FakeServer {
    url: String,
    shared: Arc<Shared>,
}

impl FakeServer {
    pub async fn start() -> Self {
        let shared = Arc::new(Shared::default());
        let app = Router::new().fallback(respond).with_state(shared.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        Self { url, shared }
    }

    /// The address of the server, without a trailing slash.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Answers `path` with what `handler` returns for each call.
    pub fn on(
        &self,
        path: &str,
        handler: impl Fn(&Call) -> Reply + Send + Sync + 'static,
    ) -> &Self {
        self.shared
            .handlers
            .lock()
            .unwrap()
            .insert(path.to_owned(), Box::new(handler));
        self
    }

    /// Answers `path` with the same JSON every time.
    pub fn on_json(&self, path: &str, value: serde_json::Value) -> &Self {
        self.on(path, move |_| Reply::json(value.clone()))
    }

    /// Every call received for `path`, in order.
    pub fn calls_to(&self, path: &str) -> Vec<Call> {
        self.shared
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|call| call.path == path)
            .cloned()
            .collect()
    }

    pub fn count(&self, path: &str) -> usize {
        self.calls_to(path).len()
    }

    /// A client of this server, with retries that do not wait.
    pub fn client(&self) -> Client {
        Client::new(ClientConfig {
            api_base: format!("{}/api/", self.url),
            web_base: self.url.clone(),
            retry: RetryPolicy {
                max_attempts: 3,
                base_delay: Duration::ZERO,
                max_delay: Duration::ZERO,
            },
        })
    }
}

async fn respond(State(shared): State<Arc<Shared>>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let query = request
        .uri()
        .query()
        .map(|query| {
            url::form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect()
        })
        .unwrap_or_default();
    let raw_query = request.uri().query().unwrap_or_default().to_owned();
    let call = Call {
        path: path.clone(),
        query,
        raw_query,
        headers: request.headers().clone(),
        method: request.method().clone(),
        body: to_bytes(request.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    };

    shared.calls.lock().unwrap().push(call.clone());

    let reply = {
        let handlers = shared.handlers.lock().unwrap();
        match handlers.get(&path) {
            Some(handler) => handler(&call),
            None => Reply::error(404, "No result matching given argument"),
        }
    };
    tokio::time::sleep(reply.delay).await;
    reply.into_response()
}

pub mod app;
pub mod catalogue;

// ─── Qobuz session ───

/// A session as the one a sign-in gives.
pub fn session() -> qobuzdlx::qobuz::Session {
    use qobuzdlx::qobuz::{Account, AppCredentials, Session};
    Session {
        app: AppCredentials {
            app_id: "1234".into(),
            app_secret: "the-secret".into(),
        },
        user_auth_token: "user-token".into(),
        account: Account::default(),
    }
}

/// A server and a client of it that is signed in.
pub async fn signed_in() -> (FakeServer, Client) {
    let server = FakeServer::start().await;
    let client = server.client();
    client.start_session(session());
    (server, client)
}

// ─── Audio ───

/// A short FLAC file: a stereo sine wave in ten full blocks.
#[allow(clippy::cast_possible_truncation)] // Samples are well within 16 bits
pub fn flac_bytes() -> Vec<u8> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let samples: Vec<i32> = (0..40_960)
        .flat_map(|index| {
            let value = (f64::from(index) * 0.05).sin() * 12_000.0;
            [value as i32, (value * 0.5) as i32]
        })
        .collect();
    let config = flacenc::config::Encoder::default().into_verified().unwrap();
    let source = flacenc::source::MemSource::from_samples(&samples, 2, 16, 44_100);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size).unwrap();
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream.write(&mut sink).unwrap();
    sink.as_slice().to_vec()
}

// ─── What a download reports ───

/// Keeps what a download reports, to be checked afterwards.
#[derive(Default)]
pub struct Recorder {
    events: Mutex<Vec<qobuzdlx::download::LogEvent>>,
    steps: Mutex<Vec<u8>>,
    albums: Mutex<Vec<String>>,
}

impl Recorder {
    pub fn events(&self) -> Vec<qobuzdlx::download::LogEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn has(&self, wanted: impl Fn(&qobuzdlx::download::LogEvent) -> bool) -> bool {
        self.events().iter().any(wanted)
    }

    pub fn count(&self, wanted: impl Fn(&qobuzdlx::download::LogEvent) -> bool) -> usize {
        self.events().iter().filter(|event| wanted(event)).count()
    }

    /// The overall percentages reported, in order.
    pub fn steps(&self) -> Vec<u8> {
        self.steps.lock().unwrap().clone()
    }

    /// The titles of the albums reported as being processed.
    pub fn albums(&self) -> Vec<String> {
        self.albums.lock().unwrap().clone()
    }
}

impl qobuzdlx::download::Reporter for Recorder {
    fn log(&self, event: qobuzdlx::download::LogEvent) {
        self.events.lock().unwrap().push(event);
    }

    fn album(&self, album: Option<&qobuzdlx::qobuz::Album>) {
        if let Some(album) = album {
            self.albums.lock().unwrap().push(album.title.clone());
        }
    }

    fn step(&self, percent: u8, _track: Option<qobuzdlx::download::StepTrack>) {
        self.steps.lock().unwrap().push(percent);
    }

    fn overall(&self, percent: u8) {
        self.steps.lock().unwrap().push(percent);
    }

    fn transfer(&self, _update: qobuzdlx::download::TransferUpdate) {}

    fn outcome(&self, _outcome: &qobuzdlx::download::Outcome) {}
}

// ─── Pictures ───

/// The smallest JPEG a decoder accepts: one white pixel.
pub const TINY_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0xFF, 0xC4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x7F, 0xFF, 0xD9,
];
