//! For development: draws the menu, and compares it with the real GRUB in the emulator.
//!   preview <out folder> [--real] [--root <folder>] [--insecure] [state.json]...
use korogrub_core::{menu::State, system::Host, vm::Machine};
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().expect("folder"));
    let (mut real, mut insecure, mut root, mut files) = (false, false, "/".to_string(), Vec::new());
    while let Some(a) = args.next() {
        match a.as_str() { "--real" => real = true, "--insecure" => insecure = true, "--root" => root = args.next().unwrap(), _ => files.push(a) }
    }
    std::fs::create_dir_all(&out).unwrap();
    let mut host = Host::new(root.into());
    host.secure &= !insecure;
    let host = &host;
    let now = host.state(None).unwrap();
    let mut states = vec![("now".to_string(), now.clone())];
    for f in files {
        // Only what is different from now.
        let change: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        let mut v = serde_json::to_value(&now).unwrap();
        for (k, x) in change.as_object().unwrap() { v[k] = x.clone(); }
        let s: State = serde_json::from_value(v).unwrap();
        states.push((std::path::Path::new(&f).file_stem().unwrap().to_string_lossy().into(), s));
    }
    std::thread::scope(|t| for (name, state) in &states {
        let out = &out;
        t.spawn(move || {
            let a = Instant::now();
            let r = match host.make(state) { Ok(r) => r, Err(e) => return println!("{name}: {e}") };
            let b = Instant::now();
            // The countdown moves in the real one, so it is stopped there and here.
            let (mine, places, _) = host.preview(&r, None, None, None);
            println!("{name}: {}x{} make {:?} draw {:?} places {} notes {:?}", mine.w, mine.h, b - a, b.elapsed(), places.len(), r.notes);
            std::fs::write(out.join(format!("{name}.png")), mine.png(true)).unwrap();
            if !real { return }
            let m = match Machine::start(host, &r) { Ok(m) => m, Err(e) => return println!("{name}: {e}") };
            let begin = Instant::now();
            let mut last = None;
            let mut best = (usize::MAX, 0);
            while begin.elapsed() < Duration::from_secs(25) {
                std::thread::sleep(Duration::from_millis(300));
                let Ok(p) = m.picture() else { continue };
                if begin.elapsed() > Duration::from_secs(8) { break }
                if (p.w, p.h) != (mine.w, mine.h) { last = Some(p); continue }
                let bad = |x: &[u8; 4], y: &[u8; 4]| (0..3).any(|i| x[i].abs_diff(y[i]) > 3);
                let n = p.px.iter().zip(&mine.px).filter(|(a, b)| bad(a, b)).count();
                if n < best.0 { best = (n, begin.elapsed().as_millis()); }
                last = Some(p);
                if n == 0 { break }
                // Any key stops the countdown.
                if begin.elapsed() > Duration::from_secs(3) { let _ = m.key("Home"); }
            }
            println!("{name}: real GRUB differs in {} of {} points, after {} ms", best.0, mine.px.len(), best.1);
            if let Some(p) = last { std::fs::write(out.join(format!("{name}-real.png")), p.png(true)).unwrap(); }
        });
    });
}
