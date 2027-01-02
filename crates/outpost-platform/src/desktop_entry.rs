//! What a freedesktop desktop entry says about a program. Applications
//! lists a program, and the Workspace supervisor starts it, by the same rules.
//! Only Applications also checks that the person can execute the program.
use std::{
    collections::BTreeMap,
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

const O_NONBLOCK: i32 = 0o4000;
const MAX_ENTRY_BYTES: u64 = 256 * 1024;

/// The folders with desktop entries, the first one wins. Folders inside the
/// person's home count only with `home`. The runtime folder holds the theme that
/// Outpost writes. Every program can write there, so its entries never count.
pub fn folders(home: bool) -> Vec<PathBuf> {
    let person = env::var_os("HOME").map(PathBuf::from);
    let mut folders = data_folders(
        person.as_deref().filter(|_| home),
        env::var_os("XDG_DATA_HOME"),
        env::var_os("XDG_DATA_DIRS"),
    );
    for folder in &mut folders {
        folder.push("applications");
    }
    let person = person.filter(|_| !home);
    let runtime = runtime_folder();
    folders.retain(|folder| counts(folder, person.as_deref(), runtime.as_deref()));
    folders
}

/// The word for the folders in a request to start a program.
pub fn folders_label(home: bool) -> &'static str {
    if home { "person" } else { "system" }
}

fn runtime_folder() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

/// The data folders of the XDG rules: an empty variable counts as not set, and a
/// relative path is ignored.
fn data_folders(
    home: Option<&Path>,
    data_home: Option<OsString>,
    data_dirs: Option<OsString>,
) -> Vec<PathBuf> {
    let person = home.map(|home| {
        data_home
            .map(PathBuf::from)
            .filter(|folder| folder.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"))
    });
    let data_dirs = data_dirs
        .filter(|folders| !folders.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    person
        .into_iter()
        .chain(env::split_paths(&data_dirs).filter(|folder| folder.is_absolute()))
        .collect()
}

/// Whether the folder exists and is in neither of the other two, by its path and
/// after all links.
fn counts(folder: &Path, home: Option<&Path>, runtime: Option<&Path>) -> bool {
    folder.canonicalize().is_ok_and(|target| {
        [home, runtime].into_iter().flatten().all(|other| {
            let other_target = other.canonicalize().unwrap_or_else(|_| other.to_owned());
            !folder.starts_with(other) && !target.starts_with(other_target)
        })
    })
}

pub fn read(path: &Path) -> io::Result<String> {
    read_outside(path, runtime_folder().as_deref())
}

fn read_outside(path: &Path, runtime: Option<&Path>) -> io::Result<String> {
    let file = open_regular(path)?;
    if let Some(runtime) = runtime
        && (path.starts_with(runtime) || is_in(&file, runtime)?)
    {
        return Err(io::Error::other("An entry is outside the runtime folder"));
    }
    let contents = contents(file, MAX_ENTRY_BYTES)?;
    // No path or argument can hold a NUL byte, and GLib panics on one.
    if contents.contains(&0) {
        return Err(io::Error::other("An entry holds text only"));
    }
    String::from_utf8(contents).map_err(io::Error::other)
}

/// Asks the open file, because a link can change after the check of a path.
fn is_in(file: &fs::File, folder: &Path) -> io::Result<bool> {
    let place = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    Ok(place.starts_with(folder))
}

/// Flatpak exports are symlinks. Check the opened target, not its pathname. A pipe
/// or a large file that takes the place of the expected one does not hold the caller.
pub fn read_regular(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    contents(open_regular(path)?, limit)
}

fn open_regular(path: &Path) -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    Ok(file)
}

fn contents(file: fs::File, limit: u64) -> io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    file.take(limit + 1).read_to_end(&mut contents)?;
    if contents.len() as u64 > limit {
        return Err(io::Error::other("The file is too large"));
    }
    Ok(contents)
}

pub fn fields(contents: &str) -> BTreeMap<&str, &str> {
    let mut fields = BTreeMap::new();
    let mut in_desktop_entry = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        fields.entry(key.trim()).or_insert(value.trim());
    }
    fields
}

fn contains_desktop(fields: &BTreeMap<&str, &str>, key: &str) -> bool {
    fields
        .get(key)
        .is_some_and(|value| value.split(';').any(|desktop| desktop.trim() == "Outpost"))
}

/// `runs` says whether the person can execute a program, by its path or by its name.
pub fn is_listed(fields: &BTreeMap<&str, &str>, path: &Path, runs: impl Fn(&Path) -> bool) -> bool {
    is_application(fields) && is_shown(fields) && program_found(fields, path, runs)
}

/// The entry of a program that may start. The first folder that has it decides,
/// so a person can hide a program. An entry that cannot be read starts nothing.
pub fn installed(
    application_id: &str,
    folders: &[PathBuf],
    runs: impl Fn(&Path) -> bool,
) -> Option<(PathBuf, String)> {
    let path = folders
        .iter()
        .map(|folder| folder.join(application_id))
        .find(|path| path.symlink_metadata().is_ok())?;
    let contents = read(&path).ok()?;
    is_listed(&fields(&contents), &path, runs).then_some((path, contents))
}

/// The longest name that fits every message about a program.
pub const NAME_LIMIT: usize = 1024;

/// The same, for the program that a list showed under this name. Another entry
/// with the same file name can be there now, or in the Workspace that starts it.
pub fn installed_as(
    application_id: &str,
    name: &str,
    folders: &[PathBuf],
    runs: impl Fn(&Path) -> bool,
) -> Option<(PathBuf, String)> {
    installed(application_id, folders, runs)
        .filter(|(_, contents)| text(&fields(contents), "Name").is_some_and(|it| it == name))
}

/// Starts exactly this entry with the environment of the caller. gtk-launch would
/// look for its file name again, and the session bus, which starts a program with
/// DBusActivatable, does not know the screen of a Workspace.
pub fn command((path, contents): &(PathBuf, String)) -> Command {
    let fields = fields(contents);
    let mut words = arguments(&fields, path).into_iter();
    let mut command = Command::new(words.next().unwrap_or_default());
    command.args(words);
    if let Some(folder) = folder(&fields) {
        command.current_dir(folder);
    }
    command
}

/// A text value of the entry, without its escapes.
pub fn text(fields: &BTreeMap<&str, &str>, key: &str) -> Option<String> {
    fields
        .get(key)
        .map(|value| unescape(value).trim().to_owned())
}

/// The escapes that every text value of a desktop entry can have.
fn unescape(value: &str) -> String {
    let mut text = String::new();
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        match characters.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') | None => text.push('\\'),
            Some(other) => text.extend(['\\', other]),
        }
    }
    text
}

/// The program of the Exec line and its arguments. The codes for files stay
/// empty, because Applications starts a program without a file. Nothing comes
/// back for an unknown code, for a quote without its end, and when the other
/// codes add more text than an entry may have.
fn arguments(fields: &BTreeMap<&str, &str>, path: &Path) -> Vec<OsString> {
    let value = |key| text(fields, key).unwrap_or_default();
    let (exec, name, icon) = (value("Exec"), value("Name"), value("Icon"));
    let mut added = 0;
    let mut arguments = Vec::new();
    let mut argument = OsString::new();
    let (mut quote, mut started) = (None, false);
    let mut characters = exec.chars();
    while let Some(character) = characters.next() {
        match character {
            '"' | '\'' if quote.is_none() => {
                quote = Some(character);
                started = true;
            }
            _ if quote == Some(character) => quote = None,
            '\\' if quote != Some('\'') => {
                if let Some(escaped) = characters.next() {
                    argument.push(escaped.to_string());
                }
            }
            '%' => {
                let text = match characters.next() {
                    Some('%') => OsStr::new("%"),
                    Some('c') => OsStr::new(&name),
                    Some('k') => path.as_os_str(),
                    Some('i') if !icon.is_empty() => {
                        arguments.push("--icon".into());
                        OsStr::new(&icon)
                    }
                    // Files, an icon that is not there, and the codes of old versions of the format.
                    Some('f' | 'F' | 'u' | 'U' | 'i' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm') => {
                        continue;
                    }
                    _ => return Vec::new(),
                };
                added += text.len() as u64;
                if added > MAX_ENTRY_BYTES {
                    return Vec::new();
                }
                argument.push(text);
            }
            _ if character.is_whitespace() && quote.is_none() => {
                if started || !argument.is_empty() {
                    arguments.push(std::mem::take(&mut argument));
                }
                started = false;
            }
            _ => argument.push(character.to_string()),
        }
    }
    if quote.is_some() {
        return Vec::new();
    }
    if started || !argument.is_empty() {
        arguments.push(argument);
    }
    arguments
}

pub fn is_application(fields: &BTreeMap<&str, &str>) -> bool {
    fields.get("Type") == Some(&"Application")
        && fields.get("NoDisplay") != Some(&"true")
        && fields.get("Hidden") != Some(&"true")
}

fn is_shown(fields: &BTreeMap<&str, &str>) -> bool {
    fields.get("Terminal") != Some(&"true")
        // Flatpak has an inventory and a launch path of its own.
        && !fields.contains_key("X-Flatpak")
        && (!fields.contains_key("OnlyShowIn") || contains_desktop(fields, "OnlyShowIn"))
        && !contains_desktop(fields, "NotShowIn")
        && fields.get("Name").is_some_and(|value| !value.is_empty())
}

/// The folder in which the program starts.
fn folder(fields: &BTreeMap<&str, &str>) -> Option<String> {
    text(fields, "Path").filter(|folder| !folder.is_empty())
}

/// The first word, or the program that env starts after its options and variables.
/// None also for an option that is not known here. env -S holds a command line of its
/// own, and GNU env takes every short form of a long option.
fn started(exec: &[OsString]) -> Option<&Path> {
    let is_env = |word: &OsString| Path::new(word).ends_with("env");
    if !exec.first().is_some_and(is_env) {
        return exec.first().map(Path::new);
    }
    let mut words = exec.iter();
    while let Some(word) = words.next() {
        let text = word.to_string_lossy();
        if let Some(option) = text.strip_prefix("--") {
            match option
                .split_once('=')
                .map_or((option, false), |it| (it.0, true))
            {
                ("unset" | "chdir" | "argv0", false) => _ = words.next(),
                ("unset" | "chdir" | "argv0", true) | ("ignore-environment" | "", false) => {}
                _ => return None,
            }
        } else if let Some(letters) = text.strip_prefix('-') {
            let option = letters.trim_start_matches(['i', 'v']);
            match option {
                // The value is the next word or the rest of this one.
                "u" | "C" | "a" => _ = words.next(),
                _ if option.is_empty() || option.starts_with(['u', 'C', 'a']) => {}
                _ => return None,
            }
        } else if !is_env(word) && !text.contains('=') {
            return Some(Path::new(word));
        }
    }
    None
}

/// The programs of TryExec and Exec, and the folder of Path. gapplication, also after
/// env, only asks the session bus, which does not know the screen of a Workspace.
fn program_found(fields: &BTreeMap<&str, &str>, path: &Path, runs: impl Fn(&Path) -> bool) -> bool {
    let exec = arguments(fields, path);
    exec.first().is_some_and(|program| runs(Path::new(program)))
        && started(&exec).is_some_and(|program| !program.ends_with("gapplication"))
        && text(fields, "TryExec")
            .is_none_or(|program| program.is_empty() || runs(Path::new(&program)))
        // The person also has to be allowed to enter the folder, which the dot asks for.
        && folder(fields).is_none_or(|folder| Path::new(&folder).join(".").is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_an_outpost_program_makes_no_exception() {
        let listed = |line: &str, runs: bool| {
            let contents = format!(
                "[Desktop Entry]\nType=Application\nName=Stacks\nIcon=stacks\nExec=stacks\nX-Outpost-Application-ID=stacks\n{line}\n"
            );
            is_listed(&fields(&contents), Path::new("stacks.desktop"), |_| runs)
        };
        assert!(listed("", true));
        assert!(!listed("", false));
        for line in [
            "Hidden=true",
            "Terminal=true",
            "OnlyShowIn=GNOME;",
            "NotShowIn=Outpost;",
            "X-Flatpak=stacks",
        ] {
            assert!(!listed(line, true), "{line}");
        }
    }

    #[test]
    fn a_sandboxed_workspace_gets_no_folder_that_host_access_has_not() {
        let all = folders(true);
        assert!(folders(false).iter().all(|folder| all.contains(folder)));
    }

    #[test]
    fn an_entry_with_a_nul_byte_or_in_the_runtime_folder_is_refused() {
        let root = env::temp_dir().join(format!("outpost-entry-nul-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("stacks.desktop");
        for (contents, readable) in [("Exec=stacks", true), ("Exec=sta\0cks", false)] {
            fs::write(&path, contents).unwrap();
            assert_eq!(read(&path).is_ok(), readable, "{contents:?}");
        }
        fs::write(&path, "Exec=stacks").unwrap();
        let (own, link) = (root.join("own"), root.join("own/link.desktop"));
        fs::create_dir(&own).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(read_outside(&link, None).is_ok());
        assert!(read_outside(&link, Some(&own)).is_err());
        let runtime = root.join("runtime");
        fs::create_dir(&runtime).unwrap();
        fs::rename(&path, runtime.join("stacks.desktop")).unwrap();
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(runtime.join("stacks.desktop"), &link).unwrap();
        assert!(read_outside(&link, Some(&runtime)).is_err());
        // The link changes after the file was opened.
        let file = open_regular(&link).unwrap();
        fs::remove_file(&link).unwrap();
        fs::write(&link, "Exec=stacks").unwrap();
        assert!(is_in(&file, &runtime).unwrap());
        assert!(!is_in(&open_regular(&link).unwrap(), &runtime).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_empty_or_relative_data_folder_counts_as_not_set() {
        let home = Path::new("/home/outpost");
        let standard = ["/usr/local/share", "/usr/share"].map(PathBuf::from);
        let found = |data_home: &str, data_dirs: &str| {
            data_folders(Some(home), Some(data_home.into()), Some(data_dirs.into()))
        };
        for folders in [
            data_folders(Some(home), None, None),
            found("", ""),
            found("share", ""),
        ] {
            assert_eq!(folders[0], home.join(".local/share"));
            assert_eq!(folders[1..], standard);
        }
        assert_eq!(
            found("/data", "/a:b:/c"),
            ["/data", "/a", "/c"].map(PathBuf::from)
        );
        assert_eq!(data_folders(None, Some("/data".into()), None), standard);
    }

    #[test]
    fn folders_of_the_home_and_the_runtime_folder_do_not_count() {
        let root = env::temp_dir().join(format!("outpost-entry-folders-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let (home, other) = (root.join("user"), root.join("user-two"));
        for folder in [&home, &other] {
            fs::create_dir_all(folder.join("share")).unwrap();
        }
        let link = root.join("link");
        std::os::unix::fs::symlink(home.join("share"), &link).unwrap();
        let way_out = home.join("way-out");
        std::os::unix::fs::symlink(other.join("share"), &way_out).unwrap();
        // The same folder stands for the home of a sandboxed Workspace and for the
        // runtime folder, where XDG_DATA_HOME or a link can lead too.
        let both_count = |folder: &Path, excluded: &Path| {
            let home = counts(folder, Some(excluded), None);
            assert_eq!(counts(folder, None, Some(excluded)), home);
            home
        };
        assert!(both_count(&other.join("share"), &home));
        assert!(counts(&home.join("share"), None, None));
        for folder in [
            home.join("share"),
            other.join("../user/share"),
            link,
            way_out,
            root.join("missing"),
        ] {
            assert!(!both_count(&folder, &home), "{}", folder.display());
        }
        // The path of the home folder can contain a link too.
        let home_link = root.join("home-link");
        std::os::unix::fs::symlink(&home, &home_link).unwrap();
        assert!(!both_count(&home.join("share"), &home_link));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn fields_read_only_the_desktop_entry_group() {
        let contents = "[Other]\nType=Link\n\n[Desktop Entry]\nType = Application\nName=Calculator\n#Comment=Ignored\nNoEqualsSign\n";
        let fields = fields(contents);
        assert_eq!(fields.get("Type"), Some(&"Application"));
        assert_eq!(fields.get("Name"), Some(&"Calculator"));
        assert_eq!(fields.len(), 2);
    }

    #[test]
    fn package_programs_are_listed_by_the_desktop_entry_rules() {
        let listed = |contents: &str| {
            is_listed(
                &fields(contents),
                Path::new("calculator.desktop"),
                |program| program == Path::new("/bin/sh"),
            )
        };
        let entry =
            "[Desktop Entry]\nType=Application\nName=Calculator\nIcon=calculator\nExec=/bin/sh\n";
        for more in [
            "",
            "OnlyShowIn=Outpost;\n",
            "NotShowIn=GNOME;\n",
            "Path=/\n",
        ] {
            assert!(listed(&format!("{entry}{more}")), "{more}");
        }
        for exec in ["DBusActivatable=true", "Exec=/nonexistent/calculator"] {
            assert!(!listed(&entry.replace("Exec=/bin/sh", exec)), "{exec}");
        }
        for more in [
            "NoDisplay=true",
            "Hidden=true",
            "Terminal=true",
            "OnlyShowIn=GNOME;",
            "NotShowIn=Outpost;",
            "TryExec=/nonexistent/calculator",
            "Path=/nonexistent",
            "X-Flatpak=org.example.Calculator",
        ] {
            assert!(!listed(&format!("{entry}{more}\n")), "{more}");
        }
        for line in ["Type=Application\n", "Name=Calculator\n", "Exec=/bin/sh\n"] {
            assert!(!listed(&entry.replace(line, "")), "without {line}");
        }
    }

    #[test]
    fn a_command_with_gapplication_is_not_listed() {
        for (exec, expected) in [
            ("gapplication launch calculator", false),
            ("/usr/bin/gapplication launch calculator", false),
            ("env LANG=C env gapplication launch calculator", false),
            ("env LANG=C calculator", true),
            ("env -i LANG=C /usr/bin/gapplication launch x", false),
            ("env -u LANG --chdir / gapplication launch x", false),
            ("env -iu LANG -a name gapplication launch x", false),
            ("env --argv0 name gapplication launch x", false),
            ("env -C/data --unset=LANG gapplication launch x", false),
            ("env -S \"gapplication launch x\"", false),
            ("env --split-string=calculator", false),
            ("env --chd /tmp gapplication launch x", false),
            ("env -x calculator", false),
            ("env -i -- LANG=C calculator", true),
            ("env -- gapplication launch x", false),
            (
                "env - -iv --ignore-environment --chdir=/ LANG=C calculator",
                true,
            ),
            ("env -C/data -u LANG calculator", true),
            ("calculator /tmp/gapplication", true),
            ("env LANG=C calculator /tmp/gapplication", true),
            ("missing", false),
        ] {
            let contents =
                format!("[Desktop Entry]\nType=Application\nName=Calculator\nExec={exec}\n");
            let listed = is_listed(&fields(&contents), Path::new("x.desktop"), |program| {
                program != Path::new("missing")
            });
            assert_eq!(listed, expected, "{exec}");
        }
    }

    #[test]
    fn a_program_is_not_listed_when_its_folder_cannot_be_entered() {
        use std::os::unix::fs::PermissionsExt;
        let root = env::temp_dir().join(format!("outpost-closed-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let contents = format!(
            "[Desktop Entry]\nType=Application\nName=Clock\nExec=/bin/sh\nPath={}\n",
            root.display()
        );
        let listed = || is_listed(&fields(&contents), Path::new("clock.desktop"), |_| true);
        assert!(listed());
        fs::set_permissions(&root, fs::Permissions::from_mode(0o600)).unwrap();
        let closed = listed();
        // The administrator can enter every folder.
        let enters = Command::new("/bin/true").current_dir(&root).status();
        assert_eq!(closed, enters.is_ok());
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn the_first_folder_with_the_entry_decides() {
        let root = std::env::temp_dir().join(format!("outpost-entries-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let (own, system) = (root.join("own"), root.join("system"));
        let entry =
            "[Desktop Entry]\nType=Application\nName=Calculator\nIcon=calculator\nExec=/bin/sh\n";
        for (folder, more) in [(&own, "NoDisplay=true\n"), (&system, "")] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("calculator.desktop"), format!("{entry}{more}")).unwrap();
        }
        let installed = |folders: &[PathBuf]| {
            super::installed("calculator.desktop", folders, |_| true).is_some()
        };
        assert!(!installed(&[own.clone(), system.clone()]));
        // An own entry that cannot be read starts nothing either.
        fs::remove_file(own.join("calculator.desktop")).unwrap();
        fs::create_dir(own.join("calculator.desktop")).unwrap();
        assert!(!installed(&[own.clone(), system.clone()]));
        // A Sandboxed Workspace does not have the person's own folder.
        assert!(installed(std::slice::from_ref(&system)));
        let named = |name: &str| {
            let folders = std::slice::from_ref(&system);
            installed_as("calculator.desktop", name, folders, |_| true).is_some()
        };
        assert!(named("Calculator"));
        assert!(!named("Notes"), "another program has this file name now");
        fs::remove_file(system.join("calculator.desktop")).unwrap();
        assert!(!installed(std::slice::from_ref(&system)));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_program_starts_by_its_exec_line() {
        let started = |contents: &str| {
            let entry = (PathBuf::from("/apps/clock.desktop"), contents.to_owned());
            let command = command(&entry);
            std::iter::once(command.get_program())
                .chain(command.get_args())
                .map(|part| part.to_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        for (exec, expected) in [
            (r"clock --new  %U", &["clock", "--new"][..]),
            (r"clock %F %m --new", &["clock", "--new"]),
            (r#""/opt/my clock" "" 5%% %f"#, &["/opt/my clock", "", "5%"]),
            (
                r"clock --name %c --file=%k %i",
                &[
                    "clock",
                    "--name",
                    "My Clock",
                    "--file=/apps/clock.desktop",
                    "--icon",
                    "clock-icon",
                ],
            ),
            // The escapes of a text value come first, then those of the quotes.
            (
                r#"clock "a\\\\b" "\\$5" x\sy"#,
                &["clock", r"a\b", "$5", "x", "y"],
            ),
            (r"sh -c 'echo \\$1'", &["sh", "-c", r"echo \$1"]),
        ] {
            assert_eq!(
                started(&format!(
                    "[Desktop Entry]\nName=My\\sClock\nIcon=clock-icon\nDBusActivatable=true\nExec={exec}\n"
                )),
                expected,
                "{exec}"
            );
        }
        let entry = "[Desktop Entry]\nExec=clock\n";
        // Without an icon its code adds nothing.
        assert_eq!(started(&entry.replace("=clock", "=clock %i")), ["clock"]);
        for (more, folder) in [
            ("", None),
            ("Path=/opt/my\\sclock\n", Some("/opt/my clock")),
        ] {
            let entry = (PathBuf::new(), format!("{entry}{more}"));
            let command = command(&entry);
            assert_eq!(command.get_current_dir(), folder.map(Path::new));
        }
    }

    #[test]
    fn only_a_small_regular_file_is_an_entry() {
        let root = std::env::temp_dir().join(format!("outpost-entry-read-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("clock.desktop");
        assert!(
            Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        assert!(read(&path).is_err());
        fs::remove_file(&path).unwrap();
        fs::write(&path, "x".repeat(MAX_ENTRY_BYTES as usize)).unwrap();
        assert!(read(&path).is_ok());
        fs::write(&path, "x".repeat(MAX_ENTRY_BYTES as usize + 1)).unwrap();
        assert!(read(&path).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_programs_of_exec_and_try_exec_have_to_be_found() {
        let found = |lines: &str| {
            let contents = format!("[Desktop Entry]\n{lines}");
            program_found(&fields(&contents), Path::new("clock.desktop"), |program| {
                program == Path::new("/opt/my clock") || program == Path::new("clock")
            })
        };
        assert!(found("Exec=clock %U\n"));
        assert!(found("Exec=clock\nTryExec=\n"));
        assert!(found(
            "Exec=\"/opt/my clock\" --new\nTryExec=/opt/my\\sclock\n"
        ));
        assert!(!found("Exec=clock\nTryExec=missing\n"));
        assert!(!found("Exec=missing\nTryExec=clock\n"));
        for exec in [
            "",
            "clock --profile %Z",
            "clock %",
            "clock \"a b",
            "clock 'a",
        ] {
            assert!(!found(&format!("Exec={exec}\n")), "{exec}");
        }
    }

    #[test]
    fn the_codes_cannot_make_an_entry_larger_than_its_file_may_be() {
        let started = |codes: usize| {
            let contents = format!(
                "[Desktop Entry]\nName={}\nExec=clock {}\n",
                "x".repeat(1024),
                "%c".repeat(codes)
            );
            !arguments(&fields(&contents), Path::new("")).is_empty()
        };
        let most = MAX_ENTRY_BYTES as usize / 1024;
        assert!(started(most));
        assert!(!started(most + 1));
        // The path of the entry counts when it is listed, as it does at the start.
        let path = PathBuf::from("/".to_owned() + &"x".repeat(1023));
        let listed = |codes: usize| {
            let contents = format!("[Desktop Entry]\nExec=clock {}\n", "%k".repeat(codes));
            program_found(&fields(&contents), &path, |_| true)
        };
        assert!(listed(most));
        assert!(!listed(most + 1));
    }
}
