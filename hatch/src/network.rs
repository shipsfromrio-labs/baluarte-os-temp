//! The network of a box: one cable to the machine around it. Nothing in the box is asked to know how to use DHCP, so its
//! first process sets the address that the machine gave it.

use std::fs;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::AsRawFd;
use std::thread;
use std::time::Duration;

use crate::sys::check;

/// What systemd-nspawn calls the end of the cable that is inside.
const CARD: &[u8] = b"host0";
/// Two machines share the cable, so four addresses are enough.
const MASK: Ipv4Addr = Ipv4Addr::new(255, 255, 255, 252);

/// Sets `address`, and sends everything that is not for this box to the address before it, which is the machine's.
pub fn up(address: Ipv4Addr) -> io::Result<()> {
    let gateway = Ipv4Addr::from(u32::from(address) - 1);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // SAFETY: zero is valid for these structures of integers and one pointer, they outlive the calls, and each call reads
    // the part that was just written.
    unsafe {
        let mut request: libc::ifreq = std::mem::zeroed();
        for (to, from) in request.ifr_name.iter_mut().zip(CARD) {
            *to = *from as libc::c_char;
        }
        request.ifr_ifru.ifru_addr = internet(address);
        check(libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFADDR as _, &raw const request).into())?;
        request.ifr_ifru.ifru_netmask = internet(MASK);
        check(libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFNETMASK as _, &raw const request).into())?;
        request.ifr_ifru.ifru_flags = libc::IFF_UP as libc::c_short;
        check(libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFFLAGS as _, &raw const request).into())?;

        let mut route: libc::rtentry = std::mem::zeroed();
        route.rt_dst = internet(Ipv4Addr::UNSPECIFIED);
        route.rt_genmask = internet(Ipv4Addr::UNSPECIFIED);
        route.rt_gateway = internet(gateway);
        route.rt_flags = libc::RTF_UP | libc::RTF_GATEWAY;
        check(libc::ioctl(socket.as_raw_fd(), libc::SIOCADDRT as _, &raw const route).into())?;
    }
    meet(&socket, gateway);
    Ok(())
}

/// Waits up to three seconds until the machine has set up its end of the cable, which it does after ours. The first
/// command would otherwise find a network that swallows its first question. A machine without a network is no reason to
/// refuse the box.
fn meet(socket: &UdpSocket, gateway: Ipv4Addr) {
    for _ in 0..30 {
        // The packet is for nobody: to send it, the kernel has to ask who has that address, and remembers the answer.
        let _ = socket.send_to(&[0], (gateway, 9));
        thread::sleep(Duration::from_millis(100));
        if fs::read_to_string("/proc/net/arp").is_ok_and(|table| answered(&table, gateway)) {
            return;
        }
    }
}

/// Whether the kernel's table of neighbours has a whole entry for `address`.
fn answered(table: &str, address: Ipv4Addr) -> bool {
    let address = address.to_string();
    table.lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next() == Some(address.as_str()) && fields.nth(1) == Some("0x2")
    })
}

fn internet(address: Ipv4Addr) -> libc::sockaddr {
    let mut data: [libc::c_char; 14] = [0; 14];
    // The port comes first, and stays zero.
    for (to, from) in data[2..].iter_mut().zip(address.octets()) {
        *to = from as libc::c_char;
    }
    libc::sockaddr { sa_family: libc::AF_INET as libc::sa_family_t, sa_data: data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_neighbour_counts_once_it_has_answered() {
        let table = "IP address       HW type     Flags       HW address            Mask     Device\n\
                     10.213.1.1       0x1         0x0         00:00:00:00:00:00     *        host0\n\
                     10.213.2.1       0x1         0x2         52:54:00:12:34:56     *        host0\n";
        assert!(!answered(table, Ipv4Addr::new(10, 213, 1, 1)));
        assert!(answered(table, Ipv4Addr::new(10, 213, 2, 1)));
        assert!(!answered(table, Ipv4Addr::new(10, 213, 2, 2)));
    }
}
