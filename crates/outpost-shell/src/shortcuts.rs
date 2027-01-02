//! Built-in global shortcuts; recording is leased by the compositor so existing
//! global shortcuts cannot fire while the GTK recorder is listening.
use super::*;
use glib::translate::IntoGlib;
use outpost_platform::shortcuts::{Action, Binding, Shortcuts};

fn label(binding: Option<Binding>) -> String {
    let Some(binding) = binding else {
        return "Unassigned".into();
    };
    let key = binding
        .key
        .to_value()
        .get::<gdk::Key>()
        .ok()
        .and_then(|key| key.name())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("Key {:x}", binding.key));
    let mut parts = Vec::new();
    for (bit, name) in [(2, "Ctrl"), (4, "Alt"), (8, "Super"), (1, "Shift")] {
        if binding.modifiers & bit != 0 {
            parts.push(name.to_owned());
        }
    }
    parts.push(key);
    parts.join(" + ")
}
pub fn editor() -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    page.append(&ui::section_title("Keyboard Shortcuts"));
    let hint = Label::new(Some(
        "Click a shortcut to set it. Escape cancels; Backspace clears it. The reset arrow restores its default.",
    ));
    hint.set_wrap(true);
    hint.set_halign(Align::Start);
    hint.add_css_class("outpost-setting-detail");
    page.append(&hint);
    let table = gtk::Grid::new();
    table.set_column_spacing(12);
    table.set_row_spacing(4);
    let action_header = Label::new(Some("Action"));
    action_header.set_halign(Align::Start);
    let shortcut_header = Label::new(Some("Shortcut"));
    shortcut_header.set_halign(Align::Start);
    table.attach(&action_header, 0, 0, 1, 1);
    table.attach(&shortcut_header, 1, 0, 1, 1);
    page.append(&table);
    let feedback = Label::new(None);
    feedback.set_wrap(true);
    feedback.set_halign(Align::Start);
    feedback.add_css_class("outpost-setting-detail");
    page.append(&feedback);
    let saved = Shortcuts::parse(&read_preferences().unwrap_or_default());
    let active = Rc::new(Cell::new(None::<(Action, std::time::Instant)>));
    for (index, action) in Action::ALL.into_iter().enumerate() {
        let row = index as i32 + 1;
        let title = Label::new(Some(action.label()));
        title.set_halign(Align::Fill);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_wrap(true);
        table.attach(&title, 0, row, 1, 1);
        let current = Rc::new(Cell::new(saved.binding(action)));
        let record = Button::with_label(&label(current.get()));
        record.add_css_class("outpost-setting-action");
        record.set_tooltip_text(Some(&format!("Set shortcut for {}", action.label())));
        record.set_hexpand(true);
        table.attach(&record, 1, row, 1, 1);
        let restore = ui::icon_button(
            "edit-undo-symbolic",
            &format!("Back to default: {}", action.label()),
        );
        restore.set_sensitive(current.get() != action.default_binding());
        table.attach(&restore, 2, row, 1, 1);
        if managed_command(&format!("v1 shortcut {} none", action.id())) {
            record.set_sensitive(false);
            restore.set_sensitive(false);
            record.set_tooltip_text(Some("Managed by your administrator"));
        }
        record.connect_clicked({
            let active = active.clone();
            let feedback = feedback.clone();
            let current = current.clone();
            let page = page.downgrade();
            move |button| {
                let Some(page) = page.upgrade() else {
                    return;
                };
                let active = active.clone();
                let feedback = feedback.clone();
                let current = current.clone();
                let button = button.clone();
                settings_work(
                    &page,
                    || send_command("v1 shortcut-record begin\n"),
                    move |result| match result {
                        Ok(()) => {
                            let token = (action, std::time::Instant::now());
                            button.set_label("Press keys…");
                            feedback.set_text(
                                "Press a key or combination. Escape cancels; Backspace clears.",
                            );
                            button.grab_focus();
                            active.set(Some(token));
                            glib::timeout_add_local_once(Duration::from_secs(15), move || {
                                if active.get() == Some(token) {
                                    active.set(None);
                                    button.set_label(&label(current.get()));
                                    feedback.set_text(
                                        "Recording timed out. Click the shortcut to try again.",
                                    );
                                }
                            });
                        }
                        Err(error) => feedback.set_text(&error),
                    },
                );
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let page = page.downgrade();
            let active = active.clone();
            let feedback = feedback.clone();
            let current = current.clone();
            let record = record.clone();
            let restore = restore.clone();
            move |_, key, _, modifiers| {
                if !active.get().is_some_and(|(current, _)| current == action) {
                    return glib::Propagation::Proceed;
                }
                let raw = key.into_glib();
                if (0xffe1..=0xffee).contains(&raw) || raw == 0xfe03 {
                    return glib::Propagation::Stop;
                }
                let modifiers = u8::from(modifiers.contains(gdk::ModifierType::SHIFT_MASK))
                    | (u8::from(modifiers.contains(gdk::ModifierType::CONTROL_MASK)) << 1)
                    | (u8::from(modifiers.contains(gdk::ModifierType::ALT_MASK)) << 2)
                    | (u8::from(modifiers.contains(gdk::ModifierType::SUPER_MASK)) << 3);
                let canceled = key == gdk::Key::Escape;
                let binding = if key == gdk::Key::BackSpace && modifiers == 0 {
                    None
                } else {
                    Some(Binding::new(raw, modifiers))
                };
                if !canceled
                    && let Some(binding) = binding
                    && let Err(error) = binding.validate()
                {
                    feedback.set_text(&error);
                    return glib::Propagation::Stop;
                }
                active.set(None);
                let Some(page) = page.upgrade() else {
                    return glib::Propagation::Stop;
                };
                let feedback = feedback.clone();
                let current = current.clone();
                let record = record.clone();
                let restore = restore.clone();
                settings_work(
                    &page,
                    move || {
                        send_command("v1 shortcut-record end\n")?;
                        if !canceled {
                            let encoded = binding.map_or_else(|| "none".into(), |b| b.encode());
                            send_command(&format!("v1 shortcut {} {encoded}\n", action.id()))?;
                        }
                        Ok(())
                    },
                    move |result| {
                        match result {
                            Ok(()) if !canceled => {
                                current.set(binding);
                                feedback.set_text("Shortcut saved.");
                            }
                            Ok(()) => feedback.set_text("Recording canceled."),
                            Err(error) => feedback.set_text(&error),
                        }
                        record.set_label(&label(current.get()));
                        restore.set_sensitive(current.get() != action.default_binding());
                    },
                );
                glib::Propagation::Stop
            }
        });
        record.add_controller(keys);
        record.connect_has_focus_notify({
            let page = page.downgrade();
            let active = active.clone();
            let current = current.clone();
            let feedback = feedback.clone();
            move |button| {
                if !button.has_focus() && active.get().is_some_and(|(current, _)| current == action)
                {
                    active.set(None);
                    button.set_label(&label(current.get()));
                    feedback.set_text("Recording canceled.");
                    if let Some(page) = page.upgrade() {
                        settings_command(&page, "v1 shortcut-record end\n".into(), |_| {});
                    }
                }
            }
        });
        restore.connect_clicked({
            let current = current.clone();
            let record = record.clone();
            let feedback = feedback.clone();
            let page = page.downgrade();
            move |button| {
                let Some(page) = page.upgrade() else {
                    return;
                };
                let current = current.clone();
                let record = record.clone();
                let feedback = feedback.clone();
                let button = button.clone();
                settings_work(
                    &page,
                    move || send_command(&format!("v1 shortcut {} default\n", action.id())),
                    move |result| match result {
                        Ok(()) => {
                            current.set(action.default_binding());
                            record.set_label(&label(current.get()));
                            button.set_sensitive(false);
                            feedback.set_text("Default shortcut restored.");
                        }
                        Err(error) => feedback.set_text(&error),
                    },
                );
            }
        });
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settle() {
        let until = std::time::Instant::now() + Duration::from_millis(150);
        while std::time::Instant::now() < until {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    #[ignore = "requires an isolated GTK display and OUTPOST_SHORTCUT_TEST=1"]
    fn recorder_captures_saves_clears_and_restores() {
        use std::os::unix::net::UnixListener;
        assert_eq!(env::var("OUTPOST_SHORTCUT_TEST").as_deref(), Ok("1"));
        let socket = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
        assert!(
            !socket.exists(),
            "never replace a running compositor socket"
        );
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let mut commands = Vec::new();
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while commands.len() < 12 && std::time::Instant::now() < until {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        let mut command = String::new();
                        stream.read_to_string(&mut command).unwrap();
                        if command.starts_with("v1 application-notification ") {
                            stream.write_all(b"ok\n").unwrap();
                            continue;
                        }
                        let response: &[u8] = if command == "v1 shortcut volume-up ffc6:8\n" {
                            b"error Shortcut already assigned.\n"
                        } else {
                            b"ok\n"
                        };
                        commands.push(command);
                        stream.write_all(response).unwrap();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{e}"),
                }
            }
            commands
        });
        gtk::init().unwrap();
        let page = editor();
        let scroll = ScrolledWindow::new();
        scroll.set_child(Some(&page));
        let window = gtk::Window::builder()
            .default_width(700)
            .default_height(600)
            .child(&scroll)
            .build();
        window.present();
        while glib::MainContext::default().pending() {
            glib::MainContext::default().iteration(false);
        }
        let table = page
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Grid>()
            .unwrap();
        let record = table.child_at(1, 1).unwrap().downcast::<Button>().unwrap();
        let restore = table.child_at(2, 1).unwrap().downcast::<Button>().unwrap();
        assert!(!restore.is_sensitive());
        record.emit_clicked();
        settle();
        let controllers = record.observe_controllers();
        let keys = (0..controllers.n_items())
            .find_map(|i| {
                controllers
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::EventControllerKey>()
                    .ok()
            })
            .unwrap();
        let stopped = keys.emit_by_name::<bool>(
            "key-pressed",
            &[&gdk::Key::F8, &74u32, &gdk::ModifierType::SUPER_MASK],
        );
        assert!(stopped);
        settle();
        assert!(record.label().unwrap().contains("F8"));
        assert!(restore.is_sensitive());
        record.emit_clicked();
        settle();
        keys.emit_by_name::<bool>(
            "key-pressed",
            &[&gdk::Key::BackSpace, &22u32, &gdk::ModifierType::empty()],
        );
        settle();
        assert_eq!(record.label().as_deref(), Some("Unassigned"));
        record.emit_clicked();
        settle();
        keys.emit_by_name::<bool>(
            "key-pressed",
            &[&gdk::Key::Escape, &9u32, &gdk::ModifierType::empty()],
        );
        settle();
        assert_eq!(record.label().as_deref(), Some("Unassigned"));
        record.emit_clicked();
        settle();
        keys.emit_by_name::<bool>(
            "key-pressed",
            &[&gdk::Key::F9, &75u32, &gdk::ModifierType::SUPER_MASK],
        );
        settle();
        assert_eq!(
            record.label().as_deref(),
            Some("Unassigned"),
            "rejection restores the accepted binding"
        );
        assert!(
            page.last_child()
                .unwrap()
                .downcast::<Label>()
                .unwrap()
                .text()
                .contains("already assigned")
        );
        restore.emit_clicked();
        settle();
        assert!(record.label().unwrap().contains("AudioRaiseVolume"));
        assert!(!restore.is_sensitive());
        window.close();
        assert_eq!(
            server.join().unwrap(),
            [
                "v1 shortcut-record begin\n",
                "v1 shortcut-record end\n",
                "v1 shortcut volume-up ffc5:8\n",
                "v1 shortcut-record begin\n",
                "v1 shortcut-record end\n",
                "v1 shortcut volume-up none\n",
                "v1 shortcut-record begin\n",
                "v1 shortcut-record end\n",
                "v1 shortcut-record begin\n",
                "v1 shortcut-record end\n",
                "v1 shortcut volume-up ffc6:8\n",
                "v1 shortcut volume-up default\n"
            ]
        );
        fs::remove_file(socket).unwrap();
    }

    #[test]
    fn shortcut_names_are_readable_without_a_display() {
        assert_eq!(label(None), "Unassigned");
        let name = label(Action::Mute.default_binding());
        assert!(name.contains("AudioMute"), "{name}");
        assert_eq!(label(Action::Lock.default_binding()), "Super + l");
    }
}
