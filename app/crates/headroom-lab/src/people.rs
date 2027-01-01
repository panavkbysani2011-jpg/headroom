//! `headroom-lab people <minutes> <file.csv> [seed] [headroom.exe]`: invented people use invented apps, day after day.
//! They sit down in the morning, the afternoon and the evening, open what they usually open, and sometimes something else.
//! They read, type, and go back and forth. In the background something else needs the laptop. Every session is played
//! twice with the same dice, once with the real Headroom and once without, in an order drawn by lot.
//!
//! Between two sessions the clock of Headroom's habits jumps, so weeks fit into a night. Only programs of this lab are
//! opened, used and closed, and Headroom gets a data folder of its own. It ends at once when a real person touches the laptop.

use crate::load::{Dice, fill, think};
use headroom_win::{Sensors, Strain};
use std::{
    ffi::OsStr,
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{
            CreateProcessW, DeleteProcThreadAttributeList, EVENT_MODIFY_STATE,
            EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, OpenEventW,
            OpenProcess, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, PROCESS_CREATE_PROCESS,
            PROCESS_INFORMATION, STARTUPINFOEXW, SetEvent, UpdateProcThreadAttribute,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYEVENTF_KEYUP, MOUSEEVENTF_MOVE, SendInput,
        },
        WindowsAndMessaging::{
            CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows,
            GetForegroundWindow, GetMessageW, GetShellWindow, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SMTO_NORMAL,
            SW_RESTORE, SW_SHOWDEFAULT, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
            TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        },
    },
};

const HEAD: &str = "at,day,hour,session,arm,step,what,app,ready,ms,front,free_mb";
const NO_BUFFERING: u32 = 0x2000_0000;
const NO_WINDOW: u32 = 0x0800_0000;
const MIB: usize = 1 << 20;
const DAY: u64 = 86_400;
/// Every app of the lab starts like this, so nothing of the person's can be meant.
const MARK: &str = "study";

/// One line a second in both ways, for the next training. What was felt then is in the files of the apps.
const SECONDS: &str = "at,day,hour,session,arm,busy,queue,fetched,free,drive_busy,drive_queue,limit,promised,answer,gap";

/// Name, what it reads at the start, what it holds, how much it computes at the start (in ms of one processor).
const APPS: [(&str, usize, usize, u64); 6] = [
    ("study mail", 90, 180, 300),
    ("study browser", 220, 450, 800),
    ("study notes", 40, 120, 150),
    ("study editor", 160, 350, 700),
    ("study photos", 120, 300, 400),
    ("study game", 260, 600, 900),
];
/// The hour and what is usually opened then, one after the other.
const DAYS: [(u64, [usize; 3]); 3] = [(8, [0, 1, 2]), (15, [2, 3, 1]), (20, [4, 5, 1])];

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn since_1970() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |t| t.as_secs_f64())
}

// The apps.

static HELD: Mutex<Vec<Vec<u64>>> = Mutex::new(Vec::new());

/// `WM_APP` is a click: the app touches a third of what it holds before it answers, as real ones do.
unsafe extern "system" fn answers(window: HWND, what: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    match what {
        WM_APP => {
            let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
            let third = held.len() / 3;
            for value in held[..third]
                .iter_mut()
                .flat_map(|b| b.iter_mut().step_by(512))
            {
                *value = value.wrapping_add(1);
            }
            1
        }
        WM_DESTROY => {
            // SAFETY: only tells the loop of this thread to end.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: hands on what Windows gave.
        _ => unsafe { DefWindowProcW(window, what, a, b) },
    }
}

/// Draws sixty pictures a second while it is in front and writes down how many came late.
fn draw(turns: u32, felt: &Path) {
    let beat = Duration::from_micros(16_667);
    let me = std::process::id();
    let name = own_name();
    loop {
        // SAFETY: a null window is refused; the number is not asked for.
        let front = unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
            pid == me
        };
        if !front {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let (mut late, mut worst) = (0, 0.0f64);
        let mut next = Instant::now() + beat;
        for _ in 0..60 {
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            think(turns);
            let took = next.elapsed().as_secs_f64() * 1e3;
            late += u32::from(took > 16.667);
            worst = worst.max(took);
            next = (next + beat).max(Instant::now());
        }
        let line = format!("{:.1},{name},{late},{worst:.0}\n", since_1970());
        if let Ok(mut file) = fs::OpenOptions::new().append(true).create(true).open(felt) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

fn own_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// Started without words under the name of one of the invented apps: be that app. Its settings are in its own folder,
/// because Headroom opens it without any words, too.
pub fn is_app() -> bool {
    let name = own_name();
    let Some((name, _, holds, starts)) = APPS.iter().find(|a| a.0 == name) else {
        return false;
    };
    let Some(folder) = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.to_path_buf()))
    else {
        return true;
    };
    let turns = fs::read_to_string(folder.with_file_name("turns.txt"));
    let turns: u32 = turns
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(20_000);
    let mut buffer = vec![0u8; MIB];
    if let Ok(mut file) = fs::File::open(folder.join("parts.pak")) {
        while let Ok(1..) = file.read(&mut buffer) {}
    }
    // Twenty rounds are about the time of one picture's work times twenty.
    let begun = Instant::now();
    let work = Duration::from_millis(*starts);
    let mut spent = Duration::ZERO;
    while spent < work && begun.elapsed() < work * 20 {
        let one = Instant::now();
        think(2_000);
        // Time in which it was not served does not count as work done.
        spent += one.elapsed().min(Duration::from_micros(200));
    }
    {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let mut dice = Dice(*holds as u64);
        for _ in 0..holds / 4 {
            let mut block = vec![0u64; 4 * MIB / 8];
            fill(&mut block, &mut dice);
            held.push(block);
        }
    }
    let felt = folder.with_file_name(format!("felt-{name}.csv"));
    std::thread::spawn(move || draw(turns, &felt));
    let (class, title) = (wide("HeadroomLabStudy"), wide(name));
    // SAFETY: null terminated texts that outlive the calls; the class has a procedure of the right kind; everything else
    // may be null. The first ShowWindow follows what the starter asked for, small or not.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let kind = WNDCLASSW {
            lpfnWndProc: Some(answers),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&kind);
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            700,
            450,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null(),
        );
        ShowWindow(window, SW_SHOWDEFAULT);
        let mut message = MSG::default();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

// The person.

fn send(inputs: &[INPUT]) {
    // SAFETY: the count and the size are those of our own list.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

struct Person {
    folder: PathBuf,
    /// When a hand of this person last touched the laptop. Anything later was somebody else.
    touched: Instant,
}

impl Person {
    fn hand(&mut self) {
        for way in [1, -1] {
            let mut one = INPUT {
                r#type: INPUT_MOUSE,
                ..Default::default()
            };
            one.Anonymous.mi.dx = way;
            one.Anonymous.mi.dwFlags = MOUSEEVENTF_MOVE;
            send(&[one]);
        }
        self.touched = Instant::now();
    }

    /// True if a real person is there.
    fn disturbed(&self) -> bool {
        headroom_win::idle_seconds() + 2 < self.touched.elapsed().as_secs()
    }

    /// Lets time pass, with the hands on the laptop or off it.
    fn pass(&mut self, seconds: f64, hands: bool) -> io::Result<()> {
        let begun = Instant::now();
        while begun.elapsed().as_secs_f64() < seconds {
            if self.disturbed() {
                return Err(io::Error::other("somebody uses the laptop"));
            }
            if self.folder.join("stop").exists() {
                return Err(io::Error::other("told to stop"));
            }
            if hands {
                self.hand();
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        Ok(())
    }

    /// Opens an app or goes back to it, and waits until it answers. Gives whether it was there already, the
    /// milliseconds, and whether it came to the front.
    fn go_to(&mut self, app: &str) -> io::Result<(bool, f64, bool)> {
        self.hand();
        let begun = Instant::now();
        let late = || begun.elapsed() > Duration::from_secs(60);
        let there = window_of(app);
        if there.is_none() && running(app).is_empty() {
            start_like_a_click(&place(&self.folder, app))?;
        }
        let window = loop {
            if let Some(window) = window_of(app) {
                break window as HWND;
            }
            if late() {
                return Err(io::Error::other(format!("{app} did not open")));
            }
            std::thread::sleep(Duration::from_millis(15));
        };
        // A key that no keyboard has. Whoever pressed last may bring a window to the front.
        for up in [0, KEYEVENTF_KEYUP] {
            let mut one = INPUT {
                r#type: INPUT_KEYBOARD,
                ..Default::default()
            };
            one.Anonymous.ki.wVk = 0xE8;
            one.Anonymous.ki.dwFlags = up;
            send(&[one]);
        }
        let mut told = 0;
        // SAFETY: a window that closed meanwhile only makes the calls fail. The answer goes into a number of ours.
        let front = unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
            SendMessageTimeoutW(window, WM_APP, 0, 0, SMTO_NORMAL, 30_000, &mut told);
            GetForegroundWindow() == window
        };
        self.touched = Instant::now();
        Ok((there.is_some(), begun.elapsed().as_secs_f64() * 1e3, front))
    }
}

fn place(folder: &Path, app: &str) -> PathBuf {
    folder.join(app).join(format!("{app}.exe"))
}

fn running(app: &str) -> Vec<u32> {
    let all = headroom_win::everything().unwrap_or_default();
    all.iter().filter(|s| s.app == app).map(|s| s.pid).collect()
}

/// The window of an invented app, as a number.
fn window_of(app: &str) -> Option<isize> {
    struct Search(Vec<u32>, Option<isize>);
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> i32 {
        let mut pid = 0;
        // SAFETY: `search` is the value below, which outlives EnumWindows.
        unsafe {
            let search = &mut *(search as *mut Search);
            GetWindowThreadProcessId(window, &mut pid);
            if search.0.contains(&pid) && IsWindowVisible(window) != 0 {
                search.1 = Some(window as isize);
                return 0;
            }
        }
        1
    }
    let pids = running(app);
    if pids.is_empty() {
        return None;
    }
    let mut search = Search(pids, None);
    // SAFETY: the callback matches the type and uses the value only during this call.
    unsafe { EnumWindows(Some(each), (&raw mut search) as LPARAM) };
    search.1
}

/// Starts a program as a child of the desktop, like a click on its icon.
fn start_like_a_click(program: &Path) -> io::Result<()> {
    let mut words = wide(format!("\"{}\"", program.display()));
    let folder = wide(program.parent().unwrap_or(program));
    // SAFETY: the list has the size that Windows asked for and outlives the start; the parent stays open until then; all
    // texts are null terminated; every handle is closed once.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut pid);
        let parent: HANDLE = OpenProcess(PROCESS_CREATE_PROCESS, 0, pid);
        if parent.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut size = 0;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size);
        let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = list.as_mut_ptr().cast();
        let mut start = STARTUPINFOEXW::default();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        let mut made = PROCESS_INFORMATION::default();
        let good = InitializeProcThreadAttributeList(list, 1, 0, &mut size) != 0
            && UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                (&raw const parent).cast(),
                size_of::<HANDLE>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            ) != 0;
        start.lpAttributeList = list;
        let good = good
            && CreateProcessW(
                std::ptr::null(),
                words.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT,
                std::ptr::null(),
                folder.as_ptr(),
                (&raw const start).cast(),
                &mut made,
            ) != 0;
        let error = io::Error::last_os_error();
        DeleteProcThreadAttributeList(list);
        CloseHandle(parent);
        if !good {
            return Err(error);
        }
        CloseHandle(made.hThread);
        CloseHandle(made.hProcess);
    }
    Ok(())
}

/// Windows forgets what it kept of a file when somebody opens it like this. So each start is one after a new day.
fn forget(file: &Path) {
    let _ = fs::OpenOptions::new()
        .read(true)
        .custom_flags(NO_BUFFERING)
        .open(file);
}

/// Closes the invented apps: first politely, then by force. Only those that lie in the folder of the lab.
fn close_all() {
    for polite in [true, false] {
        let mut any = false;
        for (app, ..) in APPS {
            for pid in running(app) {
                any = true;
                if polite {
                    if let Some(window) = window_of(app) {
                        // SAFETY: only leaves a message.
                        unsafe { PostMessageW(window as HWND, WM_CLOSE, 0, 0) };
                    }
                } else {
                    let _ = Command::new("taskkill")
                        .args(["/F", "/PID", &pid.to_string()])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .creation_flags(NO_WINDOW)
                        .status();
                }
            }
        }
        if any {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Looks at the laptop once a second and writes it down together with what is being played now.
struct Watch(Arc<Mutex<Option<String>>>);

impl Watch {
    fn start(file: &Path) -> io::Result<Self> {
        let fresh = !file.exists();
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(file)?;
        if fresh {
            writeln!(file, "{SECONDS}")?;
        }
        let played = Arc::new(Mutex::new(Some(String::new())));
        let what = played.clone();
        std::thread::spawn(move || {
            let (Some(mut strain), mut sensors) = (Strain::start(), Sensors::new()) else {
                return;
            };
            let mut before = None;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let now = headroom_win::cpu_times();
                let busy = before.zip(now).and_then(|(a, b)| headroom_core::busy(a, b));
                before = now;
                let signs = strain.read(busy);
                let promised = sensors.read(false).promised;
                let played = what.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let Some(played) = played else { return };
                if played.is_empty() {
                    continue;
                }
                let line: Vec<String> = [
                    signs.busy,
                    signs.queue,
                    signs.fetched,
                    signs.free,
                    signs.drive.map(|d| d.0),
                    signs.drive.map(|d| d.1),
                    signs.limit,
                    promised.map(|(a, b)| a as f64 / b.max(1) as f64),
                    signs.answer,
                    signs.gap,
                ]
                .map(crate::night::number)
                .into();
                // A line that is lost is one second less to learn from.
                let _ = writeln!(file, "{:.1},{played},{}", since_1970(), line.join(","));
            }
        });
        Ok(Watch(played))
    }

    /// Nothing is written down between two sessions.
    fn plays(&self, what: String) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(what);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

struct Helper(Child);

impl Helper {
    fn start(program: &Path, data: &Path, clock: &Path) -> io::Result<Self> {
        let child = Command::new(program)
            .arg("--hidden")
            .env("HEADROOM_DATA", data)
            .env("HEADROOM_CLOCK", clock)
            .env("HEADROOM_TRACE", "1")
            .creation_flags(NO_WINDOW)
            .spawn()?;
        Ok(Helper(child))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let name = wide(r"Local\Headroom.quit");
        // SAFETY: a null terminated name; the handle is closed once.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if !event.is_null() {
                SetEvent(event);
                CloseHandle(event);
            }
        }
        for _ in 0..40 {
            if !matches!(self.0.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        // It writes down each change first, so the next start puts right what this leaves.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Load(Child);

impl Drop for Load {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Go(&'static str),
    /// Seconds, and whether the hands are on the laptop.
    Pass(f64, bool),
    Load(String),
    Calm,
}

/// What kind of day it is. With ordinary days alone, memory was nearly full at only 53 of 952 clicks, although that is
/// when a laptop hurts.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Ordinary,
    /// Memory is full before the first app is opened, and there is more going back and forth.
    Full,
    /// Nobody's habits: every app is as likely as any other, so guesses are often wrong.
    Anyone,
}

fn kind(day: u64) -> Kind {
    match day % 4 {
        0 => Kind::Ordinary,
        2 => Kind::Anyone,
        _ => Kind::Full,
    }
}

/// What happens in one session. The same seed gives the same session.
fn session(dice: &mut Dice, usual: [usize; 3], all: usize, room: usize, kind: Kind) -> Vec<Step> {
    let mut steps = Vec::new();
    if kind == Kind::Full {
        // More than fits, and all of it is in use all the time. Only that made memory really full:
        // under 5% free in a third of the seconds. With half in use, 850 MB stayed free.
        let end = (room + 900).clamp(800, 5_000);
        steps.push(Step::Load(format!("leak:400:{end}:100")));
    }
    steps.push(Step::Pass(26.0, false));
    let mut open: Vec<&'static str> = Vec::new();
    for (i, usual) in usual.into_iter().enumerate() {
        // Four times of five it is the habit.
        let app = if dice.below(5) == 0 || kind == Kind::Anyone {
            dice.below(APPS.len())
        } else {
            usual
        };
        let app = APPS[app].0;
        steps.push(Step::Go(app));
        open.push(app);
        steps.push(Step::Pass(6.0 + dice.below(5) as f64, true));
        // Reading. The hands rest.
        steps.push(Step::Pass(10.0 + dice.below(6) as f64, false));
        if i == 0 && kind != Kind::Full {
            // In the first night hardly a second lagged, so nothing could be said about lag. Now half of the loads are those
            // that made this laptop lag in the long test.
            let load = match dice.below(8) {
                0 => None,
                1 => Some(format!("cpu:{all}:100")),
                2 => Some("files:4".to_string()),
                3 => Some(format!(
                    "leak:{}:{}:0",
                    dice.pick(&[40, 80]),
                    room.clamp(500, 4_000)
                )),
                4 => Some(format!("cpu:{}:100,read:32:512:0", 2 * all)),
                _ => Some(format!(
                    "leak:{}:{}:{}",
                    dice.pick(&[120, 250]),
                    (room + 900).clamp(800, 5_000),
                    dice.pick(&[30, 100])
                )),
            };
            steps.extend(load.map(Step::Load));
        }
    }
    for _ in 0..if kind == Kind::Full { 6 } else { 4 } {
        steps.push(Step::Go(dice.pick(&open)));
        steps.push(Step::Pass(5.0 + dice.below(4) as f64, true));
        steps.push(Step::Pass(5.0 + dice.below(4) as f64, false));
    }
    steps.push(Step::Calm);
    steps.push(Step::Pass(6.0, true));
    steps
}

fn morning() -> Vec<Step> {
    vec![
        Step::Pass(30.0, false),
        Step::Go(APPS[0].0),
        Step::Pass(4.0, true),
        Step::Pass(16.0, false),
        Step::Go(APPS[1].0),
        Step::Pass(4.0, true),
    ]
}

/// How much thinking takes about a quarter of the time of one picture when the laptop has nothing to do.
fn quarter_of_a_picture() -> u32 {
    let mut turns = 1_000u32;
    loop {
        let best = (0..5).map(|_| {
            let begun = Instant::now();
            think(turns);
            begun.elapsed()
        });
        if best.min().unwrap_or_default() >= Duration::from_micros(4_000) || turns > 50_000_000 {
            return turns;
        }
        turns += turns / 4;
    }
}

/// The same program, marked as one with windows of its own. Otherwise Windows gives it a black console, too.
fn without_console(mut program: Vec<u8>) -> Option<Vec<u8>> {
    let start = u32::from_le_bytes(program.get(0x3C..0x40)?.try_into().ok()?) as usize;
    if program.get(start..start + 4)? != b"PE\0\0" {
        return None;
    }
    // 24 bytes of headers come first, and the kind of window is 68 bytes after them. 2 is a window, 3 a console.
    let kind = program.get_mut(start + 24 + 68)?;
    if !matches!(*kind, 2 | 3) {
        return None;
    }
    *kind = 2;
    Some(program)
}

fn prepare(folder: &Path) -> io::Result<()> {
    let own = std::env::current_exe()?;
    fs::create_dir_all(folder)?;
    let _ = fs::remove_file(folder.join("stop"));
    let with_own_window = without_console(fs::read(&own)?)
        .ok_or_else(|| io::Error::other("this program has an unknown shape"))?;
    for (app, reads, ..) in APPS {
        let home = folder.join(app);
        fs::create_dir_all(&home)?;
        fs::write(home.join(format!("{app}.exe")), &with_own_window)?;
        let parts = home.join("parts.pak");
        if fs::metadata(&parts).map_or(0, |m| m.len()) != (reads * MIB) as u64 {
            let mut file = fs::File::create(&parts)?;
            let mut block = vec![0u64; MIB / 8];
            let mut dice = Dice(reads as u64);
            for _ in 0..reads {
                fill(&mut block, &mut dice);
                // SAFETY: plain numbers seen as bytes, same memory and length.
                file.write_all(unsafe {
                    std::slice::from_raw_parts(block.as_ptr().cast::<u8>(), MIB)
                })?;
            }
            file.sync_all()?;
        }
    }
    fs::copy(&own, folder.join(format!("{MARK} sync.exe")))?;
    fs::write(folder.join("turns.txt"), quarter_of_a_picture().to_string())
}

/// `mornings` is the short way: the same two apps every morning, only with Headroom. It shows whether a habit is learned.
pub fn run(minutes: f64, out: &Path, seed: u64, headroom: &Path, mornings: bool) -> io::Result<()> {
    if headroom_win::running()?.iter().any(|a| a == "headroom") {
        return Err(io::Error::other("Headroom runs already. Quit it first."));
    }
    let own = std::env::current_exe()?;
    let folder = own
        .parent()
        .unwrap_or(Path::new("."))
        .join("lab")
        .join(if mornings { "mornings" } else { "people" });
    prepare(&folder)?;
    if !mornings {
        crate::large_file(&folder.with_file_name("big.bin"))?;
    }
    headroom_win::first_in_line();
    let data = folder.join("headroom");
    fs::create_dir_all(&data)?;
    // Apps that somebody needs meanwhile, separated by commas, are left alone.
    let own = std::env::var("HEADROOM_LAB_PROTECT").unwrap_or_default();
    let own: Vec<&str> = own.split(',').filter(|a| !a.is_empty()).collect();
    let settings = data.join("settings.toml");
    if !settings.exists() {
        fs::write(
            &settings,
            format!(
                "toured = true\nclose_explained = true\nautomatic = true\nauto_clean = false\nmessages = false\nprotected = {own:?}\n"
            ),
        )?;
    }
    // Another question: does clearing memory help, or does it fight against Windows? Then the second round is Headroom
    // too, with everything but its help with memory. Written into a table of its own.
    let clearing = std::env::var_os("HEADROOM_LAB_CLEARING").is_some();
    let clock = folder.join("clock.txt");
    // Goes on with the day after the last one, so that habits can grow over several nights.
    let past = fs::read_to_string(out).unwrap_or_default();
    let last = past
        .lines()
        .last()
        .and_then(|l| l.split(',').nth(1)?.parse::<u64>().ok());
    // From day 98 on all kinds of days take turns, so the other question begins there.
    let first = last.map_or(if clearing { 98 } else { 1 }, |day| day + 1);
    let fresh = past.is_empty();
    let mut file = fs::OpenOptions::new().append(true).create(true).open(out)?;
    if fresh {
        writeln!(file, "{HEAD}")?;
    }
    let watch = Watch::start(&out.with_file_name(format!(
        "{}-seconds.csv",
        out.file_stem().unwrap_or_default().to_string_lossy()
    )))?;
    let mut person = Person {
        folder: folder.clone(),
        touched: Instant::now(),
    };
    person.hand();
    let begun = Instant::now();
    let all = headroom_win::processors() as usize;
    let mut number = 0u64;
    for day in first.. {
        for (hour, usual) in DAYS.into_iter().take(if mornings { 1 } else { DAYS.len() }) {
            number += 1;
            let same = seed * 1_000_000 + day * 10 + hour;
            let room = headroom_win::free_memory().unwrap_or(0) as usize / MIB;
            let steps = session(&mut Dice(same), usual, all, room, kind(day));
            let mut arms = ["headroom", if clearing { "kept" } else { "without" }];
            if Dice(same + 7).below(2) == 0 {
                arms.reverse();
            }
            let (steps, arms) = if mornings {
                (morning(), &["headroom"][..])
            } else {
                (steps, &arms[..])
            };
            for arm in arms.iter().copied() {
                let here = u64::from(headroom_win::local_hour());
                fs::write(
                    &clock,
                    (day * DAY + (24 + hour - here) % 24 * 3600).to_string(),
                )?;
                for (app, ..) in APPS {
                    forget(&folder.join(app).join("parts.pak"));
                }
                if clearing {
                    help_memory(&settings, arm == "headroom")?;
                }
                let helper = (arm != "without")
                    .then(|| Helper::start(headroom, &data, &clock))
                    .transpose()?;
                watch.plays(format!("{day},{hour},{number},{arm}"));
                let played = play(
                    &mut person,
                    &steps,
                    |step, what, app, seen: (bool, f64, bool)| {
                        writeln!(
                            file,
                            "{:.1},{day},{hour},{number},{arm},{step},{what},{app},{},{:.0},{},{}",
                            since_1970(),
                            u8::from(seen.0),
                            seen.1,
                            u8::from(seen.2),
                            headroom_win::free_memory().unwrap_or(0) >> 20,
                        )
                    },
                );
                watch.plays(String::new());
                close_all();
                drop(helper);
                played?;
                if begun.elapsed().as_secs_f64() >= minutes * 60.0 {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

/// Turns the help with memory on or off in the settings of the Headroom that is tested.
fn help_memory(settings: &Path, on: bool) -> io::Result<()> {
    const WORD: &str = "help_memory";
    let old = fs::read_to_string(settings)?;
    let mut text: String = old
        .lines()
        .filter(|line| !line.trim_start().starts_with(WORD))
        .map(|line| format!("{line}\n"))
        .collect();
    // First, because a line after a heading in brackets would belong to that heading.
    text.insert_str(0, &format!("{WORD} = {on}\n"));
    fs::write(settings, text)
}

fn play(
    person: &mut Person,
    steps: &[Step],
    mut note: impl FnMut(usize, &str, &str, (bool, f64, bool)) -> io::Result<()>,
) -> io::Result<()> {
    let mut load: Option<Load> = None;
    let mut seen: Vec<&str> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        match step {
            Step::Pass(seconds, hands) => person.pass(*seconds, *hands)?,
            Step::Go(app) => {
                let what = if seen.contains(app) { "back" } else { "open" };
                let result = person.go_to(app)?;
                seen.push(app);
                note(i, what, app, result)?;
            }
            Step::Load(spec) => {
                let program = person.folder.join(format!("{MARK} sync.exe"));
                let big = person.folder.with_file_name("big.bin");
                note(i, "load", &spec.replace(',', "+"), (false, 0.0, false))?;
                let child = Command::new(program)
                    .arg("hog")
                    .arg(spec)
                    .arg(big)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(NO_WINDOW)
                    .spawn()?;
                load = Some(Load(child));
            }
            Step::Calm => load = None,
        }
    }
    drop(load);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_get_the_same_session() {
        for seed in 0..150 {
            let kind = kind(seed);
            let one = session(&mut Dice(seed), DAYS[0].1, 8, 2_000, kind);
            assert_eq!(one, session(&mut Dice(seed), DAYS[0].1, 8, 2_000, kind));
            let time: f64 = { one.iter() }
                .map(|s| if let Step::Pass(t, _) = s { *t } else { 0.0 })
                .sum();
            assert!((100.0..230.0).contains(&time), "{time}");
            let clicks = one.iter().filter(|s| matches!(s, Step::Go(_))).count();
            assert_eq!(clicks, if kind == Kind::Full { 9 } else { 7 });
            let full = matches!(one.first(), Some(Step::Load(_)));
            assert_eq!(full, kind == Kind::Full, "full from the first second on");
        }
    }

    #[test]
    fn only_a_program_is_changed_and_only_in_one_place() {
        let own = fs::read(std::env::current_exe().expect("own place")).expect("own file");
        let new = without_console(own.clone()).expect("a program");
        assert_eq!(own.len(), new.len());
        let other = own.iter().zip(&new).filter(|(a, b)| a != b).count();
        assert_eq!(other, 1, "a test program has a console");
        assert!(without_console(vec![0; 9]).is_none());
        assert!(without_console(vec![0; 900]).is_none());
    }

    #[test]
    fn habits_are_seen_in_most_sessions() {
        let first = |seed, kind| {
            let steps = session(&mut Dice(seed), DAYS[0].1, 8, 2_000, kind);
            steps.into_iter().find(|s| matches!(s, Step::Go(_)))
        };
        let mail = |kind| {
            let same = |s: &u64| first(*s, kind) == Some(Step::Go("study mail"));
            (0..200).filter(same).count()
        };
        assert!((140..195).contains(&mail(Kind::Ordinary)));
        assert!((140..195).contains(&mail(Kind::Full)));
        assert!(mail(Kind::Anyone) < 70, "no habit");
    }
}
