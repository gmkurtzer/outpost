//! Global Settings editor. Only the compositor applies and confirms display modes.
use super::*;
use outpost_platform::monitors::{Screen, normalize};
use std::cell::RefCell;

type Mode = (u16, u16, u32);
#[derive(Clone)]
struct Display {
    screen: Screen,
    modes: Vec<Mode>,
}
fn inventory(lines: Vec<String>) -> Result<Vec<Display>, String> {
    let displays = lines
        .iter()
        .map(|line| {
            let mut parts = line.split_whitespace();
            let screen = Screen::parse(parts.next()?)?;
            let mut modes = vec![screen.mode];
            for item in parts {
                let mut values = item.split(',');
                let mode = (
                    values.next()?.parse().ok()?,
                    values.next()?.parse().ok()?,
                    values.next()?.parse().ok()?,
                );
                if !modes.contains(&mode) {
                    modes.push(mode);
                }
            }
            Some(Display { screen, modes })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|v| !v.is_empty())
        .ok_or("No connected displays reported.")?;
    Ok(displays)
}
#[derive(Clone, Copy)]
struct Map {
    x: f64,
    y: f64,
    scale: f64,
}
impl Map {
    // Round shared edges once so neighboring monitors agree down to the pixel.
    fn bounds(self, screen: &Screen) -> (i32, i32, i32, i32) {
        let x = |v| (self.x + f64::from(v) * self.scale).round() as i32;
        let y = |v| (self.y + f64::from(v) * self.scale).round() as i32;
        let (w, h) = screen.extent();
        let (left, top) = (x(screen.x), y(screen.y));
        (left, top, x(screen.x + w) - left, y(screen.y + h) - top)
    }
}
fn map(displays: &[Display], width: i32, height: i32) -> Map {
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for d in displays {
        let s = &d.screen;
        let (w, h) = s.extent();
        left = left.min(s.x);
        top = top.min(s.y);
        right = right.max(s.x + w);
        bottom = bottom.max(s.y + h);
    }
    let scale = ((width - 32) as f64 / f64::from(right - left))
        .min((height - 32) as f64 / f64::from(bottom - top))
        .max(0.0001);
    Map {
        x: (width as f64 - (right + left) as f64 * scale) / 2.,
        y: (height as f64 - (bottom + top) as f64 * scale) / 2.,
        scale,
    }
}
fn snap(displays: &[Display], index: usize, x: i32, y: i32) -> (i32, i32) {
    let (w, h) = displays[index].screen.extent();
    let mut best = (i64::MAX, x, y);
    for (i, d) in displays.iter().enumerate() {
        if i == index {
            continue;
        }
        let s = &d.screen;
        let (u, v) = s.extent();
        let align = |a: i32, b: i32, c: i32| {
            if (a - b).abs() < 60 {
                b
            } else if (a - c).abs() < 60 {
                c
            } else {
                a
            }
        };
        let ax = align(x, s.x, s.x + u - w);
        let ay = align(y, s.y, s.y + v - h);
        for (px, py) in [(s.x - w, ay), (s.x + u, ay), (ax, s.y - h), (ax, s.y + v)] {
            if px + w < s.x
                || px > s.x + u
                || py + h < s.y
                || py > s.y + v
                || ((px + w == s.x || px == s.x + u) && (py + h == s.y || py == s.y + v))
            {
                continue;
            }
            if displays.iter().enumerate().any(|(j, b)| {
                let t = &b.screen;
                let (a, b) = t.extent();
                j != index && px < t.x + a && px + w > t.x && py < t.y + b && py + h > t.y
            }) {
                continue;
            }
            let distance = i64::from(x - px).pow(2) + i64::from(y - py).pow(2);
            best = best.min((distance, px, py));
        }
    }
    (best.1, best.2)
}
fn dropdown(items: Vec<String>, current: usize, change: impl Fn(usize) + 'static) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(&items.iter().map(String::as_str).collect::<Vec<_>>());
    d.set_selected(current as u32);
    d.connect_selected_notify(move |d| {
        let index = d.selected() as usize;
        if index < items.len() {
            change(index);
        }
    });
    d
}
fn clear(group: &GtkBox) {
    while let Some(child) = group.first_child() {
        group.remove(&child);
    }
}
fn row() -> GtkBox {
    GtkBox::new(Orientation::Horizontal, 8)
}
fn root_status(root: &GtkBox, text: &str) {
    clear(root);
    let info = Label::new(Some(text));
    info.set_wrap(true);
    root.append(&info);
}
#[derive(Clone)]
struct Content {
    text: GtkBox,
    wallpaper: PathBuf,
}
fn load(root: &GtkBox, content: &Content) {
    if !root.is_sensitive() {
        return;
    }
    root_status(root, "Reading displays…");
    let weak = root.downgrade();
    let content = content.clone();
    settings_work(
        root,
        || {
            let status = request_command("v1 monitors status\n")?;
            if status
                .first()
                .is_some_and(|s| s == "pending" || s.starts_with("confirm "))
            {
                return Ok(None);
            }
            inventory(request_command_with_limit("v1 monitors list\n", 65536)?).map(Some)
        },
        move |result| {
            let Some(root) = weak.upgrade() else { return };
            match result {
                Ok(Some(list)) => editor(&root, list, &content),
                Ok(None) => confirmation(&root, &content),
                Err(e) => {
                    root_status(&root, &e);
                    root.append(&caption(
                        "Select Display again to retry.",
                        "outpost-card-detail",
                    ));
                }
            }
        },
    );
}
fn confirmation(root: &GtkBox, content: &Content) {
    let content = content.clone();
    root_status(root, "Applying display settings…");
    let label = root.first_child().unwrap().downcast::<Label>().unwrap();
    let bar = row();
    let failure = Label::new(None);
    failure.set_wrap(true);
    root.append(&failure);
    let keep = settings_action("Keep changes");
    keep.set_sensitive(false);
    let revert = settings_action("Revert");
    bar.append(&keep);
    bar.append(&revert);
    root.append(&bar);
    for (button, command) in [(&keep, "keep"), (&revert, "revert")] {
        let weak = root.downgrade();
        let failure = failure.clone();
        let content = content.clone();
        button.connect_clicked(move |_| {
            let Some(root) = weak.upgrade() else { return };
            let weak = root.downgrade();
            let failure = failure.clone();
            let content = content.clone();
            settings_work(
                &root,
                move || send_command(&format!("v1 monitors {command}\n")),
                move |result| {
                    let Some(root) = weak.upgrade() else { return };
                    match result {
                        Ok(()) => delayed_load(&root, &content),
                        Err(e) => failure.set_text(&e),
                    }
                },
            );
        });
    }
    let weak = root.downgrade();
    glib::timeout_add_local(Duration::from_millis(500), move || {
        let Some(root) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if label.parent().is_none() || !root.is_mapped() {
            return glib::ControlFlow::Break;
        }
        if !root.is_sensitive() || !label.is_sensitive() {
            return glib::ControlFlow::Continue;
        }
        let weak = root.downgrade();
        let keep = keep.clone();
        let label = label.clone();
        let content = content.clone();
        settings_work(
            &label.clone(),
            || request_command("v1 monitors status\n"),
            move |response| {
                let Some(root) = weak.upgrade() else { return };
                if label.parent().is_none() {
                    return;
                }
                match response {
                    Ok(lines) if lines.first().is_some_and(|s| s.starts_with("confirm ")) => {
                        keep.set_sensitive(true);
                        label.set_text(&format!(
                            "Keep this layout? Reverting in {} seconds.",
                            &lines[0][8..]
                        ));
                    }
                    Ok(lines) if lines.first().is_some_and(|s| s == "pending") => {}
                    Ok(_) => delayed_load(&root, &content),
                    Err(e) => {
                        root_status(&root, &e);
                        root.append(&caption(
                            "Select Display again to retry.",
                            "outpost-card-detail",
                        ));
                    }
                }
            },
        );
        glib::ControlFlow::Continue
    });
}
fn delayed_load(root: &GtkBox, content: &Content) {
    let content = content.clone();
    root_status(root, "Refreshing displays…");
    let weak = root.downgrade();
    glib::timeout_add_local_once(Duration::from_millis(700), move || {
        if let Some(root) = weak.upgrade() {
            load(&root, &content);
        }
    });
}

// Resolution and refresh rate are separate controls over the same supported modes.
fn resolutions(modes: &[Mode]) -> Vec<(u16, u16)> {
    let mut result = Vec::new();
    for &(w, h, _) in modes {
        if !result.contains(&(w, h)) {
            result.push((w, h));
        }
    }
    result
}
fn rates(modes: &[Mode], size: (u16, u16)) -> Vec<u32> {
    modes
        .iter()
        .filter(|m| (m.0, m.1) == size)
        .map(|m| m.2)
        .collect()
}
fn mode_for_size(modes: &[Mode], size: (u16, u16), preferred_hz: u32) -> Mode {
    let hz = rates(modes, size);
    (
        size.0,
        size.1,
        if hz.contains(&preferred_hz) {
            preferred_hz
        } else {
            hz[0]
        },
    )
}
fn caption(text: &str, class: &str) -> Label {
    let label = Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.);
    label
}
fn control_row(title: &str, detail: &str, control: &impl IsA<gtk::Widget>) -> GtkBox {
    let r = row();
    r.add_css_class("outpost-display-row");
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    labels.append(&caption(title, "outpost-display-label"));
    if !detail.is_empty() {
        let detail = caption(detail, "outpost-card-detail");
        detail.set_wrap(true);
        labels.append(&detail);
    }
    r.append(&labels);
    control.as_ref().set_valign(Align::Center);
    control.as_ref().set_size_request(210, -1);
    r.append(control);
    r
}
fn group() -> GtkBox {
    let g = GtkBox::new(Orientation::Vertical, 0);
    g.add_css_class("outpost-display-group");
    g
}
fn attach(parent: &GtkBox, child: &GtkBox) {
    if let Some(old) = child.parent().and_downcast::<GtkBox>() {
        old.remove(child);
    }
    parent.append(child);
}
struct Editor {
    list: RefCell<Vec<Display>>,
    original: Vec<Display>,
    selected: Cell<usize>,
    area: gtk::DrawingArea,
    preview: gtk::Fixed,
    monitors: Vec<gtk::Overlay>,
    fields: GtkBox,
    offsets: GtkBox,
    status: Label,
    apply: Button,
    reset: Button,
    drag: Cell<Option<(Map, i32, i32)>>,
}
impl Editor {
    fn preview_map(&self) -> Map {
        map(&self.list.borrow(), self.area.width(), self.area.height())
    }
    fn layout(&self) {
        let list = self.list.borrow();
        let m = self.drag.get().map_or_else(|| self.preview_map(), |d| d.0);
        for (i, d) in list.iter().enumerate() {
            let screen = &self.monitors[i];
            let (x, y, w, h) = m.bounds(&d.screen);
            if w < 32 || h < 40 {
                screen.add_css_class("compact");
            } else {
                screen.remove_css_class("compact");
            }
            screen.set_size_request(w, h);
            self.preview.move_(screen, x.into(), y.into());
            if i == self.selected.get() {
                screen.add_css_class("selected");
            } else {
                screen.remove_css_class("selected");
            }
        }
    }
    fn index_at(&self, x: f64, y: f64) -> Option<usize> {
        let m = self.drag.get().map_or_else(|| self.preview_map(), |d| d.0);
        self.list
            .borrow()
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, d)| {
                let (left, top, w, h) = m.bounds(&d.screen);
                (x >= left.into()
                    && y >= top.into()
                    && x < (left + w).into()
                    && y < (top + h).into())
                .then_some(i)
            })
    }
    fn update(&self) {
        let list = self.list.borrow();
        let mut screens = list.iter().map(|d| d.screen.clone()).collect::<Vec<_>>();
        let changed = list
            .iter()
            .map(|d| d.screen.encode())
            .ne(self.original.iter().map(|d| d.screen.encode()));
        let result = normalize(&mut screens);
        self.apply
            .set_sensitive(changed && result.is_ok() && !managed_command("v1 monitors test"));
        if managed_command("v1 monitors test") {
            self.apply
                .set_tooltip_text(Some("Managed by your administrator"));
        }
        self.reset.set_sensitive(changed);
        self.status.set_text(
            result
                .err()
                .unwrap_or("Display changes revert after 20 seconds unless kept."),
        );
        self.status.set_css_classes(&[if result.is_err() {
            "error"
        } else {
            "outpost-card-detail"
        }]);
        drop(list);
        self.layout();
    }
    fn controls(self: &Rc<Self>) {
        clear(&self.fields);
        clear(&self.offsets);
        let i = self.selected.get();
        let d = self.list.borrow()[i].clone();
        let s = &d.screen;
        let heading = row();
        let title = caption(&s.name, "outpost-section-title");
        title.set_hexpand(true);
        heading.append(&title);
        if i == 0 {
            heading.append(&caption("Primary display", "outpost-display-primary"));
        } else {
            let primary = settings_action("Make primary");
            let weak = Rc::downgrade(self);
            primary.connect_clicked(move |_| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut().swap(0, i);
                    e.selected.set(0);
                    e.controls();
                }
            });
            heading.append(&primary);
        }
        self.fields.append(&heading);
        self.fields
            .append(&caption("Display settings", "outpost-card-detail"));
        let settings = group();
        let sizes = resolutions(&d.modes);
        let weak = Rc::downgrade(self);
        let modes = d.modes.clone();
        let mode = dropdown(
            sizes.iter().map(|(w, h)| format!("{w} × {h}")).collect(),
            sizes
                .iter()
                .position(|p| *p == (s.mode.0, s.mode.1))
                .unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    let preferred = e.list.borrow()[i].screen.mode.2;
                    e.list.borrow_mut()[i].screen.mode = mode_for_size(&modes, sizes[j], preferred);
                    e.controls();
                }
            },
        );
        settings.append(&control_row("Resolution", "", &mode));
        let hz = rates(&d.modes, (s.mode.0, s.mode.1));
        let weak = Rc::downgrade(self);
        let refresh = dropdown(
            hz.iter().map(|hz| format!("{hz} Hz")).collect(),
            hz.iter().position(|hz| *hz == s.mode.2).unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut()[i].screen.mode.2 = hz[j];
                    e.update();
                }
            },
        );
        settings.append(&control_row("Refresh rate", "", &refresh));
        let angles = [0, 90, 180, 270];
        let weak = Rc::downgrade(self);
        let rotation = dropdown(
            [
                "Landscape",
                "Portrait right",
                "Landscape flipped",
                "Portrait left",
            ]
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
            angles.iter().position(|a| *a == s.rotation).unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut()[i].screen.rotation = angles[j];
                    e.update();
                }
            },
        );
        settings.append(&control_row("Orientation", "", &rotation));
        // Retain arbitrary valid saved values as well as the convenient preset steps.
        let mut scales = (100..=300).step_by(25).collect::<Vec<u16>>();
        if !scales.contains(&s.zoom) {
            scales.push(s.zoom);
            scales.sort_unstable();
        }
        let weak = Rc::downgrade(self);
        let scale = dropdown(
            scales.iter().map(|v| format!("{v}%")).collect(),
            scales.iter().position(|v| *v == s.zoom).unwrap(),
            move |j| {
                if let Some(e) = weak.upgrade() {
                    e.list.borrow_mut()[i].screen.zoom = scales[j];
                    e.update();
                }
            },
        );
        settings.append(&control_row(
            "Display scale",
            "Size of items on this display.",
            &scale,
        ));
        self.fields.append(&settings);
        for (field, value) in [("Horizontal position", s.x), ("Vertical position", s.y)] {
            let spin = gtk::SpinButton::with_range(-16384., 16384., 1.);
            spin.set_value(value.into());
            spin.set_width_chars(6);
            let weak = Rc::downgrade(self);
            spin.connect_value_changed(move |spin| {
                if let Some(e) = weak.upgrade() {
                    let mut list = e.list.borrow_mut();
                    if field == "Horizontal position" {
                        list[i].screen.x = spin.value_as_int();
                    } else {
                        list[i].screen.y = spin.value_as_int();
                    }
                    drop(list);
                    e.update();
                }
            });
            self.offsets
                .append(&control_row(field, "Logical pixels", &spin));
        }
        self.update();
    }
}
fn editor(root: &GtkBox, list: Vec<Display>, content: &Content) {
    clear(root);
    let header = row();
    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    labels.append(&caption("Display", "outpost-section-title"));
    labels.append(&caption(
        "Manage your screens and how content appears.",
        "outpost-card-detail",
    ));
    header.append(&labels);
    root.append(&header);
    let body = GtkBox::new(Orientation::Vertical, 8);
    let scroll = ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_overlay_scrolling(false);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    root.append(&scroll);
    let card = GtkBox::new(Orientation::Vertical, 0);
    card.add_css_class("outpost-display-preview");
    card.append(&caption(
        &format!(
            "{} display{} connected",
            list.len(),
            if list.len() == 1 { "" } else { "s" }
        ),
        "outpost-display-label",
    ));
    let overlay = gtk::Overlay::new();
    let area = gtk::DrawingArea::new();
    area.set_content_height(184);
    area.set_cursor_from_name(Some("grab"));
    area.set_hexpand(true);
    overlay.set_child(Some(&area));
    let preview = gtk::Fixed::new();
    preview.set_can_target(false);
    overlay.add_overlay(&preview);
    overlay.set_measure_overlay(&preview, false);
    // Labels and stands must never impose their natural size on the map.
    let monitors = (0..list.len())
        .map(|i| {
            let screen = gtk::Overlay::new();
            screen.add_css_class("outpost-display-monitor");
            screen.set_overflow(gtk::Overflow::Hidden);
            let picture = background_preview::picture(content.wallpaper.clone());
            picture.set_can_shrink(true);
            // The native bounded wallpaper decoder is shared with Background settings.
            screen.set_child(Some(&GtkBox::new(Orientation::Vertical, 0)));
            screen.add_overlay(&picture);
            screen.set_measure_overlay(&picture, false);
            picture.set_keep_aspect_ratio(false);
            let number = Label::new(Some(&(i + 1).to_string()));
            number.add_css_class("outpost-display-number");
            screen.add_overlay(&number);
            preview.put(&screen, 0., 0.);
            screen
        })
        .collect();
    let e = Rc::new(Editor {
        original: list.clone(),
        list: RefCell::new(list),
        selected: Cell::new(0),
        area: area.clone(),
        preview,
        monitors,
        fields: GtkBox::new(Orientation::Vertical, 5),
        offsets: GtkBox::new(Orientation::Vertical, 0),
        status: Label::new(None),
        apply: settings_action("Apply changes"),
        reset: settings_action("Reset changes"),
        drag: Cell::new(None),
    });
    let weak = Rc::downgrade(&e);
    area.connect_resize(move |_, _, _| {
        if let Some(e) = weak.upgrade() {
            e.layout();
        }
    });
    let drag = gtk::GestureDrag::new();
    let weak = Rc::downgrade(&e);
    drag.connect_drag_begin(move |_, x, y| {
        let Some(e) = weak.upgrade() else { return };
        if let Some(i) = e.index_at(x, y) {
            let list = e.list.borrow();
            let s = &list[i].screen;
            e.selected.set(i);
            e.drag.set(Some((e.preview_map(), s.x, s.y)));
            e.area.set_cursor_from_name(Some("grabbing"));
            e.layout();
        }
    });
    let weak = Rc::downgrade(&e);
    drag.connect_drag_update(move |_, dx, dy| {
        let Some(e) = weak.upgrade() else { return };
        let Some((m, x, y)) = e.drag.get() else {
            return;
        };
        let mut list = e.list.borrow_mut();
        let i = e.selected.get();
        let offset =
            |n: i32, d: f64| (n as f64 + d / m.scale).round().clamp(-16384., 16384.) as i32;
        let (x, y) = snap(&list, i, offset(x, dx), offset(y, dy));
        list[i].screen.x = x;
        list[i].screen.y = y;
        drop(list);
        e.layout();
    });
    let weak = Rc::downgrade(&e);
    drag.connect_drag_end(move |_, _, _| {
        if let Some(e) = weak.upgrade() {
            e.drag.set(None);
            e.area.set_cursor_from_name(Some("grab"));
            e.controls();
        }
    });
    area.set_has_tooltip(true);
    let weak = Rc::downgrade(&e);
    area.connect_query_tooltip(move |_, x, y, _, tooltip| {
        let Some(e) = weak.upgrade() else {
            return false;
        };
        let Some(i) = e.index_at(x.into(), y.into()) else {
            return false;
        };
        tooltip.set_text(Some(&format!(
            "Display {} · {}",
            i + 1,
            e.list.borrow()[i].screen.name
        )));
        true
    });
    let click = GestureClick::new();
    click.set_button(1);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(&e);
    click.connect_pressed(move |_, _, x, y| {
        if let Some(e) = weak.upgrade()
            && let Some(i) = e.index_at(x, y)
        {
            e.selected.set(i);
            e.controls();
        }
    });
    area.add_controller(drag.clone());
    area.add_controller(click.clone());
    click.group_with(&drag);
    card.append(&overlay);
    if e.list.borrow().len() > 1 {
        card.append(&caption(
            "Click a monitor to edit its settings. Drag to arrange.",
            "outpost-card-detail",
        ));
    }
    body.append(&card);
    body.append(&e.fields);
    body.append(&caption("Text & interface", "outpost-section-title"));
    attach(&body, &content.text);
    let advanced = GtkBox::new(Orientation::Vertical, 0);
    advanced.add_css_class("outpost-display-advanced");
    let summary = GtkBox::new(Orientation::Vertical, 2);
    summary.append(&caption("Advanced", "outpost-display-label"));
    summary.append(&caption(
        "Precise positioning in logical pixels",
        "outpost-card-detail",
    ));
    let disclosure = ToggleButton::new();
    disclosure.add_css_class("outpost-display-disclosure");
    let heading = row();
    summary.set_hexpand(true);
    heading.append(&summary);
    let chevron = Image::from_icon_name("pan-down-symbolic");
    heading.append(&chevron);
    disclosure.set_child(Some(&heading));
    advanced.append(&disclosure);
    let details = GtkBox::new(Orientation::Vertical, 10);
    details.append(&e.offsets);
    if e.list.borrow().len() > 1 {
        let arrange = settings_action("Arrange in row");
        let weak = Rc::downgrade(&e);
        arrange.connect_clicked(move |_| {
            if let Some(e) = weak.upgrade() {
                let mut x = 0;
                for d in e.list.borrow_mut().iter_mut() {
                    d.screen.x = x;
                    d.screen.y = 0;
                    x += d.screen.extent().0;
                }
                e.controls();
            }
        });
        details.append(&arrange);
    }
    details.set_visible(false);
    disclosure.connect_toggled({
        let details = details.clone();
        move |button| {
            details.set_visible(button.is_active());
            chevron.set_icon_name(Some(if button.is_active() {
                "pan-up-symbolic"
            } else {
                "pan-down-symbolic"
            }));
        }
    });
    advanced.append(&details);
    body.append(&advanced);
    let bar = row();
    bar.add_css_class("outpost-display-footer");
    e.status.set_wrap(true);
    e.status.set_xalign(0.);
    e.status.set_hexpand(true);
    bar.append(&e.status);
    let weak = Rc::downgrade(&e);
    e.reset.connect_clicked(move |_| {
        if let Some(e) = weak.upgrade() {
            e.list.replace(e.original.clone());
            e.selected.set(0);
            e.controls();
        }
    });
    bar.append(&e.reset);
    e.apply.add_css_class("suggested-action");
    let content = content.clone();
    let weak = root.downgrade();
    let apply = e.apply.clone();
    let weak_editor = Rc::downgrade(&e);
    apply.connect_clicked(move |_| {
        let (Some(root), Some(e)) = (weak.upgrade(), weak_editor.upgrade()) else {
            return;
        };
        let items = e
            .list
            .borrow()
            .iter()
            .map(|d| d.screen.encode())
            .collect::<Vec<_>>()
            .join(" ");
        let weak = root.downgrade();
        let content = content.clone();
        settings_command(&root, format!("v1 monitors test {items}\n"), move |ok| {
            if ok && let Some(root) = weak.upgrade() {
                confirmation(&root, &content);
            }
        });
    });
    bar.append(&apply);
    // Keep the editor alive only while this row belongs to the panel.
    e.controls();
    bar.connect_map(move |_| e.update());
    root.append(&bar);
}
pub fn panel(text: GtkBox, wallpaper: PathBuf) -> (GtkBox, Rc<dyn Fn()>) {
    let root = GtkBox::new(Orientation::Vertical, 8);
    root.add_css_class("outpost-display-page");
    root.set_vexpand(true);
    let content = Content { text, wallpaper };
    let weak = root.downgrade();
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(root) = weak.upgrade()
            && root.is_mapped()
        {
            load(&root, &content);
        }
    });
    root.connect_map({
        let refresh = Rc::clone(&refresh);
        move |_| refresh()
    });
    (root, refresh)
}
#[test]
fn snap_vertical_and_horizontal_edges() {
    let list = inventory(vec![
        "DP-1,1920,1080,60,0,100,0,0 1920,1080,60".into(),
        "DP-2,1080,1920,60,0,100,1920,0".into(),
    ])
    .unwrap();
    assert_eq!(snap(&list, 1, 132, -1070), (132, -1920));
    assert_eq!(snap(&list, 1, 1910, 30), (1920, 0));
}

#[test]
#[ignore = "requires a private Wayland session and a test control socket"]
fn display_editor_round_trip() {
    use std::os::unix::net::UnixListener;
    assert_eq!(env::var("OUTPOST_SETTINGS_TEST").as_deref(), Ok("1"));
    let path = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
    let listener = UnixListener::bind(&path).unwrap();
    let server = std::thread::spawn(move || {
        let mut tests = 0;
        let mut active = false;
        let mut kept = false;
        let mut reverted = false;
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut command = String::new();
            stream.read_to_string(&mut command).unwrap();
            let response = match command.trim() {
                "v1 monitors list" => {
                    "ok\nDP-1,1920,1080,60,0,100,0,0 1920,1080,120 1280,720,60\nDP-2,1080,1920,60,0,100,1920,0\n"
                }
                "v1 monitors keep" => {
                    active = false;
                    kept = true;
                    "ok\n"
                }
                "v1 monitors revert" => {
                    reverted = true;
                    "ok\n"
                }
                "v1 monitors status" if active => "ok\nconfirm 19\n",
                "v1 monitors status" => "ok\nidle\n",
                "v1 monitors test DP-1,1920,1080,120,0,100,0,0 DP-2,1080,1920,60,0,100,1920,0" => {
                    active = true;
                    tests += 1;
                    "ok\n"
                }
                other => panic!("unexpected {other}"),
            };
            stream.write_all(response.as_bytes()).unwrap();
            if kept && reverted {
                return tests;
            }
        }
        0
    });
    gtk::init().unwrap();
    let (root, _) = panel(
        GtkBox::new(Orientation::Vertical, 0),
        PathBuf::from("/missing.png"),
    );
    let window = gtk::Window::new();
    window.set_default_size(530, 550);
    window.set_child(Some(&root));
    window.present();
    fn button(w: &gtk::Widget, name: &str) -> Option<Button> {
        if let Some(b) = w.downcast_ref::<Button>()
            && b.label().as_deref() == Some(name)
            && b.is_sensitive()
        {
            return Some(b.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(b) = button(&c, name) {
                return Some(b);
            }
            child = c.next_sibling();
        }
        None
    }
    fn control(w: &gtk::Widget, name: &str) -> Option<gtk::DropDown> {
        if w.has_css_class("outpost-display-row") {
            let mut child = w.first_child();
            let mut matches = false;
            while let Some(c) = child {
                matches |= c
                    .first_child()
                    .and_downcast::<Label>()
                    .is_some_and(|l| l.text() == name);
                if matches && let Some(dropdown) = c.downcast_ref::<gtk::DropDown>() {
                    return Some(dropdown.clone());
                }
                child = c.next_sibling();
            }
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(d) = control(&c, name) {
                return Some(d);
            }
            child = c.next_sibling();
        }
        None
    }
    for name in [
        "Edit",
        "Reset changes",
        "Edit",
        "Apply changes",
        "Remap",
        "Keep changes",
        "Edit",
        "Apply changes",
        "Revert",
    ] {
        let start = std::time::Instant::now();
        loop {
            while glib::MainContext::default().iteration(false) {}
            if name == "Edit" && control(root.upcast_ref(), "Refresh rate").is_some() {
                assert!(button(root.upcast_ref(), "Apply changes").is_none());
                control(root.upcast_ref(), "Resolution")
                    .unwrap()
                    .set_selected(1);
                assert_eq!(
                    control(root.upcast_ref(), "Refresh rate")
                        .unwrap()
                        .model()
                        .unwrap()
                        .n_items(),
                    1
                );
                assert!(
                    button(root.upcast_ref(), "Apply changes").is_none(),
                    "a disconnected layout cannot be applied"
                );
                button(root.upcast_ref(), "Reset changes")
                    .unwrap()
                    .emit_clicked();
                assert_eq!(
                    control(root.upcast_ref(), "Refresh rate")
                        .unwrap()
                        .model()
                        .unwrap()
                        .n_items(),
                    2
                );
                control(root.upcast_ref(), "Refresh rate")
                    .unwrap()
                    .set_selected(1);
                assert!(button(root.upcast_ref(), "Apply changes").is_some());
                break;
            }
            if name == "Remap" && button(root.upcast_ref(), "Keep changes").is_some() {
                root.set_visible(false);
                root.set_visible(true);
                break;
            }
            if let Some(b) = button(root.upcast_ref(), name) {
                b.emit_clicked();
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(4), "missing {name}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert_eq!(server.join().unwrap(), 2);
    window.close();
    fs::remove_file(path).unwrap();
}

#[test]
fn resolution_and_refresh_choices_stay_within_supported_modes() {
    let modes = [
        (1920, 1080, 60),
        (1920, 1080, 120),
        (1280, 720, 60),
        (2560, 1440, 144),
    ];
    assert_eq!(
        resolutions(&modes),
        [(1920, 1080), (1280, 720), (2560, 1440)]
    );
    assert_eq!(rates(&modes, (1920, 1080)), [60, 120]);
    assert_eq!(mode_for_size(&modes, (1920, 1080), 120), (1920, 1080, 120));
    assert_eq!(mode_for_size(&modes, (1280, 720), 120), (1280, 720, 60));
    for size in resolutions(&modes) {
        for hz in [30, 60, 120, 144] {
            assert!(modes.contains(&mode_for_size(&modes, size, hz)));
        }
    }
}

#[test]
fn inventory_preserves_current_modes_and_rejects_missing_displays() {
    let d = inventory(vec![
        "DP-1,1920,1080,60,0,113,0,0 1920,1080,60 1920,1080,120".into(),
    ])
    .unwrap();
    assert_eq!(d[0].modes, [(1920, 1080, 60), (1920, 1080, 120)]);
    assert_eq!(d[0].screen.zoom, 113);
    assert!(inventory(vec![]).is_err());
    assert!(inventory(vec!["invalid".into()]).is_err());
}

#[test]
#[ignore = "requires native GTK display; exports the real Global Settings display page"]
fn native_display_page_review() {
    use std::os::unix::net::UnixListener;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    let path = outpost_tokens::runtime_path(CONTROL_SOCKET_FILE);
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let server_reads = reads.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_server = stop.clone();
    let server = std::thread::spawn(move || {
        while !stop_server.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut command = String::new();
                    stream.read_to_string(&mut command).unwrap();
                    let response = match command.trim() {
                        "v1 monitors list" => {
                            server_reads.fetch_add(1, Ordering::Relaxed);
                            "ok\nVirtual-1,1280,800,120,0,100,0,0 1280,800,60\n"
                        }
                        "v1 monitors status" => "ok\nidle\n",
                        other => panic!("unexpected display review command: {other}"),
                    };
                    stream.write_all(response.as_bytes()).unwrap();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("{e}"),
            }
        }
    });
    gtk::init().unwrap();
    let app = Application::builder()
        .application_id("org.resf.outpost.DisplayReview")
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    build_ui(&app, 0);
    let window = app.windows().into_iter().next().unwrap();
    fn descendants(w: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut all = vec![w.clone()];
        let mut child = w.first_child();
        while let Some(c) = child {
            all.extend(descendants(&c));
            child = c.next_sibling();
        }
        all
    }
    let (workspace_settings, _) = settings_panel_for(1, false);
    let workspace_widgets = descendants(workspace_settings.upcast_ref());
    assert!(
        workspace_widgets
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Stack>())
            .all(|s| s.child_by_name("display").is_none())
    );
    assert!(
        !workspace_widgets
            .iter()
            .filter_map(|w| w.downcast_ref::<Label>())
            .any(|l| l.text() == "Display" || l.text() == "Desktop zoom")
    );
    let widgets = descendants(window.upcast_ref());
    let stack = widgets
        .iter()
        .find_map(|w| w.downcast_ref::<gtk::Stack>())
        .unwrap();
    for widget in &widgets {
        if let Some(button) = widget.downcast_ref::<Button>()
            && button.has_css_class("outpost-nav-row")
            && descendants(widget).iter().any(|w| {
                w.downcast_ref::<Label>()
                    .is_some_and(|l| l.text() == "Display")
            })
        {
            button.emit_clicked();
        }
    }
    assert_eq!(stack.visible_child_name().as_deref(), Some("display"));
    let panel = descendants(window.upcast_ref())
        .into_iter()
        .find(|w| w.has_css_class("outpost-display-page"))
        .unwrap()
        .downcast::<GtkBox>()
        .unwrap();
    // Render real widgets with deterministic monitor inventory, without changing hardware.
    let content = Content {
        text: setting_choice_row(
            "Application text size",
            "Text size in supported applications.",
            [
                (
                    "Small",
                    PreferenceCommand::ApplicationScale(85).encode(),
                    false,
                ),
                (
                    "Comfortable",
                    PreferenceCommand::ApplicationScale(100).encode(),
                    true,
                ),
                (
                    "Large",
                    PreferenceCommand::ApplicationScale(115).encode(),
                    false,
                ),
            ],
        ),
        wallpaper: background_selection_display("aurora-fold", "workspace-background").1,
    };
    // Finish the original asynchronous inventory request before injecting the fixture.
    for _ in 0..50 {
        while glib::MainContext::default().iteration(false) {}
        std::thread::sleep(Duration::from_millis(10));
    }
    let navigation = widgets
        .iter()
        .find_map(|w| {
            w.downcast_ref::<Button>().filter(|b| {
                b.has_css_class("outpost-nav-row")
                    && descendants(w).iter().any(|c| {
                        c.downcast_ref::<Label>()
                            .is_some_and(|l| l.text() == "Display")
                    })
            })
        })
        .unwrap();
    let previous = reads.load(Ordering::Relaxed);
    assert!(previous > 0, "opening Display reads its inventory");
    navigation.emit_clicked();
    let started = std::time::Instant::now();
    while reads.load(Ordering::Relaxed) == previous || !panel.is_sensitive() {
        while glib::MainContext::default().iteration(false) {}
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "clicking the current Display page must reload"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        reads.load(Ordering::Relaxed),
        previous + 1,
        "one page click issues one inventory read"
    );
    for (name, lines, width, height) in [
        (
            "single",
            vec!["Virtual-1,1280,800,120,0,100,0,0 1280,800,60".into()],
            1280,
            960,
        ),
        (
            "multiple",
            vec![
                "DP-1,1920,1080,60,0,100,0,0 1920,1080,120 1280,720,60".into(),
                "DP-2,1920,1080,60,0,100,1920,0".into(),
            ],
            1280,
            1000,
        ),
        (
            "ultrawide",
            vec![
                "HDMI-A-3,3440,1440,60,0,150,0,0".into(),
                "DP-3,2560,1440,60,270,150,2293,0".into(),
                "DP-1,3840,2160,30,270,150,3253,0".into(),
            ],
            1100,
            880,
        ),
        (
            "mixed-scale",
            vec![
                "DP-1,3840,2160,60,270,100,0,0".into(),
                "DP-2,640,480,60,0,300,2160,0".into(),
            ],
            1000,
            800,
        ),
        (
            "compact",
            vec!["Virtual-1,1280,800,120,0,100,0,0".into()],
            800,
            700,
        ),
    ] {
        window
            .surface()
            .unwrap()
            .emit_by_name::<()>("layout", &[&width, &height]);
        window.set_default_size(width, height);
        let inventory = inventory(lines).unwrap();
        editor(&panel, inventory.clone(), &content);
        for _ in 0..60 {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(10));
        }
        let widgets = descendants(panel.upcast_ref());
        assert!(
            !widgets
                .iter()
                .filter_map(|w| w.downcast_ref::<Label>())
                .any(|l| l.text() == "Refresh")
        );
        assert!(
            !widgets
                .iter()
                .filter_map(|w| w.downcast_ref::<Label>())
                .any(|l| l.text() == "Desktop zoom")
        );
        assert_eq!(
            widgets
                .iter()
                .filter(|w| w.has_css_class("outpost-display-row"))
                .count(),
            6
        );
        let apply = widgets
            .iter()
            .find_map(|w| {
                w.downcast_ref::<Button>()
                    .filter(|b| b.label().as_deref() == Some("Apply changes"))
            })
            .unwrap();
        assert!(!apply.is_sensitive());
        let footer_bounds = apply.compute_bounds(&window).unwrap();
        assert!(
            footer_bounds.y() >= 0.
                && footer_bounds.y() + footer_bounds.height() <= window.height() as f32,
            "{name}: Apply must remain visible"
        );
        if inventory.len() > 1 {
            let area = widgets
                .iter()
                .find_map(|w| w.downcast_ref::<gtk::DrawingArea>())
                .unwrap();
            let m = map(&inventory, area.width(), area.height());
            let controllers = area.observe_controllers();
            let drag = (0..controllers.n_items())
                .find_map(|i| controllers.item(i).and_downcast::<gtk::GestureDrag>())
                .unwrap();
            let icons: Vec<_> = widgets
                .iter()
                .filter(|w| w.has_css_class("outpost-display-monitor"))
                .collect();
            assert_eq!(icons.len(), inventory.len());
            for (icon, display) in icons.iter().zip(&inventory) {
                let rect = icon.compute_bounds(area).unwrap();
                let (x, y, w, h) = m.bounds(&display.screen);
                assert_eq!(
                    (
                        rect.x().round() as i32,
                        rect.y().round() as i32,
                        rect.width().round() as i32,
                        rect.height().round() as i32
                    ),
                    (x, y, w, h),
                    "{name}: drawn bounds must match hit testing"
                );
                let target = area
                    .parent()
                    .unwrap()
                    .pick(
                        f64::from(x + w / 2),
                        f64::from(y + h / 2),
                        gtk::PickFlags::DEFAULT,
                    )
                    .unwrap();
                assert_eq!(&target, area.upcast_ref::<gtk::Widget>());
            }
            for pair in icons.windows(2) {
                let a = pair[0].compute_bounds(area).unwrap();
                let b = pair[1].compute_bounds(area).unwrap();
                assert!(
                    (a.x() + a.width() - b.x()).abs() < 0.01,
                    "{name}: shared edge"
                );
            }
            let last = &inventory.last().unwrap().screen;
            let (left, top, w, h) = m.bounds(last);
            let x = f64::from(left + w / 2);
            let y = f64::from(top + h / 2);
            let click = (0..controllers.n_items())
                .find_map(|i| controllers.item(i).and_downcast::<GestureClick>())
                .unwrap();
            click.emit_by_name::<()>("pressed", &[&1i32, &x, &y]);
            assert!(
                descendants(panel.upcast_ref())
                    .iter()
                    .filter_map(|w| w.downcast_ref::<Label>())
                    .any(|l| l.has_css_class("outpost-section-title")
                        && l.text() == last.name.as_str())
            );
            assert!(
                !apply.is_sensitive(),
                "selection alone must not stage changes"
            );
            drag.emit_by_name::<()>("drag-begin", &[&x, &y]);
            // Move the rightmost display below the first one.
            let dx = -f64::from(last.x) * m.scale;
            let dy = f64::from(inventory[0].screen.extent().1) * m.scale;
            drag.emit_by_name::<()>("drag-update", &[&dx, &dy]);
            drag.emit_by_name::<()>("drag-end", &[&0., &0.]);
            assert!(
                apply.is_sensitive(),
                "dragging to a connected layout enables Apply"
            );
            let positions: Vec<_> = descendants(panel.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::SpinButton>())
                .map(|spin| spin.value_as_int())
                .collect();
            assert_eq!(positions, [0, inventory[0].screen.extent().1], "{name}");
            let find = |name: &str| {
                descendants(panel.upcast_ref())
                    .into_iter()
                    .find_map(|w| {
                        w.downcast::<Button>()
                            .ok()
                            .filter(|b| b.label().as_deref() == Some(name))
                    })
                    .unwrap()
            };
            find("Make primary").emit_clicked();
            assert!(apply.is_sensitive());
            find("Reset changes").emit_clicked();
            assert!(!apply.is_sensitive());
        }
        let disclosure = widgets
            .iter()
            .find_map(|w| {
                w.downcast_ref::<ToggleButton>()
                    .filter(|b| b.has_css_class("outpost-display-disclosure"))
            })
            .unwrap();
        disclosure.set_active(true);
        assert!(
            descendants(panel.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::SpinButton>())
                .all(|w| w.is_visible())
        );
        disclosure.set_active(false);
        let text = widgets
            .iter()
            .find(|w| w.has_css_class("outpost-segmented"))
            .unwrap();
        assert!(text.width() > 200 && text.width() < panel.width());
        for _ in 0..20 {
            while glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(10));
        }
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
                .save_to_png(PathBuf::from(directory).join(format!("display-{name}.png")))
                .unwrap();
        }
    }
    window.close();
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    fs::remove_file(path).unwrap();
}
