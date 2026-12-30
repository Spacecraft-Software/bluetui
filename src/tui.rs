// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-License-Identifier: GPL-3.0-only

use crate::app::{App, AppResult};
use crate::event::EventHandler;
use crate::ui;
use crossterm::cursor::{Hide, Show};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::Backend;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use signal_hook::{flag, low_level};
use std::io;
use std::panic;
use std::sync::{Arc, atomic::AtomicBool};
use std::thread;

#[derive(Debug)]
pub struct Tui<B: Backend> {
    terminal: Terminal<B>,
    pub events: EventHandler,
}

impl<B: Backend> Tui<B> {
    pub fn new(terminal: Terminal<B>, events: EventHandler) -> Self {
        Self { terminal, events }
    }

    pub fn init(&mut self) -> AppResult<()>
    where
        <B as Backend>::Error: Sync + Send,
        <B as Backend>::Error: 'static,
    {
        // Both must be in place before the terminal changes.
        let panic_hook = panic::take_hook();
        panic::set_hook(Box::new(move |panic| {
            // Best effort: panicking again here would abort without a message.
            let _ = reset();
            panic_hook(panic);
        }));
        restore_on_signals()?;

        terminal::enable_raw_mode()?;
        // `Terminal::clear` would ask for the cursor position, and fail after two
        // seconds in a terminal that does not answer.
        crossterm::execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            Hide,
            Clear(ClearType::All)
        )?;
        Ok(())
    }

    pub fn draw(&mut self, app: &mut App) -> AppResult<()>
    where
        <B as Backend>::Error: Sync + Send,
        <B as Backend>::Error: 'static,
    {
        self.terminal.draw(|frame| ui::render(app, frame))?;
        Ok(())
    }

    pub fn exit(&mut self) -> AppResult<()>
    where
        <B as Backend>::Error: Sync + Send,
        <B as Backend>::Error: 'static,
    {
        reset()?;
        // Tells ratatui too, which would otherwise try again later.
        self.terminal.show_cursor()?;
        Ok(())
    }
}

/// Undoes every change to the terminal, the newest first.
fn reset() -> io::Result<()> {
    let screen = crossterm::execute!(
        io::stdout(),
        Show,
        DisableMouseCapture,
        LeaveAlternateScreen
    );
    // Also when writing failed.
    terminal::disable_raw_mode().and(screen)
}

/// Restores the terminal when another program ends this one.
///
/// This has a thread of its own because the main one can be blocked, for example
/// while it waits for the D-Bus service. A second signal ends the program at once.
fn restore_on_signals() -> io::Result<()> {
    const SIGNALS: [i32; 3] = [SIGHUP, SIGINT, SIGTERM];
    let ending = Arc::new(AtomicBool::new(false));
    for signal in SIGNALS {
        // In this order: the first signal only sets the flag that arms the second.
        flag::register_conditional_default(signal, Arc::clone(&ending))?;
        flag::register(signal, Arc::clone(&ending))?;
    }
    let mut signals = Signals::new(SIGNALS)?;
    thread::Builder::new()
        .name("signals".to_owned())
        .spawn(move || {
            if let Some(signal) = signals.forever().next() {
                // Held to the end, so that the main thread cannot draw after this.
                let _stdout = io::stdout().lock();
                let _ = reset();
                // Whoever sent the signal sees that it worked.
                let _ = low_level::emulate_default_handler(signal);
            }
        })?;
    Ok(())
}
