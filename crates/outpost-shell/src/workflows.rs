use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

use outpost_platform::{WorkspaceCapability, WorkspaceProfile, desktop_entry};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ApplicationSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub categories: &'static [&'static str],
    pub keywords: &'static [&'static str],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ApplicationLaunch {
    BuiltIn(&'static str),
    Desktop(String),
    Flatpak { scope: String, reference: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogApplication {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub startup_wm_class: Option<String>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub launch: ApplicationLaunch,
    /// The desktop entry that Applications listed.
    pub entry: Option<PathBuf>,
}

pub const APPLICATIONS: [ApplicationSpec; 9] = [
    ApplicationSpec {
        id: "terminal",
        title: "Terminal",
        icon: "outpost-terminal",
        categories: &["Work", "System"],
        keywords: &["shell", "command", "console"],
    },
    ApplicationSpec {
        id: "browser",
        title: "Browser",
        icon: "outpost-browser",
        categories: &["Work"],
        keywords: &["web", "internet", "browse"],
    },
    ApplicationSpec {
        id: "files",
        title: "Files",
        icon: "folder-symbolic",
        categories: &["Work", "System"],
        keywords: &["folder", "documents", "storage"],
    },
    ApplicationSpec {
        id: "settings",
        title: "Settings",
        icon: "preferences-system-symbolic",
        categories: &["System"],
        keywords: &["preferences", "appearance", "workspace"],
    },
    ApplicationSpec {
        id: "text-editor",
        title: "Editor",
        icon: "outpost-editor",
        categories: &["Work", "Create"],
        keywords: &["write", "notes", "document", "markdown", "vim"],
    },
    ApplicationSpec {
        id: "minesweeper",
        title: "Minesweeper",
        icon: "outpost-minesweeper",
        categories: &["Play"],
        keywords: &["mines", "logic", "puzzle", "game"],
    },
    ApplicationSpec {
        id: "pinball",
        title: "Pinball",
        icon: "outpost-pinball",
        categories: &["Play"],
        keywords: &["pinball", "arcade", "ramp", "game"],
    },
    ApplicationSpec {
        id: "calendar",
        title: "Calendar",
        icon: "x-office-calendar-symbolic",
        categories: &["Work"],
        keywords: &["meet", "schedule", "appointments"],
    },
    ApplicationSpec {
        id: "software",
        title: "Software",
        icon: "system-software-install-symbolic",
        categories: &["System"],
        keywords: &["applications", "install", "updates"],
    },
];

/// The programs that Terminal, Browser, Files and Software start.
const BUILT_IN_ENTRIES: [&str; 4] = [
    "org.gnome.Ptyxis.desktop",
    "firefox.desktop",
    "org.gnome.Nautilus.desktop",
    "org.gnome.Software.desktop",
];

pub fn accepts_file_drop(application: ApplicationSpec) -> bool {
    matches!(application.id, "browser" | "text-editor")
}

pub fn application(id: &str) -> Option<ApplicationSpec> {
    APPLICATIONS.iter().copied().find(|spec| spec.id == id)
}

/// Only a Workspace with the home of the person has the person's own folder. Its
/// published policy decides, because it keeps the policy that it started with.
pub fn shows_entries_of_person(workspace: usize) -> bool {
    let policy = format!("{}{workspace}", outpost_tokens::WORKSPACE_POLICY_PREFIX);
    let policy = desktop_entry::read_regular(&outpost_tokens::runtime_path(&policy), 64 * 1024);
    let policy = String::from_utf8(policy.unwrap_or_default()).unwrap_or_default();
    has_home_of_person(&policy)
}

fn has_home_of_person(policy: &str) -> bool {
    let value = |key: &str| policy.lines().find_map(|line| line.strip_prefix(key));
    let storage = WorkspaceCapability::PersistentStorage.label();
    value("profile=") == Some(WorkspaceProfile::HostAccess.label())
        && value("disabled-capabilities=")
            .is_some_and(|disabled| disabled.split(',').all(|name| name != storage))
}

pub fn application_catalog(workspace: usize) -> Vec<CatalogApplication> {
    let mut catalog =
        application_catalog_from_dirs(desktop_entry::folders(shows_entries_of_person(workspace)));
    for (scope, root) in flatpak_installations() {
        catalog.extend(flatpak_catalog_from(&scope, &root));
    }
    catalog.sort_by_cached_key(|app| app.title.to_lowercase());
    catalog
}

/// Exported desktop entries are presentation only. Activation always uses the
/// validated current deployment ref through the Workspace supervisor, never Exec.
pub fn flatpak_installations() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    let user = env::var_os("FLATPAK_USER_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
                .map(|p| p.join("flatpak"))
        });
    if let Some(path) = user.filter(|p| p.is_absolute()) {
        roots.push(("user".into(), path));
    }
    roots.push(("system".into(), PathBuf::from("/var/lib/flatpak")));
    roots
}

pub(super) fn flatpak_catalog_from(scope: &str, root: &std::path::Path) -> Vec<CatalogApplication> {
    let mut result = Vec::new();
    let Ok(entries) = fs::read_dir(root.join("exports/share/applications")) else {
        return result;
    };
    for entry in entries.flatten() {
        let Some(desktop_id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid_desktop_id(&desktop_id) {
            continue;
        }
        let Ok(contents) = desktop_entry::read(&entry.path()) else {
            continue;
        };
        let fields = desktop_entry::fields(&contents);
        let Some(app_id) = fields.get("X-Flatpak") else {
            continue;
        };
        if !desktop_entry::is_application(&fields) || !outpost_platform::flatpak::valid_name(app_id)
        {
            continue;
        }
        let current = root.join("app").join(app_id).join("current");
        let Ok(target) = fs::read_link(&current) else {
            continue;
        };
        let Some(target) = target.to_str() else {
            continue;
        };
        let reference = format!("app/{app_id}/{target}");
        if !outpost_platform::flatpak::valid_ref(&reference)
            || !current.join("active/metadata").is_file()
        {
            continue;
        }
        let Some(mut app) = catalog_application(&desktop_id, &fields, app_id) else {
            continue;
        };
        app.id = format!("flatpak-{scope}-{app_id}");
        app.launch = ApplicationLaunch::Flatpak {
            scope: scope.into(),
            reference,
        };
        result.push(app);
    }
    result
}

pub(super) fn desktop_icon(key: &str) -> Option<String> {
    let id = format!("{key}.desktop");
    if !valid_desktop_id(&id) {
        return None;
    }
    let contents = desktop_entry::folders(true)
        .into_iter()
        .find_map(|dir| desktop_entry::read(&dir.join(&id)).ok())?;
    let fields = desktop_entry::fields(&contents);
    if fields.get("Type") != Some(&"Application") || fields.get("Hidden") == Some(&"true") {
        return None;
    }
    Some(fields.get("Icon")?.trim().to_owned())
}

fn application_catalog_from_dirs(directories: Vec<PathBuf>) -> Vec<CatalogApplication> {
    let mut catalog = APPLICATIONS
        .into_iter()
        .map(|spec| (spec.id.to_owned(), catalog_from_static(spec)))
        .collect::<BTreeMap<_, _>>();
    let mut desktop_ids = Vec::new();
    for directory in directories {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(desktop_id) = path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if !desktop_id.ends_with(".desktop")
                || desktop_ids.iter().any(|known| known == &desktop_id)
                || BUILT_IN_ENTRIES.contains(&desktop_id.as_str())
            {
                continue;
            }
            desktop_ids.push(desktop_id.clone());
            let Ok(contents) = desktop_entry::read(&path) else {
                continue;
            };
            let Some(mut application) = parse_desktop_entry(&desktop_id, &path, &contents, runs)
            else {
                continue;
            };
            application.entry = Some(path);
            catalog.insert(application.id.clone(), application);
        }
    }
    let mut applications = catalog.into_values().collect::<Vec<_>>();
    applications.sort_by_cached_key(|app| app.title.to_lowercase());
    applications
}

fn catalog_from_static(spec: ApplicationSpec) -> CatalogApplication {
    CatalogApplication {
        id: spec.id.to_owned(),
        title: spec.title.to_owned(),
        icon: spec.icon.to_owned(),
        startup_wm_class: None,
        categories: spec
            .categories
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        keywords: spec
            .keywords
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        launch: ApplicationLaunch::BuiltIn(spec.id),
        entry: None,
    }
}

/// The entry can be gone since the list was read, or the entry of another program
/// with the same file name takes its place.
pub fn still_installed(entry: &Path, title: &str, folders: &[PathBuf]) -> bool {
    entry
        .file_name()
        .and_then(|id| desktop_entry::installed_as(id.to_str()?, title, folders, runs))
        .is_some_and(|(path, _)| path == entry)
}

/// GLib asks the system, so access lists count too.
pub fn runs(program: &Path) -> bool {
    gtk::glib::find_program_in_path(program).is_some()
}

fn parse_desktop_entry(
    desktop_id: &str,
    path: &Path,
    contents: &str,
    runs: impl Fn(&Path) -> bool,
) -> Option<CatalogApplication> {
    let fields = desktop_entry::fields(contents);
    if !desktop_entry::is_listed(&fields, path, runs) {
        return None;
    }
    let id = match fields.get("X-Outpost-Application-ID") {
        Some(id) => valid_identifier(id).then_some(*id)?,
        // With its dot, the file name of a package is never the name of a built-in application.
        None => desktop_id,
    };
    catalog_application(desktop_id, &fields, id)
}

fn catalog_application(
    desktop_id: &str,
    fields: &BTreeMap<&str, &str>,
    id: &str,
) -> Option<CatalogApplication> {
    if !valid_desktop_id(desktop_id) {
        return None;
    }
    let title = desktop_entry::text(fields, "Name")?;
    let icon = desktop_entry::text(fields, "Icon")
        .filter(|icon| !icon.is_empty())
        .unwrap_or_else(|| "application-x-executable".to_owned());
    if title == "Applications Design Preview"
        || title.is_empty()
        || title.len() > desktop_entry::NAME_LIMIT
    {
        return None;
    }
    let categories = split_list(
        fields
            .get("X-Outpost-Categories")
            .or_else(|| fields.get("Categories"))
            .copied()
            .unwrap_or(""),
    );
    let keywords = split_list(fields.get("Keywords").copied().unwrap_or(""));
    let launch = application(id).map_or_else(
        || ApplicationLaunch::Desktop(desktop_id.to_owned()),
        |spec| ApplicationLaunch::BuiltIn(spec.id),
    );
    Some(CatalogApplication {
        id: id.to_owned(),
        title,
        icon,
        startup_wm_class: fields.get("StartupWMClass").map(|v| v.trim().to_owned()),
        categories,
        keywords,
        launch,
        entry: None,
    })
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_desktop_id(value: &str) -> bool {
    value.len() <= 255
        && value.ends_with(".desktop")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchAction {
    OpenSetting(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SearchResult {
    pub section: &'static str,
    pub icon: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
    pub trailing: &'static str,
    pub keywords: &'static [&'static str],
    pub action: SearchAction,
}

pub const SEARCH_RESULTS: [SearchResult; 5] = [
    SearchResult {
        section: "Settings",
        icon: "video-display-symbolic",
        title: "Appearance",
        detail: "Theme and background for this Workspace",
        trailing: "›",
        keywords: &["theme", "dark", "light", "background"],
        action: SearchAction::OpenSetting("appearance"),
    },
    SearchResult {
        section: "Settings",
        icon: "network-wireless-symbolic",
        title: "Network",
        detail: "Global network connection and Wi-Fi radio",
        trailing: "›",
        keywords: &["network", "wifi", "internet"],
        action: SearchAction::OpenSetting("network"),
    },
    SearchResult {
        section: "Settings",
        icon: "preferences-desktop-accessibility-symbolic",
        title: "Accessibility",
        detail: "Global contrast and reduced motion",
        trailing: "›",
        keywords: &["accessibility", "display", "input"],
        action: SearchAction::OpenSetting("accessibility"),
    },
    SearchResult {
        section: "Settings",
        icon: "battery-symbolic",
        title: "Power",
        detail: "Battery and power status",
        trailing: "›",
        keywords: &["battery", "energy"],
        action: SearchAction::OpenSetting("power"),
    },
    SearchResult {
        section: "Settings",
        icon: "view-grid-symbolic",
        title: "Workspace",
        detail: "Window layout, focus, and placement",
        trailing: "›",
        keywords: &["window", "layout", "focus", "placement"],
        action: SearchAction::OpenSetting("workspace"),
    },
];

fn matches_category(category: &str, tag: &str) -> bool {
    category == tag
        || match category {
            "Work" => matches!(
                tag,
                "Office" | "Network" | "Education" | "Science" | "Utility"
            ),
            "Create" => matches!(
                tag,
                "Graphics" | "AudioVideo" | "Audio" | "Video" | "Development"
            ),
            "Games" => matches!(tag, "Play" | "Game"),
            "System" => tag == "Settings",
            _ => false,
        }
}

pub fn matches_application(spec: ApplicationSpec, category: &str, query: &str) -> bool {
    (category == "All"
        || spec
            .categories
            .iter()
            .any(|tag| matches_category(category, tag)))
        && matches_text(spec.title, spec.keywords, query)
}

pub fn matches_catalog_application(spec: &CatalogApplication, category: &str, query: &str) -> bool {
    (category == "All"
        || spec
            .categories
            .iter()
            .any(|tag| matches_category(category, tag)))
        && matches_owned_text(&spec.title, &spec.keywords, query)
}

pub fn launcher_matches(
    spec: &CatalogApplication,
    favorites: &[String],
    category: &str,
    query: &str,
) -> bool {
    if !query.is_empty() {
        matches_catalog_application(spec, "All", query)
    } else if category == "Favorites" {
        favorites.contains(&spec.id)
    } else {
        matches_catalog_application(spec, category, "")
    }
}

pub fn opens_files_panel(spec: ApplicationSpec) -> bool {
    spec.id == "files"
}

pub fn matches_search_result(result: SearchResult, query: &str) -> bool {
    matches_text(result.title, result.keywords, query)
}

fn matches_text(title: &str, keywords: &[&str], query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    query.is_empty()
        || title.to_ascii_lowercase().contains(&query)
        || keywords
            .iter()
            .any(|keyword| keyword.to_ascii_lowercase().contains(&query))
}

fn matches_owned_text(title: &str, keywords: &[String], query: &str) -> bool {
    outpost_platform::flatpak::matches_query(&format!("{title} {}", keywords.join(" ")), query)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        time::SystemTime,
    };

    use super::{
        APPLICATIONS, ApplicationLaunch, BUILT_IN_ENTRIES, SEARCH_RESULTS, SearchAction,
        accepts_file_drop, application, application_catalog_from_dirs, matches_application,
        matches_search_result, opens_files_panel,
    };

    #[cfg(unix)]
    #[test]
    fn installed_search_includes_apps_outside_favorites() {
        let catalog = application_catalog_from_dirs(vec![]);
        let app = catalog.iter().find(|a| a.id == "terminal").unwrap();
        assert!(!super::launcher_matches(app, &[], "Favorites", ""));
        assert!(super::launcher_matches(app, &[], "Favorites", "terminal"));
        assert!(super::launcher_matches(app, &[], "Games", "terminal"));
    }
    #[test]
    fn only_host_access_with_persistent_storage_has_the_home_of_the_person() {
        use outpost_platform::{
            WorkspaceCapability, WorkspaceId, WorkspacePolicy, WorkspaceProfile,
        };
        let home = |profile, disabled: &[WorkspaceCapability]| {
            let policy = WorkspacePolicy::new(WorkspaceId::new(1).unwrap()).with_profile(profile);
            let sealed = disabled
                .iter()
                .fold(policy, |policy, name| {
                    policy.with_capability_disabled(*name)
                })
                .seal()
                .unwrap();
            super::has_home_of_person(&format!("state=running\n{}", sealed.canonical()))
        };
        let (host, storage) = (
            WorkspaceProfile::HostAccess,
            WorkspaceCapability::PersistentStorage,
        );
        assert!(home(host, &[]));
        assert!(home(host, &[WorkspaceCapability::Camera]));
        assert!(!home(host, &[WorkspaceCapability::Camera, storage]));
        assert!(!home(WorkspaceProfile::Sandboxed, &[]));
        assert!(!super::has_home_of_person(""));
    }

    #[test]
    fn a_listed_program_does_not_start_under_the_name_of_another_one() {
        let root = std::env::temp_dir().join(format!("outpost-listed-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let folders = [root.join("own"), root.join("system")];
        let [own, system] = folders
            .each_ref()
            .map(|folder| folder.join("office.desktop"));
        let write = |path: &PathBuf, name: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let entry =
                format!("[Desktop Entry]\nType=Application\nName={name}\nIcon=x\nExec=/bin/sh\n");
            fs::write(path, entry).unwrap();
        };
        write(&own, r"My\sMail");
        write(&system, r"My\sMail");
        let listed = application_catalog_from_dirs(folders.to_vec());
        let listed = listed.iter().find(|program| program.title == "My Mail");
        assert_eq!(listed.unwrap().entry.as_ref(), Some(&own));
        assert!(super::still_installed(&own, "My Mail", &folders));
        write(&own, "Calendar");
        assert!(!super::still_installed(&own, "My Mail", &folders));
        // The system has a program with the same file name and title.
        fs::remove_file(&own).unwrap();
        assert!(!super::still_installed(&own, "My Mail", &folders));
        assert!(super::still_installed(&system, "My Mail", &folders));
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn flatpak_exports_refresh_and_keep_scoped_launch_identity() {
        use std::os::unix::fs::symlink;
        let root =
            std::env::temp_dir().join(format!("outpost-flatpak-grid-{}", std::process::id()));
        let exports = root.join("exports/share/applications");
        fs::create_dir_all(&exports).unwrap();
        let app = root.join("app/org.libsdl.Maelstrom");
        fs::create_dir_all(app.join("aarch64/stable/active")).unwrap();
        fs::write(
            app.join("aarch64/stable/active/metadata"),
            "[Application]\nname=org.libsdl.Maelstrom\n",
        )
        .unwrap();
        symlink("aarch64/stable", app.join("current")).unwrap();
        let desktop = exports.join("org.libsdl.Maelstrom.desktop");
        let text = "[Desktop Entry]\nType=Application\nName=Maelstrom\nIcon=org.libsdl.Maelstrom\nStartupWMClass=maelstrom-game\nCategories=Game;ArcadeGame;\nX-Flatpak=org.libsdl.Maelstrom\nExec=/arbitrary/command\n";
        assert!(super::flatpak_catalog_from("user", &root).is_empty());
        assert!(super::desktop_entry::read(&exports).is_err());
        fs::write(&desktop, "x".repeat(256 * 1024 + 1)).unwrap();
        assert!(super::desktop_entry::read(&desktop).is_err());
        fs::write(&desktop, text).unwrap();
        let entries = super::flatpak_catalog_from("user", &root);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title, "Maelstrom");
        assert_eq!(entries[0].icon, "org.libsdl.Maelstrom");
        assert_eq!(
            entries[0].startup_wm_class.as_deref(),
            Some("maelstrom-game")
        );
        assert!(super::matches_catalog_application(
            &entries[0],
            "Games",
            "mael"
        ));
        assert_eq!(
            entries[0].launch,
            ApplicationLaunch::Flatpak {
                scope: "user".into(),
                reference: "app/org.libsdl.Maelstrom/aarch64/stable".into(),
            }
        );
        assert_ne!(
            entries[0].id,
            super::flatpak_catalog_from("system", &root)[0].id
        );
        fs::write(&desktop, format!("{text}Hidden=true\n")).unwrap();
        assert!(super::flatpak_catalog_from("user", &root).is_empty());
        fs::write(&desktop, text).unwrap();
        fs::remove_file(app.join("current")).unwrap();
        symlink("../../outside", app.join("current")).unwrap();
        assert!(super::flatpak_catalog_from("user", &root).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn application_filter_combines_category_and_query() {
        let terminal = APPLICATIONS[0];
        assert!(matches_application(terminal, "All", "shell"));
        assert!(matches_application(terminal, "System", "term"));
        assert!(!matches_application(terminal, "Create", "term"));
    }

    #[test]
    fn games_filter_includes_builtin_and_installed_games() {
        for id in ["minesweeper", "pinball"] {
            assert!(matches_application(application(id).unwrap(), "Games", ""));
        }
        assert!(!matches_application(APPLICATIONS[0], "Games", ""));
        let game = super::parse_desktop_entry(
            "org.resf.Outpost.Solitaire.desktop",
            Path::new("org.resf.Outpost.Solitaire.desktop"),
            include_str!("../../../applications/solitaire/data/org.resf.Outpost.Solitaire.desktop"),
            |_| true,
        )
        .unwrap();
        assert_eq!(game.title, "Solitaire");
        assert_eq!(game.icon, "outpost-solitaire");
        let pinball = super::parse_desktop_entry(
            "org.resf.Outpost.Pinball.desktop",
            Path::new("org.resf.Outpost.Pinball.desktop"),
            include_str!("../../../applications/pinball/data/org.resf.Outpost.Pinball.desktop"),
            |_| true,
        )
        .unwrap();
        assert_eq!(pinball.title, "Pinball");
        assert_eq!(application("pinball").unwrap().title, pinball.title);
        assert!(super::matches_catalog_application(&game, "Games", "sol"));
        assert!(!super::matches_catalog_application(
            &game, "Games", "editor"
        ));
        assert!(!super::matches_catalog_application(&game, "Work", ""));
    }

    #[test]
    fn a_program_runs_only_with_the_right_to_execute_it() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("outpost-runs-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let program = root.join("program");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        for (mode, expected) in [(0o644, false), (0o755, true)] {
            fs::set_permissions(&program, fs::Permissions::from_mode(mode)).unwrap();
            assert_eq!(super::runs(&program), expected, "{mode:o}");
        }
        fs::remove_file(&program).unwrap();
        assert!(!super::runs(&program));
        assert!(!super::runs(&root));
        fs::remove_dir(&root).unwrap();
        assert!(super::runs(std::path::Path::new("sh")));
    }

    #[test]
    fn workspace_search_matches_titles_and_keywords() {
        assert!(matches_search_result(SEARCH_RESULTS[0], "theme"));
        assert!(matches_search_result(SEARCH_RESULTS[1], "wifi"));
        assert!(!matches_search_result(SEARCH_RESULTS[1], "calendar"));
    }

    #[test]
    fn every_search_result_has_an_explicit_action() {
        assert!(
            SEARCH_RESULTS
                .iter()
                .all(|result| matches!(result.action, SearchAction::OpenSetting(_)))
        );
    }

    #[test]
    fn editor_uses_the_concise_launcher_name() {
        let editor = APPLICATIONS
            .iter()
            .find(|application| application.id == "text-editor")
            .expect("editor application");
        assert_eq!(editor.title, "Editor");
        assert_eq!(editor.icon, "outpost-editor");
    }

    #[test]
    fn first_party_launchers_use_the_outpost_application_icon_family() {
        for id in [
            "terminal",
            "browser",
            "text-editor",
            "minesweeper",
            "pinball",
        ] {
            let application = application(id).expect("first-party application");
            assert!(application.icon.starts_with("outpost-"));
        }
    }

    #[test]
    fn files_catalog_entry_targets_the_outpost_files_panel() {
        let files = APPLICATIONS
            .iter()
            .find(|application| application.id == "files")
            .copied()
            .expect("Files application");
        assert!(opens_files_panel(files));
        assert!(
            APPLICATIONS
                .iter()
                .copied()
                .filter(|application| application.id != "files")
                .all(|application| !opens_files_panel(application))
        );
    }

    #[test]
    fn only_browser_and_editor_accept_file_drops() {
        assert!(accepts_file_drop(application("browser").unwrap()));
        assert!(accepts_file_drop(application("text-editor").unwrap()));
        assert!(
            APPLICATIONS
                .iter()
                .copied()
                .filter(|application| !matches!(application.id, "browser" | "text-editor"))
                .all(|application| !accepts_file_drop(application))
        );
    }

    #[test]
    fn favorites_follow_display_order_after_starring_and_unstarring() {
        let catalog = application_catalog_from_dirs(vec![]);
        let titles = |ids: &[String]| {
            catalog
                .iter()
                .filter(|app| super::launcher_matches(app, ids, "Favorites", ""))
                .map(|app| app.title.clone())
                .collect::<Vec<_>>()
        };
        let mut ids = vec!["terminal".to_owned(), "browser".to_owned()];
        assert_eq!(titles(&ids), ["Browser", "Terminal"]);
        ids.push("files".to_owned());
        assert_eq!(titles(&ids), ["Browser", "Files", "Terminal"]);
        ids.remove(1);
        assert_eq!(titles(&ids), ["Files", "Terminal"]);
    }

    #[test]
    fn installed_outpost_catalog_is_reloaded_from_desktop_configuration() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "outpost-application-catalog-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let desktop = directory.join("org.resf.Outpost.Stacks.desktop");
        fs::write(
            &desktop,
            "[Desktop Entry]\nType=Application\nName=Stacks\nIcon=outpost-stacks\nKeywords=blocks;game;\nExec=/bin/sh\nX-Outpost-Application-ID=stacks\nX-Outpost-Categories=Play;\n",
        )
        .unwrap();

        let first = application_catalog_from_dirs(vec![directory.clone()]);
        assert!(first.iter().map(|app| app.title.to_lowercase()).is_sorted());
        let stacks = first
            .iter()
            .find(|application| application.id == "stacks")
            .expect("newly installed application");
        assert_eq!(stacks.title, "Stacks");
        assert_eq!(
            stacks.launch,
            ApplicationLaunch::Desktop("org.resf.Outpost.Stacks.desktop".to_owned())
        );

        fs::write(
            &desktop,
            "[Desktop Entry]\nType=Application\nName=alpha Stacks Deluxe\nIcon=outpost-stacks\nKeywords=blocks;game;\nExec=/bin/sh\nX-Outpost-Application-ID=stacks\nX-Outpost-Categories=Play;\n",
        )
        .unwrap();
        let second = application_catalog_from_dirs(vec![directory.clone()]);
        assert_eq!(second[0].id, "stacks");
        assert_eq!(second[0].title, "alpha Stacks Deluxe");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn package_desktop_entries_are_shown_with_their_file_identity() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "outpost-package-catalog-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).unwrap();
        fs::write(
            directory.join("org.gnome.Calculator.desktop"),
            "[Desktop Entry]\nType=Application\nName=Calculator\nIcon=org.gnome.Calculator\nExec=/bin/sh\nCategories=GNOME;GTK;Utility;\n",
        )
        .unwrap();
        let catalog = application_catalog_from_dirs(vec![directory.clone()]);
        let calculator = catalog
            .iter()
            .find(|app| app.id == "org.gnome.Calculator.desktop")
            .expect("package application");
        assert_eq!(calculator.title, "Calculator");
        assert_eq!(calculator.icon, "org.gnome.Calculator");
        assert!(super::matches_catalog_application(calculator, "Work", ""));
        assert!(!super::matches_catalog_application(
            calculator, "Create", ""
        ));
        assert_eq!(
            calculator.launch,
            ApplicationLaunch::Desktop("org.gnome.Calculator.desktop".to_owned())
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn every_main_category_has_a_tab() {
        for (tag, tab) in [
            ("AudioVideo", "Create"),
            ("Audio", "Create"),
            ("Video", "Create"),
            ("Development", "Create"),
            ("Education", "Work"),
            ("Game", "Games"),
            ("Graphics", "Create"),
            ("Network", "Work"),
            ("Office", "Work"),
            ("Science", "Work"),
            ("Settings", "System"),
            ("System", "System"),
            ("Utility", "Work"),
        ] {
            let tabs: Vec<_> = ["Work", "Create", "Games", "System"]
                .into_iter()
                .filter(|name| super::matches_category(name, tag))
                .collect();
            assert_eq!(tabs, [tab], "{tag}");
        }
    }

    #[test]
    fn refused_package_entry_is_left_out() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "outpost-package-refused-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("reason.desktop"),
            "[Desktop Entry]\nType=Application\nName=Reason\nIcon=reason-icon\nExec=/bin/sh\nTryExec=outpost-no-such-program\n",
        )
        .unwrap();
        let catalog = application_catalog_from_dirs(vec![directory.clone()]);
        assert!(catalog.iter().all(|app| app.id != "reason.desktop"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_package_neither_replaces_nor_repeats_a_builtin_application() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "outpost-package-terminal-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("terminal.desktop"),
            "[Desktop Entry]\nType=Application\nName=Other Terminal\nIcon=other-terminal\nExec=/bin/sh\n",
        )
        .unwrap();
        for desktop_id in BUILT_IN_ENTRIES {
            fs::write(
                directory.join(desktop_id),
                "[Desktop Entry]\nType=Application\nName=Duplicate Program\nIcon=duplicate\nExec=/bin/sh\n",
            )
            .unwrap();
        }
        let catalog = application_catalog_from_dirs(vec![directory.clone()]);
        let terminal = catalog
            .iter()
            .find(|app| app.id == "terminal")
            .expect("built-in terminal");
        assert_eq!(terminal.title, "Terminal");
        assert_eq!(terminal.icon, "outpost-terminal");
        assert_eq!(terminal.launch, ApplicationLaunch::BuiltIn("terminal"));
        let other = catalog.iter().find(|app| app.title == "Other Terminal");
        assert_eq!(
            other.expect("program of a package").launch,
            ApplicationLaunch::Desktop("terminal.desktop".to_owned())
        );
        assert!(catalog.iter().all(|app| app.title != "Duplicate Program"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_hidden_entry_of_the_person_hides_the_package_program() {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "outpost-person-hidden-{}-{nonce}",
            std::process::id()
        ));
        let person = root.join("person");
        let system = root.join("system");
        fs::create_dir_all(&person).unwrap();
        fs::create_dir_all(&system).unwrap();
        let entry = "[Desktop Entry]\nType=Application\nName=Calculator\nIcon=org.gnome.Calculator\nExec=/bin/sh\n";
        fs::write(system.join("org.gnome.Calculator.desktop"), entry).unwrap();
        assert!(
            application_catalog_from_dirs(vec![system.clone()])
                .iter()
                .any(|app| app.id == "org.gnome.Calculator.desktop")
        );
        fs::write(
            person.join("org.gnome.Calculator.desktop"),
            format!("{entry}Hidden=true\n"),
        )
        .unwrap();
        let catalog = application_catalog_from_dirs(vec![person.clone(), system.clone()]);
        assert!(
            catalog
                .iter()
                .all(|app| app.id != "org.gnome.Calculator.desktop")
        );
        fs::remove_dir_all(root).unwrap();
    }
}
