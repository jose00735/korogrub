//! Themes made in Korogrub: a few settings become theme.txt and its pictures.
//! With Secure Boot GRUB refuses fonts, so the names of the entries can be pictures as well.
use crate::font::Font;
use crate::menu::{Edit, class_of};
use crate::paint::{Color, Image};
use crate::theme::Source;
use crate::view::color;
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Design {
    pub background: Background,
    pub accent: String,
    pub text: String,
    /// The name of the chosen entry (fonts only: a picture has one colour).
    pub text_on: String,
    pub font: String,
    pub bold: bool,
    pub menu: Spot,
    /// Sizes are points on a screen 1080 high.
    pub row: f32,
    pub size: f32,
    pub gap: f32,
    pub round: f32,
    pub panel: String,
    /// 0 to 100
    pub panel_solid: f32,
    pub pad: f32,
    /// fill, outline, line
    pub select: String,
    pub icons: bool,
    pub title: String,
    pub title_size: f32,
    pub title_at: Spot,
    /// bar, circle, text, none
    pub timer: String,
    pub timer_text: String,
    pub timer_at: Spot,
    pub hint: bool,
    /// auto, yes, no
    pub pictures: String,
    /// Icons the user chose, by the key of the entry.
    pub chosen: BTreeMap<String, String>,
}
/// In percent of the screen: x is the middle, y the top.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Background {
    /// color, gradient, image
    pub kind: String,
    pub color: String,
    pub color2: String,
    pub angle: f32,
    pub image: String,
    pub blur: f32,
    pub dim: f32,
}
impl Default for Background {
    fn default() -> Self {
        Background { kind: "gradient".into(), color: "#1b2a41".into(), color2: "#0b0f1a".into(), angle: 160.0, image: String::new(), blur: 0.0, dim: 0.0 }
    }
}
impl Default for Design {
    fn default() -> Self {
        Design {
            background: Background::default(), accent: "#4f9cf9".into(), text: "#eef2f8".into(), text_on: "#ffffff".into(), font: "Noto Sans".into(), bold: false,
            menu: Spot { x: 50.0, y: 34.0, w: 36.0 }, row: 60.0, size: 23.0, gap: 6.0, round: 12.0, panel: "#0a0e17".into(), panel_solid: 45.0, pad: 14.0,
            select: "fill".into(), icons: true, title: "Welcome".into(), title_size: 54.0, title_at: Spot { x: 50.0, y: 17.0, w: 0.0 }, timer: "bar".into(),
            timer_text: "Starting in %d s".into(), timer_at: Spot { x: 50.0, y: 86.0, w: 36.0 }, hint: true, pictures: "auto".into(), chosen: BTreeMap::new(),
        }
    }
}

/// Drawn on a grid of 24 by 24. {c} is the colour.
pub const ICONS: &[(&str, &str)] = &[
    ("arch", r#"<path d="M12 2.5C10.6 6.4 6.500 14.600 2.800 21c2.700-1.700 4.900-2.700 6.900-3.100.1-2.700.8-4.900 2.300-4.900s2.200 2.200 2.300 4.900c2 .4 4.200 1.400 6.900 3.100C17.500 14.600 13.400 6.400 12 2.500z" fill="{c}"/>"#),
    ("linux", r#"<path d="M12 3c-2.600 0-3.800 2-3.800 4.600 0 3-3 5.200-3 9.200 0 2.600 3 4.200 6.800 4.200s6.800-1.600 6.800-4.200c0-4-3-6.200-3-9.200C15.800 5 14.600 3 12 3z" fill="none" stroke="{c}" stroke-width="1.8"/><circle cx="10.500" cy="7.500" r="1" fill="{c}"/><circle cx="13.500" cy="7.500" r="1" fill="{c}"/><path d="M10.600 10.200h2.800L12 11.800z" fill="{c}"/>"#),
    ("windows", r#"<path d="M3 3h8.500v8.500H3zM12.500 3H21v8.500h-8.500zM3 12.500h8.500V21H3zM12.500 12.500H21V21h-8.500z" fill="{c}"/>"#),
    ("game", r#"<path d="M7.500 7h9c3 0 4.500 3 5 6.500.4 3-.6 4.500-2.200 4.500-1.900 0-2.500-3-4.300-3H9c-1.800 0-2.400 3-4.300 3-1.600 0-2.600-1.500-2.200-4.500C3 10 4.500 7 7.500 7zM8 9.300v3.400M6.300 11h3.400" fill="none" stroke="{c}" stroke-width="1.800" stroke-linecap="round" stroke-linejoin="round"/><circle cx="15" cy="12" r="1.100" fill="{c}"/><circle cx="17.300" cy="9.900" r="1.100" fill="{c}"/>"#),
    ("settings", r#"<path d="M4 7h9M18 7h2M4 17h2M11 17h9" stroke="{c}" stroke-width="2" stroke-linecap="round"/><circle cx="15.500" cy="7" r="2.500" fill="none" stroke="{c}" stroke-width="2"/><circle cx="8.500" cy="17" r="2.500" fill="none" stroke="{c}" stroke-width="2"/>"#),
    ("restart", r#"<path d="M19.500 12a7.500 7.500 0 1 1-2.300-5.400M19.800 3.500v4.300h-4.300" fill="none" stroke="{c}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#),
    ("off", r#"<path d="M12 3v8.500M7 6.300a7.800 7.800 0 1 0 10 0" fill="none" stroke="{c}" stroke-width="2.200" stroke-linecap="round"/>"#),
    ("safe", r#"<path d="M12 3l7.500 2.800v5.700c0 4.600-3 7.900-7.500 9.500-4.500-1.600-7.500-4.900-7.500-9.500V5.800zM8.800 12l2.300 2.300 4.200-4.400" fill="none" stroke="{c}" stroke-width="1.900" stroke-linecap="round" stroke-linejoin="round"/>"#),
    ("folder", r#"<path d="M3.500 6.500a1.500 1.500 0 0 1 1.500-1.500h4l2.200 2.500H19A1.500 1.500 0 0 1 20.500 9v8.500A1.500 1.500 0 0 1 19 19H5a1.500 1.500 0 0 1-1.500-1.500z" fill="none" stroke="{c}" stroke-width="1.900" stroke-linejoin="round"/>"#),
    ("usb", r#"<path d="M8 10h8v9.500a1.500 1.500 0 0 1-1.500 1.500h-5A1.500 1.500 0 0 1 8 19.500zM9.500 10V3h5v7M11.300 5.800v1.400M12.700 5.800v1.400" fill="none" stroke="{c}" stroke-width="1.800" stroke-linejoin="round"/>"#),
    ("memory", r#"<path d="M7 7h10v10H7zM10 3.500V7M14 3.500V7M10 17v3.500M14 17v3.500M3.500 10H7M3.500 14H7M17 10h3.500M17 14h3.500" fill="none" stroke="{c}" stroke-width="1.900" stroke-linecap="round"/>"#),
    ("disk", r#"<circle cx="12" cy="12" r="8.500" fill="none" stroke="{c}" stroke-width="1.900"/><circle cx="12" cy="12" r="2.300" fill="{c}"/>"#),
    ("terminal", r#"<path d="M5 7l5 5-5 5M12.500 17.500H19" fill="none" stroke="{c}" stroke-width="2.200" stroke-linecap="round" stroke-linejoin="round"/>"#),
    ("star", r#"<path d="M12 3.200l2.700 5.600 6.100.8-4.500 4.200 1.100 6.100L12 17l-5.400 2.900 1.100-6.100-4.500-4.200 6.100-.8z" fill="{c}"/>"#),
    ("heart", r#"<path d="M12 20.300C6 16 3 12.800 3 9.200 3 6.500 5 4.700 7.400 4.700c1.900 0 3.600 1 4.600 2.800 1-1.800 2.700-2.800 4.600-2.800C19 4.700 21 6.500 21 9.200c0 3.600-3 6.800-9 11.100z" fill="{c}"/>"#),
    ("work", r#"<path d="M4 8h16v11H4zM9 8V5h6v3M4 13h16" fill="none" stroke="{c}" stroke-width="1.900" stroke-linejoin="round"/>"#),
];

/// The icon an entry gets when nobody chose one.
pub fn icon_for(e: &Edit) -> &'static str {
    let t = format!(" {} {} {} ", e.title, e.key, e.classes.join(" ")).to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| t.contains(w));
    if e.submenu { "folder" }
    else if has(&["windows"]) { "windows" }
    else if has(&["shut down", "shutdown", "power off", "halt", "poweroff"]) { "off" }
    else if has(&["restart", "reboot"]) { "restart" }
    else if has(&["firmware", "bios", "uefi", "setup", "settings"]) { "settings" }
    else if has(&["memtest", "memory"]) { "memory" }
    else if has(&["fallback", "safe", "recovery", "rescue"]) { "safe" }
    else if has(&["game", "steam", "console"]) { "game" }
    else if has(&["usb"]) { "usb" }
    else if has(&["arch"]) { "arch" }
    else if has(&["linux", "ubuntu", "debian", "fedora", "suse", "gnu"]) { "linux" }
    else { "disk" }
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static ALL: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        // Installed on every desktop under one name or another.
        for name in ["Noto Sans", "DejaVu Sans", "Liberation Sans", "Adwaita Sans", "Cantarell"] {
            if db.faces().any(|f| f.families.iter().any(|n| n.0 == name)) {
                db.set_sans_serif_family(name);
                break;
            }
        }
        Arc::new(db)
    }).clone()
}
pub fn font_names() -> Vec<String> {
    let mut all: Vec<String> = fonts().faces().filter_map(|f| f.families.first().map(|n| n.0.clone())).filter(|n| !n.starts_with('.')).collect();
    all.sort_by_key(|n| n.to_lowercase());
    all.dedup();
    all
}

fn escape(t: &str) -> String {
    t.chars().filter(|c| !c.is_control()).map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), '"' => "&quot;".into(), c => c.to_string() }).collect()
}
fn svg(w: f32, h: f32, body: &str) -> Image {
    let (pw, ph) = ((w.ceil() as u32).clamp(1, 8192), (h.ceil() as u32).clamp(1, 8192));
    let options = usvg::Options { fontdb: fonts(), font_family: "sans-serif".into(), ..usvg::Options::default() };
    let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{pw}" height="{ph}">{body}</svg>"#);
    let mut map = tiny_skia::Pixmap::new(pw, ph).expect("has a size");
    match usvg::Tree::from_str(&text, &options) {
        Ok(tree) => resvg::render(&tree, tiny_skia::Transform::identity(), &mut map.as_mut()),
        Err(e) => eprintln!("drawing: {e}"),
    }
    let px = map.pixels().iter().map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    Image { w: pw as usize, h: ph as usize, px }
}
fn paint(c: &str) -> (String, f32) {
    let c = color(c).unwrap_or([255, 255, 255, 255]);
    (format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]), c[3] as f32 / 255.0)
}
struct Type<'a> {
    family: &'a str,
    bold: bool,
    size: f32,
    color: &'a str,
}
impl Type<'_> {
    /// `y` is the middle of the line.
    fn draw(&self, text: &str, x: f32, y: f32) -> String {
        let (c, a) = paint(self.color);
        format!(r#"<text x="{x}" y="{}" font-family="&quot;{}&quot;, sans-serif" font-size="{}" font-weight="{}" fill="{c}" fill-opacity="{a}" xml:space="preserve">{}</text>"#,
            y + self.size * 0.355, escape(self.family), self.size, if self.bold { 700 } else { 400 }, escape(text))
    }
    fn width(&self, text: &str) -> f32 {
        let options = usvg::Options { fontdb: fonts(), font_family: "sans-serif".into(), ..usvg::Options::default() };
        let t = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{}</svg>"#, self.draw(text, 0.0, 0.0));
        usvg::Tree::from_str(&t, &options).ok().and_then(|t| t.root().abs_bounding_box()).map_or(0.0, |b| b.x().max(0.0) + b.width())
    }
    fn line(&self, text: &str) -> Image {
        let w = self.width(text) + self.size * 0.2;
        svg(w, self.size * 1.5, &self.draw(text, self.size * 0.1, self.size * 0.75))
    }
}
fn icon(name: &str, c: &str, x: f32, y: f32, size: f32) -> String {
    let (c, a) = paint(c);
    let body = ICONS.iter().find(|i| i.0 == name).unwrap_or(&ICONS[11]).1.replace("{c}", &c);
    format!(r#"<g opacity="{a}" transform="translate({x} {y}) scale({})">{body}</g>"#, size / 24.0)
}
pub fn icon_picture(name: &str, c: &str, size: f32) -> Image {
    svg(size, size, &icon(name, c, 0.0, 0.0, size))
}

/// A frame cut into nine pictures: `mx` and `my` are the parts that keep their size.
fn slices(i: &Image, mx: usize, my: usize, name: &str, out: &mut HashMap<String, Arc<Image>>) {
    let cut = |x: usize, y: usize, w: usize, h: usize| Image { w, h, px: (y..y + h).flat_map(|r| &i.px[r * i.w + x..r * i.w + x + w]).copied().collect() };
    let (cw, ch) = (i.w - 2 * mx, i.h - 2 * my);
    for (part, x, y, w, h) in [
        ("nw", 0, 0, mx, my), ("n", mx, 0, cw, my), ("ne", mx + cw, 0, mx, my), ("w", 0, my, mx, ch), ("c", mx, my, cw, ch), ("e", mx + cw, my, mx, ch),
        ("sw", 0, my + ch, mx, my), ("s", mx, my + ch, cw, my), ("se", mx + cw, my + ch, mx, my),
    ] {
        out.insert(format!("{name}_{part}.png"), Arc::new(cut(x, y, w, h)));
    }
}

/// The background picture, kept while other things change.
fn background(b: &Background, w: usize, h: usize) -> Result<Arc<Image>, String> {
    type Kept = Option<(Background, usize, usize, Option<std::time::SystemTime>, Arc<Image>)>;
    static LAST: Mutex<Kept> = Mutex::new(None);
    static RAW: Mutex<Option<(String, Option<std::time::SystemTime>, Arc<Image>)>> = Mutex::new(None);
    let time = std::fs::metadata(&b.image).and_then(|m| m.modified()).ok();
    if let Some((lb, lw, lh, lt, i)) = &*LAST.lock().unwrap() {
        if lb == b && (*lw, *lh, *lt) == (w, h, time) {
            return Ok(i.clone());
        }
    }
    let c = |t: &str| color(t).unwrap_or([0, 0, 0, 255]);
    let (a, z) = (c(&b.color), c(&b.color2));
    let mut out = match b.kind.as_str() {
        "image" if !b.image.is_empty() => {
            let raw = RAW.lock().unwrap().clone().filter(|r| r.0 == b.image && r.1 == time).map(|r| r.2);
            let raw = match raw {
                Some(r) => r,
                None => {
                    let data = std::fs::read(&b.image).map_err(|e| format!("{}: {e}", b.image))?;
                    let i = Arc::new(Image::read(&data).map_err(|e| format!("{}: {e}", b.image))?);
                    *RAW.lock().unwrap() = Some((b.image.clone(), time, i.clone()));
                    i
                }
            };
            cover(&raw, w, h, b.blur)
        }
        "gradient" => {
            let (sin, cos) = (b.angle.to_radians().sin(), -b.angle.to_radians().cos());
            let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
            let len = (hw * sin.abs() + hh * cos.abs()).max(1.0);
            let mut px: Vec<Color> = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let t = ((((x as f32 - hw) * sin + (y as f32 - hh) * cos) / len) + 1.0) / 2.0;
                    px.push(std::array::from_fn(|i| (a[i] as f32 + (z[i] as f32 - a[i] as f32) * t + 0.5) as u8));
                }
            }
            Image { w, h, px }
        }
        _ => Image::new(w, h, a),
    };
    let keep = 256 - (b.dim.clamp(0.0, 100.0) * 2.56) as u32;
    for p in &mut out.px {
        *p = [(p[0] as u32 * keep >> 8) as u8, (p[1] as u32 * keep >> 8) as u8, (p[2] as u32 * keep >> 8) as u8, 255];
    }
    let out = Arc::new(out);
    *LAST.lock().unwrap() = Some((b.clone(), w, h, time, out.clone()));
    Ok(out)
}
/// Fills the screen without changing the picture's proportions.
fn cover(i: &Image, w: usize, h: usize, blur: f32) -> Image {
    use image::imageops;
    let (sw, sh) = (i.w as u32, i.h as u32);
    let (cw, ch) = if (i.w * h) > (w * i.h) { ((i.h * w / h).max(1) as u32, sh) } else { (sw, (i.w * h / w).max(1) as u32) };
    let view = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(sw, sh, i.px.as_flattened()).expect("same size");
    let part = imageops::crop_imm(&view, (sw - cw) / 2, (sh - ch) / 2, cw, ch);
    // A blurred picture has no detail: a small one is enough, and much faster.
    let small = if blur > 0.0 { 4 } else { 1 };
    let mut r = imageops::resize(&*part, (w / small).max(1) as u32, (h / small).max(1) as u32, imageops::FilterType::Triangle);
    if blur > 0.0 {
        r = imageops::fast_blur(&r, (blur * h as f32 / 1080.0 / 2.0 / small as f32).max(0.3));
        r = imageops::resize(&r, w as u32, h as u32, imageops::FilterType::Triangle);
    }
    Image { w, h, px: r.as_raw().as_chunks::<4>().0.to_vec() }
}

/// A font file for GRUB, made by its own program and kept.
fn grub_font(cache: &Path, family: &str, bold: bool, size: u32) -> Result<(Arc<Font>, Arc<Vec<u8>>), String> {
    use usvg::fontdb::{Family, Query, Source as File, Weight};
    type Made = HashMap<(String, bool, u32), (Arc<Font>, Arc<Vec<u8>>)>;
    static MADE: Mutex<Option<Made>> = Mutex::new(None);
    let key = (family.to_string(), bold, size);
    if let Some(f) = MADE.lock().unwrap().get_or_insert_default().get(&key) {
        return Ok(f.clone());
    }
    let db = fonts();
    let id = db.query(&Query { families: &[Family::Name(family), Family::SansSerif], weight: if bold { Weight::BOLD } else { Weight::NORMAL }, ..Query::default() }).ok_or("no font found")?;
    let (file, index) = db.face_source(id).ok_or("no font found")?;
    let path = match file {
        File::File(p) | File::SharedFile(p, _) => p,
        File::Binary(_) => return Err("no font file".into()),
    };
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let to = cache.join(format!("{}-{size}{}.pf2", class_of(&path.display().to_string()), if bold { "b" } else { "" }));
    if !to.exists() {
        let temp = to.with_extension("new");
        let out = std::process::Command::new("grub-mkfont").args(["-s", &size.to_string(), "-i", &index.to_string(), "-o"]).arg(&temp).arg(&path).output().map_err(|e| format!("grub-mkfont: {e}"))?;
        if !out.status.success() {
            return Err(format!("grub-mkfont: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        std::fs::rename(&temp, &to).map_err(|e| e.to_string())?;
    }
    let data = std::fs::read(&to).map_err(|e| e.to_string())?;
    let font = Font::read(data.clone()).ok_or("grub-mkfont made a file that cannot be read")?;
    let made = (Arc::new(font), Arc::new(data));
    MADE.lock().unwrap().get_or_insert_default().insert(key, made.clone());
    Ok(made)
}

pub struct Made {
    pub source: Source,
    pub text: String,
    pub fonts: Vec<(String, Arc<Font>)>,
}

/// `percent` of `whole` in GRUB's words: it only knows whole percents.
fn at(percent: f32, whole: usize, minus: f32) -> String {
    let p = percent.clamp(0.0, 100.0);
    let full = p.floor() as i32;
    let rest = (whole as f32 * p / 100.0 - (whole as i64 * full as i64 / 100) as f32 - minus).round() as i32;
    format!("{full}%{rest:+}")
}

pub fn make(d: &Design, entries: &[Edit], w: usize, h: usize, pictures: bool, cache: &Path) -> Result<Made, String> {
    let k = h as f32 / 1080.0;
    let px = |v: f32| (v * k).round().max(0.0);
    let mut drawn: HashMap<String, Arc<Image>> = HashMap::new();
    let mut t = String::from("# Made in Korogrub. Open it there to change it: design.json has the settings.\ntitle-text: \"\"\ndesktop-image: \"background.png\"\ndesktop-color: \"#000000\"\nterminal-left: \"10%\"\nterminal-top: \"10%\"\nterminal-width: \"80%\"\nterminal-height: \"80%\"\n");
    drawn.insert("background.png".into(), background(&d.background, w, h)?);

    // The menu. A frame's edges take part in the layout, so they are part of the padding.
    let shown = entries.iter().filter(|e| !e.hidden).count().max(1);
    let row = px(d.row).max(20.0);
    let r = px(d.round).min((row / 2.0 - 2.0).max(1.0)).max(2.0);
    let menu_w = (w as f32 * d.menu.w.clamp(12.0, 100.0) / 100.0).round();
    let pad = px(d.pad);
    let pr = if d.panel_solid > 0.0 { (r + pad * 0.6).min(pad.max(2.0)).round() } else { 0.0 };
    if pr > 0.0 {
        let (c, _) = paint(&d.panel);
        let side = pr * 2.0 + 2.0;
        let i = svg(side, side, &format!(r#"<rect width="{side}" height="{side}" rx="{0}" fill="{c}" fill-opacity="{1}"/>"#, pr.min(r + pad), d.panel_solid / 100.0));
        slices(&i, pr as usize, pr as usize, "panel", &mut drawn);
    }
    let inner_pad = (pad - pr).max(0.0);
    let (accent, _) = paint(&d.accent);
    let side = r * 2.0 + 2.0;
    let line = (3.0 * k).max(2.0).round();
    let body = match d.select.as_str() {
        "outline" => format!(r#"<rect x="{0}" y="{0}" width="{1}" height="{1}" rx="{2}" fill="{accent}" fill-opacity=".12" stroke="{accent}" stroke-width="{3}"/>"#, line / 2.0, side - line, (r - line / 2.0).max(0.0), line),
        "line" => format!(r#"<rect width="{side}" height="{side}" fill="{accent}" fill-opacity=".16"/><rect width="{}" height="{side}" fill="{accent}"/>"#, (line * 1.5).min(r)),
        _ => format!(r#"<rect width="{side}" height="{side}" rx="{r}" fill="{accent}" fill-opacity="{}"/>"#, if pictures { 0.62 } else { 1.0 }),
    };
    slices(&svg(side, side, &body), r as usize, r as usize, "select", &mut drawn);
    // Without a frame of the same size, GRUB draws the other rows higher than the chosen one.
    slices(&Image::new(side as usize, side as usize, [0, 0, 0, 0]), r as usize, r as usize, "row", &mut drawn);
    let item_h = row - 2.0 * r;
    let gap = px(d.gap);
    let size = px(d.size).max(8.0);
    let pic = (size * 1.35).round().min(row);
    let lead = (row * 0.28 - r).max(0.0).round();
    let mid = (size * 0.75).round();
    let inside = menu_w - 2.0 * (pr + inner_pad + r);
    // GRUB makes a menu wider when "Typical OS" does not fit beside the icon: that much stays free.
    let icon_w = if pictures { (inside - 86.0).max(40.0) } else { lead + if d.icons { pic + mid } else { 0.0 } };
    let ty = Type { family: &d.font, bold: d.bold, size, color: &d.text };
    let mut add = |class: String, e: &Edit, name: &str| {
        // As high as the text needs, even when the edges of the frame leave less.
        let mut body = String::new();
        if d.icons {
            body += &icon(name, &d.text, lead, (item_h - pic) / 2.0, pic);
        }
        if pictures {
            body += &ty.draw(&e.title, lead + if d.icons { pic + mid } else { 0.0 }, item_h / 2.0);
        }
        drawn.insert(format!("icons/{class}.png"), Arc::new(svg(icon_w.max(1.0), item_h.max(1.0), &body)));
    };
    fn all<'a>(l: &'a [Edit], out: &mut Vec<&'a Edit>) {
        for e in l {
            out.push(e);
            all(&e.children, out);
        }
    }
    let mut every = Vec::new();
    all(entries, &mut every);
    for e in every.iter().filter(|e| !e.hidden) {
        let name = d.chosen.get(&e.key).map_or_else(|| icon_for(e), String::as_str);
        add(class_of(&e.key), e, name);
    }
    if !pictures {
        // For entries that appear later, such as a new kernel.
        for (class, name) in [("arch", "arch"), ("windows", "windows"), ("gnu-linux", "linux"), ("submenu", "folder"), ("os", "disk")] {
            add(class.into(), &Edit::default(), name);
        }
    }
    let full = 2.0 * (pr + inner_pad) + shown as f32 * (row + gap) - gap;
    let top = h as f32 * d.menu.y.clamp(0.0, 95.0) / 100.0;
    let menu_h = full.min(h as f32 - top - px(8.0)).max(row + 2.0 * (pr + inner_pad));
    let mut fonts = Vec::new();
    let ink = if pictures {
        "item_color = \"#00000000\"\n  selected_item_color = \"#00000000\"".to_string()
    } else {
        let (font, data) = grub_font(cache, &d.font, d.bold, size as u32)?;
        let s = format!("item_font = \"{0}\"\n  selected_item_font = \"{0}\"\n  item_color = \"{1}\"\n  selected_item_color = \"{2}\"", font.name, paint(&d.text).0, paint(&d.text_on).0);
        fonts.push(("font.pf2".to_string(), font, data));
        s
    };
    let _ = write!(t, "+ boot_menu {{\n  id = \"menu\"\n  left = {}\n  top = {}\n  width = {menu_w}\n  height = {menu_h}\n  {ink}\n  icon_width = {icon_w}\n  icon_height = {item_h}\n  item_icon_space = 0\n  item_height = {item_h}\n  item_padding = {inner_pad}\n  item_spacing = {}\n  item_pixmap_style = \"row_*.png\"\n  selected_item_pixmap_style = \"select_*.png\"\n  scrollbar = false\n  scrollbar_left_pad = 0\n{}}}\n",
        at(d.menu.x, w, menu_w / 2.0), at(d.menu.y, h, 0.0), gap + 2.0 * r, if pr > 0.0 { "  menu_pixmap_style = \"panel_*.png\"\n" } else { "" });

    let mut picture = |id: &str, i: Image, x: f32, y: f32| {
        let _ = write!(t, "+ image {{ id = \"{id}\" left = {} top = {} file = \"{id}.png\" }}\n", at(x, w, i.w as f32 / 2.0), at(y, h, 0.0));
        drawn.insert(format!("{id}.png"), Arc::new(i));
    };
    if !d.title.trim().is_empty() {
        picture("title", Type { family: &d.font, bold: true, size: px(d.title_size).max(8.0), color: &d.text }.line(&d.title), d.title_at.x, d.title_at.y);
    }
    if d.hint {
        let c = paint(&d.text).0 + "99";
        picture("hint", Type { family: &d.font, bold: false, size: px(17.0), color: &c }.line("\u{2191} \u{2193}  choose      Enter  start      E  edit once      C  console"), 50.0, 94.5);
    }
    let spot = d.timer_at;
    match d.timer.as_str() {
        "bar" => {
            let bw = (w as f32 * spot.w.clamp(5.0, 100.0) / 100.0).max(200.0).round();
            let bh = px(28.0).max(28.0);
            let thick = (px(8.0) / 2.0).round().max(2.0) * 2.0;
            let m = thick / 2.0;
            for (name, c, a) in [("bar", paint(&d.text).0, 0.2), ("done", accent.clone(), 1.0)] {
                let i = svg(thick + 2.0, bh, &format!(r#"<rect y="{}" width="{}" height="{thick}" rx="{m}" fill="{c}" fill-opacity="{a}"/>"#, (bh - thick) / 2.0, thick + 2.0));
                slices(&i, m as usize, (bh as usize - 2) / 2, name, &mut drawn);
            }
            let _ = write!(t, "+ progress_bar {{ id = \"__timeout__\" left = {} top = {} width = {bw} height = {bh} text = \"\" bar_style = \"bar_*.png\" highlight_style = \"done_*.png\" highlight_overlay = true }}\n", at(spot.x, w, bw / 2.0), at(spot.y, h, 0.0));
        }
        "circle" => {
            let s = px(96.0);
            let dot = px(7.0).max(3.0);
            drawn.insert("dot.png".into(), Arc::new(svg(dot, dot, &format!(r#"<circle cx="{0}" cy="{0}" r="{0}" fill="{accent}"/>"#, dot / 2.0))));
            drawn.insert("empty.png".into(), Arc::new(Image::new(1, 1, [0, 0, 0, 0])));
            let _ = write!(t, "+ circular_progress {{ id = \"__timeout__\" left = {} top = {} width = {s} height = {s} num_ticks = 32 start_angle = -64 ticks_disappear = true center_bitmap = \"empty.png\" tick_bitmap = \"dot.png\" }}\n", at(spot.x, w, s / 2.0), at(spot.y, h, 0.0));
        }
        "text" => {
            let text: String = d.timer_text.replace(['"', '\n'], "");
            let (font, high) = if pictures { ("Unknown Regular 16".to_string(), 20.0) } else {
                let (f, data) = grub_font(cache, &d.font, false, px(20.0).max(8.0) as u32)?;
                let r = (f.name.clone(), (f.ascent + f.descent) as f32);
                if !fonts.iter().any(|x| x.1.name == f.name) {
                    fonts.push(("timer.pf2".into(), f, data));
                }
                r
            };
            let lw = (w as f32 * 0.4).round();
            let _ = write!(t, "+ label {{ id = \"__timeout__\" left = {} top = {} width = {lw} height = {high} align = \"center\" text = \"{text}\" font = \"{font}\" color = \"{}\" }}\n", at(spot.x, w, lw / 2.0), at(spot.y, h, 0.0), paint(&d.text).0);
        }
        _ => {}
    }

    let mut files: HashMap<String, Arc<Vec<u8>>> = fonts.iter().map(|(n, _, d)| (n.clone(), d.clone())).collect();
    files.insert("theme.txt".into(), Arc::new(t.clone().into_bytes()));
    files.insert("design.json".into(), Arc::new(serde_json::to_vec_pretty(d).expect("plain data")));
    Ok(Made { source: Source { files, drawn, ..Source::default() }, text: t, fonts: fonts.into_iter().map(|(n, f, _)| (n, f)).collect() })
}

/// Keeps a copy of a picture, so that a theme can be changed after the original is gone.
pub fn keep_picture(from: &Path, dir: &Path) -> Result<PathBuf, String> {
    if from.starts_with(dir) {
        return Ok(from.into());
    }
    let data = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    Image::read(&data).map_err(|_| "GRUB can only show PNG, JPEG, WebP and TGA pictures after Korogrub converted them, and this is none of them.".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let to = dir.join(format!("{}.{}", crate::files::mark(&String::from_utf8_lossy(&data)), from.extension().and_then(|e| e.to_str()).unwrap_or("img")));
    std::fs::write(&to, data).map_err(|e| e.to_string())?;
    Ok(to)
}
