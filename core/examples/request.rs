//! Writes what the program would send to the helper: `request <change.json>`.
use std::io::Write;
fn main() -> Result<(), String> {
    let host = korogrub_core::system::Host::new("/".into());
    let mut state = serde_json::to_value(host.state(None)?).map_err(|e| e.to_string())?;
    let change: serde_json::Value = serde_json::from_str(&std::env::args().nth(1).unwrap_or("{}".into())).map_err(|e| e.to_string())?;
    for (k, v) in change.as_object().into_iter().flatten() {
        state[k] = v.clone();
    }
    if let Some(t) = std::env::var("FIRST_TITLE").ok() {
        state["entries"][0]["title"] = t.into();
    }
    let (r, data) = host.request(&serde_json::from_value(state).map_err(|e| e.to_string())?, "test")?;
    let mut out = std::io::stdout().lock();
    out.write_all((serde_json::to_string(&r).unwrap() + "\n").as_bytes()).and_then(|()| out.write_all(&data)).map_err(|e| e.to_string())
}
