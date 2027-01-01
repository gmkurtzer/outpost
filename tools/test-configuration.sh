#!/bin/sh
# Real file permissions, CLI precedence and native managed controls.
# Only the disposable CI/test guest; refuses an existing administrator config.
set -eu
[ "${OUTPOST_TEST_DISPOSABLE:-}" = yes ] || exit 2
cli=${1:?usage: test-configuration.sh CLI SHELL_TEST_EXECUTABLE}
shell_test=${2:?}
[ "$(id -u)" != 0 ] || { echo 'Run as the disposable unprivileged test account with sudo.' >&2; exit 2; }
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
owned=yes
sudo -n "$cli" config --override set overview.settings.scroll_speed slow
sudo -n "$cli" config --override set overview.settings.high_contrast true
sudo -n "$cli" config --override set overview.new_workspace.allow_root false
"$cli" config get overview.settings.scroll_speed | grep -F '"slow" [system (locked)]'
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
printf '%s\n' 'Configuration permissions, precedence, restoration and GTK management passed.'
