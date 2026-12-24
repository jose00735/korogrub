//! Where things are.
use std::path::{Path, PathBuf};

pub const CFG: &str = "boot/grub/grub.cfg";
pub const ENV: &str = "boot/grub/grubenv";
pub const DEFAULTS: &str = "etc/default/grub";
pub const STATE: &str = "etc/korogrub/entries.json";
pub const THEMES: &str = "boot/grub/themes";
pub const BACKUPS: &str = "var/lib/korogrub/backups";

/// Where a path that GRUB uses is in this system. `/boot` or the EFI partition may be GRUB's root.
/// `copy` is a folder with files that only root can read, laid out like the system.
pub fn locate(root: &Path, copy: Option<&Path>, path: &str) -> Option<PathBuf> {
    let path = if path.starts_with('(') { path.split_once(')')?.1 } else { path };
    let rest = path.strip_prefix('/')?;
    if rest.split('/').any(|p| p == "..") {
        return None;
    }
    copy.into_iter().chain([root]).flat_map(|r| ["", "boot", "efi", "boot/efi"].map(|d| r.join(d).join(rest))).find(|p| p.exists())
}

/// Whether grub-mkconfig makes this file. Editing such a file by hand would be lost.
pub fn is_generated(cfg: &str) -> bool {
    cfg.contains("### BEGIN /etc/grub.d/")
}

/// A picture of a text's content, to notice that a file changed in between.
pub fn mark(text: &str) -> String {
    format!("{:016x}", text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))
}

/// All files of a theme, without following links out of it.
pub fn read_folder(dir: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    fn walk(dir: &Path, name: &str, out: &mut Vec<(String, Vec<u8>)>, left: &mut u64) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let Some(file) = e.file_name().to_str().map(|f| format!("{name}{f}")) else { continue };
            let kind = e.file_type()?;
            if kind.is_dir() {
                walk(&e.path(), &format!("{file}/"), out, left)?;
            } else if e.path().is_file() {
                // Linked pictures are common in icon folders; what they point to is copied.
                let len = e.metadata().map_or(0, |m| m.len());
                *left = left.checked_sub(len).ok_or_else(|| std::io::Error::other("the theme is too large (over 200 MB)"))?;
                out.push((file, std::fs::read(e.path())?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out, &mut 200_000_000)?;
    out.sort();
    Ok(out)
}
