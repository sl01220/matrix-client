//! Key codes to characters. The CardputerZero's keyboard sends its blue symbols as codes that mean
//! something else on a PC keyboard (its * is a PC's full stop), listed in a keymap file.
use crate::ui::Key;

const SYMBOLS: [(u16, char); 32] = [(26, '!'), (27, '@'), (39, '#'), (40, '$'), (41, '%'), (43, '^'), (51, '&'), (52, '*'), (53, '('), (94, ')'), (55, '~'), (69, '`'), (70, '_'), (71, '-'), (72, '+'), (73, '='),
    (74, '['), (75, ']'), (76, '{'), (77, '}'), (79, ';'), (80, ':'), (81, '\''), (82, '"'), (83, '<'), (85, '>'), (86, '\\'), (89, '|'), (90, ','), (91, '.'), (92, '/'), (93, '?')];
const NAMES: [(&str, char); 32] = [("exclam", '!'), ("at", '@'), ("numbersign", '#'), ("dollar", '$'), ("percent", '%'), ("asciicircum", '^'), ("ampersand", '&'), ("asterisk", '*'), ("parenleft", '('), ("parenright", ')'),
    ("asciitilde", '~'), ("grave", '`'), ("underscore", '_'), ("minus", '-'), ("plus", '+'), ("equal", '='), ("bracketleft", '['), ("bracketright", ']'), ("braceleft", '{'), ("braceright", '}'), ("semicolon", ';'), ("colon", ':'),
    ("apostrophe", '\''), ("quotedbl", '"'), ("less", '<'), ("greater", '>'), ("backslash", '\\'), ("bar", '|'), ("comma", ','), ("period", '.'), ("slash", '/'), ("question", '?')];

#[derive(Default)]
pub struct Keys { own: Vec<(u16, char)>, shift: bool, caps: bool }
impl Keys {
    /// `own`: this is the CardputerZero's keyboard. `file`: the text of its keymap, if there is one.
    pub fn new(own: bool, file: Option<&str>) -> Keys {
        let mut map = vec![];
        for l in file.unwrap_or("").lines() {
            let w: Vec<&str> = l.split('#').next().unwrap_or("").split_whitespace().collect();
            if let ["keycode", c, "=", n, ..] = w[..] && let (Ok(c), Some(s)) = (c.parse(), NAMES.iter().find(|x| x.0 == n)) { map.push((c, s.1)); }
        }
        if map.is_empty() && own { map = SYMBOLS.to_vec(); }
        Keys { own: map, ..Default::default() }
    }
    /// `val`: 1 pressed, 2 held, 0 let go.
    pub fn press(&mut self, code: u16, val: i32) -> Option<Key> {
        match code {
            42 | 54 => { self.shift = val != 0; return None; }
            58 => { if val == 1 { self.caps = !self.caps; } return None; }
            _ => {}
        }
        if val == 0 { return None; }
        let k = match code {
            1 => Key::Esc, 14 | 111 => Key::Back, 15 => Key::Tab, 28 | 96 => Key::Enter, 57 => Key::Char(' '),
            103 => Key::Up, 108 => Key::Down, 105 => Key::Left, 106 => Key::Right,
            c => if let Some(x) = self.own.iter().find(|x| x.0 == c) { Key::Char(x.1) } else {
                const ROWS: [(u16, &str, &str); 4] = [(2, "1234567890-=", "!@#$%^&*()_+"), (16, "qwertyuiop[]", "QWERTYUIOP{}"), (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"), (43, "\\zxcvbnm,./", "|ZXCVBNM<>?")];
                let (a, lo, up) = ROWS.iter().find(|r| c >= r.0 && ((c - r.0) as usize) < r.1.len())?;
                let i = (c - a) as usize;
                let l = lo.as_bytes()[i] as char;
                Key::Char(if self.shift != (self.caps && l.is_ascii_lowercase()) { up.as_bytes()[i] as char } else { l })
            },
        };
        (val == 1 || !matches!(k, Key::Enter | Key::Esc | Key::Tab)).then_some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_character_can_be_typed() {
        let mut k = Keys::new(true, None);
        let mut got = std::collections::BTreeSet::new();
        for shift in [0, 1] { k.press(42, shift); for c in (0..128).filter(|c| ![42, 54, 58].contains(c)) { if let Some(Key::Char(x)) = k.press(c, 1) { got.insert(x); } } }
        for c in ' '..='~' { assert!(got.contains(&c), "{c:?} can't be typed"); }
        k.press(42, 0);
        assert!(matches!(k.press(52, 1), Some(Key::Char('*'))));
    }
    #[test]
    fn the_file_wins_and_a_pc_keyboard_stays_one() {
        let mut k = Keys::new(true, Some("# map\nkeycode 52 = question   # 0xbe -> ?\n"));
        assert!(matches!(k.press(52, 1), Some(Key::Char('?'))));
        let mut k = Keys::new(false, None);
        assert!(matches!(k.press(52, 1), Some(Key::Char('.'))));
        k.press(58, 1);
        assert!(matches!((k.press(30, 1), k.press(2, 1)), (Some(Key::Char('A')), Some(Key::Char('1')))));
    }
}
