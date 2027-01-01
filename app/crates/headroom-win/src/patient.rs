//! Asks Windows again when it has no memory to give. A program made with Rust ends at the first no, and that is just the
//! moment in which Headroom is needed most. Usually another app gives some back, or Windows makes its file larger,
//! within seconds.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    time::Duration,
};

/// How often it asks, and how long it waits in between. Together eight seconds.
const TIMES: u32 = 80;
const WAIT: Duration = Duration::from_millis(100);
/// More than this at once is a mistake or can be done without.
const LARGE: usize = 256 << 20;

pub struct Patient;

fn again(size: usize, ask: impl Fn() -> *mut u8) -> *mut u8 {
    let mut place = ask();
    let mut times = 0;
    while place.is_null() && times < TIMES && size <= LARGE {
        std::thread::sleep(WAIT);
        place = ask();
        times += 1;
    }
    place
}

// SAFETY: everything is handed on to the allocator of the system with the same layout, and what it gives is returned
// unchanged. Waiting needs no memory.
unsafe impl GlobalAlloc for Patient {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the rules for `layout`.
        again(layout.size(), || unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps the rules for `layout`.
        again(layout.size(), || unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn realloc(&self, old: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller keeps the rules. After a no the old place is still good, so asking again is allowed.
        again(size, || unsafe { System.realloc(old, layout, size) })
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        // SAFETY: it came from the allocator of the system with this layout.
        unsafe { System.dealloc(place, layout) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_no_is_not_the_end() {
        let asked = Cell::new(0);
        let mut thing = 1_u8;
        let place = &raw mut thing;
        let ask = || {
            asked.set(asked.get() + 1);
            if asked.get() < 4 {
                std::ptr::null_mut()
            } else {
                place
            }
        };
        assert_eq!(again(100, ask), place);
        assert_eq!(asked.get(), 4);
        // Nobody waits for something that is impossible.
        let begun = std::time::Instant::now();
        assert!(again(usize::MAX / 2, std::ptr::null_mut).is_null());
        assert!(begun.elapsed() < WAIT);
    }
}
