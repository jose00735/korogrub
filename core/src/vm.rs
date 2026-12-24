//! Starts the real GRUB in an emulator, with the new menu. Nothing of the real computer is reachable from there:
//! no disk, no network, and every entry only shows a message.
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
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = run.join(format!("korogrub-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let disk = dir.join("disk");
        std::fs::create_dir_all(disk.join("EFI/BOOT")).map_err(err)?;
        let made = Self::fill(host, r, &dir, &disk, &efi);
        match made {
            Ok((child, stream)) => {
                let read = BufReader::new(stream.try_clone().map_err(err)?);
                let m = Machine { child, dir, control: Mutex::new((read, stream)) };
                m.ask(json!({ "execute": "qmp_capabilities" }))?;
                Ok(m)
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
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
        let mut c = Command::new(QEMU);
        if std::fs::File::options().read(true).write(true).open("/dev/kvm").is_ok() {
            c.args(["-enable-kvm", "-cpu", "host"]);
        }
        let mut child = c.args(["-nodefaults", "-machine", "q35", "-m", "512", "-display", "none", "-nic", "none", "-no-reboot", "-sandbox", "on"])
            .arg("-device").arg(format!("VGA,edid=on,xres={},yres={},vgamem_mb=128", r.size.0, r.size.1))
            .arg("-drive").arg(format!("if=pflash,format=raw,readonly=on,file={}", first(CODE)))
            .arg("-drive").arg(format!("if=pflash,format=raw,file={}", path(&dir.join("vars.fd"))))
            .arg("-drive").arg(format!("if=virtio,format=raw,readonly=on,file=fat:{}", path(disk)))
            .arg("-qmp").arg(format!("unix:{},server=on,wait=off", path(&socket)))
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{QEMU}: {e}"))?;
        let begin = Instant::now();
        loop {
            if let Ok(s) = UnixStream::connect(&socket) {
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                return Ok((child, s));
            }
            if child.try_wait().map_err(err)?.is_some() || begin.elapsed() > Duration::from_secs(10) {
                let _ = child.kill();
                let out = child.wait_with_output().map_err(err)?;
                return Err(format!("The emulator did not start. {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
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
