//! Open connections by app, the Wi-Fi link, and how fast the router answers. Never what is sent.

use crate::{develop, net, process};
use headroom_core::online::Link;
use std::{collections::HashMap, net::IpAddr, sync::OnceLock};
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{
            FreeMibTable, GetIfTable2, GetNetworkConnectivityHint, MIB_IF_ROW2, MIB_IF_TABLE2,
            MIB_TCP_STATE_ESTAB, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
            TCP_TABLE_OWNER_PID_CONNECTIONS,
        },
        Ndis::{IF_OPER_STATUS, IfOperStatusUp},
    },
    Networking::WinSock::{
        AF_INET, AF_INET6, GetNameInfoW, NI_NAMEREQD, NL_NETWORK_CONNECTIVITY_HINT,
        NetworkConnectivityLevelHintConstrainedInternetAccess,
        NetworkConnectivityLevelHintInternetAccess, NetworkConnectivityLevelHintLocalAccess,
        NetworkConnectivityLevelHintNone, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, WSADATA, WSAStartup,
    },
};

/// Every connection that is open now, with the app that holds it.
pub fn links() -> Vec<Link> {
    let port = |raw: u32| u16::from_be(raw as u16);
    let open = MIB_TCP_STATE_ESTAB as u32;
    let kind = TCP_TABLE_OWNER_PID_CONNECTIONS;
    let four = develop::rows::<MIB_TCPROW_OWNER_PID>(&develop::table(u32::from(AF_INET), kind));
    let six = develop::rows::<MIB_TCP6ROW_OWNER_PID>(&develop::table(u32::from(AF_INET6), kind));
    let mut all: Vec<(u32, IpAddr, u16)> = { four.iter() }
        .filter(|r| r.dwState == open)
        .map(|r| {
            (
                r.dwOwningPid,
                r.dwRemoteAddr.to_ne_bytes().into(),
                port(r.dwRemotePort),
            )
        })
        .collect();
    all.extend({ six.iter() }.filter(|r| r.dwState == open).map(|r| {
        let ip = IpAddr::from(r.ucRemoteAddr);
        (r.dwOwningPid, ip.to_canonical(), port(r.dwRemotePort))
    }));
    let seen = process::everything().unwrap_or_default();
    let names: HashMap<u32, &str> = seen.iter().map(|s| (s.pid, s.app.as_str())).collect();
    all.into_iter()
        .filter_map(|(pid, to, port)| {
            Some(Link {
                app: headroom_core::plain_name(names.get(&pid)?),
                to,
                port,
            })
        })
        .collect()
}

/// What Windows itself knows about the way to the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    None,
    /// The own network answers, the internet does not.
    Local,
    /// A page to sign in stands in between.
    SignIn,
    Internet,
}

/// Asks Windows only. Sends nothing.
pub fn reach() -> Option<Reach> {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // SAFETY: fills `hint`.
    if unsafe { GetNetworkConnectivityHint(&mut hint) } != 0 {
        return None;
    }
    let known = [
        (NetworkConnectivityLevelHintNone, Reach::None),
        (NetworkConnectivityLevelHintLocalAccess, Reach::Local),
        (
            NetworkConnectivityLevelHintConstrainedInternetAccess,
            Reach::SignIn,
        ),
        (NetworkConnectivityLevelHintInternetAccess, Reach::Internet),
    ];
    { known.into_iter() }
        .find(|(level, _)| *level == hint.ConnectivityLevel)
        .map(|(_, reach)| reach)
}

/// How long the router takes to answer one call, in milliseconds. The outer None: there is no router to call.
pub fn router_time() -> Option<Option<f64>> {
    let to = net::router()?;
    let echo = net::echo(to, 1)?;
    Some((echo.back > 0).then_some(echo.time))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wifi {
    /// dBm, nearer to 0 is stronger.
    pub strength: Option<f64>,
    pub channel: Option<u32>,
    /// What the link could carry now, in bits a second: received and sent.
    pub speed: Option<(u64, u64)>,
    /// Packets that came in broken or were thrown away since the link is up.
    pub broken: u64,
}

/// The Wi-Fi link, None without one.
pub fn wifi_now() -> Option<Wifi> {
    use headroom_core::explore::Value;
    let row = { crate::explore::wifi().ok()?.into_iter() }
        .find(|row| row.iter().any(|(name, _)| name == "WifiStrength"))?;
    let mut wifi = Wifi::default();
    for (name, value) in row {
        match (name.as_str(), value) {
            ("WifiStrength", Value::Text(text)) => {
                wifi.strength = text.split(' ').next().and_then(|t| t.parse().ok());
            }
            ("WifiChannel", Value::Number(channel)) => wifi.channel = Some(channel as u32),
            _ => {}
        }
    }
    /// The number Windows uses for a part that speaks Wi-Fi.
    const WIFI: u32 = 71;
    with_parts(|parts| {
        let up: IF_OPER_STATUS = IfOperStatusUp;
        let real = |p: &&MIB_IF_ROW2| {
            // Bit 0 is a real part, bit 1 a layer on top that would count the same again.
            let flags = p.InterfaceAndOperStatusFlags._bitfield;
            p.Type == WIFI && p.OperStatus == up && flags & 1 == 1 && flags & 2 == 0
        };
        if let Some(part) = parts.iter().find(real) {
            wifi.speed = Some((part.ReceiveLinkSpeed, part.TransmitLinkSpeed));
            wifi.broken = part.InErrors + part.InDiscards;
        }
    });
    Some(wifi)
}

fn with_parts(act: impl FnOnce(&[MIB_IF_ROW2])) {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: `table` receives a list that is freed below, after its last use. The rows stand behind each other.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return;
        }
        let first = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        act(std::slice::from_raw_parts(
            first,
            (*table).NumEntries as usize,
        ));
        FreeMibTable(table.cast());
    }
}

/// Asks the network for the name of the computer at this address. Only after the person asked for it, because this is
/// a question that leaves the laptop. Can take some seconds.
pub fn name_of(ip: IpAddr) -> Option<String> {
    static READY: OnceLock<bool> = OnceLock::new();
    let ready = READY.get_or_init(|| {
        let mut data = WSADATA::default();
        // SAFETY: fills `data`. It stays ready until the program ends.
        unsafe { WSAStartup(0x202, &mut data) == 0 }
    });
    if !ready {
        return None;
    }
    let mut four = SOCKADDR_IN::default();
    let mut six = SOCKADDR_IN6::default();
    let (address, size) = match ip {
        IpAddr::V4(v4) => {
            four.sin_family = AF_INET;
            four.sin_addr.S_un.S_addr = u32::from_ne_bytes(v4.octets());
            (
                (&raw const four).cast::<SOCKADDR>(),
                size_of::<SOCKADDR_IN>(),
            )
        }
        IpAddr::V6(v6) => {
            six.sin6_family = AF_INET6;
            six.sin6_addr.u.Byte = v6.octets();
            (
                (&raw const six).cast::<SOCKADDR>(),
                size_of::<SOCKADDR_IN6>(),
            )
        }
    };
    let mut name = [0u16; 512];
    // SAFETY: the address lives through the call and has the size given, the name too.
    let result = unsafe {
        GetNameInfoW(
            address,
            size as i32,
            name.as_mut_ptr(),
            name.len() as u32,
            std::ptr::null_mut(),
            0,
            NI_NAMEREQD as i32,
        )
    };
    let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
    let name = String::from_utf16_lossy(&name[..end]);
    (result == 0 && !name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_connection_is_found_with_its_app() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").expect("door");
        let port = door.local_addr().expect("address").port();
        let _guest = std::net::TcpStream::connect(("127.0.0.1", port)).expect("guest");
        let begun = std::time::Instant::now();
        let all = links();
        println!("{} connections in {:?}", all.len(), begun.elapsed());
        let ours = all.iter().find(|l| l.port == port).expect("the guest");
        assert!(ours.to.is_loopback());
        assert!(ours.app.starts_with("headroom"), "{}", ours.app);
    }

    #[test]
    fn the_way_to_the_router_is_read_or_missing_but_never_nonsense() {
        let begun = std::time::Instant::now();
        let time = router_time();
        println!("answered: {:?} in {:?}", time, begun.elapsed());
        assert!(time.flatten().is_none_or(|t| (0.0..=1000.0).contains(&t)));
        let begun = std::time::Instant::now();
        let wifi = wifi_now();
        println!("{wifi:?} in {:?}", begun.elapsed());
        if let Some(wifi) = wifi {
            assert!(wifi.strength.is_some_and(|s| (-120.0..0.0).contains(&s)));
        }
    }

    #[test]
    fn the_name_of_this_laptop_itself_needs_no_network() {
        let name = name_of("127.0.0.1".parse().expect("address"));
        assert!(name.is_none_or(|n| !n.is_empty()));
    }
}
