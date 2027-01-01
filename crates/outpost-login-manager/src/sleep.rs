//! Root-only suspend preparation. No socket, arbitrary writes, or shell commands.
use outpost_platform::idle::{Settings, SleepMode};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
const KERNEL: &str = "/sys/power/mem_sleep";
const ORIGINAL: &str = "/run/outpost/sleep-default";
const PREFERENCES: &str = "/run/outpost/sleep-preferences";

pub fn configure_session(
    record: &crate::supervisor::ActiveSession,
    identity: &crate::AuthenticatedIdentity,
) -> io::Result<()> {
    let config = identity
        .environment
        .get("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&identity.home).join(".config"));
    if !config.is_absolute() {
        return Err(io::Error::other(
            "session config directory must be absolute",
        ));
    }
    let path = config.join("outpost/config.toml");
    let path = path
        .to_str()
        .ok_or_else(|| io::Error::other("invalid preferences path"))?;
    let text = format!(
        "{}\n{}\n{}\n{}",
        record.uid, record.pid, record.start_time, path
    );
    if text.len() > 8192 {
        return Err(io::Error::other("preferences path too long"));
    }
    fs::write(format!("{PREFERENCES}.tmp"), text)?;
    fs::rename(format!("{PREFERENCES}.tmp"), PREFERENCES)
}

pub fn capture_default() -> io::Result<()> {
    let available = match fs::read_to_string(KERNEL) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let selected = available
        .split_whitespace()
        .find_map(|s| s.strip_prefix('[')?.strip_suffix(']'))
        .ok_or_else(|| io::Error::other("kernel sleep selection missing"))?;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(ORIGINAL)
    {
        Ok(mut file) => file.write_all(selected.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

fn bounded_file(path: &Path, uid: u32, limit: u64) -> io::Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != uid || meta.len() > limit {
        return Err(io::Error::other("invalid sleep preferences file"));
    }
    let mut text = String::new();
    file.take(limit + 1).read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(io::Error::other("sleep preferences too large"));
    }
    Ok(text)
}

fn preference_path(text: &str, record: &crate::supervisor::ActiveSession) -> io::Result<PathBuf> {
    let mut fields = text.splitn(4, '\n');
    if fields.next().and_then(|v| v.parse::<u32>().ok()) != Some(record.uid)
        || fields.next().and_then(|v| v.parse::<u32>().ok()) != Some(record.pid)
        || fields.next().and_then(|v| v.parse::<u64>().ok()) != Some(record.start_time)
    {
        return Err(io::Error::other("stale sleep preferences session"));
    }
    let preferences = Path::new(
        fields
            .next()
            .ok_or_else(|| io::Error::other("missing preferences path"))?,
    );
    if !preferences.is_absolute() {
        return Err(io::Error::other("invalid preferences path"));
    }
    Ok(preferences.to_owned())
}

pub fn prepare() -> io::Result<()> {
    use crate::supervisor::{ACTIVE_SESSION_PATH, process_start_time, read_active_session};
    // A system suspend outside an OLM-managed login is left untouched.
    if !Path::new(ACTIVE_SESSION_PATH).exists() {
        return Ok(());
    }
    let record = read_active_session(Path::new(ACTIVE_SESSION_PATH))?;
    let process = PathBuf::from(format!("/proc/{}", record.pid));
    if process_start_time(record.pid)? != record.start_time
        || fs::metadata(&process)?.uid() != record.uid
    {
        return Err(io::Error::other("stale Outpost session at suspend"));
    }
    // The login manager captures the path from its authenticated identity at
    // launch; no ptrace access to a user's /proc/PID/environ is needed.
    let session_preferences = bounded_file(Path::new(PREFERENCES), 0, 8192)?;
    let preferences = preference_path(&session_preferences, &record)?;
    let text = match bounded_file(&preferences, record.uid, 1024 * 1024) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let text = if preferences.extension().is_some_and(|e| e == "toml") {
        let user = if text.is_empty() {
            outpost_platform::config::Document::default()
        } else {
            outpost_platform::config::Document::parse(&text, false)?
        };
        user.effective(&outpost_platform::config::system()?)
            .legacy()
    } else {
        text
    };
    // Do not turn an invalid explicit value into a silent default.
    let mut mode = Settings::default().sleep_mode;
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "sleep-mode"
        {
            mode = SleepMode::parse(value.trim())
                .ok_or_else(|| io::Error::other("invalid sleep mode preference"))?;
        }
    }
    let original = bounded_file(Path::new(ORIGINAL), 0, 32)?;
    let requested = outpost_platform::idle::apply_sleep_mode(
        mode,
        original.trim(),
        || fs::read_to_string(KERNEL),
        |value| fs::write(KERNEL, value.as_bytes()),
    )?;
    eprintln!("Outpost sleep mode: {requested} (uid={})", record.uid);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_path_is_bound_to_the_exact_session() {
        let record = crate::supervisor::ActiveSession {
            uid: 1000,
            pid: 123,
            start_time: 456,
        };
        assert_eq!(
            preference_path(
                "1000\n123\n456\n/home/test/.config/outpost/preferences.conf",
                &record
            )
            .unwrap(),
            PathBuf::from("/home/test/.config/outpost/preferences.conf")
        );
        for text in [
            "1001\n123\n456\n/other",
            "1000\n124\n456\n/other",
            "1000\n123\n457\n/other",
            "1000\n123\n456\nrelative",
            "broken",
        ] {
            assert!(preference_path(text, &record).is_err());
        }
    }
    #[test]
    fn preferences_require_bounded_regular_owned_file() {
        let dir = std::env::temp_dir().join(format!("outpost-sleep-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences");
        fs::write(&path, "sleep-mode=deep\n").unwrap();
        let uid = fs::metadata(&path).unwrap().uid();
        assert_eq!(bounded_file(&path, uid, 100).unwrap(), "sleep-mode=deep\n");
        assert!(bounded_file(&path, uid, 2).is_err());
        assert!(bounded_file(&path, uid.wrapping_add(1), 100).is_err());
        assert!(bounded_file(&dir, uid, 100).is_err());
        std::os::unix::fs::symlink(&path, dir.join("link")).unwrap();
        assert!(bounded_file(&dir.join("link"), uid, 100).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
