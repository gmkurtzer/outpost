#![forbid(unsafe_code)]

pub mod flatpak;
pub mod idle;
pub mod monitors;
pub mod shortcuts;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    fs::OpenOptions,
    io::{self, Read},
    os::unix::ffi::{OsStrExt, OsStringExt},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

pub const PLATFORM_PROTOCOL_VERSION: u16 = 1;
pub const EXTENSION_MANIFEST_VERSION: i64 = 1;
pub const WORKSPACE_POLICY_VERSION: u16 = 3;
pub const MACHINE_POLICY_VERSION: u16 = 3;

/// Every preference that an administrator may lock, with the values it accepts.
/// The keys are the names in the person's preferences file.
pub const LOCKABLE_PREFERENCES: [(&str, &[&str]); 2] = [
    ("scroll-speed", &["slow", "standard", "fast"]),
    ("high-contrast", &["enabled", "disabled"]),
];

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum ScreensaverKind {
    EmberField,
    #[default]
    OrbitGarden,
    OutpostDrift,
    OutpostTide,
    OutpostAurora,
    OutpostRelay,
}

impl ScreensaverKind {
    pub const ALL: [Self; 6] = [
        Self::OutpostDrift,
        Self::OutpostTide,
        Self::OutpostAurora,
        Self::OutpostRelay,
        Self::EmberField,
        Self::OrbitGarden,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ember-field" => Some(Self::EmberField),
            "orbit-garden" => Some(Self::OrbitGarden),
            "outpost-drift" => Some(Self::OutpostDrift),
            "outpost-tide" => Some(Self::OutpostTide),
            "outpost-aurora" => Some(Self::OutpostAurora),
            "outpost-relay" => Some(Self::OutpostRelay),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::EmberField => "ember-field",
            Self::OrbitGarden => "orbit-garden",
            Self::OutpostDrift => "outpost-drift",
            Self::OutpostTide => "outpost-tide",
            Self::OutpostAurora => "outpost-aurora",
            Self::OutpostRelay => "outpost-relay",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScreensaverSettings {
    pub kind: ScreensaverKind,
    pub idle_seconds: u32,
    pub lock_delay_seconds: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum WorkspaceProfile {
    #[default]
    HostAccess,
    Ephemeral,
    Sandboxed,
}

impl WorkspaceProfile {
    pub const ALL: [Self; 3] = [Self::HostAccess, Self::Ephemeral, Self::Sandboxed];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "host-access" => Some(Self::HostAccess),
            "ephemeral" => Some(Self::Ephemeral),
            "sandboxed" => Some(Self::Sandboxed),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::HostAccess => "host-access",
            Self::Ephemeral => "ephemeral",
            Self::Sandboxed => "sandboxed",
        }
    }

    pub const fn is_disposable(self) -> bool {
        matches!(self, Self::Ephemeral | Self::Sandboxed)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MachinePolicy {
    allowed_profiles: BTreeSet<WorkspaceProfile>,
    allowed_capabilities: BTreeSet<WorkspaceCapability>,
    root_access_allowed: bool,
    network_access_allowed: bool,
    read_write_shares_allowed: bool,
    require_selinux_enforcing: bool,
    required_selinux_policy: Option<String>,
    allowed_screensavers: BTreeSet<ScreensaverKind>,
    require_screen_lock: bool,
    maximum_screensaver_idle_seconds: Option<u32>,
    maximum_screensaver_lock_delay_seconds: Option<u32>,
    preference_locks: BTreeMap<String, String>,
}

impl Default for MachinePolicy {
    fn default() -> Self {
        Self {
            allowed_profiles: [
                WorkspaceProfile::HostAccess,
                WorkspaceProfile::Ephemeral,
                WorkspaceProfile::Sandboxed,
            ]
            .into_iter()
            .collect(),
            allowed_capabilities: WorkspaceCapability::ALL.into_iter().collect(),
            root_access_allowed: true,
            network_access_allowed: true,
            read_write_shares_allowed: true,
            require_selinux_enforcing: false,
            required_selinux_policy: None,
            allowed_screensavers: ScreensaverKind::ALL.into_iter().collect(),
            require_screen_lock: false,
            maximum_screensaver_idle_seconds: None,
            maximum_screensaver_lock_delay_seconds: None,
            preference_locks: BTreeMap::new(),
        }
    }
}

impl MachinePolicy {
    pub fn parse(contents: &str) -> Result<Self, ContractError> {
        let mut version = None;
        let mut allowed_profiles = None;
        let mut allowed_capabilities = None;
        let mut root_access_allowed = None;
        let mut network_access_allowed = None;
        let mut read_write_shares_allowed = None;
        let mut require_selinux_enforcing = None;
        let mut required_selinux_policy = None;
        let mut allowed_screensavers = None;
        let mut require_screen_lock = None;
        let mut maximum_screensaver_idle_seconds = None;
        let mut maximum_screensaver_lock_delay_seconds = None;
        let mut preference_locks = BTreeMap::new();
        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or(ContractError::InvalidMachinePolicy)?;
            let key = key.trim();
            let value = value.trim();
            if let Some(name) = key.strip_prefix("preference-lock-") {
                let accepted = LOCKABLE_PREFERENCES
                    .iter()
                    .any(|(key, values)| *key == name && values.contains(&value));
                if !accepted
                    || preference_locks
                        .insert(name.to_owned(), value.to_owned())
                        .is_some()
                {
                    return Err(ContractError::InvalidMachinePolicy);
                }
                continue;
            }
            match key {
                "version" if version.is_none() => version = value.parse::<u16>().ok(),
                "allowed-profiles" if allowed_profiles.is_none() => {
                    let mut profiles = BTreeSet::new();
                    for value in value.split(',') {
                        let profile = WorkspaceProfile::parse(value.trim())
                            .ok_or(ContractError::InvalidMachinePolicy)?;
                        if !profiles.insert(profile) {
                            return Err(ContractError::InvalidMachinePolicy);
                        }
                    }
                    if profiles.is_empty() {
                        return Err(ContractError::InvalidMachinePolicy);
                    }
                    allowed_profiles = Some(profiles);
                }
                "allowed-capabilities" if allowed_capabilities.is_none() => {
                    allowed_capabilities = Some(parse_capability_set(value)?);
                }
                "allow-root" if root_access_allowed.is_none() => {
                    root_access_allowed = parse_policy_boolean(value);
                }
                "allow-network" if network_access_allowed.is_none() => {
                    network_access_allowed = parse_policy_boolean(value);
                }
                "allow-read-write-shares" if read_write_shares_allowed.is_none() => {
                    read_write_shares_allowed = parse_policy_boolean(value);
                }
                "require-selinux-enforcing" if require_selinux_enforcing.is_none() => {
                    require_selinux_enforcing = parse_policy_boolean(value);
                }
                "required-selinux-policy" if required_selinux_policy.is_none() => {
                    required_selinux_policy = Some(parse_policy_name(value)?);
                }
                "allowed-screensavers" if allowed_screensavers.is_none() => {
                    allowed_screensavers = Some(parse_screensaver_set(value)?);
                }
                "require-screen-lock" if require_screen_lock.is_none() => {
                    require_screen_lock = parse_policy_boolean(value);
                }
                "maximum-screensaver-idle-seconds"
                    if maximum_screensaver_idle_seconds.is_none() =>
                {
                    maximum_screensaver_idle_seconds = Some(parse_policy_duration(value)?);
                }
                "maximum-screensaver-lock-delay-seconds"
                    if maximum_screensaver_lock_delay_seconds.is_none() =>
                {
                    maximum_screensaver_lock_delay_seconds = Some(parse_policy_duration(value)?);
                }
                _ => return Err(ContractError::InvalidMachinePolicy),
            }
        }
        let version = version.ok_or(ContractError::InvalidMachinePolicy)?;
        let mut allowed_capabilities = match version {
            1 => allowed_capabilities
                .unwrap_or_else(|| WorkspaceCapability::ALL.into_iter().collect()),
            2 | MACHINE_POLICY_VERSION => {
                allowed_capabilities.ok_or(ContractError::InvalidMachinePolicy)?
            }
            _ => return Err(ContractError::UnsupportedMachinePolicyVersion),
        };
        normalize_software_capabilities(&mut allowed_capabilities, false);
        Ok(Self {
            allowed_profiles: allowed_profiles.ok_or(ContractError::InvalidMachinePolicy)?,
            allowed_capabilities,
            root_access_allowed: root_access_allowed.ok_or(ContractError::InvalidMachinePolicy)?,
            network_access_allowed: network_access_allowed
                .ok_or(ContractError::InvalidMachinePolicy)?,
            read_write_shares_allowed: read_write_shares_allowed
                .ok_or(ContractError::InvalidMachinePolicy)?,
            require_selinux_enforcing: require_selinux_enforcing
                .ok_or(ContractError::InvalidMachinePolicy)?,
            required_selinux_policy: required_selinux_policy
                .ok_or(ContractError::InvalidMachinePolicy)?,
            allowed_screensavers: if version >= 3 {
                allowed_screensavers.ok_or(ContractError::InvalidMachinePolicy)?
            } else {
                ScreensaverKind::ALL.into_iter().collect()
            },
            require_screen_lock: if version >= 3 {
                require_screen_lock.ok_or(ContractError::InvalidMachinePolicy)?
            } else {
                false
            },
            maximum_screensaver_idle_seconds: if version >= 3 {
                maximum_screensaver_idle_seconds.ok_or(ContractError::InvalidMachinePolicy)?
            } else {
                None
            },
            maximum_screensaver_lock_delay_seconds: if version >= 3 {
                maximum_screensaver_lock_delay_seconds.ok_or(ContractError::InvalidMachinePolicy)?
            } else {
                None
            },
            preference_locks,
        })
    }

    /// The locked value of a preference, or None when the person may change it.
    pub fn preference_locked(&self, key: &str) -> Option<&str> {
        self.preference_locks.get(key).map(String::as_str)
    }

    pub fn canonical(&self) -> String {
        let profiles = self
            .allowed_profiles
            .iter()
            .map(|profile| profile.label())
            .collect::<Vec<_>>()
            .join(",");
        let capabilities = serialize_capability_set(&self.allowed_capabilities);
        let locks = self
            .preference_locks
            .iter()
            .map(|(key, value)| format!("preference-lock-{key}={value}\n"))
            .collect::<String>();
        format!(
            "version={MACHINE_POLICY_VERSION}\nallowed-profiles={profiles}\nallowed-capabilities={capabilities}\nallow-root={}\nallow-network={}\nallow-read-write-shares={}\nrequire-selinux-enforcing={}\nrequired-selinux-policy={}\nallowed-screensavers={}\nrequire-screen-lock={}\nmaximum-screensaver-idle-seconds={}\nmaximum-screensaver-lock-delay-seconds={}\n{locks}",
            policy_boolean(self.root_access_allowed),
            policy_boolean(self.network_access_allowed),
            policy_boolean(self.read_write_shares_allowed),
            policy_boolean(self.require_selinux_enforcing),
            self.required_selinux_policy.as_deref().unwrap_or("any"),
            serialize_screensaver_set(&self.allowed_screensavers),
            policy_boolean(self.require_screen_lock),
            serialize_policy_duration(self.maximum_screensaver_idle_seconds),
            serialize_policy_duration(self.maximum_screensaver_lock_delay_seconds),
        )
    }

    pub fn allows_profile(&self, profile: WorkspaceProfile) -> bool {
        self.allowed_profiles.contains(&profile)
    }

    pub fn first_allowed_profile(&self) -> WorkspaceProfile {
        [
            WorkspaceProfile::HostAccess,
            WorkspaceProfile::Ephemeral,
            WorkspaceProfile::Sandboxed,
        ]
        .into_iter()
        .find(|profile| self.allows_profile(*profile))
        .expect("validated machine policy always permits one profile")
    }

    pub const fn root_access_allowed(&self) -> bool {
        self.root_access_allowed
    }

    pub fn capability_allowed(&self, capability: WorkspaceCapability) -> bool {
        self.allowed_capabilities.contains(&capability)
    }

    pub fn capability_source(
        &self,
        requested: &WorkspacePolicy,
        capability: WorkspaceCapability,
    ) -> CapabilityRestrictionSource {
        if !self.capability_allowed(capability) {
            CapabilityRestrictionSource::Administrator
        } else if requested.denied_capabilities.contains(&capability) {
            CapabilityRestrictionSource::Workspace
        } else {
            CapabilityRestrictionSource::Available
        }
    }

    pub const fn network_access_allowed(&self) -> bool {
        self.network_access_allowed
    }

    pub const fn read_write_shares_allowed(&self) -> bool {
        self.read_write_shares_allowed
    }

    pub const fn require_selinux_enforcing(&self) -> bool {
        self.require_selinux_enforcing
    }

    pub fn required_selinux_policy(&self) -> Option<&str> {
        self.required_selinux_policy.as_deref()
    }

    pub fn screensaver_allowed(&self, screensaver: ScreensaverKind) -> bool {
        self.allowed_screensavers.contains(&screensaver)
    }

    pub fn first_allowed_screensaver(&self) -> ScreensaverKind {
        ScreensaverKind::ALL
            .into_iter()
            .find(|screensaver| self.screensaver_allowed(*screensaver))
            .expect("validated machine policy always permits one screensaver")
    }

    pub const fn require_screen_lock(&self) -> bool {
        self.require_screen_lock
    }

    pub const fn maximum_screensaver_idle_seconds(&self) -> Option<u32> {
        self.maximum_screensaver_idle_seconds
    }

    pub const fn maximum_screensaver_lock_delay_seconds(&self) -> Option<u32> {
        self.maximum_screensaver_lock_delay_seconds
    }

    pub fn restrict_screensaver(&self, requested: ScreensaverSettings) -> ScreensaverSettings {
        let kind = if self.screensaver_allowed(requested.kind) {
            requested.kind
        } else {
            self.first_allowed_screensaver()
        };
        let idle_seconds = self
            .maximum_screensaver_idle_seconds
            .map_or(requested.idle_seconds, |maximum| {
                requested.idle_seconds.min(maximum)
            });
        let lock_delay_seconds = match (
            requested.lock_delay_seconds,
            self.maximum_screensaver_lock_delay_seconds,
            self.require_screen_lock,
        ) {
            (Some(requested), Some(maximum), _) => Some(requested.min(maximum)),
            (Some(requested), None, _) => Some(requested),
            (None, Some(maximum), _) => Some(maximum),
            (None, None, true) => Some(0),
            (None, None, false) => None,
        };
        ScreensaverSettings {
            kind,
            idle_seconds,
            lock_delay_seconds,
        }
    }

    pub fn restricts_workspace_more_than(&self, previous: &Self) -> bool {
        WorkspaceProfile::ALL
            .into_iter()
            .any(|profile| previous.allows_profile(profile) && !self.allows_profile(profile))
            || WorkspaceCapability::ALL.into_iter().any(|capability| {
                previous.capability_allowed(capability) && !self.capability_allowed(capability)
            })
            || (previous.root_access_allowed && !self.root_access_allowed)
            || (previous.network_access_allowed && !self.network_access_allowed)
            || (previous.read_write_shares_allowed && !self.read_write_shares_allowed)
            || (!previous.require_selinux_enforcing && self.require_selinux_enforcing)
            || (self.required_selinux_policy.is_some()
                && self.required_selinux_policy != previous.required_selinux_policy)
    }

    pub fn restricts_more_than(&self, previous: &Self) -> bool {
        self.restricts_workspace_more_than(previous)
            || ScreensaverKind::ALL.into_iter().any(|screensaver| {
                previous.screensaver_allowed(screensaver) && !self.screensaver_allowed(screensaver)
            })
            || (!previous.require_screen_lock && self.require_screen_lock)
            || duration_restricts_more(
                self.maximum_screensaver_idle_seconds,
                previous.maximum_screensaver_idle_seconds,
            )
            || duration_restricts_more(
                self.maximum_screensaver_lock_delay_seconds,
                previous.maximum_screensaver_lock_delay_seconds,
            )
    }

    pub fn restrict(&self, mut policy: WorkspacePolicy) -> Result<WorkspacePolicy, ContractError> {
        if !self.allows_profile(policy.profile) {
            return Err(ContractError::WorkspaceProfileProhibited);
        }
        if !self.root_access_allowed {
            policy.root_access = RootAccess::Blocked;
        }
        if !self.network_access_allowed {
            policy.network_access = NetworkAccess::Disabled;
        }
        for capability in WorkspaceCapability::ALL {
            if !self.capability_allowed(capability) {
                policy.denied_capabilities.insert(capability);
            }
        }
        if !self.read_write_shares_allowed
            && policy
                .shares
                .iter()
                .any(|share| share.access == ShareAccess::ReadWrite)
        {
            return Err(ContractError::ReadWriteSharesProhibited);
        }
        Ok(policy)
    }
}

fn parse_screensaver_set(value: &str) -> Result<BTreeSet<ScreensaverKind>, ContractError> {
    let mut screensavers = BTreeSet::new();
    for value in value.split(',') {
        let screensaver =
            ScreensaverKind::parse(value.trim()).ok_or(ContractError::InvalidMachinePolicy)?;
        if !screensavers.insert(screensaver) {
            return Err(ContractError::InvalidMachinePolicy);
        }
    }
    if screensavers.is_empty() {
        return Err(ContractError::InvalidMachinePolicy);
    }
    Ok(screensavers)
}

fn serialize_screensaver_set(screensavers: &BTreeSet<ScreensaverKind>) -> String {
    screensavers
        .iter()
        .map(|screensaver| screensaver.label())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_policy_duration(value: &str) -> Result<Option<u32>, ContractError> {
    if value == "any" {
        return Ok(None);
    }
    value
        .parse::<u32>()
        .ok()
        .filter(|seconds| *seconds <= 86_400)
        .map(Some)
        .ok_or(ContractError::InvalidMachinePolicy)
}

fn serialize_policy_duration(value: Option<u32>) -> String {
    value.map_or_else(|| "any".to_owned(), |seconds| seconds.to_string())
}

fn duration_restricts_more(current: Option<u32>, previous: Option<u32>) -> bool {
    match (current, previous) {
        (Some(_), None) => true,
        (Some(current), Some(previous)) => current < previous,
        _ => false,
    }
}

fn parse_capability_set(value: &str) -> Result<BTreeSet<WorkspaceCapability>, ContractError> {
    if value == "none" {
        return Ok(BTreeSet::new());
    }
    let mut capabilities = BTreeSet::new();
    for value in value.split(',') {
        let capability =
            WorkspaceCapability::parse(value.trim()).ok_or(ContractError::InvalidMachinePolicy)?;
        if !capabilities.insert(capability) {
            return Err(ContractError::InvalidMachinePolicy);
        }
    }
    if capabilities.is_empty() {
        return Err(ContractError::InvalidMachinePolicy);
    }
    Ok(capabilities)
}

fn serialize_capability_set(capabilities: &BTreeSet<WorkspaceCapability>) -> String {
    if capabilities.is_empty() {
        return "none".to_owned();
    }
    capabilities
        .iter()
        .map(|capability| capability.label())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_policy_boolean(value: &str) -> Option<bool> {
    match value {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

const fn policy_boolean(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn parse_policy_name(value: &str) -> Result<Option<String>, ContractError> {
    if value == "any" {
        return Ok(None);
    }
    let valid = !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    valid
        .then(|| Some(value.to_owned()))
        .ok_or(ContractError::InvalidMachinePolicy)
}

#[cfg(target_os = "linux")]
const O_NOFOLLOW: i32 = 0x20_000;
#[cfg(target_os = "macos")]
const O_NOFOLLOW: i32 = 0x100;

pub fn load_machine_policy(path: &Path, trusted_uid: u32) -> io::Result<MachinePolicy> {
    let path_metadata = std::fs::symlink_metadata(path)?;
    if path_metadata.file_type().is_symlink() || !path_metadata.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "machine policy path must name a regular file directly",
        ));
    }
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(O_NOFOLLOW);
    let mut file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.file_type().is_file()
        || metadata.dev() != path_metadata.dev()
        || metadata.ino() != path_metadata.ino()
        || metadata.uid() != trusted_uid
        || metadata.mode() & 0o022 != 0
        || metadata.nlink() != 1
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "machine policy must be a trusted, non-writable regular file",
        ));
    }
    let mut contents = String::new();
    file.read_to_string(&mut contents)?;
    MachinePolicy::parse(&contents).map_err(io::Error::other)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelinuxState {
    enabled: bool,
    enforcing: bool,
    policy_name: Option<String>,
    process_context: Option<String>,
}

impl SelinuxState {
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            enforcing: false,
            policy_name: None,
            process_context: None,
        }
    }

    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    pub const fn enforcing(&self) -> bool {
        self.enforcing
    }

    pub fn policy_name(&self) -> Option<&str> {
        self.policy_name.as_deref()
    }

    pub fn process_context(&self) -> Option<&str> {
        self.process_context.as_deref()
    }

    pub fn satisfies(&self, policy: &MachinePolicy) -> Result<(), ContractError> {
        if policy.require_selinux_enforcing && (!self.enabled || !self.enforcing) {
            return Err(ContractError::SelinuxRequirementNotMet);
        }
        if let Some(required) = policy.required_selinux_policy.as_deref()
            && self.policy_name.as_deref() != Some(required)
        {
            return Err(ContractError::SelinuxRequirementNotMet);
        }
        Ok(())
    }
}

pub fn discover_selinux() -> io::Result<SelinuxState> {
    discover_selinux_from(
        Path::new("/sys/fs/selinux/enforce"),
        Path::new("/etc/selinux/config"),
        Path::new("/proc/self/attr/current"),
    )
}

fn discover_selinux_from(
    enforce_path: &Path,
    config_path: &Path,
    context_path: &Path,
) -> io::Result<SelinuxState> {
    let enforcing = match std::fs::read_to_string(enforce_path) {
        Ok(value) => match value.trim() {
            "1" => true,
            "0" => false,
            _ => return Err(io::Error::other("invalid SELinux enforcing state")),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(SelinuxState::disabled());
        }
        Err(error) => return Err(error),
    };
    let process_context = std::fs::read_to_string(context_path)?;
    let process_context = process_context.trim().trim_end_matches('\0').trim_end();
    // Until a policy is loaded, the kernel gives every process this label and
    // allows everything.
    if !enforcing && process_context == "kernel" {
        return Ok(SelinuxState::disabled());
    }
    let config = std::fs::read_to_string(config_path)?;
    let policy_name = config.lines().find_map(|line| {
        let line = line.trim();
        (!line.starts_with('#'))
            .then(|| line.split_once('='))
            .flatten()
            .filter(|(key, _)| key.trim() == "SELINUXTYPE")
            .and_then(|(_, value)| parse_policy_name(value.trim()).ok().flatten())
    });
    if policy_name.is_none()
        || process_context.is_empty()
        || process_context.len() > 1024
        || process_context.contains('\0')
    {
        return Err(io::Error::other("incomplete SELinux state"));
    }
    Ok(SelinuxState {
        enabled: true,
        enforcing,
        policy_name,
        process_context: Some(process_context.to_owned()),
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RootAccess {
    #[default]
    Blocked,
    Allowed,
}

impl RootAccess {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "blocked" => Some(Self::Blocked),
            "allowed" => Some(Self::Allowed),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Blocked => "blocked",
            Self::Allowed => "allowed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NetworkAccess {
    Disabled,
    #[default]
    Enabled,
}

impl NetworkAccess {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "disabled" => Some(Self::Disabled),
            "enabled" => Some(Self::Enabled),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Enabled => "enabled",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum WorkspaceCapability {
    AccountManagement,
    Camera,
    Fuse,
    Keybindings,
    Microphone,
    NetworkConfiguration,
    PersistentStorage,
    PowerActions,
    RemoteDesktop,
    RunDialog,
    ScreenSharing,
    ServiceControl,
    ShellExtensions,
    SoftwareInstall,
    SoftwareUpdate,
    SystemConfiguration,
    Theming,
    Usb,
}

impl WorkspaceCapability {
    pub const ALL: [Self; 18] = [
        Self::AccountManagement,
        Self::Camera,
        Self::Fuse,
        Self::Keybindings,
        Self::Microphone,
        Self::NetworkConfiguration,
        Self::PersistentStorage,
        Self::PowerActions,
        Self::RemoteDesktop,
        Self::RunDialog,
        Self::ScreenSharing,
        Self::ServiceControl,
        Self::ShellExtensions,
        Self::SoftwareInstall,
        Self::SoftwareUpdate,
        Self::SystemConfiguration,
        Self::Theming,
        Self::Usb,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "account-management" => Some(Self::AccountManagement),
            "camera" => Some(Self::Camera),
            "fuse" => Some(Self::Fuse),
            "keybindings" => Some(Self::Keybindings),
            "microphone" => Some(Self::Microphone),
            "network-configuration" => Some(Self::NetworkConfiguration),
            "persistent-storage" => Some(Self::PersistentStorage),
            "power-actions" => Some(Self::PowerActions),
            "remote-desktop" => Some(Self::RemoteDesktop),
            "run-dialog" => Some(Self::RunDialog),
            "screen-sharing" => Some(Self::ScreenSharing),
            "service-control" => Some(Self::ServiceControl),
            "shell-extensions" => Some(Self::ShellExtensions),
            "software-install" => Some(Self::SoftwareInstall),
            "software-update" => Some(Self::SoftwareUpdate),
            "system-configuration" => Some(Self::SystemConfiguration),
            "theming" => Some(Self::Theming),
            "usb" => Some(Self::Usb),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AccountManagement => "account-management",
            Self::Camera => "camera",
            Self::Fuse => "fuse",
            Self::Keybindings => "keybindings",
            Self::Microphone => "microphone",
            Self::NetworkConfiguration => "network-configuration",
            Self::PersistentStorage => "persistent-storage",
            Self::PowerActions => "power-actions",
            Self::RemoteDesktop => "remote-desktop",
            Self::RunDialog => "run-dialog",
            Self::ScreenSharing => "screen-sharing",
            Self::ServiceControl => "service-control",
            Self::ShellExtensions => "shell-extensions",
            Self::SoftwareInstall => "software-install",
            Self::SoftwareUpdate => "software-update",
            Self::SystemConfiguration => "system-configuration",
            Self::Theming => "theming",
            Self::Usb => "usb",
        }
    }
}

/// Creation controls backed by filesystem/device isolation, not desktop-only flags.
/// SoftwareInstall and SoftwareUpdate share one package-management boundary.
pub const fn workspace_os_capability_control(
    capability: WorkspaceCapability,
) -> Option<(&'static str, &'static str)> {
    match capability {
        WorkspaceCapability::AccountManagement => Some((
            "Change user accounts",
            "Access to account database files and AccountsService. Still requires OS authorization.",
        )),
        WorkspaceCapability::Camera => Some((
            "Camera devices",
            "Expose video device nodes to this Workspace.",
        )),
        WorkspaceCapability::Fuse => Some((
            "Allow FUSE mounts",
            "Enable Workspace-managed document mounts for application file dialogs. Does not grant root access or arbitrary mount authority.",
        )),
        WorkspaceCapability::Microphone => Some((
            "Audio devices and services",
            "Expose sound devices and PipeWire/PulseAudio. Disabling also removes audio playback.",
        )),
        WorkspaceCapability::Usb => Some((
            "USB device access",
            "Expose USB device nodes. Normal device permissions still apply.",
        )),
        WorkspaceCapability::SoftwareInstall => Some((
            "Install system software",
            "Installation and updates share one boundary for system software paths and PackageKit. Does not block software in writable user folders.",
        )),
        WorkspaceCapability::SystemConfiguration => Some((
            "Change system configuration",
            "Write access to /etc and the hostname, locale and time services. Still requires OS authorization.",
        )),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CapabilityRestrictionSource {
    Available,
    Workspace,
    Administrator,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShareAccess {
    ReadOnly,
    ReadWrite,
}

impl ShareAccess {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "read-only" => Some(Self::ReadOnly),
            "read-write" => Some(Self::ReadWrite),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::ReadWrite => "read-write",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderShare {
    id: u64,
    host_path: PathBuf,
    workspace_path: PathBuf,
    access: ShareAccess,
}

impl FolderShare {
    pub fn new(
        id: u64,
        host_path: PathBuf,
        workspace_path: PathBuf,
        access: ShareAccess,
    ) -> Result<Self, ContractError> {
        if id == 0 {
            return Err(ContractError::InvalidShareId);
        }
        validate_share_path(&host_path)?;
        validate_share_path(&workspace_path)?;
        validate_share_destination(&workspace_path)?;
        Ok(Self {
            id,
            host_path,
            workspace_path,
            access,
        })
    }

    pub const fn id(&self) -> u64 {
        self.id
    }

    pub fn host_path(&self) -> &Path {
        &self.host_path
    }

    pub fn workspace_path(&self) -> &Path {
        &self.workspace_path
    }

    pub const fn access(&self) -> ShareAccess {
        self.access
    }

    pub fn mount_path(&self) -> PathBuf {
        self.workspace_path.clone()
    }
}

fn validate_share_path(path: &Path) -> Result<(), ContractError> {
    if !path.is_absolute() || path == Path::new("/") {
        return Err(ContractError::InvalidSharePath);
    }
    let normalized = path.components().collect::<PathBuf>();
    if normalized.as_os_str().as_bytes() != path.as_os_str().as_bytes() {
        return Err(ContractError::InvalidSharePath);
    }
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::CurDir | Component::Prefix(_)
        )
    }) {
        return Err(ContractError::InvalidSharePath);
    }
    Ok(())
}

fn validate_share_destination(path: &Path) -> Result<(), ContractError> {
    if ["/dev", "/proc", "/run", "/sys"]
        .iter()
        .any(|protected| path == Path::new(protected) || path.starts_with(protected))
    {
        return Err(ContractError::InvalidSharePath);
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspacePolicy {
    workspace: WorkspaceId,
    profile: WorkspaceProfile,
    root_access: RootAccess,
    network_access: NetworkAccess,
    denied_capabilities: BTreeSet<WorkspaceCapability>,
    shares: Vec<FolderShare>,
}

impl WorkspacePolicy {
    pub fn new(workspace: WorkspaceId) -> Self {
        Self {
            workspace,
            profile: WorkspaceProfile::default(),
            root_access: RootAccess::default(),
            network_access: NetworkAccess::default(),
            denied_capabilities: BTreeSet::new(),
            shares: Vec::new(),
        }
    }

    pub fn with_profile(mut self, profile: WorkspaceProfile) -> Self {
        self.profile = profile;
        self
    }

    pub fn with_root_access(mut self, root_access: RootAccess) -> Self {
        self.root_access = root_access;
        self
    }

    pub fn with_network_access(mut self, network_access: NetworkAccess) -> Self {
        self.network_access = network_access;
        self
    }

    pub fn with_capability_disabled(mut self, capability: WorkspaceCapability) -> Self {
        self.denied_capabilities.insert(capability);
        normalize_software_capabilities(&mut self.denied_capabilities, true);
        self
    }

    pub fn with_share(mut self, share: FolderShare) -> Self {
        self.shares.push(share);
        self
    }

    pub fn seal(mut self) -> Result<SealedWorkspacePolicy, ContractError> {
        normalize_software_capabilities(&mut self.denied_capabilities, true);
        validate_workspace_policy(&self)?;
        let canonical = self.serialize();
        Ok(SealedWorkspacePolicy {
            policy: self,
            canonical,
        })
    }

    fn serialize(&self) -> String {
        let mut value = format!(
            "version={WORKSPACE_POLICY_VERSION}\nworkspace={}\nprofile={}\nroot={}\nnetwork={}\ndisabled-capabilities={}\n",
            self.workspace.get(),
            self.profile.label(),
            self.root_access.label(),
            self.network_access.label(),
            serialize_capability_set(&self.denied_capabilities),
        );
        for share in &self.shares {
            value.push_str(&format!(
                "share={}:{}:{}:{}\n",
                share.id,
                share.access.label(),
                encode_hex(share.host_path.as_os_str().as_bytes()),
                encode_hex(share.workspace_path.as_os_str().as_bytes())
            ));
        }
        value
    }

    pub fn parse(contents: &str) -> Result<SealedWorkspacePolicy, ContractError> {
        let mut version = None;
        let mut workspace = None;
        let mut profile = None;
        let mut root_access = None;
        let mut network_access = None;
        let mut denied_capabilities = None;
        let mut shares = Vec::new();
        for line in contents.lines() {
            let (key, value) = line
                .split_once('=')
                .ok_or(ContractError::InvalidWorkspacePolicy)?;
            match key {
                "version" if version.is_none() => {
                    version = value.parse::<u16>().ok();
                }
                "workspace" if workspace.is_none() => {
                    workspace = value
                        .parse::<u32>()
                        .ok()
                        .and_then(|value| WorkspaceId::new(value).ok());
                }
                "profile" if profile.is_none() => {
                    profile = WorkspaceProfile::parse(value);
                }
                "root" if root_access.is_none() => {
                    root_access = RootAccess::parse(value);
                }
                "network" if network_access.is_none() => {
                    network_access = NetworkAccess::parse(value);
                }
                "disabled-capabilities" if denied_capabilities.is_none() => {
                    denied_capabilities = Some(
                        parse_capability_set(value)
                            .map_err(|_| ContractError::InvalidWorkspacePolicy)?,
                    );
                }
                "share" => shares.push(parse_folder_share(value)?),
                _ => return Err(ContractError::InvalidWorkspacePolicy),
            }
        }
        let version = version.ok_or(ContractError::InvalidWorkspacePolicy)?;
        let denied_capabilities = match version {
            2 => denied_capabilities.unwrap_or_default(),
            WORKSPACE_POLICY_VERSION => {
                denied_capabilities.ok_or(ContractError::InvalidWorkspacePolicy)?
            }
            _ => return Err(ContractError::UnsupportedWorkspacePolicyVersion),
        };
        let policy = Self {
            workspace: workspace.ok_or(ContractError::InvalidWorkspacePolicy)?,
            profile: profile.ok_or(ContractError::InvalidWorkspacePolicy)?,
            root_access: root_access.ok_or(ContractError::InvalidWorkspacePolicy)?,
            network_access: network_access.ok_or(ContractError::InvalidWorkspacePolicy)?,
            denied_capabilities,
            shares,
        };
        policy.seal()
    }
}

fn normalize_software_capabilities(
    capabilities: &mut BTreeSet<WorkspaceCapability>,
    denied_set: bool,
) {
    let install = capabilities.contains(&WorkspaceCapability::SoftwareInstall);
    let update = capabilities.contains(&WorkspaceCapability::SoftwareUpdate);
    if (denied_set && (install || update)) || (!denied_set && !(install && update)) {
        if denied_set {
            capabilities.insert(WorkspaceCapability::SoftwareInstall);
            capabilities.insert(WorkspaceCapability::SoftwareUpdate);
        } else {
            capabilities.remove(&WorkspaceCapability::SoftwareInstall);
            capabilities.remove(&WorkspaceCapability::SoftwareUpdate);
        }
    }
}

fn validate_workspace_policy(policy: &WorkspacePolicy) -> Result<(), ContractError> {
    if policy.profile == WorkspaceProfile::HostAccess && !policy.shares.is_empty() {
        return Err(ContractError::SharesRequireDisposableProfile);
    }
    if policy
        .denied_capabilities
        .contains(&WorkspaceCapability::PersistentStorage)
        && policy
            .shares
            .iter()
            .any(|share| share.access == ShareAccess::ReadWrite)
    {
        return Err(ContractError::ReadWriteSharesProhibited);
    }
    let mut ids = BTreeSet::new();
    let mut workspace_paths = BTreeSet::new();
    for share in &policy.shares {
        validate_share_path(&share.host_path)?;
        validate_share_path(&share.workspace_path)?;
        validate_share_destination(&share.workspace_path)?;
        if !ids.insert(share.id)
            || workspace_paths.iter().any(|path: &PathBuf| {
                share.workspace_path.starts_with(path) || path.starts_with(&share.workspace_path)
            })
            || !workspace_paths.insert(share.workspace_path.clone())
        {
            return Err(ContractError::DuplicateShare);
        }
    }
    Ok(())
}

fn parse_folder_share(value: &str) -> Result<FolderShare, ContractError> {
    let mut fields = value.split(':');
    let id = fields
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or(ContractError::InvalidWorkspacePolicy)?;
    let access = fields
        .next()
        .and_then(ShareAccess::parse)
        .ok_or(ContractError::InvalidWorkspacePolicy)?;
    let host_path = fields
        .next()
        .and_then(decode_hex)
        .map(std::ffi::OsString::from_vec)
        .map(PathBuf::from)
        .ok_or(ContractError::InvalidWorkspacePolicy)?;
    let workspace_path = fields
        .next()
        .and_then(decode_hex)
        .map(std::ffi::OsString::from_vec)
        .map(PathBuf::from)
        .ok_or(ContractError::InvalidWorkspacePolicy)?;
    if fields.next().is_some() {
        return Err(ContractError::InvalidWorkspacePolicy);
    }
    FolderShare::new(id, host_path, workspace_path, access)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) {
        return None;
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for index in (0..bytes.len()).step_by(2) {
        let high = char::from(bytes[index]).to_digit(16)?;
        let low = char::from(bytes[index + 1]).to_digit(16)?;
        decoded.push(u8::try_from((high << 4) | low).ok()?);
    }
    Some(decoded)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SealedWorkspacePolicy {
    policy: WorkspacePolicy,
    canonical: String,
}

impl SealedWorkspacePolicy {
    pub const fn workspace(&self) -> WorkspaceId {
        self.policy.workspace
    }

    pub const fn profile(&self) -> WorkspaceProfile {
        self.policy.profile
    }

    pub const fn root_access(&self) -> RootAccess {
        self.policy.root_access
    }

    pub const fn network_access(&self) -> NetworkAccess {
        self.policy.network_access
    }

    pub fn shares(&self) -> &[FolderShare] {
        &self.policy.shares
    }

    pub fn capability_allowed(&self, capability: WorkspaceCapability) -> bool {
        !self.policy.denied_capabilities.contains(&capability)
    }

    pub fn disabled_capabilities(&self) -> &BTreeSet<WorkspaceCapability> {
        &self.policy.denied_capabilities
    }

    pub fn canonical(&self) -> &str {
        &self.canonical
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ApplicationId(String);

impl ApplicationId {
    pub fn parse(value: &str) -> Result<Self, ContractError> {
        let valid = !value.is_empty()
            && value.len() <= 255
            && value.split('.').count() >= 2
            && value.split('.').all(valid_identifier_component);
        valid
            .then(|| Self(value.to_owned()))
            .ok_or(ContractError::InvalidApplicationId)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn valid_identifier_component(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct WorkspaceId(u32);

impl WorkspaceId {
    pub fn new(value: u32) -> Result<Self, ContractError> {
        (value > 0)
            .then_some(Self(value))
            .ok_or(ContractError::InvalidWorkspaceId)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    Notifications,
    OpenFile,
    SaveFile,
    OpenUri,
    Camera,
    Microphone,
    ScreenCast,
    RemoteDesktop,
    Location,
}

impl Capability {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "notifications" => Some(Self::Notifications),
            "open-file" => Some(Self::OpenFile),
            "save-file" => Some(Self::SaveFile),
            "open-uri" => Some(Self::OpenUri),
            "camera" => Some(Self::Camera),
            "microphone" => Some(Self::Microphone),
            "screencast" => Some(Self::ScreenCast),
            "remote-desktop" => Some(Self::RemoteDesktop),
            "location" => Some(Self::Location),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Notifications => "notifications",
            Self::OpenFile => "open-file",
            Self::SaveFile => "save-file",
            Self::OpenUri => "open-uri",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::ScreenCast => "screencast",
            Self::RemoteDesktop => "remote-desktop",
            Self::Location => "location",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalRequest {
    pub id: u64,
    pub workspace: WorkspaceId,
    pub application: ApplicationId,
    pub capability: Capability,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalDecision {
    AllowOnce,
    Deny,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestState {
    Pending,
    AllowedOnce,
    Denied,
    Unavailable,
}

#[derive(Default)]
pub struct PermissionBroker {
    requests: BTreeMap<u64, (PortalRequest, RequestState)>,
}

impl PermissionBroker {
    pub fn request(&mut self, request: PortalRequest) -> Result<(), ContractError> {
        if request.id == 0 {
            return Err(ContractError::InvalidRequestId);
        }
        if self.requests.contains_key(&request.id) {
            return Err(ContractError::DuplicateRequest);
        }
        self.requests
            .insert(request.id, (request, RequestState::Pending));
        Ok(())
    }

    pub fn resolve(
        &mut self,
        id: u64,
        decision: PortalDecision,
    ) -> Result<RequestState, ContractError> {
        let (_, state) = self
            .requests
            .get_mut(&id)
            .ok_or(ContractError::UnknownRequest)?;
        if *state != RequestState::Pending {
            return Err(ContractError::RequestAlreadyResolved);
        }
        *state = match decision {
            PortalDecision::AllowOnce => RequestState::AllowedOnce,
            PortalDecision::Deny => RequestState::Denied,
            PortalDecision::Unavailable => RequestState::Unavailable,
        };
        Ok(*state)
    }

    pub fn state(&self, id: u64) -> Option<RequestState> {
        self.requests.get(&id).map(|(_, state)| *state)
    }

    pub fn fail_pending_unavailable(&mut self) -> usize {
        let mut changed = 0;
        for (_, state) in self.requests.values_mut() {
            if *state == RequestState::Pending {
                *state = RequestState::Unavailable;
                changed += 1;
            }
        }
        changed
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionManifest {
    pub id: ApplicationId,
    pub name: String,
    pub executable: String,
    pub capabilities: Vec<Capability>,
}

impl ExtensionManifest {
    pub fn parse(contents: &str) -> Result<Self, ContractError> {
        let document = parse_manifest_document(contents)?;
        let version = document
            .get("version")
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or(ContractError::InvalidManifest)?;
        if version != EXTENSION_MANIFEST_VERSION {
            return Err(ContractError::UnsupportedManifestVersion);
        }
        let id = ApplicationId::parse(quoted_value(&document, "id")?)?;
        let name = document
            .get("name")
            .and_then(|value| unquote(value))
            .filter(|name| !name.trim().is_empty() && name.len() <= 80)
            .ok_or(ContractError::InvalidManifest)?
            .to_owned();
        let executable = document
            .get("executable")
            .and_then(|value| unquote(value))
            .filter(|path| Path::new(path).is_absolute())
            .ok_or(ContractError::InvalidManifest)?
            .to_owned();
        let values = array_values(
            document
                .get("capabilities")
                .ok_or(ContractError::InvalidManifest)?,
        )?;
        let mut capabilities = Vec::with_capacity(values.len());
        for value in values {
            let capability = Capability::parse(value).ok_or(ContractError::UnknownCapability)?;
            if capabilities.contains(&capability) {
                return Err(ContractError::DuplicateCapability);
            }
            capabilities.push(capability);
        }
        Ok(Self {
            id,
            name,
            executable,
            capabilities,
        })
    }
}

fn parse_manifest_document(contents: &str) -> Result<BTreeMap<String, String>, ContractError> {
    let mut document = BTreeMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(ContractError::InvalidManifest)?;
        let key = key.trim();
        let value = value.trim();
        if !matches!(
            key,
            "version" | "id" | "name" | "executable" | "capabilities"
        ) || value.is_empty()
            || document.insert(key.to_owned(), value.to_owned()).is_some()
        {
            return Err(ContractError::InvalidManifest);
        }
    }
    Ok(document)
}

fn unquote(value: &str) -> Option<&str> {
    let quote = value.chars().next()?;
    if !matches!(quote, '\'' | '"') || !value.ends_with(quote) || value.len() < 2 {
        return None;
    }
    let value = &value[1..value.len() - 1];
    (!value.contains(quote) && !value.contains('\\')).then_some(value)
}

fn quoted_value<'a>(
    document: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, ContractError> {
    document
        .get(key)
        .and_then(|value| unquote(value))
        .ok_or(ContractError::InvalidManifest)
}

fn array_values(value: &str) -> Result<Vec<&str>, ContractError> {
    let value = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .ok_or(ContractError::InvalidManifest)?
        .trim();
    if value.is_empty() {
        return Ok(Vec::new());
    }
    value
        .split(',')
        .map(|entry| unquote(entry.trim()).ok_or(ContractError::InvalidManifest))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExtensionState {
    Disabled,
    Stopped,
    Starting,
    Running { pid: u32 },
    Failed { reason: String },
    Stopping,
}

pub struct ExtensionLifecycle {
    state: ExtensionState,
}

impl Default for ExtensionLifecycle {
    fn default() -> Self {
        Self {
            state: ExtensionState::Disabled,
        }
    }
}

impl ExtensionLifecycle {
    pub fn state(&self) -> &ExtensionState {
        &self.state
    }

    pub fn enable(&mut self) -> Result<(), ContractError> {
        self.transition(ExtensionState::Disabled, ExtensionState::Stopped)
    }

    pub fn begin_start(&mut self) -> Result<(), ContractError> {
        match self.state {
            ExtensionState::Stopped | ExtensionState::Failed { .. } => {
                self.state = ExtensionState::Starting;
                Ok(())
            }
            _ => Err(ContractError::InvalidLifecycleTransition),
        }
    }

    pub fn started(&mut self, pid: u32) -> Result<(), ContractError> {
        if pid == 0 {
            return Err(ContractError::InvalidProcessId);
        }
        self.transition(ExtensionState::Starting, ExtensionState::Running { pid })
    }

    pub fn crashed(&mut self, reason: impl Into<String>) -> Result<(), ContractError> {
        if !matches!(
            self.state,
            ExtensionState::Starting | ExtensionState::Running { .. }
        ) {
            return Err(ContractError::InvalidLifecycleTransition);
        }
        self.state = ExtensionState::Failed {
            reason: reason.into(),
        };
        Ok(())
    }

    pub fn begin_stop(&mut self) -> Result<(), ContractError> {
        if !matches!(self.state, ExtensionState::Running { .. }) {
            return Err(ContractError::InvalidLifecycleTransition);
        }
        self.state = ExtensionState::Stopping;
        Ok(())
    }

    pub fn stopped(&mut self) -> Result<(), ContractError> {
        self.transition(ExtensionState::Stopping, ExtensionState::Stopped)
    }

    pub fn disable(&mut self) -> Result<(), ContractError> {
        if matches!(
            self.state,
            ExtensionState::Running { .. } | ExtensionState::Stopping
        ) {
            return Err(ContractError::InvalidLifecycleTransition);
        }
        self.state = ExtensionState::Disabled;
        Ok(())
    }

    fn transition(
        &mut self,
        expected: ExtensionState,
        next: ExtensionState,
    ) -> Result<(), ContractError> {
        if self.state != expected {
            return Err(ContractError::InvalidLifecycleTransition);
        }
        self.state = next;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContractError {
    InvalidApplicationId,
    InvalidWorkspaceId,
    InvalidRequestId,
    InvalidProcessId,
    DuplicateRequest,
    UnknownRequest,
    RequestAlreadyResolved,
    InvalidManifest,
    UnsupportedManifestVersion,
    UnknownCapability,
    DuplicateCapability,
    InvalidLifecycleTransition,
    InvalidShareId,
    InvalidSharePath,
    DuplicateShare,
    SharesRequireDisposableProfile,
    InvalidWorkspacePolicy,
    UnsupportedWorkspacePolicyVersion,
    InvalidMachinePolicy,
    UnsupportedMachinePolicyVersion,
    WorkspaceProfileProhibited,
    ReadWriteSharesProhibited,
    SelinuxRequirementNotMet,
}

impl fmt::Display for ContractError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for ContractError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    fn request(id: u64) -> PortalRequest {
        PortalRequest {
            id,
            workspace: WorkspaceId::new(2).unwrap(),
            application: ApplicationId::parse("org.example.Editor").unwrap(),
            capability: Capability::OpenFile,
        }
    }

    #[test]
    fn new_workspace_policy_defaults_to_host_root_blocked_and_network_enabled() {
        let policy = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .seal()
            .unwrap();
        assert_eq!(policy.profile(), WorkspaceProfile::HostAccess);
        assert_eq!(policy.root_access(), RootAccess::Blocked);
        assert_eq!(policy.network_access(), NetworkAccess::Enabled);
        assert!(policy.shares().is_empty());
    }

    #[test]
    fn sealed_policy_round_trips_non_utf8_paths_without_mutable_fields() {
        let host_path = PathBuf::from(std::ffi::OsString::from_vec(vec![
            b'/', b's', b'r', b'v', b'/', 0xf0,
        ]));
        let policy = WorkspacePolicy::new(WorkspaceId::new(4).unwrap())
            .with_profile(WorkspaceProfile::Sandboxed)
            .with_root_access(RootAccess::Allowed)
            .with_network_access(NetworkAccess::Disabled)
            .with_share(
                FolderShare::new(
                    9,
                    host_path.clone(),
                    PathBuf::from("/workspace/project"),
                    ShareAccess::ReadWrite,
                )
                .unwrap(),
            )
            .seal()
            .unwrap();
        let parsed = WorkspacePolicy::parse(policy.canonical()).unwrap();
        assert_eq!(parsed, policy);
        assert_eq!(parsed.shares()[0].host_path(), host_path);
        assert_eq!(
            parsed.shares()[0].workspace_path(),
            Path::new("/workspace/project")
        );
        assert_eq!(
            parsed.shares()[0].mount_path(),
            PathBuf::from("/workspace/project")
        );
    }

    #[test]
    fn host_profile_rejects_shares_and_disposable_profiles_accept_them() {
        let share = FolderShare::new(
            1,
            PathBuf::from("/srv/project"),
            PathBuf::from("/workspace/project"),
            ShareAccess::ReadOnly,
        )
        .unwrap();
        assert_eq!(
            WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_share(share.clone())
                .seal(),
            Err(ContractError::SharesRequireDisposableProfile)
        );
        assert!(
            WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_profile(WorkspaceProfile::Ephemeral)
                .with_share(share)
                .seal()
                .is_ok()
        );
    }

    #[test]
    fn policy_rejects_duplicate_broad_relative_and_parent_shares() {
        for path in ["/", "relative", "/srv/../secret", "/srv/./project"] {
            assert_eq!(
                FolderShare::new(
                    1,
                    PathBuf::from(path),
                    PathBuf::from(path),
                    ShareAccess::ReadOnly
                ),
                Err(ContractError::InvalidSharePath)
            );
        }
        let first = FolderShare::new(
            1,
            PathBuf::from("/srv/one"),
            PathBuf::from("/workspace/one"),
            ShareAccess::ReadOnly,
        )
        .unwrap();
        let duplicate_id = FolderShare::new(
            1,
            PathBuf::from("/srv/two"),
            PathBuf::from("/workspace/two"),
            ShareAccess::ReadOnly,
        )
        .unwrap();
        assert_eq!(
            WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_profile(WorkspaceProfile::Sandboxed)
                .with_share(first.clone())
                .with_share(duplicate_id)
                .seal(),
            Err(ContractError::DuplicateShare)
        );
        let nested_destination = FolderShare::new(
            2,
            PathBuf::from("/srv/two"),
            PathBuf::from("/workspace/one/nested"),
            ShareAccess::ReadOnly,
        )
        .unwrap();
        assert_eq!(
            WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_profile(WorkspaceProfile::Sandboxed)
                .with_share(first)
                .with_share(nested_destination)
                .seal(),
            Err(ContractError::DuplicateShare)
        );
    }

    #[test]
    fn policy_parser_rejects_unknown_duplicate_and_incomplete_fields() {
        let valid = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .seal()
            .unwrap()
            .canonical()
            .to_owned();
        assert_eq!(
            WorkspacePolicy::parse(&valid.replace("version=3", "version=99")),
            Err(ContractError::UnsupportedWorkspacePolicyVersion)
        );
        assert_eq!(
            WorkspacePolicy::parse(&(valid.clone() + "root=allowed\n")),
            Err(ContractError::InvalidWorkspacePolicy)
        );
        assert_eq!(
            WorkspacePolicy::parse("version=2\nworkspace=1\nprofile=host-access\nroot=blocked\n"),
            Err(ContractError::InvalidWorkspacePolicy)
        );
    }

    #[test]
    fn disabled_persistence_rejects_writable_folder_shares() {
        let share = FolderShare::new(
            1,
            PathBuf::from("/srv/work"),
            PathBuf::from("/workspace"),
            ShareAccess::ReadWrite,
        )
        .unwrap();
        assert_eq!(
            WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
                .with_profile(WorkspaceProfile::Sandboxed)
                .with_capability_disabled(WorkspaceCapability::PersistentStorage)
                .with_share(share)
                .seal(),
            Err(ContractError::ReadWriteSharesProhibited)
        );
    }

    #[test]
    fn preference_locks_are_optional_and_checked_against_the_table() {
        let plain = MachinePolicy::default().canonical();
        let policy = MachinePolicy::parse(&plain).unwrap();
        assert_eq!(policy.preference_locked("scroll-speed"), None);

        let locked = MachinePolicy::parse(&format!(
            "{plain}preference-lock-scroll-speed=slow\npreference-lock-high-contrast=enabled\n"
        ))
        .unwrap();
        assert_eq!(locked.preference_locked("scroll-speed"), Some("slow"));
        assert_eq!(locked.preference_locked("high-contrast"), Some("enabled"));
        assert_eq!(MachinePolicy::parse(&locked.canonical()), Ok(locked));

        for lines in [
            "preference-lock-natural-scroll=enabled\n",
            "preference-lock-scroll-speed=quick\n",
            "preference-lock-high-contrast=yes\n",
            "preference-lock-scroll-speed=slow\npreference-lock-scroll-speed=fast\n",
        ] {
            assert_eq!(
                MachinePolicy::parse(&format!("{plain}{lines}")),
                Err(ContractError::InvalidMachinePolicy),
                "{lines}"
            );
        }
    }

    #[test]
    fn workspace_capability_controls_name_the_action_and_keep_the_boundary() {
        assert_eq!(
            workspace_os_capability_control(WorkspaceCapability::AccountManagement),
            Some((
                "Change user accounts",
                "Access to account database files and AccountsService. Still requires OS authorization.",
            ))
        );
        assert_eq!(
            workspace_os_capability_control(WorkspaceCapability::SoftwareInstall),
            Some((
                "Install system software",
                "Installation and updates share one boundary for system software paths and PackageKit. Does not block software in writable user folders.",
            ))
        );
        assert_eq!(
            workspace_os_capability_control(WorkspaceCapability::SoftwareUpdate),
            None
        );
        assert_eq!(
            workspace_os_capability_control(WorkspaceCapability::SystemConfiguration),
            Some((
                "Change system configuration",
                "Write access to /etc and the hostname, locale and time services. Still requires OS authorization.",
            ))
        );
        assert_eq!(
            WorkspaceCapability::ALL
                .into_iter()
                .filter(|capability| workspace_os_capability_control(*capability).is_some())
                .map(WorkspaceCapability::label)
                .collect::<Vec<_>>(),
            [
                "account-management",
                "camera",
                "fuse",
                "microphone",
                "software-install",
                "system-configuration",
                "usb",
            ]
        );
    }

    #[test]
    fn software_install_and_update_share_one_enforcement_boundary() {
        let workspace = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .with_capability_disabled(WorkspaceCapability::SoftwareInstall)
            .seal()
            .unwrap();
        assert!(!workspace.capability_allowed(WorkspaceCapability::SoftwareInstall));
        assert!(!workspace.capability_allowed(WorkspaceCapability::SoftwareUpdate));

        let all = WorkspaceCapability::ALL
            .into_iter()
            .filter(|capability| *capability != WorkspaceCapability::SoftwareInstall)
            .map(WorkspaceCapability::label)
            .collect::<Vec<_>>()
            .join(",");
        let machine = MachinePolicy::parse(
            &machine_policy("host-access", "yes", "yes", "yes", "no", "any").replace(
                &format!(
                    "allowed-capabilities={}",
                    WorkspaceCapability::ALL
                        .into_iter()
                        .map(WorkspaceCapability::label)
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                &format!("allowed-capabilities={all}"),
            ),
        )
        .unwrap();
        assert!(!machine.capability_allowed(WorkspaceCapability::SoftwareInstall));
        assert!(!machine.capability_allowed(WorkspaceCapability::SoftwareUpdate));
    }

    fn machine_policy(
        profiles: &str,
        root: &str,
        network: &str,
        shares: &str,
        enforcing: &str,
        selinux_policy: &str,
    ) -> String {
        let capabilities = WorkspaceCapability::ALL
            .into_iter()
            .map(WorkspaceCapability::label)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "version=3\nallowed-profiles={profiles}\nallowed-capabilities={capabilities}\nallow-root={root}\nallow-network={network}\nallow-read-write-shares={shares}\nrequire-selinux-enforcing={enforcing}\nrequired-selinux-policy={selinux_policy}\nallowed-screensavers=ember-field,orbit-garden,outpost-drift\nrequire-screen-lock=no\nmaximum-screensaver-idle-seconds=any\nmaximum-screensaver-lock-delay-seconds=any\n"
        )
    }

    #[test]
    fn machine_policy_is_strict_versioned_and_canonical() {
        let contents = machine_policy("host-access,sandboxed", "no", "yes", "no", "yes", "mls");
        let policy = MachinePolicy::parse(&contents).unwrap();
        assert!(policy.allows_profile(WorkspaceProfile::HostAccess));
        assert!(!policy.allows_profile(WorkspaceProfile::Ephemeral));
        assert!(!policy.root_access_allowed());
        assert!(policy.network_access_allowed());
        assert!(!policy.read_write_shares_allowed());
        assert!(policy.require_selinux_enforcing());
        assert_eq!(policy.required_selinux_policy(), Some("mls"));
        assert_eq!(MachinePolicy::parse(&policy.canonical()).unwrap(), policy);
        assert!(policy.restricts_more_than(&MachinePolicy::default()));
        assert!(!MachinePolicy::default().restricts_more_than(&policy));

        assert_eq!(
            MachinePolicy::parse(&contents.replace("version=3", "version=99")),
            Err(ContractError::UnsupportedMachinePolicyVersion)
        );
        assert_eq!(
            MachinePolicy::parse(&(contents.clone() + "allow-root=yes\n")),
            Err(ContractError::InvalidMachinePolicy)
        );
        assert_eq!(
            MachinePolicy::parse(&contents.replace(
                "required-selinux-policy=mls",
                "required-selinux-policy=../../targeted"
            )),
            Err(ContractError::InvalidMachinePolicy)
        );
    }

    #[test]
    fn administrator_and_workspace_capabilities_intersect_with_attribution() {
        let all_capabilities = WorkspaceCapability::ALL
            .into_iter()
            .map(WorkspaceCapability::label)
            .collect::<Vec<_>>()
            .join(",");
        let policy = MachinePolicy::parse(
            &machine_policy("host-access,sandboxed", "yes", "yes", "yes", "no", "any").replace(
                &format!("allowed-capabilities={all_capabilities}"),
                "allowed-capabilities=camera,microphone,usb",
            ),
        )
        .unwrap();
        let requested = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .with_capability_disabled(WorkspaceCapability::Microphone);

        assert_eq!(
            policy.capability_source(&requested, WorkspaceCapability::Camera),
            CapabilityRestrictionSource::Available
        );
        assert_eq!(
            policy.capability_source(&requested, WorkspaceCapability::Microphone),
            CapabilityRestrictionSource::Workspace
        );
        assert_eq!(
            policy.capability_source(&requested, WorkspaceCapability::ServiceControl),
            CapabilityRestrictionSource::Administrator
        );

        let effective = policy.restrict(requested).unwrap().seal().unwrap();
        assert!(effective.capability_allowed(WorkspaceCapability::Camera));
        assert!(!effective.capability_allowed(WorkspaceCapability::Microphone));
        assert!(!effective.capability_allowed(WorkspaceCapability::ServiceControl));
        assert_eq!(
            WorkspacePolicy::parse(effective.canonical()).unwrap(),
            effective
        );
    }

    #[test]
    fn fuse_defaults_on_but_explicit_workspace_and_admin_denials_survive_roundtrip() {
        let requested = WorkspacePolicy::new(WorkspaceId::new(1).unwrap());
        assert!(MachinePolicy::default().capability_allowed(WorkspaceCapability::Fuse));
        assert!(
            requested
                .clone()
                .seal()
                .unwrap()
                .capability_allowed(WorkspaceCapability::Fuse)
        );
        let denied = requested
            .clone()
            .with_capability_disabled(WorkspaceCapability::Fuse)
            .seal()
            .unwrap();
        assert!(
            !WorkspacePolicy::parse(denied.canonical())
                .unwrap()
                .capability_allowed(WorkspaceCapability::Fuse)
        );
        let mut admin = MachinePolicy::default();
        admin
            .allowed_capabilities
            .remove(&WorkspaceCapability::Fuse);
        let admin = MachinePolicy::parse(&admin.canonical()).unwrap();
        assert_eq!(
            admin.capability_source(&requested, WorkspaceCapability::Fuse),
            CapabilityRestrictionSource::Administrator
        );
        assert!(
            !admin
                .restrict(requested)
                .unwrap()
                .seal()
                .unwrap()
                .capability_allowed(WorkspaceCapability::Fuse)
        );
    }

    #[test]
    fn legacy_machine_and_workspace_policies_upgrade_without_granting_new_authority() {
        let legacy_machine = "version=1\nallowed-profiles=sandboxed\nallow-root=no\nallow-network=no\nallow-read-write-shares=no\nrequire-selinux-enforcing=yes\nrequired-selinux-policy=mls\n";
        let machine = MachinePolicy::parse(legacy_machine).unwrap();
        assert!(
            WorkspaceCapability::ALL
                .into_iter()
                .all(|capability| machine.capability_allowed(capability))
        );
        assert!(machine.canonical().starts_with("version=3\n"));

        let legacy_workspace =
            "version=2\nworkspace=3\nprofile=sandboxed\nroot=blocked\nnetwork=disabled\n";
        let workspace = WorkspacePolicy::parse(legacy_workspace).unwrap();
        assert!(
            WorkspaceCapability::ALL
                .into_iter()
                .all(|capability| workspace.capability_allowed(capability))
        );
        assert!(workspace.canonical().starts_with("version=3\n"));
    }

    #[test]
    fn screensaver_policy_only_tightens_user_choices() {
        let policy = MachinePolicy::parse(
            &machine_policy("host-access", "yes", "yes", "yes", "no", "any")
                .replace(
                    "allowed-screensavers=ember-field,orbit-garden,outpost-drift",
                    "allowed-screensavers=orbit-garden,outpost-drift",
                )
                .replace("require-screen-lock=no", "require-screen-lock=yes")
                .replace(
                    "maximum-screensaver-idle-seconds=any",
                    "maximum-screensaver-idle-seconds=120",
                )
                .replace(
                    "maximum-screensaver-lock-delay-seconds=any",
                    "maximum-screensaver-lock-delay-seconds=5",
                ),
        )
        .unwrap();
        let effective = policy.restrict_screensaver(ScreensaverSettings {
            kind: ScreensaverKind::EmberField,
            idle_seconds: 600,
            lock_delay_seconds: None,
        });
        assert_eq!(effective.kind, ScreensaverKind::OutpostDrift);
        assert_eq!(effective.idle_seconds, 120);
        assert_eq!(effective.lock_delay_seconds, Some(5));
        assert!(policy.restricts_more_than(&MachinePolicy::default()));
        assert!(!MachinePolicy::default().restricts_more_than(&policy));

        let immediate = MachinePolicy::parse(
            &machine_policy("host-access", "yes", "yes", "yes", "no", "any")
                .replace("require-screen-lock=no", "require-screen-lock=yes"),
        )
        .unwrap()
        .restrict_screensaver(ScreensaverSettings {
            kind: ScreensaverKind::OutpostDrift,
            idle_seconds: 300,
            lock_delay_seconds: None,
        });
        assert_eq!(immediate.lock_delay_seconds, Some(0));
    }

    #[test]
    fn machine_policy_can_only_restrict_workspace_authority() {
        let policy = MachinePolicy::parse(&machine_policy(
            "host-access,sandboxed",
            "no",
            "no",
            "no",
            "no",
            "any",
        ))
        .unwrap();
        let requested = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .with_profile(WorkspaceProfile::HostAccess)
            .with_root_access(RootAccess::Allowed)
            .with_network_access(NetworkAccess::Enabled);
        let restricted = policy.restrict(requested).unwrap().seal().unwrap();
        assert_eq!(restricted.root_access(), RootAccess::Blocked);
        assert_eq!(restricted.network_access(), NetworkAccess::Disabled);

        let already_restricted = WorkspacePolicy::new(WorkspaceId::new(1).unwrap())
            .with_root_access(RootAccess::Blocked)
            .with_network_access(NetworkAccess::Disabled);
        let unchanged = policy
            .restrict(already_restricted.clone())
            .unwrap()
            .seal()
            .unwrap();
        assert_eq!(unchanged, already_restricted.seal().unwrap());
        assert_eq!(
            policy.restrict(
                WorkspacePolicy::new(WorkspaceId::new(2).unwrap())
                    .with_profile(WorkspaceProfile::Ephemeral)
            ),
            Err(ContractError::WorkspaceProfileProhibited)
        );
    }

    #[test]
    fn machine_policy_rejects_prohibited_persistent_shares() {
        let policy = MachinePolicy::parse(&machine_policy(
            "sandboxed",
            "yes",
            "yes",
            "no",
            "no",
            "any",
        ))
        .unwrap();
        let requested = WorkspacePolicy::new(WorkspaceId::new(3).unwrap())
            .with_profile(WorkspaceProfile::Sandboxed)
            .with_share(
                FolderShare::new(
                    1,
                    PathBuf::from("/srv/work"),
                    PathBuf::from("/srv/work"),
                    ShareAccess::ReadWrite,
                )
                .unwrap(),
            );
        assert_eq!(
            policy.restrict(requested),
            Err(ContractError::ReadWriteSharesProhibited)
        );
    }

    #[test]
    fn machine_policy_loader_rejects_writable_symlinked_and_linked_files() {
        let root = std::env::temp_dir().join(format!(
            "outpost-machine-policy-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let policy_path = root.join("policy.conf");
        std::fs::write(
            &policy_path,
            machine_policy("host-access", "no", "no", "no", "no", "any"),
        )
        .unwrap();
        std::fs::set_permissions(&policy_path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let trusted_uid = std::fs::metadata(&policy_path).unwrap().uid();
        assert!(load_machine_policy(&policy_path, trusted_uid).is_ok());

        std::fs::set_permissions(&policy_path, std::fs::Permissions::from_mode(0o664)).unwrap();
        assert_eq!(
            load_machine_policy(&policy_path, trusted_uid)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        std::fs::set_permissions(&policy_path, std::fs::Permissions::from_mode(0o644)).unwrap();

        let linked = root.join("linked.conf");
        std::fs::hard_link(&policy_path, &linked).unwrap();
        assert_eq!(
            load_machine_policy(&policy_path, trusted_uid)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        std::fs::remove_file(&linked).unwrap();

        let symlinked = root.join("symlinked.conf");
        symlink(&policy_path, &symlinked).unwrap();
        assert!(load_machine_policy(&symlinked, trusted_uid).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selinux_state_is_observed_without_inventing_labels() {
        let root = std::env::temp_dir().join(format!(
            "outpost-selinux-state-{}-{}",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let enforce = root.join("enforce");
        let config = root.join("config");
        let context = root.join("current");
        std::fs::write(&enforce, "1\n").unwrap();
        std::fs::write(&config, "SELINUX=enforcing\nSELINUXTYPE=mls\n").unwrap();
        std::fs::write(&context, "user_u:user_r:user_t:s1:c2\0\n").unwrap();

        let state = discover_selinux_from(&enforce, &config, &context).unwrap();
        assert!(state.enabled());
        assert!(state.enforcing());
        assert_eq!(state.policy_name(), Some("mls"));
        assert_eq!(state.process_context(), Some("user_u:user_r:user_t:s1:c2"));
        let required = MachinePolicy::parse(&machine_policy(
            "host-access",
            "no",
            "no",
            "no",
            "yes",
            "mls",
        ))
        .unwrap();
        assert_eq!(state.satisfies(&required), Ok(()));
        std::fs::write(&enforce, "0\n").unwrap();
        let permissive = discover_selinux_from(&enforce, &config, &context).unwrap();
        assert_eq!(
            permissive.satisfies(&required),
            Err(ContractError::SelinuxRequirementNotMet)
        );

        // No policy was ever loaded: a distribution without SELinux.
        std::fs::remove_file(&config).unwrap();
        assert!(discover_selinux_from(&enforce, &config, &context).is_err());
        std::fs::write(&context, "kernel\0").unwrap();
        let unused = discover_selinux_from(&enforce, &config, &context).unwrap();
        assert_eq!(unused, SelinuxState::disabled());
        assert!(unused.satisfies(&required).is_err());
        std::fs::write(&config, "SELINUX=permissive\nSELINUXTYPE=mls\n").unwrap();
        assert_eq!(
            discover_selinux_from(&enforce, &config, &context).unwrap(),
            SelinuxState::disabled()
        );
        std::fs::remove_file(&config).unwrap();
        std::fs::write(&enforce, "1\n").unwrap();
        assert!(discover_selinux_from(&enforce, &config, &context).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn portal_requests_have_no_ambient_authority() {
        let mut broker = PermissionBroker::default();
        broker.request(request(1)).unwrap();
        assert_eq!(broker.state(1), Some(RequestState::Pending));
        assert_eq!(
            broker.resolve(1, PortalDecision::Deny),
            Ok(RequestState::Denied)
        );
        assert_eq!(
            broker.resolve(1, PortalDecision::AllowOnce),
            Err(ContractError::RequestAlreadyResolved)
        );
    }

    #[test]
    fn unavailable_backend_fails_every_pending_request_closed() {
        let mut broker = PermissionBroker::default();
        broker.request(request(1)).unwrap();
        broker.request(request(2)).unwrap();
        assert_eq!(broker.fail_pending_unavailable(), 2);
        assert_eq!(broker.state(1), Some(RequestState::Unavailable));
        assert_eq!(broker.state(2), Some(RequestState::Unavailable));
    }

    #[test]
    fn manifest_is_versioned_explicit_and_absolute() {
        let manifest = ExtensionManifest::parse(
            r#"
version = 1
id = "org.resf.outpost.Example"
name = "Outpost Example"
executable = "/usr/libexec/outpost-example-extension"
capabilities = ["notifications", "open-file"]
"#,
        )
        .unwrap();
        assert_eq!(manifest.id.as_str(), "org.resf.outpost.Example");
        assert_eq!(
            manifest.capabilities,
            vec![Capability::Notifications, Capability::OpenFile]
        );
    }

    #[test]
    fn manifest_rejects_unknown_version_capability_and_relative_command() {
        assert_eq!(
            ExtensionManifest::parse(
                "version=2\nid='org.example.Bad'\nname='Bad'\nexecutable='/bin/false'\ncapabilities=[]\n"
            ),
            Err(ContractError::UnsupportedManifestVersion)
        );
        assert_eq!(
            ExtensionManifest::parse(
                "version=1\nid='org.example.Bad'\nname='Bad'\nexecutable='/bin/false'\ncapabilities=['ambient-root']\n"
            ),
            Err(ContractError::UnknownCapability)
        );
        assert_eq!(
            ExtensionManifest::parse(
                "version=1\nid='org.example.Bad'\nname='Bad'\nexecutable='bad'\ncapabilities=[]\n"
            ),
            Err(ContractError::InvalidManifest)
        );
    }

    #[test]
    fn extension_crash_is_contained_and_retryable() {
        let mut lifecycle = ExtensionLifecycle::default();
        lifecycle.enable().unwrap();
        lifecycle.begin_start().unwrap();
        lifecycle.started(42).unwrap();
        lifecycle.crashed("exit status 1").unwrap();
        assert_eq!(
            lifecycle.state(),
            &ExtensionState::Failed {
                reason: "exit status 1".to_owned()
            }
        );
        lifecycle.begin_start().unwrap();
        lifecycle.started(43).unwrap();
        assert_eq!(lifecycle.state(), &ExtensionState::Running { pid: 43 });
    }

    #[test]
    fn running_extension_must_stop_before_disable() {
        let mut lifecycle = ExtensionLifecycle::default();
        lifecycle.enable().unwrap();
        lifecycle.begin_start().unwrap();
        lifecycle.started(42).unwrap();
        assert_eq!(
            lifecycle.disable(),
            Err(ContractError::InvalidLifecycleTransition)
        );
        lifecycle.begin_stop().unwrap();
        lifecycle.stopped().unwrap();
        lifecycle.disable().unwrap();
        assert_eq!(lifecycle.state(), &ExtensionState::Disabled);
    }
}
