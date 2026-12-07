//! Modes and targets (CR 700.2, 115.1; 05 "Casting").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Target index bounds per mode of modal spell `routine` (CR 700.2a,
        /// 601.2c); empty when not modal.
        fn mode_targets(&self, routine: u16) -> &[u8] {
            let _ = routine;
            &[]
        }
        /// The up-to target mask of spell or ability `routine` (CR 115.1,
        /// 601.2c): bit `i` when target `i` may be left unchosen, bit `8 + i`
        /// when it continues the word of target `i - 1` (an unchosen target leaves
        /// the rest of its word unchosen). 0 by default: every target is chosen.
        fn up_to_targets(&self, routine: u16) -> u16 {
            let _ = routine;
            0
        }
        /// Modes chosen and per-extra-mode surcharge for modal spell `routine`
        /// (CR 700.2, 700.2d, 702.120a). [`gx_prog::spell::ModePick::ONE`] by default.
        fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick {
            let _ = routine;
            gx_prog::spell::ModePick::ONE
        }
        /// How long modal trigger `routine` remembers its source's chosen modes
        /// (`gx_prog::spell::mode_history`, `NONE` by default; CR 700.2b, 603.3c).
        fn mode_history(&self, routine: u16) -> u8 {
            let _ = routine;
            gx_prog::spell::mode_history::NONE
        }
    };
}

pub(in crate::ce::part) use items;
