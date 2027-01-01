#![forbid(unsafe_code)]

use std::{
    cell::Cell,
    collections::HashMap,
    env,
    ffi::OsStr,
    fs,
    io::{Read, Write},
    net::Shutdown,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use glib::variant::ToVariant;
use gtk::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, ColumnView, ColumnViewColumn,
    Entry, GestureClick, Image, Label, Orientation, Picture, PositionType, Scale as GtkScale,
    ScrolledWindow, Separator, SignalListItemFactory, SingleSelection, SortListModel, Switch,
    ToggleButton, gdk, gio, glib, pango, prelude::*,
};
use outpost_tokens::{Appearance, RAIL_WIDTH};
use system_status::{BatteryState, parse_audio_state, read_battery_state};

mod applications;
mod audio_devices;
mod background_preview;
mod default_applications;
mod file_client;
mod idle_settings;
mod monitors;
mod overview;
mod panel_state;
mod power_profiles;
mod printers;
mod rail_settings;
mod rail_strip;
mod running_icons;
mod session_lock;
mod shortcuts;
mod system_settings;
mod system_status;
mod ui;
mod wifi;
mod window_menu;
mod wired;
mod workflows;
mod workspace_creation;

const CONTROL_SOCKET_FILE: &str = "outpost-shell-v1.sock";
const WINDOW_STATE_PREFIX: &str = "outpost-windows-v2-";
const APPLICATION_SCALE_STEPS: [u16; 3] = [85, 100, 115];
const APPLICATION_SCALE_LABELS: [&str; 3] = ["Small", "Comfortable", "Large"];
const APPEARANCE_CHOICES: [(&str, &str); 2] = [("Light", "light"), ("Dark", "dark")];
const LAYOUT_CHOICES: [(&str, &str); 2] = [("Tiled", "tiled"), ("Floating", "floating")];
const FOCUS_CHOICES: [(&str, &str); 2] = [("Click", "click"), ("Pointer", "pointer")];
const PLACEMENT_CHOICES: [(&str, &str); 2] = [("Stacked", "stacked"), ("Efficient", "efficient")];
const OUTPOST_AUTHOR_MAINTAINER: &str = "Gregory Kurtzer";
const FILE_OPEN_DEBOUNCE: Duration = Duration::from_millis(250);
const MAX_BACKGROUND_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_BACKGROUND_PIXELS: i64 = 40_000_000;
const MAX_BACKGROUND_WIDTH: i32 = 3840;
const MAX_BACKGROUND_HEIGHT: i32 = 2160;
const SETTINGS_NAVIGATION: [(&str, &str, &str); 3] = [
    ("outpost-display-symbolic", "Appearance", "appearance"),
    ("outpost-workspace-symbolic", "Workspace", "workspace"),
    ("outpost-privacy-symbolic", "Privacy", "privacy"),
];
type SettingsSelector = Rc<dyn Fn(&str)>;
type BackgroundSelection = Rc<std::cell::RefCell<String>>;

#[derive(Default)]
struct BackgroundCatalogRegistry {
    items: std::cell::RefCell<HashMap<String, Vec<GtkBox>>>,
    catalogs: std::cell::RefCell<Vec<(gtk::FlowBox, BackgroundSelection, BackgroundSelection)>>,
    summaries: std::cell::RefCell<Vec<BackgroundSummary>>,
}

type BackgroundItemRegistry = Rc<BackgroundCatalogRegistry>;

#[derive(Clone)]
struct BackgroundCatalogContext {
    grid: gtk::FlowBox,
    target: &'static str,
    selected: BackgroundSelection,
    other_selected: BackgroundSelection,
    registry: BackgroundItemRegistry,
}

#[derive(Clone)]
struct BackgroundSummary {
    picture: Picture,
    label: Label,
    selected: BackgroundSelection,
    target: &'static str,
}

#[derive(Clone)]
struct SettingsNavigator {
    stack: gtk::Stack,
    adjustment: gtk::Adjustment,
    state: Rc<std::cell::RefCell<panel_state::PanelState>>,
}

impl SettingsNavigator {
    fn show(&self, page: &str) {
        if let Some(previous) = self.stack.visible_child_name() {
            self.state
                .borrow_mut()
                .set(&format!("scroll-{previous}"), self.adjustment.value());
        }
        self.stack.set_visible_child_name(page);
        self.state.borrow_mut().set("page", page);
        self.restore_scroll(page);
    }

    fn restore_scroll(&self, page: &str) {
        let value = self.state.borrow().number(&format!("scroll-{page}"));
        let adjustment = self.adjustment.clone();
        let page = page.to_owned();
        let frames = Cell::new(0);
        // A newly mapped page has no scroll range until GTK completes layout.
        // Restore on the next frame, rather than clamping the saved value to zero.
        self.stack.add_tick_callback(move |stack, _| {
            if stack.visible_child_name().as_deref() != Some(page.as_str()) {
                return glib::ControlFlow::Break;
            }
            frames.set(frames.get() + 1);
            if frames.get() < 2 {
                return glib::ControlFlow::Continue;
            }
            adjustment.set_value(value);
            glib::ControlFlow::Break
        });
    }
}

#[derive(Clone)]
struct FileListItem {
    entry: file_client::Entry,
    name_cell: Button,
    name: String,
    kind: String,
    size: String,
    modified: String,
    accessed: String,
}

fn begin_file_open(opening: &Cell<bool>) -> bool {
    !opening.replace(true)
}

fn finish_file_open(opening: &Cell<bool>) {
    opening.set(false);
}
const NOTIFICATION_INTERFACE: &str = r#"
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities">
      <arg name="capabilities" type="as" direction="out"/>
    </method>
    <method name="Notify">
      <arg name="app_name" type="s" direction="in"/>
      <arg name="replaces_id" type="u" direction="in"/>
      <arg name="app_icon" type="s" direction="in"/>
      <arg name="summary" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="actions" type="as" direction="in"/>
      <arg name="hints" type="a{sv}" direction="in"/>
      <arg name="expire_timeout" type="i" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="CloseNotification">
      <arg name="id" type="u" direction="in"/>
    </method>
    <method name="GetServerInformation">
      <arg name="name" type="s" direction="out"/>
      <arg name="vendor" type="s" direction="out"/>
      <arg name="version" type="s" direction="out"/>
      <arg name="spec_version" type="s" direction="out"/>
    </method>
  </interface>
</node>
"#;

#[derive(Clone, Debug, Eq, PartialEq)]
struct RunningWindow {
    id: u64,
    icon: String,
    title: String,
    minimized: bool,
    focused: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileClipboardOperation {
    Copy,
    Move,
}

#[derive(Debug)]
enum FileBrowserRequest {
    Locations(Option<PathBuf>),
    List(PathBuf),
    Copy(PathBuf, PathBuf),
    Move(PathBuf, PathBuf),
    AddBookmark(PathBuf),
    RemoveBookmark(PathBuf),
    Trash(PathBuf),
}

#[derive(Clone, Copy)]
enum PreferenceCommand {
    Appearance(&'static str),
    ApplicationScale(u16),
    ReducedMotion(bool),
    HighContrast(bool),
    ScrollSpeed(&'static str),
    NaturalScroll(bool),
    NotificationLocation(&'static str),
    NotificationDuration(&'static str),
    ClockFormat(&'static str),
    Layout(usize, &'static str),
    Focus(usize, &'static str),
    Placement(usize, &'static str),
}

impl PreferenceCommand {
    fn encode(self) -> String {
        match self {
            Self::Appearance(mode) => format!("v1 appearance {mode}\n"),
            Self::ApplicationScale(percent) => format!("v1 application-scale {percent}\n"),
            Self::ReducedMotion(enabled) => format!(
                "v1 reduced-motion {}\n",
                if enabled { "enabled" } else { "disabled" }
            ),
            Self::HighContrast(enabled) => format!(
                "v1 high-contrast {}\n",
                if enabled { "enabled" } else { "disabled" }
            ),
            Self::ScrollSpeed(speed) => format!("v1 scroll-speed {speed}\n"),
            Self::NaturalScroll(true) => "v1 natural-scroll enabled\n".to_owned(),
            Self::NaturalScroll(false) => "v1 natural-scroll disabled\n".to_owned(),
            Self::NotificationLocation(location) => {
                format!("v1 notification-location {location}\n")
            }
            Self::NotificationDuration(duration) => {
                format!("v1 notification-duration {duration}\n")
            }
            Self::ClockFormat(format) => format!("v1 clock-format {format}\n"),
            Self::Layout(workspace, mode) => format!("v1 layout {workspace} {mode}\n"),
            Self::Focus(workspace, policy) => format!("v1 focus {workspace} {policy}\n"),
            Self::Placement(workspace, placement) => {
                format!("v1 placement {workspace} {placement}\n")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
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
}

fn main() -> glib::ExitCode {
    let argument = env::args().nth(1);
    if argument.as_deref() == Some("--background-import=overview") {
        return run_overview_background_importer();
    }
    if matches!(
        argument.as_deref(),
        Some("--system-settings" | "--overview")
    ) {
        let app = Application::builder()
            .application_id("org.resf.outpost.SystemSettings")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.connect_activate(|app| build_ui(app, 0));
        return app.run_with_args(&["outpost-shell"]);
    }
    let workspace = workspace_argument(argument.as_deref());
    let app_id = format!("org.resf.outpost.Shell.Workspace{workspace}");
    // These surfaces belong to the spawning compositor, never another
    // session's D-Bus application with the same Workspace number.
    let application = Application::builder()
        .application_id(app_id)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    application.connect_activate(move |application| build_ui(application, workspace));
    let _notification_owner = (workspace == 1).then(own_notification_service);
    application.run_with_args(&["outpost-shell"])
}

fn run_overview_background_importer() -> glib::ExitCode {
    let application = Application::builder()
        .application_id("org.resf.outpost.BackgroundImporter")
        .build();
    application.connect_activate(|application| {
        let dialog = gtk::FileChooserDialog::new(
            Some("Choose Overview Background"),
            None::<&gtk::Window>,
            gtk::FileChooserAction::Open,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Choose", gtk::ResponseType::Accept),
            ],
        );
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("PNG, JPEG, or WebP images"));
        filter.add_mime_type("image/png");
        filter.add_mime_type("image/jpeg");
        filter.add_mime_type("image/webp");
        dialog.add_filter(&filter);
        application.add_window(&dialog);
        let application_for_response = application.clone();
        dialog.run_async(move |dialog, response| {
            if response != gtk::ResponseType::Accept {
                dialog.close();
                application_for_response.quit();
                return;
            }
            let result = dialog
                .file()
                .and_then(|file| file.path())
                .ok_or_else(|| "No image was selected.".to_owned())
                .and_then(|path| imported_background_selection(&path))
                .and_then(|selection| {
                    issue_command(&format!("v1 overview-background {selection}\n"))
                        .then_some(())
                        .ok_or_else(|| "Outpost could not apply that background.".to_owned())
                });
            match result {
                Ok(()) => {
                    dialog.close();
                    application_for_response.quit();
                }
                Err(message) => {
                    let error = gtk::MessageDialog::builder()
                        .transient_for(dialog)
                        .modal(true)
                        .message_type(gtk::MessageType::Error)
                        .buttons(gtk::ButtonsType::Close)
                        .text("Background could not be imported")
                        .secondary_text(message)
                        .build();
                    let dialog = dialog.clone();
                    let application = application_for_response.clone();
                    error.connect_response(move |error, _| {
                        error.close();
                        dialog.close();
                        application.quit();
                    });
                    error.present();
                }
            }
        });
        dialog.present();
    });
    application.run_with_args(&["outpost-background-importer"])
}

fn workspace_argument(value: Option<&str>) -> usize {
    value
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(1)
}

fn own_notification_service() -> gio::OwnerId {
    gio::bus_own_name(
        gio::BusType::Session,
        "org.freedesktop.Notifications",
        gio::BusNameOwnerFlags::NONE,
        |connection, _| register_notification_service(&connection),
        |_, _| {},
        |_, name| eprintln!("Outpost could not own D-Bus name {name}"),
    )
}

fn register_notification_service(connection: &gio::DBusConnection) {
    let interface = gio::DBusNodeInfo::for_xml(NOTIFICATION_INTERFACE)
        .expect("valid notification interface")
        .lookup_interface("org.freedesktop.Notifications")
        .expect("notification interface exists");
    let next_id = Rc::new(Cell::new(1_u32));
    connection
        .register_object("/org/freedesktop/Notifications", &interface)
        .method_call(
            move |_, _, _, _, method, parameters, invocation| match method {
                "GetCapabilities" => {
                    invocation.return_value(Some(&(vec!["body"],).to_variant()));
                }
                "GetServerInformation" => {
                    invocation.return_value(Some(
                        &("Outpost", "RESF", env!("CARGO_PKG_VERSION"), "1.2").to_variant(),
                    ));
                }
                "Notify" => {
                    let replaces_id = parameters.child_get::<u32>(1);
                    let id = if replaces_id == 0 {
                        let id = next_id.get();
                        next_id.set(id.saturating_add(1).max(1));
                        id
                    } else {
                        replaces_id
                    };
                    let summary = parameters.child_get::<String>(3);
                    let body = parameters.child_get::<String>(4);
                    let command = application_notification_command(id, &summary, &body);
                    if issue_command(&command) {
                        invocation.return_value(Some(&(id,).to_variant()));
                    } else {
                        invocation.return_dbus_error(
                            "org.freedesktop.Notifications.Error.Unavailable",
                            "Outpost notification delivery is unavailable.",
                        );
                    }
                }
                "CloseNotification" => {
                    let id = parameters.child_get::<u32>(0);
                    if issue_command(&format!("v1 close-application-notification {id}\n")) {
                        invocation.return_value(None);
                    } else {
                        invocation.return_dbus_error(
                            "org.freedesktop.Notifications.Error.Unavailable",
                            "Outpost notification delivery is unavailable.",
                        );
                    }
                }
                _ => invocation.return_dbus_error(
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "Outpost does not implement that notification method.",
                ),
            },
        )
        .build()
        .expect("register Outpost notification service");
}

fn bounded_utf8(value: &str, maximum_bytes: usize) -> &str {
    if value.len() <= maximum_bytes {
        return value;
    }
    let mut end = maximum_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn hex_text(value: &str, maximum_bytes: usize) -> String {
    bounded_utf8(value, maximum_bytes)
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn application_notification_command(id: u32, summary: &str, body: &str) -> String {
    format!(
        "v1 application-notification {id} {} {}\n",
        hex_text(summary, 120),
        hex_text(body, 240)
    )
}

fn file_operation_error_notification(
    workspace: usize,
    request: &FileBrowserRequest,
    message: &str,
) -> Option<String> {
    let (operation, source, destination) = match request {
        FileBrowserRequest::Copy(source, destination) => ("copy", source, destination),
        FileBrowserRequest::Move(source, destination) => ("move", source, destination),
        _ => return None,
    };
    let name = source
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| "item".into());
    let title = format!("Couldn’t {operation} “{name}”");
    let detail = format!("Destination: {} · {message}", destination.display());
    let id = 4_294_000_000_u32.saturating_add(u32::try_from(workspace).unwrap_or(u32::MAX));
    Some(application_notification_command(id, &title, &detail))
}

fn build_ui(application: &Application, workspace: usize) {
    gtk::gio::resources_register_include!("outpost-shell.gresource")
        .expect("Outpost shell resources");
    let display = gdk::Display::default().expect("GTK display");
    gtk::IconTheme::for_display(&display).add_resource_path("/org/resf/outpost/icons");
    let settings = gtk::Settings::default().expect("GTK settings");
    let provider = gtk::CssProvider::new();
    let initial_appearance = appearance_from_label(
        &env::var("OUTPOST_APPEARANCE").unwrap_or_else(|_| "dark".to_owned()),
    );
    let initial_high_contrast = env::var("OUTPOST_HIGH_CONTRAST").unwrap_or_default() == "enabled";
    let initial_reduced_motion =
        env::var("OUTPOST_REDUCED_MOTION").unwrap_or_default() == "enabled";
    let initial_theme = env::var("OUTPOST_THEME")
        .ok()
        .and_then(|value| outpost_tokens::Theme::parse(&value))
        .unwrap_or_default();
    let initial_accent = env::var("OUTPOST_ACCENT")
        .ok()
        .and_then(|value| outpost_tokens::Accent::parse(&value))
        .unwrap_or_default();
    let workspace_tint = Rc::new(Cell::new(
        env::var("OUTPOST_WORKSPACE_TINT")
            .ok()
            .and_then(|value| outpost_tokens::WorkspaceTint::parse(&value)),
    ));
    apply_shell_appearance(
        &settings,
        &provider,
        initial_appearance,
        initial_high_contrast,
        initial_theme,
        initial_accent,
        workspace_tint.get(),
    );
    settings.set_gtk_enable_animations(!initial_reduced_motion);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 1,
    );
    watch_shell_appearance(workspace, &settings, &provider, Rc::clone(&workspace_tint));
    watch_workspace_tint(workspace, &settings, &provider, workspace_tint);
    if workspace == 0 {
        if env::args().nth(1).as_deref() == Some("--overview") {
            session_lock::start(|| {
                issue_command("v1 session-action lock");
            });
            overview::present(application);
        } else {
            system_settings::present(application);
        }
        return;
    }

    let window = ApplicationWindow::builder()
        .application(application)
        .title(format!("Outpost Shell Workspace {workspace}"))
        .default_width(RAIL_WIDTH)
        .default_height(800)
        .decorated(false)
        .resizable(true)
        .build();
    let rail = GtkBox::new(Orientation::Vertical, 8);
    rail.add_css_class("outpost-rail");
    rail.set_width_request(RAIL_WIDTH);

    let overview = ui::icon_button("outpost-overview", "Show Overview");
    overview.connect_clicked(|_| {
        issue_command("v1 overview\n");
    });
    rail.append(&overview);
    let (settings_content, select_setting) = settings_panel(workspace);
    let settings_button = ui::panel_button(
        workspace,
        "outpost-settings-symbolic",
        "Settings",
        &settings_content,
    );
    let (files_content, files_location, files_suggestions, refresh_files) = files_panel(workspace);
    let files_button =
        ui::panel_button(workspace, "outpost-files-symbolic", "Files", &files_content);
    let files_popover = files_button.popover();
    files_popover.connect_map(move |_| refresh_files());
    let location_keys = gtk::EventControllerKey::new();
    location_keys.connect_key_pressed({
        let files_popover = files_popover.clone();
        let files_suggestions = files_suggestions.clone();
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if files_suggestions.is_visible() {
                    files_suggestions.popdown();
                    return glib::Propagation::Stop;
                }
                files_popover.popdown();
                return glib::Propagation::Stop;
            }
            if key == gdk::Key::Tab || key == gdk::Key::ISO_Left_Tab {
                files_suggestions.popdown();
            }
            glib::Propagation::Proceed
        }
    });
    files_location.add_controller(location_keys);
    let search_button = ui::panel_button(
        workspace,
        "outpost-search-symbolic",
        "Search",
        &search_panel(workspace, &files_button, &settings_button, select_setting),
    );
    let date_button = ui::date_panel_button(workspace, "Date and time", &date_panel());
    let (applications_content, refresh_applications) =
        applications_panel(workspace, &files_button, &settings_button, &date_button);
    let applications_button = ui::panel_button(
        workspace,
        "outpost-applications-symbolic",
        "Applications",
        &applications_content,
    );
    applications_button
        .popover()
        .connect_map(move |_| refresh_applications());
    install_applications_drag_hover(&applications_button);
    rail.append(applications_button.widget());
    rail.append(files_button.widget());
    rail.append(search_button.widget());
    rail.append(settings_button.widget());
    let rail_separator = Separator::new(Orientation::Horizontal);
    rail.append(&rail_separator);
    let running_windows = rail_strip::RailStrip::new();
    running_windows.add_css_class("outpost-running-windows");
    rail.append(&running_windows);
    watch_running_windows(workspace, &running_windows);

    let spacer = GtkBox::new(Orientation::Vertical, 0);
    spacer.set_vexpand(true);
    rail.append(&spacer);
    let status_cluster = GtkBox::new(Orientation::Vertical, ui::STATUS_CONTRACT.spacing);
    status_cluster.add_css_class("outpost-status-cluster");
    status_cluster.set_size_request(ui::STATUS_TRAY_WIDTH, -1);
    status_cluster.set_halign(Align::Center);
    let status_tray = GtkBox::new(Orientation::Vertical, ui::STATUS_CONTRACT.spacing);
    status_tray.add_css_class("outpost-status-tray");
    status_tray.set_size_request(ui::STATUS_TRAY_WIDTH, -1);
    status_tray.set_halign(Align::Center);
    let (clipboard_content, clipboard_history) = clipboard_panel(workspace);
    let clipboard_button = ui::status_panel_button(
        workspace,
        "outpost-clipboard-symbolic",
        "Clipboard history",
        &clipboard_content,
    );
    clipboard_button
        .popover()
        .connect_map(move |_| refresh_clipboard_history(workspace, &clipboard_history));
    status_tray.append(clipboard_button.widget());
    let (audio_content, refresh_audio) = audio_panel();
    let audio_button =
        ui::status_panel_button(workspace, "outpost-audio-symbolic", "Audio", &audio_content);
    audio_button.popover().connect_map(move |_| refresh_audio());
    watch_audio_icon(audio_button.widget());
    status_tray.append(audio_button.widget());
    let (wifi_content, refresh_wifi) = wifi_panel();
    let wifi_button =
        ui::status_panel_button(workspace, "outpost-wifi-symbolic", "Wi-Fi", &wifi_content);
    wifi_button.popover().connect_map(move |_| refresh_wifi());
    status_tray.append(wifi_button.widget());
    let (battery_content, show_battery) = battery_panel();
    let battery_button = ui::status_panel_button(
        workspace,
        "outpost-battery-symbolic",
        "Battery",
        &battery_content,
    );
    let refresh_battery = watch_battery(battery_button.widget(), show_battery);
    battery_button
        .popover()
        .connect_map(move |_| refresh_battery());
    status_tray.append(battery_button.widget());
    status_cluster.append(&status_tray);
    let clock_separator = Separator::new(Orientation::Horizontal);
    clock_separator.add_css_class("outpost-clock-divider");
    status_cluster.append(&clock_separator);
    status_cluster.append(date_button.widget());
    rail.append(&status_cluster);

    rail_settings::watch(
        workspace,
        &window,
        rail_settings::Layout {
            rail: rail.clone(),
            running: running_windows.clone(),
            spacer: spacer.clone(),
            status: status_cluster.clone(),
            tray: status_tray.clone(),
            separator: rail_separator,
            clock_separator,
            panels: vec![
                applications_button.clone(),
                files_button.clone(),
                search_button.clone(),
                settings_button.clone(),
                clipboard_button.clone(),
                audio_button.clone(),
                wifi_button.clone(),
                battery_button.clone(),
                date_button.clone(),
            ],
        },
    );
    ui::coordinate_panel_buttons(&[
        applications_button,
        files_button,
        search_button.clone(),
        settings_button,
        clipboard_button,
        audio_button,
        wifi_button,
        battery_button,
        date_button,
    ]);

    window.set_child(Some(&rail));
    window.present();
    build_empty_state(application, workspace);
}

fn window_state_path(workspace: usize) -> PathBuf {
    outpost_tokens::runtime_path(&format!("{WINDOW_STATE_PREFIX}{workspace}"))
}

fn preferences_path() -> PathBuf {
    outpost_platform::config::user_path()
}
fn read_preferences() -> std::io::Result<String> {
    #[cfg(test)]
    if let Ok(text) = fs::read_to_string(preferences_path())
        && !text.contains("schema_version")
    {
        return Ok(text);
    }
    outpost_platform::config::display_legacy(&preferences_path())
}
fn managed_command(command: &str) -> bool {
    let workspace = env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1));
    let words = command.split_whitespace().collect::<Vec<_>>();
    let keys = outpost_platform::config::command_keys(&words, workspace);
    if keys.is_empty() {
        return false;
    }
    outpost_platform::config::system()
        .map(|s| keys.iter().any(|key| s.values.contains_key(key)))
        .unwrap_or(true)
}
fn managed_row(title: &str, detail: &str, value: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Vertical, 4);
    row.add_css_class("outpost-setting-row");
    for text in [title, detail, value, "Managed by your administrator"] {
        let label = Label::new(Some(text));
        label.set_halign(Align::Start);
        label.set_wrap(true);
        row.append(&label);
    }
    row
}

fn imported_background_selection(path: &Path) -> Result<String, String> {
    imported_background_selection_into(
        path,
        &outpost_tokens::background_library_dir(),
        &outpost_tokens::background_cache_dir(),
    )
}

fn imported_background_selection_into(
    path: &Path,
    library: &Path,
    cache: &Path,
) -> Result<String, String> {
    let before =
        fs::symlink_metadata(path).map_err(|error| format!("Could not read image: {error}"))?;
    if !before.is_file()
        || before.file_type().is_symlink()
        || before.len() > MAX_BACKGROUND_SOURCE_BYTES
    {
        return Err("Choose a PNG, JPEG, or WebP image smaller than 32 MB.".to_owned());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| format!("Could not read image: {error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("Could not inspect image: {error}"))?;
    if before.dev() != opened.dev()
        || before.ino() != opened.ino()
        || !opened.is_file()
        || opened.len() > MAX_BACKGROUND_SOURCE_BYTES
    {
        return Err("The image changed while it was being imported.".to_owned());
    }
    let mut bytes = Vec::with_capacity(opened.len().min(MAX_BACKGROUND_SOURCE_BYTES) as usize);
    file.take(MAX_BACKGROUND_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read image: {error}"))?;
    if bytes.len() as u64 > MAX_BACKGROUND_SOURCE_BYTES {
        return Err("Choose a PNG, JPEG, or WebP image smaller than 32 MB.".to_owned());
    }
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
        hash.wrapping_mul(0x100000001b3) ^ u64::from(*byte)
    });
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader
        .write(&bytes)
        .and_then(|()| loader.close())
        .map_err(|_| "Choose a valid PNG, JPEG, or WebP image.".to_owned())?;
    let pixbuf = loader
        .pixbuf()
        .ok_or_else(|| "Choose a valid PNG, JPEG, or WebP image.".to_owned())?;
    if pixbuf.width() <= 0
        || pixbuf.height() <= 0
        || i64::from(pixbuf.width()) * i64::from(pixbuf.height()) > MAX_BACKGROUND_PIXELS
    {
        return Err("The image dimensions are too large for a desktop background.".to_owned());
    }
    let scale = (f64::from(MAX_BACKGROUND_WIDTH) / f64::from(pixbuf.width()))
        .min(f64::from(MAX_BACKGROUND_HEIGHT) / f64::from(pixbuf.height()))
        .min(1.0);
    let width = (f64::from(pixbuf.width()) * scale).round().max(1.0) as i32;
    let height = (f64::from(pixbuf.height()) * scale).round().max(1.0) as i32;
    let normalized = if width == pixbuf.width() && height == pixbuf.height() {
        pixbuf
    } else {
        pixbuf
            .scale_simple(width, height, gdk_pixbuf::InterpType::Bilinear)
            .ok_or_else(|| "The image could not be resized safely.".to_owned())?
    };
    let name = format!("background-{hash:016x}.png");
    fs::create_dir_all(library)
        .map_err(|error| format!("Could not create background library: {error}"))?;
    fs::create_dir_all(cache)
        .map_err(|error| format!("Could not create background cache: {error}"))?;
    let destination = library.join(&name);
    if !destination.exists() {
        let pending = library.join(format!(".{name}.{}.pending", std::process::id()));
        normalized
            .savev(&pending, "png", &[])
            .map_err(|error| format!("Could not save imported background: {error}"))?;
        if let Err(error) = fs::rename(&pending, &destination) {
            let _ = fs::remove_file(&pending);
            return Err(format!("Could not publish imported background: {error}"));
        }
    }
    let cached = cache.join(&name);
    if !cached.exists() {
        fs::copy(&destination, &cached)
            .map_err(|error| format!("Could not prepare background cache: {error}"))?;
    }
    Ok(format!("imported:{name}"))
}

fn clock_format_from_preferences(contents: &str) -> Option<ClockFormat> {
    contents.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "clock-format")
            .then(|| ClockFormat::parse(value.trim()))
            .flatten()
    })
}

fn parse_running_windows(contents: &str) -> Vec<RunningWindow> {
    let mut lines = contents.lines();
    if lines.next() != Some("v2") {
        return Vec::new();
    }
    let mut entries: Vec<_> = lines
        .filter_map(|line| {
            let mut fields = line.splitn(4, '\t');
            let id = fields.next()?.parse().ok()?;
            let icon = fields.next()?.to_owned();
            let state = fields.next()?;
            Some(RunningWindow {
                id,
                icon,
                focused: state == "focused",
                minimized: match state {
                    "visible" | "focused" => false,
                    "minimized" => true,
                    _ => return None,
                },
                title: fields.next()?.to_owned(),
            })
        })
        .collect();
    // The compositor publishes stacking order, which changes on activation.
    // Window IDs increase on creation: preserve opening order in the rail so
    // focusing/minimizing a window never moves its button under the pointer.
    entries.sort_by_key(|entry| entry.id);
    entries
}

fn update_running_windows(
    workspace: usize,
    container: &rail_strip::RailStrip,
    path: &Path,
    icons: &mut running_icons::Cache,
) {
    let mut entries = fs::read_to_string(path)
        .map(|contents| parse_running_windows(&contents))
        .unwrap_or_default();
    icons.resolve(&mut entries);
    // Focus updates must not destroy a button during its pointer gesture.
    let mut existing = Vec::new();
    let mut child = container.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        existing.push(widget.downcast::<Button>().unwrap());
    }
    for button in &existing {
        if !entries
            .iter()
            .any(|entry| button.widget_name() == entry.id.to_string())
        {
            container.remove(button);
        }
    }
    let style = rail_settings::running_style(workspace);
    let mut previous: Option<Button> = None;
    for entry in entries {
        let button = if let Some(button) = existing
            .iter()
            .find(|button| button.widget_name() == entry.id.to_string())
        {
            button.clone()
        } else {
            let button = ui::icon_button(&entry.icon, &entry.title);
            button.set_widget_name(&entry.id.to_string());
            let id = entry.id;
            button.connect_clicked(move |_| {
                issue_command(&format!("v1 activate-window {workspace} {id}\n"));
            });
            let hover = gtk::EventControllerMotion::new();
            hover.connect_enter(move |_, _, _| {
                issue_command(&format!("v1 preview-window {workspace} {id}\n"));
            });
            hover.connect_leave(move |_| {
                issue_command(&format!("v1 preview-window {workspace} none\n"));
            });
            button.add_controller(hover);
            button.connect_unmap(move |_| {
                issue_command(&format!("v1 preview-window {workspace} none\n"));
            });

            window_menu::attach(&button, workspace, id);
            container.append(&button);
            button
        };
        if button.prev_sibling().as_ref() != previous.as_ref().map(|b| b.upcast_ref()) {
            container.reorder_child_after(&button, previous.as_ref());
        }
        previous = Some(button.clone());
        button.set_tooltip_text(Some(&entry.title));
        rail_settings::update_running_button(&button, &entry.icon, &entry.title, style);
        for (class, enabled) in [
            ("minimized", entry.minimized),
            ("window-focused", entry.focused),
        ] {
            if enabled {
                button.add_css_class(class);
            } else {
                button.remove_css_class(class);
            }
        }
    }
}

fn watch_running_windows(workspace: usize, container: &rail_strip::RailStrip) {
    let path = window_state_path(workspace);
    let mut icons = running_icons::Cache::default();
    update_running_windows(workspace, container, &path, &mut icons);
    let file = gtk::gio::File::for_path(&path);
    let Ok(monitor) = file.monitor_file(
        gtk::gio::FileMonitorFlags::NONE,
        None::<&gtk::gio::Cancellable>,
    ) else {
        return;
    };
    let container = container.clone();
    let path_for_change = path.clone();
    let icons = std::cell::RefCell::new(icons);
    let keep_alive = monitor.clone();
    monitor.connect_changed(move |_, _, _, _| {
        let _ = &keep_alive;
        update_running_windows(
            workspace,
            &container,
            &path_for_change,
            &mut icons.borrow_mut(),
        );
    });
}

fn appearance_from_label(value: &str) -> Appearance {
    if value == "light" || value == "default" {
        Appearance::Light
    } else {
        Appearance::Dark
    }
}

fn apply_shell_appearance(
    settings: &gtk::Settings,
    provider: &gtk::CssProvider,
    appearance: Appearance,
    high_contrast: bool,
    theme: outpost_tokens::Theme,
    accent: outpost_tokens::Accent,
    tint: Option<outpost_tokens::WorkspaceTint>,
) {
    // The shell owns one geometry base. Appearance changes only its palette;
    // changing the GTK base theme here changes natural widget sizes mid-frame.
    settings.set_gtk_theme_name(Some(outpost_tokens::GTK_THEME_NAME));
    settings.set_gtk_application_prefer_dark_theme(true);
    provider.load_from_data(&outpost_tokens::shell_stylesheet_for_workspace(
        appearance,
        high_contrast,
        theme,
        accent,
        tint,
    ));
}

fn scoped_preference(contents: &str, workspace: usize, field: &str) -> Option<String> {
    let key = format!("workspace.{workspace}.{field}");
    let value = |key: &str| {
        contents
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(name, _)| name.trim() == key)
            .map(|(_, value)| value.trim().to_owned())
            .next_back()
    };
    if workspace > 0 {
        value(&key).or_else(|| value(field))
    } else {
        value(field)
    }
}

fn shell_customization(
    workspace: usize,
) -> (Appearance, outpost_tokens::Theme, outpost_tokens::Accent) {
    let contents = read_preferences().unwrap_or_default();
    let value = |field: &str, variable: &str| {
        scoped_preference(&contents, workspace, field)
            .or_else(|| env::var(variable).ok())
            .unwrap_or_default()
    };
    (
        appearance_from_label(&value("appearance", "OUTPOST_APPEARANCE")),
        outpost_tokens::Theme::parse(&value("theme", "OUTPOST_THEME")).unwrap_or_default(),
        outpost_tokens::Accent::parse(&value("accent", "OUTPOST_ACCENT")).unwrap_or_default(),
    )
}

fn watch_shell_appearance(
    workspace: usize,
    settings: &gtk::Settings,
    provider: &gtk::CssProvider,
    tint: Rc<Cell<Option<outpost_tokens::WorkspaceTint>>>,
) {
    let settings = settings.clone();
    let provider = provider.clone();
    let update: Rc<dyn Fn()> = Rc::new(move || {
        let (appearance, theme, accent) = shell_customization(workspace);
        let accessibility = gtk::gio::Settings::new("org.gnome.desktop.a11y.interface");
        apply_shell_appearance(
            &settings,
            &provider,
            appearance,
            accessibility.boolean("high-contrast"),
            theme,
            accent,
            tint.get(),
        );
        let desktop = gtk::gio::Settings::new("org.gnome.desktop.interface");
        settings.set_gtk_enable_animations(desktop.boolean("enable-animations"));
    });
    for path in [
        preferences_path(),
        PathBuf::from(outpost_platform::config::SYSTEM),
    ] {
        let file = gtk::gio::File::for_path(path);
        if let Ok(monitor) = file.monitor_file(
            gtk::gio::FileMonitorFlags::NONE,
            None::<&gtk::gio::Cancellable>,
        ) {
            let keep = monitor.clone();
            let update = Rc::clone(&update);
            monitor.connect_changed(move |_, _, _, _| {
                let _ = &keep;
                update();
            });
        }
    }
    for schema in [
        "org.gnome.desktop.a11y.interface",
        "org.gnome.desktop.interface",
    ] {
        let source = gtk::gio::Settings::new(schema);
        let keep = source.clone();
        let update = Rc::clone(&update);
        source.connect_changed(None, move |_, _| {
            let _ = &keep;
            update();
        });
    }
}

fn watch_workspace_tint(
    workspace: usize,
    settings: &gtk::Settings,
    provider: &gtk::CssProvider,
    tint: Rc<Cell<Option<outpost_tokens::WorkspaceTint>>>,
) {
    let path = outpost_tokens::runtime_path(&format!("outpost-workspace-{workspace}.tint"));
    let file = gtk::gio::File::for_path(path);
    let Ok(monitor) = file.monitor_file(
        gtk::gio::FileMonitorFlags::NONE,
        None::<&gtk::gio::Cancellable>,
    ) else {
        return;
    };
    let keep_alive = monitor.clone();
    let settings = settings.clone();
    let provider = provider.clone();
    monitor.connect_changed(move |_, file, _, _| {
        let _ = &keep_alive;
        let Some(path) = file.path() else {
            return;
        };
        let Ok(value) = fs::read_to_string(path) else {
            return;
        };
        let Some(value) = outpost_tokens::WorkspaceTint::parse(value.trim()) else {
            return;
        };
        tint.set(Some(value));
        let accessibility = gtk::gio::Settings::new("org.gnome.desktop.a11y.interface");
        let (appearance, theme, accent) = shell_customization(workspace);
        apply_shell_appearance(
            &settings,
            &provider,
            appearance,
            accessibility.boolean("high-contrast"),
            theme,
            accent,
            tint.get(),
        );
    });
}

fn applications_panel(
    workspace: usize,
    files_button: &ui::PanelButton,
    settings_button: &ui::PanelButton,
    date_button: &ui::PanelButton,
) -> (GtkBox, Rc<dyn Fn()>) {
    let panel = ui::large_panel("Applications", "");
    panel.add_css_class("outpost-wide-panel");
    panel.add_css_class("outpost-applications-panel");
    let search = ui::search_field("Search installed apps");
    let manager = applications::Manager::new(workspace, &search);
    manager.attach_to(&panel);
    let launcher = manager.launcher();
    let categories = GtkBox::new(Orientation::Horizontal, 8);
    launcher.append(&categories);
    let category = Rc::new(std::cell::RefCell::new("Favorites".to_owned()));
    let buttons = Rc::new(std::cell::RefCell::new(Vec::<Button>::new()));
    for name in ["Favorites", "All", "Work", "Create", "Games", "System"] {
        let b = Button::with_label(name);
        b.add_css_class("outpost-app-filter");
        if name == "Favorites" {
            b.add_css_class("active");
        }
        categories.append(&b);
        buttons.borrow_mut().push(b.clone());
        let selected = category.clone();
        let all = buttons.clone();
        let m = manager.clone();
        b.connect_clicked(move |b| {
            *selected.borrow_mut() = name.into();
            for button in all.borrow().iter() {
                button.remove_css_class("active");
            }
            b.add_css_class("active");
            m.refresh_launcher();
        });
    }
    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_min_children_per_line(2);
    grid.set_max_children_per_line(6);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    grid.set_halign(Align::Fill);
    grid.set_valign(Align::Start);
    grid.set_hexpand(true);
    let scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&grid)
        .build();
    launcher.append(&scroll);
    let status = workflow_status();
    launcher.append(&status);
    let find = Button::with_label("Find more applications in Discover →");
    let m = manager.clone();
    find.connect_clicked(move |_| m.discover());
    launcher.append(&find);
    let refresh: Rc<dyn Fn()> = {
        let search = search.clone();
        let category = category.clone();
        let manager = manager.clone();
        let files_button = files_button.clone();
        let settings_button = settings_button.clone();
        let date_button = date_button.clone();
        Rc::new(move || {
            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }
            let favorites = favorite_application_ids().unwrap_or_default();
            let query = search.text();
            let selected = category.borrow().clone();
            let catalog = workflows::application_catalog();
            running_icons::register_paths();
            let mut count = 0;
            for spec in catalog {
                let matches = workflows::launcher_matches(&spec, &favorites, &selected, &query);
                if !matches {
                    continue;
                }
                count += 1;
                let card = Button::new();
                card.add_css_class("outpost-app-launcher");
                let content = GtkBox::new(Orientation::Vertical, 8);
                content.set_halign(Align::Center);
                content.set_valign(Align::Center);
                let image = Image::from_icon_name(&spec.icon);
                image.set_pixel_size(48);
                content.append(&image);
                let name = Label::new(Some(&spec.title));
                name.set_ellipsize(pango::EllipsizeMode::End);
                name.set_max_width_chars(16);
                name.set_width_chars(12);
                name.add_css_class("outpost-card-title");
                content.append(&name);
                card.set_tooltip_text(Some(&spec.title));
                card.set_child(Some(&content));
                if spec.id == "software" {
                    let m = manager.clone();
                    card.connect_clicked(move |_| m.discover());
                } else {
                    connect_catalog_application_action(
                        &card,
                        &status,
                        workspace,
                        &spec,
                        &files_button,
                        &settings_button,
                        &date_button,
                    );
                }
                add_catalog_application_file_drop(&card, &status, workspace, &spec);
                let overlay = gtk::Overlay::new();
                overlay.set_child(Some(&card));
                overlay.add_css_class("outpost-app-tile");
                let options = GtkBox::new(Orientation::Horizontal, 4);
                options.add_css_class("outpost-app-actions");
                options.set_halign(Align::End);
                options.set_valign(Align::Start);
                let starred = favorites.contains(&spec.id);
                let star = Button::from_icon_name(if starred {
                    "starred-symbolic"
                } else {
                    "non-starred-symbolic"
                });
                star.set_tooltip_text(Some(if starred {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                }));
                let id = spec.id.clone();
                let m = manager.clone();
                let status = status.clone();
                star.connect_clicked(move |_| {
                    let command = format!(
                        "v1 favorite-application {id} {}\n",
                        if starred { "disabled" } else { "enabled" }
                    );
                    match send_command(&command) {
                        Ok(()) => m.refresh_launcher(),
                        Err(e) => show_workflow_error(&status, &e),
                    }
                });
                options.append(&star);
                let remove = Button::from_icon_name("user-trash-symbolic");
                remove.set_tooltip_text(Some("Remove application"));
                match &spec.launch {
                    workflows::ApplicationLaunch::Flatpak { scope, reference } => {
                        let m = manager.clone();
                        let scope = scope.clone();
                        let reference = reference.clone();
                        let title = spec.title.clone();
                        remove.connect_clicked(move |_| m.uninstall(&scope, &reference, &title));
                    }
                    _ => {
                        remove.set_sensitive(false);
                        remove.set_tooltip_text(Some("Managed by the operating system"));
                    }
                }
                options.append(&remove);
                overlay.add_overlay(&options);
                grid.insert(&overlay, -1);
            }
            status.set_visible(count == 0);
            if count == 0 {
                status.set_text(if query.is_empty() && selected == "Favorites" {
                    "No favorites yet. Open All and hover or focus an app and select its star."
                } else {
                    "No installed applications match. Search Discover to find more."
                });
            }
        })
    };
    let reset: Rc<dyn Fn()> = {
        let category = category.clone();
        let buttons = buttons.clone();
        Rc::new(move || {
            *category.borrow_mut() = "Favorites".into();
            for (i, b) in buttons.borrow().iter().enumerate() {
                if i == 0 {
                    b.add_css_class("active")
                } else {
                    b.remove_css_class("active")
                }
            }
        })
    };
    manager.set_refresh(refresh.clone(), reset);
    let update = refresh.clone();
    let m = manager.clone();
    search.connect_search_changed(move |_| {
        if m.is_launcher() {
            update();
        }
    });
    let m = manager.clone();
    panel.connect_map(move |_| m.reset());
    (panel, refresh)
}

fn favorite_application_ids() -> Result<Vec<String>, String> {
    Ok(request_command("v1 favorite-applications\n")?
        .first()
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .unwrap_or_default())
}

fn connect_catalog_application_action(
    button: &Button,
    status: &Label,
    workspace: usize,
    spec: &workflows::CatalogApplication,
    files_button: &ui::PanelButton,
    settings_button: &ui::PanelButton,
    date_button: &ui::PanelButton,
) {
    match spec.id.as_str() {
        "files" => {
            let files_button = files_button.clone();
            button.connect_clicked(move |button| {
                ui::dismiss_containing_panel(button);
                files_button.popup();
            });
        }
        "settings" => {
            let settings_button = settings_button.clone();
            button.connect_clicked(move |button| {
                ui::dismiss_containing_panel(button);
                settings_button.popup();
            });
        }
        "calendar" => {
            let date_button = date_button.clone();
            button.connect_clicked(move |button| {
                ui::dismiss_containing_panel(button);
                date_button.popup();
            });
        }
        _ => connect_catalog_launch(button, status, workspace, &spec.launch),
    }
}

fn add_catalog_application_file_drop(
    button: &Button,
    status: &Label,
    workspace: usize,
    spec: &workflows::CatalogApplication,
) {
    let accepts_file_drop = match spec.launch {
        workflows::ApplicationLaunch::BuiltIn(id) => {
            workflows::application(id).is_some_and(workflows::accepts_file_drop)
        }
        workflows::ApplicationLaunch::Desktop(_) | workflows::ApplicationLaunch::Flatpak { .. } => {
            false
        }
    };
    let application_id = spec.id.clone();
    let application_title = spec.title.clone();
    let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    drop.connect_enter({
        let button = button.clone();
        move |_, _, _| {
            button.add_css_class(if accepts_file_drop {
                "file-drop-target"
            } else {
                "file-drop-unavailable"
            });
            gdk::DragAction::COPY
        }
    });
    drop.connect_leave({
        let button = button.clone();
        move |_| {
            button.remove_css_class("file-drop-target");
            button.remove_css_class("file-drop-unavailable");
        }
    });
    drop.connect_drop({
        let button = button.clone();
        let status = status.clone();
        move |_, value, _, _| {
            let Ok(token) = value.get::<String>() else {
                return false;
            };
            let Some(path) = file_client::path_from_drag_token(&token) else {
                return false;
            };
            if !accepts_file_drop {
                show_workflow_error(
                    &status,
                    &format!("{application_title} does not accept files yet."),
                );
                return true;
            }
            match file_client::open_with(workspace, &application_id, path.as_os_str()) {
                Ok(()) => ui::dismiss_containing_panel_now(&button),
                Err(message) => show_workflow_error(&status, &message),
            }
            true
        }
    });
    button.add_controller(drop);
}

#[derive(Clone, Copy)]
enum FileColumnValue {
    Name,
    Kind,
    Size,
    Modified,
    Accessed,
}

fn file_columns() -> Vec<ColumnViewColumn> {
    [
        ("Name", FileColumnValue::Name, 250, true),
        ("Type", FileColumnValue::Kind, 120, false),
        ("Size", FileColumnValue::Size, 86, false),
        ("Modified", FileColumnValue::Modified, 136, false),
        ("Last Accessed", FileColumnValue::Accessed, 136, false),
    ]
    .into_iter()
    .map(|(title, value, width, expand)| {
        let factory = SignalListItemFactory::new();
        factory.connect_setup(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            if !matches!(value, FileColumnValue::Name) {
                let label = Label::new(None);
                label.set_halign(if matches!(value, FileColumnValue::Size) {
                    Align::End
                } else {
                    Align::Start
                });
                label.set_ellipsize(pango::EllipsizeMode::End);
                label.add_css_class("outpost-file-detail");
                item.set_child(Some(&label));
            }
        });
        factory.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(object) = item.item().and_downcast::<glib::BoxedAnyObject>() else {
                return;
            };
            let listed = object.borrow::<FileListItem>();
            if matches!(value, FileColumnValue::Name) {
                item.set_child(Some(&listed.name_cell));
            } else if let Some(label) = item.child().and_downcast::<Label>() {
                let text = match value {
                    FileColumnValue::Name => &listed.name,
                    FileColumnValue::Kind => &listed.kind,
                    FileColumnValue::Size => &listed.size,
                    FileColumnValue::Modified => &listed.modified,
                    FileColumnValue::Accessed => &listed.accessed,
                };
                label.set_text(text);
            }
        });
        factory.connect_unbind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            if matches!(value, FileColumnValue::Name) {
                item.set_child(None::<&gtk::Widget>);
            }
        });
        let sorter = gtk::CustomSorter::new(move |left, right| {
            let left = left.downcast_ref::<glib::BoxedAnyObject>();
            let right = right.downcast_ref::<glib::BoxedAnyObject>();
            let (Some(left), Some(right)) = (left, right) else {
                return gtk::Ordering::Equal;
            };
            let left = left.borrow::<FileListItem>();
            let right = right.borrow::<FileListItem>();
            match value {
                FileColumnValue::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
                FileColumnValue::Kind => left.kind.cmp(&right.kind),
                FileColumnValue::Size => left.entry.size.cmp(&right.entry.size),
                FileColumnValue::Modified => left
                    .entry
                    .modified_seconds
                    .cmp(&right.entry.modified_seconds),
                FileColumnValue::Accessed => left
                    .entry
                    .accessed_seconds
                    .cmp(&right.entry.accessed_seconds),
            }
            .into()
        });
        let column = ColumnViewColumn::new(Some(title), Some(factory));
        column.set_sorter(Some(&sorter));
        column.set_resizable(true);
        column.set_fixed_width(width);
        column.set_expand(expand);
        column
    })
    .collect()
}

fn install_applications_drag_hover(button: &ui::PanelButton) {
    let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    let pending = Rc::new(std::cell::RefCell::new(None::<glib::SourceId>));
    target.connect_enter({
        let pending = Rc::clone(&pending);
        let button = button.clone();
        move |_, _, _| {
            button.add_css_class("file-drop-target");
            if pending.borrow().is_none() {
                *pending.borrow_mut() =
                    Some(glib::timeout_add_local_once(Duration::from_millis(500), {
                        let pending = Rc::clone(&pending);
                        let button = button.clone();
                        move || {
                            pending.borrow_mut().take();
                            button.popup();
                        }
                    }));
            }
            gdk::DragAction::COPY
        }
    });
    target.connect_leave({
        let pending = Rc::clone(&pending);
        let button = button.clone();
        move |_| {
            button.remove_css_class("file-drop-target");
            if let Some(source) = pending.borrow_mut().take() {
                source.remove();
            }
        }
    });
    button.add_controller(target);
}

fn files_panel(workspace: usize) -> (GtkBox, Entry, gtk::Popover, Rc<dyn Fn()>) {
    let saved = Rc::new(std::cell::RefCell::new(panel_state::PanelState::load(
        workspace,
        "files-navigation",
    )));
    let restoring = Rc::new(Cell::new(true));
    let panel = GtkBox::new(Orientation::Vertical, 0);
    panel.add_css_class("outpost-panel-content");
    panel.add_css_class("outpost-wide-panel");
    panel.add_css_class("outpost-files-panel");
    panel.add_css_class("outpost-fixed-panel");
    panel.set_size_request(0, 0);
    let tools = GtkBox::new(Orientation::Horizontal, 4);
    tools.add_css_class("outpost-files-toolbar");
    let title = Label::new(Some("Files"));
    title.add_css_class("outpost-files-toolbar-title");
    let back = ui::icon_button("go-previous-symbolic", "Back");
    back.add_css_class("outpost-files-navigation");
    let up = ui::icon_button("go-up-symbolic", "Parent folder");
    up.add_css_class("outpost-files-navigation");
    let location = Entry::new();
    location.set_placeholder_text(Some("Enter a Workspace path"));
    location.add_css_class("outpost-path");
    location.set_size_request(120, 24);
    location.set_hexpand(true);
    let search = ui::search_field("Search files");
    search.add_css_class("outpost-files-search");
    search.set_size_request(160, 24);
    search.set_hexpand(false);
    tools.append(&title);
    tools.append(&back);
    tools.append(&up);
    tools.append(&location);
    tools.append(&search);
    panel.append(&tools);
    let suggestions = GtkBox::new(Orientation::Vertical, 1);
    suggestions.add_css_class("outpost-path-suggestions");
    let suggestions_popover = gtk::Popover::new();
    suggestions_popover.add_css_class("outpost-path-suggestions-popover");
    suggestions_popover.set_has_arrow(false);
    // Autohiding popovers take a GTK input grab, which prevents the anchored
    // entry from receiving cursor and keyboard events while suggestions show.
    // Dismiss this non-modal completion popup explicitly on focus loss instead.
    suggestions_popover.set_autohide(false);
    suggestions_popover.set_position(PositionType::Bottom);
    suggestions_popover.set_parent(&location);
    suggestions_popover.set_child(Some(&suggestions));

    let body = GtkBox::new(Orientation::Horizontal, 0);
    body.set_vexpand(true);
    let locations = GtkBox::new(Orientation::Vertical, 4);
    locations.add_css_class("outpost-files-sidebar");
    locations.set_size_request(174, -1);
    locations.set_hexpand(false);
    locations.set_halign(Align::Start);
    let places_title = Label::new(Some("PLACES"));
    places_title.add_css_class("outpost-files-places-title");
    places_title.set_halign(Align::Start);
    locations.append(&places_title);
    let location_rows = GtkBox::new(Orientation::Vertical, 1);
    locations.append(&location_rows);
    let bookmark_separator = Separator::new(Orientation::Horizontal);
    bookmark_separator.add_css_class("outpost-files-bookmark-separator");
    locations.append(&bookmark_separator);
    let bookmark_rows = GtkBox::new(Orientation::Vertical, 1);
    bookmark_rows.add_css_class("outpost-files-bookmarks");
    bookmark_rows.set_vexpand(true);
    bookmark_rows.set_tooltip_text(Some("Drop a file or folder here to add it to Places"));
    locations.append(&bookmark_rows);
    let results = GtkBox::new(Orientation::Vertical, 0);
    results.add_css_class("outpost-files-list");
    results.set_hexpand(true);
    let file_store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let file_sort_model = SortListModel::new(Some(file_store.clone()), None::<gtk::Sorter>);
    let file_selection = SingleSelection::new(Some(file_sort_model.clone()));
    file_selection.set_autoselect(false);
    file_selection.set_can_unselect(true);
    let file_view = ColumnView::new(Some(file_selection.clone()));
    file_view.add_css_class("outpost-files-column-view");
    file_view.set_reorderable(true);
    file_view.set_show_row_separators(true);
    file_view.set_single_click_activate(false);
    file_view.set_hexpand(true);
    file_view.set_vexpand(true);
    for column in file_columns() {
        file_view.append_column(&column);
        if column.title().as_deref() == saved.borrow().get("sort") {
            file_view.sort_by_column(
                Some(&column),
                if saved.borrow().get("descending") == Some("true") {
                    gtk::SortType::Descending
                } else {
                    gtk::SortType::Ascending
                },
            );
        }
    }
    file_sort_model.set_sorter(file_view.sorter().as_ref());
    let results_scroll = ScrolledWindow::new();
    results_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    results_scroll.set_vexpand(true);
    results_scroll.set_child(Some(&file_view));
    panel.connect_unmap({
        let saved = Rc::clone(&saved);
        let file_view = file_view.clone();
        let selection = file_selection.clone();
        let scroll = results_scroll.vadjustment();
        move |_| {
            let mut state = saved.borrow_mut();
            state.set("scroll", scroll.value());
            if let Some(object) = selection
                .selected_item()
                .and_downcast::<glib::BoxedAnyObject>()
            {
                state.set(
                    "selected",
                    object.borrow::<FileListItem>().entry.path.to_string_lossy(),
                );
            } else {
                state.values.remove("selected");
            }
            if let Some(sorter) = file_view
                .sorter()
                .filter(|s| s.find_property("primary-sort-column").is_some())
                && let Some(column) =
                    sorter.property::<Option<ColumnViewColumn>>("primary-sort-column")
            {
                state.set("sort", column.title().unwrap_or_default());
                state.set(
                    "descending",
                    sorter.property::<gtk::SortType>("primary-sort-order")
                        == gtk::SortType::Descending,
                );
            } else {
                state.values.remove("sort");
                state.values.remove("descending");
            }
            state.save();
        }
    });
    results.append(&results_scroll);
    body.append(&locations);
    body.append(&results);
    panel.append(&body);
    let status = workflow_status();
    status.set_text("Loading Workspace locations…");
    status.set_visible(true);
    let actions = GtkBox::new(Orientation::Horizontal, 12);
    actions.add_css_class("outpost-files-footer");
    status.set_hexpand(true);
    status.set_halign(Align::Start);
    actions.append(&status);
    let open_location = Button::with_label("Open in Files");
    actions.append(&open_location);
    panel.append(&actions);
    dismiss_popover_on_click(&body, &suggestions_popover);
    dismiss_popover_on_click(&actions, &suggestions_popover);

    struct BrowserResult {
        generation: u64,
        request: FileBrowserRequest,
        response: Result<Option<file_client::Response>, String>,
    }
    struct SuggestionResult {
        generation: u64,
        typed: String,
        response: Result<file_client::Response, String>,
    }
    let generation = Rc::new(Cell::new(0_u64));
    let opening_file = Rc::new(Cell::new(false));
    let file_clipboard = Rc::new(std::cell::RefCell::new(
        None::<(FileClipboardOperation, PathBuf)>,
    ));
    let current = Rc::new(std::cell::RefCell::new(
        saved.borrow().get("folder").map(PathBuf::from),
    ));
    let history = Rc::new(std::cell::RefCell::new(Vec::<PathBuf>::new()));
    let place_rows = Rc::new(std::cell::RefCell::new(Vec::<(PathBuf, Button)>::new()));
    let listed_entries = Rc::new(std::cell::RefCell::new(Vec::<FileListItem>::new()));
    let suggestion_values = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let location_focused = Rc::new(Cell::new(false));
    let (sender, receiver) = std::sync::mpsc::channel::<BrowserResult>();
    let suggestion_generation = Rc::new(Cell::new(0_u64));
    let (suggestion_sender, suggestion_receiver) = std::sync::mpsc::channel::<SuggestionResult>();
    // The poll object is built after start_query; this slot connects the two.
    let answer_poll: Rc<std::cell::OnceCell<Rc<AnswerPoll>>> = Rc::new(std::cell::OnceCell::new());
    let start_query: Rc<dyn Fn(FileBrowserRequest)> = {
        let generation = Rc::clone(&generation);
        let answer_poll = Rc::clone(&answer_poll);
        Rc::new(move |request| {
            let query_generation = generation.get().wrapping_add(1);
            generation.set(query_generation);
            if let Some(poll) = answer_poll.get() {
                poll.request();
            }
            let sender = sender.clone();
            std::thread::spawn(move || {
                let response = match &request {
                    FileBrowserRequest::Locations(_) => file_client::locations(workspace).map(Some),
                    FileBrowserRequest::List(path) => {
                        file_client::list(workspace, path.as_os_str()).map(Some)
                    }
                    FileBrowserRequest::Copy(source, destination) => file_client::copy_into(
                        workspace,
                        source.as_os_str(),
                        destination.as_os_str(),
                    )
                    .map(|()| None),
                    FileBrowserRequest::Move(source, destination) => file_client::move_into(
                        workspace,
                        source.as_os_str(),
                        destination.as_os_str(),
                    )
                    .map(|()| None),
                    FileBrowserRequest::AddBookmark(path) => {
                        file_client::add_bookmark(workspace, path.as_os_str()).map(|()| None)
                    }
                    FileBrowserRequest::RemoveBookmark(path) => {
                        file_client::remove_bookmark(workspace, path.as_os_str()).map(|()| None)
                    }
                    FileBrowserRequest::Trash(path) => {
                        file_client::trash(workspace, path.as_os_str()).map(|()| None)
                    }
                };
                let _ = sender.send(BrowserResult {
                    generation: query_generation,
                    request,
                    response,
                });
            });
        })
    };
    let request_suggestions: Rc<dyn Fn(String)> = {
        let current = Rc::clone(&current);
        let suggestion_generation = Rc::clone(&suggestion_generation);
        let answer_poll = Rc::clone(&answer_poll);
        Rc::new(move |typed| {
            let query_generation = suggestion_generation.get().wrapping_add(1);
            suggestion_generation.set(query_generation);
            let Some(directory) = completion_directory(&typed, current.borrow().as_deref()) else {
                return;
            };
            if let Some(poll) = answer_poll.get() {
                poll.request();
            }
            let suggestion_sender = suggestion_sender.clone();
            std::thread::spawn(move || {
                let response = file_client::list(workspace, directory.as_os_str());
                let _ = suggestion_sender.send(SuggestionResult {
                    generation: query_generation,
                    typed,
                    response,
                });
            });
        })
    };
    let files_poll = AnswerPoll::new({
        // The AnswerPoll owns this closure; it holds start_query only weakly.
        let start_query = Rc::downgrade(&start_query);
        let generation = Rc::clone(&generation);
        let current = Rc::clone(&current);
        let history = Rc::clone(&history);
        let place_rows = Rc::clone(&place_rows);
        let listed_entries = Rc::clone(&listed_entries);
        let file_store = file_store.clone();
        let saved = Rc::clone(&saved);
        let restoring = Rc::clone(&restoring);
        let selection = file_selection.clone();
        let sorted = file_sort_model.clone();
        let scroll = results_scroll.vadjustment();
        let file_clipboard = Rc::clone(&file_clipboard);
        let location_rows = location_rows.clone();
        let bookmark_rows = bookmark_rows.clone();
        let location = location.clone();
        let suggestion_values = Rc::clone(&suggestion_values);
        let suggestions = suggestions.clone();
        let suggestions_popover = suggestions_popover.clone();
        let suggestion_generation = Rc::clone(&suggestion_generation);
        let location_focused = Rc::clone(&location_focused);
        let opening_file = Rc::clone(&opening_file);
        let status = status.clone();
        move || {
            let Some(start_query) = start_query.upgrade() else {
                return 0;
            };
            let mut answers = 0;
            // Stale generations still answer exactly once, so every result counts.
            while let Ok(result) = receiver.try_recv() {
                answers += 1;
                if result.generation != generation.get() {
                    continue;
                }
                match (result.request, result.response) {
                    (
                        FileBrowserRequest::Locations(preferred),
                        Ok(Some(file_client::Response::Locations(items))),
                    ) => {
                        remove_box_children(&location_rows);
                        remove_box_children(&bookmark_rows);
                        place_rows.borrow_mut().clear();
                        let Some(home) = items
                            .iter()
                            .find(|item| item.path != Path::new("/"))
                            .or_else(|| items.first())
                            .map(|item| item.path.clone())
                        else {
                            status.set_text("No Workspace locations are available.");
                            continue;
                        };
                        for item in items {
                            let is_trash = item.label == "Trash";
                            let icon = if is_trash {
                                "outpost-trash-symbolic"
                            } else if item.path == Path::new("/") {
                                "outpost-computer-symbolic"
                            } else if item.label
                                == std::env::var("USER").unwrap_or_else(|_| "Home".to_owned())
                            {
                                "outpost-home-symbolic"
                            } else if item.directory {
                                "outpost-files-symbolic"
                            } else {
                                "outpost-document-symbolic"
                            };
                            let row = ui::place_row(icon, &item.label);
                            row.connect_clicked({
                                let current = Rc::clone(&current);
                                let history = Rc::clone(&history);
                                let start_query = Rc::clone(&start_query);
                                let path = item.path.clone();
                                let directory = item.directory;
                                move |_| {
                                    if directory {
                                        if let Some(previous) = current.borrow().clone() {
                                            history.borrow_mut().push(previous);
                                        }
                                        start_query(FileBrowserRequest::List(path.clone()));
                                    } else {
                                        let _ = file_client::open(workspace, path.as_os_str());
                                    }
                                }
                            });
                            if item.directory {
                                let drop = gtk::DropTarget::new(
                                    String::static_type(),
                                    gdk::DragAction::MOVE,
                                );
                                add_file_drop_feedback(
                                    &drop,
                                    row.clone().upcast(),
                                    gdk::DragAction::MOVE,
                                );
                                drop.connect_drop({
                                    let start_query = Rc::clone(&start_query);
                                    let destination = item.path.clone();
                                    move |_, value, _, _| {
                                        let Ok(token) = value.get::<String>() else {
                                            return false;
                                        };
                                        let Some(source) =
                                            file_client::path_from_drag_token(&token)
                                        else {
                                            return false;
                                        };
                                        if is_trash {
                                            start_query(FileBrowserRequest::Trash(source));
                                        } else {
                                            start_query(FileBrowserRequest::Move(
                                                source,
                                                destination.clone(),
                                            ));
                                        }
                                        true
                                    }
                                });
                                row.add_controller(drop);
                            }
                            if !is_trash && (item.directory || item.custom) {
                                add_file_place_menu(
                                    &row,
                                    item.directory.then_some(item.path.clone()),
                                    item.custom.then_some(item.path.clone()),
                                    Rc::clone(&file_clipboard),
                                    Rc::clone(&start_query),
                                );
                            }
                            place_rows
                                .borrow_mut()
                                .push((item.path.clone(), row.clone()));
                            if item.custom {
                                bookmark_rows.append(&row);
                            } else {
                                location_rows.append(&row);
                            }
                        }
                        suggestion_values.borrow_mut().clear();
                        for (path, _) in place_rows.borrow().iter() {
                            let text = path.to_string_lossy();
                            suggestion_values.borrow_mut().push(text.into_owned());
                        }
                        status.set_text("Loading folder…");
                        start_query(FileBrowserRequest::List(preferred.unwrap_or(home)));
                    }
                    (
                        FileBrowserRequest::List(path),
                        Ok(Some(file_client::Response::Entries(items))),
                    ) => {
                        let same_folder = current.borrow().as_ref() == Some(&path);
                        let scroll_value = if restoring.get() {
                            saved.borrow().number("scroll")
                        } else if same_folder {
                            scroll.value()
                        } else {
                            0.0
                        };
                        let selected_path = if restoring.get() {
                            saved.borrow().get("selected").map(PathBuf::from)
                        } else if same_folder {
                            selection
                                .selected_item()
                                .and_downcast::<glib::BoxedAnyObject>()
                                .map(|o| o.borrow::<FileListItem>().entry.path.clone())
                        } else {
                            None
                        };
                        *current.borrow_mut() = Some(path.clone());
                        saved.borrow_mut().set("folder", path.to_string_lossy());
                        restoring.set(false);
                        for (place, row) in place_rows.borrow().iter() {
                            if *place == path {
                                row.add_css_class("active");
                            } else {
                                row.remove_css_class("active");
                            }
                        }
                        location.set_text(&path.to_string_lossy());
                        suggestion_values.borrow_mut().clear();
                        let current_text = path.to_string_lossy();
                        suggestion_values
                            .borrow_mut()
                            .push(current_text.into_owned());
                        file_store.remove_all();
                        listed_entries.borrow_mut().clear();
                        if items.is_empty() {
                            status.set_text("This folder is empty.");
                            status.set_visible(true);
                        } else {
                            for item in items {
                                let completion_text = item.path.to_string_lossy();
                                suggestion_values
                                    .borrow_mut()
                                    .push(completion_text.into_owned());
                                let icon = match item.kind {
                                    file_client::EntryKind::Directory => "outpost-files-symbolic",
                                    _ => "outpost-document-symbolic",
                                };
                                let name = item.name.to_string_lossy().into_owned();
                                let (kind, size) = match item.kind {
                                    file_client::EntryKind::Directory => {
                                        ("Folder".to_owned(), String::new())
                                    }
                                    file_client::EntryKind::Symlink => {
                                        ("Symbolic link".to_owned(), String::new())
                                    }
                                    file_client::EntryKind::Other => {
                                        ("Special file".to_owned(), String::new())
                                    }
                                    file_client::EntryKind::File => (
                                        format_file_type(&item.content_type),
                                        format_file_size(item.size),
                                    ),
                                };
                                let modified = format_file_time(item.modified_seconds);
                                let accessed = format_file_time(item.accessed_seconds);
                                let name_cell = ui::file_row(icon, &name, "", "", "", "");
                                add_file_list_item_actions(
                                    &name_cell,
                                    item.clone(),
                                    &name,
                                    workspace,
                                    status.clone(),
                                    Rc::clone(&file_clipboard),
                                    Rc::clone(&start_query),
                                );
                                name_cell.connect_clicked({
                                    let current = Rc::clone(&current);
                                    let history = Rc::clone(&history);
                                    let start_query = Rc::clone(&start_query);
                                    let status = status.clone();
                                    let opening_file = Rc::clone(&opening_file);
                                    let entry = item.clone();
                                    move |row| {
                                        if entry.kind == file_client::EntryKind::Directory {
                                            if let Some(path) = current.borrow().clone() {
                                                history.borrow_mut().push(path);
                                            }
                                            start_query(FileBrowserRequest::List(
                                                entry.path.clone(),
                                            ));
                                            return;
                                        }
                                        if !begin_file_open(&opening_file) {
                                            return;
                                        }
                                        ui::dismiss_containing_panel_now(row);
                                        let result =
                                            file_client::open(workspace, entry.path.as_os_str());
                                        let opening_file = Rc::clone(&opening_file);
                                        glib::timeout_add_local_once(
                                            FILE_OPEN_DEBOUNCE,
                                            move || finish_file_open(&opening_file),
                                        );
                                        if let Err(message) = result {
                                            show_workflow_error(&status, &message);
                                        }
                                    }
                                });
                                let listed = FileListItem {
                                    entry: item,
                                    name_cell,
                                    name,
                                    kind,
                                    size,
                                    modified,
                                    accessed,
                                };
                                file_store.append(&glib::BoxedAnyObject::new(listed.clone()));
                                listed_entries.borrow_mut().push(listed);
                            }
                            status.set_visible(false);
                        }
                        for index in 0..sorted.n_items() {
                            if let Some(object) =
                                sorted.item(index).and_downcast::<glib::BoxedAnyObject>()
                                && selected_path.as_ref()
                                    == Some(&object.borrow::<FileListItem>().entry.path)
                            {
                                selection.set_selected(index);
                                break;
                            }
                        }
                        let scroll = scroll.clone();
                        glib::idle_add_local_once(move || scroll.set_value(scroll_value));
                        if location_focused.get() {
                            render_path_suggestions(
                                &suggestions,
                                &suggestions_popover,
                                &location,
                                &suggestion_values.borrow(),
                            );
                        }
                    }
                    (FileBrowserRequest::Move(source, _), Ok(None)) => {
                        if file_clipboard
                            .borrow()
                            .as_ref()
                            .is_some_and(|(operation, path)| {
                                *operation == FileClipboardOperation::Move && *path == source
                            })
                        {
                            file_clipboard.borrow_mut().take();
                        }
                        if let Some(path) = current.borrow().clone() {
                            start_query(FileBrowserRequest::List(path));
                        }
                    }
                    (FileBrowserRequest::Copy(_, _), Ok(None))
                    | (FileBrowserRequest::Trash(_), Ok(None)) => {
                        if let Some(path) = current.borrow().clone() {
                            start_query(FileBrowserRequest::List(path));
                        }
                    }
                    (FileBrowserRequest::AddBookmark(_), Ok(None))
                    | (FileBrowserRequest::RemoveBookmark(_), Ok(None)) => {
                        start_query(FileBrowserRequest::Locations(current.borrow().clone()));
                    }
                    (_, Ok(_)) => status.set_text("The Workspace file response did not match."),
                    (request, Err(message)) => {
                        if restoring.replace(false)
                            && matches!(request, FileBrowserRequest::List(_))
                        {
                            *current.borrow_mut() = None;
                            saved.borrow_mut().values.remove("folder");
                            start_query(FileBrowserRequest::Locations(None));
                        }
                        if let Some(command) =
                            file_operation_error_notification(workspace, &request, &message)
                        {
                            issue_command(&command);
                        }
                        status.set_text(&message);
                        status.set_visible(true);
                    }
                }
            }
            while let Ok(result) = suggestion_receiver.try_recv() {
                answers += 1;
                if result.generation != suggestion_generation.get()
                    || result.typed != location.text().trim()
                {
                    continue;
                }
                let Ok(file_client::Response::Entries(items)) = result.response else {
                    suggestions_popover.popdown();
                    continue;
                };
                *suggestion_values.borrow_mut() = completion_candidates(&items);
                if location_focused.get() {
                    render_path_suggestions(
                        &suggestions,
                        &suggestions_popover,
                        &location,
                        &suggestion_values.borrow(),
                    );
                }
            }
            answers
        }
    });
    answer_poll.set(files_poll).ok();
    let bookmark_drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::COPY);
    add_file_drop_feedback(
        &bookmark_drop,
        bookmark_rows.clone().upcast(),
        gdk::DragAction::COPY,
    );
    bookmark_drop.connect_drop({
        let start_query = Rc::clone(&start_query);
        move |_, value, _, _| {
            let Ok(token) = value.get::<String>() else {
                return false;
            };
            let Some(path) = file_client::path_from_drag_token(&token) else {
                return false;
            };
            start_query(FileBrowserRequest::AddBookmark(path));
            true
        }
    });
    bookmark_rows.add_controller(bookmark_drop);
    file_view.connect_activate({
        let current = Rc::clone(&current);
        let history = Rc::clone(&history);
        let start_query = Rc::clone(&start_query);
        let status = status.clone();
        let opening_file = Rc::clone(&opening_file);
        let file_sort_model = file_sort_model.clone();
        move |view, position| {
            let Some(object) = file_sort_model.item(position) else {
                return;
            };
            let Ok(object) = object.downcast::<glib::BoxedAnyObject>() else {
                return;
            };
            let listed = object.borrow::<FileListItem>();
            if listed.entry.kind == file_client::EntryKind::Directory {
                if let Some(path) = current.borrow().clone() {
                    history.borrow_mut().push(path);
                }
                start_query(FileBrowserRequest::List(listed.entry.path.clone()));
            } else {
                if !begin_file_open(&opening_file) {
                    return;
                }
                ui::dismiss_containing_panel_now(view);
                let result = file_client::open(workspace, listed.entry.path.as_os_str());
                let opening_file = Rc::clone(&opening_file);
                glib::timeout_add_local_once(FILE_OPEN_DEBOUNCE, move || {
                    finish_file_open(&opening_file)
                });
                if let Err(message) = result {
                    show_workflow_error(&status, &message);
                }
            }
        }
    });
    let result_menu = GestureClick::new();
    result_menu.set_button(3);
    result_menu.connect_pressed({
        let current = Rc::clone(&current);
        let file_clipboard = Rc::clone(&file_clipboard);
        let start_query = Rc::clone(&start_query);
        let file_view = file_view.clone();
        move |gesture, _, x, y| {
            let Some(destination) = current.borrow().clone() else {
                return;
            };
            gesture.set_state(gtk::EventSequenceState::Claimed);
            show_file_paste_menu(
                file_view.clone().upcast(),
                x,
                y,
                destination,
                Rc::clone(&file_clipboard),
                Rc::clone(&start_query),
            );
        }
    });
    file_view.add_controller(result_menu);
    search.connect_search_changed({
        let listed_entries = Rc::clone(&listed_entries);
        let file_store = file_store.clone();
        move |search| {
            let query = search.text().trim().to_ascii_lowercase();
            file_store.remove_all();
            for listed in listed_entries.borrow().iter() {
                if query.is_empty() || listed.name.to_ascii_lowercase().contains(&query) {
                    file_store.append(&glib::BoxedAnyObject::new(listed.clone()));
                }
            }
        }
    });
    location.connect_changed({
        let suggestions = suggestions.clone();
        let suggestions_popover = suggestions_popover.clone();
        let suggestion_values = Rc::clone(&suggestion_values);
        let location_focused = Rc::clone(&location_focused);
        let request_suggestions = Rc::clone(&request_suggestions);
        move |entry| {
            if location_focused.get() {
                render_path_suggestions(
                    &suggestions,
                    &suggestions_popover,
                    entry,
                    &suggestion_values.borrow(),
                );
                request_suggestions(entry.text().trim().to_owned());
            }
        }
    });
    let location_focus = gtk::EventControllerFocus::new();
    location_focus.connect_enter({
        let suggestions = suggestions.clone();
        let suggestions_popover = suggestions_popover.clone();
        let suggestion_values = Rc::clone(&suggestion_values);
        let location = location.clone();
        let location_focused = Rc::clone(&location_focused);
        let request_suggestions = Rc::clone(&request_suggestions);
        move |_| {
            location_focused.set(true);
            render_path_suggestions(
                &suggestions,
                &suggestions_popover,
                &location,
                &suggestion_values.borrow(),
            );
            request_suggestions(location.text().trim().to_owned());
        }
    });
    location_focus.connect_leave({
        let location_focused = Rc::clone(&location_focused);
        let suggestions_popover = suggestions_popover.clone();
        move |_| {
            location_focused.set(false);
            suggestions_popover.popdown();
        }
    });
    location.add_controller(location_focus);
    back.connect_clicked({
        let history = Rc::clone(&history);
        let start_query = Rc::clone(&start_query);
        move |_| {
            if let Some(path) = history.borrow_mut().pop() {
                start_query(FileBrowserRequest::List(path));
            }
        }
    });
    up.connect_clicked({
        let current = Rc::clone(&current);
        let history = Rc::clone(&history);
        let start_query = Rc::clone(&start_query);
        move |_| {
            let Some(path) = current.borrow().clone() else {
                return;
            };
            let Some(parent) = path.parent().map(Path::to_path_buf) else {
                return;
            };
            history.borrow_mut().push(path);
            start_query(FileBrowserRequest::List(parent));
        }
    });
    location.connect_activate({
        let current = Rc::clone(&current);
        let history = Rc::clone(&history);
        let start_query = Rc::clone(&start_query);
        let suggestions_popover = suggestions_popover.clone();
        move |entry| {
            suggestions_popover.popdown();
            let typed = entry.text();
            let typed = typed.trim();
            if typed.is_empty() {
                return;
            }
            let path = if typed == "~" {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            } else if let Some(relative) = typed.strip_prefix("~/") {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(relative)
            } else if Path::new(typed).is_absolute() {
                PathBuf::from(typed)
            } else {
                current
                    .borrow()
                    .as_ref()
                    .map_or_else(|| PathBuf::from(typed), |base| base.join(typed))
            };
            if let Some(previous) = current.borrow().clone() {
                history.borrow_mut().push(previous);
            }
            start_query(FileBrowserRequest::List(path));
        }
    });
    open_location.connect_clicked({
        let current = Rc::clone(&current);
        let status = status.clone();
        move |button| {
            let Some(path) = current.borrow().clone() else {
                return;
            };
            match file_client::open(workspace, path.as_os_str()) {
                Ok(()) => ui::dismiss_containing_panel(button),
                Err(message) => show_workflow_error(&status, &message),
            }
        }
    });
    let refresh: Rc<dyn Fn()> = {
        let current = Rc::clone(&current);
        let start_query = Rc::clone(&start_query);
        let opening_file = Rc::clone(&opening_file);
        let status = status.clone();
        Rc::new(move || {
            finish_file_open(&opening_file);
            status.set_text("Loading Workspace locations…");
            status.set_visible(true);
            start_query(FileBrowserRequest::Locations(current.borrow().clone()));
        })
    };
    (panel, location, suggestions_popover, refresh)
}

fn dismiss_popover_on_click(widget: &impl IsA<gtk::Widget>, popover: &gtk::Popover) {
    let click = GestureClick::new();
    click.set_button(1);
    click.connect_pressed({
        let popover = popover.clone();
        move |_, _, _, _| popover.popdown()
    });
    widget.add_controller(click);
}

fn render_path_suggestions(
    container: &GtkBox,
    popover: &gtk::Popover,
    entry: &Entry,
    candidates: &[String],
) {
    remove_box_children(container);
    let typed = entry.text();
    let typed = typed.trim();
    if typed.is_empty() {
        popover.popdown();
        return;
    }
    let matches = matching_path_suggestions(typed, candidates, 6);
    for candidate in &matches {
        let button = Button::with_label(candidate);
        button.add_css_class("outpost-path-suggestion");
        button.set_halign(Align::Fill);
        button.set_focus_on_click(false);
        if let Some(label) = button.child().and_downcast::<Label>() {
            label.set_halign(Align::Start);
            label.set_xalign(0.0);
        }
        button.connect_clicked({
            let entry = entry.clone();
            let candidate = candidate.clone();
            move |_| {
                entry.set_text(&candidate);
                entry.emit_by_name::<()>("activate", &[]);
            }
        });
        container.append(&button);
    }
    if matches.is_empty() {
        popover.popdown();
    } else {
        popover.popup();
    }
}

fn completion_directory(typed: &str, current: Option<&Path>) -> Option<PathBuf> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let path = if typed == "~" {
        PathBuf::from(std::env::var_os("HOME")?)
    } else if let Some(relative) = typed.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME")?).join(relative)
    } else if Path::new(typed).is_absolute() {
        PathBuf::from(typed)
    } else {
        current?.join(typed)
    };
    if typed.ends_with('/') {
        Some(path)
    } else {
        path.parent().map(Path::to_path_buf)
    }
}

fn completion_candidates(items: &[file_client::Entry]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            let mut path = item.path.to_string_lossy().into_owned();
            if item.kind == file_client::EntryKind::Directory && !path.ends_with('/') {
                path.push('/');
            }
            path
        })
        .collect()
}

fn matching_path_suggestions(typed: &str, candidates: &[String], limit: usize) -> Vec<String> {
    candidates
        .iter()
        .filter(|candidate| candidate.as_str() != typed && candidate.starts_with(typed))
        .take(limit)
        .cloned()
        .collect()
}

fn file_drag_preview(icon: &str, name: &str) -> GtkBox {
    let preview = GtkBox::new(Orientation::Horizontal, 6);
    preview.add_css_class("outpost-file-drag-preview");
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(18);
    let label = Label::new(Some(name));
    label.set_max_width_chars(24);
    label.set_ellipsize(pango::EllipsizeMode::Middle);
    let operation = Label::new(Some("Move"));
    operation.add_css_class("outpost-file-drag-action");
    preview.append(&image);
    preview.append(&label);
    preview.append(&operation);
    glib::idle_add_local_once({
        let preview = preview.clone();
        move || preview.add_css_class("lifted")
    });
    preview
}

fn file_drag_content(path: &Path) -> gdk::ContentProvider {
    let token = file_client::drag_token(path.as_os_str());
    let internal = gdk::ContentProvider::for_value(&token.to_value());
    let uri_list = glib::Bytes::from_owned(file_drag_uri_list(path));
    let desktop_file = gdk::ContentProvider::for_bytes("text/uri-list", &uri_list);
    gdk::ContentProvider::new_union(&[internal, desktop_file])
}

fn file_drag_uri_list(path: &Path) -> Vec<u8> {
    format!("{}\r\n", gio::File::for_path(path).uri()).into_bytes()
}

fn add_file_drop_feedback(target: &gtk::DropTarget, widget: gtk::Widget, action: gdk::DragAction) {
    target.connect_enter({
        let widget = widget.clone();
        move |_, _, _| {
            widget.add_css_class("drop-target");
            action
        }
    });
    target.connect_leave(move |_| widget.remove_css_class("drop-target"));
}

fn add_file_list_item_actions(
    row: &Button,
    entry: file_client::Entry,
    name: &str,
    workspace: usize,
    status: Label,
    clipboard: Rc<std::cell::RefCell<Option<(FileClipboardOperation, PathBuf)>>>,
    start_query: Rc<dyn Fn(FileBrowserRequest)>,
) {
    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE);
    drag.connect_prepare({
        let path = entry.path.clone();
        move |_, _, _| Some(file_drag_content(&path))
    });
    drag.connect_drag_begin({
        let row = row.clone();
        let icon = match entry.kind {
            file_client::EntryKind::Directory => "outpost-files-symbolic",
            _ => "outpost-document-symbolic",
        };
        let name = name.to_owned();
        move |_, drag| {
            row.add_css_class("dragging");
            let preview = file_drag_preview(icon, &name);
            gtk::DragIcon::for_drag(drag).set_child(Some(&preview));
            drag.set_hotspot(12, 12);
        }
    });
    drag.connect_drag_end({
        let row = row.clone();
        move |_, _, _| row.remove_css_class("dragging")
    });
    row.add_controller(drag);
    add_file_item_menu(
        row,
        entry.clone(),
        workspace,
        status,
        (entry.kind == file_client::EntryKind::Directory).then_some(entry.path.clone()),
        clipboard,
        Rc::clone(&start_query),
    );
    if entry.kind == file_client::EntryKind::Directory {
        let drop = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        add_file_drop_feedback(&drop, row.clone().upcast(), gdk::DragAction::MOVE);
        drop.connect_drop({
            let destination = entry.path;
            move |_, value, _, _| {
                let Ok(token) = value.get::<String>() else {
                    return false;
                };
                let Some(source) = file_client::path_from_drag_token(&token) else {
                    return false;
                };
                start_query(FileBrowserRequest::Move(source, destination.clone()));
                true
            }
        });
        row.add_controller(drop);
    }
}

fn add_file_item_menu(
    row: &Button,
    entry: file_client::Entry,
    workspace: usize,
    status: Label,
    paste_destination: Option<PathBuf>,
    clipboard: Rc<std::cell::RefCell<Option<(FileClipboardOperation, PathBuf)>>>,
    start_query: Rc<dyn Fn(FileBrowserRequest)>,
) {
    let source = entry.path.clone();
    let menu = GestureClick::new();
    menu.set_button(3);
    menu.connect_pressed({
        let row = row.clone();
        move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let popover = gtk::Popover::new();
            popover.add_css_class("outpost-file-context-menu");
            popover.set_has_arrow(false);
            popover.set_autohide(true);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.set_parent(&row);
            let actions = GtkBox::new(Orientation::Vertical, 1);
            let open = Button::with_label("Open");
            open.add_css_class("outpost-file-context-action");
            open.connect_clicked({
                let source = source.clone();
                let popover = popover.clone();
                let status = status.clone();
                move |_| match file_client::open(workspace, source.as_os_str()) {
                    Ok(()) => popover.popdown(),
                    Err(message) => show_workflow_error(&status, &message),
                }
            });
            actions.append(&open);
            if entry.kind != file_client::EntryKind::Directory {
                let open_with = Button::with_label("Open With…");
                open_with.add_css_class("outpost-file-context-action");
                open_with.connect_clicked({
                    let row = row.clone();
                    let entry = entry.clone();
                    let popover = popover.clone();
                    let status = status.clone();
                    move |_| {
                        popover.popdown();
                        show_open_with(&row, workspace, entry.clone(), status.clone());
                    }
                });
                actions.append(&open_with);
                if matches!(
                    entry.content_type.as_str(),
                    "image/png" | "image/jpeg" | "image/webp"
                ) {
                    actions.append(&Separator::new(Orientation::Horizontal));
                    for (label, command) in [
                        ("Set as Workspace Background", "workspace-background"),
                        ("Set as Overview Background", "overview-background"),
                    ] {
                        let background = Button::with_label(label);
                        background.add_css_class("outpost-file-context-action");
                        background.connect_clicked({
                            let source = source.clone();
                            let popover = popover.clone();
                            let status = status.clone();
                            move |_| {
                                match imported_background_selection(&source) {
                                    Ok(selection) => {
                                        if !issue_command(&format!("v1 {command} {selection}\n")) {
                                            show_workflow_error(
                                                &status,
                                                "Outpost could not apply this background.",
                                            );
                                        }
                                    }
                                    Err(message) => show_workflow_error(&status, &message),
                                }
                                popover.popdown();
                            }
                        });
                        actions.append(&background);
                    }
                }
            }
            let terminal = Button::with_label("Open in Terminal");
            terminal.add_css_class("outpost-file-context-action");
            terminal.connect_clicked({
                let source = source.clone();
                let popover = popover.clone();
                let status = status.clone();
                move |_| match file_client::open_with(workspace, "terminal", source.as_os_str()) {
                    Ok(()) => popover.popdown(),
                    Err(message) => show_workflow_error(&status, &message),
                }
            });
            actions.append(&terminal);
            actions.append(&Separator::new(Orientation::Horizontal));
            for (label, operation) in [
                ("Copy", FileClipboardOperation::Copy),
                ("Move", FileClipboardOperation::Move),
            ] {
                let action = Button::with_label(label);
                action.add_css_class("outpost-file-context-action");
                action.connect_clicked({
                    let clipboard = Rc::clone(&clipboard);
                    let source = source.clone();
                    let popover = popover.clone();
                    move |_| {
                        *clipboard.borrow_mut() = Some((operation, source.clone()));
                        install_file_clipboard(operation, &source);
                        popover.popdown();
                    }
                });
                actions.append(&action);
            }
            if let Some(destination) = paste_destination.clone() {
                actions.append(&Separator::new(Orientation::Horizontal));
                append_file_paste_action(
                    &actions,
                    destination,
                    Rc::clone(&clipboard),
                    Rc::clone(&start_query),
                    &popover,
                );
            }
            actions.append(&Separator::new(Orientation::Horizontal));
            let info = Button::with_label("Get Info…");
            info.add_css_class("outpost-file-context-action");
            info.connect_clicked({
                let row = row.clone();
                let entry = entry.clone();
                let popover = popover.clone();
                move |_| {
                    popover.popdown();
                    show_file_info(&row, &entry);
                }
            });
            actions.append(&info);
            let trash = Button::with_label("Move to Trash");
            trash.add_css_class("outpost-file-context-action");
            trash.add_css_class("destructive-action");
            trash.connect_clicked({
                let source = source.clone();
                let start_query = Rc::clone(&start_query);
                let popover = popover.clone();
                move |_| {
                    start_query(FileBrowserRequest::Trash(source.clone()));
                    popover.popdown();
                }
            });
            actions.append(&trash);
            popover.set_child(Some(&actions));
            popover.popup();
        }
    });
    row.add_controller(menu);
}

fn show_file_info(parent: &Button, entry: &file_client::Entry) {
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-file-info");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_parent(parent);
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(18);
    content.set_margin_end(18);
    let title = Label::new(Some(&entry.name.to_string_lossy()));
    title.add_css_class("outpost-panel-title");
    title.set_halign(Align::Start);
    title.set_ellipsize(pango::EllipsizeMode::Middle);
    content.append(&title);
    for (label, value) in [
        ("Type", entry.content_type.clone()),
        ("Location", entry.path.to_string_lossy().into_owned()),
        ("Size", format_file_size(entry.size)),
        ("Modified", format_file_time(entry.modified_seconds)),
        ("Last accessed", format_file_time(entry.accessed_seconds)),
        ("Permissions", format!("{:04o}", entry.mode)),
    ] {
        let row = GtkBox::new(Orientation::Horizontal, 18);
        let key = Label::new(Some(label));
        key.add_css_class("outpost-file-info-key");
        key.set_width_chars(14);
        key.set_halign(Align::Start);
        let value = Label::new(Some(&value));
        value.add_css_class("outpost-file-info-value");
        value.set_halign(Align::Start);
        value.set_selectable(true);
        value.set_wrap(true);
        value.set_hexpand(true);
        row.append(&key);
        row.append(&value);
        content.append(&row);
    }
    popover.set_child(Some(&content));
    popover.popup();
}

fn show_open_with(parent: &Button, workspace: usize, entry: file_client::Entry, status: Label) {
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-open-with");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_parent(parent);
    let content = GtkBox::new(Orientation::Vertical, 4);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    let title = Label::new(Some("Open With"));
    title.add_css_class("outpost-section-title");
    title.set_halign(Align::Start);
    content.append(&title);
    let applications = gio::AppInfo::all_for_type(&entry.content_type);
    let application_list = GtkBox::new(Orientation::Vertical, 4);
    if applications.is_empty() {
        let empty = Label::new(Some("No compatible applications are installed."));
        empty.add_css_class("outpost-panel-subtitle");
        empty.set_wrap(true);
        application_list.append(&empty);
    }
    for application in applications {
        let Some(id) = application.id() else {
            continue;
        };
        let button = Button::with_label(&application.display_name());
        button.add_css_class("outpost-file-context-action");
        button.connect_clicked({
            let id = id.to_string();
            let path = entry.path.clone();
            let popover = popover.clone();
            let status = status.clone();
            move |_| match file_client::open_using(workspace, &id, path.as_os_str()) {
                Ok(()) => popover.popdown(),
                Err(message) => show_workflow_error(&status, &message),
            }
        });
        application_list.append(&button);
    }
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_propagate_natural_height(true);
    scroller.set_max_content_height(300);
    scroller.set_child(Some(&application_list));
    content.append(&scroller);
    content.append(&Separator::new(Orientation::Horizontal));
    let terminal = Button::with_label("Open in Terminal");
    terminal.add_css_class("outpost-file-context-action");
    terminal.connect_clicked({
        let path = entry.path.clone();
        let popover = popover.clone();
        move |_| match file_client::open_with(workspace, "terminal", path.as_os_str()) {
            Ok(()) => popover.popdown(),
            Err(message) => show_workflow_error(&status, &message),
        }
    });
    content.append(&terminal);
    popover.set_child(Some(&content));
    popover.popup();
}

fn add_file_place_menu(
    row: &Button,
    destination: Option<PathBuf>,
    removable: Option<PathBuf>,
    clipboard: Rc<std::cell::RefCell<Option<(FileClipboardOperation, PathBuf)>>>,
    start_query: Rc<dyn Fn(FileBrowserRequest)>,
) {
    if removable.is_some() {
        row.set_tooltip_text(Some("Right-click for location actions"));
    }
    let menu = GestureClick::new();
    menu.set_button(3);
    menu.connect_pressed({
        let row = row.clone();
        move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let popover = gtk::Popover::new();
            popover.add_css_class("outpost-file-context-menu");
            popover.set_has_arrow(false);
            popover.set_autohide(true);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.set_parent(&row);
            let actions = GtkBox::new(Orientation::Vertical, 1);
            if let Some(destination) = destination.clone() {
                append_file_paste_action(
                    &actions,
                    destination,
                    Rc::clone(&clipboard),
                    Rc::clone(&start_query),
                    &popover,
                );
            }
            if let Some(path) = removable.clone() {
                if destination.is_some() {
                    actions.append(&Separator::new(Orientation::Horizontal));
                }
                let remove = Button::with_label("Remove from Places");
                remove.add_css_class("outpost-file-context-action");
                remove.connect_clicked({
                    let start_query = Rc::clone(&start_query);
                    let popover = popover.clone();
                    move |_| {
                        start_query(FileBrowserRequest::RemoveBookmark(path.clone()));
                        popover.popdown();
                    }
                });
                actions.append(&remove);
            }
            popover.set_child(Some(&actions));
            popover.popup();
        }
    });
    row.add_controller(menu);
}

fn show_file_paste_menu(
    parent: gtk::Widget,
    x: f64,
    y: f64,
    destination: PathBuf,
    clipboard: Rc<std::cell::RefCell<Option<(FileClipboardOperation, PathBuf)>>>,
    start_query: Rc<dyn Fn(FileBrowserRequest)>,
) {
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-file-context-menu");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.set_parent(&parent);
    let actions = GtkBox::new(Orientation::Vertical, 1);
    append_file_paste_action(&actions, destination, clipboard, start_query, &popover);
    popover.set_child(Some(&actions));
    popover.popup();
}

fn append_file_paste_action(
    actions: &GtkBox,
    destination: PathBuf,
    clipboard: Rc<std::cell::RefCell<Option<(FileClipboardOperation, PathBuf)>>>,
    start_query: Rc<dyn Fn(FileBrowserRequest)>,
    popover: &gtk::Popover,
) {
    let paste = Button::with_label("Paste Here");
    paste.add_css_class("outpost-file-context-action");
    paste.set_sensitive(clipboard.borrow().is_some() || system_file_clipboard_available());
    paste.connect_clicked({
        let popover = popover.clone();
        move |_| {
            if let Some((operation, source)) = clipboard.borrow().clone() {
                start_query(file_paste_request(operation, source, destination.clone()));
            } else {
                paste_system_file_clipboard(destination.clone(), Rc::clone(&start_query));
            }
            popover.popdown();
        }
    });
    actions.append(&paste);
}

fn file_paste_request(
    operation: FileClipboardOperation,
    source: PathBuf,
    destination: PathBuf,
) -> FileBrowserRequest {
    match operation {
        FileClipboardOperation::Copy => FileBrowserRequest::Copy(source, destination),
        FileClipboardOperation::Move => FileBrowserRequest::Move(source, destination),
    }
}

fn system_file_clipboard_available() -> bool {
    let formats = gdk::Display::default()
        .expect("Outpost shell display")
        .clipboard()
        .formats();
    formats.contain_mime_type("x-special/gnome-copied-files")
        || formats.contain_mime_type("text/uri-list")
}

fn paste_system_file_clipboard(destination: PathBuf, start_query: Rc<dyn Fn(FileBrowserRequest)>) {
    gdk::Display::default()
        .expect("Outpost shell display")
        .clipboard()
        .read_async(
            &["x-special/gnome-copied-files", "text/uri-list"],
            glib::Priority::DEFAULT,
            gio::Cancellable::NONE,
            move |result| {
                let Ok((stream, mime_type)) = result else {
                    return;
                };
                stream.read_bytes_async(
                    64 * 1024,
                    glib::Priority::DEFAULT,
                    gio::Cancellable::NONE,
                    move |result| {
                        let Ok(bytes) = result else {
                            return;
                        };
                        let Some((operation, source)) =
                            parse_file_clipboard(&mime_type, bytes.as_ref())
                        else {
                            return;
                        };
                        start_query(file_paste_request(operation, source, destination));
                    },
                );
            },
        );
}

fn parse_file_clipboard(
    mime_type: &str,
    bytes: &[u8],
) -> Option<(FileClipboardOperation, PathBuf)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let (operation, uri) = if mime_type == "x-special/gnome-copied-files" {
        let operation = match lines.next()? {
            "copy" => FileClipboardOperation::Copy,
            "cut" => FileClipboardOperation::Move,
            _ => return None,
        };
        (operation, lines.next()?)
    } else {
        (FileClipboardOperation::Copy, lines.next()?)
    };
    gio::File::for_uri(uri).path().map(|path| (operation, path))
}

fn install_file_clipboard(operation: FileClipboardOperation, source: &Path) {
    let uri = gio::File::for_path(source).uri();
    let operation_name = match operation {
        FileClipboardOperation::Copy => "copy",
        FileClipboardOperation::Move => "cut",
    };
    let gnome = glib::Bytes::from_owned(format!("{operation_name}\n{uri}\n").into_bytes());
    let uri_list = glib::Bytes::from_owned(format!("{uri}\r\n").into_bytes());
    let provider = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_bytes("x-special/gnome-copied-files", &gnome),
        gdk::ContentProvider::for_bytes("text/uri-list", &uri_list),
    ]);
    let _ = gdk::Display::default()
        .expect("Outpost shell display")
        .clipboard()
        .set_content(Some(&provider));
}

fn remove_box_children(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn format_file_type(content_type: &str) -> String {
    match content_type {
        "text/plain" => "Plain text".to_owned(),
        "text/markdown" => "Markdown".to_owned(),
        "application/pdf" => "PDF document".to_owned(),
        "application/zip" => "ZIP archive".to_owned(),
        "image/jpeg" => "JPEG image".to_owned(),
        "image/png" => "PNG image".to_owned(),
        "image/svg+xml" => "SVG image".to_owned(),
        value if value.starts_with("text/") => "Text document".to_owned(),
        value if value.starts_with("image/") => "Image".to_owned(),
        value if value.starts_with("audio/") => "Audio".to_owned(),
        value if value.starts_with("video/") => "Video".to_owned(),
        "application/octet-stream" | "inode/file" | "" => "File".to_owned(),
        value => value.to_owned(),
    }
}

fn format_file_time(seconds: u64) -> String {
    if seconds == 0 {
        return "Unavailable".to_owned();
    }
    glib::DateTime::from_unix_local(i64::try_from(seconds).unwrap_or(i64::MAX))
        .ok()
        .and_then(|time| time.format("%b %-d, %Y %-I:%M %p").ok())
        .map(|value| value.to_string())
        .unwrap_or_else(|| "Unavailable".to_owned())
}

fn connect_catalog_launch(
    button: &Button,
    status: &Label,
    workspace: usize,
    launch: &workflows::ApplicationLaunch,
) {
    let command = match launch {
        workflows::ApplicationLaunch::BuiltIn(application) => {
            format!("v1 launch {workspace} {application}\n")
        }
        workflows::ApplicationLaunch::Desktop(desktop_id) => {
            format!("v1 launch-desktop {workspace} {desktop_id}\n")
        }
        workflows::ApplicationLaunch::Flatpak { scope, reference } => {
            format!("v1 launch-flatpak {workspace} {scope} {reference}\n")
        }
    };
    let status = status.clone();
    button.connect_clicked(move |button| match send_command(&command) {
        Ok(()) => ui::dismiss_containing_panel(button),
        Err(message) => show_workflow_error(&status, &message),
    });
}

fn workflow_status() -> Label {
    let status = Label::new(None);
    status.add_css_class("outpost-workflow-status");
    status.set_halign(Align::Start);
    status.set_wrap(true);
    status.set_visible(false);
    status
}

fn show_workflow_error(status: &Label, message: &str) {
    status.set_text(message);
    status.set_visible(true);
}

fn search_panel(
    workspace: usize,
    files_button: &ui::PanelButton,
    settings_button: &ui::PanelButton,
    select_setting: SettingsSelector,
) -> GtkBox {
    let panel = ui::large_panel("Search", "");
    panel.add_css_class("outpost-wide-panel");
    let search = ui::search_field("Search this Workspace");
    search.add_css_class("outpost-query");
    search.set_text("");
    panel.append(&search);
    let status = workflow_status();
    let applications_group = GtkBox::new(Orientation::Vertical, 4);
    applications_group.append(&ui::section_title("Applications"));
    let mut application_rows = Vec::new();
    for application in workflows::APPLICATIONS
        .into_iter()
        .filter(|application| application.id != "calendar")
    {
        let row = ui::list_row(
            application.icon,
            application.title,
            "Installed Outpost application",
            "Open  ↵",
        );
        let status = status.clone();
        let files_button = files_button.clone();
        let settings_button = settings_button.clone();
        let select_setting = Rc::clone(&select_setting);
        row.connect_clicked(move |row| {
            if workflows::opens_files_panel(application) {
                ui::dismiss_containing_panel(row);
                files_button.popup();
                return;
            }
            if application.id == "settings" {
                select_setting("appearance");
                ui::dismiss_containing_panel(row);
                settings_button.popup();
                return;
            }
            let command = format!("v1 launch {workspace} {}\n", application.id);
            match send_command(&command) {
                Ok(()) => ui::dismiss_containing_panel(row),
                Err(message) => show_workflow_error(&status, &message),
            }
        });
        application_rows.push((application, row.clone()));
        applications_group.append(&row);
    }
    panel.append(&applications_group);

    let settings_group = GtkBox::new(Orientation::Vertical, 4);
    settings_group.append(&ui::section_title("Settings"));
    let mut setting_rows = Vec::new();
    for result in workflows::SEARCH_RESULTS
        .into_iter()
        .filter(|result| result.section == "Settings")
    {
        let row = ui::list_row(result.icon, result.title, result.detail, result.trailing);
        let settings_button = settings_button.clone();
        let select_setting = Rc::clone(&select_setting);
        row.connect_clicked(move |row| {
            let workflows::SearchAction::OpenSetting(page) = result.action;
            ui::dismiss_containing_panel(row);
            if outpost_tokens::GLOBAL_SETTINGS_PAGES.contains(&page) {
                issue_command(&format!("v1 system-settings {page}\n"));
            } else {
                select_setting(page);
                settings_button.popup();
            }
        });
        setting_rows.push((result, row.clone()));
        settings_group.append(&row);
    }
    panel.append(&settings_group);

    let files_group = GtkBox::new(Orientation::Vertical, 4);
    files_group.append(&ui::section_title("Files and folders"));
    let file_rows = GtkBox::new(Orientation::Vertical, 4);
    files_group.append(&file_rows);
    files_group.set_visible(false);
    panel.append(&files_group);
    panel.append(&status);

    let generation = Rc::new(Cell::new(0_u64));
    let (sender, receiver) =
        std::sync::mpsc::channel::<(u64, Result<file_client::Response, String>)>();
    let answer_poll = AnswerPoll::new({
        let generation = Rc::clone(&generation);
        let files_group = files_group.clone();
        let file_rows = file_rows.clone();
        let status = status.clone();
        move || {
            let mut answers = 0;
            while let Ok((result_generation, response)) = receiver.try_recv() {
                answers += 1;
                if result_generation != generation.get() {
                    continue;
                }
                remove_box_children(&file_rows);
                match response {
                    Ok(file_client::Response::Entries(entries)) => {
                        for entry in entries {
                            let icon = if entry.kind == file_client::EntryKind::Directory {
                                "outpost-files-symbolic"
                            } else {
                                "outpost-document-symbolic"
                            };
                            let detail = entry.path.to_string_lossy().into_owned();
                            let row = ui::list_row(
                                icon,
                                &entry.name.to_string_lossy(),
                                &detail,
                                "Open  ↵",
                            );
                            let path = entry.path.clone();
                            let status = status.clone();
                            row.connect_clicked(move |row| {
                                match file_client::open(workspace, path.as_os_str()) {
                                    Ok(()) => ui::dismiss_containing_panel(row),
                                    Err(message) => show_workflow_error(&status, &message),
                                }
                            });
                            file_rows.append(&row);
                        }
                        files_group.set_visible(file_rows.first_child().is_some());
                        status.set_visible(false);
                    }
                    Ok(_) => show_workflow_error(&status, "Search returned an invalid response."),
                    Err(message) => show_workflow_error(&status, &message),
                }
            }
            answers
        }
    });
    let application_rows = Rc::new(application_rows);
    let setting_rows = Rc::new(setting_rows);
    // The text that the listed files belong to. GTK reports a changed text with a delay.
    let searched = Rc::new(std::cell::RefCell::new(String::new()));
    search.connect_activate({
        let application_rows = Rc::clone(&application_rows);
        let setting_rows = Rc::clone(&setting_rows);
        let file_rows = file_rows.clone();
        let searched = Rc::clone(&searched);
        move |search| {
            let query = search.text().trim().to_owned();
            if query.is_empty() {
                return;
            }
            let application = application_rows
                .iter()
                .find(|(application, _)| {
                    workflows::matches_application(*application, "All", &query)
                })
                .map(|(_, row)| row.clone());
            let setting = || {
                setting_rows
                    .iter()
                    .find(|(setting, _)| workflows::matches_search_result(*setting, &query))
                    .map(|(_, row)| row.clone())
            };
            let file = || {
                file_rows
                    .first_child()
                    .filter(|_| *searched.borrow() == query)
                    .and_downcast::<Button>()
            };
            if let Some(row) = application.or_else(setting).or_else(file) {
                row.emit_clicked();
            }
        }
    });
    search.connect_search_changed({
        let generation = Rc::clone(&generation);
        let answer_poll = Rc::clone(&answer_poll);
        let application_rows = Rc::clone(&application_rows);
        let setting_rows = Rc::clone(&setting_rows);
        let applications_group = applications_group.clone();
        let settings_group = settings_group.clone();
        let files_group = files_group.clone();
        let file_rows = file_rows.clone();
        let status = status.clone();
        move |search| {
            let query = search.text().trim().to_owned();
            let mut applications_visible = false;
            for (application, row) in application_rows.iter() {
                let visible = workflows::matches_application(*application, "All", &query);
                row.set_visible(visible);
                applications_visible |= visible;
            }
            applications_group.set_visible(applications_visible);
            let mut settings_visible = false;
            for (setting, row) in setting_rows.iter() {
                let visible = workflows::matches_search_result(*setting, &query);
                row.set_visible(visible);
                settings_visible |= visible;
            }
            settings_group.set_visible(settings_visible);
            searched.replace(query.clone());
            let query_generation = generation.get().wrapping_add(1);
            generation.set(query_generation);
            remove_box_children(&file_rows);
            files_group.set_visible(false);
            if query.len() < 2 {
                status.set_visible(false);
                return;
            }
            status.set_text("Searching Workspace file names…");
            status.set_visible(true);
            let sender = sender.clone();
            glib::timeout_add_local_once(Duration::from_millis(220), {
                let generation = Rc::clone(&generation);
                let answer_poll = Rc::clone(&answer_poll);
                move || {
                    if generation.get() != query_generation {
                        return;
                    }
                    answer_poll.request();
                    std::thread::spawn(move || {
                        let response = file_client::search(workspace, &query);
                        let _ = sender.send((query_generation, response));
                    });
                }
            });
        }
    });
    panel
}

fn settings_panel(workspace: usize) -> (GtkBox, SettingsSelector) {
    settings_panel_for(workspace, false)
}

fn settings_panel_for(workspace: usize, system: bool) -> (GtkBox, SettingsSelector) {
    let navigation_state = Rc::new(std::cell::RefCell::new(panel_state::PanelState::load(
        if system { 0 } else { workspace },
        "settings-navigation",
    )));
    let panel = ui::large_panel(
        if system {
            "Global Settings"
        } else {
            "Workspace Settings"
        },
        "",
    );
    panel.add_css_class("outpost-wide-panel");
    panel.add_css_class("outpost-settings-panel");
    panel.add_css_class("outpost-fixed-panel");
    panel.append(&ui::divider());
    let body = GtkBox::new(Orientation::Horizontal, 28);
    body.set_vexpand(true);
    body.set_margin_top(6);
    let navigation = GtkBox::new(Orientation::Vertical, 6);
    navigation.set_size_request(180, -1);
    let saved = read_preferences().unwrap_or_default();
    let value = |key: &str, variable: &str, fallback: &str, scoped: bool| {
        scoped_preference(&saved, if scoped { workspace } else { 0 }, key)
            .or_else(|| env::var(variable).ok())
            .unwrap_or_else(|| fallback.into())
    };
    let appearance = value("appearance", "OUTPOST_APPEARANCE", "dark", true);
    let workspace_background = current_background(&saved, workspace, false);
    let overview_background = current_background(&saved, 0, true);
    let application_scale_percent = value(
        "application-scale-percent",
        "OUTPOST_APPLICATION_SCALE_PERCENT",
        "100",
        false,
    )
    .parse::<u16>()
    .unwrap_or(100);
    let reduced_motion = value(
        "reduced-motion",
        "OUTPOST_REDUCED_MOTION",
        "disabled",
        false,
    ) == "enabled";
    let high_contrast =
        value("high-contrast", "OUTPOST_HIGH_CONTRAST", "disabled", false) == "enabled";
    let scroll_speed = value("scroll-speed", "OUTPOST_SCROLL_SPEED", "standard", false);
    let natural_scroll = value("natural-scroll", "OUTPOST_NATURAL_SCROLL", "enabled", false);
    let notification_location = value(
        "notification-location",
        "OUTPOST_NOTIFICATION_LOCATION",
        "top-right",
        false,
    );
    let notification_duration = value(
        "notification-duration",
        "OUTPOST_NOTIFICATION_DURATION",
        "standard",
        false,
    );
    let layout = value("layout", "OUTPOST_LAYOUT", "floating", true);
    let focus = value("focus", "OUTPOST_FOCUS", "pointer", true);
    let placement = value("placement", "OUTPOST_PLACEMENT", "efficient", true);

    // The viewport fills in the range and page size. GTK 4.20 and later refuse to create
    // an adjustment whose page is larger than its range.
    let detail_adjustment = gtk::Adjustment::new(0.0, 0.0, 0.0, 10.0, 100.0, 0.0);
    let stack = gtk::Stack::new();
    stack.set_vhomogeneous(false);
    stack.set_hhomogeneous(false);
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.set_margin_end(28);
    stack.set_margin_bottom(28);
    // Settings navigation should reveal the requested controls immediately.
    // Crossfading heavy catalog pages temporarily overlaps text and pictures.
    stack.set_transition_type(gtk::StackTransitionType::None);
    let settings_navigator = SettingsNavigator {
        stack: stack.clone(),
        adjustment: detail_adjustment.clone(),
        state: Rc::clone(&navigation_state),
    };

    let appearance_page = settings_page(
        "Appearance",
        "Colors follow this Workspace’s background automatically. Changes are saved automatically.",
    );
    appearance_page.append(&setting_choice_row(
        "Application appearance",
        "Choose dark or light mode for supported applications in this Workspace. Reopen applications to apply changes.",
        [
            (
                APPEARANCE_CHOICES[0].0,
                PreferenceCommand::Appearance(APPEARANCE_CHOICES[0].1).encode(),
                appearance == APPEARANCE_CHOICES[0].1,
            ),
            (
                APPEARANCE_CHOICES[1].0,
                PreferenceCommand::Appearance(APPEARANCE_CHOICES[1].1).encode(),
                appearance == APPEARANCE_CHOICES[1].1,
            ),
        ],
    ));
    let workspace_background_selection = Rc::new(std::cell::RefCell::new(workspace_background));
    let overview_background_selection = Rc::new(std::cell::RefCell::new(overview_background));
    let background_items = Rc::new(BackgroundCatalogRegistry::default());
    if !system {
        appearance_page.append(&compact_background_row(
            "Workspace background",
            "Choose the image shown behind applications in this Workspace.",
            "workspace",
            Rc::clone(&workspace_background_selection),
            Rc::clone(&background_items),
            &settings_navigator,
            "workspace-background-picker",
        ));
    }
    let workspace_background_page = settings_page(
        "Workspace background",
        "Choose bundled artwork or import a personal image for this Workspace.",
    );
    let back = Button::new();
    back.add_css_class("outpost-background-back");
    back.set_halign(Align::Start);
    let back_content = GtkBox::new(Orientation::Horizontal, 6);
    back_content.append(&Image::from_icon_name("go-previous-symbolic"));
    back_content.append(&Label::new(Some("Appearance")));
    back.set_child(Some(&back_content));
    let navigator_for_back = settings_navigator.clone();
    back.connect_clicked(move |_| {
        navigator_for_back.show("appearance");
    });
    workspace_background_page.append(&back);
    if !system {
        let (workspace_background_catalog, workspace_background_grid) = background_catalog_row(
            "Backgrounds",
            "The selected image is applied immediately.",
            "workspace-background",
            Rc::clone(&workspace_background_selection),
            Rc::clone(&overview_background_selection),
            Rc::clone(&background_items),
        );
        workspace_background_page.append(&workspace_background_catalog);
        workspace_background_page.append(&background_import_row(
            workspace_background_grid,
            Rc::clone(&workspace_background_selection),
            overview_background_selection,
            Rc::clone(&background_items),
        ));
    }
    let (display_page, refresh_display) = if system {
        let text_size = setting_choice_row(
            "Application text size",
            "Text size in supported applications.",
            [
                (
                    APPLICATION_SCALE_LABELS[0],
                    PreferenceCommand::ApplicationScale(APPLICATION_SCALE_STEPS[0]).encode(),
                    application_scale_percent == APPLICATION_SCALE_STEPS[0],
                ),
                (
                    APPLICATION_SCALE_LABELS[1],
                    PreferenceCommand::ApplicationScale(APPLICATION_SCALE_STEPS[1]).encode(),
                    application_scale_percent == APPLICATION_SCALE_STEPS[1],
                ),
                (
                    APPLICATION_SCALE_LABELS[2],
                    PreferenceCommand::ApplicationScale(APPLICATION_SCALE_STEPS[2]).encode(),
                    application_scale_percent == APPLICATION_SCALE_STEPS[2],
                ),
            ],
        );
        monitors::panel(
            text_size,
            background_selection_display(
                &current_background(&saved, workspace, false),
                "workspace-background",
            )
            .1,
        )
    } else {
        (
            GtkBox::new(Orientation::Vertical, 0),
            Rc::new(|| {}) as Rc<dyn Fn()>,
        )
    };
    let input_page = settings_page(
        "Keyboard & Input",
        "Pointer and scrolling choices are saved automatically.",
    );
    input_page.append(&setting_choice_row(
        "Scrolling speed",
        "Adjust wheel and touchpad scrolling. Changes apply immediately.",
        [
            (
                "Slow",
                PreferenceCommand::ScrollSpeed("slow").encode(),
                scroll_speed == "slow",
            ),
            (
                "Standard",
                PreferenceCommand::ScrollSpeed("standard").encode(),
                scroll_speed == "standard",
            ),
            (
                "Fast",
                PreferenceCommand::ScrollSpeed("fast").encode(),
                scroll_speed == "fast",
            ),
        ],
    ));
    input_page.append(&natural_scrolling_toggle_row(natural_scroll == "enabled"));
    if system {
        input_page.append(&idle_settings::hot_corners());
        input_page.append(&shortcuts::editor());
    }

    let workspace_page = settings_page("Workspace", "These choices apply only to this Workspace.");
    workspace_page.append(&rail_settings::controls(workspace));
    workspace_page.append(&setting_choice_row(
        "Window layout",
        "Tile every window across the full Workspace or allow floating windows.",
        [
            (
                LAYOUT_CHOICES[0].0,
                PreferenceCommand::Layout(workspace, LAYOUT_CHOICES[0].1).encode(),
                layout == LAYOUT_CHOICES[0].1,
            ),
            (
                LAYOUT_CHOICES[1].0,
                PreferenceCommand::Layout(workspace, LAYOUT_CHOICES[1].1).encode(),
                layout == LAYOUT_CHOICES[1].1,
            ),
        ],
    ));
    workspace_page.append(&setting_choice_row(
        "Focus behavior",
        "Focus a window when it is clicked or when the pointer enters it.",
        [
            (
                FOCUS_CHOICES[0].0,
                PreferenceCommand::Focus(workspace, FOCUS_CHOICES[0].1).encode(),
                focus == FOCUS_CHOICES[0].1,
            ),
            (
                FOCUS_CHOICES[1].0,
                PreferenceCommand::Focus(workspace, FOCUS_CHOICES[1].1).encode(),
                focus == FOCUS_CHOICES[1].1,
            ),
        ],
    ));
    workspace_page.append(&setting_choice_row(
        "New window placement",
        "Use available space with minimal overlap or cascade windows like cards.",
        [
            (
                PLACEMENT_CHOICES[0].0,
                PreferenceCommand::Placement(workspace, PLACEMENT_CHOICES[0].1).encode(),
                placement == PLACEMENT_CHOICES[0].1,
            ),
            (
                PLACEMENT_CHOICES[1].0,
                PreferenceCommand::Placement(workspace, PLACEMENT_CHOICES[1].1).encode(),
                placement == PLACEMENT_CHOICES[1].1,
            ),
        ],
    ));
    let notifications_page = settings_page(
        "Notifications",
        "Toasts appear without interrupting keyboard focus. Hover pauses dismissal.",
    );
    notifications_page.append(&setting_dropdown_row(
        "Toast location",
        "Choose the screen corner used for notification toasts.",
        [
            (
                "Top left",
                PreferenceCommand::NotificationLocation("top-left").encode(),
                notification_location == "top-left",
            ),
            (
                "Top right",
                PreferenceCommand::NotificationLocation("top-right").encode(),
                notification_location == "top-right",
            ),
            (
                "Bottom left",
                PreferenceCommand::NotificationLocation("bottom-left").encode(),
                notification_location == "bottom-left",
            ),
            (
                "Bottom right",
                PreferenceCommand::NotificationLocation("bottom-right").encode(),
                notification_location == "bottom-right",
            ),
        ],
    ));
    notifications_page.append(&setting_dropdown_row(
        "Toast duration",
        "Choose how long a toast remains when it is not being hovered.",
        [
            (
                "Short (3 seconds)",
                PreferenceCommand::NotificationDuration("short").encode(),
                notification_duration == "short",
            ),
            (
                "Standard (5 seconds)",
                PreferenceCommand::NotificationDuration("standard").encode(),
                notification_duration == "standard",
            ),
            (
                "Long (10 seconds)",
                PreferenceCommand::NotificationDuration("long").encode(),
                notification_duration == "long",
            ),
        ],
    ));
    let test_notification = Button::with_label("Show test notification");
    test_notification.add_css_class("outpost-test-action");
    test_notification.set_halign(Align::Start);
    test_notification.connect_clicked(move |button| {
        settings_command(
            button,
            format!("v1 test-notification {workspace}\n"),
            |_| {},
        );
    });
    notifications_page.append(&test_notification);
    let accessibility_page = settings_page(
        "Accessibility",
        "Display and motion preferences apply immediately to Outpost and supported applications.",
    );
    accessibility_page.append(&accessibility_toggle_row(
        "Reduced motion",
        "Remove nonessential panel and placement animations.",
        reduced_motion,
        PreferenceCommand::ReducedMotion,
    ));
    accessibility_page.append(&accessibility_toggle_row(
        "High contrast",
        "Strengthen boundaries and focus indicators across supported surfaces.",
        high_contrast,
        PreferenceCommand::HighContrast,
    ));
    let (audio_page, refresh_audio) = if !system {
        (
            GtkBox::new(Orientation::Vertical, 0),
            Rc::new(|| {}) as Rc<dyn Fn()>,
        )
    } else {
        audio_devices::page()
    };
    let (network_page, refresh_network) = if !system {
        (
            GtkBox::new(Orientation::Vertical, 0),
            Rc::new(|| {}) as Rc<dyn Fn()>,
        )
    } else {
        wired::page()
    };
    let (printers_page, refresh_printers) = if system {
        printers::page()
    } else {
        (
            GtkBox::new(Orientation::Vertical, 0),
            Rc::new(|| {}) as Rc<dyn Fn()>,
        )
    };
    let (power_page, refresh_power) = if !system {
        (
            GtkBox::new(Orientation::Vertical, 0),
            Rc::new(|| {}) as Rc<dyn Fn()>,
        )
    } else {
        let (page, show_battery) = battery_panel();
        let refresh = move || show_battery(&read_battery_state(Path::new(POWER_SUPPLIES)));
        (page, Rc::new(refresh) as Rc<dyn Fn()>)
    };
    if system {
        for page in [&audio_page, &network_page, &power_page] {
            page.add_css_class("outpost-settings-status");
        }
        let (profiles, refresh_profiles) = power_profiles::control();
        power_page.append(&profiles);
        power_page.append(&idle_settings::power_settings());
        power_page.connect_map(move |_| refresh_profiles());
    }
    let date_time_page = if system {
        date_time_settings_page()
    } else {
        GtkBox::new(Orientation::Vertical, 0)
    };
    let applications_page = applications_settings_page();
    let privacy_page = privacy_settings_page();
    let about_page = about_settings_page();
    if system {
        stack.add_named(&display_page, Some("display"));
        stack.add_named(&audio_page, Some("audio"));
        stack.add_named(&network_page, Some("network"));
        stack.add_named(&printers_page, Some("printers"));
        stack.add_named(&date_time_page, Some("date-time"));
        stack.add_named(&input_page, Some("input"));
        stack.add_named(&power_page, Some("power"));
        stack.add_named(&notifications_page, Some("notifications"));
        stack.add_named(&accessibility_page, Some("accessibility"));
        stack.add_named(&applications_page, Some("applications"));
        stack.add_named(&about_page, Some("about"));
    } else {
        stack.add_named(&appearance_page, Some("appearance"));
        stack.add_named(
            &workspace_background_page,
            Some("workspace-background-picker"),
        );
        stack.add_named(&workspace_page, Some("workspace"));
        stack.add_named(&privacy_page, Some("privacy"));
    }
    let saved_page = navigation_state
        .borrow()
        .get("page")
        .unwrap_or("")
        .to_owned();
    if system
        && system_settings::NAVIGATION
            .iter()
            .any(|(_, _, name)| *name == saved_page)
    {
        system_settings::ensure_page(&stack, &saved_page);
    }
    let initial_page = if stack.child_by_name(&saved_page).is_some() {
        saved_page.as_str()
    } else if system {
        "about"
    } else {
        "appearance"
    };
    stack.set_visible_child_name(initial_page);
    panel.connect_map({
        let navigator = settings_navigator.clone();
        move |_| {
            if let Some(page) = navigator.stack.visible_child_name() {
                navigator.restore_scroll(&page);
            }
        }
    });
    panel.connect_unmap({
        let navigator = settings_navigator.clone();
        move |_| {
            if let Some(page) = navigator.stack.visible_child_name() {
                let mut state = navigator.state.borrow_mut();
                state.set("page", &page);
                state.set(&format!("scroll-{page}"), navigator.adjustment.value());
                state.save();
            }
        }
    });

    let navigation_items = Rc::new(std::cell::RefCell::new(Vec::<(&'static str, Button)>::new()));
    let navigation_entries = if system {
        system_settings::NAVIGATION
    } else {
        &SETTINGS_NAVIGATION
    };
    for &(icon, title, page) in navigation_entries {
        let item = ui::nav_row(icon, title);
        if page == initial_page {
            item.add_css_class("active");
        }
        item.connect_clicked({
            let navigation_items = std::rc::Rc::clone(&navigation_items);
            let refresh_display = Rc::clone(&refresh_display);
            let refresh_audio = Rc::clone(&refresh_audio);
            let refresh_network = Rc::clone(&refresh_network);
            let refresh_printers = Rc::clone(&refresh_printers);
            let refresh_power = Rc::clone(&refresh_power);
            let settings_navigator = settings_navigator.clone();
            move |selected| {
                for (_, item) in navigation_items.borrow().iter() {
                    item.remove_css_class("active");
                }
                selected.add_css_class("active");
                if system {
                    system_settings::ensure_page(&settings_navigator.stack, page);
                }
                let display_was_visible =
                    settings_navigator.stack.visible_child_name().as_deref() == Some("display");
                settings_navigator.show(page);
                match page {
                    "display" if display_was_visible => refresh_display(),
                    "audio" => refresh_audio(),
                    "network" => refresh_network(),
                    "printers" => refresh_printers(),
                    "power" => refresh_power(),
                    _ => {}
                }
            }
        });
        navigation_items.borrow_mut().push((page, item.clone()));
        navigation.append(&item);
    }

    let navigation_viewport = ScrolledWindow::new();
    navigation_viewport.add_css_class("outpost-settings-scroll");
    navigation_viewport.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    navigation_viewport.set_min_content_width(180);
    navigation_viewport.set_max_content_width(180);
    navigation_viewport.set_hexpand(false);
    navigation_viewport.set_margin_bottom(28);
    navigation_viewport.set_child(Some(&navigation));
    body.append(&navigation_viewport);
    body.append(&Separator::new(Orientation::Vertical));
    let detail_viewport = ScrolledWindow::new();
    detail_viewport.add_css_class("outpost-settings-scroll");
    detail_viewport.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    detail_viewport.set_overlay_scrolling(false);
    detail_viewport.set_vadjustment(Some(&detail_adjustment));
    detail_viewport.set_hexpand(true);
    detail_viewport.set_vexpand(true);
    detail_viewport.set_child(Some(&stack));
    body.append(&detail_viewport);
    panel.append(&body);
    let select_page: SettingsSelector = {
        let navigation_items = Rc::clone(&navigation_items);
        let settings_navigator = settings_navigator.clone();
        Rc::new(move |page| {
            if !navigation_items
                .borrow()
                .iter()
                .any(|(name, _)| *name == page)
            {
                return;
            }
            for (name, item) in navigation_items.borrow().iter() {
                if *name == page {
                    item.add_css_class("active");
                } else {
                    item.remove_css_class("active");
                }
            }
            if system {
                system_settings::ensure_page(&settings_navigator.stack, page);
            }
            let display_was_visible =
                settings_navigator.stack.visible_child_name().as_deref() == Some("display");
            settings_navigator.show(page);
            match page {
                "display" if display_was_visible => refresh_display(),
                "audio" => refresh_audio(),
                "network" => refresh_network(),
                "printers" => refresh_printers(),
                "power" => refresh_power(),
                _ => {}
            }
        })
    };
    (panel, select_page)
}

fn settings_page(title: &str, detail: &str) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 14);
    page.set_hexpand(true);
    page.append(&ui::section_title(title));
    let detail = Label::new(Some(detail));
    detail.add_css_class("outpost-panel-subtitle");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    page.append(&detail);
    page
}

fn settings_action(label: &str) -> Button {
    let b = Button::with_label(label);
    b.add_css_class("outpost-setting-action");
    b
}

fn device_row(title: &str, detail: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.add_css_class("outpost-setting-row");
    let info = information_content(title, detail);
    info.set_hexpand(true);
    row.append(&info);
    // On its first display a list can keep the height of one line of text for a
    // row that needs two. The cause in GTK is unknown. Measure again once the
    // row has been laid out.
    row.connect_map(|row| {
        let frames = Cell::new(0);
        row.add_tick_callback(move |row, _| {
            frames.set(frames.get() + 1);
            if frames.get() < 3 {
                return glib::ControlFlow::Continue;
            }
            row.queue_resize();
            glib::ControlFlow::Break
        });
    });
    row
}

fn information_row(title: &str, detail: &str) -> GtkBox {
    let row = information_content(title, detail);
    row.add_css_class("outpost-setting-row");
    row
}

fn information_content(title: &str, detail: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Vertical, 2);
    let title = Label::new(Some(title));
    title.add_css_class("outpost-setting-title");
    title.set_halign(Align::Start);
    row.append(&title);
    let detail = Label::new(Some(detail));
    detail.add_css_class("outpost-setting-detail");
    // The whole width of the row, so a long text wraps late.
    detail.set_hexpand(true);
    detail.set_xalign(0.0);
    detail.set_wrap(true);
    detail.set_selectable(true);
    row.append(&detail);
    row
}

fn date_time_settings_page() -> GtkBox {
    let page = settings_page(
        "Date & Time",
        "Outpost follows the Rocky Linux system clock and local time zone.",
    );
    page.append(&date_panel());
    page.append(&information_row("Current date", &long_date_label()));
    let zone = fs::read_link("/etc/localtime")
        .ok()
        .and_then(|path| path.to_str().map(str::to_owned))
        .and_then(|path| path.split("zoneinfo/").nth(1).map(str::to_owned))
        .unwrap_or_else(|| "System default".to_owned());
    page.append(&information_row("Time zone", &zone));
    page.append(&information_row(
        "Clock management",
        "Automatic time synchronization and time-zone changes are managed by Rocky Linux. The rail clock updates without restarting Outpost.",
    ));
    page
}

fn applications_settings_page() -> GtkBox {
    let page = settings_page("Applications", "Applications integrated with Outpost.");
    page.append(&information_row(
        "Text and code",
        "Outpost Editor · Markdown, source code, configuration, and DSL documents",
    ));
    page.append(&information_row("Files", "Files (Nautilus)"));
    page.append(&information_row("Terminal", "Ptyxis"));
    page.append(&default_applications::section());
    page
}

fn privacy_settings_page() -> GtkBox {
    let page = settings_page(
        "Privacy",
        "Outpost exposes only implemented protections and does not imply unavailable portal controls.",
    );
    page.append(&information_row(
        "Workspace boundary",
        "Clipboard history and application processes are isolated to this Workspace context. Explicit shares are the only host-folder boundary crossing.",
    ));
    page.append(&information_row(
        "Camera, microphone, and screen",
        "Brokered device portals are deferred. Outpost does not present demonstration permission prompts as active protection.",
    ));
    page.append(&information_row(
        "Machine policy",
        "Root-owned policy may restrict Workspace capabilities. User settings cannot weaken those restrictions.",
    ));
    page
}

fn about_settings_page() -> GtkBox {
    let page = settings_page(
        "About Outpost",
        "An original native Wayland desktop and workspace environment for Rocky Linux 10.",
    );
    page.append(&information_row("Project", "Outpost"));
    page.append(&information_row(
        "Author and maintainer",
        OUTPOST_AUTHOR_MAINTAINER,
    ));
    page.append(&information_row("Version", env!("CARGO_PKG_VERSION")));
    page.append(&information_row(
        "Architecture",
        "Native Smithay Wayland compositor · GTK 4 shell and first-party applications · Rust 2024",
    ));
    page.append(&information_row(
        "Platform",
        &format!("Rocky Linux 10 · {}", std::env::consts::ARCH),
    ));
    page
}

thread_local! {
    static SETTINGS_LAST_ERROR: std::cell::RefCell<Option<(String, std::time::Instant)>> = const { std::cell::RefCell::new(None) };
}

fn report_settings_error(message: &str) {
    let show = SETTINGS_LAST_ERROR.with(|last| {
        let mut last = last.borrow_mut();
        if last
            .as_ref()
            .is_some_and(|(text, when)| text == message && when.elapsed() < Duration::from_secs(30))
        {
            return false;
        }
        *last = Some((message.to_owned(), std::time::Instant::now()));
        true
    });
    if show {
        let command = application_notification_command(
            4_293_000_000u32.saturating_add(std::process::id() % 1_000_000),
            "Settings",
            message,
        );
        // Use the compositor's existing toast renderer; socket waits never block GTK.
        std::thread::spawn(move || {
            if let Err(error) = send_command(&command) {
                eprintln!("Could not show settings notification: {error}");
            }
        });
    }
}

// Socket I/O never runs on GTK's event loop. Disable the affected control until
// acknowledgement, then update or restore its accepted value on the main thread.
fn settings_command(
    owner: &impl IsA<gtk::Widget>,
    command: String,
    done: impl FnOnce(bool) + 'static,
) {
    settings_work(
        owner,
        move || send_command(&command),
        move |result| done(result.is_ok()),
    );
}

/// Polls for the answers of worker threads. The timer runs only while a request waits.
struct AnswerPoll {
    waiting: Cell<usize>,
    /// Handles every answer that arrived and returns their number.
    poll: Box<dyn Fn() -> usize>,
}

impl AnswerPoll {
    fn new(poll: impl Fn() -> usize + 'static) -> Rc<Self> {
        Rc::new(Self {
            waiting: Cell::new(0),
            poll: Box::new(poll),
        })
    }

    /// Call this once for every worker thread that will answer.
    fn request(self: &Rc<Self>) {
        if self.first_waiting() {
            let poll = Rc::downgrade(self);
            glib::timeout_add_local(Duration::from_millis(25), move || {
                poll.upgrade()
                    .map_or(glib::ControlFlow::Break, |poll| poll.tick())
            });
        }
    }

    /// Counts one more request and tells whether it needs a new timer.
    fn first_waiting(&self) -> bool {
        self.waiting.replace(self.waiting.get() + 1) == 0
    }

    fn tick(&self) -> glib::ControlFlow {
        // An answer may make the next request, so the count is read after the poll.
        let answers = (self.poll)();
        self.waiting.set(self.waiting.get().saturating_sub(answers));
        if self.waiting.get() == 0 {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    }
}

fn settings_work<T: Send + 'static>(
    owner: &impl IsA<gtk::Widget>,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    done: impl FnOnce(Result<T, String>) + 'static,
) {
    let owner = owner.as_ref().downgrade();
    if let Some(widget) = owner.upgrade() {
        widget.set_sensitive(false);
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    let mut done = Some(done);
    glib::timeout_add_local(Duration::from_millis(10), move || {
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(_) => Err("The settings request could not finish.".into()),
        };
        if let Some(widget) = owner.upgrade() {
            widget.set_sensitive(true);
        }
        if let Err(error) = &result {
            report_settings_error(error);
        }
        done.take().unwrap()(result);
        glib::ControlFlow::Break
    });
}

fn setting_choice_row<const N: usize>(
    title: &str,
    detail: &str,
    choices: [(&str, String, bool); N],
) -> GtkBox {
    if choices
        .iter()
        .any(|(_, command, _)| managed_command(command))
    {
        return managed_row(
            title,
            detail,
            choices
                .iter()
                .find(|(_, _, active)| *active)
                .map(|c| c.0)
                .unwrap_or(""),
        );
    }
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("outpost-setting-row");
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title = Label::new(Some(title));
    title.add_css_class("outpost-card-title");
    title.set_halign(Align::Start);
    let detail = Label::new(Some(detail));
    detail.add_css_class("outpost-card-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    labels.append(&title);
    labels.append(&detail);
    row.append(&labels);
    let segmented = GtkBox::new(Orientation::Horizontal, 0);
    segmented.add_css_class("outpost-segmented");
    let accepted = Rc::new(Cell::new(
        choices
            .iter()
            .position(|(_, _, active)| *active)
            .unwrap_or(0),
    ));
    let buttons = Rc::new(std::cell::RefCell::new(Vec::<ToggleButton>::new()));
    for (index, (label, command, active)) in choices.into_iter().enumerate() {
        let button = ToggleButton::with_label(label);
        if let Some(first) = buttons.borrow().first() {
            button.set_group(Some(first));
        }
        button.set_active(active);
        let accepted = accepted.clone();
        let buttons_for_click = buttons.clone();
        let owner = row.clone();
        button.connect_clicked(move |_| {
            let accepted = accepted.clone();
            let buttons = buttons_for_click.clone();
            settings_command(&owner, command.clone(), move |ok| {
                if ok {
                    accepted.set(index);
                }
                for (i, button) in buttons.borrow().iter().enumerate() {
                    button.set_active(i == accepted.get());
                }
            });
        });
        buttons.borrow_mut().push(button.clone());
        segmented.append(&button);
    }
    segmented.set_valign(Align::Center);
    row.append(&segmented);
    row
}

fn setting_dropdown_row<const N: usize>(
    title: &str,
    detail: &str,
    choices: [(&'static str, String, bool); N],
) -> GtkBox {
    setting_dropdown_row_vec(title, detail, choices.into_iter().collect())
}

fn setting_dropdown_row_vec(
    title: &str,
    detail: &str,
    choices: Vec<(&str, String, bool)>,
) -> GtkBox {
    setting_dropdown_row_with(title, detail, choices, send_command, || {})
}

/// `save` runs on a worker thread with the value of the chosen entry, `tried`
/// runs afterwards, also when it failed.
fn setting_dropdown_row_with(
    title: &str,
    detail: &str,
    choices: Vec<(&str, String, bool)>,
    save: impl Fn(&str) -> Result<(), String> + Clone + Send + 'static,
    tried: impl Fn() + Clone + 'static,
) -> GtkBox {
    assert!(!choices.is_empty(), "setting dropdown requires a choice");
    if choices
        .iter()
        .any(|(_, command, _)| managed_command(command))
    {
        return managed_row(
            title,
            detail,
            choices
                .iter()
                .find(|(_, _, active)| *active)
                .map(|c| c.0)
                .unwrap_or(""),
        );
    }
    let row = GtkBox::new(Orientation::Vertical, 4);
    row.add_css_class("outpost-setting-row");
    let heading = GtkBox::new(Orientation::Horizontal, 12);
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title_label = Label::new(Some(title));
    title_label.add_css_class("outpost-card-title");
    title_label.set_halign(Align::Start);
    let detail_label = Label::new(Some(detail));
    detail_label.add_css_class("outpost-card-detail");
    detail_label.set_halign(Align::Start);
    detail_label.set_wrap(true);
    labels.append(&title_label);
    labels.append(&detail_label);
    heading.append(&labels);

    let selected = choices
        .iter()
        .position(|(_, _, active)| *active)
        .unwrap_or(0);
    let selected_label = Label::new(Some(choices[selected].0));
    selected_label.set_hexpand(true);
    selected_label.set_halign(Align::Start);
    let arrow = Image::from_icon_name("pan-down-symbolic");
    let button_content = GtkBox::new(Orientation::Horizontal, 8);
    button_content.append(&selected_label);
    button_content.append(&arrow);
    let dropdown_button = gtk::MenuButton::new();
    dropdown_button.add_css_class("outpost-setting-dropdown");
    dropdown_button.set_child(Some(&button_content));
    dropdown_button.set_valign(Align::Center);
    dropdown_button.set_size_request(192, -1);
    heading.append(&dropdown_button);
    row.append(&heading);

    let options = GtkBox::new(Orientation::Vertical, 0);
    options.add_css_class("outpost-dropdown-options");
    options.set_size_request(192, -1);
    let popover = gtk::Popover::new();
    popover.add_css_class("outpost-setting-popover");
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    popover.set_position(PositionType::Bottom);
    // The installed applications can be more than the screen has room for.
    let scroller = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(outpost_tokens::STATUS_POPUP_MAX_HEIGHT)
        .child(&options)
        .build();
    popover.set_child(Some(&scroller));
    dropdown_button.set_popover(Some(&popover));

    let accepted = std::rc::Rc::new(Cell::new(selected));
    for (index, (label, value, _)) in choices.into_iter().enumerate() {
        let label = label.to_owned();
        let option = Button::with_label(&label);
        option.set_sensitive(!value.is_empty());
        option.add_css_class("outpost-dropdown-option");
        if index == selected {
            option.add_css_class("active");
        }
        let accepted = std::rc::Rc::clone(&accepted);
        let selected_label = selected_label.clone();
        // The button owns its options, a strong reference back would keep both.
        let owner = dropdown_button.downgrade();
        let (save, tried) = (save.clone(), tried.clone());
        option.connect_clicked(move |option| {
            let Some(owner) = owner.upgrade() else {
                return;
            };
            owner.popdown();
            if index == accepted.get() {
                return;
            }
            let accepted = accepted.clone();
            let selected_label = selected_label.clone();
            let selected_option = option.clone();
            let label = label.clone();
            let (save, tried, value) = (save.clone(), tried.clone(), value.clone());
            settings_work(
                &owner,
                move || save(&value),
                move |result| {
                    if result.is_ok() {
                        accepted.set(index);
                        selected_label.set_text(&label);
                        let options = selected_option.parent();
                        let mut option = options.and_then(|options| options.first_child());
                        while let Some(button) = option {
                            button.remove_css_class("active");
                            option = button.next_sibling();
                        }
                        selected_option.add_css_class("active");
                    }
                    tried();
                },
            );
        });
        options.append(&option);
    }
    row
}

fn refresh_background_catalogs(registry: &BackgroundItemRegistry) {
    for (grid, selected, other_selected) in registry.catalogs.borrow().iter() {
        let selected = selected.borrow().clone();
        let other_selected = other_selected.borrow().clone();
        let mut child = grid.first_child();
        while let Some(flow_child) = child {
            child = flow_child.next_sibling();
            let Some(item) = flow_child
                .first_child()
                .and_then(|widget| widget.downcast::<GtkBox>().ok())
            else {
                continue;
            };
            let selection = item.widget_name().to_string();
            if let Some(tile) = item
                .first_child()
                .and_then(|widget| widget.downcast::<Button>().ok())
            {
                if selection == selected {
                    tile.add_css_class("selected");
                } else {
                    tile.remove_css_class("selected");
                }
            }
            if let Some(remove) = item.first_child().and_then(|widget| widget.next_sibling()) {
                remove.set_visible(
                    selection.starts_with("imported:")
                        && selection != selected
                        && selection != other_selected,
                );
            }
        }
    }
    for summary in registry.summaries.borrow().iter() {
        let selection = summary.selected.borrow().clone();
        let (name, path) = background_selection_display(&selection, summary.target);
        summary.label.set_text(&name);
        summary.picture.set_filename(Some(path));
    }
}

fn current_background(saved: &str, workspace: usize, overview: bool) -> String {
    let value = if overview {
        scoped_preference(saved, 0, "overview-background")
    } else {
        scoped_preference(saved, workspace, "background")
            .or_else(|| scoped_preference(saved, 0, "workspace-background"))
    };
    value
        .or_else(|| {
            env::var(if overview {
                "OUTPOST_OVERVIEW_BACKGROUND"
            } else {
                "OUTPOST_WORKSPACE_BACKGROUND"
            })
            .ok()
        })
        .unwrap_or_else(|| if overview { "aurora-fold" } else { "default" }.to_owned())
}

fn background_selection_display(selection: &str, target: &str) -> (String, PathBuf) {
    let name = if selection == "default" {
        "Outpost Horizon".to_owned()
    } else if let Some(background) = outpost_tokens::background(selection) {
        background.name.to_owned()
    } else if let Some(imported) = selection.strip_prefix("imported:") {
        let short = imported
            .strip_prefix("background-")
            .and_then(|name| name.strip_suffix(".png"))
            .unwrap_or(imported);
        format!("Imported {}", &short[..short.len().min(8)])
    } else {
        "Outpost Horizon".to_owned()
    };
    let path = background_selection_path(selection, target).unwrap_or_else(|_| {
        background_selection_path("default", target).expect("default background path")
    });
    (name, path)
}

fn compact_background_row(
    title_text: &str,
    detail_text: &str,
    target: &'static str,
    selected: BackgroundSelection,
    registry: BackgroundItemRegistry,
    navigator: &SettingsNavigator,
    page: &'static str,
) -> GtkBox {
    if managed_command(&format!("v1 {target} default")) {
        return managed_row(title_text, detail_text, &selected.borrow());
    }
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("outpost-setting-row");
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title = Label::new(Some(title_text));
    title.add_css_class("outpost-setting-title");
    title.set_halign(Align::Start);
    labels.append(&title);
    let detail = Label::new(Some(detail_text));
    detail.add_css_class("outpost-setting-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    labels.append(&detail);
    row.append(&labels);

    let (name, path) = background_selection_display(&selected.borrow(), target);
    let button = Button::new();
    button.add_css_class("outpost-background-summary");
    let content = GtkBox::new(Orientation::Horizontal, 8);
    let preview = Picture::for_filename(path);
    preview.set_can_shrink(true);
    preview.set_keep_aspect_ratio(true);
    preview.set_size_request(96, 54);
    preview.set_can_target(false);
    content.append(&preview);
    let label = Label::new(Some(&name));
    label.set_width_chars(14);
    label.set_ellipsize(pango::EllipsizeMode::End);
    content.append(&label);
    content.append(&Image::from_icon_name("go-next-symbolic"));
    button.set_child(Some(&content));
    let navigator_for_click = navigator.clone();
    button.connect_clicked(move |_| {
        navigator_for_click.show(page);
    });
    row.append(&button);
    registry.summaries.borrow_mut().push(BackgroundSummary {
        picture: preview,
        label,
        selected,
        target,
    });
    row
}

fn append_background_tile(
    context: &BackgroundCatalogContext,
    selection: String,
    name: String,
    path: PathBuf,
    imported: bool,
) {
    let item = GtkBox::new(Orientation::Vertical, 4);
    item.set_widget_name(&selection);
    let tile = Button::new();
    tile.add_css_class("outpost-background-tile");
    let content = GtkBox::new(Orientation::Vertical, 6);
    let preview = background_preview::picture(path);
    preview.set_can_shrink(true);
    preview.set_keep_aspect_ratio(true);
    preview.set_size_request(144, 81);
    preview.set_can_target(false);
    content.append(&preview);
    let label = Label::new(Some(&name));
    label.set_ellipsize(pango::EllipsizeMode::End);
    content.append(&label);
    tile.set_child(Some(&content));
    let selection_for_click = selection.clone();
    let selected_for_click = Rc::clone(&context.selected);
    let registry_for_click = Rc::clone(&context.registry);
    let target = context.target;
    let grid = context.grid.clone();
    tile.connect_clicked(move |_| {
        let selected = selected_for_click.clone();
        let registry = registry_for_click.clone();
        let selection = selection_for_click.clone();
        settings_command(&grid, format!("v1 {target} {selection}\n"), move |ok| {
            if ok {
                *selected.borrow_mut() = selection;
                refresh_background_catalogs(&registry);
            }
        });
    });
    item.append(&tile);
    if imported {
        let remove = Button::with_label("Remove");
        remove.add_css_class("outpost-background-remove");
        let imported_name = selection.trim_start_matches("imported:").to_owned();
        let selection_for_remove = selection.clone();
        let selected_for_remove = Rc::clone(&context.selected);
        let other_selected_for_remove = Rc::clone(&context.other_selected);
        let registry_for_remove = Rc::clone(&context.registry);
        remove.connect_clicked(move |button| {
            if *selected_for_remove.borrow() == selection_for_remove
                || *other_selected_for_remove.borrow() == selection_for_remove
            {
                return;
            }
            let imported_name = imported_name.clone();
            let selection = selection_for_remove.clone();
            let registry = registry_for_remove.clone();
            settings_work(
                button,
                move || {
                    for path in [
                        outpost_tokens::background_library_dir().join(&imported_name),
                        outpost_tokens::background_cache_dir().join(&imported_name),
                    ] {
                        match fs::remove_file(path) {
                            Ok(()) => {}
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                            Err(error) => {
                                return Err(format!("Background could not be removed: {error}"));
                            }
                        }
                    }
                    Ok(())
                },
                move |result| {
                    if result.is_ok()
                        && let Some(items) = registry.items.borrow().get(&selection)
                    {
                        for item in items {
                            item.set_visible(false);
                        }
                    }
                },
            );
        });
        item.append(&remove);
    }
    context.grid.insert(&item, -1);
    context
        .registry
        .items
        .borrow_mut()
        .entry(selection)
        .or_default()
        .push(item);
}

fn background_import_row(
    workspace_grid: gtk::FlowBox,
    workspace_selected: BackgroundSelection,
    overview_selected: BackgroundSelection,
    registry: BackgroundItemRegistry,
) -> GtkBox {
    background_import_row_for(
        workspace_grid,
        workspace_selected,
        overview_selected,
        registry,
        "workspace-background",
    )
}

fn background_import_row_for(
    workspace_grid: gtk::FlowBox,
    workspace_selected: BackgroundSelection,
    overview_selected: BackgroundSelection,
    registry: BackgroundItemRegistry,
    target: &'static str,
) -> GtkBox {
    let row = GtkBox::new(Orientation::Vertical, 10);
    row.add_css_class("outpost-setting-row");
    let title = Label::new(Some("Import a background"));
    title.add_css_class("outpost-setting-title");
    title.set_halign(Align::Start);
    row.append(&title);
    let detail = Label::new(Some(
        "PNG, JPEG, and WebP images are copied into your Outpost background library.",
    ));
    detail.add_css_class("outpost-setting-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    row.append(&detail);
    let button = Button::with_label("Choose image…");
    button.add_css_class("outpost-setting-action");
    button.set_halign(Align::Start);
    {
        let workspace_grid = workspace_grid.clone();
        let workspace_selected = Rc::clone(&workspace_selected);
        let overview_selected = Rc::clone(&overview_selected);
        let registry = Rc::clone(&registry);
        button.connect_clicked(move |button| {
            let parent = button
                .root()
                .and_then(|root| root.downcast::<gtk::Window>().ok());
            let dialog = gtk::FileChooserDialog::new(
                Some("Import Outpost Background"),
                parent.as_ref(),
                gtk::FileChooserAction::Open,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Import", gtk::ResponseType::Accept),
                ],
            );
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("PNG, JPEG, or WebP images"));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/webp");
            dialog.add_filter(&filter);
            let workspace_grid = workspace_grid.clone();
            let workspace_selected = Rc::clone(&workspace_selected);
            let overview_selected = Rc::clone(&overview_selected);
            let registry = Rc::clone(&registry);
            dialog.run_async(move |dialog, response| {
                if response == gtk::ResponseType::Accept
                    && let Some(path) = dialog.file().and_then(|file| file.path())
                {
                    let selected = workspace_selected.clone();
                    let other = overview_selected.clone();
                    let registry = registry.clone();
                    let grid = workspace_grid.clone();
                    settings_work(
                        &workspace_grid,
                        move || {
                            let selection = imported_background_selection(&path)?;
                            send_command(&format!("v1 {target} {selection}\n"))?;
                            Ok(selection)
                        },
                        move |result| {
                            if let Ok(selection) = result {
                                if !registry.items.borrow().contains_key(&selection) {
                                    let imported_name = selection.trim_start_matches("imported:");
                                    let path = outpost_tokens::background_library_dir()
                                        .join(imported_name);
                                    append_background_tile(
                                        &BackgroundCatalogContext {
                                            grid,
                                            target,
                                            selected: selected.clone(),
                                            other_selected: other,
                                            registry: registry.clone(),
                                        },
                                        selection.clone(),
                                        "Imported image".into(),
                                        path,
                                        true,
                                    );
                                }
                                *selected.borrow_mut() = selection;
                                refresh_background_catalogs(&registry);
                            }
                        },
                    );
                }
                dialog.close();
            });
            dialog.present();
        });
    }
    row.append(&button);
    row
}

fn background_selection_path(selection: &str, target: &str) -> Result<PathBuf, String> {
    let bundled = PathBuf::from(
        env::var_os("OUTPOST_BUNDLED_BACKGROUND_DIR")
            .unwrap_or_else(|| "/usr/share/outpost/backgrounds".into()),
    );
    let path = if selection == "default" {
        bundled.join(if target == "workspace" {
            "workspace-wallpaper.png"
        } else {
            "summary-wallpaper.png"
        })
    } else if let Some(name) = selection.strip_prefix("imported:") {
        if !outpost_tokens::valid_imported_background_name(name) {
            return Err("The selected background is not valid.".to_owned());
        }
        outpost_tokens::background_library_dir().join(name)
    } else if outpost_tokens::background(selection).is_some() {
        bundled.join(format!("{selection}.png"))
    } else {
        return Err("The selected background is unavailable.".to_owned());
    };
    Ok(path)
}

fn background_catalog_row(
    title_text: &str,
    detail_text: &str,
    target: &'static str,
    selected: BackgroundSelection,
    other_selected: BackgroundSelection,
    registry: BackgroundItemRegistry,
) -> (GtkBox, gtk::FlowBox) {
    let row = GtkBox::new(Orientation::Vertical, 10);
    row.add_css_class("outpost-setting-row");
    let title = Label::new(Some(title_text));
    title.add_css_class("outpost-setting-title");
    title.set_halign(Align::Start);
    row.append(&title);
    let detail = Label::new(Some(detail_text));
    detail.add_css_class("outpost-setting-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    row.append(&detail);
    let grid = gtk::FlowBox::new();
    grid.add_css_class("outpost-background-catalog");
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_min_children_per_line(2);
    grid.set_max_children_per_line(3);
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    let bundled = PathBuf::from(
        env::var_os("OUTPOST_BUNDLED_BACKGROUND_DIR")
            .unwrap_or_else(|| "/usr/share/outpost/backgrounds".into()),
    );
    let mut choices = Vec::new();
    if target != "workspace-background" {
        choices.push((
            "default".to_owned(),
            "Outpost Horizon".to_owned(),
            bundled.join("summary-wallpaper.png"),
            false,
        ));
    }
    choices.extend(
        outpost_tokens::BACKGROUNDS
            .iter()
            .filter(|background| {
                // Overview already exposes this image under its legacy default value.
                target == "workspace-background" || background.id != "summary-wallpaper"
            })
            .map(|background| {
                (
                    background.id.to_owned(),
                    background.name.to_owned(),
                    bundled.join(format!("{}.png", background.id)),
                    false,
                )
            }),
    );
    choices.sort_by_key(|(id, _, _, _)| id != "aurora-fold");
    if let Ok(entries) = fs::read_dir(outpost_tokens::background_library_dir()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && outpost_tokens::valid_imported_background_name(&name)
            {
                let short = name
                    .strip_prefix("background-")
                    .and_then(|name| name.strip_suffix(".png"))
                    .unwrap_or(&name);
                choices.push((
                    format!("imported:{name}"),
                    format!("Imported {}", &short[..short.len().min(8)]),
                    entry.path(),
                    true,
                ));
            }
        }
    }
    let context = BackgroundCatalogContext {
        grid: grid.clone(),
        target,
        selected: Rc::clone(&selected),
        other_selected: Rc::clone(&other_selected),
        registry: Rc::clone(&registry),
    };
    for (selection, name, path, imported) in choices {
        append_background_tile(&context, selection, name, path, imported);
    }
    row.append(&grid);
    registry.catalogs.borrow_mut().push((
        grid.clone(),
        Rc::clone(&selected),
        Rc::clone(&other_selected),
    ));
    refresh_background_catalogs(&registry);
    (row, grid)
}

fn natural_scrolling_toggle_row(enabled: bool) -> GtkBox {
    if managed_command("v1 natural-scroll enabled") {
        return managed_row(
            "Natural scrolling",
            "Move content in the same direction as your fingers.",
            if enabled { "Enabled" } else { "Disabled" },
        );
    }
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("outpost-setting-row");
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title = Label::new(Some("Natural scrolling"));
    title.add_css_class("outpost-card-title");
    title.set_halign(Align::Start);
    let detail = Label::new(Some("Move content in the same direction as your fingers."));
    detail.add_css_class("outpost-card-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    labels.append(&title);
    labels.append(&detail);
    row.append(&labels);

    let toggle = Switch::new();
    toggle.set_valign(Align::Center);
    toggle.set_active(enabled);
    toggle.set_tooltip_text(Some("Toggle natural scrolling"));
    let accepted = std::rc::Rc::new(Cell::new(enabled));
    let syncing = std::rc::Rc::new(Cell::new(false));
    toggle.connect_active_notify({
        let accepted = std::rc::Rc::clone(&accepted);
        let syncing = std::rc::Rc::clone(&syncing);
        move |toggle| {
            if syncing.get() {
                return;
            }
            let enabled = toggle.is_active();
            let accepted = accepted.clone();
            let syncing = syncing.clone();
            let control = toggle.clone();
            settings_command(
                toggle,
                PreferenceCommand::NaturalScroll(enabled).encode(),
                move |ok| {
                    if ok {
                        accepted.set(enabled);
                    } else {
                        syncing.set(true);
                        control.set_active(accepted.get());
                        syncing.set(false);
                    }
                },
            );
        }
    });
    row.append(&toggle);
    row
}

fn accessibility_toggle_row(
    title: &str,
    detail: &str,
    enabled: bool,
    command: fn(bool) -> PreferenceCommand,
) -> GtkBox {
    if managed_command(&command(enabled).encode()) {
        return managed_row(title, detail, if enabled { "Enabled" } else { "Disabled" });
    }
    let row = GtkBox::new(Orientation::Horizontal, 12);
    row.add_css_class("outpost-setting-row");
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title = Label::new(Some(title));
    title.add_css_class("outpost-card-title");
    title.set_halign(Align::Start);
    let detail = Label::new(Some(detail));
    detail.add_css_class("outpost-card-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    labels.append(&title);
    labels.append(&detail);
    row.append(&labels);

    let toggle = Switch::new();
    toggle.set_valign(Align::Center);
    toggle.set_active(enabled);
    let accepted = Rc::new(Cell::new(enabled));
    let syncing = Rc::new(Cell::new(false));
    toggle.connect_active_notify({
        let accepted = Rc::clone(&accepted);
        let syncing = Rc::clone(&syncing);
        move |toggle| {
            if syncing.get() {
                return;
            }
            let enabled = toggle.is_active();
            let accepted = accepted.clone();
            let syncing = syncing.clone();
            let control = toggle.clone();
            settings_command(toggle, command(enabled).encode(), move |ok| {
                if ok {
                    accepted.set(enabled);
                } else {
                    syncing.set(true);
                    control.set_active(accepted.get());
                    syncing.set(false);
                }
            });
        }
    });
    row.append(&toggle);
    row
}

fn run_system_command(arguments: &[&str], callback: impl FnOnce(Result<String, String>) + 'static) {
    let arguments = arguments.iter().map(OsStr::new).collect::<Vec<_>>();
    let flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE;
    let process = match gio::Subprocess::newv(&arguments, flags) {
        Ok(process) => process,
        Err(error) => {
            callback(Err(error.to_string()));
            return;
        }
    };
    let completed = Rc::new(Cell::new(false));
    glib::timeout_add_local_once(Duration::from_secs(3), {
        let completed = completed.clone();
        let process = process.clone();
        move || {
            if !completed.get() {
                process.force_exit();
            }
        }
    });
    let process_for_result = process.clone();
    process.communicate_utf8_async(None, None::<&gio::Cancellable>, move |result| {
        completed.set(true);
        match result {
            Ok((stdout, _stderr)) if process_for_result.is_successful() => {
                callback(Ok(
                    stdout.map_or_else(String::new, |value| value.to_string())
                ));
            }
            Ok((_, stderr)) => callback(Err(stderr
                .map_or_else(
                    || "The system service returned an error.".to_owned(),
                    |value| value.to_string(),
                )
                .trim()
                .to_owned())),
            Err(error) => callback(Err(error.to_string())),
        }
    });
}

fn watch_audio_icon(button: &Button) {
    let weak = button.downgrade();
    let update: Rc<dyn Fn(&str)> = Rc::new(move |output| {
        let Some(button) = weak.upgrade() else {
            return;
        };
        if let Some(state) = parse_audio_state(output) {
            if let Some(image) = button.child().and_downcast::<Image>() {
                image.set_icon_name(Some(state.icon_name()));
            }
            button.set_tooltip_text(Some(&format!(
                "Audio · {}%{}",
                state.percent,
                if state.muted { " · Muted" } else { "" }
            )));
        }
    });
    let file = gio::File::for_path(outpost_tokens::runtime_path("outpost-audio-state"));
    if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>) {
        let update = update.clone();
        let keep_alive = monitor.clone();
        monitor.connect_changed(move |_, _, _, _| {
            let _ = &keep_alive;
            if let Ok(state) =
                fs::read_to_string(outpost_tokens::runtime_path("outpost-audio-state"))
            {
                update(&state);
            }
        });
    }
    let weak = button.downgrade();
    let busy = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let Some(button) = weak.upgrade() else {
            return;
        };
        if !button.is_mapped() || busy.replace(true) {
            return;
        }
        let update = update.clone();
        let busy = busy.clone();
        run_system_command(
            &["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"],
            move |result| {
                busy.set(false);
                if let Ok(output) = result {
                    update(&output);
                }
            },
        );
    });
    let on_map = refresh.clone();
    button.connect_map(move |_| on_map());
    // External mixers may change the sink too. Bound reads and never overlap them.
    let weak = button.downgrade();
    glib::timeout_add_seconds_local(5, move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        refresh();
        glib::ControlFlow::Continue
    });
}

fn audio_panel() -> (GtkBox, Rc<dyn Fn()>) {
    audio_panel_with_devices(None)
}

fn audio_panel_with_devices(devices: Option<&GtkBox>) -> (GtkBox, Rc<dyn Fn()>) {
    // Keep the default sink stable from the first slider event through readback.
    let standalone = devices.is_none();
    let devices = devices.map(|group| group.downgrade());
    let allow_switch = move |enabled| {
        if let Some(group) = devices.as_ref().and_then(|weak| weak.upgrade()) {
            group.set_sensitive(enabled);
        }
    };
    let panel = ui::small_panel("Audio", "Output volume");
    let value = Label::new(Some("Checking…"));
    value.add_css_class("outpost-status-value");
    value.set_halign(Align::Start);
    value.set_wrap(true);
    panel.append(&value);
    let volume = GtkScale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
    volume.set_draw_value(false);
    volume.set_sensitive(false);
    volume.set_hexpand(true);
    panel.append(&volume);
    let mute = Button::with_label("Mute");
    mute.add_css_class("outpost-status-action");
    mute.set_sensitive(false);
    panel.append(&mute);
    let syncing = Rc::new(Cell::new(false));
    let busy = Rc::new(Cell::new(false));
    let accepted = Rc::new(Cell::new(0u8));
    let debounce = Rc::new(std::cell::RefCell::new(None::<glib::SourceId>));
    let refresh: Rc<dyn Fn()> = Rc::new({
        let debounce = debounce.clone();
        let allow_switch = allow_switch.clone();
        let value = value.clone();
        let volume = volume.clone();
        let mute = mute.clone();
        let syncing = syncing.clone();
        let busy = busy.clone();
        let accepted = accepted.clone();
        move || {
            if debounce.borrow().is_some() || busy.replace(true) {
                return;
            }
            allow_switch(false);
            let allow_switch = allow_switch.clone();
            volume.set_sensitive(false);
            mute.set_sensitive(false);
            run_system_command(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"], {
                let value = value.clone();
                let volume = volume.clone();
                let mute = mute.clone();
                let syncing = syncing.clone();
                let busy = busy.clone();
                let accepted = accepted.clone();
                move |result| {
                    busy.set(false);
                    allow_switch(true);
                    match result.ok().and_then(|output| parse_audio_state(&output)) {
                        Some(state) => {
                            accepted.set(state.percent);
                            syncing.set(true);
                            volume.set_range(0.0, f64::from(state.percent.max(100)));
                            volume.set_value(f64::from(state.percent));
                            syncing.set(false);
                            volume.set_sensitive(true);
                            mute.set_sensitive(true);
                            mute.set_label(if state.muted { "Unmute" } else { "Mute" });
                            value.set_text(&format!(
                                "{}%{}",
                                state.percent,
                                if state.muted { " · Muted" } else { "" }
                            ));
                        }
                        None => value.set_text("Audio service unavailable"),
                    }
                }
            });
        }
    });
    // Coalesce slider motion; only the last position after a short quiet interval
    // reaches PipeWire. Never launch one process for every pointer event.
    volume.connect_value_changed({
        let allow_switch = allow_switch.clone();
        let syncing = syncing.clone();
        let value = value.clone();
        let mute = mute.clone();
        let refresh = refresh.clone();
        let busy = busy.clone();
        move |slider| {
            if syncing.get() {
                return;
            }
            if let Some(timer) = debounce.borrow_mut().take() {
                timer.remove();
            }
            let percent = slider.value().round() as u8;
            value.set_text(&format!("{percent}%"));
            let slider = slider.downgrade();
            let value = value.clone();
            let mute = mute.clone();
            let refresh = refresh.clone();
            let busy = busy.clone();
            allow_switch(false);
            let allow_switch = allow_switch.clone();
            let pending = debounce.clone();
            let accepted = accepted.clone();
            let syncing = syncing.clone();
            mute.set_sensitive(false);
            *debounce.borrow_mut() = Some(glib::timeout_add_local_once(
                Duration::from_millis(150),
                move || {
                    pending.borrow_mut().take();
                    let Some(slider) = slider.upgrade() else {
                        return;
                    };
                    if busy.replace(true) {
                        refresh();
                        return;
                    }
                    slider.set_sensitive(false);
                    mute.set_sensitive(false);
                    run_system_command(
                        &[
                            "wpctl",
                            "set-volume",
                            "@DEFAULT_AUDIO_SINK@",
                            &format!("{percent}%"),
                        ],
                        move |result| {
                            busy.set(false);
                            match result {
                                Ok(_) => {
                                    issue_command("v1 audio-feedback\n");
                                    refresh();
                                }
                                Err(error) => {
                                    allow_switch(true);
                                    syncing.set(true);
                                    slider.set_value(f64::from(accepted.get()));
                                    syncing.set(false);
                                    value.set_text(&format!(
                                        "Volume could not be changed · {error}"
                                    ));
                                    slider.set_sensitive(true);
                                    mute.set_sensitive(true);
                                }
                            }
                        },
                    );
                },
            ));
        }
    });
    mute.connect_clicked({
        let refresh = refresh.clone();
        let value = value.clone();
        move |button| {
            if busy.replace(true) {
                return;
            }
            allow_switch(false);
            let allow_switch = allow_switch.clone();
            button.set_sensitive(false);
            volume.set_sensitive(false);
            let volume = volume.clone();
            let button = button.clone();
            let busy = busy.clone();
            let value = value.clone();
            let refresh = refresh.clone();
            run_system_command(
                &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
                move |result| {
                    busy.set(false);
                    match result {
                        Ok(_) => {
                            issue_command("v1 audio-feedback\n");
                            refresh();
                        }
                        Err(error) => {
                            allow_switch(true);
                            value.set_text(&format!("Mute could not be changed · {error}"));
                            volume.set_sensitive(true);
                            button.set_sensitive(true);
                        }
                    }
                },
            );
        }
    });
    // Global Settings refreshes from its parent after inventory or switch
    // completion. A child map during a switch must not read the old sink.
    if standalone {
        panel.connect_map({
            let refresh = refresh.clone();
            move |_| refresh()
        });
    }
    (panel, refresh)
}

fn clipboard_panel(workspace: usize) -> (GtkBox, GtkBox) {
    let panel = ui::small_panel("Clipboard", "Workspace clipboard history");
    panel.add_css_class("outpost-clipboard-panel");
    let history = GtkBox::new(Orientation::Vertical, 0);
    history.add_css_class("outpost-clipboard-history");
    refresh_clipboard_history(workspace, &history);
    let viewport = ScrolledWindow::new();
    viewport.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    viewport.set_min_content_height(44);
    viewport.set_max_content_height(220);
    viewport.set_propagate_natural_height(true);
    viewport.set_child(Some(&history));
    panel.append(&viewport);

    let clear = Button::with_label("Clear history");
    clear.add_css_class("outpost-status-action");
    clear.add_css_class("outpost-status-secondary");
    clear.set_halign(Align::End);
    let history_for_clear = history.clone();
    clear.connect_clicked(move |_| {
        if issue_command(&format!("v1 clipboard-clear {workspace}\n")) {
            refresh_clipboard_history(workspace, &history_for_clear);
        }
    });
    panel.append(&clear);
    (panel, history)
}

fn refresh_clipboard_history(workspace: usize, history: &GtkBox) {
    while let Some(child) = history.first_child() {
        history.remove(&child);
    }
    let response = request_command(&format!("v1 clipboard-history {workspace}\n"));
    match response {
        Ok(lines) if lines.is_empty() => {
            let empty = Label::new(Some("No clipboard history yet."));
            empty.add_css_class("outpost-panel-subtitle");
            empty.set_halign(Align::Start);
            history.append(&empty);
        }
        Ok(lines) => {
            for line in lines {
                let fields = line.split('\t').collect::<Vec<_>>();
                let [id, active, kind, bytes, mime_type, preview] = fields.as_slice() else {
                    continue;
                };
                let entry = GtkBox::new(Orientation::Horizontal, 4);
                entry.add_css_class("outpost-clipboard-entry-row");
                let button = Button::new();
                button.add_css_class("outpost-clipboard-entry");
                button.set_hexpand(true);
                button.set_halign(Align::Fill);
                if *active == "1" {
                    button.add_css_class("active");
                }
                let row = GtkBox::new(Orientation::Horizontal, 8);
                row.set_margin_start(6);
                row.set_margin_end(6);
                if *kind == "image" {
                    let thumbnail = request_clipboard_image(workspace, id)
                        .and_then(|bytes| {
                            let bytes = glib::Bytes::from_owned(bytes);
                            gdk::Texture::from_bytes(&bytes).map_err(|error| error.to_string())
                        })
                        .map(|texture| {
                            let picture = gtk::Picture::for_paintable(&texture);
                            picture.set_size_request(28, 28);
                            picture.set_can_shrink(true);
                            picture.add_css_class("outpost-clipboard-thumbnail");
                            picture.upcast::<gtk::Widget>()
                        })
                        .unwrap_or_else(|_| {
                            let image = Image::from_icon_name("image-x-generic-symbolic");
                            image.set_pixel_size(24);
                            image.add_css_class("outpost-clipboard-thumbnail");
                            image.upcast::<gtk::Widget>()
                        });
                    row.append(&thumbnail);
                } else if *active == "1" {
                    let marker = Image::from_icon_name("object-select-symbolic");
                    marker.set_pixel_size(14);
                    marker.add_css_class("outpost-clipboard-check");
                    row.append(&marker);
                } else {
                    let marker = GtkBox::new(Orientation::Horizontal, 0);
                    marker.set_size_request(16, -1);
                    row.append(&marker);
                }
                let content = GtkBox::new(Orientation::Vertical, 2);
                content.set_hexpand(true);
                let title = Label::new(Some(&ellipsize_clipboard_preview(
                    &decode_hex_preview(preview),
                    52,
                )));
                title.add_css_class("outpost-clipboard-title");
                title.set_halign(Align::Start);
                title.set_xalign(0.0);
                title.set_max_width_chars(36);
                title.set_ellipsize(pango::EllipsizeMode::End);
                let mime_type = decode_hex_preview(mime_type);
                let detail = if *kind == "image" {
                    format!("{} image · {}", image_kind(&mime_type), format_bytes(bytes))
                } else {
                    format!("{} · {}", mime_type, format_bytes(bytes))
                };
                let detail = Label::new(Some(&detail));
                detail.add_css_class("outpost-clipboard-detail");
                detail.set_halign(Align::Start);
                detail.set_max_width_chars(36);
                detail.set_ellipsize(pango::EllipsizeMode::End);
                content.append(&title);
                content.append(&detail);
                row.append(&content);
                if *kind == "image" && *active == "1" {
                    let marker = Image::from_icon_name("object-select-symbolic");
                    marker.set_pixel_size(14);
                    marker.add_css_class("outpost-clipboard-check");
                    row.append(&marker);
                }
                button.set_child(Some(&row));
                let selection_id = (*id).to_owned();
                let history_for_select = history.clone();
                button.connect_clicked(move |_| {
                    if issue_command(&format!("v1 clipboard-select {workspace} {selection_id}\n")) {
                        refresh_clipboard_history(workspace, &history_for_select);
                    }
                });
                entry.append(&button);
                let delete = Button::from_icon_name("user-trash-symbolic");
                delete.add_css_class("outpost-clipboard-delete");
                delete.set_tooltip_text(Some("Delete this clipboard item"));
                delete.set_valign(Align::Center);
                let id = (*id).to_owned();
                let history_for_delete = history.clone();
                delete.connect_clicked(move |_| {
                    if issue_command(&format!("v1 clipboard-delete {workspace} {id}\n")) {
                        refresh_clipboard_history(workspace, &history_for_delete);
                    }
                });
                entry.append(&delete);
                history.append(&entry);
            }
        }
        Err(message) => {
            let error = Label::new(Some(&message));
            error.add_css_class("outpost-workflow-status");
            error.set_wrap(true);
            history.append(&error);
        }
    }
}

fn ellipsize_clipboard_preview(value: &str, limit: usize) -> String {
    let text = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= limit {
        return text;
    }
    let mut preview = text
        .chars()
        .take(limit.saturating_sub(1))
        .collect::<String>();
    preview.push('…');
    preview
}

fn image_kind(mime_type: &str) -> String {
    mime_type
        .strip_prefix("image/")
        .unwrap_or("image")
        .to_ascii_uppercase()
}

fn format_bytes(value: &str) -> String {
    let Ok(bytes) = value.parse::<u64>() else {
        return "Unknown size".into();
    };
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn decode_hex_preview(value: &str) -> String {
    if !value.len().is_multiple_of(2) {
        return "Clipboard item".into();
    }
    let bytes = (0..value.len())
        .step_by(2)
        .map(|offset| {
            value
                .get(offset..offset + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        })
        .collect::<Option<Vec<_>>>();
    bytes
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| "Clipboard item".to_owned())
}

fn decode_hex_bytes(value: &str) -> Result<Vec<u8>, String> {
    if !value.len().is_multiple_of(2) {
        return Err("Clipboard image data was invalid.".into());
    }
    (0..value.len())
        .step_by(2)
        .map(|offset| {
            value
                .get(offset..offset + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| "Clipboard image data was invalid.".to_owned())
        })
        .collect()
}

fn request_clipboard_image(workspace: usize, id: &str) -> Result<Vec<u8>, String> {
    let lines = request_command_with_limit(
        &format!("v1 clipboard-image {workspace} {id}\n"),
        20 * 1024 * 1024,
    )?;
    decode_hex_bytes(lines.first().map(String::as_str).unwrap_or_default())
}

fn wifi_panel() -> (GtkBox, Rc<dyn Fn()>) {
    wifi::panel()
}

const POWER_SUPPLIES: &str = "/sys/class/power_supply";

fn refresh_battery_icon(button: &Button, state: &Result<BatteryState, String>) {
    let (icon, tooltip) = match state {
        Ok(state) => (state.icon_name(), state.tooltip()),
        Err(_) => (
            "outpost-battery-missing-symbolic".into(),
            "Battery information unavailable".into(),
        ),
    };
    if let Some(image) = button.child().and_downcast::<Image>() {
        image.set_icon_name(Some(&icon));
    }
    button.set_tooltip_text(Some(&tooltip));
}

/// Keeps the icon and the panel up to date. Both show the same reading.
fn watch_battery(button: &Button, show_panel: ShowBattery) -> Rc<dyn Fn()> {
    let weak = button.downgrade();
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(button) = weak.upgrade() {
            let state = read_battery_state(Path::new(POWER_SUPPLIES));
            refresh_battery_icon(&button, &state);
            show_panel(&state);
        }
    });
    let again = Rc::clone(&refresh);
    button.connect_map(move |_| again());
    let hover = gtk::EventControllerMotion::new();
    let again = Rc::clone(&refresh);
    hover.connect_enter(move |_, _, _| again());
    button.add_controller(hover);
    let again = Rc::downgrade(&refresh);
    let weak = button.downgrade();
    glib::timeout_add_seconds_local(10, move || {
        let Some(button) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if button.is_mapped()
            && let Some(refresh) = again.upgrade()
        {
            refresh();
        }
        glib::ControlFlow::Continue
    });
    refresh
}

type ShowBattery = Rc<dyn Fn(&Result<BatteryState, String>)>;

fn battery_panel() -> (GtkBox, ShowBattery) {
    let panel = ui::small_panel("Battery", "Current power source");
    let value = Label::new(Some("Checking…"));
    value.add_css_class("outpost-status-value");
    value.set_halign(Align::Start);
    panel.append(&value);
    let detail = Label::new(Some("Reading power information"));
    detail.add_css_class("outpost-card-detail");
    detail.set_halign(Align::Start);
    detail.set_wrap(true);
    panel.append(&detail);
    let health = Label::new(None);
    health.add_css_class("outpost-card-detail");
    health.set_halign(Align::Start);
    health.set_wrap(true);
    panel.append(&health);
    let show: ShowBattery = Rc::new(move |state| {
        match state {
            Ok(state) => {
                value.set_text(&match state {
                    BatteryState::Present { percent, .. } => format!("{percent}%"),
                    BatteryState::NotPresent => "No battery".into(),
                });
                detail.set_text(&state.detail());
            }
            Err(_) => {
                value.set_text("Power state unavailable");
                detail.set_text("Linux power-supply information is unavailable");
            }
        }
        let text = state.as_ref().ok().and_then(BatteryState::health_text);
        health.set_visible(text.is_some());
        health.set_text(&text.unwrap_or_default());
    });
    show(&read_battery_state(Path::new(POWER_SUPPLIES)));
    (panel, show)
}

fn date_panel() -> GtkBox {
    let panel = ui::small_panel("Date and time", &long_date_label());
    let format = read_preferences()
        .ok()
        .and_then(|contents| clock_format_from_preferences(&contents))
        .or_else(|| {
            env::var("OUTPOST_CLOCK_FORMAT")
                .ok()
                .and_then(|value| ClockFormat::parse(&value))
        })
        .unwrap_or_default();
    panel.append(&setting_choice_row(
        "Time format",
        "How times appear in Outpost.",
        [
            (
                "12 hour",
                PreferenceCommand::ClockFormat("12-hour").encode(),
                format == ClockFormat::TwelveHour,
            ),
            (
                "24 hour",
                PreferenceCommand::ClockFormat("24-hour").encode(),
                format == ClockFormat::TwentyFourHour,
            ),
        ],
    ));
    let calendar = gtk::Calendar::new();
    calendar.set_size_request(244, -1);
    panel.append(&calendar);
    panel
}

fn long_date_label() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| now.format("%A, %B %-d").ok())
        .map_or_else(|| "Date and time".to_owned(), |value| value.to_string())
}

fn build_empty_state(application: &Application, workspace: usize) {
    let window = ApplicationWindow::builder()
        .application(application)
        .title(format!("Outpost Empty Workspace {workspace}"))
        .default_width(1200)
        .default_height(800)
        .decorated(false)
        .resizable(true)
        .build();
    let content = GtkBox::new(Orientation::Vertical, 0);
    content.add_css_class("outpost-empty");
    content.set_hexpand(true);
    content.set_vexpand(true);
    window.set_child(Some(&content));
    window.present();
}

fn format_rail_time(hour: i32, minute: i32, format: ClockFormat) -> String {
    match format {
        ClockFormat::TwentyFourHour => format!("{hour:02}:{minute:02}"),
        ClockFormat::TwelveHour => {
            let displayed_hour = match hour % 12 {
                0 => 12,
                value => value,
            };
            format!("{displayed_hour}:{minute:02}")
        }
    }
}

fn date_labels() -> (String, String, String) {
    let Ok(now) = glib::DateTime::now_local() else {
        return ("Day".to_owned(), "Date".to_owned(), "Time".to_owned());
    };
    let weekday = now
        .format("%a")
        .map_or_else(|_| "Day".to_owned(), |value| value.to_string());
    let date = now
        .format("%b %-d")
        .map_or_else(|_| "Date".to_owned(), |value| value.to_string());
    let format = read_preferences()
        .ok()
        .and_then(|contents| clock_format_from_preferences(&contents))
        .or_else(|| {
            env::var("OUTPOST_CLOCK_FORMAT")
                .ok()
                .and_then(|value| ClockFormat::parse(&value))
        })
        .unwrap_or_default();
    let time = format_rail_time(now.hour(), now.minute(), format);
    (weekday, date, time)
}

const MACHINE_POLICY_PATH: &str = "/etc/outpost/policy.conf";

/// What the IT policy of the computer allows. Without a policy file everything is.
fn capability_allowed(capability: outpost_platform::WorkspaceCapability) -> bool {
    match outpost_platform::load_machine_policy(Path::new(MACHINE_POLICY_PATH), 0) {
        Ok(policy) => policy.capability_allowed(capability),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

fn issue_command(command: &str) -> bool {
    if let Err(error) = send_command(command) {
        eprintln!("Outpost shell command failed: {error}");
        false
    } else {
        true
    }
}

fn request_command(command: &str) -> Result<Vec<String>, String> {
    request_command_with_limit(command, 16 * 1024)
}

fn request_command_with_limit(command: &str, limit: u64) -> Result<Vec<String>, String> {
    let mut stream = UnixStream::connect(outpost_tokens::runtime_path(CONTROL_SOCKET_FILE))
        .map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| error.to_string())?;
    stream
        .write_all(command.as_bytes())
        .map_err(|error| error.to_string())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|error| error.to_string())?;
    let mut response = String::new();
    stream
        .take(limit)
        .read_to_string(&mut response)
        .map_err(|error| error.to_string())?;
    let mut lines = response.lines();
    if lines.next() != Some("ok") {
        return Err(response
            .trim()
            .strip_prefix("error ")
            .unwrap_or("Outpost returned an invalid response.")
            .to_owned());
    }
    Ok(lines.map(str::to_owned).collect())
}

fn send_command(command: &str) -> Result<(), String> {
    let mut stream = UnixStream::connect(outpost_tokens::runtime_path(CONTROL_SOCKET_FILE))
        .map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(
            if command.starts_with("v1 workspace-create ") {
                15
            } else {
                2
            },
        )))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| error.to_string())?;
    stream
        .write_all(command.as_bytes())
        .map_err(|error| error.to_string())?;
    stream
        .shutdown(Shutdown::Write)
        .map_err(|error| error.to_string())?;
    let mut response = String::new();
    stream
        .take(512)
        .read_to_string(&mut response)
        .map_err(|error| error.to_string())?;
    parse_command_response(&response)
}

fn parse_command_response(response: &str) -> Result<(), String> {
    let response = response.trim();
    if response == "ok" {
        Ok(())
    } else if let Some(message) = response.strip_prefix("error ") {
        Err(message.to_owned())
    } else {
        Err("Outpost returned an invalid response.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        APPEARANCE_CHOICES, APPLICATION_SCALE_LABELS, APPLICATION_SCALE_STEPS, ClockFormat,
        FOCUS_CHOICES, FileClipboardOperation, LAYOUT_CHOICES, PLACEMENT_CHOICES,
        PreferenceCommand, RunningWindow, SETTINGS_NAVIGATION, appearance_from_label,
        application_notification_command, begin_file_open, bounded_utf8,
        clock_format_from_preferences, completion_directory, decode_hex_bytes, decode_hex_preview,
        ellipsize_clipboard_preview, file_drag_uri_list, file_operation_error_notification,
        finish_file_open, format_bytes, format_rail_time, image_kind,
        imported_background_selection_into, matching_path_suggestions, parse_command_response,
        parse_file_clipboard, parse_running_windows, ui, workspace_argument,
    };

    #[test]
    fn saved_background_choices_take_precedence_over_launch_environment() {
        let saved = "overview-background=graphite-current\nworkspace-background=ember-reach\nworkspace.1.background=aurora-fold\n";
        assert_eq!(
            super::current_background(saved, 0, true),
            "graphite-current"
        );
        assert_eq!(super::current_background(saved, 1, false), "aurora-fold");
        assert_eq!(super::current_background(saved, 2, false), "ember-reach");
        assert_eq!(outpost_tokens::BACKGROUNDS[0].id, "aurora-fold");
    }

    fn background_test_directory(label: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "outpost-background-test-{}-{}-{label}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn write_test_background(path: &std::path::Path, format: &str) -> bool {
        let pixbuf = gdk_pixbuf::Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, false, 8, 32, 18)
            .expect("test pixbuf");
        pixbuf.fill(0x164955ff);
        pixbuf.savev(path, format, &[]).is_ok()
    }

    #[test]
    fn background_imports_are_bounded_deduplicated_and_source_independent() {
        let mut supported_formats = 0;
        for format in ["png", "jpeg", "webp"] {
            let root = background_test_directory(format);
            let source = root.join(format!("source.{format}"));
            let library = root.join("library");
            let cache = root.join("cache");
            if !write_test_background(&source, format) {
                std::fs::remove_dir_all(root).unwrap();
                continue;
            }
            supported_formats += 1;
            let first = imported_background_selection_into(&source, &library, &cache).unwrap();
            let second = imported_background_selection_into(&source, &library, &cache).unwrap();
            assert_eq!(first, second);
            std::fs::remove_file(&source).unwrap();
            let name = first.strip_prefix("imported:").unwrap();
            assert!(library.join(name).is_file());
            assert!(cache.join(name).is_file());
            std::fs::remove_dir_all(root).unwrap();
        }
        assert!(supported_formats >= 2, "PNG and JPEG codecs are required");
    }

    #[test]
    fn background_import_rejects_links_corruption_and_oversized_sources() {
        use std::os::unix::fs::symlink;
        let root = background_test_directory("invalid");
        let library = root.join("library");
        let cache = root.join("cache");
        let valid = root.join("valid.png");
        assert!(write_test_background(&valid, "png"));
        let link = root.join("linked.png");
        symlink(&valid, &link).unwrap();
        assert!(imported_background_selection_into(&link, &library, &cache).is_err());
        let corrupt = root.join("corrupt.png");
        std::fs::write(&corrupt, b"not an image").unwrap();
        assert!(imported_background_selection_into(&corrupt, &library, &cache).is_err());
        let truncated = root.join("truncated.png");
        let bytes = std::fs::read(&valid).unwrap();
        std::fs::write(&truncated, &bytes[..bytes.len() / 2]).unwrap();
        assert!(imported_background_selection_into(&truncated, &library, &cache).is_err());
        let oversized = root.join("oversized.png");
        std::fs::File::create(&oversized)
            .unwrap()
            .set_len(super::MAX_BACKGROUND_SOURCE_BYTES + 1)
            .unwrap();
        assert!(imported_background_selection_into(&oversized, &library, &cache).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_open_debounce_blocks_only_the_same_gesture() {
        let opening = std::cell::Cell::new(false);
        assert!(begin_file_open(&opening));
        assert!(!begin_file_open(&opening));
        finish_file_open(&opening);
        assert!(begin_file_open(&opening));
    }

    #[test]
    fn application_notifications_use_bounded_versioned_commands() {
        assert_eq!(bounded_utf8("coffee ☕", 8), "coffee ");
        assert_eq!(
            application_notification_command(7, "Hello ☕", "Ready"),
            "v1 application-notification 7 48656c6c6f20e29895 5265616479\n"
        );
        assert!(
            application_notification_command(7, &"a".repeat(500), &"b".repeat(500)).len() < 800
        );
    }

    #[test]
    fn failed_file_copy_and_move_operations_prepare_visible_notifications() {
        let copy = file_operation_error_notification(
            1,
            &super::FileBrowserRequest::Copy("/home/outpost/notes.txt".into(), "/".into()),
            "Permission denied",
        )
        .expect("copy failure notification");
        assert!(copy.starts_with("v1 application-notification 4294000001 "));
        assert!(copy.contains("436f756c646ee280997420636f7079"));
        assert!(
            copy.contains("44657374696e6174696f6e3a202f20c2b7205065726d697373696f6e2064656e696564")
        );

        let moved = file_operation_error_notification(
            2,
            &super::FileBrowserRequest::Move("/home/outpost/src".into(), "/".into()),
            "Permission denied",
        )
        .expect("move failure notification");
        assert!(moved.contains("436f756c646ee2809974206d6f7665"));
        assert!(
            file_operation_error_notification(
                1,
                &super::FileBrowserRequest::List("/home/outpost".into()),
                "Permission denied",
            )
            .is_none()
        );
    }

    use outpost_tokens::Appearance;

    #[test]
    fn shell_preferences_resolve_only_the_current_workspace() {
        let stored = "theme=horizon\nappearance=dark\nworkspace.1.theme=aurora\nworkspace.2.appearance=light\n";
        assert_eq!(
            super::scoped_preference(stored, 1, "theme").as_deref(),
            Some("aurora")
        );
        assert_eq!(
            super::scoped_preference(stored, 2, "theme").as_deref(),
            Some("horizon")
        );
        assert_eq!(
            super::scoped_preference(stored, 1, "appearance").as_deref(),
            Some("dark")
        );
        assert_eq!(
            super::scoped_preference(stored, 2, "appearance").as_deref(),
            Some("light")
        );
        assert_eq!(
            super::scoped_preference(stored, 0, "theme").as_deref(),
            Some("horizon")
        );
    }

    #[test]
    fn workspace_settings_exclude_global_controls() {
        assert_eq!(
            SETTINGS_NAVIGATION[0],
            ("outpost-display-symbolic", "Appearance", "appearance")
        );
        assert_eq!(
            SETTINGS_NAVIGATION
                .iter()
                .map(|(_, _, page)| *page)
                .collect::<Vec<_>>(),
            outpost_tokens::WORKSPACE_SETTINGS_PAGES
        );
        assert!(
            SETTINGS_NAVIGATION
                .iter()
                .all(|(_, _, page)| !outpost_tokens::GLOBAL_SETTINGS_PAGES.contains(page))
        );
        assert!(
            !SETTINGS_NAVIGATION
                .iter()
                .any(|(_, title, _)| *title == "Screen Saver")
        );
        assert!(
            SETTINGS_NAVIGATION
                .iter()
                .any(|(_, title, _)| *title == "Workspace")
        );
    }

    #[test]
    fn shell_accepts_every_positive_workspace_number() {
        assert_eq!(workspace_argument(Some("1")), 1);
        assert_eq!(workspace_argument(Some("3")), 3);
        assert_eq!(workspace_argument(Some("100")), 100);
        assert_eq!(workspace_argument(Some("0")), 1);
        assert_eq!(workspace_argument(Some("invalid")), 1);
    }

    #[test]
    fn preference_controls_emit_the_versioned_shell_protocol() {
        assert_eq!(
            PreferenceCommand::Appearance("light").encode(),
            "v1 appearance light\n"
        );
        assert_eq!(
            PreferenceCommand::ScrollSpeed("slow").encode(),
            "v1 scroll-speed slow\n"
        );
        assert_eq!(
            PreferenceCommand::NaturalScroll(true).encode(),
            "v1 natural-scroll enabled\n"
        );
        assert_eq!(
            PreferenceCommand::NotificationLocation("bottom-left").encode(),
            "v1 notification-location bottom-left\n"
        );
        assert_eq!(
            PreferenceCommand::NotificationDuration("long").encode(),
            "v1 notification-duration long\n"
        );
        assert_eq!(
            PreferenceCommand::ClockFormat("12-hour").encode(),
            "v1 clock-format 12-hour\n"
        );
        assert_eq!(
            PreferenceCommand::Layout(2, "floating").encode(),
            "v1 layout 2 floating\n"
        );
        assert_eq!(
            PreferenceCommand::Focus(1, "pointer").encode(),
            "v1 focus 1 pointer\n"
        );
        assert_eq!(
            PreferenceCommand::Placement(2, "stacked").encode(),
            "v1 placement 2 stacked\n"
        );
        assert_eq!(
            PreferenceCommand::ApplicationScale(115).encode(),
            "v1 application-scale 115\n"
        );
        assert_eq!(
            PreferenceCommand::ReducedMotion(true).encode(),
            "v1 reduced-motion enabled\n"
        );
        assert_eq!(
            PreferenceCommand::HighContrast(false).encode(),
            "v1 high-contrast disabled\n"
        );
    }

    #[test]
    fn binary_preference_defaults_share_the_right_hand_position() {
        assert_eq!(APPEARANCE_CHOICES[1], ("Dark", "dark"));
        assert_eq!(LAYOUT_CHOICES[1], ("Floating", "floating"));
        assert_eq!(FOCUS_CHOICES[1], ("Pointer", "pointer"));
        assert_eq!(PLACEMENT_CHOICES[1], ("Efficient", "efficient"));
    }

    #[test]
    fn clock_formats_use_the_selected_hour_cycle_without_meridiem_labels() {
        assert_eq!(format_rail_time(0, 5, ClockFormat::TwelveHour), "12:05");
        assert_eq!(format_rail_time(9, 7, ClockFormat::TwelveHour), "9:07");
        assert_eq!(format_rail_time(12, 0, ClockFormat::TwelveHour), "12:00");
        assert_eq!(
            format_rail_time(23, 59, ClockFormat::TwentyFourHour),
            "23:59"
        );
        assert_eq!(
            clock_format_from_preferences("version=1\nclock-format=12-hour\n"),
            Some(ClockFormat::TwelveHour)
        );
    }

    #[test]
    fn application_scale_uses_the_three_named_density_presets() {
        assert_eq!(APPLICATION_SCALE_STEPS, [85, 100, 115]);
        assert_eq!(APPLICATION_SCALE_LABELS, ["Small", "Comfortable", "Large"]);
    }

    #[test]
    fn running_window_state_keeps_each_window_as_a_distinct_rail_item() {
        assert_eq!(
            parse_running_windows(
                "v2\n41\tfirefox\tfocused\tResearch\n42\tfirefox\tminimized\tDocumentation\n43\torg.gnome.Ptyxis\tvisible\tTerminal\n"
            ),
            vec![
                RunningWindow {
                    id: 41,
                    icon: "firefox".to_owned(),
                    title: "Research".to_owned(),
                    minimized: false,
                    focused: true,
                },
                RunningWindow {
                    id: 42,
                    icon: "firefox".to_owned(),
                    title: "Documentation".to_owned(),
                    minimized: true,
                    focused: false,
                },
                RunningWindow {
                    id: 43,
                    icon: "org.gnome.Ptyxis".to_owned(),
                    title: "Terminal".to_owned(),
                    minimized: false,
                    focused: false,
                },
            ]
        );
        assert!(parse_running_windows("v1\n41\tfirefox\tResearch\n").is_empty());
        assert!(parse_running_windows("v2\n41\tfirefox\thidden\tResearch\n").is_empty());
    }

    #[test]
    fn running_window_rail_order_survives_focus_title_and_minimize_changes() {
        let first = parse_running_windows(
            "v2\n41\tfirefox\tvisible\tBrowser\n42\tptyxis\tfocused\tTerminal\n",
        );
        let raised = parse_running_windows(
            "v2\n42\tptyxis\tminimized\tChanged title\n41\tfirefox\tfocused\tBrowser\n",
        );
        let ids =
            |entries: &[RunningWindow]| entries.iter().map(|entry| entry.id).collect::<Vec<_>>();
        assert_eq!(ids(&first), vec![41, 42]);
        assert_eq!(ids(&raised), ids(&first));
        assert!(raised[0].focused);
        assert!(raised[1].minimized);
        assert_eq!(raised[1].title, "Changed title");
        let opened = parse_running_windows(
            "v2\n43\teditor\tfocused\tEditor\n42\tptyxis\tvisible\tTerminal\n41\tfirefox\tvisible\tBrowser\n",
        );
        assert_eq!(ids(&opened), vec![41, 42, 43]);
        let closed = parse_running_windows(
            "v2\n43\teditor\tvisible\tEditor\n41\tfirefox\tfocused\tBrowser\n",
        );
        assert_eq!(ids(&closed), vec![41, 43]);
    }

    #[test]
    fn standard_desktop_color_scheme_selects_the_shell_palette() {
        assert_eq!(appearance_from_label("prefer-dark"), Appearance::Dark);
        assert_eq!(appearance_from_label("default"), Appearance::Light);
        assert_eq!(appearance_from_label("light"), Appearance::Light);
    }

    #[test]
    fn shell_response_distinguishes_success_failure_and_invalid_data() {
        assert_eq!(parse_command_response("ok\n"), Ok(()));
        assert_eq!(
            parse_command_response("error Browser could not be opened.\n"),
            Err("Browser could not be opened.".to_owned())
        );
        assert_eq!(
            parse_command_response("unexpected\n"),
            Err("Outpost returned an invalid response.".to_owned())
        );
    }

    #[test]
    fn rail_icons_are_embedded_svg_resources() {
        let icons = [
            include_str!("../resources/icons/scalable/actions/outpost-overview.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-power-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-applications-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-files-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-search-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-settings-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-audio-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-wifi-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-battery-symbolic.svg"),
        ];
        assert_eq!(icons.len(), 9);
        assert!(
            icons
                .iter()
                .all(|icon| icon.contains("viewBox=\"0 0 24 24\"")
                    && icon.contains("class=\"foreground\"")
                    && icon.contains("data-icon-system=\"precision-outline\""))
        );
    }

    #[test]
    fn precision_outline_icons_share_the_embedded_geometry_contract() {
        let icons = [
            include_str!("../resources/icons/scalable/actions/outpost-overview.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-power-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-applications-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-files-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-search-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-settings-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-audio-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-wifi-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-battery-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-clipboard-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-home-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-computer-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-trash-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-document-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-about-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-display-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-network-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-time-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-keyboard-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-workspace-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-notifications-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-accessibility-symbolic.svg"),
            include_str!("../resources/icons/scalable/actions/outpost-privacy-symbolic.svg"),
        ];
        assert_eq!(icons.len(), 23);
        assert!(icons.iter().all(|icon| {
            icon.contains("viewBox=\"0 0 24 24\"")
                && icon.contains("class=\"foreground\"")
                && icon.contains("data-icon-system=\"precision-outline\"")
        }));
        assert!(
            icons
                .iter()
                .filter(|icon| icon.contains("stroke-width="))
                .all(|icon| icon.contains("stroke-width=\"1.4\""))
        );
    }

    #[test]
    fn first_party_application_icons_share_the_outpost_family_contract() {
        let icons = [
            include_str!("../resources/icons/scalable/apps/outpost-browser.svg"),
            include_str!("../resources/icons/scalable/apps/outpost-terminal.svg"),
            include_str!("../resources/icons/scalable/apps/outpost-editor.svg"),
            include_str!("../resources/icons/scalable/apps/outpost-minesweeper.svg"),
            include_str!("../resources/icons/scalable/apps/outpost-solitaire.svg"),
        ];
        assert!(icons.iter().all(|icon| {
            icon.contains("viewBox=\"0 0 64 64\"")
                && icon.contains("data-icon-system=\"outpost-applications\"")
                && icon.contains("x=\"5\" y=\"5\" width=\"54\" height=\"54\" rx=\"14\"")
        }));
    }

    #[test]
    fn workspace_background_catalog_is_a_nested_page_with_import() {
        let complete_source = include_str!("main.rs");
        let source = complete_source
            .split_once("#[cfg(test)]\nmod tests {")
            .expect("test module follows the production implementation")
            .0;
        let summary = source
            .find("appearance_page.append(&compact_background_row(")
            .expect("Appearance contains the compact selected-background row");
        let nested_page = source
            .find("let workspace_background_page = settings_page(")
            .expect("Workspace backgrounds have a nested page");
        let catalog = source
            .find("workspace_background_page.append(&workspace_background_catalog);")
            .expect("the thumbnail catalog belongs to the nested page");
        let importer = source
            .find("workspace_background_page.append(&background_import_row(")
            .expect("the personal-image chooser belongs to the nested page");
        assert!(summary < nested_page && nested_page < catalog && catalog < importer);
        assert!(!source.contains("appearance_page.append(&workspace_background_catalog);"));
        assert!(source.contains("let button = Button::with_label(\"Choose image…\");"));
        assert!(source.contains("back.add_css_class(\"outpost-background-back\");"));
        assert!(source.contains("grid.set_homogeneous(true);"));
        assert!(source.contains("grid.set_min_children_per_line(2);"));
        assert!(source.contains("grid.set_max_children_per_line(3);"));
        assert!(
            !source.contains("target == \"workspace-background\" && !background.default_eligible")
        );
        assert!(source.contains("if target != \"workspace-background\""));
    }

    #[test]
    fn settings_stack_sizes_to_each_visible_page() {
        let source = include_str!("main.rs");
        let settings = source
            .split_once("let detail_adjustment = gtk::Adjustment::new")
            .expect("settings detail viewport exists")
            .1
            .split_once("let appearance_page = settings_page")
            .expect("settings stack precedes its pages")
            .0;
        assert!(settings.contains(
            "stack.set_vhomogeneous(false);
    stack.set_hhomogeneous(false);"
        ));
    }

    #[test]
    fn file_list_columns_are_sortable_resizable_and_reorderable() {
        let source = include_str!("main.rs");
        assert!(source.contains("file_view.set_reorderable(true);"));
        assert!(source.contains("column.set_resizable(true);"));
        assert!(source.contains("column.set_sorter(Some(&sorter));"));
        for title in ["Name", "Type", "Size", "Modified", "Last Accessed"] {
            assert!(source.contains(&format!("(\"{title}\", FileColumnValue::")));
        }
    }

    #[test]
    fn files_and_settings_use_outpost_precision_outline_icons() {
        assert!(
            SETTINGS_NAVIGATION
                .iter()
                .all(|(icon, _, _)| icon.starts_with("outpost-"))
        );
        let source = include_str!("main.rs");
        for icon in [
            "outpost-home-symbolic",
            "outpost-computer-symbolic",
            "outpost-trash-symbolic",
            "outpost-files-symbolic",
            "outpost-document-symbolic",
        ] {
            assert!(source.contains(icon));
        }
    }

    #[test]
    fn rail_panel_popovers_do_not_add_a_pointer_offset() {
        const {
            assert!(ui::PANEL_RAIL_OFFSET == 0);
            assert!(!ui::PANEL_AUTOHIDE);
        }
    }

    #[test]
    fn rail_panels_share_stable_crossfade_contract_without_close_controls() {
        assert_eq!(
            ui::PANEL_CONTRACT,
            ui::PanelContract {
                width: outpost_tokens::PANEL_WIDTH,
                height: outpost_tokens::PANEL_HEIGHT,
                transition_ms: 200,
                has_close_control: false,
                rail_adjacent: true,
                top_aligned: true,
                has_backdrop: false,
                max_output_percent: outpost_tokens::PANEL_OUTPUT_PERCENT,
                scrolls_vertically: true,
            }
        );
    }

    #[test]
    fn compact_status_controls_are_smaller_and_never_request_a_backdrop() {
        assert_eq!(
            ui::STATUS_CONTRACT,
            ui::StatusContract {
                target: 28,
                icon_size: 20,
                spacing: 2,
                has_backdrop: false,
                autohide: false,
            }
        );
        const {
            assert!(ui::STATUS_CONTRACT.target < outpost_tokens::CONTROL_TARGET);
            assert!(ui::STATUS_TRAY_WIDTH <= outpost_tokens::RAIL_WIDTH - 10);
            assert!(!ui::STATUS_CONTRACT.autohide);
        }
    }

    #[test]
    fn workspace_rail_ends_with_status_tray_then_clock_and_has_no_power_control() {
        let source = include_str!("main.rs")
            .split("#[cfg(test)]\nmod tests {")
            .next()
            .expect("production source");
        let tray = source
            .find("status_cluster.append(&status_tray);")
            .expect("status tray");
        let clock = source
            .find("status_cluster.append(date_button.widget());")
            .expect("clock");
        assert!(tray < clock);
        assert!(!source.contains("status_cluster.append(power_button.widget());"));
        assert!(!source.contains("fn power_panel()"));
    }

    #[test]
    fn clipboard_previews_decode_bounded_utf8_hex() {
        assert_eq!(decode_hex_preview("48656c6c6f"), "Hello");
        assert_eq!(decode_hex_preview("zz"), "Clipboard item");
        assert_eq!(decode_hex_preview("f09f"), "Clipboard item");
        assert_eq!(decode_hex_bytes("007fff").unwrap(), [0, 127, 255]);
        assert!(decode_hex_bytes("0").is_err());
        assert_eq!(
            ellipsize_clipboard_preview("one  two\nthree", 20),
            "one two three"
        );
        assert_eq!(ellipsize_clipboard_preview("abcdefgh", 5), "abcd…");
        assert_eq!(image_kind("image/png"), "PNG");
        assert_eq!(format_bytes("512"), "512 B");
        assert_eq!(format_bytes("1536"), "1.5 KiB");
    }

    #[test]
    fn standard_file_clipboards_preserve_copy_and_move_intent() {
        assert_eq!(
            parse_file_clipboard(
                "x-special/gnome-copied-files",
                b"cut\nfile:///tmp/hello%20world.txt\n",
            ),
            Some((
                FileClipboardOperation::Move,
                std::path::PathBuf::from("/tmp/hello world.txt"),
            ))
        );
        assert_eq!(
            parse_file_clipboard(
                "text/uri-list",
                b"# copied file\r\nfile:///tmp/report.txt\r\n"
            ),
            Some((
                FileClipboardOperation::Copy,
                std::path::PathBuf::from("/tmp/report.txt"),
            ))
        );
        assert_eq!(
            parse_file_clipboard("x-special/gnome-copied-files", b"unknown\nfile:///tmp/a\n"),
            None
        );
    }

    #[test]
    fn path_suggestions_exclude_exact_matches_and_remain_bounded() {
        let candidates = [
            "/home/outpost".to_owned(),
            "/home/outpost/Downloads".to_owned(),
            "/home/outpost/src".to_owned(),
            "/home/outpost/notes".to_owned(),
        ];
        assert_eq!(
            matching_path_suggestions("/home/outpost", &candidates, 2),
            [
                "/home/outpost/Downloads".to_owned(),
                "/home/outpost/src".to_owned(),
            ]
        );
        assert!(matching_path_suggestions("/tmp", &candidates, 6).is_empty());
    }

    #[test]
    fn path_suggestions_query_the_directory_being_completed() {
        let current = std::path::Path::new("/home/outpost");
        assert_eq!(
            completion_directory("/home/outpost/s", Some(current)),
            Some("/home/outpost".into())
        );
        assert_eq!(
            completion_directory("/home/outpost/src/", Some(current)),
            Some("/home/outpost/src".into())
        );
        assert_eq!(
            completion_directory("src/", Some(current)),
            Some("/home/outpost/src".into())
        );
    }

    #[test]
    fn file_drags_publish_a_standard_escaped_uri_list() {
        assert_eq!(
            file_drag_uri_list(std::path::Path::new("/home/outpost/My Notes.txt")),
            b"file:///home/outpost/My%20Notes.txt\r\n"
        );
    }

    #[test]
    fn answer_poll_ends_with_the_last_answer_and_starts_again() {
        let ready = std::rc::Rc::new(std::cell::Cell::new(0));
        let arrived = std::rc::Rc::clone(&ready);
        let poll = super::AnswerPoll::new(move || arrived.take());
        for _ in 0..2 {
            assert!(poll.first_waiting());
            assert!(!poll.first_waiting(), "one timer serves both requests");
            assert!(poll.tick().is_continue());
            ready.set(1);
            assert!(poll.tick().is_continue());
            ready.set(1);
            assert!(poll.tick().is_break());
        }
    }

    #[test]
    fn answer_poll_keeps_a_request_made_by_an_answer() {
        let poll = std::rc::Rc::new_cyclic(|poll: &std::rc::Weak<super::AnswerPoll>| {
            let poll = poll.clone();
            let follow_up = std::cell::Cell::new(true);
            super::AnswerPoll {
                waiting: std::cell::Cell::new(0),
                poll: Box::new(move || {
                    if follow_up.take() {
                        assert!(!poll.upgrade().unwrap().first_waiting());
                    }
                    1
                }),
            }
        });
        assert!(poll.first_waiting());
        assert!(poll.tick().is_continue());
        assert!(poll.tick().is_break());
    }
}

#[cfg(test)]
mod panel_tests;

#[cfg(test)]
mod configuration_tests {
    use super::*;
    #[test]
    #[ignore = "requires private GTK display and disposable administrator policy fixture"]
    fn enforced_values_have_managed_native_controls() {
        gtk::init().unwrap();
        assert_eq!(env::var("OUTPOST_CONFIG_TEST").as_deref(), Ok("1"));
        assert!(
            read_preferences()
                .unwrap()
                .contains("high-contrast=enabled")
        );
        let row = accessibility_toggle_row(
            "High contrast",
            "Test",
            true,
            PreferenceCommand::HighContrast,
        );
        let mut child = row.first_child();
        let mut managed = false;
        while let Some(widget) = child {
            assert!(!widget.is::<Switch>());
            if let Some(label) = widget.downcast_ref::<Label>() {
                managed |= label.text() == "Managed by your administrator";
            }
            child = widget.next_sibling();
        }
        assert!(managed);
        let row = setting_choice_row(
            "Scrolling",
            "Test",
            [
                ("Slow", "v1 scroll-speed slow".into(), true),
                ("Fast", "v1 scroll-speed fast".into(), false),
            ],
        );
        let mut child = row.first_child();
        let mut managed = false;
        while let Some(widget) = child {
            if let Some(label) = widget.downcast_ref::<Label>() {
                managed |= label.text() == "Managed by your administrator";
            }
            child = widget.next_sibling();
        }
        assert!(managed);
        assert!(!managed_command("v1 notification-location top-left"));
    }
}
