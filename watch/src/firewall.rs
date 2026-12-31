//! Loads the rules that the system ships, with the ports that the person opened.
//!
//! The person writes ports, not rules: a line that cannot be read then opens nothing and closes nothing.

use std::fs;
use std::io::{self, Write};
use std::net::IpAddr;
use std::process::{Command, Stdio};

const RULES: &str = "/usr/lib/baluarte/firewall.nft";
const OPEN: &str = "/etc/baluarte/open-ports";

/// Loads everything in one step. A line that makes no sense is left out and said. `strict` then also fails, for the
/// person who has just changed the file. A start does not: the machine would go back to its older version for a typing
/// error.
pub fn load(strict: bool) -> io::Result<()> {
    let (open, bad) = parse(&fs::read_to_string(OPEN).unwrap_or_default());
    let mut rules = fs::read_to_string(RULES)?;
    for port in &open {
        if let Some((range, protocol)) = port.split_once('/') {
            rules.push_str(&format!("add element inet baluarte open_{protocol} {{ {range} }}\n"));
        }
    }
    for user in crate::system_users() {
        rules.push_str(&format!("add element inet baluarte system {{ {user} }}\n"));
    }
    let mut nft = Command::new("/usr/bin/nft").args(["-f", "-"]).stdin(Stdio::piped()).spawn()?;
    if let Some(mut input) = nft.stdin.take() {
        input.write_all(rules.as_bytes())?;
    }
    if !nft.wait()?.success() {
        return Err(io::Error::other("nft refused the rules, and those from before stay"));
    }
    println!("open besides SSH: {}", if open.is_empty() { "nothing".to_owned() } else { open.join(" ") });
    for line in &bad {
        eprintln!("{OPEN}: not a port, and left out: {}", crate::plain(line));
    }
    if strict && !bad.is_empty() { Err(io::Error::other("the other lines of the file are in use")) } else { Ok(()) }
}

/// The ports that the person opened, as `443/tcp` or `60000-61000/udp`.
pub fn open_ports() -> Vec<String> {
    parse(&fs::read_to_string(OPEN).unwrap_or_default()).0
}

/// Ports, and the lines that are none.
fn parse(text: &str) -> (Vec<String>, Vec<String>) {
    let lines = text.lines().map(|line| line.split('#').next().unwrap_or_default().trim());
    lines.filter(|line| !line.is_empty()).map(str::to_owned).partition(|line| is_port(line))
}

fn is_port(line: &str) -> bool {
    let Some((range, "tcp" | "udp")) = line.split_once('/') else { return false };
    let (first, last) = range.split_once('-').unwrap_or((range, range));
    matches!((number(first), number(last)), (Some(first), Some(last)) if first <= last)
}

/// Digits and nothing else: `parse` alone would take a plus sign, which nft does not.
fn number(text: &str) -> Option<u16> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|port| digits && *port > 0)
}

/// Where clouds answer about the machine: the addresses that the rules name.
pub fn cloud() -> io::Result<Vec<IpAddr>> {
    Ok(addresses(&fs::read_to_string(RULES)?))
}

fn addresses(rules: &str) -> Vec<IpAddr> {
    let lines = rules.lines().filter(|line| line.trim_start().starts_with("elements ="));
    lines.flat_map(|line| line.split([' ', ','])).filter_map(|word| word.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ports_open_something() {
        let (open, bad) = parse("# mine\n443/tcp\n\n 60000-61000/udp # mosh\n");
        assert_eq!(open, ["443/tcp", "60000-61000/udp"]);
        assert!(bad.is_empty());
        for line in ["443", "0/tcp", "70000/tcp", "9-8/tcp", "+80/tcp", "80/sctp", "80 }; flush ruleset; {/tcp", "/tcp"]
        {
            assert_eq!(parse(line), (Vec::new(), vec![line.to_owned()]), "{line}");
        }
    }

    #[test]
    fn the_rules_name_the_addresses_of_clouds() {
        let rules = include_str!(
            "../../image/mkosi.profiles/machine/mkosi.conf.d/watch/mkosi.extra/usr/lib/baluarte/firewall.nft"
        );
        let found = addresses(rules);
        assert!(found.contains(&"169.254.169.254".parse().unwrap()));
        assert!(found.contains(&"fd00:ec2::254".parse().unwrap()));
        assert_eq!(found.len(), 12);
    }
}
