//! What the mini player looks like: sizes, colours, icons, and which part is under the pointer.
//! All measures are in units of 1/96 inch and get multiplied by the screen's scale.

use crate::bridge::{Art, Track};
use crate::canvas::{Box2, Canvas, mix};

pub const WIDTH: f32 = 372.0;
pub const HEIGHT: f32 = 72.0;
const COVER: Box2 = Box2 { x: 8.0, y: 8.0, w: 56.0, h: 56.0 };

pub const TITLE: Box2 = Box2 { x: 76.0, y: 9.0, w: 168.0, h: 20.0 };
pub const ARTIST: Box2 = Box2 { x: 76.0, y: 28.0, w: 168.0, h: 18.0 };
pub const SOURCE: Box2 = Box2 { x: 92.0, y: 46.0, w: 100.0, h: 16.0 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Cover,
    Names,
    Previous,
    Toggle,
    Next,
    Close,
}

pub const PARTS: [Part; 6] = [Part::Close, Part::Previous, Part::Toggle, Part::Next, Part::Cover, Part::Names];

impl Part {
    pub fn area(self) -> Box2 {
        match self {
            Part::Cover => COVER,
            Part::Names => Box2 { x: 72.0, y: 8.0, w: 176.0, h: 56.0 },
            Part::Previous => Box2 { x: 252.0, y: 20.0, w: 32.0, h: 32.0 },
            Part::Toggle => Box2 { x: 286.0, y: 18.0, w: 36.0, h: 36.0 },
            Part::Next => Box2 { x: 324.0, y: 20.0, w: 32.0, h: 32.0 },
            Part::Close => Box2 { x: 354.0, y: 3.0, w: 15.0, h: 15.0 },
        }
    }

    pub fn works(self, track: &Track) -> bool {
        match self {
            Part::Previous => track.can_previous,
            Part::Next => track.can_next,
            _ => true,
        }
    }

    /// The words shown when the pointer rests on it.
    pub fn tip(self, track: &Track) -> String {
        match self {
            Part::Cover => "Open Fjær".into(),
            Part::Names => track.line().unwrap_or_default(),
            Part::Previous => "Previous".into(),
            Part::Toggle => if track.playing { "Pause" } else { "Play" }.into(),
            Part::Next => "Next".into(),
            Part::Close => "Hide the mini player. To bring it back, right-click the feather next to the clock.".into(),
        }
    }
}

/// The part under a point, or `None` for the background, which moves the window.
pub fn part_at(x: f32, y: f32) -> Option<Part> {
    PARTS.into_iter().find(|part| {
        let area = part.area();
        x >= area.x && x < area.x + area.w && y >= area.y && y < area.y + area.h
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub back: u32,
    pub edge: u32,
    pub text: u32,
    pub quiet: u32,
    pub accent: u32,
    pub on_accent: u32,
}

/// Slate and down feathers, with the peach of an eider's breast.
pub const DARK: Palette =
    Palette { back: 0x1b1d22, edge: 0x363a42, text: 0xf4f1ea, quiet: 0xaba69c, accent: 0xf2a07b, on_accent: 0x1b1d22 };
pub const LIGHT: Palette =
    Palette { back: 0xfaf7f1, edge: 0xd9d3c7, text: 0x1b1d22, quiet: 0x67625a, accent: 0xe58a61, on_accent: 0x1b1d22 };

/// The part the pointer is on, and whether the button is held down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pointer {
    pub on: Option<Part>,
    pub down: bool,
}

pub struct Scene<'a> {
    pub scale: f32,
    pub palette: Palette,
    pub track: &'a Track,
    pub art: Option<&'a Art>,
    pub pointer: Pointer,
}

/// Draws everything except the words and the picture used when there is no cover.
pub fn draw(canvas: &mut Canvas, scene: &Scene) {
    let Scene { scale, palette, track, pointer, .. } = *scene;
    let whole = Box2 { x: 0.0, y: 0.0, w: WIDTH, h: HEIGHT };
    canvas.clear(palette.edge);
    canvas.rounded_box(scaled(inset(whole, 1.0 / scale), scale), 0.0, palette.back, 1.0);

    if let Some(art) = scene.art {
        let at = |v: f32| (v * scale).round() as i32;
        canvas.picture(at(COVER.x), at(COVER.y), art.size, 4.0 * scale, &art.pixels);
    }
    barbs(canvas, scale, if track.playing { palette.accent } else { palette.quiet }, track.playing);

    for part in [Part::Previous, Part::Toggle, Part::Next, Part::Close] {
        let area = part.area();
        let works = part.works(track);
        let touched = works && pointer.on == Some(part);
        let round = area.w / 2.0 * scale;
        let ink = if part == Part::Toggle {
            let wash = if !touched {
                0.0
            } else if pointer.down {
                0.18
            } else {
                0.1
            };
            canvas.rounded_box(scaled(area, scale), round, mix(palette.accent, palette.text, wash), 1.0);
            palette.on_accent
        } else {
            if touched {
                canvas.rounded_box(scaled(area, scale), round, palette.text, if pointer.down { 0.18 } else { 0.1 });
            }
            if !works {
                mix(palette.back, palette.quiet, 0.45)
            } else if part == Part::Close && !touched {
                palette.quiet
            } else {
                palette.text
            }
        };
        icon(canvas, part, track.playing, scale, ink);
    }
}

/// Three slanted barbs, like the vane of a feather: raised while music plays, folded when paused.
fn barbs(canvas: &mut Canvas, scale: f32, color: u32, raised: bool) {
    let heights = if raised { [5.0, 10.0, 7.5] } else { [2.5, 2.5, 2.5] };
    for (i, height) in heights.into_iter().enumerate() {
        let (x, foot, lean) = (76.0 + 4.0 * i as f32, 59.0, height * 0.3);
        shape(
            canvas,
            scale,
            (0.0, 0.0),
            &[(x, foot), (x + lean, foot - height), (x + lean + 2.4, foot - height), (x + 2.4, foot)],
            color,
        );
    }
}

fn icon(canvas: &mut Canvas, part: Part, playing: bool, scale: f32, ink: u32) {
    let area = part.area();
    let middle = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    let mut draw = |corners: &[(f32, f32)]| shape(canvas, scale, middle, corners, ink);
    match part {
        Part::Toggle if playing => {
            draw(&[(-5.0, -6.5), (-1.5, -6.5), (-1.5, 6.5), (-5.0, 6.5)]);
            draw(&[(1.5, -6.5), (5.0, -6.5), (5.0, 6.5), (1.5, 6.5)]);
        }
        Part::Toggle => draw(&[(-4.0, -7.0), (7.5, 0.0), (-4.0, 7.0)]),
        Part::Next => {
            draw(&[(-6.0, -5.5), (3.0, 0.0), (-6.0, 5.5)]);
            draw(&[(3.6, -5.5), (5.8, -5.5), (5.8, 5.5), (3.6, 5.5)]);
        }
        Part::Previous => {
            draw(&[(6.0, -5.5), (-3.0, 0.0), (6.0, 5.5)]);
            draw(&[(-3.6, -5.5), (-5.8, -5.5), (-5.8, 5.5), (-3.6, 5.5)]);
        }
        Part::Close => {
            let (long, thin) = (3.4, 0.55);
            for side in [1.0, -1.0] {
                draw(&[
                    ((-long - thin) * side, -long + thin),
                    ((-long + thin) * side, -long - thin),
                    ((long + thin) * side, long - thin),
                    ((long - thin) * side, long + thin),
                ]);
            }
        }
        Part::Cover | Part::Names => {}
    }
}

fn shape(canvas: &mut Canvas, scale: f32, (x, y): (f32, f32), corners: &[(f32, f32)], color: u32) {
    let corners: Vec<_> = corners.iter().map(|(cx, cy)| ((x + cx) * scale, (y + cy) * scale)).collect();
    canvas.shape(&corners, color);
}

pub fn scaled(area: Box2, scale: f32) -> Box2 {
    Box2 { x: area.x * scale, y: area.y * scale, w: area.w * scale, h: area.h * scale }
}

fn inset(area: Box2, by: f32) -> Box2 {
    Box2 { x: area.x + by, y: area.y + by, w: area.w - 2.0 * by, h: area.h - 2.0 * by }
}

/// How large the cover should be, in screen pixels.
pub fn cover_pixels(scale: f32) -> usize {
    (COVER.w * scale).round() as usize
}

/// The cover's place, in screen pixels: left, top, size.
pub fn cover_place(scale: f32) -> (i32, i32, i32) {
    ((COVER.x * scale).round() as i32, (COVER.y * scale).round() as i32, cover_pixels(scale) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Track {
        Track {
            title: "Slow Tide".into(),
            artist: "The Paper Boats".into(),
            playing: true,
            can_next: true,
            ..Track::default()
        }
    }

    #[test]
    fn finds_the_part_under_the_pointer() {
        for part in PARTS {
            let area = part.area();
            assert_eq!(part_at(area.x + area.w / 2.0, area.y + area.h / 2.0), Some(part));
            assert!(area.x >= 0.0 && area.x + area.w <= WIDTH && area.y >= 0.0 && area.y + area.h <= HEIGHT);
        }
        assert_eq!(part_at(2.0, 2.0), None);
        assert_eq!(part_at(-5.0, 900.0), None);
    }

    #[test]
    fn parts_do_not_overlap() {
        for (i, a) in PARTS.iter().enumerate() {
            for b in &PARTS[i + 1..] {
                let (a, b) = (a.area(), b.area());
                assert!(a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y);
            }
        }
    }

    #[test]
    fn text_is_easy_to_read() {
        let light = |color: u32| {
            let channel = |shift: u32| {
                let c = f64::from(color >> shift & 255) / 255.0;
                if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        };
        let contrast = |a: u32, b: u32| {
            let (a, b) = (light(a), light(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for p in [DARK, LIGHT] {
            assert!(contrast(p.text, p.back) > 7.0);
            assert!(contrast(p.quiet, p.back) > 4.5);
            assert!(contrast(p.on_accent, p.accent) > 4.5);
        }
    }

    #[test]
    fn draws_at_every_common_scale() {
        let track = song();
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let (w, h) = ((WIDTH * scale) as usize, (HEIGHT * scale) as usize);
            let size = cover_pixels(scale);
            let art = Art { size, pixels: vec![0xff33_6699; size * size] };
            let mut pixels = vec![0; w * h];
            let scene = Scene { scale, palette: DARK, track: &track, art: Some(&art), pointer: Pointer::default() };
            draw(&mut Canvas::new(w, &mut pixels), &scene);
            let at = |x: f32, y: f32| pixels[(y * scale) as usize * w + (x * scale) as usize];
            assert_eq!(at(0.0, 0.0), DARK.edge);
            assert_eq!(at(36.0, 36.0), 0x336699);
            assert_eq!(at(291.0, 40.0), DARK.accent);
            assert_eq!(at(204.0, 66.0), DARK.back);
        }
    }

    #[test]
    fn says_what_each_button_does() {
        let mut track = song();
        assert_eq!(Part::Toggle.tip(&track), "Pause");
        track.playing = false;
        assert_eq!(Part::Toggle.tip(&track), "Play");
        assert_eq!(Part::Names.tip(&track), "Slow Tide · The Paper Boats");
        assert!(Part::Next.works(&track) && !Part::Previous.works(&track));
    }
}
