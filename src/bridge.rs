//! What the player page tells the app, and what the app may ask of it.
//!
//! Messages come out of a web page, so nothing in them is taken on trust: they are length-checked,
//! and anything unexpected is dropped.

/// The script that runs inside the player page.
pub const SCRIPT: &str = include_str!("bridge.js");

const SEP: char = '\u{1f}';
const MAX_TEXT: usize = 200;
const ART_SIZES: std::ops::RangeInclusive<usize> = 16..=256;

/// The song, as far as the page has told us.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
}

impl Track {
    /// "Song · Artist", or `None` while nothing has been picked yet.
    pub fn line(&self) -> Option<String> {
        match (self.title.as_str(), self.artist.as_str()) {
            ("", _) => None,
            (title, "") => Some(title.to_owned()),
            (title, artist) => Some(format!("{title} · {artist}")),
        }
    }
}

/// A square cover as `0xAARRGGBB` pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Art {
    pub size: usize,
    pub pixels: Vec<u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Track(Track),
    Art(Option<Art>),
}

/// What the mini player and the tray menu can ask of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Toggle,
    Previous,
    Next,
    /// Send the song again, with the cover at this many pixels.
    Art(usize),
}

impl Wish {
    pub fn text(self) -> String {
        match self {
            Wish::Toggle => "toggle".into(),
            Wish::Previous => "previous".into(),
            Wish::Next => "next".into(),
            Wish::Art(size) => format!("art{SEP}{size}"),
        }
    }
}

pub fn parse(raw: &str) -> Option<Message> {
    let fields: Vec<&str> = raw.split(SEP).collect();
    match fields[..] {
        ["track", playing, previous, next, title, artist] => Some(Message::Track(Track {
            title: text(title),
            artist: text(artist),
            playing: flag(playing)?,
            can_previous: flag(previous)?,
            can_next: flag(next)?,
        })),
        ["art", _, ""] => Some(Message::Art(None)),
        ["art", size, pixels] => {
            let size = size.parse().ok().filter(|size| ART_SIZES.contains(size))?;
            let bytes = base64(pixels, size * size * 4)?;
            let (pixels, _) = bytes.as_chunks();
            let pixels = pixels.iter().map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b])).collect();
            Some(Message::Art(Some(Art { size, pixels })))
        }
        _ => None,
    }
}

fn flag(field: &str) -> Option<bool> {
    match field {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// Song names end up in window titles, so control and text-direction characters are removed.
fn text(field: &str) -> String {
    let odd = |c: &char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let kept: String = field.chars().filter(|c| !odd(c)).take(MAX_TEXT).collect();
    kept.trim().to_owned()
}

/// Decodes base64 that must come out at exactly `length` bytes.
fn base64(text: &str, length: usize) -> Option<Vec<u8>> {
    if text.len() != length.div_ceil(3) * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(length + 2);
    for group in text.trim_end_matches('=').as_bytes().chunks(4) {
        let mut bits = 0u32;
        for &c in group {
            let value = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            bits = bits << 6 | u32::from(value);
        }
        bits <<= 6 * (4 - group.len());
        out.extend_from_slice(&bits.to_be_bytes()[1..group.len().max(1)]);
    }
    (out.len() == length).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(fields: &[&str]) -> Option<Message> {
        parse(&fields.join("\u{1f}"))
    }

    #[test]
    fn reads_a_track() {
        let Some(Message::Track(track)) = message(&["track", "1", "0", "1", " Slow Tide ", "The Paper Boats"]) else {
            panic!("not a track");
        };
        assert_eq!(track.line().as_deref(), Some("Slow Tide · The Paper Boats"));
        assert!(track.playing && track.can_next && !track.can_previous);
        assert_eq!(Track::default().line(), None);
        assert_eq!(Track { title: "Solo".into(), ..Track::default() }.line().as_deref(), Some("Solo"));
    }

    #[test]
    fn drops_what_it_does_not_know() {
        for odd in [
            &["track", "2", "0", "1", "a", "b"][..],
            &["track", "1", "0", "1", "a"],
            &["track", "1", "0", "1", "a", "b", "c"],
            &["quit"],
            &[""],
            &["art", "0", "AAAA"],
            &["art", "9999", "AAAA"],
            &["art", "-16", "AAAA"],
            &["art", "16", "AAAA"],
        ] {
            assert_eq!(message(odd), None, "{odd:?}");
        }
        assert_eq!(message(&["art", "64", ""]), Some(Message::Art(None)));
    }

    #[test]
    fn tames_song_names() {
        assert_eq!(text("a\u{202e}b\u{7}c\n"), "abc");
        assert_eq!(text(&"ø".repeat(500)).chars().count(), MAX_TEXT);
        assert_eq!(text("夜に駆ける 🌙"), "夜に駆ける 🌙");
    }

    #[test]
    fn decodes_base64_exactly() {
        assert_eq!(base64("Rmrm", 3).as_deref(), Some(&b"Fj\xe6"[..]));
        assert_eq!(base64("Zg==", 1).as_deref(), Some(&b"f"[..]));
        assert_eq!(base64("Zmo=", 2).as_deref(), Some(&b"fj"[..]));
        assert_eq!(base64("Zmo=", 3), None);
        assert_eq!(base64("Zm*=", 2), None);
        assert_eq!(base64("Zmo", 2), None);
        assert_eq!(base64("Z===", 1), None);
    }

    #[test]
    fn reads_cover_pixels() {
        // 16 x 16 pixels of opaque red: the bytes FF 00 00 FF over and over.
        let bytes: Vec<u8> = [0xff, 0, 0, 0xff].repeat(16 * 16);
        let encoded = encode(&bytes);
        let Some(Message::Art(Some(art))) = message(&["art", "16", &encoded]) else {
            panic!("not a cover");
        };
        assert_eq!((art.size, art.pixels.len()), (16, 256));
        assert!(art.pixels.iter().all(|&p| p == 0xffff_0000));
    }

    fn encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for group in bytes.chunks(3) {
            let bits = group.iter().fold(0u32, |bits, &b| bits << 8 | u32::from(b)) << (8 * (3 - group.len()));
            for i in 0..4 {
                let value = (bits >> (18 - 6 * i) & 63) as usize;
                out.push(if i <= group.len() { ALPHABET[value] as char } else { '=' });
            }
        }
        out
    }
}
