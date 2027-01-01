//! Causes real trouble on this laptop, one kind at a time, and checks that the answer names it.
//! Not part of the usual tests, because it needs the laptop for itself for about a minute:
//! `cargo test --release -p headroom-win --test faults -- --ignored --nocapture`

use headroom_core::{
    changes::{Laptop, Speed},
    diagnose::{Answer, Look, compare, plain, why_slow},
};
use headroom_win::{Watch, Windows, app_name, parts};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_FLAG_NO_BUFFERING,
    UI::WindowsAndMessaging::{
        CreateWindowExW, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
    },
};

const MIB: usize = 1 << 20;

fn spin(threads: usize) {
    for _ in 0..threads {
        std::thread::spawn(|| {
            loop {
                std::hint::spin_loop();
            }
        });
    }
}

fn big_file() -> PathBuf {
    std::env::temp_dir().join("headroom-fault.bin")
}

/// Reads random places of a large file past Windows' cache. Reading does not wear a drive.
fn read_without_pause(seed: u64) {
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(big_file())
        .expect("opens");
    // Such reads need memory and places in steps of 4096 bytes.
    let mut space = vec![0u8; 68 * 1024];
    let start = space.as_ptr().align_offset(4096);
    let mut place = seed;
    loop {
        place = place
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let at = (place >> 33) % (4096 - 16) * 65_536;
        file.seek(SeekFrom::Start(at)).expect("moves");
        file.read_exact(&mut space[start..start + 64 * 1024])
            .expect("reads");
    }
}

fn cause(kind: &str) {
    match kind {
        "processor" => spin(16),
        "one core" => spin(1),
        "drive" => (0..32).for_each(|i| {
            std::thread::spawn(move || read_without_pause(i * 7919 + 1));
        }),
        // "build" fills more and for longer.
        what @ ("memory" | "build") => {
            let (most, seconds) = if what == "build" {
                (0.955, 300)
            } else {
                (0.92, 30)
            };
            let mut held = Vec::new();
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(seconds) {
                // Windows squeezes memory that rests, so the pressure is kept up. Some always stays free.
                let Some(memory) = headroom_win::memory() else {
                    break;
                };
                if memory.share() >= most || held.len() > 300 {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                // Different bytes, so Windows cannot make them small.
                let mut block = vec![0u64; 16 * MIB / 8];
                let mut n = held.len() as u64 + 1;
                for value in &mut block {
                    n ^= n << 13;
                    n ^= n >> 7;
                    n ^= n << 17;
                    *value = n;
                }
                held.push(block);
            }
        }
        "frozen" => {
            let text: Vec<u16> = "Headroom test window".encode_utf16().chain([0]).collect();
            let class: Vec<u16> = "STATIC".encode_utf16().chain([0]).collect();
            // SAFETY: null terminated texts; everything else may be null.
            unsafe {
                let window = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class.as_ptr(),
                    text.as_ptr(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    240,
                    80,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null(),
                );
                ShowWindow(window, SW_SHOWNOACTIVATE);
            }
        }
        other => panic!("{other}"),
    }
    // Ends by itself if the test is stopped.
    std::thread::sleep(Duration::from_secs(60));
    std::process::exit(0);
}

struct Trouble(Child);

impl Trouble {
    fn start(kind: &str) -> Self {
        let child = Command::new(std::env::current_exe().expect("this test"))
            .args(["each_real_fault_is_named", "--exact", "--ignored"])
            .env("HEADROOM_FAULT", kind)
            .spawn()
            .expect("starts");
        Trouble(child)
    }
}

impl Drop for Trouble {
    fn drop(&mut self) {
        // Fails only if it has ended already.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn look(kind: &str) -> (Look, Answer) {
    let mut watch = Watch::start().expect("counters");
    watch.wait(Duration::from_secs(5));
    let look = watch.finish();
    let answer = why_slow(&look);
    println!("\n{kind}: {} ({})", answer.title, answer.sure.word());
    for step in &answer.steps {
        println!("  {}: {}. {}", step.name, step.word, step.detail);
    }
    println!("  small task: {:.1} ms", look.task.unwrap_or_default());
    (look, answer)
}

#[test]
#[ignore = "needs the laptop for itself"]
fn each_real_fault_is_named() {
    if let Ok(kind) = std::env::var("HEADROOM_FAULT") {
        cause(&kind);
    }
    let exe = std::env::current_exe().expect("this test");
    let me = app_name(&exe.file_name().expect("name").to_string_lossy());
    let name = plain(&me);
    let (_, calm) = look("nothing wrong");
    let mut wrong = Vec::new();
    let mut expect = |kind: &str, right: bool, title: &str| {
        if !right {
            wrong.push(format!("{kind}: {title}"));
        }
    };
    expect("nothing", !calm.title.contains(&name), &calm.title);

    {
        let trouble = Trouble::start("processor");
        std::thread::sleep(Duration::from_millis(500));
        let (before, found) = look("processor");
        let right = found.title == format!("{name} is keeping the processor busy");
        expect("processor", right, &found.title);
        for part in parts(&me).expect("parts") {
            if part.pid == trouble.0.id() {
                Windows
                    .set_speed(part.pid, part.started, Speed::CALM)
                    .expect("calms");
            }
        }
        let (after, _) = look("processor, calmed");
        let (text, better) = compare(&before, &after).expect("both measured");
        println!("  {text}");
        expect("calm helps", better, &text);
    }
    {
        let _trouble = Trouble::start("one core");
        std::thread::sleep(Duration::from_millis(500));
        let (_, found) = look("one core");
        let right = found.title == format!("{name} is working without a pause");
        expect("one core", right, &found.title);
    }
    {
        let _trouble = Trouble::start("frozen");
        // Windows waits five seconds before it calls a window frozen.
        std::thread::sleep(Duration::from_secs(4));
        let (_, found) = look("frozen");
        let right = found.title == format!("{name} is not responding");
        expect("frozen", right, &found.title);
    }
    {
        let mut file = fs::File::create(big_file()).expect("made");
        let block = vec![0x5Au8; 4 * MIB];
        for _ in 0..64 {
            file.write_all(&block).expect("written");
        }
        file.sync_all().expect("on the drive");
        drop(file);
        let trouble = Trouble::start("drive");
        std::thread::sleep(Duration::from_millis(500));
        let (_, found) = look("drive");
        drop(trouble);
        fs::remove_file(big_file()).expect("removed");
        let right =
            found.title.starts_with("Apps are waiting for drive") && found.advice.contains(&name);
        expect("drive", right, &format!("{} {}", found.title, found.advice));
    }
    {
        let _trouble = Trouble::start("memory");
        std::thread::sleep(Duration::from_secs(4));
        let (_, found) = look("memory");
        let right = found.title == "Your open apps need more memory than is free";
        expect("memory", right, &found.title);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
