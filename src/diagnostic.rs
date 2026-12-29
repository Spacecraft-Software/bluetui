// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Severity-tagged messages on stderr (CLI Standard, diagnostics reference).
//!
//! Failures are [`AppError`](crate::error::AppError)s. Everything else that is
//! not the data payload is a [`Diagnostic`]: a single-line JSON envelope in
//! machine mode, or a `[TAG] message` line on a terminal. The [`Severity`]
//! floor decides which diagnostics are written; errors always are.

use std::io::IsTerminal;
use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use serde::Serialize;

use crate::cli::GlobalFlags;
use crate::output::{OutputMode, is_agent_env};
use crate::theme::Theme;
use crate::theme_resolution::Resolution;

/// Codes that a [`Diagnostic`] can carry, as documented by `bluetui schema`.
pub const CODES: [&str; 10] = [
    TUI_FALLBACK,
    OUTPUT_MODE,
    ACTION_APPLIED,
    THEME_RESOLVED,
    THEME_SKIPPED,
    ACCESSIBILITY,
    VARIABLE_IGNORED,
    ACTION_FAILED,
    INPUT_REJECTED,
    PAIRING,
];
/// The interactive UI was requested but cannot run here.
pub const TUI_FALLBACK: &str = "TUI_FALLBACK";
/// Which output mode was chosen, and why.
pub const OUTPUT_MODE: &str = "OUTPUT_MODE";
/// A write command changed state.
pub const ACTION_APPLIED: &str = "ACTION_APPLIED";
/// Which theme was chosen, and why.
pub const THEME_RESOLVED: &str = "THEME_RESOLVED";
/// A theme name or declaration file could not be used.
pub const THEME_SKIPPED: &str = "THEME_SKIPPED";
/// Whether accessible mode is on, and why.
pub const ACCESSIBILITY: &str = "ACCESSIBILITY";
/// An environment variable has a value that means nothing.
pub const VARIABLE_IGNORED: &str = "VARIABLE_IGNORED";
/// An action in the line-by-line mode failed; the session goes on.
pub const ACTION_FAILED: &str = "ACTION_FAILED";
/// A line typed in the line-by-line mode was not understood.
pub const INPUT_REJECTED: &str = "INPUT_REJECTED";

/// A code or question that the user has to read while a device pairs.
pub const PAIRING: &str = "PAIRING";

static THEME: OnceLock<Theme> = OnceLock::new();

/// Sets the theme for messages. Until then, messages use the theme that this
/// machine declares, because an error can come before the flags are known.
pub fn set_theme(theme: Theme) {
    // A second call has no effect: the theme does not change during a run.
    let _ = THEME.set(theme);
}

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

    fn style(self, theme: &Theme) -> Style {
        let (color, modifier) = match self {
            Self::Info => (theme.structure, Modifier::empty()),
            Self::Ok => (theme.success, Modifier::empty()),
            Self::Warn => (theme.warning, Modifier::BOLD),
            Self::Error => (theme.error, Modifier::BOLD),
        };
        Style::new().fg(color).add_modifier(modifier)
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
    let theme = THEME.get_or_init(|| Resolution::from_host(None, None, false).theme());
    let tag = paint(severity.tag(), severity.style(theme), color);
    let mut lines = format!("{tag} {}\n", sanitize(message));
    if !hint.is_empty() {
        let hint = paint(
            &format!("hint: {}", sanitize(hint)),
            Style::new().fg(theme.accent),
            color,
        );
        lines.extend(["  ", &hint, "\n"]);
    }
    lines
}

fn paint(text: &str, style: Style, enabled: bool) -> String {
    let bold = if style.add_modifier.contains(Modifier::BOLD) {
        "1;"
    } else {
        ""
    };
    match style.fg {
        Some(Color::Rgb(r, g, b)) if enabled => {
            format!("\x1b[{bold}38;2;{r};{g};{b}m{text}\x1b[0m")
        }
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
