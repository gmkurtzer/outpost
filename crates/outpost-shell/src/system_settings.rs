//! Overview uses the same settings rows, navigation, and stylesheet as Workspace settings.
use super::*;

pub const NAVIGATION: &[(&str, &str, &str)] = &[
    ("outpost-about-symbolic", "About", "about"),
    (
        "outpost-display-symbolic",
        "Background",
        "overview-background",
    ),
    ("outpost-display-symbolic", "Display", "display"),
    ("outpost-audio-symbolic", "Audio", "audio"),
    ("outpost-network-symbolic", "Network", "network"),
    ("printer-symbolic", "Printers", "printers"),
    ("outpost-time-symbolic", "Date & Time", "date-time"),
    ("outpost-keyboard-symbolic", "Keyboard & Input", "input"),
    ("outpost-battery-symbolic", "Power", "power"),
    (
        "outpost-notifications-symbolic",
        "Notifications",
        "notifications",
    ),
    (
        "outpost-accessibility-symbolic",
        "Accessibility",
        "accessibility",
    ),
    ("outpost-privacy-symbolic", "Screen Saver", "screen-lock"),
    (
        "outpost-applications-symbolic",
        "Applications",
        "applications",
    ),
];

pub fn present(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Outpost Global Settings")
        .decorated(false)
        .build();
    window.add_css_class("outpost-system-settings-window");
    let css = gtk::CssProvider::new();
    css.load_from_data(".outpost-system-settings-window { background: transparent; }\n.outpost-system-settings-backdrop { background: transparent; }\n.outpost-system-settings-surface { border-radius: 12px; }");
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
    );
    let backdrop = GtkBox::new(Orientation::Vertical, 0);
    backdrop.add_css_class("outpost-system-settings-backdrop");
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);
    let surface = GtkBox::new(Orientation::Vertical, 0);
    surface.add_css_class("outpost-panel-surface");
    surface.add_css_class("outpost-system-settings-surface");
    surface.set_halign(Align::Center);
    surface.set_valign(Align::Center);
    let width = env::var("OUTPOST_SETTINGS_WIDTH")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(1120);
    let height = env::var("OUTPOST_SETTINGS_HEIGHT")
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(800);

    let (panel, select_page) = settings_panel_for(1, true);
    let request =
        gtk::gio::File::for_path(outpost_tokens::runtime_path("outpost-system-settings-page"));
    let select_requested: Rc<dyn Fn()> = Rc::new(move || {
        if let Ok(page) =
            fs::read_to_string(outpost_tokens::runtime_path("outpost-system-settings-page"))
        {
            select_page(page.trim());
        }
    });
    select_requested();
    if let Ok(monitor) =
        request.monitor_file(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
    {
        monitor.connect_changed(move |_, _, _, _| select_requested());
        window.connect_close_request(move |_| {
            monitor.cancel();
            glib::Propagation::Proceed
        });
    }
    panel.set_size_request(0, 0);
    panel.set_hexpand(true);
    panel.set_vexpand(true);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&panel));
    let close = ui::icon_button("window-close-symbolic", "Close settings");
    close.add_css_class("outpost-system-settings-close");
    close.set_size_request(32, 32);
    if let Some(image) = close.child().and_downcast::<gtk::Image>() {
        image.set_pixel_size(16);
    }
    close.set_halign(Align::End);
    close.set_valign(Align::Start);
    close.set_margin_top(12);
    close.set_margin_end(12);
    let weak = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close();
        }
    });
    overlay.add_overlay(&close);
    surface.append(&overlay);
    ui::resizable_surface(
        &surface,
        &overlay,
        0,
        "global-settings",
        false,
        (width, height),
    );
    let center = GtkBox::new(Orientation::Horizontal, 0);
    center.set_hexpand(true);
    center.set_vexpand(true);
    center.set_halign(Align::Center);
    center.set_valign(Align::Center);
    center.append(&surface);
    backdrop.append(&center);
    window.set_child(Some(&backdrop));
    let click = GestureClick::new();
    let weak = window.downgrade();
    let content = surface.clone();
    click.connect_released(move |_, _, x, y| {
        if let Some(w) = weak.upgrade() {
            let point = gtk::graphene::Point::new(x as f32, y as f32);
            if content
                .compute_bounds(&backdrop_widget(&w))
                .is_some_and(|bounds| !bounds.contains_point(&point))
            {
                w.close();
            }
        }
    });
    backdrop.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(w) = weak.upgrade() {
                w.close();
            }
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(keys);
    window.present();
}

fn backdrop_widget(window: &ApplicationWindow) -> gtk::Widget {
    window.child().unwrap()
}

const SAVERS: &[(&str, &str)] = &[
    ("orbit-garden", "Solar Journey"),
    ("outpost-drift", "Outpost Grid"),
    ("outpost-tide", "Outpost Tide"),
    ("outpost-aurora", "Outpost Aurora"),
    ("outpost-relay", "Outpost Relay"),
    ("ember-field", "Gravity Field"),
];

pub fn ensure_page(stack: &gtk::Stack, page: &str) {
    if stack.child_by_name(page).is_some() {
        return;
    }
    match page {
        "screen-lock" => {
            stack.add_named(&screen_lock_page(), Some(page));
        }
        "overview-background" => {
            stack.add_named(&background_page(), Some(page));
        }
        _ => {}
    }
}

fn timing_value(saved: &str, key: &str, environment: &str, locked: &str) -> Option<String> {
    if env::var(locked).as_deref() == Ok("yes") {
        env::var(environment).ok()
    } else {
        scoped_preference(saved, 0, key).or_else(|| env::var(environment).ok())
    }
}

pub fn screen_lock_page() -> GtkBox {
    let page = settings_page(
        "Screen Saver",
        "Choose an idle scene and when your session requires unlocking.",
    );
    let saved = fs::read_to_string(preferences_path()).unwrap_or_default();
    let current = scoped_preference(&saved, 0, "screensaver").unwrap_or_else(|| {
        env::var("OUTPOST_SCREENSAVER").unwrap_or_else(|_| "orbit-garden".into())
    });
    let random_enabled =
        scoped_preference(&saved, 0, "screensaver-random").as_deref() == Some("enabled");
    let pool = if random_enabled {
        scoped_preference(&saved, 0, "screensaver-pool").unwrap_or_else(|| current.clone())
    } else {
        current.clone()
    };
    let description = Label::new(Some(
        "Select one screensaver, or select several for random playback.",
    ));
    description.add_css_class("outpost-setting-detail");
    description.set_halign(Align::Start);
    description.set_wrap(true);
    page.append(&description);
    let allowed = env::var("OUTPOST_ALLOWED_SCREENSAVERS").unwrap_or_default();
    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_min_children_per_line(2);
    grid.set_max_children_per_line(2);
    grid.set_homogeneous(true);
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    for &(id, name) in SAVERS {
        let button = ToggleButton::new();
        button.add_css_class("outpost-background-tile");
        button.set_active(pool.split(',').any(|value| value == id));
        button.set_sensitive(allowed.split(',').any(|v| v == id));
        let content = GtkBox::new(Orientation::Vertical, 6);
        let picture = Picture::for_resource(&format!("/org/resf/outpost/screensavers/{id}.png"));
        picture.set_hexpand(true);
        picture.set_alternative_text(Some(&format!("{name} screensaver preview")));
        picture.set_keep_aspect_ratio(true);
        picture.set_can_shrink(true);
        picture.set_size_request(180, 180);
        content.append(&picture);
        content.append(&Label::new(Some(name)));
        button.set_child(Some(&content));
        let tile = gtk::Overlay::new();
        tile.set_child(Some(&button));
        let check = gtk::CheckButton::new();
        check.set_tooltip_text(Some(&format!("Use {name}")));
        check.set_halign(Align::End);
        check.set_valign(Align::Start);
        check.set_margin_top(10);
        check.set_margin_end(10);
        check.add_css_class("outpost-screensaver-check");
        check.set_active(pool.split(',').any(|value| value == id));
        check.set_sensitive(allowed.split(',').any(|value| value == id));

        // Guard programmatic rollback so rejecting the final deselection does
        // not send another command through the toggled handler.
        let updating = Rc::new(std::cell::Cell::new(false));
        let gallery = page.downgrade();
        let tile_button = button.downgrade();
        check.connect_toggled(move |check| {
            if updating.get() {
                return;
            }
            let mode = if check.is_active() {
                "enabled"
            } else {
                "disabled"
            };
            let updating = updating.clone();
            let control = check.clone();
            let tile_button = tile_button.clone();
            let Some(gallery) = gallery.upgrade() else {
                return;
            };
            settings_command(
                &gallery,
                format!("v1 screensaver-random-include {id} {mode}\n"),
                move |ok| {
                    if !ok {
                        updating.set(true);
                        control.set_active(!control.is_active());
                        updating.set(false);
                    }
                    if let Some(button) = tile_button.upgrade() {
                        button.set_active(control.is_active());
                    }
                },
            );
        });
        let checkbox = check.clone();
        button.connect_clicked(move |button| {
            checkbox.set_active(!checkbox.is_active());
            button.set_active(checkbox.is_active());
        });
        tile.add_overlay(&check);
        grid.insert(&tile, -1);
    }
    page.append(&grid);
    let preview = Button::with_label("Preview screensaver");
    preview.add_css_class("outpost-setting-action");
    preview.set_halign(Align::Start);
    preview.connect_clicked(|button| {
        settings_command(button, "v1 screensaver-preview\n".into(), |_| {});
    });
    page.append(&preview);
    let separate =
        scoped_preference(&saved, 0, "screensaver-layout").as_deref() == Some("separate");
    page.append(&setting_choice_row(
        "Multiple displays",
        "Span one scene across all displays or fit a full scene to each.",
        [
            ("Span", "v1 screensaver-layout span\n".into(), !separate),
            (
                "Per display",
                "v1 screensaver-layout separate\n".into(),
                separate,
            ),
        ],
    ));
    let idle = timing_value(
        &saved,
        "screensaver-idle-seconds",
        "OUTPOST_SCREENSAVER_IDLE_SECONDS",
        "OUTPOST_SCREENSAVER_IDLE_LOCKED",
    )
    .unwrap_or_else(|| "300".into());
    let idle_row = setting_dropdown_row(
        "Start after",
        "Idle time before the screensaver starts.",
        [
            ("1 minute", "60"),
            ("5 minutes", "300"),
            ("10 minutes", "600"),
            ("15 minutes", "900"),
            ("30 minutes", "1800"),
            ("1 hour", "3600"),
        ]
        .map(|(label, value)| {
            (
                label,
                format!("v1 screensaver-idle-seconds {value}\n"),
                idle == value,
            )
        }),
    );
    let idle_row = if env::var("OUTPOST_SCREENSAVER_IDLE_LOCKED").as_deref() == Ok("yes") {
        managed_row(
            "Start after",
            "Idle time before the screensaver starts.",
            &format!("{idle} seconds"),
        )
    } else {
        idle_row
    };
    page.append(&idle_row);
    let delay = timing_value(
        &saved,
        "screensaver-lock-delay-seconds",
        "OUTPOST_SCREENSAVER_LOCK_DELAY_SECONDS",
        "OUTPOST_SCREENSAVER_LOCK_DELAY_LOCKED",
    )
    .unwrap_or_else(|| "30".into());
    let delay_row = setting_dropdown_row(
        "Require unlock",
        "Time after the screensaver starts before a password is required.",
        [
            ("Immediately", "0"),
            ("After 5 seconds", "5"),
            ("After 30 seconds", "30"),
            ("After 5 minutes", "300"),
            ("Never", "never"),
        ]
        .map(|(label, value)| {
            (
                label,
                format!("v1 screensaver-lock-delay-seconds {value}\n"),
                delay == value,
            )
        }),
    );
    let delay_row = if env::var("OUTPOST_SCREENSAVER_LOCK_DELAY_LOCKED").as_deref() == Ok("yes") {
        let duration = if delay == "never" {
            "Never".to_owned()
        } else {
            format!("{delay} seconds")
        };
        managed_row(
            "Require unlock",
            "Time after the screensaver starts before a password is required.",
            &duration,
        )
    } else {
        delay_row
    };
    page.append(&delay_row);
    page.append(&idle_settings::display_sleep());
    page
}

pub fn background_page() -> GtkBox {
    let page = settings_page(
        "Overview background",
        "Choose the background behind your Workspaces.",
    );
    let saved = fs::read_to_string(preferences_path()).unwrap_or_default();
    let selected = Rc::new(std::cell::RefCell::new(current_background(&saved, 0, true)));
    let other = Rc::new(std::cell::RefCell::new(
        env::var("OUTPOST_WORKSPACE_BACKGROUND").unwrap_or_else(|_| "default".into()),
    ));
    let registry = Rc::new(BackgroundCatalogRegistry::default());
    let (catalog, grid) = background_catalog_row(
        "Backgrounds",
        "Changes are saved automatically.",
        "overview-background",
        selected.clone(),
        other.clone(),
        registry.clone(),
    );
    page.append(&catalog);
    page.append(&background_import_row_for(
        grid,
        selected,
        other,
        registry,
        "overview-background",
    ));
    let login = Button::with_label("Use this background for login");
    login.add_css_class("outpost-setting-action");
    login.set_halign(Align::Start);
    login.set_sensitive(env::var_os("OUTPOST_LOGIN_BACKGROUND_LOCKED").is_none());
    login.connect_clicked(|button| {
        settings_command(button, "v1 overview-background-for-login\n".into(), |_| {});
    });
    page.append(&login);
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    fn descendants(widget: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut result = vec![widget.clone()];
        let mut child = widget.first_child();
        while let Some(current) = child {
            result.extend(descendants(&current));
            child = current.next_sibling();
        }
        result
    }
    fn settle() {
        let until = std::time::Instant::now() + Duration::from_millis(350);
        while std::time::Instant::now() < until {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    #[test]
    #[ignore = "requires isolated native GTK display"]
    fn background_page_restores_selection_and_decodes_previews_off_thread() {
        gtk::init().unwrap();
        let path = preferences_path();
        let previous = fs::read(&path).ok();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "overview-background=graphite-current\n").unwrap();
        let started = std::time::Instant::now();
        let page = background_page();
        eprintln!("background page construction: {:?}", started.elapsed());
        let widgets = descendants(page.upcast_ref());
        let grid = widgets
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::FlowBox>().ok())
            .unwrap();
        assert_eq!(
            grid.first_child()
                .unwrap()
                .first_child()
                .unwrap()
                .widget_name(),
            "aurora-fold"
        );
        let selected: Vec<_> = widgets
            .iter()
            .filter(|w| w.has_css_class("selected"))
            .collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(
            selected[0].parent().unwrap().widget_name(),
            "graphite-current"
        );
        let preview = widgets
            .iter()
            .find_map(|w| w.clone().downcast::<Picture>().ok())
            .unwrap();
        assert!(
            preview.paintable().is_none(),
            "construction must not decode wallpaper on GTK thread"
        );
        let started = std::time::Instant::now();
        while preview.paintable().is_none() && started.elapsed() < Duration::from_secs(10) {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(10));
        }
        let paintable = preview.paintable().expect("worker supplies thumbnail");
        assert!(paintable.intrinsic_width() <= 288 && paintable.intrinsic_height() <= 162);
        if let Some(bytes) = previous {
            fs::write(path, bytes).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn system_navigation_contains_only_session_settings() {
        assert_eq!(
            NAVIGATION
                .iter()
                .map(|(_, _, page)| *page)
                .collect::<Vec<_>>(),
            outpost_tokens::GLOBAL_SETTINGS_PAGES
        );
        assert_eq!(SAVERS.len(), 6);
        assert_eq!(SAVERS[0], ("orbit-garden", "Solar Journey"));
    }
    #[test]
    #[ignore = "requires isolated GTK display and OUTPOST_SETTINGS_TEST=1"]
    fn saves_remain_responsive_and_restore_rejected_values() {
        use std::os::unix::net::UnixListener;
        assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
        let socket = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
        assert!(!socket.exists(), "never replace a compositor socket");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let toasts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let toast_count = toasts.clone();
        let server = std::thread::spawn(move || {
            let mut commands = Vec::new();
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while commands.len() < 6 && std::time::Instant::now() < until {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut command = String::new();
                        stream.read_to_string(&mut command).unwrap();
                        if command.starts_with("v1 application-notification ") {
                            assert!(command.contains(&hex_text("Test rejection", 240)));
                            toast_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            stream.write_all(b"ok\n").unwrap();
                            continue;
                        }
                        commands.push(command);
                        std::thread::sleep(Duration::from_millis(120));
                        stream
                            .write_all(if commands.len() == 2 {
                                b"ok\n"
                            } else {
                                b"error Test rejection\n"
                            })
                            .unwrap();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                    Err(error) => panic!("{error}"),
                }
            }
            commands
        });
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.SettingsTest")
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 0);
        let window = app.windows().into_iter().next().unwrap();
        settle();
        let stack = descendants(window.upcast_ref())
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Stack>().ok())
            .unwrap();
        let before = stack.compute_bounds(&window).unwrap();
        let row = setting_choice_row(
            "Speed",
            "",
            [
                ("Slow", "v1 scroll-speed slow\n".into(), true),
                ("Fast", "v1 scroll-speed fast\n".into(), false),
            ],
        );
        let choices = descendants(row.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<ToggleButton>().ok())
            .collect::<Vec<_>>();
        let start = std::time::Instant::now();
        choices[1].emit_clicked();
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "socket work blocked GTK"
        );
        assert!(!row.is_sensitive());
        let heartbeat = Rc::new(Cell::new(false));
        glib::timeout_add_local_once(Duration::from_millis(20), {
            let beat = heartbeat.clone();
            move || beat.set(true)
        });
        settle();
        assert!(heartbeat.get());
        assert!(row.is_sensitive());
        assert!(choices[0].is_active());
        assert_eq!(
            toasts.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "failed settings use a desktop toast"
        );
        assert!(
            !descendants(window.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<Label>())
                .any(|l| l.text() == "Test rejection"),
            "errors must not create layout-shifting banners"
        );
        assert_eq!(
            stack.compute_bounds(&window).unwrap(),
            before,
            "an error toast must not move or resize the settings page"
        );
        choices[1].emit_clicked();
        settle();
        assert!(choices[1].is_active());
        assert_eq!(toasts.load(std::sync::atomic::Ordering::Relaxed), 1);
        let row = natural_scrolling_toggle_row(true);
        let switch = descendants(row.upcast_ref())
            .into_iter()
            .find_map(|w| w.downcast::<Switch>().ok())
            .unwrap();
        switch.set_active(false);
        settle();
        assert!(switch.is_active());
        let page = screen_lock_page();
        let checks = descendants(page.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::CheckButton>().ok())
            .collect::<Vec<_>>();
        assert_eq!(checks.len(), SAVERS.len());
        assert_eq!(checks.iter().filter(|c| c.is_active()).count(), 1);
        for check in &checks {
            assert!(check.parent().unwrap().is::<gtk::Overlay>());
            assert!(check.is_visible());
        }
        let tiles = descendants(page.upcast_ref())
            .into_iter()
            .filter(|w| w.has_css_class("outpost-background-tile"))
            .map(|w| w.downcast::<ToggleButton>().unwrap())
            .collect::<Vec<_>>();
        tiles[2].emit_clicked();
        settle();
        assert!(tiles[0].is_active());
        assert!(!tiles[2].is_active());
        checks[0].set_active(false);
        settle();
        assert!(checks[0].is_active());
        assert!(tiles[0].is_active());
        let separate = descendants(page.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<ToggleButton>().ok())
            .find(|b| b.label().as_deref() == Some("Per display"))
            .unwrap();
        separate.emit_clicked();
        settle();
        assert!(!separate.is_active());
        window.close();
        assert_eq!(
            server.join().unwrap(),
            [
                "v1 scroll-speed fast\n",
                "v1 scroll-speed fast\n",
                "v1 natural-scroll disabled\n",
                "v1 screensaver-random-include outpost-tide enabled\n",
                "v1 screensaver-random-include orbit-garden disabled\n",
                "v1 screensaver-layout separate\n"
            ]
        );
        fs::remove_file(socket).unwrap();
    }

    #[test]
    #[ignore = "requires isolated GTK and private system-control fixtures"]
    fn audio_refreshes_without_reopening() {
        let directory = PathBuf::from(env::var("OUTPOST_SYSTEM_TEST_DIR").unwrap());
        assert!(
            env::var("PATH")
                .unwrap()
                .starts_with(&format!("{}:", directory.display()))
        );
        assert_eq!(
            fs::read_to_string(directory.join("wpctl")).unwrap(),
            include_str!("../tests/fixtures/system-control")
        );
        assert_eq!(
            fs::read_to_string(directory.join("nmcli")).unwrap(),
            include_str!("../tests/fixtures/system-control")
        );
        fs::write(directory.join("volume"), "0.42").unwrap();
        fs::write(directory.join("muted"), "").unwrap();
        fs::write(directory.join("wifi"), "enabled").unwrap();
        fs::write(directory.join("commands"), "").unwrap();
        gtk::init().unwrap();
        let initial = "Audio\n ├─ Sinks:\n │ * 46. USB Audio Analog Stereo\n │ 85. HDA Intel PCH Digital Stereo (HDMI)\n ├─ Sources:\n │ * 32. USB Audio Digital Stereo (IEC958)\n │ 33. Headset\n";
        let hdmi = initial.replace("* 46.", "46.").replace("85.", "* 85.");
        let headset = hdmi.replace("* 32.", "32.").replace("33.", "* 33.");
        fs::write(directory.join("devices"), initial).unwrap();
        fs::write(directory.join("after-85"), &hdmi).unwrap();
        fs::write(directory.join("after-33"), &headset).unwrap();
        let (audio, refresh) = audio_devices::page();
        let window = gtk::Window::builder().child(&audio).build();
        window.present();
        let children = descendants(audio.upcast_ref());
        let volume = children
            .iter()
            .find_map(|w| w.clone().downcast::<GtkScale>().ok())
            .unwrap();
        let mute = children
            .iter()
            .find_map(|w| {
                w.clone()
                    .downcast::<Button>()
                    .ok()
                    .filter(|b| b.label().as_deref() == Some("Mute"))
            })
            .unwrap();
        let selectors: Vec<_> = children
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::DropDown>())
            .collect();
        assert_eq!(selectors.len(), 2);
        let wait_for = |output, input| {
            let start = std::time::Instant::now();
            loop {
                while glib::MainContext::default().iteration(false) {}
                if selectors.iter().all(|d| d.is_sensitive())
                    && selectors[0].selected() == output
                    && selectors[1].selected() == input
                    && volume.is_sensitive()
                    && mute.is_sensitive()
                {
                    break;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "audio controls did not settle at {output}, {input}"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait_for(0, 0);
        let commands = || fs::read_to_string(directory.join("commands")).unwrap();
        assert!(!commands().contains("set-default"));
        let reads = commands().matches("get-volume").count();
        selectors[0].set_selected(1);
        audio.set_visible(false);
        audio.set_visible(true);
        assert_eq!(commands().matches("get-volume").count(), reads);
        wait_for(1, 0);
        assert_eq!(commands().matches("get-volume").count(), reads + 1);
        assert!(commands().contains("wpctl set-default 85"));
        assert_eq!(selectors[0].selected(), 1);
        selectors[1].set_selected(1);
        wait_for(1, 1);
        assert!(commands().contains("wpctl set-default 33"));
        assert_eq!(selectors[1].selected(), 1);
        fs::write(directory.join("reject"), "yes").unwrap();
        selectors[0].set_selected(0);
        wait_for(1, 1);
        assert_eq!(selectors[0].selected(), 1);
        fs::remove_file(directory.join("reject")).unwrap();
        // The input disappeared and its ID was reused before the click.
        fs::write(
            directory.join("devices"),
            headset.replace("USB Audio", "Other"),
        )
        .unwrap();
        selectors[1].set_selected(0);
        wait_for(1, 1);
        assert!(!commands().contains("wpctl set-default 32"));
        assert_eq!(selectors[1].selected(), 1);
        fs::write(directory.join("devices"), initial).unwrap();
        refresh();
        wait_for(0, 0);
        assert_eq!(selectors[0].selected(), 0);
        assert_eq!(selectors[1].selected(), 0);
        fs::write(directory.join("devices"), initial.replace("* 32.", "32.")).unwrap();
        fs::write(directory.join("after-32"), initial).unwrap();
        refresh();
        wait_for(0, 2);
        assert_eq!(selectors[1].selected(), 2);
        selectors[1].set_selected(0);
        wait_for(0, 0);
        assert!(commands().contains("wpctl set-default 32"));
        assert_eq!(selectors[1].selected(), 0);
        assert_eq!(volume.value(), 42.0);
        volume.set_value(20.0);
        volume.set_value(30.0);
        volume.set_value(65.0);
        // The coalesced write must never land on a newly selected sink.
        assert!(!selectors[0].is_sensitive());
        let before = commands().matches("set-default").count();
        selectors[0].set_selected(1);
        assert_eq!(selectors[0].selected(), 0);
        wait_for(0, 0);
        assert_eq!(commands().matches("set-default").count(), before);
        assert_eq!(volume.value(), 65.0);
        assert_eq!(
            fs::read_to_string(directory.join("commands"))
                .unwrap()
                .lines()
                .filter(|line| line.contains("set-volume"))
                .count(),
            1
        );
        mute.emit_clicked();
        wait_for(0, 0);
        assert_eq!(mute.label().as_deref(), Some("Unmute"));
        fs::write(directory.join("reject"), "yes").unwrap();
        volume.set_value(25.0);
        wait_for(0, 0);
        assert_eq!(volume.value(), 65.0);
        fs::remove_file(directory.join("reject")).unwrap();
        window.close();
    }

    #[test]
    #[ignore = "requires a native GTK display; exports review images when requested"]
    fn native_settings_widget_review() {
        gtk::init().unwrap();
        if let Ok(locks) = env::var("OUTPOST_TEST_PREFERENCE_LOCKS") {
            let policy = MachinePolicy::default().canonical() + &locks;
            fs::write(
                outpost_tokens::runtime_path(MACHINE_POLICY_STATE_FILE),
                policy,
            )
            .unwrap();
        }
        let app = Application::builder()
            .application_id("org.resf.outpost.WidgetReview")
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 0);
        settle();
        let window = app.windows().into_iter().next().unwrap();
        let widgets = descendants(window.upcast_ref());
        let stack = widgets
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::Stack>().ok())
            .unwrap();
        assert!(
            stack.child_by_name("screen-lock").is_none(),
            "heavy pages must load lazily"
        );
        assert!(stack.child_by_name("overview-background").is_none());
        for &(_, _, name) in NAVIGATION {
            let nav = widgets.iter().find_map(|w| {
                let button = w.clone().downcast::<Button>().ok()?;
                (button.has_css_class("outpost-nav-row")
                    && descendants(w).iter().any(|child| {
                        child.clone().downcast::<Label>().is_ok_and(|label| {
                            label.text()
                                == NAVIGATION.iter().find(|(_, _, id)| *id == name).unwrap().1
                        })
                    }))
                .then_some(button)
            });
            if let Some(nav) = nav {
                nav.emit_clicked();
            } else {
                ensure_page(&stack, name);
                stack.set_visible_child_name(name);
            }
            settle();
            let page = stack.visible_child().unwrap();
            assert!(page.width() > 0 && page.height() > 0);
            let requested = env::var("OUTPOST_SETTINGS_WIDTH")
                .unwrap_or("1120".into())
                .parse::<i32>()
                .unwrap();
            assert!(
                window.width() <= requested + 4,
                "{name}: dialog grew to {} from {requested}",
                window.width()
            );
            let children = descendants(&page);
            assert!(
                !children.iter().any(|w| w
                    .downcast_ref::<Button>()
                    .and_then(|b| b.label())
                    .is_some_and(|text| text.to_lowercase().contains("refresh"))),
                "{name}: settings update automatically"
            );
            for text in match name {
                "input" => vec![
                    "Hot Corners",
                    "Top left",
                    "Top right",
                    "Bottom left",
                    "Bottom right",
                    "2 seconds",
                ],
                "power" => vec![
                    "Automatic Sleep",
                    "Plugged in / no battery",
                    "On battery",
                    "10 minutes",
                    "Never",
                ],
                "screen-lock" => vec!["Put display to sleep", "30 minutes"],
                _ => vec![],
            } {
                assert!(
                    children.iter().any(|w| w
                        .clone()
                        .downcast::<Label>()
                        .is_ok_and(|l| l.text() == text)),
                    "{name} missing {text}"
                );
            }
            if name == "display" {
                // Monitor selection is in the diagram, not a duplicate menu.
                // The populated editor is covered by native_display_page_review.
                assert!(!children.iter().any(|w| w.is::<gtk::MenuButton>()));
            }
            if name == "input" {
                assert!(children.iter().any(|w| w.is::<gtk::Switch>()));
            }
            let labels = |text: &str| {
                let labels = children.iter().filter_map(|w| w.downcast_ref::<Label>());
                labels.filter(|label| label.text() == text).count()
            };
            if name == "input" {
                let locked = locked_preference("scroll-speed").is_some();
                assert_eq!(labels("Managed by your administrator"), usize::from(locked));
                // The choices are buttons, the locked value is the only one left.
                for (speed, left) in [("Slow", false), ("Standard", false), ("Fast", true)] {
                    assert_eq!(labels(speed), usize::from(!locked || left), "{speed}");
                }
            }
            if name == "accessibility" {
                let locked = usize::from(locked_preference("high-contrast").is_some());
                assert_eq!(labels("Managed by your administrator"), locked);
                assert_eq!(labels("On"), locked);
                let switches = children.iter().filter(|w| w.is::<gtk::Switch>()).count();
                assert_eq!(switches, 2 - locked);
            }
            if name == "screen-lock" {
                for (locked, value) in [
                    (
                        "OUTPOST_SCREENSAVER_IDLE_LOCKED",
                        "OUTPOST_SCREENSAVER_IDLE_SECONDS",
                    ),
                    (
                        "OUTPOST_SCREENSAVER_LOCK_DELAY_LOCKED",
                        "OUTPOST_SCREENSAVER_LOCK_DELAY_SECONDS",
                    ),
                ] {
                    if env::var(locked).as_deref() == Ok("yes") {
                        let expected = format!("{} seconds", env::var(value).unwrap());
                        assert!(children.iter().any(|w| {
                            w.clone()
                                .downcast::<Label>()
                                .is_ok_and(|l| l.text() == expected)
                        }));
                    }
                }
                assert_eq!(
                    children
                        .iter()
                        .filter(|w| w.has_css_class("outpost-background-tile"))
                        .count(),
                    6
                );
            }
            for picture in children
                .iter()
                .filter_map(|w| w.clone().downcast::<Picture>().ok())
            {
                if name == "screen-lock" {
                    let paintable = picture
                        .paintable()
                        .expect("packaged preview must load immediately");
                    assert_eq!(
                        (paintable.intrinsic_width(), paintable.intrinsic_height()),
                        (640, 360)
                    );
                }
            }
            if let Some(directory) = env::var_os("OUTPOST_UI_REVIEW_DIR") {
                fs::create_dir_all(&directory).unwrap();
                let capture = || {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    loop {
                        let snapshot = gtk::Snapshot::new();
                        let paintable = gtk::WidgetPaintable::new(Some(&window));
                        paintable.snapshot(
                            &snapshot,
                            f64::from(window.width()),
                            f64::from(window.height()),
                        );
                        if let Some(node) = snapshot.to_node() {
                            break window.renderer().unwrap().render_texture(&node, None);
                        }
                        assert!(
                            std::time::Instant::now() < deadline,
                            "{name}: no rendered frame"
                        );
                        window.queue_draw();
                        settle();
                    }
                };
                let texture = capture();
                texture
                    .save_to_png(PathBuf::from(&directory).join(format!("native-{name}.png")))
                    .unwrap();
                if name == "screen-lock" || name == "input" {
                    let mut ancestor = stack.parent();
                    while let Some(widget) = ancestor {
                        if let Ok(scroll) = widget.clone().downcast::<ScrolledWindow>() {
                            let adjustment = scroll.vadjustment();
                            adjustment.set_value(adjustment.upper() - adjustment.page_size());
                            settle();
                            let texture = capture();
                            texture
                                .save_to_png(
                                    PathBuf::from(&directory)
                                        .join(format!("native-{name}-bottom.png")),
                                )
                                .unwrap();
                            break;
                        }
                        ancestor = widget.parent();
                    }
                }
            }
        }
        window.close();
        settle();
    }
}
