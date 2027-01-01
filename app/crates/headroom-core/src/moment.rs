//! What the laptop was doing in the minute before something stood still. Kept as a few short lines of text, so that it
//! can still be opened days later, when nobody remembers what was going on.

use crate::auto::Load;

/// Points in time that are kept of the last minute.
const POINTS: usize = 40;
/// Apps that are named.
const APPS: usize = 6;

/// Shares, 0 to 1. None if Windows did not say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// Seconds before it happened.
    pub before: f64,
    pub processor: Option<f64>,
    pub memory: Option<f64>,
    pub drive: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Busy {
    pub app: String,
    /// Share of the whole processor, bytes a second, bytes.
    pub processor: f64,
    pub traffic: f64,
    pub memory: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// Seconds since 1970, the same as of the line in the record.
    pub at: u64,
    pub points: Vec<Point>,
    pub apps: Vec<Busy>,
}

impl Moment {
    /// Names the apps that did most of anything: the processor, reading and writing, or memory.
    pub fn new(at: u64, mut points: Vec<Point>, loads: &[Load]) -> Self {
        points.drain(..points.len().saturating_sub(POINTS));
        let most =
            |value: fn(&Load) -> f64| loads.iter().map(value).fold(f64::MIN_POSITIVE, f64::max);
        let (traffic, memory) = (most(|l| l.traffic).max(5e6), most(|l| l.memory as f64));
        let weight =
            |l: &Load| l.processor * 2.0 + l.traffic / traffic + 0.5 * l.memory as f64 / memory;
        let mut list: Vec<&Load> = loads.iter().collect();
        list.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        list.truncate(APPS);
        let apps = list.into_iter().map(|l| Busy {
            app: l.app.clone(),
            processor: l.processor,
            traffic: l.traffic,
            memory: l.memory,
        });
        Moment {
            at,
            points,
            apps: apps.collect(),
        }
    }

    pub fn write(&self) -> String {
        let share = |v: Option<f64>| v.map_or(String::new(), |v| format!("{:.0}", v * 100.0));
        let points = self.points.iter().map(|p| {
            format!(
                "p\t{:.0}\t{}\t{}\t{}\n",
                p.before,
                share(p.processor),
                share(p.memory),
                share(p.drive)
            )
        });
        let apps = self.apps.iter().map(|a| {
            format!(
                "a\t{:.4}\t{:.0}\t{}\t{}\n",
                a.processor, a.traffic, a.memory, a.app
            )
        });
        points.chain(apps).collect()
    }

    /// Anything that is not understood is left out.
    pub fn read(at: u64, text: &str) -> Self {
        let mut moment = Moment {
            at,
            ..Moment::default()
        };
        for line in text.lines() {
            let parts: Vec<&str> = line.splitn(5, '\t').collect();
            let share = |s: &str| s.parse::<f64>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0));
            match parts[..] {
                ["p", before, processor, memory, drive] => {
                    if let Ok(before) = before.parse() {
                        moment.points.push(Point {
                            before,
                            processor: share(processor),
                            memory: share(memory),
                            drive: share(drive),
                        });
                    }
                }
                ["a", processor, traffic, memory, app] => {
                    if let (Ok(processor), Ok(traffic), Ok(memory)) =
                        (processor.parse(), traffic.parse(), memory.parse())
                    {
                        moment.apps.push(Busy {
                            app: app.into(),
                            processor,
                            traffic,
                            memory,
                        });
                    }
                }
                _ => {}
            }
        }
        moment
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(app: &str, processor: f64, traffic: f64, memory: u64) -> Load {
        Load {
            app: app.into(),
            processor,
            traffic,
            memory,
            ..Load::default()
        }
    }

    #[test]
    fn what_is_written_is_read_again() {
        let points = (0..60).map(|i| Point {
            before: f64::from(60 - i),
            processor: Some(0.25),
            memory: Some(0.8),
            drive: None,
        });
        let loads = [
            load("quiet", 0.0, 0.0, 1),
            load("sample sync", 0.5, 2e6, 300),
        ];
        let moment = Moment::new(7, points.collect(), &loads);
        assert_eq!(moment.points.len(), POINTS);
        assert_eq!(moment.points[0].before, 40.0, "the end is what counts");
        assert_eq!(moment.apps[0].app, "sample sync");
        assert_eq!(Moment::read(7, &moment.write()), moment);
        assert!(moment.write().len() < 1500);
    }

    #[test]
    fn a_broken_text_gives_what_it_can() {
        let moment = Moment::read(1, "p\t5\t30\t\t9000\nnonsense\na\t1\nq\t1\t2\t3\t4\n");
        assert_eq!(moment.points.len(), 1);
        assert_eq!(moment.points[0].drive, Some(1.0));
        assert!(moment.apps.is_empty());
    }

    #[test]
    fn who_did_nothing_comes_last() {
        let loads = [
            load("large", 0.0, 0.0, 4_000_000_000),
            load("reads", 0.01, 200e6, 50_000_000),
            load("counts", 0.9, 0.0, 50_000_000),
            load("rests", 0.0, 0.0, 10_000_000),
        ];
        let names: Vec<String> = Moment::new(1, Vec::new(), &loads)
            .apps
            .into_iter()
            .map(|a| a.app)
            .collect();
        assert_eq!(names, ["counts", "reads", "large", "rests"]);
    }
}
