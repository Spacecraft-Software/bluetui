// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

//! Command-line argument parsing.
//!
//! `bluetui` is a dual-mode tool (Spacecraft Software CLI Standard). With no
//! subcommand it launches the interactive TUI; with a noun-verb subcommand it
//! behaves as a structured, machine-readable CLI. Every global flag mandated by
//! the Standard §3 is accepted on both the bare invocation and every subcommand.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args as ClapArgs, CommandFactory, Parser, Subcommand, ValueEnum};

use crate::error::{AppError, ErrorCode, ExitCode};

/// Builds the `--help` footer: runnable examples, then the attribution that
/// Standard §15.2 asks for.
macro_rules! examples {
    ($($example:literal),+ $(,)?) => {
        concat!(
            "Examples:\n",
            $("  ", $example, "\n",)+
            "\nMaintained by Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>",
            "\nhttps://github.com/Spacecraft-Software/bluetui"
        )
    };
}

/// Longest device alias, in bytes: the Bluetooth limit on a device name.
pub const MAX_ALIAS_BYTES: usize = 248;
/// Longest PIN code, in bytes: the Bluetooth limit.
pub const MAX_PIN_BYTES: usize = 16;
/// Largest passkey: Bluetooth passkeys have six digits.
pub const MAX_PASSKEY: u32 = 999_999;
/// Longest scan, in seconds.
pub const MAX_SCAN_SECONDS: u64 = 300;

/// Rejects control characters, which have no place in a name and could carry
/// terminal escape sequences.
pub(crate) fn parse_text(text: &str) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        Err("control characters are not allowed".to_owned())
    } else if text.len() > MAX_ALIAS_BYTES {
        Err(format!("longer than {MAX_ALIAS_BYTES} bytes"))
    } else {
        Ok(text.to_owned())
    }
}

/// Accepts a PIN code as Bluetooth defines it.
pub(crate) fn parse_pin(text: &str) -> Result<String, String> {
    if text.is_empty() || text.len() > MAX_PIN_BYTES || text.chars().any(char::is_control) {
        Err(format!("a PIN code has 1 to {MAX_PIN_BYTES} characters"))
    } else {
        Ok(text.to_owned())
    }
}

/// `--version` output: the crate version followed by the attribution footer.
const VERSION_LONG: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    "\nMaintained by Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>",
    "\nhttps://github.com/Spacecraft-Software/bluetui"
);

/// Top-level parsed arguments.
#[derive(Parser, Debug)]
#[command(
    name = "bluetui",
    version = VERSION_LONG,
    about = "TUI for managing bluetooth on Linux",
    long_about = None,
    after_help = examples!(
        "bluetui",
        "bluetui --interactive",
        "bluetui adapter list",
        "bluetui device list --json"
    )
)]
pub struct Args {
    /// Flags shared by the TUI and every subcommand.
    #[command(flatten)]
    pub globals: GlobalFlags,

    /// Type commands one line at a time instead of using the full-screen
    /// interface. It can do everything that the full-screen interface can.
    #[arg(short, long, conflicts_with = "dry_run")]
    pub interactive: bool,

    /// A noun-verb subcommand. When absent, the interactive TUI launches.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Global flags accepted everywhere (CLI Standard §3).
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is a distinct CLI Standard §3 global flag"
)]
#[derive(ClapArgs, Debug, Clone)]
pub struct GlobalFlags {
    /// Path to the configuration file (TUI keybindings, layout, theme).
    #[arg(short, long, visible_alias = "config", global = true)]
    pub config_path: Option<PathBuf>,

    /// Draw the TUI without Nerd Font icons.
    #[arg(long, global = true)]
    pub ascii: bool,

    /// Shortcut for `--format json`.
    #[arg(long, global = true)]
    pub json: bool,

    /// Output format for data-returning commands.
    #[arg(long, global = true, value_enum)]
    pub format: Option<Format>,

    /// Restrict output to the listed fields (comma-separated), reducing token cost.
    #[arg(long, global = true, value_delimiter = ',')]
    pub fields: Option<Vec<String>>,

    /// Emit an action plan instead of performing side effects.
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Show all diagnostics on stderr, including informational ones.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Show only errors on stderr. Cannot be combined with `--verbose`.
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Disable ANSI color (equivalent to `--color never`).
    #[arg(long, global = true)]
    pub no_color: bool,

    /// When to use ANSI color.
    #[arg(long, global = true, value_enum, default_value = "auto")]
    pub color: ColorWhen,

    /// Use this theme, such as `steelbore-high-contrast`. An unknown name is
    /// skipped with a warning.
    #[arg(long, global = true, value_name = "SLUG", value_parser = parse_text)]
    pub theme: Option<String>,

    /// Use accessible mode: a line-by-line interface instead of the full-screen
    /// one, one field per line, and high-contrast colors.
    #[arg(long, global = true)]
    pub accessible: bool,

    /// Turn accessible mode off, whatever the environment or configuration says.
    #[arg(long, global = true)]
    pub no_accessible: bool,

    /// Accessible mode after every source is considered; not a flag.
    #[arg(skip)]
    pub one_field_per_line: bool,

    /// Show absolute UTC timestamps. No command shows relative time, so this is
    /// accepted for consistency and changes nothing.
    #[arg(long, global = true)]
    pub absolute_time: bool,

    /// End each record or document with NUL instead of a newline.
    #[arg(short = '0', long, global = true)]
    pub print0: bool,

    /// Answer yes instead of being asked. Needed for `device unpair`, and for
    /// pairing with a device that shows a code, when there is no terminal.
    #[arg(long = "yes", visible_alias = "force", global = true)]
    pub yes: bool,
}

impl GlobalFlags {
    /// Combines `--no-color` and `--color`.
    #[must_use]
    pub fn color_when(&self) -> ColorWhen {
        if self.no_color {
            ColorWhen::Never
        } else {
            self.color
        }
    }
}

/// Machine-readable output formats (`--format`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// Structured JSON document (default machine format).
    Json,
    /// JSON Lines: one record per line, for streaming.
    Jsonl,
    /// YAML document.
    Yaml,
    /// Comma-separated values.
    Csv,
    /// Interactive terminal UI (the default human experience).
    Explore,
}

/// On/off state for adapter toggles.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum OnOff {
    /// Enable / power on.
    On,
    /// Disable / power off.
    Off,
}

impl OnOff {
    /// Returns `true` for `On`.
    #[must_use]
    pub fn is_on(self) -> bool {
        matches!(self, Self::On)
    }
}

/// Color policy (`--color`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum ColorWhen {
    /// Decide based on the output mode and terminal.
    Auto,
    /// Always emit color.
    Always,
    /// Never emit color.
    Never,
}

/// The noun-verb command tree.
#[derive(Subcommand, Debug)]
pub enum Command {
    /// Bluetooth adapter (controller) operations.
    #[command(after_help = examples!("bluetui adapter list", "bluetui adapter get hci0 --json"))]
    Adapter {
        /// The adapter verb to run.
        #[command(subcommand)]
        verb: AdapterCommand,
    },
    /// Bluetooth device operations.
    #[command(after_help = examples!("bluetui device list", "bluetui device connect AA:BB:CC:DD:EE:FF --json"))]
    Device {
        /// The device verb to run.
        #[command(subcommand)]
        verb: DeviceCommand,
    },
    /// Print the JSON Schema (Draft 2020-12) describing commands and output.
    #[command(after_help = examples!("bluetui schema", "bluetui schema device list --json"))]
    Schema(SchemaArgs),
    /// Print the machine-readable capability manifest.
    #[command(after_help = examples!("bluetui describe", "bluetui describe --json --fields commands"))]
    Describe,
}

impl Command {
    /// The canonical command, such as `bluetui device list`.
    #[must_use]
    pub fn path(&self) -> &'static str {
        match self {
            Self::Adapter { verb } => match verb {
                AdapterCommand::List => "bluetui adapter list",
                AdapterCommand::Get { .. } => "bluetui adapter get",
                AdapterCommand::Power { .. } => "bluetui adapter power",
                AdapterCommand::Pairable { .. } => "bluetui adapter pairable",
                AdapterCommand::Discoverable { .. } => "bluetui adapter discoverable",
                AdapterCommand::Scan { .. } => "bluetui adapter scan",
            },
            Self::Device { verb } => match verb {
                DeviceCommand::List { .. } => "bluetui device list",
                DeviceCommand::Get { .. } => "bluetui device get",
                DeviceCommand::Connect { .. } => "bluetui device connect",
                DeviceCommand::Disconnect { .. } => "bluetui device disconnect",
                DeviceCommand::Trust { .. } => "bluetui device trust",
                DeviceCommand::Untrust { .. } => "bluetui device untrust",
                DeviceCommand::Pair { .. } => "bluetui device pair",
                DeviceCommand::Unpair { .. } => "bluetui device unpair",
                DeviceCommand::Rename { .. } => "bluetui device rename",
                DeviceCommand::Favorite { .. } => "bluetui device favorite",
                DeviceCommand::Unfavorite { .. } => "bluetui device unfavorite",
            },
            Self::Schema(_) => "bluetui schema",
            Self::Describe => "bluetui describe",
        }
    }
}

/// Verbs under `bluetui adapter`.
#[derive(Subcommand, Debug)]
pub enum AdapterCommand {
    /// List all Bluetooth adapters.
    #[command(visible_alias = "ls")]
    #[command(after_help = examples!("bluetui adapter list", "bluetui adapter list --json"))]
    List,
    /// Show one adapter by name (e.g. `hci0`), including its devices.
    #[command(after_help = examples!("bluetui adapter get hci0", "bluetui adapter get hci0 --json"))]
    Get {
        /// Adapter name, e.g. `hci0`.
        #[arg(value_parser = parse_text)]
        name: String,
    },
    /// Power an adapter on or off.
    #[command(after_help = examples!("bluetui adapter power hci0 on", "bluetui adapter power hci0 on --dry-run --json"))]
    Power {
        /// Adapter name, e.g. `hci0`.
        #[arg(value_parser = parse_text)]
        name: String,
        /// Target state.
        state: OnOff,
    },
    /// Enable or disable pairability of an adapter.
    #[command(after_help = examples!("bluetui adapter pairable hci0 on", "bluetui adapter pairable hci0 on --dry-run --json"))]
    Pairable {
        /// Adapter name, e.g. `hci0`.
        #[arg(value_parser = parse_text)]
        name: String,
        /// Target state.
        state: OnOff,
    },
    /// Enable or disable discoverability of an adapter.
    #[command(after_help = examples!("bluetui adapter discoverable hci0 off", "bluetui adapter discoverable hci0 off --dry-run --json"))]
    Discoverable {
        /// Adapter name, e.g. `hci0`.
        #[arg(value_parser = parse_text)]
        name: String,
        /// Target state.
        state: OnOff,
    },
    /// Scan for nearby devices for a bounded window, then report discoveries.
    #[command(after_help = examples!("bluetui adapter scan hci0 --duration 10", "bluetui adapter scan hci0 --duration 10 --dry-run --json"))]
    Scan {
        /// Adapter name, e.g. `hci0`.
        #[arg(value_parser = parse_text)]
        name: String,
        /// How long to scan, in seconds (1 to 300).
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..=MAX_SCAN_SECONDS))]
        duration: u64,
    },
}

/// Verbs under `bluetui device`.
#[derive(Subcommand, Debug)]
pub enum DeviceCommand {
    /// List devices, optionally scoped to one adapter.
    #[command(visible_alias = "ls")]
    #[command(after_help = examples!("bluetui device list", "bluetui device list --json"))]
    List {
        /// Restrict to a single adapter by name (e.g. `hci0`).
        #[arg(long, value_parser = parse_text)]
        adapter: Option<String>,
    },
    /// Show one device by address (`AA:BB:CC:DD:EE:FF`).
    #[command(after_help = examples!("bluetui device get AA:BB:CC:DD:EE:FF", "bluetui device get AA:BB:CC:DD:EE:FF --json"))]
    Get {
        /// Device address, e.g. `AA:BB:CC:DD:EE:FF`.
        address: String,
    },
    /// Connect to a paired device.
    #[command(after_help = examples!("bluetui device connect AA:BB:CC:DD:EE:FF", "bluetui device connect AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Connect {
        /// Device address.
        address: String,
    },
    /// Disconnect a connected device.
    #[command(after_help = examples!("bluetui device disconnect AA:BB:CC:DD:EE:FF", "bluetui device disconnect AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Disconnect {
        /// Device address.
        address: String,
    },
    /// Mark a device as trusted.
    #[command(after_help = examples!("bluetui device trust AA:BB:CC:DD:EE:FF", "bluetui device trust AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Trust {
        /// Device address.
        address: String,
    },
    /// Remove trust from a device.
    #[command(after_help = examples!("bluetui device untrust AA:BB:CC:DD:EE:FF", "bluetui device untrust AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Untrust {
        /// Device address.
        address: String,
    },
    /// Pair with a device, then trust and connect it.
    ///
    /// On a terminal, bluetui asks when the device needs an answer. Elsewhere,
    /// give it with `--pin`, `--passkey` or `--yes`.
    #[command(after_help = examples!("bluetui device pair AA:BB:CC:DD:EE:FF", "bluetui device pair AA:BB:CC:DD:EE:FF --pin 0000", "bluetui device pair AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Pair {
        /// Device address.
        address: String,
        /// PIN code to give if the device asks for one (1 to 16 characters).
        #[arg(long, value_name = "CODE", value_parser = parse_pin)]
        pin: Option<String>,
        /// Passkey to give if the device asks for one (0 to 999999).
        #[arg(long, value_name = "NUMBER", value_parser = clap::value_parser!(u32).range(..=i64::from(MAX_PASSKEY)))]
        passkey: Option<u32>,
        /// Only pair: do not trust or connect the device.
        #[arg(long)]
        pair_only: bool,
    },
    /// Remove (unpair) a device. Asks first on a terminal; elsewhere it needs
    /// `--yes`.
    #[command(after_help = examples!("bluetui device unpair AA:BB:CC:DD:EE:FF --yes", "bluetui device unpair AA:BB:CC:DD:EE:FF --yes --dry-run --json"))]
    Unpair {
        /// Device address.
        address: String,
    },
    /// Set a device's alias (rename).
    #[command(after_help = examples!("bluetui device rename AA:BB:CC:DD:EE:FF Headphones", "bluetui device rename AA:BB:CC:DD:EE:FF Headphones --dry-run --json"))]
    Rename {
        /// Device address.
        address: String,
        /// The new alias.
        #[arg(value_parser = parse_text)]
        alias: String,
    },
    /// Mark a device as a favorite (local state).
    #[command(after_help = examples!("bluetui device favorite AA:BB:CC:DD:EE:FF", "bluetui device favorite AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Favorite {
        /// Device address.
        address: String,
    },
    /// Remove a device's favorite mark (local state).
    #[command(after_help = examples!("bluetui device unfavorite AA:BB:CC:DD:EE:FF", "bluetui device unfavorite AA:BB:CC:DD:EE:FF --dry-run --json"))]
    Unfavorite {
        /// Device address.
        address: String,
    },
}

/// Arguments for `bluetui schema`.
#[derive(ClapArgs, Debug)]
pub struct SchemaArgs {
    /// Optional noun to scope the schema (e.g. `adapter`).
    pub noun: Option<String>,
    /// Optional verb to scope the schema (e.g. `list`).
    pub verb: Option<String>,
}

/// Finds the command that `args` were aimed at, for reporting a parse failure.
fn attempted_command(args: &[OsString]) -> String {
    let root = Args::command();
    let mut current = &root;
    let mut path = String::from("bluetui");
    for arg in args.iter().skip(1) {
        if let Some(next) = arg.to_str().and_then(|arg| current.find_subcommand(arg)) {
            path.push(' ');
            path.push_str(next.get_name());
            current = next;
        }
    }
    path
}

/// Converts a clap failure into the structured error of the CLI Standard §4.
#[must_use]
pub fn usage_error(error: &clap::Error, args: &[OsString]) -> AppError {
    use clap::error::{ContextKind, ErrorKind};

    let command = attempted_command(args);
    let (code, message) = match error.kind() {
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand | ErrorKind::MissingSubcommand => (
            ErrorCode::MissingArgument,
            format!("`{command}` needs a subcommand"),
        ),
        kind => {
            // The first paragraph says what went wrong; usage and tips follow it.
            let text = error.render().to_string();
            let paragraph = text.split("\n\n").next().unwrap_or_default();
            let message = paragraph
                .trim_start_matches("error: ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let code = if kind == ErrorKind::MissingRequiredArgument {
                ErrorCode::MissingArgument
            } else {
                ErrorCode::InvalidArgument
            };
            (code, message)
        }
    };
    // For a missing argument, the usage line is the full invocation to complete.
    let usage = error
        .get(ContextKind::Usage)
        .filter(|_| error.kind() == ErrorKind::MissingRequiredArgument)
        .map(ToString::to_string)
        .and_then(|usage| Some(usage.split_once("Usage: ")?.1.trim().to_owned()));
    let hint = usage.unwrap_or_else(|| format!("{command} --help"));
    AppError::new(code, ExitCode::Usage, message, hint).with_command(command)
}

// Rust guideline compliant 2026-05-18
