//! Follows a Dockerfile. Each of its stages is a box, so whatever a stage runs is as confined as any other box.

use std::collections::BTreeMap;

use crate::file::{self, File, Line, Text};

type Result<T> = std::result::Result<T, String>;

/// What a box from an image knows about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Image {
    pub user: String,
    pub folder: String,
    pub variables: Vec<(String, String)>,
    /// The words that stay when somebody gives other arguments, and those that do not.
    pub entry: Vec<String>,
    pub arguments: Vec<String>,
    /// Folders with files that must not get lost.
    pub kept: Vec<String>,
}

/// Where files come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The folder of the person.
    Context,
    /// The box of this number.
    Stage(usize),
}

/// Where files go, and whom they belong to then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub stage: usize,
    /// With a slash at its end if it is a folder.
    pub path: String,
    pub owner: Option<String>,
    pub mode: Option<String>,
}

/// One command, and all that it finds around it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Command {
    pub user: String,
    pub folder: String,
    pub variables: Vec<(String, String)>,
    pub words: Vec<String>,
}

/// What `make` wants from the boxes. The tests have one that only takes notes.
pub trait Boxes {
    /// Makes the box of this number from an image, from nothing or as a copy of another one.
    fn stage(&mut self, number: usize, from: &From) -> Result<Image>;
    fn run(&mut self, stage: usize, command: &Command) -> Result<()>;
    fn copy(&mut self, origin: &Origin, files: &[String], target: &Target) -> Result<()>;
    /// One file with this content.
    fn write(&mut self, content: &str, target: &Target) -> Result<()>;
    fn remove(&mut self, stage: usize, path: &str) -> Result<()>;
    fn folder(&mut self, stage: usize, path: &str) -> Result<()>;
    /// Nothing more happens in this stage.
    fn done(&mut self, stage: usize) -> Result<()>;
    fn say(&mut self, text: &str);
}

/// What a stage starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum From {
    Nothing,
    Image(String),
    Stage(usize),
}

/// What a person said next to the file.
#[derive(Debug, Default)]
pub struct Wish {
    pub target: Option<String>,
    pub arguments: BTreeMap<String, String>,
}

/// What every Dockerfile can ask for about the machine. There is only one kind here.
const MACHINE: [(&str, &str); 8] = [
    ("TARGETPLATFORM", "linux/amd64"),
    ("TARGETOS", "linux"),
    ("TARGETARCH", "amd64"),
    ("TARGETVARIANT", ""),
    ("BUILDPLATFORM", "linux/amd64"),
    ("BUILDOS", "linux"),
    ("BUILDARCH", "amd64"),
    ("BUILDVARIANT", ""),
];
/// What a box does not need, or what only Docker itself would read.
const WITHOUT: [&str; 4] = ["LABEL", "EXPOSE", "STOPSIGNAL", "MAINTAINER"];
/// Where the script of a `RUN` waits that names its own interpreter.
const SCRIPT: &str = "/tmp/.baluarte-script";

/// The lines from one `FROM` to the next.
struct Stage<'a> {
    name: String,
    from: From,
    lines: &'a [Line],
}

type Values = BTreeMap<String, String>;

fn at<T>(line: &Line, result: Result<T>) -> Result<T> {
    result.map_err(|error| format!("line {}, {}: {error}", line.number, line.name))
}

/// Returns the number of the stage that somebody wants, and what it is.
pub fn make(file: &File, wish: &Wish, boxes: &mut impl Boxes) -> Result<(usize, Image)> {
    let (globals, stages) = split(file, wish)?;
    let last = match &wish.target {
        None => stages.len() - 1,
        Some(name) => find(&stages, name).ok_or_else(|| format!("no stage has the name {name}"))?,
    };
    for name in wish.arguments.keys() {
        let known = |line: &Line| line.name == "ARG" && line.rest.contains(name.as_str());
        if !file.lines.iter().any(known) {
            boxes.say(&format!("no ARG has the name {name}"));
        }
    }

    // A stage uses only those before it. What nobody uses is not made.
    let mut wanted = vec![false; stages.len()];
    wanted[last] = true;
    for number in (0..=last).rev() {
        if wanted[number] {
            for other in uses(&stages, number)? {
                wanted[other] = true;
            }
        }
    }

    let mut images: BTreeMap<usize, Image> = BTreeMap::new();
    let mut others = Others { next: stages.len(), known: BTreeMap::new() };
    for number in (0..=last).filter(|number| wanted[*number]) {
        let stage = &stages[number];
        let mut image = boxes.stage(number, &stage.from)?;
        if let From::Stage(other) = stage.from {
            image = images.get(&other).cloned().unwrap_or_default();
        }
        let work = Work {
            number,
            stages: &stages[..number],
            escape: file.escape,
            wish,
            globals: &globals,
            image,
            arguments: Values::new(),
            shell: vec!["/bin/sh".into(), "-c".into()],
            has_arguments: false,
            others: &mut others,
            boxes: &mut *boxes,
        };
        images.insert(number, work.follow(stage.lines)?);
        boxes.done(number)?;
    }
    Ok((last, images.remove(&last).unwrap_or_default()))
}

/// Images that a `COPY` names and no `FROM`, as boxes of their own.
struct Others {
    next: usize,
    known: BTreeMap<String, usize>,
}

fn split<'a>(file: &'a File, wish: &Wish) -> Result<(Values, Vec<Stage<'a>>)> {
    let first = file.lines.iter().position(|line| line.name == "FROM").ok_or("there is no FROM in it")?;
    let mut globals = Values::new();
    for line in &file.lines[..first] {
        if line.name != "ARG" {
            return at(line, Err("only ARG can come before FROM".into()));
        }
        let known = |globals: &Values, name: &str| globals.get(name).cloned().or_else(|| machine(name));
        for (name, value) in at(line, arguments(line, file.escape, &|name| known(&globals, name)))? {
            let value = wish.arguments.get(&name).cloned().or(value);
            globals.extend(value.map(|value| (name, value)));
        }
    }

    let mut stages: Vec<Stage> = Vec::new();
    for lines in file.lines[first..].chunk_by(|_, next| next.name != "FROM") {
        let (line, rest) = lines.split_first().ok_or("there is no FROM in it")?;
        let value = |name: &str| globals.get(name).cloned().or_else(|| machine(name));
        let words = at(line, file::words(&line.rest, file.escape, false, &value))?;
        for (option, value_of) in &line.options {
            let platform = at(line, file::words(value_of, file.escape, true, &value))?.concat();
            if option != "platform" || !(platform.is_empty() || platform.starts_with("linux/amd64")) {
                return at(line, Err(format!("--{option}={platform} is not for this machine")));
            }
        }
        let (from, name) = match words.as_slice() {
            [from] => (from, String::new()),
            [from, word, name] if word.eq_ignore_ascii_case("as") => (from, name.to_lowercase()),
            _ => return at(line, Err("it is FROM IMAGE, or FROM IMAGE AS NAME".into())),
        };
        let from = match stages.iter().rposition(|stage| !stage.name.is_empty() && stage.name == from.to_lowercase()) {
            Some(number) => From::Stage(number),
            None if from == "scratch" => From::Nothing,
            None => From::Image(image(from)),
        };
        stages.push(Stage { name, from, lines: rest });
    }
    Ok((globals, stages))
}

fn machine(name: &str) -> Option<String> {
    MACHINE.iter().find(|(known, _)| *known == name).map(|(_, value)| (*value).to_owned())
}

/// The names in an `ARG`, with the values that they have if nobody says otherwise.
fn arguments(
    line: &Line,
    escape: char,
    value: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<(String, Option<String>)>> {
    let words = file::words(&line.rest, escape, false, value)?;
    let one = |word: String| match word.split_once('=') {
        Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
        None => (word, None),
    };
    Ok(words.into_iter().map(one).collect())
}

/// With the name of the registry, which is Docker Hub for whoever does not say.
fn image(name: &str) -> String {
    let first = name.split_once('/').map(|(first, _)| first);
    let has_registry = first.is_some_and(|first| first.contains(['.', ':']) || first == "localhost");
    if has_registry { name.to_owned() } else { format!("docker.io/{name}") }
}

/// By its name, or by its number.
fn find(stages: &[Stage], name: &str) -> Option<usize> {
    let by_name = stages.iter().rposition(|stage| !stage.name.is_empty() && stage.name == name.to_lowercase());
    by_name.or_else(|| name.parse().ok().filter(|number| *number < stages.len()))
}

/// The stages that this one takes something from.
fn uses(stages: &[Stage], number: usize) -> Result<Vec<usize>> {
    let mut found = Vec::new();
    if let From::Stage(other) = stages[number].from {
        found.push(other);
    }
    for line in stages[number].lines {
        for (option, value) in &line.options {
            let from = match option.as_str() {
                "from" => Some(value.clone()),
                "mount" => at(line, Mount::read(value))?.from,
                _ => None,
            };
            found.extend(from.and_then(|name| find(&stages[..number], &name)));
        }
    }
    Ok(found)
}

/// What stands behind `--mount=`.
#[derive(Default)]
struct Mount {
    kind: String,
    from: Option<String>,
    source: String,
    target: String,
    required: bool,
}

impl Mount {
    fn read(text: &str) -> Result<Self> {
        let mut mount = Self { kind: "bind".into(), ..Self::default() };
        for part in text.split(',') {
            let (name, value) = part.split_once('=').unwrap_or((part, "true"));
            match name {
                "type" => mount.kind = value.to_owned(),
                "from" => mount.from = Some(value.to_owned()),
                "source" | "src" => mount.source = value.to_owned(),
                "target" | "dst" | "destination" => mount.target = value.to_owned(),
                "required" => mount.required = value == "true",
                _ => {}
            }
        }
        match mount.kind.as_str() {
            // A folder of a cache is an empty one, and without a secret or a key most commands do something else.
            "bind" if mount.target.is_empty() => Err("--mount=type=bind needs a target".into()),
            "secret" | "ssh" if mount.required => Err(format!("a box is made without any {}", mount.kind)),
            "bind" | "cache" | "tmpfs" | "secret" | "ssh" => Ok(mount),
            kind => Err(format!("nobody knows --mount=type={kind}")),
        }
    }
}

/// One stage while it grows.
struct Work<'a, B: Boxes> {
    number: usize,
    /// Those before it.
    stages: &'a [Stage<'a>],
    escape: char,
    wish: &'a Wish,
    globals: &'a Values,
    image: Image,
    arguments: Values,
    shell: Vec<String>,
    /// Whether a `CMD` of this stage gave the arguments. Those of the image go away with its program.
    has_arguments: bool,
    others: &'a mut Others,
    boxes: &'a mut B,
}

impl<B: Boxes> Work<'_, B> {
    fn follow(mut self, lines: &[Line]) -> Result<Image> {
        for line in lines {
            let first: String = line.rest.lines().next().unwrap_or_default().chars().take(100).collect();
            self.boxes.say(&format!("{}: {} {first}", line.number, line.name));
            at(line, self.one(line))?;
        }
        Ok(self.image)
    }

    fn value(&self, name: &str) -> Option<String> {
        let own = self.image.variables.iter().find(|(known, _)| known == name).map(|(_, value)| value);
        own.or_else(|| self.arguments.get(name)).cloned()
    }

    fn words(&self, text: &str) -> Result<Vec<String>> {
        file::words(text, self.escape, false, &|name| self.value(name))
    }

    fn whole(&self, text: &str) -> Result<String> {
        file::words(text, self.escape, true, &|name| self.value(name)).map(|words| words.concat())
    }

    fn one(&mut self, line: &Line) -> Result<()> {
        match line.name.as_str() {
            "RUN" => self.run(line),
            "COPY" | "ADD" => self.copy(line),
            "ENV" => self.environment(line),
            "ARG" => self.argument(line),
            "WORKDIR" => {
                let path = self.whole(&line.rest)?;
                self.image.folder = self.absolute(&path);
                self.boxes.folder(self.number, &self.image.folder)
            }
            "USER" => {
                self.image.user = self.whole(&line.rest)?;
                Ok(())
            }
            "CMD" => {
                self.image.arguments = self.program(&line.rest);
                self.has_arguments = true;
                Ok(())
            }
            "ENTRYPOINT" => {
                self.image.entry = self.program(&line.rest);
                if !self.has_arguments {
                    self.image.arguments.clear();
                }
                Ok(())
            }
            "SHELL" => {
                let shell = file::list(&line.rest).filter(|words| !words.is_empty());
                self.shell = shell.ok_or("it is SHELL [\"program\", \"argument\"]")?;
                Ok(())
            }
            "VOLUME" => {
                let folders = file::list(&line.rest).map_or_else(|| self.words(&line.rest), Ok)?;
                for folder in folders {
                    let folder = self.absolute(&folder);
                    if folder == "/" || folder.contains(char::is_control) {
                        return Err(format!("{folder:?} is no folder that a box can keep"));
                    }
                    self.image.kept.push(folder);
                }
                Ok(())
            }
            "HEALTHCHECK" => {
                self.boxes.say("a box has no HEALTHCHECK: it starts again when its program ends");
                Ok(())
            }
            name if WITHOUT.contains(&name) => Ok(()),
            _ => Err("a box is not made with this".into()),
        }
    }

    /// Without `.`, `..` and slashes that say nothing.
    fn absolute(&self, path: &str) -> String {
        let whole = if path.starts_with('/') { path.to_owned() } else { format!("{}/{path}", self.image.folder) };
        let mut parts: Vec<&str> = Vec::new();
        for part in whole.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                part => parts.push(part),
            }
        }
        format!("/{}", parts.join("/"))
    }

    fn program(&self, text: &str) -> Vec<String> {
        file::list(text).unwrap_or_else(|| self.in_shell(text))
    }

    fn in_shell(&self, text: &str) -> Vec<String> {
        self.shell.iter().cloned().chain([text.to_owned()]).collect()
    }

    fn environment(&mut self, line: &Line) -> Result<()> {
        // An older form has one variable and no `=`.
        let first = line.rest.split_whitespace().next().unwrap_or_default();
        let found = if first.contains('=') {
            let words = self.words(&line.rest)?;
            let split = |word: &String| word.split_once('=').map(|(name, value)| (name.to_owned(), value.to_owned()));
            words.iter().map(split).collect::<Option<Vec<_>>>().ok_or("each variable is NAME=VALUE")?
        } else {
            let value = line.rest.strip_prefix(first).unwrap_or_default().trim_start();
            vec![(first.to_owned(), self.whole(value)?)]
        };
        for (name, value) in found {
            self.image.variables.retain(|(known, _)| *known != name);
            self.image.variables.push((name, value));
        }
        Ok(())
    }

    fn argument(&mut self, line: &Line) -> Result<()> {
        for (name, value) in arguments(line, self.escape, &|name| self.value(name))? {
            let given = self.wish.arguments.get(&name).cloned();
            let value = given.or(value).or_else(|| self.globals.get(&name).cloned()).or_else(|| machine(&name));
            self.arguments.extend(value.map(|value| (name, value)));
        }
        Ok(())
    }

    /// The box of a stage, or of an image that nobody named before.
    fn origin(&mut self, name: &str) -> Result<Origin> {
        if let Some(number) = find(self.stages, name) {
            return Ok(Origin::Stage(number));
        }
        let name = image(name);
        if let Some(number) = self.others.known.get(&name) {
            return Ok(Origin::Stage(*number));
        }
        let number = self.others.next;
        self.boxes.stage(number, &From::Image(name.clone()))?;
        self.others.next += 1;
        self.others.known.insert(name, number);
        Ok(Origin::Stage(number))
    }

    fn run(&mut self, line: &Line) -> Result<()> {
        for (option, value) in &line.options {
            if option != "mount" {
                return Err(format!("a box does not know --{option}"));
            }
            let mount = Mount::read(value)?;
            if mount.kind != "bind" {
                continue;
            }
            let origin = mount.from.as_deref().map_or(Ok(Origin::Context), |name| self.origin(name))?;
            let source = if mount.source.is_empty() { "." } else { &mount.source };
            let path = self.absolute(&self.whole(&mount.target)?);
            self.boxes.say(&format!("{path} stays in the box, because this is a copy"));
            let target = Target { stage: self.number, path, ..Target::default() };
            self.boxes.copy(&origin, &[self.whole(source)?], &target)?;
        }

        let mut script = false;
        let words = match line.texts.as_slice() {
            [] => self.program(&line.rest),
            // Nothing but a text: that is what runs.
            [text] if line.rest.starts_with("<<") && !line.rest.contains(char::is_whitespace) => {
                script = text.content.starts_with("#!");
                if script {
                    let target =
                        Target { stage: self.number, path: SCRIPT.into(), mode: Some("755".into()), owner: None };
                    self.boxes.write(&text.content, &target)?;
                    vec![SCRIPT.into()]
                } else {
                    self.in_shell(&text.content)
                }
            }
            texts => {
                let texts = texts.iter().map(|text| format!("\n{}{}", text.content, text.name));
                self.in_shell(&(line.rest.clone() + &texts.collect::<String>() + "\n"))
            }
        };
        if words.is_empty() {
            return Err("it names no program".into());
        }
        // A variable of the box counts more than an argument with the same name.
        let mut variables = self.arguments.clone();
        variables.extend(self.image.variables.iter().cloned());
        let folder = if self.image.folder.is_empty() { "/".into() } else { self.image.folder.clone() };
        let variables = variables.into_iter().collect();
        let command = Command { user: self.image.user.clone(), folder, variables, words };
        self.boxes.run(self.number, &command)?;
        if script { self.boxes.remove(self.number, SCRIPT) } else { Ok(()) }
    }

    fn copy(&mut self, line: &Line) -> Result<()> {
        let mut target = Target { stage: self.number, ..Target::default() };
        let mut origin = Origin::Context;
        for (option, value) in &line.options {
            let value = self.whole(value)?;
            match option.as_str() {
                "from" => origin = self.origin(&value)?,
                "chown" => target.owner = Some(value),
                "chmod" if !value.is_empty() && value.chars().all(|letter| ('0'..='7').contains(&letter)) => {
                    target.mode = Some(value);
                }
                "chmod" => return Err(format!("--chmod={value} is no number like 755")),
                // It is about how Docker keeps the result.
                "link" => {}
                _ => return Err(format!("a box does not know --{option}")),
            }
        }
        let mut names = file::list(&line.rest).map_or_else(|| self.words(&line.rest), Ok)?;
        let place = names.pop().filter(|_| !names.is_empty()).ok_or("it needs what to copy, and where to")?;
        target.path = self.absolute(&place);
        if place.ends_with('/') || place == "." || place.ends_with("/.") {
            target.path = format!("{}/", target.path.trim_end_matches('/'));
        }

        let text_of = |name: &String| -> Option<&Text> {
            let name = name.strip_prefix("<<")?.trim_start_matches('-');
            line.texts.iter().find(|text| text.name == name)
        };
        let (texts, files): (Vec<String>, Vec<String>) = names.into_iter().partition(|name| text_of(name).is_some());
        if line.name == "ADD" {
            files.iter().try_for_each(|name| only_a_file(name))?;
        }
        if texts.len() + files.len() > 1 && !target.path.ends_with('/') {
            return Err(format!("{place} gets more than one file, so it must end with a slash"));
        }
        for text in texts.iter().filter_map(text_of) {
            let value = |name: &str| self.value(name);
            let content =
                if text.fills { file::filled(&text.content, self.escape, &value)? } else { text.content.clone() };
            let mut target = target.clone();
            if target.path.ends_with('/') {
                target.path += &text.name;
            }
            self.boxes.write(&content, &target)?;
        }
        if files.is_empty() { Ok(()) } else { self.boxes.copy(&origin, &files, &target) }
    }
}

/// `ADD` also gets files from elsewhere, and opens some. Nobody sees in the name which of these it will do.
fn only_a_file(name: &str) -> Result<()> {
    if name.contains("://") || name.starts_with("git@") {
        return Err(format!("{name}: get it with RUN, and look at its sum there"));
    }
    let packed = [".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.zst"];
    if packed.iter().any(|end| name.to_lowercase().ends_with(end)) {
        return Err(format!("{name}: COPY it, and open it with RUN tar"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes down what somebody wants, one line for each.
    #[derive(Default)]
    struct Notes {
        done: Vec<String>,
        said: Vec<String>,
    }

    impl Boxes for Notes {
        fn stage(&mut self, number: usize, from: &From) -> Result<Image> {
            let from = match from {
                From::Nothing => "nothing".to_owned(),
                From::Stage(other) => format!("stage {other}"),
                From::Image(name) => name.clone(),
            };
            self.done.push(format!("{number} from {from}"));
            Ok(Image {
                variables: vec![("PATH".into(), "/bin".into())],
                entry: vec!["/start".into()],
                arguments: vec!["-g".into()],
                kept: vec!["/data".into()],
                ..Image::default()
            })
        }

        fn run(&mut self, stage: usize, command: &Command) -> Result<()> {
            let variables: Vec<_> = command.variables.iter().map(|(name, value)| format!("{name}={value}")).collect();
            let Command { user, folder, words, .. } = command;
            self.done.push(format!("{stage} run [{user}] {folder} {} {words:?}", variables.join(" ")));
            Ok(())
        }

        fn copy(&mut self, origin: &Origin, files: &[String], target: &Target) -> Result<()> {
            let Target { stage, path, owner, mode } = target;
            let more: String = [owner, mode].into_iter().flatten().map(|value| format!(" {value}")).collect();
            self.done.push(format!("{stage} copy {origin:?} {} to {path}{more}", files.join(" ")));
            Ok(())
        }

        fn write(&mut self, content: &str, target: &Target) -> Result<()> {
            self.done.push(format!("{} write {content:?} to {}", target.stage, target.path));
            Ok(())
        }

        fn remove(&mut self, stage: usize, path: &str) -> Result<()> {
            self.done.push(format!("{stage} remove {path}"));
            Ok(())
        }

        fn folder(&mut self, stage: usize, path: &str) -> Result<()> {
            self.done.push(format!("{stage} folder {path}"));
            Ok(())
        }

        fn done(&mut self, stage: usize) -> Result<()> {
            self.done.push(format!("{stage} done"));
            Ok(())
        }

        fn say(&mut self, text: &str) {
            self.said.push(text.to_owned());
        }
    }

    fn follow(content: &str, wish: &Wish) -> Result<(Vec<String>, usize, Image)> {
        let mut notes = Notes::default();
        let (last, image) = make(&file::read(content)?, wish, &mut notes)?;
        Ok((notes.done, last, image))
    }

    fn done(content: &str) -> Vec<String> {
        follow(content, &Wish::default()).unwrap().0
    }

    #[test]
    fn only_the_stages_that_somebody_needs_are_made() {
        let file = "ARG V=1.29\nFROM golang:$V AS build\nWORKDIR /src\nCOPY . .\nRUN go build -o /app\n\
                    FROM build AS test\nRUN go test\nFROM scratch\nCOPY --from=build /app /app\n\
                    COPY --from=docker.io/a/certs:1 /certs /etc/\nCOPY --from=a/certs:1 /more /etc/\n\
                    ENTRYPOINT [\"/app\"]\n";
        let (done, last, image) = follow(file, &Wish::default()).unwrap();
        let wanted = [
            "0 from docker.io/golang:1.29",
            "0 folder /src",
            "0 copy Context . to /src/",
            "0 run [] /src PATH=/bin [\"/bin/sh\", \"-c\", \"go build -o /app\"]",
            "0 done",
            "2 from nothing",
            "2 copy Stage(0) /app to /app",
            "3 from docker.io/a/certs:1",
            "2 copy Stage(3) /certs to /etc/",
            "2 copy Stage(3) /more to /etc/",
            "2 done",
        ];
        assert_eq!(done, wanted);
        assert_eq!((last, image.entry, image.arguments), (2, vec!["/app".to_owned()], vec![]));
        let wish = Wish { target: Some("Test".into()), ..Wish::default() };
        let (done, last, _) = follow(file, &wish).unwrap();
        assert_eq!((done[5].as_str(), last), ("1 from stage 0", 1));
        assert!(follow(file, &Wish { target: Some("other".into()), ..Wish::default() }).is_err());
    }

    #[test]
    fn variables_have_an_order() {
        let file = "ARG A=top\nARG B=top\nFROM x\nRUN one\nARG A\nARG B=own\nARG C\nARG TARGETARCH\nENV B=env D=\"$A x\" \
                    E=$B\nENV F two  words\nUSER $A\nRUN two\n";
        let wish = Wish { arguments: [("C".to_owned(), "said".to_owned())].into(), ..Wish::default() };
        let (done, _, image) = follow(file, &wish).unwrap();
        assert_eq!(done[1], "0 run [] / PATH=/bin [\"/bin/sh\", \"-c\", \"one\"]");
        let all = "A=top B=env C=said D=top x E=own F=two  words PATH=/bin TARGETARCH=amd64";
        assert_eq!(done[2], format!("0 run [top] / {all} [\"/bin/sh\", \"-c\", \"two\"]"));
        // What an ARG says is for the making of the box alone.
        assert!(image.variables.iter().all(|(name, _)| name != "A" && name != "TARGETARCH"));
    }

    #[test]
    fn a_program_keeps_its_arguments_only_from_the_same_file() {
        let of = |lines: &str| {
            let image = follow(&format!("FROM x\n{lines}"), &Wish::default()).unwrap().2;
            (image.entry.join(" "), image.arguments.join(" "))
        };
        let is = |entry: &str, arguments: &str| (entry.to_owned(), arguments.to_owned());
        assert_eq!(of("LABEL a=b"), is("/start", "-g"));
        assert_eq!(of("CMD [\"-v\"]"), is("/start", "-v"));
        assert_eq!(of("ENTRYPOINT [\"/new\"]"), is("/new", ""));
        assert_eq!(of("CMD [\"-v\"]\nENTRYPOINT [\"/new\"]"), is("/new", "-v"));
        assert_eq!(of("SHELL [\"/bin/bash\", \"-ec\"]\nENTRYPOINT []\nCMD exec $A"), is("", "/bin/bash -ec exec $A"));
    }

    #[test]
    fn texts_become_files_and_scripts() {
        let file = "FROM x\nENV A=b\nCOPY <<one <<'two' /etc/\nit's $A\none\n$A\ntwo\nCOPY --chmod=600 <<x /y\nx\n\
                    RUN <<END\na\nb\nEND\nRUN cat <<-END > /c\n\td\nEND\nRUN <<END\n#!/bin/x\nEND\n";
        let wanted = [
            "0 from docker.io/x",
            "0 write \"it's b\\n\" to /etc/one",
            "0 write \"$A\\n\" to /etc/two",
            "0 write \"\" to /y",
            "0 run [] / A=b PATH=/bin [\"/bin/sh\", \"-c\", \"a\\nb\\n\"]",
            "0 run [] / A=b PATH=/bin [\"/bin/sh\", \"-c\", \"cat <<-END > /c\\nd\\nEND\\n\"]",
            "0 write \"#!/bin/x\\n\" to /tmp/.baluarte-script",
            "0 run [] / A=b PATH=/bin [\"/tmp/.baluarte-script\"]",
            "0 remove /tmp/.baluarte-script",
            "0 done",
        ];
        assert_eq!(done(file), wanted);
    }

    #[test]
    fn files_go_where_the_name_leads() {
        let file = "FROM x\nWORKDIR /a//b/../c\nWORKDIR d\nCOPY one two\nCOPY --chown=web:web --chmod=0755 a* b ./\n\
                    COPY [\"with space\", \"/x/.\"]\nADD one /\nVOLUME /v /w/\nVOLUME [\"/z\"]\n\
                    RUN --mount=type=cache,target=/k --mount=type=bind,source=lock,target=lock --mount=type=secret,id=s a";
        let (done, _, image) = follow(file, &Wish::default()).unwrap();
        let wanted = [
            "0 folder /a/c",
            "0 folder /a/c/d",
            "0 copy Context one to /a/c/d/two",
            "0 copy Context a* b to /a/c/d/ web:web 0755",
            "0 copy Context with space to /x/",
            "0 copy Context one to /",
            "0 copy Context lock to /a/c/d/lock",
        ];
        assert_eq!(done[1..8], wanted);
        assert_eq!(image.kept, ["/data", "/v", "/w", "/z"]);
    }

    #[test]
    fn what_a_box_cannot_do_is_an_error() {
        for (file, wanted) in [
            ("", "no FROM"),
            ("RUN a\nFROM x", "line 1, RUN: only ARG"),
            ("FROM a b", "FROM IMAGE AS NAME"),
            ("FROM --platform=linux/arm64 a", "not for this machine"),
            ("FROM x\nONBUILD RUN a", "line 2, ONBUILD: a box is not made with this"),
            ("FROM x\nADD https://a.b/c /c", "get it with RUN"),
            ("FROM x\nADD a.tar.gz /", "open it with RUN tar"),
            ("FROM x\nCOPY a", "what to copy"),
            ("FROM x\nCOPY a b /c", "end with a slash"),
            ("FROM x\nCOPY --chmod=u+x a /c", "no number like 755"),
            ("FROM x\nCOPY --parents a /c", "--parents"),
            ("FROM x\nRUN --network=none a", "--network"),
            ("FROM x\nRUN --mount=type=secret,id=a,required=true a", "without any secret"),
            ("FROM x\nRUN --mount=type=other a", "type=other"),
            ("FROM x\nRUN []", "names no program"),
            ("FROM x\nENV A=1 B", "NAME=VALUE"),
            ("FROM x\nVOLUME /", "no folder that a box can keep"),
            ("FROM x\nSHELL sh", "it is SHELL"),
            ("FROM x\nUSER ${A", "never ends"),
        ] {
            let error = follow(file, &Wish::default()).unwrap_err();
            assert!(error.contains(wanted), "{file}: {error}");
        }
    }

    #[test]
    fn a_name_that_nobody_uses_is_said() {
        let mut notes = Notes::default();
        let wish = Wish { arguments: [("Z".to_owned(), String::new())].into(), ..Wish::default() };
        make(&file::read("FROM x").unwrap(), &wish, &mut notes).unwrap();
        assert_eq!(notes.said, ["no ARG has the name Z"]);
    }
}
