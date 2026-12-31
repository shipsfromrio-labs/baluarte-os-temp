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
}
