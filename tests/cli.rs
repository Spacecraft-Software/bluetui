// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! CLI compliance tests (Spacecraft Software CLI Standard).
//!
//! These exercise the BlueZ-free command surface (`schema`, `describe`, and
//! argument validation) so they run without Bluetooth hardware or a D-Bus
//! session, on any CI runner.

use std::process::{Command, Output};

use serde_json::Value;

const BIN: &str = env!("CARGO_BIN_EXE_bluetui");

fn run(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(BIN);
    command.args(args);
    // The developer's own environment must not decide the result.
    for key in [
        "AI_AGENT",
        "AGENT",
        "CI",
        "NO_COLOR",
        "FORCE_COLOR",
        "CLICOLOR",
        "SPACECRAFT_THEME",
        "SPACECRAFT_A11Y",
        "GTK_MODULES",
    ] {
        command.env_remove(key);
    }
    command.env("TERM", "xterm");
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("failed to run bluetui")
}

/// ISO 8601 UTC with the mandatory `Z` suffix and seconds precision.
fn is_iso8601_utc_z(s: &str) -> bool {
    let bytes = s.as_bytes();
    s.len() == 20
        && s.ends_with('Z')
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
}

#[test]
fn schema_is_draft_2020_12_json() {
    let out = run(&["schema"], &[]);
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).expect("schema must be valid JSON");
    assert_eq!(
        doc["$schema"], "https://json-schema.org/draft/2020-12/schema",
        "schema must declare the Draft 2020-12 dialect"
    );
    assert!(doc.get("$defs").is_some(), "schema must define $defs");
    assert!(doc.get("x-commands").is_some(), "schema must list commands");
}

#[test]
fn describe_envelope_has_iso8601_utc_timestamp() {
    let out = run(&["describe", "--json"], &[]);
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["metadata"]["tool"], "bluetui");
    let timestamp = doc["metadata"]["timestamp"]
        .as_str()
        .expect("metadata.timestamp must be a string");
    assert!(
        is_iso8601_utc_z(timestamp),
        "timestamp {timestamp:?} must be YYYY-MM-DDTHH:MM:SSZ"
    );
    // Attribution must be present in machine output (Standard §15.2).
    assert!(
        doc["metadata"]["maintainer"]
            .as_str()
            .unwrap()
            .contains("Mohamed Hammad")
    );
}

#[test]
fn stdout_is_utf8_without_bom() {
    let out = run(&["describe", "--json"], &[]);
    assert!(
        !out.stdout.starts_with(&[0xEF, 0xBB, 0xBF]),
        "stdout must not start with a UTF-8 BOM"
    );
    assert!(
        std::str::from_utf8(&out.stdout).is_ok(),
        "stdout must be valid UTF-8"
    );
}

#[test]
fn agent_env_forces_machine_json() {
    let out = run(&["describe"], &[("AI_AGENT", "1")]);
    assert!(out.status.success());
    let doc: Value =
        serde_json::from_slice(&out.stdout).expect("AI_AGENT must force machine JSON output");
    // The invoking agent is recorded as telemetry but must not change the format.
    assert_eq!(doc["metadata"]["tool"], "bluetui");
}

#[test]
fn invalid_address_emits_structured_error_with_exit_2() {
    let out = run(&["device", "get", "NOTANADDR", "--json"], &[]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "usage error must exit with code 2"
    );
    let err: Value =
        serde_json::from_slice(&out.stderr).expect("a structured error must be on stderr");
    assert_eq!(err["error"]["code"], "INVALID_ARGUMENT");
    assert_eq!(err["error"]["exit_code"], 2);
    let hint = err["error"]["hint"]
        .as_str()
        .expect("error must carry a hint");
    assert!(
        hint.starts_with("bluetui "),
        "hint must be a runnable command, got {hint:?}"
    );
    assert!(is_iso8601_utc_z(
        err["error"]["timestamp"].as_str().unwrap()
    ));
}

#[test]
fn fields_projection_limits_keys() {
    let out = run(&["describe", "--json", "--fields", "tool,version"], &[]);
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let data = doc["data"].as_object().expect("data must be an object");
    assert!(data.contains_key("tool") && data.contains_key("version"));
    assert!(
        !data.contains_key("commands"),
        "--fields must drop unlisted keys"
    );
    // Metadata is never filtered by --fields.
    assert!(doc["metadata"].get("timestamp").is_some());
}

#[test]
fn version_carries_attribution() {
    let out = run(&["--version"], &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("bluetui"));
    assert!(text.contains("Mohamed.Hammad@SpacecraftSoftware.org"));
}

// --- Phase 2: write commands (BlueZ-free guard paths) ---

#[test]
fn unpair_requires_confirmation_in_non_tty() {
    // A valid address parses, then the destructive guard fires before any
    // BlueZ access, so this is hardware-independent.
    let out = run(&["device", "unpair", "AA:BB:CC:DD:EE:FF", "--json"], &[]);
    assert_eq!(out.status.code(), Some(2));
    let err: Value = serde_json::from_slice(&out.stderr).expect("structured error on stderr");
    assert_eq!(err["error"]["code"], "CONFIRMATION_REQUIRED");
    assert!(
        err["error"]["hint"].as_str().unwrap().contains("--yes"),
        "hint must point at --yes"
    );
}

#[test]
fn write_command_rejects_bad_address_before_bluez() {
    let out = run(&["device", "connect", "NOTANADDR", "--json"], &[]);
    assert_eq!(out.status.code(), Some(2));
    let err: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(err["error"]["code"], "INVALID_ARGUMENT");
}

#[test]
fn describe_lists_write_commands() {
    let out = run(&["describe", "--json"], &[]);
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let commands = doc["data"]["commands"].as_array().expect("commands array");
    let connect = commands
        .iter()
        .find(|c| c["name"] == "device connect")
        .expect("device connect must be listed");
    assert_eq!(connect["writes"], true);
    let unpair = commands
        .iter()
        .find(|c| c["name"] == "device unpair")
        .expect("device unpair must be listed");
    assert_eq!(unpair["destructive"], true);
}

#[test]
fn unfavorite_rejects_bad_address_before_bluez() {
    let out = run(&["device", "unfavorite", "NOTANADDR", "--json"], &[]);
    assert_eq!(out.status.code(), Some(2));
    let err: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(err["error"]["code"], "INVALID_ARGUMENT");
}

#[test]
fn describe_lists_scan_and_favorite() {
    let out = run(&["describe", "--json"], &[]);
    assert!(out.status.success());
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();
    let names: Vec<&str> = doc["data"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    for expected in ["adapter scan", "device favorite", "device unfavorite"] {
        assert!(names.contains(&expected), "{expected} must be listed");
    }
}

// --- CLI Standard compliance (PRD M4) ---

const ADDRESS: &str = "AA:BB:CC:DD:EE:FF";
/// A real harness value: detection must not depend on it being `1`.
const AGENT: (&str, &str) = ("AI_AGENT", "claude-code_2-1-218_agent");

/// Asserts a structured failure with an empty stdout, and returns the error.
fn failure(args: &[&str], envs: &[(&str, &str)], exit_code: i32) -> Value {
    let out = run(args, envs);
    assert_eq!(out.status.code(), Some(exit_code), "{args:?}");
    assert!(out.stdout.is_empty(), "{args:?} must not write to stdout");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(stderr.lines().count(), 1, "{args:?}: {stderr}");
    let document: Value = serde_json::from_str(&stderr).expect("stderr must be JSON");
    let error = document["error"].clone();
    assert_eq!(error["exit_code"], exit_code);
    for field in ["message", "hint", "command"] {
        assert!(
            error[field].as_str().is_some_and(|text| !text.is_empty()),
            "{args:?}: {field} must not be empty"
        );
    }
    error
}

#[test]
fn usage_errors_are_structured() {
    let error = failure(&["--bogus", "--json"], &[], 2);
    assert_eq!(error["code"], "INVALID_ARGUMENT");
    assert_eq!(error["hint"], "bluetui --help");

    let error = failure(&["device", "list", "--bogus"], &[AGENT], 2);
    assert_eq!(error["command"], "bluetui device list");
    assert_eq!(error["hint"], "bluetui device list --help");

    let error = failure(&["adapter", "power", "hci0"], &[], 2);
    assert_eq!(error["code"], "MISSING_ARGUMENT");
    assert!(error["hint"].as_str().unwrap().contains("<STATE>"));

    let error = failure(&["device"], &[], 2);
    assert_eq!(error["code"], "MISSING_ARGUMENT");

    assert_eq!(failure(&[], &[], 2)["code"], "MISSING_ARGUMENT");
}

#[test]
fn unsafe_and_out_of_range_values_are_rejected() {
    let long = "x".repeat(249);
    for args in [
        ["device", "rename", ADDRESS, "bad\u{1b}[31mname"].as_slice(),
        &["device", "rename", ADDRESS, &long],
        &["adapter", "get", "hci0\u{7}"],
        &["adapter", "scan", "hci0", "--duration", "0"],
        &["adapter", "scan", "hci0", "--duration", "301"],
    ] {
        assert_eq!(failure(args, &[], 2)["code"], "INVALID_ARGUMENT");
    }
}

#[test]
fn unknown_fields_are_rejected_before_any_work() {
    let error = failure(&["device", "connect", ADDRESS, "--fields", "bogus"], &[], 2);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("`bogus`") && message.contains("applied"));
}

#[test]
fn unknown_schema_scope_is_not_found() {
    assert_eq!(failure(&["schema", "bogus"], &[], 3)["code"], "NOT_FOUND");
}

#[test]
fn unpair_hint_can_be_run_as_is() {
    let error = failure(&["device", "unpair", ADDRESS], &[], 2);
    assert_eq!(
        error["hint"],
        format!("bluetui device unpair {ADDRESS} --yes")
    );
}

#[test]
fn interactive_mode_needs_a_terminal_and_no_subcommand() {
    let error = failure(&["--interactive"], &[], 2);
    assert_eq!(error["code"], "MISSING_ARGUMENT");
    let error = failure(&["-i", "device", "list"], &[], 2);
    assert_eq!(error["code"], "INVALID_ARGUMENT");
    failure(&["-i", "--dry-run"], &[], 2);
}

#[test]
fn pairing_answers_are_checked_before_any_work() {
    let too_long = "1".repeat(17);
    for answer in [
        ["--pin", ""],
        ["--pin", &too_long],
        ["--pin", "12\u{1b}"],
        ["--passkey", "1000000"],
        ["--passkey", "-1"],
    ] {
        let args = [&["device", "pair", ADDRESS][..], &answer].concat();
        failure(&args, &[], 2);
    }
}

#[test]
fn quiet_and_verbose_conflict_wherever_they_appear() {
    for args in [["-q", "-v", "describe"], ["-q", "describe", "-v"]] {
        assert_eq!(failure(&args, &[], 2)["code"], "INVALID_ARGUMENT");
    }
}

#[test]
fn severity_floor_controls_diagnostics() {
    let stderr = |args: &[&str], envs: &[(&str, &str)]| {
        let out = run(args, envs);
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    let explore = ["describe", "--format", "explore"];
    for envs in [&[][..], &[AGENT]] {
        let document: Value = serde_json::from_str(&stderr(&explore, envs)).unwrap();
        assert_eq!(document["diagnostic"]["severity"], "warn");
        assert_eq!(document["diagnostic"]["code"], "TUI_FALLBACK");
    }
    assert_eq!(stderr(&["describe", "--format", "explore", "-q"], &[]), "");
    assert_eq!(stderr(&["describe"], &[]), "");
    assert!(stderr(&["describe", "-v"], &[AGENT]).contains("OUTPUT_MODE"));
}

#[test]
fn yaml_and_csv_are_produced() {
    let out = run(&["describe", "--format", "yaml"], &[]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("\"data\":\n") && text.contains("\n\"metadata\":\n"));

    let args = ["describe", "--format", "csv", "--fields", "tool,version"];
    let out = run(&args, &[]);
    assert!(out.status.success());
    let expected = format!("tool,version\nbluetui,{}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    assert!(out.stderr.starts_with(b"# {"), "metadata goes to stderr");
}

#[test]
fn print0_ends_the_document_with_nul() {
    let out = run(&["describe", "-0"], &[]);
    assert_eq!(out.stdout.last(), Some(&0));
}

#[test]
fn version_is_structured_when_json_is_requested() {
    let out = run(&["--version", "--json"], &[]);
    assert!(out.status.success());
    let document: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(document["data"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(document["metadata"]["maintainer"].is_string());
    assert!(document["metadata"]["website"].is_string());
}

#[test]
fn describe_reports_the_detected_environment() {
    for (envs, profile) in [
        (&[AGENT][..], "agent"),
        (&[("CI", "true")], "ci"),
        (&[], "pipe"),
    ] {
        let out = run(&["describe"], envs);
        let document: Value = serde_json::from_slice(&out.stdout).unwrap();
        let environment = &document["data"]["environment"];
        assert_eq!(environment["profile"], profile);
        assert_eq!(environment["format"], "json");
        assert_eq!(environment["color"], false);
        assert_eq!(environment["interactive"], false);
    }
}

#[test]
fn every_command_has_examples_and_attribution_in_its_help() {
    let out = run(&["describe"], &[]);
    let document: Value = serde_json::from_slice(&out.stdout).unwrap();
    for command in document["data"]["commands"].as_array().unwrap() {
        let name = command["name"].as_str().unwrap();
        let mut args: Vec<&str> = name.split(' ').collect();
        args.push("--help");
        let help = String::from_utf8(run(&args, &[]).stdout).unwrap();
        let examples = help.split("Examples:").nth(1).expect(name);
        assert!(
            examples.matches(&format!("bluetui {name}")).count() >= 2,
            "{name}"
        );
        assert!(examples.contains("--json"), "{name}");
        assert!(examples.contains("Mohamed Hammad"), "{name}");
    }
}

// --- Theme (PRD M5) ---

/// Runs `describe` verbosely with an isolated configuration directory, and
/// returns the diagnostics.
fn theme_diagnostics(args: &[&str], envs: &[(&str, &str)], config_home: &str) -> Vec<Value> {
    let mut all = vec!["describe", "-v"];
    all.extend(args);
    let mut environment = vec![("XDG_CONFIG_HOME", config_home)];
    environment.extend(envs);
    let out = run(&all, &environment);
    assert!(out.status.success());
    String::from_utf8(out.stderr)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["diagnostic"].clone())
        .collect()
}

fn resolved_theme(diagnostics: &[Value]) -> &str {
    diagnostics
        .iter()
        .find(|entry| entry["code"] == "THEME_RESOLVED")
        .and_then(|entry| entry["message"].as_str())
        .expect("the theme must be reported")
}

#[test]
fn theme_choice_is_reported() {
    let home = env!("CARGO_TARGET_TMPDIR");
    let environment = ("SPACECRAFT_THEME", "tokyonight");
    let found = theme_diagnostics(&[], &[environment], home);
    assert!(resolved_theme(&found).contains("`tokyonight`"));

    let found = theme_diagnostics(&["--theme", "steelbore-dawn"], &[environment], home);
    assert!(resolved_theme(&found).contains("`steelbore-dawn`"));

    let found = theme_diagnostics(&[], &[environment, ("NO_COLOR", "1")], home);
    assert!(resolved_theme(&found).contains("`steelbore-mono`"));
}

#[test]
fn bad_theme_names_and_files_are_skipped() {
    let home = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad-declaration");
    std::fs::create_dir_all(home.join("steelbore")).unwrap();
    std::fs::write(home.join("steelbore/theme.toml"), "[theme]\nbogus = 1\n").unwrap();
    let found = theme_diagnostics(
        &["--theme", "nope"],
        &[("SPACECRAFT_THEME", "tokyonight")],
        home.to_str().unwrap(),
    );
    assert!(resolved_theme(&found).contains("`tokyonight`"));
    let skipped = found
        .iter()
        .filter(|entry| entry["code"] == "THEME_SKIPPED");
    assert_eq!(skipped.count(), 2);
}

/// The `--verbose` line that says whether accessible mode is on, and why.
fn accessibility(args: &[&str], envs: &[(&str, &str)]) -> String {
    let args = [&["describe", "--json", "--verbose"], args].concat();
    let out = run(&args, envs);
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["diagnostic"]["code"] == "ACCESSIBILITY")
        .and_then(|line| Some(line["diagnostic"]["message"].as_str()?.to_owned()))
        .expect("accessible mode must be reported under --verbose")
}

/// Writes a configuration file that is removed when the test ends.
struct ConfigFile(std::path::PathBuf);

impl ConfigFile {
    fn new(name: &str, contents: &str) -> Self {
        let file = format!("bluetui-{}-{name}.toml", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, contents).expect("the temporary folder must be writable");
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("the path must be UTF-8")
    }
}

impl Drop for ConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn accessible_mode_is_off_until_asked_for() {
    let config = ConfigFile::new("a11y", "[accessibility]\nenabled = true\n");
    let with_config = ["--config", config.path()];
    for (args, envs, expected) in [
        (&[][..], &[][..], "is off; chosen by the default"),
        (&["--accessible"], &[], "is on; chosen by a flag"),
        (
            &[],
            &[("SPACECRAFT_A11Y", "1")],
            "is on; chosen by `SPACECRAFT_A11Y`",
        ),
        (&with_config, &[], "is on; chosen by the configuration file"),
        (
            &with_config,
            &[("SPACECRAFT_A11Y", "0")],
            "is off; chosen by `SPACECRAFT_A11Y`",
        ),
        (
            &["--no-accessible"],
            &[("SPACECRAFT_A11Y", "1")],
            "is off; chosen by a flag",
        ),
        (&[], &[("TERM", "dumb")], "is on; chosen by a hint"),
        (&[], &[("NO_COLOR", "1")], "is on; chosen by a hint"),
        (
            &[],
            &[("GTK_MODULES", "x:gail:atk-bridge")],
            "is on; chosen by a hint",
        ),
        (
            &["--no-accessible"],
            &[("NO_COLOR", "1")],
            "is off; chosen by a flag",
        ),
    ] {
        let message = accessibility(args, envs);
        assert!(message.contains(expected), "{args:?} {envs:?}: {message}");
    }
}
