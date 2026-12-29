// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-License-Identifier: GPL-3.0-only

use anyhow::anyhow;
use bluer::Address;
use std::time::Duration;

use crossterm::event::{Event as CrosstermEvent, KeyEvent, MouseEvent};
use futures::{FutureExt, StreamExt};
use tokio::sync::mpsc;

use crate::{
    app::AppResult,
    notification::Notification,
    requests::{
        confirmation::Confirmation, display_passkey::DisplayPasskey,
        display_pin_code::DisplayPinCode, enter_passkey::EnterPasskey,
        enter_pin_code::EnterPinCode,
    },
};

#[derive(Clone, Debug)]
pub enum Event {
    Tick,
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Notification(Notification),
    NewPairedDevice(Address),
    ToggleFavorite(Address),
    FailedPairing(Address),
    RequestConfirmation(Confirmation),
    ConfirmationSubmitted,
    RequestEnterPinCode(EnterPinCode),
    PinCodeSumitted,
    RequestEnterPasskey(EnterPasskey),
    RequestDisplayPinCode(DisplayPinCode),
    DisplayPinCodeSeen,
    PasskeySumitted,
    RequestDisplayPasskey(DisplayPasskey),
    DisplayPasskeyCanceled,
}

#[allow(dead_code)]
#[derive(Debug)]
pub struct EventHandler {
    pub sender: mpsc::UnboundedSender<Event>,
    pub receiver: mpsc::UnboundedReceiver<Event>,
    handler: tokio::task::JoinHandle<()>,
}

impl EventHandler {
    pub fn new(tick_rate: u64) -> Self {
        let tick_rate = Duration::from_millis(tick_rate);
        let (sender, receiver) = mpsc::unbounded_channel();
        let sender_task = sender.clone();
        let handler = tokio::spawn(async move {
            let mut reader = crossterm::event::EventStream::new();
            let mut tick = tokio::time::interval(tick_rate);
            loop {
                let tick_delay = tick.tick();
                let crossterm_event = reader.next().fuse();
                let event = tokio::select! {
                    _ = tick_delay => Event::Tick,
                    Some(Ok(event)) = crossterm_event => match event {
                        CrosstermEvent::Key(key)
                            if key.kind == crossterm::event::KeyEventKind::Press =>
                        {
                            Event::Key(key)
                        }
                        CrosstermEvent::Mouse(mouse) => Event::Mouse(mouse),
                        CrosstermEvent::Resize(x, y) => Event::Resize(x, y),
                        _ => continue,
                    },
                };
                // The receiver is gone once the app is shutting down.
                if sender_task.send(event).is_err() {
                    break;
                }
            }
        });
        Self {
            sender,
            receiver,
            handler,
        }
    }

    pub async fn next(&mut self) -> AppResult<Event> {
        self.receiver
            .recv()
            .await
            .ok_or(anyhow!("This is an IO error"))
    }
}
