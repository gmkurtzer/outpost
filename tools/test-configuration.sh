#!/bin/sh
# Real file permissions, CLI precedence and native managed controls.
# Only the disposable CI/test guest; refuses an existing administrator config.
set -eu
[ "${OUTPOST_TEST_DISPOSABLE:-}" = yes ] || exit 2
cli=${1:?usage: test-configuration.sh CLI SHELL_TEST_EXECUTABLE}
shell_test=${2:?}
[ "$(id -u)" != 0 ] || { echo 'Run as the disposable unprivileged test account with sudo.' >&2; exit 2; }
[ ! -e /etc/outpost/config.toml ] && [ ! -L /etc/outpost/config.toml ] &&
[ ! -e /etc/outpost/overrides.toml ] && [ ! -L /etc/outpost/overrides.toml ] &&
[ ! -e /etc/outpost/overrides.lock ] && [ ! -L /etc/outpost/overrides.lock ] || {
 echo 'Refusing to replace existing administrator configuration.' >&2; exit 2;
}
scratch=$(mktemp -d /tmp/outpost-config-test.XXXXXX)
owned=no
cleanup() {
 [ "$owned" != yes ] || sudo -n rm -f /etc/outpost/overrides.toml /etc/outpost/overrides.lock
 rm -rf "$scratch"
}
trap cleanup EXIT HUP INT TERM
export XDG_CONFIG_HOME="$scratch/personal"
"$cli" config set overview.settings.scroll_speed fast
"$cli" config set overview.settings.high_contrast false
cp "$XDG_CONFIG_HOME/outpost/config.toml" "$scratch/personal-before"
# Root may inspect choices without a flag, but writes require explicit authority.
sudo -n "$cli" config set overview.settings.clock_format | grep -F '12-hour, 24-hour'
if sudo -n "$cli" config set overview.settings.clock_format 12-hour 2>"$scratch/error"; then
 echo 'Implicit root write succeeded' >&2; exit 1
fi
grep -F 'root writes require explicit --override' "$scratch/error"
[ ! -e /etc/outpost/overrides.toml ]
owned=yes
sudo -n "$cli" config --override set overview.settings.scroll_speed slow
sudo -n "$cli" config --override set overview.settings.high_contrast true
sudo -n "$cli" config --override set overview.new_workspace.allow_root false
# Both flag positions target exactly the administrator overrides file.
sudo -n "$cli" config set --override overview.settings.clock_format 12-hour
sudo -n "$cli" config info --override overview.settings.clock_format | grep -F '"12-hour" [system (locked)]'
[ -f /etc/outpost/overrides.toml ]
[ ! -e /etc/outpost/config.toml ]
[ "$(stat -c %u /etc/outpost/overrides.toml)" = 0 ]
[ "$(stat -c %a /etc/outpost/overrides.toml)" = 644 ]
cmp "$scratch/personal-before" "$XDG_CONFIG_HOME/outpost/config.toml"
cp /etc/outpost/overrides.toml "$scratch/overrides-before"
sudo -n "$cli" config set --override overview.settings.clock_format | grep -F '12-hour, 24-hour'
cmp "$scratch/overrides-before" /etc/outpost/overrides.toml
if sudo -n "$cli" config set --override overview.settings.clock_format invalid; then
 echo 'Invalid override succeeded' >&2; exit 1
fi
cmp "$scratch/overrides-before" /etc/outpost/overrides.toml
"$cli" config get overview.settings.scroll_speed | grep -F '"slow" [system (locked)]'
if "$cli" config unset overview.settings.scroll_speed; then echo "Locked unset succeeded" >&2; exit 1; fi
if "$cli" config set overview.settings.scroll_speed fast; then echo 'Locked write succeeded' >&2; exit 1; fi
"$cli" config set overview.settings.notification_duration long
"$cli" config validate
export OUTPOST_CONFIG_TEST=1
dbus-run-session -- sh tools/test-login-splash.sh "$shell_test" configuration_tests::enforced_values_have_managed_native_controls
sudo -n chmod 666 /etc/outpost/overrides.toml
if "$cli" config validate; then echo 'Unsafe policy was accepted' >&2; exit 1; fi
sudo -n chmod 644 /etc/outpost/overrides.toml
sudo -n "$cli" config --override unset overview.settings.scroll_speed
"$cli" config get overview.settings.scroll_speed | grep -F '"fast" [user]'
# Removing one override leaves its siblings enforced.
"$cli" config get overview.settings.high_contrast | grep -F 'true [system (locked)]'
sudo -n "$cli" config unset --override overview.settings.clock_format
"$cli" config get overview.settings.clock_format | grep -F '"24-hour" [default]'
printf '%s\n' 'Configuration permissions, precedence, restoration and GTK management passed.'
