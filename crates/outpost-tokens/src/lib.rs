//! Shared semantic design tokens for every production Outpost surface.

#![forbid(unsafe_code)]

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Destinations owned by session-wide Settings, shared by navigation and routing.
pub const GLOBAL_SETTINGS_PAGES: &[&str] = &[
    "about",
    "overview-background",
    "display",
    "audio",
    "network",
    "printers",
    "date-time",
    "input",
    "power",
    "notifications",
    "accessibility",
    "screen-lock",
    "applications",
];
pub const WORKSPACE_SETTINGS_PAGES: &[&str] = &["appearance", "workspace", "privacy"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Appearance {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Theme {
    #[default]
    Horizon,
    Aurora,
    Ember,
    Moonstone,
    Graphite,
}

impl Theme {
    pub const ALL: [Self; 5] = [
        Self::Horizon,
        Self::Aurora,
        Self::Ember,
        Self::Moonstone,
        Self::Graphite,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Horizon => "horizon",
            Self::Aurora => "aurora",
            Self::Ember => "ember",
            Self::Moonstone => "moonstone",
            Self::Graphite => "graphite",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Horizon => "Horizon",
            Self::Aurora => "Aurora",
            Self::Ember => "Ember",
            Self::Moonstone => "Moonstone",
            Self::Graphite => "Graphite",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.id() == value)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Accent {
    #[default]
    Amber,
    Teal,
    Sky,
    Violet,
    Rose,
    Lime,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Background {
    pub id: &'static str,
    pub name: &'static str,
    pub tint: WorkspaceTint,
    pub default_eligible: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkspaceTint(pub u8, pub u8, pub u8);

impl WorkspaceTint {
    pub fn parse(value: &str) -> Option<Self> {
        let mut channels = value.split(',').map(str::parse::<u8>);
        let tint = Self(
            channels.next()?.ok()?,
            channels.next()?.ok()?,
            channels.next()?.ok()?,
        );
        channels.next().is_none().then_some(tint)
    }

    pub fn label(self) -> String {
        format!("{},{},{}", self.0, self.1, self.2)
    }
}

pub const BACKGROUNDS: [Background; 25] = [
    Background {
        id: "aurora-fold",
        name: "Aurora Fold",
        tint: WorkspaceTint(20, 176, 160),
        default_eligible: false,
    },
    Background {
        id: "summary-wallpaper",
        name: "Outpost Horizon",
        tint: WorkspaceTint(203, 83, 24),
        default_eligible: false,
    },
    Background {
        id: "ember-reach",
        name: "Ember Reach",
        tint: WorkspaceTint(203, 83, 24),
        default_eligible: false,
    },
    Background {
        id: "moonstone-drift",
        name: "Moonstone Drift",
        tint: WorkspaceTint(92, 105, 170),
        default_eligible: false,
    },
    Background {
        id: "graphite-current",
        name: "Graphite Current",
        tint: WorkspaceTint(90, 94, 100),
        default_eligible: false,
    },
    Background {
        id: "solar-veil",
        name: "Solar Veil",
        tint: WorkspaceTint(224, 165, 52),
        default_eligible: false,
    },
    Background {
        id: "violet-strata",
        name: "Violet Strata",
        tint: WorkspaceTint(144, 85, 190),
        default_eligible: false,
    },
    Background {
        id: "tidal-glass",
        name: "Tidal Glass",
        tint: WorkspaceTint(26, 135, 167),
        default_eligible: false,
    },
    Background {
        id: "moss-circuit",
        name: "Moss Circuit",
        tint: WorkspaceTint(90, 145, 82),
        default_eligible: false,
    },
    Background {
        id: "frontier-signal",
        name: "Frontier Signal",
        tint: WorkspaceTint(176, 104, 52),
        default_eligible: true,
    },
    Background {
        id: "canyon-relay",
        name: "Canyon Relay",
        tint: WorkspaceTint(80, 101, 130),
        default_eligible: true,
    },
    Background {
        id: "moonlit-homestead",
        name: "Moonlit Homestead",
        tint: WorkspaceTint(103, 91, 83),
        default_eligible: true,
    },
    Background {
        id: "dustline-depot",
        name: "Dustline Depot",
        tint: WorkspaceTint(151, 92, 60),
        default_eligible: true,
    },
    Background {
        id: "stormwatch-mesa",
        name: "Stormwatch Mesa",
        tint: WorkspaceTint(105, 79, 103),
        default_eligible: true,
    },
    Background {
        id: "frostline-station",
        name: "Frostline Station",
        tint: WorkspaceTint(73, 102, 125),
        default_eligible: true,
    },
    Background {
        id: "icebound-beacon",
        name: "Icebound Beacon",
        tint: WorkspaceTint(62, 98, 127),
        default_eligible: true,
    },
    Background {
        id: "orbital-frontier",
        name: "Orbital Frontier",
        tint: WorkspaceTint(111, 89, 116),
        default_eligible: true,
    },
    Background {
        id: "red-planet-relay",
        name: "Red Planet Relay",
        tint: WorkspaceTint(151, 75, 52),
        default_eligible: true,
    },
    Background {
        id: "storm-coast-array",
        name: "Storm Coast Array",
        tint: WorkspaceTint(55, 100, 104),
        default_eligible: true,
    },
    Background {
        id: "violet-solar-ranch",
        name: "Violet Solar Ranch",
        tint: WorkspaceTint(112, 75, 119),
        default_eligible: true,
    },
    Background {
        id: "copperline-convoy",
        name: "Copperline Convoy",
        tint: WorkspaceTint(166, 101, 52),
        default_eligible: true,
    },
    Background {
        id: "horizon-beacon",
        name: "Horizon Beacon",
        tint: WorkspaceTint(74, 101, 126),
        default_eligible: true,
    },
    Background {
        id: "last-light-porch",
        name: "Last Light Porch",
        tint: WorkspaceTint(106, 80, 116),
        default_eligible: true,
    },
    Background {
        id: "skybridge-crossing",
        name: "Skybridge Crossing",
        tint: WorkspaceTint(120, 91, 68),
        default_eligible: true,
    },
    Background {
        id: "nomad-trail",
        name: "Nomad Trail",
        tint: WorkspaceTint(67, 104, 126),
        default_eligible: true,
    },
];

/// Machine first-boot artwork, retained independently of later login choices.
pub const INITIAL_BACKGROUND_PATH: &str = "/var/lib/outpost/initial-background";
pub const INITIAL_BACKGROUNDS: [&str; 8] = [
    "aurora-fold",
    "ember-reach",
    "moonstone-drift",
    "graphite-current",
    "solar-veil",
    "violet-strata",
    "tidal-glass",
    "moss-circuit",
];

pub fn initial_background() -> Option<String> {
    let id = std::fs::read_to_string(INITIAL_BACKGROUND_PATH).ok()?;
    INITIAL_BACKGROUNDS
        .contains(&id.trim())
        .then(|| id.trim().to_owned())
}

pub fn background(id: &str) -> Option<Background> {
    BACKGROUNDS
        .iter()
        .copied()
        .find(|background| background.id == id)
}

pub fn valid_imported_background_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name.ends_with(".png")
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
        })
}

pub fn background_library_dir() -> PathBuf {
    data_home().join("outpost/backgrounds")
}

pub fn background_cache_dir() -> PathBuf {
    cache_home().join("outpost/backgrounds")
}

fn data_home() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
}

fn cache_home() -> PathBuf {
    env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".cache"))
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/outpost"))
}

impl Accent {
    pub const ALL: [Self; 6] = [
        Self::Amber,
        Self::Teal,
        Self::Sky,
        Self::Violet,
        Self::Rose,
        Self::Lime,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Amber => "amber",
            Self::Teal => "teal",
            Self::Sky => "sky",
            Self::Violet => "violet",
            Self::Rose => "rose",
            Self::Lime => "lime",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Amber => "Amber",
            Self::Teal => "Teal",
            Self::Sky => "Sky",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Lime => "Lime",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.id() == value)
    }

    pub const fn color(self) -> Color {
        match self {
            Self::Amber => ACCENT,
            Self::Teal => Color(53, 196, 181, 255),
            Self::Sky => Color(90, 169, 255, 255),
            Self::Violet => Color(169, 140, 255, 255),
            Self::Rose => Color(244, 119, 155, 255),
            Self::Lime => Color(159, 202, 82, 255),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette {
    pub canvas: Color,
    pub rail: Color,
    pub surface: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub focus: Color,
}

pub const fn palette(theme: Theme, accent: Accent, appearance: Appearance) -> Palette {
    let (canvas, rail, surface, text, text_muted) = match (theme, appearance) {
        (Theme::Horizon, Appearance::Dark) => (CANVAS, RAIL, SURFACE, TEXT, TEXT_MUTED),
        (Theme::Aurora, Appearance::Dark) => (
            Color(6, 17, 20, 255),
            Color(12, 29, 31, 246),
            Color(15, 34, 36, 255),
            Color(222, 233, 228, 255),
            Color(163, 180, 173, 255),
        ),
        (Theme::Ember, Appearance::Dark) => (
            Color(20, 14, 13, 255),
            Color(31, 22, 20, 246),
            Color(35, 25, 22, 255),
            Color(235, 222, 212, 255),
            Color(184, 163, 151, 255),
        ),
        (Theme::Moonstone, Appearance::Dark) => (
            Color(12, 15, 24, 255),
            Color(20, 23, 35, 246),
            Color(24, 28, 42, 255),
            Color(226, 225, 238, 255),
            Color(169, 168, 187, 255),
        ),
        (Theme::Graphite, Appearance::Dark) => (
            Color(14, 15, 16, 255),
            Color(24, 25, 27, 246),
            Color(28, 29, 31, 255),
            Color(229, 227, 224, 255),
            Color(174, 171, 168, 255),
        ),
        (Theme::Horizon, Appearance::Light) => (
            Color(238, 240, 235, 255),
            Color(232, 235, 229, 247),
            Color(248, 248, 244, 255),
            Color(29, 41, 41, 255),
            Color(95, 105, 103, 255),
        ),
        (Theme::Aurora, Appearance::Light) => (
            Color(237, 243, 240, 255),
            Color(226, 237, 233, 247),
            Color(247, 250, 248, 255),
            Color(27, 43, 41, 255),
            Color(82, 105, 100, 255),
        ),
        (Theme::Ember, Appearance::Light) => (
            Color(245, 239, 235, 255),
            Color(238, 229, 223, 247),
            Color(251, 247, 244, 255),
            Color(49, 35, 31, 255),
            Color(112, 88, 77, 255),
        ),
        (Theme::Moonstone, Appearance::Light) => (
            Color(240, 241, 247, 255),
            Color(230, 232, 242, 247),
            Color(249, 249, 252, 255),
            Color(34, 37, 54, 255),
            Color(92, 94, 120, 255),
        ),
        (Theme::Graphite, Appearance::Light) => (
            Color(242, 242, 242, 255),
            Color(233, 233, 233, 247),
            Color(250, 250, 250, 255),
            Color(35, 36, 38, 255),
            Color(96, 97, 101, 255),
        ),
    };
    let accent_choice = accent;
    let accent = if matches!(
        (accent_choice, appearance),
        (Accent::Amber, Appearance::Light)
    ) {
        Color(199, 124, 30, 255)
    } else {
        accent_choice.color()
    };
    Palette {
        canvas,
        rail,
        surface,
        text,
        text_muted,
        accent,
        accent_soft: if matches!(
            (accent_choice, appearance),
            (Accent::Amber, Appearance::Dark)
        ) {
            ACCENT_SOFT
        } else if matches!(
            (accent_choice, appearance),
            (Accent::Amber, Appearance::Light)
        ) {
            Color(239, 214, 174, 255)
        } else {
            Color(accent.0, accent.1, accent.2, 58)
        },
        focus: if matches!(
            (accent_choice, appearance),
            (Accent::Amber, Appearance::Dark)
        ) {
            FOCUS
        } else {
            Color(accent.0, accent.1, accent.2, 255)
        },
    }
}

/// Shared bounded pixel sampler for desktop and login background palettes.
/// Pixels are straight or premultiplied RGBA; translucent pixels are excluded.
pub fn sample_background_tint(
    width: usize,
    height: usize,
    mut pixel: impl FnMut(usize, usize) -> Option<[u8; 4]>,
    fallback: WorkspaceTint,
) -> WorkspaceTint {
    let mut step = 1;
    while width.div_ceil(step).saturating_mul(height.div_ceil(step)) > 4096 {
        step += 1;
    }
    let (mut red, mut green, mut blue, mut count) = (0_u64, 0_u64, 0_u64, 0_u64);
    let (mut neutral, mut neutral_count) = (0_u64, 0_u64);
    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let Some([r, g, b, alpha]) = pixel(x, y) else {
                continue;
            };
            if alpha < 224 {
                continue;
            }
            let luminance = (u16::from(r) * 3 + u16::from(g) * 6 + u16::from(b)) / 10;
            if r.max(g).max(b) - r.min(g).min(b) < 12 {
                neutral += u64::from(luminance);
                neutral_count += 1;
            } else if (18..=238).contains(&luminance) {
                red += u64::from(r);
                green += u64::from(g);
                blue += u64::from(b);
                count += 1;
            }
        }
    }
    if count > 0 {
        WorkspaceTint(
            (red / count) as u8,
            (green / count) as u8,
            (blue / count) as u8,
        )
    } else if neutral_count > 0 {
        let gray = (neutral / neutral_count) as u8;
        WorkspaceTint(gray, gray, gray)
    } else {
        fallback
    }
}

fn tinted_neutral(tint: WorkspaceTint, base: u8, chroma: u8, alpha: u8) -> Color {
    let minimum = tint.0.min(tint.1).min(tint.2);
    let maximum = tint.0.max(tint.1).max(tint.2);
    let span = maximum.saturating_sub(minimum);
    if span < 8 {
        return Color(base, base, base, alpha);
    }
    let channel = |value: u8| {
        base.saturating_add(
            ((u16::from(value.saturating_sub(minimum)) * u16::from(chroma)) / u16::from(span))
                as u8,
        )
    };
    Color(channel(tint.0), channel(tint.1), channel(tint.2), alpha)
}

pub fn workspace_palette(
    theme: Theme,
    accent: Accent,
    appearance: Appearance,
    tint: Option<WorkspaceTint>,
) -> Palette {
    // Background-derived colors must never inherit a manual theme or accent.
    let mut selected = if tint.is_some() {
        palette(Theme::default(), Accent::default(), appearance)
    } else {
        palette(theme, accent, appearance)
    };
    if let Some(tint) = tint {
        if appearance == Appearance::Dark {
            selected.canvas = tinted_neutral(tint, 7, 7, 255);
            selected.rail = tinted_neutral(tint, 13, 11, 246);
            selected.surface = tinted_neutral(tint, 18, 14, 255);
            selected.accent = tinted_neutral(tint, 150, 98, 255);
        } else {
            selected.canvas = tinted_neutral(tint, 233, 12, 255);
            selected.rail = tinted_neutral(tint, 226, 12, 246);
            selected.surface = tinted_neutral(tint, 243, 10, 255);
            selected.accent = tinted_neutral(tint, 28, 112, 255);
        }
        selected.focus = selected.accent;
        selected.accent_soft = Color(selected.accent.0, selected.accent.1, selected.accent.2, 58);
    }
    selected
}

impl Color {
    pub fn css(self) -> String {
        if self.3 == 255 {
            format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
        } else {
            format!(
                "rgba({}, {}, {}, {:.3})",
                self.0,
                self.1,
                self.2,
                f64::from(self.3) / 255.0
            )
        }
    }

    pub const fn as_srgba_f32(self) -> [f32; 4] {
        [
            self.0 as f32 / 255.0,
            self.1 as f32 / 255.0,
            self.2 as f32 / 255.0,
            self.3 as f32 / 255.0,
        ]
    }

    pub fn rgb_css(self) -> String {
        format!("{}, {}, {}", self.0, self.1, self.2)
    }
}

pub const CANVAS: Color = Color(10, 15, 17, 255);
pub const RAIL: Color = Color(22, 27, 31, 246);
pub const RAIL_EDGE: Color = Color(5, 7, 8, 235);
pub const SURFACE: Color = Color(24, 31, 33, 255);
pub const SURFACE_RAISED: Color = Color(255, 255, 255, 12);
pub const TEXT: Color = Color(225, 216, 206, 255);
pub const TEXT_MUTED: Color = Color(174, 168, 161, 255);
pub const BORDER: Color = Color(255, 255, 255, 44);
pub const BORDER_STRONG: Color = Color(151, 163, 158, 196);
pub const ACCENT: Color = Color(247, 175, 71, 255);
pub const ACCENT_SUBTLE: Color = Color(247, 175, 71, 150);
pub const ACCENT_SOFT: Color = Color(81, 55, 28, 230);
pub const FOCUS: Color = Color(255, 198, 107, 255);
pub const FOCUS_BORDER: Color = Color(191, 133, 48, 255);

pub const GTK_THEME_NAME: &str = "Outpost";
pub const GTK_THEME_LIGHT_NAME: &str = "Outpost-Light";
pub fn runtime_dir() -> PathBuf {
    runtime_dir_from(env::var_os("XDG_RUNTIME_DIR"))
}

pub fn runtime_dir_from(value: Option<OsString>) -> PathBuf {
    value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        // Compatibility for host-only tests and the temporary direct-session
        // unit. OLM always supplies the authenticated account's runtime dir.
        .unwrap_or_else(|| PathBuf::from("/run/user/1000"))
}

pub fn runtime_path(name: &str) -> PathBuf {
    runtime_dir().join(name)
}

// Standard prefix/share layout also supports GTK_DATA_PREFIX inside Flatpak.
pub fn gtk_theme_data_dir() -> PathBuf {
    runtime_path("outpost-theme").join("share")
}

pub const fn gtk_theme_name(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => GTK_THEME_NAME,
        Appearance::Light => GTK_THEME_LIGHT_NAME,
    }
}

pub fn gtk_theme_name_for(appearance: Appearance, theme: Theme, accent: Accent) -> String {
    if theme == Theme::Horizon && accent == Accent::Amber {
        return gtk_theme_name(appearance).to_owned();
    }
    let prefix = match appearance {
        Appearance::Dark => GTK_THEME_NAME,
        Appearance::Light => GTK_THEME_LIGHT_NAME,
    };
    format!("{prefix}-{}-{}", theme.name(), accent.name())
}

pub fn parse_gtk_theme_name(value: &str) -> Option<(Appearance, Theme, Accent)> {
    if value == GTK_THEME_NAME {
        return Some((Appearance::Dark, Theme::Horizon, Accent::Amber));
    }
    if value == GTK_THEME_LIGHT_NAME {
        return Some((Appearance::Light, Theme::Horizon, Accent::Amber));
    }
    let (appearance, suffix) = value
        .strip_prefix("Outpost-Light-")
        .map(|suffix| (Appearance::Light, suffix))
        .or_else(|| {
            value
                .strip_prefix("Outpost-")
                .map(|suffix| (Appearance::Dark, suffix))
        })?;
    let (theme, accent) = suffix.split_once('-')?;
    Some((
        appearance,
        Theme::ALL
            .into_iter()
            .find(|candidate| candidate.name() == theme)?,
        Accent::ALL
            .into_iter()
            .find(|candidate| candidate.name() == accent)?,
    ))
}

pub const RADIUS_SMALL: i32 = 8;
pub const RADIUS_PANEL: i32 = 15;
pub const SPACE_2: i32 = 8;
pub const SPACE_3: i32 = 12;
pub const SPACE_4: i32 = 16;
pub const SPACE_6: i32 = 24;
// Shared greeter/manager budget: cover fade, complete logo cycle, final-frame hold.
pub const LOGIN_HANDOFF_ANIMATION_MS: u64 = 3200;
pub const LOGIN_HANDOFF_GRACE_MS: u64 = 200;

pub const RAIL_MIN_WIDTH: i32 = 44;
pub const RAIL_WIDTH: i32 = 56;
pub const RAIL_MAX_WIDTH: i32 = 68;

pub const RAIL_SIZES: [i32; 3] = [RAIL_MIN_WIDTH, RAIL_WIDTH, RAIL_MAX_WIDTH];

/// Migrate former slider values to the nearest supported preset.
pub fn saved_rail_width(size: i32) -> Option<i32> {
    (RAIL_MIN_WIDTH..=96).contains(&size).then(|| {
        RAIL_SIZES
            .into_iter()
            .min_by_key(|width| (width - size).abs())
            .unwrap()
    })
}
pub const CONTROL_TARGET: i32 = 44;
pub const STATUS_CONTROL_TARGET: i32 = 28;
pub const STATUS_ICON_SIZE: i32 = 20;
pub const STATUS_CLUSTER_SPACING: i32 = 2;
pub const STATUS_POPUP_MIN_WIDTH: i32 = 264;
pub const STATUS_POPUP_MAX_HEIGHT: i32 = 360;
pub const PANEL_WIDTH: i32 = 1120;
pub const PANEL_HEIGHT: i32 = 780;
pub const PANEL_OUTPUT_PERCENT: i32 = 90;
pub const PANEL_MAX_WIDTH: i32 = 1440;
pub const PANEL_MAX_HEIGHT: i32 = 1000;
pub const PANEL_MIN_WIDTH: i32 = 600;
pub const PANEL_MIN_HEIGHT: i32 = 380;

/// Logical dimensions: keep margins at every scale and bound large displays.
pub fn panel_size(output: (i32, i32), requested: (i32, i32), compact: bool) -> (i32, i32) {
    panel_size_in_work_area((output.0 - RAIL_WIDTH, output.1), requested, compact)
}

/// Size against the actual work area, after reserving the configured rail edge.
pub fn panel_size_in_work_area(
    area: (i32, i32),
    requested: (i32, i32),
    compact: bool,
) -> (i32, i32) {
    let max_w = (area.0 - 48)
        .max(1)
        .min(if compact { 560 } else { PANEL_MAX_WIDTH });
    let max_h = workflow_panel_height(area.1).min((area.1 - 48).max(1));
    (
        requested.0.clamp(
            if compact { 320 } else { PANEL_MIN_WIDTH }.min(max_w),
            max_w,
        ),
        requested.1.clamp(
            if compact { 180 } else { PANEL_MIN_HEIGHT }.min(max_h),
            max_h,
        ),
    )
}
pub const PANEL_RAIL_GAP: i32 = 8;
pub const PANEL_PADDING: i32 = 36;
pub const STROKE_SELECTION: i32 = 2;
pub const APPLICATION_HEADER_HEIGHT: i32 = 36;
pub const APPLICATION_HEADER_CONTROL: i32 = 26;

/// Shared styling for destructive confirmation and unsaved-work alerts.
pub fn alert_stylesheet() -> String {
    format!(
        ".outpost-alert-window {{ background: transparent; }}\n\
         .outpost-alert-surface {{ min-width: 420px; padding: 24px; border: 1px solid {}; border-radius: 12px; background: {}; box-shadow: 0 16px 42px rgba(0, 0, 0, 0.42); }}\n\
         .outpost-alert-kicker {{ color: {}; font-size: 10px; font-weight: 700; letter-spacing: 1.5px; }}\n\
         .outpost-alert-title {{ color: {}; font-size: 18px; font-weight: 700; }}\n\
         .outpost-alert-detail {{ color: {}; font-size: 13px; }}\n\
         .outpost-alert-documents {{ margin-top: 2px; padding: 10px 12px; color: {}; font-size: 12px; background: rgba(255, 255, 255, 0.035); border-radius: 7px; }}\n\
         .outpost-alert-actions {{ margin-top: 8px; }}\n\
         button.outpost-alert-action {{ min-height: 34px; padding: 0 14px; border: 1px solid {}; border-radius: 8px; background: rgba(255, 255, 255, 0.045); color: {}; box-shadow: none; }}\n\
         button.outpost-alert-action:hover {{ background: rgba(255, 255, 255, 0.085); border-color: {}; }}\n\
         button.outpost-alert-action.destructive-action {{ color: #ffb4ab; }}\n\
         button.outpost-alert-action.suggested-action {{ background: {}; border-color: {}; color: #17130e; font-weight: 700; }}\n\
         button.outpost-alert-action.suggested-action:hover {{ background: {}; }}",
        BORDER.css(),
        SURFACE.css(),
        TEXT_MUTED.css(),
        TEXT.css(),
        TEXT_MUTED.css(),
        TEXT.css(),
        BORDER.css(),
        TEXT.css(),
        ACCENT_SUBTLE.css(),
        ACCENT.css(),
        ACCENT.css(),
        FOCUS.css(),
    )
}

pub const fn workflow_panel_height(output_height: i32) -> i32 {
    let output_limit = output_height.saturating_mul(PANEL_OUTPUT_PERCENT) / 100;
    let pixel_limit = PANEL_MAX_HEIGHT;
    if output_limit < pixel_limit {
        if output_limit < 1 { 1 } else { output_limit }
    } else {
        pixel_limit
    }
}

pub fn shell_stylesheet() -> String {
    format!(
        "@define-color outpost_panel_surface #181f21;\n\
         @define-color outpost_panel_border rgba(255, 255, 255, 0.17);\n\
         window, window.background, window.popup, popover, popover.background {{ background: transparent; color: {}; font-family: Inter, Cantarell, sans-serif; }}\n\
         window.outpost-confirmation {{ background: @theme_bg_color; color: @theme_fg_color; }}\n\
         window.outpost-confirmation button {{ padding: 6px 16px; }}\n\
         .outpost-rail {{ background: {}; padding: 14px 6px 8px 6px; }}\n\
         button, checkbutton {{ min-width: {}px; min-height: {}px; padding: 0; border-radius: {}px; }}\n\
         .outpost-rail button, .outpost-rail button:hover, .outpost-rail button:focus, .outpost-rail button:focus-visible, .outpost-rail button:active, .outpost-rail button:checked {{ border: none; outline: none; box-shadow: none; }}\n\
         .outpost-rail button {{ background: transparent; color: {}; }}\n\
         .outpost-rail image {{ -gtk-icon-size: 24px; }}\n\
         .outpost-status-cluster {{ margin-top: 0; margin-bottom: 0; }}\n\
         .outpost-status-tray {{ min-width: 32px; padding: 2px 0; border: none; border-radius: 0; background: transparent; box-shadow: none; }}\n\
         .outpost-rail button.outpost-status-button {{ min-width: {}px; min-height: {}px; padding: 0; margin: 0; color: {}; }}\n\
         .outpost-rail button.outpost-status-button image {{ -gtk-icon-size: {}px; }}\n\
         .outpost-rail button.outpost-power-button {{ min-width: 40px; min-height: 40px; margin-top: 6px; margin-left: 0; margin-right: 0; padding: 0; border: 1px solid rgba(255, 255, 255, 0.08); border-radius: 20px; background: rgba(255, 255, 255, 0.075); box-shadow: inset 0 1px rgba(255, 255, 255, 0.035); }}\n\
         .outpost-rail button.outpost-power-button:hover {{ background: rgba(247, 175, 71, 0.16); border-color: rgba(247, 175, 71, 0.25); box-shadow: 0 0 10px rgba(247, 175, 71, 0.20); }}\n\
         .outpost-rail button.outpost-power-button image {{ -gtk-icon-size: 21px; }}\n\
         .outpost-rail button.outpost-date-button, .outpost-rail button.outpost-date-button:focus, .outpost-rail button.outpost-date-button:focus-visible, .outpost-rail button.outpost-date-button:active {{ background: transparent; border: none; border-radius: 8px; padding: 4px 2px; }}\n\
         .outpost-rail button.outpost-date-button:hover {{ background: rgba(255, 255, 255, 0.055); }}\n\
         .outpost-date-day {{ color: {}; font-size: 11px; font-weight: 650; }}\n\
         .outpost-date-time {{ color: {}; font-size: 14px; font-weight: 650; font-feature-settings: 'tnum'; }}\n\
         .outpost-clock-format-row {{ margin: 1px 0 4px 0; }}\n\
         .outpost-clock-format-row .outpost-segmented button {{ min-width: 62px; min-height: 26px; font-size: 11px; }}\n\
         .outpost-rail button:hover {{ background: rgba(255, 255, 255, 0.055); }}\n\
         .outpost-rail button.outpost-labeled-window {{ padding: 0 8px; border: 1px solid rgba(255,255,255,0.10); background: rgba(255,255,255,0.04); }}\n\
         .outpost-rail button.outpost-running-window.minimized {{ opacity: 0.46; }}\n\
         .outpost-rail button.outpost-running-window.minimized:hover {{ opacity: 0.72; }}\n\
         .outpost-rail button:checked {{ background: {}; color: {}; }}\n\
         button.active, checkbutton:checked {{ background: {}; color: {}; }}\n\
         checkbutton:focus {{ outline: {}px solid {}; }}\n\
         popover.outpost-panel > arrow {{ opacity: 0; min-width: 0; min-height: 0; border: none; }}\n\
         popover.outpost-panel > contents {{ background: transparent; border: none; border-radius: 0; padding: 0; box-shadow: none; }}\n\
         popover.outpost-status-popover > arrow {{ opacity: 0; min-width: 0; min-height: 0; border: none; }}\n\
         popover.outpost-status-popover > contents {{ background: transparent; border: none; padding: 0; box-shadow: none; }}\n\
         .outpost-status-surface {{ min-width: 316px; background-color: @outpost_panel_surface; color: {}; border: 1px solid @outpost_panel_border; border-radius: 12px; padding: 12px; }}\n\
         .outpost-status-content {{ border-spacing: 7px; }}\n\
         .outpost-status-header {{ border-spacing: 2px; }}\n\
         .outpost-status-title {{ color: {}; font-size: 14px; font-weight: 700; }}\n\
         .outpost-status-surface .outpost-panel-subtitle {{ font-size: 10px; }}\n\
         .outpost-status-value {{ color: {}; font-size: 20px; font-weight: 650; }}\n\
         checkbutton.outpost-screensaver-check {{ min-width: 0; min-height: 0; padding: 6px; border-radius: 50%; border: 1px solid rgba(255, 255, 255, 0.55); background: rgba(10, 20, 20, 0.82); color: #fffaf4; box-shadow: 0 1px 5px rgba(0, 0, 0, 0.28); }}\n\
         checkbutton.outpost-screensaver-check check {{ min-width: 16px; min-height: 16px; margin: 0; padding: 0; border: none; border-radius: 0; background: transparent; box-shadow: none; color: inherit; -gtk-icon-size: 14px; }}\n\
         checkbutton.outpost-screensaver-check:checked {{ background: #f7af47; border-color: #f7af47; color: #17130e; }}\n\
         checkbutton.outpost-screensaver-check:hover {{ border-color: #f7af47; box-shadow: 0 0 0 2px rgba(247, 175, 71, 0.22); }}\n\
         checkbutton.outpost-screensaver-check:disabled {{ opacity: 0.4; }}\n\
         button.outpost-system-settings-close {{ min-width: 32px; min-height: 32px; padding: 0; border: none; background: transparent; box-shadow: none; border-radius: 8px; opacity: 0.72; }}\n\
         button.outpost-system-settings-close:hover, button.outpost-system-settings-close:focus-visible {{ background: rgba(127, 127, 127, 0.14); opacity: 1; }}\n\
         .outpost-status-action, button.outpost-setting-action {{ min-height: 32px; padding: 0 10px; border-radius: 8px; background: rgba(255, 255, 255, 0.045); border: 1px solid rgba(255, 255, 255, 0.17); box-shadow: none; }}\n\
         .outpost-status-secondary {{ min-height: 28px; padding: 0 9px; font-size: 11px; }}\n\
         .outpost-status-action:hover, button.outpost-setting-action:hover {{ background: rgba(247, 175, 71, 0.14); border-color: rgba(247, 175, 71, 0.58); }}\n\
         .outpost-status-action.destructive-action {{ color: #ffb4ab; }}\n\
         .outpost-clipboard-panel {{ min-width: 316px; }}\n\
         .outpost-clipboard-history {{ border-top: 1px solid rgba(255, 255, 255, 0.10); }}\n\
         .outpost-clipboard-entry {{ min-height: 44px; padding: 3px 0; background: transparent; border: none; border-bottom: 1px solid rgba(255, 255, 255, 0.10); border-radius: 0; box-shadow: none; }}\n\
         .outpost-clipboard-entry:hover {{ background: rgba(255, 255, 255, 0.045); }}\n\
         .outpost-clipboard-entry.active {{ background: rgba(247, 175, 71, 0.14); box-shadow: inset 3px 0 #f7af47; }}\n\
         .outpost-clipboard-delete {{ min-width: 30px; min-height: 30px; padding: 0; color: #ffb4ab; background: transparent; border: none; border-radius: 15px; box-shadow: none; }}\n\
         .outpost-clipboard-delete:hover {{ background: rgba(255, 180, 171, 0.12); }}\n\
         .outpost-clipboard-title {{ color: {}; font-size: 11px; font-weight: 600; }}\n\
         .outpost-clipboard-detail {{ color: {}; font-size: 9px; }}\n\
         .outpost-clipboard-check {{ min-width: 16px; color: #f7af47; }}\n\
         .outpost-clipboard-thumbnail {{ min-width: 28px; min-height: 28px; padding: 2px; background: rgba(255, 255, 255, 0.055); border-radius: 5px; }}\n\
         .outpost-status-surface calendar {{ background: transparent; color: {}; border: none; }}\n\
         .outpost-status-surface calendar button {{ min-width: 28px; min-height: 28px; padding: 0; }}\n\
         .outpost-panel-surface {{ background-color: @outpost_panel_surface; background-image: none; border: 1px solid @outpost_panel_border; border-radius: {}px; }}\n\
         .outpost-panel-content {{ color: {}; padding: 24px {}px 28px {}px; }}\n\
         .outpost-panel-content.outpost-wide-panel {{ padding-right: 28px; padding-bottom: 28px; }}\n\
         .outpost-panel-content.outpost-settings-panel {{ padding-right: 0; padding-bottom: 0; border-spacing: 14px; }}\n\
         scrolledwindow.outpost-settings-scroll undershoot, scrolledwindow.outpost-settings-scroll overshoot {{ background: none; box-shadow: none; }}\n\
         .outpost-panel-content.outpost-files-panel {{ padding: 0; border-spacing: 0; }}\n\
         .outpost-files-toolbar {{ min-height: 32px; padding: 2px 6px; background: rgba(255, 255, 255, 0.025); border-bottom: 1px solid rgba(255, 255, 255, 0.12); }}\n\
         .outpost-files-toolbar-title {{ font-size: 15px; font-weight: 700; margin-right: 2px; }}\n\
         .outpost-files-toolbar button.outpost-files-navigation {{ min-width: 26px; min-height: 26px; padding: 0; background: transparent; border: none; box-shadow: none; }}\n\
         .outpost-files-toolbar button.outpost-files-navigation image {{ -gtk-icon-size: 16px; }}\n\
         entry.outpost-path, entry.outpost-files-search, .outpost-files-search {{ min-height: 24px; padding: 0 7px; border: 1px solid transparent; border-radius: 6px; font-size: 13px; }}\n\
         popover.outpost-path-suggestions-popover > contents {{ padding: 3px; background: #181f21; border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 7px; box-shadow: 0 8px 22px rgba(0, 0, 0, 0.34); }}\n\
         .outpost-path-suggestions {{ min-width: 420px; }}\n\
         button.outpost-path-suggestion {{ min-height: 26px; padding: 0 8px; background: transparent; border: none; border-radius: 4px; box-shadow: none; }}\n\
         button.outpost-path-suggestion:hover {{ background: rgba(247, 175, 71, 0.14); }}\n\
         .outpost-files-sidebar {{ min-width: 174px; padding: 7px 6px; background: rgba(7, 10, 11, 0.20); border-right: 1px solid rgba(255, 255, 255, 0.10); }}\n\
         .outpost-files-places-title {{ color: #a59f98; font-size: 10px; font-weight: 700; letter-spacing: 0.8px; padding: 2px 8px 5px 8px; }}\n\
         .outpost-files-list {{ background: rgba(7, 10, 11, 0.08); }}\n\
         columnview.outpost-files-column-view {{ background: rgba(7, 10, 11, 0.08); color: #f0e7dd; font-size: 13px; }}\n\
         columnview.outpost-files-column-view header button {{ min-height: 28px; padding: 0 8px; color: #c5beb5; background: rgba(255, 255, 255, 0.025); border: none; border-right: 1px solid rgba(255, 255, 255, 0.08); border-radius: 0; box-shadow: none; font-size: 12px; }}\n\
         columnview.outpost-files-column-view header button:hover {{ color: #fffaf4; background: rgba(247, 175, 71, 0.09); }}\n\
         columnview.outpost-files-column-view row {{ min-height: 34px; }}\n\
         columnview.outpost-files-column-view cell {{ padding: 0 8px; }}\n\
         .outpost-files-footer {{ min-height: 34px; padding: 2px 8px; background: rgba(255, 255, 255, 0.025); border-top: 1px solid rgba(255, 255, 255, 0.10); }}\n\
         .outpost-files-bookmark-separator {{ margin: 6px 7px 5px 7px; background: rgba(255, 255, 255, 0.13); }}\n\
         .outpost-file-drag-preview {{ min-height: 30px; padding: 3px 5px 3px 7px; color: #fffaf4; background: rgba(31, 39, 41, 0.94); border: 1px solid rgba(255, 255, 255, 0.16); border-radius: 10px; box-shadow: 0 7px 18px rgba(0, 0, 0, 0.36); opacity: 0.94; transform: scale(0.96); transition: 110ms ease-out; }}\n\
         .outpost-file-drag-preview.lifted {{ opacity: 1; transform: scale(1); }}\n\
         .outpost-file-drag-preview label {{ font-size: 11px; font-weight: 620; }}\n\
         .outpost-file-drag-preview image {{ color: #f7af47; }}\n\
         .outpost-file-drag-preview .outpost-file-drag-action {{ min-height: 20px; padding: 0 6px; color: #f7c77f; background: rgba(247, 175, 71, 0.11); border-radius: 7px; font-size: 9px; font-weight: 700; letter-spacing: 0.3px; }}\n\
         .outpost-files-bookmarks.drop-target {{ background: rgba(247, 175, 71, 0.08); box-shadow: inset 2px 0 rgba(247, 175, 71, 0.88); border-radius: 6px; }}\n\
         popover.outpost-file-context-menu > contents {{ padding: 4px; background: #181f21; border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 8px; box-shadow: 0 8px 22px rgba(0, 0, 0, 0.34); }}\n\
         button.outpost-file-context-action {{ min-width: 128px; min-height: 30px; padding: 0 10px; background: transparent; border: none; border-radius: 5px; box-shadow: none; }}\n\
         button.outpost-file-context-action:hover {{ background: rgba(247, 175, 71, 0.14); }}\n\
         .outpost-panel-content.outpost-date-panel {{ padding-left: 28px; padding-right: 28px; }}\n\
         .outpost-date-panel .outpost-panel-title {{ font-size: 24px; }}\n\
         .outpost-date-panel .outpost-section-title {{ font-size: 20px; }}\n\
         .outpost-panel-title {{ color: {}; font-size: 28px; font-weight: 650; letter-spacing: 0.1px; }}\n\
         .outpost-panel-subtitle {{ color: {}; font-size: 13px; }}\n\
         .outpost-section-title {{ color: {}; font-size: 16px; font-weight: 700; }}\n\
         button.outpost-card {{ background-color: {}; background-image: none; border: 1px solid {}; border-radius: {}px; padding: {}px; }}\n\
         button.outpost-card:hover {{ background-color: {}; background-image: none; border-color: {}; }}\n\
         .outpost-card-title {{ color: {}; font-size: 15px; font-weight: 600; }}\n\
         .outpost-card-detail {{ color: {}; font-size: 12px; }}\n\
         .outpost-tab {{ min-width: 56px; min-height: 32px; background: transparent; border: none; border-radius: 0; }}\n\
         .outpost-tab.active {{ color: #f7af47; box-shadow: inset 0 -3px #f7af47; }}\n\
         .outpost-list-row {{ min-height: 48px; background: transparent; border: none; border-radius: 8px; }}\n\
         .outpost-list-row:hover, .outpost-nav-row:hover {{ background: rgba(255, 255, 255, 0.055); }}\n\
         .outpost-list-row.selected {{ background: rgba(81, 55, 28, 0.72); border: 1px solid #f7af47; }}\n\
         .outpost-nav-row {{ min-height: 42px; background: transparent; border: none; padding: 0 10px; }}\n\
         .outpost-nav-row.active {{ background: rgba(81, 55, 28, 0.90); color: #f7af47; }}\n\
         .outpost-place-row {{ min-height: 32px; padding: 0 7px; background: transparent; border: none; border-radius: 6px; }}\n\
         .outpost-place-row:hover, .outpost-file-row:hover {{ background: rgba(255, 255, 255, 0.055); }}\n\
         .outpost-place-row.active {{ background: rgba(247, 175, 71, 0.16); color: #f7af47; }}\n\
         .outpost-place-row.drop-target, .outpost-file-row.drop-target {{ background: rgba(247, 175, 71, 0.10); color: #fffaf4; box-shadow: inset 2px 0 rgba(247, 175, 71, 0.92); transition: 90ms ease-out; }}\n\
         .outpost-place-row.drop-target image, .outpost-file-row.drop-target image {{ color: #f7af47; }}\n\
         .outpost-file-row {{ min-height: 32px; padding: 0; background: transparent; border: none; border-radius: 0; border-bottom: 1px solid rgba(255, 255, 255, 0.045); }}\n\
         .outpost-file-row.dragging {{ opacity: 0.48; transition: 100ms ease-out; }}\n\
         button.file-drop-target {{ background: rgba(247, 175, 71, 0.14); color: #fffaf4; border-color: rgba(247, 175, 71, 0.92); box-shadow: inset 0 0 0 1px rgba(247, 175, 71, 0.48); transition: 90ms ease-out; }}\n\
         button.file-drop-unavailable {{ opacity: 0.48; transition: 90ms ease-out; }}\n\
         .outpost-applications-panel .outpost-search {{ margin-top: 2px; margin-bottom: 5px; }}\n\
         .outpost-applications-panel .outpost-tab {{ min-width: 68px; margin: 0 3px 0 0; border-radius: 7px 7px 0 0; }}\n\
         .outpost-applications-panel .outpost-tab:hover {{ background: rgba(255, 255, 255, 0.045); }}\n\
         .outpost-applications-panel .outpost-tab.active {{ background: rgba(247, 175, 71, 0.10); box-shadow: inset 0 -2px #f7af47; }}\n\
         button.outpost-app-launcher {{ min-width:110px; min-height:108px; padding:16px 8px; background:transparent; border:1px solid transparent; border-radius:12px; box-shadow:none; }}\n\
         button.outpost-app-launcher:hover, button.outpost-app-launcher:focus-visible {{ background:rgba(255,255,255,0.065); }}\n\
         .outpost-app-actions {{ opacity:0; }}\n\
         .outpost-app-tile:hover .outpost-app-actions, .outpost-app-tile:focus-within .outpost-app-actions {{ opacity:1; }}\n\
         .outpost-app-actions button {{ min-width:24px; min-height:24px; padding:4px; background:transparent; border:none; box-shadow:none; }}\n\
         .outpost-app-actions image {{ -gtk-icon-size:16px; }}\n\
         .outpost-app-actions button:hover {{ background:rgba(255,255,255,0.10); }}\n\
         .outpost-app-navigation {{ padding:3px; border-radius:10px; background:rgba(255,255,255,0.04); }}\n\
         .outpost-app-navigation button {{ min-width:0; min-height:30px; padding:5px 14px; border:none; border-radius:7px; background:transparent; box-shadow:none; }}\n\
         .outpost-app-navigation button.active {{ background:rgba(247,175,71,0.16); color:#f7af47; }}\n\
         button.outpost-app-filter {{ min-width:0; min-height:28px; padding:4px 12px; border:none; border-radius:18px; background:transparent; box-shadow:none; }}\n\
         button.outpost-app-filter.active {{ background:rgba(255,255,255,0.10); }}\n\
         button.outpost-store-category {{ min-height:130px; padding:24px; border:1px solid rgba(255,255,255,0.08); border-radius:14px; background:rgba(255,255,255,0.025); box-shadow:none; }}\n\
         button.outpost-store-category:hover, button.outpost-store-category.active {{ background:rgba(247,175,71,0.08); border-color:rgba(247,175,71,0.35); }}\n\
         .outpost-category-heading {{ margin-top:12px; }}\n\
         .outpost-storefront button.outpost-software-action {{ min-height:30px; min-width:0; padding:5px 12px; border-radius:8px; }}\n\
         .outpost-storefront button.suggested-action {{ background:#f7af47; color:#101719; }}\n\
         .outpost-storefront .outpost-tab {{ min-width:0; padding:6px 12px; background:transparent; }}\n\
         .outpost-store-content {{ padding:8px 2px; }}\n\
         .outpost-store-card {{ padding:12px; border-radius:12px; background:rgba(255,255,255,0.025); }}\n\
         .outpost-store-card button.flat {{ padding:0; background:transparent; border:none; box-shadow:none; }}\n\
         button.outpost-store-feature {{ padding:0; background:transparent; border:none; border-radius:12px; box-shadow:none; }}\n\
         .outpost-store-feature-caption {{ padding:16px; background:linear-gradient(to bottom,transparent,rgba(0,0,0,0.85)); }}\n\
         .outpost-store-feature-caption label {{ color:#fffaf4; }}\n\
         .outpost-store-feature-caption .outpost-section-title {{ font-size:19px; }}\n\
         .outpost-store-activity {{ padding:12px 0; border-top:1px solid rgba(255,255,255,0.12); }}\n\
         .outpost-store-consent {{ padding:14px; border:1px solid rgba(247,175,71,0.35); border-radius:10px; }}\n\
         .outpost-storefront progressbar trough {{ min-height:5px; }}\n\
         .outpost-storefront progressbar progress {{ min-height:5px; background:#f7af47; }}\n\
         .outpost-application-results {{ margin-top: 12px; }}\n\
         .outpost-application-favorites-section {{ margin-top: 0; }}\n\
         .outpost-application-favorites {{ min-height: 96px; }}\n\
         button.outpost-application-card {{ min-width: 142px; min-height: 96px; padding: 10px; background: rgba(255, 255, 255, 0.032); border-color: rgba(255, 255, 255, 0.14); border-radius: 10px; box-shadow: none; transition: 120ms ease-out; }}\n\
         button.outpost-application-card:hover {{ background: rgba(247, 175, 71, 0.10); border-color: rgba(247, 175, 71, 0.62); box-shadow: 0 7px 18px rgba(0, 0, 0, 0.24); }}\n\
         button.outpost-application-card image {{ color: #f0e7dd; -gtk-icon-shadow: 0 2px 6px rgba(0, 0, 0, 0.34); }}\n\
         button.outpost-application-card:hover image {{ color: #f7af47; }}\n\
         .outpost-application-favorites button.outpost-card {{ min-width: 142px; min-height: 92px; padding: 9px; }}\n\
         button.outpost-application-star {{ min-width: 24px; min-height: 24px; margin: 6px; padding: 0; background: rgba(10, 13, 14, 0.68); border: 1px solid rgba(255, 255, 255, 0.10); border-radius: 12px; box-shadow: none; }}\n\
         button.outpost-application-star image {{ -gtk-icon-size: 14px; }}\n\
         button.outpost-application-star:hover {{ color: #f7af47; background: rgba(247, 175, 71, 0.16); }}\n\
         .outpost-file-row.selected {{ background: rgba(81, 55, 28, 0.72); box-shadow: inset 2px 0 #f7af47; }}\n\
         .outpost-file-name {{ font-size: 13px; font-weight: 600; }}\n\
         .outpost-file-detail {{ color: #b9b2aa; font-size: 12px; }}\n\
         .outpost-segmented {{ border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 9px; }}\n\
         .outpost-segmented button {{ min-width: 72px; min-height: 38px; background: transparent; border: none; box-shadow: none; }}\n\
         .outpost-segmented button.active, .outpost-segmented button:checked {{ background: rgba(225, 216, 206, 0.36); color: #fffaf4; }}\n\
         menubutton.outpost-setting-dropdown > button {{ min-width: 176px; min-height: 38px; padding: 0 12px; background: rgba(255, 255, 255, 0.045); border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 9px; box-shadow: none; }}\n\
         menubutton.outpost-setting-dropdown > button:hover {{ background: rgba(255, 255, 255, 0.085); border-color: rgba(247, 175, 71, 0.58); }}\n\
         popover.outpost-setting-popover > contents {{ padding: 0; background: #181f21; border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 9px; box-shadow: 0 8px 22px rgba(0, 0, 0, 0.30); }}\n\
         .outpost-dropdown-options {{ padding: 4px; background: transparent; }}\n\
         button.outpost-dropdown-option {{ min-width: 174px; min-height: 34px; padding: 0 12px; background: transparent; border: none; border-radius: 7px; box-shadow: none; }}\n\
         button.outpost-dropdown-option:hover, button.outpost-dropdown-option.active {{ background: rgba(247, 175, 71, 0.18); color: #f7af47; }}\n\
         button.outpost-setting-action:checked {{ background: rgba(247,175,71,0.18); border-color: #f7af47; color: #f7af47; }}\n\
         .outpost-setting-title {{ font-size: 15px; font-weight: 600; }}\n\
         .outpost-setting-detail {{ font-size: 12px; }}\n\
         .outpost-settings-panel calendar.view {{ background: transparent; }}\n\
         .outpost-settings-panel calendar label:selected {{ background: #f7af47; color: #1d2929; border-radius: 4px; }}\n\
         .outpost-settings-panel switch:checked {{ background: #f7af47; }}\n\
         .outpost-settings-panel .error {{ color: #ffb4ab; }}\n\
         .outpost-settings-status .outpost-status-header {{ margin-bottom: 8px; }}\n\
         .outpost-settings-status .outpost-status-title {{ font-size: 16px; font-weight: 700; }}\n\
         .outpost-corner-display {{ padding: 12px; border: 1px solid transparent; border-radius: 9px; }}\n\
         .outpost-setting-row {{ min-height: 44px; padding: 12px; border: 1px solid rgba(255, 255, 255, 0.13); border-radius: 9px; }}\n\
         .outpost-background-catalog {{ padding: 2px 0 6px; }}\n\
         button.outpost-background-back {{ min-height: 34px; padding: 0 10px 0 7px; background: transparent; border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 7px; box-shadow: none; }}\n\
         button.outpost-background-back:hover {{ color: #f7af47; border-color: rgba(247, 175, 71, 0.58); background: rgba(247, 175, 71, 0.10); }}\n\
         button.outpost-background-tile {{ min-width: 156px; min-height: 118px; padding: 6px; background: rgba(255, 255, 255, 0.045); border: 1px solid rgba(255, 255, 255, 0.17); border-radius: 8px; box-shadow: none; }}\n\
         button.outpost-background-tile:hover {{ border-color: rgba(247, 175, 71, 0.58); background: rgba(255, 255, 255, 0.075); }}\n\
         button.outpost-background-tile.selected, button.outpost-background-tile:checked {{ border-color: #f7af47; box-shadow: inset 0 0 0 1px #f7af47; }}\n\
         button.outpost-background-remove {{ min-height: 28px; padding: 0 8px; background: transparent; border: 1px solid rgba(255, 255, 255, 0.17); box-shadow: none; }}\n\
         scale {{ min-height: 34px; padding: 0; }}\n\
         scale trough {{ min-height: 5px; border-radius: 3px; background: rgba(255, 255, 255, 0.12); }}\n\
         scale highlight {{ min-height: 5px; border-radius: 3px; background: #f7af47; }}\n\
         scale slider {{ min-width: 18px; min-height: 18px; margin: -7px; border-radius: 9px; background: #d8d2ca; border: 1px solid rgba(255, 255, 255, 0.20); }}\n\
         button.outpost-configure {{ min-width: 104px; min-height: 38px; background: transparent; border: 1px solid #f7af47; box-shadow: 0 0 10px rgba(247, 175, 71, 0.28); }}\n\
         button.outpost-test-action {{ min-width: 164px; min-height: 40px; padding: 0 18px; background: rgba(255, 255, 255, 0.045); color: #e1d8ce; border: 1px solid rgba(247, 175, 71, 0.58); border-radius: 9px; box-shadow: none; font-weight: 600; }}\n\
         button.outpost-test-action:hover {{ background: rgba(247, 175, 71, 0.14); color: #fffaf4; border-color: #f7af47; }}\n\
         button.outpost-path {{ min-height: 32px; background-color: rgba(255, 255, 255, 0.045); background-image: none; border: 1px solid rgba(255, 255, 255, 0.17); }}\n\
         button.suggested-action {{ min-width: 92px; background: #f7af47; color: #17130e; font-weight: 700; }}\n\
         .outpost-calendar {{ color: #e1d8ce; font-size: 13px; font-family: monospace; }}\n\
         button.outpost-calendar-day {{ min-width: 28px; min-height: 28px; background: transparent; border: 1px solid transparent; padding: 0; }}\n\
         button.outpost-calendar-day.selected {{ color: #f7af47; border-color: #f7af47; box-shadow: 0 0 8px rgba(247, 175, 71, 0.30); }}\n\
         entry.outpost-search {{ min-height: 42px; border: 1px solid {}; border-radius: 10px; background-color: rgba(10, 13, 15, 0.58); background-image: none; color: #e1d8ce; }}\n\
         entry.outpost-search.outpost-query {{ font-size: 15px; font-weight: 700; }}\n\
         entry.outpost-search.outpost-query image.right {{ opacity: 0; min-width: 0; }}\n\
         entry.outpost-search:focus-within, entry.outpost-search:focus {{ border-color: {}; box-shadow: 0 0 12px rgba(247, 175, 71, 0.36); }}\n\
         .outpost-divider {{ background: {}; min-height: 1px; }}\n\
         .outpost-recent-primary {{ background: rgba(225, 216, 206, 0.42); border-radius: 4px; }}\n\
         .outpost-recent-secondary {{ background: rgba(225, 216, 206, 0.25); border-radius: 4px; }}\n\
         .outpost-empty {{ background: transparent; }}\n\
         .outpost-empty-mark {{ color: {}; font-size: 46px; }}\n\
         .outpost-empty-title {{ color: {}; font-size: 28px; font-weight: 600; }}\n\
         .outpost-status {{ color: {}; font-size: 11px; }}\n\
         .outpost-workflow-status {{ color: #ffb4ab; font-size: 12px; font-weight: 600; min-height: 18px; }}",
        TEXT.css(),
        RAIL.css(),
        CONTROL_TARGET,
        CONTROL_TARGET,
        RADIUS_SMALL,
        TEXT.css(),
        STATUS_CONTROL_TARGET,
        STATUS_CONTROL_TARGET,
        TEXT_MUTED.css(),
        STATUS_ICON_SIZE,
        TEXT_MUTED.css(),
        TEXT.css(),
        ACCENT_SOFT.css(),
        ACCENT.css(),
        ACCENT_SOFT.css(),
        TEXT.css(),
        STROKE_SELECTION,
        FOCUS.css(),
        TEXT.css(),
        TEXT.css(),
        TEXT.css(),
        TEXT_MUTED.css(),
        ACCENT.css(),
        TEXT.css(),
        RADIUS_PANEL,
        TEXT.css(),
        PANEL_PADDING,
        PANEL_PADDING,
        TEXT.css(),
        TEXT_MUTED.css(),
        TEXT.css(),
        SURFACE_RAISED.css(),
        BORDER.css(),
        RADIUS_SMALL,
        SPACE_4,
        ACCENT_SOFT.css(),
        ACCENT.css(),
        TEXT.css(),
        TEXT_MUTED.css(),
        BORDER.css(),
        ACCENT.css(),
        BORDER.css(),
        ACCENT.css(),
        TEXT.css(),
        TEXT_MUTED.css(),
    )
}

pub fn shell_stylesheet_for(appearance: Appearance) -> String {
    shell_stylesheet_for_accessibility(appearance, false)
}

pub fn shell_stylesheet_for_accessibility(appearance: Appearance, high_contrast: bool) -> String {
    let mut stylesheet = shell_stylesheet();
    if appearance == Appearance::Light {
        stylesheet.push_str(
            "\n@define-color outpost_panel_surface #f1f2ed;\n\
             @define-color outpost_panel_border rgba(36, 48, 47, 0.24);\n\
             button { background: rgba(22, 47, 44, 0.055); background-image: none; color: #1d2929; border-color: rgba(36, 48, 47, 0.20); box-shadow: none; }\n\
             button:hover { background: #d5d9d3; background-image: none; color: #1d2929; border-color: #c77c1e; }\n\
             button:disabled { opacity: 0.45; }\n\
             entry, spinbutton { background: rgba(255, 255, 255, 0.72); background-image: none; color: #1d2929; border-color: rgba(36, 48, 47, 0.24); box-shadow: none; }\n\
             popover > contents, popover > arrow { background: #f4f5f0; color: #1d2929; border-color: rgba(36, 48, 47, 0.20); }\n\
             switch { background: #d5d9d3; background-image: none; border: 1px solid #5f6967; }\n\
             switch slider { background: #1d2929; background-image: none; }\n\
             scrollbar { background: transparent; }\n\
             scrollbar trough { background: #d5d9d3; }\n\
             scrollbar slider { background: #5f6967; }\n\
             window, window.background, window.popup, popover, popover.background { color: #1d2929; }\n\
             .outpost-rail { background: rgba(232, 235, 229, 0.97); }\n\
             .outpost-rail button { color: #24302f; }\n\
             .outpost-rail button:hover { background: rgba(20, 43, 40, 0.08); }\n\
             .outpost-status-tray { background: transparent; border: none; box-shadow: none; }\n\
             .outpost-rail button.outpost-power-button { background: rgba(22, 47, 44, 0.055); }\n\
             .outpost-rail button.outpost-date-button, .outpost-rail button.outpost-date-button:focus, .outpost-rail button.outpost-date-button:focus-visible, .outpost-rail button.outpost-date-button:active { background: transparent; border: none; }\n\
             .outpost-date-day { color: #5f6967; }\n\
             .outpost-date-time { color: #24302f; }\n\
             .outpost-rail button.outpost-status-button { color: #24302f; }\n\
             .outpost-rail button:checked, button.active, .outpost-app-navigation button.active, button.outpost-setting-action:checked, checkbutton:checked { background: #efd6ae; color: #4b3218; }\n\
             calendar, .outpost-status-surface calendar { background: transparent; color: #24302f; }\n\
             calendar button { background: transparent; box-shadow: none; color: #24302f; }\n\
             calendar label.other-month { color: #5f6967; }\n\
             .outpost-panel-surface { background-color: @outpost_panel_surface; border-color: @outpost_panel_border; }\n\
             .outpost-status-surface { background-color: @outpost_panel_surface; color: #1d2929; border-color: @outpost_panel_border; }\n\
             .outpost-status-title, .outpost-status-value { color: #1d2929; }\n\
             .outpost-status-action, button.outpost-setting-action { background: rgba(22, 47, 44, 0.055); color: #1d2929; border-color: rgba(36, 48, 47, 0.20); }\n\
             .outpost-status-action:hover, button.outpost-setting-action:hover { background: #efd6ae; border-color: #c77c1e; }\n\
             .outpost-status-action.destructive-action, .outpost-clipboard-delete { color: #8c1d18; }\n\
             .outpost-clipboard-history, .outpost-clipboard-entry { border-color: rgba(36, 48, 47, 0.14); }\n\
             .outpost-clipboard-entry:hover { background: rgba(20, 43, 40, 0.07); }\n\
             .outpost-clipboard-entry.active { background: #efd6ae; box-shadow: inset 3px 0 #c77c1e; }\n\
             .outpost-clipboard-title { color: #1d2929; }\n\
             .outpost-clipboard-check { color: #4b3218; }\n\
             .outpost-clipboard-detail { color: #5f6967; }\n\
             .outpost-panel-content, .outpost-panel-title, .outpost-section-title, .outpost-card-title { color: #1d2929; }\n\
             .outpost-panel-subtitle, .outpost-card-detail, .outpost-status { color: #5f6967; }\n\
             .outpost-workflow-status { color: #8c1d18; }\n\
             .outpost-settings-panel .error { color: #8c1d18; }\n\
             .outpost-settings-panel .dim-label { color: #5f6967; opacity: 1; }\n\
             button.outpost-background-tile { color: #24302f; }\n\
             button.outpost-card, button.outpost-path { background-color: rgba(22, 47, 44, 0.055); border-color: rgba(36, 48, 47, 0.20); color: #1d2929; }\n\
             button.outpost-card:hover { background-color: #efd6ae; border-color: #c77c1e; }\n\
             .outpost-list-row:hover, .outpost-nav-row:hover { background: rgba(20, 43, 40, 0.07); }\n\
             .outpost-list-row.selected, .outpost-nav-row.active { background: #efd6ae; color: #4b3218; border-color: #c77c1e; }\n\
             .outpost-nav-row { color: #24302f; }\n\
             .outpost-segmented, .outpost-setting-row { border-color: rgba(36, 48, 47, 0.20); }\n\
             .outpost-segmented button { color: #1d2929; }\n\
             .outpost-segmented button:hover { background: rgba(22, 47, 44, 0.055); }\n\
             .outpost-segmented button.active, .outpost-segmented button:checked { background: #d5d9d3; color: #172120; }\n\
             menubutton.outpost-setting-dropdown > button { background: rgba(22, 47, 44, 0.055); border-color: rgba(36, 48, 47, 0.20); color: #1d2929; }\n\
             menubutton.outpost-setting-dropdown > button:hover { background: #efd6ae; border-color: #c77c1e; }\n\
             popover.outpost-setting-popover > contents { background: #f4f5f0; border-color: rgba(36, 48, 47, 0.20); }\n\
             button.outpost-dropdown-option { color: #1d2929; }\n\
             button.outpost-dropdown-option:hover, button.outpost-dropdown-option.active { background: #efd6ae; color: #4b3218; }\n\
             button.outpost-test-action { background: rgba(22, 47, 44, 0.055); color: #1d2929; border-color: rgba(199, 124, 30, 0.68); }\n\
             button.outpost-test-action:hover { background: #efd6ae; color: #4b3218; border-color: #c77c1e; }\n\
             scale trough { background: rgba(36, 48, 47, 0.14); }\n\
             scale slider { background: #5f6967; border-color: rgba(36, 48, 47, 0.24); }\n\
             scale > marks, scale > marks > mark > label { color: #5f6967; }\n\
             entry.outpost-search { background-color: rgba(255, 255, 255, 0.72); color: #1d2929; border-color: rgba(36, 48, 47, 0.24); }\n\
             .outpost-divider { background: rgba(36, 48, 47, 0.20); }\n",
        );
    }
    // ColumnView owns an inner listview; styling only the outer widget leaves
    // GTK's default view background visible. Keep every Files surface scoped
    // and on the same palette replacement/tint path as the rest of the Shell.
    let colors = palette(Theme::Horizon, Accent::Amber, appearance);
    stylesheet.push_str(&format!(
        "
.outpost-files-panel {{ color: {text}; }}
         .outpost-files-list, columnview.outpost-files-column-view,
         columnview.outpost-files-column-view listview {{ background: {surface}; color: {text}; }}
         columnview.outpost-files-column-view row {{ background: transparent; color: {text}; border-color: alpha({muted}, 0.14); }}
         columnview.outpost-files-column-view row:hover {{ background: alpha({accent}, 0.08); }}
         columnview.outpost-files-column-view row:selected {{ background: {selected}; color: {text}; }}
         columnview.outpost-files-column-view row:selected:hover {{ background: alpha({accent}, 0.24); }}
         columnview.outpost-files-column-view cell {{ border-color: alpha({muted}, 0.14); }}
         columnview.outpost-files-column-view header button {{ background: {surface}; color: {muted}; border-color: alpha({muted}, 0.14); }}
         columnview.outpost-files-column-view header button:hover {{ background: {selected}; color: {text}; }}
         .outpost-files-toolbar, .outpost-files-footer {{ background: {surface}; border-color: alpha({muted}, 0.18); }}
         .outpost-files-sidebar {{ background: {canvas}; border-color: alpha({muted}, 0.18); }}
         .outpost-files-places-title, .outpost-files-panel .outpost-file-detail {{ color: {muted}; }}
         .outpost-files-bookmark-separator {{ background: alpha({muted}, 0.18); }}
         .outpost-files-panel entry.outpost-path, .outpost-files-panel entry.outpost-files-search {{ background: {canvas}; color: {text}; caret-color: {text}; border-color: alpha({muted}, 0.25); box-shadow: none; }}
         .outpost-files-panel entry:focus-within {{ border-color: {focus}; }}
         .outpost-files-panel entry selection, entry.outpost-search selection {{ background: {selected}; color: {text}; }}
         .outpost-files-panel button.outpost-place-row {{ color: {text}; background: transparent; box-shadow: none; }}
         .outpost-files-panel button.outpost-place-row:hover,
         .outpost-files-toolbar button.outpost-files-navigation:hover {{ background: alpha({accent}, 0.08); }}
         .outpost-files-panel button.outpost-place-row.active {{ background: {selected}; color: {accent}; }}
         .outpost-files-panel button.outpost-place-row.drop-target {{ background: {selected}; color: {text}; box-shadow: inset 2px 0 {accent}; }}
         popover.outpost-path-suggestions-popover > contents,
         popover.outpost-file-context-menu > contents {{ background: {surface}; color: {text}; border-color: alpha({muted}, 0.25); }}
",
        canvas = colors.canvas.css(),
        surface = colors.surface.css(),
        text = colors.text.css(),
        muted = colors.text_muted.css(),
        accent = colors.accent.css(),
        selected = colors.accent_soft.css(),
        focus = colors.focus.css(),
    ));
    // The Overview status row floats on the desktop picture, which stays dark in
    // the light appearance. White is not a palette color, so no theme recolors it.
    let on_picture = match appearance {
        Appearance::Dark => colors.text.css(),
        Appearance::Light => "#ffffff".to_owned(),
    };
    // A quiet matte finish: broad tonal shading, never tiled noise or moving grain.
    // Every color goes through the existing background palette replacement path.
    stylesheet.push_str(&format!(
        "\n.outpost-panel-surface, .outpost-status-surface {{ background-color: {surface}; background-image: linear-gradient(145deg, alpha({text}, 0.025), alpha({canvas}, 0.08)); border-color: alpha({muted}, 0.24); box-shadow: 0 8px 20px rgba(0,0,0,0.18); }}
        window.outpost-overview-window {{ background: transparent; }}
        button.outpost-overview-status-button {{ background: transparent; background-image: none; border: none; box-shadow: none; padding: 0; min-width: 44px; min-height: 44px; color: {on_picture}; border-radius: 8px; }}
        button.outpost-overview-status-button:hover, button.outpost-overview-status-button.active {{ background: alpha({on_picture}, 0.12); }}
        button.outpost-overview-status-button:active {{ background: alpha({on_picture}, 0.20); }}
        button.outpost-overview-status-button:focus-visible {{ outline: 2px solid {accent}; outline-offset: -2px; }}
        .outpost-overview-footer {{ padding: 6px; border-radius: 13px; }}
        .outpost-overview-power {{ padding: 20px; }}
        .outpost-overview-footer button {{ font-size: 18px; }}
        .outpost-share-card {{ background: alpha({text}, 0.025); border: 1px solid alpha({muted}, 0.20); border-radius: 10px; padding: 12px; }}
        .outpost-share-card button.flat {{ min-width: 28px; min-height: 28px; padding: 2px; }}
        .outpost-setting-row.outpost-capability-row {{ min-height: 0; padding: 10px 12px; }}
        window.filechooser headerbar, filechooser, filechooser placessidebar, filechooser list, filechooser list > row, filechooser listview, filechooser columnview, filechooser .view {{ background: {surface}; color: {text}; }}
        window.filechooser headerbar {{ padding: 6px; border-color: alpha({muted}, 0.30); box-shadow: none; }}
        window.filechooser headerbar button {{ min-height: 28px; padding: 4px 12px; }}
        filechooser #pathbarbox {{ border-color: alpha({muted}, 0.30); }}
        filechooser separator {{ background: alpha({muted}, 0.30); }}
        filechooser columnview header button {{ min-height: 0; padding: 6px 8px; background: {surface}; border: none; border-radius: 0; color: {muted}; }}
        filechooser row:selected {{ background: {selected}; color: {text}; }}
        .outpost-dialog-actions button {{ min-width: 72px; min-height: 34px; padding: 4px 16px; }}
        button.outpost-profile-tile {{ background: alpha({text}, 0.035); color: {text}; border: 2px solid alpha({muted}, 0.22); border-radius: 12px; padding: 16px; box-shadow: none; }}
        button.outpost-profile-tile:hover {{ background: alpha({text}, 0.07); }}
        button.outpost-profile-tile:checked {{ background: alpha({accent}, 0.12); border-color: {accent}; }}
        button.outpost-profile-tile:active {{ box-shadow: inset 0 2px 3px rgba(0,0,0,0.25); }}
        button.outpost-profile-tile:focus-visible {{ outline: 2px solid {accent}; outline-offset: 3px; }}
        button.outpost-profile-tile:disabled {{ opacity: 0.45; }}
        button.outpost-overview-action {{ min-width: 0; min-height: 0; background: transparent; background-image: none; color: {text}; border: 1px solid transparent; border-radius: 8px; padding: 8px 12px; box-shadow: none; }}
        button.outpost-overview-action:hover {{ background: alpha({text}, 0.04); box-shadow: none; }}
        button.outpost-overview-action:active {{ background: alpha({canvas}, 0.70); border-color: alpha({canvas}, 0.8); box-shadow: inset 0 2px 3px rgba(0,0,0,0.32), inset 0 -1px alpha({text}, 0.18); }}
        button.outpost-overview-action:focus-visible {{ outline: 2px solid {text}; outline-offset: -3px; }}
        button.outpost-overview-action.destructive-action {{ background: rgba(170,50,25,0.25); }}
        .outpost-rail {{ background-color: {rail}; background-image: linear-gradient(100deg, alpha({text}, 0.018), transparent); box-shadow: inset -1px 0 alpha({text}, 0.13), inset -5px 0 8px alpha({canvas}, 0.18); }}
        .outpost-rail button.outpost-panel-control.active {{ background: {selected}; color: {text}; box-shadow: inset 0 1px alpha({text}, 0.10), 0 2px 3px rgba(0,0,0,0.16); }}
        menubutton.outpost-setting-dropdown > button {{ color: {text}; }}
        menubutton.outpost-setting-dropdown > button:focus-visible {{ outline: 2px solid {accent}; outline-offset: -2px; }}
        .outpost-setting-detail {{ color: {muted}; }}
        .outpost-settings-panel scale marks {{ color: {muted}; }}
        .outpost-settings-panel switch:not(:checked) {{ background: alpha({text}, 0.17); }}
        .outpost-settings-panel switch:not(:checked) slider {{ background: {text}; }}
        .outpost-settings-panel switch:checked slider {{ background: {canvas}; }}
        .outpost-system-settings-window .outpost-panel-title {{ font-size: 18px; }}
        .outpost-system-settings-window .outpost-panel-content {{ padding-top: 12px; border-spacing: 10px; }}
        .outpost-system-settings-window .outpost-nav-row {{ min-height: 34px; }}
        .outpost-display-preview, .outpost-display-group, .outpost-display-advanced {{ background: alpha({text}, 0.025); border: 1px solid alpha({muted}, 0.25); border-radius: 9px; }}
        .outpost-display-preview {{ padding: 12px 16px 8px; }}
        .outpost-display-monitor {{ background: {canvas}; border: 2px solid alpha({muted}, 0.55); border-radius: 6px; padding: 2px; }}
        .outpost-display-monitor.selected {{ border-color: {accent}; }}
        .outpost-display-monitor.compact {{ padding: 0; border-width: 1px; border-radius: 1px; }}
        .outpost-display-monitor.compact .outpost-display-number {{ opacity: 0; }}
        .outpost-display-number {{ color: white; font-size: 24px; font-weight: 700; text-shadow: 0 1px 5px black; }}
        .outpost-display-primary {{ color: {text}; background: alpha({accent}, 0.24); border-radius: 9px; padding: 2px 9px; font-size: 11px; }}
        .outpost-display-label {{ font-size: 13px; font-weight: 400; }}
        .outpost-display-row {{ padding: 3px 14px; min-height: 26px; }}
        .outpost-display-row + .outpost-display-row {{ border-top: 1px solid alpha({muted}, 0.18); }}
        .outpost-audio-devices dropdown > button, .outpost-display-page dropdown > button, .outpost-display-page spinbutton {{ color: {text}; background: alpha({text}, 0.035); border: 1px solid alpha({muted}, 0.30); border-radius: 7px; min-height: 26px; padding: 0 9px; box-shadow: none; }}
        .outpost-audio-devices dropdown > button:hover, .outpost-display-page dropdown > button:hover {{ background: alpha({text}, 0.08); }}
        .outpost-audio-devices dropdown:focus-within > button, .outpost-display-page dropdown:focus-within > button {{ outline: 2px solid {accent}; outline-offset: 1px; }}
        .outpost-audio-devices dropdown popover contents, .outpost-display-page dropdown popover contents {{ background: {surface}; color: {text}; border: 1px solid alpha({muted}, 0.3); }}
        .outpost-display-page .outpost-setting-row {{ min-height: 0; padding: 10px 14px; border-radius: 9px; border-color: alpha({muted}, 0.25); }}
        .outpost-display-page .outpost-setting-row .outpost-card-title {{ font-size: 13px; font-weight: 400; }}
        .outpost-display-page .outpost-segmented button {{ min-width: 60px; min-height: 26px; padding: 0 12px; font-size: 12px; }}
        .outpost-display-page .outpost-segmented button:checked {{ background: {selected}; color: {text}; }}
        .outpost-display-advanced {{ padding: 10px 14px; }}
        button.outpost-display-disclosure, button.outpost-display-disclosure:checked {{ min-width: 0; padding: 0; border: none; background: transparent; box-shadow: none; }}
        button.outpost-display-disclosure:focus-visible {{ outline: 2px solid {accent}; outline-offset: 4px; }}
        .outpost-display-advanced > box {{ margin-top: 12px; }}
        .outpost-display-footer {{ margin-top: 8px; padding-top: 8px; border-top: 1px solid alpha({muted}, 0.25); }}
        .outpost-display-page button.outpost-setting-action {{ min-height: 28px; min-width: 0; padding: 2px 14px; font-size: 12px; }}
        .outpost-display-page button.outpost-setting-action.flat {{ background: transparent; border-color: transparent; box-shadow: none; }}
        .outpost-display-page button.suggested-action {{ background: {selected}; color: {text}; border-color: alpha({accent}, 0.6); }}
        .outpost-display-page button.suggested-action:disabled {{ background: alpha({accent}, 0.12); color: alpha({text}, 0.45); opacity: 1; border-color: alpha({muted}, 0.22); }}
        .outpost-setting-row {{ background: alpha({text}, 0.025); border-color: alpha({muted}, 0.13); }}
        .outpost-files-list, columnview.outpost-files-column-view, columnview.outpost-files-column-view listview {{ background: transparent; }}
        .outpost-files-toolbar, .outpost-files-footer {{ background: alpha({text}, 0.018); }}
        .outpost-files-panel button.outpost-file-row, .outpost-files-panel .outpost-file-name {{ color: {text}; }}
        .outpost-files-footer button {{ color: {text}; background: alpha({text}, 0.04); border-color: alpha({muted}, 0.20); }}
        .outpost-files-sidebar {{ background: alpha({canvas}, 0.30); }}
        .outpost-rail button:focus-visible {{ box-shadow: inset 0 0 0 2px {text}; }}
        columnview.outpost-files-column-view row:focus-within {{ outline: 2px solid {text}; outline-offset: -2px; }}
        .outpost-corner-display {{ border-color: alpha({muted}, 0.30); background: alpha({canvas}, 0.30); color: {text}; }}
        button.outpost-background-tile {{ box-shadow: none; }}
\n",
        surface = colors.surface.css(), canvas = colors.canvas.css(), rail = colors.rail.css(),
        text = colors.text.css(), muted = colors.text_muted.css(), selected = colors.accent_soft.css(), accent = colors.accent.css(),
    ));
    if high_contrast {
        stylesheet.push_str(
            "\n.outpost-panel-surface, button.outpost-card, button.outpost-path, menubutton.outpost-setting-dropdown > button, .outpost-segmented { border-width: 2px; border-color: #f7af47; }\n\
             button:focus-visible, menubutton.outpost-setting-dropdown > button:focus-visible, entry:focus-within, switch:focus-visible { outline: 3px solid #ffc66b; outline-offset: 2px; }\n\
             .outpost-panel-subtitle, .outpost-card-detail, .outpost-status { opacity: 1; }\n",
        );
    }
    stylesheet
}

pub fn shell_stylesheet_for_customization(
    appearance: Appearance,
    high_contrast: bool,
    theme: Theme,
    accent: Accent,
) -> String {
    customize_stylesheet(
        shell_stylesheet_for_accessibility(appearance, high_contrast),
        appearance,
        theme,
        accent,
    )
}

fn apply_workspace_tint(mut stylesheet: String, from: Palette, to: Palette) -> String {
    for (source, target) in [
        (from.canvas.css(), to.canvas.css()),
        (from.rail.css(), to.rail.css()),
        (from.surface.css(), to.surface.css()),
        (from.accent_soft.css(), to.accent_soft.css()),
        (from.accent.css(), to.accent.css()),
        (from.focus.css(), to.focus.css()),
    ] {
        stylesheet = stylesheet.replace(&source, &target);
    }
    stylesheet
}

pub fn shell_stylesheet_for_workspace(
    appearance: Appearance,
    high_contrast: bool,
    theme: Theme,
    accent: Accent,
    tint: Option<WorkspaceTint>,
) -> String {
    let (theme, accent) = if tint.is_some() {
        (Theme::default(), Accent::default())
    } else {
        (theme, accent)
    };
    let colors = workspace_palette(theme, accent, appearance, tint);
    let mut stylesheet = apply_workspace_tint(
        shell_stylesheet_for_customization(appearance, high_contrast, theme, accent),
        palette(theme, accent, appearance),
        colors,
    );
    // Keep the Workspace accent, using a restrained flat tint instead of a halo.
    // Hover is lighter than the active window and never changes its geometry.
    let focus = colors.focus.rgb_css();
    stylesheet.push_str(&format!(
        ".outpost-rail button.outpost-running-window:hover {{ background: rgba({focus}, 0.07); box-shadow: none; }}\n\
         .outpost-rail button.outpost-running-window.window-focused {{ background: rgba({focus}, 0.12); box-shadow: none; }}\n\
         .outpost-rail button.outpost-running-window.window-focused:hover {{ background: rgba({focus}, 0.16); }}\n"
    ));
    stylesheet
}

fn customize_stylesheet(
    mut stylesheet: String,
    appearance: Appearance,
    theme: Theme,
    accent: Accent,
) -> String {
    if theme == Theme::Horizon && accent == Accent::Amber {
        return stylesheet;
    }

    let selected = palette(theme, accent, appearance);
    let selected_canvas = selected.canvas.css();
    let selected_rail = selected.rail.css();
    let selected_surface = selected.surface.css();
    let selected_text = selected.text.css();
    let selected_muted = selected.text_muted.css();
    let selected_accent = selected.accent.css();
    let selected_accent_soft = selected.accent_soft.css();
    let selected_focus = selected.focus.css();
    let accent_rgb = selected.accent.rgb_css();

    for (from, to) in [
        (CANVAS.css(), selected_canvas.clone()),
        (RAIL.css(), selected_rail),
        (SURFACE.css(), selected_surface.clone()),
        (TEXT.css(), selected_text.clone()),
        (TEXT_MUTED.css(), selected_muted.clone()),
        (ACCENT_SOFT.css(), selected_accent_soft.clone()),
        (ACCENT.css(), selected_accent.clone()),
        (FOCUS.css(), selected_focus.clone()),
        ("#181f21".to_owned(), selected_surface.clone()),
        ("#eef0eb".to_owned(), selected_canvas.clone()),
        ("#f1f2ed".to_owned(), selected_canvas),
        ("#f8f8f4".to_owned(), selected_surface),
        ("#1d2929".to_owned(), selected_text),
        ("#5f6967".to_owned(), selected_muted),
        ("#efd6ae".to_owned(), selected_accent_soft.clone()),
        ("#c77c1e".to_owned(), selected_accent.clone()),
        ("#ffc66b".to_owned(), selected_focus),
        ("#f7c77f".to_owned(), selected_accent.clone()),
        ("#bf8530".to_owned(), selected_accent),
    ] {
        stylesheet = stylesheet.replace(&from, &to);
    }
    stylesheet = stylesheet.replace("rgba(247, 175, 71,", &format!("rgba({accent_rgb},"));
    stylesheet = stylesheet.replace("rgba(199, 124, 30,", &format!("rgba({accent_rgb},"));
    stylesheet
}

pub fn gtk_theme_stylesheet() -> String {
    format!(
        "@define-color theme_bg_color {canvas};\n\
         @define-color theme_fg_color {text};\n\
         @define-color window_bg_color {canvas};\n\
         @define-color window_fg_color {text};\n\
         @define-color view_bg_color {surface};\n\
         @define-color view_fg_color {text};\n\
         @define-color accent_bg_color {accent};\n\
         @define-color accent_fg_color #17130e;\n\
         * {{ border-radius: 0; }}\n\
         window, .background {{ background-color: {canvas}; color: {text}; }}\n\
         window.csd, window.solid-csd {{ border: 1px solid {border_strong}; border-radius: 0; box-shadow: 0 18px 48px rgba(0, 0, 0, 0.52); }}\n\
         window.csd > decoration, window.solid-csd > decoration {{ border-radius: 0; }}\n\
         window.csd:backdrop, window.solid-csd:backdrop {{ border-color: {border}; box-shadow: 0 12px 36px rgba(0, 0, 0, 0.38); }}\n\
         headerbar, .titlebar {{ min-height: {header_height}px; padding: 0 5px; background-color: {surface}; background-image: none; color: {text}; border-bottom: 1px solid {border}; border-radius: 0; box-shadow: none; }}\n\
         headerbar .title {{ font-size: 12px; font-weight: 600; }}\n\
         headerbar image {{ -gtk-icon-size: 16px; }}\n\
         headerbar button {{ min-width: {header_control}px; min-height: {header_control}px; padding: 0 4px; margin: 0 1px; border-radius: 0; background-color: transparent; border-color: transparent; }}\n\
         headerbar windowcontrols button, headerbar .titlebutton {{ min-width: {header_control}px; min-height: {header_control}px; padding: 0; background-color: {raised}; border-color: {border}; }}\n\
         headerbar windowcontrols button image, headerbar windowcontrols button:hover image, headerbar windowcontrols button:active image {{ background-color: transparent; padding: 0; }}\n\
         headerbar:backdrop, .titlebar:backdrop {{ background-color: {canvas}; color: {muted}; }}\n\
         popover > contents, menu, .menu {{ background-color: {surface}; color: {text}; border: 1px solid {border}; border-radius: 0; box-shadow: 0 16px 42px rgba(0, 0, 0, 0.50); }}\n\
         entry, textview, treeview.view, listview, columnview {{ background-color: {surface}; color: {text}; }}\n\
         button {{ background-color: {raised}; background-image: none; color: {text}; border: 1px solid {border}; border-radius: 0; box-shadow: none; }}\n\
         button:hover {{ background-image: image(alpha(currentColor, 0.1)); border-color: {border_strong}; }}\n\
         button:checked, button:active {{ background-color: {accent_soft}; color: {text}; border-color: {accent}; box-shadow: inset 0 -2px {accent}; }}\n\
         .suggested-action, .suggested-action:hover, .suggested-action:active {{ background-color: {accent}; color: #17130e; border-color: transparent; }}\n\
         switch {{ min-width: 42px; min-height: 22px; border-radius: 12px; }}\n\
         switch slider {{ min-width: 20px; min-height: 20px; border-radius: 10px; }}\n\
         selection, *:selected {{ background-color: {accent_soft}; color: {text}; }}\n\
         scrollbar slider {{ background-color: {border_strong}; border-radius: 0; min-width: 8px; min-height: 8px; }}",
        canvas = CANVAS.css(),
        surface = SURFACE.css(),
        raised = SURFACE_RAISED.css(),
        text = TEXT.css(),
        muted = TEXT_MUTED.css(),
        border = BORDER.css(),
        border_strong = BORDER_STRONG.css(),
        accent = ACCENT.css(),
        accent_soft = ACCENT_SOFT.css(),
        header_height = APPLICATION_HEADER_HEIGHT,
        header_control = APPLICATION_HEADER_CONTROL,
    )
}

pub fn gtk_theme_stylesheet_for(appearance: Appearance) -> String {
    if appearance == Appearance::Dark {
        return gtk_theme_stylesheet();
    }
    let canvas = "#eef0eb";
    let surface = "#f8f8f4";
    let raised = "rgba(22, 47, 44, 0.055)";
    let text = "#1d2929";
    let muted = "#5f6967";
    let border = "rgba(36, 48, 47, 0.22)";
    let border_strong = "rgba(80, 96, 92, 0.68)";
    let accent = "#c77c1e";
    let accent_soft = "#efd6ae";
    format!(
        "@define-color theme_bg_color {canvas};\n\
         @define-color theme_fg_color {text};\n\
         @define-color window_bg_color {canvas};\n\
         @define-color window_fg_color {text};\n\
         @define-color view_bg_color {surface};\n\
         @define-color view_fg_color {text};\n\
         @define-color accent_bg_color {accent};\n\
         @define-color accent_fg_color #fffaf4;\n\
         * {{ border-radius: 0; }}\n\
         window, .background {{ background-color: {canvas}; color: {text}; }}\n\
         window.csd, window.solid-csd {{ border: 1px solid {border_strong}; border-radius: 0; box-shadow: 0 18px 48px rgba(13, 27, 26, 0.24); }}\n\
         window.csd > decoration, window.solid-csd > decoration {{ border-radius: 0; }}\n\
         window.csd:backdrop, window.solid-csd:backdrop {{ border-color: {border}; box-shadow: 0 12px 36px rgba(13, 27, 26, 0.17); }}\n\
         headerbar, .titlebar {{ min-height: {header_height}px; padding: 0 5px; background-color: {surface}; background-image: none; color: {text}; border-bottom: 1px solid {border}; border-radius: 0; box-shadow: none; }}\n\
         headerbar .title {{ font-size: 12px; font-weight: 600; }}\n\
         headerbar image {{ -gtk-icon-size: 16px; }}\n\
         headerbar button {{ min-width: {header_control}px; min-height: {header_control}px; padding: 0 4px; margin: 0 1px; border-radius: 0; background-color: transparent; border-color: transparent; }}\n\
         headerbar windowcontrols button, headerbar .titlebutton {{ min-width: {header_control}px; min-height: {header_control}px; padding: 0; background-color: {raised}; border-color: {border}; }}\n\
         headerbar windowcontrols button image, headerbar windowcontrols button:hover image, headerbar windowcontrols button:active image {{ background-color: transparent; padding: 0; }}\n\
         headerbar:backdrop, .titlebar:backdrop {{ background-color: {canvas}; color: {muted}; }}\n\
         popover > contents, menu, .menu {{ background-color: {surface}; color: {text}; border: 1px solid {border}; border-radius: 0; box-shadow: 0 16px 42px rgba(13, 27, 26, 0.22); }}\n\
         entry, textview, treeview.view, listview, columnview {{ background-color: {surface}; color: {text}; }}\n\
         button {{ background-color: {raised}; background-image: none; color: {text}; border: 1px solid {border}; border-radius: 0; box-shadow: none; }}\n\
         button:hover {{ background-image: image(alpha(currentColor, 0.1)); border-color: {border_strong}; }}\n\
         button:checked, button:active {{ background-color: {accent_soft}; color: {text}; border-color: {accent}; box-shadow: inset 0 -2px {accent}; }}\n\
         .suggested-action, .suggested-action:hover, .suggested-action:active {{ background-color: {accent}; color: #fffaf4; border-color: transparent; }}\n\
         switch {{ min-width: 42px; min-height: 22px; border-radius: 12px; }}\n\
         switch slider {{ min-width: 20px; min-height: 20px; border-radius: 10px; }}\n\
         selection, *:selected {{ background-color: {accent_soft}; color: {text}; }}\n\
         scrollbar slider {{ background-color: {border_strong}; border-radius: 0; min-width: 8px; min-height: 8px; }}",
        header_height = APPLICATION_HEADER_HEIGHT,
        header_control = APPLICATION_HEADER_CONTROL,
    )
}

/// Writes a theme folder for GTK 4 and GTK 3 programs.
pub fn write_gtk_theme(
    folder: &Path,
    appearance: Appearance,
    stylesheet: &str,
) -> std::io::Result<()> {
    let gtk4 = gtk4_theme_file(appearance, stylesheet);
    for (version, contents) in [("gtk-4.0", gtk4.as_str()), ("gtk-3.0", stylesheet)] {
        let directory = folder.join(version);
        std::fs::create_dir_all(&directory)?;
        std::fs::write(directory.join("gtk.css"), contents)?;
    }
    Ok(())
}

/// The gtk.css of a GTK 4 theme. libadwaita leaves out its own style when
/// GTK_THEME names a theme, so the theme brings that style for its programs and
/// gives it Outpost's colors. Other GTK 4 programs skip the two imports.
fn gtk4_theme_file(appearance: Appearance, stylesheet: &str) -> String {
    let defaults = match appearance {
        Appearance::Dark => "dark",
        Appearance::Light => "light",
    };
    format!(
        "@import url(\"resource:///org/gnome/Adwaita/styles/base.css\");\n\
         @import url(\"resource:///org/gnome/Adwaita/styles/defaults-{defaults}.css\");\n\
         @define-color headerbar_bg_color @view_bg_color;\n\
         @define-color headerbar_fg_color @window_fg_color;\n\
         @define-color headerbar_backdrop_color @window_bg_color;\n\
         @define-color sidebar_bg_color @view_bg_color;\n\
         @define-color sidebar_fg_color @window_fg_color;\n\
         @define-color sidebar_backdrop_color @window_bg_color;\n\
         @define-color secondary_sidebar_bg_color @view_bg_color;\n\
         @define-color secondary_sidebar_fg_color @window_fg_color;\n\
         @define-color secondary_sidebar_backdrop_color @window_bg_color;\n\
         @define-color card_fg_color @window_fg_color;\n\
         @define-color dialog_bg_color @view_bg_color;\n\
         @define-color dialog_fg_color @window_fg_color;\n\
         @define-color popover_bg_color @view_bg_color;\n\
         @define-color popover_fg_color @window_fg_color;\n\
         {stylesheet}"
    )
}

pub fn gtk_theme_stylesheet_for_customization(
    appearance: Appearance,
    theme: Theme,
    accent: Accent,
) -> String {
    customize_stylesheet(
        gtk_theme_stylesheet_for(appearance),
        appearance,
        theme,
        accent,
    )
}

pub fn gtk_theme_stylesheet_for_workspace(
    appearance: Appearance,
    theme: Theme,
    accent: Accent,
    tint: Option<WorkspaceTint>,
) -> String {
    let (theme, accent) = if tint.is_some() {
        (Theme::default(), Accent::default())
    } else {
        (theme, accent)
    };
    apply_workspace_tint(
        gtk_theme_stylesheet_for_customization(appearance, theme, accent),
        palette(theme, accent, appearance),
        workspace_palette(theme, accent, appearance, tint),
    )
}

/// User-priority GTK 4 adjustments for application widgets whose bundled
/// libadwaita styles intentionally take precedence over the selected theme.
/// These selectors apply the shared Outpost geometry to supported GTK clients,
/// including applications whose bundled styles otherwise restore rounded
/// controls and popovers. Shell panels use a separate stylesheet.
pub fn gtk_user_stylesheet() -> &'static str {
    "* { border-radius: 0; }\n\
     window.csd, window.solid-csd, window.csd > decoration, window.solid-csd > decoration, headerbar, .titlebar { border-radius: 0; }\n\
     headerbar { min-height: 36px; padding: 0 5px; }\n\
     headerbar windowhandle, headerbar windowhandle > box { min-height: 36px; padding: 0; margin: 0; }\n\
     headerbar windowtitle { min-height: 0; padding: 0; margin: 0; }\n\
     headerbar windowtitle > label.title { font-size: 12px; padding: 0; margin: 0; }\n\
     headerbar button { min-width: 26px; min-height: 26px; padding: 0 3px; margin: 0 1px; }\n\
     headerbar windowcontrols button { min-width: 26px; min-height: 26px; padding: 0; }\n\
     switch { min-width: 42px; min-height: 22px; border-radius: 12px; }\n\
     switch slider { min-width: 20px; min-height: 20px; border-radius: 10px; }\n"
}

/// Firefox owns its integrated tab/title bar instead of using GTK's
/// `WindowControls`. Keep those native controls aligned with the same Outpost
/// dimensions and states without adding compositor-side decorations.
/// Keep display density owned by Wayland. Explicit defaults also replace old
/// Outpost values saved in prefs.js when Firefox reads user.js on its next start.
pub const FIREFOX_DISPLAY_PREFERENCES: &str = "user_pref(\"layout.css.devPixelsPerPx\", \"-1.0\");\n\
     user_pref(\"browser.uidensity\", 0);\n";

pub fn firefox_chrome_stylesheet(appearance: Appearance) -> String {
    let (surface, raised, text, border, accent, accent_soft) = match appearance {
        Appearance::Dark => (
            SURFACE.css(),
            SURFACE_RAISED.css(),
            TEXT.css(),
            BORDER.css(),
            ACCENT.css(),
            ACCENT_SOFT.css(),
        ),
        Appearance::Light => (
            "#f8f8f4".to_owned(),
            "rgba(22, 47, 44, 0.055)".to_owned(),
            "#1d2929".to_owned(),
            "rgba(36, 48, 47, 0.22)".to_owned(),
            "#c77c1e".to_owned(),
            "#efd6ae".to_owned(),
        ),
    };
    format!(
        ":root {{ --outpost-title-surface: {surface}; --outpost-title-raised: {raised}; --outpost-title-text: {text}; --outpost-title-border: {border}; --outpost-title-accent: {accent}; --outpost-title-accent-soft: {accent_soft}; }}\n\
         .titlebar-buttonbox-container {{ align-self: stretch !important; margin-inline-end: 5px !important; }}\n\
         .titlebar-buttonbox {{ height: {header_height}px !important; }}\n\
         .titlebar-min, .titlebar-max, .titlebar-restore, .titlebar-close {{ display: flex !important; }}\n\
         :root:not([sizemode=\"maximized\"]) .titlebar-restore, :root[sizemode=\"maximized\"] .titlebar-max {{ display: none !important; }}\n\
         .titlebar-button {{ appearance: none !important; -moz-default-appearance: none !important; box-sizing: border-box !important; min-width: {control}px !important; width: {control}px !important; min-height: {control}px !important; height: {control}px !important; margin: {margin}px 1px !important; padding: 0 !important; border: 1px solid var(--outpost-title-border) !important; border-radius: 0 !important; background: var(--outpost-title-raised) !important; color: var(--outpost-title-text) !important; box-shadow: none !important; }}\n\
         .titlebar-button:hover {{ border-color: var(--outpost-title-accent) !important; background: var(--outpost-title-accent-soft) !important; }}\n\
         .titlebar-button:active {{ border-color: var(--outpost-title-accent) !important; background: var(--outpost-title-accent) !important; color: #17130e !important; }}\n\
         .titlebar-button > .toolbarbutton-icon {{ width: 16px !important; height: 16px !important; padding: 0 !important; border-radius: 0 !important; background-color: transparent !important; transition: none !important; }}\n",
        header_height = APPLICATION_HEADER_HEIGHT,
        control = APPLICATION_HEADER_CONTROL,
        margin = (APPLICATION_HEADER_HEIGHT - APPLICATION_HEADER_CONTROL) / 2,
    )
}

pub fn firefox_chrome_stylesheet_for_customization(
    appearance: Appearance,
    theme: Theme,
    accent: Accent,
) -> String {
    customize_stylesheet(
        firefox_chrome_stylesheet(appearance),
        appearance,
        theme,
        accent,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn background_sampling_is_shared_bounded_and_neutral_safe() {
        let fallback = WorkspaceTint(27, 91, 83);
        let mut samples = 0;
        let gray = sample_background_tint(
            3840,
            2160,
            |_, _| {
                samples += 1;
                Some([100, 100, 100, 255])
            },
            fallback,
        );
        assert!(samples <= 4096);
        assert_eq!(gray, WorkspaceTint(100, 100, 100));
        assert_eq!(
            sample_background_tint(4, 4, |_, _| Some([80, 140, 160, 255]), fallback),
            WorkspaceTint(80, 140, 160)
        );
        assert_eq!(
            sample_background_tint(4, 4, |_, _| Some([80, 140, 160, 0]), fallback),
            fallback
        );
    }

    #[test]
    fn running_window_highlight_uses_subtle_workspace_tint() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let tint = Some(WorkspaceTint(26, 135, 167));
            let colors = workspace_palette(Theme::default(), Accent::default(), appearance, tint);
            let css = shell_stylesheet_for_workspace(
                appearance,
                false,
                Theme::default(),
                Accent::default(),
                tint,
            );
            assert!(css.contains(&format!(
                "background: rgba({}, 0.12); box-shadow: none",
                colors.focus.rgb_css()
            )));
            assert!(css.contains("button.outpost-running-window.window-focused"));
            assert!(!css.contains("inset 0 0 10px 2px"));
        }
    }

    #[test]
    fn panels_fit_small_outputs_and_cap_large_outputs() {
        for output in [(640, 480), (800, 600), (1280, 800), (3840, 2160)] {
            for requested in [(1, 1), (1120, 780), (i32::MAX, i32::MAX)] {
                let (w, h) = panel_size(output, requested, false);
                assert!(w > 0 && w <= output.0 - RAIL_WIDTH - 48 && w <= PANEL_MAX_WIDTH);
                assert!(h > 0 && h <= output.1 - 48 && h <= PANEL_MAX_HEIGHT);
            }
        }
        assert_eq!(panel_size((3840, 2160), (1120, 780), false), (1120, 780));
        assert_eq!(panel_size((3840, 2160), (4000, 3000), false), (1440, 1000));
    }

    #[test]
    fn stylesheet_resolves_semantic_tokens() {
        let css = shell_stylesheet();
        assert!(css.contains(&SURFACE.css()));
        assert!(css.contains(&ACCENT.css()));
        assert!(!css.contains("var("));
    }

    #[test]
    fn settings_scrollbar_can_reach_the_panel_edge() {
        let css = shell_stylesheet();
        assert!(css.contains(
            ".outpost-panel-content.outpost-settings-panel { padding-right: 0; padding-bottom: 0;"
        ));
    }

    #[test]
    fn alert_styles_are_shared_and_keep_action_semantics_distinct() {
        let css = alert_stylesheet();
        assert!(css.contains(".outpost-alert-surface"));
        assert!(css.contains(".outpost-alert-action.destructive-action"));
        assert!(css.contains(".outpost-alert-action.suggested-action"));
        assert!(css.contains(&SURFACE.css()));
        assert!(css.contains(&ACCENT.css()));
    }

    #[test]
    fn rail_buttons_never_draw_focus_or_state_borders() {
        let css = shell_stylesheet();
        assert!(css.contains(".outpost-rail button:focus-visible"));
        assert!(css.contains("border: none; outline: none; box-shadow: none"));
        assert!(!css.contains("button:focus, checkbutton:focus"));
    }

    #[test]
    fn minimized_window_items_are_muted_but_remain_interactive() {
        let css = shell_stylesheet();
        assert!(css.contains("button.outpost-running-window.minimized { opacity: 0.46; }"));
        assert!(css.contains("button.outpost-running-window.minimized:hover { opacity: 0.72; }"));
    }

    #[test]
    fn accepted_architecture_dimensions_scale_to_qemu_output() {
        assert_eq!(RAIL_WIDTH, 56);
        assert_eq!(RAIL_WIDTH * 2, RAIL_MIN_WIDTH + RAIL_MAX_WIDTH);
        assert_eq!(saved_rail_width(96), Some(68));
        assert_eq!(saved_rail_width(62), Some(56));
        assert_eq!(saved_rail_width(47), Some(44));
        assert_eq!(saved_rail_width(53), Some(56));
        assert_eq!(saved_rail_width(67), Some(68));
        assert_eq!(saved_rail_width(44), Some(44));
        assert_eq!(saved_rail_width(43), None);
        assert_eq!(saved_rail_width(999), None);
        assert_eq!(CONTROL_TARGET, 44);
        assert_eq!(STATUS_CONTROL_TARGET, 28);
        assert_eq!(STATUS_ICON_SIZE, 20);
        assert_eq!(STATUS_CLUSTER_SPACING, 2);
        assert_eq!(PANEL_RAIL_GAP, SPACE_2);
        assert_eq!(PANEL_WIDTH + PANEL_PADDING * 2, 1192);
        assert_eq!(workflow_panel_height(800), 720);
        assert_eq!(workflow_panel_height(600), 540);
        assert_eq!(workflow_panel_height(1200), 1000);
    }

    #[test]
    fn status_controls_are_compact_centered_and_visually_distinct() {
        let css = shell_stylesheet();
        assert!(css.contains(
            ".outpost-rail button.outpost-status-button { min-width: 28px; min-height: 28px"
        ));
        assert!(css.contains(
            ".outpost-rail button.outpost-status-button image { -gtk-icon-size: 20px; }"
        ));
        assert!(css.contains(&format!(
            "padding: 0; margin: 0; color: {};",
            TEXT_MUTED.css()
        )));
        assert!(css.contains("popover.outpost-status-popover > contents"));
        assert!(css.contains(".outpost-status-surface { min-width: 316px"));
        assert!(css.contains(".outpost-status-title { color:"));
        assert!(css.contains("font-size: 14px; font-weight: 700;"));
        assert!(
            css.contains(".outpost-status-surface .outpost-panel-subtitle { font-size: 10px; }")
        );
        assert!(css.contains("font-size: 20px; font-weight: 650;"));
        assert!(css.contains(".outpost-clipboard-panel { min-width: 316px; }"));
        assert!(css.contains(".outpost-clipboard-entry { min-height: 44px"));
        assert!(css.contains(".outpost-status-secondary { min-height: 28px"));
        assert!(css.contains(".outpost-status-tray { min-width: 32px; padding: 2px 0"));
        assert!(css.contains("border: none; border-radius: 0; background: transparent"));
        assert!(css.contains("box-shadow: none"));
        assert!(css.contains(
            ".outpost-rail button.outpost-power-button { min-width: 40px; min-height: 40px"
        ));
        assert!(
            css.contains(
                "outpost-power-button { min-width: 40px; min-height: 40px; margin-top: 6px"
            )
        );
        assert!(css.contains("border-radius: 20px; background: rgba(255, 255, 255, 0.075)"));
    }

    #[test]
    fn date_card_has_distinct_hierarchy_without_a_border() {
        let dark = shell_stylesheet_for(Appearance::Dark);
        let light = shell_stylesheet_for(Appearance::Light);
        assert!(dark.contains(".outpost-date-day"));
        assert!(dark.contains(".outpost-date-time"));
        assert!(dark.contains("background: transparent; border: none"));
        assert!(light.contains("background: transparent; border: none"));
    }

    #[test]
    fn high_contrast_strengthens_boundaries_without_changing_geometry() {
        let standard = shell_stylesheet_for_accessibility(Appearance::Dark, false);
        let contrast = shell_stylesheet_for_accessibility(Appearance::Dark, true);
        assert!(!standard.contains("outline: 3px solid #ffc66b"));
        assert!(contrast.contains("outline: 3px solid #ffc66b"));
        assert!(contrast.contains("border-width: 2px"));
        assert!(contrast.starts_with(&standard));
    }

    #[test]
    fn settings_dropdowns_overlay_content_and_test_action_stays_secondary() {
        let dark = shell_stylesheet_for(Appearance::Dark);
        let light = shell_stylesheet_for(Appearance::Light);
        assert!(dark.contains("popover.outpost-setting-popover > contents"));
        assert!(dark.contains("menubutton.outpost-setting-dropdown > button"));
        assert!(dark.contains(
            "button.outpost-test-action { min-width: 164px; min-height: 40px; padding: 0 18px"
        ));
        assert!(!dark.contains(".outpost-dropdown-options { margin-bottom:"));
        assert!(light.contains("button.outpost-test-action { background: rgba(22, 47, 44, 0.055)"));
    }

    #[test]
    fn workspace_wallpaper_remains_visible_beneath_translucent_shell_surfaces() {
        let css = shell_stylesheet();
        assert!(css.contains(".outpost-empty { background: transparent; }"));
        assert!(css.contains(&RAIL.css()));
        assert!(css.contains(&SURFACE.css()));
    }

    #[test]
    fn centered_shell_panels_hide_the_native_popover_arrow() {
        let dark = shell_stylesheet_for(Appearance::Dark);
        let light = shell_stylesheet_for(Appearance::Light);
        assert!(dark.contains(
            "popover.outpost-panel > arrow { opacity: 0; min-width: 0; min-height: 0; border: none; }"
        ));
        assert!(dark.contains("@define-color outpost_panel_surface #181f21"));
        assert!(dark.contains("@define-color outpost_panel_border rgba(255, 255, 255, 0.17)"));
        assert!(light.contains("@define-color outpost_panel_surface #f1f2ed"));
        assert!(light.contains("@define-color outpost_panel_border rgba(36, 48, 47, 0.24)"));
    }

    #[test]
    fn shell_panels_use_clean_rounded_edges_without_boxy_shadows() {
        let dark = shell_stylesheet_for(Appearance::Dark);
        let light = shell_stylesheet_for(Appearance::Light);
        assert!(dark.contains(".outpost-panel-surface"));
        assert!(light.contains(".outpost-panel-surface"));
        assert!(dark.contains("border-radius: 15px"));
        assert!(dark.contains(
            "popover.outpost-panel > contents { background: transparent; border: none; border-radius: 0; padding: 0; box-shadow: none; }"
        ));
        assert!(light.contains(
            ".outpost-panel-surface { background-color: @outpost_panel_surface; border-color: @outpost_panel_border; }"
        ));
        assert!(!dark.contains("0 18px 50px rgba(0, 0, 0, 0.48)"));
        assert!(!light.contains("0 18px 50px rgba(13, 27, 26, 0.24)"));
    }

    #[test]
    fn gtk_theme_uses_the_same_mineral_tokens_and_dark_window_chrome() {
        let css = gtk_theme_stylesheet();
        assert!(css.contains(&CANVAS.css()));
        assert!(css.contains(&SURFACE.css()));
        assert!(css.contains(&BORDER_STRONG.css()));
        assert!(css.contains("window.csd"));
        assert!(css.contains("headerbar"));
        assert!(css.contains("min-height: 36px"));
        assert!(css.contains("headerbar windowcontrols button"));
        assert!(css.contains("accent_bg_color"));
    }

    #[test]
    fn gtk4_theme_file_brings_the_libadwaita_style_in_outpost_colors() {
        for (appearance, defaults) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            let stylesheet = gtk_theme_stylesheet_for(appearance);
            let file = gtk4_theme_file(appearance, &stylesheet);
            // GTK ignores an import after the first rule.
            let mut lines = file.lines();
            for name in ["base", &format!("defaults-{defaults}")] {
                assert_eq!(
                    lines.next().unwrap(),
                    format!("@import url(\"resource:///org/gnome/Adwaita/styles/{name}.css\");")
                );
            }
            assert!(file.ends_with(&stylesheet));
            assert!(!stylesheet.contains("@import"));
            assert!(
                stylesheet.contains("background-color: transparent; border-color: transparent;")
            );
            // A chosen button next to the one under the pointer.
            assert_eq!(stylesheet.matches("box-shadow: inset 0 -2px").count(), 1);
            let hovered = stylesheet.split("\nbutton:hover {").nth(1).unwrap();
            assert!(!hovered.lines().next().unwrap().contains("accent"));
        }
    }

    #[test]
    fn gtk_user_stylesheet_gives_supported_gtk_headers_one_compact_height() {
        let css = gtk_user_stylesheet();
        assert!(css.contains("headerbar { min-height: 36px"));
        assert!(css.contains("min-height: 36px"));
        assert!(css.contains("min-height: 26px"));
        assert!(css.contains("windowtitle > label.title"));
        assert!(!css.contains("Firefox"));
        assert!(!css.contains("outpost-rail"));
    }

    #[test]
    fn firefox_chrome_matches_shared_window_control_geometry() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let css = firefox_chrome_stylesheet(appearance);
            assert!(css.contains(".titlebar-buttonbox { height: 36px"));
            assert!(css.contains("margin-inline-end: 5px"));
            assert!(css.contains("min-width: 26px"));
            assert!(css.contains("min-height: 26px"));
            assert!(css.contains("border-radius: 0"));
            assert!(
                css.contains(".titlebar-min, .titlebar-max, .titlebar-restore, .titlebar-close")
            );
            assert!(css.contains(":root[sizemode=\"maximized\"] .titlebar-max"));
            assert!(css.contains(".titlebar-button:hover"));
            assert!(css.contains(".titlebar-button:active"));
            assert!(css.contains(
                ".titlebar-button > .toolbarbutton-icon { width: 16px !important; height: 16px !important; padding: 0 !important; border-radius: 0 !important; background-color: transparent !important"
            ));
        }
    }

    #[test]
    fn file_dragging_exposes_source_preview_and_destination_feedback() {
        let css = shell_stylesheet_for(Appearance::Dark);
        assert!(css.contains(".outpost-file-drag-preview.lifted"));
        assert!(css.contains(".outpost-file-drag-action"));
        assert!(css.contains("transform: scale(0.96)"));
        assert!(css.contains(".outpost-file-row.dragging { opacity: 0.48"));
        assert!(css.contains(".outpost-file-row.drop-target"));
        assert!(css.contains(".outpost-place-row.drop-target"));
        assert!(css.contains("box-shadow: inset 2px 0 rgba(247, 175, 71, 0.92)"));
        assert!(css.contains(".outpost-files-bookmarks.drop-target"));
        assert!(css.contains("button.file-drop-target"));
        assert!(css.contains("button.file-drop-unavailable"));
        assert!(css.contains(".outpost-application-favorites"));
    }

    #[test]
    fn file_manager_controls_and_type_share_compact_readable_geometry() {
        let css = shell_stylesheet_for(Appearance::Dark);
        assert!(css.contains("button.outpost-files-navigation image { -gtk-icon-size: 16px; }"));
        assert!(css.contains(".outpost-files-search { min-height: 24px; padding: 0 7px; border: 1px solid transparent; border-radius: 6px; font-size: 13px; }"));
        assert!(css.contains("columnview.outpost-files-column-view"));
        assert!(css.contains(".outpost-file-name { font-size: 13px;"));
        assert!(css.contains(".outpost-file-detail { color: #b9b2aa; font-size: 12px; }"));
    }

    #[test]
    fn applications_have_a_distinct_quick_launch_hierarchy() {
        let css = shell_stylesheet_for(Appearance::Dark);
        assert!(css.contains(".outpost-application-results { margin-top: 12px; }"));
        assert!(css.contains(".outpost-application-favorites-section { margin-top: 0; }"));
        assert!(css.contains(".outpost-application-favorites-section"));
        assert!(css.contains("button.outpost-application-card:hover"));
        assert!(css.contains(".outpost-applications-panel .outpost-tab.active"));
    }

    #[test]
    fn supported_gtk_clients_use_square_corners_with_rounded_switches() {
        for css in [
            gtk_theme_stylesheet_for(Appearance::Dark),
            gtk_theme_stylesheet_for(Appearance::Light),
        ] {
            assert!(css.contains("* { border-radius: 0; }"));
            assert!(css.contains("window.csd, window.solid-csd { border: 1px solid"));
            assert!(css.contains(
                "window.csd > decoration, window.solid-csd > decoration { border-radius: 0; }"
            ));
            assert!(css.contains("headerbar, .titlebar {"));
            assert!(css.contains("border-radius: 0"));
            assert!(css.contains("button { background-color:"));
            assert!(
                css.contains("switch { min-width: 42px; min-height: 22px; border-radius: 12px; }")
            );
            assert!(css.contains(
                "switch slider { min-width: 20px; min-height: 20px; border-radius: 10px; }"
            ));
        }

        let user = gtk_user_stylesheet();
        assert!(user.starts_with("* { border-radius: 0; }"));
        assert!(user.contains("window.csd > decoration"));
        assert!(user.contains("headerbar, .titlebar { border-radius: 0; }"));
        assert!(
            user.contains("switch { min-width: 42px; min-height: 22px; border-radius: 12px; }")
        );
        assert!(
            user.contains(
                "switch slider { min-width: 20px; min-height: 20px; border-radius: 10px; }"
            )
        );
    }

    #[test]
    fn light_appearance_has_distinct_shell_and_gtk_palettes() {
        let shell = shell_stylesheet_for(Appearance::Light);
        let gtk = gtk_theme_stylesheet_for(Appearance::Light);
        assert!(shell.contains("#f1f2ed"));
        assert!(gtk.contains("#eef0eb"));
        assert!(gtk.contains("window.csd"));
        assert_eq!(gtk_theme_name(Appearance::Light), "Outpost-Light");
        assert_ne!(shell, shell_stylesheet_for(Appearance::Dark));
    }

    #[test]
    fn named_themes_and_accents_have_stable_round_trip_ids() {
        for theme in Theme::ALL {
            assert_eq!(Theme::parse(theme.id()), Some(theme));
            assert!(!theme.name().is_empty());
        }
        assert_eq!(Theme::parse("unknown"), None);
        for accent in Accent::ALL {
            assert_eq!(Accent::parse(accent.id()), Some(accent));
            assert!(!accent.name().is_empty());
        }
        assert_eq!(Accent::parse("unknown"), None);
    }

    #[test]
    fn background_catalog_and_import_names_are_bounded() {
        assert_eq!(BACKGROUNDS.len(), 25);
        assert_eq!(background("basin-grid"), None);
        for item in BACKGROUNDS {
            assert_eq!(background(item.id), Some(item));
        }
        assert!(valid_imported_background_name("background-deadbeef.png"));
        assert!(!valid_imported_background_name("../background.png"));
        assert!(!valid_imported_background_name("Background.JPG"));
        let automatic = BACKGROUNDS
            .iter()
            .filter(|background| background.default_eligible)
            .map(|background| background.id)
            .collect::<Vec<_>>();
        assert_eq!(
            automatic,
            [
                "frontier-signal",
                "canyon-relay",
                "moonlit-homestead",
                "dustline-depot",
                "stormwatch-mesa",
                "frostline-station",
                "icebound-beacon",
                "orbital-frontier",
                "red-planet-relay",
                "storm-coast-array",
                "violet-solar-ranch",
                "copperline-convoy",
                "horizon-beacon",
                "last-light-porch",
                "skybridge-crossing",
                "nomad-trail",
            ]
        );
    }

    #[test]
    fn automatic_workspace_palette_ignores_legacy_manual_colors() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let tint = Some(WorkspaceTint(70, 120, 170));
            let expected = workspace_palette(Theme::default(), Accent::default(), appearance, tint);
            for theme in Theme::ALL {
                for accent in Accent::ALL {
                    assert_eq!(workspace_palette(theme, accent, appearance, tint), expected);
                }
            }
            assert_ne!(
                expected,
                workspace_palette(
                    Theme::default(),
                    Accent::default(),
                    appearance,
                    Some(WorkspaceTint(170, 100, 45))
                )
            );
        }
    }

    #[test]
    fn text_on_a_selected_control_is_readable_in_every_theme() {
        fn luminance(rgb: [f64; 3]) -> f64 {
            let [r, g, b] = rgb.map(|part| {
                let part = part / 255.;
                if part <= 0.040_45 {
                    part / 12.92
                } else {
                    ((part + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        let rgb = |c: Color| [f64::from(c.0), f64::from(c.1), f64::from(c.2)];
        for appearance in [Appearance::Dark, Appearance::Light] {
            for theme in Theme::ALL {
                for accent in Accent::ALL {
                    let colors = palette(theme, accent, appearance);
                    let (soft, under) = (rgb(colors.accent_soft), rgb(colors.surface));
                    let alpha = f64::from(colors.accent_soft.3) / 255.;
                    let fill: [f64; 3] =
                        std::array::from_fn(|i| soft[i] * alpha + under[i] * (1. - alpha));
                    let (a, b) = (luminance(rgb(colors.text)), luminance(fill));
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(
                        contrast >= 4.5,
                        "{appearance:?} {} {}: {contrast:.1}",
                        theme.name(),
                        accent.name()
                    );
                }
            }
        }
    }

    #[test]
    fn workspace_tints_are_bounded_dark_and_derive_a_contrasting_signal() {
        assert_eq!(
            WorkspaceTint::parse("203,83,24"),
            Some(WorkspaceTint(203, 83, 24))
        );
        assert_eq!(WorkspaceTint::parse("203,83"), None);
        assert_eq!(WorkspaceTint::parse("203,83,24,1"), None);
        assert_eq!(WorkspaceTint(203, 83, 24).label(), "203,83,24");

        let base = palette(Theme::Horizon, Accent::Teal, Appearance::Dark);
        let ember = workspace_palette(
            Theme::Horizon,
            Accent::Teal,
            Appearance::Dark,
            Some(WorkspaceTint(203, 83, 24)),
        );
        assert!(ember.canvas.0 > ember.canvas.1);
        assert!(ember.canvas.1 >= ember.canvas.2);
        assert!(ember.surface.0 <= 32);
        assert_ne!(ember.accent, base.accent);
        assert_eq!(ember.focus, ember.accent);
        assert_eq!(ember.accent_soft.0, ember.accent.0);
        assert_eq!(ember.accent_soft.1, ember.accent.1);
        assert_eq!(ember.accent_soft.2, ember.accent.2);
        assert_eq!(ember.accent_soft.3, 58);
        assert!(ember.accent.0 > ember.accent.1);
        assert!(ember.accent.1 > ember.accent.2);
        assert!(ember.accent.2 >= 150);

        let shell = shell_stylesheet_for_workspace(
            Appearance::Dark,
            false,
            Theme::Horizon,
            Accent::Teal,
            Some(WorkspaceTint(203, 83, 24)),
        );
        let gtk = gtk_theme_stylesheet_for_workspace(
            Appearance::Dark,
            Theme::Horizon,
            Accent::Teal,
            Some(WorkspaceTint(203, 83, 24)),
        );
        assert!(shell.contains(&ember.rail.css()));
        assert!(shell.contains(&ember.surface.css()));
        assert!(shell.contains(&ember.accent.css()));
        assert!(gtk.contains(&ember.canvas.css()));
        assert!(gtk.contains(&ember.surface.css()));
        assert!(gtk.contains(&ember.accent.css()));
    }

    #[test]
    fn files_inner_view_and_selection_follow_workspace_palette() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for theme in Theme::ALL {
                for tint in [None, Some(WorkspaceTint(70, 130, 165))] {
                    let colors = workspace_palette(theme, Accent::Teal, appearance, tint);
                    let css = shell_stylesheet_for_workspace(
                        appearance,
                        false,
                        theme,
                        Accent::Teal,
                        tint,
                    );
                    assert!(css.contains(&format!(
                        "columnview.outpost-files-column-view listview {{ background: {}; color: {}; }}",
                        colors.surface.css(), colors.text.css(),
                    )));
                    assert!(css.contains(&format!(
                        ".outpost-files-panel button.outpost-place-row.active {{ background: {}; color: {}; }}",
                        colors.accent_soft.css(), colors.accent.css(),
                    )));
                    assert!(css.contains(&format!(
                        "entry.outpost-search selection {{ background: {}; color: {}; }}",
                        colors.accent_soft.css(),
                        colors.text.css(),
                    )));
                }
            }
        }
    }

    #[test]
    fn generated_gtk_theme_names_round_trip_every_customization() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for theme in Theme::ALL {
                for accent in Accent::ALL {
                    let name = gtk_theme_name_for(appearance, theme, accent);
                    assert_eq!(
                        parse_gtk_theme_name(&name),
                        Some((appearance, theme, accent)),
                        "failed to round trip {name}"
                    );
                }
            }
        }
        assert_eq!(parse_gtk_theme_name("Adwaita"), None);
        assert_eq!(parse_gtk_theme_name("Outpost-Unknown-Amber"), None);
    }

    #[test]
    fn horizon_amber_customization_is_byte_identical_to_the_existing_default() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            assert_eq!(
                shell_stylesheet_for_customization(
                    appearance,
                    false,
                    Theme::Horizon,
                    Accent::Amber,
                ),
                shell_stylesheet_for(appearance)
            );
            assert_eq!(
                gtk_theme_stylesheet_for_customization(appearance, Theme::Horizon, Accent::Amber,),
                gtk_theme_stylesheet_for(appearance)
            );
        }
    }

    #[test]
    fn every_theme_and_accent_recolors_the_shared_stylesheets() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for theme in Theme::ALL {
                for accent in Accent::ALL {
                    let selected = palette(theme, accent, appearance);
                    let shell =
                        shell_stylesheet_for_customization(appearance, false, theme, accent);
                    let gtk = gtk_theme_stylesheet_for_customization(appearance, theme, accent);
                    let firefox =
                        firefox_chrome_stylesheet_for_customization(appearance, theme, accent);
                    for (surface, css) in [("shell", &shell), ("gtk", &gtk), ("firefox", &firefox)]
                    {
                        assert!(
                            css.contains(&selected.accent.css()),
                            "{surface} omitted {} / {} / {:?}",
                            theme.id(),
                            accent.id(),
                            appearance
                        );
                    }
                    if theme != Theme::Horizon || accent != Accent::Amber {
                        assert!(shell.contains(&selected.surface.css()));
                        assert!(gtk.contains(&selected.canvas.css()));
                    }
                }
            }
        }
    }

    #[test]
    fn light_appearance_recolors_controls_and_keeps_overview_icons_pale() {
        let light = shell_stylesheet_for(Appearance::Light);
        for rule in [
            "\nbutton { background: rgba(22, 47, 44, 0.055); background-image: none; color: #1d2929;",
            "\nbutton:disabled { opacity: 0.45; }",
            "\nentry, spinbutton { background: rgba(255, 255, 255, 0.72); background-image: none; color: #1d2929;",
            "\npopover > contents, popover > arrow { background: #f4f5f0; color: #1d2929;",
            "\nswitch slider { background: #1d2929;",
            "\nscrollbar slider { background: #5f6967;",
            "\ncalendar, .outpost-status-surface calendar { background: transparent; color: #24302f;",
            "\nscale > marks, scale > marks > mark > label { color: #5f6967;",
        ] {
            assert!(light.contains(rule), "missing light rule {rule}");
        }
        let dialog = light
            .lines()
            .find(|line| line.contains("window.filechooser headerbar, filechooser,"))
            .expect("the file dialog has rules");
        let colors = palette(Theme::default(), Accent::default(), Appearance::Light);
        assert!(dialog.contains(&format!("color: {}", colors.text.css())));
        let customized = shell_stylesheet_for_customization(
            Appearance::Light,
            false,
            Theme::Aurora,
            Accent::Amber,
        );
        for sheet in [light, customized] {
            let (_, icons) = sheet
                .split_once("button.outpost-overview-status-button {")
                .unwrap();
            assert!(icons.split('}').next().unwrap().contains("color: #ffffff;"));
        }
    }

    #[test]
    fn appearance_variants_do_not_override_widget_geometry() {
        let dark_shell = shell_stylesheet_for(Appearance::Dark);
        let light_shell = shell_stylesheet_for(Appearance::Light);
        // Both appearances append shared rules after their palette overrides.
        // A byte offset from the dark sheet cannot identify light-only rules.
        let geometry = |css: &str| {
            let mut declarations = Vec::new();
            for block in css.split('}') {
                let Some((selector, body)) = block.split_once('{') else {
                    continue;
                };
                let selector = selector.rsplit(';').next().unwrap().trim();
                for declaration in body.split(';') {
                    let Some((property, value)) = declaration.split_once(':') else {
                        continue;
                    };
                    let property = property.trim();
                    if matches!(
                        property,
                        "min-width" | "min-height" | "font-size" | "border-radius"
                    ) || property.starts_with("padding")
                        || property.starts_with("margin")
                    {
                        declarations.push((
                            selector.to_owned(),
                            property.to_owned(),
                            value.trim().to_owned(),
                        ));
                    }
                }
            }
            declarations
        };
        assert_eq!(
            geometry(&dark_shell),
            geometry(&light_shell),
            "appearance changed shell geometry"
        );
        // Prove that an extra geometry override is detected, even after the
        // common suffix, rather than accepting equal property counts.
        assert_ne!(
            geometry(&dark_shell),
            geometry(&(light_shell.clone() + "button { min-width: 999px; }"))
        );

        let dark_gtk = gtk_theme_stylesheet_for(Appearance::Dark);
        let light_gtk = gtk_theme_stylesheet_for(Appearance::Light);
        for property in ["min-width:", "min-height:", "padding:", "margin:"] {
            assert_eq!(
                dark_gtk.matches(property).count(),
                light_gtk.matches(property).count(),
                "GTK appearance variants disagree on {property}"
            );
        }
    }

    #[test]
    fn runtime_paths_follow_the_authenticated_session_directory() {
        assert_eq!(
            runtime_dir_from(Some(OsString::from("/run/user/2407"))),
            PathBuf::from("/run/user/2407")
        );
        assert_eq!(runtime_dir_from(None), PathBuf::from("/run/user/1000"));
    }
}
