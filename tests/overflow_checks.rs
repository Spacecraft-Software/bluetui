// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fails when compiler flags on this machine have switched off the overflow
//! checks that the other tests rely on (Standard §3.2.2).

use std::hint::black_box;

#[test]
fn overflow_checks_are_on() {
    let wrapped = std::panic::catch_unwind(|| black_box(u8::MAX) + black_box(1u8));
    assert!(wrapped.is_err(), "overflow checks are off in this build");
}

// Rust guideline compliant 2026-05-18
