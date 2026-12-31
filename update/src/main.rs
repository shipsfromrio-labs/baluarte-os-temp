//! Looks for a newer version of the system, downloads it and checks it. It writes nowhere but in its own folder, and
//! `baluarte update` hands that folder to systemd-sysupdate once the check has passed.
//!
//! A release is a list, its signature and the files that the list names. The list is what `sha256sum --check` reads,
//! and lines of comment at its top say what it is a list of:
//!
//! ```text
//! # product: baluarte-machine
//! # version: 2026.12.24
//! # signed: 2026-12-30
//! # expires: 2027-03-30
//! <64 hexadecimal digits>  baluarte_2026.12.24.efi
//! ```
//!
//! The signature covers all of it, so whoever can change what we download can still not give us the files of another
//! product, an older version, or the same list for ever: a list ends, and then the machine says so. Those are the
//! rollback and the freeze of <https://theupdateframework.io/docs/security/>.
//!
//! There are three steps, each a process of its own: `look` gets the list, `fetch` gets the files, and `check` goes
//! over everything again without a network, so that nothing that spoke to a server has the last word.

#![forbid(unsafe_code)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread::sleep;
use std::time::Duration;

/// Only the edition for machines has this program. The files of the other edition have the same names.
const PRODUCT: &str = "baluarte-machine";
/// Who may sign, in the format of ALLOWED SIGNERS in ssh-keygen(1).
const SIGNERS: &str = "/usr/lib/baluarte/release.pub";
const SIGNER: &str = "baluarte";
/// What we say of a file or a list that somebody changed. Unlike a network that is down, this is worth a warning, so the
/// program ends with a code of its own.
const NOT_THE_FILE: &str = "is not the file that was signed";
const NOT_SIGNED: &str = "The list of versions is not signed by a key that this machine trusts";
const CHANGED: u8 = 3;

/// What the signature is for. One that the same key made for something else does not count.
const PURPOSE: &str = "baluarte-release";
const LIST: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.sig";
/// A list has ten lines, and a slot has 1 GiB: no server gets to fill the disk.
const MOST_LIST: u64 = 64 << 10;
const MOST_FILE: u64 = 1 << 30;

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, PartialEq, Eq)]
struct List<'a> {
    product: &'a str,
    version: &'a str,
    signed: &'a str,
    expires: &'a str,
    /// Hash and name.
    files: Vec<(&'a str, &'a str)>,
}

fn main() -> ExitCode {
    let step = std::env::args().nth(1).unwrap_or_default();
    let done = match step.as_str() {
        "look" => look(),
        "fetch" => fetch(),
        "check" => check(),
        _ => Err("This program is a part of `baluarte update`".into()),
    };
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}.");
            if error == NOT_SIGNED || error.ends_with(NOT_THE_FILE) {
                return ExitCode::from(CHANGED);
            }
            ExitCode::FAILURE
        }
    }
}

/// Gets the newest list and keeps it, if it is one to trust.
fn look() -> Result<String> {
    let (folder, address, channel) = (folder()?, setting("ADDRESS")?, setting("CHANNEL")?);
    let (new, new_signature) = (folder.join("new"), folder.join("new.sig"));
    for (name, file) in [(LIST, &new), (SIGNATURE, &new_signature)] {
        remove(file)?;
        curl(&format!("{address}/{channel}/{name}"), file, MOST_LIST)
            .map_err(|_| format!("The list of versions did not come from {address}"))?;
    }
    let bytes = read(&new)?;
    let list = trusted(&bytes, &new_signature)?;
    // Nobody but us wrote this one, and only after the same questions.
    let kept = fs::read(folder.join(LIST)).unwrap_or_default();
    let seen = parse(&kept).map(|list| list.signed).unwrap_or_default();
    let (current, today) = (current()?, today()?);
    let newer = judge(&list, &current, &today, seen)?;
    rename(&new_signature, &folder.join(SIGNATURE))?;
    rename(&new, &folder.join(LIST))?;
    Ok(if newer {
        format!("Version {} is there. This machine runs {current}.", list.version)
    } else {
        format!("This machine runs {current}, and there is nothing newer.")
    })
}

/// Gets the files of the version that the kept list names, and goes on where an earlier try was cut.
fn fetch() -> Result<String> {
    let (folder, address) = (folder()?, setting("ADDRESS")?);
    let bytes = read(&folder.join(LIST))?;
    let list = wanted(&bytes, &folder)?;
    let parts = parts(&list)?;
    // What an earlier version left.
    for name in names(&folder)? {
        let whole = name.strip_suffix(".part").unwrap_or(&name);
        if ![LIST, SIGNATURE].contains(&whole) && !parts.iter().any(|(_, part)| *part == whole) {
            remove(&folder.join(&name))?;
        }
    }
    for (hash, name) in parts {
        let file = folder.join(name);
        if file.exists() && hash_of(&file)? == hash {
            continue;
        }
        remove(&file)?;
        let part = folder.join(format!("{name}.part"));
        let url = format!("{address}/v{}/{name}", list.version);
        loop {
            let resumed = part.exists();
            complete(&url, &part)?;
            if hash_of(&part)? == hash {
                break;
            }
            remove(&part)?;
            // The first half may have come from another file. A whole one that is wrong stays wrong.
            if !resumed {
                return Err(format!("{name} {NOT_THE_FILE}"));
            }
        }
        rename(&part, &file)?;
    }
    Ok(format!("Version {} is downloaded.", list.version))
}

/// Says whether the folder holds one newer version, complete and signed, and nothing else.
fn check() -> Result<String> {
    let folder = folder()?;
    let bytes = read(&folder.join(LIST))?;
    let list = wanted(&bytes, &folder)?;
    let parts = parts(&list)?;
    // systemd-sysupdate takes the newest version that it finds, so a file that nobody signed must not lie beside them.
    for name in names(&folder)? {
        if ![LIST, SIGNATURE].contains(&name.as_str()) && !parts.iter().any(|(_, part)| *part == name) {
            return Err(format!("{name:?} does not belong to version {}", list.version));
        }
    }
    for (hash, name) in parts {
        let file = folder.join(name);
        let regular = fs::symlink_metadata(&file).is_ok_and(|file| file.is_file());
        if !regular || hash_of(&file)? != hash {
            return Err(format!("{name} {NOT_THE_FILE}"));
        }
    }
    Ok(format!("Version {} is complete, and the signature is right.", list.version))
}

/// The kept list, if it is still to be trusted and names a newer version.
fn wanted<'a>(bytes: &'a [u8], folder: &Path) -> Result<List<'a>> {
    let list = trusted(bytes, &folder.join(SIGNATURE))?;
    let current = current()?;
    if !judge(&list, &current, &today()?, "")? {
        return Err(format!("Version {} is not newer than {current}, which runs", list.version));
    }
    Ok(list)
}

/// Reads a list only after its signature has been checked, on the same bytes.
fn trusted<'a>(bytes: &'a [u8], signature: &Path) -> Result<List<'a>> {
    let signers = fs::read_to_string(SIGNERS).unwrap_or_default();
    if !signers.lines().any(|line| !line.trim().is_empty() && !line.starts_with('#')) {
        return Err(format!("This build trusts nobody's releases: {SIGNERS} names no key"));
    }
    let mut program = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-f", SIGNERS, "-I", SIGNER, "-n", PURPOSE, "-s"])
        .arg(signature)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("ssh-keygen did not start: {error}"))?;
    // It may end before it has read everything. Its exit code is what counts.
    if let Some(mut input) = program.stdin.take() {
        let _ = input.write_all(bytes);
    }
    if !program.wait().is_ok_and(|status| status.success()) {
        return Err(NOT_SIGNED.into());
    }
    parse(bytes)
}

fn parse<'a>(bytes: &'a [u8]) -> Result<List<'a>> {
    let text = std::str::from_utf8(bytes).map_err(|_| "The list of versions is not text")?;
    let (mut product, mut version, mut signed, mut expires) = (None, None, None, None);
    let mut files = Vec::new();
    for line in text.lines() {
        if let Some(comment) = line.strip_prefix("# ") {
            let (key, value) = comment.split_once(": ").unwrap_or((comment, ""));
            let place = match key {
                "product" => &mut product,
                "version" => &mut version,
                "signed" => &mut signed,
                "expires" => &mut expires,
                _ => continue,
            };
            if place.replace(value).is_some() {
                return Err(format!("The list of versions says {key} twice"));
            }
        } else {
            files.push(entry(line).ok_or("The list of versions has a line that is not a file")?);
        }
    }
    let field = |value: Option<&'a str>, good: fn(&str) -> bool, key: &str| {
        value.filter(|value| good(value)).ok_or(format!("The list of versions has no valid {key}"))
    };
    Ok(List {
        product: field(product, plain, "product")?,
        version: field(version, |version| numbers(version).is_some(), "version")?,
        signed: field(signed, date, "signed")?,
        expires: field(expires, date, "expires")?,
        files,
    })
}

/// Hash and name, from a line of sha256sum. The second space is a star where the file was read as binary.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (hash, name) = line.split_at_checked(64)?;
    let name = name.strip_prefix("  ").or_else(|| name.strip_prefix(" *"))?;
    let hex = hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    (hex && plain(name)).then_some((hash, name))
}

/// A name that is the same in a folder, in an address and on a screen.
fn plain(name: &str) -> bool {
    let good = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-');
    !name.is_empty() && !name.starts_with(['.', '-']) && name.bytes().all(good)
}

fn date(text: &str) -> bool {
    let shape = |(at, byte): (usize, u8)| if matches!(at, 4 | 7) { byte == b'-' } else { byte.is_ascii_digit() };
    text.len() == 10 && text.bytes().enumerate().all(shape)
}

/// Versions are numbers with dots between them, and systemd puts such versions in the same order as this does.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let number = |part: &str| -> Option<u32> {
        // A number may start with a plus sign for Rust, and not for systemd.
        if part.starts_with('+') { None } else { part.parse().ok() }
    };
    version.split('.').map(number).collect()
}

/// Whether a list that is signed names something newer than what runs. Dates of this form are in order as text.
fn judge(list: &List, current: &str, today: &str, seen: &str) -> Result<bool> {
    let &List { product, version, signed, expires, .. } = list;
    if product != PRODUCT {
        return Err(format!("The list is for {product}, and this machine is {PRODUCT}"));
    }
    if signed > today {
        return Err(format!("The list was signed on {signed}, and the clock of this machine says {today}"));
    }
    if expires < today {
        return Err(format!(
            "The list ended on {expires}, and nobody has signed a new one. Somebody may be keeping newer versions \
             from this machine"
        ));
    }
    if signed < seen {
        return Err(format!("The list is of {signed}, and this machine has seen the one of {seen}"));
    }
    let own = numbers(current).ok_or(format!("This machine runs {current:?}, which is not a version"))?;
    Ok(numbers(version).is_some_and(|version| version > own))
}

/// Hash and name of the three files that systemd-sysupdate wants for a version. A release has more, for people.
fn parts<'a>(list: &List<'a>) -> Result<Vec<(&'a str, &'a str)>> {
    let start = format!("baluarte_{}", list.version);
    let one = |ending: &str| {
        let fits = |name: &str| {
            let middle = name.strip_prefix(start.as_str()).and_then(|rest| rest.strip_suffix(ending));
            middle.is_some_and(|middle| if ending == ".efi" { middle.is_empty() } else { middle.starts_with('_') })
        };
        let mut found = list.files.iter().filter(|(_, name)| fits(name));
        match (found.next(), found.next()) {
            (Some(file), None) => Ok(*file),
            _ => Err(format!("The list does not name one {ending} of version {}", list.version)),
        }
    };
    [".root.raw", ".verity.raw", ".efi"].into_iter().map(one).collect()
}

/// Downloads until the file is whole. A connection that breaks costs nothing as long as each one brings something.
fn complete(url: &str, part: &Path) -> Result<()> {
    let size = || fs::metadata(part).map_or(0, |file| file.len());
    let mut idle = 0;
    loop {
        let before = size();
        let Err(code) = curl(url, part, MOST_FILE) else { return Ok(()) };
        if size() > before {
            idle = 0;
            continue;
        }
        idle += 1;
        if idle == 3 {
            return Err(format!("{url} did not come. The next try goes on from here"));
        }
        // 33: this server cannot start in the middle of a file.
        if code == Some(33) {
            remove(part)?;
        }
        sleep(Duration::from_secs(5));
    }
}

/// Downloads what `file` does not have yet. The error is the exit code of curl, which says the reason where our own
/// errors go.
fn curl(url: &str, file: &Path, most: u64) -> std::result::Result<(), Option<i32>> {
    let status = Command::new("curl")
        // First, or it reads a file with settings.
        .arg("--disable")
        .args(["--silent", "--show-error", "--fail", "--location", "--proto", "=https,http", "--proto-redir", "=https"])
        .args(["--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60"])
        .args(["--max-filesize", &most.to_string(), "--continue-at", "-", "--output"])
        .arg(file)
        .args(["--url", url])
        .stdin(Stdio::null())
        .status();
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(status.code()),
        Err(error) => {
            eprintln!("curl did not start: {error}");
            Err(None)
        }
    }
}

fn hash_of(file: &Path) -> Result<String> {
    let input = File::open(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let text = output(Command::new("sha256sum").stdin(input))?;
    let hash = text.split(' ').next().filter(|hash| hash.len() == 64);
    Ok(hash.ok_or("sha256sum gave no hash")?.to_owned())
}

fn today() -> Result<String> {
    let text = output(Command::new("date").args(["--utc", "+%F"]))?;
    let today = Some(text.trim()).filter(|today| date(today));
    Ok(today.ok_or("The clock gives no date")?.to_owned())
}

fn output(command: &mut Command) -> Result<String> {
    let output = command.output().map_err(|error| format!("{command:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!("{command:?} ended with {}", output.status));
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

/// The version of the system that runs.
fn current() -> Result<String> {
    let text = fs::read_to_string("/usr/lib/os-release").map_err(|error| format!("/usr/lib/os-release: {error}"))?;
    let version = text.lines().find_map(|line| line.strip_prefix("IMAGE_VERSION="));
    Ok(version.ok_or("/usr/lib/os-release has no IMAGE_VERSION")?.trim_matches('"').to_owned())
}

/// The folder that systemd made for us.
fn folder() -> Result<PathBuf> {
    Ok(setting("STATE_DIRECTORY")?.into())
}

fn setting(name: &str) -> Result<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty()).ok_or(format!("{name} is not set"))
}

fn names(folder: &Path) -> Result<Vec<String>> {
    let entries = fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    entries
        .map(|entry| {
            let name = entry.map_err(|error| error.to_string())?.file_name();
            name.into_string().map_err(|name| format!("{name:?} is not a name of ours"))
        })
        .collect()
}

fn read(file: &Path) -> Result<Vec<u8>> {
    fs::read(file).map_err(|error| format!("{}: {error}", file.display()))
}

fn remove(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {error}", file.display())),
        _ => Ok(()),
    }
}

fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).map_err(|error| format!("{}: {error}", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn text() -> String {
        format!(
            "# product: baluarte-machine\n# version: 2026.12.30\n# signed: 2026-12-30\n# expires: 2027-03-30\n\
             {HASH}  baluarte-machine_2026.12.30.raw.zst\n{HASH}  baluarte_2026.12.30.efi\n\
             {HASH} *baluarte_2026.12.30_1-2.root.raw\n{HASH}  baluarte_2026.12.30_3-4.verity.raw\n"
        )
    }

    fn verdict(text: &str, current: &str, today: &str, seen: &str) -> Result<bool> {
        judge(&parse(text.as_bytes())?, current, today, seen)
    }

    #[test]
    fn reads_a_list() {
        let text = text();
        let list = parse(text.as_bytes()).unwrap();
        assert_eq!((list.product, list.version), ("baluarte-machine", "2026.12.30"));
        assert_eq!((list.signed, list.expires, list.files.len()), ("2026-12-30", "2027-03-30", 4));
        let names: Vec<_> = parts(&list).unwrap().into_iter().map(|(_, name)| name).collect();
        let of_a_version =
            ["baluarte_2026.12.30_1-2.root.raw", "baluarte_2026.12.30_3-4.verity.raw", "baluarte_2026.12.30.efi"];
        assert_eq!(names, of_a_version);
    }

    #[test]
    fn refuses_a_list_that_is_not_plain() {
        for (old, new) in [
            ("# product: baluarte-machine\n", ""),
            ("# version: 2026.12.30\n", "# version: 2026.12.30\n# version: 2026.12.31\n"),
            ("version: 2026.12.30", "version: 2026.12.30-rc1"),
            ("version: 2026.12.30", "version: 2026..30"),
            ("version: 2026.12.30", "version: +2026.12.30"),
            ("expires: 2027-03-30", "expires: never"),
            ("  baluarte_2026.12.30.efi", "  ../baluarte_2026.12.30.efi"),
            ("  baluarte_2026.12.30.efi", "  -o"),
            ("  baluarte_2026.12.30.efi", " baluarte_2026.12.30.efi"),
            ("  baluarte_2026.12.30.efi", "  baluarte 2026"),
            (HASH, "e3b0"),
        ] {
            let spoiled = text().replacen(old, new, 1);
            assert_ne!(spoiled, text());
            assert!(parse(spoiled.as_bytes()).is_err(), "{old:?} became {new:?}");
        }
        assert!(parse(b"\xff").is_err());
    }

    #[test]
    fn only_a_newer_version_is_wanted() {
        for (current, newer) in [
            ("2026.12.24", true),
            ("2026.12.29.9", true),
            ("2026.2.28", true),
            ("2026.12.30", false),
            ("2026.12.30.1", false),
            ("2027.1.1", false),
        ] {
            assert_eq!(verdict(&text(), current, "2026-12-31", ""), Ok(newer), "{current}");
        }
        assert!(verdict(&text(), "", "2026-12-31", "").is_err());
    }

    #[test]
    fn dates_and_product_count() {
        let good = |today: &str, seen: &str| verdict(&text(), "2026.12.24", today, seen).is_ok();
        assert!(good("2026-12-30", "2026-12-30") && good("2027-03-30", ""));
        assert!(!good("2026-12-29", ""), "before it was signed");
        assert!(!good("2027-03-31", ""), "after it ended");
        assert!(!good("2026-12-31", "2026-12-31"), "after a newer one was seen");
        let other = text().replace("baluarte-machine\n", "baluarte-guest\n");
        assert!(verdict(&other, "2026.12.24", "2026-12-31", "").is_err());
    }

    #[test]
    fn a_version_has_each_part_once() {
        for (old, new) in [
            (".verity.raw", ".verity"),
            ("baluarte_2026.12.30.efi", "baluarte_2026.12.3.efi"),
            ("baluarte-machine_2026.12.30.raw.zst", "baluarte_2026.12.30_5-6.root.raw"),
        ] {
            let spoiled = text().replacen(old, new, 1);
            assert!(parts(&parse(spoiled.as_bytes()).unwrap()).is_err(), "{old:?} became {new:?}");
        }
    }
}
