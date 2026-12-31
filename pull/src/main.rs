//! `pull IMAGE FOLDER [DIGEST]...` gets an image of Docker Hub or another registry, and makes a box from it.
//!
//! An image is a list of tar files, each with what changed since the one before, and a description of what to run. The
//! list has a digest, and names every other part by its own, so nothing is opened that is not what the list says. Into
//! FOLDER, which must be empty, go `tree` with the files, `image` with the description for `hatch`, `entry` with how many
//! words of its command stay when somebody gives other arguments, `volumes` with the folders where the image keeps what
//! must not get lost, and `digest`. If the image has one of these digests, nothing is there and the code is 3.
//!
//! `pull --login HOST FILE FOLDER` says whether that registry takes the user and the password in the two lines of FILE.
//!
//! `curl`, `sha256sum`, `zstd` and `tar` do the work here, as in `baluarte box`. The kernel puts the layers together.

mod layers;
mod registry;

use std::path::{Component, Path};
use std::process::ExitCode;
use std::{env, fs, io};

use serde_json::Value;

use crate::registry::Registry;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let result = match arguments.as_slice() {
        [option, host, file, folder] if option == "--login" => {
            registry::check(host, Path::new(file), Path::new(folder)).map(|()| true)
        }
        [image, folder, known @ ..] => pull(image, Path::new(folder), known),
        _ => Err(io::Error::other("usage: pull IMAGE FOLDER [DIGEST]...")),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(3),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Whether there was something to get.
fn pull(image: &str, folder: &Path, known: &[String]) -> io::Result<bool> {
    let image = registry::parse(image)
        .ok_or_else(|| io::Error::other(format!("{image} is not the name of an image, like docker.io/nginx:1.29")))?;
    eprintln!("Getting {}/{}", image.host, image.path);
    fs::create_dir_all(folder)?;
    let mut registry = Registry::new(&image, folder)?;
    let (digest, manifest) = registry.manifest()?;
    if known.contains(&digest) {
        return Ok(false);
    }
    let parts = manifest["layers"].as_array().filter(|parts| !parts.is_empty());
    let parts = parts.ok_or_else(|| io::Error::other("this is no image of a system"))?;
    let config: Value = serde_json::from_slice(&registry.part(&manifest["config"])?)?;
    let description = describe(&config["config"])?;
    let volumes = volumes(&config["config"])?;
    let entry = config["config"]["Entrypoint"].as_array().map_or(0, Vec::len);

    layers::prepare(folder)?;
    for (number, part) in parts.iter().enumerate() {
        eprintln!("Part {} of {}", number + 1, parts.len());
        layers::open(folder, number, &registry.file(part)?)?;
    }
    layers::join(folder, parts.len())?;
    fs::remove_file(folder.join("part"))?;
    fs::write(folder.join("image"), description)?;
    fs::write(folder.join("entry"), format!("{entry}\n"))?;
    fs::write(folder.join("volumes"), volumes)?;
    fs::write(folder.join("digest"), format!("{digest}\n"))?;
    Ok(true)
}

/// What `hatch` reads, with a zero byte after each: the user, the folder, how many variables, the variables, and the
/// words of the command.
fn describe(config: &Value) -> io::Result<String> {
    let text = |name: &str| config[name].as_str().unwrap_or_default().to_owned();
    let list = |name: &str| -> Vec<String> {
        let words = config[name].as_array().into_iter().flatten();
        words.filter_map(|word| word.as_str().map(str::to_owned)).collect()
    };
    let environment = list("Env");
    let mut fields = vec![text("User"), text("WorkingDir"), environment.len().to_string()];
    fields.extend(environment);
    fields.extend(list("Entrypoint"));
    fields.extend(list("Cmd"));
    if fields.iter().any(|field| field.contains('\0')) {
        return Err(io::Error::other("the description of this image is broken"));
    }
    Ok(fields.iter().map(|field| format!("{field}\0")).collect())
}

/// One folder in each line.
fn volumes(config: &Value) -> io::Result<String> {
    let mut lines = String::new();
    for volume in config["Volumes"].as_object().into_iter().flat_map(|volumes| volumes.keys()) {
        let mut parts = Path::new(volume).components();
        let whole = parts.next() == Some(Component::RootDir) && parts.all(|part| matches!(part, Component::Normal(_)));
        if !whole || volume.contains(char::is_control) {
            return Err(io::Error::other(format!("{volume:?} is no folder that an image can keep")));
        }
        // Without a double slash, or one at the end.
        let parts: Vec<_> = volume.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
        if !parts.is_empty() {
            lines += &format!("/{}\n", parts.join("/"));
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_has_every_word_apart() {
        let config = serde_json::json!({
            "User": "101", "Env": ["PATH=/bin", "A=b c"], "Entrypoint": ["/start"], "Cmd": ["-g", "daemon off;"]
        });
        let words = ["101", "", "2", "PATH=/bin", "A=b c", "/start", "-g", "daemon off;", ""];
        assert_eq!(describe(&config).unwrap(), words.join("\0"));
        assert_eq!(describe(&Value::Null).unwrap(), ["", "", "0", ""].join("\0"));
        assert!(describe(&serde_json::json!({"Cmd": ["a\0b"]})).is_err());
    }

    #[test]
    fn a_volume_is_a_folder_of_the_box() {
        let of = |name: &str| volumes(&serde_json::json!({"Volumes": {name: {}}}));
        assert_eq!(of("/var/lib/my data/").unwrap(), "/var/lib/my data\n");
        assert_eq!(of("//data/./x").unwrap(), "/data/x\n");
        assert_eq!(volumes(&Value::Null).unwrap(), "");
        for name in ["data", "/data/../etc", "/a\nb", ""] {
            assert!(of(name).is_err(), "{name:?}");
        }
    }
}
