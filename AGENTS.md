# AGENTS.md

Project-specific guidance for AI coding agents working in `bluetui`. This
complements the Spacecraft Software CLI Standard (which agents already carry as
a skill) — it records only what is specific to *this* repository.

## What this is

`bluetui` is a dual-mode Rust tool for managing Bluetooth on Linux:

- **No subcommand + interactive terminal** → launches the ratatui TUI (the
  human experience), or with `--interactive` a command line that asks and answers
  line by line.
- **Noun-verb subcommand** → a structured, machine-readable CLI.

## Fork and upstream

`origin` is `Spacecraft-Software/bluetui`; `upstream` is `pythops/bluetui`. On the
fork, `master` mirrors upstream and our work lives on `spacecraft`; never commit
our work to `master`. Upstream is merged into `spacecraft`, not rebased onto.

Upstream's README says "Strict No LLM", and our changes are AI-assisted: never
open an issue or pull request there, or otherwise offer changes to it.

## Build / test / lint

`./tools/check.sh` runs every check and is the gate before each commit. GitHub Actions
runs the same command on every pull request and every push to `spacecraft`
(`.github/workflows/ci.yaml`); merge only when it passes. Pin actions to a commit.
Upstream's `release.yaml` is deleted on purpose, because it publishes a release for
every `v*` tag: keep it deleted when merging upstream. The "Release" workflow is also
disabled on GitHub, because upstream's tags contain their own copy of the file.
`cargo test` alone skips `bluetui-core`.

```sh
./tools/check.sh
cargo build --release                                              # release binary
cargo test                                                         # unit + snapshot + CLI tests
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```

Requires BlueZ + D-Bus + `pkg-config` on the host (`libdbus` is vendored).

## Making a release

1. Set the version in both `Cargo.toml` files, `doc/bluetui.texi` and `packaging/`;
   `./tools/check.sh` compares them. Date the heading in `CHANGELOG.md`, in UTC.
2. Commit, then run `./tools/release.py` (needs `cargo-cyclonedx`). It writes
   `dist/` and puts the checksum of the archive in the three package files.
   `packaging/` is not in the archive, so committing them does not change it.
3. Build, install, run and remove each package in a clean environment, one at a
   time: the final link is slow, and each build needs about 2 GB.
4. Update `packaging/MANIFEST.md` and commit.
5. With the maintainer's approval, push the signed tag `spacecraft-v<version>` and
   publish `dist/` and the manifest. The prefix keeps our tags apart from upstream's.

## CLI contract (don't break these)

- **stdout is data only; stderr is everything else.** Never print logs/banners to stdout.
- Every data command supports `--json` and `--fields`. The JSON envelope is
  `{ "metadata": {...}, "data": ... }` with snake_case keys and an ISO 8601 UTC
  (`Z`) `metadata.timestamp`.
- Errors in machine mode are a single-line `{"error": {...}}` on stderr, with a
  **runnable** `hint` (a command, not prose) and a canonical `exit_code`
  (see `bluetui schema` → `x-exit-codes`).
- Output mode is resolved once in `main()` via `output::resolve_mode` (flags →
  `AI_AGENT`/`AGENT`/`CI` → TTY → pipe). `AI_AGENT` and `AGENT` count when set to
  any non-empty value. The TUI must never run under an agent env or a non-TTY.
- Usage errors from clap go through `cli::usage_error`, so they are structured too.
- Everything else on stderr is a `diagnostic::Diagnostic` with a severity; never
  `eprintln!` a message directly. Text from devices or arguments is sanitized
  before it reaches a terminal.
- A command's possible fields are listed in `commands::columns`; `--fields` is
  checked against it before any side effect.
- `bluetui schema` is valid JSON Schema Draft 2020-12; `bluetui describe`
  is the capability manifest. Both are pure (no BlueZ) and safe to invoke.

## Assurance and requirements

Category C (Standard §19); the reasons and exceptions are in `Readme.md` under
"Compliance". Identifiers are permanent: withdraw a requirement, never reuse its
number. All are `mandatory`. "Verified" means by the named test; "implemented"
means the evidence is still missing.

| ID | Requirement | Why | Source | Method and evidence | Status |
|----|-------------|-----|--------|---------------------|--------|
| BLU-SRS-001 | bluetui shall accept a pairing only after the user answers that request, or gave the answer as a flag | A wrong pairing gives a stranger's device access | Need | Test: `agent::tests`, `pairing::tests` | verified |
| BLU-SRS-002 | bluetui shall unpair a device only after a confirmation or `--yes` | Unpairing cannot be undone | Need | Demonstration with a real device by the maintainer, 2026-12-30 | verified |
| BLU-SRS-003 | A write command with `--dry-run` shall change nothing | Users and agents need a safe rehearsal | CLI Standard | Inspection: `commands.rs` | implemented |
| BLU-SRS-004 | stdout shall carry only data | Scripts parse it | CLI Standard | Test: `tests/cli.rs` | verified |
| BLU-SRS-005 | Every failure in a machine mode shall print one JSON error with a documented exit code | Agents act on it | CLI Standard | Test: `tests/cli.rs` | verified |
| BLU-SRS-006 | Text from devices shall not send control characters to the terminal | A device name is chosen by a stranger | §3.3 | Test: `diagnostic::tests`, `format::tests` | verified |
| BLU-SRS-007 | Accessible mode shall be off unless a §18.1 source turns it on | The default must not change unasked | §18.1 | Test: `tests/cli.rs` | verified |
| BLU-SRS-008 | Accessible mode shall only append lines | Screen readers repeat whatever is redrawn | §18.2.3 | Demonstration in a pseudo-terminal, 2026-12-29 | verified |
| BLU-SRS-009 | Every key binding shall be changeable | Fixed keys collide with assistive tools | §10 | Test: `keys::tests` | verified |
| BLU-SRS-010 | Every theme shall give text at least 4.5:1 contrast | Low vision | §11 | Test: `theme::tests` | verified |
| BLU-SRS-011 | Every action of the full-screen interface shall also exist in the interactive command line and as a command | People and scripts need the same features | Need | Test: `linear::tests` | verified |
| BLU-SRS-012 | The full-screen interface shall restore the terminal when it ends, also when a signal ends it | Otherwise the shell is unusable | Need | Test: `tests/terminal.rs`; a crash by inspection of `tui.rs` | verified |

## Invariants

- **No bare color literals in UI logic.** Use `Steelbore` theme tokens
  (`src/theme.rs`). Audit: `rg 'Color::(Green|Yellow|Red|Blue|White|DarkGray)' src/` → only `theme.rs`.
- Internal TUI errors use `anyhow` (`AppResult`); the CLI boundary converts to
  the typed `error::AppError` (carries code/exit/hint). Don't leak `anyhow`
  strings into machine output.
- Timestamps via `jiff`, ISO 8601 UTC `Z` only (`src/time.rs`).
- Concurrency is a single-threaded tokio runtime (`current_thread`) on purpose —
  the workload is I/O-bound D-Bus calls; blocking BlueZ work is `tokio::spawn`ed
  and reports back over the event channel.
- Commits to the Spacecraft Software remote must be signed and "Verified".

## Command status

Read commands (`adapter list|get`, `device list|get`), write commands
(`adapter power|pairable|discoverable`, `adapter scan`,
`device connect|disconnect|trust|untrust|pair|unpair|favorite|unfavorite|rename`),
`schema`, and `describe` are all implemented. Write commands honor `--dry-run`;
`device unpair` asks on a terminal and requires `--yes`
elsewhere. `device pair` (`pairing.rs`) answers BlueZ from flags or a terminal
prompt, and otherwise refuses with `CONFIRMATION_REQUIRED`; it must register its
agent on the session that starts the pairing. An MCP server is
**intentionally out of scope** for this project.

## Workspace layout

The repo is a **cargo workspace** (root package + members under `crates/`):

- **`bluetui-core`** (`crates/bluetui-core`) — the front-end-agnostic foundation: the BlueZ domain model (`bluetooth`), the read-only session helper (`bluetooth_query`), favorites persistence (`favorite`), and the §11 `palette` (generated raw RGB for every theme). Depends only on `bluer`/`anyhow`/`dirs` — no UI toolkit.
- **`bluetui`** (repo root, the workspace root package) — the TUI + dual-mode CLI. Depends on `bluetui-core` and **re-exports** its modules (`pub use bluetui_core::{bluetooth, bluetooth_query, favorite};`), so existing `crate::bluetooth::…` paths keep resolving; `theme.rs` builds its ratatui colors from `bluetui_core::palette`.
- **`beacon`** (scaffolded, `crates/beacon`) — a Slint **GUI** ("Beacon", §2 codename) built on `bluetui-core`, sharing the exact BlueZ logic with the TUI/CLI. See the Beacon plan; Material Design (§13) + Void Navy/Steelbore (§11) + Share Tech Mono/Inconsolata (§12).

Workspace-wide `[workspace.lints.clippy]` (pedantic + the curated allow/deny set) and `[profile.release]` live in the root `Cargo.toml`; each member sets `lints.workspace = true`. Build/lint/test with `--workspace`.

## Commands

Needs BlueZ, D-Bus, and `pkg-config` on the host (`libdbus` is vendored via the `libdbus-sys` "vendored" feature). On Nix, `nix develop` provides the dev shell; the repo uses direnv (`.envrc` is `use flake`).

- Build (release): `cargo build --release` → `target/release/bluetui`
- Run: `cargo run -- [-c <config_path>]`
- Test: `cargo test`
- Run one test: `cargo test confirmation` / `cargo test render` — tests live in `#[cfg(test)]` modules and `cargo test <substring>` filters by the full path
- Lint (must be clean — CI and pre-commit deny warnings): `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- Format: `cargo fmt --all`
- Nix build: `nix build`

Clippy runs with `pedantic` on plus a curated allow/deny list in `Cargo.toml` (`[lints.clippy]`); `trivially_copy_pass_by_ref` is denied. Match that posture rather than adding ad-hoc `#[allow]`s. `.pre-commit-config.yaml` and `.github/workflows/ci.yaml` both call `./tools/check.sh`.

## Snapshot tests (insta)

UI tests render a widget to a `ratatui` `TestBackend` and snapshot the terminal buffer with `insta` (`assert_snapshot!`), parameterized via `rstest`. `.snap` files live in `src/snapshots/` and `src/requests/snapshots/`.

The help and request widgets are snapshotted across **terminal-width breakpoints** (80/81, 120/121) and every `FocusedBlock` — this is how the responsive layout (e.g. the help banner switching form at width 120) is pinned. Layout or help-text changes will break these snapshots by design. Review/accept with `cargo insta review` (or `cargo insta accept`); without `cargo-insta`, set `INSTA_UPDATE=always` or rename the generated `.snap.new` files.

## Architecture

The whole app is one `tokio` **current-thread** runtime (`#[tokio::main(flavor = "current_thread")]`) driving a single ratatui draw/event loop. Bluetooth work never blocks the UI: BlueZ operations are `tokio::spawn`ed and report back over a channel.

**The event channel is the spine.** `event::EventHandler` spawns one task that merges a 1s tick timer with crossterm's `EventStream` into an `mpsc::UnboundedSender<Event>`. The `Event` enum carries *both* terminal events (`Tick`, `Key`, `Resize`, …) and application/agent events (`Notification`, `NewPairedDevice`, `ToggleFavorite`, `RequestConfirmation`, `PinCodeSumitted`, …). Every async path — spawned BlueZ tasks and the pairing-agent callbacks — pushes state changes back to the main loop by `send`ing on this channel. The big `match` in `main.rs` is the application-level state machine that consumes those events.

The main loop (`main.rs`): `tui.draw(&app)` → `tui.events.next()` → dispatch. `Event::Key` is delegated to `handler::handle_key_events`; every other variant mutates `App` directly in `main.rs`.

**`App` (`app.rs`)** owns all state and all rendering (`render_controllers`, `render_paired_devices`, `render_new_devices`). `App::tick()` (fired every `Tick`) ages out notifications, advances the spinner, and calls `refresh()`, which re-reads all controllers/devices from BlueZ and *reconciles* them into existing state — preserving table selection and handling adapters being plugged/unplugged (e.g. resume from suspend). `FocusedBlock` is the central UI mode enum; it drives both render highlighting and which key-handling branch runs.

**`handler.rs`** (`handle_key_events`) is the key dispatcher. It branches on `app.focused_block` **first** — modal request dialogs (`RequestConfirmation`, `EnterPinCode`, `SetDeviceAliasBox`, …) intercept keys before the global bindings — then on key code. Mutating BlueZ actions (connect, trust, pair, power/pairable/discoverable toggles) are `tokio::spawn`ed and surface success/failure as `Notification`s on the event channel; they do **not** mutate `App` directly (the next `refresh()` reflects the change). No key is hardcoded: `config.keymap` (`keys.rs`) turns a key into an `Action` for the current `Context`, and `help.rs` shows its labels. A new action needs an entry in `Action`, `Context::actions` and `DEFAULTS`.

**`bluetooth.rs`** is the domain/read model over `bluer`. `Controller` wraps an `Adapter`; `Device` wraps a BlueZ `Device`. `Controller::get_all` is the sole read path from BlueZ. Devices split into `paired_devices` vs `new_devices`; discovered devices whose alias is just a MAC address sort to the bottom. `Device::get_icon` maps freedesktop icon names → Nerd Font glyphs (hence the nerdfonts prerequisite).

**Pairing-agent bridge (`agent.rs` + `requests/`).** `AuthAgent` holds `async_channel` sender/receiver pairs, one per interaction type (confirmation, pin, passkey, display-pin, display-passkey) plus a cancel channel, and is registered as a BlueZ `Agent` on the `Session` at startup. When BlueZ invokes a callback (e.g. `request_confirmation`), the callback sends a `Request*` `Event` to the UI (so the modal renders) and then `select!`s on the matching receiver for the user's answer or a cancel. The UI side (`requests/<kind>.rs`) is a self-contained widget with `new` / `render` / `submit` / `cancel`; `submit`/`cancel` send the answer back over the `AuthAgent` channel, unblocking the callback. `Requests` (`requests.rs`) holds an `Option<…>` per modal — at most one is `Some` at a time.

**Persistence & startup.** `favorite.rs` stores favorited device addresses one-per-line in `$XDG_DATA_HOME/bluetui/favorites.txt` (read at startup, written on quit). `config.rs` parses `$XDG_CONFIG_HOME/bluetui/config.toml` (or `-c <path>`) via serde + custom deserializers for `Width` (`"auto"` | u16), `layout` (ratatui `Flex` variant names), and the `[theme]` section. `Config::new` and `rfkill::check` return a structured `error::AppError` (not `exit(1)`); the resolved output mode decides whether a startup failure renders as human prose or JSON-on-stderr. `tui.rs` handles terminal raw-mode/alt-screen setup and teardown, plus a panic hook and a signal thread that restore the terminal. Whatever `init` turns on, `reset` must turn off. Do not call `Terminal::clear`: it asks the terminal for the cursor position.

## Dual-mode CLI, theme & compliance (Spacecraft Software)

This fork is governed by The Steelbore Standard and the Spacecraft Software CLI Standard. Beyond the TUI above, the binary is **dual-mode**:

- **Entry point (`main.rs`).** `output::resolve_mode` runs first; then a three-way branch: a noun-verb subcommand → `commands::dispatch` (machine output); `schema`/`describe` → pure introspection (no BlueZ); no subcommand → `run_tui` (the event loop, unchanged from upstream). The TUI never runs under `AI_AGENT`/`AGENT`/`CI` or a non-TTY.
- **CLI layer.** `cli.rs` (clap: `Args` + flattened `GlobalFlags` + `Command` tree), `output.rs` (mode cascade + `Response<T>` envelope + `--fields` projection), `error.rs` (`AppError`/`ErrorCode`/`ExitCode`, `IntoAppError` anyhow bridge), `dto.rs` (serializable `AdapterDto`/`DeviceDto` — the live `Controller`/`Device` are not serializable), `bluetooth_query.rs` (read-only session reusing `Controller::get_all`), `format.rs` (YAML, CSV and terminal tables), `diagnostic.rs` (severity-tagged messages), `commands.rs` (read + write handlers + hand-built JSON Schema/manifest), `time.rs` (jiff, ISO 8601 UTC `Z`). Phases 1–2 implement read and write commands; an MCP server is intentionally out of scope.
- **Theme.** `theme.rs` is the single source of truth for colors (Standard §11.1): UI code asks for a `Style` by purpose, with **no bare color literals** (audit: the `rg` in `CONTRIBUTING.md` must match only `theme.rs`). Its values come from `bluetui_core::palette`, which `tools/generate-palette.py` generates from the canonical `steelbore.toml`; never edit it by hand. `theme_resolution.rs` picks the theme (§11.6), `main.rs` passes it to `App`, and `App` threads `&Theme` into every render fn. `focus` and `border` are for borders only, and `accent` is too faint for text in some palettes, so go through the `Theme` methods; a test measures them in every palette. After rendering `Clear`, apply `theme.base()` again.
- **Interactive command line and accessible mode (Standard §18).** `--interactive` runs `linear.rs` with the normal theme. `accessibility.rs` resolves the accessible switch, off by default. When it is on, `linear.rs` runs instead of the TUI: it reuses `App` and the pairing agent but only appends lines, never repaints or moves the cursor. An empty answer to a question must stay the safe choice, and device numbers must not change during a session. A new TUI action needs a `linear.rs` command and a CLI command too.
- **Text editing (`text_edit.rs`).** `edit` provides CUA `Ctrl+C/X/V/Z/S` (remappable) and cursor keys for the rename/PIN/passkey fields, with an app-local clipboard (no system-clipboard dep, per PFA §9).
- **Snapshots.** `TestBackend` snapshots capture the character grid only (not colors), so theme changes don't churn them; layout/help-text changes do. CLI behavior is covered by `tests/cli.rs`.
- **Licensing/REUSE.** Project is `GPL-3.0-only` (preserving upstream); new original files carry `GPL-3.0-or-later` SPDX tags; docs are `CC-BY-SA-4.0`. Coverage via per-file headers + `REUSE.toml`; `reuse lint` is a gate. Texinfo manual is `doc/bluetui.texi` (`make info|html|pdf`); packaging defs in `packaging/`.
