//! Tries the way to the internet, only when the person presses the button.
//! It asks for the same tiny page that Windows itself uses to see if the internet works.

use headroom_core::internet::{Echo, Fetch, Way};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs},
    sync::mpsc::channel,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, INVALID_HANDLE_VALUE},
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
            GetAdaptersAddresses, ICMP_ECHO_REPLY, IP_ADAPTER_ADDRESSES_LH, IcmpCloseHandle,
            IcmpCreateFile, IcmpSendEcho,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN},
};

const IF_TYPE_LOOPBACK: u32 = 24;
const PATIENCE: Duration = Duration::from_secs(5);
/// A well-known address, asked only when names do not work. Nothing is sent, only a door is knocked on.
const KNOWN: &str = "1.1.1.1:443";

/// A page with known text.
#[derive(Clone, Copy)]
pub struct Site<'a> {
    pub host: &'a str,
    pub port: u16,
    pub path: &'a str,
    pub text: &'a str,
}

pub const WINDOWS_TEST: Site = Site {
    host: "www.msftconnecttest.com",
    port: 80,
    path: "/connecttest.txt",
    text: "Microsoft Connect Test",
};

struct Local {
    connected: bool,
    address: bool,
    router: Option<Ipv4Addr>,
}

/// # Safety
/// `address` is null or points to a socket address that Windows wrote.
unsafe fn ipv4(address: *const SOCKADDR) -> Option<Ipv4Addr> {
    // SAFETY: the family says which structure it is.
    unsafe {
        if address.is_null() || (*address).sa_family != AF_INET {
            return None;
        }
        let bytes = (*address.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
        Some(Ipv4Addr::from(bytes.to_ne_bytes()))
    }
}

/// What the laptop knows about its own connection. Sends nothing.
fn local() -> Option<Local> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    // The list can grow between two calls, so a few tries.
    for _ in 0..3 {
        // u64 elements give the alignment that the structures need.
        let mut space = vec![0u64; (size as usize).div_ceil(8)];
        let first = space.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the buffer has `size` bytes.
        let result = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                flags,
                std::ptr::null(),
                first,
                &mut size,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        let mut found = Local {
            connected: false,
            address: false,
            router: None,
        };
        // Windows has other words for "there is no adapter at all".
        if result != 0 {
            return None;
        }
        let mut next: *const IP_ADAPTER_ADDRESSES_LH = first;
        // SAFETY: a list that Windows wrote into our buffer, which lives until the end of the loop.
        unsafe {
            while let Some(adapter) = next.as_ref() {
                next = adapter.Next;
                // An adapter without a router is a virtual one, or one that did not get an address.
                if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_LOOPBACK {
                    continue;
                }
                let real = adapter.PhysicalAddressLength > 0;
                let mut router = adapter.FirstGatewayAddress;
                let has_router = !router.is_null();
                while let Some(one) = router.as_ref() {
                    if let Some(ip) = ipv4(one.Address.lpSockaddr) {
                        found.router.get_or_insert(ip);
                    }
                    router = one.Next;
                }
                found.connected |= real || has_router;
                let mut own = adapter.FirstUnicastAddress;
                while let Some(one) = own.as_ref() {
                    let ip = ipv4(one.Address.lpSockaddr);
                    let v6 = (*one.Address.lpSockaddr).sa_family == AF_INET6;
                    // 169.254 is what Windows makes up when no router answers.
                    let proper = ip.is_some_and(|ip| !ip.is_link_local()) || v6;
                    found.address |= has_router && proper;
                    own = one.Next;
                }
            }
        }
        return Some(found);
    }
    None
}

/// Whether any network is there. Sends nothing.
pub fn online() -> Option<bool> {
    local().map(|l| l.address)
}

/// The address of the router. Sends nothing.
pub(crate) fn router() -> Option<Ipv4Addr> {
    local()?.router
}

/// Some short calls to the router, as `ping` does.
pub(crate) fn echo(to: Ipv4Addr, sent: u32) -> Option<Echo> {
    // SAFETY: takes nothing; the handle is closed below.
    let handle = unsafe { IcmpCreateFile() };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let data = [0u8; 32];
    let mut space = [0u64; 32];
    let mut result = Echo {
        sent,
        back: 0,
        time: 0.0,
    };
    for _ in 0..result.sent {
        // SAFETY: open handle; both sizes match their buffers. The answer starts with one ICMP_ECHO_REPLY.
        unsafe {
            let count = IcmpSendEcho(
                handle,
                u32::from_ne_bytes(to.octets()),
                data.as_ptr().cast(),
                data.len() as u16,
                std::ptr::null(),
                space.as_mut_ptr().cast(),
                size_of_val(&space) as u32,
                1000,
            );
            let reply = &*space.as_ptr().cast::<ICMP_ECHO_REPLY>();
            if count > 0 && reply.Status == 0 {
                result.back += 1;
                result.time += f64::from(reply.RoundTripTime);
            }
        }
    }
    // SAFETY: closes the handle once.
    unsafe { IcmpCloseHandle(handle) };
    result.time /= f64::from(result.back.max(1));
    Some(result)
}

/// Windows can take very long to say that a name does not exist, so it is only waited for a while.
fn addresses(host: &str, port: u16) -> Vec<SocketAddr> {
    let host = host.to_string();
    let (send, answer) = channel();
    std::thread::spawn(move || {
        let list = (host.as_str(), port)
            .to_socket_addrs()
            .map(Iterator::collect);
        // Nobody listens any more if it took too long.
        let _ = send.send(list.unwrap_or_default());
    });
    answer.recv_timeout(PATIENCE).unwrap_or_default()
}

fn fetch(site: Site, addresses: &[SocketAddr]) -> Fetch {
    let ask = |address: &SocketAddr| -> std::io::Result<String> {
        let mut stream = TcpStream::connect_timeout(address, PATIENCE)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            site.path, site.host
        );
        stream.write_all(request.as_bytes())?;
        let mut bytes = Vec::new();
        // The real page is tiny. A sign-in page can be large, and its start is enough.
        stream.take(4096).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    // One of each kind at most, so a broken IPv6 does not hide a working IPv4, and nobody waits long.
    let four = addresses.iter().find(|a| a.is_ipv4());
    let six = addresses.iter().find(|a| a.is_ipv6());
    for address in four.into_iter().chain(six) {
        let start = Instant::now();
        if let Ok(answer) = ask(address)
            && !answer.is_empty()
        {
            let right = answer.starts_with("HTTP/1.1 200") && answer.contains(site.text);
            return if right {
                Fetch::Right(start.elapsed().as_secs_f64() * 1000.0)
            } else {
                Fetch::Other
            };
        }
    }
    Fetch::Failed
}

/// Checks link by link. `told` hears the name of each step, and stops everything by returning false.
pub fn way(site: Site, told: impl Fn(&str) -> bool) -> Option<Way> {
    let mut way = Way::default();
    if !told("Looking at this laptop's connection") {
        return None;
    }
    let local = local();
    way.connected = local.as_ref().map(|l| l.connected);
    way.address = local.as_ref().filter(|l| l.connected).map(|l| l.address);
    if way.connected == Some(false) {
        return Some(way);
    }
    if !told("Calling your router") {
        return None;
    }
    way.router = local.and_then(|l| l.router).and_then(|to| echo(to, 4));
    if !told("Looking up a website name") {
        return None;
    }
    let found = addresses(site.host, site.port);
    way.names = Some(!found.is_empty());
    if !told("Opening a small test page") {
        return None;
    }
    if found.is_empty() {
        let known = KNOWN.parse().ok()?;
        way.direct = Some(TcpStream::connect_timeout(&known, PATIENCE).is_ok());
    } else {
        way.page = Some(fetch(site, &found));
    }
    Some(way)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A tiny server on this laptop that always gives the same answer.
    fn server(answer: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("opens");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut request = [0u8; 512];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        port
    }

    fn page(port: u16) -> Fetch {
        let site = Site {
            host: "localhost",
            port,
            path: "/",
            text: "expected words",
        };
        fetch(site, &addresses("localhost", port))
    }

    #[test]
    fn the_right_page_a_sign_in_page_and_silence_are_told_apart() {
        let right = server("HTTP/1.1 200 OK\r\n\r\nexpected words");
        assert!(matches!(page(right), Fetch::Right(_)));
        let moved = server("HTTP/1.1 302 Found\r\nLocation: http://hotel.test\r\n\r\n");
        assert_eq!(page(moved), Fetch::Other);
        let replaced = server("HTTP/1.1 200 OK\r\n\r\nPlease sign in");
        assert_eq!(page(replaced), Fetch::Other);
        let closed = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("address")
            .port();
        assert_eq!(page(closed), Fetch::Failed);
    }

    #[test]
    fn a_name_that_does_not_exist_is_not_found() {
        // ".invalid" is reserved, so nobody can ever own it.
        assert!(addresses("headroom.invalid", 80).is_empty());
    }

    #[test]
    fn stopping_works_and_this_laptop_answers_its_own_call() {
        assert_eq!(way(WINDOWS_TEST, |_| false), None);
        let own = echo(Ipv4Addr::LOCALHOST, 4).expect("handle");
        assert_eq!(own.back, 4);
        assert!(local().is_some());
    }
}
