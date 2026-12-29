// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Editing of single-line text inputs (The Steelbore Standard §10).
//!
//! Every text field (device rename, PIN entry, passkey entry) routes its keys
//! through [`edit`]. The clipboard is app-local (a plain [`String`]) — no system
//! clipboard dependency, satisfying the Privacy-Friendly Application policy (§9).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tui_input::{Input, InputRequest};

use crate::keys::{Action, Context, Keymap};

/// The result of routing a key event to a text field.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The key was used for editing, or has no meaning in a text field.
    Done,
    /// The save key was pressed; the caller should submit the field.
    Save,
}

/// Applies a key to `input`, using an app-local `clipboard` and a one-step
/// `undo` snapshot of the text before the last cut or paste.
pub fn edit(
    input: &mut Input,
    clipboard: &mut String,
    undo: &mut Option<String>,
    keymap: &Keymap,
    key: &KeyEvent,
) -> Outcome {
    let request = match keymap.action(Context::Text, key) {
        Some(Action::Save) => return Outcome::Save,
        Some(Action::Copy) => {
            input.value().clone_into(clipboard);
            return Outcome::Done;
        }
        Some(Action::Cut) => {
            *undo = Some(input.value().to_owned());
            input.value().clone_into(clipboard);
            input.reset();
            return Outcome::Done;
        }
        Some(Action::Paste) => {
            *undo = Some(input.value().to_owned());
            for character in clipboard.chars() {
                input.handle(InputRequest::InsertChar(character));
            }
            return Outcome::Done;
        }
        Some(Action::Undo) => {
            if let Some(previous) = undo.take() {
                *input = Input::new(previous);
            }
            return Outcome::Done;
        }
        Some(Action::CursorLeft) => InputRequest::GoToPrevChar,
        Some(Action::CursorRight) => InputRequest::GoToNextChar,
        Some(Action::WordLeft) => InputRequest::GoToPrevWord,
        Some(Action::WordRight) => InputRequest::GoToNextWord,
        Some(Action::LineStart) => InputRequest::GoToStart,
        Some(Action::LineEnd) => InputRequest::GoToEnd,
        Some(Action::DeleteBackward) => InputRequest::DeletePrevChar,
        Some(Action::DeleteForward) => InputRequest::DeleteNextChar,
        Some(Action::DeleteWordBackward) => InputRequest::DeletePrevWord,
        Some(Action::DeleteWordForward) => InputRequest::DeleteNextWord,
        Some(Action::DeleteLine) => InputRequest::DeleteLine,
        Some(Action::DeleteToEnd) => InputRequest::DeleteTillEnd,
        Some(Action::Yank) => InputRequest::Yank,
        Some(_) => return Outcome::Done,
        None => match key.code {
            // Control and Alt together are how some terminals send AltGr.
            KeyCode::Char(character)
                if (key.modifiers - KeyModifiers::SHIFT).is_empty()
                    || key.modifiers == KeyModifiers::CONTROL | KeyModifiers::ALT =>
            {
                InputRequest::InsertChar(character)
            }
            _ => return Outcome::Done,
        },
    };
    input.handle(request);
    Outcome::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_editing_and_undo() {
        let (mut input, mut clipboard, mut undo) = (Input::default(), String::new(), None);
        let keymap = Keymap::default();
        let mut press = |code, modifiers| {
            let key = KeyEvent::new(code, modifiers);
            let outcome = edit(&mut input, &mut clipboard, &mut undo, &keymap, &key);
            (outcome, input.value().to_owned())
        };
        press(KeyCode::Char('a'), KeyModifiers::NONE);
        press(KeyCode::Char('B'), KeyModifiers::SHIFT);
        press(KeyCode::Left, KeyModifiers::NONE);
        let (_, text) = press(KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(text, "aqB");
        assert_eq!(press(KeyCode::Char('x'), KeyModifiers::CONTROL).1, "");
        assert_eq!(press(KeyCode::Char('v'), KeyModifiers::CONTROL).1, "aqB");
        assert_eq!(press(KeyCode::Char('z'), KeyModifiers::CONTROL).1, "");
        let (outcome, _) = press(KeyCode::Char('s'), KeyModifiers::CONTROL);
        assert_eq!(outcome, Outcome::Save);
    }
}

// Rust guideline compliant 2026-05-18
