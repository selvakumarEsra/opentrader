/*
 * A plugin's settings filled from the environment (specs/default-plugins.md REQ-DEFPLUG-002, 003): a settings field
 * naming an environment variable (`"env"`) that the user left empty takes OpenTrader's environment variable, else the
 * line of the plugin's credentials file `~/.opentrader/<id>.env`. The file is read only while its owner alone can read
 * and write it. A plugin's login is complete when every setting of one of its manifest's `credentials` sets has a value.
 */
use opentrader_core::plugins::manifest::Manifest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The plugin's credentials file.
pub fn env_file(home: &Path, id: &str) -> PathBuf {
    home.join(".opentrader").join(format!("{id}.env"))
}

/// `NAME=value` lines: blank lines and `#` comments skipped, an `export ` prefix and quotes around the value dropped.
pub fn parse_env(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let line = line.strip_prefix("export ").map(str::trim_start).unwrap_or(line);
            let (name, value) = line.split_once('=')?;
            let value = value.trim();
            let unquoted = ['"', '\''].iter().find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q))).unwrap_or(value);
            Some((name.trim().to_string(), unquoted.to_string()))
        })
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// The credentials file's values: none when there is no file; an error (naming the file and the fix) when others may
/// read or write it.
pub fn read_env_file(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(format!("{} is not used: others can read it. Run chmod 600 {}", path.display(), path.display()));
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    std::fs::read_to_string(path).map(|t| parse_env(&t)).map_err(|e| format!("Could not read {}: {e}", path.display()))
}

/// The settings with each empty field that names an environment variable filled from `env`, else from `file`.
pub fn resolve(m: &Manifest, mut values: BTreeMap<String, String>, env: impl Fn(&str) -> Option<String>, file: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    for f in &m.settings {
        let Some(name) = &f.env else { continue };
        if values.get(&f.key).is_some_and(|v| !v.trim().is_empty()) {
            continue;
        }
        let found = env(name).filter(|v| !v.trim().is_empty()).or_else(|| file.get(name).filter(|v| !v.trim().is_empty()).cloned());
        if let Some(v) = found {
            values.insert(f.key.clone(), v.trim().to_string());
        }
    }
    values
}

/// Some field still empty would take a value from the credentials file (so the file is worth reading).
pub fn wants_file(m: &Manifest, values: &BTreeMap<String, String>, env: impl Fn(&str) -> Option<String>) -> bool {
    m.settings.iter().any(|f| {
        f.env.as_ref().is_some_and(|name| values.get(&f.key).is_none_or(|v| v.trim().is_empty()) && env(name).is_none_or(|v| v.trim().is_empty()))
    })
}

/// One of the manifest's credentials sets has a value for every setting.
pub fn complete(m: &Manifest, values: &BTreeMap<String, String>) -> bool {
    m.credentials.iter().any(|set| set.iter().all(|k| values.get(k).is_some_and(|v| !v.trim().is_empty())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest::parse(
            serde_json::json!({
                "id": "dhan", "name": "Dhan", "version": "0.1.3", "api": 2, "provides": ["datafeed"], "exchanges": ["NSE", "BSE"],
                "runtime": { "type": "process", "entry": "opentrader-dhan" },
                "settings": [
                    { "key": "clientId", "label": "Client ID", "type": "text", "default": "", "env": "DHAN_CLIENT_ID" },
                    { "key": "pin", "label": "PIN", "type": "secret", "env": "DHAN_PIN" },
                    { "key": "totpSecret", "label": "TOTP", "type": "secret", "env": "DHAN_TOTP_SECRET" },
                    { "key": "accessToken", "label": "Token", "type": "secret", "env": "DHAN_ACCESS_TOKEN" },
                    { "key": "alwaysRecord", "label": "Always record", "type": "text" }
                ],
                "credentials": [["clientId", "pin", "totpSecret"], ["clientId", "accessToken"]],
                "default": true
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    }

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// REQ-DEFPLUG-002.A1, A2, A3: Settings, then the environment, then the file.
    #[test]
    fn settings_then_environment_then_file() {
        let m = manifest();
        let env = |n: &str| (n == "DHAN_PIN").then(|| "111111".to_string());
        let file = map(&[("DHAN_PIN", "222222"), ("DHAN_CLIENT_ID", "1100"), ("DHAN_TOTP_SECRET", "GEZD"), ("OTHER", "x")]);
        let v = resolve(&m, map(&[("clientId", ""), ("totpSecret", "SAVED")]), env, &file);
        assert_eq!(v, map(&[("clientId", "1100"), ("pin", "111111"), ("totpSecret", "SAVED")]));
        let v = resolve(&m, BTreeMap::new(), |_| None, &file);
        assert_eq!(v["pin"], "222222");
        assert!(!v.contains_key("alwaysRecord") && !v.contains_key("accessToken"));
        assert!(wants_file(&m, &map(&[("pin", "1")]), env));
        assert!(!wants_file(&m, &map(&[("clientId", "1"), ("totpSecret", "t"), ("accessToken", "a")]), env));
    }

    /// REQ-DEFPLUG-002.A2, A4: an owner-only file is read; one others can read is not.
    #[cfg(unix)]
    #[test]
    fn a_file_others_can_read_is_ignored() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("ot-cred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = env_file(&dir, "dhan");
        assert!(read_env_file(&path).unwrap().is_empty(), "no file, no values");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "export DHAN_PIN=\"123456\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_env_file(&path).unwrap()["DHAN_PIN"], "123456");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let e = read_env_file(&path).unwrap_err();
        assert!(e.contains("chmod 600") && e.contains("dhan.env"), "{e}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_reads_like_a_shell_env() {
        let v = parse_env("# Dhan\n\nexport DHAN_CLIENT_ID=1100\nDHAN_PIN = '123456'\nDHAN_TOTP_SECRET=\"AB=CD\"\nnot a line\n=x\n");
        assert_eq!(v, map(&[("DHAN_CLIENT_ID", "1100"), ("DHAN_PIN", "123456"), ("DHAN_TOTP_SECRET", "AB=CD")]));
    }

    /// REQ-DEFPLUG-003: a login is complete when one set is.
    #[test]
    fn a_login_is_complete_when_one_set_is() {
        let m = manifest();
        assert!(!complete(&m, &map(&[("clientId", "1100")])));
        assert!(!complete(&m, &map(&[("clientId", "1100"), ("pin", "1"), ("totpSecret", " ")])));
        assert!(complete(&m, &map(&[("clientId", "1100"), ("pin", "1"), ("totpSecret", "GEZD")])));
        assert!(complete(&m, &map(&[("clientId", "1100"), ("accessToken", "t")])));
    }
}
