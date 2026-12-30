//! `cell` runs one command that can only touch what its policy lists, and says in JSON what it refused.
//!
//! ```text
//! cell --policy FILE [--cgroup FOLDER] [--report FILE] -- PROGRAM [ARGUMENT]...
//! ```
//!
//! `cell --prepare FOLDER`, once at boot and as root, makes FOLDER the control group for `--cgroup` and
//! starts the record from which the report learns of refused files and ports.
//!
//! It exits with the command's own code: 128 plus the signal if a signal ended it, 124 if its time ran
//! out, 125 if the cell itself could not be built, in which case the command never ran.

mod filter;
mod inside;
mod policy;
mod refused;
mod sys;

use std::collections::BTreeMap;
use std::ffi::{CString, OsStr, OsString};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use std::{env, fs};

use serde::Serialize;

use inside::Command;
use policy::Policy;
use refused::Refused;

/// What a shell answers when it finds a program and may not run it.
const CANNOT_RUN: i32 = 126;
const TIMED_OUT: i32 = 124;
const NOT_BUILT: u8 = 125;

#[derive(Serialize)]
struct Report {
    exit: i32,
    timed_out: bool,
    wall_ms: f64,
    /// These come from the control group, and are missing without `--cgroup`.
    cpu_ms: Option<f64>,
    memory_peak_mib: Option<f64>,
    out_of_memory: Option<bool>,
    /// False when the system does not record refused files and ports: then `refused` lists only system calls.
    watched: bool,
    refused: Vec<Refused>,
}

struct Options {
    policy: Policy,
    cgroup: Option<PathBuf>,
    report: Option<Place>,
    command: Command,
}

fn main() -> ExitCode {
    let mut arguments = env::args_os().skip(1);
    let result = match (arguments.next(), arguments.next()) {
        (Some(flag), Some(folder)) if flag == "--prepare" => prepare(Path::new(&folder)).map(|()| 0),
        _ => options().and_then(launch),
    };
    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("cell: {error}");
            ExitCode::from(NOT_BUILT)
        }
    }
}

fn prepare(folder: &Path) -> Result<(), String> {
    let controllers = |group: &Path| fs::write(group.join("cgroup.subtree_control"), "+cpu +memory +pids");
    fs::create_dir_all(folder)
        .and_then(|()| folder.parent().map_or(Ok(()), controllers))
        .and_then(|()| controllers(folder))
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    refused::prepare()
}

fn options() -> Result<Options, String> {
    let (mut policy, mut cgroup, mut report) = (None, None, None);
    let mut arguments = env::args_os().skip(1);
    loop {
        let flag = arguments.next().ok_or("usage: cell --policy FILE [--cgroup FOLDER] [--report FILE] -- PROGRAM")?;
        let target = match flag.to_str() {
            Some("--") => break,
            Some("--policy") => &mut policy,
            Some("--cgroup") => &mut cgroup,
            Some("--report") => &mut report,
            _ => return Err(format!("unknown option {}", flag.display())),
        };
        *target = Some(PathBuf::from(arguments.next().ok_or("an option is missing its value")?));
    }
    let policy = policy.ok_or("--policy is required")?;
    let text = fs::read_to_string(&policy).map_err(|error| format!("{}: {error}", policy.display()))?;
    let policy = Policy::parse(&text).map_err(|error| format!("{}: {error}", policy.display()))?;
    if policy.needs_cgroup() && cgroup.is_none() {
        return Err("the policy limits memory or processes, which needs --cgroup".into());
    }
    let report = report
        .map(|path| Place::find(&path, &policy).map_err(|error| format!("{}: {error}", path.display())))
        .transpose()?;

    let arguments: Vec<OsString> = arguments.collect();
    let program = find(arguments.first().ok_or("no command given")?, &policy)?;
    let text = |value: OsString| CString::new(value.into_vec()).expect("the system's strings have no zero byte");
    let environment = policy.env.iter().filter_map(|name| {
        let mut pair = OsString::from(name);
        pair.push("=");
        pair.push(env::var_os(name)?);
        Some(text(pair))
    });
    let command = Command {
        program,
        environment: environment.collect(),
        folder: env::current_dir().map_err(|error| error.to_string())?,
        arguments: arguments.into_iter().map(text).collect(),
    };
    Ok(Options { policy, cgroup, report, command })
}

/// Where the report goes after the command ends. The folder is opened before the command starts, which could change a
/// link on the way there.
struct Place {
    folder: OwnedFd,
    name: OsString,
}

impl Place {
    /// Refuses a folder that the command may write to. It could change the report, or leave a pipe there that would
    /// keep us waiting for a reader, past every limit.
    fn find(path: &Path, policy: &Policy) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(io::Error::other("a report needs the name of a file"));
        };
        let folder = fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY).open(folder)?;
        let place = Self { folder: folder.into(), name: name.into() };
        let folder = fs::canonicalize(place.folder())?;
        if policy.write.iter().any(|write| fs::canonicalize(write).is_ok_and(|write| folder.starts_with(write))) {
            return Err(io::Error::other("the command could change the report"));
        }
        if fs::symlink_metadata(place.folder().join(&place.name)).is_ok_and(|found| !found.is_file()) {
            return Err(io::Error::other("a report goes to an ordinary file"));
        }
        Ok(place)
    }

    fn folder(&self) -> PathBuf {
        format!("/proc/self/fd/{}", self.folder.as_raw_fd()).into()
    }

    fn write(&self, text: &str) -> io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        options.open(self.folder().join(&self.name))?.write_all(text.as_bytes())
    }
}

/// Looks the program up as a shell would, but only among those the policy lets run.
fn find(name: &OsStr, policy: &Policy) -> Result<PathBuf, String> {
    let listed = |path: &Path| policy.execute.iter().any(|folder| path.starts_with(folder));
    let runs = |path: &PathBuf| fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if name.as_encoded_bytes().contains(&b'/') {
        return std::path::absolute(name).map_err(|error| error.to_string());
    }
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .map(|folder| folder.join(name))
        .filter(|path| fs::canonicalize(path).is_ok_and(|real| listed(&real)))
        .find(runs)
        .ok_or_else(|| format!("{}: not among the programs the policy lets run", name.display()))
}

fn launch(options: Options) -> Result<i32, String> {
    let Options { policy, cgroup, report, command } = options;
    // SAFETY: these calls cannot fail and take no pointers.
    let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
    let user = if uid == 0 {
        let ids = policy.uid.zip(policy.gid).filter(|(uid, gid)| *uid != 0 && *gid != 0);
        ids.ok_or("as root, the policy must name another uid and gid")?
    } else {
        (uid, gid)
    };

    let group = cgroup.map(|parent| Group::new(&parent, &policy)).transpose().map_err(|e| format!("cgroup: {e}"))?;
    let (socket, theirs) = sys::message_pair().map_err(|error| error.to_string())?;
    let (gate, opener) = pipe().map_err(|error| error.to_string())?;
    let mut namespaces = libc::CLONE_NEWUSER | libc::CLONE_NEWNS | libc::CLONE_NEWPID | libc::CLONE_NEWIPC;
    if policy.connect.is_empty() {
        namespaces |= libc::CLONE_NEWNET;
    }

    let before = refused::count();
    let start = Instant::now();
    // SAFETY: this program never starts a thread.
    let first = unsafe { sys::fork_into(namespaces, group.as_ref().map(|group| &group.descriptor)) };
    let Some((pid, process)) = first.map_err(|error| format!("namespaces: {error}"))? else {
        drop((socket, opener));
        inside::wait_for_names(&gate);
        inside::first_process(&policy, &command, user, &theirs);
    };
    drop((theirs, gate));
    if let Err(error) = name(pid, user, uid == 0) {
        end(&process);
        return Err(format!("names: {error}"));
    }
    drop(opener);

    let seen = supervise(&socket, &process, policy.timeout_ms.map(|limit| start + Duration::from_millis(limit)));
    end(&process);
    // SAFETY: waits for our own child, which has ended or been killed; no status is wanted.
    unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
    let seen = seen.map_err(|error| error.to_string())?;
    let wall_ms = start.elapsed().as_secs_f64() * 1000.0;

    let mut refused: Vec<Refused> = seen.calls.into_iter().map(|(call, times)| Refused::call(call, times)).collect();
    if let Some(pid) = seen.command {
        refused.extend(refused::by_landlock(pid, &before, &policy));
    }
    if seen.exit == CANNOT_RUN && !refused.iter().any(|refused| refused.key == Some("execute")) {
        refused.push(Refused::program(&policy));
    }
    let usage = group.map(Group::close);
    if let Some(error) = seen.error {
        return Err(error);
    }
    let result = Report {
        exit: seen.exit,
        timed_out: seen.timed_out,
        wall_ms,
        cpu_ms: usage.as_ref().and_then(|usage| usage.cpu_ms),
        memory_peak_mib: usage.as_ref().and_then(|usage| usage.memory_peak_mib),
        out_of_memory: usage.as_ref().map(|usage| usage.out_of_memory),
        watched: refused::watched(),
        refused,
    };
    if let Some(place) = report {
        let text = serde_json::to_string(&result).map_err(|error| error.to_string())?;
        place.write(&(text + "\n")).map_err(|error| format!("{}: {error}", place.name.display()))?;
    }
    Ok(result.exit)
}

/// Tells the kernel that inside the cell there is one user and one group, the same as outside, and that a cell
/// is what it may end when the machine has no memory left.
fn name(pid: i32, (uid, gid): (u32, u32), root: bool) -> io::Result<()> {
    if !root {
        fs::write(format!("/proc/{pid}/setgroups"), "deny")?;
    }
    // Each cell keeps to its limit, and many together can still use up the machine. The kernel then ends the process
    // with the most memory, which is more often the agent than a command of it. This puts every cell before that.
    fs::write(format!("/proc/{pid}/oom_score_adj"), "1000")?;
    fs::write(format!("/proc/{pid}/uid_map"), format!("{uid} {uid} 1"))?;
    fs::write(format!("/proc/{pid}/gid_map"), format!("{gid} {gid} 1"))
}

fn end(process: &OwnedFd) {
    // SAFETY: signals only the process this descriptor stands for; it may have ended already.
    unsafe {
        libc::syscall(libc::SYS_pidfd_send_signal, process.as_raw_fd(), libc::SIGKILL, std::ptr::null::<u8>(), 0);
    }
}

#[derive(Default)]
struct Seen {
    exit: i32,
    timed_out: bool,
    error: Option<String>,
    /// The command's process id outside the cell.
    command: Option<i32>,
    /// Refused system calls, and how many times each was tried.
    calls: BTreeMap<String, u32>,
}

/// Answers refused calls until the first process says how the command ended, or time runs out.
fn supervise(socket: &OwnedFd, process: &OwnedFd, deadline: Option<Instant>) -> io::Result<Seen> {
    let mut seen = Seen { exit: 128 + libc::SIGKILL, ..Seen::default() };
    let mut listener: Option<OwnedFd> = None;
    loop {
        let entry = |fd: i32| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let refusals = listener.as_ref().map_or(-1, AsRawFd::as_raw_fd);
        let mut entries = [entry(socket.as_raw_fd()), entry(refusals), entry(process.as_raw_fd())];
        let wait = deadline.map_or(-1, |deadline| {
            deadline.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000).min(i32::MAX as u128) as i32
        });
        // Looked at every time, and not only when nothing happens: refused calls can arrive without a pause. And looked
        // at before the wait, so that a command that ended in time has its message read.
        let late = deadline.is_some_and(|deadline| Instant::now() >= deadline);
        // SAFETY: `entries` outlives the call and its length is right.
        let ready = unsafe { libc::poll(entries.as_mut_ptr(), entries.len() as libc::nfds_t, wait) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if entries[1].revents & libc::POLLIN != 0
            && let Some(call) = filter::refuse(refusals)
        {
            *seen.calls.entry(call).or_default() += 1;
        } else if entries[1].revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            listener = None;
        }
        if entries[0].revents != 0 {
            let Some(message) = sys::receive(socket)? else { return Ok(seen) };
            let text = String::from_utf8_lossy(&message.text);
            match text.split_once(' ').unwrap_or((&text, "")) {
                ("started", _) => {
                    seen.command = Some(message.sender);
                    listener = message.descriptor;
                }
                ("exit", code) => {
                    seen.exit = code.parse().unwrap_or(seen.exit);
                    return Ok(seen);
                }
                (_, error) => {
                    seen.error = Some(error.into());
                    return Ok(seen);
                }
            }
        } else if entries[2].revents != 0 {
            return Ok(seen);
        } else if late {
            seen.timed_out = true;
            seen.exit = TIMED_OUT;
            return Ok(seen);
        }
    }
}

fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends = [0; 2];
    // SAFETY: the kernel fills the two descriptors, which are then ours alone.
    unsafe {
        sys::check(libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC).into())?;
        Ok((OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])))
    }
}

/// The control group of one call: its limits, and what it used.
struct Group {
    folder: PathBuf,
    descriptor: OwnedFd,
}

#[derive(Default)]
struct Usage {
    cpu_ms: Option<f64>,
    memory_peak_mib: Option<f64>,
    out_of_memory: bool,
}

impl Group {
    fn new(parent: &Path, policy: &Policy) -> io::Result<Self> {
        let folder = parent.join(format!("cell-{}", std::process::id()));
        fs::create_dir(&folder)?;
        let limited = Self::limit(&folder, policy);
        match limited.and_then(|()| fs::File::open(&folder)) {
            Ok(file) => Ok(Self { folder, descriptor: file.into() }),
            Err(error) => {
                let _ = fs::remove_dir(&folder);
                Err(error)
            }
        }
    }

    fn limit(folder: &Path, policy: &Policy) -> io::Result<()> {
        if let Some(limit) = policy.memory_mib {
            fs::write(folder.join("memory.max"), (limit << 20).to_string())?;
            // Without swap the limit is a limit.
            if folder.join("memory.swap.max").exists() {
                fs::write(folder.join("memory.swap.max"), "0")?;
            }
        }
        // When memory runs out, the whole call ends, not one part of it.
        fs::write(folder.join("memory.oom.group"), "1")?;
        if let Some(limit) = policy.processes {
            fs::write(folder.join("pids.max"), limit.to_string())?;
        }
        Ok(())
    }

    /// Reads what the call used and removes the group.
    fn close(self) -> Usage {
        let read = |name: &str| fs::read_to_string(self.folder.join(name)).unwrap_or_default();
        let field = |text: &str, name: &str| -> Option<f64> {
            text.lines().find_map(|line| line.strip_prefix(name)?.trim().parse().ok())
        };
        let usage = Usage {
            cpu_ms: field(&read("cpu.stat"), "usage_usec").map(|us| us / 1000.0),
            memory_peak_mib: read("memory.peak").trim().parse::<f64>().ok().map(|bytes| bytes / f64::from(1 << 20)),
            out_of_memory: field(&read("memory.events"), "oom_kill").is_some_and(|times| times > 0.0),
        };
        if let Err(error) = fs::remove_dir(&self.folder) {
            eprintln!("cell: {}: {error}", self.folder.display());
        }
        usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the launcher sees of a command that sent these messages, with this much time from now on. The descriptor
    /// for refused calls always has something to read, as when they arrive without a pause.
    fn watch(messages: &[&str], limit: Duration) -> Seen {
        let (socket, theirs) = sys::message_pair().unwrap();
        let busy: OwnedFd = fs::File::open("/dev/zero").unwrap().into();
        for message in messages {
            sys::send(&theirs, message.as_bytes(), (*message == "started").then_some(&busy)).unwrap();
        }
        let (process, _alive) = pipe().unwrap();
        supervise(&socket, &process, Some(Instant::now() + limit)).unwrap()
    }

    #[test]
    fn time_runs_out_while_refused_calls_keep_arriving() {
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(watch(&["started"], Duration::from_millis(50)).timed_out));
        assert!(wait.recv_timeout(Duration::from_secs(10)).expect("the time never ran out"));
    }

    #[test]
    fn a_report_stays_out_of_the_reach_of_the_command() {
        let folder = env::temp_dir().join(format!("cell-{}", std::process::id()));
        fs::create_dir_all(folder.join("work/deep")).unwrap();
        std::os::unix::fs::symlink("work", folder.join("link")).unwrap();
        let policy = Policy { write: vec![folder.join("work")], ..Policy::default() };
        let refused = |path: &str| Place::find(&folder.join(path), &policy).is_err();
        let found = ["report", "work/report", "work/deep/report", "link/report", "link"].map(refused);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, [false, true, true, true, true]);
    }

    #[test]
    fn a_link_changed_by_the_command_does_not_move_the_report() {
        let folder = env::temp_dir().join(format!("cell-link-{}", std::process::id()));
        let [work, out, link] = ["work", "out", "work/link"].map(|name| folder.join(name));
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(&out).unwrap();
        std::os::unix::fs::symlink(&out, &link).unwrap();
        let policy = Policy { write: vec![work.clone()], ..Policy::default() };
        let place = Place::find(&link.join("report"), &policy).unwrap();
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&work, &link).unwrap();
        place.write("whole").unwrap();
        // Whatever takes the place of the report later, the report does not go through it.
        std::os::unix::fs::symlink(&work, out.join("other")).unwrap();
        let through = Place { name: "other".into(), ..place }.write("whole");
        let (found, moved) = (fs::read_to_string(out.join("report")), work.join("report").exists());
        fs::remove_dir_all(&folder).unwrap();
        assert!(found.unwrap() == "whole" && !moved && through.is_err());
    }

    #[test]
    fn a_command_that_ended_is_not_late() {
        let seen = watch(&["started", "exit 3"], Duration::ZERO);
        assert!(!seen.timed_out && seen.exit == 3);
    }
}
