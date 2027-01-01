//! Teaches the model from what the lab measured, and compares it with the rules on situations it has not seen.

use crate::load::Dice;
use headroom_core::{
    model::{Case, Forest, HELP, INPUTS, Model, NAMES, Node, Way},
    smooth::{Cause, Signs},
};
use std::{collections::HashMap, fs, path::Path};

/// How large the trees are and how fast they learn.
#[derive(Clone, Copy, Debug)]
struct Shape {
    depth: usize,
    trees: usize,
    step: f32,
    fewest: usize,
}
const SHAPE: Shape = Shape {
    depth: 3,
    trees: 110,
    step: 0.04,
    fewest: 15,
};
/// The limits in the app: below the first the rules are held back, from the second on the model acts without them.
const WORTH: f64 = 0.2;
const SURE: f64 = 0.6;
/// The design was fixed at this moment. Rows measured later were never looked at while designing: they are the exam.
const FIXED: u64 = 1798105476;
/// Differences larger than this count only this much, so that one strange measurement teaches little.
const FAR: f32 = 0.6;

pub struct Row {
    at: u64,
    scene: u64,
    real: bool,
    lever: String,
    one: bool,
    pub case: Case,
    inputs: [f32; INPUTS],
    /// Logarithm of how many times faster: opening, reading.
    open: f32,
    read: f32,
}

impl Row {
    fn best(&self) -> f32 {
        self.open.max(self.read)
    }
}

pub fn read(path: &Path) -> Vec<Row> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut lines = text.lines();
    let names: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    lines
        .filter_map(|line| {
            let words: Vec<&str> = line.splitn(names.len(), ',').collect();
            let at: HashMap<&str, &str> = names.iter().copied().zip(words).collect();
            let word = |name: &str| at.get(name).copied().unwrap_or_default();
            let number = |name: &str| word(name).parse::<f64>().ok().filter(|v| v.is_finite());
            let faster = |name: &str| {
                let before = number(&format!("b_{name}"))?;
                let after = number(&format!("a_{name}"))?;
                Some((before.max(0.01) / after.max(0.01)).ln() as f32)
            };
            let lever = word("lever").to_string();
            let way = match lever.as_str() {
                "calm" | "nothing" => Way::Calm,
                "priority" => Way::Turn,
                "efficiency" => Way::Saving,
                "drive" => Way::Drive,
                _ => return None,
            };
            let case = Case {
                signs: Signs {
                    busy: number("busy"),
                    queue: number("queue"),
                    fetched: number("fetched"),
                    free: number("free"),
                    size: Some(8 << 30),
                    drive: number("drive_busy").zip(number("drive_queue")),
                    main_drive: true,
                    limit: number("limit"),
                    answer: number("answer"),
                    gap: number("gap"),
                },
                processors: number("cores")?,
                app: (number("processor")?, number("traffic")?),
                memory: number("memory")?,
                rest: (
                    number("rest_processor")?.max(0.0),
                    number("rest_traffic")?.max(0.0),
                ),
                way,
            };
            Some(Row {
                at: number("at")? as u64,
                scene: number("scene")? as u64,
                real: word("kind") == "real",
                one: !matches!(word("target"), "all" | ""),
                lever,
                inputs: case.inputs(),
                case,
                open: faster("task")?,
                read: faster("read")?,
            })
        })
        .collect()
}

fn mean(list: impl Iterator<Item = f32>) -> f32 {
    let (sum, count) = list.fold((0.0, 0u32), |(s, n), v| (s + v, n + 1));
    sum / count.max(1) as f32
}

fn grow(
    rows: &[&Row],
    miss: &[f32],
    which: Vec<usize>,
    (shape, depth): (Shape, usize),
    tree: &mut Vec<Node>,
) -> u16 {
    let place = tree.len();
    let total: f32 = which.iter().map(|&i| miss[i]).sum();
    let count = which.len() as f32;
    // A few cases say less than many.
    tree.push(Node::Leaf(shape.step * total / (count + 4.0)));
    if depth == 0 || which.len() < 2 * shape.fewest {
        return place as u16;
    }
    let mut best: Option<(f32, usize, f32)> = None;
    for input in 0..INPUTS {
        let mut order = which.clone();
        order.sort_by(|&a, &b| rows[a].inputs[input].total_cmp(&rows[b].inputs[input]));
        let mut left = 0.0;
        for n in 1..order.len() {
            left += miss[order[n - 1]];
            let (low, high) = (
                rows[order[n - 1]].inputs[input],
                rows[order[n]].inputs[input],
            );
            if n < shape.fewest || order.len() - n < shape.fewest || high - low < 1e-6 {
                continue;
            }
            let (a, b) = (n as f32, count - n as f32);
            let right = total - left;
            let better = left * left / a + right * right / b - total * total / count;
            if best.is_none_or(|(old, _, _)| better > old) {
                best = Some((better, input, (low + high) / 2.0));
            }
        }
    }
    let Some((better, input, limit)) = best else {
        return place as u16;
    };
    if better < 0.02 {
        return place as u16;
    }
    let (low, high): (Vec<usize>, Vec<usize>) = which
        .into_iter()
        .partition(|&i| rows[i].inputs[input] <= limit);
    let low = grow(rows, miss, low, (shape, depth - 1), tree);
    let high = grow(rows, miss, high, (shape, depth - 1), tree);
    tree[place] = Node::Split(input as u8, limit, low, high);
    place as u16
}

fn teach(shape: Shape, rows: &[&Row], target: fn(&Row) -> f32) -> Forest {
    let start = mean(rows.iter().map(|r| target(r)));
    let mut forest = Forest {
        start,
        trees: vec![],
    };
    let mut now = vec![start; rows.len()];
    let mut dice = Dice(7);
    for _ in 0..shape.trees {
        let miss: Vec<f32> = rows
            .iter()
            .zip(&now)
            .map(|(r, n)| (target(r) - n).clamp(-FAR, FAR))
            .collect();
        // Each tree sees most of the cases, not all. That keeps it from learning them by heart.
        let some = (0..rows.len()).filter(|_| dice.below(10) < 7).collect();
        let mut tree = Vec::new();
        grow(rows, &miss, some, (shape, shape.depth), &mut tree);
        let one = Forest {
            start: 0.0,
            trees: vec![tree],
        };
        for (value, row) in now.iter_mut().zip(rows) {
            *value += one.answer(&row.inputs);
        }
        forest.trees.extend(one.trees);
    }
    forest
}

fn model(shape: Shape, rows: &[&Row]) -> Model {
    Model {
        open: teach(shape, rows, |r| r.open),
        read: teach(shape, rows, |r| r.read),
        chance: (0.0, 1.0),
    }
}

/// How sure it may be: fits a curve through (expected gain, was it real help).
fn curve(cases: &[(f64, bool)]) -> (f32, f32) {
    let (mut a, mut b) = (0.0, 1.0);
    for _ in 0..6_000 {
        let (mut da, mut db) = (0.0, 0.0);
        for (gain, helped) in cases {
            let miss = f64::from(u8::from(*helped)) - 1.0 / (1.0 + (-(a + b * gain)).exp());
            da += miss;
            db += miss * gain;
        }
        let n = cases.len().max(1) as f64;
        a += 0.8 * da / n;
        b += 0.8 * db / n;
    }
    (a as f32, b as f32)
}

/// Would the rules in the app today calm this app?
pub fn rules(case: &Case) -> bool {
    let signs = &case.signs;
    match signs.trouble(signs.hitch()) {
        Some(Cause::Processor | Cause::Heat) => case.app.0 >= 0.08,
        Some(Cause::Drive) => case.app.1 >= 5e6,
        _ => false,
    }
}

#[derive(Default)]
struct Score {
    helped: u32,
    useless: u32,
    missed: u32,
    rightly_left: u32,
    gain: f64,
}

impl Score {
    fn add(&mut self, act: bool, row: &Row) {
        let help = f64::from(row.best()) >= HELP;
        match (act, help) {
            (true, true) => self.helped += 1,
            (true, false) => self.useless += 1,
            (false, true) => self.missed += 1,
            (false, false) => self.rightly_left += 1,
        }
        if act {
            self.gain += f64::from(row.best());
        }
    }
    fn line(&self, name: &str) -> String {
        let acted = f64::from(self.helped + self.useless);
        let possible = f64::from(self.helped + self.missed);
        format!(
            "{name:<22} acted {acted:>4}  helped {:>4}  found {:>5.1}% of help  right {:>5.1}% of tries  typical gain x{:.2}",
            self.helped,
            100.0 * f64::from(self.helped) / possible.max(1.0),
            100.0 * f64::from(self.helped) / acted.max(1.0),
            (self.gain / acted.max(1.0)).exp(),
        )
    }
}

/// What the app does: the rules start it, the model holds them back or adds a case it is sure about.
fn together(row: &Row, chance: f64) -> bool {
    chance >= if rules(&row.case) { WORTH } else { SURE }
}

fn compare(title: &str, tested: &[(&Row, f64)], sure: &Model) -> String {
    let mut scores: [Score; 4] = Default::default();
    for (row, gain) in tested.iter().filter(|(r, _)| r.lever == "calm") {
        scores[0].add(rules(&row.case), row);
        scores[1].add(sure.chance(*gain) >= 0.5, row);
        scores[2].add(together(row, sure.chance(*gain)), row);
        scores[3].add(true, row);
    }
    let names = [
        "rules alone",
        "model alone",
        "both, as in the app",
        "always calm",
    ];
    let lines = scores.iter().zip(names).map(|(s, n)| s.line(n) + "\n");
    format!("{title}\n{}", lines.collect::<String>())
}

/// Five rounds. In each, a fifth of the situations is only used for the test.
fn rounds<'a>(shape: Shape, made: &[&'a Row]) -> Vec<(&'a Row, f64)> {
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..5)
            .map(|fold| {
                scope.spawn(move || {
                    let of = |r: &Row| Dice(r.scene).next() % 5 == fold;
                    let known: Vec<&Row> = made.iter().copied().filter(|r| !of(r)).collect();
                    let model = model(shape, &known);
                    let new = made.iter().copied().filter(|r| of(r));
                    new.map(|r| (r, model.gain(&r.case).best()))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .filter_map(|j| j.join().ok())
            .flatten()
            .collect()
    })
}

/// Compares sizes of trees, only on the rows the design may look at.
pub fn tune(file: &Path) {
    let mut rows = read(file);
    rows.retain(|r| r.at <= FIXED);
    let made: Vec<&Row> = rows.iter().filter(|r| r.lever != "nothing").collect();
    println!(
        "{} rows, last at {}",
        rows.len(),
        rows.iter().map(|r| r.at).max().unwrap_or(0)
    );
    for (depth, fewest) in [(2, 8), (2, 15), (3, 8), (3, 15), (4, 12)] {
        for (trees, step) in [(50, 0.08), (110, 0.08), (110, 0.04)] {
            let shape = Shape {
                depth,
                trees,
                step,
                fewest,
            };
            let tested = rounds(shape, &made);
            let pairs: Vec<(f64, bool)> = tested
                .iter()
                .map(|(r, g)| (*g, f64::from(r.best()) >= HELP))
                .collect();
            let judge = Model {
                chance: curve(&pairs),
                ..Default::default()
            };
            let wrong: f64 = pairs
                .iter()
                .map(|(g, h)| (judge.chance(*g) - f64::from(u8::from(*h))).powi(2))
                .sum::<f64>()
                / pairs.len().max(1) as f64;
            let off: f64 = tested
                .iter()
                .map(|(r, g)| (g - f64::from(r.best())).abs())
                .sum::<f64>()
                / tested.len().max(1) as f64;
            println!("{shape:?}\n   error of chance {wrong:.4}, error of gain {off:.3}");
            println!("{}", compare("", &tested, &judge));
        }
    }
}

pub fn train(files: &[&Path], out: &Path) -> std::io::Result<()> {
    let rows: Vec<Row> = files.iter().flat_map(|f| read(f)).collect();
    let mut report = String::new();
    let nothing: Vec<&Row> = rows.iter().filter(|r| r.lever == "nothing").collect();
    let chance = nothing
        .iter()
        .filter(|r| f64::from(r.best()) >= HELP)
        .count();
    report += &format!(
        "{} rows from {} situations. With no help at all, {chance} of {} still looked a quarter faster (chance).\n\n",
        rows.len(),
        rows.iter()
            .map(|r| r.scene)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        nothing.len()
    );
    let helped: Vec<&Row> = rows.iter().filter(|r| r.lever != "nothing").collect();
    let made: Vec<&Row> = helped.iter().copied().filter(|r| !r.real).collect();
    let real: Vec<&Row> = helped.iter().copied().filter(|r| r.real).collect();
    let tested = rounds(SHAPE, &made);
    let pairs: Vec<(f64, bool)> = tested
        .iter()
        .map(|(r, g)| (*g, f64::from(r.best()) >= HELP))
        .collect();
    let mut alone = model(SHAPE, &made);
    alone.chance = curve(&pairs);
    report += &compare("Situations it had not seen", &tested, &alone);
    let on_real: Vec<(&Row, f64)> = real
        .iter()
        .map(|r| (*r, alone.gain(&r.case).best()))
        .collect();
    report += "\n";
    report += &compare(
        "Real programs, taught without any of them",
        &on_real,
        &alone,
    );
    let (old, new): (Vec<&Row>, Vec<&Row>) = helped.iter().partition(|r| r.at <= FIXED);
    if new.len() > 20 {
        let mut then = model(SHAPE, &old);
        then.chance = curve(
            &rounds(SHAPE, &old)
                .iter()
                .map(|(r, g)| (*g, f64::from(r.best()) >= HELP))
                .collect::<Vec<_>>(),
        );
        for (title, real) in [("made up apps", false), ("real programs", true)] {
            let tested: Vec<(&Row, f64)> = new
                .iter()
                .filter(|r| r.real == real)
                .map(|r| (*r, then.gain(&r.case).best()))
                .collect();
            report += &format!(
                "\n{}",
                compare(
                    &format!(
                        "The exam: taught only with rows from before the design was fixed, {title}"
                    ),
                    &tested,
                    &then,
                )
            );
        }
        let calm = |r: &&&Row| r.lever == "calm" && !rules(&r.case);
        let outside = new.iter().filter(calm).count();
        let by_luck = new
            .iter()
            .filter(calm)
            .filter(|r| f64::from(r.best()) >= HELP)
            .count();
        report += &format!(
            "Where the rules saw nothing, {by_luck} of {outside} got a quarter faster. Compare that with the chance above.\n"
        );
    }
    report += "\nHow sure it says it is, and how often that was true (unseen situations and real programs)\n";
    for band in 0..5 {
        let (low, high) = (f64::from(band) / 5.0, f64::from(band + 1) / 5.0);
        let all = tested.iter().chain(&on_real);
        let inside: Vec<bool> = all
            .filter(|(_, g)| (low..high).contains(&alone.chance(*g).min(0.9999)))
            .map(|(r, _)| f64::from(r.best()) >= HELP)
            .collect();
        report += &format!(
            "{:>3.0} to {:>3.0}%: {:>5.1}% of {}\n",
            low * 100.0,
            high * 100.0,
            100.0 * inside.iter().filter(|h| **h).count() as f64 / inside.len().max(1) as f64,
            inside.len()
        );
    }
    report += "\nWhat each kind of help did when something could be gained (median, apps alone)\n";
    for lever in ["calm", "priority", "efficiency", "drive", "nothing"] {
        let mut list: Vec<(f32, f32)> = rows
            .iter()
            .filter(|r| r.lever == lever && r.one && rules(&r.case))
            .map(|r| (r.open, r.read))
            .collect();
        let mut middle = |f: fn(&(f32, f32)) -> f32| {
            list.sort_by(|a, b| f(a).total_cmp(&f(b)));
            list.get(list.len() / 2).map_or(f32::NAN, f).exp()
        };
        let (open, read) = (middle(|p| p.0), middle(|p| p.1));
        report += &format!(
            "{lever:<11} opening x{open:.2}  reading x{read:.2}  ({} times)\n",
            list.len()
        );
    }
    // The one that ships may learn from everything.
    let mut last = model(SHAPE, &helped);
    last.chance = alone.chance;
    let mut used = [0u32; INPUTS];
    for node in last.open.trees.iter().chain(&last.read.trees).flatten() {
        if let Node::Split(input, ..) = node {
            used[*input as usize] += 1;
        }
    }
    let mut order: Vec<usize> = (0..INPUTS).collect();
    order.sort_by_key(|i| std::cmp::Reverse(used[*i]));
    report += "\nWhat it asks about most: ";
    report += &order
        .iter()
        .take(8)
        .map(|i| NAMES[*i])
        .collect::<Vec<_>>()
        .join(", ");
    let text = last.write();
    let begun = std::time::Instant::now();
    let sum: f64 = helped.iter().map(|r| last.gain(&r.case).best()).sum();
    let each = begun.elapsed().as_secs_f64() * 1e6 / helped.len().max(1) as f64;
    report += &format!(
        "\nSize {} KB as text, {each:.1} microseconds for each answer (sum {sum:.1}).\n",
        text.len() / 1024
    );
    fs::write(out, text)?;
    fs::write(out.with_extension("report.txt"), &report)?;
    println!("{report}");
    Ok(())
}
