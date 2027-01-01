//! Draws the real screens off screen: pictures to look at, and checks that keys and clicks work.
//! Slint allows one platform per process, so everything that draws is one test.

use crate::{
    app::{Controller, sample_history},
    charts,
    doctor::News,
    keeper::Order,
    look,
    sampler::{Ask, Readings},
    settings::{self, Look, Settings},
    tasks::{Job, Kind as Task, Line, News as News2},
    trial,
    ui::{
        Account, Changes, Charts, Clean, CleanPhase, Crashes, Deeper, Doctor, FileRow, Gallery,
        HiddenRow, Live, Main, OneApp, Options, Page, Past, Phase, Question, Series, Setup,
        SetupPhase, Since, Startup, Talk, Theme, Tokens, Tools, Trial, TrialPhase, Watchdog, Whole,
    },
};
use headroom_core::{
    Memory, Process,
    changes::{Entry, How, State},
    checkup::Battery,
    class,
    clean::Skip,
    diagnose, internet, plugs,
    records::{Record, Trouble},
    startup,
};
use headroom_win::{Depth, Lists, Snapshot, Volume};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, Rgb8Pixel, SharedString,
    VecModel,
    platform::{
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{cell::Cell, cell::RefCell, fs, path::PathBuf, rc::Rc, time::Duration};

thread_local! {
    static NEWEST: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
    static CLOCK: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// Paint only what is new, as the real window does. No pictures are written then.
    static SPARING: Cell<bool> = const { Cell::new(false) };
}

struct Paper;

impl Platform for Paper {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(if SPARING.get() {
            RepaintBufferType::ReusedBuffer
        } else {
            RepaintBufferType::NewBuffer
        });
        NEWEST.set(Some(window.clone()));
        Ok(window)
    }
    fn duration_since_start(&self) -> Duration {
        CLOCK.get()
    }
}

struct Screen(Rc<MinimalSoftwareWindow>);

impl Screen {
    fn newest() -> Self {
        Screen(NEWEST.take().expect("a window was just made"))
    }

    /// Lets timers, animations and change handlers finish. Draws, because Slint makes new parts while drawing.
    fn settle(&self) {
        for _ in 0..2 {
            CLOCK.set(CLOCK.get() + Duration::from_millis(150));
            slint::platform::update_timers_and_animations();
            self.draw();
        }
    }

    fn draw(&self) -> Vec<Rgb8Pixel> {
        let size = self.0.size();
        let mut pixels = vec![Rgb8Pixel::default(); (size.width * size.height) as usize];
        self.0.request_redraw();
        assert!(self.0.draw_if_needed(|renderer| {
            renderer.render(&mut pixels, size.width as usize);
        }));
        pixels
    }

    /// Share of the window that has to be painted for what is new.
    fn painted(&self) -> f64 {
        let size = self.0.size();
        let all = (size.width * size.height) as usize;
        let mut pixels = vec![Rgb8Pixel::default(); all];
        let mut painted = 0;
        self.0.draw_if_needed(|renderer| {
            let parts = renderer.render(&mut pixels, size.width as usize);
            painted = parts.iter().map(|(_, s)| s.width * s.height).sum();
        });
        f64::from(painted) / all as f64
    }

    fn size(&self, width: f32, height: f32, scale: f32) {
        self.0.dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        self.0.set_size(PhysicalSize::new(
            (width * scale) as u32,
            (height * scale) as u32,
        ));
        self.0
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
    }

    fn key(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.0
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.0.dispatch_event(WindowEvent::KeyReleased { text });
        self.settle();
    }

    fn point(&self, x: f32, y: f32) {
        let position = LogicalPosition::new(x, y);
        self.0
            .dispatch_event(WindowEvent::PointerMoved { position });
        self.settle();
    }

    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.point(x, y);
        self.0
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        self.0
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        self.settle();
    }

    fn picture(&self, name: &str) {
        self.settle();
        if SPARING.get() {
            return;
        }
        // For the website and the film: the pictures that are named there also in the shape of a real window, twice as sharp.
        let sharp = std::env::var("HEADROOM_SHARP").unwrap_or_default();
        if sharp.split(' ').any(|n| n == name) {
            let (size, scale) = (self.0.size(), self.0.scale_factor());
            self.size(1200.0, 750.0, 2.0);
            self.settle();
            self.save("sharp", name);
            let old = |n: u32| n as f32 / scale;
            self.size(old(size.width), old(size.height), scale);
            self.settle();
        }
        self.save("screens", name);
    }

    fn save(&self, folder: &str, name: &str) {
        let size = self.0.size();
        let pixels = self.draw();
        let folder =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/{folder}"));
        fs::create_dir_all(&folder).expect("folder");
        let file = fs::File::create(folder.join(format!("{name}.png"))).expect("file");
        let mut encoder = png::Encoder::new(file, size.width, size.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let bytes: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&bytes))
            .expect("picture");
    }
}

const GIB: u64 = 1 << 30;

/// A made-up laptop, so pictures never show anyone's real apps and tests give the same answer everywhere.
fn fake(step: u32, faults: bool) -> Readings {
    let names = [
        "sample browser",
        "A sample app with a very long name that will not fit in its column at any size",
        "sample music",
        "sample notes",
        "sample chat",
        "sample game",
        "sample mail",
    ];
    let wave = |middle: f64, size: f64| middle + size * (f64::from(step) / 4.0).sin();
    let processes = (0..200u32).map(|i| Process {
        pid: 100 + i,
        name: match names.get(i as usize) {
            Some(name) => (*name).into(),
            None if i == 7 => "Memory Compression".into(),
            None => format!("sample part {i}"),
        },
        memory: GIB / 2 / u64::from(i + 1),
        // The first five are busy, the first one most.
        cpu_time: u64::from(step)
            * (2e7 * f64::from(headroom_win::processors()) * 0.12 / f64::from(1 << (2 * i.min(9))))
                as u64,
    });
    Readings {
        time: f64::from(step) * 2.0,
        seconds: 2.0,
        memory: Some(Memory {
            used: if faults { 76 } else { 48 } * GIB / 10,
            total: 8 * GIB,
        }),
        processor: Some(wave(0.3, 0.2)),
        processes: Some(Ok(processes.collect())),
        snapshot: Some(Snapshot {
            cores: (0..8).map(|i| wave(0.4, 0.05 * f64::from(i))).collect(),
            clock: Some(2.5),
            graphics: Some(wave(0.2, 0.1)),
            heat: Some(wave(64.0, 3.0)),
            disk: Some(wave(0.3, 0.3)),
            disk_read: Some(3e6),
            disk_write: Some(4e5),
            download: Some(wave(2e6, 1.9e6)),
            upload: Some(wave(4e5, 3e5)),
            connected: Some(!faults),
            adapter: Some("Sample adapter".into()),
            battery: Some(Battery {
                percent: if faults { 8 } else { 72 },
                plugged: false,
                seconds_left: Some(8000),
                rate: Some(-8300),
            }),
            volumes: ["C:", "D:"]
                .map(|name| Volume {
                    name: name.into(),
                    free: 120 * GIB,
                    total: 238 * GIB,
                })
                .into(),
            promised: Some((10 * GIB, 18 * GIB)),
            cached: Some(GIB),
            drivers: Some(9 * GIB / 10),
            uptime: 100_000,
            depth: Some(Depth {
                lists: Some(Lists {
                    empty: 9 * GIB / 5,
                    changed: GIB / 20,
                    ready: [0, 0, GIB / 10, 0, GIB / 5, GIB, GIB / 10, 0],
                    damaged: 0,
                }),
                kernel: Some(GIB / 2),
                fetched: Some(wave(40.0, 30.0)),
                page_file: Some((0.11, 0.3)),
                promised_most: Some(13 * GIB),
                graphics_memory: Some(GIB / 3),
                megahertz: Some(wave(2500.0, 900.0)),
                limit: Some(1.0),
                heat_limit: Some(1.0),
                watts: Some(wave(12.0, 5.0)),
                cores: (0..8)
                    .map(|i| (2100.0 + 180.0 * f64::from(i), i > 5))
                    .collect(),
                chips: vec![headroom_win::Chip {
                    name: "Sample graphics".into(),
                    heat: Some(51.0),
                    megahertz: Some(1300.0),
                    fan: None,
                }],
                work: Some([0.2, 0.08, 0.02]),
                drive: Some([0.0004, 0.0011, 0.0]),
            }),
        }),
        ..Default::default()
    }
}

fn feed(app: &Controller, window: &Main, steps: std::ops::Range<u32>, faults: bool) {
    for step in steps {
        app.show_readings(window, fake(step, faults));
    }
}

fn themes(tokens: &Tokens, set: Theme) {
    // The colours of Windows' "Night sky" style theme.
    tokens.set_system(look::system_colours([
        0, 0xFFFFFF, 0xA6A6A6, 0xD6B4FD, 0x2B2B2B,
    ]));
    tokens.set_theme(set);
}

const PAGES: [(Page, &str); 28] = [
    (Page::Begin, "begin-empty"),
    (Page::Hands, "hands"),
    (Page::Home, "home"),
    (Page::More, "more"),
    (Page::Watchdog, "watchdog"),
    (Page::Memory, "memory"),
    (Page::Processor, "processor"),
    (Page::Storage, "storage"),
    (Page::Battery, "battery"),
    (Page::Network, "network"),
    (Page::Apps, "apps"),
    (Page::Develop, "develop"),
    (Page::OneApp, "one-app"),
    (Page::Settings, "settings"),
    (Page::History, "history"),
    (Page::Fix, "fix"),
    (Page::Trial, "trial"),
    (Page::Whole, "whole"),
    (Page::Clean, "clean"),
    (Page::Startup, "startup"),
    (Page::Laptop, "laptop"),
    (Page::Space, "space"),
    (Page::Options, "options"),
    (Page::Deeper, "deeper"),
    (Page::Programs, "programs"),
    (Page::Crashes, "crashes"),
    (Page::Report, "report"),
    (Page::About, "about"),
];

fn made_up_history() -> Vec<Entry> {
    let now = crate::keeper::now();
    let line = |batch, app: &str, minutes: u64, state| {
        Entry {
        batch,
        at: now - minutes * 60,
        ended: None,
        app: app.into(),
        parts: batch as usize,
        how: if batch == 6 { How::Pause } else { How::Calm },
        state,
        auto: batch % 2 == 1,
        note: match batch {
            5 => "A small test task took 251 ms before and 122 ms after. You opened it again.".into(),
            3 => "A small test task took 123 ms before and 121 ms after. That is no real difference, so it was undone.".into(),
            _ => String::new(),
        },
    }
    };
    vec![
        line(6, "sample browser", 0, State::Active),
        line(5, "sample music", 4, State::Undone),
        line(
            4,
            "a sample app with a very long name that will not fit in its column at any size",
            90,
            State::Active,
        ),
        line(3, "sample game", 300, State::Closed),
        line(2, "sample chat", 3000, State::Kept),
        line(1, "sample mail", 9000, State::Failed),
    ]
}

fn toured() -> Settings {
    Settings {
        toured: true,
        // Cleaning by itself has a test of its own.
        last_clean: crate::keeper::now(),
        ..Default::default()
    }
}

fn pictures() {
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, toured());
    window.show().expect("shown");
    screen.size(1040.0, 900.0, 1.0);
    window.set_page(Page::Apps);
    screen.picture("apps-loading");
    window.set_page(Page::History);
    screen.picture("history-empty");
    let mut readings = fake(0, false);
    readings.changes = Some(made_up_history());
    app.show_readings(&window, readings);
    feed(&app, &window, 1..90, false);
    window.invoke_wear_known(37_000, 23_000, 547);
    window.invoke_health_known("healthy healthy".into());
    feed(&app, &window, 90..91, false);
    for (theme, word) in [
        (Theme::Paper, "paper"),
        (Theme::Ink, "ink"),
        (Theme::Classic, "classic"),
        (Theme::Pulse, "pulse"),
        (Theme::Contrast, "contrast"),
    ] {
        themes(&window.global::<Tokens>(), theme);
        for (page, name) in PAGES {
            window.set_page(page);
            screen.picture(&format!("{name}-{word}"));
        }
        window.set_question(Question::Reset);
        screen.picture(&format!("dialog-{word}"));
        window.set_question(Question::None);
    }

    themes(&window.global::<Tokens>(), Theme::Paper);
    window.set_advanced(true);
    for (page, name) in PAGES {
        window.set_page(page);
        screen.size(720.0, 520.0, 1.0);
        screen.picture(&format!("{name}-smallest"));
        screen.size(1600.0, 1000.0, 1.0);
        screen.picture(&format!("{name}-large"));
        screen.size(960.0, 640.0, 2.25);
        screen.picture(&format!("{name}-225"));
        // The largest text in the smallest window is the hardest case.
        window.global::<Tokens>().set_zoom(1.3);
        screen.size(720.0, 520.0, 1.0);
        screen.picture(&format!("{name}-large-text"));
        window.global::<Tokens>().set_zoom(1.0);
    }

    screen.size(1040.0, 900.0, 1.0);
    window.set_page(Page::Home);
    window.set_error("sample details".into());
    window.set_toast("Settings are back to how they started".into());
    window.set_toast_action("Undo".into());
    screen.picture("home-error-toast");
    window.set_error("".into());
    window.set_toast("".into());
    feed(&app, &window, 91..112, true);
    themes(&window.global::<Tokens>(), Theme::Paper);
    assert_eq!(
        window.global::<Live>().get_verdict(),
        "Memory is nearly full."
    );
    // It says who it is, not only that it is full.
    let named = window.global::<Live>().get_culprit();
    assert!(!named.key.is_empty(), "somebody is named");
    screen.picture("home-problems");
    screen.size(720.0, 700.0, 1.0);
    screen.picture("home-problems-narrow");
    screen.size(1040.0, 900.0, 1.0);
    for step in 0..4 {
        window.set_tour(step);
        screen.settle();
        screen.picture(&format!("tour-{step}"));
    }
    window.set_tour(-1);
    check_pictures(&app, &window, &screen);
    trial_pictures(&app, &window, &screen);
    watchdog_pictures(&app, &window, &screen);
    // Spacing, shape and an own background, also at the size where things run out of room.
    let options = window.global::<Options>();
    window.invoke_choose_look(5);
    // As most people see it who like dark blue and every number: the window as it first opens, at 125 percent.
    let advanced = window.get_advanced();
    window.invoke_choose_advanced(true);
    options.invoke_type_background("#1E2A38".into());
    screen.size(960.0, 640.0, 1.25);
    for (page, word) in PAGES {
        window.set_page(page);
        screen.settle();
        screen.picture(&format!("{word}-own"));
    }
    options.invoke_type_background("#F7D9E3".into());
    window.invoke_choose_advanced(advanced);
    options.set_has_record(true);
    for (spacing, corners, name) in [(0, 1, "compact"), (2, 3, "roomy")] {
        options.invoke_choose_spacing(spacing);
        options.invoke_choose_corners(corners);
        options.invoke_choose_strong_lines(spacing == 0);
        options.set_has_record(true);
        for (page, word) in PAGES {
            window.set_page(page);
            screen.size(1040.0, 1300.0, 1.0);
            screen.picture(&format!("{word}-{name}"));
        }
        window.global::<Tokens>().set_zoom(1.3);
        screen.size(720.0, 2600.0, 1.0);
        screen.picture(&format!("settings-{name}-large-text"));
        window.global::<Tokens>().set_zoom(1.0);
        options.invoke_type_background("#F7D9E3".into());
    }
    screen.size(1040.0, 900.0, 1.0);
    window.set_question(Question::Forget);
    screen.picture("dialog-delete-record");
    window.set_question(Question::None);
    window.set_page(Page::Apps);
    window.set_search("zzz".into());
    window.invoke_searched("zzz".into());
    screen.picture("apps-none-found");
    window.set_search("".into());
    let first = |order| {
        window.set_apps_order(order);
        window.invoke_searched("".into());
        let names: Vec<_> = window.get_apps().iter().map(|a| a.name).collect();
        names
    };
    let (size, work, name) = (first(0), first(1), first(2));
    assert_eq!(size.len(), work.len());
    assert!(name.is_sorted_by_key(|n| n.to_lowercase()));
    assert_ne!(size, name);
    first(0);
    window.hide().expect("hidden");

    let gallery = Gallery::new().expect("gallery");
    let screen = Screen::newest();
    charts::connect(&gallery, &sample_history());
    gallery.set_everything(true);
    gallery.show().expect("shown");
    screen.size(960.0, 1000.0, 1.0);
    screen.settle();
    let height = gallery.get_full_height();
    assert!(height > 1000.0, "the gallery is only {height} high");
    screen.size(960.0, height, 1.0);
    for (theme, word) in [(Theme::Paper, "paper"), (Theme::Ink, "ink")] {
        themes(&gallery.global::<Tokens>(), theme);
        screen.picture(&format!("gallery-{word}"));
    }
}

/// Pointing, dragging, zooming and pausing, all through real mouse and key events.
fn chart_controls(window: &Main, screen: &Screen) {
    let charts = window.global::<Charts>();
    screen.size(1040.0, 900.0, 1.0);
    window.set_page(Page::Processor);
    screen.picture("chart-still");
    screen.point(600.0, 700.0);
    assert_eq!(
        window.global::<Live>().get_busiest().row_count(),
        6,
        "the list above keeps its height, so the graph stays where it is"
    );
    assert!(charts.get_pointer() > 0.3, "pointing is noticed");
    // Out at the top and in again at the same column.
    screen.point(600.0, 560.0);
    assert!(charts.get_pointer() < 0.0, "above the graph is not on it");
    screen.point(600.0, 700.0);
    assert!(
        charts.get_pointer() > 0.3,
        "coming back the same way counts"
    );
    screen.picture("chart-hover");

    let wheel = |delta_y| WindowEvent::PointerScrolled {
        position: LogicalPosition::new(600.0, 700.0),
        delta_x: 0.0,
        delta_y,
    };
    screen.0.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    screen.0.dispatch_event(wheel(60.0));
    screen.0.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    screen.settle();
    assert!(charts.get_span() < 119.0, "Ctrl and scroll zooms in");
    charts.invoke_show_span(120.0);
    charts.invoke_set_live(true);

    let button = PointerEventButton::Left;
    let at = |x| LogicalPosition::new(x, 700.0);
    screen.0.dispatch_event(WindowEvent::PointerPressed {
        position: at(600.0),
        button,
    });
    for x in [620.0, 660.0, 700.0] {
        screen
            .0
            .dispatch_event(WindowEvent::PointerMoved { position: at(x) });
    }
    screen.0.dispatch_event(WindowEvent::PointerReleased {
        position: at(700.0),
        button,
    });
    screen.settle();
    assert!(charts.get_ago() > 5.0, "dragging right goes back in time");
    assert!(!charts.get_live(), "the past holds still");
    screen.picture("chart-paused");

    // The chart has the keyboard now, because it was clicked.
    let ago = charts.get_ago();
    screen.key(Key::LeftArrow);
    assert!(charts.get_ago() > ago, "the left arrow goes further back");
    screen.key("0");
    assert!(charts.get_live() && charts.get_ago() == 0.0 && charts.get_span() == 120.0);
    screen.key("+");
    assert_eq!(charts.get_span(), 60.0);
    screen.key("-");
    screen.key(" ");
    assert!(!charts.get_live(), "Space pauses");
    screen.key(" ");
    assert!(charts.get_live());

    // Shift and a drag marks a part, measures it, and moves nothing.
    screen.0.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    screen.point(500.0, 700.0);
    screen.0.dispatch_event(WindowEvent::PointerPressed {
        position: at(500.0),
        button,
    });
    screen.settle();
    for x in [560.0, 640.0] {
        screen
            .0
            .dispatch_event(WindowEvent::PointerMoved { position: at(x) });
    }
    screen.0.dispatch_event(WindowEvent::PointerReleased {
        position: at(640.0),
        button,
    });
    screen.0.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });
    screen.settle();
    assert!(!charts.get_live(), "it holds still");
    assert_eq!(charts.get_ago(), 0.0, "and did not move");
    screen.picture("chart-marked");
    charts.invoke_set_live(true);
    screen.settle();
    let whole = charts.invoke_stats(Series::Processor, 0, 120.0, 0.0);
    let part = charts.invoke_measure(Series::Processor, 0, 0.5, 0.25, 120.0, 0.0);
    assert_eq!(part.length, "30 seconds");
    assert_ne!((&part.low, &part.high), (&whole.low, &whole.high));

    screen.point(5.0, 5.0);
    assert!(charts.get_pointer() < 0.0, "leaving clears the pointer");
}

/// The receipt adds up, its lines open the right page, and technical mode adds exact numbers to every page.
fn receipt(app: &Controller, window: &Main, screen: &Screen) {
    window.set_page(Page::Memory);
    screen.settle();
    let live = window.global::<Live>();
    let rows = || live.get_receipt().iter().collect::<Vec<_>>();
    let heads: f32 = rows().iter().filter(|l| l.head).map(|l| l.share).sum();
    assert!((heads - 1.0).abs() < 0.001, "three groups are all of it");
    screen.picture("memory-simple");
    // The first line below its head is the largest app. Pointing at it marks its part of the bar.
    let first = rows()[1].clone();
    assert!(first.bar == 1.0 && first.open == 1, "{first:?}");
    assert_eq!(live.invoke_line_at(first.share / 2.0), 1);
    assert_eq!(
        live.invoke_line_at(0.999),
        rows().len() as i32 - 1,
        "the empty end is free"
    );
    screen.point(300.0, 312.0);
    screen.picture("memory-bar-hover");
    screen.point(400.0, 782.0);
    screen.picture("memory-hover");
    screen.click(400.0, 782.0);
    assert_eq!(window.get_page(), Page::OneApp, "a line opens its app");
    let page = window.global::<OneApp>();
    assert_eq!(page.get_name(), first.key);
    window.invoke_choose_advanced(true);
    screen.size(1040.0, 2400.0, 1.0);
    app.show_readings(window, fake(60, false));
    let parts: Vec<_> = rows().into_iter().filter(|l| !l.head).collect();
    let all: f32 = parts.iter().map(|l| l.share).sum();
    assert!((all - 1.0).abs() < 0.001, "{parts:?}");
    for pair in parts.windows(2) {
        let ends = pair[0].start + pair[0].share;
        assert!((ends - pair[1].start).abs() < 0.001, "{pair:?}");
    }
    assert!(
        parts
            .iter()
            .any(|l| l.name == "Squeezed memory of your apps")
    );
    for (page, name, least) in [
        (Page::Memory, "memory", 10),
        (Page::Processor, "processor", 21),
        (Page::Storage, "storage", 5),
        (Page::Battery, "battery", 2),
        (Page::Network, "network", 2),
    ] {
        window.set_page(page);
        screen.settle();
        for step in 60..63 {
            app.show_readings(window, fake(step, false));
        }
        screen.settle();
        assert!(live.get_readings().row_count() >= least, "{name}");
        screen.picture(&format!("{name}-technical"));
    }
    screen.size(1040.0, 900.0, 1.0);
    window.invoke_choose_advanced(false);
}

/// The buttons send the right order, and the lists show what comes back.
fn calm_and_undo(app: &Controller, window: &Main, screen: &Screen) {
    let (asks, heard) = std::sync::mpsc::channel();
    app.listen(asks);
    let orders = || -> Vec<Order> {
        let order = |ask| match ask {
            Ask::Order(Order::Rules(_))
            | Ask::Wish(_)
            | Ask::Front(..)
            | Ask::Troubles(..)
            | Ask::End => None,
            Ask::Order(order) => Some(order),
        };
        heard.try_iter().filter_map(order).collect()
    };
    window.set_page(Page::Apps);
    screen.settle();
    // The first button in the list.
    screen.click(931.0, 256.0);
    assert_eq!(orders(), [Order::Pause("sample browser".into())]);
    let mut readings = fake(60, false);
    readings.changes = Some(made_up_history());
    app.show_readings(window, readings);
    let first = window.get_apps().row_data(0).expect("an app");
    assert!(first.calm);
    screen.settle();
    screen.click(931.0, 256.0);
    assert_eq!(orders(), [Order::Wake("sample browser".into())]);
    let changes = window.global::<Changes>();
    assert!(changes.get_any_active());
    changes.invoke_undo_all();
    assert_eq!(orders(), [Order::UndoAll]);
    // Everything that was learned goes, and the settings stay.
    let look = settings::load().look;
    window.global::<Options>().invoke_delete_all();
    assert!(orders().contains(&Order::ForgetLearned));
    assert_eq!(settings::load().look, look);
    // One yes under "Free memory", and browsers may sleep.
    assert!(!settings::load().rules().sleep);
    window.global::<Tools>().invoke_let_sleep();
    assert!(settings::load().rules().sleep);
    app.stop_listening();
}

fn sample_items() -> Vec<startup::Item> {
    let item = |place, name: &str, maker: &str, on, missing| startup::Item {
        place,
        key: name.into(),
        app: name.to_lowercase(),
        name: name.into(),
        maker: maker.into(),
        on,
        missing,
    };
    use startup::Place::{Everyone, Folder, LockedTask, Mine, Store, Task};
    vec![
        item(Mine, "Sample music", "Sample company", true, false),
        item(Store, "Sample chat", "", true, false),
        item(Everyone, "Sample security", "Sample maker", true, false),
        item(Mine, "Sample game store", "Sample games", false, true),
        item(Folder, "Sample notes", "", false, false),
        item(Task, "Sample updater", "Sample company", false, false),
        item(LockedTask, "Sample sound helper", "", true, false),
    ]
}

fn sample_hidden() -> headroom_win::Hidden {
    use headroom_core::hidden::{Folders, Found, Spot};
    let found = |spot, name: &str, line: &str, maker: &str| Found {
        spot,
        id: name.into(),
        name: name.into(),
        line: line.into(),
        file: line.into(),
        maker: maker.into(),
        proven: Some(true),
        missing: false,
        own: None,
        on: true,
    };
    let sample = r"C:\Program Files\Sample\sample.exe";
    let mut list = vec![
        Found {
            own: Some("Environment|UserInitMprLogonScript".into()),
            ..found(
                Spot::Script,
                "Sample helper",
                r"C:\Users\sample\AppData\Local\Temp\helper.exe",
                "",
            )
        },
        found(Spot::Instead, "taskmgr.exe", sample, "Sample company"),
        Found {
            missing: true,
            ..found(
                Spot::Service,
                "Sample old printer",
                r"C:\old\printer.exe",
                "",
            )
        },
        found(
            Spot::Service,
            "Print",
            r"C:\Windows\System32\spoolsv.exe",
            "Microsoft Corporation",
        ),
    ];
    for name in ["Sample sound", "Sample keys", "Sample light"] {
        list.push(found(Spot::Driver, name, sample, "Sample laptops"));
    }
    headroom_win::Hidden {
        list,
        blind: vec![Spot::Event],
        folders: Folders {
            windows: r"c:\windows".into(),
            temporary: r"c:\users\sample\appdata\local\temp".into(),
            downloads: r"c:\users\sample\downloads".into(),
        },
    }
}

/// The places that Task Manager does not show: looked at when asked, odd ones first, and only own entries have a switch.
fn hidden_places(app: &Controller, window: &Main, screen: &Screen) {
    let startup = window.global::<Startup>();
    assert_eq!(startup.get_hidden_note(), "");
    startup.invoke_look_deeper();
    assert!(startup.get_looking());
    assert_eq!(app.jobs(), [Job::Hidden(true)]);
    let news = |hidden| News2 {
        hidden: Some(hidden),
        lines: sample_lines(),
        ..News2::default()
    };
    app.show_task(window, news(sample_hidden()));
    assert!(!startup.get_looking());
    let rows: Vec<HiddenRow> = startup.get_hidden().iter().collect();
    let told: Vec<(&str, &str)> = { rows.iter() }
        .map(|r| (r.name.as_str(), r.word.as_str()))
        .collect();
    assert_eq!(
        told,
        [
            ("Sample helper", "Unusual"),
            ("taskmgr.exe", "Worth a look"),
            ("Sample old printer", "Left over"),
        ]
    );
    let can: Vec<(bool, bool)> = rows.iter().map(|r| (r.can_show, r.can_turn)).collect();
    assert_eq!(can, [(true, true), (true, false), (false, false)]);
    let heap = startup.get_heaps().row_data(0).expect("the drivers");
    assert_eq!((heap.name.as_str(), heap.count.as_str()), ("Drivers", "3"));
    screen.size(1040.0, 2600.0, 1.0);
    for (theme, word) in [(Theme::Ink, "ink"), (Theme::Paper, "paper")] {
        themes(&window.global::<Tokens>(), theme);
        screen.picture(&format!("startup-hidden-{word}"));
    }
    screen.size(740.0, 2600.0, 1.0);
    screen.picture("startup-hidden-narrow");
    // A row without a switch does nothing, whatever asks for it.
    startup.invoke_turn_hidden(1);
    startup.invoke_turn_hidden(99);
    assert!(app.jobs().is_empty());
    startup.invoke_turn_hidden(0);
    let jobs = app.jobs();
    let [Job::Turn(item, false)] = jobs.as_slice() else {
        panic!("one switch: {jobs:?}");
    };
    assert_eq!(item.place, startup::Place::Hidden);
    assert_eq!(item.key, "Environment|UserInitMprLogonScript");
    // Switched off it stays in sight, so that it can come back.
    let mut after = sample_hidden();
    after.list[0].on = false;
    app.show_task(window, news(after));
    let hidden = startup.get_hidden();
    let row = { hidden.iter() }
        .find(|r| r.name == "Sample helper")
        .expect("still there");
    assert_eq!((row.on, row.word.as_str()), (false, "Switched off"));
    screen.size(1040.0, 700.0, 1.0);
}

/// Something in a place that hardly any program uses is told once. An ordinary new service is not worth a message.
fn a_hidden_newcomer_is_noticed() {
    use headroom_core::hidden::Spot;
    let window = Main::new().expect("window");
    let app = Controller::new(&window, toured());
    let show = |hidden: &headroom_win::Hidden| {
        app.show_task(
            &window,
            News2 {
                hidden: Some(hidden.clone()),
                ..Default::default()
            },
        );
    };
    let sent = || {
        let mut any = false;
        app.send_notice(&window, |_, _| {
            any = true;
            false
        });
        any
    };
    let all = sample_hidden();
    let mut few = all.clone();
    few.list.retain(|f| f.spot == Spot::Driver);
    show(&few);
    assert!(!sent(), "the first look only learns");
    let mut service = few.clone();
    let mut one = few.list[0].clone();
    (one.spot, one.id) = (Spot::Service, "Sample new service".into());
    service.list.push(one);
    show(&service);
    assert!(!sent(), "an ordinary service came");
    show(&all);
    assert!(sent(), "something unusual came");
    // The person looks at the page. After that it is known.
    window.show().expect("shown");
    window.set_page(Page::Startup);
    let screen = Screen::newest();
    screen.size(960.0, 640.0, 1.0);
    screen.settle();
    show(&all);
    window.hide().expect("hidden");
    show(&all);
    assert!(!sent(), "seen");
    // Removed, and after a restart it is there again.
    show(&few);
    assert!(!sent());
    show(&all);
    assert!(sent(), "it came back");
}

fn sample_lines() -> Vec<Line> {
    let line = |kind, batch, minutes: u64, name: &str, what: &str, word, active| Line {
        kind,
        batch,
        at: crate::keeper::now() - minutes * 60,
        name: name.into(),
        what: what.into(),
        word,
        note: String::new(),
        active,
        good: true,
    };
    vec![
        line(
            Task::Startup,
            4,
            2,
            "Sample music",
            "Does not start with Windows any more",
            "In effect",
            true,
        ),
        line(
            Task::Files,
            9,
            30,
            "Old temporary files",
            "Moved 12 files, 34 MB",
            "Kept for now",
            true,
        ),
    ]
}

/// Jobs are only written down in tests, so nothing on this laptop is touched.
fn files_and_startup(app: &Controller, window: &Main, screen: &Screen) {
    let _ = app.jobs();
    let clean = window.global::<Clean>();
    window.set_page(Page::Clean);
    screen.settle();
    clean.invoke_look();
    assert_eq!(clean.get_phase(), CleanPhase::Looking);
    assert_eq!(app.jobs(), [Job::Look]);
    screen.picture("clean-looking");
    clean.invoke_move();
    assert!(app.jobs().is_empty(), "nothing was found, so nothing moves");
    app.show_task(
        window,
        News2 {
            found: Some((vec![], vec![Skip::New, Skip::Busy, Skip::Kind])),
            held: (12, 34 << 20),
            lines: sample_lines(),
            ..Default::default()
        },
    );
    assert_eq!(clean.get_phase(), CleanPhase::Found);
    assert!(clean.get_title().starts_with("Nothing to move"));
    screen.picture("clean-nothing");
    window.set_question(Question::Destroy);
    screen.picture("clean-delete-question");
    // Enter picks the safe answer.
    screen.key(Key::Return);
    assert_eq!(window.get_question(), Question::None);
    assert!(app.jobs().is_empty(), "Enter deletes nothing");
    let rows = (1..=40).map(|i| FileRow {
        name: format!("sample part {i}.tmp").into(),
        place:
            r"C:\Users\sample\AppData\Local\Temp\a folder with a very long name that does not fit"
                .into(),
        size: format!("{} KB", 900 - i).into(),
    });
    clean.set_rows(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
    clean.set_title("40 files, 34 MB. Nothing has moved yet.".into());
    for (theme, word) in [(Theme::Paper, "paper"), (Theme::Ink, "ink")] {
        themes(&window.global::<Tokens>(), theme);
        screen.picture(&format!("clean-found-{word}"));
    }

    window.set_page(Page::Startup);
    screen.settle();
    assert_eq!(app.jobs(), [Job::List]);
    let items = sample_items();
    app.show_task(
        window,
        News2 {
            items: Some(items.clone()),
            signin: Some(headroom_core::signin::Told {
                starts: [128.0, 141.0, 119.0, 133.0, 74.0, 68.0, 80.0]
                    .iter()
                    .enumerate()
                    .map(|(i, s)| (crate::keeper::now() - 86_400 * (6 - i as u64) - 3_600, *s))
                    .collect(),
                change: "Since Sample notes was switched off the laptop is quiet 59 s sooner: usually after 1 min 14 s, and after 2 min 13 s before the change (4 starts before, 3 after).".into(),
            }),
            teams: Some(vec![
                headroom_core::services::Team {
                    name: "Sample laptops".into(),
                    detail: "Touchpad, Keys for light and sound".into(),
                    memory: 61 << 20,
                },
                headroom_core::services::Team {
                    name: "Sample remote help".into(),
                    detail: "The file does not say who made it.".into(),
                    memory: 27 << 20,
                },
            ]),
            lines: sample_lines(),
            ..Default::default()
        },
    );
    let startup = window.global::<Startup>();
    assert_eq!(startup.get_note(), "4 of 7 start with Windows.");
    let can: Vec<bool> = startup.get_rows().iter().map(|r| r.can).collect();
    assert_eq!(can, [true, false, false, true, true, true, false]);
    for (theme, word) in [(Theme::Ink, "ink"), (Theme::Paper, "paper")] {
        themes(&window.global::<Tokens>(), theme);
        screen.picture(&format!("startup-list-{word}"));
    }
    startup.invoke_turn(0);
    assert_eq!(app.jobs(), [Job::Turn(items[0].clone(), false)]);
    // Starting later means that Windows does not start it, and Headroom has to be there to do it.
    let options = window.global::<Options>();
    options.set_starts(false);
    startup.invoke_later(0);
    assert!(
        app.jobs().is_empty(),
        "Headroom does not start with Windows"
    );
    options.set_starts(true);
    startup.invoke_later(0);
    assert_eq!(app.jobs(), [Job::Turn(items[0].clone(), false)]);
    assert_eq!(settings::load().delayed, [items[0].key.clone()]);
    let mut waiting = items.clone();
    waiting[0].on = false;
    let news = |items: &[startup::Item]| News2 {
        items: Some(items.to_vec()),
        ..News2::default()
    };
    app.show_task(window, news(&waiting));
    let row = startup.get_rows().row_data(0).expect("a row");
    assert!(row.later && !row.on);
    screen.picture("startup-later");
    options.invoke_choose_starts(false);
    assert_eq!(
        app.jobs(),
        [Job::Turn(waiting[0].clone(), true)],
        "nobody would open it later, so Windows does it again"
    );
    assert!(settings::load().delayed.is_empty());
    options.set_starts(true);
    app.show_task(window, news(&items));
    // Windows lists it last now. On screen it stays where it was switched.
    let mut after = items.clone();
    let mut first = after.remove(0);
    first.on = false;
    after.push(first);
    app.show_task(
        window,
        News2 {
            items: Some(after),
            lines: sample_lines(),
            ..Default::default()
        },
    );
    let first = startup.get_rows().row_data(0).expect("a row");
    assert_eq!((first.name.as_str(), first.on), ("Sample music", false));
    hidden_places(app, window, screen);

    window.set_page(Page::History);
    screen.picture("history-all-kinds");
    let changes = window.global::<Changes>();
    let rows: Vec<_> = changes.get_rows().iter().filter(|r| r.active).collect();
    assert!(changes.get_any_active());
    for row in rows.iter().filter(|r| r.kind > 0) {
        changes.invoke_undo(row.kind, row.batch);
    }
    assert_eq!(app.jobs(), [Job::UndoSwitch(4), Job::PutBack(Some(9))]);
    changes.invoke_undo_all();
    assert_eq!(app.jobs(), [Job::UndoAll]);
}

/// The sidebar has one button that says what it does, at every window size.
fn sidebar(window: &Main, screen: &Screen) {
    screen.size(1040.0, 900.0, 1.0);
    window.set_page(Page::Home);
    screen.settle();
    screen.picture("sidebar-open");
    // Open, the button stands at the end of the row with the name. Closed, it is all that is left, in the corner.
    let button = (24.0, 28.0);
    screen.click(188.0, 28.0);
    assert!(window.get_closed_chosen(), "the button closes it");
    let wait = |ms| {
        std::thread::sleep(Duration::from_millis(ms));
        screen.settle();
    };
    wait(400);
    screen.picture("sidebar-closed");
    // It does not come back under the pointer that closed it. After a moment away it shows itself, only for as long
    // as the pointer is on it.
    screen.point(600.0, 400.0);
    screen.point(button.0, button.1);
    screen.settle();
    wait(400);
    wait(200);
    screen.picture("sidebar-peek");
    screen.point(60.0, 300.0);
    wait(700);
    screen.click(60.0, 114.0);
    assert_eq!(
        window.get_page(),
        Page::Apps,
        "a page can be chosen from it"
    );
    assert!(
        window.get_closed_chosen(),
        "looking at it does not open it for good"
    );
    window.set_page(Page::Home);
    screen.click(button.0, button.1);
    assert!(!window.get_closed_chosen(), "a click opens it again");
    // In a small window it opens over the page, and a choice closes it.
    screen.size(720.0, 520.0, 1.0);
    screen.settle();
    screen.picture("sidebar-small");
    screen.click(button.0, button.1);
    screen.picture("sidebar-small-open");
    screen.click(60.0, 114.0);
    assert_ne!(window.get_page(), Page::Home, "a page was chosen");
    screen.picture("sidebar-small-chosen");
    assert!(
        !window.get_closed_chosen(),
        "the choice for large windows stays"
    );
    window.set_page(Page::Home);
    screen.size(1040.0, 900.0, 1.0);
}

/// What a page shows beyond its first look: the way to the internet, the list for a new laptop, the board of live
/// readings, and the card at the pointer.
fn living_pages(app: &Controller, window: &Main, screen: &Screen) {
    use crate::kit::News as Kit;
    screen.size(1040.0, 1700.0, 1.0);
    // The way to the internet, who talks to whom, and names only after asking.
    window.set_page(Page::Network);
    screen.settle();
    for seen in crate::network::example() {
        app.show_kit(window, Kit::Net(Box::new(seen)));
    }
    let net = window.global::<crate::ui::Net>();
    assert!(net.get_calls().row_count() > 10 && net.get_apps().row_count() > 1);
    screen.picture("network-live");
    net.invoke_measure();
    assert_eq!(net.get_spots().row_count(), 1, "one place is measured");
    assert!(
        !net.get_can_measure(),
        "the next place needs its own readings"
    );
    for mut seen in crate::network::example() {
        if let Some((Some(wifi), ..)) = &mut seen.slow {
            wifi.strength = Some(-78.0);
        }
        app.show_kit(window, Kit::Net(Box::new(seen)));
    }
    net.invoke_measure();
    assert_eq!(net.get_spots().row_count(), 2);
    screen.picture("network-spots");
    net.invoke_forget_spots();
    screen.size(740.0, 1700.0, 1.0);
    screen.picture("network-live-narrow");
    screen.size(1040.0, 1700.0, 1.0);

    // The list for a new or a messy laptop.
    window.set_page(Page::Begin);
    screen.settle();
    app.begin_known(window, crate::begin::example());
    let begin = window.global::<crate::ui::Begin>();
    let rows = || begin.get_rows().iter().collect::<Vec<_>>();
    let at = |title: &str| rows().iter().position(|r| r.title == title).expect("step");
    assert_eq!(rows()[at("Free space")].word, "Worth a look");
    screen.picture("begin");
    let backup = at("A second copy of your files");
    let before = begin.get_share();
    begin.invoke_tick(backup as i32);
    assert!(rows()[backup].ticked && begin.get_share() > before);
    begin.invoke_tick(backup as i32);
    assert!(!rows()[backup].ticked, "a tick can be taken back");
    begin.invoke_go(at("Automatic help") as i32);
    assert_eq!(window.get_page(), Page::Watchdog, "a button leads there");
    window.set_page(Page::Begin);
    screen.size(740.0, 1900.0, 1.0);
    screen.picture("begin-narrow");
    screen.size(1040.0, 1700.0, 1.0);

    // Keys, touchpad and clicks, each marked when it answers.
    window.set_page(Page::Hands);
    screen.settle();
    let hands = window.global::<crate::ui::Hands>();
    for key in ["q", "w", "e", "r", "7", "ä"] {
        hands.invoke_key(key.into());
    }
    hands.invoke_over(0.0, 0.2);
    hands.invoke_over(0.7, 0.2);
    hands.invoke_over(0.7, 0.6);
    hands.invoke_click(true);
    assert!(hands.get_keys_text().starts_with("5 of "));
    assert_eq!(hands.get_others(), "Ä");
    assert!(hands.get_left() && !hands.get_right());
    screen.picture("hands-half");
    hands.invoke_keys_again();
    hands.invoke_pad_again();
    assert!(!hands.get_left() && hands.get_others().is_empty());

    // A report to the maker: too short, on its way, not arrived, arrived.
    window.set_page(Page::Battery);
    screen.settle();
    window
        .global::<crate::ui::Report>()
        .invoke_begin(1, "I asked: why is it slow?".into());
    assert_eq!(window.get_page(), Page::Report);
    screen.settle();
    let report = window.global::<crate::ui::Report>();
    assert!(
        report.get_along().contains("battery"),
        "{}",
        report.get_along()
    );
    screen.picture("report-written");
    report.set_text("??".into());
    report.invoke_send();
    assert!(report.get_phase() == crate::ui::ReportPhase::Writing && !report.get_note().is_empty());
    report.set_text("The answer was about the battery".into());
    report.invoke_send();
    assert!(report.get_phase() == crate::ui::ReportPhase::Sending);
    app.reported(window, false);
    assert_eq!(
        report.get_text(),
        "The answer was about the battery",
        "nothing is lost"
    );
    screen.settle();
    screen.picture("report-failed");
    app.reported(window, true);
    assert!(report.get_text().is_empty());
    screen.settle();
    screen.picture("report-sent");
    // A newer Headroom, as Home shows it.
    window.set_page(Page::Home);
    screen.settle();
    report.set_newer("9.9.9".into());
    report.set_newer_words("Better answers in the ask box".into());
    screen.settle();
    screen.picture("home-newer");
    report.set_newer("".into());

    // Every live reading on one board.
    window.set_page(Page::Deeper);
    screen.settle();
    feed(app, window, 200..203, false);
    let readings = window.global::<Live>().get_readings();
    assert!(readings.row_count() > 25, "{}", readings.row_count());
    let heads = readings.iter().filter(|r| !r.group.is_empty()).count();
    assert_eq!(heads, 5, "each part begins once");
    assert!(readings.iter().any(|r| r.name == "Graphics chip, heat"));
    assert!(!readings.iter().any(|r| r.name.starts_with("Core ")));
    screen.point(330.0, 300.0);
    screen.picture("deeper-board");
    screen.point(980.0, 420.0);
    screen.picture("deeper-board-right");
    screen.point(5.0, 5.0);

    // The card at the pointer on a chart, on a processor part and on a number of Home.
    window.set_page(Page::Processor);
    feed(app, window, 203..206, false);
    screen.point(700.0, 700.0);
    screen.picture("processor-hover");
    screen.click(429.0, 515.0);
    screen.point(880.0, 700.0);
    screen.picture("processor-speed");
    screen.click(550.0, 515.0);
    screen.point(5.0, 5.0);
    screen.picture("processor-power");
    screen.click(284.0, 515.0);
    screen.point(5.0, 5.0);
    window.set_page(Page::Home);
    screen.size(1040.0, 1000.0, 1.0);
    feed(app, window, 206..208, false);
    screen.point(300.0, 420.0);
    screen.picture("home-tile-hover");
    screen.point(5.0, 5.0);

    // What each app gave back, with where it went a minute later.
    let row = |name: &str, detail: &str, size: &str, share| crate::ui::SizeRow {
        name: name.into(),
        detail: detail.into(),
        size: size.into(),
        share,
    };
    app.show_kit(
        window,
        Kit::Gave(vec![
            row(
                "sample browser",
                "A minute later it still did without it.",
                "410 MB",
                1.0,
            ),
            row(
                "sample chat",
                "Took 60 MB of it back in a minute.",
                "122 MB",
                0.3,
            ),
        ]),
    );
    app.show_kit(
        window,
        Kit::Freed(
            "0.5 GB came free, and after a minute 0.4 GB still was.".into(),
            true,
        ),
    );
    // The same on Home: the part that came free is green.
    window.set_page(Page::Home);
    screen.size(960.0, 1000.0, 1.0);
    let mut before = fake(210, false);
    if let Some(memory) = before.memory.as_mut() {
        memory.used = memory.total / 10 * 8;
    }
    app.show_readings(window, before);
    screen.settle();
    screen.click(540.0, 272.0);
    assert!(
        window.global::<Tools>().get_freeing(),
        "the large button works"
    );
    app.show_kit(
        window,
        Kit::Freed(
            "1.6 GB came free, and after a minute 1.5 GB still was.".into(),
            true,
        ),
    );
    feed(app, window, 210..212, false);
    screen.picture("home-freed");
    // Whoever shares is asked once whether it feels faster.
    app.change(window, |s| s.sharing = true);
    let tools = window.global::<Tools>();
    app.show_kit(window, Kit::Freed("1.6 GB came free.".into(), false));
    assert_eq!(tools.get_felt(), 1);
    screen.settle();
    screen.picture("home-felt");
    tools.invoke_feels_faster(true);
    app.show_kit(window, Kit::Freed("1.6 GB came free.".into(), false));
    assert_eq!(tools.get_felt(), 2, "asked once");
    app.show_kit(
        window,
        Kit::Freed(
            "1.6 GB came free, and after a minute 1.5 GB still was.".into(),
            true,
        ),
    );
    app.change(window, |s| s.sharing = false);
    // An app that does not run cannot be closed, and nobody is asked.
    window
        .global::<OneApp>()
        .invoke_ask_close("sample browser".into());
    assert_eq!(window.get_question(), Question::None);
    assert!(window.get_toast().contains("cannot be closed"));
    window.invoke_dismiss_toast();
    window.set_page(Page::Memory);
    screen.size(1040.0, 1700.0, 1.0);
    screen.picture("memory-gave");
    // Who keeps the drives busy.
    window.set_page(Page::Storage);
    let live = window.global::<Live>();
    live.set_writers_known(true);
    let row = |name: &str, size: &str, bar| crate::ui::LineRow {
        name: name.into(),
        key: name.into(),
        size: size.into(),
        bar,
        open: 1,
        ..Default::default()
    };
    live.set_writers(crate::kit::model(vec![
        row("Sample Backup", "42.0 MB/s", 1.0),
        row("Windows antivirus", "3.1 MB/s", 0.07),
    ]));
    screen.picture("storage-writers");
    // Who used up the battery, in minutes. With the charger in the same list is in watts.
    let told = |plugged| headroom_core::energy::Told {
        plugged,
        seconds: 5_400.0,
        chip: 6.1,
        idle: 2.2,
        drain: (!plugged).then_some(11.4),
        apps: vec![
            ("sample game".into(), 2.4),
            ("sample browser".into(), 1.1),
            ("msmpeng".into(), 0.1),
        ],
    };
    window.set_page(Page::Battery);
    for (plugged, first) in [(true, "2.4 W"), (false, "19 min")] {
        let mut readings = fake(141, false);
        readings.energy = Some(told(plugged));
        app.show_readings(window, readings);
        let row = live.get_power_users().row_data(0).expect("a line");
        assert_eq!(
            (row.name.as_str(), row.size.as_str()),
            ("Sample game", first)
        );
        assert!(live.get_power_note().contains("1 h 30 min"));
    }
    screen.size(1040.0, 1500.0, 1.0);
    screen.picture("battery-power");
    // Installers in Downloads, each with its own button.
    window.set_page(Page::Clean);
    let one = |name: &str, days: u64, size| headroom_win::Installer {
        path: format!(r"C:\Sample\{name}").into(),
        size,
        at: crate::keeper::now() - days * 86_400,
    };
    let list = vec![
        one("sample game setup.exe", 200, 1_900_000_000),
        one("sample-chat-installer.msi", 34, 96_000_000),
    ];
    app.show_kit(window, Kit::Installers(list.clone()));
    let clean = window.global::<Clean>();
    assert!(clean.get_installers_text().starts_with("2 installers"));
    screen.size(1040.0, 900.0, 1.0);
    screen.picture("clean-installers");
    app.show_kit(window, Kit::Binned(list[0].clone(), Ok(())));
    assert_eq!(clean.get_installers().row_count(), 1);
    app.show_kit(
        window,
        Kit::Binned(list[1].clone(), Err("It has changed".into())),
    );
    assert_eq!(
        clean.get_installers().row_count(),
        1,
        "what stays is still listed"
    );
    window.invoke_dismiss_toast();
    window.set_page(Page::Home);
}

/// Made-up answers for the pages that ask Windows, so nothing on this laptop is read or changed.
fn tool_pages(app: &Controller, window: &Main, screen: &Screen) {
    use crate::kit::News as Kit;
    use headroom_core::{commands::Facts, programs};
    let tools = window.global::<Tools>();
    window.set_page(Page::Fix);
    screen.settle();
    app.show_kit(
        window,
        Kit::Facts(Box::new(Facts {
            connected: Some(true),
            names_work: Some(false),
            sound: Some(true),
            broken_devices: Some(0),
            ..Default::default()
        })),
    );
    assert!(
        tools.get_checked().contains("2 tools may help"),
        "{}",
        tools.get_checked()
    );
    let first = tools.get_commands().row_data(0).expect("a tool");
    assert!(
        first.needed && first.heading == "May help now",
        "what helps comes first"
    );
    screen.picture("tools-checked");
    tools.set_search("sound".into());
    tools.invoke_searched("sound".into());
    assert!(tools.get_commands().row_count() < 6);
    screen.picture("tools-search");
    tools.set_search("network details".into());
    tools.invoke_searched("network details".into());
    let index = tools.get_commands().row_data(0).expect("found").index;
    tools.invoke_run(index);
    assert_eq!(tools.get_running(), index);
    screen.picture("tools-running");
    app.show_kit(
        window,
        Kit::Ran {
            index: index as usize,
            worked: true,
            text: "Sample answer of Windows\r\n   Address: 192.0.2.1\r\n".into(),
        },
    );
    assert_eq!((tools.get_running(), tools.get_answered()), (-1, index));
    screen.picture("tools-answer");
    tools.set_search("qqqq".into());
    tools.invoke_searched("qqqq".into());
    screen.picture("tools-none");
    tools.set_search("".into());
    tools.invoke_searched("".into());

    window.set_page(Page::Options);
    the_apps_that_came_with_windows(window, screen);
    let choices = window.global::<crate::ui::Choices>();
    screen.picture("options");
    assert!(choices.get_rows().row_count() >= 45);
    choices.set_search("printer".into());
    choices.invoke_searched("printer".into());
    assert_eq!(choices.get_rows().row_count(), 1);
    choices.set_search("qqqq".into());
    choices.invoke_searched("qqqq".into());
    screen.picture("options-none");
    choices.set_search("".into());
    choices.invoke_searched("".into());

    window.set_page(Page::Space);
    let place = |name: &str, gb: u64, inside: Vec<headroom_win::Place>| headroom_win::Place {
        name: name.into(),
        size: gb * GIB,
        files: 40 * gb,
        folder: !name.contains('.'),
        inside,
        ..Default::default()
    };
    let film = "a very long name of a film that somebody recorded on a holiday.mp4";
    let videos = vec![
        place("Holiday", 28, vec![place(film, 6, vec![])]),
        place("Lessons", 9, vec![]),
    ];
    let mut tree = place(
        "sample",
        79,
        vec![
            place("Videos", 41, videos),
            place("AppData", 18, vec![place("Local", 15, vec![])]),
            place("Downloads", 9, vec![]),
            place("Pictures", 6, vec![]),
            place("Documents", 3, vec![]),
            place("backup.zip", 1, vec![]),
        ],
    );
    tree.small = (31, GIB / 5);
    tools.set_roots(slint::ModelRc::new(slint::VecModel::from(
        ["My files", "C:", "D:"].map(Into::into).to_vec(),
    )));
    let root = PathBuf::from(r"C:\Users\sample");
    // While it looks, what was counted piles up: half of a drive of 160 GB.
    tools.set_looking(true);
    app.show_kit(window, Kit::Walked(184_213, 80 * GIB, Some(160 * GIB)));
    assert_eq!(
        (tools.get_pile(), tools.get_counted().as_str()),
        (80, "80.0 GB")
    );
    assert_eq!(tools.get_pile_note(), "Each block is 1.0 GB.");
    screen.picture("space-looking");
    app.show_kit(
        window,
        Kit::Space(Box::new(headroom_win::Space {
            tree,
            large: vec![(root.join("Videos").join(film), 6 * GIB)],
            root,
            caches: vec![(
                "Sample browser",
                "In the browser press Ctrl+Shift+Delete.",
                "x".into(),
                GIB,
            )],
        })),
    );
    assert_eq!(tools.get_boxes().row_count(), 7, "six and everything else");
    screen.picture("space-found");
    screen.size(1040.0, 1700.0, 1.0);
    screen.picture("space-found-all");
    tools.invoke_open_box(0);
    tools.invoke_open_box(0);
    let way = || -> Vec<String> { tools.get_way().iter().map(String::from).collect() };
    assert_eq!(way(), ["My files", "Videos", "Holiday"]);
    screen.picture("space-inside");
    tools.invoke_open_box(0);
    assert_eq!(way().len(), 3, "a file is shown by Windows");
    tools.invoke_up_to(1);
    assert_eq!(way(), ["My files", "Videos"]);
    tools.invoke_open_box(99);
    tools.invoke_up_to(0);
    assert_eq!(tools.get_boxes().row_count(), 7);
    screen.size(1040.0, 900.0, 1.0);

    window.set_page(Page::Programs);
    let program = |name: &str, size| programs::Program {
        name: name.into(),
        maker: "Sample maker".into(),
        version: "4.2".into(),
        size,
        ..Default::default()
    };
    app.show_kit(
        window,
        Kit::Programs(vec![
            (
                program("Sample game", Some(9 * GIB)),
                Some(crate::keeper::now() - 200 * 86_400),
            ),
            (
                program("Sample notes", None),
                Some(crate::keeper::now() - 7200),
            ),
            (program("Sample driver", Some(GIB)), None),
        ]),
    );
    assert_eq!(tools.get_programs().row_count(), 3);
    tools.invoke_choose_programs(1);
    assert_eq!(tools.get_programs().row_count(), 1, "only the old one");
    screen.picture("programs-old");
    tools.invoke_choose_programs(0);
    let update = programs::Update {
        name: "Sample notes".into(),
        id: "Sample.Notes".into(),
        now: "4.2".into(),
        new: "4.3".into(),
    };
    app.show_kit(window, Kit::Updates(Ok(vec![update])));
    screen.picture("programs-found");
    tools.invoke_update(0);
    assert!(tools.get_updates().row_data(0).expect("a row").busy);
    app.show_kit(window, Kit::Updated("Sample.Notes".into(), true));
    assert_eq!(tools.get_updates().row_count(), 0);
    window.set_question(Question::Uninstall);
    screen.picture("programs-remove-question");
    screen.key(Key::Return);
    assert_eq!(window.get_question(), Question::None);
    assert!(
        !window.get_toast().contains("uninstaller"),
        "Enter removes nothing"
    );

    crashes(app, window, screen);

    develop(app, window, screen);

    window.set_page(Page::Laptop);
    let inside = headroom_core::deep::Inside {
        memory: 77 * GIB / 10,
        fitted: Some(8 * GIB),
        promised: Some(8 * GIB),
        speed_limit: Some(80),
        threads: Some((8, 8)),
        slow_drive: Some(false),
        free: Some((90 * GIB, 238 * GIB)),
        guards: Some(vec!["Sample guard".into()]),
        others: vec!["Sample cleaner".into()],
        uptime: 200_000,
        graphics: vec!["Sample graphics".into()],
        ..Default::default()
    };
    app.show_kit(window, Kit::Deep(Box::new(inside)));
    assert_eq!(tools.get_deep_title(), "3 of 10 things may slow it down");
    assert!(
        tools.get_deep().row_data(0).is_some_and(|d| d.trouble),
        "troubles come first"
    );
    app.show_kit(
        window,
        Kit::Laptop(vec![
            (
                "Laptop",
                "Sample laptop 15".into(),
                "Say this name when you ask for help.".into(),
            ),
            (
                "Memory",
                "8 GB in 2 parts".into(),
                "One part may be changed.".into(),
            ),
        ]),
    );
    app.show_kit(
        window,
        Kit::Cooled(programs::cooling(&[9.0; 60], &[88.0]), Some(false)),
    );
    screen.picture("laptop-found");

    window.set_page(Page::Memory);
    tools.invoke_free();
    assert!(tools.get_freeing());
    app.show_kit(window, Kit::Freed("Sample result".into(), true));
    assert!(!tools.get_freeing());
    screen.picture("memory-freed");
}

/// From the first list down to one fact and back, and the data of each app.
fn everything_can_be_opened() {
    use crate::kit::News as Kit;
    use headroom_core::explore::{Row, Value};
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, toured());
    let window = &window;
    window.show().expect("shown");
    screen.size(1040.0, 900.0, 1.0);
    themes(&window.global::<Tokens>(), Theme::Paper);
    let ui = window.global::<Deeper>();
    let told = |rows| {
        let stop = app.state().borrow().deeper.stop.clone();
        Kit::Told(Box::new(crate::deeper::Told {
            stop,
            rows: Some(rows),
            words: None,
            programs: [
                (7, "sample browser.exe".into()),
                (9, "sample music.exe".into()),
            ]
            .into(),
            refused: 0,
            done: true,
        }))
    };
    let row = |pid: f64, megabytes: f64, busy: f64| -> Row {
        vec![
            ("IDProcess".into(), Value::Number(pid)),
            (
                "WorkingSetPrivate".into(),
                Value::Number(megabytes * 1_048_576.0),
            ),
            ("PercentProcessorTime".into(), Value::Number(busy)),
            ("ThreadCount".into(), Value::Number(31.0)),
            ("SampleBufferBytes".into(), Value::Number(4096.0)),
        ]
    };
    for (id, answer) in [
        ("modules", "2 \u{d7} 4.0 GB"),
        ("board-memory", "32.0 GB at most"),
        ("memory-now", "1.2 GB free"),
        ("memory-apps", "sample browser (7), 610 MB"),
        ("processor", "1.20 GHz"),
        (
            "setup",
            "192.0.2.17, 2001:db8:1234:5678:9abc:def0:1234:5678, and a few more of them",
        ),
    ] {
        app.show_kit(window, Kit::Answer(id, answer.into()));
    }
    assert_eq!(ui.invoke_answer("modules".into(), 0), "2 \u{d7} 4.0 GB");
    window.set_page(Page::Memory);
    screen.size(1040.0, 1500.0, 1.0);
    screen.picture("memory-answers");
    window.set_page(Page::Deeper);
    app.show_deeper(window);
    screen.size(1040.0, 900.0, 1.0);
    screen.picture("deeper-answers");
    // A list of lists opens at once.
    ui.invoke_open("classes".into());
    let list: Row = [
        ("ListName", "Time zone"),
        ("Area", "Windows"),
        ("Class", "Win32_TimeZone"),
        ("Place", r"ROOT\cimv2"),
    ]
    .map(|(k, v)| (k.to_string(), Value::Text(v.into())))
    .into();
    app.show_kit(window, told(Ok(vec![list.clone(), list])));
    screen.settle();
    ui.invoke_pick(0);
    assert_eq!(ui.get_title(), "Time zone");
    ui.invoke_step(0);

    ui.invoke_open("memory-apps".into());
    assert!(window.get_page() == Page::Deeper);
    screen.settle();
    assert!(ui.get_note().starts_with("Asking"), "{}", ui.get_note());
    app.show_kit(
        window,
        told(Ok(vec![row(9.0, 90.0, 2.0), row(7.0, 610.0, 31.0)])),
    );
    screen.picture("deeper-list");
    assert!(ui.get_long() && ui.get_ranked());
    let first = ui.get_rows().row_data(0).expect("a line");
    assert_eq!(
        (first.name.as_str(), first.value.as_str()),
        ("sample browser (7)", "610 MB")
    );

    ui.invoke_pick(0);
    screen.settle();
    assert!(!ui.get_long());
    assert_eq!(ui.get_title(), "sample browser (7)");
    for step in 0..12 {
        app.show_kit(
            window,
            told(Ok(vec![row(7.0, 610.0 + f64::from(step * step), 31.0)])),
        );
    }
    let find = |name: &str| {
        let rows = ui.get_rows();
        rows.iter().position(|r| r.name == name).expect(name)
    };
    let at = find("Memory of its own");
    ui.invoke_pick(at as i32);
    let open = ui.get_rows().row_data(at).expect("a fact");
    assert!(open.more.contains("WorkingSetPrivate") && !open.spark.is_empty());
    assert_eq!(
        ui.get_rows()
            .row_data(find("Sample buffer bytes"))
            .expect("there")
            .value,
        "4 KB"
    );
    assert!(ui.invoke_as_text().contains("Threads: 31"));
    screen.picture("deeper-facts");
    app.show_kit(window, told(Ok(vec![row(9.0, 90.0, 2.0)])));
    assert!(ui.get_note().starts_with("It has ended"));

    ui.invoke_pick(find("Files it has loaded") as i32);
    app.show_kit(window, told(Err(headroom_win::explore::Closed::Admin)));
    screen.picture("deeper-closed");
    assert!(ui.get_note().contains("administrator"));
    assert_eq!(ui.get_steps().row_count(), 4);
    ui.invoke_step(1);
    screen.settle();
    assert!(ui.get_long(), "back at the list");
    ui.invoke_step(0);
    screen.settle();
    assert_eq!(ui.get_title(), "System details");
    ui.invoke_edited("temperature".into());
    screen.picture("deeper-search");
    assert!(ui.get_rows().row_count() < 8);
    ui.invoke_edited("".into());

    use headroom_core::battery::{Month, Past, Use};
    let month = |i: u32| Month {
        year: 2024 + i / 12,
        month: i % 12 + 1,
        full: 40_000 - u64::from(i) * 700,
        design: 41_000,
        cycles: i * 9,
    };
    let once = |day: u32, end: f64| Use {
        from: format!("2026-12-{day:02}T18:05:00"),
        minutes: 95.0,
        start: 0.98,
        end,
        watts: 11.5,
    };
    let past = Past {
        months: (0..26).map(month).collect(),
        hours: Some((2.1, 3.8)),
        uses: vec![once(23, 0.4), once(21, 0.7), once(9, 0.1)],
    };
    window.set_page(Page::Battery);
    app.show_kit(window, Kit::Battery(Box::new(past)));
    screen.size(1040.0, 2200.0, 1.0);
    screen.picture("battery-past");
    assert!(ui.get_battery_months().value.ends_with(" to 55%"));
    assert_eq!(ui.get_battery_facts().row_count(), 3);
    let mut readings = fake(70, false);
    if let Some(battery) = readings.snapshot.as_mut().and_then(|s| s.battery.as_mut()) {
        (battery.plugged, battery.percent, battery.rate) = (true, 40, Some(20_000));
    }
    window.invoke_wear_known(42_000, 23_000, 300);
    app.show_readings(window, readings);
    let facts = window.global::<Live>().get_battery_facts();
    let full = facts
        .iter()
        .find(|f| f.name == "Full at about")
        .expect("told");
    assert!(
        full.value.len() == 5 && full.meaning.starts_with("80% at about"),
        "{full:?}"
    );

    window.set_page(Page::Network);
    screen.settle();
    ui.invoke_choose_span(1);
    let used = headroom_win::DataUsed {
        apps: vec![
            ("Sample browser".into(), 8 << 30, 1 << 29),
            ("Sample music".into(), 1 << 30, 1 << 20),
        ],
        days: (1..8).map(|d| (d << 29, d << 24)).collect(),
    };
    app.show_kit(window, Kit::Data(30, None));
    app.show_kit(window, Kit::Data(7, Some(used)));
    screen.size(1040.0, 1900.0, 1.0);
    screen.picture("network-data");
    assert_eq!(ui.get_data_apps().row_count(), 2);
    screen.size(720.0, 900.0, 1.0);
    window.set_page(Page::Deeper);
    screen.picture("deeper-narrow");
}

/// Old temporary files are moved away once a week, only with automatic help on, and help is told once.
fn it_cleans_and_tells_by_itself() {
    let window = Main::new().expect("window");
    let new = Settings {
        last_clean: 0,
        ..toured()
    };
    let app = Controller::new(&window, new);
    app.show_readings(&window, fake(60, false));
    assert!(app.jobs().is_empty(), "nothing in the first week");
    assert!(settings::load().last_clean > 0, "the week has begun");
    let window = Main::new().expect("window");
    let app = Controller::new(
        &window,
        Settings {
            last_clean: 1,
            say_help: true,
            ..toured()
        },
    );
    let mut readings = fake(60, false);
    readings.kicked = Some("The drive was behind.".into());
    app.show_readings(&window, readings);
    assert_eq!(app.jobs(), [Job::Tidy]);
    app.show_readings(&window, fake(61, false));
    assert!(app.jobs().is_empty(), "not again for a week");
    let mut told = Vec::new();
    app.say_help(&window, |_, text| {
        told.push(text.to_string());
        true
    });
    let mut readings = fake(62, false);
    readings.kicked = Some("Again.".into());
    app.show_readings(&window, readings);
    app.say_help(&window, |_, _| panic!("one an hour is enough"));
    assert_eq!(told, ["The drive was behind."]);
    // The cause of an emergency is said once. While something fills the screen the message waits.
    let mut readings = fake(63, false);
    readings.alarm = Some("Sample build took 2.1 GB more.".into());
    app.show_readings(&window, readings);
    app.say_alarm(&window, |_, _| false);
    let mut alarms = Vec::new();
    app.say_alarm(&window, |title, text| {
        alarms.push(format!("{title}: {text}"));
        true
    });
    app.say_alarm(&window, |_, _| panic!("said already"));
    assert_eq!(
        alarms,
        ["Memory is almost full: Sample build took 2.1 GB more."]
    );

    let window = Main::new().expect("window");
    let off = Settings {
        last_clean: 1,
        automatic: false,
        say_help: false,
        ..toured()
    };
    let app = Controller::new(&window, off);
    let mut readings = fake(60, false);
    readings.kicked = Some("The drive was behind.".into());
    app.show_readings(&window, readings);
    app.say_help(&window, |_, _| panic!("switched off"));
    assert!(app.jobs().is_empty(), "switched off");
}

/// A startup app that was not there before is noticed once, and not again after the person has looked.
fn a_new_startup_app_is_noticed() {
    let window = Main::new().expect("window");
    let app = Controller::new(&window, toured());
    let show = |items| {
        app.show_task(
            &window,
            News2 {
                items: Some(items),
                ..Default::default()
            },
        );
    };
    let sent = || {
        let mut title = String::new();
        app.send_notice(&window, |t, _| {
            title = t.into();
            false
        });
        title
    };
    let mut items = sample_items();
    let late = items.remove(0);
    show(items.clone());
    assert_eq!(sent(), "", "the first look only learns");
    items.push(late);
    show(items.clone());
    assert_eq!(sent(), "One more app starts with Windows");
    window.show().expect("shown");
    window.set_page(Page::Startup);
    let screen = Screen::newest();
    screen.size(960.0, 640.0, 1.0);
    screen.settle();
    show(items.clone());
    let shown = window.global::<Startup>().get_rows();
    assert!(
        shown
            .iter()
            .any(|r| r.detail.contains("New since you last looked"))
    );
    window.hide().expect("hidden");
    show(items.clone());
    assert_eq!(sent(), "", "seen");
    // One that was off switches itself on, as some do with an update.
    let slept = items.iter().position(|i| !i.on).expect("one is off");
    items[slept].on = true;
    let items_name = items[slept].name.clone();
    show(items.clone());
    window.show().expect("shown");
    show(items);
    let shown = window.global::<Startup>().get_rows();
    let row = shown
        .iter()
        .find(|r| r.name == items_name.as_str())
        .expect("a row");
    assert!(row.detail.contains("switched on again"), "{}", row.detail);
}

fn setup_pictures() {
    for remove in [false, true] {
        let window = Setup::new().expect("window");
        let screen = Screen::newest();
        window.show().expect("shown");
        screen.size(720.0, 520.0, 1.0);
        window.set_removing(remove);
        window.set_starts(true);
        window.set_asks_sharing(true);
        let word = if remove { "remove" } else { "install" };
        screen.picture(&format!("setup-{word}"));
        window.set_phase(SetupPhase::Done);
        window.set_said(
            if remove {
                "2 changes were put back. Your settings and history are deleted."
            } else {
                "Find it in the Start menu or next to the clock."
            }
            .into(),
        );
        screen.picture(&format!("setup-{word}-done"));
    }
}

/// A made-up slow laptop: one app keeps the processor busy.
fn slow_look(task: f64) -> diagnose::Look {
    diagnose::Look {
        cores: 8,
        memory: Some(Memory {
            used: 6 * GIB,
            total: 8 * GIB,
        }),
        fetched: Some(40.0),
        drivers: Some(GIB / 2),
        processor: Some(0.97),
        limit: Some(1.0),
        heat: Some(78.0),
        drives: Some(vec![diagnose::DriveLoad {
            name: "C:".into(),
            busy: 0.12,
            wait: Some(0.4),
        }]),
        apps: Some(vec![diagnose::Load {
            app: "sample browser".into(),
            processor: 0.81,
            memory: GIB,
            traffic: 1e5,
        }]),
        saver: Some(false),
        space: Some(("C:".into(), 90 * GIB, 238 * GIB)),
        uptime: 90_000,
        task: Some(task),
        ..Default::default()
    }
}

fn done(look: diagnose::Look) -> News {
    News::Done(Box::new(diagnose::why_slow(&look)), Some(Box::new(look)))
}

/// "What changed?" with nothing known, and with a laptop that got worse three days ago.
fn since_pictures(app: &Controller, window: &Main, screen: &Screen) {
    use headroom_core::{
        changed::{BACK, Kind, Mark, Past},
        programs::Program,
        today::days_before,
    };
    let doctor = window.global::<Doctor>();
    doctor.set_phase(Phase::Start);
    let ui = window.global::<Since>();
    ui.invoke_start();
    assert!(ui.get_open() && ui.get_running() && !ui.get_ready());
    app.show_since(window, None, &[]);
    assert!(ui.get_ready() && !ui.get_running());
    assert_eq!(ui.get_at(), -1, "nothing known names no day");
    screen.picture("fix-since-empty");

    let now = crate::keeper::now();
    let today: String = headroom_win::local_time().chars().take(10).collect();
    let before = |back: i64| days_before(&today, back).expect("a day");
    let was = app.state().borrow().watchdog.memory.days.clone();
    app.state().borrow_mut().watchdog.memory.days = (0..12)
        .map(|back| headroom_core::numbers::Day {
            day: before(back),
            used: Some((3.0, if back < 3 { 30.0 } else { 3.0 })),
            ..Default::default()
        })
        .collect();
    let mark = |back: u64, name: &str| Mark {
        at: now - back * 86_400,
        update: Some((Kind::Update, name.into())),
    };
    let past = Past {
        marks: vec![
            mark(2, "Sample driver update (1.2.3)"),
            mark(9, "Sample update"),
        ],
        since: None,
    };
    let cleaner = Program {
        name: "Sample cleaner".into(),
        day: before(3).replace('-', ""),
        ..Program::default()
    };
    app.show_since(window, Some(&past), &[cleaner]);
    assert_eq!(ui.get_at(), BACK as i32 - 3);
    assert!(ui.get_worse());
    assert_eq!(ui.get_hints().row_count(), 2);
    assert_eq!(ui.get_others().row_count(), 1);
    screen.picture("fix-since");
    ui.set_open(false);
    app.state().borrow_mut().watchdog.memory.days = was;
    doctor.set_phase(Phase::Running);
}

/// What the help adds up to: every graph once, in a wide and in a narrow window.
fn results(window: &Main, screen: &Screen) {
    let ui = window.global::<crate::ui::Growth>();
    assert_eq!(ui.get_items().row_count(), 5);
    assert!(ui.get_items().iter().all(|g| g.days.row_count() == 30));
    assert!(ui.get_items().iter().all(|g| !g.total.is_empty()));
    window.global::<Watchdog>().set_part(4);
    screen.size(1040.0, 1100.0, 1.0);
    for chosen in 0..5 {
        ui.set_chosen(chosen);
        assert!(!ui.invoke_path(chosen, 0, 400.0, 100.0, 0).is_empty());
        screen.settle();
        screen.picture(&format!("results-{chosen}"));
    }
    ui.set_chosen(0);
    screen.size(740.0, 1300.0, 1.0);
    screen.settle();
    screen.picture("results-narrow");
    screen.size(1200.0, 2300.0, 1.0);
    // The same numbers on the Battery page and beside the switches in Settings.
    assert_eq!(
        window.global::<crate::ui::Wearing>().get_race().row_count(),
        2
    );
    assert_eq!(
        window.global::<crate::ui::Wearing>().get_days().row_count(),
        2
    );
    assert!(
        window
            .global::<Options>()
            .get_gave()
            .iter()
            .any(|g| g.starts_with("Spared "))
    );
    window.set_page(Page::Battery);
    screen.settle();
    screen.picture("battery-saved");
    window.set_page(Page::Watchdog);
}

/// Looking back: 30 days, one hour, one minute, and the answer to a question about a time.
fn past_pictures(app: &Controller, window: &Main, screen: &Screen) {
    use headroom_core::past::{HOUR, MINUTE, Minute, Part};
    let ui = window.global::<Past>();
    let now = crate::keeper::now();
    let part = |app: &str, processor: f64, memory: u64| Part {
        app: app.into(),
        processor,
        memory: memory << 20,
    };
    let sample = |at: u64| {
        let day = at / 86_400;
        let hour = at / HOUR % 24;
        let wave = ((hour as f64 - 14.0) / 5.0).powi(2);
        let use_of = (1.0 / (1.0 + wave)).min(1.0);
        let tight = day.is_multiple_of(5) && (10..12).contains(&hour);
        Minute {
            at,
            processor: if tight { 0.97 } else { 0.05 + 0.5 * use_of },
            memory: if tight { 0.95 } else { 0.5 + 0.35 * use_of },
            apps: vec![
                part("sample browser", 0.04 + 0.4 * use_of, 1800),
                part("sample notes", 0.02, 220),
            ],
        }
    };
    let hours: Vec<Vec<Minute>> = (0..20 * 24)
        .map(|h| now / HOUR * HOUR - h * HOUR)
        .filter(|at| (7..23).contains(&(at / HOUR % 24)))
        .rev()
        .map(|at| (0..60).map(|m| sample(at + m * MINUTE)).collect())
        .collect();
    window.global::<Watchdog>().set_part(1);
    window.set_page(Page::Watchdog);
    assert!(!ui.get_ready());
    app.past_read(window, crate::past::Whole::default());
    assert!(ui.get_ready());
    assert_eq!(ui.get_hours().row_count(), 720);
    assert!(ui.get_hours().iter().all(|h| h < 0.0), "nothing is known");
    assert_eq!(ui.get_chosen(), -1);
    screen.size(1040.0, 1500.0, 1.0);
    screen.picture("past-empty");
    let last = hours.last().expect("an hour").clone();
    let all = hours.clone();
    let whole = crate::past::whole(now, 0, |each| hours.into_iter().for_each(each));
    // The same picture when it is read in two parts, with a day in between, as when the page is opened again.
    let cut = now - 86_400;
    let part = |from: u64, to: u64| {
        let all = all.iter().map(move |h| {
            { h.iter() }
                .filter(|m| (from..to).contains(&m.at))
                .cloned()
                .collect::<Vec<_>>()
        });
        all.filter(|h| !h.is_empty()).collect::<Vec<_>>()
    };
    let first = crate::past::whole(cut, 0, |each| part(0, cut).into_iter().for_each(each));
    let second = crate::past::more(first, now, 0, |from, each| {
        assert!(from > cut - HOUR - 1, "only the new part is read");
        part(from, u64::MAX).into_iter().for_each(each);
    });
    assert!(second.same(&whole), "read in two parts it is the same");
    app.past_read(window, whole);
    assert!(ui.get_hours().iter().any(|h| h > 0.5));
    assert!(ui.get_hardest().row_count() > 0);
    let ahead = headroom_core::today::ahead(now, &headroom_win::local_time());
    let hour = last[0].at.saturating_add_signed(ahead) / HOUR * HOUR;
    let from = hour.saturating_add_signed(-ahead);
    app.past_hour(
        window,
        hour,
        // The whole day up to there, with a gap where nothing was recorded.
        (0..=hour % 86_400 / MINUTE + 59)
            .rev()
            .map(|m| from + 59 * MINUTE - m * MINUTE)
            .filter(|at| *at >= from || (7..23).contains(&(at / HOUR % 24)))
            .map(sample)
            .collect(),
    );
    assert!(ui.get_chosen() >= 0 && ui.get_minutes().row_count() == 60);
    assert_eq!(ui.get_apps().row_count(), 2);
    assert!(ui.get_day_title().len() > 3 && ui.get_day_tick() > 0);
    assert!(!ui.invoke_day_path(0, 600.0, 100.0, 0).is_empty());
    let known = (0..288).filter(|i| ui.invoke_spot(*i as f32 / 288.0, 0).known);
    assert!(
        // Early in the morning it is only that one hour, and its edges may fall between two spots.
        (10..=288).contains(&known.count()),
        "the hour is in the day"
    );
    screen.settle();
    screen.picture("past-memory");
    ui.invoke_choose_measure(1);
    ui.invoke_choose_minute(12);
    assert_eq!(ui.get_minute(), 12);
    assert!(ui.get_apps_title().contains(":12"));
    screen.picture("past-processor");
    assert!(ui.invoke_value(0, 0).contains("Not recorded"));
    screen.size(740.0, 1700.0, 1.0);
    ui.invoke_choose_measure(2);
    screen.picture("past-narrow");
    screen.size(1040.0, 900.0, 1.0);
    window.global::<Charts>().invoke_look_back(true);
    assert_eq!(ui.get_measure(), 0);

    // The same as an answer in the box.
    window.set_page(Page::Home);
    window
        .global::<Talk>()
        .set_asked("why was it slow yesterday at 4?".into());
    let all: Vec<Minute> = (0..60).map(|m| sample(from + m * MINUTE)).collect();
    app.answer_past(window, hour, hour + HOUR, &all);
    let answers = window.global::<Talk>().get_answers();
    let first = answers.row_data(0).expect("an answer");
    assert!(first.bars.row_count() > 0 && first.button == "Look at that time");
    screen.picture("past-asked");
    window.global::<Talk>().invoke_press(0);
    assert_eq!(window.get_page(), Page::Watchdog);
    window.global::<Watchdog>().set_part(0);
    window.set_page(Page::Fix);
}

fn check_pictures(app: &Controller, window: &Main, screen: &Screen) {
    let mut readings = fake(130, false);
    readings.changes = Some(vec![]);
    app.show_readings(window, readings);
    window.set_page(Page::Fix);
    let doctor = window.global::<Doctor>();
    doctor.invoke_run(0);
    app.show_news(
        window,
        News::Step(
            0.4,
            "Watching your laptop, 6 s left. Use it as you normally do.".into(),
        ),
    );
    screen.picture("fix-running");
    since_pictures(app, window, screen);
    past_pictures(app, window, screen);
    app.show_news(window, done(slow_look(267.0)));
    screen.picture("fix-answer");
    window.global::<Tokens>().set_zoom(1.3);
    screen.size(720.0, 520.0, 1.0);
    screen.picture("fix-answer-large-text");
    window.global::<Tokens>().set_zoom(1.0);
    screen.size(1040.0, 900.0, 1.0);
    doctor.invoke_run(1);
    let way = internet::Way {
        connected: Some(true),
        address: Some(true),
        router: Some(internet::Echo {
            sent: 4,
            back: 4,
            time: 3.0,
        }),
        names: Some(false),
        page: None,
        direct: Some(false),
    };
    app.show_news(window, News::Done(Box::new(internet::answer(&way)), None));
    screen.picture("fix-internet");
    doctor.invoke_run(2);
    let class = class::Class {
        internet: Some(internet::answer(&internet::Way {
            names: Some(true),
            page: Some(internet::Fetch::Right(80.0)),
            direct: None,
            ..way
        })),
        battery: Some(Some(Battery {
            percent: 34,
            seconds_left: Some(4000),
            ..Default::default()
        })),
        microphone: Some(class::Microphone::Ready),
        space: Some(("C:".into(), 90 * GIB, 238 * GIB)),
        restart: Some(true),
    };
    app.show_news(window, News::Done(Box::new(class::ready(&class)), None));
    screen.picture("fix-class");
    // The fourth check, and the card about one file.
    let leave = headroom_core::leave::Leave {
        work: Some(vec![headroom_core::leave::Work {
            app: "sample video".into(),
            processors: 3.0,
            bytes: 0.0,
        }]),
        holding: Some(Vec::new()),
        coming: Some(vec!["sample film.mp4".into()]),
        calls: Vec::new(),
        loose: Some(vec!["sample essay.docx".into()]),
        sticks: Some(vec!['E']),
        battery: Some(None),
    };
    doctor.invoke_run(3);
    let answer = headroom_core::leave::can_close(&leave);
    app.show_news(window, News::Done(Box::new(answer), None));
    screen.picture("fix-leave");
    doctor.invoke_run(7);
    let air = plugs::Wireless {
        radio: Some(plugs::Radio::On),
        service: Some(true),
        paired: Some(vec![plugs::Paired {
            name: "Sample earbuds".into(),
            ..plugs::Paired::default()
        }]),
    };
    app.show_news(window, News::Done(Box::new(plugs::wireless(&air)), None));
    assert_eq!(doctor.get_title(), "Sample earbuds does not answer");
    assert_eq!(doctor.get_button(), "Open Bluetooth settings");
    screen.picture("fix-bluetooth");
    doctor.invoke_run(8);
    let usb = plugs::Plugged {
        things: Some(vec![("Sample mouse".into(), 0)]),
        sticks: Some(vec![plugs::Stick {
            name: "Sample stick".into(),
            letter: Some('E'),
            ..plugs::Stick::default()
        }]),
    };
    app.show_news(window, News::Done(Box::new(plugs::plugged(&usb)), None));
    assert_eq!(doctor.get_title(), "Windows cannot read Sample stick");
    assert!(doctor.get_button().is_empty(), "nothing is done to it");
    screen.picture("fix-usb");
    doctor.invoke_run(9);
    let own = plugs::Display {
        name: "Sample laptop".into(),
        built_in: true,
        on: true,
        size: Some((1920, 1080)),
        best: Some((1920, 1080)),
        speed: Some((60, 60)),
    };
    let dark = plugs::Display {
        name: "Sample monitor".into(),
        built_in: false,
        on: false,
        ..own.clone()
    };
    let answer = plugs::screens(Some(&[own, dark]));
    app.show_news(window, News::Done(Box::new(answer), None));
    screen.picture("fix-screens");
    doctor.invoke_run(10);
    let folder = |name, cloud: Option<&str>| headroom_core::copies::Folder {
        name,
        cloud: cloud.map(Into::into),
        empty: false,
    };
    let copies = headroom_core::copies::Copies {
        folders: Some(vec![
            folder("Desktop", Some("Sample cloud")),
            folder("Documents", None),
            folder("Pictures", None),
        ]),
        history: None,
    };
    let answer = headroom_core::copies::answer(&copies, 1_800_000_000);
    app.show_news(window, News::Done(Box::new(answer), None));
    assert_eq!(
        doctor.get_title(),
        "Only on this laptop: Documents and Pictures"
    );
    assert_eq!(doctor.get_button(), "Open Windows Backup");
    screen.picture("fix-copies");
    doctor.set_phase(crate::ui::Phase::Start);
    let what = headroom_win::What {
        path: "C:\\Sample\\invoice.pdf.exe".into(),
        kind: headroom_core::kind::kind("invoice.pdf.exe", b"MZ"),
        size: 4_300_000,
        made: Some(1_800_000_000),
        changed: Some(1_800_000_000),
        read_only: false,
        about: Some(("Sample tool".into(), String::new())),
        from: Some(Some("sample.example".into())),
        opens: None,
        users: Some(vec!["sample sync".into()]),
        away: false,
    };
    app.show_kit(window, crate::kit::News::File(Ok(Box::new(what))));
    let ask = window.global::<crate::ui::Ask>();
    assert_eq!(ask.get_name(), "invoice.pdf.exe");
    assert!(ask.get_runs() && ask.get_lies().contains("common trick"));
    assert_eq!(ask.get_facts().row_count(), 7);
    screen.size(1040.0, 1500.0, 1.0);
    screen.picture("fix-file");
    screen.size(1040.0, 900.0, 1.0);
    ask.invoke_close();
    assert_eq!(ask.get_name(), "");
    doctor.invoke_back();
    window.global::<Tools>().invoke_searched("zzz".into());
    screen.picture("fix-none-found");
    window.global::<Tools>().invoke_searched("".into());
    window.global::<Tools>().set_search("".into());
    // The row of smaller checks breaks into two when the text is large or the window small.
    window.global::<Tokens>().set_zoom(1.3);
    screen.size(720.0, 1500.0, 1.0);
    screen.picture("fix-checks-large-text");
    window.global::<Tokens>().set_zoom(1.0);
    screen.size(1040.0, 900.0, 1.0);
}

/// Six rounds without starting any program.
fn answer_all(app: &Controller, window: &Main, picks: [i32; 6]) {
    let calm_first = (true, false);
    let calm_second = (false, true);
    let rounds = vec![
        calm_first,
        (true, true),
        calm_second,
        calm_second,
        (false, false),
        calm_first,
    ];
    app.begin_trial(window, rounds.clone());
    for (round, pick) in rounds.into_iter().zip(picks) {
        let time = |calm| if calm { 3.1 } else { 6.4 };
        app.show_trial(window, trial::News::Done((time(round.0), time(round.1))));
        window.global::<Trial>().invoke_answer(pick);
    }
}

fn trial_pictures(app: &Controller, window: &Main, screen: &Screen) {
    window.set_page(Page::Trial);
    screen.settle();
    app.begin_trial(window, vec![(true, false); 6]);
    app.show_trial(window, trial::News::Step(1, 0.4));
    screen.picture("trial-running");
    app.show_trial(window, trial::News::Done((3.0, 6.0)));
    screen.picture("trial-ask");
    answer_all(app, window, [0, 2, 1, 1, 0, 0]);
    screen.picture("trial-result");
    window.set_page(Page::Settings);
    window.global::<Options>().invoke_choose_automatic(true);
    window
        .global::<Changes>()
        .invoke_protect("Sample Notes.exe".into());
    let mut readings = fake(131, false);
    readings.helping = "Slowed sample browser down, because of a busy processor.".into();
    readings.smooth = crate::keeper::Smooth {
        hitches: 4,
        app_itself: 1,
        eased: 2,
        answer: Some(0.4),
        trouble: Some(headroom_core::smooth::Cause::Processor),
        stage: crate::keeper::Stage::Keeping {
            cause: headroom_core::smooth::Cause::Processor,
            apps: vec!["sample browser".into()],
            times: Some((212.0, 58.0)),
        },
        stuck: None,
        ..Default::default()
    };
    let learned = |app: &str, helped, failed| headroom_core::auto::Learned {
        app: app.into(),
        helped,
        failed,
        last: crate::keeper::now(),
        own: Default::default(),
    };
    readings.learned = Some(vec![
        learned("sample browser", 3, 1),
        learned("sample sync", 0, 3),
    ]);
    readings.kicked = Some("The processor was overloaded.".into());
    app.show_readings(window, readings);
    window.set_page(Page::Home);
    screen.picture("home-helping");
    app.say_help(window, |_, _| panic!("not while the window is open"));
    window.set_page(Page::Settings);
    screen.size(1040.0, 1700.0, 1.0);
    for (tab, name) in ["you", "helping", "messages", "look", "rules", "data"]
        .iter()
        .enumerate()
    {
        window.global::<Options>().set_tab(tab as i32);
        screen.picture(&format!("settings-{name}"));
    }
    routines(app, window, screen);
    amounts(app, window, screen);
    let options = window.global::<Options>();
    options.set_wanted("colour".into());
    options.invoke_find("colour".into());
    assert!(options.get_found().row_count() >= 3);
    screen.picture("settings-found");
    options.set_wanted("".into());
    options.set_tab(5);
    options.set_feels(0);
    options.set_missed("A sample wish".into());
    options.invoke_show_results();
    let report = options.get_results();
    assert!(report.contains("The laptop feels: faster") && report.contains("Missed: A sample"));
    screen.picture("settings-report");
    options.set_results("".into());
    account(app, window, screen);
    options.set_tab(0);
    screen.size(1040.0, 900.0, 1.0);
    window.set_page(Page::Apps);
    screen.picture("apps-protected");
    let did = |app: &str, work, traffic, front| headroom_core::today::Did {
        app: app.into(),
        work,
        traffic,
        front,
    };
    let mut readings = fake(141, false);
    readings.did = Some([
        vec![
            did("sample game", 9_400.0, 41e9, 7_300.0),
            did("msmpeng", 2_100.0, 96e9, 0.0),
            did("sample browser", 1_300.0, 8e9, 4_200.0),
            did("sample updater", 260.0, 2e9, 0.0),
        ],
        Vec::new(),
    ]);
    app.show_readings(window, readings);
    window.global::<crate::ui::Did>().invoke_choose(1);
    assert_eq!(window.global::<crate::ui::Did>().get_rows().row_count(), 4);
    screen.picture("apps-today");
    window.global::<crate::ui::Did>().invoke_choose(2);
    assert_eq!(window.global::<crate::ui::Did>().get_rows().row_count(), 0);
    window.global::<crate::ui::Did>().invoke_choose(0);
    window
        .global::<Changes>()
        .invoke_protect("sample notes".into());
    window.global::<Options>().invoke_choose_automatic(false);
}

/// The login in every state. Nothing here reaches the internet.
fn account(app: &Controller, window: &Main, screen: &Screen) {
    use crate::account::Told;
    let page = window.global::<Account>();
    page.invoke_sign_in();
    assert_eq!(page.get_phase(), 1);
    screen.picture("settings-account-waiting");
    app.show_account(
        window,
        Told::Out("Nobody signed in within five minutes. Try again when you like.".into()),
    );
    assert!(page.get_phase() == 0 && !page.get_busy());
    screen.picture("settings-account-out");
    let said = "The settings of this laptop are now in your account.";
    app.show_account(
        window,
        Told::In(
            "somebody@example.com".into(),
            "Sample Person".into(),
            said.into(),
        ),
    );
    assert_eq!(page.get_phase(), 2);
    screen.picture("settings-account-in");
    let before = app.state().borrow().settings.clone();
    app.show_account(
        window,
        Told::Got("not settings".into(), "2026-12-30".into()),
    );
    assert!(app.state().borrow().settings == before);
    page.invoke_cancel();
    app.show_account(window, Told::Out(String::new()));
}

/// One choice for all of automatic help, each kind on its own, and an hour of rest.
fn amounts(app: &Controller, window: &Main, screen: &Screen) {
    let options = window.global::<Options>();
    let before = app.state().borrow().settings.clone();
    options.invoke_choose_automatic(true);
    options.set_tab(1);
    options.invoke_choose_amount(2);
    assert_eq!(options.get_amount(), 2);
    assert!(options.get_help_with().iter().all(|on| on));
    assert!(settings::load().sleep_browsers);
    options.invoke_choose_amount(0);
    assert!(!settings::load().help_pause && !settings::load().ahead);
    options.invoke_choose_amount(1);
    options.invoke_choose_help_with(3, false);
    assert!(!settings::load().help_heat, "the fourth switch is heat");
    assert_eq!(options.get_amount(), -1);
    let live = window.global::<Live>();
    live.invoke_rest(true);
    assert!(live.get_resting() && app.help_state().1);
    options.set_each(true);
    screen.settle();
    screen.picture("settings-helping-each");
    live.invoke_rest(false);
    assert!(!live.get_resting() && !app.help_state().1);
    options.set_each(false);
    app.change(window, |s| *s = before);
}

/// The person makes a rule, it holds, it is taken back, and it can be removed.
fn routines(app: &Controller, window: &Main, screen: &Screen) {
    use headroom_core::routine::Now;
    let ui = window.global::<crate::ui::OwnRules>();
    window.global::<Options>().set_tab(4);
    ui.invoke_opened();
    assert_ne!(ui.get_wrong(), "", "no app is chosen yet");
    ui.invoke_add();
    assert_eq!(ui.get_items().row_count(), 0, "so it cannot be added");
    assert_eq!(ui.get_ideas().row_count(), 3);
    ui.set_app("Sample Notes.exe".into());
    ui.invoke_edited();
    assert_eq!(ui.get_wrong(), "");
    assert!(ui.get_preview().contains("everything else waits"));
    ui.invoke_add();
    ui.invoke_add();
    assert_eq!(ui.get_items().row_count(), 1, "the same one only once");
    // On battery there is no app that could go first.
    ui.set_when(2);
    ui.invoke_edited();
    assert_ne!(ui.get_does(), 0);
    ui.set_does(1);
    ui.invoke_edited();
    ui.invoke_add();
    let idea = ui.get_ideas().row_data(1).expect("an idea");
    ui.invoke_add_idea(idea.clone());
    assert_eq!(ui.get_ideas().row_count(), 3, "another one comes after it");
    assert!(!ui.get_ideas().iter().any(|i| i == idea));
    assert_eq!(ui.get_items().row_count(), 3);
    let battery = Now {
        plugged: Some(false),
        full: true,
        ..Now::default()
    };
    app.follow_rules(window, &battery, 0.0);
    assert!(app.quiet() && app.resting_by_rule());
    assert!(ui.get_items().row_data(1).is_some_and(|r| r.now));
    screen.picture("rules");
    ui.set_when(6);
    ui.invoke_edited();
    assert_eq!((ui.get_from(), ui.get_to()), (22, 7));
    ui.set_days(1);
    ui.invoke_edited();
    assert!(ui.get_preview().contains("Monday to Friday"));
    screen.picture("rules-hours");
    ui.set_when(8);
    ui.invoke_edited();
    assert_eq!((ui.get_from(), ui.get_days()), (85, 0));
    assert!(ui.get_preview().contains("85% full"));
    // One that is there is changed in its place, and can be put before the others.
    ui.invoke_edit(1);
    assert_eq!((ui.get_editing(), ui.get_when(), ui.get_does()), (1, 2, 1));
    screen.settle();
    screen.picture("rules-change");
    ui.set_when(4);
    ui.invoke_edited();
    ui.invoke_leave();
    assert_eq!(ui.get_editing(), -1);
    let moment = |at| ui.get_items().row_data(at).expect("a rule").moment;
    assert_eq!(moment(1), "On battery", "cancelled, so it is as it was");
    ui.invoke_edit(1);
    ui.set_when(5);
    ui.set_does(2);
    ui.invoke_edited();
    ui.invoke_keep();
    assert_eq!(ui.get_editing(), 1, "that one is in the list already");
    ui.set_when(3);
    ui.invoke_edited();
    ui.invoke_keep();
    assert_eq!(moment(1), "On battery under 20%");
    ui.invoke_edit(1);
    ui.invoke_raise();
    ui.invoke_leave();
    assert_eq!(moment(0), "On battery under 20%");
    assert_eq!(ui.get_items().row_count(), 3);
    ui.invoke_edit(0);
    ui.set_when(2);
    ui.set_does(1);
    ui.invoke_edited();
    ui.invoke_keep();
    ui.invoke_edit(1);
    ui.invoke_raise();
    ui.invoke_leave();
    assert_eq!(settings::load().own_rules.len(), 3);
    let charger = Now {
        plugged: Some(true),
        ..Now::default()
    };
    app.follow_rules(window, &charger, 30.0);
    assert!(!app.quiet() && !app.resting_by_rule());
    ui.invoke_switch(0, false);
    assert!(ui.get_items().row_data(0).is_some_and(|r| !r.on));
    for _ in 0..3 {
        ui.invoke_remove(0);
    }
    assert_eq!(ui.get_items().row_count(), 0);
    // The same letter twice would be two orders at once.
    let options = window.global::<Options>();
    options.invoke_type_key(1, "h".into());
    assert_eq!(options.get_letters().row_data(1).expect("a line"), "");
    options.invoke_type_key(1, "m2".into());
    assert_eq!(options.get_letters().row_data(1).expect("a line"), "M");
    // What Home shows.
    options.invoke_choose_home(1, false);
    window.set_page(Page::Home);
    screen.picture("home-shorter");
    options.invoke_choose_home(1, true);
    window.set_page(Page::Settings);
}

/// A made-up record, drawn with the real page.
/// Some freezes of the last days, three of them because of full memory.
fn sample_freezes() -> headroom_core::freeze::Freezes {
    use headroom_core::{freeze::Freeze, live::Why, smooth::Cause};
    let mut all = headroom_core::freeze::Freezes::default();
    let now = crate::keeper::now();
    for (back, cause, held) in [
        (9, Some(Cause::Drive), false),
        (6, None, false),
        (2, Some(Cause::Memory), true),
        (2, Some(Cause::Memory), false),
        (0, Some(Cause::Memory), false),
    ] {
        let one = Freeze {
            app: "sample mail".into(),
            seconds: 9.0,
            cause,
            who: cause.map(|_| "sample browser".into()),
            held,
            why: Why::Stuck,
        };
        let at = now - back * 86_400;
        all.add(&one, at, &crate::keeper::day_of(at));
    }
    all
}

fn watchdog_pictures(app: &Controller, window: &Main, screen: &Screen) {
    use crate::keeper::{Memory, Smooth, Stage, WhatIf};
    use headroom_core::{
        foresee::Proof,
        omens::Omen,
        risk::Answer,
        smooth::Cause,
        story::{Event, Reading, What},
        watch::{Found, Habit, Kind},
    };
    let now = crate::keeper::now();
    let event = |minutes: u64, what, cause, apps: &str, times, expected, text: &str| Event {
        at: now - minutes * 60,
        what,
        cause,
        apps: apps.into(),
        times,
        expected,
        text: text.into(),
    };
    let busy = Some(Cause::Processor);
    let mut events = vec![
        event(
            2,
            What::Eased,
            busy,
            "sample sync, sample game",
            Some((212.0, 58.0)),
            Some((3.4, 0.88)),
            "Opening a small program took 212 ms before and 58 ms after.",
        ),
        event(
            2,
            What::Stutter,
            busy,
            "sample browser",
            None,
            None,
            "Stood still for 640 ms. Held up by a busy processor.",
        ),
        event(
            95,
            What::Undone,
            Some(Cause::Drive),
            "sample mail",
            Some((0.31, 0.29)),
            Some((1.6, 0.52)),
            "A small read from the drive took 0.3 ms before and 0.3 ms after.",
        ),
        event(
            300,
            What::Left,
            busy,
            "sample chat",
            None,
            Some((1.1, 0.14)),
            "The laptop was under pressure, but slowing apps down would hardly help here: about 1 of 10 such tries help.",
        ),
        event(
            420,
            What::Found,
            None,
            "sample notes",
            None,
            None,
            "Memory that only grows: sample notes grew by 640 MB in 45 minutes and never gave any back.",
        ),
    ];
    for i in 0..40u64 {
        let cause = [busy, Some(Cause::Drive), None, busy, Some(Cause::Memory)][i as usize % 5];
        events.push(event(
            500 + i * i * 13,
            What::Stutter,
            cause,
            "sample browser",
            None,
            None,
            "Stood still for 310 ms.",
        ));
    }
    let one = |app: &str, processor, traffic, memory: u64, times, chance, kept: &str| WhatIf {
        app: app.into(),
        processor,
        traffic,
        memory: memory << 20,
        times,
        chance,
        kept: kept.into(),
    };
    let what_if = vec![
        one("sample sync", 0.42, 9e6, 310, 3.1, 0.86, ""),
        one(
            "sample music",
            0.11,
            0.0,
            240,
            1.7,
            0.55,
            "it is playing or recording sound",
        ),
        one(
            "sample browser",
            0.08,
            2e5,
            1900,
            1.3,
            0.31,
            "You are using it",
        ),
        one("sample mail", 0.01, 0.0, 420, 1.0, 0.04, ""),
    ];
    let names = crate::growth::day_names();
    // Some help each day, so that the graphs of the results have something to show.
    let sample_gains = |i: u32| {
        use headroom_core::growth::{Gain, Gains};
        let mut gains = Gains::default();
        let i = f64::from(i);
        for (gain, value) in [
            (Gain::Spared, 3.0 + (i * 1.7) % 9.0),
            (Gain::Freed, (180.0 + (i * 97.0) % 700.0) * 1_048_576.0),
            (Gain::Energy, 0.4 + (i * 0.31) % 1.1),
            (Gain::Guessed, 24.0),
            (Gain::Right, 12.0 + (i * 0.45).min(8.0)),
            (Gain::Plain, 10.0 + i % 3.0),
            (Gain::Plugged, 30_000.0),
            (Gain::Full, 14_000.0 + (i * 1_300.0) % 5_000.0),
            (Gain::Hot, (i * 700.0) % 4_000.0),
        ] {
            gains.add(gain, value);
        }
        gains
    };
    let sample_day = |i: u32| headroom_core::numbers::Day {
        day: names[9 + i as usize].clone(),
        gains: sample_gains(i),
        free: Some((60 - i) as f64 * GIB as f64),
        stutters: f64::from([9, 7, 12, 3, 0, 2, 1][i as usize % 7]),
        memory: (i != 4).then(|| 0.55 + f64::from(i % 5) * 0.06),
        short: Some(f64::from(i % 5) * 0.03),
        used: Some((3.0, f64::from([9, 7, 12, 3, 0, 2, 1][i as usize % 7]))),
    };
    let opening = |usual| headroom_core::numbers::Opening { times: 9, usual };
    let stop = { events.iter() }.find(|e| e.what == What::Stutter);
    let stop = stop.expect("a stutter").at;
    let before = |i: u32| headroom_core::moment::Point {
        before: f64::from(60 - i * 2),
        processor: Some(if i < 18 {
            0.2 + f64::from(i % 3) * 0.05
        } else {
            0.98
        }),
        memory: Some(0.71),
        drive: Some((f64::from(i) * 0.03).min(0.6)),
    };
    let load = |app: &str, processor, traffic, memory: u64| headroom_core::auto::Load {
        app: app.into(),
        processor,
        traffic,
        memory: memory << 20,
        away: 90.0,
        need: 0.0,
        grows: 0.0,
    };
    let loads = [
        load("sample sync", 0.62, 48e6, 310),
        load("sample browser", 0.21, 2e5, 1900),
        load("sample mail", 0.02, 0.0, 420),
    ];
    let moment = headroom_core::moment::Moment::new(stop, (0..30).map(before).collect(), &loads);
    let memory = Memory {
        loose: Vec::new(),
        missing: Vec::new(),
        back: vec![
            headroom_core::again::Thing::App("sample notes".into(), "C:\\sample.exe".into()),
            headroom_core::again::Thing::Folder("C:\\sample".into()),
        ],
        forgotten: Vec::new(),
        battery_end: Some(22.0),
        watts: Some((6.1, 7.4)),
        rules: Vec::new(),
        taste: Vec::new(),
        freezes: sample_freezes(),
        asked: Vec::new(),
        checked: Vec::new(),
        moments: vec![moment],
        openings: vec![
            ("sample drawing".into(), opening(11.4)),
            ("sample browser".into(), opening(3.1)),
            ("sample notes".into(), opening(0.8)),
        ],
        guesses: Some((0.62, 0.41)),
        air: (Some((-68.0, -9.0)), Some(0.004)),
        days: (0..21).map(sample_day).collect(),
        events,
        usual: vec![
            (Reading::Memory, Some((0.62, 0.81))),
            (Reading::Processor, Some((0.14, 0.55))),
            (Reading::Task, Some((61.0, 84.0))),
            (Reading::Drive, None),
        ],
        found: vec![Found {
            kind: Kind::Leak,
            app: "sample notes".into(),
            text: "sample notes grew by 640 MB in 45 minutes and never gave any back. At this speed nothing is left in about 5 hours.".into(),
            advice: "Save your work in sample notes, close it and open it again. An update may mend it.".into(),
        }],
        habits: [
            ("sample browser", 1900, 29.9, 400.0),
            ("sample mail", 420, 28.7, 400.0),
            ("sample notes", 310, 28.0, 90.0),
        ]
        .map(|(app, now, level, looks)| {
            let spread = 0.15;
            let habit = Habit {
                looks,
                level,
                spread,
                now: now << 20,
            };
            (app.to_string(), habit)
        })
        .into(),
    };
    let show = |stage| {
        let mut readings = fake(140, false);
        readings.memory = Some(headroom_core::Memory {
            used: 88 * GIB / 10,
            total: 10 * GIB,
        });
        readings.helping = "Watching.".into();
        readings.smooth = Smooth {
            hitches: 6,
            app_itself: 1,
            eased: 2,
            answer: Some(0.4),
            trouble: None,
            stage,
            stuck: None,
            ahead: sample_ahead(),
            proof: Proof {
                helped: (17.0, 2.0),
                left: (4.0, 3.0),
            },
            omens: vec![(
                "sample game".into(),
                Omen {
                    cause: Cause::Memory,
                    chance: 0.78,
                    times: 6.0,
                },
            )],
            risk: Answer {
                chance: 0.52,
                because: Some((Cause::Memory, 1.4)),
            },
            risks: (0..60)
                .map(|i| {
                    (
                        f64::from(i) - 59.0,
                        0.05 + 0.47 * (f64::from(i) / 59.0).powi(3),
                    )
                })
                .collect(),
            ready: vec!["sample mail".into()],
            expects: vec![(
                "sample browser".into(),
                0.55,
                "You usually open it after sample notes.".into(),
            )],
            guessed: (9.0, 2.0),
            spared: 31.0,
            paused: vec!["sample game".into()],
            ..Default::default()
        };
        readings.story = Some(memory.clone());
        readings.what_if = Some(what_if.clone());
        app.show_readings(window, readings);
    };
    window.global::<Options>().invoke_choose_automatic(true);
    window.set_page(Page::Watchdog);
    // An app that does nothing any more is a question to the person, with both answers.
    let mut readings = fake(140, false);
    readings.smooth.stuck = Some("sample drawing".into());
    app.show_readings(window, readings);
    assert_eq!(window.global::<Watchdog>().get_stuck(), "sample drawing");
    screen.picture("watchdog-stuck");
    app.show_readings(window, fake(140, false));
    assert_eq!(window.global::<Watchdog>().get_stuck(), "");
    // The last half hour, and who can be heard.
    let line = |ago: u64, about, text: &str| {
        let text = text.to_string();
        let line = headroom_core::just::Line {
            at: 0.0,
            about,
            text,
        };
        (crate::keeper::now() - ago, line)
    };
    use headroom_core::just::About;
    let mut readings = fake(140, false);
    readings.last = Some(crate::just::Last {
        lines: vec![
            line(
                20,
                About::Front,
                "sample chat came in front of sample editor while you were using it. No click was seen.",
            ),
            line(
                190,
                About::Sound,
                "Sound moved from Speakers to Sample headset.",
            ),
            line(400, About::Charger, "The charger came off."),
        ],
        pushy: vec![("sample chat".into(), 3)],
    });
    app.show_readings(window, readings);
    let heard = |app: &str, level, muted| headroom_win::Heard {
        app: app.into(),
        level,
        muted,
    };
    let list = vec![
        heard("sample music", 0.6, false),
        heard("sample chat", 0.0, true),
    ];
    app.show_kit(window, crate::kit::News::Heard(Some(list)));
    let page = window.global::<Watchdog>();
    assert_eq!(page.get_just().row_count(), 3);
    assert_eq!(page.get_sounds().row_count(), 2);
    assert!(page.get_pushy().contains("Sample chat 3 times"));
    screen.size(1040.0, 1400.0, 1.0);
    screen.picture("watchdog-just");
    app.show_kit(window, crate::kit::News::Heard(Some(Vec::new())));
    assert!(
        page.get_sound_note()
            .starts_with("No app is open for sound")
    );
    let apps = vec!["sample sync".to_string(), "sample game".into()];
    screen.size(1200.0, 2300.0, 1.0);
    show(Stage::Keeping {
        cause: Cause::Processor,
        apps: apps.clone(),
        times: Some((212.0, 58.0)),
    });
    screen.picture("watchdog-full");
    for (part, name) in [(1, "record"), (2, "learned"), (3, "frozen")] {
        window.global::<Watchdog>().set_part(part);
        screen.picture(&format!("watchdog-{name}"));
    }
    results(window, screen);
    window.global::<Watchdog>().set_part(0);
    screen.size(1040.0, 900.0, 1.0);
    show(Stage::Trying {
        cause: Cause::Drive,
        apps,
        before: 1.4,
    });
    screen.picture("watchdog-trying");
    let page = window.global::<Watchdog>();
    // The minute before a stop, opened with its button and closed with the same one.
    let kept: Vec<i32> = page
        .get_events()
        .iter()
        .map(|e| e.moment)
        .filter(|m| *m > 0)
        .collect();
    assert_eq!(kept, [1], "only one stop was kept");
    page.invoke_open_moment(1);
    assert_eq!(page.get_moment_lines().row_count(), 3);
    assert_eq!(page.get_moment_apps().row_count(), 3);
    screen.size(1040.0, 5200.0, 1.0);
    page.set_part(1);
    screen.picture("watchdog-moment");
    page.set_part(0);
    screen.size(1040.0, 900.0, 1.0);
    page.invoke_open_moment(1);
    assert_eq!(page.get_moment_lines().row_count(), 0);
    page.invoke_choose_filter(2);
    page.invoke_choose_span(1);
    assert_eq!(page.get_events().row_count(), 3, "only help");
    let odd: Vec<bool> = page.get_habits().iter().map(|h| h.odd).collect();
    assert_eq!(odd, [true, false, false], "only one holds more than usual");
    assert_eq!(page.get_slots().row_count(), 30);
    // The page of one app shows only its own lines.
    window
        .global::<OneApp>()
        .invoke_look("sample browser".into());
    assert_eq!(window.get_page(), Page::OneApp);
    let page_of_app = window.global::<OneApp>();
    assert_eq!(page_of_app.get_usual().row_count(), 1);
    assert!(
        page_of_app
            .get_events()
            .iter()
            .all(|e| e.title.contains("Sample browser")),
    );
    assert!(!page_of_app.get_closable(), "not before Windows was asked");
    page_of_app.set_since("3 h 12 min".into());
    page_of_app.set_origin("Opened from the desktop, Start, the taskbar or a folder.".into());
    app.show_one_app(window);
    let facts: Vec<_> = page_of_app.get_facts().iter().collect();
    assert_eq!(facts.len(), 8);
    assert!(facts.iter().any(|f| f.value == "3 h 12 min"), "{facts:?}");
    screen.picture("one-app-full");
    window.set_question(Question::CloseApp);
    screen.picture("one-app-close");
    window.set_question(Question::StartOver);
    screen.picture("one-app-again");
    window.set_question(Question::None);
    window.set_page(Page::Watchdog);
    screen.size(740.0, 900.0, 1.0);
    show(Stage::Watching);
    screen.picture("watchdog-narrow");
    page.invoke_choose_filter(0);
    page.invoke_choose_span(0);
    offers(app, window, screen);
    window.global::<Options>().invoke_choose_automatic(false);
    screen.size(1040.0, 900.0, 1.0);
}

/// Home offers what the watchdog found, leads there, and listens to "less".
fn offers(app: &Controller, window: &Main, screen: &Screen) {
    use crate::ui::Offers;
    use slint::Model;
    let page = window.global::<Offers>();
    let topics = || {
        let all = page.get_cards();
        all.iter().map(|c| c.topic.to_string()).collect::<Vec<_>>()
    };
    window.set_page(Page::Home);
    screen.size(1040.0, 1300.0, 1.0);
    app.show_offers(window);
    assert!((1..=3).contains(&topics().len()), "{:?}", topics());
    let speed = topics().iter().position(|t| t == "speed");
    let speed = speed.expect("the leak is offered") as i32;
    screen.picture("home-offers");
    // Today as one picture. The laptop was off until seven.
    let midnight = crate::home::midnight();
    let minutes: Vec<_> = (7 * 60..24 * 60)
        .map(|m| headroom_core::past::Minute {
            at: midnight + m * 60,
            memory: if m / 60 == 11 {
                0.94
            } else {
                0.55 + (m % 90) as f64 / 400.0
            },
            ..Default::default()
        })
        .collect();
    app.show_band(window, &minutes);
    let band: Vec<_> = page.get_band().iter().collect();
    assert_eq!(band.len(), headroom_core::band::STEPS);
    assert_eq!(band[0].text, "Off or asleep");
    assert!(band[44].full && !band[60].full);
    screen.picture("home-band");
    page.invoke_open_band(44);
    assert_eq!(
        window.get_page(),
        Page::Watchdog,
        "a quarter of an hour opens its page"
    );
    window.set_page(Page::Home);
    screen.size(620.0, 1300.0, 1.0);
    screen.picture("home-offers-narrow");
    page.invoke_press(speed);
    assert_eq!(window.get_page(), Page::OneApp, "it leads to the app");
    window.set_page(Page::Home);
    page.invoke_less(speed);
    assert!(!topics().contains(&"speed".to_string()));
}

/// Memory fills up, the drive rests, heat stays, and the processor was busy for a while.
/// The page for people who write code, with made-up projects.
fn develop(app: &Controller, window: &Main, screen: &Screen) {
    use crate::{develop::Told, kit::News as Kit, ui::Develop};
    use headroom_core::develop::{Entry, Port, Work, again};
    let told = |told| app.show_kit(window, Kit::Develop(told));
    let port = |number, app: &str, place: &str, hours: f64, windows| Port {
        number,
        pid: 7,
        begun: 1,
        app: app.into(),
        place: place.into(),
        open: number == 5432,
        age: hours * 3600.0,
        memory: 210 << 20,
        window: false,
        alone: number == 5173,
        windows,
    };
    window.set_page(Page::Develop);
    let ui = window.global::<Develop>();
    told(Told::Ports(vec![
        port(135, "svchost", r"C:\Windows\svchost.exe", 90.0, true),
        port(3000, "node", r"C:\Code\server.js", 2.2, false),
        port(5173, "node", "vite.js", 70.0, false),
        port(5432, "postgres", "", 5.0, false),
    ]));
    assert_eq!(ui.get_ports().row_count(), 4);
    screen.picture("develop-ports");
    ui.invoke_ask_end(0);
    assert!(
        ui.get_question().contains("5173"),
        "the forgotten one is first"
    );
    window.set_question(Question::Develop);
    screen.picture("develop-end-question");
    screen.key(Key::Return);
    assert_eq!(window.get_question(), Question::None);
    ui.set_search("8080".into());
    ui.invoke_searched("8080".into());
    assert_eq!(ui.get_ports_note(), "Nobody holds port 8080.");
    ui.set_search("".into());

    ui.invoke_choose(1);
    screen.picture("develop-projects-start");
    let kind = again("node_modules", &["package.json".into()]).expect("known");
    let built = |name: &str, size, days| headroom_win::Built {
        path: PathBuf::from(format!(r"C:\Code\{name}\node_modules")),
        kind,
        size,
        days,
    };
    told(Told::Projects(Some(headroom_win::Projects {
        built: vec![
            built("old-shop", 1_900 << 20, 150),
            built("my-app", 1_200 << 20, 0),
        ],
        git: vec![
            (
                r"C:\Code\my-app".into(),
                Some(Work {
                    files: 2,
                    commits: 4,
                    ..Work::default()
                }),
            ),
            (
                r"C:\Code\notes-tool".into(),
                Some(Work {
                    nowhere: true,
                    ..Work::default()
                }),
            ),
            (r"C:\Code\old-shop".into(), Some(Work::default())),
        ],
        caches: { headroom_core::develop::CACHES.iter() }
            .filter(|c| ["npm", "Cargo"].contains(&c.tool))
            .map(|c| (c, PathBuf::from(r"C:\Sample"), 900 << 20))
            .collect(),
    })));
    assert_eq!(
        ui.get_caches_note(),
        "1.8 GB of downloads that your tools keep"
    );
    assert!(ui.get_work_note().starts_with("2 projects"));
    screen.picture("develop-projects");
    ui.invoke_ask_throw(0);
    assert!(ui.get_question().contains("old-shop"));

    ui.invoke_choose(2);
    let entry = |folder: &str, there, twice| Entry {
        folder: folder.into(),
        own: true,
        there,
        twice,
    };
    told(Told::Line(
        vec![
            entry(r"C:\Tools", true, false),
            entry(r"C:\Old tool\bin", false, false),
            entry(r"C:\Tools\", true, true),
        ],
        vec![
            ("git", vec![r"C:\Git\cmd\git.exe".into()]),
            (
                "python",
                vec![r"C:\Python\python.exe".into(), r"C:\Apps\python.exe".into()],
            ),
        ],
    ));
    assert_eq!(ui.get_path().row_count(), 2);
    screen.picture("develop-line");
    ui.invoke_choose(0);
}

fn sample_ahead() -> Vec<headroom_core::foresee::View> {
    use headroom_core::{foresee::View, smooth::Cause};
    let view = |cause, limit, within, value: fn(f64) -> f64, trend| View {
        cause,
        past: (0..31)
            .map(|i| f64::from(i) * 2.0 - 60.0)
            .map(|t| (t, value(t)))
            .collect(),
        limit,
        trend,
        within,
    };
    vec![
        view(
            Cause::Memory,
            0.93,
            Some(16.0),
            |t| 0.81 + (t + 25.0).max(0.0) * 0.002,
            Some((0.86, 0.0045)),
        ),
        view(
            Cause::Drive,
            0.5,
            None,
            |t| 0.04 + 0.03 * (t * 0.7).sin(),
            None,
        ),
        view(
            Cause::Heat,
            0.9,
            None,
            |t| 0.42 + t * 0.001,
            Some((0.42, 0.001)),
        ),
        view(
            Cause::Processor,
            0.9,
            None,
            |t| {
                if (-45.0..-20.0).contains(&t) {
                    0.95
                } else {
                    0.2
                }
            },
            None,
        ),
    ]
}

fn protecting(app: &Controller, window: &Main, screen: &Screen) {
    let (asks, heard) = std::sync::mpsc::channel();
    app.listen(asks);
    let rules = || {
        let all = heard.try_iter().filter_map(|ask| match ask {
            Ask::Order(Order::Rules(rules)) => Some(rules),
            _ => None,
        });
        all.last()
    };
    let first = rules().expect("told at once");
    assert!(first.on && first.protected.is_empty(), "on at first");
    let mut readings = fake(63, false);
    readings.changes = Some(vec![]);
    app.show_readings(window, readings);
    window.set_page(Page::Apps);
    screen.settle();
    window
        .global::<Changes>()
        .invoke_protect("sample browser".into());
    assert_eq!(settings::load().protected, ["sample browser"]);
    assert_eq!(rules().expect("told").protected, ["sample browser"]);
    assert!(window.get_apps().row_data(0).expect("an app").protected);
    screen.settle();
    // Its Calm button does nothing now.
    screen.click(931.0, 256.0);
    assert!(
        heard
            .try_iter()
            .all(|ask| !matches!(ask, Ask::Order(Order::Calm(_))))
    );
    window.global::<Options>().invoke_choose_automatic(false);
    assert!(!rules().expect("told").on, "one press stops it");
    window.invoke_reset_settings();
    let reset = rules().expect("told");
    assert!(reset.on, "reset is like the first start");
    assert_eq!(
        reset.protected,
        ["sample browser"],
        "but keeps the protection"
    );
    window
        .global::<Options>()
        .invoke_unprotect("sample browser".into());
    assert!(settings::load().protected.is_empty());
    own_rules(app, window, screen, &heard);
    app.stop_listening();
}

/// The rule for one app, the app that goes first, the filters, and "it is slow right now".
fn own_rules(
    app: &Controller,
    window: &Main,
    screen: &Screen,
    heard: &std::sync::mpsc::Receiver<Ask>,
) {
    let orders = || -> Vec<Order> {
        let order = |ask| match ask {
            Ask::Order(order) => Some(order),
            Ask::Wish(_) | Ask::Front(..) | Ask::Troubles(..) | Ask::End => None,
        };
        heard.try_iter().filter_map(order).collect()
    };
    let show = |answer: Option<&str>, first: Option<&str>| {
        let mut readings = fake(63, false);
        readings.changes = Some(vec![]);
        readings.answer = answer.map(String::from);
        readings.first = first.map(String::from);
        app.show_readings(window, readings);
    };
    show(None, None);
    let page = window.global::<OneApp>();
    page.invoke_look("sample browser".into());
    orders();
    page.invoke_choose_rule(1);
    let told = orders();
    let Some(Order::Rules(rules)) = told.last() else {
        panic!("not told: {told:?}");
    };
    assert_eq!(rules.pausing, ["sample browser"]);
    assert_eq!(page.get_rule(), 1);
    screen.settle();
    screen.picture("one-app-rule");
    page.invoke_choose_rule(2);
    let own = settings::load();
    assert!(own.pausing.is_empty(), "one rule for one app");
    assert_eq!(own.protected, ["sample browser"]);
    page.invoke_choose_rule(0);
    assert!(settings::load().protected.is_empty());
    orders();

    page.invoke_go_first();
    assert_eq!(orders(), [Order::First(Some("sample browser".into()))]);
    show(None, Some("sample browser"));
    page.invoke_look("sample browser".into());
    assert!(page.get_first());
    page.invoke_go_first();
    assert_eq!(orders(), [Order::First(None)]);

    page.invoke_tell();
    assert_eq!(orders(), [Order::Tell(Some("sample browser".into()))]);
    let mut readings = fake(64, false);
    readings.waits = Some("sample browser".into());
    app.show_readings(window, readings);
    page.invoke_look("sample browser".into());
    assert!(page.get_waits());
    screen.picture("one-app-waits");
    page.invoke_tell();
    assert_eq!(orders(), [Order::Tell(None)]);
    let mut readings = fake(65, false);
    readings.done = Some("Sample browser seems done.".into());
    app.show_readings(window, readings);
    app.say_done(window, |_, _| {
        panic!("the window is open, so it says it there")
    });
    app.say_done(window, |_, _| panic!("only once"));

    window.set_page(Page::Apps);
    let all = window.get_apps().row_count();
    window.set_apps_only(3);
    window.invoke_searched("".into());
    assert_eq!(window.get_apps().row_count(), 0, "nothing is protected");
    screen.settle();
    screen.picture("apps-filter-empty");
    window.set_apps_only(1);
    window.invoke_searched("".into());
    assert!(window.get_apps().row_count() < all, "only busy ones");
    screen.settle();
    screen.picture("apps-filter");
    window.set_apps_only(0);
    window.invoke_searched("".into());
    assert_eq!(window.get_apps().row_count(), all);

    window.invoke_menu_asked("slownow".into());
    window.invoke_menu_asked("calm:sample mail".into());
    window.invoke_menu_asked("first:".into());
    window.invoke_menu_asked("nonsense:x".into());
    window.invoke_menu_asked("open".into());
    assert!(window.window().is_visible(), "another program is in front");
    assert_eq!(
        orders(),
        [
            Order::SlowNow,
            Order::Calm("sample mail".into()),
            Order::First(None)
        ]
    );
    let dog = window.global::<Watchdog>();
    dog.invoke_seen("a text".into());
    dog.invoke_decide_stuck(true);
    assert_eq!(orders(), [Order::Seen("a text".into()), Order::Stuck(true)]);
    window.invoke_menu_asked("careful".into());
    assert!(app.help_state().1, "automatic help rests");
    assert!(
        matches!(&orders()[..], [Order::Rules(rules), Order::UndoAll] if !rules.on),
        "it rests and takes everything back"
    );
    window.invoke_menu_asked("resume".into());
    assert!(!app.help_state().1);
    // What was asked with a key while the window is closed is answered with a message under its own name.
    window.hide().expect("hidden");
    app.say_soon("Free memory", "1.0 GB came back.".into());
    let heard = Cell::new(false);
    app.say_answer(window, |about, _| {
        heard.set(about == "Free memory");
        true
    });
    assert!(heard.get());
    window.show().expect("shown");
    show(Some("Held up by full memory."), None);
    app.say_answer(window, |_, _| panic!("the window is open"));
    app.say_answer(window, |_, _| panic!("and it is said once"));
}

fn blind_test(app: &Controller, window: &Main, screen: &Screen) {
    window.set_page(Page::Trial);
    screen.settle();
    let trial = window.global::<Trial>();
    trial.invoke_begin();
    assert_eq!(trial.get_phase(), TrialPhase::Running);
    trial.invoke_answer(0);
    assert_eq!(trial.get_round(), 1, "no answer before both runs are over");
    trial.invoke_stop();
    assert_eq!(trial.get_phase(), TrialPhase::Start);
    answer_all(app, window, [0, 2, 1, 1, 0, 0]);
    assert_eq!(trial.get_phase(), TrialPhase::Result);
    assert_eq!(trial.get_title(), "5 of 6 right");
    let file = settings::folder().expect("folder").join("blind-test.csv");
    let text = std::fs::read_to_string(file).expect("saved");
    assert!(text.starts_with("test,round,"));
    assert_eq!(text.lines().count() % 6, 1, "one heading, six lines a test");
    trial.invoke_begin();
    window.set_page(Page::Home);
    screen.settle();
    assert_eq!(trial.get_phase(), TrialPhase::Start, "leaving stops it");
}

/// Home to cause to Calm to "did it help", with the real buttons where they matter.
fn checks_and_fixes(app: &Controller, window: &Main, screen: &Screen) {
    let (asks, heard) = std::sync::mpsc::channel();
    app.listen(asks);
    let orders = || -> Vec<Order> {
        let order = |ask| match ask {
            Ask::Order(Order::Rules(_))
            | Ask::Wish(_)
            | Ask::Front(..)
            | Ask::Troubles(..)
            | Ask::End => None,
            Ask::Order(order) => Some(order),
        };
        heard.try_iter().filter_map(order).collect()
    };
    let mut readings = fake(60, false);
    readings.changes = Some(vec![]);
    app.show_readings(window, readings);
    let doctor = window.global::<Doctor>();
    window.set_page(Page::Fix);
    screen.settle();
    doctor.invoke_run(0);
    assert_eq!(doctor.get_phase(), Phase::Running);
    app.show_news(window, done(slow_look(267.0)));
    assert_eq!(
        doctor.get_title(),
        "Sample browser is keeping the processor busy"
    );
    assert_eq!(
        (doctor.get_sure().as_str(), doctor.get_button().as_str()),
        ("Sure. The readings prove it.", "Slow Sample browser down")
    );
    assert!(doctor.get_compared().is_empty());

    // Calm is one order, followed by a second look.
    doctor.invoke_act();
    assert_eq!(orders(), [Order::Calm("sample browser".into())]);
    assert_eq!(doctor.get_phase(), Phase::Running);
    let mut readings = fake(61, false);
    readings.changes = Some(made_up_history());
    app.show_readings(window, readings);
    app.show_news(window, done(slow_look(122.0)));
    assert!(
        doctor
            .get_compared()
            .contains("267 ms before and takes 122 ms now")
    );
    assert!(doctor.get_ask_helped() && doctor.get_button().is_empty());
    screen.picture("fix-after");
    doctor.invoke_helped(false);
    assert_eq!(orders(), [Order::Undo(6)], "No means undo");
    assert!(!doctor.get_ask_helped());

    // A refused Calm is not praised.
    let mut readings = fake(62, false);
    readings.changes = Some(vec![]);
    app.show_readings(window, readings);
    doctor.invoke_run(0);
    app.show_news(window, done(slow_look(267.0)));
    doctor.invoke_act();
    app.show_news(window, done(slow_look(100.0)));
    assert!(doctor.get_compared().contains("nothing to compare"));
    assert!(!doctor.get_ask_helped());

    // Cancel goes back, and a topic opens on a click.
    doctor.invoke_run(1);
    doctor.invoke_stop();
    assert_eq!(doctor.get_phase(), Phase::Start);
    window.global::<Tools>().invoke_searched("mic".into());
    assert_eq!(doctor.get_topics().row_count(), 1);
    window.global::<Tools>().invoke_searched("".into());
    app.stop_listening();
}

fn own_look_and_shape(window: &Main) {
    let options = window.global::<Options>();
    window.invoke_choose_look(5);
    assert!(options.get_own_look());
    options.invoke_type_background("no colour".into());
    assert_eq!(settings::load().background, "#1E2A38");
    options.invoke_type_background("#F7D9E3".into());
    let tokens = window.global::<Tokens>();
    assert_eq!(tokens.get_c().canvas, look::color(0xF7D9E3));
    assert!(!tokens.get_dark());
    let usual = tokens.get_s4();
    options.invoke_choose_spacing(0);
    options.invoke_choose_corners(3);
    assert!(tokens.get_s4() < usual && tokens.get_r2() > 8.0);
    assert_eq!(settings::load().spacing, 75);
    options.invoke_choose_spacing(1);
    options.invoke_choose_corners(0);
    window.invoke_choose_look(2);

    // Deleting the record without one stops it and says so, and touches nothing else.
    options.invoke_choose_remembering(true);
    assert!(options.get_remembering() && settings::load().remember_switches);
    options.invoke_delete_record();
    assert!(!options.get_remembering() && !settings::load().remember_switches);
}

fn seldom_messages(app: &Controller, window: &Main) {
    let sent = Cell::new(0);
    let look = |answer: bool| {
        app.send_notice(window, |_, _| {
            sent.set(sent.get() + 1);
            answer
        });
    };
    window.invoke_health_known("healthy unhealthy".into());
    look(true);
    assert_eq!(sent.get(), 0, "no message while the window is open");
    window.hide().expect("hidden");
    look(false);
    assert_eq!(sent.get(), 1);
    assert!(settings::load().told.is_empty(), "refused does not count");
    look(true);
    look(true);
    assert_eq!(sent.get(), 2, "one a day");
    assert_eq!(settings::load().told.len(), 1);
    window.invoke_health_known("healthy healthy".into());
    a_newer_headroom_is_told_once(app, window);
    window.show().expect("shown");
}

/// The window is hidden here.
fn a_newer_headroom_is_told_once(app: &Controller, window: &Main) {
    let said = |answer: bool| {
        let mut all = String::new();
        app.send_notice(window, |title, text| {
            all = format!("{title}|{text}");
            answer
        });
        all
    };
    let home = window.global::<crate::ui::Report>();
    assert_eq!(said(true), "", "nothing is newer");
    crate::letters::pretend_newer(Some(("9.9.9", "Better answers")));
    let whole = "A new version of Headroom is ready|Better answers. Click here, then press Get it. Your settings stay.";
    assert_eq!(said(false), whole);
    assert_eq!(
        home.get_newer(),
        "9.9.9",
        "the line on Home comes by itself"
    );
    assert!(
        settings::load().told_newer.is_empty(),
        "refused, so it comes again"
    );
    assert_eq!(said(true), whole, "also when another message came today");
    assert_eq!(settings::load().told_newer, "9.9.9");
    assert_eq!(said(true), "", "once for each version");
    window.set_page(Page::Settings);
    window.invoke_menu_asked("message".into());
    assert_eq!(window.get_page(), Page::Home, "a click leads to the button");
    window.hide().expect("hidden");
    crate::letters::pretend_newer(Some(("9.9.10", "")));
    assert_eq!(said(true), "", "one a day");
    let options = window.global::<Options>();
    let place = notices_place();
    options.invoke_choose_message(place, false);
    assert!(
        settings::load()
            .muted
            .contains(&headroom_core::notices::Notice::Newer)
    );
    options.invoke_choose_message(place, true);
    crate::letters::pretend_newer(None);
    assert_eq!(said(true), "");
    assert_eq!(home.get_newer(), "", "and goes again");
}

fn notices_place() -> i32 {
    use headroom_core::notices::Notice;
    let place = Notice::ALL.iter().position(|n| *n == Notice::Newer);
    place.expect("in the list") as i32
}

fn tour() {
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, Settings::default());
    app.show(&window);
    screen.size(960.0, 640.0, 1.0);
    screen.settle();
    assert_eq!(window.get_tour(), 0, "a first start asks");
    assert!(
        !settings::load().rules().on,
        "nothing happens by itself before the answers"
    );
    screen.click(60.0, 130.0);
    assert_eq!(
        window.get_page(),
        Page::Home,
        "the page behind takes no clicks"
    );
    // Enter on the main button goes to the end at once, so everything else is walked to with Tab.
    let back = |times| {
        for _ in 0..times {
            screen.key(Key::Backtab);
        }
    };
    assert!(
        window.global::<Options>().get_automatic(),
        "chosen beforehand, and shown"
    );
    // Colours and text size are one step aside, and lead back.
    back(2);
    screen.key(Key::Return);
    assert_eq!(window.get_tour(), 1);
    back(1);
    screen.key(Key::Return);
    assert!(settings::load().coder && settings::load().advanced);
    screen.picture("setup-code");
    screen.key(Key::Tab);
    screen.key(Key::Return);
    assert_eq!(window.get_tour(), 0);
    assert!(
        !settings::load().open_early,
        "opening apps early needs a yes of its own"
    );
    window.set_tour(-1);
    window.set_tour(0);
    screen.settle();
    // What the laptop is used for: the main button, back, the switch for help, browsing, code.
    screen.key(Key::Return);
    screen.settle();
    assert_eq!(window.get_tour(), 2);
    back(2);
    screen.key(Key::Return);
    assert!(!settings::load().automatic, "chosen with the keyboard");
    screen.key(Key::Return);
    assert!(settings::load().automatic && !settings::load().rules().on);
    back(2);
    screen.key(Key::Return);
    let now = settings::load();
    assert!(now.uses[3] && !now.uses[4] && now.coder, "code");
    screen.picture("setup-uses");
    (0..4).for_each(|_| screen.key(Key::Tab));
    screen.key(Key::Return);
    screen.settle();
    // What is sent. The switch is on, but nothing counts before the page is finished, and a no stays a no.
    assert_eq!(window.get_tour(), 3);
    assert!(!settings::load().sharing && settings::load().log_number.is_empty());
    screen.picture("setup-sending");
    // Back past the other buttons to the switch.
    back(4);
    screen.key(Key::Return);
    screen.settle();
    screen.picture("setup-sending-off");
    screen.key(Key::Return);
    screen.settle();
    let now = settings::load();
    assert!(
        !now.sharing && now.log_number.is_empty(),
        "not finished yet"
    );
    (0..4).for_each(|_| screen.key(Key::Tab));
    // The first answer is on its way.
    screen.key(Key::Return);
    assert_eq!(window.get_tour(), -1);
    assert_eq!(window.get_page(), Page::Whole, "it looks at once");
    assert!(settings::load().toured, "it is not shown again");
    assert!(settings::load().rules().on, "and it helps, as was shown");
    let now = settings::load();
    assert!(now.sharing && now.log_number.len() == 36, "left on");
    // Later leads to the page that shows what is shared, and does not agree to help.
    window.set_tour(0);
    screen.settle();
    back(1);
    screen.key(Key::Return);
    screen.settle();
    assert_eq!(window.get_tour(), 3);
    assert!(!settings::load().automatic);
    window.global::<Options>().invoke_choose_automatic(true);
    // Seen again after a no, the switch is off and stays off.
    window.global::<Options>().invoke_choose_sharing(false);
    window.set_tour(3);
    screen.settle();
    screen.key(Key::Return);
    assert_eq!(window.get_tour(), -1);
    assert!(!settings::load().sharing, "a no stays a no");
    window.set_tour(0);
    screen.settle();
    screen.key(Key::Escape);
    assert_eq!(window.get_tour(), -1, "Esc skips it");
    window.hide().expect("hidden");
    // Whoever goes away with Esc has not agreed to help.
    let window = Main::new().expect("window");
    let _screen = Screen::newest();
    let _app = Controller::new(&window, Settings::default());
    window.invoke_tour_done(1);
    let now = settings::load();
    assert!(now.toured && !now.automatic);
}

fn keys_and_clicks() {
    let tab = || SharedString::from(Key::Tab);
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, toured());
    app.show(&window);
    screen.size(960.0, 640.0, 1.0);
    feed(&app, &window, 1..60, false);
    screen.settle();
    assert!(window.get_apps().row_count() > 5, "apps are listed");
    assert!(window.get_error().is_empty());

    // Tab goes down the sidebar, from its Close button. Enter opens.
    for _ in 0..3 {
        screen.key(tab());
    }
    screen.picture("focus-ring");
    screen.key(Key::Return);
    assert_eq!(
        window.get_page(),
        Page::Storage,
        "Tab three times, then Enter, opens Storage"
    );
    screen.key(tab());
    screen.key(" ");
    assert_eq!(window.get_page(), Page::Battery, "Space works like Enter");

    // Ctrl+B closes and opens the sidebar.
    for closed in [true, false] {
        screen.0.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        screen.key("b");
        screen.0.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        assert_eq!(window.get_closed_chosen(), closed);
    }
    screen.settle();

    // Ctrl+F goes to the search box from any page, and typing filters.
    screen.0.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    screen.key("f");
    screen.0.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    screen.settle();
    assert_eq!(window.get_page(), Page::Apps);
    screen.key("~");
    assert_eq!(
        window.get_search(),
        "~",
        "Ctrl+F puts the cursor in the search box"
    );
    assert_eq!(window.get_apps().row_count(), 0);
    screen.key(Key::Escape);
    assert_eq!(window.get_search(), "", "Esc clears the search");

    // Somebody types into the Ask box and goes to another page. The keyboard must not stay behind with the box.
    let control = |key: &str| {
        screen.0.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        screen.key(key);
        screen.0.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        screen.settle();
    };
    control("k");
    assert_eq!(window.get_page(), Page::Home);
    screen.key("~");
    let talk = window.global::<Talk>();
    assert_eq!(
        talk.get_text(),
        "~",
        "Ctrl+K puts the cursor in the Ask box"
    );
    window.set_page(Page::Network);
    screen.settle();
    control("3");
    assert_eq!(window.get_page(), Page::Storage, "keys work after typing");
    talk.set_text("".into());
    window.set_page(Page::Apps);
    screen.settle();
    assert!(window.get_apps().row_count() > 5);

    // The risky dialog: Enter picks Cancel, Esc closes, and nothing behind it reacts.
    window.invoke_choose_advanced(true);
    window.set_page(Page::Settings);
    for close in [Key::Return, Key::Escape] {
        window.set_question(Question::Reset);
        screen.settle();
        screen.click(60.0, 64.0);
        assert_eq!(
            window.get_page(),
            Page::Settings,
            "clicks behind a dialog do nothing"
        );
        screen.key(close);
        assert_eq!(window.get_question(), Question::None);
        assert!(window.get_advanced(), "nothing was reset");
    }
    // Keyboard cannot leave the dialog. Two buttons, so Tab once then Enter is "Reset settings".
    window.set_question(Question::Reset);
    screen.settle();
    screen.key(tab());
    screen.key(Key::Return);
    assert_eq!(window.get_question(), Question::None);
    assert_eq!(
        window.get_page(),
        Page::Settings,
        "Tab stayed inside the dialog"
    );
    assert!(!window.get_advanced(), "reset happened");
    assert!(!settings::load().advanced);
    window.invoke_undo_reset();
    assert!(
        window.get_advanced() && settings::load().advanced,
        "undo brought it back"
    );

    window.invoke_choose_look(2);
    screen.settle();
    assert_eq!(settings::load().look, Look::Ink);

    // Own colour: typed codes are checked, kept readable, and wrong ones change nothing.
    window.invoke_type_accent("#0b57b8".into());
    assert_eq!(settings::load().accent, "#0B57B8");
    assert!(window.get_accent_note().starts_with("Shown as #"));
    window.invoke_type_accent("blue".into());
    assert_eq!(settings::load().accent, "#0B57B8");
    assert!(window.get_toast().contains("Nothing was changed"));

    // Loading a file: a wrong one changes nothing, a right one can be undone.
    window.invoke_settings_read("something = 1".into());
    assert_eq!(settings::load().look, Look::Ink);
    window.invoke_settings_read("look = \"pulse\"\ntext_size = 115".into());
    assert_eq!(settings::load().look, Look::Pulse);
    window.invoke_undo_reset();
    assert_eq!(settings::load().look, Look::Ink);
    window.invoke_choose_side(true);
    screen.settle();
    screen.click(900.0, 64.0);
    assert_eq!(
        window.get_page(),
        Page::Home,
        "the sidebar works on the right"
    );
    window.invoke_choose_side(false);
    screen.settle();
    own_look_and_shape(&window);
    seldom_messages(&app, &window);

    // Mouse: the sidebar, and the hover text of a chart.
    screen.click(60.0, 64.0);
    assert_eq!(window.get_page(), Page::Home);
    screen.point(5.0, 400.0);
    let top = screen.draw();
    let moved = |screen: &Screen| {
        screen
            .draw()
            .iter()
            .zip(&top)
            .filter(|(a, b)| a != b)
            .count()
            > 5_000
    };
    screen.key(Key::End);
    assert!(moved(&screen), "End scrolls Home to the bottom");
    screen.picture("home-scrolled");
    screen.key(Key::Home);
    assert!(!moved(&screen), "Home goes back to the top");
    chart_controls(&window, &screen);
    receipt(&app, &window, &screen);
    calm_and_undo(&app, &window, &screen);
    checks_and_fixes(&app, &window, &screen);
    protecting(&app, &window, &screen);
    blind_test(&app, &window, &screen);
    files_and_startup(&app, &window, &screen);
    sidebar(&window, &screen);
    tool_pages(&app, &window, &screen);
    living_pages(&app, &window, &screen);

    // The first close explains itself, later ones hide at once.
    screen.0.dispatch_event(WindowEvent::CloseRequested);
    screen.settle();
    assert_eq!(window.get_question(), Question::Closing);
    assert!(window.window().is_visible());
    screen.picture("dialog-closing");
    screen.key(Key::Return);
    assert!(
        !window.window().is_visible(),
        "Keep running hides the window"
    );
    window.show().expect("shown");
    screen.0.dispatch_event(WindowEvent::CloseRequested);
    assert!(!window.window().is_visible());

    let live = window.global::<Live>();
    let beat = live.get_beat();
    feed(&app, &window, 60..61, false);
    assert_eq!(live.get_beat(), beat, "a hidden window is left alone");
}

#[test]
fn screens() {
    slint::platform::set_platform(Box::new(Paper)).expect("first platform");
    // While a test of clicks is being written, the pictures would only take time.
    if std::env::var_os("HEADROOM_CLICKS").is_none() {
        setup_pictures();
        pictures();
    }
    tour();
    keys_and_clicks();
    a_new_startup_app_is_noticed();
    a_hidden_newcomer_is_noticed();
    it_cleans_and_tells_by_itself();
    everything_can_be_opened();
    asking_and_checking();
}

/// The small window with the memory: a click on the icon opens it, Enter frees, Escape closes, and the large one stays shut.
#[test]
fn the_small_window() {
    slint::platform::set_platform(Box::new(Paper)).expect("first platform");
    let window = Main::new().expect("window");
    let large = Screen::newest();
    large.size(1040.0, 900.0, 1.0);
    let app = Controller::new(&window, toured());
    let open = || {
        app.state()
            .borrow()
            .quick
            .as_ref()
            .map(|q| q.window.clone_strong())
    };
    assert!(open().is_none(), "it costs nothing before it is wanted");
    window.invoke_menu_asked("click".into());
    let screen = Screen::newest();
    let quick = open().expect("the small window");
    assert!(!window.window().is_visible(), "only the small one opens");
    assert!(quick.get_room().ends_with(" free"), "{}", quick.get_room());
    // The largest text needs the most room, and has to fit as well.
    for (theme, word, zoom) in [
        (Theme::Paper, "paper", 1.0),
        (Theme::Ink, "ink", 1.0),
        (Theme::Paper, "large", 1.3),
    ] {
        themes(&quick.global::<Tokens>(), theme);
        quick.global::<Tokens>().set_zoom(zoom);
        screen.size(320.0 * zoom, 460.0 * zoom, 1.0);
        screen.picture(&format!("quick-{word}"));
    }
    let tools = window.global::<Tools>();
    screen.key(Key::Return);
    assert!(tools.get_freeing(), "Enter frees memory");
    assert_eq!(quick.get_said(), "Asking the apps in the background.");
    // The longest answer there is.
    let long = headroom_core::programs::freed_text(0, 1200 << 20, Some(100 << 20), true);
    app.show_kit(&window, crate::kit::News::Freed(long.clone(), true));
    for _ in 0..3 {
        screen.settle();
    }
    assert_eq!(quick.get_said().as_str(), long);
    assert!(!quick.get_freeing(), "it can be pressed again");
    screen.picture("quick-freed");
    screen.key(Key::Escape);
    drop(quick);
    large.settle();
    assert!(open().is_none(), "nothing of it stays behind");
    assert!(!window.window().is_visible());

    // The keys open it, and the button in it opens Headroom.
    window.invoke_menu_asked("quick".into());
    open().expect("open again").invoke_open();
    large.settle();
    assert!(open().is_none() && window.window().is_visible());

    // Who wants the large window from the icon gets it.
    window.hide().expect("hidden");
    window.global::<Options>().invoke_choose_quick_click(false);
    window.invoke_menu_asked("click".into());
    assert!(open().is_none() && window.window().is_visible());
}

/// Nothing happens on the laptop, so hardly anything may be painted. This is most of what an open window costs.
#[test]
fn still_pages_are_left_alone() {
    slint::platform::set_platform(Box::new(Paper)).expect("first platform");
    SPARING.set(true);
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, toured());
    window.show().expect("shown");
    screen.size(1040.0, 900.0, 1.0);
    themes(&window.global::<Tokens>(), Theme::Paper);
    feed(&app, &window, 0..60, false);
    watchdog_pictures(&app, &window, &screen);
    past_pictures(&app, &window, &screen);
    screen.size(1040.0, 900.0, 1.0);
    let mut step = 1000;
    let mut look = |name: &str| {
        screen.settle();
        let mut each = Vec::new();
        for _ in 0..6 {
            let mut sum = 0.0;
            step += 1;
            // The same moment again, only the clock goes on and one number moves a little.
            let mut readings = fake(50, false);
            readings.time = f64::from(step) * 2.0;
            readings.processor = Some(0.3 + f64::from(step % 3) * 0.02);
            app.show_readings(&window, readings);
            for _ in 0..4 {
                CLOCK.set(CLOCK.get() + Duration::from_millis(250));
                slint::platform::update_timers_and_animations();
                sum += screen.painted();
            }
            each.push(sum);
        }
        let usual = each.iter().sum::<f64>() / 6.0;
        println!(
            "{name:<16} {:>5.0}% of the window for each reading {each:.2?}",
            usual * 100.0
        );
        (name.to_string(), usual)
    };
    let mut all = Vec::new();
    // Only shown: whatever is measured first, right after the other pictures.
    window.set_page(Page::Report);
    look("report, first");
    for (page, name) in PAGES {
        window.set_page(page);
        all.push(look(name));
    }
    window.set_page(Page::Watchdog);
    for (part, name) in [
        (0, "now"),
        (1, "look back"),
        (2, "learned"),
        (3, "frozen"),
        (4, "results"),
    ] {
        window.global::<Watchdog>().set_part(part);
        all.push(look(name));
    }
    // Those with a moving graph or tiles for each core. Their numbers do change with every reading.
    let moving = [
        "processor",
        "storage",
        "battery",
        "network",
        "one-app",
        "deeper",
    ];
    all.retain(|(name, share)| {
        *share
            > if moving.contains(&name.as_str()) {
                0.9
            } else {
                0.02
            }
    });
    assert!(all.is_empty(), "too much is painted: {all:?}");
}

/// Sentences that ask for something to be done.
fn orders_in_words(app: &Controller, window: &Main, screen: &Screen) {
    let talk = window.global::<Talk>();
    let first = || {
        let answer = talk.get_answers().row_data(0);
        answer.unwrap_or_else(|| panic!("no answer to: {}", talk.get_asked()))
    };
    let (asks, heard) = std::sync::mpsc::channel();
    app.listen(asks);
    let orders = || -> Vec<Order> {
        let order = |ask| match ask {
            Ask::Order(Order::Rules(_) | Order::Hold | Order::Keep(..))
            | Ask::Wish(_)
            | Ask::Front(..)
            | Ask::Troubles(..)
            | Ask::End => None,
            Ask::Order(order) => Some(order),
        };
        heard.try_iter().filter_map(order).collect()
    };
    talk.invoke_ask("let sample browser go first".into());
    assert!(
        first().done && first().undo,
        "done at once, with a way back"
    );
    assert_eq!(orders(), [Order::First(Some("sample browser".into()))]);
    screen.picture("home-order-done");
    talk.invoke_ask("undo that".into());
    assert!(!first().done);
    assert_eq!(orders(), [Order::First(None)]);

    // The same for another app, in three words.
    talk.invoke_ask("tell me when sample music is done".into());
    talk.invoke_ask("and sample browser?".into());
    assert_eq!(
        orders(),
        [
            Order::Tell(Some("sample music".into())),
            Order::Tell(Some("sample browser".into()))
        ]
    );

    // What could disturb waits for a click.
    talk.invoke_ask("pause sample music".into());
    assert!(!first().done && orders().is_empty());
    talk.invoke_press(0);
    assert_eq!(orders(), [Order::Pause("sample music".into())]);

    // Several things are one plan, with one button and one way back.
    talk.invoke_ask("let sample browser go first and pause sample music and free memory".into());
    assert_eq!(first().steps.row_count(), 3);
    assert!(orders().is_empty());
    screen.picture("home-plan");
    talk.invoke_press(0);
    assert!(first().done && first().steps.iter().all(|s| s.done));
    assert_eq!(orders().len(), 2);
    screen.picture("home-plan-done");
    talk.invoke_press(0);
    assert_eq!(
        orders(),
        [Order::Wake("sample music".into()), Order::First(None),],
        "the last thing goes back first"
    );
    talk.invoke_ask("get ready for a game".into());
    assert!(first().steps.row_count() > 0);

    // A rule from one sentence.
    let rules = || app.state().borrow().settings.own_rules.len();
    let before = rules();
    talk.invoke_ask("from 10 pm to 7 am send no messages".into());
    assert_eq!(
        (first().button.as_str(), rules()),
        ("Add this rule", before)
    );
    screen.picture("home-rule");
    talk.invoke_press(0);
    assert_eq!((first().button.as_str(), rules()), ("Undo", before + 1));
    talk.invoke_press(0);
    assert_eq!(rules(), before);

    // What a word means, how something is done, and a list that is read at that moment.
    talk.invoke_ask("what is ram".into());
    assert_eq!(first().title, "Memory (RAM)");
    talk.invoke_ask("how do i take a screenshot".into());
    assert_eq!(first().title, "Take a screenshot");
    screen.picture("home-how");
    talk.invoke_ask("which devices are in my wifi".into());
    assert!(first().busy, "{}", first().title);
    screen.picture("home-reading");
    let read = headroom_core::reply::Reply {
        title: "Devices nearby: 2".into(),
        text: "Those this laptop talked to in the same network. Read just now.".into(),
        bars: ["192.168.1.1", "192.168.1.7"]
            .map(|name| headroom_core::reply::Bar {
                name: name.into(),
                value: "00-00-5E-00-53-01".into(),
                share: -1.0,
            })
            .to_vec(),
        ..headroom_core::reply::Reply::default()
    };
    app.show_listed(window, "programs", read.clone());
    assert!(first().busy, "the answer to another question");
    app.show_listed(window, "neighbours", read);
    assert!(!first().busy);
    screen.picture("home-listed");

    // The volume is not really turned in a test. The laptop says how it was.
    talk.invoke_ask("turn the volume down".into());
    app.show_turned(window, headroom_core::reply::Knob::Volume, Some((60, 40)));
    assert_eq!(
        (first().title.as_str(), first().button.as_str()),
        ("Volume: 40%", "Undo")
    );
    screen.picture("home-volume");
    talk.invoke_press(0);
    app.show_turned(window, headroom_core::reply::Knob::Volume, Some((40, 60)));
    assert_eq!(
        (first().title.as_str(), first().button.as_str()),
        ("Volume: 60%", "Undo"),
        "the card follows the way back"
    );
    orders();
}

/// Questions in own words, and the check of the whole laptop, with made up readings.
fn asking_and_checking() {
    use crate::whole::Piece;
    use headroom_core::{begin::Known, deep::Inside, safety::Guarding};
    let window = Main::new().expect("window");
    let screen = Screen::newest();
    let app = Controller::new(&window, toured());
    window.show().expect("shown");
    screen.size(1040.0, 900.0, 1.0);
    themes(&window.global::<Tokens>(), Theme::Paper);
    feed(&app, &window, 0..20, false);
    window.set_page(Page::Battery);
    screen.settle();
    screen.0.dispatch_event(WindowEvent::KeyPressed {
        text: Key::Control.into(),
    });
    screen.key("k");
    screen.0.dispatch_event(WindowEvent::KeyReleased {
        text: Key::Control.into(),
    });
    screen.settle();
    assert_eq!(window.get_page(), Page::Home);
    for letter in "what is using my memory".chars() {
        screen.key(letter.to_string());
    }
    screen.key(Key::Return);
    let talk = window.global::<Talk>();
    assert_eq!(talk.get_answers().row_count(), 1);
    let first = talk.get_answers().row_data(0).expect("answer");
    assert!(first.title.contains(" GB"), "{}", first.title);
    assert!(first.bars.row_count() > 2);
    screen.picture("home-asked");
    screen.size(480.0, 900.0, 1.0);
    screen.picture("home-asked-narrow");
    screen.size(1040.0, 900.0, 1.0);

    // Two wishes at once, and one that is dangerous.
    talk.invoke_ask("no sound and how much space do i have".into());
    assert_eq!(talk.get_answers().row_count(), 2);
    screen.picture("home-asked-two");
    talk.invoke_ask("my battery is swollen".into());
    assert!(talk.get_answers().row_data(0).expect("answer").urgent);
    screen.picture("home-asked-danger");

    // Memory is asked for at once, because it changes nothing else.
    talk.invoke_ask("free memory".into());
    assert!(talk.get_answers().row_data(0).expect("answer").done);
    talk.invoke_close();
    assert_eq!(talk.get_answers().row_count(), 0);

    // Something Windows can do is found by its meaning. Nothing is pressed: that would open or change Windows.
    talk.invoke_ask("how do i turn off the touchpad".into());
    let first = talk.get_answers().row_data(0).expect("answer");
    assert_eq!(
        (first.title.as_str(), first.button.as_str()),
        ("Touchpad", "Open in Windows")
    );
    talk.invoke_ask("turn on dark mode".into());
    let first = talk.get_answers().row_data(0).expect("answer");
    assert_eq!(first.title, "Dark mode");
    assert!(first.button.starts_with("Switch it "), "{}", first.button);
    assert!(talk.get_found().row_count() > 0);
    screen.picture("home-asked-found");
    talk.invoke_close();
    assert_eq!(talk.get_found().row_count(), 0);

    orders_in_words(&app, &window, &screen);

    // What it was not sure about is learned when somebody chooses.
    let vague = [
        "it is acting up",
        "do the thing",
        "weird thing on it",
        "help me with this",
    ];
    let asked = vague.into_iter().find(|text| {
        talk.invoke_ask((*text).into());
        talk.get_others().row_count() > 0
    });
    let asked = asked.expect("one of them is unclear");
    screen.picture("home-asked-unsure");
    talk.invoke_meant(0);
    assert!(!talk.get_unsure() && talk.get_answers().row_count() == 1);
    assert_eq!(talk.get_others().row_count(), 0);
    let learned = app.state().borrow().asking.learned.clone();
    assert!(learned.is_some_and(|l| l.times() == 1), "{asked}");

    // A question that leads to a check leads there.
    talk.invoke_ask("check my whole laptop".into());
    talk.invoke_press(0);
    assert_eq!(window.get_page(), Page::Whole);
    let ui = window.global::<Whole>();
    assert!(ui.get_running() && !ui.get_ready());
    screen.picture("whole-running");
    let dark = |ui: &Whole| ui.get_keys().iter().filter(|k| !k.looked).count();
    // Nothing may be shown as checked before its reading is there.
    let before = dark(&ui);
    assert!(before >= 10, "{before} dark keys");
    let number = app.state().borrow().whole.number;
    app.whole_piece(&window, number + 1, Piece::Internet(None));
    assert_eq!(dark(&ui), before, "news of another check");
    let safe = Guarding {
        guards: Some(vec!["Microsoft Defender Antivirus".into()]),
        remote: Some(true),
        asks: Some(true),
        ..Guarding::default()
    };
    app.whole_piece(&window, number, Piece::Safety(Box::new(safe)));
    assert!(dark(&ui) < before && ui.get_running());
    screen.picture("whole-half");
    let inside = Inside {
        memory: 8 << 30,
        slow_drive: Some(true),
        guards: Some(vec!["Microsoft Defender Antivirus".into()]),
        free: Some((9 << 30, 200 << 30)),
        ..Inside::default()
    };
    let known = Known {
        broken: Some(0),
        ..Known::default()
    };
    app.whole_piece(
        &window,
        number,
        Piece::Inside(Box::new(known), Box::new(inside)),
    );
    let way = internet::Way {
        connected: Some(true),
        ..internet::Way::default()
    };
    app.whole_piece(
        &window,
        number,
        Piece::Internet(Some(Box::new(internet::answer(&way)))),
    );
    assert!(ui.get_ready() && !ui.get_running());
    assert_eq!(dark(&ui), 0);
    assert!(ui.get_first().row_count() > 1);
    assert!(ui.get_report().contains("Remote Desktop"));
    for (theme, word) in [
        (Theme::Paper, "paper"),
        (Theme::Ink, "ink"),
        (Theme::Contrast, "contrast"),
    ] {
        themes(&window.global::<Tokens>(), theme);
        screen.picture(&format!("whole-done-{word}"));
    }
    themes(&window.global::<Tokens>(), Theme::Paper);
    screen.size(480.0, 900.0, 1.0);
    screen.picture("whole-done-narrow");
    screen.size(1040.0, 900.0, 1.0);
    // Every part opens, and every button leads away from this page or into Windows.
    for part in 0..ui.get_parts().row_count() {
        ui.set_open(part as i32);
        screen.picture(&format!("whole-part-{part}"));
    }
    ui.invoke_key(0);
    assert_eq!(ui.get_open(), 0);
    let hard = ui
        .get_first()
        .iter()
        .position(|f| f.name == "Windows drive");
    let hard = hard.expect("a slow drive is worth doing");
    assert!(!ui.get_first().row_data(hard).expect("row").text.is_empty());
    let again = ui.get_first().row_count();
    ui.invoke_start();
    assert!(ui.get_running() && again > 0);
    ui.invoke_stop();
    assert!(!ui.get_running());
    window.hide().expect("hidden");
}

fn slint_files() -> Vec<(String, String)> {
    let ui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui");
    ["", "components", "screens"]
        .iter()
        .flat_map(|folder| fs::read_dir(ui.join(folder)).expect("folder"))
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "slint"))
        .map(|path| {
            let text = fs::read_to_string(&path).expect("text");
            (
                path.file_name().expect("name").to_string_lossy().into(),
                text,
            )
        })
        .collect()
}

/// Screens may only use tokens: no loose colours, and no sizes except 0 and the icon pen width.
#[test]
fn no_loose_values_outside_the_tokens() {
    for (name, text) in slint_files() {
        if name == "tokens.slint" {
            continue;
        }
        for line in text.lines() {
            assert!(!line.contains('#'), "loose colour in {name}: {line}");
            let pen = line.trim_start().starts_with("stroke-width:");
            let sizes = line.match_indices("px").filter(|(at, _)| {
                let before = line[..*at].trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
                let number = &line[before.len()..*at];
                !number.is_empty() && number != "0"
            });
            assert!(pen || sizes.count() == 0, "loose size in {name}: {line}");
        }
    }
}

#[test]
fn colours_match_the_design_plan() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let plan = fs::read_to_string(root.join("../../DESIGN.md")).expect("plan");
    let tokens = fs::read_to_string(root.join("ui/tokens.slint")).expect("tokens");
    let mut checked = 0;
    for line in plan.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if let [_, role, paper, ink, classic, pulse, _] = cells[..]
            && paper.starts_with('#')
        {
            let role = if role.starts_with("control") {
                "control"
            } else {
                role
            };
            let role = role.split(' ').next().unwrap_or_default();
            let found: Vec<&str> = tokens
                .lines()
                .filter_map(|l| l.trim().strip_prefix(&format!("{role}: ")))
                .filter(|value| value.starts_with('#'))
                .collect();
            let wanted = [paper, ink, classic, pulse].map(|c| format!("{c},"));
            assert_eq!(found, wanted, "{role}");
            checked += 1;
        }
    }
    assert_eq!(checked, 12);
}

/// Nothing is removed here: Windows is never asked in a test.
fn the_apps_that_came_with_windows(window: &Main, screen: &Screen) {
    use headroom_core::extras::extras;
    let choices = window.global::<crate::ui::Choices>();
    let all: Vec<_> = extras().enumerate().map(|(i, e)| (e, i < 5)).collect();
    let stays = headroom_win::Edge {
        there: true,
        may_go: false,
        starts_itself: true,
    };
    assert!(
        !choices.get_extras_shown(),
        "closed until somebody wants it"
    );
    crate::extras::show(window, Some(&all), stays);
    choices.set_extras_shown(true);
    assert_eq!(choices.get_extras().row_count(), 5);
    assert_eq!(choices.get_extras_away().row_count(), all.len() - 5);
    assert!(choices.get_edge().contains("does not force it"));
    screen.picture("extras");
    window.set_question(Question::Extra);
    screen.picture("extras-question");
    screen.key(Key::Return);
    assert_eq!(window.get_question(), Question::None);
    assert_eq!(choices.get_extras_busy(), "", "Enter removes nothing");
    choices.set_away_shown(true);
    screen.picture("extras-away");
    choices.set_away_shown(false);
    crate::extras::show(window, None, headroom_win::Edge::default());
    assert!(choices.get_extras_silent() && choices.get_edge().is_empty());
    screen.picture("extras-silent");
    choices.set_extras_shown(false);
}

/// Made up troubles, of every kind that a card can show.
fn crashes(app: &Controller, window: &Main, screen: &Screen) {
    use headroom_core::records::Whose;
    let ui = window.global::<Crashes>();
    window.set_page(Page::Crashes);
    app.show_troubles(window, &[]);
    assert!(ui.get_known() && ui.get_cases().row_count() == 0);
    assert_eq!(ui.get_headline(), "Nothing went wrong in 30 days");
    screen.picture("crashes-none");
    let now = crate::keeper::now();
    let record = |what, name: &str, hours: u64| Record {
        at: now - hours * 3600 - 60,
        name: name.into(),
        ..Record::new(what)
    };
    let crash = |name: &str, code, part: &str, whose, hours| Record {
        code,
        part: part.into(),
        whose,
        ..record(Trouble::Crash, name, hours)
    };
    let foreign = || Whose::Other("Sample Overlay".into());
    let mut all = vec![
        crash("sample game", 0xc000_0005, "hook.dll", foreign(), 5),
        crash("sample game", 0xc000_0005, "hook.dll", foreign(), 60),
        crash("sample game", 0xc000_0005, "hook.dll", foreign(), 200),
        crash(
            "sample notes",
            0xe06d_7363,
            "kernelbase.dll",
            Whose::Windows,
            30,
        ),
        record(Trouble::Freeze, "sample browser", 100),
        record(Trouble::Freeze, "sample browser", 101),
        Record {
            value: 27_000,
            ..record(Trouble::Firmware, "", 26)
        },
        Record {
            value: 0x9f,
            ..record(Trouble::Sudden, "", 400)
        },
        record(Trouble::Failing, "0", 3),
        record(Trouble::Leak, "sample chat", 9),
    ];
    all.extend((0..8).map(|n| record(Trouble::Update, "Sample update", 20 + n * 24)));
    app.show_troubles(window, &all);
    let first = ui.get_cases().row_data(0).expect("a card");
    assert_eq!(
        (first.app.as_str(), first.sure.as_str()),
        ("Sample game", "Likely")
    );
    assert!(first.answer.contains("Sample Overlay"));
    let line = ui.get_lines().row_data(0).expect("a line");
    assert_eq!(line.name, "A drive says that it is failing");
    assert_eq!(ui.get_moments().row_count(), 12);
    assert_eq!(ui.get_more(), "Show 6 more");
    assert!(ui.get_report().contains("c0000005 in hook.dll"));
    screen.picture("crashes-full");
    screen.point(975.0, 178.0);
    screen.picture("crashes-day");
    screen.point(5.0, 5.0);
    ui.invoke_show_all();
    assert_eq!(ui.get_moments().row_count(), 18);
}
