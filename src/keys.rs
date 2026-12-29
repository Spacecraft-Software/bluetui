// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Key bindings (Standard §10): every action of the TUI, and the keys for it.
//!
//! The handler asks a [`Keymap`] which [`Action`] a key means in the current
//! [`Context`], so no key is fixed in code. In a text field a plain character is
//! always typed, never treated as a binding.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Deserializer, de::Error as _};

/// Something a key can do. The names are the keys of the `[keys]` section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Quit,
    NextPane,
    PreviousPane,
    Down,
    Up,
    ToggleScanning,
    TogglePairing,
    TogglePower,
    ToggleDiscovery,
    /// Connect or disconnect a paired device, or pair a new one.
    Activate,
    Unpair,
    ToggleTrust,
    ToggleFavorite,
    Rename,
    Confirm,
    Cancel,
    /// Move between the choices or fields of a dialog.
    Switch,
    /// Highlight the choice on the left of a question.
    SelectNo,
    /// Highlight the choice on the right of a question.
    SelectYes,
    Copy,
    Cut,
    Paste,
    Undo,
    Save,
    CursorLeft,
    CursorRight,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DeleteBackward,
    DeleteForward,
    DeleteWordBackward,
    DeleteWordForward,
    DeleteLine,
    DeleteToEnd,
    /// Insert what the last word or line deletion removed.
    Yank,
}

impl Action {
    /// Every action that has a key.
    pub fn all() -> impl Iterator<Item = Self> {
        DEFAULTS.iter().map(|(action, _)| *action)
    }
}

/// Where a key is pressed. Bindings only have to be distinct within one context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Adapter,
    PairedDevices,
    NewDevices,
    Dialog,
    Text,
}

impl Context {
    const ALL: [Self; 5] = [
        Self::Adapter,
        Self::PairedDevices,
        Self::NewDevices,
        Self::Dialog,
        Self::Text,
    ];

    fn actions(self) -> Vec<Action> {
        use Action::{
            Activate, Cancel, Confirm, Copy, CursorLeft, CursorRight, Cut, DeleteBackward,
            DeleteForward, DeleteLine, DeleteToEnd, DeleteWordBackward, DeleteWordForward, Down,
            LineEnd, LineStart, NextPane, Paste, PreviousPane, Quit, Rename, Save, SelectNo,
            SelectYes, Switch, ToggleDiscovery, ToggleFavorite, TogglePairing, TogglePower,
            ToggleScanning, ToggleTrust, Undo, Unpair, Up, WordLeft, WordRight, Yank,
        };
        const PANE: [Action; 6] = [Quit, NextPane, PreviousPane, Down, Up, ToggleScanning];
        const DIALOG: [Action; 3] = [Confirm, Cancel, Switch];
        let (shared, own): (&[Action], &[Action]) = match self {
            Self::Adapter => (&PANE, &[TogglePairing, TogglePower, ToggleDiscovery]),
            Self::PairedDevices => (
                &PANE,
                &[Activate, Unpair, ToggleTrust, ToggleFavorite, Rename],
            ),
            Self::NewDevices => (&PANE, &[Activate]),
            Self::Dialog => (&DIALOG, &[SelectNo, SelectYes]),
            Self::Text => (
                &DIALOG,
                &[
                    Copy,
                    Cut,
                    Paste,
                    Undo,
                    Save,
                    CursorLeft,
                    CursorRight,
                    WordLeft,
                    WordRight,
                    LineStart,
                    LineEnd,
                    DeleteBackward,
                    DeleteForward,
                    DeleteWordBackward,
                    DeleteWordForward,
                    DeleteLine,
                    DeleteToEnd,
                    Yank,
                ],
            ),
        };
        [shared, own].concat()
    }
}

/// The keys of every action unless the configuration says otherwise.
const DEFAULTS: [(Action, &[&str]); 37] = [
    (Action::Quit, &["q", "ctrl+c"]),
    (Action::NextPane, &["tab", "l"]),
    (Action::PreviousPane, &["shift+tab", "h"]),
    (Action::Down, &["j", "down"]),
    (Action::Up, &["k", "up"]),
    (Action::ToggleScanning, &["s"]),
    (Action::TogglePairing, &["p"]),
    (Action::TogglePower, &["o"]),
    (Action::ToggleDiscovery, &["d"]),
    (Action::Activate, &["space", "enter"]),
    (Action::Unpair, &["u"]),
    (Action::ToggleTrust, &["t"]),
    (Action::ToggleFavorite, &["f"]),
    (Action::Rename, &["e"]),
    (Action::Confirm, &["enter"]),
    (Action::Cancel, &["esc"]),
    (Action::Switch, &["tab", "shift+tab"]),
    (Action::SelectNo, &["left", "h"]),
    (Action::SelectYes, &["right", "l"]),
    (Action::Copy, &["ctrl+c"]),
    (Action::Cut, &["ctrl+x"]),
    (Action::Paste, &["ctrl+v"]),
    (Action::Undo, &["ctrl+z"]),
    (Action::Save, &["ctrl+s"]),
    (Action::CursorLeft, &["left", "ctrl+b"]),
    (Action::CursorRight, &["right", "ctrl+f"]),
    (Action::WordLeft, &["ctrl+left", "alt+b"]),
    (Action::WordRight, &["ctrl+right", "alt+f"]),
    (Action::LineStart, &["home", "ctrl+a"]),
    (Action::LineEnd, &["end", "ctrl+e"]),
    (Action::DeleteBackward, &["backspace", "ctrl+h"]),
    (Action::DeleteForward, &["delete"]),
    (Action::DeleteWordBackward, &["ctrl+w", "alt+backspace"]),
    (Action::DeleteWordForward, &["ctrl+delete", "alt+d"]),
    (Action::DeleteLine, &["ctrl+u"]),
    (Action::DeleteToEnd, &["ctrl+k"]),
    (Action::Yank, &["ctrl+y"]),
];

/// One key, with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    code: KeyCode,
    modifiers: KeyModifiers,
}

impl Chord {
    /// Terminals report Shift inconsistently, and a capital letter or a back tab
    /// already implies it.
    fn new(code: KeyCode, modifiers: KeyModifiers) -> Self {
        let modifiers = match code {
            KeyCode::Char(_) | KeyCode::BackTab => modifiers - KeyModifiers::SHIFT,
            _ => modifiers,
        };
        Self { code, modifiers }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut single = text.chars();
        if let (Some(character), None) = (single.next(), single.next()) {
            return match character {
                ' ' => Ok(Self::new(KeyCode::Char(' '), KeyModifiers::NONE)),
                c if c.is_control() => Err("control characters are not keys".to_owned()),
                c => Ok(Self::new(KeyCode::Char(c), KeyModifiers::NONE)),
            };
        }
        // `ctrl++` is the plus key, so only a separator before the last name counts.
        let (prefix, name) = match text.strip_suffix("++") {
            Some(prefix) => (prefix, "+"),
            None => text.rsplit_once('+').unwrap_or(("", text)),
        };
        let mut modifiers = KeyModifiers::NONE;
        for modifier in prefix.split('+').filter(|part| !part.is_empty()) {
            modifiers |= match modifier.to_lowercase().as_str() {
                "ctrl" => KeyModifiers::CONTROL,
                "alt" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                other => return Err(format!("unknown modifier `{other}` in key `{text}`")),
            };
        }
        if modifiers.contains(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Err(format!("`{text}` is reserved for screen readers"));
        }
        let code = match name.to_lowercase().as_str() {
            "tab" if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
            "tab" => KeyCode::Tab,
            "enter" => KeyCode::Enter,
            "esc" => KeyCode::Esc,
            "space" => KeyCode::Char(' '),
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" => KeyCode::PageUp,
            "pagedown" => KeyCode::PageDown,
            "backspace" => KeyCode::Backspace,
            "delete" => KeyCode::Delete,
            "insert" | "capslock" => {
                return Err(format!("`{text}` is reserved for screen readers"));
            }
            lower => {
                let mut characters = name.chars();
                match (characters.next(), characters.next()) {
                    (Some(c), None) if modifiers.contains(KeyModifiers::SHIFT) => {
                        KeyCode::Char(c.to_ascii_uppercase())
                    }
                    (Some(c), None) => KeyCode::Char(c),
                    _ => lower
                        .strip_prefix('f')
                        .and_then(|number| number.parse().ok())
                        .filter(|number| (1..=12).contains(number))
                        .map(KeyCode::F)
                        .ok_or_else(|| format!("unknown key `{text}`"))?,
                }
            }
        };
        Ok(Self::new(code, modifiers))
    }

    /// A plain character, which a text field has to be able to receive.
    fn is_typed(self) -> bool {
        matches!(self.code, KeyCode::Char(_)) && self.modifiers.is_empty()
    }

    fn label(self, ascii: bool) -> String {
        let name = match self.code {
            KeyCode::Tab => if ascii { "Tab" } else { "⇄" }.to_owned(),
            KeyCode::Enter => if ascii { "Enter" } else { "↵ " }.to_owned(),
            KeyCode::Esc => if ascii { "Esc" } else { "󱊷 " }.to_owned(),
            KeyCode::Char(' ') => if ascii { "Space" } else { "󱁐 " }.to_owned(),
            KeyCode::BackTab => "Shift+Tab".to_owned(),
            KeyCode::Up => "↑".to_owned(),
            KeyCode::Down => "↓".to_owned(),
            KeyCode::Left => "←".to_owned(),
            KeyCode::Right => "→".to_owned(),
            KeyCode::Char(c) if self.modifiers.contains(KeyModifiers::CONTROL) => {
                c.to_uppercase().to_string()
            }
            other => other.to_string(),
        };
        let mut label = String::new();
        for (modifier, prefix) in [
            (KeyModifiers::CONTROL, "^"),
            (KeyModifiers::ALT, "Alt+"),
            (KeyModifiers::SHIFT, "Shift+"),
        ] {
            if self.modifiers.contains(modifier) {
                label.push_str(prefix);
            }
        }
        label + &name
    }
}

/// The keys of one action: a string, or a list of strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding(Vec<Chord>);

impl<'de> Deserialize<'de> for Binding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged, expecting = "expected a key name or a list of key names")]
        enum Names {
            One(String),
            Many(Vec<String>),
        }
        let names = match Names::deserialize(deserializer)? {
            Names::One(name) => vec![name],
            Names::Many(names) => names,
        };
        if names.is_empty() {
            return Err(D::Error::custom("an action needs at least one key"));
        }
        names
            .iter()
            .map(|name| Chord::parse(name))
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(D::Error::custom)
    }
}

/// The keys for every [`Action`].
#[derive(Debug, Clone)]
pub struct Keymap(BTreeMap<Action, Binding>);

impl Default for Keymap {
    fn default() -> Self {
        let parse = |names: &[&str]| {
            // A test checks that every default is a valid key.
            Binding(
                names
                    .iter()
                    .filter_map(|name| Chord::parse(name).ok())
                    .collect(),
            )
        };
        Self(
            DEFAULTS
                .iter()
                .map(|(action, names)| (*action, parse(names)))
                .collect(),
        )
    }
}

impl Keymap {
    /// Applies the configuration to the defaults.
    ///
    /// `older` holds the single-character settings from before the `[keys]`
    /// section, which `configured` overrides.
    ///
    /// # Errors
    ///
    /// Returns a message when one key has two meanings in the same place, or
    /// when a dialog could not be used from inside a text field.
    pub fn new(
        older: &[(Action, char)],
        configured: BTreeMap<Action, Binding>,
        esc_quits: bool,
    ) -> Result<Self, String> {
        let mut keymap = Self::default();
        for (action, key) in older {
            let chord = Chord::new(KeyCode::Char(*key), KeyModifiers::NONE);
            keymap.0.insert(*action, Binding(vec![chord]));
        }
        keymap.0.extend(configured);
        if esc_quits && let Some(quit) = keymap.0.get_mut(&Action::Quit) {
            let esc = Chord::new(KeyCode::Esc, KeyModifiers::NONE);
            if !quit.0.contains(&esc) {
                quit.0.push(esc);
            }
        }
        keymap.check()?;
        Ok(keymap)
    }

    fn check(&self) -> Result<(), String> {
        for context in Context::ALL {
            let mut seen: Vec<(Chord, Action)> = Vec::new();
            for action in context.actions() {
                let chords = self.chords(action);
                if context == Context::Text && chords.iter().all(|chord| chord.is_typed()) {
                    return Err(format!(
                        "`{}` needs a key that does not type a character, because it is used in \
                         text fields",
                        name(action)
                    ));
                }
                for chord in chords {
                    if let Some((_, other)) = seen.iter().find(|(used, _)| used == chord) {
                        return Err(format!(
                            "key `{}` is used for both `{}` and `{}`",
                            chord.label(true),
                            name(*other),
                            name(action)
                        ));
                    }
                }
                seen.extend(chords.iter().map(|chord| (*chord, action)));
            }
        }
        Ok(())
    }

    fn chords(&self, action: Action) -> &[Chord] {
        self.0.get(&action).map_or(&[], |binding| &binding.0)
    }

    /// What `key` means in `context`.
    #[must_use]
    pub fn action(&self, context: Context, key: &KeyEvent) -> Option<Action> {
        let pressed = Chord::new(key.code, key.modifiers);
        if context == Context::Text && pressed.is_typed() {
            return None;
        }
        context
            .actions()
            .into_iter()
            .find(|action| self.chords(*action).contains(&pressed))
    }

    /// The first key of an action, for the help line.
    #[must_use]
    pub fn label(&self, action: Action, ascii: bool) -> String {
        self.chords(action)
            .first()
            .map_or_else(String::new, |chord| chord.label(ascii))
    }

    /// Every key of an action, for the help line.
    #[must_use]
    pub fn labels(&self, action: Action, separator: &str, ascii: bool) -> String {
        self.chords(action)
            .iter()
            .map(|chord| chord.label(ascii))
            .collect::<Vec<_>>()
            .join(separator)
    }
}

/// The name of an action in the configuration file.
fn name(action: Action) -> String {
    let mut name = String::new();
    for c in format!("{action:?}").chars() {
        if c.is_uppercase() && !name.is_empty() {
            name.push('_');
        }
        name.extend(c.to_lowercase());
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configure(text: &str) -> Result<Keymap, String> {
        let keys = toml::from_str(text).map_err(|e: toml::de::Error| e.message().to_owned())?;
        Keymap::new(&[], keys, false)
    }

    fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn defaults_are_valid_and_complete() {
        for (action, names) in DEFAULTS {
            for name in names {
                assert!(Chord::parse(name).is_ok(), "{action:?}: {name}");
            }
        }
        let keymap = Keymap::default();
        keymap.check().expect("the defaults must not clash");
        for action in Context::ALL.into_iter().flat_map(Context::actions) {
            assert!(!keymap.chords(action).is_empty(), "{action:?}");
        }
    }

    #[test]
    fn every_action_can_be_remapped() {
        for (action, _) in DEFAULTS {
            let keymap = configure(&format!("{} = 'f9'", name(action)))
                .unwrap_or_else(|e| panic!("{action:?}: {e}"));
            let context = Context::ALL
                .into_iter()
                .find(|context| context.actions().contains(&action))
                .expect("every action must have a context");
            let pressed = press(KeyCode::F(9), KeyModifiers::NONE);
            assert_eq!(keymap.action(context, &pressed), Some(action));
        }
    }

    #[test]
    fn a_new_key_replaces_the_old_one() {
        let keymap = configure("quit = ['x', 'ctrl+q']").expect("must be valid");
        let action = |code, modifiers| keymap.action(Context::Adapter, &press(code, modifiers));
        assert_eq!(
            action(KeyCode::Char('x'), KeyModifiers::NONE),
            Some(Action::Quit)
        );
        assert_eq!(
            action(KeyCode::Char('q'), KeyModifiers::CONTROL),
            Some(Action::Quit)
        );
        assert_eq!(action(KeyCode::Char('q'), KeyModifiers::NONE), None);
    }

    #[test]
    fn capitals_match_however_the_terminal_reports_shift() {
        let keymap = configure("unpair = 'shift+u'").expect("must be valid");
        for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
            let pressed = press(KeyCode::Char('U'), modifiers);
            assert_eq!(
                keymap.action(Context::PairedDevices, &pressed),
                Some(Action::Unpair)
            );
        }
    }

    #[test]
    fn letters_are_typed_in_text_fields() {
        let keymap = configure("cancel = ['x', 'esc']").expect("must be valid");
        let x = press(KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(keymap.action(Context::Dialog, &x), Some(Action::Cancel));
        assert_eq!(keymap.action(Context::Text, &x), None);
    }

    #[test]
    fn arrows_choose_in_dialogs_and_move_the_cursor_in_text() {
        let keymap = Keymap::default();
        for (code, choice, cursor) in [
            (KeyCode::Left, Action::SelectNo, Action::CursorLeft),
            (KeyCode::Right, Action::SelectYes, Action::CursorRight),
        ] {
            let pressed = press(code, KeyModifiers::NONE);
            assert_eq!(keymap.action(Context::Dialog, &pressed), Some(choice));
            assert_eq!(keymap.action(Context::Text, &pressed), Some(cursor));
        }
    }

    #[test]
    fn bad_bindings_are_explained() {
        for (text, expected) in [
            ("quit = 'u'", "both `quit` and `unpair`"),
            ("cancel = 'x'", "`cancel` needs a key"),
            ("quit = 'insert'", "reserved for screen readers"),
            ("quit = 'ctrl+alt+q'", "reserved for screen readers"),
            ("quit = 'hyper+q'", "unknown modifier `hyper`"),
            ("quit = 'nope'", "unknown key `nope`"),
            ("quit = []", "at least one key"),
            ("fly = 'x'", "unknown variant `fly`"),
        ] {
            let error = configure(text).expect_err(text);
            assert!(error.contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn older_settings_apply_until_overridden() {
        let older = [(Action::Unpair, 'x')];
        let x = press(KeyCode::Char('x'), KeyModifiers::NONE);
        let keymap = Keymap::new(&older, BTreeMap::new(), false).expect("must be valid");
        assert_eq!(
            keymap.action(Context::PairedDevices, &x),
            Some(Action::Unpair)
        );

        let keys = toml::from_str("unpair = 'z'").expect("must be valid");
        let keymap = Keymap::new(&older, keys, true).expect("must be valid");
        assert_eq!(keymap.action(Context::PairedDevices, &x), None);
        let esc = press(KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(
            keymap.action(Context::PairedDevices, &esc),
            Some(Action::Quit)
        );
    }
}

// Rust guideline compliant 2026-05-18
