# Using Outpost

Outpost is a native Rocky Linux desktop organized around Workspaces. A
Workspace contains applications and windows, owns its layout and appearance,
and defines the isolation boundary inherited by everything launched inside it.

## Overview and Workspaces

Overview is the spatial view of all Workspaces. Every card is the actual live
Workspace framebuffer, not a screenshot or reconstructed preview. Applications
continue running and the view remains current while Overview is open.

The top-right battery, network, Bluetooth, and audio icons open compact status
popovers. The buttons are transparent, with a highlight on hover or keyboard
focus. Bluetooth offers adapter power control; pairing is not part of this panel.

Select a live card with the pointer or use the arrow keys. Press Enter to open
the highlighted card. Opening Overview with the keyboard highlights the
Workspace you came from. Moving the pointer changes the highlight. Use Tab
to focus the Overview controls and Enter to activate a focused button.

Return to Overview from the rail or with the configured Overview shortcut.
Global Settings includes a shortcut recorder, and reserved system bindings
remain protected from conflicts. On a
trackpad supporting native three-finger swipes, swipe up to open Overview and
down to return to the most recently used active Workspace. Navigation occurs
when the fingers lift after a deliberate vertical swipe. Short, horizontal or
cancelled swipes do nothing. These gestures do not apply to touchscreens or
bypass login, locking, or open Overview dialogs.

Each Workspace independently owns:

- tiled or floating window layout;
- focus and placement behavior;
- light or dark application appearance;
- its background and background-derived accent colors;
- its name, isolation profile, network access, root policy, and folder shares;
- its private clipboard and persistence behavior when isolated.

## Copy and paste

Use Ctrl+C and Ctrl+V in ordinary applications. In Terminal, use Ctrl+Shift+C
and Ctrl+Shift+V; Ctrl+C interrupts a command and Ctrl+V quotes the next character.
An explicit copy displays a generic “Copied to clipboard” toast without its contents.
Middle-click or a three-finger touchpad tap pastes highlighted text (the primary
selection), which can differ from the clipboard copied with Ctrl+C. Touchpads
use one finger for left-click and two for right-click; three-finger tapping
requires hardware that supports it.

## Workspace profiles

### Host Access

Use Host Access for ordinary trusted work that should use the signed-in user's
normal files and persistent environment. Normal authenticated root escalation
is available only when the Workspace and machine policy allow it.

### Ephemeral

Use Ephemeral for development, testing, package inspection, or experimentation
that should feel host-like without changing the underlying system. A disposable
writable overlay covers the host root. Changes disappear when the Workspace is
removed, except for explicitly shared writable folders.

### Sandboxed

Use Sandboxed for untrusted applications and strongly bounded tasks. It uses a
read-only private root, private process and IPC views, disposable storage, a
constrained device view, and explicit sharing. Network access can be disabled
or limited without granting routes to host services, the LAN, or another
Workspace.

## Applications and windows

Outpost supports tiled and floating window management. Each Workspace keeps its
own mode and placement behavior. Fixed-size windows participate without being
stretched beyond their supported geometry.

The shell provides Applications, Files, Search, Global Settings,
notifications, locking, and system actions. First-party applications include a
native editor, Minesweeper, Solitaire, and Pinball. Installed applications are
shown alongside the built-in applications. Programs from packages and Flatpak
appear as well; packaged programs which need a terminal do not. A desktop entry in
your own `~/.local/share/applications` counts only in Workspaces with Host Access.

## Appearance and accessibility

Workspace appearance is independent. Background images drive the native palette
and accent colors used by the compositor, shell, and supported applications.
Global Settings owns the Overview and login backgrounds, display scale, input,
audio, networking, notifications, accessibility, screen saver, and power
choices.

Reduced motion and high contrast apply across the session. Outpost includes
playful compositor-owned screen savers, including Solar Journey, without using
third-party executable screen-saver plugins.

## Idle behavior and locking

Screen Saver controls the scene, preview, idle delay, lock behavior, and display
sleep. Display sleep defaults to thirty minutes. Power controls system sleep,
which defaults to Never on AC power or systems without a battery and ten
minutes on battery.

Power also offers **Sleep mode**: **Deep sleep** (the default), **Light sleep**,
and **System default**. Hibernation is not offered. Unsupported modes are omitted,
except an already selected unsupported mode remains visible but disabled with an
explanation. Such a machine sleeps in its own default mode.
Outpost reapplies the choice before each system suspend, including lid closure.
If applying or verifying it fails, suspend is aborted. System default restores
the kernel mode captured when the login manager first started; the snapshot
survives login-manager restarts within its runtime-directory lifetime.

Automatic system sleep locks first and honors operating-system inhibitors.
Waking the display never unlocks the session. Administrators may require
locking or impose maximum delays.

## Failure and recovery

Outpost makes failures visible and bounded. The session supervisor recovers
managed components, the login manager returns to a clean greeter after a user
session ends, and isolated Workspaces remove their descendant processes during
teardown. Recovery behavior is tested alongside normal startup and shutdown.

For detailed settings ownership and current limitations, see
[Settings ownership](SETTINGS-SCOPE.md).

### Identifying windows from the rail

Hover over a running application's icon to temporarily bring that window forward.
Other windows dim, and the previewed window's bright border matches the icon's
glow. Keyboard focus stays where it was. Move away to restore the previous view,
or click to focus and keep the window raised. Each window retains its own icon.

New profiles inherit the first-boot login design, or the background selected on
the login form at first sign-in. Existing saved background choices are retained.

## Installing Flatpak applications

Open **Applications**. **Your apps** starts on **Favorites** every time. Choose
**All** to browse installed apps, or search to find any installed app regardless
of the selected category. An app's options menu offers favorites and uninstall;
OS-managed apps explain why uninstall is unavailable here.

**Discover** browses the complete enabled catalog by category. Choose **See all**
or **Browse all apps**, or search across the catalog. Select an app for its
description and publisher screenshots, when provided; screenshot arrows navigate
the gallery and selecting an image enlarges it. Collections are alphabetical;
no ratings or popularity numbers are inferred from missing source data.
Choose **Install**, review the actual source, download and requested access,
then **Confirm**. **Open** launches the installed app in the current Workspace.
Installations are shared across your account; isolated Workspaces retain their
private app data.

**Updates** searches available updates and offers individual updates or
**Update all**. **Uninstall** asks for confirmation and keeps application data.
Closing the panel does not cancel a download. **Cancel operation** explicitly
interrupts pending work; completed operations may remain. Errors offer retry.

New unmanaged accounts receive Flathub on first use when no repository is
configured. **Software settings → Add source…** accepts a `.flatpakrepo` file and
asks for confirmation; **Refresh catalog** fetches new metadata. **Your account**
is the default installation scope; system-wide changes use the operating
system's authorization. Existing sources are preserved.

This is the first functional management checkpoint. Automatic update scheduling,
explicit Workspace-data deletion, authenticated enterprise-source qualification,
and the full portal compatibility matrix remain under development.

## Running applications

The rail shows one button per window. It matches the Wayland application ID
to installed Flatpak IDs, desktop window classes and themed icons. Windows
without a matching icon use the generic application symbol.

## Arrange displays

Desktop zoom, per-display zoom and application text size are personal
accessibility preferences. They remain adjustable even when administrator or
Workspace policy restricts theming. Cosmetic theme restrictions still apply.

Open **Global Settings → Display**. Select a numbered display, choose its resolution
and refresh rate, rotation and zoom, then drag it into place or enter X and Y
offsets. Refresh rates are grouped by whole Hz. Positions use desktop pixels after rotation and per-display zoom.
Displays must touch along an edge. **Arrange in row** resets the positions.
**Make primary** moves Overview, Settings and the Workspace rail.

Choose **Test layout**. Select **Keep changes** within 20 seconds or the
compositor restores the previous layout. Closing Settings or locking the session
also ends the test. Confirmed settings are stored in the user's Outpost
configuration directory in `monitors.conf`. The login screen keeps the system
layout. If the connected outputs or modes no longer match, Outpost falls back
to the system layout. Use **Refresh** after changing cables.

## Printers

**Global Settings → Printers** shows configured CUPS queues, status and pending
job counts. **Set default** selects a personal default for CUPS clients.
Printer installation remains a system administration task. Application and
Workspace sandbox permissions still determine access to printing.

## Ethernet

**Global Settings → Network** lists physical Ethernet ports managed by
NetworkManager, with link status, addresses, gateway and DNS. Use **Refresh
Ethernet** after plugging in a cable. **Connect** asks NetworkManager to
activate the device. Disconnecting requires a second click and can interrupt
remote sessions. Administrative network restrictions still apply.

## Wi-Fi connections

Open the Wi-Fi icon in the rail or Overview, or **Global Settings → Network**.
Nearby networks show signal strength and security; the connected network appears
first. Select **Connect**, enter the password if requested, and press Enter or
**Connect**. Outpost waits for NetworkManager to confirm the connection. Successful
connections are saved by NetworkManager and can reconnect automatically.

**Refresh** scans for networks. **Join hidden network…** accepts the exact network
name, security type and adapter. Open, WPA personal and WPA3 personal connections
are supported. Enterprise/certificate setup still uses administrator network tools;
existing compatible saved profiles can be activated.

Expand **Saved networks** to reconnect or forget a profile. Forgetting requires
confirmation and removes its saved credentials. Use **Disconnect** to leave the
active network without forgetting it. If a saved password has changed, forget the
profile and connect again with the new password. Cancelling a new connection removes
its newly created profile when NetworkManager remains available.

Network changes follow NetworkManager/Polkit authorization, Outpost's administrator
`network-configuration` restriction and the Workspace's existing bus access. A
hardware radio block must be released with the device's switch or airplane-mode
control. Network configuration affects the host connection, not just one Workspace.

For manual shared-password setup in a Host Access terminal:

```sh
sudo nmcli radio wifi on
nmcli device wifi list
sudo nmcli --ask device wifi connect "Office Wi-Fi"
```

Use `sudo nmtui` for a terminal menu if it is installed. The `--ask` option prompts
for the password without placing it in shell history. Wi-Fi association does not
necessarily mean Internet access; captive portals may still require browser sign-in.
