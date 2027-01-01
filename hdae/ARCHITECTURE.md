# Architecture

## Product boundary

Outpost is a complete Wayland session, not a theme or extension for another
desktop. Rust is the implementation language. Smithay supplies pristine-upstream
Wayland compositor building blocks. GTK 4 through gtk-rs is the first-party
shell toolkit, with libadwaita used only where it conforms to the accepted
design system. Gate 3 selects and pins exact upstream versions, protocols, and
renderer details through evidence on Rocky Linux 10 AArch64/ARM64.

## Core architecture

```text
input devices -> compositor input router -> authoritative Workspace scene
                                             |              |
                                             |              +-> hit testing
                                             +-> renderer -> Workspace framebuffer
                                                                  |       |
                                                                  |       +-> Overview scale
                                                                  +-> Work logical output scale

native shell <-> versioned shell protocol <-> compositor model
session/policy services ---------------------> typed state commands
Workspace supervisor -> Workspace isolation container -> applications/processes
```

At boot, one root-owned Outpost Login Manager system service owns the graphical
login lifecycle. It creates an unprivileged greeter PAM/logind session, accepts
bounded authentication requests from the native greeter, opens the selected
authenticated user session through PAM, and supervises the selected graphical
session. The greeter and authenticated desktop reuse the same compositor,
scene, renderer, input, token, and native toolkit paths. OLM also supervises
narrow privileged children such as the Workspace network broker; they are not
separate systemd services. No desktop process runs as root.

Login branding uses the native greeter widget as its sole rendering source. After
accepted authentication, OLM copies up to four bounded, owner-checked, branding-only
PNGs prepared before sign-in into root-owned runtime files. Authentication does
not wait for an animation cycle or poll for missing artwork. OLM reserves a free VT for the authenticated
session, sets graphics mode before activation, and activates the greeter's VT on
return. Separate logind sessions cannot overlap on the same VT. The authenticated
compositor primes its initial
scanouts and existing fade overlay with those frames, crossfading continuously
until the desktop is ready and then fading out without a minimum display time.
Reduced-motion mode stays on the first frame. Temporary branding buffers are
released after the fade. OLM retains the seat-paused
greeter until a per-login readiness token acknowledges desktop presentation, with
a ten-second bound. Login forms, credentials and Workspace pixels are not
transferred across identities. Missing/corrupt artwork uses an opaque black cover.

For disposable Linux regression runs, explicit `test-headless` builds of OLM
and the compositor use a memory output with the same scene, Pixman renderer and
input handlers. OLM opens real seatless PAM/logind sessions and retains its
normal authenticated PID/start-time record and Workspace launcher verification.
Only hardware VT allocation/activation is omitted. Default builds reject the
headless CLI. A private per-user test socket accepts physical input events and
read-only scene/capture requests; it does not execute semantic application actions.
The driver runs locally on Linux; a macOS development VM supplies Linux but is
not part of the Actions test architecture. Physical DRM/input and Rocky SELinux
qualification remain separate from the native Ubuntu Actions lane.

Every Workspace owns one complete ordered scene and one complete live
framebuffer. Wallpaper, rail, client surfaces, popups, overlays, scrims, and
modals enter that scene exactly once. Work and Overview sample the same
framebuffer. While Overview is visible, application changes in every Workspace
remain live in its view; Overview never substitutes a screenshot, cached image,
reconstruction, or independently rendered pseudo-Workspace. Input uses the same
transforms and ordering used to render it.

Desktop composition executes that same scene through either Smithay GLES or
Pixman. The optional GLES context uses GBM on the output's own DRM device,
keeps live Workspace framebuffers as textures, and draws into two scanout-capable
buffers without per-frame CPU readback. Scanout allocation uses EGL-advertised
renderable modifiers and preserves them through DMA-BUF export and KMS
framebuffer registration; implicit layout is reserved for drivers without
explicit render modifiers. Software GL, allocation/import failures
or runtime rendering errors select the retained CPU path; recovery clears the
output and damages every Workspace before resuming. Screenshots alone read back
pixels. Screensaver uploads retain one memory render buffer and texture identity,
update only for a new worker frame, and release the cache when the cover closes.
This does not change the screensaver child or its bounded pixel IPC.
Optional KMS cursor-plane support moves Outpost-owned cursor shapes without
repainting the primary plane. Client-provided cursors and unsupported hardware
retain software composition; seat pause and screensaver covers hide the plane.
Screenshot capture includes the hardware cursor. Unchanged scenes/cursors remain
idle. Smithay's existing pinned backend_gbm feature adds pristine gbm/gbm-sys and
the platform libgbm build dependency, maintained with Smithay; removing the GPU
backend leaves shared drawing and Pixman intact. Hardware performance and driver
qualification are recorded in the active gate, not inferred from compilation.

Display scaling has one compositor-owned percentage for each physical monitor,
shared by every Workspace. Global Settings selects a monitor by clicking its
diagram; there is no separate session-wide Zoom control or Workspace Display
page. Opening or re-selecting Display reloads monitor inventory; there is no
manual Refresh control. Resolution, rotation, position and scale use the same guarded monitor
transaction, with timed Keep/Revert and durable per-connector settings. New
monitors get the existing readable resolution-based default; saved choices win.
Wayland output scale and fractional preferred scale follow the monitors occupied
by each surface, choosing the larger scale for a surface spanning outputs.

Legacy session zoom is folded once into absolute monitor percentages and logical
positions. Shared edges are reconnected after integer rounding. The atomic
`monitors.conf` format marker `scale-version=2` prevents repeated multiplication;
legacy global preference keys remain readable only for migration and the old
Zoom command directs clients to Global Settings. Normal presets are 100 through
300 percent in 25-percent steps, retaining larger migrated values when needed.
The existing renderer, monitor geometry, input and output-membership paths remain
shared; no additional rendering or preview pipeline is introduced.

The shell's running-window rail is a projection of compositor-owned WindowIds,
not a process or application grouping. Each visible item activates one exact
window. Items retain window-opening order and surviving GTK buttons across
focus, title, minimize and inventory updates. Horizontal rails optionally show
window-title buttons; vertical rails always show icons. The per-Workspace
`rail-items=icons|labels` preference defaults to icons and is retained while the
rail is vertical. One native GTK strip allocates the space left by launchers
and status controls, with equal bounded slots, ellipsized labels and proportional
button scaling at extreme density. Titles and focus never influence slot width. Rail items intentionally do not show hover previews: sampling the final
Workspace framebuffer includes any occluding window, while rendering an
isolated window would create a second application-preview path and additional
work. Exact activation remains deterministic and inexpensive.

Rail context menus use native GTK popovers and compositor-validated WindowIds.
Show, minimize, maximize, restore and graceful close reuse the existing window
operations. The owning unlocked Workspace alone may issue a window action.
Kill restores/focuses the selected window, then uses a standard GTK MessageDialog
with Cancel as the default. Same-client rail transients map through the existing
Workspace modal path before shell/rail classification; they center on the focused
application and remain inside its monitor. The dialog uses GTK theme colors rather
than the transparent rail surface. Confirmation sends SIGKILL through a stable Linux pidfd: named
Wayland peers supply SO_PEERPIDFD, while inherited socket connections resolve
and recheck socket holders only within the owning Workspace's process tree.
No application-name matching or caller-provided PID is used. Missing process
identity, insufficient signal permissions, or an exited process fails closed;
there is no fallback to killing the Workspace or disconnecting its windows.

Normal window sizing is per application identity and per Workspace. A completed
user resize stores logical width/height through the existing preferences file;
normal-size memory never stores position, title, minimized/maximized/fullscreen
state, or snapped geometry. New floating windows use saved dimensions first,
then initial client geometry when supplied, then application defaults (larger
for recognized browsers). Client size constraints and the current monitor's
usable area bound the result. Fixed-size clients, parented dialogs, tiling and
explicit client fullscreen requests retain their existing handling. Each
Workspace has a bounded 256-application table; disposable Workspace teardown
clears its table. Focus, close, snap, and monitor changes do not rewrite it.

Every Workspace also owns one containerized isolation domain. Every application
and descendant process launched in that Workspace executes inside that domain.
The compositor, shell, session, and narrow privileged brokers remain outside
application containers. Gate 6 selects the precise namespaces, cgroups, SELinux,
filesystem, network, IPC, device, persistence, and sharing mechanisms from a
human-approved threat model; the implementation may not weaken the one-domain-
per-Workspace invariant. Ephemeral and Sandboxed domains begin as the signed-in
UID/GID. Root blocked clears capabilities and applies `NO_NEW_PRIVS`; root
allowed retains the operating system's normal authenticated path to real UID 0
without a user-namespace fakeroot. Ephemeral places the complete host root under
a disposable tmpfs OverlayFS upper layer, while Sandboxed retains a read-only
private root. Both keep private process, IPC, hostname, mount, network, and
constrained device views.

## Process boundaries

- **Compositor:** Wayland protocols, scene ownership, rendering, outputs, and
  input routing.
- **Login manager:** PAM authentication, trusted session selection, greeter and
  user-session lifecycle, privilege transition, correlated diagnostics, and
  recovery to a clean greeter.
- **Shell:** native controls and shell intent through a narrow protocol; it
  does not synthesize Workspace pixels.
- **Session:** component lifecycle and recovery.
- **Workspace supervisor:** creates and owns each Workspace isolation container
  and accounts for every application and descendant process within it.
- **Policy:** effective Workspace/application capability decisions outside the
  render loop.
- **Privileged brokers:** narrow, audited operations only when later gates
  authorize them.

Continuous payloads use appropriate GPU, PipeWire, shared-memory, or Unix
socket paths rather than large ordinary D-Bus messages. D-Bus is reserved for
versioned control operations.

Workspace appearance uses one semantic palette path. Each persisted Workspace
background supplies a bounded color sample from the actual bundled or imported
image pixels, which is converted into dark
canvas, rail, surface, accent, and focus tokens with a neutral fallback. The
compositor, Shell, generated GTK themes, dialogs, titlebars, borders, and panels
consume those same tokens. Each Workspace owns its background and application
appearance. Its background always determines the palette and accent. Old
Workspace theme/accent overrides are ignored and removed on save. Legacy session
appearance remains a migration default; legacy theme/accent serve Overview only. Workspace changes do not write session-wide
appearance GSettings; launch requests and generated GTK themes carry the scoped
choice. Existing applications may require reopening to adopt a changed theme. Login and Overview share Ember Reach only as a fresh-install
default; their persisted selections remain independent. Bright bundled artwork
remains explicitly selectable but is excluded from automatic Workspace
assignment.

Screensavers are trusted output layers, not plugins. Their shared scene renderer
runs in a separate unprivileged child process and returns bounded pixels only;
the compositor exclusively owns lock state, input and the opaque failure cover.
A monotonic state machine derives inactive, active, lock-pending, and
locked state from the last accepted user activity, persisted user preferences,
and a root-owned restrict-only ceiling. While active, a bounded animation
deadline stays anchored to the scene start and damages only the output layer;
renderer completion is ordinary animation damage rather than urgent input. Late
frames skip elapsed slots without resetting the clock or catch-up bursts. When
inactive, no screensaver timer or
frame loop runs. The first wake event is consumed before ordinary hit testing.
If locking is due, the existing same-user OLM PAM path remains the sole unlock
authority and failure keeps Workspace content covered.

Solar Journey navigation uses one cached, dated flight plan for camera position,
attitude, navigation labels and measured speed. Continuous viewing arcs and straight common-tangent transfers join head-on Sun
viewing, planet and moon encounters, and the final pullback. The camera keeps
the current body centered until the next destination enters view, with a brief
in-orbit look-ahead for unsuitable moon geometry, then accelerates at tangent exit.
Obstacle detours are planned before rendering rather than applied as per-frame
camera corrections. The ephemeris remains frozen for each tour and refreshes
at the next loop.

Solar Journey contains only natural bodies. Archived spacecraft assets are not
loaded. The same scene renderer serves full-screen output and settings thumbnails
in the child process. A bounded shared frame and nonblocking reply transfer only
scene pixels, never Workspace contents. Invalid replies, child exit and timeouts
retain the last opaque frame or a compositor-owned opaque cover. No automatic
restart loop runs after failure; closing the preview/session view resets it.
The child has a 2 GiB address-space limit and no inherited compositor device or
authentication descriptors. Resolved close bodies shade conservative screen bounds with at most eight row
workers within that child, sharing immutable textures. Worker count is bounded
by available CPUs; neither display dimensions nor device models are hard-coded. Large landscape and Gravity frames
use at most eight clipped row workers in the same renderer, retaining native
resolution. Scene changes release their artwork caches; allocator arenas stay
bounded under the existing address-space limit. Optional starfield and close-body shading use Smithay's pristine EGL/GLES bindings in that
same child, with capability detection and CPU fallback. It shares the dated
scene, camera, prepared photographic maps, compositing and labels. Its GPU context
is private to the child, separate from desktop composition. The child retains its 2 GiB address-space limit,
no-new-privileges setting, bounded pixel IPC and existing failure cover. GPU map
storage is bounded to two close bodies and uploads only mip levels reachable at
the current viewing distance; photographic source resolution is unchanged.
NVIDIA and Mesa AMD use the same GLES 3 shader. Device absence, unsupported
texture limits and GL errors select the CPU shader. The sky retains the original diffuse
sampling grid and world-space star catalog; point coverage is antialiased. Hardware validation is
recorded in the active gate; API compatibility alone is not hardware evidence.
This enables the EGL/GLES feature of the already pinned pristine Smithay 0.7
package (generated bindings plus dynamic library loading), owned and updated
with the compositor dependency. Removal consists of disabling that feature and
removing the optional shader module; scene and CPU rendering remain intact.

Built-in global shortcuts use one catalog and persisted binding format shared
by the compositor and native Global Settings. The compositor owns dispatch;
recording temporarily forwards keys to its authenticated settings client under
a bounded lease. Bindings cannot launch arbitrary commands. A single bounded
worker invokes existing unprivileged logind/PipeWire controls and writes explicit
user-requested screenshots from the composed output. Capture is unavailable
while locked or in the greeter; no second rendering path or privileged broker
is introduced. Sidebar panels leave the surrounding live Workspace undimmed;
actual modal and security covers remain separate.

Sleep-mode selection uses the existing global preference path and defaults to
deep suspend; hibernation is excluded. OLM captures the initial kernel selection
and the authenticated session's preference path in root-owned runtime records.
A root-only OLM command runs as systemd-suspend.service ExecStartPre, validates
that exact active session, reads bounded owner-checked preferences, and reapplies
and verifies the selected mem_sleep value on each suspend, including lid events.
Failed preparation aborts suspend and is journaled; no new service, client sysfs
permission, shell evaluation, or general privileged command endpoint is added.

Session-wide controls, including input, audio, host networking, display scaling,
clock, power, notifications, accessibility, screensaver selection and lock timing,
are owned by Overview System Settings. Workspace appearance, background, window
behavior and isolation settings remain local. The complete ownership audit is
in [`../docs/SETTINGS-SCOPE.md`](../docs/SETTINGS-SCOPE.md). Its centered dialog is a native GTK shell
client using the same settings widgets and stylesheet as Workspace Settings.
The compositor identifies its spawned process, composes its Wayland surfaces
above Overview and routes modal input; it retains preference, policy and lock
authority. The authenticated native Overview host also owns the GTK footer and Power dialog.
GTK Button supplies press/release, cancellation, keyboard focus and accessibility;
the compositor validates typed actions and administrator policy. The persistent
host reuses Settings surfaces and restores Workspace focus on exit. Client failure
removes stale surfaces and triggers a bounded restart; no custom widget fallback
is retained. Workspace creation, Isolation/shares and Capabilities use the same
native host with GTK entries, grouped profile tiles, checkboxes and asynchronous
submission. The compositor validates draft tokens, administrator ceilings and
shares before launching. Rename/context/close and notifications retain their
existing paths pending their migration checkpoints. Background
catalogs load lazily. Screensaver gallery stills are generated offline using the
existing bounded scene renderer and embedded as GResources; opening Settings never
starts a thumbnail renderer. Explicit Preview retains the live renderer path.
Preference acknowledgements and background imports run off GTK's event loop;
rejected controls restore their accepted value with visible feedback. Hardware
commands retain bounded asynchronous subprocesses and refresh after changes.
Rail placement and logical thickness are per-Workspace preferences. Newly created
Workspaces start at the bottom, including reused closed slots; explicit saved
placement survives reload. Horizontal rails show weekday, date and time inline,
while vertical rails retain the stacked clock. A native separator divides the
clock from status icons and rotates with the rail. The domain
model owns rail/work-area rectangles for all four edges; scene drawing and input
routing consume those same rectangles. GTK observes persisted settings to rotate
its containers and scale targets, without restarting the Workspace. Thickness
uses three native GTK choices: Small (44), Medium (56, default), and Large (68).
Former slider values migrate to the nearest preset. Symbolic icons retain
readable 24px main / 20px status minima and grow in even-pixel steps. GTK updates
its preferred window size after changing controls so rapid resizing settles to
the current preference. Main workflow panels anchor inward at top-left for left/top rails,
top-right for right rails, and bottom-left for bottom rails. Status panels remain
near the status/date end. The compositor clamps every popup within the work area.

A Workspace rail may expose only behavior
scoped to that Workspace; it must not present a second session-lock settings
path.

## Invariants

- Exactly one render/preview path exists.
- Overview is always live while visible and samples each Workspace's current
  authoritative framebuffer; no snapshot, screenshot, reconstruction, or stale
  substitute is permitted.
- Exactly one input/hit-test geometry path exists.
- No upstream product patches.
- No hidden Workspace presentation on the visible output.
- No periodic capture or redraw when content is unchanged.
- Screensavers execute only as bounded built-in scenes in the renderer child.
  That child receives no output contents, input, or unlock authority.
- A wake event that changes screensaver or lock state is never forwarded to a
  Workspace client.
- No global mutable selection shared across Workspaces.
- Every Workspace has one attributable application isolation container, and no
  application or descendant process silently escapes or crosses that boundary.
- No user-facing implementation begins without accepted design evidence.
- No performance claim is accepted without a fixed workload and retained trace.
- No security-sensitive action relies on ambient authority.
- OLM is the only Outpost-owned systemd system service. Greeter, compositor,
  shell, session, and privileged helper lifecycles are explicit OLM children or
  authenticated user-session descendants.
- Passwords never enter process arguments or logs, session commands are loaded
  only from validated system-owned desktop entries without shell
  interpretation, and the graphical desktop never runs as root.
- SELinux policy remains owned by the operating system and organization.
  Outpost inherits and records its session context and never invents MLS/MCS
  labels, relabels organizational data, or installs runtime allow rules.
- Optional root-owned Outpost policy is restrict-only. Its authority precedes
  user preferences and defaults, and a user cannot weaken or mask it.
- The supervisor process tree remains the current Workspace attribution,
  accounting, and teardown boundary. PAM/logind places Outpost in a root-owned
  session scope, and same-user Host Access applications can escape or rewrite
  user-delegated cgroups. Reliable cgroup membership and administrator limits
  require a later narrow privileged mechanism; best-effort grouping is not
  represented as a security boundary.

The detailed module, simplicity, performance, and test contract is in
[`../docs/ENGINEERING-CONTRACT.md`](../docs/ENGINEERING-CONTRACT.md). The shared
visual architecture is in
[`../docs/DESIGN-SYSTEM.md`](../docs/DESIGN-SYSTEM.md).

## Dependency policy

- Prefer maintained platform libraries with stable public APIs.
- Pin pristine upstream dependencies reproducibly; do not patch, fork, or
  vendor modified copies to change behavior.
- Every dependency records purpose, owner, update path, and removal cost.
- The production graph excludes libraries used only by tests or tooling.
- A new dependency must remove more complexity than it introduces.

## Open decisions

- Exact upstream Smithay version and supported protocol set.
- Renderer backend and software-rendering fallback.
- Stable shell protocol schema.
- Exact Workspace container implementation and explicit sharing mechanism.
- Process and package decomposition within the confirmed boundaries.
- Quantitative ARM64 QEMU budgets; hardware budgets follow in Gate 8.
- Multi-monitor model after the single-output core passes.

Exact dependency, protocol, renderer, shell-contract, and QEMU-budget decisions
belong to Gate 3. Workspace-container and sharing decisions belong to Gate 6;
hardware budgets and multi-monitor return to Gate 8. None may be selected
silently during implementation.

Solar frame production is requested before presentation/page-flip deferral, with
one pending/latest request per scene and a 16 ms minimum production interval.
Reduced-motion requests use a stable zero timestamp. Animation deadlines use
render start, so draw time is included in the frame budget. CPU/GPU Sun shading
shares three smoothly blended, world-fixed photographic projections to avoid
edge-on strip stretching; this is a reconstruction from the credited disc,
not a complete observational map. The flight path is unchanged.

Focused application rail items use a soft inset glow from the same workspace
palette focus token as compositor window borders. The compositor publishes focus
with window state on keyboard-focus changes, resolving the callback surface
without querying the keyboard under its lock. Unchanged state is not rewritten;
Shell retains buttons when window identities/order are unchanged and updates
focus/minimized classes in place. Minimized windows cannot be marked focused.


## Native touchscreen input
The libinput touch stream feeds a Smithay Wayland touch seat. Device-local slots
map to distinct live seat IDs. Touch uses the same scene hit tests and logical
output transforms as pointer input, without moving the mouse cursor. GTK and
application surfaces receive native down/motion/up/frame events so their own
button, scrolling and gesture handling remains authoritative. Smithay holds a
multi-contact sequence on its first surface; Outpost retains that same target.
Compositor-only Overview/notification controls reuse existing actions for a
single-finger tap released without a drag. Window move/resize requests must match
a live contact serial and its owning surface before reusing existing interactions.

Lock/unlock, Workspace transitions, disappearing target surfaces, geometry changes,
seat suspension and device loss cancel active sequences. Consumed wake contacts
remain ignored until lifted. While locked, only the authenticated locker client
may receive touch, including the interval before its surface is mapped. The pinned
Smithay 0.7 cancellation path skips already-framed slots; Outpost resubmits each
live slot's unchanged position immediately before cancellation, without an up
or activation and without patching upstream code. Advanced compositor gestures,
on-screen keyboard and multi-output device mapping are outside this first pass.

Display scale is advertised by the compositor through Wayland output and
fractional-scale protocols. Toolkit clients render at that density. Firefox
profiles must retain automatic device-pixel scaling (-1.0), not substitute the
separate application text-size preference for output scale. Host and private
Workspace profile generators share these defaults. Explicit normal density and
automatic scale in user.js reset older Outpost values on the next browser start.

Rail window hover previews live in the existing Workspace scene plan. A separate
optional preview ID changes only presentation order; committed stack, keyboard
focus, tiling and minimized state remain intact. GTK enter/leave commands are
immediate; click uses existing activation. Leaving the rail, changing view/rail,
locking or removing the target clears previews. No thumbnail or second hit-test
path is introduced. Inactive borders use muted neutral text color at low opacity;
focused borders and rail glow retain the shared bright focus token.

Volume feedback reuses the bounded hardware worker and transient notification
surface. Successful key/panel operations publish sink state for rail icons; visible
rails also make non-overlapping five-second reads for external mixer changes.
The standard freedesktop volume tick plays through pw-play with at most one
bounded playback process; mute and zero volume never trigger playback or unmute.
The RPM declares the player and sound-theme dependencies.

## Trackpad Overview gestures

Libinput's native three-finger swipe stream drives Overview up / current
Workspace down on release. A device-bound accumulator requires at least 80
normalized movement units and vertical travel 1.5 times horizontal travel;
physical direction is independent of natural-scroll preference and output zoom.
Only recognized trackpad swipe events participate; touchscreen contacts and
pointer-axis scrolling keep their existing routes. The existing set_view_mode
transition owns rendering, focus, timing and reduced-motion behavior. Last-used
Workspace selection is checked against the live active list before returning.
Cancellation, consumed wake input, locks, greeter, native Overview modals, scene
transitions and competing interactions discard the pending sequence. Existing
touch cancellation lifecycle hooks also cancel trackpad navigation on seat pause,
device removal and geometry/view changes. No new renderer or gesture dependency.

## Planned Flatpak integration boundary

Outpost owns the native Rust/GTK 4 management interface, policy presentation and
Workspace-aware discovery/launch integration. Flatpak owns package transactions,
dependency resolution and sandbox implementation. Package operations remain
outside the compositor render loop. The existing Applications experience and
shared design tokens remain authoritative. Installation scope, writable data,
portal routing, activation and enterprise enforcement require an accepted
architecture and integration proof in [the Flatpak gate](gates-todo/6.98-flatpak-application-management/GATE.md)
before implementation; existing portal dependencies alone establish no such
support. No host-launch fallback may silently bypass Workspace boundaries.

## Owner clarification: host trust and FUSE

Workspace isolation confines applications launched through that Workspace. The
owning user's host processes are trusted with access to Workspace state; host-to-
Workspace inspection is not itself an isolation defect or a Flatpak blocker.
Workspace-to-host restrictions and cross-isolated-Workspace separation remain
required. This supersedes the rejected two-way host-protection interpretation
in the 6.975 investigation.

Owner approved an "Allow FUSE mounts" capability, on by default and subject to
administrator restriction. Device exposure alone does not supply mount authority
under the existing root/capability restrictions. The Flatpak gate owns verification
and integration of capability-gated trusted mount setup; no general root access,
Flatpak replacement or upstream patch is authorized. The launcher now starts scoped
services before finalizing application privileges. Only document mount preparation
runs without the application's no-new-privileges restriction; the device is removed
before applications start. A sealed private bus configuration disables implicit
service activation. Accessibility starts before GTK. The existing supervisor owns
service teardown and closes the domain on a required service exit. Ephemeral
preserves the staged runtime mounts across its root overlay.

Private Workspace startup stages the account Flatpak installation read-only,
nosuid and nodev before hiding the host home. Services and applications receive
that staged installation path; writable application data stays in the private
home. This shares package availability, not an installation-management service.
The normal host user remains the installation owner; inventory, transaction and
launch UI integration still belongs to the open Flatpak gate.

The native application manager now uses an on-demand, unprivileged
`outpost-flatpak` worker linked to pristine libflatpak 0.7.0. Its GLib 0.21
stays outside the GTK shell's GLib 0.22 process. Direct inherited pipes carry
versioned, bounded records, progress and explicit consent/cancellation; there
is no public worker socket or shell command evaluation. Flatpak owns dependency
resolution, signatures and transactions. quick-xml 0.41.0 parses bounded AppStream
catalogs; GIO handles gzip. Outpost integration maintainers own updates to these
pinned adapters and lockfiles. Removing the adapters removes native management,
not the existing application renderer or Workspace supervisor. The bundled Flathub
repository descriptor comes from https://dl.flathub.org/repo/flathub.flatpakrepo;
its signing key is used through Flatpak's normal signature verification.

A validated installation scope and full application ref reach the existing
supervisor. Flatpak uses the existing Workspace-named Wayland socket; compositor
attribution still requires the connecting process's supervisor ancestry. The
session user creates the empty account store before private Workspace setup,
allowing later installs to appear through the existing read-only mount. No
host-launch fallback or document-portal privilege change is introduced here.

## Automatic Settings inventory and feedback

Display, Ethernet, printers and audio reload on page entry and sidebar selection.
There are no manual Refresh controls. Wi-Fi reads live NetworkManager state every
four seconds only while mapped, pausing during connection forms and operations.
Background replies are discarded after foreground changes; unchanged snapshots do
not rebuild the list. Active radio scans are rate-limited to thirty seconds while
ordinary state reads remain on the four-second cadence. Unmapping cancels the timer.

Settings operation failures use the existing compositor application-notification
command and toast renderer, dispatched off the GTK thread. Identical repeated
errors are suppressed for thirty seconds. No shared error banner occupies space
above the settings pages. A page may retain a useful unavailable-service state.

Software inventories reload on entry. Discover updates enabled sources' stale
AppStream metadata automatically (hourly), retaining cached metadata when offline.
Missing-catalog failures have a one-minute retry backoff. This does not enable
sources or authorize installation. Catalogs and transactions retain their existing
asynchronous worker, cancellation and authorization paths.

## Wi-Fi configuration

The rail, Overview and Global Settings share one native GTK Wi-Fi panel. Existing
GIO performs asynchronous calls to NetworkManager on the system bus, preserving
Workspace D-Bus filtering and Polkit authority. No privileged service, new runtime
dependency, permissive authorization rule or command-line secret is introduced.
NetworkManager owns profiles and credentials. Requests have five-second D-Bus
limits; inventory collection and activation have separate deadlines. Activation
is successful only after the active connection reports the activated state.
Cancellation/failure deactivates the requested connection and deletes a newly
created profile; existing saved profiles remain. Service loss can prevent cleanup
and must remain visible as an error rather than a confirmed cancellation.
The shell checks root-owned machine policy again before each mutating request.
Tests inject a private D-Bus connection only in test builds; production has no
alternate bus endpoint configuration.

## Desktop reset ownership

OLM service stop hooks explicitly clean the registered session because PAM/logind
moves it out of the service cgroup. Cleanup records descendant identities before
teardown, requests termination, and removes remaining application descendants
even when they use independent process groups. Workspace supervisors consume
SIGTERM through their existing signal event loop and run descendant cleanup.
The compositor retains an exclusive runtime-directory lock before touching shared
control sockets or inventories; a second owner fails without disturbing the first.
Overview visibility for drawing is independent of scene-modal input exclusion, so
menus and confirmations do not erase persistent footer/status controls.

## Unified configuration

Gate 9 introduces a typed TOML registry in outpost-platform. System leaves in
`/etc/outpost/overrides.toml` override personal leaves in the XDG configuration file;
presence is enforcement, not an administrator default. Omitted sibling leaves
remain user-controlled. The root CLI uses explicit `--override`, and desktop writes
preserve saved personal values beneath overrides. Existing Workspace sealing and
supervision enforce authority policy; GTK managed rows are presentation only.
Existing service-owned data stays with its service. See
[configuration](../docs/CONFIGURATION.md) for keys, migration and timing.

The configuration adapter pins the upstream `toml` parser/writer (1.2.3) and
`rustix` (1.1.6) filesystem/process APIs. TOML supplies strict typed nested
serialization; rustix supplies safe advisory locking and effective UID checks
without local unsafe code or command invocation. Outpost integration maintainers
own their updates and lockfiles. Removing these adapters requires replacing the
configuration format/atomic coordination, not the compositor or GTK renderer.
