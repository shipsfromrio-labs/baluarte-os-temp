//! `compose up|show|down|list` makes a box of each service in a `compose.yaml`, the file of Docker Compose.
//!
//! It asks `baluarte box` for all that it does, one command after the other, and `show` prints these commands. So there
//! is nothing here that a person could not do, and a box from here is like any other. What belongs to a project is
//! written next to each of its boxes. A second `up` leaves alone whatever the file still says in the same way.

mod plan;
mod text;
mod yaml;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{self, IsTerminal, Write as _};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use std::{env, fs, thread};

use crate::plan::{Plan, Service};
use crate::text::Variables;

type Result<T> = std::result::Result<T, String>;

const BOX: &str = "/usr/lib/baluarte/commands/box";
/// What each box is. `project` names the project and the service, and `made` is what the last `up` read about it.
const STATE: &str = "/var/lib/baluarte/box";
const VOLUMES: &str = "/var/lib/baluarte/volume";
const FILES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];
/// How long `up` looks at what it started.
const FIRST_MOMENTS: Duration = Duration::from_secs(3);
const USAGE: &str = "\
Usage: baluarte compose <command> [FOLDER or FILE]
  show              what `up` would do, as commands of `baluarte box`; it changes nothing
  up [--build]      makes a box of each service in compose.yaml, or changes the ones that are there, and starts them;
                    with --build those from a Dockerfile are made again
  down [--volumes] [--yes]
                    deletes these boxes; their volumes stay, unless you say so
  list              the projects on this machine";

fn main() -> ExitCode {
    let mut words: Vec<String> = env::args().skip(1).collect();
    let mut option = |name: &str| {
        let before = words.len();
        words.retain(|word| word != name);
        words.len() < before
    };
    let (volumes, yes, build) = (option("--volumes"), option("--yes"), option("--build"));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let place = || words.get(1).copied().unwrap_or(".");
    let result = match words.as_slice() {
        ["show"] | ["show", _] if !volumes && !yes => show(place(), build),
        ["up"] | ["up", _] if !volumes && !yes => up(place(), build),
        ["down"] | ["down", _] if !build => down(place(), volumes, yes),
        ["list"] if !volumes && !yes && !build => {
            list();
            Ok(())
        }
        [] | ["help" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("baluarte compose: {error}");
            ExitCode::FAILURE
        }
    }
}

/// One command of `baluarte box`, and what it reads.
#[derive(Debug, PartialEq, Eq)]
struct Step {
    words: Vec<String>,
    input: Option<Vec<u8>>,
}

fn step<const N: usize>(words: [&str; N]) -> Step {
    Step { words: words.map(str::to_owned).to_vec(), input: None }
}

/// Some box of the machine, from a project or not.
#[derive(Default)]
struct Known {
    project: String,
    service: String,
    source: String,
    /// What it was made with, if that was a Dockerfile, with a zero byte after each word.
    how: String,
    made: String,
}

fn known() -> BTreeMap<String, Known> {
    let folders = fs::read_dir(STATE).into_iter().flatten().flatten().map(|entry| entry.path());
    let one = |folder: PathBuf| {
        let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap_or_default();
        let owner = read("project");
        let (project, service) = owner.split_once('\n').unwrap_or_default();
        let known = Known {
            project: project.to_owned(),
            service: service.trim_end().to_owned(),
            source: read("source").trim_end().to_owned(),
            how: read("how"),
            made: read("made"),
        };
        Some((folder.file_name()?.to_str()?.to_owned(), known))
    };
    folders.filter_map(one).collect()
}

/// The name of the box of each service, in the order of the plan. A box that is there already keeps its name.
fn names(plan: &Plan, known: &BTreeMap<String, Known>) -> Vec<String> {
    let owned = |service: &Service| {
        known.iter().find(|(_, one)| one.project == plan.project && one.service == service.name).map(|(name, _)| name)
    };
    let mut taken: Vec<String> = known.keys().cloned().collect();
    let mut found = Vec::new();
    for service in &plan.services {
        if let Some(name) = owned(service) {
            found.push(name.clone());
            continue;
        }
        let letters = service.name.to_lowercase().replace(|letter: char| !letter.is_ascii_alphanumeric(), "-");
        let letters = letters.trim_start_matches(|letter: char| !letter.is_ascii_alphabetic());
        let base = if letters.is_empty() { "box" } else { letters };
        let short = |length: usize| base[..base.len().min(length)].trim_end_matches('-').to_owned();
        let more = (2..).map(|number: usize| {
            let end = format!("-{number}");
            short(12 - end.len()) + &end
        });
        let name = std::iter::once(short(12)).chain(more).find(|name| !taken.contains(name)).unwrap_or_default();
        taken.push(name.clone());
        found.push(name);
    }
    found
}

/// What a new box of this service needs, without the ways to others, which have to be there first.
fn settings(service: &Service, name: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    if !service.variables.is_empty() {
        let mut step = step(["variables", name]);
        step.input =
            Some(service.variables.iter().flat_map(|(key, value)| format!("{key}={value}\0").into_bytes()).collect());
        steps.push(step);
    }
    let read_only = |mut step: Step, only_read: bool| {
        step.words.extend(only_read.then(|| "--read-only".to_owned()));
        step
    };
    for (volume, inside, only_read) in &service.volumes {
        steps.push(read_only(step(["volume", name, volume, inside]), *only_read));
    }
    for (folder, inside, only_read) in &service.shares {
        steps.push(read_only(step(["share", name, &folder.to_string_lossy(), "--as", inside]), *only_read));
    }
    steps.extend(service.ports.iter().map(|port| step(["publish", name, port])));
    if !service.limits.is_empty() {
        let mut step = step(["limit", name]);
        step.words.extend(service.limits.iter().cloned());
        steps.push(step);
    }
    // The name of the box needs no other one.
    steps.extend(service.aliases.iter().filter(|alias| *alias != name).map(|alias| step(["alias", name, alias])));
    steps
}

/// All that `up` does for one service.
struct Work {
    name: String,
    /// The box from the image, which can take long and fail.
    first: Vec<Step>,
    /// What it is, if that is something else than before.
    then: Vec<Step>,
    ways: Vec<Step>,
    service: Option<Step>,
    made: String,
}

/// With `build` even a box that is there is made from its Dockerfile again.
fn work(plan: &Plan, known: &BTreeMap<String, Known>, build: bool) -> Vec<Work> {
    let names = names(plan, known);
    let name_of = |wanted: &str| {
        let place = plan.services.iter().position(|service| service.name == wanted).unwrap_or_default();
        names[place].as_str()
    };
    let one = |(service, name): (&Service, &String)| {
        let there = known.get(name);
        let how: String = service.how.iter().map(|word| format!("{word}\0")).collect();
        let is_same = |there: &Known| {
            there.source == service.image && there.how == how && !(build && service.image.starts_with('/'))
        };
        let from = |verb: &str| {
            let mut step = step([verb, name, "--from", &service.image]);
            step.words.extend(service.how.iter().cloned());
            step
        };
        let first = match there {
            None => vec![from("create")],
            Some(there) if is_same(there) => Vec::new(),
            Some(_) => vec![from("renew")],
        };
        let mut then = vec![step(["plain", name, &plan.project, &service.name])];
        then.extend(settings(service, name));
        let ways = plan.reached(service).into_iter().map(|other| step(["reach", name, name_of(other)])).collect();
        let mut start = step(["service", name]);
        start.words.extend(service.start.iter().cloned());
        let mut work = Work { name: name.clone(), first, then, ways, service: Some(start), made: String::new() };
        work.made = work.description();
        if there.is_some_and(|there| there.made == work.made) {
            (work.then, work.ways, work.service) = (Vec::new(), Vec::new(), None);
        }
        work
    };
    plan.services.iter().zip(&names).map(one).collect()
}

impl Work {
    /// Everything about the box but its image, as one text. It has the values of its variables, and only root reads it.
    fn description(&self) -> String {
        let mut text = String::new();
        for step in self.then.iter().chain(&self.ways).chain(&self.service) {
            let input = step.input.as_deref().map(String::from_utf8_lossy).unwrap_or_default();
            let _ = writeln!(text, "{:?} {input:?}", step.words);
        }
        text
    }
}

fn file(place: &str) -> Result<PathBuf> {
    let place = fs::canonicalize(place).map_err(|error| format!("{place}: {error}"))?;
    if !place.is_dir() {
        return Ok(place);
    }
    let found = FILES.iter().map(|name| place.join(name)).find(|file| file.is_file());
    found.ok_or_else(|| format!("there is no {} in {}", FILES[0], place.display()))
}

/// Those of `.env`, and before them those of whoever runs this.
fn variables(folder: &Path) -> Variables {
    let mut variables = Variables::default();
    if let Ok(more) = fs::read_to_string(folder.join(".env")) {
        variables.values.extend(text::environment(&more));
    }
    let own = env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
    variables.values.extend(own);
    variables
}

fn read(place: &str) -> Result<Plan> {
    let file = file(place)?;
    let error = |error: String| format!("{}: {error}", file.display());
    let folder = file.parent().unwrap_or(Path::new("/"));
    let content = fs::read_to_string(&file).map_err(|what| error(what.to_string()))?;
    let mut plan = yaml::read(&content).and_then(|node| plan::make(&node, folder, variables(folder))).map_err(error)?;
    if let Some(more) =
        FILES.iter().map(|name| name.replace(".y", ".override.y")).find(|name| folder.join(name).exists())
    {
        plan.notes.push(format!("{more} is not read: only one file counts"));
    }
    Ok(plan)
}

fn need_root() -> Result<()> {
    // The state of the boxes is for root alone. That is what this needs, whoever runs it.
    let root = fs::read_to_string("/proc/self/status").is_ok_and(|status| {
        status
            .lines()
            .any(|line| line.strip_prefix("Uid:").is_some_and(|ids| ids.split_whitespace().nth(1) == Some("0")))
    });
    root.then_some(()).ok_or_else(|| "this needs root: run0 baluarte compose ...".into())
}

fn show(place: &str, build: bool) -> Result<()> {
    let plan = read(place)?;
    let work = work(&plan, &known(), build);
    say(&plan);
    if need_root().is_err() {
        eprintln!("- without root this cannot tell what is there already in the same way");
    }
    println!("# project {}", plan.project);
    for (work, service) in work.iter().zip(&plan.services) {
        if work.first.is_empty() && work.service.is_none() {
            println!("# {} is as the file says", work.name);
        }
        for step in work.first.iter().chain(&work.then) {
            match step.words[0].as_str() {
                // This only makes room for what follows.
                "plain" => {}
                // Without their values, which can be secret.
                "variables" => {
                    for (variable, _) in &service.variables {
                        println!("baluarte box set {} {variable}", work.name);
                    }
                }
                _ => println!("{}", line(step)),
            }
        }
    }
    for step in work.iter().flat_map(|work| &work.ways).chain(work.iter().filter_map(|work| work.service.as_ref())) {
        println!("{}", line(step));
    }
    Ok(())
}

/// A command as somebody would write it in a shell.
fn line(step: &Step) -> String {
    let mut line = String::from("baluarte box");
    for word in &step.words {
        let simple = |letter: char| letter.is_ascii_alphanumeric() || "-_./:=@%+,".contains(letter);
        line.push(' ');
        if !word.is_empty() && word.chars().all(simple) {
            line += word;
        } else {
            line += &format!("'{}'", word.replace('\'', "'\\''"));
        }
    }
    line
}

fn say(plan: &Plan) {
    for note in &plan.notes {
        eprintln!("- {note}");
    }
}

fn up(place: &str, build: bool) -> Result<()> {
    need_root()?;
    let plan = read(place)?;
    say(&plan);
    let known = known();
    let work = work(&plan, &known, build);
    // Whatever can fail for a reason outside comes before anything stops.
    for work in &work {
        work.first.iter().try_for_each(run)?;
    }
    for work in &work {
        work.then.iter().try_for_each(run)?;
    }
    for work in &work {
        work.ways.iter().try_for_each(run)?;
    }
    for work in &work {
        let Some(service) = &work.service else {
            println!("{} is as the file says", work.name);
            let unit = format!("baluarte-box@{}.service", work.name);
            let _ = Command::new("systemctl").args(["start", "--no-block", &unit]).status();
            continue;
        };
        run(service)?;
        // Last, so that an `up` that did not get here is done again by the next one.
        write(&Path::new(STATE).join(&work.name).join("made"), &work.made).map_err(|error| error.to_string())?;
    }
    how_they_are(&work);
    for (name, one) in &known {
        if one.project == plan.project && work.iter().all(|work| work.name != *name) {
            println!("{name} is not in the file any more. To delete it: baluarte box remove {name}");
        }
    }
    println!("What they say: journalctl -f -u 'baluarte-box@*'");
    Ok(())
}

/// Says of each box whether its program stays. Most of those that cannot work end in their first moments.
fn how_they_are(work: &[Work]) {
    if work.iter().any(|work| work.service.is_some()) {
        thread::sleep(FIRST_MOMENTS);
    }
    for work in work {
        let unit = format!("baluarte-box@{}.service", work.name);
        let show = ["show", "--property=ActiveState,SubState,NRestarts", &unit];
        let output = Command::new("systemctl").args(show).output().map(|output| output.stdout).unwrap_or_default();
        println!("{} {}", work.name, state(&String::from_utf8_lossy(&output)));
    }
}

/// What the lines of `systemctl show` mean for whoever waits for the program.
fn state(shown: &str) -> &'static str {
    let is = |name: &str, value: &str| {
        shown.lines().filter_map(|line| line.split_once('=')).any(|(left, right)| left == name && right == value)
    };
    match (is("ActiveState", "active"), is("NRestarts", "0")) {
        (true, true) => "is on",
        (true, false) => "is on, after it ended and started again",
        (false, _) if is("SubState", "auto-restart") => "ended, and starts again until it works",
        (false, _) if is("ActiveState", "activating") => "is starting",
        (false, _) => "is off",
    }
}

/// A file that only root reads, whole or not at all.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension("new");
    let _ = fs::remove_file(&new);
    let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
    file.write_all(text.as_bytes())?;
    fs::rename(new, path)
}

fn run(step: &Step) -> Result<()> {
    let failed = |what: String| format!("{}: {what}", line(step));
    let mut command = Command::new(BOX);
    // What a box counts from its next start is no news here, as they all start at the end.
    command.args(&step.words).stdin(if step.input.is_some() { Stdio::piped() } else { Stdio::null() });
    if !matches!(step.words[0].as_str(), "create" | "renew") {
        command.stdout(Stdio::null());
    }
    let mut child = command.spawn().map_err(|error| failed(error.to_string()))?;
    if let (Some(input), Some(mut pipe)) = (&step.input, child.stdin.take()) {
        pipe.write_all(input).map_err(|error| failed(error.to_string()))?;
    }
    let status = child.wait().map_err(|error| failed(error.to_string()))?;
    if status.success() { Ok(()) } else { Err(failed("this did not work, and the rest was not done".into())) }
}

fn down(place: &str, volumes: bool, yes: bool) -> Result<()> {
    need_root()?;
    // Not `read`: one that cannot be boxes any more, for whatever reason, still has to go.
    let file = file(place)?;
    let content = fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let node = yaml::read(&content).map_err(|error| format!("{}: {error}", file.display()))?;
    let folder = file.parent().unwrap_or(Path::new("/"));
    let project = plan::project(&node, folder, &mut variables(folder))?;
    let boxes: Vec<String> =
        known().into_iter().filter(|(_, one)| one.project == project).map(|(name, _)| name).collect();
    let start = format!("{project}.");
    let folders = fs::read_dir(VOLUMES).into_iter().flatten().flatten();
    let own = folders.filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| name.starts_with(&start));
    let own: Vec<String> = own.collect();
    if boxes.is_empty() && !(volumes && !own.is_empty()) {
        return Err(format!("there is nothing of the project {project}"));
    }
    println!("This deletes the boxes {} with all that is in them.", boxes.join(" "));
    for name in &boxes {
        // An image says which of its folders matter. Whoever wrote the file may not have known.
        let kept = fs::read_to_string(Path::new(STATE).join(name).join("kept")).unwrap_or_default();
        let held = fs::read_to_string(Path::new(STATE).join(name).join("volumes")).unwrap_or_default();
        let lost = kept.lines().filter(|folder| held.lines().all(|line| line.rsplit('\t').next() != Some(folder)));
        for folder in lost {
            println!("Its image keeps files in {folder} of {name}, which is no volume, so they go too.");
        }
    }
    match (own.is_empty(), volumes) {
        (true, _) => {}
        (false, true) => println!("And these volumes: {}", own.join(" ")),
        (false, false) => println!("These volumes stay: {}", own.join(" ")),
    }
    if !yes {
        if !io::stdin().is_terminal() {
            return Err("say --yes".into());
        }
        print!("The name of the project again: ");
        let mut answer = String::new();
        let _ = io::stdout().flush();
        io::stdin().read_line(&mut answer).map_err(|error| error.to_string())?;
        if answer.trim() != project {
            return Err("nothing was deleted".into());
        }
    }
    boxes.iter().try_for_each(|name| run(&step(["remove", name, "--yes"])))?;
    if volumes {
        own.iter().try_for_each(|name| run(&step(["volumes", "--remove", name])))?;
    }
    Ok(())
}

fn list() {
    let mut projects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, one) in known() {
        if !one.project.is_empty() {
            projects.entry(one.project).or_default().push(format!("{} ({name})", one.service));
        }
    }
    for (project, services) in projects {
        println!("{project}: {}", services.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_ends_is_not_called_on() {
        let shown = |active, sub, again| state(&format!("NRestarts={again}\nActiveState={active}\nSubState={sub}\n"));
        assert_eq!(shown("active", "running", 0), "is on");
        assert_eq!(shown("active", "running", 10), "is on, after it ended and started again");
        assert_eq!(shown("activating", "auto-restart", 1), "ended, and starts again until it works");
        assert_eq!(shown("activating", "start", 0), "is starting");
        assert_eq!(state(""), "is off");
    }

    fn plan(file: &str) -> Plan {
        plan::make(&yaml::read(file).unwrap(), Path::new("/srv/blog"), Variables::default()).unwrap()
    }

    fn owned(project: &str, service: &str, source: &str) -> Known {
        Known { project: project.into(), service: service.into(), source: source.into(), ..Known::default() }
    }

    const FILE: &str = "services: {web: {image: a.b/web, command: x, \
                        environment: {A: \"it's\"}, ports: [\"80:8080\"]}, \
                        db: {image: a.b/db, volumes: [\"d:/data\"], mem_limit: 1g}}\nvolumes: {d: }\n";

    #[test]
    fn a_project_is_a_row_of_commands() {
        let work = work(&plan(FILE), &BTreeMap::new(), false);
        let lines = |steps: &[Step]| steps.iter().map(line).collect::<Vec<_>>();
        let [web, db] = work.as_slice() else { panic!("{}", work.len()) };
        assert_eq!(lines(&web.first), ["baluarte box create web --from a.b/web"]);
        let then =
            ["plain web blog web", "variables web", "publish web 80:8080"].map(|text| format!("baluarte box {text}"));
        assert_eq!(lines(&web.then), then);
        assert_eq!(web.then[1].input.as_deref(), Some(b"A=it's\0".as_slice()));
        assert_eq!(lines(&web.ways), ["baluarte box reach web db"]);
        assert_eq!(line(web.service.as_ref().unwrap()), "baluarte box service web --arguments -- x");
        let then = ["plain db blog db", "volume db blog.d /data", "limit db --memory 1024M"];
        assert_eq!(lines(&db.then), then.map(|text| format!("baluarte box {text}")));
        assert_eq!(line(&step(["a", "", "b c", "it's"])), r"baluarte box a '' 'b c' 'it'\''s'");
    }

    #[test]
    fn what_is_as_the_file_says_stays_alone() {
        let all = work(&plan(FILE), &BTreeMap::new(), false);
        let mut known = BTreeMap::new();
        for (work, source) in all.iter().zip(["a.b/web", "a.b/older"]) {
            let made = work.made.clone();
            known.insert(work.name.clone(), Known { made, ..owned("blog", &work.name, source) });
        }
        let again = work(&plan(FILE), &known, false);
        assert!(again.iter().all(|work| work.then.is_empty() && work.ways.is_empty() && work.service.is_none()));
        assert!(again[0].first.is_empty());
        assert_eq!(line(&again[1].first[0]), "baluarte box renew db --from a.b/db");
        let other = work(&plan(&FILE.replace("it's", "else")), &known, false);
        assert!(other[0].service.is_some() && other[1].service.is_none());
    }

    #[test]
    fn a_dockerfile_counts_again_when_somebody_says_so() {
        let plan = |arg: &str| plan(&format!("services: {{a: {{build: {{context: app, args: [V={arg}]}}}}}}"));
        let known = |how: &str| {
            BTreeMap::from([("a".to_owned(), Known { how: how.into(), ..owned("blog", "a", "/srv/blog/app") })])
        };
        let first = |arg: &str, known: &BTreeMap<String, Known>, build| {
            work(&plan(arg), known, build)[0].first.iter().map(line).collect::<String>()
        };
        assert_eq!(first("1", &BTreeMap::new(), false), "baluarte box create a --from /srv/blog/app --arg V=1");
        let known = known("--arg\0V=1\0");
        assert_eq!(first("1", &known, false), "");
        assert_eq!(first("1", &known, true), "baluarte box renew a --from /srv/blog/app --arg V=1");
        assert_eq!(first("2", &known, false), "baluarte box renew a --from /srv/blog/app --arg V=2");
    }

    #[test]
    fn every_service_finds_a_name_for_its_box() {
        let file =
            "services: {db: {image: x}, my_long_service_name: {image: x}, my_long_service: {image: x}, 1: {image: x}}";
        let plan = plan(file);
        let known = BTreeMap::from([
            ("db".to_owned(), owned("shop", "db", "x")),
            ("db-2".to_owned(), owned("", "", "debian")),
            ("old".to_owned(), owned("blog", "1", "x")),
        ]);
        let names = names(&plan, &known);
        let of = |service: &str| {
            let place = plan.services.iter().position(|one| one.name == service).unwrap();
            names[place].as_str()
        };
        assert_eq!((of("db"), of("1")), ("db-3", "old"));
        assert_eq!((of("my_long_service_name"), of("my_long_service")), ("my-long-serv", "my-long-se-2"));
        assert!(names.iter().all(|name| name.len() <= 12));
    }
}
