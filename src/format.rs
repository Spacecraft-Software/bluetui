// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Text renderings of a JSON [`Value`]: YAML, CSV, and terminal tables.
//!
//! These are written here rather than taken from a crate because the input is
//! always a [`Value`] and output is the only direction needed.

use std::fmt::Write as _;

use ratatui::text::Span;
use serde_json::{Map, Value};

use crate::diagnostic::sanitize;

/// Columns shown for a table nested inside another record.
const NESTED: [(&str, &[&str]); 4] = [
    ("commands", &["name", "summary"]),
    ("paired_devices", DEVICE_TABLE),
    ("new_devices", DEVICE_TABLE),
    ("discovered", DEVICE_TABLE),
];

/// Device columns for a terminal. The alias is last because it can contain
/// spaces, which keeps the other columns easy to pick out with `awk`.
pub const DEVICE_TABLE: &[&str] = &[
    "address",
    "adapter",
    "is_paired",
    "is_trusted",
    "is_connected",
    "is_favorite",
    "battery_percentage",
    "alias",
];

/// Renders `value` as a YAML 1.2 document.
#[must_use]
pub fn yaml(value: &Value) -> String {
    let mut out = String::new();
    match value {
        Value::Object(map) if !map.is_empty() => yaml_map(&mut out, map, 0, false),
        Value::Array(items) if !items.is_empty() => yaml_list(&mut out, items, 0),
        scalar => {
            out.push_str(&yaml_scalar(scalar));
            out.push('\n');
        }
    }
    out
}

fn yaml_map(out: &mut String, map: &Map<String, Value>, indent: usize, inline_first: bool) {
    for (index, (key, value)) in map.iter().enumerate() {
        if index > 0 || !inline_first {
            out.push_str(&" ".repeat(indent));
        }
        out.push_str(&yaml_string(key));
        out.push(':');
        match value {
            Value::Object(child) if !child.is_empty() => {
                out.push('\n');
                yaml_map(out, child, indent + 2, false);
            }
            Value::Array(items) if !items.is_empty() => {
                out.push('\n');
                yaml_list(out, items, indent + 2);
            }
            scalar => {
                out.push(' ');
                out.push_str(&yaml_scalar(scalar));
                out.push('\n');
            }
        }
    }
}

fn yaml_list(out: &mut String, items: &[Value], indent: usize) {
    for item in items {
        out.push_str(&" ".repeat(indent));
        out.push('-');
        match item {
            Value::Object(child) if !child.is_empty() => {
                out.push(' ');
                yaml_map(out, child, indent + 2, true);
            }
            Value::Array(children) if !children.is_empty() => {
                out.push('\n');
                yaml_list(out, children, indent + 2);
            }
            scalar => {
                out.push(' ');
                out.push_str(&yaml_scalar(scalar));
                out.push('\n');
            }
        }
    }
}

fn yaml_scalar(value: &Value) -> String {
    match value {
        Value::String(text) => yaml_string(text),
        // Numbers, booleans, null, `[]`, and `{}` are the same in YAML and JSON.
        other => other.to_string(),
    }
}

/// Quotes a string. A JSON string is a valid YAML double-quoted scalar, except
/// that YAML also wants the characters in `0x7F..=0x9F` escaped.
fn yaml_string(text: &str) -> String {
    let mut out = String::new();
    for c in Value::from(text).to_string().chars() {
        if ('\u{7f}'..='\u{9f}').contains(&c) {
            let _ = write!(out, "\\x{:02X}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// Renders records as RFC 4180 CSV with a header row.
///
/// Rows end in `terminator`. Nested values become JSON text in their cell.
#[must_use]
pub fn csv(data: &Value, columns: &[&str], terminator: char) -> String {
    let mut out = columns
        .iter()
        .map(|c| csv_cell(c))
        .collect::<Vec<_>>()
        .join(",");
    out.push(terminator);
    for record in records(data) {
        let row: Vec<String> = columns
            .iter()
            .map(|column| match record.get(column) {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(text)) => csv_cell(text),
                Some(other) => csv_cell(&other.to_string()),
            })
            .collect();
        out.push_str(&row.join(","));
        out.push(terminator);
    }
    out
}

fn csv_cell(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// Views a list as its items and anything else as a single record.
fn records(data: &Value) -> &[Value] {
    match data {
        Value::Array(items) => items,
        other => std::slice::from_ref(other),
    }
}

/// Renders data for a terminal: a table for a list, or `field: value` lines for
/// one record. Lines end in `terminator`.
///
/// `one_field_per_line` replaces tables with one `field: value` line each and a
/// blank line between records, because columns mean nothing when read aloud.
#[must_use]
pub fn human(data: &Value, columns: &[&str], terminator: char, one_field_per_line: bool) -> String {
    let table = if one_field_per_line { fields } else { table };
    let mut lines = Vec::new();
    match data {
        Value::Array(items) => table(&mut lines, items, columns, ""),
        record => {
            for column in columns {
                let Some(value) = record.get(column) else {
                    continue;
                };
                match value {
                    Value::Array(items) if items.iter().any(Value::is_object) => {
                        let nested = NESTED
                            .iter()
                            .find(|(name, _)| name == column)
                            .map_or(&[][..], |(_, columns)| columns);
                        lines.push(format!("{column}:"));
                        table(&mut lines, items, nested, "  ");
                    }
                    Value::Object(map) => {
                        lines.push(format!("{column}:"));
                        lines.extend(map.iter().map(|(k, v)| format!("  {k}: {}", cell(v))));
                    }
                    scalar => lines.push(format!("{column}: {}", cell(scalar))),
                }
            }
        }
    }
    let mut out = String::new();
    for line in lines {
        out.push_str(&line);
        out.push(terminator);
    }
    out
}

fn fields(lines: &mut Vec<String>, items: &[Value], columns: &[&str], indent: &str) {
    if items.is_empty() {
        lines.push(format!("{indent}none"));
    }
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        for column in columns {
            if let Some(value) = item.get(column) {
                let name = column
                    .trim_start_matches("is_")
                    .trim_end_matches("_percentage")
                    .replace('_', " ");
                lines.push(format!("{indent}{name}: {}", cell(value)));
            }
        }
    }
}

fn table(lines: &mut Vec<String>, items: &[Value], columns: &[&str], indent: &str) {
    let mut rows = vec![columns.iter().map(|c| heading(c)).collect::<Vec<_>>()];
    rows.extend(items.iter().map(|item| {
        columns
            .iter()
            .map(|column| item.get(column).map_or_else(|| "-".to_owned(), cell))
            .collect()
    }));
    let widths: Vec<usize> = (0..columns.len())
        .map(|i| rows.iter().map(|row| width(&row[i])).max().unwrap_or(0))
        .collect();
    for row in rows {
        let mut line = indent.to_owned();
        for (text, column_width) in row.iter().zip(&widths) {
            line.push_str(text);
            line.push_str(&" ".repeat(column_width.saturating_sub(width(text)) + 2));
        }
        lines.push(line.trim_end().to_owned());
    }
}

fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// `is_paired` becomes `PAIRED`; `battery_percentage` becomes `BATTERY`.
fn heading(column: &str) -> String {
    column
        .trim_start_matches("is_")
        .trim_end_matches("_percentage")
        .to_uppercase()
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::Bool(true) => "yes".to_owned(),
        Value::Bool(false) => "no".to_owned(),
        Value::String(text) => sanitize(text),
        Value::Array(items) => items.iter().map(cell).collect::<Vec<_>>().join(", "),
        other => sanitize(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yaml_nests_and_quotes() {
        let value = json!({
            "a": [{ "x": 1, "y": "no: \"q\"\n\u{85}" }, 2, [3]],
            "b": {}, "c": null, "d": { "e": true }
        });
        assert_eq!(
            yaml(&value),
            concat!(
                "\"a\":\n",
                "  - \"x\": 1\n",
                "    \"y\": \"no: \\\"q\\\"\\n\\x85\"\n",
                "  - 2\n",
                "  -\n",
                "    - 3\n",
                "\"b\": {}\n",
                "\"c\": null\n",
                "\"d\":\n",
                "  \"e\": true\n",
            )
        );
    }

    #[test]
    fn csv_quotes_and_fills_gaps() {
        let data = json!([{ "a": "x,\"y\"", "b": 1 }, { "b": [1, 2] }]);
        assert_eq!(
            csv(&data, &["a", "b"], '\n'),
            "a,b\n\"x,\"\"y\"\"\",1\n,\"[1,2]\"\n"
        );
    }

    #[test]
    fn csv_of_nothing_still_has_a_header() {
        assert_eq!(csv(&json!([]), &["a", "b"], '\n'), "a,b\n");
    }

    #[test]
    fn tables_align_and_strip_control_characters() {
        let data = json!([
            { "is_paired": true, "alias": "Büro \x1b[2J" },
            { "is_paired": false, "alias": "x" }
        ]);
        assert_eq!(
            human(&data, &["alias", "is_paired"], '\n', false),
            "ALIAS      PAIRED\nBüro \u{fffd}[2J  yes\nx          no\n"
        );
    }

    #[test]
    fn records_can_be_read_one_field_at_a_time() {
        let data = json!([{ "is_paired": true, "alias": "a" }, { "is_paired": false }]);
        assert_eq!(
            human(&data, &["alias", "is_paired"], '\n', true),
            "alias: a\npaired: yes\n\npaired: no\n"
        );
        assert_eq!(human(&json!([]), &["alias"], '\n', true), "none\n");
    }

    #[test]
    fn one_record_is_field_lines() {
        let data =
            json!({ "name": "hci0", "is_powered": true, "new_devices": [{ "address": "A" }] });
        let text = human(&data, &["name", "is_powered", "new_devices"], '\n', false);
        assert!(text.starts_with("name: hci0\nis_powered: yes\nnew_devices:\n  ADDRESS"));
    }
}

// Rust guideline compliant 2026-05-18
