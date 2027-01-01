//! The connection as Windows counts it. Nothing is sent anywhere for this.

use headroom_core::{air::Air, explore::Value};
use windows_sys::Win32::{
    NetworkManagement::IpHelper::{GetTcpStatisticsEx, MIB_TCPSTATS_LH},
    Networking::WinSock::{AF_INET, AF_INET6},
};

pub fn air() -> Air {
    let mut air = Air::default();
    for row in crate::explore::wifi().unwrap_or_default() {
        air.radio = true;
        for (name, value) in row {
            if name == "WifiStrength"
                && let Value::Text(text) = value
                && let Some(strength) = text.split(' ').next().and_then(|t| t.parse().ok())
            {
                air.strength = Some(strength);
            }
        }
    }
    for family in [AF_INET, AF_INET6] {
        let mut all = MIB_TCPSTATS_LH::default();
        // SAFETY: `all` is the structure that Windows fills.
        if unsafe { GetTcpStatisticsEx(&mut all, u32::from(family)) } == 0 {
            air.sent += u64::from(all.dwOutSegs);
            air.again += u64::from(all.dwRetransSegs);
        }
    }
    air
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_counts_what_is_sent() {
        let begun = std::time::Instant::now();
        let air = super::air();
        println!("{air:?} in {:?}", begun.elapsed());
        assert!(air.sent > 0 && air.again <= air.sent);
        assert!(air.strength.is_none_or(|s| (-120.0..0.0).contains(&s)));
    }
}
