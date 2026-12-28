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

### Changed

- From upstream: unpairing in the TUI now asks for confirmation. The CLI still
  requires `--yes`.
- From upstream: new scanning layout and help-line breakpoint.

### Security

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, -0659).
