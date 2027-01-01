//! Picks the theme from the user's choice and from Windows.

use crate::{
    settings::{Corners, Look, Settings},
    ui::{Colours, Theme, Tokens},
};
use headroom_core::colour::{Palette, is_dark, palette, parse_colour, readable_accent};
use slint::{Color, ComponentHandle, Global};

/// Ready-made accents: blue, teal, green, orange, pink, violet.
pub const ACCENTS: [u32; 6] = [0x257DE0, 0x008C7E, 0x2E8B3D, 0xD65A1A, 0xD0457E, 0x6A4CE2];

pub fn theme(look: Look, windows_is_dark: bool, contrast: bool) -> Theme {
    match (contrast, look) {
        (true, _) => Theme::Contrast,
        (_, Look::Paper) => Theme::Paper,
        (_, Look::Ink) => Theme::Ink,
        (_, Look::Classic) => Theme::Classic,
        (_, Look::Pulse) => Theme::Pulse,
        (_, Look::Own) => Theme::Own,
        (_, Look::Windows) if windows_is_dark => Theme::Ink,
        (_, Look::Windows) => Theme::Paper,
    }
}

fn own_background(settings: &Settings) -> u32 {
    // Settings are checked when read, so the other colour is never seen.
    parse_colour(&settings.background).unwrap_or(0x1E2A38)
}

pub fn own_palette(settings: &Settings) -> Palette {
    palette(own_background(settings))
}

/// True if the title bar should be dark.
pub fn dark(settings: &Settings, theme: Theme) -> bool {
    match theme {
        Theme::Ink | Theme::Pulse => true,
        Theme::Own => is_dark(own_background(settings)),
        _ => false,
    }
}

/// Canvas and surface, to work out an accent that stays readable on both.
fn backgrounds(settings: &Settings, theme: Theme) -> [u32; 2] {
    match theme {
        Theme::Own => {
            let own = own_palette(settings);
            [own.canvas, own.surface]
        }
        Theme::Ink => [0x100F0E, 0x1F1E1B],
        Theme::Pulse => [0x0B0F12, 0x12181C],
        Theme::Classic => [0xFFFFFF, 0xFFFFFF],
        _ => [0xF6F5F1, 0xFFFFFF],
    }
}

/// The title bar has the colour of the page, so the window is one sheet. High contrast keeps Windows' own.
pub fn title_bar(settings: &Settings, theme: Theme) -> Option<[u32; 2]> {
    let text = match theme {
        Theme::Contrast => return None,
        Theme::Own => own_palette(settings).text,
        Theme::Ink => 0xEDEAE4,
        Theme::Pulse => 0xECF2F4,
        Theme::Classic => 0x000000,
        Theme::Paper => 0x171512,
    };
    Some([backgrounds(settings, theme)[0], text])
}

/// The same colours for the emergency window, which has no page.
pub fn small_paint(settings: &Settings, theme: Theme) -> headroom_win::Paint {
    let [text, soft, line, accent, on_accent] = match theme {
        Theme::Own => {
            let own = own_palette(settings);
            [own.text, own.text_2, own.control, own.accent, own.on_accent]
        }
        Theme::Ink => [0xEDEAE4, 0xB5B0A7, 0x716C64, 0x82B1FF, 0x0B1420],
        Theme::Pulse => [0xECF2F4, 0xA9B6BB, 0x66757C, 0x5FE3C0, 0x06130F],
        Theme::Classic => [0x000000, 0x000000, 0x000000, 0x000000, 0xFFFFFF],
        _ => [0x171512, 0x55514A, 0x8A857C, 0x1460D2, 0xFFFFFF],
    };
    // The person's own accent goes before that of the look.
    let (accent, on_accent) = self::accent(settings, theme).unwrap_or((accent, on_accent));
    headroom_win::Paint {
        back: backgrounds(settings, theme)[0],
        text,
        soft,
        accent,
        on_accent,
        line,
        dark: dark(settings, theme),
        contrast: false,
    }
}

pub fn color(rgb: u32) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | rgb)
}

/// The accent that is really used, which can be darker or lighter than the one asked for.
pub fn accent(settings: &Settings, theme: Theme) -> Option<(u32, u32)> {
    let wanted = parse_colour(&settings.accent)?;
    Some(readable_accent(wanted, &backgrounds(settings, theme)))
}

/// High contrast offers few colours on purpose: background, text, disabled text, highlight, text on highlight.
pub fn system_colours([back, text, _disabled, highlight, on_highlight]: [u32; 5]) -> Colours {
    let (back, text) = (color(back), color(text));
    Colours {
        canvas: back,
        surface: back,
        text,
        text_2: text,
        text_3: text,
        rule: text,
        control: text,
        accent: color(highlight),
        on_accent: color(on_highlight),
        good: text,
        warning: text,
        danger: text,
    }
}

/// Reads Windows' settings, applies them with the user's, and returns the theme in use.
pub fn apply<'a, W>(window: &'a W, settings: &Settings) -> Theme
where
    W: ComponentHandle,
    Tokens<'a>: Global<'a, W>,
{
    let tokens = window.global::<Tokens>();
    let contrast = headroom_win::contrast_colours();
    if let Some(colours) = contrast {
        tokens.set_system(system_colours(colours));
    }
    let theme = theme(settings.look, headroom_win::dark_apps(), contrast.is_some());
    let own_look = own_palette(settings);
    tokens.set_own_look(Colours {
        canvas: color(own_look.canvas),
        surface: color(own_look.surface),
        text: color(own_look.text),
        text_2: color(own_look.text_2),
        text_3: color(own_look.text_3),
        rule: color(own_look.rule),
        control: color(own_look.control),
        accent: color(own_look.accent),
        on_accent: color(own_look.on_accent),
        good: color(own_look.good),
        warning: color(own_look.warning),
        danger: color(own_look.danger),
    });
    tokens.set_own_dark(is_dark(own_look.canvas));
    tokens.set_room(settings.spacing as f32 / 100.0);
    let corners = Corners::ALL.iter().position(|c| *c == settings.corners);
    tokens.set_corners(corners.unwrap_or_default() as i32);
    tokens.set_strong_lines(settings.strong_lines);
    tokens.set_theme(theme);
    let own = accent(settings, theme);
    tokens.set_own_accent(own.map_or(Color::default(), |c| color(c.0)));
    tokens.set_own_on_accent(own.map_or(Color::default(), |c| color(c.1)));
    tokens.set_font(settings.font.as_str().into());
    tokens.set_zoom(settings.text_size as f32 / 100.0);
    tokens.set_still(settings.less_movement || !headroom_win::animations_on());
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_wins_and_windows_decides_only_when_asked() {
        assert_eq!(theme(Look::Paper, true, true), Theme::Contrast);
        assert_eq!(theme(Look::Paper, true, false), Theme::Paper);
        assert_eq!(theme(Look::Windows, true, false), Theme::Ink);
        assert_eq!(theme(Look::Windows, false, false), Theme::Paper);
        assert_eq!(theme(Look::Pulse, false, false), Theme::Pulse);
    }

    #[test]
    fn a_pale_accent_is_darkened_on_paper_and_kept_on_ink() {
        let settings = Settings {
            accent: "#FFE680".into(),
            ..Default::default()
        };
        assert_ne!(accent(&settings, Theme::Paper).map(|c| c.0), Some(0xFFE680));
        assert_eq!(accent(&settings, Theme::Ink).map(|c| c.0), Some(0xFFE680));
        assert_eq!(accent(&Settings::default(), Theme::Ink), None);
    }
}
