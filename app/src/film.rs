//! Plays intros in the window as the start-up player does: every picture at its time, sound and picture on one clock.
//! ffmpeg reads the videos. The pictures are drawn over the page by `draw`, without passing through it.
use crate::Event;
use korogrub_core::intro::Cut;
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;

const RATE: usize = 48000;
const FPS: f64 = 60.0;

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Facts {
    pub length: f64,
    pub w: usize,
    pub h: usize,
    pub fps: f64,
    pub codec: String,
    pub pixels: String,
    pub audio: String,
}
/// One piece of what plays: a black pause, or a part of a video.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Part {
    pub black: f64,
    pub file: String,
    pub cut: Cut,
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Reel {
    pub parts: Vec<Part>,
    pub sound: bool,
    pub volume: f64,
    pub from: f64,
    /// The size of the pictures: more than the place in the window is of no use.
    pub w: usize,
    pub h: usize,
}
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}
#[derive(Default)]
struct Now {
    frame: Option<Arc<Frame>>,
    at: f64,
    length: f64,
    playing: bool,
    late: u32,
    shown: u32,
    note: String,
    /// x, y, w, h in the window's own points; nothing is drawn without it.
    place: Option<[i32; 4]>,
}
#[derive(Clone)]
pub struct Film {
    now: Arc<Mutex<Now>>,
    /// Goes up when something else starts: whatever has an older number ends.
    turn: Arc<AtomicU64>,
    sounds: Arc<Mutex<HashMap<String, Arc<Vec<u8>>>>>,
    proxy: EventLoopProxy<Event>,
}

fn arg(t: f64) -> String {
    format!("{t:.4}")
}
/// What ffprobe says about a file. Remembered as long as the file does not change.
pub fn facts(file: &Path) -> Result<Facts, String> {
    type Known = HashMap<(PathBuf, u64, Option<std::time::SystemTime>), Facts>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let m = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let key = (file.to_path_buf(), m.len(), m.modified().ok());
    if let Some(f) = KNOWN.lock().unwrap().get_or_insert_default().get(&key) {
        return Ok(f.clone());
    }
    let out = Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(file).output().map_err(|e| format!("ffprobe: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| "This file cannot be read.".to_string())?;
    let list = v["streams"].as_array().cloned().unwrap_or_default();
    let find = |t: &str| list.iter().find(|s| s["codec_type"] == t && s["disposition"]["attached_pic"] != 1);
    let text = |s: &serde_json::Value| s.as_str().unwrap_or("").to_string();
    let video = find("video");
    let fps = video.map(|s| text(&s["avg_frame_rate"])).and_then(|r| { let (a, b) = r.split_once('/')?; Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?) }).filter(|f| f.is_finite()).unwrap_or(0.0);
    let f = Facts {
        length: text(&v["format"]["duration"]).parse().unwrap_or(0.0),
        w: video.and_then(|s| s["width"].as_u64()).unwrap_or(0) as usize,
        h: video.and_then(|s| s["height"].as_u64()).unwrap_or(0) as usize,
        fps,
        codec: video.map_or(String::new(), |s| text(&s["codec_name"])),
        pixels: video.map_or(String::new(), |s| text(&s["pix_fmt"])),
        audio: find("audio").map_or(String::new(), |s| text(&s["codec_name"])),
    };
    if f.length <= 0.0 || (video.is_none() && f.audio.is_empty()) {
        return Err("This file has no video or sound that can be read.".into());
    }
    KNOWN.lock().unwrap().get_or_insert_default().insert(key, f.clone());
    Ok(f)
}
impl Part {
    /// Its length after cutting.
    pub fn length(&self) -> Result<f64, String> {
        if self.file.is_empty() {
            return Ok(self.black.clamp(0.0, 60.0));
        }
        let whole = facts(Path::new(&self.file))?.length;
        let to = if self.cut.to > 0.0 { self.cut.to.min(whole) } else { whole };
        Ok((to - self.cut.from.max(0.0)).max(0.05))
    }
}
/// The filters for the picture. `skip` is how much of the cut part is left out at its start.
pub fn picture(p: &Part, skip: f64, w: usize, h: usize, fps: f64) -> Result<String, String> {
    let (len, c) = (p.length()?, &p.cut);
    let mut f = format!("setpts=PTS-STARTPTS+{}/TB", arg(skip));
    if c.fade_in > 0.0 {
        f += &format!(",fade=t=in:st=0:d={}", arg(c.fade_in));
    }
    if c.fade_out > 0.0 {
        f += &format!(",fade=t=out:st={}:d={}", arg((len - c.fade_out).max(0.0)), arg(c.fade_out));
    }
    Ok(format!("{f},setpts=PTS-{}/TB,fps={fps},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1", arg(skip)))
}
/// The filters for the sound of the whole cut part. It is always exactly as long as the picture.
pub fn hearing(p: &Part) -> Result<String, String> {
    let (len, c) = (p.length()?, &p.cut);
    let mut f = format!("aresample={RATE}:async=1:first_pts=0,aformat=sample_fmts=s16:channel_layouts=stereo,volume={}", arg(c.volume.clamp(0.0, 4.0)));
    if c.fade_in > 0.0 {
        f += &format!(",afade=t=in:st=0:d={}", arg(c.fade_in));
    }
    if c.fade_out > 0.0 {
        f += &format!(",afade=t=out:st={}:d={}", arg((len - c.fade_out).max(0.0)), arg(c.fade_out));
    }
    Ok(format!("{f},apad=whole_dur={0},atrim=0:{0}", arg(len)))
}
/// Where the sound of a part comes from: a file and the second at which it begins.
pub fn sound_of(p: &Part) -> Option<(&str, f64)> {
    match p.cut.sound.as_str() {
        _ if p.file.is_empty() => None,
        "none" => None,
        "own" | "" => facts(Path::new(&p.file)).ok().filter(|f| !f.audio.is_empty()).map(|_| (p.file.as_str(), p.cut.from.max(0.0))),
        // Another sound begins with the picture.
        other => Some((other, 0.0)),
    }
}

/// Whether the graphics card can read a video: it does so with a small part of the work.
fn on_card(file: &str) -> bool {
    static KNOWN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    if let Some(k) = KNOWN.lock().unwrap().get_or_insert_default().get(file) {
        return *k;
    }
    let out = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-hwaccel", "vaapi", "-hwaccel_output_format", "vaapi", "-i", file, "-an", "-vf", &(card(320, 180) + "format=rgba"), "-frames:v", "1", "-f", "rawvideo", "-"]).stderr(Stdio::null()).output();
    let yes = out.is_ok_and(|o| o.status.success() && !o.stdout.is_empty());
    KNOWN.lock().unwrap().get_or_insert_default().insert(file.into(), yes);
    yes
}
fn card(w: usize, h: usize) -> String {
    format!("scale_vaapi=w={w}:h={h}:force_original_aspect_ratio=decrease:force_divisible_by=2:format=nv12,hwdownload,format=nv12,")
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
/// The speaker. `volume` is applied before; the desktop's own volume comes on top.
fn speaker(rate: usize) -> Result<Kill, String> {
    Command::new("pacat").args(["--playback", "--raw", "--format=s16le", "--channels=2", "--latency-msec=40", "--client-name=Korogrub", "--stream-name=Start-up intro"]).arg(format!("--rate={rate}"))
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(Kill).map_err(|e| format!("No sound: pacat: {e}"))
}

impl Film {
    pub fn new(proxy: EventLoopProxy<Event>) -> Film {
        Film { now: Arc::default(), turn: Arc::default(), sounds: Arc::default(), proxy }
    }
    pub fn place(&self, place: Option<[i32; 4]>) {
        self.now.lock().unwrap().place = place;
        let _ = self.proxy.send_event(Event::Frame);
    }
    /// What to draw, and where.
    pub fn picture(&self) -> Option<(Arc<Frame>, [i32; 4])> {
        let n = self.now.lock().unwrap();
        Some((n.frame.clone()?, n.place?))
    }
    pub fn told(&self) -> serde_json::Value {
        let n = self.now.lock().unwrap();
        serde_json::json!({ "at": n.at, "length": n.length, "playing": n.playing, "note": n.note, "shown": n.shown, "late": n.late })
    }
    /// Ends what plays; the last picture stays.
    pub fn pause(&self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        self.now.lock().unwrap().playing = false;
    }
    pub fn clear(&self) {
        self.pause();
        let mut n = self.now.lock().unwrap();
        (n.frame, n.at, n.length, n.note) = (None, 0.0, 0.0, String::new());
        drop(n);
        let _ = self.proxy.send_event(Event::Frame);
    }
    fn is(&self, turn: u64) -> bool {
        self.turn.load(Ordering::SeqCst) == turn
    }
    fn show(&self, turn: u64, frame: Arc<Frame>, at: f64) -> bool {
        let mut n = self.now.lock().unwrap();
        // Checked with the lock held: an ended film must not draw over the next one.
        if !self.is(turn) {
            return false;
        }
        (n.frame, n.at) = (Some(frame), at);
        n.shown += 1;
        drop(n);
        let _ = self.proxy.send_event(Event::Frame);
        true
    }

    fn sound(&self, p: &Part) -> Result<Arc<Vec<u8>>, String> {
        let bytes = (p.length()? * RATE as f64) as usize * 4;
        let Some((file, from)) = sound_of(p) else { return Ok(Arc::new(vec![0; bytes])) };
        let key = format!("{file} {:?} {:?}", p, std::fs::metadata(file).and_then(|m| m.modified()).ok());
        if let Some(s) = self.sounds.lock().unwrap().get(&key) {
            return Ok(s.clone());
        }
        let out = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-ss", &arg(from), "-i", file, "-vn", "-af", &hearing(p)?, "-f", "s16le", "-"]).output().map_err(|e| format!("ffmpeg: {e}"))?;
        if !out.status.success() {
            return Err(format!("The sound cannot be read. {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let mut data = out.stdout;
        data.resize(bytes, 0);
        let data = Arc::new(data);
        let mut all = self.sounds.lock().unwrap();
        if all.len() > 12 {
            all.clear();
        }
        all.insert(key, data.clone());
        Ok(data)
    }
    fn reader(p: &Part, skip: f64, w: usize, h: usize, one: bool) -> Result<(Kill, Receiver<Arc<Frame>>), String> {
        let left = p.length()? - skip;
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-nostdin"]);
        let mut first = String::new();
        if on_card(&p.file) {
            c.args(["-hwaccel", "vaapi", "-hwaccel_output_format", "vaapi"]);
            first = card(w, h);
        }
        c.args(["-ss", &arg(p.cut.from.max(0.0) + skip), "-t", &arg(left), "-i", &p.file, "-an", "-vf", &(first + &picture(p, skip, w, h, FPS)? + ",format=rgba")]);
        if one {
            c.args(["-frames:v", "1"]);
        }
        let mut child = Kill(c.args(["-f", "rawvideo", "-"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("ffmpeg: {e}"))?);
        let mut from = child.0.stdout.take().expect("piped");
        let (send, get) = sync_channel(10);
        std::thread::spawn(move || {
            loop {
                let mut px = vec![0; w * h * 4];
                if from.read_exact(&mut px).is_err() || send.send(Arc::new(Frame { w, h, px })).is_err() {
                    break;
                }
            }
        });
        Ok((child, get))
    }
    /// The part that plays at a moment, and how far it is.
    fn find(parts: &[Part], lengths: &[f64], at: f64) -> (usize, f64) {
        let mut begin = 0.0;
        for n in 0..parts.len() {
            if at < begin + lengths[n] - 0.001 {
                return (n, at - begin);
            }
            begin += lengths[n];
        }
        let n = parts.len() - 1;
        (n, (lengths[n] - 1.5 / FPS).max(0.0))
    }
    fn lengths(reel: &Reel) -> Result<Vec<f64>, String> {
        if reel.parts.is_empty() {
            return Err("There is nothing to play.".into());
        }
        reel.parts.iter().map(Part::length).collect()
    }
    fn size(reel: &Reel) -> (usize, usize) {
        (reel.w.clamp(160, 3840) & !1, reel.h.clamp(90, 2160) & !1)
    }
    fn black(w: usize, h: usize) -> Arc<Frame> {
        Arc::new(Frame { w, h, px: [0, 0, 0, 255].repeat(w * h) })
    }

    /// Shows one moment, while the user drags.
    pub fn still(&self, reel: &Reel) -> Result<(), String> {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let lengths = Self::lengths(reel)?;
        let (w, h) = Self::size(reel);
        {
            let mut n = self.now.lock().unwrap();
            (n.playing, n.length, n.at, n.note) = (false, lengths.iter().sum(), reel.from, String::new());
        }
        let (n, skip) = Self::find(&reel.parts, &lengths, reel.from);
        let frame = if reel.parts[n].file.is_empty() { Self::black(w, h) } else {
            let (_child, get) = Self::reader(&reel.parts[n], skip, w, h, true)?;
            get.recv_timeout(Duration::from_secs(8)).map_err(|_| "This moment of the video cannot be shown.".to_string())?
        };
        self.show(turn, frame, reel.from);
        Ok(())
    }
    /// Starts playing; what happens then is in `told`.
    pub fn play(&self, reel: Reel) -> Result<(), String> {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        let lengths = Self::lengths(&reel)?;
        let whole: f64 = lengths.iter().sum();
        {
            let mut n = self.now.lock().unwrap();
            (n.playing, n.length, n.at, n.late, n.shown, n.note) = (true, whole, reel.from, 0, 0, String::new());
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.run(turn, &reel, &lengths);
            let mut n = me.now.lock().unwrap();
            if me.is(turn) {
                n.playing = false;
                match r { Ok(()) => n.at = whole, Err(e) => n.note = e }
            }
        });
        Ok(())
    }
    fn run(&self, turn: u64, reel: &Reel, lengths: &[f64]) -> Result<(), String> {
        let (w, h) = Self::size(reel);
        // Like the player: all sound is ready before the first picture. Its volume there is squared.
        let mut pcm = Vec::new();
        if reel.sound {
            let all: Vec<_> = std::thread::scope(|t| {
                let jobs: Vec<_> = reel.parts.iter().map(|p| t.spawn(|| self.sound(p))).collect();
                jobs.into_iter().map(|j| j.join().expect("no panic")).collect()
            });
            for s in all {
                pcm.extend_from_slice(&s?);
            }
            let v = (reel.volume.clamp(0.0, 1.0) * reel.volume.clamp(0.0, 1.0) * 65536.0) as i32;
            pcm.as_chunks_mut::<2>().0.iter_mut().for_each(|s| *s = (((i16::from_le_bytes(*s) as i32) * v) >> 16).to_le_bytes()[..2].try_into().expect("two"));
        }
        let (first, skip) = Self::find(&reel.parts, lengths, reel.from);
        let open = |n: usize, skip: f64| -> Result<_, String> { if reel.parts[n].file.is_empty() { Ok(None) } else { Self::reader(&reel.parts[n], skip, w, h, false).map(Some) } };
        let mut part = open(first, skip)?;
        let mut ahead = None;
        let mut held = match &part {
            Some((_, get)) => Some(get.recv_timeout(Duration::from_secs(8)).map_err(|_| "This video cannot be played.".to_string())?),
            None => None,
        };
        let mut out = None;
        if reel.sound {
            match speaker(RATE) {
                Ok(mut s) => {
                    let mut to = s.0.stdin.take().expect("piped");
                    let at = ((reel.from * RATE as f64) as usize * 4).min(pcm.len());
                    std::thread::spawn(move || {
                        // Ends by itself when the speaker is stopped.
                        let _ = to.write_all(&pcm[at..]);
                    });
                    out = Some(s);
                }
                Err(e) => self.now.lock().unwrap().note = e,
            }
        }
        // The sound needs this long to reach the speaker.
        let t0 = Instant::now() + Duration::from_millis(if out.is_some() { 70 } else { 0 });
        let mut last = Instant::now();
        let mut begin = -skip; // of the current part, in seconds after t0
        for n in first..reel.parts.len() {
            if n > first {
                part = match ahead.take() { Some(p) => p, None => open(n, 0.0)? };
                held = None;
            }
            let from = if n == first { skip } else { 0.0 };
            if part.is_none() {
                self.show(turn, Self::black(w, h), reel.from + (begin + from).max(0.0));
            }
            let mut k = 0u32;
            loop {
                let time = from + k as f64 / FPS;
                if !self.is(turn) {
                    return Ok(());
                }
                if time >= lengths[n] {
                    break;
                }
                // The next video is opened early, so that there is no gap between two.
                if ahead.is_none() && n + 1 < reel.parts.len() && lengths[n] - time < 1.5 {
                    ahead = Some(open(n + 1, 0.0)?);
                }
                let frame = match &part {
                    None => None,
                    Some((_, get)) => match held.take().or_else(|| get.recv().ok()) { Some(f) => Some(f), None => break },
                };
                let due = t0 + Duration::from_secs_f64((begin + time).max(0.0));
                let now = Instant::now();
                k += 1;
                if due > now {
                    std::thread::sleep(due - now);
                } else if now - due > Duration::from_millis(25) && last.elapsed() < Duration::from_millis(100) {
                    // Too late to be seen: the next one is on time again. On a busy computer some are shown anyway.
                    self.now.lock().unwrap().late += 1;
                    continue;
                }
                last = Instant::now();
                let at = reel.from + begin + time;
                match frame {
                    Some(f) => if !self.show(turn, f, at) { return Ok(()) },
                    None => self.now.lock().unwrap().at = at,
                }
            }
            begin += lengths[n];
        }
        let end = t0 + Duration::from_secs_f64(begin.max(0.0));
        std::thread::sleep(end.saturating_duration_since(Instant::now()) + Duration::from_millis(if out.is_some() { 120 } else { 0 }));
        Ok(())
    }

    /// The real start, from the emulator, with its sound.
    pub fn watch(&self, machine: Arc<korogrub_core::vm::Machine>, seconds: f64) {
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut n = self.now.lock().unwrap();
            (n.playing, n.length, n.at, n.note) = (true, seconds, 0.0, String::new());
        }
        if let Some(sound) = machine.sound.clone() {
            let me = self.clone();
            std::thread::spawn(move || {
                // The emulator writes a WAV file into this pipe while it runs.
                let Ok(mut from) = std::fs::File::open(&sound) else { return };
                let mut head = [0; 44];
                if from.read_exact(&mut head).is_err() { return }
                let rate = u32::from_le_bytes(head[24..28].try_into().expect("four")) as usize;
                let mut out = speaker(rate).ok();
                let mut to = out.as_mut().and_then(|s| s.0.stdin.take());
                let mut block = vec![0; 4096];
                // Read on even when nobody listens: a full pipe would stop the emulator.
                while let Ok(n) = from.read(&mut block) {
                    if n == 0 { break }
                    if !me.is(turn) || to.as_mut().is_some_and(|t| t.write_all(&block[..n]).is_err()) {
                        to = None;
                        drop(out.take());
                    }
                }
            });
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let t0 = Instant::now();
            let mut next = t0;
            let mut end = String::new();
            // Until Linux has a screen, the emulator shows texts of its own that a real start does not have.
            let mut screen = None;
            while me.is(turn) && t0.elapsed().as_secs_f64() < screen.map_or(40.0, |s: f64| s + seconds) {
                match machine.picture() {
                    Ok(i) if screen.is_none() && i.w < 1024 => { me.show(turn, Film::black(16, 9), t0.elapsed().as_secs_f64()); }
                    Ok(i) => {
                        if screen.is_none() {
                            let s = t0.elapsed().as_secs_f64();
                            screen = Some(s);
                            me.now.lock().unwrap().length = s + seconds;
                        }
                        let (w, h) = (i.w, i.h); me.show(turn, Arc::new(Frame { w, h, px: i.px.into_flattened() }), t0.elapsed().as_secs_f64());
                    }
                    Err(e) => { end = e; break }
                }
                next += Duration::from_secs_f64(1.0 / FPS);
                let now = Instant::now();
                if next > now { std::thread::sleep(next - now) } else { next = now }
            }
            let mut n = me.now.lock().unwrap();
            if me.is(turn) {
                (n.playing, n.note) = (false, end);
            }
        });
    }
}

/// Draws the film into the window, after the page.
pub struct Canvas {
    texture: glow::Texture,
    buffer: glow::Framebuffer,
    size: (usize, usize),
    last: usize,
}
impl Canvas {
    pub fn new(gl: &glow::Context) -> Result<Canvas, String> {
        use glow::HasContext;
        // SAFETY: the window's context is current; everything made here belongs to it.
        unsafe { Ok(Canvas { texture: gl.create_texture()?, buffer: gl.create_framebuffer()?, size: (0, 0), last: 0 }) }
    }
    pub fn draw(&mut self, gl: &glow::Context, frame: &Arc<Frame>, [x, y, w, h]: [i32; 4], window: (i32, i32)) {
        use glow::HasContext;
        // SAFETY: as above. What the page's renderer expects is put back at the end.
        unsafe {
            let number = |n| gl.get_parameter_i32(n);
            let (target, read, texture) = (gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING), gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING), gl.get_parameter_texture(glow::TEXTURE_BINDING_2D));
            let (align, scissor) = (number(glow::UNPACK_ALIGNMENT), gl.is_enabled(glow::SCISSOR_TEST));
            let unpack = gl.get_parameter_buffer(glow::PIXEL_UNPACK_BUFFER_BINDING);
            let row = number(glow::UNPACK_ROW_LENGTH);
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.texture));
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(self.buffer));
            let size = (frame.w as i32, frame.h as i32);
            if self.size != (frame.w, frame.h) {
                for (k, v) in [(glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR)] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
                }
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size.0, size.1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&frame.px)));
                gl.framebuffer_texture_2d(glow::READ_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.texture), 0);
                self.size = (frame.w, frame.h);
            } else if self.last != Arc::as_ptr(frame) as usize {
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, size.0, size.1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&frame.px)));
            }
            self.last = Arc::as_ptr(frame) as usize;
            gl.disable(glow::SCISSOR_TEST);
            // The first line of a picture is its top; a window counts from the bottom.
            let top = window.1 - y;
            gl.blit_framebuffer(0, 0, size.0, size.1, x, top, x + w, top - h, glow::COLOR_BUFFER_BIT, glow::LINEAR);
            if scissor {
                gl.enable(glow::SCISSOR_TEST);
            }
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, unpack);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, row);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, align);
            gl.bind_texture(glow::TEXTURE_2D, texture);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, read);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target);
        }
    }
}
