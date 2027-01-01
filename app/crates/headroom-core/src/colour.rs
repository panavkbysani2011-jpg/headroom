//! Lets people pick any accent colour while text stays readable on it.

fn channel(value: u32) -> f64 {
    let c = f64::from(value & 0xFF) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn light(rgb: u32) -> f64 {
    0.2126 * channel(rgb >> 16) + 0.7152 * channel(rgb >> 8) + 0.0722 * channel(rgb)
}

/// Contrast ratio by the web accessibility formula, 1 to 21. Colours are 0xRRGGBB.
pub fn contrast(a: u32, b: u32) -> f64 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn mix(from: u32, to: u32, share: f64) -> u32 {
    [16, 8, 0].into_iter().fold(0, |rgb, shift| {
        let (a, b) = (
            f64::from(from >> shift & 0xFF),
            f64::from(to >> shift & 0xFF),
        );
        rgb | ((a + (b - a) * share).round() as u32) << shift
    })
}

/// White text reads better than black on it.
pub fn is_dark(rgb: u32) -> bool {
    light(rgb) < 0.18
}

/// Moves the wanted colour towards black or white, only as far as needed for this contrast on every background.
fn readable(wanted: u32, backgrounds: &[u32], ratio: f64) -> u32 {
    let towards = if backgrounds.iter().all(|b| is_dark(*b)) {
        0xFF_FFFF
    } else {
        0
    };
    (0..=50)
        .map(|step| mix(wanted, towards, f64::from(step) / 50.0))
        .find(|c| backgrounds.iter().all(|b| contrast(*c, *b) >= ratio))
        .unwrap_or(towards)
}

/// Returns the accent, 4.5:1 on every background, and the text colour to put on it.
pub fn readable_accent(wanted: u32, backgrounds: &[u32]) -> (u32, u32) {
    let accent = readable(wanted, backgrounds, 4.5);
    let on = if contrast(accent, 0xFF_FFFF) >= contrast(accent, 0x0B_0D10) {
        0xFF_FFFF
    } else {
        0x0B_0D10
    };
    (accent, on)
}

/// A whole look worked out from one background colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub canvas: u32,
    pub surface: u32,
    pub text: u32,
    pub text_2: u32,
    pub text_3: u32,
    pub rule: u32,
    pub control: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub good: u32,
    pub warning: u32,
    pub danger: u32,
}

/// Any background works: every other colour is moved until it can be read on it.
pub fn palette(canvas: u32) -> Palette {
    let dark = is_dark(canvas);
    let (ink, paper) = if dark { (0xFF_FFFF, 0) } else { (0, 0xFF_FFFF) };
    // Cards are lighter than the page, as if they lay on it. On a middle dark page that would make white text hard to
    // read, so there they are darker.
    let raised = mix(canvas, ink, 0.05);
    let surface = if dark && contrast(ink, raised) >= 9.0 {
        raised
    } else {
        mix(canvas, paper, if dark { 0.25 } else { 0.5 })
    };
    let on = [canvas, surface];
    let quiet = |share| readable(mix(ink, canvas, share), &on, 4.5);
    let status = |light, dark_one| readable(if dark { dark_one } else { light }, &on, 4.5);
    let (accent, on_accent) = readable_accent(if dark { 0x82_B1FF } else { 0x0B_57B8 }, &on);
    Palette {
        canvas,
        surface,
        text: readable(mix(ink, canvas, 0.08), &on, 7.0),
        text_2: quiet(0.3),
        text_3: quiet(0.42),
        rule: mix(ink, canvas, 0.85),
        control: readable(mix(ink, canvas, 0.55), &on, 3.0),
        accent,
        on_accent,
        good: status(0x1F_6B3A, 0x7B_C796),
        warning: status(0x85_5000, 0xE2_B45C),
        danger: status(0xB3_261E, 0xFF_8A80),
    }
}

/// Reads "#1A2B3C" or "1a2b3c".
pub fn parse_colour(text: &str) -> Option<u32> {
    let digits = text.trim().trim_start_matches('#');
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_accent_ends_up_readable() {
        for backgrounds in [[0xFAF9F6, 0xFFFFFF], [0x121110, 0x1B1A18]] {
            for r in (0..=255).step_by(51) {
                for g in (0..=255).step_by(51) {
                    for b in (0..=255).step_by(51) {
                        let (accent, on) = readable_accent(r << 16 | g << 8 | b, &backgrounds);
                        assert!(backgrounds.iter().all(|x| contrast(accent, *x) >= 4.5));
                        assert!(contrast(accent, on) >= 4.5);
                    }
                }
            }
        }
    }

    #[test]
    fn a_look_made_from_any_background_can_be_read() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let p = palette(r << 16 | g << 8 | b);
                    for back in [p.canvas, p.surface] {
                        for text in [
                            p.text, p.text_2, p.text_3, p.accent, p.good, p.warning, p.danger,
                        ] {
                            assert!(contrast(text, back) >= 4.5, "{p:06X?}");
                        }
                        assert!(contrast(p.control, back) >= 3.0, "{p:06X?}");
                    }
                    assert!(contrast(p.accent, p.on_accent) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn cards_lie_on_a_dark_page() {
        let p = palette(0x1E2A38);
        assert!(light(p.surface) > light(p.canvas), "{p:06X?}");
    }

    #[test]
    fn a_colour_that_already_works_is_left_alone() {
        assert_eq!(readable_accent(0x0B57B8, &[0xFFFFFF]).0, 0x0B57B8);
    }

    #[test]
    fn colour_text() {
        assert_eq!(parse_colour(" #0b57B8 "), Some(0x0B57B8));
        for bad in ["", "#12345", "+12345", "#GGGGGG", "ééé"] {
            assert_eq!(parse_colour(bad), None);
        }
    }
}
