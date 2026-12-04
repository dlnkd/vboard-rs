//! Key grid: a function row plus standard ANSI geometry, 15 units wide.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Types a character (label comes from the system keymap).
    Char,
    /// Space bar.
    Space,
    /// Non-character key always sent through uinput (Esc, Enter, arrows, ...).
    Special(&'static str),
    /// One-shot modifier.
    Modifier(&'static str),
    /// Local Caps Lock (affects labels and typed text).
    Caps,
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// Linux evdev key code.
    pub code: u16,
    /// Width in key units.
    pub width: f32,
    pub kind: Kind,
}

pub const ROWS: usize = 6;
/// Relative row heights: the function row is shorter than the main rows.
pub const ROW_WEIGHTS: [f32; ROWS] = [0.7, 1.0, 1.0, 1.0, 1.0, 1.0];
pub const UNITS: f32 = 15.0;

pub const KEY_ESC: u16 = 1;
pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_TAB: u16 = 15;
pub const KEY_ENTER: u16 = 28;
pub const KEY_SPACE: u16 = 57;
pub const KEY_CAPSLOCK: u16 = 58;

pub const MOD_SHIFT_L: u16 = 42;
pub const MOD_SHIFT_R: u16 = 54;
pub const MOD_CTRL_L: u16 = 29;
pub const MOD_CTRL_R: u16 = 97;
pub const MOD_ALT_L: u16 = 56;
pub const MOD_ALT_R: u16 = 100;
pub const MOD_SUPER_L: u16 = 125;
pub const MOD_SUPER_R: u16 = 126;

pub fn is_shift(code: u16) -> bool {
    code == MOD_SHIFT_L || code == MOD_SHIFT_R
}

const fn ch(code: u16) -> Key {
    Key { code, width: 1.0, kind: Kind::Char }
}
const fn sp(code: u16, width: f32, label: &'static str) -> Key {
    Key { code, width, kind: Kind::Special(label) }
}
const fn md(code: u16, width: f32, label: &'static str) -> Key {
    Key { code, width, kind: Kind::Modifier(label) }
}

pub fn rows() -> [Vec<Key>; ROWS] {
    [
        // F1-F12 Home End Del
        vec![
            sp(59, 1.0, "F1"),
            sp(60, 1.0, "F2"),
            sp(61, 1.0, "F3"),
            sp(62, 1.0, "F4"),
            sp(63, 1.0, "F5"),
            sp(64, 1.0, "F6"),
            sp(65, 1.0, "F7"),
            sp(66, 1.0, "F8"),
            sp(67, 1.0, "F9"),
            sp(68, 1.0, "F10"),
            sp(87, 1.0, "F11"),
            sp(88, 1.0, "F12"),
            sp(102, 1.0, "Home"),
            sp(107, 1.0, "End"),
            sp(111, 1.0, "Del"),
        ],
        // ` 1 2 3 4 5 6 7 8 9 0 - =  Backspace
        [41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]
            .into_iter()
            .map(ch)
            .chain([sp(KEY_BACKSPACE, 2.0, "⌫")])
            .collect(),
        // Tab Q W E R T Y U I O P [ ] \
        std::iter::once(sp(KEY_TAB, 1.5, "Tab"))
            .chain([16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27].into_iter().map(ch))
            .chain([Key { code: 43, width: 1.5, kind: Kind::Char }])
            .collect(),
        // Caps A S D F G H J K L ; ' Enter
        std::iter::once(Key { code: KEY_CAPSLOCK, width: 1.75, kind: Kind::Caps })
            .chain([30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40].into_iter().map(ch))
            .chain([sp(KEY_ENTER, 2.25, "Enter")])
            .collect(),
        // Shift Z X C V B N M , . / Shift ↑
        std::iter::once(md(MOD_SHIFT_L, 2.25, "Shift"))
            .chain([44, 45, 46, 47, 48, 49, 50, 51, 52, 53].into_iter().map(ch))
            .chain([md(MOD_SHIFT_R, 1.75, "Shift"), sp(103, 1.0, "↑")])
            .collect(),
        vec![
            md(MOD_CTRL_L, 1.25, "Ctrl"),
            md(MOD_SUPER_L, 1.25, "Super"),
            md(MOD_ALT_L, 1.25, "Alt"),
            Key { code: KEY_SPACE, width: 5.25, kind: Kind::Space },
            md(MOD_ALT_R, 1.0, "Alt"),
            md(MOD_SUPER_R, 1.0, "Super"),
            md(MOD_CTRL_R, 1.0, "Ctrl"),
            sp(105, 1.0, "←"),
            sp(108, 1.0, "↓"),
            sp(106, 1.0, "→"),
        ],
    ]
}

/// Codes of the main-block keys every keyboard has (used to prefer them when
/// several keys could type a character).
pub fn common_codes() -> Vec<u16> {
    rows().iter().skip(1).flatten().map(|k| k.code).collect()
}

#[cfg(test)]
mod tests {
    use evdev::KeyCode;

    #[test]
    fn function_row_codes_match_evdev() {
        let expected = [
            KeyCode::KEY_F1, KeyCode::KEY_F2, KeyCode::KEY_F3, KeyCode::KEY_F4, KeyCode::KEY_F5,
            KeyCode::KEY_F6, KeyCode::KEY_F7, KeyCode::KEY_F8, KeyCode::KEY_F9, KeyCode::KEY_F10,
            KeyCode::KEY_F11, KeyCode::KEY_F12, KeyCode::KEY_HOME, KeyCode::KEY_END, KeyCode::KEY_DELETE,
        ];
        let codes: Vec<u16> = super::rows()[0].iter().map(|k| k.code).collect();
        assert_eq!(codes, expected.iter().map(|k| k.0).collect::<Vec<_>>());
    }

    #[test]
    fn rows_are_fifteen_units() {
        for row in super::rows() {
            let total: f32 = row.iter().map(|k| k.width).sum();
            assert!((total - super::UNITS).abs() < 1e-4, "row width {total}");
        }
    }
}
