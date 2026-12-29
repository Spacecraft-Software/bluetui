// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pairing from the command line.
//!
//! Some devices ask for a code or a confirmation while they pair. The answer
//! comes from a flag, or from the user when there is a terminal to ask on.
//! Without either, the pairing is refused and the failure names the flag.

use std::collections::VecDeque;
use std::future::Future;

use bluer::{Address, Device, Session};
use tokio::sync::mpsc::{self, UnboundedReceiver};

use crate::agent::{self, AuthAgent};
use crate::diagnostic::sanitize;
use crate::event::Event;
use crate::linear::{Answer, Question, read_lines};

/// How to answer what a device may ask.
#[derive(Debug, Clone, Default)]
pub struct Answers {
    /// The PIN code to give.
    pub pin: Option<String>,
    /// The passkey to give.
    pub passkey: Option<u32>,
    /// Accept a code to compare without showing a question.
    pub accept: bool,
    /// Ask the user for what is missing.
    pub ask: bool,
}

impl Answers {
    /// The answer given in advance, if there is one for this question.
    fn prepared(&self, question: &Question) -> Option<Answer> {
        match question {
            Question::Confirm { .. } => self.accept.then_some(Answer::Yes),
            Question::PinCode { .. } => self.pin.clone().map(Answer::PinCode),
            Question::Passkey { .. } => self.passkey.map(Answer::Passkey),
            Question::Unpair { .. } => None,
        }
    }
}

/// Why a pairing failed.
#[derive(Debug)]
pub struct Failure {
    /// What BlueZ reported.
    pub error: bluer::Error,
    /// What the device asked for, and the flag that answers it, when nobody
    /// was there to answer.
    pub missing: Option<(&'static str, &'static str)>,
}

/// Pairs with `device`, answering its questions according to `answers`.
///
/// `show` displays a line that the user has to read, such as a code to type.
///
/// # Errors
///
/// Returns a [`Failure`] when the device or the user refuses, or when an answer
/// is missing.
pub async fn pair(
    session: &Session,
    device: &Device,
    name: &str,
    answers: &Answers,
    show: impl FnMut(&str),
) -> Result<(), Failure> {
    let (sender, events) = mpsc::unbounded_channel();
    let auth = AuthAgent::new(sender);
    // The agent answers for as long as the handle lives.
    let _handle = session
        .register_agent(agent::handlers(&auth))
        .await
        .map_err(|error| Failure {
            error,
            missing: None,
        })?;
    let lines = || read_lines();
    drive(device.pair(), &auth, events, name, answers, lines, show).await
}

/// Waits for `pairing` to end and answers the questions that come up meanwhile.
async fn drive(
    pairing: impl Future<Output = bluer::Result<()>>,
    auth: &AuthAgent,
    mut events: UnboundedReceiver<Event>,
    name: &str,
    answers: &Answers,
    mut read: impl FnMut() -> UnboundedReceiver<String>,
    mut show: impl FnMut(&str),
) -> Result<(), Failure> {
    let name = sanitize(name);
    let mut pairing = std::pin::pin!(pairing);
    let mut missing = None;
    let mut shown = None;
    // An answer belongs to the question that was on screen when it was typed.
    let mut open: VecDeque<Question> = VecDeque::new();
    let mut lines: Option<UnboundedReceiver<String>> = None;
    loop {
        let typed = async {
            match lines.as_mut().filter(|_| !open.is_empty()) {
                Some(lines) => lines.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            result = &mut pairing => {
                return result.map_err(|error| Failure { error, missing });
            }
            line = typed => {
                let Some(question) = open.front() else { continue };
                // The end of the input counts as the safe answer.
                match question.answer(line.as_deref().unwrap_or_default()) {
                    Ok(answer) => {
                        if let Some(question) = open.pop_front() {
                            reply(auth, &question, answer).await;
                        }
                    }
                    Err(problem) => show(problem),
                }
                if let Some(question) = open.front() {
                    show(&question.text());
                }
            }
            Some(event) = events.recv() => {
                let question = match event {
                    Event::RequestDisplayPinCode(request) => {
                        show(&format!("Type this PIN code on {name}: {}", sanitize(&request.pin_code)));
                        let _ = auth.tx_display_pin_code.send(()).await;
                        continue;
                    }
                    Event::RequestDisplayPasskey(request) => {
                        // BlueZ repeats the request after every digit.
                        if shown.replace(request.passkey) != Some(request.passkey) {
                            show(&format!(
                                "Type this passkey on {name}, then press Enter there: {:06}",
                                request.passkey
                            ));
                        }
                        let _ = auth.tx_display_passkey.send(()).await;
                        continue;
                    }
                    other => match asked(other, &name) {
                        Some(question) => question,
                        None => continue,
                    },
                };
                if let Some(answer) = answers.prepared(&question) {
                    if let Question::Confirm { passkey, .. } = &question {
                        show(&format!("Accepting {name}, which should show the code {passkey:06}"));
                    }
                    reply(auth, &question, answer).await;
                } else if answers.ask {
                    lines.get_or_insert_with(&mut read);
                    if open.is_empty() {
                        show(&question.text());
                    }
                    open.push_back(question);
                } else {
                    missing = needed(&question);
                    reply(auth, &question, Answer::No).await;
                }
            }
        }
    }
}

/// The question that an event from the pairing agent stands for.
fn asked(event: Event, name: &str) -> Option<Question> {
    let name = name.to_owned();
    let question = |device: Address| (device, name);
    match event {
        Event::RequestConfirmation(request) => {
            let (device, name) = question(request.device);
            Some(Question::Confirm {
                device,
                name,
                passkey: request.passkey,
            })
        }
        Event::RequestEnterPinCode(request) => {
            let (device, name) = question(request.device);
            Some(Question::PinCode { device, name })
        }
        Event::RequestEnterPasskey(request) => {
            let (device, name) = question(request.device);
            Some(Question::Passkey { device, name })
        }
        _ => None,
    }
}

fn needed(question: &Question) -> Option<(&'static str, &'static str)> {
    match question {
        Question::Confirm { .. } => Some(("a confirmation that both codes match", "--yes")),
        Question::PinCode { .. } => Some(("a PIN code", "--pin 0000")),
        Question::Passkey { .. } => Some(("a passkey", "--passkey 000000")),
        Question::Unpair { .. } => None,
    }
}

/// Hands an answer to the pairing agent. A closed channel means that the
/// request is over, and then the answer no longer matters.
async fn reply(auth: &AuthAgent, question: &Question, answer: Answer) {
    let _ = match (question, answer) {
        (Question::Confirm { .. }, answer) => auth
            .tx_request_confirmation
            .send(answer == Answer::Yes)
            .await
            .is_ok(),
        (_, Answer::PinCode(code)) => auth.tx_pin_code.send(code).await.is_ok(),
        (_, Answer::Passkey(passkey)) => auth.tx_passkey.send(passkey).await.is_ok(),
        (_, Answer::Yes | Answer::No) => auth.tx_cancel.send(()).await.is_ok(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requests::{
        confirmation::Confirmation, display_passkey::DisplayPasskey, enter_pin_code::EnterPinCode,
    };

    fn refused() -> bluer::Error {
        bluer::Error {
            kind: bluer::ErrorKind::AuthenticationRejected,
            message: String::new(),
        }
    }

    /// Runs a pairing in which the device asks to compare the code 42.
    async fn confirm(answers: Answers, typed: &[&str]) -> (Result<(), Failure>, Vec<String>) {
        let (sender, events) = mpsc::unbounded_channel();
        let auth = AuthAgent::new(sender);
        let device = async {
            let request = Confirmation::new("hci0".into(), Address::any(), 42);
            let _ = auth.event_sender.send(Event::RequestConfirmation(request));
            match auth.rx_request_confirmation.recv().await {
                Ok(true) => Ok(()),
                _ => Err(refused()),
            }
        };
        let mut shown = Vec::new();
        let read = || {
            let (sender, lines) = mpsc::unbounded_channel();
            for line in typed {
                let _ = sender.send((*line).to_owned());
            }
            lines
        };
        let show = |text: &str| shown.push(text.to_owned());
        let result = drive(device, &auth, events, "Phone", &answers, read, show).await;
        (result, shown)
    }

    #[tokio::test]
    async fn only_a_flag_or_the_user_accepts_a_device() {
        let ask = Answers {
            ask: true,
            ..Answers::default()
        };
        let accept = Answers {
            accept: true,
            ..Answers::default()
        };
        for (answers, typed, accepted) in [
            (Answers::default(), &[][..], false),
            (accept, &[], true),
            (ask.clone(), &["yes\n"], true),
            (ask.clone(), &["what\n", "yes\n"], true),
            (ask.clone(), &["\n"], false),
            // The input ended before anybody answered.
            (ask, &[], false),
        ] {
            let (result, _) = confirm(answers, typed).await;
            assert_eq!(result.is_ok(), accepted, "{typed:?}");
        }
    }

    #[tokio::test]
    async fn a_missing_answer_names_its_flag() {
        let (result, _) = confirm(Answers::default(), &[]).await;
        let missing = result.expect_err("nobody accepted").missing;
        assert_eq!(missing.map(|(_, flag)| flag), Some("--yes"));
    }

    #[tokio::test]
    async fn the_code_to_compare_is_always_shown() {
        for (accept, typed) in [(true, &[][..]), (false, &["no\n"])] {
            let answers = Answers {
                accept,
                ask: true,
                ..Answers::default()
            };
            let (_, shown) = confirm(answers, typed).await;
            assert!(shown[0].contains("000042"), "{shown:?}");
        }
    }

    #[tokio::test]
    async fn a_pin_is_given_and_a_passkey_is_shown_once() {
        let (sender, events) = mpsc::unbounded_channel();
        let auth = AuthAgent::new(sender);
        let device = async {
            for entered in 0..3 {
                let request = DisplayPasskey::new("hci0".into(), Address::any(), 7, entered);
                let _ = auth
                    .event_sender
                    .send(Event::RequestDisplayPasskey(request));
                let _ = auth.rx_display_passkey.recv().await;
            }
            let request = EnterPinCode::new("hci0".into(), Address::any());
            let _ = auth.event_sender.send(Event::RequestEnterPinCode(request));
            assert_eq!(auth.rx_pin_code.recv().await.as_deref(), Ok("1234"));
            Ok(())
        };
        let answers = Answers {
            pin: Some("1234".to_owned()),
            ..Answers::default()
        };
        let mut shown = Vec::new();
        let show = |text: &str| shown.push(text.to_owned());
        let read = || unreachable!("nothing has to be asked");
        let result = drive(device, &auth, events, "Keyboard", &answers, read, show).await;
        assert!(result.is_ok());
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].contains("000007"));
    }
}

// Rust guideline compliant 2026-05-18
