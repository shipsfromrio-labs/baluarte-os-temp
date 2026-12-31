//! `hatch` is the one opening of a box, which is a system of another distribution that runs beside this one.
//!
//! ```text
//! hatch serve ADDRESS                          inside, as the first process of the box
//! hatch run NAME FOLDER PROGRAM [ARGUMENT]...  outside
//! ```
//!
//! A command that is started from outside usually brings something along: the terminal of the person, an open file, the
//! rights of whoever starts it. Here the first process of the box starts it, so it is as confined as everything else in
//! there. The terminal or the pipes that it uses are made inside too, and only their other ends come out.
//!
//! `run` exits with the command's own code, which is 128 plus the signal if a signal ended it, or with 125 if the
//! command never ran.

mod call;
mod confine;
mod image;
mod network;
mod seed;
mod serve;
mod sys;
mod user;

use std::env;
use std::ffi::OsString;
use std::io;
use std::process::ExitCode;

const NOT_RUN: u8 = 125;

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let result = match arguments.as_slice() {
        [verb, address] if verb == "serve" => match address.to_str().and_then(|text| text.parse().ok()) {
            Some(address) => serve::serve(address),
            None => Err(io::Error::other("that is not an address")),
        },
        [verb, name, folder, command @ ..] if verb == "run" && !command.is_empty() => call::call(name, folder, command),
        _ => Err(io::Error::other("usage: hatch run NAME FOLDER PROGRAM [ARGUMENT]...")),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("hatch: {error}");
            ExitCode::from(NOT_RUN)
        }
    }
}
