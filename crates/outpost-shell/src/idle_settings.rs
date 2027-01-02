use super::*;
use outpost_platform::idle::{CORNERS, CornerAction, Settings, SleepMode};
fn saved() -> Settings {
    Settings::parse(&read_preferences().unwrap_or_default())
}
pub fn timeout_row(title: &str, detail: &str, key: &str, current: Option<u32>) -> GtkBox {
    let mut choices = vec![
        ("Never", None),
        ("1 minute", Some(60)),
        ("2 minutes", Some(120)),
        ("5 minutes", Some(300)),
        ("10 minutes", Some(600)),
        ("15 minutes", Some(900)),
        ("30 minutes", Some(1800)),
        ("1 hour", Some(3600)),
    ];
    let custom = current.map(|seconds| format!("{seconds} seconds"));
    if !choices.iter().any(|(_, value)| *value == current)
        && let Some(label) = custom.as_deref()
    {
        choices.push((label, current));
    }
    setting_dropdown_row_vec(
        title,
        detail,
        choices
            .into_iter()
            .map(|(label, value)| {
                (
                    label,
                    format!(
                        "v1 idle-setting {key} {}\n",
                        outpost_platform::idle::timeout_label(value)
                    ),
                    current == value,
                )
            })
            .collect(),
    )
}
pub fn display_sleep() -> GtkBox {
    timeout_row(
        "Put display to sleep",
        "Turn off the display after inactivity. Input wakes it; this does not unlock your session.",
        "display-sleep-seconds",
        saved().display_sleep_seconds,
    )
}
/// Why Suspend would fail now. The kernel lists its sleep modes, or nothing when
/// it cannot sleep. A mode that is missing in the list falls back to the default.
pub fn suspend_problem() -> Option<&'static str> {
    sleep_problem(&fs::read_to_string("/sys/power/mem_sleep").unwrap_or_default())
}
fn sleep_problem(available: &str) -> Option<&'static str> {
    available
        .trim()
        .is_empty()
        .then_some("This computer cannot sleep")
}
pub fn power_settings() -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 14);
    let settings = saved();
    let available = fs::read_to_string("/sys/power/mem_sleep").unwrap_or_default();
    let choices = SleepMode::ALL
        .into_iter()
        .filter(|mode| mode.supported(&available) || *mode == settings.sleep_mode)
        .map(|mode| {
            (
                mode.label(),
                if mode.supported(&available) {
                    format!("v1 idle-setting sleep-mode {}\n", mode.id())
                } else {
                    String::new()
                },
                mode == settings.sleep_mode,
            )
        })
        .collect();
    page.append(&setting_dropdown_row_vec(
        "Sleep mode",
        "Applied before every sleep, including lid closure. Deep sleep is the default.",
        choices,
    ));
    if !settings.sleep_mode.supported(&available) {
        page.append(&information_row(
            &format!("{} unavailable", settings.sleep_mode.label()),
            "This computer does not support it and sleeps in its default mode.",
        ));
    }
    page.append(&ui::section_title("Automatic Sleep"));
    page.append(&timeout_row(
        "Plugged in / no battery",
        "Suspend after complete inactivity. Your session locks before sleep.",
        "sleep-ac-seconds",
        settings.sleep_ac_seconds,
    ));
    page.append(&timeout_row(
        "On battery",
        "Keyboard, pointer and touch activity restart the timer.",
        "sleep-battery-seconds",
        settings.sleep_battery_seconds,
    ));
    page.append(&information_row("Power support", "Sleep uses the operating system's power service. Unsupported or denied actions are reported without retrying until you use the system again."));
    page
}
pub fn hot_corners() -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 14);
    let settings = saved();
    page.append(&ui::section_title("Hot Corners"));
    page.append(&information_row("Corner actions", "Leave the pointer in a corner for the dwell time. Disable actions last only while it stays there. Lock and screen saver activate once per visit; moving away never unlocks the screen."));
    page.append(&setting_dropdown_row(
        "Dwell time",
        "How long to wait before activating a corner.",
        [
            ("Immediately (0 seconds)", 0),
            ("1 second", 1),
            ("2 seconds", 2),
            ("3 seconds", 3),
            ("5 seconds", 5),
            ("10 seconds", 10),
            ("30 seconds", 30),
        ]
        .map(|(label, seconds)| {
            (
                label,
                format!("v1 idle-setting hot-corner-dwell-seconds {seconds}\n"),
                settings.dwell_seconds == seconds,
            )
        }),
    ));
    let layout = gtk::Grid::new();
    layout.set_column_homogeneous(true);
    layout.set_column_spacing(12);
    layout.set_row_spacing(12);
    layout.set_hexpand(true);
    for (index, (id, label)) in CORNERS.into_iter().enumerate() {
        let row = setting_dropdown_row(
            label,
            "",
            CornerAction::ALL.map(|action| {
                let title = match action {
                    CornerAction::InhibitSaver => "Disable saver & lock",
                    CornerAction::InhibitAll => "Disable all idle actions",
                    CornerAction::Settings => "Global Settings",
                    _ => action.label(),
                };
                (
                    title,
                    format!("v1 idle-setting hot-corner.{id} {}\n", action.id()),
                    settings.corners[index] == action,
                )
            }),
        );
        // Reuse the acknowledged dropdown controls, stacked to fit compact pages.
        let heading = row.first_child().unwrap().downcast::<GtkBox>().unwrap();
        heading.set_orientation(Orientation::Vertical);
        heading.set_spacing(6);
        if let Some(detail) = heading.first_child().and_then(|labels| labels.last_child()) {
            detail.set_visible(false);
        }
        let dropdown = heading
            .last_child()
            .unwrap()
            .downcast::<gtk::MenuButton>()
            .unwrap();
        dropdown.set_size_request(0, -1);
        dropdown.set_hexpand(true);
        let selected = dropdown
            .child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<Label>()
            .unwrap();
        selected.set_ellipsize(gtk::pango::EllipsizeMode::End);
        selected.set_max_width_chars(18);
        layout.attach(
            &row,
            (index % 2) as i32,
            if index < 2 { 0 } else { 2 },
            1,
            1,
        );
    }
    let display = GtkBox::new(Orientation::Vertical, 6);
    display.add_css_class("outpost-corner-display");
    display.set_halign(Align::Center);
    display.set_size_request(160, 80);
    let icon = Image::from_icon_name("video-display-symbolic");
    icon.set_pixel_size(36);
    display.append(&icon);
    display.append(&Label::new(Some("Your display")));
    layout.attach(&display, 0, 1, 2, 1);
    page.append(&layout);
    page.append(&information_row("Disable sleep", "Prevents both display sleep and automatic system sleep. Administrator-required locking always remains active."));
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_needs_a_computer_that_can_sleep() {
        assert_eq!(sleep_problem("[s2idle]\n"), None);
        assert_eq!(sleep_problem("s2idle [deep]\n"), None);
        assert_eq!(sleep_problem("\n"), Some("This computer cannot sleep"));
    }
}
