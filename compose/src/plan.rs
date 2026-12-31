//! Makes boxes of the services in such a file. What a box cannot do is an error that says so. What a box does anyway,
//! or does not need, is a note. Nothing is left out in silence.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use crate::text::{self, Variables};
use crate::yaml::Node;

type Result<T> = std::result::Result<T, String>;

/// One service, as the words that `baluarte box` wants.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// What the box is made from: an image, or the folder of a Dockerfile.
    pub image: String,
    /// What `box create` wants to know about that Dockerfile.
    pub how: Vec<String>,
    /// How others in the file call what is made from the Dockerfile.
    tag: String,
    /// NAME and VALUE. The value can be a password.
    pub variables: Vec<(String, String)>,
    /// VOLUME, the folder in the box, and whether the box may only read.
    pub volumes: Vec<(String, String, bool)>,
    /// A folder or file of the machine, where it is in the box, and whether the box may only read.
    pub shares: Vec<(PathBuf, String, bool)>,
    pub ports: Vec<String>,
    pub limits: Vec<String>,
    /// What stands behind `box service NAME`.
    pub start: Vec<String>,
    pub aliases: Vec<String>,
    networks: BTreeSet<String>,
    after: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub project: String,
    /// Each one after those that it depends on.
    pub services: Vec<Service>,
    pub notes: Vec<String>,
}

impl Plan {
    /// The names of the others that this one shares a network with.
    pub fn reached(&self, service: &Service) -> Vec<&str> {
        let others = self.services.iter().filter(|other| other.name != service.name);
        others.filter(|other| !other.networks.is_disjoint(&service.networks)).map(|other| other.name.as_str()).collect()
    }
}

/// What a box is or does without being told, and what only Docker itself or programs next to it would read.
const ANYWAY: [&str; 9] =
    ["cap_drop", "expose", "init", "labels", "logging", "pull_policy", "restart", "stdin_open", "stop_grace_period"];
/// What it does not do, and most services can do without.
const WITHOUT: [&str; 9] =
    ["healthcheck", "hostname", "oom_score_adj", "read_only", "shm_size", "stop_signal", "tmpfs", "tty", "ulimits"];
/// The rights that root of every box has inside. There is no way to give it another one.
const RIGHTS: [&str; 11] = [
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "FSETID",
    "KILL",
    "NET_BIND_SERVICE",
    "SETFCAP",
    "SETGID",
    "SETPCAP",
    "SETUID",
    "SYS_CHROOT",
];
/// Where `baluarte box volume` has them.
const VOLUMES: &str = "/var/lib/baluarte/volume";
/// Files that the top of a compose file names, and where a box has them if it does not say.
const FILES: [(&str, &str); 2] = [("secrets", "/run/secrets"), ("configs", "")];
/// What programs in containers ask for to know the time. A box has the time zone of the machine.
const TIME: [&str; 2] = ["/etc/localtime", "/etc/timezone"];

struct Reader<'a> {
    folder: &'a Path,
    project: String,
    variables: Variables,
    notes: Vec<String>,
    /// The volumes at the top of the file, with the name that each one has here.
    volumes: Vec<(String, String)>,
    /// Those of `FILES`: which of the two, the name, and the file of the machine.
    files: Vec<(&'static str, String, PathBuf)>,
}

/// The name of a project is in the file, or else it is that of its folder.
pub fn project(file: &Node, folder: &Path, variables: &mut Variables) -> Result<String> {
    let given = match file.get("name") {
        Node::Text(name) => variables.fill(name)?,
        _ => folder.file_name().unwrap_or_default().to_string_lossy().into_owned(),
    };
    let mut name = given.to_lowercase();
    name.retain(|letter| letter.is_ascii_alphanumeric() || "-_".contains(letter));
    let name = name.trim_start_matches(['-', '_']).to_owned();
    if name.is_empty() {
        return Err(format!("{given:?} is no name for a project; write name: at the top of the file"));
    }
    Ok(name)
}

pub fn make(file: &Node, folder: &Path, mut variables: Variables) -> Result<Plan> {
    let project = project(file, folder, &mut variables)?;
    let mut reader = Reader { folder, project, variables, notes: Vec::new(), volumes: Vec::new(), files: Vec::new() };
    let Node::Map(top) = file else { return Err("this is no file for compose".into()) };
    for (name, _) in top {
        let known = ["name", "services", "volumes", "networks", "version", "secrets", "configs"];
        if !known.contains(&name.as_str()) && !name.starts_with("x-") {
            return Err(format!("{name}: a box does not know this"));
        }
    }
    for (name, options) in entries(file.get("volumes"))? {
        let own = format!("{}.{name}", reader.project);
        let own = match options {
            Node::Nothing => own,
            options => {
                only(options, &["name", "labels", "driver"], &format!("volumes: {name}"))?;
                if !matches!(options.get("driver"), Node::Nothing)
                    && options.get("driver") != &Node::Text("local".into())
                {
                    return Err(format!("volumes: {name}: a volume is a folder on this machine, and needs no driver"));
                }
                reader.text(options.get("name"))?.unwrap_or(own)
            }
        };
        reader.volumes.push((name.clone(), own));
    }
    for (name, options) in entries(file.get("networks"))? {
        let place = format!("networks: {name}");
        only(
            options,
            &["attachable", "driver", "driver_opts", "external", "internal", "ipam", "labels", "name"],
            &place,
        )?;
        if !matches!(reader.text(options.get("driver"))?.as_deref(), None | Some("bridge")) {
            return Err(format!("{place}: between boxes there is one kind of network, and it needs no driver"));
        }
        for (key, what) in [
            ("internal", "its boxes reach the internet although it is internal"),
            ("external", "only the boxes of this file are in it"),
        ] {
            if options.get(key) == &Node::Text("true".into()) {
                reader.notes.push(format!("{place}: {what}"));
            }
        }
        if !matches!(options.get("ipam"), Node::Nothing) {
            reader.notes.push(format!("{place}: every box gets another address than there"));
        }
    }

    for (kind, _) in FILES {
        for (name, options) in entries(file.get(kind))? {
            only(options, &["file", "labels", "name"], &format!("{kind}: {name}"))?;
            let path = reader.text(options.get("file"))?;
            let path = path.ok_or_else(|| format!("{kind}: {name}: say in which file: it is"))?;
            reader.files.push((kind, name.clone(), resolved(&folder.join(path))));
        }
    }

    let mut services = Vec::new();
    for (name, node) in entries(file.get("services"))? {
        if name.is_empty() || !name.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_.".contains(letter)) {
            return Err(format!("{name:?} is no name for a service"));
        }
        let service = reader.service(name, node).map_err(|error| {
            // An empty variable is often what makes the rest wrong.
            let missing = reader.variables.missing.join(", ");
            let more = if missing.is_empty() { String::new() } else { format!(" (not set, and so empty: {missing})") };
            format!("{name}: {error}{more}")
        })?;
        services.extend(service);
    }
    if services.is_empty() {
        return Err("there are no services in this file".into());
    }
    // One service can make an image, and another one name it.
    let made: Vec<_> =
        services.iter().map(|one: &Service| (one.tag.clone(), one.image.clone(), one.how.clone())).collect();
    for service in services.iter_mut().filter(|service| service.tag.is_empty()) {
        if let Some((_, folder, how)) = made.iter().find(|(tag, ..)| *tag == service.image) {
            (service.image, service.how) = (folder.clone(), how.clone());
        }
    }
    for name in std::mem::take(&mut reader.variables.missing) {
        reader.notes.push(format!("{name} is not set, and is empty: write it to .env next to the file"));
    }
    let mut seen = BTreeSet::new();
    reader.notes.retain(|note| seen.insert(note.clone()));
    Ok(Plan { project: reader.project, services: sorted(services)?, notes: reader.notes })
}

/// Those that others depend on come first.
fn sorted(mut waiting: Vec<Service>) -> Result<Vec<Service>> {
    let mut done: Vec<Service> = Vec::new();
    for service in &waiting {
        if let Some(missing) = service.after.iter().find(|name| waiting.iter().all(|other| other.name != **name)) {
            return Err(format!("{}: it depends on {missing}, which is not in this file", service.name));
        }
    }
    while !waiting.is_empty() {
        let ready = |service: &Service| service.after.iter().all(|name| done.iter().any(|other| other.name == *name));
        let Some(next) = waiting.iter().position(ready) else {
            return Err(format!("{}: it depends on itself in a circle", waiting[0].name));
        };
        done.push(waiting.remove(next));
    }
    Ok(done)
}

impl Reader<'_> {
    /// A text with its variables filled in.
    fn text(&mut self, node: &Node) -> Result<Option<String>> {
        match node {
            Node::Nothing => Ok(None),
            Node::Text(text) => self.variables.fill(text).map(Some),
            _ => Err("a list or a map stands where a text should be".into()),
        }
    }

    /// One text, or a list of them.
    fn texts(&mut self, node: &Node) -> Result<Vec<String>> {
        match node {
            Node::List(nodes) => {
                let mut found = Vec::new();
                for node in nodes {
                    found.extend(self.text(node)?);
                }
                Ok(found)
            }
            node => Ok(self.text(node)?.into_iter().collect()),
        }
    }

    fn service(&mut self, name: &str, node: &Node) -> Result<Option<Service>> {
        if !matches!(node.get("profiles"), Node::Nothing) {
            self.notes.push(format!("{name}: left out, because it belongs to a profile"));
            return Ok(None);
        }
        let mut service = Service { name: name.to_owned(), aliases: vec![name.to_owned()], ..Service::default() };
        for (key, value) in entries(node)? {
            self.option(&mut service, key, value).map_err(|error| format!("{key}: {error}"))?;
        }
        if !matches!(node.get("build"), Node::Nothing) {
            self.build(&mut service, node.get("build")).map_err(|error| format!("build: {error}"))?;
        }
        if service.image.is_empty() {
            return Err("it has no image".into());
        }
        if service.networks.is_empty() {
            service.networks.insert("default".into());
        }
        self.start(&mut service, node)?;
        service.aliases.dedup();
        Ok(Some(service))
    }

    /// A folder with a Dockerfile, in the place of an image.
    fn build(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        let folder = if let Node::Map(options) = node {
            for (key, value) in options {
                match key.as_str() {
                    "context" => {}
                    "dockerfile" => {
                        service.how.extend(self.text(value)?.map(|file| ["--file".into(), file]).into_iter().flatten())
                    }
                    "target" => service
                        .how
                        .extend(self.text(value)?.map(|stage| ["--target".into(), stage]).into_iter().flatten()),
                    "args" => {
                        for (name, value) in self.environment(value)? {
                            service.how.extend(["--arg".into(), format!("{name}={value}")]);
                        }
                    }
                    // About how Docker keeps the result, and where.
                    "cache_from" | "cache_to" | "labels" | "no_cache" | "pull" | "shm_size" | "tags" => {}
                    _ => return Err(format!("a box does not know {key}")),
                }
            }
            self.text(node.get("context"))?.unwrap_or_else(|| ".".into())
        } else {
            self.text(node)?.unwrap_or_default()
        };
        if folder.is_empty() || folder.contains("://") || folder.starts_with("git@") {
            return Err(format!("{folder:?} is no folder of this machine"));
        }
        let folder = resolved(&self.folder.join(folder));
        let folder = folder.to_str().ok_or("the name of its folder is no text")?.to_owned();
        service.tag = std::mem::replace(&mut service.image, folder);
        if service.tag.is_empty() {
            // Nobody can name this one, and it is still not from a registry.
            service.tag = "-".into();
        }
        Ok(())
    }

    fn option(&mut self, service: &mut Service, key: &str, value: &Node) -> Result<()> {
        let name = service.name.clone();
        match key {
            "image" => service.image = image(&self.text(value)?.unwrap_or_default()),
            "container_name" => service.aliases.extend(self.text(value)?),
            // Those of `environment` count more, wherever they stand.
            "environment" => {
                for (name, value) in self.environment(value)? {
                    service.variables.retain(|(other, _)| *other != name);
                    service.variables.push((name, value));
                }
            }
            "env_file" => {
                for (name, value) in self.environment_files(value)? {
                    if service.variables.iter().all(|(other, _)| *other != name) {
                        service.variables.push((name, value));
                    }
                }
            }
            "ports" => {
                for port in list(value)? {
                    self.port(service, port)?;
                }
            }
            "volumes" => {
                for volume in list(value)? {
                    self.volume(service, volume)?;
                }
            }
            "secrets" | "configs" => {
                for file in list(value)? {
                    self.file(service, key, file)?;
                }
            }
            "networks" => match value {
                Node::Map(networks) => {
                    for (network, options) in networks {
                        only(options, &["aliases", "priority"], network)?;
                        service.networks.insert(network.clone());
                        service.aliases.extend(self.texts(options.get("aliases"))?);
                    }
                }
                value => service.networks.extend(self.texts(value)?),
            },
            "depends_on" => match value {
                Node::Map(others) => {
                    service.after.extend(others.iter().map(|(name, _)| name.clone()));
                    self.notes.push(format!(
                        "{name}: it starts at the same time as what it depends on, and again until it works"
                    ));
                }
                value => service.after.extend(self.texts(value)?),
            },
            "mem_limit" => self.memory(service, value)?,
            "cpus" => self.processors(service, value)?,
            "deploy" => {
                only(value, &["resources", "restart_policy", "replicas"], "")?;
                if !matches!(self.text(value.get("replicas"))?.as_deref(), None | Some("1")) {
                    return Err("there is one box for each service".into());
                }
                let resources = value.get("resources");
                only(resources, &["limits", "reservations"], "resources")?;
                if !matches!(resources.get("reservations").get("devices"), Node::Nothing) {
                    return Err("a box has no devices, and so no GPU".into());
                }
                self.memory(service, resources.get("limits").get("memory"))?;
                self.processors(service, resources.get("limits").get("cpus"))?;
            }
            "security_opt" => {
                for option in self.texts(value)? {
                    if !matches!(option.as_str(), "no-new-privileges" | "no-new-privileges:true") {
                        return Err(format!("{option}: a box is as closed as it is"));
                    }
                }
            }
            "cap_add" => {
                for right in self.texts(value)? {
                    if !RIGHTS.contains(&right.trim_start_matches("CAP_")) {
                        return Err(format!("{right}: root of a box has fewer rights than that, and cannot get it"));
                    }
                }
            }
            "platform" => match self.text(value)?.as_deref() {
                None | Some("linux" | "linux/amd64") => {}
                Some(other) => return Err(format!("{other} is for another machine than this one")),
            },
            "network_mode" => match self.text(value)?.as_deref() {
                None | Some("bridge" | "default") => {}
                Some(_) => return Err("a box has a network of its own, and no other".into()),
            },
            // `start` reads these together, and `build` the last one.
            "command" | "entrypoint" | "user" | "working_dir" | "profiles" | "build" => {}
            key if ANYWAY.contains(&key) || key.starts_with("x-") => {}
            key if WITHOUT.contains(&key) => self.notes.push(format!("{name}: {key} is left out")),
            "privileged" if value == &Node::Text("false".into()) => {}
            "devices" | "gpus" | "ipc" | "pid" | "privileged" | "sysctls" => {
                return Err("this would open the machine to the box, and there is no way to ask for it".into());
            }
            _ => return Err("a box does not know this".into()),
        }
        Ok(())
    }

    /// The program that keeps running, and who runs it.
    fn start(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        let mut words = |key: &str| -> Result<Option<Vec<String>>> {
            match node.get(key) {
                Node::Nothing => Ok(None),
                Node::List(_) => self.texts(node.get(key)).map(Some),
                value => text::words(&self.text(value)?.unwrap_or_default()).map(Some),
            }
        };
        let (program, arguments) = (words("entrypoint")?, words("command")?);
        for (key, option) in [("user", "--user"), ("working_dir", "--folder")] {
            if let Some(value) = self.text(node.get(key))?.filter(|value| !value.is_empty()) {
                service.start.extend([option.into(), value]);
            }
        }
        match (program, arguments) {
            (None, None) => {}
            (Some(mut program), arguments) => {
                program.extend(arguments.unwrap_or_default());
                if program.is_empty() {
                    return Err("entrypoint: it names no program".into());
                }
                service.start.extend(["--program".into(), "--".into()]);
                service.start.extend(program);
            }
            (None, Some(arguments)) => {
                service.start.extend(["--arguments".into(), "--".into()]);
                service.start.extend(arguments);
            }
        }
        Ok(())
    }

    fn environment(&mut self, node: &Node) -> Result<Vec<(String, String)>> {
        let mut found = Vec::new();
        if let Node::Map(entries) = node {
            for (name, value) in entries {
                let value = self.text(value)?.or_else(|| self.variables.values.get(name).cloned());
                found.extend(value.map(|value| (name.clone(), value)));
            }
        } else {
            for line in self.texts(node)? {
                match line.split_once('=') {
                    Some((name, value)) => found.push((name.to_owned(), value.to_owned())),
                    None => found.extend(self.variables.values.get(&line).map(|value| (line.clone(), value.clone()))),
                }
            }
        }
        Ok(found)
    }

    fn environment_files(&mut self, node: &Node) -> Result<Vec<(String, String)>> {
        let mut found: Vec<(String, String)> = Vec::new();
        let nodes = match node {
            Node::List(nodes) => nodes.as_slice(),
            node => std::slice::from_ref(node),
        };
        for node in nodes {
            let (path, optional) = match node {
                Node::Map(_) => (self.text(node.get("path"))?, node.get("required") == &Node::Text("false".into())),
                node => (self.text(node)?, false),
            };
            let path = self.folder.join(path.unwrap_or_default());
            let file = match std::fs::read_to_string(&path) {
                Ok(file) => file,
                Err(_) if optional => continue,
                Err(error) => return Err(format!("{}: {error}", path.display())),
            };
            for (name, value) in text::environment(&file) {
                found.retain(|(other, _)| *other != name);
                found.push((name, value));
            }
        }
        Ok(found)
    }

    fn port(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        let (address, outside, inside, kind) = if let Node::Map(_) = node {
            only(node, &["target", "published", "protocol", "host_ip", "mode", "name", "app_protocol"], "")?;
            let mut part = |key: &str| self.text(node.get(key));
            (part("host_ip")?, part("published")?, part("target")?.unwrap_or_default(), part("protocol")?)
        } else {
            let text = self.text(node)?.unwrap_or_default();
            let (text, kind) = text.split_once('/').map_or((text.as_str(), None), |(text, kind)| (text, Some(kind)));
            let mut parts = text.rsplitn(3, ':').map(str::to_owned);
            let inside = parts.next().unwrap_or_default();
            let outside = parts.next();
            (parts.next(), outside, inside, kind.map(str::to_owned))
        };
        let Some(outside) = outside.filter(|port| !port.is_empty()) else {
            return Err(format!("{inside}: say which port of the machine leads there, like 8080:{inside}"));
        };
        let kind = match kind.as_deref() {
            None | Some("tcp") => "",
            Some("udp") => "/udp",
            Some(kind) => return Err(format!("{kind} is neither tcp nor udp")),
        };
        if address.is_some_and(|address| address.starts_with("127.") || matches!(address.as_str(), "[::1]" | "::1")) {
            let name = &service.name;
            self.notes.push(format!(
                "{name}: port {outside} is for this machine alone, and stays closed; from here ask the box itself, \
                 on its port {inside}"
            ));
            return Ok(());
        }
        let (outside, inside) = (range(&outside)?, range(&inside)?);
        if outside.len() != inside.len() {
            return Err("there are not as many ports outside as inside".into());
        }
        service.ports.extend(outside.zip(inside).map(|(outside, inside)| format!("{outside}:{inside}{kind}")));
        Ok(())
    }

    fn volume(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        let (kind, source, target, only_read) = if let Node::Map(_) = node {
            only(node, &["type", "source", "target", "read_only", "bind", "volume", "tmpfs"], "")?;
            let mut part = |key: &str| self.text(node.get(key));
            let only_read = part("read_only")?.as_deref() == Some("true");
            (part("type")?, part("source")?, part("target")?.unwrap_or_default(), only_read)
        } else {
            let text = self.text(node)?.unwrap_or_default();
            let parts: Vec<&str> = text.split(':').collect();
            match parts.as_slice() {
                [target] => (None, None, (*target).to_owned(), false),
                [source, target] => (None, Some((*source).to_owned()), (*target).to_owned(), false),
                [source, target, options] => {
                    let only_read = options.split(',').any(|option| option == "ro");
                    (None, Some((*source).to_owned()), (*target).to_owned(), only_read)
                }
                _ => return Err(format!("{text}: this is no volume")),
            }
        };
        let target = inside(&target).ok_or_else(|| format!("{target:?} is no folder in a box"))?;
        if kind.as_deref() == Some("tmpfs") {
            self.notes.push(format!("{}: {target} is on the disk, and not in memory", service.name));
            return Ok(());
        }
        let Some(source) = source else {
            let name = format!("{}.{}{}", self.project, service.name, target.replace(['/', ' '], "_"));
            service.volumes.push((volume_name(&name)?, target, only_read));
            return Ok(());
        };
        if !source.starts_with(['.', '/', '~']) && kind.as_deref() != Some("bind") {
            let own = self.volumes.iter().find(|(name, _)| *name == source).map(|(_, own)| own.clone());
            let own = own.ok_or_else(|| format!("{source} is not under volumes: at the end of the file"))?;
            service.volumes.push((volume_name(&own)?, target, only_read));
            return Ok(());
        }
        if source.starts_with('~') {
            return Err(format!("{source}: write the whole name, as whoever runs this is root"));
        }
        if TIME.contains(&source.as_str()) {
            return Ok(());
        }
        if source.ends_with("docker.sock") || source.ends_with("podman.sock") {
            return Err(format!("{source}: whoever has this has the machine, and it is not here"));
        }
        let path = resolved(&self.folder.join(&source));
        if only_read {
            service.shares.push((path, target, true));
            return Ok(());
        }
        let name = format!("{}.{}", self.project, source.trim_matches(['.', '/']).replace(['/', ' '], "_"));
        let empty = path.read_dir().is_ok_and(|mut entries| entries.next().is_none());
        // Once it is a volume it stays one, also if somebody puts a file into the folder later.
        if empty || !path.exists() || volume_name(&name).is_ok_and(|name| Path::new(VOLUMES).join(name).exists()) {
            // Programs in a container write there as many users, whom a folder of a person cannot tell apart.
            let name = volume_name(&name)?;
            let what = format!("{target} is the volume {name} and not {source}, which was empty: {VOLUMES}/{name}");
            self.notes.push(format!("{}: {what}", service.name));
            service.volumes.push((name, target, false));
            return Ok(());
        }
        // Root of the box writes in a folder as its owner, and that is never root of the machine.
        let of_root = path.metadata().is_ok_and(|folder| folder.is_file() || folder.uid() == 0);
        let what = if of_root {
            "belongs to root or is a file, so the box can only read it"
        } else {
            "has files, so it stays your folder. Only root of the box can write there"
        };
        self.notes.push(format!("{}: {source} {what}", service.name));
        service.shares.push((path, target, of_root));
        Ok(())
    }

    /// A secret or a config: a file of the machine that the box only reads.
    fn file(&mut self, service: &mut Service, kind: &str, node: &Node) -> Result<()> {
        let (name, target) = if let Node::Map(_) = node {
            only(node, &["source", "target", "uid", "gid", "mode"], "")?;
            if ["uid", "gid", "mode"].iter().any(|key| !matches!(node.get(key), Node::Nothing)) {
                self.notes.push(format!("{}: {kind} keep the owner and the rights of their file", service.name));
            }
            (self.text(node.get("source"))?.unwrap_or_default(), self.text(node.get("target"))?)
        } else {
            (self.text(node)?.unwrap_or_default(), None)
        };
        let found = self.files.iter().find(|(other, one, _)| *other == kind && *one == name);
        let path = found.map(|(_, _, path)| path.clone());
        let path = path.ok_or_else(|| format!("{name} is not under {kind}: at the end of the file"))?;
        let place = FILES.iter().find(|(other, _)| *other == kind).map_or("", |(_, place)| place);
        let target = target.unwrap_or(name);
        let target = if target.starts_with('/') { target } else { format!("{place}/{target}") };
        let target = inside(&target).ok_or_else(|| format!("{target:?} is no file in a box"))?;
        service.shares.push((path, target, true));
        Ok(())
    }

    fn memory(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        if let Some(text) = self.text(node)? {
            let size = text::mebibytes(&text).ok_or_else(|| format!("{text} is no size"))?;
            service.limits.extend(["--memory".into(), format!("{size}M")]);
        }
        Ok(())
    }

    fn processors(&mut self, service: &mut Service, node: &Node) -> Result<()> {
        if let Some(text) = self.text(node)? {
            let count = text.parse().ok().filter(|count: &f64| (0.01..9999.0).contains(count));
            let count = count.ok_or_else(|| format!("{text} is no number of processors"))?;
            service.limits.extend(["--cpus".into(), format!("{count:.2}")]);
        }
        Ok(())
    }
}

fn entries(node: &Node) -> Result<&[(String, Node)]> {
    match node {
        Node::Nothing => Ok(&[]),
        Node::Map(entries) => Ok(entries),
        _ => Err("there should be names with values here".into()),
    }
}

fn list(node: &Node) -> Result<&[Node]> {
    match node {
        Node::Nothing => Ok(&[]),
        Node::List(nodes) => Ok(nodes),
        _ => Err("there should be a list here".into()),
    }
}

/// Fails if there is a name that is not one of these.
fn only(node: &Node, known: &[&str], place: &str) -> Result<()> {
    match entries(node)?.iter().find(|(name, _)| !known.contains(&name.as_str())) {
        Some((name, _)) if place.is_empty() => Err(format!("a box does not know {name}")),
        Some((name, _)) => Err(format!("{place}: a box does not know {name}")),
        None => Ok(()),
    }
}

/// With the name of the registry, which is Docker Hub for whoever does not say.
fn image(name: &str) -> String {
    let first = name.split_once('/').map(|(first, _)| first);
    let has_registry = first.is_some_and(|first| first.contains(['.', ':']) || first == "localhost");
    if name.is_empty() || has_registry { name.to_owned() } else { format!("docker.io/{name}") }
}

fn volume_name(name: &str) -> Result<String> {
    let right = name.starts_with(|letter: char| letter.is_ascii_alphanumeric())
        && name.len() <= 100
        && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "-_.".contains(letter));
    right.then(|| name.to_owned()).ok_or_else(|| format!("{name:?} is no name for a volume"))
}

/// The full name of a folder in a box, without anything that leads elsewhere.
fn inside(target: &str) -> Option<String> {
    let mut parts = Path::new(target).components();
    let whole = parts.next() == Some(Component::RootDir) && parts.all(|part| matches!(part, Component::Normal(_)));
    let parts: Vec<_> = target.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    (whole && !parts.is_empty() && !target.contains(char::is_control)).then(|| format!("/{}", parts.join("/")))
}

/// Without `.` and `..`. A link on the way is a matter of `baluarte box`, which does not follow it.
fn resolved(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            part => result.push(part),
        }
    }
    result
}

fn range(text: &str) -> Result<std::ops::RangeInclusive<u16>> {
    let (first, last) = text.split_once('-').unwrap_or((text, text));
    match (first.parse(), last.parse()) {
        (Ok(first), Ok(last)) if first > 0 && first <= last => Ok(first..=last),
        _ => Err(format!("{text:?} is no port")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml;

    fn plan(file: &str) -> Result<Plan> {
        let mut variables = Variables::default();
        variables.values.insert("PASSWORD".into(), "from .env".into());
        make(&yaml::read(file)?, Path::new("/var/home/ana/My App"), variables)
    }

    fn texts(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    const FILE: &str = r#"
version: "3.8"
x-common: &common
  restart: unless-stopped
  environment: &variables {TZ: America/Sao_Paulo}
services:
  web_app:
    <<: *common
    image: ghcr.io/somebody/app:1.10
    container_name: app
    command: ["serve", "--port=80"]
    environment:
      <<: *variables
      DB_PASSWORD: ${PASSWORD}
      LEVEL: 3
    ports: ["8080:80", "53:5353/udp", "127.0.0.1:9000:9000", {target: 443, published: "8443"}]
    volumes: ["files:/srv/files", "./conf:/etc/app:ro", "/etc/localtime:/etc/localtime:ro", "./data:/data"]
    depends_on: [db]
    mem_limit: 512m
    cpus: 0.5
  db:
    image: postgres:18
    environment: [POSTGRES_PASSWORD=$PASSWORD, PASSWORD, NOT_THERE]
    volumes: [{type: volume, source: files, target: /var/lib/postgresql, read_only: true}]
    healthcheck: {test: true}
volumes:
  files:
"#;

    #[test]
    fn a_program_and_its_database_are_two_boxes() {
        let plan = plan(FILE).unwrap();
        assert_eq!(plan.project, "myapp");
        let [db, web] = plan.services.as_slice() else { panic!("{plan:?}") };
        assert_eq!((db.name.as_str(), db.image.as_str()), ("db", "docker.io/postgres:18"));
        let variables = |service: &Service| {
            service.variables.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>()
        };
        assert_eq!(variables(db), ["POSTGRES_PASSWORD=from .env", "PASSWORD=from .env"]);
        assert_eq!(db.volumes, [("myapp.files".into(), "/var/lib/postgresql".into(), true)]);
        assert!(db.start.is_empty());
        assert_eq!(web.image, "ghcr.io/somebody/app:1.10");
        assert_eq!(variables(web), ["DB_PASSWORD=from .env", "LEVEL=3", "TZ=America/Sao_Paulo"]);
        assert_eq!(web.ports, ["8080:80", "53:5353/udp", "8443:443"]);
        let volumes = [("myapp.files", "/srv/files"), ("myapp.data", "/data")];
        assert_eq!(web.volumes, volumes.map(|(name, place)| (name.into(), place.into(), false)));
        assert_eq!(web.shares, [("/var/home/ana/My App/conf".into(), "/etc/app".into(), true)]);
        assert_eq!(web.limits, ["--memory", "512M", "--cpus", "0.50"]);
        assert_eq!(web.start, ["--arguments", "--", "serve", "--port=80"]);
        assert_eq!(web.aliases, ["web_app", "app"]);
        assert_eq!((plan.reached(web), plan.reached(db)), (vec!["db"], vec!["web_app"]));
        let notes = plan.notes.join("\n");
        for said in ["port 9000 is for this machine alone", "db: healthcheck is left out", "volume/myapp.data"] {
            assert!(notes.contains(said), "{said}: {notes}");
        }
    }

    #[test]
    fn secrets_and_configs_are_files_that_a_box_reads() {
        let file = "services: {a: {image: x, secrets: [word, {source: word, target: other}], configs: [{source: conf, \
                    target: /etc/x.conf}, conf]}}\nsecrets: {word: {file: ./word.txt}}\nconfigs: {conf: {file: ../c}}";
        let service = plan(file).unwrap().services.remove(0);
        let home = "/var/home/ana";
        let wanted = [
            (format!("{home}/My App/word.txt"), "/run/secrets/word"),
            (format!("{home}/My App/word.txt"), "/run/secrets/other"),
            (format!("{home}/c"), "/etc/x.conf"),
            (format!("{home}/c"), "/conf"),
        ];
        assert_eq!(service.shares, wanted.map(|(path, place)| (path.into(), place.into(), true)));
    }

    #[test]
    fn a_folder_with_a_dockerfile_takes_the_place_of_an_image() {
        let file = "services:\n a: {build: .}\n b: {image: shop, build: {context: ../b, dockerfile: x/y, target: last, \
                    args: {V: 1, PASSWORD: }, tags: [z]}}\n c: {image: shop}\n d: {image: other}\n";
        let services = plan(file).unwrap().services;
        let found: Vec<_> = services.iter().map(|one| (one.image.as_str(), one.how.join(" "))).collect();
        let how = "--file x/y --target last --arg V=1 --arg PASSWORD=from .env".to_owned();
        let wanted = [
            ("/var/home/ana/My App", String::new()),
            ("/var/home/ana/b", how.clone()),
            ("/var/home/ana/b", how),
            ("docker.io/other", String::new()),
        ];
        assert_eq!(found, wanted);
    }

    #[test]
    fn only_a_common_network_connects() {
        let file = "services:\n a: {image: x, networks: [front]}\n b: {image: x, networks: {front: , back: {aliases: \
                    [store]}}}\n c: {image: x, networks: [back]}\n d: {image: x}\n";
        let plan = plan(file).unwrap();
        let reached: Vec<_> = plan.services.iter().map(|service| plan.reached(service)).collect();
        assert_eq!(reached, [vec!["b"], vec!["a", "c"], vec!["b"], vec![]]);
        assert_eq!(plan.services[1].aliases, ["b", "store"]);
    }

    #[test]
    fn the_program_can_be_another_one() {
        let start = |options: &str| {
            let file = format!("services: {{a: {{image: x, {options}}}}}");
            plan(&file).unwrap().services.remove(0).start
        };
        assert_eq!(start("command: sh -c 'a b'"), texts(&["--arguments", "--", "sh", "-c", "a b"]));
        let all = "entrypoint: /start -v, command: [one], user: \"1000:1000\"";
        assert_eq!(start(all), texts(&["--user", "1000:1000", "--program", "--", "/start", "-v", "one"]));
        assert_eq!(start("user: web, working_dir: /srv"), texts(&["--user", "web", "--folder", "/srv"]));
    }

    #[test]
    fn what_opens_the_machine_is_refused_and_so_is_what_nobody_knows() {
        for (options, wanted) in [
            ("privileged: true", "privileged: this would open the machine"),
            ("cap_add: [CHOWN, NET_ADMIN]", "NET_ADMIN: root of a box"),
            ("network_mode: host", "a network of its own"),
            ("networks: {x: {ipv4_address: 1.2.3.4}}", "does not know ipv4_address"),
            ("platform: linux/arm64", "another machine"),
            ("devices: [/dev/kvm]", "open the machine"),
            ("build: https://a.b/c.git", "build: \"https://a.b/c.git\" is no folder"),
            ("build: {context: ., ssh: default}", "build: a box does not know ssh"),
            ("volumes: [\"/var/run/docker.sock:/var/run/docker.sock\"]", "has the machine"),
            ("volumes: [\"other:/x\"]", "not under volumes"),
            ("volumes: [\"./a:/x/../etc\"]", "no folder in a box"),
            ("volumes: [\"./a:/\"]", "no folder in a box"),
            ("security_opt: [\"seccomp:unconfined\"]", "as closed as it is"),
            ("ports: [80]", "8080:80"),
            ("volumes: [\"${PLACE}:/data\"]", "(not set, and so empty: PLACE)"),
            ("ports: [\"1-3:1-2\"]", "as many ports"),
            ("ports: [\"0:80\"]", "no port"),
            ("depends_on: [z]", "which is not in this file"),
            ("secrets: [z]", "z is not under secrets"),
            ("depends_on: [a]", "in a circle"),
            ("deploy: {replicas: 2}", "one box for each"),
            ("colour: red", "colour: a box does not know this"),
            ("command: \"a 'b\"", "quote does not end"),
        ] {
            let error = plan(&format!("services: {{a: {{image: x, {options}}}}}")).unwrap_err();
            assert!(error.starts_with("a: ") && error.contains(wanted), "{options}: {error}");
        }
        for file in [
            "",
            "a: 1",
            "services:",
            "services: {a: {}}",
            "services: {a b: {image: x}}",
            "services: {a: {image: x}}\nmodels: {}",
            "services: {a: {image: x}}\nsecrets: {b: {environment: B}}",
            "services: {a: {image: x}}\nsecrets: {b: {}}",
        ] {
            assert!(plan(file).is_err(), "{file}");
        }
    }

    #[test]
    fn an_image_has_its_registry() {
        for (name, wanted) in [
            ("nginx", "docker.io/nginx"),
            ("a/b:1", "docker.io/a/b:1"),
            ("quay.io/a/b", "quay.io/a/b"),
            ("localhost:5000/a", "localhost:5000/a"),
        ] {
            assert_eq!(image(name), wanted);
        }
    }
}
