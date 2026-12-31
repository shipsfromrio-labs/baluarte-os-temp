//! What somebody answered about this machine, and what is wrong with it. Everything here comes from outside: a cloud,
//! the host of a virtual machine, a file that the installer wrote or a person at the keyboard.

use std::fs;
use std::path::Path;

/// Who gets the machine when there is a key or a password for it, and nobody said what the user is called.
const NOBODY_SAID: &str = "baluarte";
const LONGEST: u64 = 64 * 1024;
/// The people of a machine have these numbers. Below are its services, and above are the users of containers.
const PEOPLE: std::ops::RangeInclusive<u32> = 1000..=60000;

#[derive(Debug, Default, PartialEq)]
pub struct Answers {
    pub user: Option<User>,
    pub hostname: Option<String>,
    pub keymap: Option<String>,
    pub timezone: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct User {
    pub name: String,
    pub password: Option<Password>,
    pub keys: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum Password {
    Hash(String),
    Typed(String),
}

impl Answers {
    /// Reads the answers from the first of `folders` that has each of them. Also returns what was wrong: an answer that
    /// makes no sense is left out, and the others count. `cloud` can hold a key and a name that systemd found where
    /// that cloud keeps them, and they count when nobody gave an answer of ours.
    pub fn read(folders: &[&Path], cloud: &Path) -> (Self, Vec<String>) {
        let mut wrong = Vec::new();
        let mut answer = |name: &str, check: fn(&str) -> Result<(), String>| {
            let text = folders.iter().find_map(|folder| text(&folder.join(name), &mut wrong))?;
            check(&text).map_err(|error| wrong.push(format!("{name}: {error}"))).ok()?;
            Some(text)
        };
        let user = answer("baluarte.user", name);
        let hash = answer("baluarte.password-hash", hash);
        let own_keys = answer("baluarte.ssh-keys", |_| Ok(()));
        let hostname = answer("baluarte.hostname", hostname);
        let keymap = answer("baluarte.keymap", keymap);
        let timezone = answer("baluarte.timezone", timezone);

        let keys = own_keys.or_else(|| text(&cloud.join("ssh.authorized_keys.root"), &mut wrong)).unwrap_or_default();
        let keys = good_keys(&keys, &mut wrong);
        // Clouds give a long name, with the part of the network in it.
        let hostname = hostname.or_else(|| {
            let long = text(&cloud.join("firstboot.hostname"), &mut wrong)?;
            let short = long.split('.').next()?.to_owned();
            self::hostname(&short).map_err(|error| wrong.push(format!("the name from the cloud: {error}"))).ok()?;
            Some(short)
        });
        // A name that makes no sense was still an answer. Nobody gets in under another one.
        let refused = wrong.iter().any(|line| line.starts_with("baluarte.user:"));
        let user = if refused || (hash.is_none() && keys.is_empty()) {
            None
        } else {
            let name = user.unwrap_or_else(|| NOBODY_SAID.to_owned());
            Some(User { name, password: hash.map(Password::Hash), keys })
        };
        (Self { user, hostname, keymap, timezone }, wrong)
    }
}

/// What the file says, without the space around it. An empty file is no answer.
fn text(path: &Path, wrong: &mut Vec<String>) -> Option<String> {
    let size = fs::metadata(path).ok()?.len();
    let read =
        if size > LONGEST { Err("it is too long".to_owned()) } else { fs::read(path).map_err(|e| e.to_string()) };
    let text = read.and_then(|bytes| String::from_utf8(bytes).map_err(|_| "it is not text".to_owned()));
    match text {
        Ok(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Err(error) => {
            wrong.push(format!("{}: {error}", path.file_name()?.display()));
            None
        }
    }
}

/// The names that useradd and every other program agree on.
pub fn name(name: &str) -> Result<(), String> {
    let first = name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
    let rest = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if first && rest && name.len() <= 31 {
        Ok(())
    } else {
        Err("a user name starts with a lower-case letter and has up to 31 of a-z, 0-9, _ and -".to_owned())
    }
}

/// Whether `name` belongs to the system, by the contents of /etc/passwd or /etc/group.
pub fn reserved(name: &str, list: &str) -> bool {
    list.lines().any(|line| {
        let mut fields = line.split(':');
        fields.next() == Some(name)
            && !fields.nth(1).and_then(|id| id.parse::<u32>().ok()).is_some_and(|id| PEOPLE.contains(&id))
    })
}

/// The numbers of the user and the group of `name`, by the contents of /etc/passwd.
pub fn numbers(name: &str, passwd: &str) -> Option<(u32, u32)> {
    let line = passwd.lines().find(|line| line.split(':').next() == Some(name))?;
    let mut fields = line.split(':').skip(2);
    Some((fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
}

/// Only the kinds that take real work to guess: yescrypt, scrypt, bcrypt and the two of SHA-2. This keeps out an empty
/// password, which would let everybody in, and a password that somebody forgot to hash.
fn hash(hash: &str) -> Result<(), String> {
    let kind = ["$y$", "$gy$", "$7$", "$2a$", "$2b$", "$2y$", "$5$", "$6$"].iter().any(|kind| hash.starts_with(kind));
    let clean = hash.chars().all(|c| c.is_ascii_alphanumeric() || "./$,=".contains(c));
    if kind && clean && (40..=256).contains(&hash.len()) {
        Ok(())
    } else {
        Err("it is not a hash as in /etc/shadow, of yescrypt, scrypt, bcrypt or SHA-2".to_owned())
    }
}

pub fn password(password: &str) -> Result<(), String> {
    if password.chars().count() < 8 {
        Err("a password has at least 8 characters".to_owned())
    } else if password.len() > 256 || password.chars().any(char::is_control) {
        Err("a password has at most 256 bytes, and nothing that cannot be typed again".to_owned())
    } else {
        Ok(())
    }
}

fn hostname(name: &str) -> Result<(), String> {
    let good = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if name.len() <= 64 && name.split('.').all(good) {
        Ok(())
    } else {
        Err("a machine name has up to 64 letters, digits, dots and hyphens".to_owned())
    }
}

/// Only its form. Whether the system has such a keyboard or zone is for whoever looks into its files.
fn keymap(name: &str) -> Result<(), String> {
    let clean = name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+".contains(c));
    if clean && !name.starts_with('.') && name.len() <= 64 {
        Ok(())
    } else {
        Err("not the name of a keymap".to_owned())
    }
}

fn timezone(name: &str) -> Result<(), String> {
    let part = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphanumeric())
            && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_+".contains(c))
    };
    if name.len() <= 64 && name.split('/').all(part) { Ok(()) } else { Err("not the name of a time zone".to_owned()) }
}

/// The lines of `text` that are keys. Comments are left out, and so is every line that is wrong.
pub fn good_keys(text: &str, wrong: &mut Vec<String>) -> Vec<String> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let mut keys = Vec::new();
    for (number, line) in lines.enumerate() {
        match key(line) {
            Ok(()) => keys.push(line.to_owned()),
            Err(error) => wrong.push(format!("SSH key {}: {error}", number + 1)),
        }
    }
    keys
}

/// Checks one line of authorized_keys without options: a kind, the key itself and a comment. The key says its own kind
/// and its lengths, so one that was cut off on the way does not pass.
fn key(line: &str) -> Result<(), String> {
    if line.chars().any(char::is_control) {
        return Err("it has a character that no key has".to_owned());
    }
    let mut words = line.split_ascii_whitespace();
    let (kind, body) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let known = ["ssh-", "ecdsa-sha2-", "sk-ssh-", "sk-ecdsa-sha2-"].iter().any(|start| kind.starts_with(start));
    if !known || kind == "ssh-dss" || kind.contains("-cert-") {
        return Err("it does not start with the kind of a key, like ssh-ed25519".to_owned());
    }
    let parts = base64(body).and_then(|bytes| parts(&bytes)).ok_or("it is not whole")?;
    if parts.len() < 2 || parts[0] != kind.as_bytes() {
        return Err("it is not whole".to_owned());
    }
    // The last part of an RSA key is as long as the key, after a zero. sshd refuses less: see RequiredRSASize.
    if kind == "ssh-rsa" && parts.last().is_none_or(|n| n.iter().skip_while(|byte| **byte == 0).count() < 256) {
        return Err("an RSA key needs 2048 bits".to_owned());
    }
    Ok(())
}

/// The parts of a key, each after its length in four bytes.
fn parts(mut bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut parts = Vec::new();
    while !bytes.is_empty() {
        let (length, rest) = bytes.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at_checked(u32::from_be_bytes(*length) as usize)?;
        parts.push(part.to_vec());
        bytes = rest;
    }
    Some(parts)
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim_end_matches('=');
    if !text.len().is_multiple_of(4) || text.len() - digits.len() > 2 {
        return None;
    }
    let (mut bytes, mut bits, mut held) = (Vec::new(), 0u32, 0);
    for digit in digits.bytes() {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f me@home";
    const HASH: &str = "$6$saltsalt$0123456789012345678901234567890123456789";

    /// Answers from a folder of its own, which holds `files`, and from a cloud that says `cloud`.
    fn read(test: &str, files: &[(&str, &str)], cloud: &[(&str, &str)]) -> (Answers, Vec<String>) {
        let folder = std::env::temp_dir().join(format!("setup-{}-{test}", std::process::id()));
        for (place, files) in [("own", files), ("cloud", cloud)] {
            fs::create_dir_all(folder.join(place)).unwrap();
            for (name, text) in files {
                fs::write(folder.join(place).join(name), text).unwrap();
            }
        }
        let (own, cloud) = (folder.join("own"), folder.join("cloud"));
        let result = Answers::read(&[&own, &cloud], &cloud);
        fs::remove_dir_all(folder).unwrap();
        result
    }

    #[test]
    fn nobody_gets_in_without_a_key_or_a_password() {
        assert_eq!(read("none", &[], &[]), (Answers::default(), vec![]));
        assert_eq!(read("name", &[("baluarte.user", "ana")], &[]).0.user, None);
        let (answers, wrong) = read("empty", &[("baluarte.user", "ana"), ("baluarte.password-hash", "ana::")], &[]);
        assert_eq!((answers.user, wrong.len()), (None, 1));
    }

    #[test]
    fn a_wrong_name_does_not_become_another_one() {
        for name in ["Ana", "ana maria", "ana:0:0", "-ana", "../ana", "4na", &"a".repeat(32)] {
            let (answers, wrong) = read("wrong", &[("baluarte.user", name), ("baluarte.ssh-keys", KEY)], &[]);
            assert_eq!((answers.user, wrong.len()), (None, 1), "{name}");
        }
    }

    #[test]
    fn the_first_folder_counts_and_the_cloud_fills_the_rest() {
        let cloud =
            [("ssh.authorized_keys.root", KEY), ("firstboot.hostname", "web-1.internal"), ("baluarte.user", "bia")];
        let (answers, wrong) = read("cloud", &[], &cloud);
        let user = User { name: "bia".to_owned(), password: None, keys: vec![KEY.to_owned()] };
        assert_eq!((answers.user, answers.hostname.as_deref(), wrong), (Some(user), Some("web-1"), vec![]));

        let own = [("baluarte.user", "ana\n"), ("baluarte.password-hash", HASH), ("baluarte.hostname", "desk")];
        let (answers, _) = read("both", &own, &cloud);
        assert_eq!(answers.hostname.as_deref(), Some("desk"));
        let user = answers.user.unwrap();
        assert_eq!((user.name.as_str(), user.password), ("ana", Some(Password::Hash(HASH.to_owned()))));
        assert_eq!(read("unnamed", &[], &cloud[..1]).0.user.unwrap().name, NOBODY_SAID);
    }

    #[test]
    fn a_key_is_whole_and_comes_without_options() {
        assert_eq!(key(KEY), Ok(()));
        assert!(key("ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAA8HJAQ==").unwrap_err().contains("2048"));
        for line in [
            "AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f",
            "ssh-ed25519",
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhsc",
            "ssh-ed448 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f",
            "command=\"id\" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
        ] {
            assert!(key(line).is_err(), "{line}");
        }
        let mut wrong = Vec::new();
        assert_eq!(good_keys(&format!("# mine\n\n{KEY}\r\nssh-ed25519 AAAA\n"), &mut wrong), [KEY]);
        assert_eq!(wrong.len(), 1);
    }

    #[test]
    fn answers_cannot_leave_their_file() {
        assert!(timezone("America/Sao_Paulo").is_ok() && timezone("Etc/GMT+3").is_ok());
        assert!(timezone("../../etc/shadow").is_err() && timezone("/etc/shadow").is_err() && timezone("a//b").is_err());
        assert!(keymap("br-abnt2").is_ok() && keymap("us\nFONT=x").is_err() && keymap("../x").is_err());
        assert!(hostname("desk.example.org").is_ok());
        assert!(hostname("a b").is_err() && hostname("-a").is_err() && hostname("a..b").is_err());
        assert!(hash("$1$salt$0123456789012345678901234567890123456789").is_err() && hash("hunter22").is_err());
        assert!(hash(&format!("{HASH}:0:0")).is_err());
    }

    #[test]
    fn the_names_of_the_system_are_taken() {
        let list = "root:x:0:0::/root:/bin/bash\nana:x:1000:1000::/home/ana:/bin/bash\nnobody:x:65534:65534::/:/\n";
        assert!(reserved("root", list) && reserved("nobody", list));
        assert!(!reserved("ana", list) && !reserved("bia", list));
        assert_eq!(numbers("ana", list), Some((1000, 1000)));
        assert_eq!(numbers("an", list), None);
    }
}
