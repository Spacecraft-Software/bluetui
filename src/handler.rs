// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::app::FocusedBlock;
use crate::app::{App, AppResult};
use crate::config::Config;
use crate::event::Event;
use crate::keys::{Action, Context};
use crate::notification::{Notification, NotificationLevel};
use crate::text_edit::{self, Outcome};
use crossterm::event::{KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use futures::StreamExt;
use ratatui::layout::Position;
use tokio::sync::mpsc::UnboundedSender;

/// Applies the device-rename input as the selected device's new alias, then
/// returns focus to the paired-devices list. Shared by the `Enter` and the CUA
/// `Ctrl+S` save paths.
async fn apply_alias(app: &mut App, sender: UnboundedSender<Event>) -> AppResult<()> {
    if let Some(selected_controller) = app.controller_state.selected() {
        let controller = &app.controllers[selected_controller];
        if let Some(index) = app.paired_devices_state.selected() {
            let device = &controller.paired_devices[index];
            match device.set_alias(app.new_alias.value().into()).await {
                Ok(()) => {
                    Notification::send("Set New Alias".into(), NotificationLevel::Info, sender)?;
                }
                Err(e) => {
                    Notification::send(e.into(), NotificationLevel::Error, sender)?;
                }
            }
            app.focused_block = FocusedBlock::PairedDevices;
            app.new_alias.reset();
        }
    }
    Ok(())
}

fn toggle_connect(app: &mut App, sender: UnboundedSender<Event>) {
    if let Some(selected_controller) = app.controller_state.selected() {
        let controller = &app.controllers[selected_controller];
        if let Some(index) = app.paired_devices_state.selected() {
            let addr = controller.paired_devices[index].addr;
            match controller.adapter.device(addr) {
                Ok(device) => {
                    tokio::spawn(async move {
                        match device.is_connected().await {
                            Ok(is_connected) => {
                                if is_connected {
                                    match device.disconnect().await {
                                        Ok(()) => {
                                            let _ = Notification::send(
                                                "Device disconnected".into(),
                                                NotificationLevel::Info,
                                                sender.clone(),
                                            );
                                        }
                                        Err(e) => {
                                            let _ = Notification::send(
                                                e.into(),
                                                NotificationLevel::Error,
                                                sender.clone(),
                                            );
                                        }
                                    }
                                } else {
                                    match device.connect().await {
                                        Ok(()) => {
                                            let _ = Notification::send(
                                                "Device connected".into(),
                                                NotificationLevel::Info,
                                                sender.clone(),
                                            );
                                        }
                                        Err(e) => {
                                            let _ = Notification::send(
                                                e.into(),
                                                NotificationLevel::Error,
                                                sender.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = Notification::send(
                                    e.into(),
                                    NotificationLevel::Error,
                                    sender.clone(),
                                );
                            }
                        }
                    });
                }
                Err(e) => {
                    let _ = Notification::send(e.into(), NotificationLevel::Error, sender.clone());
                }
            }
        }
    }
}

async fn pair(app: &mut App, sender: UnboundedSender<Event>) {
    if let Some(selected_controller) = app.controller_state.selected() {
        let controller = &app.controllers[selected_controller];
        if let Some(index) = app.new_devices_state.selected() {
            let addr = controller.new_devices[index].addr;
            match controller.adapter.device(addr) {
                Ok(device) => match device.alias().await {
                    Ok(device_name) => {
                        let _ = Notification::send(
                            format!("Start pairing with the device {device_name}").into(),
                            NotificationLevel::Info,
                            sender.clone(),
                        );

                        tokio::spawn(async move {
                            match device.pair().await {
                                Ok(()) => {
                                    let _ = Notification::send(
                                        "Device paired".into(),
                                        NotificationLevel::Info,
                                        sender.clone(),
                                    );

                                    let _ = sender.send(Event::NewPairedDevice(device.address()));
                                    match device.set_trusted(true).await {
                                        Ok(()) => {
                                            let _ = Notification::send(
                                                "Device trusted".into(),
                                                NotificationLevel::Info,
                                                sender.clone(),
                                            );
                                        }
                                        Err(e) => {
                                            let _ = Notification::send(
                                                e.into(),
                                                NotificationLevel::Error,
                                                sender.clone(),
                                            );
                                        }
                                    }
                                    match device.connect().await {
                                        Ok(()) => {
                                            let _ = Notification::send(
                                                "Device connected".into(),
                                                NotificationLevel::Info,
                                                sender.clone(),
                                            );
                                        }
                                        Err(e) => {
                                            let _ = Notification::send(
                                                e.into(),
                                                NotificationLevel::Error,
                                                sender.clone(),
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    let _ = Notification::send(
                                        e.into(),
                                        NotificationLevel::Error,
                                        sender.clone(),
                                    );
                                    let _ = sender.send(Event::FailedPairing(device.address()));
                                }
                            }
                        });
                    }
                    Err(e) => {
                        let _ =
                            Notification::send(e.into(), NotificationLevel::Error, sender.clone());
                    }
                },
                Err(e) => {
                    let _ = Notification::send(e.into(), NotificationLevel::Error, sender.clone());
                }
            }
        }
    }
}

/// Removes the device that the open unpair question is about.
async fn unpair(app: &mut App, sender: UnboundedSender<Event>) {
    let target = app
        .controller_state
        .selected()
        .and_then(|index| app.controllers.get(index))
        .zip(app.unpair_target);
    if let Some((controller, address)) = target {
        let _ = match controller.adapter.remove_device(address).await {
            Ok(()) => Notification::send("Device unpaired".into(), NotificationLevel::Info, sender),
            Err(e) => Notification::send(e.into(), NotificationLevel::Error, sender),
        };
    }
    app.unpair_target = None;
    app.focused_block = FocusedBlock::PairedDevices;
}

/// Answers an open yes-or-no question when one of its choices is clicked.
///
/// # Errors
///
/// Returns an error when the answer cannot reach the pairing agent.
pub async fn handle_mouse_event(
    mouse: MouseEvent,
    app: &mut App,
    sender: UnboundedSender<Event>,
) -> AppResult<()> {
    if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
        return Ok(());
    }
    let position = Position::new(mouse.column, mouse.row);
    let Some(choice) = app
        .choice_areas
        .and_then(|areas| areas.iter().position(|area| area.contains(position)))
    else {
        return Ok(());
    };
    let yes = choice == 1;
    match app.focused_block {
        FocusedBlock::RequestConfirmation => {
            if let Some(confirmation) = &mut app.requests.confirmation {
                confirmation.select(yes);
                confirmation.submit(&app.auth_agent).await?;
            }
        }
        FocusedBlock::UnpairConfirmation { .. } if yes => unpair(app, sender).await,
        FocusedBlock::UnpairConfirmation { .. } => app.focused_block = FocusedBlock::PairedDevices,
        _ => {}
    }
    Ok(())
}

pub async fn handle_key_events(
    key_event: KeyEvent,
    app: &mut App,
    sender: UnboundedSender<Event>,
    config: Arc<Config>,
) -> AppResult<()> {
    let context = match app.focused_block {
        FocusedBlock::Adapter => Context::Adapter,
        FocusedBlock::PairedDevices => Context::PairedDevices,
        FocusedBlock::NewDevices => Context::NewDevices,
        FocusedBlock::SetDeviceAliasBox
        | FocusedBlock::EnterPinCode
        | FocusedBlock::EnterPasskey => Context::Text,
        FocusedBlock::RequestConfirmation
        | FocusedBlock::UnpairConfirmation { .. }
        | FocusedBlock::DisplayPinCode
        | FocusedBlock::DisplayPasskey => Context::Dialog,
    };
    let action = config.keymap.action(context, &key_event);
    match app.focused_block {
        FocusedBlock::SetDeviceAliasBox => match action {
            Some(Action::Confirm) => {
                apply_alias(app, sender).await?;
            }

            Some(Action::Cancel) => {
                app.focused_block = FocusedBlock::PairedDevices;
                app.new_alias.reset();
            }
            _ => {
                let outcome = text_edit::edit(
                    &mut app.new_alias,
                    &mut app.clipboard,
                    &mut app.rename_undo,
                    &config.keymap,
                    &key_event,
                );
                if outcome == Outcome::Save {
                    apply_alias(app, sender).await?;
                }
            }
        },
        FocusedBlock::RequestConfirmation => match action {
            Some(Action::Switch) => {
                if let Some(confirmation) = &mut app.requests.confirmation {
                    confirmation.toggle_select();
                }
            }
            Some(choice @ (Action::SelectNo | Action::SelectYes)) => {
                if let Some(confirmation) = &mut app.requests.confirmation {
                    confirmation.select(choice == Action::SelectYes);
                }
            }
            Some(Action::Cancel) => {
                if let Some(confirmation) = &mut app.requests.confirmation {
                    confirmation.cancel(&app.auth_agent).await?;
                }
            }
            Some(Action::Confirm) => {
                if let Some(confirmation) = &mut app.requests.confirmation {
                    confirmation.submit(&app.auth_agent).await?;
                }
            }

            _ => {}
        },
        FocusedBlock::EnterPinCode => {
            if let Some(req) = &mut app.requests.enter_pin_code {
                match action {
                    Some(Action::Cancel) => {
                        req.cancel(&app.auth_agent).await?;
                    }

                    _ => {
                        req.handle_key_events(key_event, &config.keymap, &app.auth_agent)
                            .await?;
                    }
                }
            }
        }
        FocusedBlock::EnterPasskey => {
            if let Some(req) = &mut app.requests.enter_passkey {
                match action {
                    Some(Action::Cancel) => {
                        req.cancel(&app.auth_agent).await?;
                    }

                    _ => {
                        req.handle_key_events(key_event, &config.keymap, &app.auth_agent)
                            .await?;
                    }
                }
            }
        }
        FocusedBlock::DisplayPinCode => {
            if let Some(req) = &mut app.requests.display_pin_code
                && let Some(Action::Cancel | Action::Confirm) = action
            {
                req.submit(&app.auth_agent).await?;
            }
        }
        FocusedBlock::DisplayPasskey => {
            if let Some(req) = &mut app.requests.display_passkey
                && action == Some(Action::Cancel)
            {
                req.cancel(&app.auth_agent).await?;
            }
        }
        FocusedBlock::UnpairConfirmation { ref mut confirm } => match action {
            Some(Action::Cancel) => app.focused_block = FocusedBlock::PairedDevices,
            Some(Action::Switch) => *confirm = !*confirm,
            Some(Action::SelectNo) => *confirm = false,
            Some(Action::SelectYes) => *confirm = true,
            Some(Action::Confirm) => {
                if !*confirm {
                    // the user chose to cancel unpairing
                    app.focused_block = FocusedBlock::PairedDevices;
                    return Ok(());
                }
                unpair(app, sender).await;
            }
            _ => {}
        },

        _ => {
            match action {
                // Exit the app
                Some(Action::Quit) => {
                    app.quit();
                }

                // Switch focus
                Some(Action::NextPane) => match app.focused_block {
                    FocusedBlock::Adapter => {
                        app.focused_block = FocusedBlock::PairedDevices;
                        app.reset_devices_state();
                    }
                    FocusedBlock::PairedDevices => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &app.controllers[selected_controller];
                            if controller.is_scanning.load(Ordering::Relaxed) {
                                app.focused_block = FocusedBlock::NewDevices;
                            } else {
                                app.focused_block = FocusedBlock::Adapter;
                            }
                            app.reset_devices_state();
                        }
                    }
                    FocusedBlock::NewDevices => {
                        app.focused_block = FocusedBlock::Adapter;
                        app.new_devices_state.select(None);
                    }
                    _ => {}
                },

                Some(Action::PreviousPane) => match app.focused_block {
                    FocusedBlock::Adapter => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &app.controllers[selected_controller];
                            if controller.is_scanning.load(Ordering::Relaxed) {
                                app.focused_block = FocusedBlock::NewDevices;
                            } else {
                                app.focused_block = FocusedBlock::PairedDevices;
                            }
                            app.reset_devices_state();
                        }
                    }
                    FocusedBlock::PairedDevices => {
                        app.focused_block = FocusedBlock::Adapter;
                        app.paired_devices_state.select(None);
                    }
                    FocusedBlock::NewDevices => {
                        app.focused_block = FocusedBlock::PairedDevices;
                        app.new_devices_state.select(None);
                    }
                    _ => {}
                },

                // scroll down
                Some(Action::Down) => match app.focused_block {
                    FocusedBlock::Adapter if !app.controllers.is_empty() => {
                        let i = match app.controller_state.selected() {
                            Some(i) if i < app.controllers.len() - 1 => i + 1,
                            _ => 0,
                        };

                        app.controller_state.select(Some(i));
                    }

                    FocusedBlock::PairedDevices => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &mut app.controllers[selected_controller];

                            if !controller.paired_devices.is_empty() {
                                let i = match app.paired_devices_state.selected() {
                                    Some(i) if i < controller.paired_devices.len() - 1 => i + 1,
                                    _ => 0,
                                };

                                app.paired_devices_state.select(Some(i));
                            }
                        }
                    }

                    FocusedBlock::NewDevices => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &mut app.controllers[selected_controller];

                            if !controller.new_devices.is_empty() {
                                let i = match app.new_devices_state.selected() {
                                    Some(i) if i < controller.new_devices.len() - 1 => i + 1,
                                    _ => 0,
                                };

                                app.new_devices_state.select(Some(i));
                            }
                        }
                    }

                    _ => {}
                },

                // scroll up
                Some(Action::Up) => match app.focused_block {
                    FocusedBlock::Adapter if !app.controllers.is_empty() => {
                        let i = match app.controller_state.selected() {
                            Some(i) => {
                                if i > 0 {
                                    i - 1
                                } else {
                                    app.controllers.len() - 1
                                }
                            }
                            None => 0,
                        };

                        app.controller_state.select(Some(i));
                    }

                    FocusedBlock::PairedDevices => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &mut app.controllers[selected_controller];
                            if !controller.paired_devices.is_empty() {
                                let i = match app.paired_devices_state.selected() {
                                    Some(i) => {
                                        if i > 0 {
                                            i - 1
                                        } else {
                                            controller.paired_devices.len() - 1
                                        }
                                    }
                                    None => 0,
                                };
                                app.paired_devices_state.select(Some(i));
                            }
                        }
                    }

                    FocusedBlock::NewDevices => {
                        if let Some(selected_controller) = app.controller_state.selected() {
                            let controller = &mut app.controllers[selected_controller];
                            if !controller.new_devices.is_empty() {
                                let i = match app.new_devices_state.selected() {
                                    Some(i) => {
                                        if i > 0 {
                                            i - 1
                                        } else {
                                            controller.new_devices.len() - 1
                                        }
                                    }
                                    None => 0,
                                };
                                app.new_devices_state.select(Some(i));
                            }
                        }
                    }
                    _ => {}
                },

                // Start/Stop Scan
                Some(Action::ToggleScanning) => {
                    if let Some(selected_controller) = app.controller_state.selected() {
                        let controller = &app.controllers[selected_controller];

                        if controller.is_scanning.load(Ordering::Relaxed) {
                            controller
                                .is_scanning
                                .store(false, std::sync::atomic::Ordering::Relaxed);

                            Notification::send(
                                "Scanning stopped".into(),
                                NotificationLevel::Info,
                                sender,
                            )?;

                            app.spinner.active = false;
                        } else {
                            controller
                                .is_scanning
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                            app.spinner.active = true;
                            let adapter = controller.adapter.clone();
                            let is_scanning = controller.is_scanning.clone();
                            tokio::spawn(async move {
                                let _ = Notification::send(
                                    "Scanning started".into(),
                                    NotificationLevel::Info,
                                    sender.clone(),
                                );

                                match adapter.discover_devices().await {
                                    Ok(mut discover) => {
                                        while let Some(_evt) = discover.next().await {
                                            if !is_scanning.load(Ordering::Relaxed) {
                                                break;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        let _ = Notification::send(
                                            e.into(),
                                            NotificationLevel::Error,
                                            sender.clone(),
                                        );
                                    }
                                }
                            });
                        }
                    }
                }

                _ => {
                    match app.focused_block {
                        FocusedBlock::PairedDevices => {
                            match action {
                                // Unpair
                                Some(Action::Unpair) => {
                                    app.unpair_target = app
                                        .controller_state
                                        .selected()
                                        .and_then(|index| app.controllers.get(index))
                                        .zip(app.paired_devices_state.selected())
                                        .and_then(|(controller, index)| {
                                            controller.paired_devices.get(index)
                                        })
                                        .map(|device| device.addr);
                                    app.focused_block =
                                        FocusedBlock::UnpairConfirmation { confirm: false }
                                }

                                // Connect / Disconnect
                                Some(Action::Activate) => toggle_connect(app, sender),

                                // Trust / Untrust
                                Some(Action::ToggleTrust) => {
                                    if let Some(selected_controller) =
                                        app.controller_state.selected()
                                    {
                                        let controller = &app.controllers[selected_controller];
                                        if let Some(index) = app.paired_devices_state.selected() {
                                            let addr = controller.paired_devices[index].addr;
                                            match controller.adapter.device(addr) {
                                                Ok(device) => {
                                                    tokio::spawn(async move {
                                                        match device.is_trusted().await {
                                                            Ok(is_trusted) => {
                                                                if is_trusted {
                                                                    match device
                                                                        .set_trusted(false)
                                                                        .await
                                                                    {
                                                                        Ok(()) => {
                                                                            let _ = Notification::send(
                                                                        "Device untrusted"
                                                                            .into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                        }
                                                                        Err(e) => {
                                                                            let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                        }
                                                                    }
                                                                } else {
                                                                    match device
                                                                        .set_trusted(true)
                                                                        .await
                                                                    {
                                                                        Ok(()) => {
                                                                            let _ = Notification::send(
                                                                        "Device trusted"
                                                                            .into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                        }

                                                                        Err(e) => {
                                                                            let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            Err(e) => {
                                                                let _ = Notification::send(
                                                                    e.into(),
                                                                    NotificationLevel::Error,
                                                                    sender.clone(),
                                                                );
                                                            }
                                                        }
                                                    });
                                                }
                                                Err(e) => {
                                                    let _ = Notification::send(
                                                        e.into(),
                                                        NotificationLevel::Error,
                                                        sender.clone(),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }

                                // Favorite / Unfavorite
                                Some(Action::ToggleFavorite) => {
                                    if let Some(selected_controller) =
                                        app.controller_state.selected()
                                    {
                                        let controller = &app.controllers[selected_controller];
                                        if let Some(index) = app.paired_devices_state.selected() {
                                            let address = controller.paired_devices[index].addr;
                                            let _ = sender.send(Event::ToggleFavorite(address));
                                        }
                                    }
                                }

                                Some(Action::Rename) => {
                                    app.focused_block = FocusedBlock::SetDeviceAliasBox;
                                }

                                _ => {}
                            }
                        }

                        FocusedBlock::Adapter => {
                            match action {
                                // toggle pairing
                                Some(Action::TogglePairing) => {
                                    if let Some(selected_controller) =
                                        app.controller_state.selected()
                                    {
                                        let adapter = &app.controllers[selected_controller].adapter;
                                        tokio::spawn({
                                            let adapter = adapter.clone();
                                            async move {
                                                match adapter.is_pairable().await {
                                                    Ok(is_pairable) => {
                                                        if is_pairable {
                                                            match adapter.set_pairable(false).await
                                                            {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter unpairable".into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        } else {
                                                            match adapter.set_pairable(true).await {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter pairable".into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        let _ = Notification::send(
                                                            e.into(),
                                                            NotificationLevel::Error,
                                                            sender.clone(),
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }

                                // toggle power
                                Some(Action::TogglePower) => {
                                    if let Some(selected_controller) =
                                        app.controller_state.selected()
                                    {
                                        let adapter = &app.controllers[selected_controller].adapter;
                                        tokio::spawn({
                                            let adapter = adapter.clone();
                                            async move {
                                                match adapter.is_powered().await {
                                                    Ok(is_powered) => {
                                                        if is_powered {
                                                            match adapter.set_powered(false).await {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter powered off"
                                                                            .into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        } else {
                                                            match adapter.set_powered(true).await {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter powered on".into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        let _ = Notification::send(
                                                            e.into(),
                                                            NotificationLevel::Error,
                                                            sender.clone(),
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }

                                // toggle discovery
                                Some(Action::ToggleDiscovery) => {
                                    if let Some(selected_controller) =
                                        app.controller_state.selected()
                                    {
                                        let adapter = &app.controllers[selected_controller].adapter;
                                        tokio::spawn({
                                            let adapter = adapter.clone();
                                            async move {
                                                match adapter.is_discoverable().await {
                                                    Ok(is_discoverable) => {
                                                        if is_discoverable {
                                                            match adapter
                                                                .set_discoverable(false)
                                                                .await
                                                            {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter undiscoverable"
                                                                            .into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        } else {
                                                            match adapter
                                                                .set_discoverable(true)
                                                                .await
                                                            {
                                                                Ok(()) => {
                                                                    let _ = Notification::send(
                                                                        "Adapter discoverable"
                                                                            .into(),
                                                                        NotificationLevel::Info,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                                Err(e) => {
                                                                    let _ = Notification::send(
                                                                        e.into(),
                                                                        NotificationLevel::Error,
                                                                        sender.clone(),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        let _ = Notification::send(
                                                            e.into(),
                                                            NotificationLevel::Error,
                                                            sender.clone(),
                                                        );
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }

                                _ => {}
                            }
                        }

                        // Pair new device
                        FocusedBlock::NewDevices if action == Some(Action::Activate) => {
                            pair(app, sender).await;
                        }

                        _ => {}
                    }
                }
            }
        }
    }

    Ok(())
}
