//! Key presses for the system, sent like a real keyboard's: through KWin's
//! fake-input protocol when KWin offers it to us, otherwise through /dev/uinput.
//!
//! KWin gives `org_kde_kwin_fake_input` to the input method it launched (KWin
//! 6.8+), and before 6.8 to programs whose desktop file lists it in
//! `X-KDE-Wayland-Interfaces` (install.sh adds that). It needs no udev rule.
//! KWin doesn't announce the protocol to clients it won't serve, so a failed
//! bind is exactly when uinput is needed.

use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;

use crate::uinput::Uinput;

/// `wl_keyboard.key_state`.
const RELEASED: u32 = 0;
const PRESSED: u32 = 1;

pub struct Keys {
    fake: Option<OrgKdeKwinFakeInput>,
    uinput: Uinput,
}

impl Keys {
    /// Use `fake` if KWin offered it, otherwise open /dev/uinput.
    pub fn new(fake: Option<OrgKdeKwinFakeInput>) -> Self {
        match fake {
            Some(fake) => {
                fake.authenticate("vboard-rs".into(), "On-screen keyboard: types the keys you click".into());
                Keys { fake: Some(fake), uinput: Uinput::disabled() }
            }
            None => Keys { fake: None, uinput: Uinput::new() },
        }
    }

    /// No output (used when only rendering).
    pub fn disabled() -> Self {
        Keys { fake: None, uinput: Uinput::disabled() }
    }

    pub fn available(&self) -> bool {
        self.fake.is_some() || self.uinput.available()
    }

    /// Press `held` keys, tap `code`, release `held` in reverse order.
    pub fn tap(&mut self, code: u16, held: &[u16]) {
        let Some(fake) = &self.fake else {
            self.uinput.tap(code, held);
            return;
        };
        let key = |code: u16, state: u32| fake.keyboard_key(code.into(), state);
        for &h in held {
            key(h, PRESSED);
        }
        key(code, PRESSED);
        key(code, RELEASED);
        for &h in held.iter().rev() {
            key(h, RELEASED);
        }
    }
}
