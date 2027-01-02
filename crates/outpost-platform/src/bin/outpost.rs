//! Explicit personal/system configuration CLI; never a setuid helper.
use outpost_platform::config::{self, Document};
use std::{env, io, path::Path};
fn main() {
    if let Err(e) = run() {
        eprintln!("outpost: {e}");
        std::process::exit(1);
    }
}
fn run() -> io::Result<()> {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args.first().map(String::as_str) != Some("config") {
        return Err(io::Error::other(
            "usage: outpost config [--override] list|get KEY|info KEY|set KEY [VALUE]|unset KEY|validate|migrate",
        ));
    }
    args.remove(0);
    let global = if let Some(i) = args.iter().position(|s| s == "--override") {
        args.remove(i);
        true
    } else {
        false
    };
    let root = rustix::process::geteuid().is_root();
    if global && !root {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "--override requires root",
        ));
    }
    let path = if global {
        Path::new(config::SYSTEM).to_path_buf()
    } else {
        config::user_path()
    };
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    let information = matches!(words.as_slice(), ["info" | "set", _]);
    let mutating = matches!(words.as_slice(), ["set", _, _] | ["unset", _] | ["migrate"]);
    if root && !global && mutating {
        return Err(io::Error::other(
            "root writes require explicit --override; run without sudo for personal settings",
        ));
    }
    if !global && !root && !information {
        config::migrate_user(&path)?;
    }
    let system = config::system()?;
    let user = if global {
        Document::default()
    } else {
        config::read(&path, false)?
    };
    let print = |key: &str| -> io::Result<()> {
        let spec = config::describe(key).ok_or_else(|| io::Error::other("unknown key"))?;
        let (v, source) = if let Some(v) = system.values.get(key) {
            (v.clone(), "system (locked)")
        } else if let Some(v) = user.values.get(key) {
            (v.clone(), "user")
        } else {
            (
                spec.parse_value(match spec.default.as_str() {
                    "yes" => "true",
                    "no" => "false",
                    s => s,
                })?,
                "default",
            )
        };
        println!("{key} = {v} [{source}]");
        Ok(())
    };
    match words.as_slice() {
        ["list"] => {
            for s in config::registry() {
                print(&s.key)?;
            }
            for key in user
                .values
                .keys()
                .chain(system.values.keys())
                .filter(|k| k.starts_with("workspaces."))
            {
                print(key)?;
            }
        }
        ["get", key] => print(key)?,
        ["info" | "set", key] => {
            let spec = config::describe(key)
                .ok_or_else(|| io::Error::other("unknown key; use outpost config list"))?;
            print(key)?;
            println!("Accepted values: {}", spec.accepted_values());
            println!(
                "Default: {}",
                match spec.default.as_str() {
                    "yes" => "true",
                    "no" => "false",
                    value => value,
                }
            );
            println!(
                "Scope: {}",
                if spec.policy {
                    "administrator policy; root and --override required"
                } else {
                    "personal preference; root can enforce with --override"
                }
            );
            println!("Set: outpost config set {} VALUE", spec.key);
            println!("Override: sudo outpost config set --override {} VALUE", spec.key);
            println!("Remove override: sudo outpost config unset --override {}", spec.key);
        }
        ["validate"] => {
            config::read(&path, global)?;
            user.effective(&system).validate_combination()?;
            println!("Valid: {}", path.display());
        }
        ["set", key, value] => {
            let spec = config::describe(key).ok_or_else(|| io::Error::other("unknown key"))?;
            if spec.policy && !global {
                return Err(io::Error::other(
                    "Workspace authority policy requires root and --override; personal Workspace choices remain in Workspace Settings",
                ));
            }
            let value = spec.parse_value(value).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("{error}. Accepted values: {}", spec.accepted_values()),
                )
            })?;
            if !global && system.values.contains_key(*key) {
                return Err(io::Error::other("Managed by your administrator"));
            }
            config::edit(&path, global, |d| {
                d.values.insert(key.to_string(), value);
                if !global {
                    d.effective(&system).validate_combination()?;
                }
                Ok(())
            })?;
            if *key == "overview.settings.displays" {
                println!(
                    "Saved {key}; display layout applies at next login. Use Display Settings for a guarded live trial."
                );
            } else {
                println!(
                    "Saved {key}; desktop applies settings at its next configuration refresh."
                );
            }
        }
        ["unset", key] => {
            config::describe(key).ok_or_else(|| io::Error::other("unknown key"))?;
            if !global && system.values.contains_key(*key) {
                return Err(io::Error::other("Managed by your administrator"));
            }
            config::edit(&path, global, |d| {
                d.values.remove(*key);
                if *key == "overview.settings.displays"
                    && !global
                    && !d.state.iter().any(|s| s == "display-layout-migrated=yes")
                {
                    d.state.push("display-layout-migrated=yes".into());
                }
                Ok(())
            })?;
        }
        ["migrate"] => {
            if global {
                let p = outpost_platform::load_machine_policy(
                    Path::new("/etc/outpost/policy.conf"),
                    0,
                )?;
                config::edit(&path, true, |d| {
                    for spec in config::registry().into_iter().filter(|s| s.policy) {
                        if let Some(v) = p
                            .canonical()
                            .lines()
                            .find_map(|l| l.strip_prefix(&format!("{}=", spec.legacy)))
                        {
                            let v = match v {
                                "yes" => "true",
                                "no" => "false",
                                v => v,
                            };
                            d.values
                                .entry(spec.key.clone())
                                .or_insert(spec.parse_value(v)?);
                        }
                    }
                    Ok(())
                })?;
            } else {
                config::migrate_user(&path)?;
            }
            println!("Migration complete; original files retained.");
        }
        _ => {
            return Err(io::Error::other(
                "usage: outpost config [--override] list|get KEY|info KEY|set KEY [VALUE]|unset KEY|validate|migrate",
            ));
        }
    }
    Ok(())
}
