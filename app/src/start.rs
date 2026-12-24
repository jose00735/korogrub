//! The part after GRUB: intros and Plymouth. It shows them, makes the videos, and asks the helper to install them.
use crate::Event;
use crate::api::{Answer, Shared, give, helper, ok};
use crate::film::{Facts, Part, Reel, facts, hearing, picture, sound_of};
use korogrub_core::files::{CFG, mark, read_folder};
use korogrub_core::intro::{self, Change, Clip, Cut, Files, Intros, Plan, ROW, SETTINGS, Start, THEMES, good_name};
use korogrub_core::script;
use korogrub_core::vm::{self, Machine, RealStart};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// What takes long at the moment, and how much of it is done.
static WORK: Mutex<(String, f64)> = Mutex::new((String::new(), 0.0));
fn working(what: &str, part: f64) {
    *WORK.lock().unwrap() = (what.into(), part);
}

pub fn answer(shared: &Shared, path: &str, query: &HashMap<String, String>) -> Answer {
    let q = |n: &str| query.get(n).map_or("", |s| s.as_str());
    let number = |n: &str| q(n).parse::<f64>().unwrap_or(0.0);
    let film = &shared.film;
    let intros = Intros { root: shared.host.read().unwrap().root.clone() };
    let start = || serde_json::from_str::<Start>(q("q")).map_err(|e| format!("bad request: {e}"));
    let reel = || serde_json::from_str::<Reel>(q("q")).map_err(|e| format!("bad request: {e}"));
    match path {
        "film/place" => {
            let p = [number("x"), number("y"), number("w"), number("h")].map(|v| v.round() as i32);
            film.place((p[2] > 0).then_some(p));
            give(json!({}))
        }
        "film/still" => film.still(&reel()?).and_then(|()| give(film.told())),
        "film/play" => film.play(reel()?).and_then(|()| give(film.told())),
        "film/pause" => {
            film.pause();
            shared.machine.lock().unwrap().take();
            give(film.told())
        }
        "film/clear" => {
            film.clear();
            shared.machine.lock().unwrap().take();
            give(json!({}))
        }
        "film/where" => give(film.told()),
        "film/whole" => {
            let _ = shared.proxy.send_event(Event::Whole(q("on") == "1"));
            give(json!({}))
        }
        "start/info" => info(shared, &intros),
        "start/work" => {
            let w = WORK.lock().unwrap().clone();
            give(json!({ "what": w.0, "part": w.1 }))
        }
        "start/thumb" => {
            let out = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-ss", q("t"), "-i", q("file"), "-frames:v", "1", "-vf", "scale=240:-2", "-f", "image2", "-c:v", "mjpeg", "-"]).output().map_err(|e| format!("ffmpeg: {e}"))?;
            if out.stdout.is_empty() { Err("no picture".into()) } else { Ok(ok("image/jpeg", out.stdout)) }
        }
        "start/pick" => pick(shared, q("kind")),
        "start/test" => {
            let t = test(shared, &intros, &start()?, q("what"));
            working("", 0.0);
            t
        }
        "start/apply" => {
            let r = apply(shared, &intros, start()?, q("note"));
            working("", 0.0);
            r?;
            info(shared, &intros)
        }
        "start/restore" => {
            let id = q("id");
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                return Err("bad backup".into());
            }
            working("Making the start-up files", 0.0);
            let r = if direct(&intros) { intros.restore(id).map_err(|e| e.to_string()) } else { helper(&["intro-restore", id], &[]).map(drop) };
            working("", 0.0);
            r?;
            info(shared, &intros)
        }
        "start/next" => {
            if !good_name(q("name")) {
                return Err("bad name".into());
            }
            if direct(&intros) { intros.play_next(q("name")).map_err(|e| e.to_string())? } else { helper(&["intro-play", q("name")], &[])?; }
            info(shared, &intros)
        }
        "start/theme" => {
            let dir = theme_folder(shared, &intros, q("name")).ok_or("There is no such theme.")?;
            let files = read_folder(&dir).map_err(|e| e.to_string())?;
            let texts: Vec<_> = files.iter().filter(|f| [".plymouth", ".script"].iter().any(|e| f.0.ends_with(e))).map(|f| json!({ "name": f.0, "text": String::from_utf8_lossy(&f.1) })).collect();
            let pictures: Vec<_> = files.iter().filter(|f| f.0.ends_with(".png")).map(|f| dir.join(&f.0)).collect();
            give(json!({ "files": texts, "pictures": pictures, "folder": dir }))
        }
        "start/theme-save" => {
            let name = own_theme(shared, &intros, q("name"))?;
            let dir = staged(shared).join(&name);
            let file = q("file").replace(q("name"), &name);
            if file.contains('/') || !dir.join(&file).is_file() {
                return Err("bad file name".into());
            }
            std::fs::write(dir.join(file), q("text")).map_err(|e| e.to_string())?;
            give(json!({ "name": name, "themes": themes(shared, &intros) }))
        }
        _ => Err("there is nothing here".into()),
    }
}
/// In a test folder everything happens without the helper.
fn direct(i: &Intros) -> bool {
    i.root != Path::new("/")
}

// ---- what there is ----
fn info(shared: &Shared, intros: &Intros) -> Answer {
    let start = intros.read();
    let mut clips = serde_json::Map::new();
    for c in &start.plan.clips {
        let file = source(intros, c);
        let f = file.as_ref().and_then(|f| facts(f).ok());
        clips.insert(c.name.clone(), json!({ "file": file, "facts": f }));
    }
    let next = Command::new("koroarch-player").arg("get-next").output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_string());
    let host = shared.host.read().unwrap();
    let missing = ["ffmpeg", "ffprobe", "pacat"].iter().find(|p| Command::new(p).arg(if **p == "pacat" { "--version" } else { "-version" }).stdout(Stdio::null()).stderr(Stdio::null()).status().is_err());
    give(json!({
        "there": intros.there(), "start": start, "clips": clips, "next": next, "last": last(), "themes": themes(shared, intros), "backups": intros.backups(),
        "missing": missing.map(|p| if *p == "pacat" { "sudo pacman -S --needed libpulse" } else { "sudo pacman -S --needed ffmpeg" }), "emulator": vm::missing(),
        "longest": intro::LONGEST, "rescue": rescue(&host.text(CFG).unwrap_or_default(), &host),
        "oldThere": intros.root.join("etc/systemd/system/xbox-intro-video.service").exists(),
    }))
}
/// The video an intro is made from.
fn source(intros: &Intros, c: &Clip) -> Option<PathBuf> {
    c.source.as_ref().map(PathBuf::from).filter(|p| p.exists()).or_else(|| intros.file(&c.name, true))
}
/// An entry of the boot menu that starts Linux without any intro, in case one leaves the screen black.
fn rescue(cfg: &str, host: &korogrub_core::system::Host) -> Option<Value> {
    let menu = host.world(|w| script::run(cfg, w)).ok()?;
    let e = menu.entries.iter().find(|e| {
        let body = cfg.get(e.block.clone()).unwrap_or("");
        body.lines().any(|l| l.trim_start().starts_with("linux")) && !body.contains("splash") && !body.contains('$')
    })?;
    Some(json!({ "title": e.title, "key": e.key(), "hidden": e.hidden }))
}
/// What the journal says about the last start.
fn last() -> Value {
    let out = Command::new("journalctl").args(["-b", "-o", "json", "--no-pager", "--output-fields=MESSAGE,UNIT,_SYSTEMD_UNIT", "-u", "koroarch-intro.service", "-u", "koroarch-intro-wait.service", "-u", "xbox-intro-video.service"]).output();
    let (mut shown, mut end, mut said, mut old) = (None, None, Vec::new(), false);
    for l in out.map(|o| o.stdout).unwrap_or_default().split(|b| *b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(l) else { continue };
        let at = v["__MONOTONIC_TIMESTAMP"].as_str().and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0) / 1e6;
        let text = v["MESSAGE"].as_str().unwrap_or("");
        match (v["UNIT"].as_str().or(v["_SYSTEMD_UNIT"].as_str()).unwrap_or(""), text) {
            ("koroarch-intro.service", t) if t.starts_with("Started") => shown = Some(at),
            ("koroarch-intro.service", t) if t.contains("Deactivated") => end = Some(at),
            ("koroarch-intro.service", t) if t.starts_with('[') => said.push(t.split_once("] ").map_or(t, |x| x.1).to_string()),
            ("xbox-intro-video.service", t) if t.contains("Failed") || t.contains("Error") => old = true,
            _ => {}
        }
    }
    let read = |n: &str| std::fs::read_to_string(format!("/run/koroarch-intro/{n}")).unwrap_or_default().trim().to_string();
    json!({ "shown": shown, "end": end, "said": said, "oldFailed": old, "name": read("name").trim_end_matches(".mp4"), "result": read("result") })
}

// ---- Plymouth themes ----
fn staged(shared: &Shared) -> PathBuf {
    shared.host.read().unwrap().data.join("plymouth")
}
fn theme_folder(shared: &Shared, intros: &Intros, name: &str) -> Option<PathBuf> {
    // Changes that are not installed yet come first.
    [staged(shared).join(name), intros.root.join(THEMES).join(name)].into_iter().find(|d| good_name(name) && d.join(format!("{name}.plymouth")).is_file())
}
fn themes(shared: &Shared, intros: &Intros) -> Vec<Value> {
    let mut all = std::collections::BTreeMap::new();
    for dir in [intros.root.join(THEMES), staged(shared)] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            let Ok(text) = std::fs::read_to_string(e.path().join(format!("{name}.plymouth"))) else { continue };
            let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap_or("").trim().to_string();
            all.insert(name.clone(), json!({ "name": name, "title": get("Name"), "about": get("Description"), "module": get("ModuleName") }));
        }
    }
    all.into_values().collect()
}
/// A copy that may be changed: the themes of packages would be replaced at their next update.
fn own_theme(shared: &Shared, intros: &Intros, name: &str) -> Result<String, String> {
    let from = theme_folder(shared, intros, name).ok_or("There is no such theme.")?;
    let own = if name.starts_with("korogrub-") { name.to_string() } else { format!("korogrub-{name}") };
    let to = staged(shared).join(&own);
    if from != to {
        stage(&from, name, &to, &own)?;
    }
    Ok(own)
}
fn stage(from: &Path, name: &str, to: &Path, own: &str) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    let _ = std::fs::remove_dir_all(to);
    for (f, data) in read_folder(from).map_err(err)? {
        let text = f.ends_with(".plymouth") || f.ends_with(".script");
        let target = to.join(if text { f.replace(name, own) } else { f });
        std::fs::create_dir_all(target.parent().expect("inside")).map_err(err)?;
        let data = if text && target.extension().is_some_and(|e| e == "plymouth") {
            // The paths inside have to lead to the copy.
            String::from_utf8_lossy(&data).lines().map(|l| match l.split_once('=') {
                Some(("ImageDir", _)) => format!("ImageDir=/{THEMES}/{own}"),
                Some(("ScriptFile", v)) => format!("ScriptFile=/{THEMES}/{own}/{}", v.rsplit('/').next().unwrap_or("").replace(name, own)),
                Some(("Name", v)) if !v.ends_with("(changed)") && !name.starts_with("korogrub-") => format!("Name={v} (changed)"),
                _ => l.to_string(),
            } + "\n").collect::<String>().into_bytes()
        } else { data };
        std::fs::write(target, data).map_err(err)?;
    }
    Ok(())
}

// ---- adding ----
fn clean(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let n = n.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if n.is_empty() { "intro".into() } else { n[..n.len().min(40)].trim_end_matches('-').into() }
}
fn pick(shared: &Shared, kind: &str) -> Answer {
    let d = rfd::FileDialog::new();
    let video = ["mp4", "mkv", "webm", "mov", "avi", "m4v", "mpg", "mpeg", "ts", "wmv", "gif"];
    let sound = ["wav", "mp3", "flac", "ogg", "opus", "m4a", "aac"];
    let file = match kind {
        "video" => d.set_title("Choose a video").add_filter("Videos", &video).pick_file(),
        "sound" => d.set_title("Choose a sound").add_filter("Sounds and videos", &[&sound[..], &video[..]].concat()).pick_file(),
        _ => d.set_title("Choose a Plymouth theme (its archive, or the .plymouth file)").add_filter("Plymouth themes", &["plymouth", "zip", "tar", "gz", "xz", "zst", "tgz"]).pick_file(),
    };
    let Some(file) = file else { return give(Value::Null) };
    if kind != "theme" {
        return added(&file, kind == "video").and_then(give);
    }
    let cache = shared.host.read().unwrap().cache.join("unpacked");
    let plymouth = if file.extension().is_some_and(|e| e == "plymouth") { file } else {
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let out = Command::new("bsdtar").arg("-xf").arg(&file).arg("-C").arg(&cache).output().map_err(|e| format!("bsdtar: {e}"))?;
        if !out.status.success() {
            return Err(format!("The archive could not be opened. {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        fn find(d: &Path, deep: usize) -> Option<PathBuf> {
            let mut l: Vec<_> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).collect();
            l.sort();
            l.iter().find(|p| p.is_file() && p.extension().is_some_and(|e| e == "plymouth")).cloned().or_else(|| if deep == 0 { None } else { l.iter().filter(|p| p.is_dir() && !p.is_symlink()).find_map(|p| find(p, deep - 1)) })
        }
        find(&cache, 6).ok_or("There is no .plymouth file in it, so it is not a Plymouth theme.")?
    };
    let name = plymouth.file_stem().and_then(|n| n.to_str()).unwrap_or("theme").to_string();
    let own = format!("korogrub-{}", clean(name.trim_start_matches("korogrub-")));
    stage(plymouth.parent().ok_or("no folder")?, &name, &staged(shared).join(&own), &own)?;
    let intros = Intros { root: shared.host.read().unwrap().root.clone() };
    give(json!({ "name": own, "themes": themes(shared, &intros) }))
}
fn added(file: &Path, video: bool) -> Result<Value, String> {
    let f = facts(file)?;
    if video && f.w == 0 {
        return Err("There is no picture in this file. Choose a video.".into());
    }
    if !video && f.audio.is_empty() {
        return Err("There is no sound in this file.".into());
    }
    let stem = file.file_stem().and_then(|n| n.to_str()).unwrap_or("intro");
    Ok(json!({ "file": file, "name": clean(stem), "title": stem, "facts": f }))
}

// ---- making the videos ----
/// Whether the start-up player can play a file as it is.
fn fits(f: &Facts, file: &Path, screen: (usize, usize)) -> bool {
    f.codec == "h264" && ["yuv420p", "yuvj420p"].contains(&f.pixels.as_str()) && ["aac", "mp3", "flac", ""].contains(&f.audio.as_str())
        && file.extension().is_some_and(|e| e == "mp4" || e == "mkv") && f.fps <= 60.5 && f.w <= screen.0.max(1920) && f.h <= screen.1.max(1080)
}
fn part(intros: &Intros, c: &Clip) -> Result<Part, String> {
    let file = source(intros, c).ok_or_else(|| format!("The video of {} is missing.", c.title))?;
    Ok(Part { black: 0.0, file: file.to_str().ok_or("The name of the file cannot be used.")?.into(), cut: c.cut.clone() })
}
/// One video of all parts, as the start-up player needs it. The result is kept, so the same is not made twice.
fn make(shared: &Shared, parts: &[Part], what: &str) -> Result<PathBuf, String> {
    let (screen, cache) = { let h = shared.host.read().unwrap(); (h.screen, h.cache.join("intros")) };
    let all: Vec<Facts> = parts.iter().map(|p| facts(Path::new(&p.file))).collect::<Result<_, _>>()?;
    if let ([p], [f]) = (parts, &all[..]) && p.cut == Cut::default() && fits(f, Path::new(&p.file), screen) {
        return Ok(p.file.clone().into());
    }
    let stamp = |f: &str| std::fs::metadata(f).map(|m| format!("{f} {} {:?}", m.len(), m.modified().ok())).unwrap_or_default();
    let key: String = parts.iter().map(|p| format!("{p:?} {} {}\n", stamp(&p.file), stamp(&p.cut.sound))).collect();
    let out = cache.join(format!("{}.mp4", &mark(&format!("1 {screen:?} {key}"))[..16]));
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    // The largest picture decides, but never more than the screen shows.
    let big = all.iter().max_by_key(|f| f.w * f.h).expect("not empty");
    let shrink = (screen.0.max(1920) as f64 / big.w as f64).min(screen.1.max(1080) as f64 / big.h as f64).min(1.0);
    let (w, h) = (((big.w as f64 * shrink) as usize).max(16) & !1, ((big.h as f64 * shrink) as usize).max(16) & !1);
    let fps = all.iter().map(|f| f.fps).fold(0.0, f64::max);
    let fps = if !(1.0..=60.5).contains(&fps) { 60.0 } else { fps };
    let whole: f64 = parts.iter().map(Part::length).sum::<Result<f64, _>>()?;
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-nostdin", "-y", "-progress", "pipe:1"]);
    let (mut filters, mut joined, mut input) = (String::new(), String::new(), 0);
    for (n, p) in parts.iter().enumerate() {
        let len = p.length()?;
        c.args(["-ss", &format!("{:.4}", p.cut.from.max(0.0)), "-t", &format!("{len:.4}"), "-i", &p.file]);
        filters += &format!("[{input}:v:0]{},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,tpad=stop_mode=clone:stop=-1,trim=0:{len:.4},setpts=PTS-STARTPTS[v{n}];", picture(p, 0.0, w, h, fps)?);
        input += 1;
        match sound_of(p) {
            Some((file, from)) => {
                c.args(["-ss", &format!("{from:.4}"), "-i", file]);
                filters += &format!("[{input}:a:0]{}[a{n}];", hearing(p)?);
                input += 1;
            }
            None => filters += &format!("anullsrc=r=48000:cl=stereo,atrim=0:{len:.4}[a{n}];"),
        }
        joined += &format!("[v{n}][a{n}]");
    }
    filters += &format!("{joined}concat=n={}:v=1:a=1[v][a]", parts.len());
    let temp = out.with_extension("new.mp4");
    // When only the sound is different, the pictures stay exactly as they are.
    let same = matches!((parts, &all[..]), ([p], [f]) if fits(f, Path::new(&p.file), screen) && Cut { volume: 1.0, sound: "own".into(), ..p.cut.clone() } == Cut::default());
    if same {
        let sound = filters.split(';').find(|f| f.ends_with("[a0]")).expect("made above");
        c.args(["-filter_complex", &sound.replace("[a0]", "[a]"), "-map", "0:v:0", "-map", "[a]", "-c:v", "copy"]);
    } else {
        c.args(["-filter_complex", &filters, "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "veryfast", "-crf", "17", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    }
    let mut child = c.args(["-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart"]).arg(&temp)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
    for l in BufReader::new(child.stdout.take().expect("piped")).lines().map_while(Result::ok) {
        if let Some(t) = l.strip_prefix("out_time_us=").and_then(|t| t.parse::<f64>().ok()) {
            working(what, (t / 1e6 / whole).clamp(0.0, 1.0));
        }
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if !done.status.success() {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("The video could not be made. {}", String::from_utf8_lossy(&done.stderr).trim()));
    }
    std::fs::rename(&temp, &out).map_err(|e| e.to_string())?;
    // Only the newest ones are worth their space.
    let mut old: Vec<_> = std::fs::read_dir(&cache).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    old.sort();
    for (_, p) in old.iter().rev().skip(12) {
        let _ = std::fs::remove_file(p);
    }
    Ok(out)
}

fn settings(intros: &Intros, s: &Start) -> String {
    let mut t = std::fs::read_to_string(intros.root.join(SETTINGS)).unwrap_or_default();
    for (k, v) in [("sound", (s.sound as u8).to_string()), ("volume", s.volume.to_string()), ("wait", s.wait.to_string())] {
        t = intro::with(&t, k, &v);
    }
    t
}
fn test(shared: &Shared, intros: &Intros, s: &Start, what: &str) -> Answer {
    shared.machine.lock().unwrap().take();
    let clips: Vec<&Clip> = match what {
        "" => vec![],
        ROW => s.plan.clips.iter().filter(|c| c.on).collect(),
        n => s.plan.clips.iter().filter(|c| c.name == n).collect(),
    };
    let parts: Vec<Part> = clips.iter().map(|c| part(intros, c)).collect::<Result<_, _>>()?;
    let clip = if parts.is_empty() { None } else { Some(make(shared, &parts, "Preparing the video")?) };
    let length: f64 = parts.iter().map(Part::length).sum::<Result<f64, _>>()?;
    working("Making start-up files for the test", 0.0);
    let folder = Some(staged(shared).join(&s.theme)).filter(|d| good_name(&s.theme) && d.is_dir());
    let seconds = if clip.is_some() { length + s.wait + 1.5 } else { 10.0 };
    let m = Arc::new(Machine::linux(&RealStart { clip, settings: settings(intros, s), length, theme: s.theme.clone(), folder })?);
    *shared.machine.lock().unwrap() = Some(m.clone());
    shared.film.watch(m, seconds);
    give(json!({ "seconds": seconds }))
}

fn same_row(a: &Plan, b: &Plan) -> bool {
    let list = |p: &Plan| p.clips.iter().filter(|c| c.on).map(|c| (c.name.clone(), c.cut.clone(), c.source.clone())).collect::<Vec<_>>();
    a.mode == "row" && b.mode == "row" && list(a) == list(b)
}
fn apply(shared: &Shared, intros: &Intros, start: Start, note: &str) -> Result<(), String> {
    let now = intros.read();
    let (mut files, mut longest): (Vec<(String, PathBuf)>, f64) = (Vec::new(), 0.0);
    let row = start.plan.mode == "row" && start.on;
    for c in &start.plan.clips {
        let p = part(intros, c)?;
        if c.on && !row {
            longest = longest.max(p.length()?);
        }
        let same = now.plan.clips.iter().any(|o| o.name == c.name && o.cut == c.cut && o.source == c.source);
        if !same {
            files.push((c.name.clone(), make(shared, &[p], &format!("Making the video {}", c.title))?));
        }
    }
    if row {
        let parts: Vec<Part> = start.plan.clips.iter().filter(|c| c.on).map(|c| part(intros, c)).collect::<Result<_, _>>()?;
        if parts.is_empty() {
            return Err("Choose at least one intro.".into());
        }
        longest = parts.iter().map(Part::length).sum::<Result<f64, _>>()?;
        if longest > intro::LONGEST {
            return Err(format!("All together they last {longest:.0} seconds. {:.0} is the most.", intro::LONGEST));
        }
        if !same_row(&now.plan, &start.plan) || !now.on {
            files.push((ROW.into(), make(shared, &parts, "Joining the intros into one video")?));
        }
    }
    let mut data: Vec<Vec<u8>> = Vec::new();
    let mut clips = Vec::new();
    for (name, file) in files {
        let d = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        clips.push((name, d.len()));
        data.push(d);
    }
    let mut themes = Vec::new();
    let dir = staged(shared).join(&start.theme);
    if good_name(&start.theme) && dir.is_dir() {
        let list = read_folder(&dir).map_err(|e| e.to_string())?;
        // Only when it is new or changed.
        if read_folder(&intros.root.join(THEMES).join(&start.theme)).ok().as_ref() != Some(&list) {
            themes.push(Files { name: start.theme.clone(), files: list.iter().map(|f| (f.0.clone(), f.1.len())).collect() });
            data.extend(list.into_iter().map(|f| f.1));
        }
    }
    let change = Change { seen: intros.seen(), start, clips, themes, length: longest, note: note.into() };
    working("Making the start-up files. This takes up to a minute", 0.0);
    if direct(intros) {
        return intros.apply(&change, &mut &data.concat()[..]).map_err(|e| e.to_string());
    }
    let line = serde_json::to_string(&change).map_err(|e| e.to_string())? + "\n";
    let parts: Vec<&[u8]> = std::iter::once(line.as_bytes()).chain(data.iter().map(Vec::as_slice)).collect();
    helper(&["intro-apply"], &parts).map(drop)
}

