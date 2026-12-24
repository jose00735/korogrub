//! Changes the system. Runs as root, in `korogrub-helper`; the tests give it another root folder.
//! Every change is preceded by a backup, checked by GRUB's own checker, and put in place in one step.
use crate::files::{BACKUPS, CFG, DEFAULTS, ENV, STATE, THEMES, is_generated, locate, mark, read_folder};
use crate::menu::{self, How, State};
use crate::script::{self, World};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Error, Read, Result, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub struct System {
    pub root: PathBuf,
    pub mkconfig: PathBuf,
}

/// What the window wants. The bytes of the theme's files follow it, one after another.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    /// `mark` of the files as the window saw them.
    pub seen: (String, String),
    pub cfg: Option<String>,
    pub defaults: Option<String>,
    /// For files made by grub-mkconfig: the entries to arrange afterwards.
    pub state: Option<State>,
    pub classes: bool,
    pub theme: Option<Theme>,
    /// The other themes of a rotation.
    #[serde(default)]
    pub more: Vec<Theme>,
    pub note: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub files: Vec<(String, usize)>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Backup {
    pub id: String,
    pub time: u64,
    pub note: String,
    pub generated: bool,
}
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Copy {
    pub files: Vec<(String, usize)>,
}

fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::other(text.into()))
}
fn context<T>(r: Result<T>, what: impl std::fmt::Display) -> Result<T> {
    r.map_err(|e| Error::new(e.kind(), format!("{what}: {e}")))
}
fn good_name(name: &str) -> bool {
    name.starts_with("korogrub-") && name.len() < 100 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl System {
    pub fn real() -> System {
        System { root: "/".into(), mkconfig: "/usr/bin/grub-mkconfig".into() }
    }
    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }
    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap_or_default()
    }

    /// Replaces a file in one step: after a power cut there is the old one or the new one.
    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let to = self.at(path);
        let dir = to.parent().expect("has a folder");
        fs::create_dir_all(dir)?;
        // Through a link, the file it points to is replaced.
        let to = fs::canonicalize(&to).unwrap_or(to);
        let temp = to.with_extension("korogrub-new");
        let run = || -> Result<()> {
            let mut f = fs::File::create(&temp)?;
            f.write_all(data)?;
            f.sync_all()?;
            // FAT has no permissions of its own.
            let _ = fs::set_permissions(&temp, fs::metadata(&to).map_or(fs::Permissions::from_mode(0o644), |m| m.permissions()));
            fs::rename(&temp, &to)?;
            fs::File::open(to.parent().expect("has a folder"))?.sync_all()
        };
        let r = run();
        if r.is_err() {
            let _ = fs::remove_file(&temp);
        }
        context(r, to.display())
    }
    fn check(&self, cfg: &str) -> Result<()> {
        let mut c = Command::new("/usr/bin/grub-script-check").stdin(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn()?;
        // It may stop reading at the first mistake.
        let _ = c.stdin.take().expect("piped").write_all(cfg.as_bytes());
        let out = c.wait_with_output()?;
        if !out.status.success() {
            return fail(format!("GRUB would not understand the new menu, so nothing was changed.\n{}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(())
    }
    fn lock(&self) -> Result<fs::File> {
        let dir = self.at(BACKUPS);
        fs::create_dir_all(&dir)?;
        let f = fs::File::create(dir.join(".lock"))?;
        for _ in 0..20 {
            if f.try_lock().is_ok() {
                return Ok(f);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        fail("Korogrub is already changing something")
    }
    fn world<T>(&self, run: impl FnOnce(&World) -> T) -> T {
        let env = script::read_env(&self.text(ENV));
        run(&World { env, efi: Path::new("/sys/firmware/efi").exists(), locate: &|p| locate(&self.root, None, p) })
    }

    pub fn backups(&self) -> Vec<Backup> {
        let mut all: Vec<Backup> = fs::read_dir(self.at(BACKUPS)).into_iter().flatten().flatten()
            .filter_map(|e| serde_json::from_slice(&fs::read(e.path().join("about.json")).ok()?).ok()).collect();
        all.sort_by(|a, b| (b.time, &b.id).cmp(&(a.time, &a.id)));
        all
    }
    fn backup(&self, note: &str) -> Result<String> {
        let base = self.at(BACKUPS);
        let time = now();
        let id = (0..).map(|n| if n == 0 { time.to_string() } else { format!("{time}-{n}") }).find(|id| !base.join(id).exists()).expect("endless");
        let dir = base.join(&id);
        fs::create_dir_all(&dir)?;
        for (path, name) in [(CFG, "grub.cfg"), (DEFAULTS, "default-grub"), (STATE, "entries.json")] {
            if self.at(path).exists() {
                context(fs::copy(self.at(path), dir.join(name)), "backup")?; // keeps the permissions: the file may hold passwords
            }
        }
        let about = Backup { id: id.clone(), time, note: note.into(), generated: is_generated(&self.text(CFG)) };
        fs::write(dir.join("about.json"), serde_json::to_vec(&about)?)?;
        // The very first one stays: it is the menu from before Korogrub.
        let all = self.backups();
        for old in all.iter().skip(25).rev().skip(1) {
            let _ = fs::remove_dir_all(base.join(&old.id));
        }
        Ok(id)
    }
    /// Puts the files of a backup back; one that did not exist then is removed.
    fn put_back(&self, id: &str) -> Result<()> {
        let dir = self.at(BACKUPS).join(id);
        for (path, name) in [(DEFAULTS, "default-grub"), (STATE, "entries.json"), (CFG, "grub.cfg")] {
            match fs::read(dir.join(name)) {
                Ok(data) => self.write(path, &data)?,
                Err(_) if self.at(path).exists() && path != CFG => fs::remove_file(self.at(path))?,
                Err(_) => {}
            }
        }
        Ok(())
    }
    pub fn restore(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let Some(b) = self.backups().into_iter().find(|b| b.id == id) else { return fail("that backup does not exist") };
        let text = context(fs::read_to_string(self.at(BACKUPS).join(&b.id).join("grub.cfg")), "backup")?;
        self.check(&text)?;
        self.backup("going back")?;
        self.put_back(&b.id)
    }

    fn install(&self, theme: &Theme, data: &mut dyn Read) -> Result<()> {
        if !good_name(&theme.name) {
            return fail("bad theme name");
        }
        let to = self.at(THEMES).join(&theme.name);
        let temp = self.at(THEMES).join(format!("{}.new", theme.name));
        let _ = fs::remove_dir_all(&temp);
        let mut run = || -> Result<()> {
            for (name, len) in &theme.files {
                let path = Path::new(name);
                if name.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
                    return fail("bad file name in the theme");
                }
                let file = temp.join(path);
                fs::create_dir_all(file.parent().expect("inside"))?;
                let mut f = fs::File::create(&file)?;
                if std::io::copy(&mut data.take(*len as u64), &mut f)? != *len as u64 {
                    return fail("the theme did not arrive completely");
                }
                f.sync_all()?;
            }
            // The name says what is inside: if it is there already, it is the same theme.
            if to.exists() { fs::remove_dir_all(&temp) } else { fs::rename(&temp, &to) }
        };
        let r = run();
        if r.is_err() {
            let _ = fs::remove_dir_all(&temp);
        }
        context(r, "theme")
    }
    /// Removes Korogrub's themes that neither the menu nor a backup uses.
    fn tidy(&self) {
        let mut used = self.text(CFG) + &self.text(DEFAULTS);
        for b in self.backups() {
            for f in ["grub.cfg", "default-grub"] {
                used += &fs::read_to_string(self.at(BACKUPS).join(&b.id).join(f)).unwrap_or_default();
            }
        }
        for e in fs::read_dir(self.at(THEMES)).into_iter().flatten().flatten() {
            if let Some(name) = e.file_name().to_str().filter(|n| good_name(n) && !used.contains(&format!("/{n}/"))) {
                let _ = fs::remove_dir_all(self.at(THEMES).join(name));
            }
        }
    }

    pub fn apply(&self, r: &Request, data: &mut dyn Read) -> Result<()> {
        let _lock = self.lock()?;
        let old = context(fs::read_to_string(self.at(CFG)), CFG)?;
        if r.seen != (mark(&old), mark(&self.text(DEFAULTS))) {
            return fail("GRUB's files were changed by something else in the meantime. Reload and try again.");
        }
        if let Some(cfg) = &r.cfg {
            self.check(cfg)?;
        }
        let id = self.backup(&r.note)?;
        let mut run = || -> Result<()> {
            for t in r.theme.iter().chain(&r.more) {
                self.install(t, data)?;
            }
            if let Some(d) = &r.defaults {
                self.write(DEFAULTS, d.as_bytes())?;
            }
            let turns = r.cfg.as_ref().is_some_and(|c| c.contains("korogrub_look")) || r.state.as_ref().is_some_and(|s| !s.rotation.is_empty());
            if turns && !self.at(ENV).exists() {
                // GRUB can change this file but not make it: a title, and signs up to exactly 1024.
                let title = "# GRUB Environment Block\n";
                self.write(ENV, format!("{title}{}", "#".repeat(1024 - title.len())).as_bytes())?;
            }
            match (&r.cfg, &r.state) {
                (Some(cfg), _) => self.write(CFG, cfg.as_bytes()),
                (None, Some(state)) => {
                    let mut state = state.clone();
                    self.make(&mut state, r.classes)?;
                    self.write(STATE, &serde_json::to_vec_pretty(&state)?)
                }
                _ => fail("nothing to do"),
            }
        };
        if let Err(e) = run() {
            self.put_back(&id)?;
            let _ = fs::remove_dir_all(self.at(BACKUPS).join(&id));
            self.tidy();
            return Err(e);
        }
        self.tidy();
        Ok(())
    }
    /// grub-mkconfig, and then the user's own order and names.
    fn make(&self, state: &mut State, classes: bool) -> Result<()> {
        let temp = self.at("boot/grub/grub.cfg.korogrub-made");
        let out = context(Command::new(&self.mkconfig).arg("-o").arg(&temp).output(), "grub-mkconfig")?;
        let text = fs::read_to_string(&temp);
        let _ = fs::remove_file(&temp);
        if !out.status.success() {
            return fail(format!("grub-mkconfig failed, so nothing was changed.\n{}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let how = How { settings: false, generated: true, classes, save: false, theme: None, rotation: state.rotation.clone() };
        let text = self.world(|w| {
            let text = text?;
            menu::forget_same(&mut state.entries, &script::run(&text, w).map_err(Error::other)?.entries);
            menu::build(&text, state, how, w).map_err(Error::other)
        })?;
        self.check(&text)?;
        self.write(CFG, text.as_bytes())
    }
    /// After a new kernel, for example: runs grub-mkconfig and arranges the entries again.
    pub fn refresh(&self) -> Result<()> {
        let _lock = self.lock()?;
        if !is_generated(&self.text(CFG)) {
            return fail("this grub.cfg is written by hand: there is nothing to run again");
        }
        let mut state: State = serde_json::from_str(&self.text(STATE)).map_err(|_| Error::other("Korogrub has not arranged this menu yet"))?;
        let classes = self.text(CFG).contains("--class korogrub-");
        self.backup("running grub-mkconfig")?;
        self.make(&mut state, classes)
    }

    /// The files the window needs but may not read itself.
    pub fn read(&self) -> Result<(Copy, Vec<u8>)> {
        let mut all = Vec::new();
        for path in [CFG, ENV, DEFAULTS] {
            if let Ok(data) = fs::read(self.at(path)) {
                all.push((path.to_string(), data));
            }
        }
        let cfg = self.text(CFG);
        if let Some(theme) = self.world(|w| script::run(&cfg, w)).ok().and_then(|m| locate(&self.root, None, m.var("theme"))) {
            // Only a real theme folder: the path comes from a file, and this runs as root.
            let dir = theme.parent().and_then(|d| fs::canonicalize(d).ok()).filter(|d| theme.ends_with("theme.txt") && d.join("theme.txt").is_file());
            if let Some((dir, at)) = dir.as_ref().and_then(|d| Some((d, d.strip_prefix(fs::canonicalize(&self.root).ok()?).ok()?))) {
                for (name, data) in read_folder(dir)? {
                    all.push((format!("{}/{name}", at.display()), data));
                }
            }
        }
        let copy = Copy { files: all.iter().map(|(n, d)| (n.clone(), d.len())).collect() };
        Ok((copy, all.into_iter().flat_map(|f| f.1).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Look;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn system(name: &str, cfg: &str) -> (System, Temp) {
        let root = std::env::temp_dir().join(format!("korogrub-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["boot/grub/themes", "etc/default"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join(CFG), cfg).unwrap();
        fs::set_permissions(root.join(CFG), fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(root.join(DEFAULTS), "GRUB_TIMEOUT=5\n").unwrap();
        let mk = root.join("mkconfig");
        fs::write(root.join("made"), cfg).unwrap();
        fs::write(&mk, format!("#!/bin/sh\n[ -f {0}/broken ] && {{ echo oh no >&2; exit 1; }}\ncat {0}/made >\"$2\"\n", root.display())).unwrap();
        fs::set_permissions(&mk, fs::Permissions::from_mode(0o755)).unwrap();
        (System { root: root.clone(), mkconfig: mk }, Temp(root))
    }
    fn request(s: &System) -> Request {
        Request { seen: (mark(&s.text(CFG)), mark(&s.text(DEFAULTS))), cfg: None, defaults: None, state: None, classes: false, theme: None, more: vec![], note: "test".into() }
    }
    const HAND: &str = include_str!("../tests/data/handwritten.cfg");
    const MADE: &str = include_str!("../tests/data/generated.cfg");

    #[test]
    fn applies_and_goes_back() {
        let (s, _t) = system("hand", HAND);
        let new = format!("{HAND}set timeout=1 # /korogrub-aa/\n");
        let r = Request { cfg: Some(new.clone()), theme: Some(Theme { name: "korogrub-aa".into(), files: vec![("theme.txt".into(), 2), ("icons/a.png".into(), 3)] }), ..request(&s) };
        s.apply(&r, &mut &b"hiabc"[..]).unwrap();
        assert_eq!(s.text(CFG), new);
        assert_eq!(fs::metadata(s.at(CFG)).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(s.text("boot/grub/themes/korogrub-aa/icons/a.png"), "abc");
        let first = s.backups().pop().unwrap();
        s.restore(&first.id).unwrap();
        assert_eq!(s.text(CFG), HAND);
        assert_eq!(s.backups().len(), 2);
        // Still needed to undo the undo.
        assert!(s.at("boot/grub/themes/korogrub-aa").exists());
    }
    #[test]
    fn refuses_what_would_break() {
        let (s, _t) = system("refuse", HAND);
        assert!(s.apply(&Request { cfg: Some("menuentry {".into()), ..request(&s) }, &mut &b""[..]).is_err());
        let evil = Theme { name: "korogrub-x".into(), files: vec![("../../../etc/x".into(), 1)] };
        assert!(s.apply(&Request { cfg: Some(HAND.into()), theme: Some(evil), ..request(&s) }, &mut &b"x"[..]).is_err());
        let evil = Theme { name: "../x".into(), files: vec![] };
        assert!(s.apply(&Request { cfg: Some(HAND.into()), theme: Some(evil), ..request(&s) }, &mut &b""[..]).is_err());
        let r = request(&s);
        fs::write(s.at(CFG), "set timeout=9\n").unwrap();
        assert!(s.apply(&Request { cfg: Some(HAND.into()), ..r }, &mut &b""[..]).unwrap_err().to_string().contains("in the meantime"));
        assert_eq!(s.text(CFG), "set timeout=9\n");
        assert!(s.backups().is_empty() && fs::read_dir(s.at(THEMES)).unwrap().next().is_none());
    }
    #[test]
    fn mkconfig_and_its_failure() {
        let (s, _t) = system("made", MADE);
        let mut state = s.world(|w| menu::read(MADE, w, true)).unwrap();
        assert!(matches!(state.look, Look::Plain { .. }));
        state.entries[0].title = "Mine".into();
        let r = Request { state: Some(state), defaults: Some("GRUB_TIMEOUT=2\n".into()), ..request(&s) };
        fs::write(s.at("broken"), "").unwrap();
        assert!(s.apply(&r, &mut &b""[..]).unwrap_err().to_string().contains("oh no"));
        assert_eq!((s.text(CFG).as_str(), s.text(DEFAULTS).as_str()), (MADE, "GRUB_TIMEOUT=5\n"));
        assert!(!s.at(STATE).exists());
        fs::remove_file(s.at("broken")).unwrap();
        s.apply(&r, &mut &b""[..]).unwrap();
        assert!(s.text(CFG).contains("menuentry 'Mine'"));
        fs::write(s.at("made"), MADE.replace("Windows Boot Manager", "Windows 12")).unwrap();
        s.refresh().unwrap();
        assert!(s.text(CFG).contains("menuentry 'Mine'") && s.text(CFG).contains("Windows 12"));
        let (copy, data) = s.read().unwrap();
        assert_eq!(copy.files[0].1, s.text(CFG).len());
        assert!(data.starts_with(b"#\n# DO NOT"));
    }
}
