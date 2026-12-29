// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use ratatui::{
    Frame,
    layout::Rect,
    style::Stylize,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{app::FocusedBlock, config::Config, keys::Action, theme::Theme};

pub struct Help;

impl Help {
    pub fn render(
        frame: &mut Frame,
        area: Rect,
        focused_block: FocusedBlock,
        rendering_block: Rect,
        config: Arc<Config>,
        theme: &Theme,
    ) {
        let keys = &config.keymap;
        let one = |action| Span::from(keys.label(action, config.ascii)).bold();
        let all = |action| Span::from(keys.labels(action, ",", config.ascii)).bold();
        let enter_space = Span::from(keys.labels(
            Action::Activate,
            if config.ascii { "/" } else { " or " },
            config.ascii,
        ))
        .bold();
        let confirm = one(Action::Confirm);
        let cancel = one(Action::Cancel);
        let tab = one(Action::NextPane);
        // The Tab symbol looks like a pair of arrows, so dialogs spell it out.
        let switch = Span::from(keys.label(Action::Switch, true)).bold();
        let choose = Span::from(
            [Action::SelectNo, Action::SelectYes]
                .map(|action| keys.label(action, config.ascii))
                .join("/"),
        )
        .bold();
        let edit = Span::from(
            [Action::Copy, Action::Cut, Action::Paste, Action::Undo]
                .map(|action| keys.label(action, config.ascii))
                .join(" "),
        )
        .bold();
        let help = match focused_block {
            FocusedBlock::PairedDevices => {
                if area.width > 124 {
                    vec![Line::from(vec![
                        all(Action::Up),
                        Span::from("  Up"),
                        Span::from(" | "),
                        all(Action::Down),
                        Span::from("  Down"),
                        Span::from(" | "),
                        one(Action::ToggleScanning),
                        Span::from("  Scan on/off"),
                        Span::from(" | "),
                        one(Action::Unpair),
                        Span::from("  Unpair"),
                        Span::from(" | "),
                        enter_space,
                        Span::from(" Dis/Connect"),
                        Span::from(" | "),
                        one(Action::ToggleTrust),
                        Span::from(" Un/Trust"),
                        Span::from(" | "),
                        one(Action::ToggleFavorite),
                        Span::from(" Un/Favorite"),
                        Span::from(" | "),
                        one(Action::Rename),
                        Span::from(" Rename"),
                        Span::from(" | "),
                        tab,
                        Span::from(" Nav"),
                    ])]
                } else {
                    vec![
                        Line::from(vec![
                            enter_space,
                            Span::from(" Dis/Connect"),
                            Span::from(" | "),
                            one(Action::ToggleScanning),
                            Span::from("  Scan on/off"),
                            Span::from(" | "),
                            one(Action::Unpair),
                            Span::from("  Unpair"),
                            Span::from(" | "),
                            one(Action::ToggleFavorite),
                            Span::from(" Un/Favorite"),
                        ]),
                        Line::from(vec![
                            one(Action::ToggleTrust),
                            Span::from(" Un/Trust"),
                            Span::from(" | "),
                            one(Action::Rename),
                            Span::from(" Rename"),
                            Span::from(" | "),
                            all(Action::Up),
                            Span::from("  Up"),
                            Span::from(" | "),
                            all(Action::Down),
                            Span::from("  Down"),
                            Span::from(" | "),
                            tab,
                            Span::from(" Nav"),
                        ]),
                    ]
                }
            }
            FocusedBlock::NewDevices => vec![Line::from(vec![
                all(Action::Up),
                Span::from("  Up"),
                Span::from(" | "),
                all(Action::Down),
                Span::from("  Down"),
                Span::from(" | "),
                enter_space,
                Span::from(" Pair"),
                Span::from(" | "),
                one(Action::ToggleScanning),
                Span::from("  Scan on/off"),
                Span::from(" | "),
                tab,
                Span::from(" Nav"),
            ])],
            FocusedBlock::Adapter => {
                if area.width > 81 {
                    vec![Line::from(vec![
                        one(Action::ToggleScanning),
                        Span::from("  Scan on/off"),
                        Span::from(" | "),
                        one(Action::TogglePairing),
                        Span::from(" Pairing on/off"),
                        Span::from(" | "),
                        one(Action::TogglePower),
                        Span::from(" Power on/off"),
                        Span::from(" | "),
                        one(Action::ToggleDiscovery),
                        Span::from(" Discovery on/off"),
                        Span::from(" | "),
                        tab,
                        Span::from(" Nav"),
                    ])]
                } else {
                    vec![
                        Line::from(vec![
                            one(Action::ToggleScanning),
                            Span::from("  Scan on/off"),
                            Span::from(" | "),
                            one(Action::TogglePairing),
                            Span::from(" Pairing on/off"),
                        ]),
                        Line::from(vec![
                            one(Action::TogglePower),
                            Span::from(" Power on/off"),
                            Span::from(" | "),
                            one(Action::ToggleDiscovery),
                            Span::from(" Discovery on/off"),
                            Span::from(" | "),
                            tab,
                            Span::from(" Nav"),
                        ]),
                    ]
                }
            }
            FocusedBlock::SetDeviceAliasBox => {
                vec![Line::from(vec![
                    cancel,
                    Span::from(" Discard"),
                    Span::from(" | "),
                    confirm,
                    Span::from(" Apply"),
                    Span::from(" | "),
                    edit,
                    Span::from(" Edit"),
                ])]
            }
            FocusedBlock::RequestConfirmation | FocusedBlock::UnpairConfirmation { .. } => {
                vec![Line::from(vec![
                    confirm,
                    Span::from(" Ok"),
                    Span::from(" | "),
                    cancel,
                    Span::from(" Discard"),
                    Span::from(" | "),
                    choose,
                    Span::from(" Choose"),
                ])]
            }
            FocusedBlock::EnterPinCode | FocusedBlock::EnterPasskey => {
                vec![Line::from(vec![
                    cancel,
                    Span::from(" Discard"),
                    Span::from(" | "),
                    switch,
                    Span::from(" Nav"),
                    Span::from(" | "),
                    confirm,
                    Span::from(" Submit"),
                    Span::from(" | "),
                    edit,
                    Span::from(" Edit"),
                ])]
            }
            FocusedBlock::DisplayPinCode => {
                vec![Line::from(vec![
                    cancel,
                    Span::from(" Discard"),
                    Span::from(" | "),
                    confirm,
                    Span::from(" Ok"),
                ])]
            }
            FocusedBlock::DisplayPasskey => {
                vec![Line::from(vec![cancel, Span::from(" Discard")])]
            }
        };
        let help = Paragraph::new(help).centered().style(theme.help());
        frame.render_widget(help, rendering_block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use insta::assert_snapshot;
    use ratatui::{Terminal, backend::TestBackend};
    use rstest::rstest;

    #[rstest]
    fn render_help(
        #[values(
            FocusedBlock::Adapter,
            FocusedBlock::PairedDevices,
            FocusedBlock::NewDevices,
            FocusedBlock::SetDeviceAliasBox,
            FocusedBlock::RequestConfirmation,
            FocusedBlock::UnpairConfirmation { confirm: false },
            FocusedBlock::EnterPinCode,
            FocusedBlock::EnterPasskey,
            FocusedBlock::DisplayPinCode,
            FocusedBlock::DisplayPasskey
        )]
        focused_block: FocusedBlock,
        #[values(80, 81, 124, 125)] width: u16,
    ) {
        let mut terminal = Terminal::new(TestBackend::new(width, 2)).unwrap();
        terminal
            .draw(|frame| {
                Help::render(
                    frame,
                    frame.area(),
                    focused_block,
                    frame.area(),
                    Config::new(None).unwrap().into(),
                    &Theme::steelbore(),
                );
            })
            .unwrap();

        let snapshot_name = format!("{:?}-{}", focused_block, width);
        assert_snapshot!(snapshot_name, terminal.backend());
    }
}
