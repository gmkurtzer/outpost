# Unified typed TOML configuration

## Source and authorization
Owner's configuration discussion following PR #97. Owner approved nested TOML,
per-leaf system overrides, creation of this gate and autonomous implementation
while AFK. This supersedes the earlier zoom exemption and the proposed separate
administrator-default/lock sections. PR #97 supplies reviewed enforcement and
managed-control presentation ideas; its two-key wire format is not adopted.

## Goal and scope
One typed registry and CLI for Outpost-owned desktop preferences and Workspace
policy. `/etc/outpost/overrides.toml` values are enforced, user values live in
`$XDG_CONFIG_HOME/outpost/config.toml` (normally `~/.config/outpost/config.toml`).
Precedence: system leaf, user leaf, built-in default. Parent table presence does
not lock omitted leaves. Use existing GTK widgets and enforcement services.
External service-owned data (NetworkManager secrets, PAM credentials, printer
queues, Flatpak installations) stays with those services; configuration policy
must not create a second store for that data. Runtime inventories are not settings.

## Acceptance criteria and verification plan
- A1: nested, versioned TOML; typed values, unknown-key rejection and independent
  leaf precedence. Platform configuration unit/CLI tests, malformed fixtures.
- A2: CLI list/get/set/unset/validate/migrate; root requires explicit --override;
  user cannot change locked values; effective values report sources. CLI tests.
- A3: atomic coordinated persistence; reject unsafe system files; preserve
  personal choices beneath locks and unrelated concurrent changes. Store tests.
- A4: migrate legacy settings without losing Workspace state; existing policy
  stays enforced; invalid reload retains last good state, invalid startup fails.
  Migration fixtures and compositor tests.
- A5: GUI reflects effective values and managed controls; compositor and existing
  Workspace policy reject prohibited requests, including root enablement.
  Native GTK tests, compositor tests and Rocky runtime check.
- A6: package/install CLI, document keys, application timing and migration;
  run relevant native suites and CI, deliver PR with remaining limitations explicit.

## Work and planned commits
1. Gate, schema/store/CLI and deterministic tests.
2. Desktop/Workspace integration, managed GTK presentation and migration.
3. Packaging, documentation, regression evidence and delivery.

## Completed work
- [x] Owner alignment; reviewed related PRs (#97 relevant; #92/#94/#98/#99 unrelated).
- [x] Typed registry, atomic store, explicit personal/system CLI and strict validation.
- [x] Desktop reload, Workspace policy integration, managed GTK presentation.
- [x] Legacy preference/monitor migration retaining Workspace runtime state and personal choices.
- [x] Package the CLI under `/usr/bin/outpost`; document ownership, keys and timing.
- [x] Native permission/GTK test and discoverable real-session CLI regression in existing CI lanes.

## Evidence
- A1–A3: platform tests: 50 library, 3 extension CLI, 1 configuration CLI; passed on
  macOS and Rocky Linux 10 ARM64. Includes malformed/unknown keys, cross-layer
  shortcut conflicts, root denial reaching sealed Workspace policy, independent
  leaves, concurrent atomic writes and preserving choices underneath overrides.
- A4–A5: Rocky compositor 337 passed (15 optional ignored); shell 92 passed
  (47 optional ignored); login-manager 44+7 passed; Workspace 40+1+1+21+2 passed
  (2 optional ignored). Strict all-target Clippy passed for all five affected crates.
- Actual root-owned files: `tools/test-configuration.sh` verifies CLI precedence,
  locked-write denial, unrelated edits, unsafe permissions rejected, restoration
  after override removal and native managed GTK rows. Broader Settings GTK suite passed.
- `features/configuration::test_configuration_reload_and_override`: real OLM login,
  live CLI change, root override, write denial, malformed reload retains prior
  desktop state, removal restores personal choice, logout; passed in 11 seconds.
- Full `tools/gui/build-local-session.sh` release build and staged installation
  passed on isolated Rocky VM port 2223. Installed CLI is `/usr/bin/outpost`.
- `make test-e2e-harness` passed including discovery of the new module.
- The existing appearance-persistence test initially read obsolete preferences.conf;
  updated its assertion to the CLI and reset/migrate the disposable fixture each run.
  Final real-session rerun passed in 19 seconds; the final permissions/native GTK
  rerun also passed.

## CLI usability feedback
Owner verified the VM behavior and requested discoverable values and `--override`
in place of `--system`. `config info KEY` and `config set KEY` without a value
are read-only descriptions; invalid values report accepted input. Root uses
`set --override KEY VALUE` and `unset --override KEY`. Storage and enforcement are unchanged.
This CLI follow-up passed platform tests (50 library, 3 extension and 2 config
CLI tests), strict Clippy and the actual root-permission/native GTK test on Rocky.
Committed locally; not yet redeployed to the demo VM.

## Decisions and limitations
- Incorporated #97's backend enforcement and managed-control goals; did not merge
  its two-key legacy policy format. Posted the integration direction on #97.
- Internal `[state]` retains existing Workspace inventory/isolation/share/window
  records during migration. It is not a public CLI settings namespace.
- External services and login-manager/PAM configuration retain their existing owners.
- Display CLI layout changes take effect at next login; guarded GUI trial remains.
  Already-open Settings controls may need reopening to refresh managed presentation.
- CLI and GUI validation use the same registry; unavailable artwork is rejected by
  the compositor before applying. Runtime settings errors retain the previous model
  and retry. Imported file availability still depends on the target machine.
- Test-only GTK display fixtures are separate from full-session input evidence.
  No physical hardware, screen-reader, RPM upgrade, or hosted Actions pass is claimed.
- Owner subsequently requested demo VM deployment. Installed and verified
  `0.1.0-0.1.git553a7b285126.el10.aarch64` on port 2222; active OLM binary matches
  installed executable, greeter running, personal TOML validates. No laptop deployment.
  Full RPM build/check/payload verification passed after correcting the staging
  fixture to include the CLI (`553a7b2`).

## Remaining work and review
- [x] Final appearance persistence and permission/native GTK reruns passed.
- [ ] Publish branch/PR and observe hosted CI once explicitly authorized.
- [ ] Final owner review of runnable behavior; gate remains open.

## Delivery and recovery
Branch `hdae/unified-configuration`, base `93dc767eae7ef1cd48598a938538fa49122283ec`.
Signed-off commits: `a6811f6` gate, `94e525f` store/CLI, `8c948f1` native integration.
Packaging, tests and evidence are included in the final delivery-artifact commit. Intended dedicated PR
references #97 without closing or merging it. Repository AGENTS.md requires
explicit publication authorization, which this build request did not supply.
Owner authorized autonomous implementation/testing, not automatic gate closure.
Active skill `.agents/skills/hdae-development/SKILL.md`; complete reload and
checkpoint recovery required after context shift. Next action: owner review and explicit authorization to publish the branch/PR.
Implementation and local verification are complete; publication/hosted CI and
human acceptance remain pending, so the gate is not closed.
