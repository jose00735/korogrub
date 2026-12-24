//! The only part of Korogrub that runs as root, started through polkit. It does five things and nothing else.
use korogrub_core::store::{Request, System};
use std::io::{BufRead, Error, Result, Write};

const HELP: &str = "korogrub-helper refresh        run grub-mkconfig and keep the order and names chosen in Korogrub
korogrub-helper backups        list the backups
korogrub-helper restore <id>   go back to a backup
(read and apply are used by the window)";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<()> {
    // Started by a user through pkexec: their settings must not reach grub-mkconfig.
    // SAFETY: there is one thread.
    unsafe {
        for (k, _) in std::env::vars_os().filter(|(k, _)| k != "LANG") {
            std::env::remove_var(k);
        }
        std::env::set_var("PATH", "/usr/local/sbin:/usr/local/bin:/usr/bin");
    }
    let _ = std::env::set_current_dir("/");
    let system = System::real();
    let mut out = std::io::stdout().lock();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["read"] => {
            let (copy, data) = system.read()?;
            writeln!(out, "{}", serde_json::to_string(&copy)?)?;
            out.write_all(&data)
        }
        ["apply"] => {
            let mut input = std::io::stdin().lock();
            let mut line = String::new();
            input.read_line(&mut line)?;
            let request: Request = serde_json::from_str(&line)?;
            system.apply(&request, &mut input)
        }
        ["restore", id] => system.restore(id),
        ["refresh"] => system.refresh(),
        ["backups"] => {
            for b in system.backups() {
                writeln!(out, "{}  {}", b.id, b.note)?;
            }
            Ok(())
        }
        _ => Err(Error::other(HELP)),
    }
}
