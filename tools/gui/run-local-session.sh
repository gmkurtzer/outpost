#!/bin/sh
# Execute GUI cases inside Linux itself. macOS callers SSH into their Linux VM
# and invoke this same command there; this script never starts QEMU or uses SSH.
set -eu
[ "$(uname -s)" = Linux ] || { echo 'Run this inside Linux (the local VM on macOS).' >&2; exit 2; }
[ "${OUTPOST_TEST_DISPOSABLE:-}" = yes ] || { echo 'An explicitly disposable Linux environment is required.' >&2; exit 2; }
[ "$(id -u)" = 0 ] || { echo 'Run the system-session harness with sudo.' >&2; exit 2; }
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
artifacts=${1:?usage: run-local-session.sh ARTIFACTS [--case MODULE_OR_CASE]}
shift
mkdir -p "$artifacts"
artifacts=$(CDPATH= cd -- "$artifacts" && pwd)
# A host-wide lock protects the sole real OLM/session authority.
exec 9>/run/outpost-headless-harness.lock
flock -n 9 || { echo 'Another headless session test is running.' >&2; exit 2; }
[ ! -e /run/outpost/active-session-v1 ] || { echo 'Refusing to interrupt an authenticated session.' >&2; exit 2; }
owner="local-headless-$$-$(date +%s)"
cleanup() {
    result=$?
    # logind moves authenticated children out of the service cgroup. Close the
    # exact OLM session before stopping its manager; terminating the entire user
    # would also kill a macOS developer's SSH connection.
    python3 "$root/tools/gui/cleanup_local_session.py" "$artifacts" || result=1
    systemctl stop outpost-login-manager.service || true
    loginctl terminate-user outpost-greeter || true
    rm -f /run/outpost-gui-test-owner /run/systemd/system/outpost-login-manager.service.d/headless-test.conf
    systemctl daemon-reload
    journalctl -u outpost-login-manager.service --no-pager -n 2000 > "$artifacts/olm-journal.txt" || true
    exit "$result"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
systemctl stop outpost-login-manager.service
install -d /run/systemd/system/outpost-login-manager.service.d
cat > /run/systemd/system/outpost-login-manager.service.d/headless-test.conf <<'EOF'
[Service]
ExecStart=
ExecStart=/usr/sbin/outpost-login-manager --test-headless
StandardInput=null
TTYPath=
TTYReset=no
TTYVHangup=no
TTYVTDisallocate=no
EOF
systemctl daemon-reload
printf '%s\n' "$owner" > /run/outpost-gui-test-owner
install -m 0644 "$root/tools/qemu/gui-observe.py" /run/outpost-gui-observe.py
install -d -o outpost -g outpost /home/outpost/.config/outpost
printf '%s\n' version=1 workspace-count=1 zoom-percent=100 zoom-output=1280x800 \
    reduced-motion=enabled workspace.1.profile=host-access workspace.1.root=blocked \
    > /home/outpost/.config/outpost/preferences.conf
chown outpost:outpost /home/outpost/.config/outpost/preferences.conf
chmod 0600 /home/outpost/.config/outpost/preferences.conf
# Each owned test run exercises migration from this deterministic legacy fixture.
rm -f /home/outpost/.config/outpost/config.toml
sudo -H -u outpost outpost config migrate
systemctl start outpost-login-manager.service
python3 "$root/tools/gui/local_session.py" --owner "$owner" --artifacts "$artifacts" "$@"
