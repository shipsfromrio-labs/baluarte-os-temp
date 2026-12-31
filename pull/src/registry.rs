//! The "OCI Distribution Specification", as much of it as reading an image takes.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

const LISTS: &[&str] =
    &["application/vnd.oci.image.index.v1+json", "application/vnd.docker.distribution.manifest.list.v2+json"];
const MANIFESTS: &[&str] =
    &["application/vnd.oci.image.manifest.v1+json", "application/vnd.docker.distribution.manifest.v2+json"];
/// Descriptions are small. A server that sends more than this does not send one.
const LONGEST: &str = "8M";
/// The user and the password for a registry, in two lines of a file with its name. Only root reads them.
const LOGINS: &str = "/var/lib/baluarte/registry";

/// Where an image is, and which one of those with that name.
#[derive(Debug, PartialEq, Eq)]
pub struct Image {
    pub host: String,
    pub path: String,
    /// A tag, or a digest, which is the same for ever.
    pub version: String,
}

/// Reads names as Docker does, but the registry has to be there: whoever leaves it out trusts whichever comes first.
pub fn parse(name: &str) -> Option<Image> {
    let (host, rest) = name.split_once('/')?;
    let (rest, digest) = rest.split_once('@').map_or((rest, None), |(rest, digest)| (rest, Some(digest)));
    let (path, tag) = rest.split_once(':').unwrap_or((rest, "latest"));
    let only = |text: &str, more: &str| {
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || more.as_bytes().contains(&byte))
    };
    let right = is_host(host)
        && path.split('/').all(|part| only(part, "._-") && !part.starts_with('.'))
        && only(tag, "._-")
        && digest.is_none_or(|digest| sum(digest).is_some());
    let path = if host == "docker.io" && !path.contains('/') { format!("library/{path}") } else { path.into() };
    right.then(|| Image { host: host.into(), path, version: digest.unwrap_or(tag).into() })
}

/// Whether this can only be the name of a registry. It is part of an address, and the name of a file.
pub fn is_host(host: &str) -> bool {
    host.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-:".contains(&byte))
        && host.starts_with(|first: char| first.is_ascii_alphanumeric())
        && (host.contains(['.', ':']) || host == "localhost")
}

/// The hexadecimal part of a digest.
fn sum(digest: &str) -> Option<&str> {
    let sum = digest.strip_prefix("sha256:")?;
    (sum.len() == 64 && sum.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))).then_some(sum)
}

fn digest_of(entry: &Value) -> io::Result<&str> {
    let digest = entry["digest"].as_str().filter(|digest| sum(digest).is_some());
    digest.ok_or_else(|| io::Error::other("the image names a part without its SHA-256"))
}

/// Who we say that we are.
#[derive(Clone)]
struct Login {
    user: String,
    password: String,
}

impl Login {
    fn read(file: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(file)?;
        let (user, password) = text.split_once('\n').unwrap_or_default();
        let password = password.strip_suffix('\n').unwrap_or(password);
        // Basic authentication has a colon after the user, and no way to write one in the name.
        let right = !user.is_empty() && !user.contains(':') && !password.is_empty();
        if !right || [user, password].iter().any(|text| text.contains(char::is_control)) {
            return Err(io::Error::other("this needs a user without a colon and a password, each in one line"));
        }
        Ok(Self { user: user.into(), password: password.into() })
    }

    /// The line for a file of settings of curl.
    fn line(&self) -> String {
        format!("user = {}\n", quote(&format!("{}:{}", self.user, self.password)))
    }
}

/// What goes along with every request, once the registry asked for it.
enum Pass {
    Nothing,
    /// Short-lived, and for this image only. For a public one anybody gets it.
    Token(String),
    /// Some registries take the password itself.
    Password(Login),
}

pub struct Registry<'a> {
    image: &'a Image,
    file: PathBuf,
    address: String,
    login: Option<Login>,
    pass: Pass,
}

/// Whether the registry takes the login in this file. `folder` is for what it answers.
pub fn check(host: &str, login: &Path, folder: &Path) -> io::Result<()> {
    if !is_host(host) {
        return Err(io::Error::other(format!("{host} is not the name of a registry, like ghcr.io")));
    }
    let image = Image { host: host.into(), path: String::new(), version: String::new() };
    let mut registry = Registry::new(&image, folder)?;
    registry.login = Some(Login::read(login)?);
    // This address is there for nothing but this question.
    let url = format!("{}/v2/", registry.server());
    let (mut code, asks) = registry.fetch(&url, true)?;
    if code == "200" {
        return Err(io::Error::other(format!("{host} asks nobody for a password")));
    }
    if code == "401" {
        registry.pass = registry.ask(&asks)?;
        code = registry.fetch(&url, true)?.0;
    }
    if code == "200" { Ok(()) } else { Err(io::Error::other(format!("{host} did not take this login ({code})"))) }
}

impl<'a> Registry<'a> {
    pub fn new(image: &'a Image, folder: &Path) -> io::Result<Self> {
        let login = match Login::read(&Path::new(LOGINS).join(&image.host)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            login => Some(login?),
        };
        let mut registry =
            Self { image, file: folder.join("part"), address: String::new(), login, pass: Pass::Nothing };
        registry.address = format!("{}/v2/{}", registry.server(), image.path);
        Ok(registry)
    }

    /// The one name that does not leave this machine needs no certificate, as in Docker.
    fn is_local(&self) -> bool {
        self.image.host.split(':').next() == Some("localhost")
    }

    fn server(&self) -> String {
        let host = if self.image.host == "docker.io" { "registry-1.docker.io" } else { &self.image.host };
        format!("{}://{host}", if self.is_local() { "http" } else { "https" })
    }

    /// The digest and the manifest of the image for this kind of processor.
    pub fn manifest(&mut self) -> io::Result<(String, Value)> {
        let image = self.image;
        let digest = self.get("manifests", &image.version, true)?;
        let found: Value = serde_json::from_slice(&fs::read(&self.file)?)?;
        // Most images are a list with one for each kind of processor. The digest of the list covers them all.
        let Some(manifests) = found["manifests"].as_array() else { return Ok((digest, found)) };
        let ours = manifests.iter().find(|entry| {
            let platform = &entry["platform"];
            platform["os"] == "linux" && platform["architecture"] == "amd64"
        });
        let ours = ours.ok_or_else(|| io::Error::other("there is no such image for this kind of processor"))?;
        self.get("manifests", digest_of(ours)?, true)?;
        Ok((digest, serde_json::from_slice(&fs::read(&self.file)?)?))
    }

    /// A small part of the image, by its entry in the manifest.
    pub fn part(&mut self, entry: &Value) -> io::Result<Vec<u8>> {
        self.get("blobs", digest_of(entry)?, true)?;
        fs::read(&self.file)
    }

    /// The file with a part of the image. It is there until the next one comes.
    pub fn file(&mut self, entry: &Value) -> io::Result<PathBuf> {
        self.get("blobs", digest_of(entry)?, false)?;
        Ok(self.file.clone())
    }

    /// Gets something into the file, and returns its digest. If the name of it is a digest, that has to be it.
    fn get(&mut self, kind: &str, name: &str, small: bool) -> io::Result<String> {
        let url = format!("{}/{kind}/{name}", self.address);
        let (mut code, mut asks) = self.fetch(&url, small)?;
        if code == "401" && matches!(self.pass, Pass::Nothing) {
            self.pass = self.ask(&asks)?;
            (code, asks) = self.fetch(&url, small)?;
        }
        match code.as_str() {
            "200" => {}
            "401" | "403" | "404" => {
                let image = self.image;
                let name = format!("{}/{}:{}", image.host, image.path, image.version);
                let or = match self.login {
                    Some(_) => "your login may not read it".into(),
                    None => format!("it needs a login: baluarte box login {}", image.host),
                };
                return Err(io::Error::other(format!("there is no {name}, or {or} ({code})")));
            }
            "429" => {
                return Err(io::Error::other("the registry wants fewer visits from this address; try again later"));
            }
            _ => return Err(io::Error::other(format!("the registry answered {code} {asks}"))),
        }
        let output = output(Command::new("sha256sum").stdin(fs::File::open(&self.file)?))?;
        let got = format!("sha256:{}", output.split(' ').next().unwrap_or_default());
        if sum(name).is_some() && got != name {
            return Err(io::Error::other(format!("the registry sent {got}, and not {name}")));
        }
        Ok(got)
    }

    /// Returns the code of the answer, and what the registry asks for before it gives something out.
    fn fetch(&self, url: &str, small: bool) -> io::Result<(String, String)> {
        let mut curl = curl();
        curl.arg("--output").arg(&self.file);
        curl.args(["--header", &format!("Accept: {}", [LISTS, MANIFESTS].concat().join(", "))]);
        curl.args(["--write-out", "%{http_code} %header{www-authenticate}"]);
        if small {
            curl.args(["--max-filesize", LONGEST]);
        }
        // curl does not pass this on to another server, and the big parts come from one that would refuse it.
        let secret = match &self.pass {
            Pass::Nothing => String::new(),
            Pass::Token(token) => format!("header = {}\n", quote(&format!("Authorization: Bearer {token}"))),
            Pass::Password(login) => login.line(),
        };
        let text = told(curl.arg("--").arg(url), &secret)?;
        let text = text.ok_or_else(|| io::Error::other(format!("{url} did not come")))?;
        let (code, asks) = text.split_once(' ').unwrap_or((&text, ""));
        Ok((code.to_owned(), asks.to_owned()))
    }

    /// What the registry wants to see: the password, or a token that it gives out at the address that it names. If we
    /// have no login, anybody gets one for a public image.
    fn ask(&self, asks: &str) -> io::Result<Pass> {
        let host = &self.image.host;
        if asks.get(..6).is_some_and(|kind| kind.eq_ignore_ascii_case("basic ")) {
            let login = self.login.clone().map(Pass::Password);
            return login.ok_or_else(|| io::Error::other(format!("{host} needs a login: baluarte box login {host}")));
        }
        // The registry chooses who sees the password, but nobody on the way does.
        let local = self.is_local();
        let safe = |realm: &&str| realm.starts_with("https://") || (local && realm.starts_with("http://localhost:"));
        let realm = field(asks, "realm").filter(safe);
        let realm = realm.ok_or_else(|| io::Error::other(format!("{host} asks for what we do not know: {asks}")))?;
        let mut curl = curl();
        curl.args(["--fail", "--get", "--max-filesize", LONGEST]);
        if let Some(service) = field(asks, "service") {
            curl.args(["--data-urlencode", &format!("service={service}")]);
        }
        if !self.image.path.is_empty() {
            curl.args(["--data-urlencode", &format!("scope=repository:{}:pull", self.image.path)]);
        }
        let secret = self.login.as_ref().map(Login::line).unwrap_or_default();
        let answer = told(curl.args(["--", realm]), &secret)?.ok_or_else(|| match self.login {
            Some(_) => io::Error::other(format!("{host} did not take this login")),
            None => io::Error::other(format!("{host} gives this to nobody without a login: baluarte box login {host}")),
        })?;
        let answer: Value = serde_json::from_str(&answer)?;
        let token = answer["token"].as_str().or(answer["access_token"].as_str());
        let token = token.filter(|token| token.bytes().all(|byte| byte.is_ascii_graphic()));
        let token = token.map(|token| Pass::Token(token.to_owned()));
        token.ok_or_else(|| io::Error::other("the registry gave no token"))
    }
}

fn curl() -> Command {
    let mut curl = Command::new("curl");
    curl.args(["--location", "--proto", "=https,http", "--proto-redir", "=https", "--retry", "2"]);
    curl.args(["--retry-max-time", "60", "--silent", "--show-error"]);
    curl
}

/// Runs curl with these settings too, and returns what it says, or nothing if it failed. What is secret comes this way,
/// because everybody on the machine can read the words of a command.
fn told(curl: &mut Command, settings: &str) -> io::Result<Option<String>> {
    // This option comes first: after the "--" it would be the name of a server.
    let mut whole = Command::new(curl.get_program());
    whole.args(["--config", "-"]).args(curl.get_args());
    let mut child = whole.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    child.stdin.take().map(|mut input| input.write_all(settings.as_bytes())).transpose()?;
    let done = child.wait_with_output()?;
    Ok(done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned()))
}

/// Text as a file of settings of curl has it.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn output(command: &mut Command) -> io::Result<String> {
    let done = command.stderr(Stdio::inherit()).output()?;
    if !done.status.success() {
        return Err(io::Error::other(format!("{} failed", command.get_program().display())));
    }
    String::from_utf8(done.stdout).map_err(io::Error::other)
}

/// One field of `Bearer realm="...",service="..."`.
fn field<'a>(asks: &'a str, name: &str) -> Option<&'a str> {
    let fields = asks.strip_prefix("Bearer ").or_else(|| asks.strip_prefix("bearer "))?;
    let start = fields.split(',').find_map(|field| field.trim().strip_prefix(name)?.strip_prefix("=\""))?;
    start.strip_suffix('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_as_docker_reads_them() {
        let image = |host: &str, path: &str, version: &str| {
            Some(Image { host: host.into(), path: path.into(), version: version.into() })
        };
        let digest = format!("sha256:{}", "a1".repeat(32));
        assert_eq!(parse("docker.io/nginx"), image("docker.io", "library/nginx", "latest"));
        assert_eq!(parse("docker.io/a/b:1.2-x"), image("docker.io", "a/b", "1.2-x"));
        assert_eq!(parse("localhost:5000/a"), image("localhost:5000", "a", "latest"));
        assert_eq!(parse(&format!("ghcr.io/a/b/c:1@{digest}")), image("ghcr.io", "a/b/c", &digest));
        let wrong = ["nginx", "library/nginx", "docker.io/", "docker.io/a//b", "docker.io/../b", "docker.io/a:b:c"];
        for name in wrong.into_iter().chain(["docker.io/a@sha256:1", "docker.io/a?b", "docker.io/a b", "-o.x/a:"]) {
            assert_eq!(parse(name), None, "{name}");
        }
    }

    #[test]
    fn a_registry_has_a_name_that_is_nothing_else() {
        for host in ["ghcr.io", "localhost", "localhost:5000", "a-b.example:443"] {
            assert!(is_host(host), "{host}");
        }
        for host in ["", "ghcr", "..", ".a.b", "-o.x", "a.b/c", "a.b@c", "a.b\n"] {
            assert!(!is_host(host), "{host}");
        }
    }

    #[test]
    fn curl_gets_a_password_as_it_is() {
        let login = Login { user: "ana".into(), password: r#"a"b\c d#"#.into() };
        assert_eq!(login.line(), concat!(r#"user = "ana:a\"b\\c d#""#, "\n"));
    }

    #[test]
    fn the_registry_says_where_to_ask() {
        let asks = r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="a:b:pull""#;
        assert_eq!(field(asks, "realm"), Some("https://auth.docker.io/token"));
        assert_eq!(field(asks, "service"), Some("registry.docker.io"));
        assert_eq!(field(asks, "error"), None);
        assert_eq!(field(r#"Basic realm="x""#, "realm"), None);
    }
}
