//! Virtual keyboard device through /dev/uinput.

use std::time::{Duration, Instant};

use evdev::{uinput::VirtualDevice, AttributeSet, InputEvent, KeyCode};

use crate::keymap::MAX_EVDEV_CODE;

const EV_KEY: u16 = 0x01;

pub struct Uinput {
    device: Option<VirtualDevice>,
    /// False when only rendering: never open a device.
    enabled: bool,
    /// When opening last failed, so a missing permission is retried at most
    /// once a second instead of on every key.
    last_failure: Option<Instant>,
}

/// How long to wait between attempts to open /dev/uinput.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// A new device is only usable once the compositor has picked it up; keys
/// sent before that are lost.
const SETTLE_TIME: Duration = Duration::from_millis(200);

impl Uinput {
    pub fn new() -> Self {
        let mut uinput = Uinput { device: None, enabled: true, last_failure: None };
        uinput.open();
        uinput
    }

    /// No device (used when only rendering).
    pub fn disabled() -> Self {
        Uinput { device: None, enabled: false, last_failure: None }
    }

    pub fn available(&self) -> bool {
        self.device.is_some()
    }

    /// Try to create the virtual keyboard. Returns true if it is open.
    fn open(&mut self) -> bool {
        let first_try = self.last_failure.is_none();
        let keys: AttributeSet<KeyCode> = (1..=MAX_EVDEV_CODE).map(KeyCode).collect();
        let device = VirtualDevice::builder().and_then(|b| b.name("vboard-rs virtual keyboard").with_keys(&keys)?.build());
        match device {
            Ok(device) => {
                if !first_try {
                    eprintln!("vboard: uinput is available now");
                }
                self.device = Some(device);
                self.last_failure = None;
                true
            }
            Err(err) => {
                if first_try {
                    eprintln!("vboard: uinput unavailable ({err}); keys that need it are disabled until it works");
                }
                self.last_failure = Some(Instant::now());
                false
            }
        }
    }

    /// If there is no device yet, try again (for example after
    /// `install.sh --system` gave access), but not more than once a second.
    fn ensure_open(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        if !self.enabled || self.last_failure.is_some_and(|t| t.elapsed() < RETRY_INTERVAL) {
            return false;
        }
        if !self.open() {
            return false;
        }
        std::thread::sleep(SETTLE_TIME);
        true
    }

    /// Press `held` keys, tap `code`, release `held` in reverse order.
    pub fn tap(&mut self, code: u16, held: &[u16]) {
        if !self.ensure_open() {
            return;
        }
        let Some(device) = self.device.as_mut() else { return };
        let mut send = |code: u16, value: i32| {
            if let Err(err) = device.emit(&[InputEvent::new(EV_KEY, code, value)]) {
                eprintln!("vboard: uinput write failed: {err}");
            }
        };
        for &h in held {
            send(h, 1);
        }
        send(code, 1);
        send(code, 0);
        for &h in held.iter().rev() {
            send(h, 0);
        }
    }
}
