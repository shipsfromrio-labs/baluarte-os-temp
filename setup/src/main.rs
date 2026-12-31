//! Gives a new machine its first user, its name, its keyboard and its time zone, once.
//!
//! `setup apply` takes the answers that came with the machine. `setup console` stands where the login prompt of a
//! console would start: while the machine has no user it asks for one, and then it becomes that prompt.
//!
//! The mark that says it is done comes last, after everything else is on the disk. A power cut before that makes the
//! next start do all of it again, so each step here can be repeated.

#![forbid(unsafe_code)]

mod answers;

use answers::{Answers, Password, User};
use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, BufRead, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt, chown, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use std::{env, thread};

const DONE: &str = "/var/lib/baluarte/setup.done";
/// What the installer wrote, one file for each answer.
const FOLDER: &str = "/var/lib/baluarte/setup";
/// What systemd-imds brought from the cloud: see setup-cloud.service.
const CLOUD: &str = "/run/baluarte-cloud";
const KEYBOARD: &str = "/etc/vconsole.conf";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("apply") => brought(),
        Some("console") => console(&args[1..]),
        _ => Err(io::Error::other("usage: setup apply | setup console <arguments of agetty>")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("setup: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Applies the answers that came with the machine.
fn brought() -> io::Result<()> {
    let _alone = alone()?;
    if !done() {
        // Without credentials systemd does not say where they are, and then there is no such folder.
        let own = PathBuf::from(env::var_os("CREDENTIALS_DIRECTORY").unwrap_or_else(|| "/nonexistent".into()));
        let cloud = Path::new(CLOUD);
        // What whoever started the machine says comes before what lies on its disk.
        let (mut answers, mut wrong) = Answers::read(&[&own, cloud, Path::new(FOLDER)], cloud);
        if let Some(user) = &answers.user
            && let Some(error) = taken(&user.name)?
        {
            wrong.push(error);
            answers.user = None;
        }
        for line in wrong {
            eprintln!("setup: left out an answer: {line}");
        }
        apply(&answers)?;
    }
    if done() { forget() } else { Ok(()) }
}

fn done() -> bool {
    Path::new(DONE).exists()
}

/// Two consoles can be asking at once, and the service can be at work beside them. The lock lasts as long as the file.
fn alone() -> io::Result<File> {
    let lock = File::create("/run/baluarte-setup.lock")?;
    lock.lock()?;
    Ok(lock)
}

fn apply(answers: &Answers) -> io::Result<()> {
    if let Some(name) = &answers.hostname {
        replace("/etc/hostname", &format!("{name}\n"), 0o644)?;
        fs::write("/proc/sys/kernel/hostname", name)?;
    }
    if let Some(name) = &answers.keymap {
        if keymaps().contains(name) {
            keyboard(name)?;
        } else {
            eprintln!("setup: left out an answer: this system has no keymap {name}");
        }
    }
    if let Some(name) = &answers.timezone {
        if Path::new("/usr/share/zoneinfo").join(name).is_file() {
            let _ = fs::remove_file("/etc/.localtime.new");
            symlink(format!("../usr/share/zoneinfo/{name}"), "/etc/.localtime.new")?;
            fs::rename("/etc/.localtime.new", "/etc/localtime")?;
        } else {
            eprintln!("setup: left out an answer: this system has no time zone {name}");
        }
    }
    let Some(user) = &answers.user else { return Ok(()) };
    create(user)?;
    // Everything before the mark.
    run("sync", &[], None)?;
    replace(DONE, &format!("{}\n", user.name), 0o644)?;
    File::open("/var/lib/baluarte")?.sync_all()
}

/// The names of the keyboards that this system has.
fn keymaps() -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut folders = vec![PathBuf::from("/usr/share/kbd/keymaps")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(entry.path());
            } else if let Some(name) = entry.file_name().to_str().and_then(|file| file.strip_suffix(".map.gz")) {
                found.insert(name.to_owned());
            }
        }
    }
    found
}

/// Makes `name` the keyboard of the screen, now and at every start.
fn keyboard(name: &str) -> io::Result<()> {
    let old = fs::read_to_string(KEYBOARD).unwrap_or_default();
    let others: String =
        old.lines().filter(|line| !line.starts_with("KEYMAP=")).map(|line| format!("{line}\n")).collect();
    replace(KEYBOARD, &format!("{others}KEYMAP={name}\n"), 0o644)?;
    // It does nothing on a machine without a screen. A keyboard that does not load must not cost the user of the machine.
    if let Err(error) = run("systemctl", &["restart", "systemd-vconsole-setup.service"], None) {
        eprintln!("setup: the keyboard {name} counts from the next start on: {error}");
    }
    Ok(())
}

/// Whether somebody chose a keyboard already. The system comes with that of the US.
fn chosen(settings: &str) -> bool {
    let name = settings.lines().filter_map(|line| line.strip_prefix("KEYMAP=")).next_back().unwrap_or_default();
    !matches!(name.trim_matches(['"', '\'']), "" | "us")
}

/// What to say to somebody who typed `name`, which is no keyboard: those that have it in their name.
fn like(name: &str, keymaps: &BTreeSet<String>) -> String {
    let close: Vec<&str> = keymaps.iter().filter(|known| known.contains(name)).map(String::as_str).take(12).collect();
    if close.is_empty() {
        "There is no such keyboard. Type a part of its name, like the two letters of a country.".to_owned()
    } else {
        format!("There is no {name}, and there are: {}", close.join(" "))
    }
}

/// Makes the user, who may become administrator with run0 (group wheel).
fn create(user: &User) -> io::Result<()> {
    let name = user.name.as_str();
    // An attempt that a power cut ended can have left a user in one of the four files and not in another. The number
    // that it had is free again, so whatever it put into the home folder still belongs to the same user.
    if fs::read_to_string("/etc/passwd")?.lines().any(|line| line.split(':').next() == Some(name)) {
        run("userdel", &["--force", name], None)?;
    }
    if fs::read_to_string("/etc/group")?.lines().any(|line| line.split(':').next() == Some(name)) {
        run("groupdel", &[name], None)?;
    }
    run("useradd", &["--create-home", "--shell", "/usr/bin/bash", "--groups", "wheel", "--", name], None)?;
    // Without a password the account stays locked: a key lets its owner in, and nothing makes them administrator.
    match &user.password {
        Some(Password::Hash(hash)) => run("chpasswd", &["--encrypted"], Some(&format!("{name}:{hash}\n")))?,
        Some(Password::Typed(text)) => {
            run("chpasswd", &["--crypt-method", "YESCRYPT"], Some(&format!("{name}:{text}\n")))?;
        }
        None => {}
    }
    if user.keys.is_empty() { Ok(()) } else { authorize(name, &user.keys) }
}

/// Why nobody can be called `name`, if so.
fn taken(name: &str) -> io::Result<Option<String>> {
    let system = answers::reserved(name, &fs::read_to_string("/etc/passwd")?)
        || answers::reserved(name, &fs::read_to_string("/etc/group")?);
    Ok(system.then(|| format!("{name} is a name of the system")))
}

/// Adds the keys to those that the home folder already has: it may come from before this system.
fn authorize(name: &str, keys: &[String]) -> io::Result<()> {
    let missing = || io::Error::other("useradd did not add the user");
    let (user, group) = answers::numbers(name, &fs::read_to_string("/etc/passwd")?).ok_or_else(missing)?;
    let folder = format!("/home/{name}/.ssh");
    let _ = DirBuilder::new().mode(0o700).create(&folder);
    // Root does not follow a link that somebody else put into a home folder.
    if !fs::symlink_metadata(&folder)?.is_dir() {
        return Err(io::Error::other(format!("{folder} is not a folder")));
    }
    chown(&folder, Some(user), Some(group))?;
    let path = format!("{folder}/authorized_keys");
    let old = fs::read_to_string(&path).unwrap_or_default();
    let new = keys.iter().filter(|key| !old.lines().any(|line| line == key.as_str()));
    let all: String = old.lines().chain(new.map(String::as_str)).map(|line| format!("{line}\n")).collect();
    replace(&path, &all, 0o600)?;
    chown(&path, Some(user), Some(group))
}

/// The disk forgets the hash of the password, and the memory all that the cloud said.
fn forget() -> io::Result<()> {
    for path in [format!("{FOLDER}/baluarte.password-hash"), CLOUD.to_owned()] {
        let path = Path::new(&path);
        let gone = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        if let Err(error) = gone
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Puts a whole file in the place of `path`. Whoever reads it, even after a power cut, finds the old one or the new.
fn replace(path: &str, contents: &str, mode: u32) -> io::Result<()> {
    let new = format!("{path}.new");
    let _ = fs::remove_file(&new);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(mode).open(&new)?;
    file.set_permissions(Permissions::from_mode(mode))?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    fs::rename(&new, path)
}

/// Runs a program of the system, with `input` for it to read: what a program is told in its arguments, others can see.
fn run(program: &str, args: &[&str], input: Option<&str>) -> io::Result<()> {
    let mut child = Command::new(Path::new("/usr/bin").join(program))
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .spawn()
        .map_err(|error| io::Error::other(format!("{program}: {error}")))?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        pipe.write_all(text.as_bytes())?;
    }
    let status = child.wait()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("{program}: {status}"))) }
}

/// Never returns unless something went wrong: it becomes the login prompt.
fn console(prompt: &[String]) -> io::Result<()> {
    if !done()
        && let Err(error) = ask()
    {
        println!("\nThat did not work: {error}\nThe questions start again.\n");
        // systemd starts this again. Somebody has to be able to read that first.
        thread::sleep(Duration::from_secs(3));
        return Ok(());
    }
    Err(Command::new("/usr/bin/agetty").args(prompt).exec())
}

fn ask() -> io::Result<()> {
    println!(
        "\nWelcome to Baluarte OS. This machine has no user yet, and nobody can reach it from outside.\n\
         Some questions make the first user, who may also become administrator.\n"
    );
    // Before the password, so that it is typed as it will be from now on.
    if !chosen(&fs::read_to_string(KEYBOARD).unwrap_or_default()) {
        let keymaps = keymaps();
        let read = until("Keyboard, like br-abnt2, de or fr. Empty: the one of the US. ", |name| {
            if name.is_empty() || keymaps.contains(name) { Ok(()) } else { Err(like(name, &keymaps)) }
        })?;
        match read.as_deref() {
            None => return Ok(()),
            Some("") => {}
            Some(name) => keyboard(name)?,
        }
    }
    let Some(name) = until("User name: ", |name| {
        answers::name(name)?;
        taken(name).map_err(|error| error.to_string())?.map_or(Ok(()), Err)
    })?
    else {
        return Ok(());
    };
    let password = loop {
        run_here("stty", &["-echo"])?;
        let typed = twice();
        run_here("stty", &["echo"])?;
        match typed? {
            Some(Ok(password)) => break password,
            Some(Err(error)) => println!("{error}"),
            None => return Ok(()),
        }
    };
    println!("\nTo log in over SSH, paste a public key: one line, like ssh-ed25519 AAAA... Empty: no SSH.");
    let mut keys = Vec::new();
    let read = until("SSH key: ", |line| {
        let mut wrong = Vec::new();
        keys = answers::good_keys(line, &mut wrong);
        wrong.pop().map_or(Ok(()), Err)
    })?;
    if read.is_none() {
        return Ok(());
    }

    let _alone = alone()?;
    if done() {
        println!("Another console was faster, and this machine has its user.");
        return Ok(());
    }
    let with_key = !keys.is_empty();
    let user = User { name, password: Some(Password::Typed(password)), keys };
    // The other answers, if any came, were applied before this console opened.
    apply(&Answers { user: Some(user), ..Answers::default() })?;
    forget()?;
    if with_key {
        run("systemctl", &["--no-block", "start", "sshd.service"], None)?;
    }
    println!("\nDone. Log in here{}.\n", if with_key { ", or over SSH with that key" } else { "" });
    Ok(())
}

/// Asks until `check` likes the answer. None when the machine got its user elsewhere in the meantime.
fn until(question: &str, mut check: impl FnMut(&str) -> Result<(), String>) -> io::Result<Option<String>> {
    loop {
        let answer = line(question)?;
        if done() {
            return Ok(None);
        }
        match check(&answer) {
            Ok(()) => return Ok(Some(answer)),
            Err(error) => println!("{error}"),
        }
    }
}

fn twice() -> io::Result<Option<Result<String, String>>> {
    let password = line("Password: ")?;
    println!();
    if done() {
        return Ok(None);
    }
    if let Err(error) = answers::password(&password) {
        return Ok(Some(Err(error)));
    }
    let again = line("The same password again: ")?;
    println!();
    Ok(Some(if again == password { Ok(password) } else { Err("those were two different passwords".to_owned()) }))
}

fn line(question: &str) -> io::Result<String> {
    print!("{question}");
    io::stdout().flush()?;
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

/// Like `run`, for a program that changes the terminal of this one.
fn run_here(program: &str, args: &[&str]) -> io::Result<()> {
    let status = Command::new(Path::new("/usr/bin").join(program)).args(args).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("{program}: {status}"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_of_the_factory_is_not_a_choice() {
        assert!(!chosen("") && !chosen("KEYMAP=us\n") && !chosen("FONT=x\nKEYMAP=\"us\"\n"));
        assert!(chosen("FONT=x\nKEYMAP=br-abnt2\n"));
    }

    #[test]
    fn a_part_of_a_name_finds_the_keyboard() {
        let known = ["br-abnt2", "br-latin1-us", "de", "us"].map(str::to_owned).into();
        assert_eq!(like("br", &known), "There is no br, and there are: br-abnt2 br-latin1-us");
        assert!(like("xx", &known).starts_with("There is no such keyboard."));
    }
}
