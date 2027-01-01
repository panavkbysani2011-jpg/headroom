//! Which app talks to the outside right now, and how good the way to the router is. Only what Windows knows anyway:
//! never what is sent.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    net::IpAddr,
};

/// One open connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub app: String,
    pub to: IpAddr,
    pub port: u16,
}

/// All connections of one app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Online {
    pub app: String,
    pub links: usize,
    /// Different addresses outside this home or school network, the one with most connections first.
    pub places: Vec<IpAddr>,
    /// Devices in the same network, such as a printer.
    pub near: usize,
    /// Connections over a door that is not encrypted by its own rules.
    pub open: usize,
    pub kinds: Vec<&'static str>,
}

/// Whether this address is this laptop itself.
pub fn own(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

/// Whether this address is in the same network, behind the same router.
pub fn near(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.is_private() || v4.is_link_local(),
            None => v6.is_unicast_link_local() || v6.is_unique_local(),
        },
    }
}

/// What the number of the door is usually for.
pub fn kind(port: u16) -> &'static str {
    match port {
        443 | 8443 => "web, encrypted",
        80 | 8080 => "web, not encrypted",
        53 => "names of sites, not encrypted",
        853 => "names of sites, encrypted",
        25 | 110 | 143 | 465 | 587 | 993 | 995 => "mail",
        22 => "remote command line",
        3389 => "remote desktop",
        139 | 445 => "shared folders",
        631 | 9100 => "printing",
        5222 | 5223 | 5228..=5230 => "messages that wait for you",
        1935 | 3478..=3481 | 19302..=19309 => "calls and video",
        6881..=6889 => "file sharing between people",
        _ => "something of its own",
    }
}

fn unprotected(port: u16) -> bool {
    matches!(port, 80 | 8080 | 53 | 110 | 143 | 25)
}

/// The apps that are connected, the one with most connections first.
pub fn together(links: &[Link]) -> Vec<Online> {
    let mut apps: BTreeMap<&str, Vec<&Link>> = BTreeMap::new();
    for link in links.iter().filter(|l| !own(l.to)) {
        apps.entry(&link.app).or_default().push(link);
    }
    let mut all: Vec<Online> = apps
        .into_iter()
        .map(|(app, list)| {
            let mut places: BTreeMap<IpAddr, usize> = BTreeMap::new();
            for link in list.iter().filter(|l| !near(l.to)) {
                *places.entry(link.to).or_default() += 1;
            }
            let mut places: Vec<(IpAddr, usize)> = places.into_iter().collect();
            places.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            let close: BTreeSet<IpAddr> = { list.iter().map(|l| l.to) }
                .filter(|ip| near(*ip))
                .collect();
            let kinds: BTreeSet<&str> = list.iter().map(|l| kind(l.port)).collect();
            Online {
                app: app.to_string(),
                links: list.len(),
                places: places.into_iter().map(|(ip, _)| ip).collect(),
                near: close.len(),
                open: { list.iter() }
                    .filter(|l| !near(l.to) && unprotected(l.port))
                    .count(),
                kinds: kinds.into_iter().collect(),
            }
        })
        .collect();
    all.sort_by(|a, b| b.links.cmp(&a.links).then_with(|| a.app.cmp(&b.app)));
    all
}

/// Who runs the computer with this name. Large sites rent computers from others, so the name of the computer often
/// names the landlord and not the site.
pub fn owner(host: &str) -> String {
    const KNOWN: [(&str, &str); 14] = [
        ("1e100.net", "Google"),
        ("googleusercontent.com", "Google's rented computers"),
        ("cloudfront.net", "Amazon's network for many sites"),
        ("amazonaws.com", "Amazon's rented computers"),
        ("akamaitechnologies.com", "Akamai, a network for many sites"),
        ("akamai.net", "Akamai, a network for many sites"),
        ("fbcdn.net", "Meta"),
        ("facebook.com", "Meta"),
        ("whatsapp.net", "WhatsApp"),
        ("msedge.net", "Microsoft"),
        ("microsoft.com", "Microsoft"),
        ("azure.com", "Microsoft's rented computers"),
        ("github.com", "GitHub"),
        ("cloudflare.com", "Cloudflare, a network for many sites"),
    ];
    let host = host.trim_end_matches('.').to_lowercase();
    let fits = |end: &str| host == end || host.ends_with(&format!(".{end}"));
    if let Some((_, name)) = KNOWN.iter().find(|(end, _)| fits(end)) {
        return (*name).to_string();
    }
    let parts: Vec<&str> = host.split('.').collect();
    // "co.uk" and the like need one part more.
    let short =
        parts.len() >= 3 && parts[parts.len() - 2].len() <= 3 && parts[parts.len() - 1].len() == 2;
    let keep = if short { 3 } else { 2 };
    parts[parts.len().saturating_sub(keep)..].join(".")
}

/// The way to the router over the last minutes: what each call took, None when no answer came.
#[derive(Clone, Debug, Default)]
pub struct Way {
    calls: VecDeque<Option<f64>>,
}

/// Calls that are kept, one every two seconds.
pub const CALLS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Unknown,
    Good,
    Slow,
    Jumpy,
    Losing,
    Silent,
}

impl Way {
    pub fn push(&mut self, call: Option<f64>) {
        self.calls.push_back(call);
        while self.calls.len() > CALLS {
            self.calls.pop_front();
        }
    }

    pub fn calls(&self) -> impl Iterator<Item = Option<f64>> + '_ {
        self.calls.iter().copied()
    }

    pub fn last(&self) -> Option<f64> {
        self.calls.back().copied().flatten()
    }

    fn sorted(&self) -> Vec<f64> {
        let mut all: Vec<f64> = self.calls.iter().flatten().copied().collect();
        all.sort_by(f64::total_cmp);
        all
    }

    pub fn usual(&self) -> Option<f64> {
        let all = self.sorted();
        all.get(all.len() / 2).copied()
    }

    pub fn worst(&self) -> Option<f64> {
        self.sorted().last().copied()
    }

    /// The share of calls without an answer.
    pub fn lost(&self) -> f64 {
        let lost = self.calls.iter().filter(|c| c.is_none()).count();
        lost as f64 / self.calls.len().max(1) as f64
    }

    pub fn verdict(&self) -> Verdict {
        if self.calls.len() < 3 {
            return Verdict::Unknown;
        }
        let all = self.sorted();
        let Some(usual) = self.usual() else {
            // Some routers never answer such calls, although everything works.
            return Verdict::Silent;
        };
        let late = all[(all.len() * 9 / 10).min(all.len() - 1)];
        match () {
            () if self.calls.len() >= 10 && self.lost() >= 0.05 => Verdict::Losing,
            () if usual >= 30.0 => Verdict::Slow,
            () if all.len() >= 10 && late >= 50.0 && late >= usual * 5.0 => Verdict::Jumpy,
            () => Verdict::Good,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(app: &str, to: &str, port: u16) -> Link {
        Link {
            app: app.into(),
            to: to.parse().expect("address"),
            port,
        }
    }

    #[test]
    fn connections_are_counted_by_app_and_the_laptop_itself_is_left_out() {
        let all = together(&[
            link("notes", "203.0.113.5", 443),
            link("browser", "203.0.113.7", 443),
            link("browser", "203.0.113.7", 443),
            link("browser", "203.0.113.9", 80),
            link("browser", "192.168.1.20", 9100),
            link("browser", "127.0.0.1", 5000),
            link("server", "::1", 5000),
        ]);
        assert_eq!(all.len(), 2, "one that talks only to itself is not online");
        assert_eq!(all[0].app, "browser");
        assert_eq!((all[0].links, all[0].places.len(), all[0].near), (4, 2, 1));
        assert_eq!(all[0].places[0].to_string(), "203.0.113.7");
        assert_eq!(all[0].open, 1, "the door for pages that are not encrypted");
        assert_eq!(all[1].open, 0);
    }

    #[test]
    fn addresses_behind_the_same_router_are_near() {
        for ip in [
            "10.0.0.4",
            "192.168.0.9",
            "169.254.1.1",
            "fe80::1",
            "::ffff:192.168.0.9",
        ] {
            assert!(near(ip.parse().expect("address")), "{ip}");
        }
        assert!(!near("203.0.113.5".parse().expect("address")));
        assert!(own("::ffff:127.0.0.1".parse().expect("address")));
    }

    #[test]
    fn a_computer_name_becomes_an_owner() {
        assert_eq!(owner("lhr25s34-in-f14.1e100.net."), "Google");
        assert_eq!(owner("a.b.example.org"), "example.org");
        assert_eq!(owner("mail.school.ac.uk"), "school.ac.uk");
        assert_eq!(owner("notmicrosoft.com"), "notmicrosoft.com");
    }

    #[test]
    fn the_way_is_judged_by_many_calls_and_not_by_one() {
        let judged = |calls: &[Option<f64>]| {
            let mut way = Way::default();
            calls.iter().for_each(|c| way.push(*c));
            way.verdict()
        };
        assert_eq!(judged(&[Some(2.0)]), Verdict::Unknown);
        assert_eq!(judged(&[Some(2.0); 12]), Verdict::Good);
        assert_eq!(judged(&[Some(45.0); 12]), Verdict::Slow);
        assert_eq!(judged(&[None; 12]), Verdict::Silent);
        let mut some = [Some(3.0); 20];
        some[4] = None;
        assert_eq!(judged(&some), Verdict::Losing);
        let mut jumps = [Some(3.0); 20];
        for late in &mut jumps[..4] {
            *late = Some(140.0);
        }
        assert_eq!(judged(&jumps), Verdict::Jumpy);
        let mut one = [Some(3.0); 20];
        one[7] = Some(200.0);
        assert_eq!(judged(&one), Verdict::Good, "one late answer is normal");
    }

    #[test]
    fn only_the_last_calls_are_kept() {
        let mut way = Way::default();
        (0..200).for_each(|i| way.push(Some(f64::from(i))));
        assert_eq!(way.calls().count(), CALLS);
        assert_eq!(way.last(), Some(199.0));
    }
}
