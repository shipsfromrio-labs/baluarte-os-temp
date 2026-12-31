//! What can stand inside a text of such a file: variables, commands, sizes.

use std::collections::BTreeMap;

/// Values for `${NAME}`, and the names that had none.
#[derive(Default)]
pub struct Variables {
    pub values: BTreeMap<String, String>,
    pub missing: Vec<String>,
}

impl Variables {
    /// `$NAME`, `${NAME}`, `${NAME:-other}` and the rest of them. `$$` is one `$`.
    pub fn fill(&mut self, text: &str) -> Result<String, String> {
        let mut result = String::new();
        let mut rest = text;
        while let Some(start) = rest.find('$') {
            result += &rest[..start];
            rest = &rest[start + 1..];
            if let Some(after) = rest.strip_prefix('$') {
                result.push('$');
                rest = after;
            } else if let Some(after) = rest.strip_prefix('{') {
                let end = closing(after).ok_or_else(|| format!("a {{ without its }} in {text:?}"))?;
                result += &self.one(&after[..end])?;
                rest = &after[end + 1..];
            } else {
                let end = name_ends(rest);
                if end == 0 {
                    return Err(format!("a $ that names nothing in {text:?}; for the letter itself write $$"));
                }
                result += &self.one(&rest[..end])?;
                rest = &rest[end..];
            }
        }
        Ok(result + rest)
    }

    /// What is between the braces.
    fn one(&mut self, inside: &str) -> Result<String, String> {
        let (name, how) = inside.split_at(name_ends(inside));
        let value = self.values.get(name).cloned();
        let (how, empty_counts) = how.strip_prefix(':').map_or((how, true), |how| (how, false));
        let value = value.filter(|value| empty_counts || !value.is_empty());
        let mut letters = how.chars();
        let kind = letters.next();
        let other = letters.as_str();
        if name.is_empty() || (kind.is_none() && !empty_counts) {
            return Err(format!("${{{inside}}} names nothing"));
        }
        match (kind, value) {
            (None | Some('-' | '?'), Some(value)) => Ok(value),
            (None, None) => {
                self.missing.push(name.to_owned());
                Ok(String::new())
            }
            (Some('-'), None) | (Some('+'), Some(_)) => self.fill(other),
            (Some('+'), None) => Ok(String::new()),
            (Some('?'), None) => Err(format!("{name} has to be set: {other}")),
            _ => Err(format!("${{{inside}}} is not known here")),
        }
    }
}

/// Where the brace closes that opened before this text.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (place, letter) in text.char_indices() {
        match letter {
            '{' => depth += 1,
            '}' if depth == 0 => return Some(place),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn name_ends(text: &str) -> usize {
    if text.starts_with(|letter: char| letter.is_ascii_digit()) {
        return 0;
    }
    text.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(text.len())
}

/// The lines NAME=VALUE of a file like `.env`. A line that is only a name is left out, as nobody here has a value.
pub fn environment(file: &str) -> Vec<(String, String)> {
    let line = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let (name, value) = line.split_once('=').filter(|_| !line.starts_with('#'))?;
        let value = value.trim();
        let quoted =
            |quote: char| value.strip_prefix(quote).and_then(|rest| rest.split_once(quote)).map(|parts| parts.0);
        let value = match (quoted('"'), quoted('\'')) {
            (Some(value), _) => value.replace("\\n", "\n"),
            (None, Some(value)) => value.to_owned(),
            (None, None) => value.split_once(" #").map_or(value, |parts| parts.0).trim_end().to_owned(),
        };
        Some((name.trim().to_owned(), value))
    };
    file.lines().filter_map(line).collect()
}

/// The words of a command, as a shell would take them apart. It does nothing else that a shell does.
pub fn words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (None, ' ' | '\t' | '\n') => words.extend(word.take()),
            (None, '\'' | '"') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (Some(open), _) if letter == open => quote = None,
            (None | Some('"'), '\\') => match letters.next() {
                Some('\n') => {}
                Some(next) => {
                    let kept = quote.is_some() && !matches!(next, '"' | '\\' | '$' | '`');
                    let word = word.get_or_insert_default();
                    word.extend(kept.then_some('\\'));
                    word.push(next);
                }
                None => return Err(format!("nothing after the last \\ in {text:?}")),
            },
            _ => word.get_or_insert_default().push(letter),
        }
    }
    if quote.is_some() {
        return Err(format!("a quote does not end in {text:?}"));
    }
    words.extend(word);
    Ok(words)
}

/// `512m`, `2gb` or a number of bytes, in whole MiB.
pub fn mebibytes(text: &str) -> Option<u64> {
    let text = text.trim().to_ascii_lowercase();
    let end = text.find(|letter: char| !letter.is_ascii_digit() && letter != '.').unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let number: f64 = number.parse().ok()?;
    let bytes = number
        * match unit.trim() {
            "" | "b" => 1.0,
            "k" | "kb" | "kib" => 1024.0,
            "m" | "mb" | "mib" => 1024.0 * 1024.0,
            "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
            _ => return None,
        };
    let found = (bytes / 1024.0 / 1024.0).ceil();
    (1.0..1e6).contains(&found).then_some(found as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_are_filled_in() {
        let mut variables = Variables::default();
        for (name, value) in [("A", "one"), ("EMPTY", ""), ("B_2", "two")] {
            variables.values.insert(name.into(), value.into());
        }
        for (text, wanted) in [
            ("$A-${B_2}.$$A", "one-two.$A"),
            ("${A:-x}${EMPTY:-x}${EMPTY-x}${NO-x}", "onexx"),
            ("${NO:-${A}/{}}", "one/{}"),
            ("${A:+set}${NO:+set}${EMPTY+set}", "setset"),
            ("${A?no}", "one"),
        ] {
            assert_eq!(variables.fill(text).as_deref(), Ok(wanted), "{text}");
        }
        assert!(variables.missing.is_empty());
        assert_eq!(variables.fill("a${NO}b").as_deref(), Ok("ab"));
        assert_eq!(variables.missing, ["NO"]);
        assert_eq!(variables.fill("${NO:?say it}").unwrap_err(), "NO has to be set: say it");
        for text in ["${A", "$", "$ 5", "${}", "${A:}", "${A/b/c}", "${1}"] {
            assert!(variables.fill(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_file_of_variables_is_read() {
        let file = "# comment\nA=1\nexport B = two words # more\nC='a # b' # c\nD=\"x\\ny\"\nE\nF=\nG=a#b=c\n";
        let found = environment(file);
        let wanted = [("A", "1"), ("B", "two words"), ("C", "a # b"), ("D", "x\ny"), ("F", ""), ("G", "a#b=c")];
        assert_eq!(found, wanted.map(|(name, value)| (name.to_owned(), value.to_owned())));
    }

    #[test]
    fn a_command_has_words() {
        for (text, wanted) in [
            ("a  b\tc", vec!["a", "b", "c"]),
            (r#"sh -c 'echo "$A" b' "" "#, vec!["sh", "-c", "echo \"$A\" b", ""]),
            (r#"a\ b "c\"d\e" 'f\'"#, vec!["a b", "c\"d\\e", "f\\"]),
            ("a \\\n  --b", vec!["a", "--b"]),
            ("", vec![]),
        ] {
            assert_eq!(words(text).unwrap(), wanted, "{text}");
        }
        assert!(words("a 'b").is_err() && words("a\\").is_err());
    }

    #[test]
    fn a_size_is_in_mebibytes() {
        let found = ["512m", "2g", "1.5GB", "1048577", "0", "", "2x", "-1m"].map(mebibytes);
        assert_eq!(found, [Some(512), Some(2048), Some(1536), Some(2), None, None, None, None]);
    }
}
