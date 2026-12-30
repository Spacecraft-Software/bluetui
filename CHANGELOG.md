<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Changelog

Changes in the Spacecraft Software fork of `bluetui`. Upstream's own release
notes are in `Release.md`.

## 0.9.1 — 2026-12-30

### Changed

- The repository moved to <https://github.com/Spacecraft-Software/bluetui>. The old
  address forwards to it.
- When `TERM` is `dumb`, empty or not set, `bluetui` starts the interactive command
  line, with a warning, and sends no control codes or colors. Without `TERM`, or
  with accessible mode turned off, it used to start the full-screen interface.

### Fixed

- Ending the full-screen interface from outside (`SIGTERM`, `SIGHUP` or `SIGINT`)
  restores the terminal. It used to stay full-screen, with the mouse captured, the
  cursor hidden and typing invisible.
- The full-screen interface starts in a terminal that does not report its cursor
  position, instead of failing after two seconds.

## 0.9.0 — 2026-12-29

Based on upstream v0.8.3.

### Added

- `--ascii` global flag: draw the TUI without Nerd Font icons.
- `--config` as an alias of `--config-path`.
- `--format yaml` and `--format csv`.
- `--version --json`, examples in every `--help`, and an `environment` field in
  `describe` that shows how the invocation was classified.
- 81 themes: every Steelbore palette, light and dark, with high-contrast and
  color vision deficiency variants, plus one without color. Pick one with
  `--theme` or `name` under `[theme]`; otherwise bluetui follows the system theme
  (`SPACECRAFT_THEME` and the `steelbore/theme.toml` files).
- `--interactive` (`-i`): an interactive command line that can do everything the
  full-screen interface can. It was only reachable through accessible mode.
- `device pair` can answer a device that asks for something: with `--pin`,
  `--passkey` or `--yes`, or by asking on a terminal.
- `x-error-codes` and `x-diagnostic-codes` in `schema`.
- Accessible mode, off by default: `--accessible`, `SPACECRAFT_A11Y=1` or
  `enabled = true` under `[accessibility]`. It replaces the full-screen interface
  with a line-by-line one, prints one field per line, and uses a high-contrast
  theme.
- Every key can be changed in the `[keys]` section of the configuration file.
- Packages for Arch Linux, GNU Guix and Nix that build without a network, with
  checksums and a list of the software in the release (SBOM).
- `SECURITY.md`, and `./tools/check.sh`, which runs every check with one command.

### Changed

- From upstream: unpairing in the TUI now asks for confirmation. The CLI still
  requires `--yes`.
- From upstream: new scanning layout and help-line breakpoint.
- The default colors are now Steelbore Modern instead of Steelbore Classic. In
  the `[theme]` section, `info` is now called `structure` and `background =
  "navy"` is now `"theme"`; the old names still work.
- On a terminal, commands print tables instead of JSON, and completed write
  commands print an `[OK]` line. Piped and agent output is still JSON.
- `device pair` also trusts and connects the device, as the TUI does.
  `--pair-only` keeps the old behavior.
- On a terminal, `device unpair` asks instead of failing without `--yes`.
- Usage errors are structured JSON in machine mode, like every other error.
- Messages carry `[ERROR]`, `[WARN]`, `[OK]` or `[INFO]`, and `--quiet` and
  `--verbose` now control which are shown. Using both is an error.
- The `--format explore` fallback warning uses the `diagnostic` envelope instead
  of the old `warning` key.
- Unknown `--fields` names and `schema` commands are errors, not empty results.
- Names with control characters or over 248 bytes are rejected, and
  `adapter scan --duration` accepts 1 to 300 seconds.
- `AI_AGENT` and `AGENT` count when set to any non-empty value, even `0`.
- `--print0` ends every record or document with NUL, in every format.

- `NO_COLOR`, `TERM=dumb` and `GTK_MODULES` with `gail:atk` turn accessible mode
  on. `--no-accessible` or `SPACECRAFT_A11Y=0` keeps the full-screen interface.
- A configuration that gives one key two meanings in the same place is an error.

- Dependencies updated for two soundness advisories (`tokio`, `rustix`) and, in the
  unreleased Beacon, two security advisories (`zbus`, `zvariant`).

### Removed

- The `FEATURE_UNAVAILABLE` error code; every format now works.

### Fixed

- Crashes in the TUI when an adapter is unplugged, when the list of discovered
  devices shrinks, or when a pairing request arrives during shutdown.
- The terminal is restored after a failed start or a drawing error.
- The selected button in dialogs was hard to read (1.6:1 contrast). Every text
  color now has at least 4.5:1 in every theme.
- Notifications and the rename dialog now use the theme's background.
- "No" and "Yes" in dialogs can be chosen with the arrow keys, `h` and `l`, or a
  mouse click. Only `Tab` worked, and its symbol in the help line looked like
  arrows.
- Unpairing removes the device named in the question, even if the list changes
  order while the question is open.
- A failed connection says what is wrong instead of only giving BlueZ's code, and
  errors stay on screen for 8 seconds instead of 2.
- One bad line in the favorites file no longer discards the other favorites.

### Security

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, -0659).
- The pairing question starts on "No", so an `Enter` meant for something else
  cannot accept a device.
- A late answer to a pairing request that had already ended could accept the next
  request. Its dialog also stayed open.
- The help line shows the configured scan key, and `Esc` instead of `Tab` in
  `--ascii` mode.
