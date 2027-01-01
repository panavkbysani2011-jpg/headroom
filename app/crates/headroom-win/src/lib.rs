//! The only crate that calls Windows. Every unsafe block says why it is sound.

mod about;
mod again;
mod ahead;
mod air;
mod chips;
mod clean;
mod copies;
mod data_used;
mod deep;
mod depth;
mod desktop;
mod develop;
mod display;
mod drives;
pub mod explore;
mod extras;
mod files;
mod front;
mod harden;
mod hash;
mod hidden;
mod holds;
mod icons;
mod install;
mod installer;
mod just;
mod key;
mod knobs;
mod leave;
mod listen;
mod live;
mod look;
mod net;
mod notify;
mod online;
mod opened;
mod options;
mod parts;
mod patient;
mod pdh;
mod places;
mod planned;
mod plugs;
mod pointer;
mod power;
mod process;
mod purge;
mod records;
mod registry;
mod run;
mod safety;
mod say;
mod screen;
mod secret;
mod sensors;
mod services;
mod session;
mod small_window;
mod sound;
mod space;
mod startup;
mod store;
mod strain;
mod switches;
mod system;
mod tools;
mod trim;
mod web;
mod what;

pub use about::{About, about, ask_to_close, makers_names};
pub use again::{open_again, open_now, start_over};
pub use ahead::{as_administrator, make_small, nearly_empty, power_to_spare, warm};
pub use air::air;
pub use chips::{Chip, chips};
pub use clean::{CleanPlace, Found, clean_places, destroy, elevated, put_back, scan, take};
pub use copies::copies;
pub use data_used::{Cost, DataUsed, connection_cost, data_used};
pub use deep::inside;
pub use depth::{Depth, DepthReader, Lists, Meter};
pub use desktop::{
    ShowSignal, animations_on, bring_forward, contrast_colours, dark_apps, is_front,
    no_second_name, on_a_screen, title_bar, to_corner, work_height,
};
pub use develop::{
    Built, Projects, end_port, path_entries, ports, projects, talks, to_the_bin,
    tools as code_tools,
};
pub use display::displays;
pub use drives::{Drive, drive_time, drives};
pub use extras::{Edge, edge, extra_in_store, extras_here, remove_extra};
pub use files::{ask_open, ask_save};
pub use front::{Front, FrontWatch};
pub use harden::{harden, lock_down};
pub use hash::{sha256, sha256_of};
pub use hidden::{Hidden, hidden, hidden_note};
pub use holds::{graphics, holds, promised, whole};
pub use icons::{Picture, pictures};
pub use install::{
    Shortcut, delete_own_program, installed_at, is_running, program_folder, register, set_shortcut,
    unregister, windows_build,
};
pub use installer::{Installer, installer_to_the_bin, installers};
pub use just::{look_at_buttons, state, uptime_hours};
pub use key::{Key, shift_held};
pub use knobs::{know_apps, lock_laptop, snip, start_app, startable, turn};
pub use leave::{leave_facts, loose_documents};
pub use listen::{Listened, listened, on_air};
pub use live::{
    awake, broken_devices, end_by_force, forget_addresses, marks, runs, silent, start_taskbar,
    taskbar,
};
pub use look::{Watch, class_facts, front_points, frozen, small_task, wants_restart, windowed};
pub use net::{Site, WINDOWS_TEST, way};
pub use notify::{full_screen, good_moment, message, notify, on_message_click};
pub use online::{Reach, Wifi, links, name_of, reach, router_time, wifi_now};
pub use opened::opened;
pub use options::{option, options_changed, set_option};
pub use parts::{printing_facts, sound_facts, talk_facts, turn_on};
pub use patient::Patient;
pub use places::{open, open_download, open_own, open_page, open_sign_in};
pub use plugs::{plugged_facts, wireless_facts};
pub use pointer::{Pointed, pointed_at, pointer};
pub use power::{
    Awake, PowerMode, plugged_in, power_mode, power_plan_decides, screen_kept_on, set_power_mode,
};
pub use process::{
    Room, Windows, app_name, everything, fence, front, myself, numbers, own_memory, own_name,
    own_work, parts, processes, promises, rest_myself, running, shield, traffic, trim, unfence,
    wait_for_end,
};
pub use purge::{
    CHANGED, FILES, PROGRAMS, READY, TWINS, USUAL, ask_purge, can_purge, left_alone, purge,
    purge_here, settle_purge,
};
pub use records::{RecordWatch, past, records};
pub use run::{list_updates, run_as_admin, run_card, start_uninstaller, update_app};
pub use safety::{guarding, proven};
pub use say::say;
pub use screen::screen_on;
pub use secret::{chance, lock, unlock};
pub use sensors::{
    Sensors, Snapshot, Volume, battery, battery_past, battery_wear, processor_speed, volumes,
};
pub use services::services;
pub use session::{at_the_laptop, since_sign_in};
pub use small_window::{Face, Paint, Pressed, SmallWindow, small_window};
pub use sound::{Heard, heard, mute, sound};
pub use space::{Counted, Place, Space, space};
pub use startup::{
    StartupNotes, now_in_windows_time, start_item, start_with_windows, starts_with_windows,
    startup_items,
};
pub use store::{open_store_updates, packaged, started_at_sign_in, store_folder};
pub use strain::{Strain, first_in_line, idle_seconds};
pub use switches::{Switches, record_is_full, show_in_folder, switches_recorded};
pub use system::{
    cpu_times, memory, processors, single_instance, smart_app_control, system_drive, windows_has,
};
pub use tools::{
    command_facts, laptop, local_day, local_hour, local_time, programs, system_folder,
};
pub use trim::{free_memory, held, trim_apps};
pub use web::ask_online;
pub use what::{What, users, what};

/// Tests that keep processors busy take turns, or they would spoil each other's numbers.
#[cfg(test)]
static HEAVY: std::sync::Mutex<()> = std::sync::Mutex::new(());
