//! What was counted, as blocks that fall into a pile. Each block stands for a real amount, so the pile is no guess.

use crate::size_text;

/// So many blocks fit.
pub const BLOCKS: u64 = 160;
/// The smallest block when nobody knows how much there will be.
const LEAST: u64 = 128 << 20;

/// How many blocks lie there, and what one stands for. `all` is known for a whole drive. Otherwise a block stands for
/// twice as much as soon as the pile would run over.
pub fn pile(bytes: u64, all: Option<u64>) -> (u64, String) {
    let one = match all {
        Some(all) => (all / BLOCKS).max(1),
        None => {
            let mut one = LEAST;
            while bytes / one > BLOCKS {
                one *= 2;
            }
            one
        }
    };
    (
        (bytes / one).min(BLOCKS),
        format!("Each block is {}.", size_text(one)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_stand_for_real_amounts() {
        let gb = 1 << 30;
        assert_eq!(pile(0, None), (0, "Each block is 128 MB.".into()));
        assert_eq!(pile(10 * gb, None).0, 80);
        // It ran over once, so each block is twice as much.
        assert_eq!(pile(30 * gb, None), (120, "Each block is 256 MB.".into()));
        assert_eq!(
            pile(80 * gb, Some(160 * gb)),
            (80, "Each block is 1.0 GB.".into())
        );
        assert_eq!(
            pile(900 * gb, Some(160 * gb)).0,
            BLOCKS,
            "never more than fit"
        );
        for bytes in (0..500).map(|n| n * gb) {
            assert!(pile(bytes, None).0 <= BLOCKS);
        }
    }
}
