//! What a box that came from a registry says about itself: `pull` wrote it down when it made the box.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

const IMAGE: &str = "/run/box/image";
/// What a person set for this box, as NAME=VALUE with a zero byte after each. It can be a password: only root reads it.
const VARIABLES: &str = "/run/box/variables";
/// What a person wants in the place of what the image says about its program: the user, the folder, whether the words
/// are its `arguments` or another `program`, and the words, with a zero byte after each. An empty field changes nothing.
const START: &str = "/run/box/start";
/// How many words of the command of the image stay when it gets other arguments.
const ENTRY: &str = "/run/box/entry";

pub struct Image {
    pub user: String,
    pub folder: PathBuf,
    pub environment: Vec<(OsString, OsString)>,
    pub command: Vec<OsString>,
}

/// Somebody in the box.
#[derive(Debug, PartialEq, Eq)]
pub struct User {
    pub id: u32,
    pub group: u32,
    pub home: String,
}

/// `None` for a box that came from somewhere else.
pub fn read() -> Option<Image> {
    let mut image = parse(&fs::read(IMAGE).ok()?)?;
    if let Ok(start) = fs::read(START) {
        let entry = fs::read_to_string(ENTRY).ok().and_then(|text| text.trim().parse().ok());
        change(&mut image, &start, entry.unwrap_or(0));
    }
    Some(image)
}

fn change(image: &mut Image, start: &[u8], entry: usize) {
    let mut fields = start.strip_suffix(b"\0").unwrap_or(start).split(|byte| *byte == 0).map(OsStr::from_bytes);
    let mut next = || fields.next().filter(|field| !field.is_empty());
    let (user, folder, kind) = (next(), next(), next());
    if let Some(user) = user {
        image.user = user.to_string_lossy().into_owned();
    }
    if let Some(folder) = folder {
        image.folder = folder.into();
    }
    if let Some(kind) = kind {
        image.command.truncate(if kind == "arguments" { entry } else { 0 });
        image.command.extend(fields.map(OsStr::to_owned));
    }
}

/// What every program of the box finds around it: what the maker of its image chose, and then what a person did.
pub fn environment() -> Vec<(OsString, OsString)> {
    let mut all = read().map(|image| image.environment).unwrap_or_default();
    let own = fs::read(VARIABLES).unwrap_or_default();
    all.extend(own.split(|byte| *byte == 0).map(OsStr::from_bytes).filter_map(variable));
    all
}

fn variable(field: &OsStr) -> Option<(OsString, OsString)> {
    let bytes = field.as_bytes();
    let end = bytes.iter().position(|byte| *byte == b'=')?;
    Some((OsStr::from_bytes(&bytes[..end]).to_owned(), OsStr::from_bytes(&bytes[end + 1..]).to_owned()))
}

/// The user, the folder, how many variables, the variables, and the command, with a zero byte after each.
fn parse(text: &[u8]) -> Option<Image> {
    let mut fields = text.strip_suffix(b"\0")?.split(|byte| *byte == 0).map(OsStr::from_bytes);
    let user = fields.next()?.to_str()?.to_owned();
    let folder = fields.next().filter(|folder| !folder.is_empty()).unwrap_or(OsStr::new("/")).into();
    let count: usize = fields.next()?.to_str()?.parse().ok()?;
    let environment = fields.by_ref().take(count).filter_map(variable).collect();
    Some(Image { user, folder, environment, command: fields.map(OsStr::to_owned).collect() })
}

/// Who `name`, `number`, `name:group` and so on is, from the files of the box.
pub fn user(wanted: &str) -> Option<User> {
    let read = |file: &str| fs::read_to_string(file).unwrap_or_default();
    find(wanted, &read("/etc/passwd"), &read("/etc/group"))
}

fn find(wanted: &str, users: &str, groups: &str) -> Option<User> {
    let (name, group) = wanted.split_once(':').map_or((wanted, None), |(name, group)| (name, Some(group)));
    let name = if name.is_empty() { "0" } else { name };
    // The name is first in both files, and the number third.
    let line = |file: &str, wanted: &str| -> Option<Vec<String>> {
        let mut lines = file.lines().map(|line| line.split(':').map(str::to_owned).collect::<Vec<_>>());
        lines.find(|fields| fields.len() > 2 && (fields[0] == wanted || fields[2] == wanted))
    };
    let known = line(users, name);
    let field = |number: usize| known.as_ref()?.get(number).cloned();
    let id = field(2).unwrap_or_else(|| name.to_owned()).parse().ok()?;
    let group = match group {
        Some(group) => line(groups, group).map_or_else(|| group.to_owned(), |fields| fields[2].clone()).parse().ok()?,
        None => field(3).and_then(|group| group.parse().ok()).unwrap_or(0),
    };
    Some(User { id, group, home: field(5).filter(|home| !home.is_empty()).unwrap_or_else(|| "/".into()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_read_as_it_was_written() {
        let image = parse(b"101\0\x002\0PATH=/a:/b\0A=b=c\0/start\0-g\0two words\0").unwrap();
        assert_eq!((image.user.as_str(), image.folder), ("101", "/".into()));
        assert_eq!(image.environment, [("PATH".into(), "/a:/b".into()), ("A".into(), "b=c".into())]);
        assert_eq!(image.command, ["/start", "-g", "two words"]);
        assert!(parse(b"\0/srv\x000\0").unwrap().command.is_empty());
        assert!(parse(b"").is_none() && parse(b"a\0b\0c\0").is_none());
    }

    #[test]
    fn a_person_can_want_it_otherwise() {
        let changed = |start: &[u8]| {
            let mut image = parse(b"101\0/srv\x000\0/start\0-g\0one\0").unwrap();
            change(&mut image, start, 2);
            let command: Vec<_> = image.command.iter().map(|word| word.to_string_lossy().into_owned()).collect();
            (image.user, image.folder.to_string_lossy().into_owned(), command.join(" "))
        };
        let is = |user: &str, folder: &str, command: &str| (user.to_owned(), folder.to_owned(), command.to_owned());
        assert_eq!(changed(b"\0\0\0"), is("101", "/srv", "/start -g one"));
        assert_eq!(changed(b"5:6\0/tmp\0\0"), is("5:6", "/tmp", "/start -g one"));
        assert_eq!(changed(b"\0\0arguments\0two\0\0"), is("101", "/srv", "/start -g two "));
        assert_eq!(changed(b"\0\0arguments\0"), is("101", "/srv", "/start -g"));
        assert_eq!(changed(b"\0\0program\0sh\0-c\0a b\0"), is("101", "/srv", "sh -c a b"));
    }

    #[test]
    fn a_user_has_a_name_or_a_number() {
        let users = "root:x:0:0:root:/root:/bin/sh\nweb:x:101:102:web:/var/web:/bin/false\n";
        let groups = "root:x:0:\nweb:x:102:\nmail:x:8:web\n";
        let user = |id, group, home: &str| Some(User { id, group, home: home.into() });
        assert_eq!(find("", users, groups), user(0, 0, "/root"));
        assert_eq!(find("web", users, groups), user(101, 102, "/var/web"));
        assert_eq!(find("101:mail", users, groups), user(101, 8, "/var/web"));
        assert_eq!(find("65532:65533", users, groups), user(65532, 65533, "/"));
        assert_eq!(find("65532", "", ""), user(65532, 0, "/"));
        assert_eq!(find("nobody-here", users, groups), None);
        assert_eq!(find("web:nothing", users, groups), None);
    }
}
