//! Follows the way to the internet link by link, and names the first one that is broken.

use crate::{
    checkup::Level,
    diagnose::{Action, Answer, Place, Step, Sure},
};

/// Answers of the router to a few short calls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Echo {
    pub sent: u32,
    pub back: u32,
    /// Average milliseconds of those that came back.
    pub time: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fetch {
    /// The page came as expected, after this many milliseconds.
    Right(f64),
    /// Another page came, as on hotel and station Wi-Fi that wants a sign-in.
    Other,
    Failed,
}

/// What was found out. None means it was not checked, or Windows gave no answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Way {
    /// A real adapter is connected.
    pub connected: Option<bool>,
    /// The laptop has a proper address from the router.
    pub address: Option<bool>,
    pub router: Option<Echo>,
    /// The name of a website could be turned into an address.
    pub names: Option<bool>,
    pub page: Option<Fetch>,
    /// A known address could be reached without using names. Only tried when names fail.
    pub direct: Option<bool>,
}

pub fn answer(way: &Way) -> Answer {
    use Level::{Danger, Good, Unknown, Warning};
    let row = |name, level, word, detail: String| Step {
        name,
        level,
        word,
        detail,
    };
    let unchecked = |name| {
        row(
            name,
            Unknown,
            "Not checked",
            "An earlier step has to work first, or Windows gave no answer".into(),
        )
    };
    let works = matches!(way.page, Some(Fetch::Right(_)));
    let router_answers = way.router.is_some_and(|e| e.back > 0);
    let mut steps = vec![match way.connected {
        Some(true) => row(
            "This laptop",
            Good,
            "Connected",
            "Wi-Fi or a cable is connected".into(),
        ),
        Some(false) => row(
            "This laptop",
            Danger,
            "Not connected",
            "No Wi-Fi and no cable".into(),
        ),
        None => unchecked("This laptop"),
    }];
    steps.push(match (way.address, way.router) {
        (Some(false), _) => row(
            "Router",
            Danger,
            "Gave no address",
            "Without an address the laptop cannot send anything".into(),
        ),
        (_, Some(e)) if e.back == 0 && works => row(
            "Router",
            Good,
            "Works",
            "It does not answer short calls, which some routers do on purpose".into(),
        ),
        (_, Some(e)) if e.back == 0 => row(
            "Router",
            Danger,
            "No answer",
            format!("{} short calls, none answered", e.sent),
        ),
        (_, Some(e)) => {
            let weak = e.back < e.sent || e.time >= 100.0;
            row(
                "Router",
                if weak { Warning } else { Good },
                if weak { "Weak link" } else { "Answers" },
                format!("{} of {} calls answered, {:.0} ms", e.back, e.sent, e.time),
            )
        }
        _ => unchecked("Router"),
    });
    steps.push(match (way.names, way.page, way.direct) {
        (_, Some(Fetch::Right(_)), _) | (_, _, Some(true)) => row(
            "Internet provider",
            Good,
            "Works",
            "The internet can be reached".into(),
        ),
        (_, Some(Fetch::Other), _) => row(
            "Internet provider",
            Warning,
            "Wants a sign-in",
            "Another page came back instead of the one asked for".into(),
        ),
        (Some(false), _, Some(false)) | (Some(true), Some(Fetch::Failed), _) => row(
            "Internet provider",
            Danger,
            "Not reached",
            "Nothing outside your home network answered".into(),
        ),
        _ => unchecked("Internet provider"),
    });
    steps.push(match way.names {
        Some(true) => row(
            "Website names",
            Good,
            "Found",
            "Names are turned into addresses".into(),
        ),
        Some(false) => row(
            "Website names",
            Danger,
            "Not found",
            "The name of a website could not be looked up".into(),
        ),
        None => unchecked("Website names"),
    });
    steps.push(match way.page {
        Some(Fetch::Right(ms)) if ms >= 1500.0 => row(
            "A test page",
            Warning,
            "Slow",
            format!("Opened after {:.1} s", ms / 1000.0),
        ),
        Some(Fetch::Right(ms)) => row(
            "A test page",
            Good,
            "Opened",
            format!("Opened after {ms:.0} ms"),
        ),
        Some(Fetch::Other) => row(
            "A test page",
            Warning,
            "Replaced",
            "A different page came".into(),
        ),
        Some(Fetch::Failed) => row("A test page", Danger, "Did not open", "No answer".into()),
        None => unchecked("A test page"),
    });

    let say = |title: &str, sure, level, advice: &str, action| Answer {
        title: title.into(),
        sure,
        level,
        advice: advice.into(),
        see: "Windows shows this in Settings, under Network and internet.",
        action,
        steps: steps.clone(),
    };
    let weak = way
        .router
        .is_some_and(|e| router_answers && (e.back < e.sent || e.time >= 100.0));
    match (way, way.page) {
        (
            Way {
                connected: Some(false),
                ..
            },
            _,
        ) => say(
            "The laptop is not connected to any network",
            Sure::Sure,
            Danger,
            "Turn Wi-Fi on and choose your network. Check that flight mode is off.",
            Action::Open(Place::Flight),
        ),
        (_, Some(Fetch::Other)) => say(
            "This Wi-Fi wants you to sign in first",
            Sure::Likely,
            Warning,
            "Hotels, stations and schools often do this. Open the sign-in page in your browser.",
            Action::Open(Place::SignIn),
        ),
        (_, Some(Fetch::Right(_))) if weak => say(
            "The internet works, but the link to your router is weak",
            Sure::Likely,
            Warning,
            "Move closer to the router, or remove what stands between. If other devices are slow too, restart the router.",
            Action::Nothing,
        ),
        (_, Some(Fetch::Right(ms))) if ms >= 1500.0 => say(
            "The internet works, but it is slow",
            Sure::Likely,
            Warning,
            "The link to your router is good, so the delay is further away. Check if someone at home is downloading. If it stays slow, ask your internet provider.",
            Action::Nothing,
        ),
        (_, Some(Fetch::Right(_))) => say(
            "Your internet works",
            Sure::Sure,
            Good,
            "If one website does not open, the problem is probably that website. Try it on your phone with Wi-Fi turned off. If it fails there too, wait.",
            Action::Nothing,
        ),
        (
            Way {
                address: Some(false),
                ..
            },
            _,
        ) => say(
            "Your router gave this laptop no address",
            Sure::Sure,
            Danger,
            "Turn Wi-Fi off and on again. If that does not help, unplug the router for 30 seconds.",
            Action::Open(Place::Network),
        ),
        (
            Way {
                names: Some(false),
                direct: Some(true),
                ..
            },
            _,
        ) => say(
            "Website names cannot be looked up",
            Sure::Sure,
            Danger,
            "The internet itself works, but the service that finds websites does not. Restart the router first. If other devices work, check the DNS setting of this network.",
            Action::Open(Place::Network),
        ),
        (_, Some(Fetch::Failed))
        | (
            Way {
                direct: Some(false),
                ..
            },
            _,
        ) if router_answers => say(
            "Your router works, but it has no internet",
            Sure::Sure,
            Danger,
            "The laptop is fine. Unplug the router for 30 seconds. If your phone has no internet on this Wi-Fi either, call your internet provider.",
            Action::Nothing,
        ),
        (_, Some(Fetch::Failed))
        | (
            Way {
                direct: Some(false),
                ..
            },
            _,
        ) => say(
            "The router does not answer",
            Sure::Likely,
            Danger,
            "Unplug the router for 30 seconds and move closer to it. If your phone works on the same Wi-Fi, turn Wi-Fi off and on again on this laptop.",
            Action::Open(Place::Network),
        ),
        _ => say(
            "I am not sure. Not everything could be checked",
            Sure::NotSure,
            Unknown,
            "Press the button again in a minute. If your phone works on the same Wi-Fi, restart this laptop.",
            Action::Open(Place::Network),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Echo = Echo {
        sent: 4,
        back: 4,
        time: 3.0,
    };

    fn good() -> Way {
        Way {
            connected: Some(true),
            address: Some(true),
            router: Some(GOOD),
            names: Some(true),
            page: Some(Fetch::Right(120.0)),
            direct: None,
        }
    }

    #[test]
    fn the_first_broken_link_is_named() {
        let silent = Some(Echo { back: 0, ..GOOD });
        let cases = [
            (good(), "Your internet works", Sure::Sure),
            (
                Way {
                    router: silent,
                    ..good()
                },
                "Your internet works",
                Sure::Sure,
            ),
            (
                Way {
                    connected: Some(false),
                    ..Default::default()
                },
                "The laptop is not connected to any network",
                Sure::Sure,
            ),
            (
                Way {
                    connected: Some(true),
                    address: Some(false),
                    ..Default::default()
                },
                "Your router gave this laptop no address",
                Sure::Sure,
            ),
            (
                Way {
                    page: Some(Fetch::Other),
                    ..good()
                },
                "This Wi-Fi wants you to sign in first",
                Sure::Likely,
            ),
            (
                Way {
                    names: Some(false),
                    page: None,
                    direct: Some(true),
                    ..good()
                },
                "Website names cannot be looked up",
                Sure::Sure,
            ),
            (
                Way {
                    names: Some(false),
                    page: None,
                    direct: Some(false),
                    ..good()
                },
                "Your router works, but it has no internet",
                Sure::Sure,
            ),
            (
                Way {
                    names: Some(false),
                    page: None,
                    direct: Some(false),
                    router: silent,
                    ..good()
                },
                "The router does not answer",
                Sure::Likely,
            ),
            (
                Way {
                    router: Some(Echo { back: 2, ..GOOD }),
                    ..good()
                },
                "The internet works, but the link to your router is weak",
                Sure::Likely,
            ),
            (
                Way {
                    page: Some(Fetch::Right(4000.0)),
                    ..good()
                },
                "The internet works, but it is slow",
                Sure::Likely,
            ),
        ];
        for (way, title, sure) in cases {
            let found = answer(&way);
            assert_eq!((found.title.as_str(), found.sure), (title, sure), "{way:?}");
            assert_eq!(found.steps.len(), 5);
        }
    }

    #[test]
    fn nothing_checked_is_not_called_working() {
        let found = answer(&Way::default());
        assert_eq!(found.sure, Sure::NotSure);
        assert!(found.steps.iter().all(|s| s.level == Level::Unknown));
    }
}
