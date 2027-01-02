//! The single persisted configuration contract. Runtime models may consume the
//! legacy line representation internally; it is never an additional settings store.
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use toml::Value;
pub const SYSTEM: &str = "/etc/outpost/overrides.toml";
pub const MAX_BYTES: u64 = 1024 * 1024;
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Bool,
    Integer(i64, i64),
    Choice(&'static [&'static str]),
    Text,
    List,
    Timeout,
    Delay,
    Displays,
}
#[derive(Clone, Debug)]
pub struct Setting {
    pub key: String,
    pub legacy: String,
    pub kind: Kind,
    pub default: String,
    pub policy: bool,
}
fn setting(key: &str, legacy: &str, kind: Kind, default: &str, policy: bool) -> Setting {
    Setting {
        key: key.into(),
        legacy: legacy.into(),
        kind,
        default: default.into(),
        policy,
    }
}
fn registry_ref() -> &'static Vec<Setting> {
    static REGISTRY: std::sync::OnceLock<Vec<Setting>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(build_registry)
}
pub fn registry() -> Vec<Setting> {
    registry_ref().clone()
}
fn build_registry() -> Vec<Setting> {
    use Kind::*;
    let mut r = vec![
        setting(
            "overview.settings.displays",
            "display-layout",
            Displays,
            "[]",
            false,
        ),
        setting(
            "overview.settings.theme",
            "appearance",
            Choice(&["dark", "light"]),
            "dark",
            false,
        ),
        setting("overview.settings.accent", "accent", Text, "amber", false),
        setting(
            "overview.settings.background",
            "overview-background",
            Text,
            "aurora-fold",
            false,
        ),
        setting(
            "overview.settings.application_scale",
            "application-scale-percent",
            Integer(85, 115),
            "100",
            false,
        ),
        setting(
            "overview.settings.reduced_motion",
            "reduced-motion",
            Bool,
            "false",
            false,
        ),
        setting(
            "overview.settings.high_contrast",
            "high-contrast",
            Bool,
            "false",
            false,
        ),
        setting(
            "overview.settings.scroll_speed",
            "scroll-speed",
            Choice(&["slow", "standard", "fast"]),
            "standard",
            false,
        ),
        setting(
            "overview.settings.natural_scroll",
            "natural-scroll",
            Bool,
            "true",
            false,
        ),
        setting(
            "overview.settings.notification_location",
            "notification-location",
            Choice(&["top-left", "top-right", "bottom-left", "bottom-right"]),
            "top-right",
            false,
        ),
        setting(
            "overview.settings.notification_duration",
            "notification-duration",
            Choice(&["short", "standard", "long"]),
            "standard",
            false,
        ),
        setting(
            "overview.settings.clock_format",
            "clock-format",
            Choice(&["12-hour", "24-hour"]),
            "24-hour",
            false,
        ),
        setting(
            "overview.settings.favorite_applications",
            "favorite-applications",
            List,
            "browser,terminal,text-editor",
            false,
        ),
        setting(
            "overview.settings.screensaver",
            "screensaver",
            Text,
            "orbit-garden",
            false,
        ),
        setting(
            "overview.settings.screensaver_layout",
            "screensaver-layout",
            Choice(&["span", "separate"]),
            "span",
            false,
        ),
        setting(
            "overview.settings.screensaver_random",
            "screensaver-random",
            Bool,
            "false",
            false,
        ),
        setting(
            "overview.settings.screensaver_pool",
            "screensaver-pool",
            List,
            "orbit-garden",
            false,
        ),
        setting(
            "overview.settings.screensaver_idle_seconds",
            "screensaver-idle-seconds",
            Integer(0, 86400),
            "300",
            false,
        ),
        setting(
            "overview.settings.screensaver_lock_delay_seconds",
            "screensaver-lock-delay-seconds",
            Delay,
            "30",
            false,
        ),
        setting(
            "overview.settings.sleep_mode",
            "sleep-mode",
            Choice(&["deep", "s2idle", "system"]),
            "deep",
            false,
        ),
        setting(
            "overview.settings.display_sleep_seconds",
            "display-sleep-seconds",
            Timeout,
            "1800",
            false,
        ),
        setting(
            "overview.settings.sleep_ac_seconds",
            "sleep-ac-seconds",
            Timeout,
            "never",
            false,
        ),
        setting(
            "overview.settings.sleep_battery_seconds",
            "sleep-battery-seconds",
            Timeout,
            "600",
            false,
        ),
        setting(
            "overview.settings.hot_corner_dwell_seconds",
            "hot-corner-dwell-seconds",
            Integer(0, 30),
            "2",
            false,
        ),
        setting(
            "overview.new_workspace.allow_root",
            "allow-root",
            Bool,
            "true",
            true,
        ),
        setting(
            "overview.new_workspace.allow_network",
            "allow-network",
            Bool,
            "true",
            true,
        ),
        setting(
            "overview.new_workspace.allow_read_write_shares",
            "allow-read-write-shares",
            Bool,
            "true",
            true,
        ),
        setting(
            "overview.new_workspace.allowed_profiles",
            "allowed-profiles",
            List,
            "host-access,ephemeral,sandboxed",
            true,
        ),
        setting(
            "overview.new_workspace.allowed_capabilities",
            "allowed-capabilities",
            List,
            "",
            true,
        ),
        setting(
            "policy.require_selinux_enforcing",
            "require-selinux-enforcing",
            Bool,
            "false",
            true,
        ),
        setting(
            "policy.required_selinux_policy",
            "required-selinux-policy",
            Text,
            "inherit",
            true,
        ),
        setting(
            "policy.allowed_screensavers",
            "allowed-screensavers",
            List,
            "",
            true,
        ),
        setting(
            "policy.require_screen_lock",
            "require-screen-lock",
            Bool,
            "false",
            true,
        ),
        setting(
            "policy.maximum_screensaver_idle_seconds",
            "maximum-screensaver-idle-seconds",
            Delay,
            "never",
            true,
        ),
        setting(
            "policy.maximum_screensaver_lock_delay_seconds",
            "maximum-screensaver-lock-delay-seconds",
            Delay,
            "never",
            true,
        ),
    ];
    for (id, _) in crate::idle::CORNERS {
        r.push(setting(
            &format!("overview.settings.hot_corners.{}", id.replace('-', "_")),
            &format!("hot-corner.{id}"),
            Choice(&[
                "none",
                "lock",
                "screensaver",
                "inhibit-saver-lock",
                "inhibit-sleep",
                "inhibit-all",
                "overview",
                "settings",
            ]),
            "none",
            false,
        ));
    }
    for action in crate::shortcuts::Action::ALL {
        r.push(setting(
            &format!(
                "overview.settings.shortcuts.{}",
                action.id().replace('-', "_")
            ),
            &format!("shortcut.{}", action.id()),
            Text,
            &action
                .default_binding()
                .map(|b| b.encode())
                .unwrap_or_else(|| "none".into()),
            false,
        ));
    }
    // Policy defaults come from the existing authoritative Workspace policy.
    let policy = crate::MachinePolicy::default().canonical();
    for item in &mut r {
        if item.policy
            && let Some(value) = policy
                .lines()
                .find_map(|l| l.strip_prefix(&format!("{}=", item.legacy)))
        {
            item.default = if value == "any" { "never" } else { value }.into();
        }
    }
    r
}
pub fn describe(key: &str) -> Option<Setting> {
    if let Some(s) = registry_ref().iter().find(|s| s.key == key).cloned() {
        return Some(s);
    }
    let tail = key.strip_prefix("workspaces.")?;
    let (id, name) = tail.split_once('.')?;
    let n = id.parse::<usize>().ok()?;
    if !(1..=64).contains(&n) || n.to_string() != id {
        return None;
    }
    use Kind::*;
    let (legacy, kind, default) = match name {
        "theme" => ("appearance", Choice(&["dark", "light"]), "dark"),
        "background" => ("background", Text, "default"),
        "rail_edge" => (
            "rail-edge",
            Choice(&["left", "right", "top", "bottom"]),
            "bottom",
        ),
        "rail_size" => ("rail-size", Integer(44, 68), "56"),
        "rail_items" => ("rail-items", Choice(&["icons", "labels"]), "icons"),
        "layout" => ("layout", Choice(&["floating", "tiled"]), "floating"),
        "focus" => ("focus", Choice(&["click", "pointer"]), "pointer"),
        "placement" => ("placement", Choice(&["efficient", "stacked"]), "efficient"),
        _ => return None,
    };
    Some(setting(
        key,
        &format!("workspace.{id}.{legacy}"),
        kind,
        default,
        false,
    ))
}
fn invalid(s: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.into())
}
impl Setting {
    /// Human-readable accepted input, derived from the same typed registry.
    pub fn accepted_values(&self) -> String {
        match self.legacy.as_str() {
            "accent" => return "amber, teal, sky, violet, rose, lime".into(),
            "application-scale-percent" => return "85, 100, 115 (percent)".into(),
            "screensaver-idle-seconds" => return "60, 300, 600, 900, 1800, 3600 (seconds)".into(),
            "screensaver-lock-delay-seconds" => return "0, 5, 30, 300 (seconds), never".into(),
            "screensaver" | "screensaver-pool" | "allowed-screensavers" => {
                let ids = crate::ScreensaverKind::ALL.map(|v| v.label()).join(", ");
                return if matches!(self.kind, Kind::List) {
                    format!("comma-separated IDs: {ids}")
                } else {
                    ids
                };
            }
            "allowed-profiles" => {
                return crate::WorkspaceProfile::ALL.map(|v| v.label()).join(", ")
                    + " (comma-separated)";
            }
            "allowed-capabilities" => {
                return crate::WorkspaceCapability::ALL
                    .map(|v| v.label())
                    .join(", ")
                    + " (comma-separated), none";
            }
            "overview-background" => {
                return "bundled background ID, default, or imported:FILE".into();
            }
            "favorite-applications" => {
                return "comma-separated application IDs; empty string clears the list".into();
            }
            _ => {}
        }
        if self.legacy.ends_with(".rail-size") {
            return "44, 56, 68 (pixels)".into();
        }
        if self.legacy.ends_with(".background") {
            return "bundled background ID, default, or imported:FILE".into();
        }
        if self.legacy.starts_with("shortcut.") {
            return "hexadecimal XKB-symbol:modifier-mask (for example 6d:8), or none".into();
        }
        match self.kind {
            Kind::Bool => "true, false".into(),
            Kind::Choice(values) => values.join(", "),
            Kind::Integer(min, max) => format!("integer from {min} to {max}"),
            Kind::Timeout => "60–14400 (seconds), never".into(),
            Kind::Delay => "0–86400 (seconds), never".into(),
            Kind::Text => "text (up to 4096 characters; no control characters)".into(),
            Kind::List => "comma-separated IDs".into(),
            Kind::Displays => "TOML array of display tables (name, width, height, refresh, rotation, scale, x, y); [] for automatic layout".into(),
        }
    }
    pub fn parse_value(&self, s: &str) -> io::Result<Value> {
        let s = if self.policy && matches!(self.kind, Kind::Delay) && s == "any" {
            "never"
        } else {
            s
        };
        use Kind::*;
        let v = match self.kind {
            Displays => format!("value={s}")
                .parse::<toml::Table>()
                .map_err(|e| invalid(e.to_string()))?
                .remove("value")
                .ok_or_else(|| invalid("expected display array"))?,
            Bool => Value::Boolean(match s {
                "true" | "enabled" => true,
                "false" | "disabled" => false,
                _ => return Err(invalid("expected true or false")),
            }),
            Integer(_, _) => Value::Integer(s.parse().map_err(|_| invalid("expected integer"))?),
            Timeout | Delay if s != "never" => Value::Integer(
                s.parse()
                    .map_err(|_| invalid("expected seconds or never"))?,
            ),
            List => Value::Array(if s.is_empty() {
                vec![]
            } else {
                s.split(',').map(|x| Value::String(x.into())).collect()
            }),
            _ => Value::String(s.into()),
        };
        self.validate(&v)?;
        Ok(v)
    }
    pub fn validate(&self, v: &Value) -> io::Result<()> {
        use Kind::*;
        let valid=match (self.kind,v) {
   (Displays,_)=>display_screens(v).is_ok(),
   (Bool,Value::Boolean(_))=>true,
   (Integer(a,b),Value::Integer(n))=>*n>=a&&*n<=b,
   (Choice(values),Value::String(s))=>values.contains(&s.as_str()),
   (Text,Value::String(s))=>s.len()<=4096 && !s.chars().any(char::is_control),
   (List,Value::Array(a))=>a.len()<=256&&a.iter().all(|v|matches!(v,Value::String(s) if s.len()<=256 && !s.chars().any(|c|c.is_control()||c==','))),
   (Timeout,Value::Integer(n))=>(60..=14400).contains(n),
   (Delay,Value::Integer(n))=>(0..=86400).contains(n),
   (Timeout|Delay,Value::String(s))=>s=="never",
   _=>false,
  };
        if !valid {
            return Err(invalid(format!("invalid value for {}", self.key)));
        }
        if self.legacy == "screensaver-idle-seconds"
            && ![60, 300, 600, 900, 1800, 3600].contains(&v.as_integer().unwrap_or(-1))
        {
            return Err(invalid("unsupported screensaver idle interval"));
        }
        if self.legacy == "screensaver-lock-delay-seconds"
            && v.as_str() != Some("never")
            && ![0, 5, 30, 300].contains(&v.as_integer().unwrap_or(-1))
        {
            return Err(invalid("unsupported screensaver lock delay"));
        }
        if self.legacy.ends_with(".rail-size")
            && ![44, 56, 68].contains(&v.as_integer().unwrap_or(-1))
        {
            return Err(invalid("rail size must be 44, 56 or 68"));
        }
        if self.legacy == "application-scale-percent"
            && ![85, 100, 115].contains(&v.as_integer().unwrap_or(0))
        {
            return Err(invalid("application scale must be 85, 100 or 115"));
        }
        if self.legacy == "screensaver" && crate::ScreensaverKind::parse(&legacy_value(v)).is_none()
        {
            return Err(invalid("unknown screensaver"));
        }
        if self.legacy == "screensaver-pool" {
            for id in legacy_value(v).split(',') {
                if crate::ScreensaverKind::parse(id).is_none() {
                    return Err(invalid("unknown screensaver"));
                }
            }
        }
        if let Some(action) = self.legacy.strip_prefix("shortcut.") {
            let action = crate::shortcuts::Action::parse(action)
                .ok_or_else(|| invalid("unknown shortcut"))?;
            let text = legacy_value(v);
            let binding = if text == "none" {
                None
            } else {
                Some(
                    crate::shortcuts::Binding::parse(&text)
                        .ok_or_else(|| invalid("invalid shortcut"))?,
                )
            };
            let _ = action;
            if let Some(binding) = binding {
                binding.validate().map_err(invalid)?;
            }
        }
        Ok(())
    }
}
pub fn legacy_value(v: &Value) -> String {
    match v {
        Value::Boolean(b) => if *b { "enabled" } else { "disabled" }.into(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(legacy_value).collect::<Vec<_>>().join(","),
        _ => v.to_string(),
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub values: BTreeMap<String, Value>,
    pub state: Vec<String>,
}
impl Document {
    pub fn parse(text: &str, system: bool) -> io::Result<Self> {
        if text.len() as u64 > MAX_BYTES {
            return Err(invalid("configuration too large"));
        }
        let mut table: toml::Table = text
            .parse()
            .map_err(|e| invalid(format!("invalid TOML: {e}")))?;
        if table.remove("schema_version") != Some(Value::Integer(1)) {
            return Err(invalid("schema_version must be 1"));
        }
        let mut doc = Self::default();
        if let Some(state) = table.remove("state") {
            if system {
                return Err(invalid("runtime state is not machine policy"));
            }
            let t = state.as_table().ok_or_else(|| invalid("invalid state"))?;
            if t.len() != 1 {
                return Err(invalid("unknown state field"));
            }
            for value in t
                .get("legacy")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("invalid state lines"))?
            {
                let s = value
                    .as_str()
                    .ok_or_else(|| invalid("invalid state line"))?;
                if s.contains(['\r', '\n']) || s.len() > 16384 {
                    return Err(invalid("invalid state line"));
                }
                if let Some(count) = s.strip_prefix("workspace-count=")
                    && !count.parse::<usize>().is_ok_and(|n| (1..=64).contains(&n))
                {
                    return Err(invalid("invalid Workspace count"));
                }
                if let Some(id) = s
                    .strip_prefix("workspace.")
                    .and_then(|s| s.split_once('.'))
                    .map(|(id, _)| id)
                    && !id.parse::<usize>().is_ok_and(|n| (1..=64).contains(&n))
                {
                    return Err(invalid("invalid Workspace state identifier"));
                }
                doc.state.push(s.into());
            }
        }
        fn walk(prefix: &str, t: &toml::Table, doc: &mut Document) -> io::Result<()> {
            for (key, value) in t {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                if let Value::Table(t) = value {
                    if !all_specs()
                        .iter()
                        .any(|s| s.key.starts_with(&format!("{path}.")))
                    {
                        return Err(invalid(format!("unknown configuration table: {path}")));
                    }
                    walk(&path, t, doc)?;
                } else {
                    let spec = describe(&path)
                        .ok_or_else(|| invalid(format!("unknown configuration key: {path}")))?;
                    spec.validate(value)?;
                    doc.values.insert(path, value.clone());
                }
            }
            Ok(())
        }
        walk("", &table, &mut doc)?;
        if !system
            && doc
                .values
                .keys()
                .any(|key| describe(key).is_some_and(|s| s.policy))
        {
            return Err(invalid(
                "authority policy belongs in /etc/outpost/overrides.toml",
            ));
        }

        doc.validate_combination()?;
        Ok(doc)
    }

    /// Validate cross-setting constraints after applying system overrides too.
    pub fn validate_combination(&self) -> io::Result<()> {
        let doc = self;
        if doc
            .values
            .keys()
            .any(|k| k.starts_with("overview.settings.shortcuts."))
        {
            use crate::shortcuts::{Action, Binding, Shortcuts};
            let mut shortcuts = Shortcuts::default();
            for action in Action::ALL {
                shortcuts.set(action, None).map_err(invalid)?;
            }
            for action in Action::ALL {
                let key = format!(
                    "overview.settings.shortcuts.{}",
                    action.id().replace('-', "_")
                );
                let binding = match doc.values.get(&key).and_then(Value::as_str) {
                    Some("none") => None,
                    Some(s) => Binding::parse(s),
                    None => action.default_binding(),
                };
                shortcuts.set(action, binding).map_err(invalid)?;
            }
        }
        // Validate policy enums using the policy's own parser.
        doc.apply_policy(crate::MachinePolicy::default())?;
        Ok(())
    }
    pub fn encode(&self) -> io::Result<String> {
        fn put(t: &mut toml::Table, path: &str, v: Value) {
            if let Some((head, tail)) = path.split_once('.') {
                let child = t
                    .entry(head)
                    .or_insert_with(|| Value::Table(toml::Table::new()));
                put(child.as_table_mut().expect("schema table"), tail, v);
            } else {
                t.insert(path.into(), v);
            }
        }
        let mut t = toml::Table::new();
        t.insert("schema_version".into(), Value::Integer(1));
        for (k, v) in &self.values {
            put(&mut t, k, v.clone());
        }
        if !self.state.is_empty() {
            put(
                &mut t,
                "state.legacy",
                Value::Array(self.state.iter().cloned().map(Value::String).collect()),
            );
        }
        toml::to_string_pretty(&t).map_err(|e| invalid(e.to_string()))
    }
    pub fn from_legacy(text: &str) -> Self {
        let mut doc = Self::default();
        let specs = all_specs();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            if let Some(spec) = specs.iter().find(|s| !s.policy && s.legacy == k)
                && let Ok(value) = spec.parse_value(v)
            {
                doc.values.insert(spec.key.clone(), value);
                continue;
            }
            doc.state.push(line.into());
        }
        doc
    }
    pub fn legacy(&self) -> String {
        let count = self
            .state
            .iter()
            .find_map(|s| {
                s.strip_prefix("workspace-count=")
                    .and_then(|s| s.parse::<usize>().ok())
            })
            .unwrap_or(1);
        let mut lines = self.state.clone();
        // Known values always replace obsolete legacy copies, including malformed values.
        lines.retain(|l| {
            !self
                .values
                .keys()
                .filter_map(|k| describe(k))
                .any(|s| l.starts_with(&format!("{}=", s.legacy)))
        });
        for (k, v) in &self.values {
            if k.strip_prefix("workspaces.")
                .and_then(|s| s.split_once('.'))
                .and_then(|(id, _)| id.parse::<usize>().ok())
                .is_some_and(|id| id > count)
            {
                continue;
            }
            if let Some(s) = describe(k).filter(|s| !s.policy && !matches!(s.kind, Kind::Displays))
            {
                lines.push(format!("{}={}", s.legacy, legacy_value(v)));
            }
        }
        lines.join("\n") + "\n"
    }
    pub fn effective(&self, system: &Self) -> Self {
        let mut d = self.clone();
        d.values.extend(system.values.clone());
        d
    }
    pub fn apply_policy(&self, policy: crate::MachinePolicy) -> io::Result<crate::MachinePolicy> {
        let mut lines: BTreeMap<String, String> = policy
            .canonical()
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, v)| (k.into(), v.into())))
            .collect();
        for (key, v) in &self.values {
            if let Some(spec) = describe(key).filter(|s| s.policy) {
                let text = match v {
                    Value::Boolean(b) => if *b { "yes" } else { "no" }.into(),
                    _ if matches!(spec.kind, Kind::Delay) && v.as_str() == Some("never") => {
                        "any".into()
                    }
                    _ => legacy_value(v),
                };
                lines.insert(spec.legacy, text);
            }
        }
        crate::MachinePolicy::parse(
            &lines
                .into_iter()
                .map(|(k, v)| format!("{k}={v}\n"))
                .collect::<String>(),
        )
        .map_err(io::Error::other)
    }
}
pub fn user_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("outpost/config.toml")
}
pub fn read(path: &Path, system: bool) -> io::Result<Document> {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32);
    let file = match opts.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Document::default()),
        Err(e) => return Err(e),
    };
    let m = file.metadata()?;
    if system {
        let parent = path
            .parent()
            .ok_or_else(|| invalid("missing system directory"))?;
        let m = fs::symlink_metadata(parent)?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err(invalid("unsafe system directory"));
        }
    }
    if !m.is_file()
        || m.nlink() != 1
        || m.len() > MAX_BYTES
        || (system && (m.uid() != 0 || m.mode() & 0o022 != 0))
    {
        return Err(invalid("unsafe configuration file"));
    }
    let mut s = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut s)?;
    Document::parse(&s, system)
}
pub fn system() -> io::Result<Document> {
    read(Path::new(SYSTEM), true)
}
/// One advisory lock serializes read/modify/rename for CLI and desktop writers.
pub fn edit(
    path: &Path,
    system: bool,
    change: impl FnOnce(&mut Document) -> io::Result<()>,
) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| invalid("missing parent"))?;
    fs::create_dir_all(parent)?;
    if system {
        let m = fs::metadata(parent)?;
        if m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err(invalid("unsafe system directory"));
        }
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path.with_extension("lock"))?;
    let m = lock.metadata()?;
    if !m.is_file() || m.nlink() != 1 || m.uid() != rustix::process::geteuid().as_raw() {
        return Err(invalid("unsafe configuration lock"));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => break,
            Err(rustix::io::Errno::WOULDBLOCK) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            Err(e) => return Err(e.into()),
        }
    }
    let mut doc = read(path, system)?;
    change(&mut doc)?;
    let text = doc.encode()?;
    Document::parse(&text, system)?;
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(if system { 0o644 } else { 0o600 })
        .open(&tmp)?;
    let result = (|| {
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        File::open(parent)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
pub fn migrate_user(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let legacy = path.with_file_name("preferences.conf");
    let text = match bounded_text(&legacy) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    edit(path, false, |d| {
        if d.values.is_empty() && d.state.is_empty() {
            *d = Document::from_legacy(&text);
        }
        Ok(())
    })
}
pub fn effective_legacy(path: &Path) -> io::Result<String> {
    migrate_user(path)?;
    let effective = read(path, false)?.effective(&system()?);
    effective.validate_combination()?;
    Ok(effective.legacy())
}
/// Persist only changed fields, preserving independent CLI writes and saved values under locks.
pub fn save_legacy(path: &Path, previous: &str, current: &str) -> io::Result<()> {
    let before = Document::from_legacy(previous);
    let after = Document::from_legacy(current);
    let system = system()?;
    edit(path, false, |d| {
        merge_changes(d, &before, &after, &system);
        Ok(())
    })
}
fn merge_changes(d: &mut Document, before: &Document, after: &Document, system: &Document) {
    for key in before.values.keys().chain(after.values.keys()) {
        if before.values.get(key) != after.values.get(key) && !system.values.contains_key(key) {
            match after.values.get(key) {
                Some(v) => {
                    d.values.insert(key.clone(), v.clone());
                }
                None => {
                    d.values.remove(key);
                }
            }
        }
    }
    if before.state != after.state {
        let migrated = d.state.iter().any(|s| s == "display-layout-migrated=yes");
        d.state = after.state.clone();
        if migrated {
            d.state.push("display-layout-migrated=yes".into());
        }
    }
}

pub fn command_key(words: &[&str], workspace: Option<usize>) -> Option<String> {
    let ["v1", command, rest @ ..] = words else {
        return None;
    };
    let legacy = match *command {
        "monitors" if matches!(rest.first(), Some(&"test" | &"keep")) => "display-layout".into(),
        "idle-setting" => rest.first()?.to_string(),
        "shortcut" => format!("shortcut.{}", rest.first()?),
        "application-scale" => "application-scale-percent".into(),
        "favorite-application" | "favorite-applications" => "favorite-applications".into(),
        "screensaver-random-include" => "screensaver-pool".into(),
        "appearance" if workspace.is_some() => format!("workspace.{}.appearance", workspace? + 1),
        "workspace-background" => format!("workspace.{}.background", workspace? + 1),
        "rail-edge" | "rail-size" | "rail-items" => {
            format!("workspace.{}.{}", workspace? + 1, command)
        }
        "layout" | "focus" | "placement" => format!("workspace.{}.{}", rest.first()?, command),
        _ => command.to_string(),
    };
    all_specs()
        .iter()
        .find(|s| s.legacy == legacy)
        .map(|s| s.key.clone())
}

/// A writer's last observed values, excluded from model equality.
#[derive(Clone, Debug, Default)]
pub struct Baseline(pub std::cell::RefCell<String>);
impl PartialEq for Baseline {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Baseline {}

fn bounded_text(path: &Path) -> io::Result<String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path)?;
    if !f.metadata()?.is_file() || f.metadata()?.len() > MAX_BYTES {
        return Err(invalid(
            "legacy configuration is not a bounded regular file",
        ));
    }
    let mut text = String::new();
    f.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(invalid("legacy configuration too large"));
    }
    Ok(text)
}

/// UI readers retain the last valid display snapshot on a malformed external edit.
/// This cache never authorizes writes or replaces compositor enforcement.
pub fn display_legacy(path: &Path) -> io::Result<String> {
    static LAST: std::sync::OnceLock<std::sync::Mutex<BTreeMap<PathBuf, String>>> =
        std::sync::OnceLock::new();
    let mut last = LAST
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| io::Error::other("configuration cache unavailable"))?;
    match effective_legacy(path) {
        Ok(text) => {
            last.insert(path.to_path_buf(), text.clone());
            Ok(text)
        }
        Err(e) => last.get(path).cloned().ok_or(e),
    }
}

/// Includes related leaves changed by compound controls, not just the visible choice.
pub fn command_keys(words: &[&str], workspace: Option<usize>) -> Vec<String> {
    if matches!(words, ["v1", "favorite-applications"]) {
        return vec![];
    }
    let mut keys = command_key(words, workspace)
        .into_iter()
        .collect::<Vec<_>>();
    if matches!(
        words.get(1),
        Some(&"screensaver" | &"screensaver-random" | &"screensaver-random-include")
    ) {
        for key in ["screensaver", "screensaver_random", "screensaver_pool"] {
            let key = format!("overview.settings.{key}");
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

fn all_specs() -> &'static Vec<Setting> {
    static ALL: std::sync::OnceLock<Vec<Setting>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut specs = registry();
        for n in 1..=64 {
            for k in [
                "theme",
                "background",
                "rail_edge",
                "rail_size",
                "rail_items",
                "layout",
                "focus",
                "placement",
            ] {
                specs.push(describe(&format!("workspaces.{n}.{k}")).unwrap());
            }
        }
        specs
    })
}

pub fn display_value(screens: &[crate::monitors::Screen]) -> Value {
    Value::Array(
        screens
            .iter()
            .map(|s| {
                let mut t = toml::Table::new();
                t.insert("name".into(), Value::String(s.name.clone()));
                for (key, n) in [
                    ("width", s.mode.0 as i64),
                    ("height", s.mode.1 as i64),
                    ("refresh", s.mode.2 as i64),
                    ("rotation", s.rotation as i64),
                    ("scale", s.zoom as i64),
                    ("x", s.x as i64),
                    ("y", s.y as i64),
                ] {
                    t.insert(key.into(), Value::Integer(n));
                }
                Value::Table(t)
            })
            .collect(),
    )
}
pub fn display_screens(value: &Value) -> io::Result<Vec<crate::monitors::Screen>> {
    let items = value
        .as_array()
        .ok_or_else(|| invalid("expected display array"))?;
    let mut screens = Vec::new();
    for item in items {
        let t = item.as_table().filter(|t| t.len() == 8).ok_or_else(|| {
            invalid("display requires name, width, height, refresh, rotation, scale, x, y")
        })?;
        let mut fields = vec![
            t.get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("display name missing"))?
                .to_owned(),
        ];
        for key in ["width", "height", "refresh", "rotation", "scale", "x", "y"] {
            fields.push(
                t.get(key)
                    .and_then(Value::as_integer)
                    .ok_or_else(|| invalid(format!("invalid display {key}")))?
                    .to_string(),
            );
        }
        screens.push(
            crate::monitors::Screen::parse(&fields.join(","))
                .ok_or_else(|| invalid("invalid display configuration"))?,
        );
    }
    if !screens.is_empty() {
        crate::monitors::normalize(&mut screens).map_err(invalid)?;
    }
    Ok(screens)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document(text: &str) -> Document {
        Document::parse(&format!("schema_version=1\n{text}"), false).unwrap()
    }
    #[test]
    fn nested_leaves_override_without_locking_siblings() {
        let u = document("[overview.settings]\ntheme='light'\nscroll_speed='fast'\n");
        let s = document("[overview.settings]\ntheme='dark'\n");
        let e = u.effective(&s);
        assert_eq!(e.values["overview.settings.theme"].as_str(), Some("dark"));
        assert_eq!(
            e.values["overview.settings.scroll_speed"].as_str(),
            Some("fast")
        );
        assert_eq!(u.effective(&Document::default()), u);
        assert_eq!(Document::parse(&e.encode().unwrap(), false).unwrap(), e);
    }
    #[test]
    fn merged_shortcuts_reject_conflicting_personal_and_system_bindings() {
        let user = document("[overview.settings.shortcuts]\nmute='6d:8'\n");
        let system = document("[overview.settings.shortcuts]\nsettings='6d:8'\n");
        assert!(user.effective(&system).validate_combination().is_err());
        assert!(user.validate_combination().is_ok());
    }

    #[test]
    fn malformed_configuration_never_silently_defaults() {
        for text in [
            "schema_version=2",
            "schema_version=1\n[overview.settings]\ntheme='unknown'",
            "schema_version=1\n[overview.settings]\nhigh_contrast='false'",
            "schema_version=1\n[overview]\nunknown=true",
            "schema_version=1\n[overview.new_workspace]\nallowed_profiles=['bad']",
            "schema_version=1\n[overview.settings]\ntheme='dark'\ntheme='light'",
        ] {
            assert!(Document::parse(text, true).is_err(), "{text}");
        }
    }
    #[test]
    fn administrator_root_denial_reaches_workspace_sealing() {
        let s = Document::parse(
            "schema_version=1\n[overview.new_workspace]\nallow_root=false",
            true,
        )
        .unwrap();
        let p = s.apply_policy(crate::MachinePolicy::default()).unwrap();
        assert!(!p.root_access_allowed());
        let workspace = crate::WorkspacePolicy::new(crate::WorkspaceId::new(1).unwrap())
            .with_root_access(crate::RootAccess::Allowed);
        assert_eq!(
            p.restrict(workspace).unwrap().seal().unwrap().root_access(),
            crate::RootAccess::Blocked
        );
    }
    #[test]
    fn legacy_roundtrip_preserves_runtime_state() {
        let input = "version=1\nappearance=light\nworkspace-count=2\nworkspace.2.rail-edge=left\nworkspace.2.share=x\nworkspace.2.share=y\n";
        let d = Document::from_legacy(input);
        let copy = Document::parse(&d.encode().unwrap(), false).unwrap();
        assert_eq!(copy, d);
        assert!(
            copy.legacy()
                .contains("workspace.2.share=x\nworkspace.2.share=y")
        );
        assert!(Document::parse(&d.encode().unwrap(), true).is_err());
    }
    #[test]
    fn all_default_values_validate() {
        for s in registry() {
            let value = match s.default.as_str() {
                "yes" => "true",
                "no" => "false",
                s => s,
            };
            s.parse_value(value)
                .unwrap_or_else(|e| panic!("{}: {e}", s.key));
        }
    }
    #[test]
    fn compound_commands_and_read_only_queries_are_distinct() {
        let keys = command_keys(&["v1", "screensaver", "orbit-garden"], None);
        assert!(keys.contains(&"overview.settings.screensaver_pool".into()));
        assert!(command_keys(&["v1", "favorite-applications"], None).is_empty());
        assert_eq!(
            command_key(&["v1", "monitors", "test"], None).as_deref(),
            Some("overview.settings.displays")
        );
        assert_eq!(
            command_key(&["v1", "rail-size", "68"], Some(2)).as_deref(),
            Some("workspaces.3.rail_size")
        );
    }
    #[test]
    fn display_configuration_is_typed_and_bounded() {
        let screen = crate::monitors::Screen::parse("DP-1,1920,1080,60,0,100,0,0").unwrap();
        let value = display_value(std::slice::from_ref(&screen));
        assert_eq!(display_screens(&value).unwrap(), vec![screen]);
        assert!(display_screens(&Value::Array(vec![Value::String("bad".into())])).is_err());
        let mut d = Document::default();
        d.values.insert("overview.settings.displays".into(), value);
        assert_eq!(Document::parse(&d.encode().unwrap(), false).unwrap(), d);
    }
    #[test]
    fn authority_and_unknown_tables_cannot_hide_in_personal_configuration() {
        assert!(
            Document::parse(
                "schema_version=1\n[overview.new_workspace]\nallow_root=true",
                false
            )
            .is_err()
        );
        for table in ["typo", "workspaces.0", "workspaces.1.typo"] {
            assert!(Document::parse(&format!("schema_version=1\n[{table}]"), true).is_err());
        }
    }
    #[test]
    fn desktop_delta_preserves_cli_changes_and_values_under_system_locks() {
        let before = Document::from_legacy(
            "scroll-speed=standard\nhigh-contrast=disabled\nnotification-duration=standard\n",
        );
        let after = Document::from_legacy(
            "scroll-speed=slow\nhigh-contrast=enabled\nnotification-duration=standard\n",
        );
        let system = document("[overview.settings]\nscroll_speed='slow'");
        let mut disk = document(
            "[overview.settings]\nscroll_speed='fast'\nhigh_contrast=false\nnotification_duration='long'",
        );
        merge_changes(&mut disk, &before, &after, &system);
        assert_eq!(
            disk.values["overview.settings.scroll_speed"].as_str(),
            Some("fast")
        );
        assert_eq!(
            disk.values["overview.settings.notification_duration"].as_str(),
            Some("long")
        );
        assert_eq!(
            disk.values["overview.settings.high_contrast"].as_bool(),
            Some(true)
        );
    }
    #[test]
    fn configuring_an_unused_workspace_slot_does_not_create_it() {
        let d = document("[workspaces.8]\nrail_edge='left'");
        assert!(!d.legacy().contains("workspace.8"));
        assert!(d.values.contains_key("workspaces.8.rail_edge"));
    }
    #[test]
    fn writers_preserve_independent_changes() {
        let dir = env::temp_dir().join(format!("outpost-config-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let mut threads = vec![];
        for n in 1..=12 {
            let p = path.clone();
            threads.push(std::thread::spawn(move || {
                edit(&p, false, |d| {
                    d.values.insert(
                        format!("workspaces.{n}.theme"),
                        Value::String("light".into()),
                    );
                    Ok(())
                })
                .unwrap()
            }));
        }
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(read(&path, false).unwrap().values.len(), 12);
        std::os::unix::fs::symlink(&path, dir.join("linked.toml")).unwrap();
        assert!(read(&dir.join("linked.toml"), false).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
