//! Starts the real Linux with an intro in the emulator: `start <out folder> <seconds> <clip or -> <theme> <length>`.
//! Writes a picture every second, the sound, and how smooth it was.
use korogrub_core::vm::{Machine, RealStart};
use std::time::{Duration, Instant};
fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().collect();
    let (out, seconds) = (std::path::PathBuf::from(&a[1]), a[2].parse::<f64>().unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let t0 = Instant::now();
    let m = Machine::linux(&RealStart { clip: Some(a[3].clone().into()).filter(|_| a[3] != "-"), settings: "sound=1\nvolume=60\nwait=3\n".into(), length: a[5].parse().unwrap(), theme: a[4].clone(), folder: None })?;
    println!("ready to start after {:.1} s", t0.elapsed().as_secs_f64());
    if let Some(s) = m.sound.clone() {
        let to = out.join("sound.wav");
        std::thread::spawn(move || std::io::copy(&mut std::fs::File::open(s).unwrap(), &mut std::fs::File::create(to).unwrap()));
    }
    let (t0, mut n, mut different, mut last, mut second) = (Instant::now(), 0, 0, 0u64, 0);
    while t0.elapsed().as_secs_f64() < seconds {
        let i = m.picture()?;
        let sum = i.px.iter().step_by(101).fold(0u64, |h, p| h.wrapping_mul(31).wrapping_add(p[0] as u64 * 65536 + p[1] as u64 * 256 + p[2] as u64));
        n += 1;
        if sum != last { different += 1; last = sum }
        if t0.elapsed().as_secs() >= second {
            std::fs::write(out.join(format!("{second:03}.png")), i.shrink(480).png(true)).unwrap();
            second += 1;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    println!("{n} looks, {different} different pictures");
    Ok(())
}
