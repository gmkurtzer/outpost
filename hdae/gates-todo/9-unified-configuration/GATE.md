# Unified typed TOML configuration

## Source and authorization
Owner's configuration discussion following PR #97. Owner approved nested TOML,
per-leaf system overrides, creation of this gate and autonomous implementation
while AFK. This supersedes the earlier zoom exemption and the proposed separate
administrator-default/lock sections. PR #97 supplies reviewed enforcement and
managed-control presentation ideas; its two-key wire format is not adopted.

## Goal and scope
One typed registry and CLI for Outpost-owned desktop preferences and Workspace
policy. `/etc/outpost/config.toml` values are enforced, user values live in
`$XDG_CONFIG_HOME/outpost/config.toml` (normally `~/.config/outpost/config.toml`).
Precedence: system leaf, user leaf, built-in default. Parent table presence does
not lock omitted leaves. Use existing GTK widgets and enforcement services.
External service-owned data (NetworkManager secrets, PAM credentials, printer
queues, Flatpak installations) stays with those services; configuration policy
must not create a second store for that data. Runtime inventories are not settings.

## Acceptance criteria and verification plan
- A1: nested, versioned TOML; typed values, unknown-key rejection and independent
  leaf precedence. Platform configuration unit/CLI tests, malformed fixtures.
- A2: CLI list/get/set/unset/validate/migrate; root requires explicit --system;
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
- [x] Owner alignment; inspect related open PRs (#97 relevant; #92/#94/#98/#99 unrelated).

## Remaining work
- [x] Initial typed registry, atomic store, CLI and leaf precedence tests.
- [ ] A1-A6 integration and full verification.
- [ ] Final human review of runnable behavior.

## Delivery and review
Branch: `hdae/unified-configuration`, base main. Dedicated PR referencing #97;
no merge or closure of contributor PRs. Signed-off coherent commits.
Owner authorized autonomous build/test iteration, not automatic gate closure.
Keep gate open for final human review. Runtime test VM only; no laptop deployment.

## Evidence and recovery
Platform tests: 44 library, 3 extension CLI and 1 configuration CLI test pass;
strict all-target Clippy passes on macOS. Initial compositor and shell checks
pass on isolated Rocky VM port 2223. GTK behavior, migration completeness and
reload regression tests remain in progress; gate is partial. Active skill: hdae-development via
`.agents/skills/hdae-development/SKILL.md`; reload after context shift required.
Next action: implement typed store and CLI, then integrate existing owners.
