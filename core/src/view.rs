//! Draws the menu as GRUB does: the same layout rules, rounding and fonts, checked against the real one.
use crate::font::{Font, Fonts};
use crate::paint::{Color, Image, Rect, Screen};
use crate::theme::{Object, Source, Theme};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Item {
    pub title: String,
    pub classes: Vec<String>,
}
pub struct Scene<'a> {
    pub w: usize,
    pub h: usize,
    pub fonts: &'a Fonts,
    pub items: &'a [Item],
    pub selected: usize,
    /// Whole and remaining seconds, while it counts.
    pub timeout: Option<(i32, i32)>,
}
/// Where something was drawn, so that the window can let the user take hold of it.
#[derive(Debug, Clone, Serialize)]
pub struct Place {
    pub kind: String,
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn color(text: &str) -> Option<Color> {
    let t = text.trim();
    if let Some(hex) = t.strip_prefix('#') {
        let n: Vec<u8> = hex.chars().map_while(|c| c.to_digit(16)).map(|d| d as u8).collect();
        let one = |i: usize| n[i] * 17;
        let two = |i: usize| n[i] * 16 + n[i + 1];
        return match n.len() {
            3 => Some([one(0), one(1), one(2), 255]),
            4 => Some([one(0), one(1), one(2), one(3)]),
            6 => Some([two(0), two(2), two(4), 255]),
            8 => Some([two(0), two(2), two(4), two(6)]),
            _ => None,
        };
    }
    if t.starts_with(|c: char| c.is_ascii_digit()) {
        let n: Vec<u8> = t.split(',').map_while(|p| p.trim().parse().ok()).collect();
        return (n.len() >= 3).then(|| [n[0], n[1], n[2], n.get(3).copied().unwrap_or(255)]);
    }
    Some(match t {
        "black" => [0, 0, 0, 255], "white" => [255, 255, 255, 255], "red" => [255, 0, 0, 255], "green" => [0, 128, 0, 255], "blue" => [0, 0, 255, 255],
        "gray" | "grey" => [128, 128, 128, 255], "silver" => [192, 192, 192, 255], "yellow" => [255, 255, 0, 255], "cyan" | "aqua" => [0, 255, 255, 255],
        "magenta" | "fuchsia" => [255, 0, 255, 255], "orange" => [255, 165, 0, 255], "purple" => [128, 0, 128, 255], "navy" => [0, 0, 128, 255],
        "lightgray" | "lightgrey" => [211, 211, 211, 255], "darkgray" | "darkgrey" => [169, 169, 169, 255], "transparent" => [0, 0, 0, 0],
        _ => return None,
    })
}

/// "50%-20" and the like: points and 1/65536 of the whole.
fn spec(v: &str) -> (i32, i64) {
    let (mut points, mut part) = (0, 0i64);
    let mut rest = v;
    while !rest.is_empty() {
        let mut minus = false;
        while let Some(r) = rest.strip_prefix(['-', '+']) {
            minus ^= rest.starts_with('-');
            rest = r;
        }
        let len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if len == 0 {
            break;
        }
        let n = rest[..len].parse::<i32>().unwrap_or(0) * if minus { -1 } else { 1 };
        rest = &rest[len..];
        if let Some(r) = rest.strip_prefix('%') {
            let f = n as i64 * 65536;
            part += (f + 50 * f.signum()) / 100;
            rest = r;
        } else {
            points += n;
        }
    }
    (points, part)
}
fn share(whole: i32, part: i64) -> i32 {
    (whole as i64 * part / 65536) as i32
}

/// A frame of up to nine pictures.
#[derive(Default)]
struct Frame([Option<Arc<Image>>; 9]);
const NW: usize = 0;
const NE: usize = 1;
const SE: usize = 2;
const SW: usize = 3;
const N: usize = 4;
const E: usize = 5;
const S: usize = 6;
const W: usize = 7;
const C: usize = 8;
impl Frame {
    fn load(source: &Source, pattern: Option<&str>) -> Frame {
        let Some((a, b)) = pattern.and_then(|p| p.split_once('*')) else { return Frame::default() };
        Frame(["nw", "ne", "se", "sw", "n", "e", "s", "w", "c"].map(|n| source.image(&format!("{a}{n}{b}"))))
    }
    fn width(&self, l: [usize; 3]) -> i32 {
        l.iter().filter_map(|i| self.0[*i].as_ref()).map(|i| i.w as i32).max().unwrap_or(0)
    }
    fn height(&self, l: [usize; 3]) -> i32 {
        l.iter().filter_map(|i| self.0[*i].as_ref()).map(|i| i.h as i32).max().unwrap_or(0)
    }
    fn left(&self) -> i32 { self.width([W, NW, SW]) }
    fn right(&self) -> i32 { self.width([E, NE, SE]) }
    fn top(&self) -> i32 { self.height([N, NW, NE]) }
    fn bottom(&self) -> i32 { self.height([S, SW, SE]) }
    fn draw(&self, s: &mut Screen, x: i32, y: i32, w: i32, h: i32) {
        let (l, t) = (self.left(), self.top());
        for (n, dx, dy) in [(N, l, 0), (S, l, t + h), (E, l + w, t), (W, 0, t), (NW, 0, 0), (NE, l + w, 0), (SE, l + w, t + h), (SW, 0, t + h), (C, l, t)] {
            let Some(i) = &self.0[n] else { continue };
            let (iw, ih) = (i.w as i32, i.h as i32);
            let scaled = match n {
                N | S => i.scale(w, ih),
                E | W => i.scale(iw, h),
                C => i.scale(w, h),
                _ => Some(i.clone()),
            };
            if let Some(i) = scaled {
                s.draw(&i, x + dx, y + dy, i.w as i32, i.h as i32);
            }
        }
    }
}

struct Painter<'a> {
    scene: &'a Scene<'a>,
    source: &'a Source,
    places: Vec<Place>,
}

const DEFAULT_FONT: &str = "Unknown Regular 16";
impl Painter<'_> {
    fn font(&self, o: &Object, name: &str) -> Arc<Font> {
        self.scene.fonts.get(o.get(name).unwrap_or(DEFAULT_FONT))
    }
    fn is_timer(o: &Object) -> bool {
        o.get("id") == Some("__timeout__")
    }
    fn label(&self, o: &Object) -> String {
        let t = o.get("text").unwrap_or("");
        let t = match t {
            "@KEYMAP_LONG@" => "Press enter to boot the selected OS, `e' to edit the commands before booting or `c' for a command-line. ESC to return previous menu.",
            "@KEYMAP_MIDDLE@" => "Press enter to boot the selected OS, `e' to edit the commands before booting or `c' for a command-line.",
            "@KEYMAP_SHORT@" => "enter: boot, `e': options, `c': cmd-line",
            t => t,
        };
        number(t, if Self::is_timer(o) { self.scene.timeout.map_or(0, |t| t.1) } else { 0 })
    }
    fn progress_text(o: &Object) -> Option<&str> {
        Some(match o.get("text")? {
            "@TIMEOUT_NOTIFICATION_LONG@" => "The highlighted entry will be executed automatically in %ds.",
            "@TIMEOUT_NOTIFICATION_MIDDLE@" => "%ds remaining.",
            "@TIMEOUT_NOTIFICATION_SHORT@" => "%ds",
            t => t,
        })
    }
    fn int(o: &Object, name: &str, or: i32) -> i32 {
        o.get(name).map_or(or, |v| {
            let v = v.trim();
            let len = v.char_indices().take_while(|(i, c)| c.is_ascii_digit() || *i == 0 && *c == '-').count();
            v[..len].parse().unwrap_or(0)
        })
    }
    fn menu_frames(&self, o: &Object) -> (Frame, Frame, Frame) {
        let item = o.get("item_pixmap_style");
        let sel = o.get("selected_item_pixmap_style").filter(|s| *s != "inherit").or(item);
        (Frame::load(self.source, o.get("menu_pixmap_style")), Frame::load(self.source, item), Frame::load(self.source, sel))
    }
    fn item_fonts(&self, o: &Object) -> (Arc<Font>, Arc<Font>) {
        let f = self.font(o, "item_font");
        let s = o.get("selected_item_font").filter(|s| *s != "inherit").map_or_else(|| f.clone(), |n| self.scene.fonts.get(n));
        (f, s)
    }

    fn minimum(&self, o: &Object) -> (i32, i32) {
        let fonts = self.scene.fonts;
        match o.kind.as_str() {
            "label" => {
                let f = self.font(o, "font");
                (fonts.width(&f, &self.label(o)), f.ascent + f.descent)
            }
            "image" => o.get("file").and_then(|f| self.source.image(f)).map_or((0, 0), |i| (i.w as i32, i.h as i32)),
            "progress_bar" => {
                let (mut w, mut h) = (0, 0);
                if let Some(t) = Self::progress_text(o) {
                    let f = self.font(o, "font");
                    w = fonts.width(&f, t) + fonts.width(&f, "XXXXXXXXXX");
                    h = f.ascent + f.descent;
                }
                if o.get("bar_style").or(o.get("highlight_style")).is_some() {
                    for (style, counts) in [("bar_style", true), ("highlight_style", o.get("highlight_overlay") != Some("true"))] {
                        let b = Frame::load(self.source, o.get(style));
                        if counts {
                            w += b.left() + b.right();
                            h += b.top() + b.bottom();
                        }
                    }
                } else {
                    w += 2;
                    h += 2;
                }
                (w.max(200), h.max(28))
            }
            "boot_menu" => {
                let (menu, item, sel) = self.menu_frames(o);
                let (f, sf) = self.item_fonts(o);
                let i = |n, d| Self::int(o, n, d);
                let bar = match o.get("scrollbar_slice") {
                    Some("west") => i("scrollbar_right_pad", 0),
                    Some("center") => i("scrollbar_width", 16) + i("scrollbar_left_pad", 2) + i("scrollbar_right_pad", 0),
                    _ => i("scrollbar_left_pad", 2),
                };
                let w = fonts.width(&f, "Typical OS").max(fonts.width(&sf, "Typical OS")) + 2 * i("item_padding", 14) + menu.left() + menu.right()
                    + item.left().max(sel.left()) + item.right().max(sel.right()) + i("item_icon_space", 4) + i("icon_width", 32) + bar;
                let h = i("item_height", 42) * 3 + i("item_spacing", 16) * 2 + 2 * i("item_padding", 14) + menu.top() + menu.bottom()
                    + item.top().max(sel.top()) + item.bottom().max(sel.bottom());
                (w, h)
            }
            "hbox" | "vbox" => self.stack(o, None).0,
            _ => (0, 0),
        }
    }
    /// hbox and vbox: the smallest size, and where the children go inside `size`.
    fn stack(&self, o: &Object, size: Option<(i32, i32)>) -> ((i32, i32), Vec<Rect>) {
        let across = o.kind == "hbox";
        let (main, side) = if across { ("width", "height") } else { ("height", "width") };
        let (mut thick, mut fixed, mut extra, mut part) = (0, 0, 0, 0i64);
        let list: Vec<(i32, i64, i32)> = o.children.iter().map(|c| {
            let (mw, mh) = self.minimum(c);
            let (least, across_min) = if across { (mw, mh) } else { (mh, mw) };
            let (len, frac) = spec(c.get(main).unwrap_or("0"));
            thick = thick.max(spec(c.get(side).unwrap_or("0")).0).max(across_min);
            part += frac;
            fixed += len;
            extra += (least - len).max(0);
            (len, frac, least)
        }).collect();
        let bogus = part > 65536 || fixed > 0 && part == 65536;
        let least = if part < 65536 { ((fixed as i64 * 65536 + (65536 - part) / 2) / (65536 - part)) as i32 } else { fixed }.max(fixed + extra);
        let mut at = 0;
        let rects = size.map_or(Vec::new(), |(w, h)| list.iter().map(|(len, frac, least)| {
            let l = (len + if bogus { 0 } else { share(if across { w } else { h }, *frac) }).max(*least);
            let r = if across { Rect { x: at, y: 0, w: l, h: thick } } else { Rect { x: 0, y: at, w: thick, h: l } };
            at += l;
            r
        }).collect());
        (if across { (least, thick) } else { (thick, least) }, rects)
    }

    fn canvas(&mut self, s: &mut Screen, o: &Object, w: i32, h: i32) {
        // The last one in the file is painted first.
        for c in o.children.iter().rev() {
            let at = |name: &str, whole: i32| {
                let (p, f) = spec(c.get(name).unwrap_or("0"));
                share(whole, f) + p
            };
            let (mw, mh) = self.minimum(c);
            let side = |mut at: i32, mut len: i32, least: i32, whole: i32| {
                len = len.max(least);
                if len <= 0 {
                    len = 32;
                }
                if at >= whole {
                    at = whole - 32;
                }
                at = at.max(0);
                (at, if at + len >= whole { whole - at } else { len })
            };
            let (x, cw) = side(at("left", w), at("width", w), mw, w);
            let (y, ch) = side(at("top", h), at("height", h), mh, h);
            self.object(s, c, Rect { x, y, w: cw, h: ch });
        }
    }

    fn object(&mut self, s: &mut Screen, o: &Object, r: Rect) {
        self.places.push(Place { kind: o.kind.clone(), id: o.get("id").unwrap_or("").into(), x: s.view.x + r.x, y: s.view.y + r.y, w: r.w, h: r.h });
        s.inside(r, |s| match o.kind.as_str() {
            "canvas" => self.canvas(s, o, r.w, r.h),
            "hbox" | "vbox" => {
                for (c, r) in o.children.iter().zip(self.stack(o, Some((r.w, r.h))).1) {
                    self.object(s, c, r);
                }
            }
            "image" => if let Some(i) = o.get("file").and_then(|f| self.source.image(f)).and_then(|i| i.scale(r.w, r.h)) {
                s.draw(&i, 0, 0, r.w, r.h);
            },
            "label" => self.draw_label(s, o, r.w),
            "progress_bar" => self.progress(s, o, r.w, r.h),
            "circular_progress" => self.circle(s, o, r.w, r.h),
            "boot_menu" => self.menu(s, o, r.w, r.h),
            _ => {}
        });
    }
    fn draw_label(&self, s: &mut Screen, o: &Object, w: i32) {
        if o.get("visible") == Some("false") && !Self::is_timer(o) || Self::is_timer(o) && self.scene.timeout.is_none() {
            return;
        }
        let f = self.font(o, "font");
        let text = self.label(o);
        let free = w - self.scene.fonts.width(&f, &text);
        let x = match o.get("align") { Some("center") => free / 2, Some("right") => free, _ => 0 };
        self.scene.fonts.draw(s, &f, &text, o.get("color").and_then(color).unwrap_or([0, 0, 0, 255]), if x < 0 { 0 } else { x }, f.ascent);
    }
    /// How far the countdown is, of `whole`.
    fn done(&self, o: &Object, whole: i32) -> Option<i32> {
        let (all, left) = self.scene.timeout.filter(|_| Self::is_timer(o))?;
        (all > 0).then(|| if left >= all { 0 } else { (whole as i64 * (all - left) as i64 / all as i64) as i32 })
    }
    fn progress(&self, s: &mut Screen, o: &Object, w: i32, h: i32) {
        if self.done(o, 1).is_none() {
            return;
        }
        let paint = |n: &str, or: Color| o.get(n).and_then(color).unwrap_or(or);
        if o.get("bar_style").or(o.get("highlight_style")).is_some() {
            let (bar, hl) = (Frame::load(self.source, o.get("bar_style")), Frame::load(self.source, o.get("highlight_style")));
            let (mut track, height) = (w - bar.left() - bar.right(), h - bar.top() - bar.bottom());
            bar.draw(s, 0, 0, track, height);
            let (mut x, mut y, mut hh) = (bar.left(), bar.top(), height);
            if o.get("highlight_overlay") == Some("true") {
                track += hl.left() + hl.right();
                x -= hl.left();
                y -= hl.top();
            } else {
                hh -= hl.top() + hl.bottom();
            }
            let len = self.done(o, track).unwrap_or(0) - hl.left() - hl.right();
            if len >= 0 {
                hl.draw(s, x, y, len, hh);
            }
        } else {
            let (iw, ih) = (w - 2, h - 2);
            s.fill(paint("border_color", [0, 0, 0, 255]), 0, 0, w, h);
            let len = self.done(o, iw).unwrap_or(0);
            s.fill(paint("bg_color", [128, 128, 128, 255]), 1 + len, 1, iw - len, ih);
            s.fill(paint("fg_color", [200, 200, 200, 255]), 1, 1, len, ih);
        }
        if let (Some(t), Some((_, left))) = (Self::progress_text(o), self.scene.timeout) {
            let f = self.font(o, "font");
            let t = number(t, left);
            let x = (w - self.scene.fonts.width(&f, &t)) / 2;
            self.scene.fonts.draw(s, &f, &t, paint("text_color", [0, 0, 0, 255]), x, (h - f.descent) / 2 + f.ascent / 2);
        }
    }
    fn circle(&self, s: &mut Screen, o: &Object, w: i32, h: i32) {
        let shown = if Self::is_timer(o) { self.scene.timeout.is_some() } else { o.get("visible") != Some("false") };
        let pic = |n: &str| o.get(n).and_then(|f| self.source.image(f));
        let (true, Some(center), Some(tick)) = (shown, pic("center_bitmap"), pic("tick_bitmap")) else { return };
        let (cw, ch, tw, th) = (center.w as i32, center.h as i32, tick.w as i32, tick.h as i32);
        s.draw(&center, (w - cw) / 2, (h - ch) / 2, cw, ch);
        let ticks = Self::int(o, "num_ticks", 64).clamp(0, 10_000);
        let start = o.get("start_angle").map_or(-64, |v| {
            let n = v.trim_end_matches("deg").trim_end_matches('\u{b0}').trim().parse::<i32>().unwrap_or(0);
            if v.ends_with("deg") || v.ends_with('\u{b0}') { (n * 64 + 45 * n.signum()) / 90 } else { n }
        });
        let radius = w.min(h) / 2 - tw.max(th) / 2 - 1;
        let n = self.done(o, ticks).unwrap_or(0);
        let range = if o.get("ticks_disappear").is_some_and(|v| v != "false") { n..ticks } else { 0..n };
        for i in range {
            // GRUB counts 256 steps in a circle.
            let a = ((start + i * 256 / ticks) & 255) as f64 * std::f64::consts::TAU / 256.0;
            let at = |v: f64| ((v * 16384.0).trunc() as i32) * radius / 16384;
            s.draw(&tick, w / 2 + at(a.cos()) - tw / 2, h / 2 + at(a.sin()) - th / 2, tw, th);
        }
    }

    fn menu(&mut self, s: &mut Screen, o: &Object, w: i32, h: i32) {
        if o.get("visible") == Some("false") {
            return;
        }
        let (frame, item, sel) = self.menu_frames(o);
        let i = |n, d| Self::int(o, n, d);
        let (pad, gap, tall) = (i("item_padding", 14), i("item_spacing", 16), i("item_height", 42));
        let count = self.scene.items.len() as i32;
        let shown = if tall + gap <= 0 { 1 } else {
            (h + gap - 2 * pad - item.top().max(sel.top()) - item.bottom().max(sel.bottom()) - frame.top() - frame.bottom()) / (tall + gap)
        };
        let first = (self.scene.selected as i32 - (shown - 1)).max(0);
        let slice = o.get("scrollbar_slice").unwrap_or("east");
        let (bar, lp, rp, tp, bp) = (i("scrollbar_width", 16), i("scrollbar_left_pad", 2), i("scrollbar_right_pad", 0), i("scrollbar_top_pad", 0), i("scrollbar_bottom_pad", 0));
        let (track, thumb) = (Frame::load(self.source, o.get("scrollbar_frame")), Frame::load(self.source, o.get("scrollbar_thumb")));
        let overlay = o.get("scrollbar_thumb_overlay") == Some("true");
        let (tw, th) = if overlay { (0, 0) } else { (thumb.left() + thumb.right(), thumb.top() + thumb.bottom()) };
        let fits = track.left() + track.right() + tw <= bar && track.top() + track.bottom() + tp + bp + frame.top() + frame.bottom() + th <= h;
        let bar_on = o.get("scrollbar") != Some("false") && shown < count && fits;
        let (mut x, y, mut cw, ch) = (frame.left(), frame.top(), w - frame.left() - frame.right(), h - frame.top() - frame.bottom());
        frame.draw(s, 0, 0, cw, ch);
        match slice {
            "west" => { x += rp; cw -= rp; }
            "center" if bar_on => cw -= bar + lp + rp,
            "center" => {}
            _ => cw -= lp,
        }
        s.inside(Rect { x, y, w: cw, h: ch }, |s| {
            let (ow, oh) = (s.view.w - 2 * pad, s.view.h - 2 * pad);
            s.inside(Rect { x: pad, y: pad, w: ow, h: oh }, |s| self.items(s, o, (&item, &sel), ow, (tall, gap), first..(first + shown.max(0)).min(count)));
        });
        if bar_on {
            let (bx, bw) = match slice {
                "west" if frame.left() > bar => (frame.left() - bar, bar),
                "west" => (0, frame.left()),
                "center" => (w - frame.right() - bar - rp, bar),
                _ => (w - frame.right(), frame.right()),
            };
            s.inside(Rect { x: bx, y: y + tp, w: bw, h: ch - tp - bp }, |s| {
                let height = s.view.h;
                let mut len = (height - track.top() - track.bottom()).max(0);
                let mut top = track.top();
                let inner = bar - track.left() - track.right();
                track.draw(s, 0, 0, inner, len);
                let (tv, th) = (thumb.top() + thumb.bottom(), thumb.left() + thumb.right());
                if overlay {
                    len += tv;
                    top -= thumb.top();
                }
                let (mut ty, mut size) = (len * first / count, len * shown / count + 1);
                if size < tv {
                    size = tv;
                    ty = if first == 0 || len <= tv { 0 } else { (len - tv) * first / (count - shown) };
                }
                let (tx, tw) = if overlay { (track.left() - thumb.left(), inner) } else { (track.left(), inner - th) };
                thumb.draw(s, tx, ty + top, tw, size - tv);
            });
        }
    }
    fn items(&mut self, s: &mut Screen, o: &Object, (item, sel): (&Frame, &Frame), w: i32, (tall, gap): (i32, i32), range: std::ops::Range<i32>) {
        let i = |n, d| Self::int(o, n, d);
        let (iw, ih, space) = (i("icon_width", 32), i("icon_height", 32), i("item_icon_space", 4));
        let (f, sf) = self.item_fonts(o);
        let ink = o.get("item_color").and_then(color).unwrap_or([0, 0, 0, 255]);
        let sel_ink = o.get("selected_item_color").filter(|c| *c != "inherit").and_then(color).unwrap_or(ink);
        let left = item.left().max(sel.left());
        let top = item.top().max(sel.top());
        let mut y = 0;
        for n in range {
            let it = &self.scene.items[n as usize];
            let on = n as usize == self.scene.selected;
            let (b, f, c) = if on { (sel, &sf, sel_ink) } else { (item, &f, ink) };
            b.draw(s, 0, y + top - b.top(), w - b.left() - b.right(), tall);
            self.places.push(Place { kind: "item".into(), id: n.to_string(), x: s.view.x, y: s.view.y + y + top - b.top(), w, h: tall + b.top() + b.bottom() });
            if let Some(icon) = it.classes.iter().find_map(|c| self.source.image(&format!("icons/{c}.png"))).and_then(|i| i.scale(iw, ih)) {
                s.draw(&icon, left, y + b.top() + (tall - ih) / 2, iw, ih);
            }
            let x = left + iw + space;
            s.inside(Rect { x, y: y + b.top(), w: w - x - b.right(), h: tall }, |s| {
                self.scene.fonts.draw(s, f, &it.title, c, 0, (tall - (f.ascent + f.descent)) / 2 + f.ascent);
            });
            y += tall + gap;
        }
    }
}

/// GRUB's "%d".
fn number(t: &str, n: i32) -> String {
    if t.matches('%').count() == t.matches("%d").count() + 2 * t.matches("%%").count() && t.matches("%d").count() <= 1 {
        t.replace("%d", &n.to_string()).replace("%%", "%")
    } else {
        String::new()
    }
}

pub fn draw(theme: &Theme, source: &Source, scene: &Scene) -> (Image, Vec<Place>) {
    let mut s = Screen::new(scene.w, scene.h);
    let (w, h) = (scene.w as i32, scene.h as i32);
    let image = theme.get("desktop-image").and_then(|name| source.background(name, scene.w, scene.h, |i| {
        let place = |n: &str| match theme.get(n) { Some("left" | "top") => 0, Some("right" | "bottom") => 2, _ => 1 };
        i.fit(scene.w, scene.h, theme.get("desktop-image-scale-method").unwrap_or("stretch"), place("desktop-image-h-align"), place("desktop-image-v-align"))
    }));
    match image {
        // Put down as it is: GRUB ignores how transparent a background is.
        Some(i) => for (d, p) in s.image.px.iter_mut().zip(&i.px) {
            *d = [p[0], p[1], p[2], 255];
        },
        None => s.fill(theme.get("desktop-color").and_then(color).unwrap_or([255, 255, 255, 255]), 0, 0, w, h),
    }
    let mut p = Painter { scene, source, places: Vec::new() };
    p.canvas(&mut s, theme, w, h);
    let title = theme.get("title-text").unwrap_or("GRUB Boot Menu");
    if !title.is_empty() {
        let f = scene.fonts.get(theme.get("title-font").unwrap_or(DEFAULT_FONT));
        let x = (w - scene.fonts.width(&f, title)) / 2;
        scene.fonts.draw(&mut s, &f, title, theme.get("title-color").and_then(color).unwrap_or([0, 0, 0, 255]), x, 40 + f.ascent);
    }
    (s.image, p.places)
}

pub const COLORS: [(&str, Color); 16] = [
    ("black", [0, 0, 0, 255]), ("blue", [0, 0, 0xa8, 255]), ("green", [0, 0xa8, 0, 255]), ("cyan", [0, 0xa8, 0xa8, 255]),
    ("red", [0xa8, 0, 0, 255]), ("magenta", [0xa8, 0, 0xa8, 255]), ("brown", [0xa8, 0x54, 0, 255]), ("light-gray", [0xa8, 0xa8, 0xa8, 255]),
    ("dark-gray", [0x54, 0x54, 0x54, 255]), ("light-blue", [0x54, 0x54, 0xfe, 255]), ("light-green", [0x54, 0xfe, 0x54, 255]), ("light-cyan", [0x54, 0xfe, 0xfe, 255]),
    ("light-red", [0xfe, 0x54, 0x54, 255]), ("light-magenta", [0xfe, 0x54, 0xfe, 255]), ("yellow", [0xfe, 0xfe, 0x54, 255]), ("white", [0xfe, 0xfe, 0xfe, 255]),
];

/// The menu without a theme.
pub fn draw_text(scene: &Scene, version: &str, normal: &str, highlight: &str, background: Option<Arc<Image>>) -> (Image, Vec<Place>) {
    let mut s = Screen::new(scene.w, scene.h);
    let picture = background.and_then(|b| b.scale(scene.w as i32, scene.h as i32));
    if let Some(i) = &picture {
        s.image.px.copy_from_slice(&i.px);
        s.image.px.iter_mut().for_each(|p| p[3] = 255);
    }
    let f = scene.fonts.get(DEFAULT_FONT);
    let (cw, ch, edge) = (8, f.max_height.max(1), 10);
    let (cols, rows) = ((scene.w as i32 - 2 * edge) / cw, (scene.h as i32 - 2 * edge) / ch);
    let pair = |t: &str, or: (usize, usize)| {
        let find = |n: &str| COLORS.iter().position(|c| c.0 == n);
        t.split_once('/').and_then(|(a, b)| Some((find(a)?, find(b)?))).unwrap_or(or)
    };
    let plain = (7, 0);
    let (menu, light) = (pair(normal, plain), pair(highlight, (0, 7)));
    let mut put = |text: &str, x: i32, y: i32, (fg, bg): (usize, usize)| {
        for (n, c) in text.chars().enumerate() {
            let (px, py) = (edge + (x + n as i32) * cw, edge + y * ch);
            // Black lets the background through.
            if bg != 0 {
                s.fill(COLORS[bg].1, px, py, cw, ch);
            }
            scene.fonts.draw(&mut s, &f, c.encode_utf8(&mut [0; 4]), COLORS[fg].1, px, py + f.ascent);
        }
    };
    let head = format!("GNU GRUB  version {version}");
    put(&head, (cols - head.len() as i32) / 2, 1, plain);
    let wrap = |t: &str, left: i32, right: i32| {
        let width = (cols - left - right - 1).max(10) as usize;
        let mut lines = vec![String::new()];
        for word in t.split(' ') {
            let last = lines.last_mut().expect("has one");
            if !last.is_empty() && last.chars().count() + 1 + word.chars().count() > width {
                lines.push(word.into());
            } else {
                if !last.is_empty() {
                    last.push(' ');
                }
                *last += word;
            }
        }
        lines
    };
    let mut help = wrap("Use the \u{2191} and \u{2193} keys to select which entry is highlighted.", 6, 6);
    help.extend(wrap("Press enter to boot the selected OS, `e' to edit the commands before booting or `c' for a command-line.", 6, 6));
    let (x, y, width) = (2, 4, cols - 5);
    let lines = (rows - y - 1 - 1 - 2 - 1 - help.len() as i32).max(1);
    let bar = "\u{2501}".repeat(width as usize + 1);
    put(&format!("\u{250f}{bar}\u{2513}"), x - 1, y - 1, menu);
    put(&format!("\u{2517}{bar}\u{251b}"), x - 1, y + lines, menu);
    let mut places = vec![Place { kind: "boot_menu".into(), id: String::new(), x: edge + (x - 1) * cw, y: edge + (y - 1) * ch, w: (width + 3) * cw, h: (lines + 2) * ch }];
    let first = (scene.selected as i32 - (lines - 1)).max(0);
    for n in 0..lines {
        put("\u{2503}", x - 1, y + n, menu);
        put("\u{2503}", x + width + 1, y + n, menu);
        let i = (first + n) as usize;
        let it = scene.items.get(i);
        let on = i == scene.selected && it.is_some();
        let mut t: Vec<char> = format!("{}{}", if on { '*' } else { ' ' }, it.map_or("", |i| &i.title)).chars().take(width as usize + 1).collect();
        t.resize(width as usize + 1, ' ');
        put(&t.into_iter().collect::<String>(), x, y + n, if on { light } else { menu });
        if it.is_some() {
            places.push(Place { kind: "item".into(), id: i.to_string(), x: edge + x * cw, y: edge + (y + n) * ch, w: width * cw, h: ch });
        }
    }
    if first > 0 {
        put("\u{2191}", x + width + 2, y, menu);
    }
    if ((first + lines) as usize) < scene.items.len() {
        put("\u{2193}", x + width + 2, y + lines - 1, menu);
    }
    let mut at = y + lines + 2;
    for l in &help {
        put(l, 6, at, plain);
        at += 1;
    }
    if let Some((_, left)) = scene.timeout {
        put(&format!("The highlighted entry will be executed automatically in {left}s."), 3, at, plain);
        places.push(Place { kind: "label".into(), id: "__timeout__".into(), x: edge + 3 * cw, y: edge + at * ch, w: 64 * cw, h: ch });
    }
    (s.image, places)
}
