//! Sizes as boxes: the larger a folder, the larger its box. Boxes stay close to squares, so they can be compared.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The longest side against the shortest of the worst box, if these stand side by side along `side`.
fn worst(row: &[f64], side: f64) -> f64 {
    let sum: f64 = row.iter().sum();
    let deep = sum / side;
    row.iter()
        .map(|size| {
            let long = size / deep;
            (long / deep).max(deep / long)
        })
        .fold(1.0, f64::max)
}

/// One box for each size, in the same order. Sizes come largest first. The whole is `wide` by 1, and the answer is in
/// shares of width and height, so it fits any size of the same shape.
pub fn boxes(sizes: &[u64], wide: f64) -> Vec<Area> {
    let total: u64 = sizes.iter().sum();
    let mut areas = vec![Area::default(); sizes.len()];
    if total == 0 || wide <= 0.0 {
        return areas;
    }
    let sizes: Vec<f64> = { sizes.iter() }
        .map(|s| *s as f64 / total as f64 * wide)
        .collect();
    let (mut x, mut y, mut width, mut height) = (0.0, 0.0, wide, 1.0);
    let mut from = 0;
    while from < sizes.len() && sizes[from] > 0.0 {
        let side = f64::min(width, height);
        let mut to = from + 1;
        // One more may join as long as that makes the boxes squarer.
        while to < sizes.len()
            && sizes[to] > 0.0
            && worst(&sizes[from..=to], side) <= worst(&sizes[from..to], side)
        {
            to += 1;
        }
        let sum: f64 = sizes[from..to].iter().sum();
        let deep = sum / side;
        let mut along = 0.0;
        for i in from..to {
            let long = sizes[i] / deep;
            areas[i] = if width >= height {
                Area {
                    x,
                    y: y + along,
                    width: deep,
                    height: long,
                }
            } else {
                Area {
                    x: x + along,
                    y,
                    width: long,
                    height: deep,
                }
            };
            along += long;
        }
        if width >= height {
            x += deep;
            width -= deep;
        } else {
            y += deep;
            height -= deep;
        }
        (width, height) = (width.max(1e-9), height.max(1e-9));
        from = to;
    }
    for area in &mut areas {
        area.x /= wide;
        area.width /= wide;
    }
    areas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_have_the_right_size_and_fill_everything() {
        let sizes = [600, 300, 200, 100, 60, 40, 7, 0];
        let areas = boxes(&sizes, 2.0);
        let total: u64 = sizes.iter().sum();
        for (size, area) in sizes.iter().zip(&areas) {
            let share = *size as f64 / total as f64;
            assert!((area.width * area.height - share).abs() < 1e-6, "{area:?}");
            assert!(area.x + area.width < 1.0 + 1e-6 && area.y + area.height < 1.0 + 1e-6);
        }
        for (i, a) in areas.iter().enumerate() {
            for b in &areas[i + 1..] {
                let apart = a.x + a.width <= b.x + 1e-6
                    || b.x + b.width <= a.x + 1e-6
                    || a.y + a.height <= b.y + 1e-6
                    || b.y + b.height <= a.y + 1e-6;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        let long = |a: &Area| (a.width * 2.0 / a.height).max(a.height / a.width / 2.0);
        assert!(areas[..6].iter().all(|a| long(a) < 4.0), "{areas:?}");
    }

    #[test]
    fn nothing_and_one_thing_work_too() {
        assert!(boxes(&[], 2.0).is_empty());
        assert_eq!(boxes(&[0], 2.0), [Area::default()]);
        let one = boxes(&[5], 2.0)[0];
        assert!((one.width - 1.0).abs() < 1e-9 && (one.height - 1.0).abs() < 1e-9);
    }
}
