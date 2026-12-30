// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! CLI command handlers (Phases 1–2).
//!
//! Each handler returns the numeric exit code on success or an [`AppError`] on
//! failure. Data commands reuse [`bluetooth_query`] and project onto the DTOs in
//! [`crate::dto`]; write commands reuse the same `bluer` calls as the TUI and
//! honor `--dry-run`; `schema`/`describe` are pure and never touch BlueZ.

use std::io::IsTerminal;
use std::str::FromStr;
use std::time::Duration;

use bluer::Address;
use futures::StreamExt;
use serde_json::{Value, json};

use crate::bluetooth::Controller;
use crate::bluetooth_query::{self, Query};
use crate::cli::{
    AdapterCommand, Command, DeviceCommand, GlobalFlags, MAX_ALIAS_BYTES, MAX_PASSKEY,
    MAX_PIN_BYTES, MAX_SCAN_SECONDS, OnOff, SchemaArgs,
};
use crate::diagnostic::{self, Diagnostic, Severity, sanitize};
use crate::dto::{ADAPTER_DETAIL_FIELDS, ADAPTER_FIELDS, AdapterDto, DEVICE_FIELDS, DeviceDto};
use crate::error::{AppError, ErrorCode, ExitCode, IntoAppError, explain};
use crate::favorite::{read_favorite_devices_from_disk, save_favorite_devices_to_disk};
use crate::linear::{Answer, Question, read_lines};
use crate::output::{
    self, MAINTAINER, OutputMode, Response, TOOL, VERSION, WEBSITE, is_agent_env, is_ci_env,
};
use crate::pairing::{self, Answers};

/// Hint pointing at the most useful recovery command for BlueZ failures.
const BLUEZ_HINT: &str = "rfkill list bluetooth";

/// Fields of the result of a write command.
const ACTION_FIELDS: &[&str] = &["action", "target", "state", "dry_run", "applied"];
/// Fields of an `adapter scan` result, including those of its dry run.
const SCAN_FIELDS: &[&str] = &[
    "adapter",
    "duration_seconds",
    "discovered",
    "action",
    "target",
    "dry_run",
    "applied",
];
/// Fields of the `describe` manifest.
const DESCRIBE_FIELDS: &[&str] = &[
    "tool",
    "version",
    "maintainer",
    "website",
    "environment",
    "commands",
    "global_flags",
    "output_formats",
    "exit_codes",
];

/// Routes a parsed [`Command`] to its handler.
///
/// # Errors
///
/// Returns an [`AppError`] when the command fails; the caller emits it and uses
/// the carried exit code.
pub async fn dispatch(
    command: &Command,
    globals: &GlobalFlags,
    mode: OutputMode,
) -> Result<i32, AppError> {
    let result = async {
        output::check_fields(globals, columns(command))?;
        match command {
            Command::Adapter { verb } => adapter(verb, globals, mode).await,
            Command::Device { verb } => device(verb, globals, mode).await,
            Command::Schema(args) => schema(args, mode, globals),
            Command::Describe => describe(globals, mode),
        }
    }
    .await;
    result.map_err(|error: AppError| error.or_command(command.path()))
}

/// Every field that `command` can output, in display order.
fn columns(command: &Command) -> &'static [&'static str] {
    match command {
        Command::Adapter { verb } => match verb {
            AdapterCommand::List => ADAPTER_FIELDS,
            AdapterCommand::Get { .. } => ADAPTER_DETAIL_FIELDS,
            AdapterCommand::Scan { .. } => SCAN_FIELDS,
            _ => ACTION_FIELDS,
        },
        Command::Device { verb } => match verb {
            DeviceCommand::List { .. } | DeviceCommand::Get { .. } => DEVICE_FIELDS,
            _ => ACTION_FIELDS,
        },
        Command::Schema(_) => &[],
        Command::Describe => DESCRIBE_FIELDS,
    }
}

async fn adapter(
    verb: &AdapterCommand,
    globals: &GlobalFlags,
    mode: OutputMode,
) -> Result<i32, AppError> {
    let controllers = load_controllers().await?;
    match verb {
        AdapterCommand::List => {
            let data: Vec<AdapterDto> = controllers.iter().map(AdapterDto::summary).collect();
            let response = Response::new("bluetui adapter list", data);
            output::render(&response, mode, globals, ADAPTER_FIELDS)?;
        }
        AdapterCommand::Get { name } => {
            let Some(controller) = controllers.iter().find(|c| &c.name == name) else {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    ExitCode::NotFound,
                    format!("adapter `{name}` not found"),
                    "bluetui adapter list --json",
                )
                .with_command("bluetui adapter get"));
            };
            let response = Response::new("bluetui adapter get", AdapterDto::detailed(controller));
            output::render(&response, mode, globals, ADAPTER_DETAIL_FIELDS)?;
        }
        AdapterCommand::Power { name, state } => {
            let controller = find_adapter(&controllers, name)?;
            if !globals.dry_run {
                controller
                    .adapter
                    .set_powered(state.is_on())
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui adapter list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui adapter power",
                "power",
                name,
                Some(*state),
            )?;
        }
        AdapterCommand::Pairable { name, state } => {
            let controller = find_adapter(&controllers, name)?;
            if !globals.dry_run {
                controller
                    .adapter
                    .set_pairable(state.is_on())
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui adapter list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui adapter pairable",
                "pairable",
                name,
                Some(*state),
            )?;
        }
        AdapterCommand::Discoverable { name, state } => {
            let controller = find_adapter(&controllers, name)?;
            if !globals.dry_run {
                controller
                    .adapter
                    .set_discoverable(state.is_on())
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui adapter list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui adapter discoverable",
                "discoverable",
                name,
                Some(*state),
            )?;
        }
        AdapterCommand::Scan { name, duration } => {
            let controller = find_adapter(&controllers, name)?;
            if globals.dry_run {
                emit_action(globals, mode, "bluetui adapter scan", "scan", name, None)?;
            } else {
                let adapter = controller.adapter.clone();
                let mut stream = adapter.discover_devices().await.into_app(
                    ErrorCode::OperationFailed,
                    ExitCode::General,
                    "bluetui adapter list --json",
                )?;
                // Drive the discovery stream for the requested window; the
                // timeout elapsing is the expected, successful end of the scan.
                let _ = tokio::time::timeout(Duration::from_secs(*duration), async {
                    while stream.next().await.is_some() {}
                })
                .await;
                drop(stream);

                // Re-read to report what discovery surfaced.
                let refreshed = load_controllers().await?;
                let controller = find_adapter(&refreshed, name)?;
                let discovered: Vec<DeviceDto> = controller
                    .new_devices
                    .iter()
                    .map(|d| DeviceDto::with_adapter(d, &controller.name))
                    .collect();
                let discovered = serde_json::to_value(&discovered).map_err(|e| {
                    AppError::new(
                        ErrorCode::InternalError,
                        ExitCode::Internal,
                        format!("failed to serialize discovered devices: {e}"),
                        "bluetui describe --json",
                    )
                })?;
                let response = Response::new(
                    "bluetui adapter scan",
                    json!({
                        "adapter": name.as_str(),
                        "duration_seconds": *duration,
                        "discovered": discovered,
                    }),
                );
                output::render(&response, mode, globals, SCAN_FIELDS)?;
            }
        }
    }
    Ok(ExitCode::Success.as_i32())
}

async fn device(
    verb: &DeviceCommand,
    globals: &GlobalFlags,
    mode: OutputMode,
) -> Result<i32, AppError> {
    match verb {
        DeviceCommand::List { adapter } => {
            let controllers = load_controllers().await?;
            if let Some(name) = adapter
                && !controllers.iter().any(|c| &c.name == name)
            {
                return Err(AppError::new(
                    ErrorCode::NotFound,
                    ExitCode::NotFound,
                    format!("adapter `{name}` not found"),
                    "bluetui adapter list --json",
                )
                .with_command("bluetui device list"));
            }
            let mut data: Vec<DeviceDto> = Vec::new();
            for controller in &controllers {
                if let Some(name) = adapter
                    && &controller.name != name
                {
                    continue;
                }
                for d in controller
                    .paired_devices
                    .iter()
                    .chain(controller.new_devices.iter())
                {
                    data.push(DeviceDto::with_adapter(d, &controller.name));
                }
            }
            let response = Response::new("bluetui device list", data);
            output::render(&response, mode, globals, DEVICE_FIELDS)?;
        }
        DeviceCommand::Get { address } => {
            let addr = parse_addr(address, "bluetui device get")?;
            let controllers = load_controllers().await?;
            for controller in &controllers {
                for d in controller
                    .paired_devices
                    .iter()
                    .chain(controller.new_devices.iter())
                {
                    if d.addr == addr {
                        let response = Response::new(
                            "bluetui device get",
                            DeviceDto::with_adapter(d, &controller.name),
                        );
                        output::render(&response, mode, globals, DEVICE_FIELDS)?;
                        return Ok(ExitCode::Success.as_i32());
                    }
                }
            }
            return Err(AppError::new(
                ErrorCode::NotFound,
                ExitCode::NotFound,
                format!("device `{address}` not found"),
                "bluetui device list --json",
            )
            .with_command("bluetui device get"));
        }
        DeviceCommand::Connect { address } => {
            let addr = parse_addr(address, "bluetui device connect")?;
            let controllers = load_controllers().await?;
            let controller = resolve_device(&controllers, addr, "bluetui device connect")?;
            if !globals.dry_run {
                bluer_device(controller, addr)?.connect().await.into_app(
                    ErrorCode::OperationFailed,
                    ExitCode::General,
                    "bluetui device list --json",
                )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui device connect",
                "connect",
                address,
                None,
            )?;
        }
        DeviceCommand::Disconnect { address } => {
            let addr = parse_addr(address, "bluetui device disconnect")?;
            let controllers = load_controllers().await?;
            let controller = resolve_device(&controllers, addr, "bluetui device disconnect")?;
            if !globals.dry_run {
                bluer_device(controller, addr)?
                    .disconnect()
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui device disconnect",
                "disconnect",
                address,
                None,
            )?;
        }
        DeviceCommand::Trust { address } => {
            let addr = parse_addr(address, "bluetui device trust")?;
            let controllers = load_controllers().await?;
            let controller = resolve_device(&controllers, addr, "bluetui device trust")?;
            if !globals.dry_run {
                bluer_device(controller, addr)?
                    .set_trusted(true)
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui device trust",
                "trust",
                address,
                None,
            )?;
        }
        DeviceCommand::Untrust { address } => {
            let addr = parse_addr(address, "bluetui device untrust")?;
            let controllers = load_controllers().await?;
            let controller = resolve_device(&controllers, addr, "bluetui device untrust")?;
            if !globals.dry_run {
                bluer_device(controller, addr)?
                    .set_trusted(false)
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui device untrust",
                "untrust",
                address,
                None,
            )?;
        }
        DeviceCommand::Pair {
            address,
            pin,
            passkey,
            pair_only,
        } => {
            let answers = Answers {
                pin: pin.clone(),
                passkey: *passkey,
                accept: globals.yes,
                ask: can_ask(mode),
            };
            pair(address, &answers, *pair_only, globals, mode).await?;
        }
        DeviceCommand::Unpair { address } => unpair(address, globals, mode).await?,
        DeviceCommand::Rename { address, alias } => {
            let addr = parse_addr(address, "bluetui device rename")?;
            let controllers = load_controllers().await?;
            let controller = resolve_device(&controllers, addr, "bluetui device rename")?;
            if !globals.dry_run {
                bluer_device(controller, addr)?
                    .set_alias(alias.clone())
                    .await
                    .into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
            }
            emit_action(
                globals,
                mode,
                "bluetui device rename",
                "rename",
                address,
                None,
            )?;
        }
        DeviceCommand::Favorite { address } => {
            let addr = parse_addr(address, "bluetui device favorite")?;
            let controllers = load_controllers().await?;
            resolve_device(&controllers, addr, "bluetui device favorite")?;
            if !globals.dry_run {
                let mut favorites = read_favorite_devices_from_disk().into_app(
                    ErrorCode::OperationFailed,
                    ExitCode::General,
                    "bluetui device list --json",
                )?;
                if !favorites.contains(&addr) {
                    favorites.push(addr);
                    save_favorite_devices_to_disk(&favorites).into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
                }
            }
            emit_action(
                globals,
                mode,
                "bluetui device favorite",
                "favorite",
                address,
                None,
            )?;
        }
        DeviceCommand::Unfavorite { address } => {
            let addr = parse_addr(address, "bluetui device unfavorite")?;
            // Unfavoriting is local-only, idempotent state; no BlueZ lookup needed.
            if !globals.dry_run {
                let mut favorites = read_favorite_devices_from_disk().into_app(
                    ErrorCode::OperationFailed,
                    ExitCode::General,
                    "bluetui device list --json",
                )?;
                if let Some(pos) = favorites.iter().position(|a| *a == addr) {
                    favorites.swap_remove(pos);
                    save_favorite_devices_to_disk(&favorites).into_app(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        "bluetui device list --json",
                    )?;
                }
            }
            emit_action(
                globals,
                mode,
                "bluetui device unfavorite",
                "unfavorite",
                address,
                None,
            )?;
        }
    }
    Ok(ExitCode::Success.as_i32())
}

/// Whether a person can answer a question: both ends must be a terminal.
fn can_ask(mode: OutputMode) -> bool {
    mode.is_human() && std::io::stdin().is_terminal()
}

/// Pairs with a device and, unless `pair_only`, trusts and connects it.
async fn pair(
    address: &str,
    answers: &Answers,
    pair_only: bool,
    globals: &GlobalFlags,
    mode: OutputMode,
) -> Result<(), AppError> {
    const COMMAND: &str = "bluetui device pair";
    let addr = parse_addr(address, COMMAND)?;
    let query = open_query().await?;
    let controllers = read_controllers(&query).await?;
    let controller = resolve_device(&controllers, addr, COMMAND)?;
    if !globals.dry_run {
        let device = bluer_device(controller, addr)?;
        let name = device_name(controller, addr);
        // The user cannot finish without this text, so `--quiet` keeps it.
        let show = |text: &str| {
            if mode.is_human() {
                eprintln!("{text}");
            } else {
                Diagnostic::new(Severity::Warn, diagnostic::PAIRING, text, COMMAND)
                    .emit(mode, Severity::Info);
            }
        };
        pairing::pair(query.session(), &device, &name, answers, show)
            .await
            .map_err(|failure| match failure.missing {
                Some((need, flag)) => AppError::new(
                    ErrorCode::ConfirmationRequired,
                    ExitCode::Usage,
                    format!("`{address}` asks for {need}"),
                    format!("{COMMAND} {addr} {flag}"),
                ),
                None => AppError::new(
                    ErrorCode::OperationFailed,
                    ExitCode::General,
                    explain(&failure.error),
                    "bluetui device list --json",
                ),
            })?;
        if !pair_only {
            for (step, verb, result) in [
                ("trusting", "trust", device.set_trusted(true).await),
                ("connecting", "connect", device.connect().await),
            ] {
                result.map_err(|error| {
                    AppError::new(
                        ErrorCode::OperationFailed,
                        ExitCode::General,
                        format!("paired, but {step} failed: {}", explain(&error)),
                        format!("bluetui device {verb} {addr}"),
                    )
                })?;
            }
        }
    }
    emit_action(globals, mode, COMMAND, "pair", address, None)
}

/// Removes a device after `--yes`, or after the user confirms on a terminal.
async fn unpair(address: &str, globals: &GlobalFlags, mode: OutputMode) -> Result<(), AppError> {
    const COMMAND: &str = "bluetui device unpair";
    let addr = parse_addr(address, COMMAND)?;
    let confirmed = globals.yes || globals.dry_run;
    if !confirmed && !can_ask(mode) {
        return Err(AppError::new(
            ErrorCode::ConfirmationRequired,
            ExitCode::Usage,
            format!("unpairing `{address}` is destructive"),
            format!("{COMMAND} {addr} --yes"),
        ));
    }
    let controllers = load_controllers().await?;
    let controller = resolve_device(&controllers, addr, COMMAND)?;
    if !confirmed {
        let question = Question::Unpair {
            device: addr,
            name: sanitize(&device_name(controller, addr)),
        };
        let mut lines = read_lines();
        let answer = loop {
            eprintln!("{}", question.text());
            let line = lines.recv().await.unwrap_or_default();
            match question.answer(&line) {
                Ok(answer) => break answer,
                Err(problem) => eprintln!("{problem}"),
            }
        };
        if answer != Answer::Yes {
            eprintln!("Nothing was changed.");
            return Ok(());
        }
    }
    if !globals.dry_run {
        controller.adapter.remove_device(addr).await.into_app(
            ErrorCode::OperationFailed,
            ExitCode::General,
            "bluetui device list --json",
        )?;
    }
    emit_action(globals, mode, COMMAND, "unpair", address, None)
}

/// The alias of a device of `controller`, or its address if it has none.
fn device_name(controller: &Controller, addr: Address) -> String {
    controller
        .paired_devices
        .iter()
        .chain(&controller.new_devices)
        .find(|device| device.addr == addr)
        .map_or_else(|| addr.to_string(), |device| device.alias.clone())
}

async fn load_controllers() -> Result<Vec<Controller>, AppError> {
    read_controllers(&open_query().await?).await
}

async fn open_query() -> Result<Query, AppError> {
    bluetooth_query::open().await.into_app(
        ErrorCode::BluetoothUnavailable,
        ExitCode::BluetoothUnavailable,
        BLUEZ_HINT,
    )
}

async fn read_controllers(query: &Query) -> Result<Vec<Controller>, AppError> {
    query.controllers().await.into_app(
        ErrorCode::BluetoothUnavailable,
        ExitCode::BluetoothUnavailable,
        BLUEZ_HINT,
    )
}

/// Parses a device address argument, mapping a malformed value to a usage error.
fn parse_addr(address: &str, command: &str) -> Result<Address, AppError> {
    Address::from_str(address).map_err(|_| {
        AppError::new(
            ErrorCode::InvalidArgument,
            ExitCode::Usage,
            format!("invalid device address `{address}`; expected AA:BB:CC:DD:EE:FF"),
            "bluetui device list --json",
        )
        .with_command(command)
    })
}

/// Finds an adapter by name, or returns a not-found error.
fn find_adapter<'a>(controllers: &'a [Controller], name: &str) -> Result<&'a Controller, AppError> {
    controllers.iter().find(|c| c.name == name).ok_or_else(|| {
        AppError::new(
            ErrorCode::NotFound,
            ExitCode::NotFound,
            format!("adapter `{name}` not found"),
            "bluetui adapter list --json",
        )
    })
}

/// Finds the controller that owns `addr` (among paired or discovered devices).
fn resolve_device<'a>(
    controllers: &'a [Controller],
    addr: Address,
    command: &str,
) -> Result<&'a Controller, AppError> {
    controllers
        .iter()
        .find(|c| {
            c.paired_devices
                .iter()
                .chain(c.new_devices.iter())
                .any(|d| d.addr == addr)
        })
        .ok_or_else(|| {
            AppError::new(
                ErrorCode::NotFound,
                ExitCode::NotFound,
                format!("device `{addr}` not found"),
                "bluetui device list --json",
            )
            .with_command(command)
        })
}

/// Obtains a `bluer::Device` handle for `addr` on the given controller's adapter.
fn bluer_device(controller: &Controller, addr: Address) -> Result<bluer::Device, AppError> {
    controller.adapter.device(addr).into_app(
        ErrorCode::OperationFailed,
        ExitCode::General,
        "bluetui device list --json",
    )
}

/// Emits a structured result for a write command, honoring `--dry-run`.
fn emit_action(
    globals: &GlobalFlags,
    mode: OutputMode,
    command: &str,
    action: &str,
    target: &str,
    state: Option<OnOff>,
) -> Result<(), AppError> {
    let mut object = serde_json::Map::new();
    object.insert("action".to_owned(), json!(action));
    object.insert("target".to_owned(), json!(target));
    if let Some(state) = state {
        object.insert(
            "state".to_owned(),
            json!(if state.is_on() { "on" } else { "off" }),
        );
    }
    object.insert("dry_run".to_owned(), json!(globals.dry_run));
    object.insert("applied".to_owned(), json!(!globals.dry_run));
    // On a terminal a completed action is a confirmation, not data. In machine
    // mode the envelope already says that it was applied.
    if !mode.is_machine() && !globals.dry_run && globals.fields.is_none() {
        let state = state.map_or("", |s| if s.is_on() { " on" } else { " off" });
        Diagnostic::new(
            Severity::Ok,
            diagnostic::ACTION_APPLIED,
            format!("{action}{state} applied to `{target}`"),
            command,
        )
        .emit(mode, Severity::floor(globals));
        return Ok(());
    }
    let response = Response::new(command, Value::Object(object));
    output::render(&response, mode, globals, ACTION_FIELDS)
}

/// Emits a JSON Schema (Draft 2020-12) describing commands, output, and exit codes.
fn schema(args: &SchemaArgs, mode: OutputMode, globals: &GlobalFlags) -> Result<i32, AppError> {
    let mut document = schema_document();
    if let Some(noun) = &args.noun {
        narrow_schema(&mut document, noun, args.verb.as_deref());
        if document["x-commands"].as_array().is_none_or(Vec::is_empty) {
            let wanted = args
                .verb
                .iter()
                .fold(noun.clone(), |n, v| format!("{n} {v}"));
            return Err(AppError::new(
                ErrorCode::NotFound,
                ExitCode::NotFound,
                format!("no command matches `{wanted}`"),
                "bluetui describe --json --fields commands",
            ));
        }
    }
    output::emit_value(&document, mode, globals)?;
    Ok(ExitCode::Success.as_i32())
}

/// Emits the machine-readable capability manifest.
fn describe(globals: &GlobalFlags, mode: OutputMode) -> Result<i32, AppError> {
    let response = Response::new("bluetui describe", describe_manifest(mode));
    output::render(&response, mode, globals, DESCRIBE_FIELDS)?;
    Ok(ExitCode::Success.as_i32())
}

fn exit_codes() -> Value {
    json!({
        "0": "success",
        "1": "general failure",
        "2": "usage error",
        "3": "resource not found",
        "4": "permission denied",
        "5": "conflict",
        "10": "bluetooth unavailable",
        "11": "rfkill blocked",
        "12": "invalid configuration",
        "70": "internal error"
    })
}

fn commands_manifest() -> Value {
    let mut commands = json!([
        { "name": "adapter list", "summary": "List all Bluetooth adapters.", "reads": true, "writes": false },
        { "name": "adapter get", "summary": "Show one adapter by name, including its devices.",
          "arguments": [{ "name": "name", "required": true }], "reads": true, "writes": false },
        { "name": "device list", "summary": "List devices, optionally scoped to one adapter.",
          "arguments": [{ "name": "--adapter", "required": false }], "reads": true, "writes": false },
        { "name": "device get", "summary": "Show one device by address.",
          "arguments": [{ "name": "address", "required": true }], "reads": true, "writes": false },
        { "name": "adapter power", "summary": "Power an adapter on or off.",
          "arguments": [{ "name": "name", "required": true }, { "name": "state", "required": true, "values": ["on", "off"] }], "reads": false, "writes": true },
        { "name": "adapter pairable", "summary": "Enable or disable pairability of an adapter.",
          "arguments": [{ "name": "name", "required": true }, { "name": "state", "required": true, "values": ["on", "off"] }], "reads": false, "writes": true },
        { "name": "adapter discoverable", "summary": "Enable or disable discoverability of an adapter.",
          "arguments": [{ "name": "name", "required": true }, { "name": "state", "required": true, "values": ["on", "off"] }], "reads": false, "writes": true },
        { "name": "adapter scan", "summary": "Scan for nearby devices for a bounded window, then report discoveries.",
          "arguments": [{ "name": "name", "required": true }, { "name": "--duration", "required": false, "minimum": 1, "maximum": MAX_SCAN_SECONDS }], "reads": true, "writes": true },
        { "name": "device connect", "summary": "Connect to a paired device.",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "device disconnect", "summary": "Disconnect a connected device.",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "device trust", "summary": "Mark a device as trusted.",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "device untrust", "summary": "Remove trust from a device.",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "device pair", "summary": "Pair with a device, then trust and connect it. Without a terminal, a flag has to answer what the device asks.",
          "arguments": [{ "name": "address", "required": true }, { "name": "--pin", "required": false, "maxLength": MAX_PIN_BYTES }, { "name": "--passkey", "required": false, "minimum": 0, "maximum": MAX_PASSKEY }, { "name": "--pair-only", "required": false }], "reads": false, "writes": true },
        { "name": "device unpair", "summary": "Remove (unpair) a device. Without a terminal it needs --yes.",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true, "destructive": true },
        { "name": "device rename", "summary": "Set a device's alias.",
          "arguments": [{ "name": "address", "required": true }, { "name": "alias", "required": true, "maxLength": MAX_ALIAS_BYTES }], "reads": false, "writes": true },
        { "name": "device favorite", "summary": "Mark a device as a favorite (local state).",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "device unfavorite", "summary": "Remove a device's favorite mark (local state).",
          "arguments": [{ "name": "address", "required": true }], "reads": false, "writes": true },
        { "name": "schema", "summary": "Print the JSON Schema for commands and output.", "reads": true, "writes": false },
        { "name": "describe", "summary": "Print this capability manifest.", "reads": true, "writes": false }
    ]);
    for command in commands.as_array_mut().into_iter().flatten() {
        let writes = command["writes"] == true;
        command["supports_json"] = json!(true);
        command["supports_dry_run"] = json!(writes);
    }
    commands
}

fn global_flags() -> Value {
    json!([
        "--json",
        "--format",
        "--fields",
        "--dry-run",
        "--verbose",
        "--quiet",
        "--no-color",
        "--color",
        "--theme",
        "--accessible",
        "--no-accessible",
        "--absolute-time",
        "--print0",
        "--yes",
        "--config-path",
        "--ascii"
    ])
}

/// How this invocation was classified, so an agent can check its own setup.
fn environment(mode: OutputMode) -> Value {
    let profile = if is_agent_env() {
        "agent"
    } else if is_ci_env() {
        "ci"
    } else if mode.is_machine() {
        "pipe"
    } else {
        "human"
    };
    json!({
        "profile": profile,
        "format": mode.name(),
        "color": mode == OutputMode::HumanColor,
        "interactive": !mode.is_machine()
    })
}

fn describe_manifest(mode: OutputMode) -> Value {
    json!({
        "tool": TOOL,
        "version": VERSION,
        "maintainer": MAINTAINER,
        "website": WEBSITE,
        "environment": environment(mode),
        "commands": commands_manifest(),
        "global_flags": global_flags(),
        "output_formats": ["json", "jsonl", "yaml", "csv", "explore"],
        "exit_codes": exit_codes()
    })
}

fn schema_document() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://github.com/Spacecraft-Software/bluetui/schema/v1",
        "title": "bluetui",
        "description": "Dual-mode CLI and TUI for managing Bluetooth on Linux.",
        "type": "object",
        "$defs": {
            "device": {
                "type": "object",
                "properties": {
                    "address": { "type": "string", "description": "Device address AA:BB:CC:DD:EE:FF." },
                    "alias": { "type": "string" },
                    "icon": { "type": "string" },
                    "is_paired": { "type": "boolean" },
                    "is_trusted": { "type": "boolean" },
                    "is_connected": { "type": "boolean" },
                    "is_favorite": { "type": "boolean" },
                    "battery_percentage": { "type": ["integer", "null"], "minimum": 0, "maximum": 100 },
                    "adapter": { "type": ["string", "null"] }
                },
                "required": ["address", "alias", "icon", "is_paired", "is_trusted", "is_connected", "is_favorite"]
            },
            "adapter": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Adapter name, e.g. hci0." },
                    "alias": { "type": "string" },
                    "is_powered": { "type": "boolean" },
                    "is_pairable": { "type": "boolean" },
                    "is_discoverable": { "type": "boolean" },
                    "is_scanning": { "type": "boolean" },
                    "paired_device_count": { "type": "integer", "minimum": 0 },
                    "new_device_count": { "type": "integer", "minimum": 0 },
                    "paired_devices": { "type": "array", "items": { "$ref": "#/$defs/device" } },
                    "new_devices": { "type": "array", "items": { "$ref": "#/$defs/device" } }
                },
                "required": ["name", "alias", "is_powered", "is_pairable", "is_discoverable", "is_scanning"]
            }
        },
        "x-commands": commands_manifest(),
        "x-global-flags": global_flags(),
        "x-exit-codes": exit_codes(),
        "x-error-codes": ErrorCode::ALL,
        "x-diagnostic-codes": diagnostic::CODES
    })
}

/// Narrows `x-commands` to the entries matching `noun` (and optional `verb`).
fn narrow_schema(document: &mut Value, noun: &str, verb: Option<&str>) {
    let wanted = match verb {
        Some(verb) => format!("{noun} {verb}"),
        None => noun.to_owned(),
    };
    if let Some(Value::Array(commands)) = document.get_mut("x-commands") {
        commands.retain(|entry| {
            entry
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    name == wanted || name.starts_with(&format!("{noun} ")) && verb.is_none()
                })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_and_field_lists_agree() {
        let document = schema_document();
        for (definition, fields) in [
            ("device", DEVICE_FIELDS),
            ("adapter", ADAPTER_DETAIL_FIELDS),
        ] {
            let properties = document["$defs"][definition]["properties"]
                .as_object()
                .expect("properties must be an object");
            let mut documented: Vec<&str> = properties.keys().map(String::as_str).collect();
            let mut listed = fields.to_vec();
            documented.sort_unstable();
            listed.sort_unstable();
            assert_eq!(documented, listed, "{definition}");
        }
    }

    #[test]
    fn describe_produces_exactly_its_listed_fields() {
        let manifest = describe_manifest(OutputMode::Json);
        let mut produced: Vec<&str> = manifest
            .as_object()
            .expect("the manifest must be an object")
            .keys()
            .map(String::as_str)
            .collect();
        let mut listed = DESCRIBE_FIELDS.to_vec();
        produced.sort_unstable();
        listed.sort_unstable();
        assert_eq!(produced, listed);
    }
}

// Rust guideline compliant 2026-05-18
