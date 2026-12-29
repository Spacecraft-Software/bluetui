// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Structured CLI error model.
//!
//! The interactive TUI keeps using [`anyhow`](crate::app::AppResult) internally
//! (per Microsoft Rust Guideline M-APP-ERROR). At the command-line boundary,
//! fallible operations are converted into an [`AppError`], which renders as a
//! structured JSON object on stderr in machine mode and as a concise
//! human-readable message on a terminal, per the Spacecraft Software CLI
//! Standard §1 (item 8) and §4 (canonical exit codes).

use serde::Serialize;

use crate::diagnostic::{Severity, colors_stderr, human_lines};
use crate::output::OutputMode;

/// Canonical process exit codes (CLI Standard §4).
///
/// Values `6..=125` are tool-specific; `bluetui` documents `10`, `11`, and `12`
/// in its `schema` output.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ExitCode {
    /// Success; parse stdout.
    Success = 0,
    /// General failure.
    General = 1,
    /// Usage error (bad arguments); do not retry without fixing the invocation.
    Usage = 2,
    /// Resource not found.
    NotFound = 3,
    /// Permission denied.
    Permission = 4,
    /// Conflict (already exists).
    Conflict = 5,
    /// Tool-specific: the BlueZ/D-Bus session could not be opened.
    BluetoothUnavailable = 10,
    /// Tool-specific: the Bluetooth device is soft- or hard-blocked by rfkill.
    RfkillBlocked = 11,
    /// Tool-specific: the configuration file is missing or invalid.
    ConfigInvalid = 12,
    /// Internal error (unexpected failure inside `bluetui`).
    Internal = 70,
}

impl ExitCode {
    /// Returns the numeric exit code.
    #[must_use]
    pub fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Machine-readable error code (CLI Standard §1, exit-codes-errors reference).
#[derive(Copy, Clone, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// The requested resource does not exist.
    NotFound,
    /// The caller lacks permission for the operation.
    PermissionDenied,
    /// An argument value was malformed.
    InvalidArgument,
    /// A required argument was absent.
    MissingArgument,
    /// The operation conflicts with existing state.
    Conflict,
    /// A required external dependency is missing.
    DependencyMissing,
    /// An unexpected internal failure occurred.
    InternalError,
    /// The BlueZ/D-Bus session is unavailable.
    BluetoothUnavailable,
    /// The Bluetooth device is blocked by rfkill.
    RfkillBlocked,
    /// The configuration is missing or invalid.
    ConfigInvalid,
    /// A Bluetooth operation (connect, pair, trust, ...) failed.
    OperationFailed,
    /// A destructive operation needs explicit confirmation (`--yes`).
    ConfirmationRequired,
}

impl ErrorCode {
    /// Every code, as documented by `bluetui schema`.
    pub const ALL: [Self; 12] = [
        Self::NotFound,
        Self::PermissionDenied,
        Self::InvalidArgument,
        Self::MissingArgument,
        Self::Conflict,
        Self::DependencyMissing,
        Self::InternalError,
        Self::BluetoothUnavailable,
        Self::RfkillBlocked,
        Self::ConfigInvalid,
        Self::OperationFailed,
        Self::ConfirmationRequired,
    ];
}

/// A structured, agent-friendly error.
///
/// The `hint` field is always a runnable command ("tips-thinking"), never prose,
/// so an agent can act on a failure without guessing.
#[derive(Debug, Serialize)]
pub struct AppError {
    /// Stable machine-readable error code.
    pub code: ErrorCode,
    /// The numeric process exit code.
    pub exit_code: i32,
    /// Human-readable description of what went wrong.
    pub message: String,
    /// A runnable command that helps recover from the error.
    pub hint: String,
    /// ISO 8601 UTC timestamp of when the error was produced.
    pub timestamp: String,
    /// The canonical command that failed, e.g. `bluetui adapter get`.
    pub command: String,
    /// Optional documentation URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
}

impl AppError {
    /// Builds a new error with the given code, exit code, message, and runnable hint.
    #[must_use]
    pub fn new(
        code: ErrorCode,
        exit: ExitCode,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            code,
            exit_code: exit.as_i32(),
            message: message.into(),
            hint: hint.into(),
            timestamp: crate::time::now_iso8601(),
            command: String::new(),
            docs_url: None,
        }
    }

    /// Sets the canonical command string that produced this error.
    #[must_use]
    pub fn with_command(mut self, command: impl Into<String>) -> Self {
        self.command = command.into();
        self
    }

    /// Sets the command only when nothing more specific was recorded.
    #[must_use]
    pub fn or_command(mut self, command: &str) -> Self {
        if self.command.is_empty() {
            command.clone_into(&mut self.command);
        }
        self
    }

    /// Writes the error to stderr in the form appropriate for `mode` and returns
    /// the numeric exit code. Machine modes emit a single-line `{"error": …}`
    /// object; human modes emit an `[ERROR]` line and an indented hint.
    #[must_use]
    pub fn emit(&self, mode: OutputMode) -> i32 {
        if mode.is_machine() {
            let payload = serde_json::json!({ "error": self });
            if let Ok(line) = serde_json::to_string(&payload) {
                eprintln!("{line}");
            }
        } else {
            let color = colors_stderr(mode);
            eprint!(
                "{}",
                human_lines(Severity::Error, &self.message, &self.hint, color)
            );
        }
        self.exit_code
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<anyhow::Error> for AppError {
    /// Wraps an internal `anyhow` error (e.g. from the TUI event loop) as a
    /// generic internal failure. Command boundaries that need a specific code
    /// should use [`IntoAppError`] instead.
    fn from(error: anyhow::Error) -> Self {
        Self::new(
            ErrorCode::InternalError,
            ExitCode::Internal,
            error.to_string(),
            "bluetui describe --json",
        )
    }
}

/// Converts an `anyhow`-based result into a [`Result<T, AppError>`] at the CLI
/// boundary, attaching a machine code, exit code, and runnable hint.
pub trait IntoAppError<T> {
    /// Maps the error case into an [`AppError`].
    ///
    /// # Errors
    ///
    /// Returns an [`AppError`] carrying `code`, `exit`, and `hint` when `self`
    /// is `Err`.
    fn into_app(
        self,
        code: ErrorCode,
        exit: ExitCode,
        hint: impl Into<String>,
    ) -> Result<T, AppError>;
}

impl<T> IntoAppError<T> for anyhow::Result<T> {
    fn into_app(
        self,
        code: ErrorCode,
        exit: ExitCode,
        hint: impl Into<String>,
    ) -> Result<T, AppError> {
        self.map_err(|e| AppError::new(code, exit, e.to_string(), hint))
    }
}

impl<T> IntoAppError<T> for Result<T, bluer::Error> {
    fn into_app(
        self,
        code: ErrorCode,
        exit: ExitCode,
        hint: impl Into<String>,
    ) -> Result<T, AppError> {
        self.map_err(|e| AppError::new(code, exit, explain(&e), hint))
    }
}

/// Says what a BlueZ error means, followed by BlueZ's own words.
///
/// BlueZ reports a failed connection only as a code such as
/// `br-connection-page-timeout`.
#[must_use]
pub fn explain(error: &bluer::Error) -> String {
    let code = error.message.as_str();
    let reason = code
        .strip_prefix("br-connection-")
        .or_else(|| code.strip_prefix("le-connection-"));
    let meaning = match reason {
        Some("page-timeout" | "timeout") => {
            "The device did not answer. Check that it is on, in range and not in use elsewhere"
        }
        Some("refused" | "aborted-by-remote" | "abort-by-remote") => {
            "The device refused the connection. It may be connected to something else"
        }
        Some("key-missing") => {
            "The device no longer knows this computer. Unpair it, then pair it again"
        }
        Some("busy") => "The device is busy with another connection attempt. Try again",
        Some("adapter-not-powered") => "The Bluetooth adapter is off",
        _ => return error.to_string(),
    };
    format!("{meaning} ({code})")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(message: &str) -> bluer::Error {
        bluer::Error {
            kind: bluer::ErrorKind::Failed,
            message: message.to_owned(),
        }
    }

    #[test]
    fn connection_codes_are_explained_and_kept() {
        for (code, expected) in [
            ("br-connection-page-timeout", "did not answer"),
            ("le-connection-timeout", "did not answer"),
            ("br-connection-key-missing", "pair it again"),
        ] {
            let text = explain(&failed(code));
            assert!(text.contains(expected) && text.contains(code), "{text}");
        }
    }

    #[test]
    fn other_errors_are_left_alone() {
        let error = failed("something else");
        assert_eq!(explain(&error), error.to_string());
    }
}

// Rust guideline compliant 2026-05-18
