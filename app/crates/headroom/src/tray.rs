use crate::{app::Controller, ui::Main};
use slint::ComponentHandle;
use std::cell::Cell;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

/// What the icon shows. The flag means that something is under pressure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Face {
    #[default]
    Plain,
    /// The block rises with the memory in use, in steps.
    Block(u8, bool),
    /// Percent of the memory in use.
    Number(u8, bool),
}

pub struct Tray {
    icon: TrayIcon,
    /// Two ways to pause automatic help, and one to go on.
    pause: [MenuItem; 2],
    resume: MenuItem,
    shown: Cell<Face>,
}

impl Tray {
    pub fn new(window: &Main, app: &Controller) -> Result<Self, Box<dyn std::error::Error>> {
        let open = MenuItem::with_id("open", "Open Headroom", true, None);
        let free = MenuItem::with_id("free", "Free memory", true, None);
        let shield = MenuItem::with_id("shield", "Never touch the app I just used", true, None);
        let now = MenuItem::with_id("slownow", "It is slow right now", true, None);
        let slow = MenuItem::with_id("slow", "Why is it slow?", true, None);
        let tools = MenuItem::with_id("tools", "Fix a problem", true, None);
        let pause = [
            MenuItem::with_id(
                "pause15",
                "Pause automatic help for 15 minutes",
                false,
                None,
            ),
            MenuItem::with_id("pause60", "Pause automatic help for 1 hour", false, None),
        ];
        let resume = MenuItem::with_id("resume", "Go on with automatic help", false, None);
        let undo = MenuItem::with_id("undo", "Undo everything", true, None);
        let settings = MenuItem::with_id("settings", "Settings", true, None);
        let quit = MenuItem::with_id("quit", "Quit", true, None);
        let line = PredefinedMenuItem::separator;
        let menu = Menu::with_items(&[
            &open,
            &free,
            &now,
            &slow,
            &tools,
            &line(),
            &pause[0],
            &pause[1],
            &resume,
            &shield,
            &line(),
            &undo,
            &settings,
            &line(),
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(picture()?)
            .with_tooltip("Headroom")
            .build()?;

        // Tray events arrive outside the screen code, so they go through the window's own callbacks.
        let controller = app.clone();
        let weak = window.as_weak();
        window.on_show_asked(move || {
            if let Some(window) = weak.upgrade() {
                controller.show(&window);
            }
        });

        let window = window.as_weak();
        let window_of_messages = window.clone();
        let weak = window.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == "open" {
                show(&weak);
            } else if event.id == "quit" {
                // Fails only if the app is closing.
                let _ = weak.upgrade_in_event_loop(|window| window.invoke_quit());
            } else {
                let word = event.id.0;
                let _ =
                    weak.upgrade_in_event_loop(move |window| window.invoke_menu_asked(word.into()));
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                // Fails only if the app is closing.
                let _ =
                    window.upgrade_in_event_loop(|window| window.invoke_menu_asked("click".into()));
            }
        }));
        let weak = window_of_messages;
        // Without it a click on a message only closes the message, as before.
        headroom_win::on_message_click(icon.window_handle() as isize, move || {
            // Fails only if the app is closing.
            let _ = weak.upgrade_in_event_loop(|window| window.invoke_menu_asked("message".into()));
        });
        Ok(Tray {
            icon,
            pause,
            resume,
            shown: Cell::new(Face::Plain),
        })
    }

    /// True if Windows took the message.
    pub fn tell(&self, title: &str, text: &str) -> bool {
        headroom_win::notify(self.icon.window_handle() as isize, title, text, false)
    }

    /// The same without a sound.
    pub fn whisper(&self, title: &str, text: &str) -> bool {
        headroom_win::notify(self.icon.window_handle() as isize, title, text, true)
    }

    /// Only what can be done now can be chosen.
    pub fn set_help(&self, (on, resting): (bool, bool)) {
        for item in &self.pause {
            if item.is_enabled() != (on && !resting) {
                item.set_enabled(on && !resting);
            }
        }
        if self.resume.is_enabled() != (on && resting) {
            self.resume.set_enabled(on && resting);
        }
    }

    /// The block in the icon is the memory in use, so the space above it is really free. Orange means something is
    /// under pressure.
    pub fn set_state(&self, state: Face) {
        if self.shown.replace(state) == state {
            return;
        }
        // An icon that fails to update is harmless.
        let drawn = match state {
            Face::Plain => picture(),
            Face::Block(step, trouble) => live(step, trouble),
            Face::Number(percent, trouble) => Icon::from_rgba(
                crate::mark::number(SIDE, percent, colour(trouble)),
                SIDE,
                SIDE,
            ),
        };
        if let Ok(icon) = drawn {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    pub fn set_tooltip(&self, text: &str) {
        // A tooltip that fails to update is harmless.
        let _ = self.icon.set_tooltip(Some(format!("Headroom. {text}")));
    }
}

fn show(window: &slint::Weak<Main>) {
    // Fails only if the app is closing.
    let _ = window.upgrade_in_event_loop(|window| window.invoke_show_asked());
}

/// Steps between empty and full memory. More could not be seen in an icon.
pub const STEPS: f64 = 12.0;

fn colour(trouble: bool) -> [u8; 3] {
    if trouble {
        [0xB4, 0x53, 0x09]
    } else {
        [0x14, 0x60, 0xD2]
    }
}

fn live(step: u8, trouble: bool) -> Result<Icon, tray_icon::BadIcon> {
    let top = 0.76 - 0.4 * f32::from(step) / STEPS as f32;
    Icon::from_rgba(crate::mark::drawn(SIDE, top, colour(trouble)), SIDE, SIDE)
}

const SIDE: u32 = 32;

fn picture() -> Result<Icon, tray_icon::BadIcon> {
    Icon::from_rgba(crate::mark::mark(SIDE), SIDE, SIDE)
}

#[cfg(test)]
mod tests {
    use crate::mark::drawn;

    /// The block gets taller with the memory in use, and never touches the line above it.
    #[test]
    fn the_icon_shows_how_full_the_memory_is() {
        let height = |step: f32| {
            let pixels = drawn(32, 0.76 - 0.4 * step / super::STEPS as f32, [0, 0, 0]);
            // The middle column: the line, the space, the block.
            let white = |y: usize| pixels[(y * 32 + 16) * 4] > 200;
            let gap = (10..26).take_while(|y| !white(*y)).count();
            ((10..32).filter(|y| white(*y)).count(), gap)
        };
        let all: Vec<_> = [0.0, 3.0, 6.0, 9.0, 12.0].map(height).into();
        assert!(all.windows(2).all(|w| w[0].0 < w[1].0), "{all:?}");
        assert!(all[4].1 >= 1, "a full laptop still looks like the mark");
    }

    #[test]
    fn the_icon_can_show_a_number() {
        let white = |value| {
            let pixels = crate::mark::number(32, value, [0, 0, 0]);
            assert_eq!(pixels.len(), 32 * 32 * 4);
            pixels.chunks(4).filter(|p| p[0] == 255).count()
        };
        // 1 has the fewest points and 8 the most. Each point is 3 by 3.
        assert!(white(11) < white(88));
        assert_eq!(white(11), 2 * 9 * 10);
        assert_eq!(white(100), white(99), "there is room for two");
    }
}
