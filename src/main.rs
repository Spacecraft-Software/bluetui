// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-only

//! `bluetui` entry point.
//!
//! Dual-mode dispatch (Spacecraft Software CLI Standard): a noun-verb
//! subcommand runs the structured, machine-readable CLI; no subcommand launches
//! the interactive TUI on a terminal, or returns a structured error when no
//! interactive terminal is available (agent / piped output).

use std::ffi::OsString;
use std::{io, process::ExitCode as ProcessExitCode, sync::Arc};

use bluetui::{
    accessibility::Accessibility,
    app::{App, FocusedBlock},
    cli::{self, ColorWhen},
    config::Config,
    diagnostic::{self, Diagnostic, Severity},
    error::{AppError, ErrorCode, ExitCode, IntoAppError},
    event::{Event, EventHandler},
    handler::{handle_key_events, handle_mouse_event},
    linear,
    output::{self, OutputMode, RawFlags},
    rfkill,
    theme::Theme,
    theme_resolution::Resolution,
    tui::Tui,
};
use clap::{Parser, error::ErrorKind};
use ratatui::{Terminal, backend::CrosstermBackend};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ProcessExitCode {
    let raw: Vec<OsString> = std::env::args_os().collect();
    let mut args = match cli::Args::try_parse_from(&raw) {
        Ok(args) => args,
        Err(error) => return exit(unparsed(&error, &raw)),
    };
    let config = Config::new(args.globals.config_path.clone());
    let configured = config.as_ref().ok().and_then(|c| c.accessibility.enabled);
    let accessibility = Accessibility::from_host(&args.globals, configured);
    args.globals.one_field_per_line = accessibility.enabled;
    let globals = &args.globals;

    // Resolve the output mode before any side effect so early errors (rfkill,
    // config) are emitted in the right form.
    let resolution = output::resolve_mode(globals);
    let mode = resolution.mode;
    let command = args.command.as_ref().map_or("bluetui", cli::Command::path);

    if globals.quiet && globals.verbose > 0 {
        let error = AppError::new(
            ErrorCode::InvalidArgument,
            ExitCode::Usage,
            "`--quiet` cannot be used with `--verbose`",
            format!("{command} --help"),
        );
        return exit(error.with_command(command).emit(mode));
    }

    if args.interactive && args.command.is_some() {
        let error = AppError::new(
            ErrorCode::InvalidArgument,
            ExitCode::Usage,
            "`--interactive` cannot be used with a subcommand",
            "bluetui --help",
        );
        return exit(error.with_command(command).emit(mode));
    }

    let floor = Severity::floor(globals);
    let theme = resolve_theme(globals, config.as_ref().ok(), mode, floor, command);
    if let Some(value) = &accessibility.ignored {
        Diagnostic::new(
            Severity::Warn,
            diagnostic::VARIABLE_IGNORED,
            format!("`SPACECRAFT_A11Y` must be `1` or `0`; `{value}` was ignored"),
            command,
        )
        .emit(mode, floor);
    }
    Diagnostic::new(
        Severity::Info,
        diagnostic::ACCESSIBILITY,
        format!(
            "accessible mode is {}; chosen by {}",
            if accessibility.enabled { "on" } else { "off" },
            accessibility.source
        ),
        command,
    )
    .emit(mode, floor);
    if resolution.explore_unavailable {
        Diagnostic::new(
            Severity::Warn,
            diagnostic::TUI_FALLBACK,
            "interactive explore mode is unavailable; falling back to `--format json`",
            command,
        )
        .with_hint("bluetui describe --json")
        .emit(mode, floor);
    }
    Diagnostic::new(
        Severity::Info,
        diagnostic::OUTPUT_MODE,
        format!(
            "output mode `{}` was chosen by {}",
            mode.name(),
            resolution.source
        ),
        command,
    )
    .emit(mode, floor);

    exit(match &args.command {
        Some(command) => bluetui::commands::dispatch(command, globals, mode)
            .await
            .unwrap_or_else(|error| error.emit(mode)),
        None => run_default(&args, mode, config, theme).await,
    })
}

fn exit(code: i32) -> ProcessExitCode {
    ProcessExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// Picks the theme and reports how, then uses it for messages as well.
fn resolve_theme(
    globals: &cli::GlobalFlags,
    config: Option<&Config>,
    mode: OutputMode,
    floor: Severity,
    command: &str,
) -> Theme {
    let configured = config.and_then(|config| config.theme.name.as_deref());
    let resolution = Resolution::from_host(Some(globals), configured, globals.one_field_per_line);
    diagnostic::set_theme(resolution.theme());
    // Machine output has no colors, so a skipped theme matters only on request.
    if !mode.is_machine() || floor == Severity::Info {
        for note in &resolution.skipped {
            Diagnostic::new(Severity::Warn, diagnostic::THEME_SKIPPED, note, command)
                .emit(mode, floor);
        }
    }
    Diagnostic::new(
        Severity::Info,
        diagnostic::THEME_RESOLVED,
        format!(
            "theme `{}` is in use; palette chosen by {}, variant by {}",
            resolution.slug(),
            resolution.source,
            resolution.overlay
        ),
        command,
    )
    .emit(mode, floor);
    resolution.theme()
}

/// Handles everything clap does not return as parsed arguments: `--help`,
/// `--version`, and usage errors. Returns the exit code.
fn unparsed(error: &clap::Error, raw: &[OsString]) -> i32 {
    let flags = RawFlags::scan(raw);
    let color = if flags.no_color {
        ColorWhen::Never
    } else {
        ColorWhen::Auto
    };
    let mode = output::resolve(flags.format, color).mode;
    match error.kind() {
        ErrorKind::DisplayVersion if flags.format.is_some() && mode.is_machine() => {
            output::print_version(mode)
                .map_or_else(|error| error.emit(mode), |()| ExitCode::Success.as_i32())
        }
        // A closed pipe is the only way printing fails, and nobody is reading.
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            let _ = error.print();
            ExitCode::Success.as_i32()
        }
        _ => cli::usage_error(error, raw).emit(mode),
    }
}

/// Handles the no-subcommand case: launch the TUI on an interactive terminal,
/// otherwise emit a structured error (an agent or pipe cannot drive the TUI).
async fn run_default(
    args: &cli::Args,
    mode: OutputMode,
    config: Result<Config, AppError>,
    theme: Theme,
) -> i32 {
    if mode.is_human() || mode.is_tui() {
        match run_tui(args, mode, config, theme).await {
            Ok(()) => ExitCode::Success.as_i32(),
            Err(error) => error.or_command("bluetui").emit(mode),
        }
    } else {
        AppError::new(
            ErrorCode::MissingArgument,
            ExitCode::Usage,
            "no subcommand was given and no interactive terminal is available",
            "bluetui describe --json",
        )
        .with_command("bluetui")
        .emit(mode)
    }
}

/// Sets up the terminal, runs the event loop, and restores the terminal.
async fn run_tui(
    args: &cli::Args,
    mode: OutputMode,
    config: Result<Config, AppError>,
    theme: Theme,
) -> Result<(), AppError> {
    let globals = &args.globals;
    rfkill::check()?;

    let mut config = config?;
    config.ascii |= globals.ascii;
    let mut line_by_line = args.interactive || globals.one_field_per_line;
    if !line_by_line && output::is_dumb_term() {
        Diagnostic::new(
            Severity::Warn,
            diagnostic::TUI_FALLBACK,
            "this terminal cannot show the full-screen interface (`TERM` is `dumb` or not \
             set); using the interactive command line",
            "bluetui",
        )
        .emit(mode, Severity::floor(globals));
        line_by_line = true;
    }
    if line_by_line {
        return linear::run(Arc::new(config), theme, mode, Severity::floor(globals)).await;
    }
    let theme = config.theme.customize(theme);
    // crossterm drops every color under `NO_COLOR`; a theme that was named with
    // its variant outranks that, and `--no-color` must work without it.
    crossterm::style::force_color_output(!theme.is_mono());
    let config = Arc::new(config);

    let backend = CrosstermBackend::new(io::stdout());
    let terminal = Terminal::new(backend).map_err(anyhow::Error::from)?;
    let events = EventHandler::new(1_000);
    let mut tui = Tui::new(terminal, events);

    // Restore the terminal on every path out, then report what went wrong.
    let result = match tui.init() {
        Ok(()) => event_loop(&mut tui, config, theme).await,
        Err(error) => Err(error.into()),
    };
    tui.exit()?;
    result
}

/// Runs the TUI until the user quits or something fails.
async fn event_loop(
    tui: &mut Tui<CrosstermBackend<io::Stdout>>,
    config: Arc<Config>,
    theme: Theme,
) -> Result<(), AppError> {
    let mut app = App::new(config.clone(), theme, tui.events.sender.clone())
        .await
        .into_app(
            ErrorCode::BluetoothUnavailable,
            ExitCode::BluetoothUnavailable,
            "rfkill list bluetooth",
        )?;

    while app.running {
        tui.draw(&mut app)?;
        match tui.events.next().await? {
            Event::Tick => {
                app.tick().await?;
            }
            Event::Key(key_event) => {
                handle_key_events(
                    key_event,
                    &mut app,
                    tui.events.sender.clone(),
                    config.clone(),
                )
                .await?;
            }
            Event::Notification(notification) => {
                app.notifications.push(notification);
            }
            Event::NewPairedDevice(address) => {
                if app
                    .requests
                    .display_passkey
                    .as_ref()
                    .is_some_and(|req| req.device == address)
                {
                    app.requests.display_passkey = None;
                }

                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::ToggleFavorite(address) => {
                if let Some(pos) = app
                    .favorite_devices
                    .iter()
                    .position(|favorite| *favorite == address)
                {
                    app.favorite_devices.swap_remove(pos);
                } else {
                    app.favorite_devices.push(address);
                }
            }

            Event::RequestConfirmation(request) => {
                app.requests.init_confirmation(request);
                app.focused_block = FocusedBlock::RequestConfirmation;
            }

            Event::ConfirmationSubmitted => {
                app.requests.confirmation = None;
                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::RequestEnterPinCode(request) => {
                app.requests.init_enter_pin_code(request);
                app.focused_block = FocusedBlock::EnterPinCode;
            }

            Event::PinCodeSumitted => {
                app.requests.enter_pin_code = None;
                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::RequestEnterPasskey(request) => {
                app.requests.init_enter_passkey(request);
                app.focused_block = FocusedBlock::EnterPasskey;
            }

            Event::PasskeySumitted => {
                app.requests.enter_passkey = None;
                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::RequestDisplayPinCode(request) => {
                app.requests.init_display_pin_code(request);
                app.focused_block = FocusedBlock::DisplayPinCode;
            }

            Event::DisplayPinCodeSeen => {
                app.requests.display_pin_code = None;
                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::RequestDisplayPasskey(request) => {
                app.requests.init_display_passkey(request);
                app.focused_block = FocusedBlock::DisplayPasskey;
            }

            Event::DisplayPasskeyCanceled => {
                app.requests.display_passkey = None;
                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::FailedPairing(address) => {
                if app
                    .requests
                    .display_passkey
                    .as_ref()
                    .is_some_and(|req| req.device == address)
                {
                    app.requests.display_passkey = None;
                }
                // The request is over, so its question must not stay on screen.
                app.requests
                    .confirmation
                    .take_if(|req| req.device == address);
                app.requests
                    .enter_pin_code
                    .take_if(|req| req.device == address);
                app.requests
                    .enter_passkey
                    .take_if(|req| req.device == address);
                app.requests
                    .display_pin_code
                    .take_if(|req| req.device == address);

                app.focused_block = FocusedBlock::PairedDevices;
            }

            Event::Mouse(mouse) => {
                handle_mouse_event(mouse, &mut app, tui.events.sender.clone()).await?;
            }

            Event::Resize(_, _) => {}
        }
    }

    Ok(())
}
