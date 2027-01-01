%global debug_package %{nil}
Name:           outpost
Version:        0.1.0
Release:        %{?outpost_release}%{!?outpost_release:0.1}%{?dist}
Summary:        Outpost native Wayland desktop and bundled applications
# Outpost's original work is Apache-2.0. The remaining terms cover bundled
# imagery and statically linked Rust dependencies.
License:        Apache-2.0 AND MIT AND ISC AND Zlib AND Unicode-3.0 AND (Apache-2.0 WITH LLVM-exception) AND CC-BY-4.0
URL:            https://github.com/gmkurtzer/outpost
Source0:        outpost-%{version}.tar.gz
BuildRequires:  gcc make cargo >= 1.92 rust >= 1.92
BuildRequires:  pkgconf-pkg-config gtk4-devel libdrm-devel pam-devel
BuildRequires:  libinput-devel libseat-devel libxkbcommon-devel pixman-devel
BuildRequires:  systemd-devel wayland-devel mesa-libgbm-devel
# Direct resource compiler and linker inputs; do not rely on transitive devel RPMs.
BuildRequires:  glib2-devel cairo-devel libselinux-devel flatpak-devel
BuildRequires:  coreutils findutils gawk grep tar gzip python3
Requires:       systemd shadow-utils pam selinux-policy-devel policycoreutils-python-utils
Requires:       cups-client /usr/bin/timeout
Requires:       NetworkManager nftables wireplumber xdg-desktop-portal xdg-desktop-portal-gtk
Requires:       ptyxis firefox nautilus gnome-software hicolor-icon-theme
# Commands and dynamically loaded services are not inferred from ELF linkage.
Requires:       /usr/bin/gtk-launch /usr/bin/gio /usr/bin/gsettings
Requires:       /usr/bin/xdg-dbus-proxy /usr/sbin/ip /usr/bin/nmcli /usr/bin/wpctl /usr/bin/busctl
Requires:       (/usr/bin/pw-play or /usr/bin/paplay)
Requires:       sound-theme-freedesktop /usr/bin/bluetoothctl
Requires:       gsettings-desktop-schemas systemd-pam systemd-udev sssd-client
Requires:       flatpak fuse3 dbus-daemon /usr/bin/curl
Requires:       dbus-broker pipewire pipewire-alsa pipewire-pulseaudio NetworkManager-wifi
Requires:       mesa-libEGL mesa-libGLES mesa-dri-drivers dejavu-sans-fonts
Requires:       /etc/pam.d/system-auth /etc/pam.d/postlogin
Requires(pre):  shadow-utils /usr/bin/getent
Requires(post): systemd policycoreutils-python-utils selinux-policy-devel make desktop-file-utils
Requires(preun): systemd
Requires(postun): systemd desktop-file-utils

%description
The complete Outpost session: login manager, compositor, workspace isolation,
native shell, editor, minesweeper, pinball and solitaire. Installation selects
Outpost Login Manager on fresh systems and replaces GDM. Other selected
display managers are preserved. Running graphical
sessions are not interrupted; the selection takes effect on the next boot.

%prep
%setup -q

%build
export CARGO_HOME="$PWD/.cargo-home"
export CARGO_NET_OFFLINE=true
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_BUILD_JOBS="%{_smp_build_ncpus}"
while IFS= read -r manifest; do
    cargo build --release --frozen --manifest-path "$manifest"
done < tools/rpm/manifests

%install
export CARGO_TARGET_DIR="$PWD/target"
DESTDIR="%{buildroot}" sh tools/rpm/install.sh
find vendor -type f \( -iname 'LICENSE*' -o -iname 'COPYING*' -o -iname 'NOTICE*' \) |
while IFS= read -r file; do
    relative=${file#vendor/}
    destination="%{buildroot}%{_licensedir}/%{name}/vendor/${relative%/*}"
    install -d "$destination"
    install -m 0644 "$file" "$destination/${relative##*/}"
done

%check
# Verify packaging inputs, not hardware-dependent desktop sessions.
sh tests/check-rpm.sh --source

%pre
getent group outpost-greeter >/dev/null || groupadd -r outpost-greeter
getent passwd outpost-greeter >/dev/null || useradd -r -g outpost-greeter -G video,render,input -d /var/lib/outpost-greeter -s /usr/sbin/nologin outpost-greeter

%post
set -e
sh /usr/share/outpost/selinux/install-contexts.sh
update-desktop-database /usr/share/applications
# Change boot selection, not the active session. Never stop GDM or restart OLM
# from a package transaction that may itself be running inside that desktop.
systemctl daemon-reload >/dev/null 2>&1 || :
# Respect a different administrator-selected greeter, including on upgrades.
selected=$(readlink /etc/systemd/system/display-manager.service || :)
case "$selected" in
    ""|*/gdm.service|gdm.service|*/outpost-login-manager.service|outpost-login-manager.service) ;;
    *) echo "Preserving display manager $selected"; exit 0 ;;
esac
if systemctl cat gdm.service >/dev/null 2>&1; then
    systemctl disable gdm.service
fi
systemctl enable --force outpost-login-manager.service
systemctl set-default graphical.target

%preun
if [ "$1" -eq 0 ]; then
    systemctl disable --now outpost-login-manager.service >/dev/null 2>&1 || :
fi

%postun
update-desktop-database /usr/share/applications >/dev/null 2>&1 || :
systemctl daemon-reload >/dev/null 2>&1 || :
# Keep administrator configuration, account and SELinux policy on removal;
# removing a policy while a session still owns labeled resources is unsafe.

%files
%license LICENSE NOTICE THIRD-PARTY-NOTICES.md design/solar/CREDITS.md
%license %{_licensedir}/%{name}/vendor/
%doc packaging/README.md
/usr/bin/outpost
/usr/bin/outpost-*
/usr/sbin/outpost-*
/usr/libexec/outpost-example-extension
/usr/libexec/outpost/
/usr/share/outpost/
/usr/share/applications/org.resf.Outpost.*.desktop
/usr/share/icons/hicolor/scalable/apps/outpost-*.svg
/usr/share/wayland-sessions/outpost.desktop
/usr/share/xdg-desktop-portal/outpost-portals.conf
/usr/lib/systemd/system/outpost-login-manager.service
/usr/lib/systemd/system/systemd-suspend.service.d/50-outpost-sleep.conf
%dir /etc/outpost
%config(noreplace) /etc/outpost/login-manager.conf
%config(noreplace) /etc/pam.d/outpost
%config(noreplace) /etc/pam.d/outpost-smartcard
%config(noreplace) /etc/pam.d/outpost-greeter
%dir /var/lib/outpost
%attr(0750,outpost-greeter,outpost-greeter) %dir /var/lib/outpost-greeter
