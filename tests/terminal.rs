// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the full-screen interface does to the terminal it runs in.
//!
//! The program runs in a pseudo-terminal that never answers a question. Its D-Bus
//! service is a socket, so no Bluetooth hardware is needed.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixListener;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{LocalModes, Winsize, tcgetattr, tcsetwinsize};

const LIMIT: Duration = Duration::from_secs(20);

struct Session {
    child: Child,
    terminal: File,
    output: Receiver<Vec<u8>>,
    seen: String,
}

impl Session {
    fn start(bus: &str, envs: &[(&str, &str)]) -> Self {
        let main: OwnedFd = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&main).unwrap();
        unlockpt(&main).unwrap();
        let name = ptsname(&main, Vec::new()).unwrap();
        let terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OpenptFlags::NOCTTY.bits().cast_signed())
            .open(std::ffi::OsStr::from_bytes(name.as_bytes()))
            .unwrap();
        let size = Winsize {
            ws_row: 40,
            ws_col: 130,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        tcsetwinsize(&terminal, size).unwrap();

        let child = Command::new(env!("CARGO_BIN_EXE_bluetui"))
            .env_clear()
            .env("DBUS_SYSTEM_BUS_ADDRESS", bus)
            .env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"))
            .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
            .envs(envs.iter().copied())
            .stdin(terminal.try_clone().unwrap())
            .stdout(terminal.try_clone().unwrap())
            .stderr(terminal.try_clone().unwrap())
            .spawn()
            .unwrap();

        let (sender, output) = channel();
        let mut main = File::from(main);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = main.read(&mut buffer) {
                if sender.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            terminal,
            output,
            seen: String::new(),
        }
    }

    fn wait_for(&mut self, text: &str) {
        let end = Instant::now() + LIMIT;
        while !self.seen.contains(text) {
            let left = end.saturating_duration_since(Instant::now());
            match self.output.recv_timeout(left) {
                Ok(bytes) => self.seen += &String::from_utf8_lossy(&bytes),
                Err(error) => panic!("no {text:?} ({error}) in {:?}", self.seen),
            }
        }
    }

    fn finish(&mut self) -> ExitStatus {
        let end = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < end, "still running: {:?}", self.seen);
            std::thread::sleep(Duration::from_millis(10));
        };
        while let Ok(bytes) = self.output.recv_timeout(Duration::from_millis(200)) {
            self.seen += &String::from_utf8_lossy(&bytes);
        }
        status
    }

    fn is_raw(&self) -> bool {
        let modes = tcgetattr(&self.terminal).unwrap().local_modes;
        !modes.contains(LocalModes::ICANON | LocalModes::ECHO | LocalModes::ISIG)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The program stops before it starts an interface when Bluetooth is switched off.
fn switched_off() -> bool {
    let off = bluetui::rfkill::check().is_err();
    if off {
        eprintln!("skipped: Bluetooth is switched off on this computer");
    }
    off
}

/// A D-Bus service that accepts connections and then says nothing.
fn silent_bus(name: &str) -> (UnixListener, String) {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();
    (listener, format!("unix:path={}", path.display()))
}

#[rstest::rstest]
#[case::hang_up("hup", Signal::HUP)]
#[case::interrupt("int", Signal::INT)]
#[case::terminate("term", Signal::TERM)]
fn a_signal_restores_the_terminal(#[case] name: &str, #[case] signal: Signal) {
    if switched_off() {
        return;
    }
    let (_bus, address) = silent_bus(name);
    let mut session = Session::start(&address, &[("TERM", "xterm")]);
    session.wait_for("\x1b[2J");
    assert!(session.is_raw());

    kill_process(Pid::from_child(&session.child), signal).unwrap();
    let status = session.finish();
    assert_eq!(status.signal(), Some(signal.as_raw()));
    assert!(!session.is_raw());
    for mode in ["25", "1000", "1002", "1003", "1006", "1049"] {
        let on = session.seen.rfind(&format!("\x1b[?{mode}h"));
        let off = session.seen.rfind(&format!("\x1b[?{mode}l"));
        let (last, first) = if mode == "25" { (on, off) } else { (off, on) };
        assert!(
            first.is_some() && last > first,
            "mode {mode}: {:?}",
            session.seen
        );
    }
    assert!(
        !session.seen.contains("\x1b[6n"),
        "asked for the cursor position"
    );
}

#[rstest::rstest]
#[case::missing(&[])]
#[case::empty(&[("TERM", "")])]
#[case::dumb(&[("TERM", "dumb"), ("SPACECRAFT_A11Y", "0")])]
fn a_terminal_without_control_codes_gets_none(#[case] envs: &[(&str, &str)]) {
    if switched_off() {
        return;
    }
    let mut session = Session::start("unix:path=/nonexistent/bus", envs);
    session.finish();
    assert!(!session.seen.contains('\x1b'), "{:?}", session.seen);
    assert!(session.seen.contains("[WARN]"), "{:?}", session.seen);
}

// Rust guideline compliant 2026-05-18
