use outpost_core::RailEdge;
mod clipboard;
mod cosmic;
mod desktop_gpu;
mod display_settings;
mod displays;
mod gestures;
mod hardware_cursor;
mod hardware_keys;
mod overview_keys;
mod surface_input;
#[cfg(test)]
use smithay::desktop::WindowSurfaceType;
mod touch;
mod window_process;
mod window_sizes;
use desktop_gpu::{DesktopBackend, DesktopGpu};
use outpost_platform::shortcuts::{
    Action as ShortcutAction, Binding as ShortcutBinding, Shortcuts,
};
mod screensaver;
mod screensaver_worker;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    env,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Write},
    net::Shutdown,
    os::fd::{AsRawFd, OwnedFd},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use clipboard::{
    ClipboardCache, ClipboardContext, ClipboardEntry, ClipboardRepresentation, MAX_ENTRY_BYTES,
};
use input::{Device as LibinputDevice, TapButtonMap};
use outpost_core::{
    FloatingPlacement, FocusPolicy, FrameId, FrameScheduler, LayoutMode, NewWindowPlacement,
    Point as CorePoint, Rect as CoreRect, SceneTarget, SurfaceId, View, ViewMode as CoreViewMode,
    WindowId, Workspace, WorkspaceId, overview_viewports,
};
use outpost_login_manager::{MAX_LOGIN_BACKGROUND_BYTES, write_login_background_request};
use outpost_platform::{
    ApplicationId as PlatformApplicationId, Capability, FolderShare, MachinePolicy, NetworkAccess,
    PermissionBroker, PortalDecision, PortalRequest, RequestState, RootAccess, ScreensaverKind,
    ScreensaverSettings, SealedWorkspacePolicy, SelinuxState, ShareAccess, WorkspaceCapability,
    WorkspaceId as PlatformWorkspaceId, WorkspacePolicy, WorkspaceProfile, discover_selinux,
    load_machine_policy,
};
use outpost_workspace::{
    ApplicationAppearance, ApplicationLaunch as SupervisorApplication, DesktopLaunchRequest,
    FlatpakLaunchRequest, LaunchRequest, OpenPathRequest, OpenPathUsingRequest,
    OpenPathWithRequest, WorkspaceSupervisor,
    file_service::{FileQuery, FileQueryKind, decode_hex},
};
use smithay::{
    backend::{
        allocator::Fourcc,
        drm::{self, DrmDeviceFd, DrmEvent},
        input::{
            AbsolutePositionEvent, Axis, AxisRelativeDirection, AxisSource, ButtonState, Event,
            InputEvent, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
            TouchEvent,
        },
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            Bind, Color32F, Frame, ImportAll, ImportMem, Offscreen, Renderer,
            element::texture::TextureRenderBuffer,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                solid::{SolidColorBuffer, SolidColorRenderElement},
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
                utils::CropRenderElement,
            },
            gles::GlesTexture,
            pixman::PixmanRenderer,
            utils::{draw_render_elements, on_commit_buffer_handler, with_renderer_surface_state},
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::primary_gpu,
    },
    delegate_compositor, delegate_data_device, delegate_fractional_scale, delegate_output,
    delegate_primary_selection, delegate_seat, delegate_shm, delegate_viewporter,
    delegate_xdg_shell,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy,
        find_popup_root_surface, utils::bbox_from_surface_tree,
    },
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::keysyms,
        pointer::{AxisFrame, CursorImageStatus, CursorImageSurfaceData},
    },
    output::{Mode as OutputMode, Output, PhysicalProperties, Scale as OutputScale, Subpixel},
    reexports::{
        calloop::{EventLoop, Interest, Mode, PostAction, generic::Generic},
        drm::{
            buffer::{Buffer, DrmFourcc},
            control::{self, Device as ControlDevice, ModeTypeFlags, connector, crtc},
        },
        input::Libinput,
        rustix::{
            fs::OFlags,
            io::{FdFlags, fcntl_setfd},
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Client, Display, DisplayHandle, Resource,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::{
                wl_buffer, wl_data_source::WlDataSource, wl_output, wl_seat, wl_surface::WlSurface,
            },
        },
    },
    utils::{
        DeviceFd, IsAlive, Logical, Physical, Point, Rectangle, SERIAL_COUNTER, Serial, Size,
        Transform,
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{
            CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes,
            TraversalAction, get_parent, with_states, with_surface_tree_downward,
        },
        fractional_scale::{self, FractionalScaleHandler, FractionalScaleManagerState},
        output::{OutputHandler, OutputManagerState},
        selection::{
            SelectionHandler, SelectionSource, SelectionTarget,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                clear_data_device_selection, request_data_device_client_selection,
                set_data_device_focus, set_data_device_selection,
            },
            primary_selection::{
                PrimarySelectionHandler, PrimarySelectionState, clear_primary_selection,
                set_primary_focus,
            },
        },
        shell::xdg::{
            PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler,
            XdgShellState, XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
    },
};

smithay::backend::renderer::element::render_elements! {
    WorkspaceRenderElement<R> where R: ImportAll;
    Surface=CropRenderElement<WaylandSurfaceRenderElement<R>>,
    Border=SolidColorRenderElement,
}

const METRICS_FILE: &str = "outpost-gate4-metrics";
const SHELL_SOCKET_FILE: &str = "outpost-shell-v1.sock";
const WINDOW_STATE_PREFIX: &str = "outpost-windows-v2-";
const WORKSPACE_POLICY_PREFIX: &str = "outpost-workspace-policy-v1-";
const WORKSPACE_AUDIT_FILE: &str = "outpost-workspace-audit-v1.log";
const MACHINE_POLICY_PATH: &str = "/etc/outpost/policy.conf";
const LEGACY_DEMO_PATHS: [&str; 3] = [
    "/run/user/1000/outpost-workload-pids",
    "/run/user/1000/outpost-live.html",
    "/run/user/1000/outpost-terminal-grid",
];
const CONTENT_FRAME_INTERVAL: Duration = Duration::from_millis(33);
const SCREENSAVER_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const SESSION_FADE_IN_DURATION: Duration = Duration::from_millis(600);
const REDUCED_MOTION_SESSION_FADE_IN_DURATION: Duration = Duration::from_millis(140);
const WINDOW_BUTTON_LAYOUT: &str = ":minimize,maximize,close";
const APPLICATION_FONT_NAME: &str = "Cantarell 10";
const APPLICATION_MONOSPACE_FONT_NAME: &str = "Monospace 10";
const DEFAULT_APPLICATION_SCALE_PERCENT: u16 = 100;
const APPLICATION_SCALE_STEPS: [u16; 3] = [85, 100, 115];
const ZOOM_STEPS: [u16; 7] = [100, 125, 150, 175, 200, 225, 250];
const SCREENSAVER_IDLE_STEPS: [u32; 6] = [60, 300, 600, 900, 1_800, 3_600];
const SCREENSAVER_LOCK_DELAY_STEPS: [u32; 4] = [0, 5, 30, 300];
const NOTIFICATION_TOAST_WIDTH: i32 = 304;
const NOTIFICATION_TOAST_HEIGHT: i32 = 68;
const NOTIFICATION_EXPANDED_WIDTH: i32 = 420;
const NOTIFICATION_EXPANDED_MIN_HEIGHT: i32 = 104;
const NOTIFICATION_TOAST_MARGIN: i32 = 14;
const NOTIFICATION_TOAST_GAP: i32 = 8;
const NOTIFICATION_CLOSE_SIZE: i32 = 28;
const MAX_VISIBLE_NOTIFICATIONS: usize = 4;
const OVERVIEW_RESOURCE_REFRESH_INTERVAL: Duration = Duration::from_secs(1);

fn load_optional_machine_policy(
    path: &Path,
    trusted_uid: u32,
) -> io::Result<(MachinePolicy, bool)> {
    match load_machine_policy(path, trusted_uid) {
        Ok(policy) => Ok((policy, true)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Ok((MachinePolicy::default(), false))
        }
        Err(error) => Err(error),
    }
}

fn parse_application_scale_percent(value: &str) -> Option<u16> {
    value
        .parse::<u16>()
        .ok()
        .filter(|value| APPLICATION_SCALE_STEPS.contains(value))
}

fn parse_enabled_state(value: &str) -> Option<bool> {
    match value {
        "enabled" => Some(true),
        "disabled" => Some(false),
        _ => None,
    }
}

fn parse_screensaver_idle_seconds(value: &str) -> Option<u32> {
    value
        .parse::<u32>()
        .ok()
        .filter(|seconds| SCREENSAVER_IDLE_STEPS.contains(seconds))
}

fn parse_screensaver_lock_delay(value: &str) -> Option<Option<u32>> {
    if value == "never" {
        return Some(None);
    }
    value
        .parse::<u32>()
        .ok()
        .filter(|seconds| SCREENSAVER_LOCK_DELAY_STEPS.contains(seconds))
        .map(Some)
}

fn application_scale_value(percent: u16) -> String {
    let whole = percent / 100;
    let fraction = percent % 100;
    if fraction == 0 {
        format!("{whole}.0")
    } else if fraction.is_multiple_of(10) {
        format!("{whole}.{}", fraction / 10)
    } else {
        format!("{whole}.{fraction:02}")
    }
}

fn firefox_user_js() -> String {
    format!(
        "{}\
         user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);\n\
         user_pref(\"widget.gtk.titlebar-button-layout\", \":minimize,maximize,close\");\n\
         user_pref(\"mousewheel.default.delta_multiplier_x\", 25);\n\
         user_pref(\"mousewheel.default.delta_multiplier_y\", 25);\n",
        outpost_tokens::FIREFOX_DISPLAY_PREFERENCES
    )
}

fn parse_zoom_percent(value: &str) -> Option<u16> {
    value
        .parse::<u16>()
        .ok()
        .filter(|value| ZOOM_STEPS.contains(value))
}

fn automatic_zoom_for_resolution(width: i32, height: i32) -> u16 {
    match width.max(height) {
        0..=1920 => 100,
        1921..=2560 => 125,
        2561..=3200 => 150,
        _ => 175,
    }
}

// Match Smithay’s xdg_output logical size. Truncating a fractional pixel can
// make GTK request a rail panel one pixel taller than our configure permits,
// causing it to dismiss the popup before attaching a buffer.
fn logical_coordinate(pixels: i32, zoom_percent: u16) -> i32 {
    (f64::from(pixels) / (f64::from(zoom_percent) / 100.0)).round() as i32
}

fn logical_output_size(size: Size<i32, Physical>, zoom_percent: u16) -> Size<i32, Physical> {
    (
        logical_coordinate(size.w, zoom_percent).max(1),
        logical_coordinate(size.h, zoom_percent).max(1),
    )
        .into()
}

fn window_state_path(workspace: usize) -> PathBuf {
    outpost_tokens::runtime_path(&format!("{WINDOW_STATE_PREFIX}{}", workspace + 1))
}

fn workspace_policy_state_path(workspace: usize) -> PathBuf {
    outpost_tokens::runtime_path(&format!("{WORKSPACE_POLICY_PREFIX}{}", workspace + 1))
}

fn window_icon_name(app_id: &str) -> &str {
    let normalized = app_id.to_ascii_lowercase();
    match normalized.as_str() {
        "org.resf.outpost.solitaire" => return "outpost-solitaire",
        "org.resf.outpost.pinball" => return "outpost-pinball",
        "org.resf.outpost.minesweeper" => return "outpost-minesweeper",
        "org.resf.outpost.editor" | "outpost.editor" => return "outpost-editor",
        "firefox" | "firefox-esr" => return "firefox",
        "ptyxis" => return "org.gnome.Ptyxis",
        "nautilus" => return "org.gnome.Nautilus",
        "texteditor" | "text-editor" => return "org.gnome.TextEditor",
        "software" => return "org.gnome.Software",
        _ => {}
    }
    if !app_id.is_empty()
        && app_id.len() <= 255
        && app_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b' ' | b'+'))
        && app_id.bytes().any(|c| c.is_ascii_alphanumeric())
    {
        // Keep the Wayland identity for the shell's desktop-entry lookup.
        app_id
    } else {
        "application-x-executable-symbolic"
    }
}

fn state_field(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '\t' | '\r' | '\n' => ' ',
            character => character,
        })
        .collect()
}

fn prepare_firefox_profile(
    profile: &Path,
    appearance: AppearanceMode,
    theme: outpost_tokens::Theme,
    accent: outpost_tokens::Accent,
) -> io::Result<()> {
    std::fs::create_dir_all(profile)?;
    std::fs::write(profile.join("user.js"), firefox_user_js())?;
    let chrome = profile.join("chrome");
    std::fs::create_dir_all(&chrome)?;
    std::fs::write(
        chrome.join("userChrome.css"),
        outpost_tokens::firefox_chrome_stylesheet_for_customization(
            match appearance {
                AppearanceMode::Dark => outpost_tokens::Appearance::Dark,
                AppearanceMode::Light => outpost_tokens::Appearance::Light,
            },
            theme,
            accent,
        ),
    )
}

fn install_gtk_theme() -> io::Result<()> {
    for appearance in [
        outpost_tokens::Appearance::Dark,
        outpost_tokens::Appearance::Light,
    ] {
        for theme in outpost_tokens::Theme::ALL {
            for accent in outpost_tokens::Accent::ALL {
                let theme_root = outpost_tokens::gtk_theme_data_dir().join("themes").join(
                    outpost_tokens::gtk_theme_name_for(appearance, theme, accent),
                );
                let stylesheet = outpost_tokens::gtk_theme_stylesheet_for_customization(
                    appearance, theme, accent,
                );
                outpost_tokens::write_gtk_theme(&theme_root, appearance, &stylesheet)?;
            }
        }
    }

    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/home/outpost".into()))
                .join(".config")
        });
    let gtk4_config = config_home.join("gtk-4.0");
    std::fs::create_dir_all(&gtk4_config)?;
    std::fs::write(
        gtk4_config.join("gtk.css"),
        outpost_tokens::gtk_user_stylesheet(),
    )?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AppearanceMode {
    #[default]
    Dark,
    Light,
}

impl AppearanceMode {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SessionAction {
    Lock,
    Logout,
    Restart,
    PowerOff,
}

impl SessionAction {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "lock" => Some(Self::Lock),
            "logout" => Some(Self::Logout),
            "restart" => Some(Self::Restart),
            "poweroff" => Some(Self::PowerOff),
            _ => None,
        }
    }

    /// The program and arguments. `loginctl` ends a session, but only
    /// `systemctl` has the restart and power off commands.
    fn command(self, session_id: Option<&OsStr>) -> io::Result<(&'static str, Vec<OsString>)> {
        match self {
            Self::Lock => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "screen locking is owned by the compositor",
            )),
            Self::Logout => {
                let session_id = session_id
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            "the graphical logind session ID is unavailable",
                        )
                    })?;
                Ok((
                    "loginctl",
                    vec![
                        OsString::from("terminate-session"),
                        session_id.to_os_string(),
                    ],
                ))
            }
            Self::Restart => Ok((
                "systemctl",
                vec!["reboot".into(), "--no-ask-password".into()],
            )),
            Self::PowerOff => Ok((
                "systemctl",
                vec!["poweroff".into(), "--no-ask-password".into()],
            )),
        }
    }
}

fn shell_command_capability(words: &[&str]) -> Option<WorkspaceCapability> {
    // Zoom and application text sizing are personal accessibility preferences,
    // not cosmetic theming; neither machine nor Workspace policy may block them.
    match words {
        [
            "v1",
            "appearance"
            | "theme"
            | "accent"
            | "rail-edge"
            | "rail-size"
            | "workspace-background"
            | "overview-background",
            ..,
        ] => Some(WorkspaceCapability::Theming),
        ["v1", "session-action", "restart" | "poweroff"]
        | ["v1", "overview-action", "restart" | "power-off"] => {
            Some(WorkspaceCapability::PowerActions)
        }
        [
            "v1",
            "idle-setting",
            "sleep-mode" | "sleep-ac-seconds" | "sleep-battery-seconds" | "display-sleep-seconds",
            _,
        ] => Some(WorkspaceCapability::PowerActions),
        ["v1", "idle-setting", ..] => Some(WorkspaceCapability::Keybindings),
        ["v1", "shortcut" | "shortcut-record", ..] => Some(WorkspaceCapability::Keybindings),
        _ => None,
    }
}

const fn workspace_capability_backend_available(capability: WorkspaceCapability) -> bool {
    outpost_platform::workspace_os_capability_control(capability).is_some()
        || matches!(capability, WorkspaceCapability::SoftwareUpdate)
}

fn spawn_session_action(action: SessionAction) -> io::Result<Child> {
    let session_id = env::var_os("XDG_SESSION_ID");
    let (program, arguments) = action.command(session_id.as_deref())?;
    Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The session goes on when the system refuses an action, so finished commands
/// have to be collected.
fn collect_session_commands(commands: &mut Vec<(SessionAction, Child)>) {
    commands.retain_mut(|(action, command)| match command.try_wait() {
        Ok(None) => true,
        Ok(Some(status)) => {
            if !status.success() {
                tracing::warn!(?action, %status, "the power action failed");
            }
            false
        }
        Err(error) => {
            tracing::warn!(?action, ?error, "could not inspect the power action");
            false
        }
    });
}

/// Tells logind the lock state.
fn report_locked_hint(locked: bool) {
    static LOCKED: AtomicBool = AtomicBool::new(false);
    static ORDER: Mutex<()> = Mutex::new(());
    LOCKED.store(locked, Ordering::SeqCst);
    let report = || {
        send_latest(&LOCKED, &ORDER, |locked| {
            if let Err(error) = hardware_keys::run(
                "busctl",
                &[
                    "--system",
                    "--timeout=2",
                    "call",
                    "org.freedesktop.login1",
                    "/org/freedesktop/login1/session/self",
                    "org.freedesktop.login1.Session",
                    "SetLockedHint",
                    "b",
                    &locked.to_string(),
                ],
            ) {
                tracing::warn!(%error, locked, "could not report the lock state to logind");
            }
        });
    };
    if let Err(error) = spawn_background("outpost-locked-hint", report) {
        tracing::warn!(%error, "could not start the lock state report");
    }
}

/// Sends the state of this moment, one call after the other, so that a delayed report cannot undo a newer one.
fn send_latest(state: &AtomicBool, order: &Mutex<()>, send: impl FnOnce(bool)) {
    let _order = order.lock().unwrap_or_else(PoisonError::into_inner);
    send(state.load(Ordering::SeqCst));
}

// Without this logind powers the computer off at once. The lock ends with the
// compositor, also after a crash: `cat` ends when the write end closes. The
// write end and the helper live together, because logind blocks the power key
// only while `cat` reads. In greeter mode nothing is held: the power key stays
// with logind, so a short press powers the machine off at the login screen.
// Nothing lets go of the lock on another console: logind ignores the lock of a
// session that is not in front, so the key works there as before.
struct PowerKeyInhibitor {
    _write_end: UnixStream,
    child: Child,
}

fn hold_power_key_inhibitor() -> io::Result<PowerKeyInhibitor> {
    let (write_end, read_end) = UnixStream::pair()?;
    let child = Command::new("systemd-inhibit")
        .args([
            "--what=handle-power-key",
            "--who=Outpost",
            "--why=Short press opens the Outpost power dialog",
            "--mode=block",
            "cat",
        ])
        .stdin(Stdio::from(OwnedFd::from(read_end)))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(PowerKeyInhibitor {
        _write_end: write_end,
        child,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ScrollSpeed {
    Slow,
    #[default]
    Standard,
    Fast,
}

impl ScrollSpeed {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "slow" => Some(Self::Slow),
            "standard" => Some(Self::Standard),
            "fast" => Some(Self::Fast),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Standard => "standard",
            Self::Fast => "fast",
        }
    }

    const fn multiplier(self) -> f64 {
        match self {
            Self::Slow => 0.20,
            Self::Standard => 0.35,
            Self::Fast => 0.60,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NotificationLocation {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl NotificationLocation {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NotificationDuration {
    Short,
    #[default]
    Standard,
    Long,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ClockFormat {
    TwelveHour,
    #[default]
    TwentyFourHour,
}

impl ClockFormat {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "12-hour" => Some(Self::TwelveHour),
            "24-hour" => Some(Self::TwentyFourHour),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::TwelveHour => "12-hour",
            Self::TwentyFourHour => "24-hour",
        }
    }
}

impl NotificationDuration {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "short" => Some(Self::Short),
            "standard" => Some(Self::Standard),
            "long" => Some(Self::Long),
            _ => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Standard => "standard",
            Self::Long => "long",
        }
    }

    const fn value(self) -> Duration {
        match self {
            Self::Short => Duration::from_secs(3),
            Self::Standard => Duration::from_secs(5),
            Self::Long => Duration::from_secs(10),
        }
    }
}

const fn libinput_natural_scroll_enabled(natural_scroll: bool) -> bool {
    natural_scroll
}

fn configure_touchpad_tapping(device: &mut LibinputDevice) {
    if device.config_tap_finger_count() == 0 {
        return;
    }
    // Preserve traditional Linux selection paste: one/two/three fingers
    // produce left/right/middle clicks. Libinput performs gesture recognition.
    if let Err(error) = device.config_tap_set_button_map(TapButtonMap::LeftRightMiddle) {
        tracing::warn!(
            ?error,
            device = device.name(),
            "could not configure tap buttons"
        );
    }
    if let Err(error) = device.config_tap_set_enabled(true) {
        tracing::warn!(
            ?error,
            device = device.name(),
            "could not enable touchpad tapping"
        );
    }
}

const WHEEL_NOTCH_PIXELS: f64 = 30.0;
const WHEEL_MAX_PENDING_PIXELS: f64 = 36.0;
const WHEEL_ANIMATION_FRAMES: u8 = 6;
const WHEEL_ANIMATION_INTERVAL: Duration = Duration::from_millis(12);
const WHEEL_DECELERATION_WEIGHTS: [f64; WHEEL_ANIMATION_FRAMES as usize] =
    [30.0, 24.0, 18.0, 13.0, 9.0, 6.0];

#[derive(Clone, Copy, Debug)]
struct WheelAnimation {
    horizontal_remaining: f64,
    vertical_remaining: f64,
    frames_remaining: u8,
    next_frame_at: Instant,
    time: u32,
    horizontal_direction: AxisRelativeDirection,
    vertical_direction: AxisRelativeDirection,
}

impl WheelAnimation {
    fn merge(&mut self, horizontal: f64, vertical: f64, time: u32) {
        self.horizontal_remaining = bounded_wheel_distance(self.horizontal_remaining, horizontal);
        self.vertical_remaining = bounded_wheel_distance(self.vertical_remaining, vertical);
        self.frames_remaining = WHEEL_ANIMATION_FRAMES;
        self.time = time;
    }

    fn next_frame(&mut self, now: Instant) -> Option<(AxisFrame, bool)> {
        if now < self.next_frame_at || self.frames_remaining == 0 {
            return None;
        }
        let weight_index = usize::from(WHEEL_ANIMATION_FRAMES - self.frames_remaining);
        let remaining_weight = WHEEL_DECELERATION_WEIGHTS[weight_index..]
            .iter()
            .sum::<f64>();
        let weight = WHEEL_DECELERATION_WEIGHTS[weight_index] / remaining_weight;
        let horizontal = self.horizontal_remaining * weight;
        let vertical = self.vertical_remaining * weight;
        self.horizontal_remaining -= horizontal;
        self.vertical_remaining -= vertical;
        self.frames_remaining -= 1;
        let done = self.frames_remaining == 0;
        let mut frame = AxisFrame::new(self.time)
            .source(AxisSource::Continuous)
            .relative_direction(Axis::Horizontal, self.horizontal_direction)
            .relative_direction(Axis::Vertical, self.vertical_direction);
        if horizontal != 0.0 {
            frame = frame.value(Axis::Horizontal, horizontal);
            if done {
                frame = frame.stop(Axis::Horizontal);
            }
        }
        if vertical != 0.0 {
            frame = frame.value(Axis::Vertical, vertical);
            if done {
                frame = frame.stop(Axis::Vertical);
            }
        }
        self.next_frame_at += WHEEL_ANIMATION_INTERVAL;
        self.time = self
            .time
            .saturating_add(WHEEL_ANIMATION_INTERVAL.as_millis() as u32);
        Some((frame, done))
    }
}

fn bounded_wheel_distance(current: f64, added: f64) -> f64 {
    (current + added).clamp(-WHEEL_MAX_PENDING_PIXELS, WHEEL_MAX_PENDING_PIXELS)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Preferences {
    persisted: outpost_platform::config::Baseline,
    idle: outpost_platform::idle::Settings,
    shortcuts: Shortcuts,
    appearance: AppearanceMode,
    theme: outpost_tokens::Theme,
    accent: outpost_tokens::Accent,
    workspace_backgrounds: Vec<String>,
    workspace_appearances: Vec<Option<AppearanceMode>>,
    workspace_rails: Vec<(RailEdge, i32)>,
    workspace_rail_labels: Vec<bool>,
    workspace_window_sizes: Vec<window_sizes::WindowSizes>,
    overview_background: String,
    application_scale_percent: u16,
    reduced_motion: bool,
    screensaver: ScreensaverKind,
    screensaver_separate: bool,
    screensaver_random: bool,
    screensaver_pool: BTreeSet<ScreensaverKind>,
    screensaver_idle_seconds: u32,
    screensaver_lock_delay_seconds: Option<u32>,
    high_contrast: bool,
    scroll_speed: ScrollSpeed,
    natural_scroll: bool,
    notification_location: NotificationLocation,
    notification_duration: NotificationDuration,
    clock_format: ClockFormat,
    favorite_applications: Vec<String>,
    zoom_percent: u16,
    zoom_output: Option<(i32, i32)>,
    active_workspaces: Vec<bool>,
    layouts: Vec<LayoutMode>,
    focus: Vec<FocusPolicy>,
    placements: Vec<NewWindowPlacement>,
    workspace_profiles: Vec<WorkspaceProfile>,
    workspace_names: Vec<String>,
    workspace_root_access: Vec<RootAccess>,
    workspace_network_access: Vec<NetworkAccess>,
    workspace_disabled_capabilities: Vec<BTreeSet<WorkspaceCapability>>,
    workspace_shares: Vec<Vec<FolderShare>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            persisted: outpost_platform::config::Baseline::default(),
            idle: outpost_platform::idle::Settings::default(),
            shortcuts: Shortcuts::default(),
            appearance: AppearanceMode::Dark,
            theme: outpost_tokens::Theme::Horizon,
            accent: outpost_tokens::Accent::Amber,
            workspace_backgrounds: vec!["default".to_owned()],
            workspace_appearances: vec![None],
            workspace_rails: vec![(RailEdge::Bottom, outpost_tokens::RAIL_WIDTH)],
            workspace_rail_labels: vec![false],
            workspace_window_sizes: vec![window_sizes::WindowSizes::default()],
            overview_background: "aurora-fold".to_owned(),
            application_scale_percent: DEFAULT_APPLICATION_SCALE_PERCENT,
            reduced_motion: false,
            screensaver: ScreensaverKind::OrbitGarden,
            screensaver_separate: false,
            screensaver_random: false,
            screensaver_pool: [ScreensaverKind::OrbitGarden].into_iter().collect(),
            screensaver_idle_seconds: 300,
            screensaver_lock_delay_seconds: Some(30),
            high_contrast: false,
            scroll_speed: ScrollSpeed::Standard,
            natural_scroll: true,
            notification_location: NotificationLocation::TopRight,
            notification_duration: NotificationDuration::Standard,
            clock_format: ClockFormat::TwentyFourHour,
            favorite_applications: vec![
                "browser".to_owned(),
                "terminal".to_owned(),
                "text-editor".to_owned(),
            ],
            zoom_percent: 100,
            zoom_output: None,
            active_workspaces: vec![true],
            layouts: vec![LayoutMode::Floating],
            focus: vec![FocusPolicy::Pointer],
            placements: vec![NewWindowPlacement::Efficient],
            workspace_profiles: vec![WorkspaceProfile::HostAccess],
            workspace_names: vec![default_workspace_name(0)],
            workspace_root_access: vec![RootAccess::Blocked],
            workspace_network_access: vec![NetworkAccess::Enabled],
            workspace_disabled_capabilities: vec![BTreeSet::new()],
            workspace_shares: vec![Vec::new()],
        }
    }
}

const MAX_WORKSPACE_TITLE_CHARS: usize = 48;
const MAX_WORKSPACE_TITLE_BYTES: usize = 192;

fn default_workspace_name(index: usize) -> String {
    format!("Workspace {}", index + 1)
}

fn normalize_workspace_title(value: &str, index: usize) -> String {
    let title = value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_WORKSPACE_TITLE_CHARS)
        .collect::<String>();
    if title.is_empty() {
        default_workspace_name(index)
    } else {
        title
    }
}

fn is_favorite_application_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 280
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn parse_favorite_applications(value: &str) -> Vec<String> {
    let mut applications = Vec::new();
    for application in value.split(',').map(str::trim) {
        if is_favorite_application_id(application)
            && !applications
                .iter()
                .any(|candidate| candidate == application)
        {
            applications.push(application.to_owned());
        }
    }
    applications
}

fn valid_background_selection(value: &str) -> bool {
    value == "default"
        || outpost_tokens::background(value).is_some()
        || value
            .strip_prefix("imported:")
            .is_some_and(outpost_tokens::valid_imported_background_name)
}

fn choose_workspace_background(
    selections: &[String],
    active: &[bool],
    new_index: usize,
    entropy: u64,
) -> String {
    let used = selections
        .iter()
        .zip(active.iter())
        .enumerate()
        .filter(|(index, (_, active))| *index != new_index && **active)
        .map(|(_, (selection, _))| selection.as_str())
        .collect::<HashSet<_>>();
    let unused = outpost_tokens::BACKGROUNDS
        .iter()
        .filter(|background| background.default_eligible && !used.contains(background.id))
        .collect::<Vec<_>>();
    let choices = if unused.is_empty() {
        outpost_tokens::BACKGROUNDS
            .iter()
            .filter(|background| background.default_eligible)
            .collect::<Vec<_>>()
    } else {
        unused
    };
    choices
        .get((entropy as usize) % choices.len())
        .map(|background| background.id.to_owned())
        .unwrap_or_else(|| "default".to_owned())
}

impl Preferences {
    fn appearance_for(&self, workspace: usize) -> AppearanceMode {
        self.workspace_appearances
            .get(workspace)
            .copied()
            .flatten()
            .unwrap_or(self.appearance)
    }
    fn theme_for(&self, _workspace: usize) -> outpost_tokens::Theme {
        outpost_tokens::Theme::default()
    }
    fn accent_for(&self, _workspace: usize) -> outpost_tokens::Accent {
        outpost_tokens::Accent::default()
    }
    fn palette_tint(
        &self,
        _workspace: usize,
        tint: outpost_tokens::WorkspaceTint,
    ) -> Option<outpost_tokens::WorkspaceTint> {
        Some(tint)
    }

    fn fresh(entropy: u64) -> Self {
        let mut preferences = Self::default();
        // First-run Host Access should behave like a normal desktop. Keep the
        // parser's conservative fallback so existing profiles are not elevated.
        preferences.workspace_root_access[0] = RootAccess::Allowed;
        preferences.workspace_backgrounds[0] = choose_workspace_background(
            &preferences.workspace_backgrounds,
            &preferences.active_workspaces,
            0,
            entropy,
        );
        preferences
    }

    fn parse(contents: &str) -> Self {
        let mut preferences = Self {
            idle: outpost_platform::idle::Settings::parse(contents),
            shortcuts: Shortcuts::parse(contents),
            ..Self::default()
        };
        let mut has_screensaver_pool = false;
        for line in contents.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "appearance" => {
                    if let Some(mode) = AppearanceMode::parse(value.trim()) {
                        preferences.appearance = mode;
                    }
                }
                "theme" => {
                    if let Some(theme) = outpost_tokens::Theme::parse(value.trim()) {
                        preferences.theme = theme;
                    }
                }
                "accent" => {
                    if let Some(accent) = outpost_tokens::Accent::parse(value.trim()) {
                        preferences.accent = accent;
                    }
                }
                "workspace-background" => {
                    if valid_background_selection(value.trim()) {
                        preferences
                            .workspace_backgrounds
                            .fill(value.trim().to_owned());
                    }
                }
                "overview-background" => {
                    if valid_background_selection(value.trim()) {
                        preferences.overview_background = value.trim().to_owned();
                    }
                }
                "application-scale-percent" => {
                    if let Some(percent) = parse_application_scale_percent(value.trim()) {
                        preferences.application_scale_percent = percent;
                    }
                }
                "reduced-motion" => match value.trim() {
                    "enabled" => preferences.reduced_motion = true,
                    "disabled" => preferences.reduced_motion = false,
                    _ => {}
                },
                "screensaver" => {
                    if let Some(screensaver) = ScreensaverKind::parse(value.trim()) {
                        preferences.screensaver = screensaver;
                    }
                }
                "screensaver-layout" => {
                    preferences.screensaver_separate = value.trim() == "separate"
                }
                "screensaver-random" => {
                    preferences.screensaver_random = value.trim() == "enabled";
                }
                "screensaver-pool" => {
                    let pool: BTreeSet<_> = value
                        .trim()
                        .split(',')
                        .filter_map(ScreensaverKind::parse)
                        .collect();
                    if !pool.is_empty() {
                        preferences.screensaver_pool = pool;
                        has_screensaver_pool = true;
                    }
                }
                "screensaver-idle-seconds" => {
                    if let Some(seconds) = parse_screensaver_idle_seconds(value.trim()) {
                        preferences.screensaver_idle_seconds = seconds;
                    }
                }
                "screensaver-lock-delay-seconds" => {
                    if let Some(delay) = parse_screensaver_lock_delay(value.trim()) {
                        preferences.screensaver_lock_delay_seconds = delay;
                    }
                }
                "high-contrast" => match value.trim() {
                    "enabled" => preferences.high_contrast = true,
                    "disabled" => preferences.high_contrast = false,
                    _ => {}
                },
                "scroll-speed" => {
                    if let Some(speed) = ScrollSpeed::parse(value.trim()) {
                        preferences.scroll_speed = speed;
                    }
                }
                "natural-scroll" => match value.trim() {
                    "enabled" => preferences.natural_scroll = true,
                    "disabled" => preferences.natural_scroll = false,
                    _ => {}
                },
                "notification-location" => {
                    if let Some(location) = NotificationLocation::parse(value.trim()) {
                        preferences.notification_location = location;
                    }
                }
                "notification-duration" => {
                    if let Some(duration) = NotificationDuration::parse(value.trim()) {
                        preferences.notification_duration = duration;
                    }
                }
                "clock-format" => {
                    if let Some(format) = ClockFormat::parse(value.trim()) {
                        preferences.clock_format = format;
                    }
                }
                "favorite-applications" => {
                    preferences.favorite_applications = parse_favorite_applications(value.trim());
                }
                "zoom-percent" => {
                    if let Some(percent) = parse_zoom_percent(value.trim()) {
                        preferences.zoom_percent = percent;
                    }
                }
                "zoom-output" => {
                    preferences.zoom_output =
                        value.trim().split_once('x').and_then(|(width, height)| {
                            Some((width.parse::<i32>().ok()?, height.parse::<i32>().ok()?))
                        });
                }
                _ => preferences.parse_workspace_preference(key.trim(), value.trim()),
            }
        }
        if !has_screensaver_pool {
            preferences.screensaver_pool = [preferences.screensaver].into_iter().collect();
        }
        if !preferences.active_workspaces.iter().any(|active| *active) {
            preferences.active_workspaces[0] = true;
        }
        *preferences.persisted.0.borrow_mut() = preferences.serialize();
        preferences
    }

    fn set_screensaver_included(
        &mut self,
        kind: ScreensaverKind,
        enabled: bool,
        policy: &MachinePolicy,
    ) -> Result<(), String> {
        if !policy.screensaver_allowed(kind) {
            return Err("That screensaver is disabled by administrator policy.".into());
        }
        let mut pool: BTreeSet<_> = if self.screensaver_random {
            self.screensaver_pool
                .iter()
                .copied()
                .filter(|kind| policy.screensaver_allowed(*kind))
                .collect()
        } else {
            [self.choose_screensaver(policy, 0)].into_iter().collect()
        };
        if enabled {
            pool.insert(kind);
        } else {
            pool.remove(&kind);
        }
        if pool.is_empty() {
            return Err("Keep at least one screensaver selected.".into());
        }
        self.screensaver_random = pool.len() > 1;
        if pool.len() == 1 {
            self.screensaver = *pool.first().unwrap();
        }
        self.screensaver_pool = pool;
        Ok(())
    }

    fn set_random_screensaver(
        &mut self,
        enabled: bool,
        policy: &MachinePolicy,
    ) -> Result<(), String> {
        if enabled && !self.screensaver_random {
            let current = self.choose_screensaver(policy, 0);
            self.screensaver_pool = [current].into_iter().collect();
        }
        if enabled
            && !self
                .screensaver_pool
                .iter()
                .any(|kind| policy.screensaver_allowed(*kind))
        {
            return Err("Select at least one permitted screensaver.".into());
        }
        self.screensaver_random = enabled;
        Ok(())
    }

    fn choose_screensaver(&self, policy: &MachinePolicy, sample: u64) -> ScreensaverKind {
        let candidates: Vec<_> = self
            .screensaver_pool
            .iter()
            .copied()
            .filter(|kind| policy.screensaver_allowed(*kind))
            .collect();
        if self.screensaver_random && !candidates.is_empty() {
            candidates[(sample % candidates.len() as u64) as usize]
        } else {
            policy
                .restrict_screensaver(ScreensaverSettings {
                    kind: self.screensaver,
                    idle_seconds: self.screensaver_idle_seconds,
                    lock_delay_seconds: self.screensaver_lock_delay_seconds,
                })
                .kind
        }
    }

    fn serialize(&self) -> String {
        let mut contents = format!(
            "version=1\nappearance={}\ntheme={}\naccent={}\nworkspace-background={}\noverview-background={}\napplication-scale-percent={}\nreduced-motion={}\nscreensaver={}\nscreensaver-idle-seconds={}\nscreensaver-lock-delay-seconds={}\nhigh-contrast={}\nscroll-speed={}\nnatural-scroll={}\nnotification-location={}\nnotification-duration={}\nclock-format={}\nfavorite-applications={}\nzoom-percent={}\nzoom-output={}x{}\nworkspace-count={}\n",
            self.appearance.label(),
            self.theme.id(),
            self.accent.id(),
            self.workspace_backgrounds
                .first()
                .map(String::as_str)
                .unwrap_or("default"),
            self.overview_background,
            self.application_scale_percent,
            if self.reduced_motion {
                "enabled"
            } else {
                "disabled"
            },
            self.screensaver.label(),
            self.screensaver_idle_seconds,
            self.screensaver_lock_delay_seconds
                .map_or_else(|| "never".to_owned(), |seconds| seconds.to_string()),
            if self.high_contrast {
                "enabled"
            } else {
                "disabled"
            },
            self.scroll_speed.label(),
            if self.natural_scroll {
                "enabled"
            } else {
                "disabled"
            },
            self.notification_location.label(),
            self.notification_duration.label(),
            self.clock_format.label(),
            self.favorite_applications.join(","),
            self.zoom_percent,
            self.zoom_output.unwrap_or((0, 0)).0,
            self.zoom_output.unwrap_or((0, 0)).1,
            self.layouts.len(),
        );
        contents.push_str(&self.shortcuts.serialize());
        contents.push_str(&self.idle.serialize());
        contents.push_str(&format!(
            "screensaver-layout={}\nscreensaver-random={}\nscreensaver-pool={}\n",
            if self.screensaver_separate {
                "separate"
            } else {
                "span"
            },
            if self.screensaver_random {
                "enabled"
            } else {
                "disabled"
            },
            self.screensaver_pool
                .iter()
                .map(|kind| kind.label())
                .collect::<Vec<_>>()
                .join(",")
        ));
        for index in 0..self.layouts.len() {
            let (edge, size) = self
                .workspace_rails
                .get(index)
                .copied()
                .unwrap_or((RailEdge::Bottom, outpost_tokens::RAIL_WIDTH));
            contents.push_str(&format!(
                "workspace.{}.rail-edge={}\nworkspace.{}.rail-size={}\nworkspace.{}.rail-items={}\n",
                index + 1,
                edge.label(),
                index + 1,
                size,
                index + 1,
                if self.workspace_rail_labels.get(index).copied().unwrap_or(false) { "labels" } else { "icons" }
            ));
            if let Some(sizes) = self.workspace_window_sizes.get(index) {
                for (app, (width, height)) in sizes.entries() {
                    contents.push_str(&format!(
                        "workspace.{}.window-size.{}={},{}\n",
                        index + 1,
                        encode_hex_text(app),
                        width,
                        height
                    ));
                }
            }
            if let Some(mode) = self.workspace_appearances.get(index).copied().flatten() {
                contents.push_str(&format!(
                    "workspace.{}.appearance={}\n",
                    index + 1,
                    mode.label()
                ));
            }
            contents.push_str(&format!(
                "workspace.{}.active={}\nworkspace.{}.name={}\nworkspace.{}.background={}\nworkspace.{}.layout={}\nworkspace.{}.focus={}\nworkspace.{}.placement={}\nworkspace.{}.profile={}\nworkspace.{}.root={}\nworkspace.{}.network={}\n",
                index + 1,
                if self.active_workspaces[index] {
                    "enabled"
                } else {
                    "disabled"
                },
                index + 1,
                encode_hex_bytes(self.workspace_names[index].as_bytes()),
                index + 1,
                self.workspace_backgrounds[index],
                index + 1,
                layout_mode_label(self.layouts[index]),
                index + 1,
                focus_policy_label(self.focus[index]),
                index + 1,
                new_window_placement_label(self.placements[index]),
                index + 1,
                self.workspace_profiles[index].label(),
                index + 1,
                self.workspace_root_access[index].label(),
                index + 1,
                self.workspace_network_access[index].label(),
            ));
            for capability in &self.workspace_disabled_capabilities[index] {
                contents.push_str(&format!(
                    "workspace.{}.disabled-capability={}\n",
                    index + 1,
                    capability.label(),
                ));
            }
            for share in &self.workspace_shares[index] {
                contents.push_str(&format!(
                    "workspace.{}.share={}:{}:{}:{}\n",
                    index + 1,
                    share.id(),
                    share.access().label(),
                    encode_hex_bytes(share.host_path().as_os_str().as_bytes()),
                    encode_hex_bytes(share.workspace_path().as_os_str().as_bytes()),
                ));
            }
        }
        contents
    }

    fn ensure_workspace_count(&mut self, count: usize) {
        if count <= self.layouts.len() {
            return;
        }
        self.active_workspaces.resize(count, true);
        self.layouts.resize(count, LayoutMode::Floating);
        self.focus.resize(count, FocusPolicy::Pointer);
        self.placements.resize(count, NewWindowPlacement::Efficient);
        let fallback = self
            .workspace_backgrounds
            .first()
            .cloned()
            .unwrap_or_else(|| "default".to_owned());
        self.workspace_backgrounds.resize(count, fallback);
        self.workspace_appearances.resize(count, None);
        self.workspace_rails
            .resize(count, (RailEdge::Bottom, outpost_tokens::RAIL_WIDTH));
        self.workspace_rail_labels.resize(count, false);
        self.workspace_window_sizes
            .resize_with(count, Default::default);
        self.workspace_profiles
            .resize(count, WorkspaceProfile::HostAccess);
        while self.workspace_names.len() < count {
            self.workspace_names
                .push(default_workspace_name(self.workspace_names.len()));
        }
        self.workspace_root_access
            .resize(count, RootAccess::Blocked);
        self.workspace_network_access
            .resize(count, NetworkAccess::Enabled);
        self.workspace_disabled_capabilities
            .resize_with(count, BTreeSet::new);
        self.workspace_shares.resize_with(count, Vec::new);
    }

    fn set_workspace_count(&mut self, count: usize) {
        let count = count.max(1);
        self.active_workspaces.resize(count, true);
        self.layouts.resize(count, LayoutMode::Floating);
        self.focus.resize(count, FocusPolicy::Pointer);
        self.placements.resize(count, NewWindowPlacement::Efficient);
        let fallback = self
            .workspace_backgrounds
            .first()
            .cloned()
            .unwrap_or_else(|| "default".to_owned());
        self.workspace_backgrounds.resize(count, fallback);
        self.workspace_appearances.resize(count, None);
        self.workspace_rails
            .resize(count, (RailEdge::Bottom, outpost_tokens::RAIL_WIDTH));
        self.workspace_rail_labels.resize(count, false);
        self.workspace_window_sizes
            .resize_with(count, Default::default);
        self.workspace_profiles
            .resize(count, WorkspaceProfile::HostAccess);
        self.workspace_names.truncate(count);
        while self.workspace_names.len() < count {
            self.workspace_names
                .push(default_workspace_name(self.workspace_names.len()));
        }
        self.workspace_root_access
            .resize(count, RootAccess::Blocked);
        self.workspace_network_access
            .resize(count, NetworkAccess::Enabled);
        self.workspace_disabled_capabilities
            .resize_with(count, BTreeSet::new);
        self.workspace_shares.resize_with(count, Vec::new);
    }

    fn parse_workspace_preference(&mut self, key: &str, value: &str) {
        if key == "workspace-count" {
            if let Ok(count) = value.parse::<usize>() {
                self.set_workspace_count(count);
            }
            return;
        }
        let Some(rest) = key.strip_prefix("workspace.") else {
            return;
        };
        let Some((number, field)) = rest.split_once('.') else {
            return;
        };
        let Some(index) = number
            .parse::<usize>()
            .ok()
            .and_then(|number| number.checked_sub(1))
        else {
            return;
        };
        self.ensure_workspace_count(index + 1);
        if let Some(app) = field.strip_prefix("window-size.") {
            if let Some(app) = decode_hex_text(app, window_sizes::MAX_APP_ID_BYTES)
                && let Some((width, height)) = value.split_once(',')
                && let (Ok(width), Ok(height)) = (width.parse(), height.parse())
            {
                self.workspace_window_sizes[index].insert(&app, (width, height));
            }
            return;
        }
        match field {
            "rail-items" => match value {
                "labels" => self.workspace_rail_labels[index] = true,
                "icons" => self.workspace_rail_labels[index] = false,
                _ => {}
            },
            "rail-edge" => {
                if let Some(edge) = RailEdge::parse(value) {
                    self.workspace_rails[index].0 = edge;
                }
            }
            "rail-size" => {
                if let Some(size) = value
                    .parse::<i32>()
                    .ok()
                    .and_then(outpost_tokens::saved_rail_width)
                {
                    self.workspace_rails[index].1 = size;
                }
            }
            "appearance" => self.workspace_appearances[index] = AppearanceMode::parse(value),
            "active" => match value {
                "enabled" => self.active_workspaces[index] = true,
                "disabled" => self.active_workspaces[index] = false,
                _ => {}
            },
            "name" => {
                if let Some(name) = decode_hex_text(value, MAX_WORKSPACE_TITLE_BYTES) {
                    self.workspace_names[index] = normalize_workspace_title(&name, index);
                }
            }
            "background" => {
                if valid_background_selection(value) {
                    self.workspace_backgrounds[index] = value.to_owned();
                }
            }
            "layout" => {
                if let Some(mode) = parse_layout_mode(value) {
                    self.layouts[index] = mode;
                }
            }
            "focus" => {
                if let Some(policy) = parse_focus_policy(value) {
                    self.focus[index] = policy;
                }
            }
            "placement" => {
                if let Some(placement) = parse_new_window_placement(value) {
                    self.placements[index] = placement;
                }
            }
            "profile" => {
                if let Some(profile) = WorkspaceProfile::parse(value) {
                    self.workspace_profiles[index] = profile;
                }
            }
            "root" => match value {
                "blocked" => self.workspace_root_access[index] = RootAccess::Blocked,
                "allowed" => self.workspace_root_access[index] = RootAccess::Allowed,
                _ => {}
            },
            "network" => match value {
                "disabled" => self.workspace_network_access[index] = NetworkAccess::Disabled,
                "enabled" => self.workspace_network_access[index] = NetworkAccess::Enabled,
                _ => {}
            },
            "disabled-capability" => {
                if let Some(capability) = WorkspaceCapability::parse(value) {
                    self.workspace_disabled_capabilities[index].insert(capability);
                }
            }
            "share" => {
                if let Some(share) = parse_workspace_share(value) {
                    self.workspace_shares[index].push(share);
                }
            }
            _ => {}
        }
    }

    fn parse_config(contents: &str) -> io::Result<Self> {
        for line in contents.lines() {
            if let Some((key, value)) = line.split_once('=')
                && (key == "overview-background" || key == "background" || key.ends_with(".background"))
                && !valid_background_selection(value.trim())
            {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Configured background is not available"));
            }
        }
        Ok(Self::parse(contents))
    }

    fn load(path: &Path) -> io::Result<Self> {
        let initial = env::var("OUTPOST_INITIAL_OVERVIEW_BACKGROUND")
            .ok()
            .filter(|id| outpost_tokens::background(id).is_some())
            .or_else(outpost_tokens::initial_background);
        Self::load_with_initial_background(path, initial)
    }

    fn load_with_initial_background(path: &Path, initial: Option<String>) -> io::Result<Self> {
        if path.extension().is_some_and(|ext| ext == "toml") {
            outpost_platform::config::migrate_user(path)?;
            if path.exists() {
                return Self::parse_config(&outpost_platform::config::effective_legacy(path)?);
            }
            let mut fresh = Self::fresh(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64,
            );
            if let Some(background) = initial {
                fresh.overview_background = background;
            }
            outpost_platform::config::edit(path, false, |doc| {
                *doc = outpost_platform::config::Document::from_legacy(&fresh.serialize());
                Ok(())
            })?;
            return Self::parse_config(&outpost_platform::config::effective_legacy(path)?);
        }
        match std::fs::read_to_string(path) {
            Ok(contents) => Ok(Self::parse(&contents)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let entropy = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                let mut preferences = Self::fresh(entropy);
                if let Some(background) = initial {
                    preferences.overview_background = background;
                }
                Ok(preferences)
            }
            Err(error) => Err(error),
        }
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        if path.extension().is_some_and(|ext| ext == "toml") {
            let current = self.serialize();
            outpost_platform::config::save_legacy(path, &self.persisted.0.borrow(), &current)?;
            *self.persisted.0.borrow_mut() = current;
            return Ok(());
        }
        let Some(directory) = path.parent() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Outpost preferences path has no parent",
            ));
        };
        std::fs::create_dir_all(directory)?;
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, self.serialize())?;
        std::fs::rename(temporary, path)
    }
}

fn preferences_path() -> PathBuf {
    outpost_platform::config::user_path()
}

fn clipboard_cache_path() -> PathBuf {
    if let Some(cache_home) = std::env::var_os("XDG_CACHE_HOME") {
        return PathBuf::from(cache_home).join("outpost/clipboard-v1");
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/home/outpost".into()))
        .join(".cache/outpost/clipboard-v1")
}

#[cfg(target_os = "linux")]
fn peer_process_id(stream: &UnixStream) -> io::Result<u32> {
    let mut credentials = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: getsockopt writes at most `length` bytes into the correctly sized
    // ucred storage, and the stream owns a valid Unix socket file descriptor.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            credentials.as_mut_ptr().cast(),
            &mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize != std::mem::size_of::<libc::ucred>() {
        return Err(io::Error::other("incomplete shell peer credentials"));
    }
    // SAFETY: a successful SO_PEERCRED call initialized the complete ucred.
    let credentials = unsafe { credentials.assume_init() };
    u32::try_from(credentials.pid).map_err(|_| io::Error::other("invalid shell peer process"))
}

fn activation_environment(socket_name: &OsStr) -> Vec<String> {
    vec![
        format!("WAYLAND_DISPLAY={}", socket_name.to_string_lossy()),
        "XDG_CURRENT_DESKTOP=Outpost".to_owned(),
        "XDG_SESSION_DESKTOP=outpost".to_owned(),
        "XDG_SESSION_TYPE=wayland".to_owned(),
    ]
}

fn refresh_portal_services(environment: Vec<String>) -> io::Result<()> {
    let status = Command::new("systemctl")
        .args(["--user", "set-environment"])
        .args(&environment)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "systemd user environment update exited with {status}"
        )));
    }

    for unit in [
        "xdg-desktop-portal-gtk.service",
        "xdg-desktop-portal.service",
    ] {
        let _ = Command::new("systemctl")
            .args(["--user", "reset-failed", unit])
            .status();
    }
    let status = Command::new("systemctl")
        .args(["--user", "try-restart", "xdg-desktop-portal.service"])
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "portal service refresh exited with {status}"
        )));
    }
    Ok(())
}

fn spawn_background(name: &str, task: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(task)
        .map(|_| ())
}

fn publish_activation_environment(socket_name: &OsStr) -> io::Result<()> {
    let environment = activation_environment(socket_name);
    spawn_background("outpost-portal-refresh", move || {
        if let Err(error) = refresh_portal_services(environment) {
            tracing::warn!(?error, "could not publish the Outpost portal environment");
        }
    })
}

fn should_publish_portal_environment(greeter_mode: bool) -> bool {
    !greeter_mode
}

fn desktop_setting_values(
    mode: AppearanceMode,
) -> (&'static str, &'static str, &'static str, &'static str) {
    match mode {
        AppearanceMode::Dark => (
            "prefer-dark",
            outpost_tokens::GTK_THEME_NAME,
            "dark",
            "dark",
        ),
        AppearanceMode::Light => (
            "default",
            outpost_tokens::GTK_THEME_LIGHT_NAME,
            "light",
            "light",
        ),
    }
}

fn set_gsetting(schema: &str, key: &str, value: &str) -> io::Result<()> {
    let status = Command::new("gsettings")
        .args(["set", schema, key, value])
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", outpost_tokens::runtime_dir().display()),
        )
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "gsettings rejected {schema} {key}={value}"
        )))
    }
}

fn publish_desktop_settings(
    mode: AppearanceMode,
    application_scale_percent: u16,
    theme: outpost_tokens::Theme,
    accent: outpost_tokens::Accent,
) -> io::Result<()> {
    let (color_scheme, _, ptyxis_style, text_editor_style) = desktop_setting_values(mode);
    let gtk_theme = outpost_tokens::gtk_theme_name_for(
        match mode {
            AppearanceMode::Dark => outpost_tokens::Appearance::Dark,
            AppearanceMode::Light => outpost_tokens::Appearance::Light,
        },
        theme,
        accent,
    );
    let application_scale = application_scale_value(application_scale_percent);
    for (schema, key, value) in [
        ("org.gnome.desktop.interface", "color-scheme", color_scheme),
        // GNOME 50 disables this by default; Outpost supports selection paste.
        (
            "org.gnome.desktop.interface",
            "gtk-enable-primary-paste",
            "true",
        ),
        (
            "org.gnome.desktop.interface",
            "font-name",
            APPLICATION_FONT_NAME,
        ),
        (
            "org.gnome.desktop.interface",
            "monospace-font-name",
            APPLICATION_MONOSPACE_FONT_NAME,
        ),
        (
            "org.gnome.desktop.interface",
            "text-scaling-factor",
            application_scale.as_str(),
        ),
        (
            "org.gnome.desktop.wm.preferences",
            "button-layout",
            WINDOW_BUTTON_LAYOUT,
        ),
    ] {
        set_gsetting(schema, key, value)?;
    }
    set_gsetting("org.gnome.desktop.interface", "gtk-theme", &gtk_theme)?;
    for (schema, key, value) in [
        ("org.gnome.Ptyxis", "interface-style", ptyxis_style),
        ("org.gnome.TextEditor", "style-variant", text_editor_style),
    ] {
        if let Err(error) = set_gsetting(schema, key, value) {
            tracing::warn!(
                ?error,
                schema,
                key,
                "optional application appearance is unavailable"
            );
        }
    }
    Ok(())
}

fn publish_accessibility_settings(reduced_motion: bool, high_contrast: bool) -> io::Result<()> {
    set_gsetting(
        "org.gnome.desktop.interface",
        "enable-animations",
        if reduced_motion { "false" } else { "true" },
    )?;
    set_gsetting(
        "org.gnome.desktop.a11y.interface",
        "high-contrast",
        if high_contrast { "true" } else { "false" },
    )
}

fn configure_gtk_theme(command: &mut Command) {
    command.env("GTK_USE_PORTAL", "1");
    command.env(
        "XDG_DATA_DIRS",
        format!(
            "{}:/usr/local/share:/usr/share",
            outpost_tokens::gtk_theme_data_dir().display()
        ),
    );
}

fn workspace_tint_path(workspace: usize) -> PathBuf {
    outpost_tokens::runtime_path(&format!("outpost-workspace-{}.tint", workspace + 1))
}

fn publish_workspace_tint(workspace: usize, tint: outpost_tokens::WorkspaceTint) -> io::Result<()> {
    publish_shell_tint(workspace_tint_path(workspace), tint)
}

fn publish_shell_tint(path: PathBuf, tint: outpost_tokens::WorkspaceTint) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, format!("{}\n", tint.label()))?;
    fs::rename(temporary, path)
}

fn workspace_gtk_theme_name(workspace: usize) -> String {
    format!("Outpost-Workspace-{}", workspace + 1)
}

fn install_workspace_gtk_theme(
    workspace: usize,
    preferences: &Preferences,
    tint: outpost_tokens::WorkspaceTint,
) -> io::Result<String> {
    let name = workspace_gtk_theme_name(workspace);
    let appearance = match preferences.appearance_for(workspace) {
        AppearanceMode::Dark => outpost_tokens::Appearance::Dark,
        AppearanceMode::Light => outpost_tokens::Appearance::Light,
    };
    let stylesheet = outpost_tokens::gtk_theme_stylesheet_for_workspace(
        appearance,
        preferences.theme_for(workspace),
        preferences.accent_for(workspace),
        preferences.palette_tint(workspace, tint),
    );
    let root = outpost_tokens::gtk_theme_data_dir()
        .join("themes")
        .join(&name);
    outpost_tokens::write_gtk_theme(&root, appearance, &stylesheet)?;
    Ok(name)
}

fn create_workspace_buffers(
    physical_size: Size<i32, Physical>,
    index: usize,
    background: &str,
    login: bool,
) -> Result<WorkspaceBuffers, Box<dyn std::error::Error>> {
    Ok(WorkspaceBuffers {
        gpu: None,
        framebuffer: MemoryRenderBuffer::new(
            Fourcc::Xrgb8888,
            (physical_size.w, physical_size.h),
            1,
            Transform::Normal,
            None,
        ),
        wallpaper: if login {
            MemoryRenderBuffer::from_slice(
                &vec![0; physical_size.w as usize * physical_size.h as usize * 4],
                Fourcc::Xrgb8888,
                (physical_size.w, physical_size.h),
                1,
                Transform::Normal,
                None,
            )
        } else {
            create_workspace_wallpaper(physical_size, index, background)?
        },
        tint: if login {
            outpost_tokens::WorkspaceTint(0, 0, 0)
        } else {
            workspace_tint(background)
        },
    })
}

fn spawn_workspace_shell(
    workspace: usize,
    wayland_display: &OsStr,
    preferences: &Preferences,
    effective_screensaver: ScreensaverSettings,
    machine_policy: &MachinePolicy,
    legacy_lock_idle_seconds: Option<u32>,
) -> io::Result<std::process::Child> {
    workspace_shell_command(
        workspace,
        wayland_display,
        preferences,
        effective_screensaver,
        machine_policy,
        legacy_lock_idle_seconds,
    )?
    .spawn()
}

fn workspace_shell_command(
    workspace: usize,
    wayland_display: &OsStr,
    preferences: &Preferences,
    effective_screensaver: ScreensaverSettings,
    machine_policy: &MachinePolicy,
    legacy_lock_idle_seconds: Option<u32>,
) -> io::Result<Command> {
    let index = workspace.saturating_sub(1);
    let tint = workspace_tint(
        preferences
            .workspace_backgrounds
            .get(index)
            .map(String::as_str)
            .unwrap_or("default"),
    );
    if workspace > 0 {
        publish_workspace_tint(index, tint)?;
    }
    let mut shell_command = Command::new("outpost-shell");
    let allowed_screensavers = ScreensaverKind::ALL
        .into_iter()
        .filter(|screensaver| machine_policy.screensaver_allowed(*screensaver))
        .map(ScreensaverKind::label)
        .collect::<Vec<_>>()
        .join(",");
    shell_command
        .arg(if workspace == 0 {
            "--overview".to_owned()
        } else {
            workspace.to_string()
        })
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env(
            "OUTPOST_APPEARANCE",
            if workspace == 0 {
                preferences.appearance
            } else {
                preferences.appearance_for(index)
            }
            .label(),
        )
        .env(
            "OUTPOST_THEME",
            if workspace == 0 {
                preferences.theme
            } else {
                preferences.theme_for(index)
            }
            .id(),
        )
        .env(
            "OUTPOST_ACCENT",
            if workspace == 0 {
                preferences.accent
            } else {
                preferences.accent_for(index)
            }
            .id(),
        )
        .env(
            "OUTPOST_WORKSPACE_TINT",
            if workspace == 0 {
                None
            } else {
                preferences.palette_tint(index, tint)
            }
            .map(|v| v.label())
            .unwrap_or_default(),
        )
        .env(
            "OUTPOST_WORKSPACE_BACKGROUND",
            preferences
                .workspace_backgrounds
                .get(index)
                .map(String::as_str)
                .unwrap_or("default"),
        )
        .env(
            "OUTPOST_OVERVIEW_BACKGROUND",
            &preferences.overview_background,
        )
        .env(
            "OUTPOST_APPLICATION_SCALE_PERCENT",
            preferences.application_scale_percent.to_string(),
        )
        .env(
            "OUTPOST_REDUCED_MOTION",
            if preferences.reduced_motion {
                "enabled"
            } else {
                "disabled"
            },
        )
        .env("OUTPOST_SCREENSAVER", effective_screensaver.kind.label())
        .env(
            "OUTPOST_SCREENSAVER_IDLE_SECONDS",
            effective_screensaver.idle_seconds.to_string(),
        )
        .env(
            "OUTPOST_SCREENSAVER_LOCK_DELAY_SECONDS",
            effective_screensaver
                .lock_delay_seconds
                .map_or_else(|| "never".to_owned(), |seconds| seconds.to_string()),
        )
        .env("OUTPOST_ALLOWED_SCREENSAVERS", allowed_screensavers)
        .env(
            "OUTPOST_SCREENSAVER_SELECTION_LOCKED",
            if machine_policy.screensaver_allowed(preferences.screensaver) {
                "no"
            } else {
                "yes"
            },
        )
        .env(
            "OUTPOST_SCREENSAVER_IDLE_LOCKED",
            if machine_policy.maximum_screensaver_idle_seconds().is_some()
                || legacy_lock_idle_seconds.is_some()
            {
                "yes"
            } else {
                "no"
            },
        )
        .env(
            "OUTPOST_SCREENSAVER_LOCK_DELAY_LOCKED",
            if machine_policy.require_screen_lock()
                || machine_policy
                    .maximum_screensaver_lock_delay_seconds()
                    .is_some()
                || legacy_lock_idle_seconds.is_some()
            {
                "yes"
            } else {
                "no"
            },
        )
        .env(
            "OUTPOST_HIGH_CONTRAST",
            if preferences.high_contrast {
                "enabled"
            } else {
                "disabled"
            },
        )
        .env("OUTPOST_SCROLL_SPEED", preferences.scroll_speed.label())
        .env(
            "OUTPOST_NATURAL_SCROLL",
            if preferences.natural_scroll {
                "enabled"
            } else {
                "disabled"
            },
        )
        .env(
            "OUTPOST_NOTIFICATION_LOCATION",
            preferences.notification_location.label(),
        )
        .env(
            "OUTPOST_NOTIFICATION_DURATION",
            preferences.notification_duration.label(),
        )
        .env("OUTPOST_CLOCK_FORMAT", preferences.clock_format.label())
        .env(
            "OUTPOST_LAYOUT",
            layout_mode_label(preferences.layouts[index]),
        )
        .env(
            "OUTPOST_FOCUS",
            focus_policy_label(preferences.focus[index]),
        )
        .env(
            "OUTPOST_PLACEMENT",
            new_window_placement_label(preferences.placements[index]),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    configure_gtk_theme(&mut shell_command);
    Ok(shell_command)
}

fn spawn_greeter(wayland_display: &OsStr) -> io::Result<std::process::Child> {
    let sessions =
        env::var_os("OUTPOST_LOGIN_SESSIONS").unwrap_or_else(|| OsString::from("outpost:Outpost"));
    let default_session =
        env::var_os("OUTPOST_LOGIN_DEFAULT_SESSION").unwrap_or_else(|| OsString::from("outpost"));
    let mut command = Command::new("outpost-greeter");
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env("OUTPOST_LOGIN_SESSIONS", sessions)
        .env("OUTPOST_LOGIN_DEFAULT_SESSION", default_session)
        .env("GTK_USE_PORTAL", "0");
    if let Some(background) = env::var_os("OUTPOST_LOGIN_BACKGROUND") {
        command.env("OUTPOST_LOGIN_BACKGROUND", background);
    }
    if env::var_os("OUTPOST_LOGIN_BACKGROUND_LOCKED").is_some() {
        command.env("OUTPOST_LOGIN_BACKGROUND_LOCKED", "1");
    }
    command.spawn()
}

fn spawn_session_locker(wayland_display: &OsStr) -> io::Result<std::process::Child> {
    let username = env::var("LOGNAME")
        .or_else(|_| env::var("USER"))
        .map_err(|_| io::Error::other("the authenticated username is unavailable"))?;
    let session = env::var("XDG_SESSION_DESKTOP").unwrap_or_else(|_| "outpost".to_owned());
    let mut command = Command::new("outpost-greeter");
    command
        .env("WAYLAND_DISPLAY", wayland_display)
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env("OUTPOST_LOGIN_LOCK", "1")
        .env("OUTPOST_LOGIN_LOCK_USER", username)
        .env("OUTPOST_LOGIN_SESSIONS", format!("{session}:Outpost"))
        .env("OUTPOST_LOGIN_DEFAULT_SESSION", session)
        .env("GTK_USE_PORTAL", "0");
    configure_gtk_theme(&mut command);
    command.spawn()
}

fn overview_card_border(hovered: bool) -> (outpost_tokens::Color, f64) {
    if hovered {
        (outpost_tokens::ACCENT, 3.0)
    } else {
        (outpost_tokens::ACCENT_SUBTLE, 1.5)
    }
}

const WINDOW_BORDER_WIDTH: i32 = 1;
const SNAP_PREVIEW_BORDER_WIDTH: i32 = 3;
const SNAP_PREVIEW_DURATION: Duration = Duration::from_millis(160);
const OVERVIEW_HOVER_FADE_DURATION: Duration = Duration::from_millis(180);
const OVERVIEW_ENTER_DURATION: Duration = Duration::from_millis(180);
const OVERVIEW_EXIT_DURATION: Duration = Duration::from_millis(160);
const REDUCED_MOTION_VIEW_DURATION: Duration = Duration::from_millis(80);
const OVERVIEW_HOVER_SCRIM_ALPHA: f64 = 0.46;
const FLOATING_RESIZE_MARGIN: i32 = 10;
const FLOATING_TOP_SNAP_MARGIN: i32 = 16;
const FLOATING_SIDE_SNAP_MARGIN: i32 = 24;
const OVERVIEW_CARD_INSET: i32 = 3;
const DEFAULT_FLOATING_WIDTH: i32 = 912;
const DEFAULT_FLOATING_HEIGHT: i32 = 600;
const DEFAULT_FLOATING_MARGIN: i32 = 32;

fn default_floating_rect(work_area: CoreRect) -> CoreRect {
    let width = DEFAULT_FLOATING_WIDTH.min(
        work_area
            .width
            .saturating_sub(DEFAULT_FLOATING_MARGIN * 2)
            .max(1),
    );
    let height = DEFAULT_FLOATING_HEIGHT.min(
        work_area
            .height
            .saturating_sub(DEFAULT_FLOATING_MARGIN * 2)
            .max(1),
    );
    CoreRect::new(
        work_area.x + (work_area.width - width) / 2,
        work_area.y + (work_area.height - height) / 2,
        width,
        height,
    )
}

fn configure_client_window(
    state: &mut smithay::wayland::shell::xdg::ToplevelState,
    geometry: CoreRect,
    placement: FloatingPlacement,
    fullscreen: bool,
) {
    // Activation is owned by seat focus, not geometry configuration.
    for tiled in [
        xdg_toplevel::State::TiledTop,
        xdg_toplevel::State::TiledRight,
        xdg_toplevel::State::TiledBottom,
        xdg_toplevel::State::TiledLeft,
    ] {
        state.states.unset(tiled);
    }
    state.states.unset(xdg_toplevel::State::Maximized);
    state.states.unset(xdg_toplevel::State::Fullscreen);
    if fullscreen {
        state.states.set(xdg_toplevel::State::Fullscreen);
        state.size = Some((geometry.width, geometry.height).into());
        return;
    }
    match placement {
        FloatingPlacement::Maximized => {
            state.states.set(xdg_toplevel::State::Maximized);
        }
        FloatingPlacement::TopLeftQuarter => {
            state.states.set(xdg_toplevel::State::TiledTop);
            state.states.set(xdg_toplevel::State::TiledLeft);
        }
        FloatingPlacement::TopRightQuarter => {
            state.states.set(xdg_toplevel::State::TiledTop);
            state.states.set(xdg_toplevel::State::TiledRight);
        }
        FloatingPlacement::LeftHalf => {
            state.states.set(xdg_toplevel::State::TiledTop);
            state.states.set(xdg_toplevel::State::TiledBottom);
            state.states.set(xdg_toplevel::State::TiledLeft);
        }
        FloatingPlacement::RightHalf => {
            state.states.set(xdg_toplevel::State::TiledTop);
            state.states.set(xdg_toplevel::State::TiledRight);
            state.states.set(xdg_toplevel::State::TiledBottom);
        }
        FloatingPlacement::Normal => {}
    }
    state.size = Some((geometry.width, geometry.height).into());
}

/// The size limits of a client are 0 where it sets none. A dialog that gets less
/// than its minimum draws past its frame, where nobody can reach its buttons.
fn parented_dialog_rect(work_area: CoreRect, min: (i32, i32), max: (i32, i32)) -> CoreRect {
    let fit = |preferred: i32, min: i32, max: i32, available: i32| {
        let limited = if max > 0 {
            preferred.min(max)
        } else {
            preferred
        };
        limited.max(min).min(available).max(1)
    };
    let width = fit(work_area.width * 3 / 5, min.0, max.0, work_area.width);
    let height = fit(work_area.height / 2, min.1, max.1, work_area.height);
    CoreRect::new(
        work_area.x + (work_area.width - width) / 2,
        work_area.y + (work_area.height - height) / 2,
        width,
        height,
    )
}

fn exact_toplevel_size(surface: &WlSurface) -> Option<(i32, i32)> {
    with_states(surface, |states| {
        let cached = *states.cached_state.get::<SurfaceCachedState>().current();
        (cached.min_size.w > 0 && cached.min_size.h > 0 && cached.min_size == cached.max_size)
            .then_some((cached.min_size.w, cached.min_size.h))
    })
}

fn centered_fixed_geometry(current: CoreRect, size: (i32, i32), bounds: CoreRect) -> CoreRect {
    clamp_exact_geometry_within(
        CoreRect::new(
            current.x + (current.width - size.0) / 2,
            current.y + (current.height - size.1) / 2,
            size.0,
            size.1,
        ),
        bounds,
    )
}

fn clamp_exact_geometry_within(geometry: CoreRect, bounds: CoreRect) -> CoreRect {
    let max_x = bounds.right().saturating_sub(geometry.width).max(bounds.x);
    let max_y = bounds
        .bottom()
        .saturating_sub(geometry.height)
        .max(bounds.y);
    CoreRect::new(
        geometry.x.clamp(bounds.x, max_x),
        geometry.y.clamp(bounds.y, max_y),
        geometry.width,
        geometry.height,
    )
}

fn fixed_floating_placement_geometry(
    work_area: CoreRect,
    size: (i32, i32),
    placement: FloatingPlacement,
) -> CoreRect {
    let x_centered = work_area.x + (work_area.width - size.0) / 2;
    let x_right = work_area.right().saturating_sub(size.0);
    let y_centered = work_area.y + (work_area.height - size.1) / 2;
    let (x, y) = match placement {
        FloatingPlacement::Normal | FloatingPlacement::Maximized => (x_centered, work_area.y),
        FloatingPlacement::TopLeftQuarter => (work_area.x, work_area.y),
        FloatingPlacement::TopRightQuarter => (x_right, work_area.y),
        FloatingPlacement::LeftHalf => (work_area.x, y_centered),
        FloatingPlacement::RightHalf => (x_right, y_centered),
    };
    clamp_exact_geometry_within(CoreRect::new(x, y, size.0, size.1), work_area)
}

fn snap_target_geometry(
    work_area: CoreRect,
    placement: FloatingPlacement,
    fixed_size: Option<(i32, i32)>,
) -> CoreRect {
    fixed_size.map_or_else(
        || floating_placement_geometry(work_area, placement),
        |size| fixed_floating_placement_geometry(work_area, size, placement),
    )
}
const OVERVIEW_HOVER_GLOW_SPREAD: i32 = 24;

fn overview_hover_glow_alpha(spread: i32) -> f64 {
    let range = f64::from(OVERVIEW_HOVER_GLOW_SPREAD - 2);
    let proximity =
        f64::from(OVERVIEW_HOVER_GLOW_SPREAD - spread.clamp(2, OVERVIEW_HOVER_GLOW_SPREAD)) / range;
    0.003 + 0.037 * proximity * proximity
}

fn window_border_rects(geometry: CoreRect) -> [CoreRect; 4] {
    border_rects(geometry, WINDOW_BORDER_WIDTH)
}

fn border_rects(geometry: CoreRect, thickness: i32) -> [CoreRect; 4] {
    let width = thickness.min(geometry.width.max(1));
    let height = thickness.min(geometry.height.max(1));
    [
        CoreRect::new(geometry.x, geometry.y, geometry.width, height),
        CoreRect::new(
            geometry.x,
            geometry.y + geometry.height - height,
            geometry.width,
            height,
        ),
        CoreRect::new(geometry.x, geometry.y, width, geometry.height),
        CoreRect::new(
            geometry.x + geometry.width - width,
            geometry.y,
            width,
            geometry.height,
        ),
    ]
}

fn preview_dims_target(preview: Option<WindowId>, target: SceneTarget) -> bool {
    match (preview, target) {
        (Some(preview), SceneTarget::Client(window))
        | (Some(preview), SceneTarget::Popup { owner: window, .. }) => preview != window,
        _ => false,
    }
}

fn window_border_color(focused: bool, palette: outpost_tokens::Palette) -> outpost_tokens::Color {
    if focused {
        palette.focus
    } else {
        outpost_tokens::Color(
            palette.text_muted.0,
            palette.text_muted.1,
            palette.text_muted.2,
            100,
        )
    }
}

fn window_border_elements(
    geometry: CoreRect,
    scale: f64,
    focused: bool,
    palette: outpost_tokens::Palette,
) -> Vec<SolidColorRenderElement> {
    let color = window_border_color(focused, palette).as_srgba_f32();
    window_border_rects(geometry)
        .into_iter()
        .map(|rect| {
            let physical = smithay_rect(rect).to_physical_precise_round(scale);
            let buffer = SolidColorBuffer::new((physical.size.w, physical.size.h), color);
            SolidColorRenderElement::from_buffer(&buffer, physical.loc, 1.0, 1.0, Kind::Unspecified)
        })
        .collect()
}

fn snap_preview_border_elements(
    geometry: CoreRect,
    scale: f64,
    palette: outpost_tokens::Palette,
) -> Vec<SolidColorRenderElement> {
    let color = palette.focus.as_srgba_f32();
    border_rects(geometry, SNAP_PREVIEW_BORDER_WIDTH)
        .into_iter()
        .map(|rect| {
            let physical = smithay_rect(rect).to_physical_precise_round(scale);
            let buffer = SolidColorBuffer::new((physical.size.w, physical.size.h), color);
            SolidColorRenderElement::from_buffer(&buffer, physical.loc, 1.0, 1.0, Kind::Unspecified)
        })
        .collect()
}

fn solid_color_rect_element(
    geometry: CoreRect,
    scale: f64,
    color: [f32; 4],
) -> SolidColorRenderElement {
    let physical = smithay_rect(geometry).to_physical_precise_round(scale);
    let buffer = SolidColorBuffer::new((physical.size.w, physical.size.h), color);
    SolidColorRenderElement::from_buffer(&buffer, physical.loc, 1.0, 1.0, Kind::Unspecified)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LaunchApplication {
    Terminal,
    Browser,
    Files,
    TextEditor,
    Minesweeper,
    Pinball,
    Software,
}

const DEFAULT_STARTUP_APPLICATIONS: &[(usize, LaunchApplication)] = &[];

impl LaunchApplication {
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

    fn label(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Browser => "Browser",
            Self::Files => "Files",
            Self::TextEditor => "Text Editor",
            Self::Minesweeper => "Minesweeper",
            Self::Pinball => "Outpost Pinball",
            Self::Software => "Software",
        }
    }

    const fn supervisor_application(self) -> SupervisorApplication {
        match self {
            Self::Terminal => SupervisorApplication::Terminal,
            Self::Browser => SupervisorApplication::Browser,
            Self::Files => SupervisorApplication::Files,
            Self::TextEditor => SupervisorApplication::TextEditor,
            Self::Minesweeper => SupervisorApplication::Minesweeper,
            Self::Pinball => SupervisorApplication::Pinball,
            Self::Software => SupervisorApplication::Software,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ViewMode {
    Overview,
    Workspace(usize),
}

const DEFAULT_VIEW_MODE: ViewMode = ViewMode::Overview;

impl ViewMode {
    fn label(self) -> String {
        match self {
            Self::Overview => "overview".to_owned(),
            Self::Workspace(index) => format!("workspace-{}", index + 1),
        }
    }
}

fn workspace_shortcut_index(keysym: u32) -> Option<usize> {
    const WORKSPACE_KEYS: [u32; 19] = [
        keysyms::KEY_1,
        keysyms::KEY_2,
        keysyms::KEY_3,
        keysyms::KEY_4,
        keysyms::KEY_5,
        keysyms::KEY_6,
        keysyms::KEY_7,
        keysyms::KEY_8,
        keysyms::KEY_9,
        keysyms::KEY_q,
        keysyms::KEY_w,
        keysyms::KEY_e,
        keysyms::KEY_r,
        keysyms::KEY_t,
        keysyms::KEY_y,
        keysyms::KEY_u,
        keysyms::KEY_i,
        keysyms::KEY_o,
        keysyms::KEY_p,
    ];
    WORKSPACE_KEYS
        .iter()
        .position(|candidate| *candidate == keysym)
}

fn navigation_shortcut(
    view_mode: ViewMode,
    workspace_count: usize,
    keysym: u32,
    ctrl: bool,
    shift: bool,
) -> Option<ViewMode> {
    if ctrl && shift && keysym == keysyms::KEY_space {
        return Some(ViewMode::Overview);
    }
    if view_mode != ViewMode::Overview || !ctrl || shift {
        return None;
    }
    workspace_shortcut_index(keysym)
        .filter(|index| *index < workspace_count)
        .map(ViewMode::Workspace)
}

fn active_navigation_shortcut(
    view_mode: ViewMode,
    active: &[bool],
    keysym: u32,
    ctrl: bool,
    shift: bool,
) -> Option<ViewMode> {
    let active_indices = active
        .iter()
        .enumerate()
        .filter_map(|(index, active)| (*active).then_some(index))
        .collect::<Vec<_>>();
    match navigation_shortcut(view_mode, active_indices.len(), keysym, ctrl, shift)? {
        ViewMode::Overview => Some(ViewMode::Overview),
        ViewMode::Workspace(position) => active_indices
            .get(position)
            .copied()
            .map(ViewMode::Workspace),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WorkspaceView {
    index: usize,
    rect: Rectangle<i32, Logical>,
    view: View,
    alpha: f32,
}

#[derive(Clone, Debug)]
struct ViewTransition {
    from: Vec<WorkspaceView>,
    to: Vec<WorkspaceView>,
    started_at: Instant,
    duration: Duration,
    reduced_motion: bool,
}

impl ViewTransition {
    fn selected_index(&self) -> Option<usize> {
        self.from
            .iter()
            .find(|from| self.to.iter().any(|to| to.index == from.index))
            .map(|view| view.index)
    }

    fn frame(&self, now: Instant) -> Vec<WorkspaceView> {
        let progress = (now.saturating_duration_since(self.started_at).as_secs_f64()
            / self.duration.as_secs_f64())
        .clamp(0.0, 1.0);
        if progress == 0.0 {
            return self.from.clone();
        }
        if progress == 1.0 {
            return self.to.clone();
        }
        if self.reduced_motion {
            let mut views = self
                .from
                .iter()
                .cloned()
                .map(|mut view| {
                    view.alpha *= (1.0 - progress) as f32;
                    view
                })
                .collect::<Vec<_>>();
            views.extend(self.to.iter().cloned().map(|mut view| {
                view.alpha *= progress as f32;
                view
            }));
            if let Some(selected) = self.selected_index() {
                // Smithay treats the first render element as topmost. Keep
                // both selected-Workspace crossfade elements ahead of fading
                // sibling cards so a lower-index sibling cannot leak through.
                views.sort_by_key(|view| view.index != selected);
            }
            return views;
        }
        let progress = smoothstep(progress);
        let mut indices = self
            .from
            .iter()
            .chain(&self.to)
            .map(|view| view.index)
            .collect::<Vec<_>>();
        indices.sort_unstable();
        indices.dedup();
        if let Some(selected) = self.selected_index() {
            // The first render element is topmost. Workspace-number ordering
            // otherwise puts the left card above a right-card zoom.
            indices.sort_by_key(|index| (*index != selected, *index));
        }
        indices
            .into_iter()
            .filter_map(|index| {
                let from = self.from.iter().find(|view| view.index == index);
                let to = self.to.iter().find(|view| view.index == index);
                let template = *to.or(from)?;
                // Only the Workspace present at both endpoints owns the
                // spatial zoom. Sibling Overview cards fade in place instead
                // of borrowing the selected Workspace's full-screen rect.
                let from_rect = from.or(to)?.rect;
                let to_rect = to.or(from)?.rect;
                Some(WorkspaceView {
                    rect: interpolate_logical_rect(from_rect, to_rect, progress),
                    alpha: (f64::from(from.map_or(0.0, |view| view.alpha))
                        + f64::from(
                            to.map_or(0.0, |view| view.alpha) - from.map_or(0.0, |view| view.alpha),
                        ) * progress) as f32,
                    ..template
                })
            })
            .collect()
    }

    fn finished(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started_at) >= self.duration
    }
}

#[derive(Clone, Debug)]
struct NotificationToast {
    id: u64,
    title: String,
    detail: String,
    remaining: Duration,
    last_update: Instant,
    hovered: bool,
    expanded: bool,
}

impl NotificationToast {
    fn update(&mut self, now: Instant) -> bool {
        if !self.hovered && !self.expanded {
            self.remaining = self
                .remaining
                .saturating_sub(now.saturating_duration_since(self.last_update));
        }
        self.last_update = now;
        self.remaining.is_zero()
    }
}

fn notification_wrapped_lines(value: &str, maximum: usize) -> Vec<String> {
    let flattened = state_field(value);
    if flattened.is_empty() {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in flattened.split_whitespace() {
        if word.chars().count() > maximum {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            let mut chunk = String::new();
            for character in word.chars() {
                chunk.push(character);
                if chunk.chars().count() == maximum {
                    lines.push(std::mem::take(&mut chunk));
                }
            }
            line = chunk;
        } else if line.is_empty() {
            line.push_str(word);
        } else if line.chars().count() + 1 + word.chars().count() <= maximum {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(std::mem::take(&mut line));
            line.push_str(word);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn notification_toast_size(toast: &NotificationToast) -> (i32, i32) {
    if !toast.expanded {
        return (NOTIFICATION_TOAST_WIDTH, NOTIFICATION_TOAST_HEIGHT);
    }
    let title_lines = notification_wrapped_lines(&toast.title, 40).len() as i32;
    let detail_lines = notification_wrapped_lines(&toast.detail, 54).len() as i32;
    let height = 25 + title_lines * 19 + detail_lines * 17 + 18;
    (
        NOTIFICATION_EXPANDED_WIDTH,
        height.max(NOTIFICATION_EXPANDED_MIN_HEIGHT),
    )
}

fn notification_toast_rects(
    size: Size<i32, Physical>,
    location: NotificationLocation,
    toasts: &[NotificationToast],
) -> Vec<CoreRect> {
    let usable_x = outpost_tokens::RAIL_WIDTH + NOTIFICATION_TOAST_MARGIN;
    let mut top_y = NOTIFICATION_TOAST_MARGIN;
    let mut bottom_y = size.h.saturating_sub(NOTIFICATION_TOAST_MARGIN);
    toasts
        .iter()
        .map(|toast| {
            let (width, height) = notification_toast_size(toast);
            let x = match location {
                NotificationLocation::TopLeft | NotificationLocation::BottomLeft => usable_x,
                NotificationLocation::TopRight | NotificationLocation::BottomRight => {
                    size.w.saturating_sub(NOTIFICATION_TOAST_MARGIN + width)
                }
            };
            let y = match location {
                NotificationLocation::TopLeft | NotificationLocation::TopRight => top_y,
                NotificationLocation::BottomLeft | NotificationLocation::BottomRight => {
                    bottom_y.saturating_sub(height)
                }
            };
            match location {
                NotificationLocation::TopLeft | NotificationLocation::TopRight => {
                    top_y = top_y.saturating_add(height + NOTIFICATION_TOAST_GAP);
                }
                NotificationLocation::BottomLeft | NotificationLocation::BottomRight => {
                    bottom_y = y.saturating_sub(NOTIFICATION_TOAST_GAP);
                }
            }
            CoreRect::new(x, y, width, height)
        })
        .collect()
}

fn notification_close_rect(toast: CoreRect) -> CoreRect {
    CoreRect::new(
        toast.right() - NOTIFICATION_CLOSE_SIZE - 6,
        toast.y + 6,
        NOTIFICATION_CLOSE_SIZE,
        NOTIFICATION_CLOSE_SIZE,
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SurfaceRole {
    Pending,
    Client(WindowId),
    Rail,
    Empty,
    Modal(SurfaceId),
}

#[derive(Clone)]
struct SurfaceRecord {
    surface: WlSurface,
    toplevel: ToplevelSurface,
    client: ClientId,
    workspace: usize,
    role: SurfaceRole,
    fullscreen_requested: bool,
    fullscreen_output: Option<wl_output::WlOutput>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PopupRole {
    Client(WindowId),
    Modal(SurfaceId),
    Overlay,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum InteractiveAction {
    Move {
        workspace: usize,
        window: WindowId,
        start: CorePoint,
        geometry: CoreRect,
        fixed_size: Option<(i32, i32)>,
    },
    Resize {
        workspace: usize,
        window: WindowId,
        start: CorePoint,
        geometry: CoreRect,
        edges: xdg_toplevel::ResizeEdge,
    },
    TileSwap {
        workspace: usize,
        window: WindowId,
        last_target: Option<WindowId>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SnapPreview {
    workspace: usize,
    window: WindowId,
    placement: FloatingPlacement,
    from: CoreRect,
    target: CoreRect,
    started_at: Instant,
}

impl SnapPreview {
    fn geometry_at(self, now: Instant) -> CoreRect {
        let progress = now.saturating_duration_since(self.started_at).as_secs_f64()
            / SNAP_PREVIEW_DURATION.as_secs_f64();
        interpolate_rect(self.from, self.target, smoothstep(progress.clamp(0.0, 1.0)))
    }

    fn is_animating(self, now: Instant) -> bool {
        now.saturating_duration_since(self.started_at) < SNAP_PREVIEW_DURATION
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum CursorShape {
    #[default]
    Arrow,
    HorizontalResize,
    VerticalResize,
    DiagonalNwSeResize,
    DiagonalNeSwResize,
}

#[derive(Clone)]
struct PopupRecord {
    surface: WlSurface,
    client: ClientId,
    workspace: usize,
    id: SurfaceId,
    role: PopupRole,
    geometry: CoreRect,
    workflow_panel: bool,
}

impl PopupRecord {
    /// A panel of the bar, not one of its tooltips.
    fn is_panel(&self) -> bool {
        let CoreRect { width, height, .. } = self.geometry;
        self.workflow_panel || is_status_popup(self.role, true, width, height)
    }
}

struct PopupPlacement {
    workspace: usize,
    role: PopupRole,
    geometry: CoreRect,
    configured_local: Rectangle<i32, Logical>,
    workflow_panel: bool,
}

#[cfg(test)]
const CLIENT_INPUT_SURFACES: WindowSurfaceType = surface_input::CLIENT_INPUT_SURFACES;

struct ViewTarget {
    surface: WlSurface,
    workspace_point: Point<f64, Logical>,
    surface_origin: Point<f64, Logical>,
    workspace: usize,
    scene: SceneTarget,
}

// A popup receives pointer and touch events, but moving keyboard focus off
// its parent makes Chromium dismiss it. Explicit grabs are handled by Smithay.
fn keyboard_scene_target(scene: SceneTarget) -> SceneTarget {
    match scene {
        SceneTarget::Popup { owner, .. } => SceneTarget::Client(owner),
        _ => scene,
    }
}

fn update_client_activation(
    states: &mut smithay::wayland::shell::xdg::ToplevelStateSet,
    window: (usize, WindowId),
    focused: Option<(usize, WindowId)>,
) -> bool {
    if Some(window) == focused {
        states.set(xdg_toplevel::State::Activated)
    } else {
        states.unset(xdg_toplevel::State::Activated)
    }
}

fn input_window(scene: SceneTarget) -> Option<WindowId> {
    match keyboard_scene_target(scene) {
        SceneTarget::Client(window) => Some(window),
        _ => None,
    }
}

#[derive(Default)]
struct Metrics {
    surface_commits: u64,
    workspace_commits: Vec<u64>,
    output_frames: u64,
    workspace_frames: Vec<u64>,
    frame_callbacks: u64,
    last_render_us: u64,
    max_render_us: u64,
    total_render_us: u64,
    max_workspace_render_us: u64,
    max_output_render_us: u64,
    render_frames_over_16ms: u64,
    render_frames_over_33ms: u64,
    input_to_present_samples: u64,
    last_input_to_present_us: u64,
    max_input_to_present_us: u64,
}

impl Drop for ScanoutBuffer {
    fn drop(&mut self) {
        let _ = self.device.destroy_framebuffer(self.framebuffer);
        let _ = self.device.destroy_dumb_buffer(self.buffer);
    }
}
struct ScanoutBuffer {
    device: DrmDeviceFd,
    framebuffer: control::framebuffer::Handle,
    buffer: control::dumbbuffer::DumbBuffer,
}

struct DirectOutput {
    seat_fd: Option<OwnedFd>,
    privacy: bool,
    cursor: Option<hardware_cursor::HardwareCursor>,
    gpu: Option<DesktopGpu>,
    device: Option<drm::DrmDevice>,
    heads: Vec<displays::Head>,
    canvas: [Vec<u8>; 2],
    waiting: Vec<crtc::Handle>,
    front: usize,
    flip_pending: bool,
    flip_deadline: Option<Instant>,
    pending_damage: [Vec<Rectangle<i32, Physical>>; 2],
    physical_size: Size<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    overview_wallpaper: cairo::ImageSurface,
    overview_chrome: MemoryRenderBuffer,
    overview_chrome_state: OverviewChromeState,
    overview_captions: Vec<(String, String, u32)>,
    overview_hover_overlay: Option<HoverOverlay>,
    overview_hover_state: (Vec<bool>, Option<OverviewHoverFrame>),
    overview_menu_buffer: Option<MemoryRenderBuffer>,
    overview_menu_state: Option<OverviewContextMenu>,
    workspace_close_confirmation_buffer: Option<MemoryRenderBuffer>,
    workspace_close_confirmation_state: Option<WorkspaceCloseConfirmation>,
    zoom_notice: Option<MemoryRenderBuffer>,
    notification_toasts: Option<MemoryRenderBuffer>,
    session_transition_overlays: Vec<MemoryRenderBuffer>,
    session_animation_started: Instant,
    session_animation_enabled: bool,
    sleep_transition_overlay: MemoryRenderBuffer,
}

struct WorkspaceBuffers {
    gpu: Option<TextureRenderBuffer<GlesTexture>>,
    framebuffer: MemoryRenderBuffer,
    wallpaper: MemoryRenderBuffer,
    tint: outpost_tokens::WorkspaceTint,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct OverviewContextMenu {
    workspace: usize,
    origin: CorePoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OverviewMenuAction {
    Open,
    Tiled,
    Floating,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OverviewPowerAction {
    Lock,
    Logout,
    Restart,
    PowerOff,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OverviewChromeState {
    tint: outpost_tokens::WorkspaceTint,
    captions: Vec<(String, String, u32)>,
    active: Vec<bool>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OverviewWorkspaceSummary {
    workspace: usize,
    title: String,
    editing_title: bool,
    title_selection: Option<(usize, usize)>,
    profile: WorkspaceProfile,
    root_access: RootAccess,
    network_access: NetworkAccess,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct OverviewWorkspaceStats {
    app_count: u32,
    process_count: u32,
    cpu_tenths_percent: Option<u16>,
    memory_kib: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OverviewHoverFrame {
    summary: OverviewWorkspaceSummary,
    stats: OverviewWorkspaceStats,
    opacity_percent: u8,
}

impl OverviewHoverFrame {
    fn opacity(&self) -> f64 {
        f64::from(self.opacity_percent) / 100.0
    }
}

#[derive(Clone, Debug, PartialEq)]
struct OverviewHoverAnimation {
    summary: OverviewWorkspaceSummary,
    started_at: Instant,
    from_opacity: f64,
    to_opacity: f64,
}

#[derive(Clone, Copy, Debug)]
struct WorkspaceResourceSample {
    total_cpu_ticks: u64,
    workspace_cpu_ticks: u64,
    cpu_tenths_percent: Option<u16>,
    memory_kib: u64,
    app_count: u32,
    process_count: u32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ProcessResourceSnapshot {
    total_cpu_ticks: u64,
    workspace_cpu_ticks: u64,
    memory_kib: u64,
    logical_cpus: u32,
    app_count: u32,
    process_count: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProcessStat {
    command: String,
    parent_pid: u32,
    cpu_ticks: u64,
}

impl OverviewHoverAnimation {
    fn opacity_at(&self, now: Instant) -> f64 {
        let progress = now.saturating_duration_since(self.started_at).as_secs_f64()
            / OVERVIEW_HOVER_FADE_DURATION.as_secs_f64();
        self.from_opacity
            + (self.to_opacity - self.from_opacity) * smoothstep(progress.clamp(0.0, 1.0))
    }

    fn is_finished(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started_at) >= OVERVIEW_HOVER_FADE_DURATION
    }
}

impl OverviewWorkspaceSummary {
    const fn profile_label(&self) -> &'static str {
        match self.profile {
            WorkspaceProfile::HostAccess => "Host Access",
            WorkspaceProfile::Ephemeral => "Ephemeral",
            WorkspaceProfile::Sandboxed => "Sandboxed",
        }
    }

    const fn root_label(&self) -> &'static str {
        match self.root_access {
            RootAccess::Blocked => "Root blocked",
            RootAccess::Allowed => "Root escalation allowed",
        }
    }

    const fn network_label(&self) -> &'static str {
        match self.network_access {
            NetworkAccess::Enabled => "Network on",
            NetworkAccess::Disabled => "Airgapped",
        }
    }
}

fn parse_system_cpu_stat(contents: &str) -> Option<(u64, u32)> {
    let mut lines = contents.lines();
    let total =
        lines
            .next()?
            .split_whitespace()
            .skip(1)
            .take(8)
            .try_fold(0_u64, |total, value| {
                value
                    .parse::<u64>()
                    .ok()
                    .and_then(|value| total.checked_add(value))
            })?;
    let cpu_count = lines
        .filter_map(|line| line.split_whitespace().next())
        .filter(|label| {
            label.strip_prefix("cpu").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
            })
        })
        .count();
    Some((total, u32::try_from(cpu_count).ok()?.max(1)))
}

fn parse_process_stat(contents: &str) -> Option<ProcessStat> {
    let command_start = contents.find('(')? + 1;
    let command_end = contents.rfind(')')?;
    let fields = contents
        .get(command_end + 1..)?
        .split_whitespace()
        .collect::<Vec<_>>();
    let parent_pid = fields.get(1)?.parse::<u32>().ok()?;
    let user_ticks = fields.get(11)?.parse::<u64>().ok()?;
    let system_ticks = fields.get(12)?.parse::<u64>().ok()?;
    Some(ProcessStat {
        command: contents.get(command_start..command_end)?.to_owned(),
        parent_pid,
        cpu_ticks: user_ticks.checked_add(system_ticks)?,
    })
}

fn parse_process_memory_kib(contents: &str) -> u64 {
    contents
        .lines()
        .find_map(|line| {
            let value = line.strip_prefix("VmRSS:")?;
            value.split_whitespace().next()?.parse::<u64>().ok()
        })
        .unwrap_or(0)
}

fn process_tree_members(root_pid: u32, processes: &HashMap<u32, ProcessStat>) -> HashSet<u32> {
    let mut members = HashSet::from([root_pid]);
    loop {
        let previous_count = members.len();
        for (pid, process) in processes {
            if members.contains(&process.parent_pid) {
                members.insert(*pid);
            }
        }
        if members.len() == previous_count {
            return members;
        }
    }
}

fn workspace_supervisor_pid(root_pid: u32, processes: &HashMap<u32, ProcessStat>) -> u32 {
    let mut supervisor_pid = root_pid;
    while let Some(child) = processes.iter().find_map(|(pid, process)| {
        (process.parent_pid == supervisor_pid && process.command.starts_with("outpost-workspa"))
            .then_some(*pid)
    }) {
        supervisor_pid = child;
    }
    supervisor_pid
}

fn workspace_workload_members(
    supervisor_pid: u32,
    processes: &HashMap<u32, ProcessStat>,
) -> (Vec<u32>, u32) {
    let workload_processes = process_tree_members(supervisor_pid, processes)
        .into_iter()
        .filter(|pid| *pid != supervisor_pid)
        .collect::<Vec<_>>();
    let app_count = workload_processes
        .iter()
        .filter(|pid| {
            processes
                .get(pid)
                .is_some_and(|process| process.parent_pid == supervisor_pid)
        })
        .count();
    (
        workload_processes,
        u32::try_from(app_count).unwrap_or(u32::MAX),
    )
}

fn workspace_for_process_tree(
    pid: u32,
    roots: impl IntoIterator<Item = (usize, u32)>,
    processes: &HashMap<u32, ProcessStat>,
) -> Option<usize> {
    roots.into_iter().find_map(|(workspace, root)| {
        process_tree_members(root, processes)
            .contains(&pid)
            .then_some(workspace)
    })
}

fn read_process_tree() -> io::Result<HashMap<u32, ProcessStat>> {
    let mut processes = HashMap::new();
    for entry in fs::read_dir("/proc")? {
        let Ok(entry) = entry else { continue };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        if let Some(process) = parse_process_stat(&stat) {
            processes.insert(pid, process);
        }
    }
    Ok(processes)
}

type ResourceSamples = Vec<(usize, ProcessResourceSnapshot)>;
type ResourceReply = (Vec<(usize, u32)>, io::Result<ResourceSamples>);

// Keep at most one /proc walk in flight. Poll without waiting on the input
// thread and discard obsolete results if a supervisor changed in the interim.
#[derive(Default)]
struct ResourceSampler {
    pending: Option<std::sync::mpsc::Receiver<ResourceReply>>,
    next: Option<Instant>,
}
impl ResourceSampler {
    fn poll(&mut self, now: Instant, roots: Vec<(usize, u32)>) -> Option<ResourceSamples> {
        if let Some(rx) = &self.pending {
            let result = rx.try_recv();
            if matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
                return None;
            }
            self.pending = None;
            match result {
                Ok((sampled, Ok(values))) if sampled == roots => return Some(values),
                Ok((_, Err(error))) => {
                    tracing::debug!(?error, "Workspace resource samples unavailable")
                }
                _ => (),
            }
        }
        if roots.is_empty() || self.next.is_some_and(|next| now < next) {
            return None;
        }
        self.next = Some(now + OVERVIEW_RESOURCE_REFRESH_INTERVAL);
        let (tx, rx) = std::sync::mpsc::channel();
        match std::thread::Builder::new()
            .name("workspace-stats".into())
            .spawn(move || {
                let samples = read_workspace_process_snapshots(&roots);
                let _ = tx.send((roots, samples));
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(error) => tracing::warn!(%error,"could not start workspace sampler"),
        }
        None
    }
}

#[test]
fn resource_poll_never_waits_or_publishes_replaced_workspaces() {
    let (tx, rx) = std::sync::mpsc::channel();
    let now = Instant::now();
    let mut sampler = ResourceSampler {
        pending: Some(rx),
        next: Some(now + OVERVIEW_RESOURCE_REFRESH_INTERVAL),
    };
    assert_eq!(sampler.poll(now, vec![(0, 1)]), None);
    tx.send((
        vec![(0, 1)],
        Ok(vec![(0, ProcessResourceSnapshot::default())]),
    ))
    .unwrap();
    assert_eq!(sampler.poll(now, vec![(0, 2)]), None);
    assert!(sampler.pending.is_none());
    let (tx, rx) = std::sync::mpsc::channel();
    sampler.pending = Some(rx);
    tx.send((vec![(0, 2)], Ok(vec![]))).unwrap();
    assert_eq!(sampler.poll(now, vec![(0, 2)]), Some(vec![]));
}

fn read_workspace_process_snapshots(
    roots: &[(usize, u32)],
) -> io::Result<Vec<(usize, ProcessResourceSnapshot)>> {
    let system_stat = fs::read_to_string("/proc/stat")?;
    let (total_cpu_ticks, logical_cpus) = parse_system_cpu_stat(&system_stat)
        .ok_or_else(|| io::Error::other("could not parse system CPU statistics"))?;
    let processes = read_process_tree()?;
    Ok(roots
        .iter()
        .map(|(workspace, root_pid)| {
            let supervisor_pid = workspace_supervisor_pid(*root_pid, &processes);
            let (workload_processes, app_count) =
                workspace_workload_members(supervisor_pid, &processes);
            let workspace_cpu_ticks = workload_processes
                .iter()
                .filter_map(|pid| processes.get(pid))
                .map(|process| process.cpu_ticks)
                .sum();
            let memory_kib = workload_processes
                .iter()
                .filter_map(|pid| fs::read_to_string(format!("/proc/{pid}/status")).ok())
                .map(|status| parse_process_memory_kib(&status))
                .sum();
            (
                *workspace,
                ProcessResourceSnapshot {
                    total_cpu_ticks,
                    workspace_cpu_ticks,
                    memory_kib,
                    logical_cpus,
                    app_count,
                    process_count: u32::try_from(workload_processes.len()).unwrap_or(u32::MAX),
                },
            )
        })
        .collect())
}

fn cpu_tenths_percent(
    previous: WorkspaceResourceSample,
    current: ProcessResourceSnapshot,
) -> Option<u16> {
    let total_delta = current
        .total_cpu_ticks
        .checked_sub(previous.total_cpu_ticks)?;
    let workspace_delta = current
        .workspace_cpu_ticks
        .checked_sub(previous.workspace_cpu_ticks)?;
    if total_delta == 0 {
        return None;
    }
    let scaled = u128::from(workspace_delta)
        .saturating_mul(1000)
        .saturating_mul(u128::from(current.logical_cpus))
        .checked_div(u128::from(total_delta))?;
    Some(u16::try_from(scaled.min(u128::from(u16::MAX))).unwrap_or(u16::MAX))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WorkspaceCloseConfirmation {
    workspace: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WorkspaceTitleEdit {
    workspace: usize,
    input: String,
    caret: usize,
    anchor: usize,
    dragging: bool,
}

impl WorkspaceTitleEdit {
    fn selection(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    fn move_to(&mut self, caret: usize, extend: bool) {
        self.caret = caret;
        if !extend {
            self.anchor = caret;
        }
    }
    fn key(&mut self, key: u32, text: Option<char>, ctrl: bool, shift: bool) {
        let previous = self.input[..self.caret]
            .char_indices()
            .last()
            .map_or(0, |(i, _)| i);
        let next = self.input[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |ch| self.caret + ch.len_utf8());
        let selection = self.selection();
        match key {
            keysyms::KEY_a | keysyms::KEY_A if ctrl => {
                self.anchor = 0;
                self.caret = self.input.len();
            }
            keysyms::KEY_Left => self.move_to(
                if !shift && !selection.is_empty() {
                    selection.start
                } else {
                    previous
                },
                shift,
            ),
            keysyms::KEY_Right => self.move_to(
                if !shift && !selection.is_empty() {
                    selection.end
                } else {
                    next
                },
                shift,
            ),
            keysyms::KEY_Home => self.move_to(0, shift),
            keysyms::KEY_End => self.move_to(self.input.len(), shift),
            keysyms::KEY_BackSpace | keysyms::KEY_Delete => {
                let range = if !selection.is_empty() {
                    selection
                } else if key == keysyms::KEY_BackSpace {
                    previous..self.caret
                } else {
                    self.caret..next
                };
                self.input.replace_range(range.clone(), "");
                self.move_to(range.start, false);
            }
            _ if !ctrl => {
                if let Some(ch) = text.filter(|ch| !ch.is_control()) {
                    let mut value = self.input.clone();
                    value.replace_range(selection.clone(), &ch.to_string());
                    if value.chars().count() <= MAX_WORKSPACE_TITLE_CHARS
                        && value.len() <= MAX_WORKSPACE_TITLE_BYTES
                    {
                        self.input = value;
                        self.move_to(selection.start + ch.len_utf8(), false);
                    }
                }
            }
            _ => {}
        }
    }
}

fn shell_retry_due(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_none_or(|deadline| now >= deadline)
}

fn title_font(context: &cairo::Context) {
    context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    context.set_font_size(14.0);
}

fn title_scroll(context: &cairo::Context, text: &str, caret: usize, width: i32) -> f64 {
    (context
        .text_extents(&text[..caret])
        .map_or(0.0, |e| e.x_advance())
        - f64::from(width - 28))
    .max(0.0)
}

fn title_position_at(text: &str, caret: usize, width: i32, x: f64) -> usize {
    let Ok(surface) = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1) else {
        return caret;
    };
    let Ok(context) = cairo::Context::new(&surface) else {
        return caret;
    };
    title_font(&context);
    let target = x - 12.0 + title_scroll(&context, text, caret, width);
    text.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .min_by(|a, b| {
            let distance = |i| {
                (context
                    .text_extents(&text[..i])
                    .map_or(0.0, |e| e.x_advance())
                    - target)
                    .abs()
            };
            distance(*a).total_cmp(&distance(*b))
        })
        .unwrap_or(0)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct WorkspaceCreationState {
    target_index: usize,
    title_input: String,
    profile: WorkspaceProfile,
    root_access: RootAccess,
    network_access: NetworkAccess,
    disabled_capabilities: BTreeSet<WorkspaceCapability>,
    shares: Vec<FolderShare>,
    share_access: ShareAccess,
    host_share_path_input: String,
    workspace_share_path_input: String,
}
impl WorkspaceCreationState {
    fn for_workspace(policy: &MachinePolicy, target_index: usize) -> Self {
        Self {
            target_index,
            title_input: default_workspace_name(target_index),
            profile: policy.first_allowed_profile(),
            root_access: if policy.root_access_allowed() {
                RootAccess::Allowed
            } else {
                RootAccess::Blocked
            },
            network_access: if policy.network_access_allowed() {
                NetworkAccess::Enabled
            } else {
                NetworkAccess::Disabled
            },
            disabled_capabilities: WorkspaceCapability::ALL
                .into_iter()
                .filter(|c| !policy.capability_allowed(*c))
                .collect(),
            shares: Vec::new(),
            share_access: ShareAccess::ReadOnly,
            host_share_path_input: String::new(),
            workspace_share_path_input: String::new(),
        }
    }
}

fn parse_workspace_share(value: &str) -> Option<FolderShare> {
    let mut fields = value.split(':');
    let id = fields.next()?.parse::<u64>().ok()?;
    let access = match fields.next()? {
        "read-only" => ShareAccess::ReadOnly,
        "read-write" => ShareAccess::ReadWrite,
        _ => return None,
    };
    let path = fields
        .next()
        .and_then(|encoded| decode_hex_bytes(encoded, 4096))
        .map(OsString::from_vec)
        .map(PathBuf::from)?;
    let workspace_path = fields
        .next()
        .and_then(|encoded| decode_hex_bytes(encoded, 4096))
        .map(OsString::from_vec)
        .map(PathBuf::from)?;
    if fields.next().is_some() {
        return None;
    }
    FolderShare::new(id, path, workspace_path, access).ok()
}

fn next_share_id(shares: &[FolderShare]) -> u64 {
    shares
        .iter()
        .map(FolderShare::id)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

fn commit_pending_workspace_share(creation: &mut WorkspaceCreationState) -> Result<bool, String> {
    let host_input = creation.host_share_path_input.trim();
    let workspace_input = creation.workspace_share_path_input.trim();
    if host_input.is_empty() && workspace_input.is_empty() {
        return Ok(false);
    }
    if host_input.is_empty() {
        return Err("Enter a host folder before setting a Workspace destination".to_owned());
    }

    let entered_path = PathBuf::from(host_input);
    if !entered_path.is_absolute() || !entered_path.is_dir() {
        return Err("Enter an existing absolute host folder".to_owned());
    }
    let path = fs::canonicalize(&entered_path)
        .map_err(|_| "Enter an existing absolute host folder".to_owned())?;
    if path == Path::new("/") {
        return Err("The host filesystem root cannot be shared".to_owned());
    }

    let entered_workspace_path = if workspace_input.is_empty() {
        path.clone()
    } else {
        PathBuf::from(workspace_input)
    };
    if !entered_workspace_path.is_absolute() {
        return Err("Enter an absolute Workspace destination".to_owned());
    }
    let workspace_path = entered_workspace_path.components().collect::<PathBuf>();
    if workspace_path == Path::new("/") {
        return Err("The Workspace filesystem root cannot be replaced".to_owned());
    }
    if creation
        .shares
        .iter()
        .any(|share| share.workspace_path() == workspace_path)
    {
        return Err("That Workspace destination is already used".to_owned());
    }

    let id = next_share_id(&creation.shares);
    let share = FolderShare::new(id, path, workspace_path, creation.share_access)
        .map_err(|error| format!("That folder cannot be shared: {error}"))?;
    creation.shares.push(share);
    creation.host_share_path_input.clear();
    creation.workspace_share_path_input.clear();
    Ok(true)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceCloseAction {
    Cancel,
    Confirm,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WorkspaceCloseDisposition {
    Ignore,
    Immediate,
    Confirm,
}

impl DirectOutput {
    fn active(&self) -> bool {
        self.device.as_ref().is_none_or(|device| device.is_active())
    }

    fn primary_area(&self) -> Rectangle<i32, Physical> {
        self.heads
            .first()
            .map_or(Rectangle::from_size(self.physical_size), |head| {
                head.tile.area
            })
    }

    fn restore_cpu_output(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        for pixels in &mut self.canvas {
            pixels.fill(0);
        }
        for head in &mut self.heads {
            for scanout in &mut head.scanouts {
                self.device
                    .as_ref()
                    .ok_or("missing DRM output")?
                    .map_dumb_buffer(&mut scanout.buffer)?
                    .as_mut()
                    .fill(0);
            }
            head.present(self.device.as_ref().ok_or("missing DRM output")?, 0, None)?;
        }
        self.waiting.clear();
        self.gpu = None;
        self.front = 0;
        self.flip_pending = false;
        self.flip_deadline = None;
        self.pending_damage = [
            vec![Rectangle::from_size(self.physical_size)],
            vec![Rectangle::from_size(self.physical_size)],
        ];
        Ok(())
    }

    fn has_pending_damage(&self) -> bool {
        self.pending_damage.iter().any(|damage| !damage.is_empty())
    }

    fn set_zoom(&mut self, zoom_percent: u16) -> Result<(), Box<dyn std::error::Error>> {
        self.scale = f64::from(zoom_percent) / 100.0;
        self.size = logical_output_size(self.physical_size, zoom_percent);
        self.overview_chrome = create_overview_chrome(
            self.physical_size,
            self.primary_size(),
            self.scale,
            &self.overview_wallpaper,
            self.primary_area().loc,
            self.overview_chrome_state.clone(),
        )?;
        self.overview_hover_overlay = None;
        self.overview_hover_state = (vec![false; self.overview_chrome_state.active.len()], None);
        self.overview_menu_buffer = None;
        self.overview_menu_state = None;
        self.workspace_close_confirmation_buffer = None;
        self.workspace_close_confirmation_state = None;
        self.notification_toasts = None;
        for pending in &mut self.pending_damage {
            pending.push(Rectangle::from_size(self.physical_size));
        }
        Ok(())
    }

    fn set_overview_background(
        &mut self,
        background: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.overview_wallpaper = create_overview_wallpaper(self.physical_size, background)?;
        self.overview_chrome_state.tint = workspace_tint(background);
        self.overview_chrome = create_overview_chrome(
            self.physical_size,
            self.primary_size(),
            self.scale,
            &self.overview_wallpaper,
            self.primary_area().loc,
            self.overview_chrome_state.clone(),
        )?;
        for pending in &mut self.pending_damage {
            pending.push(Rectangle::from_size(self.physical_size));
        }
        Ok(())
    }

    fn show_notification_toasts(
        &mut self,
        toasts: &[NotificationToast],
        location: NotificationLocation,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.notification_toasts = (!toasts.is_empty())
            .then(|| {
                create_notification_toasts(
                    self.physical_size,
                    self.primary_size(),
                    self.scale,
                    toasts,
                    location,
                )
            })
            .transpose()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn render(
        &mut self,
        renderer: &mut PixmanRenderer,
        workspaces: &[WorkspaceBuffers],
        workspace_models: &[Workspace],
        workspace_active: &[bool],
        view_mode: ViewMode,
        transition_views: Option<&[WorkspaceView]>,
        pointer_location: Point<f64, Logical>,
        cursor_image: &CursorImageStatus,
        dnd_icon: Option<&WlSurface>,
        cursor_buffer: &MemoryRenderBuffer,
        cursor_shape: CursorShape,
        overview_hover: Option<OverviewHoverFrame>,
        overview_context_menu: Option<OverviewContextMenu>,
        workspace_close_confirmation: Option<WorkspaceCloseConfirmation>,
        native_shell: &[(WlSurface, CoreRect)],
        screensaver: Option<&[SaverFrame]>,
        session_fade_alpha: f32,
        sleep_fade_alpha: f32,
        damage: &[Rectangle<i32, Physical>],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let back = 1 - self.front;
        if let Some(mut gpu) = self.gpu.take() {
            let result = (|| {
                let mut target = if let Some(scene) = gpu.scene.as_mut() {
                    gpu.renderer.bind(&mut scene[back])?
                } else {
                    gpu.renderer.bind(&mut gpu.scanouts[0][back].dmabuf)?
                };
                self.draw(
                    &mut gpu.renderer,
                    &mut target,
                    workspaces,
                    workspace_models,
                    workspace_active,
                    view_mode,
                    transition_views,
                    pointer_location,
                    cursor_image,
                    dnd_icon,
                    cursor_buffer,
                    cursor_shape,
                    overview_hover,
                    overview_context_menu,
                    workspace_close_confirmation,
                    native_shell,
                    screensaver,
                    session_fade_alpha,
                    sleep_fade_alpha,
                    damage,
                )
            })();

            self.gpu = Some(gpu);
            result?;
            if let Some(gpu) = self.gpu.as_mut().filter(|g| g.scene.is_some()) {
                gpu.distribute(
                    self.device.as_ref().ok_or("missing DRM output")?,
                    back,
                    &self.heads,
                )?;
                self.front = back;
                self.flip_pending = gpu.blocked();
                self.flip_deadline = gpu.deadline();
                return Ok(());
            }
        } else {
            let mut pixels = std::mem::take(&mut self.canvas[back]);
            let pitch = self.physical_size.w as usize * 4;
            let result = (|| {
                // SAFETY: pixels stay allocated until the target and image drop.
                let mut image: pixman::Image<'static, 'static> = unsafe {
                    pixman::Image::from_raw_mut(
                        pixman::FormatCode::X8R8G8B8,
                        self.physical_size.w as usize,
                        self.physical_size.h as usize,
                        pixels.as_mut_ptr().cast(),
                        pitch,
                        false,
                    )?
                };
                let mut target = renderer.bind(&mut image)?;
                self.draw(
                    renderer,
                    &mut target,
                    workspaces,
                    workspace_models,
                    workspace_active,
                    view_mode,
                    transition_views,
                    pointer_location,
                    cursor_image,
                    dnd_icon,
                    cursor_buffer,
                    cursor_shape,
                    overview_hover,
                    overview_context_menu,
                    workspace_close_confirmation,
                    native_shell,
                    screensaver,
                    session_fade_alpha,
                    sleep_fade_alpha,
                    damage,
                )
            })();
            self.canvas[back] = pixels;
            let drawn_damage = result?;
            for head in &mut self.heads {
                head.upload(
                    self.device.as_ref().ok_or("missing DRM output")?,
                    back,
                    &self.canvas[back],
                    pitch,
                    &drawn_damage,
                )?;
            }
        }
        if self.device.is_none() {
            self.front = back;
            self.flip_pending = false;
            self.flip_deadline = None;
            return Ok(());
        }
        self.waiting.clear();
        for (i, head) in self.heads.iter().enumerate() {
            let fb = self
                .gpu
                .as_ref()
                .map_or(head.scanouts[back].framebuffer, |gpu| {
                    gpu.scanouts[i][back].framebuffer
                });
            if let Err(err) = self.device.as_ref().ok_or("missing DRM output")?.page_flip(
                head.crtc,
                fb,
                control::PageFlipFlags::EVENT,
                None,
            ) {
                if self.waiting.is_empty() && self.gpu.is_some() {
                    return Err(err.into());
                }
                // A partial submission owns both buffers until all heads
                // are restored to the same front. Block subsequent draws.
                tracing::warn!(%err,"page flip failed; restoring display group");
                self.waiting.clear();
                self.flip_pending = true;
                self.flip_deadline = Some(Instant::now());
                return Ok(());
            }
            self.waiting.push(head.crtc);
        }
        self.front = back;
        self.flip_pending = true;
        self.flip_deadline = Some(Instant::now() + Duration::from_secs(1));
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw<R: DesktopBackend>(
        &mut self,
        renderer: &mut R,
        target: &mut R::Framebuffer<'_>,
        workspaces: &[WorkspaceBuffers],
        workspace_models: &[Workspace],
        workspace_active: &[bool],
        view_mode: ViewMode,
        transition_views: Option<&[WorkspaceView]>,
        pointer_location: Point<f64, Logical>,
        cursor_image: &CursorImageStatus,
        dnd_icon: Option<&WlSurface>,
        cursor_buffer: &MemoryRenderBuffer,
        cursor_shape: CursorShape,
        overview_hover: Option<OverviewHoverFrame>,
        overview_context_menu: Option<OverviewContextMenu>,
        workspace_close_confirmation: Option<WorkspaceCloseConfirmation>,
        native_shell: &[(WlSurface, CoreRect)],
        screensaver: Option<&[SaverFrame]>,
        session_fade_alpha: f32,
        sleep_fade_alpha: f32,
        damage: &[Rectangle<i32, Physical>],
    ) -> Result<Vec<Rectangle<i32, Physical>>, Box<dyn std::error::Error>>
    where
        R::Error: 'static,
        R::TextureId: Clone + Send + 'static,
    {
        let chrome_state = OverviewChromeState {
            tint: self.overview_chrome_state.tint,
            captions: self.overview_captions.clone(),
            active: workspace_active.to_vec(),
        };
        let chrome_changed = self.overview_chrome_state != chrome_state;
        for pending in &mut self.pending_damage {
            pending.extend_from_slice(damage);
            if chrome_changed {
                pending.push(Rectangle::from_size(self.physical_size));
            }
        }
        let back = 1 - self.front;
        let damage = disjoint_output_damage(
            std::mem::take(&mut self.pending_damage[back]),
            self.physical_size,
        );
        if chrome_changed {
            self.overview_chrome = create_overview_chrome(
                self.physical_size,
                self.primary_size(),
                self.scale,
                &self.overview_wallpaper,
                self.primary_area().loc,
                chrome_state.clone(),
            )?;
            self.overview_chrome_state = chrome_state;
        }
        // Alpha changes every frame. Rasterize only when card content changes.
        let hover_alpha = overview_hover.as_ref().map_or(0., |f| f.opacity() as f32);
        let hover_state = (workspace_active.to_vec(), overview_hover);
        if self.overview_hover_state.0 != hover_state.0
            || !same_hover_content(self.overview_hover_state.1.as_ref(), hover_state.1.as_ref())
        {
            self.overview_hover_overlay = hover_state
                .1
                .as_ref()
                .map(|frame| {
                    create_overview_hover_overlay(
                        self.primary_size(),
                        self.scale,
                        workspace_active,
                        frame,
                    )
                })
                .transpose()?
                .flatten();
        }
        self.overview_hover_state = hover_state;
        let overview_chrome = matches!(view_mode, ViewMode::Overview)
            .then(|| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    (0.0, 0.0),
                    &self.overview_chrome,
                    None,
                    Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let menu_state = overview_context_menu.filter(|_| matches!(view_mode, ViewMode::Overview));
        if self.overview_menu_state != menu_state {
            self.overview_menu_buffer = menu_state
                .map(|menu| {
                    create_overview_context_menu(
                        self.physical_size,
                        self.primary_size(),
                        self.scale,
                        menu,
                        workspace_models[menu.workspace].name(),
                    )
                })
                .transpose()?;
            self.overview_menu_state = menu_state;
        }
        let overview_menu = self
            .overview_menu_buffer
            .as_ref()
            .map(|buffer| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    self.primary_area().loc.to_f64(),
                    buffer,
                    None,
                    Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let overview_hover = matches!(view_mode, ViewMode::Overview)
            .then(|| self.overview_hover_overlay.as_ref())
            .flatten()
            .map(|(bounds, buffer)| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    (bounds.loc + self.primary_area().loc).to_f64(),
                    buffer,
                    Some(hover_alpha),
                    None,
                    None,
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let confirmation_state =
            workspace_close_confirmation.filter(|_| matches!(view_mode, ViewMode::Overview));
        if self.workspace_close_confirmation_state != confirmation_state {
            self.workspace_close_confirmation_buffer = confirmation_state
                .map(|confirmation| {
                    create_workspace_close_confirmation(
                        self.physical_size,
                        self.primary_size(),
                        self.scale,
                        confirmation,
                    )
                })
                .transpose()?;
            self.workspace_close_confirmation_state = confirmation_state;
        }
        let confirmation = self
            .workspace_close_confirmation_buffer
            .as_ref()
            .map(|buffer| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    self.primary_area().loc.to_f64(),
                    buffer,
                    None,
                    Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let zoom_notice = self
            .zoom_notice
            .as_ref()
            .map(|buffer| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    self.primary_area().loc.to_f64(),
                    buffer,
                    None,
                    Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let notification_toasts = self
            .notification_toasts
            .as_ref()
            .map(|buffer| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    self.primary_area().loc.to_f64(),
                    buffer,
                    None,
                    Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        // Tile coordinates already include rotation. Draw at physical scale so
        // fractional desktop zoom cannot leave a strip of the previous frame.
        let mut saver_elements = Vec::new();
        if let Some(buffers) = screensaver {
            for view in buffers {
                saver_elements.push(view.element(renderer)?);
            }
        }
        let sleep_transition = (sleep_fade_alpha > 0.0)
            .then(|| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    (0.0, 0.0),
                    &self.sleep_transition_overlay,
                    Some(sleep_fade_alpha),
                    None,
                    Some(self.size.to_logical(1)),
                    Kind::Unspecified,
                )
            })
            .transpose()?;
        let mut session_transition = Vec::new();
        if session_fade_alpha > 0.0 {
            let seconds = if self.session_animation_enabled {
                self.session_animation_started.elapsed().as_secs_f64()
            } else {
                0.0
            };
            let (current, next, mix) = outpost_login_manager::handoff::animation_frame(
                seconds,
                self.session_transition_overlays.len(),
            );
            // Render elements are front-to-back. Preserve the total cover
            // opacity while crossfading, including during the desktop reveal.
            let top = session_fade_alpha * mix;
            let base = if top < 1.0 {
                session_fade_alpha * (1.0 - mix) / (1.0 - top)
            } else {
                0.0
            };
            for (index, alpha) in [(next, top), (current, base)] {
                if alpha > 0.0 {
                    session_transition.push(MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        (0.0, 0.0),
                        &self.session_transition_overlays[index],
                        Some(alpha),
                        Some(Rectangle::from_size(self.physical_size.to_logical(1)).to_f64()),
                        Some(self.size.to_logical(1)),
                        Kind::Unspecified,
                    )?);
                }
            }
        }
        {
            let views = transition_views.map_or_else(
                || workspace_views(workspace_models, workspace_active, self.size, view_mode),
                <[WorkspaceView]>::to_vec,
            );
            let elements = views
                .iter()
                .map(|view| renderer.workspace_element(&workspaces[view.index], view, self.scale))
                .collect::<Result<Vec<_>, _>>()?;
            let force_owned_cursor =
                overview_uses_default_cursor(view_mode) || cursor_shape != CursorShape::Arrow;
            let cursor_location = compositor_cursor_location(pointer_location, cursor_shape);
            let named_cursor = ((!self.cursor.as_ref().is_some_and(|c| c.visible()))
                && (force_owned_cursor || matches!(cursor_image, CursorImageStatus::Named(_))))
            .then(|| {
                MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    cursor_location.to_physical(self.scale),
                    cursor_buffer,
                    None,
                    None,
                    None,
                    Kind::Cursor,
                )
            })
            .transpose()?;
            let surface_cursor: Vec<WaylandSurfaceRenderElement<R>> =
                if !force_owned_cursor && let CursorImageStatus::Surface(surface) = cursor_image {
                    let hotspot = with_states(surface, |states| {
                        states
                            .data_map
                            .get::<CursorImageSurfaceData>()
                            .map(|attributes| attributes.lock().unwrap().hotspot)
                            .unwrap_or_default()
                    });
                    let location = (
                        (pointer_location.x - f64::from(hotspot.x)).round() as i32,
                        (pointer_location.y - f64::from(hotspot.y)).round() as i32,
                    );
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        Point::<i32, Logical>::from(location).to_physical_precise_round(self.scale),
                        self.scale,
                        1.0,
                        Kind::Cursor,
                    )
                } else {
                    Vec::new()
                };
            let dnd_icon: Vec<WaylandSurfaceRenderElement<R>> = dnd_icon
                .map(|surface| {
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        dnd_icon_origin(pointer_location).to_physical_precise_round(self.scale),
                        self.scale,
                        1.0,
                        Kind::Cursor,
                    )
                })
                .unwrap_or_default();
            let native_elements: Vec<WaylandSurfaceRenderElement<R>> = native_shell
                .iter()
                .flat_map(|(surface, geometry)| {
                    let origin = surface_tree_origin(*geometry, xdg_window_geometry(surface));
                    render_elements_from_surface_tree(
                        renderer,
                        surface,
                        Point::<i32, Logical>::from(origin).to_physical_precise_round(self.scale),
                        self.scale,
                        1.0,
                        Kind::Unspecified,
                    )
                })
                .collect();
            let mut frame = renderer.render(target, self.physical_size, Transform::Normal)?;
            // Overview intentionally leaves background around its Workspace
            // cards, so cursor-only damage must restore those uncovered pixels
            // before the visible elements are composited.
            if screensaver.is_none() {
                frame.clear(Color32F::new(0.035, 0.028, 0.025, 1.0), &damage)?;
                if let Some(chrome) = overview_chrome {
                    draw_render_elements(&mut frame, self.scale, &[chrome], &damage)?;
                }
                draw_render_elements(&mut frame, self.scale, &elements, &damage)?;
                if let Some(overlay) = overview_hover {
                    draw_render_elements(&mut frame, 1.0, &[overlay], &damage)?;
                }
                if let Some(menu) = overview_menu {
                    draw_render_elements(&mut frame, self.scale, &[menu], &damage)?;
                }
                if let Some(confirmation) = confirmation {
                    draw_render_elements(&mut frame, self.scale, &[confirmation], &damage)?;
                }

                draw_render_elements(&mut frame, self.scale, &native_elements, &damage)?;
                if let Some(notice) = zoom_notice {
                    draw_render_elements(&mut frame, self.scale, &[notice], &damage)?;
                }
                if let Some(toasts) = notification_toasts {
                    draw_render_elements(&mut frame, self.scale, &[toasts], &damage)?;
                }
                if let Some(cursor) = named_cursor {
                    draw_render_elements(&mut frame, self.scale, &[cursor], &damage)?;
                }
                draw_render_elements(&mut frame, self.scale, &dnd_icon, &damage)?;
                draw_render_elements(&mut frame, self.scale, &surface_cursor, &damage)?;
            }
            if screensaver.is_some() {
                // Missing, failed or warming-up frames must never reveal a Workspace.
                frame.clear(Color32F::BLACK, &damage)?;
                draw_render_elements(&mut frame, 1.0, &saver_elements, &damage)?;
            }
            draw_render_elements(&mut frame, self.scale, &session_transition, &damage)?;
            if let Some(transition) = sleep_transition {
                draw_render_elements(&mut frame, self.scale, &[transition], &damage)?;
            }
            if self.privacy {
                for h in self.heads.iter().skip(1) {
                    frame.clear(Color32F::BLACK, &[h.tile.area])?;
                }
            }
            frame.finish()?.wait()?;
        }
        Ok(damage)
    }
}

impl Drop for DirectOutput {
    fn drop(&mut self) {
        self.cursor = None;
        if let Some(device) = &self.device {
            for head in &mut self.heads {
                if device.is_active() {
                    let _ = device.set_crtc(head.crtc, None, (0, 0), &[], None);
                }
            }
        }
    }
}

mod headless;
mod idle;
mod idle_integration;
mod native_shell;
mod portal_dialogs;
mod runtime_owner;
mod workspace_creation;
use native_shell::NativeShell;

struct State {
    idle_runtime: idle::Runtime,
    hardware_keys: hardware_keys::Worker,
    held_hardware_keys: hardware_keys::HeldKeys,
    hardware_notice_id: Option<u64>,
    shortcut_recording_until: Option<Instant>,
    power_key_inhibitor: Option<PowerKeyInhibitor>,
    power_key_inhibitor_retry_at: Option<Instant>,
    power_key_inhibitor_next_check: Instant,
    native_shell: NativeShell,
    greeter_mode: bool,
    session_lock: Option<SessionLock>,
    screensaver: screensaver::Controller,
    active_screensaver: ScreensaverKind,
    screensaver_preview: Option<ScreensaverPreview>,
    legacy_lock_idle_seconds: Option<u32>,
    lock_client: Option<ClientId>,
    host_portal_client: Option<ClientId>,
    portal_dialogs: portal_dialogs::PortalDialogs,
    display_handle: DisplayHandle,
    wayland_display: OsString,
    compositor_state: CompositorState,
    xdg_shell_state: XdgShellState,
    shm_state: ShmState,
    _fractional_scale_manager_state: FractionalScaleManagerState,
    _viewporter_state: ViewporterState,
    _output_manager_state: OutputManagerState,
    data_device_state: DataDeviceState,
    primary_selection_state: PrimarySelectionState,
    clipboard_cache: ClipboardCache,
    clipboard_context: Option<ClipboardContext>,
    clipboard_workspace: Option<usize>,
    clipboard_active_entries: HashMap<ClipboardContext, String>,
    pending_clipboard_capture: Option<PendingClipboardCapture>,
    clipboard_captures: HashMap<u64, ClipboardCaptureAccumulator>,
    clipboard_results: Arc<Mutex<Vec<ClipboardReadResult>>>,
    next_clipboard_capture_id: u64,
    seat_state: SeatState<Self>,
    seat: Seat<Self>,
    touch: touch::Contacts,
    gestures: gestures::Gestures,
    pointer_location: Point<f64, Logical>,
    cursor_image: CursorImageStatus,
    dnd_icon: Option<WlSurface>,
    cursor_buffer: MemoryRenderBuffer,
    cursor_shape: CursorShape,
    cursor_damage: Vec<Rectangle<i32, Physical>>,
    renderer: PixmanRenderer,
    output_dirty: bool,
    full_output_damage: bool,
    scheduler: FrameScheduler,
    overview_announced: bool,
    view_mode: ViewMode,
    view_transition: Option<ViewTransition>,
    metrics: Metrics,
    last_metrics_write: Instant,
    next_content_frame_at: Instant,
    pending_input_at: Option<Instant>,
    start_time: Instant,
    session_fade_started: Option<Instant>,
    session_fade_pending: bool,
    session_handoff_announced: bool,
    _session: Option<LibSeatSession>,
    output: DirectOutput,
    monitors: Vec<displays::Monitor>,
    force_probe: bool,
    display_settings: display_settings::DisplaySettings,
    draining_flips: bool,
    rejected_layout: Option<displays::RejectedLayout>,
    routes_uncertain: bool,
    next_probe: Instant,
    disconnected: bool,
    workspace_models: Vec<Workspace>,
    workspace_active: Vec<bool>,
    workspace_supervisors: Vec<Option<WorkspaceSupervisor>>,
    workspace_runtime_policies: Vec<Option<SealedWorkspacePolicy>>,
    workspace_shells: Vec<Option<std::process::Child>>,
    session_commands: Vec<(SessionAction, Child)>,
    next_shell_check: Instant,
    shell_retry_after: HashMap<usize, Instant>,
    preferences: Preferences,
    preferences_path: PathBuf,
    machine_policy: MachinePolicy,
    machine_policy_present: bool,
    last_machine_policy_check: Instant,
    selinux_state: SelinuxState,
    workspace_buffers: Vec<WorkspaceBuffers>,
    surfaces: Vec<SurfaceRecord>,
    popups: Vec<PopupRecord>,
    client_workspaces: HashMap<ClientId, usize>,
    popup_manager: PopupManager,
    next_window_id: u64,
    next_surface_id: u64,
    pressed_serial: Option<Serial>,
    overview_click_intercepted: bool,
    overview_hovered: Option<usize>,
    overview_hover_animation: Option<OverviewHoverAnimation>,
    workspace_resource_samples: Vec<Option<WorkspaceResourceSample>>,
    resource_sampler: ResourceSampler,
    overview_context_menu: Option<OverviewContextMenu>,
    workspace_close_confirmation: Option<WorkspaceCloseConfirmation>,
    workspace_creation: Option<WorkspaceCreationState>,
    workspace_title_edit: Option<WorkspaceTitleEdit>,
    interactive_action: Option<InteractiveAction>,
    snap_preview: Option<SnapPreview>,
    compositor_resize_intercepted: bool,
    notification_toasts: Vec<NotificationToast>,
    next_notification_id: u64,
    notification_buttons: HashSet<u32>,
    permission_broker: PermissionBroker,
    disconnected_clients: Arc<Mutex<Vec<ClientId>>>,
    input_devices: Vec<LibinputDevice>,
    wheel_animation: Option<WheelAnimation>,
    zoom_notice_until: Option<Instant>,
}

struct SessionLock {
    child: std::process::Child,
    previous_view: ViewMode,
}

#[derive(Clone, Copy, Debug)]
struct ScreensaverPreview {
    kind: ScreensaverKind,
    started_at: Instant,
    exit_button_pressed: bool,
}

impl ScreensaverPreview {
    fn dismisses_on_input(&mut self, button_state: Option<ButtonState>) -> bool {
        match button_state {
            Some(ButtonState::Pressed) => {
                self.exit_button_pressed = true;
                false
            }
            Some(ButtonState::Released) => std::mem::take(&mut self.exit_button_pressed),
            None => false,
        }
    }
}

fn session_fade_alpha(started_at: Option<Instant>, now: Instant, reduced_motion: bool) -> f32 {
    let Some(started_at) = started_at else {
        return 0.0;
    };
    let duration = if reduced_motion {
        REDUCED_MOTION_SESSION_FADE_IN_DURATION
    } else {
        SESSION_FADE_IN_DURATION
    };
    let progress = now.saturating_duration_since(started_at).as_secs_f32() / duration.as_secs_f32();
    let progress = progress.clamp(0.0, 1.0);
    1.0 - progress * progress * (3.0 - 2.0 * progress)
}

#[derive(Clone)]
struct ClipboardSelectionData {
    representations: Arc<Vec<ClipboardRepresentation>>,
}

struct PendingClipboardCapture {
    context: ClipboardContext,
    workspace: usize,
    mime_types: Vec<String>,
}

struct ClipboardCaptureAccumulator {
    context: ClipboardContext,
    workspace: usize,
    remaining: usize,
    representations: Vec<ClipboardRepresentation>,
}

struct ClipboardReadResult {
    capture_id: u64,
    representation: Option<ClipboardRepresentation>,
}

impl State {
    fn choose_screensaver(&self) -> ScreensaverKind {
        let mut bytes = [0; 8];
        let sample = if File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut bytes))
            .is_ok()
        {
            u64::from_ne_bytes(bytes)
        } else {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64
        };
        self.preferences
            .choose_screensaver(&self.machine_policy, sample)
    }

    fn requested_screensaver_settings(&self) -> ScreensaverSettings {
        ScreensaverSettings {
            kind: self.preferences.screensaver,
            idle_seconds: self.preferences.screensaver_idle_seconds,
            lock_delay_seconds: self.preferences.screensaver_lock_delay_seconds,
        }
    }

    fn effective_screensaver_settings(&self) -> ScreensaverSettings {
        let mut settings = self
            .machine_policy
            .restrict_screensaver(self.requested_screensaver_settings());
        if let Some(maximum_idle) = self.legacy_lock_idle_seconds {
            settings.idle_seconds = settings.idle_seconds.min(maximum_idle);
            settings.lock_delay_seconds = Some(0);
        }
        settings
    }

    fn lock_surface_ready(&self) -> bool {
        // A mapped form without a buffer would leave the desktop in view.
        self.lock_client.as_ref().is_some_and(|client| {
            self.surfaces.iter().any(|record| {
                record.workspace == 0
                    && matches!(record.role, SurfaceRole::Modal(_))
                    && &record.client == client
                    && with_renderer_surface_state(&record.surface, |state| {
                        state.buffer().is_some()
                    })
                    .unwrap_or(false)
            })
        })
    }

    fn lock_session(&mut self) -> Result<(), String> {
        self.clear_window_previews();
        if self.greeter_mode || self.session_lock.is_some() {
            return Ok(());
        }
        self.cancel_touch();
        self.screensaver.lock();
        self.output_dirty = true;
        self.full_output_damage = true;
        let child = spawn_session_locker(&self.wayland_display)
            .map_err(|error| format!("The screen lock could not be started: {error}"))?;
        let previous_view = self.view_mode;
        self.session_lock = Some(SessionLock {
            child,
            previous_view,
        });
        self.lock_client = None;
        self.workspace_models[0].set_rail_width(0);
        self.view_mode = ViewMode::Workspace(0);
        self.view_transition = None;
        // The unlock form lives in the first Workspace, which is not drawn while
        // another one is in view.
        self.sync_visibility();
        self.output_dirty = true;
        self.full_output_damage = true;
        report_locked_hint(true);
        tracing::info!("session lock started");
        Ok(())
    }

    fn advance_session_lock(&mut self) {
        let Some(lock) = self.session_lock.as_mut() else {
            return;
        };
        let status = match lock.child.try_wait() {
            Ok(Some(status)) => status,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(?error, "could not inspect session lock");
                return;
            }
        };
        if status.success() {
            let previous_view = lock.previous_view;
            self.cancel_touch();
            self.session_lock = None;
            self.lock_client = None;
            self.workspace_models[0].set_modal(None);
            self.workspace_models[0].set_rail(
                self.preferences.workspace_rails[0].0,
                self.preferences.workspace_rails[0].1,
            );
            self.view_mode = previous_view;
            self.sync_visibility();
            self.screensaver.unlock(Instant::now());
            self.output_dirty = true;
            self.full_output_damage = true;
            report_locked_hint(false);
            tracing::info!("session lock released after PAM reauthentication");
            return;
        }
        tracing::warn!(
            ?status,
            "session lock exited without authentication; restarting"
        );
        match spawn_session_locker(&self.wayland_display) {
            Ok(child) => {
                lock.child = child;
                self.lock_client = None;
            }
            Err(error) => tracing::error!(?error, "could not restart required session lock"),
        }
    }

    fn advance_screensaver(&mut self, now: Instant) {
        if self.greeter_mode || self.session_lock.is_some() || self.screensaver_preview.is_some() {
            return;
        }
        if self.screensaver.phase() == screensaver::Phase::Locked {
            self.output_dirty = true;
            self.full_output_damage = true;
            if let Err(error) = self.lock_session() {
                tracing::error!(%error, "required session lock restart failed closed");
            }
            return;
        }
        if self.saver_inhibited() {
            return;
        }
        let settings = self.effective_screensaver_settings();
        match self.screensaver.advance(now, settings) {
            screensaver::Advance::None => {}
            screensaver::Advance::Started => {
                self.cancel_touch();
                self.active_screensaver = self.choose_screensaver();
                self.output_dirty = true;
                self.full_output_damage = true;
                tracing::info!(
                    screensaver = self.active_screensaver.label(),
                    "screensaver started"
                );
            }
        }
    }

    fn workspace_for_process(&mut self, pid: u32) -> Option<usize> {
        if self
            .session_lock
            .as_ref()
            .is_some_and(|lock| lock.child.id() == pid)
        {
            return Some(0);
        }
        if let Some(workspace) = self.shell_workspace_for_pid(pid) {
            return Some(workspace);
        }
        if self.greeter_mode {
            return Some(0);
        }
        let processes = read_process_tree().ok()?;
        let roots =
            self.workspace_supervisors
                .iter()
                .enumerate()
                .filter_map(|(workspace, supervisor)| {
                    supervisor
                        .as_ref()
                        .map(|supervisor| (workspace, supervisor.id()))
                });
        workspace_for_process_tree(pid, roots, &processes)
    }

    fn shell_workspace_for_pid(&mut self, pid: u32) -> Option<usize> {
        if self
            .native_shell
            .child
            .as_mut()
            .is_some_and(|child| child.id() == pid && matches!(child.try_wait(), Ok(None)))
        {
            return Some(0);
        }
        self.workspace_shells
            .iter_mut()
            .enumerate()
            .find_map(|(workspace, shell)| {
                let child = shell.as_mut()?;
                match child.try_wait() {
                    Ok(None) if child.id() == pid => Some(workspace),
                    Ok(None) => None,
                    Ok(Some(_)) | Err(_) => None,
                }
            })
    }

    fn clipboard_context_for_workspace(&self, workspace: usize) -> ClipboardContext {
        match self.preferences.workspace_profiles[workspace] {
            WorkspaceProfile::HostAccess => ClipboardContext::Host,
            WorkspaceProfile::Ephemeral | WorkspaceProfile::Sandboxed => {
                ClipboardContext::Disposable(workspace)
            }
        }
    }

    fn switch_clipboard_context(&mut self, workspace: Option<usize>) {
        let context = workspace.map(|workspace| self.clipboard_context_for_workspace(workspace));
        self.clipboard_workspace = workspace;
        if context == self.clipboard_context {
            return;
        }
        self.pending_clipboard_capture = None;
        self.clipboard_context = context;
        // Neither the old client nor the new one may read the other context.
        set_data_device_focus(&self.display_handle, &self.seat, None);
        clear_primary_selection(&self.display_handle, &self.seat);
        let Some(context) = context else {
            clear_data_device_selection(&self.display_handle, &self.seat);
            return;
        };
        match self.clipboard_cache.entries(context) {
            Ok(entries) if !entries.is_empty() => {
                let entry = self
                    .clipboard_active_entries
                    .get(&context)
                    .and_then(|active| entries.iter().find(|entry| entry.id == *active))
                    .unwrap_or(&entries[0]);
                self.clipboard_active_entries
                    .insert(context, entry.id.clone());
                let representations = Arc::new(entry.representations.clone());
                let mime_types = representations
                    .iter()
                    .map(|representation| representation.mime_type.clone())
                    .collect();
                set_data_device_selection(
                    &self.display_handle,
                    &self.seat,
                    mime_types,
                    ClipboardSelectionData { representations },
                );
            }
            Ok(_) => clear_data_device_selection(&self.display_handle, &self.seat),
            Err(error) => {
                tracing::warn!(?error, "could not load the clipboard context");
                clear_data_device_selection(&self.display_handle, &self.seat);
            }
        }
    }

    fn install_clipboard_entry(&mut self, entry: ClipboardEntry) {
        if let Some(context) = self.clipboard_context {
            self.clipboard_active_entries
                .insert(context, entry.id.clone());
        }
        let representations = Arc::new(entry.representations);
        let mime_types = representations
            .iter()
            .map(|representation| representation.mime_type.clone())
            .collect();
        set_data_device_selection(
            &self.display_handle,
            &self.seat,
            mime_types,
            ClipboardSelectionData { representations },
        );
    }

    fn clipboard_preview(entry: &ClipboardEntry) -> String {
        let representation = entry
            .representations
            .iter()
            .find(|representation| representation.mime_type.starts_with("text/plain"))
            .or_else(|| entry.representations.first());
        let text = representation
            .and_then(|representation| std::str::from_utf8(&representation.data).ok())
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "Clipboard item".to_owned());
        text.chars().take(80).collect()
    }

    fn clipboard_metadata(entry: &ClipboardEntry) -> (&str, &str, usize) {
        let representation = entry
            .representations
            .iter()
            .find(|representation| representation.mime_type.starts_with("image/"))
            .or_else(|| {
                entry
                    .representations
                    .iter()
                    .find(|representation| representation.mime_type.starts_with("text/plain"))
            })
            .or_else(|| entry.representations.first());
        representation
            .map(|representation| {
                (
                    if representation.mime_type.starts_with("image/") {
                        "image"
                    } else if representation.mime_type.starts_with("text/") {
                        "text"
                    } else {
                        "data"
                    },
                    representation.mime_type.as_str(),
                    representation.data.len(),
                )
            })
            .unwrap_or(("data", "application/octet-stream", 0))
    }

    fn begin_pending_clipboard_capture(&mut self) {
        let Some(pending) = self.pending_clipboard_capture.take() else {
            return;
        };
        if self.clipboard_context != Some(pending.context)
            || self.clipboard_workspace != Some(pending.workspace)
        {
            return;
        }
        let capture_id = self.next_clipboard_capture_id;
        self.next_clipboard_capture_id = self.next_clipboard_capture_id.wrapping_add(1);
        let mut requested = 0;
        for mime_type in pending.mime_types.into_iter().take(8) {
            let Ok((mut reader, writer)) = UnixStream::pair() else {
                continue;
            };
            if request_data_device_client_selection(&self.seat, mime_type.clone(), writer.into())
                .is_err()
            {
                continue;
            }
            requested += 1;
            let results = self.clipboard_results.clone();
            thread::spawn(move || {
                let _ = reader.set_read_timeout(Some(Duration::from_secs(2)));
                let mut data = Vec::new();
                let representation = match Read::by_ref(&mut reader)
                    .take((MAX_ENTRY_BYTES + 1) as u64)
                    .read_to_end(&mut data)
                {
                    Ok(_) if data.len() <= MAX_ENTRY_BYTES => {
                        Some(ClipboardRepresentation { mime_type, data })
                    }
                    _ => None,
                };
                results.lock().unwrap().push(ClipboardReadResult {
                    capture_id,
                    representation,
                });
            });
        }
        if requested > 0 {
            self.clipboard_captures.insert(
                capture_id,
                ClipboardCaptureAccumulator {
                    context: pending.context,
                    workspace: pending.workspace,
                    remaining: requested,
                    representations: Vec::new(),
                },
            );
        }
    }

    fn finish_clipboard_captures(&mut self) {
        let results = std::mem::take(&mut *self.clipboard_results.lock().unwrap());
        let mut completed = HashSet::new();
        for result in results {
            let Some(capture) = self.clipboard_captures.get_mut(&result.capture_id) else {
                continue;
            };
            capture.remaining = capture.remaining.saturating_sub(1);
            if let Some(representation) = result.representation {
                capture.representations.push(representation);
            }
            if capture.remaining == 0 {
                completed.insert(result.capture_id);
            }
        }
        for capture_id in completed {
            let Some(capture) = self.clipboard_captures.remove(&capture_id) else {
                continue;
            };
            if capture.representations.is_empty() {
                continue;
            }
            let Ok(entry) = ClipboardEntry::new(capture.workspace, capture.representations) else {
                tracing::warn!(
                    workspace = capture.workspace + 1,
                    "clipboard entry exceeded bounds"
                );
                continue;
            };
            if let Err(error) = self.clipboard_cache.store(capture.context, &entry) {
                tracing::warn!(?error, "could not persist clipboard history");
            } else if self.clipboard_context == Some(capture.context) {
                self.clipboard_active_entries
                    .insert(capture.context, entry.id.clone());
                let representations = Arc::new(entry.representations);
                let mime_types = representations
                    .iter()
                    .map(|representation| representation.mime_type.clone())
                    .collect();
                set_data_device_selection(
                    &self.display_handle,
                    &self.seat,
                    mime_types,
                    ClipboardSelectionData { representations },
                );
            }
        }
    }

    fn overview_workspace_summary(&self, workspace: usize) -> OverviewWorkspaceSummary {
        OverviewWorkspaceSummary {
            workspace,
            title: self
                .workspace_title_edit
                .as_ref()
                .filter(|edit| edit.workspace == workspace)
                .map_or_else(
                    || self.preferences.workspace_names[workspace].clone(),
                    |edit| edit.input.clone(),
                ),
            editing_title: self
                .workspace_title_edit
                .as_ref()
                .is_some_and(|edit| edit.workspace == workspace),
            title_selection: self
                .workspace_title_edit
                .as_ref()
                .filter(|edit| edit.workspace == workspace)
                .map(|edit| (edit.caret, edit.anchor)),
            profile: self.preferences.workspace_profiles[workspace],
            root_access: self.preferences.workspace_root_access[workspace],
            network_access: self.preferences.workspace_network_access[workspace],
        }
    }

    fn begin_workspace_title_edit(&mut self, workspace: usize) {
        self.workspace_title_edit = Some(WorkspaceTitleEdit {
            workspace,
            input: self.preferences.workspace_names[workspace].clone(),
            caret: self.preferences.workspace_names[workspace].len(),
            anchor: 0,
            dragging: false,
        });
        self.overview_hover_animation = None;
        self.output_dirty = true;
        self.full_output_damage = true;
    }

    fn finish_workspace_title_edit(&mut self, save: bool) {
        let Some(edit) = self.workspace_title_edit.take() else {
            return;
        };
        if save {
            let title = normalize_workspace_title(&edit.input, edit.workspace);
            self.preferences.workspace_names[edit.workspace] = title.clone();
            self.workspace_models[edit.workspace].set_name(title);
            self.persist_preferences();
        }
        self.output_dirty = true;
        self.full_output_damage = true;
    }

    fn overview_workspace_stats(&self, workspace: usize) -> OverviewWorkspaceStats {
        let sample = self
            .workspace_resource_samples
            .get(workspace)
            .copied()
            .flatten();
        OverviewWorkspaceStats {
            app_count: sample.map_or(0, |sample| sample.app_count),
            process_count: sample.map_or(0, |sample| sample.process_count),
            cpu_tenths_percent: sample.and_then(|sample| sample.cpu_tenths_percent),
            memory_kib: sample.map_or(0, |sample| sample.memory_kib),
        }
    }

    fn refresh_workspace_resource_samples(&mut self, now: Instant) {
        let roots = self
            .workspace_supervisors
            .iter()
            .enumerate()
            .filter_map(|(workspace, supervisor)| {
                supervisor
                    .as_ref()
                    .map(|supervisor| (workspace, supervisor.id()))
            })
            .collect::<Vec<_>>();
        let Some(snapshots) = self.resource_sampler.poll(now, roots) else {
            return;
        };
        let mut counts_changed = false;
        for (workspace, snapshot) in snapshots {
            counts_changed |= self.workspace_resource_samples[workspace].map_or(0, |s| s.app_count)
                != snapshot.app_count;
            let cpu_tenths_percent = self.workspace_resource_samples[workspace]
                .and_then(|previous| cpu_tenths_percent(previous, snapshot));
            self.workspace_resource_samples[workspace] = Some(WorkspaceResourceSample {
                total_cpu_ticks: snapshot.total_cpu_ticks,
                workspace_cpu_ticks: snapshot.workspace_cpu_ticks,
                cpu_tenths_percent,
                memory_kib: snapshot.memory_kib,
                app_count: snapshot.app_count,
                process_count: snapshot.process_count,
            });
        }
        if self.view_mode == ViewMode::Overview
            && (counts_changed || self.overview_hovered.is_some())
        {
            self.output_dirty = true;
            // Statistics affect only the hover patch. App counts also change captions.
            self.full_output_damage |= counts_changed;
        }
    }

    fn overview_hover_frame(&mut self, now: Instant) -> Option<OverviewHoverFrame> {
        if self.view_transition.is_some() {
            return None;
        }
        if self.preferences.reduced_motion {
            self.overview_hover_animation = None;
            return self.overview_hovered.map(|workspace| OverviewHoverFrame {
                summary: self.overview_workspace_summary(workspace),
                stats: self.overview_workspace_stats(workspace),
                opacity_percent: 100,
            });
        }
        if let Some(animation) = self.overview_hover_animation.clone() {
            let finished = animation.is_finished(now);
            let opacity = if finished {
                animation.to_opacity
            } else {
                animation.opacity_at(now)
            };
            if finished {
                self.overview_hover_animation = None;
            }
            if opacity <= 0.0 {
                return None;
            }
            return Some(OverviewHoverFrame {
                summary: animation.summary.clone(),
                stats: self.overview_workspace_stats(animation.summary.workspace),
                opacity_percent: (opacity * 100.0).round().clamp(1.0, 100.0) as u8,
            });
        }
        self.overview_hovered.map(|workspace| OverviewHoverFrame {
            summary: self.overview_workspace_summary(workspace),
            stats: self.overview_workspace_stats(workspace),
            opacity_percent: 100,
        })
    }

    fn set_overview_hovered(&mut self, hovered: Option<usize>) {
        if self.overview_hovered == hovered {
            return;
        }
        let now = Instant::now();
        let current = self.overview_hover_frame(now);
        self.overview_hovered = hovered;
        self.overview_hover_animation = if self.preferences.reduced_motion {
            None
        } else if let Some(workspace) = hovered {
            let summary = self.overview_workspace_summary(workspace);
            Some(OverviewHoverAnimation {
                summary: summary.clone(),
                started_at: now,
                from_opacity: current
                    .filter(|frame| frame.summary == summary)
                    .map_or(0.0, |frame| frame.opacity()),
                to_opacity: 1.0,
            })
        } else {
            current.map(|frame| OverviewHoverAnimation {
                summary: frame.summary.clone(),
                started_at: now,
                from_opacity: frame.opacity(),
                to_opacity: 0.0,
            })
        };
        self.output_dirty = true;
    }

    fn requested_workspace_policy(&self, workspace: usize) -> io::Result<WorkspacePolicy> {
        let id = u32::try_from(workspace + 1)
            .ok()
            .and_then(|id| PlatformWorkspaceId::new(id).ok())
            .ok_or_else(|| io::Error::other("Workspace identifier overflow"))?;
        let policy = WorkspacePolicy::new(id)
            .with_profile(self.preferences.workspace_profiles[workspace])
            .with_root_access(self.preferences.workspace_root_access[workspace])
            .with_network_access(self.preferences.workspace_network_access[workspace]);
        let policy = self.preferences.workspace_disabled_capabilities[workspace]
            .iter()
            .copied()
            .fold(policy, WorkspacePolicy::with_capability_disabled);
        Ok(self.preferences.workspace_shares[workspace]
            .iter()
            .cloned()
            .fold(policy, WorkspacePolicy::with_share))
    }

    fn sealed_workspace_policy(&self, workspace: usize) -> io::Result<SealedWorkspacePolicy> {
        self.selinux_state
            .satisfies(&self.machine_policy)
            .map_err(io::Error::other)?;
        self.machine_policy
            .restrict(self.requested_workspace_policy(workspace)?)
            .map_err(io::Error::other)?
            .seal()
            .map_err(io::Error::other)
    }

    fn reload_configuration(&mut self) -> Result<(), String> {
        use outpost_platform::config::{self, Document};
        let user = config::read(&self.preferences_path, false).map_err(|e| e.to_string())?;
        let system = config::system().map_err(|e| e.to_string())?;
        let mut effective = user.effective(&system);
        // Runtime state belongs to the running model, never to a CLI preference edit.
        effective.state = Document::from_legacy(&self.preferences.serialize()).state;
        effective.validate_combination().map_err(|e| e.to_string())?;
        let candidate = Preferences::parse_config(&effective.legacy()).map_err(|e| e.to_string())?;
        if candidate == self.preferences {
            return Ok(());
        }
        let previous = self.preferences.clone();
        // Parsed settings are one coherent snapshot. No persistence of enforced values.
        self.preferences = candidate;
        publish_desktop_settings(
            self.preferences.appearance,
            self.preferences.application_scale_percent,
            self.preferences.theme,
            self.preferences.accent,
        )
        .map_err(|e| e.to_string())?;
        publish_accessibility_settings(
            self.preferences.reduced_motion,
            self.preferences.high_contrast,
        )
        .map_err(|e| e.to_string())?;
        if previous.natural_scroll != self.preferences.natural_scroll {
            self.apply_natural_scroll_to_devices();
        }
        if previous.idle != self.preferences.idle {
            self.idle_runtime.corners = idle::Corners::default();
        }
        if previous.overview_background != self.preferences.overview_background {
            self.apply_overview_background(&self.preferences.overview_background.clone())?;
        }
        for index in 0..self.workspace_models.len() {
            if previous.workspace_backgrounds[index]
                != self.preferences.workspace_backgrounds[index]
            {
                self.apply_workspace_background(
                    index,
                    &self.preferences.workspace_backgrounds[index].clone(),
                )?;
            }
            if previous.appearance_for(index) != self.preferences.appearance_for(index) {
                self.apply_workspace_appearance(index)?;
            }
            if previous.workspace_rails[index] != self.preferences.workspace_rails[index] {
                self.apply_workspace_rail(index, self.preferences.workspace_rails[index]);
            }
            if previous.layouts[index] != self.preferences.layouts[index]
                || previous.focus[index] != self.preferences.focus[index]
                || previous.placements[index] != self.preferences.placements[index]
            {
                self.workspace_models[index].set_layout_mode(self.preferences.layouts[index]);
                self.workspace_models[index].set_focus_policy(self.preferences.focus[index]);
                self.workspace_models[index].set_new_window_placement(self.preferences.placements[index]);
                self.configure_workspace(index);
                self.damage_workspace(index, true);
            }
        }
        self.rebuild_notification_toasts()
            .map_err(|e| e.to_string())?;
        self.full_output_damage = true;
        self.output_dirty = true;
        Ok(())
    }

    fn reload_machine_policy_if_needed(&mut self, now: Instant) {
        if now.duration_since(self.last_machine_policy_check) < Duration::from_secs(1) {
            return;
        }
        self.last_machine_policy_check = now;
        let previous = self.preferences.clone();
        if let Err(error) = self.reload_configuration() {
            self.preferences = previous;
            tracing::error!(%error, "configuration reload failed; retaining previous model and retrying");
        }
        let (candidate, present) =
            match load_optional_machine_policy(Path::new(MACHINE_POLICY_PATH), 0) {
                Ok(policy) => policy,
                Err(error) => {
                    tracing::error!(?error, "administrator policy reload failed closed");
                    return;
                }
            };
        if candidate == self.machine_policy && present == self.machine_policy_present {
            return;
        }
        if let Err(error) = self.selinux_state.satisfies(&candidate) {
            tracing::error!(%error, "administrator policy reload failed SELinux requirements");
            return;
        }
        let restrictive = candidate.restricts_more_than(&self.machine_policy);
        let workspace_restrictive = candidate.restricts_workspace_more_than(&self.machine_policy);
        let running = if workspace_restrictive {
            self.workspace_supervisors
                .iter()
                .enumerate()
                .filter_map(|(workspace, supervisor)| supervisor.as_ref().map(|_| workspace))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if workspace_restrictive {
            for &workspace in &running {
                if let Err(error) = self.stop_workspace_supervisor(workspace) {
                    tracing::error!(
                        ?error,
                        workspace = workspace + 1,
                        "could not terminate Workspace for tightened administrator policy"
                    );
                    return;
                }
            }
        }
        self.machine_policy = candidate;
        self.machine_policy_present = present;
        self.workspace_creation = None;
        if workspace_restrictive {
            for workspace in running {
                match self.start_workspace_supervisor(workspace) {
                    Ok(pid) => tracing::info!(
                        workspace = workspace + 1,
                        pid,
                        "Workspace restarted under tightened administrator policy"
                    ),
                    Err(error) => tracing::error!(
                        ?error,
                        workspace = workspace + 1,
                        "Workspace remained stopped after administrator policy tightening"
                    ),
                }
            }
            let _ = self.add_notification(
                "Administrator policy updated",
                "Running Workspaces were restarted under tighter restrictions".to_owned(),
                now,
            );
        }
        self.restart_workspace_shells_for_policy();
        tracing::info!(
            restrictive,
            policy_present = present,
            "administrator policy reloaded"
        );
        self.output_dirty = true;
        self.full_output_damage = true;
    }

    fn recover_workspace_shells(&mut self, now: Instant) {
        if self.session_lock.is_some() || now < self.next_shell_check {
            return;
        }
        self.next_shell_check = now + Duration::from_secs(1);
        for workspace in 0..self.workspace_shells.len() {
            if !self.workspace_active[workspace] {
                continue;
            }
            if let Some(child) = self.workspace_shells[workspace].as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        tracing::warn!(workspace = workspace + 1, %status, "Workspace Shell exited; restoring rail");
                        self.workspace_shells[workspace] = None;
                    }
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(
                            workspace = workspace + 1,
                            ?error,
                            "could not inspect Workspace Shell"
                        );
                        continue;
                    }
                }
            }
            if !shell_retry_due(self.shell_retry_after.get(&workspace).copied(), now) {
                continue;
            }
            self.shell_retry_after
                .insert(workspace, now + Duration::from_secs(3));
            let restored = if self.greeter_mode {
                spawn_greeter(&self.wayland_display)
            } else {
                spawn_workspace_shell(
                    workspace + 1,
                    &self.wayland_display,
                    &self.preferences,
                    self.effective_screensaver_settings(),
                    &self.machine_policy,
                    self.legacy_lock_idle_seconds,
                )
            };
            match restored {
                Ok(child) => {
                    tracing::info!(
                        workspace = workspace + 1,
                        pid = child.id(),
                        "restored Workspace Shell"
                    );
                    self.workspace_shells[workspace] = Some(child);
                    self.damage_workspace(workspace, true);
                    self.full_output_damage = true;
                }
                Err(error) => tracing::error!(
                    workspace = workspace + 1,
                    ?error,
                    "could not restore Workspace Shell; retrying"
                ),
            }
        }
    }

    /// Logind powers the computer off at the next press once the inhibitor is
    /// gone, so the helper is watched and restarted like the Workspace shells.
    /// Only `try_wait` runs here: a running child must never block the loop.
    fn keep_power_key_inhibitor(&mut self, now: Instant) {
        if self.greeter_mode || now < self.power_key_inhibitor_next_check {
            return;
        }
        self.power_key_inhibitor_next_check = now + Duration::from_secs(1);
        if let Some(inhibitor) = self.power_key_inhibitor.as_mut() {
            match inhibitor.child.try_wait() {
                Ok(None) => return,
                Ok(Some(status)) => {
                    tracing::warn!(
                        %status,
                        "the power key inhibitor was lost; logind handles the power key again"
                    );
                }
                Err(error) => {
                    tracing::warn!(?error, "could not inspect the power key inhibitor");
                }
            }
            // The lock is gone either way; the dead helper and its write end
            // must not linger.
            self.power_key_inhibitor = None;
        }
        if !shell_retry_due(self.power_key_inhibitor_retry_at, now) {
            return;
        }
        self.power_key_inhibitor_retry_at = Some(now + Duration::from_secs(30));
        // A failed start was already reported once; it retries quietly.
        if let Ok(inhibitor) = hold_power_key_inhibitor() {
            self.power_key_inhibitor = Some(inhibitor);
        }
    }

    fn restart_workspace_shells_for_policy(&mut self) {
        if self.greeter_mode {
            return;
        }
        let settings = self.effective_screensaver_settings();
        for workspace in 0..self.workspace_shells.len() {
            if let Some(mut shell) = self.workspace_shells[workspace].take() {
                let _ = shell.kill();
                let _ = shell.wait();
            }
            if !self.workspace_active[workspace] {
                continue;
            }
            match spawn_workspace_shell(
                workspace + 1,
                &self.wayland_display,
                &self.preferences,
                settings,
                &self.machine_policy,
                self.legacy_lock_idle_seconds,
            ) {
                Ok(shell) => self.workspace_shells[workspace] = Some(shell),
                Err(error) => tracing::error!(
                    ?error,
                    workspace = workspace + 1,
                    "could not restart Shell after administrator policy update"
                ),
            }
        }
    }

    fn start_workspace_supervisor(&mut self, workspace: usize) -> io::Result<u32> {
        if self.workspace_supervisors[workspace].is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Workspace supervisor is already running",
            ));
        }
        let policy = self.sealed_workspace_policy(workspace)?;
        let tint = self.workspace_buffers[workspace].tint;
        let gtk_theme = install_workspace_gtk_theme(workspace, &self.preferences, tint)?;
        let mut supervisor =
            WorkspaceSupervisor::spawn(&policy, &self.wayland_display, OsStr::new(&gtk_theme))?;
        let pid = supervisor.id();
        if let Err(error) = self.publish_workspace_policy(workspace, &policy, "running", Some(pid))
        {
            let _ = supervisor.shutdown_and_wait();
            return Err(error);
        }
        self.workspace_resource_samples[workspace] = None;
        self.workspace_supervisors[workspace] = Some(supervisor);
        self.workspace_runtime_policies[workspace] = Some(policy);
        self.ensure_host_portal();
        Ok(pid)
    }

    // The host session bus has one GTK backend. Keep it in the same domain
    // until that supervisor leaves, then hand off to another Host Access domain.
    fn ensure_host_portal(&mut self) {
        if self
            .workspace_supervisors
            .iter()
            .flatten()
            .any(|s| s.host_portal_requested())
        {
            return;
        }
        for (slot, policy) in self
            .workspace_supervisors
            .iter_mut()
            .zip(&self.workspace_runtime_policies)
        {
            if let Some(supervisor) = slot
                && policy
                    .as_ref()
                    .is_some_and(outpost_workspace::portals::uses_host_portal)
            {
                match supervisor.start_host_portal() {
                    Ok(()) => return,
                    Err(error) => tracing::warn!(%error, "could not request host GTK portal"),
                }
            }
        }
    }

    fn stop_workspace_supervisor(&mut self, workspace: usize) -> io::Result<()> {
        if let Some(mut supervisor) = self.workspace_supervisors[workspace].take() {
            supervisor.shutdown_and_wait()?;
            self.ensure_host_portal();
            if let Some(policy) = self.workspace_runtime_policies[workspace].take() {
                self.publish_workspace_policy(workspace, &policy, "stopped", None)?;
            }
        }
        Ok(())
    }

    fn reap_exited_workspace_supervisors(&mut self) {
        for workspace in 0..self.workspace_supervisors.len() {
            let status = match self.workspace_supervisors[workspace].as_mut() {
                Some(supervisor) => match supervisor.try_wait() {
                    Ok(status) => status,
                    Err(error) => {
                        tracing::error!(
                            ?error,
                            workspace = workspace + 1,
                            "could not inspect Workspace supervisor"
                        );
                        continue;
                    }
                },
                None => None,
            };
            let Some(status) = status else {
                continue;
            };
            self.workspace_supervisors[workspace] = None;
            self.ensure_host_portal();
            if let Some(policy) = self.workspace_runtime_policies[workspace].take()
                && let Err(error) =
                    self.publish_workspace_policy(workspace, &policy, "stopped", None)
            {
                tracing::error!(
                    ?error,
                    workspace = workspace + 1,
                    "could not publish stopped Workspace policy"
                );
            }
            if let Err(error) = self.add_notification(
                "Workspace stopped",
                format!("Workspace {} lost its isolation service", workspace + 1),
                Instant::now(),
            ) {
                tracing::error!(
                    ?error,
                    workspace = workspace + 1,
                    "could not show Workspace failure notification"
                );
            }
            tracing::error!(
                ?status,
                workspace = workspace + 1,
                "Workspace supervisor exited unexpectedly"
            );
        }
    }

    fn publish_workspace_policy(
        &self,
        workspace: usize,
        policy: &SealedWorkspacePolicy,
        state: &str,
        pid: Option<u32>,
    ) -> io::Result<()> {
        let path = workspace_policy_state_path(workspace);
        let temporary = path.with_extension("tmp");
        let mut contents = format!(
            "state={state}\npolicy-source={}\n",
            if self.machine_policy_present {
                "machine+user"
            } else {
                "defaults+user"
            }
        );
        if let Some(pid) = pid {
            contents.push_str(&format!("supervisor-pid={pid}\n"));
        }
        contents.push_str(policy.canonical());
        contents.push_str(&format!(
            "selinux-enabled={}\nselinux-enforcing={}\nselinux-policy={}\nselinux-context={}\n",
            self.selinux_state.enabled(),
            self.selinux_state.enforcing(),
            self.selinux_state.policy_name().unwrap_or("disabled"),
            self.selinux_state
                .process_context()
                .unwrap_or("unavailable"),
        ));
        std::fs::write(&temporary, contents)?;
        std::fs::rename(temporary, path)?;

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis();
        let mut audit = OpenOptions::new()
            .create(true)
            .append(true)
            .open(outpost_tokens::runtime_path(WORKSPACE_AUDIT_FILE))?;
        writeln!(
            audit,
            "v1\t{timestamp}\t{}\t{state}\t{}\t{}\t{}\t{}",
            workspace + 1,
            policy.profile().label(),
            policy.root_access().label(),
            policy.network_access().label(),
            pid.map_or_else(|| "-".to_owned(), |pid| pid.to_string()),
        )?;
        audit.sync_data()
    }

    fn publish_window_state(
        &self,
        workspace: usize,
        focused: Option<(usize, WindowId)>,
    ) -> io::Result<()> {
        let mut contents = String::from("v2\n");
        for window in self.workspace_models[workspace].stack() {
            let Some(record) = self.surfaces.iter().find(|record| {
                record.workspace == workspace && record.role == SurfaceRole::Client(*window)
            }) else {
                continue;
            };
            let (app_id, title) = with_states(&record.surface, |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|data| data.lock().ok())
                    .map(|data| {
                        (
                            data.app_id.clone().unwrap_or_default(),
                            data.title
                                .clone()
                                .unwrap_or_else(|| "Application window".to_owned()),
                        )
                    })
                    .unwrap_or_default()
            });
            contents.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                window.0,
                window_icon_name(&app_id),
                if self.workspace_models[workspace]
                    .is_minimized(*window)
                    .unwrap_or(false)
                {
                    "minimized"
                } else if focused == Some((workspace, *window)) {
                    "focused"
                } else {
                    "visible"
                },
                state_field(&title)
            ));
        }
        let path = window_state_path(workspace);
        if std::fs::read_to_string(&path).ok().as_deref() == Some(&contents) {
            return Ok(());
        }
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, contents)?;
        std::fs::rename(temporary, path)
    }

    fn publish_all_window_state(&self) {
        self.publish_window_focus(self.focused_client_window());
    }

    fn publish_window_focus(&self, focused: Option<(usize, WindowId)>) {
        for workspace in 0..self.workspace_models.len() {
            if let Err(error) = self.publish_window_state(workspace, focused) {
                tracing::warn!(
                    ?error,
                    workspace = workspace + 1,
                    "could not publish window state"
                );
            }
        }
    }

    fn clear_window_previews(&mut self) {
        for workspace in 0..self.workspace_models.len() {
            if self.workspace_models[workspace]
                .preview_window(None)
                .unwrap_or(false)
            {
                self.damage_workspace(workspace, false);
            }
        }
    }

    fn switch_local_desktop(&mut self, workspace: usize, desktop: u8, time: u32) {
        let point = CorePoint::new(self.pointer_location.x, self.pointer_location.y);
        if !self.workspace_models[workspace].select_desktop(point, desktop) {
            return;
        }
        for p in self.popups.iter().filter(|p| p.workspace == workspace) {
            if let Some(popup) = self.popup_manager.find_popup(&p.surface)
                && let Ok(root) = find_popup_root_surface(&popup)
            {
                let _ = PopupManager::dismiss_popup(&root, &popup);
            }
        }
        self.configure_workspace(workspace);
        let focus = self.focused_window_surface(workspace);
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        }
        self.sync_membership();
        self.send_pointer_motion(time);
        self.damage_workspace(workspace, true);
        self.publish_all_window_state();
        tracing::info!(workspace, desktop, "selected monitor desktop");
    }

    fn activate_window(&mut self, workspace: usize, window: WindowId) -> Result<(), String> {
        if !self
            .workspace_active
            .get(workspace)
            .copied()
            .unwrap_or(false)
            || !self.workspace_models[workspace].stack().contains(&window)
        {
            return Err("That window is not available.".to_owned());
        }
        let was_minimized = self.workspace_models[workspace]
            .is_minimized(window)
            .unwrap_or(false);
        if was_minimized {
            self.workspace_models[workspace]
                .set_minimized(window, false)
                .map_err(|_| "That window is not available.".to_owned())?;
            self.configure_workspace(workspace);
            self.publish_all_window_state();
        }
        self.workspace_models[workspace]
            .click_window(window)
            .map_err(|_| "That window is not available.".to_owned())?;
        self.configure_workspace(workspace);
        self.sync_membership();
        let surface = self
            .surfaces
            .iter()
            .find(|record| {
                record.workspace == workspace && record.role == SurfaceRole::Client(window)
            })
            .map(|record| record.surface.clone())
            .ok_or_else(|| "That window is not available.".to_owned())?;
        self.set_view_mode(ViewMode::Workspace(workspace), Instant::now());
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
        }
        self.damage_workspace(workspace, false);
        Ok(())
    }

    fn minimize_window(&mut self, surface: &ToplevelSurface) {
        let Some(record) = self
            .surfaces
            .iter()
            .find(|record| record.surface == *surface.wl_surface())
        else {
            return;
        };
        let SurfaceRole::Client(window) = record.role else {
            return;
        };
        let workspace = record.workspace;
        let was_focused = self.focused_client_window() == Some((workspace, window));
        if self.workspace_models[workspace]
            .set_minimized(window, true)
            .is_err()
        {
            return;
        }
        self.configure_workspace(workspace);
        if was_focused && let Some(keyboard) = self.seat.get_keyboard() {
            let next_surface = self.focused_window_surface(workspace);
            keyboard.set_focus(self, next_surface, SERIAL_COUNTER.next_serial());
        }
        self.damage_workspace(workspace, true);
        self.publish_all_window_state();
    }

    fn persist_preferences(&self) {
        if let Err(error) = self.preferences.save(&self.preferences_path) {
            tracing::warn!(?error, "could not persist Outpost preferences");
        }
    }

    fn apply_workspace_appearance(&mut self, workspace: usize) -> Result<(), String> {
        install_workspace_gtk_theme(
            workspace,
            &self.preferences,
            self.workspace_buffers[workspace].tint,
        )
        .map_err(|error| format!("Workspace theme could not be applied: {error}"))?;
        self.persist_preferences();
        self.configure_workspace(workspace);
        self.damage_workspace(workspace, true);
        self.full_output_damage = true;
        Ok(())
    }

    fn apply_application_scale(&mut self, percent: u16) -> Result<(), String> {
        if !APPLICATION_SCALE_STEPS.contains(&percent) {
            return Err("The requested application scale is not available.".to_owned());
        }
        if self.preferences.application_scale_percent == percent {
            return Ok(());
        }
        publish_desktop_settings(
            self.preferences.appearance,
            percent,
            self.preferences.theme,
            self.preferences.accent,
        )
        .map_err(|error| format!("Application scale could not be applied: {error}"))?;
        for workspace in 1..=self.workspace_models.len() {
            let profile =
                outpost_tokens::runtime_path(&format!("outpost-firefox-workspace-{workspace}"));
            prepare_firefox_profile(
                &profile,
                self.preferences.appearance_for(workspace - 1),
                self.preferences.theme_for(workspace - 1),
                self.preferences.accent_for(workspace - 1),
            )
            .map_err(|error| format!("Firefox scale could not be prepared: {error}"))?;
        }
        self.preferences.application_scale_percent = percent;
        self.persist_preferences();
        tracing::info!(percent, "shell changed application scale");
        Ok(())
    }

    fn apply_workspace_background(
        &mut self,
        workspace: usize,
        background: &str,
    ) -> Result<(), String> {
        if !valid_background_selection(background) {
            return Err("The requested Workspace background is not available.".to_owned());
        }
        let buffers = self
            .workspace_buffers
            .get_mut(workspace)
            .ok_or_else(|| "That Workspace is not available.".to_owned())?;
        buffers.wallpaper =
            create_workspace_wallpaper(self.output.physical_size, workspace, background)
                .map_err(|error| format!("Workspace background could not be applied: {error}"))?;
        buffers.tint = workspace_tint(background);
        publish_workspace_tint(workspace, buffers.tint)
            .map_err(|error| format!("Workspace palette could not be applied: {error}"))?;
        install_workspace_gtk_theme(workspace, &self.preferences, buffers.tint).map_err(
            |error| format!("Workspace application palette could not be applied: {error}"),
        )?;
        self.preferences.workspace_backgrounds[workspace] = background.to_owned();
        self.persist_preferences();
        // Rebuild the cached workspace, not only the final output composite.
        self.scheduler.damage(
            self.workspace_models[workspace].id(),
            core_rect(self.output.size),
            true,
        );
        self.output_dirty = true;
        self.full_output_damage = true;
        Ok(())
    }

    fn apply_overview_background(&mut self, background: &str) -> Result<(), String> {
        if !valid_background_selection(background) {
            return Err("The requested Overview background is not available.".to_owned());
        }
        self.output
            .set_overview_background(background)
            .map_err(|error| format!("Overview background could not be applied: {error}"))?;
        publish_shell_tint(
            outpost_tokens::runtime_path("outpost-workspace-0.tint"),
            workspace_tint(background),
        )
        .map_err(|error| format!("Overview controls could not update their palette: {error}"))?;
        self.preferences.overview_background = background.to_owned();
        self.persist_preferences();
        self.full_output_damage = true;
        Ok(())
    }

    fn reconfigure_monitors(&mut self) -> Result<(), String> {
        displays::publish(&mut self.monitors, &self.output, &self.display_handle);
        self.interactive_action = None;
        self.snap_preview = None;
        self.cancel_touch();
        self.reconfigure_native_shell();
        let output = core_rect(self.output.size);
        for workspace in &mut self.workspace_models {
            workspace.set_monitors(self.output.geometry());
        }
        // Monitor changes reflow ordinary modals into the work area. The lock
        // surface must still cover the entire primary, including its rail.
        if self.session_lock.is_some()
            && let Some((id, _)) = self.workspace_models[0].modal()
        {
            self.workspace_models[0].set_modal(Some((id, self.output.primary_rect())));
        }
        for index in 0..self.workspace_models.len() {
            let rail_geometry = self.workspace_models[index].rail_geometry();
            let work_area = self.workspace_models[index].work_area();
            for record in self
                .surfaces
                .iter()
                .filter(|record| record.workspace == index)
            {
                let size = match record.role {
                    SurfaceRole::Rail => Some((rail_geometry.width, rail_geometry.height)),
                    SurfaceRole::Empty => Some((work_area.width, work_area.height)),
                    SurfaceRole::Modal(_) if self.session_lock.is_some() => {
                        Some((self.output.primary_size().w, self.output.primary_size().h))
                    }
                    _ => None,
                };
                if let Some(size) = size {
                    record.toplevel.with_pending_state(|state| {
                        state.states.set(xdg_toplevel::State::Activated);
                        state.size = Some(size.into());
                    });
                    record.toplevel.send_configure();
                }
            }
            self.configure_workspace(index);
            self.scheduler
                .damage(self.workspace_models[index].id(), output, true);
        }
        self.clamp_pointer();
        self.sync_membership();
        self.persist_preferences();
        self.rebuild_notification_toasts()
            .map_err(|error| format!("Notification placement could not be updated: {error}"))?;
        self.output_dirty = true;
        self.full_output_damage = true;
        tracing::info!("display configuration updated");
        Ok(())
    }

    fn rebuild_notification_toasts(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.output.show_notification_toasts(
            &self.notification_toasts,
            self.preferences.notification_location,
        )?;
        self.output_dirty = true;
        self.full_output_damage = true;
        Ok(())
    }

    fn add_notification(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.notification_toasts.len() >= MAX_VISIBLE_NOTIFICATIONS {
            let Some(index) = self
                .notification_toasts
                .iter()
                .position(|toast| !toast.expanded)
            else {
                tracing::warn!(
                    "all visible notifications are pinned; retaining them until dismissal"
                );
                return Ok(());
            };
            self.notification_toasts.remove(index);
        }
        self.notification_toasts.push(NotificationToast {
            id: self.next_notification_id,
            title: title.into(),
            detail: detail.into(),
            remaining: self.preferences.notification_duration.value(),
            last_update: now,
            hovered: false,
            expanded: false,
        });
        self.next_notification_id = self.next_notification_id.saturating_add(1);
        self.rebuild_notification_toasts()
    }

    fn upsert_application_notification(
        &mut self,
        id: u64,
        title: String,
        detail: String,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(toast) = self
            .notification_toasts
            .iter_mut()
            .find(|toast| toast.id == id)
        {
            toast.title = title;
            toast.detail = detail;
            toast.remaining = self.preferences.notification_duration.value();
            toast.last_update = Instant::now();
            toast.hovered = false;
        } else {
            if self.notification_toasts.len() >= MAX_VISIBLE_NOTIFICATIONS {
                let Some(index) = self
                    .notification_toasts
                    .iter()
                    .position(|toast| !toast.expanded)
                else {
                    tracing::warn!(
                        id,
                        "all visible notifications are pinned; retaining them until dismissal"
                    );
                    return Ok(());
                };
                self.notification_toasts.remove(index);
            }
            self.notification_toasts.push(NotificationToast {
                id,
                title,
                detail,
                remaining: self.preferences.notification_duration.value(),
                last_update: Instant::now(),
                hovered: false,
                expanded: false,
            });
        }
        self.next_notification_id = self.next_notification_id.max(id.saturating_add(1));
        self.rebuild_notification_toasts()
    }

    fn notification_at_pointer(&self) -> Option<(usize, CoreRect)> {
        self.notification_at(self.pointer_location)
    }

    fn notification_at(&self, location: Point<f64, Logical>) -> Option<(usize, CoreRect)> {
        notification_toast_rects(
            self.output.primary_size(),
            self.preferences.notification_location,
            &self.notification_toasts,
        )
        .into_iter()
        .enumerate()
        .map(|(i, r)| (i, self.output.on_primary(r)))
        .find(|(_, frame)| frame.contains(CorePoint::new(location.x, location.y)))
    }

    fn notification_id_at(&self, location: Point<f64, Logical>) -> Option<u64> {
        self.notification_at(location)
            .map(|(index, _)| self.notification_toasts[index].id)
    }

    fn refresh_notification_toasts(
        &mut self,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let hovered = self.notification_at_pointer().map(|(index, _)| index);
        let mut changed = false;
        for (index, toast) in self.notification_toasts.iter_mut().enumerate() {
            let is_hovered = hovered == Some(index);
            changed |= toast.hovered != is_hovered;
            toast.hovered = is_hovered;
        }
        let before = self.notification_toasts.len();
        self.notification_toasts
            .retain_mut(|toast| !toast.update(now));
        changed |= before != self.notification_toasts.len();
        if changed {
            self.rebuild_notification_toasts()?;
        }
        Ok(())
    }

    fn activate_notification_at_pointer(&mut self, button: u32) -> bool {
        let Some((index, frame)) = self.notification_at_pointer() else {
            return false;
        };
        if button == 0x110 {
            let pointer = CorePoint::new(self.pointer_location.x, self.pointer_location.y);
            if notification_close_rect(frame).contains(pointer) {
                let id = self.notification_toasts[index].id;
                self.notification_toasts.remove(index);
                if let Err(error) = self.rebuild_notification_toasts() {
                    tracing::warn!(?error, id, "could not dismiss notification toast");
                }
            } else if !self.notification_toasts[index].expanded {
                self.notification_toasts[index].expanded = true;
                if let Err(error) = self.rebuild_notification_toasts() {
                    tracing::warn!(?error, "could not expand notification toast");
                }
            }
        }
        true
    }

    fn frame_is_urgent(&self) -> bool {
        self.full_output_damage
            || self.output.has_pending_damage()
            || !self.cursor_damage.is_empty()
            || self.pending_input_at.is_some()
    }

    fn recover_stalled_output(&mut self) {
        if self.disconnected || self.idle_runtime.display_asleep {
            return;
        }
        if self
            .output
            .flip_deadline
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            self.output.flip_pending = true;
        }
        let Some(device) = &self.output.device else {
            return;
        };
        let front = self.output.front;
        let gpu = self.output.gpu.as_ref();
        let heads = &self.output.heads;
        let recovery = recover_pending_flip(
            device.is_active(),
            &mut self.output.flip_pending,
            &mut self.output.flip_deadline,
            Instant::now(),
            || {
                restore_scanouts(heads, &mut self.routes_uncertain, |i, head| {
                    head.present(device, front, gpu.map(|gpu| gpu.framebuffer(i, front)))
                })
            },
        );
        match recovery {
            Some(Ok(())) => {
                self.output.waiting.clear();
                if let Some(gpu) = &mut self.output.gpu {
                    gpu.reset_pending();
                }
                self.full_output_damage = true;
                self.output_dirty = true;
                tracing::warn!("restored scanout after seat activation or missing page flip");
            }
            Some(Err(error)) => {
                tracing::warn!(?error, "scanout recovery failed; retrying in one second")
            }
            None => {}
        }
    }

    fn render_timeout(&self) -> Duration {
        if self.disconnected {
            return Duration::from_millis(150);
        }
        if let Some(wait) = blocked_output_wait(
            self.output.active(),
            self.output.flip_pending,
            self.output.flip_deadline,
            Instant::now(),
        ) {
            return wait;
        }
        let asleep = self.idle_runtime.display_asleep;
        let timeout = loop_wait(asleep, || self.render_timeout_base());
        if screensaver_worker::pending() && !asleep {
            timeout.min(Duration::from_millis(2))
        } else if self.hardware_keys.pending()
            || self.held_hardware_keys.repeating()
            || self.portal_dialogs.pending()
        {
            timeout.min(Duration::from_millis(16))
        } else {
            timeout
        }
    }
    fn render_timeout_base(&self) -> Duration {
        let now = Instant::now();
        let wheel_timeout = self
            .wheel_animation
            .map(|animation| animation.next_frame_at.saturating_duration_since(now));
        let notification_timeout = self
            .notification_toasts
            .iter()
            .filter(|toast| !toast.hovered)
            .map(|toast| toast.remaining)
            .min();
        let screensaver_timeout = (!self.saver_inhibited())
            .then(|| {
                self.screensaver
                    .next_deadline(self.effective_screensaver_settings())
            })
            .flatten()
            .map(|deadline| deadline.saturating_duration_since(now));
        let screensaver_animation_active =
            self.screensaver.active_started_at().is_some() || self.screensaver_preview.is_some();
        let animation_timeout = screensaver_animation_active
            .then_some(())
            .filter(|_| !self.preferences.reduced_motion)
            .map(|_| self.next_content_frame_at.saturating_duration_since(now));
        if defer_screensaver_frame(
            now,
            self.next_content_frame_at,
            screensaver_animation_active,
            self.preferences.reduced_motion,
            self.output_dirty || self.scheduler.frame_needed(),
            self.full_output_damage || self.pending_input_at.is_some(),
        ) {
            return wheel_timeout
                .into_iter()
                .chain(notification_timeout)
                .chain(screensaver_timeout)
                .chain(animation_timeout)
                .min()
                .unwrap_or(Duration::from_secs(1))
                .min(Duration::from_secs(1));
        }
        if self.output.flip_pending
            || self.draining_flips
            || !compositor_frame_needed(
                self.output_dirty,
                self.scheduler.frame_needed(),
                self.output.has_pending_damage(),
            )
        {
            return wheel_timeout
                .into_iter()
                .chain(notification_timeout)
                .chain(screensaver_timeout)
                .chain(animation_timeout)
                .min()
                .unwrap_or(Duration::from_secs(1))
                .min(Duration::from_secs(1));
        }
        if self.frame_is_urgent() {
            return Duration::ZERO;
        }
        let frame_timeout = frame_pacing_wait(now, self.next_content_frame_at, false);
        wheel_timeout
            .into_iter()
            .chain(screensaver_timeout)
            .chain(animation_timeout)
            .fold(frame_timeout, Duration::min)
    }

    fn advance_wheel_animation(&mut self) {
        let Some((frame, done)) = self
            .wheel_animation
            .as_mut()
            .and_then(|animation| animation.next_frame(Instant::now()))
        else {
            return;
        };
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.axis(self, frame);
            pointer.frame(self);
        }
        if done {
            self.wheel_animation = None;
        }
    }

    fn root_surface(surface: &WlSurface) -> WlSurface {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        root
    }

    fn record_for_surface(&self, surface: &WlSurface) -> Option<&SurfaceRecord> {
        let root = Self::root_surface(surface);
        self.surfaces.iter().find(|record| record.surface == root)
    }

    /// The window of this Workspace that gets the keys while the Workspace is in use.
    fn focused_window_surface(&self, workspace: usize) -> Option<WlSurface> {
        let window = self.workspace_models[workspace].focused()?;
        self.surfaces
            .iter()
            .find(|record| {
                record.workspace == workspace && record.role == SurfaceRole::Client(window)
            })
            .map(|record| record.surface.clone())
    }

    /// The surface with the keyboard has closed. The dialog of the Workspace in use
    /// gets the keys, or its focused window.
    fn focus_window_in_use(&mut self) {
        let ViewMode::Workspace(workspace) = self.view_mode else {
            return;
        };
        if self.session_lock.is_some() {
            return;
        }
        // A grab refuses another focus until its closed popups are cleared.
        self.popup_manager.cleanup();
        let dialog = self.workspace_models[workspace]
            .modal()
            .and_then(|(id, _)| {
                self.surfaces
                    .iter()
                    .find(|record| record.role == SurfaceRole::Modal(id))
            })
            .map(|record| record.surface.clone());
        let next = dialog.or_else(|| self.focused_window_surface(workspace));
        if next.is_some()
            && let Some(keyboard) = self.seat.get_keyboard()
        {
            keyboard.set_focus(self, next, SERIAL_COUNTER.next_serial());
        }
    }

    /// Whether this popup of the bar takes the keyboard with it when it closes.
    /// A tooltip never has the keyboard, and another open panel keeps it.
    fn closes_with_keyboard(&self, surface: &WlSurface) -> bool {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return false;
        };
        let Some(closing) = self
            .popups
            .iter()
            .find(|popup| popup.surface == *surface && popup.role == PopupRole::Overlay)
        else {
            return false;
        };
        let tooltip = !closing.is_panel() && !keyboard.is_grabbed();
        let another_panel = self.popups.iter().any(|popup| {
            popup.workspace == closing.workspace && popup.id != closing.id && popup.is_panel()
        });
        if tooltip || another_panel {
            return false;
        }
        let focus = keyboard.current_focus();
        focus.as_ref() == Some(surface)
            || self.direct_surface_role(focus.as_ref()) == Some(SurfaceRole::Rail)
    }

    fn focused_client_window(&self) -> Option<(usize, WindowId)> {
        let surface = self.seat.get_keyboard()?.current_focus()?;
        self.client_window_for_surface(&surface)
    }

    fn client_window_for_surface(&self, surface: &WlSurface) -> Option<(usize, WindowId)> {
        let root = Self::root_surface(surface);
        if let Some(record) = self.surfaces.iter().find(|record| record.surface == root)
            && let SurfaceRole::Client(window) = record.role
        {
            return Some((record.workspace, window));
        }
        self.popups
            .iter()
            .find(|popup| popup.surface == root)
            .and_then(|popup| match popup.role {
                PopupRole::Client(window) => Some((popup.workspace, window)),
                PopupRole::Overlay | PopupRole::Modal(_) => None,
            })
    }

    fn popup_parent_context(&self, parent: &WlSurface) -> Option<(usize, PopupRole, CorePoint)> {
        if let Some(popup) = self.popups.iter().find(|popup| popup.surface == *parent) {
            return Some((
                popup.workspace,
                popup.role,
                CorePoint::new(f64::from(popup.geometry.x), f64::from(popup.geometry.y)),
            ));
        }
        let record = self
            .surfaces
            .iter()
            .find(|record| record.surface == *parent)?;
        match record.role {
            SurfaceRole::Client(window) => {
                let geometry = self.workspace_models[record.workspace].window_geometry(window)?;
                Some((
                    record.workspace,
                    PopupRole::Client(window),
                    CorePoint::new(f64::from(geometry.x), f64::from(geometry.y)),
                ))
            }
            SurfaceRole::Rail => Some((
                record.workspace,
                PopupRole::Overlay,
                CorePoint::new(
                    self.workspace_models[record.workspace].rail_geometry().x as f64,
                    self.workspace_models[record.workspace].rail_geometry().y as f64,
                ),
            )),
            SurfaceRole::Empty => Some((
                record.workspace,
                PopupRole::Overlay,
                CorePoint::new(
                    f64::from(self.workspace_models[record.workspace].work_area().x),
                    f64::from(self.workspace_models[record.workspace].work_area().y),
                ),
            )),
            SurfaceRole::Modal(owner) => {
                let (_, geometry) = self.workspace_models[record.workspace].modal()?;
                Some((
                    record.workspace,
                    PopupRole::Modal(owner),
                    CorePoint::new(f64::from(geometry.x), f64::from(geometry.y)),
                ))
            }
            SurfaceRole::Pending => None,
        }
    }

    fn remove_popup_surface(&mut self, surface: &WlSurface) {
        self.cancel_touch_surface(surface);
        let Some(index) = self
            .popups
            .iter()
            .position(|popup| popup.surface == *surface)
        else {
            return;
        };
        let popup = self.popups.remove(index);
        match popup.role {
            PopupRole::Client(_) => {
                let _ = self.workspace_models[popup.workspace].remove_popup(popup.id);
            }
            PopupRole::Overlay | PopupRole::Modal(_) => {
                let _ = self.workspace_models[popup.workspace].remove_overlay(popup.id);
            }
        }
        self.damage_workspace(popup.workspace, false);
    }

    fn dismiss_overlay_popups_outside_target(&mut self, target: Option<&WlSurface>) {
        let popups = self
            .popups
            .iter()
            .filter(|popup| popup.role == PopupRole::Overlay && target != Some(&popup.surface))
            .map(|popup| popup.surface.clone())
            .collect::<Vec<_>>();
        for surface in popups {
            let Some(popup) = self.popup_manager.find_popup(&surface) else {
                continue;
            };
            let Ok(root) = find_popup_root_surface(&popup) else {
                continue;
            };
            if let Err(error) = PopupManager::dismiss_popup(&root, &popup) {
                tracing::warn!(?error, "could not dismiss shell panel popup");
            }
        }
    }

    fn direct_surface_role(&self, surface: Option<&WlSurface>) -> Option<SurfaceRole> {
        let surface = surface?;
        self.surfaces
            .iter()
            .find(|record| record.surface == *surface)
            .map(|record| record.role)
    }

    /// Open each portal dialog in the Workspace of the program that asked.
    fn advance_portal_dialogs(&mut self) {
        while let Some((surface, processes)) = self.portal_dialogs.poll() {
            let workspaces = processes
                .iter()
                .map(|process| self.workspace_for_process(*process))
                .collect::<Vec<_>>();
            let Some(record_index) = self.surfaces.iter().position(|record| {
                record.surface == surface && record.role == SurfaceRole::Pending
            }) else {
                continue;
            };
            self.map_client_window(record_index, only_workspace(&workspaces));
        }
    }

    fn remove_toplevel_surface(&mut self, surface: &WlSurface) {
        self.cancel_touch_surface(surface);
        self.portal_dialogs.remove(surface);
        let Some(index) = self
            .surfaces
            .iter()
            .position(|record| record.surface == *surface)
        else {
            return;
        };
        let had_keyboard = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.current_focus())
            .is_some_and(|focus| Self::root_surface(&focus) == *surface);
        let record = self.surfaces.remove(index);
        let modal_changed = matches!(record.role, SurfaceRole::Modal(_));
        match record.role {
            SurfaceRole::Client(window) => {
                if self.workspace_models[record.workspace]
                    .unmap_window(window)
                    .is_ok()
                {
                    self.configure_workspace(record.workspace);
                }
            }
            SurfaceRole::Modal(_) => self.workspace_models[record.workspace].set_modal(None),
            SurfaceRole::Pending | SurfaceRole::Rail | SurfaceRole::Empty => {}
        }
        self.damage_workspace(record.workspace, false);
        if modal_changed {
            // A modal adds or removes a compositor-owned scrim outside the
            // dialog surface. Refresh both scanout buffers in full instead of
            // waiting for later pointer damage to repair the stale buffer.
            self.full_output_damage = true;
        }
        if had_keyboard {
            self.focus_window_in_use();
        }
        self.publish_all_window_state();
    }

    fn remove_client_surfaces(&mut self, clients: &[ClientId]) {
        let removed = self
            .surfaces
            .iter()
            .filter(|record| clients.contains(&record.client))
            .cloned()
            .collect::<Vec<_>>();
        self.surfaces
            .retain(|record| !clients.contains(&record.client));
        let mut affected_workspaces = Vec::new();
        let mut modal_changed = false;
        for record in removed {
            match record.role {
                SurfaceRole::Client(window) => {
                    if self.workspace_models[record.workspace]
                        .unmap_window(window)
                        .is_ok()
                        && !affected_workspaces.contains(&record.workspace)
                    {
                        affected_workspaces.push(record.workspace);
                    }
                }
                SurfaceRole::Modal(_) => {
                    self.workspace_models[record.workspace].set_modal(None);
                    modal_changed = true;
                }
                SurfaceRole::Pending | SurfaceRole::Rail | SurfaceRole::Empty => {}
            }
            self.damage_workspace(record.workspace, false);
        }
        if modal_changed {
            self.full_output_damage = true;
        }
        for workspace in affected_workspaces {
            self.configure_workspace(workspace);
        }
        let popup_surfaces = self
            .popups
            .iter()
            .filter(|popup| clients.contains(&popup.client))
            .map(|popup| popup.surface.clone())
            .collect::<Vec<_>>();
        for popup in popup_surfaces {
            self.remove_popup_surface(&popup);
        }
    }

    fn visible_workspaces(&self) -> Vec<WorkspaceId> {
        match self.view_mode {
            ViewMode::Overview => self
                .workspace_models
                .iter()
                .enumerate()
                .filter(|(index, _)| self.workspace_active[*index])
                .map(|(_, workspace)| workspace.id())
                .collect(),
            ViewMode::Workspace(index) => self
                .workspace_models
                .get(index)
                // A closed first Workspace still shows the unlock form.
                .map(Workspace::id)
                .into_iter()
                .collect(),
        }
    }

    fn sync_visibility(&mut self) {
        self.scheduler.set_visible(self.visible_workspaces());
    }

    fn prune_dead_surfaces(&mut self) {
        self.popup_manager.cleanup();
        let disconnected = {
            let mut clients = self
                .disconnected_clients
                .lock()
                .expect("disconnected client queue");
            std::mem::take(&mut *clients)
        };
        self.client_workspaces
            .retain(|client, _| !disconnected.contains(client));
        let surface_dead = |record: &SurfaceRecord| {
            !record.surface.alive() || disconnected.contains(&record.client)
        };
        let popup_dead =
            |popup: &PopupRecord| !popup.surface.alive() || disconnected.contains(&popup.client);
        let dead = self
            .surfaces
            .iter()
            .filter(|record| surface_dead(record))
            .filter_map(|record| match record.role {
                SurfaceRole::Client(window) => Some((record.workspace, window)),
                SurfaceRole::Pending
                | SurfaceRole::Rail
                | SurfaceRole::Empty
                | SurfaceRole::Modal(_) => None,
            })
            .collect::<Vec<_>>();
        let dead_modals = self
            .surfaces
            .iter()
            .filter(|record| surface_dead(record))
            .filter_map(|record| match record.role {
                SurfaceRole::Modal(_) => Some(record.workspace),
                _ => None,
            })
            .collect::<Vec<_>>();
        let had_dead_surface = self.surfaces.iter().any(surface_dead);
        let dead_popups = self
            .popups
            .iter()
            .filter(|popup| popup_dead(popup))
            .map(|popup| popup.surface.clone())
            .collect::<Vec<_>>();
        if !had_dead_surface && dead_popups.is_empty() {
            return;
        }
        self.surfaces.retain(|record| !surface_dead(record));
        let mut affected_workspaces = Vec::new();
        for (workspace, window) in dead {
            if self.workspace_models[workspace]
                .unmap_window(window)
                .is_ok()
                && !affected_workspaces.contains(&workspace)
            {
                affected_workspaces.push(workspace);
            }
        }
        for workspace in affected_workspaces {
            self.configure_workspace(workspace);
            self.damage_workspace(workspace, false);
        }
        for workspace in dead_modals {
            self.workspace_models[workspace].set_modal(None);
            self.damage_workspace(workspace, false);
        }
        for popup in dead_popups {
            self.remove_popup_surface(&popup);
        }
        self.output_dirty = true;
    }

    fn focus_input_target(&mut self, target: &ViewTarget, serial: Serial) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let focus = if let Some(owner) = input_window(target.scene) {
            let Some(parent) = self.surfaces.iter().find(|record| {
                record.workspace == target.workspace && record.role == SurfaceRole::Client(owner)
            }) else {
                return;
            };
            parent.surface.clone()
        } else {
            target.surface.clone()
        };
        keyboard.set_focus(self, Some(focus), serial);
    }

    fn view_target(&self) -> Option<ViewTarget> {
        self.view_target_at(self.pointer_location)
    }

    fn view_target_at(&self, location: Point<f64, Logical>) -> Option<ViewTarget> {
        let (workspace_index, workspace_point) = view_hit(
            &self.workspace_models,
            &self.workspace_active,
            self.output.size,
            self.view_mode,
            location,
        )?;
        let model = self.workspace_models.get(workspace_index)?;
        let target = model
            .scene_plan()
            .hit_test(CorePoint::new(workspace_point.x, workspace_point.y))?;
        let (role, geometry) = match target {
            SceneTarget::Client(window) => {
                (SurfaceRole::Client(window), model.window_geometry(window)?)
            }
            SceneTarget::Rail => (SurfaceRole::Rail, model.rail_geometry()),
            SceneTarget::EmptyState => (SurfaceRole::Empty, model.work_area()),
            SceneTarget::Popup { surface, .. } => {
                let popup = self.popups.iter().find(|popup| popup.id == surface)?;
                (SurfaceRole::Pending, popup.geometry)
            }
            SceneTarget::Overlay(surface) => {
                let popup = self.popups.iter().find(|popup| popup.id == surface)?;
                (SurfaceRole::Pending, popup.geometry)
            }
            SceneTarget::Modal(surface) => {
                let geometry = model
                    .scene_plan()
                    .entries()
                    .iter()
                    .find(|entry| entry.target == SceneTarget::Modal(surface))?
                    .geometry;
                (SurfaceRole::Modal(surface), geometry)
            }
            _ => return None,
        };
        let surface = match target {
            SceneTarget::Popup { surface, .. } | SceneTarget::Overlay(surface) => self
                .popups
                .iter()
                .find(|popup| popup.workspace == workspace_index && popup.id == surface)?
                .surface
                .clone(),
            _ => self
                .surfaces
                .iter()
                .find(|record| record.workspace == workspace_index && record.role == role)?
                .surface
                .clone(),
        };
        let origin = surface_tree_origin(geometry, xdg_window_geometry(&surface));
        // Chrome uses wl_subsurface for profile and extension bubbles. Walk
        // the rendered tree in stacking order and honor each input region.
        // Smithay subtracts the selected surface origin on event delivery.
        let (surface, origin) = if input_window(target).is_some() {
            surface_input::target(&surface, workspace_point, Point::from(origin).to_f64())?
        } else {
            (surface, Point::from(origin).to_f64())
        };
        let surface_origin = origin;
        Some(ViewTarget {
            surface,
            workspace_point,
            surface_origin,
            workspace: workspace_index,
            scene: target,
        })
    }

    fn parented_dialog_geometry(
        &self,
        surface: &WlSurface,
        parent: &WlSurface,
    ) -> Option<(usize, CoreRect)> {
        let record = self.record_for_surface(parent)?;
        let model = &self.workspace_models[record.workspace];
        let (owner, rail_dialog) = match record.role {
            SurfaceRole::Client(owner) => (owner, false),
            // Only the rail's own client may create a rail transient. Restore
            // and focus the selected app before presenting the GTK dialog.
            SurfaceRole::Rail
                if surface
                    .client()
                    .zip(parent.client())
                    .is_some_and(|(child, parent)| child.id() == parent.id()) =>
            {
                (model.focused()?, true)
            }
            _ => return None,
        };
        let work_area = model.window_work(owner);
        let (min, max) = with_states(surface, |states| {
            let cached = *states.cached_state.get::<SurfaceCachedState>().current();
            (cached.min_size, cached.max_size)
        });
        let geometry = if rail_dialog {
            let target = model.window_geometry(owner)?;
            let size = parented_dialog_rect(work_area, (min.w, min.h), (max.w, max.h));
            centered_fixed_geometry(target, (size.width, size.height), work_area)
        } else {
            parented_dialog_rect(work_area, (min.w, min.h), (max.w, max.h))
        };
        Some((record.workspace, geometry))
    }

    fn classify_toplevel(&mut self, surface: &ToplevelSurface) {
        if self.classify_native_shell(surface) {
            return;
        }
        let Some(record_index) = self
            .surfaces
            .iter()
            .position(|record| record.surface == *surface.wl_surface())
        else {
            return;
        };
        if self.surfaces[record_index].role != SurfaceRole::Pending {
            return;
        }
        let metadata = with_states(surface.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| {
                    let data = data.lock().ok()?;
                    Some((
                        data.app_id.clone(),
                        data.title.clone(),
                        data.parent.clone(),
                        data.modal,
                    ))
                })
        });
        let Some((Some(app_id), title, parent, modal_hint)) = metadata else {
            return;
        };
        let shell_workspace = app_id
            .strip_prefix("org.resf.outpost.Shell.Workspace")
            .and_then(|suffix| suffix.parse::<usize>().ok())
            .and_then(|number| number.checked_sub(1))
            .filter(|index| *index < self.workspace_models.len());
        if app_id == "org.resf.Outpost.Greeter"
            && self.session_lock.is_some()
            && self.lock_client.as_ref() == Some(&self.surfaces[record_index].client)
        {
            let geometry = self.output.primary_rect();
            let id = SurfaceId(self.next_surface_id);
            self.next_surface_id += 1;
            self.workspace_models[0].set_modal(Some((id, geometry)));
            self.surfaces[record_index].workspace = 0;
            self.surfaces[record_index].role = SurfaceRole::Modal(id);
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Activated);
                state.states.set(xdg_toplevel::State::Fullscreen);
                state.size = Some((geometry.width, geometry.height).into());
            });
            surface.send_configure();
            if let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(
                    self,
                    Some(surface.wl_surface().clone()),
                    SERIAL_COUNTER.next_serial(),
                );
            }
            self.damage_workspace(0, true);
            self.full_output_damage = true;
            tracing::info!("mapped authenticated session lock surface");
            return;
        }
        if app_id == "org.resf.Outpost.Greeter" && self.greeter_mode {
            self.surfaces[record_index].workspace = 0;
            // The greeter is the sole full-output surface in its zero-rail
            // Workspace. Reusing the Empty role keeps it in the authoritative
            // scene and input paths without ordinary client borders or window
            // placement chrome.
            self.surfaces[record_index].role = SurfaceRole::Empty;
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Activated);
                let primary = self.output.primary_size();
                state.size = Some((primary.w, primary.h).into());
            });
            surface.send_configure();
            if let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(
                    self,
                    Some(surface.wl_surface().clone()),
                    SERIAL_COUNTER.next_serial(),
                );
            }
            self.damage_workspace(0, true);
            return;
        }
        if shell_workspace.is_some() && title.is_none() {
            return;
        }
        if let Some((workspace, geometry)) = parent
            .as_ref()
            .and_then(|parent| self.parented_dialog_geometry(surface.wl_surface(), parent))
        {
            let id = SurfaceId(self.next_surface_id);
            self.next_surface_id += 1;
            self.workspace_models[workspace].set_modal(Some((id, geometry)));
            self.surfaces[record_index].workspace = workspace;
            self.surfaces[record_index].role = SurfaceRole::Modal(id);
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Activated);
                state.size = Some((geometry.width, geometry.height).into());
            });
            surface.send_configure();
            if let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(
                    self,
                    Some(surface.wl_surface().clone()),
                    SERIAL_COUNTER.next_serial(),
                );
            }
            tracing::info!(
                workspace = workspace + 1,
                modal_hint,
                "mapped parented dialog as Workspace modal"
            );
            self.damage_workspace(workspace, true);
            // The compositor-owned scrim changes pixels outside the dialog's
            // own surface damage. Force the transition into both scanouts on
            // its first frame so pointer motion is not needed to complete it.
            self.full_output_damage = true;
            return;
        }

        if let Some(workspace) = shell_workspace {
            // A transient whose target vanished must never become a second
            // rail (for example, if an app exits while confirmation opens).
            if parent.is_some() {
                surface.send_close();
                return;
            }
            self.surfaces[record_index].workspace = workspace;
            let empty = title
                .as_deref()
                .is_some_and(|title| title.starts_with("Outpost Empty Workspace"));
            self.surfaces[record_index].role = if empty {
                SurfaceRole::Empty
            } else {
                SurfaceRole::Rail
            };
            let size = if empty {
                let work_area = self.workspace_models[workspace].work_area();
                (work_area.width, work_area.height)
            } else {
                let rail = self.workspace_models[workspace].rail_geometry();
                (rail.width, rail.height)
            };
            surface.with_pending_state(|state| {
                state.states.set(xdg_toplevel::State::Activated);
                state.size = Some(size.into());
            });
            surface.send_configure();
            tracing::info!(
                workspace = workspace + 1,
                empty,
                "mapped native GTK shell surface"
            );
            self.damage_workspace(workspace, true);
            return;
        }

        if self.host_portal_client.as_ref() == Some(&self.surfaces[record_index].client) {
            self.portal_dialogs.add(surface.wl_surface());
            return;
        }
        self.map_client_window(record_index, None);
    }

    /// Map an application window, in `workspace` when the caller knows better
    /// than the client's own Workspace.
    fn map_client_window(&mut self, record_index: usize, workspace: Option<usize>) {
        let surface = self.surfaces[record_index].toplevel.clone();
        let client = self.surfaces[record_index].client.clone();
        let client_counts = (0..self.workspace_models.len())
            .map(|index| {
                self.surfaces
                    .iter()
                    .filter(|record| {
                        record.workspace == index && matches!(record.role, SurfaceRole::Client(_))
                    })
                    .count()
            })
            .collect::<Vec<_>>();
        let existing_workspace = workspace.or_else(|| self.client_workspaces.get(&client).copied());
        let workspace =
            choose_client_workspace(existing_workspace, &client_counts, &self.workspace_active)
                .expect("Outpost has a Workspace");
        self.client_workspaces.entry(client).or_insert(workspace);
        tracing::info!(
            workspace = workspace + 1,
            inherited = existing_workspace.is_some(),
            "assigned application to Workspace"
        );
        let window = WindowId(self.next_window_id);
        self.next_window_id += 1;
        let point = self
            .pointer_in_workspace(workspace)
            .unwrap_or(CorePoint::new(
                self.pointer_location.x,
                self.pointer_location.y,
            ));
        let work_area = self.workspace_models[workspace].work_at(point);
        let (app_id, preferred, min, max) = with_states(surface.wl_surface(), |states| {
            let app = states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok())
                .and_then(|data| data.app_id.clone())
                .unwrap_or_default();
            let cached = *states.cached_state.get::<SurfaceCachedState>().current();
            (
                app,
                cached.geometry.map(|rect| (rect.size.w, rect.size.h)),
                (cached.min_size.w, cached.min_size.h),
                (cached.max_size.w, cached.max_size.h),
            )
        });
        let default = if self.workspace_models[workspace].layout_mode() == LayoutMode::Floating {
            window_sizes::initial_rect(
                work_area,
                &app_id,
                self.preferences.workspace_window_sizes[workspace].get(&app_id),
                preferred,
                min,
                max,
            )
        } else {
            default_floating_rect(work_area)
        };
        let floating = exact_toplevel_size(surface.wl_surface())
            .map(|size| centered_fixed_geometry(default, size, work_area))
            .unwrap_or(default);
        self.workspace_models[workspace]
            .map_window(window, floating)
            .expect("new Wayland window maps into its Workspace");
        self.surfaces[record_index].workspace = workspace;
        self.surfaces[record_index].role = SurfaceRole::Client(window);
        let record = &self.surfaces[record_index];
        let target = record
            .fullscreen_output
            .as_ref()
            .and_then(|output| self.monitors.iter().position(|m| m.output.owns(output)));
        let _ = self.workspace_models[workspace].set_fullscreen_on_monitor(
            window,
            record.fullscreen_requested,
            target,
        );
        self.configure_workspace(workspace);
        // The keys belong to the Workspace in front. A window in another one
        // gets them when the person goes there and points at it.
        if self.session_lock.is_none()
            && self.view_mode == ViewMode::Workspace(workspace)
            && let Some(keyboard) = self.seat.get_keyboard()
        {
            keyboard.set_focus(
                self,
                Some(surface.wl_surface().clone()),
                SERIAL_COUNTER.next_serial(),
            );
        }
        self.damage_workspace(workspace, true);
        self.publish_all_window_state();
    }

    fn damage_workspace(&mut self, index: usize, callback: bool) {
        self.scheduler.damage(
            self.workspace_models[index].id(),
            core_rect(self.output.size),
            callback,
        );
        self.output_dirty = true;
    }

    fn popup_placement(
        &self,
        parent: &WlSurface,
        positioner: PositionerState,
    ) -> Option<PopupPlacement> {
        let (workspace, role, parent_origin) = self.popup_parent_context(parent)?;
        let requested = positioner.get_geometry();
        let parent_is_rail = self
            .surfaces
            .iter()
            .any(|record| record.surface == *parent && record.role == SurfaceRole::Rail);
        let workflow_panel =
            is_workflow_panel(role, parent_is_rail, requested.size.w, requested.size.h);
        let status_popup =
            is_status_popup(role, parent_is_rail, requested.size.w, requested.size.h);
        let (mut geometry, mut configured_local) = if workflow_panel {
            rail_panel_geometry(
                parent_origin,
                requested,
                self.workspace_models[workspace].work_area(),
            )
        } else if status_popup {
            rail_status_popup_geometry(
                parent_origin,
                requested,
                self.workspace_models[workspace].work_area(),
            )
        } else {
            constrain_popup_geometry(
                parent_origin,
                requested,
                match role {
                    PopupRole::Client(id) => self.workspace_models[workspace].window_bounds(id),
                    _ => self.workspace_models[workspace].work_at(parent_origin),
                },
            )
        };
        if workflow_panel || status_popup {
            let work = self.workspace_models[workspace].work_area();
            geometry = anchor_rail_popup(
                self.workspace_models[workspace].rail_edge(),
                status_popup,
                work,
                geometry,
            );
            configured_local.loc = (
                geometry.x - parent_origin.x as i32,
                geometry.y - parent_origin.y as i32,
            )
                .into();
        }
        Some(PopupPlacement {
            workspace,
            role,
            geometry,
            configured_local,
            workflow_panel,
        })
    }

    fn register_popup(&mut self, popup: &PopupSurface, positioner: PositionerState) {
        if self.native_popup(popup, positioner) {
            return;
        }
        let Some(parent) = popup.get_parent_surface() else {
            return;
        };
        let Some(PopupPlacement {
            workspace,
            role,
            geometry,
            configured_local,
            workflow_panel,
        }) = self.popup_placement(&parent, positioner)
        else {
            return;
        };
        let id = SurfaceId(self.next_surface_id);
        self.next_surface_id += 1;
        match role {
            PopupRole::Client(owner) => {
                if self.workspace_models[workspace]
                    .add_popup(id, owner, geometry)
                    .is_err()
                {
                    return;
                }
            }
            PopupRole::Overlay => self.workspace_models[workspace].add_overlay(id, geometry),
            PopupRole::Modal(owner) => {
                self.workspace_models[workspace].add_modal_overlay(id, owner, geometry)
            }
        }
        self.popups.push(PopupRecord {
            surface: popup.wl_surface().clone(),
            client: self
                .display_handle
                .get_client(popup.wl_surface().id())
                .expect("popup has a Wayland client")
                .id(),
            workspace,
            id,
            role,
            geometry,
            workflow_panel,
        });
        popup.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = configured_local;
        });
        if let Err(error) = popup.send_configure() {
            tracing::warn!(?error, "could not configure XDG popup");
        }
        self.damage_workspace(workspace, true);
    }

    fn reposition_popup(&mut self, popup: &PopupSurface, positioner: PositionerState, token: u32) {
        if self.native_popup(popup, positioner) {
            popup.send_repositioned(token);
            return;
        }
        let Some(parent) = popup.get_parent_surface() else {
            return;
        };
        let Some(PopupPlacement {
            workspace,
            role,
            geometry,
            configured_local,
            workflow_panel,
        }) = self.popup_placement(&parent, positioner)
        else {
            return;
        };
        let Some(record_index) = self
            .popups
            .iter()
            .position(|record| record.surface == *popup.wl_surface())
        else {
            return;
        };
        let id = self.popups[record_index].id;
        let result = match role {
            PopupRole::Client(_) => self.workspace_models[workspace].update_popup(id, geometry),
            PopupRole::Overlay | PopupRole::Modal(_) => {
                self.workspace_models[workspace].update_overlay(id, geometry)
            }
        };
        if result.is_err() {
            return;
        }
        self.popups[record_index].geometry = geometry;
        self.popups[record_index].workflow_panel = workflow_panel;
        popup.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = configured_local;
        });
        popup.send_repositioned(token);
        self.damage_workspace(workspace, true);
    }

    fn forward_file_query(
        &mut self,
        command: &str,
        requesting_workspace: Option<usize>,
        response_socket: &UnixStream,
    ) -> Option<Result<(), String>> {
        let words = command.split_whitespace().collect::<Vec<_>>();
        let ["v1", "file-query", workspace, kind, value] = words.as_slice() else {
            return None;
        };
        let result = (|| {
            let index = parse_workspace(workspace, self.workspace_models.len())
                .filter(|index| self.workspace_active[*index])
                .ok_or_else(|| "That Workspace is not available.".to_owned())?;
            if requesting_workspace != Some(index) {
                return Err("Files belong to another Workspace context.".to_owned());
            }
            let kind = FileQueryKind::parse(kind)
                .ok_or_else(|| "That file query is not available.".to_owned())?;
            let value =
                decode_hex(value, 4096).ok_or_else(|| "That file query is invalid.".to_owned())?;
            if kind != FileQueryKind::Locations && value.is_empty() {
                return Err("That file query is invalid.".to_owned());
            }
            let supervisor = self.workspace_supervisors[index]
                .as_ref()
                .ok_or_else(|| "The Workspace file service is not running.".to_owned())?;
            supervisor
                .file_query(FileQuery { kind, value }, response_socket.as_raw_fd())
                .map_err(|error| format!("The Workspace file query could not start: {error}"))
        })();
        Some(result)
    }

    fn apply_shell_command_for_workspace(
        &mut self,
        command: &str,
        requesting_workspace: Option<usize>,
    ) -> Result<(), String> {
        let words = command.split_whitespace().collect::<Vec<_>>();
        for key in outpost_platform::config::command_keys(&words, requesting_workspace) {
            let system = outpost_platform::config::system()
                .map_err(|e| format!("Cannot validate administrator configuration: {e}"))?;
            if system.values.contains_key(&key) {
                return Err(format!("{key} is managed by your administrator."));
            }
        }
        if let Some(capability) = shell_command_capability(&words) {
            if !self.machine_policy.capability_allowed(capability) {
                return Err(format!(
                    "{} is disabled by administrator policy.",
                    workspace_capability_title(capability)
                ));
            }
            if let Some(workspace) = requesting_workspace
                && !self
                    .workspace_runtime_policies
                    .get(workspace)
                    .and_then(Option::as_ref)
                    .ok_or_else(|| "That Workspace policy is not running.".to_owned())?
                    .capability_allowed(capability)
            {
                return Err(format!(
                    "{} is disabled by Workspace policy.",
                    workspace_capability_title(capability)
                ));
            }
        }
        match words.as_slice() {
            ["v1", "monitors", args @ ..] if requesting_workspace.is_none() => {
                self.monitor_command(args)
            }
            ["v1", "shortcut-record", mode @ ("begin" | "end")] => {
                if requesting_workspace.is_some() || !self.global_settings_visible() {
                    return Err("Open Global Settings to record a shortcut.".into());
                }
                self.shortcut_recording_until =
                    (*mode == "begin").then(|| Instant::now() + Duration::from_secs(15));
                self.held_hardware_keys = hardware_keys::HeldKeys::default();
                Ok(())
            }
            ["v1", "shortcut", action, value] => {
                if requesting_workspace.is_some() || !self.global_settings_visible() {
                    return Err("Shortcuts belong to Global Settings.".into());
                }
                let action = ShortcutAction::parse(action).ok_or("Unknown shortcut action")?;
                let binding = match *value {
                    "none" => None,
                    "default" => action.default_binding(),
                    value => Some(ShortcutBinding::parse(value).ok_or("Invalid shortcut")?),
                };
                let mut updated = self.preferences.clone();
                updated.shortcuts.set(action, binding)?;
                updated
                    .save(&self.preferences_path)
                    .map_err(|e| format!("Could not save shortcut: {e}"))?;
                self.preferences = updated;
                self.shortcut_recording_until = None;
                Ok(())
            }
            ["v1", "workspace-create", token, fields @ ..] => {
                if requesting_workspace.is_some() || !self.native_shell_visible() {
                    return Err("Workspace creation is unavailable.".into());
                }
                self.submit_workspace_creation(token, fields)
            }
            ["v1", "workspace-create-cancel", token] => {
                if requesting_workspace.is_some() {
                    return Err("Workspace creation is unavailable.".into());
                }
                self.cancel_workspace_creation(token)
            }
            ["v1", "overview-action", action] => {
                if requesting_workspace.is_some() || !self.native_shell_visible() {
                    return Err("Overview controls are not available.".into());
                }
                match *action {
                    "new-workspace" => self.open_workspace_creation(),
                    "lock" => self.apply_overview_power_action(OverviewPowerAction::Lock),
                    "logout" => self.apply_overview_power_action(OverviewPowerAction::Logout),
                    "restart" => self.apply_overview_power_action(OverviewPowerAction::Restart),
                    "power-off" => self.apply_overview_power_action(OverviewPowerAction::PowerOff),
                    _ => Err("Unknown Overview action.".into()),
                }
            }
            ["v1", "system-settings"] => self.open_native_settings(),
            ["v1", "system-settings", page] => self.open_native_settings_page(page),
            ["v1", "overview-background-for-login"] => {
                if env::var_os("OUTPOST_LOGIN_BACKGROUND_LOCKED").is_some() {
                    return Err("Login background is managed by administrator policy.".into());
                }
                update_login_background(&self.preferences.overview_background)
            }
            ["v1", "screensaver-preview"] => {
                self.held_hardware_keys = hardware_keys::HeldKeys::default();
                let now = Instant::now();
                let settings = self.effective_screensaver_settings();
                let _ = self.screensaver.input(now, settings);
                self.screensaver_preview = Some(ScreensaverPreview {
                    kind: self.choose_screensaver(),
                    started_at: now,
                    exit_button_pressed: false,
                });
                self.output_dirty = true;
                self.full_output_damage = true;
                Ok(())
            }
            ["v1", "overview"] => {
                self.set_view_mode(ViewMode::Overview, Instant::now());
                Ok(())
            }
            ["v1", "workspace", workspace] => {
                if let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                {
                    self.set_view_mode(ViewMode::Workspace(index), Instant::now());
                    Ok(())
                } else {
                    Err("That Workspace is not available.".to_owned())
                }
            }
            ["v1", "clipboard-history", workspace] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err(
                        "Clipboard history belongs to another Workspace context.".to_owned()
                    );
                }
                let context = self.clipboard_context_for_workspace(index);
                let entries = self
                    .clipboard_cache
                    .entries(context)
                    .map_err(|error| format!("Clipboard history could not be read: {error}"))?;
                let mut response = String::from("ok\n");
                for entry in entries.into_iter().take(100) {
                    let preview = Self::clipboard_preview(&entry);
                    let (kind, mime_type, bytes) = Self::clipboard_metadata(&entry);
                    let active = self
                        .clipboard_active_entries
                        .get(&context)
                        .is_some_and(|id| id == &entry.id);
                    response.push_str(&format!(
                        "{}\t{}\t{}\t{}\t{}\t{}\n",
                        entry.id,
                        u8::from(active),
                        kind,
                        bytes,
                        encode_hex_text(mime_type),
                        encode_hex_text(&preview)
                    ));
                }
                Err(format!("__response__{response}"))
            }
            ["v1", "clipboard-select", workspace, id] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err(
                        "Clipboard history belongs to another Workspace context.".to_owned()
                    );
                }
                let context = self.clipboard_context_for_workspace(index);
                let entry = self
                    .clipboard_cache
                    .select(context, id)
                    .map_err(|_| "That clipboard entry is not available.".to_owned())?;
                self.switch_clipboard_context(Some(index));
                self.install_clipboard_entry(entry);
                Ok(())
            }
            ["v1", "clipboard-clear", workspace] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err(
                        "Clipboard history belongs to another Workspace context.".to_owned()
                    );
                }
                let context = self.clipboard_context_for_workspace(index);
                self.clipboard_cache
                    .clear(context)
                    .map_err(|error| format!("Clipboard history could not be cleared: {error}"))?;
                if self.clipboard_context == Some(context) {
                    clear_data_device_selection(&self.display_handle, &self.seat);
                }
                self.clipboard_active_entries.remove(&context);
                Ok(())
            }
            ["v1", "clipboard-delete", workspace, id] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err(
                        "Clipboard history belongs to another Workspace context.".to_owned()
                    );
                }
                let context = self.clipboard_context_for_workspace(index);
                self.clipboard_cache
                    .delete(context, id)
                    .map_err(|_| "That clipboard entry is not available.".to_owned())?;
                if self
                    .clipboard_active_entries
                    .get(&context)
                    .is_some_and(|active| active == id)
                {
                    self.clipboard_active_entries.remove(&context);
                    if self.clipboard_context == Some(context) {
                        clear_data_device_selection(&self.display_handle, &self.seat);
                    }
                }
                Ok(())
            }
            ["v1", "clipboard-image", workspace, id] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err(
                        "Clipboard history belongs to another Workspace context.".to_owned()
                    );
                }
                let context = self.clipboard_context_for_workspace(index);
                let entry = self
                    .clipboard_cache
                    .select(context, id)
                    .map_err(|_| "That clipboard entry is not available.".to_owned())?;
                let image = entry
                    .representations
                    .iter()
                    .find(|representation| representation.mime_type.starts_with("image/"))
                    .ok_or_else(|| "That clipboard entry does not contain an image.".to_owned())?;
                let response = format!("ok\n{}\n", encode_hex_bytes(&image.data));
                Err(format!("__response__{response}"))
            }
            ["v1", "layout", workspace, mode] => {
                if let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                {
                    let mode = parse_layout_mode(mode);
                    if let Some(mode) = mode {
                        self.workspace_models[index].set_layout_mode(mode);
                        self.preferences.layouts[index] = mode;
                        self.persist_preferences();
                        self.configure_workspace(index);
                        self.damage_workspace(index, true);
                        self.update_cursor_shape();
                        tracing::info!(?mode, workspace = index + 1, "shell changed layout");
                        return Ok(());
                    }
                }
                Err("The requested window layout is not available.".to_owned())
            }
            ["v1", "focus", workspace, policy] => {
                if let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                {
                    let policy = parse_focus_policy(policy);
                    if let Some(policy) = policy {
                        self.workspace_models[index].set_focus_policy(policy);
                        self.preferences.focus[index] = policy;
                        self.persist_preferences();
                        self.damage_workspace(index, false);
                        tracing::info!(?policy, workspace = index + 1, "shell changed focus");
                        return Ok(());
                    }
                }
                Err("The requested focus behavior is not available.".to_owned())
            }
            ["v1", "placement", workspace, placement] => {
                if let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    && let Some(placement) = parse_new_window_placement(placement)
                {
                    self.workspace_models[index].set_new_window_placement(placement);
                    self.preferences.placements[index] = placement;
                    self.persist_preferences();
                    tracing::info!(
                        ?placement,
                        workspace = index + 1,
                        "shell changed new-window placement"
                    );
                    return Ok(());
                }
                Err("The requested new-window placement is not available.".to_owned())
            }
            ["v1", "rail-items", value] => {
                let index = requesting_workspace.ok_or("Rail settings require a Workspace.")?;
                let labels = match *value {
                    "icons" => false,
                    "labels" => true,
                    _ => return Err("Choose Icons or Labeled buttons.".to_owned()),
                };
                self.preferences.workspace_rail_labels[index] = labels;
                self.persist_preferences();
                Ok(())
            }
            ["v1", "rail-edge", value] | ["v1", "rail-size", value] => {
                let index = requesting_workspace.ok_or("Rail settings require a Workspace.")?;
                let mut rail = self.preferences.workspace_rails[index];
                if words[1] == "rail-edge" {
                    rail.0 = RailEdge::parse(value).ok_or("Unknown rail edge.")?;
                } else {
                    rail.1 = value
                        .parse::<i32>()
                        .ok()
                        .filter(|n| outpost_tokens::RAIL_SIZES.contains(n))
                        .ok_or("Rail size must be Small (44), Medium (56), or Large (68).")?;
                }
                self.apply_workspace_rail(index, rail);
                Ok(())
            }
            ["v1", "appearance", mode] => {
                let workspace =
                    requesting_workspace.ok_or("Application appearance requires a Workspace.")?;
                let mode = AppearanceMode::parse(mode).ok_or("That appearance is unavailable.")?;
                self.preferences.workspace_appearances[workspace] = Some(mode);
                self.apply_workspace_appearance(workspace)
            }
            ["v1", "theme" | "accent", _] => {
                Err("Workspace colors follow the background automatically.".to_owned())
            }
            ["v1", "workspace-background", background] => {
                let workspace = requesting_workspace.ok_or_else(|| {
                    "Workspace background changes require a Workspace.".to_owned()
                })?;
                self.apply_workspace_background(workspace, background)
            }
            ["v1", "overview-background", background] => self.apply_overview_background(background),
            ["v1", "application-scale", percent] => parse_application_scale_percent(percent)
                .ok_or_else(|| "The requested application scale is not available.".to_owned())
                .and_then(|percent| self.apply_application_scale(percent)),
            ["v1", "reduced-motion", state] => {
                let enabled = parse_enabled_state(state).ok_or_else(|| {
                    "The requested motion preference is not available.".to_owned()
                })?;
                publish_accessibility_settings(enabled, self.preferences.high_contrast)
                    .map_err(|error| format!("Reduced motion could not be applied: {error}"))?;
                self.preferences.reduced_motion = enabled;
                self.persist_preferences();
                if enabled && let Some(preview) = self.snap_preview {
                    self.damage_workspace(preview.workspace, false);
                }
                tracing::info!(enabled, "shell changed reduced motion");
                Ok(())
            }
            ["v1", "screensaver", screensaver] => {
                let screensaver = ScreensaverKind::parse(screensaver)
                    .ok_or_else(|| "The requested screensaver is not available.".to_owned())?;
                if !self.machine_policy.screensaver_allowed(screensaver) {
                    return Err("That screensaver is disabled by administrator policy.".into());
                }
                self.preferences.screensaver = screensaver;
                self.preferences.screensaver_pool = [screensaver].into_iter().collect();
                self.preferences.screensaver_random = false;
                self.persist_preferences();
                self.output_dirty = true;
                self.full_output_damage = true;
                tracing::info!(
                    screensaver = screensaver.label(),
                    "shell changed screensaver"
                );
                Ok(())
            }
            ["v1", "screensaver-layout", mode] => {
                self.preferences.screensaver_separate = match *mode {
                    "span" => false,
                    "separate" => true,
                    _ => return Err("Invalid screensaver layout.".into()),
                };
                self.persist_preferences();
                Ok(())
            }
            ["v1", "screensaver-random", mode] => {
                let enabled = match *mode {
                    "enabled" => true,
                    "disabled" => false,
                    _ => return Err("Invalid random screensaver mode.".into()),
                };
                self.preferences
                    .set_random_screensaver(enabled, &self.machine_policy)?;
                self.persist_preferences();
                Ok(())
            }
            ["v1", "screensaver-random-include", kind, mode] => {
                let kind = ScreensaverKind::parse(kind).ok_or("Unknown screensaver.")?;
                let enabled = match *mode {
                    "enabled" => true,
                    "disabled" => false,
                    _ => return Err("Invalid random screensaver selection.".into()),
                };
                self.preferences
                    .set_screensaver_included(kind, enabled, &self.machine_policy)?;
                self.persist_preferences();
                Ok(())
            }
            ["v1", "idle-setting", key, value] => {
                if requesting_workspace.is_some() || !self.global_settings_visible() {
                    return Err("Idle controls belong to Global Settings.".into());
                }
                let mut settings = self.preferences.idle.clone();
                settings.set(key, value).map_err(str::to_owned)?;
                if *key == "sleep-mode"
                    && !settings
                        .sleep_mode
                        .supported(&fs::read_to_string("/sys/power/mem_sleep").unwrap_or_default())
                {
                    return Err("Selected sleep mode is not supported by this system.".into());
                }
                if key.starts_with("hot-corner.")
                    && outpost_platform::idle::CornerAction::parse(value)
                        .is_some_and(|a| a.inhibits_saver())
                    && self.saver_inhibition_managed()
                {
                    return Err(
                        "Automatic screen locking is managed by administrator policy.".into(),
                    );
                }
                if *key == "display-sleep-seconds"
                    && settings.display_sleep_seconds.is_some()
                    && self.display_sleep_property().is_err()
                {
                    return Err("Display sleep is unavailable on this output.".into());
                }
                self.preferences.idle = settings;
                self.idle_runtime.corners = idle::Corners::default();
                self.idle_runtime.activity(Instant::now());
                self.persist_preferences();
                Ok(())
            }
            ["v1", "screensaver-idle-seconds", seconds] => {
                let seconds = parse_screensaver_idle_seconds(seconds).ok_or_else(|| {
                    "The requested screensaver idle delay is not available.".to_owned()
                })?;
                if self
                    .machine_policy
                    .maximum_screensaver_idle_seconds()
                    .is_some()
                    || self.legacy_lock_idle_seconds.is_some()
                {
                    return Err("The idle delay is managed by administrator policy.".into());
                }
                self.preferences.screensaver_idle_seconds = seconds;
                self.persist_preferences();
                tracing::info!(seconds, "shell changed screensaver idle delay");
                Ok(())
            }
            ["v1", "screensaver-lock-delay-seconds", delay] => {
                let delay = parse_screensaver_lock_delay(delay).ok_or_else(|| {
                    "The requested screen lock delay is not available.".to_owned()
                })?;
                if self.machine_policy.require_screen_lock()
                    || self
                        .machine_policy
                        .maximum_screensaver_lock_delay_seconds()
                        .is_some()
                    || self.legacy_lock_idle_seconds.is_some()
                {
                    return Err("The lock delay is managed by administrator policy.".into());
                }
                self.preferences.screensaver_lock_delay_seconds = delay;
                self.persist_preferences();
                tracing::info!(?delay, "shell changed post-screensaver lock delay");
                Ok(())
            }
            ["v1", "high-contrast", state] => {
                let enabled = parse_enabled_state(state).ok_or_else(|| {
                    "The requested contrast preference is not available.".to_owned()
                })?;
                publish_accessibility_settings(self.preferences.reduced_motion, enabled)
                    .map_err(|error| format!("High contrast could not be applied: {error}"))?;
                self.preferences.high_contrast = enabled;
                self.persist_preferences();
                tracing::info!(enabled, "shell changed high contrast");
                Ok(())
            }
            ["v1", "scroll-speed", speed] => {
                if let Some(speed) = ScrollSpeed::parse(speed) {
                    self.preferences.scroll_speed = speed;
                    self.persist_preferences();
                    tracing::info!(?speed, "shell changed scrolling speed");
                    Ok(())
                } else {
                    Err("The requested scrolling speed is not available.".to_owned())
                }
            }
            ["v1", "natural-scroll", state] => {
                let enabled = match *state {
                    "enabled" => true,
                    "disabled" => false,
                    _ => {
                        return Err(
                            "The requested scrolling direction is not available.".to_owned()
                        );
                    }
                };
                self.preferences.natural_scroll = enabled;
                self.apply_natural_scroll_to_devices();
                self.persist_preferences();
                tracing::info!(enabled, "shell changed natural scrolling");
                Ok(())
            }
            ["v1", "notification-location", location] => {
                let location = NotificationLocation::parse(location).ok_or_else(|| {
                    "The requested notification location is not available.".to_owned()
                })?;
                self.preferences.notification_location = location;
                self.persist_preferences();
                self.rebuild_notification_toasts().map_err(|error| {
                    format!("Notification location could not be applied: {error}")
                })?;
                tracing::info!(?location, "shell changed notification location");
                Ok(())
            }
            ["v1", "notification-duration", duration] => {
                let duration = NotificationDuration::parse(duration).ok_or_else(|| {
                    "The requested notification duration is not available.".to_owned()
                })?;
                self.preferences.notification_duration = duration;
                self.persist_preferences();
                tracing::info!(?duration, "shell changed notification duration");
                Ok(())
            }
            ["v1", "clock-format", format] => {
                let format = ClockFormat::parse(format)
                    .ok_or_else(|| "The requested clock format is not available.".to_owned())?;
                self.preferences.clock_format = format;
                self.persist_preferences();
                tracing::info!(?format, "shell changed clock format");
                Ok(())
            }
            ["v1", "favorite-applications"] => {
                let response = format!(
                    "ok\n{}\n",
                    self.preferences.favorite_applications.join("\t")
                );
                Err(format!("__response__{response}"))
            }
            ["v1", "favorite-application", application, state] => {
                if !is_favorite_application_id(application) {
                    return Err("That application is not available.".to_owned());
                }
                let enabled = parse_enabled_state(state)
                    .ok_or_else(|| "That favorite state is not available.".to_owned())?;
                self.preferences
                    .favorite_applications
                    .retain(|candidate| candidate != application);
                if enabled {
                    self.preferences
                        .favorite_applications
                        .push((*application).to_owned());
                }
                self.persist_preferences();
                Ok(())
            }
            ["v1", "test-notification", workspace] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                self.add_notification(
                    "Notifications are ready",
                    format!("Workspace {} · Hover to pause", index + 1),
                    Instant::now(),
                )
                .map_err(|error| format!("Notification could not be shown: {error}"))
            }
            ["v1", "application-notification", id, title, detail] => {
                let id = id
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id > 0)
                    .ok_or_else(|| "That notification identifier is invalid.".to_owned())?;
                let title = decode_hex_text(title, 120)
                    .ok_or_else(|| "That notification title is invalid.".to_owned())?;
                let detail = decode_hex_text(detail, 240)
                    .ok_or_else(|| "That notification body is invalid.".to_owned())?;
                self.upsert_application_notification(id, title, detail)
                    .map_err(|error| format!("Notification could not be shown: {error}"))
            }
            ["v1", "close-application-notification", id] => {
                let id = id
                    .parse::<u64>()
                    .ok()
                    .filter(|id| *id > 0)
                    .ok_or_else(|| "That notification identifier is invalid.".to_owned())?;
                self.notification_toasts.retain(|toast| toast.id != id);
                self.rebuild_notification_toasts()
                    .map_err(|error| format!("Notification could not be closed: {error}"))
            }
            [
                "v1",
                "permission-request",
                id,
                workspace,
                application,
                capability,
            ] => {
                let id = parse_permission_request_id(id)?;
                let workspace = workspace
                    .parse::<u32>()
                    .ok()
                    .and_then(|workspace| PlatformWorkspaceId::new(workspace).ok())
                    .ok_or_else(|| "That permission Workspace is invalid.".to_owned())?;
                let workspace_index = workspace.get() as usize - 1;
                if workspace_index >= self.workspace_active.len()
                    || !self.workspace_active[workspace_index]
                {
                    return Err("That permission Workspace is not available.".to_owned());
                }
                let application = PlatformApplicationId::parse(application)
                    .map_err(|_| "That permission application is invalid.".to_owned())?;
                let capability = Capability::parse(capability)
                    .ok_or_else(|| "That permission capability is unsupported.".to_owned())?;
                self.permission_broker
                    .request(PortalRequest {
                        id,
                        workspace,
                        application,
                        capability,
                    })
                    .map_err(|error| format!("Permission request failed: {error}"))?;
                if let Some(workspace_capability) = portal_workspace_capability(capability)
                    && !self
                        .workspace_runtime_policies
                        .get(workspace_index)
                        .and_then(Option::as_ref)
                        .ok_or_else(|| "That Workspace policy is not running.".to_owned())?
                        .capability_allowed(workspace_capability)
                {
                    self.permission_broker
                        .resolve(id, PortalDecision::Deny)
                        .map_err(|error| format!("Permission request failed closed: {error}"))?;
                }
                Ok(())
            }
            ["v1", "permission-decision", id, decision] => {
                let id = parse_permission_request_id(id)?;
                let decision = match *decision {
                    "allow-once" => PortalDecision::AllowOnce,
                    "deny" => PortalDecision::Deny,
                    "unavailable" => PortalDecision::Unavailable,
                    _ => return Err("That permission decision is unsupported.".to_owned()),
                };
                self.permission_broker
                    .resolve(id, decision)
                    .map(|_| ())
                    .map_err(|error| format!("Permission decision failed: {error}"))
            }
            ["v1", "permission-state", id, expected] => {
                let id = parse_permission_request_id(id)?;
                let expected = match *expected {
                    "pending" => RequestState::Pending,
                    "allowed-once" => RequestState::AllowedOnce,
                    "denied" => RequestState::Denied,
                    "unavailable" => RequestState::Unavailable,
                    _ => return Err("That permission state is unsupported.".to_owned()),
                };
                match self.permission_broker.state(id) {
                    Some(actual) if actual == expected => Ok(()),
                    Some(_) => Err("The permission request is in a different state.".to_owned()),
                    None => Err("That permission request is unknown.".to_owned()),
                }
            }
            ["v1", "permission-backend-unavailable"] => {
                self.permission_broker.fail_pending_unavailable();
                Ok(())
            }
            ["v1", "zoom", _] => {
                Err("Select a monitor in Global Settings > Display to change its scale.".into())
            }
            ["v1", "audio-feedback"] => {
                self.hardware_keys.audio_feedback();
                Ok(())
            }
            ["v1", "preview-window", workspace, window] => {
                let workspace = parse_workspace(workspace, self.workspace_models.len())
                    .ok_or("That Workspace is not available.")?;
                if requesting_workspace.is_some_and(|owner| owner != workspace)
                    || self.session_lock.is_some()
                    || self.view_transition.is_some()
                    || self.view_mode != ViewMode::Workspace(workspace)
                {
                    return Err("Window preview is not available here.".into());
                }
                let window = if *window == "none" {
                    None
                } else {
                    Some(WindowId(window.parse().map_err(|_| "Invalid window")?))
                };
                if window.is_some()
                    && !self.workspace_models[workspace]
                        .rail_geometry()
                        .contains(CorePoint::new(
                            self.pointer_location.x,
                            self.pointer_location.y,
                        ))
                {
                    return Err("Pointer has left the rail.".into());
                }
                if self.workspace_models[workspace]
                    .preview_window(window)
                    .map_err(|_| "That window is not available.")?
                {
                    self.damage_workspace(workspace, false);
                }
                Ok(())
            }
            ["v1", "window-action", workspace, window, action] => {
                let workspace = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or("That Workspace is not available.")?;
                if !window_process::authorized(
                    requesting_workspace,
                    workspace,
                    self.session_lock.is_some(),
                ) {
                    return Err("Window actions require the unlocked owning Workspace.".into());
                }
                let window = window
                    .parse::<u64>()
                    .map(WindowId)
                    .map_err(|_| "That window is not available.")?;
                let surface = self
                    .surfaces
                    .iter()
                    .find(|record| {
                        record.workspace == workspace && record.role == SurfaceRole::Client(window)
                    })
                    .map(|record| record.toplevel.clone())
                    .ok_or("That window is not available.")?;
                match *action {
                    "show" => self.activate_window(workspace, window)?,
                    "minimize" => self.minimize_window(&surface),
                    "close" => surface.send_close(),
                    "kill" => {
                        let client = surface
                            .wl_surface()
                            .client()
                            .ok_or("That application has exited.")?;
                        let data = client
                            .get_data::<WaylandClientState>()
                            .ok_or("Process tracking is unavailable.")?;
                        let supervisor = self.workspace_supervisors[workspace]
                            .as_ref()
                            .ok_or("That Workspace is no longer running.")?;
                        data.process
                            .kill(supervisor.id())
                            .map_err(|error| format!("Could not kill application: {error}"))?;
                    }
                    "maximize" | "restore" => {
                        if self.workspace_models[workspace].layout_mode() != LayoutMode::Floating {
                            return Err("Window sizing is managed by the tiled layout.".into());
                        }
                        if exact_toplevel_size(surface.wl_surface()).is_some() {
                            return Err("This window has a fixed size.".into());
                        }
                        self.activate_window(workspace, window)?;
                        self.set_requested_floating_placement(
                            &surface,
                            if *action == "maximize" {
                                FloatingPlacement::Maximized
                            } else {
                                FloatingPlacement::Normal
                            },
                        );
                    }
                    _ => return Err("That window action is not available.".into()),
                }
                Ok(())
            }
            ["v1", "activate-window", workspace, window] => {
                let workspace = parse_workspace(workspace, self.workspace_models.len())
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                let window = window
                    .parse::<u64>()
                    .map(WindowId)
                    .map_err(|_| "That window is not available.".to_owned())?;
                self.activate_window(workspace, window)
            }
            ["v1", "launch", workspace, application] => {
                let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                else {
                    tracing::warn!(command, "ignored launch for an unknown Workspace");
                    return Err("That Workspace is not available.".to_owned());
                };
                let Some(application) = LaunchApplication::parse(application) else {
                    tracing::warn!(command, "ignored launch for an unknown application");
                    return Err("That application is not available.".to_owned());
                };
                self.launch_application(index, application)
                    .map_err(|error| {
                        tracing::warn!(
                            ?error,
                            ?application,
                            workspace = index + 1,
                            "application launch failed"
                        );
                        format!("{} could not be opened: {error}", application.label())
                    })
            }
            ["v1", "launch-flatpak", workspace, scope, reference] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|i| self.workspace_active[*i])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err("Applications belong to another Workspace context.".to_owned());
                }
                self.launch_flatpak_application(index, scope, reference)
                    .map_err(|e| format!("Application could not be opened: {e}"))
            }
            ["v1", "launch-desktop", workspace, application_id] => {
                let Some(index) = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                else {
                    return Err("That Workspace is not available.".to_owned());
                };
                self.launch_desktop_application(index, application_id)
                    .map_err(|error| format!("That application could not be opened: {error}"))
            }
            ["v1", "open-path", workspace, path] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err("Files belong to another Workspace context.".to_owned());
                }
                let path = decode_hex(path, 4096)
                    .ok_or_else(|| "That file path is invalid.".to_owned())?;
                if path.is_empty() {
                    return Err("That file path is invalid.".to_owned());
                }
                self.open_workspace_path(index, path)
                    .map_err(|error| format!("Could not open that path: {error}"))
            }
            ["v1", "open-path-with", workspace, application, path] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err("Files belong to another Workspace context.".to_owned());
                }
                let application = LaunchApplication::parse(application)
                    .filter(|application| {
                        matches!(
                            application,
                            LaunchApplication::Terminal
                                | LaunchApplication::Browser
                                | LaunchApplication::TextEditor
                        )
                    })
                    .ok_or_else(|| "That application does not accept files.".to_owned())?;
                let path = decode_hex(path, 4096)
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| "That file path is invalid.".to_owned())?;
                self.open_workspace_path_with(index, application, path)
                    .map_err(|error| format!("Could not open that path: {error}"))
            }
            ["v1", "open-path-using", workspace, application_id, path] => {
                let index = parse_workspace(workspace, self.workspace_models.len())
                    .filter(|index| self.workspace_active[*index])
                    .ok_or_else(|| "That Workspace is not available.".to_owned())?;
                if requesting_workspace != Some(index) {
                    return Err("Files belong to another Workspace context.".to_owned());
                }
                let path = decode_hex(path, 4096)
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| "That file path is invalid.".to_owned())?;
                self.open_workspace_path_using(index, application_id, path)
                    .map_err(|error| format!("Could not open that path: {error}"))
            }
            ["v1", "session-action", action] => {
                let action = SessionAction::parse(action)
                    .ok_or_else(|| "That power action is not available.".to_owned())?;
                if action == SessionAction::Lock {
                    self.lock_session()
                } else {
                    self.start_session_action(action)
                        .map_err(|error| format!("The power action could not be started: {error}"))
                }
            }
            ["v1", "close-clients"] => {
                let clients = self
                    .surfaces
                    .iter()
                    .filter(|record| matches!(record.role, SurfaceRole::Client(_)))
                    .map(|record| {
                        (
                            record.toplevel.clone(),
                            record.client.clone(),
                            record.surface.clone(),
                        )
                    })
                    .collect::<Vec<_>>();
                for (toplevel, _, _) in &clients {
                    toplevel.send_close();
                }
                let client_ids = clients
                    .iter()
                    .map(|(_, client, _)| client.clone())
                    .collect::<Vec<_>>();
                self.remove_client_surfaces(&client_ids);
                self.last_metrics_write = Instant::now() - Duration::from_secs(1);
                if let Err(error) = self.write_metrics() {
                    tracing::warn!(?error, "could not publish client-close metrics");
                }
                tracing::info!(
                    clients = client_ids.len(),
                    "shell closed all controlled client windows"
                );
                Ok(())
            }
            _ => {
                tracing::warn!(command, "ignored invalid shell protocol command");
                Err("Outpost did not recognize that request.".to_owned())
            }
        }
    }

    fn launch_application(
        &mut self,
        workspace: usize,
        application: LaunchApplication,
    ) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);

        if application == LaunchApplication::Browser {
            let profile = outpost_tokens::runtime_path(&format!(
                "outpost-firefox-workspace-{}",
                workspace + 1
            ));
            prepare_firefox_profile(
                &profile,
                self.preferences.appearance_for(workspace),
                self.preferences.theme_for(workspace),
                self.preferences.accent_for(workspace),
            )?;
        }
        let request = LaunchRequest::new(
            application.supervisor_application(),
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        supervisor.launch(request, client_stream.as_raw_fd())?;
        tracing::info!(
            supervisor_pid = supervisor.id(),
            ?application,
            workspace = workspace + 1,
            "requested Workspace application launch"
        );
        Ok(())
    }

    fn launch_desktop_application(
        &mut self,
        workspace: usize,
        application_id: &str,
    ) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);
        let request = DesktopLaunchRequest::new(
            application_id.to_owned(),
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        supervisor.launch_desktop(request, client_stream.as_raw_fd())
    }

    fn launch_flatpak_application(
        &mut self,
        workspace: usize,
        scope: &str,
        reference: &str,
    ) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);
        let request = FlatpakLaunchRequest::new(
            scope.to_owned(),
            reference.to_owned(),
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        supervisor.launch_flatpak(request, client_stream.as_raw_fd())
    }

    fn open_workspace_path(&mut self, workspace: usize, path: Vec<u8>) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        let request = OpenPathRequest::new(
            path,
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        supervisor.open_path(request, client_stream.as_raw_fd())?;
        tracing::info!(
            supervisor_pid = supervisor.id(),
            workspace = workspace + 1,
            "requested exact Workspace path activation"
        );
        Ok(())
    }

    fn open_workspace_path_with(
        &mut self,
        workspace: usize,
        application: LaunchApplication,
        path: Vec<u8>,
    ) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);
        let request = OpenPathWithRequest::new(
            path,
            application.supervisor_application(),
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        supervisor.open_path_with(request, client_stream.as_raw_fd())?;
        Ok(())
    }

    fn open_workspace_path_using(
        &mut self,
        workspace: usize,
        application_id: &str,
        path: Vec<u8>,
    ) -> io::Result<()> {
        let (server_stream, client_stream) = UnixStream::pair()?;
        fcntl_setfd(&client_stream, FdFlags::empty())?;
        let client = self.display_handle.insert_client(
            server_stream,
            Arc::new(WaylandClientState {
                process: window_process::Target::inherited(&client_stream),
                compositor_state: CompositorClientState::default(),
                disconnected_clients: self.disconnected_clients.clone(),
            }),
        )?;
        self.client_workspaces.insert(client.id(), workspace);
        let request = OpenPathUsingRequest::new(
            path,
            application_id.to_owned(),
            self.preferences.application_scale_percent,
            match self.preferences.appearance_for(workspace) {
                AppearanceMode::Dark => ApplicationAppearance::Dark,
                AppearanceMode::Light => ApplicationAppearance::Light,
            },
        )
        .map_err(io::Error::other)?;
        let supervisor = self.workspace_supervisors[workspace]
            .as_ref()
            .ok_or_else(|| io::Error::other("Workspace supervisor is not running"))?;
        supervisor.open_path_using(request, client_stream.as_raw_fd())
    }

    fn render_if_dirty(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.disconnected {
            return Ok(());
        }
        let accelerated = self.output.gpu.is_some();
        match self.render_frame_if_dirty() {
            Err(error) if transient_output_access_error(error.as_ref()) => {
                // DRM access may disappear during system suspend without a seat
                // deactivation event. Preserve GPU resources and the locked session.
                self.defer_output_recovery();
                tracing::warn!(%error, "display access temporarily unavailable; retaining session for recovery");
                Ok(())
            }
            Err(error) if accelerated => {
                tracing::warn!(%error, "GPU desktop failed; restoring CPU composition");
                if let Err(restore_error) = self.output.restore_cpu_output() {
                    if transient_output_access_error(restore_error.as_ref()) {
                        self.defer_output_recovery();
                        tracing::warn!(%restore_error, "CPU scanout temporarily unavailable; retaining session for recovery");
                        return Ok(());
                    }
                    return Err(restore_error);
                }
                for (buffers, workspace) in self
                    .workspace_buffers
                    .iter_mut()
                    .zip(&self.workspace_models)
                {
                    buffers.gpu = None;
                    self.scheduler
                        .damage(workspace.id(), workspace.output(), false);
                }
                self.full_output_damage = true;
                self.output_dirty = true;
                Ok(())
            }
            result => result,
        }
    }

    fn defer_output_recovery(&mut self) {
        self.output.flip_pending = true;
        self.output.flip_deadline = Some(Instant::now() + Duration::from_secs(1));
        self.output_dirty = true;
        self.full_output_damage = true;
    }

    fn sync_hardware_cursor(&mut self) {
        if !self.output.active() {
            return;
        }
        let owned = overview_uses_default_cursor(self.view_mode)
            || self.cursor_shape != CursorShape::Arrow
            || matches!(self.cursor_image, CursorImageStatus::Named(_));
        let hidden = self.screensaver_preview.is_some()
            || self.screensaver.is_covering()
            || self.session_fade_started.is_some()
            || self.session_fade_pending
            || self.idle_runtime.sleep_fade.is_some();
        let Some(cursor) = self.output.cursor.as_mut() else {
            return;
        };
        let before = cursor.visible();
        let result = cursor.update(
            (owned && !hidden).then_some(self.cursor_shape),
            self.pointer_location,
            self.output.scale,
        );
        let after = match result {
            Ok(visible) => visible,
            Err(error) => {
                tracing::info!(%error, "hardware cursor unavailable; using scene cursor");
                self.output.cursor = None;
                false
            }
        };
        if before != after {
            self.full_output_damage = true;
            self.output_dirty = true;
        }
    }

    fn saver_views(&self) -> impl Iterator<Item = SaverView> + '_ {
        let separate = self.preferences.screensaver_separate;
        let count = self.output.heads.len();
        self.output
            .heads
            .iter()
            .take(if separate { count } else { 1 })
            .map(move |head| {
                let area = if separate {
                    head.tile.area
                } else {
                    Rectangle::from_size(self.output.physical_size)
                };
                SaverView {
                    area,
                    source: saver_frame_size(area.size, if separate { count } else { 1 }),
                }
            })
    }

    fn render_frame_if_dirty(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.sync_hardware_cursor();
        // Keep the isolated renderer working while a previous frame awaits scanout.
        // Rendering the next scene must not wait for the desktop's page flip.
        if self.output.active()
            && let Some(started) = self
                .screensaver_preview
                .map(|p| p.started_at)
                .or_else(|| self.screensaver.active_started_at())
        {
            let elapsed = Instant::now().saturating_duration_since(started);
            for view in self.saver_views() {
                let _ = screensaver_pixels(
                    view.source,
                    self.screensaver_preview
                        .map_or(self.active_screensaver, |p| p.kind),
                    elapsed,
                    self.preferences.reduced_motion,
                );
            }
        }
        if self.screensaver_preview.is_none() && !self.screensaver.is_covering() {
            screensaver_worker::reset();
            SCREENSAVER_UPLOAD.with(|cache| cache.borrow_mut().clear());
        } else if screensaver_worker::poll() {
            // A completed animation frame is not urgent input. Present it on the
            // animation cadence; the screensaver cover already damages the output.
            self.output_dirty = true;
        }
        self.prune_dead_surfaces();
        let now = Instant::now();
        if self.session_fade_pending {
            if !self.preferences.reduced_motion && self.output.session_transition_overlays.len() > 1
            {
                self.output_dirty = true;
            }
            let rails_ready = self
                .workspace_active
                .iter()
                .enumerate()
                .all(|(index, active)| {
                    !active
                        || self.surfaces.iter().any(|record| {
                            record.workspace == index
                                && record.role == SurfaceRole::Rail
                                && with_renderer_surface_state(&record.surface, |state| {
                                    state.buffer().is_some()
                                })
                                .unwrap_or(false)
                        })
                });
            // Do not leave a failed shell hidden forever; recovery remains available.
            if rails_ready
                || now.saturating_duration_since(self.start_time) >= Duration::from_secs(8)
            {
                self.session_fade_pending = false;
                self.session_fade_started = Some(now);
                self.output_dirty = true;
                self.full_output_damage = true;
            }
        }
        self.refresh_notification_toasts(now)?;
        self.refresh_workspace_resource_samples(now);
        if self
            .zoom_notice_until
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.zoom_notice_until = None;
            self.output.zoom_notice = None;
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        if !self.output.active()
            || self.output.flip_pending
            || self.draining_flips
            || self.idle_runtime.display_asleep
        {
            return Ok(());
        }
        if !compositor_frame_needed(
            self.output_dirty,
            self.scheduler.frame_needed(),
            self.output.has_pending_damage(),
        ) {
            return Ok(());
        }
        if defer_screensaver_frame(
            Instant::now(),
            self.next_content_frame_at,
            self.screensaver.active_started_at().is_some() || self.screensaver_preview.is_some(),
            self.preferences.reduced_motion,
            self.output_dirty || self.scheduler.frame_needed(),
            self.full_output_damage || self.pending_input_at.is_some(),
        ) {
            return Ok(());
        }
        if !self.frame_is_urgent() && Instant::now() < self.next_content_frame_at {
            return Ok(());
        }
        let render_started = Instant::now();
        let animation_now = render_started;
        let transition_views = self.view_transition.as_ref().map(|transition| {
            if transition.finished(animation_now) {
                transition.to.clone()
            } else {
                transition.frame(animation_now)
            }
        });
        let frame_result = self.scheduler.finish_frame();
        let focused_client = self.focused_client_window();
        for (workspace_id, damage) in &frame_result.rendered {
            let index = usize::try_from(workspace_id.0.saturating_sub(1))?;
            let workspace_render_started = Instant::now();
            let workspace_palette = outpost_tokens::workspace_palette(
                self.preferences.theme_for(index),
                self.preferences.accent_for(index),
                match self.preferences.appearance_for(index) {
                    AppearanceMode::Dark => outpost_tokens::Appearance::Dark,
                    AppearanceMode::Light => outpost_tokens::Appearance::Light,
                },
                self.preferences
                    .palette_tint(index, self.workspace_buffers[index].tint),
            );
            render_workspace(
                &mut self.renderer,
                self.output.gpu.as_mut(),
                &mut self.workspace_buffers[index],
                &self.workspace_models[index],
                &self.surfaces,
                &self.popups,
                index,
                *damage,
                self.output.physical_size,
                self.output.scale,
                workspace_palette,
                focused_client
                    .filter(|(workspace, _)| *workspace == index)
                    .map(|(_, window)| window),
                self.snap_preview
                    .filter(|preview| preview.workspace == index)
                    .map(|preview| {
                        if self.preferences.reduced_motion {
                            preview.target
                        } else {
                            preview.geometry_at(animation_now)
                        }
                    }),
            )?;
            self.metrics.max_workspace_render_us = self
                .metrics
                .max_workspace_render_us
                .max(workspace_render_started.elapsed().as_micros() as u64);
            self.metrics.workspace_frames[index] += 1;
        }
        let full_output_damage = self.full_output_damage
            || self.session_fade_pending
            || self.session_fade_started.is_some();
        let mut output_damage = output_damage(
            &self.workspace_models,
            &self.workspace_active,
            self.output.size,
            self.view_mode,
            &frame_result.rendered,
            full_output_damage,
            self.output.scale,
        );
        output_damage.extend(self.cursor_damage.iter().copied());
        let overview_hover = self.overview_hover_frame(animation_now);
        if self.output.overview_hover_state.1 != overview_hover
            || self.output.overview_hover_state.0 != self.workspace_active
        {
            // Restore the old card as well as painting the new one. Both scanout
            // buffers receive these regions through the usual damage history.
            if let Some((bounds, _)) = &self.output.overview_hover_overlay {
                output_damage.push(Rectangle::new(
                    bounds.loc + self.output.primary_area().loc,
                    bounds.size,
                ));
            }
            if let Some(hover) = &overview_hover
                && let Some((viewport, _)) =
                    overview_layout(self.output.primary_size(), &self.workspace_active)
                        .into_iter()
                        .find(|(_, i)| *i == hover.summary.workspace)
            {
                let mut damage = hover_bounds(viewport, self.output.scale);
                damage.loc += self.output.primary_area().loc;
                output_damage.push(damage);
            }
        }
        let screensaver_cover = self.screensaver_preview.is_some()
            || self.screensaver.active_started_at().is_some()
            || (self.screensaver.is_covering()
                && (self.session_lock.is_none() || !self.lock_surface_ready()));
        if screensaver_cover {
            output_damage.push(Rectangle::from_size(self.output.physical_size));
        }
        let screensaver_buffer = screensaver_cover.then(|| {
            let views: Vec<_> = self.saver_views().collect();
            SCREENSAVER_UPLOAD.with(|cache| {
                cache
                    .borrow_mut()
                    .retain(|entry| views.iter().any(|view| view.source == entry.size))
            });
            views
                .into_iter()
                .filter_map(|view| {
                    let buffer = create_screensaver_buffer(
                        view.source,
                        self.screensaver_preview
                            .map_or(self.active_screensaver, |preview| preview.kind),
                        self.screensaver_preview.map_or_else(
                            || {
                                self.screensaver.active_started_at().map_or(
                                    Duration::ZERO,
                                    |started_at| {
                                        animation_now.saturating_duration_since(started_at)
                                    },
                                )
                            },
                            |preview| animation_now.saturating_duration_since(preview.started_at),
                        ),
                        self.preferences.reduced_motion,
                    )?;
                    Some(SaverFrame { view, buffer })
                })
                .collect::<Vec<_>>()
        });
        if !output_damage.is_empty() || self.output.has_pending_damage() {
            let output_render_started = Instant::now();
            let native_surfaces = if self.native_shell_drawn() {
                self.native_shell.surfaces()
            } else {
                Vec::new()
            };
            self.output.overview_captions = self
                .workspace_active
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    let summary = self.overview_workspace_summary(index);
                    (
                        summary.title.clone(),
                        summary.profile_label().to_owned(),
                        self.overview_workspace_stats(index).app_count,
                    )
                })
                .collect();
            self.output.privacy = self.session_lock.is_some() || self.greeter_mode;
            self.output.session_animation_enabled = !self.preferences.reduced_motion;
            self.output.render(
                &mut self.renderer,
                &self.workspace_buffers,
                &self.workspace_models,
                &self.workspace_active,
                self.view_mode,
                transition_views.as_deref(),
                self.pointer_location,
                &self.cursor_image,
                self.dnd_icon.as_ref(),
                &self.cursor_buffer,
                self.cursor_shape,
                overview_hover,
                self.overview_context_menu,
                self.workspace_close_confirmation,
                &native_surfaces,
                screensaver_buffer.as_deref(),
                if self.session_fade_pending {
                    1.0
                } else {
                    session_fade_alpha(
                        self.session_fade_started,
                        animation_now,
                        self.preferences.reduced_motion,
                    )
                },
                self.idle_runtime.sleep_fade.as_ref().map_or(0.0, |fade| {
                    fade.alpha(animation_now, self.preferences.reduced_motion)
                }),
                &output_damage,
            )?;
            if let Some(fade) = self.idle_runtime.sleep_fade.as_mut()
                && fade.alpha(animation_now, self.preferences.reduced_motion) >= 1.0
            {
                fade.black_submitted = true;
            }
            self.next_content_frame_at = self
                .screensaver_preview
                .map(|preview| preview.started_at)
                .or_else(|| self.screensaver.active_started_at())
                .map_or(animation_now + CONTENT_FRAME_INTERVAL, |started| {
                    // Draw time belongs inside this frame's budget, not after it.
                    // Basing this on completion skips a slot whenever rendering
                    // crosses the clock boundary, causing 16/33 ms judder.
                    next_screensaver_frame(started, animation_now)
                });
            self.cursor_damage.clear();
            if let CursorImageStatus::Surface(surface) = &self.cursor_image {
                let elapsed = self.start_time.elapsed().as_millis() as u32;
                self.metrics.frame_callbacks += send_frames(surface, elapsed) as u64;
            }
            if let Some(surface) = &self.dnd_icon {
                let elapsed = self.start_time.elapsed().as_millis() as u32;
                self.metrics.frame_callbacks += send_frames(surface, elapsed) as u64;
            }
            self.metrics.max_output_render_us = self
                .metrics
                .max_output_render_us
                .max(output_render_started.elapsed().as_micros() as u64);
        }
        let render_us = render_started.elapsed().as_micros() as u64;
        self.metrics.last_render_us = render_us;
        self.metrics.max_render_us = self.metrics.max_render_us.max(render_us);
        self.metrics.total_render_us += render_us;
        self.metrics.render_frames_over_16ms += u64::from(render_us > 16_667);
        self.metrics.render_frames_over_33ms += u64::from(render_us > 33_333);
        if let Some(input_at) = self.pending_input_at.take() {
            let latency_us = input_at.elapsed().as_micros() as u64;
            self.metrics.input_to_present_samples += 1;
            self.metrics.last_input_to_present_us = latency_us;
            self.metrics.max_input_to_present_us =
                self.metrics.max_input_to_present_us.max(latency_us);
        }
        self.metrics.output_frames += 1;
        if !self.greeter_mode
            && !self.session_handoff_announced
            && !self.session_fade_pending
            && self.session_fade_started.is_some()
            && let Ok(token) = env::var(outpost_login_manager::handoff::TOKEN_ENV)
        {
            let path = outpost_tokens::runtime_path(outpost_login_manager::handoff::READY_NAME);
            if !outpost_login_manager::handoff::is_ready(&path, &token) {
                let temporary = path.with_extension("new");
                std::fs::write(&temporary, token)?;
                std::fs::rename(temporary, path)?;
            }
            self.session_handoff_announced = true;
        }
        let shell_rails = self
            .surfaces
            .iter()
            .filter(|record| record.role == SurfaceRole::Rail)
            .count();
        let empty_states = self
            .surfaces
            .iter()
            .filter(|record| record.role == SurfaceRole::Empty)
            .count();
        if overview_is_ready(shell_rails, empty_states, self.workspace_models.len())
            && !self.overview_announced
        {
            let workspace_count = self.workspace_models.len();
            tracing::info!(
                workspaces = workspace_count,
                "Outpost Overview is sampling live Workspace framebuffers with GTK shell rails"
            );
            announce(&format!(
                "Outpost Overview active: {workspace_count} live Workspace framebuffers"
            ))?;
            std::fs::write(
                outpost_tokens::runtime_path("outpost-overview-ready"),
                format!("{workspace_count} live Workspace framebuffers\n"),
            )?;
            self.overview_announced = true;
        }
        let elapsed = self.start_time.elapsed().as_millis() as u32;
        for workspace_id in frame_result.callbacks {
            let index = usize::try_from(workspace_id.0.saturating_sub(1))?;
            let scene = self.workspace_models[index].scene_plan();
            for record in self.surfaces.iter().filter(|record| {
                record.workspace == index
                    && surface_role_target(record.role).is_some_and(|target| {
                        scene.entries().iter().any(|entry| entry.target == target)
                    })
            }) {
                self.metrics.frame_callbacks += send_frames(&record.surface, elapsed) as u64;
            }
            for popup in self.popups.iter().filter(|popup| {
                popup.workspace == index
                    && scene.entries().iter().any(|entry| match popup.role {
                        PopupRole::Client(owner) => {
                            entry.target
                                == SceneTarget::Popup {
                                    surface: popup.id,
                                    owner,
                                }
                        }
                        PopupRole::Overlay | PopupRole::Modal(_) => {
                            entry.target == SceneTarget::Overlay(popup.id)
                        }
                    })
            }) {
                self.metrics.frame_callbacks += send_frames(&popup.surface, elapsed) as u64;
            }
        }
        if self.native_shell_drawn() {
            for (surface, _) in self.native_shell.surfaces() {
                self.metrics.frame_callbacks += send_frames(&surface, elapsed) as u64;
            }
        }
        self.write_metrics()?;
        self.output_dirty = false;
        self.full_output_damage = false;
        if self
            .view_transition
            .as_ref()
            .is_some_and(|transition| transition.finished(Instant::now()))
        {
            self.view_transition = None;
            let hovered = overview_hover_during_transition(
                self.view_mode,
                false,
                overview_card_hit(
                    self.output.primary_size(),
                    &self.workspace_active,
                    self.output.primary_point(self.pointer_location),
                ),
            );
            if self.view_mode == ViewMode::Overview {
                if self.overview_hovered.is_some() {
                    // The keyboard selection can be painted now, even with motion reduced.
                    self.output_dirty = true;
                } else {
                    self.set_overview_hovered(hovered);
                }
            }
        }
        if self
            .idle_runtime
            .sleep_fade
            .as_ref()
            .is_some_and(|fade| !fade.black_submitted)
        {
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        if self.view_transition.is_some() {
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        if self.session_fade_started.is_some_and(|started| {
            session_fade_alpha(
                Some(started),
                Instant::now(),
                self.preferences.reduced_motion,
            ) > 0.0
        }) {
            self.output_dirty = true;
            self.full_output_damage = true;
        } else if self.session_fade_started.take().is_some() {
            // Full-output branding textures are only needed during startup.
            self.output.session_transition_overlays.clear();
        }
        if let Some(preview) = self.snap_preview
            && !self.preferences.reduced_motion
            && preview.is_animating(Instant::now())
        {
            self.damage_workspace(preview.workspace, false);
        }
        if self.overview_hover_animation.is_some() && !self.preferences.reduced_motion {
            self.output_dirty = true;
        }
        if (self.screensaver.active_started_at().is_some() || self.screensaver_preview.is_some())
            && !self.preferences.reduced_motion
        {
            self.output_dirty = true;
        }
        Ok(())
    }

    fn mark_surface_dirty(&mut self, surface: &WlSurface) {
        let root = Self::root_surface(surface);
        if self.native_shell.owns(&root) {
            self.output_dirty = true;
            self.full_output_damage = true;
            return;
        }

        if matches!(&self.cursor_image, CursorImageStatus::Surface(cursor) if *cursor == root) {
            self.damage_cursor_at(self.pointer_location);
            return;
        }
        if self.dnd_icon.as_ref().is_some_and(|icon| *icon == root) {
            self.damage_cursor_at(self.pointer_location);
            return;
        }
        if self.surfaces.iter().any(|record| {
            record.surface == root
                && matches!(record.role, SurfaceRole::Client(window) if self.workspace_models[record.workspace].is_minimized(window) == Some(true))
        }) {
            return;
        }
        let workspace_damage = self
            .surfaces
            .iter()
            .find(|record| record.surface == root)
            .map(|record| {
                let scene_geometry = surface_role_target(record.role).and_then(|target| {
                    self.workspace_models[record.workspace]
                        .scene_plan()
                        .entries()
                        .iter()
                        .find(|entry| entry.target == target)
                        .map(|entry| entry.geometry)
                });
                let damage = surface_role_damage(record.role, scene_geometry, self.output.size);
                (record.workspace, damage)
            })
            .or_else(|| {
                self.popups
                    .iter()
                    .find(|popup| popup.surface == root)
                    .map(|popup| (popup.workspace, popup.geometry))
            });
        if let Some((index, damage)) = workspace_damage {
            self.workspace_models[index].mark_content_changed();
            self.scheduler
                .damage(self.workspace_models[index].id(), damage, true);
            self.metrics.workspace_commits[index] += 1;
        } else {
            for model in &self.workspace_models {
                self.scheduler
                    .damage(model.id(), core_rect(self.output.size), true);
            }
        }
        self.output_dirty = true;
    }

    fn damage_cursor_at(&mut self, location: Point<f64, Logical>) {
        if let Some(damage) = cursor_damage(location, self.output.size, self.output.scale) {
            self.cursor_damage.push(damage);
            self.output_dirty = true;
        }
    }

    fn damage_cursor_motion(&mut self, previous: Point<f64, Logical>) {
        self.sync_hardware_cursor();
        if !self.output.cursor.as_ref().is_some_and(|c| c.visible()) {
            self.damage_cursor_at(previous);
            self.damage_cursor_at(self.pointer_location);
        }
        if self.dnd_icon.is_some() {
            self.damage_dnd_icon_at(previous);
            self.damage_dnd_icon_at(self.pointer_location);
        }
    }

    fn damage_dnd_icon_at(&mut self, location: Point<f64, Logical>) {
        if let Some(damage) = dnd_icon_damage(location, self.output.size, self.output.scale) {
            self.cursor_damage.push(damage);
            self.output_dirty = true;
        }
    }

    fn desired_cursor_shape(&self) -> CursorShape {
        if let Some(InteractiveAction::Resize { edges, .. }) = self.interactive_action {
            return cursor_shape_for_resize_edge(edges);
        }
        let ViewMode::Workspace(_) = self.view_mode else {
            return CursorShape::Arrow;
        };
        let Some(ViewTarget {
            workspace_point,
            workspace,
            scene: SceneTarget::Client(window),
            ..
        }) = self.view_target()
        else {
            return CursorShape::Arrow;
        };
        if self.workspace_models[workspace].layout_mode() != LayoutMode::Floating {
            return CursorShape::Arrow;
        }
        self.workspace_models[workspace]
            .window_geometry(window)
            .and_then(|geometry| {
                floating_resize_edge(
                    geometry,
                    CorePoint::new(workspace_point.x, workspace_point.y),
                    FLOATING_RESIZE_MARGIN,
                )
            })
            .map(cursor_shape_for_resize_edge)
            .unwrap_or(CursorShape::Arrow)
    }

    fn update_cursor_shape(&mut self) {
        let shape = self.desired_cursor_shape();
        if self.cursor_shape != shape {
            self.damage_cursor_at(self.pointer_location);
            self.cursor_shape = shape;
            self.cursor_buffer = cursor_buffer(shape);
            self.damage_cursor_at(self.pointer_location);
        }
    }

    fn set_view_mode(&mut self, view_mode: ViewMode, input_at: Instant) {
        self.gestures.remember(self.view_mode);
        self.gestures.remember(view_mode);
        if self.view_mode != view_mode {
            self.clear_window_previews();
            self.cancel_touch();
            let now = Instant::now();
            let from = self
                .view_transition
                .as_ref()
                .map(|transition| transition.frame(now))
                .unwrap_or_else(|| {
                    workspace_views(
                        &self.workspace_models,
                        &self.workspace_active,
                        self.output.size,
                        self.view_mode,
                    )
                });
            let to = workspace_views(
                &self.workspace_models,
                &self.workspace_active,
                self.output.size,
                view_mode,
            );
            let duration = if self.preferences.reduced_motion {
                REDUCED_MOTION_VIEW_DURATION
            } else if view_mode == ViewMode::Overview {
                OVERVIEW_ENTER_DURATION
            } else {
                OVERVIEW_EXIT_DURATION
            };
            self.view_transition = Some(ViewTransition {
                from,
                to,
                started_at: now,
                duration,
                reduced_motion: self.preferences.reduced_motion,
            });
            self.overview_context_menu = None;
            self.workspace_close_confirmation = None;
            self.workspace_creation = None;
            self.workspace_title_edit = None;
            self.view_mode = view_mode;
            if let ViewMode::Workspace(workspace) = view_mode {
                let focus = self.focused_window_surface(workspace);
                if let Some(keyboard) = self.seat.get_keyboard() {
                    keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
                }
            }

            // Overview hover overlays use final card geometry. Activating one
            // while the card is still zooming can composite a stationary edge
            // over moving Workspace content, so resolve hover on completion.
            self.set_overview_hovered(overview_hover_during_transition(view_mode, true, None));
            self.pending_input_at = Some(input_at);
            self.sync_visibility();
            self.update_cursor_shape();
            self.output_dirty = true;
            self.full_output_damage = true;
            self.last_metrics_write = Instant::now() - Duration::from_secs(1);
            if let Err(error) = self.write_metrics() {
                tracing::warn!(?error, "could not publish view-change metrics");
            }
            tracing::info!(view = view_mode.label(), "Outpost view changed");
        }
    }

    fn update_overview_hover(&mut self) {
        if let Some(edit) = self.workspace_title_edit.as_mut() {
            if edit.dragging
                && let Some((viewport, _)) =
                    overview_layout(self.output.primary_size(), &self.workspace_active)
                        .into_iter()
                        .find(|(_, index)| *index == edit.workspace)
            {
                let rect = self.output.on_primary(overview_title_editor_rect(viewport));
                edit.caret = title_position_at(
                    &edit.input,
                    edit.caret,
                    rect.width,
                    self.pointer_location.x - f64::from(rect.x),
                );
                self.output_dirty = true;
                self.full_output_damage = true;
            }
            return;
        }
        if self.native_modal_visible() {
            self.set_overview_hovered(None);
            return;
        }
        let hovered = (self.view_mode == ViewMode::Overview
            && self.workspace_close_confirmation.is_none()
            && self.workspace_creation.is_none()
            && self.overview_context_menu.is_none())
        .then(|| {
            overview_card_hit(
                self.output.primary_size(),
                &self.workspace_active,
                self.output.primary_point(self.pointer_location),
            )
        })
        .flatten();
        self.set_overview_hovered(hovered);
    }

    fn workspace_has_applications(&self, workspace: usize) -> bool {
        self.surfaces.iter().any(|record| {
            record.workspace == workspace && matches!(record.role, SurfaceRole::Client(_))
        })
    }

    fn request_close_workspace(&mut self, workspace: usize) {
        if self
            .workspace_active
            .iter()
            .filter(|active| **active)
            .count()
            <= 1
            || !self
                .workspace_active
                .get(workspace)
                .copied()
                .unwrap_or(false)
        {
            return;
        }
        match workspace_close_disposition(
            &self.workspace_active,
            workspace,
            self.workspace_has_applications(workspace),
        ) {
            WorkspaceCloseDisposition::Ignore => {}
            WorkspaceCloseDisposition::Immediate => self.close_workspace(workspace),
            WorkspaceCloseDisposition::Confirm => {
                self.workspace_close_confirmation = Some(WorkspaceCloseConfirmation { workspace });
                self.overview_context_menu = None;
                self.set_overview_hovered(None);
                self.output_dirty = true;
                self.full_output_damage = true;
            }
        }
    }

    fn close_workspace(&mut self, workspace: usize) {
        if self
            .workspace_active
            .iter()
            .filter(|active| **active)
            .count()
            <= 1
            || !self
                .workspace_active
                .get(workspace)
                .copied()
                .unwrap_or(false)
        {
            return;
        }
        let clients = self
            .surfaces
            .iter()
            .filter(|record| {
                record.workspace == workspace && matches!(record.role, SurfaceRole::Client(_))
            })
            .map(|record| (record.toplevel.clone(), record.client.clone()))
            .collect::<Vec<_>>();
        for (toplevel, _) in &clients {
            toplevel.send_close();
        }
        // The host portal may have dialogs in other Workspaces, so it stays.
        let portal_dialogs = self
            .surfaces
            .iter()
            .filter(|record| {
                record.workspace == workspace
                    && matches!(record.role, SurfaceRole::Client(_) | SurfaceRole::Modal(_))
                    && self.host_portal_client.as_ref() == Some(&record.client)
            })
            .map(|record| record.surface.clone())
            .collect::<Vec<_>>();
        for dialog in portal_dialogs {
            self.remove_toplevel_surface(&dialog);
        }
        let client_ids = clients
            .into_iter()
            .map(|(_, client)| client)
            .filter(|client| self.host_portal_client.as_ref() != Some(client))
            .collect::<Vec<_>>();
        self.remove_client_surfaces(&client_ids);
        self.client_workspaces
            .retain(|client, _| !client_ids.contains(client));
        if let Err(error) = self.stop_workspace_supervisor(workspace) {
            tracing::warn!(
                ?error,
                workspace = workspace + 1,
                "Workspace supervisor did not stop cleanly"
            );
        }
        if self.preferences.workspace_profiles[workspace] != WorkspaceProfile::HostAccess {
            if let Err(error) = self.clipboard_cache.purge_disposable(workspace) {
                tracing::warn!(
                    ?error,
                    workspace = workspace + 1,
                    "could not purge disposable clipboard history"
                );
            }
            if self.clipboard_context == Some(ClipboardContext::Disposable(workspace)) {
                self.clipboard_context = None;
                self.clipboard_workspace = None;
                clear_data_device_selection(&self.display_handle, &self.seat);
            }
        }
        self.workspace_active[workspace] = false;
        self.preferences.active_workspaces[workspace] = false;
        if self.preferences.workspace_profiles[workspace] != WorkspaceProfile::HostAccess {
            self.preferences.workspace_shares[workspace].clear();
            self.preferences.workspace_window_sizes[workspace] = Default::default();
        }
        self.persist_preferences();
        self.overview_context_menu = None;
        self.workspace_close_confirmation = None;
        self.set_overview_hovered(None);
        self.sync_visibility();
        self.output_dirty = true;
        self.full_output_damage = true;
        tracing::info!(workspace = workspace + 1, "Workspace closed from Overview");
    }

    fn apply_workspace_rail(&mut self, index: usize, rail: (RailEdge, i32)) {
        self.clear_window_previews();
        self.cancel_touch();
        self.preferences.workspace_rails[index] = rail;
        self.workspace_models[index].set_rail(rail.0, rail.1);
        self.persist_preferences();
        let r = self.workspace_models[index].rail_geometry();
        let work = self.workspace_models[index].work_area();
        for record in self.surfaces.iter().filter(|r| r.workspace == index) {
            let size = match record.role {
                SurfaceRole::Rail => Some((r.width, r.height)),
                SurfaceRole::Empty => Some((work.width, work.height)),
                _ => None,
            };
            if let Some(size) = size {
                record
                    .toplevel
                    .with_pending_state(|state| state.size = Some(size.into()));
                record.toplevel.send_configure();
            }
        }
        self.configure_workspace(index);
        self.damage_workspace(index, true);
        self.output_dirty = true;
        self.full_output_damage = true;
    }

    fn add_workspace(&mut self, creation: WorkspaceCreationState) -> Result<usize, String> {
        let title = normalize_workspace_title(&creation.title_input, creation.target_index);
        if let Some(index) = self.workspace_active.iter().position(|active| !active) {
            self.preferences.workspace_names[index] = title.clone();
            self.workspace_models[index].set_name(title);
            self.preferences.workspace_profiles[index] = creation.profile;
            self.preferences.workspace_root_access[index] = creation.root_access;
            self.preferences.workspace_network_access[index] = creation.network_access;
            self.preferences.workspace_disabled_capabilities[index] =
                creation.disabled_capabilities.clone();
            self.preferences.workspace_shares[index] = creation.shares.clone();
            let supervisor_pid = self.start_workspace_supervisor(index).map_err(|error| {
                format!("The Workspace supervisor could not be started: {error}")
            })?;
            self.workspace_active[index] = true;
            self.preferences.active_workspaces[index] = true;
            self.apply_workspace_rail(index, (RailEdge::Bottom, outpost_tokens::RAIL_WIDTH));
            self.persist_preferences();
            self.scheduler.damage(
                self.workspace_models[index].id(),
                core_rect(self.output.size),
                false,
            );
            self.sync_visibility();
            self.set_overview_hovered(Some(index));
            self.output_dirty = true;
            self.full_output_damage = true;
            tracing::info!(
                workspace = index + 1,
                supervisor_pid,
                "Workspace restored from Overview"
            );
            return Ok(index);
        }

        let index = self.workspace_models.len();
        self.preferences.ensure_workspace_count(index + 1);
        self.preferences.active_workspaces[index] = true;
        self.preferences.workspace_profiles[index] = creation.profile;
        self.preferences.workspace_names[index] = title.clone();
        self.preferences.workspace_root_access[index] = creation.root_access;
        self.preferences.workspace_network_access[index] = creation.network_access;
        self.preferences.workspace_disabled_capabilities[index] =
            creation.disabled_capabilities.clone();
        self.preferences.workspace_shares[index] = creation.shares.clone();
        let entropy = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        self.preferences.workspace_backgrounds[index] = choose_workspace_background(
            &self.preferences.workspace_backgrounds,
            &self.preferences.active_workspaces,
            index,
            entropy,
        );
        let mut workspace = Workspace::new(
            WorkspaceId((index + 1) as u32),
            title,
            core_rect(self.output.size),
            outpost_tokens::RAIL_WIDTH,
        );
        workspace.set_rail(
            self.preferences.workspace_rails[index].0,
            self.preferences.workspace_rails[index].1,
        );
        workspace.set_monitors(self.output.geometry());
        workspace.set_layout_mode(self.preferences.layouts[index]);
        workspace.set_focus_policy(self.preferences.focus[index]);
        workspace.set_new_window_placement(self.preferences.placements[index]);
        let buffers = create_workspace_buffers(
            self.output.physical_size,
            index,
            &self.preferences.workspace_backgrounds[index],
            false,
        )
        .map_err(|error| format!("The Workspace graphics could not be created: {error}"))?;
        let mut shell = spawn_workspace_shell(
            index + 1,
            &self.wayland_display,
            &self.preferences,
            self.effective_screensaver_settings(),
            &self.machine_policy,
            self.legacy_lock_idle_seconds,
        )
        .map_err(|error| format!("The Workspace shell could not be started: {error}"))?;
        let shell_pid = shell.id();

        self.workspace_models.push(workspace);
        self.workspace_active.push(true);
        self.workspace_supervisors.push(None);
        self.workspace_runtime_policies.push(None);
        self.workspace_shells.push(None);
        self.workspace_resource_samples.push(None);
        self.workspace_buffers.push(buffers);
        self.metrics.workspace_commits.push(0);
        self.metrics.workspace_frames.push(0);
        let supervisor_pid = match self.start_workspace_supervisor(index) {
            Ok(pid) => pid,
            Err(error) => {
                let _ = shell.kill();
                let _ = shell.wait();
                self.workspace_models.pop();
                self.workspace_active.pop();
                self.workspace_supervisors.pop();
                self.workspace_runtime_policies.pop();
                self.workspace_shells.pop();
                self.workspace_resource_samples.pop();
                self.workspace_buffers.pop();
                self.metrics.workspace_commits.pop();
                self.metrics.workspace_frames.pop();
                return Err(format!(
                    "The Workspace supervisor could not be started: {error}"
                ));
            }
        };
        debug_assert_eq!(shell.id(), shell_pid);
        self.workspace_shells[index] = Some(shell);
        self.persist_preferences();
        self.scheduler.damage(
            self.workspace_models[index].id(),
            core_rect(self.output.size),
            false,
        );
        self.sync_visibility();
        self.set_overview_hovered(Some(index));
        self.output_dirty = true;
        self.full_output_damage = true;
        tracing::info!(
            pid = shell_pid,
            supervisor_pid,
            workspace = index + 1,
            "Workspace added from Overview"
        );
        Ok(index)
    }

    fn start_session_action(&mut self, action: SessionAction) -> io::Result<()> {
        self.session_commands
            .push((action, spawn_session_action(action)?));
        Ok(())
    }

    fn apply_overview_power_action(&mut self, action: OverviewPowerAction) -> Result<(), String> {
        self.output_dirty = true;
        self.full_output_damage = true;
        match action {
            OverviewPowerAction::Lock => self.lock_session(),
            OverviewPowerAction::Logout => self
                .start_session_action(SessionAction::Logout)
                .map_err(|error| format!("Log out could not be started: {error}")),
            OverviewPowerAction::Restart | OverviewPowerAction::PowerOff => {
                if !self
                    .machine_policy
                    .capability_allowed(WorkspaceCapability::PowerActions)
                {
                    return Err("Power actions are disabled by administrator policy.".to_owned());
                }
                let action = if action == OverviewPowerAction::Restart {
                    SessionAction::Restart
                } else {
                    SessionAction::PowerOff
                };
                self.start_session_action(action)
                    .map_err(|error| format!("The power action could not be started: {error}"))
            }
        }
    }

    fn configure_workspace(&mut self, index: usize) {
        let floating = self.workspace_models[index].layout_mode() == LayoutMode::Floating;
        let configurations = self
            .surfaces
            .iter()
            .filter(|record| record.workspace == index)
            .filter_map(|record| {
                let SurfaceRole::Client(window) = record.role else {
                    return None;
                };
                self.workspace_models[index]
                    .window_geometry(window)
                    .map(|geometry| {
                        let placement = if floating {
                            self.workspace_models[index]
                                .floating_placement(window)
                                .unwrap_or_default()
                        } else {
                            FloatingPlacement::Normal
                        };
                        (
                            record.toplevel.clone(),
                            geometry,
                            placement,
                            self.workspace_models[index].is_fullscreen(window),
                        )
                    })
            })
            .collect::<Vec<_>>();
        for (toplevel, geometry, placement, fullscreen) in configurations {
            toplevel.with_pending_state(|state| {
                configure_client_window(state, geometry, placement, fullscreen);
            });
            toplevel.send_configure();
        }
    }

    fn window_context(&self, surface: &ToplevelSurface) -> Option<(usize, WindowId, CoreRect)> {
        let record = self
            .surfaces
            .iter()
            .find(|record| record.surface == *surface.wl_surface())?;
        let SurfaceRole::Client(window) = record.role else {
            return None;
        };
        let geometry = self.workspace_models[record.workspace].window_geometry(window)?;
        Some((record.workspace, window, geometry))
    }

    fn pointer_in_workspace(&self, workspace: usize) -> Option<CorePoint> {
        let (index, point) = view_hit(
            &self.workspace_models,
            &self.workspace_active,
            self.output.size,
            self.view_mode,
            self.pointer_location,
        )?;
        (index == workspace).then_some(CorePoint::new(point.x, point.y))
    }

    fn begin_move(&mut self, surface: &ToplevelSurface, serial: Serial) {
        if self
            .window_context(surface)
            .is_some_and(|(workspace, window, _)| {
                self.workspace_models[workspace].is_fullscreen(window)
            })
        {
            return;
        }
        if !self.begin_touch_interaction(surface, serial, None) {
            self.begin_pointer_move(surface, serial);
        }
    }

    fn begin_pointer_move(&mut self, surface: &ToplevelSurface, serial: Serial) {
        if self.pressed_serial != Some(serial) {
            return;
        }
        let Some((workspace, window, mut geometry)) = self.window_context(surface) else {
            return;
        };
        self.clear_snap_preview();
        if self.workspace_models[workspace].layout_mode() == LayoutMode::Floating
            && self.workspace_models[workspace].floating_placement(window)
                != Some(FloatingPlacement::Normal)
            && let Some(pointer) = self.pointer_in_workspace(workspace)
        {
            let _ = self.workspace_models[workspace]
                .set_floating_placement(window, FloatingPlacement::Normal);
            if let Some(restored) = self.workspace_models[workspace].window_geometry(window) {
                let anchored = CoreRect::new(
                    (pointer.x.round() as i32).saturating_sub(restored.width / 2),
                    (pointer.y.round() as i32).saturating_sub(13),
                    restored.width,
                    restored.height,
                );
                let _ = self.workspace_models[workspace].set_floating_geometry(window, anchored);
                geometry = self.workspace_models[workspace]
                    .window_geometry(window)
                    .unwrap_or(restored);
                self.configure_workspace(workspace);
                self.damage_workspace(workspace, true);
            }
        }
        self.interactive_action = match self.workspace_models[workspace].layout_mode() {
            LayoutMode::Floating => {
                self.pointer_in_workspace(workspace)
                    .map(|start| InteractiveAction::Move {
                        workspace,
                        window,
                        start,
                        geometry,
                        fixed_size: exact_toplevel_size(surface.wl_surface()),
                    })
            }
            LayoutMode::Tiled => Some(InteractiveAction::TileSwap {
                workspace,
                window,
                last_target: None,
            }),
        };
    }

    fn begin_resize(
        &mut self,
        surface: &ToplevelSurface,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if self
            .window_context(surface)
            .is_some_and(|(workspace, window, _)| {
                self.workspace_models[workspace].is_fullscreen(window)
            })
        {
            return;
        }
        if !self.begin_touch_interaction(surface, serial, Some(edges)) {
            self.begin_pointer_resize(surface, serial, edges);
        }
    }

    fn begin_pointer_resize(
        &mut self,
        surface: &ToplevelSurface,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if self.pressed_serial != Some(serial) {
            return;
        }
        let Some((workspace, window, geometry)) = self.window_context(surface) else {
            return;
        };
        if self.workspace_models[workspace].layout_mode() != LayoutMode::Floating {
            return;
        }
        if exact_toplevel_size(surface.wl_surface()).is_some() {
            surface.send_configure();
            return;
        }
        self.clear_snap_preview();
        self.interactive_action =
            self.pointer_in_workspace(workspace)
                .map(|start| InteractiveAction::Resize {
                    workspace,
                    window,
                    start,
                    geometry,
                    edges,
                });
    }

    fn update_interactive_action(&mut self) {
        let Some(action) = self.interactive_action else {
            return;
        };
        match action {
            InteractiveAction::Move {
                workspace,
                window,
                start,
                geometry,
                fixed_size,
            } => {
                let Some(pointer) = self.pointer_in_workspace(workspace) else {
                    self.clear_snap_preview();
                    return;
                };
                self.workspace_models[workspace].move_to_monitor(window, pointer);
                let moved = translated_geometry(geometry, start, pointer);
                if self.workspace_models[workspace]
                    .set_floating_geometry(window, moved)
                    .is_ok()
                {
                    self.configure_workspace(workspace);
                    self.damage_workspace(workspace, true);
                }
                let preview_from = self.workspace_models[workspace]
                    .window_geometry(window)
                    .unwrap_or(moved);
                let work_area = self.workspace_models[workspace].window_work(window);
                let placement = floating_snap_placement(
                    work_area,
                    pointer,
                    FLOATING_TOP_SNAP_MARGIN,
                    FLOATING_SIDE_SNAP_MARGIN,
                );
                match placement {
                    Some(placement) => {
                        let target = snap_target_geometry(work_area, placement, fixed_size);
                        if !self.snap_preview.is_some_and(|preview| {
                            preview.workspace == workspace
                                && preview.window == window
                                && preview.placement == placement
                                && preview.target == target
                        }) {
                            self.snap_preview = Some(SnapPreview {
                                workspace,
                                window,
                                placement,
                                from: preview_from,
                                target,
                                started_at: Instant::now(),
                            });
                        }
                    }
                    None => self.clear_snap_preview(),
                }
            }
            InteractiveAction::Resize {
                workspace,
                window,
                start,
                geometry,
                edges,
            } => {
                let Some(pointer) = self.pointer_in_workspace(workspace) else {
                    return;
                };
                let resized = resized_geometry(geometry, start, pointer, edges);
                if self.workspace_models[workspace]
                    .set_floating_geometry(window, resized)
                    .is_ok()
                {
                    self.configure_workspace(workspace);
                    self.damage_workspace(workspace, true);
                }
            }
            InteractiveAction::TileSwap {
                workspace,
                window,
                last_target,
            } => {
                let Some(pointer) = self.pointer_in_workspace(workspace) else {
                    return;
                };
                if self.workspace_models[workspace].move_to_monitor(window, pointer) {
                    self.configure_workspace(workspace);
                    self.damage_workspace(workspace, true);
                    return;
                }
                let target = self.workspace_models[workspace].window_at(pointer);
                if let Some(target) = target
                    && target != window
                    && Some(target) != last_target
                    && self.workspace_models[workspace]
                        .swap_tiled(window, target)
                        .is_ok()
                {
                    self.interactive_action = Some(InteractiveAction::TileSwap {
                        workspace,
                        window,
                        last_target: Some(target),
                    });
                    self.configure_workspace(workspace);
                    self.damage_workspace(workspace, true);
                }
            }
        }
    }

    fn finish_interactive_action(&mut self) {
        if let Some(InteractiveAction::Resize {
            workspace,
            window,
            geometry,
            ..
        }) = self.interactive_action
        {
            // Save once on release, not on every motion or a later close. Window
            // state transitions and monitor changes cannot overwrite this size.
            let app = self
                .surfaces
                .iter()
                .find(|record| {
                    record.workspace == workspace && record.role == SurfaceRole::Client(window)
                })
                .filter(|record| exact_toplevel_size(&record.surface).is_none())
                .and_then(|record| {
                    with_states(&record.surface, |states| {
                        states
                            .data_map
                            .get::<XdgToplevelSurfaceData>()
                            .and_then(|data| data.lock().ok())
                            .and_then(|data| data.app_id.clone())
                    })
                });
            if let Some(app) = app
                && self.preferences.workspace_window_sizes[workspace].remember_resize(
                    &app,
                    geometry,
                    &self.workspace_models[workspace],
                    window,
                )
            {
                self.persist_preferences();
            }
            return;
        }
        let Some(InteractiveAction::Move {
            workspace,
            window,
            fixed_size,
            ..
        }) = self.interactive_action
        else {
            return;
        };
        let Some(preview) = self
            .snap_preview
            .filter(|preview| preview.workspace == workspace && preview.window == window)
        else {
            return;
        };
        let applied = if fixed_size.is_some() {
            self.workspace_models[workspace].set_floating_geometry(window, preview.target)
        } else {
            self.workspace_models[workspace].set_floating_placement(window, preview.placement)
        };
        if applied.is_ok() {
            self.configure_workspace(workspace);
            self.damage_workspace(workspace, true);
        }
    }

    fn clear_snap_preview(&mut self) {
        if let Some(preview) = self.snap_preview.take() {
            self.damage_workspace(preview.workspace, false);
        }
    }

    fn set_requested_fullscreen(
        &mut self,
        surface: &ToplevelSurface,
        fullscreen: bool,
        output: Option<wl_output::WlOutput>,
    ) {
        let Some(record) = self
            .surfaces
            .iter_mut()
            .find(|record| record.surface == *surface.wl_surface())
        else {
            return;
        };
        record.fullscreen_requested = fullscreen;
        record.fullscreen_output = output;
        let SurfaceRole::Client(window) = record.role else {
            return; // Applied when the application's identity is classified.
        };
        let workspace = record.workspace;
        let target = record
            .fullscreen_output
            .as_ref()
            .and_then(|output| self.monitors.iter().position(|m| m.output.owns(output)));
        let _ =
            self.workspace_models[workspace].set_fullscreen_on_monitor(window, fullscreen, target);
        self.configure_workspace(workspace);
        self.damage_workspace(workspace, true);
    }

    fn set_requested_floating_placement(
        &mut self,
        surface: &ToplevelSurface,
        placement: FloatingPlacement,
    ) {
        let Some((workspace, window, _)) = self.window_context(surface) else {
            surface.send_configure();
            return;
        };
        if self.workspace_models[workspace].layout_mode() != LayoutMode::Floating {
            surface.send_configure();
            return;
        }
        let applied = if let Some(size) = exact_toplevel_size(surface.wl_surface()) {
            let work_area = self.workspace_models[workspace].window_work(window);
            let geometry = fixed_floating_placement_geometry(work_area, size, placement);
            self.workspace_models[workspace].set_floating_geometry(window, geometry)
        } else {
            self.workspace_models[workspace].set_floating_placement(window, placement)
        };
        if applied.is_ok() {
            self.configure_workspace(workspace);
            self.damage_workspace(workspace, true);
        }
    }

    fn write_metrics(&mut self) -> io::Result<()> {
        if self.last_metrics_write.elapsed() < Duration::from_millis(250)
            && self.metrics.output_frames > 1
        {
            return Ok(());
        }
        let (focused_workspace, focused_window) = self
            .focused_client_window()
            .map(|(workspace, window)| (workspace + 1, window.0))
            .unwrap_or((0, 0));
        std::fs::write(
            outpost_tokens::runtime_path(METRICS_FILE),
            format!(
                "view={}\nshell_rails={}\nshell_empty_states={}\npending_surfaces={}\npopup_surfaces={}\nclient_windows={}\nfocused_workspace={}\nfocused_window={}\nworkspace_1_layout={}\nworkspace_2_layout={}\nworkspace_1_placement={}\nworkspace_2_placement={}\noutput_width={}\noutput_height={}\nsurface_commits={}\nworkspace_1_commits={}\nworkspace_2_commits={}\noutput_frames={}\nworkspace_1_frames={}\nworkspace_2_frames={}\nframe_callbacks={}\nlast_render_us={}\nmax_render_us={}\ntotal_render_us={}\nmax_workspace_render_us={}\nmax_output_render_us={}\nrender_frames_over_16ms={}\nrender_frames_over_33ms={}\ninput_to_present_samples={}\nlast_input_to_present_us={}\nmax_input_to_present_us={}\n",
                self.view_mode.label(),
                self.surfaces
                    .iter()
                    .filter(|record| record.role == SurfaceRole::Rail)
                    .count(),
                self.surfaces
                    .iter()
                    .filter(|record| record.role == SurfaceRole::Empty)
                    .count(),
                self.surfaces
                    .iter()
                    .filter(|record| record.role == SurfaceRole::Pending)
                    .count(),
                self.popups.len(),
                self.surfaces
                    .iter()
                    .filter(|record| matches!(record.role, SurfaceRole::Client(_)))
                    .count(),
                focused_workspace,
                focused_window,
                layout_mode_label(self.workspace_models[0].layout_mode()),
                layout_mode_label(
                    self.workspace_models
                        .get(1)
                        .map(Workspace::layout_mode)
                        .unwrap_or(LayoutMode::Floating),
                ),
                new_window_placement_label(self.preferences.placements[0]),
                new_window_placement_label(
                    self.preferences
                        .placements
                        .get(1)
                        .copied()
                        .unwrap_or(NewWindowPlacement::Efficient),
                ),
                self.output.size.w,
                self.output.size.h,
                self.metrics.surface_commits,
                self.metrics
                    .workspace_commits
                    .first()
                    .copied()
                    .unwrap_or_default(),
                self.metrics
                    .workspace_commits
                    .get(1)
                    .copied()
                    .unwrap_or_default(),
                self.metrics.output_frames,
                self.metrics
                    .workspace_frames
                    .first()
                    .copied()
                    .unwrap_or_default(),
                self.metrics
                    .workspace_frames
                    .get(1)
                    .copied()
                    .unwrap_or_default(),
                self.metrics.frame_callbacks,
                self.metrics.last_render_us,
                self.metrics.max_render_us,
                self.metrics.total_render_us,
                self.metrics.max_workspace_render_us,
                self.metrics.max_output_render_us,
                self.metrics.render_frames_over_16ms,
                self.metrics.render_frames_over_33ms,
                self.metrics.input_to_present_samples,
                self.metrics.last_input_to_present_us,
                self.metrics.max_input_to_present_us,
            ),
        )?;
        self.last_metrics_write = Instant::now();
        Ok(())
    }

    fn hardware_action(&mut self, action: hardware_keys::Action) {
        if (self.greeter_mode || self.session_lock.is_some()) && !action.allowed_when_locked() {
            return;
        }
        match action {
            ShortcutAction::Overview => {
                let previous = self.view_mode;
                self.set_view_mode(ViewMode::Overview, Instant::now());
                if let ViewMode::Workspace(index) = previous {
                    // Keep keyboard focus on the originating card until the pointer moves.
                    self.set_overview_hovered(Some(index));
                }
                return;
            }
            ShortcutAction::Settings => {
                if let Err(error) = self.open_native_settings() {
                    tracing::warn!(%error, "settings shortcut failed");
                }
                return;
            }
            ShortcutAction::Lock => {
                if let Err(error) = self.lock_session() {
                    tracing::warn!(%error, "lock shortcut failed");
                }
                return;
            }
            _ => {}
        }
        if action == hardware_keys::Action::Screenshot {
            // Never export a stale unlocked frame from the greeter/lock transition.
            if self.greeter_mode
                || self.session_lock.is_some()
                || self.screensaver.is_covering()
                || self.hardware_keys.pending()
            {
                return;
            }
            let mut capture = if let Some(gpu) = self.output.gpu.as_mut() {
                match gpu.capture(self.output.front, self.output.physical_size) {
                    Ok(frame) => frame,
                    Err(error) => {
                        tracing::warn!(%error, "screenshot readback failed");
                        return;
                    }
                }
            } else {
                hardware_keys::Capture {
                    pixels: self.output.canvas[self.output.front].clone(),
                    width: self.output.physical_size.w,
                    height: self.output.physical_size.h,
                    stride: self.output.physical_size.w * 4,
                }
            };
            if let Some(cursor) = self.output.cursor.as_ref() {
                cursor.overlay_capture(&mut capture);
            }
            self.hardware_keys.capture(capture);
        } else {
            self.hardware_keys.submit(action);
        }
    }

    fn advance_hardware_keys(&mut self) {
        if let Some(action) = self.held_hardware_keys.tick(Instant::now()) {
            self.hardware_action(action);
        }
        let mut last = None;
        while let Some(result) = self.hardware_keys.poll() {
            last = Some(result);
        }
        if let Some(result) = last {
            let detail = match result {
                Ok(detail) => detail,
                Err(error) => {
                    tracing::warn!(%error, "hardware key action failed");
                    error
                }
            };
            // Reuse a single transient notice rather than stacking key-repeat notifications.
            let id = *self
                .hardware_notice_id
                .get_or_insert(self.next_notification_id);
            let volume = detail.starts_with("Volume ");
            if volume && detail != "Volume muted" && detail != "Volume 0%" {
                hardware_keys::play_volume_tick();
            }
            if let Err(error) = self.upsert_application_notification(
                id,
                if volume {
                    "Volume"
                } else {
                    "Hardware controls"
                }
                .into(),
                detail,
            ) {
                tracing::warn!(%error, "hardware key feedback failed");
            }
            if volume && let Some(toast) = self.notification_toasts.iter_mut().find(|t| t.id == id)
            {
                toast.remaining = Duration::from_secs(2);
            }
        }
    }

    fn input_deliverable(&mut self, event: &InputEvent<LibinputInputBackend>) -> bool {
        let held = match event {
            InputEvent::Keyboard { event } => Some((
                0,
                u32::from(event.key_code()),
                event.state() == smithay::backend::input::KeyState::Pressed,
            )),
            InputEvent::PointerButton { event } => Some((
                1,
                event.button_code(),
                event.state() == ButtonState::Pressed,
            )),
            _ => None,
        };
        let button = match event {
            InputEvent::PointerButton { event } => Some(event.state()),
            _ => None,
        };
        self.input_deliverable_for(
            held,
            button,
            !matches!(
                event,
                InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }
            ),
        )
    }

    fn input_deliverable_for(
        &mut self,
        held: Option<(u8, u32, bool)>,
        button_state: Option<ButtonState>,
        not_device: bool,
    ) -> bool {
        let waking_display = self.idle_runtime.display_asleep;
        if not_device {
            if self.idle_runtime.sleep_fade.is_some() {
                self.output_dirty = true;
                self.full_output_damage = true;
            }
            self.idle_runtime.activity(Instant::now());
            if let Some((kind, code, pressed)) = held {
                self.idle_runtime.held(kind, code, pressed);
            }
            if self.idle_runtime.display_asleep
                && let Err(error) = self.set_display_sleep(false)
            {
                tracing::warn!(%error, "display wake failed");
                return false;
            }
        }
        if not_device {
            let now = Instant::now();
            let settings = self.effective_screensaver_settings();
            let dismiss_preview = self
                .screensaver_preview
                .as_mut()
                .is_some_and(|preview| preview.dismisses_on_input(button_state));
            if self.screensaver_preview.is_some() && !dismiss_preview {
                return false;
            }
            if dismiss_preview {
                self.screensaver_preview = None;
                let _ = self.screensaver.input(now, settings);
                self.output_dirty = true;
                self.full_output_damage = true;
                tracing::info!("screensaver preview dismissed by consumed input");
                return false;
            }
            match self.screensaver.input(now, settings) {
                screensaver::InputDisposition::Deliver => {}
                screensaver::InputDisposition::Consume => {
                    self.held_hardware_keys = hardware_keys::HeldKeys::default();
                    self.output_dirty = true;
                    self.full_output_damage = true;
                    tracing::info!("screensaver dismissed by consumed wake input");
                    return false;
                }
                screensaver::InputDisposition::ConsumeAndLock => {
                    self.held_hardware_keys = hardware_keys::HeldKeys::default();
                    self.output_dirty = true;
                    self.full_output_damage = true;
                    if let Err(error) = self.lock_session() {
                        tracing::error!(%error, "wake at lock boundary failed closed");
                    }
                    return false;
                }
            }
        }
        !waking_display
    }

    fn process_input(&mut self, event: InputEvent<LibinputInputBackend>) {
        let deliver = self.input_deliverable(&event);
        self.process_trackpad_gesture(&event, deliver);
        if self.process_touch_input(&event, deliver) {
            return;
        }
        if !deliver {
            self.cancel_touch();
            return;
        }
        match event {
            InputEvent::DeviceAdded { mut device } => {
                let sysname = device.sysname().to_owned();
                self.configure_natural_scroll(&mut device);
                configure_touchpad_tapping(&mut device);
                self.input_devices
                    .retain(|current| current.sysname() != sysname);
                self.input_devices.push(device);
            }
            InputEvent::DeviceRemoved { device } => {
                self.cancel_touch();
                self.touch
                    .entries
                    .retain(|(name, _), _| name != device.sysname());
                self.idle_runtime.held.clear();
                for contact in self.touch.entries.values() {
                    self.idle_runtime.held(2, contact.id, true);
                }
                self.held_hardware_keys = hardware_keys::HeldKeys::default();
                let sysname = device.sysname().to_owned();
                self.input_devices
                    .retain(|current| current.sysname() != sysname);
            }
            InputEvent::Keyboard { event } => {
                self.process_keyboard(event.key_code(), event.state(), event.time_msec());
            }
            InputEvent::PointerMotion { event } => {
                let previous = self.pointer_location;
                self.pointer_location += event.delta();
                self.clamp_pointer();
                if let Err(error) = self.refresh_notification_toasts(Instant::now()) {
                    tracing::warn!(?error, "could not update notification hover");
                }
                self.update_overview_hover();
                self.damage_cursor_motion(previous);
                if !self.touch.dragging() {
                    self.update_interactive_action();
                }
                self.update_cursor_shape();
                if self.view_transition.is_some() {
                    return;
                }
                self.send_pointer_motion(event.time_msec());
            }
            InputEvent::PointerMotionAbsolute { event } => {
                self.process_absolute_motion(
                    event.position_transformed(self.output.size.to_logical(1)),
                    event.time_msec(),
                );
            }
            InputEvent::PointerAxis { event } => {
                if self.view_transition.is_some() {
                    return;
                }
                if (self.view_mode == ViewMode::Overview && self.native_pointer_target().is_none())
                    || self.overview_context_menu.is_some()
                {
                    return;
                }
                if self.notification_at_pointer().is_some() {
                    return;
                }
                self.send_pointer_motion(event.time_msec());
                if event.source() == AxisSource::Wheel {
                    let horizontal = scaled_axis_value(
                        event.source(),
                        event.amount(Axis::Horizontal),
                        event.amount_v120(Axis::Horizontal),
                        self.preferences.scroll_speed,
                    )
                    .unwrap_or_default();
                    let vertical = scaled_axis_value(
                        event.source(),
                        event.amount(Axis::Vertical),
                        event.amount_v120(Axis::Vertical),
                        self.preferences.scroll_speed,
                    )
                    .unwrap_or_default();
                    if horizontal != 0.0 || vertical != 0.0 {
                        if let Some(animation) = self.wheel_animation.as_mut() {
                            animation.merge(horizontal, vertical, event.time_msec());
                        } else {
                            self.wheel_animation = Some(WheelAnimation {
                                horizontal_remaining: horizontal,
                                vertical_remaining: vertical,
                                frames_remaining: WHEEL_ANIMATION_FRAMES,
                                next_frame_at: Instant::now(),
                                time: event.time_msec(),
                                horizontal_direction: event.relative_direction(Axis::Horizontal),
                                vertical_direction: event.relative_direction(Axis::Vertical),
                            });
                        }
                    }
                } else if let Some(pointer) = self.seat.get_pointer() {
                    pointer.axis(
                        self,
                        pointer_axis_frame(
                            event.time_msec(),
                            event.source(),
                            event.amount(Axis::Horizontal),
                            event.amount(Axis::Vertical),
                            event.amount_v120(Axis::Horizontal),
                            event.amount_v120(Axis::Vertical),
                            self.preferences.scroll_speed,
                            event.relative_direction(Axis::Horizontal),
                            event.relative_direction(Axis::Vertical),
                        ),
                    );
                    pointer.frame(self);
                }
            }
            InputEvent::PointerButton { event } => {
                if self.touch.dragging() {
                    self.cancel_touch();
                }
                self.process_pointer_button(event.button_code(), event.state(), event.time_msec());
            }
            _ => {}
        }
    }

    fn process_keyboard(
        &mut self,
        key_code: smithay::input::keyboard::Keycode,
        key_state: smithay::backend::input::KeyState,
        time: u32,
    ) {
        let input_at = Instant::now();
        let serial = SERIAL_COUNTER.next_serial();
        if let Some(keyboard) = self.seat.get_keyboard() {
            let mut requested_desktop = None;
            let mut requested_view = None;
            keyboard.input::<(), _>(
                self,
                key_code,
                key_state,
                serial,
                time,
                |state, modifiers, key| {
                    if state.global_settings_visible()
                        && state
                            .shortcut_recording_until
                            .is_some_and(|until| Instant::now() < until)
                    {
                        return smithay::input::keyboard::FilterResult::Forward;
                    }
                    if key_state == smithay::backend::input::KeyState::Released
                        && state.held_hardware_keys.release(key_code.raw())
                    {
                        return smithay::input::keyboard::FilterResult::Intercept(());
                    }
                    let binding = ShortcutBinding::new(
                        key.modified_sym().raw(),
                        u8::from(modifiers.shift)
                            | (u8::from(modifiers.ctrl) << 1)
                            | (u8::from(modifiers.alt) << 2)
                            | (u8::from(modifiers.logo) << 3),
                    );
                    if let Some(action) = state.preferences.shortcuts.action(binding) {
                        if let Some(action) = state.held_hardware_keys.key(
                            key_code.raw(),
                            action,
                            key_state == smithay::backend::input::KeyState::Pressed,
                            input_at,
                        ) {
                            state.hardware_action(action);
                        }
                        return smithay::input::keyboard::FilterResult::Intercept(());
                    }
                    if key_state == smithay::backend::input::KeyState::Pressed
                        && key.modified_sym().raw() == keysyms::KEY_XF86PowerOff
                        && !modifiers.shift
                        && !modifiers.ctrl
                        && !modifiers.alt
                        && !modifiers.logo
                        && !state.greeter_mode
                    {
                        // Holding the press back keeps its release from the
                        // focused program, and a held key repeats silently.
                        // While locked the key is held back but opens nothing.
                        if state.held_hardware_keys.intercept(key_code.raw())
                            && state.session_lock.is_none()
                            && let Err(error) = state.power_key_dialog()
                        {
                            tracing::warn!(%error, "power key dialog failed");
                        }
                        return smithay::input::keyboard::FilterResult::Intercept(());
                    }
                    if state.session_lock.is_some() {
                        return smithay::input::keyboard::FilterResult::Forward;
                    }
                    if state.native_modal_visible() {
                        return smithay::input::keyboard::FilterResult::Forward;
                    }
                    let keysym = key
                        .raw_latin_sym_or_raw_current_sym()
                        .map(|keysym| keysym.raw());
                    if key_state == smithay::backend::input::KeyState::Pressed
                        && let Some(edit) = state.workspace_title_edit.as_mut()
                    {
                        let modified = key.modified_sym();
                        if modified.raw() == keysyms::KEY_Escape {
                            state.finish_workspace_title_edit(false);
                        } else if modified.raw() == keysyms::KEY_Return
                            || modified.raw() == keysyms::KEY_KP_Enter
                            || modified.raw() == keysyms::KEY_Tab
                        {
                            state.finish_workspace_title_edit(true);
                        } else {
                            edit.key(
                                modified.raw(),
                                modified.key_char(),
                                modifiers.ctrl,
                                modifiers.shift,
                            );
                            state.output_dirty = true;
                            state.full_output_damage = true;
                        }
                        return smithay::input::keyboard::FilterResult::Intercept(());
                    }
                    if key_state == smithay::backend::input::KeyState::Pressed
                        && state.native_shell_visible()
                        && state.native_shell.popups.is_empty()
                        && state.workspace_creation.is_none()
                        && state.dnd_icon.is_none()
                        && state.touch.entries.is_empty()
                        && state.view_transition.is_none()
                        && !modifiers.ctrl
                        && !modifiers.logo
                        && !modifiers.alt
                    {
                        let symbol = key.modified_sym().raw();
                        if matches!(symbol, keysyms::KEY_Tab | keysyms::KEY_ISO_Left_Tab) {
                            // Tab moves focus into GTK. Its buttons own Enter until a card
                            // is highlighted again by an arrow or pointer movement.
                            state.set_overview_hovered(None);
                        } else if !modifiers.shift
                            && let Some(action) = overview_keys::card_action(
                                symbol,
                                state.output.primary_size(),
                                &state.workspace_active,
                                state.overview_hovered,
                            )
                        {
                            state.held_hardware_keys.intercept(key_code.raw());
                            match action {
                                overview_keys::CardAction::Highlight(index) => {
                                    state.set_overview_hovered(Some(index))
                                }
                                overview_keys::CardAction::Open(index) => {
                                    requested_view = Some(ViewMode::Workspace(index))
                                }
                            }
                            return smithay::input::keyboard::FilterResult::Intercept(());
                        }
                    }
                    if modifiers.ctrl
                        && modifiers.logo
                        && !modifiers.alt
                        && !modifiers.shift
                        && !state.greeter_mode
                        && state.view_transition.is_none()
                        && let ViewMode::Workspace(index) = state.view_mode
                        && let Some(digit) =
                            keysym.filter(|k| (keysyms::KEY_1..=keysyms::KEY_9).contains(k))
                    {
                        if key_state == smithay::backend::input::KeyState::Pressed {
                            requested_desktop = Some((index, (digit - keysyms::KEY_1 + 1) as u8));
                        }
                        return smithay::input::keyboard::FilterResult::Intercept(());
                    }
                    if let Some(view) = keysym.and_then(|keysym| {
                        if modifiers.ctrl && modifiers.shift && keysym == keysyms::KEY_space {
                            return None;
                        }
                        active_navigation_shortcut(
                            state.view_mode,
                            &state.workspace_active,
                            keysym,
                            modifiers.ctrl,
                            modifiers.shift,
                        )
                    }) {
                        if key_state == smithay::backend::input::KeyState::Pressed {
                            requested_view = Some(view);
                        }
                        smithay::input::keyboard::FilterResult::Intercept(())
                    } else if transition_blocks_key(state.view_transition.is_some(), key_state) {
                        smithay::input::keyboard::FilterResult::Intercept(())
                    } else {
                        smithay::input::keyboard::FilterResult::Forward
                    }
                },
            );
            // Setting keyboard focus inside the input filter would re-enter Smithay.
            if let Some(view) = requested_view {
                self.set_view_mode(view, input_at);
            } else if let Some((workspace, desktop)) = requested_desktop {
                self.switch_local_desktop(workspace, desktop, time);
            }
        }
    }

    fn process_absolute_motion(&mut self, position: Point<f64, Logical>, time: u32) {
        let previous = self.pointer_location;
        self.pointer_location = position;
        self.clamp_pointer();
        if let Err(error) = self.refresh_notification_toasts(Instant::now()) {
            tracing::warn!(?error, "could not update notification hover");
        }
        self.update_overview_hover();
        self.damage_cursor_motion(previous);
        if !self.touch.dragging() {
            self.update_interactive_action();
        }
        self.update_cursor_shape();
        if self.view_transition.is_some() {
            return;
        }
        self.send_pointer_motion(time);
    }

    fn process_pointer_button(&mut self, button: u32, state: ButtonState, time: u32) {
        if transition_blocks_pointer_button(
            self.view_transition.is_some(),
            self.view_mode,
            self.overview_click_intercepted,
            state,
        ) {
            // The press that selects a Workspace in Overview starts the
            // transition before its matching release arrives. Consume
            // that release here, but also clear the interception latch;
            // otherwise the first real Workspace click is discarded.
            if release_finishes_intercepted_transition(state) {
                self.overview_click_intercepted = false;
                self.notification_buttons.remove(&button);
                self.compositor_resize_intercepted = false;
                self.pressed_serial = None;
            }
            return;
        }
        let over_notification = self.notification_at_pointer().is_some();
        match notification_button_action(
            &mut self.notification_buttons,
            button,
            state,
            over_notification,
        ) {
            NotificationButtonAction::Activate => {
                self.activate_notification_at_pointer(button);
                return;
            }
            NotificationButtonAction::Consume => return,
            NotificationButtonAction::Pass => {}
        }
        if self.native_modal_visible()
            || self.native_pointer_target().is_some()
            || !self.native_shell.pointer_buttons.is_empty()
        {
            if state == ButtonState::Pressed {
                self.native_shell.pointer_buttons.insert(button);
                self.set_overview_hovered(None);
                self.focus_native_shell();
            } else {
                self.native_shell.pointer_buttons.remove(&button);
            }
            if self.overview_click_intercepted {
                if state == ButtonState::Released {
                    self.overview_click_intercepted = false;
                }
                return;
            }
            self.send_pointer_motion(time);
            if let Some(pointer) = self.seat.get_pointer() {
                pointer.button(
                    self,
                    &smithay::input::pointer::ButtonEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                        button,
                        state,
                    },
                );
                pointer.frame(self);
            }
            return;
        }
        if button == 0x110 && self.workspace_title_edit.is_some() {
            let edit = self.workspace_title_edit.as_mut().unwrap();
            if state == ButtonState::Released {
                edit.dragging = false;
                self.overview_click_intercepted = false;
                return;
            }
            let rect = overview_layout(self.output.primary_size(), &self.workspace_active)
                .into_iter()
                .find(|(_, index)| *index == edit.workspace)
                .map(|(viewport, _)| self.output.on_primary(overview_title_editor_rect(viewport)));
            if let Some(rect) = rect
                && rect.contains(CorePoint::new(
                    self.pointer_location.x,
                    self.pointer_location.y,
                ))
            {
                let caret = title_position_at(
                    &edit.input,
                    edit.caret,
                    rect.width,
                    self.pointer_location.x - f64::from(rect.x),
                );
                edit.move_to(caret, false);
                edit.dragging = true;
                self.output_dirty = true;
                self.full_output_damage = true;
                return;
            }
            self.finish_workspace_title_edit(true);
        }
        let serial = SERIAL_COUNTER.next_serial();
        match state {
            ButtonState::Pressed => {
                let target = self.view_target().map(|target| target.surface);
                let target_is_overlay_popup = target.as_ref().is_some_and(|target| {
                    self.popups
                        .iter()
                        .any(|popup| popup.role == PopupRole::Overlay && popup.surface == *target)
                });
                if should_dismiss_overlay_popups(
                    self.direct_surface_role(target.as_ref()),
                    target_is_overlay_popup,
                ) {
                    self.dismiss_overlay_popups_outside_target(target.as_ref());
                }
                if let Some(confirmation) = self.workspace_close_confirmation {
                    self.overview_click_intercepted = true;
                    match workspace_close_confirmation_action(
                        self.output.primary_size(),
                        self.output.primary_point(self.pointer_location),
                        button,
                    ) {
                        Some(WorkspaceCloseAction::Cancel) => {
                            self.workspace_close_confirmation = None;
                            self.update_overview_hover();
                            self.output_dirty = true;
                            self.full_output_damage = true;
                        }
                        Some(WorkspaceCloseAction::Confirm) => {
                            self.close_workspace(confirmation.workspace);
                        }
                        None => {}
                    }
                    return;
                }
                if self.view_mode == ViewMode::Overview
                    && let Some(workspace) = overview_close_hit(
                        self.output.primary_size(),
                        &self.workspace_active,
                        self.output.primary_point(self.pointer_location),
                        button,
                    )
                {
                    self.overview_click_intercepted = true;
                    self.request_close_workspace(workspace);
                    return;
                }
                if self.view_mode == ViewMode::Overview
                    && let Some(workspace) = overview_title_hit(
                        &self.workspace_models,
                        &self.workspace_active,
                        self.output.primary_size(),
                        self.output.primary_point(self.pointer_location),
                        button,
                    )
                {
                    self.overview_click_intercepted = true;
                    self.set_overview_hovered(Some(workspace));
                    self.begin_workspace_title_edit(workspace);
                    return;
                }
                if self.view_mode == ViewMode::Overview && button == 0x111 {
                    self.overview_click_intercepted = true;
                    self.overview_context_menu = overview_context_target(
                        &self.workspace_models,
                        &self.workspace_active,
                        self.output.primary_size(),
                        self.view_mode,
                        self.pointer_location,
                        button,
                    )
                    .map(|workspace| OverviewContextMenu {
                        workspace,
                        origin: {
                            let p = self.output.primary_point(self.pointer_location);
                            CorePoint::new(p.x, p.y)
                        },
                    });
                    self.output_dirty = true;
                    self.full_output_damage = true;
                    self.send_pointer_motion(time);
                    return;
                }
                if let Some(menu) = self.overview_context_menu {
                    self.overview_click_intercepted = true;
                    let action = overview_menu_action(
                        self.output.primary_size(),
                        menu,
                        self.output.primary_point(self.pointer_location),
                        button,
                    );
                    self.overview_context_menu = None;
                    self.output_dirty = true;
                    self.full_output_damage = true;
                    match action {
                        Some(OverviewMenuAction::Open) => {
                            self.set_view_mode(ViewMode::Workspace(menu.workspace), Instant::now());
                        }
                        Some(OverviewMenuAction::Tiled) => {
                            self.workspace_models[menu.workspace]
                                .set_layout_mode(LayoutMode::Tiled);
                            self.configure_workspace(menu.workspace);
                            self.damage_workspace(menu.workspace, true);
                        }
                        Some(OverviewMenuAction::Floating) => {
                            self.workspace_models[menu.workspace]
                                .set_layout_mode(LayoutMode::Floating);
                            self.configure_workspace(menu.workspace);
                            self.damage_workspace(menu.workspace, true);
                        }
                        None => {}
                    }
                    return;
                }
                if let Some(view) = overview_click_target(
                    &self.workspace_models,
                    &self.workspace_active,
                    self.output.primary_size(),
                    self.view_mode,
                    self.pointer_location,
                    button,
                ) {
                    self.overview_click_intercepted = true;
                    self.set_view_mode(view, Instant::now());
                    self.send_pointer_motion(time);
                    return;
                }
                self.pressed_serial = Some(serial);
                if let Some(target) = self.view_target() {
                    let workspace = target.workspace;
                    let workspace_point = target.workspace_point;
                    if let Some(window) = input_window(target.scene) {
                        let _ = self.workspace_models[workspace].click_window(window);
                        self.damage_workspace(workspace, false);
                    }
                    self.focus_input_target(&target, serial);
                    if button == 0x110
                        && self.workspace_models[workspace].layout_mode() == LayoutMode::Floating
                        && let SceneTarget::Client(window) = target.scene
                        && let Some(geometry) =
                            self.workspace_models[workspace].window_geometry(window)
                        && let Some(edges) = floating_resize_edge(
                            geometry,
                            CorePoint::new(workspace_point.x, workspace_point.y),
                            FLOATING_RESIZE_MARGIN,
                        )
                    {
                        self.interactive_action = Some(InteractiveAction::Resize {
                            workspace,
                            window,
                            start: CorePoint::new(workspace_point.x, workspace_point.y),
                            geometry,
                            edges,
                        });
                        self.compositor_resize_intercepted = true;
                        return;
                    }
                }
            }
            ButtonState::Released => {
                if self.overview_click_intercepted {
                    self.overview_click_intercepted = false;
                    return;
                }
                if self.compositor_resize_intercepted {
                    self.update_interactive_action();
                    self.finish_interactive_action();
                    self.interactive_action = None;
                    self.clear_snap_preview();
                    self.pressed_serial = None;
                    self.compositor_resize_intercepted = false;
                    self.update_cursor_shape();
                    return;
                }
                self.update_interactive_action();
                self.finish_interactive_action();
                self.interactive_action = None;
                self.clear_snap_preview();
                self.pressed_serial = None;
                self.update_cursor_shape();
            }
        }
        // Pointer motion is suppressed while the Overview zoom is
        // running. Re-evaluate the final Workspace target before
        // delivering the button so a stationary pointer can click
        // the rail on its first attempt.
        self.send_pointer_motion(time);
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.button(
                self,
                &smithay::input::pointer::ButtonEvent {
                    button,
                    state,
                    serial,
                    time,
                },
            );
            pointer.frame(self);
        }
    }

    fn configure_natural_scroll(&self, device: &mut LibinputDevice) {
        if !device.config_scroll_has_natural_scroll() {
            return;
        }
        if let Err(error) = device.config_scroll_set_natural_scroll_enabled(
            libinput_natural_scroll_enabled(self.preferences.natural_scroll),
        ) {
            tracing::warn!(
                ?error,
                device = device.name(),
                "could not configure natural scrolling"
            );
        }
    }

    fn apply_natural_scroll_to_devices(&mut self) {
        let enabled = libinput_natural_scroll_enabled(self.preferences.natural_scroll);
        for device in &mut self.input_devices {
            if device.config_scroll_has_natural_scroll()
                && let Err(error) = device.config_scroll_set_natural_scroll_enabled(enabled)
            {
                tracing::warn!(
                    ?error,
                    device = device.name(),
                    "could not update natural scrolling"
                );
            }
        }
    }

    fn clamp_pointer(&mut self) {
        let monitors = if self.greeter_mode || self.session_lock.is_some() {
            &self.monitors[..self.monitors.len().min(1)]
        } else {
            &self.monitors
        };
        self.pointer_location = displays::constrain(self.pointer_location, monitors);
    }

    fn send_pointer_motion(&mut self, time: u32) {
        if let ViewMode::Workspace(index) = self.view_mode
            && !self.workspace_models[index]
                .rail_geometry()
                .contains(CorePoint::new(
                    self.pointer_location.x,
                    self.pointer_location.y,
                ))
        {
            self.clear_window_previews();
        }

        if self.native_shell_visible() {
            let under = self.native_pointer_target();
            if let Some(pointer) = self.seat.get_pointer() {
                pointer.motion(
                    self,
                    under,
                    &smithay::input::pointer::MotionEvent {
                        location: self.pointer_location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time,
                    },
                );
                pointer.frame(self);
            }
            return;
        }
        let target = (workspace_pointer_routing_enabled(self.view_mode)
            && self.overview_context_menu.is_none()
            && self.workspace_close_confirmation.is_none()
            && self.notification_at_pointer().is_none())
        .then(|| self.view_target())
        .flatten();
        if let Some(target) = &target
            && let Some(window) = input_window(target.scene)
            && self.workspace_models[target.workspace].focus_policy() == FocusPolicy::Pointer
        {
            let _ = self.workspace_models[target.workspace].pointer_enter(window);
            self.focus_input_target(target, SERIAL_COUNTER.next_serial());
        }
        if let Some(pointer) = self.seat.get_pointer() {
            let event_location = target
                .as_ref()
                .map(|target| target.workspace_point)
                .unwrap_or(self.pointer_location);
            let under = target.map(|target| (target.surface, target.surface_origin));
            pointer.motion(
                self,
                under,
                &smithay::input::pointer::MotionEvent {
                    location: event_location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            pointer.frame(self);
        }
    }
}

fn portal_workspace_capability(capability: Capability) -> Option<WorkspaceCapability> {
    match capability {
        Capability::Camera => Some(WorkspaceCapability::Camera),
        Capability::Microphone => Some(WorkspaceCapability::Microphone),
        Capability::ScreenCast => Some(WorkspaceCapability::ScreenSharing),
        Capability::RemoteDesktop => Some(WorkspaceCapability::RemoteDesktop),
        Capability::SaveFile => Some(WorkspaceCapability::PersistentStorage),
        Capability::Notifications
        | Capability::OpenFile
        | Capability::OpenUri
        | Capability::Location => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NotificationButtonAction {
    Activate,
    Consume,
    Pass,
}

/// Notifications are drawn above every window and shell panel, so they take a
/// press first. Dismissing one uncovers whatever is behind it, so the release of
/// the same button must not reach that. `held` has the buttons that went down on
/// a notification. Each button counts by itself: one that went down in a panel
/// also comes up there.
fn notification_button_action(
    held: &mut HashSet<u32>,
    button: u32,
    state: ButtonState,
    over_notification: bool,
) -> NotificationButtonAction {
    match state {
        ButtonState::Pressed if over_notification => {
            held.insert(button);
            NotificationButtonAction::Activate
        }
        ButtonState::Pressed => {
            // A release can get lost, for example to a screen lock.
            held.remove(&button);
            NotificationButtonAction::Pass
        }
        ButtonState::Released if held.remove(&button) => NotificationButtonAction::Consume,
        ButtonState::Released => NotificationButtonAction::Pass,
    }
}

const fn release_finishes_intercepted_transition(state: ButtonState) -> bool {
    matches!(state, ButtonState::Released)
}

/// A release always goes through. The window in front already knows that Ctrl
/// is down from the shortcut that opened it, and would keep it down.
fn transition_blocks_key(
    transitioning: bool,
    key_state: smithay::backend::input::KeyState,
) -> bool {
    transitioning && key_state == smithay::backend::input::KeyState::Pressed
}

fn transition_blocks_pointer_button(
    transitioning: bool,
    view_mode: ViewMode,
    overview_click_intercepted: bool,
    _state: ButtonState,
) -> bool {
    transitioning && (view_mode == ViewMode::Overview || overview_click_intercepted)
}

const CURSOR_WIDTH: usize = 24;
const CURSOR_HEIGHT: usize = 32;
const DEFAULT_CURSOR_GLYPH: [&str; 19] = [
    "##",
    "#+#",
    "#++#",
    "#+++#",
    "#++++#",
    "#+++++#",
    "#++++++#",
    "#+++++++#",
    "#++++++++#",
    "#+++++++++#",
    "#++++++#####",
    "#+++#++#",
    "#++# #++#",
    "#+#  #++#",
    "##    #++#",
    "#      #++#",
    "       #++#",
    "       #++#",
    "        ##",
];

fn default_cursor_buffer() -> MemoryRenderBuffer {
    MemoryRenderBuffer::from_slice(
        &default_cursor_pixels(),
        Fourcc::Argb8888,
        (CURSOR_WIDTH as i32, CURSOR_HEIGHT as i32),
        1,
        Transform::Normal,
        None,
    )
}

fn cursor_buffer(shape: CursorShape) -> MemoryRenderBuffer {
    let pixels = match shape {
        CursorShape::Arrow => default_cursor_pixels(),
        _ => resize_cursor_pixels(shape),
    };
    MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (CURSOR_WIDTH as i32, CURSOR_HEIGHT as i32),
        1,
        Transform::Normal,
        None,
    )
}

fn compositor_cursor_location(
    location: Point<f64, Logical>,
    shape: CursorShape,
) -> Point<f64, Logical> {
    if shape == CursorShape::Arrow {
        location
    } else {
        (location.x - 12.0, location.y - 12.0).into()
    }
}

fn resize_cursor_pixels(shape: CursorShape) -> Vec<u8> {
    let mut core = vec![false; CURSOR_WIDTH * CURSOR_HEIGHT];
    let lines = match shape {
        CursorShape::HorizontalResize => [
            (3, 12, 20, 12),
            (3, 12, 8, 7),
            (3, 12, 8, 17),
            (20, 12, 15, 7),
            (20, 12, 15, 17),
        ],
        CursorShape::VerticalResize => [
            (12, 3, 12, 20),
            (12, 3, 7, 8),
            (12, 3, 17, 8),
            (12, 20, 7, 15),
            (12, 20, 17, 15),
        ],
        CursorShape::DiagonalNwSeResize => [
            (4, 4, 19, 19),
            (4, 4, 4, 10),
            (4, 4, 10, 4),
            (19, 19, 13, 19),
            (19, 19, 19, 13),
        ],
        CursorShape::DiagonalNeSwResize => [
            (19, 4, 4, 19),
            (19, 4, 13, 4),
            (19, 4, 19, 10),
            (4, 19, 4, 13),
            (4, 19, 10, 19),
        ],
        CursorShape::Arrow => unreachable!("arrow has its own cursor pixels"),
    };
    for (x0, y0, x1, y1) in lines {
        mark_cursor_line(&mut core, x0, y0, x1, y1);
    }

    let mut pixels = vec![0; CURSOR_WIDTH * CURSOR_HEIGHT * 4];
    for y in 0..CURSOR_HEIGHT {
        for x in 0..CURSOR_WIDTH {
            if !core[y * CURSOR_WIDTH + x] {
                continue;
            }
            for dy in -1..=1 {
                for dx in -1..=1 {
                    set_cursor_pixel(&mut pixels, x as i32 + dx, y as i32 + dy, 48);
                }
            }
        }
    }
    for y in 0..CURSOR_HEIGHT {
        for x in 0..CURSOR_WIDTH {
            if core[y * CURSOR_WIDTH + x] {
                set_cursor_pixel(&mut pixels, x as i32, y as i32, 244);
            }
        }
    }
    pixels
}

fn mark_cursor_line(mask: &mut [bool], mut x0: i32, mut y0: i32, x1: i32, y1: i32) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut error = dx + dy;
    loop {
        if x0 >= 0 && y0 >= 0 && x0 < CURSOR_WIDTH as i32 && y0 < CURSOR_HEIGHT as i32 {
            mask[y0 as usize * CURSOR_WIDTH + x0 as usize] = true;
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let twice_error = 2 * error;
        if twice_error >= dy {
            error += dy;
            x0 += sx;
        }
        if twice_error <= dx {
            error += dx;
            y0 += sy;
        }
    }
}

const fn overview_is_ready(
    shell_rails: usize,
    empty_states: usize,
    workspace_count: usize,
) -> bool {
    workspace_count > 0 && shell_rails == workspace_count && empty_states == workspace_count
}

fn set_cursor_pixel(pixels: &mut [u8], x: i32, y: i32, shade: u8) {
    if x < 0 || y < 0 || x >= CURSOR_WIDTH as i32 || y >= CURSOR_HEIGHT as i32 {
        return;
    }
    let offset = (y as usize * CURSOR_WIDTH + x as usize) * 4;
    pixels[offset] = shade;
    pixels[offset + 1] = shade;
    pixels[offset + 2] = shade;
    pixels[offset + 3] = 255;
}

fn default_cursor_pixels() -> Vec<u8> {
    let mut pixels = vec![0; CURSOR_WIDTH * CURSOR_HEIGHT * 4];
    for (y, row) in DEFAULT_CURSOR_GLYPH.iter().enumerate() {
        for (x, pixel) in row.bytes().enumerate() {
            let shade = match pixel {
                b'#' => 48,
                b'+' => 244,
                b' ' => continue,
                _ => unreachable!("default cursor glyph contains only #, +, and spaces"),
            };
            if x >= CURSOR_WIDTH || y >= CURSOR_HEIGHT {
                continue;
            }
            let offset = (y * CURSOR_WIDTH + x) * 4;
            pixels[offset] = shade;
            pixels[offset + 1] = shade;
            pixels[offset + 2] = shade;
            pixels[offset + 3] = 255;
        }
    }
    pixels
}

const fn cursor_shape_for_resize_edge(edge: xdg_toplevel::ResizeEdge) -> CursorShape {
    match edge {
        xdg_toplevel::ResizeEdge::Top | xdg_toplevel::ResizeEdge::Bottom => {
            CursorShape::VerticalResize
        }
        xdg_toplevel::ResizeEdge::Left | xdg_toplevel::ResizeEdge::Right => {
            CursorShape::HorizontalResize
        }
        xdg_toplevel::ResizeEdge::TopLeft | xdg_toplevel::ResizeEdge::BottomRight => {
            CursorShape::DiagonalNwSeResize
        }
        xdg_toplevel::ResizeEdge::TopRight | xdg_toplevel::ResizeEdge::BottomLeft => {
            CursorShape::DiagonalNeSwResize
        }
        xdg_toplevel::ResizeEdge::None => CursorShape::Arrow,
        _ => CursorShape::Arrow,
    }
}

const fn overview_uses_default_cursor(view_mode: ViewMode) -> bool {
    matches!(view_mode, ViewMode::Overview)
}

const fn workspace_pointer_routing_enabled(view_mode: ViewMode) -> bool {
    matches!(view_mode, ViewMode::Workspace(_))
}

fn cursor_damage(
    location: Point<f64, Logical>,
    output_size: Size<i32, Physical>,
    scale: f64,
) -> Option<Rectangle<i32, Physical>> {
    Rectangle::<i32, Logical>::new(
        (
            location.x.floor() as i32 - 32,
            location.y.floor() as i32 - 32,
        )
            .into(),
        (96, 96).into(),
    )
    .intersection(Rectangle::from_size(output_size.to_logical(1)))
    .map(|damage| damage.to_physical_precise_round(scale))
}

fn dnd_icon_damage(
    location: Point<f64, Logical>,
    output_size: Size<i32, Physical>,
    scale: f64,
) -> Option<Rectangle<i32, Physical>> {
    Rectangle::<i32, Logical>::new(
        (
            location.x.floor() as i32 - 32,
            location.y.floor() as i32 - 32,
        )
            .into(),
        (384, 128).into(),
    )
    .intersection(Rectangle::from_size(output_size.to_logical(1)))
    .map(|damage| damage.to_physical_precise_round(scale))
}

fn dnd_icon_origin(location: Point<f64, Logical>) -> Point<i32, Logical> {
    (
        location.x.round() as i32 + 10,
        location.y.round() as i32 + 10,
    )
        .into()
}

fn core_rect(size: Size<i32, Physical>) -> CoreRect {
    CoreRect::new(0, 0, size.w, size.h)
}

const fn layout_mode_label(mode: LayoutMode) -> &'static str {
    match mode {
        LayoutMode::Tiled => "tiled",
        LayoutMode::Floating => "floating",
    }
}

fn parse_layout_mode(value: &str) -> Option<LayoutMode> {
    match value {
        "tiled" => Some(LayoutMode::Tiled),
        "floating" => Some(LayoutMode::Floating),
        _ => None,
    }
}

const fn focus_policy_label(policy: FocusPolicy) -> &'static str {
    match policy {
        FocusPolicy::Click => "click",
        FocusPolicy::Pointer => "pointer",
    }
}

fn parse_focus_policy(value: &str) -> Option<FocusPolicy> {
    match value {
        "click" => Some(FocusPolicy::Click),
        "pointer" => Some(FocusPolicy::Pointer),
        _ => None,
    }
}

const fn new_window_placement_label(placement: NewWindowPlacement) -> &'static str {
    match placement {
        NewWindowPlacement::Efficient => "efficient",
        NewWindowPlacement::Stacked => "stacked",
    }
}

fn parse_new_window_placement(value: &str) -> Option<NewWindowPlacement> {
    match value {
        "efficient" => Some(NewWindowPlacement::Efficient),
        "stacked" => Some(NewWindowPlacement::Stacked),
        _ => None,
    }
}

fn pointer_delta(start: CorePoint, current: CorePoint) -> (i32, i32) {
    (
        (current.x - start.x).round() as i32,
        (current.y - start.y).round() as i32,
    )
}

fn translated_geometry(geometry: CoreRect, start: CorePoint, current: CorePoint) -> CoreRect {
    let (dx, dy) = pointer_delta(start, current);
    CoreRect::new(
        geometry.x.saturating_add(dx),
        geometry.y.saturating_add(dy),
        geometry.width,
        geometry.height,
    )
}

fn smoothstep(progress: f64) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    progress * progress * (3.0 - 2.0 * progress)
}

fn interpolate_rect(from: CoreRect, to: CoreRect, progress: f64) -> CoreRect {
    fn interpolate(from: i32, to: i32, progress: f64) -> i32 {
        (f64::from(from) + f64::from(to - from) * progress).round() as i32
    }

    CoreRect::new(
        interpolate(from.x, to.x, progress),
        interpolate(from.y, to.y, progress),
        interpolate(from.width, to.width, progress),
        interpolate(from.height, to.height, progress),
    )
}

fn interpolate_logical_rect(
    from: Rectangle<i32, Logical>,
    to: Rectangle<i32, Logical>,
    progress: f64,
) -> Rectangle<i32, Logical> {
    let rect = interpolate_rect(
        CoreRect::new(from.loc.x, from.loc.y, from.size.w, from.size.h),
        CoreRect::new(to.loc.x, to.loc.y, to.size.w, to.size.h),
        progress,
    );
    Rectangle::new((rect.x, rect.y).into(), (rect.width, rect.height).into())
}

fn floating_placement_geometry(work_area: CoreRect, placement: FloatingPlacement) -> CoreRect {
    match placement {
        FloatingPlacement::Normal | FloatingPlacement::Maximized => work_area,
        FloatingPlacement::TopLeftQuarter => CoreRect::new(
            work_area.x,
            work_area.y,
            work_area.width / 2,
            work_area.height / 2,
        ),
        FloatingPlacement::TopRightQuarter => {
            let left_width = work_area.width / 2;
            CoreRect::new(
                work_area.x + left_width,
                work_area.y,
                work_area.width - left_width,
                work_area.height / 2,
            )
        }
        FloatingPlacement::LeftHalf => CoreRect::new(
            work_area.x,
            work_area.y,
            work_area.width / 2,
            work_area.height,
        ),
        FloatingPlacement::RightHalf => {
            let left_width = work_area.width / 2;
            CoreRect::new(
                work_area.x + left_width,
                work_area.y,
                work_area.width - left_width,
                work_area.height,
            )
        }
    }
}

fn floating_snap_placement(
    work_area: CoreRect,
    point: CorePoint,
    top_margin: i32,
    side_margin: i32,
) -> Option<FloatingPlacement> {
    if top_margin <= 0 || side_margin <= 0 || !work_area.contains(point) {
        return None;
    }
    let center_start = work_area.x + work_area.width / 3;
    let center_end = work_area.x + work_area.width * 2 / 3;
    if point.y <= f64::from(work_area.y.saturating_add(top_margin)) {
        if point.x < f64::from(center_start) {
            return Some(FloatingPlacement::TopLeftQuarter);
        }
        if point.x < f64::from(center_end) {
            return Some(FloatingPlacement::Maximized);
        }
        return Some(FloatingPlacement::TopRightQuarter);
    }
    if point.x <= f64::from(work_area.x.saturating_add(side_margin)) {
        return Some(FloatingPlacement::LeftHalf);
    }
    if point.x >= f64::from(work_area.right().saturating_sub(side_margin)) {
        return Some(FloatingPlacement::RightHalf);
    }
    None
}

fn floating_resize_edge(
    geometry: CoreRect,
    point: CorePoint,
    margin: i32,
) -> Option<xdg_toplevel::ResizeEdge> {
    if margin <= 0
        || point.x < f64::from(geometry.x)
        || point.y < f64::from(geometry.y)
        || point.x > f64::from(geometry.x.saturating_add(geometry.width))
        || point.y > f64::from(geometry.y.saturating_add(geometry.height))
    {
        return None;
    }
    let left = point.x <= f64::from(geometry.x.saturating_add(margin));
    let right = point.x
        >= f64::from(
            geometry
                .x
                .saturating_add(geometry.width)
                .saturating_sub(margin),
        );
    let top = point.y <= f64::from(geometry.y.saturating_add(margin));
    let bottom = point.y
        >= f64::from(
            geometry
                .y
                .saturating_add(geometry.height)
                .saturating_sub(margin),
        );
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(xdg_toplevel::ResizeEdge::TopLeft),
        (_, true, true, _) => Some(xdg_toplevel::ResizeEdge::TopRight),
        (true, _, _, true) => Some(xdg_toplevel::ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(xdg_toplevel::ResizeEdge::BottomRight),
        (true, _, _, _) => Some(xdg_toplevel::ResizeEdge::Left),
        (_, true, _, _) => Some(xdg_toplevel::ResizeEdge::Right),
        (_, _, true, _) => Some(xdg_toplevel::ResizeEdge::Top),
        (_, _, _, true) => Some(xdg_toplevel::ResizeEdge::Bottom),
        _ => None,
    }
}

fn resized_geometry(
    geometry: CoreRect,
    start: CorePoint,
    current: CorePoint,
    edges: xdg_toplevel::ResizeEdge,
) -> CoreRect {
    const MIN_WIDTH: i32 = 160;
    const MIN_HEIGHT: i32 = 120;
    let (dx, dy) = pointer_delta(start, current);
    let right = geometry.x.saturating_add(geometry.width);
    let bottom = geometry.y.saturating_add(geometry.height);
    let (move_left, move_right, move_top, move_bottom) = match edges {
        xdg_toplevel::ResizeEdge::Top => (false, false, true, false),
        xdg_toplevel::ResizeEdge::Bottom => (false, false, false, true),
        xdg_toplevel::ResizeEdge::Left => (true, false, false, false),
        xdg_toplevel::ResizeEdge::Right => (false, true, false, false),
        xdg_toplevel::ResizeEdge::TopLeft => (true, false, true, false),
        xdg_toplevel::ResizeEdge::BottomLeft => (true, false, false, true),
        xdg_toplevel::ResizeEdge::TopRight => (false, true, true, false),
        xdg_toplevel::ResizeEdge::BottomRight => (false, true, false, true),
        _ => (false, false, false, false),
    };
    let mut x = if move_left {
        geometry.x.saturating_add(dx).min(right - MIN_WIDTH)
    } else {
        geometry.x
    };
    let mut y = if move_top {
        geometry.y.saturating_add(dy).min(bottom - MIN_HEIGHT)
    } else {
        geometry.y
    };
    let width = if move_left {
        right - x
    } else if move_right {
        geometry.width.saturating_add(dx).max(MIN_WIDTH)
    } else {
        geometry.width
    };
    let height = if move_top {
        bottom - y
    } else if move_bottom {
        geometry.height.saturating_add(dy).max(MIN_HEIGHT)
    } else {
        geometry.height
    };
    if !move_left {
        x = geometry.x;
    }
    if !move_top {
        y = geometry.y;
    }
    CoreRect::new(x, y, width, height)
}

fn surface_tree_origin(geometry: CoreRect, window_geometry: Rectangle<i32, Logical>) -> (i32, i32) {
    (
        geometry.x.saturating_sub(window_geometry.loc.x),
        geometry.y.saturating_sub(window_geometry.loc.y),
    )
}

fn xdg_window_geometry(surface: &WlSurface) -> Rectangle<i32, Logical> {
    let bounding_box = bbox_from_surface_tree(surface, (0, 0));
    with_states(surface, |states| {
        states
            .cached_state
            .get::<SurfaceCachedState>()
            .current()
            .geometry
            .and_then(|geometry| geometry.intersection(bounding_box))
            .unwrap_or(bounding_box)
    })
}

fn parse_workspace(value: &str, count: usize) -> Option<usize> {
    value
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1))
        .filter(|index| *index < count)
}

fn parse_permission_request_id(value: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| "That permission request identifier is invalid.".to_owned())
}

/// The Workspace that all of them name. `None` stands for a program in none.
fn only_workspace(workspaces: &[Option<usize>]) -> Option<usize> {
    let first = (*workspaces.first()?)?;
    workspaces
        .iter()
        .all(|other| *other == Some(first))
        .then_some(first)
}

fn choose_client_workspace(
    existing: Option<usize>,
    client_counts: &[usize],
    active: &[bool],
) -> Option<usize> {
    existing
        .filter(|workspace| {
            *workspace < client_counts.len() && active.get(*workspace).copied().unwrap_or(false)
        })
        .or_else(|| {
            client_counts
                .iter()
                .enumerate()
                .filter(|(workspace, _)| active.get(*workspace).copied().unwrap_or(false))
                .min_by_key(|(_, count)| *count)
                .map(|(workspace, _)| workspace)
        })
}

fn workspace_close_disposition(
    active: &[bool],
    workspace: usize,
    has_applications: bool,
) -> WorkspaceCloseDisposition {
    if active.iter().filter(|active| **active).count() <= 1
        || !active.get(workspace).copied().unwrap_or(false)
    {
        WorkspaceCloseDisposition::Ignore
    } else if has_applications {
        WorkspaceCloseDisposition::Confirm
    } else {
        WorkspaceCloseDisposition::Immediate
    }
}

fn surface_role_target(role: SurfaceRole) -> Option<SceneTarget> {
    match role {
        SurfaceRole::Client(window) => Some(SceneTarget::Client(window)),
        SurfaceRole::Rail => Some(SceneTarget::Rail),
        SurfaceRole::Empty => Some(SceneTarget::EmptyState),
        SurfaceRole::Modal(surface) => Some(SceneTarget::Modal(surface)),
        SurfaceRole::Pending => None,
    }
}

fn surface_role_damage(
    role: SurfaceRole,
    scene_geometry: Option<CoreRect>,
    output_size: Size<i32, Physical>,
) -> CoreRect {
    // A modal changes pixels outside its own surface: its scrim covers the
    // complete workspace. This is especially important on the modal's first
    // buffer commit, which can follow the full-damage classification frame.
    if matches!(role, SurfaceRole::Modal(_)) {
        core_rect(output_size)
    } else {
        scene_geometry.unwrap_or_else(|| core_rect(output_size))
    }
}

const fn should_dismiss_overlay_popups(
    target_role: Option<SurfaceRole>,
    target_is_overlay_popup: bool,
) -> bool {
    !target_is_overlay_popup && !matches!(target_role, Some(SurfaceRole::Rail))
}

fn smithay_rect(rect: CoreRect) -> Rectangle<i32, Logical> {
    Rectangle::new((rect.x, rect.y).into(), (rect.width, rect.height).into())
}

fn workspace_views(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    view_mode: ViewMode,
) -> Vec<WorkspaceView> {
    let output = core_rect(size);
    match view_mode {
        ViewMode::Overview => overview_layout(
            workspaces.first().map_or(size, |workspace| {
                let primary = workspace.primary_output();
                (primary.width, primary.height).into()
            }),
            active,
        )
        .into_iter()
        .map(|(mut viewport, index)| {
            let primary = workspaces[index].primary_output();
            viewport.x += primary.x;
            viewport.y += primary.y;
            WorkspaceView {
                index,
                rect: smithay_rect(viewport),
                alpha: 1.0,
                view: View {
                    frame: FrameId {
                        workspace: workspaces[index].id(),
                        revision: workspaces[index].revision(),
                    },
                    mode: CoreViewMode::Overview,
                    viewport,
                    source: workspaces[index].output(),
                },
            }
        })
        .collect(),
        ViewMode::Workspace(index) => workspaces
            .get(index)
            .map(|workspace| WorkspaceView {
                index,
                rect: Rectangle::from_size(size.to_logical(1)),
                alpha: 1.0,
                view: View {
                    frame: FrameId {
                        workspace: workspace.id(),
                        revision: workspace.revision(),
                    },
                    mode: CoreViewMode::Work,
                    viewport: output,
                    source: workspace.output(),
                },
            })
            .into_iter()
            .collect(),
    }
}

fn overview_layout(size: Size<i32, Physical>, active: &[bool]) -> Vec<(CoreRect, usize)> {
    overview_viewports(
        core_rect(size),
        active.iter().filter(|active| **active).count(),
    )
    .into_iter()
    .zip(
        active
            .iter()
            .enumerate()
            .filter_map(|(index, active)| (*active).then_some(index)),
    )
    .collect()
}

fn overview_card_frame(viewport: CoreRect) -> CoreRect {
    CoreRect::new(
        viewport.x - OVERVIEW_CARD_INSET,
        viewport.y - OVERVIEW_CARD_INSET,
        viewport.width + OVERVIEW_CARD_INSET * 2,
        viewport.height + OVERVIEW_CARD_INSET * 2,
    )
}

fn overview_close_rect(viewport: CoreRect) -> CoreRect {
    let frame = overview_card_frame(viewport);
    CoreRect::new(frame.x + frame.width - 31, frame.y - 1, 32, 32)
}

fn overview_card_hit(
    size: Size<i32, Physical>,
    active: &[bool],
    point: Point<f64, Logical>,
) -> Option<usize> {
    let point = CorePoint::new(point.x, point.y);
    overview_layout(size, active)
        .into_iter()
        .find_map(|(viewport, workspace)| {
            overview_card_frame(viewport)
                .contains(point)
                .then_some(workspace)
        })
}

fn overview_close_hit(
    size: Size<i32, Physical>,
    active: &[bool],
    point: Point<f64, Logical>,
    button: u32,
) -> Option<usize> {
    if button != 0x110 || active.iter().filter(|active| **active).count() <= 1 {
        return None;
    }
    let point = CorePoint::new(point.x, point.y);
    overview_layout(size, active)
        .into_iter()
        .find_map(|(viewport, workspace)| {
            overview_close_rect(viewport)
                .contains(point)
                .then_some(workspace)
        })
}

fn workspace_view_source(view: &WorkspaceView, scale: f64) -> Rectangle<f64, Logical> {
    let source = smithay_rect(view.view.source).to_f64();
    Rectangle::new(
        (source.loc.x * scale, source.loc.y * scale).into(),
        (source.size.w * scale, source.size.h * scale).into(),
    )
}

fn output_damage(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    view_mode: ViewMode,
    rendered: &[(WorkspaceId, CoreRect)],
    full: bool,
    scale: f64,
) -> Vec<Rectangle<i32, Physical>> {
    if full {
        return vec![Rectangle::from_size(
            size.to_logical(1).to_physical_precise_round(scale),
        )];
    }
    workspace_views(workspaces, active, size, view_mode)
        .into_iter()
        .filter(|view| {
            rendered
                .iter()
                .any(|(workspace, _)| *workspace == view.view.frame.workspace)
        })
        .map(|view| view.rect.to_physical_precise_round(scale))
        .collect()
}

fn view_hit(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    view_mode: ViewMode,
    point: Point<f64, Logical>,
) -> Option<(usize, Point<f64, Logical>)> {
    workspace_views(workspaces, active, size, view_mode)
        .into_iter()
        .find_map(|view| {
            view.view
                .output_to_workspace(CorePoint::new(point.x, point.y))
                .map(|workspace| (view.index, Point::from((workspace.x, workspace.y))))
        })
}

fn overview_click_target(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    view_mode: ViewMode,
    point: Point<f64, Logical>,
    button: u32,
) -> Option<ViewMode> {
    if button != 0x110 || view_mode != ViewMode::Overview {
        return None;
    }
    view_hit(workspaces, active, size, view_mode, point)
        .map(|(workspace, _)| ViewMode::Workspace(workspace))
}

fn overview_hover_during_transition(
    view_mode: ViewMode,
    transition_active: bool,
    settled_hover: Option<usize>,
) -> Option<usize> {
    if view_mode == ViewMode::Overview && !transition_active {
        settled_hover
    } else {
        None
    }
}

fn overview_context_target(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    view_mode: ViewMode,
    point: Point<f64, Logical>,
    button: u32,
) -> Option<usize> {
    if button != 0x111 || view_mode != ViewMode::Overview {
        return None;
    }
    view_hit(workspaces, active, size, view_mode, point).map(|(workspace, _)| workspace)
}

fn overview_title_hit(
    workspaces: &[Workspace],
    active: &[bool],
    size: Size<i32, Physical>,
    point: Point<f64, Logical>,
    button: u32,
) -> Option<usize> {
    if button != 0x110 {
        return None;
    }
    let point = CorePoint::new(point.x, point.y);
    overview_layout(size, active)
        .into_iter()
        .find_map(|(viewport, workspace)| {
            let title = overview_summary_title_rect(viewport);
            title
                .contains(point)
                .then_some(workspace)
                .filter(|workspace| *workspace < workspaces.len())
        })
}

fn overview_title_editor_rect(viewport: CoreRect) -> CoreRect {
    let width = 330.min(viewport.width.saturating_sub(40));
    CoreRect::new(
        viewport.x + (viewport.width - width) / 2,
        viewport.y + viewport.height / 2 - 103,
        width,
        38,
    )
}

fn overview_summary_title_rect(viewport: CoreRect) -> CoreRect {
    CoreRect::new(
        viewport.x + viewport.width / 2 - 165,
        viewport.y + viewport.height / 2 - 111,
        330.min(viewport.width.saturating_sub(40)),
        42,
    )
}

const OVERVIEW_MENU_WIDTH: i32 = 208;
const OVERVIEW_MENU_HEIGHT: i32 = 132;
const OVERVIEW_MENU_TITLE_HEIGHT: i32 = 36;
const OVERVIEW_MENU_ITEM_HEIGHT: i32 = 30;

fn overview_menu_rect(size: Size<i32, Physical>, menu: OverviewContextMenu) -> CoreRect {
    let x = (menu.origin.x.round() as i32 + 10).clamp(12, size.w - OVERVIEW_MENU_WIDTH - 12);
    let y = (menu.origin.y.round() as i32 + 10).clamp(12, size.h - OVERVIEW_MENU_HEIGHT - 12);
    CoreRect::new(x, y, OVERVIEW_MENU_WIDTH, OVERVIEW_MENU_HEIGHT)
}

fn overview_menu_action(
    size: Size<i32, Physical>,
    menu: OverviewContextMenu,
    point: Point<f64, Logical>,
    button: u32,
) -> Option<OverviewMenuAction> {
    if button != 0x110 {
        return None;
    }
    let frame = overview_menu_rect(size, menu);
    let point = CorePoint::new(point.x, point.y);
    [
        OverviewMenuAction::Open,
        OverviewMenuAction::Tiled,
        OverviewMenuAction::Floating,
    ]
    .into_iter()
    .enumerate()
    .find_map(|(index, action)| {
        let item = CoreRect::new(
            frame.x + 7,
            frame.y + OVERVIEW_MENU_TITLE_HEIGHT + index as i32 * OVERVIEW_MENU_ITEM_HEIGHT,
            frame.width - 14,
            OVERVIEW_MENU_ITEM_HEIGHT,
        );
        item.contains(point).then_some(action)
    })
}

fn workspace_close_confirmation_frame(size: Size<i32, Physical>) -> CoreRect {
    CoreRect::new((size.w - 480) / 2, (size.h - 220) / 2, 480, 220)
}

fn workspace_close_confirmation_action(
    size: Size<i32, Physical>,
    point: Point<f64, Logical>,
    button: u32,
) -> Option<WorkspaceCloseAction> {
    if button != 0x110 {
        return None;
    }
    let frame = workspace_close_confirmation_frame(size);
    let point = CorePoint::new(point.x, point.y);
    let cancel = CoreRect::new(frame.x + 88, frame.y + 157, 132, 40);
    let confirm = CoreRect::new(frame.x + 232, frame.y + 157, 160, 40);
    if cancel.contains(point) {
        Some(WorkspaceCloseAction::Cancel)
    } else if confirm.contains(point) {
        Some(WorkspaceCloseAction::Confirm)
    } else {
        None
    }
}

fn workspace_launch_error_detail(error: &str) -> String {
    let detail = error
        .strip_prefix("The Workspace supervisor could not be started: ")
        .unwrap_or(error);
    let detail = detail
        .strip_prefix("outpost-workspace-launcher: ")
        .unwrap_or(detail)
        .trim();
    if detail.is_empty() {
        "The Workspace supervisor exited before it reported why.".to_owned()
    } else {
        detail.to_owned()
    }
}

fn workspace_capability_title(capability: WorkspaceCapability) -> &'static str {
    match capability {
        WorkspaceCapability::AccountManagement => "Account management",
        WorkspaceCapability::Camera => "Camera",
        WorkspaceCapability::Fuse => "FUSE mounts",
        WorkspaceCapability::Keybindings => "Keybindings",
        WorkspaceCapability::Microphone => "Microphone",
        WorkspaceCapability::NetworkConfiguration => "Network configuration",
        WorkspaceCapability::PersistentStorage => "Persistent storage",
        WorkspaceCapability::PowerActions => "Power actions",
        WorkspaceCapability::RemoteDesktop => "Remote desktop",
        WorkspaceCapability::RunDialog => "Run dialog",
        WorkspaceCapability::ScreenSharing => "Screen sharing",
        WorkspaceCapability::ServiceControl => "Service control",
        WorkspaceCapability::ShellExtensions => "Shell extensions",
        WorkspaceCapability::SoftwareInstall => "Software installation",
        WorkspaceCapability::SoftwareUpdate => "Software updates",
        WorkspaceCapability::SystemConfiguration => "System configuration",
        WorkspaceCapability::Theming => "Theming",
        WorkspaceCapability::Usb => "USB devices",
    }
}

#[allow(clippy::too_many_arguments)]
fn pointer_axis_frame(
    time: u32,
    source: AxisSource,
    horizontal: Option<f64>,
    vertical: Option<f64>,
    horizontal_v120: Option<f64>,
    vertical_v120: Option<f64>,
    speed: ScrollSpeed,
    horizontal_direction: AxisRelativeDirection,
    vertical_direction: AxisRelativeDirection,
) -> AxisFrame {
    let client_source = if source == AxisSource::Wheel {
        AxisSource::Continuous
    } else {
        source
    };
    let mut frame = AxisFrame::new(time)
        .source(client_source)
        .relative_direction(Axis::Horizontal, horizontal_direction)
        .relative_direction(Axis::Vertical, vertical_direction);

    let horizontal = scaled_axis_value(source, horizontal, horizontal_v120, speed);
    let vertical = scaled_axis_value(source, vertical, vertical_v120, speed);

    if let Some(value) = horizontal {
        if source == AxisSource::Finger && value == 0.0 {
            frame = frame.stop(Axis::Horizontal);
        } else {
            frame = frame.value(Axis::Horizontal, value);
        }
    }
    if let Some(value) = vertical {
        if source == AxisSource::Finger && value == 0.0 {
            frame = frame.stop(Axis::Vertical);
        } else {
            frame = frame.value(Axis::Vertical, value);
        }
    }
    frame
}

fn scaled_axis_value(
    source: AxisSource,
    amount: Option<f64>,
    v120: Option<f64>,
    speed: ScrollSpeed,
) -> Option<f64> {
    match (source, amount, v120) {
        (AxisSource::Wheel, _, Some(value)) if value != 0.0 => {
            Some(value * WHEEL_NOTCH_PIXELS / 120.0 * speed.multiplier())
        }
        (_, Some(value), _) if value != 0.0 => Some(value * speed.multiplier()),
        (_, Some(value), _) => Some(value),
        (_, None, _) => None,
    }
}

struct WaylandClientState {
    process: window_process::Target,
    compositor_state: CompositorClientState,
    disconnected_clients: Arc<Mutex<Vec<ClientId>>>,
}

impl ClientData for WaylandClientState {
    fn initialized(&self, _client_id: ClientId) {}

    fn disconnected(&self, client_id: ClientId, _reason: DisconnectReason) {
        self.disconnected_clients
            .lock()
            .expect("disconnected client queue")
            .push(client_id);
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<WaylandClientState>()
            .expect("Outpost client data")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.popup_manager.commit(surface);
        self.metrics.surface_commits += 1;
        if let Some(toplevel) = self
            .record_for_surface(surface)
            .filter(|record| record.role == SurfaceRole::Pending)
            .map(|record| record.toplevel.clone())
        {
            self.classify_toplevel(&toplevel);
        }
        let fixed_resize = self.record_for_surface(surface).and_then(|record| {
            let SurfaceRole::Client(window) = record.role else {
                return None;
            };
            let workspace = record.workspace;
            if self.workspace_models[workspace].is_fullscreen(window) {
                return None;
            }
            let geometry = self.workspace_models[workspace].window_geometry(window)?;
            let size = exact_toplevel_size(record.toplevel.wl_surface())?;
            let normal = self.workspace_models[workspace].floating_placement(window)
                == Some(FloatingPlacement::Normal);
            (normal && (geometry.width, geometry.height) != size)
                .then_some((workspace, window, geometry, size))
        });
        if let Some((workspace, window, geometry, size)) = fixed_resize {
            let work_area = self.workspace_models[workspace].window_work(window);
            let resized = centered_fixed_geometry(geometry, size, work_area);
            if self.workspace_models[workspace]
                .set_floating_geometry(window, resized)
                .is_ok()
            {
                self.configure_workspace(workspace);
                self.damage_workspace(workspace, true);
            }
        }
        // A client can send its size limits after the dialog got its first size.
        let dialog_resize = self.record_for_surface(surface).and_then(|record| {
            let SurfaceRole::Modal(id) = record.role else {
                return None;
            };
            let toplevel = record.toplevel.clone();
            let (workspace, geometry) =
                self.parented_dialog_geometry(surface, &toplevel.parent()?)?;
            // The lock surface can stand in the place of this dialog.
            let (shown, current) = self.workspace_models[workspace].modal()?;
            (shown == id && current != geometry).then_some((toplevel, workspace, id, geometry))
        });
        if let Some((toplevel, workspace, id, geometry)) = dialog_resize {
            self.workspace_models[workspace].set_modal(Some((id, geometry)));
            toplevel.with_pending_state(|state| {
                state.size = Some((geometry.width, geometry.height).into());
            });
            toplevel.send_configure();
            self.damage_workspace(workspace, true);
        }
        self.mark_surface_dirty(surface);
    }
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let client = self
            .display_handle
            .get_client(surface.wl_surface().id())
            .expect("toplevel has a Wayland client")
            .id();
        self.surfaces.push(SurfaceRecord {
            surface: surface.wl_surface().clone(),
            toplevel: surface,
            client,
            workspace: 0,
            role: SurfaceRole::Pending,
            fullscreen_requested: false,
            fullscreen_output: None,
        });
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.classify_toplevel(&surface);
        self.publish_all_window_state();
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.classify_toplevel(&surface);
        self.publish_all_window_state();
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        if let Err(error) = self
            .popup_manager
            .track_popup(PopupKind::Xdg(surface.clone()))
        {
            tracing::warn!(?error, "could not track XDG popup");
        }
        self.register_popup(&surface, positioner);
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, serial: Serial) {
        self.begin_move(&surface, serial);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        self.begin_resize(&surface, serial, edges);
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        self.set_requested_fullscreen(&surface, true, output);
    }
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.set_requested_fullscreen(&surface, false, None);
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.set_requested_floating_placement(&surface, FloatingPlacement::Maximized);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.set_requested_floating_placement(&surface, FloatingPlacement::Normal);
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        self.minimize_window(&surface);
    }

    fn grab(&mut self, surface: PopupSurface, seat: wl_seat::WlSeat, serial: Serial) {
        let Some(seat) = Seat::from_resource(&seat) else {
            tracing::warn!("could not resolve XDG popup seat");
            return;
        };
        let popup = PopupKind::Xdg(surface);
        let root = match find_popup_root_surface(&popup) {
            Ok(root) => root,
            Err(error) => {
                tracing::warn!(?error, "could not resolve XDG popup grab root");
                return;
            }
        };
        let grab = self.popup_manager.grab_popup(root, popup, &seat, serial);
        match grab {
            Ok(mut grab) => {
                if let Some(keyboard) = seat.get_keyboard() {
                    if keyboard.is_grabbed()
                        && !(keyboard.has_grab(serial)
                            || keyboard.has_grab(grab.previous_serial().unwrap_or(serial)))
                    {
                        grab.ungrab(PopupUngrabStrategy::All);
                        return;
                    }
                    keyboard.set_focus(self, grab.current_grab(), serial);
                    keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
                }
                if let Some(pointer) = seat.get_pointer() {
                    if pointer.is_grabbed()
                        && !(pointer.has_grab(serial)
                            || pointer
                                .has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial())))
                    {
                        grab.ungrab(PopupUngrabStrategy::All);
                        return;
                    }
                    pointer.set_grab(
                        self,
                        PopupPointerGrab::new(&grab),
                        serial,
                        smithay::input::pointer::Focus::Keep,
                    );
                }
            }
            Err(error) => tracing::warn!(?error, "denied invalid XDG popup grab"),
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        self.reposition_popup(&surface, positioner, token);
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        if self.native_shell.owns(surface.wl_surface()) {
            self.native_shell
                .popups
                .retain(|(popup, _)| popup.wl_surface() != surface.wl_surface());
            self.output_dirty = true;
            self.full_output_damage = true;
            return;
        }
        let had_keyboard = self.closes_with_keyboard(surface.wl_surface());
        self.remove_popup_surface(surface.wl_surface());
        if had_keyboard {
            self.focus_window_in_use();
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if self.native_shell.owns(surface.wl_surface()) {
            self.native_shell
                .windows
                .retain(|(window, _)| window.wl_surface() != surface.wl_surface());
            let focus = self
                .native_shell
                .windows
                .last()
                .map(|(window, _)| window.wl_surface().clone());
            if self.native_shell_visible()
                && let Some(keyboard) = self.seat.get_keyboard()
            {
                keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
            }
            self.output_dirty = true;
            self.full_output_damage = true;
        }
        self.remove_toplevel_surface(surface.wl_surface());
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|surface| self.display_handle.get_client(surface.id()).ok());
        let workspace = client
            .as_ref()
            .and_then(|client| self.client_workspaces.get(&client.id()).copied());
        if workspace.is_some() {
            self.switch_clipboard_context(workspace);
        }
        set_data_device_focus(&self.display_handle, seat, client.clone());
        set_primary_focus(&self.display_handle, seat, client);
        // Use the callback surface: querying the keyboard here would re-lock it.
        let focused_window = focused.and_then(|surface| self.client_window_for_surface(surface));
        for record in &self.surfaces {
            let SurfaceRole::Client(window) = record.role else {
                continue;
            };
            if record.toplevel.with_pending_state(|state| {
                update_client_activation(
                    &mut state.states,
                    (record.workspace, window),
                    focused_window,
                )
            }) {
                record.toplevel.send_pending_configure();
            }
        }
        self.publish_window_focus(focused_window);
        for workspace in 0..self.workspace_models.len() {
            if self.workspace_active[workspace] {
                self.damage_workspace(workspace, false);
            }
        }
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        if self.cursor_image != image {
            self.damage_cursor_at(self.pointer_location);
            self.cursor_image = image;
            self.damage_cursor_at(self.pointer_location);
        }
    }
}

impl OutputHandler for State {}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        with_states(&surface, |states| {
            fractional_scale::with_fractional_scale(states, |fractional_scale| {
                fractional_scale.set_preferred_scale(self.output.scale);
            });
        });
    }
}

impl SelectionHandler for State {
    type SelectionUserData = ClipboardSelectionData;

    fn new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
        _seat: Seat<Self>,
    ) {
        if !selection_belongs_in_clipboard_history(ty) {
            return;
        }
        let (Some(context), Some(workspace)) = (self.clipboard_context, self.clipboard_workspace)
        else {
            return;
        };
        let mime_types = source.map(|source| source.mime_types());
        if clipboard_copy_notice(ty, mime_types.as_deref())
            && let Err(error) = self.add_notification(
                "Copied to clipboard",
                "Terminal paste: Ctrl+Shift+V",
                Instant::now(),
            )
        {
            tracing::warn!(%error, "could not show clipboard notification");
        }
        // The new copy is the current one, also when history does not keep it.
        self.clipboard_active_entries.remove(&context);
        self.pending_clipboard_capture = mime_types
            .filter(|mime_types| !selection_is_a_password(mime_types))
            .map(|mime_types| PendingClipboardCapture {
                context,
                workspace,
                mime_types,
            });
    }

    fn send_selection(
        &mut self,
        ty: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _seat: Seat<Self>,
        user_data: &Self::SelectionUserData,
    ) {
        if ty != SelectionTarget::Clipboard {
            return;
        }
        let Some(data) = user_data
            .representations
            .iter()
            .find(|representation| representation.mime_type == mime_type)
            .map(|representation| representation.data.clone())
        else {
            return;
        };
        thread::spawn(move || {
            let mut file = std::fs::File::from(fd);
            let _ = file.write_all(&data);
        });
    }
}

// Notify only for explicit copies, never selection highlights or ownership clears.
// The notice is generic even when a password manager excludes its copy from history.
fn clipboard_copy_notice(target: SelectionTarget, mime_types: Option<&[String]>) -> bool {
    selection_belongs_in_clipboard_history(target)
        && mime_types.is_some_and(|types| !types.is_empty())
}

const fn selection_belongs_in_clipboard_history(target: SelectionTarget) -> bool {
    matches!(target, SelectionTarget::Clipboard)
}

/// Password managers offer this extra type so that no history keeps the copy.
fn selection_is_a_password(mime_types: &[String]) -> bool {
    mime_types
        .iter()
        .any(|mime_type| mime_type == "x-kde-passwordManagerHint")
}

impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl PrimarySelectionHandler for State {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl ClientDndGrabHandler for State {
    fn started(
        &mut self,
        _source: Option<WlDataSource>,
        icon: Option<WlSurface>,
        _seat: Seat<Self>,
    ) {
        self.damage_dnd_icon_at(self.pointer_location);
        self.dnd_icon = icon;
        self.damage_dnd_icon_at(self.pointer_location);
    }

    fn dropped(&mut self, _target: Option<WlSurface>, _validated: bool, _seat: Seat<Self>) {
        self.damage_dnd_icon_at(self.pointer_location);
        self.dnd_icon = None;
        self.damage_dnd_icon_at(self.pointer_location);
    }
}

impl ServerDndGrabHandler for State {
    fn send(&mut self, _mime_type: String, _fd: OwnedFd, _seat: Seat<Self>) {}
}

delegate_compositor!(State);
delegate_data_device!(State);
delegate_fractional_scale!(State);
delegate_output!(State);
delegate_primary_selection!(State);
delegate_seat!(State);
delegate_shm!(State);
delegate_viewporter!(State);
delegate_xdg_shell!(State);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if env::args().nth(1).as_deref() == Some("--settings-thumbnails") {
        let directory = PathBuf::from(env::args_os().nth(2).ok_or("missing thumbnail directory")?);
        fs::create_dir_all(&directory)?;
        for kind in ScreensaverKind::ALL {
            let path = directory.join(format!("{}.png", kind.label()));
            if path.is_file() {
                continue;
            }
            // Asset-generation command only; Settings loads packaged stills.
            // Use a representative scene time, not reduced-motion opening stars.
            for _ in 0..1000 {
                screensaver_worker::poll();
                if let Some(pixels) = screensaver_pixels(
                    (640, 360).into(),
                    kind,
                    Duration::from_secs(if kind == ScreensaverKind::OrbitGarden {
                        30
                    } else {
                        12
                    }),
                    false,
                ) {
                    let surface = cairo::ImageSurface::create_for_data(
                        (*pixels).clone(),
                        cairo::Format::ARgb32,
                        640,
                        360,
                        2560,
                    )?;
                    let temporary = path.with_extension("tmp");
                    surface.write_to_png(&mut File::create(&temporary)?)?;
                    fs::rename(temporary, &path)?;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if !path.is_file() {
                return Err(format!("Could not generate {} preview", kind.label()).into());
            }
        }
        return Ok(());
    }
    if env::args().nth(1).as_deref() == Some("--screensaver-renderer") {
        let mut renderer = ScreensaverTileRenderer::default();
        return screensaver_worker::run(|request| renderer.render(request)).map_err(Into::into);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "outpost_compositor=info,smithay=warn".into()),
        )
        .init();
    let _runtime_owner = runtime_owner::acquire(&outpost_tokens::runtime_dir())?;
    let _ = std::fs::remove_file(outpost_tokens::runtime_path("outpost-overview-ready"));
    let _ = std::fs::remove_file(outpost_tokens::runtime_path(METRICS_FILE));
    let shell_socket_path = outpost_tokens::runtime_path(SHELL_SOCKET_FILE);
    let _ = std::fs::remove_file(&shell_socket_path);
    for path in LEGACY_DEMO_PATHS {
        let _ = std::fs::remove_file(path);
    }
    let preferences_path = preferences_path();
    let mut preferences = Preferences::load(&preferences_path)?;
    let (machine_policy, machine_policy_present) =
        load_optional_machine_policy(Path::new(MACHINE_POLICY_PATH), 0)?;
    let selinux_state = discover_selinux()?;
    selinux_state
        .satisfies(&machine_policy)
        .map_err(io::Error::other)?;

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    let display: Display<State> = Display::new()?;
    let display_handle = display.handle();

    let greeter_mode = env::var_os("OUTPOST_GREETER_MODE").is_some();
    let mut display_settings = display_settings::DisplaySettings::load(greeter_mode, &preferences);
    let headless_size = headless::requested_size()?;
    let (output, output_notifier, session, session_notifier) = if let Some(size) = headless_size {
        (
            headless::memory_output(size, &preferences.overview_background)?,
            None,
            None,
            None,
        )
    } else {
        let (mut session, session_notifier) = LibSeatSession::new()?;

        let (output, output_notifier) = match create_direct_output(
            &mut session,
            &preferences.overview_background,
            display_settings.selected(),
            display_settings.legacy_scale(),
        ) {
            Err(error) if display_settings.selected().is_some() => {
                tracing::warn!(%error, "retrying with the system display layout");
                display_settings = Default::default();
                create_direct_output(&mut session, &preferences.overview_background, None, None)?
            }
            result => result?,
        };
        if let Ok(udev) = smithay::backend::udev::UdevBackend::new(session.seat()) {
            event_loop.handle().insert_source(udev, |_, _, state| {
                state.force_probe = true;
                state.next_probe = Instant::now();
            })?;
        }
        (
            output,
            Some(output_notifier),
            Some(session),
            Some(session_notifier),
        )
    };
    let mut output = output;
    output.set_zoom(100)?;
    if !greeter_mode {
        display_settings.save_current(&output)?;
    }
    // Old global zoom is read only for the one-time per-monitor migration.
    preferences.zoom_percent = 100;
    preferences.zoom_output = None;
    preferences.save(&preferences_path)?;
    if let Some(output_notifier) = output_notifier {
        event_loop
            .handle()
            .insert_source(output_notifier, |event, _, state| match event {
                DrmEvent::VBlank(crtc) => {
                    let out = &mut state.output;
                    if let Some(gpu) = out.gpu.as_mut().filter(|g| g.scene.is_some()) {
                        if let Some(i) = out.heads.iter().position(|h| h.crtc == crtc) {
                            if let Err(error) = gpu.complete(
                                out.device.as_ref().expect("DRM event has device"),
                                out.front,
                                i,
                                &out.heads[i],
                            ) {
                                tracing::warn!(%error,"late display submission failed");
                                out.flip_pending = true;
                                out.flip_deadline = Some(Instant::now());
                            } else {
                                out.flip_pending = gpu.blocked();
                                out.flip_deadline = gpu.deadline();
                            }
                        }
                        return;
                    }
                    if let Some(index) = state.output.waiting.iter().position(|c| *c == crtc) {
                        state.output.waiting.swap_remove(index);
                        if state.output.waiting.is_empty() {
                            state.output.flip_pending = false;
                            state.output.flip_deadline = None;
                        }
                    }
                }
                DrmEvent::Error(error) => tracing::warn!(?error, "DRM event error"),
            })?;
    }
    let compositor_state = CompositorState::new::<State>(&display_handle);
    let xdg_shell_state = XdgShellState::new::<State>(&display_handle);
    let shm_state = ShmState::new::<State>(&display_handle, vec![]);
    let fractional_scale_manager_state = FractionalScaleManagerState::new::<State>(&display_handle);
    let viewporter_state = ViewporterState::new::<State>(&display_handle);
    let output_manager_state = OutputManagerState::new_with_xdg_output::<State>(&display_handle);
    let data_device_state = DataDeviceState::new::<State>(&display_handle);
    let primary_selection_state = PrimarySelectionState::new::<State>(&display_handle);
    let mut monitors = Vec::new();
    displays::publish(&mut monitors, &output, &display_handle);
    let mut seat_state = SeatState::new();
    let mut seat = seat_state.new_wl_seat(&display_handle, "outpost");
    seat.add_keyboard(Default::default(), 200, 25)?;
    seat.add_pointer();
    seat.add_touch();

    if let (Some(session), Some(session_notifier)) = (&session, session_notifier) {
        let mut libinput_context = Libinput::new_with_udev::<
            LibinputSessionInterface<LibSeatSession>,
        >(session.clone().into());
        libinput_context
            .udev_assign_seat(&session.seat())
            .map_err(|()| io::Error::other("libinput could not assign the Outpost seat"))?;
        let mut session_input = libinput_context.clone();
        event_loop.handle().insert_source(
            session_notifier,
            move |event, _, state| match event {
                SessionEvent::PauseSession => {
                    state.cancel_touch();
                    state.touch.entries.clear();
                    state.native_shell.pointer_buttons.clear();
                    state.idle_runtime.held.clear();
                    state.held_hardware_keys = hardware_keys::HeldKeys::default();
                    state.shortcut_recording_until = None;
                    session_input.suspend();
                    if let Some(cursor) = state.output.cursor.as_mut() {
                        let _ = cursor.hide();
                        cursor.invalidate();
                    }
                    if let Some(device) = &mut state.output.device {
                        device.pause();
                    }
                    if let Some(gpu) = &mut state.output.gpu {
                        gpu.reset_pending();
                    }
                    state.output.waiting.clear();
                    state.output.flip_pending = false;
                    state.output.flip_deadline = None;
                    tracing::info!("seat paused; display and input suspended");
                }
                SessionEvent::ActivateSession => {
                    state.idle_runtime.activity(Instant::now());
                    state.idle_runtime.held.clear();
                    if let Err(error) = state
                        .output
                        .device
                        .as_mut()
                        .expect("seat event has DRM device")
                        .activate(false)
                    {
                        tracing::warn!(?error, "could not activate DRM device");
                    }
                    if state.idle_runtime.display_asleep
                        && let Err(error) = state.set_display_sleep(false)
                    {
                        tracing::warn!(%error, "display wake after resume failed");
                    }
                    if let Err(error) = session_input.resume() {
                        tracing::warn!(?error, "could not resume input");
                    }
                    if let Some(cursor) = state.output.cursor.as_mut() {
                        cursor.invalidate();
                    }
                    state.rejected_layout = None;
                    state.force_probe = true;
                    state.next_probe = Instant::now();
                    state.output.flip_pending = true;
                    state.output.flip_deadline = Some(Instant::now());
                    state.recover_stalled_output();
                    tracing::info!("seat activated; display restoration requested");
                }
            },
        )?;
        let libinput_backend = LibinputInputBackend::new(libinput_context);
        event_loop
            .handle()
            .insert_source(libinput_backend, |event, _, state| {
                state.process_input(event)
            })?;
    }
    #[cfg(feature = "test-headless")]
    if headless_size.is_some() {
        headless::install_input(&event_loop)?;
    }

    let disconnected_clients = Arc::new(Mutex::new(Vec::new()));
    let socket = ListeningSocketSource::new_auto()?;
    let socket_name = socket.socket_name().to_os_string();
    event_loop.handle().insert_source(socket, {
        let disconnected_clients = disconnected_clients.clone();
        move |stream, _, state| {
            let Some(pid) = peer_process_id(&stream).ok() else {
                tracing::warn!("rejected Wayland client without peer credentials");
                return;
            };
            let Some(workspace) = state.workspace_for_process(pid) else {
                tracing::warn!("rejected unattributed named-socket Wayland client");
                return;
            };
            let process = window_process::Target::peer(&stream, pid);
            match state.display_handle.insert_client(
                stream,
                Arc::new(WaylandClientState {
                    process,
                    compositor_state: CompositorClientState::default(),
                    disconnected_clients: disconnected_clients.clone(),
                }),
            ) {
                Ok(client) => {
                    if state
                        .session_lock
                        .as_ref()
                        .is_some_and(|lock| lock.child.id() == pid)
                    {
                        state.lock_client = Some(client.id());
                        state.output_dirty = true;
                        state.full_output_damage = true;
                    }
                    if state.workspace_supervisors[workspace]
                        .as_mut()
                        .is_some_and(|supervisor| supervisor.host_portal() == Some(pid))
                    {
                        state.host_portal_client = Some(client.id());
                    }
                    state.client_workspaces.insert(client.id(), workspace);
                    tracing::info!(
                        workspace = workspace + 1,
                        "attributed named-socket Wayland client by process ancestry"
                    );
                }
                Err(error) => tracing::warn!(?error, "could not insert Wayland client"),
            }
        }
    })?;

    event_loop.handle().insert_source(
        Generic::new(display, Interest::READ, Mode::Level),
        |_, display, state| {
            // SAFETY: the display remains registered in this event source for
            // the full event-loop lifetime.
            unsafe {
                display.get_mut().dispatch_clients(state)?;
            }
            Ok(PostAction::Continue)
        },
    )?;

    let shell_listener = UnixListener::bind(&shell_socket_path)?;
    shell_listener.set_nonblocking(true)?;
    event_loop.handle().insert_source(
        Generic::new(shell_listener, Interest::READ, Mode::Level),
        |_, listener, state| {
            // SAFETY: the listener remains registered in this event source for
            // the full event-loop lifetime.
            let listener = unsafe { listener.get_mut() };
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let peer = peer_process_id(&stream).ok();
                        let system_settings = peer.is_some_and(|pid| {
                            state.native_shell.child.as_mut().is_some_and(|child| {
                                child.id() == pid && matches!(child.try_wait(), Ok(None))
                            })
                        });
                        let requesting_workspace =
                            peer.and_then(|pid| state.workspace_for_process(pid));
                        if requesting_workspace.is_none() && !system_settings {
                            tracing::warn!("rejected unattributed Outpost control-socket client");
                            continue;
                        }
                        let requesting_workspace = if system_settings {
                            None
                        } else {
                            requesting_workspace
                        };
                        let mut command = String::new();
                        (&mut stream).take(16 * 1024).read_to_string(&mut command)?;
                        if let Some(result) =
                            state.forward_file_query(&command, requesting_workspace, &stream)
                        {
                            if let Err(message) = result
                                && let Err(error) = stream.write_all(
                                    format!("error\tinvalid\t{}\n", encode_hex_text(&message))
                                        .as_bytes(),
                                )
                            {
                                tracing::debug!(
                                    ?error,
                                    "shell file-query client closed before rejection"
                                );
                            }
                        } else {
                            let response = match state
                                .apply_shell_command_for_workspace(&command, requesting_workspace)
                            {
                                Ok(()) => "ok\n".to_owned(),
                                Err(response) if response.starts_with("__response__") => {
                                    response.trim_start_matches("__response__").to_owned()
                                }
                                Err(message) => format!("error {message}\n"),
                            };
                            if let Err(error) = stream.write_all(response.as_bytes()) {
                                tracing::debug!(
                                    ?error,
                                    "shell client closed before acknowledgement"
                                );
                            }
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => return Err(error),
                }
            }
            Ok(PostAction::Continue)
        },
    )?;

    let output_geometry = core_rect(output.size);
    let workspace_count = if greeter_mode {
        1
    } else {
        preferences.layouts.len().max(1)
    };
    let mut workspace_models = (0..workspace_count)
        .map(|index| {
            Workspace::new(
                WorkspaceId((index + 1) as u32),
                preferences.workspace_names[index].clone(),
                output_geometry,
                if greeter_mode {
                    0
                } else {
                    outpost_tokens::RAIL_WIDTH
                },
            )
        })
        .collect::<Vec<_>>();
    for (index, workspace) in workspace_models.iter_mut().enumerate() {
        workspace.set_monitors(output.geometry());
        if !greeter_mode {
            workspace.set_rail(
                preferences.workspace_rails[index].0,
                preferences.workspace_rails[index].1,
            );
        }
        workspace.set_layout_mode(preferences.layouts[index]);
        workspace.set_focus_policy(preferences.focus[index]);
        workspace.set_new_window_placement(preferences.placements[index]);
    }
    let mut scheduler = FrameScheduler::default();
    scheduler.set_visible(
        workspace_models
            .iter()
            .zip(preferences.active_workspaces.iter())
            .filter_map(|(workspace, active)| active.then_some(workspace.id())),
    );
    for (workspace, active) in workspace_models
        .iter()
        .zip(preferences.active_workspaces.iter())
    {
        if *active {
            scheduler.damage(workspace.id(), output_geometry, false);
        }
    }
    let primary = output.primary_rect();
    let physical_output_size = output.physical_size;
    let workspace_active = if greeter_mode {
        vec![true]
    } else {
        preferences.active_workspaces.clone()
    };
    let clipboard_cache = ClipboardCache::open(clipboard_cache_path())?;
    let clipboard_results = Arc::new(Mutex::new(Vec::new()));
    let legacy_lock_idle_seconds = env::var("OUTPOST_LOCK_IDLE_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|seconds| (30..=86_400).contains(seconds));
    let workspace_buffers = (0..workspace_count)
        .map(|index| {
            create_workspace_buffers(
                physical_output_size,
                index,
                preferences
                    .workspace_backgrounds
                    .get(index)
                    .map(String::as_str)
                    .unwrap_or("default"),
                greeter_mode,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut state = State {
        idle_runtime: idle::Runtime::new()?,
        hardware_keys: hardware_keys::Worker::new()?,
        held_hardware_keys: hardware_keys::HeldKeys::default(),
        hardware_notice_id: None,
        shortcut_recording_until: None,
        power_key_inhibitor: (!greeter_mode)
            .then(|| {
                hold_power_key_inhibitor()
                    .map_err(|error| {
                        tracing::warn!(?error, "could not hold the power key inhibitor")
                    })
                    .ok()
            })
            .flatten(),
        // The attempt above counts as a start, failed or not, so the first
        // retry waits out the backoff.
        power_key_inhibitor_retry_at: (!greeter_mode)
            .then(|| Instant::now() + Duration::from_secs(30)),
        power_key_inhibitor_next_check: Instant::now(),
        native_shell: NativeShell::default(),
        greeter_mode,
        session_lock: None,
        screensaver: screensaver::Controller::new(Instant::now()),
        active_screensaver: ScreensaverKind::default(),
        screensaver_preview: None,
        legacy_lock_idle_seconds,
        lock_client: None,
        host_portal_client: None,
        portal_dialogs: portal_dialogs::PortalDialogs::default(),
        display_handle,
        wayland_display: socket_name.clone(),
        compositor_state,
        xdg_shell_state,
        shm_state,
        _fractional_scale_manager_state: fractional_scale_manager_state,
        _viewporter_state: viewporter_state,
        _output_manager_state: output_manager_state,
        data_device_state,
        primary_selection_state,
        clipboard_cache,
        clipboard_context: None,
        clipboard_workspace: None,
        clipboard_active_entries: HashMap::new(),
        pending_clipboard_capture: None,
        clipboard_captures: HashMap::new(),
        clipboard_results,
        next_clipboard_capture_id: 1,
        seat_state,
        seat,
        pointer_location: (
            f64::from(primary.x) + f64::from(primary.width) / 2.0,
            f64::from(primary.y) + f64::from(primary.height) / 2.0,
        )
            .into(),
        touch: touch::Contacts::default(),
        gestures: gestures::Gestures::default(),
        cursor_image: CursorImageStatus::default_named(),
        dnd_icon: None,
        cursor_buffer: default_cursor_buffer(),
        cursor_shape: CursorShape::Arrow,
        cursor_damage: Vec::new(),
        renderer: PixmanRenderer::new()?,
        output_dirty: true,
        full_output_damage: true,
        scheduler,
        overview_announced: false,
        view_mode: if greeter_mode {
            ViewMode::Workspace(0)
        } else {
            DEFAULT_VIEW_MODE
        },
        view_transition: None,
        metrics: Metrics {
            workspace_commits: vec![0; workspace_count],
            workspace_frames: vec![0; workspace_count],
            ..Metrics::default()
        },
        last_metrics_write: Instant::now() - Duration::from_secs(1),
        next_content_frame_at: Instant::now(),
        pending_input_at: None,
        start_time: Instant::now(),
        session_fade_started: None,
        session_fade_pending: !greeter_mode,
        session_handoff_announced: false,
        _session: session,
        output,
        monitors,
        force_probe: false,
        display_settings,
        draining_flips: false,
        rejected_layout: None,
        routes_uncertain: false,
        next_probe: Instant::now(),
        disconnected: false,
        workspace_models,
        workspace_active,
        workspace_supervisors: (0..workspace_count).map(|_| None).collect(),
        workspace_runtime_policies: (0..workspace_count).map(|_| None).collect(),
        workspace_shells: (0..workspace_count).map(|_| None).collect(),
        session_commands: Vec::new(),
        next_shell_check: Instant::now(),
        shell_retry_after: HashMap::new(),
        preferences,
        preferences_path,
        machine_policy,
        machine_policy_present,
        last_machine_policy_check: Instant::now(),
        selinux_state,
        workspace_buffers,
        surfaces: Vec::new(),
        popups: Vec::new(),
        client_workspaces: HashMap::new(),
        popup_manager: PopupManager::default(),
        next_window_id: 1,
        next_surface_id: 1,
        pressed_serial: None,
        overview_click_intercepted: false,
        overview_hovered: None,
        overview_hover_animation: None,
        workspace_resource_samples: vec![None; workspace_count],
        resource_sampler: ResourceSampler::default(),
        overview_context_menu: None,
        workspace_close_confirmation: None,
        workspace_creation: None,
        workspace_title_edit: None,
        interactive_action: None,
        snap_preview: None,
        compositor_resize_intercepted: false,
        notification_toasts: Vec::new(),
        next_notification_id: 1,
        notification_buttons: HashSet::new(),
        permission_broker: PermissionBroker::default(),
        disconnected_clients,
        input_devices: Vec::new(),
        wheel_animation: None,
        zoom_notice_until: None,
    };

    tracing::info!(socket = ?socket_name, "Outpost owns the direct Wayland session");
    announce(&format!(
        "Outpost direct Wayland socket active: {}",
        socket_name.to_string_lossy()
    ))?;
    install_gtk_theme()?;
    if should_publish_portal_environment(greeter_mode) {
        publish_activation_environment(&socket_name)?;
    }
    publish_desktop_settings(
        state.preferences.appearance,
        state.preferences.application_scale_percent,
        state.preferences.theme,
        state.preferences.accent,
    )?;
    publish_accessibility_settings(
        state.preferences.reduced_motion,
        state.preferences.high_contrast,
    )?;
    state.publish_all_window_state();
    if greeter_mode {
        let greeter = spawn_greeter(&socket_name)?;
        tracing::info!(pid = greeter.id(), "launched native Horizon greeter");
        state.workspace_shells[0] = Some(greeter);
    }
    for workspace in 0..workspace_count {
        if greeter_mode {
            break;
        }
        if state.workspace_active[workspace] {
            let pid = state.start_workspace_supervisor(workspace)?;
            tracing::info!(
                pid,
                workspace = workspace + 1,
                "launched Workspace supervisor"
            );
        }
    }
    for workspace in 1..=workspace_count {
        if greeter_mode {
            break;
        }
        let shell = spawn_workspace_shell(
            workspace,
            &socket_name,
            &state.preferences,
            state.effective_screensaver_settings(),
            &state.machine_policy,
            state.legacy_lock_idle_seconds,
        )?;
        tracing::info!(
            pid = shell.id(),
            workspace,
            "launched native GTK shell rail"
        );
        state.workspace_shells[workspace - 1] = Some(shell);
    }
    if !greeter_mode {
        for &(workspace, application) in DEFAULT_STARTUP_APPLICATIONS {
            state.launch_application(workspace, application)?;
        }
    }
    loop {
        state.check_connectors();
        if !state.disconnected {
            state.recover_stalled_output();
        }
        event_loop.dispatch(Some(state.render_timeout()), &mut state)?;
        state.advance_idle(Instant::now());
        state.advance_screensaver(Instant::now());
        state.advance_session_lock();
        state.advance_native_shell();
        state.recover_workspace_shells(Instant::now());
        state.keep_power_key_inhibitor(Instant::now());
        state.reload_machine_policy_if_needed(Instant::now());
        state.advance_hardware_keys();
        state.advance_portal_dialogs();
        state.advance_wheel_animation();
        state.begin_pending_clipboard_capture();
        state.finish_clipboard_captures();
        state.reap_exited_workspace_supervisors();
        collect_session_commands(&mut state.session_commands);
        state.check_connectors();
        state.sync_membership();
        state.render_if_dirty()?;
        state.display_handle.flush_clients()?;
    }
}

// Permission/busy errors describe temporary DRM ownership during suspend or VT
// changes. Other failures retain the existing GPU fallback/error handling.
fn transient_output_access_error(mut error: &(dyn std::error::Error + 'static)) -> bool {
    loop {
        if let Some(error) = error.downcast_ref::<io::Error>()
            && matches!(
                error.raw_os_error(),
                Some(libc::EACCES | libc::EPERM | libc::EBUSY | libc::EAGAIN | libc::EINTR)
            )
        {
            return true;
        }
        match error.source() {
            Some(source) => error = source,
            None => return false,
        }
    }
}

// One disconnected connector must not prevent restoration of the others.
// Trust the cached route map again only after every retained head succeeded.
fn restore_scanouts<T, E>(
    heads: &[T],
    uncertain: &mut bool,
    mut present: impl FnMut(usize, &T) -> Result<(), E>,
) -> Result<(), E> {
    let mut result = Ok(());
    for (i, head) in heads.iter().enumerate() {
        result = result.and(present(i, head));
    }
    *uncertain = result.is_err();
    result
}

// Re-establish scanout before releasing either buffer for rendering. A failed
// modeset retains the pending state and gets a bounded retry, never a busy loop.
fn recover_pending_flip<E>(
    active: bool,
    pending: &mut bool,
    deadline: &mut Option<Instant>,
    now: Instant,
    restore: impl FnOnce() -> Result<(), E>,
) -> Option<Result<(), E>> {
    if !active || !*pending || deadline.is_none_or(|at| now < at) {
        return None;
    }
    *deadline = Some(now + Duration::from_secs(1));
    let result = restore();
    if result.is_ok() {
        *pending = false;
        *deadline = None;
    }
    Some(result)
}

/// How long the event loop may wait. Input and clients end it earlier. A frame or a
/// deadline that is due behind a sleeping display stays due, so it must not count there.
fn loop_wait(display_asleep: bool, next: impl FnOnce() -> Duration) -> Duration {
    let longest = Duration::from_millis(200);
    if display_asleep {
        longest
    } else {
        next().min(longest)
    }
}

// Blocked outputs cannot consume frame/animation deadlines until DRM can render.
fn blocked_output_wait(
    active: bool,
    pending: bool,
    deadline: Option<Instant>,
    now: Instant,
) -> Option<Duration> {
    if !active {
        return Some(Duration::from_secs(1));
    }
    pending.then(|| {
        deadline
            .map(|d| d.saturating_duration_since(now))
            .unwrap_or(Duration::from_secs(1))
            .max(Duration::from_millis(1))
    })
}

#[cfg(test)]
mod resume_scheduling_tests {
    use super::*;
    #[test]
    fn temporary_drm_errors_preserve_session_and_recovery_is_bounded() {
        for code in [
            libc::EACCES,
            libc::EPERM,
            libc::EBUSY,
            libc::EAGAIN,
            libc::EINTR,
        ] {
            assert!(transient_output_access_error(
                &io::Error::from_raw_os_error(code)
            ));
        }
        assert!(!transient_output_access_error(
            &io::Error::from_raw_os_error(libc::EINVAL)
        ));
        let now = Instant::now();
        let mut pending = true;
        let mut deadline = Some(now);
        assert!(
            recover_pending_flip(true, &mut pending, &mut deadline, now, || Err::<(), _>(
                io::Error::from_raw_os_error(libc::EACCES)
            ))
            .unwrap()
            .is_err()
        );
        assert!(pending);
        assert_eq!(deadline, Some(now + Duration::from_secs(1)));
        assert!(
            recover_pending_flip::<()>(true, &mut pending, &mut deadline, now, || panic!(
                "must not retry before deadline"
            ))
            .is_none()
        );
        assert!(
            recover_pending_flip(
                true,
                &mut pending,
                &mut deadline,
                now + Duration::from_secs(1),
                || Ok::<_, ()>(())
            )
            .unwrap()
            .is_ok()
        );
        assert!(!pending);
        assert_eq!(deadline, None);
    }
    #[test]
    fn lost_flip_recovers_once_and_releases_rendering() {
        let now = Instant::now();
        let mut pending = true;
        let mut deadline = Some(now + Duration::from_secs(1));
        assert!(
            recover_pending_flip::<()>(true, &mut pending, &mut deadline, now, || panic!(
                "too early"
            ))
            .is_none()
        );
        assert_eq!(
            recover_pending_flip(
                true,
                &mut pending,
                &mut deadline,
                now + Duration::from_secs(2),
                || Ok::<_, ()>(())
            ),
            Some(Ok(()))
        );
        assert!(!pending && deadline.is_none());
        assert!(
            recover_pending_flip::<()>(
                true,
                &mut pending,
                &mut deadline,
                now + Duration::from_secs(3),
                || panic!("already recovered")
            )
            .is_none()
        );
    }
    #[test]
    fn failed_modeset_preserves_buffers_and_delays_retry() {
        let now = Instant::now();
        let mut pending = true;
        let mut deadline = Some(now);
        assert_eq!(
            recover_pending_flip(true, &mut pending, &mut deadline, now, || Err(
                "device unavailable"
            )),
            Some(Err("device unavailable"))
        );
        assert!(pending);
        assert_eq!(
            blocked_output_wait(true, pending, deadline, now),
            Some(Duration::from_secs(1))
        );
        assert!(
            recover_pending_flip::<()>(
                true,
                &mut pending,
                &mut deadline,
                now + Duration::from_millis(500),
                || panic!("retry too soon")
            )
            .is_none()
        );
        assert_eq!(
            recover_pending_flip(
                true,
                &mut pending,
                &mut deadline,
                now + Duration::from_secs(1),
                || Ok::<_, ()>(())
            ),
            Some(Ok(()))
        );
        assert!(!pending);
    }
    #[test]
    fn inactive_seat_never_modesets() {
        let now = Instant::now();
        let mut pending = true;
        let mut deadline = Some(now);
        assert!(
            recover_pending_flip::<()>(
                false,
                &mut pending,
                &mut deadline,
                now + Duration::from_secs(60),
                || panic!("inactive seat")
            )
            .is_none()
        );
        assert!(pending);
    }
    #[test]
    fn paused_output_does_not_spin_on_expired_frame() {
        let now = Instant::now();
        assert_eq!(
            blocked_output_wait(false, true, Some(now), now),
            Some(Duration::from_secs(1))
        );
    }
    #[test]
    fn lost_flip_wait_is_bounded_and_never_zero() {
        let now = Instant::now();
        assert_eq!(
            blocked_output_wait(true, true, Some(now + Duration::from_secs(1)), now),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            blocked_output_wait(true, true, Some(now), now),
            Some(Duration::from_millis(1))
        );
        assert_eq!(
            blocked_output_wait(true, true, None, now),
            Some(Duration::from_secs(1))
        );
    }
    #[test]
    fn a_due_frame_does_not_shorten_the_wait_behind_a_sleeping_display() {
        let longest = Duration::from_millis(200);
        for (due, awake) in [
            (Duration::ZERO, Duration::ZERO),
            (Duration::from_millis(16), Duration::from_millis(16)),
            (Duration::from_secs(1), longest),
        ] {
            assert_eq!(loop_wait(false, || due), awake);
            assert_eq!(loop_wait(true, || due), longest);
        }
    }
    #[test]
    fn completed_flip_restores_normal_frame_scheduling() {
        assert_eq!(blocked_output_wait(true, false, None, Instant::now()), None);
    }
}

fn frame_pacing_wait(now: Instant, next_content_frame_at: Instant, urgent: bool) -> Duration {
    if urgent {
        Duration::ZERO
    } else {
        next_content_frame_at.saturating_duration_since(now)
    }
}

// Keep one clock for the whole animation. Late rendering skips elapsed slots
// instead of moving the clock or issuing a burst of catch-up frames.
fn next_screensaver_frame(started: Instant, now: Instant) -> Instant {
    let remainder =
        now.saturating_duration_since(started).as_nanos() % SCREENSAVER_FRAME_INTERVAL.as_nanos();
    now + SCREENSAVER_FRAME_INTERVAL - Duration::from_nanos(remainder as u64)
}

fn defer_screensaver_frame(
    now: Instant,
    next_content_frame_at: Instant,
    active: bool,
    reduced_motion: bool,
    content_dirty: bool,
    urgent: bool,
) -> bool {
    if !active || urgent {
        return false;
    }
    if reduced_motion {
        return !content_dirty;
    }
    now < next_content_frame_at
}

const fn compositor_frame_needed(
    output_dirty: bool,
    workspace_frame_needed: bool,
    scanout_damage_pending: bool,
) -> bool {
    output_dirty || workspace_frame_needed || scanout_damage_pending
}

#[allow(clippy::too_many_arguments)]
fn render_workspace(
    renderer: &mut PixmanRenderer,
    gpu: Option<&mut DesktopGpu>,
    buffers: &mut WorkspaceBuffers,
    workspace: &Workspace,
    surfaces: &[SurfaceRecord],
    popups: &[PopupRecord],
    index: usize,
    damage: CoreRect,
    physical_size: Size<i32, Physical>,
    scale: f64,
    palette: outpost_tokens::Palette,
    focused_window: Option<WindowId>,
    snap_preview: Option<CoreRect>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(gpu) = gpu {
        let damage = if buffers.gpu.is_none() {
            workspace.output()
        } else {
            damage
        };
        if buffers.gpu.is_none() {
            let texture = gpu
                .renderer
                .create_buffer(Fourcc::Xrgb8888, (physical_size.w, physical_size.h).into())?;
            buffers.gpu = Some(TextureRenderBuffer::from_texture(
                &gpu.renderer,
                texture,
                1,
                Transform::Normal,
                None,
            ));
        }
        let mut context = buffers.gpu.as_mut().unwrap().render();
        context.draw(|texture| -> Result<_, Box<dyn std::error::Error>> {
            let renderer = &mut gpu.renderer;
            let mut target = renderer.bind(texture)?;
            draw_workspace(
                renderer,
                &mut target,
                &buffers.wallpaper,
                workspace,
                surfaces,
                popups,
                index,
                damage,
                physical_size,
                scale,
                palette,
                focused_window,
                snap_preview,
            )?;
            Ok(vec![
                smithay_rect(damage)
                    .to_physical_precise_round(scale)
                    .to_logical(1)
                    .to_buffer(1, Transform::Normal, &physical_size.to_logical(1)),
            ])
        })?;
        return Ok(());
    }
    let mut context = buffers.framebuffer.render();
    context.draw(|bytes| -> Result<_, Box<dyn std::error::Error>> {
        // SAFETY: image and target are dropped before this borrowed slice returns.
        let mut image: pixman::Image<'static, 'static> = unsafe {
            pixman::Image::from_raw_mut(
                pixman::FormatCode::X8R8G8B8,
                physical_size.w as usize,
                physical_size.h as usize,
                bytes.as_mut_ptr().cast(),
                physical_size.w as usize * 4,
                false,
            )?
        };
        let mut target = renderer.bind(&mut image)?;
        draw_workspace(
            renderer,
            &mut target,
            &buffers.wallpaper,
            workspace,
            surfaces,
            popups,
            index,
            damage,
            physical_size,
            scale,
            palette,
            focused_window,
            snap_preview,
        )?;
        Ok(vec![
            smithay_rect(damage)
                .to_physical_precise_round(scale)
                .to_logical(1)
                .to_buffer(1, Transform::Normal, &physical_size.to_logical(1)),
        ])
    })?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_workspace<R: Renderer + ImportAll + ImportMem>(
    renderer: &mut R,
    target: &mut R::Framebuffer<'_>,
    wallpaper: &MemoryRenderBuffer,
    workspace: &Workspace,
    surfaces: &[SurfaceRecord],
    popups: &[PopupRecord],
    index: usize,
    damage: CoreRect,
    physical_size: Size<i32, Physical>,
    scale: f64,
    palette: outpost_tokens::Palette,
    focused_window: Option<WindowId>,
    snap_preview: Option<CoreRect>,
) -> Result<(), Box<dyn std::error::Error>>
where
    R::Error: 'static,
    R::TextureId: Clone + Send + 'static,
{
    let scene = workspace.scene_plan();
    let modal_present = workspace.modal().is_some();
    let preview = workspace.previewed_window();
    let elements = scene_entries_front_to_back(&scene)
        .filter_map(|entry| {
            let dim = preview_dims_target(preview, entry.target);
            let record = match entry.target {
                SceneTarget::Client(window) => surfaces
                    .iter()
                    .find(|record| {
                        record.workspace == index && record.role == SurfaceRole::Client(window)
                    })
                    .map(|record| {
                        (
                            &record.surface,
                            entry.geometry,
                            (!workspace.is_fullscreen(window))
                                .then_some(preview.or(focused_window) == Some(window)),
                            false,
                            false,
                        )
                    }),
                SceneTarget::Rail => surfaces
                    .iter()
                    .find(|record| record.workspace == index && record.role == SurfaceRole::Rail)
                    .map(|record| (&record.surface, entry.geometry, None, false, true)),
                SceneTarget::EmptyState => surfaces
                    .iter()
                    .find(|record| record.workspace == index && record.role == SurfaceRole::Empty)
                    .map(|record| (&record.surface, entry.geometry, None, false, false)),
                SceneTarget::Popup { surface, .. } | SceneTarget::Overlay(surface) => popups
                    .iter()
                    .find(|popup| popup.workspace == index && popup.id == surface)
                    .map(|popup| {
                        (
                            &popup.surface,
                            entry.geometry,
                            None,
                            matches!(popup.role, PopupRole::Modal(_))
                                || (popup.role == PopupRole::Overlay && !modal_present),
                            false,
                        )
                    }),
                _ => None,
            };
            record.map(|record| (record, dim))
        })
        .flat_map(|((surface, geometry, focused, overlay, rail), dim)| {
            let origin = surface_tree_origin(geometry, xdg_window_geometry(surface));
            let clip = smithay_rect(geometry).to_physical_precise_round(scale);
            let origin = Point::<i32, Logical>::from(origin).to_physical_precise_round(scale);
            let surfaces = render_elements_from_surface_tree(
                renderer,
                surface,
                origin,
                scale,
                1.0,
                Kind::Unspecified,
            )
            .into_iter()
            .filter_map(move |element| CropRenderElement::from_element(element, scale, clip))
            .map(move |element| (WorkspaceRenderElement::from(element), overlay, rail));
            let borders = focused
                .map(|focused| {
                    window_border_elements(geometry, scale, focused, palette)
                        .into_iter()
                        .map(|element| (WorkspaceRenderElement::from(element), false, false))
                })
                .into_iter()
                .flatten();
            let shade = dim.then(|| {
                (
                    WorkspaceRenderElement::from(solid_color_rect_element(
                        geometry,
                        scale,
                        [0.0, 0.0, 0.0, 0.48],
                    )),
                    overlay,
                    rail,
                )
            });
            shade.into_iter().chain(borders).chain(surfaces)
        })
        .collect::<Vec<_>>();
    let mut base_elements = Vec::new();
    let mut rail_elements = Vec::new();
    let mut overlay_elements = Vec::new();
    for (element, overlay, rail) in elements {
        if overlay {
            overlay_elements.push(element);
        } else if rail {
            rail_elements.push(element);
        } else {
            base_elements.push(element);
        }
    }
    let modal = scene.entries().iter().find_map(|entry| {
        let SceneTarget::Modal(surface) = entry.target else {
            return None;
        };
        surfaces
            .iter()
            .find(|record| record.workspace == index && record.role == SurfaceRole::Modal(surface))
            .map(|record| (&record.surface, entry.geometry))
    });
    let modal_elements = modal
        .map(|(surface, geometry)| {
            let origin = surface_tree_origin(geometry, xdg_window_geometry(surface));
            let clip = smithay_rect(geometry).to_physical_precise_round(scale);
            let origin = Point::<i32, Logical>::from(origin).to_physical_precise_round(scale);
            render_elements_from_surface_tree(
                renderer,
                surface,
                origin,
                scale,
                1.0,
                Kind::Unspecified,
            )
            .into_iter()
            .filter_map(move |element| CropRenderElement::from_element(element, scale, clip))
        })
        .into_iter()
        .flatten()
        .collect::<Vec<CropRenderElement<WaylandSurfaceRenderElement<R>>>>();
    let wallpaper = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        (0.0, 0.0),
        wallpaper,
        None,
        Some(Rectangle::from_size(physical_size.to_logical(1)).to_f64()),
        Some((workspace.output().width, workspace.output().height).into()),
        Kind::Unspecified,
    )?;
    let damage = smithay_rect(damage).to_physical_precise_round(scale);
    let mut frame = renderer.render(target, physical_size, Transform::Normal)?;
    let canvas = palette.canvas.as_srgba_f32();
    frame.clear(
        Color32F::new(canvas[0], canvas[1], canvas[2], canvas[3]),
        &[damage],
    )?;
    draw_render_elements(&mut frame, scale, &[wallpaper], &[damage])?;
    let rail = smithay_rect(workspace.rail_geometry());
    let rail_color = palette.rail.as_srgba_f32();
    let rail = rail.to_physical_precise_round(scale);
    if let Some(rail_damage) = rail.intersection(damage) {
        frame.clear(
            Color32F::new(rail_color[0], rail_color[1], rail_color[2], rail_color[3]),
            &[rail_damage],
        )?;
    }
    draw_render_elements(&mut frame, scale, &rail_elements, &[damage])?;
    let rail_edge = smithay_rect(rail_edge_rect(
        workspace.primary_output(),
        workspace.work_area(),
    ))
    .to_physical_precise_round(scale);
    if let Some(rail_edge_damage) = rail_edge.intersection(damage) {
        let color = outpost_tokens::RAIL_EDGE.as_srgba_f32();
        frame.clear(
            Color32F::new(color[0], color[1], color[2], color[3]),
            &[rail_edge_damage],
        )?;
    }
    // The rail divider belongs to the desktop background. Application
    // surfaces and their popups must remain above it when they overlap
    // the rail.
    draw_render_elements(&mut frame, scale, &base_elements, &[damage])?;
    if let Some(geometry) = snap_preview {
        let preview = snap_preview_border_elements(geometry, scale, palette);
        draw_render_elements::<R, _, _>(&mut frame, scale, &preview, &[damage])?;
    }
    if modal_present {
        let scrim_color = outpost_tokens::Color(4, 5, 6, 184).as_srgba_f32();
        for entry in scene
            .entries()
            .iter()
            .filter(|entry| entry.target == SceneTarget::Scrim)
        {
            let scrim = solid_color_rect_element(entry.geometry, scale, scrim_color);
            draw_render_elements::<R, _, _>(&mut frame, scale, &[scrim], &[damage])?;
        }
        draw_render_elements(&mut frame, scale, &modal_elements, &[damage])?;
    }
    frame.finish()?.wait()?;
    // Sidebar panels leave the live Workspace visible and undimmed.
    if !overlay_elements.is_empty() {
        let mut frame = renderer.render(target, physical_size, Transform::Normal)?;
        draw_render_elements(&mut frame, scale, &overlay_elements, &[damage])?;
        frame.finish()?.wait()?;
    }
    Ok(())
}

fn rail_edge_rect(output: CoreRect, work_area: CoreRect) -> CoreRect {
    if work_area.x > output.x {
        CoreRect::new(work_area.x - 1, output.y, 1, output.height)
    } else if work_area.y > output.y {
        CoreRect::new(output.x, work_area.y - 1, output.width, 1)
    } else if work_area.width < output.width {
        CoreRect::new(work_area.x + work_area.width, output.y, 1, output.height)
    } else if work_area.height < output.height {
        CoreRect::new(output.x, work_area.y + work_area.height, output.width, 1)
    } else {
        CoreRect::new(output.x, output.y, 0, 0)
    }
}

fn create_workspace_wallpaper(
    size: Size<i32, Physical>,
    index: usize,
    selection: &str,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    const WALLPAPER: &[u8] = include_bytes!("../../../design/backgrounds/workspace-wallpaper.png");
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size.w, size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        let wallpaper = load_background_surface(selection, WALLPAPER)?;
        let base_scale = (f64::from(size.w) / f64::from(wallpaper.width()))
            .max(f64::from(size.h) / f64::from(wallpaper.height()));
        let variant_scale = workspace_wallpaper_variant_scale(index);
        let scale = base_scale * variant_scale;
        let width = f64::from(wallpaper.width()) * scale;
        let height = f64::from(wallpaper.height()) * scale;
        context.translate(
            (f64::from(size.w) - width) / 2.0,
            (f64::from(size.h) - height) / 2.0,
        );
        context.scale(scale, scale);
        context.set_source_surface(&wallpaper, 0.0, 0.0)?;
        context.paint()?;
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (size.w, size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size((size.w, size.h).into())]),
    ))
}

fn builtin_background_bytes(id: &str) -> Option<&'static [u8]> {
    match id {
        "summary-wallpaper" => Some(include_bytes!(
            "../../../design/backgrounds/summary-wallpaper.png"
        )),
        "aurora-fold" => Some(include_bytes!(
            "../../../design/backgrounds/aurora-fold.png"
        )),
        "ember-reach" => Some(include_bytes!(
            "../../../design/backgrounds/ember-reach.png"
        )),
        "moonstone-drift" => Some(include_bytes!(
            "../../../design/backgrounds/moonstone-drift.png"
        )),
        "graphite-current" => Some(include_bytes!(
            "../../../design/backgrounds/graphite-current.png"
        )),
        "solar-veil" => Some(include_bytes!("../../../design/backgrounds/solar-veil.png")),
        "violet-strata" => Some(include_bytes!(
            "../../../design/backgrounds/violet-strata.png"
        )),
        "tidal-glass" => Some(include_bytes!(
            "../../../design/backgrounds/tidal-glass.png"
        )),
        "moss-circuit" => Some(include_bytes!(
            "../../../design/backgrounds/moss-circuit.png"
        )),
        "frontier-signal" => Some(include_bytes!(
            "../../../design/backgrounds/frontier-signal.png"
        )),
        "canyon-relay" => Some(include_bytes!(
            "../../../design/backgrounds/canyon-relay.png"
        )),
        "moonlit-homestead" => Some(include_bytes!(
            "../../../design/backgrounds/moonlit-homestead.png"
        )),
        "dustline-depot" => Some(include_bytes!(
            "../../../design/backgrounds/dustline-depot.png"
        )),
        "stormwatch-mesa" => Some(include_bytes!(
            "../../../design/backgrounds/stormwatch-mesa.png"
        )),
        "frostline-station" => Some(include_bytes!(
            "../../../design/backgrounds/frostline-station.png"
        )),
        "icebound-beacon" => Some(include_bytes!(
            "../../../design/backgrounds/icebound-beacon.png"
        )),
        "orbital-frontier" => Some(include_bytes!(
            "../../../design/backgrounds/orbital-frontier.png"
        )),
        "red-planet-relay" => Some(include_bytes!(
            "../../../design/backgrounds/red-planet-relay.png"
        )),
        "storm-coast-array" => Some(include_bytes!(
            "../../../design/backgrounds/storm-coast-array.png"
        )),
        "violet-solar-ranch" => Some(include_bytes!(
            "../../../design/backgrounds/violet-solar-ranch.png"
        )),
        "copperline-convoy" => Some(include_bytes!(
            "../../../design/backgrounds/copperline-convoy.png"
        )),
        "horizon-beacon" => Some(include_bytes!(
            "../../../design/backgrounds/horizon-beacon.png"
        )),
        "last-light-porch" => Some(include_bytes!(
            "../../../design/backgrounds/last-light-porch.png"
        )),
        "skybridge-crossing" => Some(include_bytes!(
            "../../../design/backgrounds/skybridge-crossing.png"
        )),
        "nomad-trail" => Some(include_bytes!(
            "../../../design/backgrounds/nomad-trail.png"
        )),
        _ => None,
    }
}

fn load_background_surface(
    selection: &str,
    default: &'static [u8],
) -> Result<cairo::ImageSurface, Box<dyn std::error::Error>> {
    if let Some(bytes) = builtin_background_bytes(selection) {
        return Ok(cairo::ImageSurface::create_from_png(&mut Cursor::new(
            bytes,
        ))?);
    }
    if let Some(name) = selection.strip_prefix("imported:")
        && outpost_tokens::valid_imported_background_name(name)
    {
        for path in [
            outpost_tokens::background_cache_dir().join(name),
            outpost_tokens::background_library_dir().join(name),
        ] {
            if let Ok(mut file) = File::open(&path)
                && let Ok(surface) = cairo::ImageSurface::create_from_png(&mut file)
            {
                return Ok(surface);
            }
        }
        tracing::warn!(name, "selected background is unavailable; using default");
    }
    Ok(cairo::ImageSurface::create_from_png(&mut Cursor::new(
        default,
    ))?)
}

fn sample_surface_tint(
    surface: &mut cairo::ImageSurface,
    fallback: outpost_tokens::WorkspaceTint,
) -> outpost_tokens::WorkspaceTint {
    surface.flush();
    let width = surface.width().max(1) as usize;
    let height = surface.height().max(1) as usize;
    let stride = surface.stride().max(0) as usize;
    let opaque = surface.format() == cairo::Format::Rgb24;
    let Ok(data) = surface.data() else {
        return fallback;
    };
    outpost_tokens::sample_background_tint(
        width,
        height,
        |x, y| {
            let offset = y.checked_mul(stride)?.checked_add(x.checked_mul(4)?)?;
            let pixel =
                u32::from_ne_bytes(data.get(offset..offset.checked_add(4)?)?.try_into().ok()?);
            Some([
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                pixel as u8,
                if opaque { 255 } else { (pixel >> 24) as u8 },
            ])
        },
        fallback,
    )
}

fn workspace_tint(selection: &str) -> outpost_tokens::WorkspaceTint {
    const FALLBACK: outpost_tokens::WorkspaceTint = outpost_tokens::WorkspaceTint(27, 91, 83);
    if let Ok(mut surface) = load_background_surface(
        selection,
        include_bytes!("../../../design/backgrounds/workspace-wallpaper.png"),
    ) {
        return sample_surface_tint(&mut surface, FALLBACK);
    }
    FALLBACK
}

fn update_login_background(selection: &str) -> Result<(), String> {
    const DEFAULT: &[u8] = include_bytes!("../../../design/backgrounds/summary-wallpaper.png");
    let png = if selection == "default" {
        DEFAULT.to_vec()
    } else if let Some(bytes) = builtin_background_bytes(selection) {
        bytes.to_vec()
    } else if let Some(name) = selection.strip_prefix("imported:")
        && outpost_tokens::valid_imported_background_name(name)
    {
        fs::read(outpost_tokens::background_library_dir().join(name))
            .map_err(|_| "The selected image is unavailable.".to_owned())?
    } else {
        return Err("The selected image is unavailable.".to_owned());
    };
    if png.len() > MAX_LOGIN_BACKGROUND_BYTES {
        return Err("The selected image is too large for the login screen.".to_owned());
    }
    let socket = env::var_os("OUTPOST_LOGIN_SOCKET")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/run/outpost/login-manager-v1.sock"));
    let mut stream =
        UnixStream::connect(socket).map_err(|_| "The login manager is unavailable.".to_owned())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "The login manager could not be contacted.".to_owned())?;
    write_login_background_request(&mut stream, &png)
        .map_err(|_| "The protected background request was rejected.".to_owned())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|_| "The protected background request was interrupted.".to_owned())?;
    let mut response = String::new();
    stream
        .take(64)
        .read_to_string(&mut response)
        .map_err(|_| "The login manager response was unavailable.".to_owned())?;
    match response.as_str() {
        "v1 accepted\n" => Ok(()),
        "v1 denied\n" => Err("This setting is locked by your administrator.".to_owned()),
        _ => Err("The login manager could not validate that background.".to_owned()),
    }
}

fn workspace_wallpaper_variant_scale(index: usize) -> f64 {
    if index == 0 { 1.0 } else { 1.045 }
}

fn scene_entries_front_to_back(
    scene: &outpost_core::ScenePlan,
) -> impl Iterator<Item = &outpost_core::SceneEntry> {
    scene.entries().iter().rev()
}

fn create_direct_output(
    session: &mut LibSeatSession,
    overview_background: &str,
    screens: Option<&[outpost_platform::monitors::Screen]>,
    legacy_scale: Option<u16>,
) -> Result<(DirectOutput, drm::DrmDeviceNotifier), Box<dyn std::error::Error>> {
    let prefs = displays::Preferences::load(legacy_scale)?;
    let mut errors = Vec::new();
    for path in displays::candidates(session, &prefs)? {
        let fd = match session.open(
            &path,
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
        ) {
            Ok(fd) => fd,
            Err(err) => {
                errors.push(format!("{}: {err}", path.display()));
                continue;
            }
        };
        // Preserve the original seat descriptor until the probe succeeds so
        // failed attempts can be released through libseat, even after modeset.
        let attempt = fd
            .try_clone()
            .map_err(Box::<dyn std::error::Error>::from)
            .and_then(|dup| try_card(dup, overview_background, &prefs, screens));
        match attempt {
            Ok((mut output, notifier)) => {
                tracing::info!(device=%path.display(), "selected DRM device");
                output.seat_fd = Some(fd);
                return Ok((output, notifier));
            }
            Err(err) => {
                tracing::warn!(device=%path.display(),%err,"skipping unusable DRM device");
                errors.push(format!("{}: {err}", path.display()));
                session.close(fd)?;
            }
        }
    }
    Err(io::Error::other(format!(
        "no usable display on seat {}: {}",
        session.seat(),
        errors.join("; ")
    ))
    .into())
}

fn try_card(
    fd: OwnedFd,
    overview_background: &str,
    prefs: &displays::Preferences,
    screens: Option<&[outpost_platform::monitors::Screen]>,
) -> Result<(DirectOutput, drm::DrmDeviceNotifier), Box<dyn std::error::Error>> {
    let (device, notifier) = drm::DrmDevice::new(DrmDeviceFd::new(DeviceFd::from(fd)), false)?;
    let (output_size, mut heads) = displays::configure(&device, prefs, screens)?;
    let direct = heads.len() == 1 && heads[0].direct();
    let (width, height) = (output_size.w, output_size.h);
    let pitch = width as usize * 4;
    let mut canvas = [
        vec![0; pitch * height as usize],
        vec![0; pitch * height as usize],
    ];
    let handoff_surface = load_login_handoff(output_size, 0);
    if let Some(surface) = handoff_surface.as_ref() {
        surface.flush();
        surface.with_data(|data| {
            for pixels in &mut canvas {
                for (source, dest) in data
                    .chunks(surface.stride() as usize)
                    .zip(pixels.chunks_mut(pitch))
                {
                    dest.copy_from_slice(&source[..pitch]);
                }
            }
        })?;
        for head in &mut heads {
            for (index, pixels) in canvas.iter().enumerate() {
                head.upload(
                    &device,
                    index,
                    pixels,
                    pitch,
                    &[Rectangle::from_size(output_size)],
                )?;
            }
        }
    }
    for head in &heads {
        head.present(&device, 0, None)?;
    }
    tracing::info!(
        width,
        height,
        outputs = heads.len(),
        "Outpost direct framebuffer active"
    );
    announce(&format!(
        "Outpost direct framebuffer active: {width}x{height}"
    ))?;
    let overview_chrome_state = OverviewChromeState {
        tint: workspace_tint(overview_background),
        captions: Vec::new(),
        active: vec![true, true],
    };
    let overview_wallpaper = create_overview_wallpaper(output_size, overview_background)?;
    let overview_chrome = create_overview_chrome(
        output_size,
        heads[0].tile.area.size,
        1.0,
        &overview_wallpaper,
        heads[0].tile.area.loc,
        overview_chrome_state.clone(),
    )?;

    Ok((
        DirectOutput {
            seat_fd: None,
            privacy: false,
            cursor: if direct {
                hardware_cursor::HardwareCursor::new(&device, heads[0].crtc).ok()
            } else {
                None
            },
            gpu: DesktopGpu::new(&device, output_size, &heads)
                .map_err(|error| tracing::info!(%error,"desktop CPU fallback"))
                .ok(),
            device: Some(device),
            heads,
            canvas,
            waiting: Vec::new(),
            front: 0,
            flip_pending: false,
            flip_deadline: None,
            pending_damage: [Vec::new(), Vec::new()],
            physical_size: output_size,
            size: output_size,
            scale: 1.0,
            overview_wallpaper,
            overview_chrome,
            overview_chrome_state,
            overview_captions: Vec::new(),
            overview_hover_overlay: None,
            overview_hover_state: (vec![true, true], None),
            overview_menu_buffer: None,
            overview_menu_state: None,
            workspace_close_confirmation_buffer: None,
            workspace_close_confirmation_state: None,
            zoom_notice: None,
            notification_toasts: None,
            session_transition_overlays: {
                let mut buffers = Vec::new();
                for index in 0..4 {
                    let surface = if index == 0 {
                        handoff_surface.clone()
                    } else {
                        load_login_handoff(output_size, index)
                    };
                    let Some(surface) = surface else { break };
                    surface.flush();
                    // clone the surface data, without needing exclusive Cairo ownership.
                    let mut pixels = Vec::new();
                    surface.with_data(|data| pixels.extend_from_slice(data))?;
                    buffers.push(MemoryRenderBuffer::from_slice(
                        &pixels,
                        Fourcc::Argb8888,
                        (output_size.w, output_size.h),
                        1,
                        Transform::Normal,
                        Some(vec![Rectangle::from_size(
                            (output_size.w, output_size.h).into(),
                        )]),
                    ));
                }
                if buffers.is_empty() {
                    buffers.push(create_session_transition_overlay(output_size)?);
                }
                buffers
            },
            session_animation_started: Instant::now(),
            session_animation_enabled: true,
            sleep_transition_overlay: MemoryRenderBuffer::from_slice(
                &[0, 0, 0, 255],
                Fourcc::Argb8888,
                (1, 1),
                1,
                Transform::Normal,
                None,
            ),
        },
        notifier,
    ))
}

fn create_overview_wallpaper(
    physical_size: Size<i32, Physical>,
    background: &str,
) -> Result<cairo::ImageSurface, Box<dyn std::error::Error>> {
    const WALLPAPER: &[u8] = include_bytes!("../../../design/backgrounds/summary-wallpaper.png");
    let wallpaper = load_background_surface(background, WALLPAPER)?;
    let surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    let context = cairo::Context::new(&surface)?;
    context.scale(
        f64::from(physical_size.w) / f64::from(wallpaper.width()),
        f64::from(physical_size.h) / f64::from(wallpaper.height()),
    );
    context.set_source_surface(&wallpaper, 0.0, 0.0)?;
    context.paint()?;
    drop(context);
    surface.flush();
    Ok(surface)
}

fn create_overview_chrome(
    physical_size: Size<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    wallpaper: &cairo::ImageSurface,
    origin: Point<i32, Physical>,
    state: OverviewChromeState,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        // The immutable wallpaper is decoded and scaled only at output creation
        // or background replacement, never during pointer hover transitions.
        context.set_source_surface(wallpaper, 0.0, 0.0)?;
        context.paint()?;
        context.translate(origin.x.into(), origin.y.into());
        context.scale(scale, scale);

        let views = overview_layout(size, &state.active);
        for (view, workspace) in &views {
            draw_overview_card(&context, overview_card_frame(*view))?;
            if let Some((title, profile, count)) = state.captions.get(*workspace) {
                draw_overview_caption(&context, *view, title, profile, *count)?;
            }
        }
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

fn load_login_handoff(size: Size<i32, Physical>, index: usize) -> Option<cairo::ImageSurface> {
    use outpost_login_manager::handoff;
    if env::var(handoff::TOKEN_ENV)
        .ok()
        .filter(|s| !s.is_empty())
        .is_none()
        || env::var_os("OUTPOST_GREETER_MODE").is_some()
    {
        return None;
    }
    let bytes =
        handoff::read_image(&handoff::frame_path(Path::new(handoff::IMAGE), index), 0).ok()?;
    let image = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(bytes)).ok()?;
    compose_handoff_image(&image, size).ok()
}

fn compose_handoff_image(
    image: &cairo::ImageSurface,
    size: Size<i32, Physical>,
) -> Result<cairo::ImageSurface, cairo::Error> {
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size.w, size.h)?;
    let context = cairo::Context::new(&surface)?;
    context.set_source_rgb(0.0, 0.0, 0.0);
    context.paint()?;
    let scale = (f64::from(size.w) / f64::from(image.width()))
        .min(f64::from(size.h) / f64::from(image.height()));
    context.translate(
        (f64::from(size.w) - f64::from(image.width()) * scale) / 2.0,
        (f64::from(size.h) - f64::from(image.height()) * scale) / 2.0,
    );
    context.scale(scale, scale);
    context.set_source_surface(image, 0.0, 0.0)?;
    context.paint()?;
    drop(context);
    Ok(surface)
}

fn create_session_transition_overlay(
    physical_size: Size<i32, Physical>,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        context.set_source_rgb(0.0, 0.0, 0.0);
        context.paint()?;
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

fn render_screensaver_rows(
    request: screensaver_worker::Request,
    first_row: u32,
    rows: u32,
) -> io::Result<Vec<u8>> {
    let render = || -> Result<Vec<u8>, cairo::Error> {
        let mut surface =
            cairo::ImageSurface::create(cairo::Format::ARgb32, request.width as i32, rows as i32)?;
        {
            let context = cairo::Context::new(&surface)?;
            context.translate(0.0, -f64::from(first_row));
            draw_screensaver_scene(
                &context,
                CoreRect::new(0, 0, request.width as i32, request.height as i32),
                ScreensaverKind::ALL[request.kind as usize],
                Duration::from_millis(request.millis),
                request.reduced,
            )?;
        }
        surface.flush();
        let data = surface.data().map_err(|_| cairo::Error::ReadError)?;
        Ok(data.to_vec())
    };
    render().map_err(|error| io::Error::other(error.to_string()))
}

type ScreensaverTileJob = (screensaver_worker::Request, u32, u32);
struct ScreensaverTileWorker {
    jobs: std::sync::mpsc::Sender<ScreensaverTileJob>,
    frames: std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    thread: std::thread::JoinHandle<()>,
}
#[derive(Default)]
struct ScreensaverTileRenderer {
    workers: Vec<ScreensaverTileWorker>,
    kind: Option<u32>,
}
impl ScreensaverTileRenderer {
    fn start(&mut self, count: usize) -> io::Result<()> {
        for index in 0..count.clamp(1, 8) {
            let (jobs, incoming) = std::sync::mpsc::channel::<ScreensaverTileJob>();
            let (finished, frames) = std::sync::mpsc::channel();
            let thread = std::thread::Builder::new()
                .name(format!("scene-tile-{index}"))
                .spawn(move || {
                    while let Ok((request, first, rows)) = incoming.recv() {
                        if finished
                            .send(render_screensaver_rows(request, first, rows))
                            .is_err()
                        {
                            break;
                        }
                    }
                })?;
            self.workers.push(ScreensaverTileWorker {
                jobs,
                frames,
                thread,
            });
        }
        Ok(())
    }

    fn render(&mut self, request: screensaver_worker::Request) -> io::Result<Vec<u8>> {
        // Release per-thread artwork before changing scenes, keeping the child
        // inside its existing memory limit even after previewing every scene.
        if self.kind.is_some_and(|kind| kind != request.kind) {
            for worker in self.workers.drain(..) {
                drop(worker.jobs);
                let _ = worker.thread.join();
            }
        }
        self.kind = Some(request.kind);
        let scenic = matches!(
            ScreensaverKind::ALL[request.kind as usize],
            ScreensaverKind::OutpostDrift
                | ScreensaverKind::OutpostTide
                | ScreensaverKind::OutpostAurora
                | ScreensaverKind::OutpostRelay
                | ScreensaverKind::EmberField
        );
        // Solar Journey already parallelizes expensive planet shading. Small
        // thumbnails and reduced-motion stills do not need a tile worker pool.
        if !scenic || request.width * request.height < 1_000_000 || request.reduced {
            return render_screensaver_rows(request, 0, request.height);
        }
        if self.workers.is_empty() {
            self.start(std::thread::available_parallelism().map_or(1, |count| count.get()))?;
        }
        let count = self.workers.len() as u32;
        for (index, worker) in self.workers.iter().enumerate() {
            let first = request.height * index as u32 / count;
            let last = request.height * (index as u32 + 1) / count;
            worker
                .jobs
                .send((request, first, last - first))
                .map_err(|_| io::Error::other("scene tile worker exited"))?;
        }
        let mut pixels = Vec::with_capacity(request.width as usize * request.height as usize * 4);
        for worker in &self.workers {
            let tile = worker
                .frames
                .recv()
                .map_err(|_| io::Error::other("scene tile unavailable"))??;
            pixels.extend_from_slice(&tile);
        }
        Ok(pixels)
    }
}

fn screensaver_pixels(
    size: Size<i32, Physical>,
    kind: ScreensaverKind,
    elapsed: Duration,
    reduced: bool,
) -> Option<std::rc::Rc<Vec<u8>>> {
    screensaver_worker::frame(screensaver_worker::Request {
        width: size.w.max(0) as u32,
        height: size.h.max(0) as u32,
        kind: ScreensaverKind::ALL
            .iter()
            .position(|k| *k == kind)
            .unwrap() as u32,
        millis: elapsed.as_millis().min(u64::MAX as u128) as u64,
        reduced,
    })
}
// Keep one upload allocation per distinct active render size. Cloning MemoryRenderBuffer shares
// its texture cache; repeated presentation of the same frame requires no upload.
struct ScreensaverUpload {
    size: Size<i32, Physical>,
    pixels: std::rc::Rc<Vec<u8>>,
    buffer: MemoryRenderBuffer,
}
impl ScreensaverUpload {
    fn new(size: Size<i32, Physical>, pixels: std::rc::Rc<Vec<u8>>) -> Self {
        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (size.w, size.h),
            1,
            Transform::Normal,
            Some(vec![Rectangle::from_size((size.w, size.h).into())]),
        );
        Self {
            size,
            pixels,
            buffer,
        }
    }
    fn update(&mut self, size: Size<i32, Physical>, pixels: std::rc::Rc<Vec<u8>>) {
        if self.size != size {
            *self = Self::new(size, pixels);
        } else if !std::rc::Rc::ptr_eq(&self.pixels, &pixels) {
            self.buffer
                .render()
                .draw(|data| {
                    data.copy_from_slice(&pixels);
                    Ok::<_, std::convert::Infallible>(vec![Rectangle::from_size(
                        (size.w, size.h).into(),
                    )])
                })
                .unwrap();
            self.pixels = pixels;
        }
    }
}
thread_local! {
    static SCREENSAVER_UPLOAD: std::cell::RefCell<Vec<ScreensaverUpload>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct SaverView {
    area: Rectangle<i32, Physical>,
    source: Size<i32, Physical>,
}
struct SaverFrame {
    view: SaverView,
    buffer: MemoryRenderBuffer,
}
impl SaverFrame {
    fn element<R: ImportMem>(
        &self,
        renderer: &mut R,
    ) -> Result<MemoryRenderBufferRenderElement<R>, R::Error>
    where
        R::TextureId: Clone + Send + 'static,
    {
        // Smithay defaults the source to the destination size when a viewport
        // is supplied. Always sample exactly the bounded worker texture.
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            self.view.area.loc.to_f64(),
            &self.buffer,
            None,
            Some(Rectangle::from_size(self.view.source.to_logical(1)).to_f64()),
            Some(self.view.area.size.to_logical(1)),
            Kind::Unspecified,
        )
    }
}

#[test]
fn screensaver_layout_defaults_to_span_and_round_trips() {
    assert!(!Preferences::default().screensaver_separate);
    let prefs = Preferences::parse("screensaver-layout=separate\n");
    assert!(
        prefs.screensaver_separate && Preferences::parse(&prefs.serialize()).screensaver_separate
    );
    assert!(!Preferences::parse("screensaver-layout=unknown\n").screensaver_separate);
}

// Share one frame between matching aspect ratios on large displays. Keep
// single-head native resolution whenever it fits the worker protocol.
fn saver_frame_size(size: Size<i32, Physical>, count: usize) -> Size<i32, Physical> {
    let longest = size.w.max(size.h);
    if count == 1 && screensaver_worker::fits_frame(size.w as u32, size.h as u32) {
        return size;
    }
    if longest <= 1920 {
        return size;
    }
    let scaled =
        |length: i32| ((length as i64 * 1920 + longest as i64 / 2) / longest as i64).max(1) as i32;
    (scaled(size.w), scaled(size.h)).into()
}

#[test]
fn saver_frames_fit_mixed_rotated_heads_and_share_portrait_frames() {
    assert!(!screensaver_worker::fits_frame(7040, 3840));
    for (size, expected) in [
        ((3440, 1440), (1920, 804)),
        ((1440, 2560), (1080, 1920)),
        ((2160, 3840), (1080, 1920)),
    ] {
        let frame = saver_frame_size(size.into(), 3);
        assert_eq!(frame, expected.into());
        assert!(screensaver_worker::fits_frame(
            frame.w as u32,
            frame.h as u32
        ));
        assert_eq!(saver_frame_size(size.into(), 1), size.into());
    }
    assert_eq!(
        saver_frame_size((7680, 4320).into(), 1),
        (1920, 1080).into()
    );
}

fn create_screensaver_buffer(
    size: Size<i32, Physical>,
    kind: ScreensaverKind,
    elapsed: Duration,
    reduced: bool,
) -> Option<MemoryRenderBuffer> {
    let pixels = screensaver_pixels(size, kind, elapsed, reduced)?;
    Some(SCREENSAVER_UPLOAD.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(upload) = cache.iter_mut().find(|entry| entry.size == size) {
            upload.update(size, pixels);
            upload.buffer.clone()
        } else {
            let upload = ScreensaverUpload::new(size, pixels);
            let buffer = upload.buffer.clone();
            cache.push(upload);
            buffer
        }
    }))
}
#[cfg(test)]
fn create_screensaver_buffer_local(
    physical_size: Size<i32, Physical>,
    kind: ScreensaverKind,
    elapsed: Duration,
    reduced_motion: bool,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        draw_screensaver_scene(
            &context,
            CoreRect::new(0, 0, physical_size.w, physical_size.h),
            kind,
            elapsed,
            reduced_motion,
        )?;
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

fn draw_screensaver_scene(
    context: &cairo::Context,
    rect: CoreRect,
    kind: ScreensaverKind,
    elapsed: Duration,
    reduced_motion: bool,
) -> Result<(), cairo::Error> {
    context.save()?;
    context.rectangle(
        f64::from(rect.x),
        f64::from(rect.y),
        f64::from(rect.width),
        f64::from(rect.height),
    );
    context.clip();
    context.translate(f64::from(rect.x), f64::from(rect.y));
    let width = f64::from(rect.width);
    let height = f64::from(rect.height);
    let time = if reduced_motion {
        0.0
    } else {
        elapsed.as_secs_f64()
    };
    // Solar Journey supplies an opaque sky; avoid painting a hidden gradient
    // beneath every frame of its CPU-rendered expedition.
    if kind != ScreensaverKind::OrbitGarden {
        let background = cairo::LinearGradient::new(0.0, 0.0, width, height);
        background.add_color_stop_rgb(0.0, 0.012, 0.025, 0.030);
        background.add_color_stop_rgb(0.55, 0.018, 0.045, 0.048);
        background.add_color_stop_rgb(1.0, 0.008, 0.014, 0.020);
        context.set_source(&background)?;
        context.paint()?;
    }

    match kind {
        ScreensaverKind::EmberField => cosmic::draw_gravity(context, width, height, time)?,
        ScreensaverKind::OrbitGarden => cosmic::draw_solar(context, width, height, time)?,
        ScreensaverKind::OutpostDrift => {
            draw_living_outpost(context, width, height, elapsed, reduced_motion)?;
        }
        ScreensaverKind::OutpostTide
        | ScreensaverKind::OutpostAurora
        | ScreensaverKind::OutpostRelay => {
            draw_scenic_outpost(context, width, height, kind, elapsed, reduced_motion)?;
        }
    }
    context.restore()?;
    Ok(())
}

// Continuous, bounded light variation: slow drift with a smaller irregular
// flicker. Spatial seeds keep lamps out of sync without frame-to-frame noise.
fn natural_light(time: f64, seed: f64) -> f64 {
    0.5 + 0.24 * (time * 0.61 + seed).sin()
        + 0.15 * (time * 1.37 + seed * 2.31).sin()
        + 0.07 * (time * 4.13 + seed * 0.73).sin()
        + 0.04 * (time * 7.19 + seed * 1.63).sin()
}

// Silhouettes are traced in the embedded artwork's 1586x992 coordinate space.
// One cached alpha mask owns occlusion for stars, galaxies, and nebula alike.
fn sky_horizon(kind: ScreensaverKind) -> &'static [(f64, f64)] {
    match kind {
        ScreensaverKind::OutpostTide => &[
            (0., 167.),
            (45., 177.),
            (120., 179.),
            (184., 194.),
            (235., 203.),
            (249., 218.),
            (281., 230.),
            (297., 248.),
            (336., 251.),
            (354., 262.),
            (370., 280.),
            (400., 288.),
            (478., 296.),
            (500., 312.),
            (530., 324.),
            (580., 327.),
            (620., 325.),
            (660., 329.),
            (710., 330.),
            (760., 335.),
            (820., 330.),
            (850., 330.),
            (890., 347.),
            (940., 349.),
            (982., 361.),
            (1030., 369.),
            (1080., 364.),
            (1140., 359.),
            (1200., 354.),
            (1240., 362.),
            (1290., 350.),
            (1340., 341.),
            (1400., 323.),
            (1450., 316.),
            (1500., 320.),
            (1540., 323.),
            (1586., 328.),
        ],
        ScreensaverKind::OutpostAurora => &[
            (0., 446.),
            (100., 447.),
            (200., 445.),
            (280., 444.),
            (334., 438.),
            (360., 445.),
            (396., 435.),
            (423., 444.),
            (440., 438.),
            (461., 423.),
            (481., 420.),
            (502., 429.),
            (521., 414.),
            (535., 425.),
            (557., 440.),
            (600., 450.),
            (642., 438.),
            (670., 427.),
            (691., 408.),
            (704., 407.),
            (716., 420.),
            (741., 427.),
            (762., 439.),
            (803., 418.),
            (835., 425.),
            (860., 413.),
            (883., 412.),
            (906., 399.),
            (927., 387.),
            (943., 395.),
            (966., 385.),
            (988., 405.),
            (1012., 391.),
            (1034., 398.),
            (1052., 382.),
            (1073., 359.),
            (1085., 375.),
            (1096., 369.),
            (1112., 384.),
            (1128., 384.),
            (1145., 404.),
            (1167., 418.),
            (1190., 423.),
            (1215., 435.),
            (1240., 439.),
            (1270., 437.),
            (1300., 443.),
            (1325., 438.),
            (1355., 451.),
            (1390., 455.),
            (1430., 468.),
            (1460., 464.),
            (1495., 462.),
            (1520., 456.),
            (1550., 452.),
            (1586., 448.),
        ],
        ScreensaverKind::OutpostDrift => &[
            (0., 582.),
            (50., 561.),
            (100., 544.),
            (150., 539.),
            (200., 519.),
            (240., 520.),
            (300., 537.),
            (350., 566.),
            (400., 550.),
            (450., 520.),
            (500., 493.),
            (530., 485.),
            (570., 487.),
            (620., 484.),
            (665., 477.),
            (690., 462.),
            (725., 451.),
            (765., 454.),
            (810., 441.),
            (850., 428.),
            (880., 412.),
            (910., 390.),
            (945., 379.),
            (980., 359.),
            (1020., 321.),
            (1050., 300.),
            (1080., 289.),
            (1115., 284.),
            (1150., 285.),
            (1190., 273.),
            (1230., 261.),
            (1277., 236.),
            (1320., 243.),
            (1370., 239.),
            (1420., 240.),
            (1470., 229.),
            (1510., 216.),
            (1540., 214.),
            (1586., 222.),
        ],
        ScreensaverKind::OutpostRelay => &[
            (0., 990.),
            (160., 915.),
            (320., 823.),
            (480., 731.),
            (640., 649.),
            (800., 575.),
            (960., 511.),
            (1120., 457.),
            (1280., 413.),
            (1440., 378.),
            (1586., 357.),
        ],
        _ => &[(0., 0.), (1586., 0.)],
    }
}

fn horizon_at(kind: ScreensaverKind, x: f64) -> f64 {
    let points = sky_horizon(kind);
    let pair = points
        .windows(2)
        .find(|p| x <= p[1].0)
        .unwrap_or(&points[points.len() - 2..]);
    pair[0].1
        + (pair[1].1 - pair[0].1) * ((x - pair[0].0) / (pair[1].0 - pair[0].0)).clamp(0.0, 1.0)
}

fn inside_silhouette(x: f64, y: f64, polygon: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &point in polygon {
        if (point.1 > y) != (previous.1 > y)
            && x < (previous.0 - point.0) * (y - point.1) / (previous.1 - point.1) + point.0
        {
            inside = !inside;
        }
        previous = point;
    }
    inside
}

fn sky_visibility(kind: ScreensaverKind, x: f64, y: f64) -> f64 {
    let horizon = horizon_at(kind, x);
    if y >= horizon {
        return 0.0;
    }
    if kind == ScreensaverKind::OutpostDrift {
        // The dark hemispheres occlude stars too, not just the lit crescents.
        for (cx, cy, radius) in [(444.0, 420.0, 286.0), (651.0, 106.0, 36.0)] {
            if (x - cx).hypot(y - cy) <= radius {
                return 0.0;
            }
        }
        for (cx, top) in [(637.0, 430.0), (1390.0, 174.0)] {
            if (x - cx).abs() < 3.0 && y > top {
                return 0.0;
            }
        }
    }
    if kind == ScreensaverKind::OutpostRelay {
        let structures: &[&[(f64, f64)]] = &[
            &[
                (0., 0.),
                (36., 0.),
                (68., 105.),
                (94., 220.),
                (116., 326.),
                (88., 320.),
                (56., 214.),
                (25., 130.),
                (0., 73.),
            ],
            &[
                (0., 274.),
                (80., 308.),
                (163., 358.),
                (230., 411.),
                (285., 466.),
                (331., 526.),
                (375., 607.),
                (339., 615.),
                (292., 535.),
                (247., 476.),
                (187., 421.),
                (117., 377.),
                (42., 348.),
                (0., 337.),
            ],
            &[
                (0., 581.),
                (290., 564.),
                (456., 548.),
                (640., 533.),
                (736., 519.),
                (752., 531.),
                (637., 550.),
                (541., 577.),
                (500., 637.),
                (456., 676.),
                (400., 731.),
                (340., 848.),
                (300., 992.),
                (0., 992.),
            ],
            &[
                (455., 551.),
                (469., 527.),
                (487., 508.),
                (509., 497.),
                (533., 493.),
                (558., 499.),
                (580., 513.),
                (597., 535.),
                (602., 548.),
                (592., 549.),
                (582., 529.),
                (564., 512.),
                (543., 503.),
                (520., 502.),
                (497., 514.),
                (480., 532.),
                (466., 551.),
            ],
            &[
                (629., 505.),
                (692., 496.),
                (704., 485.),
                (721., 482.),
                (727., 429.),
                (732., 332.),
                (736., 332.),
                (742., 445.),
                (747., 482.),
                (773., 485.),
                (782., 495.),
                (844., 505.),
                (795., 515.),
                (753., 521.),
                (743., 576.),
                (736., 641.),
                (728., 570.),
                (723., 522.),
                (678., 516.),
            ],
        ];
        if structures
            .iter()
            .any(|polygon| inside_silhouette(x, y, polygon))
        {
            return 0.0;
        }
    }
    // Atmosphere grows denser toward the actual skyline, without an artificial
    // horizontal cutoff. Open space remains clear right up to the planet limb.
    let depth = (horizon - y).max(0.0);
    if kind == ScreensaverKind::OutpostRelay {
        (depth / 3.0).min(1.0)
    } else {
        0.12 + 0.88 * (depth / 180.0).min(1.0)
    }
}

fn load_sky_mask(kind: ScreensaverKind, bytes: &[u8]) -> Result<cairo::ImageSurface, cairo::Error> {
    let image = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(bytes))
        .map_err(|_| cairo::Error::ReadError)?;
    let mut mask = cairo::ImageSurface::create(cairo::Format::A8, image.width(), image.height())?;
    let stride = mask.stride() as usize;
    {
        let mut target = mask.data().map_err(|_| cairo::Error::ReadError)?;
        image
            .with_data(|source| {
                for y in 0..image.height() as usize {
                    for x in 0..image.width() as usize {
                        let offset = y * image.stride() as usize + x * 4;
                        let pixel =
                            u32::from_ne_bytes(source[offset..offset + 4].try_into().unwrap());
                        let r = ((pixel >> 16) & 255) as f64 / 255.0;
                        let g = ((pixel >> 8) & 255) as f64 / 255.0;
                        let b = (pixel & 255) as f64 / 255.0;
                        let mut visibility = sky_visibility(kind, x as f64, y as f64);
                        if kind != ScreensaverKind::OutpostRelay {
                            // Existing luminous haze/aurora washes out distant stars.
                            visibility *= (1.0 - g.max(r).max(b) * 2.4).clamp(0.08, 1.0);
                        }
                        let alpha = (visibility * 255.0).round() as u8;
                        target[y * stride + x] = alpha;
                    }
                }
            })
            .map_err(|_| cairo::Error::ReadError)?;
    }
    mask.mark_dirty();
    Ok(mask)
}

// Cached multiscale gas density: domain-warped filaments and dark dust lanes,
// rather than a collection of circular glow sprites.
fn nebula_noise(x: f64, y: f64) -> f64 {
    let ix = x.floor();
    let iy = y.floor();
    let sx = x.fract() * x.fract() * (3.0 - 2.0 * x.fract());
    let sy = y.fract() * y.fract() * (3.0 - 2.0 * y.fract());
    let hash = |a: f64, b: f64| ((a * 127.1 + b * 311.7).sin() * 43758.5453).fract().abs();
    let top = hash(ix, iy) * (1.0 - sx) + hash(ix + 1.0, iy) * sx;
    let bottom = hash(ix, iy + 1.0) * (1.0 - sx) + hash(ix + 1.0, iy + 1.0) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn nebula_detail(x: f64, y: f64) -> f64 {
    let mut value = 0.0;
    let mut frequency = 1.0;
    let mut weight = 0.52;
    for _ in 0..6 {
        value += nebula_noise(x * frequency + 19.0, y * frequency + 37.0) * weight;
        frequency *= 2.03;
        weight *= 0.48;
    }
    value
}

fn build_relay_nebula() -> Result<cairo::ImageSurface, cairo::Error> {
    let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 640, 256)?;
    let stride = image.stride() as usize;
    {
        let mut pixels = image.data().map_err(|_| cairo::Error::ReadError)?;
        for y in 0..256 {
            for x in 0..640 {
                let u = x as f64 / 640.0;
                let v = y as f64 / 256.0;
                let warp = nebula_detail(u * 4.0, v * 3.0);
                let gas = nebula_detail(u * 9.0 + warp * 3.0, v * 5.0 + warp * 2.0);
                let ridge = (v - 0.52 - (u * 9.0).sin() * 0.13 - (warp - 0.5) * 0.35) / 0.29;
                let envelope = (-ridge * ridge * 2.0).exp()
                    * (u * std::f64::consts::PI).sin().powi(2)
                    * (v * std::f64::consts::PI).sin().powi(2);
                let dust = nebula_detail(u * 12.0 + 53.0, v * 8.0 + 23.0);
                let density = ((gas - 0.25) * 2.6).clamp(0.0, 1.0)
                    * (1.0 - ((dust - 0.48) * 4.0).clamp(0.0, 0.85));
                let alpha = (envelope * density * 0.88).clamp(0.0, 1.0);
                let heat = ((gas - 0.40) * 3.0).clamp(0.0, 1.0);
                let r = ((0.22 + heat * 0.38) * alpha * 255.0) as u32;
                let g = ((0.38 + heat * 0.24) * alpha * 255.0) as u32;
                let b = ((0.48 + heat * 0.24) * alpha * 255.0) as u32;
                let a = (alpha * 255.0) as u32;
                let offset = y * stride + x * 4;
                pixels[offset..offset + 4]
                    .copy_from_slice(&((a << 24) | (r << 16) | (g << 8) | b).to_ne_bytes());
            }
        }
    }
    image.mark_dirty();
    Ok(image)
}

fn draw_relay_nebula(context: &cairo::Context, time: f64) -> Result<(), cairo::Error> {
    thread_local! { static CLOUD: Result<cairo::ImageSurface,cairo::Error> = build_relay_nebula(); }
    CLOUD.with(|cloud| {
        let cloud = cloud.as_ref().map_err(|error| *error)?;
        context.save()?;
        context.translate(650.0, 15.0);
        context.scale(1.30, 1.10);
        context.set_source_surface(cloud, 0.0, 0.0)?;
        context.source().set_filter(cairo::Filter::Bilinear);
        context.paint_with_alpha(0.9 + 0.08 * (time * 0.11).sin())?;
        // Illumination drifts through the textured gas itself. No round blobs.
        let light = cairo::LinearGradient::new(0.0, 0.0, 640.0, 100.0);
        for step in 0..=32 {
            let u = f64::from(step) / 32.0;
            let shade = 0.16 + 0.14 * (u * 18.0 - time * 0.28).sin();
            light.add_color_stop_rgba(u, 0.0, 0.0, 0.0, shade);
        }
        context.set_source(&light)?;
        context.mask_surface(cloud, 0.0, 0.0)?;
        context.restore()
    })
}

fn star_dynamics(time: f64, seed: f64, magnitude: f64) -> (f64, f64) {
    let phase = seed * 2.13;
    let pulse = 0.5
        + 0.5 * (time * (1.4 + magnitude * 1.6) + phase + 0.35 * (time * 0.43 + seed).sin()).sin();
    let shimmer = 0.85 + 0.15 * (time * 4.7 + seed * 1.31).sin();
    let flare = if (seed as u32).is_multiple_of(7) {
        (0.5 + 0.5 * (time * 0.67 + seed * 0.91).sin()).powi(10)
    } else {
        0.0
    };
    let brightness = ((0.22 + 0.76 * magnitude.powi(3)) * (0.06 + 0.94 * pulse) * shimmer
        + flare * 0.65)
        .min(1.0);
    (brightness, flare)
}

fn draw_celestial_sky(
    context: &cairo::Context,
    width: f64,
    height: f64,
    kind: ScreensaverKind,
    time: f64,
) -> Result<(), cairo::Error> {
    thread_local! {
        static MASKS: Result<[cairo::ImageSurface;4], cairo::Error> = (|| Ok([
            load_sky_mask(ScreensaverKind::OutpostDrift, include_bytes!("../../../design/backgrounds/outpost-survey-scene.png"))?,
            load_sky_mask(ScreensaverKind::OutpostTide, include_bytes!("../../../design/backgrounds/outpost-tide-scene.png"))?,
            load_sky_mask(ScreensaverKind::OutpostAurora, include_bytes!("../../../design/backgrounds/outpost-aurora-scene.png"))?,
            load_sky_mask(ScreensaverKind::OutpostRelay, include_bytes!("../../../design/backgrounds/outpost-relay-scene.png"))?,
        ]))();
    }
    let index = match kind {
        ScreensaverKind::OutpostDrift => 0,
        ScreensaverKind::OutpostTide => 1,
        ScreensaverKind::OutpostAurora => 2,
        ScreensaverKind::OutpostRelay => 3,
        _ => return Ok(()),
    };
    context.save()?;
    context.scale(width / 1586.0, height / 992.0);
    let sky_height = sky_horizon(kind)
        .iter()
        .map(|p| p.1)
        .fold(0.0_f64, f64::max);
    context.rectangle(0.0, 0.0, 1586.0, sky_height);
    context.clip();
    context.push_group();
    let sky_x = |u: f64| u * 1586.0;
    let sky_y = |v: f64| v * 400.0;
    if kind == ScreensaverKind::OutpostRelay {
        draw_relay_nebula(context, time)?;
    }
    let count = if kind == ScreensaverKind::OutpostRelay {
        2000
    } else {
        1300
    };
    for star in 0..count {
        let seed = f64::from(star);
        let u = ((seed * 127.1 + 311.7).sin() * 43_758.545_3).fract().abs();
        let v = ((seed * 269.5 + 183.3).sin() * 43_758.545_3).fract().abs();
        let x = u * 1586.0;
        let y = v * 992.0;
        if sky_visibility(kind, x, y) == 0.0 {
            continue;
        }
        let magnitude = ((seed * 74.7 + 92.1).sin() * 19_641.351).fract().abs();
        let (alpha, flare) = star_dynamics(time, seed, magnitude);
        if flare > 0.05 {
            let glow = cairo::RadialGradient::new(x, y, 0.0, x, y, 4.5);
            glow.add_color_stop_rgba(0.0, 0.82, 0.90, 1.0, flare * 0.38);
            glow.add_color_stop_rgba(1.0, 0.60, 0.76, 1.0, 0.0);
            context.set_source(&glow)?;
            context.arc(x, y, 4.5, 0.0, std::f64::consts::TAU);
            context.fill()?;
        }
        context.set_source_rgba(
            0.82 + 0.16 * magnitude,
            0.86 + 0.12 * magnitude,
            0.94,
            alpha,
        );
        context.arc(
            x,
            y,
            0.50 + magnitude.powi(4) * 0.65 + alpha * 0.35 + flare * 0.45,
            0.0,
            std::f64::consts::TAU,
        );
        context.fill()?;
    }
    for (index, (u, v)) in [(0.25, 0.42), (0.80, 0.70)].into_iter().enumerate() {
        context.save()?;
        context.translate(sky_x(u), sky_y(v));
        context.rotate(0.6 + index as f64 * 1.8);
        context.scale(1.0, 0.42);
        // Distant galaxies read as unresolved soft light, not spiral symbols.
        context.rotate(time * 0.003 + index as f64);
        for (radius, alpha) in [(22.0, 0.055), (8.0, 0.10)] {
            let glow = cairo::RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, radius);
            glow.add_color_stop_rgba(0.0, 0.78, 0.79, 0.76, alpha);
            glow.add_color_stop_rgba(1.0, 0.50, 0.62, 0.72, 0.0);
            context.set_source(&glow)?;
            context.arc(0.0, 0.0, radius, 0.0, std::f64::consts::TAU);
            context.fill()?;
        }
        context.restore()?;
    }
    context.pop_group_to_source()?;
    MASKS.with(|masks| {
        let masks = masks.as_ref().map_err(|error| *error)?;
        context.mask_surface(&masks[index], 0.0, 0.0)
    })?;
    context.restore()?;
    Ok(())
}

struct ScenicArtwork {
    image: cairo::ImageSurface,
    light_mask: cairo::ImageSurface,
}

impl ScenicArtwork {
    fn load(bytes: &[u8]) -> Result<Self, cairo::Error> {
        let image = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(bytes))
            .map_err(|_| cairo::Error::ReadError)?;
        let mut light_mask =
            cairo::ImageSurface::create(cairo::Format::ARgb32, image.width(), image.height())?;
        let mask_stride = light_mask.stride() as usize;
        {
            let mut target = light_mask.data().map_err(|_| cairo::Error::ReadError)?;
            image
                .with_data(|source| {
                    for y in 0..image.height() as usize {
                        for x in 0..image.width() as usize {
                            let offset = y * image.stride() as usize + x * 4;
                            let pixel =
                                u32::from_ne_bytes(source[offset..offset + 4].try_into().unwrap());
                            let r = ((pixel >> 16) & 255) as f64;
                            let g = ((pixel >> 8) & 255) as f64;
                            let b = (pixel & 255) as f64;
                            // Feathered masks follow actual amber lamps/reflections and
                            // teal atmospheric light, not estimated drawn replacements.
                            let amber = ((r - 95.0) / 90.0).clamp(0.0, 1.0)
                                * ((r - g - 15.0) / 35.0).clamp(0.0, 1.0);
                            let teal = ((g - r - 12.0) / 35.0).clamp(0.0, 1.0)
                                * ((g - 40.0) / 80.0).clamp(0.0, 1.0)
                                * ((g - b + 20.0) / 40.0).clamp(0.0, 1.0);
                            let alpha = (255.0 * amber.max(teal)) as u32;
                            let dest = y * mask_stride + x * 4;
                            target[dest..dest + 4].copy_from_slice(&(alpha << 24).to_ne_bytes());
                        }
                    }
                })
                .map_err(|_| cairo::Error::ReadError)?;
        }
        light_mask.mark_dirty();
        Ok(Self { image, light_mask })
    }
}

fn draw_scenic_outpost(
    context: &cairo::Context,
    width: f64,
    height: f64,
    kind: ScreensaverKind,
    elapsed: Duration,
    reduced_motion: bool,
) -> Result<(), cairo::Error> {
    thread_local! {
        static ART: Result<[ScenicArtwork; 3], cairo::Error> = (|| Ok([
            ScenicArtwork::load(include_bytes!("../../../design/backgrounds/outpost-tide-scene.png"))?,
            ScenicArtwork::load(include_bytes!("../../../design/backgrounds/outpost-aurora-scene.png"))?,
            ScenicArtwork::load(include_bytes!("../../../design/backgrounds/outpost-relay-scene.png"))?,
        ]))();
    }
    let index = match kind {
        ScreensaverKind::OutpostTide => 0,
        ScreensaverKind::OutpostAurora => 1,
        ScreensaverKind::OutpostRelay => 2,
        _ => return Ok(()),
    };
    ART.with(|art| {
        let art = &art.as_ref().map_err(|error| *error)?[index];
        let time = if reduced_motion {
            0.0
        } else {
            elapsed.as_secs_f64()
        };
        let iw = f64::from(art.image.width());
        let ih = f64::from(art.image.height());
        let zoom = if reduced_motion {
            1.0
        } else {
            1.12 + (time * 0.04).sin() * 0.06
        };
        let scale = (width / iw).max(height / ih) * zoom;
        let x = -(iw * scale - width).max(0.0) * (0.5 + (time * 0.055).sin() * 0.42);
        let y = -(ih * scale - height).max(0.0) * (0.5 + (time * 0.043).sin() * 0.4);
        context.save()?;
        context.rectangle(0.0, 0.0, width, height);
        context.clip();
        context.translate(x, y);
        context.scale(scale, scale);
        context.set_source_surface(&art.image, 0.0, 0.0)?;
        context.source().set_filter(cairo::Filter::Bilinear);
        context.paint()?;
        if !reduced_motion {
            draw_scenic_liveness(context, art, kind, time)?;
        }
        context.restore()?;
        Ok(())
    })
}

fn aurora_fog_envelope(time: f64) -> f64 {
    let phase = (time + 24.0) % 110.0;
    let smooth = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    if phase < 40.0 {
        smooth(phase / 40.0)
    } else if phase < 65.0 {
        1.0
    } else if phase < 95.0 {
        1.0 - smooth((phase - 65.0) / 30.0)
    } else {
        0.0
    }
}

fn build_valley_fog() -> Result<cairo::ImageSurface, cairo::Error> {
    let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 640, 192)?;
    let stride = image.stride() as usize;
    {
        let mut data = image.data().map_err(|_| cairo::Error::ReadError)?;
        for y in 0..192 {
            for x in 0..640 {
                let u = x as f64 / 640.0;
                let v = y as f64 / 191.0;
                // Domain-warped turbulent patches, with no constant-density
                // floor or repeating horizontal bands. Large holes remain open.
                let sample = |u: f64| {
                    let warp_x = nebula_detail(u * 3.1 + 17.0, v * 2.7 + 61.0);
                    let warp_y = nebula_detail(u * 2.3 + 83.0, v * 3.4 + 29.0);
                    let broad =
                        nebula_detail(u * 5.2 + warp_x * 2.5 + 11.0, v * 3.8 + warp_y * 1.8 + 43.0);
                    let fine = nebula_detail(
                        u * 19.0 + warp_y * 3.0 + 31.0,
                        v * 11.0 + warp_x * 2.0 + 7.0,
                    );
                    broad * 0.78 + fine * 0.22
                };
                let cloud = sample(u) * (1.0 - u) + sample(u - 1.0) * u;
                let density = ((cloud - 0.29) / 0.34).clamp(0.0, 1.0);
                let density = density * density * (3.0 - 2.0 * density);
                let edge = (v * std::f64::consts::PI).sin().powf(0.7);
                let alpha = (edge * density * 0.94).clamp(0.0, 0.94);
                let a = (alpha * 255.0) as u32;
                let r = (alpha * (170.0 + density * 30.0)) as u32;
                let g = (alpha * (188.0 + density * 24.0)) as u32;
                let b = (alpha * (199.0 + density * 20.0)) as u32;
                let offset = y * stride + x * 4;
                data[offset..offset + 4]
                    .copy_from_slice(&((a << 24) | (r << 16) | (g << 8) | b).to_ne_bytes());
            }
        }
    }
    image.mark_dirty();
    Ok(image)
}

fn build_valley_fog_mask() -> Result<cairo::ImageSurface, cairo::Error> {
    let mut image = cairo::ImageSurface::create(cairo::Format::A8, 1586, 992)?;
    let stride = image.stride() as usize;
    {
        let mut data = image.data().map_err(|_| cairo::Error::ReadError)?;
        for x in 0..1586 {
            let top = horizon_at(ScreensaverKind::OutpostAurora, x as f64) + 30.0;
            for y in 0..992 {
                let upper = ((y as f64 - top) / 65.0).clamp(0.0, 1.0);
                let upper = upper * upper * (3.0 - 2.0 * upper);
                let lower = ((514.0 + x as f64 * 8.0 / 34.0 - y as f64) / 36.0).clamp(0.0, 1.0);
                let lower = lower * lower * (3.0 - 2.0 * lower);
                data[y * stride + x] = (255.0 * upper * lower) as u8;
            }
        }
    }
    image.mark_dirty();
    Ok(image)
}

fn draw_aurora_valley_fog(context: &cairo::Context, time: f64) -> Result<(), cairo::Error> {
    let density = aurora_fog_envelope(time);
    if density == 0.0 {
        return Ok(());
    }
    thread_local! {
        static FOG: Result<cairo::ImageSurface,cairo::Error> = build_valley_fog();
        static MASK: Result<cairo::ImageSurface,cairo::Error> = build_valley_fog_mask();
    }
    FOG.with(|fog| {
        let fog = fog.as_ref().map_err(|error| *error)?;
        context.save()?;
        // The near ridge blocks the valley fog. Distant lower slopes can be
        // submerged, while peaks and the aurora remain clear.
        context.move_to(0.0, sky_horizon(ScreensaverKind::OutpostAurora)[0].1 + 30.0);
        for &(x, y) in sky_horizon(ScreensaverKind::OutpostAurora) {
            context.line_to(x, y + 30.0);
        }
        for (x, y) in [
            (1586., 840.),
            (1300., 800.),
            (1100., 757.),
            (900., 716.),
            (700., 667.),
            (500., 622.),
            (300., 578.),
            (150., 550.),
            (0., 518.),
        ] {
            context.line_to(x, y);
        }
        context.close_path();
        context.clip();
        context.push_group();
        for layer in 0..2 {
            context.save()?;
            let seed = f64::from(layer);
            let drift = time * (2.5 + seed * 1.2) + seed * 570.0;
            context.translate(
                -drift,
                380.0 + seed * 55.0 + (time * 0.045 + seed).sin() * 8.0,
            );
            context.scale(2.2, 1.45 + seed * 0.25);
            context.set_source_surface(fog, 0.0, 0.0)?;
            context.source().set_extend(cairo::Extend::Repeat);
            context.source().set_filter(cairo::Filter::Bilinear);
            context.rectangle(drift / 2.2, 0.0, 1586.0 / 2.2, 192.0);
            context.clip();
            context.paint_with_alpha(density * (1.0 - seed * 0.10))?;
            context.restore()?;
        }
        context.pop_group_to_source()?;
        // Both mountain and near-ridge boundaries dissolve into the fog.
        MASK.with(|mask| {
            let mask = mask.as_ref().map_err(|error| *error)?;
            context.mask_surface(mask, 0.0, 0.0)
        })?;
        context.restore()
    })
}

fn build_tide_fog_mask() -> Result<cairo::ImageSurface, cairo::Error> {
    let mut mask = cairo::ImageSurface::create(cairo::Format::A8, 1586, 992)?;
    let stride = mask.stride() as usize;
    let interpolate = |x: f64, points: &[(f64, f64)]| {
        let pair = points.windows(2).find(|pair| x <= pair[1].0).unwrap();
        pair[0].1 + (pair[1].1 - pair[0].1) * (x - pair[0].0) / (pair[1].0 - pair[0].0)
    };
    {
        let mut data = mask.data().map_err(|_| cairo::Error::ReadError)?;
        for x in 0..1586 {
            let top = interpolate(
                x as f64,
                &[(0., 325.), (400., 350.), (900., 385.), (1586., 365.)],
            );
            let bottom = interpolate(
                x as f64,
                &[
                    (0., 680.),
                    (100., 692.),
                    (200., 710.),
                    (300., 720.),
                    (400., 729.),
                    (500., 736.),
                    (600., 742.),
                    (700., 745.),
                    (800., 754.),
                    (900., 766.),
                    (1000., 786.),
                    (1060., 810.),
                    (1120., 825.),
                    (1200., 844.),
                    (1300., 865.),
                    (1400., 886.),
                    (1500., 908.),
                    (1586., 925.),
                ],
            );
            for y in 0..992 {
                let upper = ((y as f64 - top) / 35.0).clamp(0.0, 1.0);
                let lower = ((bottom - y as f64) / 10.0).clamp(0.0, 1.0);
                data[y * stride + x] = (255.0
                    * upper
                    * upper
                    * (3.0 - 2.0 * upper)
                    * lower
                    * lower
                    * (3.0 - 2.0 * lower)) as u8;
            }
        }
    }
    mask.mark_dirty();
    Ok(mask)
}

fn draw_tide_fog(context: &cairo::Context, time: f64) -> Result<(), cairo::Error> {
    thread_local! { static FOG: Result<cairo::ImageSurface,cairo::Error> = build_valley_fog(); }
    thread_local! { static MASK: Result<cairo::ImageSurface,cairo::Error> = build_tide_fog_mask(); }
    FOG.with(|fog| {
        let fog = fog.as_ref().map_err(|error| *error)?;
        context.save()?;
        // Let the banks spread over the water to the near road. The cached
        // feathered shoreline mask protects the foreground beyond that road.
        context.rectangle(0.0, 0.0, 1586.0, 992.0);
        context.clip();
        context.push_group();
        for layer in 0..2 {
            let seed = f64::from(layer);
            let drift = time * (2.5 + seed * 1.2) + seed * 570.0;
            context.save()?;
            context.translate(-drift, 325.0 + seed * 35.0);
            context.scale(2.2, 3.2);
            context.set_source_surface(fog, 0.0, 0.0)?;
            context.source().set_extend(cairo::Extend::Repeat);
            context.source().set_filter(cairo::Filter::Bilinear);
            context.rectangle(drift / 2.2, 0.0, 1586.0 / 2.2, 192.0);
            context.clip();
            context.paint_with_alpha(aurora_fog_envelope(time) * (0.16 - seed * 0.04))?;
            context.restore()?;
        }
        context.pop_group_to_source()?;
        MASK.with(|mask| context.mask_surface(mask.as_ref().map_err(|error| *error)?, 0.0, 0.0))?;
        context.restore()
    })
}

type RelayLightPixels = Vec<Vec<(i32, i32)>>;

fn relay_light_pixels(image: &cairo::ImageSurface) -> Result<RelayLightPixels, cairo::Error> {
    // Existing amber windows, deck lights, and mast lamps in artwork coordinates.
    let regions = [
        (80, 540, 120, 600),
        (370, 525, 402, 572),
        (140, 598, 208, 625),
        (364, 630, 470, 689),
        (710, 380, 750, 480),
        (630, 480, 815, 530),
        (360, 820, 390, 858),
        (299, 932, 342, 973),
    ];
    let mut groups = vec![Vec::new(); regions.len()];
    image
        .with_data(|data| {
            for (group, (left, top, right, bottom)) in regions.into_iter().enumerate() {
                for y in top..bottom {
                    for x in left..right {
                        let offset = (y * image.stride() + x * 4) as usize;
                        let pixel =
                            u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap());
                        let r = (pixel >> 16) & 255;
                        let g = (pixel >> 8) & 255;
                        let b = pixel & 255;
                        if r > 65 && g > 28 && r > g * 23 / 20 && g > b * 6 / 5 {
                            groups[group].push((x, y));
                        }
                    }
                }
            }
        })
        .map_err(|_| cairo::Error::ReadError)?;
    Ok(groups)
}

fn relay_light_dimming(time: f64, group: usize) -> f64 {
    let seed = group as f64;
    if group.is_multiple_of(3) {
        // Small uneven lamp flicker, never a synchronized strobe.
        0.04 + 0.88 * natural_light(time * 2.3, seed * 2.3)
    } else {
        let cycle = (time + seed * 3.7) % (6.0 + seed * 1.1);
        let off_duration = 2.0 + seed * 0.20;
        let off = (cycle / 0.45)
            .min((off_duration - cycle) / 0.45)
            .clamp(0.0, 1.0);
        0.96 * off + (1.0 - off) * 0.07 * natural_light(time, seed)
    }
}

fn draw_relay_ship_lights(context: &cairo::Context, time: f64) -> Result<(), cairo::Error> {
    thread_local! {
        static LIGHTS: Result<RelayLightPixels,cairo::Error> = (|| {
            let image = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
                include_bytes!("../../../design/backgrounds/outpost-relay-scene.png").as_slice()
            )).map_err(|_| cairo::Error::ReadError)?;
            relay_light_pixels(&image)
        })();
    }
    LIGHTS.with(|groups| {
        let groups = groups.as_ref().map_err(|error| *error)?;
        context.save()?;
        context.set_antialias(cairo::Antialias::None);
        for (group, pixels) in groups.iter().enumerate() {
            context.set_source_rgba(0.0, 0.0, 0.0, relay_light_dimming(time, group));
            for &(x, y) in pixels {
                context.rectangle(f64::from(x), f64::from(y), 1.0, 1.0);
            }
            context.fill()?;
        }
        context.restore()
    })
}

fn draw_scenic_liveness(
    context: &cairo::Context,
    art: &ScenicArtwork,
    kind: ScreensaverKind,
    time: f64,
) -> Result<(), cairo::Error> {
    let w = f64::from(art.image.width());
    let h = f64::from(art.image.height());
    if kind == ScreensaverKind::OutpostAurora {
        // Move the actual light curtains, not just their brightness. The sky
        // displacement fades out above the first mountain peaks.
        let fade = cairo::LinearGradient::new(0.0, h * 0.27, 0.0, h * 0.35);
        fade.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 1.0);
        fade.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.0);
        context.save()?;
        context.rectangle(0.0, 0.0, w, h * 0.35);
        context.clip();
        context.push_group();
        for column in 0..120 {
            let x = f64::from(column) * w / 120.0;
            let sway =
                (time * 0.24 + x * 0.006).sin() * 12.0 + (time * 0.13 + x * 0.014).sin() * 4.0;
            context.save()?;
            context.rectangle(x, 0.0, w / 120.0 + 0.1, h * 0.35);
            context.clip();
            context.set_source_surface(&art.image, 0.0, sway)?;
            context.source().set_filter(cairo::Filter::Bilinear);
            context.source().set_extend(cairo::Extend::Pad);
            context.paint()?;
            context.restore()?;
        }
        context.pop_group_to_source()?;
        context.mask(&fade)?;
        context.restore()?;
    }
    if kind == ScreensaverKind::OutpostTide {
        // Refract the actual reflections inside the water region; the
        // shoreline and land remain fixed.
        context.save()?;
        context.move_to(w * 0.72, h * 0.48);
        context.line_to(w, h * 0.48);
        context.line_to(w, h * 0.84);
        context.line_to(w * 0.75, h * 0.74);
        context.line_to(w * 0.70, h * 0.66);
        context.line_to(w * 0.52, h * 0.60);
        context.close_path();
        context.clip();
        for row in 0..90 {
            let y = h * 0.48 + f64::from(row) * 4.0;
            let shift = (time * 0.85 + y * 0.09).sin() * 4.0;
            context.save()?;
            context.rectangle(0.0, y, w, 4.0);
            context.clip();
            context.set_source_surface(&art.image, shift, 0.0)?;
            context.source().set_filter(cairo::Filter::Bilinear);
            context.paint_with_alpha(0.90)?;
            context.restore()?;
        }
        for wave in 0..12 {
            let seed = f64::from(wave);
            let travel = (time * 0.035 + seed / 12.0).fract();
            let y = h * (0.49 + travel * 0.29);
            let x = w * (0.84 + (seed * 2.4).sin() * 0.12);
            let length = 18.0 + travel * 42.0;
            let alpha = (travel * std::f64::consts::PI).sin() * 0.20;
            context.move_to(x - length, y);
            context.curve_to(
                x - length * 0.3,
                y - 1.5,
                x + length * 0.3,
                y + 1.5,
                x + length,
                y,
            );
            context.set_source_rgba(0.38, 0.64, 0.60, alpha);
            context.set_line_width(0.8);
            context.stroke()?;
        }
        context.restore()?;
    }
    draw_celestial_sky(context, w, h, kind, time)?;
    // Vary existing illuminated pixels with independent, smoothly irregular light.
    let light = cairo::LinearGradient::new(0.0, 0.0, w, h * 0.25);
    for step in 0..=96 {
        let u = f64::from(step) / 96.0;
        let dim = 0.06 + 0.44 * natural_light(time, u * 43.0);
        light.add_color_stop_rgba(u, 0.0, 0.0, 0.0, dim);
    }
    context.set_source(&light)?;
    context.mask_surface(&art.light_mask, 0.0, 0.0)?;
    if kind == ScreensaverKind::OutpostRelay {
        draw_relay_ship_lights(context, time)?;
    }
    if kind == ScreensaverKind::OutpostAurora {
        draw_aurora_valley_fog(context, time)?;
    } else if kind == ScreensaverKind::OutpostTide {
        draw_tide_fog(context, time)?;
    } else {
        // A small shuttle visibly departs the station, then the next one
        // arrives on the reverse route. Never more than one craft at a time.
        let cycle = ((time + 6.0) / 42.0).floor();
        let t = ((time + 6.0) % 42.0) / 36.0;
        if t < 1.0 {
            let outward = (cycle as u64).is_multiple_of(2);
            let travel = if outward { t } else { 1.0 - t };
            let x = w * (0.48 + travel * 0.44);
            let y = h * (0.48 - travel * 0.31);
            let alpha = (t * 12.0).min((1.0 - t) * 12.0).min(1.0);
            let size = 1.0 - travel * 0.45;
            context.save()?;
            context.translate(x, y);
            context.rotate(-0.41 + if outward { 0.0 } else { std::f64::consts::PI });
            context.scale(size, size);
            let exhaust = cairo::LinearGradient::new(-22.0, 0.0, -6.0, 0.0);
            exhaust.add_color_stop_rgba(0.0, 0.25, 0.75, 0.85, 0.0);
            exhaust.add_color_stop_rgba(1.0, 0.55, 0.90, 1.0, alpha * 0.65);
            context.set_source(&exhaust)?;
            context.move_to(-22.0, 0.0);
            context.line_to(-6.0, -1.7);
            context.line_to(-6.0, 1.7);
            context.close_path();
            context.fill()?;
            context.set_source_rgba(0.68, 0.76, 0.74, alpha);
            context.move_to(8.0, 0.0);
            context.line_to(-5.0, -2.3);
            context.line_to(-9.0, -5.0);
            context.line_to(-7.0, 0.0);
            context.line_to(-9.0, 5.0);
            context.line_to(-5.0, 2.3);
            context.close_path();
            context.fill()?;
            context.set_source_rgba(1.0, 0.65, 0.28, alpha);
            context.arc(1.5, 0.0, 1.2, 0.0, std::f64::consts::TAU);
            context.fill()?;
            context.restore()?;
        }
    }
    Ok(())
}

struct GridArtwork {
    image: cairo::ImageSurface,
    road_lights: Vec<(i32, i32)>,
    orbits: [Vec<(f64, f64)>; 2],
}

fn grid_orbit_paths(image: &cairo::ImageSurface) -> Result<[Vec<(f64, f64)>; 2], cairo::Error> {
    // These corridors are exclusively in sky. Sampling the line pixels keeps
    // the moving dots attached to the artwork instead of an approximate curve.
    let guides: [&[(i32, i32)]; 2] = [
        &[
            (440, 381),
            (500, 322),
            (600, 259),
            (734, 199),
            (850, 156),
            (1030, 104),
            (1200, 67),
            (1350, 46),
            (1460, 38),
            (1550, 37),
        ],
        &[
            (510, 427),
            (550, 368),
            (620, 307),
            (700, 267),
            (800, 237),
            (900, 224),
            (1000, 221),
            (1100, 229),
            (1200, 245),
        ],
    ];
    let mut paths = [Vec::new(), Vec::new()];
    image
        .with_data(|data| {
            for (ring, guide) in guides.into_iter().enumerate() {
                for segment in guide.windows(2) {
                    let (ax, ay) = segment[0];
                    let (bx, by) = segment[1];
                    for x in (ax..bx).step_by(3) {
                        let expected = f64::from(ay)
                            + f64::from(x - ax) / f64::from(bx - ax) * f64::from(by - ay);
                        let score = |y: i32| {
                            // Median along the arc rejects isolated stars that
                            // would otherwise pull a moving dot off its ring.
                            let mut samples = [0.0_f64; 9];
                            for (index, dx) in (-4..=4).enumerate() {
                                let sy = y
                                    + (f64::from(dx) * f64::from(by - ay) / f64::from(bx - ax))
                                        .round() as i32;
                                let offset = (sy * image.stride() + (x + dx) * 4) as usize;
                                let pixel = u32::from_ne_bytes(
                                    data[offset..offset + 4].try_into().unwrap(),
                                );
                                let r = ((pixel >> 16) & 255) as f64;
                                let g = ((pixel >> 8) & 255) as f64;
                                let b = (pixel & 255) as f64;
                                samples[index] = if ring == 0 { r - g } else { g.min(b) - r };
                            }
                            samples.sort_by(f64::total_cmp);
                            samples[4]
                        };
                        let center = expected.round() as i32;
                        let y = (center - 16..=center + 16)
                            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
                            .unwrap();
                        let peak = score(y).max(1.0);
                        let mut sum = 0.0;
                        let mut weight = 0.0;
                        for sample in y - 2..=y + 2 {
                            let w = (score(sample) - peak * 0.45).max(0.0);
                            sum += (f64::from(sample) + 0.5) * w;
                            weight += w;
                        }
                        paths[ring].push((
                            f64::from(x) + 0.5,
                            if weight > 0.0 { sum / weight } else { expected },
                        ));
                    }
                }
            }
        })
        .map_err(|_| cairo::Error::ReadError)?;
    Ok(paths)
}

fn grid_orbit_dot(path: &[(f64, f64)], time: f64, ring: usize) -> (f64, f64, f64) {
    let phase = (time / (105.0 + ring as f64 * 19.0) + 0.22 + ring as f64 * 0.39).fract();
    let position = phase * (path.len() - 1) as f64;
    let index = position.floor() as usize;
    let next = (index + 1).min(path.len() - 1);
    let t = position.fract();
    let (ax, ay) = path[index];
    let (bx, by) = path[next];
    (
        ax + (bx - ax) * t,
        ay + (by - ay) * t,
        (phase * 20.0).min((1.0 - phase) * 20.0).min(1.0),
    )
}

fn draw_grid_orbit_dots(
    context: &cairo::Context,
    paths: &[Vec<(f64, f64)>; 2],
    time: f64,
) -> Result<(), cairo::Error> {
    for (ring, path) in paths.iter().enumerate() {
        let (x, y, alpha) = grid_orbit_dot(path, time, ring);
        let (r, g, b) = if ring == 0 {
            (1.0, 0.76, 0.42)
        } else {
            (0.48, 0.93, 0.83)
        };
        let glow = cairo::RadialGradient::new(x, y, 0.0, x, y, 7.0);
        glow.add_color_stop_rgba(0.0, r, g, b, alpha * 0.6);
        glow.add_color_stop_rgba(1.0, r, g, b, 0.0);
        context.set_source(&glow)?;
        context.arc(x, y, 7.0, 0.0, std::f64::consts::TAU);
        context.fill()?;
        context.set_source_rgba(r, g, b, alpha);
        context.arc(x, y, 2.1, 0.0, std::f64::consts::TAU);
        context.fill()?;
    }
    Ok(())
}

fn draw_living_outpost(
    context: &cairo::Context,
    width: f64,
    height: f64,
    elapsed: Duration,
    reduced_motion: bool,
) -> Result<(), cairo::Error> {
    // Decode the approved artwork once per rendering thread, never per frame.
    // Settings thumbnails and full-output presentation use this same path.
    thread_local! {
        static SCENE: Result<GridArtwork, cairo::Error> =
            cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
                include_bytes!("../../../design/backgrounds/outpost-survey-scene.png").as_slice()
            )).map_err(|_| cairo::Error::ReadError).and_then(|scene| {
                let road_lights = outpost_road_light_pixels(&scene)?;
                let orbits = grid_orbit_paths(&scene)?;
                Ok(GridArtwork { image: scene, road_lights, orbits })
            });
    }
    SCENE.with(|scene| {
        let art = scene.as_ref().map_err(|error| *error)?;
        let scene = &art.image;
        let road_lights = &art.road_lights;
        let time = if reduced_motion {
            0.0
        } else {
            elapsed.as_secs_f64()
        };
        let image_width = f64::from(scene.width());
        let image_height = f64::from(scene.height());
        // Keep enough overscan for immediately visible, continuous camera
        // travel. Different pan/zoom periods avoid a shared stationary endpoint.
        let zoom = if reduced_motion {
            1.0
        } else {
            1.12 + (time * 0.04).sin() * 0.06
        };
        let scale = (width / image_width).max(height / image_height) * zoom;
        let extra_x = (image_width * scale - width).max(0.0);
        let extra_y = (image_height * scale - height).max(0.0);
        let x = -extra_x * (0.5 + (time * 0.055).sin() * 0.42);
        let y = -extra_y * (0.5 + (time * 0.043).sin() * 0.40);
        context.save()?;
        context.rectangle(0.0, 0.0, width, height);
        context.clip();
        context.translate(x, y);
        context.scale(scale, scale);
        context.set_source_surface(scene, 0.0, 0.0)?;
        context.source().set_filter(cairo::Filter::Bilinear);
        context.paint()?;
        if !reduced_motion {
            draw_celestial_sky(
                context,
                image_width,
                image_height,
                ScreensaverKind::OutpostDrift,
                time,
            )?;
            draw_grid_orbit_dots(context, &art.orbits, time)?;
            draw_outpost_road_twinkle(context, road_lights, time)?;
            draw_outpost_traffic(context, image_width, image_height, time)?;
            // Lighting and particles live in artwork coordinates, so they stay
            // attached to the pictured stations throughout camera travel.
            for (index, (u, v)) in [
                (0.160, 0.782),
                (0.402, 0.492),
                (0.732, 0.531),
                (0.876, 0.247),
            ]
            .into_iter()
            .enumerate()
            {
                let cx = image_width * u;
                let cy = image_height * v;
                let phase = time * 0.9 + index as f64 * 1.7;
                let pulse = natural_light(time, index as f64 * 2.7);
                let radius = image_height * (0.035 + pulse * 0.018);
                let glow = cairo::RadialGradient::new(cx, cy, 0.0, cx, cy, radius);
                glow.add_color_stop_rgba(0.0, 1.0, 0.68, 0.28, 0.15 + pulse * 0.45);
                glow.add_color_stop_rgba(0.2, 1.0, 0.44, 0.10, pulse * 0.16);
                glow.add_color_stop_rgba(1.0, 1.0, 0.35, 0.08, 0.0);
                context.set_source(&glow)?;
                context.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
                context.fill()?;
                for spark in 0..3 {
                    let travel =
                        (time * 0.14 + f64::from(spark) / 3.0 + index as f64 * 0.19).fract();
                    let alpha = (std::f64::consts::PI * travel).sin() * 0.8;
                    context.arc(
                        cx + (phase + f64::from(spark)).sin() * 2.0,
                        cy - travel * image_height * 0.095,
                        1.2,
                        0.0,
                        std::f64::consts::TAU,
                    );
                    context.set_source_rgba(1.0, 0.78, 0.43, alpha);
                    context.fill()?;
                }
            }
            let cx = image_width * (0.58 + (time * 0.06).sin() * 0.20);
            let cy = image_height * 0.60;
            let radius = image_height * 0.32;
            let light = cairo::RadialGradient::new(cx, cy, 0.0, cx, cy, radius);
            light.add_color_stop_rgba(0.0, 0.85, 0.47, 0.17, 0.045 + (time * 0.23).sin() * 0.025);
            light.add_color_stop_rgba(1.0, 0.85, 0.47, 0.17, 0.0);
            context.set_source(&light)?;
            context.arc(cx, cy, radius, 0.0, std::f64::consts::TAU);
            context.fill()?;
        }
        context.restore()?;
        Ok(())
    })
}
// Sample only existing amber pixels near the two dotted roads. Coordinates
// describe sampling corridors in the approved 1586x992 artwork, not new geometry.
fn outpost_road_light_pixels(scene: &cairo::ImageSurface) -> Result<Vec<(i32, i32)>, cairo::Error> {
    let roads: [&[(f64, f64)]; 2] = [
        &[
            (272.0, 766.0),
            (328.0, 755.0),
            (372.0, 728.0),
            (412.0, 709.0),
            (463.0, 696.0),
            (548.0, 679.0),
            (592.0, 667.0),
            (622.0, 655.0),
            (673.0, 628.0),
            (720.0, 609.0),
            (753.0, 598.0),
            (792.0, 579.0),
            (799.0, 565.0),
            (792.0, 553.0),
            (766.0, 540.0),
            (712.0, 529.0),
            (682.0, 524.0),
            (651.0, 517.0),
            (641.0, 509.0),
            (644.0, 503.0),
        ],
        &[
            (1382.0, 258.0),
            (1363.0, 264.0),
            (1366.0, 274.0),
            (1411.0, 283.0),
            (1460.0, 291.0),
            (1490.0, 301.0),
            (1512.0, 313.0),
            (1520.0, 325.0),
            (1519.0, 331.0),
            (1503.0, 346.0),
            (1462.0, 361.0),
            (1408.0, 373.0),
            (1353.0, 383.0),
            (1295.0, 391.0),
            (1254.0, 398.0),
            (1216.0, 408.0),
            (1190.0, 424.0),
            (1184.0, 438.0),
            (1194.0, 454.0),
            (1212.0, 470.0),
            (1217.0, 483.0),
            (1209.0, 498.0),
            (1190.0, 510.0),
            (1178.0, 516.0),
        ],
    ];
    let mut lights = Vec::new();
    scene
        .with_data(|data| {
            for y in 0..scene.height() {
                for x in 0..scene.width() {
                    let offset = (y * scene.stride() + x * 4) as usize;
                    let pixel = u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap());
                    let r = (pixel >> 16) & 255;
                    let g = (pixel >> 8) & 255;
                    let b = pixel & 255;
                    if r < 145 || g < 75 || r * 100 < g * 115 || g * 100 < b * 110 {
                        continue;
                    }
                    let near_road = roads.iter().any(|road| {
                        road.windows(2).any(|segment| {
                            let (ax, ay) = segment[0];
                            let (bx, by) = segment[1];
                            let (dx, dy) = (bx - ax, by - ay);
                            let t = (((f64::from(x) - ax) * dx + (f64::from(y) - ay) * dy)
                                / (dx * dx + dy * dy))
                                .clamp(0.0, 1.0);
                            (f64::from(x) - ax - t * dx).powi(2)
                                + (f64::from(y) - ay - t * dy).powi(2)
                                <= 9.0
                        })
                    });
                    if near_road {
                        lights.push((x, y));
                    }
                }
            }
        })
        .map_err(|_| cairo::Error::ReadError)?;
    Ok(lights)
}

fn draw_outpost_road_twinkle(
    context: &cairo::Context,
    lights: &[(i32, i32)],
    time: f64,
) -> Result<(), cairo::Error> {
    context.save()?;
    context.set_antialias(cairo::Antialias::None);
    // Dim the original pixels gently. Never draw extra dots or moving routes.
    for &(x, y) in lights {
        let phase = f64::from(x) * 0.043 + f64::from(y) * 0.019;
        let dim = 0.04 + 0.32 * natural_light(time, phase);
        context.set_source_rgba(0.0, 0.0, 0.0, dim);
        context.rectangle(f64::from(x), f64::from(y), 1.0, 1.0);
        context.fill()?;
    }
    context.restore()?;
    Ok(())
}

fn draw_outpost_traffic(
    context: &cairo::Context,
    width: f64,
    height: f64,
    time: f64,
) -> Result<(), cairo::Error> {
    // Reproducible irregular flights: one small vehicle at most, with a quiet
    // interval between flights. Cycle-derived seeds vary altitude and heading.
    let cycle = (time / 31.0).floor();
    let seed = (cycle * 12.9898 + 4.73).sin().abs();
    let travel = (time % 31.0) / (18.0 + seed * 7.0);
    if travel < 1.0 {
        let direction = if (cycle as u64).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let u = if direction > 0.0 {
            travel
        } else {
            1.0 - travel
        };
        let x = width * (-0.03 + u * 1.06);
        let y = height * (0.12 + seed * 0.16 + (travel * std::f64::consts::PI).sin() * 0.025);
        let alpha = (travel * 12.0).min((1.0 - travel) * 12.0).min(1.0);
        context.move_to(x - direction * 12.0, y + 1.0);
        context.line_to(x - direction * 3.0, y);
        context.set_line_width(0.8);
        context.set_source_rgba(0.40, 0.77, 0.71, alpha * 0.22);
        context.stroke()?;
        context.move_to(x - 3.0, y);
        context.line_to(x + 3.0, y);
        context.set_line_width(1.5);
        context.set_source_rgba(0.65, 0.79, 0.77, alpha * 0.8);
        context.stroke()?;
        context.arc(x, y, 1.2, 0.0, std::f64::consts::TAU);
        context.set_source_rgba(
            1.0,
            0.65,
            0.25,
            alpha * (0.65 + 0.35 * (time * 2.3).sin().powi(2)),
        );
        context.fill()?;
    }
    Ok(())
}
fn rounded_rectangle(context: &cairo::Context, rect: CoreRect, radius: f64) {
    let x = f64::from(rect.x);
    let y = f64::from(rect.y);
    let width = f64::from(rect.width);
    let height = f64::from(rect.height);
    context.new_sub_path();
    context.arc(
        x + width - radius,
        y + radius,
        radius,
        -std::f64::consts::FRAC_PI_2,
        0.0,
    );
    context.arc(
        x + width - radius,
        y + height - radius,
        radius,
        0.0,
        std::f64::consts::FRAC_PI_2,
    );
    context.arc(
        x + radius,
        y + height - radius,
        radius,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
    );
    context.arc(
        x + radius,
        y + radius,
        radius,
        std::f64::consts::PI,
        std::f64::consts::PI * 1.5,
    );
    context.close_path();
}

fn draw_overview_card(context: &cairo::Context, frame: CoreRect) -> Result<(), cairo::Error> {
    // Build broad ambient depth beneath the explicit perimeter so the strong
    // mineral edge remains luminous instead of reading as a flat rule.
    for spread in (2..=18).rev().step_by(2) {
        let shadow = CoreRect::new(
            frame.x - spread,
            frame.y - spread + 6,
            frame.width + spread * 2,
            frame.height + spread * 2,
        );
        context.rectangle(
            f64::from(shadow.x),
            f64::from(shadow.y),
            f64::from(shadow.width),
            f64::from(shadow.height),
        );
        context.set_source_rgba(0.0, 0.0, 0.0, 0.014);
        context.fill()?;
    }

    context.rectangle(
        f64::from(frame.x),
        f64::from(frame.y),
        f64::from(frame.width),
        f64::from(frame.height),
    );
    context.set_source_rgba(0.018, 0.039, 0.043, 0.74);
    context.fill()?;

    // A faint top wash provides the soft optical edge seen in the accepted
    // composition without reintroducing a visible card outline.
    let wash = cairo::LinearGradient::new(
        f64::from(frame.x),
        f64::from(frame.y),
        f64::from(frame.x),
        f64::from(frame.y + 48),
    );
    wash.add_color_stop_rgba(0.0, 1.0, 0.94, 0.84, 0.055);
    wash.add_color_stop_rgba(1.0, 1.0, 0.94, 0.84, 0.0);
    context.rectangle(
        f64::from(frame.x),
        f64::from(frame.y),
        f64::from(frame.width),
        f64::from(frame.height),
    );
    context.set_source(&wash)?;
    context.fill()?;

    draw_card_border(context, frame, false)
}

fn draw_card_border(
    context: &cairo::Context,
    frame: CoreRect,
    hovered: bool,
) -> Result<(), cairo::Error> {
    context.rectangle(
        f64::from(frame.x),
        f64::from(frame.y),
        f64::from(frame.width),
        f64::from(frame.height),
    );
    let (border, line_width) = overview_card_border(hovered);
    let border = border.as_srgba_f32();
    context.set_source_rgba(
        f64::from(border[0]),
        f64::from(border[1]),
        f64::from(border[2]),
        f64::from(border[3]),
    );
    context.set_line_width(line_width);
    context.stroke()
}

fn overview_caption_text(title: &str, profile: &str, app_count: u32) -> String {
    let noun = if app_count == 1 { "app" } else { "apps" };
    format!("{title}  ·  {profile}  ·  {app_count} {noun}")
}

fn draw_overview_caption(
    context: &cairo::Context,
    viewport: CoreRect,
    title: &str,
    profile: &str,
    app_count: u32,
) -> Result<(), cairo::Error> {
    context.save()?;
    context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    context.set_font_size(13.0);
    let mut label = overview_caption_text(title, profile, app_count);
    while context.text_extents(&label)?.width() > f64::from(viewport.width.saturating_sub(16))
        && label.chars().count() > 2
    {
        label.pop();
        label.pop();
        label.push('…');
    }
    let extents = context.text_extents(&label)?;
    let x = f64::from(viewport.x) + (f64::from(viewport.width) - extents.width()) / 2.0
        - extents.x_bearing();
    let y = f64::from(viewport.y + viewport.height + 20);
    context.set_source_rgba(0.0, 0.0, 0.0, 0.45);
    context.move_to(x, y + 1.0);
    context.show_text(&label)?;
    context.set_source_rgba(0.98, 0.96, 0.92, 0.94);
    context.move_to(x, y);
    context.show_text(&label)?;
    context.restore()
}

fn draw_close_control(context: &cairo::Context, button: CoreRect) -> Result<(), cairo::Error> {
    let x = f64::from(button.x) + f64::from(button.width) / 2.0;
    let y = f64::from(button.y) + f64::from(button.height) / 2.0;
    let radius = f64::from(button.width.min(button.height)) / 2.0 - 1.0;
    context.arc(x, y, radius, 0.0, std::f64::consts::TAU);
    context.set_source_rgba(0.008, 0.019, 0.021, 0.94);
    context.fill()?;
    context.arc(x, y, radius, 0.0, std::f64::consts::TAU);
    context.set_source_rgba(1.0, 0.72, 0.30, 0.98);
    context.set_line_width(1.6);
    context.stroke()?;
    context.set_source_rgba(0.99, 0.97, 0.93, 1.0);
    context.set_line_width(2.2);
    context.move_to(x - 6.0, y - 6.0);
    context.line_to(x + 6.0, y + 6.0);
    context.move_to(x + 6.0, y - 6.0);
    context.line_to(x - 6.0, y + 6.0);
    context.stroke()
}

fn same_hover_content(a: Option<&OverviewHoverFrame>, b: Option<&OverviewHoverFrame>) -> bool {
    fn content(f: &OverviewHoverFrame) -> (&OverviewWorkspaceSummary, OverviewWorkspaceStats) {
        (&f.summary, f.stats)
    }
    a.map(content) == b.map(content)
}

type HoverOverlay = (Rectangle<i32, Physical>, MemoryRenderBuffer);

fn hover_bounds(viewport: CoreRect, scale: f64) -> Rectangle<i32, Physical> {
    let pad = OVERVIEW_CARD_INSET + OVERVIEW_HOVER_GLOW_SPREAD + 1;
    smithay_rect(CoreRect::new(
        viewport.x - pad,
        viewport.y - pad,
        viewport.width + 2 * pad,
        viewport.height + 2 * pad,
    ))
    .to_physical_precise_round(scale)
}

fn create_overview_hover_overlay(
    size: Size<i32, Physical>,
    scale: f64,
    active: &[bool],
    frame: &OverviewHoverFrame,
) -> Result<Option<HoverOverlay>, Box<dyn std::error::Error>> {
    let Some((viewport, _)) = overview_layout(size, active)
        .into_iter()
        .find(|(_, index)| *index == frame.summary.workspace)
    else {
        return Ok(None);
    };
    let bounds = hover_bounds(viewport, scale);
    let physical_size = bounds.size;
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        context.translate(-f64::from(bounds.loc.x), -f64::from(bounds.loc.y));
        context.scale(scale, scale);
        {
            let frame = overview_card_frame(viewport);
            // Clip the glow to the outside of the card so it cannot tint live windows.
            context.save()?;
            context.set_fill_rule(cairo::FillRule::EvenOdd);
            let (x, y, r, b) = context.clip_extents()?;
            context.rectangle(x, y, r - x, b - y);
            context.rectangle(
                frame.x.into(),
                frame.y.into(),
                frame.width.into(),
                frame.height.into(),
            );
            context.clip();

            for spread in (2..=OVERVIEW_HOVER_GLOW_SPREAD).rev().step_by(2) {
                let glow = CoreRect::new(
                    frame.x - spread,
                    frame.y - spread,
                    frame.width + spread * 2,
                    frame.height + spread * 2,
                );
                context.rectangle(
                    f64::from(glow.x),
                    f64::from(glow.y),
                    f64::from(glow.width),
                    f64::from(glow.height),
                );
                context.set_source_rgba(1.0, 0.67, 0.20, overview_hover_glow_alpha(spread));
                context.fill()?;
            }

            context.restore()?;
            draw_card_border(&context, frame, true)?;
        }
        let opacity = 1.0;
        context.rectangle(
            f64::from(viewport.x),
            f64::from(viewport.y),
            f64::from(viewport.width),
            f64::from(viewport.height),
        );
        context.set_source_rgba(0.008, 0.014, 0.015, OVERVIEW_HOVER_SCRIM_ALPHA * opacity);
        context.fill()?;

        let center_x = f64::from(viewport.x) + f64::from(viewport.width) / 2.0;
        let center_y = f64::from(viewport.y) + f64::from(viewport.height) / 2.0;
        let title = frame.summary.title.clone();
        let apps = match frame.stats.app_count {
            1 => "1 running".to_owned(),
            count => format!("{count} running"),
        };
        let processes = frame.stats.process_count.to_string();
        let cpu = frame.stats.cpu_tenths_percent.map_or_else(
            || "0.0%".to_owned(),
            |tenths| format!("{}.{:01}%", tenths / 10, tenths % 10),
        );
        let memory = format_memory_kib(frame.stats.memory_kib);
        let rows = [
            ("Profile", frame.summary.profile_label().to_owned()),
            ("Apps", apps),
            ("Processes", processes),
            ("CPU", cpu),
            ("Memory", memory),
            ("Root", frame.summary.root_label().to_owned()),
            ("Network", frame.summary.network_label().to_owned()),
        ];
        let panel_width = f64::from(viewport.width.saturating_sub(40).min(330));
        let panel_left = center_x - panel_width / 2.0;
        let panel_right = center_x + panel_width / 2.0;
        let first_row_y = center_y
            - if frame.summary.editing_title {
                25.0
            } else {
                45.0
            };

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        context.set_source_rgba(0.98, 0.97, 0.94, opacity);
        context.set_font_size(20.0);
        let extents = context.text_extents(&title)?;
        context.move_to(
            center_x - extents.width() / 2.0 - extents.x_bearing(),
            center_y - 78.0,
        );
        if !frame.summary.editing_title {
            context.show_text(&title)?;
        }

        if frame.summary.editing_title {
            let edit = overview_title_editor_rect(viewport);
            rounded_rectangle(&context, edit, 7.0);
            context.set_source_rgba(0.05, 0.07, 0.07, opacity * 0.96);
            context.fill()?;
            rounded_rectangle(&context, edit, 7.0);
            context.set_source_rgba(0.97, 0.69, 0.28, opacity * 0.92);
            context.set_line_width(1.4);
            context.stroke()?;
            context.save()?;
            context.rectangle(
                f64::from(edit.x + 8),
                f64::from(edit.y + 3),
                f64::from(edit.width - 16),
                f64::from(edit.height - 6),
            );
            context.clip();
            title_font(&context);
            let (caret, anchor) = frame
                .summary
                .title_selection
                .unwrap_or((title.len(), title.len()));
            let origin = f64::from(edit.x + 12) - title_scroll(&context, &title, caret, edit.width);
            let text_x = |index| {
                context
                    .text_extents(&title[..index])
                    .map_or(0.0, |e| e.x_advance())
            };
            if caret != anchor {
                let left = text_x(caret.min(anchor));
                let right = text_x(caret.max(anchor));
                context.rectangle(origin + left, f64::from(edit.y + 8), right - left, 23.0);
                context.set_source_rgba(0.65, 0.43, 0.13, opacity);
                context.fill()?;
            }
            context.set_source_rgba(0.98, 0.97, 0.94, opacity);
            context.move_to(origin, f64::from(edit.y + 25));
            context.show_text(&title)?;
            let x = origin + text_x(caret);
            context.set_line_width(1.4);
            context.move_to(x, f64::from(edit.y + 8));
            context.line_to(x, f64::from(edit.y + 30));
            context.stroke()?;
            context.restore()?;
            context.set_font_size(11.0);
            context.set_source_rgba(0.76, 0.76, 0.73, opacity);
            context.move_to(f64::from(edit.x), f64::from(edit.bottom() + 16));
            context.show_text("Enter to save · Esc to cancel")?;
        }

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        context.set_font_size(13.0);
        for (index, (label, value)) in rows.iter().enumerate() {
            let baseline = first_row_y + index as f64 * 20.0;
            context.set_source_rgba(0.76, 0.76, 0.73, opacity * 0.92);
            context.move_to(panel_left, baseline);
            context.show_text(label)?;
            context.set_source_rgba(0.98, 0.97, 0.94, opacity);
            let extents = context.text_extents(value)?;
            context.move_to(
                panel_right - extents.width() - extents.x_bearing(),
                baseline,
            );
            context.show_text(value)?;
        }

        if active.iter().filter(|active| **active).count() > 1 {
            draw_close_control(&context, overview_close_rect(viewport))?;
        }
    }
    surface.flush();
    let data = surface.data()?;
    Ok(Some((
        bounds,
        MemoryRenderBuffer::from_slice(
            &data,
            Fourcc::Argb8888,
            (physical_size.w, physical_size.h),
            1,
            Transform::Normal,
            Some(vec![Rectangle::from_size(
                (physical_size.w, physical_size.h).into(),
            )]),
        ),
    )))
}

fn format_memory_kib(memory_kib: u64) -> String {
    if memory_kib >= 1024 * 1024 {
        format!("{:.1} GiB", memory_kib as f64 / (1024.0 * 1024.0))
    } else if memory_kib >= 1024 {
        format!("{} MiB", (memory_kib + 512) / 1024)
    } else {
        format!("{memory_kib} KiB")
    }
}

fn create_workspace_close_confirmation(
    physical_size: Size<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    confirmation: WorkspaceCloseConfirmation,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        context.scale(scale, scale);
        context.set_source_rgba(0.0, 0.0, 0.0, 0.56);
        context.paint()?;

        let frame = workspace_close_confirmation_frame(size);
        rounded_rectangle(&context, frame, 14.0);
        context.set_source_rgba(0.025, 0.055, 0.058, 0.99);
        context.fill()?;
        rounded_rectangle(&context, frame, 14.0);
        context.set_source_rgba(1.0, 0.70, 0.26, 0.96);
        context.set_line_width(1.8);
        context.stroke()?;

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        context.set_source_rgb(0.97, 0.95, 0.91);
        context.set_font_size(24.0);
        context.move_to(f64::from(frame.x + 28), f64::from(frame.y + 47));
        context.show_text(&format!("Close Workspace {}?", confirmation.workspace + 1))?;

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        context.set_font_size(15.0);
        context.set_source_rgb(0.83, 0.81, 0.76);
        context.move_to(f64::from(frame.x + 28), f64::from(frame.y + 88));
        context.show_text("Applications are still running in this Workspace.")?;
        context.move_to(f64::from(frame.x + 28), f64::from(frame.y + 113));
        context.show_text("Closing it will ask those applications to quit.")?;

        let cancel = CoreRect::new(frame.x + 88, frame.y + 157, 132, 40);
        rounded_rectangle(&context, cancel, 8.0);
        context.set_source_rgba(0.16, 0.20, 0.20, 0.96);
        context.fill()?;
        let confirm = CoreRect::new(frame.x + 232, frame.y + 157, 160, 40);
        rounded_rectangle(&context, confirm, 8.0);
        context.set_source_rgba(0.62, 0.30, 0.12, 0.98);
        context.fill()?;

        context.set_font_size(14.0);
        context.set_source_rgb(0.96, 0.94, 0.90);
        context.move_to(f64::from(cancel.x + 42), f64::from(cancel.y + 25));
        context.show_text("Cancel")?;
        context.move_to(f64::from(confirm.x + 25), f64::from(confirm.y + 25));
        context.show_text("Close Workspace")?;
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

fn create_overview_context_menu(
    physical_size: Size<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    menu: OverviewContextMenu,
    title: &str,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        context.scale(scale, scale);
        let frame = overview_menu_rect(size, menu);

        for spread in (2..=14).rev().step_by(2) {
            let shadow = CoreRect::new(
                frame.x - spread,
                frame.y - spread + 4,
                frame.width + spread * 2,
                frame.height + spread * 2,
            );
            rounded_rectangle(&context, shadow, 10.0 + f64::from(spread));
            context.set_source_rgba(0.0, 0.0, 0.0, 0.035);
            context.fill()?;
        }

        rounded_rectangle(&context, frame, 10.0);
        context.set_source_rgba(0.025, 0.055, 0.058, 0.97);
        context.fill()?;
        rounded_rectangle(&context, frame, 10.0);
        context.set_source_rgba(1.0, 0.70, 0.26, 0.88);
        context.set_line_width(1.25);
        context.stroke()?;

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        context.set_font_size(14.0);
        context.set_source_rgb(0.96, 0.94, 0.90);
        context.move_to(f64::from(frame.x + 14), f64::from(frame.y + 23));
        context.show_text(title)?;

        context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        context.set_font_size(13.0);
        for (index, label) in ["Open Workspace", "Use Tiled Layout", "Use Floating Layout"]
            .iter()
            .enumerate()
        {
            let y = frame.y + OVERVIEW_MENU_TITLE_HEIGHT + index as i32 * OVERVIEW_MENU_ITEM_HEIGHT;
            if index > 0 {
                context.set_source_rgba(0.87, 0.84, 0.78, 0.12);
                context.set_line_width(1.0);
                context.move_to(f64::from(frame.x + 10), f64::from(y));
                context.line_to(f64::from(frame.x + frame.width - 10), f64::from(y));
                context.stroke()?;
            }
            context.set_source_rgb(0.90, 0.88, 0.83);
            context.move_to(f64::from(frame.x + 14), f64::from(y + 20));
            context.show_text(label)?;
        }
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

fn decode_hex_text(value: &str, maximum_bytes: usize) -> Option<String> {
    String::from_utf8(decode_hex_bytes(value, maximum_bytes)?).ok()
}

fn decode_hex_bytes(value: &str, maximum_bytes: usize) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) || value.len() / 2 > maximum_bytes {
        return None;
    }
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(pair, 16).ok()
        })
        .collect::<Option<Vec<_>>>()
}

fn encode_hex_text(value: &str) -> String {
    encode_hex_bytes(value.as_bytes())
}

fn encode_hex_bytes(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn notification_text(value: &str, maximum: usize) -> String {
    let flattened = state_field(value);
    if flattened.chars().count() <= maximum {
        return flattened;
    }
    let mut shortened = flattened
        .chars()
        .take(maximum.saturating_sub(1))
        .collect::<String>();
    shortened.push('…');
    shortened
}

fn create_notification_toasts(
    physical_size: Size<i32, Physical>,
    size: Size<i32, Physical>,
    scale: f64,
    toasts: &[NotificationToast],
    location: NotificationLocation,
) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, physical_size.w, physical_size.h)?;
    {
        let context = cairo::Context::new(&surface)?;
        context.scale(scale, scale);
        let rects = notification_toast_rects(size, location, toasts);
        for (toast, frame) in toasts.iter().zip(rects) {
            for spread in (2..=6).rev().step_by(2) {
                rounded_rectangle(
                    &context,
                    CoreRect::new(
                        frame.x - spread,
                        frame.y - spread + 2,
                        frame.width + spread * 2,
                        frame.height + spread * 2,
                    ),
                    12.0 + f64::from(spread),
                );
                context.set_source_rgba(0.0, 0.0, 0.0, 0.045);
                context.fill()?;
            }
            rounded_rectangle(&context, frame, 12.0);
            let surface = outpost_tokens::SURFACE.as_srgba_f32();
            context.set_source_rgba(
                f64::from(surface[0]),
                f64::from(surface[1]),
                f64::from(surface[2]),
                0.97,
            );
            context.fill()?;
            if toast.hovered {
                rounded_rectangle(&context, frame, 12.0);
                context.set_source_rgba(0.32, 0.22, 0.11, 0.16);
                context.fill()?;
            }
            rounded_rectangle(&context, frame, 12.0);
            if toast.hovered {
                context.set_source_rgba(0.97, 0.69, 0.28, 0.72);
            } else {
                let border = outpost_tokens::BORDER.as_srgba_f32();
                context.set_source_rgba(
                    f64::from(border[0]),
                    f64::from(border[1]),
                    f64::from(border[2]),
                    f64::from(border[3]),
                );
            }
            context.set_line_width(if toast.hovered { 1.25 } else { 1.0 });
            context.stroke()?;

            context.set_source_rgba(0.97, 0.69, 0.28, 0.92);
            context.set_line_width(1.5);
            context.move_to(f64::from(frame.x + 22), f64::from(frame.y + 20));
            context.curve_to(
                f64::from(frame.x + 17),
                f64::from(frame.y + 20),
                f64::from(frame.x + 17),
                f64::from(frame.y + 25),
                f64::from(frame.x + 17),
                f64::from(frame.y + 31),
            );
            context.curve_to(
                f64::from(frame.x + 17),
                f64::from(frame.y + 35),
                f64::from(frame.x + 15),
                f64::from(frame.y + 37),
                f64::from(frame.x + 14),
                f64::from(frame.y + 39),
            );
            context.line_to(f64::from(frame.x + 30), f64::from(frame.y + 39));
            context.curve_to(
                f64::from(frame.x + 29),
                f64::from(frame.y + 37),
                f64::from(frame.x + 27),
                f64::from(frame.y + 35),
                f64::from(frame.x + 27),
                f64::from(frame.y + 31),
            );
            context.line_to(f64::from(frame.x + 27), f64::from(frame.y + 26));
            context.curve_to(
                f64::from(frame.x + 27),
                f64::from(frame.y + 22),
                f64::from(frame.x + 25),
                f64::from(frame.y + 20),
                f64::from(frame.x + 22),
                f64::from(frame.y + 20),
            );
            context.stroke()?;
            context.arc(
                f64::from(frame.x + 22),
                f64::from(frame.y + 42),
                2.0,
                0.0,
                std::f64::consts::TAU,
            );
            context.stroke()?;

            context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
            context.set_font_size(14.0);
            let text = outpost_tokens::TEXT.as_srgba_f32();
            context.set_source_rgba(
                f64::from(text[0]),
                f64::from(text[1]),
                f64::from(text[2]),
                f64::from(text[3]),
            );
            let title_lines = if toast.expanded {
                notification_wrapped_lines(&toast.title, 40)
            } else {
                vec![notification_text(&toast.title, 27)]
            };
            let mut baseline = frame.y + 27;
            for line in title_lines {
                context.move_to(f64::from(frame.x + 44), f64::from(baseline));
                context.show_text(&line)?;
                baseline += 19;
            }
            context.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
            context.set_font_size(11.5);
            let muted = outpost_tokens::TEXT_MUTED.as_srgba_f32();
            context.set_source_rgba(
                f64::from(muted[0]),
                f64::from(muted[1]),
                f64::from(muted[2]),
                0.84,
            );
            let detail_lines = if toast.expanded {
                notification_wrapped_lines(&toast.detail, 54)
            } else {
                vec![notification_text(&toast.detail, 34)]
            };
            baseline = if toast.expanded {
                baseline + 3
            } else {
                frame.y + 49
            };
            for line in detail_lines {
                context.move_to(f64::from(frame.x + 44), f64::from(baseline));
                context.show_text(&line)?;
                baseline += 17;
            }

            let close = notification_close_rect(frame);
            context.set_source_rgba(0.88, 0.85, 0.81, if toast.hovered { 0.94 } else { 0.72 });
            context.set_line_width(1.5);
            context.move_to(f64::from(close.x + 9), f64::from(close.y + 9));
            context.line_to(f64::from(close.right() - 9), f64::from(close.bottom() - 9));
            context.move_to(f64::from(close.right() - 9), f64::from(close.y + 9));
            context.line_to(f64::from(close.x + 9), f64::from(close.bottom() - 9));
            context.stroke()?;
        }
    }
    surface.flush();
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        (physical_size.w, physical_size.h),
        1,
        Transform::Normal,
        Some(vec![Rectangle::from_size(
            (physical_size.w, physical_size.h).into(),
        )]),
    ))
}

// GPU renderers draw each damage rectangle independently. Overlapping regions
// would alpha-blend the same scene repeatedly, unlike Pixman's region clipping.
// In particular, consecutive full Settings redraws accumulate in both scanouts.
fn disjoint_output_damage(
    damage: Vec<Rectangle<i32, Physical>>,
    size: Size<i32, Physical>,
) -> Vec<Rectangle<i32, Physical>> {
    let bounds = Rectangle::from_size(size);
    let mut regions = Vec::new();
    for rect in damage
        .into_iter()
        .filter_map(|rect| rect.intersection(bounds))
    {
        let uncovered = rect.subtract_rects(regions.iter().copied());
        regions.extend(uncovered);
    }
    regions
}

fn copy_scanout_damage(
    pixels: &[u8],
    scanout: &mut [u8],
    pitch: usize,
    size: Size<i32, Physical>,
    damage: &[Rectangle<i32, Physical>],
) {
    let bounds = Rectangle::from_size(size);
    for rect in damage.iter().filter_map(|rect| rect.intersection(bounds)) {
        let start_x = rect.loc.x as usize * 4;
        let row_bytes = rect.size.w as usize * 4;
        for y in rect.loc.y..rect.loc.y + rect.size.h {
            let start = y as usize * pitch + start_x;
            let end = start + row_bytes;
            scanout[start..end].copy_from_slice(&pixels[start..end]);
        }
    }
}

fn create_scanout_buffer(
    device: &drm::DrmDevice,
    width: u16,
    height: u16,
) -> Result<ScanoutBuffer, Box<dyn std::error::Error>> {
    let mut buffer = device.create_dumb_buffer(
        (u32::from(width), u32::from(height)),
        DrmFourcc::Xrgb8888,
        32,
    )?;
    let pitch = buffer.pitch() as usize;
    paint_startup_canvas(
        device.map_dumb_buffer(&mut buffer)?.as_mut(),
        pitch,
        width.into(),
        height.into(),
    );
    let framebuffer = device.add_framebuffer(&buffer, 24, 32)?;
    Ok(ScanoutBuffer {
        device: device.device_fd().clone(),
        framebuffer,
        buffer,
    })
}

fn send_frames(surface: &WlSurface, time: u32) -> usize {
    let mut count = 0;
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_, states, &()| {
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time);
                count += 1;
            }
        },
        |_, _, &()| true,
    );
    count
}

fn constrain_popup_geometry(
    parent_origin: CorePoint,
    requested_local: Rectangle<i32, Logical>,
    output: CoreRect,
) -> (CoreRect, Rectangle<i32, Logical>) {
    let parent_x = parent_origin.x as i32;
    let parent_y = parent_origin.y as i32;
    let rendered = CoreRect::new(
        parent_x + requested_local.loc.x,
        parent_y + requested_local.loc.y,
        requested_local.size.w,
        requested_local.size.h,
    )
    .clamp_within(output);
    let configured_local = Rectangle::new(
        (rendered.x - parent_x, rendered.y - parent_y).into(),
        (rendered.width, rendered.height).into(),
    );
    (rendered, configured_local)
}

fn anchor_rail_popup(
    edge: RailEdge,
    status: bool,
    work: CoreRect,
    mut geometry: CoreRect,
) -> CoreRect {
    let gap = outpost_tokens::PANEL_RAIL_GAP;
    match edge {
        RailEdge::Right => geometry.x = work.x + work.width - gap - geometry.width,
        RailEdge::Top => {
            geometry.y = work.y + gap;
            if status {
                geometry.x = work.x + work.width - gap - geometry.width;
            }
        }
        RailEdge::Bottom => {
            geometry.y = work.y + work.height - gap - geometry.height;
            if status {
                geometry.x = work.x + work.width - gap - geometry.width;
            }
        }
        RailEdge::Left => {}
    }
    geometry.clamp_within(work)
}

fn rail_panel_geometry(
    parent_origin: CorePoint,
    requested_local: Rectangle<i32, Logical>,
    work_area: CoreRect,
) -> (CoreRect, Rectangle<i32, Logical>) {
    let gap = outpost_tokens::PANEL_RAIL_GAP.min(work_area.width.saturating_sub(1));
    let width = requested_local
        .size
        .w
        .min(work_area.width.saturating_sub(gap * 2));
    let height = requested_local
        .size
        .h
        .min(outpost_tokens::workflow_panel_height(work_area.height))
        .min(work_area.height.saturating_sub(gap * 2));
    let rendered = CoreRect::new(work_area.x + gap, work_area.y + gap, width, height);
    let configured_local = Rectangle::new(
        (
            rendered.x - parent_origin.x as i32,
            rendered.y - parent_origin.y as i32,
        )
            .into(),
        (width, height).into(),
    );
    (rendered, configured_local)
}

fn rail_status_popup_geometry(
    parent_origin: CorePoint,
    requested_local: Rectangle<i32, Logical>,
    work_area: CoreRect,
) -> (CoreRect, Rectangle<i32, Logical>) {
    let gap = outpost_tokens::PANEL_RAIL_GAP.min(work_area.width.saturating_sub(1));
    let width = requested_local
        .size
        .w
        .min(work_area.width.saturating_sub(gap * 2));
    let height = requested_local
        .size
        .h
        .min(work_area.height.saturating_sub(gap * 2));
    let rendered = CoreRect::new(
        work_area.x + gap,
        work_area.y + work_area.height - gap - height,
        width,
        height,
    );
    let configured_local = Rectangle::new(
        (
            rendered.x - parent_origin.x as i32,
            rendered.y - parent_origin.y as i32,
        )
            .into(),
        (width, height).into(),
    );
    (rendered, configured_local)
}

fn is_workflow_panel(
    role: PopupRole,
    parent_is_rail: bool,
    requested_width: i32,
    requested_height: i32,
) -> bool {
    role == PopupRole::Overlay
        && parent_is_rail
        && requested_width >= outpost_tokens::PANEL_MIN_WIDTH
        && requested_height >= outpost_tokens::PANEL_MIN_HEIGHT
}

fn is_status_popup(
    role: PopupRole,
    parent_is_rail: bool,
    requested_width: i32,
    requested_height: i32,
) -> bool {
    role == PopupRole::Overlay
        && parent_is_rail
        && (outpost_tokens::STATUS_POPUP_MIN_WIDTH..outpost_tokens::PANEL_MIN_WIDTH)
            .contains(&requested_width)
        && requested_height > outpost_tokens::STATUS_CONTROL_TARGET
}

fn announce(message: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{message}")?;
    stdout.flush()
}

fn paint_startup_canvas(bytes: &mut [u8], pitch: usize, width: usize, height: usize) {
    let (red, green, blue) = (0, 0, 0);
    bytes.fill(0);
    for row in bytes.chunks_mut(pitch).take(height) {
        let visible_len = (width * 4).min(row.len());
        for pixel in row[..visible_len].as_chunks_mut::<4>().0 {
            *pixel = [blue, green, red, 0];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::backend::renderer::element::Element;

    fn models(size: Size<i32, Physical>) -> [Workspace; 2] {
        let output = core_rect(size);
        [
            Workspace::new(
                WorkspaceId(1),
                "Workspace 1",
                output,
                outpost_tokens::RAIL_WIDTH,
            ),
            Workspace::new(
                WorkspaceId(2),
                "Workspace 2",
                output,
                outpost_tokens::RAIL_WIDTH,
            ),
        ]
    }

    #[test]
    fn screensaver_upload_reuses_identity_and_only_damages_new_pixels() {
        use smithay::backend::renderer::element::Element;
        let mut renderer = PixmanRenderer::new().unwrap();
        let pixels = std::rc::Rc::new(vec![255; 8 * 8 * 4]);
        let size = (8, 8).into();
        let mut upload = ScreensaverUpload::new(size, pixels.clone());
        let mut identity = |buffer: &MemoryRenderBuffer| {
            let element = MemoryRenderBufferRenderElement::from_buffer(
                &mut renderer,
                (0.0, 0.0),
                buffer,
                None,
                None,
                None,
                Kind::Unspecified,
            )
            .unwrap();
            (element.id().clone(), element.current_commit())
        };
        let initial = identity(&upload.buffer);
        upload.update(size, pixels);
        assert_eq!(identity(&upload.buffer), initial);
        upload.update(size, std::rc::Rc::new(vec![128; 8 * 8 * 4]));
        let changed = identity(&upload.buffer);
        assert_eq!(changed.0, initial.0);
        assert_ne!(changed.1, initial.1);
        upload.update((4, 4).into(), std::rc::Rc::new(vec![255; 4 * 4 * 4]));
        assert_ne!(identity(&upload.buffer).0, initial.0);
    }

    #[test]
    fn accessibility_scaling_is_exempt_from_machine_and_workspace_theming_policy() {
        // Both policy ceilings use this classification before dispatching commands.
        for words in [
            vec!["v1", "zoom", "150"],
            vec!["v1", "application-scale", "115"],
            vec!["v1", "monitors", "test", "DP-1,1920,1080,60,0,150,0,0"],
            vec!["v1", "monitors", "keep"],
            vec!["v1", "monitors", "revert"],
        ] {
            assert_eq!(shell_command_capability(&words), None, "{words:?}");
        }
        for command in [
            "appearance",
            "theme",
            "accent",
            "rail-edge",
            "rail-size",
            "workspace-background",
            "overview-background",
        ] {
            assert_eq!(
                shell_command_capability(&["v1", command, "value"]),
                Some(WorkspaceCapability::Theming),
                "{command}"
            );
        }
    }

    #[test]
    fn privileged_shell_commands_name_their_enforcement_capability() {
        assert_eq!(
            shell_command_capability(&["v1", "appearance", "light"]),
            Some(WorkspaceCapability::Theming)
        );
        assert_eq!(
            shell_command_capability(&["v1", "session-action", "restart"]),
            Some(WorkspaceCapability::PowerActions)
        );
        assert_eq!(
            shell_command_capability(&["v1", "session-action", "poweroff"]),
            Some(WorkspaceCapability::PowerActions)
        );
        assert_eq!(
            shell_command_capability(&["v1", "session-action", "lock"]),
            None
        );
        assert_eq!(shell_command_capability(&["v1", "overview"]), None);
        for key in [
            "sleep-mode",
            "display-sleep-seconds",
            "sleep-ac-seconds",
            "sleep-battery-seconds",
        ] {
            assert_eq!(
                shell_command_capability(&["v1", "idle-setting", key, "600"]),
                Some(WorkspaceCapability::PowerActions)
            );
        }
        assert_eq!(
            shell_command_capability(&["v1", "idle-setting", "hot-corner.top-left", "lock"]),
            Some(WorkspaceCapability::Keybindings)
        );
    }

    #[test]
    fn shortcut_editing_and_recording_obey_keybinding_policy() {
        for words in [
            vec!["v1", "shortcut", "mute", "none"],
            vec!["v1", "shortcut-record", "begin"],
        ] {
            assert_eq!(
                shell_command_capability(&words),
                Some(WorkspaceCapability::Keybindings)
            );
        }
        assert!(!ShortcutAction::Screenshot.allowed_when_locked());
        assert!(!ShortcutAction::Settings.allowed_when_locked());
        assert!(!ShortcutAction::Overview.allowed_when_locked());
        assert!(ShortcutAction::BrightnessUp.allowed_when_locked());
    }

    #[test]
    fn unavailable_capability_backends_are_not_presented_as_configurable() {
        for capability in [
            WorkspaceCapability::Keybindings,
            WorkspaceCapability::RunDialog,
            WorkspaceCapability::ShellExtensions,
        ] {
            assert!(!workspace_capability_backend_available(capability));
        }
        assert!(!workspace_capability_backend_available(
            WorkspaceCapability::Theming
        ));
        assert!(!workspace_capability_backend_available(
            WorkspaceCapability::PowerActions
        ));
    }

    #[test]
    fn activation_follows_one_focused_window_and_preserves_placement() {
        let a = (0, WindowId(1));
        let b = (0, WindowId(2));
        let other = (1, WindowId(1));
        let mut windows = [a, b, other].map(|id| {
            (
                id,
                smithay::wayland::shell::xdg::ToplevelStateSet::default(),
            )
        });
        windows[0].1.set(xdg_toplevel::State::Maximized);
        for focused in [Some(a), Some(b), Some(a), Some(other), None] {
            for (id, states) in &mut windows {
                update_client_activation(states, *id, focused);
                assert_eq!(
                    states.contains(xdg_toplevel::State::Activated),
                    Some(*id) == focused
                );
                assert!(!update_client_activation(states, *id, focused));
            }
            assert!(windows[0].1.contains(xdg_toplevel::State::Maximized));
        }
    }

    #[test]
    fn client_input_includes_subsurfaces_but_keeps_xdg_popups_in_the_scene() {
        assert!(CLIENT_INPUT_SURFACES.contains(WindowSurfaceType::TOPLEVEL));
        assert!(CLIENT_INPUT_SURFACES.contains(WindowSurfaceType::SUBSURFACE));
        assert!(!CLIENT_INPUT_SURFACES.contains(WindowSurfaceType::POPUP));
        let parent = SceneTarget::Client(WindowId(3));
        assert_eq!(keyboard_scene_target(parent), parent);
    }

    #[test]
    fn popup_pointer_crossing_keeps_keyboard_on_its_owner() {
        let owner = WindowId(3);
        let parent = SceneTarget::Client(owner);
        let popup = SceneTarget::Popup {
            surface: SurfaceId(36),
            owner,
        };
        assert_eq!(keyboard_scene_target(parent), parent);
        assert_eq!(keyboard_scene_target(popup), parent);
        assert_eq!(input_window(popup), Some(owner));
        for shell in [
            SceneTarget::Rail,
            SceneTarget::Overlay(SurfaceId(9)),
            SceneTarget::Modal(SurfaceId(4)),
        ] {
            assert_eq!(keyboard_scene_target(shell), shell);
            assert_eq!(input_window(shell), None);
        }
    }

    #[test]
    fn constrained_popup_configure_matches_rendered_position() {
        let parent_origin = CorePoint::new(0.0, 0.0);
        let requested_local = Rectangle::new((72, -429).into(), (520, 1029).into());
        let output = CoreRect::new(0, 0, 1280, 800);

        let (rendered, configured_local) =
            constrain_popup_geometry(parent_origin, requested_local, output);

        assert_eq!(rendered, CoreRect::new(72, 0, 520, 800));
        assert_eq!(
            configured_local,
            Rectangle::new((72, 0).into(), (520, 800).into())
        );
    }

    #[test]
    fn constrained_popup_configure_remains_parent_relative() {
        let parent_origin = CorePoint::new(240.0, 120.0);
        let requested_local = Rectangle::new((-300, 740).into(), (640, 360).into());
        let output = CoreRect::new(0, 0, 1280, 800);

        let (rendered, configured_local) =
            constrain_popup_geometry(parent_origin, requested_local, output);

        assert_eq!(rendered, CoreRect::new(0, 440, 640, 360));
        assert_eq!(
            configured_local,
            Rectangle::new((-240, 320).into(), (640, 360).into())
        );
    }

    #[test]
    fn rail_panel_configure_uses_the_same_rail_and_top_inset() {
        let parent_origin = CorePoint::new(0.0, 0.0);
        let requested_local = Rectangle::new((72, 200).into(), (855, 640).into());
        let work_area = CoreRect::new(64, 0, 1216, 800);

        let (rendered, configured_local) =
            rail_panel_geometry(parent_origin, requested_local, work_area);

        assert_eq!(rendered, CoreRect::new(72, 8, 855, 640));
        assert_eq!(
            configured_local,
            Rectangle::new((72, 8).into(), (855, 640).into())
        );
    }

    #[test]
    fn fractional_zoom_bottom_rail_accepts_the_shell_panel_request() {
        let size = logical_output_size((3440, 1440).into(), 175);
        assert_eq!(size, (1966, 823).into());
        let work = CoreRect::new(0, 0, size.w, size.h - 56);
        let requested = Rectangle::new((0, -690).into(), (1120, 690).into());
        let (_, configured) =
            rail_panel_geometry(CorePoint::new(0.0, f64::from(work.height)), requested, work);
        assert_eq!(configured.size, requested.size);
    }

    #[test]
    fn panels_get_the_size_they_ask_for_on_every_monitor_and_scale() {
        for (w, h) in [
            (1280, 800),
            (1366, 768),
            (1920, 1080),
            (1920, 1200),
            (2256, 1504),
            (2560, 1440),
            (2560, 1600),
            (2880, 1800),
            (3440, 1440),
            (3840, 2160),
            (3840, 2400),
        ] {
            for zoom in (100..=250).step_by(25) {
                let name = format!("{w}x{h} at {zoom}%");
                // What programs are told, see xdg-output in Smithay.
                let told = Size::<i32, Physical>::from((i32::from(w), i32::from(h)))
                    .to_f64()
                    .to_logical(f64::from(zoom) / 100.)
                    .to_i32_round::<i32>();
                let told = Size::<i32, Physical>::from((told.w, told.h));
                let sizes = displays::sizes(w, h, zoom);
                assert_eq!(sizes, [told; 2], "{name}");
                for thickness in outpost_tokens::RAIL_SIZES {
                    for (width, height) in
                        [(told.w - thickness, told.h), (told.w, told.h - thickness)]
                    {
                        let asked = outpost_tokens::panel_size_in_work_area(
                            (width, height),
                            (outpost_tokens::PANEL_WIDTH, outpost_tokens::PANEL_HEIGHT),
                            false,
                        );
                        let work = if width == told.w {
                            CoreRect::new(0, 0, sizes[0].w, sizes[0].h - thickness)
                        } else {
                            CoreRect::new(0, 0, sizes[0].w - thickness, sizes[0].h)
                        };
                        let (_, given) = rail_panel_geometry(
                            CorePoint::new(0., 0.),
                            Rectangle::new((0, 0).into(), asked.into()),
                            work,
                        );
                        assert_eq!(given.size, asked.into(), "{name}, bar {thickness}");
                    }
                }
            }
        }
    }

    #[test]
    fn workflow_panel_height_uses_the_smaller_pixel_or_output_limit() {
        let requested = Rectangle::new((72, 200).into(), (855, 640).into());
        let (compact, _) = rail_panel_geometry(
            CorePoint::new(0.0, 0.0),
            requested,
            CoreRect::new(64, 0, 1216, 600),
        );
        assert_eq!(compact, CoreRect::new(72, 8, 855, 540));
    }

    #[test]
    fn rail_status_popups_share_the_bottom_left_anchor() {
        let parent_origin = CorePoint::new(0.0, 0.0);
        let requested_local = Rectangle::new((40, 500).into(), (302, 220).into());
        let work_area = CoreRect::new(64, 0, 1216, 800);

        let (rendered, configured_local) =
            rail_status_popup_geometry(parent_origin, requested_local, work_area);

        assert_eq!(rendered, CoreRect::new(72, 572, 302, 220));
        assert_eq!(
            configured_local,
            Rectangle::new((72, 572).into(), (302, 220).into())
        );
        assert!(is_status_popup(PopupRole::Overlay, true, 302, 220));
        assert!(!is_status_popup(PopupRole::Overlay, true, 120, 36));
    }

    #[test]
    fn a_delayed_lock_report_sends_the_newest_state() {
        let state = AtomicBool::new(false);
        let order = Mutex::new(());
        // The unlock report starts only after the next lock.
        state.store(true, Ordering::SeqCst);
        let mut sent = Vec::new();
        send_latest(&state, &order, |locked| sent.push(locked));
        send_latest(&state, &order, |locked| {
            assert!(order.try_lock().is_err(), "another report runs meanwhile");
            sent.push(locked);
        });
        assert_eq!(sent, [true, true]);
    }

    #[test]
    fn finished_session_commands_are_collected_and_running_ones_stay() {
        let command = |program: &str| {
            Command::new(program)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap()
        };
        // "cat" runs until its input is closed.
        let mut commands = vec![
            (SessionAction::Restart, command("cat")),
            (SessionAction::PowerOff, command("false")),
            (SessionAction::Restart, command("cat")),
            (SessionAction::Logout, command("true")),
        ];
        let collected = |commands: &mut Vec<_>, left: usize| {
            let end = Instant::now() + Duration::from_secs(10);
            while commands.len() > left && Instant::now() < end {
                collect_session_commands(commands);
                thread::sleep(Duration::from_millis(5));
            }
        };
        collected(&mut commands, 2);
        assert!(
            commands
                .iter()
                .all(|(action, _)| *action == SessionAction::Restart)
        );
        assert_eq!(commands.len(), 2);
        drop(commands[0].1.stdin.take());
        collected(&mut commands, 1);
        assert_eq!(commands.len(), 1);
        drop(commands[0].1.stdin.take());
        collected(&mut commands, 0);
        assert!(commands.is_empty());
    }

    #[test]
    fn session_actions_map_only_to_bounded_commands() {
        assert_eq!(SessionAction::parse("lock"), Some(SessionAction::Lock));
        assert!(SessionAction::Lock.command(None).is_err());
        assert_eq!(
            SessionAction::Logout
                .command(Some(OsStr::new("962")))
                .unwrap(),
            (
                "loginctl",
                vec![OsString::from("terminate-session"), OsString::from("962")]
            )
        );
        assert_eq!(
            SessionAction::Restart.command(None).unwrap(),
            (
                "systemctl",
                vec!["reboot".into(), "--no-ask-password".into()]
            )
        );
        assert_eq!(
            SessionAction::PowerOff.command(None).unwrap(),
            (
                "systemctl",
                vec!["poweroff".into(), "--no-ask-password".into()]
            )
        );
        assert!(SessionAction::Logout.command(None).is_err());
        assert_eq!(SessionAction::parse("suspend"), None);
    }

    #[test]
    fn rail_clicks_preserve_panels_during_replacement() {
        assert!(!should_dismiss_overlay_popups(
            Some(SurfaceRole::Rail),
            false
        ));
        assert!(!should_dismiss_overlay_popups(None, true));
        assert!(should_dismiss_overlay_popups(
            Some(SurfaceRole::Empty),
            false
        ));
        assert!(should_dismiss_overlay_popups(
            Some(SurfaceRole::Client(WindowId(7))),
            false
        ));
        assert!(should_dismiss_overlay_popups(None, false));
    }

    #[test]
    fn primary_selection_is_transient_and_never_enters_clipboard_history() {
        assert!(selection_belongs_in_clipboard_history(
            SelectionTarget::Clipboard
        ));
        assert!(!selection_belongs_in_clipboard_history(
            SelectionTarget::Primary
        ));
    }

    #[test]
    fn clipboard_notice_requires_an_explicit_nonempty_offer() {
        let types = vec!["text/plain;charset=utf-8".to_owned()];
        assert!(clipboard_copy_notice(
            SelectionTarget::Clipboard,
            Some(&types)
        ));
        assert!(!clipboard_copy_notice(
            SelectionTarget::Primary,
            Some(&types)
        ));
        assert!(!clipboard_copy_notice(SelectionTarget::Clipboard, None));
        assert!(!clipboard_copy_notice(
            SelectionTarget::Clipboard,
            Some(&[])
        ));
        assert!(clipboard_copy_notice(
            SelectionTarget::Clipboard,
            Some(&["x-kde-passwordManagerHint".to_owned()]),
        ));
    }

    #[test]
    fn a_copy_from_a_password_manager_never_enters_clipboard_history() {
        let text = "text/plain;charset=utf-8".to_owned();
        assert!(!selection_is_a_password(std::slice::from_ref(&text)));
        assert!(selection_is_a_password(&[
            text,
            "x-kde-passwordManagerHint".to_owned()
        ]));
    }

    #[test]
    fn modal_surface_commit_damages_the_complete_scrim() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let dialog = CoreRect::new(420, 220, 460, 300);

        assert_eq!(
            surface_role_damage(SurfaceRole::Modal(SurfaceId(1)), Some(dialog), size),
            core_rect(size)
        );
        assert_eq!(
            surface_role_damage(SurfaceRole::Client(WindowId(1)), Some(dialog), size),
            dialog
        );
    }

    #[test]
    fn rail_tooltips_are_not_workflow_panels() {
        assert!(is_workflow_panel(
            PopupRole::Overlay,
            true,
            outpost_tokens::PANEL_WIDTH + 2,
            outpost_tokens::PANEL_HEIGHT + 2,
        ));
        assert!(!is_workflow_panel(PopupRole::Overlay, true, 92, 36,));
        assert!(!is_workflow_panel(
            PopupRole::Client(WindowId(1)),
            true,
            outpost_tokens::PANEL_WIDTH + 2,
            outpost_tokens::PANEL_HEIGHT + 2,
        ));
        assert!(!is_workflow_panel(
            PopupRole::Overlay,
            false,
            outpost_tokens::PANEL_WIDTH + 2,
            outpost_tokens::PANEL_HEIGHT + 2,
        ));
    }

    #[test]
    fn rail_preserves_application_identity_without_paths_or_state_delimiters() {
        for id in [
            "com.google.Chrome",
            "google-chrome",
            "Slack",
            "Bambu Studio",
            "obs",
            "org.example.SoftwareLab",
        ] {
            assert_eq!(super::window_icon_name(id), id);
        }
        for id in [
            "",
            "../icon",
            "/tmp/icon",
            "bad\tfield",
            "bad\nfield",
            &"x".repeat(256),
        ] {
            assert_eq!(
                super::window_icon_name(id),
                "application-x-executable-symbolic"
            );
        }
    }

    #[test]
    fn dismissing_a_notification_never_clicks_what_is_behind_it() {
        use super::{NotificationButtonAction::*, notification_button_action};
        use smithay::backend::input::ButtonState::{Pressed, Released};
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        let mut held = std::collections::HashSet::new();
        let mut action =
            |button, state, over| notification_button_action(&mut held, button, state, over);
        // The notification is gone, or the pointer has left it, at the release.
        assert_eq!(action(LEFT, Pressed, true), Activate);
        assert_eq!(action(LEFT, Released, false), Consume);
        // The next click there belongs to what is behind it.
        assert_eq!(action(LEFT, Pressed, false), Pass);
        assert_eq!(action(LEFT, Released, false), Pass);
        // A slider drag that ends over a notification still ends in the shell,
        // also when another button goes down on the notification meanwhile.
        assert_eq!(action(LEFT, Pressed, false), Pass);
        assert_eq!(action(RIGHT, Pressed, true), Activate);
        assert_eq!(action(LEFT, Released, true), Pass);
        assert_eq!(action(RIGHT, Released, true), Consume);
        // A lost release does not swallow the release of a later click.
        assert_eq!(action(LEFT, Pressed, true), Activate);
        assert_eq!(action(LEFT, Pressed, false), Pass);
        assert_eq!(action(LEFT, Released, false), Pass);
    }

    #[test]
    fn running_games_use_their_launcher_icons() {
        for name in ["Solitaire", "Pinball", "Minesweeper"] {
            let id = format!("org.resf.Outpost.{name}");
            assert_eq!(
                super::window_icon_name(&id),
                format!("outpost-{}", name.to_ascii_lowercase())
            );
        }
    }

    #[test]
    fn shell_launch_protocol_accepts_only_supported_applications() {
        assert_eq!(
            LaunchApplication::parse("terminal"),
            Some(LaunchApplication::Terminal)
        );
        assert_eq!(
            LaunchApplication::parse("browser"),
            Some(LaunchApplication::Browser)
        );
        assert_eq!(
            LaunchApplication::parse("files"),
            Some(LaunchApplication::Files)
        );
        assert_eq!(
            LaunchApplication::parse("text-editor"),
            Some(LaunchApplication::TextEditor)
        );
        assert_eq!(
            LaunchApplication::parse("minesweeper"),
            Some(LaunchApplication::Minesweeper)
        );
        assert_eq!(
            LaunchApplication::parse("pinball"),
            Some(LaunchApplication::Pinball)
        );
        assert_eq!(
            LaunchApplication::parse("software"),
            Some(LaunchApplication::Software)
        );
        assert_eq!(LaunchApplication::parse("arbitrary-command"), None);
    }

    #[test]
    fn content_frames_coalesce_but_input_remains_immediate() {
        let now = Instant::now();
        let next = now + CONTENT_FRAME_INTERVAL;
        assert_eq!(frame_pacing_wait(now, next, false), CONTENT_FRAME_INTERVAL);
        assert_eq!(frame_pacing_wait(now, next, true), Duration::ZERO);
        assert_eq!(
            frame_pacing_wait(next + Duration::from_millis(1), next, false),
            Duration::ZERO
        );
    }

    #[test]
    fn screensaver_cadence_does_not_drift_with_render_completion() {
        let start = Instant::now();
        let interval = SCREENSAVER_FRAME_INTERVAL;
        for frame in 0..120u32 {
            let slot = start + interval * frame;
            for jitter in [0, 1, 4, 10, 15] {
                assert_eq!(
                    next_screensaver_frame(start, slot + Duration::from_millis(jitter)),
                    slot + interval,
                );
            }
        }
        // Slow frames skip missed slots; no zero-delay catch-up or accumulated drift.
        let late = start + interval * 8 + Duration::from_millis(3);
        assert_eq!(next_screensaver_frame(start, late), start + interval * 9);
        assert_eq!(
            next_screensaver_frame(start, start + interval),
            start + interval * 2
        );
    }

    #[test]
    fn screensaver_frames_are_bounded_without_delaying_wake_input() {
        let now = Instant::now();
        let next = now + SCREENSAVER_FRAME_INTERVAL;
        assert!(defer_screensaver_frame(
            now, next, true, false, false, false,
        ));
        assert!(!defer_screensaver_frame(
            now, next, true, false, false, true,
        ));
        assert!(defer_screensaver_frame(now, next, true, true, false, false,));
        assert!(!defer_screensaver_frame(now, next, true, true, true, false,));
        assert!(!defer_screensaver_frame(
            next, next, true, false, false, false,
        ));
    }

    #[test]
    fn repeated_settings_damage_blends_every_pixel_once() {
        let size = Size::from((12, 10));
        let full = Rectangle::from_size(size);
        let frames = [
            vec![full, full, Rectangle::new((2, 2).into(), (5, 5).into())],
            vec![
                Rectangle::new((-2, -1).into(), (7, 6).into()),
                Rectangle::new((3, 3).into(), (6, 5).into()),
                Rectangle::new((7, 0).into(), (7, 10).into()),
                Rectangle::new((30, 30).into(), (2, 2).into()),
            ],
            vec![],
        ];
        for input in frames {
            let output = disjoint_output_damage(input.clone(), size);
            for y in 0..size.h {
                for x in 0..size.w {
                    let point = Point::from((x, y));
                    let expected = usize::from(input.iter().any(|r| r.contains(point)));
                    let actual = output.iter().filter(|r| r.contains(point)).count();
                    assert_eq!(actual, expected, "pixel {x},{y}: {output:?}");
                }
            }
            assert!(output.iter().all(|r| r.intersection(full) == Some(*r)));
            assert_eq!(disjoint_output_damage(output.clone(), size), output);
        }
    }

    #[test]
    fn queued_damage_for_the_inactive_scanout_schedules_a_followup_frame() {
        assert!(compositor_frame_needed(false, false, true));
        assert!(!compositor_frame_needed(false, false, false));
    }

    #[test]
    fn startup_scanout_is_an_unbranded_canvas_until_the_scene_renders() {
        let pitch = 3 * 4;
        let mut pixels = vec![0xff; pitch * 2];
        paint_startup_canvas(&mut pixels, pitch, 2, 2);

        let (red, green, blue) = (0, 0, 0);
        for row in pixels.chunks_exact(pitch) {
            assert_eq!(&row[..8], &[blue, green, red, 0, blue, green, red, 0]);
            assert_eq!(&row[8..], &[0, 0, 0, 0]);
        }
    }

    #[test]
    fn default_startup_contains_no_demo_applications() {
        assert!(DEFAULT_STARTUP_APPLICATIONS.is_empty());
        assert!(LEGACY_DEMO_PATHS.contains(&"/run/user/1000/outpost-live.html"));
        assert!(LEGACY_DEMO_PATHS.contains(&"/run/user/1000/outpost-terminal-grid"));
        assert!(overview_is_ready(1, 1, 1));
        assert!(!overview_is_ready(0, 1, 1));
        assert!(!overview_is_ready(1, 0, 1));
        assert!(!overview_is_ready(0, 0, 0));
    }

    #[test]
    fn rail_preview_dims_only_other_windows_and_their_popups() {
        let selected = WindowId(1);
        let other = WindowId(2);
        assert!(!preview_dims_target(None, SceneTarget::Client(other)));
        assert!(!preview_dims_target(
            Some(selected),
            SceneTarget::Client(selected)
        ));
        assert!(preview_dims_target(
            Some(selected),
            SceneTarget::Client(other)
        ));
        assert!(preview_dims_target(
            Some(selected),
            SceneTarget::Popup {
                surface: SurfaceId(1),
                owner: other
            }
        ));
        for target in [
            SceneTarget::Rail,
            SceneTarget::Wallpaper,
            SceneTarget::Overlay(SurfaceId(1)),
        ] {
            assert!(!preview_dims_target(Some(selected), target));
        }
    }

    #[test]
    fn client_window_borders_are_thin_and_inside_authoritative_geometry() {
        let geometry = CoreRect::new(72, 0, 1208, 800);
        let borders = window_border_rects(geometry);

        assert_eq!(borders[0], CoreRect::new(72, 0, 1208, 1));
        assert_eq!(borders[1], CoreRect::new(72, 799, 1208, 1));
        assert_eq!(borders[2], CoreRect::new(72, 0, 1, 800));
        assert_eq!(borders[3], CoreRect::new(1279, 0, 1, 800));
        assert!(borders.iter().all(|border| {
            border.x >= geometry.x
                && border.y >= geometry.y
                && border.right() <= geometry.right()
                && border.bottom() <= geometry.bottom()
        }));
        let palette = outpost_tokens::workspace_palette(
            outpost_tokens::Theme::Horizon,
            outpost_tokens::Accent::Amber,
            outpost_tokens::Appearance::Dark,
            Some(outpost_tokens::WorkspaceTint(26, 135, 167)),
        );
        assert_eq!(window_border_color(true, palette), palette.focus);
        assert_eq!(
            window_border_color(false, palette),
            outpost_tokens::Color(
                palette.text_muted.0,
                palette.text_muted.1,
                palette.text_muted.2,
                100
            )
        );
        assert_ne!(
            window_border_color(true, palette),
            outpost_tokens::FOCUS_BORDER
        );
    }

    #[test]
    fn parallel_scenic_tiles_match_the_single_frame_renderer() {
        let mut tiled = ScreensaverTileRenderer::default();
        tiled.start(3).unwrap();
        for kind in 0..5 {
            let request = screensaver_worker::Request {
                width: 1280,
                height: 801,
                kind,
                millis: 12345,
                reduced: false,
            };
            let expected = render_screensaver_rows(request, 0, request.height).unwrap();
            let actual = tiled.render(request).unwrap();
            assert_eq!(actual.len(), expected.len());
            let worst = actual
                .iter()
                .zip(&expected)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(
                worst <= 2,
                "scene {kind} tile seam or rendering mismatch: {worst}"
            );
        }
    }

    #[test]
    fn hover_fade_reuses_card_pixels_and_bounds_include_glow() {
        let mut frame = OverviewHoverFrame {
            summary: OverviewWorkspaceSummary {
                workspace: 0,
                title: "Workspace 1".into(),
                editing_title: false,
                title_selection: None,
                profile: WorkspaceProfile::HostAccess,
                root_access: RootAccess::Allowed,
                network_access: NetworkAccess::Enabled,
            },
            stats: OverviewWorkspaceStats::default(),
            opacity_percent: 1,
        };
        let original = frame.clone();
        frame.opacity_percent = 99;
        assert!(same_hover_content(Some(&original), Some(&frame)));
        assert!(!same_hover_content(Some(&frame), None));
        frame.stats.app_count = 1;
        assert!(!same_hover_content(Some(&original), Some(&frame)));
        let size = (1965, 822).into();
        let active = [true, true];
        let (bounds, _) = create_overview_hover_overlay(size, 1.75, &active, &frame)
            .unwrap()
            .unwrap();
        let card = smithay_rect(overview_card_frame(overview_layout(size, &active)[0].0))
            .to_physical_precise_round(1.75);
        assert_eq!(bounds.intersection(card), Some(card));
        assert!(bounds.loc.x <= card.loc.x - 42);
        assert!(bounds.size.w * bounds.size.h < 2_000_000);
        assert!(
            create_overview_hover_overlay(size, 1.75, &[false, true], &frame)
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn overview_chrome_preserves_immutable_wallpaper_pixels() {
        let size = Size::<i32, Physical>::from((640, 400));
        let mut wallpaper = create_overview_wallpaper(size, "ember-reach").unwrap();
        let original = wallpaper.data().unwrap().to_vec();
        for _ in 0..2 {
            create_overview_chrome(
                size,
                size,
                1.0,
                &wallpaper,
                (0, 0).into(),
                OverviewChromeState {
                    tint: workspace_tint("ember-reach"),
                    captions: vec![
                        ("Workspace A".into(), "Host Access".into(), 1),
                        ("Workspace B".into(), "Sandboxed".into(), 0),
                    ],
                    active: vec![true, true],
                },
            )
            .unwrap();
        }
        assert_eq!(&*wallpaper.data().unwrap(), original.as_slice());
        let mut alternate = create_overview_wallpaper(size, "aurora-fold").unwrap();
        assert_ne!(&*alternate.data().unwrap(), original.as_slice());
    }

    #[test]
    fn scanout_damage_copy_preserves_padding_and_untouched_pixels() {
        let size = Size::<i32, Physical>::from((5, 4));
        let pitch = 32; // Hardware rows can be padded beyond width * 4.
        let pixels = (0..pitch * 4).map(|n| n as u8).collect::<Vec<_>>();
        let mut scanout = vec![255; pixels.len()];
        copy_scanout_damage(
            &pixels,
            &mut scanout,
            pitch,
            size,
            &[
                Rectangle::new((-2, 1).into(), (4, 2).into()),
                Rectangle::new((4, 3).into(), (8, 8).into()),
            ],
        );
        for y in 0..4 {
            for x in 0..pitch {
                let copied = ((y == 1 || y == 2) && x < 8) || (y == 3 && (16..20).contains(&x));
                assert_eq!(
                    scanout[y * pitch + x],
                    if copied { pixels[y * pitch + x] } else { 255 }
                );
            }
        }
    }

    #[test]
    fn modal_scrim_covers_the_scaled_work_area() {
        let work_area = CoreRect::new(132, 0, 1404, 864);
        let scale = 1.25;
        let scrim = solid_color_rect_element(work_area, scale, [0.0, 0.0, 0.0, 0.7]);

        assert_eq!(
            scrim.geometry(scale.into()),
            smithay_rect(work_area).to_physical_precise_round(scale)
        );
    }

    #[test]
    fn default_pointer_cursor_is_visible_and_transparent_outside_its_shape() {
        let pixels = default_cursor_pixels();
        assert_eq!(pixels.len(), CURSOR_WIDTH * CURSOR_HEIGHT * 4);
        assert!(pixels.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
        assert!(pixels.iter().skip(3).step_by(4).any(|alpha| *alpha == 0));
    }

    #[test]
    fn default_pointer_cursor_has_a_classic_arrow_tip_and_stem() {
        let pixels = default_cursor_pixels();
        let pixel = |x: usize, y: usize| {
            let offset = (y * CURSOR_WIDTH + x) * 4;
            &pixels[offset..offset + 4]
        };

        assert_eq!(pixel(0, 0), [48, 48, 48, 255]);
        assert_eq!(pixel(2, 4), [244, 244, 244, 255]);
        assert_eq!(pixel(8, 18), [48, 48, 48, 255]);
        assert_eq!(pixel(18, 18), [0, 0, 0, 0]);
    }

    #[test]
    fn floating_resize_edges_select_directional_cursors() {
        assert_eq!(
            cursor_shape_for_resize_edge(xdg_toplevel::ResizeEdge::Left),
            CursorShape::HorizontalResize
        );
        assert_eq!(
            cursor_shape_for_resize_edge(xdg_toplevel::ResizeEdge::Bottom),
            CursorShape::VerticalResize
        );
        assert_eq!(
            cursor_shape_for_resize_edge(xdg_toplevel::ResizeEdge::TopLeft),
            CursorShape::DiagonalNwSeResize
        );
        assert_eq!(
            cursor_shape_for_resize_edge(xdg_toplevel::ResizeEdge::TopRight),
            CursorShape::DiagonalNeSwResize
        );
    }

    #[test]
    fn resize_cursors_are_visible_and_centered_on_the_resize_edge() {
        for shape in [
            CursorShape::HorizontalResize,
            CursorShape::VerticalResize,
            CursorShape::DiagonalNwSeResize,
            CursorShape::DiagonalNeSwResize,
        ] {
            let pixels = resize_cursor_pixels(shape);
            assert_eq!(pixels.len(), CURSOR_WIDTH * CURSOR_HEIGHT * 4);
            assert!(pixels.iter().skip(3).step_by(4).any(|alpha| *alpha == 255));
            assert!(pixels.iter().skip(3).step_by(4).any(|alpha| *alpha == 0));
            assert_eq!(
                compositor_cursor_location((320.0, 240.0).into(), shape),
                (308.0, 228.0).into()
            );
        }
    }

    #[test]
    fn overview_always_uses_the_outpost_arrow_cursor() {
        assert!(overview_uses_default_cursor(ViewMode::Overview));
        assert!(!overview_uses_default_cursor(ViewMode::Workspace(0)));
    }

    #[test]
    fn overview_never_routes_pointer_focus_into_live_workspace_windows() {
        assert!(!workspace_pointer_routing_enabled(ViewMode::Overview));
        assert!(workspace_pointer_routing_enabled(ViewMode::Workspace(0)));
    }

    #[test]
    fn a_view_transition_blocks_a_key_press_but_never_a_release() {
        use smithay::backend::input::KeyState;
        assert!(transition_blocks_key(true, KeyState::Pressed));
        assert!(!transition_blocks_key(true, KeyState::Released));
        assert!(!transition_blocks_key(false, KeyState::Pressed));
    }

    #[test]
    fn overview_transition_release_cannot_consume_the_next_workspace_click() {
        assert!(!release_finishes_intercepted_transition(
            ButtonState::Pressed
        ));
        assert!(release_finishes_intercepted_transition(
            ButtonState::Released
        ));
        assert!(transition_blocks_pointer_button(
            true,
            ViewMode::Workspace(0),
            true,
            ButtonState::Released,
        ));
        assert!(!transition_blocks_pointer_button(
            true,
            ViewMode::Workspace(0),
            false,
            ButtonState::Pressed,
        ));
        assert!(!transition_blocks_pointer_button(
            false,
            ViewMode::Workspace(0),
            false,
            ButtonState::Pressed,
        ));
    }

    #[test]
    fn cursor_damage_is_clipped_to_the_output() {
        let size = Size::<i32, Physical>::from((1280, 800));
        assert_eq!(
            cursor_damage((0.0, 0.0).into(), size, 1.0),
            Some(Rectangle::new((0, 0).into(), (64, 64).into()))
        );
        assert_eq!(
            cursor_damage((640.0, 400.0).into(), size, 1.0),
            Some(Rectangle::new((608, 368).into(), (96, 96).into()))
        );
    }

    #[test]
    fn drag_icon_damage_follows_the_pointer_and_is_clipped() {
        let size = Size::<i32, Physical>::from((1280, 800));
        assert_eq!(
            dnd_icon_damage((0.0, 0.0).into(), size, 1.0),
            Some(Rectangle::new((0, 0).into(), (352, 96).into()))
        );
        assert_eq!(
            dnd_icon_damage((640.0, 400.0).into(), size, 1.0),
            Some(Rectangle::new((608, 368).into(), (384, 128).into()))
        );
        assert_eq!(
            dnd_icon_origin((640.0, 400.0).into()),
            Point::from((650, 410))
        );
    }

    #[test]
    fn navigation_uses_overview_scoped_workspace_keysyms() {
        assert_eq!(DEFAULT_VIEW_MODE, ViewMode::Overview);
        assert_eq!(
            navigation_shortcut(ViewMode::Workspace(0), 2, keysyms::KEY_space, true, true,),
            Some(ViewMode::Overview)
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 2, keysyms::KEY_1, true, false),
            Some(ViewMode::Workspace(0))
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 2, keysyms::KEY_2, true, false),
            Some(ViewMode::Workspace(1))
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 19, keysyms::KEY_q, true, false),
            Some(ViewMode::Workspace(9))
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 19, keysyms::KEY_p, true, false),
            Some(ViewMode::Workspace(18))
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 2, keysyms::KEY_3, true, false),
            None
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Workspace(0), 2, keysyms::KEY_2, true, false),
            None
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 2, keysyms::KEY_1, true, true),
            None
        );
        assert_eq!(
            navigation_shortcut(ViewMode::Overview, 2, keysyms::KEY_1, false, false),
            None
        );
        assert_eq!(
            active_navigation_shortcut(
                ViewMode::Overview,
                &[false, true],
                keysyms::KEY_1,
                true,
                false,
            ),
            Some(ViewMode::Workspace(1))
        );
    }

    #[test]
    fn overview_hover_and_close_share_the_card_geometry() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let (viewport, workspace) = overview_layout(size, &[true, true])[1];
        let frame = overview_card_frame(viewport);
        let frame_point = Point::from((
            f64::from(frame.x + frame.width / 2),
            f64::from(frame.y + frame.height / 2),
        ));
        let close = overview_close_rect(viewport);
        let close_point = Point::from((
            f64::from(close.x + close.width / 2),
            f64::from(close.y + close.height / 2),
        ));

        assert_eq!(workspace, 1);
        let host = OverviewWorkspaceSummary {
            workspace,
            title: "Workspace 2".to_owned(),
            editing_title: false,
            title_selection: None,
            profile: WorkspaceProfile::HostAccess,
            root_access: RootAccess::Allowed,
            network_access: NetworkAccess::Enabled,
        };
        assert_eq!(host.profile_label(), "Host Access");
        assert_eq!(host.root_label(), "Root escalation allowed");
        assert_eq!(host.network_label(), "Network on");
        assert_eq!(format_memory_kib(512), "512 KiB");
        assert_eq!(format_memory_kib(1536), "2 MiB");
        assert_eq!(format_memory_kib(1_572_864), "1.5 GiB");
        let airgapped = OverviewWorkspaceSummary {
            network_access: NetworkAccess::Disabled,
            ..host.clone()
        };
        assert_eq!(airgapped.root_label(), "Root escalation allowed");
        assert_eq!(airgapped.network_label(), "Airgapped");
        let blocked = OverviewWorkspaceSummary {
            profile: WorkspaceProfile::Sandboxed,
            root_access: RootAccess::Blocked,
            ..host.clone()
        };
        assert_eq!(blocked.profile_label(), "Sandboxed");
        assert_eq!(blocked.root_label(), "Root blocked");
        let now = Instant::now();
        let fade_in = OverviewHoverAnimation {
            summary: host,
            started_at: now,
            from_opacity: 0.0,
            to_opacity: 1.0,
        };
        assert_eq!(fade_in.opacity_at(now), 0.0);
        assert!((fade_in.opacity_at(now + OVERVIEW_HOVER_FADE_DURATION / 2) - 0.5).abs() < 0.001);
        assert_eq!(fade_in.opacity_at(now + OVERVIEW_HOVER_FADE_DURATION), 1.0);
        let fade_out = OverviewHoverAnimation {
            from_opacity: 1.0,
            to_opacity: 0.0,
            ..fade_in
        };
        assert!((fade_out.opacity_at(now + OVERVIEW_HOVER_FADE_DURATION / 2) - 0.5).abs() < 0.001);
        assert_eq!(OVERVIEW_HOVER_SCRIM_ALPHA, 0.46);
        assert_eq!(OVERVIEW_CARD_INSET, 3);
        assert_eq!(frame.x, viewport.x - OVERVIEW_CARD_INSET);
        assert_eq!(frame.y, viewport.y - OVERVIEW_CARD_INSET);
        assert_eq!(frame.width, viewport.width + OVERVIEW_CARD_INSET * 2);
        assert_eq!(frame.height, viewport.height + OVERVIEW_CARD_INSET * 2);
        assert_eq!(OVERVIEW_HOVER_GLOW_SPREAD, 24);
        assert!(overview_hover_glow_alpha(2) > overview_hover_glow_alpha(12));
        assert!(overview_hover_glow_alpha(12) > overview_hover_glow_alpha(24));
        assert!((overview_hover_glow_alpha(2) - 0.040).abs() < f64::EPSILON);
        assert!((overview_hover_glow_alpha(24) - 0.003).abs() < f64::EPSILON);
        assert_eq!(overview_card_border(true), (outpost_tokens::ACCENT, 3.0));
        assert_eq!(
            overview_card_border(false),
            (outpost_tokens::ACCENT_SUBTLE, 1.5)
        );
        assert_eq!(overview_card_hit(size, &[true, true], frame_point), Some(1));
        assert_eq!(
            overview_close_hit(size, &[true, true], close_point, 0x110),
            Some(1)
        );
        assert_eq!(
            overview_close_hit(size, &[true, true], close_point, 0x111),
            None
        );
        assert_eq!(
            overview_close_hit(size, &[false, true], close_point, 0x110),
            None
        );
    }

    #[test]
    fn workspace_resource_stats_parse_proc_and_follow_the_supervisor_tree() {
        let (total_ticks, logical_cpus) = parse_system_cpu_stat(
            "cpu  10 20 30 40 50 60 70 80 90 100\n\
             cpu0 1 2 3 4 5 6 7 8 9 10\n\
             cpu1 1 2 3 4 5 6 7 8 9 10\n\
             intr 0\n",
        )
        .expect("system CPU statistics should parse");
        assert_eq!(total_ticks, 360);
        assert_eq!(logical_cpus, 2);
        assert_eq!(
            parse_process_stat("42 (app worker) S 7 0 0 0 0 0 0 0 0 0 11 13 0 0"),
            Some(ProcessStat {
                command: "app worker".to_owned(),
                parent_pid: 7,
                cpu_ticks: 24,
            })
        );
        assert_eq!(
            parse_process_memory_kib("Name:\tapp\nVmRSS:\t  4096 kB\n"),
            4096
        );

        let processes = HashMap::from([
            (
                100,
                ProcessStat {
                    command: "outpost-workspace-launcher".to_owned(),
                    parent_pid: 1,
                    cpu_ticks: 1,
                },
            ),
            (
                101,
                ProcessStat {
                    command: "outpost-workspace-supervisor".to_owned(),
                    parent_pid: 100,
                    cpu_ticks: 2,
                },
            ),
            (
                102,
                ProcessStat {
                    command: "ptyxis".to_owned(),
                    parent_pid: 101,
                    cpu_ticks: 3,
                },
            ),
            (
                103,
                ProcessStat {
                    command: "shell".to_owned(),
                    parent_pid: 102,
                    cpu_ticks: 4,
                },
            ),
            (
                200,
                ProcessStat {
                    command: "unrelated".to_owned(),
                    parent_pid: 1,
                    cpu_ticks: 99,
                },
            ),
        ]);
        assert_eq!(
            process_tree_members(100, &processes),
            HashSet::from([100, 101, 102, 103])
        );
        assert_eq!(workspace_supervisor_pid(100, &processes), 101);
        assert_eq!(
            workspace_for_process_tree(103, [(0, 100)], &processes),
            Some(0)
        );
        assert_eq!(
            workspace_for_process_tree(200, [(0, 100)], &processes),
            None
        );
        assert_eq!(
            workspace_for_process_tree(103, [(1, 200), (0, 100)], &processes),
            Some(0)
        );
        let (workload_processes, app_count) = workspace_workload_members(101, &processes);
        assert_eq!(app_count, 1);
        assert_eq!(
            workload_processes.into_iter().collect::<HashSet<_>>(),
            HashSet::from([102, 103])
        );

        let previous = WorkspaceResourceSample {
            total_cpu_ticks: 1_000,
            workspace_cpu_ticks: 100,
            cpu_tenths_percent: None,
            memory_kib: 0,
            app_count: 1,
            process_count: 1,
        };
        assert_eq!(
            cpu_tenths_percent(
                previous,
                ProcessResourceSnapshot {
                    total_cpu_ticks: 1_400,
                    workspace_cpu_ticks: 120,
                    memory_kib: 0,
                    logical_cpus: 4,
                    app_count: 1,
                    process_count: 1,
                },
            ),
            Some(200)
        );
    }

    #[test]
    fn bundled_workspace_tint_comes_from_actual_artwork() {
        for selection in ["frostline-station", "ember-reach", "default"] {
            let mut image = load_background_surface(
                selection,
                include_bytes!("../../../design/backgrounds/workspace-wallpaper.png"),
            )
            .unwrap();
            assert_eq!(
                workspace_tint(selection),
                sample_surface_tint(&mut image, outpost_tokens::WorkspaceTint(27, 91, 83))
            );
        }
        assert_ne!(
            workspace_tint("frostline-station"),
            workspace_tint("ember-reach")
        );
    }

    #[test]
    fn graphite_current_keeps_global_and_workspace_palettes_neutral() {
        let tint = workspace_tint("graphite-current");
        assert_eq!(tint.0, tint.1);
        assert_eq!(tint.1, tint.2);
        for appearance in [
            outpost_tokens::Appearance::Dark,
            outpost_tokens::Appearance::Light,
        ] {
            let palette = outpost_tokens::workspace_palette(
                outpost_tokens::Theme::default(),
                outpost_tokens::Accent::default(),
                appearance,
                Some(tint),
            );
            for color in [
                palette.canvas,
                palette.rail,
                palette.surface,
                palette.accent,
                palette.focus,
            ] {
                assert_eq!(color.0, color.1);
                assert_eq!(color.1, color.2);
            }
        }
    }

    #[test]
    fn imported_background_tint_sampling_is_bounded_and_neutral_safe() {
        let fallback = outpost_tokens::WorkspaceTint(27, 91, 83);
        let mut colored = cairo::ImageSurface::create(cairo::Format::ARgb32, 96, 96).unwrap();
        {
            let context = cairo::Context::new(&colored).unwrap();
            context.set_source_rgb(0.8, 0.2, 0.1);
            context.paint().unwrap();
        }
        let tint = sample_surface_tint(&mut colored, fallback);
        assert!(tint.0 > tint.1);
        assert!(tint.1 > tint.2);

        let mut neutral = cairo::ImageSurface::create(cairo::Format::ARgb32, 96, 96).unwrap();
        {
            let context = cairo::Context::new(&neutral).unwrap();
            context.set_source_rgb(0.4, 0.4, 0.4);
            context.paint().unwrap();
        }
        assert_eq!(
            sample_surface_tint(&mut neutral, fallback),
            outpost_tokens::WorkspaceTint(102, 102, 102)
        );
        for value in [0.0, 1.0] {
            let context = cairo::Context::new(&neutral).unwrap();
            context.set_source_rgb(value, value, value);
            context.paint().unwrap();
            drop(context);
            let tint = sample_surface_tint(&mut neutral, fallback);
            assert_eq!(tint.0, tint.1);
            assert_eq!(tint.1, tint.2);
        }
        let mut transparent = cairo::ImageSurface::create(cairo::Format::ARgb32, 8, 8).unwrap();
        assert_eq!(sample_surface_tint(&mut transparent, fallback), fallback);
    }

    #[test]
    fn permission_request_identifiers_fail_closed() {
        assert_eq!(parse_permission_request_id("42"), Ok(42));
        assert!(parse_permission_request_id("0").is_err());
        assert!(parse_permission_request_id("not-a-number").is_err());
        assert_eq!(
            portal_workspace_capability(Capability::Camera),
            Some(WorkspaceCapability::Camera)
        );
        assert_eq!(
            portal_workspace_capability(Capability::ScreenCast),
            Some(WorkspaceCapability::ScreenSharing)
        );
        assert_eq!(
            portal_workspace_capability(Capability::SaveFile),
            Some(WorkspaceCapability::PersistentStorage)
        );
        assert_eq!(portal_workspace_capability(Capability::OpenFile), None);
    }

    #[test]
    fn screensaver_preview_ignores_movement_and_consumes_a_complete_exit_click() {
        let mut preview = ScreensaverPreview {
            kind: ScreensaverKind::EmberField,
            started_at: Instant::now(),
            exit_button_pressed: false,
        };
        // Motion, scrolling and keyboard input cannot dismiss a preview.
        assert!(!preview.dismisses_on_input(None));
        // Releasing the click that opened the preview does not close it.
        assert!(!preview.dismisses_on_input(Some(ButtonState::Released)));
        assert!(!preview.dismisses_on_input(None));
        assert!(!preview.dismisses_on_input(Some(ButtonState::Pressed)));
        assert!(!preview.dismisses_on_input(None));
        // Consume both halves of the exit click before restoring Settings.
        assert!(preview.dismisses_on_input(Some(ButtonState::Released)));
        assert!(!preview.dismisses_on_input(Some(ButtonState::Released)));
    }

    #[test]
    fn overview_layout_accepts_more_than_two_workspaces() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let active = vec![true, true, true, true, true];
        let views = overview_layout(size, &active);
        assert_eq!(views.len(), 5);
        assert_eq!(
            views.iter().map(|(_, index)| *index).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4]
        );
        assert!(
            views
                .iter()
                .all(|(view, _)| view.width > 0 && view.height > 0)
        );
    }

    #[test]
    fn desktop_zoom_uses_readable_resolution_defaults_and_supported_steps() {
        assert_eq!(automatic_zoom_for_resolution(1280, 1024), 100);
        assert_eq!(automatic_zoom_for_resolution(1920, 1080), 100);
        assert_eq!(automatic_zoom_for_resolution(2560, 1440), 125);
        assert_eq!(automatic_zoom_for_resolution(3200, 1800), 150);
        assert_eq!(automatic_zoom_for_resolution(3840, 2160), 175);
        assert_eq!(parse_zoom_percent("250"), Some(250));
        assert_eq!(parse_zoom_percent("110"), None);
        for (percent, expected) in [
            (100, (3840, 2160)),
            (125, (3072, 1728)),
            (150, (2560, 1440)),
            (175, (2194, 1234)),
            (200, (1920, 1080)),
            (225, (1707, 960)),
            (250, (1536, 864)),
        ] {
            assert_eq!(
                logical_output_size((3840, 2160).into(), percent),
                expected.into()
            );
        }
    }

    #[test]
    fn launched_gtk_clients_inherit_the_generated_mineral_theme() {
        let mut command = Command::new("true");
        configure_gtk_theme(&mut command);
        let environment = command
            .get_envs()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect::<HashMap<_, _>>();

        assert!(!environment.contains_key("GTK_THEME"));
        assert_eq!(
            environment.get("GTK_USE_PORTAL"),
            Some(&Some("1".to_owned()))
        );
        assert_eq!(
            environment.get("XDG_DATA_DIRS"),
            Some(&Some(format!(
                "{}:/usr/local/share:/usr/share",
                outpost_tokens::gtk_theme_data_dir().display()
            )))
        );
        assert_eq!(
            desktop_setting_values(AppearanceMode::Dark),
            ("prefer-dark", "Outpost", "dark", "dark")
        );
        assert_eq!(
            desktop_setting_values(AppearanceMode::Light),
            ("default", "Outpost-Light", "light", "light")
        );
    }

    #[test]
    fn portal_activation_environment_names_the_outpost_wayland_session() {
        assert_eq!(
            activation_environment(OsStr::new("wayland-7")),
            vec![
                "WAYLAND_DISPLAY=wayland-7",
                "XDG_CURRENT_DESKTOP=Outpost",
                "XDG_SESSION_DESKTOP=outpost",
                "XDG_SESSION_TYPE=wayland",
            ]
        );
    }

    #[test]
    fn greeter_starts_black_instead_of_exposing_workspace_artwork() {
        let mut buffers =
            create_workspace_buffers((64, 40).into(), 0, "nomad-trail", true).unwrap();
        buffers
            .wallpaper
            .render()
            .draw(|pixels| {
                assert_eq!(pixels.len(), 64 * 40 * 4);
                assert!(pixels.iter().all(|byte| *byte == 0));
                Ok::<_, std::convert::Infallible>(Vec::new())
            })
            .unwrap();
    }

    #[test]
    fn greeter_does_not_start_authenticated_desktop_portals() {
        assert!(!should_publish_portal_environment(true));
        assert!(should_publish_portal_environment(false));
    }

    #[test]
    fn portal_refresh_is_dispatched_without_waiting_for_portal_startup() {
        let (started_sender, started_receiver) = std::sync::mpsc::channel();
        let (release_sender, release_receiver) = std::sync::mpsc::channel();

        spawn_background("outpost-portal-refresh", move || {
            started_sender.send(()).unwrap();
            release_receiver.recv().unwrap();
        })
        .unwrap();

        started_receiver
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        release_sender.send(()).unwrap();
    }

    #[test]
    fn launched_firefox_inherits_display_scale_and_normal_density() {
        let preferences = firefox_user_js();
        assert!(preferences.contains("browser.uidensity\", 0"));
        assert!(!preferences.contains("browser.compactmode.show"));
        assert!(
            preferences.contains("toolkit.legacyUserProfileCustomizations.stylesheets\", true")
        );
        assert!(
            preferences
                .contains("widget.gtk.titlebar-button-layout\", \":minimize,maximize,close\"")
        );
        assert!(preferences.contains("mousewheel.default.delta_multiplier_x\", 25"));
        assert!(preferences.contains("mousewheel.default.delta_multiplier_y\", 25"));
        assert!(preferences.contains("layout.css.devPixelsPerPx\", \"-1.0\""));
    }

    #[test]
    fn application_scale_accepts_only_the_configured_steps() {
        assert_eq!(parse_application_scale_percent("85"), Some(85));
        assert_eq!(parse_application_scale_percent("100"), Some(100));
        assert_eq!(parse_application_scale_percent("115"), Some(115));
        assert_eq!(parse_application_scale_percent("80"), None);
        assert_eq!(parse_application_scale_percent("125"), None);
    }

    #[test]
    fn workspace_appearance_migrates_legacy_defaults_without_cross_workspace_changes() {
        let mut preferences = Preferences::parse(
            "workspace-count=2\ntheme=aurora\nappearance=light\naccent=teal\nworkspace.1.appearance=dark\nworkspace.1.theme=horizon\nworkspace.1.accent=rose\n",
        );
        assert_eq!(preferences.appearance_for(0), AppearanceMode::Dark);
        assert_eq!(preferences.appearance_for(1), AppearanceMode::Light);
        let tint = outpost_tokens::WorkspaceTint(34, 85, 121);
        for workspace in 0..2 {
            assert_eq!(preferences.palette_tint(workspace, tint), Some(tint));
            assert_eq!(
                preferences.theme_for(workspace),
                outpost_tokens::Theme::default()
            );
            assert_eq!(
                preferences.accent_for(workspace),
                outpost_tokens::Accent::default()
            );
        }
        let serialized = preferences.serialize();
        assert!(!serialized.contains("workspace.1.theme="));
        assert!(!serialized.contains("workspace.1.accent="));
        let restored = Preferences::parse(&serialized);
        assert_eq!(restored.appearance_for(0), AppearanceMode::Dark);
        assert_eq!(restored.appearance_for(1), AppearanceMode::Light);
        preferences.ensure_workspace_count(3);
        assert_eq!(preferences.palette_tint(2, tint), Some(tint));
    }

    #[test]
    fn typed_configuration_rejects_unavailable_background_before_applying() {
        assert!(Preferences::parse_config("version=1\noverview-background=missing-artwork\n").is_err());
        assert!(Preferences::parse_config("version=1\nworkspace.1.background=missing-artwork\n").is_err());
        assert!(Preferences::parse_config("version=1\noverview-background=aurora-fold\n").is_ok());
    }

    #[test]
    fn unified_configuration_migrates_every_persisted_preference() {
        use outpost_platform::config::Document;
        let original = Preferences::parse(
            "version=1\nappearance=light\nworkspace-count=2\nworkspace.2.rail-edge=left\nworkspace.2.root=allowed\nworkspace.2.name=576f726b\nshortcut.launch-terminal=none\n",
        );
        let migrated = Document::from_legacy(&original.serialize());
        let decoded = Document::parse(&migrated.encode().unwrap(), false).unwrap();
        assert_eq!(
            Preferences::parse(&decoded.legacy()).serialize(),
            original.serialize()
        );
        let system = Document::parse(
            "schema_version=1\n[overview.settings]\nhigh_contrast=true\nscroll_speed='slow'\n",
            true,
        )
        .unwrap();
        let effective = Preferences::parse(&decoded.effective(&system).legacy());
        assert!(effective.high_contrast);
        assert_eq!(effective.scroll_speed, ScrollSpeed::Slow);
        assert_eq!(
            Preferences::parse(&decoded.effective(&Document::default()).legacy()).serialize(),
            original.serialize()
        );
    }

    #[test]
    fn preferences_round_trip_all_supported_settings() {
        let preferences = Preferences {
            persisted: Default::default(),
            idle: outpost_platform::idle::Settings::default(),
            shortcuts: Shortcuts::parse("shortcut.mute=6d:8\nshortcut.settings=73:10\n"),
            appearance: AppearanceMode::Light,
            theme: outpost_tokens::Theme::Aurora,
            accent: outpost_tokens::Accent::Teal,
            workspace_appearances: vec![None; 3],
            workspace_rails: vec![(RailEdge::Left, 56); 3],
            workspace_rail_labels: vec![true, false, true],
            workspace_window_sizes: vec![window_sizes::WindowSizes::default(); 3],
            workspace_backgrounds: vec![
                "aurora-fold".to_owned(),
                "ember-reach".to_owned(),
                "imported:project-sky.png".to_owned(),
            ],
            overview_background: "imported:project-sky.png".to_owned(),
            application_scale_percent: 115,
            reduced_motion: true,
            screensaver: ScreensaverKind::OutpostDrift,
            screensaver_separate: false,
            screensaver_random: false,
            screensaver_pool: ScreensaverKind::ALL.into_iter().collect(),
            screensaver_idle_seconds: 900,
            screensaver_lock_delay_seconds: None,
            high_contrast: true,
            scroll_speed: ScrollSpeed::Fast,
            natural_scroll: false,
            notification_location: NotificationLocation::BottomLeft,
            notification_duration: NotificationDuration::Long,
            clock_format: ClockFormat::TwelveHour,
            favorite_applications: vec!["browser".to_owned(), "text-editor".to_owned()],
            active_workspaces: vec![true, false, true],
            layouts: vec![
                LayoutMode::Floating,
                LayoutMode::Tiled,
                LayoutMode::Floating,
            ],
            focus: vec![
                FocusPolicy::Pointer,
                FocusPolicy::Click,
                FocusPolicy::Pointer,
            ],
            placements: vec![
                NewWindowPlacement::Stacked,
                NewWindowPlacement::Efficient,
                NewWindowPlacement::Stacked,
            ],
            workspace_profiles: vec![
                WorkspaceProfile::HostAccess,
                WorkspaceProfile::Ephemeral,
                WorkspaceProfile::Sandboxed,
            ],
            workspace_names: vec![
                "Research".to_owned(),
                "Disposable update test".to_owned(),
                "Workspace 3".to_owned(),
            ],
            workspace_root_access: vec![
                RootAccess::Blocked,
                RootAccess::Allowed,
                RootAccess::Blocked,
            ],
            workspace_network_access: vec![
                NetworkAccess::Enabled,
                NetworkAccess::Disabled,
                NetworkAccess::Enabled,
            ],
            workspace_disabled_capabilities: vec![
                BTreeSet::new(),
                [WorkspaceCapability::Camera, WorkspaceCapability::Microphone]
                    .into_iter()
                    .collect(),
                [WorkspaceCapability::Usb].into_iter().collect(),
            ],
            workspace_shares: vec![
                Vec::new(),
                vec![
                    FolderShare::new(
                        1,
                        PathBuf::from("/srv/reference"),
                        PathBuf::from("/reference"),
                        ShareAccess::ReadOnly,
                    )
                    .unwrap(),
                ],
                vec![
                    FolderShare::new(
                        2,
                        PathBuf::from("/srv/project"),
                        PathBuf::from("/workspace/project"),
                        ShareAccess::ReadWrite,
                    )
                    .unwrap(),
                ],
            ],
            zoom_percent: 175,
            zoom_output: Some((3840, 2160)),
        };
        assert_eq!(Preferences::parse(&preferences.serialize()), preferences);
        let doc = outpost_platform::config::Document::from_legacy(&preferences.serialize());
        assert_eq!(Preferences::parse(&doc.legacy()), preferences);
        outpost_platform::config::Document::parse(&doc.encode().unwrap(), false).unwrap();
    }

    #[test]
    fn screensaver_check_count_controls_shuffling_and_rejects_empty_selection() {
        let mut prefs = Preferences::default();
        let policy = MachinePolicy::default();
        prefs
            .set_screensaver_included(ScreensaverKind::OutpostTide, true, &policy)
            .unwrap();
        assert!(prefs.screensaver_random);
        assert_eq!(prefs.screensaver_pool.len(), 2);
        assert_eq!(
            Preferences::parse(&prefs.serialize()).screensaver_pool,
            prefs.screensaver_pool
        );
        prefs
            .set_screensaver_included(ScreensaverKind::OrbitGarden, false, &policy)
            .unwrap();
        assert!(!prefs.screensaver_random);
        assert_eq!(prefs.screensaver, ScreensaverKind::OutpostTide);
        assert_eq!(
            Preferences::parse(&prefs.serialize()).screensaver,
            ScreensaverKind::OutpostTide
        );
        let before = prefs.clone();
        assert!(
            prefs
                .set_screensaver_included(ScreensaverKind::OutpostTide, false, &policy)
                .is_err()
        );
        assert_eq!(before, prefs);
        // Old single-mode preferences may retain an unused multi-scene pool.
        prefs.screensaver_pool = ScreensaverKind::ALL.into_iter().collect();
        prefs
            .set_screensaver_included(ScreensaverKind::EmberField, true, &policy)
            .unwrap();
        assert_eq!(
            prefs.screensaver_pool,
            [ScreensaverKind::OutpostTide, ScreensaverKind::EmberField]
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn solar_is_default_and_random_starts_with_the_current_single_selection() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.screensaver, ScreensaverKind::OrbitGarden);
        assert_eq!(
            prefs.screensaver_pool,
            [ScreensaverKind::OrbitGarden].into_iter().collect()
        );
        let policy = MachinePolicy::default();
        prefs.screensaver = ScreensaverKind::OutpostTide;
        prefs.set_random_screensaver(true, &policy).unwrap();
        assert_eq!(
            prefs.screensaver_pool,
            [ScreensaverKind::OutpostTide].into_iter().collect()
        );
        prefs
            .screensaver_pool
            .insert(ScreensaverKind::OutpostAurora);
        prefs.set_random_screensaver(true, &policy).unwrap();
        assert_eq!(prefs.screensaver_pool.len(), 2);
        let restored = Preferences::parse(&prefs.serialize());
        assert_eq!(restored.screensaver_pool, prefs.screensaver_pool);
        prefs.set_random_screensaver(false, &policy).unwrap();
        prefs.screensaver = ScreensaverKind::EmberField;
        prefs.set_random_screensaver(true, &policy).unwrap();
        assert_eq!(
            prefs.screensaver_pool,
            [ScreensaverKind::EmberField].into_iter().collect()
        );
        assert_eq!(
            Preferences::parse("screensaver=outpost-drift\n").screensaver,
            ScreensaverKind::OutpostDrift
        );
    }

    #[test]
    fn random_screensaver_pool_round_trips_and_preserves_single_selection() {
        let saved = Preferences::parse(
            "screensaver=orbit-garden\nscreensaver-random=enabled\nscreensaver-pool=outpost-tide,outpost-aurora\n",
        );
        assert!(saved.screensaver_random);
        assert_eq!(saved.screensaver, ScreensaverKind::OrbitGarden);
        let restored = Preferences::parse(&saved.serialize());
        assert_eq!(restored.screensaver, saved.screensaver);
        assert_eq!(restored.screensaver_random, saved.screensaver_random);
        assert_eq!(restored.screensaver_pool, saved.screensaver_pool);
        assert!(!Preferences::default().screensaver_random);
        assert_eq!(
            Preferences::parse("screensaver-pool=unknown\n")
                .screensaver_pool
                .len(),
            1
        );
        let mut single = saved.clone();
        single.screensaver_random = false;
        for sample in 0..12 {
            assert_eq!(
                single.choose_screensaver(&MachinePolicy::default(), sample),
                ScreensaverKind::OrbitGarden
            );
        }
    }

    #[test]
    fn random_screensaver_chooses_only_checked_and_permitted_scenes() {
        let preferences = Preferences::parse(
            "screensaver-random=enabled\nscreensaver-pool=outpost-tide,outpost-aurora\n",
        );
        let policy = MachinePolicy::default();
        let chosen: BTreeSet<_> = (0..32)
            .map(|sample| preferences.choose_screensaver(&policy, sample))
            .collect();
        assert_eq!(chosen, preferences.screensaver_pool);
        let policy_text = policy.canonical();
        let restricted = policy_text
            .lines()
            .map(|line| {
                if line.starts_with("allowed-screensavers=") {
                    "allowed-screensavers=outpost-aurora"
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let restricted = MachinePolicy::parse(&restricted).unwrap();
        for sample in [0, 1, 100, u64::MAX] {
            assert_eq!(
                preferences.choose_screensaver(&restricted, sample),
                ScreensaverKind::OutpostAurora
            );
        }
        let removed =
            Preferences::parse("screensaver-random=enabled\nscreensaver-pool=outpost-tide\n");
        assert_eq!(
            removed.choose_screensaver(&restricted, 0),
            ScreensaverKind::OutpostAurora
        );
    }

    #[test]
    fn workspace_title_editor_selects_replaces_and_deletes_utf8_text() {
        let mut edit = WorkspaceTitleEdit {
            workspace: 0,
            input: "Aé中Z".into(),
            caret: 7,
            anchor: 7,
            dragging: false,
        };
        edit.key(keysyms::KEY_Left, None, false, true);
        edit.key(keysyms::KEY_Left, None, false, true);
        assert_eq!(&edit.input[edit.selection()], "中Z");
        edit.key(keysyms::KEY_x, Some('x'), false, false);
        assert_eq!(edit.input, "Aéx");
        edit.key(keysyms::KEY_Home, None, false, false);
        edit.key(keysyms::KEY_Delete, None, false, false);
        assert_eq!(edit.input, "éx");
        edit.key(keysyms::KEY_End, None, false, false);
        edit.key(keysyms::KEY_BackSpace, None, false, false);
        assert_eq!(edit.input, "é");
        edit.key(keysyms::KEY_a, None, true, false);
        edit.key(keysyms::KEY_q, Some('q'), false, false);
        assert_eq!(edit.input, "q");
        assert_eq!(edit.caret, 1);
        assert!(edit.selection().is_empty());
    }

    #[test]
    fn title_pointer_positions_use_shared_font_and_utf8_boundaries() {
        let text = "Workspace é中";
        assert_eq!(title_position_at(text, 0, 330, -20.0), 0);
        assert_eq!(title_position_at(text, 0, 330, 500.0), text.len());
        for x in 0..330 {
            assert!(text.is_char_boundary(title_position_at(text, 0, 330, f64::from(x))));
        }
        let rect = overview_title_editor_rect(CoreRect::new(50, 60, 240, 300));
        assert_eq!(rect.x + rect.width / 2, 170);
    }

    #[test]
    fn shell_recovery_retries_immediately_then_respects_backoff() {
        let now = Instant::now();
        assert!(shell_retry_due(None, now));
        assert!(!shell_retry_due(Some(now + Duration::from_secs(3)), now));
        assert!(shell_retry_due(
            Some(now + Duration::from_secs(3)),
            now + Duration::from_secs(3)
        ));
        assert_eq!(
            navigation_shortcut(ViewMode::Workspace(0), 1, keysyms::KEY_space, true, true),
            Some(ViewMode::Overview)
        );
    }

    #[test]
    fn application_favorites_are_global_bounded_and_seeded() {
        assert_eq!(
            Preferences::default().favorite_applications,
            ["browser", "terminal", "text-editor"]
        );
        assert_eq!(
            parse_favorite_applications("text-editor,browser,text-editor,stacks,/bin/sh"),
            ["text-editor", "browser", "stacks"]
        );
        assert_eq!(
            parse_favorite_applications(
                "flatpak-user-org.libsdl.Maelstrom,flatpak-system-org.libsdl.Maelstrom,../bad"
            ),
            [
                "flatpak-user-org.libsdl.Maelstrom",
                "flatpak-system-org.libsdl.Maelstrom"
            ]
        );
        let preferences = Preferences::parse("favorite-applications=files,calendar\n");
        assert_eq!(preferences.favorite_applications, ["files", "calendar"]);
    }

    #[test]
    fn clock_format_is_global_persisted_and_defaults_to_twenty_four_hour() {
        assert_eq!(
            Preferences::default().clock_format,
            ClockFormat::TwentyFourHour
        );
        assert_eq!(
            Preferences::parse("clock-format=12-hour\n").clock_format,
            ClockFormat::TwelveHour
        );
        assert_eq!(
            Preferences::parse("clock-format=unsupported\n").clock_format,
            ClockFormat::TwentyFourHour
        );
        assert!(
            Preferences {
                clock_format: ClockFormat::TwelveHour,
                ..Preferences::default()
            }
            .serialize()
            .contains("clock-format=12-hour\n")
        );
    }

    #[test]
    fn screensaver_preferences_are_bounded_persisted_and_safe_by_default() {
        let defaults = Preferences::default();
        assert_eq!(defaults.screensaver, ScreensaverKind::OrbitGarden);
        assert_eq!(defaults.screensaver_idle_seconds, 300);
        assert_eq!(defaults.screensaver_lock_delay_seconds, Some(30));

        let preferences = Preferences::parse(
            "screensaver=orbit-garden\nscreensaver-idle-seconds=600\nscreensaver-lock-delay-seconds=never\n",
        );
        assert_eq!(preferences.screensaver, ScreensaverKind::OrbitGarden);
        assert_eq!(preferences.screensaver_idle_seconds, 600);
        assert_eq!(preferences.screensaver_lock_delay_seconds, None);
        let round_trip = Preferences::parse(&preferences.serialize());
        assert_eq!(round_trip.screensaver, preferences.screensaver);
        assert_eq!(
            round_trip.screensaver_idle_seconds,
            preferences.screensaver_idle_seconds
        );
        assert_eq!(
            round_trip.screensaver_lock_delay_seconds,
            preferences.screensaver_lock_delay_seconds
        );

        let invalid = Preferences::parse(
            "screensaver=downloaded\nscreensaver-idle-seconds=0\nscreensaver-lock-delay-seconds=60\n",
        );
        assert_eq!(invalid.screensaver, defaults.screensaver);
        assert_eq!(
            invalid.screensaver_idle_seconds,
            defaults.screensaver_idle_seconds
        );
        assert_eq!(
            invalid.screensaver_lock_delay_seconds,
            defaults.screensaver_lock_delay_seconds
        );
    }

    #[test]
    fn removing_machine_policy_restores_unrestricted_defaults() {
        let path = std::env::temp_dir().join(format!(
            "outpost-absent-machine-policy-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let (policy, present) = load_optional_machine_policy(&path, 0).unwrap();
        assert!(!present);
        assert_eq!(policy, MachinePolicy::default());
    }

    #[test]
    fn cosmic_scenes_move_and_reduced_motion_is_exact() {
        for kind in [ScreensaverKind::EmberField, ScreensaverKind::OrbitGarden] {
            let render = |seconds, reduced| {
                let mut surface =
                    cairo::ImageSurface::create(cairo::Format::ARgb32, 640, 360).unwrap();
                let context = cairo::Context::new(&surface).unwrap();
                draw_screensaver_scene(
                    &context,
                    CoreRect::new(0, 0, 640, 360),
                    kind,
                    Duration::from_secs(seconds),
                    reduced,
                )
                .unwrap();
                drop(context);
                surface.data().unwrap().to_vec()
            };
            assert_eq!(render(0, true), render(1000, true));
            let first = render(8, false);
            assert_ne!(first, render(10, false));
            assert_eq!(first, render(8, false));
            if kind == ScreensaverKind::OrbitGarden {
                assert_eq!(
                    render(0, false),
                    render(cosmic::JOURNEY_SECONDS as u64, false)
                );
            }
        }
    }

    #[test]
    fn built_in_screensavers_render_deterministically_for_normal_and_reduced_motion() {
        let size = Size::<i32, Physical>::from((640, 360));
        for screensaver in ScreensaverKind::ALL {
            assert!(
                create_screensaver_buffer_local(
                    size,
                    screensaver,
                    Duration::from_millis(12_345),
                    false
                )
                .is_ok()
            );
            assert!(
                create_screensaver_buffer_local(
                    size,
                    screensaver,
                    Duration::from_millis(12_345),
                    true
                )
                .is_ok()
            );
        }
    }

    #[test]
    fn celestial_effects_move_only_inside_sky_regions() {
        for kind in [
            ScreensaverKind::OutpostDrift,
            ScreensaverKind::OutpostTide,
            ScreensaverKind::OutpostAurora,
            ScreensaverKind::OutpostRelay,
        ] {
            let render = |time| {
                let mut surface =
                    cairo::ImageSurface::create(cairo::Format::ARgb32, 800, 500).unwrap();
                let context = cairo::Context::new(&surface).unwrap();
                draw_celestial_sky(&context, 800.0, 500.0, kind, time).unwrap();
                drop(context);
                surface.data().unwrap().to_vec()
            };
            let first = render(8.0);
            assert_eq!(first, render(8.0));
            assert_ne!(first, render(12.0));
            for y in 0..500 {
                for x in 0..800 {
                    let ax = x as f64 * 1586.0 / 800.0;
                    let ay = y as f64 * 992.0 / 500.0;
                    // Sample well inside opaque shapes, allowing antialias edges.
                    if [-3.0, 0.0, 3.0].iter().all(|dx| {
                        [-3.0, 0.0, 3.0]
                            .iter()
                            .all(|dy| sky_visibility(kind, ax + dx, ay + dy) == 0.0)
                    }) {
                        assert_eq!(&first[(y * 800 + x) * 4..(y * 800 + x + 1) * 4], &[0; 4]);
                    }
                }
            }
        }
    }

    #[test]
    fn aurora_valley_fog_rolls_clears_and_returns_without_covering_peaks() {
        assert_eq!(aurora_fog_envelope(80.0), 0.0);
        assert_eq!(aurora_fog_envelope(30.0), 1.0);
        assert!(aurora_fog_envelope(100.0) > 0.0);
        let render = |time| {
            let mut surface =
                cairo::ImageSurface::create(cairo::Format::ARgb32, 1586, 992).unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            draw_aurora_valley_fog(&context, time).unwrap();
            drop(context);
            surface.data().unwrap().to_vec()
        };
        let thick = render(30.0);
        assert!(thick.iter().any(|byte| *byte != 0));
        assert!(render(80.0).iter().all(|byte| *byte == 0));
        assert_ne!(thick, render(32.0));
        for (x, y) in [(1073, 359), (800, 200), (50, 700), (800, 900)] {
            assert_eq!(&thick[(y * 1586 + x) * 4..(y * 1586 + x + 1) * 4], &[0; 4]);
        }
        for frame in 0..6600 {
            let t = f64::from(frame) / 60.0;
            assert!((aurora_fog_envelope(t) - aurora_fog_envelope(t + 1.0 / 60.0)).abs() < 0.002);
        }
    }

    #[test]
    fn tide_fog_drifts_clears_and_preserves_sky_and_foreground() {
        let render = |time| {
            let mut surface =
                cairo::ImageSurface::create(cairo::Format::ARgb32, 1586, 992).unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            draw_tide_fog(&context, time).unwrap();
            drop(context);
            surface.data().unwrap().to_vec()
        };
        let thick = render(30.0);
        assert!(thick.iter().any(|byte| *byte != 0));
        assert_ne!(thick, render(35.0));
        // Fine mist stays translucent even where the two banks overlap.
        assert!(thick.as_chunks::<4>().0.iter().all(|pixel| pixel[3] <= 65));
        let mut mask = build_tide_fog_mask().unwrap();
        let stride = mask.stride() as usize;
        let data = mask.data().unwrap();
        assert!(data[830 * stride + 1200] > 240);
        assert_eq!(data[850 * stride + 1200], 0);
        // Fog reaches the near water, rather than remaining a far-shore strip.
        let covered = (600..750)
            .flat_map(|y| (1000..1400).map(move |x| (x, y)))
            .filter(|&(x, y)| thick[(y * 1586 + x) * 4 + 3] > 5)
            .count();
        assert!(
            covered > 10000,
            "near water fog covers only {covered} pixels"
        );
        assert!(render(80.0).iter().all(|byte| *byte == 0));
        for (x, y) in [(800, 200), (130, 750), (600, 850), (1200, 950)] {
            assert_eq!(&thick[(y * 1586 + x) * 4..(y * 1586 + x + 1) * 4], &[0; 4]);
        }
    }

    #[test]
    fn relay_lamps_sample_existing_lights_and_cycle_independently() {
        let image = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
            include_bytes!("../../../design/backgrounds/outpost-relay-scene.png").as_slice(),
        ))
        .unwrap();
        let groups = relay_light_pixels(&image).unwrap();
        assert_eq!(groups.len(), 8);
        for (group, pixels) in groups.iter().enumerate() {
            assert!(!pixels.is_empty(), "empty lamp group {group}");
            let values: Vec<_> = (0..1200)
                .map(|step| relay_light_dimming(f64::from(step) / 10.0, group))
                .collect();
            assert!(values.iter().all(|v| (0.0..=0.96).contains(v)));
            if !group.is_multiple_of(3) {
                assert!(values.iter().any(|v| *v > 0.95));
                assert!(values.iter().any(|v| *v < 0.08));
            }
        }
        // Verify visible change in rendered lamp pixels, not just timer values.
        let render = |time| {
            let mut surface =
                cairo::ImageSurface::create(cairo::Format::ARgb32, 1586, 992).unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            context.set_source_surface(&image, 0.0, 0.0).unwrap();
            context.paint().unwrap();
            draw_relay_ship_lights(&context, time).unwrap();
            drop(context);
            surface.data().unwrap().to_vec()
        };
        let on = render(0.0);
        let off = render(5.0);
        let changed = groups
            .iter()
            .flatten()
            .filter(|&&(x, y)| {
                let offset = ((y * 1586 + x) * 4) as usize;
                on[offset..offset + 3]
                    .iter()
                    .zip(&off[offset..offset + 3])
                    .any(|(a, b)| a.abs_diff(*b) > 40)
            })
            .count();
        assert!(changed > 100, "only {changed} lamp pixels changed visibly");
        assert_ne!(relay_light_dimming(8.0, 1), relay_light_dimming(8.0, 2));
    }

    #[test]
    fn stars_have_visible_independent_brightness_cycles() {
        for seed in [0.0, 7.0, 23.0, 97.0] {
            let values: Vec<_> = (0..240)
                .map(|frame| star_dynamics(f64::from(frame) / 30.0, seed, 0.8).0)
                .collect();
            let min = values.iter().copied().fold(1.0_f64, f64::min);
            let max = values.iter().copied().fold(0.0_f64, f64::max);
            assert!(max - min > 0.4);
            assert!(values.iter().all(|v| (0.0..=1.0).contains(v)));
            assert!(values.windows(2).all(|v| (v[1] - v[0]).abs() < 0.1));
        }
        assert_ne!(star_dynamics(8.0, 7.0, 0.8), star_dynamics(8.0, 23.0, 0.8));
    }

    #[test]
    fn relay_nebula_is_textured_deterministic_and_animated() {
        let mut a = build_relay_nebula().unwrap();
        let mut b = build_relay_nebula().unwrap();
        assert_eq!(a.data().unwrap().to_vec(), b.data().unwrap().to_vec());
        let data = a.data().unwrap();
        let alphas: std::collections::BTreeSet<_> = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| u32::from_ne_bytes(*pixel) >> 24)
            .collect();
        assert!(alphas.len() > 80);
        assert!(alphas.contains(&0));
        let render = |time| {
            let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 1586, 992).unwrap();
            let context = cairo::Context::new(&image).unwrap();
            draw_relay_nebula(&context, time).unwrap();
            drop(context);
            image.data().unwrap().to_vec()
        };
        assert_ne!(render(8.0), render(16.0));
    }

    #[test]
    fn sky_masks_cover_foreground_and_reach_image_edges() {
        use ScreensaverKind::*;
        for kind in [OutpostDrift, OutpostTide, OutpostAurora, OutpostRelay] {
            assert!(sky_visibility(kind, 1580.0, 10.0) > 0.0);
            assert_eq!(sky_visibility(kind, 900.0, 900.0), 0.0);
        }
        for (kind, x, y) in [
            (OutpostDrift, 444., 300.),
            (OutpostDrift, 651., 106.),
            (OutpostRelay, 733., 420.),
            (OutpostRelay, 180., 700.),
            (OutpostAurora, 1073., 370.),
            (OutpostTide, 200., 250.),
        ] {
            assert_eq!(sky_visibility(kind, x, y), 0.0);
        }
        assert!(sky_visibility(OutpostRelay, 900., 450.) > 0.0);
        assert!(sky_visibility(OutpostTide, 800., 320.) > 0.0);
    }

    #[test]
    fn natural_lights_are_bounded_smooth_and_independent() {
        for seed in [0.0, 2.7, 19.0, 43.0] {
            for frame in 0..3600 {
                let time = f64::from(frame) / 60.0;
                let light = natural_light(time, seed);
                assert!((0.0..=1.0).contains(&light));
                assert!((light - natural_light(time + 1.0 / 60.0, seed)).abs() < 0.02);
                assert_eq!(light, natural_light(time, seed));
            }
        }
        assert_ne!(natural_light(8.0, 0.0), natural_light(8.0, 2.7));
        assert_ne!(natural_light(8.0, 0.0), natural_light(8.2, 0.0));
    }

    #[test]
    fn grid_has_one_dot_per_ring_on_sampled_sky_arcs() {
        let scene = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
            include_bytes!("../../../design/backgrounds/outpost-survey-scene.png").as_slice(),
        ))
        .unwrap();
        let paths = grid_orbit_paths(&scene).unwrap();
        assert_eq!(paths.len(), 2);
        for (ring, path) in paths.iter().enumerate() {
            assert!(path.len() > 200);
            for segment in path.windows(2) {
                assert!(
                    (segment[1].1 - segment[0].1).abs() < 12.0,
                    "ring {ring}: {segment:?}"
                );
            }
            for second in 0..300 {
                let (x, y, alpha) = grid_orbit_dot(path, f64::from(second), ring);
                assert!(x >= 440.0 && y < 450.0);
                assert!((0.0..=1.0).contains(&alpha));
            }
            assert_ne!(
                grid_orbit_dot(path, 8.0, ring),
                grid_orbit_dot(path, 10.0, ring)
            );
        }
    }

    #[test]
    #[ignore = "manual rendering evidence; requires OUTPOST_SCENE_EVIDENCE_DIR"]
    fn export_scenic_motion_evidence() {
        let output = std::path::PathBuf::from(std::env::var("OUTPOST_SCENE_EVIDENCE_DIR").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        for kind in [
            ScreensaverKind::EmberField,
            ScreensaverKind::OrbitGarden,
            ScreensaverKind::OutpostDrift,
            ScreensaverKind::OutpostTide,
            ScreensaverKind::OutpostAurora,
            ScreensaverKind::OutpostRelay,
        ] {
            let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 1280, 800).unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            let rect = CoreRect::new(0, 0, 1280, 800);
            draw_screensaver_scene(&context, rect, kind, Duration::from_secs(8), false).unwrap();
            let start = Instant::now();
            for frame in 0..90 {
                draw_screensaver_scene(
                    &context,
                    rect,
                    kind,
                    Duration::from_millis(8000 + frame * 16),
                    false,
                )
                .unwrap();
            }
            println!(
                "{}: mean render {} us (90 warm 1280x800 frames)",
                kind.label(),
                start.elapsed().as_micros() / 90
            );
            let samples: &[u64] = if kind == ScreensaverKind::OrbitGarden {
                &[
                    0, 19, 40, 60, 70, 100, 150, 190, 210, 230, 260, 290, 340, 390, 440, 490, 530,
                    550, 590, 640, 690, 720, 745, 775,
                ]
            } else {
                &[8, 16]
            };
            for &second in samples {
                draw_screensaver_scene(&context, rect, kind, Duration::from_secs(second), false)
                    .unwrap();
                let mut file =
                    std::fs::File::create(output.join(format!("{}-{second}.png", kind.label())))
                        .unwrap();
                surface.write_to_png(&mut file).unwrap();
            }
        }
    }

    #[test]
    fn scenic_screensavers_preserve_stills_and_animate_without_camera_motion() {
        for (kind, bytes) in [
            (
                ScreensaverKind::OutpostTide,
                include_bytes!("../../../design/backgrounds/outpost-tide-scene.png").as_slice(),
            ),
            (
                ScreensaverKind::OutpostAurora,
                include_bytes!("../../../design/backgrounds/outpost-aurora-scene.png").as_slice(),
            ),
            (
                ScreensaverKind::OutpostRelay,
                include_bytes!("../../../design/backgrounds/outpost-relay-scene.png").as_slice(),
            ),
        ] {
            let mut art = ScenicArtwork::load(bytes).unwrap();
            let width = art.image.width();
            let height = art.image.height();
            let render = |seconds, reduced, local_only| {
                let mut surface =
                    cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).unwrap();
                let context = cairo::Context::new(&surface).unwrap();
                if local_only {
                    context.set_source_surface(&art.image, 0.0, 0.0).unwrap();
                    context.paint().unwrap();
                    draw_scenic_liveness(&context, &art, kind, f64::from(seconds)).unwrap();
                } else {
                    draw_scenic_outpost(
                        &context,
                        f64::from(width),
                        f64::from(height),
                        kind,
                        Duration::from_secs(u64::from(seconds)),
                        reduced,
                    )
                    .unwrap();
                }
                drop(context);
                surface.data().unwrap().to_vec()
            };
            let still = render(0u32, true, false);
            assert_eq!(still, render(120, true, false), "{kind:?}");
            assert_ne!(render(8, false, true), render(10, false, true), "{kind:?}");
            assert_ne!(
                render(8, false, false),
                render(10, false, false),
                "{kind:?}"
            );
            assert_eq!(still, art.image.data().unwrap().to_vec(), "{kind:?}");
            let saved = Preferences::parse(&format!("screensaver={}\n", kind.label()));
            assert_eq!(Preferences::parse(&saved.serialize()).screensaver, kind);
        }
    }

    #[test]
    fn road_twinkle_changes_only_existing_amber_road_pixels() {
        let mut scene = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
            include_bytes!("../../../design/backgrounds/outpost-survey-scene.png").as_slice(),
        ))
        .unwrap();
        let lights = outpost_road_light_pixels(&scene).unwrap();
        assert!(lights.len() > 100 && lights.len() < 4000);
        let stride = scene.stride() as usize;
        let before = scene.data().unwrap().to_vec();
        let context = cairo::Context::new(&scene).unwrap();
        draw_outpost_road_twinkle(&context, &lights, 8.0).unwrap();
        drop(context);
        let after = scene.data().unwrap().to_vec();
        let allowed: std::collections::HashSet<_> = lights
            .iter()
            .map(|&(x, y)| y as usize * stride + x as usize * 4)
            .collect();
        let mut changed = 0;
        for (index, (a, b)) in before
            .as_chunks::<4>()
            .0
            .iter()
            .zip(after.as_chunks::<4>().0.iter())
            .enumerate()
        {
            if a != b {
                assert!(allowed.contains(&(index * 4)));
                assert!(a.iter().zip(b).all(|(old, new)| new <= old));
                changed += 1;
            }
        }
        assert!(changed > 100);
    }

    #[test]
    fn outpost_traffic_animates_independently_of_the_camera() {
        let render = |time| {
            let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 640, 400).unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            draw_outpost_traffic(&context, 640.0, 400.0, time).unwrap();
            drop(context);
            surface.data().unwrap().to_vec()
        };
        let first = render(8.0);
        assert_eq!(first, render(8.0));
        let later = render(10.0);
        // Sky traffic changes with a stationary camera.
        let horizon = 640 * 4 * 160;
        assert_ne!(first[..horizon], later[..horizon]);

        for time in [0.0, 30.999, 31.0, 62.0, 3600.0] {
            assert_eq!(render(time), render(time));
        }
    }

    #[test]
    fn outpost_still_preserves_approved_artwork_and_animation_moves_it() {
        let mut reference = cairo::ImageSurface::create_from_png(&mut std::io::Cursor::new(
            include_bytes!("../../../design/backgrounds/outpost-survey-scene.png").as_slice(),
        ))
        .unwrap();
        let render = |seconds, reduced| {
            let mut surface = cairo::ImageSurface::create(
                cairo::Format::ARgb32,
                reference.width(),
                reference.height(),
            )
            .unwrap();
            let context = cairo::Context::new(&surface).unwrap();
            draw_living_outpost(
                &context,
                f64::from(reference.width()),
                f64::from(reference.height()),
                Duration::from_secs(seconds),
                reduced,
            )
            .unwrap();
            drop(context);
            surface.data().unwrap().to_vec()
        };
        let still = render(0, true);
        assert_eq!(still, render(120, true));
        assert_ne!(still, render(120, false));
        assert_ne!(render(0, false), render(2, false));
        assert_eq!(still, reference.data().unwrap().to_vec());
    }

    #[test]
    fn workspace_titles_are_bounded_persisted_and_migrate_from_legacy_preferences() {
        assert_eq!(default_workspace_name(0), "Workspace 1");
        assert_eq!(
            normalize_workspace_title("   Project   Alpha  ", 1),
            "Project Alpha"
        );
        assert_eq!(normalize_workspace_title(" \t ", 1), "Workspace 2");
        assert_eq!(
            normalize_workspace_title(&"x".repeat(MAX_WORKSPACE_TITLE_CHARS + 8), 0),
            "x".repeat(MAX_WORKSPACE_TITLE_CHARS)
        );

        let legacy = Preferences::parse("workspace-count=2\n");
        assert_eq!(legacy.workspace_names, ["Workspace 1", "Workspace 2"]);

        let named = Preferences::parse(
            "workspace-count=2\nworkspace.1.name=5265736561726368\nworkspace.2.name=202020\n",
        );
        assert_eq!(named.workspace_names, ["Research", "Workspace 2"]);
        let restored = Preferences::parse(&named.serialize());
        assert_eq!(restored.workspace_names, named.workspace_names);
    }

    #[test]
    fn new_workspaces_prefer_unused_default_eligible_backgrounds() {
        let selections = vec![
            "frontier-signal".to_owned(),
            "canyon-relay".to_owned(),
            "default".to_owned(),
        ];
        let active = vec![true, true, true];
        let selected = choose_workspace_background(&selections, &active, 2, 0);
        assert!(outpost_tokens::background(&selected).is_some());
        assert_eq!(selected, "moonlit-homestead");
        assert!(outpost_tokens::background(&selected).is_some_and(|item| item.default_eligible));

        let exhausted = outpost_tokens::BACKGROUNDS
            .iter()
            .filter(|background| background.default_eligible)
            .map(|background| background.id.to_owned())
            .chain(std::iter::once("default".to_owned()))
            .collect::<Vec<_>>();
        let active = vec![true; exhausted.len()];
        let selected = choose_workspace_background(&exhausted, &active, usize::MAX, u64::MAX);
        assert!(outpost_tokens::background(&selected).is_some_and(|item| item.default_eligible));

        for entropy in 0..128 {
            let selected = choose_workspace_background(&[], &[], 0, entropy);
            assert!(
                outpost_tokens::background(&selected).is_some_and(|item| item.default_eligible),
                "automatic selection returned {selected}"
            );
        }
    }

    #[test]
    fn first_workspace_allows_root_without_elevating_existing_profiles() {
        let fresh = Preferences::fresh(0);
        assert_eq!(fresh.workspace_profiles[0], WorkspaceProfile::HostAccess);
        assert_eq!(fresh.workspace_root_access[0], RootAccess::Allowed);
        assert_eq!(
            Preferences::parse(&fresh.serialize()).workspace_root_access[0],
            RootAccess::Allowed
        );
        for existing in ["", "workspace-count=1\n", "workspace.1.root=blocked\n"] {
            assert_eq!(
                Preferences::parse(existing).workspace_root_access[0],
                RootAccess::Blocked
            );
        }
        let policy = MachinePolicy::parse(
            "version=1\nallowed-profiles=host-access\nallow-root=no\nallow-network=yes\nallow-read-write-shares=yes\nrequire-selinux-enforcing=no\nrequired-selinux-policy=any\n",
        ).unwrap();
        let requested = WorkspacePolicy::new(PlatformWorkspaceId::new(1).unwrap())
            .with_profile(fresh.workspace_profiles[0])
            .with_root_access(fresh.workspace_root_access[0]);
        assert_eq!(
            policy
                .restrict(requested)
                .unwrap()
                .seal()
                .unwrap()
                .root_access(),
            RootAccess::Blocked
        );
    }

    #[test]
    fn overview_inherits_initial_login_artwork_only_for_new_profiles() {
        let path = std::env::temp_dir().join(format!(
            "outpost-initial-overview-{}.conf",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let mut preferences =
            Preferences::load_with_initial_background(&path, Some("tidal-glass".into())).unwrap();
        assert_eq!(preferences.overview_background, "tidal-glass");
        preferences.overview_background = "graphite-current".into();
        preferences.save(&path).unwrap();
        let restored =
            Preferences::load_with_initial_background(&path, Some("tidal-glass".into())).unwrap();
        assert_eq!(restored.overview_background, "graphite-current");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn fresh_profiles_coordinate_factory_artwork_without_linking_selections() {
        let first = Preferences::fresh(0);
        let second = Preferences::fresh(1);
        assert_eq!(first.overview_background, "aurora-fold");
        assert_eq!(second.overview_background, "aurora-fold");
        assert_eq!(first.workspace_backgrounds[0], "frontier-signal");
        assert_eq!(second.workspace_backgrounds[0], "canyon-relay");

        let restored = Preferences::parse(
            "overview-background=moonstone-drift\nworkspace.1.background=solar-veil\n",
        );
        assert_eq!(restored.overview_background, "moonstone-drift");
        assert_eq!(restored.workspace_backgrounds[0], "solar-veil");
    }

    #[test]
    fn native_panel_sizes_survive_compositor_configure_on_every_rail_edge() {
        for (width, height) in [(800, 600), (1280, 800), (3840, 2160)] {
            for edge in [
                RailEdge::Left,
                RailEdge::Right,
                RailEdge::Top,
                RailEdge::Bottom,
            ] {
                for thickness in [44, 56, 68] {
                    let work = if matches!(edge, RailEdge::Top | RailEdge::Bottom) {
                        CoreRect::new(0, thickness, width, height - thickness)
                    } else {
                        CoreRect::new(thickness, 0, width - thickness, height)
                    };
                    for compact in [false, true] {
                        let size = outpost_tokens::panel_size_in_work_area(
                            (work.width, work.height),
                            (1440, 1000),
                            compact,
                        );
                        let requested = Rectangle::from_size(size.into());
                        let (_, configured) = if compact {
                            rail_status_popup_geometry(CorePoint::new(0.0, 0.0), requested, work)
                        } else {
                            rail_panel_geometry(CorePoint::new(0.0, 0.0), requested, work)
                        };
                        assert_eq!(
                            configured.size, requested.size,
                            "{edge:?} {thickness} {width}x{height}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rail_panels_anchor_inward_at_each_edge() {
        let output = CoreRect::new(0, 0, 1280, 800);
        let mut model = Workspace::new(WorkspaceId(1), "Test", output, 62);
        for edge in [
            RailEdge::Left,
            RailEdge::Right,
            RailEdge::Top,
            RailEdge::Bottom,
        ] {
            model.set_rail(edge, 62);
            let work = model.work_area();
            let origin = model.rail_geometry();
            let (base, _) = rail_panel_geometry(
                CorePoint::new(origin.x as f64, origin.y as f64),
                Rectangle::new((0, 0).into(), (600, 380).into()),
                work,
            );
            let panel = anchor_rail_popup(edge, false, work, base);
            let gap = outpost_tokens::PANEL_RAIL_GAP;
            assert_eq!(
                panel.x,
                if edge == RailEdge::Right {
                    work.x + work.width - gap - panel.width
                } else {
                    work.x + gap
                }
            );
            assert_eq!(
                panel.y,
                if edge == RailEdge::Bottom {
                    work.y + work.height - gap - panel.height
                } else {
                    work.y + gap
                }
            );
            assert_eq!(panel.clamp_within(work), panel);
        }
    }

    #[test]
    fn window_size_preferences_roundtrip_per_workspace_without_window_states() {
        let mut preferences = Preferences::default();
        preferences.ensure_workspace_count(2);
        preferences.workspace_window_sizes[0].insert("org.mozilla.firefox", (1200, 800));
        preferences.workspace_window_sizes[1].insert("org.mozilla.firefox", (900, 650));
        let restored = Preferences::parse(&preferences.serialize());
        assert_eq!(
            restored.workspace_window_sizes,
            preferences.workspace_window_sizes
        );
        assert_eq!(
            restored.workspace_window_sizes[0].get("org.mozilla.firefox"),
            Some((1200, 800))
        );
        assert_eq!(
            restored.workspace_window_sizes[1].get("org.mozilla.firefox"),
            Some((900, 650))
        );
        let malformed = Preferences::parse(
            "workspace.1.window-size.66697265666f78=oops,600\nworkspace.1.window-size.66697265666f78=-50,900\nworkspace.1.window-size.nothex=800,600\n",
        );
        assert_eq!(malformed.workspace_window_sizes[0].entries().count(), 0);
        preferences.set_workspace_count(1);
        preferences.ensure_workspace_count(2);
        assert!(
            preferences.workspace_window_sizes[1]
                .get("org.mozilla.firefox")
                .is_none()
        );
    }

    #[test]
    fn rail_item_style_is_scoped_persistent_and_defaults_to_icons() {
        let mut preferences = Preferences::parse(
            "workspace-count=3\nworkspace.1.rail-items=labels\nworkspace.2.rail-items=invalid\nworkspace.3.rail-items=icons\n",
        );
        assert_eq!(preferences.workspace_rail_labels, vec![true, false, false]);
        assert_eq!(
            Preferences::parse(&preferences.serialize()).workspace_rail_labels,
            preferences.workspace_rail_labels
        );
        preferences.set_workspace_count(1);
        preferences.ensure_workspace_count(4);
        assert_eq!(
            preferences.workspace_rail_labels,
            vec![true, false, false, false]
        );
    }

    #[test]
    fn new_workspaces_default_to_bottom_without_moving_existing_rails() {
        let mut preferences = Preferences::default();
        assert_eq!(preferences.workspace_rails, vec![(RailEdge::Bottom, 56)]);
        preferences.workspace_rails[0] = (RailEdge::Left, 44);
        preferences.ensure_workspace_count(2);
        assert_eq!(
            preferences.workspace_rails,
            vec![(RailEdge::Left, 44), (RailEdge::Bottom, 56)]
        );
        let restored = Preferences::parse(&preferences.serialize());
        assert_eq!(restored.workspace_rails, preferences.workspace_rails);
    }

    #[test]
    fn workspace_rail_preferences_roundtrip_and_reject_invalid_values() {
        let saved = Preferences::parse(
            "workspace-count=4\nworkspace.1.rail-edge=left\nworkspace.2.rail-edge=right\nworkspace.3.rail-edge=top\nworkspace.4.rail-edge=bottom\nworkspace.2.rail-size=96\nworkspace.3.rail-size=48\n",
        );
        assert_eq!(
            saved.workspace_rails,
            vec![
                (RailEdge::Left, 56),
                (RailEdge::Right, 68),
                (RailEdge::Top, 44),
                (RailEdge::Bottom, 56)
            ]
        );
        assert_eq!(
            Preferences::parse(&saved.serialize()).workspace_rails,
            saved.workspace_rails
        );
        let invalid =
            Preferences::parse("workspace.1.rail-edge=diagonal\nworkspace.1.rail-size=999\n");
        assert_eq!(invalid.workspace_rails, vec![(RailEdge::Bottom, 56)]);
    }

    #[test]
    fn invalid_preferences_fail_safe_to_supported_defaults() {
        let preferences = Preferences::parse(
            "version=999\nappearance=neon\nworkspace.1.layout=stacked\nworkspace.1.focus=gaze\nworkspace.1.placement=spiral\n",
        );
        assert_eq!(preferences, Preferences::default());
        assert_eq!(preferences.active_workspaces, vec![true]);
        assert_eq!(preferences.layouts, vec![LayoutMode::Floating]);
        assert_eq!(preferences.focus, vec![FocusPolicy::Pointer]);
        assert_eq!(preferences.placements, vec![NewWindowPlacement::Efficient]);
        assert!(preferences.natural_scroll);
        assert!(libinput_natural_scroll_enabled(preferences.natural_scroll));
        assert!(!libinput_natural_scroll_enabled(false));
    }

    #[test]
    fn notification_preferences_use_safe_defaults_and_exact_durations() {
        assert_eq!(
            NotificationLocation::default(),
            NotificationLocation::TopRight
        );
        assert_eq!(
            NotificationDuration::default(),
            NotificationDuration::Standard
        );
        assert_eq!(NotificationDuration::Short.value(), Duration::from_secs(3));
        assert_eq!(
            NotificationDuration::Standard.value(),
            Duration::from_secs(5)
        );
        assert_eq!(NotificationDuration::Long.value(), Duration::from_secs(10));
    }

    #[test]
    fn notification_toasts_anchor_to_each_configured_corner() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let toast = NotificationToast {
            id: 1,
            title: "Title".to_owned(),
            detail: "Detail".to_owned(),
            remaining: Duration::from_secs(5),
            last_update: Instant::now(),
            hovered: false,
            expanded: false,
        };
        let top_left = notification_toast_rects(
            size,
            NotificationLocation::TopLeft,
            std::slice::from_ref(&toast),
        )[0];
        let top_right = notification_toast_rects(
            size,
            NotificationLocation::TopRight,
            std::slice::from_ref(&toast),
        )[0];
        let bottom_left = notification_toast_rects(
            size,
            NotificationLocation::BottomLeft,
            std::slice::from_ref(&toast),
        )[0];
        let bottom_right = notification_toast_rects(
            size,
            NotificationLocation::BottomRight,
            std::slice::from_ref(&toast),
        )[0];

        assert_eq!(
            top_left.x,
            outpost_tokens::RAIL_WIDTH + NOTIFICATION_TOAST_MARGIN
        );
        assert_eq!(top_left.y, NOTIFICATION_TOAST_MARGIN);
        assert_eq!(
            top_right.x,
            size.w - NOTIFICATION_TOAST_MARGIN - NOTIFICATION_TOAST_WIDTH
        );
        assert_eq!(top_right.y, NOTIFICATION_TOAST_MARGIN);
        assert_eq!(bottom_left.x, top_left.x);
        assert_eq!(
            bottom_left.y,
            size.h - NOTIFICATION_TOAST_MARGIN - NOTIFICATION_TOAST_HEIGHT
        );
        assert_eq!(bottom_right.x, top_right.x);
        assert_eq!(bottom_right.y, bottom_left.y);
        assert_eq!(top_left.width, 304);
        assert_eq!(top_left.height, 68);
        let close = notification_close_rect(top_left);
        assert_eq!((close.width, close.height), (28, 28));
        assert!(top_left.contains(CorePoint::new(f64::from(close.x), f64::from(close.y))));

        let stacked = notification_toast_rects(
            size,
            NotificationLocation::TopRight,
            &[toast.clone(), toast.clone()],
        );
        assert_eq!(stacked[1].y - stacked[0].y, 76);
    }

    #[test]
    fn notification_hover_pauses_the_dismissal_timer() {
        let started = Instant::now();
        let mut toast = NotificationToast {
            id: 1,
            title: "Title".to_owned(),
            detail: "Detail".to_owned(),
            remaining: Duration::from_secs(5),
            last_update: started,
            hovered: false,
            expanded: false,
        };
        assert!(!toast.update(started + Duration::from_secs(2)));
        assert_eq!(toast.remaining, Duration::from_secs(3));
        toast.hovered = true;
        assert!(!toast.update(started + Duration::from_secs(12)));
        assert_eq!(toast.remaining, Duration::from_secs(3));
        toast.hovered = false;
        assert!(toast.update(started + Duration::from_secs(15)));
    }

    #[test]
    fn expanded_notification_is_pinned_and_uses_complete_wrapped_text() {
        let started = Instant::now();
        let mut toast = NotificationToast {
            id: 1,
            title: "Workspace could not be started because the supervisor failed".to_owned(),
            detail: "The Workspace supervisor could not mount the requested shared folder at its configured destination.".to_owned(),
            remaining: Duration::from_secs(3),
            last_update: started,
            hovered: false,
            expanded: true,
        };

        assert!(!toast.update(started + Duration::from_secs(30)));
        assert_eq!(toast.remaining, Duration::from_secs(3));
        let title = notification_wrapped_lines(&toast.title, 40).join(" ");
        let detail = notification_wrapped_lines(&toast.detail, 54).join(" ");
        assert_eq!(title, toast.title);
        assert_eq!(detail, toast.detail);
        let rect = notification_toast_rects(
            Size::<i32, Physical>::from((1280, 800)),
            NotificationLocation::TopRight,
            &[toast],
        )[0];
        assert_eq!(rect.width, NOTIFICATION_EXPANDED_WIDTH);
        assert!(rect.height >= NOTIFICATION_EXPANDED_MIN_HEIGHT);
    }

    #[test]
    fn pinned_notifications_are_not_selected_for_overflow_eviction() {
        let now = Instant::now();
        let mut toasts = [true, false, true, false]
            .into_iter()
            .enumerate()
            .map(|(index, expanded)| NotificationToast {
                id: index as u64 + 1,
                title: "Title".to_owned(),
                detail: "Detail".to_owned(),
                remaining: Duration::from_secs(5),
                last_update: now,
                hovered: false,
                expanded,
            })
            .collect::<Vec<_>>();

        let removable = toasts.iter().position(|toast| !toast.expanded).unwrap();
        assert_eq!(toasts.remove(removable).id, 2);
        assert_eq!(
            toasts.iter().map(|toast| toast.id).collect::<Vec<_>>(),
            [1, 3, 4]
        );
    }

    #[test]
    fn application_notification_text_accepts_bounded_utf8_hex_only() {
        assert_eq!(
            decode_hex_text("48656c6c6f20e29895", 32).as_deref(),
            Some("Hello ☕")
        );
        assert_eq!(decode_hex_text("abc", 32), None);
        assert_eq!(decode_hex_text("zz", 32), None);
        assert_eq!(decode_hex_text("4142", 1), None);
    }

    #[test]
    fn clipboard_preview_encoding_is_protocol_safe() {
        let encoded = encode_hex_text("one line ☕");
        assert_eq!(
            decode_hex_text(&encoded, 80).as_deref(),
            Some("one line ☕")
        );
        assert!(!encoded.contains(char::is_whitespace));
        assert_eq!(encode_hex_bytes(&[0, 127, 255]), "007fff");
    }

    #[test]
    fn workspace_wallpapers_use_distinct_subtle_crops() {
        assert_eq!(workspace_wallpaper_variant_scale(0), 1.0);
        assert_eq!(workspace_wallpaper_variant_scale(1), 1.045);
        assert!(workspace_wallpaper_variant_scale(1) - workspace_wallpaper_variant_scale(0) < 0.05);
    }

    #[test]
    fn closing_a_workspace_requires_confirmation_only_for_running_apps() {
        assert_eq!(
            workspace_close_disposition(&[true, true], 0, false),
            WorkspaceCloseDisposition::Immediate
        );
        assert_eq!(
            workspace_close_disposition(&[true, true], 0, true),
            WorkspaceCloseDisposition::Confirm
        );
        assert_eq!(
            workspace_close_disposition(&[false, true], 1, true),
            WorkspaceCloseDisposition::Ignore
        );
        assert_eq!(
            workspace_close_disposition(&[true, true], 9, false),
            WorkspaceCloseDisposition::Ignore
        );
    }

    #[test]
    fn close_confirmation_owns_only_its_explicit_buttons() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let frame = workspace_close_confirmation_frame(size);
        assert_eq!(
            workspace_close_confirmation_action(
                size,
                (f64::from(frame.x + 154), f64::from(frame.y + 177)).into(),
                0x110,
            ),
            Some(WorkspaceCloseAction::Cancel)
        );
        assert_eq!(
            workspace_close_confirmation_action(
                size,
                (f64::from(frame.x + 312), f64::from(frame.y + 177)).into(),
                0x110,
            ),
            Some(WorkspaceCloseAction::Confirm)
        );
        assert_eq!(
            workspace_close_confirmation_action(size, (0.0, 0.0).into(), 0x110),
            None
        );
        assert_eq!(
            workspace_close_confirmation_action(
                size,
                (f64::from(frame.x + 312), f64::from(frame.y + 177)).into(),
                0x111,
            ),
            None
        );
    }

    #[test]
    fn deleting_a_workspace_reflows_the_remaining_live_view() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let views = workspace_views(&models, &[false, true], size, ViewMode::Overview);

        assert_eq!(views.len(), 1);
        assert_eq!(views[0].index, 1);
        assert_eq!(views[0].view.source, core_rect(size));
        assert_eq!(
            views[0].view.viewport,
            overview_viewports(core_rect(size), 1)[0]
        );
    }

    #[test]
    fn overview_input_tracks_a_primary_below_another_display() {
        let size = Size::<i32, Physical>::from((1680, 1600));
        let mut models = models(size);
        for workspace in &mut models {
            workspace.set_monitors(vec![
                ("bottom".into(), CoreRect::new(400, 800, 1280, 800)),
                ("top".into(), CoreRect::new(0, 0, 1280, 800)),
            ]);
        }
        let cards = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        for card in cards {
            let r = card.view.viewport;
            assert!(r.x >= 400 && r.y >= 800);
            let point = (f64::from(r.x + r.width / 2), f64::from(r.y + r.height / 2)).into();
            assert_eq!(
                view_hit(&models, &[true, true], size, ViewMode::Overview, point)
                    .unwrap()
                    .0,
                card.index
            );
        }
        assert!(
            view_hit(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                (500., 300.).into()
            )
            .is_none()
        );
    }

    #[test]
    fn view_hit_uses_the_render_layout_transform() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let cards = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let point = Point::from((
            f64::from(cards[1].rect.loc.x) + f64::from(cards[1].rect.size.w) / 2.0,
            f64::from(cards[1].rect.loc.y) + f64::from(cards[1].rect.size.h) / 2.0,
        ));
        let (index, workspace) = view_hit(&models, &[true, true], size, ViewMode::Overview, point)
            .expect("second card target");
        assert_eq!(index, 1);
        assert_eq!(workspace, Point::from((640.0, 400.0)));
        assert_eq!(
            overview_click_target(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                point,
                0x110
            ),
            Some(ViewMode::Workspace(1))
        );
        assert_eq!(
            overview_click_target(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                point,
                0x111
            ),
            None
        );
        assert_eq!(
            overview_context_target(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                point,
                0x111
            ),
            Some(1)
        );
        assert_eq!(
            overview_context_target(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                point,
                0x110
            ),
            None
        );
        assert!(
            view_hit(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                (0.0, 0.0).into(),
            )
            .is_none()
        );

        let (index, workspace) = view_hit(
            &models,
            &[true, true],
            size,
            ViewMode::Workspace(1),
            Point::from((640.0, 400.0)),
        )
        .expect("full Workspace target");
        assert_eq!(index, 1);
        assert_eq!(workspace, Point::from((640.0, 400.0)));
    }

    #[test]
    fn overview_context_menu_owns_its_workspace_actions() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let menu = OverviewContextMenu {
            workspace: 1,
            origin: CorePoint::new(700.0, 360.0),
        };
        let frame = overview_menu_rect(size, menu);
        let action_point = |row: i32| {
            Point::from((
                f64::from(frame.x + 20),
                f64::from(
                    frame.y + OVERVIEW_MENU_TITLE_HEIGHT + row * OVERVIEW_MENU_ITEM_HEIGHT + 15,
                ),
            ))
        };

        assert_eq!(
            overview_menu_action(size, menu, action_point(0), 0x110),
            Some(OverviewMenuAction::Open)
        );
        assert_eq!(
            overview_menu_action(size, menu, action_point(1), 0x110),
            Some(OverviewMenuAction::Tiled)
        );
        assert_eq!(
            overview_menu_action(size, menu, action_point(2), 0x110),
            Some(OverviewMenuAction::Floating)
        );
        assert_eq!(
            overview_menu_action(size, menu, action_point(0), 0x111),
            None
        );
        assert_eq!(
            overview_menu_action(size, menu, (0.0, 0.0).into(), 0x110),
            None
        );
    }

    #[test]
    fn pointer_axis_frame_applies_immediate_configurable_scrolling() {
        let wheel = pointer_axis_frame(
            42,
            AxisSource::Wheel,
            Some(-3.0),
            Some(15.0),
            Some(-120.0),
            Some(120.0),
            ScrollSpeed::Standard,
            AxisRelativeDirection::Inverted,
            AxisRelativeDirection::Identical,
        );
        assert_eq!(wheel.time, 42);
        assert_eq!(wheel.source, Some(AxisSource::Continuous));
        assert_eq!(wheel.axis.0, -10.5);
        assert_eq!(wheel.axis.1, 10.5);
        assert_eq!(wheel.v120, None);
        assert_eq!(
            wheel.relative_direction,
            (
                AxisRelativeDirection::Inverted,
                AxisRelativeDirection::Identical
            )
        );
        assert_eq!(wheel.stop, (false, false));

        let finger_stop = pointer_axis_frame(
            43,
            AxisSource::Finger,
            None,
            Some(0.0),
            None,
            None,
            ScrollSpeed::Standard,
            AxisRelativeDirection::Identical,
            AxisRelativeDirection::Inverted,
        );
        assert_eq!(finger_stop.axis, (0.0, 0.0));
        assert_eq!(finger_stop.v120, None);
        assert_eq!(finger_stop.stop, (false, true));

        let v120_fallback = pointer_axis_frame(
            44,
            AxisSource::Wheel,
            None,
            None,
            None,
            Some(120.0),
            ScrollSpeed::Slow,
            AxisRelativeDirection::Identical,
            AxisRelativeDirection::Identical,
        );
        assert_eq!(v120_fallback.axis, (0.0, 6.0));
        assert_eq!(v120_fallback.source, Some(AxisSource::Continuous));
        assert_eq!(v120_fallback.v120, None);

        let qemu_zero_amount = pointer_axis_frame(
            45,
            AxisSource::Wheel,
            None,
            Some(0.0),
            None,
            Some(120.0),
            ScrollSpeed::Standard,
            AxisRelativeDirection::Identical,
            AxisRelativeDirection::Identical,
        );
        assert_eq!(qemu_zero_amount.axis, (0.0, 10.5));
        assert_eq!(qemu_zero_amount.source, Some(AxisSource::Continuous));
        assert_eq!(qemu_zero_amount.v120, None);

        let qemu_fast_raw_amount = |speed| {
            pointer_axis_frame(
                46,
                AxisSource::Wheel,
                None,
                Some(240.0),
                None,
                Some(120.0),
                speed,
                AxisRelativeDirection::Identical,
                AxisRelativeDirection::Identical,
            )
            .axis
            .1
        };
        assert_eq!(qemu_fast_raw_amount(ScrollSpeed::Slow), 6.0);
        assert_eq!(qemu_fast_raw_amount(ScrollSpeed::Standard), 10.5);
        assert_eq!(qemu_fast_raw_amount(ScrollSpeed::Fast), 18.0);

        let continuous_wheel = pointer_axis_frame(
            47,
            AxisSource::Wheel,
            None,
            Some(240.0),
            None,
            Some(120.0),
            ScrollSpeed::Fast,
            AxisRelativeDirection::Identical,
            AxisRelativeDirection::Identical,
        );
        assert_eq!(continuous_wheel.source, Some(AxisSource::Continuous));
        assert_eq!(continuous_wheel.v120, None);
    }

    #[test]
    fn wheel_animation_preserves_distance_and_finishes_with_stop() {
        let now = Instant::now();
        let mut animation = WheelAnimation {
            horizontal_remaining: 0.0,
            vertical_remaining: 10.5,
            frames_remaining: WHEEL_ANIMATION_FRAMES,
            next_frame_at: now,
            time: 100,
            horizontal_direction: AxisRelativeDirection::Identical,
            vertical_direction: AxisRelativeDirection::Inverted,
        };
        let mut total = 0.0;
        for index in 0..WHEEL_ANIMATION_FRAMES {
            let at = now + WHEEL_ANIMATION_INTERVAL * u32::from(index);
            let (frame, done) = animation.next_frame(at).expect("scheduled frame");
            assert_eq!(frame.source, Some(AxisSource::Continuous));
            assert_eq!(frame.v120, None);
            assert_eq!(frame.relative_direction.1, AxisRelativeDirection::Inverted);
            total += frame.axis.1;
            assert_eq!(done, index + 1 == WHEEL_ANIMATION_FRAMES);
            assert_eq!(frame.stop.1, done);
        }
        assert!((total - 10.5).abs() < 1e-10);
        assert_eq!(animation.frames_remaining, 0);
    }

    #[test]
    fn wheel_animation_decelerates_without_losing_distance() {
        let now = Instant::now();
        let mut animation = WheelAnimation {
            horizontal_remaining: 0.0,
            vertical_remaining: 10.5,
            frames_remaining: WHEEL_ANIMATION_FRAMES,
            next_frame_at: now,
            time: 100,
            horizontal_direction: AxisRelativeDirection::Identical,
            vertical_direction: AxisRelativeDirection::Identical,
        };
        let mut values = Vec::new();
        for index in 0..WHEEL_ANIMATION_FRAMES {
            let at = now + WHEEL_ANIMATION_INTERVAL * u32::from(index);
            let (frame, _) = animation.next_frame(at).expect("scheduled frame");
            values.push(frame.axis.1);
        }
        assert!(values.windows(2).all(|pair| pair[0] > pair[1]));
        assert!((values.iter().sum::<f64>() - 10.5).abs() < 1e-10);
    }

    #[test]
    fn rapid_wheel_notches_merge_without_queuing_another_animation() {
        let now = Instant::now();
        let mut animation = WheelAnimation {
            horizontal_remaining: 0.0,
            vertical_remaining: 10.5,
            frames_remaining: 3,
            next_frame_at: now,
            time: 100,
            horizontal_direction: AxisRelativeDirection::Identical,
            vertical_direction: AxisRelativeDirection::Identical,
        };
        animation.merge(0.0, 10.5, 101);
        assert_eq!(animation.vertical_remaining, 21.0);
        assert_eq!(animation.frames_remaining, WHEEL_ANIMATION_FRAMES);
        assert_eq!(animation.time, 101);
    }

    #[test]
    fn rapid_wheel_notches_have_a_bounded_pending_distance() {
        let now = Instant::now();
        let mut animation = WheelAnimation {
            horizontal_remaining: 0.0,
            vertical_remaining: 10.5,
            frames_remaining: WHEEL_ANIMATION_FRAMES,
            next_frame_at: now,
            time: 100,
            horizontal_direction: AxisRelativeDirection::Identical,
            vertical_direction: AxisRelativeDirection::Identical,
        };
        for time in 101..111 {
            animation.merge(0.0, 10.5, time);
        }
        assert_eq!(animation.vertical_remaining, WHEEL_MAX_PENDING_PIXELS);
        animation.merge(0.0, -100.0, 111);
        assert_eq!(animation.vertical_remaining, -WHEEL_MAX_PENDING_PIXELS);
    }

    #[test]
    fn work_and_overview_reference_the_same_workspace_index() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let overview = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let work = workspace_views(&models, &[true, true], size, ViewMode::Workspace(1));
        assert_eq!(overview[1].index, work[0].index);
        assert_eq!(overview[1].view.frame, work[0].view.frame);
        assert_eq!(work[0].rect, Rectangle::from_size((1280, 800).into()));
    }

    #[test]
    fn overview_scales_the_full_workspace_source_instead_of_cropping_it() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let cards = workspace_views(&models, &[true, true], size, ViewMode::Overview);

        assert!(cards[0].rect.size.w < size.w);
        assert!(cards[0].rect.size.h < size.h);
        assert_eq!(
            workspace_view_source(&cards[0], 1.0),
            Rectangle::from_size((1280.0, 800.0).into())
        );
    }

    #[test]
    fn output_damage_uses_the_same_live_view_geometry() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let cards = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let changed = vec![(models[1].id(), core_rect(size))];

        assert_eq!(
            output_damage(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                &changed,
                false,
                1.0,
            ),
            vec![cards[1].rect.to_physical(1)]
        );
        assert!(
            output_damage(
                &models,
                &[true, true],
                size,
                ViewMode::Workspace(0),
                &changed,
                false,
                1.0,
            )
            .is_empty()
        );
        assert_eq!(
            output_damage(
                &models,
                &[true, true],
                size,
                ViewMode::Overview,
                &changed,
                true,
                1.0,
            ),
            vec![Rectangle::from_size(size)]
        );
    }

    #[test]
    fn workspace_overview_transition_uses_accepted_geometry_and_timing() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let from = workspace_views(&models, &[true, true], size, ViewMode::Workspace(0));
        let to = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let started_at = Instant::now();
        let transition = ViewTransition {
            from: from.clone(),
            to: to.clone(),
            started_at,
            duration: OVERVIEW_ENTER_DURATION,
            reduced_motion: false,
        };
        assert_eq!(transition.frame(started_at), from);
        let midpoint = transition.frame(started_at + OVERVIEW_ENTER_DURATION / 2);
        assert!(midpoint[0].rect.size.w < from[0].rect.size.w);
        assert!(midpoint[0].rect.size.w > to[0].rect.size.w);
        assert_eq!(transition.frame(started_at + OVERVIEW_ENTER_DURATION), to);
        assert!(transition.finished(started_at + OVERVIEW_ENTER_DURATION));
    }

    #[test]
    fn overview_hover_waits_until_zoom_geometry_has_settled() {
        assert_eq!(
            overview_hover_during_transition(ViewMode::Overview, true, Some(0)),
            None
        );
        assert_eq!(
            overview_hover_during_transition(ViewMode::Workspace(0), false, Some(0)),
            None
        );
        assert_eq!(
            overview_hover_during_transition(ViewMode::Overview, false, Some(0)),
            Some(0)
        );
    }

    #[test]
    fn overview_transition_zooms_only_the_selected_workspace_card() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let overview = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let started_at = Instant::now();

        for selected in [0, 1] {
            let workspace =
                workspace_views(&models, &[true, true], size, ViewMode::Workspace(selected));
            let entering = ViewTransition {
                from: overview.clone(),
                to: workspace,
                started_at,
                duration: OVERVIEW_EXIT_DURATION,
                reduced_motion: false,
            };
            let midpoint = entering.frame(started_at + OVERVIEW_EXIT_DURATION / 2);
            assert_eq!(
                midpoint.first().map(|view| view.index),
                Some(selected),
                "selected Workspace must composite above fading siblings"
            );
            let selected_view = midpoint
                .iter()
                .find(|view| view.index == selected)
                .expect("selected Workspace remains visible");
            assert!(selected_view.rect.size.w > overview[selected].rect.size.w);
            let sibling = usize::from(selected == 0);
            let sibling_view = midpoint
                .iter()
                .find(|view| view.index == sibling)
                .expect("sibling Workspace fades in place");
            assert_eq!(sibling_view.rect, overview[sibling].rect);
            assert!(sibling_view.alpha < 1.0);
        }
    }

    #[test]
    fn reduced_motion_keeps_the_selected_workspace_above_siblings() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let overview = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let started_at = Instant::now();

        for selected in [0, 1] {
            let transition = ViewTransition {
                from: overview.clone(),
                to: workspace_views(&models, &[true, true], size, ViewMode::Workspace(selected)),
                started_at,
                duration: REDUCED_MOTION_VIEW_DURATION,
                reduced_motion: true,
            };
            let midpoint = transition.frame(started_at + REDUCED_MOTION_VIEW_DURATION / 2);
            assert_eq!(
                midpoint.first().map(|view| view.index),
                Some(selected),
                "selected Workspace crossfade must composite above fading siblings"
            );
        }
    }

    #[test]
    fn reduced_motion_transition_crossfades_without_spatial_motion() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let from = workspace_views(&models, &[true, true], size, ViewMode::Workspace(0));
        let to = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let started_at = Instant::now();
        let transition = ViewTransition {
            from: from.clone(),
            to: to.clone(),
            started_at,
            duration: REDUCED_MOTION_VIEW_DURATION,
            reduced_motion: true,
        };
        let quarter = transition.frame(started_at + REDUCED_MOTION_VIEW_DURATION / 4);
        assert_eq!(quarter[0].rect, from[0].rect);
        assert!((quarter[0].alpha - 0.75).abs() < f32::EPSILON);
        assert_eq!(quarter[from.len()].rect, to[0].rect);
        assert!((quarter[from.len()].alpha - 0.25).abs() < f32::EPSILON);
        let midpoint = transition.frame(started_at + REDUCED_MOTION_VIEW_DURATION / 2);
        assert_eq!(midpoint[0].rect, from[0].rect);
        assert_eq!(midpoint[from.len()].rect, to[0].rect);
        assert!((midpoint[0].alpha - 0.5).abs() < f32::EPSILON);
        assert!((midpoint[from.len()].alpha - 0.5).abs() < f32::EPSILON);
        assert_eq!(
            transition.frame(started_at + REDUCED_MOTION_VIEW_DURATION),
            to
        );
    }

    #[test]
    fn branding_frame_keeps_its_pixels_and_aspect_ratio() {
        let image = cairo::ImageSurface::create(cairo::Format::ARgb32, 8, 4).unwrap();
        let context = cairo::Context::new(&image).unwrap();
        context.set_source_rgb(1.0, 0.5, 0.0);
        context.paint().unwrap();
        drop(context);
        let mut result = compose_handoff_image(&image, (8, 8).into()).unwrap();
        let data = result.data().unwrap();
        assert_eq!(&data[0..4], &[0, 0, 0, 255]);
        assert_eq!(&data[4 * 8 * 3..4 * 8 * 3 + 4], &[0, 128, 255, 255]);
    }

    #[test]
    fn desktop_handoff_cover_is_opaque_black() {
        let mut buffer = create_session_transition_overlay((8, 8).into()).unwrap();
        buffer
            .render()
            .draw(|pixels| {
                for pixel in pixels.as_chunks::<4>().0 {
                    assert_eq!(u32::from_ne_bytes(*pixel), 0xff000000);
                }
                Ok::<_, std::convert::Infallible>(Vec::new())
            })
            .unwrap();
    }

    #[test]
    fn authenticated_session_fades_from_the_handoff_color() {
        let started = Instant::now();
        assert_eq!(session_fade_alpha(Some(started), started, false), 1.0);
        let midpoint =
            session_fade_alpha(Some(started), started + SESSION_FADE_IN_DURATION / 2, false);
        assert!((midpoint - 0.5).abs() < f32::EPSILON);
        assert_eq!(
            session_fade_alpha(Some(started), started + SESSION_FADE_IN_DURATION, false,),
            0.0
        );
        assert_eq!(session_fade_alpha(None, started, false), 0.0);
    }

    #[test]
    fn reduced_motion_uses_the_short_session_fade() {
        let started = Instant::now();
        assert_eq!(
            session_fade_alpha(
                Some(started),
                started + REDUCED_MOTION_SESSION_FADE_IN_DURATION,
                true,
            ),
            0.0
        );
    }

    #[test]
    fn workspace_transition_reverses_from_the_visible_frame() {
        let size = Size::<i32, Physical>::from((1280, 800));
        let models = models(size);
        let workspace = workspace_views(&models, &[true, true], size, ViewMode::Workspace(0));
        let overview = workspace_views(&models, &[true, true], size, ViewMode::Overview);
        let started_at = Instant::now();
        let entering = ViewTransition {
            from: workspace.clone(),
            to: overview,
            started_at,
            duration: OVERVIEW_ENTER_DURATION,
            reduced_motion: false,
        };
        let visible = entering.frame(started_at + OVERVIEW_ENTER_DURATION / 3);
        let reversing = ViewTransition {
            from: visible.clone(),
            to: workspace,
            started_at: started_at + OVERVIEW_ENTER_DURATION / 3,
            duration: OVERVIEW_EXIT_DURATION,
            reduced_motion: false,
        };
        assert_eq!(reversing.frame(reversing.started_at), visible);
        assert!(
            !reversing
                .finished(reversing.started_at + OVERVIEW_EXIT_DURATION - Duration::from_millis(1))
        );
        assert!(reversing.finished(reversing.started_at + OVERVIEW_EXIT_DURATION));
    }

    #[test]
    fn floating_move_preserves_size_and_uses_pointer_delta() {
        let geometry = CoreRect::new(200, 100, 700, 500);
        assert_eq!(
            translated_geometry(
                geometry,
                CorePoint::new(320.0, 240.0),
                CorePoint::new(410.0, 180.0),
            ),
            CoreRect::new(290, 40, 700, 500)
        );
    }

    #[test]
    fn floating_drag_edges_choose_quarter_maximize_and_half_workspace_placements() {
        let work_area = CoreRect::new(64, 0, 1216, 800);
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(100.0, 8.0), 16, 24),
            Some(FloatingPlacement::TopLeftQuarter)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(672.0, 8.0), 16, 24),
            Some(FloatingPlacement::Maximized)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(1200.0, 8.0), 16, 24),
            Some(FloatingPlacement::TopRightQuarter)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(672.0, 20.0), 16, 24),
            None
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(66.0, 300.0), 16, 24),
            Some(FloatingPlacement::LeftHalf)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(1278.0, 300.0), 16, 24),
            Some(FloatingPlacement::RightHalf)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(400.0, 400.0), 16, 24),
            None
        );
        assert_eq!(WINDOW_BUTTON_LAYOUT, ":minimize,maximize,close");
    }

    #[test]
    fn floating_snap_preview_animates_from_the_dragged_window_to_the_target() {
        let started_at = Instant::now();
        let from = CoreRect::new(200, 100, 700, 500);
        let target = CoreRect::new(64, 0, 608, 800);
        let preview = SnapPreview {
            workspace: 0,
            window: WindowId(9),
            placement: FloatingPlacement::LeftHalf,
            from,
            target,
            started_at,
        };

        assert_eq!(preview.geometry_at(started_at), from);
        assert_eq!(
            preview.geometry_at(started_at + SNAP_PREVIEW_DURATION / 2),
            CoreRect::new(132, 50, 654, 650)
        );
        assert_eq!(
            preview.geometry_at(started_at + SNAP_PREVIEW_DURATION),
            target
        );
        assert!(preview.is_animating(started_at + SNAP_PREVIEW_DURATION / 2));
        assert!(!preview.is_animating(started_at + SNAP_PREVIEW_DURATION));
        assert_eq!(border_rects(target, SNAP_PREVIEW_BORDER_WIDTH)[0].height, 3);
    }

    #[test]
    fn floating_snap_preview_targets_match_committed_placements_and_cancel_away_from_edges() {
        let work_area = CoreRect::new(64, 0, 1216, 800);
        assert_eq!(
            floating_placement_geometry(work_area, FloatingPlacement::Maximized),
            work_area
        );
        assert_eq!(
            floating_placement_geometry(work_area, FloatingPlacement::TopLeftQuarter),
            CoreRect::new(64, 0, 608, 400)
        );
        assert_eq!(
            floating_placement_geometry(work_area, FloatingPlacement::TopRightQuarter),
            CoreRect::new(672, 0, 608, 400)
        );
        assert_eq!(
            floating_placement_geometry(work_area, FloatingPlacement::LeftHalf),
            CoreRect::new(64, 0, 608, 800)
        );
        assert_eq!(
            floating_placement_geometry(work_area, FloatingPlacement::RightHalf),
            CoreRect::new(672, 0, 608, 800)
        );
        assert_eq!(
            floating_snap_placement(work_area, CorePoint::new(500.0, 300.0), 16, 24),
            None
        );
    }

    #[test]
    fn fixed_size_snap_targets_anchor_without_changing_shape() {
        let work_area = CoreRect::new(64, 0, 1216, 800);
        let fixed_size = (344, 524);
        let expected = [
            (
                FloatingPlacement::Maximized,
                CoreRect::new(500, 0, 344, 524),
            ),
            (
                FloatingPlacement::TopLeftQuarter,
                CoreRect::new(64, 0, 344, 524),
            ),
            (
                FloatingPlacement::TopRightQuarter,
                CoreRect::new(936, 0, 344, 524),
            ),
            (
                FloatingPlacement::LeftHalf,
                CoreRect::new(64, 138, 344, 524),
            ),
            (
                FloatingPlacement::RightHalf,
                CoreRect::new(936, 138, 344, 524),
            ),
        ];

        for (placement, geometry) in expected {
            assert_eq!(
                snap_target_geometry(work_area, placement, Some(fixed_size)),
                geometry
            );
            assert_eq!((geometry.width, geometry.height), fixed_size);
            assert!(work_area.contains_i32(geometry.x, geometry.y));
            assert!(work_area.contains_i32(geometry.right() - 1, geometry.bottom() - 1));
        }
    }

    #[test]
    fn resizable_snap_targets_keep_existing_tile_geometry() {
        let work_area = CoreRect::new(64, 0, 1216, 800);
        for placement in [
            FloatingPlacement::Maximized,
            FloatingPlacement::TopLeftQuarter,
            FloatingPlacement::TopRightQuarter,
            FloatingPlacement::LeftHalf,
            FloatingPlacement::RightHalf,
        ] {
            assert_eq!(
                snap_target_geometry(work_area, placement, None),
                floating_placement_geometry(work_area, placement)
            );
        }
    }

    #[test]
    fn exact_geometry_preserves_oversized_clients_instead_of_faking_a_resize() {
        let work_area = CoreRect::new(64, 0, 1216, 800);
        assert_eq!(
            fixed_floating_placement_geometry(
                work_area,
                (1400, 900),
                FloatingPlacement::TopRightQuarter
            ),
            CoreRect::new(64, 0, 1400, 900)
        );
    }

    #[test]
    fn floating_resize_hit_zones_cover_edges_and_corners_without_stealing_content() {
        let geometry = CoreRect::new(200, 100, 700, 500);
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(202.0, 102.0), 10),
            Some(xdg_toplevel::ResizeEdge::TopLeft)
        );
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(898.0, 598.0), 10),
            Some(xdg_toplevel::ResizeEdge::BottomRight)
        );
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(550.0, 104.0), 10),
            Some(xdg_toplevel::ResizeEdge::Top)
        );
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(205.0, 350.0), 10),
            Some(xdg_toplevel::ResizeEdge::Left)
        );
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(550.0, 350.0), 10),
            None
        );
        assert_eq!(
            floating_resize_edge(geometry, CorePoint::new(199.0, 350.0), 10),
            None
        );
    }

    #[test]
    fn floating_resize_anchors_opposite_edges_and_enforces_minimums() {
        let geometry = CoreRect::new(200, 100, 700, 500);
        assert_eq!(
            resized_geometry(
                geometry,
                CorePoint::new(200.0, 100.0),
                CorePoint::new(300.0, 180.0),
                xdg_toplevel::ResizeEdge::TopLeft,
            ),
            CoreRect::new(300, 180, 600, 420)
        );
        assert_eq!(
            resized_geometry(
                geometry,
                CorePoint::new(900.0, 600.0),
                CorePoint::new(100.0, 50.0),
                xdg_toplevel::ResizeEdge::BottomRight,
            ),
            CoreRect::new(200, 100, 160, 120)
        );
    }

    #[test]
    fn renderer_consumes_the_authoritative_scene_front_to_back() {
        let output = CoreRect::new(0, 0, 1280, 800);
        let mut workspace = Workspace::new(
            WorkspaceId(1),
            "Workspace 1",
            output,
            outpost_tokens::RAIL_WIDTH,
        );
        workspace
            .map_window(WindowId(1), CoreRect::new(140, 80, 700, 500))
            .expect("first client");
        workspace
            .map_window(WindowId(2), CoreRect::new(220, 140, 700, 500))
            .expect("second client");
        workspace
            .add_popup(
                SurfaceId(10),
                WindowId(2),
                CoreRect::new(240, 180, 180, 240),
            )
            .expect("client popup");
        workspace.add_overlay(SurfaceId(11), CoreRect::new(0, 240, 180, 300));

        let scene = workspace.scene_plan();
        let targets = scene_entries_front_to_back(&scene)
            .map(|entry| entry.target)
            .collect::<Vec<_>>();
        assert_eq!(
            targets,
            vec![
                SceneTarget::Overlay(SurfaceId(11)),
                SceneTarget::Popup {
                    surface: SurfaceId(10),
                    owner: WindowId(2),
                },
                SceneTarget::Client(WindowId(2)),
                SceneTarget::Client(WindowId(1)),
                SceneTarget::Rail,
                SceneTarget::Wallpaper,
            ]
        );
    }

    #[test]
    fn tiled_geometry_positions_the_client_window_not_its_outer_surface() {
        let tile = CoreRect::new(outpost_tokens::RAIL_WIDTH, 0, 1224, 800);
        let client_window_geometry = Rectangle::new((68, 76).into(), (1224, 800).into());
        assert_eq!(
            surface_tree_origin(tile, client_window_geometry),
            (outpost_tokens::RAIL_WIDTH - 68, -76)
        );
    }

    #[test]
    fn parented_dialogs_keep_the_size_limits_of_the_client() {
        let work_area = CoreRect::new(0, 60, 1280, 740);
        for (min, max, size) in [
            ((0, 0), (0, 0), (768, 370)),
            ((900, 600), (0, 0), (900, 600)),
            ((344, 200), (344, 200), (344, 200)),
            ((2000, 1500), (0, 0), (1280, 740)),
        ] {
            let dialog = parented_dialog_rect(work_area, min, max);
            assert_eq!((dialog.width, dialog.height), size);
            assert_eq!(dialog.x - work_area.x, work_area.right() - dialog.right());
            assert_eq!(dialog.y - work_area.y, work_area.bottom() - dialog.bottom());
        }
    }

    #[test]
    fn rail_confirmation_centers_on_selected_window_and_fits_its_monitor() {
        let work = CoreRect::new(1280, 0, 1280, 740);
        let selected = CoreRect::new(1400, 100, 800, 500);
        let size = parented_dialog_rect(work, (360, 180), (360, 180));
        assert_eq!(
            centered_fixed_geometry(selected, (size.width, size.height), work),
            CoreRect::new(1620, 260, 360, 180)
        );
        let edge = centered_fixed_geometry(
            CoreRect::new(2460, 640, 100, 100),
            (size.width, size.height),
            work,
        );
        assert_eq!(edge, CoreRect::new(2200, 560, 360, 180));
    }

    #[test]
    fn fixed_client_resize_preserves_center_and_stays_in_work_area() {
        let work_area = CoreRect::new(72, 0, 1208, 800);
        assert_eq!(
            centered_fixed_geometry(CoreRect::new(220, 100, 900, 600), (344, 500), work_area),
            CoreRect::new(498, 150, 344, 500)
        );
        assert_eq!(
            centered_fixed_geometry(CoreRect::new(1100, 650, 180, 150), (740, 560), work_area),
            CoreRect::new(540, 240, 740, 560)
        );
    }

    #[test]
    fn transitional_client_buffers_are_clipped_to_authoritative_window_geometry() {
        let buffer = SolidColorBuffer::new((1208, 800), [1.0, 1.0, 1.0, 1.0]);
        let stale_tiled_buffer =
            SolidColorRenderElement::from_buffer(&buffer, (256, 120), 1.0, 1.0, Kind::Unspecified);
        let floating_geometry = Rectangle::new((256, 120).into(), (840, 560).into());

        let clipped = CropRenderElement::from_element(
            stale_tiled_buffer,
            1.0,
            floating_geometry.to_physical(1),
        )
        .expect("stale client buffer overlaps the floating window");

        assert_eq!(
            clipped.geometry(1.0.into()),
            floating_geometry.to_physical(1)
        );
    }

    #[test]
    fn a_portal_dialog_needs_one_workspace_that_asked() {
        assert_eq!(only_workspace(&[Some(1)]), Some(1));
        assert_eq!(only_workspace(&[Some(1), Some(1)]), Some(1));
        assert_eq!(only_workspace(&[Some(0), Some(1)]), None);
        assert_eq!(only_workspace(&[None, Some(1)]), None);
        assert_eq!(only_workspace(&[Some(1), None]), None);
        assert_eq!(only_workspace(&[]), None);
    }

    #[test]
    fn later_toplevels_inherit_their_wayland_clients_workspace() {
        assert_eq!(
            choose_client_workspace(Some(1), &[0, 1], &[true, true]),
            Some(1)
        );
        assert_eq!(
            choose_client_workspace(Some(0), &[3, 0], &[true, true]),
            Some(0)
        );
        assert_eq!(
            choose_client_workspace(None, &[1, 0], &[true, true]),
            Some(1)
        );
        assert_eq!(
            choose_client_workspace(Some(0), &[3, 0], &[false, true]),
            Some(1)
        );
    }

    #[test]
    fn new_floating_windows_use_a_bounded_logical_pixel_default_without_changing_the_rail() {
        let work_area = CoreRect::new(
            outpost_tokens::RAIL_WIDTH,
            0,
            1280 - outpost_tokens::RAIL_WIDTH,
            800,
        );
        assert_eq!(outpost_tokens::RAIL_WIDTH, 56);
        assert_eq!(
            default_floating_rect(work_area),
            CoreRect::new(212, 100, 912, 600)
        );
        assert_eq!(
            default_floating_rect(CoreRect::new(
                outpost_tokens::RAIL_WIDTH,
                0,
                2194 - outpost_tokens::RAIL_WIDTH,
                1234,
            )),
            CoreRect::new(669, 317, 912, 600)
        );
        assert_eq!(
            default_floating_rect(CoreRect::new(
                outpost_tokens::RAIL_WIDTH,
                0,
                800 - outpost_tokens::RAIL_WIDTH,
                480,
            )),
            CoreRect::new(88, 32, 680, 416)
        );
    }

    #[test]
    fn workspace_rail_uses_a_one_pixel_dark_trailing_edge() {
        let output = CoreRect::new(0, 0, 1280, 800);
        let work_area = CoreRect::new(
            outpost_tokens::RAIL_WIDTH,
            0,
            1280 - outpost_tokens::RAIL_WIDTH,
            800,
        );
        assert_eq!(
            rail_edge_rect(output, work_area),
            CoreRect::new(outpost_tokens::RAIL_WIDTH - 1, 0, 1, 800)
        );

        let edge = outpost_tokens::RAIL_EDGE.as_srgba_f32();
        let rail = outpost_tokens::RAIL.as_srgba_f32();
        assert!(edge[0] < rail[0] && edge[1] < rail[1] && edge[2] < rail[2]);
        assert!(edge[3] > 0.9);
    }
}

#[test]
fn fullscreen_configure_accepts_size_and_clears_conflicting_states() {
    let mut state = smithay::wayland::shell::xdg::ToplevelState::default();
    let work = CoreRect::new(0, 0, 1280, 744);
    let output = CoreRect::new(0, 0, 1280, 800);
    configure_client_window(&mut state, work, FloatingPlacement::LeftHalf, false);
    configure_client_window(&mut state, output, FloatingPlacement::LeftHalf, true);
    assert_eq!(state.size, Some((1280, 800).into()));
    assert!(state.states.contains(xdg_toplevel::State::Fullscreen));
    assert!(!state.states.contains(xdg_toplevel::State::TiledLeft));
    assert!(!state.states.contains(xdg_toplevel::State::Maximized));
    configure_client_window(&mut state, work, FloatingPlacement::Maximized, false);
    assert!(!state.states.contains(xdg_toplevel::State::Fullscreen));
    assert!(state.states.contains(xdg_toplevel::State::Maximized));
    assert_eq!(state.size, Some((1280, 744).into()));
}

#[test]
fn geometry_configures_preserve_seat_owned_activation() {
    let mut state = smithay::wayland::shell::xdg::ToplevelState::default();
    let area = CoreRect::new(800, 0, 800, 600);
    for active in [false, true] {
        update_client_activation(
            &mut state.states,
            (0, WindowId(1)),
            active.then_some((0, WindowId(1))),
        );
        for fullscreen in [true, false] {
            configure_client_window(&mut state, area, FloatingPlacement::Maximized, fullscreen);
            assert_eq!(
                state.states.contains(xdg_toplevel::State::Activated),
                active
            );
        }
    }
}
