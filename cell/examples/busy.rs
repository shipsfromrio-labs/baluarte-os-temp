//! Times a command on a machine whose CPUs are all taken, as when other agents build.
//!
//! ```text
//! busy load PROCESSES          keeps that many processes counting, until somebody ends it
//! busy starts                  starts `busy exit`, waits for it, sleeps 1 ms, and so on until somebody ends it
//! busy time CALLS COMMAND...   runs the command one time after another and prints the median and the slowest 1%
//! busy exit                    only ends: a short program for `time` to start
//! ```

use std::hint::spin_loop;
use std::io;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn main() -> io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match &words[..] {
        ["load", processes] => load(processes.parse().map_err(io::Error::other)?),
        ["starts"] => starts(),
        ["time", calls, command, rest @ ..] => time(calls.parse().map_err(io::Error::other)?, command, rest),
        ["exit"] => Ok(()),
        _ => Err(io::Error::other("usage: busy load PROCESSES | busy starts | busy time CALLS COMMAND... | busy exit")),
    }
}

fn load(processes: u32) -> io::Result<()> {
    if processes > 1 {
        let itself = std::env::current_exe()?;
        for _ in 1..processes {
            Command::new(&itself).args(["load", "1"]).spawn()?;
        }
    }
    loop {
        spin_loop();
    }
}

fn starts() -> io::Result<()> {
    let itself = std::env::current_exe()?;
    loop {
        Command::new(&itself).arg("exit").status()?;
        sleep(Duration::from_millis(1));
    }
}

fn time(calls: usize, command: &str, rest: &[&str]) -> io::Result<()> {
    let mut times = Vec::with_capacity(calls);
    for _ in 0..calls {
        let start = Instant::now();
        let status = Command::new(command).args(rest).status()?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        if !status.success() {
            return Err(io::Error::other(format!("{command}: {status}")));
        }
    }
    times.sort_by(f64::total_cmp);
    println!("half {:.3}\nslow {:.3}", times[calls / 2], times[calls * 99 / 100]);
    Ok(())
}
