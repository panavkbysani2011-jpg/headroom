//! How much data each app and each day has used, as Windows itself counts it. Amounts only, never what was sent.

use headroom_core::{plain_name, startup::store_name};
use std::{collections::HashMap, path::Path};
use windows::{
    Foundation::DateTime,
    Networking::Connectivity::{
        ConnectionProfile, DataUsageGranularity, NetworkCostType, NetworkInformation,
        NetworkUsageStates, TriStates,
    },
    core::Result,
};

const DAY: i64 = 864_000_000_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataUsed {
    /// Name, received and sent bytes, the most first.
    pub apps: Vec<(String, u64, u64)>,
    /// Received and sent bytes of each day, the oldest first. The last one is the day until now.
    pub days: Vec<(u64, u64)>,
}

const ALL: NetworkUsageStates = NetworkUsageStates {
    Roaming: TriStates::DoNotCare,
    Shared: TriStates::DoNotCare,
};

/// What the person pays for this connection, as Windows sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cost {
    /// As much as wanted.
    Free,
    /// Windows was told, or knows, that every bit counts.
    Counted,
    /// Counted, and nearly or fully used up.
    NearlyUp,
}

/// `None` without a connection to the internet.
pub fn connection_cost() -> Option<Cost> {
    let cost = NetworkInformation::GetInternetConnectionProfile()
        .ok()?
        .GetConnectionCost()
        .ok()?;
    let is = |answer: Result<bool>| answer.unwrap_or(false);
    Some(match cost.NetworkCostType().ok()? {
        _ if is(cost.OverDataLimit()) || is(cost.ApproachingDataLimit()) => Cost::NearlyUp,
        NetworkCostType::Fixed | NetworkCostType::Variable => Cost::Counted,
        NetworkCostType::Unrestricted if !is(cost.Roaming()) => Cost::Free,
        NetworkCostType::Unrestricted => Cost::Counted,
        _ => return None,
    })
}

/// The days of one network: whole days back from now.
fn days(network: &ConnectionProfile, from: i64, to: i64) -> Result<Vec<(u64, u64)>> {
    let (from, to) = (
        DateTime {
            UniversalTime: from,
        },
        DateTime { UniversalTime: to },
    );
    let list = network
        .GetNetworkUsageAsync(from, to, DataUsageGranularity::PerDay, ALL)?
        .join()?;
    list.into_iter()
        .map(|day| Ok((day.BytesReceived()?, day.BytesSent()?)))
        .collect()
}

/// What Windows calls an app: the path of its file, the name of its package, or nothing at all.
fn name(id: &str) -> String {
    if id.is_empty() {
        return "Windows and others".into();
    }
    if !id.contains('\\') {
        return store_name(id);
    }
    let file = Path::new(id).file_name().and_then(|n| n.to_str());
    let file = plain_name(file.unwrap_or(id));
    // "update" says little. The file itself knows whose it is, if it is still there.
    let place = format!(r"\\?\GLOBALROOT{id}");
    match crate::startup::about(Path::new(&place)) {
        Some((product, _)) if !product.to_lowercase().contains("windows") => product,
        // It is gone, as set-up files often are. Then only its folder says whose it was.
        _ => match headroom_core::records::home(id) {
            Some(maker) if !maker.eq_ignore_ascii_case(&file) => format!("{file}, from {maker}"),
            _ => file,
        },
    }
}

/// The last days, over every network this laptop was in. Takes about a second, so never on the thread of the window.
pub fn data_used(count: u32) -> Option<DataUsed> {
    let to = crate::startup::now_in_windows_time() as i64;
    let from = to - i64::from(count) * DAY;
    let mut used = DataUsed {
        days: vec![(0, 0); count as usize],
        ..DataUsed::default()
    };
    let mut apps: HashMap<String, (u64, u64)> = HashMap::new();
    crate::system::keep_ready();
    for network in NetworkInformation::GetConnectionProfiles().ok()? {
        let Ok(list) = days(&network, from, to) else {
            continue;
        };
        if list.iter().all(|(down, up)| down + up == 0) {
            continue;
        }
        // Counted from the newest, so a short answer still lands on the right days.
        for (sum, one) in used.days.iter_mut().rev().zip(list.iter().rev()) {
            *sum = (sum.0 + one.0, sum.1 + one.1);
        }
        let (from, to) = (
            DateTime {
                UniversalTime: from,
            },
            DateTime { UniversalTime: to },
        );
        let list = network
            .GetAttributedNetworkUsageAsync(from, to, ALL)
            .and_then(|work| work.join());
        for app in list.into_iter().flatten() {
            let (Ok(id), Ok(down), Ok(up)) =
                (app.AttributionId(), app.BytesReceived(), app.BytesSent())
            else {
                continue;
            };
            let sum = apps.entry(id.to_string()).or_default();
            *sum = (sum.0 + down, sum.1 + up);
        }
    }
    let mut named: HashMap<String, (u64, u64)> = HashMap::new();
    for (id, (down, up)) in apps {
        // Reading a file for every tiny app would take longer than the rest together.
        let name = if down + up > 1 << 20 {
            name(&id)
        } else {
            "Everything below 1 MB".into()
        };
        let sum = named.entry(name).or_default();
        *sum = (sum.0 + down, sum.1 + up);
    }
    used.apps = named.into_iter().map(|(n, (d, u))| (n, d, u)).collect();
    used.apps
        .sort_by_key(|(_, down, up)| std::cmp::Reverse(down + up));
    Some(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_of_the_connection_can_be_asked() {
        println!("cost: {:?}", connection_cost());
    }

    #[test]
    fn names_are_made_from_what_windows_gives() {
        assert_eq!(name(""), "Windows and others");
        assert_eq!(name(r"\device\nowhere\x\sample.exe"), "sample");
        assert_eq!(
            name(r"\device\x\users\y\appdata\local\Maker\update.exe"),
            "update, from Maker"
        );
        assert_eq!(
            name("5319275A.SampleDesktop_cv1g1gvanyjgm"),
            "SampleDesktop"
        );
    }

    #[test]
    fn windows_tells_the_data_of_a_week() {
        let start = std::time::Instant::now();
        // A build machine may have no network at all.
        let Some(used) = data_used(7) else {
            return;
        };
        println!("{:?}", start.elapsed());
        assert_eq!(used.days.len(), 7);
        let sum = |list: &mut dyn Iterator<Item = u64>| list.sum::<u64>() >> 20;
        let days = sum(&mut used.days.iter().map(|(d, u)| d + u));
        let apps = sum(&mut used.apps.iter().map(|(_, d, u)| d + u));
        println!("{days} MB by day, {apps} MB by app");
        for (name, down, up) in used.apps.iter().take(12) {
            println!("{name}: {} MB, {} MB", down >> 20, up >> 20);
        }
    }
}
