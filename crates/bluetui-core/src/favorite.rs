// SPDX-FileCopyrightText: 2024 Badr Badri <contact@pythops.com>
// SPDX-License-Identifier: GPL-3.0-only

use anyhow::{Context, Result};
use bluer::Address;
use std::str::FromStr;

/// Reads the favorite addresses. A missing file means there are none, and a line
/// that is not an address is skipped so that it cannot hide the valid ones.
pub fn read_favorite_devices_from_disk() -> Result<Vec<Address>> {
    let data_dir = dirs::data_dir()
        .context("unable to find data_dir")?
        .join("bluetui");

    let contents = match std::fs::read_to_string(data_dir.join("favorites.txt")) {
        Ok(contents) => contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).context("unable to read favorites file"),
    };

    Ok(contents
        .lines()
        .filter_map(|line| Address::from_str(line.trim()).ok())
        .collect())
}

pub fn save_favorite_devices_to_disk(favorite_devices: &[Address]) -> Result<()> {
    let data_dir = dirs::data_dir()
        .context("unable to find data_dir")?
        .join("bluetui");

    if !data_dir.exists() {
        std::fs::create_dir_all(&data_dir)
            .context("unable to create parent dir(s) to favorites file")?;
    }

    let file_path = data_dir.join("favorites.txt");

    let mut contents =
        String::with_capacity(favorite_devices.len() * (Address::any().to_string() + "\n").len());

    for device in favorite_devices {
        contents.push_str(&device.to_string());
        contents.push('\n');
    }

    std::fs::write(file_path, contents).context("error writing favorites file")?;

    Ok(())
}
