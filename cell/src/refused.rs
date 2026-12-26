//! What a cell refused, in a form the caller can act on: the thing wanted, the policy key that decides it,
//! and what that key allows today.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::policy::Policy;

/// Two trace buffers, which the system prepares at boot. Landlock writes in one every command that enters a
/// cell, and in the other every access it refuses. They are apart because the kernel writes a buffer out as
/// text, from its first line, each time it is read: only a cell that was refused something should wait for that.
const ENTERED: &str = "/sys/kernel/tracing/instances/cell-entered";
const REFUSED: &str = "/sys/kernel/tracing/instances/cell-refused";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Refused {
    /// What was tried: `read_file`, `connect_tcp`, or the name of a system call.
    pub wanted: String,
    /// The file or port it was tried on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub times: u32,
    /// The policy key that would allow it. Without one, no policy can.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<&'static str>,
    /// What that key allows now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<String>,
}

impl Refused {
    pub fn call(name: String, times: u32) -> Self {
        Self { wanted: name, target: None, times, key: None, allowed: Vec::new() }
    }

    /// A program in a folder where nothing runs. The mount refuses it before Landlock can say which.
    pub fn program(policy: &Policy) -> Self {
        explain("execute".into(), String::new(), 1, policy)
    }
}

/// Makes the buffers and turns on the events that say who entered a cell and what it was refused.
pub fn prepare() -> Result<(), String> {
    record(ENTERED, |event| event == "landlock_enforce_domain").map_err(|error| format!("{ENTERED}: {error}"))?;
    record(REFUSED, |event| event.starts_with("landlock_deny_")).map_err(|error| format!("{REFUSED}: {error}"))
}

fn record(buffer: &str, wanted: impl Fn(&str) -> bool) -> io::Result<()> {
    let folder = Path::new(buffer);
    if !folder.exists() {
        fs::create_dir(folder)?;
    }
    fs::write(folder.join("buffer_size_kb"), "64")?;
    for event in fs::read_dir(folder.join("events/landlock"))? {
        let event = event?;
        if wanted(&event.file_name().to_string_lossy()) {
            fs::write(event.path().join("enable"), "1")?;
        }
    }
    Ok(())
}

/// Whether refusals by Landlock can be seen at all.
pub fn watched() -> bool {
    [ENTERED, REFUSED]
        .iter()
        .all(|buffer| fs::read_to_string(format!("{buffer}/tracing_on")).is_ok_and(|on| on.trim() == "1"))
}

/// How many accesses Landlock has refused so far, in any cell. The kernel counts them without writing them out.
pub fn count() -> io::Result<u64> {
    let mut total = 0;
    for processor in fs::read_dir(format!("{REFUSED}/per_cpu"))? {
        total += counted(&fs::read_to_string(processor?.path().join("stats"))?);
    }
    Ok(total)
}

/// The events that a processor recorded: those still in the buffer, and those that newer ones pushed out.
fn counted(stats: &str) -> u64 {
    let field = |name: &str| -> u64 {
        stats.lines().find_map(|line| line.strip_prefix(name)?.trim().parse().ok()).unwrap_or_default()
    };
    field("entries:") + field("overrun:")
}

/// Refusals recorded for the command whose process id, seen from outside, is `pid`. `before` is what `count` gave
/// before the command began: while it stands, nobody was refused anything.
pub fn by_landlock(pid: i32, before: &io::Result<u64>, policy: &Policy) -> Vec<Refused> {
    if let (Ok(before), Ok(now)) = (before, count())
        && *before == now
    {
        return Vec::new();
    }
    let read = |buffer: &str| fs::read_to_string(format!("{buffer}/trace")).unwrap_or_default();
    parse(&(read(ENTERED) + &read(REFUSED)), pid, policy)
}

fn parse(trace: &str, pid: i32, policy: &Policy) -> Vec<Refused> {
    // A command may enter a domain of its own inside the cell.
    let mut domains = Vec::new();
    let mut found: BTreeMap<(String, String), u32> = BTreeMap::new();
    for line in trace.lines() {
        let Some((head, event)) = line.split_once(": landlock_") else { continue };
        let Some((event, fields)) = event.split_once(": ") else { continue };
        // The kernel escapes spaces and `=` inside values, so splitting on them is safe.
        let field = |name: &str| {
            fields.split(' ').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, v)| v))
        };
        if event == "enforce_domain" && writer(head) == Some(pid) {
            domains.extend(field("domain"));
        } else if event.starts_with("deny_") && field("domain").is_some_and(|domain| domains.contains(&domain)) {
            let wanted = field("blockers").unwrap_or(event.trim_start_matches("deny_"));
            let target = field("path").or(field("port")).unwrap_or_default();
            *found.entry((wanted.into(), unescape(target))).or_default() += 1;
        }
    }
    found.into_iter().map(|((wanted, target), times)| explain(wanted, target, times, policy)).collect()
}

/// The process id in the start of a trace line, `name-123  [001] ...`, where the name may have any `-`.
fn writer(head: &str) -> Option<i32> {
    head.split(" [").next()?.trim_end().rsplit('-').next()?.parse().ok()
}

fn explain(wanted: String, target: String, times: u32, policy: &Policy) -> Refused {
    let text = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
    let (key, allowed) = match wanted.as_str() {
        w if w.contains("execute") => (Some("execute"), text(&policy.execute)),
        w if w.contains("tcp") || w.contains("udp") => {
            (w.contains("connect").then_some("connect"), policy.connect.iter().map(u16::to_string).collect())
        }
        "read_file" | "read_dir" | "read_file|read_dir" => (Some("read"), text(&policy.read)),
        w if ["write", "make", "remove", "refer", "truncate"].iter().any(|word| w.contains(word)) => {
            (Some("write"), text(&policy.write))
        }
        _ => (None, Vec::new()),
    };
    Refused { wanted, target: (!target.is_empty()).then_some(target), times, key, allowed }
}

/// Undoes the kernel's `\040` escapes.
fn unescape(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let octal = tail.get(..3).filter(|_| *first == b'\\').and_then(|digits| std::str::from_utf8(digits).ok());
        if let Some(byte) = octal.and_then(|digits| u8::from_str_radix(digits, 8).ok()) {
            bytes.push(byte);
            rest = &tail[3..];
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = r"# tracer: nop
            cell-77      [001] .....     5.10: landlock_enforce_domain: domain=1a complete=1 process_wide=1 no_new_privs=1
            cell-99      [000] .....     5.11: landlock_enforce_domain: domain=1b complete=1 process_wide=1 no_new_privs=1
        my-tool-78      [001] .....     5.20: landlock_deny_access_fs: domain=1a same_exec=0 logged=0 blockers=read_file dev=0:20 ino=9 path=/etc/a\040b
        my-tool-78      [001] .....     5.21: landlock_deny_access_fs: domain=1a same_exec=0 logged=0 blockers=read_file dev=0:20 ino=9 path=/etc/a\040b
             cat-99      [000] .....     5.22: landlock_deny_access_fs: domain=1b same_exec=0 logged=0 blockers=read_file dev=0:20 ino=9 path=/other
";

    #[test]
    fn finds_only_what_this_command_was_refused() {
        let policy = Policy { read: vec!["/usr".into()], ..Policy::default() };
        let expected = Refused {
            wanted: "read_file".into(),
            target: Some("/etc/a b".into()),
            times: 2,
            key: Some("read"),
            allowed: vec!["/usr".into()],
        };
        assert_eq!(parse(LINES, 77, &policy), [expected]);
        assert_eq!(parse(LINES, 78, &policy), []);
    }

    #[test]
    fn counts_what_newer_events_pushed_out() {
        let stats =
            "entries: 12\noverrun: 30\ncommit overrun: 0\nbytes: 900\nnow ts: 5.5\ndropped events: 0\nread events: 0\n";
        assert_eq!(counted(stats), 42);
    }

    #[test]
    fn a_name_with_dashes_does_not_hide_its_process() {
        assert_eq!(writer("        my-tool-78      [001] .....     5.20"), Some(78));
    }
}
