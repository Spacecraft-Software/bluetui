// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    text::{Line, Span, Text},
    widgets::{Block, BorderType, Borders, Clear},
};

use bluer::Address;

use crate::{agent::AuthAgent, app::AppResult, theme::Theme};

#[derive(Debug, Clone)]
pub struct Confirmation {
    pub adapter: String,
    pub device: Address,
    pub passkey: u32,
    confirmed: bool,
}

impl Confirmation {
    pub fn new(adapter: String, device: Address, passkey: u32) -> Self {
        Self {
            adapter,
            device,
            passkey,
            // The question can appear just as the user presses Enter for
            // something else, so that key must not accept the device.
            confirmed: false,
        }
    }

    pub async fn submit(&mut self, agent: &AuthAgent) -> AppResult<()> {
        agent.tx_request_confirmation.send(self.confirmed).await?;
        agent
            .event_sender
            .send(crate::event::Event::ConfirmationSubmitted)?;
        Ok(())
    }

    pub async fn cancel(&mut self, agent: &AuthAgent) -> AppResult<()> {
        agent.tx_cancel.send(()).await?;
        agent
            .event_sender
            .send(crate::event::Event::ConfirmationSubmitted)?;
        Ok(())
    }

    /// Highlights "Yes" or "No" without answering yet.
    pub fn select(&mut self, confirmed: bool) {
        self.confirmed = confirmed;
    }

    pub fn toggle_select(&mut self) {
        self.confirmed = !self.confirmed;
    }

    /// Draws the question and returns where "No" and "Yes" can be clicked.
    pub fn render(&self, frame: &mut Frame, area: Rect, theme: &Theme) -> [Rect; 2] {
        let block = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(8),
            Constraint::Fill(1),
        ])
        .split(area);

        let block = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Max(70),
            Constraint::Fill(1),
        ])
        .split(block[1])[1];

        let (message_block, choices_block) = {
            let chunks = Layout::vertical(
                [
                    Constraint::Length(1),
                    Constraint::Length(3),
                    Constraint::Length(1),
                    Constraint::Length(2),
                    Constraint::Length(1),
                ]
                .as_ref(),
            )
            .split(block);

            (chunks[1], chunks[3])
        };

        let message = Text::from(vec![
            Line::from(vec![
                Span::from("Authentication required for the device "),
                Span::from(self.device.to_string()),
            ])
            .centered(),
            Line::from(""),
            Line::from(vec![
                Span::from("Confirm Passkey "),
                Span::styled(format!("{:06}", self.passkey), theme.input_surface().bold()),
            ])
            .centered(),
        ]);

        let choice = {
            if self.confirmed {
                Line::from(vec![
                    Span::from("No").style(theme.choice_unselected()),
                    Span::from("        "),
                    Span::from("Yes").style(theme.choice_selected()),
                ])
            } else {
                Line::from(vec![
                    Span::from("No").style(theme.choice_selected()),
                    Span::from("        "),
                    Span::from("Yes").style(theme.choice_unselected()),
                ])
            }
        };

        frame.render_widget(Clear, block);

        frame.render_widget(
            Block::new()
                .borders(Borders::ALL)
                .border_type(BorderType::Thick)
                .border_style(theme.dialog_border())
                .style(theme.base()),
            block,
        );
        frame.render_widget(message, message_block);
        frame.render_widget(choice.centered(), choices_block);

        // Each area holds one word and half of the gap between them.
        let [_, no, yes, _] = choices_block.layout(&Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(8),
            Constraint::Length(8),
            Constraint::Fill(1),
        ]));
        [no, yes].map(|area| Rect { height: 1, ..area })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use insta::assert_snapshot;
    use ratatui::{Terminal, backend::TestBackend};
    use rstest::rstest;

    #[test]
    fn a_new_request_starts_on_no() {
        let confirmation = Confirmation::new("a".into(), Address::new(*b"DEADBE"), 1);
        assert!(!confirmation.confirmed);
    }

    #[test]
    fn the_words_are_inside_their_click_areas() {
        for width in [40, 41, 80, 81, 200] {
            let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
            let mut areas = [Rect::ZERO; 2];
            terminal
                .draw(|frame| {
                    let confirmation = Confirmation::new("a".into(), Address::new(*b"DEADBE"), 1);
                    areas = confirmation.render(frame, frame.area(), &Theme::steelbore());
                })
                .unwrap();
            for (area, word) in areas.into_iter().zip(["No", "Yes"]) {
                let text: String = area
                    .positions()
                    .map(|position| terminal.backend().buffer()[position].symbol())
                    .collect();
                assert_eq!(text.trim(), word, "width {width}");
            }
        }
    }

    #[rstest]
    fn render(
        #[values(u32::MIN, 1, u32::MAX)] passkey: u32,
        #[values(true, false)] confirmed: bool,
    ) {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let mut confirmation =
                    Confirmation::new("adapter".to_string(), Address::new(*b"DEADBE"), passkey);

                confirmation.select(confirmed);

                confirmation.render(frame, frame.area(), &Theme::steelbore());
            })
            .unwrap();

        assert_snapshot!(format!("{passkey}-{confirmed}"), terminal.backend());
    }
}
