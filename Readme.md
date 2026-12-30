<div align="center">
  <img height="125" src="assets/bluetui-logo-anim.svg"/>
  <h2> TUI for managing bluetooth on Linux </h2>
  <img src="https://github.com/user-attachments/assets/f937535d-5675-4427-b347-8086c8830e23"/>
</div>

## 💡 Prerequisites

A Linux based OS with [bluez](https://www.bluez.org/) installed.

> [!NOTE]
> You might need to install [nerdfonts](https://www.nerdfonts.com/) for the icons to be displayed correctly.

## 🚀 Installation

This fork is published as source code, with a package definition for three
systems. Get [`packaging/`](packaging/) from this repository, then:

| System | Command |
|--------|---------|
| Arch Linux | `makepkg -si`, in `packaging/` |
| GNU Guix | `guix package -f packaging/guix.scm` |
| Nix | `nix profile install github:Spacecraft-Software/bluetui/spacecraft` |

Every release comes with checksums (`SHA256SUMS`) and a list of the software in it
(an SBOM, `bluetui-<version>.cdx.json`).

To build it yourself, with `pkg-config` installed:

```shell
git clone --branch spacecraft https://github.com/Spacecraft-Software/bluetui
cd bluetui
cargo build --release
```

This will produce an executable file at `target/release/bluetui` that you can copy to a directory in your `$PATH`.

The `bluetui` packages on crates.io, in the Arch and Gentoo repositories and in
x-cmd are [upstream's](https://github.com/pythops/bluetui), without the changes of
this fork.

## 🪄 Usage

```
$ bluetui
```

You can run `bluetui` with options:

```
$ bluetui --help
Options:
  -c, --config <path>  config file path. Default ~/.config/bluetui/config.toml
      --ascii          Ascii display
  -h, --help           Print help
  -V, --version        Print version
```

### Editing text (rename, PIN, passkey)

In any text-entry field, standard CUA editing keys work: `Ctrl+C` copy,
`Ctrl+X` cut, `Ctrl+V` paste, `Ctrl+Z` undo, `Ctrl+S` save. List navigation
uses Vim-style `h`/`j`/`k`/`l` alongside the arrow keys.

## Command-line mode

There are three ways to use bluetui, and each can do everything:

| Run | What you get |
|-----|--------------|
| `bluetui` | The full-screen interface, the default |
| `bluetui --interactive` (or `-i`) | An interactive command line: type `list`, `connect 2`, `pair 3` or `help` |
| `bluetui device …`, `bluetui adapter …` | One command at a time, for you or a script |

```shell
bluetui adapter scan hci0 --duration 10
bluetui device pair AA:BB:CC:DD:EE:FF             # also trusts and connects
bluetui device pair AA:BB:CC:DD:EE:FF --pin 0000  # answers in advance
bluetui device unpair AA:BB:CC:DD:EE:FF --yes
```

On a terminal, `pair` and `unpair` ask when they need an answer. Without one they
never wait: they fail and name the flag to add (`--pin`, `--passkey` or `--yes`).
`--yes` accepts a pairing code without comparing it, so use it only for a device
you expect. Requests that another device starts are answered only by the first two
ways.

Commands are structured and scriptable:

```shell
bluetui adapter list --json
bluetui device list --adapter hci0 --fields address,is_connected
bluetui device get AA:BB:CC:DD:EE:FF
bluetui schema        # JSON Schema (Draft 2020-12) of commands and output
bluetui describe      # machine-readable capability manifest
```

Output mode is auto-detected: an interactive terminal gets human output; a pipe
or an agent environment (`AI_AGENT` set) gets JSON; `--format` also offers
`jsonl`, `yaml` and `csv`. stdout carries data only —
errors are structured JSON on stderr with a runnable `hint` and a canonical exit
code. Every data command accepts `--json`/`--format`, `--fields`, and the other
global flags listed in `bluetui --help`.

> Read commands plus the write commands (`adapter power|pairable|discoverable`,
> `adapter scan`, and
> `device connect|disconnect|trust|untrust|pair|unpair|favorite|unfavorite|rename`)
> are available. Write commands honor `--dry-run`. An MCP server is intentionally out of scope.

## Config

Keybindings can be customized in the default config file location `$HOME/.config/bluetui/config.toml` or from a custom path with `-c`

```toml
ascii = false # ascii display (false = do not show icons)

# Possible values: "Legacy", "Start", "End", "Center", "SpaceAround", "SpaceBetween"
layout = "SpaceAround"

# Window width
# Possible values: "auto" or a positive integer
width = "auto"

toggle_scanning = "s"
esc_quit = false  # Set to true to enable Esc key to quit the app

[adapter]
toggle_pairing = "p"
toggle_power = "o"
toggle_discovery = "d"

[paired_device]
unpair = "u"
toggle_trust = "t"
toggle_favorite = "f"
rename = "e"

[theme]
# A theme name (see "Themes"). Leave it out to follow the system theme.
# name = "steelbore"
# Paint the theme's own background ("theme", the default) or keep the
# terminal's ("terminal").
background = "theme"
# Optional "#RRGGBB" overrides for single colors: surface, surface_alt,
# foreground, accent, structure, success, error, warning, focus, border.
# accent = "#RRGGBB"

[accessibility]
# enabled = true  # see "Accessibility"

[keys]
# Any action can have one key or a list of keys. These are defaults:
# quit = ["q", "ctrl+c"]
# down = ["j", "down"]
# up = ["k", "up"]
# activate = ["space", "enter"]
# cancel = ["esc"]
```

### Keys

| Where | Actions for `[keys]` |
|-------|----------------------|
| Main screen | `quit`, `next_pane`, `previous_pane`, `down`, `up`, `toggle_scanning`, `toggle_pairing`, `toggle_power`, `toggle_discovery`, `activate`, `unpair`, `toggle_trust`, `toggle_favorite`, `rename` |
| Dialogs | `confirm`, `cancel`, `switch`, `select_no`, `select_yes` |
| Text fields | `copy`, `cut`, `paste`, `undo`, `save`, `cursor_left`, `cursor_right`, `word_left`, `word_right`, `line_start`, `line_end`, `delete_backward`, `delete_forward`, `delete_word_backward`, `delete_word_forward`, `delete_line`, `delete_to_end`, `yank` |

The [manual](doc/bluetui.texi) lists the default keys. A key is a character
(`"x"`), a name (`"tab"`, `"enter"`, `"esc"`, `"space"`, `"up"`, `"f5"`, …), or
either with `ctrl+`, `alt+` or `shift+` in front. `[keys]` replaces the older
single-key settings above, which still work. bluetui refuses a configuration
that gives one key two meanings in the same place, and keys that belong to
screen readers (`insert`, `capslock`, `ctrl+alt+…`).

## ♿ Accessibility

Accessible mode is off by default. It replaces the full-screen interface with one
that works line by line, the same one as `--interactive`: you type commands, and
new lines are only ever added. Lists print one `field: value` per line, and
the theme changes to its high-contrast variant.

The first of these that is set decides:

1. `--accessible` or `--no-accessible`
2. `SPACECRAFT_A11Y=1` or `SPACECRAFT_A11Y=0`
3. `enabled` under `[accessibility]` in the configuration file
4. a hint: `TERM=dumb`, `NO_COLOR`, or `GTK_MODULES` containing `gail:atk`

If you use `NO_COLOR` and want the full-screen interface, set
`SPACECRAFT_A11Y=0`. `--verbose` reports the result and what decided it.

## 🎨 Themes

The default palette is Steelbore Modern. bluetui uses the first of these that
names a theme it knows:

1. `--theme <name>`
2. `name` under `[theme]` in the configuration file
3. `$XDG_CONFIG_HOME/steelbore/theme.toml`
4. the `SPACECRAFT_THEME` environment variable
5. `/etc/steelbore/theme.toml`

| Dark | Light |
|------|-------|
| `steelbore` | `steelbore-dawn` |
| `steelbore-blue` | `steelbore-blue-light` |
| `steelbore-magnetar` | `steelbore-magnetar-light` |
| `steelbore-biolume` | `steelbore-biolume-light` |
| `tokyonight` | `tokyonight-light` |
| `steelbore-hanzosteel` | `steelbore-hanzosteel-light` |
| `steelbore-blackpinkpanther` | `steelbore-blackpinkpanther-light` |
| `steelbore-green` | `steelbore-green-light` |
| `steelbore-greenalt` | `steelbore-greenalt-light` |
| `steelbore-umbra-cvd` | `steelbore-umbra-cvd-light` |
| | `steelbore-navywhite` |

Add `-high-contrast` to any name for stronger contrast, or `-cvd` for colors
that stay distinct with color vision deficiency (the Umbra themes already do).
`NO_COLOR` and `--no-color` select `steelbore-mono`, which uses reverse video
instead of colors. Run any command with `--verbose` to see which theme was
chosen and why.

## 🤝 Contributing

- Strict No LLM.
- Only submit a pull request after having a prior issue or discussion.
- Keep PRs small and focused.

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the full guidelines (quality gates,
sign-off, signed commits, and Spacecraft Software conventions).

## 🎁 Note

If you like `bluetui` and you are looking for a TUI to manage WiFi, checkout out [impala](https://github.com/pythops/impala)

## Project Posture

`bluetui` (this fork) is a **Personal / Hobby** project under the
[Spacecraft Software](https://SpacecraftSoftware.org/) umbrella, governed by
The Steelbore Standard. No warranty, no SLAs; contributions are welcome but
accepted at the maintainer's discretion, and forking is encouraged. See
[`NOTICE.md`](NOTICE.md) and [`CONTRIBUTING.md`](CONTRIBUTING.md).

Only the latest version gets fixes: there is no support window and there are no
backports. Report security problems as described in [`SECURITY.md`](SECURITY.md).

### Why it exists

People who work in a Linux terminal need to pair, connect and manage Bluetooth
devices without a desktop settings program. Some use a screen reader, and some
write scripts or let an AI agent do the work, so the same operations have to be
available as a full-screen interface, line by line, and as single commands with
JSON output.

It runs on Linux with BlueZ, as an ordinary user. It must never accept a pairing
or remove a device that the user did not agree to.

### Compliance

Conforms to The Steelbore Standard v2.26 — Category C, tailored (table below).

A failure is visible and can be repaired by running the tool again or pairing
again, which makes it Category C. The requirements are in [`AGENTS.md`](AGENTS.md).

| Clause | Status | Why | Date |
|--------|--------|-----|------|
| CLI Standard, rule 8 (MCP server) | tailored | Left out on purpose; agents use the commands and `bluetui schema` | 2026-12-29 |
| §4.1 | tailored | GPL-3.0-only, because upstream is | 2026-12-29 |
| §25.1 | tailored | One baseline per release, at the release; the manifest is `packaging/MANIFEST.md` | 2026-12-29 |
| §3.2.2, §21 | tailored | Beacon is paused and is not part of the checks | 2026-12-29 |
| §12, §13 | not-applicable | The terminal chooses the font, and there is no graphical program | 2026-12-29 |
| §18.4 | tailored | Postponed by the maintainer: nobody has listened to the line-by-line mode with a screen reader yet. Due when a listener is available | 2026-12-29 |
| §21.3 | tailored | Requirements name their tests by hand; no tool checks it | 2026-12-29 |
| §22 | tailored | No size or speed limits are set; the program mostly waits for BlueZ | 2026-12-29 |
| §23 | tailored | `bluetui schema` and the manual describe the interface; there is no separate document | 2026-12-29 |

## Maintainer

Mohamed Hammad — `Mohamed.Hammad [at] SpacecraftSoftware.org`
· <https://github.com/Spacecraft-Software/bluetui>

This is a fork of [pythops/bluetui](https://github.com/pythops/bluetui) by
Badr Badri; see [`CREDITS.md`](CREDITS.md).

## ⚖️ License

`bluetui` is licensed under **GPL-3.0-only** (GPLv3). Full license texts live in
[`LICENSES/`](LICENSES/), and the project is
[REUSE](https://reuse.software)-compliant — every file carries SPDX tags.
Documentation is licensed `CC-BY-SA-4.0`.

## ✍️ Credits

Bluetui logo: [Marco Bulgarelli](https://github.com/Bugg4)
