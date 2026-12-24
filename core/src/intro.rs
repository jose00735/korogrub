//! What appears after GRUB: the start-up intros of Koroarch (videos with sound, played from the start-up files by
//! `koroarch-player`), and the Plymouth theme that stands in when no intro can play.
//! Everything that changes the system is in `Intros::apply` and `Intros::restore`. They run as root in the helper.
use crate::files::mark;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Error, Read, Result};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub const CLIPS: &str = "usr/share/koroarch/intros";
pub const SETTINGS: &str = "usr/share/koroarch/intros/settings";
/// Where `koroarch-intros remove` puts them too, so both programs agree on what is switched off.
pub const OFF: &str = "var/lib/koroarch/removed-intros";
pub const PLAN: &str = "etc/korogrub/intros.json";
pub const ORIGINALS: &str = "var/lib/korogrub/originals";
const SAVED: &str = "var/lib/korogrub/intro-backups";
pub const PLYMOUTH: &str = "etc/plymouth/plymouthd.conf";
pub const THEMES: &str = "usr/share/plymouth/themes";
const PLAYER: &str = "usr/local/bin/koroarch-player";
const HOOK: &str = "etc/initcpio/install/koroarch-intro";
pub const UNIT: &str = "etc/systemd/system/koroarch-intro.service";
const NEXT: &str = "etc/systemd/system/koroarch-intro-next.service.d/korogrub.conf";
const WAIT: &str = "etc/systemd/system/koroarch-intro-wait.service.d/korogrub.conf";
const OLD: &str = "xbox-intro-video.service";
const OLD_LINK: &str = "etc/systemd/system/graphical.target.wants/xbox-intro-video.service";
/// All chosen intros as one video, for "in a row".
pub const ROW: &str = "korogrub-row";
/// The player ends after 45 seconds, whatever happens; the screen and the sound card need some of them.
const PATIENCE: f64 = 30.0;
pub const LONGEST: f64 = 180.0;

/// The part of a video that is used, and how. The original stays as it is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Cut {
    pub from: f64,
    /// 0 is the end.
    pub to: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    /// 1 leaves it as it is.
    pub volume: f64,
    /// "own", "none", or the path of a sound or video file.
    pub sound: String,
}
impl Default for Cut {
    fn default() -> Cut {
        Cut { from: 0.0, to: 0.0, fade_in: 0.0, fade_out: 0.0, volume: 1.0, sound: "own".into() }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Clip {
    pub name: String,
    pub title: String,
    pub on: bool,
    pub cut: Cut,
    /// The video it is made from, when that is not the installed one.
    pub source: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Plan {
    /// one, random, order (one at each start) or row (all of them at every start)
    pub mode: String,
    /// The one that plays in the mode "one".
    pub one: String,
    pub clips: Vec<Clip>,
}
impl Default for Plan {
    fn default() -> Plan {
        Plan { mode: "random".into(), one: String::new(), clips: Vec::new() }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Start {
    pub plan: Plan,
    /// Whether intros play at all.
    pub on: bool,
    pub sound: bool,
    pub volume: u32,
    /// Seconds to wait for the sound card.
    pub wait: f64,
    /// The Plymouth theme.
    pub theme: String,
    /// The Xbox intro from before Koroarch's player still starts too.
    pub old: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Files {
    pub name: String,
    pub files: Vec<(String, usize)>,
}
/// What the window wants. The bytes follow: first the clips, then the themes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub seen: String,
    pub start: Start,
    /// New or changed videos: name and size.
    pub clips: Vec<(String, usize)>,
    pub themes: Vec<Files>,
    /// Seconds of the longest thing that will play.
    pub length: f64,
    pub note: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub time: u64,
    pub note: String,
    /// The settings and units that existed.
    files: Vec<String>,
    old: bool,
}

pub struct Intros {
    pub root: PathBuf,
}

fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::other(text.into()))
}
pub fn good_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 60 && !n.starts_with('-') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
fn value(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(|l| l.trim().strip_prefix(key)?.trim_start().strip_prefix('=')).next_back().map(|v| v.trim().to_string())
}
/// Changes one line "key=value" and leaves everything else.
pub fn with(text: &str, key: &str, new: &str) -> String {
    let mut done = false;
    let mut out: Vec<String> = text.lines().map(|l| {
        if l.trim().strip_prefix(key).is_some_and(|r| r.trim_start().starts_with('=')) {
            done = true;
            format!("{key}={new}")
        } else {
            l.to_string()
        }
    }).collect();
    if !done {
        out.push(format!("{key}={new}"));
    }
    out.join("\n") + "\n"
}
/// The line HOOKS with or without the intros.
fn hooks(text: &str, on: bool) -> String {
    let lines: Vec<String> = text.lines().map(|l| {
        if !l.starts_with("HOOKS=") {
            return l.to_string();
        }
        let l = l.replace(" koroarch-intro", "").replace("koroarch-intro ", "");
        if on { l.replacen("systemd", "systemd koroarch-intro", 1) } else { l }
    }).collect();
    lines.join("\n") + "\n"
}
/// The service of the player. A long row needs one that ignores the player's own alarm; systemd watches instead.
pub fn unit(text: &str, length: f64) -> String {
    const PLAIN: &str = "ExecStart=@/usr/bin/koroarch-player @koroarch-player play";
    let mut out: String = text.lines().filter(|l| !l.starts_with("RuntimeMaxSec=") && !l.starts_with("# Korogrub:")).map(|l| if l.starts_with("ExecStart=") { PLAIN } else { l }.to_string() + "\n").collect();
    if length > PATIENCE {
        out = out.replace(PLAIN, &format!("# Korogrub: several intros in a row are longer than the player allows by itself.\nExecStart=/bin/sh -c 'trap \"\" ALRM; exec -a @koroarch-player /usr/bin/koroarch-player play'\nRuntimeMaxSec={}", length as u64 + 30));
    }
    out
}

impl Intros {
    fn at(&self, p: &str) -> PathBuf {
        self.root.join(p)
    }
    fn text(&self, p: &str) -> String {
        fs::read_to_string(self.at(p)).unwrap_or_default()
    }
    pub fn there(&self) -> bool {
        self.at(PLAYER).exists() && self.at(HOOK).exists()
    }
    fn names(&self, dir: &str) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(self.at(dir)).into_iter().flatten().flatten().filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".mp4")?.to_string())).collect();
        all.sort();
        all
    }
    /// The file whose HOOKS count: the last one in mkinitcpio.conf.d that has them.
    fn hooks_file(&self) -> String {
        let mut list: Vec<String> = fs::read_dir(self.at("etc/mkinitcpio.conf.d")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".conf")).map(|n| format!("etc/mkinitcpio.conf.d/{n}")).collect();
        list.sort();
        list.into_iter().rev().find(|f| self.text(f).lines().any(|l| l.starts_with("HOOKS="))).unwrap_or("etc/mkinitcpio.conf".into())
    }
    /// The installed video of an intro, or the one from before its first change.
    pub fn file(&self, name: &str, original: bool) -> Option<PathBuf> {
        let dirs: &[&str] = if original { &[ORIGINALS, CLIPS, OFF] } else { &[CLIPS, OFF] };
        dirs.iter().map(|d| self.at(d).join(format!("{name}.mp4"))).find(|p| p.exists())
    }

    pub fn read(&self) -> Start {
        let mut plan: Plan = serde_json::from_str(&self.text(PLAN)).unwrap_or_default();
        let (on, off) = (self.names(CLIPS), self.names(OFF));
        let row = on.iter().any(|n| n == ROW);
        let conf = self.text(&self.hooks_file());
        let playing = self.there() && conf.lines().any(|l| l.starts_with("HOOKS=") && l.contains("koroarch-intro"));
        // While the intros are switched off there is no video of the row, but it is still what was chosen.
        let resting = plan.mode == "row" && !playing;
        plan.clips.retain(|c| on.contains(&c.name) || off.contains(&c.name));
        for c in &mut plan.clips {
            // koroarch-intros may have moved it.
            if !row && !resting {
                c.on = on.contains(&c.name);
            }
            // The file it came from may be gone; what is installed is complete by itself.
            if c.source.as_ref().is_some_and(|s| !Path::new(s).exists()) {
                (c.source, c.cut) = (None, Cut::default());
            }
        }
        for (list, state) in [(&on, true), (&off, false)] {
            for n in list.iter().filter(|n| *n != ROW) {
                if !plan.clips.iter().any(|c| c.name == *n) {
                    plan.clips.push(Clip { name: n.clone(), title: title(n), on: state, ..Clip::default() });
                }
            }
        }
        if plan.mode == "row" && !row && !resting {
            plan.mode = "random".into();
        }
        if !plan.clips.iter().any(|c| c.name == plan.one) {
            plan.one = plan.clips.first().map(|c| c.name.clone()).unwrap_or_default();
        }
        let s = self.text(SETTINGS);
        Start {
            plan,
            on: playing,
            sound: value(&s, "sound").is_none_or(|v| v != "0"),
            volume: value(&s, "volume").and_then(|v| v.parse().ok()).unwrap_or(60).min(100),
            wait: value(&s, "wait").and_then(|v| v.parse().ok()).unwrap_or(3.0),
            theme: value(&self.text(PLYMOUTH), "Theme").unwrap_or_else(|| value(&self.text("usr/share/plymouth/plymouthd.defaults"), "Theme").unwrap_or_default()),
            old: self.at(OLD_LINK).is_symlink(),
        }
    }
    /// Changes when anything here was changed by something else.
    pub fn seen(&self) -> String {
        let list = |d: &str| self.names(d).iter().map(|n| format!("{n} {}\n", fs::metadata(self.at(d).join(format!("{n}.mp4"))).map_or(0, |m| m.len()))).collect::<String>();
        mark(&[self.text(PLAN), self.text(SETTINGS), self.text(&self.hooks_file()), self.text(PLYMOUTH), self.text(UNIT), list(CLIPS), list(OFF), format!("{}", self.at(OLD_LINK).is_symlink())].join("\0"))
    }
    /// What the start-up files contain. When it changes, they have to be made again.
    fn inside(&self) -> String {
        use std::os::unix::fs::MetadataExt;
        let clips: String = self.names(CLIPS).iter().map(|n| fs::metadata(self.at(CLIPS).join(format!("{n}.mp4"))).map_or(String::new(), |m| format!("{n} {} {}\n", m.len(), m.ino()))).collect();
        [clips, self.text(SETTINGS), self.text(&self.hooks_file()), self.text(PLYMOUTH), self.text(UNIT)].join("\0")
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let to = self.at(path);
        fs::create_dir_all(to.parent().expect("has a folder"))?;
        let temp = to.with_extension("korogrub-new");
        let run = || {
            fs::write(&temp, data)?;
            fs::File::open(&temp)?.sync_all()?;
            fs::rename(&temp, &to)
        };
        run().map_err(|e| {
            let _ = fs::remove_file(&temp);
            Error::new(e.kind(), format!("/{path}: {e}"))
        })
    }
    /// Writes a file or, with nothing to say, removes it.
    fn put(&self, path: &str, text: Option<String>) -> Result<()> {
        match text {
            Some(t) if t != self.text(path) || !self.at(path).exists() => self.write(path, t.as_bytes()),
            None if self.at(path).exists() => {
                fs::remove_file(self.at(path))?;
                // Only when it is empty.
                let _ = fs::remove_dir(self.at(path).parent().expect("has a folder"));
                Ok(())
            }
            _ => Ok(()),
        }
    }
    /// The same video in another place, without using space twice when that is possible.
    fn link(from: &Path, to: &Path) -> Result<()> {
        fs::create_dir_all(to.parent().expect("has a folder"))?;
        let _ = fs::remove_file(to);
        fs::hard_link(from, to).or_else(|_| fs::copy(from, to).map(drop))
    }
    fn run(&self, program: &str, args: &[&str]) -> Result<()> {
        if self.root != Path::new("/") {
            return Ok(()); // a test folder: there is no system to change
        }
        let out = Command::new(program).args(args).output().map_err(|e| Error::new(e.kind(), format!("{program}: {e}")))?;
        if out.status.success() { return Ok(()) }
        let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        let lines: Vec<&str> = text.lines().filter(|l| l.contains("ERROR") || l.contains("rror:")).collect();
        fail(format!("{program}: {}", if lines.is_empty() { text.trim().to_string() } else { lines.join("\n") }))
    }

    // ---- backups ----
    fn kept(&self) -> Vec<String> {
        vec![PLAN.into(), SETTINGS.into(), self.hooks_file(), PLYMOUTH.into(), UNIT.into(), NEXT.into(), WAIT.into()]
    }
    pub fn backups(&self) -> Vec<Saved> {
        let mut all: Vec<Saved> = fs::read_dir(self.at(SAVED)).into_iter().flatten().flatten().filter_map(|e| serde_json::from_slice(&fs::read(e.path().join("about.json")).ok()?).ok()).collect();
        all.sort_by(|a, b| (b.time, &b.id).cmp(&(a.time, &a.id)));
        all
    }
    fn backup(&self, note: &str) -> Result<Saved> {
        let base = self.at(SAVED);
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let id = (0..).map(|n| if n == 0 { time.to_string() } else { format!("{time}-{n}") }).find(|id| !base.join(id).exists()).expect("endless");
        let dir = base.join(&id);
        let files: Vec<String> = self.kept().into_iter().filter(|f| self.at(f).exists()).collect();
        for f in &files {
            fs::create_dir_all(dir.join(f).parent().expect("has a folder"))?;
            fs::copy(self.at(f), dir.join(f))?;
        }
        for d in [CLIPS, OFF, ORIGINALS] {
            for n in self.names(d) {
                let f = format!("{d}/{n}.mp4");
                Self::link(&self.at(&f), &dir.join(&f))?;
            }
        }
        let about = Saved { id, time, note: note.into(), files, old: self.at(OLD_LINK).is_symlink() };
        fs::write(dir.join("about.json"), serde_json::to_vec(&about)?)?;
        for old in self.backups().iter().skip(12).rev().skip(1) {
            let _ = fs::remove_dir_all(base.join(&old.id));
        }
        Ok(about)
    }
    fn put_back(&self, b: &Saved) -> Result<()> {
        let dir = self.at(SAVED).join(&b.id);
        for f in b.files.iter().cloned().chain(self.kept()).collect::<std::collections::BTreeSet<_>>() {
            if b.files.contains(&f) { self.write(&f, &fs::read(dir.join(&f))?)? } else { self.put(&f, None)? }
        }
        for d in [CLIPS, OFF, ORIGINALS] {
            let then = Intros { root: dir.clone() }.names(d);
            for n in self.names(d).iter().filter(|n| !then.contains(n)) {
                fs::remove_file(self.at(d).join(format!("{n}.mp4")))?;
            }
            for n in then {
                let f = format!("{d}/{n}.mp4");
                Self::link(&dir.join(&f), &self.at(&f))?;
            }
        }
        self.old(b.old)?;
        let _ = self.run("systemctl", &["daemon-reload"]);
        Ok(())
    }
    fn lock(&self) -> Result<fs::File> {
        fs::create_dir_all(self.at(SAVED))?;
        let f = fs::File::create(self.at(SAVED).join(".lock"))?;
        for _ in 0..20 {
            if f.try_lock().is_ok() {
                return Ok(f);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        fail("Korogrub is already changing something")
    }
    fn old(&self, on: bool) -> Result<()> {
        if on == self.at(OLD_LINK).is_symlink() || !self.at(&format!("etc/systemd/system/{OLD}")).exists() {
            return Ok(());
        }
        if self.root != Path::new("/") {
            return if on { std::os::unix::fs::symlink(format!("/etc/systemd/system/{OLD}"), self.at(OLD_LINK)) } else { fs::remove_file(self.at(OLD_LINK)) };
        }
        self.run("systemctl", &["--root=/", if on { "enable" } else { "disable" }, OLD])
    }

    // ---- changes ----
    pub fn restore(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let Some(b) = self.backups().into_iter().find(|b| b.id == id) else { return fail("that backup does not exist") };
        let now = self.backup("going back")?;
        self.safely(&now, || self.put_back(&b))
    }
    /// Does something, makes the start-up files again if that is needed, and undoes all of it when a step fails.
    fn safely(&self, now: &Saved, work: impl FnOnce() -> Result<()>) -> Result<()> {
        let was = self.inside();
        let images = self.images();
        let keep = self.at("var/lib/korogrub/old-images");
        let done = (|| {
            work()?;
            if self.inside() == was {
                return Ok(());
            }
            let _ = fs::remove_dir_all(&keep);
            fs::create_dir_all(&keep)?;
            for i in &images {
                fs::copy(i, keep.join(i.file_name().expect("a file")))?;
            }
            self.run("mkinitcpio", &["-P"])?;
            self.verify(&images)
        })();
        let result = done.or_else(|e| {
            let mut text = e.to_string();
            if let Err(e) = self.put_back(now) {
                text += &format!("\nGoing back failed too: {e}");
            }
            for i in &images {
                let old = keep.join(i.file_name().expect("a file"));
                if old.exists() && let Err(e) = fs::copy(&old, i) {
                    text += &format!("\n{}: {e}. A copy is in {}", i.display(), old.display());
                    return fail(text);
                }
            }
            let _ = fs::remove_dir_all(self.at(SAVED).join(&now.id));
            fail(format!("{text}\nEverything is as it was before."))
        });
        if result.is_ok() || !keep.exists() || result.as_ref().is_err_and(|e| e.to_string().ends_with("before.")) {
            let _ = fs::remove_dir_all(&keep);
        }
        result
    }
    fn images(&self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = fs::read_dir(self.at("boot")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("initramfs-") && n.ends_with(".img"))).collect();
        all.sort();
        all
    }
    /// The files that GRUB loads must really contain what was asked for.
    fn verify(&self, images: &[PathBuf]) -> Result<()> {
        if self.root != Path::new("/") {
            return Ok(());
        }
        let s = self.read();
        for i in images {
            let out = Command::new("lsinitcpio").arg("-l").arg(i).output()?;
            let list = String::from_utf8_lossy(&out.stdout);
            let has = |p: &str| list.lines().any(|l| l.trim_start_matches('/') == p);
            if !out.status.success() || !has("usr/lib/systemd/systemd") {
                return fail(format!("{} is not complete", i.display()));
            }
            if s.on {
                for f in std::iter::once("usr/bin/koroarch-player".to_string()).chain(self.names(CLIPS).iter().map(|n| format!("{CLIPS}/{n}.mp4"))) {
                    if !has(&f) {
                        return fail(format!("{} does not contain {f}", i.display()));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn apply(&self, c: &Change, data: &mut dyn Read) -> Result<()> {
        let _lock = self.lock()?;
        let s = &c.start;
        if c.seen != self.seen() {
            return fail("The intros were changed by something else in the meantime. Reload and try again.");
        }
        if !["one", "random", "order", "row"].contains(&s.plan.mode.as_str()) || s.plan.clips.iter().any(|x| !good_name(&x.name) || x.name == ROW) {
            return fail("bad request");
        }
        let playing = match s.plan.mode.as_str() { "one" => s.plan.clips.iter().any(|x| x.name == s.plan.one && x.on), _ => s.plan.clips.iter().any(|x| x.on) };
        if s.on && !playing {
            return fail("Choose at least one intro, or switch the intros off.");
        }
        if s.on && !(0.1..=LONGEST).contains(&c.length) {
            return fail(format!("The intros may last {LONGEST} seconds at most."));
        }
        if !good_name(&s.theme) || c.themes.iter().any(|t| !t.name.starts_with("korogrub-") || !good_name(&t.name)) {
            return fail("bad theme name");
        }
        let now = self.backup(&c.note)?;
        self.safely(&now, || self.change(c, data))?;
        // Only what is chosen for the next start can still fail, and then the player chooses by itself.
        let _ = self.next();
        Ok(())
    }
    fn change(&self, c: &Change, data: &mut dyn Read) -> Result<()> {
        let s = &c.start;
        let row = s.plan.mode == "row" && s.on;
        let incoming = self.at("var/lib/korogrub/incoming");
        let _ = fs::remove_dir_all(&incoming);
        fs::create_dir_all(&incoming)?;
        for (name, len) in &c.clips {
            if !(good_name(name) && (name == ROW || s.plan.clips.iter().any(|x| x.name == *name))) {
                return fail("bad name of an intro");
            }
            let file = incoming.join(format!("{name}.mp4"));
            let mut f = fs::File::create(&file)?;
            if std::io::copy(&mut data.take(*len as u64), &mut f)? != *len as u64 {
                return fail("a video did not arrive completely");
            }
            f.sync_all()?;
            // The player itself says whether it can play it.
            self.run("koroarch-player", &["bench", file.to_str().unwrap_or("")]).map_err(|_| Error::other(format!("The start-up player cannot play {name}.")))?;
        }
        for t in &c.themes {
            let to = self.at(THEMES).join(&t.name);
            let temp = self.at(THEMES).join(format!("{}.new", t.name));
            let _ = fs::remove_dir_all(&temp);
            for (name, len) in &t.files {
                let path = Path::new(name);
                if name.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
                    return fail("bad file name in the theme");
                }
                fs::create_dir_all(temp.join(path).parent().expect("inside"))?;
                if std::io::copy(&mut data.take(*len as u64), &mut fs::File::create(temp.join(path))?)? != *len as u64 {
                    return fail("the theme did not arrive completely");
                }
            }
            let _ = fs::remove_dir_all(&to);
            fs::rename(&temp, &to)?;
        }
        if !self.at(THEMES).join(&s.theme).join(format!("{}.plymouth", s.theme)).exists() {
            return fail(format!("There is no Plymouth theme {}.", s.theme));
        }

        // Removed ones stay in the backup.
        for d in [CLIPS, OFF, ORIGINALS] {
            for n in self.names(d).iter().filter(|n| !s.plan.clips.iter().any(|x| x.name == **n) && !(row && *n == ROW)) {
                fs::remove_file(self.at(d).join(format!("{n}.mp4")))?;
            }
        }
        for x in &s.plan.clips {
            let (to, other) = if x.on && !row { (CLIPS, OFF) } else { (OFF, CLIPS) };
            let (to, other) = (self.at(to).join(format!("{}.mp4", x.name)), self.at(other).join(format!("{}.mp4", x.name)));
            let new = incoming.join(format!("{}.mp4", x.name));
            fs::create_dir_all(to.parent().expect("has a folder"))?;
            if new.exists() {
                let first = self.at(ORIGINALS).join(format!("{}.mp4", x.name));
                if let Some(old) = self.file(&x.name, false).filter(|_| !first.exists() && x.source.is_none()) {
                    Self::link(&old, &first)?;
                }
                let _ = fs::remove_file(&other);
                move_file(&new, &to)?;
            } else if !to.exists() {
                if !other.exists() {
                    return fail(format!("The video of {} is missing.", x.title));
                }
                move_file(&other, &to)?;
            } else {
                let _ = fs::remove_file(&other);
            }
        }
        if row {
            let new = incoming.join(format!("{ROW}.mp4"));
            let to = self.at(CLIPS).join(format!("{ROW}.mp4"));
            if new.exists() {
                move_file(&new, &to)?;
            } else if !to.exists() {
                return fail("The video with all intros is missing.");
            }
        }
        let _ = fs::remove_dir_all(&incoming);

        self.put(PLAN, Some(serde_json::to_string_pretty(&s.plan)?))?;
        self.put(PLYMOUTH, Some(with(&match self.text(PLYMOUTH) { t if t.is_empty() => "[Daemon]\n".to_string(), t => t }, "Theme", &s.theme)))?;
        if self.there() {
            let mut t = self.text(SETTINGS);
            for (k, v) in [("sound", (s.sound as u8).to_string()), ("volume", s.volume.min(100).to_string()), ("wait", s.wait.clamp(0.0, 10.0).to_string())] {
                if value(&t, k).as_deref() != Some(&v) {
                    t = with(&t, k, &v);
                }
            }
            self.put(SETTINGS, Some(t))?;
            let file = self.hooks_file();
            let conf = self.text(&file);
            if s.on != conf.lines().any(|l| l.starts_with("HOOKS=") && l.contains("koroarch-intro")) {
                if !conf.lines().any(|l| l.starts_with("HOOKS=") && l.contains("systemd")) {
                    return fail("The start-up files of this computer do not use systemd, which the intros need.");
                }
                self.put(&file, Some(hooks(&conf, s.on)))?;
                self.run("systemctl", &["--root=/", if s.on { "enable" } else { "disable" }, "koroarch-intro-wait.service", "koroarch-intro-next.service"])?;
            }
            let u = self.text(UNIT);
            let length = if s.on { c.length } else { 0.0 };
            if (length > PATIENCE) != u.contains("# Korogrub:") || length > PATIENCE {
                self.put(UNIT, Some(unit(&u, length)))?;
            }
            // If Korogrub is removed, Koroarch goes on by itself.
            self.put(NEXT, (s.plan.mode == "one" || s.plan.mode == "order").then(|| "# Written by Korogrub: which intro comes next.\n[Service]\nExecStart=\nExecStart=/bin/sh -c 'if [ -x /usr/lib/korogrub/korogrub-helper ]; then exec /usr/lib/korogrub/korogrub-helper intro-next; fi; exec /usr/local/bin/koroarch-intros shuffle'\n".into()))?;
            self.put(WAIT, (length > PATIENCE).then(|| {
                let n = length as u64 + 15;
                format!("# Written by Korogrub: the intros in a row are longer than usual.\n[Service]\nExecStart=\nExecStart=/bin/sh -c 'p=$$(cat /run/koroarch-intro/playing) && exec timeout {n} tail -s 0.05 --pid=\"$$p\" -f /dev/null'\nTimeoutStartSec={}\n", n + 5)
            }))?;
        }
        self.old(s.old)?;
        let _ = self.run("systemctl", &["daemon-reload"]);
        Ok(())
    }
    /// Which intro comes at the next start. Runs once after every start, and after a change.
    pub fn next(&self) -> Result<String> {
        let s = self.read();
        let playing = fs::read_to_string("/run/koroarch-intro/name").unwrap_or_default();
        match choose(&s.plan, playing.trim().trim_end_matches(".mp4")) {
            Some(n) => self.run("koroarch-intros", &["next", &n]).map(|()| n),
            None if s.plan.mode == "random" => self.run("koroarch-intros", &["shuffle"]).map(|()| String::new()),
            None => Ok(String::new()),
        }
    }
    /// Only for the next start.
    pub fn play_next(&self, name: &str) -> Result<()> {
        if !self.names(CLIPS).iter().any(|n| n == name) {
            return fail("That intro is not installed or is switched off.");
        }
        self.run("koroarch-intros", &["next", name])
    }
}
/// The name of the next one, when the plan decides it.
pub fn choose(plan: &Plan, playing: &str) -> Option<String> {
    let on: Vec<&Clip> = plan.clips.iter().filter(|c| c.on).collect();
    match plan.mode.as_str() {
        "one" => Some(plan.one.clone()).filter(|n| on.iter().any(|c| c.name == *n)),
        "order" => on.get(on.iter().position(|c| c.name == playing).map_or(0, |n| (n + 1) % on.len())).map(|c| c.name.clone()),
        _ => None,
    }
}
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if fs::rename(from, to).is_err() {
        // Another disk.
        let temp = to.with_extension("korogrub-new");
        fs::copy(from, &temp)?;
        fs::rename(&temp, to)?;
        fs::remove_file(from)?;
    }
    fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o644))
}
fn title(name: &str) -> String {
    match name {
        "ps1" => "PlayStation".into(),
        "ps2" => "PlayStation 2".into(),
        "xbox" => "Xbox".into(),
        n => { let n = n.replace(['-', '_'], " "); n[..1].to_uppercase() + &n[1..] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    const SERVICE: &str = "[Service]\nType=notify\nExecStart=@/usr/bin/koroarch-player @koroarch-player play\nNice=-10\n";
    fn system(name: &str) -> (Intros, Temp) {
        let root = std::env::temp_dir().join(format!("korogrub-intro-{name}-{}", std::process::id()));
        let i = Intros { root: root.clone() };
        for (f, t) in [("ps1.mp4", "one"), ("ps2.mp4", "two"), ("xbox.mp4", "three"), ("settings", "# mine\nsound=1\n# loud\nvolume=60\nwait=3\n")] {
            i.write(&format!("{CLIPS}/{f}"), t.as_bytes()).unwrap();
        }
        for (f, t) in [(PLAYER, ""), (HOOK, ""), (UNIT, SERVICE), (PLYMOUTH, "[Daemon]\nTheme=ember\nUseSimpledrm=1\n"), ("etc/mkinitcpio.conf", "HOOKS=(base udev)\n"), ("etc/mkinitcpio.conf.d/k.conf", "HOOKS=(base systemd koroarch-intro plymouth)\n"),
            (&format!("{THEMES}/ember/ember.plymouth"), ""), (&format!("{THEMES}/other/other.plymouth"), "")] {
            i.write(f, t.as_bytes()).unwrap();
        }
        (i, Temp(root))
    }
    fn change(i: &Intros, start: Start) -> Change {
        Change { seen: i.seen(), start, clips: vec![], themes: vec![], length: 12.0, note: "test".into() }
    }

    #[test]
    fn reads_and_changes_and_goes_back() {
        let (i, _t) = system("a");
        let first = i.read();
        assert_eq!((first.on, first.volume, first.sound, first.theme.as_str(), first.plan.mode.as_str()), (true, 60, true, "ember", "random"));
        assert_eq!(first.plan.clips.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["PlayStation", "PlayStation 2", "Xbox"]);
        let inside = i.inside();

        let mut s = first.clone();
        s.volume = 35;
        s.theme = "other".into();
        s.plan.mode = "order".into();
        s.plan.clips.swap(0, 2);
        s.plan.clips[1].on = false; // ps2
        s.plan.clips[2].cut.from = 1.0; // ps1, sent again
        let c = Change { clips: vec![("ps1".into(), 3)], ..change(&i, s.clone()) };
        i.apply(&c, &mut &b"ONE"[..]).unwrap();
        assert_eq!(i.read(), s);
        assert_eq!(i.text(SETTINGS), "# mine\nsound=1\n# loud\nvolume=35\nwait=3\n");
        assert_eq!(i.text(&format!("{CLIPS}/ps1.mp4")), "ONE");
        assert_eq!(fs::read_to_string(i.file("ps1", true).unwrap()).unwrap(), "one");
        assert!(i.file("ps2", false).unwrap().starts_with(i.at(OFF)));
        assert!(i.text(NEXT).contains("intro-next"));
        assert!(i.apply(&c, &mut &b"ONE"[..]).is_err(), "made for an older state");

        i.restore(&i.backups().last().unwrap().id).unwrap();
        assert_eq!((i.read(), i.text(UNIT).as_str()), (first, SERVICE));
        assert_eq!(i.text(&format!("{CLIPS}/ps1.mp4")), "one");
        assert!(!i.at(NEXT).exists() && !i.at(PLAN).exists() && i.names(ORIGINALS).is_empty());
        assert_eq!(i.inside().split('\0').skip(1).collect::<Vec<_>>(), inside.split('\0').skip(1).collect::<Vec<_>>());
    }
    #[test]
    fn in_a_row() {
        let (i, _t) = system("b");
        let first = i.read();
        let mut s = first.clone();
        s.plan.mode = "row".into();
        assert!(i.apply(&change(&i, s.clone()), &mut &b""[..]).unwrap_err().to_string().contains("missing"));
        assert_eq!(i.read(), first, "a failure changes nothing");
        assert!(i.backups().is_empty());
        let c = Change { clips: vec![(ROW.into(), 3)], length: 40.2, ..change(&i, s.clone()) };
        i.apply(&c, &mut &b"all"[..]).unwrap();
        assert_eq!(i.names(CLIPS), [ROW]);
        assert_eq!(i.read(), s);
        assert!(i.text(UNIT).contains("RuntimeMaxSec=70") && i.text(WAIT).contains("timeout 55"));
        // And back to one at a time: the unit is the old one again.
        s.plan.mode = "random".into();
        i.apply(&change(&i, s.clone()), &mut &b""[..]).unwrap();
        assert_eq!((i.names(CLIPS).len(), i.text(UNIT).as_str(), i.at(WAIT).exists()), (3, SERVICE, false));
    }
    #[test]
    fn off_and_refusals() {
        let (i, _t) = system("c");
        let mut s = i.read();
        s.on = false;
        i.apply(&change(&i, s.clone()), &mut &b""[..]).unwrap();
        assert_eq!(i.text("etc/mkinitcpio.conf.d/k.conf"), "HOOKS=(base systemd plymouth)\n");
        s.on = true;
        i.apply(&change(&i, s.clone()), &mut &b""[..]).unwrap();
        assert_eq!(i.text("etc/mkinitcpio.conf.d/k.conf"), "HOOKS=(base systemd koroarch-intro plymouth)\n");
        // A row that is chosen while nothing plays is still chosen later.
        let mut r = s.clone();
        (r.on, r.plan.mode, r.plan.clips[1].on) = (false, "row".into(), false);
        i.apply(&change(&i, r.clone()), &mut &b""[..]).unwrap();
        assert_eq!(i.read(), r);
        r.on = true;
        i.apply(&Change { clips: vec![(ROW.into(), 3)], ..change(&i, r.clone()) }, &mut &b"all"[..]).unwrap();
        assert_eq!((i.read(), i.names(CLIPS)), (r, vec![ROW.to_string()]));
        i.apply(&change(&i, s.clone()), &mut &b""[..]).unwrap();
        for bad in ["../x", "", "a b", ROW] {
            let mut b = s.clone();
            b.plan.clips[0].name = bad.into();
            assert!(i.apply(&change(&i, b), &mut &b""[..]).is_err(), "{bad}");
        }
        let mut b = s.clone();
        b.plan.clips.iter_mut().for_each(|c| c.on = false);
        assert!(i.apply(&change(&i, b), &mut &b""[..]).is_err());
        let evil = Change { themes: vec![Files { name: "korogrub-x".into(), files: vec![("../../evil".into(), 1)] }], ..change(&i, s.clone()) };
        assert!(i.apply(&evil, &mut &b"x"[..]).is_err());
        assert_eq!(i.read(), s);
    }
    #[test]
    fn who_is_next() {
        let clip = |n: &str, on| Clip { name: n.into(), on, ..Clip::default() };
        let mut p = Plan { mode: "order".into(), one: "c".into(), clips: vec![clip("b", true), clip("a", true), clip("x", false), clip("c", true)] };
        for (now, next) in [("b", "a"), ("a", "c"), ("c", "b"), ("x", "b"), ("", "b")] {
            assert_eq!(choose(&p, now).as_deref(), Some(next));
        }
        p.mode = "one".into();
        assert_eq!(choose(&p, "b").as_deref(), Some("c"));
        p.mode = "random".into();
        assert_eq!(choose(&p, "b"), None);
    }
}
