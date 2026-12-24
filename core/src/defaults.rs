//! /etc/default/grub: changes one setting at a time and leaves everything else as it was written.

fn unquote(v: &str) -> String {
    let (mut out, mut quote, mut chars) = (String::new(), None, v.trim().chars());
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '#') if out.is_empty() || out.ends_with(' ') => break,
            (None, ' ' | '\t' | ';') => break,
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => out.push(c),
            (q, '\\') => match chars.next() {
                Some(n) if q.is_some() && !"$`\"\\".contains(n) => out.extend(['\\', n]),
                Some(n) => out.push(n),
                None => {}
            },
            (_, c) => out.push(c),
        }
    }
    out
}

fn assignment(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let (k, v) = line.strip_prefix("export ").unwrap_or(line).split_once('=')?;
    (!k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some((k, v))
}

pub fn get(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(assignment).filter(|a| a.0 == key).last().map(|a| unquote(a.1))
}

/// None switches the setting off, by making it a comment.
pub fn set(text: &str, key: &str, value: Option<&str>) -> String {
    if get(text, key).as_deref() == value {
        return text.into();
    }
    let new = value.map(|v| {
        let v: String = v.chars().filter(|c| !c.is_control()).collect();
        let plain = !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./,:".contains(&b));
        if plain { format!("{key}={v}") } else { format!("{key}=\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$").replace('`', "\\`")) }
    });
    let mut lines: Vec<String> = text.lines().map(Into::into).collect();
    let active: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| assignment(l).is_some_and(|a| a.0 == key)).map(|(n, _)| n).collect();
    match (new, active.last()) {
        (Some(new), Some(&n)) => lines[n] = new,
        (None, _) => for n in active {
            lines[n].insert(0, '#');
        },
        (Some(new), None) => {
            // Next to the example that explains it, when there is one.
            let example = lines.iter().position(|l| l.strip_prefix('#').and_then(|l| assignment(l.trim_start())).is_some_and(|a| a.0 == key));
            match example {
                Some(n) => lines.insert(n + 1, new),
                None => lines.push(new),
            }
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: &str = "# GRUB\nGRUB_TIMEOUT=5\nGRUB_CMDLINE_LINUX_DEFAULT=\"loglevel=3 quiet\" # note\n\n#GRUB_THEME=\"/path\"\n#GRUB_SAVEDEFAULT=true\n";
    #[test]
    fn reads() {
        assert_eq!(get(T, "GRUB_TIMEOUT").as_deref(), Some("5"));
        assert_eq!(get(T, "GRUB_CMDLINE_LINUX_DEFAULT").as_deref(), Some("loglevel=3 quiet"));
        assert_eq!(get(T, "GRUB_THEME"), None);
    }
    #[test]
    fn changes_only_one_line() {
        let t = set(T, "GRUB_THEME", Some("/a b/theme.txt"));
        assert_eq!(t, T.replace("#GRUB_THEME=\"/path\"\n", "#GRUB_THEME=\"/path\"\nGRUB_THEME=\"/a b/theme.txt\"\n"));
        assert_eq!(set(T, "GRUB_TIMEOUT", Some("5")), T);
        assert_eq!(get(&set(T, "GRUB_TIMEOUT", None), "GRUB_TIMEOUT"), None);
        let odd = "a \"b\" $c `d` \\e";
        assert_eq!(get(&set(T, "GRUB_NEW", Some(odd)), "GRUB_NEW").as_deref(), Some(odd));
    }
}
