---
name: bluetui
description: >-
  Dual-mode CLI + TUI for managing Bluetooth on Linux (BlueZ). With no
  subcommand it launches an interactive terminal UI; with a noun-verb
  subcommand it emits structured, machine-readable output (JSON envelope,
  structured errors, canonical exit codes) for agents and automation.
license: GPL-3.0-only
---

# bluetui

A Spacecraft Software dual-mode Bluetooth manager. Use the noun-verb CLI for
scripting and agents; run it bare in a terminal for the interactive TUI.

## Capability surface

| Command | Purpose |
|---------|---------|
| `bluetui adapter list` | List all Bluetooth adapters (controllers). |
| `bluetui adapter get <name>` | Show one adapter (e.g. `hci0`) with its devices. |
| `bluetui device list [--adapter <name>]` | List devices, optionally scoped to an adapter. |
| `bluetui device get <addr>` | Show one device by address (`AA:BB:CC:DD:EE:FF`). |
| `bluetui adapter power\|pairable\|discoverable <name> <on\|off>` | Toggle adapter state. |
| `bluetui adapter scan <name> [--duration <s>]` | Discover nearby devices for a bounded window. |
| `bluetui device connect\|disconnect <addr>` | Connect or disconnect a device. |
| `bluetui device trust\|untrust <addr>` | Set or clear device trust. |
| `bluetui device pair <addr> [--pin <code>] [--passkey <n>] [--pair-only]` | Pair, then trust and connect. |
| `bluetui device unpair <addr> --yes` | Remove a device. |
| `bluetui device favorite\|unfavorite <addr>` | Toggle the local favorite mark. |
| `bluetui device rename <addr> <alias>` | Set a device alias. |
| `bluetui schema [noun [verb]]` | JSON Schema (Draft 2020-12) of commands and output. |
| `bluetui describe` | Machine-readable capability manifest. |

Write commands honor `--dry-run`. Without a terminal nothing is asked: `device
unpair` needs `--yes`, and if a device asks something while pairing, the command
fails with `CONFIRMATION_REQUIRED` and the `hint` shows the flag. `--yes` accepts a
pairing code without comparing it. `bluetui --interactive` is for people; it needs
a terminal. An MCP server is intentionally out of scope for this project.

## Global flags

`--json` · `--format json|jsonl|yaml|csv|explore` · `--fields a,b` · `--dry-run`
· `--verbose` · `--quiet` · `--no-color` · `--color auto|always|never` · `--theme <name>`
· `--accessible`/`--no-accessible` · `--absolute-time` · `--print0` · `--yes`/`--force` · `--config-path <path>` · `--ascii`

## Conventions

- stdout is data only; diagnostics and errors go to stderr.
- JSON envelope: `{ "metadata": {...}, "data": ... }`; ISO 8601 UTC (`Z`) timestamps.
- Errors: single-line `{"error": {code, exit_code, message, hint, ...}}` on
  stderr, where `hint` is a runnable command.
- Exit codes: `0` ok, `2` usage, `3` not-found, `10` bluetooth-unavailable,
  `11` rfkill-blocked, `12` invalid-config (full map in `bluetui schema`).
- Any non-empty `AI_AGENT` or `AGENT` forces non-interactive JSON output.
- Other messages: single-line `{"diagnostic": {severity, code, message, ...}}` on
  stderr; agents see `warn` and above unless `--verbose` is given.

## Examples

```sh
bluetui adapter list --json
bluetui device list --adapter hci0 --fields address,is_connected
bluetui device get AA:BB:CC:DD:EE:FF --json
bluetui schema | jaq '."x-commands"'
AI_AGENT=1 bluetui describe
```
