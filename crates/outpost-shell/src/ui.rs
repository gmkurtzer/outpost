use gtk::{
    Align, Box as GtkBox, Button, Image, Label, Orientation, PolicyType, Popover, Revealer,
    RevealerTransitionType, ScrolledWindow, SearchEntry, Separator, Widget, prelude::*,
};
use outpost_tokens::{
    CONTROL_TARGET, PANEL_HEIGHT, PANEL_OUTPUT_PERCENT, PANEL_WIDTH, STATUS_CLUSTER_SPACING,
    STATUS_CONTROL_TARGET, STATUS_ICON_SIZE,
};
use std::{path::PathBuf, rc::Rc, time::Duration};

#[derive(Clone)]
pub struct PanelButton {
    button: Button,
    popover: Popover,
    refresh_size: Rc<dyn Fn()>,
}

impl std::ops::Deref for PanelButton {
    type Target = Button;

    fn deref(&self) -> &Self::Target {
        &self.button
    }
}

impl PanelButton {
    pub fn widget(&self) -> &Button {
        &self.button
    }

    pub fn popover(&self) -> Popover {
        self.popover.clone()
    }

    pub fn popup(&self) {
        self.popover.popup();
    }

    pub fn refresh_size(&self) {
        (self.refresh_size)();
    }
}

pub const PANEL_RAIL_OFFSET: i32 = 0;
pub const PANEL_AUTOHIDE: bool = false;
pub const STATUS_TRAY_WIDTH: i32 = 40;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelContract {
    pub width: i32,
    pub height: i32,
    pub transition_ms: u32,
    pub has_close_control: bool,
    pub rail_adjacent: bool,
    pub top_aligned: bool,
    pub has_backdrop: bool,
    pub max_output_percent: i32,
    pub scrolls_vertically: bool,
}

pub const PANEL_CONTRACT: PanelContract = PanelContract {
    width: PANEL_WIDTH,
    height: PANEL_HEIGHT,
    transition_ms: 200,
    has_close_control: false,
    rail_adjacent: true,
    top_aligned: true,
    has_backdrop: false,
    max_output_percent: PANEL_OUTPUT_PERCENT,
    scrolls_vertically: true,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatusContract {
    pub target: i32,
    pub icon_size: i32,
    pub spacing: i32,
    pub has_backdrop: bool,
    pub autohide: bool,
}

pub const STATUS_CONTRACT: StatusContract = StatusContract {
    target: STATUS_CONTROL_TARGET,
    icon_size: STATUS_ICON_SIZE,
    spacing: STATUS_CLUSTER_SPACING,
    has_backdrop: false,
    autohide: false,
};

fn attach_panel_popover(
    popover: &Popover,
    content: &impl IsA<Widget>,
    workspace: usize,
    key: &str,
) -> Rc<dyn Fn()> {
    let surface = GtkBox::new(Orientation::Horizontal, 0);
    surface.add_css_class("outpost-panel-surface");
    let transition = Revealer::new();
    transition.set_transition_type(RevealerTransitionType::Crossfade);
    transition.set_transition_duration(PANEL_CONTRACT.transition_ms);
    transition.set_reveal_child(false);
    transition.set_child(Some(content));

    let viewport = ScrolledWindow::new();
    viewport.set_policy(
        PolicyType::Never,
        if content.has_css_class("outpost-fixed-panel") {
            PolicyType::Never
        } else {
            PolicyType::Automatic
        },
    );
    viewport.set_propagate_natural_width(false);
    viewport.set_propagate_natural_height(false);
    viewport.set_child(Some(&transition));
    surface.append(&viewport);
    let refresh = resizable_surface(
        &surface,
        &viewport,
        workspace,
        key,
        false,
        (PANEL_WIDTH, PANEL_HEIGHT),
    );

    popover.set_has_arrow(false);
    popover.set_child(Some(&surface));
    popover.connect_map({
        let transition = transition.clone();
        move |popover| {
            transition.set_reveal_child(false);
            let popover = popover.downgrade();
            let transition = transition.clone();
            gtk::glib::idle_add_local_once(move || {
                if popover.upgrade().is_some_and(|popover| popover.is_mapped()) {
                    transition.set_reveal_child(true);
                }
            });
        }
    });
    popover.connect_unmap(move |_| transition.set_reveal_child(false));
    refresh
}

fn find_revealer(widget: &Widget) -> Option<Revealer> {
    if let Ok(revealer) = widget.clone().downcast::<Revealer>() {
        return Some(revealer);
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(revealer) = find_revealer(&current) {
            return Some(revealer);
        }
        child = current.next_sibling();
    }
    None
}

fn animated_popdown(popover: &Popover) {
    let Some(revealer) = find_revealer(popover.upcast_ref()) else {
        popover.popdown();
        return;
    };
    revealer.set_reveal_child(false);
    let popover = popover.clone();
    gtk::glib::timeout_add_local_once(
        Duration::from_millis(u64::from(PANEL_CONTRACT.transition_ms)),
        move || popover.popdown(),
    );
}

pub fn icon_button(icon: &str, tooltip: &str) -> Button {
    let button = Button::new();
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(24);
    button.set_child(Some(&image));
    button.set_size_request(CONTROL_TARGET, CONTROL_TARGET);
    button.set_halign(Align::Center);
    button.set_tooltip_text(Some(tooltip));
    button
}

pub fn date_panel_button(
    workspace: usize,
    tooltip: &str,
    content: &impl IsA<Widget>,
) -> PanelButton {
    let button = Button::new();
    button.add_css_class("outpost-date-button");
    button.add_css_class("outpost-status-button");
    button.set_size_request(STATUS_TRAY_WIDTH, STATUS_CONTRACT.target + 6);
    button.set_halign(Align::Center);
    button.set_tooltip_text(Some(tooltip));

    let clock = GtkBox::new(Orientation::Vertical, 0);
    clock.set_halign(Align::Center);
    let weekday = Label::new(None);
    weekday.add_css_class("outpost-date-day");
    weekday.add_css_class("outpost-date-weekday");
    let date = Label::new(None);
    date.add_css_class("outpost-date-day");
    let time = Label::new(None);
    time.add_css_class("outpost-date-time");
    clock.append(&weekday);
    clock.append(&date);
    clock.append(&time);
    refresh_rail_clock(&clock);
    let weak_clock = clock.downgrade();
    gtk::glib::timeout_add_seconds_local(5, move || {
        let Some(clock) = weak_clock.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        refresh_rail_clock(&clock);
        gtk::glib::ControlFlow::Continue
    });
    button.set_child(Some(&clock));

    let popover = Popover::new();
    popover.add_css_class("outpost-status-popover");
    popover.set_position(gtk::PositionType::Right);
    popover.set_offset(PANEL_RAIL_OFFSET, 0);
    popover.set_autohide(STATUS_CONTRACT.autohide);
    let refresh = attach_status_popover(&popover, content, workspace, tooltip);
    panel_control(button, popover, refresh)
}

pub(super) fn refresh_rail_clock(clock: &GtkBox) {
    let (weekday, date, time) = crate::date_labels();
    let horizontal = clock.orientation() == Orientation::Horizontal;
    let texts = if horizontal {
        [format!("{weekday} ·"), format!("{date} ·"), time]
    } else {
        [weekday, date, time]
    };
    let mut child = clock.first_child();
    for text in texts {
        if let Some(widget) = child {
            child = widget.next_sibling();
            if let Some(label) = widget.downcast_ref::<Label>() {
                label.set_text(&text);
            }
        }
    }
}

pub fn panel_button(
    workspace: usize,
    icon: &str,
    tooltip: &str,
    content: &impl IsA<Widget>,
) -> PanelButton {
    let button = icon_button(icon, tooltip);
    button.set_size_request(CONTROL_TARGET, CONTROL_TARGET);
    button.set_halign(Align::Center);

    let popover = Popover::new();
    popover.add_css_class("outpost-panel");
    popover.set_position(gtk::PositionType::Right);
    popover.set_offset(PANEL_RAIL_OFFSET, 0);
    popover.set_autohide(PANEL_AUTOHIDE);
    let refresh = attach_panel_popover(&popover, content, workspace, tooltip);
    panel_control(button, popover, refresh)
}

pub fn status_panel_button(
    workspace: usize,
    icon: &str,
    tooltip: &str,
    content: &impl IsA<Widget>,
) -> PanelButton {
    let button = icon_button(icon, tooltip);
    button.add_css_class("outpost-status-button");
    button.set_size_request(STATUS_CONTRACT.target, STATUS_CONTRACT.target);
    button.set_halign(Align::Center);

    let popover = Popover::new();
    popover.add_css_class("outpost-status-popover");
    popover.set_position(gtk::PositionType::Right);
    popover.set_offset(0, 0);
    popover.set_autohide(STATUS_CONTRACT.autohide);
    let refresh = attach_status_popover(&popover, content, workspace, tooltip);
    panel_control(button, popover, refresh)
}

pub fn overview_status_button(
    icon: &str,
    tooltip: &str,
    content: &impl IsA<Widget>,
) -> PanelButton {
    let button = icon_button(icon, tooltip);
    button.add_css_class("outpost-overview-status-button");
    button.set_size_request(44, 44);
    let popover = Popover::new();
    popover.add_css_class("outpost-status-popover");
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_has_arrow(false);
    popover.set_autohide(true);
    let surface = GtkBox::new(Orientation::Vertical, 0);
    surface.add_css_class("outpost-status-surface");
    let scroll = status_scroll(content);
    scroll.set_min_content_width(300);
    surface.append(&scroll);
    popover.set_child(Some(&surface));
    panel_control(button, popover, Rc::new(|| {}))
}

/// As high as the content, which scrolls when it is too long.
fn status_scroll(content: &impl IsA<Widget>) -> ScrolledWindow {
    ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .max_content_height(outpost_tokens::STATUS_POPUP_MAX_HEIGHT)
        .propagate_natural_height(true)
        .child(content)
        .build()
}

fn attach_status_popover(
    popover: &Popover,
    content: &impl IsA<Widget>,
    workspace: usize,
    key: &str,
) -> Rc<dyn Fn()> {
    let surface = GtkBox::new(Orientation::Vertical, 0);
    surface.add_css_class("outpost-status-surface");
    let transition = Revealer::new();
    transition.set_transition_type(RevealerTransitionType::Crossfade);
    transition.set_transition_duration(PANEL_CONTRACT.transition_ms);
    transition.set_reveal_child(false);
    transition.set_child(Some(content));
    let viewport = status_scroll(&transition);
    surface.append(&viewport);
    let refresh = resizable_surface(
        &surface,
        &viewport,
        workspace,
        key,
        true,
        (380, outpost_tokens::STATUS_POPUP_MAX_HEIGHT),
    );
    popover.set_has_arrow(false);
    popover.set_child(Some(&surface));
    popover.connect_map({
        let transition = transition.clone();
        move |_| transition.set_reveal_child(true)
    });
    popover.connect_unmap(move |_| transition.set_reveal_child(false));
    refresh
}

fn panel_control(button: Button, popover: Popover, refresh_size: Rc<dyn Fn()>) -> PanelButton {
    popover.connect_show({
        let refresh = refresh_size.clone();
        move |_| refresh()
    });
    button.add_css_class("outpost-panel-control");
    popover.set_parent(&button);
    popover.connect_map({
        let button = button.clone();
        move |_| button.add_css_class("active")
    });
    popover.connect_unmap({
        let button = button.clone();
        move |_| button.remove_css_class("active")
    });
    button.connect_clicked({
        let popover = popover.clone();
        move |_| {
            if popover.is_visible() {
                animated_popdown(&popover);
            } else {
                popover.popup();
            }
        }
    });
    PanelButton {
        button,
        popover,
        refresh_size,
    }
}

/// A panel opened with the mouse has no keyboard focus, so Escape reaches only the
/// window of the rail.
fn close_with_escape(popovers: Vec<Popover>) -> gtk::ShortcutController {
    let close = gtk::CallbackAction::new(move |_, _| {
        let Some(open) = popovers.iter().find(|popover| popover.is_visible()) else {
            return gtk::glib::Propagation::Proceed;
        };
        animated_popdown(open);
        gtk::glib::Propagation::Stop
    });
    let escape = gtk::KeyvalTrigger::new(gtk::gdk::Key::Escape, gtk::gdk::ModifierType::empty());
    let controller = gtk::ShortcutController::new();
    controller.set_scope(gtk::ShortcutScope::Global);
    controller.add_shortcut(gtk::Shortcut::new(Some(escape), Some(close)));
    controller
}

/// Keep rail panels non-modal so one rail click can crossfade to another panel.
/// Mapping a panel fades every peer out while its own deferred reveal fades in.
pub fn coordinate_panel_buttons(buttons: &[PanelButton]) {
    let popovers = buttons.iter().map(PanelButton::popover).collect::<Vec<_>>();
    if let Some(button) = buttons.first() {
        button
            .widget()
            .add_controller(close_with_escape(popovers.clone()));
    }
    for active in &popovers {
        let peers = popovers.clone();
        let active = active.clone();
        active.clone().connect_map(move |_| {
            for peer in &peers {
                if peer != &active {
                    // A delayed popdown can outlive a later reopen and close the
                    // panel on the user's first click. Peer switching must be
                    // synchronous; the newly mapped panel still fades in.
                    peer.popdown();
                }
            }
        });
    }
}

pub fn large_panel(title: &str, subtitle: &str) -> GtkBox {
    panel(title, subtitle)
}

pub fn dismiss_containing_panel(widget: &impl IsA<Widget>) {
    let Some(widget) = widget.ancestor(Popover::static_type()) else {
        return;
    };
    if let Ok(popover) = widget.downcast::<Popover>() {
        animated_popdown(&popover);
    }
}

pub fn dismiss_containing_panel_now(widget: &impl IsA<Widget>) {
    let Some(widget) = widget.ancestor(Popover::static_type()) else {
        return;
    };
    if let Ok(popover) = widget.downcast::<Popover>() {
        popover.popdown();
    }
}

fn panel(title: &str, subtitle: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 16);
    content.add_css_class("outpost-panel-content");
    content.set_size_request(0, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let heading = Label::new(Some(title));
    heading.add_css_class("outpost-panel-title");
    heading.set_halign(Align::Start);
    heading.set_hexpand(true);
    content.append(&heading);

    if !subtitle.is_empty() {
        let description = Label::new(Some(subtitle));
        description.add_css_class("outpost-panel-subtitle");
        description.set_halign(Align::Start);
        description.set_wrap(true);
        content.append(&description);
    }
    content
}

pub fn small_panel(title: &str, detail: &str) -> GtkBox {
    let content = GtkBox::new(Orientation::Vertical, 7);
    content.add_css_class("outpost-status-content");
    let header = GtkBox::new(Orientation::Vertical, 2);
    header.add_css_class("outpost-status-header");
    let heading = Label::new(Some(title));
    heading.add_css_class("outpost-status-title");
    heading.set_halign(Align::Start);
    header.append(&heading);
    if !detail.is_empty() {
        let description = Label::new(Some(detail));
        description.add_css_class("outpost-panel-subtitle");
        description.set_halign(Align::Start);
        description.set_wrap(true);
        header.append(&description);
    }
    content.append(&header);
    content
}

/// Shows a file dialog in the folder `start` and passes on the chosen file. GTK closes
/// a native dialog that nobody holds, so the future holds it until the answer comes.
pub fn choose_file(chooser: gtk::FileChooserNative, chosen: impl FnOnce(PathBuf) + 'static) {
    // Without a folder GTK opens the list of recent files, which can be empty.
    let home = gtk::gio::File::for_path(gtk::glib::home_dir());
    let _ = chooser.set_current_folder(Some(&home));
    gtk::glib::spawn_future_local(async move {
        let response = chooser.run_future().await;
        if response == gtk::ResponseType::Accept
            && let Some(path) = chooser.file().and_then(|file| file.path())
        {
            chosen(path);
        }
        chooser.destroy();
    });
}

pub fn search_field(placeholder: &str) -> SearchEntry {
    let search = SearchEntry::new();
    search.add_css_class("outpost-search");
    search.set_placeholder_text(Some(placeholder));
    search.set_hexpand(true);
    search.connect_map(|entry| {
        let entry = entry.clone();
        // An opening popover first gives the keyboard to its first control.
        gtk::glib::idle_add_local_once(move || {
            entry.grab_focus();
            entry.select_region(0, -1);
        });
    });
    // A search entry keeps Escape to itself, so the panel around it never sees the key.
    search.connect_stop_search(dismiss_containing_panel_now);
    search
}

pub fn section_title(text: &str) -> Label {
    let title = Label::new(Some(text));
    title.add_css_class("outpost-section-title");
    title.set_halign(Align::Start);
    title
}

pub fn divider() -> Separator {
    Separator::new(Orientation::Horizontal)
}

pub fn list_row(icon: &str, title: &str, detail: &str, trailing: &str) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 14);
    row.set_margin_start(12);
    row.set_margin_end(12);
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(28);
    row.append(&image);

    let labels = GtkBox::new(Orientation::Vertical, 2);
    labels.set_hexpand(true);
    let title_label = Label::new(Some(title));
    title_label.add_css_class("outpost-card-title");
    title_label.set_halign(Align::Start);
    let detail_label = Label::new(Some(detail));
    detail_label.add_css_class("outpost-card-detail");
    detail_label.set_halign(Align::Start);
    labels.append(&title_label);
    if !detail.is_empty() {
        labels.append(&detail_label);
    }
    row.append(&labels);

    if !trailing.is_empty() {
        let trailing_label = Label::new(Some(trailing));
        trailing_label.add_css_class("outpost-card-detail");
        row.append(&trailing_label);
    }

    let button = Button::new();
    button.add_css_class("outpost-list-row");
    button.set_child(Some(&row));
    button.set_hexpand(true);
    button
}

pub fn nav_row(icon: &str, title: &str) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 12);
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(18);
    let label = Label::new(Some(title));
    label.set_halign(Align::Start);
    label.set_hexpand(true);
    row.append(&image);
    row.append(&label);
    let button = Button::new();
    button.add_css_class("outpost-nav-row");
    button.set_child(Some(&row));
    button
}

pub fn place_row(icon: &str, title: &str) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 9);
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(18);
    let title = Label::new(Some(title));
    title.add_css_class("outpost-file-name");
    title.set_halign(Align::Start);
    title.set_hexpand(true);
    row.append(&image);
    row.append(&title);
    let button = Button::new();
    button.add_css_class("outpost-place-row");
    button.set_child(Some(&row));
    button
}

pub fn file_row(
    icon: &str,
    name: &str,
    kind: &str,
    size: &str,
    modified: &str,
    accessed: &str,
) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 9);
    row.set_margin_start(2);
    row.set_margin_end(2);
    let image = Image::from_icon_name(icon);
    image.set_pixel_size(18);
    row.append(&image);
    let name = Label::new(Some(name));
    name.add_css_class("outpost-file-name");
    name.set_halign(Align::Start);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_hexpand(true);
    row.append(&name);
    if !kind.is_empty() || !size.is_empty() || !modified.is_empty() || !accessed.is_empty() {
        let kind = Label::new(Some(kind));
        kind.add_css_class("outpost-file-detail");
        kind.set_width_chars(14);
        kind.set_halign(Align::Start);
        row.append(&kind);
        let size = Label::new(Some(size));
        size.add_css_class("outpost-file-detail");
        size.set_width_chars(10);
        size.set_halign(Align::End);
        row.append(&size);
        for value in [modified, accessed] {
            let label = Label::new(Some(value));
            label.add_css_class("outpost-file-detail");
            label.set_width_chars(16);
            label.set_halign(Align::Start);
            row.append(&label);
        }
    }
    let button = Button::new();
    button.add_css_class("outpost-file-row");
    button.set_child(Some(&row));
    button.set_hexpand(true);
    button
}

/// Resize the native surface itself; the compositor retains placement and input ownership.
pub fn resizable_surface(
    surface: &GtkBox,
    viewport: &impl IsA<Widget>,
    workspace: usize,
    key: &str,
    compact: bool,
    default: (i32, i32),
) -> Rc<dyn Fn()> {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    let key = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let state = Rc::new(RefCell::new(crate::panel_state::PanelState::load(
        workspace,
        &format!("size-{key}"),
    )));
    let preferred = Rc::new(Cell::new((
        if !compact && state.borrow().number("width") > 0.0 {
            state.borrow().number("width") as i32
        } else {
            default.0
        },
        if !compact && state.borrow().number("height") > 0.0 {
            state.borrow().number("height") as i32
        } else {
            default.1
        },
    )));
    let global = key == "global-settings";
    let size_for_area = move |output: (i32, i32), requested| {
        if global {
            outpost_tokens::panel_size(output, requested, compact)
        } else {
            let (edge, thickness) = crate::rail_settings::configuration(workspace);
            let area = if matches!(edge.as_str(), "top" | "bottom") {
                (output.0, output.1 - thickness)
            } else {
                (output.0 - thickness, output.1)
            };
            outpost_tokens::panel_size_in_work_area(area, requested, compact)
        }
    };
    let viewport = viewport.as_ref().clone();
    viewport.set_hexpand(true);
    viewport.set_vexpand(true);
    // Size the complete surface (including CSS chrome), before its popup maps.
    // A hard minimum on the inner viewport can exceed the compositor configure
    // by the border/padding width, causing GTK to dismiss the popup immediately.
    let initial_bounds = surface
        .display()
        .monitors()
        .item(0)
        .and_downcast::<gtk::gdk::Monitor>()
        .map(|monitor| {
            let g = monitor.geometry();
            (g.width(), g.height())
        })
        .unwrap_or((1920, 1080));
    let bounds = Rc::new(Cell::new(initial_bounds));
    let apply: Rc<dyn Fn((i32, i32))> = Rc::new({
        let target = surface.downgrade();
        let viewport = viewport.downgrade();
        let bounds = bounds.clone();
        move |requested| {
            let (w, h) = size_for_area(bounds.get(), requested);
            let Some(target) = target.upgrade() else {
                return;
            };
            if !compact {
                target.set_size_request(w, h);
                return;
            }
            // A compact panel takes the height of its content, up to this one.
            target.set_size_request(w, -1);
            if let Some(scroll) = viewport.upgrade().and_downcast::<ScrolledWindow>() {
                scroll.set_max_content_height(h);
            }
        }
    });
    // Do not overwrite a larger saved preference merely because this display is smaller.
    surface.connect_map({
        let apply = apply.clone();
        let bounds = bounds.clone();
        let preferred = preferred.clone();
        move |surface| {
            if let Some(monitor) = surface
                .native()
                .and_then(|n| n.surface())
                .and_then(|s| surface.display().monitor_at_surface(&s))
            {
                let geometry = monitor.geometry();
                bounds.set((geometry.width(), geometry.height()));
            }
            apply(preferred.get());
        }
    });
    surface.connect_realize({
        let apply = apply.clone();
        let preferred = preferred.clone();
        let bounds = bounds.clone();
        move |surface| {
            if let Some(monitor) = surface
                .native()
                .and_then(|n| n.surface())
                .and_then(|s| surface.display().monitor_at_surface(&s))
            {
                let apply = apply.clone();
                let preferred = preferred.clone();
                let bounds = bounds.clone();
                monitor.connect_geometry_notify(move |monitor| {
                    let geometry = monitor.geometry();
                    bounds.set((geometry.width(), geometry.height()));
                    apply(preferred.get());
                });
            }
        }
    });
    if key == "global-settings" {
        // The compositor configures the transparent root to the logical output.
        // Monitor geometry alone need not change with fractional desktop zoom.
        let apply = apply.clone();
        let preferred = preferred.clone();
        let bounds = bounds.clone();
        surface.connect_realize(move |surface| {
            if let Some(native) = surface.native().and_then(|native| native.surface()) {
                let bounds = bounds.clone();
                let apply = apply.clone();
                let preferred = preferred.clone();
                native.connect_layout(move |_, width, height| {
                    let size = (width, height);
                    if width > 0 && height > 0 && bounds.replace(size) != size {
                        apply(preferred.get());
                    }
                });
            }
        });
    }
    let refresh: Rc<dyn Fn()> = Rc::new({
        let apply = apply.clone();
        let preferred = preferred.clone();
        move || apply(preferred.get())
    });
    refresh();
    if compact {
        return refresh;
    }
    let motion = gtk::EventControllerMotion::new();
    motion.connect_motion({
        let surface = surface.downgrade();
        move |_, x, y| {
            if let Some(surface) = surface.upgrade() {
                let (horizontal, vertical) = resize_edges(surface.width(), surface.height(), x, y);
                surface.set_cursor_from_name(match (horizontal, vertical) {
                    (0, 0) => None,
                    (0, _) => Some("ns-resize"),
                    (_, 0) => Some("ew-resize"),
                    (a, b) if a == b => Some("nwse-resize"),
                    _ => Some("nesw-resize"),
                });
            }
        }
    });
    motion.connect_leave({
        let surface = surface.downgrade();
        move |_| {
            if let Some(surface) = surface.upgrade() {
                surface.set_cursor_from_name(None);
            }
        }
    });
    surface.add_controller(motion);
    let drag = gtk::GestureDrag::new();
    drag.set_button(1);
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let start = Rc::new(Cell::new((0, 0, 0, 0)));
    drag.connect_drag_begin({
        let surface = surface.downgrade();
        let start = start.clone();
        move |gesture, x, y| {
            if let Some(surface) = surface.upgrade() {
                let (dx, dy) = resize_edges(surface.width(), surface.height(), x, y);
                start.set((surface.width(), surface.height(), dx, dy));
                gesture.set_state(if dx == 0 && dy == 0 {
                    gtk::EventSequenceState::Denied
                } else {
                    gtk::EventSequenceState::Claimed
                });
            }
        }
    });
    drag.connect_drag_update({
        let start = start.clone();
        let apply = apply.clone();
        let preferred = preferred.clone();
        let bounds = bounds.clone();
        move |_, x, y| {
            let (w, h, dx, dy) = start.get();
            if dx != 0 || dy != 0 {
                let size = size_for_area(
                    bounds.get(),
                    (
                        w + (x * f64::from(dx)) as i32,
                        h + (y * f64::from(dy)) as i32,
                    ),
                );
                preferred.set(size);
                apply(size);
            }
        }
    });
    drag.connect_drag_end(move |_, _, _| {
        let (_, _, dx, dy) = start.get();
        if dx != 0 || dy != 0 {
            let mut state = state.borrow_mut();
            let (w, h) = preferred.get();
            state.set("width", w);
            state.set("height", h);
            state.save();
        }
    });
    surface.add_controller(drag);
    refresh
}

fn resize_edges(width: i32, height: i32, x: f64, y: f64) -> (i32, i32) {
    (
        if x < 7.0 {
            -1
        } else if x >= f64::from(width - 7) {
            1
        } else {
            0
        },
        if y < 7.0 {
            -1
        } else if y >= f64::from(height - 7) {
            1
        } else {
            0
        },
    )
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    #[test]
    fn resize_hits_only_edges_and_corners() {
        assert_eq!(resize_edges(1000, 700, 400.0, 300.0), (0, 0));
        assert_eq!(resize_edges(1000, 700, 999.0, 699.0), (1, 1));
        assert_eq!(resize_edges(1000, 700, 2.0, 300.0), (-1, 0));
    }
}
