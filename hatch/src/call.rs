//! The side of whoever asks a box to run something.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, ErrorKind, IsTerminal, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::sys;

/// Where baluarte-box@.socket listens for each box.
const SOCKETS: &str = "/run/baluarte/box";
/// A program that went on in the background can keep the terminal open. The last words of the command are waited for this
/// long, and no longer.
const LAST_WORDS: Duration = Duration::from_millis(300);

/// Runs `command` in the box `name` and returns its code.
pub fn call(name: &OsStr, folder: &OsStr, command: &[OsString]) -> io::Result<u8> {
    let path = Path::new(SOCKETS).join(name);
    let socket =
        sys::connect(&path).map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    let kind = OsStr::new(if terminal { "terminal" } else { "pipes" });
    let term = env::var_os("TERM").unwrap_or_else(|| "dumb".into());
    let mut wish = Vec::new();
    for word in [kind, term.as_os_str(), folder].into_iter().chain(command.iter().map(OsString::as_os_str)) {
        if !wish.is_empty() {
            wish.push(0);
        }
        wish.extend_from_slice(word.as_bytes());
    }
    sys::send(&socket, &wish, &[])?;

    let (_, ends) = answer(&socket, "started")?;
    if terminal {
        let [theirs] = files(ends)?;
        return through_terminal(&socket, theirs);
    }
    let [input, output, errors] = files(ends)?;
    let (stdin, stdout, stderr) = (ours(&io::stdin())?, ours(&io::stdout())?, ours(&io::stderr())?);
    thread::spawn(move || relay(stdin, input));
    let last = [thread::spawn(move || relay(output, stdout)), thread::spawn(move || relay(errors, stderr))];
    let code = code(&socket)?;
    for relay in last {
        let _ = relay.join();
    }
    Ok(code)
}

fn through_terminal(socket: &OwnedFd, theirs: File) -> io::Result<u8> {
    let (keys, screen) = (ours(&io::stdin())?, ours(&io::stdout())?);
    // Before the first thread, so that every thread leaves these signals to the one that waits for them.
    let signals = sys::signals(&[libc::SIGWINCH, libc::SIGINT, libc::SIGTERM, libc::SIGHUP])?;
    sys::copy_size(&screen, &theirs);
    let before = sys::every_key(&keys)?;

    let (our_size, their_size) = (keys.try_clone()?, theirs.try_clone()?);
    thread::spawn(move || {
        while let Ok(signal) = sys::next_signal(&signals) {
            if signal != libc::SIGWINCH {
                sys::restore(&our_size, &before);
                process::exit(128 + signal);
            }
            sys::copy_size(&our_size, &their_size);
        }
    });
    let (our_keys, their_keys) = (keys.try_clone()?, theirs.try_clone()?);
    thread::spawn(move || relay(our_keys, their_keys));
    let (done, finished) = mpsc::channel();
    thread::spawn(move || {
        relay(theirs, screen);
        let _ = done.send(());
    });

    let code = code(socket);
    let _ = finished.recv_timeout(LAST_WORDS);
    sys::restore(&keys, &before);
    code
}

/// A stream of ours without the buffer that the standard library keeps: a prompt does not end in a new line.
fn ours(stream: &impl AsFd) -> io::Result<File> {
    stream.as_fd().try_clone_to_owned().map(File::from)
}

/// Copies until either side is closed. At the end of a terminal the kernel gives an error.
fn relay(mut from: File, mut to: File) {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match from.read(&mut buffer) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Ok(length) if length > 0 && to.write_all(&buffer[..length]).is_ok() => {}
            _ => return,
        }
    }
}

fn something_else() -> io::Error {
    io::Error::other("the box answered something else")
}

fn files<const COUNT: usize>(ends: Vec<OwnedFd>) -> io::Result<[File; COUNT]> {
    let files: Vec<File> = ends.into_iter().map(File::from).collect();
    files.try_into().map_err(|_| something_else())
}

/// Waits for the end of the command.
fn code(socket: &OwnedFd) -> io::Result<u8> {
    let (code, _) = answer(socket, "exit")?;
    code.parse().map_err(|_| something_else())
}

/// Waits for an answer that starts with this word, and returns the rest of it and what came along.
fn answer(socket: &OwnedFd, word: &str) -> io::Result<(String, Vec<OwnedFd>)> {
    let Some((text, ends)) = sys::receive(socket)? else {
        return Err(io::Error::other("the box stopped before the command ended"));
    };
    let text = String::from_utf8_lossy(&text);
    match text.split_once(' ').unwrap_or((&text, "")) {
        (first, rest) if first == word => Ok((rest.into(), ends)),
        // A box is not trusted to write to the terminal by itself.
        (_, rest) => Err(io::Error::other(rest.replace(char::is_control, " "))),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixDatagram;

    use super::*;

    #[test]
    fn an_error_of_the_box_cannot_drive_the_terminal() {
        let (ours, theirs) = UnixDatagram::pair().unwrap();
        sys::send(&theirs.into(), b"error a\x1b]0;title\x07b", &[]).unwrap();
        assert_eq!(answer(&ours.into(), "started").unwrap_err().to_string(), "a ]0;title b");
    }

    #[test]
    fn only_the_code_of_a_command_is_its_code() {
        let (ours, theirs) = UnixDatagram::pair().unwrap();
        let (ours, theirs) = (OwnedFd::from(ours), OwnedFd::from(theirs));
        for (text, expected) in [("exit 3", Some(3)), ("exit 256", None), ("exit", None), ("started", None)] {
            sys::send(&theirs, text.as_bytes(), &[]).unwrap();
            assert_eq!(code(&ours).ok(), expected, "{text}");
        }
    }
}
