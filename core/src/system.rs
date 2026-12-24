//! This computer's GRUB: what it is now, and what it would be with the changes.
use crate::design::{self, Design};
use crate::files::{CFG, DEFAULTS, ENV, STATE, THEMES, is_generated, locate, mark, read_folder};
use crate::font::{Font, Fonts};
use crate::menu::{self, How, Look, State, ThemePath};

/// Which looks to make: only the one that is shown, or all of them.
#[derive(Clone, Copy, PartialEq)]
pub enum Which { Shown(usize), All }
const NEW: &str = "korogrub-new";
use crate::paint::Image;
use crate::script::{self, Menu, World};
use crate::store::{Request, Theme as Files};
use crate::theme::{self, Source, Theme};
use crate::view::{self, Item, Place, Scene};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct Host {
    pub root: PathBuf,
    /// Copies of files only root can read.
    pub copy: Option<PathBuf>,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub grub_dir: String,
    pub secure: bool,
    pub efi: bool,
    pub screen: (usize, usize),
    pub modes: Vec<String>,
    pub version: String,
    folders: Mutex<HashMap<(PathBuf, bool), Arc<Source>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub name: String,
    pub path: String,
    /// Made in Korogrub.
    pub own: bool,
}

/// Everything that follows from a state.
pub struct Result_ {
    pub cfg: String,
    pub menu: Menu,
    pub theme: Option<(Theme, Arc<Source>)>,
    pub fonts: Fonts,
    /// To be copied into /boot: name and files.
    pub install: Vec<(String, Arc<Source>)>,
    pub rotation: Vec<ThemePath>,
    pub size: (usize, usize),
    pub notes: Vec<String>,
    pub generated: bool,
}

fn home(var: &str, or: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or("/tmp".into())).join(or)).join("korogrub")
}

impl Host {
    pub fn new(root: PathBuf) -> Host {
        let run = |c: &str, a: &[&str]| std::process::Command::new(c).args(a).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        // The last byte says it; the first four are flags.
        let secure = std::fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").is_ok_and(|d| d.last() == Some(&1));
        let mut modes: Vec<String> = Vec::new();
        for e in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
            if std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "connected") {
                for m in std::fs::read_to_string(e.path().join("modes")).unwrap_or_default().lines() {
                    if m.bytes().all(|b| b.is_ascii_digit() || b == b'x') && !modes.iter().any(|x| x == m) {
                        modes.push(m.into());
                    }
                }
            }
        }
        let mut sizes: Vec<(usize, usize)> = modes.iter().filter_map(|m| size(m)).collect();
        sizes.sort_by_key(|s| std::cmp::Reverse(s.0 * s.1));
        Host {
            grub_dir: if root == Path::new("/") { run("grub-mkrelpath", &["/boot/grub"]).unwrap_or("/boot/grub".into()) } else { "/boot/grub".into() },
            version: run("grub-install", &["--version"]).and_then(|v| v.split_whitespace().last().map(Into::into)).unwrap_or("2".into()),
            root,
            copy: None,
            cache: home("XDG_CACHE_HOME", ".cache"),
            data: home("XDG_DATA_HOME", ".local/share"),
            secure,
            efi: Path::new("/sys/firmware/efi").exists(),
            screen: sizes.first().copied().unwrap_or((1920, 1080)),
            modes: sizes.iter().map(|s| format!("{}x{}", s.0, s.1)).collect(),
            folders: Mutex::default(),
        }
    }
    fn at(&self, path: &str) -> PathBuf {
        self.copy.iter().map(|c| c.join(path)).find(|p| p.exists()).unwrap_or_else(|| self.root.join(path))
    }
    pub fn text(&self, path: &str) -> std::io::Result<String> {
        std::fs::read(self.at(path)).map(|b| String::from_utf8_lossy(&b).into_owned())
    }
    /// Whether the menu can only be read with the administrator's password.
    pub fn locked(&self) -> bool {
        self.text(CFG).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
    }
    pub fn locate(&self, path: &str) -> Option<PathBuf> {
        locate(&self.root, self.copy.as_deref(), path)
    }
    pub fn world<T>(&self, run: impl FnOnce(&World) -> T) -> T {
        let env = script::read_env(&self.text(ENV).unwrap_or_default());
        run(&World { env, efi: self.efi, locate: &|p| self.locate(p) })
    }
    fn cfg(&self, state: Option<&State>) -> Result<String, String> {
        match state.and_then(|s| s.cfg.clone()) {
            Some(c) => Ok(c),
            None => self.text(CFG).map_err(|e| format!("/{CFG}: {e}")),
        }
    }
    /// The settings now, or what they become when the user edits the text of the file.
    pub fn state(&self, cfg: Option<String>) -> Result<State, String> {
        let text = match &cfg { Some(c) => c.clone(), None => self.cfg(None)? };
        let generated = is_generated(&text);
        let mut s = self.world(|w| menu::read(&text, w, generated)).map_err(|e| format!("grub.cfg, {e}"))?;
        s.cfg = cfg;
        Ok(s)
    }
    /// True when grub-mkconfig ran without Korogrub and the user's order and names are gone.
    pub fn lost(&self) -> bool {
        self.root.join(STATE).exists() && self.text(CFG).is_ok_and(|c| is_generated(&c) && !c.contains(menu::BEGIN))
    }

    pub fn themes(&self) -> Vec<Found> {
        let mut all = Vec::new();
        for dir in [self.root.join(THEMES), self.root.join("usr/share/grub/themes"), self.data.join("themes")] {
            let mut here: Vec<Found> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.path().join("theme.txt").is_file()).map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                Found { own: name.starts_with("korogrub-"), name, path: e.path().display().to_string() }
            }).collect();
            here.sort_by(|a, b| a.name.cmp(&b.name));
            all.extend(here);
        }
        all
    }
    fn folder(&self, dir: &Path, repair: bool) -> Arc<Source> {
        self.folders.lock().unwrap().entry((dir.into(), repair)).or_insert_with(|| {
            let mut s = Source::folder(dir.into());
            if repair {
                s.repair();
            }
            Arc::new(s)
        }).clone()
    }
    /// Forgets what was read, after files changed.
    pub fn forget(&self) {
        self.folders.lock().unwrap().clear();
    }
    pub fn size_of(&self, mode: &str) -> (usize, usize) {
        let list: Vec<_> = mode.split([',', ';']).map(str::trim).collect();
        // GRUB takes the first one that the screen has.
        list.iter().find(|m| self.modes.iter().any(|x| m.starts_with(x.as_str()))).or(list.iter().find(|m| **m == "auto")).or(list.first())
            .and_then(|m| size(m)).unwrap_or(self.screen)
    }
    fn unicode(&self) -> Arc<Font> {
        static F: std::sync::OnceLock<Arc<Font>> = std::sync::OnceLock::new();
        F.get_or_init(|| Arc::new(std::fs::read("/usr/share/grub/unicode.pf2").ok().and_then(Font::read).unwrap_or_default())).clone()
    }
    pub fn pictures(&self, d: &Design, generated: bool) -> bool {
        match d.pictures.as_str() { "yes" => true, "no" => false, _ => self.secure || !generated }
    }

    pub fn make(&self, state: &State) -> Result<Result_, String> {
        self.make_for(state, Which::Shown(0))
    }
    /// Which look of a rotation made in Korogrub comes next.
    pub fn next_turn(&self) -> usize {
        script::read_env(&self.text(ENV).unwrap_or_default()).get("korogrub_look").and_then(|n| n.parse().ok()).unwrap_or(0)
    }
    /// The looks that take turns. A menu that does this by itself is asked for its coming starts, the next one first.
    pub fn turns(&self, state: &State) -> Result<Vec<Look>, String> {
        if let Look::Rotate { looks } = &state.look {
            return Ok(looks.clone());
        }
        if !matches!(state.look, Look::Original) {
            return Ok(vec![state.look.clone()]);
        }
        let text = self.cfg(Some(state))?;
        let all = self.world(|w| menu::turns(&text, w));
        Ok(all.iter().filter_map(|t| Some(Look::Theme { path: self.locate(t)?.parent()?.display().to_string() })).collect())
    }
    /// One look: where its theme will be, and its files.
    #[allow(clippy::type_complexity)]
    fn dress(&self, look: &Look, state: &State, generated: bool, name: &str, notes: &mut Vec<String>) -> Result<Option<(ThemePath, Arc<Source>, bool, Vec<Arc<Font>>)>, String> {
        let size = self.size_of(&state.gfxmode);
        match look {
            Look::Design { design } => {
                let d: Design = serde_json::from_value(design.clone()).map_err(|e| e.to_string())?;
                let pictures = self.pictures(&d, generated);
                let made = design::make(&d, &state.entries, size.0, size.1, pictures, &self.cache.join("fonts"))?;
                if self.secure && !pictures {
                    notes.push("Secure Boot is on: GRUB will refuse this theme's font and use its own small one. Set \"Names as pictures\" to Automatic.".into());
                }
                // Its name is its content, and packing all pictures is slow: only done when applying.
                let path = ThemePath { file: format!("{}/themes/{name}/theme.txt", self.grub_dir), fonts: made.fonts.iter().map(|(n, _)| format!("{}/themes/{name}/{n}", self.grub_dir)).collect() };
                let fonts = if self.secure { Vec::new() } else { made.fonts.into_iter().map(|f| f.1).collect() };
                Ok(Some((path, Arc::new(made.source), true, fonts)))
            }
            Look::Theme { path: dir } => {
                let dir = Path::new(dir);
                let s = self.folder(dir, true);
                let mut pf2: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "pf2")).collect();
                pf2.sort();
                if self.secure && !pf2.is_empty() {
                    notes.push("Secure Boot is on: GRUB will refuse the fonts of this theme, so its text appears in GRUB's own small font.".into());
                }
                let fonts = if self.secure { Vec::new() } else { pf2.iter().filter_map(|p| std::fs::read(p).ok().and_then(Font::read)).map(Arc::new).collect() };
                let themes = self.root.join(THEMES);
                let kept = self.copy.as_ref().map(|c| c.join(THEMES));
                let place = dir.strip_prefix(&themes).ok().or_else(|| dir.strip_prefix(kept.as_ref()?).ok());
                if !s.drawn.is_empty() {
                    notes.push(match s.drawn.len() { 1 => "One picture of this theme is in a format GRUB cannot show. Korogrub converts it.".into(), n => format!("{n} pictures of this theme are in a format GRUB cannot show. Korogrub converts them.") });
                }
                let there = place.filter(|_| s.drawn.is_empty()).map(|p| p.display().to_string());
                let folder = there.as_deref().unwrap_or(name);
                let names = pf2.iter().filter_map(|p| p.file_name()?.to_str());
                let path = ThemePath { file: format!("{}/themes/{folder}/theme.txt", self.grub_dir), fonts: names.map(|n| format!("{}/themes/{folder}/{n}", self.grub_dir)).collect() };
                Ok(Some((path, s, there.is_none(), fonts)))
            }
            _ => Ok(None),
        }
    }

    pub fn make_for(&self, state: &State, which: Which) -> Result<Result_, String> {
        let base = self.cfg(Some(state))?;
        let generated = is_generated(&base);
        let size = self.size_of(&state.gfxmode);
        let turn = if let Which::Shown(n) = which { n } else { 0 };
        let mut notes = Vec::new();
        let mut fonts = Fonts(vec![self.unicode()]);
        let (mut source, mut install, mut path, mut rotation) = (None, Vec::new(), None, Vec::new());
        // In the order in which they will appear, the shown one is this:
        let shown = self.turns(state)?;
        let shown = shown.get(turn % shown.len().max(1)).cloned().unwrap_or(state.look.clone());
        let looks = match &state.look { Look::Rotate { looks } => looks.as_slice(), l => std::slice::from_ref(l) };
        let turning = matches!(state.look, Look::Rotate { .. });
        if turning && looks.iter().any(|l| !matches!(l, Look::Design { .. } | Look::Theme { .. })) {
            return Err("Only themes can take turns.".into());
        }
        for (n, look) in looks.iter().enumerate() {
            let now = *look == shown && source.is_none();
            if turning && which != Which::All && !now {
                // Not needed for the picture; its place is enough.
                rotation.push(ThemePath { file: format!("{}/themes/{NEW}-{n}/theme.txt", self.grub_dir), fonts: vec![] });
                continue;
            }
            let name = if turning { format!("{NEW}-{n}") } else { NEW.to_string() };
            let mut said = Vec::new();
            if let Some((p, s, new, f)) = self.dress(look, state, generated, &name, &mut said)? {
                if new {
                    install.push((name, s.clone()));
                }
                if now {
                    fonts.0.extend(f);
                    notes.extend(said);
                    source = Some(s);
                }
                if turning { rotation.push(p) } else { path = Some(p) }
            }
        }
        let classes = looks.iter().any(|l| matches!(l, Look::Design { .. }));
        // The first one is also the theme of a menu that forgot which it showed.
        let how = How { settings: true, generated, classes, save: false, theme: path.or(rotation.first().cloned()), rotation: rotation.clone() };
        let cfg = self.world(|w| menu::build(&base, state, how, w)).map_err(|e| format!("grub.cfg, {e}"))?;
        let menu = self.world(|w| {
            let env = if matches!(state.look, Look::Original) { menu::later(&cfg, w, turn) } else { w.env.clone() };
            script::run(&cfg, &World { env, efi: w.efi, locate: w.locate })
        }).map_err(|e| format!("grub.cfg, {e}"))?;
        if matches!(state.look, Look::Original) {
            if let Some(dir) = self.locate(menu.var("theme")).and_then(|p| p.parent().map(Path::to_path_buf)) {
                let s = self.folder(&dir, false);
                let bad = s.bad();
                if let Some((n, why)) = bad.first() {
                    let more = if bad.len() > 1 { format!(" ({} more like it)", bad.len() - 1) } else { String::new() };
                    notes.push(format!("GRUB does not show {n} of this theme correctly: {why}{more}."));
                }
                source = Some(s);
            } else if !menu.var("theme").is_empty() {
                notes.push(format!("The theme {} is missing or cannot be read.", menu.var("theme")));
            }
            if !self.secure {
                fonts.0.extend(menu.fonts.iter().filter(|f| f.contains('/')).filter_map(|f| Font::read(std::fs::read(self.locate(f)?).ok()?)).map(Arc::new));
            }
        }
        let theme = match source {
            Some(s) => {
                let text = s.bytes("theme.txt").ok_or("theme.txt is missing")?;
                match theme::parse(&String::from_utf8_lossy(&text)).and_then(|t| theme::check(&t, &s).map(|()| t)) {
                    Ok(t) => Some((t, s)),
                    Err(e) => {
                        notes.push(format!("GRUB cannot use this theme and would show its text menu. {e}"));
                        None
                    }
                }
            }
            None => None,
        };
        let shown = menu.entries.iter().filter(|e| !e.hidden).count();
        if shown == 0 {
            notes.push("Every entry is hidden: there must be at least one.".into());
        }
        if state.default != "saved" && menu::resolve(&state.default, &menu.entries).is_none() {
            notes.push("The entry that starts by itself is hidden or gone. GRUB would start the first one.".into());
        }
        if state.timeout == 0 {
            notes.push("With 0 seconds the menu never appears, unless you hold Esc or Shift while the computer starts.".into());
        } else if state.style != "menu" && state.timeout > 0 {
            notes.push("The menu stays hidden: press Esc while it counts to see it.".into());
        }
        Ok(Result_ { cfg, menu, theme, fonts, install, rotation, size, notes, generated })
    }

    /// The menu as GRUB will draw it. `inside` is the submenu that is open.
    pub fn preview(&self, r: &Result_, selected: Option<usize>, left: Option<i32>, inside: Option<usize>) -> (Image, Vec<Place>, usize) {
        let list: Vec<_> = r.menu.entries.iter().filter(|e| !e.hidden).collect();
        let default = menu::resolve(Some(r.menu.var("default")).filter(|d| !d.is_empty()).unwrap_or("0"), &r.menu.entries).map_or(0, |p| p[0]);
        let list = match inside.and_then(|n| list.get(n)) {
            Some(e) => e.children.iter().filter(|e| !e.hidden).collect(),
            None => list,
        };
        let items: Vec<Item> = list.iter().map(|e| Item { title: e.title.clone(), classes: e.classes.iter().cloned().chain(["submenu".into()].into_iter().filter(|_| e.submenu)).collect() }).collect();
        let selected = selected.unwrap_or(if inside.is_some() { 0 } else { default }).min(items.len().saturating_sub(1));
        let whole = r.menu.var("timeout").parse::<i32>().unwrap_or(-1);
        let timeout = left.filter(|_| whole > 0 && inside.is_none()).map(|l| (whole, l.clamp(0, whole)));
        let scene = Scene { w: r.size.0, h: r.size.1, fonts: &r.fonts, items: &items, selected, timeout };
        let (image, places) = match &r.theme {
            Some((t, s)) => view::draw(t, s, &scene),
            None => {
                let back = self.locate(r.menu.var("korogrub_background")).and_then(|p| std::fs::read(p).ok()).and_then(|d| Image::read(&d).ok()).map(Arc::new);
                view::draw_text(&scene, &self.version, r.menu.var("menu_color_normal"), r.menu.var("menu_color_highlight"), back)
            }
        };
        (image, places, selected)
    }

    /// The text of /etc/default/grub with the changes.
    pub fn new_defaults(&self, state: &State, theme: Option<&str>) -> String {
        let text = state.defaults.clone().unwrap_or_else(|| self.text(DEFAULTS).unwrap_or_default());
        let name = match (&state.look, theme) {
            (Look::Theme { path }, None) => Some(format!("{}/theme.txt", Path::new("/").join(Path::new(path).strip_prefix(self.copy.as_ref().unwrap_or(&self.root)).unwrap_or(Path::new(path))).display())),
            (_, t) => t.map(|n| format!("/{THEMES}/{n}/theme.txt")),
        };
        menu::write_defaults(&text, state, name.as_deref())
    }

    /// What the helper has to do. Slow: it packs every picture.
    pub fn request(&self, state: &State, note: &str) -> Result<(Request, Vec<u8>), String> {
        let r = self.make_for(state, Which::All)?;
        if r.menu.entries.iter().all(|e| e.hidden) {
            return Err("There must be at least one visible entry.".into());
        }
        let (mut data, mut themes, mut names) = (Vec::new(), Vec::<Files>::new(), Vec::new());
        for (new, s) in &r.install {
            let files = pack(s)?;
            let sum: String = files.iter().map(|f| format!("{} {}\n", f.0, mark_bytes(&f.1))).collect();
            let name = format!("korogrub-{}", &mark(&sum)[..12]);
            names.push((format!("/{new}/"), format!("/{name}/")));
            if !themes.iter().any(|t| t.name == name) {
                themes.push(Files { name, files: files.iter().map(|f| (f.0.clone(), f.1.len())).collect() });
                files.into_iter().for_each(|f| data.extend(f.1));
            }
        }
        let place = |t: &str| names.iter().fold(t.to_string(), |t, (a, b)| t.replace(a, b));
        let rotation: Vec<ThemePath> = r.rotation.iter().map(|t| ThemePath { file: place(&t.file), fonts: t.fonts.iter().map(|f| place(f)).collect() }).collect();
        let mut themes = themes.into_iter();
        let theme = themes.next();
        // For grub-mkconfig, the first of a rotation is the theme, and the turns are written afterwards.
        let single = match &state.look { Look::Rotate { looks } => State { look: looks[0].clone(), ..state.clone() }, _ => state.clone() };
        let first = rotation.first().map(|t| t.file.clone());
        let old = self.text(DEFAULTS).unwrap_or_default();
        let defaults = if r.generated { Some(self.new_defaults(&single, theme.as_ref().map(|t| t.name.as_str()).filter(|n| first.as_ref().is_none_or(|f| f.contains(*n))))) } else { state.defaults.clone() }.filter(|d| *d != old);
        let cfg = (!r.generated).then(|| place(&r.cfg));
        let request = Request {
            seen: (mark(&self.text(CFG).map_err(|e| e.to_string())?), mark(&old)),
            state: r.generated.then(|| State { cfg: None, defaults: None, rotation, ..state.clone() }),
            classes: r.cfg.contains("--class korogrub-"),
            cfg, defaults, theme, more: themes.collect(),
            note: note.into(),
        };
        Ok((request, data))
    }
}

fn mark_bytes(b: &[u8]) -> String {
    format!("{:016x}", b.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3)))
}
pub fn size(m: &str) -> Option<(usize, usize)> {
    let mut n = m.split('x').map_while(|p| p.parse().ok());
    let s = (n.next()?, n.next()?);
    (s.0 >= 320 && s.1 >= 200 && s.0 <= 8192 && s.1 <= 8192).then_some(s)
}
/// All files of a theme as they go to /boot.
pub fn pack(s: &Source) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut all: Vec<(String, Vec<u8>)> = match &s.dir {
        Some(d) => read_folder(d).map_err(|e| format!("{}: {e}", d.display()))?,
        None => Vec::new(),
    };
    all.extend(s.files.iter().map(|(n, d)| (n.clone(), d.to_vec())));
    let drawn: Vec<_> = s.drawn.iter().collect();
    let parts: Vec<Vec<(String, Vec<u8>)>> = std::thread::scope(|t| {
        let jobs: Vec<_> = drawn.chunks(drawn.len().div_ceil(8).max(1)).map(|c| t.spawn(move || c.iter().map(|(n, i)| (n.to_string(), if n.to_lowercase().ends_with(".png") { i.png(false) } else { i.jpeg() })).collect())).collect();
        jobs.into_iter().map(|j| j.join().expect("drawing does not fail")).collect()
    });
    all.retain(|f| !s.drawn.contains_key(&f.0));
    all.extend(parts.into_iter().flatten());
    all.sort();
    Ok(all)
}
