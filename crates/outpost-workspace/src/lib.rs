use std::{
    ffi::OsStr,
    io::{self, Read},
    mem,
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    os::unix::net::{UnixDatagram, UnixStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

use file_service::{FileQuery, FileQueryKind, decode_hex, encode_hex};
use outpost_platform::SealedWorkspacePolicy;

pub mod file_service;
pub mod isolation;
pub mod network;
pub mod portals;

pub const WORKSPACE_RUNTIME_PROTOCOL_VERSION: u16 = 2;
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[repr(C, align(8))]
struct ControlBuffer([u8; 64]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationLaunch {
    Terminal,
    Browser,
    Files,
    TextEditor,
    Minesweeper,
    Pinball,
    Software,
}

impl ApplicationLaunch {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Browser => "browser",
            Self::Files => "files",
            Self::TextEditor => "text-editor",
            Self::Minesweeper => "minesweeper",
            Self::Pinball => "pinball",
            Self::Software => "software",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "terminal" => Some(Self::Terminal),
            "browser" => Some(Self::Browser),
            "files" => Some(Self::Files),
            "text-editor" => Some(Self::TextEditor),
            "minesweeper" => Some(Self::Minesweeper),
            "pinball" => Some(Self::Pinball),
            "software" => Some(Self::Software),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationAppearance {
    Dark,
    Light,
}

impl ApplicationAppearance {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LaunchRequest {
    pub application: ApplicationLaunch,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlatpakLaunchRequest {
    pub scope: String,
    pub reference: String,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}
impl FlatpakLaunchRequest {
    pub fn new(
        scope: String,
        reference: String,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if !outpost_platform::flatpak::valid_scope(&scope)
            || !outpost_platform::flatpak::valid_ref(&reference)
        {
            return Err(ProtocolError::UnknownApplication);
        }
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            scope,
            reference,
            application_scale_percent,
            appearance,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopLaunchRequest {
    pub application_id: String,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenPathRequest {
    pub path: Vec<u8>,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenPathWithRequest {
    pub path: Vec<u8>,
    pub application: ApplicationLaunch,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenPathUsingRequest {
    pub path: Vec<u8>,
    pub application_id: String,
    pub application_scale_percent: u16,
    pub appearance: ApplicationAppearance,
}

impl OpenPathUsingRequest {
    pub fn new(
        path: Vec<u8>,
        application_id: String,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if path.is_empty()
            || application_id.is_empty()
            || application_id.len() > 255
            || !application_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        {
            return Err(ProtocolError::InvalidFileQuery);
        }
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            path,
            application_id,
            application_scale_percent,
            appearance,
        })
    }
}

impl DesktopLaunchRequest {
    pub fn new(
        application_id: String,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if !valid_desktop_application_id(&application_id) {
            return Err(ProtocolError::UnknownApplication);
        }
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            application_id,
            application_scale_percent,
            appearance,
        })
    }
}

fn valid_desktop_application_id(application_id: &str) -> bool {
    !application_id.is_empty()
        && application_id.len() <= 255
        && application_id.ends_with(".desktop")
        && application_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

impl OpenPathWithRequest {
    pub fn new(
        path: Vec<u8>,
        application: ApplicationLaunch,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if path.is_empty() {
            return Err(ProtocolError::InvalidFileQuery);
        }
        if !matches!(
            application,
            ApplicationLaunch::Terminal
                | ApplicationLaunch::Browser
                | ApplicationLaunch::TextEditor
        ) {
            return Err(ProtocolError::UnknownApplication);
        }
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            path,
            application,
            application_scale_percent,
            appearance,
        })
    }
}

impl OpenPathRequest {
    pub fn new(
        path: Vec<u8>,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if path.is_empty() {
            return Err(ProtocolError::InvalidFileQuery);
        }
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            path,
            application_scale_percent,
            appearance,
        })
    }
}

impl LaunchRequest {
    pub fn new(
        application: ApplicationLaunch,
        application_scale_percent: u16,
        appearance: ApplicationAppearance,
    ) -> Result<Self, ProtocolError> {
        if !(85..=115).contains(&application_scale_percent) {
            return Err(ProtocolError::InvalidScale);
        }
        Ok(Self {
            application,
            application_scale_percent,
            appearance,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SupervisorRequest {
    Launch(LaunchRequest),
    LaunchDesktop(DesktopLaunchRequest),
    LaunchFlatpak(FlatpakLaunchRequest),
    FileQuery(FileQuery),
    OpenPath(OpenPathRequest),
    OpenPathWith(OpenPathWithRequest),
    OpenPathUsing(OpenPathUsingRequest),
    StartHostPortal,
    Shutdown,
}

impl SupervisorRequest {
    fn encode(self) -> String {
        match self {
            Self::Launch(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} launch {} {} {}",
                request.application.label(),
                request.application_scale_percent,
                request.appearance.label(),
            ),
            Self::LaunchFlatpak(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} launch-flatpak {} {} {} {}",
                request.scope,
                request.reference,
                request.application_scale_percent,
                request.appearance.label()
            ),
            Self::LaunchDesktop(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} launch-desktop {} {} {}",
                request.application_id,
                request.application_scale_percent,
                request.appearance.label(),
            ),
            Self::FileQuery(query) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} files {} {}",
                query.kind.label(),
                encode_hex(&query.value)
            ),
            Self::OpenPath(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} open-path {} {} {}",
                encode_hex(&request.path),
                request.application_scale_percent,
                request.appearance.label()
            ),
            Self::OpenPathWith(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} open-path-with {} {} {} {}",
                request.application.label(),
                encode_hex(&request.path),
                request.application_scale_percent,
                request.appearance.label()
            ),
            Self::OpenPathUsing(request) => format!(
                "v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} open-path-using {} {} {} {}",
                request.application_id,
                encode_hex(&request.path),
                request.application_scale_percent,
                request.appearance.label()
            ),
            Self::StartHostPortal => {
                format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} start-host-portal")
            }
            Self::Shutdown => format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION} shutdown"),
        }
    }

    fn parse(value: &str) -> Result<Self, ProtocolError> {
        let fields = value.split_ascii_whitespace().collect::<Vec<_>>();
        match fields.as_slice() {
            [version, "launch", application, scale, appearance]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                let application = ApplicationLaunch::parse(application)
                    .ok_or(ProtocolError::UnknownApplication)?;
                let scale = scale
                    .parse::<u16>()
                    .map_err(|_| ProtocolError::InvalidScale)?;
                let appearance = ApplicationAppearance::parse(appearance)
                    .ok_or(ProtocolError::InvalidAppearance)?;
                Ok(Self::Launch(LaunchRequest::new(
                    application,
                    scale,
                    appearance,
                )?))
            }
            [
                version,
                "launch-flatpak",
                scope,
                reference,
                scale,
                appearance,
            ] if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") => {
                Ok(Self::LaunchFlatpak(FlatpakLaunchRequest::new(
                    (*scope).to_owned(),
                    (*reference).to_owned(),
                    scale.parse().map_err(|_| ProtocolError::InvalidScale)?,
                    ApplicationAppearance::parse(appearance)
                        .ok_or(ProtocolError::InvalidAppearance)?,
                )?))
            }
            [version, "launch-desktop", application_id, scale, appearance]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                let scale = scale
                    .parse::<u16>()
                    .map_err(|_| ProtocolError::InvalidScale)?;
                let appearance = ApplicationAppearance::parse(appearance)
                    .ok_or(ProtocolError::InvalidAppearance)?;
                Ok(Self::LaunchDesktop(DesktopLaunchRequest::new(
                    (*application_id).to_owned(),
                    scale,
                    appearance,
                )?))
            }
            [version, "start-host-portal"]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                Ok(Self::StartHostPortal)
            }
            [version, "shutdown"]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                Ok(Self::Shutdown)
            }
            [version, "files", kind, value]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                let kind = FileQueryKind::parse(kind).ok_or(ProtocolError::UnknownFileQuery)?;
                let value = decode_hex(value, 4096).ok_or(ProtocolError::InvalidFileQuery)?;
                if kind != FileQueryKind::Locations && value.is_empty() {
                    return Err(ProtocolError::InvalidFileQuery);
                }
                Ok(Self::FileQuery(FileQuery { kind, value }))
            }
            [version, "open-path", path, scale, appearance]
                if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") =>
            {
                let path = decode_hex(path, 4096).ok_or(ProtocolError::InvalidFileQuery)?;
                let scale = scale
                    .parse::<u16>()
                    .map_err(|_| ProtocolError::InvalidScale)?;
                let appearance = ApplicationAppearance::parse(appearance)
                    .ok_or(ProtocolError::InvalidAppearance)?;
                Ok(Self::OpenPath(OpenPathRequest::new(
                    path, scale, appearance,
                )?))
            }
            [
                version,
                "open-path-with",
                application,
                path,
                scale,
                appearance,
            ] if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") => {
                let application = ApplicationLaunch::parse(application)
                    .ok_or(ProtocolError::UnknownApplication)?;
                let path = decode_hex(path, 4096).ok_or(ProtocolError::InvalidFileQuery)?;
                let scale = scale
                    .parse::<u16>()
                    .map_err(|_| ProtocolError::InvalidScale)?;
                let appearance = ApplicationAppearance::parse(appearance)
                    .ok_or(ProtocolError::InvalidAppearance)?;
                Ok(Self::OpenPathWith(OpenPathWithRequest::new(
                    path,
                    application,
                    scale,
                    appearance,
                )?))
            }
            [
                version,
                "open-path-using",
                application_id,
                path,
                scale,
                appearance,
            ] if *version == format!("v{WORKSPACE_RUNTIME_PROTOCOL_VERSION}") => {
                let path = decode_hex(path, 4096).ok_or(ProtocolError::InvalidFileQuery)?;
                let scale = scale
                    .parse::<u16>()
                    .map_err(|_| ProtocolError::InvalidScale)?;
                let appearance = ApplicationAppearance::parse(appearance)
                    .ok_or(ProtocolError::InvalidAppearance)?;
                Ok(Self::OpenPathUsing(OpenPathUsingRequest::new(
                    path,
                    (*application_id).to_owned(),
                    scale,
                    appearance,
                )?))
            }
            [version, ..] if version.starts_with('v') => Err(ProtocolError::UnsupportedVersion),
            _ => Err(ProtocolError::MalformedRequest),
        }
    }
}

#[derive(Debug)]
pub struct ReceivedRequest {
    pub request: SupervisorRequest,
    pub wayland_socket: Option<OwnedFd>,
    pub response_socket: Option<OwnedFd>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolError {
    MalformedRequest,
    UnsupportedVersion,
    UnknownApplication,
    UnknownFileQuery,
    InvalidFileQuery,
    InvalidScale,
    InvalidAppearance,
    MissingWaylandSocket,
    MissingResponseSocket,
    UnexpectedWaylandSocket,
    TooManyFileDescriptors,
    TruncatedMessage,
    InvalidUtf8,
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for ProtocolError {}

pub struct SupervisorChannel {
    socket: UnixDatagram,
}

impl SupervisorChannel {
    pub fn pair() -> io::Result<(Self, Self)> {
        let (first, second) = UnixDatagram::pair()?;
        Ok((Self { socket: first }, Self { socket: second }))
    }

    pub fn from_owned_fd(fd: OwnedFd) -> Self {
        Self {
            socket: UnixDatagram::from(fd),
        }
    }

    pub fn send_launch(&self, request: LaunchRequest, wayland_socket: RawFd) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::Launch(request),
            Some(wayland_socket),
        )
    }

    pub fn send_launch_desktop(
        &self,
        request: DesktopLaunchRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::LaunchDesktop(request),
            Some(wayland_socket),
        )
    }

    pub fn send_launch_flatpak(
        &self,
        request: FlatpakLaunchRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::LaunchFlatpak(request),
            Some(wayland_socket),
        )
    }

    pub fn send_shutdown(&self) -> io::Result<()> {
        send_record(self.socket.as_raw_fd(), SupervisorRequest::Shutdown, None)
    }

    pub fn send_file_query(&self, query: FileQuery, response_socket: RawFd) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::FileQuery(query),
            Some(response_socket),
        )
    }

    pub fn send_open_path(
        &self,
        request: OpenPathRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::OpenPath(request),
            Some(wayland_socket),
        )
    }

    pub fn send_open_path_with(
        &self,
        request: OpenPathWithRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::OpenPathWith(request),
            Some(wayland_socket),
        )
    }

    pub fn send_open_path_using(
        &self,
        request: OpenPathUsingRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        send_record(
            self.socket.as_raw_fd(),
            SupervisorRequest::OpenPathUsing(request),
            Some(wayland_socket),
        )
    }

    /// Tells the compositor which GTK portal the supervisor started, or that it
    /// ended. Never waits.
    pub fn send_host_portal(&self, pid: Option<u32>) -> io::Result<()> {
        // No program has process number 0.
        let record = pid.unwrap_or(0).to_ne_bytes();
        // SAFETY: the pointer and the length describe the live record.
        let sent = unsafe {
            libc::send(
                self.as_raw_fd(),
                record.as_ptr().cast(),
                record.len(),
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            )
        };
        if sent < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn receive_host_portal(&self) -> Option<u32> {
        let mut record = [0_u8; 4];
        // SAFETY: the pointer and the length describe the live, writable record.
        let received = unsafe {
            libc::recv(
                self.as_raw_fd(),
                record.as_mut_ptr().cast(),
                record.len(),
                libc::MSG_DONTWAIT,
            )
        };
        (received == 4).then(|| u32::from_ne_bytes(record))
    }

    pub fn receive(&self) -> Result<ReceivedRequest, ReceiveError> {
        receive_record(self.socket.as_raw_fd())
    }

    pub fn as_raw_fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }
}

pub fn flatpak_store() -> io::Result<std::path::PathBuf> {
    let store = std::env::var_os("FLATPAK_USER_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("XDG_DATA_HOME").map(|p| std::path::PathBuf::from(p).join("flatpak"))
        })
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|p| std::path::PathBuf::from(p).join(".local/share/flatpak"))
        })
        .ok_or_else(|| io::Error::other("Account home unavailable"))?;
    if !store.is_absolute() {
        return Err(io::Error::other("Invalid Flatpak store path"));
    }
    Ok(store)
}

pub struct WorkspaceSupervisor {
    host_portal_requested: bool,
    host_portal: Option<u32>,
    channel: SupervisorChannel,
    child: Child,
}

impl WorkspaceSupervisor {
    pub fn host_portal_requested(&self) -> bool {
        self.host_portal_requested
    }

    /// The host portal that the supervisor started, as long as it runs.
    pub fn host_portal(&mut self) -> Option<u32> {
        while let Some(pid) = self.channel.receive_host_portal() {
            self.host_portal = (pid != 0).then_some(pid);
        }
        self.host_portal
    }

    pub fn start_host_portal(&mut self) -> io::Result<()> {
        send_record(
            self.channel.as_raw_fd(),
            SupervisorRequest::StartHostPortal,
            None,
        )?;
        self.host_portal_requested = true;
        Ok(())
    }

    pub fn spawn(
        policy: &SealedWorkspacePolicy,
        wayland_display: &OsStr,
        gtk_theme: &OsStr,
    ) -> io::Result<Self> {
        // Create the empty account store as the unprivileged session user before
        // private domains bind it. Later installs then appear in existing domains.
        let store = flatpak_store()?;
        std::fs::create_dir_all(store)?;
        let (parent, child_channel) = SupervisorChannel::pair()?;
        let (mut readiness, child_readiness) = UnixStream::pair()?;
        clear_close_on_exec(child_channel.as_raw_fd())?;
        clear_close_on_exec(child_readiness.as_raw_fd())?;
        let launcher = std::env::var_os("OUTPOST_WORKSPACE_LAUNCHER")
            .unwrap_or_else(|| "outpost-workspace-launcher".into());
        let child = Command::new(launcher)
            .env(
                "OUTPOST_WORKSPACE_CONTROL_FD",
                child_channel.as_raw_fd().to_string(),
            )
            .env(
                "OUTPOST_WORKSPACE_READY_FD",
                child_readiness.as_raw_fd().to_string(),
            )
            .env("OUTPOST_WORKSPACE_POLICY", policy.canonical())
            .env("OUTPOST_WAYLAND_DISPLAY", wayland_display)
            .env("GTK_THEME", gtk_theme)
            .env(
                "XDG_DATA_DIRS",
                format!(
                    "{}:/usr/local/share:/usr/share",
                    outpost_tokens::gtk_theme_data_dir().display()
                ),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        drop(child_channel);
        drop(child_readiness);
        readiness.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut child = child;
        let mut message = [0_u8; 6];
        if let Err(error) = readiness.read_exact(&mut message) {
            let _ = child.kill();
            let _ = child.wait();
            let detail = child
                .stderr
                .take()
                .and_then(|mut stderr| {
                    let mut detail = String::new();
                    stderr.read_to_string(&mut detail).ok()?;
                    (!detail.trim().is_empty()).then(|| detail.trim().to_owned())
                })
                .unwrap_or_else(|| error.to_string());
            return Err(io::Error::new(error.kind(), detail));
        }
        if message != *b"ready\n" {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Workspace supervisor readiness failed"));
        }
        Ok(Self {
            channel: parent,
            host_portal_requested: false,
            host_portal: None,
            child,
        })
    }

    pub fn launch(&self, request: LaunchRequest, wayland_socket: RawFd) -> io::Result<()> {
        self.channel.send_launch(request, wayland_socket)
    }

    pub fn launch_desktop(
        &self,
        request: DesktopLaunchRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        self.channel.send_launch_desktop(request, wayland_socket)
    }

    pub fn launch_flatpak(
        &self,
        request: FlatpakLaunchRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        self.channel.send_launch_flatpak(request, wayland_socket)
    }

    pub fn file_query(&self, query: FileQuery, response_socket: RawFd) -> io::Result<()> {
        self.channel.send_file_query(query, response_socket)
    }

    pub fn open_path(&self, request: OpenPathRequest, wayland_socket: RawFd) -> io::Result<()> {
        self.channel.send_open_path(request, wayland_socket)
    }

    pub fn open_path_with(
        &self,
        request: OpenPathWithRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        self.channel.send_open_path_with(request, wayland_socket)
    }

    pub fn open_path_using(
        &self,
        request: OpenPathUsingRequest,
        wayland_socket: RawFd,
    ) -> io::Result<()> {
        self.channel.send_open_path_using(request, wayland_socket)
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        self.channel.send_shutdown()
    }

    pub fn shutdown_and_wait(&mut self) -> io::Result<std::process::ExitStatus> {
        if let Err(error) = self.channel.send_shutdown() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            return Err(error);
        }
        self.child.wait()
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        self.child.try_wait()
    }
}

#[derive(Debug)]
pub enum ReceiveError {
    Io(io::Error),
    Protocol(ProtocolError),
}

impl From<io::Error> for ReceiveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ProtocolError> for ReceiveError {
    fn from(error: ProtocolError) -> Self {
        Self::Protocol(error)
    }
}

impl std::fmt::Display for ReceiveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Protocol(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ReceiveError {}

pub fn clear_close_on_exec(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl is called with a live descriptor and integer-only commands.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor remains owned by the caller; only FD_CLOEXEC changes.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn set_close_on_exec(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl is called with a live descriptor and integer-only commands.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor remains owned by the caller; only FD_CLOEXEC changes.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn owned_fd_from_argument(value: &OsStr) -> Result<OwnedFd, ProtocolError> {
    let value = value
        .to_str()
        .and_then(|value| value.parse::<RawFd>().ok())
        .filter(|value| *value >= 0)
        .ok_or(ProtocolError::MalformedRequest)?;
    // SAFETY: the process received ownership of this inherited descriptor by contract.
    Ok(unsafe { OwnedFd::from_raw_fd(value) })
}

fn send_record(
    socket: RawFd,
    request: SupervisorRequest,
    descriptor: Option<RawFd>,
) -> io::Result<()> {
    let payload = request.encode();
    let bytes = payload.as_bytes();
    let mut io_vector = libc::iovec {
        iov_base: bytes.as_ptr().cast_mut().cast(),
        iov_len: bytes.len(),
    };
    // One descriptor is the complete protocol maximum.
    let mut control = ControlBuffer([0_u8; 64]);
    let mut message: libc::msghdr = unsafe { mem::zeroed() };
    message.msg_iov = &mut io_vector;
    message.msg_iovlen = 1;
    if let Some(descriptor) = descriptor {
        // SAFETY: CMSG_SPACE is a pure size calculation for one RawFd payload.
        let control_length = unsafe { libc::CMSG_SPACE(mem::size_of::<RawFd>() as _) as usize };
        if control_length > control.0.len() {
            return Err(io::Error::other("descriptor control buffer is too small"));
        }
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = control_length as _;
        // SAFETY: message has a correctly sized and aligned-enough byte buffer for one cmsghdr
        // and one RawFd; all pointers remain live until sendmsg returns.
        unsafe {
            let header = libc::CMSG_FIRSTHDR(&message);
            if header.is_null() {
                return Err(io::Error::other("descriptor header could not be created"));
            }
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(mem::size_of::<RawFd>() as _) as _;
            libc::CMSG_DATA(header).cast::<RawFd>().write(descriptor);
        }
    }
    // SAFETY: msghdr references live payload/control buffers for the duration of the call.
    let sent = unsafe { libc::sendmsg(socket, &message, libc::MSG_NOSIGNAL) };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }
    if usize::try_from(sent).ok() != Some(bytes.len()) {
        return Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "incomplete Workspace supervisor record",
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
const RECEIVE_MESSAGE_FLAGS: libc::c_int = libc::MSG_CMSG_CLOEXEC;
#[cfg(not(target_os = "linux"))]
const RECEIVE_MESSAGE_FLAGS: libc::c_int = 0;

fn receive_record(socket: RawFd) -> Result<ReceivedRequest, ReceiveError> {
    let mut payload = [0_u8; MAX_MESSAGE_BYTES];
    let mut control = ControlBuffer([0_u8; 64]);
    let mut io_vector = libc::iovec {
        iov_base: payload.as_mut_ptr().cast(),
        iov_len: payload.len(),
    };
    let mut message: libc::msghdr = unsafe { mem::zeroed() };
    message.msg_iov = &mut io_vector;
    message.msg_iovlen = 1;
    message.msg_control = control.0.as_mut_ptr().cast();
    message.msg_controllen = control.0.len() as _;
    // SAFETY: msghdr references initialized writable buffers for the duration of recvmsg.
    let received = unsafe { libc::recvmsg(socket, &mut message, RECEIVE_MESSAGE_FLAGS) };
    if received < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let request = if message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0 {
        Err(ProtocolError::TruncatedMessage)
    } else {
        parse_request(&payload[..received as usize])
    }
    .inspect_err(|_| release_descriptors(&message))?;
    let descriptors = received_descriptors(&message)?;
    let (wayland_socket, response_socket) = match (&request, descriptors.as_slice()) {
        (
            SupervisorRequest::Launch(_)
            | SupervisorRequest::LaunchDesktop(_)
            | SupervisorRequest::LaunchFlatpak(_)
            | SupervisorRequest::OpenPath(_)
            | SupervisorRequest::OpenPathWith(_)
            | SupervisorRequest::OpenPathUsing(_),
            [descriptor],
        ) => {
            // SAFETY: SCM_RIGHTS delivered a new descriptor owned by this process.
            set_close_on_exec(*descriptor)?;
            (Some(unsafe { OwnedFd::from_raw_fd(*descriptor) }), None)
        }
        (SupervisorRequest::FileQuery(_), [descriptor]) => {
            // SAFETY: SCM_RIGHTS delivered a new descriptor owned by this process.
            set_close_on_exec(*descriptor)?;
            (None, Some(unsafe { OwnedFd::from_raw_fd(*descriptor) }))
        }
        (
            SupervisorRequest::Launch(_)
            | SupervisorRequest::LaunchDesktop(_)
            | SupervisorRequest::LaunchFlatpak(_)
            | SupervisorRequest::OpenPath(_)
            | SupervisorRequest::OpenPathWith(_)
            | SupervisorRequest::OpenPathUsing(_),
            [],
        ) => {
            return Err(ProtocolError::MissingWaylandSocket.into());
        }
        (SupervisorRequest::FileQuery(_), []) => {
            return Err(ProtocolError::MissingResponseSocket.into());
        }
        (SupervisorRequest::StartHostPortal | SupervisorRequest::Shutdown, []) => (None, None),
        (SupervisorRequest::StartHostPortal | SupervisorRequest::Shutdown, _) => {
            close_descriptors(&descriptors);
            return Err(ProtocolError::UnexpectedWaylandSocket.into());
        }
        (_, _) => {
            close_descriptors(&descriptors);
            return Err(ProtocolError::TooManyFileDescriptors.into());
        }
    };
    Ok(ReceivedRequest {
        request,
        wayland_socket,
        response_socket,
    })
}

fn received_descriptors(message: &libc::msghdr) -> Result<Vec<RawFd>, ProtocolError> {
    let mut descriptors = Vec::new();
    // SAFETY: message was initialized by recvmsg and its control buffer remains live.
    unsafe {
        let mut header = libc::CMSG_FIRSTHDR(message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                let header_length = control_message_length(&*header)?;
                let base_length = libc::CMSG_LEN(0) as usize;
                if header_length < base_length {
                    close_descriptors(&descriptors);
                    return Err(ProtocolError::TruncatedMessage);
                }
                let byte_length = header_length - base_length;
                if !byte_length.is_multiple_of(mem::size_of::<RawFd>()) {
                    close_descriptors(&descriptors);
                    return Err(ProtocolError::TruncatedMessage);
                }
                let count = byte_length / mem::size_of::<RawFd>();
                for index in 0..count {
                    descriptors.push(libc::CMSG_DATA(header).cast::<RawFd>().add(index).read());
                }
            }
            header = libc::CMSG_NXTHDR(message, header);
        }
    }
    if descriptors.len() > 1 {
        close_descriptors(&descriptors);
        return Err(ProtocolError::TooManyFileDescriptors);
    }
    Ok(descriptors)
}

#[allow(clippy::useless_conversion)]
fn control_message_length(header: &libc::cmsghdr) -> Result<usize, ProtocolError> {
    // cmsg_len is usize on Linux and a narrower unsigned integer on macOS.
    usize::try_from(header.cmsg_len).map_err(|_| ProtocolError::TruncatedMessage)
}

fn close_descriptors(descriptors: &[RawFd]) {
    for descriptor in descriptors {
        // SAFETY: descriptors came from SCM_RIGHTS and have not been transferred to OwnedFd.
        unsafe {
            libc::close(*descriptor);
        }
    }
}

fn parse_request(payload: &[u8]) -> Result<SupervisorRequest, ProtocolError> {
    let text = std::str::from_utf8(payload).map_err(|_| ProtocolError::InvalidUtf8)?;
    SupervisorRequest::parse(text)
}

fn release_descriptors(message: &libc::msghdr) {
    if let Ok(descriptors) = received_descriptors(message) {
        close_descriptors(&descriptors);
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, os::fd::AsRawFd};

    use super::*;

    #[test]
    fn flatpak_launch_roundtrips_and_rejects_untrusted_fields() {
        let request = FlatpakLaunchRequest::new(
            "user".into(),
            "app/org.gnome.TextEditor/aarch64/stable".into(),
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        let record = SupervisorRequest::LaunchFlatpak(request);
        assert_eq!(
            SupervisorRequest::parse(&record.clone().encode()).unwrap(),
            record
        );
        for (scope, reference) in [
            ("--command=sh", "app/org.example.App/aarch64/stable"),
            ("user", "app/org.example.App/aarch64/.."),
            ("user", "org.example.App"),
        ] {
            assert!(
                FlatpakLaunchRequest::new(
                    scope.into(),
                    reference.into(),
                    100,
                    ApplicationAppearance::Dark
                )
                .is_err()
            );
        }
    }

    #[test]
    fn launch_round_trip_transfers_exactly_one_owned_descriptor() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let file = File::open("/dev/null").unwrap();
        let request = LaunchRequest::new(
            ApplicationLaunch::Terminal,
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        sender.send_launch(request, file.as_raw_fd()).unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::Launch(request));
        assert!(received.wayland_socket.is_some());
        assert!(received.response_socket.is_none());
    }

    #[test]
    fn desktop_launch_round_trip_accepts_only_bounded_desktop_ids() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let file = File::open("/dev/null").unwrap();
        let request = DesktopLaunchRequest::new(
            "org.resf.Outpost.Stacks.desktop".to_owned(),
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        sender
            .send_launch_desktop(request.clone(), file.as_raw_fd())
            .unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::LaunchDesktop(request));
        assert!(received.wayland_socket.is_some());
        assert_eq!(
            DesktopLaunchRequest::new(
                "/bin/sh.desktop".to_owned(),
                100,
                ApplicationAppearance::Dark,
            ),
            Err(ProtocolError::UnknownApplication)
        );
    }

    #[test]
    fn host_portal_process_arrives_without_waiting() {
        let (compositor, supervisor) = SupervisorChannel::pair().unwrap();
        assert_eq!(compositor.receive_host_portal(), None);
        supervisor.send_host_portal(Some(41)).unwrap();
        supervisor.send_host_portal(None).unwrap();
        assert_eq!(compositor.receive_host_portal(), Some(41));
        assert_eq!(compositor.receive_host_portal(), Some(0));
        assert_eq!(compositor.receive_host_portal(), None);
        drop(supervisor);
        assert_eq!(compositor.receive_host_portal(), None);
    }

    #[test]
    fn host_portal_request_is_fixed_and_descriptor_free() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        send_record(sender.as_raw_fd(), SupervisorRequest::StartHostPortal, None).unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::StartHostPortal);
        assert!(received.wayland_socket.is_none() && received.response_socket.is_none());
        send_record(
            sender.as_raw_fd(),
            SupervisorRequest::StartHostPortal,
            Some(sender.as_raw_fd()),
        )
        .unwrap();
        assert!(matches!(
            receiver.receive(),
            Err(ReceiveError::Protocol(
                ProtocolError::UnexpectedWaylandSocket
            ))
        ));
        let record = SupervisorRequest::StartHostPortal.encode();
        assert!(SupervisorRequest::parse(&format!("{record} extra")).is_err());
    }

    #[test]
    fn shutdown_round_trip_has_no_descriptor() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        sender.send_shutdown().unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::Shutdown);
        assert!(received.wayland_socket.is_none());
        assert!(received.response_socket.is_none());
    }

    #[test]
    fn protocol_rejects_unknown_applications_versions_and_scales() {
        assert_eq!(
            SupervisorRequest::parse("v2 launch shell 100 dark"),
            Err(ProtocolError::UnknownApplication)
        );
        assert_eq!(
            SupervisorRequest::parse("v1 shutdown"),
            Err(ProtocolError::UnsupportedVersion)
        );
        assert_eq!(
            SupervisorRequest::parse("v2 launch terminal 200 dark"),
            Err(ProtocolError::InvalidScale)
        );
        assert_eq!(
            SupervisorRequest::parse("v2 launch terminal 100 sepia"),
            Err(ProtocolError::InvalidAppearance)
        );
    }

    #[test]
    fn application_protocol_is_an_enumeration_not_an_arbitrary_command() {
        for application in [
            ApplicationLaunch::Terminal,
            ApplicationLaunch::Browser,
            ApplicationLaunch::Files,
            ApplicationLaunch::TextEditor,
            ApplicationLaunch::Minesweeper,
            ApplicationLaunch::Pinball,
            ApplicationLaunch::Software,
        ] {
            let request =
                LaunchRequest::new(application, 100, ApplicationAppearance::Light).unwrap();
            assert_eq!(
                SupervisorRequest::parse(&SupervisorRequest::Launch(request).encode()),
                Ok(SupervisorRequest::Launch(request))
            );
        }
        assert_eq!(
            SupervisorRequest::parse("v2 launch /bin/sh 100 dark"),
            Err(ProtocolError::UnknownApplication)
        );
    }

    #[test]
    fn file_query_round_trip_transfers_only_the_response_socket() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let (response, _reader) = UnixStream::pair().unwrap();
        let query = FileQuery {
            kind: FileQueryKind::Search,
            value: b"quarterly report".to_vec(),
        };
        sender
            .send_file_query(query.clone(), response.as_raw_fd())
            .unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::FileQuery(query));
        assert!(received.wayland_socket.is_none());
        assert!(received.response_socket.is_some());
    }

    #[test]
    fn file_query_protocol_is_bounded_and_typed() {
        let query = FileQuery {
            kind: FileQueryKind::List,
            value: b"/home/outpost/Documents".to_vec(),
        };
        assert_eq!(
            SupervisorRequest::parse(&SupervisorRequest::FileQuery(query.clone()).encode()),
            Ok(SupervisorRequest::FileQuery(query))
        );
        assert_eq!(
            SupervisorRequest::parse("v2 files execute 2f"),
            Err(ProtocolError::UnknownFileQuery)
        );
        assert_eq!(
            SupervisorRequest::parse("v2 files list 0"),
            Err(ProtocolError::InvalidFileQuery)
        );
    }

    #[test]
    fn open_path_round_trip_transfers_only_the_wayland_socket() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let (wayland, _client) = UnixStream::pair().unwrap();
        let request = OpenPathRequest::new(
            b"/home/outpost/Documents/report.md".to_vec(),
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        sender
            .send_open_path(request.clone(), wayland.as_raw_fd())
            .unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::OpenPath(request));
        assert!(received.wayland_socket.is_some());
        assert!(received.response_socket.is_none());
    }

    #[test]
    fn open_path_with_round_trip_transfers_only_the_wayland_socket() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let (wayland, _client) = UnixStream::pair().unwrap();
        let request = OpenPathWithRequest::new(
            b"/home/outpost/Documents/report.md".to_vec(),
            ApplicationLaunch::TextEditor,
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        sender
            .send_open_path_with(request.clone(), wayland.as_raw_fd())
            .unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::OpenPathWith(request));
        assert!(received.wayland_socket.is_some());
        assert!(received.response_socket.is_none());
    }

    #[test]
    fn open_path_using_round_trip_transfers_the_compatible_application_id() {
        let (sender, receiver) = SupervisorChannel::pair().unwrap();
        let (wayland, _client) = UnixStream::pair().unwrap();
        let request = OpenPathUsingRequest::new(
            b"/home/outpost/Documents/report.md".to_vec(),
            "org.gnome.TextEditor.desktop".to_owned(),
            100,
            ApplicationAppearance::Dark,
        )
        .unwrap();
        sender
            .send_open_path_using(request.clone(), wayland.as_raw_fd())
            .unwrap();
        let received = receiver.receive().unwrap();
        assert_eq!(received.request, SupervisorRequest::OpenPathUsing(request));
        assert!(received.wayland_socket.is_some());
        assert!(received.response_socket.is_none());
    }

    #[test]
    fn open_path_using_rejects_unbounded_or_command_like_application_ids() {
        for application_id in ["", "../editor.desktop", "editor desktop", "editor;sh"] {
            assert_eq!(
                OpenPathUsingRequest::new(
                    b"/home/outpost/report.md".to_vec(),
                    application_id.to_owned(),
                    100,
                    ApplicationAppearance::Dark,
                ),
                Err(ProtocolError::InvalidFileQuery)
            );
        }
    }

    #[test]
    fn open_path_protocol_preserves_exact_bytes_and_rejects_empty_paths() {
        let request = SupervisorRequest::OpenPath(
            OpenPathRequest::new(
                b"/home/outpost/odd-\xff".to_vec(),
                115,
                ApplicationAppearance::Light,
            )
            .unwrap(),
        );
        assert_eq!(
            SupervisorRequest::parse(&request.clone().encode()),
            Ok(request)
        );
        assert_eq!(
            SupervisorRequest::parse("v2 open-path "),
            Err(ProtocolError::UnsupportedVersion)
        );
    }

    #[test]
    fn explicit_open_with_accepts_terminal_browser_and_editor() {
        for application in [
            ApplicationLaunch::Terminal,
            ApplicationLaunch::Browser,
            ApplicationLaunch::TextEditor,
        ] {
            let request = SupervisorRequest::OpenPathWith(
                OpenPathWithRequest::new(
                    b"/home/outpost/report.md".to_vec(),
                    application,
                    100,
                    ApplicationAppearance::Dark,
                )
                .unwrap(),
            );
            assert_eq!(
                SupervisorRequest::parse(&request.clone().encode()),
                Ok(request)
            );
        }
        assert!(
            OpenPathWithRequest::new(
                b"/home/outpost/report.md".to_vec(),
                ApplicationLaunch::Files,
                100,
                ApplicationAppearance::Dark,
            )
            .is_err()
        );
    }

    fn send_payload_with_descriptor(socket: RawFd, payload: &[u8], descriptor: RawFd) {
        let mut io_vector = libc::iovec {
            iov_base: payload.as_ptr().cast_mut().cast(),
            iov_len: payload.len(),
        };
        let mut control = ControlBuffer([0_u8; 64]);
        let mut message: libc::msghdr = unsafe { mem::zeroed() };
        message.msg_iov = &mut io_vector;
        message.msg_iovlen = 1;
        // SAFETY: CMSG_SPACE is a pure size calculation for one RawFd payload.
        let control_length = unsafe { libc::CMSG_SPACE(mem::size_of::<RawFd>() as _) as usize };
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = control_length as _;
        // SAFETY: control buffer is sized for one descriptor and lives through sendmsg.
        unsafe {
            let header = libc::CMSG_FIRSTHDR(&message);
            (*header).cmsg_level = libc::SOL_SOCKET;
            (*header).cmsg_type = libc::SCM_RIGHTS;
            (*header).cmsg_len = libc::CMSG_LEN(mem::size_of::<RawFd>() as _) as _;
            libc::CMSG_DATA(header).cast::<RawFd>().write(descriptor);
        }
        // SAFETY: msghdr references live payload/control buffers for the duration of the call.
        let sent = unsafe { libc::sendmsg(socket, &message, libc::MSG_NOSIGNAL) };
        assert_eq!(sent, payload.len() as _);
    }

    #[test]
    fn rejected_records_release_their_descriptor() {
        let oversized = vec![b' '; MAX_MESSAGE_BYTES + 1];
        for (payload, expected) in [
            (b"\xff\xfe broken".as_slice(), ProtocolError::InvalidUtf8),
            (
                b"v2 launch shell 100 dark".as_slice(),
                ProtocolError::UnknownApplication,
            ),
            (oversized.as_slice(), ProtocolError::TruncatedMessage),
        ] {
            let (sender, receiver) = SupervisorChannel::pair().unwrap();
            let (record, mut probe) = UnixStream::pair().unwrap();
            send_payload_with_descriptor(sender.as_raw_fd(), payload, record.as_raw_fd());
            drop(record);
            assert!(matches!(
                receiver.receive(),
                Err(ReceiveError::Protocol(rejected)) if rejected == expected
            ));
            probe
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut byte = [0_u8; 1];
            assert_eq!(probe.read(&mut byte).unwrap(), 0);
        }
    }
}
