//! Virtual keyboard device through /dev/uinput.

use evdev::{uinput::VirtualDevice, AttributeSet, InputEvent, KeyCode};

use crate::keymap::MAX_EVDEV_CODE;

const EV_KEY: u16 = 0x01;

pub struct Uinput {
    device: Option<VirtualDevice>,
}

impl Uinput {
    pub fn new() -> Self {
        let device = (|| {
            let keys: AttributeSet<KeyCode> = (1..=MAX_EVDEV_CODE).map(KeyCode).collect();
            VirtualDevice::builder()?
                .name("vboard-rs virtual keyboard")
                .with_keys(&keys)?
                .build()
        })();
        match device {
            Ok(device) => Uinput { device: Some(device) },
            Err(err) => {
                eprintln!("vboard: uinput unavailable ({err}); keys that need it are disabled");
                Uinput { device: None }
            }
        }
    }

    pub fn available(&self) -> bool {
        self.device.is_some()
    }

    /// No device (used when only rendering).
    pub fn disabled() -> Self {
        Uinput { device: None }
    }

    /// Press `held` keys, tap `code`, release `held` in reverse order.
    pub fn tap(&mut self, code: u16, held: &[u16]) {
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
