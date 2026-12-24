//! Reads GRUB's script language and runs it far enough to know which menu it would show.
//! Nothing here changes anything: commands that boot, write or load are only noted.
use std::collections::HashMap;
use std::path::PathBuf;

pub type Span = std::ops::Range<usize>;
/// `if` with this condition is how Korogrub hides an entry: GRUB never runs it, and it can be shown again.
pub const HIDE: &str = "if [ \"korogrub\" = \"hidden\" ]; then";

#[derive(Debug, Clone)]
enum Part {
    Text(String),
    /// Name, and whether it is inside quotes (then it stays one word).
    Var(String, bool),
}
#[derive(Debug, Clone)]
struct Word {
    parts: Vec<Part>,
    quoted: bool,
    span: Span,
}
#[derive(Debug, Clone)]
struct Block {
    span: Span,
    body: Vec<Cmd>,
}
#[derive(Debug, Clone)]
struct Cmd {
    span: Span,
    kind: Kind,
}
#[derive(Debug, Clone)]
enum Kind {
    Run(Vec<Word>, Option<Block>),
    If(Vec<(Vec<Cmd>, Vec<Cmd>)>, Vec<Cmd>),
    While(bool, Vec<Cmd>, Vec<Cmd>),
    For(String, Vec<Word>, Vec<Cmd>),
    Function(String, Vec<Cmd>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub line: usize,
    pub text: String,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.text)
    }
}
impl std::error::Error for Error {}

struct Parser<'a> {
    src: &'a [u8],
    at: usize,
}
const KEYWORDS: &[&str] = &["then", "elif", "else", "fi", "do", "done", "}"];

impl Parser<'_> {
    fn fail<T>(&self, text: impl Into<String>) -> Result<T, Error> {
        let to = self.at.min(self.src.len());
        Err(Error { line: 1 + self.src[..to].iter().filter(|b| **b == b'\n').count(), text: text.into() })
    }
    fn peek(&self) -> u8 {
        self.src.get(self.at).copied().unwrap_or(0)
    }
    fn blanks(&mut self) {
        loop {
            match self.peek() {
                b' ' | b'\t' | b'\r' => self.at += 1,
                b'\\' if self.src.get(self.at + 1) == Some(&b'\n') => self.at += 2,
                b'#' => {
                    while self.at < self.src.len() && self.peek() != b'\n' {
                        self.at += 1;
                    }
                }
                _ => return,
            }
        }
    }
    fn gaps(&mut self) {
        loop {
            self.blanks();
            if !matches!(self.peek(), b'\n' | b';') {
                return;
            }
            self.at += 1;
        }
    }
    /// The bare word that starts here, for keywords.
    fn bare(&self) -> &str {
        let end = self.src[self.at..].iter().position(|b| b" \t\r\n;\"'$\\#".contains(b)).map_or(self.src.len(), |n| self.at + n);
        std::str::from_utf8(&self.src[self.at..end]).unwrap_or("")
    }
    fn keyword(&mut self, word: &str) -> Result<(), Error> {
        self.gaps();
        if self.bare() != word {
            return self.fail(format!("\"{word}\" expected"));
        }
        self.at += word.len();
        Ok(())
    }
    fn name(&mut self) -> String {
        let start = self.at;
        let braces = self.peek() == b'{';
        if braces {
            self.at += 1;
            while self.at < self.src.len() && self.peek() != b'}' {
                self.at += 1;
            }
            self.at += 1;
            return String::from_utf8_lossy(&self.src[start + 1..(self.at - 1).min(self.src.len())]).into_owned();
        }
        if b"@#*?".contains(&self.peek()) {
            self.at += 1;
        } else if self.peek().is_ascii_digit() {
            while self.peek().is_ascii_digit() {
                self.at += 1;
            }
        } else {
            while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
                self.at += 1;
            }
        }
        String::from_utf8_lossy(&self.src[start..self.at]).into_owned()
    }
    fn word(&mut self) -> Result<Word, Error> {
        let start = self.at;
        let (mut parts, mut text, mut quoted) = (Vec::new(), Vec::new(), false);
        let flush = |text: &mut Vec<u8>, parts: &mut Vec<Part>| {
            if !text.is_empty() {
                parts.push(Part::Text(String::from_utf8_lossy(&std::mem::take(text)).into_owned()));
            }
        };
        while self.at < self.src.len() {
            match self.peek() {
                b' ' | b'\t' | b'\r' | b'\n' | b';' => break,
                b'\\' => {
                    self.at += 1;
                    if self.peek() != b'\n' {
                        text.push(self.peek());
                    }
                    self.at += 1;
                }
                b'\'' => {
                    quoted = true;
                    let end = self.src[self.at + 1..].iter().position(|b| *b == b'\'');
                    let Some(end) = end else { return self.fail("a ' is never closed") };
                    text.extend(&self.src[self.at + 1..self.at + 1 + end]);
                    self.at += end + 2;
                }
                b'"' => {
                    quoted = true;
                    self.at += 1;
                    loop {
                        if self.at >= self.src.len() {
                            self.at = start;
                            return self.fail("a \" is never closed");
                        }
                        match self.peek() {
                            b'"' => break,
                            b'\\' => {
                                let next = self.src.get(self.at + 1).copied().unwrap_or(0);
                                if !b"$\"\\\n".contains(&next) {
                                    text.push(b'\\');
                                }
                                if next != b'\n' {
                                    text.push(next);
                                }
                                self.at += 2;
                            }
                            b'$' => {
                                self.at += 1;
                                flush(&mut text, &mut parts);
                                let name = self.name();
                                if name.is_empty() { text.push(b'$') } else { parts.push(Part::Var(name, true)) }
                            }
                            c => {
                                text.push(c);
                                self.at += 1;
                            }
                        }
                    }
                    self.at += 1;
                }
                b'$' => {
                    self.at += 1;
                    flush(&mut text, &mut parts);
                    let name = self.name();
                    if name.is_empty() { text.push(b'$') } else { parts.push(Part::Var(name, false)) }
                }
                c => {
                    text.push(c);
                    self.at += 1;
                }
            }
        }
        flush(&mut text, &mut parts);
        Ok(Word { parts, quoted, span: start..self.at })
    }
    fn block(&mut self) -> Result<Block, Error> {
        let start = self.at;
        self.at += 1;
        let body = self.list()?;
        if self.bare() != "}" {
            return self.fail("a { is never closed");
        }
        self.at += 1;
        Ok(Block { span: start..self.at, body })
    }
    /// Commands up to a word that belongs to whoever called this.
    fn list(&mut self) -> Result<Vec<Cmd>, Error> {
        let mut all = Vec::new();
        loop {
            self.gaps();
            if self.at >= self.src.len() || KEYWORDS.contains(&self.bare()) {
                return Ok(all);
            }
            all.push(self.command()?);
        }
    }
    fn command(&mut self) -> Result<Cmd, Error> {
        let start = self.at;
        let kind = match self.bare() {
            "if" => {
                self.at += 2;
                let (mut arms, mut other) = (Vec::new(), Vec::new());
                loop {
                    let test = self.list()?;
                    self.keyword("then")?;
                    arms.push((test, self.list()?));
                    match self.bare() {
                        "elif" => self.at += 4,
                        "else" => {
                            self.at += 4;
                            other = self.list()?;
                            break;
                        }
                        _ => break,
                    }
                }
                self.keyword("fi")?;
                Kind::If(arms, other)
            }
            w @ ("while" | "until") => {
                let until = w == "until";
                self.at += 5;
                let test = self.list()?;
                self.keyword("do")?;
                let body = self.list()?;
                self.keyword("done")?;
                Kind::While(until, test, body)
            }
            "for" => {
                self.at += 3;
                self.blanks();
                let name = self.name();
                self.keyword("in")?;
                let mut words = Vec::new();
                loop {
                    self.blanks();
                    if matches!(self.peek(), b'\n' | b';' | 0) {
                        break;
                    }
                    words.push(self.word()?);
                }
                self.keyword("do")?;
                let body = self.list()?;
                self.keyword("done")?;
                Kind::For(name, words, body)
            }
            "function" => {
                self.at += 8;
                self.blanks();
                let name = self.bare().to_string();
                self.at += name.len();
                self.gaps();
                if self.peek() != b'{' {
                    return self.fail("\"{\" expected");
                }
                Kind::Function(name, self.block()?.body)
            }
            _ => {
                let (mut words, mut block) = (Vec::new(), None);
                loop {
                    self.blanks();
                    if matches!(self.peek(), b'\n' | b';') || self.at >= self.src.len() {
                        break;
                    }
                    if self.bare() == "{" {
                        block = Some(self.block()?);
                        break;
                    }
                    if self.bare() == "}" {
                        break;
                    }
                    words.push(self.word()?);
                }
                Kind::Run(words, block)
            }
        };
        Ok(Cmd { span: start..self.at, kind })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub title: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub submenu: bool,
    pub children: Vec<Entry>,
    pub hidden: bool,
    /// Which command of the file made it; None when it comes from another file.
    pub part: Option<usize>,
    pub span: Span,
    pub title_span: Span,
    /// From `{` to `}`.
    pub block: Span,
    /// The whole `if` that hides it.
    pub hide: Option<Span>,
}
impl Entry {
    pub fn key(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.title)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Menu {
    pub vars: HashMap<String, String>,
    pub entries: Vec<Entry>,
    /// Font files the script loads, first to last; "unicode" is GRUB's own.
    pub fonts: Vec<String>,
    /// The commands of the file itself.
    pub parts: Vec<Span>,
    /// What `save_env` would write.
    pub saved: HashMap<String, String>,
}
impl Menu {
    pub fn var(&self, name: &str) -> &str {
        self.vars.get(name).map_or("", |s| s)
    }
}

/// What a script may ask about the computer.
pub struct World<'a> {
    pub env: HashMap<String, String>,
    pub efi: bool,
    /// Where a path that GRUB uses is in this system.
    pub locate: &'a dyn Fn(&str) -> Option<PathBuf>,
}

struct Machine<'a> {
    world: &'a World<'a>,
    menu: Menu,
    functions: HashMap<String, Vec<Cmd>>,
    arguments: Vec<Vec<String>>,
    status: bool,
    steps: usize,
    part: Option<usize>,
    hidden: Option<Span>,
    depth: usize,
}

pub fn run(src: &str, world: &World) -> Result<Menu, Error> {
    let commands = parse(src)?;
    let mut m = Machine {
        world,
        menu: Menu { parts: commands.iter().map(|c| c.span.clone()).collect(), ..Menu::default() },
        functions: HashMap::new(),
        arguments: vec![Vec::new()],
        status: true,
        steps: 0,
        part: None,
        hidden: None,
        depth: 0,
    };
    for (k, v) in [
        ("grub_platform", if world.efi { "efi" } else { "pc" }), ("grub_cpu", if world.efi { "x86_64" } else { "i386" }),
        ("root", "hd0"), ("prefix", "(hd0)/boot/grub"), ("config_directory", "(hd0)/boot/grub"), ("menuentry_id_option", "--id"),
        ("feature_menuentry_id", "y"), ("feature_menuentry_options", "y"), ("feature_timeout_style", "y"), ("feature_default_font_path", "y"),
        ("feature_all_video_module", "y"), ("feature_platform_search_hint", "y"), ("feature_nativedisk_cmd", "y"), ("feature_chainloader_bpb", "y"),
        ("feature_ntldr", "y"), ("feature_200_final", "y"), ("lang", ""),
    ] {
        m.menu.vars.insert(k.into(), v.into());
    }
    let mut entries = Vec::new();
    for (n, c) in commands.iter().enumerate() {
        m.part = Some(n);
        m.run(std::slice::from_ref(c), src, &mut entries);
    }
    m.menu.entries = entries;
    Ok(m.menu)
}

fn parse(src: &str) -> Result<Vec<Cmd>, Error> {
    let mut p = Parser { src: src.as_bytes(), at: 0 };
    let all = p.list()?;
    if p.at < p.src.len() {
        let word = p.bare().to_string();
        return p.fail(format!("\"{word}\" does not belong here"));
    }
    Ok(all)
}

impl Machine<'_> {
    fn value(&self, name: &str) -> String {
        let args = self.arguments.last().expect("never empty");
        match name {
            "@" | "*" => args.join(" "),
            "#" => args.len().to_string(),
            "?" => if self.status { "0" } else { "1" }.into(),
            n if n.parse::<usize>().is_ok() => n.parse::<usize>().ok().and_then(|n| args.get(n.wrapping_sub(1))).cloned().unwrap_or_default(),
            n => self.menu.var(n).to_string(),
        }
    }
    fn expand(&self, words: &[Word]) -> Vec<(String, Span)> {
        let mut out = Vec::new();
        for w in words {
            let (mut now, mut any) = (String::new(), w.quoted);
            for p in &w.parts {
                match p {
                    Part::Text(t) => {
                        now += t;
                        any = true;
                    }
                    Part::Var(n, true) => now += &self.value(n),
                    Part::Var(n, false) => {
                        let v = self.value(n);
                        for (i, piece) in v.split_whitespace().enumerate() {
                            if i > 0 {
                                out.push((std::mem::take(&mut now), w.span.clone()));
                            }
                            now += piece;
                            any = true;
                        }
                    }
                }
            }
            if any {
                out.push((now, w.span.clone()));
            }
        }
        out
    }
    fn run(&mut self, commands: &[Cmd], src: &str, entries: &mut Vec<Entry>) {
        if self.depth > 40 {
            return;
        }
        self.depth += 1;
        for c in commands {
            self.steps += 1;
            if self.steps > 200_000 {
                break; // a loop that waits for something only GRUB can see
            }
            match &c.kind {
                Kind::If(arms, _) if src[c.span.clone()].starts_with(HIDE) => {
                    let before = self.hidden.replace(c.span.clone());
                    self.run(&arms[0].1, src, entries);
                    self.hidden = before;
                }
                Kind::If(arms, other) => {
                    let mut done = false;
                    for (test, body) in arms {
                        self.run(test, src, entries);
                        if self.status {
                            self.run(body, src, entries);
                            done = true;
                            break;
                        }
                    }
                    if !done {
                        self.status = true;
                        self.run(other, src, entries);
                    }
                }
                Kind::While(until, test, body) => loop {
                    self.run(test, src, entries);
                    if self.status == *until || self.steps > 200_000 {
                        self.status = true;
                        break;
                    }
                    self.run(body, src, entries);
                },
                Kind::For(name, words, body) => {
                    for (v, _) in self.expand(words) {
                        self.menu.vars.insert(name.clone(), v);
                        self.run(body, src, entries);
                    }
                }
                Kind::Function(name, body) => {
                    self.functions.insert(name.clone(), body.clone());
                }
                Kind::Run(words, block) => self.command(c, words, block.as_ref(), src, entries),
            }
        }
        self.depth -= 1;
    }
    fn command(&mut self, c: &Cmd, words: &[Word], block: Option<&Block>, src: &str, entries: &mut Vec<Entry>) {
        let words = self.expand(words);
        let Some(((name, _), args)) = words.split_first() else { return };
        let arg = |n: usize| args.get(n).map_or("", |a| a.0.as_str());
        if let (true, None, Some((k, v))) = (args.is_empty(), block, name.split_once('=')) {
            self.menu.vars.insert(k.into(), v.into());
            self.status = true;
            return;
        }
        if let Some(body) = self.functions.get(name).cloned() {
            self.arguments.push(args.iter().map(|a| a.0.clone()).collect());
            self.run(&body, src, entries);
            self.arguments.pop();
            return;
        }
        self.status = true;
        match name.as_str() {
            "menuentry" | "submenu" => {
                let Some(block) = block else { return };
                let mut e = Entry {
                    submenu: name == "submenu",
                    hidden: self.hidden.is_some(),
                    hide: self.hidden.clone(),
                    part: self.part,
                    span: c.span.clone(),
                    block: block.span.clone(),
                    ..Entry::default()
                };
                let (mut n, mut titled) = (0, false);
                while n < args.len() {
                    let (word, span) = &args[n];
                    let (flag, inline) = word.split_once('=').map_or((word.as_str(), None), |(f, v)| (f, Some(v.to_string())));
                    let mut take = || inline.clone().unwrap_or_else(|| {
                        n += 1;
                        args.get(n).map(|a| a.0.clone()).unwrap_or_default()
                    });
                    match flag {
                        "--class" | "-c" => e.classes.push(take()),
                        "--id" => e.id = Some(take()),
                        "--users" | "--hotkey" | "--source" => drop(take()),
                        _ if word.starts_with("--") => {}
                        _ if !titled => {
                            titled = true;
                            e.title = word.clone();
                            e.title_span = span.clone();
                        }
                        _ => {}
                    }
                    n += 1;
                }
                if e.submenu {
                    let vars = self.menu.vars.clone();
                    let mut children = Vec::new();
                    let hidden = self.hidden.take();
                    self.run(&block.body, src, &mut children);
                    self.hidden = hidden;
                    e.children = children;
                    self.menu.vars = vars;
                    self.status = true;
                }
                entries.push(e);
            }
            "set" => if let Some((k, v)) = arg(0).split_once('=') {
                self.menu.vars.insert(k.into(), v.into());
            },
            "unset" => for (a, _) in args {
                self.menu.vars.remove(a);
            },
            "load_env" => {
                let only: Vec<&str> = args.iter().map(|a| a.0.as_str()).filter(|a| !a.starts_with('-')).collect();
                for (k, v) in &self.world.env {
                    if only.is_empty() || args[0].0.starts_with('-') || only.contains(&k.as_str()) {
                        self.menu.vars.insert(k.clone(), v.clone());
                    }
                }
            }
            "save_env" => for (a, _) in args.iter().filter(|a| !a.0.starts_with('-')) {
                let v = self.menu.var(a).to_string();
                self.menu.saved.insert(a.clone(), v);
            },
            "[" | "test" => {
                let list: Vec<&str> = args.iter().map(|a| a.0.as_str()).filter(|a| name != "[" || *a != "]").collect();
                self.status = self.test(&list);
            }
            "false" => self.status = false,
            "loadfont" => for (a, _) in args {
                let there = !a.contains('/') || (self.world.locate)(a).is_some();
                self.status &= there;
                if there && !self.menu.fonts.contains(a) {
                    self.menu.fonts.push(a.clone());
                }
            },
            "source" | "configfile" | "." => {
                match (self.world.locate)(arg(0)).and_then(|p| std::fs::read_to_string(p).ok()).map(|t| (parse(&t), t)) {
                    Some((Ok(list), text)) => {
                        let part = self.part.take();
                        let mut more = Vec::new();
                        self.run(&list, &text, &mut more);
                        more.iter_mut().for_each(|e| e.part = None);
                        entries.append(&mut more);
                        self.part = part;
                    }
                    _ => self.status = false,
                }
            }
            "background_image" => {
                self.menu.vars.insert("korogrub_background".into(), args.iter().map(|a| &a.0).rfind(|a| !a.starts_with('-')).cloned().unwrap_or_default());
            }
            // Only GRUB itself can answer this.
            "keystatus" => self.status = false,
            _ => {}
        }
    }
    fn test(&self, a: &[&str]) -> bool {
        if let Some(n) = a.iter().rposition(|x| *x == "-o") {
            return self.test(&a[..n]) || self.test(&a[n + 1..]);
        }
        if let Some(n) = a.iter().rposition(|x| *x == "-a") {
            return self.test(&a[..n]) && self.test(&a[n + 1..]);
        }
        let num = |s: &str| s.parse::<i64>().unwrap_or(0);
        match a {
            [] => false,
            ["!", rest @ ..] => !self.test(rest),
            ["(", rest @ .., ")"] => self.test(rest),
            [x] => !x.is_empty(),
            ["-z", x] => x.is_empty(),
            ["-n", x] => !x.is_empty(),
            ["-f" | "-e" | "-s", x] => (self.world.locate)(x).is_some_and(|p| !p.is_dir()),
            ["-d", x] => (self.world.locate)(x).is_some_and(|p| p.is_dir()),
            [x, "=" | "==", y] => x == y,
            [x, "!=", y] => x != y,
            [x, "<", y] => x < y,
            [x, ">", y] => x > y,
            [x, "-eq", y] => num(x) == num(y),
            [x, "-ne", y] => num(x) != num(y),
            [x, "-lt", y] => num(x) < num(y),
            [x, "-le", y] => num(x) <= num(y),
            [x, "-gt", y] => num(x) > num(y),
            [x, "-ge", y] => num(x) >= num(y),
            _ => false,
        }
    }
}

/// Reads the block of variables GRUB keeps between starts.
pub fn read_env(text: &str) -> HashMap<String, String> {
    text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.replace("\\\\", "\\"))).collect()
}

/// A text as one word that GRUB reads back unchanged.
pub fn quote(text: &str) -> String {
    quote_like(text, "'")
}
/// The same, with the quotation marks that were there.
pub fn quote_like(text: &str, old: &str) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if text.contains('\'') || old.starts_with('"') {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$"))
    } else {
        format!("'{text}'")
    }
}
