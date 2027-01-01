//! Which app Home names while memory is nearly full. It stays the same one as long as that is fair, because a name that
//! changes under the pointer would let somebody close the wrong app.

/// From here on one is named, and below the second number not any more. The gap keeps it from coming and going.
const FROM: f64 = 0.90;
const UNTIL: f64 = 0.85;
/// The named one stays while it holds at least this share of what the largest holds.
const FAIR: f64 = 0.7;
/// Less than this is not worth a click.
const LEAST: u64 = 200 << 20;

#[derive(Debug, Default)]
pub struct Named(Option<String>);

impl Named {
    /// `apps` are those that may be named, with what they hold. `full` is the share of memory in use.
    pub fn look(&mut self, full: f64, apps: &[(&str, u64)]) -> Option<&str> {
        let most = apps.iter().max_by_key(|(_, held)| *held);
        let wanted = full >= if self.0.is_some() { UNTIL } else { FROM };
        let Some((largest, held)) = most.filter(|(_, held)| wanted && *held >= LEAST) else {
            self.0 = None;
            return None;
        };
        let still = self.0.as_ref().is_some_and(|name| {
            { apps.iter() }.any(|(app, has)| app == name && *has as f64 >= *held as f64 * FAIR)
        });
        if !still {
            self.0 = Some((*largest).into());
        }
        self.0.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn the_largest_is_named_and_does_not_jump() {
        let mut named = Named::default();
        assert_eq!(named.look(0.8, &[("browser", 2000 * MB)]), None);
        assert_eq!(
            named.look(0.93, &[("browser", 1000 * MB), ("game", 900 * MB)]),
            Some("browser")
        );
        // A little larger is no reason to change the name.
        assert_eq!(
            named.look(0.93, &[("browser", 1000 * MB), ("game", 1100 * MB)]),
            Some("browser")
        );
        // Not yet over.
        assert_eq!(
            named.look(0.87, &[("browser", 1000 * MB), ("game", 1100 * MB)]),
            Some("browser")
        );
        assert_eq!(
            named.look(0.93, &[("browser", 500 * MB), ("game", 1100 * MB)]),
            Some("game")
        );
        // It was closed.
        assert_eq!(named.look(0.93, &[("browser", 500 * MB)]), Some("browser"));
        assert_eq!(named.look(0.84, &[("browser", 500 * MB)]), None);
        assert_eq!(named.look(0.87, &[("browser", 500 * MB)]), None);
    }

    #[test]
    fn many_small_ones_are_nobodys_fault() {
        let mut named = Named::default();
        assert_eq!(named.look(0.95, &[("a", 90 * MB), ("b", 80 * MB)]), None);
        assert_eq!(named.look(0.95, &[]), None);
    }
}
