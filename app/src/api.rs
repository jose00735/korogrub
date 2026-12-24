//! Answers the interface. Every request says everything in its address, because Servo does not pass on a body.
use crate::film::Film;
use crate::{Event, HOME};
use http::{HeaderMap, HeaderValue, StatusCode, header::CONTENT_TYPE};
use korogrub_core::design::{self, Design, ICONS};
use korogrub_core::files::{CFG, DEFAULTS};
use korogrub_core::menu::{Look, State};
use korogrub_core::paint::Image;
use korogrub_core::store::{Copy, Request, System};
use korogrub_core::system::{Host, Which};
use korogrub_core::vm::{self, Machine};
use korogrub_core::{defaults, files};
use serde::Deserialize;
use serde_json::{Value, json};
use servo::{WebResourceLoad, WebResourceResponse};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, RwLock};
use winit::event_loop::EventLoopProxy;

pub struct Reply {
    status: StatusCode,
    kind: &'static str,
    more: Option<String>,
    body: Vec<u8>,
}
pub fn ok(kind: &'static str, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: StatusCode::OK, kind, more: None, body: body.into() }
}
fn error(status: StatusCode, text: impl ToString) -> Reply {
    Reply { status, kind: "text/plain; charset=utf-8", more: None, body: text.to_string().into_bytes() }
}
fn send(load: WebResourceLoad, reply: Reply) {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(reply.kind));
    if let Some(v) = reply.more.and_then(|m| HeaderValue::from_str(&m).ok()) {
        headers.insert("x-korogrub", v);
    }
    let url = load.request().url.clone().into_url();
    let mut i = load.intercept(WebResourceResponse::new(url).headers(headers).status_code(reply.status));
    i.send_body_data(reply.body);
    i.finish();
}

pub struct Shared {
    pub host: RwLock<Host>,
    pub machine: Mutex<Option<Arc<Machine>>>,
    pub film: Film,
    pub proxy: EventLoopProxy<Event>,
}
pub struct Api {
    shared: Arc<Shared>,
    proxy: EventLoopProxy<Event>,
    waiting: RefCell<HashMap<u64, WebResourceLoad>>,
    next: Cell<u64>,
}

impl Api {
    pub fn new(proxy: EventLoopProxy<Event>) -> Api {
        // Another folder instead of the system, for tests: nothing there needs a password.
        let root = std::env::var_os("KOROGRUB_ROOT").map_or("/".into(), PathBuf::from);
        Api { shared: Arc::new(Shared { host: RwLock::new(Host::new(root)), machine: Mutex::default(), film: Film::new(proxy.clone()), proxy: proxy.clone() }), proxy, waiting: RefCell::default(), next: Cell::default() }
    }
    pub fn film(&self) -> &Film {
        &self.shared.film
    }
    pub fn leave(&self) {
        self.shared.film.pause();
        self.shared.machine.lock().unwrap().take();
    }
    pub fn handle(&self, load: WebResourceLoad) {
        let url = load.request().url.clone().into_url();
        if matches!(url.scheme(), "data" | "blob") {
            return; // made inside the page: Servo reads it itself
        }
        if !url.as_str().starts_with(HOME) {
            // The interface has no business on the network.
            return send(load, error(StatusCode::FORBIDDEN, "blocked"));
        }
        let path = url.path().trim_start_matches('/').to_string();
        let own: Option<(&'static str, &'static [u8])> = match path.as_str() {
            "" => Some(("text/html; charset=utf-8", include_bytes!("../../ui/index.html"))),
            "style.css" => Some(("text/css; charset=utf-8", include_bytes!("../../ui/style.css"))),
            "app.js" => Some(("text/javascript; charset=utf-8", include_bytes!("../../ui/app.js"))),
            "start.js" => Some(("text/javascript; charset=utf-8", include_bytes!("../../ui/start.js"))),
            "presets.js" => Some(("text/javascript; charset=utf-8", include_bytes!("../../ui/presets.js"))),
            "fonts/regular.ttf" => Some(("font/ttf", include_bytes!("../../ui/fonts/selawik-regular.ttf"))),
            "fonts/semibold.ttf" => Some(("font/ttf", include_bytes!("../../ui/fonts/selawik-semibold.ttf"))),
            _ => None,
        };
        if let Some((kind, body)) = own {
            return send(load, ok(kind, body));
        }
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        let id = self.next.replace(self.next.get() + 1);
        self.waiting.borrow_mut().insert(id, load);
        let (shared, proxy) = (self.shared.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(&shared, &path, &query)))
                .unwrap_or_else(|_| Err("Something unexpected went wrong. The terminal has the details.".into()))
                .unwrap_or_else(|e| error(StatusCode::INTERNAL_SERVER_ERROR, e));
            let _ = proxy.send_event(Event::Reply(id, reply));
        });
    }
    pub fn finish(&self, id: u64, reply: Reply) {
        if let Some(load) = self.waiting.borrow_mut().remove(&id) {
            send(load, reply);
        }
    }
}

pub type Answer = Result<Reply, String>;
pub fn give(v: Value) -> Answer {
    Ok(ok("application/json", v.to_string()))
}

#[derive(Deserialize)]
struct Ask {
    state: State,
    #[serde(default)]
    selected: Option<usize>,
    #[serde(default)]
    left: Option<i32>,
    #[serde(default)]
    inside: Option<usize>,
    /// Which of the looks that take turns.
    #[serde(default)]
    turn: usize,
    #[serde(default)]
    w: usize,
    /// Draw at this size instead, for small pictures and while something is being dragged.
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    value: Option<String>,
}

fn answer(shared: &Shared, path: &str, query: &HashMap<String, String>) -> Answer {
    let q = |n: &str| query.get(n).map_or("", |s| s.as_str());
    let ask = || serde_json::from_str::<Ask>(q("q")).map_err(|e| format!("bad request: {e}"));
    if path.starts_with("start/") || path.starts_with("film/") {
        return crate::start::answer(shared, path, query);
    }
    match path {
        "info" => {
            shared.host.read().unwrap().forget();
            info(shared)
        }
        "unlock" => {
            unlock(shared)?;
            info(shared)
        }
        // The user edited the text of grub.cfg.
        "state" => {
            let host = shared.host.read().unwrap();
            let cfg = Some(q("cfg").to_string()).filter(|c| host.text(CFG).is_ok_and(|now| now != *c));
            give(json!(host.state(cfg)?))
        }
        "preview" => {
            let a = ask()?;
            let host = shared.host.read().unwrap();
            let mut state = a.state;
            if let Some(size) = a.size {
                state.gfxmode = size;
            }
            let r = host.make_for(&state, Which::Shown(a.turn))?;
            let (image, places, selected) = host.preview(&r, a.selected, a.left, a.inside);
            let small = image.shrink(a.w);
            let more = json!({ "w": image.w, "h": image.h, "places": places, "selected": selected, "notes": r.notes, "design": matches!(state.look, Look::Design { .. }) });
            Ok(Reply { more: Some(ascii(&more.to_string())), ..ok("image/png", small.png(true)) })
        }
        "files" => {
            let a = ask()?;
            let host = shared.host.read().unwrap();
            let r = host.make_for(&a.state, Which::All)?;
            let old = host.text(CFG).unwrap_or_default();
            let mut list = Vec::new();
            if r.generated {
                let d = host.text(DEFAULTS).unwrap_or_default();
                list.push(json!({ "path": DEFAULTS, "old": d, "new": host.new_defaults(&a.state, r.install.first().map(|i| i.0.as_str())) }));
            } else {
                list.push(json!({ "path": CFG, "old": old, "new": r.cfg }));
            }
            give(json!({ "files": list, "generated": r.generated, "theme": r.theme.map(|t| String::from_utf8_lossy(&t.1.bytes("theme.txt").unwrap_or_default()).into_owned()) }))
        }
        "defaults" => {
            let a = ask()?;
            let host = shared.host.read().unwrap();
            let mut text = a.state.defaults.clone().unwrap_or_else(|| host.text(DEFAULTS).unwrap_or_default());
            if !a.key.is_empty() {
                text = defaults::set(&text, &a.key, a.value.as_deref());
            }
            give(json!({ "text": text, "values": values(&text) }))
        }
        "apply" => {
            let a = ask()?;
            let (request, data) = shared.host.read().unwrap().request(&a.state, &a.note)?;
            apply(shared, &request, &data)?;
            reread(shared)?;
            info(shared)
        }
        "restore" => {
            let id = q("id");
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
                return Err("bad backup".into());
            }
            match direct(shared) {
                Some(s) => s.restore(id).map_err(|e| e.to_string())?,
                None => drop(helper(&["restore", id], &[])?),
            }
            reread(shared)?;
            info(shared)
        }
        "pick" => pick(shared, q("kind")),
        "keep" => {
            let host = shared.host.read().unwrap();
            give(json!({ "path": design::keep_picture(Path::new(q("path")), &host.data.join("pictures"))? }))
        }
        "thumb" => {
            let i = Arc::new(Image::read(&std::fs::read(q("path")).map_err(|e| e.to_string())?)?);
            Ok(ok("image/png", i.shrink(q("w").parse().unwrap_or(240).min(1000)).png(true)))
        }
        "icon" => Ok(ok("image/png", design::icon_picture(q("name"), q("color"), 48.0).png(true))),
        "test/start" => {
            let a = ask()?;
            shared.machine.lock().unwrap().take();
            let host = shared.host.read().unwrap();
            let m = Machine::start(&host, &host.make_for(&a.state, Which::Shown(a.turn))?)?;
            *shared.machine.lock().unwrap() = Some(Arc::new(m));
            give(json!({}))
        }
        "test/frame" | "test/key" => {
            let m = shared.machine.lock().unwrap().clone().ok_or("The test has ended.")?;
            if path == "test/key" {
                m.key(q("key"))?;
                return give(json!({}));
            }
            Ok(ok("image/png", m.picture()?.shrink(q("w").parse().unwrap_or(1280)).png(true)))
        }
        "test/stop" => {
            shared.machine.lock().unwrap().take();
            give(json!({}))
        }
        _ => Ok(error(StatusCode::NOT_FOUND, "there is nothing here")),
    }
}

/// Headers only carry ASCII; JSON can write everything else as \u.
fn ascii(t: &str) -> String {
    t.chars().map(|c| if c.is_ascii() { c.to_string() } else { c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("\\u{u:04x}")).collect() }).collect()
}
fn values(text: &str) -> Value {
    let keys = ["GRUB_CMDLINE_LINUX_DEFAULT", "GRUB_CMDLINE_LINUX", "GRUB_DISABLE_OS_PROBER", "GRUB_DISABLE_SUBMENU", "GRUB_DISABLE_RECOVERY", "GRUB_DISTRIBUTOR", "GRUB_GFXPAYLOAD_LINUX", "GRUB_TERMINAL_OUTPUT", "GRUB_INIT_TUNE", "GRUB_TOP_LEVEL"];
    keys.iter().map(|k| (k.to_string(), json!(defaults::get(text, k)))).collect::<serde_json::Map<_, _>>().into()
}

fn info(shared: &Shared) -> Answer {
    let host = shared.host.read().unwrap();
    if host.locked() {
        return give(json!({ "locked": true }));
    }
    let cfg = host.text(CFG).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("There is no /{CFG} on this computer. Install GRUB first, and then open Korogrub again."),
        _ => format!("/{CFG}: {e}"),
    })?;
    let system = System { root: host.root.clone(), mkconfig: PathBuf::new() };
    let d = host.text(DEFAULTS).unwrap_or_default();
    let state = host.state(None)?;
    give(json!({
        "turns": host.turns(&state)?, "next": host.next_turn(), "state": state, "generated": files::is_generated(&cfg), "cfg": cfg, "secure": host.secure, "efi": host.efi,
        "screen": format!("{}x{}", host.screen.0, host.screen.1), "modes": host.modes, "version": host.version,
        "themes": host.themes(), "fonts": design::font_names(), "icons": ICONS.iter().map(|i| i.0).collect::<Vec<_>>(),
        "design": Design::default(), "wallpapers": wallpapers(), "backups": system.backups(), "lost": host.lost(),
        "emulator": vm::missing(), "defaults": values(&d), "test": host.root != Path::new("/"),
        "prober": Path::new("/usr/bin/os-prober").exists(),
    }))
}

fn wallpapers() -> Vec<String> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let mut all = Vec::new();
    let picture = |p: &Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.to_lowercase().as_str()));
    let list = |d: &Path| { let mut l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect(); l.sort(); l };
    for base in [home.join(".local/share/wallpapers"), "/usr/share/wallpapers".into(), "/usr/share/backgrounds".into()] {
        for p in list(&base) {
            if p.is_file() && picture(&p) {
                all.push(p);
            } else if p.is_dir() {
                // KDE keeps each one in many sizes: the largest is enough.
                let images = p.join("contents/images");
                let inside = list(if images.is_dir() { &images } else { &p });
                all.extend(inside.into_iter().filter(|f| f.is_file() && picture(f)).max_by_key(|f| std::fs::metadata(f).map_or(0, |m| m.len())));
            }
        }
    }
    all.truncate(40);
    all.into_iter().filter_map(|p| p.to_str().map(Into::into)).collect()
}

/// With another root folder, for tests, everything happens in this program.
fn direct(shared: &Shared) -> Option<System> {
    let root = shared.host.read().unwrap().root.clone();
    (root != Path::new("/")).then(|| System { root, mkconfig: std::env::var_os("KOROGRUB_MKCONFIG").unwrap_or("/bin/false".into()).into() })
}
/// Runs the helper as root. polkit asks for the password.
pub fn helper(args: &[&str], input: &[&[u8]]) -> Result<Vec<u8>, String> {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("korogrub-helper"))).filter(|p| p.exists());
    let program = beside.unwrap_or("/usr/lib/korogrub/korogrub-helper".into());
    let mut c = Command::new("pkexec").arg(&program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("pkexec: {e}"))?;
    let mut stdin = c.stdin.take().expect("piped");
    let out = std::thread::scope(|t| {
        // If the user says no, nobody reads this.
        t.spawn(move || for part in input {
            if stdin.write_all(part).is_err() {
                break;
            }
        });
        c.wait_with_output()
    }).map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(out.stdout),
        Some(126) => Err("The password was not given, so nothing was changed.".into()),
        _ => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}
fn apply(shared: &Shared, r: &Request, mut data: &[u8]) -> Result<(), String> {
    match direct(shared) {
        Some(s) => s.apply(r, &mut data).map_err(|e| e.to_string()),
        None => {
            let line = serde_json::to_string(r).map_err(|e| e.to_string())? + "\n";
            helper(&["apply"], &[line.as_bytes(), data]).map(drop)
        }
    }
}
/// Gets copies of the files that only root can read.
fn unlock(shared: &Shared) -> Result<(), String> {
    let out = helper(&["read"], &[])?;
    let cut = out.iter().position(|b| *b == b'\n').ok_or("the helper said nothing")?;
    let list: Copy = serde_json::from_slice(&out[..cut]).map_err(|e| e.to_string())?;
    let mut host = shared.host.write().unwrap();
    // Not on the disk: the menu may contain a password.
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or("XDG_RUNTIME_DIR is not set")?;
    let dir = base.join("korogrub-copy");
    let _ = std::fs::remove_dir_all(&dir);
    let mut at = cut + 1;
    for (name, len) in list.files {
        let to = dir.join(&name);
        let body = out.get(at..at + len).ok_or("the helper stopped early")?;
        std::fs::create_dir_all(to.parent().expect("inside")).and_then(|()| std::fs::write(&to, body)).map_err(|e| e.to_string())?;
        at += len;
    }
    host.copy = Some(dir);
    host.forget();
    Ok(())
}
/// After a change. polkit remembers the password for some minutes, so this does not ask again.
fn reread(shared: &Shared) -> Result<(), String> {
    let had = shared.host.read().unwrap().copy.is_some();
    shared.host.read().unwrap().forget();
    if had { unlock(shared) } else { Ok(()) }
}

fn pick(shared: &Shared, kind: &str) -> Answer {
    let host = shared.host.read().unwrap();
    let dialog = rfd::FileDialog::new();
    if kind == "image" {
        let Some(p) = dialog.set_title("Choose a picture").add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "tga"]).pick_file() else { return give(Value::Null) };
        return give(json!({ "path": design::keep_picture(&p, &host.data.join("pictures"))? }));
    }
    let Some(p) = dialog.set_title("Choose a GRUB theme (its archive, or theme.txt)").add_filter("GRUB themes", &["txt", "zip", "tar", "gz", "xz", "zst", "tgz", "7z"]).pick_file() else { return give(Value::Null) };
    let themes = host.data.join("themes");
    let from = if p.file_name().is_some_and(|n| n == "theme.txt") {
        p.parent().ok_or("no folder")?.to_path_buf()
    } else {
        let temp = host.cache.join("unpacked");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
        // bsdtar refuses names that lead out of the folder.
        let out = Command::new("bsdtar").arg("-xf").arg(&p).arg("-C").arg(&temp).output().map_err(|e| format!("bsdtar: {e}"))?;
        if !out.status.success() {
            return Err(format!("The archive could not be opened. {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        fn find(d: &Path, deep: usize) -> Option<PathBuf> {
            if d.join("theme.txt").is_file() {
                return Some(d.into());
            }
            if deep == 0 { return None }
            let mut l: Vec<PathBuf> = std::fs::read_dir(d).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
            l.sort();
            l.iter().find_map(|p| find(p, deep - 1))
        }
        find(&temp, 6).ok_or("There is no theme.txt in it, so it is not a GRUB theme.")?
    };
    let stem = p.file_name().and_then(|n| n.to_str()).unwrap_or("theme").split('.').next().unwrap_or("theme").to_string();
    let name = from.file_name().and_then(|n| n.to_str()).filter(|n| *n != "unpacked").unwrap_or(&stem).to_string();
    let to = themes.join(&name);
    let list = files::read_folder(&from).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&to);
    for (n, data) in list {
        let f = to.join(n);
        std::fs::create_dir_all(f.parent().expect("inside")).and_then(|()| std::fs::write(&f, data)).map_err(|e| e.to_string())?;
    }
    host.forget();
    give(json!({ "path": to, "themes": host.themes() }))
}
