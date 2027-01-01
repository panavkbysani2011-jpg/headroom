//! What each repeated reading costs on this laptop, in thousandths of a second of processor time.
//! cargo run --example cost -p headroom-win

use headroom_core::changes::Laptop;
use std::time::Instant;

fn cost<T>(name: &str, mut read: impl FnMut() -> T) {
    let before = headroom_win::own_work().unwrap_or_default();
    let start = Instant::now();
    let mut times = 0;
    // The clock of Windows counts work in steps of about 16 ms, so one reading alone cannot be measured.
    while start.elapsed().as_millis() < 1500 || times < 5 {
        std::hint::black_box(read());
        times += 1;
    }
    let work = headroom_win::own_work().unwrap_or_default() - before;
    let each = |seconds: f64| seconds * 1000.0 / f64::from(times);
    println!(
        "{name:<34} {:>8.2} ms work {:>8.2} ms time  ({times} times)",
        each(work),
        each(start.elapsed().as_secs_f64())
    );
}

fn main() {
    let mut strain = headroom_win::Strain::start().expect("counters");
    cost("strain, the watcher's counters", || strain.read(None));
    cost("processes, for every app", headroom_win::processes);
    cost("everything, room used again", headroom_win::everything);
    // A thread of its own has no room yet. An empty thread is taken off by the reader.
    cost("everything, new room each time", || {
        std::thread::spawn(headroom_win::everything).join().ok()
    });
    cost("an empty thread", || std::thread::spawn(|| ()).join().ok());
    cost("running, names only", headroom_win::running);
    cost("parts of one app", || headroom_win::parts("chrome"));
    cost("sound, who plays", headroom_win::sound);
    // As when 40 programs are calm: one look for each of them, and one look for all.
    let calm = [(std::process::id(), 1, 0); 40];
    cost("children of 40, one by one", || {
        calm.map(|one| headroom_win::Windows.children(&[one]).ok())
    });
    cost("children of 40, together", || {
        headroom_win::Windows.children(&calm).ok()
    });
    cost("front", headroom_win::front);
    cost("traffic, who reads and writes", headroom_win::traffic);
    cost("holds, handles of every app", headroom_win::holds);
    cost("graphics, for every app", headroom_win::graphics);
    cost("whole, memory of Windows", headroom_win::whole);
    cost("battery", headroom_win::battery);
    cost("memory", headroom_win::memory);
    cost("processor", headroom_win::cpu_times);
}
