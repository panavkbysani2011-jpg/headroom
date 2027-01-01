// The Headroom mark: a line on top, a block below, and the free space between them.
// Used by the app and by the build script, so there is one drawing for every place it appears.

/// Square picture as red, green, blue, alpha.
pub fn mark(side: u32) -> Vec<u8> {
    drawn(side, 0.5, [0x14, 0x60, 0xD2])
}

/// 4 points wide and 7 high, one number for each line, the leftmost point is 8.
#[allow(dead_code)]
const DIGITS: [[u8; 7]; 10] = [
    [6, 9, 9, 9, 9, 9, 6],
    [2, 6, 2, 2, 2, 2, 7],
    [6, 9, 1, 2, 4, 8, 15],
    [14, 1, 1, 6, 1, 1, 14],
    [2, 6, 10, 10, 15, 2, 2],
    [15, 8, 14, 1, 1, 9, 6],
    [6, 8, 8, 14, 9, 9, 6],
    [15, 1, 1, 2, 2, 4, 4],
    [6, 9, 9, 6, 9, 9, 6],
    [6, 9, 9, 7, 1, 1, 6],
];

/// The tile with two white digits instead of the block. For a side of 32.
#[allow(dead_code)]
pub fn number(side: u32, value: u8, tile_colour: [u8; 3]) -> Vec<u8> {
    const POINT: u32 = 3;
    // A block without height is nothing but the tile with its line, and the line is painted over below.
    let mut pixels = drawn(side, 0.8, tile_colour);
    for p in pixels.chunks_mut(4).filter(|p| p[3] == 255) {
        p[..3].copy_from_slice(&tile_colour);
    }
    let value = value.min(99);
    let wide = 2 * 4 * POINT + 2;
    let (left, top) = (
        side.saturating_sub(wide) / 2,
        side.saturating_sub(7 * POINT) / 2,
    );
    for (place, digit) in [value / 10, value % 10].into_iter().enumerate() {
        for (line, row) in DIGITS[usize::from(digit)].into_iter().enumerate() {
            for column in (0..4u32).filter(|c| row & (8 >> c) != 0) {
                let x = left + (place as u32 * (4 * POINT + 2)) + column * POINT;
                let y = top + line as u32 * POINT;
                for (dx, dy) in (0..POINT * POINT).map(|i| (i % POINT, i / POINT)) {
                    let at = (((y + dy) * side + x + dx) * 4) as usize;
                    if let Some(p) = pixels.get_mut(at..at + 4) {
                        p.fill(255);
                    }
                }
            }
        }
    }
    pixels
}

/// The same mark with the block starting at this height, and another colour behind it.
/// Edges are smoothed by looking at 16 points in each pixel.
pub fn drawn(side: u32, top: f32, tile_colour: [u8; 3]) -> Vec<u8> {
    // Left, top, right, bottom and corner radius, as shares of the side.
    const TILE: [f32; 5] = [0.0, 0.0, 1.0, 1.0, 0.22];
    const LINE: [f32; 5] = [0.22, 0.2, 0.78, 0.31, 0.04];
    let block = [0.22, top, 0.78, 0.8, 0.06_f32.min((0.8 - top) / 2.0)];
    let inside = |[left, top, right, bottom, radius]: [f32; 5], x: f32, y: f32| {
        let dx = (left + radius - x).max(x - right + radius).max(0.0);
        let dy = (top + radius - y).max(y - bottom + radius).max(0.0);
        dx * dx + dy * dy <= radius * radius
    };
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for i in 0..side * side {
        let (mut tile, mut white) = (0.0, 0.0);
        for point in 0..16 {
            let x = ((i % side) as f32 + ((point % 4) as f32 + 0.5) / 4.0) / side as f32;
            let y = ((i / side) as f32 + ((point / 4) as f32 + 0.5) / 4.0) / side as f32;
            if inside(TILE, x, y) {
                tile += 1.0;
                if inside(LINE, x, y) || inside(block, x, y) {
                    white += 1.0;
                }
            }
        }
        let share = if tile > 0.0 { white / tile } else { 0.0 };
        for colour in tile_colour {
            let colour = f32::from(colour);
            pixels.push((colour + (255.0 - colour) * share).round() as u8);
        }
        pixels.push((tile / 16.0 * 255.0_f32).round() as u8);
    }
    pixels
}
