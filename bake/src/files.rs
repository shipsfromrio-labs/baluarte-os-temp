//! Takes files out of one box, or out of the folder of a person, and puts them into another box.
//!
//! `pack` runs where the files are and sees nothing else, and `unpack` runs in the box that gets them. So a link that
//! somebody left in one of the two leads nowhere but into the same one. Between them goes a stream of our own: how many
//! things were asked for and whether one is a folder, each file with what belongs to it, and a mark at the end.

use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, lchown, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::names::{self, Ignored};

const FOLDER: u8 = b'd';
const PLAIN: u8 = b'f';
const LINK: u8 = b'l';
const END: u8 = b'.';
/// Longer than any name that Linux takes.
const LONGEST: usize = 64 * 1024;

fn other(text: String) -> io::Error {
    io::Error::other(text)
}

fn with(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// What of a folder counts.
pub struct Rules {
    pub ignored: Ignored,
    /// Without them, the same files give the same stream whenever somebody wrote them.
    pub times: bool,
}

/// Writes these files of `root`, whose names can have `*`, `?` and `[a-z]`. Of a folder it takes what is in it.
pub fn pack(root: &Path, wanted: &[String], rules: &Rules, to: &mut impl Write) -> io::Result<()> {
    let ignored = &rules.ignored;
    let mut found = Vec::new();
    for name in wanted {
        let before = found.len();
        let there = |path: &PathBuf| !ignored.has(short(root, path)) || (ignored.brings_back() && path.is_dir());
        found.extend(names::expand(root, name).into_iter().filter(there));
        if found.len() == before {
            return Err(other(format!("there is no {name}")));
        }
    }
    // Here a link stands for what it leads to, and further down for itself.
    let found: Vec<_> =
        found.into_iter().map(|path| fs::metadata(&path).map(|what| (path, what))).collect::<io::Result<_>>()?;
    to.write_all(&u32::try_from(found.len()).map_err(io::Error::other)?.to_le_bytes())?;
    to.write_all(&[u8::from(found.iter().any(|(_, what)| what.is_dir()))])?;
    for (path, what) in &found {
        if what.is_dir() {
            inner(root, path, Path::new(""), what.dev(), rules, to)?;
        } else {
            one(path, Path::new(path.file_name().unwrap_or_default()), what, rules, to)?;
        }
    }
    to.write_all(&[END])?;
    to.flush()
}

fn short<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}

/// Everything in a folder, but not what is mounted there, like /proc.
fn inner(root: &Path, folder: &Path, place: &Path, device: u64, rules: &Rules, to: &mut impl Write) -> io::Result<()> {
    let ignored = &rules.ignored;
    let mut entries: Vec<_> =
        fs::read_dir(folder).map_err(|error| with(folder, &error))?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let (path, place) = (entry.path(), place.join(entry.file_name()));
        let what = entry.metadata().map_err(|error| with(&path, &error))?;
        let left_out = ignored.has(short(root, &path));
        if what.dev() != device || (left_out && !(what.is_dir() && ignored.brings_back())) {
            continue;
        }
        if !left_out {
            one(&path, &place, &what, rules, to)?;
        }
        if what.is_dir() {
            inner(root, &path, &place, device, rules, to)?;
        }
    }
    Ok(())
}

fn one(path: &Path, place: &Path, what: &Metadata, rules: &Rules, to: &mut impl Write) -> io::Result<()> {
    let entry = |kind, size| Entry {
        kind,
        mode: what.mode() & 0o7777,
        owner: (what.uid(), what.gid()),
        time: u64::try_from(what.mtime()).ok().filter(|_| rules.times).unwrap_or(0),
        place: place.to_owned(),
        size,
    };
    if what.is_dir() {
        return entry(FOLDER, 0).write(to);
    }
    if what.is_symlink() {
        let target = fs::read_link(path)?.into_os_string().into_vec();
        entry(LINK, target.len() as u64).write(to)?;
        return to.write_all(&target);
    }
    if !what.is_file() {
        eprintln!("{} is left out: it is no file, folder or link", path.display());
        return Ok(());
    }
    let file = File::open(path).map_err(|error| with(path, &error))?;
    entry(PLAIN, what.len()).write(to)?;
    if io::copy(&mut file.take(what.len()), to)? < what.len() {
        return Err(other(format!("{} became shorter in the meantime", path.display())));
    }
    Ok(())
}

/// One file with this content, as `pack` would write it.
pub fn pack_text(name: &str, mode: u32, content: &[u8], to: &mut impl Write) -> io::Result<()> {
    to.write_all(&1_u32.to_le_bytes())?;
    to.write_all(&[0])?;
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let entry = Entry { kind: PLAIN, mode, owner: (0, 0), time, place: name.into(), size: content.len() as u64 };
    entry.write(to)?;
    to.write_all(content)?;
    to.write_all(&[END])?;
    to.flush()
}

struct Entry {
    kind: u8,
    mode: u32,
    owner: (u32, u32),
    time: u64,
    place: PathBuf,
    size: u64,
}

impl Entry {
    fn write(&self, to: &mut impl Write) -> io::Result<()> {
        let place = self.place.as_os_str().as_bytes();
        to.write_all(&[self.kind])?;
        for number in [self.mode, self.owner.0, self.owner.1, u32::try_from(place.len()).map_err(io::Error::other)?] {
            to.write_all(&number.to_le_bytes())?;
        }
        to.write_all(&self.time.to_le_bytes())?;
        to.write_all(&self.size.to_le_bytes())?;
        to.write_all(place)
    }

    /// `None` at the mark that nothing is missing.
    fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let [kind] = number(from)?;
        if kind == END {
            return Ok(None);
        }
        let mode = u32::from_le_bytes(number(from)?);
        let owner = (u32::from_le_bytes(number(from)?), u32::from_le_bytes(number(from)?));
        let length = u32::from_le_bytes(number(from)?) as usize;
        let (time, size) = (u64::from_le_bytes(number(from)?), u64::from_le_bytes(number(from)?));
        if length > LONGEST {
            return Err(other("that is no name".into()));
        }
        let mut place = vec![0; length];
        from.read_exact(&mut place)?;
        Ok(Some(Self { kind, mode, owner, time, place: std::ffi::OsString::from_vec(place).into(), size }))
    }
}

fn number<const LENGTH: usize>(from: &mut impl Read) -> io::Result<[u8; LENGTH]> {
    let mut bytes = [0; LENGTH];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Puts what `pack` wrote to `target`: a folder if its name ends with a slash, if it is one, or if one file is not all.
/// `owner` and `mode` are for all of it, in the place of what each one had.
pub fn unpack(target: &str, owner: Option<(u32, u32)>, mode: Option<u32>, from: &mut impl Read) -> io::Result<()> {
    let count = u32::from_le_bytes(number(from)?);
    let [folders] = number(from)?;
    let into = target.ends_with('/') || count > 1 || folders != 0 || Path::new(target).is_dir();
    let target = Path::new(target);
    if into {
        fs::create_dir_all(target).map_err(|error| with(target, &error))?;
    }
    while let Some(entry) = Entry::read(from)? {
        let path = if into { target.join(&entry.place) } else { target.to_owned() };
        put(&path, &entry, owner.unwrap_or(entry.owner), mode.unwrap_or(entry.mode), from)
            .map_err(|error| with(&path, &error))?;
    }
    Ok(())
}

fn put(path: &Path, entry: &Entry, owner: (u32, u32), mode: u32, from: &mut impl Read) -> io::Result<()> {
    if entry.kind == FOLDER {
        // Also when a link leads to one: /lib is a link in most systems, and nobody means to take that away.
        if path.is_dir() {
            return Ok(());
        }
        fs::create_dir_all(path)?;
        lchown(path, Some(owner.0), Some(owner.1))?;
        return fs::set_permissions(path, Permissions::from_mode(mode));
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    match fs::symlink_metadata(path) {
        Ok(there) if there.is_dir() => return Err(other("there is a folder with this name".into())),
        Ok(_) => fs::remove_file(path)?,
        Err(_) => {}
    }
    let mut content = from.take(entry.size);
    if entry.kind == LINK {
        let mut to = Vec::new();
        content.read_to_end(&mut to)?;
        symlink(PathBuf::from(std::ffi::OsString::from_vec(to)), path)?;
        return lchown(path, Some(owner.0), Some(owner.1));
    }
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    if io::copy(&mut content, &mut file)? < entry.size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    std::os::unix::fs::fchown(&file, Some(owner.0), Some(owner.1))?;
    // After the owner, because a change of that takes the setuid bit away.
    file.set_permissions(Permissions::from_mode(mode))?;
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(entry.time))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("build-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("from/src/deep")).unwrap();
            fs::create_dir_all(path.join("to/real")).unwrap();
            for file in ["src/a.txt", "src/deep/b.txt", "src/deep/c.log", "one.json", "two.json"] {
                fs::write(path.join("from").join(file), file).unwrap();
            }
            fs::set_permissions(path.join("from/one.json"), Permissions::from_mode(0o751)).unwrap();
            symlink("a.txt", path.join("from/src/link")).unwrap();
            symlink("real", path.join("to/deep")).unwrap();
            Self(path)
        }

        fn copy(&self, wanted: &[&str], ignored: &str, target: &str, mode: Option<u32>) -> io::Result<()> {
            let wanted: Vec<_> = wanted.iter().map(|name| (*name).to_owned()).collect();
            let mut stream = Vec::new();
            let rules = Rules { ignored: Ignored::read(ignored), times: true };
            pack(&self.0.join("from"), &wanted, &rules, &mut stream)?;
            // Only root can give a file to somebody else.
            let own = fs::metadata(&self.0)?;
            unpack(&self.at(target), Some((own.uid(), own.gid())), mode, &mut stream.as_slice())
        }

        fn at(&self, target: &str) -> String {
            format!("{}/to/{target}", self.0.display())
        }

        fn read(&self, target: &str) -> String {
            fs::read_to_string(self.at(target)).unwrap_or_else(|_| "nothing".into())
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_gives_what_is_in_it() {
        let place = Place::new("folder");
        place.copy(&["src"], "", "", None).unwrap();
        assert_eq!((place.read("a.txt").as_str(), place.read("link").as_str()), ("src/a.txt", "src/a.txt"));
        assert!(fs::symlink_metadata(place.at("link")).unwrap().is_symlink());
        // The link to a folder that was there is still one.
        assert_eq!(place.read("real/b.txt"), "src/deep/b.txt");
        assert!(fs::symlink_metadata(place.at("deep")).unwrap().is_symlink());
        // Again over the same.
        place.copy(&["src"], "", "", None).unwrap();
    }

    #[test]
    fn the_same_files_look_the_same_at_any_time() {
        let place = Place::new("time");
        let look = |times| {
            let mut stream = Vec::new();
            let rules = Rules { ignored: Ignored::read(""), times };
            pack(&place.0.join("from"), &[".".into()], &rules, &mut stream).unwrap();
            stream
        };
        let before = (look(false), look(true));
        let file = File::options().write(true).open(place.0.join("from/src/a.txt")).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        assert!(before.0 == look(false) && before.1 != look(true));
        fs::write(place.0.join("from/src/a.txt"), "src/b.txt").unwrap();
        assert!(before.0 != look(false));
    }

    #[test]
    fn the_target_decides_whether_a_file_gets_another_name() {
        let place = Place::new("target");
        place.copy(&["one.json"], "", "new/name", None).unwrap();
        assert_eq!(place.read("new/name"), "one.json");
        assert_eq!(fs::metadata(place.at("new/name")).unwrap().mode() & 0o7777, 0o751);
        place.copy(&["one.json"], "", "real", None).unwrap();
        place.copy(&["one.json"], "", "more/", Some(0o600)).unwrap();
        assert_eq!((place.read("real/one.json"), place.read("more/one.json")), ("one.json".into(), "one.json".into()));
        assert_eq!(fs::metadata(place.at("more/one.json")).unwrap().mode() & 0o7777, 0o600);
        place.copy(&["*.json", "src/a.txt"], "", "all", None).unwrap();
        assert_eq!((place.read("all/two.json"), place.read("all/a.txt")), ("two.json".into(), "src/a.txt".into()));
        // A file does not take the place of a folder.
        fs::create_dir_all(place.at("x/one.json")).unwrap();
        assert!(place.copy(&["one.json"], "", "x", None).is_err());
    }

    #[test]
    fn what_is_ignored_does_not_exist() {
        let place = Place::new("ignored");
        place.copy(&["."], "*.json\n!two.json\n**/*.log\nsrc/a*\n", "", None).unwrap();
        let read =
            ["one.json", "two.json", "src/a.txt", "src/deep/b.txt", "src/deep/c.log"].map(|name| place.read(name));
        assert_eq!(read, ["nothing", "two.json", "nothing", "src/deep/b.txt", "nothing"]);
        place.copy(&["src"], "src\n!src/deep/b.txt", "back/", None).unwrap();
        assert_eq!(
            (place.read("back/deep/b.txt"), place.read("back/a.txt")),
            ("src/deep/b.txt".into(), "nothing".into())
        );
        for (wanted, ignored) in [("one.json", "one.*"), ("three", ""), ("*.md", "")] {
            assert!(place.copy(&[wanted], ignored, "", None).is_err(), "{wanted}");
        }
    }

    #[test]
    fn a_stream_that_ends_early_is_an_error() {
        let place = Place::new("early");
        let mut stream = Vec::new();
        pack_text("a", 0o644, b"text", &mut stream).unwrap();
        let own = fs::metadata(&place.0).unwrap();
        let own = Some((own.uid(), own.gid()));
        unpack(&place.at("whole"), own, None, &mut stream.as_slice()).unwrap();
        assert_eq!(place.read("whole"), "text");
        for length in 0..stream.len() {
            assert!(unpack(&place.at("part"), own, None, &mut &stream[..length]).is_err(), "{length}");
        }
    }
}
