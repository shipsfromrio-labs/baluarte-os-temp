//! The record in a form for people.

use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde::Deserialize;

use crate::record;

/// Reads the journal of the record: the time of each entry, and what it says.
pub fn journal(options: &[&str], mut entry: impl FnMut(&str, &str) -> io::Result<()>) -> io::Result<()> {
    let mut journalctl = Command::new("/usr/bin/journalctl")
        .args(["--namespace=watch", "--output=short-iso", "--quiet", "--no-pager", "--no-hostname"])
        // The kernel vouches for this field. Only root writes here, and this holds even if somebody else finds a way.
        .arg("_UID=0")
        .args(options)
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(output) = journalctl.stdout.take() {
        for line in BufReader::new(output).split(b'\n') {
            let line = line?;
            if let Some((time, message)) = parse(&String::from_utf8_lossy(&line)) {
                entry(time, message)?;
            }
        }
    }
    if journalctl.wait()?.success() { Ok(()) } else { Err(io::Error::other("the record cannot be read; ask as root")) }
}

/// Splits `2026-12-30T20:53:41-03:00 witness[1]: message`.
fn parse(line: &str) -> Option<(&str, &str)> {
    let (head, message) = line.split_once(": ")?;
    let (time, _) = head.split_once(' ')?;
    time.contains('T').then_some((time, message))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Seen {
    program: Option<String>,
    sha256: Option<String>,
    reached: Option<String>,
    group: Option<String>,
    from: Option<String>,
    user: Option<u32>,
}

pub fn show(options: &[&str]) -> io::Result<()> {
    let mut output = io::stdout().lock();
    journal(options, |time, message| writeln!(output, "{time}  {}", crate::plain(&tell(message))))
}

/// One entry in words. What is no line about a program is shown as it is: signals, and what was lost.
fn tell(message: &str) -> String {
    let seen: Seen = serde_json::from_str(message).unwrap_or_default();
    let Some(program) = seen.program else { return message.to_owned() };
    let user = seen.user.map_or_else(|| "somebody".to_owned(), |user| format!("user {user}"));
    let place = place(seen.group.as_deref().unwrap_or_default(), seen.from.as_deref());
    let what = match (seen.reached, seen.sha256) {
        (Some(address), _) => format!("reached {address} with {program}"),
        (None, Some(sum)) => format!("ran {program} (sha256 {})", sum.get(..12).unwrap_or(&sum)),
        (None, None) => format!("ran {program}"),
    };
    format!("{user}, {place}, {what}")
}

/// What a control group is to a person.
fn place(group: &str, from: Option<&str>) -> String {
    if let Some(cell) = record::cell(group) {
        return from.map_or_else(|| format!("cell {cell}"), |from| format!("cell {cell} of {}", place(from, None)));
    }
    for part in group.split('/') {
        let service = part.strip_suffix(".service");
        let boxed = |name: &'static str| service.and_then(|service| service.strip_prefix(name));
        if let Some(name) = boxed("baluarte-box@").or_else(|| boxed("systemd-nspawn@")) {
            return format!("box {name}");
        }
        if let Some(name) = part.strip_prefix("machine-").and_then(|name| name.strip_suffix(".scope")) {
            return format!("box {name}");
        }
        if let Some(number) = part.strip_prefix("session-").and_then(|name| name.strip_suffix(".scope")) {
            return format!("session {number}");
        }
        if let Some(name) = service {
            return format!("service {name}");
        }
    }
    if group.is_empty() { "place unknown".to_owned() } else { group.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_journal_has_a_time_and_a_message() {
        let line = "2026-12-30T20:53:41-03:00 witness[1]: ssh-key-added: a key: new";
        assert_eq!(parse(line), Some(("2026-12-30T20:53:41-03:00", "ssh-key-added: a key: new")));
        assert_eq!(parse("-- Boot 5: x"), None);
    }

    #[test]
    fn groups_have_names_that_people_use() {
        for (group, name) in [
            ("/user.slice/user-1000.slice/session-3.scope", "session 3"),
            ("/machine.slice/systemd-nspawn@work.service/payload/init.scope", "box work"),
            ("/machine.slice/baluarte-box@work.service/payload", "box work"),
            ("/machine.slice/machine-work.scope", "box work"),
            ("/system.slice/sshd.service", "service sshd"),
            ("/cells/cell-7", "cell 7"),
            ("", "place unknown"),
        ] {
            assert_eq!(place(group, None), name);
        }
        let session = Some("/user.slice/user-1000.slice/session-3.scope");
        assert_eq!(place("/cells/cell-7", session), "cell 7 of session 3");
    }

    #[test]
    fn an_entry_in_words() {
        let line = r#"{"program":"/home/ana/x","reached":"192.0.2.1:443","group":"/cells/cell-7","user":1000}"#;
        assert_eq!(tell(line), "user 1000, cell 7, reached 192.0.2.1:443 with /home/ana/x");
        assert_eq!(tell("ssh-key-added: a key"), "ssh-key-added: a key");
    }
}
