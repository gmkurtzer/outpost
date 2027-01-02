# Active: unified configuration

Owner further requested `/etc/outpost/overrides.toml` for administrator values.
On the next demo deployment, move the existing administrator preview file to this
new name before restarting; preserve its values.

Owner CLI feedback implemented: `--override` replaces `--system`; `info KEY` and
`set KEY` without a value describe accepted input, default and effective source
without writing. Platform tests, strict Clippy and real permission/GTK checks
passed on isolated Rocky VM. This follow-up is not yet on the demo VM.

Owner approved [Gate 9](gates-todo/9-unified-configuration/GATE.md) on
`hdae/unified-configuration`. Typed TOML registry/CLI, desktop persistence and
reload, Workspace policy, managed controls and migration are implemented.
Core and affected native suites and strict Clippy pass. The real OLM session
configuration override/failure/restoration test passed in 11 seconds. Complete
release build and staged install passed on isolated Rocky VM 2223.
Final ordinary appearance persistence passed in 19 seconds; real-permissions
and native GTK reruns passed.
The gate manifest owns detailed evidence and limitations. Next: owner review and explicit authorization to publish the dedicated branch/PR. Owner subsequently authorized demo VM redeployment: RPM
`0.1.0-0.1.git553a7b285126.el10.aarch64` installed on port 2222; login manager
active and running binary matches installed file; greeter running; configuration
validates. RPM staging fixture corrected in signed commit `553a7b2`. No publication,
merge or laptop deployment authorized. Active skill discovery:
`.agents/skills/hdae-development/SKILL.md`; complete reload required after context
shift. Older checkpoints below are historical.

# Login startup delay and looping branding

Removed OLM's fixed 3.4-second post-authentication sleep and up-to-three-second
artwork polling. The greeter prepares up to four branding-only PNGs before sign-in;
OLM validates and transfers them without waiting for an animation cycle. The
greeter departure animation now keeps looping, and the desktop's existing cover
crossfades the transferred frames while shell startup is pending. Existing rail
readiness triggers the desktop fade immediately; reduced motion remains static.
Temporary full-output branding buffers are released after the fade.

Verification: Rocky greeter unit tests (16), login-manager tests (44), native GTK
splash regression (including all four distinct exported images and continued
cycling after 3.4 seconds), focused compositor handoff/fade tests, and strict
Clippy for greeter/login-manager/compositor passed. Live login timing and visual
acceptance remain pending; this change has not been deployed to the demo VM.

# Rail kill confirmation correction

Replaced the rail-anchored confirmation popover with a stock GTK MessageDialog.
The selected app is restored/focused first; same-client rail transients now use
existing compositor modal handling before rail classification, centered over the
app and clamped to its monitor. Cancel is the default; only explicit confirmation
sends SIGKILL. The dialog keeps GTK theme colors and standard destructive styling.
A transient whose app disappears is closed rather than classified as another rail.

Verification: native GTK icon/label menu and modal confirmation test passed in
an isolated Rocky/Weston display; native capture inspected. Three focused dialog/
placement tests, all 36 token tests, and strict shell/compositor Clippy passed.
The live VM desktop has not been redeployed with this correction or the preceding
softer highlight change; live compositor visual acceptance remains pending.

# Rail window context menus

Owner requested right-click menus on running icons and labels, and explicitly
specified SIGKILL for Kill. Implemented in the primary `./outpost` checkout on
`fix/rail-stability-and-labels`. No push or live-VM deployment requested for this
addition yet; the prior spacing fix was deployed and owner-verified.

Native GTK popovers offer Show window, Minimize, Maximize, Restore size, Close
window, and Kill application. Kill uses a separate confirmation popup with
Cancel focused. Commands identify the exact WindowId and require the unlocked
owning Workspace; stale windows and unsupported sizing return errors.
Force termination pins actual Wayland peers with Linux pidfds. Named peers use
SO_PEERPIDFD; inherited socket owners are resolved inside the Workspace process
tree, pinned, and rechecked before SIGKILL. No app-name matching, arbitrary PID
input, process-group kill, or Workspace termination fallback is used.

Verification: Rocky compositor suite passed 331 tests (15 optional ignored),
shell suite passed 86 (36 optional ignored), followed by the final four targeted
process/authorization tests and native GTK menu/confirmation test. Strict
compositor and shell Clippy passed. Native checks cover exact command dispatch,
icons and labels, and cancel-versus-confirm kill. Process tests kill disposable
fixtures and preserve a neighboring process; named-peer and stale-handle cases
are covered. Physical sandbox-policy and live desktop interaction remain for
owner validation; permission failures are reported without a fallback.

# Per-Workspace normal window sizes

Owner approved remembering normal dimensions per application and Workspace,
without restoring maximized/minimized/fullscreen/snapped state. Implemented as
bounded maintenance on `fix/rail-stability-and-labels`; no publication or
installed-session deployment is authorized. Active skill:
`.agents/skills/hdae-development/SKILL.md`; reload it and this checkpoint after
any context shift.

The compositor records logical width/height once after an actual user resize,
through both client-requested and compositor-border resize release paths. It
requires a normal, visible, floating, non-fullscreen, resizable window and a
bounded application identity. Closing, moving, maximizing, snapping, fullscreen,
or changing monitors does not overwrite saved dimensions. New floating windows
prefer saved dimensions, then initial client geometry when available, then a
larger browser default (80% width / 85% height, capped at 1440x960) or the existing
912x600 general default. All sizes obey current work-area bounds and client
limits. Fixed-size clients, parented dialogs, tiling and explicit app fullscreen
requests retain their existing handling; no window state is persisted.

Preferences use one bounded 256-app table per Workspace, with encoded app IDs
and dimensions only. Disposable Workspace teardown clears its table. Old
preferences migrate naturally to empty tables; invalid sizes/IDs are ignored.

Verification: all 328 compositor tests passed on Rocky ARM64 (15 existing
optional tests ignored), including five new regressions for defaults, preferred
size precedence, monitor/client bounds, state exclusions, bounded storage and
per-Workspace preference round trips. Strict all-target compositor Clippy and
formatting pass. VM logs: `/tmp/window-size-tests.log`,
`/tmp/window-sizing-full.log`, `/tmp/window-sizing-clippy.log`.
No live browser/terminal session was redeployed or visually qualified in this
step. Next: owner reviews and authorizes publication/deployment.

---

# Overview rail logo accent

Owner requested the Outpost logo's gentle yellow glow on the Overview button's
upper-right square. The embedded 24px icon now uses a full-color SVG so GTK
preserves the brand's #FFB12D outline and soft Gaussian glow; the other three
outlines use the logo's ivory. Geometry, button size and activation are unchanged.
The existing six focused icon checks pass, and the native rail regression passed
on private Rocky/Weston. Inspected capture:
`/tmp/outpost-overview-logo-rail.png`; VM log `/tmp/overview-logo-review.log`.
Committed with the rail changes on `fix/rail-stability-and-labels`; no push or
installed-session deployment. Next: owner review/publication direction.

---

# Stable rail order and optional labeled buttons

Owner requested that clicking running-window icons never reorder them, plus an
optional Windows-style labeled-button mode on horizontal rails that shrinks to
fit. Bounded maintenance on `fix/rail-stability-and-labels`, based on main
`59bd1b4`; no push, PR, merge, or installed-session deployment is authorized.
Active skill: `.agents/skills/hdae-development/SKILL.md`; reload it and project
records after a context shift.

Cause: the shell consumed compositor stacking order directly. The previous
opening-order correction existed on `fix/stable-rail-order` (`2fabc08`) but was
not in main. Commit `8930c65` carries it forward and preserves surviving GTK
buttons when windows open/close, rather than rebuilding the entire strip.

The display option uses the existing per-Workspace preference/control path:
Workspace Settings > Running windows > Icons / Labeled buttons. Icons remain
the default. Labels use window titles, with an unnamed-window fallback. Left
and right rails hide this option and render only icons, while retaining the
saved horizontal preference. One native GTK strip divides the space remaining
after launchers and status controls into equal bounded slots. Labels ellipsize;
at extreme density the same GTK buttons scale with their native hit targets.
No focus/title-dependent sizing, polling, preview, or alternate hit-test path.

Evidence on the isolated Rocky ARM64 development VM:
- Shell: 86 passed, 35 optional GUI tests ignored in the unit run.
- Compositor: 323 passed, 15 optional tests ignored.
- Complete `tools/test-settings-ui.sh` passed, including the new native rail
  regression; that regression is now part of the existing PR/main CI lane.
- Final rail regression passed again on a private 1280x800 Weston display:
  stable widget identities/bounds after reversed stacking/focus, preserved
  survivors on open/close, 40/200-window fit and native pointer picking,
  all four edges, and icon/label switching. The broader run used 3200x2000.
- Tokens: 36 tests passed on the host. Strict Shell Clippy and formatting pass.
- Host full Shell run cannot run the existing D-Bus session-lock test because
  macOS lacks its service executable; the complete Rocky Shell run passes.
- The isolated VM has an existing accessibility-bus service permission warning;
  these are GTK layout/input assertions, not an AT-SPI qualification claim.

VM evidence: `/tmp/rail-shell-final.log`, `/tmp/rail-compositor-tests.log`,
`/tmp/rail-ui-tests.log`, `/tmp/rail-ui-final.log`, and `/tmp/rail-ui-final/`.
Host-inspected native captures: `/tmp/rail-labeled-buttons.png` and
`/tmp/rail-labeled-buttons-crowded.png`. No live laptop/VM session was replaced.
Next: owner reviews the local implementation; publication remains unrequested.

---

# PR 83 CI repair

Owner authorized repairing the failed/slow checks and pushing the PR branch.
Keep GitHub-hosted Ubuntu for headless execution: the briefly requested Rocky
container migration was withdrawn to avoid unnecessary infrastructure. Rocky RPM
builds and separate SELinux/hardware qualification remain unchanged.

Run 52994525280 failed primary-selection Terminal paste; the GUI step took
655.51 seconds and the desktop job 14m28s. Explicitly publish primary paste enabled
for host and private Workspace GTK settings; newer GNOME defaults disable it.
The regression now seeds that disabled setting before login.

Reuse bounded read-only AT-SPI observers per user/session rather than spawning
Python/GI for every poll; refresh widget caches and retire helpers at session/bus
changes. Run 53000987769 exposed an additional observer lifecycle bug: the AT-SPI
bus closed while its containing user-session bus retained the same inode. The
greeter was visibly ready, but the helper returned a root-level connection error
as a partial tree. Such errors now retire the worker; the existing bounded
greeter-readiness check can reconnect. A deterministic transport regression
reproduces the closed connection. No failed GUI case is retried or suppressed.
The disabled-paste fixture now uses the existing user bus instead of opening a
second dconf writer; the latter could leave the existing settings service stale.

Rocky: all 30 GUI cases passed (595.61s); the strengthened disabled-paste case
passed separately (15.97s); the private Workspace settings unit test passed.
After correcting the observer and fixture, overview/logout plus both clipboard
cases passed together (48.63s); all 32 harness unit tests passed.
Ubuntu: native/component, harness and RPM checks passed at abc13a2; desktop
verification needs the observer correction rerun. The compositor opt-level=3
experiment saved 16 seconds of execution but added about 20 seconds compiling;
remove it and preserve the previous test profile. The five-minute target remains
unmet; full-session startup/teardown and build/install costs remain material.

Run 53004034048 passed observer lifecycle checks but still timed out on primary
paste. Diagnostic run 53012835745 passed all checks (30 GUI cases, 564.05 seconds)
and confirmed both GTK and GSettings primary paste enabled in Terminal. Its extra
client initialization changed timing. The permanent test correction observes the
actual selected text through AT-SPI before opening Applications: acknowledging a
keyboard event does not mean GTK has finished Select All. Remove the temporary
client/settings probe and compositor diagnostics so they cannot mask this race.

Active skill: .agents/skills/hdae-development/SKILL.md, maintenance; reload it and
this checkpoint after context changes. Next: push the selection-readiness change
and monitor its complete CI run until passing. No merge or laptop deployment.

# Combined RPM and clipboard PR delivery

Owner authorized one PR containing the tested RPM publishing/path fixes and
clipboard/touchpad changes. Combined on `fix/rpm-publishing-and-clipboard`;
the earlier delivery restrictions below record their original checkpoints.
Push and PR creation are authorized; merge and laptop deployment are not.
The merge retains /usr installation verification and named pointer-button input
in the same GUI driver. Prior component evidence is recorded below; CI will
validate the combined branch.

# Main-branch RPM publication and /usr runtime installation

Owner requested fixing the stale laptop RPM repository urgently and moving all
packaged executables from /usr/local into /usr. The publishing workflow was only
on `poc/rocky-rpm-repository`; main had no RPM workflow. Merge current main
548d87f into that POC branch, restrict automatic builds and Pages publication to
main, and retain manual build dispatch plus unsigned /repo/ publication for both
native ARM64 and x86_64 runners. Live read-only GitHub checks confirm Pages uses
Actions and its environment permits main. Publishing still requires an authorized
push/merge; neither has been performed.

Runtime migration covers package staging/inventory, OLM service and sleep helper,
session entry, privileged launcher, trusted runtime PATH, SELinux context rules,
and native/QEMU harness contracts. Rocky SELinux canonicalizes /usr/sbin policy
paths to /usr/bin even with separate directories: install canonical context rules
and restore labels on the actual /usr/sbin executables. No live laptop changes.

Evidence: packaging staging/scriptlet and QEMU contract checks passed; 12 session
harness tests and 36 Linux OLM library tests passed. The privileged launcher and
all runtime products built on Rocky ARM64. Real DNF fixture installs/upgrades for
both architectures passed, including removal of old /usr/local payload files.
The final /usr-only candidate passed GUI bad-password rejection, login, Editor
launch/close and logout (15.05 seconds) after verified old test binaries were
removed. OLM and broker SELinux labels matched their intended types. Workflow
YAML parses. Full dual-architecture production RPM builds and Pages publication
will run after the workflow is merged; fixture tests do not claim that evidence.

# Traditional primary-selection paste and touchpad tapping

Owner confirmed that middle-click and three-finger tap should paste highlighted
text, independently of explicit Ctrl+C copies. Preserve the existing Wayland
primary-selection path. Enable libinput tapping with the standard left/right/middle
mapping on tap-capable devices; no synthetic keyboard paste or clipboard syncing.
Extend the test-only pointer input protocol with validated button names and add
an automatically discovered GUI regression for actual middle-button paste.

Evidence: real Editor-to-Ptyxis Ctrl+Shift+V and primary-selection middle-click
checks both passed (30.46 seconds combined), with different explicit clipboard
and highlighted contents. The first middle-click attempt targeted the wrong
floating window; the final test resolves Terminal geometry from compositor
observation. Linux pointer-input unit test, 26 harness tests and strict compositor
Clippy passed. Physical three-finger recognition remains for laptop validation;
the headless test validates the resulting middle-button event and paste path.
No laptop deployment or GitHub push performed.

# Clipboard feedback and Terminal paste regression

Bounded maintenance on `fix/clipboard-transfer`, based on main `548d87f`.
Owner reported browser-to-Terminal paste failure, then confirmed using Ctrl+V
without Shift. Preserve Ptyxis standard Ctrl+Shift+V behavior and primary-selection
middle-click semantics. No transfer failure has yet been reproduced with the
correct shortcut. Add a generic explicit-copy toast, including the Terminal paste
shortcut; never include clipboard contents. Add cross-client Editor-to-Ptyxis GUI
coverage, with a unique output file and exact text verification. Browser-specific
manual validation remains separate from this native protocol regression.

Verification in an isolated Rocky VM on SSH 2223: 10 clipboard unit tests and
26 harness unit tests passed. The new native cross-client GUI regression passed
in 14.9 seconds. A VM-only Firefox variant passed in 18.8 seconds after allowing
its initial window to become ready; Firefox is not a dependency of the CI lane.
Both use Ctrl+Shift+V and verify actual terminal input against exact fixture text.
Initial receiver attempts raced asynchronous paste with Return and captured
bracketed-paste delimiters; the committed receiver explicitly configures its TTY,
announces readiness, and waits for bytes without executing copied text.
The captured native UI showed the generic copy toast; its detail was shortened to
fit the existing notification width. Final clipboard tests and strict Clippy passed.
Evidence: VM /tmp/clipboard-verified/result.json and /tmp/clipboard-final-tests.log.
Existing demo and laptop are unchanged. No transfer defect was reproduced with
the standard shortcut, and no shortcut remapping was introduced. No push/PR authorized.
Active skill: `.agents/skills/hdae-development/SKILL.md` (bounded maintenance);
reload after context shift. No gate opened or closed.

# VM memory and combined PR delivery

Owner requested more VM memory after a confirmed OOM kill of the isolated
screensaver renderer. Makefile and direct QEMU harness defaults are now 16384 MiB
(previously 8192); OUTPOST_QEMU_MEMORY remains overridable. Applies on next VM
launch; the running VM was not restarted. Renderer retry behavior is unchanged.
The combined PR includes the accumulated Settings, display, screensaver selection,
session lifecycle and Overview maintenance changes.

# Session reset, rail state and Overview controls

Owner requested fixing leftover Firefox processes after desktop resets, transient
stale rail icons, and disappearing Overview footer buttons. Bounded maintenance
on `fix/session-reset-and-overview`, based on `b74b7f8`; owner authorized publishing all accumulated changes as a PR.
Merge remains unapproved.

Implemented in signed commits `f71315c` and `05fcff8`: explicit OLM ExecStop and
ExecStopPost cleanup for desktops outside the service cgroup; exact-identity
application descendant cleanup across independent process groups; bounded leader
termination; graceful SIGTERM handling in Workspace supervisors. A lifetime
compositor runtime lock prevents concurrent owners from replacing sockets or
publishing competing inventories, and startup clears the old window inventory.
Overview drawing stays visible during scene menus/confirmations while input remains
blocked; persistent footer/status windows reject close requests. Power dialogs
remain dismissible. The native test now distinguishes existing error notifications
from actual user actions.

Evidence: Linux login-manager library 35 passed; Workspace supervisor 19 passed;
focused compositor ownership/native-shell tests 5 passed. Strict Clippy passed for
all four modified packages. RPM service/scriptlet checks passed. Native GTK/VNC
Overview interaction test passed, including close protection, press/release,
cancellation, keyboard traversal, Power dismissal and rejected restart feedback.
The initial full compositor run was stopped during unrelated expensive cosmic
renderer tests; only the focused compositor checks are claimed. Accessibility-bus
activation remains unavailable in this VM; pointer/key tests used the existing
private Weston/VNC driver, not AT-SPI.

Deployed the four tested candidate binaries and systemd unit to the running demo
VM (SSH 2222); backups are in `/var/tmp/outpost-before-session-reset`. This is a
candidate binary deployment over the installed RPM, not a newly built RPM.
Removed six verified abandoned desktop scopes (19, 44, 57, 74, 122, 160); logind's
terminate request left them alive, so targeted systemd scope kills completed cleanup.
Then tested a fresh login, Firefox launch, another service restart with Firefox
open, and another login/browser launch. The old compositor and Firefox PIDs both
exited. A duplicate compositor was rejected without changing the live socket inode.
Firefox's native close removed its inventory entry and its rendered rail icon.
Actual QMP captures confirmed the Overview footer remains visible with a workspace
context menu open. No Firefox profile or user data was deleted.

Logs: VM `/tmp/outpost-reset-{manager-full,supervisor,focused,clippy,overview}.log`
and `/tmp/outpost-reset-shell-clippy.log`. Source/test staging is
`/tmp/outpost-reset-src`. Next: owner visually verifies the updated VM; no further
code is pending; publish the accumulated branch for review. Active skill `.agents/skills/hdae-development/SKILL.md`;
reload it and authoritative project records after a context shift. No gate opened
or closed by this maintenance.

---

# Automatic Settings updates and toast feedback

Owner approved removing remaining GUI Refresh controls, reloading on page entry,
checking visible Wi-Fi every 3–5 seconds, and replacing the layout-shifting global
error banner with a toast. This is bounded maintenance on
`fix/screensaver-default-and-random-selection`; no publication is authorized.

Implemented: Ethernet, printers and audio reload on mapping/sidebar selection;
Wi-Fi reads every four seconds while mapped, pauses for forms/operations, ignores
obsolete replies and avoids rebuilding unchanged lists. Active scans have a
thirty-second limit. Software inventories reload on entry and enabled catalogs
update hourly with cached offline fallback and missing-catalog retry backoff.
Shared Settings failures use the existing compositor toast command off-thread,
with duplicate-error suppression and no header banner. Scroll restoration now
waits for GTK layout, protecting reopening after the cleanup.

Evidence: strict Shell Clippy on macOS/Linux and Flatpak Clippy on Linux passed;
Linux Shell unit suite 80 passed / 34 optional tests ignored; Flatpak 5 passed.
Twenty-three native GTK interaction checks and four Settings layout reviews
(compact, standard, high-DPI and managed) passed on private Weston. Checks cover
nonblocking toast delivery and unchanged page bounds, rollback after rejected
changes, automatic Wi-Fi scans, preserved password forms, zero hidden polling,
page-entry catalog reloads despite cached data, and absence of Refresh buttons.
Native Printers capture inspected: no top error banner or Refresh control.
The test fixture now accepts toast commands separately from shortcut commands;
an obsolete Display-menu assertion was aligned with approved diagram selection.
AT-SPI activation is blocked by the VM's existing service permissions; these
checks establish native GTK behavior, not assistive-technology qualification.

Deployed source commit `e722ffa` through `make qemu-redeploy`: installed
`outpost-0.1.0-0.1.gite722ffac7b11.el10.aarch64`, restarted the session, and verified
the active login-manager service plus compositor, greeter and manager executable
identity against installed files. The initial package build hit the VM memory
limit; the retry succeeded with temporary 4 GiB build swap, now disabled/removed.
Deployment logs: `/tmp/outpost-auto-settings-redeploy-retry.log` on the host;
UI/unit/catalog evidence: `/tmp/outpost-auto-settings-*.log` and
`/tmp/outpost-auto-catalog-test.log` in the VM. No code changed after deployment.
Next: owner evaluates the restarted VM. This final checkpoint update is documentation
only; no push or merge has been performed.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload it and project
records after any context shift. No new gate is opened or closed by this work.

---

# Display inventory — refresh on page selection

Owner requested removing Display's Refresh button and reloading when the page
is selected. The header and error state no longer contain Refresh controls.
Mapping Display performs its initial load; clicking its already selected sidebar
entry (or selecting it through the settings-page request path) invokes one reload.
An in-flight load stays guarded. Failed reads explain that selecting Display
again retries; Keep/Revert polling and compositor-owned rollback are unchanged.

Evidence: strict Shell Clippy and whitespace/formatting checks passed; Linux
Shell suite 80 passed / 34 optional GUI tests ignored; four focused GTK checks
passed on private Weston, including opening/re-selecting Display, exactly one
inventory read per click, absence of Refresh text, and the Keep/Revert round trip.

Implementation and checkpoint are committed together with sign-off on
`fix/screensaver-default-and-random-selection`. Next: redeploy to the evaluation
VM under the owner's standing UI-deployment instruction, verify RPM/running
binaries, and return for visual review. No push or merge is authorized.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload it and project
records after a context shift.

---

# Display scaling — one global page and one scale per monitor

Owner approved consolidating Display scale and Desktop zoom into one
compositor-owned scale per physical monitor, shared across all Workspaces.
Clicking the monitor diagram selects its settings; dragging arranges monitors.
Owner also explicitly directed that UI changes must always be redeployed to the
running evaluation VM. This supersedes the earlier deployment boundary below.
No push, merge or PR publication is requested.

Implemented on `fix/screensaver-default-and-random-selection`: remove the Zoom
control and its live command, remove construction of unused Workspace display
controls, remove the redundant monitor dropdown, and add explicit click
selection alongside drag. The per-monitor transaction still owns Apply,
Keep/Revert and saved modes/rotation/position/scale. Surface fractional scale
follows occupied monitors, including windows spanning mixed-scale displays.

Legacy global zoom folds once into saved monitor scales and logical positions;
rounding reconnects shared edges. Atomic `monitors.conf` writes include
`scale-version=2` to prevent repeated multiplication. Existing disconnected
monitor records are retained; connector changes retain known per-monitor scales
and supported modes while rebuilding a connected layout. Unknown displays use
the existing readable resolution defaults. Migrated percentages can exceed the
normal 100–300 presets; those saved values remain selectable. If an old layout
cannot be converted safely, the existing system-layout fallback keeps a usable
output rather than committing an invalid arrangement.

Evidence: compositor release suite 316 passed / 15 optional tests ignored;
Shell release suite 80 passed / 34 optional GTK tests ignored; four focused
native GTK checks passed, including monitor click/drag/primary selection,
Workspace-page absence, and Keep/Revert. Platform suite 37 library + 3 tool tests
passed, including legacy folding and shared-edge geometry. Strict compositor,
Shell and Platform Clippy passed. Four focused persistence/trial tests passed
against the final atomic save helper. An additional readability regression passed:
1080p defaults to 100%, 1440p to 125%, 4K to 175% in either orientation, and an
explicit 200% choice stays 200%. Final deployment is the exact next action.
Native GTK fixtures use private Weston and a fake monitor socket. Physical
mixed-DPI, hotplug and assistive-technology acceptance remain separate from this
automated evidence.

Implementation and evidence are committed together with sign-off. Next: run
`make qemu-redeploy` and verify the installed RPM and running binaries before
returning the VM for owner evaluation. Reload active skill
`.agents/skills/hdae-development/SKILL.md` and required project records after
context shifts. No additional design decision is pending.

---

# Display settings — approved mockup implemented

Owner explicitly approved the Display-page mockup and requested its native
implementation. This bounded maintenance change stays on
`fix/screensaver-default-and-random-selection`; no push, PR or deployment is
authorized by this request.

The page now has a wallpaper monitor diagram, selected-display details,
supported resolution/refresh choices, named orientation, per-display scale,
segmented text-size choices and a collapsed Advanced section containing precise
positioning and session-wide zoom. Reset discards staged monitor changes; Apply
retains the compositor-owned timed Keep/Revert transaction. The footer remains
visible while content scrolls. Single-display views omit redundant selection and
primary buttons. Native widgets and the existing thumbnail decoder/token path
remain the only rendering paths. Global Settings uses a compact header and
navigation; its default height is 800, bounded by the existing output-fit logic,
and the Overview launcher no longer overrides it with 680. Saved manual panel
sizes remain respected.

Verification on the development VM uses an isolated temporary source checkout,
a private headless Weston display and a deterministic monitor control socket.
No installed desktop binary or physical display mode was changed. The native
checks cover supported mode coupling, invalid-layout rejection, Reset, Keep,
Revert, remapping, drag-to-arrange, primary changes, Advanced disclosure and
visible footer controls. Render fixtures cover single and multiple monitors and
a compact output. The regular settings UI harness includes the new render test.

Fresh results: Linux Shell suite 81 passed / 34 optional GUI tests ignored;
four focused GTK checks passed (display round trip, display review, global
output refit, shared row sizing); 35 token tests passed; seven compositor shell
regressions passed; strict Shell Clippy, formatting and whitespace checks passed.
The private GTK environment reports an accessibility-bus launch warning; real
assistive-technology and physical KMS/hotplug qualification were not exercised.

Implementation and this checkpoint are committed together with sign-off.
Next: owner interactive visual review. VM deployment and publication await a
separate request.
Active skill: `.agents/skills/hdae-development/SKILL.md`; reload fully with its
reference and project checkpoint after a context shift.

---

# PR #44 — intentional regression reverted

Owner requested reverting mutation 57b8719. The original Workspace creation
visibility guard is restored, byte-for-byte identical to the passing baseline
5b2979f. Mutation proof is retained below as history; the product regression is
no longer active. Publish this signed-off revert and the retained proof to PR #44.
The automatic CI rerun will verify the restored branch. No merge is authorized.

---

# PR #44 — mutation test proved GUI CI detects broken creation

Intentional source mutation 57b8719 is pushed and remains active on the PR.
Run 52632384812 built and installed successfully, passed seven GUI scenarios,
then failed features/workspace_capabilities::test_account_write_denied with
"Timed out: capability Workspace created" and exit code 1. The failure capture
shows the native wizard displaying "Workspace creation is unavailable." Tests
and workflow were unchanged. Baseline run 52629724959 was green.

The requested detection experiment is complete. Leave the failing source commit
for owner inspection; revert 57b8719 before any merge. This local evidence-only
commit is not pushed, preserving the tested failing PR head without another run.
Next: owner review and direction to revert the intentional mutation. Gate 6.9975
remains open. Active skill `.agents/skills/hdae-development/SKILL.md`; reload
fully after context change with its reference and authoritative project records.

---

# PR #44 — intentional Workspace-creation mutation experiment

Owner explicitly requested a committed source regression to prove GUI CI detects
broken behavior. The compositor's workspace-create visibility guard is inverted:
clicking Create Workspace now rejects the request while the native GUI is visible.
Tests, assertions, timeouts and workflow configuration are unchanged.

Next: push this isolated experiment on hdae/headless-pr-testing and verify that
build/install succeed, then the real GUI test fails waiting for Workspace creation.
Preserve the failing run for owner inspection. This branch is intentionally broken
and must not merge until the mutation is reverted. No merge/closure is authorized.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload fully after context
change with its reference and authoritative project/gate records.

---

# PR #44 — final optimized code verified

Code commit d7f1da3 passed every job in hosted run 52628081219. All 18 GUI cases
passed sequentially in 378.00s (6m18s). Cache restore/save succeeded; runtime
build took 52s. Desktop job was about 8m16s, native job about 8m27s, and total
feedback about 8.5 minutes. Five-minute total feedback is still unmet.

The snapshot race fix passed its regression tests and the complete hosted suite.
No tests were removed, sessions bypassed, assertions weakened or runners added.
PR #44 contains the optimization and evidence; publication is authorized, merge
and gate closure are not. Gate 6.9975 remains partial/open for owner review and
its recorded qualification/performance limits. This final checkpoint changes
documentation only; its automatic rerun is separate from the verified code run.

Next: owner review of the measured result and remaining five-minute target.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload completely after
context change with its reference and authoritative project/gate records.

---

# PR #44 — cache-backed run exposed a snapshot race

The optimized full hosted suite passed at 25819ed (run 52623880622), GUI 401.12s.
Warm run 52626497082 reached GUI much sooner but caught the observer reading
outpost-windows-v2-2.tmp during atomic rename. The read-only helper now ignores
non-numeric temporary names and skips committed records removed during enumeration;
other errors still fail. Regression tests and focused GUI capability/lifecycle
checks pass (52.89s). No production code or assertion was weakened.

Next: publish the snapshot fix and verify the full hosted run. Native checks in
the previous run are still finishing. Five-minute total CI remains unproven.
Gate 6.9975 stays partial/open. PR #44 publication is authorized; merge/closure
are not. Active skill `.agents/skills/hdae-development/SKILL.md`; reload fully
after context change with its reference and authoritative project/gate records.

---

# PR #44 — optimized hosted suite passed

Commit 25819ed passed all jobs in Actions run 52623880622: harness guards,
native/model/GTK checks and all 18 real OLM/Workspace GUI scenarios. The hosted
GUI suite took 401.12s (6m41s); local Linux took 368.45s versus 1019.81s baseline.
Both compiler/package caches saved successfully after the apt permission fix.
No extra runners, sharding, omitted cases or weakened failure assertions.

Next: publish this evidence-only checkpoint and measure its cache-backed run.
The five-minute total-workflow target remains unmet; separate compilation/setup
from GUI time. Gate 6.9975 remains partial/open for owner review and recorded
hardware/scale limits. PR #44 publication is authorized; merge/closure are not.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload completely after
context change, with its reference and authoritative project/gate records.

---

# PR #44 — sequential optimization verified locally

All 18 real OLM/Workspace GUI cases pass sequentially in 368.45s (6m08s), down
from 1019.81s. Input transport sleeps, repeated subprocess state reads and
unrelated accessibility tree walks were removed. Coverage and fresh sessions
remain intact. Harness checks pass. No sharding or additional runners.

Evidence: gates-todo/6.9975-headless-pr-testing/evidence/sequential-optimization.md.
Five-minute hosted feedback remains unproven. Run 52620396801 tests c06e50c;
native checks passed but cache saving failed on apt lock/partial permissions.
Make the public-package cache readable after apt exits, publish and inspect checks.
Final state-only import cleanup passed real login and account denial in 35.35s.
Hosted native/component checks passed on c06e50c; desktop passed 15 cases then
failed on the recovery test's remaining check-box-only locator. Hosted AT-SPI
evidence confirms role switch. Both exact roles are now accepted there; focused
profile/recovery GUI verification passes in 32.74s. Harness checks pass.

Gate 6.9975 remains partial/open. Publication to PR #44 is authorized; merge and
closure are not. Active skill `.agents/skills/hdae-development/SKILL.md`; reload
it fully after context change with its reference and authoritative project/gate
records before resuming. Next: publish the verified candidate and inspect its hosted job outcomes.

---

# PR #44 — CI portability fixes and build caching

Hosted run 52576755802 completed with failures, not a timeout. Seven GUI cases
passed before GTK exposed Allow writing as role switch instead of check box.
The locator now accepts both exact roles while rejecting ambiguous controls.
The GTK component lane lacked installed wallpaper assets; its runner now uses
the current checkout explicitly and fails early if the fixture is missing.

Harness checks pass; the focused real Workspace account-write scenario passes
in 59.83s on owned Rocky Linux. The thumbnail GTK test passes in 0.06s. A broader
local component run exposed scroll-restoration timing under concurrent desktop
load; serial verification is in progress. Ubuntu hosted rerun remains required.
Compilation caches are keyed by job, architecture, compiler and Cargo locks,
with source-specific saves and normal Cargo validation on every run. Coverage,
input routing and isolation assertions are unchanged. GUI summaries show timings.

Next: publish these fixes to PR #44 and inspect both hosted jobs to completion.
Gate 6.9975 remains partial/open; publication authorized, merge/closure not.
Active skill `.agents/skills/hdae-development/SKILL.md`; full reload with its
reference and authoritative project/gate records required after context change.

---

# PR #44 — direct Linux implementation delivered; final hosted rerun pending

All 18 direct-Linux GUI cases passed locally in 1019.81s. An interrupted driver
also failed nonzero and removed its verified GUI session while preserving SSH.
Hosted run 52574412830 passed real login/application launch after the runner
environment and greeter fixture corrections. Document save/reopen then exposed
an unfocused Editor after the native file chooser: the test now waits for chooser
dismissal, focuses Editor through input, asserts focus and tests Close. Focused
local document rerun passed in 55.72s. Harness checks pass. The hosted native job
has not yet reported a final result. Final hosted full-suite success is unproven.

Next: inspect the new PR #44 Actions run after the latest push, diagnose any
remaining in-scope failure, and update evidence. No QEMU or SSH exists in the
Actions execution path. Production Ubuntu greeter integration, full-desktop scale
matrix and hardware qualification remain outside the passing local evidence.
Gate 6.9975 stays partial/open. Publication authorized; merge/closure not.
Active skill `.agents/skills/hdae-development/SKILL.md`; full reload required
after context change, with its reference and authoritative project records.

---

# PR #44 — full direct Linux suite passed; hosted compatibility pending

All 18 GUI cases passed in 1019.81 seconds after complete installation on owned
Rocky VM2226, using only the local memory-output driver. Cleanup passed.
Evidence: gates-todo/6.9975-headless-pr-testing/evidence/direct-linux.md.
Hosted run 52572243220 fixed the environment fault, then exposed newer GTK
waiting for desktop portals in the unauthenticated greeter. The disposable
Debian-family greeter PAM fixture now disables only that GTK portal lookup;
authenticated applications and all isolation assertions remain unchanged.
Harness checks pass. Next: publish the fixture correction and validate hosted CI.
Gate stays partial/open; no merge/closure authorized. Active skill:
`.agents/skills/hdae-development/SKILL.md`; full reload required after context
change with its reference and authoritative project/gate records.

---

# PR #44 — hosted runner environment correction

Five focused direct-Linux volume/lifecycle/recovery cases passed in 345.95s.
Complete runtime build and installer passed on owned Rocky VM2226; root/system
directory modes remain 0755 and launcher mode 4755. Final 18-case run is active.
Hosted run 52570263428 passed harness checks, build and install, then timed out
before the first case. Diagnostics show the greeter user manager using the
runner's /run/user/1001 and /home/runner/.config paths, matching upstream
runner-images#14649. Disposable Ubuntu setup now removes global per-user entries
from /etc/environment, retains shared settings, and privately backs up the file.
PAM/logind remain responsible for real session paths. Native hosted job pending.
Next: push this tested fixture correction, collect full local and hosted evidence.
Gate 6.9975 remains partial/open; publication authorized, merge/closure not.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload fully with its
reference and project checkpoint after context changes.

---

# PR #44 — direct Linux validation in progress

Actions now runs the shared 18-case GUI suite directly on Ubuntu with Outpost's
memory Wayland output, real OLM/PAM/logind and normal Workspace launchers. No QEMU
or SSH is used by CI. The macOS development VM only supplies Linux.

Focused login/Editor/logout passed. The first combined direct-Linux run passed
14 cases, then exposed a creation-dialog readiness race in the volume scenario.
The first hosted run passed harness checks and compiled the desktop; native tests
exposed a UID-1000 assumption, and installation exposed staging-directory metadata
being copied to the host root. Corrections preserve directory permissions, derive
runtime paths from the environment, wait for the real creation dialog to close,
and clean only the verified OLM test session. An abandoned logind scope required
explicit scope termination; SSH sessions are preserved. Focused rerun is active.

Verification: harness checks pass; feature/default OLM guards and headless endpoint
unit checks pass on Linux; strict compositor Clippy passes. Runtime-path regression
passes with XDG_RUNTIME_DIR=/run/user/424242. Hosted and complete final GUI results
remain pending. Gate 6.9975 is partial/open. Publication to PR #44 authorized;
merge and closure unauthorized. Next: collect focused results, push corrections,
and validate the hosted direct-Linux jobs and a complete local suite.

Active skill: `.agents/skills/hdae-development/SKILL.md`; reload completely with
its reference and authoritative HDAE records after context shifts.

---

# PR #44 — hosted CI display fixture correction

Owner authorized publication and then investigation/correction of the failed PR
checks. PR: https://github.com/gmkurtzer/outpost/pull/44 on
`hdae/headless-pr-testing`; no merge or gate closure authorized.

Actions run 52552877802 passed harness checks, the fresh RPM build/install,
native tests and GTK components, then stopped before GUI cases: QMP captured
an unused 640x480 default VGA console while Outpost rendered 1280x800 on virtio.
The x86 GUI/verification VM now disables implicit VGA and explicitly requests
1280x800 virtio output. Geometry assertions remain mandatory and report actual size.

Verification: `make test-e2e-harness` passes (28 unit checks, six platform
architecture/mode combinations, shell contract and 18-case discovery). Actual
x86 QEMU qtree comparison confirms the original command creates VGA plus virtio;
the corrected command creates only virtio. Hosted full-suite rerun is pending.
Next: push the correction to PR #44 and inspect the new CI result. Gate 6.9975
remains partial/open; prior QEMU-free, scale and hardware limits remain.
Active skill: `.agents/skills/hdae-development/SKILL.md`; reload in full with its
reference and authoritative HDAE records after context shift.

---

# Workspace expansion — combined verification passed, review pending

Branch `hdae/headless-pr-testing`. Startup fix 607a5a0 and test expansion 32ee8fc
are committed with sign-off. All 18 GUI cases pass together in 1250.05 seconds,
including actual RO/RW shares, capability positive/negative controls, filtered-bus
access, process cleanup and failed-mount correction/retry. Full native rerun:
801 default Rust tests, 25 GTK executions, offline Flatpak lifecycle. Harness:
28 unit checks plus contract/discovery. All 143 native inputs match this checkout.

Evidence: `gates-todo/6.9975-headless-pr-testing/evidence/workspace-expansion.md`.
Owned VM2226 is back at the greeter. It uses explicit development OLM/launcher
hashes and retains SELinux Enforcing. VM2222 remains untouched.

Corrective gate 6.99745 has passed its technical criteria and awaits human review;
6.9975 remains partial/open for hosted x86_64 Actions, fresh full RPM, QEMU-free
OLM, full-system scale and hardware qualification. No push/merge/closure occurred.
Next: owner review/publication direction. Do not extend scope or close gates.
Active skill: `.agents/skills/hdae-development/SKILL.md`; full reload after context
shift required with its reference and authoritative HDAE records.

---

# Workspace correction — full GUI regression run in progress

Current branch `hdae/headless-pr-testing`; startup correction committed as 607a5a0.
Owner approved both correction and expanded tests. Clean focused GUI run passed
account restriction, usable filtered bus, direct-bus denial, launcher/proxy cleanup,
and failed mount cleanup/corrected retry (155.38 seconds). Full native rerun passed
801 default Rust tests, 25 GTK executions and offline Flatpak lifecycle.
28 harness unit checks plus contract/discovery pass. The combined 18 GUI cases
are now running in `.cache/workspace-full-final` on owned VM2226 after a reboot.
No source edits during this combined run. Next: collect its result; repair any
in-scope failure, then commit evidence and stop for owner review.

The retained development VM verifies explicit OLM and launcher hashes; unrelated
RPM drift is rejected. Fresh RPM, hosted x86_64 CI, QEMU-free OLM, full-system scale
and hardware remain unverified. No push, merge or gate closure authorized.
Active skill `.agents/skills/hdae-development/SKILL.md`; reload after compaction
with its reference and authoritative HDAE records. Active gates 6.99745 and 6.9975
remain open. See workspace-expansion.md for diagnostic history and proof.

---

# Workspace startup correction and expanded regressions — verification in progress

Owner approved corrective gate 6.99745 on `hdae/headless-pr-testing` and completion
of the expanded test suite. The socket is staged in the private runtime before
root isolation, retained only in the proxy mount view, then masked from apps.
Native Workspace: 59 passing tests, two existing root-only tests ignored; strict
Clippy and formatting pass. Real account restriction now starts and denies writes.
Independent device/FUSE/root/network and Sandboxed RO/RW GUI cases pass.
The failed-mount process/error checks pass; exact host-mount comparison failed and
is being diagnosed with before/after mount evidence. No assertion was removed.

Next: finish focused restriction/mount cases, verify actual filtered-bus responses
and all launcher/proxy descendants are removed, then run all 18 GUI cases together.
Owned VM2226 uses explicit OLM and launcher checksums; it is not a fresh RPM proof.
Active skill: `.agents/skills/hdae-development/SKILL.md`; reload after context shift
with reference, project records and both active gates. No push/merge/closure.

---

# Workspace volumes, capabilities and failures — implementation in progress

Owner authorized the documented coverage gaps and failure scenarios on the current
`hdae/headless-pr-testing` branch. Active gate: 6.9975 (partial/open).
Active skill: `.agents/skills/hdae-development/SKILL.md`; full reload after context
shift with its reference and HDAE records is required. No push/merge authorized.
Next: implement GUI-configured shares and a fixture probe launched in Terminal by
real input; verify RO/RW outcomes, capability allow/deny behavior and failed setup
cleanup/retry. VM2226 owner marker remains critical-path-test, at the greeter,
SELinux Enforcing; VM2222 is untouched. Prior evidence follows.

---

# Critical-path suite and PR/main CI — local verification passed

Active gate: `gates-todo/6.9975-headless-pr-testing` (partial/open).
Branch: `hdae/headless-pr-testing`; owner authorized critical-path coverage and
CI on all PRs and pushes/merges to main. No publication or merge authorized.
Active skill: `.agents/skills/hdae-development/SKILL.md`; complete reload required
after context shift, with its reference and authoritative HDAE project records.

Verified: 9 combined real GUI cases pass in 446.92 seconds; 801 default Rust tests,
25 isolated GTK executions, offline Flatpak lifecycle and 26 harness unit checks
pass. Source/test inputs match the guest (150 files); SELinux remains Enforcing.
Actionlint, shell syntax, Python compilation and whitespace checks pass.
See `gates-todo/6.9975-headless-pr-testing/evidence/critical-paths.md` for commands,
source identities, JSON/JUnit, precise coverage and limitations.

VM2226 is the owned retained development fixture, at the greeter after tests;
VM2222 is untouched. Installed GUI candidate uses an explicit OLM checksum over
the earlier RPM baseline. Native tests use current source. Hosted x86_64 Actions,
fresh full RPM qualification, QEMU-free OLM and the full-system scale matrix
remain unverified. Hardware qualification is separate.

Implementation commits: 89959f7, 3cabea0, b77759d, a147e0c, edceaf9, followed by
this evidence checkpoint. Next: owner review/publication direction, then observe
the first hosted Actions run. No push, merge, branch-protection change or closure.

---

# GUI regression harness — working system lane, review pending

Owner authorized OLM cleanup and continued bounded harness repairs. Dedicated
correction c42f36f is integrated as 40763f2 on hdae/headless-pr-testing. Native
Rocky OLM tests (38) and strict Clippy pass. Hidden-display real GUI checks pass:
login rejection/acceptance, Editor input/close, consecutive logout, worker SIGKILL
and recovery (103 seconds); all Workspace profile/recovery journeys (87 seconds).
SELinux remains enforcing. Unit/failure/locator checks: 23 pass plus harness
contract. Combined four-case run passes in 189.70 seconds. Linux fast-check replay passes.
Durable evidence: gates-todo/6.9975-headless-pr-testing/evidence/system-harness.md.
Next review: usable system harness and remaining QEMU-free/scale/Actions scope.

Only OLM is a development binary in the retained disposable VM2226; an explicit
checksum verifies it and rejects unrelated RPM changes. This is not a fresh RPM
qualification. VM2222 remains untouched. Python modules, selection, JSON/JUnit,
source/binary evidence, cancellation and failure guards are implemented. A
read-only Actions unit-check workflow is prepared, not remotely executed.
QEMU-free desktop feasibility and the scale matrix remain unproven; the gate
stays partial. No push, merge or gate closure. Active skill:
`.agents/skills/hdae-development/SKILL.md`; reload with reference and authoritative
HDAE records after context shift.

---

# Headless PR testing — Phase A session boundary

Active gate: [Headless PR testing](gates-todo/6.9975-headless-pr-testing/GATE.md).
Branch `hdae/headless-pr-testing`, base `5055983`, planning commit `cc7aefb`.
Owner authorized Phase A and directed the established Rocky VM workflow.
Disposable VM SSH port 2226 is running; existing VM 2222 is unchanged.
Memory-output compositor builds; strict Clippy, formatting, eight locator tests
and 234 default-build compositor tests pass (8 ignored, 73 filtered). Actual standalone
startup fails at the production OLM active-session check before the shell starts.
AT-SPI bus activation also failed; no policy was relaxed and no GUI journey passed.
See [the evidence](gates-todo/6.9975-headless-pr-testing/evidence/phase-a-vm.md).

Owner approved continued session-integration feasibility and requested full
OLM-to-desktop testing. Gate A10 now requires real greeter input, failed/successful
login, desktop/Editor use, GUI logout and return to the greeter in the disposable
VM. Existing VM authentication uses OLM's socket, so GUI login remains untested.
Implemented `make qemu-session-test`, its feature module and real-input runner.
Live baseline VM proof passed rejected/accepted login and Editor text/close, but
GUI logout leaves a stale active-session record after the PAM worker exits.
The runner correctly exits 1; A10 fails. See
[full evidence](gates-todo/6.9975-headless-pr-testing/evidence/olm-session-gui.md).
Next action: owner review of the bounded
[OLM cleanup proposal](gates-todo/6.9975-headless-pr-testing/logout-cleanup-proposal.md),
then implement the authorized correction and rerun. QEMU-free OLM startup remains
unresolved. No product/session check has been bypassed.
No publication, merge or gate closure. The gate remains partial/blocked.
Active skill: `.agents/skills/hdae-development/SKILL.md`; reload after context
shift, including required reference and authoritative HDAE documents.

---

# Workspace GUI regressions — passed, awaiting owner review

Active gate: [Workspace creation and GUI regression suite](gates-todo/6.995-gui-workspace-regressions/GATE.md).
Branch hdae/gui-workspace-regressions; correction bbca14d, suite 351e448.
Fresh Rocky 10.3 VM verified the exact-source RPM and all five real GUI journeys:
three profiles with Editor ownership and cleanup, cancellation, and invalid-share
recovery with root blocked. `make qemu-gui-test` exited 0; VM discarded.
Native Workspace tests: 59 passed, two root-only ignored. Strict Clippy, six runner
failure checks and harness checks passed. Criterion evidence and artifact paths
are in the gate. SELinux remained enforcing and application restrictions remain.
Owner authorized publication: [PR #39](https://github.com/gmkurtzer/outpost/pull/39)
is open against main. Next: owner PR review. No merge, laptop installation or
gate closure performed. Existing user VM 2222 is untouched.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.

# Wi-Fi configuration ready for review

Active gate: [Native Wi-Fi configuration](gates-todo/6.99-wifi-configuration/GATE.md).
Owner approved implementation and confirmed shared-password networks. Worktree
outpost-wifi, branch hdae/wifi-configuration from main 240169d; original checkout
preserved. Implementation commit 0dfa7e6 plus follow-up verification/documentation.
Native Rocky build, strict Clippy, 68 portable tests and isolated GTK Wi-Fi/Settings
journeys pass. Read-only real NetworkManager inventory succeeds (zero Wi-Fi adapters).
See the gate evidence for the themed native capture, commands and limitations.
Gate is partial: physical association, restart persistence, pointer/keyboard and
owner visual acceptance remain pending. Owner-authorized RTX deployment of
`f1e63db` completed at `10.10.1.201`; clean mock build and RPM integrity passed,
OLM is active with zero restarts, and Wi-Fi remains connected. See the gate
deployment evidence. No push or PR performed.
Exact next action: owner logs in and reviews physical Wi-Fi UI and association.
No live network configuration was changed during deployment.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.

# Full Flatpak branch authorized for pull request

Owner confirmed the deployed LTris fullscreen correction and requested a PR,
then explicitly chose the entire Flatpak system so far. Publish the existing
hdae/flatpak-application-management branch against main, including its existing
sleep-mode and first-party game fixes. No merge, release or gate closure authorized.
Gate 6.98 remains partial for remaining integration, recovery, clean-install and
human acceptance criteria. Prior recorded test and deployment evidence remains
applicable; this delivery checkpoint changes documentation only.
Published [PR #33](https://github.com/gmkurtzer/outpost/pull/33) against main.
Next: owner PR review; remaining gate acceptance work stays open.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.

# LTris fullscreen correction deployed

Owner authorized the VM restart and update. Review VM 2222 recovered after an
authorized QEMU reset. The interrupted log stopped at compiler output, before
any test results; its failure cause remains unknown. With one compiler job and
temporary swap, the final native fullscreen configure regression, three existing
fixed-size regressions, decoration input regression and strict compositor Clippy
pass. The 26 core runtime tests passed locally.

Standard make qemu-redeploy installed
outpost-0.1.0-0.1.git0c182e3530ef.el10.aarch64. Package integrity passes; OLM is
active; running greeter and compositor hashes match installed executables.
The owner's latest title-only screenshot arrived during compilation, before
this package was installed. Next: owner logs in and opens regular LTris2 to
verify game rendering and fullscreen/windowed return. Visual success is pending.
Temporary diagnostic launcher/scripts, build swap and RPM job macro removed.
Matching RPMs and logs retained in .cache/outpost-rpm/ltris-fullscreen/.
Gate 6.98 stays open on hdae/flatpak-application-management. No push/merge/closure.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shift.

# LTris fullscreen correction awaiting VM recovery

Owner authorized fixing the LTris title-only bug. Correction is implemented on
hdae/flatpak-application-management using the existing model/scene/xdg path.
26 core tests pass; initial native compositor compilation passed. The full native
test invocation left review VM 2222 unresponsive to SSH; test outcome unknown.
QEMU PID 4058 is running. User was asked for restart permission (pending) because
open applications may have unsaved work. Do not force restart without the answer.
The final configure-state regression has not run yet. No corrected deployment.
See gates-todo/6.98-flatpak-application-management/evidence/ltris-fullscreen.md.
Next: recover VM with owner permission, inspect /home/outpost/ltris-compositor-tests.log,
run bounded focused tests/Clippy, build/install RPM, remove temporary diagnostic
launcher/script, and return for owner game review. Native test target is
/home/outpost/ltris-test-target. Active skill: .agents/skills/hdae-development/SKILL.md;
reload after context shift. Gate 6.98 stays open; no push/merge/closure.

# LTris diagnostic trace received

Owner ran the temporary diagnostic successfully. VM log
`/home/outpost/ltris-diagnostic.log` records continuous buffer commits, but the
game buffers and viewport destination are 1x1. Decoration geometry is 112x38.
The game requests fullscreen at startup; Outpost replies with a normal 912x600
configure, then later 112x38. The compositor has no application fullscreen
request handler. This is a concrete compatibility lead, not yet a proven cause:
SDL/libdecor fixed-size handling and missing surface/output enter events also
need isolated reproduction. No production fix or deployment has been made.
Next: reproduce fullscreen versus windowed startup in an isolated compositor
fixture before choosing the smallest correction. The owner need not repeat the
same diagnostic. The temporary launcher initially lacked the required Icon key;
that metadata was corrected before this successful capture. Gate 6.98 remains
open on the same branch. Active skill: .agents/skills/hdae-development/SKILL.md;
reload skill and authoritative checkpoint after a context shift.

# LTris2 title-only window investigation

Owner reports LTris2 shows only its small title bar. VM 2222 has
net.sourceforge.lgames.LTris 2.0.4 (runtime 26.08); game PID 2134042 is alive.
It loads SDL2 compatibility plus SDL3, EGL/Mesa and libdecor GTK. Current app
stdout/stderr are /dev/null; no launch error is present in recent journal.
The owning compositor is PID 1402893, Workspace display wayland-14. No root
cause or production fix is established yet.

A temporary user desktop entry `outpost-ltris-diagnostic.desktop` launches
`/home/outpost/ltris-diagnostic.sh` through the normal Workspace launcher. It
runs a diagnostic copy with WAYLAND_DEBUG=client and dummy audio for 12 seconds,
logging to `/home/outpost/ltris-diagnostic.log`. The SSH control request was
correctly rejected as unattributed; do not bypass that boundary. Native computer
controls cannot see the QEMU app. Next: owner opens LTris diagnostic once from
Applications; then inspect trace and remove the temporary desktop entry/script.
Original game remains untouched. No source change or deployment for this report.
Active skill: .agents/skills/hdae-development/SKILL.md; reload on context shift.
Gate 6.98 remains open, same branch, no push/merge/closure.

# Category visibility correction deployed

Utilities expanded outside the viewport. Explicit category selection now brings
its result heading and first apps into view after native GTK layout. The last-row
visibility regression and both GTK journeys pass, as do 62 portable shell tests
and strict Clippy. Source correction: 1004f87 on hdae/flatpak-application-management.

Standard RPM deployment installed `outpost-0.1.0-0.1.git1004f876dd21.el10.aarch64`
on VM 2222. Package integrity passes, OLM is active, and running greeter identity
matches the installed executable. Temporary build settings removed. Matching
RPMs, capture, regression and deployment logs retained under
`.cache/outpost-rpm/category-scroll/`. VM is back at login; next: owner retries
Discover > Utilities. Gate 6.98 remains open/partial for remaining B/D criteria.
No push, merge or closure. Active skill: .agents/skills/hdae-development/SKILL.md;
reload skill, required reference and authoritative checkpoint after context shifts.

# Applications refinement deployed for owner review

Owner-approved quieter category browsing, separate navigation/filter hierarchy,
hover/focus star and remove actions, and concise install confirmation are deployed
on review VM 2222 as `outpost-0.1.0-0.1.gitaa1730ca95e0.el10.aarch64`.
Package integrity passes, OLM is active, and the running greeter matches the
installed executable. Existing apps and preferences were retained; VM is at login.

[Evidence](gates-todo/6.98-flatpak-application-management/evidence/storefront-refinement.md):
62 portable shell tests, strict shell/worker Clippy, RPM checks, both isolated
native GTK journeys, and real installed-worker install/remove confirmation
rejections pass. The rejections leave installed inventory unchanged. Discover
uses real category counts and A–Z/Z–A ordering; source ranking metrics are absent.
Matching RPMs/captures/logs retained in `.cache/outpost-rpm/storefront-refinement/`.

Implementation commit aa1730c on hdae/flatpak-application-management. Next: owner
UI/UX review after login. Gate 6.98 remains partial/open for remaining B/D criteria;
no push, merge or closure. Active skill: .agents/skills/hdae-development/SKILL.md;
reload full skill, reference and authoritative checkpoint after context shifts.

# Applications storefront deployed for owner review

The approved Applications interface is deployed on review VM 2222 as
`outpost-0.1.0-0.1.git713fb49ea0d3.el10.aarch64`. Package integrity passes;
OLM is active and the running greeter hash matches the installed executable.
The VM is back at login. Existing apps/preferences were retained, and the obsolete
Applications Design Preview account launcher was removed.

Your apps opens Favorites every time, with equal full-width tiles and installed
search across categories. Options distinguish Flatpak uninstall from disabled
OS-managed removal. Discover has illustrated categories, horizontal collections,
complete-catalog browsing, publisher screenshot galleries and actual transactions.
Search spans the full enabled catalog even within a category. No fake rankings.
Older asynchronous responses cannot replace a newly selected page.

[Evidence](gates-todo/6.98-flatpak-application-management/evidence/storefront.md):
62 portable shell tests, 5 protocol tests, 4 Linux parser tests, strict shell/worker
Clippy, RPM checks, and both final isolated native GTK journeys pass. Installed
worker reports 3,086 apps with GNOME Text Editor present. Matching RPMs and logs
are retained in `.cache/outpost-rpm/storefront-review/`. Temporary swap, job limit
and build/test caches were removed; VM has 5.3 GiB available.

Implementation commits: c56fa97, 78816c4, 6bb9c6b, 713fb49. Same branch:
hdae/flatpak-application-management. Next: owner UI/UX review in Applications.
Gate 6.98 remains partial/open for its remaining integration/release criteria;
no push, merge or closure. Active skill: .agents/skills/hdae-development/SKILL.md;
reload after context shifts.

# Sleep-mode preference implemented on the current branch

Owner requested Global Settings → Power sleep-mode selection, Deep sleep as
factory default, no hibernation, and reapplication before every suspend. Owner
explicitly directed this bounded change onto the current Flatpak branch.

Implemented shared typed/persisted settings, capability-filtered native dropdown,
Power Actions authorization, and an OLM root-only preparation command installed
as systemd-suspend.service ExecStartPre. It covers lid and idle requests, validates
the active session and bounded owner-checked preferences, writes/verifies only
mem_sleep, and aborts suspend on failure. The original mode is captured in OLM's
root-owned runtime directory for System default. No new service or SELinux grants.
User/admin documentation describes runtime lifetime and competing systemd policy.

Evidence: platform tests 32+2 passed; Rocky login-manager tests 30+5 passed;
strict matched-toolchain Linux OLM Clippy passed; native shell/compositor checks
passed; compositor Power Actions regression passed; RPM staging/scriptlet checks
passed. Host formatting and diff checks pass. Initial laptop build lacked devel
headers; validation moved to the existing Rocky VM. Mixed distro/rustup compiler
lint artifacts were resolved using a separate matched-toolchain lint cache.
No product installation, desktop restart, actual sleep, or UI acceptance occurred.
Next: owner-authorized deployment, then inspect Power dropdown and validate
successive mode changes/lid sleep on hardware. Flatpak gate remains unchanged.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Applications experience mockups ready for review

Owner confirmed the deployed game close-button fix, then requested investigation
and UI/UX mockups for application installation, removal and updates. The
[proposal and five native GTK captures](gates-todo/6.98-flatpak-application-management/mockups/experience-v2/README.md)
use shared Outpost tokens and a review-only prototype. Current findings come from
source and owner screenshots. Locked native build and capture inspection pass.
No production code or VM configuration changed; package controls are fixtures.
Next: owner feedback on the proposed unified Your apps / Discover / Updates flow.
Gate 6.98 remains partial; no implementation approval, push, merge or closure.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Close-button fix deployed for owner verification

Owner requested deployment. Review VM 2222 now has RPM
`outpost-0.1.0-0.1.git695909b4d146.el10.aarch64`, including pointer subsurface
routing plus the earlier theme/grid fixes. Source/payload verification and
installed RPM integrity pass; OLM is active, and the running greeter/compositor
match installed binaries. Maelstrom and configuration were preserved. Left at
login for owner close-button UI verification; no visual acceptance claimed.

The first build was killed by the VM OOM killer. Retried the same source/spec
with the distribution toolchain, two build jobs and temporary 2 GiB swap. Build
and standard install-test-rpm.sh completed, OLM restarted, and temporary swap
was disabled/removed. Source/binary RPMs retained locally; build cache removed.
Next: owner launch Maelstrom and click its title-bar X. Gate 6.98 stays partial.
No push, merge or closure. Active skill: .agents/skills/hdae-development/SKILL.md;
reload after context shifts.

# Game title-bar pointer fix ready

Owner reported Maelstrom's close button did nothing before the theme fix.
Compositor pointer routing targeted the root surface instead of libdecor's
subsurfaces. Existing scene selection now resolves pointer input via Smithay's
surface-tree lookup; keyboard focus/Workspace identity still use the root.
No force-kill, application patch or new production dependency.

Real Wayland subsurface regression and targeted pointer/popup/geometry/focus
checks pass on Rocky; strict all-target compositor Clippy passes. Full-suite
attempts were stopped in unrelated slow cosmic simulations, not claimed passed.
See [evidence](gates-todo/6.98-flatpak-application-management/evidence/close-button.md).
This new pointer fix is not deployed. VM 2222 retains the successfully deployed
theme/grid RPM 95e66b09bb75. Next: deploy this pointer fix when requested and
verify Maelstrom's close button in the live UI. Gate 6.98 remains partial.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Theme and Applications grid fixes deployed

Owner requested deployment of both fixes. Review VM 2222 now runs
`outpost-0.1.0-0.1.git95e66b09bb75.el10.aarch64`, containing 95e66b0 (Flatpak
GTK theme mapping) and f7a7724 (installed Flatpak Applications grid discovery).
RPM source/payload verification, installed integrity, active OLM and active
greeter/compositor executable comparison all pass. Maelstrom remains installed.
Configuration preserved; left at login for owner UI review.

Initial standard redeploy built successfully but exhausted disk during packaging.
Removed obsolete guest RPM copies, retaining the prior installed rollback RPM;
rebuilt the same generated spec/source, verified both artifacts, then used the
standard install-test-rpm.sh and restarted OLM. Source/binary artifacts retained
locally; completed guest build cache removed. No source behavior changed here.
Next: owner log in, verify Maelstrom appears in Applications and launch it to
review the Workspace-colored title bar. Gate 6.98 remains partial; no visual
acceptance, push, merge or closure implied.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Flatpak Workspace theme follow-up

Owner requested fixing Maelstrom's light title bar. Live maps identify SDL3,
libdecor GTK3 and an inherited Outpost-Workspace-1 theme name, but the theme
files were unavailable inside Flatpak. Generated themes now use prefix/share,
and typed supervisor launches add only the selected theme directory read-only
plus GTK_DATA_PREFIX/GTK_THEME. Flatpak retains its own XDG data paths and the
existing Workspace ancestry/privilege boundary. No global overrides or app edits.

Actual Maelstrom runtime GTK probe loads the generated dark palette; see
[theme evidence](gates-todo/6.98-flatpak-application-management/evidence/flatpak-theme.md).
Workspace tests and strict Linux Clippy pass. Tokens: 33 pass; one existing
geometry test fails identically at HEAD before this change. This fix and the
previous installed-app tile fix are not deployed; owner desktop was not restarted.
Next: next authorized RPM deployment, then visible Maelstrom title-bar and tile
review. Gate 6.98 remains partial; no push, merge or closure.
Active skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Installed Flatpak launcher tile fix

Owner found installed Maelstrom in management but absent from Applications grid.
Verified actual user installation and exported desktop entry on review VM 2222.
Root cause: grid discovers only Outpost-tagged entries, omitting Flatpak exports.
Source fix reads user/default-system exports and validates current deployment refs,
adds exported icon paths, preserves Games filtering and separate scope identities,
and uses the existing typed Workspace launch. Refresh on panel open/back includes
new installations and removes deleted exports. No Exec command interpretation.

Host and Linux catalog tests: 12 passed. Native shell strict Clippy passed.
Read-only probe using the fixed catalog finds the user's real Maelstrom export
and correct scoped launch target. Favorite-ID validation also checked.
This follow-up is not deployed; review VM retains the previous functional manager
and the owner can continue using its Open button without a session restart.
Next: include this fix in the next review deployment, then verify the visible tile
and actual activation in the compositor. Gate 6.98 remains partial; UI redesign
is explicitly deferred by owner. Same branch, no push/merge/closure.
Active skill: .agents/skills/hdae-development/SKILL.md; reload required after
context shifts along with authoritative project files and gate.

# Functional native Applications checkpoint

Owner assigned backend tests to the agent and authorized the next UI stage.
Implemented real GTK catalog/search, install/update/remove, source import, scope,
consent/cancel/progress and typed Workspace launch. Agent-run worker lifecycle,
native GTK controls and real isolated editor launches pass; see
[gated evidence](gates-todo/6.98-flatpak-application-management/evidence/native-management.md).
Gate remains partial: first UI/UX review is next, full B/D compatibility and
final turnkey criteria remain open. No push, merge or closure.

Same branch: hdae/flatpak-application-management. Standard `make qemu-redeploy`
installed and verified `outpost-0.1.0-0.1.git02d63895e21e.el10.aarch64` on review
VM 2222. OLM is active and the VM is at login. The worker is owned by that RPM
and resolves libflatpak normally. Configuration was preserved. Completed build
caches were removed, leaving 5.2 GiB free. Disposable verification VM 2224 was
shut down and its task overlay removed. Signed implementation commits: 3f58b3b,
02d6389. Exact next action: owner graphical review through Applications ->
Install and manage applications -> Discover. No terminal tests assigned to owner.
Active skill: .agents/skills/hdae-development/SKILL.md; reload complete skill,
required reference and authoritative files after every context shift.

# Review VM deployment complete

Owner explicitly requested deployment. `make qemu-redeploy` built and installed
outpost-0.1.0-0.1.gite0f6fda21876.el10.aarch64 on the existing review VM (SSH 2222),
then restarted OLM successfully. RPM integrity verification passed; active OLM
greeter matches the installed executable. Flatpak, fuse3, dbus-daemon and at-spi2-core
are installed; fusermount3 retains its distribution setuid mode. VM left running
at login for owner testing. No configuration reset, push or merge performed.

This deploys the portal/FUSE and read-only package mapping implementation. Full
native application-management UI and remaining gate criteria are still incomplete.
Next: owner test new isolated Workspaces, then resume the remaining Flatpak work.
Active skill: .agents/skills/hdae-development/SKILL.md; reload skill, required
reference and authoritative checkpoint after context shifts. Same branch.

# Production portal lifecycle integrated; Flatpak gate remains partial

Owner authorized “then make it so” on hdae/flatpak-application-management.
The actual launcher now prepares scoped bus/document/GTK/accessibility services,
removes the FUSE device before app execution, and hands service identities to the
actual supervisor for failure/teardown. Policy and native capability catalog expose
default-on, administrator-restrictable FUSE. Ephemeral preserves staged runtime
mounts through OverlayFS. Host processes remain trusted; no host-secrecy detour.

[Production evidence](gates-todo/6.98-flatpak-application-management/evidence/production-portals.md)
passes real editor Open/Save with UID1000/NNP1/CapEff0, FUSE denial, supervised crash
cleanup and missing executable rejection. Linux tests/Clippy, host portable tests
and rpm-check pass. Read-only account Flatpak installation mapping also passes both profiles,
including EROFS writes, private home marker checks and normal shutdown cleanup.
Compositor and GTK shell checks pass. Full B/C/D remain partial. Next: typed
inventory/launch and native transactions;
other portal workflows and clean-RPM acceptance still required. No visual acceptance,
push, merge or review VM deployment. Disposable VM 2224 is shut down and its overlay removed. Review VM 2222 remains untouched.
Signed production commits: e3ba1fd and 617ac25.
Active skill: .agents/skills/hdae-development/SKILL.md; reload complete skill,
required reference and authoritative project files after context shifts.

# Trusted portal startup: real Open/Save passed

Owner authorized trying trusted document-portal preparation after the no-Documents
compatibility failure. GNOME Text Editor Open and Save As now pass in both
Sandboxed and Ephemeral profiles. Exact resulting contents and the actual editor's
UID1000, NoNewPrivs=1 and zero effective capabilities are checked. The FUSE device
is removed before application launch; the prepared document mount serves the app.
See [evidence](gates-todo/6.98-flatpak-application-management/evidence/trusted-gui.md).

This is test-only work, not fully rootless startup or production integration.
B remains partial. Next: approved capability-gated trusted startup/service lifecycle
integration, then remaining B checks and owner review before full C work. The
Firefox internal namespace warning from prior testing remains unqualified.
No production deploy, push or merge; review VM 2222 untouched. Same branch.
Active skill: .agents/skills/hdae-development/SKILL.md; reload it, its reference
and authoritative project checkpoint after context shifts.

# Flatpak real-app portal compatibility checked

Owner authorized continuing the direct-home experiment. The six-case real-app
matrix covers both Sandboxed and Ephemeral profiles with root blocked.
GNOME Text Editor loads a supplied file; Firefox renders local HTML and writes a
verified PNG. Editor Open/Save As fail without Documents: even a running GTK
chooser/frontend attempts document registration and cannot return the selection.
See [results and limits](gates-todo/6.98-flatpak-application-management/evidence/real-home.md).

B remains partial. This is test-only work; production policy and review VM 2222
are unchanged. Next: real-app Open/Save verification with the previously proven
trusted document-portal setup, keeping application root escalation blocked.
Do not present direct home access as universal GUI compatibility. Firefox reports
an internal user-namespace EPERM warning; its full sandbox/GUI is not qualified.
Same branch; no push, deployment or merge. Active skill:
.agents/skills/hdae-development/SKILL.md; reload skill, reference and authoritative
project checkpoint after context shifts.

# Flatpak direct-home experiment passed

Owner authorized testing explicit home access without the document portal.
Both Sandboxed and Ephemeral profiles passed with root blocked: real Flatpak
file I/O works, the unshared host home remains hidden, and recreated homes are
clean. No portal, session bus or FUSE device was exposed. Two concurrent
Workspaces per profile and two recreation attempts passed in each of two runs.
See [evidence](gates-todo/6.98-flatpak-application-management/evidence/direct-home.md).

Only gate test tools and evidence changed. B remains partial; no production
portal policy change or universal compatibility claim. Next: representative
real-app/file-dialog compatibility under this setup, before choosing production
integration. Existing privileged Workspace creation remains unchanged.
Review VM 2222 was not modified. No deployment, push or merge.
Active skill: .agents/skills/hdae-development/SKILL.md; reload the skill,
reference and project checkpoint after context shifts. Same branch retained.

# Flatpak FUSE confirmation complete; host-boundary detour stopped

Owner clarified that the owning host user is trusted with Workspace access.
The reverse-boundary interpretation was incorrect; 6.975 is withdrawn as a
Flatpak blocker. No more SELinux/identity experiments are authorized by this work.
Owner approved default-on, administrator-restrictable FUSE capability and asked
for root-blocked confirmation before integration. Same branch retained.

Two 12-case FUSE matrix runs passed: absent-device and device-only setup fail as
expected in both isolated profiles, with root allowed or blocked. Trusted portal
startup works; later root-blocked apps keep NoNewPrivs=1 and zero capabilities.
Locked build and strict Clippy passed. See
[gates-todo/6.98-flatpak-application-management/evidence/fuse-startup.md](gates-todo/6.98-flatpak-application-management/evidence/fuse-startup.md).
This confirms mount setup, not general arbitrary FUSE requests or full Flatpak B.
Next: wire capability-gated trusted setup into the existing launcher/service
lifecycle and native capability controls; complete remaining B integration checks.
No production deployment, push or merge. Review VM 2222 unchanged.
Active skill: .agents/skills/hdae-development/SKILL.md; reload skill, reference and
project checkpoint after context shifts. Historical entries below are superseded
where they describe host-to-Workspace inspection as a defect or dependency.

# Workspace corrective architecture ready for review

Owner authorized gate/architecture preparation and then explicitly required the
same branch: hdae/flatpak-application-management. Created
[gates-todo/6.975-workspace-host-boundary/GATE.md](gates-todo/6.975-workspace-host-boundary/GATE.md).
Its architecture compares OS policy confinement preserving current identities/root
with distinct kernel identities that would change isolated root semantics.
Recommendation: bounded policy feasibility first, subject to owner approval.
No corrective runtime implementation, policy mutation or deployment is authorized
or performed. Exact next action: owner architecture choice; then implement only
the accepted scope. Flatpak 6.98 B/AC3 remains partial at this dependency.

Functional portal proof and regression are committed as c728f5b. Eight isolated
Workspace document runs, strict Clippy and package lifecycle regression passed;
these are not security acceptance. Detailed local-caller/control evidence remains
private at /tmp/outpost-flatpak-private-review. Disposable VM 2224 and its overlay
are removed; review VM 2222 is unchanged. Nothing pushed or merged.
Active skill: .agents/skills/hdae-development/SKILL.md; reload full skill, required
reference and authoritative checkpoint after every context shift.

# Flatpak B: document feasibility passes; isolation follow-up needs direction

Approved trusted startup now has real document-grant evidence in two concurrent
Sandboxed and Ephemeral Workspaces, repeated after teardown. Apps retain root
blocking, zero effective capabilities and no fuse device. Locked build and Clippy
pass. This is gate-only proof code, not product integration or deployment.

A separate local-caller check failed; an unchanged-launcher/no-Flatpak control
reproduced the same pre-existing boundary failure. Detailed evidence is retained
outside Git at /tmp/outpost-flatpak-private-review for private review. A service-
group experiment did not solve it and was removed. Do not promote the proof as safe.

Proposed corrective scope/branch/review boundaries:
[gates-todo/6.98-flatpak-application-management/evidence/isolation-followup.md](gates-todo/6.98-flatpak-application-management/evidence/isolation-followup.md).
Owner authorized corrective gate/architecture preparation and explicitly kept it
on this branch. Implementation still awaits architecture review. Keep Flatpak B/AC3
partial; next action is prepare that review. No upstream
patch, runtime replacement, production deployment or publication. The retained
review VM on 2222 is unchanged; disposable 2224 is shut down and its overlay was removed after evidence retrieval.

Active skill: .agents/skills/hdae-development/SKILL.md. Reload the complete skill,
required reference and authoritative project files after every context shift.

# Flatpak B partial: real lifecycle passed; portal topology needs adjustment

Owner explicitly deferred/rejected layout and authorized functional work first.
Owner then chose "Install anything": no application/repository allowlisting or
OS-wide execution lockdown; AC5 was revised. Existing Workspace isolation stays.

Rust libflatpak transaction proof passes signed discovery, pre-cancellation,
install/v1 execution, v2 update preserving data, removal/reinstall retention and
missing-remote errors. Uninstall exposed a null-commit panic in binding 0.7's
operation-done signal conversion; use nullable getters after run without patching
upstream. Lifecycle regression now passes, as does Clippy with warnings denied.

Unchanged debug Workspace launcher runs the payload with root blocked under Host
Access, Sandboxed and Ephemeral. Repeated isolated launches start with absent
profile markers and retain writes only within that domain. This is an isolation
feasibility probe using its existing test-supervisor hook, not compositor/window
integration. Document portal fails in Sandboxed/Ephemeral: /dev/fuse exists on host
but is absent from private devices. No permissions were relaxed. B is partial,
not passed; portals, GUI apps, audio/capture and full launcher integration remain.
See [proof and proposed resolution](gates-todo/6.98-flatpak-application-management/evidence/functional-proof.md).

The missing close/header issue was corrected with standard GtkHeaderBar (0db0045)
and deployed to the review VM on port 2222; reopen Applications Design Preview.
It remains a mockup, with no functional package buttons. The separate proof VM on
2224 was shut down; its temporary overlay can be discarded. No production desktop
binary changed, no push/merge. Active branch hdae/flatpak-application-management.
Next: review the trusted Workspace-scoped document-portal startup boundary, then
finish B before C. Active skill .agents/skills/hdae-development/SKILL.md; reload
it, reference and project checkpoint after context shift.

# Flatpak functional proof authorized; layout deferred

Owner rejected the prototype layout but explicitly directed functionality first.
Proceed with B on hdae/flatpak-application-management; retain the B proof review
before full C implementation and final visual acceptance. Start with controlled
installation/lifecycle and Workspace launch proof. Policy scope question remains
pending; do not weaken AC5 or claim enterprise enforcement from GUI checks.
The design prototype was deployed under the VM user's .local/bin with its own
Applications Design Preview entry; search/package controls remain inert fixtures.

Active skill: .agents/skills/hdae-development/SKILL.md. Reload skill/reference and
project records after context shift. Next: construct a disposable functional proof
VM and deterministic Flatpak fixture, then exercise the real backend and isolation.

# Flatpak checkpoint A ready for review

Owner authorized completing A. On hdae/flatpak-application-management, the isolated
libflatpak 0.7.0 probe built and ran on Rocky ARM64, constructing only an empty
transaction. Its GLib 0.21 dependency motivates a separate unprivileged worker from
Outpost GTK/GLib 0.22. Native gtk4 0.11.5 mockups built and produced five page captures.
[Review package](gates-todo/6.98-flatpak-application-management/evidence/architecture-proposal.md)
includes screenshots, storage/activation/portal design, dependencies, lifecycle,
performance targets and reproducible probe instructions. No production code,
installed VM binary/configuration, or Flatpak transaction was changed/run.

A awaits human design/architecture acceptance. AC5's alternate-store/local-bundle
wording raises an explicit scope decision: managed installation service versus
OS-enforced execution lockdown. Recommendation and limits are documented; AC5 was
not silently narrowed. B proof and all runtime acceptance remain unrun. Keep the
review VM; use a separate disposable VM for B clean-install/failure work.
Next: owner reviews A and that scope boundary, then authorize B. No push/merge.
Active skill: .agents/skills/hdae-development/SKILL.md; reload it, required reference,
project checkpoint and active gate after every context shift.

# Flatpak checkpoint A in progress

Owner approved notification/Update all defaults, optional administrator-configurable
automatic updates, no interruption of running apps, and data retention by default
with explicit Workspace-scoped deletion. Architecture investigation has begun.
[Proposal and findings](gates-todo/6.98-flatpak-application-management/evidence/architecture-proposal.md)
record native UI structure, component responsibilities and actual VM inventory.
The VM has Flatpak 1.18.0 but no development headers; its GTK backend has no
ScreenCast interface. Existing custom desktop-entry requirements and launch
search paths need explicit Flatpak integration. No VM changes were made.

Next: dependency compatibility probe, precise portal/policy boundary and native
visual design; checkpoint A is not complete. Review architecture before B, and
stop after integration proof B before full UI. Retain current review VM; use a
separate disposable environment for clean-install/failure tests. No deployment,
push, merge or runtime implementation. Skill: .agents/skills/hdae-development/SKILL.md;
reload it and required reference/project records after context shift.

# Flatpak application-management gate prepared

Active gate: [Turnkey Flatpak application management](gates-todo/6.98-flatpak-application-management/GATE.md).
Owner approved preparing the gate and clarified a Rust/GTK 4 interface inside
Applications backed by Flatpak. Dedicated branch hdae/flatpak-application-management
starts at origin/main 37f2f04 (merged RPM discovery PR #28). Earlier UX PR #27 is
also merged; historical checkpoints below retain their original observations.

Planning only: inspected package portal dependencies, supervisor environment and
deferred portal/broker scope. Runtime implementation, installation and tests have
not begun. Owner approved Flathub enabled on unmanaged systems, per-user
installation by default, and administrator-managed system-wide installs.
Update policy and other explicitly listed A decisions remain open.
Next: owner reviews gate and resolves A decisions before architecture/proof
execution. Stop after proof B and final acceptance D for human review. No push,
deployment, merge or release performed in this preparation pass.

Planning validation: required gate headings, all eight criterion-to-verification
mappings, newly added documentation links and unique gate position passed;
git diff --check passed. An initial whole-document link scan found an existing
historical STATUS link to the old 6.57 todo path; unchanged and outside this pass.
No runtime checks were run for this planning-only change.

Active skill: .agents/skills/hdae-development/SKILL.md; required reference:
references/hdae-method.md. Reload after context shift: required.

# UX sprint published for review

Published PR #27: https://github.com/gmkurtzer/outpost/pull/27
Branch improve/user-experience is pushed to origin, targeting main. PR is open
and ready for review; nothing merged. Owner-directed implementation sprint is
complete. Remaining release validation and undeployed icon polish are explicit
in the PR. Next action is PR review, not additional sprint implementation.

# UX sprint implementation complete — PR handoff

Owner ended the UX implementation sprint and requested branch publication as a
pull request. Working tree was clean at 64ec908; fetched origin/main and reviewed
the full branch scope (94 commits, 163 changed files before this handoff record).
Implementation sprint is complete at the owner's direction. Release acceptance
is separate: outstanding physical/device validation and the interface-release
review remain explicit follow-up work; this does not declare the full gate's
remaining acceptance checks passed. Gate stays open for that evidence.
Latest deployed VM build: 7b03075. Latest icon polish: 64ec908, tested with six
status tests and resource/SVG checks, not yet deployed. Earlier VM native popup,
geometry, GTK workflows and RPM verification evidence is recorded below.
No single full-suite rerun at the final branch head is claimed; no repository
GitHub Actions workflow is configured. No merge, main push, issue closure or
release is authorized. Next: publish improve/user-experience PR against main,
record its URL, and hand off for review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Lighter status icons — tested, not deployed

Owner reports thick Overview battery/Bluetooth/audio icons compared with Wi-Fi.
Cause: status updates selected filled system-theme icons, replacing the initial
Outpost outline artwork. Added bundled 24px precision-outline status SVGs with
Wi-Fi's 1.4px stroke for every volume/mute and battery/charging/full/missing/AC
state, plus Bluetooth. Updated shared rail/Overview state names and native test
expectations; Wi-Fi unchanged. Six standalone system-status tests pass; all
resource paths and SVG XML verified, diff check clean. Not deployed; installed
VM remains 7b03075. Gate 6.593 remains open. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Overview status buttons deployed — awaiting visual review

Build 7b03075 deployed to retained local VM through make qemu-redeploy:
outpost-0.1.0-0.1.git7b03075b18a6.el10.aarch64. RPM verification passed;
login-manager active/running with NRestarts=0, bluetoothctl installed. VM left
at login for owner visual review. User configuration preserved. Includes pending
login catalog/inheritance fixes and Basin Grid removal. First packaging attempt
failed from disk exhaustion during archive creation; removed only failed
build.JFgE1r and completed test target cache, retaining rollback RPMs. Retry with
9.8GB free succeeded. Log /tmp/outpost-vm-overview-status-deploy-retry.log.
Native pointer-driven popup and geometry checks passed before deployment;
physical Bluetooth operation and owner visual acceptance remain unverified.
No push; gate 6.593 remains open. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Overview status buttons — tested, deploying

Owner approved transparent standalone battery/power, network, Bluetooth and
audio icons at Overview top right, with compact popovers and no enclosing box.
Added a non-modal native shell Status role with bounded top-right geometry;
existing modal input exclusion applies to both footer and status row. GTK status
buttons share existing battery/network/audio panel content and live battery/audio
icons. Popovers anchor below, dismiss on Overview exit and coordinate visibility.
Bluetooth adds adapter status and power toggle through bounded async bluetoothctl;
missing hardware/service is explicit, and packaging requires bluetoothctl.
No pairing or video UI. Transparent buttons have hover/active/focus feedback.
Rocky: 61 shell tests pass (21 ignored), 3 native-shell geometry tests pass,
strict Shell Clippy passes. Native pointer-driven four-popup test passed (4.68s).
An initial programmatic click test lacked popup-grab serials; corrected to the
existing native VNC pointer driver. Logs /tmp/outpost-overview-status.log and
/tmp/outpost-overview-status-native.log. Next: requested VM deployment and visual
review. Gate 6.593 remains open. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# RTX 7ebabaf deployed and verified

Owner-requested improve/user-experience deployment completed at exact 7ebabaf.
Clean Rocky+EPEL AArch64 mock build passed in 4m45s, including %check and artifact
verification. RPM/SRPM and logs saved locally with matching remote checksums.
Only Outpost changed. DNF labels the transaction a downgrade because commit-hash
releases sort nonchronologically; ancestry confirms 7ebabaf follows dd9adb6.
Owner notified before OLM restart; active/running, zero restarts, running manager,
compositor and greeter digests match RPM. rpm -V clean; Basin Grid asset absent.
CIQ 7.3 and SELinux Enforcing unchanged. Temporary build sleep inhibitor ended.
Existing laptop configuration retained; prior dd9adb6 RPM available for rollback.
Next: owner login and physical review of trackpad gestures/background changes.
Gate 6.593 remains open; no push/merge/closure. Concurrent uncommitted development
edits were excluded from the pinned build and left untouched.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Basin Grid removed — tested, not deployed

Owner rejected the factory/industrial scene, visually confirmed as Basin Grid.
Removed its PNG, shared catalog entry, automatic Workspace selection entry,
compositor embedded asset and active design documentation. Packaging uses the
remaining PNG glob, so the asset is no longer installed. Existing saved references
are rejected by the normal background validator and use its existing fallback.
Focused token catalog/import regression passed; diff check clean. No deployment
or push. Gate 6.593 remains open; VM still runs a22941f. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Login selection seeds new Overview — tested, not deployed

Gate 6.593. Removed the duplicate Default — Aurora Fold entry from native login
background choices and corrected catalog indexing. A valid unlocked background
selected on the login form now travels through the authenticated session
environment as OUTPOST_INITIAL_OVERVIEW_BACKGROUND. New preferences use that
selection before the machine's initial design; existing preferences remain
unchanged. Locked and unknown selections cannot seed an override. Login changes
still persist only after successful authentication; the initial machine record
is unchanged. Docs updated.
Rocky tests: login-manager 28 library + 5 binary, greeter 11 (4 native tests
ignored), and focused compositor profile/persistence test passed. Strict manager
Clippy passed. Log /tmp/outpost-login-selection.log. Not redeployed; running VM
remains a22941f. Next: deployment and first-sign-in owner validation. Gate open.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# First-boot artwork deployed and persistence verified

Combined build a22941f installed through make qemu-redeploy as
outpost-0.1.0-0.1.gita22941f5f6b4.el10.aarch64. RPM verification passed.
All identified Outpost system/user/greeter configuration and caches were backed
up to /var/tmp/outpost-before-first-boot-dad34c2.tar.gz in the VM and reset;
factory login-manager configuration restored. Final clean startup selected
violet-strata. Initial record, installed login PNG and catalog PNG match, and
fresh greeter Overview preferences contain overview-background=violet-strata.
Authenticated user's preferences remain absent, ready for first-login review.
A login-manager restart retained both the initial ID and exact PNG bytes without
another initialization event. Service active/running, NRestarts=0. Native display
capture /tmp/outpost-first-boot-a22941f.png shows Violet Strata and violet login
accents. VM is left at login for owner validation. No push; gate remains open.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Shared first-boot login and Overview artwork — final deployment next

Owner additionally requests new Overview profiles to use the same first-boot
login design. The root-owned initial-background record preserves the original
choice independently of subsequent login changes. Preferences load it only when
no user preferences exist; existing Overview choices remain unchanged. Rocky
login-manager 28 library and 4 binary tests and strict Clippy passed; focused
compositor new-profile/persistence regression passed. Log:
/tmp/outpost-initial-overview.log. Initial dad34c2 RPM deployment succeeded.
Owner confirmed resetting all Outpost configuration. Backup is stored in VM at
/var/tmp/outpost-before-first-boot-dad34c2.tar.gz; system, user and greeter settings
and caches were cleared, factory login configuration restored. Final combined
build deployment and clean-start persistence checks are next. Gate remains open.

# First-run random login background — tested, VM deployment next

Gate 6.593. Owner requests a random abstract login background on first boot,
persisted until changed, followed by a clean-configuration VM test. Login manager
chooses uniformly from the eight generated abstract designs using OS randomness
and installs it through the existing validated atomic background persistence path
before starting the greeter. Existing saved backgrounds, explicit administrator
backgrounds and locks suppress initialization. Native login and Global Settings
background controls continue to change the saved selection.
Rocky login-manager tests: 28 library and 4 binary passed; strict all-target Clippy
passed. Log /tmp/outpost-login-first-run.log. Deployment requested; configuration
reset scope awaiting owner answer (all Outpost configuration or login only), with
backup planned before reset. Gate remains open. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Login defaults and background-derived GTK palette — tested, not deployed

Gate 6.593, improve/user-experience. Login now defaults to Aurora Fold, matching
Global Settings, while saved choices and administrator locks remain authoritative.
Existing native GTK dropdowns and switches retain their behavior; the Settings
launcher now uses MenuButton with native popover ownership. Login controls derive
their palette from actual background pixels through the same bounded sampler as
the compositor. Selecting a login background refreshes the palette immediately.
Gray backgrounds stay neutral. Branding PNG artwork retains its supplied colors.
Existing authenticated preference persistence and branding-only handoff remain.

Rocky verification: greeter 11 tests passed (4 display-dependent ignored), login
manager 28 library and 3 binary tests passed, shared sampler and three compositor
palette regressions passed. Isolated native GTK Settings and animation handoff
tests passed. Strict all-target greeter/compositor Clippy passed. Logs:
/tmp/outpost-login-theme.log and /tmp/outpost-login-theme-native.log.
No deployment or push; VM remains on 9b5bcd0. Next: requested deployment and owner
visual review. Active skill .agents/skills/hdae-development/SKILL.md; reload after
context shifts. Gate remains open.

# Global Settings backgrounds and opening latency — tested, not deployed

Gate 6.593. Owner reported slow Settings opening and stale background selection,
and requested Aurora Fold as default/first. Global background page was using its
long-lived process launch environment; it now reads saved preferences first.
Workspace construction uses the same preference-first helper. Background tiles
previously decoded every full-size PNG on GTK's thread, including when restoring
the background page on open. Shared native Picture widgets now receive 288x162
aspect-preserving thumbnails from one decoding worker with a 64-entry metadata-
keyed cache. No parallel rendering path; wallpaper rendering itself is unchanged.
Aurora Fold leads both catalogs and is the new fresh-profile Overview default;
existing selections and random Workspace artwork remain preserved.

Rocky Shell 61 tests pass (20 display-dependent ignored), fresh-profile compositor
regression passes, strict Shell Clippy passes. Fourteen isolated native Settings
invocations pass, including saved Graphite selection, Aurora ordering and async
thumbnail delivery. Background page construction measured 118.7ms in that test;
this is not an end-to-end physical-host click latency claim. Logs on VM:
/tmp/outpost-settings-background-{check,native}.log. No deployment or push.
Next: requested deployment and owner review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Neutral background palettes — fixed, tested, not deployed

Gate 6.593. Owner reported Graphite Current turning green. Shared compositor
sampler discarded neutral pixels and returned the fixed green fallback. It now
retains neutral sample luminance and returns gray when no eligible chromatic
samples exist, including black/white artwork. Transparent/unreadable input still
uses fallback; RGB24 is treated as opaque. Overview/Global Settings and Workspace
updates both use this sampler; no separate palette path was added.
Three focused Rocky regressions passed: actual Graphite Current with neutral
light/dark surfaces/accent/focus, imported gray/black/white/transparent handling,
and colored bundled pixel sampling. Strict all-target Clippy and format/diff
checks passed. VM log /tmp/outpost-neutral-tint.log. No deployment or push.
Next: requested deployment and owner visual review in both Settings scopes.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Immediate hot corners — tested, not deployed

Gate 6.593: added Immediately (0 seconds) to dwell choices; parser accepts 0–30,
with two-second default unchanged. Zero round-trip and all four corner entry,
one-shot, exit and re-entry checks pass. Rocky platform idle test and eight
compositor idle tests pass; Shell release check passes. Log /tmp/outpost-zero-dwell.log.
Next: requested deployment and owner review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Slow login loop and window hover emphasis — tested, not deployed

Gate 6.593, improve/user-experience. Owner approved five-second idle login
crossfades with no pulse, half-second transition frames, and temporary rail
hover emphasis. Login uses the shared PNG Stack; lock remains unchanged, reduced
motion stops the loop, insensitive login pauses it. Startup is now 2.8s and the
shared greeter/OLM departure budget is 3.2s to complete a cycle before the exact
branding-only frame handoff. Window preview retains keyboard focus and saved
stack; other clients and their popups receive a 48% black shade, preview border
uses the focus palette, and the hovered icon uses the matching tinted glow.

Rocky compositor suite: 256 passed, 13 ignored (178.37s serial); greeter 10 passed,
3 ignored, plus isolated GTK test passed (12.43s), including five-second idle
progression and live reduced-motion stop. Two core preview contracts passed.
Strict all-target compositor/greeter Clippy and format/diff checks passed.
Tokens: 32 passed, one existing failure in appearance_variants_do_not_override_widget_geometry.
Reproduced unchanged HEAD with standalone rustc test in /tmp/outpost-tokens-baseline.rs;
no unrelated style changes made. VM logs /tmp/outpost-login-hover-{check,final,final-ui}.log.
Next: requested deployment and owner visual review. No deployment or push this
pass; installed VM remains 9b5bcd0. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts. Gate remains open.

# VM deployment of four-frame login branding

Owner requested deployment. `make qemu-redeploy` installed exact 9b5bcd0a5992
RPM and restarted OLM successfully. Initial packaging failed on a full VM disk;
removed four disposable RPM build directories, retained rollback RPMs, retried.
RPM identity/integrity passed; OLM active/running with NRestarts=0. Current greeter
772494 matches /usr/local/bin/outpost-greeter. An older process 521644 still references
a deleted previous executable and was not mistaken for the new login greeter.
Logs: /tmp/outpost-vm-redeploy-9b5bcd0{,-retry}.log on host. VM has 5.5 GiB free.
Next: owner signs in and reviews four-frame crossfade into desktop. Visual
acceptance remains pending; no push or gate closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Four-frame login branding — tested, not deployed

Gate 6.593, improve/user-experience. Owner requested four PNG crossfades with
clockwise emphasis and confirmed startup/post-login transitions only. Idle login
form and lock remain static. Native GTK Stack crossfades predecoded frames;
shared greeter mark exports bundled assets. Optional /etc/outpost/login-animation/
01.png–04.png override the existing single-PNG fallback. Reduced motion holds the
first frame. Existing transition budgets and branding-only handoff are preserved.
Rocky greeter: 10 regular tests passed, 3 ignored; isolated native splash test
passed, observing all four frame names and active GTK crossfade, form release and
800x600 handoff PNG. Strict all-target Clippy, format and diff checks passed.
Log: VM /tmp/outpost-logo-sequence-check.log. No deployment or push.
Next: requested deployment and owner visual review of startup/post-login motion.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Trackpad Overview gestures — tested, not deployed

Gate 6.593, improve/user-experience. Owner approved trackpad-only three-finger
up to Overview and down to current Workspace. Native libinput gesture stream
feeds a device-bound release-time recognizer; existing set_view_mode handles
animation/focus/reduced motion. Touchscreen and two-finger scrolling unchanged.
Four focused tests passed. Final Rocky compositor suite: 255 passed, 13 ignored
in 94.97s with --test-threads=1; strict all-target Clippy and formatting passed.
Initial parallel full suite was killed by the kernel OOM killer (5.17 GiB RSS);
serial run reduced memory contention and completed. Logs on VM:
/tmp/outpost-trackpad-{check,final,serial}.log.
No deployment, push or closure. Next: requested deployment and physical trackpad
review of up/down, short/cancelled swipes, regular scrolling and lock/wake.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# System battery selection and gesture request

Gate 6.593, improve/user-experience. Owner supplied a report that peripheral
battery scope=Device was being displayed instead of the laptop battery, and
requested investigation of multitouch Overview gestures. Shell battery reader
now excludes Device scope before reading charge/status; missing scope remains
compatible with older system drivers. The idle power-source reader already had
this exclusion. Six direct system-status tests pass; Rocky Shell 59 tests and strict all-target
Clippy pass.
Laptop SSH timed out, so no live sysfs confirmation or deployment.
Owner subsequently approved trackpad-only up/down gestures; see current checkpoint. Existing touch routes native contacts to
apps but has no desktop gesture recognizer; no touchpad gesture handlers found.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.
Next: resolve gesture scope and requested deployment/live battery validation.

# Workspace Settings heading and interface review

Gate 6.593 on improve/user-experience. Requested heading changed and native
regression passed. Fresh Shell tests: 58 passed; Settings harness 13 invocations
passed; real-input Overview/wizard tests passed; four-edge/three-size rail matrix
passed. Review and scope limitations:
[gated evidence](gates-todo/6.593-user-experience/evidence/interface-release-review.md).
Full installed-session click-through blocked: QEMU is not exposed to desktop UI
controls even after owner brought it forward. No deployment or release approval.
Next: owner review of prioritized findings, then accessible installed-session
validation. Only the heading/test changed; other findings remain recommendations.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shift.

# Live battery rail status — tested, not deployed

Gate 6.593 on improve/user-experience. Battery rail icon now reflects capacity,
charging and full state using installed standard symbolic icons. Tooltip shows
percentage/status; absent battery shows external power, read failure unavailable.
Existing sysfs reader is reused; refresh on map/hover and each ten seconds while
mapped. No new sound or notifications. Shell 58 regular tests pass, native GTK
sysfs-fixture icon lifecycle test passes (0.19s), strict all-target Clippy and
formatting pass. Signed commit on current branch; no deployment/push/closure.
Next: requested deployment and owner laptop review.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Rail identification, focus, clock and volume — tested, not deployed

Gate 6.593 on improve/user-experience. Owner approved immediate temporary hover
raise, restore on leave, permanent activation on click, and both visual/audible
volume feedback. Implementation uses existing scene/GTK/notification paths.
Window title tooltips remain per window; no grouping. Inactive borders are muted
neutral; focus keeps the bright theme color. Clock gets extra spacing/padding.
Volume icons follow zero/low/medium/high/muted levels, with two-second feedback
and bounded freedesktop tick playback. RPM adds pw-play and sound-theme runtime
dependencies. No deployment or push.

Core 23 tests pass. Shell 57 regular tests pass; strict Shell/compositor Clippy
passes. Native hover command sequence passes (0.05s), four-edge/three-size rail
matrix passes (23.30s), native volume-icon file updates pass (1.22s). Full
compositor suite passes: 251 passed, 13 ignored (21.94s). Physical hover appearance and
audible feedback remain for requested deployment and owner review.
Signed implementation commit on the current branch. Next: requested deployment
and owner review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Stable login feedback — layout verified

Gate 6.593, improve/user-experience. Owner requested stationary Sign In controls.
Spinner and status now occupy a reserved row below Sign In; opacity transitions
retain allocation through authentication, denial, acceptance and Escape clearing.
The common login/lock form uses the same helper. Native GTK allocation test on
isolated headless Weston passes with the real greeter stylesheet (0.75s); nine
regular greeter tests pass. Initial Xvfb runner unavailable; used existing Weston
harness with optional test filter instead. Formatting and shell syntax pass.
Strict Clippy final result recorded in the gate. Signed commit on current branch;
not deployed. Next: requested VM/host deployment and visual review.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# RTX d976bfa deployed and verified

Owner-requested improve/user-experience deployment completed: d976bfa includes
native touchscreen routing, rail polish and Firefox automatic display scaling.
Clean Rocky+EPEL 10 AArch64 mock build and %check passed; packaging resumed after
owner woke the laptop. Artifact verifier passed. RPM/SRPM checksums match local
copies; artifacts in repository root and logs in .cache/outpost-rpm/mock-d976bfa/.
DNF upgraded only Outpost. After restart notice, OLM restarted active/running with
zero restarts; running manager/compositor/greeter hashes match RPM, rpm -V clean.
CIQ 7.3 and SELinux Enforcing unchanged. Prior d0e695f RPM retained for rollback.
Next: owner login, physical touchscreen taps/drag/scroll, rail and Firefox scale
review. Physical acceptance remains pending; gate 6.593 open. No push/merge/closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Application display scaling — tested, not deployed

Gate 6.593, improve/user-experience. Owner requested correcting application scale
conflicts. Firefox now inherits display density in host and private Workspaces;
shared user.js defaults reset old forced scale and compact density on next launch.
Application text size is labeled separately from Desktop zoom. No GTK/Qt display
scale overrides were found in launch code; compositor output scaling is retained.

Rocky checks: compositor Firefox regression passes; workspace suite 51 passed,
2 ignored; strict compositor and workspace all-target Clippy pass. Real Firefox
headless startup with an old disposable profile reset devPixelsPerPx=1.0 and
uidensity=1 to their built-in defaults, exit 0. Formatting/diff checks pass.
No running browser preferences changed, no deployment or push. Next: requested
deployment, restart Firefox, and compare physical sizing at 100/150/200%.
That visual multi-toolkit comparison remains unverified. Signed commit on the
current branch; gate remains open.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Native touchscreen routing — tested, physical validation pending

Owner approved native touch on improve/user-experience within gate 6.593.
Implemented a Wayland touch seat, device-slot/seat-ID tracking, shared hit testing,
native client/GTK delivery, compositor tap actions, touch move/resize, cancellation
and fail-closed locker routing. Shared idle/wake filtering consumes entire wake
contacts. No kernel or upstream package changes. Advanced desktop gestures and
on-screen keyboard are outside this pass.

Six focused regressions now pass. The first multi-contact test exposed Smithay's
sequence-wide first-surface grab; routing bookkeeping was corrected to match it.
A cancellation-after-frame regression covers the pinned Smithay workaround.
Full compositor suite: 251 passed, 13 ignored. Final six touch regressions and
strict all-target Clippy pass in the isolated Rocky build tree; formatting passes.
Idle accounting preserves remaining contacts after device removal.
Delivery: signed implementation commit on the existing branch.
Next: requested deployment and physical touchscreen validation.
No deployment, push, merge or gate closure. Running VM/host unchanged by this work.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Bottom rail, horizontal clock and focus glow — tested, not deployed

Gate 6.593 on improve/user-experience. Owner approved bottom defaults for newly
created Workspaces, a readable inline horizontal clock, and a soft tinted icon
glow matching the focused window border, plus a divider between status icons and
clock. Implemented in shared preference/layout,
GTK clock and compositor window-state paths. Reused closed slots also reset to
Bottom/Medium; saved explicit placement survives reload. Focus updates retain
buttons when identities/order are unchanged and do not re-lock the keyboard.

Shell 56, Tokens 32 (known unrelated stylesheet failure excluded), compositor 245
pass. Native clock/layout matrix, rapid resize and focus-state update tests pass;
44px bottom capture inspected. Strict Shell Clippy and formatting pass. Final
compositor rail checks (10) and strict Clippy pass after shared configuration
extraction. Divider matrix rerun passes (25.24s), Shell 56 and strict Clippy pass;
small bottom-rail capture inspected.
No deployment: VM retains earlier running binaries. Next: owner review/requested deployment. Changes committed with sign-off. No push/merge/closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Mock rebuild and RTX deployment verified

Packaging commit d0e695f on improve/user-experience includes bd45706 rail presets.
Clean rocky+epel-10-aarch64 mock rebuild passed (5m47s), all ten manifests and
%check; artifact verification and local/remote checksums passed. README documents
CRB plus EPEL and the source-only make srpm path. Build tools are repository RPMs;
Cargo uses bundled sources and a fresh offline home. RPMs and logs retained locally.
DNF upgraded only Outpost; notified owner and restarted OLM, observed active/running
with zero restarts. rpm -V passed; CIQ 7.3 and SELinux Enforcing unchanged.
SSH briefly timed out, then recovered. Running OLM, compositor and greeter
executable hashes match the new RPM; OLM remains active with zero restarts.
No cause is assigned to the transient SSH loss. Next: owner physical login/rail
review. Gate 6.593 has detailed evidence and remains open. No push/merge/closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Three rail size presets — tested, not deployed

Owner approved Small/Medium/Large after observing fuzzy icons at odd widths.
Native GTK choices now select 44/56/68px, Medium default; old widths migrate to
nearest preset. Shell 56 tests, nine compositor rail tests, three native GTK
regressions, strict Shell/compositor Clippy and formatting pass. Native matrix
checks whole logical-pixel icon origins on every edge at each preset, popup
opening, clock containment and rapid shrinking with Settings open. Fractional
output scaling is not newly verified. Tokens 31 pass with the known unrelated
stylesheet geometry failure excluded. Running VM retains 201e9d0 Shell.
Next: owner review or requested deployment. Signed implementation commit on
improve/user-experience; no push/merge/closure. Gate 6.593 remains open.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Rapid rail shrink fix — deployed

201e9d0 Shell installed and active rail restarted; compositor/session retained.
Source and installed/running artifact hashes match. Rollback:
/var/tmp/outpost-before-rail-resize.YYmWDD. Native regression reproduced 68px GTK
allocation after a 44px preference before the fix, and passes afterward with
Settings open. Four-edge/three-size matrix now passes without test-only preferred
size updates; Shell 56 and strict Clippy pass. Live 44px capture inspected; actual
fast-drag acceptance remains with owner. Gate 6.593 on improve/user-experience
remains open. No push/merge/closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Rail size polish — deployed to local VM

Owner requested deployment of 02499b1. Tracked crate inputs match the build tree
by SHA256; release compositor and Shell installed with matching artifact hashes.
Includes weekday above date/time. Login manager restarted active/running with
zero restarts and a fresh greeter. Rollback:
/var/tmp/outpost-before-rail-polish.dt07w5. Development binary deployment; RPM
metadata unchanged. Next: owner signs in and tests Workspace → Rail location/size,
44–68 range, centered 56 default, uninterrupted dragging and readable icons.
Gate 6.593 stays open on improve/user-experience; no push/merge/closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Rail size polish — tested, not deployed

Gate 6.593, improve/user-experience. Owner selected 44–68px with centered 56px
default. Slider waits for pointer release before saving and restores keyboard
focus after acknowledgement; rejection rolls back. Main/status icons retain
24/20px minima and even-pixel growth. Existing custom sizes remain, capped at 68.
Compact padding keeps the three-line clock inside the smallest horizontal rail.

Core 21, Tokens 31 (known unrelated stylesheet failure excluded), Shell 56 and
compositor 244 tests pass. Real pointer/keyboard regression and four-edge/three-size
native popup/layout tests pass; captures inspected. Strict Shell/compositor Clippy
and formatting pass. Installed VM still runs the earlier rail build; neither this
change nor the prior weekday addition has been deployed. Next: owner review or
requested deployment. No push, merge or gate closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Rail weekday added — tested, not deployed

Owner accepted the top-rail fix. Added localized abbreviated weekday above date
and time with matching style and proportional padding. Shell 55 tests and native
four-edge/three-size layout/popup test pass; three clock lines remain unclipped,
including the 48px horizontal rail. Top capture inspected. Running VM retains
b2337cb; this weekday addition has not been deployed. Gate 6.593 remains open.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Top-rail popup sizing fixed and deployed

Gate 6.593, improve/user-experience. GTK received clicks but closed oversized
panels: requested 720px versus 664px compositor allowance after reserving Top rail.
Shell now sizes from actual edge/thickness and refreshes on opening/rail changes.
55 Shell tests, native panel opening at four edges/three sizes, compositor sizing
regression and strict Shell Clippy pass. Tokens has one verified pre-existing
light stylesheet test failure (31/32 pass). Installed only the new Shell; rail
restarted with desktop session retained. Real VM clicks open Files and Settings.
Rollback /var/tmp/outpost-before-rail-popup.G5JGlK. Owner validation next.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.
No push, merge or gate closure.

# Configurable rail — deployed to local VM

Owner requested deployment. 867c636 compositor/Shell built from SHA256-verified
sources and installed with matching artifact hashes. Login manager restarted,
active/running with zero restarts. Rollback retained at
/var/tmp/outpost-before-rail-settings.4ychpW. Includes writable-share default.
Development binaries; RPM metadata unchanged. Owner should validate Workspace
Settings → Workspace → Rail location/size, inward panels and restart persistence.
Gate 6.593 remains open; no push/merge. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Configurable Workspace rail — ready for review

Gate 6.593, improve/user-experience. Per-Workspace edge (all four sides) and size
48–96 logical pixels, with proportional icons/targets and current Left/62 default.
Main panels follow rail: top-left for left/top, top-right for right, bottom-left
above bottom. Shared domain geometry controls windows, input and rendering.
21 Core, 242 compositor and 55 Shell tests pass; final 7 rail tests, native GTK
four-edge/three-size test and strict Clippy pass. Top/right captures inspected.
Not deployed. Next: owner review and requested installed-VM validation.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.
No push, merge or gate closure.

# Capability/share polish — deployed to local VM

Owner requested redeployment. dd49ef9 compositor and Shell installed with matching
source/artifact SHA256 verification; login manager active/running, NRestarts=0,
new greeter started. Rollback: /var/tmp/outpost-before-share-polish.1E4fE5.
Initial link failed for disk space; only disposable compositor/Shell debug caches
were removed, leaving 2.8GiB free. Release build and deployment then succeeded.
Development binaries, RPM metadata unchanged. Owner validation pending, including
native Browse chooser. Active Gate 6.593, improve/user-experience; skill
.agents/skills/hdae-development/SKILL.md, reload after context shifts.

# Share form polish — ready for review

Shares now use grouped cards with Browse, destination, a right-aligned write-access
switch and compact Add/Remove controls. Network matches capability rows. Native
wizard and Shell tests pass; strict Clippy passes. Screenshot inspected. Not
deployed; native folder-chooser acceptance remains for installed-session review.
Gate 6.593, improve/user-experience. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Capability rows — ready for review

Creation Capabilities now use compact Settings-style rows and right-aligned GTK
Switches, including root access. Full-list screenshot inspected and native wizard
checks pass. Source change is not deployed; VM still has the prior wizard build.
Continue Gate 6.593 on improve/user-experience. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# GTK4 Workspace wizard — deployed to local VM

Owner requested deployment for validation. Compositor and Shell release binaries
from 34039c5 are installed; build-source and installed-artifact checksums match.
Outpost Login Manager restarted successfully, active/running with zero restarts;
new greeter started. Rollback binaries: /var/tmp/outpost-before-workspace-gtk.u6deu4.
Development binary deployment; RPM metadata unchanged. Owner should sign in and
review Overview → New Workspace, profile tiles, footer, Isolation and Capabilities.
Installed-session visual acceptance remains pending. No push, merge or gate closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# GTK4 Workspace creation — ready for review

Gate 6.593, improve/user-experience. New Workspace, Isolation/shares and
Capabilities now use GTK4. Profile choices are wrapping selectable tiles as
requested. Root is on Capabilities; only verified OS/container controls are shown.
Missing enforcement and the Host Access persistent-storage defect are tracked in
docs/WORKSPACE-CAPABILITIES.md, without expanding this implementation scope.

Evidence: 55 Shell tests pass plus the real pointer/keyboard wizard test, including
release cancellation, selection, page persistence and launch-error recovery.
Default/compact tile captures inspected; compact content scrolls with actions fixed.
Strict Shell, compositor and Workspace Clippy pass. Compositor suite: 241 pass,
13 opt-in ignored; latest submission validation test passes after rollback fix.
Workspace suite: 33 pass, 2 opt-in ignored; six private namespace OS probes pass.
Not deployed to the running session. Rename/context/close and notifications remain
for subsequent migration slices. Next: owner visual review and requested deployment.
No push, merge or gate closure. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts.

# GTK4 checkpoint 1 — deployed to local VM

Owner requested deployment. b02e877 compositor and Shell release binaries are
installed with matching build/installed checksums. Login manager restarted;
new greeter compositor started and service is active with zero restarts.
Rollback: /var/tmp/outpost-before-gtk4.cbx6QZ. Development binary deployment;
RPM metadata unchanged. Owner can sign in and review footer and Power controls.
Full-session input/zoom/recovery and visual acceptance remain pending. Stop at
checkpoint 1; no groups 2–3, push, merge or gate closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# GTK4 control consolidation — checkpoint 1 verification

Owner approved the checkpoint plan. Overview footer and Power now use GTK4
Button and native windows through the existing authenticated shell surface host.
Custom Cairo footer/Power drawing and widget input state were removed. Shared
matte styling depresses only on :active. Workspace policy remains compositor-owned.
Working branch: improve/user-experience. No deployment or installed-binary changes;
owner login-transition review remains uninterrupted.

Evidence: 241 compositor and 54 Shell tests pass; real pointer/key tests pass on a
private Weston display. All 13 existing native Settings regression runs and strict all-target
Clippy checks pass. Evidence is recorded in Gate 6.593. Native full-session routing, zoom and process recovery still
need installed-VM review; do not treat private Weston tests as that evidence.
Stop for checkpoint review before groups 2–3 (Workspace controls, notifications).
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# GTK4 control consolidation — audit ready for alignment

Owner requested standard GTK4 primitives throughout desktop controls. Audit and
proposed migration/checkpoint groups are recorded in Gate 6.593. Current Settings,
sidebar apps and greeter are already native GTK4. Remaining custom widgets are
Overview footer/Power, Workspace creation/rename/context/close controls and
interactive notification toasts. Reuse the existing authenticated native shell
surface path; compositor retains scene and policy authority. Next: owner confirms
checkpoint plan before migration implementation. Continue improve/user-experience;
no deployment while login transitions are under review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Overview footer click behavior — ready for review

Gate 6.593, improve/user-experience. Footer controls now depress only while the
left button is held over the original target and activate on matching release.
Releasing outside or over another target cancels; dragging back inside rearms.
The custom release is consumed before forwarding input to native panels.
Four targeted Rocky release tests and strict all-target Clippy pass; formatting
and diff checks pass. Not deployed: owner is testing the login transitions and
this change does not restart the VM. Next: review/deploy when requested. Footer
remains compositor-drawn; a GTK migration is a separate prospective change.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.
No push, merge or gate closure.

# Continuous login branding — deployed for review

Gate 6.593, improve/user-experience. Logo stays visible through successful login;
the exact GTK branding frame primes desktop scanouts and fades directly into the
ready desktop. Cold login starts black and crossfades from logo into the form.
OLM uses separate reserved VTs to retain the old frame until desktop presentation,
and activates the greeter VT on return. Worker/manager cleanup restores terminal
mode; unavailable spare VT retains sequential-login fallback. Lock is unchanged.

Evidence: 244 compositor, 31 manager and 9 Greeter tests plus native GTK lifecycle
pass; strict all-target Clippy passes. Two live keyboard-driven VM logins reached
frame-ready then desktop-presented; actual branding frame inspected. Local VM
updated as a development binary deployment; rollback retained. Physical hardware
and subjective animation acceptance remain pending. Next: owner reviews startup
and sign-in transitions in the VM. No push/merge/gate closure.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# VM deployment — ready for visual review

Deployed code revision 1236057 from improve/user-experience to the local Rocky
VM. Release builds of compositor, shell, greeter and login manager succeeded;
installed binaries match build artifacts. Login manager is active, and session
556 is the active Wayland greeter on VT1. Running manager/compositor/greeter
checksums match installed binaries. This is an incremental development deployment,
not a new RPM; the previous package identity is unchanged. Previous binaries are
retained at /var/tmp/outpost-before-1236057.QanPKv on the VM. Build log:
/tmp/outpost-vm-deploy-1236057.log on the host. VM disk has 1.4 GiB free.
Next: owner signs in to review the logo pulse and desktop fade, plus pending UI
changes. Visual acceptance and physical-host review remain pending. Gate 6.593
stays open. Active skill .agents/skills/hdae-development/SKILL.md; reload after
context shifts. No push or merge.

# Login-to-desktop fade — ready for review

Gate 6.593, improve/user-experience. Login acceptance triggers the shared logo
pulse immediately, ends on black, and desktop fades in after rail buffers arrive.
Startup reveal remains eased; lock mode unchanged. Fixed EOF-delayed acceptance.
Greeter 9, native lifecycle 1, compositor 243 and manager 28 tests pass. Strict all-target
Clippy passes. Not deployed; next requested deployment/hardware review. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts. No push/merge.

# Login splash — ready for review

Gate 6.593, improve/user-experience. Login starts black, fades in the logo,
completes one pulse and reveals the form (1.8 s). Optional transparent PNG at
/etc/outpost/login-logo.png; bounded decoder with native mark fallback. Lock mode
bypasses startup animation; reduced motion uses a steady hold. Seven Greeter and
two compositor tests plus native GTK lifecycle/image test pass; strict Clippy
passes. Centered native screenshot inspected. Not deployed; next requested
hardware boot review/deployment. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts. No push/merge/gate closure.

# Overview footer feedback — ready for review

Gate 6.593, improve/user-experience. Owner confirmed Overview footer changes:
removed nonfunctional Search and centered the three remaining buttons; added
recessed hover styling and explicit hover redraw for hardware cursor movement.
Three Rocky footer tests and strict all-target Clippy pass; formatting/diff checks
pass. Rendered compact preview inspected. Not deployed; next is owner review
and coordinated deployment. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts. No push/merge/gate closure.

# Rail width adjustment — ready

Gate 6.593, improve/user-experience. Rail is 62 logical pixels (was 72);
icons and controls unchanged. Tokens 32 and rail/layout regressions 6 pass.
Not deployed. Next: requested redeployment/review alongside pending settings fixes.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.

# Settings zoom and wallpaper corrections — ready for review

Gate 6.593, improve/user-experience. Transparent Global Settings surroundings;
zoom reconfigures native roots and refits centered content; wallpaper changes
invalidate the complete Workspace cache; both manual pickers include all artwork.
Shell/Compositor/Tokens and strict Clippy pass. Native resize/page walks pass;
shared-catalog widget assertion also passes. Not deployed. Next: requested
deployment and hardware visual confirmation.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shifts.
No push/merge/gate closure.

# Login display idle timeout — ready for review

Gate 6.593, improve/user-experience. Login-only five-minute DPMS timeout added;
existing input wake handling retained. Seven idle regressions pass in Linux VM.
Not deployed; physical login blank/wake validation pending. Next: requested
deployment and review. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts. No push/merge/gate closure.

# Six-item matte UI audit — ready for review

Gate 6.593, improve/user-experience. Owner clarified the missing Overview action
strip must be implemented. Audited all six original recommendations; completed
action strip, live app counts, spatial Hot Corners, rail edge/selected tab, Files
keyboard focus, and a dropdown foreground defect discovered visually. Detailed
coverage table is in the active gate. Tokens 32 / Shell 54 / Compositor 239 pass,
strict Clippy passes, native compact/standard/2x/managed page walks pass with no
GTK warnings. Native captures reviewed. Not deployed; installed VM remains on the
previous sidebar sizing fix. First-run root default is also awaiting deployment.
Next: owner review/deployment request. No push/merge/gate closure. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.

# First Workspace root default — ready

Gate 6.593, improve/user-experience. New users' automatically created Host Access
Workspace now permits root escalation. Existing preferences and administrator
restrictions remain unchanged. Targeted Rocky release regression passes across
fresh/reloaded/legacy/admin-restricted cases. Not deployed; next is continued user
review or requested deployment. Active skill .agents/skills/hdae-development/SKILL.md;
reload after context shifts. No push, merge or gate closure.

# Sidebar popup correction — deployed to local VM

Gate 6.593, improve/user-experience. Corrected popup minimum sizing to include CSS
chrome and use monitor bounds before opening. Owner confirmed panels open again.
Bottom status popups are now fixed-size per owner request; workflow panels retain
resizing. Shell unit tests, strict Clippy, native restoration/resize/page-walk tests
and new popup sizing regression pass. Clean Shell deployed without restarting the
session; diagnostic launcher removed. Next: owner continues VM review. No push,
merge or gate closure. Active skill .agents/skills/hdae-development/SKILL.md; reload
after context shifts.

# Matte desktop panels and persistence — ready for review

Active gate 6.593, branch improve/user-experience. Owner approved the smooth Ember
matte mockup plus larger resizable panels and Files/Settings navigation persistence.
Implemented shared matte materials, quieter grouped Settings, larger still previews,
Workspace framing/captions, capped screen-aware panels and saved sizes. Files restores
folder/sort/selection/scroll with missing-folder fallback; Workspace Settings is
scoped, Global Settings shared. Explicit page links still work. No transient actions
are restored. Native resize remains anchored to the rail/center.

32 Tokens, 20 Core, 54 Shell and 237 Compositor tests pass; strict Shell/Compositor
Clippy passes. Private Weston page walks pass compact/standard/2x/managed layouts,
including native reconstruction and resize regressions. Screenshots inspected; see
gates-todo/6.593-user-experience/GATE.md and docs/DESIGN-SYSTEM.md. Review artifacts
are reproducible with tools/test-settings-ui.sh. Installed VM/host unchanged.
Next: owner visual review and requested deployment; live Outpost pointer-drag review
pending. No push/merge or gate closure. One coherent signed UI commit includes the
checkpoint. Active skill .agents/skills/hdae-development/SKILL.md; reload on resume.

# Lock-to-sleep fade — ready for deployment

Active gate 6.593, branch improve/user-experience. Owner reports deployed fb10ada
now wakes to the lock screen and restores the existing Workspace after unlocking.
Requested a fade to black before sleep. Implemented a 600ms smooth fade after the
lock surface is ready, using the existing CPU/GPU composition path. Suspend waits
for black-frame presentation. Input cancels; reduced motion skips animation but
still presents black. Six idle tests and strict all-target release Clippy pass.
Not deployed; next: deployment agent installs signed fade commit, owner repeats
hardware suspend to review transition. No push/merge or automatic suspend.
Active skill .agents/skills/hdae-development/SKILL.md; reload on context shifts.

# Hardware suspend recovery — fix ready for deployment

Active gate 6.593, branch improve/user-experience. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.
Owner authorized hardware tests and logged in to deployed fe8610f. Display sleep
and input wake passed; system suspend locked first but compositor exited after
transient DRM EACCES during suspend, returning to login. Kernel suspend/resume
itself succeeded. Restored AC sleep Never; display 30 minutes, battery 10 minutes.
Implemented bounded transient DRM recovery preserving session/GPU resources.
Seven resume tests and strict Clippy pass. Hardware fix not deployed or retested.
Next: deployment agent installs signed fix; user logs in and repeats timed suspend,
then verify same session survives and password is needed to unlock. User must wake
with power button: no RTC wakealarm. Gate remains open; no push/merge.
See gates-todo/6.593-user-experience/evidence/hardware-sleep-wake.md.

# Global Settings idle controls — ready for review

Active gate 6.593, branch improve/user-experience. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.
Owner confirmed temporary corner inhibitors only while the pointer stays there,
one-shot lock/saver activation, system sleep Never on AC/no battery and 10 minutes
on battery. Latest decision supersedes Never: display sleep defaults to 30 minutes
on every power source. All four corners default to No action, dwell two seconds.
Naming/shortcut grid committed in c7bbb0e. Persisted idle settings, native controls,
corner dwell, bounded power worker and display wake handling now implemented.
Automatic suspend locks first and honors OS inhibitors; managed lock policy remains.
235 compositor tests, 51 Shell tests, 27 Platform tests and strict Clippy pass.
Native compact/standard/2x/managed page walks and asynchronous control tests pass.
No installed desktop changed. Signed implementation commit includes this checkpoint.
Next: owner review and coordinated deployment; hardware sleep/wake remains pending.

# Settings scrolling — deployed to local VM

Active gate 6.593, branch improve/user-experience. Active skill
.agents/skills/hdae-development/SKILL.md; reload after context shifts.
Signed fix 26fdb72 corrects natural-scroll inversion, seeds macOS QEMU guests
disabled, and partitions scanout damage to prevent repeated alpha blending.
229 compositor tests, strict Clippy, QEMU harness and physical offscreen GPU
brightness regression passed. Local RPM git26fdb72b7f56 installed and verified;
OLM active, zero restarts. Persisted natural-scroll=disabled for the VM user.
An old graphical session survived the OLM restart with deleted executables;
terminated session-301.scope, then killed its remaining processes after they
ignored termination. Only the newly installed greeter compositor remains live.
This deployment lifecycle issue is recorded, not fixed in this scrolling patch.
Physical installed session unchanged. Next: owner signs into VM and reviews
scrolling; physical deployment remains coordinated with the hardware agent.
See docs/SETTINGS-REVIEW.md for regression evidence.

# Existing Settings review — ready for owner review

Active gate: [6.593](gates-todo/6.593-user-experience/GATE.md), branch
improve/user-experience. Owner approved fixing/polishing existing pages only.
Active skill: .agents/skills/hdae-development/SKILL.md; reload complete skill,
reference, project documents and gate after context shifts.

Implemented packaged stills, asynchronous acknowledged controls with rollback,
nonblocking image import/removal, Audio/Wi-Fi refresh, shortcut saves, fixed-width
navigation, immediate page switching and shared control styling. All twelve pages
are documented in docs/SETTINGS-REVIEW.md. No additional features or host deployment.

Evidence: 51 Shell +31 Tokens tests pass; six compositor preference and two Random
pool/policy regressions pass; strict Shell Clippy passes. Private Weston tests pass
for delayed/rejected saves, shortcuts, mocked Audio/Wi-Fi and all twelve pages at
800×600, 1000×700 and 2× scale. Screenshots /tmp/outpost-settings-review-final;
reproduce with tools/test-settings-ui.sh. Actual hardware actuation/owner visual
acceptance remains pending. Managed 45-second/12-second caps and final serialized
shortcut lease release passed native checks. Final screenshots inspected; no
crossfade overlap or clipped controls at the reviewed sizes. Changes are delivered
in the signed Settings repair commit containing this checkpoint. Next: owner review
and deployment coordination with the hardware agent. No push/restart/deployment.

# Solar motion and Sun surface follow-up

Active gate: [6.593](gates-todo/6.593-user-experience/GATE.md), branch
improve/user-experience. Active skill .agents/skills/hdae-development/SKILL.md;
reload complete skill, reference and authoritative project/gate after context shift.
Owner confirms GPU initialized but Sun motion jerks; supplied images expose flat
photo projection stretching. db1f83a deployed by hardware agent, journal confirms
both GPU rendering paths active; live sample ~42 submitted fps (not unique scene updates).

Implemented reusable screensaver texture upload, render requests before pageflip
wait, coalesced production and reduced-motion idle, render-start frame deadlines,
and blended world-fixed photographic Sun projections/filtering. No flight,
resolution or isolation change. Release tests: 227 passed / 12 ignored, additional worker suite
8 passed / 1 ignored and strict Clippy passed. RTX final offscreen Sun ~7.7 ms native / ~11.6 ms at 4K;
upload reuse saves ~19-23 percent in isolated test. Final projection-orientation GPU check passed. No deployment/restart/push.
Next: hardware agent deploys the signed branch commit for live pacing and owner
review. The offscreen checks do not establish live presentation smoothness.

# User experience optimization — RTX buffer import

Active gate: [6.593](gates-todo/6.593-user-experience/GATE.md), branch
improve/user-experience. Active skill .agents/skills/hdae-development/SKILL.md;
reload completely after context shifts, then reference, project documents/gate.

Hardware agent deployed ad88c73 (recorded in 631a6ba). Owner reports EGLImage
failure and authorizes direct investigation. No restart/deployment in this task.
NVIDIA 620.85.02 context succeeds, but old implicit GBM scanout import fails.
An offscreen render-node probe reproduced that failure and rendered successfully
with explicit driver-advertised modifiers. Root cause: discarded layout metadata.

Fix implemented: allocate with explicit EGL-renderable modifiers and
RENDERING|SCANOUT flags; preserve modifier in exported DMA-BUF and set KMS
MODIFIERS flag. Implicit allocation remains only for drivers without explicit
render modifiers; errors retain CPU fallback. No upstream patches.
Strict Clippy, formatting and focused ordinary regression passed. RTX production-
helper probe passed 800x500, 2880x1800 and 4K import/render/upright-readback/KMS
registration with no modeset/pageflip/master acquisition. Primary node required
sudo because greeter owns it; unprivileged render-node reproduction and image
parity passed. Workspace pixels exact, Overview mean error <=0.196/255 at
100/150/200 percent. Fix committed with this checkpoint. Next: hardware agent
deploys current improve/user-experience, verifies GPU-enabled journal and live
Sun/starfield pacing. Installed session unchanged; gate remains open for review.

# Combined hardware fixes PR submitted

PR26: https://github.com/gmkurtzer/outpost/pull/26, fix/suspend-resume -> main.
Owner explicitly authorized publication; no merge. Gate 6.592 remains open
for post-deployment physical sleep/resume testing and review.

# Suspend/resume: deployed for owner validation

Gate 6.592 on fix/suspend-resume; combined RPM git57174d25ad6d installed on
192.168.0.151 with explicit owner authorization. rpm -V clean; OLM restarted,
active, zero restarts. Running compositor matches installed binary, scanout
2880x1800, sampled CPU 0.0%. No reboot. Existing fixes through f2e7018 included.
Release tests 219 pass/4 ignored, strict Clippy and RPM verification passed.
Owner will return to validate. Next: physical UI and repeated sleep tests;
no post-deployment suspend test or claim of hardware fix yet. Retain fallback.
No push/merge. See gate for evidence. Active skill:
.agents/skills/hdae-development/SKILL.md; reload after context shift.

# Suspend/resume: awaiting logout for hardware validation

Gate 6.592, branch fix/suspend-resume, includes prior fixes through f2e7018.
Release tests 219 pass/4 existing ignored; six recovery tests pass; strict
Clippy and RPM checks pass. Package git57174d25ad6d is staged and verified on
192.168.0.151, not installed. Existing e0198f6ae6f7 RPM retained for rollback.
Owner has a signed-in session; waiting for save/logout confirmation before
install/restart and physical suspend tests. See gate for paths and checksums.
No push/merge. Active skill .agents/skills/hdae-development/SKILL.md; reload
required after context shift. Next action: install only after confirmation.

# Suspend/resume recovery

Owner approved gate 6.592 on fix/suspend-resume, retaining all login-settings-polish
fixes through f2e7018. Implement seat lifecycle and bounded page-flip recovery,
test and deploy for hardware review. No push/merge before review.
Active skill .agents/skills/hdae-development/SKILL.md; reload after context shift.
See gates-todo/6.592-suspend-resume/GATE.md.

# Current checkpoint

## Hardware appearance follow-up
- Owner requests original larger rail and bright application borders; confirms
  background-only Workspace colors with Theme/Accent removed. Gate 6.591,
  fix/login-settings-polish; committed a9b33415aabc and RPM built. Tests and
  strict Clippy passed; see gate for precise results.
- Deployment blocked: 192.168.0.151 SSH timed out; then Host is down, incomplete
  ARP on en0. No install/restart occurred; hardware remains e0198f6ae6f7.
- Next: restore host connectivity, transfer local cached RPM, install (dnf
  downgrade because hash ordering), verify and restart OLM for review.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## First hardware follow-up
- Owner requests four layout/motion fixes and redeployment to gmk@192.168.0.151.
- Active gate 6.591, branch fix/login-settings-polish. Layout scaling, cached-RAM
  scanout, prepared Overview wallpaper and bounded parallel scene rows fixed.
- SSH restored. Compositor 212 pass/4 ignored, Shell 50 pass/1 ignored; strict
  Clippy passed. Hardware scene benchmark improved landscapes from 70-125 ms
  to 16-23 ms at native 2880x1800; Gravity 12 ms, Solar 15 ms.
- Deployed RPM e0198f6ae6f7 to hardware; checksum/rpm verification passed.
  OLM restarted, active, zero restarts; greeter at 2880x1800. Final worker
  isolation and all-scene production tests passed.
- Next: owner signs in and reviews all four reported issues. No push or merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## PR delivery
- Owner authorizes committing all work, pushing fix/login-settings-polish and
  opening a PR against main. Merge is not authorized.
- Runtime changes are committed and installed in the review VM; latest RPM
  6ca1076bb543 verified clean. PR #25 is open:
  https://github.com/gmkurtzer/outpost/pull/25
- Gate 6.591 remains open for review. Finder metadata is ignored.

## Files theme polish
- Owner requests Workspace-matched Files colors on the existing branch/gate.
- Inner GTK listview, fields and Places selection now use shared palette tokens.
- Tokens 30 pass; Shell 50 pass/1 ignored; token strict Clippy passes.
- RPM 6ca1076bb543 installed and verified; rpm -V clean, login manager active.
- Next: owner visual review. No push/merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## Sidebar and title editor repair
- Owner reports missing sidebar and unusable name selection. Same gate 6.591
  and fix/login-settings-polish branch.
- Live logs show new shell activated an older session GTK instance and exited;
  compositor had no shell recovery. NON_UNIQUE shells/settings and bounded
  shell restart added. Title caret/selection added in existing rendering path.
- Commit 9c92ef7 deployed as matching RPM; rpm -V clean. Rocky compositor
  208 passed/4 ignored; Shell 50 passed/1 ignored; strict lint passes.
- Live recovery verified: terminating shell 450820 caused automatic replacement
  450933 and mapped rail/empty surfaces within 0.4 s of detection. Compositor
  450760 and authenticated session remained running.
- Next: owner reviews title selection and sidebar interaction. No Git push/merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## Random screensaver settings
- Owner requested Random with per-scene checkboxes; confirmed one choice per
  idle activation. Same gate 6.591 and fix/login-settings-polish branch.
- Random mode/pool persist, manual mode retained, preview samples pool, active
  run retains its chosen scene. Administrator allowlists remain enforced.
- Host Shell 50 passed/1 ignored; strict Clippy passes. Rocky screensaver
  suite and strict all-target compositor Clippy pass.
- Owner requested deployment. RPM 3e5162a93b85 installed and verified; rpm -V
  clean, login manager restarted and active, greeter running. Includes Random
  and lock-screen Settings removal. Next: owner native review. No Git push/merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## Lock-screen Settings repair
- Active gate 6.591, branch fix/login-settings-polish. Owner authorizes repair
  and restart of the frozen review session.
- Modal popup placement was missing; repair uses existing scene/input path.
- Core 20 tests, Rocky compositor 203 tests (4 ignored), strict Clippy pass.
- Fix 57ad674 installed as RPM 57ad674a1609; rpm -V clean. Login manager
  restarted and active. This deployment includes the settings ownership audit.
- Follow-up: owner requests no Settings on lock screen. Removed in source;
  login settings retained. Strict greeter Clippy passes; known catalog-index
  test still fails (3 others pass). Removal not yet installed. No push/merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload required.

## Settings ownership audit checkpoint
- Owner requested a full Workspace/global settings audit and explicitly chose
  independent Workspace theme and application appearance.
- Active gate remains 6.591 on fix/login-settings-polish; no push or merge.
- Ownership matrix: docs/SETTINGS-SCOPE.md. Global pages moved out of Workspace
  navigation; search routes to Overview. Scoped appearance persistence, launch
  values, shell refresh and private GTK stylesheets implemented.
- Host Shell: 50 passed, 1 native-display test ignored; strict Clippy passes.
  Tokens: 29 passed. Workspace supervisor is Linux-only; validate in Rocky.
- Rocky: compositor 203 passed/4 ignored; Shell 50 passed/1 ignored; Workspace
  33 library, 17 supervisor and 1 compatibility tests passed. Strict all-target
  Clippy passed for all three. Logs /tmp/scope-outpost-*.log. Formatting passed.
- Audit changes are now installed with lock-popup fix 57ad674.
- Next: review audit findings and perform native interaction review.
  No biometric feature added; no publication authorized.
- Active skill .agents/skills/hdae-development/SKILL.md; reload after context shift.

## Overview control fixes
- Active gate: gates-todo/6.591-overview-controls/GATE.md (partial; native VM
  interaction and owner visual review pending).
- Branch fix/login-settings-polish. Native GTK replacement committed in 92dbe2d;
  final focus guards preserve lock-screen focus during Settings lifecycle events.
- Overview Settings reuses Workspace navigation, widgets, theme and background
  helpers in a centered native GTK dialog. Image-heavy pages load lazily and
  scene thumbnails render outside the compositor. Old Cairo settings removed.
- Host Shell: 49 passed, 1 ignored; Rocky compositor: 202 passed, 4 ignored.
  Strict all-target Clippy and formatting passed. Native widget screenshot test
  could not run from SSH (correct client attribution rejection) or macOS test
  worker (GTK main-thread requirement). QEMU is unavailable to the CUA tool.
- Final RPM 6ad8fa452627 installed and verified successfully; login manager
  restarted to greeter. Log: .cache/outpost-rpm/overview-review/native-final-redeploy.log.
  All six isolated scene thumbnails generated successfully at320x180.
- Next: owner signs in and reviews shared native
  controls, dropdowns, dismissal and responsiveness. No push, PR or merge.
- Active skill .agents/skills/hdae-development/SKILL.md; reload skill, required
  references and checkpoint after context shifts.

## Solar flight accepted
- Owner accepted final visual review and authorized PR submission and merge.
- Gate: gates-done/6.59-solar-flight/GATE.md. Branch: hdae/solar-flight.
- Final host suite: 63 passed, two manual probes ignored; strict Clippy passed.
- Real Sun/Moon sizes retained after numeric review. No new product changes.
- Next: push flight branch, create PR (none exists), verify and merge to main.
- No next implementation task selected. Earlier entries below are historical.
- Skill .agents/skills/hdae-development/SKILL.md; reload after context shift.

## Visibility-triggered tangent handoff
- Active gate 6.59, branch hdae/solar-flight. Owner approved waiting for the next
  body to enter view and an eight-second look-ahead for awkward moon geometry.
- Shared camera handoff and accelerating outbound segment implemented; existing
  tangent geometry and arrival braking retained.
- Host suite: 63 passed, two ignored; strict all-target Clippy passes.
- Reviewed 30 fps native previews: visible-tangent-sun-mercury.mp4 (tour 42–84)
  and visible-tangent-saturn-moon.mp4 (1222–1248), in
  .cache/outpost-rpm/solar-flight-review/. Next: owner visual review.
- Source commits 627f0b5 and a901fb8.
- VM not redeployed; no push or gate closure.
- Skill .agents/skills/hdae-development/SKILL.md; reload after context shift.

## Corrected solar tour running for review
- Active gate: gates-todo/6.59-solar-flight/GATE.md; branch hdae/solar-flight.
- Signed code: b30c23a (steady revolutions/departures), 9994fd6 (projection fix).
- RPM 9994fd6e6f70 installed and verified in QEMU; authenticated desktop and
  isolated renderer running. Journal confirms orbit-garden started at
  2026-12-24 15:12:00 UTC. Evidence: .cache/outpost-rpm/projection-tour-launch.log.
- Host: 58 tests pass, two ignored. Rocky: 197 pass, four ignored; strict Clippy
  passes on both. Pixel regression reproduces old Sun expansion and passes fixed.
- Quiet Rocky warm timings: medians 6.8–12.1ms, p95 7.1–16.7ms across eight
  1280x800 samples; not a sustained whole-desktop FPS guarantee.
- Corrected preview: .cache/outpost-rpm/solar-flight-review/
  sun-departure-projection-fixed.mp4. Dense review covers the five-second defect.
- Next: owner reviews the corrected full tour. No push or gate closure.
- Skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.


## Full-tour run in progress
Owner authorized fresh VM launch and full simulation. Moon next stop is Mars;
straight common-tangent regression passed again. RPM build and full native
render are running; automatic guest login/start and video encoding are queued.
See the final section of gate 6.59 for commands, logs and pending verification.
Do not claim the screensaver is running until solar-tour-launch.log confirms it.


## Shared tangent course update
- Active gate: gates-todo/6.59-solar-flight/GATE.md; branch hdae/solar-flight.
- Latest owner direction: choose arrival/departure tangent sides together to
  favor the lit face, allowing longer viewing arcs, with straight transfers.
- Implemented coupled route selection and exact common-tangent connections.
  Host release suite: 55 passed, two ignored; strict Clippy passes. Native
  approach frames and actual-route diagram inspected. Current longer viewing slots make a provisional 36:30 loop.
- Next: owner review of selected-tangents-earth-moon preview and timing. Rocky deployment remains pending; no push.
- Skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.

## Continuous solar flight
- PR #23 merge verified at 5dce788. Dedicated branch: hdae/solar-flight.
- Active gate: gates-todo/6.59-solar-flight/GATE.md. Approved scope is continuous
  Sun skim, daylight planet encounters, moving moon flybys and smooth rolls.
- Implemented continuous dated flight, moving moon passes and smooth attitude.
  Rocky: 186 tests passed and strict Clippy passed. Host: 47 passed, one ignored.
  Native sampled frame medians: 5.9-18.0 ms at 1280x800.
- Deployment incomplete: SSH closed during RPM compilation before installation;
  port 2222 now refuses connections and the review QEMU process is absent.
  Cause is unknown; no compiler error was reported. Asked owner whether the VM
  was intentionally closed or a fresh review VM should be launched.
- Owner found a reversing Sun departure in the clip. Fixed dated skim alignment
  toward Mercury; new departure regression, 48 host tests and strict Clippy pass.
  Corrected preview: .cache/outpost-rpm/solar-flight-review/sun-departure-corrected.mp4.
- Owner requested clearing the foreground before warp. Added moving sublight
  clearance arcs, preserving the 20-second Sun transfer; 49 host tests pass.
  Latest preview: .cache/outpost-rpm/solar-flight-review/clear-before-warp.mp4.
- Owner requested a closer Sun skim showing curvature only. Changed solar
  framing to 1.08 radii with a horizon-facing view; host regressions pass.
  Latest preview: .cache/outpost-rpm/solar-flight-review/closer-solar-horizon.mp4.
- Solar skim now looks along its orbital tangent with solar radial up.
  Added actual-route export and top-view diagram with local insets.
  50 host tests and strict Clippy pass; native horizon frame inspected.
- Owner requested tangent arrivals. Added distant tangent alignment and bounded
  interpolation to remove last-minute hooks; 52 host tests and Clippy pass.
  Latest clip: .cache/outpost-rpm/solar-flight-review/tangent-moon-arrival.mp4.
- Owner rejected the Moon arrival motion. Replaced staged braking and varying
  orbit speed with a continuous tangent slowdown and steady lit-side arc. Camera
  tracks the resolved subject instead of lagging then correcting. New framing
  and speed regressions pass; host suite 54 passed, two ignored; Clippy passes.
- Inspected new native 30fps Earth/Moon and Sun/Mercury clips. Latest preview:
  .cache/outpost-rpm/solar-flight-review/planned-earth-moon.mp4. The late cruise
  correction is removed; speed and camera framing checks cover the approach.
- Next: owner visual review of the new course. VM restart question, Rocky rerun
  and native deployment remain pending.
  No push authorized. Evidence and clip: .cache/outpost-rpm/solar-flight-review/.
- Skill: .agents/skills/hdae-development/SKILL.md; reload after context shifts.


## RPM PR submitted
- Owner authorized submitting `build/rpms`; PR #23 targets `main`:
  https://github.com/gmkurtzer/outpost/pull/23
- RPM staging, snapshot, scriptlet/dependency and QEMU harness checks passed again
  before submission. Prior real Rocky build/install evidence remains below.
- Gate 6.58 remains open pending owner review/merge. No merge performed.
- Solar flight-path redesign is deferred until the owner merges this PR.
  No flight-path changes were made.


## Screensaver preview click dismissal
- Owner requested click-to-exit preview instead of pointer movement.
- Preview consumes a complete click; motion, wheel and keyboard input leave it
  visible. The launch click release cannot close it; exit click cannot click through.
- Focused preview regression and normal screensaver wake/lock tests pass in Rocky;
  formatting/diff checks pass. No changes to normal idle screensaver behavior.
- Source change only; existing running VM has not been restarted or redeployed.
  Included by the next RPM/VM build. Bounded maintenance; no new gate or push.


## Clean RPM installation target
- Owner requested `make qemu-rpm-test`, always rebuilding then installing into clean OS.
- Builder uses disposable development VM; install uses a separate raw cloud-image
  overlay, with only repository configuration and QEMU drivers before DNF install.
- Shared installer retains package identity/ownership/scriptlet checks. GUI stays
  open for review; headless override authenticates, verifies and shuts down.
- Contract checks and real headless clean-install run pass from `42ed314e9b81`.
  Used port 2224 to preserve an existing VM. Built both RPMs, installed in raw
  Rocky, verified package integrity, rebooted to OLM and authenticated successfully.
- Evidence: `.cache/outpost-rpm/qemu-clean-test.log`; next: owner review.
- Active gate 6.58; skill `.agents/skills/hdae-development/SKILL.md`, reload after shifts.
- No push, PR or gate closure authorized.

## Working-tree RPM test inputs
- Fixed owner-reported `qemu-test` refusal with uncommitted edits.
- Test/redeploy snapshots working-tree contents through a temporary index and
  uses a content-qualified RPM release; release RPM targets remain commit-only.
- Snapshot regression tests, package checks and harness checks pass. Existing
  RPM installation/startup path is unchanged. Next: owner retries `make qemu-test`.
- Active gate/skill remain 6.58 and `.agents/skills/hdae-development/SKILL.md`.
- No push or gate closure.

## Package-owned Outpost login selection
- Owner approved enabling OLM/disabling GDM in RPM scriptlets and runtime dependency audit.
- Active gate remains `6.58-rpm-builds` on `build/rpms`; previous scope is extended.
- Selection applies at graphical boot; running sessions are not stopped by installation.
- Passed: deterministic scriptlet checks and fresh GDM-to-Outpost installation,
  reinstall, reboot, automatic greeter and authenticated desktop startup from
  `aabbf348a750`. Log: `.cache/outpost-rpm/qemu-scriptlets-test.log`.
- Final `make qemu-rpm` passed from `86df321cc877`; updated source and binary
  RPMs are in the root, ignored. Previous test artifacts removed. Next: owner review.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.
- No push, PR or gate closure authorized.

## RPM-installed QEMU tests
- Owner requested RPM installation for VM tests on `build/rpms`.
- Active gate: `hdae/gates-todo/6.58-rpm-builds/GATE.md`.
- Review, verification and redeploy now install exact-commit RPMs through DNF;
  shared native build supplies missing artifacts. No direct product-file copying.
- Contract checks and fresh `make qemu-rpm-verify` passed from `bd27fca302a8`:
  DNF installation, RPM ownership/integrity, greeter, authenticated desktop and
  clean shutdown. Evidence: `.cache/outpost-rpm/qemu-install-test.log`.
- Full historical performance/security matrix not rerun. Next: owner review.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.
- No push, publication or gate closure authorized.

## RPM build targets
- Owner approved one complete RPM on `build/rpms`, based on merged PR #22.
- Active gate: `hdae/gates-todo/6.58-rpm-builds/GATE.md`.
- Build both artifact types natively and through QEMU; root outputs and build
  trees ignored. Real QEMU build (including native `make rpm`) passed from
  `3bde7fbb4ed5` with Rocky Rust/Cargo 1.97.1; both RPMs are in the root.
- Source/payload/architecture/helper-mode checks, staging and harness tests pass.
- Next: owner review. Active skill `.agents/skills/hdae-development/SKILL.md`;
  reload it and gate evidence after context shifts.
- No push, publication, installation or gate closure authorized.

## Solar viewing polish for PR #22
- Owner authorized shadow antialiasing, same-direction departure turns and
  daylight preference, followed by push to the open PR.
- Follow-up: `hdae/gates-todo/6.575-solar-view-polish/GATE.md`.
- Verified: 215 Rocky tests, 76 host renderer tests, strict Clippy and release.
- Deployed and running binary verified; PR #22 update authorized.
- Follow-up remains open for visual review; accepted 6.57 record unchanged.

## Gate 6.57 accepted; PR submission authorized
- Owner accepted the retained-VM screensaver result and requested the PR.
- Gate record moved to `hdae/gates-done/6.57-secure-playful-screensavers/GATE.md`.
- Final evidence: 212 Rocky tests, strict Clippy/release, source and deployed
  executable identity, native path/framing checks and owner visual acceptance.
- Submitted PR #22: https://github.com/gmkurtzer/outpost/pull/22
- Branch `hdae/6.57-secure-screensavers` targets `main`; no merge or GitHub closure.
- Earlier checkpoints below are historical and superseded by this acceptance.

## Single Earth circle and fixed shared oval
- Owner rejected the extra Earth sweep and deformed shared orbit. Earth now
  makes exactly one revolution, without adding the context sweep. Shared motion
  uses fixed axes and constant elevation; remove angle-dependent radial fitting.
  Retain angular-midpoint camera aim and both full discs throughout the path.
- Remove Target Altitude and its unused helpers; bottom-right HUD is speed only.
- Verify ellipse equation/coplanarity/tangent continuity, exact Earth winding,
  full-path visibility across dates/aspects, route regressions and native frames.
  Deploy retained VM for owner review; gate remains open, no push or closure.

- Rocky: 212 tests passed, three manual probes excluded. Strict Clippy and
  release build passed; host/guest source hashes match. Test-only navigation
  helpers are excluded from production after removing the altitude display.
- Deployed to the retained VM and restarted OLM. Release, installed and live
  executable SHA-256 match
  `d7573d18f81ecd2c8a6d492df8e46d104ac582a593f069d77052d1d127b96f3d`.
  Evidence: guest `/tmp/oval-tests.log`, `/tmp/oval-clippy.log`,
  `/tmp/oval-build.log`; native frames `/private/tmp/outpost-cinematic/284.0.png`,
  `312.0.png`, `342.0.png`. Gate remains open for owner motion review.
  Next action: owner verifies the single Earth circle and fixed shared oval.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after context
  shifts. No push, merge or closure.


## Closer shared Earth–Moon ellipse
- Owner requests a closer ellipse while keeping both full bodies in view. Use
  the landscape horizontal field (1.08 radians versus 0.76) and reduce the end
  offset from 40,000 to 20,000 km. Retain elevation, smooth pullback and angular
  midpoint tracking. No changes to sizes, distances or other routes.
- Verify full-disc visibility through the entire path and bridges across three
  dates and 4:3/16:10/16:9 outputs, closer endpoint/broadside bounds, regression
  and native frames; deploy for owner review. Gate stays open, no push/closure.


- Verified full-path visibility (including both bridges) across three dates and
  4:3, 16:10 and 16:9 framing. End passes are roughly 23–31k km above the nearby
  surface in the tested dates; broadside camera radius stays below 95% of the
  Earth–Moon separation. Native frames at 284/312/342s inspected.
- Rocky: 212 tests passed, three manual probes excluded; strict Clippy passed.
  Next: install the completed release and verify running binary; owner review
  remains required. Active skill .agents/skills/hdae-development/SKILL.md; reload
  after context shifts. No push or closure.

- Release deployed and OLM restarted successfully. Release, installed and running
  binary SHA-256 match `bc7d612e50a9d6f378ff7a7acf2989834beeabf6436f4d42541207da007738f8`.
  Next action: owner visual review of the tighter shared pass.

## Native planet detail and silhouette antialiasing
- Owner approved display-resolution body rendering and edge antialiasing. Remove
  close-layer 960/640 limits; increase projected-disc limit from 448 to 2048
  (enough for normal 4K framing). Keep texture mip filtering and process isolation.
- Use 4x4 silhouette coverage sampling, preserve opaque sharp interiors and
  photographic maps. Validate coverage/area, native Earth frames, CPU cost,
  full regression and isolated real renderer before retained-VM deployment.
- Gate remains open for owner visual acceptance; no push or closure.

- Completed: native-size close layers and projected discs up to 2048 pixels;
  4x4 silhouette sampling for both projection paths. Full photographic assets
  and mip filtering retained, with no blur over body interiors or starfield.
- Host: 70 regression tests plus two new coverage/area tests passed. Native
  Earth/Sun/Jupiter/Saturn frames inspected; sampled host frames 10–20ms.
  Rocky: 211 tests passed, strict Clippy and release passed. All six production
  worker scenes passed under the existing 2 GiB bound; warm Earth frame 17.37ms
  at 1280x800 (single sample, not a sustained frame-rate guarantee).
- Deployed to retained VM and restarted OLM. Release/installed/running SHA-256:
  `75f8974a1f54527918add0ec6c74641b50a229d1189f0076f607b32b358ef86c`.
  Evidence: `/private/tmp/outpost-cinematic/180.0.png`, guest
  `/tmp/quality-tests.log`, `/tmp/quality-worker.log`. Gate remains open for
  owner motion/quality review. No push or closure. Next: owner visual check.



## Renderer isolation verified and deployed
- Removed ISS, Hubble, Discovery and Voyager from Solar Journey runtime data,
  routes, labels and mesh loading. Natural moons remain. Commit `e492dfa` also
  corrects Earth mip selection to the actual render resolution and adds limb
  filtering; original photographic textures remain. Host 70 tests passed (one
  manual probe excluded); native Earth frames at 200.0/200.1/200.2s inspected.
  Final flicker acceptance still requires owner motion review.
- One unprivileged renderer child serves full-screen and settings tiles. Requests
  and opaque frames are bounded; shared memory cannot shrink/grow; compositor
  input/lock/device descriptors do not cross exec. Memory is capped at 2 GiB.
  Initial loads have 20s per scene; subsequent frames have 2s. Failures retain
  an opaque frame/cover and stop retries until the view/session is reset.
- Rocky full compositor suite: 209 passed, two manual probes excluded before
  the added production integration probe. Final worker suite: seven passed,
  including all six real scenes, native child crash/abort, error, malformed reply,
  timeout, sealed memory and cached-frame retention. Solar cold load 2.60s,
  next sampled 1280x800 frame 9.18ms; this is not a sustained FPS guarantee.
  Strict Clippy, release build, formatting, diff and architecture 6/6 passed.
- Installed release and live compositor SHA-256 match:
  `4f11bc6f6629c5a49e2f986b6db9bb23cddc182bd76fc707b42172654234662b`.
  Live compositor PID 232943 survived child SIGABRT and a SIGSTOP hang. The
  latter was killed after its deadline; wake input opened the locked-session
  password form, and normal authentication restored the same desktop process.
  Original Never lock-delay preference restored after the immediate-lock test.
  Evidence: `/private/tmp/outpost-isolation-recovered.png`,
  `/private/tmp/outpost-isolation-locked.png`, guest `/tmp/isolation-worker-tests.log`.
- Available journal did not establish the original ISS crash cause. These tests
  establish renderer-failure containment, not immunity to kernel/driver failures
  or arbitrary compositor defects. Ordinary applications already run separately.
- Gate 6.57 remains open for owner review. No push, merge or closure. Active
  skill `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.
  Next action: owner verifies spacecraft removal, Earth motion and preview/wake.

## Peripheral stellar motion deployed
- Added restrained outward-moving star points only at screen edges. Motion
  scales with actual superluminal travel speed and is capped; integrated phase
  avoids acceleration jumps. Points fade at entry/exit with no trails or lines.
  The center stays clear and foreground bodies occlude the cue normally.
- Rocky: 208 tests passed, two manual probes excluded; strict Clippy and release
  passed. Host regression/pixel-motion checks, native frames, formatting and diff
  checks passed. This remains a cinematic motion cue, not physical FTL optics.
- Installed/restarted OLM 2026-12-23 18:51:05 UTC; active, clean greeter, PID
  231112. Release/installed/running SHA-256 matches:
  `1eac9ec22cb9235c64abcd6f97ba442657bb950252e98152cc874f96b40090c2`.
  Host/guest renderer SHA-256 matches:
  `057e52d037d511a225c439f894e2a82c3238dd4a447f90f047d57404500a5081`.
- Next: owner visual review of motion strength. Gate 6.57 stays open; no push,
  merge or closure. Active skill `.agents/skills/hdae-development/SKILL.md`;
  reload required after context shifts.

## Subtle peripheral stellar motion
- Owner requests small moving stars only at screen edges, faster with travel
  speed, without streaks or trails. Add a bounded 144-point cue in the existing
  solar sky path, behind opaque bodies, leaving the central 64% untouched.
- Integrate a capped speed-dependent phase to avoid jumps during acceleration;
  fade point births/exits. Preserve fixed background exposure and existing lensing.
- Verify edge bounds, velocity scaling, stationary behavior and phase continuity;
  render motion samples, run regressions, deploy retained VM for visual review.

## Arrival-only companion labels deployed
- Planet names remain visible in transit. Moon and planet-associated spacecraft
  labels activate only after arrival in their parent system, remain eligible on
  local hops, and hide on inter-system departure. Navigation targets no longer
  prematurely enable companion labels. Camera and geometry unchanged.
- Host 73 tests passed; optimized Rocky 206 tests passed, two manual probes
  excluded. Strict Clippy, release, formatting and diff checks passed. Native
  Earth-approach image confirms the companion-label cluster is absent.
- Installed/restarted OLM 2026-12-23 18:44:58 UTC; active, clean greeter; PID
  230284. Release/installed/running SHA-256:
  `ff648182c448af7d9206ad679d461fb86a09e3f65ed08af9328b3300d9152aa1`.
  Host/guest renderer SHA-256:
  `7427e1226a47529984154533ecb3fddb1ccbe734fb4f9c40e12ba065994eebd7`.
- Next: owner visual review. Gate 6.57 stays open; no VM reboot, push or closure.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Companion labels wait for arrival
- Owner reports ISS/Hubble/Moon labels overlapping Earth during approach.
  Planet names remain visible, but their companions must wait until arrival.
- Separate label-system eligibility from the early navigation destination:
  enable moons/satellites only in the arrived system, retain them on local hops,
  and hide them when departing for another system. Camera and mesh paths unchanged.
- Add arrival/departure regression coverage, run compositor checks and deploy
  retained Rocky VM. Gate remains open for owner review.

## Brief visible spacecraft flybys deployed
- ISS, Hubble, Discovery One and Voyager retain real 3D meshes and labels in
  four-second moving passes, at about 12% screen height, without a stationary
  viewing hold. Earth-centered spacecraft departures avoid clipping Earth.
- Host: 72 tests and six architecture checks passed. Rocky: 205 tests passed,
  two manual probes excluded; strict Clippy and release build passed. Formatting
  and diff checks passed. Native frames for all four encounters inspected.
- Installed and restarted OLM at 2026-12-23 18:23:26 UTC. Active, clean greeter;
  compositor PID 201984. Release/installed/running SHA-256 all match:
  `5bdc9cc668449c2fdb3a1e4bae449336bb4fc271714acee5c2c4c07f3103df00`.
  Host/guest renderer SHA-256 matches:
  `6ba831e71a6670c0fea36eb49c716a899896c7898546339acb035adaf2be77ad`.
- Includes prior verified Earth projection continuity, Sun/parent endpoint
  framing and elevated shared Earth/Moon ellipse. No VM reboot or remote push.
- Next: owner visual review of the passes; Gate 6.57 remains open. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload required after shifts.

## Spacecraft flybys verified on host
- All four encounters now make four-second lateral passes at approximately
  12% screen height, retaining real mesh geometry and labels. The pass uses
  0.2-second velocity ramps with no stationary viewing interval or orbit.
- Clearance around Earth uses Earth-centered arcs for spacecraft departures;
  the first craft-centered attempt cut inside the clearance boundary and was
  rejected by regression tests. Stable unit look directions avoid cancellation
  at Voyager's astronomical coordinates. Parent-framing checks remain mandatory
  for moons; spacecraft instead have visible-mesh and moving-pass checks.
- Host: 72 tests passed, one manual timing probe excluded; six architecture
  checks passed. Native ISS/Hubble/Discovery/Voyager frames inspected; actual
  mesh silhouettes and labels visible. Host frame samples 7.2–13.2 ms, not a
  Rocky frame-rate guarantee. Earth projection continuity, dated route clearance,
  shared Earth/Moon full framing and Sun/parent endpoint checks pass.
- Tour is 20m14s; ordinary planetary/moon intervals preserved. Planned signed
  commit: brief visible spacecraft flybys with route tests and deployment proof.
- Rocky tests/Clippy/release running; do not claim deployed yet. Gate stays open.

## Visible spacecraft flybys approved
- Owner clarifies that ISS, Hubble, Discovery and Voyager must be visibly rendered
  as their real 3D meshes, not merely distant presence markers. Include brief
  moving passes without hovering, tightly framing or orbiting the spacecraft.
- Supersedes removal of spacecraft from the route. Use four-second lateral
  passes at about 12% screen height, with short velocity ramps; preserve planetary
  and moon viewing intervals and previously approved shared Earth/Moon framing.
- Verify all four meshes are resolved and unobscured during their actual routes,
  camera continuity/clearance and bounded pass time; inspect native frames, run
  host/Rocky regressions, deploy retained VM and stop for visual review.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Spacecraft presence only, including Voyager
- Owner extends the no-close-stop direction to Voyager. Remove all four
  spacecraft visits while retaining their geometry and unobscured labels.
  ISS/Hubble/Discovery are marked during their parent-system passes even when
  unresolved; Voyager is marked when in view. No tight zoom or dedicated dwell.
- Preserve each retained body's viewing interval, 20s planet/6s moon transfer
  timing and shared Earth/Moon framing. End at Triton before the existing
  overhead finale; remove its obsolete Voyager turn/flight allocation. Tour
  becomes 18m56s. Revalidate final schedule, framing, labels and render path
  before installing. Earlier 203-test evidence predates this final route edit.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.


## Continuous spacecraft approaches and shared-body framing
- Owner requests perfectly smooth ISS/Hubble approaches (remove those close
  visits if smoothness cannot be achieved), no isolated dark-side viewing
  pauses, and both Earth/Moon bodies continuously visible on the shared ellipse.
- Owner explicitly approves tilting/elevating that ellipse; this supersedes
  the prior level path and permitted overlap. Preserve actual sizes/distances,
  shared background and projection, 20s planetary/6s moon transfers.
- Diagnose Earth sprite/viewport projection handoff, keep one existing
  perspective shader through spacecraft approaches; revise lunar parent offset
  and bridges, and frame the full elevated pair through its ellipse. Planet
  viewing endpoints must retain Sun context; moon endpoints retain parents.
- Verify camera joins/clearance, parent endpoint visibility, full paired-body
  visibility across frames/aspects/epochs, native spacecraft approach images and
  bounded render cost. Run host/Rocky regressions, Clippy and release, deploy
  retained VM, then stop for owner visual review. No push or gate closure.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.


## Uniform transfer timing deployed
- All planetary transfers use 20s, including Sun/Mercury. Moon and nearby
  spacecraft hops retain 6s. Shifted later visit/finale times by 20s while
  preserving viewing passes, turns, rapid acceleration and edge lensing.
  Full tour is now 21m54s. Added contiguous-schedule and duration assertions.
- Host camera/renderer checks passed after replacing stale absolute test times
  with visit-relative samples. Native 1280x800 Mercury approach inspected.
  Rocky exposed a wall-clock-dependent pixel comparison across tour resets;
  tests now inject a fixed epoch, while production still refreshes real UTC
  once per loop. Final Rocky: 201 tests passed, two manual probes excluded;
  strict Clippy, release build, formatting and diff checks passed.
- Installed in retained Rocky and restarted OLM active at 2026-12-23 17:45:26 UTC.
  Clean greeter, compositor PID 182417. Release/installed/running SHA-256 match:
  `6f071cbe3771aea7baab1282afd10b12a83d6b4b91c854bb60e0689e551236bf`.
  Host/guest renderer hashes match. No VM reboot, push, merge or closure.
- Next: owner visual review; Gate 6.57 remains open. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.


## Uniform planetary transfer timing approved
- Owner selects 20-second travel for all planets and faster moon transfers.
  Remove the special 40-second Sun/Mercury allocation; retain six-second moon
  and nearby craft transfers. Shift subsequent visits/finale earlier by 20s,
  preserving viewing passes, clearance turns, acceleration curve and sky lensing.
- Add timing/contiguous-schedule regression, rerun camera continuity, clearance,
  braking and rendering tests, then Rocky Clippy/release and retained-VM deploy.
  Gate 6.57 stays open for visual review; no push or closure. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.


## Rapid cruise and edge lensing deployed
- Interplanetary flights now front-load acceleration, retaining nonzero launch
  velocity and smooth braking/arrival joins. Three fixed epochs peak in 1.4s
  for ordinary 20s flights and 2.7–2.8s for the 40s Sun/Mercury flight. Targets
  reach 6px diameter by 39–55% of flight time at 1280x800. Short six-second
  moon/craft hops retain their prior pacing. Viewing durations are unchanged.
- One invertible radial mapping bends both stars and Milky Way increasingly
  toward the edges with actual camera speed, bounded and smooth at light speed.
  Center, planetary geometry, labels and exposure remain stable. This is an
  owner-approved artistic tunnel effect, not physical FTL ray tracing.
- Initial aggressive curves regressed short-hop handoffs and Mercury's final
  no-pause check; adjusted long-flight clock and preserved short-hop pacing.
  Existing regression thresholds retained. Host: 67 passed/one manual probe
  excluded; architecture 6/6; native 1280x800 flight frames inspected, 6.6–9.8ms
  host render samples (not a VM frame-rate guarantee). Final Rocky: 200 passed,
  two manual probes excluded; strict Clippy and release passed. Formatting and
  diff checks passed. Added early-peak/visible-approach and sky registration tests.
- Installed and restarted OLM at 2026-12-23 17:38:50 UTC; active, clean greeter,
  running compositor PID 181077. Release/installed/running SHA-256 all match:
  `3cb7c62d4e6cf6cb17ce21deaa1c906d668c998c720668bbaa3ab2b3b1de8def`.
  Host/guest renderer hash matches. No VM reboot, push, merge or gate closure.
- Owner asks why Sun/Mercury is longer than farther legs. Explained that its
  fixed 40s allocation remains versus ordinary 20s, not distance-based timing;
  only the acceleration profile changed. Duration correction remains pending
  direction. Gate 6.57 stays open for visual review. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.


## Rapid cruise and visible approach revision
- Owner requests faster acceleration to high warp during visually empty travel,
  followed by a longer visible, progressive slowdown. Keep physical positions,
  actual-motion speed readout, smooth joins and existing viewing passes.
- Owner approves subtle speed-dependent tunnel-like bending near the sky edges.
  Apply one invertible distortion to Milky Way and stars; preserve the center,
  planetary geometry, labels, steady brightness and foreground occlusion. This
  is an artistic warp-inspired effect, not a verified prediction of FTL optics.
- Verify early peak speed, resolved-disc approach time, no Mercury pause,
  short-hop handoffs, route continuity/clearance, invertible sky registration,
  bounded edge displacement and native frames. Run Rocky tests/Clippy/release,
  install in the retained VM and stop for visual review. No push or closure.
- Planned commit: pacing and edge lensing with tests and deployment evidence.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.


## Earth detail verified and deployed
- Revisions `05187b7` and `2e4ab7e`: NASA January Blue Marble terrain at
  16384x8192; original cloud/night layers at 8192x4096; exact Earth projection;
  near-Earth raster width 960 instead of 640. Four bounded shared-data CPU
  stripes handle close shading and one-time cloud preparation. Native ISS,
  Hubble and whole-Earth frames inspected: finer coastlines/terrain, unchanged
  paths and physical geometry. Cloud source detail remains finite at low orbit.
- Host: 64 module tests plus the new close-Earth deterministic/motion test
  passed, architecture 6/6, formatting and diff checks passed. Rocky: all 198
  tests passed (two manual probes excluded), strict Clippy and release passed.
  Tests ran with one test thread to bound simultaneous high-resolution fixtures.
- Explicit 1280x800 route timing passed. ISS Earth frame mean 33.2 ms/p95 35.6;
  Hubble mean 37.5 ms/p95 39.7. An earlier 1280-wide near-body raster cost
  40.4/44.0 ms mean, so 960 retains 2.25x the old pixels while limiting cost.
  Benchmark peak RSS 1,599,292 KiB. Jupiter/Discovery samples had transient
  85–100 ms means during this run, unlike prior unchanged-scene samples;
  no end-to-end frame-rate guarantee is claimed. Added textures increase memory.
- Installed in retained Rocky; OLM restarted active at 2026-12-23 17:17:28 UTC.
  Clean greeter startup; runtime PID 162231. Release/installed/running SHA-256:
  `008321c57b92d22b52aa52a6222081ea58cba00642727fcc2a1a214954517297`.
  Host/guest renderer and all three Earth asset hashes match. Credits installed.
- Next: owner visual review. Gate 6.57 remains open; no push, merge or closure.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Earth close-pass detail revision
- Owner requests finer photographic Earth surface detail. Replace reduced 4K
  terrain with higher-resolution NASA Blue Marble imagery, retain finer clouds,
  and increase close-view sampling in the same CPU surface shader. Preserve
  camera paths, real scale, dated orientation, night lighting and quiet atmosphere.
- Verify texture detail, seam/filter behavior, native Earth/ISS/Hubble frames,
  bounded memory and CPU timing; run compositor tests, Clippy and release before
  installing in retained Rocky. Human visual review remains pending.
- Next: prepare credited imagery and measure native close-pass quality/cost.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Spacecraft and continuous-approach deployment
- Renderer revision `3fef839`, credits `3d5258a`, and asset preparation `8bc0c29`
  installed in retained Rocky. OLM restarted active at 2026-12-23 17:05:14 UTC;
  clean greeter startup, running compositor PID 159452. Release, installed and
  running executable SHA-256 all match:
  `783b6922c797d7baee704259ba0f8b149227696d87f1b5262fea1edfd4590f9d`.
- Host/guest renderer, mesh module and every spacecraft asset hash match.
  Final Rocky suite: 196 passed, two manual probes excluded; strict Clippy and
  release passed. Explicit full-route CPU probe passed at 1280x800: ISS mean
  26.9 ms/p95 27.2 ms; Hubble mean 32.0 ms/p95 32.2 ms; Discovery mean 18.3 ms;
  Voyager mean 8.5 ms. Close Earth rendering is the main added cost. These are
  render costs, not a 60fps or end-to-end smoothness guarantee.
- Mercury keeps its original viewing duration; the over-eased approach stall
  is fixed. Four spacecraft visits, short parent-framing moon passes and the
  tighter Earth/Moon ellipse are available for owner review. Native frames
  inspected. No Cassini spacecraft, live spacecraft ephemerides or film assets.
- Next: owner visual review in the retained VM. Gate 6.57 remains open; no push,
  merge, closure or VM reboot. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.

## Spacecraft integration verification
- Detailed spacecraft, short parent-framing moon passes and tighter shared
  Earth/Moon ellipse are implemented. Mercury retains its original duration;
  the over-eased approach pause is corrected with a three-date regression.
- Host: 63 tests, architecture 6/6, formatting and diff checks passed. Native
  frames inspected. Final Rocky tests/Clippy/release/timing and installation
  remain next; prior deployed runtime is still `c731d8f`.
- See the active Gate 6.57 integration checkpoint for asset provenance,
  illustrative spacecraft placement and visual limitations. No open decision.
  Gate remains open for owner review, no push or closure. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.

## Spacecraft geometry and tighter visits approved
- Owner explicitly approves detailed ISS, Discovery One, Hubble and Voyager
  geometry in the existing CPU renderer. Cassini is excluded. Reuse camera,
  lighting, depth/occlusion, labels, asset loading and preview/output entrypoint.
- Remove Mercury's apparent stationary pause, retaining its viewing duration;
  replace complete moon circles with a brief parent-framing
  pass. Tighten the shared in-plane Earth/Moon ellipse for closer passes of both;
  brief overlap is allowed and the existing sky remains unchanged.
- Implement bounded bundled meshes/textures and deterministic camera/render
  tests. Inspect native close-up frames, profile CPU cost, run Rocky regression
  tests/Clippy/release, deploy and verify the running binary. Human visual review
  remains required. No push, merge or closure authorized.
- Planned commits: spacecraft asset preparation; geometry and route integration;
  verified deployment. Active skill `.agents/skills/hdae-development/SKILL.md`;
  reload after context shifts.

## Mimas and Earth rim deployed; spacecraft decision pending
- Installed revision `c731d8f` in retained Rocky and restarted OLM successfully.
  Release, installed and running compositor SHA-256:
  `79ead8bffe8a508e4424528e583f578c615f014dbff96ee35393f45dd7076f1a`.
  Host and guest renderer hashes match. Startup journal shows a clean greeter.
- Rocky: 192 tests, strict Clippy and release build passed. Host: 59 renderer
  tests and six architecture checks passed; native Earth/Mimas images inspected.
- Next: owner direction on detailed spacecraft geometry in the existing CPU
  renderer, then ISS and Discovery One asset/rendering/route work. These craft
  are not implemented or deployed. Hubble/Voyager/Cassini are suggestions only.
- Gate 6.57 remains open; no push, merge, closure or VM reboot. Active skill
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.

## Mimas and night-side atmosphere verification
- Mimas close visit added after Saturn using its existing photographic mosaic;
  native frame inspection shows Herschel crater. Tour is now 1384 seconds.
- Earth outer atmosphere follows projected sunlight: night-side strength is 5%
  of the prior uniform rim. City lights and the galactic sky are unchanged.
- Host production-module tests: 59 passed, one manual probe ignored. Architecture
  6/6; formatting/diff checks pass. Native Earth and Mimas frames inspected.
- Rocky compositor suite: 192 passed, two manual probes ignored. Strict Clippy
  and release build passed; deployment is next.
- Spacecraft remain pending owner confirmation of detailed geometry support in
  the same CPU renderer. No substitute or unapproved additional craft added.

## Spacecraft, Mimas and Earth rim follow-up
- Owner requests photorealistic ISS and Discovery One visits, a Mimas close
  visit, and a quieter Earth night-side blue rim. No other spacecraft added.
- Mimas uses the existing credited spacecraft mosaic. Night-side atmosphere
  follows sunlight without altering city lights or sky exposure. Verify route
  clearance/continuity, lit terrain, rendering and regression tests.
- Spacecraft geometry in the shared CPU renderer is awaiting owner direction;
  do not introduce an independent preview or runtime render path.
- Planned commits: Mimas/rim correction; spacecraft assets/rendering/route once
  aligned; retained Rocky verification and deployment. Gate stays open.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Major-moon route deployed
- Revision `20bfa6a` installed in retained Rocky; OLM restarted and remains active.
  Release, installed and running compositor hashes all match:
  `7a2f25abee15a37ea047b2a720175d495082b4a4e3758b9ebdc63b4b156175e1`.
  Host/guest cosmic.rs, main.rs and solar_ephemeris.rs hashes match. Updated
  credits installed. Startup journal shows the new greeter without errors.
- 191 automated tests, strict Clippy, release build, explicit render timing,
  host renderer tests and architecture checks passed. Next: owner visual review
  of full Earth/Moon circles, shared in-plane ellipse and ten moon close visits.
  Gate 6.57 remains open. No push, merge, closure, or VM reboot.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload skill and
  authoritative records after a context shift.

## Major-moon route verified
- Rocky: 191 automated compositor tests passed; two manual probes excluded from
  the normal run. Strict Clippy and release build passed. Explicit route timing
  probe passed at 1280x800: Sun mean 21.6 ms/p95 22.0 ms, other sampled means
  5.2–14.4 ms. These are render costs, not end-to-end frame-rate guarantees.
- Host production-module tests: 58 passed. Architecture: 6 passed. Formatting
  and diff checks pass. Native Earth/Moon, joint ellipse and new moon frames
  inspected. Three-date tests cover full circles, shared framing, real-distance
  catalog, parent visibility, lit terrain, clearance, continuity and speed.
- Fixed a short-hop departure regression exposed by the expanded catalog.
  No stationary viewing holds were added. Sun/sky/exposure remain unchanged.
- Next: install and verify retained Rocky binary/source hashes, then owner
  visual review. Gate stays open; no push, merge or closure.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Major-moon route verification in progress
- Earth obliquity regression confirms 23.43928 degrees with no doubled tilt.
  Earth and Moon each have a 90-second full circle, followed by an 80-second
  shared in-plane ellipse with smooth connecting paths and unchanged sky/FOV.
- Catalog contains 20 moons. Ten receive close visits: Moon, Io, Europa,
  Ganymede, Callisto, Enceladus, Rhea, Titan (explicit infrared view), Iapetus,
  and Triton. Uranus's five major moons retain visibility-based labels, but
  close visits are omitted by explicit owner decision due to poor imagery.
  Phobos/Deimos and smaller Saturn moons remain context objects.
- Route lasts 1338 seconds (22m18s). No stationary planet/moon viewing holds;
  short bounded ramps preserve smooth motion. Parent-first moon passes also
  include a lit hemisphere. The shared Earth/Moon ellipse allows real overlap.
- Asset commit `b551f5d`; all maps are bundled, credited spacecraft mosaics.
  Titan's map is real Cassini near-infrared, not a visible-light photograph.
  Other satellite phases remain illustrative; only Earth's Moon has the dated
  perturbation model. Coverage limitations remain documented in solar credits.
- Host production-module suite: 58 passed, 1 manual timing probe ignored.
  Architecture contract: 6 passed. Native frames inspected. Final Rocky suite,
  strict Clippy, release build and timing probe are next, then install/hash-check
  in the retained VM. Gate 6.57 stays open for owner visual review; no push.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload skill and
  authoritative HDAE files after context shifts.

## Earth–Moon circles and major moons (in progress)
- Owner approved full Earth and Moon viewing circles, followed by a shared
  elliptical orbit in the orbital plane with brief overlap allowed. Extend the
  tour as needed and minimize stationary pauses. Preserve the existing sky.
- Verify Earth obliquity, add photographic major moons and parent-focused moon
  viewing, and validate route clearance, continuous movement, framing and cost.
- Next: implement and test the expanded catalog and camera route, then deploy
  the retained Rocky VM for owner review. No push or gate closure.
- Active skill `.agents/skills/hdae-development/SKILL.md`; reload it and the
  authoritative HDAE records after context shifts.

## UTC Earth and target HUD deployment
- Revision `64dbf2b` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches
  `599d1d26be653e9422676eeef35534609f2eeae639547c3ed629dafe9b4d748b`;
  both renderer and ephemeris source hashes match host/guest. 188 tests,
  strict Clippy, release, architecture and formatting checks passed.
- Next: owner visual review of UTC Earth orientation, steady Target Altitude,
  two-decimal impulse and earlier orbit motion. Gate remains open; no push or
  closure. Reload active HDAE skill and records after context shifts.

## UTC Earth and target HUD verification
- Earth now uses UTC-based Greenwich mean sidereal rotation, advancing in real
  time from the loop epoch, and corrected ecliptic-to-equatorial obliquity.
  GMST substitutes UTC for UT1 and omits precession/nutation refinements; this
  remains a visual approximation, not a precision navigation model.
- Target Altitude is the planned viewing altitude and stays constant through
  approach and orbit. Impulse uses two decimals, <0.01 for tiny motion, Full stop
  only for effectively zero speed. Orbit acceleration/braking lasts one second
  instead of being stretched over the whole viewing period.
- Rocky: 188 tests, strict Clippy and release build passed. New checks cover
  J2000 sidereal reference, Greenwich noon/midnight, real-time spin rate, solstice
  illumination, constant target altitude and prompt smooth orbit speed. Existing
  three-date visibility, clearance and route continuity checks pass. Architecture
  6/6, formatting/diff and native frame inspection passed.
- Next: retained Rocky installation and hash comparison, then owner visual review.
  Gate 6.57 remains open; no push or closure. Reload active HDAE skill and records
  after context shifts.

## UTC Earth and steady target readout
- Owner requests Earth aligned to actual time of day, fixed arrival Target
  Altitude, two-decimal impulse, and a shorter arrival-to-orbit pause.
- Implement UTC sidereal orientation and correct ecliptic/equatorial Earth tilt;
  show planned surface altitude, use <0.01 for moving below rounding precision,
  and bound orbit acceleration/braking to one second. Validate dated orientation,
  seasonal lighting, constant target HUD, smooth immediate orbit and route joins.
  Then deploy retained Rocky for owner review. Gate remains open.

## Context orbit deployment
- Revision `9ae806c` installed in retained Rocky; OLM restarted active.
  Release and installed SHA-256 match:
  `72d097bf0e0d3ee9a74ff34fb7e04441285285485f0967492f51031b385f0626`.
  Host/guest renderer source hashes match. 186 tests, strict Clippy, release,
  bounded timing, architecture and formatting checks passed.
- Next: owner visual review of continuous Sun/moon context, no flare/cutaway,
  Target Altitude and precise impulse speeds. Gate 6.57 remains open.
  No push or closure. Reload active HDAE skill and records after context shifts.

## Context orbit verification
- Removed solar prominence drawing and the Earth–Moon zoom cutaway. Cached,
  dated orbit plans choose a continuous direction that reveals companions and
  finishes with the Sun in view. Full-disc framing and fixed field of view remain.
  Real parent eclipses retain occlusion and finish available context without
  a futile lap. HUD now says Target Altitude and resolves tiny impulse speeds.
- New viewing angles exposed two departure regressions; restored visible initial
  clearance and sufficient carried speed into short-hop cruise. Existing tests
  retain their speed, continuity and collision thresholds.
- Rocky: 186 tests passed (two manual probes ignored), strict Clippy and release
  build passed. Three-date tests cover available Sun/companion visibility,
  genuine eclipse exceptions, centered monotonic orbits, constant Earth FOV,
  clearance, heading and velocity joins. Native frames inspected: no flares,
  continuous Earth stars, Sun at the edge after context, precise low-speed HUD.
- Explicit 1280x800 route timing probe passed: sampled Sun mean 19.6 ms/p95
  19.8 ms; other sampled means 4.8–13.6 ms. Architecture 6/6, formatting and
  diff checks passed. Next: retained Rocky install and hash verification,
  then owner visual review. Gate 6.57 remains open, no push or closure.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

## Context orbit refinement
- Owner requests no flares, no Earth–Moon telephoto cutaway, and continuous
  subject-centered orbits until Sun and system companions have come into view.
  Preserve full-disc framing and starfield. Rename distance to Target Altitude;
  show small nonzero impulse speeds rather than rounding to Full stop.
- Implementing and validating three-date visibility, monotonic arcs, clear paths,
  joins, HUD precision and render cost; then redeploy retained Rocky for review.
  Gate 6.57 remains open, no push or closure.

## Full-disc framing deployment
- Revision `a8bba1b` installed in retained Rocky; OLM restarted and reports active.
  Release/installed SHA-256 matches:
  `ce7c82c01600bd8eda4881d2e28cfcfaa569dde960397b9387eb04860716038b`.
  Host/guest renderer and SDO asset hashes match. 187 tests, strict Clippy,
  release build, explicit timing probe and architecture 6/6 passed.
- Next: owner review of full-disc size progression, photographic Sun and single
  continuous viewing arcs. Gate 6.57 remains open. No push or closure.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload skill and
  authoritative checkpoint after context shifts.

## Full-disc framing verification
- 187 Rocky compositor tests passed (two manual probes ignored), strict Clippy
  and release build passed. New tests cover logarithmic framing including rings,
  centered monotonic viewing arcs, and live distance; existing three-date
  clearance and camera-continuity checks pass. Obsolete fixed-altitude/horizon
  assertions were replaced to match the owner's new direction.
- Native Sun, Mercury, Earth, Moon, Jupiter, Saturn and Enceladus frames inspected.
  Photographic SDO Sun replaces generated surface cells. Architecture 6/6,
  formatting and diff checks pass. Explicit 1280x800 route timing probe passed:
  sampled Sun approach mean 24.5 ms / p95 24.9 ms; other samples mean 5–13.5 ms.
  These are rendering costs, not end-to-end frame-rate guarantees.
- Next: install the release into retained Rocky and verify source/binary hashes;
  owner visual acceptance remains pending. No push or gate closure.

## Full-disc framing revision
- Owner supersedes fixed 20k/40k altitude and horizon flybys: fit every subject
  fully on screen, with logarithmic height from smallest visited moon 12% to
  Sun 90%. Saturn includes rings. Keep real radii/orbits and report actual
  surface distance. One restrained continuous viewing arc replaces separate
  look-away/look-back poses. Upgrade Sun to photographic SDO white-light detail.
- In progress: run framing, clearance and continuity tests, inspect native
  images, then deploy retained Rocky. Gate remains open for owner review.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after shifts.

- Revision `0b17395` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches
  `33400ec0e8484e5c11ac149b21c965b811703109975cc450cf9451d441d40e4f`;
  host/guest cosmic source hashes match. 189 tests, strict Clippy, release build,
  formatting/diff and native framing checks passed. Next: owner review of the
  Jupiter horizon, Saturn ring skim and illuminated views with brief Sun pans.
  Gate 6.57 remains open; no push or closure. Reload active HDAE skill and records
  after context shifts.

- Giant-planet/daylight revision verified: 189 Rocky tests passed (2 manual
  timing probes ignored), strict Clippy passed. New regressions require Jupiter's
  horizon below the gaze, Saturn's 4,000 km ring-plane skim at 40,000 km surface
  altitude, and illuminated solar-context positions. Existing three-date tests
  retain clear paths, Sun/moon visibility and smooth velocity/orientation joins.
  Native Jupiter/Saturn frames inspected. Next: finish release build, install
  retained Rocky and verify hashes; owner visual acceptance remains pending.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after context
  shifts. Gate 6.57 remains open; no push or closure.

- Revision `71859ac` installed in retained Rocky; Outpost Login Manager restarted
  and reports active. Release/installed SHA-256 matches
  `bf95bd0915e7c9bd1a5b40d57e600be0f129d775078ac074ce87a251ec231429`.
  Both cosmic and lunar ephemeris source hashes match host/guest. Verification:
  187 tests, strict Clippy/release build, architecture 6/6, formatting/diff and
  explicit route timing probe passed. Next: owner visual review of grazing Sun,
  prominence/surface activity, 40,000 km passes, live altitude and dated Moon.
  Gate 6.57 remains open; no push or closure. Reload active HDAE skill and
  project records after context shifts.

- Fixed-altitude/lunar/solar-activity revision verified: 187 Rocky tests passed
  (2 manual probes ignored in the normal suite), strict Clippy and release build
  passed; architecture 6/6, formatting and diff checks passed. Native frames
  confirm the grazing Sun horizon, active surface/prominences and full Earth–Moon
  comparison. Three-epoch tests cover clear paths and continuous camera motion.
  Explicit 1280x800 route benchmark passed: sampled Sun approach mean 15.9 ms,
  p95 16.2 ms; heaviest sampled Saturn view mean 20.7 ms, p95 21.4 ms. This is
  rendering cost, not an end-to-end frame-rate guarantee. Surface detail uses
  a small cached tile; near-body rays share the existing photographic shader.
  Next: install and verify hashes in retained Rocky, then owner visual review.
  Gate 6.57 remains open. Active skill `.agents/skills/hdae-development/SKILL.md`;
  reload skill and project checkpoint after context shifts. No push or closure.

- Approved follow-up: fixed 40,000 km surface altitude (including the Sun),
  live destination altitude beside speed, no gravity readout, a distant narrow-FOV
  Earth–Moon comparison, and soft solar glare. Replace the Moon's illustrative
  circle with a dated perturbed elliptical orbit, using fractional UTC and a
  frozen epoch refreshed each tour. Body information panel remains future work.
  Verify ephemeris reference, loop refresh, framing/projection, paths and HUD;
  deploy retained Rocky for review. Gate 6.57 remains open; active skill is
  `.agents/skills/hdae-development/SKILL.md`, reload after context shifts.

- Revision `a165a5f` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `234257abbee830e0fb27cfeebe323faf86723d3b5c2db61bbde2f7805c2ae045`.
  Source hash matches host/guest. 181 tests, strict Clippy/release build,
  architecture 6/6, formatting/diff and native framing checks passed.
  Next: owner visual review of real sizes, 20,000 km baseline/full-disc
  pullback, and warp acceleration during turns. Gate 6.57 remains open;
  no push or closure. Reload active HDAE skill and project records after
  context shifts.

- Real-size revision verified: 181 Rocky tests passed (2 manual probes ignored),
  architecture checks 6/6, formatting and diff checks passed. Native Sun,
  Earth, Moon and Saturn frames inspected. Sun disc is 90% of frame height;
  terrestrial bodies/moons use 20,000 km altitude, giants pull back to fit,
  Saturn retains ring clearance. Departure flank motion finishes before the
  final acceleration handoff, removing the Saturn-to-Enceladus speed dip.
  Three-epoch tests confirm warp during interplanetary turns, clear paths and
  continuous velocity. Next: finish lint/build, install in retained Rocky and
  return for owner review. Gate 6.57 remains open.

- Owner superseded the 4x proposal: all bodies and moon orbits use real sizes
  and distances. Use 20,000 km surface altitude, pulling back only enough for
  the Sun/large bodies to fit a 90%-height disc. Small moons remain visibly
  smaller. Accelerate into warp during long-flight turns. Verify real-unit
  geometry, framing, clearance and smooth joins, then deploy retained Rocky.
  Gate 6.57 stays open for owner review. Active skill:
  `.agents/skills/hdae-development/SKILL.md`; reload after context shifts.

- Revision `b89b698` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `05b15eda3749ec615689ab2f8302c6e5ae00d36d306004ae9afe9a8bde9ad7f9`.
  Source hash matches host/guest. 179 tests, strict Clippy/release build and
  formatting/diff checks passed. Native frame confirms no bottom subject
  caption, with above-body names and the speed readout retained. Edge regression
  covers all four boundaries, half-opacity and full-opacity margins. Next:
  owner visual review. Gate 6.57 stays open; no push or closure. Reload active
  HDAE skill and authoritative project records after context shifts.

- Owner prefers the persistent above-body names: remove the bottom subject
  caption entirely. Add a smooth 32-pixel fade at all four screen edges while
  retaining fixed label anchors and body/ring occlusion fades. Keep the speed
  readout and parent-system moon filtering. Verify edge-alpha endpoints and
  intermediate values, navigation regressions and native frames, then deploy
  retained Rocky for review. Gate 6.57 remains open.

- Revision `003de62` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `cff0a52ec07a9a6b625a52947d2a0d0de3eb67d644fa2d672a274e58801ca1e8`.
  Source hash matches host/guest. 179 tests, strict Clippy/release build,
  architecture 6/6, formatting and diff checks passed. Native Mercury departure
  frame at 105s shows Warp 1.4 after one second of straight flight, replacing
  the prior quarter-impulse plateau. Next: owner visual review. Gate 6.57 remains
  open; no push or closure. Reload the active HDAE skill and project records
  after context shifts.

- Owner requests rapid acceleration instead of lingering at quarter impulse
  after departure. Reduce the cruise curve's departure-tail exponent from 1.35
  to 0.6; retain the shared nonzero clearance velocity and arrival-side curve.
  New three-epoch regression requires low-impulse planet departures to exceed
  1.5x handoff speed within 0.5s and 3x within 1s. All 179 Rocky tests passed,
  including continuous handoffs, progressive braking and camera clearance.
  Next lint/build, native departure frames and retained-VM deployment; Gate
  6.57 stays open for visual review.

- Revision `2fb301c` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `93c365421810cd77888fdae287dfa4c219c44b00a80b919213a9a87bd05999d3`.
  Source hash matches host/guest. 178 tests, strict Clippy/build, architecture
  6/6, formatting/diff and native frame checks passed. Next: owner visual
  review of 50% larger Moon, persistent planet names, parent-system moon names
  and occlusion fades. Gate 6.57 stays open; no push or closure. Reload active
  `.agents/skills/hdae-development/SKILL.md` and HDAE records after context shifts.

- Verified enlarged Moon, persistent visible planet names, parent-system
  moon labels and smooth occlusion fades: 178 Rocky tests passed (2 manual
  probes ignored), strict Clippy/release build, architecture 6/6, formatting
  and diff checks passed. Native Earth, Moon, lunar approach and overview
  frames inspected. Tests cover 1.5x Moon radius with unchanged orbit, visible
  planet-name lifetime, parent-system filtering, fade endpoints/intermediate
  opacity, and existing three-epoch camera clearance/continuity. Next install
  retained Rocky, then owner review. Gate 6.57 remains open.

- Owner requests persistent visible planet labels and moon labels only in
  their parent system. Remove primary-subject suppression and the three-name
  cap; retain offscreen/body occlusion and fixed translucent anchors. Moon
  close-ups retain the current parent system. Owner explicitly chose enlarging
  the Moon relative to Earth: apply 1.5x visual radius (about 41% Earth diameter)
  without moving its orbit. Verify label lifetime/system filtering, radius and
  orbital distance, camera clearances and smoothness, then deploy retained Rocky.
  Gate 6.57 remains open for visual review.

- Revision `12263a2` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `106e08b27df5549a426f7dd45a40b332afd3a61ddbf1b8ff62190c490a93fec2`.
  Source hash matches host/guest. 174 tests, strict Clippy/build, architecture,
  formatting/diff and native departure-frame checks passed. Next: owner reviews
  continuous departure and Full stop below 0.01 impulse. Gate 6.57 remains open;
  no push or closure. Reload `.agents/skills/hdae-development/SKILL.md` and
  authoritative HDAE records after context shifts.

- Continuous-departure verification passed: 174 Rocky tests, strict Clippy
  and release build; architecture 6/6, formatting and diff checks passed.
  Three-epoch tests cover nonzero matched velocity at the turn/flight join,
  bounded handoff speed variation, no cruise acceleration trough before peak,
  collision clearance, straight flight and smooth arrival. The prior zero-speed
  launch expectation is replaced by carry-through velocity coverage. Clearance
  may begin following the actual inclined outgoing ray, with no artificial
  altitude excursion. Native Mercury-departure frames at 103.5s and 105s retain
  quarter impulse through the handoff. Next: install retained Rocky for review.

- Owner reports turn speed dropping nearly to zero before accelerating again.
  Root cause: clearance eased to zero; the separate launch pulse also faded
  before cruise. Replace both with a shared nonzero departure velocity and
  continuous cruise baseline. Use the nearer departure flank and bound speed
  by remaining distance for short moon hops. Keep endpoint acceleration smooth
  and arrival braking. Treat speed below 0.01 impulse as Full stop.
  Three-epoch regressions check handoff velocity, no near-stop trough, onward
  cruise acceleration, body clearance, level flight and all existing joins.
  Gate 6.57 remains open; deploy retained Rocky for owner visual review.

- Revision `286ccea` installed in retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `158eeacac58fdf2dc1515db83cfba874414ab429341a83e2e4a4322b4f7d66d9`.
  Source SHA-256 matches host/guest. 173 tests, strict Clippy/release build,
  architecture 6/6, formatting/diff and native frame inspection passed.
  Next: owner reviews Sun camera motion, destination caption at turn start,
  shorter moving clearance/faster launch, fractional low impulse and Full stop.
  Gate 6.57 stays open; no push or closure. Active skill remains
  `.agents/skills/hdae-development/SKILL.md`; reload it and project records
  after a context shift.

- Verified the Sun camera arc, immediate destination captions, six-second
  moving clearance and faster launch ramp, and nonzero fractional low-speed
  readout: 173 Rocky tests passed (2 manual probes ignored), architecture 6/6,
  formatting and diff checks passed. Native frames at 25s/35s show the changing
  Sun viewpoint and background; 49s announces Mercury during the turn, and
  71.9s shows <0.001 Impulse during final approach. Three-epoch route tests
  retain collision clearance and smooth joins. Next: install the release in
  retained Rocky and leave Gate 6.57 open for owner visual review.

- Owner correction: move the Sun camera through a gentle 45-degree arc and
  restore subtle surface rotation. Switch the bottom caption to the destination
  at turn start, keeping its floating name until resolved. Bound moving
  clearance/aiming to six seconds and halve the initial launch ramp to remove
  perceived departure delay. Show fractional low impulse instead of rounded
  zero, and Full stop only when stationary. Verify camera joins/clearance at
  three epochs, caption timing, speed text and existing regressions; deploy
  retained Rocky for owner review. Gate 6.57 remains open.

- Revision `b0e33fc` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `1bf1d149f1722d3ffeef4fa5d381809fb6bb0c4e53a002764e4be8e5ef0b505b`.
  Changed source hash matches host/guest. 173 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native launch-frame check passed.
  Next: owner review of immediate acceleration after aiming. Gate 6.57 remains
  open; no push or closure.

- Immediate-launch revision verified: 173 Rocky tests, strict Clippy,
  architecture 6/6, formatting/diff passed. Native half-second departure frame
  shows the rising speed readout. Acquisition now coincides with flight start;
  each tested departure travels over 0.15 departure-body radii in its first
  0.5 seconds at three epochs. Added the launch-ramp join to continuity tests.
  Updated the previous ultra-slow 0.1s launch expectation to check the instant
  endpoint at 0.001s; the new half-second test protects the requested faster
  start. Arrival braking and six-second moon transfers remain covered.
  Release build finishing; next deploy retained Rocky for owner review.
  Gate 6.57 remains open; no publication or closure.

- Owner reports a pause after aiming. Align acquisition with the end of
  clearance/flight start (previously aiming ended 40% before clearance did).
  Add an eased body-scale launch to eliminate the cruise curve's barely moving
  initial tail, retaining the original arrival braking. Verify forward movement
  within 0.5s of acquisition at three epochs, six-second moon legs, straight
  heading and smooth joins; deploy retained Rocky for owner review.

- Revision `e696f71` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `c2bbf318b9c0f0d418fac012b41fc18b78d4f2b71ba5410725de5f4919b5dc13`.
  Changed source hash matches host/guest. 172 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native visual checks passed. Next:
  owner review of visible Sun rotation, quarter-impulse/one-decimal Warp labels
  and six-second moon flights. Gate 6.57 remains open; no push or closure.

- Final six-second moon-flight revision verified: 172 Rocky tests, strict
  Clippy/release build, architecture 6/6 and formatting/diff passed. Native
  Sun frames ten seconds apart show surface rotation with a stationary camera;
  lunar approach and rounded readouts inspected. Tests cover actual rendered
  Sun-frame differences, quarter-impulse rounding, one-decimal Warp below 10,
  six-second transfers and gentle arrivals. Updated the duration-dependent
  Earth-view fixture from 64 to 70 seconds after shortening flights; fixed the
  test-only strict lint finding. Next: install and restart retained Rocky for
  owner review. Gate 6.57 remains open; no push or closure.

- Owner requested less than eight seconds for moon travel; set moon flights
  to six seconds with the same eased departure/arrival curve. Keep the overall
  route timing by spending saved transit time in the preceding viewing pass.
  The 12-second iteration passed 172 tests and native Sun-rotation/readout checks;
  rerun with the new six-second duration before building/installing.

- Owner requests visible Sun rotation, quarter-step impulse labels without c
  or delimiter, one-decimal Warp labels, and quicker moon navigation. Animate
  the Sun texture at one turn per 130s (six per loop), preserving the stationary
  Sun camera. Format 0/quarter/half/three-quarter/full impulse and one-decimal
  Warp capped at 9.9 to avoid rounding to 10. Shorten moon flights from 20s to
  12s, giving the saved time to contextual viewing within the existing loop.
  Quarter impulse is not a new speed cap: existing moon legs can exceed it;
  the long eased approach is being shortened. Verify texture-frame changes,
  rounding, camera joins and moon arrival braking, then deploy for review.

- Revision `32d1477` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `68751dab66adf59836aa25eb677c95cb361fff3d4df5cfb66024ca75eb80b9ec`.
  Changed source hash matches host/guest. 169 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native visual checks passed. Next:
  owner reviews TNG-style warp factors, quicker departure acceleration and
  translucent overlapping names. Gate 6.57 remains open; no push or closure.

- TNG conversion, earlier departure and translucent overlap verified: 169
  Rocky tests, strict Clippy, architecture 6/6 and formatting/diff passed.
  Native cruise and overhead frames inspected. Tests cover published warp
  anchors, monotonic factors below 10, earlier departure progress, fixed
  overlapping label rectangles and all existing camera joins/clearances.
  High-warp interpolation is explicitly documented as approximate. The existing
  13-minute route, disc-triggered caption handoff and body occlusion remain.
  Release build is finishing; next install and restart retained Rocky, then
  owner visual review. Gate 6.57 remains open, with no publication authorized.

- Owner requests real TNG warp factors, faster initial departure and translucent
  overlapping floating labels. Use W=(v/c)^(3/10) through Warp 9; interpolate
  published higher-speed reference points below 10, documenting approximation.
  Advance clearance/flight progress earlier while keeping eased endpoints and
  early braking. Remove label-label suppression, retain fixed anchors, body
  occlusion and existing name budget; use 55% text opacity and a light shadow.
  Verify warp anchors/monotonicity, route joins and overlap, then deploy retained
  Rocky. Gate 6.57 remains open for owner review.

- Revision `04d01a2` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `b7c47ddadc5223d92b8568e19162f4e2551fb2dc004a27b114ede5e5786efc89`.
  Host/guest cosmic source hashes match. 168 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native approach-frame checks passed.
  Next: owner visual review of disk-triggered label handoff, stronger smooth
  cruise pacing and the corner Impulse/Warp readout. Inverse scaling restores
  true planetary AU positions while retaining enlarged local moon geometry.
  Gate 6.57 remains open; no push, closure or live FPS claim.

- Final combined regression suite: 168 Rocky tests passed, 2 manual evidence
  tests ignored; strict Clippy, architecture 6/6, formatting/diff passed. Release
  build is finishing. Native Mercury point/disc frames confirm the above-body
  name persists while unresolved, then hands off to the bottom caption. The
  speed readout transitions from Warp during cruise to Impulse near arrival.
  Planet centers match dated AU positions and uniform body/local-moon scaling
  preserves the prior apparent sizes. Commit then install after build succeeds;
  retain owner review and the open Gate 6.57 boundary.

- Owner clarified inverse scaling of the existing system. Restore true planetary
  AU positions and multiply all bodies, moon systems and opening/return distance
  by four, preserving current visual geometry and clearances. Explained that
  this preserves the apparent Earth–Moon gap and scales its local orbit too.
  Speed is camera displacement in AU per second, shown as Impulse/Warp with c
  units. Implement and verify together with disc-triggered captions and pacing.

- Owner approved Impulse/Warp speed readout and requested real orbital distances
  with uniformly enlarged bodies. Matching current views requires roughly 4x
  radii, which puts Enceladus inside Saturn. Await choice: minimum moon-orbit
  clearance adjustments, or smaller uniform enlargement with exact orbits.
  Speed readout uses actual camera displacement in AU, expressed in multiples
  of c; Impulse below c, Warp at/above c. Label/pacing tests passed (166); speed
  readout verification pending. Do not deploy an assumed scaling choice.

- Owner requests keeping the destination label above it until its rendered disc
  reaches a visible size, then handing it to the bottom caption. Implement a
  shared 4px-diameter threshold and verify one-way handoff on every approach.
  Strengthen the smooth travel speed peak while retaining gradual body-scale
  departure and early braking. Earth–Moon spacing is currently physical
  (384400 km); planet orbits alone use 25% spacing. Await owner choice on any
  lunar-spacing change and on an optional cinematic Impulse/Warp indicator.
  Verify/deploy the authorized label and pacing changes independently.

- Revision `7434a22` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `b66aa7c49d0939df570eee3c85f640c423d300f0e186ccd06313b617cdb08073`.
  Changed source hash matches host/guest. 166 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native paired-view inspection passed.
  Bounded route timing probe completed: means 5.426–122.454ms, worst p95
  175.621ms, max 547.877ms. Variable timing is not live smoothness acceptance.
  Next: owner review of contextual passes, departures and bottom-caption handoff.
  Gate 6.57 remains open; no push or closure.

- Contextual camera passes verified: 166 Rocky tests, strict release Clippy/build,
  architecture 6/6 and formatting/diff passed. Native Earth/Sun, Earth/Moon and
  approach-caption frames inspected. Wider arcs take the shorter side needed
  for context; moon visits frame their parent. Clearance endpoints avoid
  grazing Saturn before straight flights. Finish bounded render-cost probe,
  commit and deploy to retained VM for owner review. Gate 6.57 remains open.

- Owner approved slow wider arcs when needed to show the Sun and moons.
  Implement contextual viewing stops, retain gentle look-ahead departures and
  bottom-caption handoff; verify framing, clearance and smoothness before
  retained-VM deployment. This resolves the pending framing question below.

- Pending camera revision: owner requests short viewing passes, no full orbit or
  forced 180-degree departure reversal, straight travel once aimed, and a bottom
  destination caption retained until the next acquisition. Owner additionally
  requires the viewing passes to show the Sun and moons before departure.
  Clarification needed: may a slow wider viewing arc be used where the dated
  geometry cannot show those bodies within a short arc? Do not assume simultaneous
  visibility or weaken the motion constraint. Current cosmic.rs edits are a
  preliminary short-pass implementation, not committed or deployed. Rocky release
  tests: 164 passed, 1 failed, 2 ignored; off_axis_parent_planet_cannot_cover_the_starfield
  fails at 601.2s (Saturn projection near plane). Installed revision remains
  7a73445. Next: resolve framing priority, implement/test paired-body views and
  correct the near-plane failure, then Clippy/build and retained-VM deployment.
  Active skill: .agents/skills/hdae-development/SKILL.md; reload after context
  shift required. Gate 6.57 remains open for owner visual review.

- Revision `7a73445` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `31e39e0666c8977a1e14457f5533466fe4f9370477a3c509736f3ec3eaaf13e0`.
  Changed source hashes match host/guest. 165 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and native visual check passed. Next:
  owner review of fixed labels and front-to-back suppression. Gate 6.57 open;
  no push or closure.


- Fixed label overlap verified: 165 Rocky tests, strict Clippy/build, architecture
  6/6, formatting/diff passed. Native overview inspected. Next: deploy retained
  VM and owner visual review. Gate 6.57 remains open.

- Owner requires fixed label positions: no vertical or sideways avoidance.
  Hide overlapping rear labels until their fixed positions are clear. Resolve
  collisions by camera depth before destination/display priority; retain body
  silhouette occlusion. Remove displacement leader lines. Verify suppression,
  identical reappearance anchors and front-to-back ordering; deploy retained VM.


- Revision `54da16d` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `68d080b6afc8701480730a54945004427f7f5b4cfa384ea4bdcfc72e57f2cf3a`.
  Both changed source hashes match host/guest. 164 tests, strict Clippy/build,
  architecture 6/6 and formatting/diff passed. Production export succeeded at
  `/tmp/outpost-centered-orbits`. Timing was variable across unchanged scenes
  as well: route means 4.875–115.116ms, worst p95 134.910ms, max 202.665ms;
  later samples returned to 4.875–15.080ms. This is not a live FPS acceptance.
  Next: owner review of braking, centered orbits and above-object labels.
  Gate 6.57 remains open; no push or closure.


- Centered 13-minute orbital route verified: 164 Rocky tests, strict Clippy,
  architecture 6/6 and formatting/diff pass. Native Mercury and overview frames
  inspected. Finish release/export/timing and deploy for owner visual review.
  Gate 6.57 remains open.

- Owner approved extending the tour to 12–14 minutes for earlier braking and
  near-full orbits. Implement a 13-minute loop: 20-second transfers (6.5-second
  turn, 13.5-second flight), 32-second visits with 56 seconds at Earth, and the
  existing 80-second overhead finale. Aim at the destination center throughout
  flight, with collinear arrival points and no final correction. Each stop makes
  a 330-degree centered sweep before preparing departure. Labels remain centered
  above their own objects; crowding can move them upward, never sideways.
  Verify coverage, braking, centered approaches, continuity/clearance and label
  anchors; deploy retained Rocky for owner visual review.


- Revision `362cbd3` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `bf8c1c97cfbaaa96d4302cdac503cf90d02e270ddcfdf55ab0b45a727c9d9d06`.
  Host/guest changed source hashes match. 162 tests, strict Clippy/build,
  architecture 6/6 and formatting/diff passed. Production export succeeded at
  `/tmp/outpost-gentle-approach`; transient load slowed several unchanged scenes,
  then route timing returned to means 4.978–16.397ms, worst p95 16.837ms.
  These are render costs, not live FPS. Next: owner reviews destination labels
  and approach pacing. Gate 6.57 remains open; no push or closure.


- Destination labels and body-scale approach pacing verified: 162 Rocky tests,
  strict Clippy/build, architecture 6/6, formatting/diff passed. Native Moon
  approach reviewed. Finish render evidence and deploy for owner visual review;
  Gate 6.57 remains open.

- Owner reports missing labels and abrupt approaches. Restore visible planet
  candidates within the existing three-name limit, prioritize the transfer
  destination (including unresolved destination moons), and try clear label
  positions around the body. Use body-scale logarithmic travel pacing to slow
  departure/arrival while retaining straight flight, turn-first motion and the
  ten-minute loop. Verify destination labels, occlusion and route continuity;
  deploy retained Rocky for owner review.


- Final revision `f8a33da` (with `69cce06`) deployed to retained Rocky; OLM
  restarted active. Release/installed SHA-256 matches:
  `19bd6b8eaa0bf3f072583d79a79329373d55a4d394aa4337980377672724f9fb`.
  Host/guest cosmic source hashes match. Final 161 tests and strict Clippy/build
  passed. Next: owner review of quieter labels and turn-then-direct navigation.
  Gate 6.57 remains open; no push, closure or live FPS claim.


- Direct-flight and quieter-label revision verified: 160 Rocky tests, strict
  Clippy/build, architecture 6/6, formatting/diff, scene export and route timing
  passed. Next: deploy retained VM, then owner visual review. Gate 6.57 open.

- Owner approved quieter labels: prioritize resolved nearby bodies, limit secondary
  names, reject overlapping labels and labels covering foreground silhouettes.
  Preserve whole-system overview labels. Transfers turn toward the destination
  before direct flight and ease into the next visit. Verify collision clearance,
  continuity, label geometry and Rocky rendering; deploy for owner review.


- Revision `69aaa08` deployed to retained Rocky; OLM restarted active.
  Release/installed SHA-256 matches:
  `06d6931e55ccf4d25308198da111a64ed617521de4ed298c2a6927f2c8f704ac`.
  Host/guest cosmic source hashes match. Next: owner visual review of the
  overhead finale and loop transition. Gate 6.57 stays open; no push or closure.


- Whole-system finale verified: 157 Rocky tests, strict Clippy/build,
  architecture 6/6, formatting/diff and scene export passed. Route render
  means 5.199–18.370 ms (not live FPS). Next: deploy and owner visual review.
  Gate 6.57 remains open.

- Owner replaces the reverse planet visits with a whole-system finale: leave
  Neptune, rise perpendicular to the ecliptic, pull back to frame all planets,
  hold a labeled overview for 15 seconds, then withdraw and return directly to
  the opening Sun approach. Keep the ten-minute loop and outbound route.
  The overhead finale explicitly supersedes level-flight restrictions there.
  Verify joins/roll, clearance, complete planet visibility and no return visits;
  export frames/profile and deploy retained Rocky for owner visual review.

- Revision `52910f5` deployed to retained Rocky; OLM restarted active.
  Installed/release SHA-256 matches:
  `270a4d3282253dd0ea9dfc9761346f58b724d46e7711119bf69b3f4fd00c2464`.
  Changed source host/guest hashes match. Final 156 tests, strict Clippy/build,
  architecture 6/6, formatting/diff and production scene export passed
  (`/tmp/outpost-visible-labels-final`). Readable visible planet labels, resolved
  moon labels (>=3px diameter), and fixed sky exposure are installed. Native
  Earth render confirms distant Jupiter moons omitted while Jupiter stays named.
  Next: owner visual review. Gate 6.57 open; no push, closure or live FPS claim.

- Owner clarified moon visibility: omit labels for unresolved distant moons
  (e.g. Jupiter's moons from Earth). Require at least 3px apparent diameter
  plus viewport visibility and no occlusion; planet labels retain no size cutoff.

- Owner supersedes contextual label suppression: label every visible planet
  and moon, omit only off-screen/occluded bodies. Raise minimum label size to
  14px with brighter text, keep clustered labels within view and connect
  displaced names to bodies. Keep primary subject caption when visible.
  Replace direction-dependent sky exposure with constant 7.5 (midpoint of the
  prior range), preserving the 55% Milky Way multiplier. Verify label visibility,
  placement, rendered brightness and regression suite; deploy for owner review.

- Revision `e4d1dfc` deployed to retained Rocky. Installed/release SHA-256
  `b973c9a4a51c21ff82b117583553b825669d2237b67ff7191051fb6bee456367`
  and changed source hashes match; OLM restarted active. Final production build
  and full-scene export passed (`/tmp/outpost-filtered-tour`); Earth/Sun frame
  inspected at `/private/tmp/outpost-filtered-earth-sun.png`. 155 tests, strict
  Clippy, architecture 6/6 and formatting/diff passed. Sampled CPU means
  5.265–18.444ms, worst p95 18.740ms; no live 60fps claim. Next: owner reviews
  surface clarity, contextual labels and continuous Earth/Moon/Sun sweep.
  Gate 6.57 remains open; no push or closure.

- Owner requests clearer planet surfaces, proportionate/contextual labels,
  moon labels only near their parent, and smoother paired-body travel. Add
  area-filtered texture levels with continuous blending to remove minification
  shimmer; suppress opening label clusters and unresolved planet labels, scale
  label fonts by apparent size, retain local moon labels. Make Earth daylight,
  Moon and Sun viewpoints one continuous sweep without a midpoint stop. Verify
  anti-aliasing, label context, continuity, clearance and CPU cost; deploy for
  owner visual review. Keep 25% spacing, dimmer Milky Way and existing lock path.

- Revision `4ac3137` deployed to retained Rocky, OLM restarted active. Release
  and installed SHA-256 match:
  `0e2b887e262a78fdd6d3bbba024270bef0436270770b122030b957ef802ae61c`.
  Host/guest changed source hashes match. 152 tests, strict Clippy/build,
  architecture 6/6, formatting/diff checks and route timing passed. Sampled
  means 5.145–15.441 ms, worst p95 15.698 ms; one maximum 38.209 ms, not live
  FPS. Native Mercury (64s) and Earth (140s) renders reviewed: larger Sun,
  dimmer Milky Way, unchanged bright point stars and persistent captions.
  Next: owner visual review of 25% spacing and 55% galactic brightness.
  Gate 6.57 remains open; no push or closure.

- Owner requests further compression and a dimmer Milky Way. Set heliocentric
  spacing to 25% (from 60%), making the Sun about 2.4x wider than the last
  revision from each planet. Keep radii, local moon spacing, dated directions,
  level flight and persistent labels. Reduce only galactic backdrop brightness
  to 55% of the last revision, preserving point-star brightness. Verify full
  route clearance/continuity, apparent size and rendering, then deploy retained
  Rocky VM for visual review. No gate closure or publication authorized.

- Revision `f0be884` deployed to retained Rocky VM. Installed/release SHA-256
  `43c3838ec38afff77fc0166d781c6e806d1d807ad87a45a95bd36389d3899a38`
  and host/guest cosmic source hashes match. OLM restarted active. Final 152
  tests, strict Clippy/build, architecture 6/6, format/diff checks, route timing
  and full production scene export passed. 60% orbital spacing, persistent
  labels, brighter stars and smooth exposed Milky Way installed. Timing had
  one Sun-view outlier (37.6 ms); no live FPS claim. Next: owner visual review
  of scale/label readability/sky exposure. Gate 6.57 remains open, no push.

- Owner approved modest cinematic distance compression after checking physical
  perspective, persistent labels (superseding fading), and much more visible
  Milky Way/stars, especially away from the Sun. Current epoch physical Sun
  diameters: Mercury 1.142 degrees, Earth 0.542 degrees. Use 60% heliocentric
  spacing with unchanged body sizes/local moon distances and dated directions;
  expose the galactic texture 5x toward Sun, 10x away with highlight rolloff,
  and brighten point stars. Verify scale/route/labels/exposure and CPU cost,
  then deploy for owner review. Planned commits: readability; deployment.

- Revision `03be81b` deployed to the retained Rocky VM; release/installed SHA-256
  `a4b1caa5e666b3600f1a2b785e054f70b943a05e74449ab002306709b382b79c`
  and both changed source hashes match. OLM restarted active. Level flight,
  outward moon approaches, recurring bottom captions, no map, and brighter
  Milky Way are installed. 152 tests, strict Clippy/build, architecture 6/6,
  formatting/diff, full-scene export and route timing passed. Sampled means
  4.5–14.6 ms, worst p95 14.8 ms; not a live FPS claim. Next: owner reviews
  Solar Journey motion and composition. Gate 6.57 remains open; no push/closure.

- Owner requested level Solar Journey flight, bottom primary-body captions that
  fade in/out, removal of the corner map, and a visible Milky Way behind all
  bodies. Remove artificial camera altitude, preserve dated orbital positions
  and physical scale, repeat captions during longer visits, expose the existing
  galactic texture, and retain only secondary visible-body labels. Verify plane,
  joins, clearance, captions, rendering and CPU cost; deploy to retained Rocky
  for visual review. Planned commits: scene revision; deployment evidence.
  Active skill `.agents/skills/hdae-development/SKILL.md`; reload after context
  shift required. Implementation and regressions complete; owner review remains.

- Revision `c3e191f` deployed to the retained Rocky VM. Installed/release and
  all three source hashes match; OLM restarted active. 150 compositor tests,
  strict Clippy, production build, architecture 6/6, formatting/diff checks,
  full scene export and route timing passed. Sampled means 4.8–14.8 ms,
  worst p95 15.0 ms; live FPS not claimed. Date-based planets, true distances,
  Earth/Moon 130 seconds, fading labels and route map are ready for review.
  Exact next action: owner previews Solar Journey for motion, scale and map
  readability. Moon phases remain illustrative. Gate 6.57 open; no push/closure.

- Owner approved current-date JPL approximate planetary positions frozen per
  tour, restored physical distances/apparent sizes, a ten-minute tour giving
  Earth/Moon about two minutes, gentler continuous flight, small fading labels
  on visible planets, restrained point stars, and an upper-right orbital map
  showing camera position/direction with map-only compressed scale. This
  supersedes the cinematic spacing revision. Keep native renderer and security
  behavior. Verify ephemerides against independent published reference vectors,
  angular solar size, camera joins/clearance across dates, visible-label masking,
  map projection, timing and exported frames; deploy for owner visual review.
  Planned commits: ephemeris/navigation/camera revision; deployment evidence.


- Cinematic revision `b459580` deployed to retained Rocky VM; installed/release
  SHA-256 and source hashes match. OLM restarted active. 145 compositor tests,
  strict Clippy, architecture 6/6, formatting and diff checks passed. Sampled
  render means 4.6–14.4 ms; worst p95 18.3 ms in Saturn/moon view.
  Exact next action: owner previews Solar Journey for ten-minute pacing, paired
  body composition and fading captions. Gate 6.57 remains open; no push/closure.

- Owner accepted rendering smoothness and approved a shorter, dramatic ten-minute
  cinematic tour with compressed orbital gaps, proportional body sizes, paired
  planet/moon/Sun compositions, and small bottom captions fading in/out.
  This supersedes the earlier physical-distance/30-minute requirement. Keep the
  native photographic renderer and existing lock/settings behavior. Verify route
  continuity/clearance, paired visibility, caption timing and frame cost, export
  frames, then deploy to retained Rocky for owner visual review. Planned commits:
  camera/composition/caption revision; deployment evidence. Gate remains open.


- Revision `1e22077` remains deployed with matching installed/source hashes.
  After the owner's acknowledgement of the foreground-QEMU request, the route
  timing test passed in 12.01 seconds. Collected samples (60–1790 seconds)
  averaged 4.37–13.08 ms per frame; worst p95 13.63 ms, maximum 14.68 ms.
  The earlier broad guest slowdown was absent in this run; background throttling
  is plausible but not established. These are rendering costs, not live FPS.
  Exact next action: owner reviews Solar Journey preview for Earth fidelity,
  camera motion and visible stutters. Gate 6.57 remains open for visual/live
  acceptance. No runtime changes, VM restart, host setting changes or push.

- Expedition implementation and realism revision: 143 tests and strict Clippy
  pass. The 30-minute route, Earth materials, Saturn pass and off-screen parent
  planet fix are ready. Exact next action: finish production frame export,
  install this build in the retained Rocky VM, restart OLM, then measure at
  idle login because the last timing run slowed globally. Owner visual/live
  motion review still required; Gate 6.57 remains open.

- Owner approved a 30-minute Solar Journey: 0–2 minutes approach the central
  Sun from a starfield and inspect it; 2–26 minutes visit Mercury through
  Neptune in order with Earth/Moon, Jupiter moon, and Saturn ring exploration;
  26–30 minutes return past the planets, pass the Sun, retreat and loop.
  Use continuous original spaceship camera choreography, photographic surfaces,
  many varied stars/Milky Way, correct relative sizes/distances, and compressed
  travel time. Saturn includes a close pass adjacent to its rings. The Sun may
  leave the frame during close exploration to show illuminated surfaces.
  Preserve all other scenes, preferences, policy and native rendering paths.
  Planned commits: expedition camera/materials and regressions; verified Rocky
  deployment checkpoint. Test all joins, complete route clearance, physical
  scale and 1800-second repeat; inspect exported key shots and profile CPU cost.
  Human visual/live-motion review remains required before gate closure.

- Current action: implement and verify the approved expedition, then deploy to
  the retained Rocky VM for owner review. Prior deployment below is superseded
  only after the new build is installed and verified.

- Revision `76b1551` deployed to Rocky: photographic spaceship flybys, four
  moon visits, perspective surfaces, filtered textured rings/shadows, slower
  orbital time and continuous camera velocity. 140 tests, strict Clippy,
  architecture 6/6, formatting, host readiness and both manual render/timing
  exports passed. Sampled route means 3.2-14.1 ms, worst p95 14.6 ms; live FPS
  remains unmeasured. Installed/release hashes match and restarted OLM is active.
  VM is at login. Next action: owner reviews Solar Journey preview for visual
  fidelity and live smoothness. Gate 6.57 stays open; no push/closure authorized.

- Owner requests a fully photographic spaceship-style Solar Journey, prominent
  moon/ring flybys and substantially smoother motion. Revise camera trajectory,
  perspective and surface shading; add credited spacecraft-derived moon maps.
  Profile close views and transitions, eliminate abrupt render-detail changes,
  test camera continuity/collision clearance and deploy for owner review.

- Latest revision `83e2b13` deployed to Rocky: 3,200 gravity dots without trails,
  physical-scale solar travel and photographic maps/Milky Way. 137 tests, strict
  Clippy, architecture 6/6, formatting, host QEMU readiness and renderer exports
  passed. Release/installed SHA-256 match; OLM restarted active. VM is at login.
  Warm render means: Gravity 6.9 ms, Solar 17.3 ms (slightly over 16.7 ms target);
  live FPS unmeasured. Next action: owner previews both scenes in Overview
  Settings > Screen Lock. Gate 6.57 remains open; no push/closure authorized.

- Owner requested no Gravity Field trails and substantially more dots. Remove
  trail storage/rendering and increase tracers within the measured CPU budget.
  Replace Solar Journey's independent flybys with one Sun-centered system,
  NASA-based radius/orbit ratios, higher-resolution photographic maps, Earth
  cloud/night layers, Milky Way backdrop and stars. Camera alternates slow close
  inspections with fast transfers and whole-system views. Preserve policy,
  reduced motion, same render/preview path and explicit scientific limitations.

- Solar Journey and Gravity Field implemented in `72d63d0` and deployed to
  Rocky; installed/release SHA-256 match, attribution installed, OLM restarted
  active. 136 compositor tests, strict Clippy, formatting, architecture 6/6,
  QEMU harness and explicit renderer exports passed. Warm render means: gravity
  13.4 ms, solar 5.3 ms; live FPS unmeasured. VM is at login. Next action is
  owner preview review; Gate 6.57 remains open, no push or closure authorized.

- Owner accepted fine Tide mist and authorized both replacements directly,
  without mockups: Solar Journey replaces Orbit Garden with textured planets,
  moons, stars, rings and continuous travel; Gravity Field replaces Ember Field
  with mutually attracting massive bodies, tracer particles and moving viewpoint.
  Preserve persisted identifiers, root policy, reduced motion and shared native
  preview/render paths. Use licensed NASA-derived textures with credits, bounded
  CPU work and deterministic physics/render checks. Deploy both to Rocky in this
  pass, then stop for owner review. Planned commits: licensed scene assets and
  native render/physics implementation; verification and deployment checkpoint.

- Fine Tide mist and closer road boundary deployed to Rocky, installed/release
  hashes verified, OLM restarted active. Tests, strict Clippy, formatting and
  render export passed; next action is owner preview review after login.

- Owner rejected Tide fog as too thick and poorly meeting the road. Reduce
  bank opacity to fine translucent mist and trace the near road with a narrow
  feather, replacing the coarse diagonal boundary and wide empty margin.

- Expanded Tide water-to-road fog deployed to Rocky; release/installed hashes
  match and OLM restarted active. 132 tests, strict Clippy, formatting and
  render export passed. Tide mean render cost 16.6 ms; live FPS unmeasured.
  Next action: owner preview review after login.

- Owner requested Tide fog across more water up to the road. Expand its
  textured banks to the near shoreline, feather along the road, and keep
  the foreground beyond it clear. Verify coverage and deploy for review.

- Tide irregular shore fog and stronger Relay ship lights deployed to Rocky;
  installed/release hashes match, OLM restarted active. 132 tests, strict Clippy,
  formatting and explicit renderer export passed. Final evidence is recorded in
  Gate 6.57. VM is at login; next action is owner preview review. No closure
  or publication.

- Owner requested irregular rolling fog for Tide and visible Relay ship-light
  changes. Reuse the cloud texture over the far shore, protect foreground
  terraces, and target prominent existing Relay lamps with stronger independent
  flicker and shorter on/off cycles. Verify render behavior and deploy to Rocky.

- Irregular Aurora fog revision deployed to Rocky. Repeated bands are replaced
  by warped cloud patches with uneven density and open gaps; feathered terrain
  masking and the clearing/return cycle remain. 131 tests, strict Clippy, and
  explicit render export passed. Review image: `/private/tmp/outpost-irregular-fog.png`.
  Aurora warm mean render cost is 19.6 ms (not live FPS), above the 16.7 ms
  target. Next action: owner visual/motion review.

- Owner rejected the denser fog bands as too consistent. Replace the band
  construction with domain-warped turbulent patches, large gaps, uneven opacity,
  and density-dependent shading. Keep the mountain/ridge masks and slow cycle.

- Owner found Aurora fog too thin. Increase brightness and density, shape it
  into irregular curling wisps, and raise the banks into the lower mountain
  valleys. Trace the upper fog boundary beneath mountain peaks; preserve the
  clearing/return cycle and feathered near-ridge boundary.

- Aurora rolling valley fog deployed to Rocky; 131 tests and strict Clippy
  passed. Owner visual review pending. Aurora render benchmark is now 20.4 ms,
  above the 16.7 ms target; live frame rate has not been measured.

- Owner requested thick rolling valley fog in Aurora. Two cached textured
  banks drift independently behind the near ridge, fade in over 40 seconds,
  linger for 25, clear over 30, remain absent for 15, and repeat. Lower distant
  slopes can be submerged; peaks and sky remain clear. Reduced-motion stays still.

- Relay ship-light flicker and independent on/off cycles deployed to Rocky.
  130 tests and strict Clippy passed; owner visual review remains pending.

- Owner requested ship-light activity in Relay. Eight selected groups of
  existing amber window/deck/mast pixels now flicker or independently dim off
  for a few seconds on staggered cycles. No new lights or changes to other
  scenes; reduced-motion remains static.

- Stronger independent star cycles and soft flares deployed to Rocky; 129
  tests and strict Clippy passed. Next action is owner motion review.

- Owner requested more visible starfield dynamics. Stars now cycle deeply in
  brightness at independent roughly 2-4.5 second periods, with small shimmering
  variation and occasional soft flares. Core radius responds to brightness.
  Positions, foreground occlusion, density, and reduced-motion stills are retained.

- Textured nebula and stronger star pulsation deployed to Rocky; 128 tests
  and strict Clippy passed. Next action is owner visual/motion review.

- Owner requested more stars and stronger pulsation plus a recognizable Relay
  nebula. Increase candidate stars to 1,300 for landscapes/Grid and 2,000 for
  Relay, preserving foreground masking and varied brightness. Replace circular
  cloud/light sprites with cached multiscale gas filaments and dark dust lanes;
  illumination travels through the nebula texture itself.

- Foreground-aware sky revision deployed to Rocky; 127 tests and strict Clippy
  passed. Owner review remains pending. Aurora benchmark is 17.4 ms per frame,
  slightly over the 16.7 ms target; other scenes are below it.

- Owner approved replacing rectangular sky regions with traced foreground
  occlusion, fewer stars with a steep brightness distribution, mostly steady
  light and independently subtle twinkle, atmosphere attenuation, and diffuse
  distant galaxies. A shared cached mask covers terrain, planets, and Relay
  structures for all celestial effects; source illumination attenuates stars
  in haze and aurora. This supersedes the dense uniform star-field revision.

- Dense-star correction deployed to Rocky; 126 tests and strict Clippy passed.
  Final visual review confirms natural scatter. Await owner motion review.

- Owner rejected the sparse star field. Increase each scene from 145 to 1,200
  stars, with varied larger points, brighter visibility, and stronger independent
  twinkling. Preserve the established sky masks and foreground exclusion.

- Celestial effects deployed successfully to Rocky with `make qemu-redeploy`;
  126 tests and strict Clippy passed. Owner visual review remains next.

- Owner requested starry skies, twinkling stars, distant slowly rotating
  galaxies, and a Relay nebula with drifting internal lights. Implemented via
  the existing Cairo scene path in conservative sky-only regions, with faded
  star-field edges and roughly twenty-minute galaxy rotations. Reduced-motion
  presentation retains the approved still artwork.

- Owner requested natural dynamics in existing image lights. Grid beacon glows
  and road lights, plus Tide/Aurora/Relay masked illumination, now combine slow
  brightness drift with smaller irregular flicker and spatially varied phases.
  No new lamps are added; reduced-motion stills remain unchanged.

- Final motion revision rebuilt and deployed successfully with `make qemu-redeploy`.

- Latest owner motion revision: Tide now has stronger water refraction, moving
  wavelets, and mist; Aurora physically sways its sky curtains while preserving
  terrain; Relay has a visible arriving/departing shuttle and pulsing lights.
  Grid has at most one moving dot on each of its two sampled sky rings, fading
  before terrain. Reduced motion remains the exact still artwork.
- Rocky verification: 124 compositor tests passed, one manual exporter ignored
  by default; strict Clippy and formatting passed. Explicit production-renderer
  export/benchmark passed: warm 1280x800 means Grid 7.6 ms, Tide 9.8 ms, Aurora
  13.8 ms, Relay 8.2 ms across 90 frames each. These are render costs, not live
  frame-delivery measurements. Frames at 8 and 16 seconds are retained under
  `/private/tmp/outpost-motion-review/`. Next action: owner motion review.

- Owner approved Tide, Aurora, and Relay; all three are now implemented and
  deployed alongside Grid, Ember Field, and Orbit Garden. The two-row chooser
  uses the existing scene rendering and hit-test paths. Tide has subtle water
  refraction and mist; Aurora has masked illumination waves and haze; Relay
  has masked lighting and sparse traffic. All retain slow camera travel and
  exact still artwork in reduced motion. Grid remains first/default.
- Grid artwork was edited to remove three diamonds, painted orbital beads,
  and the arc segments crossing foreground terrain. Runtime orbital lights
  were removed too; road-pixel twinkle and sparse drones remain.
- Verification: Rocky compositor 123/123, platform 23/23, strict compositor
  Clippy passed; release redeploy succeeded. A live click-through of every
  new preview remains unverified because QEMU monitor pointer input had no
  visible effect and native app lookup could not find the QEMU window.
  Next action: owner review of all six previews in Overview Settings > Screen
  Lock. Gate remains open; no publication or closure authorized.

- Owner accepted the road-twinkle presentation and named it **Outpost Grid**.
  It is now first in the chooser and remains the default; persisted identifier
  stays `outpost-drift` for compatibility. Three preview-only generated concepts
  (Tide, Aurora, Relay) are awaiting owner selection before any implementation.

- Road-light correction supersedes the estimated moving road overlays: sample
  existing amber pixels along the artwork's dotted routes once, then gently dim
  those pixels in place. No new road dots are drawn. A pixel-level regression
  verifies all changed pixels belong to that mask and none are brightened.
  Rocky passes 121 compositor tests and strict Clippy; release deployed.
  Next action is owner visual review. Drifting haze and planet rim-light changes
  were suggested as possible future motion, not implemented or approved.

- Owner-selected defaults: Outpost, five minutes idle, thirty seconds after
  screensaver activation before wake requires authentication. Other scenes stay
  selectable and saved user preferences remain authoritative.

- Latest motion addition: sparse cycle-varied drone flybys, traveling road-dot
  pulses, and three moving orbital lights, all in the existing Cairo renderer.
  Reduced motion remains the exact static artwork. Independent traffic rendering
  has deterministic coverage. Rocky passes 120 tests and strict Clippy. Live
  traffic sample: 590 frames in 10.001 seconds, no renders over 16 ms, final
  render 9119 us. Review capture: `/private/tmp/outpost-traffic.png`.
  The baked-in planets remain part of the artwork; moving orbital lights are
  overlays. Next action is owner visual review of the deployed revision.

- Latest owner correction: camera speed reduced to roughly one-third; added
  independent beacon light pulses, rising sparks, and drifting terrain light.
  Screensaver pacing targets 60 Hz from frame start and waits for the remaining
  deadline instead of adding 50 ms after rendering. Rocky passes 119 tests and
  strict Clippy. Live 1280x800 sample: 565 frames in 10.001 seconds, no renders
  over 16 ms during that interval, final render 9747 us. Deployed review frame:
  `/private/tmp/outpost-dynamic.png`.

- Owner requested continuously noticeable motion. The normal Outpost scene now
  pans on roughly 37/48-second horizontal/vertical cycles and zooms between
  106% and 118% on a 52-second cycle. Motion begins immediately; reduced-motion
  output retains the exact still reference. Removed the obsolete procedural
  animation state and its tests; the actual renderer checks two-second motion.

- Latest owner direction requires exact mockup fidelity. Outpost now embeds
  the approved survey artwork and presents it through the existing Cairo path
  with slow pan and zoom and a cached decode. Independent object animation is
  replaced by composition movement; reduced motion retains the still image.

- Current visual correction: owner rejected the claimed mockup match in
  `fb93168`. The renderer now uses an occluding height field, slope lighting,
  and terrain-following survey routes. The previous match claim is superseded;
  visual fidelity remains subject to review, especially texture and atmosphere.

- Active skill: `hdae-development`
- Skill path: `.agents/skills/hdae-development/SKILL.md`
- Reload after context shift: required
- Active gate: [6.57 Secure playful
  screensavers](gates-todo/6.57-secure-playful-screensavers/GATE.md), aligned
  and stopped at the required project-owner visual and interaction checkpoint
- Branch: `hdae/6.57-secure-screensavers` from merged `main` `72a64cd`
- Scope: three original compositor-owned screensavers; persisted idle-start and
  post-screensaver lock delays; immediate manual lock; same-user PAM/OLM unlock;
  root restrict-only timing and selection policy; reduced motion; fail-closed
  recovery; damage-driven performance; native Settings; and Rocky evidence.
- Gate 6.57 technical checkpoint: commits through `75d9d4d` implement Ember
  Field, Orbit Garden, Outpost Drift, native Screen Lock settings, exact lock
  timing, first-wake consumption, current-user OLM/PAM unlock, restrict-only
  root policy with saved-choice restoration, and reduced motion. Rocky passed
  compositor 115/115 and strict Clippy; host Shell 48/48, platform 23/23, OLM
  21/21, Greeter 4/4, architecture 6/6, formatting, and the QEMU harness passed.
  Live performance left pre-idle and reduced-motion frame counters unchanged;
  animated scenes stayed under the 20 Hz cap. The retained VM is running the
  exact branch build. Next action is owner acceptance or revision of the three
  scenes, Settings, wake, and lock/unlock journey.
- Owner-directed follow-up moves the session-wide Screen Lock controls out of
  Workspace Settings and into Overview System Settings. The first deployed
  subpage revealed a Cairo `NonExclusive` ownership error that exited the
  compositor; the render path now releases its drawing context before reading
  the surface. Rocky compositor tests pass 116/116 with a direct subpage-render
  regression, Shell passes 48/48, and strict Clippy passes for both crates. The
  corrected release build is deployed in the retained VM for owner review.
- The next owner review rejected implicit click-to-cycle rows. Screen Lock now
  uses a visual current-scene card, explicit timing controls, a three-tile
  chooser, policy-disabled presentation, and an animated full-screen Preview
  that ignores its launch release and consumes the next input. Rocky compositor
  tests pass 117/117 with strict Clippy; the revised release build is deployed
  for visual review.
- Rapid pointer motion during Workspace-to-Overview zoom no longer applies the
  final Overview hover geometry over an in-flight card. Hover is cleared for
  the transition and resolved from the current pointer only after the zoom
  settles. Rocky compositor tests pass 118/118 with strict Clippy, and the
  corrected release build is deployed for owner visual review.
- The owner-directed Outpost revision now uses the original stylized frontier
  scene rather than polished landscape artwork. Three quiet compositions cycle
  through building, campfire, drone-piloting, repair, patrol, and rest
  vignettes, with at most one rover, drone, or shuttle event at a time. Rocky
  compositor tests pass 119/119 and strict Clippy passes. Commit `fa9de5a` is
  deployed in the authenticated review VM; retained captures are
  `/private/tmp/outpost-episode-1.png`, `/private/tmp/outpost-episode-2.png`,
  and `/private/tmp/outpost-episode-3.png`. Gate 6.57 remains at owner visual
  acceptance.
- Owner review found that the post-screensaver lock deadline exposed the lock
  UI without wake input. Commit `7cc20ee` now leaves the screensaver visible
  after authentication becomes required and reveals the greeter only after
  consuming wake input. Rocky compositor tests pass 119/119 and strict Clippy
  passes. A live five-second-delay journey showed no greeter after the
  threshold, then started the greeter only on an injected wake key. The fixed
  release build is deployed; Gate 6.57 remains at owner acceptance.
- Owner direction replaced the flat Outpost draft with a compositor-native 2.5D
  diorama. Commit `de5819f` adds four continuously interpolated camera shots,
  depth-based terrain and settlement parallax, richer frontier structures,
  atmospheric haze, and the existing sparse worker routines. Rocky compositor
  tests pass 119/119 and strict Clippy passes. The exact build is deployed;
  retained review frames are `/private/tmp/outpost-25d-final-wide.png`,
  `/private/tmp/outpost-25d-final-close.png`, and
  `/private/tmp/outpost-25d-final-opposite.png`. Gate 6.57 remains at owner
  visual acceptance.
- Owner review rejected the 2.5D diorama and selected a modern abstract Outpost
  direction. Commit `90516d9` now renders continuously moving topographic
  contours, survey routes, orbital arcs, migrating beacons, and sparse
  particles entirely through CPU-backed compositor Cairo primitives. The saved
  `outpost-drift` identifier remains compatible. Rocky compositor tests pass
  119/119 and strict Clippy passes; two live frames four seconds apart have
  distinct hashes and are retained at
  `/private/tmp/outpost-abstract-live-a.png` and
  `/private/tmp/outpost-abstract-live-b.png`. The fresh Rocky review VM remains
  open for owner visual acceptance.
- Owner review rejected that sparse abstract pass as unlike the approved
  mockup. Commit `fb93168` now matches the reference composition with layered
  topographic terrain, localized contour nests, illuminated ridge lines, four
  fixed beacons, animated dotted survey routes, crossing orbital arcs, a
  crescent planet, moon, and sparse field markers while retaining the single
  compositor-owned CPU renderer. Rocky compositor tests pass 119/119, strict
  Clippy passes, architecture passes 6/6, and the QEMU harness contract passes.
  Live frames four seconds apart differ and are retained at
  `/private/tmp/outpost-abstract-mockup-match-a.png` and
  `/private/tmp/outpost-abstract-mockup-match-b.png`. The exact build is running
  in the retained Rocky review VM for owner visual acceptance.
- Owner-approved scenery backgrounds Frontier Signal, Canyon Relay, and
  Moonlit Homestead are installed and selectable. New profiles and newly
  created Workspaces now select only from this scenery pool, preferring an
  unused scene before reuse; existing saved choices and the manually selectable
  abstract catalog remain intact. Host passed tokens 29/29 and Shell 48/48;
  Rocky passed tokens 29/29, compositor 118/118, strict Clippy, and installed
  asset checks. Commit `ff6b269` is deployed. Three additional generated scenes
  remain preview-only pending owner approval.
- Owner review approved every preview and requested a broader future-frontier
  scenery set. Commit `9be895f` adds Dustline Depot, Stormwatch Mesa,
  Frostline Station, Icebound Beacon, Orbital Frontier, Red Planet Relay,
  Storm Coast Array, and Violet Solar Ranch. The Workspace chooser and fresh
  Workspace pool now contain only the eleven scenery backgrounds; abstract
  artwork remains valid for OLM, Overview, and existing saved selections but
  is absent from the Workspace chooser. Host tokens passed 29/29 and Shell
  48/48 with strict Clippy. A fresh Rocky review VM passed tokens 29/29, Shell
  48/48, compositor 118/118, strict Clippy for all three affected crates, and
  exact installed-asset checks. The authenticated VM is retained for owner
  review and removal decisions.
- Owner review then requested stronger compositional variety while retaining
  every frontier scene in automatic selection. Commit `bcbaff3` adds Copperline
  Convoy, Horizon Beacon, Basin Grid, Last Light Porch, Skybridge Crossing, and
  Nomad Trail, varying the subject from a moving convoy and distant horizon to
  an aerial settlement, interior viewpoint, canyon crossing, and snow caravan.
  All seventeen scenery backgrounds are selectable and default-eligible; fresh
  Workspaces still prefer an unused scene before reuse, while the abstract
  catalog remains excluded from automatic Workspace selection. Rocky passed
  tokens 29/29, Shell 48/48, compositor 118/118, and strict Clippy for all
  three crates. Exact guest checks found all 27 installed PNG assets, including
  the six new scenes. The rebuilt authenticated review VM is running.
- Last evidence: Gate 6.56 technical work is complete through `f33b1c7` on the
  branch based on merged `main` `6c61e3f`. Host Shell 46/46, OLM 21/21, tokens
  28/28, Greeter 4/4, strict Clippy, architecture 6/6, and the QEMU harness
  passed. Rocky compositor 104/104, Shell 46/46, OLM 25 library plus 2 Linux
  main tests, tokens 28/28, Greeter 4/4, strict Clippy, the exact
  ten-background install count, and the
  authenticated login-background update/lock/unlock journey passed. The final
  Shell build is deployed in the retained VM; the journey confirmed
  `root:root:644`, `xdm_var_lib_t`, update and denial audit records, and saved
  user-background restoration after unlock. Retained images are
  `/private/tmp/outpost-appearance-fixed.png` and
  `/private/tmp/outpost-desktop.png`. Foundation verification is blocked only
  by the pre-existing unrelated Gate 5.6 record lacking a `## Source` section.
- Owner review reopened Gate 6.56 on 2026-12-21 with four bounded corrections:
  compact/nested Workspace background selection; Overview-owned background and
  optional OLM handoff; distinct random per-Workspace artwork with random reuse
  after exhaustion; and a normal-greeter settings gear whose
  presentation/accessibility changes persist only after authentication. Root
  security policy remains unavailable and session lock remains current-user
  reauthentication with accessibility-only controls.
- Revised evidence: the compact Workspace and Overview thumbnail pages each
  expose a native file chooser backed by the bounded managed-image importer.
  Per-Workspace random unused artwork, authenticated Overview-to-login handoff,
  and the bounded normal-greeter presentation gear are deployed in the retained
  VM. Successful authentication persisted root-owned presentation choices;
  failed authentication left the presentation file unchanged. Retained login
  settings evidence is `/private/tmp/outpost-olm-settings-final2.png`.
- Owner follow-up selected Ember Reach as the factory login artwork and exposed
  a default root-enabled Host Access Workspace `EPERM`. Commits `80dc7a0`,
  `acadf38`, and `f33b1c7` set the default and repair the existing launcher's
  capability-closing authority without adding another setuid executable. Rocky
  passed Workspace 33 library, 17 supervisor, and 1 compatibility test; OLM 25
  library plus 3 Linux main tests; Greeter 4/4; and strict Clippy. A live
  all-default creation started Workspace 2 successfully. Its supervisor
  bounding mask excludes `CAP_SETPCAP` and all forbidden root capabilities.
  Retained evidence is `/private/tmp/outpost-workspace-created.png`.
- The owner's 10:19 screenshot showed the prior inline Workspace-background
  catalog; the corrected Shell processes began at 10:26. Direct live VM review
  now confirms one compact selected-background row on Appearance, a separate
  thumbnail page, and the personal-image chooser on that page. Retained frames
  are `/private/tmp/outpost-appearance-compact.png`,
  `/private/tmp/outpost-background-picker.png`, and
  `/private/tmp/outpost-background-picker-import.png`. Shell passed 47/47 and
  strict Clippy with a structural regression check for the nested workflow.
- The next visual review found retained scroll position, a weak text-only back
  action, and full-width background bars. Commit `91d8196` resets the detail
  viewport on every Settings transition, adds an arrow-backed Appearance
  control, and renders the catalog as a homogeneous two-to-three-column tile
  grid. Host and Rocky passed Shell 47/47, tokens 28/28, and strict Clippy.
  Retained frames are `/private/tmp/outpost-background-grid.png` and
  `/private/tmp/outpost-appearance-reset.png`.
- A second owner review showed that the reset still ran before GTK changed the
  active page, allowing the old catalog offset to be restored. Commit `ac2065e`
  now switches pages first and repeats the top reset after the next UI layout
  cycle. Host and Rocky each passed Shell 47/47 and strict Clippy. The live Back
  journey returns to the Appearance heading and topmost controls; retained
  evidence is `/private/tmp/outpost-appearance-scroll-fixed.png`.
- The next live review identified the underlying all-pages defect: the shared
  Settings Stack was vertically homogeneous, so every page inherited the
  background catalog's height and could scroll into artificial blank space.
  Commit `7af9cbc` sizes the Stack to only its visible page. Host and Rocky
  passed Shell 48/48 and strict Clippy. An excessive wheel probe stops exactly
  at Appearance's final Desktop zoom row, while the shorter Audio page exposes
  no scrollbar. Evidence is `/private/tmp/outpost-settings-height-fixed.png`
  and `/private/tmp/outpost-settings-audio-height.png`.
- The final owner-directed Gate 6.56 revision is implemented through commit
  `49ce14a`. Fresh profiles coordinate Ember Reach for OLM and Overview while
  assigning the first Workspace through persisted unused-first random
  selection. Workspace backgrounds now derive shared dark surface tokens for
  compositor, Shell, and generated per-Workspace GTK themes. Overview owns
  power/session actions; the 52-pixel Workspace rail ends with status and the
  clock instead of power. Host tokens 29/29, Shell 48/48, Workspace library
  27/27, strict Clippy, architecture 6/6, formatting, and the QEMU contract
  passed. Rocky compositor 106/106, Shell 48/48, tokens 29/29, Workspace 33
  library plus 17 supervisor and 1 compatibility tests, and strict Clippy
  passed. The running release binaries match the deployment. Retained visual
  evidence is `/private/tmp/outpost-gate-656-final.png`,
  `/private/tmp/outpost-gate-656-overview.png`,
  `/private/tmp/outpost-gate-656-workspace.png`, and
  `/private/tmp/outpost-gate-656-workspace2.png`.
- Owner review requested one further rail reduction. Commit `33ae1df` reduces
  the rail from 56 to 52 pixels and its compact status tray from 44 to 40
  pixels while preserving 44-pixel primary targets and all icon sizes. Host
  tokens 29/29, Shell 48/48, strict Clippy, architecture 6/6, and the QEMU
  harness contract passed. A clean Rocky VM deployed the release build and
  passed tokens 29/29, Shell 48/48, compositor 106/106, and strict Clippy for
  all three affected crates.
- Owner review then approved one final Gate 6.56 refinement: keep brighter
  bundled backgrounds manually selectable but exclude them from automatic
  Workspace assignment; derive Workspace accent and focus borders from the
  selected background; and replace the boxed four-icon status tray with
  slightly smaller glyphs while preserving its hit targets. Commit `c43e62c`
  implements the contract: Moonstone Drift and Tidal Glass remain manually
  selectable but are excluded from the six-image automatic pool; Workspace
  accent, focus, inactive border, and snap-preview colors derive from the
  background sample; and the four 12-pixel status glyphs use the muted rail
  color while retaining 28-pixel hit targets without a shared box.
- Final refinement evidence: host passed tokens 29/29, Shell 48/48, Workspace
  library 27/27, strict Clippy for portable affected crates, formatting,
  architecture 6/6, and the QEMU harness contract. Rocky passed tokens 29/29,
  Shell 48/48, compositor 106/106, Workspace library 33/33, and strict Clippy
  for all four affected crates. Installed compositor and Shell binaries match
  the release build. Live evidence is retained at
  `/private/tmp/outpost-gate656-workspace-final.png`.
- Owner follow-up commits `53596f5` and `98995a4` apply the muted rail color
  and reduce the four glyphs to 12 pixels without changing the 28-pixel targets
  or clock. Host and Rocky each passed tokens 29/29, Shell 48/48, and strict
  Clippy for both affected crates; architecture 6/6 and the QEMU harness also
  remained green. The exact branch build is deployed, with retained evidence
  at `/private/tmp/outpost-status-12px.png`.
- Last evidence: Gate 6.55 implementation and deterministic verification are
  complete on 2026-12-21. Rocky Workspace passed 33 library, 17 supervisor,
  and 1 Ptyxis compatibility tests; the compositor passed 103 tests; strict
  Clippy, architecture 6/6, and the QEMU harness contract passed. Live hostile
  probes denied privilege, device, media, persistence, package, service,
  system, D-Bus, and compositor-control bypasses at their enforcement boundary.
  Exact-head targeted, full-MLS, `stig`, and `stig_gui` matrices passed with
  retained evidence at `20261221T143102Z-targeted`, `20261221T143404Z-mls`,
  `20261221T143949Z-stig`, and `20261221T144708Z-stig_gui` under
  `.cache/outpost-qemu/security-evidence/`. The project owner accepted Gate
  6.55 by merging PR #19 and directing Gate 6.56 to begin; its record is now
  closed under `gates-done/`.
- Last evidence: the final targeted, full-MLS, RHEL 10 `stig`, and `stig_gui`
  disposable matrices passed on 2026-12-20. Targeted evidence is retained at
  `.cache/outpost-qemu/security-evidence/20261220-targeted-exact-head`; full MLS
  at `20261220-mls-signull-final`; STIG at
  `20261220-stig-graphical-boot`; and STIG with GUI at
  `20261220-stig-gui-final`. Normal login, Workspace, logout, greeter recovery,
  forced-child recovery, denial, and reboot probes passed. A clean Rocky
  branch-head regression passed the production setuid Workspace namespace
  probe, architecture 6/6, compositor 100/100, Shell 41/41, OLM 18/18,
  Greeter 3/3, formatting, and strict Clippy. Gate 6.5 is now stopped at its
  required human checkpoint; it has not been closed or published.
- Current-main integration: merged `origin/main` `04684fe` (PR #17), adding
  Solitaire and the merged game/statistics fixes. Post-merge host verification
  passed Solitaire 44/44 with one timing probe ignored, Minesweeper 18/18,
  Shell 44/44, OLM 14/14, Greeter 3/3, architecture 6/6, strict Clippy,
  formatting, and the QEMU harness contract. Pinball passed 49 tests with two
  probes ignored, but `open_bank_feeds_the_side_bat_and_returns_to_the_inlane`
  reproducibly failed its `8 playable feeds` assertion. The merged Pinball
  tree has no difference from `origin/main`; this upstream-main regression was
  recorded without expanding Gate 6.5 into game-physics work.
- Prior evidence: correction `b65efaa` restored the proven PAM/logind handoff
  order and added coordinated dark-teal greeter and desktop transition covers
  plus deterministic Escape cancellation. Host OLM 11/11 and Greeter 2/2,
  Rocky OLM 14/14, Greeter 2/2, compositor 99/99, strict Clippy, formatting,
  and direct 100 ms transition capture passed. The capture shows no console,
  stale greeter, competing session, or unrelated desktop; DRM ownership
  transfer contributes one brief unscanned black frame between matching covers.
  Follow-up commits through `b5dbcae` remove Workspace descendants after normal
  compositor exit and OLM crash restart. Final host and Rocky regression,
  strict Clippy, direct typed login, Escape, normal-exit, SIGKILL recovery, and
  sole-service/process/log probes passed.
- Visual correction `5cd54c7` replaced the rejected card-era greeter with the
  approved full-wallpaper, unboxed, two-column Horizon composition. Host and
  Rocky Greeter 3/3, strict Clippy, formatting, QEMU harness contract, locked
  Rocky release build, deployment, and OLM restart passed. The final 1280x800
  capture `/private/tmp/olm-horizon-5cd54c7.png` has SHA-256
  `d3aba88a2ca8f1fa6ccff3cddd7f5c141872657b402e97532262d952aef9b448` and
  closely aligns with the scaled approved reference: mark within 3 pixels,
  form within 1 pixel horizontally, title within 3 pixels vertically.
- Post-visual Rocky completion audit passed OLM 15, Greeter 3, compositor 99,
  Shell 41, Workspace 46, tokens 23, architecture 6, strict Clippy, formatting,
  and deployment contracts. Fresh credentials typed through the live GTK
  greeter created the PAM/logind-owned UID 1000 session on seat0/tty1; ending
  it returned to a cleared UID 988 greeter with OLM active and zero restarts.
  The sole-service, persistent-journal, trusted-session, and secret-free-log
  probes passed.
- Owner refinement `0c97e25` removed the focused-entry amber glow while
  retaining the thin underline and changed the coordinated handoff to a 600 ms
  eased fade on both sides of the shared `#071315` handoff color. Host Greeter
  3/3 and OLM 11/11 passed with strict Clippy and formatting. Rocky Greeter 3/3,
  OLM 15/15, compositor 99/99, strict Clippy, and release builds passed. The
  live focus capture is `/private/tmp/olm-focus-no-glow.png`; the 80 ms handoff
  sequence is `/private/tmp/olm-transition.bcTuPG/`. One unscanned black frame
  remains at the kernel DRM ownership boundary, with no console, stale greeter,
  competing session, or unrelated desktop.
- Test-VM correction `8376a88` sets the reproducible base image and OLM probe
  to the requested `outpost` / `outpost` login. The QEMU harness contract and a
  direct live GTK greeter login passed; logout returned to the retained greeter
  with zero OLM restarts.
- Alignment: project owner accepted Gate 6.97 and authorized Gate 6.5 end to end
  on a dedicated stacked branch, covering targeted, full MLS, RHEL 10 `stig`,
  and `stig_gui`, with a final live human checkpoint.
- Owner review on 2026-12-20 rejected visual equivalence. The authoritative
  target is `design/mockups/outpost-login-horizon-approved.png`, including its
  full wallpaper, unboxed form, outlined four-square mark, top-right clock/date,
  bottom status/actions, typography, spacing, controls, and two-column balance.
- Accepted Gate 6.97: moved to `gates-done/` after explicit owner acceptance on
  2026-12-20. Publication remains separately unauthorized.
- Retained review VM: Gate 6.55 binaries through `f0c877d` are deployed with an
  authenticated OLM desktop session running, one active OLM service, and the
  targeted policy enforcing. Commit `5635dab` changes only the host QEMU
  verification path. The retained VM must not be used for destructive STIG
  remediation.
- Targeted baseline on disposable port 2223 now proves the minimum design:
  distro-owned `xdm_t` confines OLM and its greeter; the standard password
  helper requires `CAP_DAC_READ_SEARCH` for mode-000 shadow; and final
  `pam_selinux open env_params` transitions the desktop and broker to the
  administrator-mapped user context without custom allow rules or AVCs.
- Trusted optional role, level, and current-range configuration is now bounded
  to a root-owned immutable file, validated without shell/path input, and
  forwarded only through PAM's documented SELinux environment. Disposable
  tests proved an unavailable role starts no desktop and malformed syntax
  prevents OLM startup; stale login sockets are removed before validation.
- Gate 6.57 model checkpoint: machine policy version 3 adds restrict-only
  screensaver allowlists, mandatory locking, and maximum idle/lock timing while
  preserving version 1 and 2 compatibility. Persisted preferences and a pure
  monotonic controller cover exact immediate, delayed, never, wake-consume,
  manual-lock, and unlock behavior. Platform tests passed 23/23 with strict
  Clippy; the macOS host cannot link the Linux-only compositor because libudev
  and libseat are intentionally absent.
- Exact next action: project-owner visual and interaction review. Do not close
  the gate or publish the branch until that checkpoint is accepted explicitly.

## Parallel work note

Gate 5.6 Pinball remains open in its dedicated worktree and branch. Gate 6.97
does not modify that gate or its evidence.

## Previous checkpoint record

## Previous evidence
- Outcome: fixed-size applications snap position at Workspace edges and corners
  without being expanded, clipped, or assigned false compositor geometry.
- Invariants: native GTK 4; dependency-light; original code and assets; classic
  presets; first-click safety; logic-solvable default; optional Classic Random;
  deterministic tests; no networking, daily board, copied identity, or release.
- Completed: native game/model/generators, persistence and best times, compact
  preset-specific UI, keyboard/mouse interaction, original assets, application
  discovery, Workspace launch, build, deployment, and regression integration.
  Surrounding game typography and controls are now larger without changing the
  compact cells, and Applications reloads installed Outpost desktop metadata on
  every panel opening without requiring a Shell restart.
- Last evidence: host Minesweeper 14 tests, strict Clippy, architecture 6, and
  QEMU checks passed. After merging current `origin/main`, the final
  `make minesweeper-check architecture-check` rerun passed 14 Minesweeper tests,
  formatting and strict Clippy, plus 6 architecture tests. The exact PR branch
  was redeployed successfully to Rocky. A stale cross-branch Cargo artifact was
  then found to omit Minesweeper from the running Applications catalog despite
  correct installed data. The QEMU copy path now refreshes project-owned inputs;
  the corrective redeploy recompiled the Shell, and the running executable now
  contains Minesweeper and matches the installed binary. Earlier live
  Intermediate-to-Beginner and
  Beginner-to-Expert transitions resized the client and compositor focus border
  together, with a 6-pixel field surround and no retained empty field area.
  The final readability build passed all 14 Minesweeper checks and redeployed to
  Rocky. Dynamic catalog validation passed Shell 41/41, Workspace 28/28 plus
  binary suites, compositor 94/94, and strict Clippy; installing and removing a
  temporary desktop entry kept the running Shell PID unchanged.
- Gate 5.3 outcome: project owner accepted Minesweeper on 2026-12-17; pull request
  #14 merged into `main` as `239ee69`.
- Gate 5.4 evidence: exact-size windows now use position-only edge/corner snap
  geometry and remain in normal XDG state; resizable snapping is unchanged.
  Rocky compositor tests passed 97/97 and strict Clippy passed with `-D warnings`.
  Architecture 6/6 and the host QEMU contract passed. The exact branch was
  redeployed without warnings, and a live Minesweeper top-left drag retained its
  compact client and focus-border geometry with no blank tile or clipping.

## Current evidence

- Preserved the QEMU audio and linked checkout fixes separately in e06e0de.
- Native GTK and Rapier ramp demo deployed to Rocky Workspace 1.
  Six Pinball tests passed on host and guest. Audio reached guest playback.
- Frontier review build `6fc5686` supersedes the ramp experiment. Native
  Rocky deployment and process comparison succeeded on Workspace 1.
  The host and guest passed the 19-test Pinball suite. Architecture,
  Clippy, formatting and QEMU harness checks passed. The extended host
  sweep exercised 9,709 launch and flip timings.
- [Gate 5.6 evidence](gates-todo/5.6-pinball-3d/GATE.md) records the
  physical routes, cabinet comparison, controls and remaining limits.
- Next action is owner playtesting of visual fidelity, ball control,
  difficulty and audio. Gate 5.6 remains open.

### Oil Strike revision

Gate 5.6 remains open for owner review. The silver ramp, low sweeping
turret, mine lift, right blade, relays and updated cabinet are deployed in
the running Rocky guest. Host and guest passed 25 tests. Current fixtures
and limitations are at the end of the Gate 5.6 record.

### Frontier density revision

The previous presentation was rejected. The new curved ramp, full enamel
print, detailed hardware and Dead Center sequence are installed in Rocky
Workspace 1. Host and Rocky passed 27 tests. Gate 5.6 awaits owner review.

Gate 5.6 remains in owner review after the smaller hardware and High Mesa
revision. Rocky runs the new build. All 31 tests passed on host and guest.
The gate records the 390-shot comparison and current replay timings.

### Previous mechanical build
The owner approved the concept with a narrow score header. The current
[gate evidence](gates-todo/5.6-pinball-3d/GATE.md) supersedes older timings
and the console. Build 1a87a2e is running in Rocky Workspace 1. The 37
release tests passed on host and guest. The lead-ball stress matrix passed.
Next action is owner playtest and feedback. No gate closure or push.


### Revised mechanical cabinet

The owner rejected the prior visual match. Build 236ba2d now runs in
Rocky Workspace 1. The [gate record](gates-todo/5.6-pinball-3d/GATE.md)
includes the updated frames, tests and remaining visual differences.
Next step is owner comparison and playtest. Gate 5.6 remains open.

## Solar activity follow-up
- Owner requests visible solar eruptions and a more realistic close surface. Add
  restrained, anchored prominence loops with gradual motion and fine cellular
  convection over the photographic map. Preserve bounded CPU rendering, surface
  occlusion, and the grazing view. Verify deterministic animation and inspect
  native frames before installing. Gate remains open for owner review.

## Giant-planet flybys
- Owner requests Jupiter below the camera during a horizon flyby, and a close
  Saturn ring pass. Add a gently blended Jupiter horizon segment, retaining later
  Sun/moon context. Keep Saturn at 40,000 km surface altitude while passing
  4,000 km above/below its tilted ring plane, on the arrival side. Do not cross
  dense bands. Verify clearance, smooth route joins and native framing; deploy
  retained Rocky for visual review. Gate 6.57 remains open.

## Illuminated views and brief Sun context
- Owner prefers the illuminated hemisphere for viewing, with a passing Sun
  glimpse rather than a held dark-side composition. Place solar-context viewing
  positions on the lit side of the terminator and use a smoothly peaked camera
  pan without a dwell. Preserve Sun/companion visibility. Transport the finale
  camera basis explicitly so changed arrival bearings cannot cause a pole flip.
  Validate day-side geometry and continuous orientation across dated tours.
