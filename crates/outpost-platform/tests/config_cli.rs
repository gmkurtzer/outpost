use std::{fs, process::Command};
#[test]
fn personal_cli_roundtrip_and_invalid_write_preserves_file() {
    if rustix::process::geteuid().is_root() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("outpost-cli-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_outpost"))
            .env("XDG_CONFIG_HOME", &dir)
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&["config", "set", "overview.settings.scroll_speed", "fast"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let result = run(&["config", "get", "overview.settings.scroll_speed"]);
    assert!(String::from_utf8_lossy(&result.stdout).contains("fast\" [user]"));
    let path = dir.join("outpost/config.toml");
    let before = fs::read(&path).unwrap();
    let info = run(&["config", "info", "overview.settings.scroll_speed"]);
    assert!(info.status.success());
    let text = String::from_utf8_lossy(&info.stdout);
    assert!(text.contains("slow, standard, fast"));
    assert!(text.contains("Default: standard"));
    assert!(text.contains("fast\" [user]"));
    assert!(text.contains("--override"));
    assert!(!text.contains("--system"));
    let missing = run(&["config", "set", "overview.settings.scroll_speed"]);
    assert!(missing.status.success());
    assert_eq!(missing.stdout, info.stdout);
    assert_eq!(fs::read(&path).unwrap(), before);
    let invalid = run(&["config", "set", "overview.settings.scroll_speed", "warp"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("slow, standard, fast"));
    assert!(
        !run(&["config", "set", "overview.settings.scroll_speed", "warp"])
            .status
            .success()
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(run(&["config", "validate"]).status.success());
    assert!(
        run(&["config", "unset", "overview.settings.scroll_speed"])
            .status
            .success()
    );
    assert!(
        String::from_utf8_lossy(&run(&["config", "get", "overview.settings.scroll_speed"]).stdout)
            .contains("standard\" [default]")
    );
    assert!(
        !run(&[
            "config",
            "--override",
            "set",
            "overview.settings.high_contrast",
            "true"
        ])
        .status
        .success()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_value_and_info_do_not_create_or_migrate_configuration() {
    let dir = std::env::temp_dir().join(format!("outpost-cli-help-{}", std::process::id()));
    fs::create_dir_all(dir.join("outpost")).unwrap();
    fs::write(
        dir.join("outpost/preferences.conf"),
        "version=1\nclock-format=12-hour\n",
    )
    .unwrap();
    for command in ["info", "set"] {
        let output = Command::new(env!("CARGO_BIN_EXE_outpost"))
            .env("XDG_CONFIG_HOME", &dir)
            .args(["config", command, "overview.settings.clock_format"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("12-hour") && text.contains("24-hour"));
        assert!(!dir.join("outpost/config.toml").exists());
        assert!(!dir.join("outpost/config.lock").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn obsolete_flags_are_rejected_and_help_advertises_override() {
    let dir = std::env::temp_dir().join(format!("outpost-cli-flags-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    for flag in ["--lock", "--system"] {
        let output = Command::new(env!("CARGO_BIN_EXE_outpost"))
            .env("XDG_CONFIG_HOME", &dir)
            .args(["config", flag, "info", "overview.settings.clock_format"])
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "obsolete flag {flag} was accepted"
        );
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("usage: outpost config [--override]"),
            "{error}"
        );
        assert!(!dir.join("outpost/config.toml").exists());
    }
    if !rustix::process::geteuid().is_root() {
        for args in [
            vec![
                "config",
                "--override",
                "set",
                "overview.settings.clock_format",
                "12-hour",
            ],
            vec![
                "config",
                "set",
                "--override",
                "overview.settings.clock_format",
                "12-hour",
            ],
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_outpost"))
                .env("XDG_CONFIG_HOME", &dir)
                .args(args)
                .output()
                .unwrap();
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("--override requires root"));
            assert!(!dir.join("outpost/config.toml").exists());
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
