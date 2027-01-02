#!/bin/sh
set -eu
# Inspect generated packages without installing them.
source_rpm=$1
binary_rpm=$2
[ "$(rpm -qp --qf '%{SOURCEPACKAGE}' "$source_rpm")" = 1 ]
[ "$(rpm -qp --qf '%{NAME}' "$binary_rpm")" = outpost ]
[ "$(rpm -qp --qf '%{ARCH}' "$binary_rpm")" = "$(uname -m)" ]
[ "$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$source_rpm")" = "$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$binary_rpm")" ]
work=$(mktemp -d)
trap 'rm -rf "$work"' 0 HUP INT TERM
rpm -qpl "$binary_rpm" > "$work/files"
if grep -q '^/usr/local/' "$work/files"; then
    echo 'RPM must not install files under /usr/local' >&2; exit 1
fi
for file in /usr/bin/outpost /usr/bin/outpost-flatpak /usr/bin/outpost-compositor /usr/bin/outpost-shell \
    /usr/bin/outpost-editor /usr/bin/outpost-minesweeper \
    /usr/bin/outpost-pinball /usr/bin/outpost-solitaire \
    /usr/sbin/outpost-login-manager /etc/pam.d/outpost \
    /usr/lib/systemd/system/outpost-login-manager.service; do
    grep -Fxq "$file" "$work/files"
done
grep -Fxq '/usr/share/licenses/outpost/LICENSE' "$work/files"
grep -Fxq '/usr/share/licenses/outpost/NOTICE' "$work/files"
grep -Fxq '/usr/share/licenses/outpost/THIRD-PARTY-NOTICES.md' "$work/files"
grep -q '^/usr/share/licenses/outpost/vendor/' "$work/files"
rpm -qp --qf '[%{FILENAMES} %{FILEMODES:perms}\n]' "$binary_rpm" > "$work/modes"
grep -Fxq '/usr/bin/outpost-workspace-launcher -rwsr-xr-x' "$work/modes"
rpm2cpio "$source_rpm" > "$work/source.cpio"
(cd "$work" && cpio -idm --quiet < source.cpio)
tar -tzf "$work/outpost-0.1.0.tar.gz" > "$work/sources"
grep -Fxq 'outpost-0.1.0/.cargo/config.toml' "$work/sources"
grep -q '^outpost-0.1.0/vendor/' "$work/sources"
grep -Fxq 'outpost-0.1.0/packaging/outpost.spec' "$work/sources"
# Vendored cc has legitimate Rust modules under src/target/. Check project
# build directories separately from pristine dependency source paths.
if grep -Eq '(^|/)\.git/|\.rpm$' "$work/sources" ||
    grep -v '^outpost-0.1.0/vendor/' "$work/sources" | grep -Eq '(^|/)target/'; then
    echo 'source RPM contains build artifacts or Git metadata' >&2; exit 1
fi
rpm -qp --qf '%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}\n' "$source_rpm" "$binary_rpm"
printf '%s\n' 'RPM source, payload, architecture and privileged-helper mode verified'
