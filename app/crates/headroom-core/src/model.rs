//! The small trained model: how much faster does everything else get, if this app has to wait its turn?
//! Many small decision trees added together. It was taught in the lab with measured answers, and it only advises:
//! the guard rules still decide what may be touched, and every try is measured.

use crate::{
    auto::Load,
    smooth::{Cause, Signs},
};

pub const INPUTS: usize = 21;
/// In the same order as `Case::inputs`. For the page that explains an answer, and for the lab.
pub const NAMES: [&str; INPUTS] = [
    "processor busy",
    "work waiting",
    "drive busy",
    "drive requests waiting",
    "pages fetched",
    "free memory",
    "speed allowed",
    "processors",
    "app: processor",
    "app: processor share",
    "app: drive",
    "app: drive share",
    "app: memory",
    "others: processor",
    "others: drive",
    "way: turn",
    "way: saving",
    "way: drive",
    "rules see: processor",
    "rules see: drive",
    "answer time",
];

/// What is done to the app. The first does all of the others at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Calm,
    Turn,
    Saving,
    Drive,
}

/// One question: this laptop, this app, this kind of help.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub signs: Signs,
    pub processors: f64,
    /// Share of the processor and bytes a second.
    pub app: (f64, f64),
    pub memory: f64,
    /// The same for all other apps in the background.
    pub rest: (f64, f64),
    pub way: Way,
}

impl Case {
    /// One for each app, without the kind of help.
    pub fn of(signs: &Signs, processors: u32, loads: &[Load], app: &Load, way: Way) -> Self {
        let sum = |f: fn(&Load) -> f64| loads.iter().map(f).sum::<f64>();
        Case {
            signs: *signs,
            processors: f64::from(processors),
            app: (app.processor, app.traffic),
            memory: app.memory as f64,
            rest: (
                (sum(|l| l.processor) - app.processor).max(0.0),
                (sum(|l| l.traffic) - app.traffic).max(0.0),
            ),
            way,
        }
    }

    pub fn inputs(&self) -> [f32; INPUTS] {
        let signs = &self.signs;
        let known =
            |value: Option<f64>, usual: f64| value.filter(|v| v.is_finite()).unwrap_or(usual);
        let (busy, waiting) = signs.drive.unwrap_or((0.0, 0.0));
        // Large numbers count by how many times larger they are.
        let megabytes = |bytes: f64| (bytes / 1e6).max(0.0).ln_1p();
        let share = |own: f64, rest: f64| own / (own + rest).max(1e-6);
        // What the simple rules think is worth knowing, so that the model starts from there.
        let trouble = signs.trouble(signs.hitch());
        let does = |way: Way| f64::from(u8::from(self.way == way || self.way == Way::Calm));
        [
            known(signs.busy, 0.0),
            known(signs.queue, 0.0),
            busy,
            waiting.max(0.0).ln_1p(),
            known(signs.fetched, 0.0).ln_1p(),
            known(signs.free, 0.5),
            known(signs.limit, 1.0),
            self.processors,
            self.app.0,
            share(self.app.0, self.rest.0 + 0.02),
            megabytes(self.app.1),
            share(self.app.1, self.rest.1 + 1e6),
            megabytes(self.memory),
            self.rest.0,
            megabytes(self.rest.1),
            does(Way::Turn),
            does(Way::Saving),
            does(Way::Drive),
            f64::from(u8::from(matches!(
                trouble,
                Some(Cause::Processor | Cause::Heat)
            ))),
            f64::from(u8::from(trouble == Some(Cause::Drive))),
            known(signs.answer, 0.3).max(0.0).ln_1p(),
        ]
        .map(|v| v as f32)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// Goes to the first place if the input is at most the limit, otherwise to the second.
    Split(u8, f32, u16, u16),
    Leaf(f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forest {
    pub start: f32,
    pub trees: Vec<Vec<Node>>,
}

impl Forest {
    pub fn answer(&self, inputs: &[f32]) -> f32 {
        let one = |tree: &Vec<Node>| {
            let mut at = 0;
            // A tree never points backwards, and this ends even if a damaged one does.
            for _ in 0..tree.len() {
                match tree.get(at) {
                    Some(Node::Split(input, limit, low, high)) => {
                        let value = inputs.get(*input as usize).copied().unwrap_or(0.0);
                        at = if value <= *limit { *low } else { *high } as usize;
                    }
                    Some(Node::Leaf(value)) => return *value,
                    None => return 0.0,
                }
            }
            0.0
        };
        self.start + self.trees.iter().map(one).sum::<f32>()
    }

    fn write(&self) -> String {
        let node = |n: &Node| match n {
            Node::Split(input, limit, low, high) => format!("{input} {limit} {low} {high}"),
            Node::Leaf(value) => format!("{value}"),
        };
        let tree = |t: &Vec<Node>| t.iter().map(node).collect::<Vec<_>>().join(";");
        let trees = self.trees.iter().map(|t| tree(t) + "\n");
        format!("{}\n{}", self.start, trees.collect::<String>())
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let start = lines.next()?.parse().ok()?;
        let node = |text: &str| {
            let words: Vec<&str> = text.split(' ').collect();
            match words[..] {
                [value] => value.parse().ok().map(Node::Leaf),
                [input, limit, low, high] => Some(Node::Split(
                    input.parse().ok()?,
                    limit.parse().ok()?,
                    low.parse().ok()?,
                    high.parse().ok()?,
                )),
                _ => None,
            }
        };
        let trees = lines.map(|line| line.split(';').map(node).collect::<Option<Vec<_>>>());
        Some(Forest {
            start,
            trees: trees.collect::<Option<_>>()?,
        })
    }
}

/// How much faster something gets, as a natural logarithm: 0 is no change, 0.22 is a quarter faster.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    pub open: f64,
    pub read: f64,
}

impl Gain {
    pub fn best(self) -> f64 {
        self.open.max(self.read)
    }
    /// 2 means twice as fast.
    pub fn times(self) -> f64 {
        self.best().exp()
    }
}

/// From here on it counts as help: a quarter faster.
pub const HELP: f64 = 0.223;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// Opening a program.
    pub open: Forest,
    /// Reading from the drive.
    pub read: Forest,
    /// Turns the expected gain into the chance that it is real help. Found with situations it was not taught.
    pub chance: (f32, f32),
}

impl Model {
    /// The one that ships with the program.
    pub fn shipped() -> Option<Self> {
        Self::parse(include_str!("model.txt"))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split("--\n").collect();
        let [chance, open, read] = parts[..] else {
            return None;
        };
        let (a, b) = chance.trim().split_once(' ')?;
        Some(Model {
            open: Forest::read(open)?,
            read: Forest::read(read)?,
            chance: (a.parse().ok()?, b.parse().ok()?),
        })
    }

    pub fn write(&self) -> String {
        let (a, b) = self.chance;
        format!(
            "{a} {b}\n--\n{}--\n{}",
            self.open.write(),
            self.read.write()
        )
    }

    pub fn gain(&self, case: &Case) -> Gain {
        let inputs = case.inputs();
        Gain {
            open: self.open.answer(&inputs).into(),
            read: self.read.answer(&inputs).into(),
        }
    }

    /// The chance, 0 to 1, that a gain like this is real help.
    pub fn chance(&self, gain: f64) -> f64 {
        let (a, b) = (f64::from(self.chance.0), f64::from(self.chance.1));
        1.0 / (1.0 + (-(a + b * gain)).exp())
    }
}

/// What the model says about a group of apps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Advice {
    /// As few apps as bring nearly all of the gain.
    pub apps: Vec<String>,
    /// Expected gain, as a logarithm, and the chance that it is real help.
    pub gain: f64,
    pub chance: f64,
}

/// Looks at the first app, then the first two, and so on, because calming one of three busy apps often changes
/// nothing: the other two take its place. `loads` are all apps but the one in front.
pub fn advise(
    model: &Model,
    (signs, processors): (&Signs, u32),
    loads: &[Load],
    apps: &[String],
    own: impl Fn(&str) -> Own,
) -> Advice {
    let mut group = Load::default();
    let mut answers: Vec<f64> = Vec::new();
    let mut rights = 0.0;
    for (count, app) in apps.iter().enumerate() {
        if let Some(load) = loads.iter().find(|l| l.app == *app) {
            group.processor += load.processor;
            group.traffic += load.traffic;
            group.memory += load.memory;
        }
        rights += own(app).correct(0.0);
        let gain = model
            .gain(&Case::of(signs, processors, loads, &group, Way::Calm))
            .best();
        answers.push(gain + rights / (count + 1) as f64);
    }
    let best = answers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let Some(count) = answers
        .iter()
        .position(|g| *g >= best * 0.9 && *g >= best - 0.5)
    else {
        return Advice::default();
    };
    Advice {
        apps: apps[..=count].to_vec(),
        gain: answers[count],
        chance: model.chance(answers[count]),
    }
}

/// What this laptop taught about one app: how far the model was off, on average, over the last tries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Own {
    pub tries: f64,
    /// The mean difference between what was measured and what the model expected.
    pub off: f64,
}

/// So many tries weigh as much as everything the model learned in the lab.
const TRUST: f64 = 2.0;
/// Old tries fade, because apps change.
const MEMORY: f64 = 12.0;
/// One strange measurement must not undo everything.
const FAR: f64 = 1.5;

impl Own {
    pub fn learn(self, expected: f64, measured: f64) -> Self {
        let tries = (self.tries + 1.0).min(MEMORY);
        let off = (measured - expected).clamp(-FAR, FAR);
        Own {
            tries,
            off: self.off + (off - self.off) / tries,
        }
    }

    /// The model's answer, corrected by what happened here.
    pub fn correct(self, expected: f64) -> f64 {
        expected + self.off * self.tries / (self.tries + TRUST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Forest {
        Forest {
            start: 0.5,
            trees: vec![
                vec![
                    Node::Split(0, 0.5, 1, 2),
                    Node::Leaf(-0.25),
                    Node::Leaf(1.0),
                ],
                vec![Node::Leaf(0.125)],
            ],
        }
    }

    #[test]
    fn trees_answer_and_survive_writing() {
        let mut inputs = [0.0; INPUTS];
        assert_eq!(small().answer(&inputs), 0.375);
        inputs[0] = 0.9;
        assert_eq!(small().answer(&inputs), 1.625);
        let model = Model {
            open: small(),
            read: small(),
            chance: (-1.0, 4.5),
        };
        assert_eq!(Model::parse(&model.write()), Some(model));
        for broken in ["", "1 2\n--\nx\n--\n1\n", "1 2\n--\n1\n0 1 2\n--\n1\n"] {
            assert_eq!(Model::parse(broken), None);
        }
        let round = Forest {
            start: 0.0,
            trees: vec![
                vec![Node::Split(0, 5.0, 0, 9)],
                vec![Node::Split(99, 0.0, 7, 7)],
            ],
        };
        assert_eq!(round.answer(&inputs), 0.0, "a damaged tree ends too");
    }

    #[test]
    fn as_few_apps_as_needed_are_chosen() {
        // Expects a gain of 1 when the group has more than 0.5 of the processor.
        let more = Forest {
            start: 0.0,
            trees: vec![vec![
                Node::Split(8, 0.5, 1, 2),
                Node::Leaf(0.1),
                Node::Leaf(1.0),
            ]],
        };
        let model = Model {
            open: more,
            read: Forest::default(),
            chance: (-2.0, 6.0),
        };
        let load = |app: &str, processor| Load {
            app: app.into(),
            processor,
            ..Default::default()
        };
        let loads = [load("a", 0.3), load("b", 0.3), load("c", 0.2)];
        let apps = ["a", "b", "c"].map(String::from);
        let ask = |own: fn(&str) -> Own| advise(&model, (&Signs::default(), 8), &loads, &apps, own);
        let advice = ask(|_| Own::default());
        assert_eq!(advice.apps, ["a", "b"]);
        assert!(advice.chance > 0.9, "{advice:?}");
        let never = ask(|_| Own {
            tries: 9.0,
            off: -1.0,
        });
        assert!(
            never.chance < 0.4,
            "learned that it does not help here: {never:?}"
        );
        assert_eq!(
            advise(&model, (&Signs::default(), 8), &loads, &[], |_| {
                Own::default()
            }),
            Advice::default()
        );
    }

    #[test]
    fn this_laptop_corrects_the_model_slowly_and_forgets() {
        let mut own = Own::default();
        assert_eq!(own.correct(0.6), 0.6);
        own = own.learn(0.6, 0.0);
        assert!((own.correct(0.6) - 0.4).abs() < 1e-9, "one try is a hint");
        for _ in 0..5 {
            own = own.learn(0.6, 0.0);
        }
        assert!(own.correct(0.6) < HELP, "six tries are an answer");
        for _ in 0..40 {
            own = own.learn(0.6, 0.6);
        }
        assert!(own.correct(0.6) > 0.5, "the app got better");
        assert!(Own::default().learn(0.0, 99.0).off <= FAR);
    }
}
