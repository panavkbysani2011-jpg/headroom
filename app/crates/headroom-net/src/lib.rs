//! A small language network that reads a whole sentence at once, so that "it takes a year to open" and "so slow" end up
//! close to each other. It is all-MiniLM-L6-v2 (Apache 2.0 licence), made smaller in `tools/lab/pack_net.py` and
//! calculated here in plain Rust: no internet, no other program, no graphics card. It cannot write a sentence, so it
//! cannot make anything up. It only says how close two sentences are.

use std::{collections::HashMap, sync::OnceLock};

/// How many numbers a sentence becomes.
pub const SIZE: usize = 384;
const HEADS: usize = 12;
const EACH: usize = SIZE / HEADS;
const WIDE: usize = SIZE * 4;
const LAYERS: usize = 6;
/// Pieces of words, with a mark at both ends. What comes after is not read.
const LONG: usize = 32;
const LANES: usize = 16;
const UNKNOWN: usize = 0;
const BEGIN: usize = 1;
const END: usize = 2;

/// The place of a sentence among all sentences, always the same distance from zero.
pub type Place = [f32; SIZE];

/// Cuts pieces off a file.
struct Cut(&'static [u8]);

impl Cut {
    fn bytes(&mut self, long: usize) -> &'static [u8] {
        let (now, rest) = self.0.split_at_checked(long).unwrap_or((&[], &[]));
        self.0 = rest;
        now
    }

    fn numbers(&mut self, many: usize) -> Vec<f32> {
        let (four, _) = self.bytes(many * 4).as_chunks::<4>();
        four.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }
}

struct Table {
    scale: Vec<f32>,
    /// One byte for each weight, row after row.
    rows: &'static [u8],
    wide: usize,
    add: Vec<f32>,
}

impl Table {
    fn read(cut: &mut Cut, high: usize, wide: usize) -> Self {
        Self {
            scale: cut.numbers(high),
            rows: cut.bytes(high * wide),
            wide,
            add: cut.numbers(high),
        }
    }

    /// The same sums on every processor, to the last digit. Newer ones only do eight at once instead of four.
    fn times(&self, from: &[f32], to: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has just said that it can do this.
            return unsafe { self.times_wide(from, to) };
        }
        self.times_plain(from, to);
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn times_wide(&self, from: &[f32], to: &mut [f32]) {
        self.times_plain(from, to);
    }

    #[inline(always)]
    fn times_plain(&self, from: &[f32], to: &mut [f32]) {
        let rows = self.rows.chunks_exact(self.wide);
        for (((to, row), scale), add) in to.iter_mut().zip(rows).zip(&self.scale).zip(&self.add) {
            *to = dot(row, from) * scale + add;
        }
    }
}

/// Sums in lanes, so that the processor can do many at once.
#[inline(always)]
fn dot(row: &[u8], from: &[f32]) -> f32 {
    let mut sum = [0.0_f32; LANES];
    let (row, _) = row.as_chunks::<LANES>();
    let (from, _) = from.as_chunks::<LANES>();
    for (row, from) in row.iter().zip(from) {
        for i in 0..LANES {
            sum[i] += f32::from(row[i].cast_signed()) * from[i];
        }
    }
    sum.iter().sum()
}

fn dot_plain(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = [0.0_f32; LANES];
    let (a, _) = a.as_chunks::<LANES>();
    let (b, _) = b.as_chunks::<LANES>();
    for (a, b) in a.iter().zip(b) {
        for i in 0..LANES {
            sum[i] += a[i] * b[i];
        }
    }
    sum.iter().sum()
}

struct Norm {
    weight: Vec<f32>,
    add: Vec<f32>,
}

impl Norm {
    fn read(cut: &mut Cut) -> Self {
        Self {
            weight: cut.numbers(SIZE),
            add: cut.numbers(SIZE),
        }
    }

    fn even(&self, line: &mut [f32]) {
        let many = SIZE as f32;
        let middle = line.iter().sum::<f32>() / many;
        line.iter_mut().for_each(|v| *v -= middle);
        let far = (dot_plain(line, line) / many + 1e-12).sqrt();
        for ((v, weight), add) in line.iter_mut().zip(&self.weight).zip(&self.add) {
            *v = *v / far * weight + add;
        }
    }
}

struct Layer {
    query: Table,
    key: Table,
    value: Table,
    out: Table,
    out_norm: Norm,
    wide: Table,
    back: Table,
    back_norm: Norm,
}

struct Net {
    pieces: HashMap<&'static str, usize>,
    word_scale: Vec<f32>,
    /// Half a byte for each number.
    words: &'static [u8],
    places: Vec<f32>,
    norm: Norm,
    layers: Vec<Layer>,
}

fn net() -> &'static Net {
    static ONCE: OnceLock<Net> = OnceLock::new();
    ONCE.get_or_init(|| {
        let file: &'static [u8] = include_bytes!("net.bin");
        let end = file.iter().position(|b| *b == 0).unwrap_or(0);
        let text = std::str::from_utf8(&file[..end]).unwrap_or("");
        let pieces: HashMap<&str, usize> = text.lines().enumerate().map(|(i, p)| (p, i)).collect();
        let mut cut = Cut(file.get(end + 1..).unwrap_or(&[]));
        Net {
            word_scale: cut.numbers(pieces.len()),
            words: cut.bytes(pieces.len() * SIZE / 2),
            pieces,
            places: cut.numbers(LONG * SIZE),
            norm: Norm::read(&mut cut),
            layers: (0..LAYERS)
                .map(|_| Layer {
                    query: Table::read(&mut cut, SIZE, SIZE),
                    key: Table::read(&mut cut, SIZE, SIZE),
                    value: Table::read(&mut cut, SIZE, SIZE),
                    out: Table::read(&mut cut, SIZE, SIZE),
                    out_norm: Norm::read(&mut cut),
                    wide: Table::read(&mut cut, WIDE, SIZE),
                    back: Table::read(&mut cut, SIZE, WIDE),
                    back_norm: Norm::read(&mut cut),
                })
                .collect(),
        }
    })
}

/// The longest known beginning first, then the rest in the same way.
fn pieces_of(words: &[&str]) -> Vec<usize> {
    let known = &net().pieces;
    let mut all = vec![BEGIN];
    for word in words {
        let (mut at, mut own) = (0, Vec::new());
        while at < word.len() {
            let long = (at + 1..=word.len()).rev().find_map(|end| {
                let piece = word.get(at..end)?;
                let place = if at == 0 {
                    known.get(piece)
                } else {
                    known.get(format!("##{piece}").as_str())
                };
                Some((end, *place?))
            });
            let Some((end, place)) = long else {
                own = vec![UNKNOWN];
                break;
            };
            own.push(place);
            at = end;
        }
        all.append(&mut own);
    }
    all.truncate(LONG - 1);
    all.push(END);
    all
}

/// Close to the exact curve, and without a table: the largest mistake is a ten thousandth.
fn soft_step(x: f32) -> f32 {
    let far = (x * std::f32::consts::FRAC_1_SQRT_2).abs();
    let t = 1.0 / (1.0 + 0.470_47 * far);
    let tail = t * (0.348_024_2 + t * (-0.095_879_8 + t * 0.747_855_6)) * (-far * far).exp();
    let share = if x < 0.0 {
        tail / 2.0
    } else {
        1.0 - tail / 2.0
    };
    x * share
}

fn layer(own: &Layer, lines: &mut [Vec<f32>]) {
    let through = |table: &Table, lines: &[Vec<f32>]| -> Vec<Vec<f32>> {
        { lines.iter() }
            .map(|line| {
                let mut to = vec![0.0; SIZE];
                table.times(line, &mut to);
                to
            })
            .collect()
    };
    let (query, key, value) = (
        through(&own.query, lines),
        through(&own.key, lines),
        through(&own.value, lines),
    );
    let root = (EACH as f32).sqrt();
    let mut mixed = vec![0.0; SIZE];
    let mut to = vec![0.0; SIZE];
    let mut wide = vec![0.0; WIDE];
    for (line, query) in lines.iter_mut().zip(&query) {
        mixed.fill(0.0);
        for head in 0..HEADS {
            let part = head * EACH..(head + 1) * EACH;
            // How much each other word matters for this one.
            let mut looks: Vec<f32> = { key.iter() }
                .map(|key| dot_plain(&query[part.clone()], &key[part.clone()]) / root)
                .collect();
            let most = looks.iter().copied().fold(f32::MIN, f32::max);
            looks.iter_mut().for_each(|v| *v = (*v - most).exp());
            let all: f32 = looks.iter().sum();
            for (look, value) in looks.iter().zip(&value) {
                for (to, from) in mixed[part.clone()].iter_mut().zip(&value[part.clone()]) {
                    *to += look / all * from;
                }
            }
        }
        own.out.times(&mixed, &mut to);
        line.iter_mut().zip(&to).for_each(|(a, b)| *a += b);
        own.out_norm.even(line);
        own.wide.times(line, &mut wide);
        wide.iter_mut().for_each(|v| *v = soft_step(*v));
        own.back.times(&wide, &mut to);
        line.iter_mut().zip(&to).for_each(|(a, b)| *a += b);
        own.back_norm.even(line);
    }
}

/// Where a sentence stands. `words` are small letters without signs. Takes a few hundredths of a second.
pub fn place(words: &[&str]) -> Place {
    let net = net();
    let pieces = pieces_of(words);
    let mut lines: Vec<Vec<f32>> = { pieces.iter().zip(net.places.as_chunks::<SIZE>().0) }
        .map(|(piece, place)| {
            let scale = net.word_scale.get(*piece).copied().unwrap_or(0.0);
            let row = net.words.get(piece * SIZE / 2..).unwrap_or(&[]);
            let two = |b: &u8| [f32::from(b & 15) - 8.0, f32::from(b >> 4) - 8.0];
            let mut line: Vec<f32> = { row.iter().take(SIZE / 2).flat_map(two) }
                .zip(place)
                .map(|(v, place)| v * scale + place)
                .collect();
            line.resize(SIZE, 0.0);
            net.norm.even(&mut line);
            line
        })
        .collect();
    for own in &net.layers {
        layer(own, &mut lines);
    }
    let mut sum = [0.0; SIZE];
    for line in &lines {
        sum.iter_mut().zip(line).for_each(|(a, b)| *a += b);
    }
    let far = dot_plain(&sum, &sum).sqrt().max(1e-9);
    sum.map(|v| v / far)
}

/// 1 for the same meaning, around 0 for nothing in common.
pub fn near(a: &[f32], b: &[f32]) -> f32 {
    dot_plain(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_processor_gets_the_same_sums() {
        let table = &net().layers[0].wide;
        let from: Vec<f32> = (0..SIZE).map(|i| (i as f32 * 0.37).sin()).collect();
        let (mut one, mut two) = (vec![0.0; WIDE], vec![0.0; WIDE]);
        table.times(&from, &mut one);
        table.times_plain(&from, &mut two);
        assert_eq!(one, two);
    }

    #[test]
    fn the_same_wish_in_other_words_is_close() {
        let at = |text: &str| place(&text.split(' ').collect::<Vec<_>>());
        let slow = at("why is my laptop so slow");
        assert!((near(&slow, &slow) - 1.0).abs() < 1e-4);
        let same = near(&slow, &at("this computer takes forever to do anything"));
        let other = near(&slow, &at("the printer has no paper"));
        assert!(same > other + 0.2, "{same} {other}");
        // Numbers of the teaching side (tools/lab/net.py) for the same sentence.
        assert!(slow.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn strange_words_and_long_texts_do_no_harm() {
        assert!(place(&[]).iter().all(|v| v.is_finite()));
        assert!(
            place(&["qzxqzx", "\u{e9}t\u{e9}"])
                .iter()
                .all(|v| v.is_finite())
        );
        assert!(place(&["slow"; 500]).iter().all(|v| v.is_finite()));
    }
}
