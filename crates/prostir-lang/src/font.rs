//! Which characters a font file has a glyph for, read from its `cmap` table.
//!
//! The headset draws its menu with Noto Sans, one glyph per character and no shaping, so
//! a character the font lacks shows as an empty box. The checks of the language files
//! ([`crate::audit`]) refuse such a text before it gets there. This reads only what that
//! needs (TrueType and OpenType files with a Unicode `cmap` of format 4 or 12) and no
//! more, so that the checks need no font library; a test of the headset compares it with
//! the font library the menu draws with.

/// The characters of a font that have a glyph, as sorted, non-touching ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    ranges: Vec<(u32, u32)>,
}

impl Coverage {
    /// The coverage of the font file `bytes`, or why it cannot be read.
    pub fn from_font(bytes: &[u8]) -> Result<Self, String> {
        let table = table(bytes, *b"cmap").ok_or("the font has no cmap table")?;
        let count = usize::from(u16_at(table, 2).ok_or("the cmap table is cut short")?);
        let mut covered = Vec::new();
        let mut read_any = false;
        for i in 0..count {
            let record = 4 + i * 8;
            let (Some(platform), Some(encoding), Some(offset)) = (
                u16_at(table, record),
                u16_at(table, record + 2),
                u32_at(table, record + 4),
            ) else {
                return Err("the cmap table is cut short".to_owned());
            };
            // Unicode: platform 0, or Windows (3) with encoding 1 (BMP) or 10 (all).
            if platform != 0 && !(platform == 3 && matches!(encoding, 1 | 10)) {
                continue;
            }
            let Some(sub) = table.get(offset as usize..) else {
                return Err("a cmap subtable is outside the table".to_owned());
            };
            let before = covered.len();
            match u16_at(sub, 0) {
                Some(4) => format4(sub, &mut covered),
                Some(12) => format12(sub, &mut covered),
                _ => continue,
            }
            read_any |= covered.len() > before;
        }
        if !read_any {
            return Err("no Unicode cmap subtable of format 4 or 12 with any character".to_owned());
        }
        Ok(Self::from_chars(covered))
    }

    /// The coverage of exactly the code points `chars` (for a test with a small font).
    pub fn from_chars(chars: impl IntoIterator<Item = u32>) -> Self {
        let mut points: Vec<u32> = chars.into_iter().collect();
        points.sort_unstable();
        points.dedup();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for p in points {
            match ranges.last_mut() {
                Some((_, end)) if *end + 1 == p => *end = p,
                _ => ranges.push((p, p)),
            }
        }
        Self { ranges }
    }

    /// Whether the font has a glyph for `c`.
    pub fn covers(&self, c: char) -> bool {
        let c = u32::from(c);
        let after = self.ranges.partition_point(|&(_, end)| end < c);
        self.ranges.get(after).is_some_and(|&(start, _)| start <= c)
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let b = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The bytes of the table `tag` of an sfnt font file, from its start to its end.
fn table(font: &[u8], tag: [u8; 4]) -> Option<&[u8]> {
    let count = usize::from(u16_at(font, 4)?);
    for i in 0..count {
        let record = font.get(12 + i * 16..12 + i * 16 + 16)?;
        if record[..4] == tag {
            let offset = u32::from_be_bytes([record[8], record[9], record[10], record[11]]);
            let length = u32::from_be_bytes([record[12], record[13], record[14], record[15]]);
            let start = offset as usize;
            return font.get(start..start.checked_add(length as usize)?);
        }
    }
    None
}

/// Format 4 (segments of the Basic Multilingual Plane): pushes each code point whose
/// glyph is not 0, the missing glyph.
fn format4(sub: &[u8], out: &mut Vec<u32>) {
    let Some(segments) = u16_at(sub, 6).map(|n| usize::from(n) / 2) else {
        return;
    };
    let ends = 14;
    let starts = ends + segments * 2 + 2;
    let deltas = starts + segments * 2;
    let offsets = deltas + segments * 2;
    for s in 0..segments {
        let (Some(end), Some(start), Some(delta), Some(range)) = (
            u16_at(sub, ends + s * 2),
            u16_at(sub, starts + s * 2),
            u16_at(sub, deltas + s * 2),
            u16_at(sub, offsets + s * 2),
        ) else {
            return;
        };
        if start > end {
            continue;
        }
        for c in start..=end {
            // 0xFFFF ends the table, with no glyph of its own.
            if c == 0xFFFF {
                continue;
            }
            let glyph = if range == 0 {
                c.wrapping_add(delta)
            } else {
                // The offset counts from the offset's own place, in bytes.
                let at = offsets + s * 2 + usize::from(range) + usize::from(c - start) * 2;
                match u16_at(sub, at) {
                    Some(0) | None => 0,
                    Some(g) => g.wrapping_add(delta),
                }
            };
            if glyph != 0 {
                out.push(u32::from(c));
            }
        }
    }
}

/// Format 12 (groups of consecutive code points of the whole of Unicode): pushes each
/// code point whose glyph is not 0.
fn format12(sub: &[u8], out: &mut Vec<u32>) {
    let Some(groups) = u32_at(sub, 12) else {
        return;
    };
    for g in 0..groups as usize {
        let at = 16 + g * 12;
        let (Some(start), Some(end), Some(glyph)) =
            (u32_at(sub, at), u32_at(sub, at + 4), u32_at(sub, at + 8))
        else {
            return;
        };
        // Past the last code point, or a group that cannot be one.
        if start > end || end > 0x10_FFFF {
            continue;
        }
        for c in start..=end {
            if glyph.saturating_add(c - start) != 0 {
                out.push(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font file with a `cmap` table of the one subtable `sub` (platform 3, encoding 1).
    fn font_with(sub: &[u8]) -> Vec<u8> {
        let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
        cmap.extend_from_slice(sub);
        let mut font = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        font.extend_from_slice(b"cmap");
        font.extend_from_slice(&[0; 4]);
        font.extend_from_slice(&28u32.to_be_bytes());
        font.extend_from_slice(&(cmap.len() as u32).to_be_bytes());
        font.extend_from_slice(&cmap);
        font
    }

    /// Format 4 with two segments: `A` to `C` by an offset of the glyph numbers, and the
    /// closing one.
    fn format4_a_to_c() -> Vec<u8> {
        let mut sub = vec![0, 4, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0];
        for end in [0x43u16, 0xFFFF] {
            sub.extend_from_slice(&end.to_be_bytes());
        }
        sub.extend_from_slice(&[0, 0]);
        for start in [0x41u16, 0xFFFF] {
            sub.extend_from_slice(&start.to_be_bytes());
        }
        // `A` is glyph 1: 0x41 + delta = 1 (mod 65536).
        for delta in [0xFFC0u16, 1] {
            sub.extend_from_slice(&delta.to_be_bytes());
        }
        sub.extend_from_slice(&[0; 4]);
        let len = sub.len() as u16;
        sub[2..4].copy_from_slice(&len.to_be_bytes());
        sub
    }

    #[test]
    fn a_format_4_font_covers_its_segment_only() {
        let cov = Coverage::from_font(&font_with(&format4_a_to_c())).unwrap();
        assert!(cov.covers('A') && cov.covers('B') && cov.covers('C'));
        assert!(!cov.covers('D') && !cov.covers('@') && !cov.covers('ا'));
    }

    #[test]
    fn a_format_12_font_covers_its_groups() {
        let mut sub = vec![0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
        // Cyrillic А to Я from glyph 10, and one character of the astral planes.
        for (start, end, glyph) in [(0x410u32, 0x42F, 10), (0x1F600, 0x1F600, 99)] {
            for n in [start, end, glyph] {
                sub.extend_from_slice(&n.to_be_bytes());
            }
        }
        let cov = Coverage::from_font(&font_with(&sub)).unwrap();
        assert!(cov.covers('А') && cov.covers('Я') && cov.covers('\u{1F600}'));
        assert!(!cov.covers('A') && !cov.covers('\u{1F601}'));
    }

    #[test]
    fn a_font_that_is_not_one_is_an_error_and_never_a_panic() {
        assert!(Coverage::from_font(b"").is_err());
        assert!(Coverage::from_font(b"not a font at all, just text").is_err());
        let font = font_with(&format4_a_to_c());
        for cut in 0..font.len() {
            // Any prefix of a font: an error or a coverage, no panic.
            let _ = Coverage::from_font(&font[..cut]);
        }
    }

    #[test]
    fn ranges_are_joined_and_looked_up() {
        let cov = Coverage::from_chars([5, 1, 2, 3, 9, 3]);
        assert_eq!(cov.ranges, [(1, 3), (5, 5), (9, 9)]);
        assert!(cov.covers('\u{2}') && !cov.covers('\u{4}') && cov.covers('\u{9}'));
        assert!(!cov.covers('\u{a}') && !cov.covers('\u{0}'));
    }
}
