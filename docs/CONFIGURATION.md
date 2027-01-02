# Outpost configuration

Outpost uses nested TOML with `schema_version = 1`:

- Personal choices: `$XDG_CONFIG_HOME/outpost/config.toml`, normally
  `~/.config/outpost/config.toml`.
- Administrator overrides: `/etc/outpost/overrides.toml`, owned by root and not
  writable by group or others. The containing directory must also be trusted.
- Precedence for each leaf: administrator, personal choice, built-in default.
  A table does not lock omitted settings. There is no separate locks table.

```toml
schema_version = 1

[overview.settings]
high_contrast = true
scroll_speed = "standard"

[overview.new_workspace]
allow_root = false
```

In the system file this example enforces high contrast, standard scrolling and
prohibits root in Workspaces. Other settings remain available. Existing personal
choices remain underneath an override and return when it is removed.

## CLI

```sh
outpost config list
outpost config get overview.settings.scroll_speed
outpost config info overview.settings.clock_format
outpost config set overview.settings.clock_format
outpost config set overview.settings.scroll_speed fast
outpost config unset overview.settings.scroll_speed
outpost config validate
sudo outpost config --override set overview.new_workspace.allow_root false
sudo outpost config --override set overview.settings.high_contrast true
sudo outpost config --override unset overview.settings.high_contrast
```

`info KEY` and `set KEY` without a value show accepted values, the default,
the current value/source, and lock/unlock examples without changing anything.
Invalid-value errors also show accepted input. `unset --override KEY` removes the
administrator override and restores the personal choice.

Root writes require `--override`; running under sudo never silently edits a user's
personal file. List/get report the effective value and its source. Unknown keys,
invalid types, unsupported values and malformed files are rejected. The CLI and
desktop coordinate atomic writes with a bounded file lock. A failed validation
leaves the previous file intact. Lists accept comma-separated IDs; booleans use
`true`/`false`. Use `outpost config list` for the authoritative key catalog.

Workspace authority keys (`overview.new_workspace.*` and `policy.*`) are
administrator policy, not a way for a user to grant authority. Existing Workspace
Settings still owns each Workspace's root/network/capability/share choices.
Allowing root in policy does not enable it in a Workspace that has root disabled.
Denying it restricts the existing sealed Workspace policy. Tightened isolation
restrictions retain the existing stop/restart enforcement path.

## Key families

- `overview.settings`: global appearance fallback (`theme`, dark/light), accent,
  Overview background, application scale (85/100/115), accessibility, scrolling,
  notifications, clock, favorites, screensavers, idle and power timers.
- `overview.settings.hot_corners`: `top_left`, `top_right`, `bottom_left`,
  `bottom_right`; each has an independent action.
- `overview.settings.shortcuts`: built-in action IDs with underscores. Values
  retain the existing hexadecimal XKB-symbol/modifier encoding; `none` disables.
- `workspaces.N`: `theme`, `background`, `rail_edge`, `rail_size` (44/56/68),
  `rail_items` (icons/labels), `layout`, `focus`, `placement`. N is one-based.
  Configuring an unused slot does not create a Workspace.
- `overview.new_workspace`: root/network/read-write-share permission, allowed
  profiles and capabilities. These are authority ceilings for Workspaces.
- `policy`: SELinux requirements, allowed screensavers and locking requirements.
- `overview.settings.displays`: complete display layout, described below.

Service-owned state remains with its owner: NetworkManager connections/secrets,
PipeWire audio state, GIO application associations, printers and Flatpak packages
are not duplicated into TOML. Existing capability policy controls access to those
operations. Login-manager/PAM service configuration is also separate from personal
desktop preferences.

## Application timing

The compositor checks desktop preferences and administrator policy once per
second. GTK reads effective values when Settings opens. Already-open controls may
need reopening to refresh their managed presentation; backend enforcement applies
regardless. Applications that only read appearance at startup need reopening.
Invalid TOML at startup is an error; an invalid reload keeps the last valid desktop
settings and rejects configuration mutations until repaired.

Display edits through the CLI apply at the next login. The GUI retains its guarded
live test/keep/revert transaction. Display layouts use an array of tables:

```toml
[[overview.settings.displays]]
name = "DP-1"
width = 1920
height = 1080
refresh = 60
rotation = 0
scale = 100
x = 0
y = 0
```

`scale` is a percentage. An empty array selects automatic hardware layout.
Connected display names and supported modes still matter; configuration does not
make unsupported hardware modes available.

## Migration and recovery

For installations from the early configuration preview, rename the administrator
file `/etc/outpost/config.toml` to `/etc/outpost/overrides.toml` when updating.
Do not overwrite an existing overrides file; merge its settings deliberately.
The personal `config.toml` is unchanged.


On first use, existing `preferences.conf` is read into the new personal file.
The original remains untouched. Workspace inventory, titles, isolation choices,
shares and remembered window sizes are retained in the internal `[state]` payload;
these are not CLI setting keys. Do not hand-edit that compatibility payload.
The compositor migrates confirmed monitor layout through its existing scale
migration path. Existing `/etc/outpost/policy.conf` remains enforced. Explicit
TOML policy leaves take precedence; unspecified leaves retain legacy policy.

```sh
outpost config migrate
sudo outpost config --override migrate
```

System migration copies the effective legacy policy into TOML without replacing
already-defined keys and leaves the original file in place. Removing a TOML policy
leaf therefore reveals any corresponding legacy restriction. Remove obsolete
legacy policy only after reviewing the migrated configuration.

To recover from a malformed edit, fix the named file and run `config validate`.
Do not replace the system file with a symlink or writable file. Keep schema_version
when editing; Outpost does not silently interpret a newer schema.
