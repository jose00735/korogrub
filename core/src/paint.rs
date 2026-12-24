//! Pictures, and putting them on a screen with the same arithmetic as GRUB.
use std::sync::Arc;

pub type Color = [u8; 4];

#[derive(Clone, Default)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<Color>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Image {
    pub fn new(w: usize, h: usize, c: Color) -> Image {
        Image { w, h, px: vec![c; w * h] }
    }
    pub fn read(data: &[u8]) -> Result<Image, String> {
        let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
        // Room for the largest photos, but a broken file cannot fill the memory.
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(1 << 30);
        r.limits(limits);
        let i = r.decode().map_err(|e| e.to_string())?.into_rgba8();
        Ok(Image { w: i.width() as usize, h: i.height() as usize, px: i.as_raw().as_chunks::<4>().0.to_vec() })
    }
    /// What GRUB makes of a picture file. It knows few formats and says nothing when it gives up;
    /// these rules were found by showing the real one a file of each kind.
    pub fn as_grub(name: &str, data: &[u8]) -> (Option<Image>, Option<&'static str>) {
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let bad = match ext.as_str() {
            "png" => match data.get(24..29) {
                Some(_) if !data.starts_with(b"\x89PNG") => Some("it is not a PNG inside"),
                Some([_, _, _, _, 1]) => Some("it is interlaced"),
                Some([_, 0 | 4, ..]) => Some("it is greyscale"),
                Some([16, ..]) => {
                    // Drawn, but as stripes.
                    return (Image::read(data).ok(), Some("it has 16 bits per colour"));
                }
                Some([1 | 2 | 4, ..]) => Some("it has too few colours"),
                Some([8, 3, ..]) if data.windows(4).take(4096).any(|w| w == b"tRNS") => {
                    // The transparency is ignored.
                    let mut i = Image::read(data).ok();
                    i.iter_mut().for_each(|i| i.px.iter_mut().for_each(|p| p[3] = 255));
                    return (i, Some("its transparency is lost (indexed colours)"));
                }
                Some(_) => None,
                None => Some("it is damaged"),
            },
            "jpg" | "jpeg" => {
                if !data.starts_with(&[0xff, 0xd8]) {
                    Some("it is not a JPEG inside")
                } else {
                    let mut at = 2;
                    let mut kind = 0;
                    while let Some(&[0xff, m, a, b]) = data.get(at..at + 4).and_then(|x| <&[u8; 4]>::try_from(x).ok()) {
                        if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
                            kind = m;
                            break;
                        }
                        at += 2 + (a as usize * 256 + b as usize);
                    }
                    (kind != 0xc0).then_some("it is a progressive JPEG")
                }
            }
            "tga" => None,
            _ => Some("GRUB does not know this kind of file"),
        };
        match bad {
            Some(b) => (None, Some(b)),
            None => match Image::read(data) { Ok(i) => (Some(i), None), Err(_) => (None, Some("it is damaged")) },
        }
    }
    pub fn jpeg(&self) -> Vec<u8> {
        let rgb: Vec<u8> = self.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 93).encode(&rgb, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8).expect("memory does not fail");
        out
    }
    pub fn png(&self, fast: bool) -> Vec<u8> {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        use image::ImageEncoder;
        let solid = self.px.iter().all(|p| p[3] == 255);
        let mut out = Vec::new();
        let kind = if fast { CompressionType::Fast } else { CompressionType::Default };
        let enc = PngEncoder::new_with_quality(&mut out, kind, if fast { FilterType::Up } else { FilterType::Adaptive });
        let r = if solid {
            let rgb: Vec<u8> = self.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            enc.write_image(&rgb, self.w as u32, self.h as u32, image::ExtendedColorType::Rgb8)
        } else {
            enc.write_image(self.px.as_flattened(), self.w as u32, self.h as u32, image::ExtendedColorType::Rgba8)
        };
        r.expect("memory does not fail");
        out
    }
    fn part(&self, x: usize, y: usize, w: usize, h: usize) -> Image {
        Image { w, h, px: (y..y + h).flat_map(|r| &self.px[r * self.w + x..r * self.w + x + w]).copied().collect() }
    }
    /// GRUB's own bilinear scaling, with its rounding.
    pub fn scale(self: &Arc<Image>, w: i32, h: i32) -> Option<Arc<Image>> {
        if w <= 0 || h <= 0 || self.w == 0 || self.h == 0 {
            return None;
        }
        let (dw, dh) = (w as usize, h as usize);
        if (dw, dh) == (self.w, self.h) {
            return Some(self.clone());
        }
        let step = |s: usize, d: usize| -> Vec<(usize, u32)> { (0..d).map(|i| (s << 8) * i / d).map(|f| (f >> 8, (f & 255) as u32)).collect() };
        let (xs, ys) = (step(self.w, dw), step(self.h, dh));
        let mut px = Vec::with_capacity(dw * dh);
        for &(sy, v) in &ys {
            let row = &self.px[sy * self.w..(sy + 1) * self.w];
            if sy + 1 >= self.h {
                px.extend(xs.iter().map(|&(sx, _)| row[sx]));
                continue;
            }
            let below = &self.px[(sy + 1) * self.w..(sy + 2) * self.w];
            px.extend(xs.iter().map(|&(sx, u)| {
                if sx + 1 >= self.w {
                    return row[sx];
                }
                let (a, b, c, d) = (row[sx], row[sx + 1], below[sx], below[sx + 1]);
                std::array::from_fn(|i| {
                    let top = (256 - u) * a[i] as u32 + u * b[i] as u32;
                    let low = (256 - u) * c[i] as u32 + u * d[i] as u32;
                    (((256 - v) * top + v * low) >> 16) as u8
                })
            }));
        }
        Some(Arc::new(Image { w: dw, h: dh, px }))
    }
    /// desktop-image-scale-method. h and v: 0 start, 1 centre, 2 end.
    pub fn fit(self: &Arc<Image>, dw: usize, dh: usize, how: &str, h: usize, v: usize) -> Option<Arc<Image>> {
        let (sw, sh) = (self.w, self.h);
        let tall = sw * dh < dw * sh;
        let align = |full: usize, new: usize, a: usize| (full.saturating_sub(new) * a / 2, new.min(full));
        let (mut s, mut d) = ((0, 0, sw, sh), (0, 0, dw, dh));
        let cut_y = || { let (y, h) = align(sh, sw * dh / dw, v); (0, y, sw, h) };
        let cut_x = || { let (x, w) = align(sw, sh * dw / dh, h); (x, 0, w, sh) };
        let pad_x = || { let (x, w) = align(dw, sw * dh / sh, h); (x, 0, w, dh) };
        let pad_y = || { let (y, h) = align(dh, sh * dw / sw, v); (0, y, dw, h) };
        match (how, tall) {
            ("crop" | "fitwidth", true) => s = cut_y(),
            ("crop" | "fitheight", false) => s = cut_x(),
            ("padding" | "fitheight", true) => d = pad_x(),
            ("padding" | "fitwidth", false) => d = pad_y(),
            _ => return self.scale(dw as i32, dh as i32),
        }
        let src = if s == (0, 0, sw, sh) { self.clone() } else { Arc::new(self.part(s.0, s.1, s.2.max(1), s.3.max(1))) };
        let small = src.scale(d.2 as i32, d.3 as i32)?;
        if d == (0, 0, dw, dh) {
            return Some(small);
        }
        let mut out = Image::new(dw, dh, [0, 0, 0, 0]);
        for y in 0..small.h {
            let at = (d.1 + y) * dw + d.0;
            out.px[at..at + small.w].copy_from_slice(&small.px[y * small.w..(y + 1) * small.w]);
        }
        Some(Arc::new(out))
    }
    /// A smaller copy for the window: every point is the average of what it covers.
    pub fn shrink(&self, w: usize) -> Image {
        if w == 0 || w >= self.w {
            return self.clone();
        }
        let h = (self.h * w / self.w).max(1);
        let edge = |i: usize, s: usize, d: usize| (i * s / d, ((i + 1) * s).div_ceil(d).min(s));
        let cols: Vec<_> = (0..w).map(|x| edge(x, self.w, w)).collect();
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            let (y0, y1) = edge(y, self.h, h);
            for &(x0, x1) in &cols {
                let mut sum = [0u32; 3];
                for r in y0..y1 {
                    for p in &self.px[r * self.w + x0..r * self.w + x1] {
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u32;
                px.push([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
            }
        }
        Image { w, h, px }
    }
}

fn mix(bg: u8, fg: u8, a: u8) -> u8 {
    let s = fg as u32 * a as u32 + bg as u32 * (255 - a) as u32;
    (s / 255) as u8
}
pub fn over(bg: Color, fg: Color) -> Color {
    match fg[3] {
        0 => bg,
        255 => fg,
        a => [mix(bg[0], fg[0], a), mix(bg[1], fg[1], a), mix(bg[2], fg[2], a), 255],
    }
}

/// The screen, with the part of it that may be drawn on.
pub struct Screen {
    pub image: Image,
    pub view: Rect,
}
impl Screen {
    pub fn new(w: usize, h: usize) -> Screen {
        Screen { image: Image::new(w, h, [0, 0, 0, 255]), view: Rect { x: 0, y: 0, w: w as i32, h: h as i32 } }
    }
    /// Draws inside `r`, counted from the current view. Like GRUB, only the screen limits it, not the view around it.
    pub fn inside<T>(&mut self, r: Rect, draw: impl FnOnce(&mut Screen) -> T) -> T {
        let old = self.view;
        let (sw, sh) = (self.image.w as i32, self.image.h as i32);
        let side = |at: i32, len: i32, max: i32| if at < 0 || at > max { (0, 0) } else { (at, if len < 0 { max - at } else { len.min(max - at) }) };
        let (x, w) = side(old.x + r.x, r.w, sw);
        let (y, h) = side(old.y + r.y, r.h, sh);
        self.view = Rect { x, y, w, h };
        let t = draw(self);
        self.view = old;
        t
    }
    fn clip(&self, x: i32, y: i32, w: i32, h: i32) -> Option<(i32, i32, i32, i32)> {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = (x.saturating_add(w).min(self.view.w), y.saturating_add(h).min(self.view.h));
        (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
    }
    pub fn fill(&mut self, c: Color, x: i32, y: i32, w: i32, h: i32) {
        let Some((x0, y0, x1, y1)) = self.clip(x, y, w, h) else { return };
        for r in y0..y1 {
            let at = (self.view.y + r) as usize * self.image.w + self.view.x as usize;
            self.image.px[at + x0 as usize..at + x1 as usize].fill([c[0], c[1], c[2], 255]);
        }
    }
    pub fn draw(&mut self, i: &Image, x: i32, y: i32, w: i32, h: i32) {
        let Some((x0, y0, x1, y1)) = self.clip(x, y, w.min(i.w as i32), h.min(i.h as i32)) else { return };
        for r in y0..y1 {
            let at = (self.view.y + r) as usize * self.image.w + self.view.x as usize;
            let from = (r - y) as usize * i.w;
            let src = &i.px[from + (x0 - x) as usize..from + (x1 - x) as usize];
            for (d, s) in self.image.px[at + x0 as usize..at + x1 as usize].iter_mut().zip(src) {
                *d = over(*d, *s);
            }
        }
    }
    pub fn dot(&mut self, c: Color, x: i32, y: i32) {
        if x >= 0 && y >= 0 && x < self.view.w && y < self.view.h {
            let at = (self.view.y + y) as usize * self.image.w + (self.view.x + x) as usize;
            self.image.px[at] = over(self.image.px[at], c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_grub_reads() {
        let i = Image { w: 2, h: 1, px: vec![[255, 0, 0, 255], [0, 0, 255, 128]] };
        let png = i.png(false);
        let (same, why) = Image::as_grub("a.PNG", &png);
        assert_eq!((same.unwrap().px, why), (i.px.clone(), None));
        for (at, value) in [(24, 4), (24, 16), (25, 0), (28, 1)] {
            let mut p = png.clone();
            p[at] = value;
            assert!(Image::as_grub("a.png", &p).1.is_some(), "byte {at} = {value}");
        }
        assert!(Image::as_grub("a.png", b"short").0.is_none());
        let jpeg = i.jpeg();
        assert!(Image::as_grub("a.jpg", &jpeg).1.is_none());
        let at = jpeg.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        let mut progressive = jpeg;
        progressive[at + 1] = 0xc2;
        assert_eq!(Image::as_grub("a.jpg", &progressive).1, Some("it is a progressive JPEG"));
        assert!(Image::as_grub("a.webp", b"RIFF").0.is_none());
    }
}
