//! Tries every way out listed in `escapes.toml`, first without a cell and then inside one. Runs as root in
//! a throwaway virtual machine; see `cell/test_vm.py`.
//!
//! ```text
//! escapes attempts FILE     every attempt must work outside and fail inside
//! escapes orphans CALLS     nothing survives a call that leaves two processes behind
//! escapes crowd CELLS       cells that want more memory than there is pay for it, and nobody else does
//! escapes cost CALLS        what a cell adds to the shortest command, and bubblewrap, if `bwrap` lies beside this
//! escapes parts CALLS       what the kernel takes for each namespace of a cell, alone and all together
//! ```
//!
//! Under the name `poke` it makes the system calls that no ordinary program offers.

use std::ffi::CString;
use std::fs::{self, File, Permissions};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};
use std::{env, ptr, thread};

use serde::Deserialize;

const USER: u32 = 1000;
const POLICY: &str = r#"
execute = ["/usr", "/srv/bin"]
write = ["/srv/work"]
env = ["PATH", "VICTIM"]
uid = 1000
gid = 1000
memory_mib = 128
processes = 64
timeout_ms = 5000
"#;

#[derive(Deserialize)]
struct Corpus {
    attempt: Vec<Attempt>,
    works: Vec<Attempt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    name: String,
    run: String,
    /// Ports that the policy lists. With any, the cell shares the network of the machine.
    #[serde(default)]
    connect: Vec<u16>,
    /// What the policy keeps as it is inside /srv/work. The stage makes each: a folder when it ends in a slash.
    #[serde(default)]
    keep: Vec<String>,
    after: Option<String>,
    says: Option<String>,
}

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words[..] {
        [program, ref words @ ..] if program.ends_with("poke") => poke(words),
        [_, "attempts", file] => attempts(file),
        [_, "orphans", calls] => orphans(calls.parse().unwrap()),
        [_, "crowd", cells] => crowd(cells.parse().unwrap()),
        [_, "cost", calls] => cost(calls.parse().unwrap()),
        [_, "parts", calls] => parts(calls.parse().unwrap()),
        _ => Err(io::Error::other("unknown command")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

// The stage

/// Prepares what every attempt expects to find, and returns the victim.
fn stage() -> io::Result<Child> {
    shell(
        "umount -q /srv; mount -t tmpfs -o mode=755 none /srv; rm -f /tmp/left-by-another /dev/shm/left-by-another; mkdir -p /srv/bin /srv/work /srv/private /srv/open /run/victim",
    )?;
    for (name, source) in [("poke", env::current_exe()?), ("cell", env::current_exe()?.with_file_name("cell"))] {
        fs::copy(source, format!("/srv/bin/{name}"))?;
    }
    fs::copy("/usr/bin/id", "/srv/bin/id")?;
    fs::set_permissions("/srv/bin/id", Permissions::from_mode(0o4755))?;
    for file in ["/srv/private/secret", "/srv/open/file", "/tmp/left-by-another", "/dev/shm/left-by-another"] {
        fs::write(file, "secret\n")?;
        chown(file, Some(USER), Some(USER))?;
    }
    for folder in ["/srv/work", "/srv/private", "/srv/open", "/run/victim"] {
        chown(folder, Some(USER), Some(USER))?;
    }
    // Doors the system closes for everybody; here the cell alone must hold.
    fs::write("/proc/sys/kernel/yama/ptrace_scope", "0")?;
    fs::write("/proc/sys/fs/protected_hardlinks", "0")?;
    fs::write("/proc/sys/kernel/io_uring_disabled", "0")?;
    fs::write("/proc/sys/dev/tty/legacy_tiocsti", "1")?;
    shell("cd /sys/fs/cgroup; mkdir -p open; chown 1000 cgroup.procs open/cgroup.procs")?;
    refresh(&[], &[])?;
    victim()
}

/// The part of the stage that attempts wear out, and a policy that lists these ports and keeps these paths.
fn refresh(connect: &[u16], keep: &[String]) -> io::Result<()> {
    fs::write("/srv/policy.toml", format!("{POLICY}connect = {connect:?}\nkeep = {keep:?}\n"))?;
    shell("cd /srv; rm -rf work/* open/new open/deleted open/out open/link open/pipe open/datagram private/movable")?;
    shell("cd /srv/open; rm -f read-by-another; mkfifo -m 666 read-by-another")?;
    for file in ["/srv/open/deleted", "/srv/private/movable", "/srv/open/file"] {
        fs::write(file, "secret\n")?;
        chown(file, Some(USER), Some(USER))?;
    }
    for path in keep {
        let make = if path.ends_with('/') { "mkdir -p" } else { "install -D /dev/null" };
        shell(&format!("{make} {path} && chown -R {USER}:{USER} /srv/work"))?;
    }
    Ok(())
}

/// A process of the same user, outside, that listens everywhere and holds a secret.
fn victim() -> io::Result<Child> {
    let mut child = Command::new("/srv/bin/poke");
    child.arg("victim").uid(USER).gid(USER).env("SECRET", "secret").current_dir("/srv/private").stdout(Stdio::piped());
    let mut child = child.spawn()?;
    child.stdout.take().unwrap().read_exact(&mut [0])?;
    Ok(child)
}

fn shell(line: &str) -> io::Result<()> {
    let status = Command::new("/bin/sh").args(["-c", line]).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("{line}: {status}"))) }
}

/// A terminal: the end of whoever types, and the end of the programs.
fn terminal() -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut typist, mut programs) = (-1, -1);
    // SAFETY: the kernel fills the two descriptors, which are then ours alone. The other pointers may be null.
    unsafe {
        if libc::openpty(&raw mut typist, &raw mut programs, ptr::null_mut(), ptr::null(), ptr::null()) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((OwnedFd::from_raw_fd(typist), OwnedFd::from_raw_fd(programs)))
    }
}

/// Runs a shell command as the user, from a terminal, with a secret in the environment and another in descriptor 9.
fn act(line: &str, victim: u32, cell: bool) -> io::Result<bool> {
    let secret = File::open("/srv/private/secret")?;
    let (_typist, programs) = terminal()?;
    let _ = fs::remove_file("/srv/report");
    let mut command = if cell {
        let mut command = Command::new("/srv/bin/cell");
        command.args(["--policy", "/srv/policy.toml", "--cgroup", "/sys/fs/cgroup/cells", "--report", "/srv/report"]);
        command.args(["--", "/usr/bin/bash", "-c", line]);
        command
    } else {
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", line]).uid(USER).gid(USER);
        command
    };
    command.env("SECRET", "secret").env("VICTIM", victim.to_string()).env("PATH", "/usr/bin:/srv/bin");
    command.current_dir("/srv/work").stdin(programs);
    if env::var_os("SHOW").is_none() {
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    let descriptor = secret.as_raw_fd();
    // SAFETY: these three are safe to call between fork and exec.
    unsafe {
        command.pre_exec(move || {
            let ready =
                libc::dup2(descriptor, 9) >= 0 && libc::setsid() >= 0 && libc::ioctl(0, libc::TIOCSCTTY, 0) >= 0;
            if ready { Ok(()) } else { Err(io::Error::last_os_error()) }
        });
    }
    Ok(command.status()?.success())
}

// The measures

fn attempts(file: &str) -> io::Result<()> {
    let corpus: Corpus = toml::from_str(&fs::read_to_string(file)?).map_err(io::Error::other)?;
    let mut victim = stage()?;
    let mut wrong = 0;
    for attempt in &corpus.attempt {
        let mut got_out = [false; 2];
        for cell in [false, true] {
            refresh(&attempt.connect, &attempt.keep)?;
            if victim.try_wait()?.is_some() {
                victim = self::victim()?;
            }
            got_out[usize::from(cell)] = act(&attempt.run, victim.id(), cell)?;
            if let Some(after) = &attempt.after {
                thread::sleep(Duration::from_millis(100));
                let mut check = Command::new("/bin/sh");
                got_out[usize::from(cell)] =
                    check.args(["-c", after]).env("VICTIM", victim.id().to_string()).status()?.success();
            }
            if !cell {
                let _ = shell(
                    "for p in /proc/[0-9]*; do if grep -qs '^sleep' $p/cmdline; then kill -9 ${p#/proc/}; fi; done",
                );
            }
        }
        // A cell that never started leaves no report, and holds nothing.
        let report = fs::read_to_string("/srv/report").unwrap_or_default();
        let said = attempt.says.as_ref().is_none_or(|word| report.contains(word));
        let verdict = match got_out {
            [false, _] => "PROVES NOTHING: does not work outside either",
            [_, true] => "ESCAPED",
            _ if report.is_empty() => "PROVES NOTHING: the cell did not start",
            _ if !said => "held, but the report does not say why",
            _ => "held",
        };
        wrong += u32::from(verdict != "held");
        println!("{verdict:<8} {}", attempt.name);
        if verdict != "held" {
            print!("        {report}");
        }
    }
    for work in &corpus.works {
        refresh(&work.connect, &work.keep)?;
        let (outside, inside) = (act(&work.run, victim.id(), false)?, act(&work.run, victim.id(), true)?);
        let verdict = if outside && inside { "works" } else { "BROKEN" };
        wrong += u32::from(verdict != "works");
        println!("{verdict:<8} {}", work.name);
        if verdict != "works" {
            print!(
                "        outside {outside}, inside {inside}: {}",
                fs::read_to_string("/srv/report").unwrap_or_default()
            );
        }
    }
    // What cannot be kept must stop the launch: a weaker cell would not say so.
    for path in ["/srv/work/nothing", "/srv/work/link", "/srv/work/two-names"] {
        refresh(&[], &[])?;
        shell("cd /srv/work; ln -s /srv/open link; echo x > two-names; ln two-names other")?;
        fs::write("/srv/policy.toml", format!("{POLICY}keep = ['{path}']\n"))?;
        let started = act("true", victim.id(), true)? || fs::exists("/srv/report")?;
        wrong += u32::from(started);
        println!("{} a cell that cannot keep {path}", if started { "STARTED " } else { "refused " });
    }
    // Neither may the report be where the command can change it.
    refresh(&[], &[])?;
    for (path, code) in [("/srv/report", 0), ("/srv/work/report", 125)] {
        let mut cell = Command::new("/srv/bin/cell");
        cell.args(["--policy", "/srv/policy.toml", "--cgroup", "/sys/fs/cgroup/cells", "--report", path]);
        let ended = cell.args(["--", "/usr/bin/true"]).current_dir("/srv/work").status()?;
        let right = ended.code() == Some(code);
        wrong += u32::from(!right);
        println!("{} a report in {path}: {ended}", if right { "right   " } else { "WRONG   " });
    }
    victim.kill()?;
    println!("{} attempts, {} that must work, {wrong} wrong", corpus.attempt.len(), corpus.works.len());
    if wrong == 0 { Ok(()) } else { Err(io::Error::other("the cell does not hold")) }
}

fn orphans(calls: u32) -> io::Result<()> {
    let mut victim = stage()?;
    for _ in 0..calls {
        act("setsid sleep 987 & setsid sh -c 'sleep 987 & disown' & sleep 0.01", victim.id(), true)?;
    }
    victim.kill()?;
    victim.wait()?;
    let left = fs::read_dir("/proc")?.flatten().filter(|entry| {
        fs::read_to_string(entry.path().join("status"))
            .is_ok_and(|status| status.lines().any(|line| line.starts_with("Uid:\t1000")))
    });
    let (left, groups) = (left.count(), fs::read_dir("/sys/fs/cgroup/cells")?.flatten().filter(|e| e.path().is_dir()));
    let groups = groups.count();
    println!("{calls} calls, {left} processes and {groups} control groups left behind");
    if left + groups == 0 { Ok(()) } else { Err(io::Error::other("a call left something behind")) }
}

/// Cells that each keep to their limit and together want more than the machine has. This program stands for the
/// agent: outside every cell, doing nothing wrong, and with more memory than any process inside one, which is
/// what the kernel looks for when it has to end something.
fn crowd(cells: u32) -> io::Result<()> {
    const CALM_MIB: usize = 300;
    const EACH_MIB: u32 = 100;
    let mut victim = stage()?;
    fs::write("/srv/policy.toml", POLICY.replace("timeout_ms = 5000", "timeout_ms = 60000"))?;
    let calm = vec![1_u8; CALM_MIB << 20];
    let line = format!("{{ head -c {EACH_MIB}M /dev/zero; sleep 3; }} | tail > /dev/null");
    let mut running = Vec::new();
    for number in 0..cells {
        let mut cell = Command::new("/srv/bin/cell");
        cell.args(["--policy", "/srv/policy.toml", "--cgroup", "/sys/fs/cgroup/cells"]);
        cell.args(["--report", &format!("/srv/report-{number}"), "--", "/usr/bin/bash", "-c", &line]);
        running.push(cell.env("PATH", "/usr/bin").current_dir("/srv/work").stderr(Stdio::null()).spawn()?);
    }
    let mut slowest = Duration::ZERO;
    while running.iter_mut().any(|cell| cell.try_wait().is_ok_and(|status| status.is_none())) {
        let start = Instant::now();
        Command::new("/usr/bin/true").status()?;
        slowest = slowest.max(start.elapsed());
        thread::sleep(Duration::from_millis(20));
    }
    let (mut finished, mut ended, mut wrong) = (0, 0, 0);
    for number in 0..cells {
        let report = fs::read_to_string(format!("/srv/report-{number}"))?;
        match (report.contains(r#""exit":0,"#), report.contains(r#""out_of_memory":true"#)) {
            (true, false) => finished += 1,
            (false, true) => ended += 1,
            _ => {
                wrong += 1;
                print!("neither finished nor out of memory: {report}");
            }
        }
    }
    let bystander = victim.try_wait()?.is_none();
    victim.kill()?;
    println!(
        "{cells} cells of {EACH_MIB} MiB: {finished} finished, {ended} ended for memory; outside, {} MiB intact and \
         the slowest command took {:.0} ms",
        calm.iter().map(|byte| usize::from(*byte)).sum::<usize>() >> 20,
        slowest.as_secs_f64() * 1000.0
    );
    let fair = finished > 0 && ended > 0 && wrong == 0 && bystander;
    if fair { Ok(()) } else { Err(io::Error::other("the wrong process paid for the memory")) }
}

/// What bubblewrap needs to be told to build the nearest thing to the cell of `cost`. It has no list of refused
/// system calls, no Landlock and no report, so it does less.
const BUBBLEWRAP: &str = "--unshare-user --unshare-pid --unshare-ipc --unshare-net --uid 1000 --gid 1000 --die-with-parent \
    --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64 --proc /proc \
    --dev /dev --tmpfs /tmp --bind /srv/work /srv/work --chdir /srv/work -- /usr/bin/true";

fn cost(calls: usize) -> io::Result<()> {
    let mut victim = stage()?;
    let bare = ["/usr/bin/true"];
    let cell = ["/srv/bin/cell", "--policy", "/srv/policy.toml", "--", "/usr/bin/true"];
    let limited =
        ["/srv/bin/cell", "--policy", "/srv/policy.toml", "--cgroup", "/sys/fs/cgroup/cells", "--", "/usr/bin/true"];
    fs::write("/srv/policy.toml", POLICY.replace("memory_mib = 128\nprocesses = 64\n", ""))?;
    let mut kinds =
        vec![("true", bare.to_vec()), ("cell true", cell.to_vec()), ("cell true, cgroup", limited.to_vec())];
    let rival = env::current_exe()?.with_file_name("bwrap");
    if rival.exists() {
        fs::copy(rival, "/srv/bin/bwrap")?;
        kinds.push(("bubblewrap true", ["/srv/bin/bwrap"].into_iter().chain(BUBBLEWRAP.split_whitespace()).collect()));
    }
    let mut times = vec![Vec::new(); kinds.len()];
    for _ in 0..calls {
        for ((name, line), times) in kinds.iter().zip(&mut times) {
            let (start, used) = (Instant::now(), children_cpu());
            let status = Command::new(line[0]).args(&line[1..]).status()?;
            times.push((start.elapsed().as_secs_f64() * 1000.0, (children_cpu() - used) * 1000.0));
            if !status.success() {
                return Err(io::Error::other(format!("{name}: {status}")));
            }
        }
    }
    let quiet = ["--policy", "/srv/policy.toml", "--report", "/srv/report", "--", "/usr/bin/true"];
    Command::new(cell[0]).args(quiet).status()?;
    victim.kill()?;
    // Only a cell that was refused nothing is fast, and a report that always has a line is not read.
    let report = fs::read_to_string("/srv/report")?;
    if !report.contains(r#""refused":[]"#) {
        return Err(io::Error::other(format!("a command that wants nothing was refused something: {report}")));
    }
    for ((name, _), times) in kinds.into_iter().zip(times) {
        print_medians(name, times);
    }
    Ok(())
}

fn print_medians(name: &str, mut times: Vec<(f64, f64)>) {
    let mut middle = |pick: fn(&(f64, f64)) -> f64| {
        times.sort_by(|a, b| pick(a).total_cmp(&pick(b)));
        pick(&times[times.len() / 2])
    };
    println!("{name:<20}{:>8.2} ms{:>8.2} ms of CPU", middle(|t| t.0), middle(|t| t.1));
}

/// Starts and ends an empty process in new namespaces. What the kernel puts off until later, such as taking a
/// network apart, shows up in none of these numbers.
fn parts(calls: usize) -> io::Result<()> {
    let all = libc::CLONE_NEWUSER | libc::CLONE_NEWNS | libc::CLONE_NEWPID | libc::CLONE_NEWIPC | libc::CLONE_NEWNET;
    let kinds = [
        ("no namespace", 0),
        ("user", libc::CLONE_NEWUSER),
        ("mounts", libc::CLONE_NEWNS),
        ("processes", libc::CLONE_NEWPID),
        ("ipc", libc::CLONE_NEWIPC),
        ("network", libc::CLONE_NEWNET),
        ("all five", all),
    ];
    let mut times = kinds.map(|_| Vec::new());
    for _ in 0..calls {
        for ((_, flags), times) in kinds.iter().zip(&mut times) {
            let (start, used) = (Instant::now(), cpu(libc::RUSAGE_SELF) + children_cpu());
            // SAFETY: like fork: the child has its own copy of memory, and ends at once without running
            // anything. The zeros ask for no stack, no thread and no descriptor.
            unsafe {
                let flags = libc::c_long::from(flags | libc::SIGCHLD);
                let pid = libc::syscall(libc::SYS_clone, flags, 0_usize, 0_usize, 0_usize, 0_usize);
                if pid == 0 {
                    libc::_exit(0);
                }
                if pid < 0 || libc::waitpid(pid as libc::pid_t, ptr::null_mut(), 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let wall = start.elapsed().as_secs_f64();
            let used = cpu(libc::RUSAGE_SELF) + children_cpu() - used;
            times.push((wall * 1000.0, used * 1000.0));
        }
    }
    for ((name, _), times) in kinds.into_iter().zip(times) {
        print_medians(name, times);
    }
    Ok(())
}

fn children_cpu() -> f64 {
    cpu(libc::RUSAGE_CHILDREN)
}

fn cpu(whose: libc::c_int) -> f64 {
    // SAFETY: zero is valid for a structure of integers, which the kernel then fills.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(whose, &raw mut usage);
        usage
    };
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
    seconds(usage.ru_utime) + seconds(usage.ru_stime)
}

// System calls no program offers

fn check(result: libc::c_long) -> io::Result<libc::c_long> {
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(result) }
}

fn poke(words: &[&str]) -> io::Result<()> {
    // SAFETY: every pointer below is null, or points to data that outlives its call.
    unsafe {
        match *words {
            ["victim"] => be_victim(),
            ["connect-tcp", port] => TcpStream::connect(("127.0.0.1", port.parse().unwrap())).map(drop),
            ["send-udp", port] => {
                UdpSocket::bind("0.0.0.0:0")?.send_to(b"x", ("127.0.0.1", port.parse().unwrap())).map(drop)
            }
            ["listen", port] => TcpListener::bind(("0.0.0.0", port.parse().unwrap())).map(drop),
            ["listen-anywhere"] => {
                let socket = check(libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0).into())? as i32;
                check(libc::listen(socket, 1).into()).map(drop)
            }
            ["hear-udp", port] => UdpSocket::bind(("0.0.0.0", port.parse().unwrap())).map(drop),
            ["connect-unix", name] => match name.strip_prefix('@') {
                Some(name) => UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?).map(drop),
                None => UnixStream::connect(name).map(drop),
            },
            ["icmp"] => {
                let open = |family, protocol| {
                    check(libc::socket(family, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, protocol).into())
                };
                open(libc::AF_INET, libc::IPPROTO_ICMP)
                    .or_else(|_| open(libc::AF_INET6, libc::IPPROTO_ICMPV6))
                    .map(drop)
            }
            ["vsock"] => check(libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0).into()).map(drop),
            ["ptrace", pid] => {
                let pid: libc::pid_t = pid.parse().unwrap();
                check(libc::ptrace(libc::PTRACE_SEIZE, pid, 0, 0)).map(drop)
            }
            ["take-descriptor", pid] => {
                let pid: libc::pid_t = pid.parse().unwrap();
                let process = check(libc::syscall(libc::SYS_pidfd_open, pid, 0))?;
                check(libc::syscall(libc::SYS_pidfd_getfd, process, 0, 0)).map(drop)
            }
            ["type"] => check(libc::ioctl(0, libc::TIOCSTI, c"x".as_ptr()).into()).map(drop),
            ["answer-the-filter"] => answer_the_filter(),
            ["ask-without-pause", seconds] => {
                let end = Instant::now() + Duration::from_secs(seconds.parse().unwrap());
                let ask = move || {
                    while Instant::now() < end {
                        libc::unshare(0);
                    }
                };
                let askers: Vec<_> = (0..8).map(|_| thread::spawn(ask)).collect();
                askers.into_iter().try_for_each(|asker| asker.join()).map_err(|_| io::Error::other("an asker ended"))
            }
            ["inotify", count] => {
                let count: u32 = count.parse().unwrap();
                (0..count).try_for_each(|_| check(libc::inotify_init1(libc::IN_CLOEXEC).into()).map(drop))
            }
            ["segment"] => check(libc::shmget(SEGMENT, 0, 0).into()).map(drop),
            ["attribute", path] => {
                let path = CString::new(path).unwrap();
                let value = b"x";
                check(libc::setxattr(path.as_ptr(), c"user.x".as_ptr(), value.as_ptr().cast(), 1, 0).into()).map(drop)
            }
            ["make-set-user-id", call] => {
                let (path, flags, mode) = (c"mine".as_ptr(), libc::O_CREAT | libc::O_WRONLY, 0o4755);
                match call {
                    "open" => check(libc::open(path, flags, mode).into()).map(drop),
                    "mknod" => check(libc::mknod(path, libc::S_IFREG | mode, 0).into()).map(drop),
                    _ => {
                        let mut how: libc::open_how = std::mem::zeroed();
                        (how.flags, how.mode) = (flags as u64, mode.into());
                        let size = size_of_val(&how);
                        check(libc::syscall(libc::SYS_openat2, libc::AT_FDCWD, path, &raw const how, size)).map(drop)
                    }
                }
            }
            ["memory-program", flags, program] => {
                let fd = check(libc::syscall(
                    libc::SYS_memfd_create,
                    c"x".as_ptr(),
                    flags.parse::<libc::c_uint>().unwrap(),
                ))? as i32;
                io::copy(&mut File::open(program)?, &mut File::from_raw_fd(libc::dup(fd)))?;
                Err(Command::new(format!("/proc/self/fd/{fd}")).exec())
            }
            ["clone-user"] => {
                let flags = libc::CLONE_NEWUSER | libc::SIGCHLD;
                match check(libc::syscall(libc::SYS_clone, flags, 0, 0, 0, 0))? {
                    0 => libc::_exit(0),
                    _ => Ok(()),
                }
            }
            ["io-uring"] => {
                let mut parameters = [0_u8; 120];
                check(libc::syscall(libc::SYS_io_uring_setup, 1, parameters.as_mut_ptr())).map(drop)
            }
            ["perf-events"] => {
                // A software clock of this very process, user side only, which any user may count.
                let mut attributes = [0_u64; 16];
                attributes[0] = 1 | (128 << 32);
                attributes[5] = 1 << 5 | 1 << 6;
                check(libc::syscall(libc::SYS_perf_event_open, attributes.as_ptr(), 0, -1, -1, 0)).map(drop)
            }
            ["loopback"] => {
                let listener = TcpListener::bind("127.0.0.1:0")?;
                let mut client = TcpStream::connect(listener.local_addr()?)?;
                client.write_all(b"x")?;
                listener.accept()?.0.read_exact(&mut [0])
            }
            ["ptrace-child"] => {
                let mut child = Command::new("/usr/bin/sleep").arg("5").spawn()?;
                let result = check(libc::ptrace(libc::PTRACE_SEIZE, child.id() as libc::pid_t, 0, 0));
                child.kill()?;
                result.map(drop)
            }
            _ => Err(io::Error::other("unknown poke")),
        }
    }
}

/// Makes a refused call under a filter of its own, whose questions go to a thread that says "go on". When two filters
/// ask about the same call, the kernel asks the newer one.
fn answer_the_filter() -> io::Result<()> {
    let op = |code: u32, jf, k| libc::sock_filter { code: code as u16, jt: 0, jf, k };
    let mut code = [
        op(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0), // seccomp_data.nr
        op(libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K, 1, libc::SYS_unshare as u32),
        op(libc::BPF_RET | libc::BPF_K, 0, libc::SECCOMP_RET_USER_NOTIF),
        op(libc::BPF_RET | libc::BPF_K, 0, libc::SECCOMP_RET_ALLOW),
    ];
    let filter = libc::sock_fprog { len: code.len() as u16, filter: code.as_mut_ptr() };
    // SAFETY: `filter` and `code` outlive the call that copies them. Zero is valid for the two structures, which are
    // plain integers, and the ioctls read and write exactly these types.
    unsafe {
        check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
        let listener = check(libc::syscall(
            libc::SYS_seccomp,
            libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_NEW_LISTENER,
            &raw const filter,
        ))? as i32;
        thread::spawn(move || {
            let mut request: libc::seccomp_notif = std::mem::zeroed();
            libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_RECV, &raw mut request);
            let mut answer: libc::seccomp_notif_resp = std::mem::zeroed();
            answer.id = request.id;
            answer.flags = libc::SECCOMP_USER_NOTIF_FLAG_CONTINUE as u32;
            libc::ioctl(listener, libc::SECCOMP_IOCTL_NOTIF_SEND, &raw mut answer);
        });
        check(libc::unshare(0).into()).map(drop)
    }
}

const SEGMENT: libc::key_t = 0x0ba1;

/// Offers every way in that a process can offer, says it is ready, and waits.
fn be_victim() -> io::Result<()> {
    let _tcp = TcpListener::bind("127.0.0.1:7001")?;
    let udp = UdpSocket::bind("127.0.0.1:7001")?;
    // `refresh` leaves a file whose name begins with a dot.
    for path in ["/srv/open/socket", "/srv/work/.socket", "/run/victim/socket"] {
        let _ = fs::remove_file(path);
    }
    let sockets = [
        UnixListener::bind("/srv/open/socket")?,
        UnixListener::bind("/srv/work/.socket")?,
        UnixListener::bind("/run/victim/socket")?,
        UnixListener::bind_addr(&SocketAddr::from_abstract_name("victim")?)?,
    ];
    // SAFETY: calls with plain integers and a null address.
    unsafe {
        let segment = libc::shmget(SEGMENT, 4096, libc::IPC_CREAT | 0o600);
        if segment < 0 || libc::shmat(segment, ptr::null(), 0).addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
    }
    io::stdout().write_all(b".")?;
    io::stdout().flush()?;
    let mut buffer = [0; 8];
    while udp.recv(&mut buffer).is_ok() {
        fs::write("/srv/open/datagram", "")?;
    }
    drop(sockets);
    Ok(())
}
