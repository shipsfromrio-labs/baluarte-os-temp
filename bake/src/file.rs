//! Reads a Dockerfile: lines that go on in the next one, texts between `<<END` and `END`, options, and variables.

type Result<T> = std::result::Result<T, String>;

/// One instruction.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub number: usize,
    /// In capitals.
    pub name: String,
    /// `--name=value`, without the lines. The value can be empty.
    pub options: Vec<(String, String)>,
    pub rest: String,
    pub texts: Vec<Text>,
}

/// What stands in the lines after an instruction that has `<<NAME`.
#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    pub name: String,
    pub content: String,
    /// Whether variables in it count, as they do unless its name is in quotes.
    pub fills: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct File {
    pub lines: Vec<Line>,
    /// What takes the meaning from the next letter, and the end from a line.
    pub escape: char,
}

pub fn read(content: &str) -> Result<File> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content).replace("\r\n", "\n");
    let mut escape = '\\';
    // Before anything else a comment can say which letter that is.
    for line in content.lines() {
        let Some((name, value)) = line.trim().strip_prefix('#').and_then(|line| line.split_once('=')) else { break };
        if name.trim().eq_ignore_ascii_case("escape") {
            escape = value.trim().chars().next().filter(|letter| "\\`".contains(*letter)).unwrap_or(escape);
        }
    }

    let mut lines = Vec::new();
    let mut rows = content.lines().enumerate();
    while let Some((number, row)) = rows.next() {
        if nothing(row) {
            continue;
        }
        let mut whole = String::new();
        let mut row = Some(row);
        while let Some(part) = row {
            match part.trim_end().strip_suffix(escape) {
                Some(part) => whole += part,
                None => {
                    whole += part;
                    break;
                }
            }
            row = rows.by_ref().map(|(_, row)| row).find(|row| !nothing(row));
        }
        let mut line = split(whole.trim(), number + 1);
        if matches!(line.name.as_str(), "RUN" | "COPY" | "ADD") {
            for (name, tabs, fills) in marks(&line.rest) {
                let mut content = String::new();
                loop {
                    let (_, row) = rows.next().ok_or_else(|| format!("{}: {name} never comes", line.number))?;
                    let row = if tabs { row.trim_start_matches('\t') } else { row };
                    if row == name {
                        break;
                    }
                    content += row;
                    content.push('\n');
                }
                line.texts.push(Text { name, content, fills });
            }
        }
        lines.push(line);
    }
    Ok(File { lines, escape })
}

/// Empty lines and comments count neither alone nor inside an instruction.
fn nothing(row: &str) -> bool {
    let row = row.trim_start();
    row.is_empty() || row.starts_with('#')
}

fn split(whole: &str, number: usize) -> Line {
    let (name, rest) = whole.split_once(char::is_whitespace).unwrap_or((whole, ""));
    let mut line = Line { number, name: name.to_uppercase(), ..Line::default() };
    let mut rest = rest.trim();
    if matches!(line.name.as_str(), "FROM" | "RUN" | "COPY" | "ADD") {
        while let Some(option) = rest.strip_prefix("--") {
            let (option, after) = option.split_once(char::is_whitespace).unwrap_or((option, ""));
            let (name, value) = option.split_once('=').unwrap_or((option, ""));
            line.options.push((name.to_owned(), value.to_owned()));
            rest = after.trim_start();
        }
    }
    line.rest = rest.to_owned();
    line
}

/// Every `<<NAME`, `<<-NAME` and `<<"NAME"`: the name, whether tabs at the start go away, and whether variables count.
/// `<<<` is something else.
fn marks(text: &str) -> Vec<(String, bool, bool)> {
    let mut found = Vec::new();
    let mut before = ' ';
    let mut rest = text;
    while let Some(place) = rest.find("<<") {
        before = rest[..place].chars().next_back().unwrap_or(before);
        rest = &rest[place + 2..];
        if rest.starts_with('<') || before == '<' {
            rest = rest.trim_start_matches('<');
            continue;
        }
        let tabs = rest.starts_with('-');
        let after = rest.strip_prefix('-').unwrap_or(rest);
        let quote = after.chars().next().filter(|letter| "\"'".contains(*letter));
        let after = quote.map_or(after, |quote| &after[quote.len_utf8()..]);
        let length = after.find(|letter: char| !letter.is_ascii_alphanumeric() && !"_.-".contains(letter));
        let name = &after[..length.unwrap_or(after.len())];
        let ends = quote.is_none_or(|quote| after[name.len()..].starts_with(quote));
        if ends && name.starts_with(|letter: char| letter.is_ascii_alphabetic() || letter == '_') {
            found.push((name.to_owned(), tabs, quote.is_none()));
        }
        before = ' ';
    }
    found
}

/// Words with their quotes and variables taken out. With `whole` the spaces between them stay, and it is one text.
pub fn words(text: &str, escape: char, whole: bool, value: &dyn Fn(&str) -> Option<String>) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            _ if quote == Some(letter) => quote = None,
            '"' | '\'' if quote.is_none() => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            _ if letter == escape && quote != Some('\'') => match letters.next() {
                // Inside quotes it only counts before what has a meaning there.
                Some(next) if quote.is_some() && !"\"$".contains(next) && next != escape => {
                    word.get_or_insert_default().extend([letter, next]);
                }
                next => word.get_or_insert_default().extend(next.or(Some(letter))),
            },
            '$' if quote != Some('\'') => {
                let filled = variable(&mut letters, escape, value)?;
                word.get_or_insert_default().push_str(&filled);
            }
            _ if letter.is_whitespace() && quote.is_none() && !whole => found.extend(word.take()),
            _ => word.get_or_insert_default().push(letter),
        }
    }
    if quote.is_some() {
        return Err("a quote never ends".into());
    }
    found.extend(word);
    Ok(found)
}

/// The same for the lines of a text, where quotes are nothing special.
pub fn filled(text: &str, escape: char, value: &dyn Fn(&str) -> Option<String>) -> Result<String> {
    let mut found = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '$' => found += &variable(&mut letters, escape, value)?,
            _ if letter == escape => match letters.next_if(|next| *next == '$' || *next == escape) {
                Some(next) => found.push(next),
                None => found.push(letter),
            },
            _ => found.push(letter),
        }
    }
    Ok(found)
}

/// What comes after `$`.
fn variable(
    letters: &mut std::iter::Peekable<std::str::Chars>,
    escape: char,
    value: &dyn Fn(&str) -> Option<String>,
) -> Result<String> {
    let in_name = |letter: &char| letter.is_ascii_alphanumeric() || *letter == '_';
    if letters.next_if_eq(&'{').is_none() {
        let mut name = String::new();
        while let Some(letter) = letters.next_if(in_name) {
            name.push(letter);
        }
        return Ok(if name.is_empty() { "$".into() } else { value(&name).unwrap_or_default() });
    }
    let (mut inner, mut depth) = (String::new(), 1);
    for letter in letters.by_ref() {
        depth += i32::from(letter == '{') - i32::from(letter == '}');
        if depth == 0 {
            break;
        }
        inner.push(letter);
    }
    if depth > 0 {
        return Err("a ${ never ends".into());
    }
    let end = inner.find(|letter: char| !in_name(&letter)).unwrap_or(inner.len());
    let (name, rest) = inner.split_at(end);
    let found = value(name);
    // With a colon an empty value is like none.
    let (found, rest) = match rest.strip_prefix(':') {
        Some(rest) => (found.filter(|value| !value.is_empty()), rest),
        None => (found, rest),
    };
    let other = |text: &str| Ok(words(text, escape, true, value)?.concat());
    match (rest.chars().next(), found) {
        _ if name.is_empty() => Err(format!("${{{inner}}} has no name")),
        (None, found) => Ok(found.unwrap_or_default()),
        (Some('-'), Some(found)) => Ok(found),
        (Some('-'), None) | (Some('+'), Some(_)) => other(&rest[1..]),
        (Some('+'), None) => Ok(String::new()),
        (Some('?'), Some(found)) => Ok(found),
        (Some('?'), None) => Err(format!("{name} is not set: {}", &rest[1..])),
        _ => Err(format!("${{{inner}}} is more than this understands")),
    }
}

/// `["a", "b"]`, or nothing for a line that a shell reads.
pub fn list(text: &str) -> Option<Vec<String>> {
    text.starts_with('[').then(|| serde_json::from_str(text).ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(content: &str) -> Vec<(String, String)> {
        read(content).unwrap().lines.into_iter().map(|line| (line.name, line.rest)).collect()
    }

    #[test]
    fn a_line_goes_on_over_comments_and_empty_ones() {
        let file = "# a comment\nfrom a AS b\n\nRUN one \\\n  # why\n\n  two \\\n  && three\r\nCMD x";
        let is = |name: &str, rest: &str| (name.to_owned(), rest.to_owned());
        assert_eq!(lines(file), [is("FROM", "a AS b"), is("RUN", "one   two   && three"), is("CMD", "x")]);
        let file = "# escape=`\nRUN c:\\ `\n two\n";
        assert_eq!(lines(file), [is("RUN", "c:\\  two")]);
        assert_eq!(read(file).unwrap().escape, '`');
    }

    #[test]
    fn options_come_before_the_rest() {
        let file = read("COPY --from=a --link  x --y /z\nCMD --a b").unwrap();
        let option = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(file.lines[0].options, [option("from", "a"), option("link", "")]);
        assert_eq!((file.lines[0].rest.as_str(), file.lines[1].rest.as_str()), ("x --y /z", "--a b"));
    }

    #[test]
    fn a_text_ends_with_its_name() {
        let file = read("RUN <<A cat <<-'B' && x <<<C\n# a $x\nA\n\tb\n\tB\nCOPY <<\"D\" /d\nD\nCMD y").unwrap();
        let text = |name: &str, content: &str, fills| Text { name: name.into(), content: content.into(), fills };
        assert_eq!(file.lines[0].texts, [text("A", "# a $x\n", true), text("B", "b\n", false)]);
        assert_eq!(file.lines[1].texts, [text("D", "", false)]);
        assert_eq!(file.lines.len(), 3);
        assert_eq!(read("CMD a\nRUN <<A\nb").unwrap_err(), "2: A never comes");
        assert!(read("RUN echo $((1<<2)) a<< b").unwrap().lines[0].texts.is_empty());
    }

    #[test]
    fn words_have_quotes_and_variables() {
        let value = |name: &str| match name {
            "A" => Some("one two".to_owned()),
            "E" => Some(String::new()),
            _ => None,
        };
        let split = |text: &str| words(text, '\\', false, &value).map(|words| words.join("|"));
        for (text, wanted) in [
            ("a  $A '$A' \"$A b\"", "a|one two|$A|one two b"),
            (r#"\$A a\ b "a\"b\n" '' x"y"z"#, r#"$A|a b|a"b\n||xyz"#),
            ("${A}x $A- $ $B ${B:-$A} ${E-c} ${E:-c}", "one twox|one two-|$||one two||c"),
            ("${A:+yes} ${B:+no}x ${B-${A}}", "yes|x|one two"),
        ] {
            assert_eq!(split(text).unwrap(), wanted, "{text}");
        }
        for text in ["'a", "${A", "${A#o}", "${B:?gone}", "${}"] {
            assert!(split(text).is_err(), "{text}");
        }
        assert_eq!(words("  a  'b' ", '\\', true, &value).unwrap(), ["  a  b "]);
        assert_eq!(filled("it's \"$A\" \\$A \\n\n", '\\', &value).unwrap(), "it's \"one two\" $A \\n\n");
    }

    #[test]
    fn a_list_is_not_for_a_shell() {
        assert_eq!(list(r#"["a", "b c"]"#).unwrap(), ["a", "b c"]);
        assert!(list("[ -e /a ] && b").is_none() && list("a").is_none() && list("['a']").is_none());
    }
}
