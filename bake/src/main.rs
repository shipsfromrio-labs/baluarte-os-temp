//! `bake make [--fresh] FOLDER [--file FILE] [--target STAGE] [--arg NAME=VALUE]...` makes a box from the
//! `Dockerfile` in a folder, for `baluarte box`, and says which one it is.
//!
//! Every stage of the file is a box: `baluarte box stage` makes it, `hatch` runs in it what the file says, and the last
//! one is what the person gets. This program is in each of them as /run/bake, where it does what needs their files:
//!
//! ```text
//! bake pack ROOT IGNORED NAME...                    writes files of ROOT to its output
//! bake look ROOT IGNORED NAME...                    the same without their times
//! bake unpack PATH OWNER MODE                       puts them where they go
//! bake as USER FOLDER COUNT VARIABLE... COMMAND...  one command as the file wants it
//! bake folder PATH
//! bake remove PATH
//! ```
//!
//! So the root of this machine never opens a file of a box, and it reads the folder of the person with that folder as
//! its whole world. A link in one of them leads nowhere else.

mod file;
mod files;
mod make;
mod names;
mod steps;
#[path = "../../hatch/src/user.rs"]
mod user;

use std::io::Write as _;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::{env, fs, io};

use crate::make::{Boxes, From, Image, Origin, Target, Wish};
use crate::names::Ignored;
use crate::steps::{Shelf, Steps};

type Result<T> = std::result::Result<T, String>;

const BOX: &str = "/usr/lib/baluarte/commands/box";
const HATCH: &str = "/usr/lib/baluarte/hatch";
/// Where this program is in the box of a stage.
const INSIDE: &str = "/run/bake";
/// Where `baluarte box` looks for the /run of a stage.
const RUN: &str = "/.baluarte-run/";
const STATE: &str = "/var/lib/baluarte/box";
/// Where `baluarte box` keeps what a step left, for a day.
const STEPS: &str = "/var/cache/baluarte/step";
/// The names that the file can have, if nobody says another one.
const FILES: [&str; 2] = ["Dockerfile", "Containerfile"];
const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// `baluarte box` has room for so many stages.
const MOST: usize = 999;

fn main() -> ExitCode {
    let arguments: Vec<String> = match env::args_os().skip(1).map(std::ffi::OsString::into_string).collect() {
        Ok(arguments) => arguments,
        Err(word) => {
            eprintln!("bake: {} is no text", word.display());
            return ExitCode::FAILURE;
        }
    };
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["make", "--fresh", folder, options @ ..] => make(folder, options, false),
        ["make", folder, options @ ..] => make(folder, options, true),
        ["pack", root, ignored, ..] => pack(root, ignored, &arguments[3..], true),
        ["look", root, ignored, ..] => pack(root, ignored, &arguments[3..], false),
        ["unpack", path, owner, mode] => unpack(path, owner, mode),
        ["as", user, folder, count, rest @ ..] => run_as(user, folder, count, rest),
        ["folder", path] => fs::create_dir_all(path).map_err(|error| format!("{path}: {error}")),
        ["remove", path] => remove(Path::new(path)).map_err(|error| format!("{path}: {error}")),
        _ => Err("usage: bake make [--fresh] FOLDER [--file FILE] [--target STAGE] [--arg NAME=VALUE]...".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn make(folder: &str, options: &[&str], old: bool) -> Result<()> {
    let folder = fs::canonicalize(folder).map_err(|error| format!("{folder}: {error}"))?;
    let (mut wish, mut wanted) = (Wish::default(), None);
    for option in options.chunks(2) {
        match option {
            ["--file", name] => wanted = Some(folder.join(name)),
            ["--target", name] => wish.target = Some((*name).to_owned()),
            ["--arg", argument] => {
                let (name, value) = argument.split_once('=').ok_or("it is --arg NAME=VALUE")?;
                wish.arguments.insert(name.to_owned(), value.to_owned());
            }
            _ => return Err(format!("nobody knows {}", option[0])),
        }
    }
    let (path, content) = match wanted {
        Some(path) => {
            let content = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            (path, content)
        }
        None => FILES
            .iter()
            .find_map(|name| Some((folder.join(name), read_in(&folder, name)?)))
            .ok_or_else(|| format!("there is no {} in {}", FILES[0], folder.display()))?,
    };
    // One that belongs to this file alone counts more than the one of the folder.
    let own = path.file_name().map(|name| format!("{}.dockerignore", name.to_string_lossy())).unwrap_or_default();
    let own = path.parent().and_then(|place| read_in(place, &own));
    let ignored = own.or_else(|| read_in(&folder, ".dockerignore")).unwrap_or_default();

    let mut machine = Steps::new(Machine { folder, ignored }, old);
    let wrong = |error: String| format!("{}: {error}", path.display());
    let file = file::read(&content).map_err(wrong)?;
    let (last, image) = make::make(&file, &wish, &mut machine).map_err(wrong)?;
    write(last, &image)?;
    println!("0-{last}");
    Ok(())
}

/// A file of this folder. One that is a link to somewhere else is not read, as root sees more than whoever put it there.
fn read_in(folder: &Path, name: &str) -> Option<String> {
    let folder = fs::canonicalize(folder).ok()?;
    let path = fs::canonicalize(folder.join(name)).ok()?;
    path.starts_with(&folder).then(|| fs::read_to_string(path).ok()).flatten()
}

/// The boxes of this machine.
struct Machine {
    folder: PathBuf,
    ignored: String,
}

/// What runs this program in the box of a stage.
fn inside(stage: usize, verb: &str) -> Command {
    let mut command = Command::new(HATCH);
    // Only the name of the last box goes to our own output.
    command.args(["run", &format!("0-{stage}"), "/", INSIDE, verb]).stdin(Stdio::null()).stdout(io::stderr());
    command
}

fn finish(command: &mut Command) -> Result<()> {
    let status = command.status().map_err(|error| error.to_string())?;
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => Err(format!("it ended with {code}")),
        None => Err("something ended it".into()),
    }
}

/// The SHA-256 of what this command writes, or of this text.
fn sum(from: Stdio, text: &str) -> Result<String> {
    let mut command = Command::new("sha256sum");
    let mut sum = command.stdin(from).stdout(Stdio::piped()).spawn().map_err(|error| format!("sha256sum: {error}"))?;
    if let Some(mut to) = sum.stdin.take() {
        to.write_all(text.as_bytes()).map_err(|error| error.to_string())?;
    }
    let output = sum.wait_with_output().map_err(|error| error.to_string())?;
    let sum: String = String::from_utf8_lossy(&output.stdout).chars().take(64).collect();
    if output.status.success() && sum.len() == 64 { Ok(sum) } else { Err("sha256sum failed".into()) }
}

impl Shelf for Machine {
    fn sum(&mut self, text: &str) -> Result<String> {
        sum(Stdio::piped(), text)
    }

    fn look(&mut self, files: &[String]) -> Result<String> {
        let mut look =
            self.context("look")?.args(files).stdout(Stdio::piped()).spawn().map_err(|error| error.to_string())?;
        let from = look.stdout.take().map_or_else(Stdio::null, Stdio::from);
        let sum = sum(from, "");
        let status = look.wait().map_err(|error| error.to_string())?;
        if status.success() { sum } else { Err("not every file could be read".into()) }
    }

    fn digest(&mut self, stage: usize) -> Option<String> {
        fs::read_to_string(format!("{STATE}/0-{stage}/digest")).ok().filter(|digest| !digest.trim().is_empty())
    }

    fn has(&mut self, key: &str) -> bool {
        Path::new(STEPS).join(key).is_dir()
    }

    fn keep(&mut self, stage: usize, key: &str) -> Result<bool> {
        self.done(stage)?;
        let kept = shelve(stage, key, "keep").status().map_err(|error| error.to_string())?.success();
        self.remove(stage, RUN)?;
        Ok(kept)
    }

    fn back(&mut self, stage: usize, key: &str) -> Result<()> {
        finish(&mut shelve(stage, key, "back"))?;
        let target = Target { stage, path: "/run/".into(), ..Target::default() };
        pass(inside(stage, "pack").args(["/", "", RUN]), &target)?;
        self.remove(stage, RUN)
    }
}

/// Copies the files of a stage to where they wait, or from there.
fn shelve(stage: usize, key: &str, verb: &str) -> Command {
    let mut command = Command::new(BOX);
    command.args(["step", &stage.to_string(), key, verb]).stdin(Stdio::null()).stdout(io::stderr());
    command
}

impl Machine {
    /// What reads the folder of the person.
    fn context(&self, verb: &str) -> Result<Command> {
        let mut command = Command::new(env::current_exe().map_err(|error| error.to_string())?);
        command.arg(verb).arg(&self.folder).arg(&self.ignored).stdin(Stdio::null());
        Ok(command)
    }
}

impl Boxes for Machine {
    fn stage(&mut self, number: usize, from: &From) -> Result<Image> {
        if number > MOST {
            return Err("these are too many stages".into());
        }
        let from = match from {
            From::Nothing => "scratch".into(),
            From::Stage(other) => format!("0-{other}"),
            From::Image(name) => name.clone(),
        };
        let mut command = Command::new(BOX);
        finish(command.args(["stage", &number.to_string(), &from]).stdin(Stdio::null()).stdout(io::stderr()))?;
        read(number)
    }

    fn run(&mut self, stage: usize, wanted: &make::Command) -> Result<()> {
        let mut command = inside(stage, "as");
        command.args([&wanted.user, &wanted.folder, &wanted.variables.len().to_string()]);
        command.args(wanted.variables.iter().map(|(name, value)| format!("{name}={value}"))).args(&wanted.words);
        finish(&mut command)
    }

    fn copy(&mut self, origin: &Origin, files: &[String], target: &Target) -> Result<()> {
        let mut pack = match origin {
            Origin::Context => self.context("pack")?,
            Origin::Stage(number) => {
                let mut command = inside(*number, "pack");
                command.args(["/", ""]);
                command
            }
        };
        pass(pack.args(files), target)
    }

    fn write(&mut self, content: &str, target: &Target) -> Result<()> {
        let mut unpack = unpacking(target).stdin(Stdio::piped()).spawn().map_err(|error| error.to_string())?;
        if let Some(mut to) = unpack.stdin.take() {
            files::pack_text("", 0o644, content.as_bytes(), &mut to).map_err(|error| error.to_string())?;
        }
        let status = unpack.wait().map_err(|error| error.to_string())?;
        if status.success() { Ok(()) } else { Err("the file could not be written".into()) }
    }

    fn remove(&mut self, stage: usize, path: &str) -> Result<()> {
        finish(inside(stage, "remove").arg(path))
    }

    fn folder(&mut self, stage: usize, path: &str) -> Result<()> {
        finish(inside(stage, "folder").arg(path))
    }

    /// A box has a /run of its own, which goes away with it. That of an image counts, so what is there now is kept.
    fn done(&mut self, stage: usize) -> Result<()> {
        let target = Target { stage, path: RUN.into(), ..Target::default() };
        // systemd-nspawn tells programs about itself in this folder.
        pass(inside(stage, "pack").args(["/", "run/host", "run"]), &target)
    }

    fn say(&mut self, text: &str) {
        eprintln!("{text}");
    }
}

/// Gives what the first command writes to the box that gets it.
fn pass(pack: &mut Command, target: &Target) -> Result<()> {
    let mut pack = pack.stdout(Stdio::piped()).spawn().map_err(|error| format!("nothing was read: {error}"))?;
    let from = pack.stdout.take().map_or_else(Stdio::null, Stdio::from);
    let done = finish(unpacking(target).stdin(from));
    let status = pack.wait().map_err(|error| error.to_string())?;
    if status.success() { done } else { Err("not every file could be read".into()) }
}

fn unpacking(target: &Target) -> Command {
    let mut command = inside(target.stage, "unpack");
    command.arg(&target.path).args([&target.owner, &target.mode].map(|value| value.as_deref().unwrap_or_default()));
    command
}

/// What `pull` wrote about the image of this stage. One that comes from nothing has no such file.
fn read(stage: usize) -> Result<Image> {
    let read = |name: &str| fs::read_to_string(format!("{STATE}/0-{stage}/{name}")).unwrap_or_default();
    let mut image = parse(&read("image"), &read("entry")).ok_or("the description of the image is broken")?;
    image.kept = read("kept").lines().map(str::to_owned).collect();
    Ok(image)
}

/// The user, the folder, how many variables, the variables and the command, with a zero byte after each. The other file
/// says how many words of the command stay.
fn parse(text: &str, entry: &str) -> Option<Image> {
    if text.is_empty() {
        return Some(Image::default());
    }
    let mut fields = text.strip_suffix('\0')?.split('\0').map(str::to_owned);
    let (user, folder) = (fields.next()?, fields.next()?);
    let count = fields.next()?.parse().ok()?;
    let split = |field: String| field.split_once('=').map(|(name, value)| (name.to_owned(), value.to_owned()));
    let variables = fields.by_ref().take(count).filter_map(split).collect();
    let mut entry_words: Vec<String> = fields.collect();
    let arguments = entry_words.split_off(entry.trim().parse().unwrap_or(0).min(entry_words.len()));
    Some(Image { user, folder, variables, entry: entry_words, arguments, kept: Vec::new() })
}

fn describe(image: &Image) -> Result<String> {
    let mut fields = vec![image.user.clone(), image.folder.clone(), image.variables.len().to_string()];
    fields.extend(image.variables.iter().map(|(name, value)| format!("{name}={value}")));
    fields.extend(image.entry.iter().chain(&image.arguments).cloned());
    if fields.iter().any(|field| field.contains('\0')) {
        return Err("a zero byte cannot be part of a command".into());
    }
    Ok(fields.iter().map(|field| format!("{field}\0")).collect())
}

/// Writes down what the finished box is, as `pull` does for an image.
fn write(stage: usize, image: &Image) -> Result<()> {
    let kept: String = image.kept.iter().map(|folder| format!("{folder}\n")).collect();
    let files = [("image", describe(image)?), ("entry", format!("{}\n", image.entry.len())), ("kept", kept)];
    for (name, content) in files {
        let path = format!("{STATE}/0-{stage}/{name}");
        fs::write(&path, content).map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(())
}

/// A folder goes with all that is in it. A link goes alone.
fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) }
}

fn pack(root: &str, ignored: &str, wanted: &[String], times: bool) -> Result<()> {
    if root != "/" {
        std::os::unix::fs::chroot(root).and_then(|()| env::set_current_dir("/")).map_err(|error| error.to_string())?;
    }
    let mut output = io::BufWriter::with_capacity(64 * 1024, io::stdout().lock());
    let rules = files::Rules { ignored: Ignored::read(ignored), times };
    files::pack(Path::new("/"), wanted, &rules, &mut output).map_err(|error| error.to_string())
}

fn unpack(path: &str, owner: &str, mode: &str) -> Result<()> {
    let owner = match owner {
        "" => None,
        owner => Some(owner_of(owner).ok_or_else(|| format!("there is no {owner} in this box"))?),
    };
    let mode = match mode {
        "" => None,
        mode => Some(u32::from_str_radix(mode, 8).map_err(|_| format!("{mode} is no number like 755"))? & 0o7777),
    };
    let mut input = io::BufReader::with_capacity(64 * 1024, io::stdin().lock());
    files::unpack(path, owner, mode, &mut input).map_err(|error| error.to_string())
}

/// A number alone stands for the group too.
fn owner_of(owner: &str) -> Option<(u32, u32)> {
    if let Ok(number) = owner.parse() {
        return Some((number, number));
    }
    user::user(owner).map(|user| (user.id, user.group))
}

/// Becomes this command. It returns only if that fails.
fn run_as(user: &str, folder: &str, count: &str, rest: &[&str]) -> Result<()> {
    let count = count.parse().ok().filter(|count| *count < rest.len()).ok_or("there is no command")?;
    let (variables, words) = rest.split_at(count);
    let who = user::user(user).ok_or_else(|| format!("there is no user {user} in this box"))?;
    let mut command = Command::new(words[0]);
    command.args(&words[1..]).env_clear().env("PATH", PATH).env("HOME", &who.home);
    command.envs(variables.iter().filter_map(|variable| variable.split_once('=')));
    command.current_dir(folder);
    if who.id != 0 {
        let read = |file: &str| fs::read_to_string(file).unwrap_or_default();
        let groups = more_groups(who.id, &read("/etc/passwd"), &read("/etc/group"));
        // SAFETY: the pointer is to that many numbers, which outlive the call.
        if unsafe { libc::setgroups(groups.len(), groups.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        // After that, as only root can change the groups. Going to another user first would keep them as they are.
        // SAFETY: calls with plain integers.
        if unsafe { libc::setgid(who.group) != 0 || libc::setuid(who.id) != 0 } {
            return Err(io::Error::last_os_error().to_string());
        }
    }
    Err(format!("{}: {}", words[0], command.exec()))
}

/// The groups that have this user as a member.
fn more_groups(id: u32, users: &str, groups: &str) -> Vec<u32> {
    let id = id.to_string();
    let name = users.lines().find_map(|line| {
        let fields: Vec<_> = line.split(':').collect();
        (fields.get(2) == Some(&id.as_str())).then(|| fields[0])
    });
    let has = |line: &str| {
        let fields: Vec<_> = line.split(':').collect();
        let member = fields.get(3)?.split(',').any(|member| Some(member) == name);
        member.then(|| fields[2].parse().ok()).flatten()
    };
    groups.lines().filter_map(has).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_comes_back_as_it_was() {
        let text = "101\0/srv\x002\0PATH=/bin\0A=b=c\0/start\0-g\0two words\0";
        let image = parse(text, "1\n").unwrap();
        assert_eq!(image.variables[1], ("A".into(), "b=c".into()));
        assert_eq!((image.entry.join("|"), image.arguments.join("|")), ("/start".into(), "-g|two words".into()));
        assert_eq!(describe(&image).unwrap(), text);
        assert_eq!(parse(text, "").unwrap().entry, Vec::<String>::new());
        assert_eq!(parse("", "").unwrap(), Image::default());
        assert!(parse("a\0b\0c\0", "").is_none());
        assert!(describe(&Image { entry: vec!["a\0b".into()], ..Image::default() }).is_err());
    }

    #[test]
    fn a_user_has_the_groups_that_name_it() {
        let users = "root:x:0:0::/:\nweb:x:101:102::/:\n";
        let groups = "root:x:0:\nweb:x:102:\nmail:x:8:other,web\nweb2:x:9:web2\n";
        assert_eq!(more_groups(101, users, groups), [8]);
        assert!(more_groups(7, users, groups).is_empty());
        assert_eq!(owner_of("7"), Some((7, 7)));
        assert_eq!(owner_of("7:8"), Some((7, 8)));
    }

    #[test]
    fn a_link_out_of_the_folder_is_not_read() {
        let folder = env::temp_dir().join(format!("build-{}-links", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("in")).unwrap();
        fs::write(folder.join("secret"), "x").unwrap();
        fs::write(folder.join("in/file"), "y").unwrap();
        std::os::unix::fs::symlink("../secret", folder.join("in/out")).unwrap();
        std::os::unix::fs::symlink("file", folder.join("in/same")).unwrap();
        let read = |name| read_in(&folder.join("in"), name);
        assert_eq!((read("out"), read("same"), read("none")), (None, Some("y".into()), None));
        fs::remove_dir_all(folder).unwrap();
    }
}
