// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-License-Identifier: GPL-3.0-only

use async_channel::{Receiver, Sender};
use futures::FutureExt;
use tokio::sync::mpsc::UnboundedSender;

use bluer::Address;
use bluer::agent::{
    Agent, DisplayPasskey, DisplayPinCode, ReqError, ReqResult, RequestConfirmation,
    RequestPasskey, RequestPinCode,
};

use crate::{
    event::Event,
    requests::{
        confirmation::Confirmation, enter_passkey::EnterPasskey, enter_pin_code::EnterPinCode,
    },
};

#[derive(Debug, Clone)]
pub struct AuthAgent {
    pub event_sender: UnboundedSender<Event>,
    pub tx_cancel: Sender<()>,
    pub rx_cancel: Receiver<()>,
    pub tx_pin_code: Sender<String>,
    pub rx_pin_code: Receiver<String>,
    pub tx_display_pin_code: Sender<()>,
    pub rx_display_pin_code: Receiver<()>,
    pub tx_display_passkey: Sender<()>,
    pub rx_display_passkey: Receiver<()>,
    pub tx_passkey: Sender<u32>,
    pub rx_passkey: Receiver<u32>,
    pub tx_request_confirmation: Sender<bool>,
    pub rx_request_confirmation: Receiver<bool>,
}

impl AuthAgent {
    pub fn new(sender: UnboundedSender<Event>) -> Self {
        let (tx_passkey, rx_passkey) = async_channel::unbounded();
        let (tx_display_passkey, rx_display_passkey) = async_channel::unbounded();

        let (tx_pin_code, rx_pin_code) = async_channel::unbounded();
        let (tx_display_pin_code, rx_display_pin_code) = async_channel::unbounded();

        let (tx_request_confirmation, rx_request_confirmation) = async_channel::unbounded();
        let (tx_cancel, rx_cancel) = async_channel::unbounded();

        Self {
            event_sender: sender,
            tx_cancel,
            rx_cancel,
            tx_pin_code,
            rx_pin_code,
            tx_display_pin_code,
            rx_display_pin_code,
            tx_display_passkey,
            rx_display_passkey,
            tx_passkey,
            rx_passkey,
            tx_request_confirmation,
            rx_request_confirmation,
        }
    }
}

/// The callbacks that BlueZ uses for a pairing, all answered through `auth`.
#[must_use]
pub fn handlers(auth: &AuthAgent) -> Agent {
    Agent {
        request_default: false,
        request_confirmation: Some(Box::new({
            let auth = auth.clone();
            move |request| request_confirmation(request, auth.clone()).boxed()
        })),
        request_pin_code: Some(Box::new({
            let auth = auth.clone();
            move |request| request_pin_code(request, auth.clone()).boxed()
        })),
        request_passkey: Some(Box::new({
            let auth = auth.clone();
            move |request| request_passkey(request, auth.clone()).boxed()
        })),
        display_pin_code: Some(Box::new({
            let auth = auth.clone();
            move |request| display_pin_code(request, auth.clone()).boxed()
        })),
        display_passkey: Some(Box::new({
            let auth = auth.clone();
            move |request| display_passkey(request, auth.clone()).boxed()
        })),
        ..Default::default()
    }
}

/// Drops answers left over from a request that ended before it was answered.
/// Otherwise a late "yes" would approve the next request unseen.
fn discard<T>(answers: &Receiver<T>) {
    while answers.try_recv().is_ok() {}
}

pub async fn request_confirmation(request: RequestConfirmation, agent: AuthAgent) -> ReqResult<()> {
    confirm(request.adapter, request.device, request.passkey, agent).await
}

async fn confirm(
    adapter: String,
    device: Address,
    passkey: u32,
    agent: AuthAgent,
) -> ReqResult<()> {
    discard(&agent.rx_request_confirmation);
    discard(&agent.rx_cancel);
    agent
        .event_sender
        .send(Event::RequestConfirmation(Confirmation::new(
            adapter, device, passkey,
        )))
        .map_err(|_| ReqError::Canceled)?;

    tokio::select! {
    r = agent.rx_request_confirmation.recv() =>  {
                match r {
                    Ok(v) => {
                        if v { Ok(()) } else { Err(ReqError::Rejected) }
                    }
                    Err(_) => {
                        Err(ReqError::Canceled)
                    }
            }

        }

    _ = agent.rx_cancel.recv() => {
                Err(ReqError::Canceled)
        }

    }
}

pub async fn request_pin_code(request: RequestPinCode, agent: AuthAgent) -> ReqResult<String> {
    discard(&agent.rx_pin_code);
    discard(&agent.rx_cancel);
    agent
        .event_sender
        .send(Event::RequestEnterPinCode(EnterPinCode::new(
            request.adapter,
            request.device,
        )))
        .map_err(|_| ReqError::Canceled)?;

    tokio::select! {
    r = agent.rx_pin_code.recv() =>  {
                match r {
                    Ok(v) => Ok(v),
                    Err(_) => Err(ReqError::Canceled)
                }

        }

    _ = agent.rx_cancel.recv() => {
                Err(ReqError::Canceled)
        }

    }
}

pub async fn request_passkey(request: RequestPasskey, agent: AuthAgent) -> ReqResult<u32> {
    discard(&agent.rx_passkey);
    discard(&agent.rx_cancel);
    agent
        .event_sender
        .send(Event::RequestEnterPasskey(EnterPasskey::new(
            request.adapter,
            request.device,
        )))
        .map_err(|_| ReqError::Canceled)?;

    tokio::select! {
    r = agent.rx_passkey.recv() =>  {
            match r {
                Ok(v) => Ok(v),
                Err(_) => Err(ReqError::Canceled)
            }
        }

    _ = agent.rx_cancel.recv() => {
                Err(ReqError::Canceled)
        }

    }
}

pub async fn display_pin_code(request: DisplayPinCode, agent: AuthAgent) -> ReqResult<()> {
    discard(&agent.rx_display_pin_code);
    discard(&agent.rx_cancel);
    agent
        .event_sender
        .send(Event::RequestDisplayPinCode(
            crate::requests::display_pin_code::DisplayPinCode::new(
                request.adapter,
                request.device,
                request.pincode,
            ),
        ))
        .map_err(|_| ReqError::Canceled)?;

    tokio::select! {
    _ = agent.rx_display_pin_code.recv() => {
            Ok(())
        }

    // BlueZ no longer needs the code on screen.
    _ = request.cancel => {
            let _ = agent.event_sender.send(Event::DisplayPinCodeSeen);
            Err(ReqError::Canceled)
        }

    _ = agent.rx_cancel.recv() => {
            Err(ReqError::Canceled)
        }
    }
}

pub async fn display_passkey(request: DisplayPasskey, agent: AuthAgent) -> ReqResult<()> {
    discard(&agent.rx_display_passkey);
    discard(&agent.rx_cancel);
    let _ = agent.event_sender.send(Event::RequestDisplayPasskey(
        crate::requests::display_passkey::DisplayPasskey::new(
            request.adapter,
            request.device,
            request.passkey,
            request.entered,
        ),
    ));

    tokio::select! {
    _ = agent.rx_display_passkey.recv() => {
            Ok(())
        }

    // An error means that a newer request for the same passkey replaced this one,
    // which happens after every digit, so the dialog stays.
    ended = request.cancel => {
            if ended.is_ok() {
                let _ = agent.event_sender.send(Event::DisplayPasskeyCanceled);
            }
            Err(ReqError::Canceled)
        }

    _ = agent.rx_cancel.recv() => {
            let _ = agent.event_sender.send(Event::DisplayPasskeyCanceled);
            Err(ReqError::Canceled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_late_answer_does_not_approve_the_next_request() {
        let (sender, mut events) = tokio::sync::mpsc::unbounded_channel();
        let agent = AuthAgent::new(sender);
        agent.tx_request_confirmation.send(true).await.unwrap();

        let mut answer = Box::pin(confirm("hci0".to_owned(), Address::any(), 1, agent.clone()));
        let early = tokio::time::timeout(std::time::Duration::from_millis(50), &mut answer).await;
        assert!(early.is_err(), "the request must wait for its own answer");
        assert!(events.recv().await.is_some());

        agent.tx_request_confirmation.send(false).await.unwrap();
        assert!(answer.await.is_err());
    }
}
