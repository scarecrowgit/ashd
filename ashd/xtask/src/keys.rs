//! A virtual keyboard (`zwp_virtual_keyboard_v1`) inside a nested session: real key presses and
//! releases (modifiers included) with timing, so compositor binds that care about *held* keys
//! (the recent-windows switcher stays open while Mod is held) can be driven. `wlrctl keyboard
//! type … modifiers …` only sets the modifier state and never sends a Mod key release, so it
//! cannot close the switcher.
//!
//! The ashd niri fork (smithay) routes virtual keyboard keys through its normal input path, so
//! binds fire as for a physical keyboard. The connection goes to the session's own socket
//! (`$root/$WAYLAND_DISPLAY`), never to the environment of the calling process.
//!
//! `cargo xtask keys <root> <seq>`: `+super` press, `-super` release, `tab` tap, `@300` wait
//! 300 ms; names: super shift ctrl alt tab grave space esc return up down left right
//! backspace delete, 0–9, a–z. The keymap is the
//! desktop's: `us,ru` with `grp:ctrl_space_toggle` (Ctrl+Space switches the layout).

use std::{
    io::Write,
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use clap::Args;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};

use crate::nested::Session;

#[derive(Args)]
pub struct KeysArgs {
    /// Session root (`cargo xtask nested start`).
    pub root: PathBuf,
    /// Send the keys to the headless parent (sway) instead, which passes them to the nested
    /// niri window like a physical keyboard: niri then uses its own configured keymap and layout
    /// state (layout switching works), not the virtual keyboard's.
    #[arg(long)]
    pub parent: bool,
    /// Key sequence, e.g. `+super tab @700 -super`.
    #[arg(required = true, num_args = 1..)]
    pub seq: Vec<String>,
}

pub fn dispatch(args: KeysArgs) -> Result<ExitCode> {
    let session = Session::attach(&args.root)?;
    let mut kb = if args.parent { Keyboard::connect_to(&session, &session.parent_display)? } else { Keyboard::connect(&session)? };
    kb.run(&args.seq.join(" "))?;
    Ok(ExitCode::SUCCESS)
}

const KEYMAP: &str = "xkb_keymap {\n\
    xkb_keycodes { include \"evdev+aliases(qwerty)\" };\n\
    xkb_types { include \"complete\" };\n\
    xkb_compat { include \"complete\" };\n\
    xkb_symbols { include \"pc+us+ru:2+inet(evdev)+group(ctrl_space_toggle)\" };\n\
};\n";

/// evdev key code of a key name.
pub fn code(name: &str) -> Option<u32> {
    Some(match name {
        "esc" => 1,
        "tab" => 15,
        "return" => 28,
        "ctrl" => 29,
        "grave" => 41,
        "space" => 57,
        "shift" => 42,
        "alt" => 56,
        "up" => 103,
        "left" => 105,
        "right" => 106,
        "down" => 108,
        "super" => 125,
        "backspace" => 14,
        "delete" => 111,
        // digits and letters (us layout)
        "1" => 2, "2" => 3, "3" => 4, "4" => 5, "5" => 6, "6" => 7, "7" => 8, "8" => 9, "9" => 10, "0" => 11,
        "q" => 16, "w" => 17, "e" => 18, "r" => 19, "t" => 20, "y" => 21, "u" => 22, "i" => 23,
        "o" => 24, "p" => 25, "a" => 30, "s" => 31, "d" => 32, "f" => 33, "g" => 34, "h" => 35,
        "j" => 36, "k" => 37, "l" => 38, "z" => 44, "x" => 45, "c" => 46, "v" => 47, "b" => 48,
        "n" => 49, "m" => 50,
        _ => return None,
    })
}

struct State;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
wayland_client::delegate_noop!(State: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
wayland_client::delegate_noop!(State: ZwpVirtualKeyboardV1);

pub struct Keyboard {
    queue: EventQueue<State>,
    kb: ZwpVirtualKeyboardV1,
    start: Instant,
    held: Vec<u32>,
}

impl Keyboard {
    pub fn connect(session: &Session) -> Result<Keyboard> {
        Self::connect_to(session, &session.wayland_display)
    }

    /// A virtual keyboard on the session's socket `display` (niri's or the parent's).
    pub fn connect_to(session: &Session, display: &str) -> Result<Keyboard> {
        let sock = session.root.join(display);
        let stream = UnixStream::connect(&sock).with_context(|| format!("connecting to {}", sock.display()))?;
        let conn = Connection::from_socket(stream).context("wayland connection")?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).context("registry")?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).context("wl_seat")?;
        let mgr: ZwpVirtualKeyboardManagerV1 = globals.bind(&qh, 1..=1, ()).context("zwp_virtual_keyboard_manager_v1")?;
        let kb = mgr.create_virtual_keyboard(&seat, &qh, ());
        let mut file = tempfile::tempfile().context("keymap file")?;
        file.write_all(KEYMAP.as_bytes())?;
        file.write_all(&[0])?;
        file.flush()?;
        kb.keymap(1, file.as_fd(), (KEYMAP.len() + 1) as u32);
        queue.roundtrip(&mut State).context("roundtrip after keymap")?;
        Ok(Keyboard { queue, kb, start: Instant::now(), held: Vec::new() })
    }

    /// Press or release `code`, and wait until the compositor has processed it.
    pub fn key(&mut self, code: u32, pressed: bool) -> Result<()> {
        let time = self.start.elapsed().as_millis() as u32;
        self.kb.key(time, code, u32::from(pressed));
        if pressed {
            self.held.push(code);
        } else {
            self.held.retain(|c| *c != code);
        }
        self.queue.roundtrip(&mut State).context("roundtrip after key")?;
        Ok(())
    }

    /// Run a key sequence (see the module docs).
    pub fn run(&mut self, seq: &str) -> Result<()> {
        for tok in seq.split_whitespace() {
            if let Some(ms) = tok.strip_prefix('@') {
                std::thread::sleep(Duration::from_millis(ms.parse().with_context(|| format!("`{tok}`"))?));
                continue;
            }
            let (name, what) = match tok.as_bytes()[0] {
                b'+' => (&tok[1..], Some(true)),
                b'-' => (&tok[1..], Some(false)),
                _ => (tok, None),
            };
            let Some(c) = code(name) else { bail!("unknown key `{name}`") };
            match what {
                Some(p) => self.key(c, p)?,
                None => {
                    self.key(c, true)?;
                    std::thread::sleep(Duration::from_millis(30));
                    self.key(c, false)?;
                }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(())
    }
}

impl Drop for Keyboard {
    /// Never leave a key held in the session.
    fn drop(&mut self) {
        for c in std::mem::take(&mut self.held) {
            let _ = self.key(c, false);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn key_names() {
        assert_eq!(super::code("super"), Some(125));
        assert_eq!(super::code("tab"), Some(15));
        assert_eq!(super::code("3"), Some(4));
        assert_eq!(super::code("nope"), None);
    }
}
