// SPDX-License-Identifier: GPL-3.0-only
//! Native cloud variable provider.
//!
//! Ports the observable behavior of TurboWarp's `cloud-provider.js`:
//!
//! - username anonymization (`player1234` → `player`), 20 character / `[A-Za-z0-9_-]` rule;
//! - one WebSocket connection to the cloud data server, `ws`/`wss` normalization;
//! - `handshake` on open, queued `create`/`rename`/`delete` messages;
//! - at most 10 messages per second (the 50 ms throttle in `cloud-provider.js:53`);
//! - reconnect with `(2^min(attempts, 5) - 1) seconds`, randomized, except close codes
//!   4002 (invalid username), 4003 (server full) and 4004 (project unavailable);
//! - newline-separated `{"method":"set","name":...,"value":...}` messages forwarded to
//!   `vm.postIOData('cloud', {varUpdate})`.
//!
//! The connection runs on a worker thread so the egui/V8 thread never blocks. Requests from the
//! VM (which arrive synchronously from JS) are queued, and server messages are drained by the
//! host's frame tick.
//!
//! ## Why not `tungstenite`?
//!
//! The workspace's CI builds with `--locked`, and this branch may not regenerate `Cargo.lock`
//! locally (local Rust compilation is forbidden). `ureq`/`rustls`/`webpki-roots` are already in
//! the lock file through `egui_extras` → `ehttp`; this module therefore implements the small
//! RFC 6455 client subset the Scratch cloud protocol needs (text frames, ping/pong, close,
//! masking, TLS through `rustls`) on top of those existing dependencies instead of adding a new
//! dependency tree. The frame parser and handshake are covered by the fake-server tests below.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::Value;

/// TurboWarp's default cloud data host (`web/editor-actions.js:54-57`).
pub const DEFAULT_CLOUD_HOST: &str = "wss://clouddata.turbowarp.org";

/// Maximum messages sent per second; TurboWarp throttles cloud data to one message every 50 ms
/// (`cloud-provider.js:36-39,53`).
pub const SEND_INTERVAL: Duration = Duration::from_millis(50);

/// TurboWarp anonymizes generated player names before sending them to the cloud server
/// (`cloud-provider.js:3-8`).
pub fn anonymize_username(username: &str) -> String {
    let lower = username.to_ascii_lowercase();
    if lower.starts_with("player")
        && lower.len() > "player".len()
        && lower["player".len()..].chars().all(|c| c.is_ascii_digit())
        && (2..=7).contains(&(lower.len() - "player".len()))
    {
        "player".to_owned()
    } else {
        username.to_owned()
    }
}

/// Username rule from `web/editor-actions.js:125-129`.
pub fn is_valid_username(username: &str) -> bool {
    username.len() <= 20
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `player####` generator (`web/editor-actions.js:23-25`).
pub fn random_username() -> String {
    let mut rng = Rng::new();
    format!("player{}", 1000 + rng.next_u64() % 9000)
}

/// Add `wss://` when the configured host has no scheme. Native always prefers TLS
/// (`cloud-provider.js:51-53`).
pub fn normalize_cloud_host(host: &str) -> String {
    let host = host.trim();
    if host.contains("ws://") || host.contains("wss://") {
        host.to_owned()
    } else {
        format!("wss://{host}")
    }
}

/// Reconnect delay before jitter, identical to `cloud-provider.js:115-117`.
pub fn exponential_timeout_ms(connection_attempts: u32) -> u64 {
    let exponent = connection_attempts.min(5);
    ((1u64 << exponent).saturating_sub(1)) * 1000
}

/// Reconnect delay with TurboWarp's `Math.random() * exponentialTimeout()` jitter.
pub fn randomized_timeout_ms(connection_attempts: u32, random_fraction: f64) -> u64 {
    let fraction = random_fraction.clamp(0.0, 1.0);
    (exponential_timeout_ms(connection_attempts) as f64 * fraction) as u64
}

/// Events produced by the cloud worker and consumed by the host frame tick.
#[derive(Clone, Debug, PartialEq)]
pub enum CloudEvent {
    Connected,
    VarUpdate { name: String, value: Value },
    /// Close code 4002: the server rejected the username.
    InvalidUsername,
    /// Close code 4003 (overloaded) or 4004 (project unavailable).
    Stopped { code: u16 },
}

struct Shared {
    stop: AtomicBool,
    connected: AtomicBool,
    outgoing: Mutex<VecDeque<String>>,
    events: Mutex<Vec<CloudEvent>>,
}

impl Shared {
    fn push_event(&self, event: CloudEvent) {
        self.events.lock().unwrap().push(event);
    }

    fn drain_events(&self) -> Vec<CloudEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

/// A running cloud connection. Dropping the session stops reconnecting and closes the socket on
/// the worker thread.
pub struct CloudSession {
    shared: Arc<Shared>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl CloudSession {
    /// Connect (and reconnect) to `host` for `project_id` as `username`.
    pub fn start(host: &str, username: &str, project_id: &str) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            connected: AtomicBool::new(false),
            outgoing: Mutex::new(VecDeque::new()),
            events: Mutex::new(Vec::new()),
        });
        let worker_shared = Arc::clone(&shared);
        let host = normalize_cloud_host(host);
        let username = anonymize_username(username);
        let project_id = project_id.to_owned();
        let handle = std::thread::Builder::new()
            .name("rustwarp-cloud".into())
            .spawn(move || worker(worker_shared, host, username, project_id))
            .ok();
        Self { shared, handle }
    }

    /// Whether the WebSocket handshake has completed and the socket is open.
    pub fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::Relaxed)
    }

    /// Queue one newline-terminated JSON message.
    pub fn send(&self, message: String) {
        if self.shared.stop.load(Ordering::Relaxed) {
            return;
        }
        self.shared.outgoing.lock().unwrap().push_back(message);
    }

    /// Drain events generated since the previous poll.
    pub fn poll(&self) -> Vec<CloudEvent> {
        self.shared.drain_events()
    }

    /// Stop the worker without waiting for a possibly blocked connect.
    pub fn shutdown(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.outgoing.lock().unwrap().clear();
        if let Some(handle) = self.handle.take() {
            // Detach instead of joining: the worker may be inside a 10 second TCP connect.
            drop(handle);
        }
    }
}

impl Drop for CloudSession {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn worker(shared: Arc<Shared>, host: String, username: String, project_id: String) {
    let mut attempts = 1u32;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        match WsConnection::connect(&host, Duration::from_secs(10)) {
            Ok(mut connection) => {
                attempts = 1;
                let handshake = cloud_message(
                    "handshake",
                    &username,
                    &project_id,
                    None,
                    None,
                    None,
                );
                if connection.send_text(&handshake).is_err() {
                    sleep_checked(&shared, Duration::from_millis(100));
                    continue;
                }
                shared.connected.store(true, Ordering::Relaxed);
                shared.push_event(CloudEvent::Connected);
                let mut last_send = Instant::now()
                    .checked_sub(SEND_INTERVAL)
                    .unwrap_or_else(Instant::now);
                loop {
                    if shared.stop.load(Ordering::Relaxed) {
                        let _ = connection.close(None);
                        shared.connected.store(false, Ordering::Relaxed);
                        return;
                    }
                    if last_send.elapsed() >= SEND_INTERVAL {
                        let next = shared.outgoing.lock().unwrap().pop_front();
                        if let Some(message) = next {
                            if connection.send_text(&message).is_err() {
                                break;
                            }
                            last_send = Instant::now();
                            continue;
                        }
                    }
                    match connection.next_message() {
                        Ok(Some(WsMessage::Text(text))) => {
                            for line in text.split('\n') {
                                let line = line.trim();
                                if line.is_empty() {
                                    continue;
                                }
                                if let Some(event) = parse_server_message(line) {
                                    shared.push_event(event);
                                }
                            }
                        }
                        Ok(Some(WsMessage::Close(code))) => {
                            match code {
                                Some(4002) => {
                                    shared.connected.store(false, Ordering::Relaxed);
                                    shared.push_event(CloudEvent::InvalidUsername);
                                    return;
                                }
                                Some(4003) | Some(4004) => {
                                    shared.connected.store(false, Ordering::Relaxed);
                                    shared.push_event(CloudEvent::Stopped {
                                        code: code.unwrap_or(0),
                                    });
                                    return;
                                }
                                _ => break,
                            }
                        }
                        Ok(Some(WsMessage::Binary(_))) => {}
                        Ok(None) => {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
                shared.connected.store(false, Ordering::Relaxed);
            }
            Err(err) => {
                log::debug!("[native-cloud] connection to {host} failed: {err}");
            }
        }

        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let mut rng = Rng::new();
        let delay = randomized_timeout_ms(attempts, rng.next_f64());
        attempts = attempts.saturating_add(1);
        log::info!(
            "[native-cloud] reconnecting in {} ms (attempt {attempts})",
            delay
        );
        sleep_checked(&shared, Duration::from_millis(delay));
    }
}

fn sleep_checked(shared: &Shared, duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn parse_server_message(line: &str) -> Option<CloudEvent> {
    let value: Value = serde_json::from_str(line).ok()?;
    if value.get("method").and_then(Value::as_str) != Some("set") {
        return None;
    }
    let name = value.get("name").and_then(Value::as_str)?.to_owned();
    let value = value.get("value").cloned().unwrap_or(Value::Null);
    Some(CloudEvent::VarUpdate { name, value })
}

/// Build a cloud data server message (`cloud-provider.js:158-171`).
pub fn cloud_message(
    method: &str,
    username: &str,
    project_id: &str,
    name: Option<&str>,
    value: Option<Value>,
    new_name: Option<&str>,
) -> String {
    let mut message = serde_json::Map::new();
    message.insert("method".into(), Value::String(method.to_owned()));
    message.insert("user".into(), Value::String(username.to_owned()));
    message.insert("project_id".into(), Value::String(project_id.to_owned()));
    if let Some(name) = name {
        message.insert("name".into(), Value::String(name.to_owned()));
    }
    if let Some(new_name) = new_name {
        message.insert("new_name".into(), Value::String(new_name.to_owned()));
    }
    if let Some(value) = value {
        message.insert("value".into(), value);
    }
    Value::Object(message).to_string()
}

#[derive(Debug, PartialEq)]
enum WsMessage {
    Text(String),
    Binary(Vec<u8>),
    Close(Option<u16>),
}

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;

enum NetStream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for NetStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for NetStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buf),
            Self::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// Minimal RFC 6455 client used for the Scratch cloud protocol.
struct WsConnection {
    stream: NetStream,
    input: Vec<u8>,
    fragment: Vec<u8>,
    fragment_opcode: Option<u8>,
    eof: bool,
}

impl WsConnection {
    fn connect(url: &str, timeout: Duration) -> Result<Self, String> {
        let parsed = WsUrl::parse(url)?;
        let mut last_error = String::new();
        let addrs = (parsed.host.as_str(), parsed.port)
            .to_socket_addrs()
            .map_err(|err| format!("could not resolve {}: {err}", parsed.host))?;
        let mut stream = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(socket) => {
                    stream = Some(socket);
                    break;
                }
                Err(err) => last_error = err.to_string(),
            }
        }
        let stream = stream.ok_or_else(|| {
            format!(
                "could not connect to {}:{}: {last_error}",
                parsed.host, parsed.port
            )
        })?;
        stream
            .set_nodelay(true)
            .map_err(|err| format!("TCP_NODELAY failed: {err}"))?;
        stream
            .set_nonblocking(true)
            .map_err(|err| format!("non-blocking socket failed: {err}"))?;

        let net = if parsed.tls {
            let config = tls_config()?;
            let server_name = ServerName::try_from(parsed.host.clone())
                .map_err(|err| format!("invalid TLS server name: {err}"))?;
            let connection = ClientConnection::new(config, server_name)
                .map_err(|err| format!("TLS setup failed: {err}"))?;
            let mut tls = StreamOwned::new(connection, stream);
            let deadline = Instant::now() + timeout;
            while tls.conn.is_handshaking() {
                match tls.conn.complete_io(&mut tls.sock) {
                    Ok(_) => {}
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        if Instant::now() >= deadline {
                            return Err("TLS handshake timed out".into());
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(err) => return Err(format!("TLS handshake failed: {err}")),
                }
            }
            NetStream::Tls(Box::new(tls))
        } else {
            NetStream::Plain(stream)
        };

        let mut connection = Self {
            stream: net,
            input: Vec::new(),
            fragment: Vec::new(),
            fragment_opcode: None,
            eof: false,
        };
        connection.websocket_handshake(&parsed, timeout)?;
        Ok(connection)
    }

    #[cfg(test)]
    fn from_stream(stream: TcpStream) -> Self {
        Self {
            stream: NetStream::Plain(stream),
            input: Vec::new(),
            fragment: Vec::new(),
            fragment_opcode: None,
            eof: false,
        }
    }

    fn websocket_handshake(&mut self, url: &WsUrl, timeout: Duration) -> Result<(), String> {
        let mut rng = Rng::new();
        let mut key_bytes = [0u8; 16];
        rng.fill(&mut key_bytes);
        let key = BASE64.encode(key_bytes);
        let host_header = if (url.tls && url.port == 443) || (!url.tls && url.port == 80) {
            url.host.clone()
        } else {
            format!("{}:{}", url.host, url.port)
        };
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {host_header}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            url.path
        );
        self.write_all(request.as_bytes(), timeout)?;

        let deadline = Instant::now() + timeout;
        let header_end = loop {
            if let Some(index) = find_subsequence(&self.input, b"\r\n\r\n") {
                break index;
            }
            if Instant::now() >= deadline {
                return Err("WebSocket handshake timed out".into());
            }
            if !self.read_step()? {
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let header_bytes: Vec<u8> = self.input.drain(..header_end + 4).collect();
        let header = String::from_utf8_lossy(&header_bytes);
        let mut lines = header.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        if !status_line.contains(" 101 ") {
            return Err(format!("WebSocket handshake rejected: {status_line}"));
        }
        let expected = BASE64.encode(sha1(format!("{key}{WS_GUID}").as_bytes()));
        let mut accept = None;
        for line in lines {
            if let Some((name, value)) = line.split_once(':')
                && name.trim().eq_ignore_ascii_case("sec-websocket-accept")
            {
                accept = Some(value.trim().to_owned());
            }
        }
        if accept.as_deref() != Some(expected.as_str()) {
            return Err("WebSocket handshake returned an invalid Sec-WebSocket-Accept".into());
        }
        Ok(())
    }

    fn read_step(&mut self) -> Result<bool, String> {
        let read = self.read_some()?;
        if read == 0 && self.eof {
            return Err("cloud socket closed".into());
        }
        Ok(read > 0)
    }

    fn read_some(&mut self) -> Result<usize, String> {
        let mut buffer = [0u8; 8192];
        loop {
            match self.stream.read(&mut buffer) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(0);
                }
                Ok(n) => {
                    self.input.extend_from_slice(&buffer[..n]);
                    if self.input.len() > MAX_MESSAGE_BYTES + 4096 {
                        return Err("cloud server message buffer exceeded".into());
                    }
                    return Ok(n);
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(0);
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err.to_string()),
            }
        }
    }

    fn next_message(&mut self) -> Result<Option<WsMessage>, String> {
        loop {
            if self.input.len() < 2 {
                if !self.read_step()? {
                    return Ok(None);
                }
                continue;
            }
            let first = self.input[0];
            let second = self.input[1];
            let fin = first & 0x80 != 0;
            let opcode = first & 0x0f;
            let masked = second & 0x80 != 0;
            let length_marker = second & 0x7f;
            let (length, header_len) = match length_marker {
                126 => {
                    if self.input.len() < 4 {
                        if !self.read_step()? {
                            return Ok(None);
                        }
                        continue;
                    }
                    (
                        u16::from_be_bytes([self.input[2], self.input[3]]) as usize,
                        4,
                    )
                }
                127 => {
                    if self.input.len() < 10 {
                        if !self.read_step()? {
                            return Ok(None);
                        }
                        continue;
                    }
                    let mut length_bytes = [0u8; 8];
                    length_bytes.copy_from_slice(&self.input[2..10]);
                    let length = u64::from_be_bytes(length_bytes);
                    let Ok(length) = usize::try_from(length) else {
                        return Err("cloud server frame too large".into());
                    };
                    (length, 10)
                }
                other => (other as usize, 2),
            };
            if length > MAX_MESSAGE_BYTES {
                return Err("cloud server frame too large".into());
            }
            let mask_len = if masked { 4 } else { 0 };
            let total = header_len + mask_len + length;
            if self.input.len() < total {
                if !self.read_step()? {
                    return Ok(None);
                }
                continue;
            }
            let mask = if masked {
                Some([
                    self.input[header_len],
                    self.input[header_len + 1],
                    self.input[header_len + 2],
                    self.input[header_len + 3],
                ])
            } else {
                None
            };
            let payload_start = header_len + mask_len;
            let mut payload = self.input[payload_start..total].to_vec();
            self.input.drain(..total);
            if let Some(mask) = mask {
                for (index, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[index % 4];
                }
            }

            match opcode {
                0x8 => {
                    let code = if payload.len() >= 2 {
                        Some(u16::from_be_bytes([payload[0], payload[1]]))
                    } else {
                        None
                    };
                    let _ = self.close(code);
                    return Ok(Some(WsMessage::Close(code)));
                }
                0x9 => {
                    let _ = self.send_frame(0xA, &payload);
                }
                0xA => {}
                0x1 | 0x2 => {
                    if fin {
                        return Ok(Some(if opcode == 0x1 {
                            WsMessage::Text(String::from_utf8_lossy(&payload).into_owned())
                        } else {
                            WsMessage::Binary(payload)
                        }));
                    }
                    self.fragment = payload;
                    self.fragment_opcode = Some(opcode);
                }
                0x0 => {
                    self.fragment.extend_from_slice(&payload);
                    if self.fragment.len() > MAX_MESSAGE_BYTES {
                        return Err("cloud server fragmented message too large".into());
                    }
                    if fin {
                        let payload = std::mem::take(&mut self.fragment);
                        let opcode = self.fragment_opcode.take().unwrap_or(0x1);
                        return Ok(Some(if opcode == 0x1 {
                            WsMessage::Text(String::from_utf8_lossy(&payload).into_owned())
                        } else {
                            WsMessage::Binary(payload)
                        }));
                    }
                }
                _ => return Err("unsupported cloud server opcode".into()),
            }
        }
    }

    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send_frame(0x1, text.as_bytes())
    }

    fn close(&mut self, code: Option<u16>) -> Result<(), String> {
        let payload = code.map(|code| code.to_be_bytes().to_vec()).unwrap_or_default();
        self.send_frame(0x8, &payload)
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        if payload.len() < 126 {
            frame.push(0x80 | payload.len() as u8);
        } else if payload.len() <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        let mut rng = Rng::new();
        let mut mask = [0u8; 4];
        rng.fill(&mut mask);
        frame.extend_from_slice(&mask);
        for (index, byte) in payload.iter().enumerate() {
            frame.push(byte ^ mask[index % 4]);
        }
        self.write_all(&frame, Duration::from_secs(5))
    }

    fn write_all(&mut self, mut bytes: &[u8], timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        while !bytes.is_empty() {
            match self.stream.write(bytes) {
                Ok(0) => return Err("cloud socket closed during write".into()),
                Ok(n) => bytes = &bytes[n..],
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    if Instant::now() >= deadline {
                        return Err("cloud socket write timed out".into());
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(err) => return Err(err.to_string()),
            }
        }
        loop {
            match self.stream.flush() {
                Ok(()) => return Ok(()),
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if Instant::now() >= deadline {
                        return Err("cloud socket flush timed out".into());
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(err) => return Err(err.to_string()),
            }
        }
    }
}

struct WsUrl {
    tls: bool,
    host: String,
    port: u16,
    path: String,
}

impl WsUrl {
    fn parse(url: &str) -> Result<Self, String> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or_else(|| format!("invalid cloud host: {url}"))?;
        let tls = match scheme.to_ascii_lowercase().as_str() {
            "ws" => false,
            "wss" => true,
            other => return Err(format!("unsupported cloud host scheme: {other}")),
        };
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let (host, port) = if host_port.starts_with('[') {
            let close = host_port
                .find(']')
                .ok_or_else(|| format!("invalid cloud host: {url}"))?;
            let host = host_port[..=close].to_owned();
            let port = host_port[close + 1..]
                .strip_prefix(':')
                .and_then(|port| port.parse::<u16>().ok())
                .unwrap_or(if tls { 443 } else { 80 });
            (host, port)
        } else {
            match host_port.rsplit_once(':') {
                Some((host, port)) => (
                    host.to_owned(),
                    port.parse::<u16>()
                        .map_err(|_| format!("invalid cloud host port: {url}"))?,
                ),
                None => (host_port.to_owned(), if tls { 443 } else { 80 }),
            }
        };
        if host.is_empty() {
            return Err(format!("invalid cloud host: {url}"));
        }
        let path = &rest[authority_end..];
        let path = if path.is_empty() {
            "/".to_owned()
        } else if path.starts_with('/') {
            path.split('#').next().unwrap_or("/").to_owned()
        } else {
            format!("/{path}")
        };
        Ok(Self {
            tls,
            host,
            port,
            path,
        })
    }
}

fn tls_config() -> Result<Arc<ClientConfig>, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| format!("TLS versions unavailable: {err}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn sha1(message: &[u8]) -> [u8; 20] {
    let mut h = [
        0x6745_2301u32,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (message.len() as u64).wrapping_mul(8);
    let mut data = message.to_vec();
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in data.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16])
                .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (index, word) in h.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Small non-cryptographic PRNG for masks, keys and reconnect jitter.
struct Rng(u64);

static RNG_COUNTER: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

impl Rng {
    fn new() -> Self {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos() as u64)
            .unwrap_or(0);
        let counter = RNG_COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
        let stack = &counter as *const u64 as u64;
        Self((time ^ counter ^ stack.rotate_left(17)) | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn fill(&mut self, bytes: &mut [u8]) {
        let mut index = 0;
        while index < bytes.len() {
            let chunk = self.next_u64().to_le_bytes();
            let take = (bytes.len() - index).min(chunk.len());
            bytes[index..index + take].copy_from_slice(&chunk[..take]);
            index += take;
        }
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn usernames_and_cloud_hosts_follow_turbowarp_rules() {
        assert_eq!(anonymize_username("player1234"), "player");
        assert_eq!(anonymize_username("Player42"), "player");
        assert_eq!(anonymize_username("player12345678"), "player12345678");
        assert_eq!(anonymize_username("Scratcher"), "Scratcher");
        assert!(is_valid_username("abc_123-ABC"));
        assert!(is_valid_username(""));
        assert!(!is_valid_username("space name"));
        assert!(!is_valid_username(&"a".repeat(21)));
        let random = random_username();
        assert!(random.starts_with("player"));
        assert_eq!(random.len(), 10);
        assert!(is_valid_username(&random));
        assert_eq!(
            normalize_cloud_host("clouddata.turbowarp.org"),
            "wss://clouddata.turbowarp.org"
        );
        assert_eq!(
            normalize_cloud_host("ws://127.0.0.1:9/"),
            "ws://127.0.0.1:9/"
        );
    }

    #[test]
    fn reconnect_backoff_matches_turbowarp() {
        assert_eq!(exponential_timeout_ms(0), 0);
        assert_eq!(exponential_timeout_ms(1), 1_000);
        assert_eq!(exponential_timeout_ms(2), 3_000);
        assert_eq!(exponential_timeout_ms(3), 7_000);
        assert_eq!(exponential_timeout_ms(5), 31_000);
        assert_eq!(exponential_timeout_ms(9), 31_000);
        assert_eq!(randomized_timeout_ms(5, 0.0), 0);
        assert_eq!(randomized_timeout_ms(5, 0.5), 15_500);
        assert_eq!(randomized_timeout_ms(5, 1.0), 31_000);
    }

    #[test]
    fn sha1_and_accept_key_vectors() {
        assert_eq!(
            BASE64.encode(sha1(b"abc")),
            "qZk+NkcGgWq6PiVxeFDCbJzQ2J0="
        );
        // RFC 6455 example handshake.
        assert_eq!(
            BASE64.encode(sha1(
                b"dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
            )),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn cloud_messages_include_optional_fields() {
        assert_eq!(
            cloud_message("handshake", "player", "123", None, None, None),
            r#"{"method":"handshake","project_id":"123","user":"player"}"#
        );
        assert_eq!(
            cloud_message("rename", "u", "1", Some("☁ a"), None, Some("☁ b")),
            r#"{"method":"rename","name":"☁ a","new_name":"☁ b","project_id":"1","user":"u"}"#
        );
        assert_eq!(
            cloud_message("set", "u", "1", Some("☁ a"), Some(Value::from(5)), None),
            r#"{"method":"set","name":"☁ a","project_id":"1","user":"u","value":5}"#
        );
    }

    fn accept_websocket(mut stream: TcpStream) -> io::Result<TcpStream> {
        let mut request = Vec::new();
        let mut buffer = [0u8; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = stream.read(&mut buffer)?;
            if read == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "handshake closed",
                ));
            }
            request.extend_from_slice(&buffer[..read]);
        }
        let text = String::from_utf8_lossy(&request);
        let key = text
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim()
                    .eq_ignore_ascii_case("sec-websocket-key")
                    .then(|| value.trim().to_owned())
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing key"))?;
        let accept = BASE64.encode(sha1(format!("{key}{WS_GUID}").as_bytes()));
        stream.write_all(
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            )
            .as_bytes(),
        )?;
        stream.flush()?;
        Ok(stream)
    }

    #[test]
    fn session_handshakes_receives_updates_and_sends_messages() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (received_tx, received_rx) = mpsc::channel::<String>();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let stream = accept_websocket(stream).unwrap();
            let mut ws = WsConnection::from_stream(stream);
            // Handshake message from the client.
            let handshake = loop {
                match ws.next_message().unwrap() {
                    Some(WsMessage::Text(text)) => break text,
                    Some(_) => continue,
                    None => std::thread::sleep(Duration::from_millis(2)),
                }
            };
            received_tx.send(handshake).unwrap();
            ws.send_text("{\"method\":\"set\",\"name\":\"☁ score\",\"value\":\"42\"}\n")
                .unwrap();
            if let Some(WsMessage::Text(text)) = ws.next_message().unwrap() {
                received_tx.send(text).unwrap();
            }
        });

        let mut session = CloudSession::start(
            &format!("ws://{address}/"),
            "player1234",
            "123",
        );
        session.send(cloud_message(
            "set",
            "player",
            "123",
            Some("☁ score"),
            Some(Value::from(7)),
            None,
        ));

        let handshake = received_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("server receives handshake");
        assert_eq!(
            handshake,
            r#"{"method":"handshake","project_id":"123","user":"player"}"#
        );

        let update = wait_for_update(&session, Duration::from_secs(5));
        assert_eq!(update, ("☁ score".to_owned(), Value::from("42")));

        let sent = received_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("server receives set");
        assert_eq!(
            sent,
            r#"{"method":"set","name":"☁ score","project_id":"123","user":"player","value":7}"#
        );

        session.shutdown();
        // Detach rather than join: the fake server may still be blocked on a read during
        // shutdown; the test process exits cleanly either way.
        drop(server);
    }

    fn wait_for_update(session: &CloudSession, timeout: Duration) -> (String, Value) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            for event in session.poll() {
                if let CloudEvent::VarUpdate { name, value } = event {
                    return (name, value);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for cloud update");
    }
}
