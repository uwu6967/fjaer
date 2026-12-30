//! A very small software canvas: just enough to draw the mini player without a graphics library.
//! Colours are `0xRRGGBB`. Edges are smoothed, because the icons are tiny.

pub struct Canvas<'a> {
    width: i32,
    pixels: &'a mut [u32],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl<'a> Canvas<'a> {
    /// `pixels` holds whole rows from the top, each `width` pixels long.
    pub fn new(width: usize, pixels: &'a mut [u32]) -> Self {
        assert!(width > 0 && pixels.len().is_multiple_of(width));
        Canvas { width: width as i32, pixels }
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    fn blend(&mut self, x: i32, y: i32, color: u32, amount: f32) {
        if x < 0 || x >= self.width || y < 0 {
            return;
        }
        if let Some(pixel) = self.pixels.get_mut((y * self.width + x) as usize) {
            *pixel = mix(*pixel, color, amount);
        }
    }

    pub fn rounded_box(&mut self, area: Box2, radius: f32, color: u32, opacity: f32) {
        each_pixel(area, |x, y| {
            self.blend(x, y, color, opacity * inside_rounded(area, radius, x, y));
        });
    }

    /// Fills a shape given by its corners.
    pub fn shape(&mut self, corners: &[(f32, f32)], color: u32) {
        const FINE: i32 = 4; // each pixel is sampled 4 x 4 times
        each_pixel(bounds(corners), |x, y| {
            let mut hits = 0;
            for sub in 0..FINE * FINE {
                let px = x as f32 + ((sub % FINE) as f32 + 0.5) / FINE as f32;
                let py = y as f32 + ((sub / FINE) as f32 + 0.5) / FINE as f32;
                hits += i32::from(is_inside(corners, px, py));
            }
            self.blend(x, y, color, hits as f32 / (FINE * FINE) as f32);
        });
    }

    /// Draws a square picture of `0xAARRGGBB` pixels with rounded corners, one pixel to one pixel.
    pub fn picture(&mut self, x: i32, y: i32, size: usize, radius: f32, picture: &[u32]) {
        let area = Box2 { x: x as f32, y: y as f32, w: size as f32, h: size as f32 };
        for (i, &pixel) in picture.iter().take(size * size).enumerate() {
            let (px, py) = (x + (i % size) as i32, y + (i / size) as i32);
            let opacity = (pixel >> 24) as f32 / 255.0;
            self.blend(px, py, pixel & 0xff_ffff, opacity * inside_rounded(area, radius, px, py));
        }
    }
}

pub fn mix(under: u32, over: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |shift: u32| {
        let (a, b) = ((under >> shift & 255) as f32, (over >> shift & 255) as f32);
        ((a + (b - a) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn each_pixel(area: Box2, mut visit: impl FnMut(i32, i32)) {
    for y in area.y.floor() as i32..(area.y + area.h).ceil() as i32 {
        for x in area.x.floor() as i32..(area.x + area.w).ceil() as i32 {
            visit(x, y);
        }
    }
}

fn bounds(corners: &[(f32, f32)]) -> Box2 {
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in corners {
        (left, right) = (left.min(x), right.max(x));
        (top, bottom) = (top.min(y), bottom.max(y));
    }
    Box2 { x: left, y: top, w: right - left, h: bottom - top }
}

/// How much of the pixel lies inside the rounded box, from 0 to 1.
fn inside_rounded(area: Box2, radius: f32, x: i32, y: i32) -> f32 {
    let (half_w, half_h) = (area.w / 2.0, area.h / 2.0);
    let radius = radius.min(half_w).min(half_h);
    let dx = (x as f32 + 0.5 - area.x - half_w).abs() - (half_w - radius);
    let dy = (y as f32 + 0.5 - area.y - half_h).abs() - (half_h - radius);
    let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

fn is_inside(corners: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut previous = corners[corners.len() - 1];
    for &corner in corners {
        let ((x1, y1), (x2, y2)) = (previous, corner);
        if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
        previous = corner;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: u32 = 0x101010;
    const PAPER: u32 = 0xf0f0f0;

    fn paint(draw: impl FnOnce(&mut Canvas)) -> Vec<u32> {
        let mut pixels = vec![0; 16 * 16];
        let mut canvas = Canvas::new(16, &mut pixels);
        canvas.clear(PAPER);
        draw(&mut canvas);
        pixels
    }

    #[test]
    fn mixes_colours() {
        assert_eq!(mix(0x000000, 0xffffff, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xffffff, 1.0), 0xffffff);
        assert_eq!(mix(0x204060, 0x406080, 0.5), 0x305070);
        assert_eq!(mix(0x000000, 0xffffff, 9.0), 0xffffff);
    }

    #[test]
    fn fills_a_box_and_rounds_its_corners() {
        let pixels = paint(|c| c.rounded_box(Box2 { x: 2.0, y: 2.0, w: 12.0, h: 12.0 }, 5.0, INK, 1.0));
        assert_eq!(pixels[8 * 16 + 8], INK);
        assert_eq!(pixels[8 * 16 + 2], INK);
        assert_eq!(pixels[2 * 16 + 2], PAPER);
        assert_eq!(pixels[0], PAPER);
    }

    #[test]
    fn fills_a_triangle() {
        let pixels = paint(|c| c.shape(&[(4.0, 2.0), (12.0, 8.0), (4.0, 14.0)], INK));
        assert_eq!(pixels[8 * 16 + 6], INK);
        assert_eq!(pixels[8 * 16 + 13], PAPER);
        assert_eq!(pixels[3 * 16 + 11], PAPER);
    }

    #[test]
    fn never_draws_outside() {
        let picture = vec![0xff10_1010; 40 * 40];
        let pixels = paint(|c| {
            c.picture(-10, -10, 40, 4.0, &picture);
            c.shape(&[(-50.0, -50.0), (90.0, -20.0), (40.0, 90.0)], INK);
            c.rounded_box(Box2 { x: -5.0, y: 12.0, w: 90.0, h: 90.0 }, 3.0, INK, 1.0);
        });
        assert_eq!(pixels.len(), 16 * 16);
        assert_eq!(pixels[8 * 16 + 8], INK);
    }

    #[test]
    fn see_through_pixels_show_the_background() {
        let pixels = paint(|c| c.picture(0, 0, 16, 0.0, &[0x00ff_0000; 16 * 16]));
        assert!(pixels.iter().all(|&p| p == PAPER));
    }
}
