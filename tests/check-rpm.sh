#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
for script in tools/rpm/build.sh tools/rpm/install.sh tools/rpm/verify.sh tools/qemu/qemu-test.sh; do sh -n "$script"; done
while IFS= read -r manifest; do
    test -f "$manifest"
    test -f "${manifest%Cargo.toml}Cargo.lock"
    grep -Fxq 'license = "Apache-2.0"' "$manifest"
done < tools/rpm/manifests
find applications crates prototypes -type f -name Cargo.toml -print |
while IFS= read -r manifest; do
    grep -Fxq 'license = "Apache-2.0"' "$manifest"
done
test -f LICENSE
test -f NOTICE
test -f THIRD-PARTY-NOTICES.md
grep -Fxq 'License:        Apache-2.0 AND MIT AND ISC AND Zlib AND Unicode-3.0 AND (Apache-2.0 WITH LLVM-exception) AND CC-BY-4.0' packaging/outpost.spec
# Exercise real staging with stand-in executables: inventory, modes and config
# must not depend on installing into the machine's live filesystem.
work=$(mktemp -d)
trap 'rm -rf "$work"' 0 HUP INT TERM
mkdir -p "$work/target/release"
for binary in outpost outpost-flatpak outpost-compositor outpost-shell outpost-greeter outpost-extensionctl \
    outpost-workspace-supervisor outpost-workspace-launcher outpost-editor \
    outpost-minesweeper outpost-pinball outpost-solitaire outpost-login-manager \
    outpost-network-broker outpost-example-extension outpost-ptyxis-scope; do
    printf '#!/bin/sh\nexit 0\n' > "$work/target/release/$binary"
done
DESTDIR="$work/root" CARGO_TARGET_DIR="$work/target" sh tools/rpm/install.sh
test ! -e "$work/root/usr/local"
test -x "$work/root/usr/bin/outpost"
# Every absolute Outpost executable referenced by a staged unit/session exists.
python3 - "$work/root" <<'PYTEST'
import pathlib, re, sys
root = pathlib.Path(sys.argv[1])
for directory in ('usr/lib/systemd/system', 'usr/share/wayland-sessions'):
    for path in (root / directory).rglob('*'):
        if path.is_file():
            for executable in re.findall(r'/usr/(?:s?bin)/outpost-[a-z-]+', path.read_text()):
                assert (root / executable.lstrip('/')).is_file(), (path, executable)
PYTEST
case "$(uname -s)" in
    Linux) test -u "$work/root/usr/bin/outpost-workspace-launcher" ;;
    *) test -x "$work/root/usr/bin/outpost-workspace-launcher" ;;
esac
test -x "$work/root/usr/sbin/outpost-login-manager"
grep -Fxq 'ExecStartPre=/usr/sbin/outpost-login-manager --prepare-sleep' "$work/root/usr/lib/systemd/system/systemd-suspend.service.d/50-outpost-sleep.conf"
test -f "$work/root/usr/lib/systemd/system/outpost-login-manager.service"
test -f "$work/root/etc/pam.d/outpost"
test -f "$work/root/usr/share/outpost/backgrounds/frontier-signal.png"
test -f "$work/root/usr/share/applications/org.resf.Outpost.Editor.desktop"
if DESTDIR=/ CARGO_TARGET_DIR="$work/target" sh tools/rpm/install.sh 2>/dev/null; then
    echo 'staging accepted live root' >&2; exit 1
fi
if [ "${1:-}" != --source ]; then
    sh tests/check-rpm-test-source.sh
    for file in outpost-test.src.rpm outpost-test.aarch64.rpm .cache/outpost-rpm/BUILD/a rpmbuild/BUILD/a build/a; do
        git check-ignore -q "$file"
    done
    test -z "$(git ls-files '*.rpm')"
    make -n rpm | grep -q tools/rpm/build.sh
    make -n srpm | grep -Fq 'tools/rpm/build.sh --srpm'
    make help > "$work/help.txt"
    for target in 'make rpm ' 'make srpm ' 'make qemu-rpm ' 'packaging/README.md'; do
        grep -Fq "$target" "$work/help.txt"
    done
    make -n qemu-rpm | grep -q 'qemu-test.sh rpm'
fi
sh tests/check-rpm-scriptlets.sh
printf '%s\n' 'RPM staging, input and artifact checks passed'
