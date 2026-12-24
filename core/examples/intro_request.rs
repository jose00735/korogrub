//! Writes what the program would send to the helper: `intro_request <change.json> <length> [name=video]...`.
use korogrub_core::intro::{Change, Intros};
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let intros = Intros { root: "/".into() };
    let mut start = serde_json::to_value(intros.read())?;
    for (k, v) in serde_json::from_str::<serde_json::Value>(&a[1])?.as_object().into_iter().flatten() {
        *start.pointer_mut(k).ok_or("no such value")? = v.clone();
    }
    let videos: Vec<(String, Vec<u8>)> = a[3..].iter().map(|v| { let (n, f) = v.split_once('=').expect("name=video"); (n.to_string(), std::fs::read(f).expect("a video")) }).collect();
    let c = Change { seen: intros.seen(), start: serde_json::from_value(start)?, clips: videos.iter().map(|v| (v.0.clone(), v.1.len())).collect(), themes: vec![], length: a[2].parse()?, note: "test".into() };
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(&c)?)?;
    for v in videos { out.write_all(&v.1)?; }
    Ok(())
}
