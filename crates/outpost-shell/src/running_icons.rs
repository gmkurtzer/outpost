//! Match Wayland identities to the same installed icons used by the launcher.
use super::*;
use workflows::{ApplicationLaunch, CatalogApplication};

const FALLBACK: &str = "application-x-executable-symbolic";

pub(super) fn register_paths() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let theme = gtk::IconTheme::for_display(&display);
    for (_, root) in workflows::flatpak_installations() {
        let icons = root.join("exports/share/icons");
        if !theme.search_path().iter().any(|p| p == &icons) {
            theme.add_search_path(icons);
        }
    }
}

fn rank(app: &CatalogApplication, key: &str) -> Option<u8> {
    let ApplicationLaunch::Flatpak { reference, .. } = &app.launch else {
        return None;
    };
    let id = reference.split('/').nth(1)?;
    if id.eq_ignore_ascii_case(key) {
        Some(0)
    } else if app
        .startup_wm_class
        .as_ref()
        .is_some_and(|class| class.eq_ignore_ascii_case(key))
    {
        Some(1)
    } else if id.rsplit('.').next()?.eq_ignore_ascii_case(key)
        || app.title.eq_ignore_ascii_case(key)
    {
        Some(2)
    } else {
        None
    }
}

fn resolve_name(
    key: &str,
    apps: &[CatalogApplication],
    available: impl Fn(&str) -> bool,
) -> String {
    let key = key.strip_suffix(".desktop").unwrap_or(key);
    let valid =
        |name: &str| !name.is_empty() && !name.contains('/') && !name.chars().any(char::is_control);
    if !valid(key) {
        return FALLBACK.into();
    }
    // The catalog visits user exports before system exports. Exact IDs beat aliases.
    if let Some((_, icon)) = apps
        .iter()
        .filter_map(|app| {
            let score = rank(app, key)?;
            (valid(&app.icon) && available(&app.icon)).then_some((score, app.icon.as_str()))
        })
        .min_by_key(|(score, _)| *score)
    {
        return icon.into();
    }
    if available(key) {
        return key.into();
    }
    // Native applications can use a desktop ID distinct from their themed icon.
    // Never interpret a client-supplied string as an image filename or command.
    if let Some(icon) = workflows::desktop_icon(key)
        && valid(&icon)
        && available(&icon)
    {
        return icon;
    }
    FALLBACK.into()
}

// Cache exports independently of client-supplied IDs. Rotating an ID must
// not trigger repeated directory scans. Keep resolved names only while in use.
#[derive(Default)]
pub(super) struct Cache {
    names: HashMap<String, String>,
    catalog: Vec<CatalogApplication>,
    loaded: Option<std::time::Instant>,
}
impl Cache {
    pub(super) fn resolve(&mut self, entries: &mut [RunningWindow]) {
        let active: std::collections::HashSet<_> =
            entries.iter().map(|e| e.icon.as_str()).collect();
        self.names.retain(|id, _| active.contains(id.as_str()));
        let expired = self
            .loaded
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
        if expired {
            // Retry unresolved aliases after an app is installed or updated.
            self.names
                .retain(|id, icon| icon != FALLBACK || id == FALLBACK);
        }
        if expired && self.names.len() < active.len() {
            register_paths();
            self.catalog = workflows::flatpak_installations()
                .into_iter()
                .flat_map(|(scope, root)| workflows::flatpak_catalog_from(&scope, &root))
                .collect();
            self.loaded = Some(std::time::Instant::now());
        }
        for entry in entries {
            let icon = self
                .names
                .entry(entry.icon.clone())
                .or_insert_with_key(|id| {
                    let theme = gtk::IconTheme::for_display(&gdk::Display::default().unwrap());
                    resolve_name(id, &self.catalog, |name| theme.has_icon(name))
                });
            entry.icon.clone_from(icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(id: &str, class: &str) -> CatalogApplication {
        CatalogApplication {
            id: id.into(),
            title: String::new(),
            icon: id.into(),
            startup_wm_class: Some(class.into()),
            categories: vec![],
            keywords: vec![],
            launch: ApplicationLaunch::Flatpak {
                scope: "user".into(),
                reference: format!("app/{id}/x86_64/stable"),
            },
            entry: None,
        }
    }
    #[test]
    fn identities_and_fallbacks() {
        let apps = [
            app("com.google.Chrome", "google-chrome"),
            app("com.slack.Slack", "Slack"),
            app("com.obsproject.Studio", "obs"),
        ];
        for (key, expected) in [
            ("com.google.Chrome.desktop", "com.google.Chrome"),
            ("google-chrome", "com.google.Chrome"),
            ("chrome", "com.google.Chrome"),
            ("slack", "com.slack.Slack"),
            ("OBS", "com.obsproject.Studio"),
            ("outpost-editor", "outpost-editor"),
            ("../icon", FALLBACK),
        ] {
            assert_eq!(resolve_name(key, &apps, |_| true), expected);
        }
        assert_eq!(resolve_name("unknown", &apps, |_| false), FALLBACK);
        assert_eq!(
            resolve_name("google-chrome", &apps, |n| n == "google-chrome"),
            "google-chrome"
        );
        let collision = [
            app("org.test.Other", "com.slack.Slack"),
            app("com.slack.Slack", "Slack"),
        ];
        assert_eq!(
            resolve_name("com.slack.Slack", &collision, |_| true),
            "com.slack.Slack"
        );
    }

    #[test]
    #[ignore = "requires a private GTK display and installed Flatpak exports"]
    fn rail_icons_from_installed_exports() {
        gtk::init().unwrap();
        let list = rail_strip::RailStrip::new();
        let dir = env::temp_dir().join(format!("outpost-rail-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("windows");
        let mut cache = Cache::default();
        let mut count = 0;
        let mut first_load = None;
        for (scope, root) in workflows::flatpak_installations() {
            for app in workflows::flatpak_catalog_from(&scope, &root) {
                let ApplicationLaunch::Flatpak { reference, .. } = &app.launch else {
                    unreachable!()
                };
                let id = reference.split('/').nth(1).unwrap();
                for key in [Some(id), app.startup_wm_class.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    fs::write(&path, format!("v2\n1\t{key}\tfocused\tExample\n")).unwrap();
                    update_running_windows(1, &list, &path, &mut cache);
                    let image = list
                        .first_child()
                        .unwrap()
                        .first_child()
                        .unwrap()
                        .first_child()
                        .and_downcast::<Image>()
                        .unwrap();
                    assert_eq!(
                        image.icon_name().as_deref(),
                        Some(app.icon.as_str()),
                        "{key}"
                    );
                    assert_eq!(*first_load.get_or_insert(cache.loaded), cache.loaded);
                    count += 1;
                }
            }
        }
        let key = cache.names.keys().next().unwrap().clone();
        cache.names.insert(key, FALLBACK.to_owned());
        cache.loaded = Some(std::time::Instant::now() - Duration::from_secs(6));
        update_running_windows(1, &list, &path, &mut cache);
        assert!(cache.names.values().all(|icon| icon != FALLBACK));
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
        println!("Validated {count} rail icons");
        assert!(count > 0);
    }
}
