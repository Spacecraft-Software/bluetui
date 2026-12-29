// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Decides which registered theme to use (Standard §11.6).
//!
//! Resolution has two stages. The first picks a palette: `--theme`, then the
//! configuration file, the per-user declaration, `SPACECRAFT_THEME`, the system
//! declaration, and finally Steelbore Modern. The second picks a variant of that
//! palette, for example high contrast. A name that is not registered is skipped
//! with a note and never stops the program.

use std::io::ErrorKind;
use std::path::Path;

use bluetui_core::palette::{self, Palette};
use serde::Deserialize;

use crate::cli::{ColorWhen, GlobalFlags};
use crate::output;
use crate::theme::Theme;

const MONO: &str = "steelbore-mono";
const HIGH_CONTRAST: &str = "-high-contrast";
const CVD: &str = "-cvd";
const SYSTEM_DECLARATION: &str = "/etc/steelbore/theme.toml";

/// The theme in use, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The palette, or `None` for `steelbore-mono`.
    palette: Option<&'static Palette>,
    /// What picked the base palette.
    pub source: &'static str,
    /// What picked the variant.
    pub overlay: &'static str,
    /// Names and files that were skipped, one sentence each.
    pub skipped: Vec<String>,
}

impl Resolution {
    /// Resolves the theme from flags, the configured name, declaration files,
    /// and the environment.
    #[must_use]
    pub fn from_host(
        globals: Option<&GlobalFlags>,
        configured: Option<&str>,
        accessible: bool,
    ) -> Self {
        let mut skipped = Vec::new();
        let user = dirs::config_dir().map_or_else(Declaration::default, |dir| {
            Declaration::read(&dir.join("steelbore").join("theme.toml"), &mut skipped)
        });
        let system = Declaration::read(Path::new(SYSTEM_DECLARATION), &mut skipped);
        let environment = std::env::var("SPACECRAFT_THEME").ok();
        let color = globals.map_or(ColorWhen::Auto, GlobalFlags::color_when);
        let mut resolution = resolve(&Inputs {
            flag: globals.and_then(|globals| globals.theme.as_deref()),
            configured,
            environment: environment.as_deref(),
            user,
            system,
            accessible,
            color_off_by_flag: color == ColorWhen::Never,
            color_off: output::color_preference(color) == Some(false),
        });
        skipped.append(&mut resolution.skipped);
        resolution.skipped = skipped;
        resolution
    }

    /// The slug of the theme in use.
    #[must_use]
    pub fn slug(&self) -> &'static str {
        self.palette.map_or(MONO, |palette| palette.slug)
    }

    /// Builds the theme.
    #[must_use]
    pub fn theme(&self) -> Theme {
        self.palette.map_or(Theme::mono(), Theme::from_palette)
    }
}

/// A theme declaration file (Standard §11.6.4). A file with unknown keys is
/// ignored as a whole.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    #[serde(default)]
    theme: Declared,
    #[serde(default, rename = "meta")]
    _meta: toml::Table,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Declared {
    active: Option<String>,
    high_contrast: Option<bool>,
    cvd: Option<bool>,
    // These follow the desktop's light or dark setting, which a terminal
    // program cannot ask for, so they are accepted and not used.
    #[serde(rename = "dark")]
    _dark: Option<String>,
    #[serde(rename = "light")]
    _light: Option<String>,
    #[serde(rename = "follow-color-scheme")]
    _follow_color_scheme: Option<bool>,
}

impl Declaration {
    fn read(path: &Path, skipped: &mut Vec<String>) -> Self {
        let reason = match std::fs::read_to_string(path) {
            Ok(contents) => match toml::from_str(&contents) {
                Ok(declaration) => return declaration,
                Err(error) => error.message().to_owned(),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => return Self::default(),
            Err(error) => error.to_string(),
        };
        skipped.push(format!(
            "theme declaration `{}` was ignored: {reason}",
            path.display()
        ));
        Self::default()
    }
}

#[derive(Debug, Default)]
struct Inputs<'a> {
    flag: Option<&'a str>,
    configured: Option<&'a str>,
    environment: Option<&'a str>,
    user: Declaration,
    system: Declaration,
    /// Accessible mode is on.
    accessible: bool,
    /// `--no-color` or `--color never`, which outrank even a pinned variant.
    color_off_by_flag: bool,
    /// Color is off for any reason, `NO_COLOR` included.
    color_off: bool,
}

fn resolve(inputs: &Inputs) -> Resolution {
    let (user, system) = (&inputs.user.theme, &inputs.system.theme);
    let mut skipped = Vec::new();
    let mut chosen = (palette::STEELBORE.slug, "the default");
    let mut from_system = false;
    for (name, source) in [
        (inputs.flag, "`--theme`"),
        (inputs.configured, "the configuration file"),
        (user.active.as_deref(), "the per-user declaration"),
        (inputs.environment, "`SPACECRAFT_THEME`"),
        (system.active.as_deref(), SYSTEM_SOURCE),
    ] {
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            continue;
        };
        if let Some(slug) = registered(name) {
            chosen = (slug, source);
            from_system = source == SYSTEM_SOURCE;
            break;
        }
        skipped.push(format!("theme `{name}` from {source} is not registered"));
    }

    let (slug, source) = chosen;
    let base = base_slug(slug);
    let cvd = user.cvd.or(system.cvd).unwrap_or(false);
    let high_contrast =
        inputs.accessible || user.high_contrast.or(system.high_contrast).unwrap_or(false);
    // The system file names a default, so only the other sources pin a variant.
    let pinned = slug != base && !from_system;

    let (slug, overlay) = if inputs.color_off_by_flag || (inputs.color_off && !pinned) {
        (MONO, "color being turned off")
    } else if pinned || slug == MONO {
        (slug, "the name itself")
    } else if let Some(sibling) = cvd.then(|| cvd_slug(base, high_contrast)).flatten() {
        (sibling, "the declared color vision setting")
    } else if let Some(sibling) = high_contrast
        .then(|| registered(&format!("{base}{HIGH_CONTRAST}")))
        .flatten()
    {
        let reason = if inputs.accessible {
            "accessible mode"
        } else {
            "the declared high contrast setting"
        };
        (sibling, reason)
    } else {
        (slug, "no setting")
    };
    Resolution {
        palette: palette::find(slug),
        source,
        overlay,
        skipped,
    }
}

const SYSTEM_SOURCE: &str = "the system declaration";

fn registered(name: &str) -> Option<&'static str> {
    if name == MONO {
        return Some(MONO);
    }
    palette::find(name).map(|palette| palette.slug)
}

/// Strips the variant from a slug. A palette built for color vision deficiency
/// has `-cvd` in its own name, and no palette without it.
fn base_slug(slug: &'static str) -> &'static str {
    if slug == MONO {
        return palette::STEELBORE.slug;
    }
    let slug = slug.strip_suffix(HIGH_CONTRAST).unwrap_or(slug);
    slug.strip_suffix(CVD).and_then(registered).unwrap_or(slug)
}

fn cvd_slug(base: &str, high_contrast: bool) -> Option<&'static str> {
    let suffix = if high_contrast { HIGH_CONTRAST } else { "" };
    if base.contains(CVD) {
        registered(&format!("{base}{suffix}"))
    } else {
        registered(&format!("{base}{CVD}{suffix}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declaration(text: &str) -> Declaration {
        toml::from_str(text).expect("the declaration must be valid")
    }

    fn slug(inputs: &Inputs) -> &'static str {
        resolve(inputs).slug()
    }

    #[test]
    fn sources_rank_in_the_standard_order() {
        let mut inputs = Inputs::default();
        assert_eq!(resolve(&inputs).source, "the default");
        inputs.system = declaration("[theme]\nactive = 'steelbore-hanzosteel'");
        assert_eq!(slug(&inputs), "steelbore-hanzosteel");
        inputs.environment = Some("steelbore-blue");
        assert_eq!(slug(&inputs), "steelbore-blue");
        inputs.user = declaration("[theme]\nactive = 'tokyonight'");
        assert_eq!(slug(&inputs), "tokyonight");
        inputs.configured = Some("steelbore-green");
        assert_eq!(slug(&inputs), "steelbore-green");
        inputs.flag = Some("steelbore-dawn");
        assert_eq!(slug(&inputs), "steelbore-dawn");
    }

    #[test]
    fn unknown_names_fall_through_with_a_note() {
        let resolution = resolve(&Inputs {
            flag: Some("nope"),
            environment: Some("solarized-dark"),
            system: declaration("[theme]\nactive = 'tokyonight'"),
            ..Inputs::default()
        });
        assert_eq!(resolution.slug(), "tokyonight");
        assert_eq!(resolution.skipped.len(), 2);
    }

    #[test]
    fn variants_follow_the_declared_settings() {
        for (settings, expected) in [
            ("high-contrast = true", "tokyonight-high-contrast"),
            ("cvd = true", "tokyonight-cvd"),
            (
                "cvd = true\nhigh-contrast = true",
                "tokyonight-cvd-high-contrast",
            ),
        ] {
            let inputs = Inputs {
                environment: Some("tokyonight"),
                system: declaration(&format!("[theme]\n{settings}")),
                ..Inputs::default()
            };
            assert_eq!(slug(&inputs), expected);
        }
    }

    #[test]
    fn accessible_mode_raises_contrast_but_keeps_the_palette() {
        let mut inputs = Inputs {
            environment: Some("tokyonight"),
            accessible: true,
            ..Inputs::default()
        };
        assert_eq!(slug(&inputs), "tokyonight-high-contrast");
        inputs.user = declaration("[theme]\ncvd = true");
        assert_eq!(slug(&inputs), "tokyonight-cvd-high-contrast");
        inputs.color_off = true;
        assert_eq!(slug(&inputs), MONO);
    }

    #[test]
    fn a_palette_built_for_color_vision_deficiency_is_its_own_sibling() {
        let inputs = Inputs {
            environment: Some("steelbore-umbra-cvd"),
            user: declaration("[theme]\ncvd = true"),
            ..Inputs::default()
        };
        assert_eq!(slug(&inputs), "steelbore-umbra-cvd");
    }

    #[test]
    fn the_user_file_overrides_single_keys_of_the_system_file() {
        let inputs = Inputs {
            user: declaration("[theme]\nhigh-contrast = false"),
            system: declaration("[theme]\nactive = 'tokyonight'\nhigh-contrast = true"),
            ..Inputs::default()
        };
        assert_eq!(slug(&inputs), "tokyonight");
    }

    #[test]
    fn a_pin_outranks_no_color_but_not_the_flag() {
        let mut inputs = Inputs {
            flag: Some("steelbore"),
            color_off: true,
            ..Inputs::default()
        };
        assert_eq!(slug(&inputs), MONO);
        inputs.flag = Some("steelbore-high-contrast");
        assert_eq!(slug(&inputs), "steelbore-high-contrast");
        inputs.color_off_by_flag = true;
        assert_eq!(slug(&inputs), MONO);
    }

    #[test]
    fn a_file_with_unknown_keys_is_rejected() {
        assert!(toml::from_str::<Declaration>("[theme]\nactve = 'steelbore'").is_err());
    }

    #[test]
    fn every_base_palette_has_its_siblings() {
        for palette in palette::PALETTES {
            let base = base_slug(palette.slug);
            assert!(registered(base).is_some(), "{base}");
            assert!(
                registered(&format!("{base}{HIGH_CONTRAST}")).is_some(),
                "{base}"
            );
            assert!(cvd_slug(base, false).is_some(), "{base}");
            assert!(cvd_slug(base, true).is_some(), "{base}");
        }
    }
}

// Rust guideline compliant 2026-05-18
