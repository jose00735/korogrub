//! GRUB's bitmap fonts (.pf2).
use crate::paint::{Color, Screen};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Font {
    pub name: String,
    size: i32,
    bold: bool,
    pub ascent: i32,
    pub descent: i32,
    pub max_height: i32,
    data: Vec<u8>,
    index: HashMap<u32, usize>,
}
struct Glyph<'a> {
    w: i32,
    h: i32,
    x: i32,
    y: i32,
    advance: i32,
    bits: &'a [u8],
}

fn be16(d: &[u8], at: usize) -> Option<i32> {
    Some(i16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?) as i32)
}
fn be32(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Font {
    pub fn read(data: Vec<u8>) -> Option<Font> {
        if data.get(..4)? != b"FILE" || data.get(8..12)? != b"PFF2" {
            return None;
        }
        let mut f = Font::default();
        let mut at = 12;
        while let (Some(name), Some(len)) = (data.get(at..at + 4), be32(&data, at + 4)) {
            if name == b"DATA" {
                break;
            }
            let body = data.get(at + 8..at + 8 + len)?;
            let text = || String::from_utf8_lossy(body).trim_end_matches('\0').to_string();
            match name {
                b"NAME" => f.name = text(),
                b"WEIG" => f.bold = text() == "bold",
                b"PTSZ" => f.size = be16(body, 0)?,
                b"MAXH" => f.max_height = be16(body, 0)?,
                b"ASCE" => f.ascent = be16(body, 0)?,
                b"DESC" => f.descent = be16(body, 0)?,
                b"CHIX" => f.index = body.as_chunks::<9>().0.iter().map(|e| (u32::from_be_bytes([e[0], e[1], e[2], e[3]]), u32::from_be_bytes([e[5], e[6], e[7], e[8]]) as usize)).collect(),
                _ => {}
            }
            at += 8 + len;
        }
        f.data = data;
        (!f.index.is_empty()).then_some(f)
    }
    fn glyph(&self, c: u32) -> Option<Glyph<'_>> {
        let at = *self.index.get(&c)?;
        let v = |n: usize| be16(&self.data, at + n * 2);
        let (w, h) = (v(0)?, v(1)?);
        Some(Glyph { w, h, x: v(2)?, y: v(3)?, advance: v(4)?, bits: self.data.get(at + 10..at + 10 + ((w * h) as usize).div_ceil(8))? })
    }
}

/// The fonts GRUB has loaded, first to last. There is always at least its own.
#[derive(Clone, Default)]
pub struct Fonts(pub Vec<Arc<Font>>);
impl Fonts {
    /// As GRUB looks: an unknown name gives the font that was loaded last.
    pub fn get(&self, name: &str) -> Arc<Font> {
        self.0.iter().rfind(|f| f.name == name).or(self.0.last()).cloned().unwrap_or_default()
    }
    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|f| f.name == name)
    }
    fn glyph<'a>(&'a self, font: &'a Font, c: char) -> Glyph<'a> {
        let c = c as u32;
        font.glyph(c).or_else(|| {
            let far = |f: &Font| (f.ascent - font.ascent).abs() * 8 + (f.size - font.size).abs() + if f.bold != font.bold { 5 } else { 0 };
            self.0.iter().rev().filter_map(|f| Some((far(f), f.glyph(c)?))).min_by_key(|g| g.0).map(|g| g.1)
        }).unwrap_or(Glyph { w: 8, h: 16, x: 0, y: -3, advance: 8, bits: &UNKNOWN })
    }
    pub fn width(&self, font: &Font, text: &str) -> i32 {
        text.chars().map(|c| self.glyph(font, c).advance).sum()
    }
    pub fn draw(&self, s: &mut Screen, font: &Font, text: &str, color: Color, mut x: i32, base: i32) {
        for c in text.chars() {
            let g = self.glyph(font, c);
            let top = base - g.y - g.h;
            for n in 0..(g.w * g.h) as usize {
                if g.bits[n / 8] & (128 >> (n % 8)) != 0 {
                    s.dot(color, x + g.x + n as i32 % g.w, top + n as i32 / g.w);
                }
            }
            x += g.advance;
        }
    }
}
static UNKNOWN: [u8; 16] = [0x7c, 0x82, 0xba, 0xaa, 0xaa, 0x8a, 0x9a, 0x92, 0x92, 0x92, 0x92, 0x82, 0x92, 0x82, 0x7c, 0];
