//! Only the authenticated Global Settings shell may stage or keep modes.
use super::*;
use outpost_platform::monitors::{Screen, normalize};

#[derive(Default)]
pub(super) struct DisplaySettings {
    confirmed: Option<Vec<Screen>>,
    legacy_scale: Option<u16>,
    unified: bool,
    trial: Option<Trial>,
    error: Option<String>,
    pub(super) restoring: bool,
}
struct Trial {
    layout: Vec<Screen>,
    applied: bool,
    deadline: Instant,
}

fn path() -> PathBuf {
    preferences_path().with_file_name("monitors.conf")
}
fn parse_layout<'a>(items: impl Iterator<Item = &'a str>) -> Result<Vec<Screen>, String> {
    let mut screens = items
        .map(Screen::parse)
        .collect::<Option<Vec<_>>>()
        .ok_or("Invalid monitor settings.")?;
    normalize(&mut screens)?;
    Ok(screens)
}
pub(super) fn mode_key(mode: &control::Mode) -> (u16, u16, u32) {
    let (w, h) = mode.size();
    (w, h, mode.vrefresh())
}
pub(super) fn rotation(tile: displays::Tile) -> u16 {
    match tile.transform() {
        Transform::_90 => 90,
        Transform::_180 => 180,
        Transform::_270 => 270,
        _ => 0,
    }
}

fn read_layout(file: &Path) -> Option<(bool, Vec<Screen>)> {
    if file == path() {
        let config = outpost_platform::config::read(&preferences_path(), false).ok()?;
        let effective = config.effective(&outpost_platform::config::system().ok()?);
        if let Some(value) = effective.values.get("overview.settings.displays") {
            let screens = outpost_platform::config::display_screens(value).ok()?;
            return (!screens.is_empty()).then_some((true, screens));
        }
        if config
            .state
            .iter()
            .any(|s| s == "display-layout-migrated=yes")
        {
            return None;
        }
    }
    use std::os::unix::fs::OpenOptionsExt;
    const LIMIT: u64 = 16 * 1024;
    let input = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(file)
        .ok()?;
    if !input.metadata().ok()?.is_file() {
        return None;
    }
    let mut saved = String::new();
    input.take(LIMIT + 1).read_to_string(&mut saved).ok()?;
    if saved.len() > LIMIT as usize {
        return None;
    }
    let (unified, layout) = saved
        .strip_prefix("scale-version=2\n")
        .map_or((false, saved.as_str()), |s| (true, s));
    parse_layout(layout.split_whitespace())
        .ok()
        .map(|s| (unified, s))
}

fn save_layout(file: &Path, screens: &[Screen]) -> io::Result<()> {
    if file == path() {
        if outpost_platform::config::system()?
            .values
            .contains_key("overview.settings.displays")
        {
            return Ok(());
        }
        return outpost_platform::config::edit(&preferences_path(), false, |doc| {
            doc.values.insert(
                "overview.settings.displays".into(),
                outpost_platform::config::display_value(screens),
            );
            if !doc.state.iter().any(|s| s == "display-layout-migrated=yes") {
                doc.state.push("display-layout-migrated=yes".into());
            }
            Ok(())
        });
    }
    let contents = format!(
        "scale-version=2\n{}",
        screens
            .iter()
            .map(Screen::encode)
            .collect::<Vec<_>>()
            .join("\n")
    );
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let saved = out
        .write_all(contents.as_bytes())
        .and_then(|_| fs::rename(&tmp, file));
    if saved.is_err() {
        let _ = fs::remove_file(tmp);
    }
    saved
}
impl DisplaySettings {
    pub(super) fn load(greeter: bool, preferences: &Preferences) -> Self {
        if greeter {
            return Self::default();
        }
        Self::from_saved(read_layout(&path()), preferences)
    }
    fn from_saved(saved: Option<(bool, Vec<Screen>)>, preferences: &Preferences) -> Self {
        let unified = saved.as_ref().is_some_and(|s| s.0);
        let legacy_scale = (!unified)
            .then(|| {
                preferences
                    .zoom_output
                    .filter(|&(w, h)| w > 0 && h > 0)
                    .map(|_| preferences.zoom_percent)
            })
            .flatten()
            .or_else(|| {
                (!unified)
                    .then(|| {
                        saved.as_ref().map(|(_, s)| {
                            let (w, h) = s[0].extent();
                            automatic_zoom_for_resolution(w, h)
                        })
                    })
                    .flatten()
            });
        let confirmed = saved
            .map(|(_, screens)| {
                legacy_scale.map_or_else(
                    || screens.clone(),
                    |scale| {
                        outpost_platform::monitors::merge_legacy_scale(&screens, scale)
                            .unwrap_or_else(|error| {
                                tracing::warn!(
                                    error,
                                    "using the system layout while migrating display scales"
                                );
                                Vec::new()
                            })
                    },
                )
            })
            .filter(|s| !s.is_empty());
        Self {
            confirmed,
            legacy_scale,
            unified,
            ..Self::default()
        }
    }
    pub(super) fn legacy_scale(&self) -> Option<u16> {
        self.legacy_scale
    }
    pub(super) fn save_current(&mut self, output: &DirectOutput) -> io::Result<()> {
        if self.unified || output.heads.is_empty() {
            return Ok(());
        }
        let screens = output
            .heads
            .iter()
            .map(|head| Screen {
                name: head.name.clone(),
                mode: mode_key(&head.mode),
                rotation: rotation(head.tile),
                zoom: head.tile.zoom,
                x: head.tile.area.loc.x,
                y: head.tile.area.loc.y,
            })
            .collect::<Vec<_>>();
        let screens = self.confirmed.clone().unwrap_or(screens);
        save_layout(&path(), &screens)?;
        self.confirmed = Some(screens);
        self.legacy_scale = None;
        self.unified = true;
        Ok(())
    }
    fn expire(&mut self, now: Instant, visible: bool) -> bool {
        let expired = self
            .trial
            .as_ref()
            .is_some_and(|t| now >= t.deadline || !visible);
        if expired {
            self.cancel_trial();
        }
        expired
    }
    fn check_trial_links(&mut self, failed: Option<&str>) -> Result<(), String> {
        if let Some(name) = failed {
            self.cancel_trial();
            let error = format!("{name} DRM link-status BAD during display trial");
            self.error = Some(error.clone());
            return Err(error);
        }
        Ok(())
    }
    fn cancel_trial(&mut self) {
        self.restoring |= self.trial.take().is_some_and(|t| t.applied);
    }
    pub(super) fn selected(&self) -> Option<&[Screen]> {
        self.trial
            .as_ref()
            .map(|t| t.layout.as_slice())
            .or(self.confirmed.as_deref())
    }
}
impl State {
    pub(super) fn configured_screens(&self) -> Option<&[Screen]> {
        self.display_settings.selected()
    }
    pub(super) fn trial_active(&self) -> bool {
        self.display_settings.trial.is_some()
    }
    pub(super) fn expire_display_trial(&mut self, now: Instant) {
        if self.trial_active()
            && self.display_settings.expire(
                now,
                self.session_lock.is_none() && self.global_settings_visible(),
            )
        {
            self.next_probe = now;
        }
    }
    pub(super) fn finish_display_probe(&mut self, error: Option<String>) {
        if let Some(t) = self.display_settings.trial.as_mut() {
            if self.disconnected || error.is_some() {
                self.display_settings.cancel_trial();
                self.display_settings.error =
                    Some(error.unwrap_or_else(|| "Displays disconnected.".into()));
                self.next_probe = Instant::now();
            } else if !t.applied {
                t.applied = true;
                t.deadline = Instant::now() + Duration::from_secs(20);
            }
        }
    }
    fn inventory(&self) -> Result<String, String> {
        let mut result = String::from("__response__ok\n");
        for head in &self.output.heads {
            let c = self
                .output
                .device
                .as_ref()
                .ok_or("Physical display unavailable")?
                .get_connector(head.connector, false)
                .map_err(|e| e.to_string())?;
            let screen = Screen {
                name: head.name.clone(),
                mode: mode_key(&head.mode),
                rotation: rotation(head.tile),
                zoom: head.tile.zoom,
                x: head.tile.area.loc.x,
                y: head.tile.area.loc.y,
            };
            result.push_str(&screen.encode());
            let mut modes = std::collections::BTreeSet::new();
            for mode in c.modes() {
                let (w, h, hz) = mode_key(mode);
                if hz > 0 && modes.insert((w, h, hz)) {
                    result.push_str(&format!(" {w},{h},{hz}"));
                }
            }
            result.push('\n');
        }
        Ok(result)
    }
    pub(super) fn monitor_command(&mut self, args: &[&str]) -> Result<(), String> {
        if self.greeter_mode || self.session_lock.is_some() {
            return Err("Unlock the desktop first.".into());
        }
        self.expire_display_trial(Instant::now());
        match args {
            ["list"] => Err(self.inventory()?),
            ["status"] => {
                if let Some(error) = self.display_settings.error.take() {
                    return Err(error);
                }
                let status = match &self.display_settings.trial {
                    Some(t) if t.applied => format!(
                        "confirm {}",
                        t.deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs()
                            + 1
                    ),
                    Some(_) => "pending".into(),
                    None => "idle".into(),
                };
                Err(format!("__response__ok\n{status}\n"))
            }
            ["test", items @ ..] if self.global_settings_visible() && !self.trial_active() => {
                let layout = parse_layout(items.iter().copied())?;
                if layout.len() != self.output.heads.len() {
                    return Err("Displays changed. Refresh and try again.".into());
                }
                for head in &self.output.heads {
                    let item = layout
                        .iter()
                        .find(|s| s.name == head.name)
                        .ok_or("Unknown display.")?;
                    let c = self
                        .output
                        .device
                        .as_ref()
                        .ok_or("Physical display unavailable")?
                        .get_connector(head.connector, false)
                        .map_err(|e| e.to_string())?;
                    if !c.modes().iter().any(|m| mode_key(m) == item.mode) {
                        return Err("Unsupported display mode.".into());
                    }
                }
                self.display_settings.error = None;
                self.display_settings.trial = Some(Trial {
                    layout,
                    applied: false,
                    deadline: Instant::now() + Duration::from_secs(15),
                });
                self.next_probe = Instant::now();
                Ok(())
            }
            ["keep"] if self.global_settings_visible() => {
                // Training can fail between applying the mode and the next poll.
                let failed = self
                    .output
                    .heads
                    .iter()
                    .find(|h| {
                        self.output
                            .device
                            .as_ref()
                            .is_some_and(|device| h.link_bad(device) == Some(true))
                    })
                    .map(|h| h.name.as_str());
                if let Err(error) = self.display_settings.check_trial_links(failed) {
                    self.next_probe = Instant::now();
                    return Err(error);
                }
                let t = self
                    .display_settings
                    .trial
                    .as_ref()
                    .filter(|t| t.applied && Instant::now() < t.deadline)
                    .ok_or("Display test expired.")?;
                save_layout(&path(), &t.layout).map_err(|e| e.to_string())?;
                self.display_settings.confirmed = Some(t.layout.clone());
                self.display_settings.trial = None;
                self.display_settings.legacy_scale = None;
                self.display_settings.unified = true;
                self.persist_preferences();
                Ok(())
            }
            ["revert"] => {
                self.display_settings.cancel_trial();
                self.next_probe = Instant::now();
                Ok(())
            }
            _ => Err("Open Display in Global Settings and refresh the display list.".into()),
        }
    }
}

#[test]
fn expired_or_hidden_trial_restores_the_last_confirmed_layout() {
    let saved = parse_layout(["DP-1,3840,2160,30,270,100,0,0"].into_iter()).unwrap();
    let now = Instant::now();
    for visible in [true, false] {
        let mut settings = DisplaySettings {
            confirmed: Some(saved.clone()),
            legacy_scale: None,
            unified: true,
            trial: Some(Trial {
                layout: parse_layout(["DP-1,1920,1080,60,0,100,0,0"].into_iter()).unwrap(),
                deadline: now + Duration::from_secs(20),
                applied: true,
            }),
            error: None,
            restoring: false,
        };
        assert!(!settings.expire(now, true));
        assert_ne!(settings.selected(), Some(saved.as_slice()));
        assert!(settings.expire(
            if visible {
                now + Duration::from_secs(20)
            } else {
                now
            },
            visible
        ));
        assert!(settings.restoring);
        assert_eq!(settings.selected(), Some(saved.as_slice()));
    }
}

#[test]
fn keep_rechecks_link_before_saving_an_applied_trial() {
    let saved = parse_layout(["DP-1,3840,2160,30,270,100,0,0"].into_iter()).unwrap();
    let mut settings = DisplaySettings {
        confirmed: Some(saved.clone()),
        legacy_scale: None,
        unified: true,
        trial: Some(Trial {
            layout: parse_layout(["DP-1,1920,1080,60,0,100,0,0"].into_iter()).unwrap(),
            deadline: Instant::now() + Duration::from_secs(20),
            applied: true,
        }),
        error: None,
        restoring: false,
    };
    assert!(settings.check_trial_links(None).is_ok());
    assert!(settings.trial.is_some());
    assert!(
        settings
            .check_trial_links(Some("DP-1"))
            .unwrap_err()
            .contains("DP-1")
    );
    assert!(settings.restoring);
    assert_eq!(settings.selected(), Some(saved.as_slice()));
}

#[test]
fn saved_layout_rejects_links_and_oversized_files() {
    let dir = std::env::temp_dir().join(format!("outpost-layout-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("monitors.conf");
    let link = dir.join("link");
    let layout = "DP-2,2560,1440,60,270,100,1920,0 DP-1,1920,1080,60,0,100,0,0";
    fs::write(&file, layout).unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(read_layout(&link).is_none());
    assert_eq!(read_layout(&file).unwrap().1[0].extent(), (1440, 2560));
    let expected = read_layout(&file).unwrap().1;
    save_layout(&file, &expected).unwrap();
    assert_eq!(read_layout(&file), Some((true, expected)));
    fs::write(&file, format!("{layout}{}", " ".repeat(16384))).unwrap();
    assert!(read_layout(&file).is_none());
    fs::remove_file(link).unwrap();
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn legacy_scale_migration_is_idempotent_and_retains_disconnected_monitors() {
    let old = parse_layout(["A,1920,1080,60,0,125,0,0", "B,1920,1080,60,0,125,1536,0"].into_iter())
        .unwrap();
    let prefs = Preferences {
        zoom_percent: 125,
        zoom_output: Some((1536, 864)),
        ..Default::default()
    };
    let migrated = DisplaySettings::from_saved(Some((false, old)), &prefs);
    let screens = migrated.confirmed.unwrap();
    assert_eq!(screens.len(), 2);
    assert_eq!(screens[0].zoom, 156);
    let again = DisplaySettings::from_saved(Some((true, screens.clone())), &prefs);
    assert_eq!(again.confirmed, Some(screens));
    assert_eq!(again.legacy_scale, None);
    assert!(again.unified);
}
