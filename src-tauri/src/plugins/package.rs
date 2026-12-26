/*
 * Plugin packages: a zip with `opentrader-plugin.json` at its root and the plugin's files. A package is *verified* when
 * its minisign signature checks against the app's release key: the catalog gives the signature with each package, a
 * file installed by hand may have it next to it (`<file>.sig`). An unverified package installs too, after the user
 * accepted the warning.
 */
use opentrader_core::plugins::manifest::{self, Manifest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The largest package accepted (a plugin is a small program; the largest file of a release stays far below).
const MAX_PACKAGE: u64 = 200 * 1024 * 1024;

/// One plugin of the catalog (`plugins/catalog.json` of the repository).
#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    pub provides: Vec<manifest::Capability>,
    pub api: u32,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    pub url: String,
    pub sha256: String,
    /// The package's minisign signature (base64, as `tauri signer sign` writes it).
    pub signature: String,
    /// Installed at launch when missing, and turned on once its login is found (specs/default-plugins.md).
    #[serde(default)]
    pub default: bool,
}

#[derive(Deserialize)]
struct Catalog {
    plugins: Vec<CatalogEntry>,
}

pub fn parse_catalog(bytes: &[u8]) -> Result<Vec<CatalogEntry>, String> {
    serde_json::from_slice::<Catalog>(bytes).map(|c| c.plugins).map_err(|e| format!("Plugin catalog: {e}"))
}

/// The catalog's packages that run on `platform` (`windows`, `macos`, `linux`): a plugin may have one entry per
/// system; one listing no platform runs on all.
pub fn for_platform(entries: Vec<CatalogEntry>, platform: &str) -> Vec<CatalogEntry> {
    entries.into_iter().filter(|e| e.platforms.is_empty() || e.platforms.iter().any(|p| p == platform)).collect()
}

/// The manifest of a package (zip bytes), checked.
pub fn read_manifest(zip_bytes: &[u8]) -> Result<Manifest, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).map_err(|e| format!("Not a plugin package: {e}"))?;
    let mut file = zip.by_name(manifest::FILE).map_err(|_| format!("Not a plugin package: no {} at its root", manifest::FILE))?;
    let mut bytes = Vec::new();
    file.by_ref().take(1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Manifest::parse(&bytes)
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The package file chosen by hand, and its signature when one lies next to it.
pub fn read_file(path: &Path) -> Result<(Vec<u8>, Option<String>), String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_PACKAGE {
        return Err("The file is too large for a plugin package".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut sig_path = path.as_os_str().to_owned();
    sig_path.push(".sig");
    let signature = std::fs::read_to_string(PathBuf::from(sig_path)).ok();
    Ok((bytes, signature))
}

/// Unpack the package into `dir` (replaced whole: an update leaves no file of the previous version). Unpacked next to
/// it first, so a broken package leaves the installed version as it was.
pub fn unpack(zip_bytes: &[u8], dir: &Path) -> Result<(), String> {
    let parent = dir.parent().ok_or("no plugins folder")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = dir.file_name().and_then(|n| n.to_str()).ok_or("bad plugin folder")?;
    let staging = parent.join(format!(".{name}.new"));
    let old = parent.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_dir_all(&old);
    // `extract` keeps every entry inside the folder (entries with `..` or absolute paths are refused).
    zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
        .and_then(|mut z| z.extract(&staging))
        .map_err(|e| format!("The package could not be unpacked: {e}"))?;
    if dir.exists() {
        std::fs::rename(dir, &old).map_err(|e| format!("The installed version is in use: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&staging, dir) {
        let _ = std::fs::rename(&old, dir);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// A package with `files` (name, bytes); the manifest is the first.
    pub fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut out);
            for (name, bytes) in files {
                z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(bytes).unwrap();
            }
            z.finish().unwrap();
        }
        out.into_inner()
    }

    pub fn manifest_json(id: &str, version: &str) -> String {
        serde_json::json!({
            "id": id, "name": "Test", "version": version, "api": 1, "provides": ["datafeed"], "exchange": "TST",
            "runtime": { "type": "external", "connectionFile": null }
        })
        .to_string()
    }

    #[test]
    fn reads_the_manifest_and_unpacks_over_the_previous_version() {
        let dir = std::env::temp_dir().join(format!("ot-plugin-test-{}", std::process::id())).join("tst");
        let v1 = package(&[(manifest::FILE, manifest_json("tst", "1.0.0").as_bytes()), ("old.txt", b"1")]);
        assert_eq!(read_manifest(&v1).unwrap().version, "1.0.0");
        unpack(&v1, &dir).unwrap();
        assert!(dir.join("old.txt").exists());
        let v2 = package(&[(manifest::FILE, manifest_json("tst", "2.0.0").as_bytes()), ("new.txt", b"2")]);
        unpack(&v2, &dir).unwrap();
        assert!(dir.join("new.txt").exists() && !dir.join("old.txt").exists());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn refuses_what_is_not_a_package() {
        assert!(read_manifest(b"not a zip").unwrap_err().contains("Not a plugin package"));
        let no_manifest = package(&[("readme.txt", b"x")]);
        assert!(read_manifest(&no_manifest).unwrap_err().contains("no opentrader-plugin.json"));
        let bad = package(&[(manifest::FILE, br#"{"id":"X"}"#)]);
        assert!(read_manifest(&bad).is_err());
    }

    #[test]
    fn the_catalog_keeps_this_systems_packages() {
        let entry = |id: &str, platforms: &[&str]| {
            serde_json::json!({ "id": id, "name": id, "version": "1.0.0", "publisher": "P", "description": "", "provides": ["datafeed"],
                "api": 2, "platforms": platforms, "url": format!("https://example.com/{id}-{}.zip", platforms.join("")), "sha256": "00", "signature": "s" })
        };
        let catalog = serde_json::json!({ "plugins": [
            entry("mt5", &["windows"]), entry("moomoo", &["windows"]), entry("moomoo", &["macos"]), entry("zerodha", &["macos"]), entry("any", &[]),
        ]});
        let all = parse_catalog(catalog.to_string().as_bytes()).unwrap();
        let mac = for_platform(all, "macos");
        let ids: Vec<&str> = mac.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["moomoo", "zerodha", "any"]);
        assert_eq!(mac[0].url, "https://example.com/moomoo-macos.zip");
    }

    /// REQ-DEFPLUG-001: the catalog says which plugins are defaults; an entry without the flag is not one.
    #[test]
    fn the_catalog_carries_the_default_flag() {
        let catalog = serde_json::json!({ "plugins": [
            { "id": "dhan", "name": "Dhan", "version": "0.1.3", "provides": ["datafeed"], "api": 2, "platforms": ["macos"],
              "url": "https://example.com/dhan.zip", "sha256": "00", "signature": "s", "default": true },
            { "id": "zerodha", "name": "Zerodha", "version": "0.1.4", "provides": ["datafeed"], "api": 2, "platforms": ["macos"],
              "url": "https://example.com/zerodha.zip", "sha256": "00", "signature": "s" },
        ]});
        let all = parse_catalog(catalog.to_string().as_bytes()).unwrap();
        assert_eq!(all.iter().map(|e| (e.id.as_str(), e.default)).collect::<Vec<_>>(), [("dhan", true), ("zerodha", false)]);
    }
}
