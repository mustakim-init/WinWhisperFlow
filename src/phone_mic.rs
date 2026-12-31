use parking_lot::Mutex;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

const PHONE_PAGE: &str = include_str!("../assets/phone.html");
pub const DEFAULT_PORT: u16 = 8766;
/// If the phone page disappears mid-recording without telling the server, the
/// "recording" indicator clears itself after this long.
const RECORDING_STALE: Duration = Duration::from_secs(600);
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug)]
pub struct PhoneStatus {
    pub running: bool,
    pub url: String,
    pub port: u16,
    pub recording: bool,
}

#[derive(Clone)]
pub struct PhoneMic {
    inner: Arc<PhoneInner>,
}

struct PhoneInner {
    running: AtomicBool,
    recording_count: AtomicUsize,
    recording_since: Mutex<Option<Instant>>,
    url: Mutex<String>,
    port: Mutex<u16>,
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    audio_tx: mpsc::UnboundedSender<PhoneAudioJob>,
    events: Arc<dyn Fn(PhoneEvent) + Send + Sync>,
}

pub enum PhoneEvent {
    Status(PhoneStatus),
    Log(String),
}

pub struct PhoneAudioJob {
    pub wav_path: String,
    pub reply: oneshot::Sender<Result<String, String>>,
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if let IpAddr::V4(v4) = addr.ip() {
                    if !v4.is_loopback() && !v4.is_unspecified() {
                        return v4.to_string();
                    }
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = crypto_provider().install_default();
    });
}

/// The phone mic server is a LAN-only endpoint with a self-signed certificate,
/// so the ring provider is enough here. rustls marks `ring::default_provider`
/// as deprecated because ring has no post-quantum key exchange; the suggested
/// alternative (aws-lc-rs) would add a C/assembly build dependency for no
/// practical gain on a local link.
#[allow(deprecated)]
fn crypto_provider() -> tokio_rustls::rustls::crypto::CryptoProvider {
    tokio_rustls::rustls::crypto::ring::default_provider()
}

fn generate_cert() -> Result<(Vec<u8>, Vec<u8>), String> {
    let certified = rcgen::generate_simple_self_signed(vec![
        "WinWhisperFlow".to_string(),
        "localhost".to_string(),
        "127.0.0.1".to_string(),
    ])
    .map_err(|e| format!("Could not create phone mic certificate: {e}"))?;
    let cert_der = certified.cert.der().to_vec();
    let key_der = certified.key_pair.serialize_der();
    Ok((cert_der, key_der))
}

fn status_of(inner: &PhoneInner) -> PhoneStatus {
    let recording = if inner.recording_count.load(Ordering::SeqCst) > 0 {
        true
    } else {
        let mut since = inner.recording_since.lock();
        match *since {
            Some(started) if started.elapsed() < RECORDING_STALE => true,
            Some(_) => {
                *since = None;
                false
            }
            None => false,
        }
    };
    PhoneStatus {
        running: inner.running.load(Ordering::SeqCst),
        url: inner.url.lock().clone(),
        port: *inner.port.lock(),
        recording,
    }
}

fn emit_status(inner: &PhoneInner) {
    (inner.events)(PhoneEvent::Status(status_of(inner)));
}

impl PhoneMic {
    pub fn new<F>(events: F) -> (Self, mpsc::UnboundedReceiver<PhoneAudioJob>)
    where
        F: Fn(PhoneEvent) + Send + Sync + 'static,
    {
        let (audio_tx, audio_rx) = mpsc::unbounded_channel();
        let inner = Arc::new(PhoneInner {
            running: AtomicBool::new(false),
            recording_count: AtomicUsize::new(0),
            recording_since: Mutex::new(None),
            url: Mutex::new(String::new()),
            port: Mutex::new(DEFAULT_PORT),
            shutdown: Mutex::new(None),
            thread: Mutex::new(None),
            audio_tx,
            events: Arc::new(events),
        });
        (Self { inner }, audio_rx)
    }

    pub fn status(&self) -> PhoneStatus {
        status_of(&self.inner)
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    pub fn start(&self, port: u16) -> Result<(), String> {
        self.stop();
        ensure_crypto_provider();
        let port = if port == 0 { DEFAULT_PORT } else { port };
        let (cert_der, key_der) = generate_cert()?;
        let certs = vec![CertificateDer::from(cert_der)];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key_der));
        let mut config = ServerConfig::builder_with_provider(Arc::new(crypto_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("Could not configure phone mic TLS: {e}"))?
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .map_err(|e| format!("Could not configure phone mic certificate: {e}"))?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(config));

        let std_listener = std::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .map_err(|e| format!("Could not start phone mic server on port {port}: {e}"))?;
        std_listener
            .set_nonblocking(true)
            .map_err(|e| format!("Could not configure phone mic server: {e}"))?;

        let local_ip = detect_lan_ip();
        let url = format!("https://{local_ip}:{port}/");
        *self.inner.url.lock() = url.clone();
        *self.inner.port.lock() = port;
        self.inner.running.store(true, Ordering::SeqCst);

        let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
        *self.inner.shutdown.lock() = Some(shutdown_tx);
        let inner = self.inner.clone();
        let emit = self.inner.events.clone();

        let spawned = std::thread::Builder::new()
            .name("wwf-phone-runtime".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        emit(PhoneEvent::Log(format!("Phone mic server failed: {e}")));
                        inner.running.store(false, Ordering::SeqCst);
                        emit_status(&inner);
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match TcpListener::from_std(std_listener) {
                        Ok(l) => l,
                        Err(e) => {
                            emit(PhoneEvent::Log(format!("Phone mic server failed: {e}")));
                            inner.running.store(false, Ordering::SeqCst);
                            emit_status(&inner);
                            return;
                        }
                    };
                    emit(PhoneEvent::Log(format!("Phone mic server started on {url}")));
                    loop {
                        tokio::select! {
                            _ = &mut shutdown_rx => break,
                            accepted = listener.accept() => {
                                match accepted {
                                    Ok((stream, _addr)) => {
                                        let acceptor = acceptor.clone();
                                        let inner = inner.clone();
                                        let emit = emit.clone();
                                        tokio::spawn(async move {
                                            if let Err(e) = handle_connection(stream, acceptor, inner, emit.clone()).await {
                                                emit(PhoneEvent::Log(format!("Phone mic client error: {e}")));
                                            }
                                        });
                                    }
                                    Err(e) => {
                                        emit(PhoneEvent::Log(format!("Phone mic accept error: {e}")));
                                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                                    }
                                }
                            }
                        }
                    }
                    *inner.recording_since.lock() = None;
                    inner.running.store(false, Ordering::SeqCst);
                    emit(PhoneEvent::Log("Phone mic server stopped".into()));
                    emit_status(&inner);
                });
            });

        match spawned {
            Ok(handle) => {
                *self.inner.thread.lock() = Some(handle);
                self.emit_status();
                Ok(())
            }
            Err(e) => {
                self.inner.running.store(false, Ordering::SeqCst);
                *self.inner.shutdown.lock() = None;
                self.inner.url.lock().clear();
                self.emit_status();
                Err(format!("Could not start phone mic thread: {e}"))
            }
        }
    }

    /// Stop the server and wait for its listener thread to exit so the port is
    /// free for an immediate restart.
    pub fn stop(&self) {
        let tx = self.inner.shutdown.lock().take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        let handle = self.inner.thread.lock().take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        self.inner.running.store(false, Ordering::SeqCst);
        *self.inner.recording_since.lock() = None;
        self.emit_status();
    }

    fn emit_status(&self) {
        emit_status(&self.inner);
    }
}

impl Drop for PhoneMic {
    fn drop(&mut self) {
        let tx = self.inner.shutdown.lock().take();
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
        let handle = self.inner.thread.lock().take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

async fn read_with_timeout(
    tls: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    buf: &mut [u8],
    timeout: Duration,
) -> Result<usize, String> {
    match tokio::time::timeout(timeout, tls.read(buf)).await {
        Ok(Ok(n)) => Ok(n),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Connection timed out".into()),
    }
}

/// Parse the request line and Content-Length from a raw HTTP header block.
fn parse_request(buf: &[u8], header_end: usize) -> (String, String, usize) {
    let header_text = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = header_text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split(' ');
    let method = parts.next().unwrap_or("").to_string();
    let raw_path = parts.next().unwrap_or("");
    let path = raw_path.split('?').next().unwrap_or(raw_path).to_string();
    let mut content_length: usize = 0;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }
    (method, path, content_length)
}

async fn handle_connection(
    stream: tokio::net::TcpStream,
    acceptor: TlsAcceptor,
    inner: Arc<PhoneInner>,
    emit: Arc<dyn Fn(PhoneEvent) + Send + Sync>,
) -> Result<(), String> {
    let mut tls = match tokio::time::timeout(Duration::from_secs(10), acceptor.accept(stream)).await {
        Ok(Ok(tls)) => tls,
        Ok(Err(e)) => return Err(e.to_string()),
        Err(_) => return Err("TLS handshake timed out".into()),
    };
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    let mut tmp = [0u8; 8192];
    let header_end;
    loop {
        let n = read_with_timeout(&mut tls, &mut tmp, Duration::from_secs(15)).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return Ok(());
        }
    }

    let (method, path, content_length) = parse_request(&buf, header_end);

    match (method.as_str(), path.as_str()) {
        ("GET", "/") => {
            let body = PHONE_PAGE.as_bytes();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = tls.write_all(head.as_bytes()).await;
            let _ = tls.write_all(body).await;
            let _ = tls.shutdown().await;
        }
        ("POST", "/recording") => {
            *inner.recording_since.lock() = Some(Instant::now());
            emit_status(&inner);
            (emit)(PhoneEvent::Log("Phone recording started".into()));
            let _ = tls
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = tls.shutdown().await;
        }
        ("POST", "/recording/cancel") => {
            *inner.recording_since.lock() = None;
            emit_status(&inner);
            let _ = tls
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = tls.shutdown().await;
        }
        ("POST", "/audio") => {
            if inner.recording_since.lock().take().is_some() {
                emit_status(&inner);
            }
            if content_length == 0 || content_length > 120_000_000 {
                write_text_response(&mut tls, 400, "Bad Request", "Invalid Content-Length").await;
                return Ok(());
            }
            let mut body = Vec::with_capacity(content_length);
            let already = buf.len().saturating_sub(header_end);
            if already > 0 {
                body.extend_from_slice(&buf[header_end..(header_end + already).min(buf.len())]);
            }
            while body.len() < content_length {
                let want = (content_length - body.len()).min(tmp.len());
                let n = read_with_timeout(&mut tls, &mut tmp[..want], Duration::from_secs(60)).await?;
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&tmp[..n]);
            }
            if body.len() < content_length {
                write_text_response(&mut tls, 400, "Bad Request", "Incomplete audio upload").await;
                return Ok(());
            }
            body.truncate(content_length);
            (emit)(PhoneEvent::Log("Processing phone audio...".into()));
            let wav_path = std::env::temp_dir().join(format!(
                "winwhisper-phone-{}.wav",
                uuid::Uuid::new_v4().simple()
            ));
            if let Err(e) = std::fs::write(&wav_path, &body) {
                write_text_response(&mut tls, 500, "Internal Server Error", &format!("Could not save audio: {e}")).await;
                return Ok(());
            }
            let _count = PhoneCountGuard::new(inner.clone());
            let (reply_tx, reply_rx) = oneshot::channel();
            let sent = inner.audio_tx.send(PhoneAudioJob {
                wav_path: wav_path.to_string_lossy().to_string(),
                reply: reply_tx,
            });
            if sent.is_err() {
                let _ = std::fs::remove_file(&wav_path);
                write_text_response(&mut tls, 503, "Service Unavailable", "Transcription service is not running").await;
                return Ok(());
            }
            let result = match tokio::time::timeout(TRANSCRIBE_TIMEOUT, reply_rx).await {
                Ok(Ok(Ok(text))) => text,
                Ok(Ok(Err(e))) => format!("Transcription error: {e}"),
                Ok(Err(_)) => "Transcription error: worker stopped".to_string(),
                Err(_) => "Transcription timed out".to_string(),
            };
            // The worker thread owns the temp file and deletes it when done.
            write_text_response(&mut tls, 200, "OK", &result).await;
            (emit)(PhoneEvent::Log("Phone transcription complete".into()));
        }
        _ => {
            write_text_response(&mut tls, 404, "Not Found", "").await;
        }
    }
    Ok(())
}

struct PhoneCountGuard {
    inner: Arc<PhoneInner>,
}

impl PhoneCountGuard {
    fn new(inner: Arc<PhoneInner>) -> Self {
        let prev = inner.recording_count.fetch_add(1, Ordering::SeqCst);
        if prev == 0 {
            emit_status(&inner);
        }
        Self { inner }
    }
}

impl Drop for PhoneCountGuard {
    fn drop(&mut self) {
        let prev = self.inner.recording_count.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            emit_status(&self.inner);
        }
    }
}

async fn write_text_response(
    tls: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    code: u16,
    reason: &str,
    body: &str,
) {
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = tls.write_all(head.as_bytes()).await;
    let _ = tls.write_all(body.as_bytes()).await;
    let _ = tls.shutdown().await;
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[allow(dead_code)]
pub fn wav_from_pcm16(pcm: &[u8], sample_rate: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44 + pcm.len());
    let data_size = pcm.len() as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_page_embedded() {
        assert!(PHONE_PAGE.contains("<!DOCTYPE html>"));
        assert!(PHONE_PAGE.contains("fetch('audio'"));
        assert!(PHONE_PAGE.contains("Tap to Record"));
        assert!(!PHONE_PAGE.contains("ðŸ"), "page must be valid UTF-8, not mojibake");
        assert!(!PHONE_PAGE.starts_with('\u{feff}'), "no BOM");
    }

    #[test]
    fn wav_pcm_header() {
        let wav = wav_from_pcm16(&[0u8; 320], 16000);
        assert_eq!(wav.len(), 44 + 320);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
    }

    #[test]
    fn find_header_terminator() {
        assert_eq!(find_subslice(b"abc\r\n\r\ndef", b"\r\n\r\n"), Some(3));
        assert_eq!(find_subslice(b"abc", b"\r\n\r\n"), None);
    }

    #[test]
    fn lan_ip_is_valid() {
        let ip = detect_lan_ip();
        assert!(ip.parse::<IpAddr>().is_ok());
    }

    #[test]
    fn request_parser_handles_query_and_case_insensitive_headers() {
        let raw = b"POST /audio?token=1 HTTP/1.1\r\nHost: x\r\ncontent-length: 1234\r\n\r\n";
        let (method, path, len) = parse_request(raw, raw.len());
        assert_eq!(method, "POST");
        assert_eq!(path, "/audio");
        assert_eq!(len, 1234);

        let raw = b"GET / HTTP/1.1\r\n\r\n";
        assert_eq!(parse_request(raw, raw.len()), ("GET".into(), "/".into(), 0));

        let raw = b"POST /audio HTTP/1.1\r\nContent-Length: nope\r\n\r\n";
        assert_eq!(parse_request(raw, raw.len()).2, 0);
    }

    #[test]
    fn recording_flag_tracks_guard_and_recording_endpoint() {
        let events: Arc<Mutex<Vec<PhoneStatus>>> = Arc::new(Mutex::new(Vec::new()));
        let ev_clone = events.clone();
        let (mic, _rx) = PhoneMic::new(move |ev| {
            if let PhoneEvent::Status(s) = ev {
                ev_clone.lock().push(s);
            }
        });
        assert!(!mic.status().recording);
        {
            let guard = PhoneCountGuard::new(mic.inner.clone());
            assert!(mic.status().recording);
            drop(guard);
        }
        assert!(!mic.status().recording);
        *mic.inner.recording_since.lock() = Some(Instant::now());
        assert!(mic.status().recording);
        *mic.inner.recording_since.lock() = Some(Instant::now() - RECORDING_STALE - Duration::from_secs(1));
        assert!(!mic.status().recording, "stale recording marker clears itself");
        assert!(events.lock().len() >= 2);
    }

    #[test]
    fn concurrent_guards_do_not_lose_count() {
        let (mic, _rx) = PhoneMic::new(|_| {});
        let mut handles = Vec::new();
        for _ in 0..8 {
            let inner = mic.inner.clone();
            handles.push(std::thread::spawn(move || {
                for _ in 0..50 {
                    let guard = PhoneCountGuard::new(inner.clone());
                    drop(guard);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(mic.inner.recording_count.load(Ordering::SeqCst), 0);
        assert!(!mic.status().recording);
    }
}
