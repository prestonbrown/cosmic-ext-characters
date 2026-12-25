//! The installed fonts that have a glyph for a code point, asked of fontconfig.

use std::process::Command;

/// Family names from `fc-list --format '%{family[0]}\n'` output: trimmed, without repeats, in order.
pub fn parse_families(output: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in output.lines() {
        let name = line.trim();
        if !name.is_empty() && !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
    }
    out
}

/// The families in `covering`, in the order fontconfig prefers them (`preferred`), then any it left
/// out of that list.
pub fn rank(preferred: &[String], covering: &[String]) -> Vec<String> {
    let mut out: Vec<String> = preferred
        .iter()
        .filter(|f| covering.contains(f))
        .cloned()
        .collect();
    out.dedup();
    for f in covering {
        if !out.contains(f) {
            out.push(f.clone());
        }
    }
    out
}

fn run(program: &str, args: &[&str], pattern: &str) -> Vec<String> {
    let out = Command::new(program)
        .args(args)
        .arg(pattern)
        .arg("--format")
        .arg("%{family[0]}\\n")
        .output();
    match out {
        Ok(o) if o.status.success() => parse_families(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// Families with a glyph for `cp`, the ones fontconfig would pick first at the front. Empty when
/// fontconfig is not installed.
pub fn families_with(cp: u32) -> Vec<String> {
    let pattern = format!(":charset={cp:x}");
    let covering = run("fc-list", &[], &pattern);
    let preferred = run("fc-match", &["-s"], &pattern);
    rank(&preferred, &covering)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_are_trimmed_and_listed_once() {
        let out = "DejaVu Sans\n  Noto Sans Math \nDejaVu Sans\n\nSymbola\n";
        assert_eq!(
            parse_families(out),
            vec!["DejaVu Sans", "Noto Sans Math", "Symbola"]
        );
    }

    #[test]
    fn fonts_come_in_fontconfigs_order_and_only_if_they_have_the_glyph() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let preferred = s(&["DejaVu Sans", "Noto Sans", "DejaVu Sans", "FreeSerif"]);
        let covering = s(&["AR PL UKai", "FreeSerif", "DejaVu Sans"]);
        assert_eq!(
            rank(&preferred, &covering),
            s(&["DejaVu Sans", "FreeSerif", "AR PL UKai"])
        );
    }

    #[test]
    fn no_output_means_no_families() {
        assert!(parse_families("").is_empty());
        assert!(parse_families("\n\n").is_empty());
    }
}
