// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

use core::fmt;
use std::collections::BTreeMap;
use std::path::PathBuf;

use ratatui::layout::Flex;
use ratatui::style::Color;
use toml;

use dirs;
use serde::{
    Deserialize, Deserializer,
    de::{self, Unexpected, Visitor},
};

use crate::error::{AppError, ErrorCode, ExitCode};
use crate::keys::{Action, Binding, Keymap};
use crate::theme::Theme;

#[derive(Deserialize, Debug)]
pub struct Config {
    #[serde(default = "default_ascii")]
    pub ascii: bool,

    #[serde(default = "default_layout", deserialize_with = "deserialize_layout")]
    pub layout: Flex,

    #[serde(default = "Width::default")]
    pub width: Width,

    #[serde(default = "default_toggle_scanning")]
    pub toggle_scanning: char,

    #[serde(default = "default_esc_quit")]
    pub esc_quit: bool,

    #[serde(default)]
    pub adapter: Adapter,

    #[serde(default)]
    pub paired_device: PairedDevice,

    #[serde(default)]
    pub theme: ThemeConfig,

    #[serde(default)]
    pub accessibility: AccessibilityConfig,

    /// The `[keys]` section, already merged into `keymap`.
    #[serde(default)]
    keys: BTreeMap<Action, Binding>,

    #[serde(skip)]
    pub keymap: Keymap,
}

/// The `[accessibility]` configuration section (Standard §18.1).
#[derive(Deserialize, Debug, Default)]
pub struct AccessibilityConfig {
    pub enabled: Option<bool>,
}

fn default_ascii() -> bool {
    false
}

#[derive(Debug, Default)]
pub enum Width {
    #[default]
    Auto,
    Size(u16),
}

struct WidthVisitor;

impl Visitor<'_> for WidthVisitor {
    type Value = Width;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("the string \"auto\" or a positive integer (u16)")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        match value {
            "auto" => Ok(Width::Auto),
            _ => value
                .parse::<u16>()
                .map(Width::Size)
                .map_err(|_| de::Error::invalid_value(Unexpected::Str(value), &self)),
        }
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        match u16::try_from(value) {
            Ok(v) => Ok(Width::Size(v)),
            Err(_) => Err(de::Error::invalid_value(Unexpected::Unsigned(value), &self)),
        }
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        match u16::try_from(value) {
            Ok(v) => Ok(Width::Size(v)),
            Err(_) => Err(de::Error::invalid_value(Unexpected::Signed(value), &self)),
        }
    }
}

impl<'de> Deserialize<'de> for Width {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(WidthVisitor)
    }
}

#[derive(Deserialize, Debug)]
pub struct Adapter {
    #[serde(default = "default_toggle_adapter_pairing")]
    pub toggle_pairing: char,

    #[serde(default = "default_toggle_adapter_power")]
    pub toggle_power: char,

    #[serde(default = "default_toggle_adapter_discovery")]
    pub toggle_discovery: char,
}

impl Default for Adapter {
    fn default() -> Self {
        Self {
            toggle_pairing: 'p',
            toggle_power: 'o',
            toggle_discovery: 'd',
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct PairedDevice {
    #[serde(default = "default_unpair_device")]
    pub unpair: char,

    #[serde(default = "default_toggle_device_trust")]
    pub toggle_trust: char,

    #[serde(default = "default_toggle_device_favorite")]
    pub toggle_favorite: char,

    #[serde(default = "default_set_new_name")]
    pub rename: char,
}

impl Default for PairedDevice {
    fn default() -> Self {
        Self {
            unpair: 'u',
            toggle_trust: 't',
            toggle_favorite: 'f',
            rename: 'e',
        }
    }
}

/// The `[theme]` configuration section (Standard §11.1).
///
/// All fields default, so existing configs without a `[theme]` table keep
/// working. `name` picks a registered theme, `background` chooses whether its
/// canvas is painted, and the hex values override single role tokens.
#[derive(Deserialize, Debug, Default)]
pub struct ThemeConfig {
    pub name: Option<String>,
    #[serde(default)]
    pub background: BackgroundChoice,
    pub surface: Option<HexColor>,
    pub surface_alt: Option<HexColor>,
    pub foreground: Option<HexColor>,
    pub accent: Option<HexColor>,
    /// Older configurations call this token `info`.
    #[serde(alias = "info")]
    pub structure: Option<HexColor>,
    pub success: Option<HexColor>,
    pub error: Option<HexColor>,
    pub warning: Option<HexColor>,
    pub focus: Option<HexColor>,
    pub border: Option<HexColor>,
}

impl ThemeConfig {
    /// Applies the background choice and the per-token overrides to `theme`.
    /// The mono theme is left alone, because it exists to avoid color.
    #[must_use]
    pub fn customize(&self, mut theme: Theme) -> Theme {
        if theme.is_mono() {
            return theme;
        }
        theme.paint_background = matches!(self.background, BackgroundChoice::Theme);
        for (token, choice) in [
            (&mut theme.surface, self.surface),
            (&mut theme.surface_alt, self.surface_alt),
            (&mut theme.foreground, self.foreground),
            (&mut theme.accent, self.accent),
            (&mut theme.structure, self.structure),
            (&mut theme.success, self.success),
            (&mut theme.error, self.error),
            (&mut theme.warning, self.warning),
            (&mut theme.focus, self.focus),
            (&mut theme.border, self.border),
        ] {
            if let Some(HexColor(color)) = choice {
                *token = color;
            }
        }
        theme
    }
}

/// Canvas background choice for the `[theme]` section.
#[derive(Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundChoice {
    /// The canvas of the theme in use. Older configurations call this `navy`.
    #[default]
    #[serde(alias = "navy")]
    Theme,
    /// Inherit the terminal's own background.
    Terminal,
}

/// A `#RRGGBB` hex color usable as a per-token theme override.
#[derive(Debug, Clone, Copy)]
pub struct HexColor(pub Color);

struct HexColorVisitor;

impl Visitor<'_> for HexColorVisitor {
    type Value = HexColor;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(r##"a hex color string like "#FF5E00""##)
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        parse_hex_color(value)
            .map(HexColor)
            .ok_or_else(|| de::Error::invalid_value(Unexpected::Str(value), &self))
    }
}

impl<'de> Deserialize<'de> for HexColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_str(HexColorVisitor)
    }
}

fn parse_hex_color(value: &str) -> Option<Color> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color::Rgb(r, g, b))
}

fn deserialize_layout<'de, D>(deserializer: D) -> Result<Flex, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;

    match s.as_str() {
        "Legacy" => Ok(Flex::Legacy),
        "Start" => Ok(Flex::Start),
        "End" => Ok(Flex::End),
        "Center" => Ok(Flex::Center),
        "SpaceAround" => Ok(Flex::SpaceAround),
        "SpaceBetween" => Ok(Flex::SpaceBetween),
        other => Err(de::Error::custom(format!(
            "unknown layout variant {other:?}; valid values: Legacy, Start, End, Center, SpaceAround, SpaceBetween"
        ))),
    }
}

fn default_layout() -> Flex {
    Flex::SpaceAround
}

fn default_set_new_name() -> char {
    'e'
}

fn default_toggle_scanning() -> char {
    's'
}

fn default_esc_quit() -> bool {
    false
}

fn default_toggle_adapter_pairing() -> char {
    'p'
}

fn default_toggle_adapter_power() -> char {
    'o'
}

fn default_toggle_adapter_discovery() -> char {
    'd'
}

fn default_unpair_device() -> char {
    'u'
}

fn default_toggle_device_trust() -> char {
    't'
}

fn default_toggle_device_favorite() -> char {
    'f'
}

impl Config {
    /// Loads the configuration from `config_file_path`, or from the default
    /// `$XDG_CONFIG_HOME/bluetui/config.toml` when `None`.
    ///
    /// A missing default config is not an error (built-in defaults apply); a
    /// missing *explicitly requested* file, an unreadable file, or invalid TOML
    /// is reported as a structured [`AppError`] (CLI Standard §1).
    ///
    /// # Errors
    ///
    /// Returns [`ErrorCode::ConfigInvalid`] when the requested file cannot be
    /// read or the TOML fails to parse.
    pub fn new(config_file_path: Option<PathBuf>) -> Result<Self, AppError> {
        let explicit = config_file_path.is_some();
        let conf_path = if let Some(path) = config_file_path {
            path
        } else {
            let dir = dirs::config_dir().ok_or_else(|| {
                AppError::new(
                    ErrorCode::ConfigInvalid,
                    ExitCode::ConfigInvalid,
                    "could not determine the user configuration directory",
                    "bluetui --help",
                )
            })?;
            dir.join("bluetui").join("config.toml")
        };

        let contents = match std::fs::read_to_string(&conf_path) {
            Ok(contents) => contents,
            // A missing default config simply means "use built-in defaults".
            Err(_) if !explicit => String::new(),
            Err(e) => {
                return Err(AppError::new(
                    ErrorCode::ConfigInvalid,
                    ExitCode::ConfigInvalid,
                    format!("could not read config file `{}`: {e}", conf_path.display()),
                    "bluetui --help",
                ));
            }
        };

        Self::parse(&contents).map_err(|message| {
            AppError::new(
                ErrorCode::ConfigInvalid,
                ExitCode::ConfigInvalid,
                format!(
                    "invalid configuration in `{}`: {message}",
                    conf_path.display()
                ),
                "bluetui --help",
            )
        })
    }

    fn parse(contents: &str) -> Result<Self, String> {
        let mut config: Self = toml::from_str(contents).map_err(|e| e.message().to_owned())?;
        let older = [
            (Action::ToggleScanning, config.toggle_scanning),
            (Action::TogglePairing, config.adapter.toggle_pairing),
            (Action::TogglePower, config.adapter.toggle_power),
            (Action::ToggleDiscovery, config.adapter.toggle_discovery),
            (Action::Unpair, config.paired_device.unpair),
            (Action::ToggleTrust, config.paired_device.toggle_trust),
            (Action::ToggleFavorite, config.paired_device.toggle_favorite),
            (Action::Rename, config.paired_device.rename),
        ];
        let configured = std::mem::take(&mut config.keys);
        config.keymap = Keymap::new(&older, configured, config.esc_quit)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_theme_settings_still_work() {
        let config: Config =
            toml::from_str("[theme]\nbackground = 'navy'\ninfo = '#010203'\naccent = '#040506'")
                .expect("the configuration must be valid");
        let theme = config.theme.customize(Theme::steelbore());
        assert!(theme.paint_background);
        assert_eq!(theme.structure, Color::Rgb(1, 2, 3));
        assert_eq!(theme.accent, Color::Rgb(4, 5, 6));
        assert_eq!(theme.foreground, Theme::steelbore().foreground);
    }

    #[test]
    fn terminal_background_is_not_painted() {
        let config = Config::parse("[theme]\nbackground = 'terminal'")
            .expect("the configuration must be valid");
        let theme = config.theme.customize(Theme::steelbore());
        assert_eq!(theme.base().bg, None);
    }

    #[test]
    fn keys_are_read_from_both_places() {
        let config = Config::parse("[paired_device]\nunpair = 'x'\n[keys]\nquit = ['ctrl+q']")
            .expect("the configuration must be valid");
        assert_eq!(config.keymap.label(Action::Unpair, true), "x");
        assert_eq!(config.keymap.label(Action::Quit, true), "^Q");

        let error = Config::parse("toggle_scanning = 'q'").expect_err("`q` already quits");
        assert!(error.contains("`quit` and `toggle_scanning`"), "{error}");
    }
}
