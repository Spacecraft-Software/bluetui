// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Steelbore` theme — the single source of truth for all TUI colors.
//!
//! Colors are the eleven role tokens of Standard §11.1, taken from whichever
//! palette [`theme_resolution`](crate::theme_resolution) picked. UI code asks for
//! a [`Style`] by purpose and never names a color.

use ratatui::style::{Color, Modifier, Style};

use bluetui_core::palette::{self, Palette, Rgb};

use crate::notification::NotificationLevel;

/// Lowest WCAG 2.2 contrast for text of normal size.
const MIN_TEXT_CONTRAST: f64 = 4.5;

/// The resolved theme for one run.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Canvas color.
    pub background: Color,
    /// Whether to paint the canvas, or keep the terminal's own background.
    pub paint_background: bool,
    /// Fill for inputs and selected rows.
    pub surface: Color,
    /// Fill for wells.
    pub surface_alt: Color,
    /// Body text.
    pub foreground: Color,
    /// Primary accent.
    pub accent: Color,
    /// Structure and information.
    pub structure: Color,
    /// Success status.
    pub success: Color,
    /// Error status.
    pub error: Color,
    /// Warning status.
    pub warning: Color,
    /// Focus indicator.
    pub focus: Color,
    /// Resting borders.
    pub border: Color,
    /// Fills are shown with reverse video instead of color.
    mono: bool,
}

impl Theme {
    /// Steelbore Modern, the default theme.
    #[must_use]
    pub const fn steelbore() -> Self {
        Self::from_palette(&palette::STEELBORE)
    }

    /// Builds a theme from a palette.
    #[must_use]
    pub const fn from_palette(palette: &Palette) -> Self {
        Self {
            background: rgb(palette.background),
            paint_background: true,
            surface: rgb(palette.surface),
            surface_alt: rgb(palette.surface_alt),
            foreground: rgb(palette.foreground),
            accent: rgb(palette.accent),
            structure: rgb(palette.structure),
            success: rgb(palette.success),
            error: rgb(palette.error),
            warning: rgb(palette.warning),
            focus: rgb(palette.focus),
            border: rgb(palette.border),
            mono: false,
        }
    }

    /// `steelbore-mono`: the terminal's own 16 colors, with reverse video for
    /// fills, so that nothing depends on color.
    #[must_use]
    pub const fn mono() -> Self {
        Self {
            background: Color::Reset,
            paint_background: false,
            surface: Color::Reset,
            surface_alt: Color::Reset,
            foreground: Color::Reset,
            accent: Color::White,
            structure: Color::Blue,
            success: Color::Green,
            error: Color::Red,
            warning: Color::Yellow,
            focus: Color::Reset,
            border: Color::Reset,
            mono: true,
        }
    }

    /// Returns `true` for the `steelbore-mono` theme.
    #[must_use]
    pub const fn is_mono(&self) -> bool {
        self.mono
    }

    /// App-wide base style. Paints the canvas when configured to; apply it once
    /// over an area, and again after clearing one for a popup.
    #[must_use]
    pub fn base(&self) -> Style {
        let style = Style::default().fg(self.foreground);
        if self.paint_background {
            style.bg(self.background)
        } else {
            style
        }
    }

    /// The accent where it is readable as text, otherwise the structure color.
    /// A few palettes restrict their accent to large text and borders.
    fn accent_text(&self) -> Color {
        let readable = match (channels(self.accent), channels(self.background)) {
            (Some(accent), Some(canvas)) => palette::contrast(accent, canvas) >= MIN_TEXT_CONTRAST,
            _ => true,
        };
        if readable {
            self.accent
        } else {
            self.structure
        }
    }

    fn fill(&self) -> Style {
        if self.mono {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().fg(self.foreground).bg(self.surface)
        }
    }

    /// Border style for the focused block.
    #[must_use]
    pub fn focused_border(&self) -> Style {
        Style::default().fg(self.focus)
    }

    /// Border style for an unfocused block.
    #[must_use]
    pub fn unfocused_border(&self) -> Style {
        Style::default().fg(self.border)
    }

    /// Title style for the focused block.
    #[must_use]
    pub fn focused_title(&self) -> Style {
        self.unfocused_title().add_modifier(Modifier::BOLD)
    }

    /// Title style for an unfocused block. Without its own color, a title would
    /// take the border's, which is too faint for text in some palettes.
    #[must_use]
    pub fn unfocused_title(&self) -> Style {
        Style::default().fg(self.foreground)
    }

    /// Table header style for the focused block.
    #[must_use]
    pub fn focused_header(&self) -> Style {
        Style::default()
            .fg(self.accent_text())
            .add_modifier(Modifier::BOLD)
    }

    /// Table header style for an unfocused block.
    #[must_use]
    pub fn unfocused_header(&self) -> Style {
        Style::default()
            .fg(self.foreground)
            .add_modifier(Modifier::BOLD)
    }

    /// Highlight style for the selected row in a focused table. It is bold as
    /// well, because the fill alone is faint against the canvas.
    #[must_use]
    pub fn row_highlight(&self) -> Style {
        self.fill().add_modifier(Modifier::BOLD)
    }

    /// Style for a text-input field surface (and code/passkey readouts).
    #[must_use]
    pub fn input_surface(&self) -> Style {
        self.fill()
    }

    /// Style for an active text-input label.
    #[must_use]
    pub fn input_label_active(&self) -> Style {
        self.focused_header()
    }

    /// Border style for a modal dialog.
    #[must_use]
    pub fn dialog_border(&self) -> Style {
        self.focused_border()
    }

    /// Style for the currently selected dialog choice.
    #[must_use]
    pub fn choice_selected(&self) -> Style {
        let style = if self.mono {
            self.fill()
        } else {
            Style::default().fg(self.background).bg(self.accent_text())
        };
        style.add_modifier(Modifier::BOLD)
    }

    /// Style for an unselected dialog choice.
    #[must_use]
    pub fn choice_unselected(&self) -> Style {
        Style::default()
    }

    /// Style for an active submit button.
    #[must_use]
    pub fn submit_active(&self) -> Style {
        self.focused_header()
    }

    /// Style for the help banner text.
    #[must_use]
    pub fn help(&self) -> Style {
        Style::default().fg(self.structure)
    }

    /// Style for inline error text.
    #[must_use]
    pub fn error_text(&self) -> Style {
        Style::default().fg(self.error)
    }

    /// Color for a notification of the given severity.
    #[must_use]
    pub fn notification(&self, level: &NotificationLevel) -> Color {
        match level {
            NotificationLevel::Info => self.structure,
            NotificationLevel::Warning => self.warning,
            NotificationLevel::Error => self.error,
        }
    }
}

const fn rgb((r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}

/// The RGB value of a color, unless it is one of the terminal's own.
const fn channels(color: Color) -> Option<Rgb> {
    match color {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::steelbore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lowest WCAG 2.2 contrast for borders and other non-text parts.
    const MIN_BORDER_CONTRAST: f64 = 3.0;

    fn ratio(style: Style, theme: &Theme) -> f64 {
        palette::contrast(
            channels(style.fg.unwrap_or(theme.foreground)).expect("must be RGB"),
            channels(style.bg.unwrap_or(theme.background)).expect("must be RGB"),
        )
    }

    #[test]
    fn every_style_is_readable_in_every_palette() {
        for palette in palette::PALETTES {
            let theme = Theme::from_palette(palette);
            let status = |level| Style::default().fg(theme.notification(&level));
            for (name, style, minimum) in [
                ("base", theme.base(), MIN_TEXT_CONTRAST),
                ("title", theme.focused_title(), MIN_TEXT_CONTRAST),
                ("header", theme.focused_header(), MIN_TEXT_CONTRAST),
                ("other header", theme.unfocused_header(), MIN_TEXT_CONTRAST),
                ("row", theme.row_highlight(), MIN_TEXT_CONTRAST),
                ("input", theme.input_surface(), MIN_TEXT_CONTRAST),
                ("choice", theme.choice_selected(), MIN_TEXT_CONTRAST),
                ("other choice", theme.choice_unselected(), MIN_TEXT_CONTRAST),
                ("help", theme.help(), MIN_TEXT_CONTRAST),
                ("error", theme.error_text(), MIN_TEXT_CONTRAST),
                ("info", status(NotificationLevel::Info), MIN_TEXT_CONTRAST),
                (
                    "warn",
                    status(NotificationLevel::Warning),
                    MIN_TEXT_CONTRAST,
                ),
                ("focus", theme.focused_border(), MIN_BORDER_CONTRAST),
                ("border", theme.unfocused_border(), MIN_BORDER_CONTRAST),
            ] {
                let ratio = ratio(style, &theme);
                assert!(ratio >= minimum, "{}: {name} is {ratio:.2}:1", palette.slug);
            }
        }
    }

    #[test]
    fn high_contrast_text_reaches_seven_to_one() {
        for palette in palette::PALETTES {
            if palette.slug.ends_with("-high-contrast") {
                let theme = Theme::from_palette(palette);
                for style in [
                    theme.base(),
                    theme.focused_header(),
                    theme.help(),
                    theme.error_text(),
                ] {
                    let ratio = ratio(style, &theme);
                    assert!(ratio >= 7.0, "{}: {ratio:.2}:1", palette.slug);
                }
            }
        }
    }

    #[test]
    fn mono_marks_selection_without_color() {
        let theme = Theme::mono();
        for style in [
            theme.row_highlight(),
            theme.input_surface(),
            theme.choice_selected(),
        ] {
            assert!(style.add_modifier.contains(Modifier::REVERSED));
        }
    }
}

// Rust guideline compliant 2026-05-18
