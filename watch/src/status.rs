//! One screen about the machine, and one sentence about what to do.
//!
//! Each answer comes from the part of the system that knows it, and a part that is not there or does not answer is
//! "not known". No answer stops the others.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::disks::{self, Disk};
use crate::signs::{self, Entries};
use crate::tell::{self, Whom};
use crate::{firewall, history};

const PROCESSOR: &str = "/sys/devices/system/cpu/vulnerabilities";
const SECURE_BOOT: &str = "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// The newest list of versions that `baluarte update` found and checked.
const LIST: &str = "/var/lib/baluarte/update/SHA256SUMS";
/// `baluarte backup` writes this after each copy.
const COPIED: &str = "/var/lib/baluarte/backup/last";
/// Signals on the screen. All of them are in `--json` and in the history.
const SHOWN: usize = 10;

/// What is not known is `null` in JSON.
#[derive(Default, Serialize)]
struct Status {
    version: Option<String>,
    on_trial: Option<bool>,
    waiting: Option<String>,
    came_back: Option<String>,
    available: Option<String>,
    failed_services: Option<Vec<String>>,
    disk_free_percent: Option<u32>,
    /// Those of `baluarte disk` that are open.
    added_disks: Vec<Added>,
    /// Only disks that say how they are. A virtual one often does not.
    disks: Option<Vec<Disk>>,
    memory_free_percent: Option<u32>,
    hottest_celsius: Option<u32>,
    clock_right: Option<bool>,
    state: Option<&'static str>,
    /// Whether `baluarte backup` has made a copy, and how long ago.
    copied: Option<bool>,
    copied_days_ago: Option<u64>,
    secure_boot: Option<bool>,
    processor_open: Option<Vec<Flaw>>,
    /// Flaws about which the kernel says that only the host knows.
    processor_unknown: Option<Vec<String>>,
    virtual_machine: Option<bool>,
    firewall: Option<bool>,
    open_ports: Vec<String>,
    sessions: Option<Vec<Session>>,
    signals: Option<Vec<Signal>>,
    /// Whom `baluarte tell` tells, and why it does not work if it does not.
    tells: Option<Whom>,
    as_root: bool,
    advice: String,
}

/// A flaw of the processor that nothing here covers.
#[derive(Debug, PartialEq, Eq, Serialize)]
struct Flaw {
    name: String,
    no_microcode: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Added {
    name: String,
    free_percent: Option<u32>,
    /// Whether both disks of a mirror work. Nothing when it is one disk.
    mirrored: Option<bool>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Session {
    session: String,
    user: String,
    class: Option<String>,
    tty: Option<String>,
    from: Option<String>,
}

#[derive(Serialize)]
struct Signal {
    time: String,
    name: String,
    text: String,
}

pub fn show(json: bool) -> io::Result<()> {
    let mut status = look();
    status.advice = advice(&status);
    let text = if json { serde_json::to_string(&status)? } else { screen(&status) };
    writeln!(io::stdout(), "{text}")
}

fn look() -> Status {
    let mounts = fs::read_to_string("/proc/self/mountinfo").ok();
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let version = signs::version(&release).map(str::to_owned);
    let entries = version.as_deref().and_then(|version| Entries::read(version).ok());
    let processor = processor();
    let copied_days_ago = days_since(Path::new(COPIED));
    let as_root = fs::metadata("/proc/self").is_ok_and(|process| process.uid() == 0);
    Status {
        on_trial: entries.as_ref().map(|entries| entries.on_trial),
        waiting: entries.as_ref().and_then(|entries| entries.waiting.clone()),
        came_back: entries.and_then(|entries| entries.came_back),
        available: crate::read(Path::new(LIST)).ok().and_then(|list| available(&list)),
        failed_services: ask("systemctl", &["list-units", "--failed", "--plain", "--no-legend", "--full"])
            .map(|text| text.lines().filter_map(|line| Some(line.split_whitespace().next()?.to_owned())).collect()),
        disk_free_percent: ask("df", &["--output=pcent", "/var"]).and_then(|text| free(&text)),
        added_disks: added(mounts.as_deref().unwrap_or_default(), Path::new("/sys/class/block"))
            .into_iter()
            .map(|name| {
                let used = ask("df", &["--output=pcent", &format!("/var/srv/{name}")]);
                let mirrored = mirrored(Path::new("/sys/fs/btrfs"), Path::new("/sys/class/block"), &name);
                Added { free_percent: used.and_then(|text| free(&text)), mirrored, name }
            })
            .collect(),
        disks: as_root.then(disks::all),
        memory_free_percent: fs::read_to_string("/proc/meminfo").ok().and_then(|text| memory(&text)),
        hottest_celsius: hottest(),
        clock_right: ask("timedatectl", &["show", "--property=NTPSynchronized", "--value"])
            .and_then(|text| yes(text.trim())),
        state: mounts.as_deref().and_then(state),
        copied: as_root.then_some(copied_days_ago.is_some()),
        copied_days_ago,
        // Four bytes of attributes come first.
        secure_boot: fs::read(SECURE_BOOT).ok().and_then(|bytes| bytes.get(4).map(|on| *on == 1)),
        processor_open: processor.as_ref().map(|files| files.iter().filter_map(flaw).collect()),
        processor_unknown: processor.map(|files| {
            files.into_iter().filter(|(_, text)| text.starts_with("Unknown")).map(|(name, _)| name).collect()
        }),
        // It says "none" and fails on a machine of its own.
        virtual_machine: ask("systemd-detect-virt", &["--vm"]).map(|text| text.trim() != "none"),
        firewall: ask("systemctl", &["is-active", "firewall.service"]).map(|text| text.trim() == "active"),
        open_ports: firewall::open_ports(),
        sessions: sessions(),
        signals: if as_root { signals() } else { None },
        tells: tell::whom(),
        version,
        as_root,
        advice: String::new(),
    }
}

/// What a program of the system answers. Some say something and still end with an error.
fn ask(program: &str, arguments: &[&str]) -> Option<String> {
    let done = Command::new(program).args(arguments).stderr(Stdio::null()).output().ok()?;
    (done.status.success() || !done.stdout.is_empty()).then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}

fn yes(text: &str) -> Option<bool> {
    match text {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// What is left, from the ` 77%` under the heading of `df`.
fn free(text: &str) -> Option<u32> {
    let used: u32 = text.lines().nth(1)?.trim().strip_suffix('%')?.parse().ok()?;
    100_u32.checked_sub(used)
}

fn memory(text: &str) -> Option<u32> {
    let field = |name: &str| -> Option<u64> {
        text.lines().find_map(|line| line.strip_prefix(name)?.trim().strip_suffix("kB")?.trim().parse().ok())
    };
    u32::try_from((field("MemAvailable:")? * 100).checked_div(field("MemTotal:")?)?).ok()
}

/// The hottest of the sensors that the kernel knows. A virtual machine has none.
fn hottest() -> Option<u32> {
    let files = |folder: &str| -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).collect()
    };
    let mut sensors: Vec<PathBuf> =
        files("/sys/class/thermal").into_iter().map(|zone| zone.join("temp")).filter(|file| file.exists()).collect();
    for chip in files("/sys/class/hwmon") {
        sensors.extend(files(&chip.to_string_lossy()).into_iter().filter(|file| {
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            name.starts_with("temp") && name.ends_with("_input")
        }));
    }
    let read = |file: &PathBuf| fs::read_to_string(file).ok()?.trim().parse::<u32>().ok();
    // A sensor without a cable says the most that it can.
    sensors.iter().filter_map(read).map(|thousandths| thousandths / 1000).filter(|degrees| *degrees < 150).max()
}

/// Whole days since this file was written. A clock that went back makes it today.
fn days_since(file: &Path) -> Option<u64> {
    let written = fs::metadata(file).ok()?.modified().ok()?;
    Some(written.elapsed().map_or(0, |time| time.as_secs() / 86400))
}

/// How what the person keeps is kept, from the list of mounts.
fn state(mounts: &str) -> Option<&'static str> {
    let mount = mounts.lines().rfind(|line| line.split(' ').nth(4) == Some("/var"))?;
    let mut fields = mount.split_once(" - ")?.1.split(' ');
    let (kind, source) = (fields.next()?, fields.next()?);
    if kind == "tmpfs" {
        return Some("in memory");
    }
    let device = fs::canonicalize(source).ok()?;
    let name = fs::read_to_string(Path::new("/sys/class/block").join(device.file_name()?).join("dm/uuid"));
    Some(if name.is_ok_and(|name| name.starts_with("CRYPT-")) { "encrypted" } else { "not encrypted" })
}

/// The names of the disks that `baluarte disk` opened, from the list of mounts. btrfs calls a device what it heard last,
/// and that is /dev/mapper/disk-data or /dev/dm-1.
fn added(mounts: &str, blocks: &Path) -> Vec<String> {
    let name = |line: &str| {
        let name = line.split(' ').nth(4)?.strip_prefix("/var/srv/")?;
        let device = line.split_once(" - ")?.1.split(' ').nth(1)?;
        let called = match device.strip_prefix("/dev/mapper/") {
            Some(called) => called.to_owned(),
            None => fs::read_to_string(blocks.join(device.strip_prefix("/dev/")?).join("dm/name")).ok()?,
        };
        half_of(called.trim(), name).then(|| name.to_owned())
    };
    mounts.lines().filter_map(name).collect()
}

/// Whether `device` is what `baluarte disk` calls an open half of the disk `name`.
fn half_of(device: &str, name: &str) -> bool {
    device.strip_prefix("disk-").or_else(|| device.strip_prefix("twin-")) == Some(name)
}

/// Whether both halves of the disk `name` are there and never failed, from what the kernel says of each btrfs.
fn mirrored(systems: &Path, blocks: &Path, name: &str) -> Option<bool> {
    let names = |folder: &Path| -> Vec<_> {
        fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.file_name()).collect()
    };
    let text = |path: &Path| fs::read_to_string(path).unwrap_or_default();
    let device = |device: &_| half_of(text(&blocks.join(device).join("dm/name")).trim(), name);
    let system = names(systems).into_iter().map(|uuid| systems.join(uuid)).find(|system| {
        let devices = names(&system.join("devices"));
        devices.iter().any(device)
    })?;
    let halves = names(&system.join("devinfo"));
    if halves.len() < 2 {
        return None;
    }
    // `write_errs 0`, and more of the same. A disk that was pulled out has nothing below it any more.
    let clean = |errors: &str| errors.lines().all(|line| line.ends_with(" 0"));
    let works = |half: &_| {
        let half = system.join("devinfo").join(half);
        text(&half.join("missing")).trim() == "0" && clean(&text(&half.join("error_stats")))
    };
    let there = |device: &_| !names(&blocks.join(device).join("slaves")).is_empty();
    Some(halves.iter().all(works) && names(&system.join("devices")).iter().all(there))
}

/// The version in the list of `baluarte update`.
fn available(list: &str) -> Option<String> {
    let version = list.lines().find_map(|line| line.strip_prefix("# version: "))?.trim();
    version.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.').then(|| version.to_owned())
}

/// The available version, if it is newer than the one that runs.
fn to_install(status: &Status) -> Option<&str> {
    let numbers = |version: &str| version.split('.').map(|part| part.parse().unwrap_or(0)).collect::<Vec<u64>>();
    let (found, running) = (status.available.as_deref()?, status.version.as_deref()?);
    (numbers(found) > numbers(running)).then_some(found)
}

/// The flaws of processors that the kernel knows, and what it says about each.
fn processor() -> Option<Vec<(String, String)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(PROCESSOR).ok()?.flatten() {
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        files.push((entry.file_name().to_string_lossy().into_owned(), text));
    }
    files.sort();
    Some(files)
}

/// The kernel says `Not affected`, `Mitigation: ...` or `Vulnerable...`, and the last of them also about KVM alone. A
/// mitigation can mention `SMT vulnerable` at its end, which is a warning and not an open flaw.
fn flaw((name, text): &(String, String)) -> Option<Flaw> {
    let text = text.trim();
    let open = text.strip_prefix("KVM: ").unwrap_or(text).starts_with("Vulnerable");
    open.then(|| Flaw { name: name.to_owned(), no_microcode: text.to_lowercase().contains("no microcode") })
}

fn sessions() -> Option<Vec<Session>> {
    let text = ask("loginctl", &["list-sessions", "--json=short"])?;
    let mut sessions: Vec<Session> = serde_json::from_str(&text).ok()?;
    // Each person also has a manager of services, which is no visit.
    sessions.retain(|session| session.class.as_deref().is_none_or(|class| class.starts_with("user")));
    for session in &mut sessions {
        let host = ask("loginctl", &["show-session", &session.session, "--property=RemoteHost", "--value"]);
        session.from = host.map(|host| crate::plain(host.trim())).filter(|host| !host.is_empty());
    }
    Some(sessions)
}

fn signals() -> Option<Vec<Signal>> {
    let mut signals = Vec::new();
    history::journal(&["--since=-24h", &format!("MESSAGE_ID={}", signs::ID)], |time, message| {
        let (name, text) = message.split_once(": ").unwrap_or((message, ""));
        signals.push(Signal { time: time.to_owned(), name: name.to_owned(), text: crate::plain(text) });
        Ok(())
    })
    .ok()?;
    Some(signals)
}

/// Something to do, or to know of.
#[derive(Debug, PartialEq, Eq)]
pub struct Thing {
    /// What it is about, and the same for as long as it is so. Empty for what only counts at the screen. What begins
    /// with `once ` happened, and is never over.
    pub key: String,
    /// For somebody who is elsewhere. It names no file and nothing that a program could choose the words of.
    pub fact: String,
    pub todo: String,
}

/// What `baluarte tell` says to somebody outside.
pub fn things_to_tell() -> Vec<Thing> {
    let mut things = things(&look());
    things.retain(|thing| !thing.key.is_empty());
    things
}

/// The one thing to do next.
fn advice(status: &Status) -> String {
    things(status).into_iter().next().map_or_else(|| "Nothing to do.".into(), |thing| thing.todo)
}

/// First what stops the machine from doing its work, then what may be an attack, then what can wait.
fn things(status: &Status) -> Vec<Thing> {
    let mut things = Vec::new();
    let mut add = |key: String, fact: String, todo: String| things.push(Thing { key, fact, todo });
    for disk in status.disks.iter().flatten().filter(|disk| disk.failing) {
        let fact = format!("the disk {} says that it is failing", disk.name);
        let todo = format!("The disk {} says that it is failing. Copy what matters to another one now.", disk.name);
        add(format!("disk {}", disk.name), fact, todo);
    }
    for Added { name, .. } in status.added_disks.iter().filter(|disk| disk.mirrored == Some(false)) {
        let fact = format!("one of the two disks of {name} does not work as it should");
        let todo = format!("One of the two disks of {name} does not work as it should: baluarte disk list");
        add(format!("half {name}"), fact, todo);
    }
    for service in status.failed_services.iter().flatten() {
        let todo = format!("Look at what failed: systemctl status {service}");
        add(format!("service {service}"), format!("{service} failed"), todo);
    }
    if status.firewall == Some(false) {
        let todo = "The firewall is off. Turn it on: systemctl restart firewall";
        add("firewall".into(), "the firewall is off".into(), todo.into());
    }
    for signal in status.signals.iter().flatten().rev() {
        let help =
            signs::SIGNALS.iter().find(|(name, _)| *name == signal.name).map_or("read the signals", |(_, help)| *help);
        let fact = format!("signal {} at {}", signal.name, signal.time);
        add(format!("once {fact}"), fact, format!("About {}: {help}.", signal.name));
    }
    if let Some(version) = &status.came_back {
        let fact = format!("version {version} did not work here, and the one before came back");
        let todo = format!("Version {version} did not work here. Stay on this one until there is a newer one.");
        add(format!("once back {version}"), fact, todo);
    }
    if let Some(free @ ..10) = status.disk_free_percent {
        let todo = "Make room on the disk. What fills it: du --one-file-system --max-depth=2 --human-readable /var";
        add("room".into(), format!("the disk is {}% full", 100 - free), todo.into());
    }
    for Added { name, free_percent, .. } in &status.added_disks {
        if let Some(free @ ..10) = free_percent {
            let todo =
                format!("Make room on the disk {name}. What fills it: du --max-depth=2 --human-readable /srv/{name}");
            add(format!("room {name}"), format!("the disk {name} is {}% full", 100 - free), todo);
        }
    }
    if status.clock_right == Some(false) {
        let todo = "The clock was not set by the network. Look at the network: networkctl";
        add("clock".into(), "the clock is not set by the network".into(), todo.into());
    }
    if let Some(Whom { place, fails: Some(why) }) = &status.tells {
        add(String::new(), String::new(), format!("{place} hears nothing of this machine: {why}. baluarte tell try"));
    }
    if let Some(version) = &status.waiting {
        add(String::new(), String::new(), format!("Restart to use version {version}: systemctl reboot"));
    }
    if let Some(version) = to_install(status) {
        let todo = format!("Version {version} is there to install: baluarte update");
        add(format!("once new {version}"), format!("version {version} is there to install"), todo);
    }
    if let Some(days @ 15..) = status.copied_days_ago {
        let todo = format!("The last copy of your files is {days} days old. Plug in the disk for copies.");
        add("copies".into(), format!("the last copy of the files is {days} days old"), todo);
    }
    if !status.as_root {
        add(String::new(), String::new(), "Ask again as root to see all of it: run0 baluarte status".into());
    }
    if status.state == Some("in memory") {
        let todo = "Nothing you save here outlives a restart. Install the system on a disk: baluarte install";
        add(String::new(), String::new(), todo.into());
    }
    things
}

/// What to do about the processor. It stays on its own line: most machines have an open flaw for as long as they live.
fn about_processor(status: &Status) -> String {
    let Some(open) = &status.processor_open else { return UNKNOWN.into() };
    let unknown = status.processor_unknown.as_deref().unwrap_or_default();
    if open.is_empty() && !unknown.is_empty() {
        return format!("no flaw is open that this machine can see; only the host knows about {}", unknown.join(", "));
    }
    if open.is_empty() {
        return "no known flaw is open".into();
    }
    let name = |flaw: &Flaw| flaw.name.clone() + if flaw.no_microcode { " (no microcode)" } else { "" };
    let names: Vec<_> = open.iter().map(name).collect();
    let help = if status.virtual_machine == Some(true) {
        "only whoever runs the host can close them"
    } else {
        "update the firmware of the board"
    };
    format!("open: {}; {help}", names.join(", "))
}

fn about_copies(status: &Status) -> String {
    match (status.copied, status.copied_days_ago) {
        (_, Some(0)) => "one of today".into(),
        (_, Some(1)) => "the last one is a day old".into(),
        (_, Some(days)) => format!("the last one is {days} days old"),
        (Some(_), None) => "none; to make them: baluarte backup".into(),
        (None, None) => UNKNOWN.into(),
    }
}

fn about_disks(status: &Status) -> String {
    let Some(disks) = &status.disks else { return UNKNOWN.into() };
    if disks.is_empty() {
        return "no disk here says how it is".into();
    }
    let about = |disk: &Disk| {
        let worn = disk.worn_percent.map(|percent| format!(", {percent}% worn")).unwrap_or_default();
        format!("{} {}{worn}", disk.name, if disk.failing { "IS FAILING" } else { "is well" })
    };
    disks.iter().map(about).collect::<Vec<_>>().join("; ")
}

const UNKNOWN: &str = "not known";

fn or_unknown<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| UNKNOWN.to_owned(), |value| value.to_string())
}

fn choice(value: Option<bool>, yes: &str, no: &str) -> String {
    or_unknown(value.map(|value| if value { yes } else { no }))
}

fn screen(status: &Status) -> String {
    let mut version = or_unknown(status.version.as_ref());
    if status.on_trial == Some(true) {
        version += ", on trial";
    }
    let next = match (&status.waiting, &status.came_back, &status.available) {
        (Some(waiting), ..) => format!("{waiting} starts next"),
        (None, Some(failed), _) => format!("{failed} did not work, and this version came back"),
        (None, None, Some(_)) => {
            to_install(status).map_or_else(|| "none".into(), |version| format!("{version} can be installed"))
        }
        (None, None, None) => UNKNOWN.into(),
    };
    let failed = match status.failed_services.as_deref() {
        Some([]) => "all well".into(),
        Some(failed) => format!("failed: {}", failed.join(" ")),
        None => UNKNOWN.into(),
    };
    let percent = |value: Option<u32>| or_unknown(value.map(|value| format!("{value}% free")));
    let mut room = vec![percent(status.disk_free_percent)];
    room.extend(status.added_disks.iter().map(|disk| {
        let halves =
            disk.mirrored.map_or("", |both| if both { " on two disks" } else { ", ONE OF ITS TWO DISKS FAILS" });
        format!("{} {}{halves}", disk.name, percent(disk.free_percent))
    }));
    let mut ports = vec!["22/tcp".to_owned()];
    ports.extend(status.open_ports.iter().cloned());
    let firewall = choice(status.firewall, &format!("on, open: {}", ports.join(" ")), "OFF");
    let sessions = match status.sessions.as_deref() {
        Some([]) => "nobody".into(),
        Some(sessions) => {
            let place = |session: &Session| {
                let from = session.from.clone().or_else(|| session.tty.clone());
                format!("{} ({})", crate::plain(&session.user), from.unwrap_or_else(|| "local".into()))
            };
            sessions.iter().map(place).collect::<Vec<_>>().join(", ")
        }
        None => UNKNOWN.into(),
    };
    let signals = match status.signals.as_deref() {
        Some([]) => "none in 24 hours".into(),
        Some(signals) => format!("{} in 24 hours", signals.len()),
        None => UNKNOWN.into(),
    };
    let tells = match &status.tells {
        Some(Whom { place, fails: None }) => place.clone(),
        Some(Whom { place, .. }) => format!("{place}, WHICH IT CANNOT REACH"),
        None if status.as_root => "nobody but you; to tell somebody elsewhere: baluarte tell".into(),
        None => UNKNOWN.into(),
    };
    let heat = status.hottest_celsius.map(|degrees| format!("{degrees} C"));
    let rows = [
        ("Version", version),
        ("Next version", next),
        ("Services", failed),
        ("Disk", room.join(", ")),
        ("Disk health", about_disks(status)),
        ("Memory", percent(status.memory_free_percent)),
        ("Temperature", or_unknown(heat)),
        ("Clock", choice(status.clock_right, "right", "NOT SET BY THE NETWORK")),
        ("Your files", or_unknown(status.state)),
        ("Copies", about_copies(status)),
        ("Secure Boot", choice(status.secure_boot, "on", "off")),
        ("Processor", about_processor(status)),
        ("Firewall", firewall),
        ("Logged in", sessions),
        ("Signals", signals),
        ("Tells", tells),
    ];
    let mut lines: Vec<String> = rows.iter().map(|(name, value)| format!("{name:<13} {value}")).collect();
    let signals = status.signals.as_deref().unwrap_or_default();
    // The newest are last, next to the advice.
    let hidden = signals.len().saturating_sub(SHOWN);
    if hidden > 0 {
        lines.push(format!("  {hidden} older ones: baluarte history"));
    }
    lines.extend(
        signals.iter().skip(hidden).map(|signal| format!("  {}  {}: {}", signal.time, signal.name, signal.text)),
    );
    lines.push(String::new());
    lines.push(status.advice.clone());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(name: &str) -> Signal {
        Signal { time: "2026-12-30T20:53:41-03:00".into(), name: name.into(), text: "text".into() }
    }

    #[test]
    fn numbers_of_the_system() {
        assert_eq!(free("Use%\n 77%\n"), Some(23));
        assert_eq!(free("df: broken"), None);
        assert_eq!(memory("MemTotal:  2000 kB\nMemFree: 1 kB\nMemAvailable:  500 kB\n"), Some(25));
        assert_eq!(memory("MemTotal: 0 kB\nMemAvailable: 0 kB\n"), None);
    }

    #[test]
    fn a_failing_disk_comes_before_all_else() {
        let disk = |name: &str, failing| Disk { name: name.into(), failing, worn_percent: None };
        let mut status = Status { as_root: true, disks: Some(Vec::new()), ..Status::default() };
        assert_eq!(about_disks(&status), "no disk here says how it is");
        status.failed_services = Some(vec!["a.service".into()]);
        status.disks = Some(vec![disk("/dev/a", false), disk("/dev/b", true)]);
        assert_eq!(about_disks(&status), "/dev/a is well; /dev/b IS FAILING");
        assert!(advice(&status).starts_with("The disk /dev/b says"));
    }

    #[test]
    fn an_old_copy_is_said_and_no_copy_is_no_alarm() {
        let mut status = Status { as_root: true, copied: Some(false), ..Status::default() };
        assert_eq!(about_copies(&status), "none; to make them: baluarte backup");
        assert_eq!(advice(&status), "Nothing to do.");
        status.copied_days_ago = Some(14);
        assert_eq!(advice(&status), "Nothing to do.");
        status.copied_days_ago = Some(15);
        assert_eq!(about_copies(&status), "the last one is 15 days old");
        assert!(advice(&status).starts_with("The last copy of your files is 15 days old"));
        assert_eq!(about_copies(&Status::default()), UNKNOWN);
    }

    #[test]
    fn files_kept_in_memory_are_told_from_files_on_a_disk() {
        let tmpfs = "24 1 0:22 / /var rw,relatime shared:1 - tmpfs tmpfs rw\n";
        assert_eq!(state(tmpfs), Some("in memory"));
        // What is mounted last is what programs see.
        let disk = "30 1 8:1 / /var rw shared:2 - ext4 /dev/null rw\n";
        assert_eq!(state(&format!("{tmpfs}{disk}")), Some("not encrypted"));
        assert_eq!(state("24 1 0:22 / /run rw - tmpfs tmpfs rw\n"), None);
    }

    #[test]
    fn a_disk_that_was_added_is_on_the_line_of_disks() {
        let line = |place: &str, device: &str| format!("9 1 0:9 / {place} rw - btrfs {device} rw\n");
        let mounts = line("/var", "/dev/mapper/state")
            + &line("/var/srv/data", "/dev/mapper/disk-data")
            + &line("/run/box/data", "/dev/mapper/disk-data")
            + &line("/var/srv/half", "/dev/mapper/twin-half")
            + &line("/var/srv/data-2", "/dev/mapper/disk-data")
            + &line("/var/srv/other", "/dev/sdb1")
            + &line("/var/srv/late", "/dev/dm-7");
        let blocks = std::env::temp_dir().join(format!("baluarte-added-{}", std::process::id()));
        fs::create_dir_all(blocks.join("dm-7/dm")).unwrap();
        fs::write(blocks.join("dm-7/dm/name"), "disk-late\n").unwrap();
        assert_eq!(added(&mounts, &blocks), ["data", "half", "late"]);
        fs::remove_dir_all(blocks).unwrap();
        let mut status = Status { as_root: true, disk_free_percent: Some(50), ..Status::default() };
        status.added_disks = vec![Added { name: "data".into(), free_percent: Some(9), mirrored: None }];
        assert!(screen(&status).contains("50% free, data 9% free\n"));
        assert!(advice(&status).starts_with("Make room on the disk data."));
        status.added_disks[0].mirrored = Some(true);
        assert!(screen(&status).contains("data 9% free on two disks\n"));
        status.added_disks[0].mirrored = Some(false);
        assert!(screen(&status).contains("data 9% free, ONE OF ITS TWO DISKS FAILS\n"));
        assert!(advice(&status).starts_with("One of the two disks of data"));
    }

    #[test]
    fn a_mirror_is_whole_while_both_halves_are_there_and_never_failed() {
        let place = std::env::temp_dir().join(format!("baluarte-mirror-{}", std::process::id()));
        let write = |path: &str, text: &str| {
            let path = place.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let look = |name| mirrored(&place.join("btrfs"), &place.join("block"), name);
        for (dm, name) in [("dm-1", "disk-data"), ("dm-2", "twin-data"), ("dm-3", "disk-one")] {
            write(&format!("block/{dm}/dm/name"), &format!("{name}\n"));
            write(&format!("block/{dm}/slaves/sda1/x"), "");
        }
        let well = "write_errs 0\nread_errs 0\n";
        for (half, dm) in
            [("a/devinfo/1", "a/devices/dm-1"), ("a/devinfo/2", "a/devices/dm-2"), ("b/devinfo/1", "b/devices/dm-3")]
        {
            write(&format!("btrfs/{half}/missing"), "0\n");
            write(&format!("btrfs/{half}/error_stats"), well);
            write(&format!("btrfs/{dm}/x"), "");
        }
        assert_eq!((look("data"), look("one"), look("other")), (Some(true), None, None));
        write("btrfs/a/devinfo/2/error_stats", "write_errs 3\nread_errs 0\n");
        assert_eq!(look("data"), Some(false));
        write("btrfs/a/devinfo/2/error_stats", well);
        write("btrfs/a/devinfo/2/missing", "1\n");
        assert_eq!(look("data"), Some(false));
        write("btrfs/a/devinfo/2/missing", "0\n");
        fs::remove_dir_all(place.join("block/dm-2/slaves/sda1")).unwrap();
        assert_eq!(look("data"), Some(false));
        fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn only_an_open_flaw_of_the_processor_counts() {
        let open = |text: &str| flaw(&("mds".into(), text.into())).map(|flaw| flaw.no_microcode);
        assert_eq!(open("Not affected\n"), None);
        assert_eq!(open("Mitigation: Clear CPU buffers; SMT vulnerable\n"), None);
        assert_eq!(open("Vulnerable\n"), Some(false));
        assert_eq!(open("Vulnerable: Clear CPU buffers attempted, no microcode; SMT Host state unknown\n"), Some(true));
        assert_eq!(open("KVM: Vulnerable\n"), Some(false));
    }

    #[test]
    fn the_processor_has_its_own_advice() {
        let mut status = Status { processor_open: Some(Vec::new()), as_root: true, ..Status::default() };
        assert_eq!(about_processor(&status), "no known flaw is open");
        status.processor_unknown = Some(vec!["srbds".into()]);
        assert!(about_processor(&status).ends_with("only the host knows about srbds"));
        status.processor_open = Some(vec![Flaw { name: "mds".into(), no_microcode: true }]);
        assert_eq!(about_processor(&status), "open: mds (no microcode); update the firmware of the board");
        status.virtual_machine = Some(true);
        assert_eq!(about_processor(&status), "open: mds (no microcode); only whoever runs the host can close them");
        assert_eq!(advice(&status), "Nothing to do.");
    }

    #[test]
    fn what_is_missing_is_not_known_and_breaks_nothing() {
        let status = Status::default();
        let screen = screen(&status);
        assert!(screen.matches(UNKNOWN).count() >= 12, "{screen}");
        assert!(serde_json::to_string(&status).unwrap().contains(r#""secure_boot":null"#));
    }

    #[test]
    fn only_a_newer_version_is_there_to_install() {
        let list = "# product: x\n# version: 2026.12.30\n0123  baluarte\n";
        let status =
            |version: &str| Status { version: Some(version.into()), available: available(list), ..Status::default() };
        assert_eq!(to_install(&status("2026.9.30")), Some("2026.12.30"));
        assert_eq!(to_install(&status("2026.12.30")), None);
        assert_eq!(to_install(&status("2027.01.02")), None);
        assert_eq!(available("# version: 1; reboot\n"), None);
    }

    #[test]
    fn the_worst_comes_first() {
        let mut status = Status { as_root: true, ..Status::default() };
        assert_eq!(advice(&status), "Nothing to do.");
        status.waiting = Some("3".into());
        assert_eq!(advice(&status), "Restart to use version 3: systemctl reboot");
        status.signals = Some(vec![signal("account-added"), signal("ssh-key-added")]);
        assert!(advice(&status).starts_with("About ssh-key-added: if nobody here added the key"));
        status.firewall = Some(false);
        assert!(advice(&status).contains("firewall"));
        status.failed_services = Some(vec!["a.service".into()]);
        assert_eq!(advice(&status), "Look at what failed: systemctl status a.service");
        // Whoever is elsewhere hears of all but the restart, and of a signal without its text.
        let told: Vec<_> = things(&status).into_iter().filter(|thing| !thing.key.is_empty()).collect();
        assert_eq!(told.len(), 4);
        assert_eq!(told[0].key, "service a.service");
        assert_eq!(told[2].key, "once signal ssh-key-added at 2026-12-30T20:53:41-03:00");
    }

    #[test]
    fn it_is_said_when_nobody_hears_the_machine() {
        let mut status = Status { as_root: true, ..Status::default() };
        assert!(screen(&status).contains("Tells         nobody but you"));
        status.tells = Some(Whom { place: "ntfy.sh".into(), fails: None });
        assert!(screen(&status).contains("Tells         ntfy.sh\n"));
        status.tells = Some(Whom { place: "ntfy.sh".into(), fails: Some("curl: (6) no such name".into()) });
        assert!(screen(&status).contains("Tells         ntfy.sh, WHICH IT CANNOT REACH\n"));
        assert_eq!(advice(&status), "ntfy.sh hears nothing of this machine: curl: (6) no such name. baluarte tell try");
    }

    #[test]
    fn every_signal_is_on_the_screen_or_counted() {
        let status = Status { signals: Some((0..12).map(|_| signal("ssh-key-added")).collect()), ..Status::default() };
        let screen = screen(&status);
        assert_eq!(screen.matches("ssh-key-added: text").count(), SHOWN);
        assert!(screen.contains("12 in 24 hours") && screen.contains("2 older ones"));
    }
}
