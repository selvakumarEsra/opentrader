---
id: DEFPLUG-DOC
title: Default plugins and credentials from the environment
owner: selvakumarEsra
priority: high
---

<!-- id: DEFPLUG-DOC -->
# Default plugins and credentials from the environment

A plugin the release marks as a default is installed and turned on without the user visiting Settings > Plugins:
OpenTrader installs it from the plugin catalog at launch and enables it once its login credentials are found, in its
settings, in OpenTrader's environment, or in a credentials file. The user stays in charge: a default plugin they
remove or turn off stays removed or off.

Which plugins are defaults is data, not code: the plugin's manifest says `"default": true`, and the catalog entry the
release builds from it carries the same flag. A settings field names the environment variable it falls back to
(`"env"`), and the manifest lists the settings that make up a login (`"credentials"`, one or more sets of keys; the
login is complete when every key of one set has a value). See plugins/PROTOCOL.md.

Non-goals: showing environment or file values in Settings (a field filled from them stays empty there, with its help
text naming the variable); bundling plugin programs inside the app; reading credentials from any other place.

<!-- id: REQ-DEFPLUG-001 -->
## A catalog plugin marked default MUST be installed at launch when it is not installed

At launch, after the installed plugins have started, OpenTrader reads the catalog and installs each entry for this
computer marked `default` that is not installed, through the same checks as a manual install from the catalog (the
package's checksum and the release key's signature). Each default plugin is installed this way at most once per
computer: once installed, it is remembered, so a user who removes it does not get it back at the next launch. A
failed attempt (offline, catalog unreachable, a package that fails its checks) is logged in the plugin's log, shows
no dialog, and is tried again at the next launch.

implementations:
  - src-tauri/src/plugins/mod.rs:install_defaults
  - src-tauri/src/plugins/mod.rs:defaults_to_install
  - src-tauri/src/plugins/package.rs:CatalogEntry
  - plugins/package.py:catalog_entry

verifies:
  - src-tauri/src/plugins/mod.rs:a_default_plugin_is_installed_once
  - src-tauri/src/plugins/package.rs:the_catalog_carries_the_default_flag

## Acceptance
<!-- id: REQ-DEFPLUG-001.A1 -->
- With a catalog listing `dhan` as default for macOS and no `dhan` installed or remembered, launch installs `dhan` (its package checked) and remembers it.
<!-- id: REQ-DEFPLUG-001.A2 -->
- After the user removes `dhan`, the next launch does not install it again.
<!-- id: REQ-DEFPLUG-001.A3 -->
- When the catalog cannot be read, nothing is installed or remembered, the launch is not held up, and the next launch tries again.
<!-- id: REQ-DEFPLUG-001.A4 -->
- A catalog entry without `default`, or one for another platform, is never installed at launch.

<!-- id: REQ-DEFPLUG-002 -->
## A plugin setting MUST fall back to its environment variable, then to the plugin's credentials file

A settings field with `"env": "NAME"` takes its value from, in order: the plugin's settings (for a password field, the
credential store); OpenTrader's environment variable `NAME`; the line `NAME=value` of the plugin's credentials file
`~/.opentrader/<plugin id>.env`. The plugin receives the found values in `plugin.configure`, as if typed in Settings.
The credentials file is read only while no one but its owner can read or write it (mode 600 on macOS and Linux); a file
others can read is ignored and the plugin's log says to run `chmod 600` on it. The file's lines are `NAME=value`, with
blank lines, `#` comments, an optional `export ` prefix and optional quotes around the value. Values found this way are
never written to the settings file, the log, or Settings.

implementations:
  - src-tauri/src/plugins/mod.rs:configure
  - src-tauri/src/plugins/credentials.rs:resolve
  - src-tauri/src/plugins/credentials.rs:read_env_file
  - src-tauri/crates/core/src/plugins/manifest.rs:SettingField

verifies:
  - src-tauri/src/plugins/credentials.rs:settings_then_environment_then_file
  - src-tauri/src/plugins/credentials.rs:a_file_others_can_read_is_ignored
  - src-tauri/src/plugins/credentials.rs:the_file_reads_like_a_shell_env

## Acceptance
<!-- id: REQ-DEFPLUG-002.A1 -->
- With PIN empty in Settings and `DHAN_PIN=123456` in OpenTrader's environment, the plugin is configured with `pin` = `123456`.
<!-- id: REQ-DEFPLUG-002.A2 -->
- With neither, and `~/.opentrader/dhan.env` (mode 600) holding `export DHAN_PIN="123456"`, the plugin is configured with `pin` = `123456`.
<!-- id: REQ-DEFPLUG-002.A3 -->
- A value saved in Settings wins over both the environment and the file.
<!-- id: REQ-DEFPLUG-002.A4 -->
- With the file at mode 644, its values are not used and the plugin's log names the file and `chmod 600`.

<!-- id: REQ-DEFPLUG-003 -->
## A default plugin MUST be enabled once its login credentials are found, unless the user turned it off

At launch and whenever its settings change, an installed default plugin that is not enabled is enabled when one of
its `credentials` sets is complete (every key with a value, found as REQ-DEFPLUG-002 says). This happens once: after
it, enabling and disabling are the user's (a default plugin the user disables stays disabled). Without complete
credentials it stays installed and disabled, and Settings > Plugins shows it with its setup text.

implementations:
  - src-tauri/src/plugins/mod.rs:enable_defaults
  - src-tauri/src/plugins/credentials.rs:complete

verifies:
  - src-tauri/src/plugins/mod.rs:a_default_plugin_is_enabled_once_its_login_is_found
  - src-tauri/src/plugins/credentials.rs:a_login_is_complete_when_one_set_is

## Acceptance
<!-- id: REQ-DEFPLUG-003.A1 -->
- `dhan` installed by default with `DHAN_CLIENT_ID`, `DHAN_PIN` and `DHAN_TOTP_SECRET` in its credentials file is enabled at launch and makes its day's token with no step by the user.
<!-- id: REQ-DEFPLUG-003.A2 -->
- `dhan` with only `DHAN_CLIENT_ID` found stays disabled; saving the PIN and TOTP secret in Settings enables it.
<!-- id: REQ-DEFPLUG-003.A3 -->
- After it was enabled this way and the user disabled it, a launch with complete credentials leaves it disabled.

<!-- id: REQ-DEFPLUG-004 -->
## Enabling a data plugin MUST turn off the other enabled data plugins serving any of its exchanges

Two data plugins serving the same exchange would fight over its symbols. When a data plugin is enabled, by the user
or by REQ-DEFPLUG-003, each other enabled plugin whose chart data serves one of the same exchanges is disabled, and
its log says which plugin took its place. Plugins with no exchange in common are left as they are.

implementations:
  - src-tauri/src/plugins/mod.rs:plugin_set_enabled
  - src-tauri/src/plugins/mod.rs:overlapping

verifies:
  - src-tauri/src/plugins/mod.rs:enabling_a_plugin_turns_off_the_one_on_its_exchanges

## Acceptance
<!-- id: REQ-DEFPLUG-004.A1 -->
- With `zerodha` enabled, enabling `dhan` disables `zerodha`; enabling `zerodha` again disables `dhan`.
<!-- id: REQ-DEFPLUG-004.A2 -->
- Enabling `dhan` leaves an enabled `ibkr` (no exchange in common) enabled.
