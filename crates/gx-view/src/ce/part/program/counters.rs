//! Sagas, Rooms, counter bands, preparation and read ahead (CR 715, 709.5, 711.2, 722.2, 723, 702.155a; 06 "Algorithms").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether some face has a chapter ability (CR 715.2): gates every Saga
        /// path with one flag test. False by default.
        fn has_sagas(&self) -> bool {
            false
        }
        /// The program's subtype id (02 "Subtypes in faces and filters") of
        /// `Saga` (CR 715.1), or `0` when the program names no Saga subtype.
        fn saga_subtype(&self) -> u16 {
            0
        }
        /// The final chapter number of `(card, face)` (CR 715.2d): the greatest
        /// chapter number among its chapter abilities, `0` for none.
        fn final_chapter(&self, card: u16, face: u8) -> u8 {
            let _ = (card, face);
            0
        }
        /// Chapter number N of trigger `i` of `(card, face)` (CR 715.2b), `0`
        /// when that trigger is not a chapter ability.
        fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Whether `(card, face)` has read ahead (CR 702.155a, 715.3b): it
        /// enters with the chosen number of lore counters instead of one.
        fn read_ahead(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Whether some card is a Room (CR 709.5). False by default.
        fn has_rooms(&self) -> bool {
            false
        }
        /// Door of trigger `i` of `(card, face)` (CR 709.5h): 0 none, 1 left, 2 right.
        fn trigger_door(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Whether some face has a counter band (CR 711.2, 722.2). False by default.
        fn has_bands(&self) -> bool {
            false
        }
        /// Counter band of trigger `i` of `(card, face)` (CR 711.2, 722.2): the
        /// counter id, `min << 8`, `max << 16` (`0xFF` none); `0` for no band.
        fn trigger_band(&self, card: u16, face: u8, i: u8) -> u32 {
            let _ = (card, face, i);
            0
        }
        /// Counter band of activated ability `routine` (CR 711.2, 722.2), packed
        /// as [`trigger_band`](Self::trigger_band); `0` for no band.
        fn ability_band(&self, routine: u16) -> u32 {
            let _ = routine;
            0
        }
        /// Whether some card is a preparation card (CR 723.1). False by default.
        fn has_prepare(&self) -> bool {
            false
        }
        /// Whether `(card, face)` says "this enters prepared" (CR 723.3a).
        fn enters_prepared(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
    };
}

pub(in crate::ce::part) use items;
