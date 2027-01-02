use std::{
    collections::BTreeSet,
    env,
    ffi::OsStr,
    fs,
    io::{self, Write},
    mem::MaybeUninit,
    os::unix::ffi::OsStringExt,
    os::unix::net::UnixStream,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use outpost_platform::{SealedWorkspacePolicy, WorkspacePolicy};
use outpost_workspace::{
    ApplicationAppearance, ApplicationLaunch, ReceivedRequest, SupervisorChannel,
    SupervisorRequest, clear_close_on_exec,
    file_service::{FileScope, encode_response},
    owned_fd_from_argument, set_close_on_exec,
};

fn main() {
    // The compositor stops this process when readiness closes, so an error has to be written first.
    let mut readiness = None;
    if let Err(error) = run(&mut readiness) {
        eprintln!("outpost-workspace-supervisor: {error}");
        std::process::exit(1);
    }
}

#[derive(Default)]
struct HostPortal {
    pid: Option<u32>,
    attempts: std::collections::VecDeque<Instant>,
    retry_at: Option<Instant>,
}

impl HostPortal {
    fn allow_start(&mut self, now: Instant) -> bool {
        self.attempts
            .retain(|t| now.duration_since(*t) < Duration::from_secs(30));
        if self.pid.is_some() {
            return false;
        }
        if self.attempts.len() >= 3 {
            self.retry_at = Some(self.attempts[0] + Duration::from_secs(30));
            return false;
        }
        self.retry_at = None;
        self.attempts.push_back(now);
        true
    }

    fn start(
        &mut self,
        display: Option<&OsStr>,
        children: &mut Vec<Child>,
        channel: &SupervisorChannel,
    ) {
        let Some(display) = display.filter(|d| !d.is_empty()) else {
            return;
        };
        if !self.allow_start(Instant::now()) {
            return;
        }
        match host_portal_command(display).and_then(|mut cmd| cmd.spawn()) {
            Ok(child) => {
                self.pid = Some(child.id());
                // Without this record the dialogs open in this Workspace.
                let _ = channel.send_host_portal(Some(child.id()));
                children.push(child);
            }
            // A failed exec generates no child exit event. Schedule a retry
            // without filling the supervisor's unread stderr pipe.
            Err(_) => self.retry_at = Some(Instant::now() + Duration::from_secs(30)),
        }
    }
}

fn host_portal_command(display: &OsStr) -> io::Result<Command> {
    let mut dirs = vec![
        outpost_workspace::flatpak_store()?.join("exports/share"),
        PathBuf::from("/var/lib/flatpak/exports/share"),
    ];
    let data = env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(env::split_paths(&data).filter(|p| p.is_absolute()));
    let mut cmd = Command::new("/usr/libexec/xdg-desktop-portal-gtk");
    cmd.arg("--replace")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("GTK_USE_PORTAL")
        .env_remove("OUTPOST_WORKSPACE_CONTROL_FD")
        .env("WAYLAND_DISPLAY", display)
        .env("GDK_BACKEND", "wayland")
        .env(
            "XDG_DATA_DIRS",
            env::join_paths(dirs).map_err(io::Error::other)?,
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let supervisor = std::process::id();
    // SAFETY: the child uses only signal-mask and process-control syscalls.
    unsafe {
        cmd.pre_exec(move || {
            unblock_child_exit_signal()?;
            #[cfg(target_os = "linux")]
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != supervisor {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    Ok(cmd)
}

#[test]
fn host_portal_has_one_owner_and_bounded_restarts() {
    let mut portal = HostPortal::default();
    let now = Instant::now();
    assert!(portal.allow_start(now));
    portal.pid = Some(42);
    assert!(!portal.allow_start(now));
    portal.pid = None;
    assert!(portal.allow_start(now));
    assert!(portal.allow_start(now));
    assert!(!portal.allow_start(now));
    assert_eq!(portal.retry_at, Some(now + Duration::from_secs(30)));
    assert_eq!(
        wait_for_event(-1, None, -1, Some(now)).unwrap(),
        SupervisorEvent::RetryPortal
    );
    assert!(portal.allow_start(now + Duration::from_secs(30)));
    assert_eq!(portal.retry_at, None);
}

fn run(readiness: &mut Option<UnixStream>) -> Result<(), Box<dyn std::error::Error>> {
    set_child_subreaper(true)?;
    let control = env::var_os("OUTPOST_WORKSPACE_CONTROL_FD")
        .ok_or("missing Workspace control descriptor")?;
    let control = owned_fd_from_argument(&control)?;
    set_close_on_exec(control.as_raw_fd())?;
    let channel = SupervisorChannel::from_owned_fd(control);
    let ready_fd = env::var_os("OUTPOST_WORKSPACE_READY_FD")
        .ok_or("missing Workspace readiness descriptor")?;
    let ready = readiness.insert(UnixStream::from(owned_fd_from_argument(&ready_fd)?));
    let policy = env::var("OUTPOST_WORKSPACE_POLICY").map_err(|_| "missing Workspace policy")?;
    let policy = WorkspacePolicy::parse(&policy)?;
    let wayland_display = env::var_os("OUTPOST_WAYLAND_DISPLAY");
    let network_lease = env::var_os("OUTPOST_WORKSPACE_NETWORK_LEASE_FD")
        .map(|value| {
            let lease = owned_fd_from_argument(&value)?;
            set_close_on_exec(lease.as_raw_fd())?;
            Ok::<UnixStream, Box<dyn std::error::Error>>(UnixStream::from(lease))
        })
        .transpose()?;
    let child_events = child_exit_events()?;
    let file_scope = FileScope::from_environment(policy.shares())?;
    let portal_pids = outpost_workspace::portals::parse_service_pids(
        &env::var(outpost_workspace::portals::SERVICE_PIDS_ENV).unwrap_or_default(),
    )?;
    let mut children = Vec::new();
    let mut host_portal = HostPortal::default();
    let mut launch_sequence = 0_u64;
    let mut host_browser_instance = None;
    ready.write_all(b"ready\n")?;
    *readiness = None;

    loop {
        let reaped = reap_finished(&mut children)?;
        if reaped.iter().any(|pid| portal_pids.contains(pid)) {
            shutdown_children(&mut children)?;
            return Err("Workspace portal service exited; closing its application domain".into());
        }
        if host_portal.pid.is_some_and(|pid| reaped.contains(&pid)) {
            host_portal.pid = None;
            // Another program can get this process number.
            let _ = channel.send_host_portal(None);
            host_portal.start(wayland_display.as_deref(), &mut children, &channel);
        }
        if host_browser_instance.is_some_and(|pid| reaped.contains(&pid)) {
            host_browser_instance = None;
        }
        match wait_for_event(
            channel.as_raw_fd(),
            network_lease.as_ref().map(AsRawFd::as_raw_fd),
            child_events.as_raw_fd(),
            host_portal.retry_at,
        )? {
            SupervisorEvent::RetryPortal => {
                host_portal.start(wayland_display.as_deref(), &mut children, &channel);
                continue;
            }
            SupervisorEvent::ChildExited => {
                if drain_child_exit_events(child_events.as_raw_fd())? {
                    shutdown_children(&mut children)?;
                    return Ok(());
                }
                continue;
            }
            SupervisorEvent::LeaseLost => {
                shutdown_children(&mut children)?;
                return Err("Workspace network broker lease was lost".into());
            }
            SupervisorEvent::Control => {}
        }
        let received = match channel.receive() {
            Ok(received) => received,
            Err(error) => {
                shutdown_children(&mut children)?;
                return Err(error.into());
            }
        };
        match received.request {
            SupervisorRequest::StartHostPortal => {
                if portal_pids.is_empty() && outpost_workspace::portals::uses_host_portal(&policy) {
                    host_portal.start(wayland_display.as_deref(), &mut children, &channel);
                }
            }
            SupervisorRequest::Shutdown => {
                shutdown_children(&mut children)?;
                return Ok(());
            }
            // A file or program can be gone since the shell listed it. The
            // Workspace and its other programs keep running.
            _ => drop(serve(
                received,
                &policy,
                &file_scope,
                wayland_display.as_deref(),
                &mut children,
                &mut launch_sequence,
                &mut host_browser_instance,
            )),
        }
    }
}

/// An error refuses this one request.
fn serve(
    received: ReceivedRequest,
    policy: &SealedWorkspacePolicy,
    file_scope: &FileScope,
    wayland_display: Option<&OsStr>,
    children: &mut Vec<Child>,
    launch_sequence: &mut u64,
    host_browser_instance: &mut Option<u32>,
) -> Result<(), Box<dyn std::error::Error>> {
    match received.request {
        SupervisorRequest::Launch(request) => {
            *launch_sequence = launch_sequence.wrapping_add(1);
            let starts_host_browser_instance = !policy.profile().is_disposable()
                && request.application == ApplicationLaunch::Browser
                && host_browser_instance.is_none();
            let wayland_socket = received
                .wayland_socket
                .ok_or("launch request omitted its Wayland socket")?;
            clear_close_on_exec(wayland_socket.as_raw_fd())?;
            let child = spawn_application(
                policy.workspace().get(),
                policy.profile().is_disposable(),
                request.application,
                LaunchPreferences {
                    scale_percent: request.application_scale_percent,
                    appearance: request.appearance,
                    sequence: *launch_sequence,
                    start_browser_instance: starts_host_browser_instance,
                },
                wayland_socket.as_raw_fd(),
                wayland_display,
            )?;
            if starts_host_browser_instance {
                *host_browser_instance = Some(child.id());
            }
            children.push(child);
        }
        SupervisorRequest::LaunchFlatpak(request) => {
            let socket = received
                .wayland_socket
                .ok_or("Flatpak launch omitted Wayland socket")?;
            set_close_on_exec(socket.as_raw_fd())?;
            let mut command = Command::new("flatpak");
            command.arg("run").arg(format!("--{}", request.scope));
            configure_flatpak_theme(
                &mut command,
                &outpost_tokens::gtk_theme_data_dir(),
                env::var("GTK_THEME").ok().as_deref(),
            );
            command.arg(&request.reference);
            children.push(spawn_path_command(
                command,
                policy.profile().is_disposable(),
                request.application_scale_percent,
                request.appearance,
                socket.as_raw_fd(),
                wayland_display,
            )?);
        }
        SupervisorRequest::LaunchDesktop(request) => {
            *launch_sequence = launch_sequence.wrapping_add(1);
            if !outpost_desktop_application_is_installed(&request.application_id) {
                return Err("the requested Outpost application is not installed".into());
            }
            let wayland_socket = received
                .wayland_socket
                .ok_or("desktop launch request omitted its Wayland socket")?;
            clear_close_on_exec(wayland_socket.as_raw_fd())?;
            let mut command = Command::new("gtk-launch");
            command.arg(&request.application_id);
            children.push(spawn_path_command(
                command,
                policy.profile().is_disposable(),
                request.application_scale_percent,
                request.appearance,
                wayland_socket.as_raw_fd(),
                wayland_display,
            )?);
        }
        SupervisorRequest::FileQuery(query) => {
            let response = encode_response(file_scope, &query);
            let response_socket = received
                .response_socket
                .ok_or("file query omitted its response socket")?;
            let mut response_socket = UnixStream::from(response_socket);
            response_socket.write_all(&response)?;
        }
        SupervisorRequest::OpenPath(request) => {
            *launch_sequence = launch_sequence.wrapping_add(1);
            let requested = PathBuf::from(std::ffi::OsString::from_vec(request.path));
            let path = file_scope.authorize(&requested)?;
            let wayland_socket = received
                .wayland_socket
                .ok_or("open-path request omitted its Wayland socket")?;
            clear_close_on_exec(wayland_socket.as_raw_fd())?;
            children.push(spawn_path(
                policy.profile().is_disposable(),
                &path,
                LaunchPreferences {
                    scale_percent: request.application_scale_percent,
                    appearance: request.appearance,
                    sequence: *launch_sequence,
                    start_browser_instance: false,
                },
                wayland_socket.as_raw_fd(),
                wayland_display,
            )?);
        }
        SupervisorRequest::OpenPathWith(request) => {
            *launch_sequence = launch_sequence.wrapping_add(1);
            let requested = PathBuf::from(std::ffi::OsString::from_vec(request.path));
            let path = file_scope.authorize(&requested)?;
            if path.is_dir() && request.application != ApplicationLaunch::Terminal {
                return Err("an application file drop requires a file".into());
            }
            let wayland_socket = received
                .wayland_socket
                .ok_or("open-path-with request omitted its Wayland socket")?;
            clear_close_on_exec(wayland_socket.as_raw_fd())?;
            children.push(spawn_path_with(
                policy.workspace().get(),
                policy.profile().is_disposable(),
                request.application,
                &path,
                LaunchPreferences {
                    scale_percent: request.application_scale_percent,
                    appearance: request.appearance,
                    sequence: *launch_sequence,
                    start_browser_instance: false,
                },
                wayland_socket.as_raw_fd(),
                wayland_display,
            )?);
        }
        SupervisorRequest::OpenPathUsing(request) => {
            *launch_sequence = launch_sequence.wrapping_add(1);
            let requested = PathBuf::from(std::ffi::OsString::from_vec(request.path));
            let path = file_scope.authorize(&requested)?;
            if path.is_dir() {
                return Err("Open With requires a file".into());
            }
            let content_type =
                gio_content_type(&path).ok_or("the file content type could not be detected")?;
            if !gio_compatible_application_ids(&content_type)
                .iter()
                .any(|id| id == &request.application_id)
            {
                return Err("the selected application is not compatible with this file".into());
            }
            let wayland_socket = received
                .wayland_socket
                .ok_or("open-path-using request omitted its Wayland socket")?;
            clear_close_on_exec(wayland_socket.as_raw_fd())?;
            let mut command = Command::new("gtk-launch");
            command.arg(&request.application_id).arg(&path);
            children.push(spawn_path_command(
                command,
                policy.profile().is_disposable(),
                request.application_scale_percent,
                request.appearance,
                wayland_socket.as_raw_fd(),
                wayland_display,
            )?);
        }
        SupervisorRequest::StartHostPortal | SupervisorRequest::Shutdown => {}
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LaunchPreferences {
    scale_percent: u16,
    appearance: ApplicationAppearance,
    sequence: u64,
    start_browser_instance: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SupervisorEvent {
    Control,
    LeaseLost,
    ChildExited,
    RetryPortal,
}

fn wait_for_event(
    control: i32,
    lease: Option<i32>,
    child_events: i32,
    retry_at: Option<Instant>,
) -> io::Result<SupervisorEvent> {
    let mut descriptors = [
        libc::pollfd {
            fd: control,
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: lease.unwrap_or(-1),
            events: libc::POLLIN | libc::POLLHUP | libc::POLLERR,
            revents: 0,
        },
        libc::pollfd {
            fd: child_events,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    loop {
        let timeout = retry_at.map_or(-1, |deadline| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            remaining
                .as_nanos()
                .div_ceil(1_000_000)
                .min(i32::MAX as u128) as i32
        });
        // SAFETY: descriptors is initialized and writable for the duration of poll.
        let result =
            unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as _, timeout) };
        if result == 0 {
            return Ok(SupervisorEvent::RetryPortal);
        }
        if result > 0 {
            if lease.is_some() && descriptors[1].revents != 0 {
                return Ok(SupervisorEvent::LeaseLost);
            }
            if descriptors[2].revents != 0 {
                return Ok(SupervisorEvent::ChildExited);
            }
            if descriptors[0].revents != 0 {
                return Ok(SupervisorEvent::Control);
            }
            continue;
        }
        if result < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
    }
}

fn child_exit_events() -> io::Result<OwnedFd> {
    let mut signals = MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: signals points to writable sigset_t storage for both libc calls.
    if unsafe { libc::sigemptyset(signals.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: sigemptyset initialized signals and SIGCHLD is a valid signal.
    if unsafe { libc::sigaddset(signals.as_mut_ptr(), libc::SIGCHLD) } < 0
        || unsafe { libc::sigaddset(signals.as_mut_ptr(), libc::SIGTERM) } < 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: signals was initialized above.
    let signals = unsafe { signals.assume_init() };
    // SAFETY: the supervisor is single-threaded and passes a valid signal set.
    let mask_result =
        unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &signals, std::ptr::null_mut()) };
    if mask_result != 0 {
        return Err(io::Error::from_raw_os_error(mask_result));
    }
    // SAFETY: signals is valid; CLOEXEC prevents applications inheriting this descriptor.
    let descriptor =
        unsafe { libc::signalfd(-1, &signals, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: signalfd returned a new owned descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(descriptor) })
}

fn drain_child_exit_events(descriptor: i32) -> io::Result<bool> {
    let mut stop = false;
    loop {
        let mut event = MaybeUninit::<libc::signalfd_siginfo>::uninit();
        // SAFETY: event points to writable storage of exactly the supplied size.
        let result = unsafe {
            libc::read(
                descriptor,
                event.as_mut_ptr().cast(),
                std::mem::size_of::<libc::signalfd_siginfo>(),
            )
        };
        if result == std::mem::size_of::<libc::signalfd_siginfo>() as isize {
            // SAFETY: read initialized the complete signalfd event.
            stop |= unsafe { event.assume_init() }.ssi_signo == libc::SIGTERM as u32;
            continue;
        }
        if result == 0 {
            return Ok(stop);
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::WouldBlock {
            return Ok(stop);
        }
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn spawn_application(
    workspace: u32,
    private_runtime: bool,
    application: ApplicationLaunch,
    preferences: LaunchPreferences,
    wayland_socket: i32,
    wayland_display: Option<&OsStr>,
) -> io::Result<Child> {
    if private_runtime {
        prepare_private_application_appearance(preferences.appearance)?;
    }
    if application == ApplicationLaunch::Browser {
        prepare_firefox_profile(
            &firefox_profile(workspace, private_runtime, preferences.sequence),
            preferences.appearance,
        )?;
    }
    let mut command = application_command(
        workspace,
        private_runtime,
        application,
        preferences.sequence,
        preferences.start_browser_instance,
        wayland_display,
    );
    command
        .env("WAYLAND_SOCKET", wayland_socket.to_string())
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env(
            "OUTPOST_APPLICATION_SCALE_PERCENT",
            preferences.scale_percent.to_string(),
        )
        .env("GTK_USE_PORTAL", "1")
        .env(
            "XDG_DATA_DIRS",
            format!(
                "{}:/usr/local/share:/usr/share",
                outpost_tokens::gtk_theme_data_dir().display()
            ),
        );
    if private_runtime {
        command.env("GSETTINGS_BACKEND", "keyfile");
    }
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: this closure runs in the child after fork and only restores the
    // normal SIGCHLD mask before exec so applications can reap their own children.
    unsafe {
        command.pre_exec(unblock_child_exit_signal);
    }
    command.spawn()
}

fn spawn_path(
    private_runtime: bool,
    path: &Path,
    preferences: LaunchPreferences,
    wayland_socket: i32,
    wayland_display: Option<&OsStr>,
) -> io::Result<Child> {
    if private_runtime {
        prepare_private_application_appearance(preferences.appearance)?;
    }
    let mut command = path_command(path);
    if let Some(display) = wayland_display {
        command.env("WAYLAND_DISPLAY", display);
    }
    command
        .env("WAYLAND_SOCKET", wayland_socket.to_string())
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env(
            "OUTPOST_APPLICATION_SCALE_PERCENT",
            preferences.scale_percent.to_string(),
        )
        .env("GTK_USE_PORTAL", "1")
        .env(
            "XDG_DATA_DIRS",
            format!(
                "{}:/usr/local/share:/usr/share",
                outpost_tokens::gtk_theme_data_dir().display()
            ),
        );
    if private_runtime {
        command.env("GSETTINGS_BACKEND", "keyfile");
    }
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: this closure runs in the child after fork and only restores the
    // normal SIGCHLD mask before exec so applications can reap their own children.
    unsafe {
        command.pre_exec(unblock_child_exit_signal);
    }
    command.spawn()
}

fn spawn_path_with(
    workspace: u32,
    private_runtime: bool,
    application: ApplicationLaunch,
    path: &Path,
    preferences: LaunchPreferences,
    wayland_socket: i32,
    wayland_display: Option<&OsStr>,
) -> io::Result<Child> {
    let command = match application {
        ApplicationLaunch::Terminal => {
            let directory = path
                .is_dir()
                .then(|| path.to_path_buf())
                .or_else(|| path.parent().map(Path::to_path_buf))
                .ok_or_else(|| io::Error::other("the terminal location is unavailable"))?;
            let mut command = application_command(
                workspace,
                private_runtime,
                ApplicationLaunch::Terminal,
                preferences.sequence,
                false,
                wayland_display,
            );
            command.current_dir(directory);
            command
        }
        ApplicationLaunch::TextEditor => path_command_for(PathApplication::Editor, path),
        ApplicationLaunch::Browser => {
            let profile = firefox_profile(workspace, private_runtime, preferences.sequence);
            prepare_firefox_profile(&profile, preferences.appearance)?;
            let mut command = Command::new("firefox");
            command.args(["--profile", &profile, "--new-window"]);
            command.arg(path);
            if private_runtime {
                command.arg("--no-remote");
            }
            command.env("MOZ_ENABLE_WAYLAND", "1");
            command.env("MOZ_WEBRENDER", "0");
            command
        }
        _ => return Err(io::Error::other("application does not accept file drops")),
    };
    spawn_path_command(
        command,
        private_runtime,
        preferences.scale_percent,
        preferences.appearance,
        wayland_socket,
        wayland_display,
    )
}

// Flatpak resets XDG_DATA_DIRS. Use GTK's theme prefix without replacing its
// runtime/app search paths or exposing other Workspace themes and runtime files.
fn configure_flatpak_theme(command: &mut Command, data_dir: &std::path::Path, theme: Option<&str>) {
    let Some(theme) = theme.filter(|name| {
        name.strip_prefix("Outpost-Workspace-")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
    }) else {
        return;
    };
    let Some(prefix) = data_dir.parent() else {
        return;
    };
    let directory = data_dir.join("themes").join(theme);
    if !directory.join("gtk-3.0/gtk.css").is_file() {
        return;
    }
    command
        .arg(format!("--filesystem={}:ro", directory.display()))
        .arg(format!("--env=GTK_DATA_PREFIX={}", prefix.display()))
        .arg(format!("--env=GTK_THEME={theme}"));
}

fn spawn_path_command(
    mut command: Command,
    private_runtime: bool,
    scale_percent: u16,
    appearance: ApplicationAppearance,
    wayland_socket: i32,
    wayland_display: Option<&OsStr>,
) -> io::Result<Child> {
    if private_runtime {
        prepare_private_application_appearance(appearance)?;
    }
    if let Some(display) = wayland_display {
        command.env("WAYLAND_DISPLAY", display);
    }
    command
        .env("WAYLAND_SOCKET", wayland_socket.to_string())
        .env("GDK_BACKEND", "wayland")
        .env("GSK_RENDERER", "cairo")
        .env(
            "OUTPOST_APPLICATION_SCALE_PERCENT",
            scale_percent.to_string(),
        )
        .env("GTK_USE_PORTAL", "1")
        .env(
            "XDG_DATA_DIRS",
            format!(
                "{}:/usr/local/share:/usr/share",
                outpost_tokens::gtk_theme_data_dir().display()
            ),
        );
    if private_runtime {
        command.env("GSETTINGS_BACKEND", "keyfile");
    }
    // Flatpak owns the nested sandbox's descriptors. Its Wayland permission
    // exposes the existing Workspace-named socket; do not pass an invalid fd.
    if command.get_program() == "flatpak" {
        command.env_remove("WAYLAND_SOCKET");
    }

    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: this closure runs in the child after fork and restores SIGCHLD.
    unsafe {
        command.pre_exec(unblock_child_exit_signal);
    }
    command.spawn()
}

fn outpost_desktop_application_is_installed(application_id: &str) -> bool {
    application_data_dirs().into_iter().any(|directory| {
        let path = directory.join(application_id);
        let Ok(contents) = fs::read_to_string(path) else {
            return false;
        };
        launchable_outpost_desktop_entry(&contents)
    })
}

fn launchable_outpost_desktop_entry(contents: &str) -> bool {
    let mut in_desktop_entry = false;
    let mut application = false;
    let mut outpost_id = false;
    let mut hidden = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        application |= line == "Type=Application";
        hidden |= matches!(line, "Hidden=true" | "NoDisplay=true");
        outpost_id |= line
            .strip_prefix("X-Outpost-Application-ID=")
            .is_some_and(|id| !id.trim().is_empty());
    }
    application && outpost_id && !hidden
}

fn application_data_dirs() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    if let Some(data_home) = env::var_os("XDG_DATA_HOME") {
        directories.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = env::var_os("HOME") {
        directories.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let data_dirs =
        env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    directories
        .extend(env::split_paths(&data_dirs).map(|directory| directory.join("applications")));
    directories
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathApplication {
    Directory,
    SystemDefault,
    Editor,
    Browser,
    Reveal,
}

fn path_application(path: &Path) -> PathApplication {
    if path.is_dir() {
        return PathApplication::Directory;
    }
    let content_type = gio_content_type(path);
    let Some(content_type) = content_type else {
        return PathApplication::Reveal;
    };
    path_application_for(path, &content_type, gio_has_default(&content_type))
}

fn path_application_for(path: &Path, content_type: &str, has_default: bool) -> PathApplication {
    if editor_named_path(path)
        || content_type == "application/x-zerosize"
        || content_type == "inode/x-empty"
        || fallback_application(content_type) == PathApplication::Editor
    {
        PathApplication::Editor
    } else if has_default {
        PathApplication::SystemDefault
    } else {
        fallback_application(content_type)
    }
}

fn editor_named_path(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(OsStr::to_str) else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "rs"
            | "go"
            | "py"
            | "sh"
            | "toml"
            | "yaml"
            | "yml"
            | "json"
            | "xml"
            | "ini"
            | "conf"
    )
}

fn gio_content_type(path: &Path) -> Option<String> {
    let output = Command::new("gio")
        .args(["info", "--attributes=standard::content-type"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.trim().strip_prefix("standard::content-type:"))
        .map(str::trim)
        .filter(|content_type| !content_type.is_empty())
        .map(str::to_owned)
}

fn gio_has_default(content_type: &str) -> bool {
    let output = Command::new("gio")
        .args(["mime", content_type])
        .env("LC_ALL", "C")
        .output();
    let Ok(output) = output else {
        return false;
    };
    output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.starts_with("Default application for"))
}

fn gio_compatible_application_ids(content_type: &str) -> Vec<String> {
    let output = Command::new("gio")
        .args(["mime", content_type])
        .env("LC_ALL", "C")
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_gio_compatible_application_ids(&String::from_utf8_lossy(&output.stdout))
}

fn parse_gio_compatible_application_ids(output: &str) -> Vec<String> {
    let mut applications = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let candidate = trimmed
            .starts_with("Default application for")
            .then(|| trimmed.rsplit_once(": ").map(|(_, id)| id))
            .flatten();
        if let Some(id) = candidate {
            if id.ends_with(".desktop") && !applications.iter().any(|known| known == id) {
                applications.push(id.to_owned());
            }
            continue;
        }
        if trimmed.ends_with(".desktop") && !applications.iter().any(|known| known == trimmed) {
            applications.push(trimmed.to_owned());
        }
    }
    applications
}

fn fallback_application(content_type: &str) -> PathApplication {
    if content_type.starts_with("text/")
        || [
            "application/json",
            "application/toml",
            "application/x-shellscript",
            "application/xml",
            "application/yaml",
        ]
        .contains(&content_type)
    {
        PathApplication::Editor
    } else if content_type.starts_with("image/") || content_type == "application/pdf" {
        PathApplication::Browser
    } else {
        PathApplication::Reveal
    }
}

fn path_command(path: &Path) -> Command {
    path_command_for(path_application(path), path)
}

fn path_command_for(application: PathApplication, path: &Path) -> Command {
    match application {
        PathApplication::Directory => {
            let mut command = Command::new("nautilus");
            command.arg("--new-window").arg(path);
            command
        }
        PathApplication::SystemDefault => {
            let mut command = Command::new("gio");
            command.arg("open").arg(path);
            command
        }
        PathApplication::Editor => {
            let mut command = Command::new("outpost-editor");
            command.arg(path);
            command
        }
        PathApplication::Browser => {
            let mut command = Command::new("firefox");
            command.arg("--new-window").arg(path);
            command.env("MOZ_ENABLE_WAYLAND", "1");
            command.env("MOZ_WEBRENDER", "0");
            command
        }
        PathApplication::Reveal => {
            let mut command = Command::new("nautilus");
            command.arg("--select").arg(path);
            command
        }
    }
}

fn firefox_profile(workspace: u32, private_runtime: bool, launch_sequence: u64) -> String {
    if private_runtime {
        outpost_tokens::runtime_path(&format!(
            "outpost-firefox-workspace-{workspace}-{launch_sequence}"
        ))
        .to_string_lossy()
        .into_owned()
    } else {
        outpost_tokens::runtime_path(&format!("outpost-firefox-workspace-{workspace}"))
            .to_string_lossy()
            .into_owned()
    }
}

fn prepare_firefox_profile(profile: &str, appearance: ApplicationAppearance) -> io::Result<()> {
    std::fs::create_dir_all(profile)?;
    std::fs::write(format!("{profile}/user.js"), firefox_user_js(appearance))?;
    let chrome = format!("{profile}/chrome");
    std::fs::create_dir_all(&chrome)?;
    std::fs::write(
        format!("{chrome}/userChrome.css"),
        outpost_tokens::firefox_chrome_stylesheet(match appearance {
            ApplicationAppearance::Dark => outpost_tokens::Appearance::Dark,
            ApplicationAppearance::Light => outpost_tokens::Appearance::Light,
        }),
    )
}

fn firefox_user_js(appearance: ApplicationAppearance) -> String {
    let dark = u8::from(appearance == ApplicationAppearance::Dark);
    format!(
        "{}\
         user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);\n\
         user_pref(\"widget.gtk.titlebar-button-layout\", \":minimize,maximize,close\");\n\
         user_pref(\"ui.systemUsesDarkTheme\", {dark});\n\
         user_pref(\"mousewheel.default.delta_multiplier_x\", 25);\n\
         user_pref(\"mousewheel.default.delta_multiplier_y\", 25);\n",
        outpost_tokens::FIREFOX_DISPLAY_PREFERENCES
    )
}

fn prepare_private_application_appearance(appearance: ApplicationAppearance) -> io::Result<()> {
    let config_home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "application config home missing")
        })?;
    let token_appearance = match appearance {
        ApplicationAppearance::Dark => outpost_tokens::Appearance::Dark,
        ApplicationAppearance::Light => outpost_tokens::Appearance::Light,
    };
    // The compositor owns one generated theme per Workspace.
    let workspace_theme = env::var("GTK_THEME").ok().filter(|name| {
        name.strip_prefix("Outpost-Workspace-")
            .is_some_and(|id| id.parse::<u32>().is_ok())
    });
    // GTK_THEME names that theme. A private runtime directory does not have it,
    // so GTK gets Outpost's default theme under the same name in the private home.
    if let Some(name) = &workspace_theme
        && !outpost_tokens::gtk_theme_data_dir()
            .join("themes")
            .join(name)
            .join("gtk-4.0/gtk.css")
            .is_file()
    {
        let data_home = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "application data home missing")
            })?;
        outpost_tokens::write_gtk_theme(
            &data_home.join("themes").join(name),
            token_appearance,
            &outpost_tokens::gtk_theme_stylesheet_for(token_appearance),
        )?;
    }
    for version in ["gtk-4.0", "gtk-3.0"] {
        let directory = config_home.join(version);
        std::fs::create_dir_all(&directory)?;
        std::fs::write(
            directory.join("gtk.css"),
            outpost_tokens::gtk_user_stylesheet(),
        )?;
    }
    let (color_scheme, gtk_theme, application_style) = match appearance {
        ApplicationAppearance::Dark => ("prefer-dark", "Outpost", "dark"),
        ApplicationAppearance::Light => ("default", "Outpost-Light", "light"),
    };
    let settings_directory = config_home.join("glib-2.0/settings");
    std::fs::create_dir_all(&settings_directory)?;
    std::fs::write(
        settings_directory.join("keyfile"),
        private_application_settings(
            color_scheme,
            workspace_theme.as_deref().unwrap_or(gtk_theme),
            application_style,
        ),
    )?;
    Ok(())
}

fn private_application_settings(
    color_scheme: &str,
    gtk_theme: &str,
    application_style: &str,
) -> String {
    format!(
        "[org/gnome/desktop/interface]\ncolor-scheme='{color_scheme}'\ngtk-enable-primary-paste=true\ngtk-theme='{gtk_theme}'\n\
         \n[org/gnome/Ptyxis]\ninterface-style='{application_style}'\n\
         \n[org/gnome/TextEditor]\nstyle-variant='{application_style}'\n"
    )
}

fn application_command(
    workspace: u32,
    private_runtime: bool,
    application: ApplicationLaunch,
    launch_sequence: u64,
    start_browser_instance: bool,
    wayland_display: Option<&OsStr>,
) -> Command {
    let mut command = match application {
        ApplicationLaunch::Terminal => {
            let mut command = Command::new("ptyxis");
            command.arg("--standalone");
            if private_runtime {
                let path = env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
                command.env("OUTPOST_PTYXIS_ORIGINAL_PATH", &path);
                command.env(
                    "PATH",
                    format!(
                        "/usr/libexec/outpost/ptyxis-compat:{}",
                        path.to_string_lossy()
                    ),
                );
            }
            command
        }
        ApplicationLaunch::Browser => {
            let profile = firefox_profile(workspace, private_runtime, launch_sequence);
            let mut command = Command::new("firefox");
            command.args([
                "--profile",
                &profile,
                "--new-window",
                "https://outpost-desktop.org",
            ]);
            if private_runtime {
                command.arg("--no-remote");
            } else if start_browser_instance {
                command.arg("--new-instance");
            }
            command.env("MOZ_ENABLE_WAYLAND", "1");
            command.env("MOZ_WEBRENDER", "0");
            command
        }
        ApplicationLaunch::Files => {
            let mut command = Command::new("nautilus");
            command.arg("--new-window");
            command
        }
        ApplicationLaunch::TextEditor => {
            let mut command = Command::new("outpost-editor");
            if let Some(home) = env::var_os("HOME") {
                command.current_dir(home);
            }
            command
        }
        ApplicationLaunch::Minesweeper => Command::new("outpost-minesweeper"),
        ApplicationLaunch::Pinball => Command::new("outpost-pinball"),
        ApplicationLaunch::Software => Command::new("gnome-software"),
    };
    if let Some(display) = wayland_display {
        command.env("WAYLAND_DISPLAY", display);
    }
    command
}

fn unblock_child_exit_signal() -> io::Result<()> {
    let mut signals = MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: signals points to writable sigset_t storage for both libc calls.
    if unsafe { libc::sigemptyset(signals.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: sigemptyset initialized signals and SIGCHLD is a valid signal.
    if unsafe { libc::sigaddset(signals.as_mut_ptr(), libc::SIGCHLD) } < 0
        || unsafe { libc::sigaddset(signals.as_mut_ptr(), libc::SIGTERM) } < 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: signals was initialized above and the call changes only this thread's mask.
    let result =
        unsafe { libc::pthread_sigmask(libc::SIG_UNBLOCK, signals.as_ptr(), std::ptr::null_mut()) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result))
    }
}

fn reap_finished(children: &mut Vec<Child>) -> io::Result<Vec<u32>> {
    let mut reaped = Vec::new();
    loop {
        let mut status = 0;
        // SAFETY: status points to writable storage and -1 requests any child adopted by
        // this PID-namespace init, including orphaned application descendants.
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid > 0 {
            let pid = u32::try_from(pid).map_err(|_| io::Error::other("invalid child PID"))?;
            if let Some(index) = children.iter().position(|child| child.id() == pid) {
                remove_reaped_child(children, index);
            }
            reaped.push(pid);
            continue;
        }
        if pid == 0 {
            return Ok(reaped);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::ECHILD) => return Ok(reaped),
            _ => return Err(error),
        }
    }
}

fn set_child_subreaper(enabled: bool) -> io::Result<()> {
    // SAFETY: prctl receives the documented integer-only child-subreaper contract.
    if unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, i32::from(enabled), 0, 0, 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn descendant_processes() -> io::Result<Vec<u32>> {
    let supervisor = std::process::id();
    let mut pending = vec![supervisor];
    let mut descendants = BTreeSet::new();
    while let Some(parent) = pending.pop() {
        let path = format!("/proc/{parent}/task/{parent}/children");
        let children = match std::fs::read_to_string(path) {
            Ok(children) => children,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for child in children.split_whitespace() {
            let child = child
                .parse::<u32>()
                .map_err(|_| io::Error::other("invalid descendant process identifier"))?;
            if descendants.insert(child) {
                pending.push(child);
            }
        }
    }
    Ok(descendants.into_iter().collect())
}

#[allow(clippy::zombie_processes)]
fn remove_reaped_child(children: &mut Vec<Child>, index: usize) {
    // waitpid(-1) already collected this exact process. Dropping only releases the
    // now-stale Child handle; calling Child::wait would incorrectly report ECHILD.
    drop(children.swap_remove(index));
}

fn shutdown_children(children: &mut Vec<Child>) -> io::Result<()> {
    for child in children.iter() {
        signal_process_group(child.id(), libc::SIGTERM)?;
    }
    signal_descendants(libc::SIGTERM)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let _ = reap_finished(children)?;
        let descendants = descendant_processes()?;
        if children.is_empty() && descendants.is_empty() {
            return Ok(());
        }
        signal_pids(&descendants, libc::SIGTERM)?;
        thread::sleep(Duration::from_millis(20));
    }
    for child in children.iter() {
        signal_process_group(child.id(), libc::SIGKILL)?;
    }
    signal_descendants(libc::SIGKILL)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let _ = reap_finished(children)?;
        if children.is_empty() && descendant_processes()?.is_empty() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err(io::Error::other(
        "Workspace application descendants survived forced shutdown",
    ))
}

fn signal_descendants(signal: i32) -> io::Result<()> {
    signal_pids(&descendant_processes()?, signal)
}

fn signal_pids(pids: &[u32], signal: i32) -> io::Result<()> {
    for pid in pids {
        let pid =
            i32::try_from(*pid).map_err(|_| io::Error::other("process identifier overflow"))?;
        // SAFETY: pid was read from this supervisor's /proc descendant tree and
        // signal is fixed by the shutdown caller.
        if unsafe { libc::kill(pid, signal) } < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
    }
    Ok(())
}

fn signal_process_group(pid: u32, signal: i32) -> io::Result<()> {
    let pid = i32::try_from(pid).map_err(|_| io::Error::other("process identifier overflow"))?;
    // SAFETY: negative pid targets the child-created process group; signal is fixed by caller.
    if unsafe { libc::kill(-pid, signal) } < 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_refuses_only_its_own_request() {
        let home = env::temp_dir().join(format!("outpost-refused-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let file_scope = FileScope::new(home.clone(), &[]).unwrap();
        let path = home.join("gone.txt").into_os_string().into_vec();
        let request =
            outpost_workspace::OpenPathRequest::new(path, 100, ApplicationAppearance::Dark)
                .unwrap();
        let (mut children, mut launch_sequence) = (Vec::new(), 0);
        let served = serve(
            ReceivedRequest {
                request: SupervisorRequest::OpenPath(request),
                wayland_socket: None,
                response_socket: None,
            },
            &WorkspacePolicy::new(outpost_platform::WorkspaceId::new(1).unwrap())
                .seal()
                .unwrap(),
            &file_scope,
            None,
            &mut children,
            &mut launch_sequence,
            &mut None,
        );
        assert!(served.is_err());
        assert!(children.is_empty());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn flatpak_theme_exposes_only_selected_generated_theme() {
        let root =
            std::env::temp_dir().join(format!("outpost-flatpak-theme-{}", std::process::id()));
        let data = root.join("share");
        let theme = data.join("themes/Outpost-Workspace-2");
        fs::create_dir_all(theme.join("gtk-3.0")).unwrap();
        fs::write(theme.join("gtk-3.0/gtk.css"), "window { color: red; }").unwrap();
        let mut command = Command::new("flatpak");
        configure_flatpak_theme(&mut command, &data, Some("Outpost-Workspace-2"));
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                format!("--filesystem={}:ro", theme.display()),
                format!("--env=GTK_DATA_PREFIX={}", root.display()),
                "--env=GTK_THEME=Outpost-Workspace-2".to_string(),
            ]
        );
        for name in [
            None,
            Some("Adwaita"),
            Some("Outpost-Workspace-"),
            Some("Outpost-Workspace-../2"),
            Some("Outpost-Workspace-3"),
        ] {
            let mut command = Command::new("flatpak");
            configure_flatpak_theme(&mut command, &data, name);
            assert_eq!(command.get_args().count(), 0);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn desktop_launch_requires_visible_outpost_application_configuration() {
        assert!(launchable_outpost_desktop_entry(
            "[Desktop Entry]\nType=Application\nName=Stacks\nX-Outpost-Application-ID=stacks\n"
        ));
        assert!(!launchable_outpost_desktop_entry(
            "[Desktop Entry]\nType=Application\nName=Other\n"
        ));
        assert!(!launchable_outpost_desktop_entry(
            "[Desktop Entry]\nType=Application\nHidden=true\nX-Outpost-Application-ID=hidden\n"
        ));
    }

    #[test]
    fn gio_compatible_applications_include_default_registered_and_recommended_ids() {
        let output = "Default application for ‘text/plain’: org.gnome.TextEditor.desktop\n\
Registered applications:\n\
  org.gnome.TextEditor.desktop\n\
  org.gnome.gedit.desktop\n\
Recommended applications:\n\
  org.gnome.gedit.desktop\n";
        assert_eq!(
            parse_gio_compatible_application_ids(output),
            [
                "org.gnome.TextEditor.desktop".to_owned(),
                "org.gnome.gedit.desktop".to_owned(),
            ]
        );
    }

    #[test]
    fn private_appearance_settings_cover_gtk_and_supported_applications() {
        let settings = private_application_settings("prefer-dark", "Outpost", "dark");
        assert!(settings.contains("[org/gnome/desktop/interface]"));
        assert!(settings.contains("gtk-theme='Outpost'"));
        assert!(settings.contains("gtk-enable-primary-paste=true"));
        assert!(settings.contains("[org/gnome/Ptyxis]"));
        assert!(settings.contains("interface-style='dark'"));
        assert!(settings.contains("[org/gnome/TextEditor]"));
        assert!(settings.contains("style-variant='dark'"));
    }

    #[test]
    fn private_firefox_profile_inherits_display_scale_and_normal_density() {
        for appearance in [ApplicationAppearance::Dark, ApplicationAppearance::Light] {
            let preferences = firefox_user_js(appearance);
            assert!(preferences.contains("layout.css.devPixelsPerPx\", \"-1.0\""));
            assert!(preferences.contains("browser.uidensity\", 0"));
            assert!(!preferences.contains("browser.compactmode.show"));
        }
    }

    #[test]
    fn private_firefox_profiles_are_unique_and_follow_appearance() {
        assert_eq!(firefox_profile(2, false, 7), firefox_profile(2, false, 8));
        assert_ne!(firefox_profile(2, true, 7), firefox_profile(2, true, 8));
        assert!(
            firefox_user_js(ApplicationAppearance::Dark).contains("ui.systemUsesDarkTheme\", 1")
        );
        assert!(
            firefox_user_js(ApplicationAppearance::Light).contains("ui.systemUsesDarkTheme\", 0")
        );
        assert!(
            firefox_user_js(ApplicationAppearance::Dark)
                .contains("toolkit.legacyUserProfileCustomizations.stylesheets\", true")
        );
        assert!(
            firefox_user_js(ApplicationAppearance::Dark)
                .contains("widget.gtk.titlebar-button-layout\", \":minimize,maximize,close\"")
        );
        assert!(
            firefox_user_js(ApplicationAppearance::Dark)
                .contains("mousewheel.default.delta_multiplier_x\", 25")
        );
        assert!(
            firefox_user_js(ApplicationAppearance::Dark)
                .contains("mousewheel.default.delta_multiplier_y\", 25")
        );
    }

    #[test]
    fn private_terminal_uses_the_workspace_scope_adapter() {
        let command = application_command(2, true, ApplicationLaunch::Terminal, 1, false, None);
        assert_eq!(command.get_program(), "ptyxis");
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["--standalone"]);
        let path = command
            .get_envs()
            .find_map(|(key, value)| (key == "PATH").then_some(value).flatten())
            .expect("private terminal should receive a compatibility path");
        assert!(
            path.to_string_lossy()
                .starts_with("/usr/libexec/outpost/ptyxis-compat:")
        );
        assert!(
            command
                .get_envs()
                .any(|(key, _)| key == "OUTPOST_PTYXIS_ORIGINAL_PATH")
        );
    }

    #[test]
    fn host_terminal_keeps_the_normal_command_search_path() {
        let command = application_command(1, false, ApplicationLaunch::Terminal, 1, false, None);
        assert!(!command.get_envs().any(|(key, _)| key == "PATH"));
    }

    #[test]
    fn every_application_receives_the_named_display_for_descendant_launches() {
        for application in [
            ApplicationLaunch::Terminal,
            ApplicationLaunch::Files,
            ApplicationLaunch::TextEditor,
        ] {
            let command = application_command(
                1,
                false,
                application,
                1,
                false,
                Some(OsStr::new("wayland-7")),
            );
            let display = command
                .get_envs()
                .find(|(name, _)| *name == "WAYLAND_DISPLAY")
                .and_then(|(_, value)| value);
            assert_eq!(display, Some(OsStr::new("wayland-7")));
        }
    }

    #[test]
    fn text_editor_uses_outpost_editor() {
        let command = application_command(1, false, ApplicationLaunch::TextEditor, 1, false, None);
        assert_eq!(command.get_program(), "outpost-editor");
        assert_eq!(command.get_args().count(), 0);
        if let Some(home) = env::var_os("HOME") {
            assert_eq!(command.get_current_dir(), Some(std::path::Path::new(&home)));
        }
    }

    #[test]
    fn mime_fallbacks_are_explicit_and_bounded() {
        assert_eq!(fallback_application("text/plain"), PathApplication::Editor);
        assert_eq!(
            fallback_application("application/json"),
            PathApplication::Editor
        );
        assert_eq!(fallback_application("image/png"), PathApplication::Browser);
        assert_eq!(
            fallback_application("application/pdf"),
            PathApplication::Browser
        );
        assert_eq!(
            fallback_application("application/octet-stream"),
            PathApplication::Reveal
        );
    }

    #[test]
    fn empty_text_content_and_text_named_files_use_editor_before_system_defaults() {
        assert_eq!(
            path_application_for(
                Path::new("/home/outpost/foobar.txt"),
                "application/x-zerosize",
                true,
            ),
            PathApplication::Editor
        );
        assert_eq!(
            path_application_for(
                Path::new("/home/outpost/notes.md"),
                "application/octet-stream",
                true,
            ),
            PathApplication::Editor
        );
        assert_eq!(
            path_application_for(Path::new("/home/outpost/foobar"), "text/plain", true),
            PathApplication::Editor
        );
        assert_eq!(
            path_application_for(
                Path::new("/home/outpost/archive.bin"),
                "application/octet-stream",
                true,
            ),
            PathApplication::SystemDefault
        );
    }

    #[test]
    fn exact_path_commands_use_standard_openers_and_outpost_fallbacks() {
        let default = path_command_for(PathApplication::SystemDefault, Path::new("/tmp/note.md"));
        assert_eq!(default.get_program(), "gio");
        assert_eq!(
            default.get_args().collect::<Vec<_>>(),
            [OsStr::new("open"), OsStr::new("/tmp/note.md")]
        );
        let editor = path_command_for(PathApplication::Editor, Path::new("/tmp/note.md"));
        assert_eq!(editor.get_program(), "outpost-editor");
        assert_eq!(
            editor.get_args().collect::<Vec<_>>(),
            [OsStr::new("/tmp/note.md")]
        );
    }

    #[test]
    fn explicit_file_targets_use_editor_and_workspace_browser_profiles() {
        let editor = path_command_for(PathApplication::Editor, Path::new("/tmp/note.md"));
        assert_eq!(editor.get_program(), "outpost-editor");
        let profile = firefox_profile(3, false, 8);
        let runtime = outpost_tokens::runtime_dir();
        assert_eq!(
            Path::new(&profile),
            runtime.join("outpost-firefox-workspace-3")
        );
        let private_profile = firefox_profile(3, true, 8);
        assert_eq!(
            Path::new(&private_profile),
            runtime.join("outpost-firefox-workspace-3-8")
        );
    }

    #[test]
    fn browser_launcher_opens_outpost_without_changing_explicit_destinations() {
        for private in [false, true] {
            for first_instance in [false, true] {
                let command = application_command(
                    1,
                    private,
                    ApplicationLaunch::Browser,
                    1,
                    first_instance,
                    None,
                );
                assert!(
                    command
                        .get_args()
                        .any(|arg| arg == "https://outpost-desktop.org")
                );
                assert!(!command.get_args().any(|arg| arg == "about:blank"));
            }
        }
        let command = path_command_for(PathApplication::Browser, Path::new("/tmp/example.html"));
        assert!(command.get_args().any(|arg| arg == "/tmp/example.html"));
        assert!(
            !command
                .get_args()
                .any(|arg| arg == "https://outpost-desktop.org")
        );
    }

    #[test]
    fn host_browser_receives_named_display_for_firefox_remote_helper() {
        let command = application_command(
            1,
            false,
            ApplicationLaunch::Browser,
            1,
            false,
            Some(OsStr::new("wayland-7")),
        );
        let display = command
            .get_envs()
            .find(|(name, _)| *name == "WAYLAND_DISPLAY")
            .and_then(|(_, value)| value);
        assert_eq!(display, Some(OsStr::new("wayland-7")));
        assert!(
            !command
                .get_args()
                .any(|argument| argument == "--new-instance")
        );
    }

    #[test]
    fn first_host_browser_launch_establishes_a_workspace_instance() {
        let command = application_command(
            2,
            false,
            ApplicationLaunch::Browser,
            1,
            true,
            Some(OsStr::new("wayland-7")),
        );
        assert!(
            command
                .get_args()
                .any(|argument| argument == "--new-instance")
        );
        assert!(!command.get_args().any(|argument| argument == "--no-remote"));
    }

    #[test]
    fn disposable_browser_uses_a_private_instance_on_the_named_session() {
        let command = application_command(
            1,
            true,
            ApplicationLaunch::Browser,
            1,
            false,
            Some(OsStr::new("wayland-7")),
        );
        let display = command
            .get_envs()
            .find(|(name, _)| *name == "WAYLAND_DISPLAY")
            .and_then(|(_, value)| value);
        assert_eq!(display, Some(OsStr::new("wayland-7")));
        assert!(command.get_args().any(|argument| argument == "--no-remote"));
    }

    #[test]
    fn child_exit_reaps_and_shutdown_kills_daemonized_descendants() {
        let child_events = child_exit_events().expect("SIGCHLD signalfd should open");
        let mut control = [-1; 2];
        // SAFETY: control points to two writable integers for a new pipe.
        assert_eq!(
            unsafe { libc::pipe2(control.as_mut_ptr(), libc::O_CLOEXEC) },
            0
        );
        // SAFETY: SIGCHLD is blocked on this test thread, so raise queues it for signalfd.
        assert_eq!(unsafe { libc::raise(libc::SIGCHLD) }, 0);
        assert_eq!(
            wait_for_event(control[0], None, child_events.as_raw_fd(), None)
                .expect("SIGCHLD should wake poll"),
            SupervisorEvent::ChildExited
        );
        assert!(!drain_child_exit_events(child_events.as_raw_fd()).unwrap());
        // A desktop reset must wake the same event loop and run descendant cleanup.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        assert!(drain_child_exit_events(child_events.as_raw_fd()).unwrap());

        // SAFETY: enabling child-subreaper status makes this supervisor test receive
        // the deliberately orphaned grandchild exactly as PID 1 does in a Workspace.
        set_child_subreaper(true).expect("test should become a child subreaper");
        let child = Command::new("/bin/sh")
            .args(["-c", "sleep 0.05 </dev/null >/dev/null 2>&1 &"])
            .spawn()
            .expect("orphan fixture should start");
        let child_pid = child.id();
        drop(child);
        let mut children = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut reaped = Vec::new();
        while (reaped.len() < 2 || !reaped.contains(&child_pid)) && Instant::now() < deadline {
            drain_child_exit_events(child_events.as_raw_fd()).expect("signal event should drain");
            reaped.extend(reap_finished(&mut children).expect("finished child should be reaped"));
            if reaped.len() < 2 {
                thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(
            reaped.contains(&child_pid),
            "application root remained unreaped"
        );
        assert!(
            reaped.len() >= 2,
            "orphaned application descendant remained unreaped"
        );

        let daemon_pid_file = format!("/tmp/outpost-supervisor-daemon-{}", std::process::id());
        let _ = std::fs::remove_file(&daemon_pid_file);
        let daemon_command = format!(
            "setsid sh -c 'echo $$ > {daemon_pid_file}; exec sleep 30' </dev/null >/dev/null 2>&1 &"
        );
        let daemon_root = Command::new("/bin/sh")
            .args(["-c", &daemon_command])
            .process_group(0)
            .spawn()
            .expect("daemon fixture should start");
        let mut children = vec![daemon_root];
        let deadline = Instant::now() + Duration::from_secs(2);
        while !std::path::Path::new(&daemon_pid_file).is_file() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        let daemon_pid = std::fs::read_to_string(&daemon_pid_file)
            .expect("daemon should publish its PID")
            .trim()
            .parse::<i32>()
            .expect("daemon PID should be numeric");
        shutdown_children(&mut children).expect("shutdown should collect the complete tree");
        // SAFETY: signal zero performs existence checking without sending a signal.
        assert_eq!(unsafe { libc::kill(daemon_pid, 0) }, -1);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
        std::fs::remove_file(&daemon_pid_file).expect("daemon fixture should be removable");

        set_child_subreaper(false).expect("test should restore ordinary child adoption");
        // SAFETY: both descriptors were created by pipe2 and remain owned by the test.
        unsafe {
            libc::close(control[0]);
            libc::close(control[1]);
        }
    }
}
