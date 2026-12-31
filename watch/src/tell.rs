//! Tells somebody outside what goes wrong here: `baluarte tell`.
//!
//! It says each thing once, and once more when it is over. What it said is in a file, so that a restart says nothing
//! twice. The name of the machine and what is wrong go out, and nothing that another program chose the words of.
//!
//! This part has all rights, because `status` needs them, and never speaks to the network. It hands one request to
//! tell-send.service, which is nobody and sees nothing of the machine.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;

use serde::Serialize;

use crate::status::{self, Thing};

/// The address, which is a secret: whoever has it can write to the same place.
const WHERE: &str = "/etc/baluarte/tell";
const TOLD: &str = "/var/lib/baluarte/tell/told";
/// Why the last message did not arrive. It is there until one does.
const FAILED: &str = "/var/lib/baluarte/tell/failed";
const REQUEST: &str = "/run/baluarte/tell.request";
/// What curl complains of. Nothing, when the message arrived.
const ANSWER: &str = "/run/baluarte/tell.answer";
/// One message has at most as many lines. Discord takes 2000 letters.
const LINES: usize = 10;

pub fn run(trial: bool) -> io::Result<()> {
    let address = match fs::read_to_string(WHERE) {
        Ok(text) => text.trim().to_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !trial => return Ok(()),
        Err(_) => return Err(io::Error::other("nobody is told yet: baluarte tell ADDRESS")),
    };
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    let told = if trial { String::new() } else { fs::read_to_string(TOLD).unwrap_or_default() };
    let things = status::things_to_tell();
    let first = if trial {
        Some("This is how you hear of this machine from now on: when something goes wrong, and when it is over.")
    } else if Path::new(FAILED).exists() {
        Some("This machine could not reach you for a while.")
    } else {
        None
    };
    if let Some(text) = message(name.trim(), first, &told, &things)
        && let Err(error) = send(&request(&address, name.trim(), &text))
    {
        keep(FAILED, &error.to_string())?;
        if trial {
            return Err(error);
        }
        // A service that fails would count against a version that is on trial. `baluarte status` says it instead.
        eprintln!("watch: {} was not told: {error}", host(&address));
        return Ok(());
    }
    keep(TOLD, &things.iter().fold(String::new(), |all, thing| all + &format!("{}\t{}\n", thing.key, thing.fact)))?;
    match fs::remove_file(FAILED) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Who is told, and why it does not work if it does not.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Whom {
    pub place: String,
    pub fails: Option<String>,
}

/// Only root can see it.
pub fn whom() -> Option<Whom> {
    let address = fs::read_to_string(WHERE).ok()?;
    let fails = fs::read_to_string(FAILED).ok().map(|text| crate::plain(text.trim()));
    Some(Whom { place: crate::plain(host(address.trim())), fails })
}

/// What is new since `told`, and what is over. Nothing when nobody has to hear of it.
fn message(name: &str, first: Option<&str>, told: &str, things: &[Thing]) -> Option<String> {
    let told: Vec<(&str, &str)> = told.lines().filter_map(|line| line.split_once('\t')).collect();
    let fresh = things
        .iter()
        .filter(|thing| !told.iter().any(|(key, _)| *key == thing.key))
        .map(|thing| format!("- {}", thing.fact));
    // What happened once is never over.
    let over = told
        .iter()
        .filter(|(key, _)| !key.starts_with("once ") && !things.iter().any(|thing| thing.key == *key))
        .map(|(_, fact)| format!("- over: {fact}"));
    let lines: Vec<String> = fresh.chain(over).collect();
    if lines.is_empty() && first.is_none() {
        return None;
    }
    let mut text = format!("{name}:\n");
    if let Some(first) = first {
        text += first;
        text += "\n";
    }
    if lines.is_empty() {
        text += "- nothing is new\n";
    }
    for line in lines.iter().take(LINES) {
        text.extend(line.chars().take(150));
        text += "\n";
    }
    if lines.len() > LINES {
        let _ = writeln!(text, "- and {} more", lines.len() - LINES);
    }
    text += "To see how it is now: run0 baluarte status";
    Some(text)
}

/// The machine in an address, without a password that stands before it.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
    place.rsplit('@').next().unwrap_or_default()
}

/// What curl has to do, as its file of options. On its command line every program here could read the address.
fn request(address: &str, name: &str, text: &str) -> String {
    let (kind, option, body) = match host(address) {
        "discord.com" | "discordapp.com" => (
            "application/json",
            "data-raw",
            serde_json::json!({ "content": text, "allowed_mentions": { "parse": [] } }).to_string(),
        ),
        "hooks.slack.com" => ("application/json", "data-raw", serde_json::json!({ "text": text }).to_string()),
        "api.telegram.org" => ("application/x-www-form-urlencoded", "data-urlencode", format!("text={text}")),
        // ntfy, and whatever takes a text.
        _ => ("text/plain; charset=utf-8", "data-raw", text.to_owned()),
    };
    let options = [
        ("url", address),
        ("header", &format!("Content-Type: {kind}")),
        ("header", &format!("Title: {name}")),
        (option, &body),
        ("proto", "=https,http"),
        ("max-time", "60"),
        ("output", "/dev/null"),
    ];
    let mut file = "globoff\nfail\nsilent\nshow-error\n".to_owned();
    for (option, value) in options {
        let value = value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
        let _ = writeln!(file, "{option} = \"{value}\"");
    }
    file
}

fn send(request: &str) -> io::Result<()> {
    keep(REQUEST, request)?;
    let _ = fs::remove_file(ANSWER);
    let started = Command::new("systemctl").args(["start", "tell-send.service"]).status();
    let _ = fs::remove_file(REQUEST);
    if !started?.success() {
        return Err(io::Error::other("tell-send.service did not start"));
    }
    match fs::read_to_string(ANSWER)?.trim() {
        "" => Ok(()),
        answer => Err(io::Error::other(crate::plain(answer))),
    }
}

/// Writes a file that only root can read, and that a power cut leaves whole.
fn keep(path: &str, text: &str) -> io::Result<()> {
    if let Some(folder) = Path::new(path).parent() {
        fs::create_dir_all(folder)?;
    }
    let new = format!("{path}.new");
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(key: &str, fact: &str) -> Thing {
        Thing { key: key.into(), fact: fact.into(), todo: String::new() }
    }

    #[test]
    fn each_thing_is_said_once_and_once_more_when_it_is_over() {
        let failed = thing("service a.service", "the service a.service failed");
        let said = message("ship", None, "", std::slice::from_ref(&failed)).unwrap();
        assert_eq!(said, "ship:\n- the service a.service failed\nTo see how it is now: run0 baluarte status");
        let told = "service a.service\tthe service a.service failed\nonce signal 1 x\tsomething happened\n";
        assert_eq!(message("ship", None, told, &[failed]), None);
        let said = message("ship", None, told, &[]).unwrap();
        assert!(said.contains("- over: the service a.service failed\n") && !said.contains("something happened"));
        assert_eq!(message("ship", None, "", &[]), None);
        assert!(message("ship", Some("Hello."), "", &[]).unwrap().contains("Hello.\n- nothing is new\n"));
    }

    #[test]
    fn a_message_is_never_too_long() {
        let many: Vec<Thing> = (0..50).map(|n| thing(&format!("k{n}"), &"x".repeat(500))).collect();
        let said = message("ship", None, "", &many).unwrap();
        assert!(said.len() < 1900 && said.contains("- and 40 more\n"));
    }

    #[test]
    fn every_place_gets_it_in_its_own_form() {
        let ask = |address| request(address, "ship", "ship:\n- a \"b\" \\c");
        let plain = ask("https://ntfy.sh/topic");
        assert!(plain.contains("url = \"https://ntfy.sh/topic\"\n") && plain.contains("Title: ship"));
        assert!(plain.contains(r#"data-raw = "ship:\n- a \"b\" \\c""#));
        assert!(ask("https://hooks.slack.com/services/T/B/x").contains(r#"data-raw = "{\"text\":\"ship:\\n- a "#));
        assert!(ask("https://discord.com/api/webhooks/1/x").contains(r#"\"allowed_mentions\":{\"parse\":[]}"#));
        assert!(ask("https://api.telegram.org/botX/sendMessage?chat_id=1").contains("data-urlencode = \"text=ship:"));
    }

    #[test]
    fn the_name_of_the_place_has_no_password() {
        assert_eq!(host("https://ana:secret@ntfy.example/topic?auth=x"), "ntfy.example");
        assert_eq!(host("http://10.0.2.2:8080/topic"), "10.0.2.2:8080");
        assert_eq!(host("https://ntfy.sh?x=a@b"), "ntfy.sh");
    }
}
