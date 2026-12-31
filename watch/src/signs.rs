//! Signals: the few things that almost never happen by accident. Each is one line in the journal of the record, with a
//! name that does not change, and `baluarte status` shows those of the last day.
//!
//! This part looks every few seconds at the files that say who may come in and what starts by itself. It asks for the
//! files instead of waiting to be told: `/etc` is an overlay, where inotify loses a file when it is first written to.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Every signal, and what to do about it.
pub const SIGNALS: [(&str, &str); 8] = [
    ("temporary-program", "find out who put that program there; nothing of the system runs from such a folder"),
    ("ssh-key-added", "if nobody here added the key, take its line out of the file"),
    ("account-added", "if nobody here made that change, take that account or that right away"),
    ("service-added", "if nobody here wrote that file, stop the service and delete the file"),
    (
        "cloud-secrets",
        "it was refused; look at that program, and renew the keys of the machine if it ran as root before",
    ),
    ("many-refusals", "a program in a cell tries everything; look at what it was asked to do"),
    ("update-came-back", "the version before is running; look at its last start: journalctl --boot=-1 --priority=err"),
    ("update-refused", "do not install that version by hand; read the project's page about releases first"),
];
/// The same for every signal, for `journalctl MESSAGE_ID=`.
pub const ID: &str = "b0be6f7d0c6a46c984e1c177e1249ded";
/// The journal of the record. Only root can write to its socket.
const JOURNAL: &str = "/run/systemd/journal.watch/socket";

const KNOWN: &str = "/var/lib/baluarte/watch/known.json";
/// The program that makes the first user leaves this when it is done.
const SET_UP: &str = "/var/lib/baluarte/setup.done";
const ENTRIES: &str = "/efi/EFI/Linux";
const PAUSE: Duration = Duration::from_secs(5);
const MINUTE: Duration = Duration::from_secs(60);

/// Refusals in a minute, in all cells together. A build that is refused its cache asks some dozens of times. A program
/// that tries every port or every file asks thousands of times.
const MANY: u64 = 500;
const REFUSED: &str = "/sys/kernel/tracing/instances/cell-refused/per_cpu";

/// Writes one signal into the journal.
pub fn tell(name: &str, text: &str) -> io::Result<()> {
    if !SIGNALS.iter().any(|(known, _)| *known == name) {
        let names: Vec<_> = SIGNALS.iter().map(|(known, _)| *known).collect();
        return Err(io::Error::other(format!("no such signal; there are {}", names.join(" "))));
    }
    // One field on each line. A line break in the text would begin another field.
    let text = crate::plain(text);
    let entry = format!(
        "MESSAGE={name}: {text}\nPRIORITY=4\nSYSLOG_IDENTIFIER=watch\nMESSAGE_ID={ID}\nBALUARTE_SIGNAL={name}\n"
    );
    UnixDatagram::unbound()?.send_to(entry.as_bytes(), JOURNAL).map(|_| ())
}

/// Something that is so, and the signal for when it was not so before.
struct Fact {
    value: String,
    signal: &'static str,
    text: String,
}

/// Compares what is with what was, for as long as the machine is on.
pub fn watch() -> io::Result<()> {
    // Without a list from before there is nothing to compare with: what is there now is how the machine begins.
    let mut known: Option<BTreeMap<String, String>> =
        fs::read_to_string(KNOWN).ok().and_then(|text| serde_json::from_str(&text).ok());
    // Told once for each version, however often the machine starts.
    let came_back = came_back();
    if let Some(version) = &came_back
        && known.as_ref().and_then(|known| known.get("came back")) != Some(version)
    {
        tell("update-came-back", &format!("version {version} did not start as it should, and this one took over"))?;
    }
    let (mut since, mut before) = (Instant::now(), refusals());
    loop {
        // A round that could not read the accounts says nothing about them.
        if let Ok(facts) = facts() {
            let mut now: BTreeMap<_, _> = facts.iter().map(|(key, fact)| (key.clone(), fact.value.clone())).collect();
            if let Some(version) = &came_back {
                now.insert("came back".to_owned(), version.clone());
            }
            // Until the machine has its first user, a new account and a new key are what everybody waits for.
            if Path::new(SET_UP).exists() {
                now.insert("set up".to_owned(), String::new());
            }
            let compare = known.as_ref().is_some_and(|known| known.contains_key("set up"));
            for (key, fact) in facts.iter().filter(|_| compare) {
                if known.as_ref().is_some_and(|known| known.get(key) != Some(&fact.value)) {
                    tell(fact.signal, &fact.text)?;
                }
            }
            if known.as_ref() != Some(&now) {
                // On a full disk the list stays as it was, and a signal may come again after the next start.
                if let Err(error) = keep(&now) {
                    eprintln!("watch: {KNOWN}: {error}");
                }
                known = Some(now);
            }
        }
        if since.elapsed() >= MINUTE {
            let total = refusals();
            let refused = total.saturating_sub(before);
            if refused >= MANY {
                tell("many-refusals", &format!("cells refused {refused} files, ports or programs in a minute"))?;
            }
            (since, before) = (Instant::now(), total);
        }
        thread::sleep(PAUSE);
    }
}

fn keep(known: &BTreeMap<String, String>) -> io::Result<()> {
    let new = format!("{KNOWN}.new");
    fs::write(&new, serde_json::to_string(known)?)?;
    fs::File::open(&new)?.sync_all()?;
    fs::rename(&new, KNOWN)
}

fn facts() -> io::Result<BTreeMap<String, Fact>> {
    let mut facts = BTreeMap::new();
    let mut add = |key: String, value: String, signal, text| facts.insert(key, Fact { value, signal, text });
    // Accounts below 1000 belong to services, and come with a version of the system.
    let accounts = accounts(&fs::read_to_string("/etc/passwd")?);
    let people = || accounts.iter().filter(|account| account.user == 0 || (1000..60000).contains(&account.user));
    for Account { name, user, .. } in people() {
        add(
            format!("account {name}"),
            user.to_string(),
            "account-added",
            format!("the account {name} ({user}) is new"),
        );
    }
    for name in administrators(&fs::read_to_string("/etc/group")?) {
        let text = format!("{name} can become administrator now");
        add(format!("administrator {name}"), String::new(), "account-added", text);
    }
    let mut files: Vec<PathBuf> = people().map(|account| account.home.join(".ssh/authorized_keys")).collect();
    files.extend(list(Path::new("/etc/ssh/authorized_keys.d")));
    for file in files {
        for key in crate::read(&file).unwrap_or_default().lines().filter_map(key) {
            // The end of a key tells it from others, and the whole of it is no secret.
            let end = &key[key.len().saturating_sub(12)..];
            let text = format!("a key that ends in {end} opens this machine now, from {}", file.display());
            add(format!("key {} {}", file.display(), hash(key)), String::new(), "ssh-key-added", text);
        }
    }
    for file in units(Path::new("/etc/systemd/system")) {
        let text = format!("{} is new, or not as it was", file.display());
        let contents = crate::read(&file).unwrap_or_default();
        add(format!("service {}", file.display()), hash(&contents), "service-added", text);
    }
    Ok(facts)
}

pub struct Account {
    pub name: String,
    pub user: u32,
    home: PathBuf,
}

/// The accounts in the text of `/etc/passwd`.
pub fn accounts(text: &str) -> Vec<Account> {
    let account = |line: &str| {
        let fields: Vec<_> = line.split(':').collect();
        let [name, _, user, _, _, home, ..] = fields.as_slice() else { return None };
        Some(Account { name: (*name).to_owned(), user: user.parse().ok()?, home: PathBuf::from(home) })
    };
    text.lines().filter_map(account).collect()
}

/// The members of the group whose members may become root, from the text of `/etc/group`.
fn administrators(text: &str) -> Vec<String> {
    let members = text.lines().find(|line| line.starts_with("wheel:")).and_then(|line| line.rsplit(':').next());
    members.unwrap_or_default().split(',').filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

/// The key in a line of `authorized_keys`, which may have options before it and a comment after it.
fn key(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let mut words = line
        .split_whitespace()
        .skip_while(|word| !["ssh-", "ecdsa-", "sk-ssh-", "sk-ecdsa-"].iter().any(|kind| word.starts_with(kind)));
    words.next().filter(|_| !line.starts_with('#'))?;
    words.next().filter(|key| key.is_ascii())
}

/// The files of a folder.
fn list(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect()
}

/// What starts by itself and did not come with the system: files of units, and of changes to units. A link to a unit
/// of the system only turns that unit on.
fn units(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in list(folder) {
        let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if real.starts_with("/usr") || real == Path::new("/dev/null") {
            continue;
        }
        if real.is_dir() {
            // Folders like NAME.service.d and NAME.target.wants, which hold no others.
            found.extend(list(&path).into_iter().filter(|path| {
                let real = fs::canonicalize(path).unwrap_or_default();
                real.is_file() && !real.starts_with("/usr")
            }));
        } else {
            found.push(path);
        }
    }
    found
}

/// FNV-1a: tells one text from another, here and in the next version of the system.
fn hash(text: &str) -> String {
    let step = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325, step))
}

/// How many accesses the cells were refused since the start. `cell` reads the same numbers.
fn refusals() -> u64 {
    let counted = |folder: PathBuf| {
        let stats = fs::read_to_string(folder.join("stats")).unwrap_or_default();
        let field = |name: &str| stats.lines().find_map(|line| line.strip_prefix(name)?.trim().parse::<u64>().ok());
        field("entries:").unwrap_or_default() + field("overrun:").unwrap_or_default()
    };
    list(Path::new(REFUSED)).into_iter().map(counted).sum()
}

/// A version that used up its attempts, if this one runs in its place. Only a start can change the answer, and looking
/// mounts the boot partition, so it is asked once.
fn came_back() -> Option<String> {
    let release = fs::read_to_string("/etc/os-release").ok()?;
    let names = list(Path::new(ENTRIES)).into_iter();
    let names: Vec<_> = names.filter_map(|path| Some(path.file_name()?.to_str()?.to_owned())).collect();
    Entries::of(&names, version(&release)?).came_back
}

/// The version of the system, from the text of `/etc/os-release`.
pub fn version(release: &str) -> Option<&str> {
    release.lines().find_map(|line| line.strip_prefix("IMAGE_VERSION=")).map(|version| version.trim_matches('"'))
}

/// What the names of the kernel images say. The boot loader keeps the attempts of a version in its name:
/// `baluarte_VERSION+LEFT-DONE.efi`. A version that proved itself has no counter.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Entries {
    /// Whether the version that runs has not proved itself yet.
    pub on_trial: bool,
    /// A version that the next start tries.
    pub waiting: Option<String>,
    /// A version that used up its three attempts. `baluarte rollback` also leaves a version without any, but only one
    /// of them counts as done: whoever goes back on purpose needs no signal.
    pub came_back: Option<String>,
}

impl Entries {
    pub fn read(running: &str) -> io::Result<Self> {
        let mut names = Vec::new();
        for entry in fs::read_dir(ENTRIES)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        Ok(Self::of(&names, running))
    }

    fn of(names: &[String], running: &str) -> Self {
        let mut entries = Self::default();
        for name in names {
            let Some(name) = name.strip_prefix("baluarte_").and_then(|name| name.strip_suffix(".efi")) else {
                continue;
            };
            let Some((version, counter)) = name.rsplit_once('+') else { continue };
            let (left, done) = counter.split_once('-').unwrap_or((counter, "0"));
            match (left.parse::<u32>(), done.parse::<u32>()) {
                _ if version == running => entries.on_trial = true,
                (Ok(0), Ok(3..)) => entries.came_back = Some(version.to_owned()),
                (Ok(1..), _) => entries.waiting = Some(version.to_owned()),
                _ => {}
            }
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_found_among_its_options_and_never_anything_else() {
        assert_eq!(key("ssh-ed25519 AAAAC3Nz ana@home"), Some("AAAAC3Nz"));
        assert_eq!(key("from=\"192.0.2.1\",no-pty ecdsa-sha2-nistp256 AAAAE2Vj"), Some("AAAAE2Vj"));
        assert_eq!(key("sk-ssh-ed25519@openssh.com AAAAGnNr"), Some("AAAAGnNr"));
        // Somebody may make authorized_keys a link to a file with secrets, which must not reach the journal.
        for line in ["# ssh-ed25519 AAAAC3Nz", "", "root:$y$j9T$secret:20000::::::", "ssh-ed25519"] {
            assert_eq!(key(line), None, "{line}");
        }
    }

    #[test]
    fn accounts_and_administrators() {
        let found = accounts("root:x:0:0::/root:/usr/bin/bash\nbroken\nana:x:1000:1000:Ana:/home/ana:/bin/bash\n");
        let names: Vec<_> = found.iter().map(|account| (account.name.as_str(), account.user)).collect();
        assert_eq!(names, [("root", 0), ("ana", 1000)]);
        assert_eq!(administrators("root:x:0:\nwheel:x:998:ana,rui\n"), ["ana", "rui"]);
        assert!(administrators("wheel:x:998:\n").is_empty());
    }

    #[test]
    fn a_name_that_nobody_knows_is_not_told() {
        assert!(tell("something", "else").unwrap_err().to_string().contains("ssh-key-added"));
    }

    #[test]
    fn the_names_of_the_kernels_say_how_an_update_went() {
        let read = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
            Entries::of(&names, "2")
        };
        assert_eq!(read(&["baluarte_1.efi", "baluarte_2.efi"]), Entries::default());
        assert_eq!(read(&["baluarte_1.efi", "baluarte_2+0-3.efi"]), Entries { on_trial: true, ..Entries::default() });
        let waiting = Entries { waiting: Some("3".into()), ..Entries::default() };
        assert_eq!(read(&["baluarte_2.efi", "baluarte_3+3-0.efi"]), waiting);
        let came_back = Entries { came_back: Some("3".into()), ..Entries::default() };
        assert_eq!(read(&["baluarte_2.efi", "baluarte_3+0-3.efi"]), came_back);
        assert_eq!(read(&["baluarte_2.efi", "baluarte_3+0-1.efi"]), Entries::default());
    }

    #[test]
    fn the_same_text_has_the_same_hash_in_every_version() {
        assert_eq!(hash("a"), "af63dc4c8601ec8c");
    }
}
