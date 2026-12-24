//! theme.txt and the files around it.
use crate::paint::Image;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default)]
pub struct Object {
    pub kind: String,
    pub props: Vec<(String, String)>,
    pub children: Vec<Object>,
}
impl Object {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.props.iter().rfind(|p| p.0 == name).map(|p| p.1.as_str())
    }
}
/// The screen itself is a canvas with the global settings.
pub type Theme = Object;

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}
impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }
    fn space(&mut self) {
        while self.peek().is_some_and(|c| b" \t\r\n\x0c".contains(&c)) {
            self.at += 1;
        }
    }
    fn line(&mut self) {
        while self.peek().is_some_and(|c| c != b'\n') {
            self.at += 1;
        }
        self.at += 1;
    }
    fn fail<T>(&self, text: &str) -> Result<T, String> {
        let line = 1 + self.s[..self.at.min(self.s.len())].iter().filter(|c| **c == b'\n').count();
        Err(format!("theme.txt, line {line}: {text}"))
    }
    fn text(&self, a: usize, b: usize) -> String {
        String::from_utf8_lossy(&self.s[a..b.min(self.s.len())]).into_owned()
    }
    fn name(&mut self) -> String {
        self.space();
        let a = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
            self.at += 1;
        }
        self.text(a, self.at)
    }
    fn until(&mut self, stop: impl Fn(u8) -> bool) -> String {
        let a = self.at;
        while self.peek().is_some_and(|c| !stop(c)) {
            self.at += 1;
        }
        self.text(a, self.at)
    }
    fn value(&mut self) -> Result<String, String> {
        self.space();
        match self.peek() {
            None => self.fail("a value is missing"),
            Some(b'"') => {
                self.at += 1;
                let v = self.until(|c| c == b'"');
                self.at += 1;
                Ok(v)
            }
            Some(b'(') => {
                let v = self.until(|c| c == b')') + ")";
                self.at += 1;
                Ok(v)
            }
            Some(_) => Ok(self.until(|c| b" \t\r\n\x0c".contains(&c))),
        }
    }
    fn object(&mut self, deep: usize) -> Result<Object, String> {
        let mut o = Object { kind: self.name(), ..Object::default() };
        if !["label", "image", "vbox", "hbox", "canvas", "progress_bar", "circular_progress", "boot_menu"].contains(&o.kind.as_str()) {
            return self.fail(&format!("unknown object \"{}\"", o.kind));
        }
        self.space();
        if self.peek() != Some(b'{') || deep > 20 {
            return self.fail("\"{\" expected");
        }
        self.at += 1;
        loop {
            self.space();
            match self.peek() {
                None => return Ok(o),
                Some(b'}') => {
                    self.at += 1;
                    return Ok(o);
                }
                Some(b'#') => self.line(),
                Some(b'+') if ["vbox", "hbox", "canvas"].contains(&o.kind.as_str()) => {
                    self.at += 1;
                    o.children.push(self.object(deep + 1)?);
                }
                _ => {
                    let name = self.name();
                    self.space();
                    if name.is_empty() || self.peek() != Some(b'=') {
                        return self.fail("\"name = value\" expected");
                    }
                    self.at += 1;
                    let v = self.value()?;
                    o.props.push((name, v));
                }
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Theme, String> {
    const GLOBAL: &[&str] = &[
        "title-font", "message-font", "terminal-font", "title-color", "message-color", "message-bg-color", "desktop-image",
        "desktop-image-scale-method", "desktop-image-h-align", "desktop-image-v-align", "desktop-color", "terminal-box", "terminal-border",
        "terminal-left", "terminal-top", "terminal-width", "terminal-height", "title-text",
    ];
    let mut r = Reader { s: text.as_bytes(), at: 0 };
    let mut t = Theme { kind: "canvas".into(), ..Theme::default() };
    loop {
        if r.peek() == Some(b'#') {
            r.line();
            continue;
        }
        r.space();
        match r.peek() {
            None => return Ok(t),
            Some(b'#') => {}
            Some(b'+') => {
                r.at += 1;
                t.children.push(r.object(0)?);
            }
            _ => {
                let name = r.name();
                if name.is_empty() {
                    r.line();
                    continue;
                }
                r.space();
                if r.peek() != Some(b':') {
                    return r.fail("\":\" expected after the name");
                }
                r.at += 1;
                r.space();
                if r.peek() != Some(b'"') {
                    return r.fail("the value must be inside \" \"");
                }
                if !GLOBAL.contains(&name.as_str()) {
                    return r.fail(&format!("unknown setting \"{name}\""));
                }
                let v = r.value()?;
                t.props.push((name, v));
            }
        }
    }
}

/// One picture that cannot be shown makes GRUB give up the whole theme, unless it is an icon or part of a frame.
pub fn check(t: &Theme, s: &Source) -> Result<(), String> {
    let name = if t.kind == "image" { t.get("file") } else { t.get("desktop-image") };
    if let Some(n) = name.filter(|n| s.image(n).is_none()) {
        let why = s.bytes(n).map_or("the file is missing", |b| Image::as_grub(n, &b).1.unwrap_or("it cannot be read"));
        return Err(format!("Picture {n}: {why}."));
    }
    t.children.iter().try_for_each(|c| check(c, s))
}

/// The files of a theme, on disk or just made.
#[derive(Default)]
pub struct Source {
    pub dir: Option<PathBuf>,
    pub files: HashMap<String, Arc<Vec<u8>>>,
    /// Pictures already drawn, so that the preview does not pack and unpack them.
    pub drawn: HashMap<String, Arc<Image>>,
    pub(crate) cache: Mutex<HashMap<String, Option<Arc<Image>>>>,
    pub(crate) scaled: Mutex<HashMap<(String, usize, usize), Arc<Image>>>,
}
impl Source {
    pub fn folder(dir: PathBuf) -> Source {
        Source { dir: Some(dir), ..Source::default() }
    }
    pub fn bytes(&self, name: &str) -> Option<Arc<Vec<u8>>> {
        let name = name.trim_start_matches("./");
        if let Some(d) = self.files.get(name) {
            return Some(d.clone());
        }
        std::fs::read(self.dir.as_ref()?.join(name)).ok().map(Arc::new)
    }
    pub fn image(&self, name: &str) -> Option<Arc<Image>> {
        let name = name.trim_start_matches("./");
        if let Some(i) = self.drawn.get(name) {
            return Some(i.clone());
        }
        if let Some(i) = self.cache.lock().unwrap().get(name) {
            return i.clone();
        }
        let i = self.bytes(name).and_then(|b| Image::as_grub(name, &b).0).map(Arc::new);
        self.cache.lock().unwrap().insert(name.into(), i.clone());
        i
    }
    /// The pictures GRUB has trouble with, and why.
    pub fn bad(&self) -> Vec<(String, &'static str)> {
        let files = self.dir.as_ref().and_then(|d| crate::files::read_folder(d).ok()).unwrap_or_default();
        files.iter().filter(|(n, _)| !self.drawn.contains_key(n) && [".png", ".jpg", ".jpeg"].iter().any(|e| n.to_lowercase().ends_with(e)))
            .filter_map(|(n, d)| Some((n.clone(), Image::as_grub(n, d).1?))).collect()
    }
    /// Converts them.
    pub fn repair(&mut self) -> usize {
        for (n, _) in self.bad() {
            if let Some(i) = self.bytes(&n).and_then(|b| Image::read(&b).ok()) {
                self.drawn.insert(n, Arc::new(i));
            }
        }
        self.drawn.len()
    }
    /// The background in the size of the screen, kept because it is most of the work.
    pub fn background(&self, name: &str, w: usize, h: usize, make: impl FnOnce(Arc<Image>) -> Option<Arc<Image>>) -> Option<Arc<Image>> {
        let key = (name.to_string(), w, h);
        if let Some(i) = self.scaled.lock().unwrap().get(&key) {
            return Some(i.clone());
        }
        let i = make(self.image(name)?)?;
        self.scaled.lock().unwrap().insert(key, i.clone());
        Some(i)
    }
}
