//! The record: which programs ran that are not part of the system, and which addresses programs reached, one line of
//! JSON for each. It is the `witness` of the smaller edition with three more answers: the hash of the program, the
//! session that a cell belongs to, and the connections.
//!
//! What a program was told on its command line is never written down, because passwords and keys pass there.
//!
//! It is a record and not a wall. It does not see what `witness` does not see either: code that an interpreter reads,
//! a program handed to the dynamic loader, and the programs that a box has in its own `/usr`. Of connections it sees
//! those over TCP, also from a box, and not UDP.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv6Addr};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::{firewall, signs};

/// Something the kernel tells through a trace buffer of ours. Each has its own: a file name can hold a line break and
/// then a line that looks like the kernel's, and this way it can invent programs at most, and no connections.
struct Source {
    buffer: &'static str,
    event: &'static str,
    /// The kernel throws the rest away before this process hears of it.
    filter: &'static str,
}

const PROGRAMS: Source = Source {
    buffer: "/sys/kernel/tracing/instances/watch-programs",
    event: "events/sched/sched_process_exec",
    filter: r#"!(filename ~ "/usr/*") && !(filename ~ "/bin/*")"#,
};
/// From closed (7) to asking for a connection (2). The kernel is then still in the call of the program that asks.
const CONNECTIONS: Source = Source {
    buffer: "/sys/kernel/tracing/instances/watch-connections",
    event: "events/sock/inet_sock_set_state",
    filter: "oldstate == 7 && newstate == 2",
};

/// The same thing done again is told once an hour.
const HOUR: Duration = Duration::from_secs(3600);
const REMEMBERED: usize = 16384;
/// Lines of one user in an hour. A build makes hundreds of programs. One who makes many thousands would push out what
/// the others did, so the record says that it stopped and waits for the next hour.
const LIMIT: u32 = 2000;
/// Larger programs are named without a hash. Reading one of this size takes about 0.1 s.
const HASHED: u64 = 128 << 20;

#[derive(Serialize)]
struct Seen {
    program: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    /// The address and port that it reached for.
    #[serde(skip_serializing_if = "Option::is_none")]
    reached: Option<String>,
    /// The control group, which names the service, the session, the box or the cell. Missing, like the user, when the
    /// program had ended before anybody could ask.
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    /// For a cell, the control group of whoever started it.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<u32>,
}

/// Runs until one of its three parts fails. systemd then starts it again.
pub fn run() -> io::Result<()> {
    let (sender, receiver) = mpsc::channel();
    for part in [programs, connections, signs::watch] {
        let sender = sender.clone();
        thread::spawn(move || sender.send(part()));
    }
    receiver.recv().map_err(io::Error::other)?
}

fn programs() -> io::Result<()> {
    let system = fs::metadata("/usr")?.dev();
    let mut told = Told::default();
    follow(&PROGRAMS, |line| {
        let Some((name, pid)) = parse_program(line) else { return Ok(()) };
        let process = Process::of(pid);
        let program = process.program(name);
        // The process may see other folders than we do. Once it has ended, ours are what is left to look in.
        let own = process.folder.join("root").join(program.strip_prefix("/").unwrap_or(&program));
        let file = fs::metadata(&own).or_else(|_| fs::metadata(&program)).ok();
        if file.as_ref().is_some_and(|file| file.dev() == system) {
            return Ok(());
        }
        let stamp = file.map(|file| (file.ino(), file.size(), file.mtime(), file.mtime_nsec()));
        let key = format!("{}\n{stamp:?}\n{:?}\n{:?}", program.display(), process.user, process.place());
        let answer = told.answer(key, process.user, Instant::now());
        if answer == Answer::Known {
            return Ok(());
        }
        let program_text = program.to_string_lossy().into_owned();
        if process.user == Some(0) && process.runs_from_temporary(name, &program) {
            let group = process.group.as_deref().unwrap_or("an unknown group");
            sign("temporary-program", &format!("root ran {program_text} in {group}"));
        }
        if answer == Answer::Silent {
            return Ok(());
        }
        write(&process.seen(program_text, digest(&own), None))?;
        answer.last_words(process.user)
    })
}

fn connections() -> io::Result<()> {
    let cloud = firewall::cloud()?;
    let system = crate::system_users();
    let mut told = Told::default();
    // One signal an hour for each user and address: many of them would hide the others.
    let mut signed: HashMap<(u32, IpAddr), Instant> = HashMap::new();
    follow(&CONNECTIONS, |line| {
        let Some((name, pid, address, port)) = parse_connection(line) else { return Ok(()) };
        if address.is_loopback() || address.is_unspecified() {
            return Ok(());
        }
        let process = Process::of(Some(pid));
        let program = fs::read_link(process.folder.join("exe"));
        let program = program.map_or_else(|_| name.to_owned(), |path| path.to_string_lossy().into_owned());
        let key = format!("{program}\n{address} {port}\n{:?}\n{:?}", process.user, process.place());
        let answer = told.answer(key, process.user, Instant::now());
        if answer == Answer::Known {
            return Ok(());
        }
        // The cloud gives names and the time from the same address, to everybody.
        let secrets = cloud.contains(&address) && port != 53 && port != 123;
        if let Some(user) = process.user.filter(|user| secrets && !system.contains(user))
            && signed.get(&(user, address)).is_none_or(|last| last.elapsed() >= HOUR)
        {
            signed.insert((user, address), Instant::now());
            sign(
                "cloud-secrets",
                &format!("user {user} asked {address} for the secrets of this machine, with {program}"),
            );
        }
        if answer == Answer::Silent {
            return Ok(());
        }
        let reached = std::net::SocketAddr::new(address, port).to_string();
        write(&process.seen(program, None, Some(reached)))?;
        answer.last_words(process.user)
    })
}

/// A signal that cannot be told must not end the record.
fn sign(name: &str, text: &str) {
    if let Err(error) = signs::tell(name, text) {
        eprintln!("watch: {name}: {error}: {}", crate::plain(text));
    }
}

fn write(line: &impl Serialize) -> io::Result<()> {
    writeln!(io::stdout(), "{}", serde_json::to_string(line)?)
}

/// Hands each line of the kernel about `source` to `tell`.
fn follow(source: &Source, mut tell: impl FnMut(&str) -> io::Result<()>) -> io::Result<()> {
    let folder = Path::new(source.buffer);
    if !folder.exists() {
        fs::create_dir(folder)?;
    }
    // For each CPU. While a large program is read for its hash, others start.
    fs::write(folder.join("buffer_size_kb"), "256")?;
    fs::write(folder.join(source.event).join("filter"), source.filter)?;
    fs::write(folder.join(source.event).join("enable"), "1")?;

    let mut lost: Option<Instant> = None;
    for line in BufReader::new(File::open(folder.join("trace_pipe"))?).split(b'\n') {
        let line = line?;
        let line = String::from_utf8_lossy(&line);
        if !(line.starts_with("CPU:") && line.contains("LOST")) {
            tell(&line)?;
        } else if lost.is_none_or(|told| told.elapsed() >= Duration::from_secs(60)) {
            // More at once than the buffer holds. Silence would look like nothing had happened.
            lost = Some(Instant::now());
            write(&serde_json::json!({ "lost": line.trim() }))?;
        }
    }
    Err(io::Error::other(format!("{} has ended", source.buffer)))
}

/// The name a program was started by, and its process. A name may hold anything, also ` pid=`, so the last one counts.
fn parse_program(line: &str) -> Option<(&str, Option<u32>)> {
    let (_, event) = line.split_once(": sched_process_exec: filename=")?;
    // A name with a line break ends early. It is told as far as it goes.
    let Some((name, rest)) = event.rsplit_once(" pid=") else { return Some((event, None)) };
    Some((name, rest.split(' ').next().and_then(|pid| pid.parse().ok())))
}

/// Who asked for a connection, by the name that the program gives itself, and where to.
fn parse_connection(line: &str) -> Option<(&str, u32, IpAddr, u16)> {
    let (head, event) = line.split_once(": inet_sock_set_state: ")?;
    let (name, pid) = head.rsplit_once(" [")?.0.trim_end().rsplit_once('-')?;
    let field = |name: &str| event.split(' ').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
    // An address of IPv4 is here too, in the form ::ffff:192.0.2.1.
    let address: Ipv6Addr = field("daddrv6")?.parse().ok()?;
    Some((name.trim_start(), pid.parse().ok()?, address.to_canonical(), field("dport")?.parse().ok()?))
}

struct Process {
    folder: PathBuf,
    group: Option<String>,
    from: Option<String>,
    user: Option<u32>,
}

impl Process {
    fn of(pid: Option<u32>) -> Self {
        let folder = PathBuf::from(format!("/proc/{}", pid.unwrap_or_default()));
        let status = fs::read_to_string(folder.join("status")).unwrap_or_default();
        let group = group(&folder);
        // A cell names its group after the process that made it, which waits for the cell to end.
        let maker = group.as_deref().and_then(cell);
        Self {
            user: status.lines().find_map(|line| line.strip_prefix("Uid:\t")?.split('\t').next()?.parse().ok()),
            from: maker.and_then(|maker| self::group(Path::new(&format!("/proc/{maker}")))),
            group,
            folder,
        }
    }

    /// The whole path of the program, as the process sees it.
    fn program(&self, name: &str) -> PathBuf {
        let by_descriptor = name.starts_with("/proc/self/fd/") || name.starts_with("/dev/fd/");
        let found = if by_descriptor {
            fs::read_link(self.folder.join("exe")).ok()
        } else if name.starts_with('/') {
            None
        } else {
            fs::read_link(self.folder.join("cwd")).ok().map(|folder| folder.join(name.trim_start_matches("./")))
        };
        found.unwrap_or_else(|| PathBuf::from(name))
    }

    /// Where it ran. Each call of a cell has a group of its own, so for them this is where the cell was started.
    fn place(&self) -> Option<&str> {
        self.from.as_deref().or(self.group.as_deref().filter(|group| cell(group).is_none()))
    }

    /// Whether the process runs a program from a folder where everybody can write. The name alone could be invented:
    /// the process has to have the file as its program, or as the script that its interpreter was given.
    fn runs_from_temporary(&self, name: &str, program: &Path) -> bool {
        let words = fs::read(self.folder.join("cmdline")).unwrap_or_default();
        let given = words.split(|byte| *byte == 0).any(|word| word == name.as_bytes());
        given && temporary(program) || fs::read_link(self.folder.join("exe")).is_ok_and(|exe| temporary(&exe))
    }

    fn seen(&self, program: String, sha256: Option<String>, reached: Option<String>) -> Seen {
        Seen { program, sha256, reached, group: self.group.clone(), from: self.from.clone(), user: self.user }
    }
}

fn group(process: &Path) -> Option<String> {
    let text = fs::read_to_string(process.join("cgroup")).ok()?;
    Some(text.trim().strip_prefix("0::")?.to_owned())
}

/// The process that made a cell, from the name of the cell's control group.
pub fn cell(group: &str) -> Option<u32> {
    group.rsplit('/').next()?.strip_prefix("cell-")?.parse().ok()
}

fn temporary(path: &Path) -> bool {
    let mut whole = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::ParentDir => {
                whole.pop();
            }
            Component::Normal(name) => whole.push(name),
            _ => {}
        }
    }
    ["/tmp", "/var/tmp", "/dev/shm"].iter().any(|folder| whole.starts_with(folder))
}

/// The SHA-256 of a program, by which others may know it. coreutils has the code for that already.
fn digest(path: &Path) -> Option<String> {
    let file = crate::open(path).ok()?;
    if file.metadata().ok()?.len() > HASHED {
        return None;
    }
    let done = Command::new("/usr/bin/sha256sum").stdin(file).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8(done.stdout).ok()?;
    text.split(' ').next().filter(|sum| sum.len() == 64).map(str::to_owned)
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Tell,
    /// Tell it, and that nothing more of this user follows.
    Last,
    /// This user has had all the lines of the hour. It can still be a signal: nobody buys silence with noise.
    Silent,
    Known,
}

impl Answer {
    fn last_words(&self, user: Option<u32>) -> io::Result<()> {
        if *self == Self::Last {
            return write(&serde_json::json!({ "silent_for_an_hour": user, "after_lines": LIMIT }));
        }
        Ok(())
    }
}

/// What was told in this hour.
#[derive(Default)]
struct Told {
    since: Option<Instant>,
    seen: HashSet<String>,
    lines: HashMap<Option<u32>, u32>,
}

impl Told {
    fn answer(&mut self, key: String, user: Option<u32>, now: Instant) -> Answer {
        if self.since.is_none_or(|since| now.duration_since(since) >= HOUR) {
            *self = Self { since: Some(now), ..Self::default() };
        }
        if self.seen.len() >= REMEMBERED {
            self.seen.clear();
        }
        if !self.seen.insert(key) {
            return Answer::Known;
        }
        let lines = self.lines.entry(user).or_default();
        *lines = lines.saturating_add(1);
        match *lines {
            LIMIT => Answer::Last,
            lines if lines < LIMIT => Answer::Tell,
            _ => Answer::Silent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_whatever_is_in_it() {
        let line = " a pid=3-7403 [008] ..... 81.7: sched_process_exec: filename=/tmp/a pid=3 pid=7403 old_pid=7403";
        assert_eq!(parse_program(line), Some(("/tmp/a pid=3", Some(7403))));
        assert_eq!(
            parse_program("  sh-9 [000] ..... 5.2: sched_process_exec: filename=/var/two"),
            Some(("/var/two", None))
        );
    }

    #[test]
    fn reads_both_kinds_of_address() {
        let line = |name: &str, address: &str| {
            format!(
                "  {name}-7399    [010] ..... 81.6: inet_sock_set_state: family=AF_INET protocol=IPPROTO_TCP sport=0 \
                 dport=443 saddr=0.0.0.0 daddr=0.0.0.0 saddrv6=::1 daddrv6={address} \
                 oldstate=TCP_CLOSE newstate=TCP_SYN_SENT"
            )
        };
        for (address, expected) in [("::ffff:192.0.2.1", "192.0.2.1"), ("2001:db8::1", "2001:db8::1")] {
            let expected: IpAddr = expected.parse().unwrap();
            assert_eq!(parse_connection(&line("my-tool [x", address)), Some(("my-tool [x", 7399, expected, 443)));
        }
    }

    #[test]
    fn a_folder_for_everybody_is_known_by_any_name() {
        for name in ["/tmp/x", "/usr/../tmp/x", "/var/./tmp/x", "/dev/shm/x"] {
            assert!(temporary(Path::new(name)), "{name}");
        }
        for name in ["/tmpx/y", "/tmp/../usr/bin/x", "/home/ana/tmp/x"] {
            assert!(!temporary(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn a_cell_is_known_by_its_group() {
        assert_eq!(cell("/cells/cell-812"), Some(812));
        assert_eq!(cell("/system.slice/cell.service"), None);
    }

    #[test]
    fn one_loud_user_does_not_silence_another() {
        let mut told = Told::default();
        let now = Instant::now();
        let answers: Vec<_> = (0..=LIMIT).map(|n| told.answer(n.to_string(), Some(1000), now)).collect();
        assert_eq!(answers[0], Answer::Tell);
        assert_eq!(answers[LIMIT as usize - 1], Answer::Last);
        assert_eq!(answers[LIMIT as usize], Answer::Silent);
        assert_eq!(told.answer("other".into(), Some(1001), now), Answer::Tell);
        assert_eq!(told.answer("other".into(), Some(1001), now), Answer::Known);
        assert_eq!(told.answer("other".into(), Some(1001), now + HOUR), Answer::Tell);
    }
}
