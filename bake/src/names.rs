//! Names of files with `*`, `?` and `[a-z]`, and the ones that a `.dockerignore` leaves out.

use std::fs;
use std::path::{Path, PathBuf};

/// Between two slashes.
type Parts = Vec<String>;

/// Without what says nothing, and never above the folder where it starts.
fn parts(name: &str) -> Parts {
    let mut parts = Parts::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part.to_owned()),
        }
    }
    parts
}

/// Whether one name between slashes is like this.
fn like(pattern: &[char], name: &[char]) -> bool {
    match (pattern, name) {
        ([], []) => true,
        (['*', rest @ ..], _) => (0..=name.len()).any(|length| like(rest, &name[length..])),
        (['?', rest @ ..], [_, name @ ..]) => like(rest, name),
        (['[', rest @ ..], [letter, name @ ..]) => {
            let (not, rest) = rest.strip_prefix(&['^']).map_or((false, rest), |rest| (true, rest));
            // A bracket right at the start is one of the letters.
            let Some(end) = rest.iter().skip(1).position(|letter| *letter == ']') else { return false };
            let (mut letters, mut found) = (&rest[..=end], false);
            while let [first, after @ ..] = letters {
                let (last, after) = if let ['-', last, after @ ..] = after { (last, after) } else { (first, after) };
                found |= (first..=last).contains(&letter);
                letters = after;
            }
            found != not && like(&rest[end + 2..], name)
        }
        (['\\', wanted, rest @ ..] | [wanted, rest @ ..], [letter, name @ ..]) => wanted == letter && like(rest, name),
        _ => false,
    }
}

fn is_like(pattern: &str, name: &str) -> bool {
    like(&pattern.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
}

/// Whether the name is like this, or is in a folder that is. `**` stands for any number of folders.
fn covers(pattern: &[String], name: &[String]) -> bool {
    match (pattern, name) {
        ([], _) => true,
        ([first, rest @ ..], _) if first == "**" => (0..=name.len()).any(|count| {
            // At the end it is all that is in there, and not the folder itself.
            if rest.is_empty() { count > 0 } else { covers(rest, &name[count..]) }
        }),
        ([first, rest @ ..], [part, name @ ..]) => is_like(first, part) && covers(rest, name),
        _ => false,
    }
}

/// The files of `root` with this name, in the order of their names.
pub fn expand(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = vec![root.to_owned()];
    for part in parts(name) {
        let next = |folder: PathBuf| {
            if !part.contains(['*', '?', '[', '\\']) {
                return vec![folder.join(&part)];
            }
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            let fits = entries.filter(|entry| entry.file_name().to_str().is_some_and(|name| is_like(&part, name)));
            let mut found: Vec<_> = fits.map(|entry| entry.path()).collect();
            found.sort();
            found
        };
        found = found.into_iter().flat_map(next).collect();
    }
    found.retain(|path| fs::symlink_metadata(path).is_ok());
    found
}

/// What a `.dockerignore` says. The last line that fits a file decides.
#[derive(Default)]
pub struct Ignored(Vec<(Parts, bool)>);

impl Ignored {
    pub fn read(content: &str) -> Self {
        let lines = content.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        let one = |line: &str| line.strip_prefix('!').map_or((parts(line), true), |line| (parts(line.trim()), false));
        Self(lines.map(one).filter(|(parts, _)| !parts.is_empty()).collect())
    }

    pub fn has(&self, path: &Path) -> bool {
        let name = parts(&path.to_string_lossy());
        if name.is_empty() {
            return false;
        }
        self.0.iter().rev().find(|(pattern, _)| covers(pattern, &name)).is_some_and(|(_, out)| *out)
    }

    /// Whether something in a folder that is left out can still count.
    pub fn brings_back(&self) -> bool {
        self.0.iter().any(|(_, out)| !out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_like_a_name() {
        for (pattern, name) in [
            ("*", "a"),
            ("a*c", "abbc"),
            ("a*c", "ac"),
            ("*.t?t", "x.y.txt"),
            ("[a-c]1", "b1"),
            ("[^a-c]1", "d1"),
            ("[]a]", "]"),
            ("[x-]", "-"),
            ("\\*", "*"),
            ("é?", "éa"),
        ] {
            assert!(is_like(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("", "a"),
            ("?", ""),
            ("a*c", "ab"),
            ("[a-c]1", "d1"),
            ("[^a]", "a"),
            ("[a", "a"),
            ("\\*", "a"),
            ("a", "ab"),
        ] {
            assert!(!is_like(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn the_last_line_that_fits_decides() {
        let ignored = Ignored::read("# no\n\n/target/\n*.log\n**/cache\ndocs/**\n!docs/a.md\n./x/../y\n!keep.log\n");
        for name in ["target", "target/a/b", "a.log", "cache", "a/b/cache/c", "docs/b.md", "docs/c/d", "y"] {
            assert!(ignored.has(Path::new(name)), "{name}");
        }
        for name in ["", "a/target", "a/b.log", "docs", "docs/a.md", "x", "keep.log", "# no"] {
            assert!(!ignored.has(Path::new(name)), "{name}");
        }
        assert!(ignored.brings_back() && !Ignored::read("a").brings_back());
    }

    #[test]
    fn a_name_never_leads_above_the_start() {
        assert_eq!(parts("../../a/./b//../c"), ["a", "c"]);
        assert!(parts("/..").is_empty());
    }
}
