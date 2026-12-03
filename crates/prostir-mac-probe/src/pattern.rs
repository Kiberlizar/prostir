//! The test video's picture, drawn by the probe itself (nothing from the screen): a
//! moving pattern with fine detail, so a decoder that plays it has real work to do.
//!
//! - top quarter: eight colour bars scrolling to the left, 8 px a frame;
//! - second quarter: colour gradients sliding along, 2 steps a frame;
//! - bottom left: a grid of 1 px lines every 16 px, moving 1 px a frame down and right;
//! - bottom right: a checkerboard of 1 px squares, with the frame's number over it in
//!   big blocky digits.
//!
//! Pure Rust over BGRA bytes, so it is tested off the Mac too.

/// The colour bars, as red, green, blue.
const BARS: [[u8; 3]; 8] = [
    [255, 255, 255],
    [255, 255, 0],
    [0, 255, 255],
    [0, 255, 0],
    [255, 0, 255],
    [255, 0, 0],
    [0, 0, 255],
    [0, 0, 0],
];

/// Digits 0 to 9 in a 3x5 font, row by row from the top, the high bit first.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_001_001_001,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

/// Digits of the frame counter.
const COUNTER_DIGITS: usize = 3;

/// One pixel of frame `n` of a `w` x `h` picture, as blue, green, red, alpha.
pub fn pixel(x: usize, y: usize, (w, h): (usize, usize), n: u32) -> [u8; 4] {
    let n = n as usize;
    let (half_w, half_h, quarter_h) = (w / 2, h / 2, (h / 4).max(1));
    let [r, g, b] = if y < quarter_h {
        let bar = (w / BARS.len()).max(1);
        BARS[((x + 8 * n) / bar) % BARS.len()]
    } else if y < half_h {
        let across = x * 255 / w.max(1);
        let down = (y - quarter_h) * 255 / quarter_h;
        [
            ((across + 2 * n) % 256) as u8,
            down as u8,
            (255 - across) as u8,
        ]
    } else if x < half_w {
        if (x + 16 - n % 16).is_multiple_of(16) || (y + 16 - n % 16).is_multiple_of(16) {
            [235, 235, 235]
        } else {
            [24, 24, 40]
        }
    } else {
        counter(x - half_w, y - half_h, h, n).unwrap_or_else(|| {
            if (x + y).is_multiple_of(2) {
                [255, 255, 255]
            } else {
                [0, 0, 0]
            }
        })
    };
    [b, g, r, 255]
}

/// The frame counter's pixel at (`x`, `y`) from the corner of the bottom right part,
/// when the counter covers it: white digits on a black box.
fn counter(x: usize, y: usize, h: usize, n: usize) -> Option<[u8; 3]> {
    // One square of the font; 20 px at 1080 lines.
    let s = (h / 54).max(1);
    // The box: a square of margin around the digits, which have a square between them.
    let (box_w, box_h) = ((COUNTER_DIGITS * 4 + 1) * s, 7 * s);
    let (x, y) = (x.checked_sub(s)?, y.checked_sub(s)?);
    if x >= box_w || y >= box_h {
        return None;
    }
    let (col, row) = (x / s, y / s);
    let black = Some([0, 0, 0]);
    if col == 0 || row == 0 || row > 5 || col % 4 == 0 {
        return black;
    }
    let place = (col - 1) / 4;
    let digit = n / 10usize.pow((COUNTER_DIGITS - 1 - place) as u32) % 10;
    let bit = 14 - ((row - 1) * 3 + (col - 1) % 4);
    if (DIGITS[digit] >> bit) & 1 == 1 {
        Some([255, 255, 255])
    } else {
        black
    }
}

/// Draws frame `n` into `frame`: `h` rows of `w` BGRA pixels, `stride` bytes apart.
/// Bytes past a row's pixels are left as they are.
pub fn draw(frame: &mut [u8], stride: usize, size: (usize, usize), n: u32) {
    let (w, h) = size;
    for (y, row) in frame.chunks_mut(stride).take(h).enumerate() {
        let Some(row) = row.get_mut(..w * 4) else {
            return;
        };
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *px = pixel(x, y, size, n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (1920, 1080);

    #[test]
    fn colour_bars_scroll() {
        // White first, then yellow (blue 0, green and red full).
        assert_eq!(pixel(0, 0, SIZE, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(240, 0, SIZE, 0), [0, 255, 255, 255]);
        // 30 frames of 8 px move the bars by one bar.
        assert_eq!(pixel(0, 0, SIZE, 30), [0, 255, 255, 255]);
    }

    #[test]
    fn gradient_slides() {
        assert_eq!(pixel(0, 270, SIZE, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(0, 270, SIZE, 10), [255, 0, 20, 255]);
    }

    #[test]
    fn grid_moves() {
        let line = [235, 235, 235, 255];
        let gap = [40, 24, 24, 255];
        assert_eq!(pixel(16, 545, SIZE, 0), line);
        assert_eq!(pixel(17, 545, SIZE, 0), gap);
        assert_eq!(pixel(17, 545, SIZE, 1), line);
    }

    #[test]
    fn checkerboard_and_counter() {
        // The checkerboard, right of the counter.
        assert_eq!(pixel(1900, 1000, SIZE, 0), [255, 255, 255, 255]);
        assert_eq!(pixel(1901, 1000, SIZE, 0), [0, 0, 0, 255]);
        // Frame 8: "008". The box's margin is black; the first digit, 0, has its top
        // left square lit and its middle dark; the last, 8, has its middle lit.
        let (x0, y0, s) = (960 + 20, 540 + 20, 20);
        let at = |col: usize, row: usize| pixel(x0 + col * s + 5, y0 + row * s + 5, SIZE, 8);
        let (white, black) = ([255, 255, 255, 255], [0, 0, 0, 255]);
        assert_eq!(at(0, 0), black);
        assert_eq!(at(1, 1), white);
        assert_eq!(at(2, 3), black);
        assert_eq!(at(10, 3), white);
        assert_eq!(at(4, 3), black);
    }

    #[test]
    fn draw_keeps_row_padding() {
        let (w, h, stride) = (8, 4, 40);
        let mut frame = vec![7u8; stride * h];
        draw(&mut frame, stride, (w, h), 0);
        assert_eq!(&frame[..4], &pixel(0, 0, (w, h), 0));
        assert_eq!(
            &frame[stride * 3 + 4..stride * 3 + 8],
            &pixel(1, 3, (w, h), 0)
        );
        assert!(frame[w * 4..stride].iter().all(|&b| b == 7));
    }
}
