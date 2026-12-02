/*
 * One connection to OpenD, kept up for the whole session: connect, InitConnect, KeepAlive at the interval OpenD
 * asks for, and again 5 s after each loss (or at once when the user changes the address). Answers find their
 * request by serial number; pushes go out as events, after a `Connected` event that tells the stream to subscribe
 * again. Requests wait for InitConnect to be done. With the user's RSA key the connection is encrypted
 * (`crypt.rs`); when the key cannot be read the plugin does not connect at all.
 */
use super::crypt::{Aes, Rsa, Seal};
use super::frame::{self, Frame};
use super::proto;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot, watch};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// KeepAlive intervals without a word from OpenD after which the connection is dead, though the system may still
/// hold it open (the computer slept or changed networks): OpenD answers each KeepAlive at once.
const SILENT_BEATS: u32 = 3;
/// The SDK's own client version; OpenD checks it is not too old.
const CLIENT_VER: i32 = 300;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A new connection is ready: what was subscribed is gone with the old one.
    Connected,
    Push { proto: u32, s2c: Value },
}

type Answer = oneshot::Sender<Result<Value, String>>;
/// A message to send: proto, serial and plain body; the writer encrypts it for its connection.
type Outgoing = (u32, u32, Vec<u8>);
type Link = mpsc::UnboundedSender<Outgoing>;

/// Where OpenD is, and the RSA key file when the connection is encrypted.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    addr: String,
    key: Option<String>,
}

/// Who InitConnect says this connection is: trading needs both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Login {
    pub conn_id: u64,
    pub user_id: u64,
}

struct Inner {
    target: watch::Sender<Target>,
    /// The connection, once InitConnect is done.
    link: Mutex<Option<Link>>,
    login: Mutex<Option<Login>>,
    pending: Mutex<HashMap<u32, Answer>>,
    serial: AtomicU32,
    events: mpsc::UnboundedSender<Event>,
}

#[derive(Clone)]
pub struct Client(Arc<Inner>);

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Client {
    pub fn new(addr: String) -> (Client, mpsc::UnboundedReceiver<Event>) {
        let (events, rx) = mpsc::unbounded_channel();
        let inner = Inner {
            target: watch::Sender::new(Target { addr, key: None }),
            link: Mutex::new(None),
            login: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            serial: AtomicU32::new(0),
            events,
        };
        (Client(Arc::new(inner)), rx)
    }

    pub fn addr(&self) -> String {
        self.0.target.borrow().addr.clone()
    }

    /// A new address: the connection moves to it at once.
    pub fn set_addr(&self, addr: String) {
        self.0.target.send_if_modified(|t| (t.addr != addr).then(|| t.addr = addr).is_some());
    }

    /// The RSA key file OpenD is set up with, or none for a plain connection: the connection starts again with it.
    pub fn set_key(&self, key: Option<String>) {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        self.0.target.send_if_modified(|t| (t.key != key).then(|| t.key = key).is_some());
    }

    /// The connection's login, while connected.
    pub fn login(&self) -> Option<Login> {
        *locked(&self.0.login)
    }

    /// `c2s` as message `proto`; the answer's `s2c`, or OpenD's reason when it refused.
    pub async fn request(&self, proto: u32, c2s: Value) -> Result<Value, String> {
        let link = locked(&self.0.link).clone().ok_or_else(|| self.unreachable())?;
        self.exchange(&link, proto, c2s).await
    }

    async fn exchange(&self, link: &Link, proto: u32, c2s: Value) -> Result<Value, String> {
        let serial = self.0.serial.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
        let (tx, rx) = oneshot::channel();
        locked(&self.0.pending).insert(serial, tx);
        let body = serde_json::to_vec(&json!({ "c2s": c2s })).map_err(|e| e.to_string())?;
        if link.send((proto, serial, body)).is_err() {
            locked(&self.0.pending).remove(&serial);
            return Err(self.unreachable());
        }
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(self.unreachable()),
            Err(_) => {
                locked(&self.0.pending).remove(&serial);
                Err(format!("OpenD did not answer message {proto} in time"))
            }
        }
    }

    fn unreachable(&self) -> String {
        format!("OpenD is not reachable at {}", self.addr())
    }

    /// Keeps the connection up until the process ends.
    pub async fn run(self) {
        let mut down_logged = false;
        let mut target_rx = self.0.target.subscribe();
        loop {
            let target = target_rx.borrow_and_update().clone();
            let addr = target.addr.clone();
            match self.session(&target, &mut target_rx).await {
                Ok(()) => {
                    println!("[warn] the connection to OpenD at {addr} ended");
                    down_logged = false;
                }
                Err(e) if !down_logged => {
                    println!("[warn] {e}; trying again every {} s", RETRY.as_secs());
                    down_logged = true;
                }
                Err(_) => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(RETRY) => {}
                _ = target_rx.changed() => down_logged = false,
            }
        }
    }

    /// One connection: Ok when it was up and then lost, Err when it never came up.
    async fn session(&self, target: &Target, target_rx: &mut watch::Receiver<Target>) -> Result<(), String> {
        let addr = target.addr.as_str();
        // No plain connection when the user asked for an encrypted one.
        let rsa = target.key.as_deref().map(Rsa::read).transpose()?;
        let seal = Arc::new(Mutex::new(Seal { rsa, aes: None }));
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
            .await
            .map_err(|_| format!("OpenD is not reachable at {addr}"))?
            .map_err(|e| format!("OpenD is not reachable at {addr}: {e}"))?;
        let _ = stream.set_nodelay(true);
        let (read, mut write) = stream.into_split();
        let (tx, mut rx) = mpsc::unbounded_channel::<Outgoing>();
        let writer_seal = seal.clone();
        let writer = tokio::spawn(async move {
            while let Some((proto, serial, plain)) = rx.recv().await {
                let sealed = locked(&writer_seal).close(proto, &plain);
                let bytes = match sealed {
                    Ok(sealed) => frame::encode_sealed(proto, serial, &plain, &sealed),
                    Err(e) => {
                        println!("[error] {e}");
                        return;
                    }
                };
                if write.write_all(&bytes).await.is_err() {
                    return;
                }
            }
        });
        let me = self.clone();
        let reader_seal = seal.clone();
        let heard = Arc::new(Mutex::new(tokio::time::Instant::now()));
        let reader_heard = heard.clone();
        let mut reader = tokio::spawn(async move { me.read_loop(read, reader_seal, reader_heard).await });

        let encrypted = locked(&seal).is_on();
        let algo = if encrypted { proto::PACKET_ENC_AES_CBC } else { proto::PACKET_ENC_NONE };
        let init = self
            .exchange(&tx, proto::INIT_CONNECT, json!({
                "clientVer": CLIENT_VER, "clientID": "opentrader-moomoo", "recvNotify": false,
                "packetEncAlgo": algo, "pushProtoFmt": frame::FORMAT_JSON,
                "programmingLanguage": "Rust",
            }))
            .await
            .and_then(|s2c| {
                if encrypted {
                    let key = s2c.get("connAESKey").and_then(Value::as_str).unwrap_or_default();
                    let iv = s2c.get("aesCBCiv").and_then(Value::as_str);
                    locked(&seal).aes = Some(Aes::new(key.as_bytes(), iv.map(str::as_bytes))?);
                }
                Ok(s2c)
            });
        let result = match init {
            Err(e) => Err(format!("OpenD at {addr} refused the connection: {e}")),
            Ok(s2c) => {
                let id = |k: &str| s2c.get(k).and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok())).unwrap_or(0);
                *locked(&self.0.login) = Some(Login { conn_id: id("connID"), user_id: id("loginUserID") });
                *locked(&self.0.link) = Some(tx);
                let every = s2c.get("keepAliveInterval").and_then(Value::as_u64).unwrap_or(10).max(1);
                println!("[info] connected to OpenD at {addr}{}", if encrypted { ", encrypted" } else { "" });
                let _ = self.0.events.send(Event::Connected);
                let mut beat = tokio::time::interval(Duration::from_secs(every));
                beat.tick().await;
                loop {
                    tokio::select! {
                        _ = &mut reader => break,
                        _ = target_rx.changed() => break,
                        _ = beat.tick() => {
                            if locked(&heard).elapsed() >= Duration::from_secs(every) * SILENT_BEATS {
                                println!("[warn] OpenD at {addr} has not answered for {} s", every * u64::from(SILENT_BEATS));
                                break;
                            }
                            let me = self.clone();
                            let now = chrono::Utc::now().timestamp();
                            tokio::spawn(async move { me.request(proto::KEEP_ALIVE, json!({ "time": now })).await });
                        }
                    }
                }
                Ok(())
            }
        };
        *locked(&self.0.link) = None;
        *locked(&self.0.login) = None;
        writer.abort();
        reader.abort();
        // Whoever still waits learns the connection is gone (their sender is dropped).
        locked(&self.0.pending).clear();
        result
    }

    /// Reads frames until the connection ends; `heard` is when the last one came.
    async fn read_loop(self, mut read: OwnedReadHalf, seal: Arc<Mutex<Seal>>, heard: Arc<Mutex<tokio::time::Instant>>) {
        let mut buf = Vec::with_capacity(64 << 10);
        let mut chunk = vec![0u8; 64 << 10];
        loop {
            loop {
                match frame::decode_with(&mut buf, |proto, body| locked(&seal).open(proto, body)) {
                    Ok(Some(f)) => self.dispatch(f),
                    Ok(None) => break,
                    Err(e) => {
                        println!("[error] {e}");
                        return;
                    }
                }
            }
            match read.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(n) => {
                    *locked(&heard) = tokio::time::Instant::now();
                    buf.extend_from_slice(&chunk[..n]);
                }
            }
        }
    }

    fn dispatch(&self, f: Frame) {
        let answer = serde_json::from_slice::<Value>(&f.body)
            .map_err(|e| format!("OpenD sent unreadable message {}: {e}", f.proto))
            .and_then(|v| outcome(f.proto, v));
        if proto::is_push(f.proto) {
            if let Ok(s2c) = answer {
                let _ = self.0.events.send(Event::Push { proto: f.proto, s2c });
            }
        } else if let Some(tx) = locked(&self.0.pending).remove(&f.serial) {
            let _ = tx.send(answer);
        }
    }
}

/// A Response's `s2c` when `retType` is 0, else its `retMsg`.
pub fn outcome(proto: u32, v: Value) -> Result<Value, String> {
    if v.get("retType").and_then(Value::as_i64).unwrap_or(-400) != 0 {
        let msg = v.get("retMsg").and_then(Value::as_str).filter(|m| !m.is_empty());
        return Err(msg.map_or_else(|| format!("OpenD refused message {proto}"), str::to_string));
    }
    Ok(v.get("s2c").cloned().unwrap_or_else(|| json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_its_s2c_or_its_reason() {
        assert_eq!(outcome(1, json!({"retType":0,"s2c":{"a":1}})), Ok(json!({"a":1})));
        assert_eq!(outcome(1, json!({"retType":0})), Ok(json!({})));
        assert_eq!(outcome(3103, json!({"retType":-1,"retMsg":"quota exceeded"})), Err("quota exceeded".into()));
        assert_eq!(outcome(3103, json!({"retType":-1})), Err("OpenD refused message 3103".into()));
    }

    /// A fake OpenD asking a KeepAlive every second: it answers InitConnect on each connection, and the KeepAlives
    /// only when `answers`; it never closes a connection (a half-open socket, when it does not answer).
    async fn fake_opend(answers: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = vec![0u8; 4096];
                    // Until the client closes it.
                    loop {
                        while let Ok(Some(f)) = frame::decode(&mut buf) {
                            let s2c = match f.proto {
                                proto::INIT_CONNECT => json!({"connID":1,"loginUserID":2,"keepAliveInterval":1}),
                                _ if answers => json!({}),
                                _ => continue,
                            };
                            let body = serde_json::to_vec(&json!({"retType":0,"s2c":s2c})).unwrap();
                            let _ = sock.write_all(&frame::encode(f.proto, f.serial, &body)).await;
                        }
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                });
            }
        });
        addr
    }

    /// The `Connected` events of a client of `addr` over `secs` seconds.
    async fn connections(addr: String, secs: u64) -> usize {
        let (client, mut events) = Client::new(addr);
        tokio::spawn(client.run());
        let mut n = 0;
        let _ = tokio::time::timeout(Duration::from_secs(secs), async {
            while let Some(e) = events.recv().await {
                if e == Event::Connected {
                    n += 1;
                }
            }
        })
        .await;
        n
    }

    // specs/moomoo-plugin.md REQ-MOOMOO-002.A3
    #[tokio::test]
    async fn an_opend_that_stops_answering_is_connected_again() {
        assert!(connections(fake_opend(false).await, 10).await >= 2);
    }

    #[tokio::test]
    async fn an_opend_that_answers_keeps_its_connection() {
        assert_eq!(connections(fake_opend(true).await, 6).await, 1);
    }
}
