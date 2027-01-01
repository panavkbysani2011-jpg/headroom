//! The proof for the safety core: a process that calms and undoes without pause is killed 100 times
//! at moments nobody chose. After each kill the next start must put everything back.
//! It only ever touches copies of ping that this test starts itself.

use headroom_core::{
    changes::{Journal, Laptop, calm, undo},
    guard::{Moment, check},
};
use headroom_store::Store;
use headroom_win::Windows;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

const KILLS: usize = 100;

/// Runs inside the process that gets killed.
fn work_until_killed(folder: &Path, app: &str) {
    let (mut store, _) = Store::open(&folder.join("journal.db")).expect("journal");
    let parts = headroom_win::parts(app).expect("parts");
    for now in 0..=u64::MAX {
        calm(&mut store, &Windows, &parts, now).expect("calms");
        undo(&mut store, &Windows, now, |_| true).expect("undoes");
    }
}

struct Dummies(Vec<Child>, PathBuf);

impl Drop for Dummies {
    fn drop(&mut self) {
        for child in &mut self.0 {
            // Fails only if it has ended already.
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.1);
    }
}

#[test]
fn killed_100_times_and_always_put_back() {
    if let Ok(folder) = std::env::var("HEADROOM_KILL_FOLDER") {
        let app = std::env::var("HEADROOM_KILL_APP").expect("app");
        return work_until_killed(Path::new(&folder), &app);
    }
    let folder = std::env::temp_dir().join(format!("headroom-kill-{}", std::process::id()));
    fs::create_dir_all(&folder).expect("folder");
    let app = format!("headroom-dummy-{}", std::process::id());
    let file = folder.join(format!("{app}.exe"));
    fs::copy(r"C:\Windows\System32\PING.EXE", &file).expect("copied");
    let mut dummies = Dummies(Vec::new(), folder.clone());
    for _ in 0..3 {
        let child = Command::new(&file)
            .args(["-n", "600", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn();
        dummies.0.push(child.expect("starts"));
    }
    let parts = headroom_win::parts(&app).expect("parts");
    assert_eq!(parts.len(), 3);
    let quiet = Moment {
        sound: Some(vec![]),
        ..Default::default()
    };
    assert_eq!(check(&parts, &quiet), Ok(()));
    let speeds = || {
        parts
            .iter()
            .map(|p| Windows.speed(p.pid, p.started).expect("reads"))
            .collect::<Vec<_>>()
    };
    let before = speeds();
    assert!(before.iter().all(Option::is_some));

    let journal = folder.join("journal.db");
    let (mut found_open, mut found_changed) = (0, 0);
    for round in 0..KILLS {
        let mut worker = Command::new(std::env::current_exe().expect("this test"))
            .args(["killed_100_times_and_always_put_back", "--exact"])
            .env("HEADROOM_KILL_FOLDER", &folder)
            .env("HEADROOM_KILL_APP", &app)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("starts");
        // Different every time, and long enough to be in the middle of the work.
        std::thread::sleep(Duration::from_millis(60 + (round as u64 * 37) % 90));
        assert!(
            worker.try_wait().expect("asks").is_none(),
            "the worker stopped by itself"
        );
        worker.kill().expect("killed");
        worker.wait().expect("ended");

        found_changed += usize::from(speeds() != before);
        let (mut store, damaged) = Store::open(&journal).expect("opens");
        assert!(!damaged, "round {round}: the journal was damaged");
        found_open += usize::from(!store.open().expect("reads").is_empty());
        let left = undo(&mut store, &Windows, 1, |_| true).expect("undoes");
        assert_eq!(left, 0);
        assert_eq!(speeds(), before, "round {round}");
        assert!(store.open().expect("reads").is_empty());
    }
    println!(
        "{KILLS} kills: {found_open} found an open entry, {found_changed} found a changed app"
    );
    assert!(
        found_changed > 5,
        "too few kills hit the middle: {found_changed}"
    );
}
