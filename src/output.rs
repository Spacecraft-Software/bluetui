// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Output-mode resolution and machine-readable rendering.
//!
//! Implements the Spacecraft Software CLI Standard §5 (output-mode detection
//! cascade) and §6 (the JSON envelope). stdout carries data only; diagnostics
//! and errors go to stderr.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::{IsTerminal, Write};

use clap::ValueEnum;
use serde::Serialize;
use serde_json::Value;

use crate::cli::{ColorWhen, Format, GlobalFlags};
use crate::diagnostic::Severity;
use crate::dto::DEVICE_FIELDS;
use crate::error::{AppError, ErrorCode, ExitCode};
use crate::format;

pub(crate) const TOOL: &str = env!("CARGO_PKG_NAME");
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(crate) const MAINTAINER: &str = "Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>";
pub(crate) const WEBSITE: &str = "https://github.com/Spacecraft-Software/bluetui";

/// The resolved output personality for one invocation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum OutputMode {
    /// Human-readable output with ANSI color.
    HumanColor,
    /// Human-readable output without color.
    HumanPlain,
    /// Structured JSON document.
    Json,
    /// JSON Lines (one record per line).
    Jsonl,
    /// YAML document.
    Yaml,
    /// CSV.
    Csv,
    /// Interactive terminal UI.
    Explore,
}

impl OutputMode {
    /// The name shown to users and agents.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::HumanColor | Self::HumanPlain => "human",
            Self::Json => "json",
            Self::Jsonl => "jsonl",
            Self::Yaml => "yaml",
            Self::Csv => "csv",
            Self::Explore => "explore",
        }
    }

    /// Returns `true` for machine-readable formats (json/jsonl/yaml/csv).
    #[must_use]
    pub fn is_machine(self) -> bool {
        matches!(self, Self::Json | Self::Jsonl | Self::Yaml | Self::Csv)
    }

    /// Returns `true` when the interactive TUI should run.
    #[must_use]
    pub fn is_tui(self) -> bool {
        matches!(self, Self::Explore)
    }

    /// Returns `true` for the human-readable terminal formats.
    #[must_use]
    pub fn is_human(self) -> bool {
        matches!(self, Self::HumanColor | Self::HumanPlain)
    }
}

/// The output mode for one invocation, and what decided it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    /// The mode to render in.
    pub mode: OutputMode,
    /// The flag, variable, or terminal state that decided it.
    pub source: &'static str,
    /// `--format explore` was asked for but cannot run here.
    pub explore_unavailable: bool,
}

/// The output flags that matter before (or without) a successful parse.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RawFlags {
    /// The format named by `--json` or `--format`.
    pub format: Option<Format>,
    /// Color was turned off by a flag.
    pub no_color: bool,
}

impl RawFlags {
    /// Scans raw arguments, so that a command line that fails to parse still
    /// reports its error in the format the caller asked for.
    #[must_use]
    pub fn scan(args: &[OsString]) -> Self {
        let mut flags = Self::default();
        let mut json = false;
        let mut args = args.iter().map(|arg| arg.to_string_lossy());
        while let Some(arg) = args.next() {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
                None => (arg.into_owned(), None),
            };
            match name.as_str() {
                "--" => break,
                "--json" => json = true,
                "--no-color" => flags.no_color = true,
                "--format" => {
                    let value = value.or_else(|| args.next().map(Cow::into_owned));
                    flags.format = value.and_then(|v| Format::from_str(&v, true).ok());
                }
                "--color" => {
                    let value = value.or_else(|| args.next().map(Cow::into_owned));
                    flags.no_color |= value.as_deref() == Some("never");
                }
                _ => {}
            }
        }
        if json {
            flags.format = Some(Format::Json);
        }
        flags
    }
}

/// Resolves the output mode from parsed flags, environment, and the terminal.
#[must_use]
pub fn resolve_mode(globals: &GlobalFlags) -> Resolution {
    // `--json` is an alias for `--format json`.
    let explicit = if globals.json {
        Some(Format::Json)
    } else {
        globals.format
    };
    resolve(explicit, globals.color_when())
}

/// Applies the CLI Standard §5 cascade; the first match wins.
#[must_use]
pub fn resolve(explicit: Option<Format>, color: ColorWhen) -> Resolution {
    let decided = |mode, source| Resolution {
        mode,
        source,
        explore_unavailable: false,
    };
    if let Some(format) = explicit {
        let mode = match format {
            Format::Json => OutputMode::Json,
            Format::Jsonl => OutputMode::Jsonl,
            Format::Yaml => OutputMode::Yaml,
            Format::Csv => OutputMode::Csv,
            // Never trap an agent or a non-interactive shell in the TUI.
            Format::Explore if is_agent_env() || is_dumb_term() || !stdout_is_terminal() => {
                return Resolution {
                    mode: OutputMode::Json,
                    source: "no interactive terminal",
                    explore_unavailable: true,
                };
            }
            Format::Explore => OutputMode::Explore,
        };
        return decided(mode, "a flag");
    }
    if is_agent_env() {
        return decided(OutputMode::Json, "`AI_AGENT` or `AGENT`");
    }
    if is_ci_env() {
        return decided(OutputMode::Json, "`CI`");
    }
    if stdout_is_terminal() {
        let mode = if use_color(color) {
            OutputMode::HumanColor
        } else {
            OutputMode::HumanPlain
        };
        decided(mode, "an interactive terminal")
    } else {
        decided(OutputMode::Json, "piped output")
    }
}

fn stdout_is_terminal() -> bool {
    std::io::stdout().is_terminal()
}

/// Returns `true` when `name` is set to anything but an empty string.
fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Returns `true` when an agent environment variable (`AI_AGENT`/`AGENT`) is
/// set. Presence is what counts: harnesses export descriptive strings.
#[must_use]
pub fn is_agent_env() -> bool {
    env_set("AI_AGENT") || env_set("AGENT")
}

/// Returns `true` when `CI` is set to a truthy value.
#[must_use]
pub fn is_ci_env() -> bool {
    std::env::var("CI").is_ok_and(|v| !v.is_empty() && v != "0" && v != "false")
}

/// Returns `true` when `TERM` is `dumb`, empty or not set: no control codes then.
#[must_use]
pub fn is_dumb_term() -> bool {
    std::env::var_os("TERM").is_none_or(|term| term.is_empty() || term == "dumb")
}

/// Identifies a known invoking agent for telemetry only; this never changes the
/// output format (CLI Standard §5 / agentic §4).
fn invoking_agent() -> Option<String> {
    for (var, label) in [
        ("CLAUDECODE", "claude-code"),
        ("CURSOR_AGENT", "cursor"),
        ("GEMINI_CLI", "gemini-cli"),
    ] {
        if env_set(var) {
            return Some(label.to_owned());
        }
    }
    None
}

/// What the user asked for about color, or `None` when nothing was said.
#[must_use]
pub fn color_preference(color: ColorWhen) -> Option<bool> {
    match color {
        ColorWhen::Always => return Some(true),
        ColorWhen::Never => return Some(false),
        ColorWhen::Auto => {}
    }
    if env_set("FORCE_COLOR") {
        return Some(true);
    }
    let off =
        env_set("NO_COLOR") || std::env::var("CLICOLOR").as_deref() == Ok("0") || is_dumb_term();
    off.then_some(false)
}

fn use_color(color: ColorWhen) -> bool {
    color_preference(color).unwrap_or_else(stdout_is_terminal)
}

/// The CLI Standard §6 response envelope: `{ metadata, data }`.
#[derive(Debug, Serialize)]
pub struct Response<T: Serialize> {
    /// Provenance and timing metadata.
    pub metadata: Metadata,
    /// The command payload.
    pub data: T,
}

impl<T: Serialize> Response<T> {
    /// Builds a response wrapping `data`, stamping the canonical `command`.
    pub fn new(command: impl Into<String>, data: T) -> Self {
        Self {
            metadata: Metadata::new(command.into()),
            data,
        }
    }
}

/// Envelope metadata (CLI Standard §6).
#[derive(Debug, Serialize)]
pub struct Metadata {
    /// The tool name (`bluetui`).
    pub tool: &'static str,
    /// The tool version.
    pub version: &'static str,
    /// The canonical command, e.g. `bluetui adapter list`.
    pub command: String,
    /// ISO 8601 UTC timestamp of the response.
    pub timestamp: String,
    /// Maintainer attribution (Standard §15).
    pub maintainer: &'static str,
    /// Project URL (Standard §15).
    pub website: &'static str,
    /// The detected invoking agent, when known (telemetry only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_agent: Option<String>,
}

impl Metadata {
    fn new(command: String) -> Self {
        Self {
            tool: TOOL,
            version: VERSION,
            command,
            timestamp: crate::time::now_iso8601(),
            maintainer: MAINTAINER,
            website: WEBSITE,
            tool_agent: invoking_agent(),
        }
    }
}

/// Prints `--version` as a structured document (CLI Standard §3).
///
/// # Errors
///
/// Returns an [`AppError`] if serialization or writing fails.
pub fn print_version(mode: OutputMode) -> Result<(), AppError> {
    let data = serde_json::json!({
        "tool": TOOL,
        "version": VERSION,
        "maintainer": MAINTAINER,
        "website": WEBSITE,
    });
    let columns = ["tool", "version", "maintainer", "website"];
    if mode == OutputMode::Csv {
        return write_stdout(&format::csv(&data, &columns, '\n'));
    }
    let value = serde_json::to_value(Response::new("bluetui --version", data));
    write_document(&value.map_err(serialize_err)?, mode, '\n')
}

/// Rejects `--fields` names that the command does not produce. Call this before
/// doing any work, so that a typo cannot follow a side effect.
///
/// # Errors
///
/// Returns a usage error naming the first unknown field.
pub fn check_fields(globals: &GlobalFlags, columns: &[&str]) -> Result<(), AppError> {
    let unknown = globals
        .fields
        .iter()
        .flatten()
        .find(|field| !columns.contains(&field.as_str()));
    match unknown {
        None => Ok(()),
        Some(field) => Err(AppError::new(
            ErrorCode::InvalidArgument,
            ExitCode::Usage,
            if columns.is_empty() {
                format!("`--fields {field}` is not supported by this command")
            } else {
                format!(
                    "unknown field `{field}`; expected any of: {}",
                    columns.join(", ")
                )
            },
            "bluetui schema",
        )),
    }
}

/// Renders a [`Response`] to stdout in the given mode, applying `--fields`.
///
/// `columns` lists every field the command can produce, in display order.
///
/// # Errors
///
/// Returns an [`AppError`] if serialization or writing fails.
pub fn render<T: Serialize>(
    response: &Response<T>,
    mode: OutputMode,
    globals: &GlobalFlags,
    columns: &[&str],
) -> Result<(), AppError> {
    let mut value = serde_json::to_value(response).map_err(serialize_err)?;
    let requested: Option<Vec<&str>> = globals
        .fields
        .as_ref()
        .map(|fields| fields.iter().map(String::as_str).collect());
    if let Some(fields) = &requested {
        project_fields(&mut value, fields);
    }
    let end = terminator(globals);
    let text = match mode {
        OutputMode::Json | OutputMode::Jsonl | OutputMode::Yaml => {
            return emit_value(&value, mode, globals);
        }
        OutputMode::Csv => {
            // CSV has no envelope, so the metadata goes to stderr as a comment.
            if Severity::floor(globals) <= Severity::Ok {
                eprintln!("# {}", value["metadata"]);
            }
            format::csv(&value["data"], requested.as_deref().unwrap_or(columns), end)
        }
        OutputMode::HumanColor | OutputMode::HumanPlain | OutputMode::Explore => {
            let table = if value["data"].is_array() && columns == DEVICE_FIELDS {
                format::DEVICE_TABLE
            } else {
                columns
            };
            format::human(
                &value["data"],
                requested.as_deref().unwrap_or(table),
                end,
                globals.one_field_per_line,
            )
        }
    };
    write_stdout(&text)
}

/// Writes a whole JSON document (such as the bare JSON Schema) to stdout.
///
/// # Errors
///
/// Returns an [`AppError`] on write failure, or a usage error for CSV, which
/// cannot represent a nested document.
pub fn emit_value(value: &Value, mode: OutputMode, globals: &GlobalFlags) -> Result<(), AppError> {
    write_document(value, mode, terminator(globals))
}

fn write_document(value: &Value, mode: OutputMode, end: char) -> Result<(), AppError> {
    let text = match mode {
        OutputMode::Json => format!("{value}{end}"),
        OutputMode::Jsonl => match value.get("data") {
            Some(Value::Array(items)) => items
                .iter()
                .flat_map(|item| [item.to_string(), end.to_string()])
                .collect(),
            Some(record) => format!("{record}{end}"),
            None => format!("{value}{end}"),
        },
        OutputMode::Yaml => format!("{}{end}", format::yaml(value).trim_end()),
        OutputMode::Csv => {
            return Err(AppError::new(
                ErrorCode::InvalidArgument,
                ExitCode::Usage,
                "`--format csv` cannot represent this nested document",
                "bluetui schema --format json",
            ));
        }
        OutputMode::HumanColor | OutputMode::HumanPlain | OutputMode::Explore => {
            format!("{value:#}{end}")
        }
    };
    write_stdout(&text)
}

/// The record terminator: NUL under `--print0`, otherwise a newline.
fn terminator(globals: &GlobalFlags) -> char {
    if globals.print0 { '\0' } else { '\n' }
}

fn write_stdout(text: &str) -> Result<(), AppError> {
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        // The reader (for example `head`) has seen enough; that is not a failure.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        result => result.map_err(io_err),
    }
}

/// Retains only the requested `fields` within each record of `data.*`, leaving
/// `metadata` intact (CLI Standard §6 token economy).
fn project_fields(value: &mut Value, fields: &[&str]) {
    match value.get_mut("data") {
        Some(Value::Array(items)) => {
            for item in items {
                retain_fields(item, fields);
            }
        }
        Some(record) => retain_fields(record, fields),
        None => {}
    }
}

fn retain_fields(value: &mut Value, fields: &[&str]) {
    if let Value::Object(map) = value {
        map.retain(|key, _| fields.contains(&key.as_str()));
    }
}

fn serialize_err(e: serde_json::Error) -> AppError {
    AppError::new(
        ErrorCode::InternalError,
        ExitCode::Internal,
        format!("failed to serialize output: {e}"),
        "bluetui describe --json",
    )
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::new(
        ErrorCode::InternalError,
        ExitCode::Internal,
        format!("failed to write output: {e}"),
        "bluetui describe --json",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(args: &[&str]) -> RawFlags {
        RawFlags::scan(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn raw_flags_find_the_requested_format() {
        assert_eq!(scan(&["--bogus", "--json"]).format, Some(Format::Json));
        assert_eq!(scan(&["--format=yaml"]).format, Some(Format::Yaml));
        assert_eq!(scan(&["--format", "csv"]).format, Some(Format::Csv));
        assert_eq!(scan(&["--json", "--format=csv"]).format, Some(Format::Json));
        assert_eq!(scan(&["--format"]).format, None);
        assert_eq!(scan(&["--", "--json"]).format, None);
    }

    #[test]
    fn raw_flags_find_color_opt_out() {
        assert!(scan(&["--no-color"]).no_color);
        assert!(scan(&["--color", "never"]).no_color);
        assert!(!scan(&["--color=always"]).no_color);
    }
}

// Rust guideline compliant 2026-05-18
