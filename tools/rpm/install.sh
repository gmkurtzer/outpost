#!/bin/sh
# Stage the complete current runtime; never touch the build host's live root.
set -eu
: "${DESTDIR:?DESTDIR must point at the RPM buildroot}"
: "${CARGO_TARGET_DIR:?CARGO_TARGET_DIR must point at the shared Cargo target}"
case "$DESTDIR" in /|'') echo 'refusing an empty or live-root DESTDIR' >&2; exit 1 ;; esac
bin="$DESTDIR/usr/bin"
sbin="$DESTDIR/usr/sbin"
install -d "$bin" "$sbin" "$DESTDIR/usr/libexec/outpost/ptyxis-compat"
for binary in outpost outpost-flatpak outpost-compositor outpost-shell outpost-greeter outpost-extensionctl \
    outpost-workspace-supervisor outpost-editor outpost-minesweeper outpost-pinball outpost-solitaire; do
    install -m 0755 "$CARGO_TARGET_DIR/release/$binary" "$bin/"
done
install -m 4755 "$CARGO_TARGET_DIR/release/outpost-workspace-launcher" "$bin/"
for binary in outpost-login-manager outpost-network-broker; do
    install -m 0755 "$CARGO_TARGET_DIR/release/$binary" "$sbin/"
done
install -m 0755 "$CARGO_TARGET_DIR/release/outpost-example-extension" "$DESTDIR/usr/libexec/"
install -m 0755 "$CARGO_TARGET_DIR/release/outpost-ptyxis-scope" "$DESTDIR/usr/libexec/outpost/ptyxis-compat/systemd-run"
install -d "$DESTDIR/usr/share/outpost/backgrounds" "$DESTDIR/usr/share/outpost/extensions" \
    "$DESTDIR/usr/share/applications" "$DESTDIR/usr/share/icons/hicolor/scalable/apps" \
    "$DESTDIR/usr/share/wayland-sessions" "$DESTDIR/usr/share/xdg-desktop-portal" \
    "$DESTDIR/usr/share/outpost/selinux" "$DESTDIR/usr/lib/systemd/system" \
    "$DESTDIR/etc/outpost" "$DESTDIR/etc/pam.d" "$DESTDIR/var/lib/outpost" \
    "$DESTDIR/var/lib/outpost-greeter"
install -m 0644 design/backgrounds/*.png "$DESTDIR/usr/share/outpost/backgrounds/"
install -m 0644 design/backgrounds/summary-wallpaper.png "$DESTDIR/usr/share/outpost/"
install -m 0644 design/solar/CREDITS.md "$DESTDIR/usr/share/outpost/SOLAR-CREDITS.md"
install -m 0644 platform/extensions/*.toml "$DESTDIR/usr/share/outpost/extensions/"
for app in editor minesweeper pinball solitaire; do
    install -m 0644 applications/"$app"/data/*.desktop "$DESTDIR/usr/share/applications/"
    install -m 0644 crates/outpost-shell/resources/icons/scalable/apps/outpost-"$app".svg "$DESTDIR/usr/share/icons/hicolor/scalable/apps/"
done
printf '[preferred]\ndefault=gtk\n' > "$DESTDIR/usr/share/xdg-desktop-portal/outpost-portals.conf"
install -m 0644 platform/login-manager/outpost.desktop "$DESTDIR/usr/share/wayland-sessions/"
install -m 0644 platform/login-manager/login-manager.conf "$DESTDIR/etc/outpost/"
install -m 0644 platform/login-manager/outpost.service "$DESTDIR/etc/pam.d/outpost"
install -m 0644 platform/login-manager/outpost-smartcard.service "$DESTDIR/etc/pam.d/outpost-smartcard"
install -m 0644 platform/login-manager/outpost-greeter.pam "$DESTDIR/etc/pam.d/outpost-greeter"
install -m 0644 platform/login-manager/outpost-login-manager.service "$DESTDIR/usr/lib/systemd/system/"
install -m 0644 platform/login-manager/selinux/outpost-login-manager.fc platform/login-manager/selinux/outpost_login_manager.te platform/login-manager/selinux/outpost_login_manager.if "$DESTDIR/usr/share/outpost/selinux/"
install -m 0755 platform/login-manager/selinux/install-contexts.sh "$DESTDIR/usr/share/outpost/selinux/"

install -d "$DESTDIR/usr/lib/systemd/system/systemd-suspend.service.d"
install -m 0644 platform/login-manager/50-outpost-sleep.conf "$DESTDIR/usr/lib/systemd/system/systemd-suspend.service.d/"
