/*
 * Settings > Plugins: the plugins installed on this computer, from the catalog or from a file, and the Plugin API they
 * connect to (`opentrader_core::plugins::hub`, plugins/PROTOCOL.md).
 *
 * A plugin lives in `<app data>/plugins/<id>/` (its package unpacked) and keeps its own files in
 * `<app data>/plugin-data/<id>/`; its state (enabled, token, settings, the files its installation copied elsewhere) in
 * `plugins.json` of the config folder, its password settings in the system's credential store. While at least one
 * plugin is enabled the
 * API listens on 127.0.0.1. An enabled `process` plugin is started here and started again when it stops; an `external`
 * one runs inside another application and finds the address and its token in the connection file written for it.
 */
pub mod broker;
mod credentials;
pub mod data;
pub mod detail;
pub mod events;
pub mod fields;
mod package;
mod quote_batch;
pub mod screener;

use opentrader_core::files;
use opentrader_core::plugins::hub::{Allowed, Hub, HubEvent};
use opentrader_core::plugins::manifest::{self, Capability, Manifest, Runtime, SettingKind};
use opentrader_core::plugins::API_VERSION;
use opentrader_core::sync::LockExt;
use package::CatalogEntry;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::io::AsyncBufReadExt;
use tokio::sync::oneshot;

const FILE: &str = "plugins.json";
pub const DEFAULT_PORT: u16 = 47_822;
/// The plugin catalog: the one published with the app's latest release (release.yml merges the signed plugin
/// packages of the release into it), next to the updater's `latest.json`. Its packages are signed with the same key
/// as the app's updates, so the release's address is set once, in tauri.conf.json.
fn catalog_url(app: &AppHandle) -> Result<String, String> {
    catalog_url_of(app.config().plugins.0.get("updater")).ok_or_else(|| "The app names no release to read the plugin catalog from".into())
}

fn catalog_url_of(updater: Option<&serde_json::Value>) -> Option<String> {
    let endpoint = updater?.get("endpoints")?.get(0)?.as_str()?;
    let (folder, _) = endpoint.rsplit_once('/')?;
    Some(format!("{folder}/catalog.json"))
}
const LOG_LINES: usize = 300;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    port: u16,
    plugins: BTreeMap<String, PluginConfig>,
    /// The broker plugin the window trades with (Trade > Connect broker).
    active_broker: Option<String>,
    /// Orders may be placed and changed (off by default; plugins/broker.rs).
    trading_enabled: bool,
    /// The default plugins installed at launch: each once, so one the user removed stays removed (REQ-DEFPLUG-001).
    default_installed: Vec<String>,
    /// The default plugins turned on once their login was found: after that, on and off are the user's
    /// (REQ-DEFPLUG-003).
    default_enabled: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            plugins: BTreeMap::new(),
            active_broker: None,
            trading_enabled: false,
            default_installed: Vec::new(),
            default_enabled: Vec::new(),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PluginConfig {
    enabled: bool,
    token: String,
    settings: BTreeMap<String, String>,
    /// The files the installation steps copied outside the plugin's folder (removed with the plugin).
    copied: Vec<String>,
    verified: bool,
    /// A broker plugin's tickers for chart symbols, set by the user ("NASDAQ:AAPL" → "AAPL.US").
    symbol_map: BTreeMap<String, String>,
    /// What the plugin provides that the user turned off (chart data or trading of a plugin that offers both).
    off: Vec<Capability>,
}

/// One installed plugin, as Settings shows it.
#[derive(Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub manifest: Manifest,
    /// Its package's signature checked against the app's release key.
    pub verified: bool,
    pub enabled: bool,
    pub connected: bool,
    /// A `process` plugin's program is running.
    pub running: bool,
    /// The version the plugin gave when it connected.
    pub connected_version: Option<String>,
    pub settings: BTreeMap<String, String>,
    pub copied: Vec<String>,
    pub symbol_map: BTreeMap<String, String>,
    /// The password settings that have a value in the credential store (the values never leave the app's backend).
    pub saved_secrets: Vec<String>,
    /// What the user turned off of what the manifest provides.
    pub off: Vec<Capability>,
    /// Runs on this computer.
    pub supported: bool,
    /// The exchanges whose symbols go to it now (another enabled plugin may take one its manifest names too).
    pub serving: Vec<String>,
}

#[derive(Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginsStatus {
    pub port: u16,
    pub listening: bool,
    /// Why the API isn't listening (port in use…).
    pub error: Option<String>,
    pub plugins: Vec<PluginInfo>,
}

/// A package chosen by hand, before it is installed.
#[derive(Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PackagePreview {
    pub path: String,
    pub manifest: Manifest,
    pub verified: bool,
    /// The installed version it replaces.
    pub replaces: Option<String>,
}

/// Something changed (installed, enabled, connected…): read `plugins_status` again.
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct PluginsChanged;

/// The user removed a plugin: what the windows keep of it goes too (its watchlists, #423).
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct PluginRemoved {
    pub plugin: String,
}

/// A plugin asks the user something, or shows a message until it sends `PluginPromptDone` (`plugin.prompt`).
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct PluginPrompt {
    pub plugin: String,
    /// The plugin's name, for the dialog.
    pub plugin_name: String,
    pub id: String,
    pub title: String,
    pub message: String,
    /// "text" or "password": the field of the answer; none for a message alone.
    pub input: Option<String>,
    /// A PNG picture, base64.
    pub image: Option<String>,
}

/// A plugin's short message that goes away by itself (`plugin.toast`).
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct PluginToast {
    pub plugin: String,
    /// The plugin's name, the toast's title.
    pub plugin_name: String,
    /// "info", "warn" or "error".
    pub level: String,
    pub message: String,
    /// Play the notification sound.
    pub sound: bool,
    /// Where it asks to show ("top-right"…), as sent: the window reads it.
    pub position: Option<String>,
}

/// The toast of a `plugin.toast`: none without a message. Unknown levels read as info; a long text is cut, a toast is
/// a short message.
fn plugin_toast(plugin: String, plugin_name: String, params: &serde_json::Value) -> Option<PluginToast> {
    const MAX_CHARS: usize = 300;
    let message = params.get("message").and_then(|v| v.as_str()).map(str::trim).filter(|m| !m.is_empty())?;
    let message = match message.char_indices().nth(MAX_CHARS) {
        Some((cut, _)) => format!("{}…", &message[..cut]),
        None => message.to_string(),
    };
    let level = match params.get("level").and_then(|v| v.as_str()) {
        Some(l @ ("warn" | "error")) => l,
        _ => "info",
    };
    let sound = params.get("sound").and_then(|v| v.as_bool()).unwrap_or(false);
    let position = params.get("position").and_then(|v| v.as_str()).map(str::to_string);
    Some(PluginToast { plugin, plugin_name, level: level.to_string(), message, sound, position })
}

/// The plugin closed its prompt (`plugin.promptDone`).
#[derive(Clone, Serialize, Deserialize, specta::Type, Event)]
pub struct PluginPromptDone {
    pub plugin: String,
    pub id: String,
}

pub struct Plugins {
    pub hub: Hub,
    pub data: data::PluginData,
    pub events: events::PluginEvents,
    pub detail: detail::PluginDetail,
    pub fields: fields::PluginFields,
    pub broker: broker::PluginBroker,
    config: Mutex<Config>,
    error: Mutex<Option<String>>,
    /// The port the API listens on now.
    listening_on: Mutex<Option<u16>>,
    processes: Mutex<HashMap<String, oneshot::Sender<()>>>,
    running: Mutex<std::collections::HashSet<String>>,
    /// The process id of each running plugin program, to stop it with the processes it started.
    pids: Mutex<HashMap<String, u32>>,
    logs: Mutex<HashMap<String, VecDeque<String>>>,
}

fn plugins_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("plugins")).map_err(|e| e.to_string())
}

/// The plugin's own files (`OPENTRADER_PLUGIN_DATA`), kept across updates and removed with the plugin.
fn data_dir(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    app.path().app_data_dir().map(|d| d.join("plugin-data").join(id)).map_err(|e| e.to_string())
}

fn secret(app: &AppHandle, id: &str, key: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(&app.config().identifier, &format!("plugin:{id}:{key}"))
}

fn read_secret(app: &AppHandle, id: &str, key: &str) -> Option<String> {
    match secret(app, id, key).and_then(|e| e.get_password()) {
        Ok(v) => Some(v),
        Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            log(app, id, format!("Could not read the setting {key} from the credential store: {e}"));
            None
        }
    }
}

fn forget_secret(app: &AppHandle, id: &str, key: &str) -> Result<(), String> {
    match secret(app, id, key).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("The credential store refused: {e}")),
    }
}

/// The manifest's password settings.
fn secret_keys(m: &Manifest) -> Vec<String> {
    m.settings.iter().filter(|f| f.kind == SettingKind::Password).map(|f| f.key.clone()).collect()
}

fn read_config(app: &AppHandle) -> Config {
    app.path().app_config_dir().map(|d| files::load_or_default(&d.join(FILE))).unwrap_or_default()
}

fn write_config(app: &AppHandle, config: &Config) -> Result<(), String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    files::save_json(&dir.join(FILE), config).map_err(|e| e.to_string())
}

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The installed plugins' manifests (a folder whose manifest no longer reads is skipped).
fn installed(app: &AppHandle) -> Vec<Manifest> {
    let Ok(dir) = plugins_dir(app) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut list: Vec<Manifest> = entries
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| std::fs::read(e.path().join(manifest::FILE)).ok())
        .filter_map(|bytes| Manifest::parse(&bytes).ok())
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

pub fn installed_manifest(app: &AppHandle, id: &str) -> Option<Manifest> {
    installed(app).into_iter().find(|m| m.id == id)
}

/// What the plugin provides and the user left on.
fn in_use(m: &Manifest, off: &[Capability]) -> Vec<Capability> {
    m.provides.iter().copied().filter(|c| !off.contains(c)).collect()
}

/// The plugin provides `c` and the user left it on.
pub fn uses(app: &AppHandle, m: &Manifest, c: Capability) -> bool {
    let off = app.state::<Plugins>().config.locked().plugins.get(&m.id).map(|p| p.off.clone()).unwrap_or_default();
    in_use(m, &off).contains(&c)
}

fn log(app: &AppHandle, id: &str, line: impl Into<String>) {
    let state = app.state::<Plugins>();
    let mut logs = state.logs.locked();
    let ring = logs.entry(id.to_string()).or_default();
    ring.push_back(format!("{} {}", chrono::Local::now().format("%H:%M:%S"), line.into()));
    while ring.len() > LOG_LINES {
        ring.pop_front();
    }
}

fn changed(app: &AppHandle) {
    let _ = PluginsChanged.emit(app);
    broker::changed(app);
}

fn status(app: &AppHandle) -> PluginsStatus {
    let state = app.state::<Plugins>();
    let config = state.config.locked().clone();
    let running = state.running.locked().clone();
    let plugins = installed(app)
        .into_iter()
        .map(|m| {
            let c = config.plugins.get(&m.id).cloned().unwrap_or_default();
            let hello = state.hub.connected(&m.id);
            let saved_secrets = secret_keys(&m).into_iter().filter(|k| read_secret(app, &m.id, k).is_some()).collect();
            PluginInfo {
                saved_secrets,
                off: c.off.clone(),
                verified: c.verified,
                enabled: c.enabled,
                connected: hello.is_some(),
                running: running.contains(&m.id),
                connected_version: hello.map(|h| h.version).filter(|v| !v.is_empty()),
                settings: c.settings,
                copied: c.copied,
                symbol_map: c.symbol_map,
                supported: m.supported_here(),
                serving: data::exchanges_of(app, &m.id),
                manifest: m,
            }
        })
        .collect();
    let error = state.error.locked().clone();
    PluginsStatus { port: config.port, listening: state.hub.listening(), error, plugins }
}

pub fn init(app: &AppHandle) {
    screener::init(app);
    app.manage(Plugins {
        hub: Hub::new(),
        data: Default::default(),
        events: Default::default(),
        detail: Default::default(),
        fields: Default::default(),
        broker: Default::default(),
        config: Mutex::new(read_config(app)),
        error: Mutex::new(None),
        listening_on: Mutex::new(None),
        processes: Mutex::new(HashMap::new()),
        pids: Mutex::new(HashMap::new()),
        running: Mutex::new(Default::default()),
        logs: Mutex::new(HashMap::new()),
    });
    let mut events = app.state::<Plugins>().hub.subscribe();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match events.recv().await {
                Ok(HubEvent::Connected { plugin, hello }) => {
                    log(&handle, &plugin, format!("Connected (version {}, API {})", hello.version, hello.api));
                    // The settings go first: a plugin may only know its symbols once it has them (#371: the
                    // OpenAlgo plugin dropped a watchlist subscription that came before its exchanges). The
                    // subscriptions follow from this same task, so they reach the plugin in this order.
                    configure(&handle, &plugin);
                    clock_to(&handle, &plugin);
                    data::connected(&handle, &plugin);
                    broker::connected(&handle, &plugin);
                    changed(&handle);
                }
                Ok(HubEvent::Disconnected { plugin }) => {
                    log(&handle, &plugin, "Disconnected");
                    changed(&handle);
                }
                Ok(HubEvent::Notification { plugin, method, params }) if method == "plugin.prompt" => {
                    let text = |k: &str| params.get(k).and_then(|v| v.as_str()).map(str::to_string);
                    let Some(id) = text("id") else { continue };
                    let plugin_name = installed_manifest(&handle, &plugin).map(|m| m.name).unwrap_or_else(|| plugin.clone());
                    let _ = PluginPrompt {
                        input: text("input").filter(|i| i == "text" || i == "password"),
                        title: text("title").unwrap_or_default(),
                        message: text("message").unwrap_or_default(),
                        image: text("image"),
                        plugin,
                        plugin_name,
                        id,
                    }
                    .emit(&handle);
                }
                Ok(HubEvent::Notification { plugin, method, params }) if method == "plugin.promptDone" => {
                    if let Some(id) = params.get("id").and_then(|v| v.as_str()) {
                        let _ = PluginPromptDone { plugin, id: id.to_string() }.emit(&handle);
                    }
                }
                Ok(HubEvent::Notification { plugin, method, params }) if method == "plugin.toast" => {
                    let plugin_name = installed_manifest(&handle, &plugin).map(|m| m.name).unwrap_or_else(|| plugin.clone());
                    match plugin_toast(plugin.clone(), plugin_name, &params) {
                        Some(t) => {
                            log(&handle, &plugin, format!("[toast {}] {}", t.level, t.message));
                            let _ = t.emit(&handle);
                        }
                        None => log(&handle, &plugin, "[error] plugin.toast: no message"),
                    }
                }
                Ok(HubEvent::Notification { method, params, .. }) if method == "data.serverTime" => {
                    // A plugin's server time (Plugin API 12): the clock takes it when the gateway gave none.
                    if let Some(ms) = params.get("time").and_then(|v| v.as_f64()) {
                        opentrader_core::clock::observe(ms, opentrader_core::clock::Source::Plugin);
                    }
                }
                Ok(HubEvent::Notification { plugin, method, params }) if method == "log" => {
                    let level = params.get("level").and_then(|v| v.as_str()).unwrap_or("info");
                    let message = params.get("message").and_then(|v| v.as_str()).unwrap_or_default();
                    log(&handle, &plugin, format!("[{level}] {message}"));
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    });
    data::init(app);
    broker::init(app);
    enable_defaults(app);
    apply(app);
    tauri::async_runtime::spawn(install_defaults(app.clone()));
}

/// The plugin's settings as it gets them: the manifest's defaults, the saved settings and passwords, and each empty
/// field naming an environment variable filled from OpenTrader's environment or the plugin's credentials file
/// (REQ-DEFPLUG-002).
fn settings_of(app: &AppHandle, m: &Manifest) -> BTreeMap<String, String> {
    let saved = app.state::<Plugins>().config.locked().plugins.get(&m.id).map(|c| c.settings.clone()).unwrap_or_default();
    let mut all: BTreeMap<String, String> = m.settings.iter().filter_map(|f| f.default.clone().map(|d| (f.key.clone(), d))).collect();
    all.extend(saved);
    for key in secret_keys(m) {
        all.insert(key.clone(), read_secret(app, &m.id, &key).unwrap_or_default());
    }
    let env = |name: &str| std::env::var(name).ok();
    let file = match app.path().home_dir() {
        Ok(home) if credentials::wants_file(m, &all, env) => credentials::read_env_file(&credentials::env_file(&home, &m.id)).unwrap_or_else(|e| {
            log(app, &m.id, e);
            BTreeMap::new()
        }),
        _ => BTreeMap::new(),
    };
    credentials::resolve(m, all, env, &file)
}

/// Send the plugin its settings and what it is used for (`plugin.configure`).
fn configure(app: &AppHandle, id: &str) {
    let state = app.state::<Plugins>();
    let Some(m) = installed_manifest(app, id) else { return };
    let off = state.config.locked().plugins.get(id).map(|c| c.off.clone()).unwrap_or_default();
    let all = settings_of(app, &m);
    let provides = in_use(&m, &off);
    let _ = state.hub.notify(id, "plugin.configure", serde_json::json!({ "settings": all, "provides": provides }));
}

/// The catalog's default plugins to install now: not installed, and not installed by default before (REQ-DEFPLUG-001).
fn defaults_to_install(entries: Vec<CatalogEntry>, installed: &[String], remembered: &[String]) -> Vec<CatalogEntry> {
    entries.into_iter().filter(|e| e.default && !installed.contains(&e.id) && !remembered.contains(&e.id)).collect()
}

/// Install the catalog's default plugins that are missing, as `plugin_install_catalog` does, then turn on those whose
/// login is found. A failure is logged and tried again at the next launch.
async fn install_defaults(app: AppHandle) {
    let entries = match catalog_url(&app) {
        Ok(url) => match download(&url).await.and_then(|b| package::parse_catalog(&b)) {
            Ok(e) => package::for_platform(e, std::env::consts::OS),
            Err(e) => return eprintln!("Default plugins: {e}"),
        },
        Err(e) => return eprintln!("Default plugins: {e}"),
    };
    let ids: Vec<String> = installed(&app).into_iter().map(|m| m.id).collect();
    let remembered = app.state::<Plugins>().config.locked().default_installed.clone();
    for entry in defaults_to_install(entries, &ids, &remembered) {
        let id = entry.id.clone();
        let got = async {
            let bytes = download(&entry.url).await?;
            if package::sha256(&bytes) != entry.sha256.to_lowercase() {
                return Err("the downloaded package is not the published one (checksum)".to_string());
            }
            if !verified(&app, &bytes, Some(&entry.signature)) {
                return Err("the downloaded package's signature does not check".to_string());
            }
            let a = app.clone();
            tauri::async_runtime::spawn_blocking(move || install(&a, &bytes, true)).await.map_err(|e| e.to_string())?
        }
        .await;
        match got {
            Ok(m) if m.id == id => {
                log(&app, &id, "Installed by default");
                let state = app.state::<Plugins>();
                let config = {
                    let mut c = state.config.locked();
                    c.default_installed.push(id.clone());
                    c.clone()
                };
                if let Err(e) = write_config(&app, &config) {
                    log(&app, &id, e);
                }
            }
            Ok(m) => log(&app, &id, format!("Not installed by default: the catalog's package is {}", m.id)),
            Err(e) => {
                log(&app, &id, format!("Not installed by default: {e}"));
                eprintln!("Default plugin {id}: {e}");
            }
        }
    }
    if enable_defaults(&app) {
        apply(&app);
    }
    changed(&app);
}

/// A default plugin is turned on now: not turned on by default before, off, and its login complete (REQ-DEFPLUG-003).
fn default_to_enable(m: &Manifest, enabled: bool, remembered: &[String], login_complete: bool) -> bool {
    m.default && m.supported_here() && !enabled && !remembered.contains(&m.id) && login_complete
}

/// The other enabled data plugins serving one of `id`'s exchanges (REQ-DEFPLUG-004).
fn overlapping(manifests: &[Manifest], config: &Config, id: &str) -> Vec<String> {
    let off = |id: &str| config.plugins.get(id).map(|p| p.off.clone()).unwrap_or_default();
    let feeds = |m: &Manifest| if in_use(m, &off(&m.id)).contains(&Capability::Datafeed) { m.data_exchanges() } else { Vec::new() };
    let Some(mine) = manifests.iter().find(|m| m.id == id).map(feeds) else { return Vec::new() };
    manifests
        .iter()
        .filter(|m| m.id != id && config.plugins.get(&m.id).is_some_and(|p| p.enabled))
        .filter(|m| feeds(m).iter().any(|e| mine.contains(e)))
        .map(|m| m.id.clone())
        .collect()
}

/// Turn `id` on, and off the enabled plugins serving one of its exchanges (their log says why).
fn enable(app: &AppHandle, id: &str) -> Result<(), String> {
    let manifests = installed(app);
    let name = manifests.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| id.to_string());
    let config = app.state::<Plugins>().config.locked().clone();
    let others = overlapping(&manifests, &config, id);
    for other in others {
        update_plugin(app, &other, |p| p.enabled = false)?;
        log(app, &other, format!("Disabled: {name} now serves its exchanges"));
    }
    update_plugin(app, id, |p| p.enabled = true)
}

/// Turn on the installed default plugins whose login is found, once each. Whether any was turned on.
fn enable_defaults(app: &AppHandle) -> bool {
    let mut any = false;
    for m in installed(app).into_iter().filter(|m| m.default) {
        let state = app.state::<Plugins>();
        let (enabled, remembered) = {
            let c = state.config.locked();
            (c.plugins.get(&m.id).is_some_and(|p| p.enabled), c.default_enabled.clone())
        };
        if remembered.contains(&m.id) {
            continue;
        }
        let remember = |app: &AppHandle| {
            let state = app.state::<Plugins>();
            let config = {
                let mut c = state.config.locked();
                c.default_enabled.push(m.id.clone());
                c.clone()
            };
            write_config(app, &config)
        };
        if enabled {
            // The user turned it on first: from now on it is theirs.
            let _ = remember(app);
            continue;
        }
        if !default_to_enable(&m, enabled, &remembered, credentials::complete(&m, &settings_of(app, &m))) {
            continue;
        }
        match enable(app, &m.id).and_then(|_| remember(app)) {
            Ok(()) => {
                log(app, &m.id, "Enabled: its login was found");
                any = true;
            }
            Err(e) => log(app, &m.id, format!("Could not enable: {e}")),
        }
    }
    any
}

/// The app's server clock for a plugin (`plugin.clock`, Plugin API 12): a plugin that stamps its quotes with the
/// computer's clock adds `offset` to stay with the server.
fn clock_to(app: &AppHandle, id: &str) {
    let state = app.state::<Plugins>();
    if state.hub.connected(id).is_none_or(|h| h.api < 12) {
        return;
    }
    let r = opentrader_core::clock::reading();
    let params = serde_json::json!({ "time": r.now.round(), "offset": r.offset.round(), "source": r.source });
    let _ = state.hub.notify(id, "plugin.clock", params);
}

/// Tell the connected plugins that the server clock moved.
pub fn tell_clock(app: &AppHandle) {
    let ids: Vec<String> = app.state::<Plugins>().config.locked().plugins.keys().cloned().collect();
    for id in ids {
        clock_to(app, &id);
    }
}

/// Make the running state follow the config: the plugins allowed in, the API listening or not, the connection files,
/// the plugin programs.
fn apply(app: &AppHandle) {
    let state = app.state::<Plugins>();
    let config = state.config.locked().clone();
    let manifests = installed(app);
    let enabled: Vec<&Manifest> = manifests
        .iter()
        .filter(|m| m.supported_here() && config.plugins.get(&m.id).is_some_and(|c| c.enabled && !c.token.is_empty()))
        .collect();
    // The exchanges of the enabled data plugins: their symbols go to them (`data::route`).
    let off = |id: &str| config.plugins.get(id).map(|p| p.off.clone()).unwrap_or_default();
    let feeds: Vec<&&Manifest> = enabled.iter().filter(|m| in_use(m, &off(&m.id)).contains(&Capability::Datafeed)).collect();
    data::set_exchanges(
        app,
        feeds.iter().flat_map(|m| m.data_exchanges().into_iter().map(|e| (e, m.id.clone()))).collect(),
        feeds.iter().filter(|m| m.whole_symbols()).map(|m| m.id.clone()).collect(),
        manifests.iter().filter(|m| m.provides.contains(&Capability::Datafeed)).flat_map(|m| m.data_exchanges()).collect(),
    );
    screener::set_markets(app, feeds.iter().filter(|m| !m.screener.is_empty()).map(|m| (m.id.clone(), m.name.clone(), m.screener.clone())).collect());
    state.hub.set_allowed(
        enabled
            .iter()
            .map(|m| Allowed { id: m.id.clone(), token: config.plugins[&m.id].token.clone(), provides: in_use(m, &off(&m.id)) })
            .collect(),
    );
    if enabled.is_empty() {
        state.hub.stop();
        *state.listening_on.locked() = None;
        *state.error.locked() = None;
    } else if *state.listening_on.locked() != Some(config.port) || !state.hub.listening() {
        match state.hub.listen(config.port) {
            Ok(port) => {
                *state.listening_on.locked() = Some(port);
                *state.error.locked() = None;
            }
            Err(e) => {
                *state.listening_on.locked() = None;
                *state.error.locked() = Some(e);
            }
        }
    }
    let listening = *state.listening_on.locked();
    for m in &manifests {
        let on = enabled.iter().any(|e| e.id == m.id) && listening.is_some();
        match &m.runtime {
            Runtime::External { connection_file: Some(t) } => {
                let Some(path) = manifest::expand(t) else { continue };
                match (on, listening) {
                    (true, Some(port)) => {
                        let body = serde_json::json!({
                            "plugin": m.id, "host": "127.0.0.1", "port": port,
                            "token": config.plugins[&m.id].token, "api": API_VERSION,
                        });
                        if let Err(e) = files::save_json(&path, &body) {
                            log(app, &m.id, format!("Could not write {}: {e}", path.display()));
                        }
                    }
                    _ => {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
            Runtime::External { connection_file: None } => {}
            Runtime::Process { entry, args } => {
                let has = state.processes.locked().contains_key(&m.id);
                if on && !has {
                    start_process(app, m, entry, args, listening.unwrap_or(config.port), &config.plugins[&m.id].token);
                } else if !on && has {
                    stop_process(app, &m.id);
                }
            }
        }
    }
    // Programs of plugins removed meanwhile.
    let gone: Vec<String> =
        state.processes.locked().keys().filter(|id| !manifests.iter().any(|m| &m.id == *id)).cloned().collect();
    for id in gone {
        stop_process(app, &id);
    }
    changed(app);
}

fn stop_process(app: &AppHandle, id: &str) {
    let state = app.state::<Plugins>();
    let tx = state.processes.locked().remove(id);
    if let Some(tx) = tx {
        let _ = tx.send(());
    }
}

/// Start the plugin's program and keep it running (started again after it stops, waiting longer each time) until
/// stopped.
fn start_process(app: &AppHandle, m: &Manifest, entry: &str, args: &[String], port: u16, token: &str) {
    let Ok(dir) = plugins_dir(app).map(|d| d.join(&m.id)) else { return };
    let Ok(data) = data_dir(app, &m.id) else { return };
    if let Err(e) = std::fs::create_dir_all(&data) {
        log(app, &m.id, format!("Could not create {}: {e}", data.display()));
    }
    let exe = dir.join(entry);
    let (tx, mut stop) = oneshot::channel::<()>();
    app.state::<Plugins>().processes.locked().insert(m.id.clone(), tx);
    let (app, id, args, token) = (app.clone(), m.id.clone(), args.to_vec(), token.to_string());
    tauri::async_runtime::spawn(async move {
        let mut wait = Duration::from_secs(2);
        loop {
            let mut cmd = tokio::process::Command::new(&exe);
            cmd.args(&args)
                .current_dir(&dir)
                .env("OPENTRADER_PLUGIN_ADDR", format!("127.0.0.1:{port}"))
                .env("OPENTRADER_PLUGIN_ID", &id)
                .env("OPENTRADER_PLUGIN_TOKEN", &token)
                .env("OPENTRADER_PLUGIN_DATA", &data)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            #[cfg(windows)]
            {
                // No console window.
                cmd.creation_flags(0x0800_0000);
            }
            // Its own process group, so that stopping it stops what it started too.
            #[cfg(unix)]
            cmd.process_group(0);
            let started = std::time::Instant::now();
            match cmd.spawn() {
                Ok(mut child) => {
                    log(&app, &id, format!("Started {}", exe.display()));
                    app.state::<Plugins>().running.locked().insert(id.clone());
                    if let Some(pid) = child.id() {
                        app.state::<Plugins>().pids.locked().insert(id.clone(), pid);
                    }
                    changed(&app);
                    for out in [child.stdout.take().map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Send + Unpin>), child.stderr.take().map(|e| Box::new(e) as _)]
                        .into_iter()
                        .flatten()
                    {
                        let (app, id) = (app.clone(), id.clone());
                        tauri::async_runtime::spawn(async move {
                            let mut lines = tokio::io::BufReader::new(out).lines();
                            while let Ok(Some(line)) = lines.next_line().await {
                                log(&app, &id, line);
                            }
                        });
                    }
                    let stopped = tokio::select! {
                        status = child.wait() => {
                            log(&app, &id, format!("Stopped ({})", status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string())));
                            false
                        }
                        _ = &mut stop => {
                            if let Some(pid) = child.id() {
                                kill_tree(pid);
                            }
                            let _ = child.kill().await;
                            log(&app, &id, "Stopped");
                            true
                        }
                    };
                    app.state::<Plugins>().running.locked().remove(&id);
                    app.state::<Plugins>().pids.locked().remove(&id);
                    changed(&app);
                    if stopped {
                        return;
                    }
                }
                Err(e) => log(&app, &id, format!("Could not start {}: {e}", exe.display())),
            }
            // A program that ran a while starts again soon; one that keeps failing, less and less often.
            if started.elapsed() > Duration::from_secs(60) {
                wait = Duration::from_secs(2);
            }
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = &mut stop => return,
            }
            wait = (wait * 2).min(Duration::from_secs(120));
        }
    });
}

/// Stop the plugin programs (the app is quitting): now, since the tasks that would stop them end with the app.
pub fn shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<Plugins>() {
        let ids: Vec<String> = state.processes.locked().keys().cloned().collect();
        for pid in state.pids.locked().drain().map(|(_, pid)| pid) {
            kill_tree(pid);
        }
        for id in ids {
            stop_process(app, &id);
        }
    }
}

/// End a plugin program and the processes it started: a launcher (a one-file Python build runs as two processes)
/// would otherwise leave its child running, holding the plugin's files.
fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Install a package (zip bytes): unpacked into the plugin's folder, kept enabled when it was, with a token.
fn install(app: &AppHandle, bytes: &[u8], verified: bool) -> Result<Manifest, String> {
    let m = package::read_manifest(bytes)?;
    if !m.supported_here() {
        return Err(format!("{} does not run on this computer", m.name));
    }
    let dir = plugins_dir(app)?.join(&m.id);
    // A running program holds its files: stop it while they are replaced.
    stop_process(app, &m.id);
    // The program takes a moment to exit and let go of its files: an update tried at once found them in use.
    let mut unpacked = package::unpack(bytes, &dir);
    for _ in 0..20 {
        if unpacked.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        unpacked = package::unpack(bytes, &dir);
    }
    unpacked?;
    let state = app.state::<Plugins>();
    // An update refreshes the files its installation copied elsewhere (same names, same folders).
    let copied = state.config.locked().plugins.get(&m.id).map(|p| p.copied.clone()).unwrap_or_default();
    for target in copied {
        let target = PathBuf::from(target);
        let name = target.file_name().map(|n| n.to_os_string());
        let step = m.install.iter().find(|s| Path::new(&s.copy).file_name().map(|n| n.to_os_string()) == name);
        if let Some(step) = step {
            if let Err(e) = std::fs::copy(dir.join(&step.copy), &target) {
                log(app, &m.id, format!("Could not update {}: {e}", target.display()));
            }
        }
    }
    let config = {
        let mut c = state.config.locked();
        let p = c.plugins.entry(m.id.clone()).or_default();
        if p.token.is_empty() {
            p.token = new_token()?;
        }
        p.verified = verified;
        c.clone()
    };
    write_config(app, &config)?;
    log(app, &m.id, format!("Installed version {}{}", m.version, if verified { "" } else { " (unverified)" }));
    apply(app);
    Ok(m)
}

fn verified(app: &AppHandle, bytes: &[u8], signature: Option<&str>) -> bool {
    signature.is_some_and(|s| crate::app_update::verify(app, bytes, s).is_ok())
}

static CLIENT: opentrader_core::net::SharedClient =
    opentrader_core::net::SharedClient::new(|b| b.connect_timeout(Duration::from_secs(20)).timeout(Duration::from_secs(300)));

async fn download(url: &str) -> Result<Vec<u8>, String> {
    let res = CLIENT.get().get(url).send().await.map_err(|e| format!("Download failed: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("Download failed: HTTP {}", res.status().as_u16()));
    }
    res.bytes().await.map(|b| b.to_vec()).map_err(|e| format!("Download failed: {e}"))
}

fn update_plugin(app: &AppHandle, id: &str, f: impl FnOnce(&mut PluginConfig)) -> Result<(), String> {
    let state = app.state::<Plugins>();
    let config = {
        let mut c = state.config.locked();
        f(c.plugins.entry(id.to_string()).or_default());
        c.clone()
    };
    write_config(app, &config)
}

#[tauri::command]
#[specta::specta]
pub fn plugins_status(app: AppHandle) -> PluginsStatus {
    status(&app)
}

/// The API's port (1024–65535); listens there now when a plugin is enabled. External plugins read the new port from
/// their connection file when they connect again.
#[tauri::command]
#[specta::specta]
pub fn plugins_set_port(app: AppHandle, port: u16) -> Result<PluginsStatus, String> {
    if port < 1024 {
        return Err("Use a port from 1024 to 65535".into());
    }
    let state = app.state::<Plugins>();
    let config = {
        let mut c = state.config.locked();
        c.port = port;
        c.clone()
    };
    write_config(&app, &config)?;
    // Programs started with the old address start again with the new one.
    let ids: Vec<String> = state.processes.locked().keys().cloned().collect();
    for id in &ids {
        stop_process(&app, id);
    }
    apply(&app);
    Ok(status(&app))
}

/// The catalog's plugins.
#[tauri::command]
#[specta::specta]
pub async fn plugin_catalog(app: AppHandle) -> Result<Vec<CatalogEntry>, String> {
    let bytes = download(&catalog_url(&app)?).await?;
    Ok(package::for_platform(package::parse_catalog(&bytes)?, std::env::consts::OS))
}

/// Install (or update) a plugin of the catalog: its package must match the catalog's checksum and signature.
#[tauri::command]
#[specta::specta]
pub async fn plugin_install_catalog(app: AppHandle, id: String) -> Result<PluginsStatus, String> {
    let entry = package::for_platform(package::parse_catalog(&download(&catalog_url(&app)?).await?)?, std::env::consts::OS)
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("{id} is not in the catalog"))?;
    let bytes = download(&entry.url).await?;
    if package::sha256(&bytes) != entry.sha256.to_lowercase() {
        return Err("The downloaded package is not the published one (checksum)".into());
    }
    if !verified(&app, &bytes, Some(&entry.signature)) {
        return Err("The downloaded package's signature does not check".into());
    }
    let m = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || install(&app, &bytes, true)
    })
    .await
    .map_err(|e| e.to_string())??;
    if m.id != id {
        return Err(format!("The catalog's package for {id} is {}", m.id));
    }
    Ok(status(&app))
}

/// Choose a package file; nothing is installed yet.
#[tauri::command]
#[specta::specta]
pub async fn plugin_pick_file(app: AppHandle) -> Result<Option<PackagePreview>, String> {
    use tauri_plugin_dialog::DialogExt as _;
    let dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        dialog.dialog().file().set_title("Plugin package").add_filter("Plugin package", &["zip"]).blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(picked) = picked else { return Ok(None) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let (bytes, signature) = package::read_file(&path)?;
    let manifest = package::read_manifest(&bytes)?;
    let replaces = installed_manifest(&app, &manifest.id).map(|m| m.version);
    Ok(Some(PackagePreview {
        path: path.to_string_lossy().into_owned(),
        verified: verified(&app, &bytes, signature.as_deref()),
        manifest,
        replaces,
    }))
}

/// Install the package file chosen with `plugin_pick_file` (the user accepted it).
#[tauri::command]
#[specta::specta]
pub async fn plugin_install_file(app: AppHandle, path: String) -> Result<PluginsStatus, String> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (bytes, signature) = package::read_file(Path::new(&path))?;
        let ok = verified(&handle, &bytes, signature.as_deref());
        install(&handle, &bytes, ok)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(status(&app))
}

#[tauri::command]
#[specta::specta]
pub fn plugin_set_enabled(app: AppHandle, id: String, enabled: bool) -> Result<PluginsStatus, String> {
    installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    if enabled {
        enable(&app, &id)?;
    } else {
        update_plugin(&app, &id, |p| p.enabled = false)?;
    }
    log(&app, &id, if enabled { "Enabled" } else { "Disabled" });
    apply(&app);
    Ok(status(&app))
}

/// The plugin's settings (its manifest's fields); a connected plugin gets them at once. A password setting goes to
/// the credential store; left empty, the saved one is kept.
#[tauri::command]
#[specta::specta]
pub fn plugin_set_settings(app: AppHandle, id: String, settings: BTreeMap<String, String>) -> Result<PluginsStatus, String> {
    let m = installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    let secrets = secret_keys(&m);
    let mut plain = BTreeMap::new();
    for (k, v) in settings.into_iter().filter(|(k, _)| m.settings.iter().any(|f| &f.key == k)) {
        if !secrets.contains(&k) {
            plain.insert(k, v);
        } else if !v.is_empty() {
            secret(&app, &id, &k)
                .and_then(|e| e.set_password(&v))
                .map_err(|e| format!("The credential store refused the password: {e}"))?;
        }
    }
    update_plugin(&app, &id, |p| p.settings = plain)?;
    configure(&app, &id);
    // Its symbols may be others now, or known at last (#423: a key entered after start): asked again.
    data::forget_symbols(&app, &id);
    if enable_defaults(&app) {
        apply(&app);
    }
    Ok(status(&app))
}

/// Turn chart data or trading of a plugin that provides both on or off. One stays on: disable the plugin instead.
#[tauri::command]
#[specta::specta]
pub fn plugin_set_capability(app: AppHandle, id: String, capability: Capability, on: bool) -> Result<PluginsStatus, String> {
    let m = installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    let state = app.state::<Plugins>();
    let mut off = state.config.locked().plugins.get(&id).map(|p| p.off.clone()).unwrap_or_default();
    off.retain(|c| *c != capability);
    if !on {
        off.push(capability);
    }
    if in_use(&m, &off).is_empty() {
        return Err("Keep chart data or trading on, or disable the plugin".into());
    }
    update_plugin(&app, &id, |p| p.off = off)?;
    log(&app, &id, format!("{capability:?} {}", if on { "on" } else { "off" }));
    apply(&app);
    // As on connection: the settings first, then what the app subscribes to (only to what is on).
    configure(&app, &id);
    if on {
        data::connected(&app, &id);
        broker::connected(&app, &id);
    }
    Ok(status(&app))
}

/// Forget a saved password setting.
#[tauri::command]
#[specta::specta]
pub fn plugin_forget_secret(app: AppHandle, id: String, key: String) -> Result<PluginsStatus, String> {
    forget_secret(&app, &id, &key)?;
    configure(&app, &id);
    data::forget_symbols(&app, &id);
    Ok(status(&app))
}

/// The user's answer to a plugin's prompt; None: they cancelled.
#[tauri::command]
#[specta::specta]
pub fn plugin_prompt_answer(app: AppHandle, plugin: String, id: String, value: Option<String>) {
    let _ = app.state::<Plugins>().hub.notify(&plugin, "plugin.promptAnswer", serde_json::json!({ "id": id, "value": value }));
}

/// A new token: the plugin is disconnected and must connect with the new one (its connection file is rewritten).
#[tauri::command]
#[specta::specta]
pub fn plugin_new_token(app: AppHandle, id: String) -> Result<PluginsStatus, String> {
    let token = new_token()?;
    update_plugin(&app, &id, |p| p.token = token)?;
    stop_process(&app, &id);
    apply(&app);
    Ok(status(&app))
}

/// Remove the plugin: its program stops, its folder, connection file and copied files are deleted.
#[tauri::command]
#[specta::specta]
pub async fn plugin_remove(app: AppHandle, id: String) -> Result<PluginsStatus, String> {
    let m = installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    stop_process(&app, &id);
    let state = app.state::<Plugins>();
    state.hub.disconnect(&id);
    let removed = state.config.locked().plugins.remove(&id);
    if let Runtime::External { connection_file: Some(t) } = &m.runtime {
        if let Some(p) = manifest::expand(t) {
            let _ = std::fs::remove_file(p);
        }
    }
    for f in removed.map(|p| p.copied).unwrap_or_default() {
        let _ = std::fs::remove_file(f);
    }
    for key in secret_keys(&m) {
        let _ = forget_secret(&app, &id, &key);
    }
    if let Ok(data) = data_dir(&app, &id) {
        let _ = std::fs::remove_dir_all(data);
    }
    let dir = plugins_dir(&app)?.join(&id);
    // The program may take a moment to let go of its files.
    let mut last = Ok(());
    for _ in 0..20 {
        last = std::fs::remove_dir_all(&dir);
        if last.is_ok() || !dir.exists() {
            last = Ok(());
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let config = state.config.locked().clone();
    write_config(&app, &config)?;
    state.logs.locked().remove(&id);
    apply(&app);
    let _ = PluginRemoved { plugin: id.clone() }.emit(&app);
    last.map_err(|e| format!("The plugin's folder could not be deleted: {e}"))?;
    Ok(status(&app))
}

/// The folders installation step `step` suggests (its template's matches).
#[tauri::command]
#[specta::specta]
pub fn plugin_folder_candidates(app: AppHandle, id: String, step: u32) -> Result<Vec<String>, String> {
    let m = installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    let s = m.install.get(step as usize).ok_or("no such installation step")?;
    Ok(s.to.suggest.as_deref().map(manifest::candidates).unwrap_or_default().into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn plugin_pick_folder(app: AppHandle, title: String) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt as _;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title(title).blocking_pick_folder())
        .await
        .map_err(|e| e.to_string())?;
    match picked {
        Some(p) => Ok(Some(p.into_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned())),
        None => Ok(None),
    }
}

/// Run installation step `step`: copy its file into each folder (which must end as the step expects).
#[tauri::command]
#[specta::specta]
pub fn plugin_copy_files(app: AppHandle, id: String, step: u32, folders: Vec<String>) -> Result<PluginsStatus, String> {
    let m = installed_manifest(&app, &id).ok_or_else(|| format!("{id} is not installed"))?;
    let s = m.install.get(step as usize).ok_or("no such installation step")?;
    let source = plugins_dir(&app)?.join(&id).join(&s.copy);
    let name = source.file_name().ok_or("bad file")?.to_owned();
    let mut copied = Vec::new();
    for folder in &folders {
        let folder = Path::new(folder);
        if let Some(expect) = &s.to.expect {
            if !manifest::folder_matches(folder, expect) {
                return Err(format!("{} is not a {expect} folder", folder.display()));
            }
        }
        let target = folder.join(&name);
        std::fs::copy(&source, &target).map_err(|e| format!("Could not copy to {}: {e}", folder.display()))?;
        log(&app, &id, format!("Copied {} to {}", s.copy, folder.display()));
        copied.push(target.to_string_lossy().into_owned());
    }
    update_plugin(&app, &id, |p| {
        for c in copied {
            if !p.copied.contains(&c) {
                p.copied.push(c);
            }
        }
    })?;
    changed(&app);
    Ok(status(&app))
}

#[tauri::command]
#[specta::specta]
pub fn plugin_logs(app: AppHandle, id: String) -> Vec<String> {
    app.state::<Plugins>().logs.locked().get(&id).map(|r| r.iter().cloned().collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_lies_next_to_the_updates() {
        let updater = serde_json::json!({ "endpoints": ["https://github.com/o/r/releases/latest/download/latest.json"] });
        assert_eq!(catalog_url_of(Some(&updater)).as_deref(), Some("https://github.com/o/r/releases/latest/download/catalog.json"));
        assert_eq!(catalog_url_of(None), None);
    }

    use serde_json::json;

    fn toast(params: serde_json::Value) -> Option<PluginToast> {
        plugin_toast("p".into(), "P".into(), &params)
    }

    #[test]
    fn toast_reads_level_message_and_sound() {
        let t = toast(json!({"level":"error","message":" Halted ","sound":true})).unwrap();
        assert_eq!((t.level.as_str(), t.message.as_str(), t.sound, t.plugin_name.as_str()), ("error", "Halted", true, "P"));
        let t = toast(json!({"level":"loud","message":"x"})).unwrap();
        assert_eq!((t.level.as_str(), t.sound, t.position), ("info", false, None));
        assert_eq!(toast(json!({"message":"x","position":"top-right"})).unwrap().position.as_deref(), Some("top-right"));
    }

    #[test]
    fn toast_needs_a_message_and_cuts_a_long_one() {
        assert!(toast(json!({"level":"info"})).is_none());
        assert!(toast(json!({"message":"   "})).is_none());
        let t = toast(json!({"message":"é".repeat(400)})).unwrap();
        assert_eq!(t.message.chars().count(), 301);
        assert!(t.message.ends_with('…'));
    }

    fn data_plugin(id: &str, exchanges: &[&str], default: bool) -> Manifest {
        Manifest::parse(
            json!({ "id": id, "name": id.to_uppercase(), "version": "1.0.0", "api": 2, "provides": ["datafeed"], "exchanges": exchanges,
                "runtime": { "type": "process", "entry": "x" }, "default": default })
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    }

    fn entry(id: &str, default: bool) -> CatalogEntry {
        serde_json::from_value(json!({ "id": id, "name": id, "version": "1", "provides": ["datafeed"], "api": 2, "url": "u", "sha256": "00",
            "signature": "s", "default": default }))
        .unwrap()
    }

    fn with_enabled(ids: &[&str]) -> Config {
        let mut c = Config::default();
        for id in ids {
            c.plugins.insert(id.to_string(), PluginConfig { enabled: true, ..Default::default() });
        }
        c
    }

    /// REQ-DEFPLUG-001.A1, A2, A4: a default entry is installed when missing and not installed by default before.
    #[test]
    fn a_default_plugin_is_installed_once() {
        let ids = |v: Vec<CatalogEntry>| v.into_iter().map(|e| e.id).collect::<Vec<_>>();
        let catalog = || vec![entry("dhan", true), entry("zerodha", false)];
        assert_eq!(ids(defaults_to_install(catalog(), &[], &[])), ["dhan"]);
        assert!(defaults_to_install(catalog(), &["dhan".into()], &[]).is_empty(), "already installed");
        assert!(defaults_to_install(catalog(), &[], &["dhan".into()]).is_empty(), "removed by the user after a default install");
    }

    /// REQ-DEFPLUG-003.A1, A2, A3: once, only with a complete login, never over the user's own choice.
    #[test]
    fn a_default_plugin_is_enabled_once_its_login_is_found() {
        let dhan = data_plugin("dhan", &["NSE", "BSE"], true);
        assert!(default_to_enable(&dhan, false, &[], true));
        assert!(!default_to_enable(&dhan, false, &[], false), "no complete login");
        assert!(!default_to_enable(&dhan, false, &["dhan".into()], true), "turned on by default before, then off by the user");
        assert!(!default_to_enable(&data_plugin("zerodha", &["NSE"], false), false, &[], true), "not a default");
    }

    /// REQ-DEFPLUG-004.A1, A2: only the plugins sharing an exchange give way.
    #[test]
    fn enabling_a_plugin_turns_off_the_one_on_its_exchanges() {
        let all = [data_plugin("dhan", &["NSE", "BSE", "NFO"], true), data_plugin("zerodha", &["NSE", "BSE"], false), data_plugin("ibkr", &["IBKR"], false)];
        assert_eq!(overlapping(&all, &with_enabled(&["zerodha", "ibkr"]), "dhan"), ["zerodha"]);
        assert_eq!(overlapping(&all, &with_enabled(&["dhan", "ibkr"]), "zerodha"), ["dhan"]);
        assert!(overlapping(&all, &with_enabled(&["ibkr"]), "dhan").is_empty());
        let mut charts_off = with_enabled(&["zerodha"]);
        charts_off.plugins.get_mut("zerodha").unwrap().off = vec![Capability::Datafeed];
        assert!(overlapping(&all, &charts_off, "dhan").is_empty(), "its chart data is off");
    }
}
