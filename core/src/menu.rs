//! What the user can change, and how it is written into grub.cfg.
//! A file written by hand keeps every line: Korogrub adds one block at its end, and edits single entries.
use crate::script::{self, Entry, HIDE, Menu, Span, World};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const BEGIN: &str = "# --- korogrub begin";
pub const END: &str = "# --- korogrub end";
const SAVE: &str = "\n  savedefault # korogrub\n";
/// What GRUB remembers between starts: the number of the look it showed.
const TURN: &str = "korogrub_look";
const CLASS: &str = " --class korogrub-";
/// Entries made in Korogrub have this at the start of their id.
pub const OWN: &str = "korogrub-";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Look {
    /// Whatever a hand-written grub.cfg does by itself.
    Original,
    /// GRUB's text menu.
    Plain { normal: String, highlight: String },
    /// A theme folder.
    Theme { path: String },
    /// Made in Korogrub: see `design`.
    Design { design: Value },
    /// Another one at every start, in this order.
    Rotate { looks: Vec<Look> },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Edit {
    pub key: String,
    /// Empty in the saved state when the user kept the system's name.
    pub title: String,
    pub hidden: bool,
    pub submenu: bool,
    pub classes: Vec<String>,
    /// The commands of an entry made in Korogrub.
    pub custom: Option<String>,
    pub children: Vec<Edit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct State {
    /// Seconds; -1 waits for ever.
    pub timeout: i64,
    /// menu, countdown or hidden
    pub style: String,
    /// "saved", or the key of an entry; "submenu>entry" inside a submenu.
    pub default: String,
    pub gfxmode: String,
    pub look: Look,
    pub entries: Vec<Edit>,
    /// The hand-written file as the user changed it, when they did.
    #[serde(default)]
    pub cfg: Option<String>,
    /// The same for /etc/default/grub.
    #[serde(default)]
    pub defaults: Option<String>,
    /// For files made by grub-mkconfig: the installed themes of a rotation, to write it again after a new kernel.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rotation: Vec<ThemePath>,
}

/// Forgets names the user did not change, so that a new kernel or system can bring its own.
pub fn forget_same(edits: &mut [Edit], entries: &[Entry]) {
    for (e, key) in entries.iter().zip(keys(entries)) {
        if let Some(x) = edits.iter_mut().find(|x| x.key == key) {
            if x.title == e.title {
                x.title.clear();
            }
            forget_same(&mut x.children, &e.children);
        }
    }
}

/// Identifies an entry even when two have the same name.
fn keys(entries: &[Entry]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for e in entries {
        let mut key = e.key().to_string();
        let mut n = 2;
        while all.contains(&key) {
            key = format!("{}#{n}", e.key());
            n += 1;
        }
        all.push(key);
    }
    all
}

pub fn class_of(key: &str) -> String {
    let h = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("korogrub-{:08x}", h as u32 ^ (h >> 32) as u32)
}

pub fn edits(entries: &[Entry], text: &str) -> Vec<Edit> {
    entries.iter().zip(keys(entries)).map(|(e, key)| Edit {
        custom: (e.part.is_some() && key.starts_with(OWN)).then(|| {
            let body = &text[e.block.start + 1..e.block.end - 1];
            body.replace(SAVE, "").trim_matches('\n').trim_end().to_string()
        }),
        key,
        title: e.title.clone(),
        hidden: e.hidden,
        submenu: e.submenu,
        classes: e.classes.iter().filter(|c| !c.starts_with(OWN)).cloned().collect(),
        children: edits(&e.children, text),
    }).collect()
}

/// Without anything Korogrub added, except entries (hidden, renamed or its own).
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        if line.starts_with(BEGIN) {
            inside = true;
        }
        if !inside {
            out += line;
        }
        if line.starts_with(END) {
            inside = false;
        }
    }
    let mut out = out.replace(SAVE, "");
    while let Some(at) = out.find(CLASS) {
        let rest = &out[at + CLASS.len()..];
        let len = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
        out.replace_range(at..at + CLASS.len() + len, "");
    }
    out
}

/// GRUB's rules for `default`: a number, an id or a title, and ">" for submenus. Gives positions among visible entries.
pub fn resolve(default: &str, entries: &[Entry]) -> Option<Vec<usize>> {
    let marked = default.replace(">>", "\0");
    let (first, rest) = marked.split_once('>').map_or((marked.as_str(), None), |(a, b)| (a, Some(b)));
    let first = first.replace('\0', ">");
    let shown: Vec<&Entry> = entries.iter().filter(|e| !e.hidden).collect();
    let n = match first.parse::<usize>() {
        Ok(n) if n < shown.len() => n,
        _ => shown.iter().position(|e| e.id.as_deref() == Some(&first)).or_else(|| shown.iter().position(|e| e.title == first))?,
    };
    let mut path = vec![n];
    if let (Some(rest), true) = (rest, shown[n].submenu) {
        path.extend(resolve(&rest.replace('\0', ">>"), &shown[n].children)?);
    }
    Some(path)
}
fn path_key(path: &[usize], entries: &[Entry]) -> String {
    let all = keys(entries);
    let shown: Vec<usize> = (0..entries.len()).filter(|n| !entries[*n].hidden).collect();
    let Some(&n) = path.first().and_then(|p| shown.get(*p)) else { return String::new() };
    let key = all[n].replace('>', ">>");
    if path.len() > 1 { format!("{key}>{}", path_key(&path[1..], &entries[n].children)) } else { key }
}

/// Whether the default follows what was started last time.
fn follows(text: &str, world: &World, menu: &Menu) -> bool {
    let ids: Vec<&str> = menu.entries.iter().filter(|e| !e.hidden).map(Entry::key).take(2).collect();
    let seen: Vec<String> = ids.iter().filter_map(|id| {
        let mut env = world.env.clone();
        env.insert("saved_entry".into(), id.to_string());
        script::run(text, &World { env, efi: world.efi, locate: world.locate }).ok().map(|m| m.var("default").to_string())
    }).collect();
    if seen.len() == 2 { seen[0] != seen[1] } else { text.contains("${saved_entry}") }
}

/// The themes of the coming starts, until they repeat. Found by starting again and again with what the menu remembers.
pub fn turns(text: &str, world: &World) -> Vec<String> {
    let (mut env, mut seen, mut themes) = (world.env.clone(), Vec::new(), Vec::new());
    while themes.len() < 32 && !seen.contains(&env) {
        let Ok(m) = script::run(text, &World { env: env.clone(), efi: world.efi, locate: world.locate }) else { break };
        themes.push(m.var("theme").to_string());
        seen.push(env.clone());
        env.extend(m.saved);
    }
    // The shortest part that repeats: the first start may not be in the circle yet.
    let part = (1..themes.len()).find(|k| (0..themes.len()).all(|n| themes[n] == themes[n % k]));
    themes.truncate(part.unwrap_or(themes.len()));
    themes
}
/// What the menu remembers after some more starts.
pub fn later(text: &str, world: &World, starts: usize) -> std::collections::HashMap<String, String> {
    let mut env = world.env.clone();
    for _ in 0..starts {
        let Ok(m) = script::run(text, &World { env: env.clone(), efi: world.efi, locate: world.locate }) else { break };
        env.extend(m.saved);
    }
    env
}
fn look_of(theme: &str, world: &World) -> Option<Look> {
    let dir = (world.locate)(theme)?.parent()?.to_path_buf();
    let design = std::fs::read(dir.join("design.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    Some(design.map_or_else(|| Look::Theme { path: dir.display().to_string() }, |design| Look::Design { design }))
}

/// What the file does now, as settings.
pub fn read(text: &str, world: &World, generated: bool) -> Result<State, script::Error> {
    let menu = script::run(text, world)?;
    let base = script::run(&strip(text), world)?;
    let theme = menu.var("theme");
    let own = text.find(BEGIN).is_some_and(|b| text[b..].contains(TURN));
    let look = if own {
        let mut env = world.env.clone();
        env.remove(TURN);
        let first = World { env, efi: world.efi, locate: world.locate };
        Look::Rotate { looks: turns(text, &first).iter().filter_map(|t| look_of(t, world)).collect() }
    } else if theme.is_empty() {
        Look::Plain { normal: menu.var("menu_color_normal").into(), highlight: menu.var("menu_color_highlight").into() }
    } else {
        match look_of(theme, world) {
            Some(l @ Look::Design { .. }) => l,
            Some(l) if generated || base.var("theme") != theme => l,
            _ => Look::Original,
        }
    };
    let default = if follows(text, world, &menu) {
        "saved".into()
    } else {
        path_key(&resolve(menu.var("default"), &menu.entries).unwrap_or(vec![0]), &menu.entries)
    };
    let style = menu.var("timeout_style");
    Ok(State {
        timeout: menu.var("timeout").parse().unwrap_or(-1),
        style: if style.is_empty() { "menu" } else { style }.into(),
        default,
        gfxmode: Some(menu.var("gfxmode")).filter(|g| !g.is_empty()).unwrap_or("auto").into(),
        look,
        entries: edits(&menu.entries, text),
        cfg: None,
        defaults: None,
        rotation: Vec::new(),
    })
}

/// The theme that goes with a state, as GRUB finds it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemePath {
    pub file: String,
    pub fonts: Vec<String>,
}

fn ends(line: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("end"))
}
/// The lines of an entry, with the comments that belong to it.
fn lines_of(text: &str, span: &Span, comments: bool) -> Span {
    let mut start = text[..span.start].rfind('\n').map_or(0, |n| n + 1);
    let mut end = text[span.end..].find('\n').map_or(text.len(), |n| span.end + n + 1);
    if comments {
        while start > 0 {
            let before = text[..start - 1].rfind('\n').map_or(0, |n| n + 1);
            let line = text[before..start].trim();
            if !line.starts_with('#') || ends(line) {
                break;
            }
            start = before;
        }
        loop {
            let next = text[end..].find('\n').map_or(text.len(), |n| end + n + 1);
            let line = text[end..next].trim();
            if next == end || !line.starts_with('#') || !ends(line) {
                break;
            }
            end = next;
        }
    }
    start..end
}

struct Change {
    at: Span,
    new: String,
}
fn changes(entry: &Entry, edit: Option<&Edit>, how: &How, text: &str, out: &mut Vec<Change>) {
    let hidden = edit.map_or(entry.hidden, |e| e.hidden);
    match (&entry.hide, hidden) {
        (Some(hide), false) => {
            out.push(Change { at: hide.start..entry.span.start, new: String::new() });
            out.push(Change { at: entry.span.end..hide.end, new: String::new() });
        }
        (None, true) => {
            out.push(Change { at: entry.span.start..entry.span.start, new: format!("{HIDE}\n") });
            out.push(Change { at: entry.span.end..entry.span.end, new: "\nfi".into() });
        }
        _ => {}
    }
    let mut title = None;
    if let Some(e) = edit.filter(|e| !e.title.is_empty() && e.title != entry.title) {
        // The old name stays as its id, so that a default or a later change still finds it.
        let id = if entry.id.is_none() { format!(" --id {}", script::quote(&entry.title)) } else { String::new() };
        title = Some(script::quote_like(&e.title, &text[entry.title_span.clone()]) + &id);
    }
    if how.classes {
        let old = title.unwrap_or_else(|| text[entry.title_span.clone()].to_string());
        title = Some(format!("{old} --class {}", class_of(edit.map_or(entry.key(), |e| &e.key))));
    }
    if let Some(new) = title {
        out.push(Change { at: entry.title_span.clone(), new });
    }
    if entry.submenu {
        let keys = keys(&entry.children);
        for (c, key) in entry.children.iter().zip(keys) {
            changes(c, edit.and_then(|e| e.children.iter().find(|x| x.key == key)), how, text, out);
        }
    } else if how.save {
        let body = &text[entry.block.clone()];
        let power = ["reboot", "halt", "fwsetup"].iter().any(|w| body.split_whitespace().any(|x| x == *w));
        if !power && !body.contains("savedefault") {
            out.push(Change { at: entry.block.start + 1..entry.block.start + 1, new: SAVE.into() });
        }
    }
}

pub struct How {
    /// Also write timeout, default and theme, for files that are not made by grub-mkconfig.
    pub settings: bool,
    pub generated: bool,
    /// Give every entry a class of its own, for the pictures of a design.
    pub classes: bool,
    /// Entries must remember themselves.
    pub save: bool,
    pub theme: Option<ThemePath>,
    /// More than one: they take turns.
    pub rotation: Vec<ThemePath>,
}

/// The new grub.cfg.
pub fn build(text: &str, state: &State, mut how: How, world: &World) -> Result<String, script::Error> {
    let mut text = strip(text);
    // Korogrub's own entries are written again from the state.
    let menu = script::run(&text, world)?;
    let mut own: Vec<Span> = menu.entries.iter().filter(|e| e.part.is_some() && e.key().starts_with(OWN)).map(|e| lines_of(&text, e.hide.as_ref().unwrap_or(&e.span), false)).collect();
    own.sort_by_key(|s| std::cmp::Reverse(s.start));
    for s in own {
        text.replace_range(s, "");
    }
    let menu = script::run(&text, world)?;
    let base_saves = follows(&text, world, &menu);
    how.save = how.settings && !how.generated && state.default == "saved" && !base_saves;

    // One unit per command that makes entries, in the order of the file.
    let keys = keys(&menu.entries);
    let mut units: Vec<(usize, Span, Vec<usize>)> = Vec::new();
    for (n, e) in menu.entries.iter().enumerate() {
        let Some(part) = e.part else { continue };
        match units.iter_mut().find(|u| u.0 == part) {
            Some(u) => u.2.push(n),
            None => units.push((part, lines_of(&text, &menu.parts[part], !how.generated), vec![n])),
        }
    }
    let texts: Vec<String> = units.iter().map(|(_, span, list)| {
        let mut all = Vec::new();
        for n in list {
            changes(&menu.entries[*n], state.entries.iter().find(|e| e.key == keys[*n]), &how, &text, &mut all);
        }
        all.sort_by_key(|c| (std::cmp::Reverse(c.at.start), std::cmp::Reverse(c.at.end)));
        let mut t = text[span.clone()].to_string();
        for c in all {
            t.replace_range(c.at.start - span.start..c.at.end - span.start, &c.new);
        }
        if !t.ends_with('\n') {
            t.push('\n');
        }
        t
    }).collect();

    // The order the user wants; an entry they never saw stays behind the one it followed.
    enum Item { Unit(usize), Own(String) }
    let mut order: Vec<Item> = Vec::new();
    for e in &state.entries {
        if let Some(body) = &e.custom {
            let (a, b) = if e.hidden { (format!("{HIDE}\n"), "\nfi") } else { (String::new(), "") };
            let classes: String = e.classes.iter().map(|c| format!(" --class {}", script::quote(c))).collect();
            let class = if how.classes { format!(" --class {}", class_of(&e.key)) } else { String::new() };
            let save = if how.save && !["reboot", "halt", "fwsetup"].iter().any(|w| body.contains(w)) { SAVE } else { "\n" };
            order.push(Item::Own(format!("{a}menuentry {}{class}{classes} --id {} {{{save}{}\n}}{b}\n", script::quote(&e.title), script::quote(&e.key), body.trim_matches('\n'))));
        } else if let Some(u) = keys.iter().position(|k| *k == e.key).and_then(|n| units.iter().position(|u| u.2.contains(&n))) {
            if !order.iter().any(|i| matches!(i, Item::Unit(x) if *x == u)) {
                order.push(Item::Unit(u));
            }
        }
    }
    for u in 0..units.len() {
        if !order.iter().any(|i| matches!(i, Item::Unit(x) if *x == u)) {
            let after = u.checked_sub(1).and_then(|p| order.iter().position(|i| matches!(i, Item::Unit(x) if *x == p))).map_or(0, |n| n + 1);
            order.insert(after, Item::Unit(u));
        }
    }

    let mut out = String::new();
    let mut at = 0;
    let mut order = order.into_iter().peekable();
    for (n, (_, span, _)) in units.iter().enumerate() {
        out += &text[at..span.start];
        at = span.end;
        // Own entries go before the unit they precede; the last place takes everything that is left.
        while let Some(item) = order.next() {
            match item {
                Item::Own(t) => out += &t,
                Item::Unit(u) => {
                    out += &texts[u];
                    if n + 1 < units.len() {
                        break;
                    }
                }
            }
        }
    }
    out += &text[at..];
    for item in order {
        if let Item::Own(t) = item {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out += &t;
        }
    }

    let mut block = String::new();
    if how.settings {
        let mut set = |name: &str, value: &str| {
            if menu.var(name) != value {
                block += &format!("set {name}={}\n", script::quote(value));
            }
        };
        set("timeout", &state.timeout.to_string());
        if !(state.style == "menu" && menu.var("timeout_style").is_empty()) {
            set("timeout_style", &state.style);
        }
        if state.default != "saved" {
            let new = script::run(&out, world)?.entries;
            let now = resolve(Some(menu.var("default")).filter(|d| !d.is_empty()).unwrap_or("0"), &new).map(|p| path_key(&p, &new));
            if base_saves || now.as_deref() != Some(&state.default) {
                set("default", &state.default);
            }
        }
        let mode = !(menu.var("gfxmode") == state.gfxmode || menu.var("gfxmode").is_empty() && state.gfxmode == "auto");
        if mode {
            set("gfxmode", &state.gfxmode);
        }
        if how.save {
            block += "function savedefault { saved_entry=\"${chosen}\"; save_env saved_entry; }\nload_env\nif [ -n \"${saved_entry}\" ]; then set default=\"${saved_entry}\"; fi\n";
        }
        match (&state.look, &how.theme) {
            (Look::Original, _) => {}
            (Look::Plain { normal, highlight }, _) => {
                if !menu.var("theme").is_empty() {
                    block += "unset theme\n";
                }
                for (name, v) in [("menu_color_normal", normal), ("menu_color_highlight", highlight)] {
                    if v != menu.var(name) {
                        block += &if v.is_empty() { format!("unset {name}\n") } else { format!("set {name}={v}\n") };
                    }
                }
            }
            (_, Some(t)) => {
                if !menu.vars.contains_key("theme") && !menu.fonts.iter().any(|f| f == "unicode" || f.contains("unicode")) {
                    block += "insmod all_video\ninsmod gfxterm\ninsmod png\ninsmod gfxmenu\nloadfont unicode\n";
                }
                for f in &t.fonts {
                    block += &format!("loadfont {}\n", script::quote(f));
                }
                block += &format!("set theme={}\nexport theme\n", script::quote(&t.file));
                if !text.contains("gfxterm") {
                    block += "terminal_output gfxterm\n";
                }
            }
            _ => {}
        }
        if mode && text.contains("gfxterm") {
            // The screen is already on: only a new start of it changes its size.
            block += "terminal_output console\nterminal_output gfxterm\n";
        }
    }
    if !how.rotation.is_empty() {
        block += &format!("# A different look at every start\nload_env {TURN}\n");
        let last = how.rotation.len();
        // The one after the last is the first again, and so is anything unknown.
        for n in (2..=last).chain([1]) {
            block += &match (n, last) {
                (1, 1) => String::new(),
                (1, _) => "else\n".to_string(),
                (2, _) => format!("if [ \"${{{TURN}}}\" = \"1\" ]; then\n"),
                _ => format!("elif [ \"${{{TURN}}}\" = \"{}\" ]; then\n", n - 1),
            };
            let t = &how.rotation[n - 1];
            block += &format!("  set {TURN}={n}\n");
            for f in &t.fonts {
                block += &format!("  loadfont {}\n", script::quote(f));
            }
            block += &format!("  set theme={}\n", script::quote(&t.file));
        }
        if last > 1 {
            block += "fi\n";
        }
        block += &format!("export theme\nsave_env {TURN}\n");
    }
    if how.generated && !how.settings {
        block += "# The entries above were arranged by Korogrub.\n";
    }
    if !block.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out += &format!("{BEGIN}: settings made in Korogrub. Delete these lines to undo them.\n{block}{END}\n");
    }
    Ok(out)
}

/// The settings for /etc/default/grub.
pub fn write_defaults(text: &str, state: &State, theme: Option<&str>) -> String {
    use crate::defaults::{get, set};
    let mut t = set(text, "GRUB_TIMEOUT", Some(&state.timeout.to_string()));
    if !(state.style == "menu" && get(&t, "GRUB_TIMEOUT_STYLE").is_none()) {
        t = set(&t, "GRUB_TIMEOUT_STYLE", Some(&state.style));
    }
    if state.default == "saved" {
        t = set(&t, "GRUB_DEFAULT", Some("saved"));
        t = set(&t, "GRUB_SAVEDEFAULT", Some("true"));
    } else {
        // "0" means the first entry, and stays that way when the user kept it.
        let first = state.entries.iter().find(|e| !e.hidden).map(|e| e.key.replace('>', ">>"));
        let zero = first.as_deref() == Some(&state.default) && get(&t, "GRUB_DEFAULT").is_none_or(|d| d == "0");
        t = set(&t, "GRUB_DEFAULT", Some(if zero { "0" } else { &state.default }));
        t = set(&t, "GRUB_SAVEDEFAULT", None);
    }
    if get(&t, "GRUB_GFXMODE").as_deref().unwrap_or("auto") != state.gfxmode {
        t = set(&t, "GRUB_GFXMODE", Some(&state.gfxmode));
    }
    t = set(&t, "GRUB_THEME", theme);
    if theme.is_some() && get(&t, "GRUB_TERMINAL_OUTPUT").is_some_and(|o| !o.contains("gfxterm")) {
        t = set(&t, "GRUB_TERMINAL_OUTPUT", None);
    }
    if theme.is_some() && get(&t, "GRUB_TERMINAL").is_some_and(|o| !o.contains("gfxterm")) {
        t = set(&t, "GRUB_TERMINAL", None);
    }
    if let Look::Plain { normal, highlight } = &state.look {
        t = set(&t, "GRUB_COLOR_NORMAL", Some(normal.as_str()).filter(|c| !c.is_empty()));
        t = set(&t, "GRUB_COLOR_HIGHLIGHT", Some(highlight.as_str()).filter(|c| !c.is_empty()));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    const HAND: &str = include_str!("../tests/data/handwritten.cfg");
    const MADE: &str = include_str!("../tests/data/generated.cfg");
    fn locate(p: &str) -> Option<PathBuf> {
        let p = p.rsplit(')').next().unwrap();
        (p.contains("vmlinuz") || p.contains("initramfs") || p.contains("theme.txt") || p.contains("unicode")).then(|| Path::new("/nowhere").join(&p[1..]))
    }
    fn world(env: &[(&str, &str)]) -> World<'static> {
        World { env: env.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<HashMap<_, _>>(), efi: true, locate: &locate }
    }
    fn how(settings: bool, generated: bool) -> How {
        How { settings, generated, classes: false, save: false, theme: None, rotation: Vec::new() }
    }
    fn titles(t: &str) -> Vec<String> {
        script::run(t, &world(&[])).unwrap().entries.iter().filter(|e| !e.hidden).map(|e| e.title.clone()).collect()
    }

    #[test]
    fn reads_a_handwritten_file() {
        let s = read(HAND, &world(&[("last_theme", "rain")]), false).unwrap();
        assert_eq!((s.timeout, s.style.as_str(), s.default.as_str()), (8, "menu", "saved"));
        assert_eq!(s.entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["arch", "game", "windows", "arch-safe", "bios", "restart", "off"]);
        assert_eq!(s.look, Look::Original);
        let m = script::run(HAND, &world(&[("last_theme", "rain")])).unwrap();
        assert_eq!(m.var("theme"), "/boot/grub/themes/matrix-corridor/theme.txt");
        assert_eq!(m.saved["last_theme"], "corridor");
        assert_eq!(m.var("kernel"), "linux-zen3");
    }
    #[test]
    fn reads_a_generated_file() {
        let s = read(MADE, &world(&[]), true).unwrap();
        assert_eq!(s.timeout, 5);
        assert_eq!(s.entries.len(), 4);
        assert_eq!(s.entries[0].title, "Arch Linux");
        assert!(s.entries[1].submenu && s.entries[1].children.len() == 2);
        assert_eq!(s.default, s.entries[0].key);
        assert_eq!(s.look, Look::Plain { normal: "".into(), highlight: "".into() });
    }
    #[test]
    fn nothing_changed_changes_nothing() {
        for (t, g) in [(HAND, false), (MADE, true)] {
            let w = world(&[]);
            let s = read(t, &w, g).unwrap();
            assert_eq!(build(t, &s, how(true, g), &w).unwrap(), t);
        }
    }
    #[test]
    fn everything_can_be_undone() {
        let w = world(&[]);
        let old = read(HAND, &w, false).unwrap();
        let mut s = old.clone();
        s.timeout = 3;
        s.default = "windows".into();
        s.gfxmode = "1920x1080,auto".into();
        s.entries.swap(0, 2);
        s.entries[1].hidden = true;
        s.entries[0].title = "Win's \"$11\"".into();
        s.entries.insert(1, Edit { key: "korogrub-x".into(), title: "Mine".into(), custom: Some("  echo hi".into()), ..Edit::default() });
        s.look = Look::Theme { path: "x".into() };
        let theme = ThemePath { file: "/boot/grub/themes/korogrub-a/theme.txt".into(), fonts: vec!["/boot/grub/themes/korogrub-a/f.pf2".into()] };
        let new = build(HAND, &s, How { theme: Some(theme), classes: true, ..how(true, false) }, &w).unwrap();
        assert_eq!(titles(&new), ["Win's \"$11\"", "Mine", "Arch Linux", "Arch Linux (standard kernel, safe)", "BIOS settings", "Restart", "Shut down"]);
        let seen = read(&new, &w, false).unwrap();
        assert_eq!((seen.timeout, seen.default.as_str(), seen.gfxmode.as_str()), (3, "windows", "1920x1080,auto"));
        assert_eq!(seen.entries, s.entries);
        assert_eq!(seen.look, Look::Theme { path: "/nowhere/boot/grub/themes/korogrub-a".into() });
        // The marks of another program still surround its own entry only.
        let (a, b) = (new.find("# --- game begin").unwrap(), new.find("# --- game end").unwrap());
        assert!(new[a..b].contains("--id game") && new[a..b].matches("menuentry").count() == 1);
        assert_eq!(build(&new, &old, how(true, false), &w).unwrap(), HAND);
    }
    #[test]
    fn remembers_when_asked() {
        let w = world(&[("saved_entry", "b")]);
        let t = "set timeout=5\nmenuentry A --id a { linux /a; }\nmenuentry B --id b {\n  linux /b\n}\nmenuentry Off --id off { halt }\n";
        let old = read(t, &w, false).unwrap();
        assert_eq!(old.default, "a");
        let s = State { default: "saved".into(), ..old.clone() };
        let new = build(t, &s, how(true, false), &w).unwrap();
        assert_eq!(new.matches(SAVE).count(), 2);
        assert_eq!(read(&new, &w, false).unwrap().default, "saved");
        assert_eq!(script::run(&new, &w).unwrap().var("default"), "b");
        assert_eq!(build(&new, &old, how(true, false), &w).unwrap(), t);
    }
    #[test]
    fn edits_survive_a_new_mkconfig() {
        let w = world(&[]);
        let mut s = read(MADE, &w, true).unwrap();
        s.entries[1].hidden = true;
        s.entries[0].title = "My Linux".into();
        s.entries[3].title = "Setup".into();
        s.entries.rotate_right(1);
        let one = build(MADE, &s, how(false, true), &w).unwrap();
        assert_eq!(titles(&one), ["Setup", "My Linux", "Windows Boot Manager"]);
        // The result can be read and changed again, and a fresh file gets the same result.
        let again = read(&one, &w, true).unwrap();
        assert_eq!(again.entries, s.entries);
        assert_eq!(build(&one, &again, how(false, true), &w).unwrap(), one);
        assert_eq!(build(MADE, &again, how(false, true), &w).unwrap(), one);
    }
    #[test]
    fn finds_defaults() {
        let m = script::run(MADE, &world(&[])).unwrap();
        assert_eq!(resolve("1>0", &m.entries), Some(vec![1, 0]));
        assert_eq!(resolve("Windows Boot Manager", &m.entries), Some(vec![2]));
        assert_eq!(resolve("nothing", &m.entries), None);
    }
    #[test]
    fn explains_broken_files() {
        assert_eq!(script::run("set a=1\nif true; then\n", &world(&[])).unwrap_err().line, 3);
        assert!(script::run("}\n", &world(&[])).is_err());
    }

    #[test]
    fn says_that_the_look_changes() {
        // The owner's own rotation: rain, corridor, trace.
        let w = world(&[("last_theme", "rain")]);
        let names: Vec<String> = turns(HAND, &w).iter().map(|t| t.split('/').rev().nth(1).unwrap().to_string()).collect();
        assert_eq!(names, ["matrix-corridor", "matrix-trace", "matrix-rain"]);
        assert_eq!(later(HAND, &w, 2)["last_theme"], "trace");
    }
    #[test]
    fn takes_turns() {
        for (text, generated) in [(HAND, false), (MADE, true)] {
            let w = world(&[]);
            let state = read(text, &w, generated).unwrap();
            let rotation: Vec<ThemePath> = ["a", "b", "c"].iter().map(|n| ThemePath { file: format!("/boot/grub/themes/{n}/theme.txt"), fonts: vec![] }).collect();
            let how = How { settings: !generated, generated, classes: false, save: false, theme: None, rotation: rotation.clone() };
            let new = build(text, &state, how, &w).unwrap();
            assert_eq!(turns(&new, &w), rotation.iter().map(|t| t.file.clone()).collect::<Vec<_>>());
            // After the last one the first follows, and a number that no longer exists starts again.
            for (was, now) in [("3", "a"), ("9", "a"), ("1", "b"), ("2", "c")] {
                assert_eq!(turns(&new, &world(&[("korogrub_look", was)]))[0], format!("/boot/grub/themes/{now}/theme.txt"));
            }
            assert_eq!(strip(&new).trim_end(), text.trim_end());
        }
    }
}
