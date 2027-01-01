//! Per-Workspace rail layout using the existing native surface and preference path.
use super::*;
use outpost_tokens::{RAIL_MAX_WIDTH, RAIL_MIN_WIDTH};
use std::cell::RefCell;

pub(super) fn configuration(workspace: usize) -> (String, i32) {
    let text = read_preferences().unwrap_or_default();
    let edge = scoped_preference(&text, workspace, "rail-edge")
        .filter(|s| matches!(s.as_str(), "left" | "right" | "top" | "bottom"))
        .unwrap_or_else(|| "bottom".into());
    let size = scoped_preference(&text, workspace, "rail-size")
        .and_then(|s| s.parse::<i32>().ok())
        .and_then(outpost_tokens::saved_rail_width)
        .unwrap_or(RAIL_WIDTH);
    (edge, size)
}

pub fn controls(workspace: usize) -> GtkBox {
    let (edge, size) = configuration(workspace);
    let content = GtkBox::new(Orientation::Vertical, 12);
    content.append(&setting_dropdown_row(
        "Rail location",
        "Choose an edge for this Workspace's rail.",
        [
            ("Left", "left"),
            ("Right", "right"),
            ("Top", "top"),
            ("Bottom", "bottom"),
        ]
        .map(|(title, value)| (title, format!("v1 rail-edge {value}\n"), edge == value)),
    ));
    content.append(&setting_choice_row(
        "Rail size",
        "Small, Medium (default), or Large.",
        [
            ("Small", RAIL_MIN_WIDTH),
            ("Medium", RAIL_WIDTH),
            ("Large", RAIL_MAX_WIDTH),
        ]
        .map(|(label, width)| (label, format!("v1 rail-size {width}\n"), size == width)),
    ));
    let style = setting_choice_row(
        "Running windows",
        "Icons or window titles. Buttons shrink to fit the rail.",
        [
            (
                "Icons",
                "v1 rail-items icons\n".to_owned(),
                !labeled_buttons(workspace),
            ),
            (
                "Labels",
                "v1 rail-items labels\n".to_owned(),
                labeled_buttons(workspace),
            ),
        ],
    );
    style.set_visible(matches!(edge.as_str(), "top" | "bottom"));
    for path in [preferences_path(), std::path::PathBuf::from(outpost_platform::config::SYSTEM)] {
        if let Some(parent) = path.parent()
            && let Ok(monitor) = gio::File::for_path(parent)
                .monitor_directory(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
        {
            let weak = style.downgrade();
            monitor.connect_changed(move |_, file, _, _| {
                if file.path().as_deref() == Some(path.as_path())
                    && let Some(style) = weak.upgrade()
                {
                    style.set_visible(matches!(configuration(workspace).0.as_str(), "top" | "bottom"));
                }
            });
            style.connect_destroy(move |_| { monitor.cancel(); });
        }
    }
    content.append(&style);
    content
}

pub struct Layout {
    pub rail: GtkBox,
    pub running: rail_strip::RailStrip,
    pub spacer: GtkBox,
    pub status: GtkBox,
    pub tray: GtkBox,
    pub separator: Separator,
    pub clock_separator: Separator,
    pub panels: Vec<ui::PanelButton>,
}

pub fn watch(workspace: usize, window: &ApplicationWindow, layout: Layout) {
    let provider = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &gtk::prelude::WidgetExt::display(window),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_USER + 2,
    );
    let weak = window.downgrade();
    let previous = Rc::new(RefCell::new(None));
    let apply = Rc::new(move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let config = (configuration(workspace), labeled_buttons(workspace));
        if previous.borrow().as_ref() == Some(&config) {
            return;
        }
        *previous.borrow_mut() = Some(config.clone());
        let ((edge, size), labels) = config;
        let horizontal = matches!(edge.as_str(), "top" | "bottom");
        let orientation = if horizontal {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        };
        for panel in &layout.panels {
            panel.refresh_size();
            panel.popover().set_position(match edge.as_str() {
                "right" => PositionType::Left,
                "top" => PositionType::Bottom,
                "bottom" => PositionType::Top,
                _ => PositionType::Right,
            });
        }
        for container in [&layout.rail, &layout.status, &layout.tray] {
            container.set_orientation(orientation);
        }
        for separator in [&layout.separator, &layout.clock_separator] {
            separator.set_orientation(if horizontal {
                Orientation::Vertical
            } else {
                Orientation::Horizontal
            });
        }
        layout.clock_separator.set_size_request(
            if horizontal { 1 } else { 24 },
            if horizontal { 24 } else { 1 },
        );
        layout.clock_separator.set_halign(Align::Center);
        layout.clock_separator.set_valign(Align::Center);
        layout.spacer.set_hexpand(false);
        layout.spacer.set_vexpand(false);
        layout.rail.set_size_request(
            if horizontal { -1 } else { size },
            if horizontal { size } else { -1 },
        );
        layout.status.set_size_request(-1, -1);
        layout.tray.set_size_request(-1, -1);
        layout.status.set_halign(if horizontal {
            Align::Fill
        } else {
            Align::Center
        });
        layout.status.set_valign(if horizontal {
            Align::Center
        } else {
            Align::Fill
        });
        layout.tray.set_halign(Align::Center);
        layout.tray.set_valign(Align::Center);
        for panel in &layout.panels {
            let button = panel.widget();
            if button.has_css_class("outpost-date-button")
                && let Some(clock) = button.child().and_downcast::<GtkBox>()
            {
                clock.set_orientation(orientation);
                clock.set_spacing(if horizontal { 10 } else { 3 });
                clock.set_margin_start(if horizontal { 6 } else { 0 });
                clock.set_margin_end(if horizontal { 6 } else { 0 });
                clock.set_margin_top(if horizontal { 0 } else { 4 });
                clock.set_margin_bottom(if horizontal { 0 } else { 4 });
                ui::refresh_rail_clock(&clock);
            }
        }
        let ratio = size as f64 / RAIL_WIDTH as f64;
        let padding = (6.0 * ratio).floor() as i32;
        let target = size - 2 * padding;
        let status_target = (28.0 * ratio).round() as i32;
        let icon = icon_size(size, 24);
        let status_icon = icon_size(size, 20);
        provider.load_from_data(&format!(".outpost-rail {{ padding: {padding}px; }} .outpost-rail > button, .outpost-rail .outpost-running-windows > button {{ min-width: {target}px; min-height: {target}px; }} .outpost-rail button.outpost-status-button {{ min-width: {status_target}px; min-height: {status_target}px; }} .outpost-rail button.outpost-date-button {{ padding: 0px 2px; }} .outpost-rail .outpost-date-day {{ font-size: {}px; }} .outpost-rail .outpost-date-time {{ font-size: {}px; }}", if horizontal { 11.0 } else { (9.0*ratio).round() }, if horizontal { 14.0 } else { (11.0*ratio).round() }));
        fn resize_icons(widget: &gtk::Widget, normal: i32, small: i32, status: bool) {
            if widget.is::<Button>() {
                widget.set_size_request(-1, -1);
            }
            if widget.is::<gtk::Popover>() {
                return;
            }
            let status = status || widget.has_css_class("outpost-status-button");
            if let Some(image) = widget.downcast_ref::<Image>() {
                image.set_pixel_size(if status { small } else { normal });
            }
            let mut child = widget.first_child();
            while let Some(current) = child {
                child = current.next_sibling();
                resize_icons(&current, normal, small, status);
            }
        }
        resize_icons(layout.rail.upcast_ref(), icon, status_icon, false);
        layout
            .running
            .configure(horizontal, if horizontal && labels { 220 } else { target });
        for button in layout.running.buttons() {
            apply_running_style(&button, horizontal && labels, icon);
        }
        // A compositor configure can arrive before the preference monitor has
        // reduced GTK's minimum size. Reassert the desired toplevel size after
        // updating the widgets, rather than retaining that larger allocation.
        let display = gtk::prelude::WidgetExt::display(&window);
        let monitor = window
            .surface()
            .and_then(|surface| display.monitor_at_surface(&surface))
            .or_else(|| {
                display
                    .monitors()
                    .item(0)
                    .and_downcast::<gtk::gdk::Monitor>()
            });
        if let Some(monitor) = monitor {
            let output = monitor.geometry();
            window.set_default_size(
                if horizontal { output.width() } else { size },
                if horizontal { size } else { output.height() },
            );
        }
        window.queue_resize();
    });
    apply();
    for path in [preferences_path(), std::path::PathBuf::from(outpost_platform::config::SYSTEM)] {
        if let Some(parent) = path.parent()
            && let Ok(monitor) = gio::File::for_path(parent)
                .monitor_directory(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
        {
            let retained = monitor.clone();
            let apply = Rc::clone(&apply);
            monitor.connect_changed(move |_, file, _, _| {
                let _ = &retained;
                if file.path().as_deref() == Some(path.as_path()) {
                    apply();
                }
            });
        }
    }
}

// Keep small rails legible; even logical sizes avoid arbitrary one-pixel steps
// through the symbolic icon theme. GTK still renders at the output scale.
fn icon_size(rail_size: i32, minimum: i32) -> i32 {
    ((minimum as f64 * rail_size as f64 / RAIL_WIDTH as f64 / 2.0).round() as i32 * 2).max(minimum)
}

fn labeled_buttons(workspace: usize) -> bool {
    scoped_preference(
        &read_preferences().unwrap_or_default(),
        workspace,
        "rail-items",
    )
    .is_some_and(|value| value == "labels")
}

fn apply_running_style(button: &Button, labels: bool, icon_size: i32) {
    // Fill the allocated slot even when the title is shorter than its width.
    button.set_halign(Align::Fill);
    if labels {
        button.add_css_class("outpost-labeled-window");
    } else {
        button.remove_css_class("outpost-labeled-window");
    }
    if let Some(content) = button.child().and_downcast::<GtkBox>() {
        content.set_halign(if labels { Align::Fill } else { Align::Center });
        if let Some(image) = content.first_child().and_downcast::<Image>() {
            image.set_pixel_size(icon_size);
        }
        if let Some(label) = content.last_child().and_downcast::<Label>() {
            label.set_visible(labels);
        }
    }
}

pub fn running_style(workspace: usize) -> (bool, i32) {
    let (edge, size) = configuration(workspace);
    (
        matches!(edge.as_str(), "top" | "bottom") && labeled_buttons(workspace),
        icon_size(size, 24),
    )
}

pub fn update_running_button(button: &Button, icon: &str, title: &str, style: (bool, i32)) {
    let content = button.child().and_downcast::<GtkBox>().unwrap_or_else(|| {
        let content = GtkBox::new(Orientation::Horizontal, 8);
        content.append(&Image::new());
        let label = Label::new(None);
        label.set_ellipsize(pango::EllipsizeMode::End);
        label.set_width_chars(0);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        content.append(&label);
        button.set_child(Some(&content));
        content
    });
    content
        .first_child()
        .and_downcast::<Image>()
        .unwrap()
        .set_icon_name(Some(icon));
    let title = if title.trim().is_empty() {
        "Application window"
    } else {
        title
    };
    content
        .last_child()
        .and_downcast::<Label>()
        .unwrap()
        .set_text(title);
    button.set_tooltip_text(Some(title));
    button.add_css_class("outpost-running-window");
    apply_running_style(button, style.0, style.1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::tests::{capture, descendants, settle, window};

    fn refresh_running_windows(workspace: usize, container: &rail_strip::RailStrip, path: &Path) {
        update_running_windows(workspace, container, path, &mut Default::default());
    }

    #[test]
    fn small_rail_icons_remain_readable() {
        for size in RAIL_MIN_WIDTH..=RAIL_MAX_WIDTH {
            for minimum in [20, 24] {
                let pixels = icon_size(size, minimum);
                assert!(pixels >= minimum);
                assert_eq!(pixels % 2, 0);
                assert!(pixels <= size - 12);
            }
        }
    }

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn native_rail_labels_fit_and_focus_preserves_positions() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.RailLabelsTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        fs::create_dir_all(preferences_path().parent().unwrap()).unwrap();
        let path = window_state_path(1);
        let state = |count: u64, reverse: bool| {
            let mut ids: Vec<_> = (1..=count).collect();
            if reverse {
                ids.reverse();
            }
            format!(
                "v2\n{}",
                ids.into_iter()
                    .map(|id| format!(
                        "{id}\toutpost-terminal-symbolic\t{}\t{}\n",
                        if reverse && id == 1 {
                            "focused"
                        } else {
                            "visible"
                        },
                        if id == 3 {
                            "Editor".to_owned()
                        } else {
                            format!("Terminal {id} — a long window title to ellipsize")
                        }
                    ))
                    .collect::<String>()
            )
        };
        fs::write(
            preferences_path(),
            "workspace.1.rail-edge=bottom\nworkspace.1.rail-items=labels\n",
        )
        .unwrap();
        fs::write(&path, state(3, false)).unwrap();
        build_ui(&app, 1);
        settle();
        let w = window(&app, "Outpost Shell Workspace 1");
        let strip = descendants(&w.child().unwrap())
            .into_iter()
            .find_map(|widget| widget.downcast::<rail_strip::RailStrip>().ok())
            .unwrap();
        let buttons = strip.buttons();
        assert_eq!(buttons.len(), 3);
        let bounds: Vec<_> = buttons
            .iter()
            .map(|button| button.compute_bounds(&strip).unwrap())
            .collect();
        for pair in bounds.windows(2) {
            assert!(
                (pair[0].width() - pair[1].width()).abs() <= 1.0,
                "short and long titles must fill equal slots: {pair:?}"
            );
            let gap = pair[1].x() - pair[0].x() - pair[0].width();
            assert!((gap - 4.0).abs() <= 1.0, "consistent compact gap: {gap}");
        }
        let control = controls(1);
        let style = control.last_child().unwrap();
        assert!(style.is_visible());
        let option_labels: Vec<_> = descendants(&style)
            .into_iter()
            .filter_map(|widget| widget.downcast::<Label>().ok())
            .map(|label| label.text().to_string())
            .collect();
        assert!(option_labels.iter().any(|label| label == "Labels"));
        assert!(!option_labels.iter().any(|label| label == "Labeled buttons"));
        for button in &buttons {
            assert!(button.has_css_class("outpost-labeled-window"));
            assert!(button.child().unwrap().last_child().unwrap().is_visible());
        }
        capture(&w, "rail-labeled-buttons");
        fs::write(&path, state(3, true)).unwrap();
        settle();
        assert_eq!(strip.buttons(), buttons);
        for (button, before) in buttons.iter().zip(bounds) {
            assert_eq!(button.compute_bounds(&strip).unwrap(), before);
            let center = gtk::graphene::Point::new(
                before.x() + before.width() / 2.0,
                before.y() + before.height() / 2.0,
            );
            let picked = strip
                .pick(
                    center.x() as f64,
                    center.y() as f64,
                    gtk::PickFlags::DEFAULT,
                )
                .unwrap();
            assert!(picked == *button.upcast_ref::<gtk::Widget>() || picked.is_ancestor(button));
        }
        // Opening/closing other windows must retain each surviving button.
        for count in [40, 200, 2] {
            fs::write(&path, state(count, true)).unwrap();
            settle();
            assert_eq!(strip.buttons()[0], buttons[0]);
            assert_eq!(strip.buttons()[1], buttons[1]);
            let mut end = 0.0;
            for button in strip.buttons() {
                let bounds = button.compute_bounds(&strip).unwrap();
                assert!(bounds.x() >= end - 0.1);
                end = bounds.x() + bounds.width();
                assert!(
                    end <= strip.width() as f32 + 0.1,
                    "buttons must fit: {end} > {}",
                    strip.width()
                );
                let picked = strip
                    .pick(
                        (bounds.x() + bounds.width() / 2.0) as f64,
                        (bounds.y() + bounds.height() / 2.0) as f64,
                        gtk::PickFlags::DEFAULT,
                    )
                    .unwrap();
                assert!(
                    picked == *button.upcast_ref::<gtk::Widget>() || picked.is_ancestor(&button),
                    "compressed button must keep its pointer target"
                );
            }
            if count == 40 {
                capture(&w, "rail-labeled-buttons-crowded");
            }
        }
        for edge in ["left", "right", "top", "bottom"] {
            fs::write(
                preferences_path(),
                format!("workspace.1.rail-edge={edge}\nworkspace.1.rail-items=labels\n"),
            )
            .unwrap();
            settle();
            let horizontal = matches!(edge, "top" | "bottom");
            assert_eq!(style.is_visible(), horizontal);
            for button in strip.buttons() {
                assert_eq!(button.has_css_class("outpost-labeled-window"), horizontal);
                assert_eq!(
                    button.child().unwrap().last_child().unwrap().is_visible(),
                    horizontal
                );
            }
        }
        fs::write(
            preferences_path(),
            "workspace.1.rail-edge=bottom\nworkspace.1.rail-items=icons\n",
        )
        .unwrap();
        settle();
        assert!(!strip.buttons()[0].has_css_class("outpost-labeled-window"));
        capture(&w, "rail-icons");
        w.close();
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn native_battery_icon_tracks_capacity_charging_and_removal() {
        gtk::init().unwrap();
        let root = outpost_tokens::runtime_path("battery-icon-fixture");
        let battery = root.join("BAT0");
        fs::create_dir_all(&battery).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        let button = ui::icon_button("outpost-battery-symbolic", "Battery");
        let image = button.child().and_downcast::<Image>().unwrap();
        for (percent, status, icon) in [
            (12, "Discharging", "outpost-battery-level-10-symbolic"),
            (62, "Charging", "outpost-battery-level-60-charging-symbolic"),
            (100, "Full", "outpost-battery-level-100-charged-symbolic"),
        ] {
            fs::write(battery.join("capacity"), percent.to_string()).unwrap();
            fs::write(battery.join("status"), status).unwrap();
            refresh_battery_icon(&button, &read_battery_state(&root));
            assert_eq!(image.icon_name().as_deref(), Some(icon));
            assert!(
                button
                    .tooltip_text()
                    .unwrap()
                    .contains(&format!("{percent}%"))
            );
        }
        fs::remove_dir_all(&battery).unwrap();
        refresh_battery_icon(&button, &read_battery_state(&root));
        assert_eq!(
            image.icon_name().as_deref(),
            Some("outpost-ac-adapter-symbolic")
        );
        fs::remove_dir_all(&root).unwrap();
        refresh_battery_icon(&button, &read_battery_state(&root));
        assert_eq!(
            image.icon_name().as_deref(),
            Some("outpost-battery-missing-symbolic")
        );
        assert_eq!(
            button.tooltip_text().as_deref(),
            Some("Battery information unavailable")
        );
    }

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn native_volume_icon_tracks_published_sink_state() {
        gtk::init().unwrap();
        let button = ui::icon_button("outpost-audio-symbolic", "Audio");
        watch_audio_icon(&button);
        let image = button.child().and_downcast::<Image>().unwrap();
        let path = outpost_tokens::runtime_path("outpost-audio-state");
        for (state, icon) in [
            ("Volume: 0.20", "outpost-audio-volume-low-symbolic"),
            ("Volume: 0.50", "outpost-audio-volume-medium-symbolic"),
            ("Volume: 0.90", "outpost-audio-volume-high-symbolic"),
            (
                "Volume: 0.90 [MUTED]",
                "outpost-audio-volume-muted-symbolic",
            ),
            ("Volume: 0.00", "outpost-audio-volume-zero-symbolic"),
        ] {
            fs::write(&path, state).unwrap();
            settle();
            assert_eq!(image.icon_name().as_deref(), Some(icon));
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires isolated GTK display"]
    fn native_running_window_hover_commands_preserve_click_activation() {
        use std::os::unix::net::UnixListener;
        gtk::init().unwrap();
        let socket = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
        assert!(!socket.exists(), "never replace a running control socket");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let mut commands = Vec::new();
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while commands.len() < 5 && std::time::Instant::now() < until {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut command = String::new();
                        stream.read_to_string(&mut command).unwrap();
                        commands.push(command);
                        stream.write_all(b"ok\n").unwrap();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("{error}"),
                }
            }
            commands
        });
        let path = outpost_tokens::runtime_path("hover-test-windows");
        fs::write(&path, "v2\n1\toutpost-terminal-symbolic\tvisible\tTerminal — build\n2\toutpost-terminal-symbolic\tfocused\tTerminal — logs\n").unwrap();
        let container = rail_strip::RailStrip::new();
        refresh_running_windows(1, &container, &path);
        let button = container
            .first_child()
            .unwrap()
            .downcast::<Button>()
            .unwrap();
        assert_eq!(button.tooltip_text().as_deref(), Some("Terminal — build"));
        assert_eq!(
            button.next_sibling().unwrap().tooltip_text().as_deref(),
            Some("Terminal — logs")
        );
        let controllers = button.observe_controllers();
        let hover = (0..controllers.n_items())
            .find_map(|i| {
                controllers
                    .item(i)
                    .and_downcast::<gtk::EventControllerMotion>()
            })
            .unwrap();
        hover.emit_by_name::<()>("enter", &[&0.0f64, &0.0f64]);
        hover.emit_by_name::<()>("leave", &[]);
        hover.emit_by_name::<()>("enter", &[&0.0f64, &0.0f64]);
        button.emit_clicked();
        hover.emit_by_name::<()>("leave", &[]);
        assert_eq!(
            server.join().unwrap(),
            [
                "v1 preview-window 1 1\n",
                "v1 preview-window 1 none\n",
                "v1 preview-window 1 1\n",
                "v1 activate-window 1 1\n",
                "v1 preview-window 1 none\n"
            ]
        );
        fs::remove_file(socket).unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires private tools/test-overview-ui.sh"]
    fn native_running_window_focus_updates_without_replacing_buttons() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.RailFocusTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 1);
        for window in app.windows() {
            window.close();
        }
        let path = outpost_tokens::runtime_path("rail-focus-test");
        let container = rail_strip::RailStrip::new();
        fs::write(&path, "v2\n1\toutpost-files-symbolic\tfocused\tFiles\n2\toutpost-search-symbolic\tvisible\tSearch\n").unwrap();
        refresh_running_windows(1, &container, &path);
        let first = container.first_child().unwrap();
        let second = first.next_sibling().unwrap();
        assert!(first.has_css_class("window-focused"));
        assert!(!second.has_css_class("window-focused"));
        fs::write(&path, "v2\n2\toutpost-search-symbolic\tfocused\tSearch\n1\toutpost-files-symbolic\tminimized\tFiles\n").unwrap();
        refresh_running_windows(1, &container, &path);
        assert_eq!(container.first_child(), Some(first.clone()));
        assert_eq!(first.next_sibling(), Some(second.clone()));
        assert!(!first.has_css_class("window-focused"));
        assert!(first.has_css_class("minimized"));
        assert!(second.has_css_class("window-focused"));
        fs::write(&path, "v2\n1\toutpost-files-symbolic\tvisible\tFiles\n2\toutpost-search-symbolic\tvisible\tSearch\n").unwrap();
        refresh_running_windows(1, &container, &path);
        assert!(!first.has_css_class("minimized"));
        assert!(!second.has_css_class("window-focused"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires private tools/test-overview-ui.sh"]
    fn native_size_choices() {
        use crate::overview::tests::{button, click, point, pointer};
        use std::sync::{Arc, Mutex};
        gtk::init().unwrap();
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let received = requests.clone();
        let listener = std::os::unix::net::UnixListener::bind(outpost_tokens::runtime_path(
            CONTROL_SOCKET_FILE,
        ))
        .unwrap();
        let server = std::thread::spawn(move || {
            let mut index = 0;
            while index < 3 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = String::new();
                stream.read_to_string(&mut request).unwrap();
                if !request.starts_with("v1 rail-size ") {
                    stream.write_all(b"ok\n").unwrap();
                    continue;
                }
                received.lock().unwrap().push(request);
                stream
                    .write_all(if index == 2 {
                        b"error Test rejection\n"
                    } else {
                        b"ok\n"
                    })
                    .unwrap();
                index += 1;
            }
        });
        let app = Application::builder()
            .application_id("org.resf.outpost.RailChoicesTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 1);
        for w in app.windows() {
            w.close();
        }
        fs::create_dir_all(preferences_path().parent().unwrap()).unwrap();
        fs::write(preferences_path(), "workspace.1.rail-size=56\n").unwrap();
        let content = controls(1);
        content.set_valign(Align::Center);
        content.set_margin_start(80);
        content.set_margin_end(80);
        assert!(
            !descendants(content.upcast_ref())
                .iter()
                .any(|w| w.is::<GtkScale>())
        );
        let w = ApplicationWindow::builder()
            .application(&app)
            .child(&content)
            .build();
        w.fullscreen();
        w.present();
        settle();
        let w: gtk::Window = w.upcast();
        let small = button(&w, "Small");
        let medium = button(&w, "Medium");
        let large = button(&w, "Large");
        let selected = |b: &Button| b.downcast_ref::<ToggleButton>().unwrap().is_active();
        assert!(selected(&medium));
        capture(&w, "rail-size-choices");
        let p = point(&w, &large);
        pointer(p, 0);
        pointer(p, 1);
        assert!(requests.lock().unwrap().is_empty());
        pointer(p, 0);
        settle();
        assert!(selected(&large));
        click(&w, &small);
        settle();
        assert!(selected(&small));
        click(&w, &medium);
        settle();
        assert!(
            selected(&small),
            "rejected choice must restore the accepted preset"
        );
        assert!(!selected(&medium));
        assert_eq!(
            *requests.lock().unwrap(),
            [
                "v1 rail-size 68\n",
                "v1 rail-size 44\n",
                "v1 rail-size 56\n"
            ]
        );
        server.join().unwrap();
        w.close();
        settle();
    }

    #[test]
    #[ignore = "requires private tools/test-overview-ui.sh"]
    fn native_rail_shrinks_with_settings_open() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.RailResizeTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let path = preferences_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "workspace.1.rail-edge=top\nworkspace.1.rail-size=68\n",
        )
        .unwrap();
        build_ui(&app, 1);
        let w = window(&app, "Outpost Shell Workspace 1");
        // Simulate the initial compositor allocation only. Subsequent changes
        // must converge without the test repairing GTK's preferred size.
        w.set_default_size(1280, 68);
        settle();
        let rail = w.child().unwrap();
        let popup = descendants(&rail)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Popover>().ok())
            .find(|p| p.parent().and_then(|w| w.tooltip_text()).as_deref() == Some("Settings"))
            .unwrap();
        popup.popup();
        settle();
        for size in [44, 68, 44, 56, 44] {
            fs::write(
                &path,
                format!("workspace.1.rail-edge=top\nworkspace.1.rail-size={size}\n"),
            )
            .unwrap();
            settle();
            assert_eq!(
                w.height(),
                size,
                "live rail must adopt the latest thickness"
            );
            assert!(popup.is_mapped());
            for button in descendants(&rail)
                .iter()
                .filter(|w| w.is::<Button>() && w.parent().as_ref() == Some(&rail))
            {
                let bounds = button.compute_bounds(&w).unwrap();
                assert!(bounds.y() >= 0.0 && bounds.y() + bounds.height() <= size as f32);
            }
        }
        capture(&w, "rail-live-shrink");
        for window in app.windows() {
            window.close();
        }
        settle();
    }

    #[test]
    #[ignore = "requires private tools/test-overview-ui.sh"]
    fn native_rail_edges_and_sizes() {
        gtk::init().unwrap();
        let app = Application::builder()
            .application_id("org.resf.outpost.RailTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        let path = preferences_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "workspace.1.rail-edge=left\nworkspace.1.rail-size=56\n",
        )
        .unwrap();
        build_ui(&app, 1);
        settle();
        let w = window(&app, "Outpost Shell Workspace 1");
        for edge in ["left", "right", "top", "bottom"] {
            for size in [RAIL_MIN_WIDTH, RAIL_WIDTH, RAIL_MAX_WIDTH] {
                fs::write(
                    &path,
                    format!("workspace.1.rail-edge={edge}\nworkspace.1.rail-size={size}\n"),
                )
                .unwrap();
                settle();
                let horizontal = matches!(edge, "top" | "bottom");

                let rail = w.child().unwrap().downcast::<GtkBox>().unwrap();
                assert_eq!(
                    rail.orientation(),
                    if horizontal {
                        Orientation::Horizontal
                    } else {
                        Orientation::Vertical
                    }
                );
                let actual = if horizontal { w.height() } else { w.width() };
                if actual > size {
                    for child in descendants(rail.upcast_ref())
                        .iter()
                        .filter(|w| w.is::<Button>())
                    {
                        eprintln!(
                            "rail fit: {:?} {}x{} minimum {:?}",
                            child.tooltip_text(),
                            child.width(),
                            child.height(),
                            child.measure(
                                if horizontal {
                                    Orientation::Vertical
                                } else {
                                    Orientation::Horizontal
                                },
                                -1
                            )
                        );
                    }
                }
                assert!(
                    actual <= size,
                    "{edge} requested {size}, allocated {actual}"
                );
                let controls = descendants(rail.upcast_ref());
                for icon in controls.iter().filter_map(|w| w.downcast_ref::<Image>()) {
                    let mut ancestor = icon.parent();
                    let mut in_popup = false;
                    while let Some(parent) = ancestor {
                        in_popup |= parent.is::<gtk::Popover>();
                        ancestor = parent.parent();
                    }
                    if in_popup {
                        continue;
                    }
                    let bounds = icon.compute_bounds(&w).unwrap();
                    let pixels = icon.pixel_size() as f32;
                    for origin in [
                        bounds.x() + (bounds.width() - pixels) / 2.0,
                        bounds.y() + (bounds.height() - pixels) / 2.0,
                    ] {
                        assert!(
                            (origin - origin.round()).abs() < 0.01,
                            "{edge}/{size}: icon lands between logical pixels at {origin}"
                        );
                    }
                }
                let divider = controls
                    .iter()
                    .find(|w| w.has_css_class("outpost-clock-divider"))
                    .unwrap();
                assert_eq!(
                    divider.downcast_ref::<Separator>().unwrap().orientation(),
                    if horizontal {
                        Orientation::Vertical
                    } else {
                        Orientation::Horizontal
                    }
                );
                assert!(divider.width() > 0 && divider.height() > 0);
                let date = controls
                    .iter()
                    .find(|w| w.has_css_class("outpost-date-button"))
                    .unwrap();
                let overview = controls
                    .iter()
                    .find(|w| w.tooltip_text().as_deref() == Some("Show Overview"))
                    .unwrap();
                let clock = date.clone().downcast::<Button>().unwrap().child().unwrap();
                let weekday = clock.first_child().unwrap().downcast::<Label>().unwrap();
                let calendar_date = weekday.next_sibling().unwrap();
                let time = calendar_date.next_sibling().unwrap();
                assert!(weekday.has_css_class("outpost-date-weekday"));
                assert!(!weekday.text().is_empty());
                let day_bounds = weekday.compute_bounds(date).unwrap();
                let date_bounds = calendar_date.compute_bounds(date).unwrap();
                let time_bounds = time.compute_bounds(date).unwrap();
                if horizontal {
                    assert!(day_bounds.x() + day_bounds.width() <= date_bounds.x());
                    assert!(date_bounds.x() + date_bounds.width() <= time_bounds.x());
                    assert!(weekday.text().ends_with('·'));
                } else {
                    assert!(day_bounds.y() + day_bounds.height() <= date_bounds.y());
                    assert!(date_bounds.y() + date_bounds.height() <= time_bounds.y());
                }
                assert!(day_bounds.y() >= 0.0);
                assert!(time_bounds.y() + time_bounds.height() <= date.height() as f32);
                let first = overview.compute_bounds(&w).unwrap();
                let last = date.compute_bounds(&w).unwrap();
                assert!(if horizontal {
                    last.x() > first.x()
                } else {
                    last.y() > first.y()
                });
                let expected = match edge {
                    "right" => PositionType::Left,
                    "top" => PositionType::Bottom,
                    "bottom" => PositionType::Top,
                    _ => PositionType::Right,
                };
                for popup in controls
                    .iter()
                    .filter(|w| {
                        w.has_css_class("outpost-panel")
                            || w.has_css_class("outpost-status-popover")
                    })
                    .filter_map(|w| w.downcast_ref::<gtk::Popover>())
                {
                    assert_eq!(popup.position(), expected);
                    if ["Files", "Settings", "Audio"].contains(
                        &popup
                            .parent()
                            .unwrap()
                            .tooltip_text()
                            .unwrap_or_default()
                            .as_str(),
                    ) {
                        popup.popup();
                        settle();
                        assert!(popup.is_mapped(), "{edge}/{size}: panel must remain open");
                        let monitor = popup
                            .display()
                            .monitors()
                            .item(0)
                            .and_downcast::<gtk::gdk::Monitor>()
                            .unwrap()
                            .geometry();
                        let available_height = monitor.height() - if horizontal { size } else { 0 };
                        assert!(
                            popup.height()
                                <= outpost_tokens::workflow_panel_height(available_height),
                            "{edge}/{size}: popup exceeds compositor height allowance"
                        );
                        popup.popdown();
                        settle();
                    }
                }
                if size == RAIL_WIDTH || size == RAIL_MIN_WIDTH {
                    capture(&w, &format!("rail-{edge}-{size}"));
                }
            }
        }
        for w in app.windows() {
            w.close();
        }
        settle();
    }
}
