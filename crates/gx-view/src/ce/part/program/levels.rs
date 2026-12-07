//! Class levels and Case solving (CR 717, 720; 06 "Algorithms").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether any face has Class level-gated abilities or level-up bars (CR 717.2a).
        fn has_class_levels(&self) -> bool {
            false
        }
        /// Minimum Class level (`0`/`1` = always, `N >= 2`) for static `i` (CR 717.2a, 717.3).
        fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Minimum Class level (`0`/`1` = always, `N >= 2`) for trigger `i` (CR 717.2a, 717.3).
        fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Class level requirement `(min, up_to)` of activated ability `routine` (CR 717.2a).
        fn ability_level_req(&self, routine: u16) -> (u8, u8) {
            let _ = routine;
            (0, 0)
        }
        /// Whether any face has Case solved-gated abilities or a "To solve" trigger (CR 720.3a, 720.3c).
        fn has_cases(&self) -> bool {
            false
        }
        /// Whether static `i` of `(card, face)` requires solved (CR 720.3c).
        fn static_requires_solved(&self, card: u16, face: u8, i: u8) -> bool {
            let _ = (card, face, i);
            false
        }
        /// Whether activated ability `routine` requires solved (CR 720.3c).
        fn ability_requires_solved(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// Case gating mode ([`case_gate`]) of trigger `i` of `(card, face)` (CR 720.3a, 720.3c).
        fn trigger_case_gate(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            case_gate::NONE
        }
        /// Whether resolving trigger `routine` solves its source Case (CR 720.3a).
        fn trigger_solves_by_routine(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// Minimum Class level for record `i` of the `source` list of `(card,
        /// face)` to function (CR 717.2a): one of [`level_src`], `0` or `1` for
        /// always active, `N >= 2` for active only while the level is at least
        /// `N`. `0` by default.
        fn record_min_level(&self, _card: u16, _face: u8, _source: u8, _i: u8) -> u8 {
            0
        }
    };
}

pub(in crate::ce::part) use items;
