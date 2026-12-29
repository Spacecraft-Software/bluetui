// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Severity-tagged messages on stderr (CLI Standard, diagnostics reference).
//!
//! Failures are [`AppError`](crate::error::AppError)s. Everything else that is
//! not the data payload is a [`Diagnostic`]: a single-line JSON envelope in
//! machine mode, or a `[TAG] message` line on a terminal. The [`Severity`]
//! floor decides which diagnostics are written; errors always are.

use std::io::IsTerminal;

use ratatui::style::Color;
use serde::Serialize;

use crate::cli::GlobalFlags;
use crate::notification::NotificationLevel;
use crate::output::{OutputMode, is_agent_env};
use crate::theme::Theme;

/// Codes that a [`Diagnostic`] can carry, as documented by `bluetui schema`.
pub const CODES: [&str; 3] = [TUI_FALLBACK, OUTPUT_MODE, ACTION_APPLIED];
/// The interactive UI was requested but cannot run here.
pub const TUI_FALLBACK: &str = "TUI_FALLBACK";
/// Which output mode was chosen, and why.
pub const OUTPUT_MODE: &str = "OUTPUT_MODE";
/// A write command changed state.
pub const ACTION_APPLIED: &str = "ACTION_APPLIED";

/// Message severity, ordered from least to most severe.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Narration that helps with debugging.
    Info,
    /// A side effect completed.
    Ok,
    /// The command continues, but something is degraded.
    Warn,
    /// The command failed.
    Error,
}

impl Severity {
    /// The lowest severity to write: explicit flags first, then the environment.
    #[must_use]
    pub fn floor(globals: &GlobalFlags) -> Self {
        if globals.quiet {
            Self::Error
        } else if globals.verbose > 0 {
            Self::Info
        } else if is_agent_env() {
            Self::Warn
        } else {
            Self::Ok
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Info => "[INFO]",
            Self::Ok => "[OK]",
            Self::Warn => "[WARN]",
            Self::Error => "[ERROR]",
        }
    }

    fn color(self, theme: &Theme) -> Color {
        match self {
            Self::Info => theme.info,
            Self::Ok => theme.success,
            Self::Warn => theme.notification(&NotificationLevel::Warning),
            Self::Error => theme.error,
        }
    }
}

/// A message that is neither the data payload nor a failure.
#[derive(Debug, Serialize)]
pub struct Diagnostic<'a> {
    /// How serious the message is.
    pub severity: Severity,
    /// Stable machine-readable code, one of [`CODES`].
    pub code: &'static str,
    /// What happened, in one sentence.
    pub message: String,
    /// A runnable command that resolves or investigates the condition.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// ISO 8601 UTC timestamp.
    pub timestamp: String,
    /// The command that produced the message.
    pub command: &'a str,
}

impl<'a> Diagnostic<'a> {
    /// Builds a diagnostic stamped with the current time.
    pub fn new(
        severity: Severity,
        code: &'static str,
        message: impl Into<String>,
        command: &'a str,
    ) -> Self {
        Self {
            severity,
            code,
            message: message.into(),
            hint: None,
            timestamp: crate::time::now_iso8601(),
            command,
        }
    }

    /// Attaches a runnable hint.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Writes the diagnostic to stderr unless it is below `floor`.
    pub fn emit(&self, mode: OutputMode, floor: Severity) {
        if self.severity < floor {
            return;
        }
        if mode.is_machine() {
            eprintln!("{}", serde_json::json!({ "diagnostic": self }));
        } else {
            let hint = self.hint.as_deref().unwrap_or_default();
            eprint!(
                "{}",
                human_lines(self.severity, &self.message, hint, colors_stderr(mode))
            );
        }
    }
}

/// Returns `true` when stderr lines may carry color in `mode`.
pub(crate) fn colors_stderr(mode: OutputMode) -> bool {
    mode == OutputMode::HumanColor && std::io::stderr().is_terminal()
}

/// Renders the shared terminal layout: a tagged line, then an indented hint.
pub(crate) fn human_lines(severity: Severity, message: &str, hint: &str, color: bool) -> String {
    let theme = Theme::steelbore();
    let tag = paint(severity.tag(), severity.color(&theme), color);
    let mut lines = format!("{tag} {}\n", sanitize(message));
    if !hint.is_empty() {
        let hint = paint(&format!("hint: {}", sanitize(hint)), theme.accent, color);
        lines.extend(["  ", &hint, "\n"]);
    }
    lines
}

fn paint(text: &str, color: Color, enabled: bool) -> String {
    match color {
        Color::Rgb(r, g, b) if enabled => format!("\x1b[1;38;2;{r};{g};{b}m{text}\x1b[0m"),
        _ => text.to_owned(),
    }
}

/// Replaces control characters, so that a device name or a mistyped argument
/// cannot send escape sequences to the terminal.
#[must_use]
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{FFFD}' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_lines_are_tagged_without_color() {
        let lines = human_lines(Severity::Error, "it broke", "bluetui --help", false);
        assert_eq!(lines, "[ERROR] it broke\n  hint: bluetui --help\n");
    }

    #[test]
    fn escape_sequences_never_reach_the_terminal() {
        let lines = human_lines(Severity::Warn, "name \x1b[31m\u{9b}2J", "", false);
        assert!(!lines.contains(['\x1b', '\u{9b}']));
    }

    #[test]
    fn severities_are_ordered() {
        assert!(Severity::Info < Severity::Ok);
        assert!(Severity::Ok < Severity::Warn);
        assert!(Severity::Warn < Severity::Error);
    }
}

// Rust guideline compliant 2026-05-18
