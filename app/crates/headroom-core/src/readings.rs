//! Every number behind a page: now, lowest, average and highest since the window was opened, and where it comes from.

use crate::size_text;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    /// 0 to 1.
    Share,
    Bytes,
    /// Bytes a second.
    Speed,
    /// Seconds, shown in thousandths.
    Moment,
    Megahertz,
    Watts,
    Celsius,
    Count,
}

impl Unit {
    pub fn text(self, value: f64) -> String {
        match self {
            Unit::Share => format!("{:.1}%", value * 100.0),
            Unit::Bytes => size_text(value.max(0.0) as u64),
            Unit::Speed => crate::history::speed_text(value),
            Unit::Moment => format!("{:.1} ms", value * 1000.0),
            Unit::Megahertz => format!("{value:.0} MHz"),
            Unit::Watts => format!("{value:.1} W"),
            Unit::Celsius => format!("{value:.0} °C"),
            Unit::Count if value >= 100.0 || value.fract() == 0.0 => format!("{value:.0}"),
            Unit::Count => format!("{value:.1}"),
        }
    }
}

/// The pages that have a table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    Memory,
    Processor,
    Storage,
    Battery,
    Network,
}

impl About {
    pub fn word(self) -> &'static str {
        match self {
            About::Memory => "Memory",
            About::Processor => "Processor",
            About::Storage => "Storage",
            About::Battery => "Battery",
            About::Network => "Network",
        }
    }

    pub const ALL: [About; 5] = [
        About::Memory,
        About::Processor,
        About::Storage,
        About::Battery,
        About::Network,
    ];
}

/// One number at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub about: About,
    pub name: &'static str,
    /// Which question to Windows gives this number.
    pub source: &'static str,
    pub unit: Unit,
    pub value: Option<f64>,
}

#[derive(Clone, Debug)]
struct Kept {
    reading: Reading,
    low: f64,
    high: f64,
    sum: f64,
    count: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: &'static str,
    pub source: &'static str,
    pub now: String,
    pub low: String,
    pub average: String,
    pub high: String,
    /// Where the value of now lies between the lowest and the highest, 0 to 1. None if it never changed.
    pub place: Option<f64>,
}

#[derive(Default)]
pub struct Readings(Vec<Kept>);

impl Readings {
    pub fn push(&mut self, new: &[Reading]) {
        for reading in new {
            let old = self
                .0
                .iter_mut()
                .find(|k| k.reading.about == reading.about && k.reading.name == reading.name);
            let value = reading.value.filter(|v| v.is_finite());
            match (old, value) {
                (Some(kept), Some(value)) => {
                    kept.low = kept.low.min(value);
                    kept.high = kept.high.max(value);
                    kept.sum += value;
                    kept.count += 1.0;
                    kept.reading.value = Some(value);
                }
                // What Windows does not say right now has no "now", but keeps what was seen.
                (Some(kept), None) => kept.reading.value = None,
                (None, Some(value)) => self.0.push(Kept {
                    reading: *reading,
                    low: value,
                    high: value,
                    sum: value,
                    count: 1.0,
                }),
                // Never seen on this laptop, so it has no line.
                (None, None) => {}
            }
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn rows(&self, about: About) -> Vec<Row> {
        let of = self.0.iter().filter(|k| k.reading.about == about);
        of.map(|kept| {
            let text = |value| kept.reading.unit.text(value);
            let wide = kept.high - kept.low;
            Row {
                place: { kept.reading.value }
                    .filter(|_| wide > 0.0)
                    .map(|v| ((v - kept.low) / wide).clamp(0.0, 1.0)),
                name: kept.reading.name,
                source: kept.reading.source,
                now: kept.reading.value.map_or_else(|| "-".into(), text),
                low: text(kept.low),
                average: text(kept.sum / kept.count),
                high: text(kept.high),
            }
        })
        .collect()
    }

    /// For a message to somebody who helps, or for a table program.
    pub fn text(&self, about: About) -> String {
        let mut text = String::from("Reading\tNow\tLowest\tAverage\tHighest\tSource\r\n");
        for r in self.rows(about) {
            text += &format!(
                "{}\t{}\t{}\t{}\t{}\t{}\r\n",
                r.name, r.now, r.low, r.average, r.high, r.source
            );
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_remembers_its_range() {
        let of = |value| Reading {
            about: About::Processor,
            name: "Power",
            source: "Energy Meter",
            unit: Unit::Watts,
            value,
        };
        let mut all = Readings::default();
        all.push(&[of(None)]);
        assert!(all.rows(About::Processor).is_empty(), "never seen");
        for value in [Some(10.0), Some(4.0), Some(16.0), None] {
            all.push(&[of(value)]);
        }
        let rows = all.rows(About::Processor);
        let row = &rows[0];
        assert_eq!(
            (&*row.now, &*row.low, &*row.average, &*row.high),
            ("-", "4.0 W", "10.0 W", "16.0 W")
        );
        assert!(all.rows(About::Memory).is_empty());
        assert_eq!(all.text(About::Processor).lines().count(), 2);
        all.clear();
        assert!(all.rows(About::Processor).is_empty());
    }

    #[test]
    fn numbers_come_with_their_unit() {
        assert_eq!(Unit::Share.text(0.256), "25.6%");
        assert_eq!(Unit::Moment.text(0.0014), "1.4 ms");
        assert_eq!(Unit::Count.text(3.0), "3");
        assert_eq!(Unit::Count.text(0.25), "0.2");
    }
}
