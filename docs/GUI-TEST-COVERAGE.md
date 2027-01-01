# Desktop regression coverage

`make test-e2e-harness` checks the runner, discovery, selectors and failure guards.
`make test-e2e-headless` runs real OLM/PAM/logind and Workspace journeys directly
on an explicitly provisioned disposable Linux machine, using Outpost memory
output and normal input handlers. No QEMU or SSH is used by this driver.
`OUTPOST_QEMU_NATIVE_TESTS=1 make qemu-session-test` remains optional Rocky RPM,
SELinux and VM-display qualification. Both drivers discover the same feature and regression modules.
The native component suite is a separate Actions job; it remains distinguishable
from actual desktop input coverage.

The Actions workflow runs on every pull request and every push to `main`, with
no path filters. PR runs test GitHub's merge checkout. Reports, screenshots,
source identity and failure journals are retained for 14 days. It does not
publish, deploy, merge, or change branch protection. A workflow only becomes
active after it is published in GitHub; local validation is recorded separately.

| User surface | Automated coverage |
| --- | --- |
| Sign in/out | Real wrong/correct password, consecutive sessions, descendant cleanup |
| Lock/unlock | Real wrong/correct password, same session retained, usable desktop afterward |
| Documents | Real Editor launch, typing, clipboard copy/paste, save dialog, close/reopen, exact file contents; cross-client Editor-to-Ptyxis clipboard and highlighted-text middle-click paste, with distinct selections and exact file verification |
| Workspaces | Real host/ephemeral/sandbox creation, app ownership, switching, close/cleanup, cancel and invalid-share recovery |
| Workspace volumes | Real Ephemeral/Sandboxed RO and RW shares; Terminal-launched probe reads, denies RO writes, persists RW writes and checks namespace ownership |
| Workspace capabilities | Real enabled/root-blocked controls; account/configuration/package write denial, camera/audio/USB exposure, document FUSE mount and network connection denial |
| Creation failure | Valid share with an impossible destination fails during setup; visible error, process/mount cleanup and corrected retry |
| Startup error delivery | Native launcher regression checks readiness remains open while the error is written and closes afterward; catches EOF-before-diagnostic races without sleeps |
| Crash recovery | Owned OLM worker killed deliberately; greeter returns; subsequent login/logout |
| Window management | Compositor/core model tests: focus, tiling/floating, fullscreen, minimize, placement and modal/input routing; real app close |
| Application launcher | Real search/nonmatch filtering and keyboard launch; native GTK grid sizing, favorites default, search, star/remove controls, managed-app restrictions |
| Discover | Native GTK category expansion, full catalog search, asynchronous response ordering and navigation |
| Software changes | Offline real libflatpak fixture: declined consent leaves app absent; install/list/update/remove and commit identity |
| Files | Real directory navigation and file listing, plus native GTK sorting, selection/scroll restoration and platform file-operation tests |
| Settings | Real appearance change and persistence across logout/login; native GTK save/rejected save, page restoration, backgrounds, shortcuts, audio refresh and policy values |
| Configuration CLI | Real OLM session: live CLI updates, root override, locked-write rejection, malformed reload retention and removal restoring the personal choice; native GTK managed rows and actual file-permission rejection; CLI flag rejection, root-only `--override`, `overrides.toml` ownership/mode, read-only value help, invalid-write preservation and sibling override retention |
| Wi-Fi | Native GTK scan/list/connect/error journey against a deterministic service fixture |
| Accessibility/layout | Native GTK compact, standard and HiDPI layouts; display-layout keep/revert; platform zoom/shortcut/policy tests |
| Notifications, clipboard, search, power | All platform, shell and compositor default unit tests, plus real clipboard and Workspace-search journeys; native battery/volume indicators and running-window controls |
| Bundled games | All Minesweeper, Solitaire and Pinball default Rust tests |
| Login presentation | Isolated native greeter startup, feedback geometry and login-settings tests |

Component tests drive native widgets and deterministic services. They do **not**
substitute for real compositor input or prove hardware behavior. Physical Wi-Fi
association, printers, Bluetooth devices, GPU/monitor combinations, suspend/resume,
and battery behavior require hardware qualification. The full-system fixture is
1280×800 at 100% zoom; the component scale matrix is broader.

## Adding a feature or regression

Add a small `tests/gui/features/<feature>.py` or
`tests/gui/regressions/<issue>.py` module with `BACKEND = "system-session"` and
`test_<behavior>(desktop, report)` functions. Discovery includes matching modules
automatically. Use the desktop adapter's real input for user actions and read-only AT-SPI/system state
for assertions. Fixture preparation and deliberate fault injection must be
explicit. Keep each test independently login/logout bounded; never pass by
catching assertion failures. Use `--list` and `--case module::test_name` for local
iteration. See [the runner guide](../tools/gui/README.md).

Add model tests near the owning Rust module. Every production crate and bundled
application manifest is picked up by `tools/test-native-suite.sh`. GTK tests are
explicitly listed in `tools/test-settings-ui.sh` or `tools/test-login-splash.sh` so
hardware-dependent ignored tests cannot accidentally run against a real desktop.
Keep the table above accurate: a named surface is not a claim that every possible
interaction has been exhaustively tested.

## Workspace fixtures and failure boundaries

Workspace probes run as the ordinary user by typing a command in the GUI-launched
Terminal. Read-only host observation checks their JSON via the same Workspace's
Editor process root and verifies matching mount, PID and network namespaces.
No `nsenter` or launch-control socket substitutes for application input.

Fixtures are unique temporary directories and harmless null device nodes in the
owned disposable Linux environment. A fixture TCP listener proves connection success/denial;
this is not an Internet availability test. Permission probes open system files
without truncating or writing them, including through allowed sudo. Restricted
system-bus cases also verify that applications cannot connect to either upstream
socket path. Device tests prove exposure rules, not physical hardware operation.

The GUI suite has a 30-minute overall deadline plus bounded individual waits.
CI discovers new feature/regression modules automatically, including failures.
