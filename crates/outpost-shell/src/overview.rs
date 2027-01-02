//! Overview controls use ordinary GTK widgets; the compositor owns actions and policy.
use super::*;

pub fn present(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Outpost Overview")
        .decorated(false)
        .default_width(540)
        .default_height(64)
        .build();
    // These are persistent desktop controls, not dismissible application windows.
    window.connect_close_request(|_| glib::Propagation::Stop);
    window.add_css_class("outpost-overview-window");
    let footer = GtkBox::new(Orientation::Horizontal, 4);
    footer.add_css_class("outpost-overview-footer");
    footer.add_css_class("outpost-panel-surface");
    let status = workflow_status();
    let new = footer_button("list-add-symbolic", "New Workspace");
    let settings = footer_button("outpost-settings-symbolic", "Settings");
    let power = footer_button("outpost-power-symbolic", "Power");
    for button in [&new, &settings, &power] {
        footer.append(button);
    }
    let root = GtkBox::new(Orientation::Vertical, 0);
    root.append(&status);
    root.append(&footer);
    window.set_child(Some(&root));
    connect_command(&new, "v1 overview-action new-workspace\n", &status, None);
    connect_command(&settings, "v1 system-settings\n", &status, None);
    let weak = window.downgrade();
    power.connect_clicked(move |_| {
        if let Some(parent) = weak.upgrade() {
            present_power(&parent);
        }
    });
    let app_weak = app.downgrade();
    monitor("outpost-system-settings-page", move || {
        if let Some(app) = app_weak.upgrade() {
            present_settings(&app);
        }
    });
    let app_weak = app.downgrade();
    monitor("outpost-overview-visible", move || {
        if fs::read_to_string(outpost_tokens::runtime_path("outpost-overview-visible"))
            .is_ok_and(|value| value.trim() == "0")
            && let Some(app) = app_weak.upgrade()
        {
            // Returning to a Workspace or opening a compositor-owned wizard
            // must not resurrect a stale modal on the next Overview visit.
            for w in app.windows() {
                if !matches!(
                    w.title().as_deref(),
                    Some("Outpost Overview" | "Outpost Overview Status")
                ) {
                    w.close();
                }
            }
        }
    });
    let app_weak = app.downgrade();
    monitor("outpost-workspace-create", move || {
        if let Some(app) = app_weak.upgrade() {
            workspace_creation::present_requested(&app);
        }
    });
    let weak = window.downgrade();
    monitor("outpost-power-dialog", move || {
        if let Some(parent) = weak.upgrade() {
            present_power(&parent);
        }
    });
    window.present();
    present_status(app);
    workspace_creation::present_requested(app);
    // The power key can start this shell; its request is then older than the monitor.
    if outpost_tokens::runtime_path("outpost-power-dialog").exists() {
        present_power(&window);
    }
    if env::var("OUTPOST_OPEN_SETTINGS").as_deref() == Ok("1") {
        present_settings(app);
    }
}

fn present_status(app: &Application) {
    let window = ApplicationWindow::builder()
        .application(app)
        .title("Outpost Overview Status")
        .decorated(false)
        .default_width(196)
        .default_height(44)
        .build();
    // These are persistent desktop controls, not dismissible application windows.
    window.connect_close_request(|_| glib::Propagation::Stop);
    window.add_css_class("outpost-overview-window");
    let row = GtkBox::new(Orientation::Horizontal, 6);
    let (battery, show_battery) = battery_panel();
    let power =
        ui::overview_status_button("outpost-battery-symbolic", "Battery and power", &battery);
    let refresh = watch_battery(power.widget(), show_battery);
    power.popover().connect_map(move |_| refresh());
    let (wifi, refresh) = wifi_panel();
    let network = ui::overview_status_button("outpost-wifi-symbolic", "Network", &wifi);
    network.popover().connect_map(move |_| refresh());
    let (bluetooth, refresh) = bluetooth_panel();
    let bluetooth =
        ui::overview_status_button("outpost-bluetooth-symbolic", "Bluetooth", &bluetooth);
    bluetooth.popover().connect_map(move |_| refresh());
    let (audio, refresh) = audio_panel();
    let audio = ui::overview_status_button("outpost-audio-symbolic", "Audio", &audio);
    audio.popover().connect_map(move |_| refresh());
    watch_audio_icon(audio.widget());
    let buttons = vec![power, network, bluetooth, audio];
    for button in &buttons {
        row.append(button.widget());
    }
    ui::coordinate_panel_buttons(&buttons);
    monitor("outpost-overview-visible", move || {
        if fs::read_to_string(outpost_tokens::runtime_path("outpost-overview-visible"))
            .is_ok_and(|v| v.trim() == "0")
        {
            for button in &buttons {
                button.popover().popdown();
            }
        }
    });
    window.set_child(Some(&row));
    window.present();
}

fn bluetooth_panel() -> (GtkBox, Rc<dyn Fn()>) {
    let panel = ui::small_panel("Bluetooth", "Wireless devices");
    let status = Label::new(Some("Checking adapter…"));
    status.set_wrap(true);
    let toggle = Button::with_label("Turn Bluetooth on");
    toggle.set_sensitive(false);
    panel.append(&status);
    panel.append(&toggle);
    let powered = Rc::new(Cell::new(false));
    let busy = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = Rc::new({
        let status = status.clone();
        let toggle = toggle.clone();
        let powered = powered.clone();
        let busy = busy.clone();
        move || {
            if busy.replace(true) {
                return;
            }
            toggle.set_sensitive(false);
            let status = status.clone();
            let toggle = toggle.clone();
            let powered = powered.clone();
            let busy = busy.clone();
            run_system_command(&["bluetoothctl", "show"], move |result| {
                busy.set(false);
                match result {
                    Ok(output)
                        if output
                            .lines()
                            .any(|line| line.trim().starts_with("Powered:")) =>
                    {
                        let on = output.lines().any(|line| line.trim() == "Powered: yes");
                        powered.set(on);
                        status.set_text(if on {
                            "Bluetooth is on"
                        } else {
                            "Bluetooth is off"
                        });
                        toggle.set_label(if on {
                            "Turn Bluetooth off"
                        } else {
                            "Turn Bluetooth on"
                        });
                        toggle.set_sensitive(true);
                    }
                    _ => status.set_text("No Bluetooth adapter available"),
                }
            });
        }
    });
    toggle.connect_clicked({
        let refresh = refresh.clone();
        move |button| {
            if busy.replace(true) {
                return;
            }
            button.set_sensitive(false);
            let status = status.clone();
            let busy = busy.clone();
            let refresh = refresh.clone();
            let button = button.clone();
            run_system_command(
                &[
                    "bluetoothctl",
                    "power",
                    if powered.get() { "off" } else { "on" },
                ],
                move |result| {
                    busy.set(false);
                    match result {
                        Ok(_) => refresh(),
                        Err(error) => {
                            status.set_text(&format!("Bluetooth could not be changed · {error}"));
                            button.set_sensitive(true);
                        }
                    }
                },
            );
        }
    });
    (panel, refresh)
}

fn monitor(name: &str, changed: impl Fn() + 'static) {
    let file = gio::File::for_path(outpost_tokens::runtime_path(name));
    if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>) {
        let keep = monitor.clone();
        monitor.connect_changed(move |_, _, _, event| {
            let _ = &keep;
            if matches!(
                event,
                gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created
            ) {
                changed();
            }
        });
    }
}

fn present_settings(app: &Application) {
    if let Some(window) = app
        .windows()
        .iter()
        .find(|w| w.title().as_deref() == Some("Outpost Global Settings"))
    {
        window.present();
    } else {
        system_settings::present(app);
    }
}

fn footer_button(icon: &str, title: &str) -> Button {
    let content = GtkBox::new(Orientation::Horizontal, 10);
    content.set_halign(Align::Center);
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(24);
    content.append(&image);
    let label = Label::new(Some(title));
    label.set_ellipsize(pango::EllipsizeMode::End);
    content.append(&label);
    let button = Button::builder().child(&content).hexpand(true).build();
    button.add_css_class("outpost-overview-action");
    button.set_tooltip_text(Some(title));
    button
}

fn connect_command(
    button: &Button,
    command: &'static str,
    status: &Label,
    close: Option<&ApplicationWindow>,
) {
    let status = status.clone();
    let close = close.map(|w| w.downgrade());
    button.connect_clicked(move |button| {
        let status = status.clone();
        let close = close.clone();
        settings_work(
            button,
            move || send_command(command),
            move |result| match result {
                Ok(()) => {
                    status.set_visible(false);
                    if let Some(w) = close.as_ref().and_then(|w| w.upgrade()) {
                        w.close();
                    }
                }
                Err(message) => show_workflow_error(&status, &message),
            },
        );
    });
}

fn present_power(parent: &ApplicationWindow) {
    power_dialog(parent, crate::idle_settings::suspend_problem());
}

fn power_dialog(parent: &ApplicationWindow, suspend_problem: Option<&str>) {
    let _ = fs::remove_file(outpost_tokens::runtime_path("outpost-power-dialog"));
    let Some(app) = parent.application() else {
        return;
    };
    if let Some(window) = app
        .windows()
        .iter()
        .find(|w| w.title().as_deref() == Some("Power and session"))
    {
        window.present();
        return;
    }
    let window = ApplicationWindow::builder()
        .application(&app)
        .title("Power and session")
        .transient_for(parent)
        .modal(true)
        .decorated(false)
        .default_width(420)
        .default_height(468)
        .build();
    window.add_css_class("outpost-overview-window");
    let content = GtkBox::new(Orientation::Vertical, 10);
    content.add_css_class("outpost-panel-surface");
    content.add_css_class("outpost-overview-power");
    let title = Label::new(Some("Power and session"));
    title.add_css_class("outpost-section-title");
    title.set_halign(Align::Start);
    content.append(&title);
    let status = workflow_status();
    for (title, detail, command) in [
        ("Lock", "Secure this session", "v1 overview-action lock\n"),
        (
            "Suspend",
            suspend_problem.unwrap_or("Lock and put this computer to sleep"),
            "v1 overview-action suspend\n",
        ),
        (
            "Log Out",
            "End this Outpost session",
            "v1 overview-action logout\n",
        ),
        (
            "Restart",
            "Restart this computer",
            "v1 overview-action restart\n",
        ),
        (
            "Power Off",
            "Shut down this computer",
            "v1 overview-action power-off\n",
        ),
    ] {
        let labels = GtkBox::new(Orientation::Vertical, 2);
        let label = Label::new(Some(title));
        label.set_halign(Align::Start);
        labels.append(&label);
        let description = Label::new(Some(detail));
        description.add_css_class("dim-label");
        description.set_halign(Align::Start);
        labels.append(&description);
        let button = Button::builder().child(&labels).build();
        button.add_css_class("outpost-overview-action");
        if title == "Power Off" {
            button.add_css_class("destructive-action");
        }
        button.set_sensitive(title != "Suspend" || suspend_problem.is_none());
        connect_command(&button, command, &status, Some(&window));
        content.append(&button);
    }
    content.append(&status);
    let cancel = Button::with_label("Cancel");
    cancel.add_css_class("outpost-overview-action");
    let weak = window.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close();
        }
    });
    content.append(&cancel);
    let scroller = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    window.set_child(Some(&scroller));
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
    cancel.grab_focus();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    pub(crate) fn settle() {
        let until = std::time::Instant::now() + Duration::from_millis(240);
        while std::time::Instant::now() < until {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn input(command: &str) {
        let mut stream =
            UnixStream::connect(env::var("OUTPOST_TEST_INPUT_SOCKET").unwrap()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        stream.write_all(command.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert_eq!(reply, "ok");
        settle();
    }
    pub(crate) fn point(window: &gtk::Window, button: &Button) -> (i32, i32) {
        let r = button.compute_bounds(window).unwrap();
        (
            (r.x() + r.width() / 2.0) as i32,
            (r.y() + r.height() / 2.0) as i32,
        )
    }
    pub(crate) fn pointer(point: (i32, i32), mask: u8) {
        input(&format!("pointer {} {} {mask}", point.0, point.1));
    }
    pub(crate) fn key(key: u32, down: bool) {
        input(&format!("key {} {key}", u8::from(down)));
    }
    pub(crate) fn click(window: &gtk::Window, button: &Button) {
        let p = point(window, button);
        pointer(p, 0);
        pointer(p, 1);
        pointer(p, 0);
    }
    pub(crate) fn descendants(widget: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut result = vec![widget.clone()];
        let mut child = widget.first_child();
        while let Some(w) = child {
            result.extend(descendants(&w));
            child = w.next_sibling();
        }
        result
    }
    pub(crate) fn button(window: &gtk::Window, text: &str) -> Button {
        descendants(window.upcast_ref())
            .into_iter()
            .find_map(|w| {
                let b = w.downcast::<Button>().ok()?;
                descendants(b.upcast_ref())
                    .iter()
                    .any(|w| {
                        w.clone()
                            .downcast::<Label>()
                            .is_ok_and(|l| l.text() == text)
                    })
                    .then_some(b)
            })
            .unwrap_or_else(|| panic!("missing button {text}"))
    }
    pub(crate) fn window(app: &Application, title: &str) -> gtk::Window {
        app.windows()
            .into_iter()
            .find(|w| w.title().as_deref() == Some(title))
            .unwrap_or_else(|| {
                panic!(
                    "missing window {title}; open: {:?}",
                    app.windows().iter().map(|w| w.title()).collect::<Vec<_>>()
                )
            })
    }
    pub(crate) fn capture(window: &gtk::Window, name: &str) {
        settle();
        if let Ok(dir) = env::var("OUTPOST_UI_REVIEW_DIR") {
            fs::create_dir_all(&dir).unwrap();
            let paint = gtk::WidgetPaintable::new(Some(window));
            let snapshot = gtk::Snapshot::new();
            paint.snapshot(&snapshot, window.width() as f64, window.height() as f64);
            window
                .renderer()
                .unwrap()
                .render_texture(snapshot.to_node().unwrap(), None)
                .save_to_png(PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap();
        }
    }

    #[test]
    #[ignore = "requires isolated native GTK display"]
    fn native_overview_status_popovers() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.StatusTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 0);
        for w in app.windows() {
            w.close();
        }
        present_status(&app);
        settle();
        let window = window(&app, "Outpost Overview Status");
        window.fullscreen();
        settle();
        let row = window.child().unwrap();
        let mut child = row.first_child();
        let mut count = 0;
        while let Some(widget) = child {
            let button = widget.clone().downcast::<Button>().unwrap();
            assert!(button.has_css_class("outpost-overview-status-button"));
            click(&window, &button);
            settle();
            let popup = descendants(button.upcast_ref())
                .into_iter()
                .find_map(|w| w.downcast::<gtk::Popover>().ok())
                .unwrap();
            assert!(popup.is_mapped());
            assert_eq!(popup.position(), gtk::PositionType::Bottom);
            popup.popdown();
            count += 1;
            child = widget.next_sibling();
        }
        assert_eq!(count, 4);
        window.close();
    }

    #[test]
    #[ignore = "requires tools/test-overview-ui.sh: private Wayland display and real pointer/key input"]
    fn native_overview_controls() {
        gtk::init().unwrap();
        let commands = Arc::new(Mutex::new(Vec::<String>::new()));
        let done = Arc::new(AtomicBool::new(false));
        let listener = std::os::unix::net::UnixListener::bind(outpost_tokens::runtime_path(
            CONTROL_SOCKET_FILE,
        ))
        .unwrap();
        listener.set_nonblocking(true).unwrap();
        let received = commands.clone();
        let stopped = done.clone();
        let server = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = String::new();
                    stream.read_to_string(&mut request).unwrap();
                    received.lock().unwrap().push(request.clone());
                    if request == "v1 system-settings\n" {
                        fs::write(
                            outpost_tokens::runtime_path("outpost-system-settings-page"),
                            "about",
                        )
                        .unwrap();
                    }
                    let response = if request == "v1 overview-action restart\n" {
                        "error Restart is disabled for this test\n"
                    } else {
                        "ok\n"
                    };
                    stream.write_all(response.as_bytes()).unwrap();
                } else {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        });
        let app = Application::builder()
            .application_id("org.resf.outpost.OverviewTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        // Reuse production resource/theme initialization; close its initial Settings.
        build_ui(&app, 0);
        for w in app.windows() {
            w.close();
        }
        present(&app);
        settle();
        let footer = window(&app, "Outpost Overview");
        for width in [320, 540] {
            let (minimum, _, _, _) = footer.measure(Orientation::Vertical, width);
            assert!(
                minimum <= 64,
                "footer minimum {minimum}px exceeds its 64px output allocation at width {width}"
            );
        }
        assert!(
            footer.height() <= 64,
            "footer must fit its compositor allocation"
        );
        footer.close();
        assert!(
            footer.is_visible(),
            "closing a desktop control must not remove the footer"
        );
        capture(&footer, "footer");
        // Fullscreen gives the private input driver a known (0,0) surface origin.
        footer.fullscreen();
        settle();
        let new = button(&footer, "New Workspace");
        let settings = button(&footer, "Settings");
        let power = button(&footer, "Power");
        let np = point(&footer, &new);
        let sp = point(&footer, &settings);
        pointer(np, 0);
        assert!(!new.state_flags().contains(gtk::StateFlags::ACTIVE));
        assert!(commands.lock().unwrap().is_empty());
        pointer(np, 1);
        assert!(new.state_flags().contains(gtk::StateFlags::ACTIVE));
        assert!(
            commands.lock().unwrap().is_empty(),
            "mouse down must not activate"
        );
        pointer(sp, 1);
        pointer(sp, 0);
        assert!(
            commands.lock().unwrap().is_empty(),
            "release over another button cancels"
        );
        pointer(np, 1);
        pointer((4, 4), 1);
        pointer((4, 4), 0);
        assert!(
            commands.lock().unwrap().is_empty(),
            "release outside cancels"
        );
        click(&footer, &new);
        assert_eq!(
            *commands.lock().unwrap(),
            ["v1 overview-action new-workspace\n"]
        );
        click(&footer, &settings);
        assert!(
            app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("Outpost Global Settings"))
        );
        key(0xff1b, true);
        key(0xff1b, false);
        assert!(
            !app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("Outpost Global Settings"))
        );
        footer.present();
        footer.fullscreen();
        settle();
        click(&footer, &power);
        let panel = window(&app, "Power and session");
        assert!(panel.is_modal());
        capture(&panel, "power");
        panel.fullscreen();
        settle();
        let lock = button(&panel, "Lock");
        let lp = point(&panel, &lock);
        let before = commands.lock().unwrap().len();
        pointer(lp, 0);
        pointer(lp, 1);
        assert_eq!(commands.lock().unwrap().len(), before);
        pointer((1, 1), 1);
        pointer((1, 1), 0);
        assert_eq!(commands.lock().unwrap().len(), before);
        // Native keyboard traversal and Space activation; no hand-built widget state.
        lock.grab_focus();
        key(0x20, true);
        assert_eq!(
            commands.lock().unwrap().len(),
            before,
            "Space down must not activate"
        );
        key(0x20, false);
        assert_eq!(
            commands.lock().unwrap().last().unwrap(),
            "v1 overview-action lock\n"
        );
        assert!(
            !app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("Power and session"))
        );
        footer.present();
        footer.fullscreen();
        settle();
        click(&footer, &power);
        let panel = window(&app, "Power and session");
        panel.fullscreen();
        settle();
        let restart = button(&panel, "Restart");
        click(&panel, &restart);
        assert!(restart.is_sensitive(), "failed action must permit retry");
        assert!(descendants(panel.upcast_ref()).iter().any(|w| {
            w.clone()
                .downcast::<Label>()
                .is_ok_and(|l| l.text() == "Restart is disabled for this test" && l.is_visible())
        }));
        let cancel = button(&panel, "Cancel");
        cancel.grab_focus();
        key(0xff09, true);
        key(0xff09, false);
        assert!(!cancel.has_focus(), "Tab moves native focus");
        key(0xff1b, true);
        key(0xff1b, false);
        assert!(
            !app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("Power and session"))
        );
        let recorded = commands.lock().unwrap().clone();
        let actions: Vec<_> = recorded
            .iter()
            .filter(|command| !command.starts_with("v1 application-notification "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            actions,
            [
                "v1 overview-action new-workspace\n",
                "v1 system-settings\n",
                "v1 overview-action lock\n",
                "v1 overview-action restart\n",
            ],
            "cancel and hover dispatch no actions"
        );
        let panels = || {
            let windows = app.windows().into_iter();
            windows
                .filter(|w| w.title().as_deref() == Some("Power and session"))
                .count()
        };
        let parent = footer.clone().downcast::<ApplicationWindow>().unwrap();
        power_dialog(&parent, Some("This computer cannot sleep"));
        let panel = window(&app, "Power and session");
        assert!(!button(&panel, "Suspend").is_sensitive());
        panel.close();
        settle();
        power_dialog(&parent, None);
        let panel = window(&app, "Power and session");
        panel.fullscreen();
        settle();
        let before = commands.lock().unwrap().len();
        click(&panel, &button(&panel, "Suspend"));
        assert_eq!(
            commands.lock().unwrap()[before..],
            ["v1 overview-action suspend\n"]
        );
        assert_eq!(panels(), 0);
        // A short power press arrives as a compositor runtime-file request.
        fs::write(outpost_tokens::runtime_path("outpost-power-dialog"), b"").unwrap();
        settle();
        assert!(window(&app, "Power and session").is_modal());
        assert!(
            !outpost_tokens::runtime_path("outpost-power-dialog").exists(),
            "the request is one-shot and must be consumed"
        );
        for w in app.windows() {
            w.close();
        }
        settle();
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
}
