//! Starts the real GRUB in an emulator, with the new menu, or the real Linux with the intros. Nothing of the real computer is reachable from there:
//! no disk, no network, and every entry of the menu only shows a message.
use crate::menu;
use crate::paint::Image;
use crate::script::{Entry, quote};
use crate::system::{Host, Result_, pack};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const QEMU: &str = "qemu-system-x86_64";
const CODE: &[&str] = &["/usr/share/edk2/x64/OVMF_CODE.4m.fd", "/usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd", "/usr/share/OVMF/OVMF_CODE_4M.fd"];
const VARS: &[&str] = &["/usr/share/edk2/x64/OVMF_VARS.4m.fd", "/usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd", "/usr/share/OVMF/OVMF_VARS_4M.fd"];

pub struct Machine {
    child: Child,
    dir: PathBuf,
    /// A pipe with what the machine plays, as a WAV file that never ends.
    pub sound: Option<PathBuf>,
    /// The emulator opens the pipe when it likes, and would stop if nobody else had it open.
    _open: Option<std::fs::File>,
    control: Mutex<(BufReader<UnixStream>, UnixStream)>,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What has to be installed first, if anything.
pub fn missing() -> Option<&'static str> {
    let there = |l: &[&str]| l.iter().any(|p| Path::new(p).exists());
    let qemu = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(QEMU).exists()));
    match (qemu, there(CODE) && there(VARS), Path::new("/usr/lib/grub/x86_64-efi").exists()) {
        (true, true, true) => None,
        _ => Some("sudo pacman -S --needed qemu-system-x86 edk2-ovmf"),
    }
}

/// What the real start is tested with.
pub struct RealStart {
    /// Without one, Plymouth is shown.
    pub clip: Option<PathBuf>,
    pub settings: String,
    pub length: f64,
    pub theme: String,
    /// The files of the theme, when it is not installed yet.
    pub folder: Option<PathBuf>,
}
/// The kernel that is running, or another one: its version and its file.
fn kernel() -> Option<(String, PathBuf)> {
    let now = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let mut all: Vec<(String, PathBuf)> = std::fs::read_dir("/usr/lib/modules").ok()?.flatten().filter_map(|e| {
        let version = e.file_name().into_string().ok()?;
        let name = std::fs::read_to_string(e.path().join("pkgbase")).ok()?;
        let file = [PathBuf::from(format!("/boot/vmlinuz-{}", name.trim())), e.path().join("vmlinuz")].into_iter().find(|p| std::fs::File::open(p).is_ok())?;
        Some((version, file))
    }).collect();
    all.sort_by_key(|k| k.0 != now.trim());
    all.into_iter().next()
}
fn qemu() -> Command {
    let mut c = Command::new(QEMU);
    if std::fs::File::options().read(true).write(true).open("/dev/kvm").is_ok() {
        c.args(["-enable-kvm", "-cpu", "host"]);
    }
    c.args(["-nodefaults", "-machine", "q35", "-display", "none", "-nic", "none", "-no-reboot", "-sandbox", "on"]);
    c
}
fn launch(mut c: Command, socket: &Path) -> Result<(Child, UnixStream), String> {
    let mut child = c.arg("-qmp").arg(format!("unix:{},server=on,wait=off", socket.display().to_string().replace(',', ",,")))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{QEMU}: {e}"))?;
    let begin = Instant::now();
    loop {
        if let Ok(s) = UnixStream::connect(socket) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
            return Ok((child, s));
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() || begin.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let out = child.wait_with_output().map_err(|e| e.to_string())?;
            return Err(format!("The emulator did not start. {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn entries(list: &[Entry], out: &mut String) {
    for e in list.iter().filter(|e| !e.hidden) {
        let classes: String = e.classes.iter().map(|c| format!(" --class {}", quote(c))).collect();
        let id = e.id.as_ref().map_or(String::new(), |i| format!(" --id {}", quote(i)));
        *out += &format!("{} {}{classes}{id} {{\n", if e.submenu { "submenu" } else { "menuentry" }, quote(&e.title));
        if e.submenu {
            entries(&e.children, out);
        } else {
            *out += &format!("  clear\n  echo\n  echo {}\n  echo 'This is only a test: nothing is started.'\n  sleep 3\n", quote(&format!("Your computer would start now: {}", e.title)));
        }
        *out += "}\n";
    }
}
/// The menu without anything that touches the computer.
fn script(r: &Result_, secure: bool, fonts: &[String]) -> String {
    let v = |n: &str| r.menu.var(n);
    let mut t = String::from("insmod all_video\ninsmod gfxterm\ninsmod png\ninsmod jpeg\ninsmod tga\ninsmod gfxmenu\nloadfont unicode\n");
    if !secure {
        for f in fonts {
            t += &format!("loadfont {}\n", quote(&format!("/theme/{f}")));
        }
    }
    let default = menu::resolve(v("default"), &r.menu.entries).unwrap_or(vec![0]).iter().map(ToString::to_string).collect::<Vec<_>>().join(">");
    t += &format!("set gfxmode={}x{},auto\nterminal_output gfxterm\nset timeout={}\nset timeout_style={}\nset default='{default}'\n", r.size.0, r.size.1, quote(v("timeout")), quote(v("timeout_style")));
    for c in ["menu_color_normal", "menu_color_highlight"] {
        if !v(c).is_empty() {
            t += &format!("set {c}={}\n", quote(v(c)));
        }
    }
    if r.theme.is_some() {
        t += "set theme=/theme/theme.txt\nexport theme\n";
    }
    entries(&r.menu.entries, &mut t);
    t
}

impl Machine {
    pub fn start(host: &Host, r: &Result_) -> Result<Machine, String> {
        let err = |e: std::io::Error| e.to_string();
        if let Some(m) = missing() {
            return Err(format!("The emulator is not installed. Install it with: {m}"));
        }
        // The program itself takes a second to make, and stays the same until GRUB is updated.
        let efi = host.cache.join(format!("grub-{}-2.efi", host.version));
        static MAKING: Mutex<()> = Mutex::new(());
        let one = MAKING.lock().unwrap();
        if !efi.exists() {
            std::fs::create_dir_all(&host.cache).map_err(err)?;
            let first = host.cache.join("first.cfg");
            std::fs::write(&first, "search --no-floppy --file --set=root /korogrub.cfg\nsource /korogrub.cfg\n").map_err(err)?;
            let temp = efi.with_extension(format!("{}.new", std::process::id()));
            let out = Command::new("grub-mkstandalone").args(["-O", "x86_64-efi", "--modules=part_msdos part_gpt fat search_fs_file", "--fonts=unicode", "--locales=", "--themes=", "-o"]).arg(&temp).arg(format!("boot/grub/grub.cfg={}", first.display())).output().map_err(|e| format!("grub-mkstandalone: {e}"))?;
            if !out.status.success() {
                return Err(format!("grub-mkstandalone: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            std::fs::rename(&temp, &efi).map_err(err)?;
        }
        drop(one);
        let dir = Self::folder();
        let disk = dir.join("disk");
        std::fs::create_dir_all(disk.join("EFI/BOOT")).map_err(err)?;
        let made = Self::fill(host, r, &dir, &disk, &efi);
        match made {
            Ok((child, stream)) => {
                Self::ready(child, stream, dir, None, None)
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }
    fn ready(child: Child, stream: UnixStream, dir: PathBuf, sound: Option<PathBuf>, open: Option<std::fs::File>) -> Result<Machine, String> {
        let read = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        let m = Machine { child, dir, sound, _open: open, control: Mutex::new((read, stream)) };
        m.ask(json!({ "execute": "qmp_capabilities" }))?;
        Ok(m)
    }
    fn folder() -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        run.join(format!("korogrub-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
    }
    /// This computer's Linux, its start-up player and its Plymouth, with other intros and settings. The start-up files for
    /// it are made from the same parts as the real ones, but with drivers for the emulator's screen and sound card.
    pub fn linux(t: &RealStart) -> Result<Machine, String> {
        let err = |e: std::io::Error| e.to_string();
        if let Some(m) = missing() {
            return Err(format!("The emulator is not installed. Install it with: {m}"));
        }
        let (version, kernel) = kernel().ok_or("No kernel was found that this program may read.")?;
        let dir = Self::folder();
        std::fs::create_dir_all(dir.join("intros")).map_err(err)?;
        let made = Self::linux_in(t, &dir, &version, &kernel);
        match made {
            Ok((child, stream, sound, open)) => Self::ready(child, stream, dir, sound, open),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }
    fn linux_in(t: &RealStart, dir: &Path, version: &str, kernel: &Path) -> Result<(Child, UnixStream, Option<PathBuf>, Option<std::fs::File>), String> {
        let err = |e: std::io::Error| e.to_string();
        let write = |n: &str, text: &str| std::fs::write(dir.join(n), text).map_err(err);
        let hook = if let Some(clip) = &t.clip {
            std::fs::copy(clip, dir.join("intros").join("intro.mp4")).map_err(|e| format!("{}: {e}", clip.display()))?;
            write("intros/settings", &t.settings)?;
            let unit = std::fs::read_to_string(Path::new("/").join(crate::intro::UNIT)).map_err(err)?;
            write("unit", &crate::intro::unit(&unit, t.length))?;
            "koroarch-intro"
        } else { "" };
        write("mkinitcpio.conf", &format!("MODULES=(bochs snd_hda_intel snd_hda_codec_generic)\nHOOKS=(base systemd {hook} plymouth)\nCOMPRESSION=cat\n"))?;
        write("plymouthd.conf", &crate::intro::with(&std::fs::read_to_string(Path::new("/").join(crate::intro::PLYMOUTH)).unwrap_or("[Daemon]\n".into()), "Theme", &t.theme))?;
        // In a namespace of its own: the mounts below are not seen by the rest of the system, and nothing real is written.
        write("make", r#"set -e
cd "$1"
if [ -f unit ]; then
  mount --bind intros /usr/share/koroarch/intros
  mount --bind unit /etc/systemd/system/koroarch-intro.service
fi
mount --bind plymouthd.conf /etc/plymouth/plymouthd.conf
if [ -n "$3" ]; then
  mkdir themes; cp -r /usr/share/plymouth/themes/{details,text} themes/ 2>/dev/null || true
  cp -r "$3" "themes/$4"; mount --bind themes /usr/share/plymouth/themes
fi
# A normal user cannot give files another owner.
sed s/--preserve=mode,ownership/--preserve=mode/ /usr/lib/initcpio/functions >functions
mount --bind functions /usr/lib/initcpio/functions
exec mkinitcpio -c "$1/mkinitcpio.conf" -k "$2" -g "$1/start.img"
"#)?;
        let out = Command::new("unshare").args(["-rm", "bash"]).arg(dir.join("make")).arg(dir).arg(version).arg(t.folder.as_deref().unwrap_or(Path::new(""))).arg(&t.theme).output().map_err(|e| format!("unshare: {e}"))?;
        if !out.status.success() || !dir.join("start.img").exists() {
            let text = String::from_utf8_lossy(&out.stderr);
            return Err(format!("The start-up files for the test could not be made. {}", text.lines().filter(|l| !l.contains("WARN")).collect::<Vec<_>>().join(" ")));
        }
        let mut c = qemu();
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 12);
        c.args(["-m", "2560", "-smp", &threads.to_string(), "-device", "VGA,edid=on,xres=1920,yres=1080,vgamem_mb=64", "-serial", "none"]);
        let path = |p: &Path| p.display().to_string().replace(',', ",,");
        let pipe = dir.join("sound");
        let sound = t.clip.is_some() && Command::new("mkfifo").arg(&pipe).status().is_ok_and(|s| s.success());
        if sound {
            c.arg("-audiodev").arg(format!("wav,id=a,path={},out.frequency=48000", path(&pipe))).args(["-device", "intel-hda", "-device", "hda-output,audiodev=a"]);
        }
        c.arg("-kernel").arg(kernel).arg("-initrd").arg(dir.join("start.img"));
        // The same options as yours; without a disk it stops where yours would go on to the login screen.
        c.args(["-append", "quiet splash loglevel=3 rd.udev.log_level=3 vt.global_cursor_default=0 rd.systemd.unit=sysinit.target rd.systemd.gpt_auto=0"]);
        // The emulator waits until somebody listens. Opened for both directions, the pipe never makes us wait.
        let open = sound.then(|| std::fs::File::options().read(true).write(true).open(&pipe)).transpose().map_err(err)?;
        let (child, stream) = launch(c, &dir.join("control"))?;
        Ok((child, stream, sound.then_some(pipe), open))
    }
    fn fill(host: &Host, r: &Result_, dir: &Path, disk: &Path, efi: &Path) -> Result<(Child, UnixStream), String> {
        let err = |e: std::io::Error| e.to_string();
        std::fs::copy(efi, disk.join("EFI/BOOT/BOOTX64.EFI")).map_err(err)?;
        let mut fonts = Vec::new();
        if let Some((_, source)) = &r.theme {
            for (name, data) in pack(source)? {
                let to = disk.join("theme").join(&name);
                std::fs::create_dir_all(to.parent().expect("inside")).map_err(err)?;
                std::fs::write(to, data).map_err(err)?;
                if name.ends_with(".pf2") {
                    fonts.push(name);
                }
            }
        }
        std::fs::write(disk.join("korogrub.cfg"), script(r, host.secure, &fonts)).map_err(err)?;
        let first = |l: &[&str]| l.iter().find(|p| Path::new(p).exists()).map(|p| p.to_string()).unwrap_or_default();
        std::fs::copy(first(VARS), dir.join("vars.fd")).map_err(err)?;
        let socket = dir.join("control");
        // A comma separates options for QEMU; doubled it is part of the name.
        let path = |p: &Path| p.display().to_string().replace(',', ",,");
        let mut c = qemu();
        c.args(["-m", "512"])
            .arg("-device").arg(format!("VGA,edid=on,xres={},yres={},vgamem_mb=128", r.size.0, r.size.1))
            .arg("-drive").arg(format!("if=pflash,format=raw,readonly=on,file={}", first(CODE)))
            .arg("-drive").arg(format!("if=pflash,format=raw,file={}", path(&dir.join("vars.fd"))))
            .arg("-drive").arg(format!("if=virtio,format=raw,readonly=on,file=fat:{}", path(disk)));
        launch(c, &socket)
    }
    fn ask(&self, what: Value) -> Result<(), String> {
        let mut c = self.control.lock().unwrap();
        c.1.write_all(format!("{what}\n").as_bytes()).map_err(|_| "The emulator ended.".to_string())?;
        loop {
            let mut line = String::new();
            if c.0.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("The emulator ended.".into());
            }
            let v: Value = serde_json::from_str(&line).unwrap_or_default();
            if v.get("return").is_some() {
                return Ok(());
            }
            if let Some(e) = v.get("error") {
                return Err(e["desc"].as_str().unwrap_or("?").into());
            }
        }
    }
    pub fn key(&self, name: &str) -> Result<(), String> {
        let code = match name {
            "ArrowUp" => "up", "ArrowDown" => "down", "ArrowLeft" => "left", "ArrowRight" => "right", "Enter" => "ret", "Escape" => "esc",
            "Home" => "home", "End" => "end", "PageUp" => "pgup", "PageDown" => "pgdn", "Backspace" => "backspace", " " => "spc",
            n if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => &n.to_lowercase(),
            _ => return Ok(()),
        };
        self.ask(json!({ "execute": "send-key", "arguments": { "keys": [{ "type": "qcode", "data": code }] } }))
    }
    pub fn picture(&self) -> Result<Image, String> {
        let to = self.dir.join("screen.ppm");
        self.ask(json!({ "execute": "screendump", "arguments": { "filename": to } }))?;
        let d = std::fs::read(&to).map_err(|e| e.to_string())?;
        // "P6\n<w> <h>\n255\n" and then the points.
        let mut head = d.splitn(4, |b| *b == b'\n');
        let (_, size, _, body) = (head.next(), head.next(), head.next(), head.next().ok_or("no picture")?);
        let mut n = std::str::from_utf8(size.unwrap_or(b"")).unwrap_or("").split(' ').filter_map(|x| x.parse::<usize>().ok());
        let (w, h) = (n.next().ok_or("no picture")?, n.next().ok_or("no picture")?);
        let px: Vec<_> = body.as_chunks::<3>().0.iter().map(|p| [p[0], p[1], p[2], 255]).collect();
        if px.len() != w * h { Err("no picture".into()) } else { Ok(Image { w, h, px }) }
    }
}
