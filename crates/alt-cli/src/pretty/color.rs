//! `%C(...)`: the escape sequence a colour is set by, as git reads the
//! words of one.

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy)]
enum Color {
    Unspecified,
    Normal,
    /// one of the eight colours, or 60 more for a bright one
    Ansi(u8),
    Indexed(u8),
    Rgb(u8, u8, u8),
    Default,
}

const NAMES: [&[u8]; 8] = [
    b"black", b"red", b"green", b"yellow", b"blue", b"magenta", b"cyan", b"white",
];

/// The attributes, each with the number that sets it and the one that
/// takes it back.
const ATTRIBUTES: [(&[u8], u32, u32); 7] = [
    (b"bold", 1, 22),
    (b"dim", 2, 22),
    (b"italic", 3, 23),
    (b"ul", 4, 24),
    (b"blink", 5, 25),
    (b"reverse", 7, 27),
    (b"strike", 9, 29),
];

fn hex(digit: u8) -> Option<u8> {
    (digit as char).to_digit(16).map(|value| value as u8)
}

fn color(word: &[u8]) -> Option<Color> {
    match word {
        b"normal" => return Some(Color::Normal),
        b"default" => return Some(Color::Default),
        [b'#', r1, r2, g1, g2, b1, b2] => {
            let pair = |high: &u8, low: &u8| Some(hex(*high)? << 4 | hex(*low)?);
            return Some(Color::Rgb(pair(r1, r2)?, pair(g1, g2)?, pair(b1, b2)?));
        }
        [b'#', r, g, b] => {
            let twice = |digit: &u8| Some(hex(*digit)? * 17);
            return Some(Color::Rgb(twice(r)?, twice(g)?, twice(b)?));
        }
        _ => {}
    }
    let (bright, name) = match word.strip_prefix(b"bright") {
        Some(name) => (60, name),
        None => (0, word),
    };
    if let Some(at) = NAMES.iter().position(|known| *known == name) {
        return Some(Color::Ansi(at as u8 + bright));
    }
    let number: i64 = std::str::from_utf8(word).ok()?.parse().ok()?;
    match number {
        -1 => Some(Color::Normal),
        0..8 => Some(Color::Ansi(number as u8)),
        8..16 => Some(Color::Ansi(number as u8 - 8 + 60)),
        16..256 => Some(Color::Indexed(number as u8)),
        _ => None,
    }
}

fn attribute(word: &[u8]) -> Option<u32> {
    let (negated, name) = match word.strip_prefix(b"no") {
        Some(name) => (true, name.strip_prefix(b"-").unwrap_or(name)),
        None => (false, word),
    };
    let found = ATTRIBUTES.iter().find(|known| known.0 == name)?;
    Some(if negated { found.2 } else { found.1 })
}

/// The numbers that set `color`, those of a background 10 higher.
fn numbers(color: Color, background: u32) -> Option<String> {
    Some(match color {
        Color::Unspecified | Color::Normal => return None,
        Color::Ansi(value) => format!("{}", u32::from(value) + 30 + background),
        Color::Indexed(value) => format!("{};5;{value}", 38 + background),
        Color::Rgb(r, g, b) => format!("{};2;{r};{g};{b}", 38 + background),
        Color::Default => format!("{}", 39 + background),
    })
}

/// The escape sequence for `spec`: `reset`, a foreground and a
/// background colour and attributes, in words.
pub(super) fn sequence(spec: &[u8]) -> Res<String> {
    let bad = || {
        let spec = String::from_utf8_lossy(spec);
        let said =
            format!("error: invalid color value: {spec}\nfatal: unable to parse --pretty format\n");
        crate::native::said::refused(&said, 128)
    };
    let (mut reset, mut attributes) = (false, 0u32);
    let (mut fg, mut bg) = (Color::Unspecified, Color::Unspecified);
    let mut words = spec.split(|b| super::pad::is_space(*b));
    let mut any = false;
    for word in words.by_ref().filter(|word| !word.is_empty()) {
        any = true;
        if word == b"reset" {
            reset = true;
        } else if let Some(color) = color(word) {
            match (fg, bg) {
                (Color::Unspecified, _) => fg = color,
                (_, Color::Unspecified) => bg = color,
                _ => return Err(bad()),
            }
        } else {
            attributes |= 1 << attribute(word).ok_or_else(bad)?;
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if reset {
        parts.push(String::new());
    }
    parts.extend(
        (0..32)
            .filter(|bit| attributes & 1 << bit != 0)
            .map(|bit| bit.to_string()),
    );
    parts.extend(numbers(fg, 0));
    parts.extend(numbers(bg, 10));
    Ok(match any && !parts.is_empty() {
        true => format!("\x1b[{}m", parts.join(";")),
        false => String::new(),
    })
}

/// Reads the colour placeholder `placeholder` starts with, its `C`
/// included, and adds what it comes to: nothing but for a colour that is
/// `always` shown, since no command of alt colours a log. The bytes
/// read; none where it is no colour.
pub(super) fn placed(out: &mut Vec<u8>, placeholder: &[u8]) -> Res<usize> {
    let rest = &placeholder[1..];
    if rest.first() == Some(&b'(') {
        let Some(end) = rest.iter().position(|b| *b == b')') else {
            return Ok(0);
        };
        if let Some(always) = rest[1..end].strip_prefix(b"always,") {
            out.extend_from_slice(sequence(always)?.as_bytes());
        }
        return Ok(end + 2);
    }
    let basic: [&[u8]; 4] = [b"red", b"green", b"blue", b"reset"];
    let named = basic.iter().find(|name| rest.starts_with(name));
    Ok(named.map_or(0, |name| name.len() + 1))
}

#[cfg(test)]
mod tests {
    use super::sequence;

    #[test]
    fn the_words_of_a_colour_become_its_escape_sequence() {
        let cases = [
            ("bold red", "\x1b[1;31m"),
            ("red bold ul", "\x1b[1;4;31m"),
            ("#ff0000 blue", "\x1b[38;2;255;0;0;44m"),
            ("#f00", "\x1b[38;2;255;0;0m"),
            ("7 reverse", "\x1b[7;37m"),
            ("brightred nobold", "\x1b[22;91m"),
            ("default red", "\x1b[39;41m"),
            ("200", "\x1b[38;5;200m"),
            ("reset", "\x1b[m"),
            ("reset bold", "\x1b[;1m"),
            ("normal", ""),
            ("", ""),
        ];
        for (spec, wanted) in cases {
            assert_eq!(sequence(spec.as_bytes()).unwrap(), wanted, "{spec}");
        }
        assert!(sequence(b"nonsense").is_err());
        assert!(sequence(b"red green blue").is_err());
    }
}
