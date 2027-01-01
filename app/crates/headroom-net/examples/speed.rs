//! How long one question takes: cargo run --release -p headroom-net --example speed

use std::time::Instant;

fn main() {
    let words: Vec<&str> = "why was my laptop so slow yesterday at four"
        .split(' ')
        .collect();
    headroom_net::place(&words);
    let mut times: Vec<f64> = (0..60)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(headroom_net::place(&words));
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("one question: {:.1} ms (middle of 60)", times[30]);
}
