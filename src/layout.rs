//! Key grid, 15 units wide: an optional function row, then ANSI-based rows
//! laid out for one pointer (no right Shift, Ctrl or Super; Up above Down).
//! The ISO key left of Z appears when the layout needs it (`< > |` on German,
//! French), and right Alt when the layout uses it as AltGr.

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
    /// Empty space: not drawn, not clickable.
    Gap,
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
/// Padding around the panel, in logical pixels.
pub const PAD: f32 = 6.0;
/// Height of the top strip (Esc, suggestions, grips) relative to a main row.
pub const STRIP_WEIGHT: f32 = 0.8;
/// Main-row height divided by key-unit width: 1.0 = square keys, like keycaps.
pub const KEY_ASPECT: f32 = 1.0;

fn rows_weight(function_row: bool) -> f32 {
    let first = if function_row { 0 } else { 1 };
    ROW_WEIGHTS[first..].iter().sum::<f32>() + STRIP_WEIGHT
}

/// Window height giving square keys at this width.
pub fn proportional_height(width: f32, function_row: bool) -> f32 {
    let unit = (width - 2.0 * PAD) / UNITS;
    2.0 * PAD + rows_weight(function_row) * unit * KEY_ASPECT
}

/// Window width giving square keys at this height.
pub fn proportional_width(height: f32, function_row: bool) -> f32 {
    let unit = (height - 2.0 * PAD) / (rows_weight(function_row) * KEY_ASPECT);
    2.0 * PAD + UNITS * unit
}

/// The proportional width closest to the size (target_w, target_h): the
/// projection onto the line height = proportional_height(width). Continuous in
/// the target, so dragging never jumps.
pub fn proportional_fit(target_w: f32, target_h: f32, function_row: bool) -> f32 {
    let slope = rows_weight(function_row) * KEY_ASPECT / UNITS;
    let offset = proportional_height(0.0, function_row);
    (target_w + slope * (target_h - offset)) / (1.0 + slope * slope)
}

/// Something on the panel the pointer can hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// Row and index into `rows()`.
    Key(usize, usize),
    Suggestion(usize),
    Esc,
    Move,
    Resize,
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

pub const SUGGESTION_SLOTS: usize = 5;
/// Space between neighbouring keys, in logical pixels.
const KEY_GAP: f32 = 4.0;

/// The top strip, left to right, in key units (`None` is empty space). Hide
/// has space on both sides, so a near miss on a suggestion or the move grip
/// doesn't hide the keyboard. Resize sits at the top-right corner, the corner
/// it moves.
fn strip() -> Vec<(Option<Target>, f32)> {
    let mut items = vec![(Some(Target::Esc), 1.25)];
    items.extend((0..SUGGESTION_SLOTS).map(|i| (Some(Target::Suggestion(i)), 10.25 / SUGGESTION_SLOTS as f32)));
    items.extend([(None, 0.5), (Some(Target::Hide), 0.75), (None, 0.5), (Some(Target::Move), 1.0), (Some(Target::Resize), 0.75)]);
    items
}

/// Where everything is on a `width` x `height` panel, in logical pixels.
pub fn targets(width: f32, height: f32, function_row: bool, rows: &[Vec<Key>; ROWS]) -> Vec<(Rect, Target)> {
    let unit = (width - 2.0 * PAD) / UNITS;
    let first_row = if function_row { 0 } else { 1 };
    let row_unit = (height - 2.0 * PAD) / rows_weight(function_row);
    let inset = |x: f32, y: f32, w: f32, h: f32| Rect { x: x + KEY_GAP / 2.0, y: y + KEY_GAP / 2.0, w: w - KEY_GAP, h: h - KEY_GAP };
    let mut out = Vec::new();

    let (mut x, strip_h) = (PAD, row_unit * STRIP_WEIGHT);
    for (target, width) in strip() {
        if let Some(target) = target {
            out.push((inset(x, PAD, unit * width, strip_h), target));
        }
        x += unit * width;
    }

    let mut y = PAD + strip_h;
    for (r, row) in rows.iter().enumerate().skip(first_row) {
        let h = row_unit * ROW_WEIGHTS[r];
        let mut x = PAD;
        for (i, key) in row.iter().enumerate() {
            if key.kind != Kind::Gap {
                out.push((inset(x, y, unit * key.width, h), Target::Key(r, i)));
            }
            x += unit * key.width;
        }
        y += h;
    }
    out
}

/// Panel size for a resize drag that puts the top-right corner at `target`
/// (width, height), clamped to `min` and `max`. Unless `free`, keeps square
/// keys.
pub fn resize(target: (f32, f32), free: bool, function_row: bool, min: (f32, f32), max: (f32, f32)) -> (u32, u32) {
    let max = (max.0.max(min.0), max.1.max(min.1));
    let (w, h) = if free {
        (target.0.clamp(min.0, max.0), target.1.clamp(min.1, max.1))
    } else {
        let lo = min.0.max(proportional_width(min.1, function_row));
        let hi = max.0.min(proportional_width(max.1, function_row)).max(lo);
        let w = proportional_fit(target.0, target.1, function_row).clamp(lo, hi);
        (w, proportional_height(w, function_row))
    };
    (w.round() as u32, h.round() as u32)
}

pub const KEY_ESC: u16 = 1;
pub const KEY_BACKSPACE: u16 = 14;
pub const KEY_TAB: u16 = 15;
pub const KEY_ENTER: u16 = 28;
pub const KEY_SPACE: u16 = 57;
pub const KEY_CAPSLOCK: u16 = 58;
/// The ISO key between left Shift and Z.
pub const KEY_102ND: u16 = 86;

pub const MOD_SHIFT_L: u16 = 42;
pub const MOD_SHIFT_R: u16 = 54;
pub const MOD_CTRL_L: u16 = 29;
pub const MOD_ALT_L: u16 = 56;
pub const MOD_ALT_R: u16 = 100;
pub const MOD_SUPER_L: u16 = 125;

pub fn is_shift(code: u16) -> bool {
    code == MOD_SHIFT_L || code == MOD_SHIFT_R
}

/// Esc, which sits in the top strip rather than a key row. It is an ordinary
/// special key, so held modifiers apply to it like any other.
pub const ESC: Key = Key { code: KEY_ESC, width: 1.25, kind: Kind::Special("Esc") };

const fn ch(code: u16) -> Key {
    Key { code, width: 1.0, kind: Kind::Char }
}
const fn sp(code: u16, width: f32, label: &'static str) -> Key {
    Key { code, width, kind: Kind::Special(label) }
}
const fn gap(width: f32) -> Key {
    Key { code: 0, width, kind: Kind::Gap }
}
const fn md(code: u16, width: f32, label: &'static str) -> Key {
    Key { code, width, kind: Kind::Modifier(label) }
}

/// The key rows; `iso` adds the key left of Z, taking width from left Shift,
/// and `altgr` adds right Alt, taking width from Space. One pointer types
/// everything, so there is no right Ctrl or Super; their width goes to Space.
pub fn rows(iso: bool, altgr: bool) -> [Vec<Key>; ROWS] {
    let shift_l: &[Key] = if iso { &[md(MOD_SHIFT_L, 1.25, "Shift"), ch(KEY_102ND)] } else { &[md(MOD_SHIFT_L, 2.25, "Shift")] };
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
        // Shift (ISO key) Z X C V B N M , . /  ↑ (above ↓)
        shift_l
            .iter()
            .copied()
            .chain([44, 45, 46, 47, 48, 49, 50, 51, 52, 53].into_iter().map(ch))
            .chain([gap(0.75), sp(103, 1.0, "↑"), gap(1.0)])
            .collect(),
        [
            md(MOD_CTRL_L, 1.25, "Ctrl"),
            md(MOD_SUPER_L, 1.25, "Super"),
            md(MOD_ALT_L, 1.25, "Alt"),
            Key { code: KEY_SPACE, width: if altgr { 7.25 } else { 8.25 }, kind: Kind::Space },
        ]
        .into_iter()
        .chain(altgr.then(|| md(MOD_ALT_R, 1.0, "AltGr")))
        .chain([sp(105, 1.0, "←"), sp(108, 1.0, "↓"), sp(106, 1.0, "→")])
        .collect(),
    ]
}

/// Codes of the main-block keys every keyboard has (used to prefer them when
/// several keys could type a character).
pub fn common_codes() -> Vec<u16> {
    rows(false, false).iter().skip(1).flatten().filter(|k| k.kind != Kind::Gap).map(|k| k.code).collect()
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
        let codes: Vec<u16> = super::rows(false, false)[0].iter().map(|k| k.code).collect();
        assert_eq!(codes, expected.iter().map(|k| k.0).collect::<Vec<_>>());
    }

    #[test]
    fn proportional_size_round_trips_and_gives_square_keys() {
        for function_row in [true, false] {
            let h = super::proportional_height(1200.0, function_row);
            assert!((super::proportional_width(h, function_row) - 1200.0).abs() < 1e-3);
            // A main row is exactly one key unit tall.
            let unit = (1200.0 - 2.0 * super::PAD) / super::UNITS;
            let row_h = (h - 2.0 * super::PAD) / (super::rows_weight(function_row));
            assert!((row_h - unit).abs() < 1e-3);
        }
    }

    #[test]
    fn proportional_fit_is_continuous_and_exact_on_the_line() {
        for function_row in [true, false] {
            let h = super::proportional_height(1000.0, function_row);
            assert!((super::proportional_fit(1000.0, h, function_row) - 1000.0).abs() < 1e-3);
            // Sweep a target around the start in all directions: no jumps.
            let mut prev = None;
            for step in 0..=720 {
                let angle = (step as f32).to_radians();
                let r = 150.0;
                let w = super::proportional_fit(1292.0 + r * angle.cos(), 487.0 + r * angle.sin(), function_row);
                if let Some(p) = prev {
                    let d: f32 = w - p;
                    assert!(d.abs() < 5.0, "jump of {d} px at {step} degrees");
                }
                prev = Some(w);
            }
        }
    }

    #[test]
    fn up_arrow_sits_above_down_arrow() {
        let left_edge = |row: &[super::Key], code: u16| -> f32 {
            row.iter().take_while(|k| k.code != code).map(|k| k.width).sum()
        };
        let all = [(false, false), (false, true), (true, false), (true, true)];
        for (iso, altgr) in all {
            let rows = super::rows(iso, altgr);
            assert!((left_edge(&rows[4], 103) - left_edge(&rows[5], 108)).abs() < 1e-4);
        }
    }

    #[test]
    fn rows_are_fifteen_units() {
        let all = [(false, false), (false, true), (true, false), (true, true)];
        for row in all.into_iter().flat_map(|(iso, altgr)| super::rows(iso, altgr)) {
            let total: f32 = row.iter().map(|k| k.width).sum();
            assert!((total - super::UNITS).abs() < 1e-4, "row width {total}");
        }
    }

    #[test]
    fn strip_is_fifteen_units() {
        let total: f32 = super::strip().iter().map(|(_, w)| w).sum();
        assert!((total - super::UNITS).abs() < 1e-4, "strip width {total}");
    }

    #[test]
    fn targets_dont_overlap_and_resize_is_top_right() {
        use super::Target;
        for function_row in [false, true] {
            let (w, h) = (1000.0, super::proportional_height(1000.0, function_row));
            let t = super::targets(w, h, function_row, &super::rows(true, true));
            for (i, (a, _)) in t.iter().enumerate() {
                for (b, _) in &t[i + 1..] {
                    let overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                    assert!(!overlap, "{a:?} overlaps {b:?}");
                }
            }
            let resize = t.iter().find(|(_, t)| *t == Target::Resize).unwrap().0;
            let rightmost = t.iter().map(|(r, _)| r.x + r.w).fold(0.0, f32::max);
            assert!((resize.x + resize.w - rightmost).abs() < 1e-2);
            assert!(t.iter().all(|(r, _)| r.y >= resize.y));
            // Hide doesn't touch Move or the last suggestion.
            let find = |target| t.iter().find(|(_, x)| *x == target).unwrap().0;
            let hide = find(Target::Hide);
            assert!(find(Target::Move).x - (hide.x + hide.w) > 20.0);
            let last = find(Target::Suggestion(super::SUGGESTION_SLOTS - 1));
            assert!(hide.x - (last.x + last.w) > 20.0);
        }
    }

    #[test]
    fn resize_keeps_square_keys_and_limits() {
        let fr = false;
        let (min, max) = ((420.0, 170.0), (3000.0, 600.0));
        let (w, h) = super::resize((1200.0, 470.0), false, fr, min, max);
        assert!((super::proportional_height(w as f32, fr) - h as f32).abs() <= 1.0);
        // Taller than there is room above the bottom edge: capped.
        let (_, h) = super::resize((3000.0, 2000.0), false, fr, min, max);
        assert!(h as f32 <= 600.5);
        // Free: each side on its own, within limits.
        assert_eq!(super::resize((100.0, 5000.0), true, fr, min, max), (420, 600));
    }
}
