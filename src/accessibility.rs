// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whether accessible mode is on (Standard §18.1).
//!
//! One switch turns on the line-by-line mode, one `field: value` per line in
//! command output, and the high-contrast colors. It is off unless asked for.

use crate::cli::GlobalFlags;

const VARIABLE: &str = "SPACECRAFT_A11Y";

/// The resolved state of accessible mode, and what decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accessibility {
    pub enabled: bool,
    pub source: &'static str,
    /// The value of `SPACECRAFT_A11Y` when it is neither `1` nor `0`.
    pub ignored: Option<String>,
}

impl Accessibility {
    /// Resolves the state from the flags, the environment, and the
    /// `[accessibility]` section.
    #[must_use]
    pub fn from_host(globals: &GlobalFlags, configured: Option<bool>) -> Self {
        let flag = if globals.no_accessible {
            Some(false)
        } else {
            globals.accessible.then_some(true)
        };
        let variable = std::env::var(VARIABLE).ok().filter(|v| !v.is_empty());
        resolve(flag, variable, configured, hinted())
    }
}

/// The hints that Standard §18.1 lists. They only count when nothing else does.
fn hinted() -> bool {
    std::env::var("TERM").as_deref() == Ok("dumb")
        || std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
        || std::env::var("GTK_MODULES").is_ok_and(|modules| modules.contains("gail:atk"))
}

fn resolve(
    flag: Option<bool>,
    variable: Option<String>,
    configured: Option<bool>,
    hinted: bool,
) -> Accessibility {
    let (environment, ignored) = match variable.as_deref() {
        Some("1") => (Some(true), None),
        Some("0") => (Some(false), None),
        _ => (None, variable),
    };
    let (enabled, source) = if let Some(enabled) = flag {
        (enabled, "a flag")
    } else if let Some(enabled) = environment {
        (enabled, "`SPACECRAFT_A11Y`")
    } else if let Some(enabled) = configured {
        (enabled, "the configuration file")
    } else if hinted {
        (true, "a hint (`TERM`, `NO_COLOR` or `GTK_MODULES`)")
    } else {
        (false, "the default")
    };
    Accessibility {
        enabled,
        source,
        ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_rank_in_the_standard_order() {
        let on = || Some("1".to_owned());
        let off = || Some("0".to_owned());
        for (flag, variable, configured, hinted, enabled) in [
            (None, None, None, false, false),
            (None, None, None, true, true),
            (None, None, Some(false), true, false),
            (None, on(), Some(false), false, true),
            (None, off(), Some(true), true, false),
            (Some(true), off(), None, false, true),
            (Some(false), on(), Some(true), true, false),
        ] {
            assert_eq!(resolve(flag, variable, configured, hinted).enabled, enabled);
        }
    }

    #[test]
    fn an_unknown_value_is_reported_and_ignored() {
        let state = resolve(None, Some("yes".to_owned()), None, false);
        assert!(!state.enabled);
        assert_eq!(state.ignored.as_deref(), Some("yes"));
    }
}

// Rust guideline compliant 2026-05-18
