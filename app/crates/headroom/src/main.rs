#![windows_subsystem = "windows"]

mod account;
mod app;
mod asked;
mod asking;
mod begin;
mod charts;
mod crashes;
mod deeper;
mod develop;
mod diary;
mod did;
mod doctor;
mod emergency;
mod extras;
mod file;
mod found;
mod growth;
mod hands;
mod home;
mod just;
mod keeper;
mod kit;
mod letters;
mod look;
mod mark;
mod nap;
mod network;
mod one_app;
mod options;
mod past;
mod pictures;
mod quick;
mod ready;
mod routines;
mod sampler;
#[cfg(test)]
mod screens;
mod settings;
mod setup;
mod since;
mod status;
mod tasks;
mod tray;
mod trial;
mod watchdog;
mod whole;

use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

use headroom_ui as ui;
use ui::{Gallery, Main};

/// Without memory a program ends at once. This one asks again.
#[global_allocator]
static MEMORY: headroom_win::Patient = headroom_win::Patient;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Asked first, because nobody holds a key until the window is there.
    let shift = headroom_win::shift_held();
    // It works without this too, for example on an old Windows.
    headroom_win::harden();
    settings::note_mistakes();
    let words: Vec<String> = std::env::args().collect();
    let store = headroom_win::packaged();
    headroom_core::store::came_from_store(store);
    match words.get(1).map(String::as_str) {
        Some(
            word @ ("--watch" | "--busy" | "--work" | "--time" | "--open" | "--read" | "--strain"),
        ) => {
            if let (Some(Ok(pid)), Some(Ok(started))) = (
                words.get(2).map(|n| n.parse()),
                words.get(3).map(|n| n.parse()),
            ) {
                match word {
                    "--busy" => {
                        trial::busy(pid, started, words.get(4).is_some_and(|w| w == "calm"))
                    }
                    "--work" => trial::work(pid, started),
                    "--time" => trial::time(pid, started),
                    "--open" => trial::open(pid, started),
                    "--read" => trial::read_drive(pid, started),
                    "--strain" => trial::strain_helper(pid, started),
                    _ => {
                        emergency::wait_for_signal();
                        let crashed = headroom_win::wait_for_end(pid, started);
                        keeper::restore();
                        if crashed {
                            keeper::come_back(started);
                        }
                    }
                }
            }
            return Ok(());
        }
        // Windows installs and removes the one from the Store, and it never has administrator rights.
        Some("--clear" | "--clear-on" | "--clear-off" | "--install" | "--uninstall") if store => {
            std::process::exit(1);
        }
        // Only for the copy in "Program Files" and for the moment in which it is put there. See purge.rs.
        Some("--clear") => {
            headroom_win::lock_down();
            let good = words.len() == 3 && headroom_win::purge_here(&words[2]);
            std::process::exit(i32::from(!good));
        }
        Some(word @ ("--clear-on" | "--clear-off")) => {
            let done = headroom_win::settle_purge(word == "--clear-on");
            if let Err(error) = &done {
                headroom_win::message(&format!(
                    "That did not work, and nothing was changed: {error}"
                ));
            }
            std::process::exit(i32::from(done.is_err()));
        }
        Some("--install" | "--uninstall") if words.iter().any(|w| w == "--quiet") => {
            let good = setup::quietly(words[1] == "--uninstall", &words[2..]);
            std::process::exit(i32::from(!good));
        }
        Some("--install") => return Ok(setup::show(false)?),
        Some("--uninstall") => return Ok(setup::show(true)?),
        None if std::env::current_exe().is_ok_and(|p| setup::is_setup_file(&p)) => {
            return Ok(setup::show(false)?);
        }
        // For other programs, see status.rs.
        Some("--status") => return Ok(headroom_win::say(&status::status())?),
        Some("--slow" | "--undo-all" | "--calm" | "--first" | "--first-end" | "--tell") => {
            let running = headroom_win::is_running(setup::RUNNING);
            let sent = asked::order(&words[1..])
                .filter(|_| running)
                .is_some_and(|order| {
                    let signal = headroom_win::ShowSignal::new(asked::SIGNAL);
                    let written = asked::send(&order).is_ok();
                    signal.inspect(|s| s.send()).is_some() && written
                });
            headroom_win::say(match (running, sent) {
                (false, _) => "Headroom is not running.\n",
                (_, false) => {
                    "Not understood. Use --slow, --undo-all, --calm NAME, --first NAME, --first-end or --tell NAME.\n"
                }
                (true, true) => "Asked.\n",
            })?;
            std::process::exit(i32::from(!sent));
        }
        Some("--restore") => {
            let calm = keeper::restore();
            let (_, left) = kit::restore_power();
            let done = calm && tasks::restore().is_ok_and(|(_, stuck)| stuck == 0) && left == 0;
            // For scripts there is only the number at the end.
            if words.iter().any(|word| word == "--quiet") {
                std::process::exit(i32::from(!done));
            }
            headroom_win::message(if done {
                "Everything Headroom changed is back to how it was."
            } else {
                "Some changes could not be undone. Open Headroom and look at Changes made."
            });
            return Ok(());
        }
        _ => {}
    }
    let (settings, damaged) = settings::load_or_repair();
    if words.iter().any(|word| word == "--gallery") {
        let gallery = Gallery::new()?;
        charts::connect(&gallery, &app::sample_history());
        look::apply(&gallery, &settings);
        return Ok(gallery.run()?);
    }

    // Started together with Windows: no window, only the icon.
    let hidden = words
        .iter()
        .any(|word| word == "--hidden" || word == keeper::AGAIN)
        || store && headroom_win::started_at_sign_in();
    let show = headroom_win::ShowSignal::new(r"Local\Headroom.show");
    // For somebody who thinks that Headroom itself is the trouble.
    let asked_careful = !hidden && shift;
    if !headroom_win::single_instance(setup::RUNNING) {
        // It waits next to the clock already, so that one has to be careful now.
        if asked_careful
            && let Some(signal) = headroom_win::ShowSignal::new(asked::SIGNAL)
            && asked::send(asked::CAREFUL).is_ok()
        {
            signal.send();
        }
        if let Some(show) = show.filter(|_| !hidden) {
            show.send();
        }
        return Ok(());
    }

    // One that was meant for the copy before would end this one at once.
    let quit = headroom_win::ShowSignal::new(setup::QUIT);
    if let Some(quit) = &quit {
        quit.forget();
    }
    let careful = settings::begin();
    let number = settings.log_number.as_str();
    letters::choose(settings.sharing.then_some(number));
    let window = Main::new()?;
    let app = app::Controller::new(&window, settings);
    let tray = std::rc::Rc::new(tray::Tray::new(&window, &app)?);
    let (icon, weak) = (tray.clone(), window.as_weak());
    window.global::<ui::Options>().on_example(move || {
        let took = icon.tell(
            "This is an example",
            "Real messages look like this and come seldom.",
        );
        if let (false, Some(window)) = (took, weak.upgrade()) {
            window.invoke_say("Windows did not take the message.".into());
        }
    });
    app.read_slow_facts();
    app.begin_tasks(hidden);
    app.open_first(&window);
    if hidden {
        app.rest_soon();
    } else {
        app.show(&window);
        // Windows gives the window only when the loop runs. Then the title bar gets its colour.
        let (again, weak) = (app.clone(), window.as_weak());
        slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
            if let Some(window) = weak.upgrade() {
                again.show(&window);
            }
        });
    }
    if damaged {
        window.invoke_say(
            "Your settings file was damaged, so the usual settings are used. A copy is kept."
                .into(),
        );
    }

    // Readings cross from their thread to the window in this box.
    let newest = Arc::new(Mutex::new(None));
    let (given, weak) = (newest.clone(), window.as_weak());
    let (asks, readings_thread) = sampler::start(app.wish(&window), move |readings| {
        if let Ok(mut place) = given.lock() {
            *place = Some(readings);
        }
        weak.upgrade_in_event_loop(|window| window.invoke_readings_ready())
            .is_ok()
    });
    app.listen(asks);
    let last = app.clone();
    let weak = window.as_weak();
    window.on_readings_ready(move || {
        let readings = newest.lock().ok().and_then(|mut place| place.take());
        let Some(window) = weak.upgrade() else {
            return;
        };
        // Somebody waits for an answer, so it does not wait for the next readings.
        app.say_answer(&window, |title, text| tray.whisper(title, text));
        if let Some(readings) = readings {
            tray.set_tooltip(&app.show_readings(&window, readings));
            tray.set_help(app.help_state());
            tray.set_state(app.icon_state());
            app.say_help(&window, |title, text| {
                !app.quiet() && headroom_win::good_moment() && tray.whisper(title, text)
            });
            app.say_alarm(&window, |title, text| {
                !app.quiet() && headroom_win::good_moment() && tray.tell(title, text)
            });
            app.say_done(&window, |title, text| tray.tell(title, text));
            app.say_answer(&window, |title, text| tray.whisper(title, text));
            app.say_rules(&window, |title, text| tray.tell(title, text));
            app.send_notice(&window, |title, text| {
                !app.quiet() && headroom_win::good_moment() && tray.tell(title, text)
            });
        }
    });

    if let Some(show) = show {
        let weak = window.as_weak();
        std::thread::spawn(move || {
            while show.wait() {
                if weak
                    .upgrade_in_event_loop(|window| window.invoke_show_asked())
                    .is_err()
                {
                    break;
                }
            }
        });
    }

    if careful || asked_careful {
        last.start_carefully(&window, asked_careful);
    }
    slint::Timer::single_shot(std::time::Duration::from_secs(120), settings::settled);
    // Other programs ask with `headroom --slow` and the like.
    if let Some(signal) = headroom_win::ShowSignal::new(asked::SIGNAL) {
        let weak = window.as_weak();
        std::thread::spawn(move || {
            while signal.wait() {
                for order in asked::take() {
                    // Fails only if the app is closing.
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        window.invoke_menu_asked(order.into())
                    });
                }
            }
        });
    }

    // Setup asks this copy to end before it replaces or removes the program.
    if let Some(quit) = quit {
        let weak = window.as_weak();
        std::thread::spawn(move || {
            if quit.wait() {
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_quit());
            }
        });
    }

    // Closing the window only hides it. Quit ends the app.
    let result = slint::run_event_loop_until_quit();
    // Every change is undone before the program ends.
    settings::settled();
    last.release_rules(&window);
    last.stop_listening();
    let _ = readings_thread.join();
    Ok(result?)
}
