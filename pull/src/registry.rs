//! The "OCI Distribution Specification", as much of it as reading a public image takes.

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
    let right = only(host, ".-:")
        && (host.contains(['.', ':']) || host == "localhost")
        && path.split('/').all(|part| only(part, "._-") && !part.starts_with('.'))
        && only(tag, "._-")
        && digest.is_none_or(|digest| sum(digest).is_some());
    let path = if host == "docker.io" && !path.contains('/') { format!("library/{path}") } else { path.into() };
    right.then(|| Image { host: host.into(), path, version: digest.unwrap_or(tag).into() })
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

pub struct Registry<'a> {
    image: &'a Image,
    file: PathBuf,
    address: String,
    /// What a program of the person's own computer would send too: anybody gets one for a public image.
    token: Option<String>,
}

impl<'a> Registry<'a> {
    pub fn new(image: &'a Image, folder: &Path) -> Self {
        // The one name that does not leave this machine needs no certificate, as in Docker.
        let local = image.host.split(':').next() == Some("localhost");
        let host = if image.host == "docker.io" { "registry-1.docker.io" } else { &image.host };
        let address = format!("{}://{host}/v2/{}", if local { "http" } else { "https" }, image.path);
        Self { image, file: folder.join("part"), address, token: None }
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
        if code == "401" && self.token.is_none() {
            self.token = Some(self.anybody(&asks)?);
            (code, asks) = self.fetch(&url, small)?;
        }
        match code.as_str() {
            "200" => {}
            "401" | "403" | "404" => {
                let image = self.image;
                let name = format!("{}/{}:{}", image.host, image.path, image.version);
                return Err(io::Error::other(format!("there is no {name}, or it is not for everybody ({code})")));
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
        curl.arg("--output").arg(&self.file).args(["--header", "@-"]);
        curl.args(["--write-out", "%{http_code} %header{www-authenticate}"]);
        if small {
            curl.args(["--max-filesize", LONGEST]);
        }
        // curl does not pass this on to another server, and the big parts come from one that would refuse it.
        let mut headers = format!("Accept: {}\n", [LISTS, MANIFESTS].concat().join(", "));
        if let Some(token) = &self.token {
            headers += &format!("Authorization: Bearer {token}\n");
        }
        let mut child = curl.arg("--").arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        child.stdin.take().map(|mut input| input.write_all(headers.as_bytes())).transpose()?;
        let done = child.wait_with_output()?;
        if !done.status.success() {
            return Err(io::Error::other(format!("{url} did not come")));
        }
        let text = String::from_utf8_lossy(&done.stdout).into_owned();
        let (code, asks) = text.split_once(' ').unwrap_or((&text, ""));
        Ok((code.to_owned(), asks.to_owned()))
    }

    /// The token that a registry gives to anybody who asks at the address that it names.
    fn anybody(&self, asks: &str) -> io::Result<String> {
        let realm = field(asks, "realm").filter(|realm| realm.starts_with("https://"));
        let realm =
            realm.ok_or_else(|| io::Error::other("this registry wants a password, and that does not work yet"))?;
        let mut curl = curl();
        curl.args(["--fail", "--get", "--max-filesize", LONGEST]);
        if let Some(service) = field(asks, "service") {
            curl.args(["--data-urlencode", &format!("service={service}")]);
        }
        curl.args(["--data-urlencode", &format!("scope=repository:{}:pull", self.image.path), "--", realm]);
        let answer: Value = serde_json::from_str(&output(&mut curl)?)?;
        let token = answer["token"].as_str().or(answer["access_token"].as_str());
        let token = token.filter(|token| token.bytes().all(|byte| byte.is_ascii_graphic()));
        token.map(str::to_owned).ok_or_else(|| io::Error::other("the registry gave no token"))
    }
}

fn curl() -> Command {
    let mut curl = Command::new("curl");
    curl.args(["--location", "--proto", "=https,http", "--proto-redir", "=https", "--retry", "2"]);
    curl.args(["--retry-max-time", "60", "--silent", "--show-error"]);
    curl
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
    fn the_registry_says_where_to_ask() {
        let asks = r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="a:b:pull""#;
        assert_eq!(field(asks, "realm"), Some("https://auth.docker.io/token"));
        assert_eq!(field(asks, "service"), Some("registry.docker.io"));
        assert_eq!(field(asks, "error"), None);
        assert_eq!(field(r#"Basic realm="x""#, "realm"), None);
    }
}
