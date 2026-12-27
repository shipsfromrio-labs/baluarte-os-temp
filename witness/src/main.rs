//! Says which programs run that are not part of the system, one line of JSON for each, on its output.
//!
//! Everything the image ships is in `/usr`, on a disk that the kernel checks block by block. Whatever else runs was
//! brought by a session or by somebody who got in, and this is the record of it. The kernel leaves out the programs
//! in `/usr` before this process hears of them, so an ordinary command costs next to nothing.
//!
//! It is a record and not a wall. It does not see code that an interpreter reads from a file, nor a program handed
//! to the dynamic loader, nor what root hides by mounting another folder over `/usr`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Serialize;

const BUFFER: &str = "/sys/kernel/tracing/instances/witness";
const EVENT: &str = "events/sched/sched_process_exec";
const NOT_OURS: &str = r#"!(filename ~ "/usr/*") && !(filename ~ "/bin/*")"#;
/// A build runs hundreds of programs that it made itself. Each is told once, until this many have been.
const REMEMBERED: usize = 4096;

#[derive(Debug, PartialEq, Eq, Hash, Serialize)]
struct Seen {
    program: String,
    /// The control group, which names the service or the cell. Missing, like the user, when the program has
    /// ended before anybody could ask.
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user: Option<u32>,
}

fn main() -> ExitCode {
    match watch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("witness: {error}");
            ExitCode::FAILURE
        }
    }
}

fn watch() -> io::Result<()> {
    let system = fs::metadata("/usr")?.dev();
    let folder = Path::new(BUFFER);
    if !folder.exists() {
        fs::create_dir(folder)?;
    }
    fs::write(folder.join("buffer_size_kb"), "64")?;
    fs::write(folder.join(EVENT).join("filter"), NOT_OURS)?;
    fs::write(folder.join(EVENT).join("enable"), "1")?;

    let mut told = HashSet::new();
    for line in BufReader::new(File::open(folder.join("trace_pipe"))?).split(b'\n') {
        let line = String::from_utf8_lossy(&line?).into_owned();
        let text = if let Some((name, pid)) = parse(&line) {
            let Some(seen) = look(name, pid, system) else { continue };
            let text = serde_json::to_string(&seen)?;
            if told.len() == REMEMBERED {
                told.clear();
            }
            if !told.insert(seen) {
                continue;
            }
            text
        } else if line.contains("LOST") {
            // More at once than the buffer holds. Silence would look like nothing had run.
            serde_json::json!({ "lost": line.trim() }).to_string()
        } else {
            continue;
        };
        writeln!(io::stdout(), "{text}")?;
    }
    Ok(())
}

/// The name a program was started by, and its process. A name may hold anything, also ` pid=`, so the last one counts.
fn parse(line: &str) -> Option<(&str, Option<u32>)> {
    let (_, event) = line.split_once(": sched_process_exec: filename=")?;
    // A name with a line break ends early. It is told as far as it goes.
    let Some((name, rest)) = event.rsplit_once(" pid=") else { return Some((event, None)) };
    Some((name, rest.split(' ').next().and_then(|pid| pid.parse().ok())))
}

/// What there is to say about a program, or `None` when it is one of the system's after all.
fn look(name: &str, pid: Option<u32>, system: u64) -> Option<Seen> {
    let process = PathBuf::from(format!("/proc/{}", pid.unwrap_or_default()));
    let by_descriptor = name.starts_with("/proc/self/fd/") || name.starts_with("/dev/fd/");
    let program = match name.strip_prefix('/') {
        _ if by_descriptor => fs::read_link(process.join("exe")).ok(),
        Some(_) => Some(PathBuf::from(name)),
        None => fs::read_link(process.join("cwd")).ok().map(|folder| folder.join(name.trim_start_matches("./"))),
    };
    let program = program.unwrap_or_else(|| PathBuf::from(name));
    // The process may see other folders than we do. Once it has ended, ours are what is left to look in.
    let own = process.join("root").join(program.strip_prefix("/").unwrap_or(&program));
    let device = fs::metadata(own).or_else(|_| fs::metadata(&program)).map(|file| file.dev());
    if device.is_ok_and(|device| device == system) {
        return None;
    }
    let group = fs::read_to_string(process.join("cgroup")).ok();
    let status = fs::read_to_string(process.join("status")).ok();
    let user =
        |status: String| status.lines().find_map(|line| line.strip_prefix("Uid:\t")?.split('\t').next()?.parse().ok());
    Some(Seen {
        program: program.to_string_lossy().into_owned(),
        group: group.and_then(|group| Some(group.trim().strip_prefix("0::")?.to_owned())),
        user: status.and_then(user),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_whatever_is_in_it() {
        let line = |name: &str| {
            format!("   my-tool-78  [001] .....  5.2: sched_process_exec: filename={name} pid=78 old_pid=78")
        };
        for name in ["/var/planted", "./here", "/run/with space", "/run/a pid=1 old_pid=1"] {
            assert_eq!(parse(&line(name)), Some((name, Some(78))));
        }
        assert_eq!(parse("  sh-9 [000] ..... 5.2: sched_process_exec: filename=/var/two"), Some(("/var/two", None)));
        assert_eq!(parse("CPU:0 [LOST 12 EVENTS]"), None);
    }

    #[test]
    fn a_program_on_the_disk_of_the_system_is_not_told() {
        let me = std::env::current_exe().unwrap();
        let (name, pid) = (me.to_str().unwrap(), Some(std::process::id()));
        let here = fs::metadata(&me).unwrap().dev();
        assert_eq!(look(name, pid, here), None);
        assert_eq!(look("/proc/self/fd/9", pid, here), None);
        assert_eq!(look(name, pid, here + 1).unwrap().program, name);
        assert_eq!(look("/proc/self/fd/9", pid, here + 1).unwrap().program, name);
    }

    #[test]
    fn a_program_that_has_ended_is_still_told() {
        let seen = look("/nowhere/gone", None, 0).unwrap();
        assert_eq!(seen, Seen { program: "/nowhere/gone".into(), group: None, user: None });
    }
}
