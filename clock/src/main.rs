//! Sets this machine's clock to the host's when the two are apart, and otherwise touches nothing.
//!
//! A machine started from the memory of another one goes on with the hour of the freeze. KVM tells its guests
//! the host's time to well under a millisecond, through the clock device of the kernel's `ptp_kvm`. Some hosts
//! cannot answer it, and then the machine's own hardware clock does, which counts whole seconds.

use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::process::ExitCode;

const SECOND: i64 = 1_000_000_000;

const HOST_CLOCK: &str = "/dev/ptp0";
/// Asking takes microseconds, so a difference like this one is real.
const HOST_CLOCK_TOLERANCE: i64 = SECOND / 100;

const HARDWARE_CLOCK: &str = "/sys/class/rtc/rtc0/since_epoch";
/// Two clocks that agree can show whole seconds up to one apart.
const HARDWARE_CLOCK_TOLERANCE: i64 = 2 * SECOND;

fn main() -> ExitCode {
    match correction().and_then(|by| if by == 0 { Ok(()) } else { set(now(libc::CLOCK_REALTIME)? + by) }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("clock: {error}");
            ExitCode::FAILURE
        }
    }
}

/// How far to move the clock, in nanoseconds.
fn correction() -> io::Result<i64> {
    if let Ok(ahead) = host_ahead() {
        return Ok(beyond(ahead, HOST_CLOCK_TOLERANCE));
    }
    let seconds: i64 = fs::read_to_string(HARDWARE_CLOCK)?.trim().parse().map_err(io::Error::other)?;
    Ok(beyond(seconds * SECOND - now(libc::CLOCK_REALTIME)?, HARDWARE_CLOCK_TOLERANCE))
}

fn beyond(ahead: i64, tolerance: i64) -> i64 {
    if ahead.abs() < tolerance { 0 } else { ahead }
}

fn host_ahead() -> io::Result<i64> {
    let device = File::open(HOST_CLOCK)?;
    // The kernel's FD_TO_CLOCKID: an open clock device is a clock like any other.
    let host = (!device.as_raw_fd() << 3) | 3;
    let before = now(libc::CLOCK_REALTIME)?;
    let there = now(host)?;
    let after = now(libc::CLOCK_REALTIME)?;
    Ok(there - before.midpoint(after))
}

fn now(clock: libc::clockid_t) -> io::Result<i64> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `time` outlives the call.
    check(unsafe { libc::clock_gettime(clock, &raw mut time) })?;
    Ok(time.tv_sec * SECOND + time.tv_nsec)
}

fn set(time: i64) -> io::Result<()> {
    let time = libc::timespec { tv_sec: time.div_euclid(SECOND), tv_nsec: time.rem_euclid(SECOND) };
    // SAFETY: `time` outlives the call.
    check(unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &raw const time) })
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_difference_moves_the_clock() {
        assert_eq!(beyond(9, 10), 0);
        assert_eq!(beyond(-9, 10), 0);
        assert_eq!(beyond(10, 10), 10);
        assert_eq!(beyond(-3 * SECOND, HARDWARE_CLOCK_TOLERANCE), -3 * SECOND);
    }

    #[test]
    fn a_clock_moves_forward() {
        let first = now(libc::CLOCK_MONOTONIC).unwrap();
        assert!(first > 0 && now(libc::CLOCK_MONOTONIC).unwrap() >= first);
    }
}
