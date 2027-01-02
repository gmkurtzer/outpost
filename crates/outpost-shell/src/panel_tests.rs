//! Native state restoration checks, run only on the isolated test display.
use super::*;

fn settle() {
    let until = std::time::Instant::now() + Duration::from_millis(350);
    while std::time::Instant::now() < until {
        while glib::MainContext::default().iteration(false) {}
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn descendants(widget: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut all = vec![widget.clone()];
    let mut child = widget.first_child();
    while let Some(item) = child {
        all.extend(descendants(&item));
        child = item.next_sibling();
    }
    all
}
fn show(panel: &GtkBox) -> gtk::Window {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&outpost_tokens::shell_stylesheet_for(Appearance::Dark));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    panel.add_css_class("outpost-panel-surface");
    let window = gtk::Window::builder()
        .default_width(1000)
        .default_height(650)
        .child(panel)
        .build();
    window.present();
    settle();
    window
}
fn detail_scroll(panel: &GtkBox) -> gtk::Adjustment {
    let stack = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Stack>().ok())
        .unwrap();
    stack
        .ancestor(ScrolledWindow::static_type())
        .unwrap()
        .downcast::<ScrolledWindow>()
        .unwrap()
        .vadjustment()
}
#[test]
#[ignore = "requires isolated native GTK display and config"]
fn settings_restore_page_and_scroll_after_reconstruction() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let (panel, select) = settings_panel_for(901, true);
    let window = show(&panel);
    select("input");
    settle();
    let scroll = detail_scroll(&panel);
    scroll.set_value(160.0);
    settle();
    let expected = scroll.value();
    assert!(expected > 20.0);
    select("about");
    settle();
    select("input");
    settle();
    assert!(
        (scroll.value() - expected).abs() < 1.0,
        "page switch lost scroll"
    );
    window.close();
    settle();
    let (panel, _) = settings_panel_for(902, true);
    let window = show(&panel);
    let stack = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Stack>().ok())
        .unwrap();
    assert_eq!(stack.visible_child_name().as_deref(), Some("input"));
    assert!(
        (detail_scroll(&panel).value() - expected).abs() < 1.0,
        "reopen lost scroll"
    );
    window.close();
    settle();
    let (workspace_panel, select) = settings_panel_for(902, false);
    assert!(
        descendants(workspace_panel.upcast_ref())
            .iter()
            .any(|widget| {
                widget
                    .clone()
                    .downcast::<Label>()
                    .is_ok_and(|label| label.text() == "Workspace Settings")
            })
    );
    let stack = descendants(workspace_panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Stack>().ok())
        .unwrap();
    assert_eq!(stack.visible_child_name().as_deref(), Some("appearance"));
    let window = show(&workspace_panel);
    for page in ["appearance", "workspace", "privacy"] {
        select(page);
        settle();
        assert_eq!(stack.visible_child_name().as_deref(), Some(page));
        overview::tests::capture(&window, &format!("workspace-settings-{page}"));
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and mock file service"]
fn files_restore_folder_sort_selection_and_scroll() {
    use std::os::unix::net::UnixListener;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let socket = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
    assert!(!socket.exists());
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let stopped = done.clone();
    let server = std::thread::spawn(move || {
        while !stopped.load(Ordering::Relaxed) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            let mut command = String::new();
            stream.read_to_string(&mut command).unwrap();
            let response = if command.contains(" locations ") {
                format!(
                    "ok\nlocation\t{}\t{}\tsystem\tdirectory\n",
                    file_client::drag_token(OsStr::new("Home")),
                    file_client::drag_token(OsStr::new("/home/test"))
                )
            } else if command.contains("2f676f6e65") {
                "error\tmissing\t4d697373696e67\n".to_owned()
            } else {
                let mut response = String::from("ok\n");
                for i in 0..80 {
                    response.push_str(&format!(
                        "entry\tfile\t{}\t{}\t{}\t0\t0\t420\t746578742f706c61696e\n",
                        file_client::drag_token(OsStr::new(&format!(
                            "/home/test/Documents/file-{i:02}"
                        ))),
                        file_client::drag_token(OsStr::new(&format!("file-{i:02}"))),
                        i
                    ));
                }
                response
            };
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let mut saved = panel_state::PanelState::load(903, "files-navigation");
    saved.set("folder", "/home/test/Documents");
    saved.save();
    let (panel, location, _, refresh) = files_panel(903);
    let window = show(&panel);
    refresh();
    settle();
    assert_eq!(location.text(), "/home/test/Documents");
    let view = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<ColumnView>().ok())
        .unwrap();
    let column = view
        .columns()
        .item(2)
        .unwrap()
        .downcast::<ColumnViewColumn>()
        .unwrap();
    view.sort_by_column(Some(&column), gtk::SortType::Descending);
    settle();
    let selection = view.model().unwrap().downcast::<SingleSelection>().unwrap();
    selection.set_selected(10);
    let selected = selection
        .selected_item()
        .unwrap()
        .downcast::<glib::BoxedAnyObject>()
        .unwrap()
        .borrow::<FileListItem>()
        .entry
        .path
        .clone();
    let scroll = view
        .ancestor(ScrolledWindow::static_type())
        .unwrap()
        .downcast::<ScrolledWindow>()
        .unwrap()
        .vadjustment();
    scroll.set_value(200.0);
    settle();
    let expected = scroll.value();
    assert!(expected > 0.0);
    window.close();
    settle();
    let (panel, location, _, refresh) = files_panel(903);
    let window = show(&panel);
    refresh();
    settle();
    assert_eq!(location.text(), "/home/test/Documents");
    let view = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<ColumnView>().ok())
        .unwrap();
    let selection = view.model().unwrap().downcast::<SingleSelection>().unwrap();
    assert_eq!(
        selection
            .selected_item()
            .unwrap()
            .downcast::<glib::BoxedAnyObject>()
            .unwrap()
            .borrow::<FileListItem>()
            .entry
            .path,
        selected
    );
    let sorter = view.sorter().unwrap();
    assert_eq!(
        sorter.property::<gtk::SortType>("primary-sort-order"),
        gtk::SortType::Descending
    );
    let scroll = view
        .ancestor(ScrolledWindow::static_type())
        .unwrap()
        .downcast::<ScrolledWindow>()
        .unwrap()
        .vadjustment();
    assert!(
        (scroll.value() - expected).abs() < 1.0,
        "reopen lost file scroll: {} != {expected}",
        scroll.value()
    );
    refresh();
    settle();
    assert_eq!(location.text(), "/home/test/Documents");
    if let Some(directory) = env::var_os("OUTPOST_UI_REVIEW_DIR") {
        fs::create_dir_all(&directory).unwrap();
        let snapshot = gtk::Snapshot::new();
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        paintable.snapshot(
            &snapshot,
            f64::from(window.width()),
            f64::from(window.height()),
        );
        window
            .renderer()
            .unwrap()
            .render_texture(snapshot.to_node().unwrap(), None)
            .save_to_png(PathBuf::from(directory).join("native-files-restored.png"))
            .unwrap();
    }
    view.sort_by_column(None::<&ColumnViewColumn>, gtk::SortType::Ascending);
    selection.unselect_all();
    window.close();
    settle();
    let state = panel_state::PanelState::load(903, "files-navigation");
    assert!(state.get("sort").is_none());
    assert!(state.get("selected").is_none());
    let mut missing = panel_state::PanelState::load(905, "files-navigation");
    missing.set("folder", "/gone");
    missing.save();
    let (panel, location, _, refresh) = files_panel(905);
    let window = show(&panel);
    refresh();
    settle();
    settle();
    assert_eq!(
        location.text(),
        "/home/test",
        "missing folder must fall back to Home"
    );
    window.close();
    settle();
    done.store(true, Ordering::Relaxed);
    server.join().unwrap();
    fs::remove_file(socket).unwrap();
}

#[test]
#[ignore = "requires isolated native GTK display and config"]
fn panel_resize_remembers_size_and_ignores_interior_drags() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let make = || {
        let surface = GtkBox::new(Orientation::Vertical, 0);
        let content = ScrolledWindow::new();
        content.set_child(Some(&Label::new(Some("Panel size review"))));
        surface.append(&content);
        ui::resizable_surface(&surface, &content, 904, "resize-test", false, (1120, 780));
        let window = show(&surface);
        (surface, content, window)
    };
    let (surface, _content, window) = make();
    let controllers = surface.observe_controllers();
    let gesture = (0..controllers.n_items())
        .find_map(|i| controllers.item(i).and_downcast::<gtk::GestureDrag>())
        .unwrap();
    let before = (surface.width(), surface.height());
    gesture.emit_by_name::<()>("drag-begin", &[&100.0_f64, &100.0_f64]);
    gesture.emit_by_name::<()>("drag-update", &[&-200.0_f64, &-100.0_f64]);
    gesture.emit_by_name::<()>("drag-end", &[&-200.0_f64, &-100.0_f64]);
    settle();
    assert_eq!((surface.width(), surface.height()), before);
    gesture.emit_by_name::<()>(
        "drag-begin",
        &[
            &f64::from(surface.width() - 1),
            &f64::from(surface.height() - 1),
        ],
    );
    gesture.emit_by_name::<()>("drag-update", &[&-200.0_f64, &-100.0_f64]);
    gesture.emit_by_name::<()>("drag-end", &[&-200.0_f64, &-100.0_f64]);
    settle();
    let saved = panel_state::PanelState::load(904, "size-resize-test");
    assert_eq!(saved.number("width"), f64::from(before.0 - 200));
    assert_eq!(saved.number("height"), f64::from(before.1 - 100));
    window.close();
    settle();
    let (surface, _, window) = make();
    // This test window's own default size may be larger; the requested panel size is exact.
    assert_eq!(surface.width_request(), before.0 - 200);
    assert_eq!(surface.height_request(), before.1 - 100);
    window.close();
    settle();
}

#[test]
#[ignore = "requires isolated native GTK display and config"]
fn rail_buttons_open_and_switch_popovers() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&outpost_tokens::shell_stylesheet_for(Appearance::Dark));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let mut saved = panel_state::PanelState::load(905, "size-Files");
    saved.set("height", 5000);
    saved.save();
    let rail = GtkBox::new(Orientation::Vertical, 4);
    let content = ui::large_panel("Files", "Test navigation");
    let files = ui::panel_button(905, "folder-symbolic", "Files", &content);
    let status = ui::status_panel_button(
        905,
        "outpost-audio-volume-high-symbolic",
        "Audio",
        &Label::new(Some("Audio controls")),
    );
    let long_status = ui::status_panel_button(
        905,
        "edit-paste-symbolic",
        "Clipboard",
        &Label::new(Some(&"entry\n".repeat(200))),
    );
    let status_surface = status.popover().child().unwrap();
    let controllers = status_surface.observe_controllers();
    assert!(
        !(0..controllers.n_items()).any(|i| controllers
            .item(i)
            .is_some_and(|c| c.is::<gtk::GestureDrag>())),
        "status popups must not resize"
    );
    ui::coordinate_panel_buttons(&[files.clone(), status.clone(), long_status.clone()]);
    rail.append(files.widget());
    rail.append(status.widget());
    rail.append(long_status.widget());
    let window = gtk::Window::builder()
        .default_width(72)
        .default_height(800)
        .decorated(false)
        .child(&rail)
        .build();
    window.present();
    settle();
    assert_eq!(window.width(), 72, "popover changed rail width");
    for button in [&files, &status, &files] {
        button.emit_clicked();
        settle();
        assert!(
            button.popover().is_mapped(),
            "{} did not map",
            button.tooltip_text().unwrap()
        );
        assert!(button.popover().width() > 100);
        let monitor = gtk::prelude::WidgetExt::display(&window)
            .monitor_at_surface(&window.surface().unwrap())
            .unwrap();
        assert!(
            button.popover().height()
                <= outpost_tokens::workflow_panel_height(monitor.geometry().height()),
            "panel chrome exceeded output budget"
        );
    }
    status.emit_clicked();
    settle();
    let height = status.popover().height();
    long_status.emit_clicked();
    settle();
    let long_height = long_status.popover().height();
    assert!(
        height < 100 && long_height > 300 && long_height < 420,
        "one line gave a panel of {height}, 200 lines gave {long_height}"
    );
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and config"]
fn hot_corner_controls_follow_screen_positions() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let panel = idle_settings::hot_corners();
    let window = show(&panel);
    window.set_default_size(480, 650);
    settle();
    let grid = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Grid>().ok())
        .unwrap();
    for (x, y, title) in [
        (0, 0, "Top left"),
        (1, 0, "Top right"),
        (0, 2, "Bottom left"),
        (1, 2, "Bottom right"),
    ] {
        let row = grid.child_at(x, y).unwrap();
        assert!(
            descendants(&row)
                .into_iter()
                .any(|w| w.downcast::<Label>().is_ok_and(|l| l.text() == title))
        );
    }
    assert!(
        grid.child_at(0, 1)
            .unwrap()
            .has_css_class("outpost-corner-display")
    );
    assert!(
        window.width() <= 480,
        "corner selectors overflow compact page"
    );
    if let Some(directory) = env::var_os("OUTPOST_UI_REVIEW_DIR") {
        fs::create_dir_all(&directory).unwrap();
        let snapshot = gtk::Snapshot::new();
        gtk::WidgetPaintable::new(Some(&window)).snapshot(
            &snapshot,
            f64::from(window.width()),
            f64::from(window.height()),
        );
        window
            .renderer()
            .unwrap()
            .render_texture(snapshot.to_node().unwrap(), None)
            .save_to_png(PathBuf::from(directory).join("hot-corners.png"))
            .unwrap();
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and config"]
fn global_panel_refits_when_logical_output_changes() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let surface = GtkBox::new(Orientation::Vertical, 0);
    surface.set_halign(Align::Center);
    surface.set_valign(Align::Center);
    let content = ScrolledWindow::new();
    content.set_child(Some(&Label::new(Some("Global Settings"))));
    surface.append(&content);
    ui::resizable_surface(
        &surface,
        &content,
        909,
        "global-settings",
        false,
        (1120, 780),
    );
    let window = show(&surface);
    for target in ["overview-background", "workspace-background"] {
        let (catalog, _) = background_catalog_row(
            "Backgrounds",
            "",
            target,
            Rc::new(std::cell::RefCell::new("default".into())),
            Rc::new(std::cell::RefCell::new("default".into())),
            Rc::new(BackgroundCatalogRegistry::default()),
        );
        let labels = descendants(catalog.upcast_ref())
            .into_iter()
            .filter_map(|widget| widget.downcast::<Label>().ok())
            .map(|label| label.text().to_string())
            .collect::<Vec<_>>();
        for background in outpost_tokens::BACKGROUNDS {
            assert!(
                labels.iter().any(|label| label == background.name),
                "{target} is missing {}",
                background.name
            );
        }
    }
    let native = window.surface().unwrap();
    for size in [(800, 600), (640, 360), (1920, 1080)] {
        native.emit_by_name::<()>("layout", &[&size.0, &size.1]);
        let expected = outpost_tokens::panel_size(size, (1120, 780), false);
        assert_eq!(
            (surface.width_request(), surface.height_request()),
            expected
        );
        assert_eq!(surface.halign(), Align::Center);
        assert_eq!(surface.valign(), Align::Center);
    }
    window.close();
    settle();
}

#[test]
#[ignore = "requires isolated native GTK display"]
fn escape_in_a_search_field_closes_its_panel() {
    gtk::init().unwrap();
    let panel = ui::large_panel("Applications", "");
    let search = ui::search_field("Search installed apps");
    panel.append(&search);
    let button = ui::panel_button(901, "folder-symbolic", "Applications", &panel);
    let rail = GtkBox::new(Orientation::Vertical, 4);
    rail.append(button.widget());
    let outside = ui::search_field("Outside a panel");
    rail.append(&outside);
    let window = show(&rail);
    for text in ["", "calc"] {
        button.popup();
        settle();
        search.grab_focus();
        search.set_text(text);
        // GTK turns Escape in a search entry into this signal.
        outside.emit_stop_search();
        settle();
        assert!(button.popover().is_mapped(), "closed by a field outside");
        search.emit_stop_search();
        settle();
        assert!(!button.popover().is_mapped(), "still open with {text:?}");
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display"]
fn escape_closes_a_panel_without_keyboard_focus() {
    gtk::init().unwrap();
    let rail = GtkBox::new(Orientation::Vertical, 4);
    let buttons = ["Audio", "Battery"].map(|name| {
        let content = Label::new(Some("Nothing here takes the focus"));
        let button = ui::status_panel_button(901, "folder-symbolic", name, &content);
        rail.append(button.widget());
        button
    });
    ui::coordinate_panel_buttons(&buttons);
    let window = show(&rail);
    // The test display has no keyboard, so the shortcut of the window is run here.
    let controllers = buttons[0].widget().observe_controllers();
    let escape = (0..controllers.n_items())
        .filter_map(|index| controllers.item(index))
        .find_map(|controller| controller.downcast::<gtk::ShortcutController>().ok())
        .unwrap();
    assert_eq!(escape.scope(), gtk::ShortcutScope::Global);
    let shortcut = escape.item(0).and_downcast::<gtk::Shortcut>().unwrap();
    assert_eq!(shortcut.trigger().unwrap().to_str(), "Escape");
    let press = || {
        let action = shortcut.action().unwrap();
        let used = action.activate(gtk::ShortcutActionFlags::empty(), &rail, None);
        std::thread::sleep(Duration::from_millis(300));
        settle();
        used
    };
    assert!(
        !press(),
        "Escape without an open panel belongs to somebody else"
    );
    for button in &buttons {
        button.popup();
        settle();
        assert!(button.popover().is_mapped());
        assert!(press());
        assert!(!button.popover().is_mapped());
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display"]
fn a_file_dialog_stays_until_it_is_answered() {
    gtk::init().unwrap();
    let window = show(&GtkBox::new(Orientation::Vertical, 0));
    let dialogs = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::FileChooserDialog>().ok())
            .filter(|dialog| dialog.is_mapped())
            .collect::<Vec<_>>()
    };
    let chosen = Rc::new(std::cell::RefCell::new(None));
    for (answer, expected) in [
        (gtk::ResponseType::Cancel, None),
        (gtk::ResponseType::Accept, Some(gtk::glib::home_dir())),
    ] {
        let chooser = gtk::FileChooserNative::new(
            Some("Choose a folder"),
            Some(&window),
            gtk::FileChooserAction::SelectFolder,
            Some("Select"),
            Some("Cancel"),
        );
        let result = chosen.clone();
        ui::choose_file(chooser, move |path| *result.borrow_mut() = Some(path));
        std::thread::sleep(Duration::from_millis(300));
        settle();
        let open = dialogs();
        assert_eq!(open.len(), 1);
        open[0].response(answer);
        settle();
        assert!(dialogs().is_empty());
        assert_eq!(*chosen.borrow(), expected);
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display"]
fn applications_use_equal_full_width_tiles_and_reset_favorites() {
    gtk::init().unwrap();
    let control = || {
        ui::panel_button(
            901,
            "folder-symbolic",
            "Fixture",
            &GtkBox::new(Orientation::Vertical, 0),
        )
    };
    let (panel, _) = applications_panel(901, &control(), &control(), &control());
    let window = show(&panel);
    let button = |name: &str| {
        descendants(panel.upcast_ref())
            .into_iter()
            .find_map(|w| {
                w.downcast::<Button>()
                    .ok()
                    .filter(|b| b.label().as_deref() == Some(name))
            })
            .unwrap()
    };
    assert!(button("Favorites").has_css_class("active"));
    button("All").emit_clicked();
    settle();
    let flow = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::FlowBox>().ok())
        .unwrap();
    let mut children = Vec::new();
    let mut child = flow.first_child();
    while let Some(c) = child {
        children.push(c.clone());
        child = c.next_sibling();
    }
    assert!(button("Favorites").has_css_class("outpost-app-filter"));
    assert!(button("Your apps").has_css_class("outpost-nav-button"));
    let widgets = descendants(flow.upcast_ref());
    assert!(!widgets.iter().any(|w| w.is::<gtk::MenuButton>()));
    assert!(
        widgets
            .iter()
            .any(|w| w
                .clone()
                .downcast::<Button>()
                .is_ok_and(|b| b.tooltip_text().as_deref()
                    == Some("Managed by the operating system")
                    && !b.is_sensitive()))
    );
    assert!(widgets.iter().any(|w| {
        w.clone()
            .downcast::<Button>()
            .is_ok_and(|b| b.tooltip_text().as_deref() == Some("Add to favorites"))
    }));
    assert!(children.len() >= 6);
    let width = children[0].width();
    assert!(children.iter().all(|c| (c.width() - width).abs() <= 1));
    let row: Vec<_> = children
        .iter()
        .filter(|c| c.allocation().y() == children[0].allocation().y())
        .collect();
    let last = row.last().unwrap().allocation();
    assert!(
        flow.width() - last.x() - last.width() < 16,
        "grid leaves unused width"
    );
    window.set_visible(false);
    window.present();
    settle();
    assert!(button("Favorites").has_css_class("active"));
    let search = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::SearchEntry>().ok())
        .unwrap();
    search.set_text("terminal");
    settle();
    assert!(descendants(panel.upcast_ref()).iter().any(|w| {
        w.clone()
            .downcast::<Label>()
            .is_ok_and(|l| l.text() == "Terminal")
    }));
    window.close();
}

#[test]
#[ignore = "requires an isolated native GTK display"]
fn setting_rows_share_one_height_and_reserve_no_empty_line() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let page = GtkBox::new(Orientation::Vertical, 14);
    let [one_line, two_lines] = ["One line.", "First line.\nSecond line."].map(|detail| {
        let action = device_row("Button", detail);
        action.append(&settings_action("Connect"));
        let choices = [("Choice", String::new(), true)];
        let rows = [
            information_row("Text", detail),
            action,
            setting_dropdown_row("Menu", detail, choices),
            accessibility_toggle_row("Switch", detail, false, PreferenceCommand::ReducedMotion),
        ];
        for row in &rows {
            page.append(row);
        }
        rows
    });
    let window = show(&page);
    let [one_line, two_lines] = [one_line, two_lines].map(|rows| rows.map(|row| row.height()));
    assert_eq!(one_line, [one_line[0]; 4], "rows with one line differ");
    assert_eq!(two_lines, [two_lines[0]; 4], "rows with two lines differ");
    assert!(
        one_line[0] < two_lines[0],
        "a row with one line is as tall as one with two: {one_line:?}"
    );
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and config"]
fn panel_search_fields_take_focus_and_select_the_previous_query() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    gtk::init().unwrap();
    let stand_in = || {
        ui::panel_button(
            906,
            "folder-symbolic",
            "Fixture",
            &GtkBox::new(Orientation::Vertical, 0),
        )
    };
    let files_target = stand_in();
    let settings_target = stand_in();
    let date_target = stand_in();
    let (files_content, _, _, _) = files_panel(906);
    let files_button = ui::panel_button(906, "outpost-files-symbolic", "Files", &files_content);
    let select_setting: SettingsSelector = Rc::new(|_: &str| {});
    let search_content = search_panel(906, &files_target, &settings_target, select_setting);
    let search_button = ui::panel_button(906, "outpost-search-symbolic", "Search", &search_content);
    let (applications_content, _) =
        applications_panel(906, &files_target, &settings_target, &date_target);
    let applications_button = ui::panel_button(
        906,
        "outpost-applications-symbolic",
        "Applications",
        &applications_content,
    );
    ui::coordinate_panel_buttons(&[
        files_button.clone(),
        search_button.clone(),
        applications_button.clone(),
    ]);
    let rail = GtkBox::new(Orientation::Vertical, 4);
    rail.append(files_button.widget());
    rail.append(search_button.widget());
    rail.append(applications_button.widget());
    let window = gtk::Window::builder()
        .default_width(72)
        .default_height(800)
        .decorated(false)
        .child(&rail)
        .build();
    window.present();
    settle();
    let search_entry = |content: &GtkBox| {
        descendants(content.upcast_ref())
            .into_iter()
            .find_map(|widget| widget.downcast::<gtk::SearchEntry>().ok())
            .unwrap()
    };
    // Applications empties its field at each opening, the others keep the query.
    for (name, button, entry, kept) in [
        (
            "Files",
            &files_button,
            search_entry(&files_content),
            "old query",
        ),
        (
            "Search",
            &search_button,
            search_entry(&search_content),
            "old query",
        ),
        (
            "Applications",
            &applications_button,
            search_entry(&applications_content),
            "",
        ),
    ] {
        entry.set_text("old query");
        for opening in ["first", "second"] {
            button.emit_clicked();
            settle();
            let focus = gtk::prelude::GtkWindowExt::focus(&window);
            assert!(
                focus.is_some_and(|widget| widget.is_ancestor(&entry)),
                "{name}, {opening} opening"
            );
            assert_eq!(entry.text(), kept, "{name}, {opening} opening");
            assert_eq!(
                entry.selection_bounds(),
                (!kept.is_empty()).then_some((0, 9)),
                "{name}, {opening} opening"
            );
            button.popover().popdown();
            settle();
        }
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display"]
fn enter_in_search_opens_the_first_result() {
    gtk::init().unwrap();
    let files = ui::panel_button(
        906,
        "folder-symbolic",
        "Files",
        &ui::large_panel("Files", ""),
    );
    let settings = ui::panel_button(
        906,
        "preferences-system-symbolic",
        "Settings",
        &ui::large_panel("Settings", ""),
    );
    let page = Rc::new(std::cell::RefCell::new(String::new()));
    let select: SettingsSelector = Rc::new({
        let page = Rc::clone(&page);
        move |name| {
            page.replace(name.to_owned());
        }
    });
    let panel = search_panel(906, &files, &settings, select);
    let field = descendants(panel.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::SearchEntry>().ok())
        .unwrap();
    let button = ui::panel_button(906, "system-search-symbolic", "Search", &panel);
    let rail = GtkBox::new(Orientation::Vertical, 4);
    for item in [&files, &settings, &button] {
        rail.append(item.widget());
    }
    let window = show(&rail);
    // Enter arrives before GTK reports the changed text, so nothing settles in between.
    let enter = |text: &str| {
        for item in [&files, &settings] {
            item.popover().popdown();
        }
        page.replace(String::new());
        button.popup();
        settle();
        field.set_text(text);
        field.emit_activate();
        settle();
        (
            files.popover().is_mapped(),
            settings.popover().is_mapped(),
            page.borrow().clone(),
        )
    };
    for text in ["", "  ", "no such result"] {
        assert_eq!(enter(text), (false, false, String::new()), "{text:?}");
        assert!(button.popover().is_mapped(), "closed with {text:?}");
    }
    assert_eq!(enter("folder"), (true, false, String::new()));
    assert!(!button.popover().is_mapped());
    // "workspace" matches the Settings application, which opens on Appearance, and the
    // Workspace page. The application comes first on the screen.
    assert_eq!(enter("workspace"), (false, true, "appearance".to_owned()));
    // Only a setting matches here.
    assert_eq!(enter("placement"), (false, true, "workspace".to_owned()));
    window.close();
}

// Writes the files that the tests of the default applications share and removes them.
// It stops when one of them is there already, so no account loses its own choices.
struct DefaultApplications(Vec<PathBuf>);

impl DefaultApplications {
    fn install(ids: &[&str], content_types: &str) -> Self {
        let applications = PathBuf::from(env::var("XDG_DATA_HOME").unwrap()).join("applications");
        let config = PathBuf::from(env::var("XDG_CONFIG_HOME").unwrap());
        fs::create_dir_all(&applications).unwrap();
        let mut files = vec![
            config.join("mimeapps.list"),
            applications.join("mimeinfo.cache"),
        ];
        files.extend(
            ids.iter()
                .map(|id| applications.join(format!("{id}.desktop"))),
        );
        for file in files.iter().chain([&config.join("outpost-mimeapps.list")]) {
            assert!(!file.exists(), "{} is not from this test", file.display());
        }
        let handlers = ids
            .iter()
            .map(|id| format!("{id}.desktop;"))
            .collect::<String>();
        let cache = content_types
            .split(';')
            .map(|content_type| format!("{content_type}={handlers}\n"))
            .collect::<String>();
        fs::write(&files[1], format!("[MIME Cache]\n{cache}")).unwrap();
        for (id, file) in ids.iter().zip(&files[2..]) {
            fs::write(
                file,
                format!("[Desktop Entry]\nType=Application\nName={id}\nExec=/bin/true\nMimeType={content_types};\n"),
            )
            .unwrap();
        }
        Self(files)
    }
}

impl Drop for DefaultApplications {
    fn drop(&mut self) {
        for file in &self.0 {
            fs::remove_file(file).ok();
        }
    }
}

// The test display has no seat, which a menu that closes on a click outside needs.
fn open_menu(button: &gtk::MenuButton) {
    let popover = button.popover().unwrap();
    popover.set_autohide(false);
    button.popup();
    settle();
    assert!(popover.is_mapped(), "the menu opens");
}

fn default_application_options(row: &GtkBox) -> Vec<(String, bool, Button)> {
    descendants(row.upcast_ref())
        .into_iter()
        .filter(|widget| widget.has_css_class("outpost-dropdown-option"))
        .map(|widget| {
            let option = widget.downcast::<Button>().unwrap();
            let name = option.label().unwrap().to_string();
            (name, option.has_css_class("active"), option)
        })
        .collect()
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn a_chosen_application_opens_all_types_of_its_row() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPES: [&str; 2] = ["application/x-outpost-one", "application/x-outpost-two"];
    let files = DefaultApplications::install(&["alpha", "beta"], &TYPES.join(";"));
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &TYPES)]);
    let window = show(&row);
    let options = default_application_options(&row);
    assert_eq!(options.len(), 2);
    let (name, _, other) = options.iter().find(|(_, active, _)| !active).unwrap();
    other.emit_clicked();
    settle();
    for content_type in TYPES {
        let id = gio::AppInfo::default_for_type(content_type, false).and_then(|app| app.id());
        assert_eq!(id.unwrap(), format!("{name}.desktop"), "{content_type}");
    }
    let shown = |wanted: &str| {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            settle();
            let active: Vec<_> = default_application_options(&row)
                .into_iter()
                .filter(|(_, active, _)| *active)
                .map(|(name, ..)| name)
                .collect();
            if active == [wanted] || std::time::Instant::now() > until {
                assert_eq!(active, [wanted]);
                return;
            }
        }
    };
    shown(name);
    // Another program changes the defaults while the page is open.
    let back = ["alpha", "beta"].into_iter().find(|id| id != name).unwrap();
    let set = |id: &str| {
        fs::write(
            &files.0[0],
            format!(
                "[Default Applications]\n{}={id}.desktop\n{}={id}.desktop\n",
                TYPES[0], TYPES[1]
            ),
        )
        .unwrap();
    };
    let replaced = default_application_options(&row)[0].2.downgrade();
    set(back);
    shown(back);
    assert!(replaced.upgrade().is_none(), "a replaced row is freed");
    // Changes during a read: the last one counts.
    for _ in 0..20 {
        for id in [name.as_str(), back] {
            set(id);
            glib::MainContext::default().iteration(false);
        }
    }
    shown(back);
    settle();
    shown(back);
    // Another program puts the old choice back before the page reads its own save.
    let options = default_application_options(&row);
    let other = options.iter().find(|(option, ..)| option == name).unwrap();
    other.2.emit_clicked();
    let saved = || {
        let id = gio::AppInfo::default_for_type(TYPES[1], false).and_then(|app| app.id());
        id.is_some_and(|id| id == format!("{name}.desktop"))
    };
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while !saved() {
        assert!(std::time::Instant::now() < until, "the click was not saved");
        glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(20));
    }
    set(back);
    settle();
    settle();
    shown(back);
    // The choice of the desktop wins for the second type, so a save reaches only the first.
    let desktop = files.0[0].with_file_name("outpost-mimeapps.list");
    fs::write(
        &desktop,
        format!("[Default Applications]\n{}={back}.desktop\n", TYPES[1]),
    )
    .unwrap();
    let options = default_application_options(&row);
    let other = options.iter().find(|(option, ..)| option == name).unwrap();
    other.2.emit_clicked();
    shown("Different applications");
    fs::remove_file(desktop).unwrap();
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn a_save_leaves_the_open_menu_of_another_row() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPES: [&str; 2] = ["application/x-outpost-one", "application/x-outpost-two"];
    let _files = DefaultApplications::install(&["alpha", "beta"], &TYPES.join(";"));
    const KINDS: [default_applications::Kind; 2] = [
        ("Saved", "", "", &[TYPES[0]]),
        ("Open", "", "", &[TYPES[1]]),
    ];
    gtk::init().unwrap();
    let rows = default_applications::rows(&KINDS);
    let window = show(&rows);
    let row = |child: Option<gtk::Widget>| child.and_downcast::<GtkBox>().unwrap();
    let menu = descendants(row(rows.last_child()).upcast_ref())
        .into_iter()
        .find_map(|widget| widget.downcast::<gtk::MenuButton>().ok())
        .unwrap();
    open_menu(&menu);
    let options = default_application_options(&row(rows.first_child()));
    let (name, _, other) = options.iter().find(|(_, active, _)| !active).unwrap();
    other.emit_clicked();
    settle();
    assert!(!other.is_mapped(), "the saved row is made again");
    let now = default_application_options(&row(rows.first_child()));
    assert!(now.iter().any(|(now, active, _)| now == name && *active));
    assert!(menu.is_mapped(), "the other row stays");
    assert!(menu.popover().unwrap().is_mapped(), "its menu stays open");
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn different_defaults_are_shown_until_one_application_is_chosen() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPES: [&str; 2] = ["application/x-outpost-one", "application/x-outpost-two"];
    let files = DefaultApplications::install(&["alpha", "beta", "gamma"], &TYPES.join(";"));
    // gamma opens only the second type, so the row does not offer it.
    fs::write(
        &files.0[1],
        format!(
            "[MIME Cache]\n{}=alpha.desktop;beta.desktop;\n{}=alpha.desktop;beta.desktop;gamma.desktop;\n",
            TYPES[0], TYPES[1]
        ),
    )
    .unwrap();
    fs::write(
        &files.0[0],
        format!(
            "[Default Applications]\n{}=alpha.desktop\n{}=beta.desktop\n",
            TYPES[0], TYPES[1]
        ),
    )
    .unwrap();
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &TYPES)]);
    let window = show(&row);
    let options = default_application_options(&row);
    let names: Vec<_> = options.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(names, ["Different applications", "alpha", "beta"]);
    assert!(options[0].1 && !options[0].2.is_sensitive());
    options[2].2.emit_clicked();
    settle();
    for content_type in TYPES {
        let id = gio::AppInfo::default_for_type(content_type, false).and_then(|app| app.id());
        assert_eq!(id.as_deref(), Some("beta.desktop"), "{content_type}");
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn an_application_that_opens_one_type_of_a_row_stays_the_choice() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPES: [&str; 2] = ["application/x-outpost-one", "application/x-outpost-two"];
    let files = DefaultApplications::install(&["alpha", "beta"], &TYPES.join(";"));
    fs::write(
        &files.0[1],
        format!(
            "[MIME Cache]\n{}=alpha.desktop;beta.desktop;\n{}=alpha.desktop;\n",
            TYPES[0], TYPES[1]
        ),
    )
    .unwrap();
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &TYPES)]);
    let window = show(&row);
    let options = default_application_options(&row);
    let beta = options.iter().find(|(name, ..)| name == "beta").unwrap();
    beta.2.emit_clicked();
    settle();
    window.close();

    // The page is opened again: beta is the choice, alpha keeps the other type.
    let row = default_applications::rows(&[("Review", "", "", &TYPES)]);
    let window = show(&row);
    let mut names: Vec<_> = default_application_options(&row)
        .into_iter()
        .map(|(name, active, _)| (name, active))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [("alpha".to_owned(), false), ("beta".to_owned(), true)]
    );
    let id = gio::AppInfo::default_for_type(TYPES[1], false).and_then(|app| app.id());
    assert_eq!(id.as_deref(), Some("alpha.desktop"));
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn a_save_that_misses_the_first_type_reports_it_and_keeps_the_choice() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPES: [&str; 2] = ["application/x-outpost-one", "application/x-outpost-two"];
    let files = DefaultApplications::install(&["alpha", "beta"], &TYPES.join(";"));
    // alpha opens only the first type, where the desktop's own choice wins.
    fs::write(
        &files.0[1],
        format!(
            "[MIME Cache]\n{}=alpha.desktop;beta.desktop;\n{}=beta.desktop;\n",
            TYPES[0], TYPES[1]
        ),
    )
    .unwrap();
    let desktop = files.0[0].with_file_name("outpost-mimeapps.list");
    fs::write(
        &desktop,
        format!("[Default Applications]\n{}=alpha.desktop\n", TYPES[0]),
    )
    .unwrap();
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &TYPES)]);
    let window = show(&row);
    let options = default_application_options(&row);
    let beta = options.iter().find(|(name, ..)| name == "beta").unwrap();
    beta.2.emit_clicked();
    settle();
    let notice =
        SETTINGS_LAST_ERROR.with_borrow(|last| last.as_ref().map(|(text, _)| text.clone()));
    assert_eq!(
        notice.as_deref(),
        Some("The default application could not be saved for every file type.")
    );
    let options = default_application_options(&row);
    let active: Vec<_> = options.iter().filter(|(_, active, _)| *active).collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].0, "alpha");
    fs::remove_file(desktop).unwrap();
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn applications_with_the_same_name_show_their_ids() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPE: &str = "application/x-outpost-one";
    let files = DefaultApplications::install(&["alpha", "beta", "delta", "gamma"], TYPE);
    // The name of delta is what alpha shows with its id.
    for (file, shown) in files.0[2..5].iter().zip(["Web", "Web", "Web (alpha)"]) {
        let entry = fs::read_to_string(file).unwrap();
        let name = file.file_stem().unwrap().to_str().unwrap();
        fs::write(
            file,
            entry.replace(&format!("Name={name}"), &format!("Name={shown}")),
        )
        .unwrap();
    }
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &[TYPE])]);
    let window = show(&row);
    let options = default_application_options(&row);
    let names: Vec<_> = options.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(
        names,
        ["Web (alpha)", "Web (alpha) (delta)", "Web (beta)", "gamma"]
    );
    for (index, id) in [(1, "delta.desktop"), (2, "beta.desktop")] {
        // Each save builds the row again.
        default_application_options(&row)[index].2.emit_clicked();
        settle();
        let default = gio::AppInfo::default_for_type(TYPE, false).and_then(|app| app.id());
        assert_eq!(default.as_deref(), Some(id));
    }
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn the_last_of_many_applications_can_be_reached() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPE: &str = "application/x-outpost-one";
    let ids: Vec<_> = (10..50)
        .map(|number| format!("application{number}"))
        .collect();
    let _files =
        DefaultApplications::install(&ids.iter().map(String::as_str).collect::<Vec<_>>(), TYPE);
    gtk::init().unwrap();
    let row = default_applications::rows(&[("Review", "", "", &[TYPE])]);
    let window = show(&row);
    let find = |class: &str| {
        let found = descendants(row.upcast_ref());
        found.into_iter().find(|widget| widget.has_css_class(class))
    };
    let button = find("outpost-setting-dropdown").and_downcast::<gtk::MenuButton>();
    open_menu(&button.unwrap());
    let options = find("outpost-dropdown-options").unwrap();
    let scroller = options.ancestor(ScrolledWindow::static_type()).unwrap();
    assert!(scroller.height() <= outpost_tokens::STATUS_POPUP_MAX_HEIGHT);
    let scroller = scroller.downcast::<ScrolledWindow>().unwrap();
    let position = scroller.vadjustment();
    position.set_value(position.upper());
    settle();
    let last = default_application_options(&row).pop().unwrap().2;
    let place = last.compute_bounds(&scroller).unwrap();
    assert!(
        place.y() >= 0.0 && place.y() + place.height() <= scroller.height() as f32,
        "{place:?}"
    );
    last.emit_clicked();
    settle();
    let default = gio::AppInfo::default_for_type(TYPE, false).and_then(|app| app.id());
    assert_eq!(default.as_deref(), Some("application49.desktop"));
    window.close();
}

#[test]
#[ignore = "requires isolated native GTK display and a private XDG_DATA_HOME"]
fn a_removed_default_application_is_no_longer_the_choice() {
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    const TYPE: &str = "application/x-outpost-one";
    let files = DefaultApplications::install(&["alpha"], TYPE);
    fs::write(
        &files.0[0],
        format!("[Default Applications]\n{TYPE}=gone.desktop\n"),
    )
    .unwrap();
    gtk::init().unwrap();
    let row = default_applications::rows(&[
        ("Review", "", "", &[TYPE]),
        // alpha opens the second type, which does not put it into the list.
        (
            "None",
            "Two kinds",
            "test files",
            &["application/x-outpost-none", TYPE],
        ),
    ]);
    let window = show(&row);
    let options = default_application_options(&row);
    assert_eq!(
        options.len(),
        1,
        "a type without an application has no list"
    );
    assert_eq!((options[0].0.as_str(), options[0].1), ("alpha", true));
    let sentence = "No installed application opens test files";
    assert!(descendants(row.upcast_ref()).iter().any(|widget| {
        widget
            .downcast_ref::<Label>()
            .is_some_and(|label| label.text() == sentence)
    }));
    window.close();
}
