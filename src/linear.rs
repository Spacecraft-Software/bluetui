// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interactive command line, used instead of the full-screen interface with
//! `--interactive`, and in accessible mode (Standard §18.2.3).
//!
//! A screen reader reads what is added to the terminal, so this mode only ever
//! adds lines: nothing is redrawn, the cursor is never moved, and the alternate
//! screen is not used. The user types commands, and questions state their
//! choices and default before they wait for an answer.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, atomic::Ordering};
use std::time::Duration;

use bluer::{Adapter, Address};
use futures::StreamExt;
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::task::JoinHandle;

use crate::{
    app::{App, AppResult},
    bluetooth::Controller,
    cli,
    config::Config,
    diagnostic::{self, Diagnostic, Severity, sanitize},
    error::{AppError, ErrorCode, ExitCode, IntoAppError},
    event::Event,
    favorite::save_favorite_devices_to_disk,
    format,
    notification::{Notification, NotificationLevel},
    output::OutputMode,
    theme::Theme,
};

const HELP: &str = "\
Commands. Replace N with the number of a device or adapter.

help: show this list
list: show the adapter in use and the paired devices
new: show the devices found by scanning
adapters: show every adapter
use N: use another adapter

connect N: connect a paired device
disconnect N: disconnect a device
pair N: pair a new device, then trust and connect it
cancel: stop the pairing in progress
unpair N: remove a paired device, after a question
trust N, untrust N: let a device connect by itself, or not
favorite N, unfavorite N: keep a device at the top of the list, or not
rename N NAME: give a device another name

scan: look for new devices
stop: stop looking
power on, power off: turn the adapter on or off
pairable on, pairable off: accept pairing requests, or not
discoverable on, discoverable off: let other devices find this one, or not

quit: leave";

/// Something the user can do to one device.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DeviceAction {
    Connect,
    Disconnect,
    Pair,
    Unpair,
    Trust(bool),
    Favorite(bool),
    Rename(String),
}

/// An on-or-off setting of the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Setting {
    Power,
    Pairable,
    Discoverable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Help,
    List,
    New,
    Adapters,
    Use(usize),
    Device(usize, DeviceAction),
    CancelPairing,
    Scan,
    Stop,
    Set(Setting, bool),
    Quit,
}

/// Reads one line. The error is a complete message for the user.
fn parse(line: &str) -> Result<Command, String> {
    let line = line.trim();
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let word = word.to_lowercase();

    let plain = match word.as_str() {
        "help" | "?" => Some(Command::Help),
        "list" => Some(Command::List),
        "new" => Some(Command::New),
        "adapters" => Some(Command::Adapters),
        "cancel" => Some(Command::CancelPairing),
        "scan" => Some(Command::Scan),
        "stop" => Some(Command::Stop),
        "quit" | "exit" | "q" => Some(Command::Quit),
        _ => None,
    };
    if let Some(command) = plain {
        return if rest.is_empty() {
            Ok(command)
        } else {
            Err(format!("`{word}` takes nothing after it"))
        };
    }

    let setting = match word.as_str() {
        "power" => Some(Setting::Power),
        "pairable" => Some(Setting::Pairable),
        "discoverable" => Some(Setting::Discoverable),
        _ => None,
    };
    if let Some(setting) = setting {
        return match rest.to_lowercase().as_str() {
            "on" => Ok(Command::Set(setting, true)),
            "off" => Ok(Command::Set(setting, false)),
            _ => Err(format!("`{word}` needs `on` or `off` after it")),
        };
    }

    let (number, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let action = match word.as_str() {
        "use" => None,
        "connect" => Some(DeviceAction::Connect),
        "disconnect" => Some(DeviceAction::Disconnect),
        "pair" => Some(DeviceAction::Pair),
        "unpair" => Some(DeviceAction::Unpair),
        "trust" => Some(DeviceAction::Trust(true)),
        "untrust" => Some(DeviceAction::Trust(false)),
        "favorite" => Some(DeviceAction::Favorite(true)),
        "unfavorite" => Some(DeviceAction::Favorite(false)),
        "rename" => {
            let name = cli::parse_text(name.trim()).map_err(|e| format!("bad name: {e}"))?;
            Some(DeviceAction::Rename(name))
        }
        _ => return Err(format!("`{word}` is not a command")),
    };
    let number: usize = number
        .parse()
        .map_err(|_| format!("`{word}` needs a number after it, such as `{word} 1`"))?;
    match action {
        Some(DeviceAction::Rename(name)) if name.is_empty() => {
            Err("`rename` needs a new name after the number".to_owned())
        }
        Some(DeviceAction::Rename(name)) => Ok(Command::Device(number, DeviceAction::Rename(name))),
        _ if !name.is_empty() => Err(format!("`{word}` takes only a number")),
        Some(action) => Ok(Command::Device(number, action)),
        None => Ok(Command::Use(number)),
    }
}

/// A question that waits for the next line the user types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Question {
    Unpair {
        device: Address,
        name: String,
    },
    Confirm {
        device: Address,
        name: String,
        passkey: u32,
    },
    PinCode {
        device: Address,
        name: String,
    },
    Passkey {
        device: Address,
        name: String,
    },
}

/// What a line means as the answer to a [`Question`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Yes,
    No,
    PinCode(String),
    Passkey(u32),
}

impl Question {
    /// Whether BlueZ asked, for a pairing with `address`.
    fn is_pairing_with(&self, address: Address) -> bool {
        match self {
            Self::Unpair { .. } => false,
            Self::Confirm { device, .. }
            | Self::PinCode { device, .. }
            | Self::Passkey { device, .. } => *device == address,
        }
    }

    pub(crate) fn text(&self) -> String {
        match self {
            Self::Unpair { name, .. } => format!(
                "Unpair {name}? You have to pair it again to use it.\n\
                 yes: unpair it\n\
                 no: keep it. This is the default.\n\
                 Type yes or no."
            ),
            Self::Confirm { name, passkey, .. } => format!(
                "{name} wants to pair. Does it show the code {passkey:06}?\n\
                 yes: the code is the same, so pair\n\
                 no: do not pair. This is the default.\n\
                 Type yes or no."
            ),
            Self::PinCode { name, .. } => format!(
                "{name} needs a PIN code to pair.\n\
                 Type the code, 1 to 16 characters.\n\
                 An empty line cancels the pairing. This is the default."
            ),
            Self::Passkey { name, .. } => format!(
                "{name} needs a passkey to pair.\n\
                 Type the number, 0 to 999999.\n\
                 An empty line cancels the pairing. This is the default."
            ),
        }
    }

    pub(crate) fn answer(&self, line: &str) -> Result<Answer, &'static str> {
        let line = line.trim();
        if line.is_empty() {
            return Ok(Answer::No);
        }
        match self {
            Self::Unpair { .. } | Self::Confirm { .. } => match line.to_lowercase().as_str() {
                "yes" | "y" => Ok(Answer::Yes),
                "no" | "n" => Ok(Answer::No),
                _ => Err("the answer must be `yes` or `no`"),
            },
            Self::PinCode { .. } => cli::parse_pin(line)
                .map(Answer::PinCode)
                .map_err(|_| "a PIN code has 1 to 16 characters"),
            Self::Passkey { .. } => line
                .parse()
                .ok()
                .filter(|passkey| *passkey <= cli::MAX_PASSKEY)
                .map(Answer::Passkey)
                .ok_or("a passkey is a number from 0 to 999999"),
        }
    }
}

/// Numbers that stay with their device for the whole session, so that a list
/// that changes order cannot make `unpair 2` mean another device.
#[derive(Debug, Default)]
struct Numbers(Vec<Address>);

impl Numbers {
    fn of(&mut self, address: Address) -> usize {
        let index = self.0.iter().position(|known| *known == address);
        index.unwrap_or_else(|| {
            self.0.push(address);
            self.0.len() - 1
        }) + 1
    }

    fn address(&self, number: usize) -> Option<Address> {
        self.0.get(number.checked_sub(1)?).copied()
    }
}

/// Runs the line-by-line mode until the user quits or the input ends.
///
/// # Errors
///
/// Returns an error when BlueZ cannot be reached or the terminal is gone.
pub async fn run(
    config: Arc<Config>,
    theme: Theme,
    mode: OutputMode,
    floor: Severity,
) -> Result<(), AppError> {
    let (sender, mut events) = mpsc::unbounded_channel();
    let app = App::new(config, theme, sender.clone()).await.into_app(
        ErrorCode::BluetoothUnavailable,
        ExitCode::BluetoothUnavailable,
        "rfkill list bluetooth",
    )?;
    let mut session = Session {
        connected: connections(&app.controllers),
        adapters: names(&app.controllers),
        app,
        sender,
        mode,
        floor,
        numbers: Numbers::default(),
        questions: VecDeque::new(),
        announced: HashSet::new(),
        shown_passkey: None,
        scan: None,
        pairing: None,
        at_prompt: false,
    };
    session.line("bluetui, line by line. Type a command, then press Enter.")?;
    session.line("Type help for the commands, or quit to leave.\n")?;
    session.list()?;

    let mut lines = read_lines();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    while session.app.running {
        session.prompt()?;
        tokio::select! {
            line = lines.recv() => {
                // The end of the input means that nobody can type `quit`.
                let Some(line) = line else { break };
                session.at_prompt = false;
                session.typed(&line).await?;
            }
            Some(event) = events.recv() => session.event(event).await?,
            _ = tick.tick() => session.refresh().await?,
        }
    }
    session.stop_scan();
    Ok(())
}

/// Reads standard input on its own thread, because a blocked read cannot be
/// canceled and must not keep the program from ending.
pub(crate) fn read_lines() -> mpsc::UnboundedReceiver<String> {
    let (sender, receiver) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut bytes = Vec::new();
        while input.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
            if sender
                .send(String::from_utf8_lossy(&bytes).into_owned())
                .is_err()
            {
                break;
            }
            bytes.clear();
        }
    });
    receiver
}

/// Every paired device, and whether it is connected.
fn connections(controllers: &[Controller]) -> HashMap<Address, bool> {
    controllers
        .iter()
        .flat_map(|controller| &controller.paired_devices)
        .map(|device| (device.addr, device.is_connected))
        .collect()
}

fn names(controllers: &[Controller]) -> Vec<String> {
    controllers.iter().map(|c| c.name.clone()).collect()
}

struct Session {
    app: App,
    sender: UnboundedSender<Event>,
    mode: OutputMode,
    floor: Severity,
    numbers: Numbers,
    /// The first question is the one on screen. The others wait, so that an
    /// answer always belongs to the question the user has read.
    questions: VecDeque<Question>,
    connected: HashMap<Address, bool>,
    adapters: Vec<String>,
    announced: HashSet<Address>,
    /// BlueZ repeats the request to show a passkey after every digit.
    shown_passkey: Option<(Address, u32)>,
    scan: Option<JoinHandle<()>>,
    pairing: Option<JoinHandle<()>>,
    at_prompt: bool,
}

impl Session {
    /// Ends the line of a waiting prompt before something else is written.
    fn leave_prompt(&mut self) -> AppResult<()> {
        if std::mem::take(&mut self.at_prompt) {
            writeln!(io::stdout())?;
        }
        Ok(())
    }

    fn line(&mut self, text: &str) -> AppResult<()> {
        self.leave_prompt()?;
        writeln!(io::stdout(), "{text}")?;
        Ok(())
    }

    fn prompt(&mut self) -> AppResult<()> {
        if !self.at_prompt {
            let mut stdout = io::stdout();
            write!(stdout, "> ")?;
            stdout.flush()?;
            self.at_prompt = true;
        }
        Ok(())
    }

    fn say(&mut self, severity: Severity, message: impl Into<String>) -> AppResult<()> {
        if severity < self.floor {
            return Ok(());
        }
        self.leave_prompt()?;
        let code = match severity {
            Severity::Error => diagnostic::ACTION_FAILED,
            Severity::Warn => diagnostic::INPUT_REJECTED,
            Severity::Ok | Severity::Info => diagnostic::ACTION_APPLIED,
        };
        Diagnostic::new(severity, code, message, "bluetui").emit(self.mode, self.floor);
        Ok(())
    }

    fn ask(&mut self, question: Question) -> AppResult<()> {
        self.questions.push_back(question);
        if self.questions.len() == 1 {
            self.show_question()?;
        }
        Ok(())
    }

    fn show_question(&mut self) -> AppResult<()> {
        match self.questions.front().map(Question::text) {
            Some(text) => self.line(&format!("\n{text}")),
            None => Ok(()),
        }
    }

    fn controller(&self) -> Option<&Controller> {
        self.app
            .controllers
            .get(self.app.controller_state.selected()?)
    }

    /// The alias of a device, safe to print, or its address if it is unknown.
    fn name(&self, address: Address) -> String {
        self.app
            .controllers
            .iter()
            .flat_map(|c| c.paired_devices.iter().chain(&c.new_devices))
            .find(|device| device.addr == address)
            .map_or_else(|| address.to_string(), |device| sanitize(&device.alias))
    }

    fn records(&mut self, records: &Value, columns: &[&str]) -> AppResult<()> {
        let text = format::human(records, columns, '\n', true);
        self.line(&text)
    }

    fn list(&mut self) -> AppResult<()> {
        let Some(controller) = self.controller() else {
            return self.line("There is no Bluetooth adapter.");
        };
        let adapter = json!([{
            "adapter": controller.name,
            "power": on_off(controller.is_powered),
            "pairable": on_off(controller.is_pairable),
            "discoverable": on_off(controller.is_discoverable),
            "scanning": self.scan.is_some(),
        }]);
        let paired: Vec<_> = controller
            .paired_devices
            .iter()
            .map(|device| {
                let mut record = json!({
                    "name": device.alias,
                    "connected": device.is_connected,
                    "trusted": device.is_trusted,
                    "favorite": device.is_favorite,
                });
                if let Some(battery) = device.battery_percentage {
                    record["battery"] = format!("{battery} percent").into();
                }
                (device.addr, record)
            })
            .collect();
        self.records(
            &adapter,
            &["adapter", "power", "pairable", "discoverable", "scanning"],
        )?;
        self.line(&format!("Paired devices: {}\n", paired.len()))?;
        self.devices(paired)
    }

    fn new_devices(&mut self) -> AppResult<()> {
        let found: Vec<_> = self.controller().map_or_else(Vec::new, |controller| {
            controller
                .new_devices
                .iter()
                .map(|device| (device.addr, json!({ "name": device.alias })))
                .collect()
        });
        self.line(&format!("New devices: {}\n", found.len()))?;
        self.devices(found)
    }

    fn devices(&mut self, devices: Vec<(Address, Value)>) -> AppResult<()> {
        if devices.is_empty() {
            return Ok(());
        }
        let records: Vec<_> = devices
            .into_iter()
            .map(|(address, mut record)| {
                record["device"] = self.numbers.of(address).into();
                record
            })
            .collect();
        self.records(
            &records.into(),
            &[
                "device",
                "name",
                "connected",
                "trusted",
                "favorite",
                "battery",
            ],
        )
    }

    fn list_adapters(&mut self) -> AppResult<()> {
        let selected = self.app.controller_state.selected();
        let records: Vec<_> = self
            .app
            .controllers
            .iter()
            .enumerate()
            .map(|(index, controller)| {
                json!({
                    "adapter": index + 1,
                    "name": controller.name,
                    "power": on_off(controller.is_powered),
                    "in use": selected == Some(index),
                })
            })
            .collect();
        self.records(&records.into(), &["adapter", "name", "power", "in use"])
    }

    async fn typed(&mut self, line: &str) -> AppResult<()> {
        if let Some(question) = self.questions.front().cloned() {
            return match question.answer(line) {
                Ok(answer) => {
                    self.questions.pop_front();
                    self.answered(question, answer).await?;
                    self.show_question()
                }
                Err(problem) => {
                    self.say(Severity::Warn, problem)?;
                    self.show_question()
                }
            };
        }
        if line.trim().is_empty() {
            return Ok(());
        }
        match parse(line) {
            Ok(command) => self.command(command).await,
            Err(problem) => self.say(Severity::Warn, format!("{problem}; type `help`")),
        }
    }

    async fn answered(&mut self, question: Question, answer: Answer) -> AppResult<()> {
        let agent = self.app.auth_agent.clone();
        match (question, answer) {
            (Question::Unpair { device, name }, Answer::Yes) => self
                .with_adapter(format!("{name} is unpaired"), move |adapter| async move {
                    adapter.remove_device(device).await
                }),
            (Question::Unpair { name, .. }, _) => {
                self.say(Severity::Ok, format!("{name} stays paired"))
            }
            (Question::Confirm { .. }, answer) => {
                let accepted = answer == Answer::Yes;
                agent.tx_request_confirmation.send(accepted).await?;
                Ok(())
            }
            (_, Answer::PinCode(code)) => Ok(agent.tx_pin_code.send(code).await?),
            (_, Answer::Passkey(passkey)) => Ok(agent.tx_passkey.send(passkey).await?),
            (_, Answer::Yes | Answer::No) => Ok(agent.tx_cancel.send(()).await?),
        }
    }

    async fn command(&mut self, command: Command) -> AppResult<()> {
        match command {
            Command::Help => self.line(HELP),
            Command::List => {
                self.refresh().await?;
                self.list()
            }
            Command::New => {
                self.refresh().await?;
                self.new_devices()
            }
            Command::Adapters => self.list_adapters(),
            Command::Use(number) => {
                let index = number.wrapping_sub(1);
                if index >= self.app.controllers.len() {
                    return self.say(Severity::Warn, format!("there is no adapter {number}"));
                }
                self.stop_scan();
                self.app.controller_state.select(Some(index));
                self.list()
            }
            Command::Device(number, action) => self.device(number, action),
            Command::CancelPairing => match self.pairing.take() {
                // Dropping the request makes BlueZ cancel the pairing.
                Some(task) if !task.is_finished() => {
                    task.abort();
                    self.shown_passkey = None;
                    self.say(Severity::Ok, "pairing stopped")
                }
                _ => self.say(Severity::Warn, "no pairing is in progress"),
            },
            Command::Scan => self.start_scan(),
            Command::Stop => {
                let message = if self.stop_scan() {
                    "scanning stopped"
                } else {
                    "scanning is not on"
                };
                self.say(Severity::Ok, message)
            }
            Command::Set(setting, on) => {
                let done = match setting {
                    Setting::Power => "power",
                    Setting::Pairable => "pairable",
                    Setting::Discoverable => "discoverable",
                };
                self.with_adapter(
                    format!("{done} is {}", on_off(on)),
                    move |adapter| async move {
                        match setting {
                            Setting::Power => adapter.set_powered(on).await,
                            Setting::Pairable => adapter.set_pairable(on).await,
                            Setting::Discoverable => adapter.set_discoverable(on).await,
                        }
                    },
                )
            }
            Command::Quit => {
                self.app.quit();
                Ok(())
            }
        }
    }

    fn device(&mut self, number: usize, action: DeviceAction) -> AppResult<()> {
        let found = self.numbers.address(number).and_then(|address| {
            let controller = self.controller()?;
            let paired = controller.paired_devices.iter().find(|d| d.addr == address);
            let new = controller.new_devices.iter().find(|d| d.addr == address);
            let connected = paired.is_some_and(|d| d.is_connected);
            paired.or(new)?;
            Some((address, paired.is_some(), connected))
        });
        let Some((address, is_paired, is_connected)) = found else {
            return self.say(
                Severity::Warn,
                format!("there is no device {number}; type `list` or `new`"),
            );
        };
        let name = self.name(address);
        if is_paired == (action == DeviceAction::Pair) {
            let state = if is_paired { "already" } else { "not" };
            return self.say(Severity::Warn, format!("{name} is {state} paired"));
        }
        match action {
            DeviceAction::Connect if is_connected => {
                self.say(Severity::Ok, format!("{name} is already connected"))
            }
            DeviceAction::Disconnect if !is_connected => {
                self.say(Severity::Ok, format!("{name} is not connected"))
            }
            // The next refresh reports the new state, whoever changed it.
            DeviceAction::Connect => {
                self.say(Severity::Ok, format!("connecting {name}"))?;
                self.with_adapter(String::new(), move |adapter| async move {
                    adapter.device(address)?.connect().await
                })
            }
            DeviceAction::Disconnect => self
                .with_adapter(String::new(), move |adapter| async move {
                    adapter.device(address)?.disconnect().await
                }),
            DeviceAction::Pair => self.pair(address, &name),
            DeviceAction::Unpair => self.ask(Question::Unpair {
                device: address,
                name,
            }),
            DeviceAction::Trust(trusted) => {
                let state = if trusted { "trusted" } else { "not trusted" };
                self.with_adapter(format!("{name} is {state}"), move |adapter| async move {
                    adapter.device(address)?.set_trusted(trusted).await
                })
            }
            DeviceAction::Favorite(favorite) => {
                self.app.favorite_devices.retain(|known| *known != address);
                if favorite {
                    self.app.favorite_devices.push(address);
                }
                match save_favorite_devices_to_disk(&self.app.favorite_devices) {
                    Ok(()) => {
                        let state = if favorite {
                            "a favorite"
                        } else {
                            "not a favorite"
                        };
                        self.say(Severity::Ok, format!("{name} is {state}"))
                    }
                    Err(error) => self.say(Severity::Error, error.to_string()),
                }
            }
            DeviceAction::Rename(alias) => self.with_adapter(
                format!("{name} is now called {alias}"),
                move |adapter| async move { adapter.device(address)?.set_alias(alias).await },
            ),
        }
    }

    /// Does something with the adapter in the background and reports `done`, or
    /// what went wrong. An empty `done` leaves the report to the next refresh.
    fn with_adapter<W, F>(&mut self, done: String, work: W) -> AppResult<()>
    where
        W: FnOnce(Arc<Adapter>) -> F,
        F: Future<Output = bluer::Result<()>> + Send + 'static,
    {
        let Some(adapter) = self.controller().map(|c| c.adapter.clone()) else {
            return self.say(Severity::Warn, "there is no Bluetooth adapter");
        };
        let work = work(adapter);
        let sender = self.sender.clone();
        tokio::spawn(async move {
            match work.await {
                Ok(()) if done.is_empty() => {
                    let _ = sender.send(Event::Tick);
                }
                Ok(()) => {
                    let _ = Notification::send(done.into(), NotificationLevel::Info, sender);
                }
                Err(error) => {
                    let _ = Notification::send(error.into(), NotificationLevel::Error, sender);
                }
            }
        });
        Ok(())
    }

    fn pair(&mut self, address: Address, name: &str) -> AppResult<()> {
        if self
            .pairing
            .as_ref()
            .is_some_and(|task| !task.is_finished())
        {
            return self.say(
                Severity::Warn,
                "another pairing is in progress; type `cancel` to stop it",
            );
        }
        let Some(adapter) = self.controller().map(|c| c.adapter.clone()) else {
            return Ok(());
        };
        self.say(Severity::Ok, format!("pairing with {name}"))?;
        let paired = format!("{name} is paired");
        let sender = self.sender.clone();
        self.pairing = Some(tokio::spawn(async move {
            let result = async {
                let device = adapter.device(address)?;
                if let Err(error) = device.pair().await {
                    let _ = sender.send(Event::FailedPairing(address));
                    return Err(error);
                }
                let _ = Notification::send(paired.into(), NotificationLevel::Info, sender.clone());
                device.set_trusted(true).await?;
                device.connect().await
            }
            .await;
            let _ = match result {
                Ok(()) => sender.send(Event::Tick).map_err(Into::into),
                Err(error) => Notification::send(error.into(), NotificationLevel::Error, sender),
            };
        }));
        Ok(())
    }

    fn start_scan(&mut self) -> AppResult<()> {
        if self.scan.as_ref().is_some_and(|task| !task.is_finished()) {
            return self.say(
                Severity::Ok,
                "scanning is already on; type `stop` to stop it",
            );
        }
        let Some(controller) = self.controller() else {
            return self.say(Severity::Warn, "there is no Bluetooth adapter");
        };
        let adapter = controller.adapter.clone();
        controller.is_scanning.store(true, Ordering::Relaxed);
        let sender = self.sender.clone();
        self.announced.clear();
        self.scan = Some(tokio::spawn(async move {
            match adapter.discover_devices().await {
                Ok(mut found) => while found.next().await.is_some() {},
                Err(error) => {
                    let _ = Notification::send(error.into(), NotificationLevel::Error, sender);
                }
            }
        }));
        self.say(
            Severity::Ok,
            "scanning; new devices are announced, and `stop` ends it",
        )
    }

    /// Stops scanning, and says whether it was on.
    fn stop_scan(&mut self) -> bool {
        if let Some(controller) = self.controller() {
            controller.is_scanning.store(false, Ordering::Relaxed);
        }
        self.scan.take().is_some_and(|task| {
            let was_on = !task.is_finished();
            // Dropping the discovery stream makes BlueZ stop looking.
            task.abort();
            was_on
        })
    }

    /// Reads the current state and announces what changed, once.
    async fn refresh(&mut self) -> AppResult<()> {
        if self.scan.as_ref().is_some_and(JoinHandle::is_finished) {
            self.stop_scan();
        }
        self.app.refresh().await?;

        let adapters = names(&self.app.controllers);
        let before = std::mem::replace(&mut self.adapters, adapters.clone());
        for name in before.iter().filter(|name| !adapters.contains(name)) {
            self.say(Severity::Ok, format!("adapter {name} was removed"))?;
        }
        for name in adapters.iter().filter(|name| !before.contains(name)) {
            self.say(Severity::Ok, format!("adapter {name} was added"))?;
        }

        let now = connections(&self.app.controllers);
        let before = std::mem::replace(&mut self.connected, now.clone());
        for (address, is_connected) in now {
            if before.get(&address).copied().unwrap_or(false) != is_connected {
                let state = if is_connected {
                    "connected"
                } else {
                    "disconnected"
                };
                let name = self.name(address);
                self.say(Severity::Ok, format!("{name} is {state}"))?;
            }
        }

        if self.scan.is_some() {
            let found: Vec<_> = self.controller().map_or_else(Vec::new, |controller| {
                controller
                    .new_devices
                    .iter()
                    // A device without a name has its address as the alias. There
                    // can be dozens, so only `new` reads them out.
                    .filter(|d| d.alias.replace('-', ":") != d.addr.to_string())
                    .map(|device| device.addr)
                    .collect()
            });
            for address in found {
                if self.announced.insert(address) {
                    let number = self.numbers.of(address);
                    let name = self.name(address);
                    self.say(Severity::Ok, format!("found device {number}: {name}"))?;
                }
            }
        }
        Ok(())
    }

    async fn event(&mut self, event: Event) -> AppResult<()> {
        match event {
            Event::Tick => self.refresh().await,
            Event::Notification(notification) => {
                let severity = match notification.level {
                    NotificationLevel::Error => Severity::Error,
                    NotificationLevel::Warning => Severity::Warn,
                    NotificationLevel::Info => Severity::Ok,
                };
                self.say(severity, notification.message.as_str())
            }
            Event::RequestConfirmation(request) => self.ask(Question::Confirm {
                name: self.name(request.device),
                device: request.device,
                passkey: request.passkey,
            }),
            Event::RequestEnterPinCode(request) => self.ask(Question::PinCode {
                name: self.name(request.device),
                device: request.device,
            }),
            Event::RequestEnterPasskey(request) => self.ask(Question::Passkey {
                name: self.name(request.device),
                device: request.device,
            }),
            Event::RequestDisplayPinCode(request) => {
                let name = self.name(request.device);
                let code = sanitize(&request.pin_code);
                self.line(&format!("\nType this PIN code on {name}: {code}"))?;
                // BlueZ expects an answer as soon as the code is on screen.
                Ok(self.app.auth_agent.tx_display_pin_code.send(()).await?)
            }
            Event::RequestDisplayPasskey(request) => {
                let shown = (request.device, request.passkey);
                if self.shown_passkey.replace(shown) != Some(shown) {
                    let name = self.name(request.device);
                    let passkey = request.passkey;
                    self.line(&format!(
                        "\nType this passkey on {name}, then press Enter there: {passkey:06}"
                    ))?;
                }
                Ok(self.app.auth_agent.tx_display_passkey.send(()).await?)
            }
            Event::FailedPairing(address) => {
                self.shown_passkey = None;
                let was_asked = self
                    .questions
                    .front()
                    .is_some_and(|question| question.is_pairing_with(address));
                self.questions
                    .retain(|question| !question.is_pairing_with(address));
                if was_asked {
                    self.line("The pairing ended, so the question no longer needs an answer.")?;
                    self.show_question()?;
                }
                Ok(())
            }
            // The rest belongs to the full-screen interface.
            _ => Ok(()),
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Action;
    use clap::Parser;

    const DEVICE: Address = Address::new([1, 2, 3, 4, 5, 6]);

    /// What the interactive command line and the commands offer for an action of
    /// the full-screen interface. The match has no wildcard, so that a new action
    /// does not compile until somebody decides this.
    fn equivalents(action: Action) -> Option<(&'static str, &'static str)> {
        match action {
            Action::ToggleScanning => Some(("scan", "adapter scan hci0")),
            Action::TogglePairing => Some(("pairable on", "adapter pairable hci0 on")),
            Action::TogglePower => Some(("power off", "adapter power hci0 off")),
            Action::ToggleDiscovery => Some(("discoverable on", "adapter discoverable hci0 on")),
            Action::Activate => Some(("connect 1", "device connect AA:BB:CC:DD:EE:FF")),
            Action::Unpair => Some(("unpair 1", "device unpair AA:BB:CC:DD:EE:FF --yes")),
            Action::ToggleTrust => Some(("trust 1", "device trust AA:BB:CC:DD:EE:FF")),
            Action::ToggleFavorite => Some(("favorite 1", "device favorite AA:BB:CC:DD:EE:FF")),
            Action::Rename => Some(("rename 1 Desk", "device rename AA:BB:CC:DD:EE:FF Desk")),
            // Moving around, answering and editing only exist on a screen.
            Action::Quit
            | Action::NextPane
            | Action::PreviousPane
            | Action::Down
            | Action::Up
            | Action::Confirm
            | Action::Cancel
            | Action::Switch
            | Action::SelectNo
            | Action::SelectYes
            | Action::Copy
            | Action::Cut
            | Action::Paste
            | Action::Undo
            | Action::Save
            | Action::CursorLeft
            | Action::CursorRight
            | Action::WordLeft
            | Action::WordRight
            | Action::LineStart
            | Action::LineEnd
            | Action::DeleteBackward
            | Action::DeleteForward
            | Action::DeleteWordBackward
            | Action::DeleteWordForward
            | Action::DeleteLine
            | Action::DeleteToEnd
            | Action::Yank => None,
        }
    }

    #[test]
    fn every_action_of_the_full_screen_interface_has_equivalents() {
        let offered: Vec<_> = Action::all().filter_map(equivalents).collect();
        assert_eq!(offered.len(), 9);
        // `activate` also pairs and disconnects, and the switches go both ways.
        let more = [
            ("pair 1", "device pair AA:BB:CC:DD:EE:FF --pin 0000"),
            ("disconnect 1", "device disconnect AA:BB:CC:DD:EE:FF"),
            ("untrust 1", "device untrust AA:BB:CC:DD:EE:FF"),
            ("unfavorite 1", "device unfavorite AA:BB:CC:DD:EE:FF"),
        ];
        for (line, command) in offered.into_iter().chain(more) {
            assert!(parse(line).is_ok(), "{line}");
            let args = ["bluetui"].into_iter().chain(command.split(' '));
            assert!(cli::Args::try_parse_from(args).is_ok(), "{command}");
        }
    }

    #[test]
    fn commands_are_read() {
        for (line, expected) in [
            ("  LIST \n", Command::List),
            ("unpair 2", Command::Device(2, DeviceAction::Unpair)),
            ("untrust 1", Command::Device(1, DeviceAction::Trust(false))),
            (
                "rename 3 My  Phone\n",
                Command::Device(3, DeviceAction::Rename("My  Phone".to_owned())),
            ),
            ("power OFF", Command::Set(Setting::Power, false)),
            ("use 1", Command::Use(1)),
        ] {
            assert_eq!(parse(line), Ok(expected), "{line:?}");
        }
    }

    #[test]
    fn unclear_commands_are_explained() {
        for (line, expected) in [
            ("fly", "not a command"),
            ("unpair", "needs a number"),
            ("unpair keyboard", "needs a number"),
            ("unpair 1 2", "only a number"),
            ("rename 1", "needs a new name"),
            ("rename 1 a\u{1b}[2J", "control characters"),
            ("power", "`on` or `off`"),
            ("quit now", "nothing after it"),
        ] {
            let error = parse(line).expect_err(line);
            assert!(error.contains(expected), "{line}: {error}");
        }
    }

    #[test]
    fn every_command_in_the_help_exists() {
        for entry in HELP
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(": "))
        {
            for example in entry.0.split(", ") {
                let line = example.replace(" N", " 1").replace(" NAME", " x");
                let line = if example.ends_with("NAME") {
                    "rename 1 x"
                } else {
                    &line
                };
                assert!(parse(line).is_ok(), "{example}");
            }
        }
    }

    #[test]
    fn questions_state_choices_and_default_and_an_empty_answer_is_safe() {
        let name = "Phone".to_owned();
        let device = DEVICE;
        for question in [
            Question::Unpair {
                device,
                name: name.clone(),
            },
            Question::Confirm {
                device,
                name: name.clone(),
                passkey: 42,
            },
            Question::PinCode {
                device,
                name: name.clone(),
            },
            Question::Passkey { device, name },
        ] {
            let text = question.text();
            assert!(text.contains("Phone") && text.contains("default"), "{text}");
            assert_eq!(question.answer("\n"), Ok(Answer::No));
        }
    }

    #[test]
    fn answers_are_checked() {
        let name = String::new();
        let confirm = Question::Confirm {
            device: DEVICE,
            name: name.clone(),
            passkey: 42,
        };
        assert!(confirm.text().contains("000042"));
        assert_eq!(confirm.answer("Yes"), Ok(Answer::Yes));
        assert!(confirm.answer("connect 3").is_err());

        let passkey = Question::Passkey {
            device: DEVICE,
            name: name.clone(),
        };
        assert_eq!(passkey.answer("000123"), Ok(Answer::Passkey(123)));
        assert!(passkey.answer("1000000").is_err());

        let pin = Question::PinCode {
            device: DEVICE,
            name,
        };
        assert_eq!(pin.answer("12ab"), Ok(Answer::PinCode("12ab".to_owned())));
        assert!(pin.answer("12345678901234567").is_err());
    }

    #[test]
    fn a_device_keeps_its_number() {
        let mut numbers = Numbers::default();
        let other = Address::new([6; 6]);
        assert_eq!((numbers.of(DEVICE), numbers.of(other)), (1, 2));
        assert_eq!(numbers.of(DEVICE), 1);
        assert_eq!(numbers.address(2), Some(other));
        assert_eq!(numbers.address(0), None);
        assert_eq!(numbers.address(3), None);
    }
}

// Rust guideline compliant 2026-05-18
