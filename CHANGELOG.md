<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Changelog

Changes in the Spacecraft Software fork of `bluetui`. Upstream's own release
notes are in `Release.md`.

## Unreleased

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
- `x-error-codes` and `x-diagnostic-codes` in `schema`.

### Changed

- From upstream: unpairing in the TUI now asks for confirmation. The CLI still
  requires `--yes`.
- From upstream: new scanning layout and help-line breakpoint.
- The default colors are now Steelbore Modern instead of Steelbore Classic. In
  the `[theme]` section, `info` is now called `structure` and `background =
  "navy"` is now `"theme"`; the old names still work.
- On a terminal, commands print tables instead of JSON, and completed write
  commands print an `[OK]` line. Piped and agent output is still JSON.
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

### Removed

- The `FEATURE_UNAVAILABLE` error code; every format now works.

### Fixed

- Crashes in the TUI when an adapter is unplugged, when the list of discovered
  devices shrinks, or when a pairing request arrives during shutdown.
- The terminal is restored after a failed start or a drawing error.
- The selected button in dialogs was hard to read (1.6:1 contrast). Every text
  color now has at least 4.5:1 in every theme.
- Notifications and the rename dialog now use the theme's background.
- One bad line in the favorites file no longer discards the other favorites.

### Security

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, -0659).
