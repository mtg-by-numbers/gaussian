//! `gx-core::control::cast::modes::pick`: the targets of a modal spell's
//! chosen modes, when it may choose more than one (CR 700.2, 700.2a,
//! 700.2c, 700.2d, 601.2b, 601.2c).
//!
//! The mode word has bit m set for each chosen mode m. [`Ranges`] walks
//! the set bits in mode order (the order the modes are written, 700.2a)
//! and yields each mode's range of the spell's one target list; [`Picked`]
//! is their union as a mask over the at most eight targets, what every site
//! that walks a stack object's targets reads (the target stage, 601.2e,
//! the recheck at 608.2b, a copy's new targets at 707.10c).
//!
//! Cost: a spell that is not modal builds its mask with one shift; a modal
//! one walks the chosen bits, one or a few.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md) "Modes and their targets".

use core::ops::Range;

use super::target_range;

/// The target ranges of the modes set in a mode word, in mode order (CR
/// 700.2a, 700.2c).
pub(crate) struct Ranges<'a> {
    offsets: &'a [u8],
    n: usize,
    word: u32,
}

impl<'a> Ranges<'a> {
    /// The ranges of mode word `word` over `n` targets with mode offsets
    /// `offsets` (`Program::mode_targets`). An unwritten word (0) reads as
    /// one mode past any the offsets name: all targets of a spell with no
    /// offsets, none of one that has them (as the single-mode read did).
    pub(crate) fn new(offsets: &'a [u8], n: usize, word: u32) -> Self {
        let word = if word == 0 { 1 << 31 } else { word };
        Self { offsets, n, word }
    }
}

impl Iterator for Ranges<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        if self.word == 0 {
            return None;
        }
        let m = self.word.trailing_zeros();
        self.word &= self.word - 1;
        Some(target_range(self.offsets, self.n, m))
    }
}

/// The target indices of a stack object's chosen modes: bit i for target i
/// (CR 700.2c, 601.2c, 608.2b).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Picked(u8);

impl Picked {
    /// All of `n` targets (a spell that is not modal).
    pub(crate) const fn all(n: usize) -> Self {
        let n = if n > 8 { 8 } else { n };
        Self(((1u16 << n) - 1) as u8)
    }

    /// The union of `ranges`.
    pub(crate) fn of(ranges: impl Iterator<Item = Range<usize>>) -> Self {
        let mut m = 0u16;
        for r in ranges {
            let (a, b) = (r.start.min(8), r.end.min(8));
            if a < b {
                m |= (1u16 << b) - (1u16 << a);
            }
        }
        Self(m as u8)
    }

    /// How many targets: the spell's count at 608.2b.
    pub(crate) const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// This mask without the bits of `mask`.
    pub(crate) const fn without(self, mask: u8) -> Self {
        Self(self.0 & !mask)
    }

    /// Whether target `i` is one of them.
    pub(crate) const fn has(self, i: usize) -> bool {
        i < 8 && self.0 & (1 << i) != 0
    }

    /// The first of them (where the target stage starts); 0 for none.
    pub(crate) const fn start(self) -> usize {
        if self.0 == 0 {
            0
        } else {
            self.0.trailing_zeros() as usize
        }
    }

    /// One past the last of them; 0 for none.
    pub(crate) const fn end(self) -> usize {
        8 - self.0.leading_zeros() as usize
    }

    /// The first of them at `i` or after, if any: the target stage's next
    /// target, skipping the targets of the modes not chosen (CR 601.2c).
    pub(crate) fn next_from(self, i: usize) -> Option<usize> {
        let rest = u32::from(self.0).checked_shr(i as u32).unwrap_or(0);
        (rest != 0).then(|| i + rest.trailing_zeros() as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_walk_the_chosen_modes_in_mode_order() {
        let offsets = [0, 1, 1, 3, 4];
        let got: [Option<Range<usize>>; 3] = {
            let mut r = Ranges::new(&offsets, 4, 0b1010);
            [r.next(), r.next(), r.next()]
        };
        assert_eq!(got, [Some(1..1), Some(3..4), None]);
        let p = Picked::of(Ranges::new(&offsets, 4, 0b1001));
        assert_eq!(p, Picked(0b1001));
        assert_eq!((p.len(), p.start(), p.end()), (2, 0, 4));
        assert_eq!(
            [p.next_from(0), p.next_from(1), p.next_from(4)],
            [Some(0), Some(3), None]
        );
        assert!(p.has(3) && !p.has(1) && !p.has(9));
    }

    #[test]
    fn an_unwritten_word_reads_as_before() {
        assert_eq!(Picked::of(Ranges::new(&[], 3, 0)), Picked::all(3));
        assert_eq!(Picked::of(Ranges::new(&[0, 1, 2], 2, 0)), Picked(0));
        assert_eq!(Picked::all(8), Picked(0xff));
        assert_eq!((Picked(0).start(), Picked(0).end()), (0, 0));
    }
}
