//! The first process of a box. It starts what callers outside ask for, collects whoever ends, and ends the box when
//! nobody needs it any more. The next caller starts it again: see baluarte-box@.socket.

use std::ffi::OsStr;
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::fchown;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use std::{fs, io};

use crate::image::{self, Image};
use crate::sys::{self, Ended};
use crate::user::{self, User};
use crate::{confine, network, seed};

/// The first descriptor that systemd hands over: the socket where callers arrive.
const CALLERS: i32 = 3;
/// What the box runs for as long as it is on, if it has a service. An empty one stands for the command of its image.
const SERVICE: &str = "/run/box/service";
/// How long a box without callers and programs stays on, in milliseconds.
const PATIENCE: i32 = 60_000;
/// How often to look, every 0.1 s, whether everybody has ended who was asked to, and when to ask in another way.
const LAST_LOOKS: usize = 80;
const ASK_AGAIN: usize = 20;

const ENVIRONMENT: &[(&str, &str)] = &[
    ("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
    ("HOME", "/root"),
    ("USER", "root"),
    ("LOGNAME", "root"),
    ("SHELL", "/bin/sh"),
    ("LANG", "C.UTF-8"),
    ("container", "systemd-nspawn"),
];

/// Somebody outside who waits for the end of a command.
struct Caller {
    socket: OwnedFd,
    child: Option<i32>,
}

/// Returns when the box has nothing to do, was told to stop, or lost its service.
pub fn serve(address: Ipv4Addr) -> io::Result<u8> {
    network::up(address)?;
    confine::confine()?;
    let signals = sys::signals(&[libc::SIGCHLD, libc::SIGTERM])?;
    // SAFETY: systemd-nspawn passes on what the socket unit gave it, and nothing else here uses this descriptor.
    let listener = unsafe { OwnedFd::from_raw_fd(CALLERS) };
    sys::close_on_exec(&listener)?;

    seed::fill();
    let mut service = Path::new(SERVICE).exists().then(start_service).transpose()?;
    let mut callers: Vec<Caller> = Vec::new();
    loop {
        let alone = loop {
            let (pid, code) = match sys::ended() {
                Ended::One(pid, code) => (pid, code),
                Ended::NotYet => break false,
                Ended::Nobody => break true,
            };
            if service == Some(pid) {
                service = None;
                // One that went into the background, and said that all is well, still runs.
                if code != 0 {
                    eprintln!("hatch: the service of this box ended with {code}");
                    stop();
                    return Ok(code);
                }
            }
            if let Some(place) = callers.iter().position(|caller| caller.child == Some(pid)) {
                let caller = callers.swap_remove(place);
                let _ = sys::send(&caller.socket, format!("exit {code}").as_bytes(), &[]);
            }
        };

        let entry = |fd: i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let mut entries = vec![entry(signals.as_raw_fd()), entry(listener.as_raw_fd())];
        entries.extend(callers.iter().map(|caller| entry(caller.socket.as_raw_fd())));
        let limit = if alone && callers.is_empty() { PATIENCE } else { -1 };
        if sys::wait(&mut entries, limit)? == 0 {
            return Ok(0);
        }
        if entries[0].revents != 0 && sys::next_signal(&signals)? == libc::SIGTERM {
            stop();
            return Ok(0);
        }
        let mut heard = entries[2..].iter().map(|entry| entry.revents != 0);
        callers.retain_mut(|caller| !heard.next().unwrap_or(false) || caller.listen());
        if entries[1].revents != 0
            && let Ok(socket) = sys::accept(&listener)
        {
            callers.push(Caller { socket, child: None });
        }
    }
}

impl Caller {
    /// Hears what the caller says, and returns whether to go on listening.
    fn listen(&mut self) -> bool {
        match (self.child, sys::receive(&self.socket)) {
            (None, Ok(Some((wish, _)))) => match start(&wish) {
                Ok((child, ends)) => {
                    self.child = Some(child);
                    // If this fails the caller has left, and the next look at the socket says so.
                    let _ = sys::send(&self.socket, b"started", &ends);
                    true
                }
                Err(error) => {
                    let _ = sys::send(&self.socket, format!("error {error}").as_bytes(), &[]);
                    false
                }
            },
            (None, _) => false,
            (Some(_), Ok(Some(_))) => true,
            // The caller left, and the command hears what it would hear when its terminal is closed.
            (Some(child), _) => {
                sys::signal_group(child, libc::SIGHUP);
                false
            }
        }
    }
}

/// Starts what a caller asks for: its kind, the name of the terminal, a folder and the command, with a zero byte between
/// them. Returns its process, and our ends of what it reads and writes.
#[allow(clippy::zombie_processes, reason = "`serve` collects every process of the box")]
fn start(wish: &[u8]) -> io::Result<(i32, Vec<OwnedFd>)> {
    let mut fields = wish.split(|byte| *byte == 0).map(OsStr::from_bytes);
    let (Some(kind), Some(term), Some(folder), Some(program)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(io::Error::other("a caller said something else"));
    };
    let mut command = Command::new(program);
    command.args(fields).env_clear().envs(ENVIRONMENT.iter().copied()).env("TERM", term);
    command.envs(image::environment());
    // A folder of outside is here only if it was shared.
    let folders = [Path::new(folder), Path::new("/root")];
    command.current_dir(folders.into_iter().find(|folder| folder.is_dir()).unwrap_or(Path::new("/")));

    let terminal = kind == "terminal";
    let ends = if terminal {
        let (ours, theirs) = sys::terminal()?;
        command.stdin(theirs.try_clone()?).stdout(theirs.try_clone()?).stderr(theirs);
        vec![ours]
    } else {
        let (input, to_input) = io::pipe()?;
        let (from_output, output) = io::pipe()?;
        let (from_errors, errors) = io::pipe()?;
        command.stdin(input).stdout(output).stderr(errors);
        vec![to_input.into(), from_output.into(), from_errors.into()]
    };
    // SAFETY: it only makes system calls, which is allowed between fork and exec.
    unsafe { command.pre_exec(move || sys::lead(terminal)) };
    let child = command.spawn().map_err(|error| io::Error::other(format!("{}: {error}", program.display())))?;
    Ok((child.id() as i32, ends))
}

#[allow(clippy::zombie_processes, reason = "`serve` collects every process of the box")]
fn start_service() -> io::Result<i32> {
    let image = image::read();
    let (mut command, user) = match &image {
        Some(image) if fs::metadata(SERVICE)?.len() == 0 => {
            let (command, user) = program_of(image)?;
            (command, Some(user))
        }
        _ => {
            let mut shell = Command::new("/bin/sh");
            shell.arg(SERVICE).current_dir("/");
            (shell, None)
        }
    };
    command.stdin(Stdio::null()).env_clear().envs(ENVIRONMENT.iter().copied());
    if let Some(user) = user {
        command.env("HOME", user.home).env_remove("USER").env_remove("LOGNAME");
    }
    command.envs(image::environment());
    // SAFETY: as in `start`.
    unsafe { command.pre_exec(|| sys::lead(false)) };
    let child = command.spawn().map_err(|error| io::Error::other(format!("the service of this box: {error}")))?;
    Ok(child.id() as i32)
}

/// The program, the folder and the user that the maker of the image chose, or a person after that.
fn program_of(image: &Image) -> io::Result<(Command, User)> {
    let [program, arguments @ ..] = image.command.as_slice() else {
        return Err(io::Error::other("the image of this box names no program"));
    };
    let user = user::user(&image.user);
    let user = user.ok_or_else(|| io::Error::other(format!("there is no user {} in this box", image.user)))?;
    // Makers of images count on somebody to make it. If this fails, starting the program says why.
    let _ = fs::create_dir_all(&image.folder);
    let mut command = Command::new(program);
    command.args(arguments).current_dir(&image.folder);
    if user.id != 0 {
        // Many programs open /dev/stdout by its name, and that takes the right to do so.
        let _ = fchown(io::stdout(), Some(user.id), None);
        let _ = fchown(io::stderr(), Some(user.id), None);
        command.gid(user.group).uid(user.id);
    }
    Ok((command, user))
}

/// Asks every process of the box to end, and gives them some time for it. The kernel ends the rest with this one.
fn stop() {
    sys::signal_group(1, libc::SIGTERM);
    for look in 0..LAST_LOOKS {
        while let Ended::One(..) = sys::ended() {}
        if matches!(sys::ended(), Ended::Nobody) {
            return;
        }
        if look == ASK_AGAIN {
            // A shell at a terminal does not listen to the other signal.
            sys::signal_group(1, libc::SIGHUP);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};

    use super::*;

    /// Starts a command as for a caller, writes `input` to it, and returns what it wrote and its code.
    fn run(wish: &[u8], input: &[u8]) -> (String, i32) {
        let (child, mut ends) = start(wish).unwrap();
        let mut output = String::new();
        let terminal = ends.len() == 1;
        let mut first = File::from(ends.remove(0));
        first.write_all(input).unwrap();
        if terminal {
            // The end of a terminal is an error, not an empty read.
            let _ = first.read_to_string(&mut output);
        } else {
            drop(first);
            File::from(ends.remove(0)).read_to_string(&mut output).unwrap();
        }
        let mut status = 0;
        // SAFETY: waits for our own child, and `status` outlives the call.
        assert_eq!(unsafe { libc::waitpid(child, &raw mut status, 0) }, child);
        (output, libc::WEXITSTATUS(status))
    }

    #[test]
    fn a_command_reads_and_writes_through_pipes_and_keeps_its_code() {
        let wish = b"pipes\0dumb\0/\0sh\0-c\0read a; echo \"$a $1 $TERM\"; exit 3\0sh\0two words";
        assert_eq!(run(wish, b"one\n"), ("one two words dumb\n".into(), 3));
    }

    #[test]
    fn a_command_with_a_terminal_leads_it() {
        // Only a session that has a terminal of its own can open it by this name.
        let code = run(b"terminal\0dumb\0/\0sh\0-c\0test -t 0 && test -t 2 && : < /dev/tty", b"").1;
        assert_eq!(code, 0);
    }

    #[test]
    fn a_command_gets_nothing_of_the_environment_of_the_first_process() {
        let (output, _) = run(b"pipes\0dumb\0/\0sh\0-c\0echo \"$CARGO_MANIFEST_DIR$HOME\"", b"");
        assert_eq!(output, "/root\n");
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error_with_its_name() {
        let error = start(b"pipes\0dumb\0/\0no-such-program").unwrap_err();
        assert!(error.to_string().starts_with("no-such-program: "), "{error}");
        assert!(start(b"pipes\0dumb").is_err());
    }
}
