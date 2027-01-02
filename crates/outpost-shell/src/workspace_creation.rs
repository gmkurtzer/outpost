//! Native Workspace creation, isolation and capability pages.
use super::*;
use outpost_platform::WorkspaceProfile;
use std::cell::RefCell;

#[derive(Clone, Debug)]
struct Offer {
    token: u64,
    title: String,
    profile: String,
    profiles: Vec<(String, bool)>,
    root: (bool, bool),
    network: (bool, bool),
    readwrite: bool,
    capabilities: Vec<(String, bool, bool, String)>,
}
impl Offer {
    fn parse(text: &str) -> Option<Self> {
        if text.len() > 8192 {
            return None;
        }
        let mut lines = text.lines();
        let token = lines.next()?.strip_prefix("v1 ")?.parse().ok()?;
        let mut offer = Self {
            token,
            title: String::new(),
            profile: String::new(),
            profiles: vec![],
            root: (false, false),
            network: (false, false),
            readwrite: false,
            capabilities: vec![],
        };
        for line in lines {
            let fields: Vec<_> = line.split_whitespace().collect();
            match fields.as_slice() {
                ["title", value] => {
                    offer.title = String::from_utf8(decode_hex_bytes(value).ok()?).ok()?
                }
                ["profile", value] => {
                    WorkspaceProfile::parse(value)?;
                    offer.profile = value.to_string();
                }
                ["profile-option", value, enabled] => {
                    WorkspaceProfile::parse(value)?;
                    offer.profiles.push((value.to_string(), *enabled == "1"));
                }
                ["root", value, editable] => offer.root = (*value == "1", *editable == "1"),
                ["network", value, editable] => offer.network = (*value == "1", *editable == "1"),
                ["readwrite", value] => offer.readwrite = *value == "1",
                ["capability", key, value, editable, title] => {
                    outpost_platform::WorkspaceCapability::parse(key)?;
                    offer.capabilities.push((
                        key.to_string(),
                        *value == "1",
                        *editable == "1",
                        String::from_utf8(decode_hex_bytes(title).ok()?).ok()?,
                    ));
                }
                _ => return None,
            }
        }
        if offer.profiles.len() != 3 || offer.profile.is_empty() {
            return None;
        }
        Some(offer)
    }
}
#[derive(Clone)]
struct ShareRow {
    row: GtkBox,
    host: Entry,
    destination: Entry,
    writable: Switch,
}

pub fn present_requested(app: &Application) {
    let Ok(text) = fs::read_to_string(outpost_tokens::runtime_path("outpost-workspace-create"))
    else {
        return;
    };
    let Some(offer) = Offer::parse(&text) else {
        return;
    };
    if let Some(window) = app
        .windows()
        .iter()
        .find(|w| w.title().as_deref() == Some("New Workspace"))
    {
        window.present();
        return;
    }
    let parent = app
        .windows()
        .into_iter()
        .find(|w| w.title().as_deref() == Some("Outpost Overview"));
    let window = ApplicationWindow::builder()
        .application(app)
        .title("New Workspace")
        .decorated(false)
        .modal(true)
        .default_width(800)
        .default_height(560)
        .build();
    window.set_transient_for(parent.as_ref());
    window.add_css_class("outpost-overview-window");
    let root = GtkBox::new(Orientation::Vertical, 12);
    root.add_css_class("outpost-panel-surface");
    let inset = GtkBox::new(Orientation::Vertical, 12);
    inset.set_margin_top(20);
    inset.set_margin_bottom(20);
    inset.set_margin_start(20);
    inset.set_margin_end(20);
    root.append(&inset);
    let title = Label::new(Some("New Workspace"));
    title.add_css_class("outpost-section-title");
    title.set_halign(Align::Start);
    inset.append(&title);
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .vexpand(true)
        .build();
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let main = GtkBox::new(Orientation::Vertical, 12);
    let name = Entry::builder()
        .text(&offer.title)
        .placeholder_text("Workspace name")
        .max_length(128)
        .activates_default(true)
        .build();
    labeled(&main, "Name", &name);
    let selected = Rc::new(RefCell::new(offer.profile.clone()));
    let root_access = Switch::new();
    root_access.set_active(offer.root.0);
    root_access.set_sensitive(offer.root.1);
    root_access.set_tooltip_text(Some(if offer.root.1 {
        "Permits authenticated sudo within this Workspace's isolation boundary."
    } else {
        "Disabled by administrator policy."
    }));
    let network = Switch::new();
    network.set_active(offer.network.0);
    network.set_sensitive(offer.network.1);
    let isolation_button = Button::with_label("Isolation and folder shares");
    isolation_button.set_sensitive(offer.profile != "host-access");
    let profiles = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(12)
        .row_spacing(12)
        .build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (key, allowed) in &offer.profiles {
        let (title, description, icon) = match key.as_str() {
            "host-access" => (
                "Host Access",
                "Work directly with your host files and applications.",
                "computer-symbolic",
            ),
            "ephemeral" => (
                "Ephemeral",
                "Discard unshared changes when this Workspace closes.",
                "view-refresh-symbolic",
            ),
            _ => (
                "Sandboxed",
                "Keep work isolated, with explicit folder sharing.",
                "security-high-symbolic",
            ),
        };
        let choice = gtk::ToggleButton::new();
        choice.set_widget_name(&format!("workspace-profile-{key}"));
        choice.add_css_class("outpost-profile-tile");
        choice.set_label(title);
        let content = GtkBox::new(Orientation::Vertical, 10);
        content.set_size_request(180, -1);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(28);
        image.set_halign(Align::Start);
        content.append(&image);
        let heading = Label::new(Some(title));
        heading.add_css_class("outpost-card-title");
        heading.set_xalign(0.0);
        content.append(&heading);
        let detail = Label::new(Some(description));
        detail.add_css_class("dim-label");
        detail.set_wrap(true);
        detail.set_max_width_chars(24);
        detail.set_xalign(0.0);
        detail.set_vexpand(true);
        detail.set_valign(Align::Start);
        content.append(&detail);
        choice.set_child(Some(&content));
        if let Some(first) = &first {
            choice.set_group(Some(first));
        } else {
            first = Some(choice.clone());
        }
        choice.set_active(*key == offer.profile);
        choice.set_sensitive(*allowed);
        if !allowed {
            choice.set_tooltip_text(Some("Disabled by administrator policy."));
        }
        let selected = selected.clone();
        let key = key.clone();
        let isolation = isolation_button.clone();
        let network = network.clone();
        choice.connect_toggled(move |choice| {
            if choice.is_active() {
                *selected.borrow_mut() = key.clone();
                isolation.set_sensitive(key != "host-access");
                if key == "host-access" {
                    network.set_active(true);
                }
            }
        });
        profiles.insert(&choice, -1);
    }
    labeled(&main, "Environment", &profiles);
    main.append(&isolation_button);
    let capabilities_button = Button::with_label("Capabilities");
    main.append(&capabilities_button);
    add_page(&stack, &main, "main");
    let isolation = GtkBox::new(Orientation::Vertical, 12);
    isolation.append(&capability_row(
        "Allow network access",
        "Connect this Workspace to the network.",
        &network,
    ));
    let explanation = Label::new(Some(
        "Share specific host folders with an isolated Workspace. Unshared changes in an Ephemeral Workspace are discarded.",
    ));
    explanation.set_wrap(true);
    explanation.set_xalign(0.0);
    explanation.add_css_class("outpost-card-detail");
    isolation.append(&explanation);
    let shares_box = GtkBox::new(Orientation::Vertical, 12);
    isolation.append(&shares_box);
    let shares = Rc::new(RefCell::new(Vec::<ShareRow>::new()));
    let add = Button::with_label("Add folder share");
    add.set_halign(Align::Start);
    add.add_css_class("outpost-setting-action");
    isolation.append(&add);
    let rows = shares.clone();
    let list = shares_box.clone();
    let readwrite = offer.readwrite;
    let parent = window.downgrade();
    add.connect_clicked(move |_| {
        if rows.borrow().len() >= 32 {
            return;
        }
        let row = GtkBox::new(Orientation::Vertical, 10);
        row.add_css_class("outpost-share-card");
        let header = GtkBox::new(Orientation::Horizontal, 12);
        let heading = Label::new(Some("Shared folder"));
        heading.add_css_class("outpost-card-title");
        heading.set_xalign(0.0);
        heading.set_hexpand(true);
        header.append(&heading);
        let remove = Button::from_icon_name("edit-delete-symbolic");
        remove.set_tooltip_text(Some("Remove share"));
        remove.add_css_class("flat");
        header.append(&remove);
        row.append(&header);
        let host = Entry::builder()
            .placeholder_text("/home/user/project")
            .build();
        let destination = Entry::builder()
            .placeholder_text("Same path as host folder")
            .build();
        let source = GtkBox::new(Orientation::Horizontal, 8);
        host.set_hexpand(true);
        source.append(&host);
        let browse = Button::with_label("Browse…");
        browse.add_css_class("outpost-setting-action");
        source.append(&browse);
        labeled(&row, "Host folder", &source);
        let target = host.clone();
        let parent = parent.clone();
        browse.connect_clicked(move |_| {
            let Some(parent) = parent.upgrade() else {
                return;
            };
            let chooser = gtk::FileChooserNative::new(
                Some("Choose a folder to share"),
                Some(&parent),
                gtk::FileChooserAction::SelectFolder,
                Some("Select Folder"),
                Some("Cancel"),
            );
            let target = target.clone();
            ui::choose_file(chooser, move |path| {
                target.set_text(&path.to_string_lossy());
            });
        });
        labeled(&row, "Inside the Workspace", &destination);
        let writable = Switch::new();
        writable.set_active(readwrite);
        writable.set_sensitive(readwrite);
        if !readwrite {
            writable.set_tooltip_text(Some("Writing is disabled by administrator policy."));
        }
        let access = capability_row(
            "Allow writing",
            "Off shares this folder as read-only.",
            &writable,
        );
        access.remove_css_class("outpost-setting-row");
        access.remove_css_class("outpost-capability-row");
        row.append(&access);
        let data = ShareRow {
            row: row.clone(),
            host: host.clone(),
            destination,
            writable,
        };
        rows.borrow_mut().push(data);
        list.append(&row);
        let weak_list = list.downgrade();
        let weak_row = row.downgrade();
        let rows = rows.clone();
        remove.connect_clicked(move |_| {
            if let (Some(list), Some(row)) = (weak_list.upgrade(), weak_row.upgrade()) {
                rows.borrow_mut().retain(|item| item.row != row);
                list.remove(&row);
            }
        });
        host.grab_focus();
    });
    add_page(&stack, &isolation, "isolation");
    let capability_page = GtkBox::new(Orientation::Vertical, 8);
    let scope = Label::new(Some(
        "These controls restrict the Workspace environment. They do not grant administrator privileges or override OS permissions. The selected isolation profile may impose additional restrictions.",
    ));
    scope.set_wrap(true);
    scope.set_xalign(0.0);
    scope.add_css_class("outpost-card-detail");
    capability_page.append(&scope);
    capability_page.append(&capability_row(
        "Allow root access",
        "Permit authenticated sudo within this Workspace. OS permissions still apply.",
        &root_access,
    ));
    let mut capabilities = Vec::new();
    for (key, enabled, editable, _title) in &offer.capabilities {
        let control = outpost_platform::WorkspaceCapability::parse(key)
            .and_then(outpost_platform::workspace_os_capability_control);
        let button = Switch::new();
        button.set_active(*enabled);
        button.set_sensitive(*editable);
        if !editable {
            button.set_tooltip_text(Some(
                "Managed by administrator policy or unavailable in this build.",
            ));
        }
        if let Some((title, detail)) = control {
            capability_page.append(&capability_row(title, detail, &button));
        }
        capabilities.push((key.clone(), button));
    }
    if let (Some((_, install)), Some((_, update))) = (
        capabilities
            .iter()
            .find(|(key, _)| key == "software-install"),
        capabilities
            .iter()
            .find(|(key, _)| key == "software-update"),
    ) {
        install.set_active(install.is_active() && update.is_active());
        install.set_sensitive(install.is_sensitive() && update.is_sensitive());
        let update = update.clone();
        install.connect_active_notify(move |install| update.set_active(install.is_active()));
    }
    add_page(&stack, &capability_page, "capabilities");
    inset.append(&stack);
    let status = workflow_status();
    inset.append(&status);
    let footer = GtkBox::new(Orientation::Horizontal, 12);
    footer.add_css_class("outpost-dialog-actions");
    let back = Button::with_label("Back");
    back.set_visible(false);
    footer.append(&back);
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    footer.append(&spacer);
    let cancel = Button::with_label("Cancel");
    footer.append(&cancel);
    let create = Button::with_label("Create Workspace");
    create.add_css_class("suggested-action");
    footer.append(&create);
    inset.append(&footer);
    for (button, page, heading) in [
        (
            &isolation_button,
            "isolation",
            "Isolation and folder shares",
        ),
        (&capabilities_button, "capabilities", "Capabilities"),
    ] {
        let stack = stack.clone();
        let title = title.clone();
        let back = back.clone();
        button.connect_clicked(move |_| {
            stack.set_visible_child_name(page);
            title.set_text(heading);
            back.set_visible(true);
            back.grab_focus();
        });
    }
    let st = stack.clone();
    let heading = title.clone();
    back.connect_clicked(move |button| {
        st.set_visible_child_name("main");
        heading.set_text("New Workspace");
        button.set_visible(false);
    });
    stack.set_visible_child_name("main");
    window.set_child(Some(&root));
    window.set_default_widget(Some(&create));
    let weak = window.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close();
        }
    });
    let busy = Rc::new(Cell::new(false));
    let pending = busy.clone();
    let token = offer.token;
    window.connect_close_request(move |_| {
        if pending.get() {
            return glib::Propagation::Stop;
        }
        std::thread::spawn(move || {
            let _ = send_command(&format!("v1 workspace-create-cancel {token}\n"));
        });
        glib::Propagation::Proceed
    });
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
    let weak = window.downgrade();
    let root_weak = root.downgrade();
    let title_entry = name.clone();
    create.connect_clicked(move |_| {
        let result = creation_command(
            token,
            &selected.borrow(),
            &title_entry.text(),
            root_access.is_active(),
            network.is_active(),
            &capabilities,
            &shares.borrow(),
        );
        let command = match result {
            Ok(command) => command,
            Err(error) => {
                show_workflow_error(&status, &error);
                return;
            }
        };
        busy.set(true);
        let busy = busy.clone();
        let status = status.clone();
        let weak = weak.clone();
        if let Some(root) = root_weak.upgrade() {
            settings_work(
                &root,
                move || send_command(&command),
                move |result| {
                    busy.set(false);
                    match result {
                        Ok(()) => {
                            if let Some(window) = weak.upgrade() {
                                window.close();
                            }
                        }
                        Err(error) => show_workflow_error(&status, &error),
                    }
                },
            );
        }
    });
    window.present();
    name.grab_focus();
    name.select_region(0, -1);
}
fn add_page(stack: &gtk::Stack, content: &GtkBox, key: &str) {
    let scroller = ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(content)
        .build();
    stack.add_named(&scroller, Some(key));
}
fn labeled(parent: &GtkBox, title: &str, widget: &impl IsA<gtk::Widget>) {
    let label = Label::new(Some(title));
    label.set_halign(Align::Start);
    label.set_mnemonic_widget(Some(widget));
    parent.append(&label);
    parent.append(widget);
}
fn capability_row(title: &str, detail: &str, toggle: &Switch) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 20);
    row.add_css_class("outpost-setting-row");
    row.add_css_class("outpost-capability-row");
    let labels = GtkBox::new(Orientation::Vertical, 4);
    labels.set_hexpand(true);
    labels.set_valign(Align::Center);
    let heading = Label::new(Some(title));
    heading.add_css_class("outpost-card-title");
    heading.set_xalign(0.0);
    let description = Label::new(Some(detail));
    description.add_css_class("outpost-card-detail");
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_max_width_chars(64);
    labels.append(&heading);
    labels.append(&description);
    row.append(&labels);
    toggle.set_widget_name(title);
    toggle.set_valign(Align::Center);
    toggle.set_halign(Align::End);
    if toggle.tooltip_text().is_none() {
        toggle.set_tooltip_text(Some(title));
    }
    row.append(toggle);
    row
}

fn creation_command(
    token: u64,
    profile: &str,
    title: &str,
    root: bool,
    network: bool,
    capabilities: &[(String, Switch)],
    shares: &[ShareRow],
) -> Result<String, String> {
    let disabled: Vec<_> = capabilities
        .iter()
        .filter(|(_, button)| !button.is_active())
        .map(|(key, _)| key.as_str())
        .collect();
    let title = hex_text(title, 512);
    let mut encoded = Vec::new();
    if profile != "host-access" {
        for share in shares {
            let host = share.host.text();
            let destination = share.destination.text();
            if host.is_empty() && destination.is_empty() {
                continue;
            }
            if !Path::new(host.as_str()).is_absolute() {
                return Err("Enter an absolute host folder path.".into());
            }
            let destination = if destination.is_empty() {
                host.clone()
            } else {
                destination
            };
            if host.len() > 4096 || destination.len() > 4096 {
                return Err("Folder paths must be at most 4096 bytes.".into());
            }
            if !Path::new(destination.as_str()).is_absolute() {
                return Err("Enter an absolute Workspace folder path.".into());
            }
            encoded.push(format!(
                "{}:{}:{}",
                if share.writable.is_active() {
                    "rw"
                } else {
                    "ro"
                },
                hex_text(&host, 4096),
                hex_text(&destination, 4096)
            ));
        }
    }
    let command = format!(
        "v1 workspace-create {token} {profile} {} {} {} {} {}\n",
        u8::from(root),
        u8::from(profile == "host-access" || network),
        if disabled.is_empty() {
            "-".into()
        } else {
            disabled.join(",")
        },
        if title.is_empty() { "-" } else { &title },
        if encoded.is_empty() {
            "-".into()
        } else {
            encoded.join(",")
        }
    );
    if command.len() >= 16 * 1024 {
        return Err(
            "The folder-share configuration is too large. Use fewer or shorter paths.".into(),
        );
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overview::tests::{
        button, capture, click, descendants, key, point, pointer, settle, window,
    };
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    const OFFER: &str = "v1 42\ntitle 436166c3a9\nprofile host-access\nroot 1 1\nnetwork 1 1\nreadwrite 1\nprofile-option host-access 1\nprofile-option ephemeral 1\nprofile-option sandboxed 1\ncapability camera 1 1 43616d657261\ncapability usb 0 0 555342\ncapability account-management 1 1 41\ncapability microphone 1 1 41\ncapability software-install 1 1 41\ncapability software-update 1 1 41\ncapability system-configuration 1 1 41\n";
    #[test]
    fn malformed_workspace_offers_are_rejected() {
        assert!(Offer::parse(OFFER).is_some());
        assert!(Offer::parse(&OFFER.replace("v1 42", "v2 42")).is_none());
        assert!(Offer::parse(&OFFER.replace("436166c3a9", "zz")).is_none());
        assert!(Offer::parse(&OFFER.replace("profile host-access", "profile bogus")).is_none());
    }
    fn entry(w: &gtk::Window, placeholder: &str) -> Entry {
        descendants(w.upcast_ref())
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<Entry>()
                    .ok()
                    .filter(|entry| entry.placeholder_text().as_deref() == Some(placeholder))
            })
            .unwrap()
    }
    fn capability_switch(w: &gtk::Window, title: &str) -> Switch {
        descendants(w.upcast_ref())
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<Switch>()
                    .ok()
                    .filter(|toggle| toggle.widget_name() == title)
            })
            .unwrap()
    }
    fn assert_footer_insets(w: &gtk::Window) {
        let cancel = button(w, "Cancel");
        let create = button(w, "Create Workspace");
        let left = cancel.compute_bounds(w).unwrap();
        let right = create.compute_bounds(w).unwrap();
        assert!(left.x() >= 20.0);
        assert!(right.x() + right.width() <= w.width() as f32 - 20.0);
        assert!(right.y() + right.height() <= w.height() as f32 - 20.0);
        assert!(right.x() - left.x() - left.width() >= 12.0);
        let label = create.child().unwrap();
        let (_, button_width, _, _) = create.measure(Orientation::Horizontal, -1);
        let (_, label_width, _, _) = label.measure(Orientation::Horizontal, -1);
        assert!(
            button_width - label_width >= 32,
            "action text needs horizontal padding"
        );
    }
    #[test]
    #[ignore = "requires private tools/test-overview-ui.sh with OUTPOST_UI_TEST_FILTER"]
    fn native_workspace_wizard() {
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
            let mut attempts = 0;
            while !stopped.load(Ordering::Relaxed) {
                if let Ok((mut stream, _)) = listener.accept() {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut request = String::new();
                    stream.read_to_string(&mut request).unwrap();
                    received.lock().unwrap().push(request.clone());
                    let response = if request.starts_with("v1 workspace-create ") {
                        attempts += 1;
                        if attempts == 1 {
                            "error Test launch rejected\n"
                        } else {
                            "ok\n"
                        }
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
            .application_id("org.resf.outpost.WorkspaceWizardTest")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gio::Cancellable>).unwrap();
        build_ui(&app, 0);
        for w in app.windows() {
            w.close();
        }
        overview::present(&app);
        fs::write(
            outpost_tokens::runtime_path("outpost-workspace-create"),
            OFFER,
        )
        .unwrap();
        present_requested(&app);
        settle();
        let w = window(&app, "New Workspace");
        assert!(w.is_modal());
        assert_footer_insets(&w);
        capture(&w, "workspace-main");
        w.fullscreen();
        settle();
        let name = entry(&w, "Workspace name");
        name.grab_focus();
        key(0xffe3, true);
        key(0x61, true);
        key(0x61, false);
        key(0xffe3, false);
        assert_eq!(
            name.selection_bounds(),
            Some((0, 4)),
            "GTK selects UTF-8 text in characters"
        );
        let ephemeral = descendants(w.upcast_ref())
            .into_iter()
            .find_map(|widget| {
                widget
                    .downcast::<gtk::ToggleButton>()
                    .ok()
                    .filter(|button| button.widget_name() == "workspace-profile-ephemeral")
            })
            .unwrap();
        click(&w, ephemeral.upcast_ref());
        assert!(ephemeral.is_active());
        click(&w, &button(&w, "Isolation and folder shares"));
        capability_switch(&w, "Allow network access").set_active(false);
        click(&w, &button(&w, "Add folder share"));
        entry(&w, "/home/user/project").set_text("/tmp");
        entry(&w, "Same path as host folder").set_text("/work");
        assert!(capability_switch(&w, "Allow writing").is_active());
        capture(&w, "workspace-isolation");
        click(&w, &button(&w, "Back"));
        click(&w, &button(&w, "Capabilities"));
        let camera = capability_switch(&w, "Camera devices");
        camera.set_active(false);
        let root = capability_switch(&w, "Allow root access");
        settle();
        let camera_bounds = camera.compute_bounds(&w).unwrap();
        let root_bounds = root.compute_bounds(&w).unwrap();
        assert!((camera_bounds.x() - root_bounds.x()).abs() < 1.0);
        assert!(camera_bounds.x() > w.width() as f32 * 0.75);
        assert!(!capability_switch(&w, "USB device access").is_sensitive());
        capture(&w, "workspace-capabilities");
        click(&w, &button(&w, "Back"));
        click(&w, &button(&w, "Isolation and folder shares"));
        assert_eq!(entry(&w, "/home/user/project").text(), "/tmp");
        assert!(!capability_switch(&w, "Allow network access").is_active());
        click(&w, &button(&w, "Back"));
        let create = button(&w, "Create Workspace");
        let p = point(&w, &create);
        pointer(p, 0);
        pointer(p, 1);
        assert!(commands.lock().unwrap().is_empty());
        pointer((1, 1), 1);
        pointer((1, 1), 0);
        assert!(commands.lock().unwrap().is_empty());
        click(&w, &create);
        let expected =
            "v1 workspace-create 42 ephemeral 1 0 camera,usb 436166c3a9 rw:2f746d70:2f776f726b\n";
        assert_eq!(commands.lock().unwrap()[0], expected);
        assert!(create.is_sensitive());
        assert!(descendants(w.upcast_ref()).iter().any(|widget| {
            widget
                .clone()
                .downcast::<Label>()
                .is_ok_and(|l| l.text() == "Test launch rejected" && l.is_visible())
        }));
        assert_eq!(name.text(), "Café");
        click(&w, &create);
        assert!(
            !app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("New Workspace"))
        );
        present_requested(&app);
        settle();
        let w = window(&app, "New Workspace");
        w.set_default_size(620, 430);
        settle();
        assert_footer_insets(&w);
        capture(&w, "workspace-compact");
        key(0xff1b, true);
        key(0xff1b, false);
        assert!(
            !app.windows()
                .iter()
                .any(|w| w.title().as_deref() == Some("New Workspace"))
        );
        assert_eq!(
            commands
                .lock()
                .unwrap()
                .iter()
                .filter(|s| s.starts_with("v1 workspace-create "))
                .count(),
            2
        );
        for w in app.windows() {
            w.close();
        }
        settle();
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }
}
