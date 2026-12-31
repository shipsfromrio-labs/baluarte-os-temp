//! What an administrator asks of a machine: what happened, what looks wrong, and how it is now.
//!
//! ```text
//! watch record              the service: programs, connections and signals, for as long as the machine is on
//! watch signal NAME TEXT    tells one signal, for other parts of the system that saw something
//! watch firewall            loads the firewall, with the ports that /etc/baluarte/open-ports opens
//! watch status [--json]     one screen about the machine
//! watch history [OPTION]... the record in a form for people; the options are those of journalctl
//! watch tell [--try]        tells somebody outside what is new, and with --try all there is
//! ```
//!
//! The record has a journal of its own, which only root can write to: a program that talks without a pause, or that
//! wants its traces gone, can push nothing out of it.

#![deny(unsafe_code)]

mod disks;
mod firewall;
mod history;
mod record;
mod signs;
mod status;
mod tell;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: watch record | signal NAME TEXT | firewall [--strict] | status [--json] | \
                     history [OPTION]... | tell [--try]";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["record"] => record::run(),
        ["signal", name, text] => signs::tell(name, text),
        ["firewall"] => firewall::load(false),
        ["firewall", "--strict"] => firewall::load(true),
        ["status"] => status::show(false),
        ["status", "--json"] => status::show(true),
        ["history", options @ ..] => history::show(options),
        ["tell"] => tell::run(false),
        ["tell", "--try"] => tell::run(true),
        _ => Err(io::Error::other(USAGE)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // Whoever reads the first lines and closes the pipe has seen enough.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("watch: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Opens a file that somebody else chose the place of. A pipe there does not make us wait, and is refused like all
/// else that is not a file.
fn open(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    if file.metadata()?.is_file() { Ok(file) } else { Err(io::Error::other("not a file")) }
}

/// The text of such a file, up to a size that no honest one has.
fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    open(path)?.take(1 << 20).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Text that came from outside, without what moves the cursor of a terminal or ends a line.
fn plain(text: &str) -> String {
    text.chars().map(|letter| if letter.is_control() { '?' } else { letter }).collect()
}

/// The users that may ask the cloud about this machine: root, and the service of systemd that asks for the others.
fn system_users() -> Vec<u32> {
    let accounts = signs::accounts(&fs::read_to_string("/etc/passwd").unwrap_or_default());
    let service = accounts.iter().find(|account| account.name == "systemd-imds").map(|account| account.user);
    [0].into_iter().chain(service).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_outside_cannot_draw_on_the_screen() {
        assert_eq!(plain("/tmp/a\nb\x1b[2J\u{9b}c"), "/tmp/a?b?[2J?c");
    }

    #[test]
    fn a_folder_is_not_a_file() {
        assert!(read(Path::new("/proc")).is_err());
        assert!(open(&std::env::current_exe().unwrap()).is_ok());
    }
}
