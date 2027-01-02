"""CLI changes reach the real desktop; root overrides preserve personal choices."""
import shlex
import time

BACKEND = 'system-session'


def test_configuration_reload_and_override(desktop, report):
    desktop.login()
    scratch = desktop.guest('mktemp -d /tmp/outpost-config-e2e.XXXXXX').strip()
    saved = shlex.quote(scratch + '/config.toml')
    config = '"${XDG_CONFIG_HOME:-$HOME/.config}/outpost/config.toml"'
    system = '/etc/outpost/overrides.toml'
    # Refuse administrator-owned fixtures; never overwrite an existing policy.
    desktop.guest(f'test ! -e {system} && test ! -L {system} && test ! -e /etc/outpost/overrides.lock')
    desktop.guest(f'cp {config} {saved}')

    def animations():
        return desktop.guest(
            'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus '
            'gsettings get org.gnome.desktop.interface enable-animations').strip()

    def expect(value):
        end = time.monotonic() + 8
        while time.monotonic() < end:
            if animations() == value:
                return
            time.sleep(.1)
        raise AssertionError(f'Desktop animations did not become {value}')

    try:
        desktop.guest('outpost config set overview.settings.reduced_motion true')
        expect('false')
        desktop.guest('sudo -n outpost config --override set overview.settings.reduced_motion false')
        expect('true')
        desktop.guest('if outpost config set overview.settings.reduced_motion true; then exit 1; fi')
        # Explicit fault injection: malformed policy must not replace the last valid state.
        desktop.guest("printf 'schema_version = [broken' | sudo -n tee /etc/outpost/overrides.toml >/dev/null")
        desktop.guest('if outpost config validate; then exit 1; fi')
        end = time.monotonic() + 2
        while time.monotonic() < end:
            assert animations() == 'true', 'Malformed reload changed effective settings'
            time.sleep(.1)
        desktop.guest(f'sudo -n rm {system}')
        expect('false')
        report['checks'].append('Live CLI reload, administrator override, write denial, invalid reload retention and personal-choice restoration')
    finally:
        desktop.guest(f'mv {saved} {config}; sudo -n rm -f {system} /etc/outpost/overrides.lock; rmdir {shlex.quote(scratch)}')
    desktop.logout()
