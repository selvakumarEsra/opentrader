/*
 * The desktop GUI test's driver (scripts/desktop-e2e/README.md): debug builds only, and only when the app is started
 * with `OPENTRADER_E2E_DRIVER=<port>`. macOS's web view has no DevTools protocol, so this gives the test what it
 * would use: a loopback HTTP listener on 127.0.0.1:<port> that
 *
 *   POST /eval?window=<label>     runs the body (an async function's body) in that window's page, answers its JSON value
 *   GET  /snapshot?window=<label> the window's page as PNG (the web view's own snapshot, at the screen's scale)
 *   POST /size?window=<label>&w=&h=  sets the window's inner size (logical pixels)
 *   GET  /windows                 the open windows' labels
 *   GET  /opened                  the URLs the app asked the system browser to open (one per line), which it then
 *                                 does not open: the test completes the hub's sign-in itself
 *
 * A page posts an eval's value back to `/result/<id>` (the page's origin is the dev server's, so the answers allow
 * any origin). Nothing of this is compiled into a release build.
 */
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

static PORT: OnceLock<u16> = OnceLock::new();
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WAITING: OnceLock<Mutex<HashMap<u64, oneshot::Sender<String>>>> = OnceLock::new();
static NEXT: AtomicU64 = AtomicU64::new(1);

fn waiting() -> &'static Mutex<HashMap<u64, oneshot::Sender<String>>> {
    WAITING.get_or_init(Default::default)
}

/// In a driven run, a URL for the system browser is kept for the test instead (true: not to be opened).
pub fn capture_url(url: &str) -> bool {
    if PORT.get().is_none() {
        return false;
    }
    OPENED.lock().unwrap().push(url.to_string());
    true
}

pub fn init(app: &AppHandle) {
    let Some(port) = std::env::var("OPENTRADER_E2E_DRIVER").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
    let _ = PORT.set(port);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => l,
            Err(e) => return eprintln!("[e2e] driver not listening on {port}: {e}"),
        };
        eprintln!("[e2e] driver on 127.0.0.1:{port}");
        while let Ok((s, _)) = listener.accept().await {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = serve(app, s).await;
            });
        }
    });
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_request(s: &mut TcpStream) -> std::io::Result<Request> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = s.read(&mut chunk).await?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let target = first.next().unwrap_or("/").to_string();
    let length = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = buf[head_end..].to_vec();
    while body.len() < length {
        let n = s.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    let query = q
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), percent_decode(v)))
        .collect();
    Ok(Request { method, path: path.to_string(), query, body })
}

fn percent_decode(v: &str) -> String {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len()).then(|| u8::from_str_radix(&v[i + 1..i + 3], 16).ok()).flatten();
        match (b[i], hex) {
            (_, Some(x)) => {
                out.push(x);
                i += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

async fn reply(s: &mut TcpStream, status: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\naccess-control-allow-origin: *\r\naccess-control-allow-headers: *\r\nconnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await?;
    s.write_all(body).await
}

async fn serve(app: AppHandle, mut s: TcpStream) -> std::io::Result<()> {
    let r = read_request(&mut s).await?;
    if r.method == "OPTIONS" {
        return reply(&mut s, 204, "text/plain", b"").await;
    }
    let label = r.query.get("window").cloned().unwrap_or_else(|| "main".into());
    match (r.method.as_str(), r.path.as_str()) {
        ("POST", p) if p.starts_with("/result/") => {
            let id = p.trim_start_matches("/result/").parse::<u64>().unwrap_or(0);
            if let Some(tx) = waiting().lock().unwrap().remove(&id) {
                let _ = tx.send(String::from_utf8_lossy(&r.body).to_string());
            }
            reply(&mut s, 200, "text/plain", b"ok").await
        }
        ("POST", "/eval") => {
            let Some(w) = app.get_webview_window(&label) else { return reply(&mut s, 404, "text/plain", b"no such window").await };
            let id = NEXT.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = oneshot::channel();
            waiting().lock().unwrap().insert(id, tx);
            let port = PORT.get().copied().unwrap_or(0);
            let code = String::from_utf8_lossy(&r.body).to_string();
            // The value (or the error) goes back as JSON: {"ok": value} or {"error": message}.
            let js = format!(
                "(async () => {{ let out; try {{ const v = await (async () => {{ {code}\n }})(); out = JSON.stringify({{ ok: v === undefined ? null : v }}); }} \
                 catch (e) {{ out = JSON.stringify({{ error: String(e && e.stack || e) }}); }} \
                 fetch('http://127.0.0.1:{port}/result/{id}', {{ method: 'POST', body: out }}); }})();"
            );
            if let Err(e) = w.eval(&js) {
                waiting().lock().unwrap().remove(&id);
                return reply(&mut s, 500, "text/plain", e.to_string().as_bytes()).await;
            }
            match tokio::time::timeout(Duration::from_secs(120), rx).await {
                Ok(Ok(v)) => reply(&mut s, 200, "application/json", v.as_bytes()).await,
                _ => {
                    waiting().lock().unwrap().remove(&id);
                    reply(&mut s, 504, "text/plain", b"the page did not answer").await
                }
            }
        }
        ("GET", "/snapshot") => match snapshot(&app, &label).await {
            Ok(png) => reply(&mut s, 200, "image/png", &png).await,
            Err(e) => reply(&mut s, 500, "text/plain", e.as_bytes()).await,
        },
        ("POST", "/size") => {
            let Some(w) = app.get_webview_window(&label) else { return reply(&mut s, 404, "text/plain", b"no such window").await };
            let num = |k: &str| r.query.get(k).and_then(|v| v.parse::<f64>().ok());
            let (Some(width), Some(height)) = (num("w"), num("h")) else { return reply(&mut s, 400, "text/plain", b"w and h").await };
            let _ = w.set_size(tauri::LogicalSize::new(width, height));
            reply(&mut s, 200, "text/plain", b"ok").await
        }
        ("GET", "/windows") => {
            let labels: Vec<String> = app.webview_windows().keys().cloned().collect();
            reply(&mut s, 200, "application/json", serde_json::to_string(&labels).unwrap_or_default().as_bytes()).await
        }
        ("GET", "/opened") => {
            let list = OPENED.lock().unwrap().join("\n");
            reply(&mut s, 200, "text/plain", list.as_bytes()).await
        }
        _ => reply(&mut s, 404, "text/plain", b"unknown").await,
    }
}

/// The window's page as PNG: WKWebView's snapshot of its whole bounds.
#[cfg(target_os = "macos")]
async fn snapshot(app: &AppHandle, label: &str) -> Result<Vec<u8>, String> {
    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    let w = app.get_webview_window(label).ok_or("no such window")?;
    let (tx, rx) = oneshot::channel::<Result<Vec<u8>, String>>();
    let tx = Mutex::new(Some(tx));
    w.with_webview(move |pw| unsafe {
        let view = pw.inner() as *mut AnyObject;
        let config: *mut AnyObject = msg_send![class!(WKSnapshotConfiguration), new];
        let block = RcBlock::new(move |image: *mut AnyObject, _error: *mut AnyObject| {
            let out = if image.is_null() {
                Err("no snapshot".to_string())
            } else {
                // NSImage -> TIFF -> NSBitmapImageRep -> PNG (NSBitmapImageFileTypePNG = 4).
                let tiff: *mut AnyObject = msg_send![image, TIFFRepresentation];
                let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff];
                let props: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
                let png: *mut AnyObject = msg_send![rep, representationUsingType: 4usize, properties: props];
                if png.is_null() {
                    Err("no PNG".to_string())
                } else {
                    let len: usize = msg_send![png, length];
                    let bytes: *const u8 = msg_send![png, bytes];
                    Ok(std::slice::from_raw_parts(bytes, len).to_vec())
                }
            };
            if let Some(tx) = tx.lock().unwrap().take() {
                let _ = tx.send(out);
            }
        });
        let _: () = msg_send![view, takeSnapshotWithConfiguration: config, completionHandler: &*block];
        let _: () = msg_send![config, release];
    })
    .map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(30), rx).await.map_err(|_| "snapshot timed out".to_string())?.map_err(|_| "snapshot dropped".to_string())?
}

#[cfg(not(target_os = "macos"))]
async fn snapshot(_app: &AppHandle, _label: &str) -> Result<Vec<u8>, String> {
    Err("snapshots are macOS only here (elsewhere the web view has a DevTools protocol)".into())
}
